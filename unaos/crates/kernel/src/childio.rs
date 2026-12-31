//! CHARTER: Kernel — kernel-by-ruling (R142: the syscall boundary; B521 RING3EXEC: a program starts another and talks to it: SYS_SPAWN_REQ, SYS_PIPE, SYS_POLL)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHILDIO: una-abi's SPAWNREQ block, one body for both processors: a pipe as two objects of the handle table
//! (`handle.rs`), the wait for several handles, and the start of a child with all that concerns it. The rules are in
//! `pipe_core`, `poll_core` and `spawn_core`, tested on the host; here are the locks, the sleep and the wakes.
//!
//! Every wait sleeps on one word of its program, [`EVENTS`], in the futex table. Who waits for a thing is on the thing's
//! [`Watchers`], as a row number. An event changes the thing under its lock, takes the watchers, counts one for each and
//! wakes it. The waiter read the count before it looked, so an event after its look ends the sleep before it begins. A row
//! whose program is gone, or is another's by now, is woken for nothing.
//!
//! A killed task is not resumed and what is on its stack is never dropped: nothing here holds a lock, a reference or memory
//! across a sleep. What a spawn holds while it reads the disk is the row's ([`Using`]).
//!
//! An end of a pipe is closed when its last handle is, however that went: closed by the program, or by `handle::forget`
//! when the program ended, was killed or faulted. That runs with interrupts masked; so may everything a `Drop` does here.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{fence, AtomicBool, AtomicU32, Ordering::*};

use poll_core::{Done, Sleeper, Things, Watchers};
use una_abi::*;

use crate::arch::sched::FutexWait;
use crate::fs::nativefile;
use crate::handle::{self, Caller, Object, ObjectRef, Using};
use crate::procslot::SHARED_ROW;
use crate::startinfo::{self, StartInfo};
use crate::sync::Mutex;
use crate::usermem::{self, Ask, Pool, What, Why};
use crate::waitpid::Tenant;

pub const ROWS: usize = SHARED_ROW + 1;
pub type Rows = Watchers<{ ROWS.div_ceil(64) }>;

/// The events counted for each program.
static EVENTS: [AtomicU32; ROWS] = [const { AtomicU32::new(0) }; ROWS];

pub fn wake(who: &Rows) {
    for row in who.iter() {
        EVENTS[row].fetch_add(1, AcqRel);
        crate::arch::sched::futex_wake(crate::futex::kernel_key(EVENTS[row].as_ptr().cast()), usize::MAX);
    }
}

/// The caller's count of events, before it looks at what it waits for.
pub fn seen(c: &Caller) -> u32 {
    EVENTS[c.row].load(Acquire)
}

/// Sleep unless an event was counted since [`seen`], at most until `until` on `arch::ms()`. May come back early.
pub fn sleep(c: &Caller, seen: u32, until: u64) -> Result<(), i64> {
    let word = EVENTS[c.row].as_ptr();
    match crate::arch::sched::futex_wait_until(crate::futex::kernel_key(word.cast()), word as u64, seen, until) {
        FutexWait::Killed | FutexWait::NoTask => Err(EAGAIN), // nobody sees it
        _ if (c.ending)() => Err(EAGAIN),
        _ => Ok(()),
    }
}

// ---- the pipe ----

/// What fits in a pipe: as on Linux.
const RING: usize = 64 * 1024;

struct Shared {
    state: Mutex<State>,
    /// Whose memory budget the ring is on: the program that made the pipe, and its charge generation.
    slot: usize,
    sgen: u64,
}

struct State {
    pipe: pipe_core::Pipe,
    watch: Rows,
}

impl Shared {
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        crate::arch::without_interrupts(|| f(&mut self.state.lock()))
    }

    /// Bytes came or went, or an end closed: everybody looks again.
    fn changed(&self) {
        let who = self.with(|s| s.watch.take());
        wake(&who);
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        usermem::release_from(self.slot, self.sgen, Pool::Heap, What::Table, RING as u64);
    }
}

/// One end of a pipe. All handles of it, in whatever program, are this one object; it goes with the last.
struct End {
    pipe: Arc<Shared>,
    side: pipe_core::End,
}

impl Drop for End {
    fn drop(&mut self) {
        if self.pipe.with(|s| s.pipe.close(self.side)) {
            self.pipe.changed();
        }
    }
}

impl Object for End {
    fn kind(&self) -> u32 {
        FILE_KIND_PIPE
    }

    fn read(&self, c: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        use pipe_core::Read;
        if self.side != pipe_core::End::Read {
            return Err(EBADF);
        }
        if len == 0 {
            return Ok(0);
        }
        loop {
            let seen = seen(c);
            let look = self.pipe.with(|s| {
                let l = s.pipe.look();
                if l == Read::Wait {
                    s.watch.add(c.row);
                }
                l
            });
            match look {
                Read::End => return Ok(0),
                Read::Wait if c.nowait => return Err(EAGAIN),
                Read::Wait => sleep(c, seen, crate::futex::NEVER)?,
                Read::Got(n) => {
                    // The bytes are taken once the program has them: a bad buffer loses none.
                    let mut b = usermem::try_zeroed(n.min(len)).ok_or(ENOMEM)?;
                    let (place, n) = self.pipe.with(|s| s.pipe.peek(&mut b));
                    if n > 0 {
                        out(&b[..n])?;
                        if self.pipe.with(|s| s.pipe.take(place, n)) {
                            self.pipe.changed();
                            return Ok(n);
                        }
                    } // else another reader was first
                }
            }
        }
    }

    fn write(&self, c: &Caller, data: &[u8]) -> Result<usize, i64> {
        use pipe_core::Write;
        if self.side != pipe_core::End::Write {
            return Err(EBADF);
        }
        loop {
            let seen = seen(c);
            let put = self.pipe.with(|s| {
                let w = s.pipe.write(data);
                if w == Write::Wait {
                    s.watch.add(c.row);
                }
                w
            });
            match put {
                Write::Took(n) => {
                    if n > 0 {
                        self.pipe.changed();
                    }
                    return Ok(n);
                }
                Write::Broken => return Err(EPIPE),
                Write::Wait if c.nowait => return Err(EAGAIN),
                Write::Wait => sleep(c, seen, crate::futex::NEVER)?,
            }
        }
    }

    fn ready(&self, _: &Caller, want: u32) -> u32 {
        let r = self.pipe.with(|s| s.pipe.ready(self.side));
        let mine = if self.side == pipe_core::End::Read { POLL_READ } else { POLL_WRITE };
        (if r.now { want & mine } else { 0 }) | if r.over { POLL_END } else { 0 }
    }

    fn watch(&self, c: &Caller) {
        self.pipe.with(|s| s.watch.add(c.row));
    }
}

/// A new pipe, on the calling program's budget: its read end, then its write end.
fn pipe_new() -> Result<[ObjectRef; 2], i64> {
    let slot = usermem::caller_slot();
    let ask = Ask { slot, pool: Pool::Heap, bytes: RING as u64, kernel_extra: 0, limit: u64::MAX, what: What::Table };
    let grant = usermem::ask(ask).map_err(usermem::refuse)?;
    let Some(pipe) = usermem::try_zeroed_for(RING, "pipe").and_then(|r| pipe_core::Pipe::new(r.into_boxed_slice())) else {
        return Err(usermem::refuse_after(grant, Why::Heap, What::Table));
    };
    let sgen = grant.sgen();
    usermem::commit(grant);
    let pipe = Arc::new(Shared { state: Mutex::new(State { pipe, watch: Rows::new() }), slot, sgen });
    Ok([pipe_core::End::Read, pipe_core::End::Write].map(|side| Arc::new(End { pipe: pipe.clone(), side }) as ObjectRef))
}

fn sys_pipe(c: &Caller, out: u64) -> Result<i64, i64> {
    let [r, w] = pipe_new()?;
    let r = handle::install(c.row, r)?;
    let both = handle::install(c.row, w).and_then(|w| {
        let mut b = [0; 16];
        b[..8].copy_from_slice(&r.to_le_bytes());
        b[8..].copy_from_slice(&w.to_le_bytes());
        (c.copy_out)(out, &b).inspect_err(|_| { let _ = handle::close(c.row, w); })
    });
    both.inspect_err(|_| { let _ = handle::close(c.row, r); }).map(|()| 0)
}

// ---- a console that a child shares with the program it is ----

/// Who waits for something to be typed to each program, or for its end.
static TYPED: [Mutex<Rows>; ROWS] = [const { Mutex::new(Rows::new()) }; ROWS];
/// Is anybody on `TYPED`? The input path asks this at every event.
static ASLEEP: [AtomicBool; ROWS] = [const { AtomicBool::new(false) }; ROWS];

fn typed_to(row: usize) {
    fence(SeqCst); // the event before the question: see `typed_watch`
    if ASLEEP[row].load(SeqCst) {
        let who = crate::arch::without_interrupts(|| {
            let mut t = TYPED[row].lock();
            ASLEEP[row].store(false, SeqCst);
            t.take()
        });
        wake(&who);
    }
}

/// `row` got an input event, which is in its ring.
pub fn typed(row: usize) {
    if row < ROWS {
        typed_to(row);
    }
}

fn typed_note(row: usize, t: &mut Rows, who: usize) {
    t.add(who);
    ASLEEP[row].store(true, SeqCst);
    fence(SeqCst); // the question before the look at the ring
}

/// The caller is woken at the next event typed to `row`. It looks at the ring after this.
pub fn typed_watch(row: usize, c: &Caller) {
    crate::arch::without_interrupts(|| typed_note(row, &mut TYPED[row].lock(), c.row));
}

/// The program in `row` is gone, and its generation has moved: who waits for its input learns of the end.
pub fn console_gone(row: usize) {
    let who = crate::arch::without_interrupts(|| TYPED[row].lock().take()); // also waits for a `typed_next` under way
    wake(&who);
}

/// The next event typed to the program `of`, taken for the caller, which shares its console. `None`: `of` is gone. A
/// negative number: there is none now, and the caller is on the list for the next.
pub fn typed_next(c: &Caller, of: Tenant) -> Option<i64> {
    crate::arch::without_interrupts(|| {
        // Under this lock the row stays `of`'s: a teardown moves the generation and then takes it (`console_gone`).
        let mut t = TYPED[of.0].lock();
        if crate::arch::syscall::slot_gen(of.0) != of.1 {
            return None;
        }
        let ev = (c.event)(of.0);
        if ev >= 0 {
            return Some(ev);
        }
        typed_note(of.0, &mut t, c.row);
        Some((c.event)(of.0))
    })
}

// ---- the wait for several handles ----

/// The items of one call; they stay in the program's memory.
struct Asked<'a> {
    c: &'a Caller,
    va: u64,
    n: usize,
}

impl Asked<'_> {
    /// Each item's object and what is wanted of it; with `write`, the answer goes into the item.
    fn each(&self, write: bool, f: &mut dyn FnMut(&ObjectRef, u32) -> u32) -> Result<(), i64> {
        const AT_ONCE: usize = 32;
        let mut raw = [0u8; AT_ONCE * POLL_ITEM_LEN];
        for first in (0..self.n).step_by(AT_ONCE) {
            let b = &mut raw[..(self.n - first).min(AT_ONCE) * POLL_ITEM_LEN];
            let va = self.va.checked_add((first * POLL_ITEM_LEN) as u64).ok_or(EFAULT)?;
            (self.c.copy_in)(b, va)?;
            for item in b.chunks_exact_mut(POLL_ITEM_LEN) {
                let word = |at: usize| u32::from_le_bytes([item[at], item[at + 1], item[at + 2], item[at + 3]]);
                let o = handle::get(self.c.row, u64::from(word(0)) | u64::from(word(4)) << 32)?;
                let ready = f(&o, word(8));
                item[12..16].copy_from_slice(&ready.to_le_bytes());
            }
            if write {
                (self.c.copy_out)(va, b)?;
            }
        }
        Ok(())
    }
}

impl Things for Asked<'_> {
    type Error = i64;

    fn look(&self) -> Result<usize, i64> {
        let mut n = 0;
        self.each(true, &mut |o, want| {
            let r = o.ready(self.c, want);
            n += usize::from(r != 0);
            r
        })?;
        Ok(n)
    }

    fn watch(&self) -> Result<(), i64> {
        self.each(false, &mut |o, _| {
            o.watch(self.c);
            0
        })
    }
}

impl Sleeper for Asked<'_> {
    fn events(&self) -> u64 {
        u64::from(seen(self.c))
    }

    fn now(&self) -> u64 {
        crate::arch::boot_ns()
    }

    fn sleep(&self, seen: u64, until: Option<u64>) -> bool {
        let until = until.map_or(crate::futex::NEVER, |u| crate::futex::deadline(crate::arch::ms(), u.saturating_sub(self.now())));
        sleep(self.c, seen as u32, until).is_ok()
    }
}

fn sys_poll(c: &Caller, va: u64, n: u64, ns: u64) -> Result<i64, i64> {
    let n = usize::try_from(n).ok().filter(|n| *n <= POLL_MAX).ok_or(EINVAL)?;
    let asked = Asked { c, va, n };
    match poll_core::wait(&asked, &asked, (ns != NO_TIMEOUT).then_some(ns)) {
        Done::Ready(n) => Ok(n as i64),
        Done::Ended => Err(EAGAIN), // nobody sees it
        Done::Failed(e) => Err(e),
    }
}

// ---- the start of a child ----

/// All that concerns a child besides its image, ready to be given to it. Until then the caller's row holds what is big and
/// what somebody waits for the end of.
pub struct Plan {
    from: Tenant,
    /// The child's 0, 1 and 2; the first carries its words, the second its environment.
    stdio: [Using; 3],
    /// Its other handles and their numbers.
    extra: Vec<(usize, Using)>,
    /// Room for its table, so that nothing can fail once there is a child.
    table: Vec<Option<handle::Slot>>,
    folder: Option<String>,
    program: String,
}

impl Plan {
    /// The child has a row and has not run.
    pub fn begin(self, row: usize) {
        let [(o0, args), (o1, env), (o2, _)] = self.stdio.map(Using::take);
        let mut table = self.table;
        table.extend([o0, o1, o2].map(|o| Some(handle::Slot::new(o))));
        for (number, u) in self.extra {
            table.resize_with(number, || None); // in the order of their numbers
            table.push(Some(handle::Slot::new(u.take().0)));
        }
        startinfo::set(row, StartInfo { env, args, folder: self.folder, program: Some(self.program) });
        handle::start(row, table, self.from);
    }
}

/// The words for the args page, or none if they are too many or too long for it.
fn page_words(args: &[u8]) -> Vec<String> {
    let words = || args.split(|b| *b == 0).map(|w| core::str::from_utf8(w).unwrap_or("")).take(args.iter().filter(|b| **b == 0).count());
    let n = words().count();
    let len = ARGS_HDR_LEN + (n + 2) * 8 + args.len();
    if n > ARGS_MAX || len > USER_ARGS_BYTES { Vec::new() } else { words().map(String::from).collect() }
}

/// The arch's start of a program: path, the page's words, principal, the rest. The pid, or the errno and why.
pub type Launch = fn(&str, &[String], &str, Plan) -> Result<u64, (i64, &'static str)>;

fn sys_spawn_req(c: &Caller, me: Tenant, launch: Launch, va: u64, size: u64) -> Result<i64, i64> {
    let _disk = handle::disk(); // no wait for another program in here
    let who = (c.who)();
    let whole = |p: &str| {
        let p = nativefile::full_path(|| startinfo::folder(c.row, &who), p)?;
        (c.held)(&p).map_or(Ok(p), Err)
    };
    let refused = |path: &str, why: &str, e: i64| {
        serial_println!("[spawnreq] path={} principal={} -> refused={} errno={}", path, who, why, e);
        e
    };
    let mut copy = |b: &mut [u8], va: u64| (c.copy_in)(b, va);
    let r = spawn_core::read(&mut copy, va, size).map_err(|r| refused("-", r.part, r.errno))?;
    let [h0, h1, h2] = r.stdio;
    let using = |h: u64, buf| {
        let o = if h == HANDLE_NULL { Ok(Arc::new(handle::Null) as ObjectRef) } else { handle::get(c.row, h) };
        o.and_then(|o| Using::new(c.row, o, buf)).map_err(|e| refused(&r.path, "stdio", e))
    };
    let words = page_words(&r.args);
    let stdio = [using(h0, r.args)?, using(h1, r.env)?, using(h2, Vec::new())?];
    let mut extra = Vec::new();
    extra.try_reserve_exact(r.extra.len()).map_err(|_| refused(&r.path, "extra", ENOMEM))?;
    for h in &r.extra {
        let u = handle::get(c.row, h.handle).and_then(|o| Using::new(c.row, o, Vec::new()));
        extra.push((h.child as usize, u.map_err(|e| refused(&r.path, "extra-handle", e))?));
    }
    let mut table = Vec::new();
    table.try_reserve_exact(r.extra.last().map_or(3, |h| h.child as usize + 1)).map_err(|_| refused(&r.path, "extra", ENOMEM))?;
    let program = whole(&r.path).map_err(|e| refused(&r.path, "path", e))?;
    let folder = r.cwd.as_deref().map(|d| {
        let d = whole(d)?;
        if nativefile::stat_path(&d, &who)?.kind == FILE_KIND_FOLDER { Ok(d) } else { Err(ENOTDIR) }
    });
    let folder = folder.transpose().map_err(|e| refused(&r.path, "cwd", e))?;
    let path = program.clone();
    launch(&path, &words, &who, Plan { from: me, stdio, extra, table, folder, program }).map(|pid| pid as i64).map_err(|(e, why)| refused(&path, why, e))
}

/// The calls of una-abi's SPAWNREQ block. `me` is the calling program.
pub fn syscall(nr: u64, a: [u64; 4], c: &Caller, me: Tenant, launch: Launch) -> i64 {
    let r = match nr {
        SYS_HOST_NAME => {
            let n = crate::hostname::get().as_bytes();
            c.give_out(a[0], &n[..n.len().min(usize::try_from(a[1]).unwrap_or(usize::MAX))]).map(|()| n.len() as i64)
        }
        SYS_WALL_TIME if a[1] != WALL_TIME_LEN as u64 => Err(EINVAL),
        SYS_WALL_TIME => {
            let t = crate::clock::wall();
            let mut b = [0; WALL_TIME_LEN];
            b[..8].copy_from_slice(&t.secs.to_le_bytes());
            b[8..12].copy_from_slice(&t.nanos.to_le_bytes());
            b[12..].copy_from_slice(&t.flags.to_le_bytes());
            c.give_out(a[0], &b).map(|()| 0)
        }
        _ if me.0 == SHARED_ROW => Err(EACCES), // the shared window has no handles of one program
        SYS_SPAWN_REQ => {
            let mut r = Err(EAGAIN);
            (c.pause)(&mut || r = sys_spawn_req(c, me, launch, a[0], a[1]));
            r
        }
        SYS_PIPE => sys_pipe(c, a[0]),
        SYS_STOP_HANDLE => crate::stop::sys_stop_handle(c, me),
        SYS_STOP => crate::stop::sys_stop(me, a[0]),
        SYS_CONSOLE_SIZE => handle::get(c.row, a[0]).and_then(|o| o.size(c)).map(|s| s as i64),
        SYS_CONSOLE_SET_SIZE => crate::pipe::set_window(me, a[0], a[1], |row, life| crate::arch::syscall::slot_gen(row) == life).map(|()| 0),
        SYS_POLL => sys_poll(c, a[0], a[1], a[2]),
        _ => Err(ENOSYS),
    };
    r.unwrap_or_else(|e| e)
}

/// `SYS_WRITE` to the console of a program that SYS_SPAWN_REQ started: all of it to its handle 1. `put(at, len)` is one
/// `SYS_FILE_WRITE` of that part.
pub fn old_write(len: u64, put: impl Fn(u64, u64) -> i64) -> i64 {
    let mut done = 0;
    while done < len {
        match put(done, len - done) {
            n if n > 0 => done += n as u64,
            e if done == 0 => return e,
            _ => break,
        }
    }
    done as i64
}
