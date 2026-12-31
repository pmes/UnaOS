// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10795) — where the time of a Linux program goes: its page fills (the disk's part named), its system
//! calls by number, the loader. Kept only while a fixture asks ([`start`]); otherwise one atomic load a call. Every span is
//! wall time: a span in which another thread of the program ran counts that too.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// A page fault of the program (ring 3), file or anonymous, whole.
pub const FAULT: usize = 0;
/// Fills of file pages, by a fault or by the kernel for a system call: the look at the file, and the read of its bytes.
pub const LOOK: usize = 1;
pub const READ: usize = 2;
/// The loader: libraries opened, mapped and relocated.
pub const LOAD: usize = 3;
/// System calls that waited for another program or thread.
pub const WAIT: usize = 4;
/// Questions about a name (`names::of`): answered from memory, and asked of the disk again.
pub const KNOWN: usize = 5;
pub const ASKED: usize = 6;
const PHASES: usize = 7;
const CALLS: usize = 512;

static ON: AtomicBool = AtomicBool::new(false);
static US: [AtomicU64; PHASES] = [const { AtomicU64::new(0) }; PHASES];
static N: [AtomicU64; PHASES] = [const { AtomicU64::new(0) }; PHASES];
static SYS_US: [AtomicU64; CALLS] = [const { AtomicU64::new(0) }; CALLS];
static SYS_N: [AtomicU64; CALLS] = [const { AtomicU64::new(0) }; CALLS];
/// Disk commands given during the calls of a kind; another thread's in the same time count too.
static SYS_DISK: [AtomicU64; CALLS] = [const { AtomicU64::new(0) }; CALLS];
static T0: AtomicU64 = AtomicU64::new(0);
static DISK0: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    crate::hidstall::now_us()
}

/// Commands the SATA driver has given its disks this boot.
fn commands() -> u64 {
    #[cfg(feature = "ahci")]
    return crate::drivers::ahci::dongle::reads(None);
    #[cfg(not(feature = "ahci"))]
    0
}

/// A span of `phase`, ended when dropped.
pub struct Span(usize, u64);

pub fn span(phase: usize) -> Option<Span> {
    ON.load(Relaxed).then(|| Span(phase, now()))
}

impl Span {
    /// It counts for `phase` after all.
    pub fn becomes(&mut self, phase: usize) {
        self.0 = phase;
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        US[self.0].fetch_add(now().saturating_sub(self.1), Relaxed);
        N[self.0].fetch_add(1, Relaxed);
    }
}

/// The deepest any program's kernel stack has been since it was last asked, and that stack's size (REVIEW-sched M4): read off the paint of a
/// witness build when a task ends by itself; one that is killed is not read.
static STACK_HIGH: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static STACK_OF: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

pub fn note_stack() {
    #[cfg(feature = "witness")]
    if let Some((_, high, size)) = crate::arch::sched::current_stack_high() {
        STACK_HIGH.fetch_max(high, Relaxed);
        STACK_OF.store(size, Relaxed);
    }
}

/// `(deepest, of)`, in bytes, and begin again.
pub fn stack() -> (usize, usize) {
    (STACK_HIGH.swap(0, Relaxed), STACK_OF.load(Relaxed))
}

/// A save's time by what the save was at, and by the kind of call that made it (LEDGER SR10884). Only the task that holds the volume's commit
/// ticket saves, so one place for the save of now is enough. A save by a task that is in no Linux call goes under `KERNEL_OWN`.
const PARTS: usize = 6;
const PART_NAMES: [&str; PARTS] = ["", "op", "stage", "write", "flip", "flush"];
const FLUSH: usize = 5;
const KERNEL_OWN: u64 = 509;
static PART_US: [[AtomicU64; PARTS]; CALLS] = [const { [const { AtomicU64::new(0) }; PARTS] }; CALLS];
static PART_N: [[AtomicU64; PARTS]; CALLS] = [const { [const { AtomicU64::new(0) }; PARTS] }; CALLS];
/// The part and its start, the kind of call and the task of the save of now; part 0 = none.
static NOW: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The call each task is in, `task << 16 | kind`, by the task's number; two tasks in one place: the later one counts.
static IN: [AtomicU64; 256] = [const { AtomicU64::new(0) }; 256];

fn task() -> u64 {
    crate::arch::sched::current_id().unwrap_or(0)
}

/// The save of this task is at part `n` now (`fs::unafs`'s `phase`): 1 the change itself, 2 its stage, 3 the write, 4 the flip, 0 it ended.
pub fn part(n: usize) {
    if !ON.load(Relaxed) {
        return;
    }
    let (t, was) = (now(), NOW[0].swap(n as u64, Relaxed) as usize);
    let t0 = NOW[1].swap(t, Relaxed);
    if was != 0 {
        PART_US[NOW[2].load(Relaxed) as usize][was].fetch_add(t.saturating_sub(t0), Relaxed);
    } else {
        let me = task();
        let c = IN[me as usize % IN.len()].load(Relaxed);
        NOW[2].store(if c != 0 && c >> 16 == me { (c & 0xffff).min(CALLS as u64 - 1) } else { KERNEL_OWN }, Relaxed);
        NOW[3].store(me, Relaxed);
    }
    if n != 0 {
        PART_N[NOW[2].load(Relaxed) as usize][n].fetch_add(1, Relaxed);
    }
}

/// A flush of the volume's disk inside a save; its time is in the save's part as well.
pub fn flush<R>(f: impl FnOnce() -> R) -> R {
    if !ON.load(Relaxed) || NOW[0].load(Relaxed) == 0 || NOW[3].load(Relaxed) != task() {
        return f();
    }
    let t0 = now();
    let r = f();
    let k = NOW[2].load(Relaxed) as usize;
    PART_US[k][FLUSH].fetch_add(now().saturating_sub(t0), Relaxed);
    PART_N[k][FLUSH].fetch_add(1, Relaxed);
    r
}

/// The clock and the disk commands so far, at a system call's start (0 = not kept).
pub fn call_t0() -> (u64, u64) {
    if ON.load(Relaxed) { (now(), commands()) } else { (0, 0) }
}

/// This task is in a call of `kind`.
pub fn inside(kind: u64) {
    if ON.load(Relaxed) {
        let me = task();
        IN[me as usize % IN.len()].store(me << 16 | kind & 0xffff, Relaxed);
    }
}

/// An `open` that may make its file is counted apart: it changes the volume, and one that may not is only a look.
const OPEN_MAKES: u64 = 510;
const OPENAT_MAKES: u64 = 511;

pub fn kind(nr: u64, a1: u64, a2: u64) -> u64 {
    match nr {
        2 if a1 & 0o100 != 0 => OPEN_MAKES,
        257 if a2 & 0o100 != 0 => OPENAT_MAKES,
        nr => nr,
    }
}

pub fn call(nr: u64, (t0, disk0): (u64, u64), waited: bool) {
    if t0 == 0 {
        return;
    }
    let me = task();
    IN[me as usize % IN.len()].store(0, Relaxed);
    let us = now().saturating_sub(t0);
    if waited {
        US[WAIT].fetch_add(us, Relaxed);
        N[WAIT].fetch_add(1, Relaxed);
    } else if let (Some(u), Some(n)) = (SYS_US.get(nr as usize), SYS_N.get(nr as usize)) {
        u.fetch_add(us, Relaxed);
        n.fetch_add(1, Relaxed);
        SYS_DISK[nr as usize].fetch_add(commands().saturating_sub(disk0), Relaxed);
    }
}

/// `fork`, `vfork`, `clone` and `clone3` answered -EAGAIN: a limit on programs or threads was met.
static AGAIN: AtomicU64 = AtomicU64::new(0);

pub fn refused(nr: u64, rc: i64) {
    if rc == -11 && matches!(nr, 56 | 57 | 58 | 435) {
        AGAIN.fetch_add(1, Relaxed);
    }
}

pub fn again() -> u64 {
    AGAIN.load(Relaxed)
}

pub fn start() {
    AGAIN.store(0, Relaxed);
    for a in US.iter().chain(&N).chain(&SYS_US).chain(&SYS_N).chain(&SYS_DISK).chain(PART_US.iter().flatten()).chain(PART_N.iter().flatten()).chain(&NOW).chain(&IN) {
        a.store(0, Relaxed);
    }
    DISK0.store(commands(), Relaxed);
    T0.store(now(), Relaxed);
    ON.store(true, Relaxed);
}

/// Stop, print the table and answer the disk commands: `[linuxabi] cost what=… total_ms=…`, then the sixteen dearest system calls.
pub fn stop(what: &str) -> u64 {
    ON.store(false, Relaxed);
    let disk = commands().saturating_sub(DISK0.load(Relaxed));
    let total = now().saturating_sub(T0.load(Relaxed));
    let ms = |p: usize| US[p].load(Relaxed) / 1000;
    let n = |p: usize| N[p].load(Relaxed);
    let calls_us: u64 = SYS_US.iter().map(|a| a.load(Relaxed)).sum();
    let calls_n: u64 = SYS_N.iter().map(|a| a.load(Relaxed)).sum();
    serial_println!(
        "[linuxabi] cost what={} total_ms={} faults={}:{}ms fill_look={}:{}ms fill_read={}:{}ms load={}:{}ms calls={}:{}ms waits={}:{}ms names_known={}:{}ms names_asked={}:{}ms disk_commands={}",
        what, total / 1000, n(FAULT), ms(FAULT), n(LOOK), ms(LOOK), n(READ), ms(READ), n(LOAD), ms(LOAD), calls_n, calls_us / 1000, n(WAIT), ms(WAIT),
        n(KNOWN), ms(KNOWN), n(ASKED), ms(ASKED),
        disk
    );
    let mut top: alloc::vec::Vec<(u64, usize)> = SYS_US.iter().enumerate().map(|(i, a)| (a.load(Relaxed), i)).filter(|e| e.0 >= 1000).collect();
    top.sort_unstable_by(|a, b| b.cmp(a));
    let name = |nr: usize| match nr as u64 {
        OPEN_MAKES => "open+O_CREAT",
        OPENAT_MAKES => "openat+O_CREAT",
        KERNEL_OWN => "the kernel's own",
        nr => super::sys_name(nr),
    };
    for (us, nr) in top.into_iter().take(16) {
        let name = name(nr);
        let calls = SYS_N[nr].load(Relaxed);
        serial_println!("[linuxabi] cost   {}({}) n={} ms={} us_each={} disk_commands={}", name, nr, calls, us / 1000, us / calls.max(1), SYS_DISK[nr].load(Relaxed));
    }
    // `rest`: the call's time outside its saves: the name looked up, the wait for another's save, the answer.
    let mut saves: alloc::vec::Vec<(u64, usize)> = PART_US.iter().enumerate().map(|(i, p)| (p[1..FLUSH].iter().map(|a| a.load(Relaxed)).sum(), i)).filter(|e| e.0 > 0).collect();
    saves.sort_unstable_by(|a, b| b.cmp(a));
    for (us, nr) in saves {
        let mut l = alloc::string::String::new();
        for p in 1..PARTS {
            let _ = core::fmt::Write::write_fmt(&mut l, format_args!(" {}={}:{}ms", PART_NAMES[p], PART_N[nr][p].load(Relaxed), PART_US[nr][p].load(Relaxed) / 1000));
        }
        serial_println!("[linuxabi] cost   saves of {}({}) ms={}{} rest_ms={}", name(nr), nr, us / 1000, l, SYS_US[nr].load(Relaxed).saturating_sub(us) / 1000);
    }
    serial_println!("[linuxabi] cost   ranges_at_most={}", super::vm::VMAS_PEAK.swap(0, Relaxed));
    let (high, of) = stack();
    serial_println!("[linuxabi] cost   kernel_stack_high={} of={} left={}", high, of, of.saturating_sub(high));
    super::pages::say(what);
    disk
}
