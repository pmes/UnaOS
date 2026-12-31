//! x86_64: the AVX registers of threads that share a core (NATIVETHREADS). For `tests nativeavx`.
//!
//! All sixteen ymm registers are filled and read back in one piece of assembly, with a switch in between: nothing the
//! compiler makes lies there. They are left full on purpose, so that whatever runs next would find them.

use super::*;
use core::arch::asm;
use core::arch::x86_64::__cpuid;

type Regs = [[u64; 4]; 16];
#[repr(C)]
#[derive(Clone, Copy)]
struct Fresh {
    ymm: Regs,
    mxcsr: u32,
    fcw: u32,
}
/// What each thread began with, stored before anything else ran in it.
static mut FRESH: [Fresh; THREADS] = [Fresh { ymm: [[1; 4]; 16], mxcsr: 0, fcw: 0 }; THREADS];

core::arch::global_asm!(
    ".globl avx_entry", "avx_entry:", "mov rsi, rsp",
    "imul rax, rdi, {size}", "lea rdx, [rip + {fresh}]", "add rax, rdx",
    ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15", "vmovdqu [rax + 32*\\n], ymm\\n", ".endr",
    "stmxcsr [rax + 512]", "mov dword ptr [rax + 516], 0", "fnstcw [rax + 516]",
    "xor ebp, ebp", "call {thread}", "ud2",
    size = const core::mem::size_of::<Fresh>(), fresh = sym FRESH, thread = sym thread);
unsafe extern "C" {
    fn avx_entry();
}

/// Fill the registers from `from`, yield if told to, count `spins` down, and store them to `to`.
fn hold(from: &Regs, to: &mut Regs, yields: bool, spins: u64) {
    // SAFETY: the program found AVX with CPUID and XGETBV; the kernel's `sysretq` tail clears the argument registers.
    unsafe {
        asm!(
            ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15", "vmovdqu ymm\\n, [r12 + 32*\\n]", ".endr",
            "test r15, r15", "jz 2f", "mov eax, {nr}", "xor edi, edi", "xor esi, esi", "xor edx, edx", "syscall",
            "2: dec r14", "jnz 2b",
            ".irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15", "vmovdqu [r13 + 32*\\n], ymm\\n", ".endr",
            nr = const SYS_YIELD, in("r12") from, in("r13") to, inout("r14") spins + 1 => _, in("r15") yields as u64,
            out("rax") _, out("rcx") _, out("rdx") _, out("rsi") _, out("rdi") _, out("r8") _, out("r9") _, out("r10") _, out("r11") _,
            out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _, out("xmm7") _,
            out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _, out("xmm12") _, out("xmm13") _, out("xmm14") _, out("xmm15") _,
            options(nostack));
    }
}

/// CPUID says that AVX may be used, and XGETBV that x87, SSE and AVX are kept, and nothing else.
fn allowed() -> bool {
    #[allow(unused_unsafe)]
    // SAFETY: every x86_64 processor has CPUID; XGETBV only once CPUID says OSXSAVE.
    unsafe {
        if __cpuid(1).ecx >> 27 & 3 != 3 {
            return false;
        }
        let (lo, hi): (u32, u32);
        asm!("xgetbv", in("ecx") 0, out("eax") lo, out("edx") hi, options(nomem, nostack));
        (lo, hi) == (7, 0)
    }
}
fn core_now() -> usize {
    #[allow(unused_unsafe)]
    // SAFETY: as above.
    let b = unsafe { __cpuid(1).ebx };
    (b >> 24) as usize & 63
}

/// Cores seen; turns taken on each; rounds in which another thread had the core, after a yield and without one.
static SEEN: AtomicU64 = AtomicU64::new(0);
static TURNS: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static SHARED: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static HERE: AtomicU32 = AtomicU32::new(0);
static TOTAL: AtomicU32 = AtomicU32::new(0);
/// Threads that found something wrong: with the registers, with CPUID or XGETBV, with what they began with.
static WRONG: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

fn values(i: usize) -> Regs {
    core::array::from_fn(|n| core::array::from_fn(|k| (i as u64 + 1) << 32 | (n as u64) << 8 | k as u64 + 1))
}

fn began_clean(i: usize) {
    // SAFETY: this thread's own, written by its entry.
    let f = unsafe { (&raw const FRESH[i]).read() };
    if f.ymm != [[0; 4]; 16] || f.mxcsr != 0x1F80 || f.fcw != 0x37F {
        WRONG[2].fetch_add(1, Relaxed);
    }
    if !allowed() {
        WRONG[1].fetch_add(1, Relaxed);
    }
    SEEN.fetch_or(1 << core_now(), Relaxed);
    HERE.fetch_add(1, AcqRel);
    while HERE.load(Acquire) < TOTAL.load(Acquire) {
        sys(SYS_YIELD, [0; 3]);
    }
}

fn keeper(i: usize) {
    began_clean(i);
    let (mine, mut got) = (values(i), [[0; 4]; 16]);
    for round in 0..72 {
        let yields = round % 9 != 0;
        let core = core_now();
        let turn = TURNS[core].fetch_add(1, AcqRel) + 1;
        hold(&mine, &mut got, yields, if yields { 100 } else { 30_000_000 });
        if got != mine {
            WRONG[0].fetch_add(1, Relaxed);
        }
        if core_now() == core && TURNS[core].load(Acquire) != turn {
            SHARED[!yields as usize].fetch_add(1, Relaxed);
        }
        SEEN.fetch_or(1 << core_now(), Relaxed);
    }
}
/// Full registers until the program ends.
fn fills(i: usize) {
    HERE.fetch_add(1, AcqRel);
    loop {
        hold(&values(i), &mut [[0; 4]; 16], false, 1_000_000);
    }
}

/// Four threads for each core. `true`: all of them started.
fn crew(job: fn(usize)) -> (bool, [i64; THREADS]) {
    let n = (sys(SYS_QUERY_NUM, [QUERY_CPUS, 0, 0]) as usize * 4).clamp(8, THREADS);
    HERE.store(0, Release);
    TOTAL.store(n as u32, Release);
    let mut h = [-1i64; THREADS];
    // The creator's registers are full: a new thread must not get them.
    hold(&values(99), &mut [[0; 4]; 16], false, 1);
    for (i, h) in h.iter_mut().enumerate().take(n) {
        let mut d = describe(i, job);
        d.entry = avx_entry as *const () as u64;
        *h = start_with(&d);
    }
    let all = h[..n].iter().all(|&h| h >= 0);
    if !all {
        TOTAL.store(0, Release); // nobody waits for those that never came
    }
    (all, h)
}
fn joined(h: &[i64]) -> bool {
    h.iter().filter(|&&h| h >= 0).fold(true, |ok, &h| join(h) == 0 && ok)
}
/// The cores that threads of this program ran on; the kernel's side judges the number.
fn seen() -> u64 {
    SEEN.load(Acquire).count_ones() as u64
}
fn none(which: usize) -> bool {
    WRONG[which].load(Acquire) == 0
}

/// `avx`: bits, and the number of cores seen above them. Ends while threads with full registers run on every core.
pub fn shared() -> u64 {
    if !allowed() {
        return 0;
    }
    let (all, h) = crew(keeper);
    let ended = joined(&h);
    let other = |k: usize| SHARED[k].load(Acquire) != 0;
    let n = seen();
    let bits = [all && ended, none(0), none(1), none(2), other(0), other(1)];
    let bits = bits.iter().enumerate().fold(0, |w, (i, &b)| w | (b as u64) << i);
    crew(fills);
    while HERE.load(Acquire) < TOTAL.load(Acquire) {
        nap(1);
    }
    nap(20);
    bits | n << 8
}
/// `avxnext`: the program after it finds nothing of that in any register, on any core.
pub fn next() -> u64 {
    if !allowed() {
        return 0;
    }
    let (all, h) = crew(began_clean);
    let ended = joined(&h);
    (all && ended) as u64 | (none(1) as u64) << 2 | (none(2) as u64) << 3 | seen() << 8
}
/// `xsetbv`: only the kernel may choose what is kept. This ends the program.
pub fn xsetbv() -> u64 {
    if allowed() {
        // SAFETY: the processor refuses it in user mode.
        unsafe { asm!("xsetbv", in("ecx") 0, in("eax") 3, in("edx") 0, options(nostack)) };
    }
    1
}
