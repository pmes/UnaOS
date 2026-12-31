#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NATIVETHREADS — NATIVE.ELF: a threaded native program that uses each thread call against its contract in una-abi.
//! The kernel's `nativetest.rs` starts it once per way of ending. Its first word says which:
//!   threads  every part below; the exit status has one bit per part that held ([`PARTS`])
//!   exit     a second thread calls SYS_EXIT(77) while one sibling waits, one spins and the first thread joins
//!   fault    the same, but the second thread touches address 0
//!   crowd    200 threads alive at once, each on a stack of SYS_MAP that goes with it; the exit status is how many were joined
//!   last     the first thread leaves through SYS_THREAD_EXIT; a detached one follows it 30 ms later
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};
use una_abi::*;

/// How many parts `threads` has.
const PARTS: u32 = 12;
const MS: u64 = 1_000_000;

#[cfg(target_arch = "x86_64")]
fn sys(n: u64, a: [u64; 3]) -> i64 {
    let r: u64;
    // SAFETY: the kernel's `sysretq` tail clears the argument registers, so all are declared.
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a[0] => _, inlateout("rsi") a[1] => _,
            inlateout("rdx") a[2] => _, lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            lateout("r10") _, options(nostack))
    };
    r as i64
}
#[cfg(target_arch = "aarch64")]
fn sys(n: u64, a: [u64; 3]) -> i64 {
    let r: u64;
    unsafe {
        core::arch::asm!("svc #0", in("x8") n, inlateout("x0") a[0] => r, inlateout("x1") a[1] => _, inlateout("x2") a[2] => _,
            lateout("x3") _, lateout("x4") _, lateout("x5") _, options(nostack))
    };
    r as i64
}

/// The word the thread pointer points at, read as compiled code reads a thread's own data.
#[inline(always)]
fn tls_word() -> u64 {
    let v: u64;
    #[cfg(target_arch = "x86_64")]
    unsafe { core::arch::asm!("mov {}, fs:[0]", out(reg) v, options(nostack, readonly)) };
    #[cfg(target_arch = "aarch64")]
    unsafe { core::arch::asm!("mrs {0}, TPIDR_EL0", "ldr {0}, [{0}]", out(reg) v, options(nostack, readonly)) };
    v
}

#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    // The kernel enters both as if by a jump, with the stack pointer given: each hands it on and makes the call. The entry
    // block is 64 bytes of code ring 3 can run, which is what scripts/elf-entry-check.sh reads.
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "mov rdi, rsp", "xor ebp, ebp", "call {main}", "2: jmp 2b",
    ".balign 64, 0x90",
    ".text", ".globl thread_entry", "thread_entry:", "mov rsi, rsp", "xor ebp, ebp", "call {thread}", "2: jmp 2b",
    main = sym main, thread = sym thread);
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "mov x0, sp", "mov x29, xzr", "bl {main}", "brk #1",
    ".text", ".globl thread_entry", "thread_entry:", "mov x1, sp", "mov x29, xzr", "bl {thread}", "brk #1",
    main = sym main, thread = sym thread);
unsafe extern "C" {
    fn thread_entry();
}

const THREADS: usize = 41;
const STACK: usize = 8192;
#[repr(C, align(16))]
struct Stacks([[u8; STACK]; THREADS]);
static mut STACKS: Stacks = Stacks([[0; STACK]; THREADS]);
/// What thread `i`'s pointer points at: its own mark.
static TLS: [AtomicU64; THREADS] = [const { AtomicU64::new(0) }; THREADS];
static WORDS: [AtomicU32; THREADS] = [const { AtomicU32::new(0) }; THREADS];
static JOBS: [AtomicU64; THREADS] = [const { AtomicU64::new(0) }; THREADS];
/// The stack pointer the first thread began with.
static FIRST_SP: AtomicU64 = AtomicU64::new(0);
/// The stack pointer thread `i` began with.
static SPS: [AtomicU64; THREADS] = [const { AtomicU64::new(0) }; THREADS];
static BAD: AtomicU32 = AtomicU32::new(0);
static DONE: AtomicU32 = AtomicU32::new(0);
static PID: AtomicU64 = AtomicU64::new(0);
static TID: AtomicU64 = AtomicU64::new(0);

fn mark(i: usize) -> u64 {
    0x5EED_0000_0000 + i as u64
}

fn describe(i: usize, job: fn(usize)) -> ThreadStart {
    TLS[i].store(mark(i), Relaxed);
    JOBS[i].store(job as usize as u64, Release);
    ThreadStart {
        entry: thread_entry as *const () as u64,
        sp: (&raw const STACKS) as u64 + ((i + 1) * STACK) as u64,
        arg: i as u64,
        tp: TLS[i].as_ptr() as u64,
        map_addr: 0,
        map_len: 0,
        flags: 0,
    }
}
fn start_with(d: &ThreadStart) -> i64 {
    sys(SYS_THREAD_START, [d as *const _ as u64, core::mem::size_of::<ThreadStart>() as u64, 0])
}
/// Thread `i` runs `job(i)`.
fn start(i: usize, job: fn(usize)) -> i64 {
    start_with(&describe(i, job))
}
fn join(h: i64) -> i64 {
    sys(SYS_THREAD_JOIN, [h as u64, 0, 0])
}
extern "C" fn thread(i: usize, sp: u64) -> ! {
    SPS[i].store(sp, Release);
    // SAFETY: `describe` stored a `fn(usize)`.
    let job: fn(usize) = unsafe { core::mem::transmute(JOBS[i].load(Acquire) as usize) };
    job(i);
    sys(SYS_THREAD_EXIT, [0; 3]);
    loop {}
}

fn now() -> u64 {
    sys(SYS_QUERY_NUM, [QUERY_BOOT_NS, 0, 0]) as u64
}
fn nap(ms: u64) {
    sys(SYS_SLEEP_MS, [ms, 0, 0]);
}
fn wait_for(w: &AtomicU32, expected: u32, ns: u64) -> i64 {
    sys(SYS_FUTEX_WAIT_FOR, [w.as_ptr() as u64, expected as u64, ns])
}
fn wake(w: &AtomicU32) -> i64 {
    sys(SYS_FUTEX, [w.as_ptr() as u64, FUTEX_WAKE, u32::MAX as u64])
}
/// Wait until `w` is no longer `old`; `false` after 5 s.
fn until_changed(w: &AtomicU32, old: u32) -> bool {
    let end = now() + 5_000 * MS;
    while w.load(Acquire) == old {
        if now() >= end {
            return false;
        }
        wait_for(w, old, 100 * MS);
    }
    true
}

// ── the threads' jobs ──────────────────────────────────────────────────────────────────────────────────────────────

/// Its own mark must be there after each switch.
fn turns(i: usize) {
    for n in 0..200u32 {
        if tls_word() != mark(i) {
            BAD.fetch_add(1, Relaxed);
        }
        if n % 20 == 0 { nap(1) } else { sys(SYS_YIELD, [0; 3]); }
    }
    DONE.fetch_add(1, AcqRel);
}
fn signal(i: usize) {
    nap(10);
    WORDS[i].store(1, Release);
    wake(&WORDS[i]);
}
fn ids(_: usize) {
    PID.store(sys(SYS_QUERY_NUM, [QUERY_PID, 0, 0]) as u64, Relaxed);
    TID.store(sys(SYS_QUERY_NUM, [QUERY_TID, 0, 0]) as u64, Relaxed);
}
/// Wait on its own word, so that all the threads wait on different addresses at once.
fn crowd(i: usize) {
    DONE.fetch_add(1, AcqRel);
    while WORDS[i].load(Acquire) == 0 {
        let r = wait_for(&WORDS[i], 0, 5_000 * MS);
        if r != 0 && r != EAGAIN {
            BAD.fetch_add(1, Relaxed);
            return;
        }
    }
}
fn sleeper(i: usize) {
    DONE.fetch_add(1, AcqRel);
    loop {
        wait_for(&WORDS[i], 0, FUTEX_FOREVER);
    }
}
fn spinner(_: usize) {
    DONE.fetch_add(1, AcqRel);
    loop {
        core::hint::spin_loop();
    }
}
fn settle() {
    while DONE.load(Acquire) < 2 {
        nap(1);
    }
    nap(20); // the sibling is in its wait and the first thread in its join
}
fn ends_all(_: usize) {
    settle();
    sys(SYS_EXIT, [77, 0, 0]);
}
fn faults(_: usize) {
    settle();
    // SAFETY: none: this is the fault.
    unsafe { core::ptr::null_mut::<u64>().write_volatile(1) };
}
fn follows(_: usize) {
    nap(30);
}
static GO: AtomicU32 = AtomicU32::new(0);
fn stays(_: usize) {
    DONE.fetch_add(1, AcqRel);
    while GO.load(Acquire) == 0 {
        wait_for(&GO, 0, 1_000 * MS);
    }
}
fn crowded() -> u64 {
    const LEN: u64 = 16 * 1024;
    let mut h = [0i64; 200];
    for h in &mut h {
        let at = sys(SYS_MAP, [0, LEN, PROT_READ | PROT_WRITE]);
        *h = if at > 0 { start_with(&ThreadStart { sp: at as u64 + LEN, map_addr: at as u64, map_len: LEN, ..describe(0, stays) }) } else { at };
    }
    let started = h.iter().filter(|&&h| h >= 0).count() as u32;
    let end = now() + 10_000 * MS;
    while DONE.load(Acquire) < started && now() < end {
        nap(1);
    }
    nap(100); // the kernel's half looks at their stacks
    GO.store(1, Release);
    wake(&GO);
    h.iter().filter(|&&h| h >= 0 && join(h) == 0).count() as u64
}

// ── the parts ──────────────────────────────────────────────────────────────────────────────────────────────────────

fn thread_pointer() -> bool {
    static HERE: AtomicU64 = AtomicU64::new(0xABCD);
    let at = HERE.as_ptr() as u64;
    sys(SYS_THREAD_PTR, [THREAD_PTR_SET, at, 0]) == 0
        && tls_word() == 0xABCD
        && sys(SYS_THREAD_PTR, [THREAD_PTR_GET, 0, 0]) as u64 == at
        && sys(SYS_THREAD_PTR, [THREAD_PTR_SET, THREAD_PTR_END, 0]) == EINVAL
        && sys(SYS_THREAD_PTR, [9, 0, 0]) == EINVAL
}
fn own_pointers() -> bool {
    let h = [start(0, turns), start(1, turns), start(2, turns), start(3, turns)];
    let mut ok = h.iter().all(|&h| h >= 0);
    for _ in 0..100 {
        ok &= tls_word() == 0xABCD;
        sys(SYS_YIELD, [0; 3]);
    }
    for (i, h) in h.into_iter().enumerate() {
        ok &= join(h) == 0 && SPS[i].load(Acquire) == describe(i, turns).sp;
    }
    ok && tls_word() == 0xABCD && DONE.swap(0, AcqRel) == 4 && BAD.load(Relaxed) == 0
}
fn one_join() -> bool {
    let h = start(0, |_| ());
    h >= 0 && join(h) == 0 && join(h) == ESRCH && join(1 << 40) == ESRCH
}
fn refusals() -> bool {
    let good = describe(0, |_| ());
    start_with(&ThreadStart { flags: 1, ..good }) == EINVAL
        && start_with(&ThreadStart { tp: THREAD_PTR_END, ..good }) == EINVAL
        && start_with(&ThreadStart { sp: 0x1000, ..good }) == EFAULT
        && start_with(&ThreadStart { entry: 0x1000, ..good }) == EFAULT
        && sys(SYS_THREAD_START, [&good as *const _ as u64, 8, 0]) == EINVAL
}
fn detach() -> bool {
    WORDS[0].store(0, Release);
    let h = start(0, signal);
    h >= 0
        && sys(SYS_THREAD_DETACH, [h as u64, 0, 0]) == 0
        && join(h) == ESRCH
        && sys(SYS_THREAD_DETACH, [h as u64, 0, 0]) == ESRCH
        && until_changed(&WORDS[0], 0)
        && { nap(20); true } // off its stack before the stack is used again
}
fn times_out() -> bool {
    let w = AtomicU32::new(7);
    let t = now();
    let r = wait_for(&w, 7, 20 * MS);
    let d = now() - t;
    r == ETIMEDOUT && d >= 20 * MS && d < 2_000 * MS && wait_for(&w, 7, 0) == ETIMEDOUT
}
fn differs() -> bool {
    wait_for(&AtomicU32::new(7), 8, FUTEX_FOREVER) == EAGAIN
}
fn is_woken() -> bool {
    WORDS[1].store(0, Release);
    let t = now();
    let h = start(1, signal);
    let mut r = 0;
    while h >= 0 && r == 0 && WORDS[1].load(Acquire) == 0 {
        r = wait_for(&WORDS[1], 0, 5_000 * MS);
    }
    h >= 0 && (r == 0 || r == EAGAIN) && now() - t < 4_000 * MS && join(h) == 0
}
fn numbers() -> bool {
    let (pid, tid) = (sys(SYS_QUERY_NUM, [QUERY_PID, 0, 0]), sys(SYS_QUERY_NUM, [QUERY_TID, 0, 0]));
    let h = start(0, ids);
    h >= 0
        && join(h) == 0
        && pid > 0
        && pid == tid
        && PID.load(Relaxed) == pid as u64
        && TID.load(Relaxed) != tid as u64
        && TID.load(Relaxed) != 0
        && sys(SYS_QUERY_NUM, [QUERY_CPUS, 0, 0]) >= 1
        && sys(SYS_QUERY_NUM, [99, 0, 0]) == EINVAL
}
fn sleeps() -> bool {
    let t = now();
    nap(10);
    now() - t >= 9 * MS && sys(SYS_YIELD, [0; 3]) == 0
}
fn many() -> bool {
    let mut h = [0i64; THREADS];
    DONE.store(0, Release);
    for i in 0..THREADS {
        WORDS[i].store(0, Release);
        h[i] = start(i, crowd);
    }
    let started = h.iter().filter(|&&h| h >= 0).count() as u32;
    while DONE.load(Acquire) < started {
        nap(1);
    }
    nap(20);
    for w in &WORDS {
        w.store(1, Release);
        wake(w);
    }
    let joined = h.iter().filter(|&&h| h >= 0 && join(h) == 0).count();
    started == THREADS as u32 && joined == THREADS && BAD.load(Relaxed) == 0
}

/// CPUID works in user mode: it is executed here, and the line says that it came back, and with what.
#[cfg(target_arch = "x86_64")]
fn cpuid() -> bool {
    #[allow(unused_unsafe)]
    // SAFETY: every x86_64 processor has it.
    let (most, one) = unsafe { (core::arch::x86_64::__cpuid(0).eax, core::arch::x86_64::__cpuid(1).ecx) };
    let mut line = *b"native: cpuid returned: highest leaf=0x........ osxsave=. avx=.\n";
    let mut nibble = 8;
    let mut bits = [(one >> 27) & 1, (one >> 28) & 1].into_iter();
    for c in line.iter_mut().filter(|c| **c == b'.') {
        *c = if nibble > 0 {
            nibble -= 1;
            b"0123456789abcdef"[(most >> (nibble * 4)) as usize & 15]
        } else {
            b'0' + bits.next().unwrap_or(0) as u8
        };
    }
    sys(SYS_WRITE, [1, line.as_ptr() as u64, line.len() as u64]) == line.len() as i64 && most >= 1
}

/// Both kinds of thread begin at a multiple of 16, a started one exactly where it was told. Says what was seen.
fn entered() -> bool {
    let h = start(0, ids);
    let joined = h >= 0 && join(h) == 0;
    let (first, asked, seen) = (FIRST_SP.load(Relaxed), describe(0, ids).sp, SPS[0].load(Acquire));
    let mut line = *b"native: at entry: first thread sp=0x................ mod16=., new thread sp=0x................ mod16=. asked=0x................\n";
    let hex = |line: &mut [u8], mut v: u64, digits: &mut dyn Iterator<Item = usize>| {
        for i in digits {
            line[i] = b"0123456789abcdef"[v as usize & 15];
            v >>= 4;
        }
    };
    let mut dots = [0usize; 50];
    let mut n = 0;
    for (i, c) in line.iter().enumerate() {
        if *c == b'.' && n < dots.len() {
            dots[n] = i;
            n += 1;
        }
    }
    let put = |line: &mut [u8], from: usize, len: usize, v: u64| hex(line, v, &mut dots[from..from + len].iter().rev().copied());
    put(&mut line, 0, 16, first);
    put(&mut line, 16, 1, first % 16);
    put(&mut line, 17, 16, seen);
    put(&mut line, 33, 1, seen % 16);
    put(&mut line, 34, 16, asked);
    let said = sys(SYS_WRITE, [1, line.as_ptr() as u64, line.len() as u64]) == line.len() as i64;
    #[cfg(target_arch = "x86_64")]
    let said = said && cpuid();
    n == 50 && said && joined && first != 0 && first % 16 == 0 && seen % 16 == 0 && seen == asked
}

extern "C" fn main(sp: u64) -> ! {
    FIRST_SP.store(sp, Relaxed);
    let code = match args().and_then(|a| a.get(1)).and_then(|w| core::str::from_utf8(w).ok()) {
        Some("threads") => {
            let parts: [fn() -> bool; PARTS as usize] = [
                thread_pointer, own_pointers, one_join, refusals, detach, times_out, differs, is_woken, numbers, sleeps, many, entered,
            ];
            parts.iter().enumerate().fold(0u64, |bits, (i, p)| bits | (p() as u64) << i)
        }
        Some(how @ ("exit" | "fault")) => {
            let waits = start(0, sleeper);
            start(1, spinner);
            start(2, if how == "exit" { ends_all } else { faults });
            join(waits);
            1 // the join came back: the program outlived its end
        }
        Some("crowd") => crowded(),
        Some("last") => {
            let h = start(0, follows);
            sys(SYS_THREAD_DETACH, [h as u64, 0, 0]);
            sys(SYS_THREAD_EXIT, [0; 3]);
            1
        }
        _ => 2,
    };
    sys(SYS_EXIT, [code, 0, 0]);
    loop {}
}

#[used]
#[unsafe(link_section = ".note.unaos.app")]
static APP_NOTE: AppNote = AppNote::new(0);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sys(SYS_EXIT, [3, 0, 0]);
    loop {}
}
