#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// WAITPID: WAITPID.ELF, a program that starts children with SYS_SPAWN_PATH and reads how they ended with SYS_WAIT_PID
// (una-abi's WAITPID block). `tests waitpid` launches it and reads its exit status. argv[1] picks the part it plays:
//
//   io, and its children: io.rs
//   walltime      the time of day, before and after somebody sets it: wall.rs
//   legs          the parent: every leg below, one `[waitpid] leg=...` line each, then exit(ran << 16 | passed)
//   exit <hex>    end with that value
//   spend <how>   use SPEND_BYTES and SPEND_NS, say so, and end as `how` says with a second thread still running
//   nap <ms> <hex>   sleep, then end with that value
//   hang          sleep again and again; only a kill ends it
//   fault         store through a null pointer
//   say <hex>     write SAID to the console handle, then end with that value
//   nest          start a `nap` child, do not wait for it, end with its pid
//   leave         start three children, let them end, end without collecting them
//   crowd <hex>   start a thread that never ends, then end the program with that value
//   deputy <hex>  start a thread that ends the program with that value while this one waits for it
//   relay         ask at once whether a launcher reads this program's output, start `say`, and if one does pass on what
//                 `say` wrote; end with 1 if one does, 0 if not
//   waiter        start a `nap` child and sleep in SYS_WAIT_PID until it ends (the kernel test kills it there)
mod io;
mod wall;
use core::sync::atomic::{AtomicU64, Ordering};
use una_abi::{
    SpawnArg, WaitStatus, EACCES, EAGAIN, ECHILD, EFAULT, EINVAL, SPAWN_PIPE, SYS_EXIT, SYS_GETINFO, SYS_KILL, SYS_PIPE_READ,
    SYS_SLEEP_MS, SYS_SPAWN_PATH, SYS_THREAD_JOIN, SYS_QUERY_NUM, SYS_THREAD_START, SYS_WAIT_PID, SYS_WRITE, SYS_YIELD, WAIT_EXITED,
    PROT_READ, PROT_WRITE, QUERY_BOOT_NS, QUERY_CPU_NS, QUERY_PEAK_BYTES, SYS_MAP, SYS_UNMAP, WAIT_FAULTED, WAIT_KILLED, WAIT_NOHANG,
    WAIT_USAGE, WaitUsage,
};

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let r: u64;
    unsafe { core::arch::asm!("svc #0", inout("x0") a0 => r, in("x1") a1, in("x2") a2, in("x3") a3, in("x8") n, options(nostack)) };
    r as i64
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let r: u64;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a0 => _, inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _, inlateout("r10") a3 => _, lateout("rcx") _, lateout("r11") _, lateout("r8") _,
            lateout("r9") _, options(nostack))
    };
    r as i64
}

/// The kernel's answer, negative = errno.
#[inline(never)]
fn sys(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    unsafe { sys4(n, a0, a1, a2, a3) }
}

fn exit(code: u64) -> ! {
    sys(SYS_EXIT, code, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// Nanoseconds since boot.
fn now() -> u64 {
    sys(SYS_QUERY_NUM, QUERY_BOOT_NS, 0, 0, 0) as u64
}

/// By the clock: SYS_SLEEP_MS comes back at once on a machine whose timer does not tick (QEMU's raspi4b).
fn nap(ms: u64) {
    let t = now();
    while now() - t < ms * 1_000_000 {
        sys(SYS_SLEEP_MS, ms, 0, 0, 0);
    }
}

/// This program's pid, 0 if the kernel does not say.
fn own_pid() -> i64 {
    let mut info = [0u64; 2]; // `UserInfo`: pid, ticks
    match sys(SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) {
        // SAFETY: `info` is a live local; read as the kernel left it.
        0 => unsafe { core::ptr::read_volatile(&info[0]) as i64 },
        _ => 0,
    }
}

/// The console handle (index 1, endowed at launch).
const CONSOLE: u64 = 1;
/// Where the image stages this program.
const PATH: &[u8] = b"/apps/WAITPID.ELF";
/// What the `say` child writes.
const SAID: &[u8] = b"waitpid child speaks\n";
/// A value no 32-bit status can hold.
const BIG: u64 = 0x8123_4567_89AB_CDEF;
/// What a `WaitStatus` holds before the kernel writes it.
const UNSET: WaitStatus = WaitStatus { kind: 0xAAAA_AAAA, rsv: 0xAAAA_AAAA, code: 0xAAAA_AAAA_AAAA_AAAA };

struct Line {
    b: [u8; 192],
    n: usize,
}
impl Line {
    fn new() -> Line {
        Line { b: [0; 192], n: 0 }
    }
    fn put(&mut self, s: &[u8]) -> &mut Line {
        for &c in s {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
        self
    }
    fn dec(&mut self, v: i64) -> &mut Line {
        if v < 0 {
            self.put(b"-");
        }
        let mut u = v.unsigned_abs();
        let mut d = [0u8; 20];
        let mut i = d.len();
        loop {
            i -= 1;
            d[i] = b'0' + (u % 10) as u8;
            u /= 10;
            if u == 0 {
                break;
            }
        }
        self.put(&d[i..])
    }
    fn hex(&mut self, v: u64) -> &mut Line {
        let mut d = [0u8; 16];
        self.put(b"0x").put(hex(v, &mut d))
    }
    fn flush(&mut self) {
        self.put(b"\n");
        sys(SYS_WRITE, CONSOLE, self.b.as_ptr() as u64, self.n as u64, 0);
        self.n = 0;
    }
}

/// `v` in hex, no prefix.
fn hex(v: u64, d: &mut [u8; 16]) -> &[u8] {
    let mut u = v;
    let mut i = d.len();
    loop {
        i -= 1;
        d[i] = b"0123456789abcdef"[(u & 15) as usize];
        u >>= 4;
        if u == 0 {
            break;
        }
    }
    &d[i..]
}

fn unhex(s: &[u8]) -> u64 {
    s.iter().fold(0, |v, &c| v << 4 | (c as char).to_digit(16).unwrap_or(0) as u64)
}

/// argv[i] from the kernel-written args page, or from SYS_START_INFO when the page has none (empty when absent).
fn arg(i: usize) -> &'static [u8] {
    let va = una_abi::USER_ARGS_VA;
    // SAFETY: the launcher maps this process's 4 KiB args page (ring-3 read-only) at `USER_ARGS_VA`.
    let page = unsafe { core::slice::from_raw_parts(va as *const u8, 4096) };
    let word = match una_abi::Args::parse(page, va) {
        Some(a) if a.argc() > 0 => a.get(i),
        _ => io::started_with(una_abi::START_ARGS).split(|c| *c == 0).nth(i),
    };
    word.unwrap_or(b"")
}

/// Start this program again with `words` after its name. The pid, or -errno.
fn start(words: &[&[u8]], flags: u64) -> i64 {
    let mut v = [SpawnArg { ptr: PATH.as_ptr() as u64, len: PATH.len() as u64 }; 4];
    let mut n = 1;
    for w in words {
        v[n] = SpawnArg { ptr: w.as_ptr() as u64, len: w.len() as u64 };
        n += 1;
    }
    sys(SYS_SPAWN_PATH, PATH.as_ptr() as u64, PATH.len() as u64, v.as_ptr() as u64, n as u64 | flags)
}

/// SYS_WAIT_PID into a fresh record.
fn wait(pid: i64, flags: u64) -> (i64, WaitStatus) {
    let mut st = UNSET;
    let rc = sys(SYS_WAIT_PID, pid as u64, &mut st as *mut WaitStatus as u64, flags, 0);
    // SAFETY: `st` is a live local; read as the kernel left it.
    (rc, unsafe { core::ptr::read_volatile(&st) })
}

fn is(r: &(i64, WaitStatus), kind: u32, code: u64) -> bool {
    r.0 == 0 && r.1.kind == kind && r.1.rsv == 0 && r.1.code == code
}

/// A refused call answered `errno` and left the record as it was.
fn refused(r: &(i64, WaitStatus), errno: i64) -> bool {
    r.0 == errno && r.1.kind == UNSET.kind && r.1.rsv == UNSET.rsv && r.1.code == UNSET.code
}

/// What a leg answers: `None` = it could not run (a child did not start).
type Leg = Option<bool>;

/// Say one result: the leg, the pid, the call's answer and record.
fn say(name: &[u8], step: &[u8], pid: i64, r: &(i64, WaitStatus)) {
    let mut l = Line::new();
    l.put(b"[waitpid] leg=").put(name).put(b" step=").put(step).put(b" pid=").dec(pid).put(b" rc=").dec(r.0);
    if r.0 == 0 {
        l.put(b" kind=").dec(r.1.kind as i64).put(b" code=").hex(r.1.code);
    }
    l.flush();
}

/// Start a child for leg `name`, or say why not.
fn child(name: &[u8], words: &[&[u8]], flags: u64) -> Option<i64> {
    let pid = start(words, flags);
    if pid <= 0 {
        Line::new().put(b"[waitpid] leg=").put(name).put(b" spawn refused rc=").dec(pid).flush();
        return None;
    }
    Some(pid)
}

/// Start `words`, wait for it in the kernel, and compare how it ended.
fn ends(name: &[u8], words: &[&[u8]], kind: u32, code: u64) -> Leg {
    let pid = child(name, words, 0)?;
    let r = wait(pid, 0);
    say(name, b"wait", pid, &r);
    Some(is(&r, kind, code))
}

fn leg_zero() -> Leg {
    ends(b"zero", &[b"exit", b"0"], WAIT_EXITED, 0)
}

fn leg_big() -> Leg {
    let mut d = [0u8; 16];
    ends(b"big", &[b"exit", hex(BIG, &mut d)], WAIT_EXITED, BIG)
}

/// NOHANG while the child runs, then the sleeping wait, then a second collection, then a second NOHANG.
fn leg_block(out: &mut [Leg; LEGS]) {
    let Some(pid) = child(b"block", &[b"nap", b"800", b"7"], 0) else { return };
    let r = wait(pid, WAIT_NOHANG);
    say(b"nohang", b"running", pid, &r);
    out[NOHANG] = Some(refused(&r, EAGAIN));
    let r = wait(pid, 0);
    say(b"block", b"wait", pid, &r);
    out[BLOCK] = Some(is(&r, WAIT_EXITED, 7));
    let (a, b) = (wait(pid, 0), wait(pid, WAIT_NOHANG));
    say(b"twice", b"again", pid, &a);
    out[TWICE] = Some(refused(&a, ECHILD) && refused(&b, ECHILD));
}

/// A pid that is no child of this program: itself, none, and a child's child that still runs.
fn leg_stranger() -> Leg {
    let nest = child(b"stranger", &[b"nest"], 0)?;
    let r = wait(nest, 0);
    say(b"stranger", b"nest", nest, &r);
    if r.0 == 0 && r.1.code == 0 {
        return None; // the child could not start its own child
    }
    let grand = if r.0 == 0 { r.1.code as i64 } else { 0 };
    let g = wait(grand, WAIT_NOHANG);
    say(b"stranger", b"grandchild", grand, &g);
    let own = [wait(own_pid(), 0), wait(0, 0), wait(i64::MAX, 0)];
    Some(own_pid() != 0 && is(&r, WAIT_EXITED, grand as u64) && refused(&g, ECHILD) && own.iter().all(|o| refused(o, ECHILD)))
}

/// Bad out pointers: null, this program's code page (read-only), a kernel address, a range that wraps. Then the good one.
fn leg_pointer() -> Leg {
    let pid = child(b"pointer", &[b"exit", b"9"], 0)?;
    nap(300);
    let mut ok = true;
    for p in [0, main_entry as *const () as u64, 0xFFFF_8000_0000_0000, u64::MAX - 7] {
        let rc = sys(SYS_WAIT_PID, pid as u64, p, 0, 0);
        Line::new().put(b"[waitpid] leg=pointer step=bad out=").hex(p).put(b" rc=").dec(rc).flush();
        ok &= rc == EFAULT;
    }
    let r = wait(pid, 0);
    say(b"pointer", b"good", pid, &r);
    Some(ok && is(&r, WAIT_EXITED, 9))
}

/// A flag the call does not define is refused and collects nothing.
fn leg_flags() -> Leg {
    let pid = child(b"flags", &[b"exit", b"a"], 0)?;
    let (a, b) = (wait(pid, 1 << 2), wait(pid, WAIT_NOHANG | 1 << 63));
    say(b"flags", b"unknown", pid, &a);
    let r = wait(pid, 0);
    say(b"flags", b"good", pid, &r);
    Some(refused(&a, EINVAL) && refused(&b, EINVAL) && is(&r, WAIT_EXITED, 10))
}

fn leg_killed() -> Leg {
    let pid = child(b"killed", &[b"hang"], SPAWN_PIPE)?;
    nap(200);
    let k = sys(SYS_KILL, pid as u64, 0, 0, 0);
    if k != 0 {
        Line::new().put(b"[waitpid] leg=killed SYS_KILL rc=").dec(k).flush();
        return None;
    }
    let r = wait(pid, 0);
    say(b"killed", b"wait", pid, &r);
    Some(is(&r, WAIT_KILLED, 0))
}

/// The vector of a store through a null pointer: x86_64 #PF, aarch64 a data abort from EL0 (ESR_EL1.EC).
#[cfg(target_arch = "x86_64")]
const NULL_STORE: u64 = 14;
#[cfg(target_arch = "aarch64")]
const NULL_STORE: u64 = 0x24;

fn leg_fault() -> Leg {
    ends(b"fault", &[b"fault"], WAIT_FAULTED, NULL_STORE)
}

/// Rounds of start-and-collect run while one record stays uncollected.
const ROUNDS: usize = 16;

fn leg_reuse() -> Leg {
    let kept = child(b"reuse", &[b"exit", b"b"], 0)?;
    let mut ok = true;
    for _ in 0..ROUNDS {
        let pid = child(b"reuse", &[b"exit", b"0"], 0)?;
        ok &= pid != kept && is(&wait(pid, 0), WAIT_EXITED, 0);
    }
    let r = wait(kept, 0);
    say(b"reuse", b"kept", kept, &r);
    Some(ok && is(&r, WAIT_EXITED, 11))
}

/// Read `pid`'s pipe to its end: the bytes, and whether the end was seen.
fn drain(pid: i64, got: &mut [u8; 64]) -> (usize, bool) {
    let mut n = 0;
    for _ in 0..200 {
        match sys(SYS_PIPE_READ, pid as u64, got[n..].as_mut_ptr() as u64, (got.len() - n) as u64, 0) {
            0 => return (n, true),
            EAGAIN => nap(10),
            k if k > 0 => n += k as usize,
            _ => break,
        }
    }
    (n, false)
}

fn leg_pipe() -> Leg {
    let pid = child(b"pipe", &[b"say", b"3"], SPAWN_PIPE)?;
    let r = wait(pid, 0);
    say(b"pipe", b"wait", pid, &r);
    let mut got = [0u8; 64];
    let (n, eof) = drain(pid, &mut got);
    Line::new().put(b"[waitpid] leg=pipe step=read bytes=").dec(n as i64).put(b" eof=").dec(eof as i64).flush();
    Some(is(&r, WAIT_EXITED, 3) && eof && &got[..n] == SAID)
}

/// SYS_EXIT ends the program, not one thread of it: from the first thread with another still running, and from another.
fn leg_threads() -> Leg {
    let a = ends(b"threads", &[b"crowd", b"5"], WAIT_EXITED, 5)?;
    let b = ends(b"threads", &[b"deputy", b"6"], WAIT_EXITED, 6)?;
    Some(a && b)
}

/// A child that ends with three uncollected children of its own. The kernel test counts the records after.
fn leg_leave() -> Leg {
    ends(b"leave", &[b"leave"], WAIT_EXITED, 3)
}

/// A child that starts its own child at once: it must find its pipe there, and what its child wrote comes through it.
fn leg_relay() -> Leg {
    let (mut knew, mut whole) = (0, 0);
    for _ in 0..ROUNDS {
        let pid = child(b"relay", &[b"relay"], SPAWN_PIPE)?;
        let mut got = [0u8; 64];
        let (n, eof) = drain(pid, &mut got);
        whole += (eof && &got[..n] == SAID) as usize;
        knew += is(&wait(pid, 0), WAIT_EXITED, 1) as usize;
    }
    Line::new().put(b"[waitpid] leg=relay rounds=").dec(ROUNDS as i64).put(b" knew=").dec(knew as i64)
        .put(b" whole=").dec(whole as i64).flush();
    Some(knew == ROUNDS && whole == ROUNDS)
}

/// What a `spend` child uses at least.
const SPEND_BYTES: u64 = 8 << 20;
const SPEND_NS: u64 = 400_000_000;
/// More than a child of this program that does nothing uses.
const LITTLE_NS: u64 = SPEND_NS / 2;

/// SYS_WAIT_PID with WAIT_USAGE.
fn wait_usage(pid: i64) -> (i64, WaitUsage) {
    let mut u = WaitUsage { status: UNSET, cpu_ns: u64::MAX, peak_bytes: u64::MAX };
    let rc = sys(SYS_WAIT_PID, pid as u64, &mut u as *mut WaitUsage as u64, WAIT_USAGE, 0);
    // SAFETY: `u` is a live local; read as the kernel left it.
    (rc, unsafe { core::ptr::read_volatile(&u) })
}

/// What a child used is told however it ended: by itself, killed, by a fault, each with two threads running; and one that did
/// nothing, started after them, has nothing of theirs.
fn leg_usage() -> Leg {
    let mut ok = true;
    for (how, kind, code) in [(&b"exit"[..], WAIT_EXITED, 12), (b"kill", WAIT_KILLED, 0), (b"fault", WAIT_FAULTED, NULL_STORE)] {
        let t = now();
        let pid = child(b"usage", &[b"spend", how], SPAWN_PIPE)?;
        let mut b = [0u8; 1];
        let told = loop {
            match sys(SYS_PIPE_READ, pid as u64, b.as_mut_ptr() as u64, 1, 0) {
                EAGAIN if now() - t < 30_000_000_000 => nap(5),
                n => break n == 1 && b[0] == b'+',
            }
        };
        if how == b"kill" && sys(SYS_KILL, pid as u64, 0, 0, 0) != 0 {
            return None;
        }
        let r = wait_usage(pid);
        let wall = now() - t;
        ok &= told && is(&(r.0, r.1.status), kind, code) && usage_line(how, &r.1, wall)
            && r.1.cpu_ns >= SPEND_NS && r.1.cpu_ns <= 2 * wall && r.1.peak_bytes >= SPEND_BYTES && r.1.peak_bytes < 4 * SPEND_BYTES;
    }
    let t = now();
    let pid = child(b"usage", &[b"exit", b"0"], 0)?;
    let r = wait_usage(pid);
    ok &= is(&(r.0, r.1.status), WAIT_EXITED, 0) && usage_line(b"little", &r.1, now() - t)
        && r.1.cpu_ns > 0 && r.1.cpu_ns < LITTLE_NS && r.1.peak_bytes > 0 && r.1.peak_bytes < SPEND_BYTES;
    Some(ok)
}
fn usage_line(how: &[u8], u: &WaitUsage, wall: u64) -> bool {
    Line::new().put(b"[waitpid] leg=usage step=").put(how).put(b" cpu_ns=").dec(u.cpu_ns as i64).put(b" wall_ns=").dec(wall as i64)
        .put(b" peak_bytes=").dec(u.peak_bytes as i64).flush();
    true
}

fn query(what: u64) -> i64 {
    sys(SYS_QUERY_NUM, what, 0, 0, 0)
}

extern "C" fn spin(_: u64) -> ! {
    STARTED.store(1, Ordering::Release);
    loop {
        query(QUERY_CPU_NS);
    }
}

/// The `spend` child: '+' when its own numbers are as they must be: the peak stays when the memory went back, the time never
/// goes back.
fn spend(how: &[u8]) -> ! {
    let m = sys(SYS_MAP, 0, SPEND_BYTES, PROT_READ | PROT_WRITE, 0);
    if m < 0 {
        exit(COULD_NOT);
    }
    for at in (0..SPEND_BYTES).step_by(4096) {
        // SAFETY: inside the map made above.
        unsafe { core::ptr::write_volatile((m as u64 + at) as *mut u8, 1) };
    }
    let mut good = sys(SYS_UNMAP, m as u64, SPEND_BYTES, 0, 0) == 0 && query(QUERY_PEAK_BYTES) >= SPEND_BYTES as i64;
    good &= thread(spin, 0) >= 0;
    let mut was = 0;
    while was < SPEND_NS as i64 {
        let t = query(QUERY_CPU_NS);
        good &= t >= was;
        if t < was {
            break;
        }
        was = t;
    }
    sys(SYS_WRITE, CONSOLE, if good { b"+" } else { b"-" }.as_ptr() as u64, 1, 0);
    match how {
        b"exit" => exit(12),
        b"fault" => {
            // SAFETY: none; the store faults, which is this child's part.
            unsafe { core::ptr::write_volatile(core::hint::black_box(0usize) as *mut u32, 1) };
            exit(COULD_NOT)
        }
        _ => spin(0),
    }
}

// The legs in the order of their bits in the exit status; `tests waitpid` names them in the same order.
const ZERO: usize = 0;
const BIGCODE: usize = 1;
const NOHANG: usize = 2;
const BLOCK: usize = 3;
const TWICE: usize = 4;
const STRANGER: usize = 5;
const POINTER: usize = 6;
const FLAGS: usize = 7;
const KILLED: usize = 8;
const FAULT: usize = 9;
const REUSE: usize = 10;
const PIPE: usize = 11;
const THREADS: usize = 12;
const LEAVE: usize = 13;
const RELAY: usize = 14;
const USAGE: usize = 15;
const LEGS: usize = 16;

fn legs() -> ! {
    let mut out: [Leg; LEGS] = [None; LEGS];
    out[ZERO] = leg_zero();
    out[BIGCODE] = leg_big();
    leg_block(&mut out);
    out[STRANGER] = leg_stranger();
    out[POINTER] = leg_pointer();
    out[FLAGS] = leg_flags();
    out[KILLED] = leg_killed();
    out[FAULT] = leg_fault();
    out[REUSE] = leg_reuse();
    out[PIPE] = leg_pipe();
    out[THREADS] = leg_threads();
    out[LEAVE] = leg_leave();
    out[RELAY] = leg_relay();
    out[USAGE] = leg_usage();
    let (mut ran, mut passed) = (0u64, 0u64);
    for (i, l) in out.iter().enumerate() {
        ran |= (l.is_some() as u64) << i;
        passed |= (*l == Some(true)) as u64 * (1 << i);
    }
    exit(ran << 16 | passed)
}

const STACK: usize = 16 * 1024;
#[repr(C, align(16))]
struct Stack(core::cell::UnsafeCell<[u8; STACK]>);
// SAFETY: only the one thread started on it touches it.
unsafe impl Sync for Stack {}
static WORKER: Stack = Stack(core::cell::UnsafeCell::new([0; STACK]));
static STARTED: AtomicU64 = AtomicU64::new(0);

/// Start `f(arg)` as a second thread and wait until it runs. Its handle, or -errno.
fn thread(f: extern "C" fn(u64) -> !, arg: u64) -> i64 {
    let top = WORKER.0.get() as u64 + STACK as u64;
    let t = una_abi::ThreadStart { entry: f as *const () as u64, sp: top, arg, tp: 0, map_addr: 0, map_len: 0, flags: 0 };
    let h = sys(SYS_THREAD_START, &t as *const una_abi::ThreadStart as u64, core::mem::size_of_val(&t) as u64, 0, 0);
    while h >= 0 && STARTED.load(Ordering::Acquire) == 0 {
        sys(SYS_YIELD, 0, 0, 0, 0);
    }
    h
}

extern "C" fn endless(_: u64) -> ! {
    STARTED.store(1, Ordering::Release);
    loop {
        sys(SYS_YIELD, 0, 0, 0, 0);
    }
}

extern "C" fn deputy(code: u64) -> ! {
    STARTED.store(1, Ordering::Release);
    nap(100);
    exit(code)
}

/// The status of a child that could not do its part (no leg expects it).
const COULD_NOT: u64 = 0xBAD;

include!("../../user-entry.rs");
extern "C" fn main_entry() -> ! {
    io::part(arg(1));
    match arg(1) {
        b"legs" => legs(),
        b"io" => io::legs(),
        b"walltime" => wall::legs(),
        b"exit" => exit(unhex(arg(2))),
        b"nap" => {
            nap(arg(2).iter().fold(0, |v, &c| v * 10 + (c - b'0') as u64));
            exit(unhex(arg(3)))
        }
        b"spend" => spend(arg(2)),
        b"hang" => loop {
            nap(50);
        },
        b"fault" => {
            // SAFETY: none; the store faults, which is this child's part.
            unsafe { core::ptr::write_volatile(core::hint::black_box(0usize) as *mut u32, 1) };
            exit(COULD_NOT)
        }
        b"say" => {
            sys(SYS_WRITE, CONSOLE, SAID.as_ptr() as u64, SAID.len() as u64, 0);
            exit(unhex(arg(2)))
        }
        b"nest" => exit(start(&[b"nap", b"3000", b"0"], 0).max(0) as u64),
        b"leave" => {
            let n = (0..3).filter(|_| start(&[b"exit", b"1"], 0) > 0).count();
            nap(500);
            exit(n as u64)
        }
        b"crowd" => {
            if thread(endless, 0) < 0 {
                exit(COULD_NOT);
            }
            exit(unhex(arg(2)))
        }
        b"deputy" => {
            let h = thread(deputy, unhex(arg(2)));
            if h >= 0 {
                sys(SYS_THREAD_JOIN, h as u64, 0, 0, 0);
            }
            nap(1000);
            exit(COULD_NOT)
        }
        b"relay" => {
            // The pipe of this program's own pid: another program's (its launcher's), or none.
            let read = sys(SYS_PIPE_READ, own_pid() as u64, 0, 0, 0) == EACCES;
            let pid = start(&[b"say", b"0"], if read { SPAWN_PIPE } else { 0 });
            let mut got = [0u8; 64];
            if read {
                let (n, _) = drain(pid, &mut got);
                sys(SYS_WRITE, CONSOLE, got.as_ptr() as u64, n as u64, 0);
            }
            wait(pid, 0);
            exit(read as u64)
        }
        b"waiter" => {
            let pid = start(&[b"nap", b"3000", b"0"], 0);
            exit(wait(pid, 0).0 as u64)
        }
        _ => {
            Line::new().put(b"WAITPID.ELF: run it with `tests waitpid`").flush();
            exit(COULD_NOT)
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(COULD_NOT)
}

/// EXECNAME (B322, R82): a console program.
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(0);
