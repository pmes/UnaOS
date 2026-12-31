// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! LINUXABI2 — open file descriptions (shared across `dup`/`fork` via `Arc<Desc>`), pipes, and the stdin/stdout
//! plumbing between a Linux process and the shell verb that is running it.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

pub const PIPE_CAP: usize = 64 * 1024;
pub const O_NONBLOCK: u32 = 0o4000;
pub const O_APPEND: u32 = 0o2000;
/// `O_SYNC` with `O_DSYNC` in it. Every commit is on the medium when its call answers today, so the flag changes nothing; it is kept
/// (and `F_GETFL` says it) so that no later change to when a commit lands can miss it (LEDGER SR10929, M4).
pub const O_SYNC: u32 = 0o4010000;

/// A 64 KiB kernel ring. `readers`/`writers` count live DESCRIPTIONS (not fds): the last writer's drop is EOF.
pub struct Pipe {
    pub buf: crate::sync::Mutex<VecDeque<u8>>,
    pub readers: AtomicUsize,
    pub writers: AtomicUsize,
    /// All it may hold, on the books of the program that made it.
    _kept: super::Charge,
}

impl Pipe {
    /// An empty one with a reader and a writer.
    pub fn new(kept: super::Charge) -> Arc<Pipe> {
        Arc::new(Pipe { buf: crate::sync::Mutex::new(VecDeque::new()), readers: AtomicUsize::new(1), writers: AtomicUsize::new(1), _kept: kept })
    }

    /// `write` of `v`, by `nb` without waiting: the bytes taken, or the errno. The first write takes the whole buffer, exactly what the
    /// pipe is charged with, or is refused; no later one asks the kernel heap (SR10936, SR10974).
    pub fn push(&self, v: &[u8], nb: bool) -> i64 {
        const EPIPE: i64 = 32;
        const EAGAIN: i64 = 11;
        const ENOMEM: i64 = 12;
        if self.readers.load(Ordering::Acquire) == 0 {
            return -EPIPE;
        }
        let mut b = lk(&self.buf);
        if b.capacity() == 0 && (!super::vm::heap_has(PIPE_CAP) || b.try_reserve_exact(PIPE_CAP).is_err()) {
            return -ENOMEM;
        }
        let n = v.len().min(PIPE_CAP.saturating_sub(b.len()));
        if n == 0 {
            return if nb { -EAGAIN } else { super::sys::RETRY };
        }
        b.extend(v[..n].iter().copied());
        n as i64
    }
}

pub enum Kind {
    /// The shell window: reads pop a line from [`STDIN`], writes go to serial + [`OUT`].
    Console,
    /// SELFBUILD3: no slurped copy — every read/write/mmap goes to the VFS by `path` (all descriptions see one file).
    File { path: String, pos: u64, read: bool, write: bool, pin: crate::fs::openobj::ObjRef }, // PATHAUTH3 R2.5: the object opened, by identity
    Dir { path: String, ents: Vec<(String, bool)>, pos: usize, pin: crate::fs::openobj::ObjRef, kept: super::Charge }, // PATHAUTH3 R2.14: the directory opened, by identity
    PipeR(Arc<Pipe>),
    PipeW(Arc<Pipe>),
    /// SELFBUILD2: eventfd / epoll / AF_UNIX socket end (`sys3.rs`).
    Ext(super::sys3::Ext),
}

pub struct Desc {
    pub k: crate::sync::Mutex<Kind>,
    pub flags: AtomicU32,
    /// The resets of the file's disk that this description has been told of (`sys::losses`).
    pub seen: AtomicU32,
    /// A call that goes by the file's place and moves it is under way ([`Desc::turn`]).
    going: AtomicBool,
}

/// The turn of [`Desc::turn`], given back when dropped.
pub struct Turn<'a>(&'a Desc);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.going.store(false, Ordering::Release);
    }
}

impl Desc {
    /// The file's place belongs to one call at a time, as under Linux's `f_pos_lock`. `None`: another thread's call has it, ask again.
    /// It is not a lock: `k` is never held while a disk is asked (SR10885).
    pub fn turn(&self) -> Option<Turn<'_>> {
        self.going.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).ok().map(|_| Turn(self))
    }
    pub fn new(k: Kind, flags: u32) -> Arc<Desc> {
        let seen = match &k {
            Kind::File { pin, .. } | Kind::Dir { pin, .. } => super::sys::losses(pin),
            _ => 0,
        };
        Arc::new(Desc { k: crate::sync::Mutex::new(k), flags: AtomicU32::new(flags), seen: AtomicU32::new(seen), going: AtomicBool::new(false) })
    }
    pub fn nonblock(&self) -> bool {
        self.flags.load(Ordering::Relaxed) & O_NONBLOCK != 0
    }
}

impl Drop for Desc {
    fn drop(&mut self) {
        super::sys3::flock_drop(self as *const Desc as usize); // SELFBUILD2: an open description's flocks die with it
        match self.k.get_mut() {
            Kind::PipeR(p) => {
                p.readers.fetch_sub(1, Ordering::AcqRel);
            }
            Kind::PipeW(p) => {
                p.writers.fetch_sub(1, Ordering::AcqRel);
            }
            _ => {}
        }
    }
}

/// A fresh pipe: `(read end, write end)`.
pub fn new_pipe(flags: u32, kept: super::Charge) -> (Arc<Desc>, Arc<Desc>) {
    let p = Pipe::new(kept);
    (Desc::new(Kind::PipeR(p.clone()), flags), Desc::new(Kind::PipeW(p), flags))
}

#[derive(Clone)]
pub struct FdEnt {
    pub d: Arc<Desc>,
    pub cloexec: bool,
}

// ---------------------------------------------------------------------------------------------
// stdin / stdout of the foreground Linux session
// ---------------------------------------------------------------------------------------------

/// Lines typed (or injected by a test) for `read(0)`. Each entry ends in `\n`.
pub static STDIN: crate::sync::Mutex<VecDeque<u8>> = crate::sync::Mutex::new(VecDeque::new());
/// Everything the session wrote to fd 1/2 and has not yet been shown in the shell window / captured.
pub static OUT: crate::sync::Mutex<Vec<u8>> = crate::sync::Mutex::new(Vec::new());

pub fn stdin_push(bytes: &[u8]) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut q = STDIN.lock();
        for &b in bytes {
            if q.len() < 64 * 1024 {
                q.push_back(b);
            }
        }
    });
}

pub fn stdin_has_data() -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| !STDIN.lock().is_empty())
}

/// What was typed and not read goes (`TCSETSF`), an end of input too.
pub fn stdin_clear() {
    x86_64::instructions::interrupts::without_interrupts(|| STDIN.lock().clear());
    let _ = stdin_eof_take();
}

/// Pop up to `max` bytes, stopping after the first `\n` where the terminal keeps lines (tty.rs).
pub fn stdin_take_line(max: usize) -> Vec<u8> {
    let lines = super::tty::now().has(super::tty::ICANON);
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut q = STDIN.lock();
        let mut v = Vec::new();
        while v.len() < max {
            match q.pop_front() {
                Some(b) => {
                    v.push(b);
                    if lines && b == b'\n' {
                        break;
                    }
                }
                None => break,
            }
        }
        v
    })
}

/// The most of it that is kept: past that the older half goes.
const OUT_MOST: usize = 256 * 1024;

/// Its room, taken once, before a program starts: [`out_push`] asks the heap for nothing (SR10931, and SR10930's finding 16). `false` =
/// there is none, and the program does not start.
pub fn out_room() -> bool {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut o = OUT.lock();
        let n = o.len();
        o.try_reserve_exact(OUT_MOST - n).is_ok()
    })
}

const LOST: &[u8] = b"\n(some output was lost here: it came faster than it was shown)\n";

pub fn out_push(bytes: &[u8]) {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut o = OUT.lock();
        let most = OUT_MOST.min(o.capacity());
        let all = bytes.len();
        let bytes = &bytes[all.saturating_sub(most / 2)..];
        let lost = o.len() + bytes.len() > most || bytes.len() < all;
        if lost && most > 4 * LOST.len() {
            // The older half goes, and in its place stands that something is missing (SR11024). Within the room there is.
            let old = o.len() - o.len().min(most / 2 - LOST.len());
            o.drain(..old);
            o.extend_from_slice(LOST);
            if bytes.len() == all {
                o.rotate_right(LOST.len());
            }
        }
        o.extend_from_slice(bytes);
    });
}

/// The oldest of it into `to`, whole characters: how many bytes.
pub fn out_take(to: &mut [u8]) -> usize {
    x86_64::instructions::interrupts::without_interrupts(|| {
        let mut o = OUT.lock();
        let mut n = o.len().min(to.len());
        let cut = n;
        while n < o.len() && o[n] & 0xC0 == 0x80 && n + 3 > cut && n > 1 {
            n -= 1;
        }
        to[..n].copy_from_slice(&o[..n]);
        o.drain(..n);
        n
    })
}

/// How many bytes wait to be shown.
pub fn out_len() -> usize {
    x86_64::instructions::interrupts::without_interrupts(|| OUT.lock().len())
}

pub fn out_clear() {
    x86_64::instructions::interrupts::without_interrupts(|| OUT.lock().clear());
}

/// Lock that never spins against a PREEMPTED holder on this core (IF can be open after a `yield_now` inside a syscall): on contention,
/// yield and retry. The waiter may hold its process's lock, and a task that is ended while it is off the core drops nothing: that lock
/// would stay taken and the program's memory lost (SR10940). So it is not ended here but at its call's next kill boundary; the holder's
/// hold is short, as no disk is asked under a descriptor's lock. After [`BOUND_MS`](crate::fs::diskwait::BOUND_MS) it may be ended all
/// the same: then the holder is gone, and nobody gives the lock back.
pub fn lk<T>(m: &crate::sync::Mutex<T>) -> crate::sync::MutexGuard<'_, T, spin::Spin> {
    let (mut kept, mut t0) = (None, 0);
    loop {
        if let Some(g) = m.try_lock() {
            return g;
        }
        let now = crate::arch::ms();
        if t0 == 0 {
            t0 = now.max(1);
            kept = Some(crate::fs::diskwait::kept());
        } else if now > t0 + crate::fs::diskwait::BOUND_MS {
            kept = None;
        }
        let _ = &kept;
        crate::arch::sched::yield_now();
    }
}

// ---- LINUXABI3 M5: Ctrl-D on an empty line = end of file on stdin (one `read(0)` returns 0, like a tty) ----
static STDIN_EOF: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub fn stdin_eof_set() {
    STDIN_EOF.store(true, core::sync::atomic::Ordering::Release);
}

pub fn stdin_eof_pending() -> bool {
    STDIN_EOF.load(core::sync::atomic::Ordering::Acquire)
}

/// Consume a pending EOF (the read that sees it returns 0).
pub fn stdin_eof_take() -> bool {
    STDIN_EOF.swap(false, core::sync::atomic::Ordering::AcqRel)
}
