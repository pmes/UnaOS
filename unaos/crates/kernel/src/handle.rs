// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — kernel-by-ruling (R90)
//!
//! NATIVEFILE — the handles of native programs, one table per program: una-abi's `SYS_FILE_*`, one body for both processors.
//! An arch hands in a [`Caller`] and has only its dispatch arm and the clear at the slot's teardown ([`forget`]).
//!
//! What a handle names is an [`Object`]. Files and folders are `fs/nativefile.rs`, the console and the null object are here,
//! a pipe end brings its own. For a spawn: [`start`] gives the child its 0, 1 and 2 before it can run; a program started
//! without it has the console three times.
//!
//! A killed task is not resumed: what is on its kernel stack is never dropped. So a call keeps the object it works on, and
//! what it is to write, in the program's row ([`Using`]) and not on its stack, and [`forget`] gives back what a killed task
//! left there. `forget` runs when the address space goes, which is when its last task has (x86 `memory.rs`
//! `free_user_space_by_cr3`; aarch64 `teardown_user_slot`): no call of the program is under way then.
//!
//! [`forget`] runs with interrupts masked, and so does the `Drop` of an object whose last holder it was: no sleep and no
//! disk there; waking somebody is fine. A file that was removed while open is freed by the [`sweeper`] task then, or at the
//! end of the next call here.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use una_abi::*;

use crate::fs::nativefile::{self, OpenFile};
use crate::fs::openobj;
use crate::childio;
use crate::waitpid::Tenant;
use crate::procslot::SlotVec;

/// Who calls, and how the arch reaches its memory and its console.
pub struct Caller {
    /// The program's row (x86: its slot; aarch64: its ASID).
    pub row: usize,
    /// The principal its files are asked for as.
    pub who: fn() -> String,
    /// `FILE_FLAG_NOWAIT` of the handle this call names ([`syscall`] fills it in): a read or write that would wait is -EAGAIN.
    pub nowait: bool,
    /// Fill the buffer from the program's memory.
    pub copy_in: fn(&mut [u8], u64) -> Result<(), i64>,
    pub copy_out: fn(u64, &[u8]) -> Result<(), i64>,
    /// Does the arch hold this path back for a reason of its own?
    pub held: fn(&str) -> Option<i64>,
    /// To the console of that program, or of the caller, if the caller may write there: the bytes for its launcher, and the
    /// text they are.
    pub show: fn(Option<Tenant>, &[u8], &str) -> Result<(), i64>,
    /// The next event of a row's input ring (`SYS_INPUT_POLL`), and the caller's sleep until there may be one in its own
    /// (`SYS_INPUT_WAIT`).
    pub event: fn(usize) -> i64,
    pub wait: fn() -> i64,
    /// Is there an event in a row's ring?
    pub typed: fn(usize) -> bool,
    /// Run a part that works on a disk and waits for no other program (aarch64: with a permit to wait for a busy one).
    pub pause: fn(&mut dyn FnMut()),
    /// The program is being ended: a call that waits comes back.
    pub ending: fn() -> bool,
}

impl Caller {
    /// Nothing to copy asks nothing of the address: an empty slice of Rust has one that points nowhere.
    fn take_in(&self, b: &mut [u8], va: u64) -> Result<(), i64> {
        if b.is_empty() { Ok(()) } else { (self.copy_in)(b, va) }
    }
    pub fn give_out(&self, va: u64, b: &[u8]) -> Result<(), i64> {
        if b.is_empty() { Ok(()) } else { (self.copy_out)(va, b) }
    }
}

/// What a handle names.
///
/// A `read` or `write` may be ended for good at any sleep or yield, and nothing on its stack is dropped then: it holds no
/// lock, count or reference of its own across one, but a [`Turn`], which `left` gives back.
pub trait Object: Send + Sync {
    /// `FILE_KIND_*`.
    fn kind(&self) -> u32;
    /// Up to `len` bytes to `out`, in one piece; how many, 0 = the end. What `out` refuses is not taken.
    fn read(&self, c: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64>;
    /// How many of `data` were taken.
    fn write(&self, c: &Caller, data: &[u8]) -> Result<usize, i64>;
    /// Which of `want` (`POLL_*`) would not wait now; `POLL_END` also unasked.
    fn ready(&self, _c: &Caller, want: u32) -> u32 {
        want & (POLL_READ | POLL_WRITE)
    }
    /// The caller sleeps soon, until this may have changed: `childio` wakes it. Nothing for what is always ready.
    fn watch(&self, _c: &Caller) {}
    /// What a child gets for it from the program `from`. `None`: the object itself.
    fn for_child(&self, _from: Tenant) -> Option<ObjectRef> {
        None
    }
    /// `task` ([`me`]) was ended inside a call on this object. Interrupts may be masked.
    fn left(&self, _task: u64) {}
    /// Columns and rows, `columns | rows << 32`, 0 = unknown: only what a person sees has them.
    fn size(&self, _c: &Caller) -> Result<u64, i64> {
        Err(ENOTTY)
    }
    /// The file or folder it is: only these have places, a length and names.
    fn as_file(&self) -> Option<&OpenFile> {
        None
    }
    /// The socket it is.
    #[cfg(feature = "netstack")]
    fn as_socket(&self) -> Option<&crate::netstack::calls::NetSocket> {
        None
    }
}
pub type ObjectRef = Arc<dyn Object>;

/// One handle.
pub struct Slot {
    obj: ObjectRef,
    /// `FILE_FLAG_*`.
    flags: u64,
}
impl Slot {
    pub fn new(obj: ObjectRef) -> Slot {
        Slot { obj, flags: 0 }
    }
}

struct Row {
    files: Vec<Option<Slot>>,
    /// 0, 1 and 2 were put in.
    begun: bool,
    /// By the program that started it.
    given: bool,
    /// What the calls under way hold.
    uses: Vec<Use>,
    serial: u64,
}

struct Use {
    id: u64,
    task: u64,
    obj: ObjectRef,
    buf: Vec<u8>,
}

const fn row_new() -> crate::sync::Mutex<Row> {
    crate::sync::Mutex::new(Row { files: Vec::new(), begun: false, given: false, uses: Vec::new(), serial: 0 })
}

#[cfg(target_arch = "aarch64")]
static ROWS: SlotVec<crate::sync::Mutex<Row>> = SlotVec::new_asid(row_new, row_new());
#[cfg(not(target_arch = "aarch64"))]
static ROWS: SlotVec<crate::sync::Mutex<Row>> = SlotVec::new(row_new, row_new());

/// The row's table, held for a moment with interrupts off (the teardown takes it so).
fn with<R>(row: usize, f: impl FnOnce(&mut Vec<Option<Slot>>) -> R) -> R {
    let begun = crate::arch::without_interrupts(|| ROWS[row].lock().begun);
    if !begun {
        begin(row, (0..3).map(|_| Some(Slot::new(console()))).collect(), false);
    }
    crate::arch::without_interrupts(|| f(&mut ROWS[row].lock().files))
}

fn begin(row: usize, mut v: Vec<Option<Slot>>, anew: bool) {
    crate::arch::without_interrupts(|| {
        let mut r = ROWS[row].lock();
        if anew || !r.begun {
            core::mem::swap(&mut r.files, &mut v);
            (r.begun, r.given) = (true, anew);
        }
    });
}

/// The slot is claimed: its row exists before anything runs in it.
pub fn warm(row: usize) {
    ROWS.warm(row);
    crate::startinfo::warm(row);
}

/// A new program's handles, 0, 1 and 2 among them, before it can run, from the program `from`. A console stays `from`'s, and the child shares it;
/// what one of them had half typed or half written stays its own.
pub fn start(row: usize, mut all: Vec<Option<Slot>>, from: Tenant) {
    for s in all.iter_mut().flatten() {
        if let Some(own) = s.obj.for_child(from) {
            s.obj = own;
        }
    }
    begin(row, all, true);
}

/// Did another program give this one its 0, 1 and 2? Then its older calls write to them too.
pub fn given(row: usize) -> bool {
    ROWS.peek(row).is_some_and(|r| crate::arch::without_interrupts(|| r.lock().given))
}

/// The program is gone: every handle it had is closed. Interrupts may be masked; no I/O.
pub fn forget(row: usize) {
    crate::startinfo::forget(row);
    crate::serial_line::user_gone(row);
    let Some(r) = ROWS.peek(row) else { return };
    let gone = crate::arch::without_interrupts(|| {
        let mut r = r.lock();
        (r.begun, r.given) = (false, false);
        (core::mem::take(&mut r.files), core::mem::take(&mut r.uses))
    });
    for u in &gone.1 {
        u.obj.left(u.task);
    }
    if gone.0.is_empty() && gone.1.is_empty() {
        return;
    }
    drop(gone); // outside the row's lock: an object's drop takes locks of its own
    if openobj::REAP_PENDING.load(Acquire) {
        SWEEP.post();
    }
}

static SWEEP: crate::arch::sched::Semaphore = crate::arch::sched::Semaphore::new(0);
static SWEEPER: AtomicBool = AtomicBool::new(false);

/// The task that frees the files a program had open, and somebody had removed, when it ended. Started at the first open.
fn sweeper(_: usize) {
    while SWEEP.wait() {
        openobj::reap();
    }
}

fn sweeper_start() {
    if !SWEEPER.swap(true, AcqRel) {
        SWEEP.init();
        #[cfg(target_arch = "aarch64")]
        crate::arch::sched::spawn("filesweep", sweeper, 0, crate::arch::sched::CPU_AUTO);
        #[cfg(not(target_arch = "aarch64"))]
        crate::arch::sched::spawn("filesweep", sweeper, 0, crate::arch::sched::CPU_AUTO, crate::arch::sched::PRIO_NORMAL);
    }
}

/// What `h` names in `row`.
pub fn get(row: usize, h: u64) -> Result<ObjectRef, i64> {
    let h = usize::try_from(h).map_err(|_| EBADF)?;
    with(row, |v| v.get(h).and_then(|s| s.as_ref()).map(|s| s.obj.clone())).ok_or(EBADF)
}

/// The `FILE_FLAG_*` that `h` had; those in `mask` are `value`'s now.
fn flags(row: usize, h: u64, mask: u64, value: u64) -> Result<u64, i64> {
    let h = usize::try_from(h).map_err(|_| EBADF)?;
    with(row, |v| {
        let s = v.get_mut(h).and_then(Option::as_mut).ok_or(EBADF)?;
        if mask & !FILE_FLAG_NOWAIT != 0 {
            return Err(EINVAL);
        }
        let was = s.flags;
        s.flags = was & !mask | value & mask;
        Ok(was)
    })
}

/// Is `h` one that does not wait (`FILE_FLAG_NOWAIT`)?
pub fn nowait(row: usize, h: u64) -> Result<bool, i64> {
    flags(row, h, 0, 0).map(|f| f & FILE_FLAG_NOWAIT != 0)
}

/// The running task, as `left` and [`Turn`] name it. Never 0.
pub fn me() -> u64 {
    crate::arch::sched::current_id().map_or(u64::MAX, |id| id + 1)
}

/// An object a call works on, and the bytes it is to write: they are the row's, so a killed task leaves nothing behind.
pub struct Using {
    row: usize,
    id: u64,
    obj: *const dyn Object,
    buf: *const [u8],
}

impl Using {
    pub fn new(row: usize, obj: ObjectRef, buf: Vec<u8>) -> Result<Using, i64> {
        let (o, b) = (Arc::as_ptr(&obj), &raw const buf[..]);
        crate::arch::without_interrupts(|| {
            let mut r = ROWS[row].lock();
            r.uses.try_reserve(1).map_err(|_| ENOMEM)?;
            r.serial += 1;
            let id = r.serial;
            r.uses.push(Use { id, task: me(), obj, buf });
            Ok(Using { row, id, obj: o, buf: b })
        })
    }

    /// What `h` names in `row`, for the time of one call.
    pub fn handle(row: usize, h: u64, buf: Vec<u8>) -> Result<Using, i64> {
        Using::new(row, get(row, h)?, buf)
    }

    /// The object and the bytes, no longer the row's.
    pub fn take(self) -> (ObjectRef, Vec<u8>) {
        let this = core::mem::ManuallyDrop::new(self); // its entry is taken out here
        let u = crate::arch::without_interrupts(|| {
            let mut r = ROWS[this.row].lock();
            r.uses.iter().position(|u| u.id == this.id).map(|i| r.uses.swap_remove(i))
        });
        u.map_or_else(|| (Arc::new(Null) as ObjectRef, Vec::new()), |u| (u.obj, u.buf))
    }

    pub fn object(&self) -> &dyn Object {
        // SAFETY: the row's `Use` holds the object until this guard's drop, or until `forget`, when no call is under way.
        unsafe { &*self.obj }
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: as `object`; the `Vec` is not touched while it is in the row.
        unsafe { &*self.buf }
    }
}

impl Drop for Using {
    fn drop(&mut self) {
        let gone = crate::arch::without_interrupts(|| {
            let mut r = ROWS[self.row].lock();
            r.uses.iter().position(|u| u.id == self.id).map(|i| r.uses.swap_remove(i))
        });
        drop(gone); // outside the row's lock
    }
}

/// A new handle for `o` in `row`: the lowest that is free.
pub fn install(row: usize, o: ObjectRef) -> Result<u64, i64> {
    with(row, |v| {
        let h = match v.iter().position(Option::is_none) {
            Some(h) => h,
            None if v.len() >= FILE_HANDLES_MAX => return Err(EMFILE),
            None => {
                v.try_reserve(1).map_err(|_| ENOMEM)?;
                v.push(None);
                v.len() - 1
            }
        };
        v[h] = Some(Slot::new(o.clone()));
        Ok(h as u64)
    })
}

/// `o` becomes what the number `h` names; what it named is closed, in one step.
pub fn install_at(row: usize, h: u64, o: ObjectRef) -> Result<u64, i64> {
    let i = usize::try_from(h).ok().filter(|i| *i < FILE_HANDLES_MAX).ok_or(EBADF)?;
    let was = with(row, |v| {
        if i >= v.len() {
            v.try_reserve(i + 1 - v.len()).map_err(|_| ENOMEM)?;
            v.resize_with(i + 1, || None);
        }
        Ok::<_, i64>(v[i].replace(Slot::new(o.clone())))
    })?;
    drop(was); // outside the row's lock
    Ok(h)
}

/// Close `h`. The object goes with its last handle, after the table's lock.
pub fn close(row: usize, h: u64) -> Result<(), i64> {
    let h = usize::try_from(h).map_err(|_| EBADF)?;
    let gone = with(row, |v| v.get_mut(h).and_then(Option::take));
    gone.map(drop).ok_or(EBADF)
}

/// Held by one call at a time: two threads that read through one handle get different bytes. The word is the holder
/// ([`me`]), 0 = free; the object's `left` calls [`Turn::left`] for it.
pub struct Turn<'a>(&'a AtomicU64);
impl<'a> Turn<'a> {
    pub fn take(busy: &'a AtomicU64) -> Turn<'a> {
        while busy.compare_exchange(0, me(), Acquire, Relaxed).is_err() {
            crate::arch::sched::yield_now();
        }
        Turn(busy)
    }

    /// [`take`](Self::take) for a call that may not wait (`nowait`): -EAGAIN when another one has it.
    pub fn ask(busy: &'a AtomicU64, nowait: bool) -> Result<Turn<'a>, i64> {
        if nowait {
            return busy.compare_exchange(0, me(), Acquire, Relaxed).map(|_| Turn(busy)).map_err(|_| EAGAIN);
        }
        Ok(Turn::take(busy))
    }

    /// Give back the turn a task that was ended still has.
    pub fn left(busy: &AtomicU64, task: u64) {
        let _ = busy.compare_exchange(task, 0, Release, Relaxed);
    }
}
impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.store(0, Release);
    }
}

/// Reads end at once, writes are taken and thrown away.
pub struct Null;
impl Object for Null {
    fn kind(&self) -> u32 {
        FILE_KIND_NULL
    }
    fn read(&self, _: &Caller, _: usize, _: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        Ok(0)
    }
    fn write(&self, _: &Caller, data: &[u8]) -> Result<usize, i64> {
        Ok(data.len())
    }
}

/// The program's console: what is typed to it, and its output.
pub struct Console {
    /// Whose it is: a program shares the console of the one that started it with it. `None`: the caller's own.
    of: Option<Tenant>,
    /// `of`'s output went to its launcher.
    piped: bool,
    reading: AtomicU64,
    writing: AtomicU64,
    typed: crate::sync::Mutex<Cut>,
    /// The end was typed behind bytes that were given first.
    ended: AtomicBool,
    shown: crate::sync::Mutex<Cut>,
}

/// Bytes of one character that wait for the next call.
#[derive(Clone, Copy)]
struct Cut {
    b: [u8; 4],
    n: usize,
}

pub fn console() -> ObjectRef {
    console_of(None, false)
}

fn console_of(of: Option<Tenant>, piped: bool) -> ObjectRef {
    let cut = || crate::sync::Mutex::new(Cut { b: [0; 4], n: 0 });
    Arc::new(Console { of, piped, reading: AtomicU64::new(0), writing: AtomicU64::new(0), typed: cut(), ended: AtomicBool::new(false), shown: cut() })
}

impl Console {
    /// Would a read find an event, or the end?
    fn there(&self, c: &Caller) -> bool {
        match self.of {
            None => (c.typed)(c.row),
            Some((row, life)) => (c.typed)(row) || crate::arch::syscall::slot_gen(row) != life,
        }
    }
}

impl Object for Console {
    fn kind(&self) -> u32 {
        FILE_KIND_CONSOLE
    }

    /// Something was typed, or another event came: only a read tells which.
    fn ready(&self, c: &Caller, want: u32) -> u32 {
        let typed = self.ended.load(Acquire) || self.typed.lock().n > 0 || self.there(c);
        want & if typed { POLL_READ | POLL_WRITE } else { POLL_WRITE }
    }

    fn watch(&self, c: &Caller) {
        childio::typed_watch(self.of.map_or(c.row, |of| of.0), c);
    }

    fn for_child(&self, from: Tenant) -> Option<ObjectRef> {
        let of = self.of.unwrap_or(from);
        Some(console_of(Some(of), self.piped || crate::pipe::window(of).is_some()))
    }

    fn size(&self, c: &Caller) -> Result<u64, i64> {
        let of = self.of.unwrap_or_else(|| (c.row, crate::arch::syscall::slot_gen(c.row)));
        match crate::pipe::window(of) {
            Some(w) => w.ok_or(ENOTTY),
            None if self.piped => Err(ENOTTY), // whoever showed it is gone, or has read it to its end
            None => {
                let (cols, rows) = crate::console::shown_geometry();
                Ok(cols.min(0xFFFF) as u64 | (rows.min(0xFFFF) as u64) << 32)
            }
        }
    }

    fn left(&self, task: u64) {
        Turn::left(&self.reading, task);
        Turn::left(&self.writing, task);
    }

    fn read(&self, c: &Caller, len: usize, out: &mut dyn FnMut(&[u8]) -> Result<(), i64>) -> Result<usize, i64> {
        const MOST: usize = 512;
        let len = len.min(MOST);
        if len == 0 {
            return Ok(0);
        }
        let _one = Turn::ask(&self.reading, c.nowait)?;
        let (mut got, mut have) = ([0u8; MOST + 4], 0); // on the stack: a wait may be the task's end
        let mut put = |b: &[u8], have: &mut usize| {
            got[*have..*have + b.len()].copy_from_slice(b);
            *have += b.len();
        };
        let old = *self.typed.lock();
        put(&old.b[..old.n], &mut have);
        let mut end = self.ended.swap(false, AcqRel);
        while have < len && !end {
            let seen = childio::seen(c);
            let ev = match self.of {
                None => (c.event)(c.row),
                Some(of) => match childio::typed_next(c, of) {
                    Some(ev) => ev,
                    None => {
                        end = true; // nobody types to it any more
                        break;
                    }
                },
            };
            if ev < 0 {
                if have > 0 {
                    break;
                }
                if c.nowait || (c.ending)() {
                    return Err(EAGAIN); // an ending program does not see it
                }
                if self.of.is_some() {
                    childio::sleep(c, seen, crate::futex::NEVER)?;
                } else if (c.wait)() < 0 {
                    return Err(EIO); // a caller with no input of its own
                }
                continue;
            }
            match (ev as u64 >> INPUT_EV_TYPE_SHIFT) & INPUT_EV_TYPE_MASK {
                INPUT_EV_KEY_DOWN if ev as u8 == KEY_EOT => end = true,
                INPUT_EV_KEY_DOWN => put(&[ev as u8], &mut have),
                INPUT_EV_CHAR => {
                    if let Some(ch) = char::from_u32(ev as u32) {
                        put(ch.encode_utf8(&mut [0; 4]).as_bytes(), &mut have);
                    }
                }
                _ => {} // the pointer, a key let go, a window: not text
            }
        }
        let n = have.min(len);
        let mut rest = Cut { b: [0; 4], n: have - n };
        rest.b[..rest.n].copy_from_slice(&got[n..have]);
        *self.typed.lock() = rest;
        self.ended.store(end && n > 0, Release); // the bytes first, the end at the next read
        out(&got[..n]).map(|()| n)
    }

    /// Any bytes: a character cut between two writes is shown when it is whole, and what is no UTF-8 as U+FFFD.
    fn write(&self, c: &Caller, data: &[u8]) -> Result<usize, i64> {
        let data = &data[..data.len().min(64 * 1024)];
        if data.is_empty() {
            return Ok(0);
        }
        let _one = Turn::ask(&self.writing, c.nowait)?;
        let old = *self.shown.lock();
        let mut all = Vec::new();
        all.try_reserve(old.n + data.len()).map_err(|_| ENOMEM)?;
        all.extend_from_slice(&old.b[..old.n]);
        all.extend_from_slice(data);
        let (mut text, mut rest) = (String::new(), Cut { b: [0; 4], n: 0 });
        text.try_reserve(all.len()).map_err(|_| ENOMEM)?;
        let mut left = &all[..];
        while !left.is_empty() {
            match core::str::from_utf8(left) {
                Ok(s) => {
                    text.push_str(s);
                    break;
                }
                Err(e) => {
                    let (good, bad) = left.split_at(e.valid_up_to());
                    text.push_str(core::str::from_utf8(good).unwrap_or(""));
                    let Some(n) = e.error_len() else {
                        rest.n = bad.len();
                        rest.b[..rest.n].copy_from_slice(bad);
                        break;
                    };
                    text.push('\u{FFFD}');
                    left = &bad[n..];
                }
            }
        }
        (c.show)(self.of, data, &text)?;
        *self.shown.lock() = rest;
        Ok(data.len())
    }
}

/// One path argument, from the program's memory: whole, from `/`.
fn path_arg(c: &Caller, ptr: u64, len: u64) -> Result<String, i64> {
    let n = usize::try_from(len).ok().filter(|n| *n <= FILE_PATH_MAX).ok_or(EINVAL)?;
    if n == 0 {
        return Err(ENOENT);
    }
    let mut b = crate::usermem::try_zeroed(n).ok_or(ENOMEM)?;
    c.take_in(&mut b, ptr)?;
    let p = nativefile::full_path(|| crate::startinfo::folder(c.row, &(c.who)()), core::str::from_utf8(&b).map_err(|_| EINVAL)?)?;
    match (c.held)(&p) {
        Some(e) => Err(e),
        None => Ok(p),
    }
}

/// As much of `b` as the program has room for; the answer is its whole length.
fn text_out(c: &Caller, va: u64, len: u64, b: &[u8]) -> Result<i64, i64> {
    c.give_out(va, &b[..b.len().min(usize::try_from(len).unwrap_or(usize::MAX))]).map(|()| b.len() as i64)
}

fn stat_out(c: &Caller, va: u64, len: u64, s: FileStat) -> Result<i64, i64> {
    let n = usize::try_from(len).unwrap_or(usize::MAX).min(FILE_STAT_LEN);
    if n < USER_STAT_LEN {
        return Err(EINVAL);
    }
    let mut b = [0u8; FILE_STAT_LEN];
    b[0..4].copy_from_slice(&s.kind.to_le_bytes());
    b[4..8].copy_from_slice(&s.flags.to_le_bytes());
    for (i, v) in [s.size, s.id, s.modified, s.volume, s.created, s.accessed].into_iter().enumerate() {
        b[8 + i * 8..16 + i * 8].copy_from_slice(&v.to_le_bytes());
    }
    for (i, v) in [s.modified_ns, s.created_ns, s.accessed_ns, 0].into_iter().enumerate() {
        b[56 + i * 4..60 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    c.give_out(va, &b[..n]).map(|()| 0)
}

/// For the part of a call that works on a disk: a busy device is waited for in it (BLKBUSY, SR10274), and a task that is ended
/// meanwhile comes back out of it first (x86; aarch64 has no such scope). Never around a wait for another program.
pub fn disk() -> crate::drivers::block::ParkScope {
    let s = crate::drivers::block::ParkScope::open();
    crate::drivers::block::park_keep();
    s
}

/// The calls of una-abi's NATIVEFILE block.
pub fn syscall(nr: u64, a: [u64; 4], c: &Caller) -> i64 {
    #[cfg(feature = "netstack")]
    if nr == SYS_FILE_CLOSE {
        let c = Caller { nowait: nowait(c.row, a[0]).unwrap_or(true), ..*c };
        if let Some(r) = crate::netstack::calls::close(&c, a[0]) {
            return r; // it waited, which nothing inside a `pause` may
        }
    }
    let mut r = Err(EAGAIN);
    if matches!(nr, SYS_FILE_READ | SYS_FILE_WRITE | SYS_FILE_LOCK) {
        r = fulfil(nr, a, c); // may wait for another program: only its disk part is one
    } else {
        (c.pause)(&mut || r = fulfil(nr, a, c));
    }
    if openobj::REAP_PENDING.load(Acquire) {
        (c.pause)(&mut || { openobj::reap(); }); // a file this call let go, or an ended program's, that nobody names any more
    }
    r.unwrap_or_else(|e| e)
}

fn fulfil(nr: u64, [a0, a1, a2, a3]: [u64; 4], c: &Caller) -> Result<i64, i64> {
    let len = |n: u64| usize::try_from(n).unwrap_or(usize::MAX).min(FILE_IO_MAX);
    let using = |buf| Using::handle(c.row, a0, buf);
    // A call that asks for a file: `no` is the answer of anything else.
    let on_file = |no: i64, f: &dyn Fn(&OpenFile) -> Result<i64, i64>| {
        let u = using(Vec::new())?;
        let _disk = disk();
        u.object().as_file().map_or(Err(no), f)
    };
    let (who, path) = (|| (c.who)(), |p, n| path_arg(c, p, n));
    // The caller, as the handle has it: may it wait?
    let patient = |h| nowait(c.row, h).map(|nowait| Caller { nowait, ..*c });
    match nr {
        SYS_FILE_OPEN => {
            let _disk = disk();
            sweeper_start();
            nativefile::open(c.row, &path(a0, a1)?, a2, &who()).map(|h| h as i64)
        }
        SYS_FILE_READ => {
            let u = using(Vec::new())?;
            let mut out = |b: &[u8]| c.give_out(a1, b);
            match u.object().as_file() {
                Some(f) => {
                    let mut r = Err(EAGAIN);
                    (c.pause)(&mut || {
                        let _disk = disk();
                        r = f.read_at(a3, len(a2), &mut out);
                    });
                    r
                }
                None if a3 != FILE_AT_POS => Err(ESPIPE),
                None => u.object().read(&patient(a0)?, len(a2), &mut out),
            }
            .map(|n| n as i64)
        }
        SYS_FILE_WRITE => {
            let mut b = crate::usermem::try_zeroed(len(a2)).ok_or(ENOMEM)?;
            c.take_in(&mut b, a1)?;
            let u = using(b)?;
            match u.object().as_file() {
                Some(f) => {
                    let mut r = Err(EAGAIN);
                    (c.pause)(&mut || {
                        let _disk = disk();
                        r = f.write_at(a3, u.bytes());
                    });
                    r
                }
                None if a3 != FILE_AT_POS => Err(ESPIPE),
                None => u.object().write(&patient(a0)?, u.bytes()),
            }
            .map(|n| n as i64)
        }
        SYS_FILE_SEEK => on_file(ESPIPE, &|f| f.seek(a1 as i64, a2).map(|n| n as i64)),
        SYS_FILE_STAT => {
            let u = using(Vec::new())?;
            let _disk = disk();
            let s = match u.object().as_file() {
                Some(f) => f.stat()?,
                None => {
                    let k = u.object().kind();
                    let k = if k == FILE_KIND_CONSOLE && u.object().size(c).is_err() { FILE_KIND_PIPE } else { k };
                    FileStat { kind: k, ..FileStat::default() }
                }
            };
            stat_out(c, a1, a2, s)
        }
        SYS_PATH_STAT => {
            let _disk = disk();
            stat_out(c, a2, a3, nativefile::stat_path(&path(a0, a1)?, &who())?)
        }
        SYS_FILE_SET_LEN => on_file(EINVAL, &|f| f.set_len(a1).map(|()| 0)),
        SYS_FILE_LOCK => {
            let u = using(Vec::new())?;
            u.object().as_file().ok_or(EINVAL)?.lock(a1).map(|()| 0)
        }
        SYS_FILE_SET_TIMES => {
            let mut b = [0u8; FILE_TIMES_LEN];
            if a2 != b.len() as u64 {
                return Err(EINVAL);
            }
            c.take_in(&mut b, a1)?;
            // SAFETY: `FileTimes` is plain numbers, of this size: any bytes are one.
            let t: FileTimes = unsafe { core::ptr::read_unaligned(b.as_ptr().cast()) };
            on_file(EINVAL, &|f| f.set_times(&t).map(|kept| kept as i64))
        }
        SYS_FILE_FLAGS => flags(c.row, a0, a1, a2).map(|f| f as i64),
        SYS_FILE_SYNC => on_file(EINVAL, &|f| f.sync()),
        SYS_FILE_CLOSE => close(c.row, a0).map(|()| 0),
        SYS_FILE_DUP => match (get(c.row, a0)?, a1) {
            (o, FILE_DUP_ANY) => install(c.row, o),
            (_, h) if h == a0 => Ok(h),
            (o, h) => install_at(c.row, h, o),
        }
        .map(|h| h as i64),
        SYS_FILE_LIST => on_file(ENOTDIR, &|f| f.list(len(a2), &mut |b| c.give_out(a1, b)).map(|n| n as i64)),
        SYS_FOLDER_MAKE => {
            let _disk = disk();
            nativefile::folder_make(&path(a0, a1)?, &who()).map(|()| 0)
        }
        SYS_FOLDER_REMOVE => {
            let _disk = disk();
            nativefile::folder_remove(&path(a0, a1)?, &who()).map(|()| 0)
        }
        SYS_PATH_RENAME => {
            let _disk = disk();
            nativefile::rename(&path(a0, a1)?, &path(a2, a3)?, &who()).map(|()| 0)
        }
        SYS_PATH_REMOVE => {
            let _disk = disk();
            nativefile::remove(&path(a0, a1)?, &who()).map(|()| 0)
        }
        SYS_FOLDER_GET => text_out(c, a0, a1, crate::startinfo::folder(c.row, &who()).as_bytes()),
        SYS_FOLDER_SET => {
            let _disk = disk();
            let p = path(a0, a1)?;
            if nativefile::stat_path(&p, &who())?.kind != FILE_KIND_FOLDER {
                return Err(ENOTDIR);
            }
            crate::startinfo::folder_set(c.row, p);
            Ok(0)
        }
        SYS_START_INFO => {
            let room = usize::try_from(a2).unwrap_or(usize::MAX);
            crate::startinfo::get(c.row, a0, &who(), room, |at, b| c.give_out(a1.checked_add(at as u64).ok_or(EFAULT)?, b)).map(|n| n as i64)
        }
        _ => Err(ENOSYS),
    }
}
