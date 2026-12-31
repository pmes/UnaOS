#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// RING3WIN M4 (rmbp-ledger B316): BIG.ELF — the program the 16 KiB window could not hold.
//
//   1. static — a 64 KiB BSS array (zero on entry: the loader's memsz > filesz path), filled with
//      a[i] = i*7 + (i>>8) and FNV-1a-32 checksummed. The kernel recomputes the same value itself.
//   2. stack  — four nested frames of 32 KiB each (128 KiB live) on the 256 KiB stack this image
//      declares in PT_GNU_STACK; the default 64 KiB would fault, which is the point of the note.
//   3. heap   — a global allocator over SYS_SBRK (58), and a 100 KiB `Vec<u8>` filled and re-read.
//   4. cap    — SYS_SBRK of the whole window (USER_WINDOW_BYTES, 64 MiB since WINDOW2) must be refused
//      -ENOMEM: the image and stack already sit in it. (RING3WIN asked 8 MiB of a 4 MiB window.)
//   5. alloc48m (WINDOW2, B361) — SYS_SBRK of 48 MiB (una_abi::WINDOW2_ALLOC_BYTES), one word written and read
//      back on EVERY page, then handed back (the break returns to where it was).
//
// Exit status: low byte = the pass bits (0x1F = all five; `tests ring3win` reads 0x0F, `tests window` 0x10),
// bits 8..30 = the checksum's bits 8..30.
// One line to the console says the same in words.
//
// FPU (rmbp-ledger B666): `big fpu` runs ONLY the FPU probe instead (`fpu_verb`, below; `tests fpu` reads it).
extern crate alloc;

use core::sync::atomic::{AtomicU32, Ordering};
use una_abi::{ENOMEM, SYS_EXIT, SYS_SBRK, SYS_THREAD_EXIT, SYS_THREAD_JOIN, SYS_THREAD_SPAWN, SYS_WRITE, SYS_YIELD};

#[inline(always)]
unsafe fn sys1(n: u64, a0: u64) -> u64 {
    let r: u64;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a0 => _, lateout("rsi") _,
            lateout("rdx") _, lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            lateout("r10") _, options(nostack))
    };
    r
}
#[inline(always)]
unsafe fn sys3(n: u64, a0: u64, a1: u64, a2: u64) -> u64 {
    let r: u64;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a0 => _, inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _, lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            lateout("r10") _, options(nostack))
    };
    r
}

fn sbrk(delta: i64) -> i64 {
    unsafe { sys1(SYS_SBRK, delta as u64) as i64 }
}
fn write(b: &[u8]) {
    unsafe { sys3(SYS_WRITE, 1, b.as_ptr() as u64, b.len() as u64) };
}
fn exit(code: u64) -> ! {
    unsafe { sys1(SYS_EXIT, code) };
    loop {}
}

// --- the allocator: a bump over SYS_SBRK (free is a no-op; this proves `alloc` links and runs) ---
struct Sbrk;
static mut BRK_CUR: u64 = 0;
static mut BRK_END: u64 = 0;
unsafe impl core::alloc::GlobalAlloc for Sbrk {
    unsafe fn alloc(&self, l: core::alloc::Layout) -> *mut u8 {
        unsafe {
            if BRK_END == 0 {
                let b = sbrk(0);
                if b < 0 {
                    return core::ptr::null_mut();
                }
                BRK_CUR = b as u64;
                BRK_END = b as u64;
            }
            let p = (BRK_CUR + l.align() as u64 - 1) & !(l.align() as u64 - 1);
            let end = p + l.size() as u64;
            if end > BRK_END {
                if sbrk((end - BRK_END) as i64) < 0 {
                    return core::ptr::null_mut();
                }
                BRK_END = end;
            }
            BRK_CUR = end;
            p as *mut u8
        }
    }
    unsafe fn dealloc(&self, _: *mut u8, _: core::alloc::Layout) {}
}
#[global_allocator]
static A: Sbrk = Sbrk;

static mut ARR: [u8; 65536] = [0; 65536];

fn fnv(b: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &x in b {
        h ^= x as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// 32 KiB of frame per level; returns a value that depends on every byte so nothing is elided.
#[inline(never)]
fn deep(n: u32) -> u32 {
    let mut f = [0u8; 32 * 1024];
    let f = core::hint::black_box(&mut f);
    for (i, b) in f.iter_mut().enumerate() {
        *b = (i as u32 ^ n) as u8;
    }
    let mut s = 0u32;
    for &b in f.iter() {
        s = s.wrapping_add(b as u32);
    }
    if n == 0 { s } else { s.wrapping_add(deep(n - 1)) }
}

struct Line {
    b: [u8; 200],
    n: usize,
}
impl Line {
    fn put(&mut self, s: &[u8]) {
        for &c in s {
            if self.n < self.b.len() {
                self.b[self.n] = c;
                self.n += 1;
            }
        }
    }
    fn dec(&mut self, v: u64) {
        let mut d = [0u8; 20];
        let mut i = d.len();
        let mut v = v;
        loop {
            i -= 1;
            d[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        self.put(&d[i..]);
    }
}

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    if una_abi::args().and_then(|a| a.get(1)) == Some(b"fpu".as_slice()) {
        fpu_verb(); // FPU (B666): never returns
    }
    if una_abi::args().and_then(|a| a.get(1)) == Some(b"win".as_slice()) {
        win_verb(una_abi::args().and_then(|a| a.get(2)).unwrap_or(b"")); // BIGWIN: never returns
    }
    if una_abi::args().and_then(|a| a.get(1)) == Some(b"shell".as_slice()) {
        shell_verb(); // ELESSAR: never returns
    }
    let mut bits = 0u64;
    // 1. static: the BSS must arrive zeroed, then fill + checksum.
    let arr = unsafe { &mut *core::ptr::addr_of_mut!(ARR) };
    let zero = arr.iter().all(|&b| b == 0);
    for (i, b) in arr.iter_mut().enumerate() {
        *b = (i as u32).wrapping_mul(7).wrapping_add(i as u32 >> 8) as u8;
    }
    let ck = fnv(core::hint::black_box(&arr[..]));
    if zero {
        bits |= 1;
    }
    // 2. stack: 4 levels x 32 KiB. Expected: sum over n=0..3 of sum_i ((i ^ n) as u8) = 4 * 128 * (255*256/2).
    let st = deep(core::hint::black_box(3));
    if st == 4 * 128 * (255 * 256 / 2) {
        bits |= 2;
    }
    // 3. heap: a 100 KiB Vec through the global allocator over SYS_SBRK.
    let b0 = sbrk(0);
    let mut v: alloc::vec::Vec<u8> = alloc::vec::Vec::with_capacity(100 * 1024);
    for i in 0..100 * 1024u32 {
        v.push((i % 251) as u8);
    }
    let heap_ok = v.len() == 100 * 1024 && v.iter().enumerate().all(|(i, &b)| b == (i as u32 % 251) as u8);
    let grown = sbrk(0) - b0;
    if heap_ok && b0 > 0 && grown >= 100 * 1024 {
        bits |= 4;
    }
    // 5. WINDOW2: 48 MiB of heap, every page touched and read back, then given back.
    let want = una_abi::WINDOW2_ALLOC_BYTES as i64;
    let before = sbrk(0);
    let a = sbrk(want);
    let mut touched = 0u64;
    if a > 0 {
        let base = ((a as u64) + 4095) & !4095;
        let pages = (want as u64 - 4096) / 4096;
        for i in 0..pages {
            unsafe { core::ptr::write_volatile((base + i * 4096) as *mut u64, i ^ 0x5749_4E44_4F57_3200) };
        }
        for i in 0..pages {
            if unsafe { core::ptr::read_volatile((base + i * 4096) as *const u64) } == i ^ 0x5749_4E44_4F57_3200 {
                touched += 1;
            }
        }
        let back = sbrk(-want);
        if touched == pages && back == a + want && sbrk(0) == before {
            bits |= 0x10;
        }
    }
    // 4. the cap: the whole window again is refused (the image and stack already live in it).
    let big = sbrk(una_abi::USER_WINDOW_BYTES as i64);
    if big == ENOMEM {
        bits |= 8;
    }
    let mut l = Line { b: [0; 200], n: 0 };
    l.put(b"BIG: static=");
    l.put(if bits & 1 != 0 { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b" fnv=");
    l.dec(ck as u64);
    l.put(b" stack=");
    l.put(if bits & 2 != 0 { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b" sbrk=");
    l.dec(grown.max(0) as u64);
    l.put(b" cap=");
    l.put(if bits & 8 != 0 { b"refused".as_slice() } else { b"bad".as_slice() });
    l.put(b" alloc48m=");
    l.put(if bits & 0x10 != 0 { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b" pages=");
    l.dec(touched);
    l.put(b"\n");
    write(&l.b[..l.n]);
    exit(((ck as u64) & 0x7FFF_FF00) | bits)
}

// --- FPU (rmbp-ledger B666): `big fpu` — the x87/SSE context survives a reschedule, per task ---
//
// Two ring-3 tasks of this process — the program (task 0) and one SYS_THREAD_SPAWN worker on its core (task 1) — each run
// FPU_ROUNDS rounds of: write a round-unique pattern, load it into xmm0..xmm15 and the task's OWN MXCSR (task 0 round-to-
// nearest, task 1 round-toward-zero), SYS_YIELD, store the sixteen registers and MXCSR back, compare. The kernel saves the
// image at every switch-back and SCRUBS the registers to the initial image, so a missing restore reads back zeros, and a
// restore of the wrong task reads the other pattern. A round in which the other task's counter moved across the yield is an
// observed interleave. Then task 0 keeps an f64 accumulator in registers across yields and checks it bit-exactly against
// the same arithmetic with no yields.
//
// Exit status: low byte = 0x80 (the verb ran — its SSE instructions did not #UD) | 0x01 task-0 xmm | 0x02 task-1 xmm |
// 0x04 both MXCSRs | 0x08 float math | 0x10 worker joined; bits 8..23 = observed interleaves.
const FPU_ROUNDS: u32 = 64;
const MXCSR_NEAREST: u32 = 0x1F80;
const MXCSR_TOWARD_ZERO: u32 = 0x7F80;

/// One task's buffers: the pattern loaded, the registers stored back, MXCSR in and out (offsets the asm names).
#[repr(C, align(16))]
struct FpuCtx {
    pat: [u8; 256],
    out: [u8; 256],
    mx_in: u32,
    mx_out: u32,
    _pad: [u32; 2],
}
static mut FPU_CTX: [FpuCtx; 2] = [const { FpuCtx { pat: [0; 256], out: [0; 256], mx_in: 0, mx_out: 0, _pad: [0; 2] } }; 2];
static FPU_TICK: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static FPU_WORKER: AtomicU32 = AtomicU32::new(0);

#[repr(C, align(16))]
struct WorkerStack([u8; 16 * 1024]);
static mut FPU_STACK: WorkerStack = WorkerStack([0; 16 * 1024]);

#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let r: u64;
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a0 => _, inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _, inlateout("r10") a3 => _, lateout("rcx") _, lateout("r11") _, lateout("r8") _,
            lateout("r9") _, options(nostack))
    };
    r
}

/// SYS_YIELD with NO vector clobbers: whatever the compiler keeps in xmm across it must survive the kernel.
#[inline(always)]
fn yield_keep() {
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") SYS_YIELD => _, lateout("rdi") _, lateout("rsi") _, lateout("rdx") _,
            lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _, lateout("r10") _, options(nostack))
    };
}

/// Task `t`'s rounds: `(xmm ok, mxcsr ok, interleaves)`.
fn fpu_rounds(t: usize) -> (bool, bool, u32) {
    let ctx = unsafe { core::ptr::addr_of_mut!(FPU_CTX[t]) };
    let mx = if t == 0 { MXCSR_NEAREST } else { MXCSR_TOWARD_ZERO };
    let (mut xmm_ok, mut mx_ok, mut seen) = (true, true, 0u32);
    for r in 0..FPU_ROUNDS {
        unsafe {
            for (k, b) in (*ctx).pat.iter_mut().enumerate() {
                *b = (k as u8).wrapping_mul(13) ^ (0x5A * t as u8 + 1) ^ (r as u8).wrapping_mul(29);
            }
            (*ctx).out = [0; 256];
            (*ctx).mx_in = mx;
            (*ctx).mx_out = 0;
        }
        let other = FPU_TICK[1 - t].load(Ordering::Acquire);
        unsafe {
            core::arch::asm!(
                "ldmxcsr [{c} + 512]",
                "movdqa xmm0, [{c}]", "movdqa xmm1, [{c} + 16]", "movdqa xmm2, [{c} + 32]", "movdqa xmm3, [{c} + 48]",
                "movdqa xmm4, [{c} + 64]", "movdqa xmm5, [{c} + 80]", "movdqa xmm6, [{c} + 96]", "movdqa xmm7, [{c} + 112]",
                "movdqa xmm8, [{c} + 128]", "movdqa xmm9, [{c} + 144]", "movdqa xmm10, [{c} + 160]", "movdqa xmm11, [{c} + 176]",
                "movdqa xmm12, [{c} + 192]", "movdqa xmm13, [{c} + 208]", "movdqa xmm14, [{c} + 224]", "movdqa xmm15, [{c} + 240]",
                "mov eax, {y}",
                "syscall",
                "movdqa [{c} + 256], xmm0", "movdqa [{c} + 272], xmm1", "movdqa [{c} + 288], xmm2", "movdqa [{c} + 304], xmm3",
                "movdqa [{c} + 320], xmm4", "movdqa [{c} + 336], xmm5", "movdqa [{c} + 352], xmm6", "movdqa [{c} + 368], xmm7",
                "movdqa [{c} + 384], xmm8", "movdqa [{c} + 400], xmm9", "movdqa [{c} + 416], xmm10", "movdqa [{c} + 432], xmm11",
                "movdqa [{c} + 448], xmm12", "movdqa [{c} + 464], xmm13", "movdqa [{c} + 480], xmm14", "movdqa [{c} + 496], xmm15",
                "stmxcsr [{c} + 516]",
                c = in(reg) ctx,
                y = const SYS_YIELD,
                // `out`, not `lateout`: the base register must not be one the syscall (or the kernel's return) writes.
                out("rax") _, out("rcx") _, out("r11") _, out("rdi") _, out("rsi") _, out("rdx") _,
                out("r8") _, out("r9") _, out("r10") _,
                out("xmm0") _, out("xmm1") _, out("xmm2") _, out("xmm3") _, out("xmm4") _, out("xmm5") _, out("xmm6") _,
                out("xmm7") _, out("xmm8") _, out("xmm9") _, out("xmm10") _, out("xmm11") _, out("xmm12") _, out("xmm13") _,
                out("xmm14") _, out("xmm15") _,
                options(nostack),
            );
        }
        FPU_TICK[t].fetch_add(1, Ordering::Release);
        if FPU_TICK[1 - t].load(Ordering::Acquire) != other {
            seen += 1;
        }
        unsafe {
            if (*ctx).out != (*ctx).pat {
                xmm_ok = false;
            }
            // MXCSR may gain sticky exception flags (bits 0..5) from nothing here; compare control bits only.
            if (*ctx).mx_out & !0x3F != mx & !0x3F {
                mx_ok = false;
            }
        }
    }
    unsafe { core::arch::asm!("ldmxcsr [{}]", in(reg) &MXCSR_NEAREST, options(nostack, readonly)) };
    (xmm_ok, mx_ok, seen)
}

/// The worker (task 1): its rounds, then its verdict in FPU_WORKER (bit 31 = done), then SYS_THREAD_EXIT.
extern "C" fn fpu_worker(_arg: u64) -> ! {
    let (x, m, seen) = fpu_rounds(1);
    FPU_WORKER.store(1 << 31 | (x as u32) << 30 | (m as u32) << 29 | seen.min(0xFFFF), Ordering::Release);
    unsafe { sys1(SYS_THREAD_EXIT, 0) };
    loop {}
}

/// f64 arithmetic with `yield_keep` between steps (the accumulator may live in xmm across each).
#[inline(never)]
fn fpu_math(yields: bool) -> u64 {
    let mut acc = core::hint::black_box(1.0f64);
    let mut s = core::hint::black_box(0.0f32);
    for i in 0..32u32 {
        acc = acc * 1.000_123_4 + (i as f64) / 7.0;
        s = s * 0.5 + (i as f32) * 0.25;
        if yields {
            yield_keep();
        }
    }
    acc.to_bits() ^ (s.to_bits() as u64) << 1
}

fn fpu_verb() -> ! {
    let top = unsafe { core::ptr::addr_of_mut!(FPU_STACK) } as u64 + 16 * 1024;
    let h = unsafe { sys4(SYS_THREAD_SPAWN, fpu_worker as *const () as u64, top, 1, 0) } as i64;
    let (x0, m0, seen0) = fpu_rounds(0);
    let mut bits = 0x80u64;
    if x0 {
        bits |= 1;
    }
    if h >= 0 && unsafe { sys1(SYS_THREAD_JOIN, h as u64) } as i64 == 0 {
        bits |= 0x10;
    }
    let w = FPU_WORKER.load(Ordering::Acquire);
    let done = w >> 31 != 0;
    if done && w & 1 << 30 != 0 {
        bits |= 2;
    }
    if m0 && done && w & 1 << 29 != 0 {
        bits |= 4;
    }
    let math = fpu_math(true) == fpu_math(false);
    if math {
        bits |= 8;
    }
    let seen = seen0 + if done { w & 0xFFFF } else { 0 };
    let mut l = Line { b: [0; 200], n: 0 };
    l.put(b"FPU: tasks=");
    l.dec(1 + (bits & 0x10 != 0) as u64);
    l.put(b" rounds=");
    l.dec(FPU_ROUNDS as u64);
    l.put(b" interleaves=");
    l.dec(seen as u64);
    l.put(b" xmm=");
    l.put(if bits & 3 == 3 { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b" mxcsr=");
    l.put(if bits & 4 != 0 { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b" math=");
    l.put(if math { b"ok".as_slice() } else { b"bad".as_slice() });
    l.put(b"\n");
    write(&l.b[..l.n]);
    exit((seen.min(0xFFFF) as u64) << 8 | bits)
}

// --- BIGWIN: `big win [refuse|guard]` — a window past 288 x 288 (`tests bigwin` reads the exit status) ---
//
// win    the largest grant and its row; a second, resizable window, grown when the kernel asks and taken back; every new
//        surface arrives zero.
// refuse one CREATE2 under a surface cap the kernel armed: exit 1 when it answered -ENOMEM and this program ran on.
// guard  one store in the granule after the surface: the program must not live to its exit.
struct Win {
    id: u64,
    info: *const u32,
    row: usize,
}
impl Win {
    /// The row of window `id` (its word 1), from the info page.
    fn find(id: i64) -> Option<Win> {
        let base = una_abi::args()?.window_base();
        let info = (base + 0x4000) as *const u32;
        if id < 0 || unsafe { info.add(una_abi::WIN_INFO_MAGIC_OFF / 4).read_volatile() } != una_abi::WIN_INFO_MAGIC {
            return None;
        }
        (0..126).map(|r| (una_abi::WIN_INFO_ROW0 + r * una_abi::WIN_INFO_ROW_BYTES) / 4).find_map(|row| {
            let w = |k: usize| unsafe { info.add(row + k).read_volatile() };
            (w(0) != 0 && w(1) as i64 == id && w(7) != 0).then_some(Win { id: id as u64, info, row })
        })
    }
    fn word(&self, k: usize) -> u32 {
        unsafe { self.info.add(self.row + k).read_volatile() }
    }
    fn size(&self) -> (usize, usize) {
        (self.word(2) as usize, self.word(3) as usize)
    }
    fn surf(&self) -> *mut u32 {
        una_abi::win_info_surface_va(self.info as u64, self.word(7)).unwrap_or(0) as *mut u32
    }
    fn zero(&self) -> bool {
        let (w, h) = self.size();
        let p = self.surf();
        (0..w * h).all(|i| unsafe { p.add(i).read_volatile() } == 0)
    }
    fn paint(&self, c: u32) {
        let (w, h) = self.size();
        let p = self.surf();
        for i in 0..w * h {
            unsafe { p.add(i).write_volatile(c ^ ((i / w) as u32 & 0xFF)) };
        }
    }
    fn present(&self) -> i64 {
        unsafe { sys1(una_abi::SYS_WIN_PRESENT, self.id) as i64 }
    }
    fn close(&self) -> i64 {
        unsafe { sys1(una_abi::SYS_WIN_CLOSE, self.id) as i64 }
    }
}
fn create2(w: u64, h: u64, flags: u64) -> i64 {
    unsafe { sys3(una_abi::SYS_WIN_CREATE2, w, h, flags) as i64 }
}
fn resurface(win: u64, w: u64, h: u64) -> i64 {
    unsafe { sys3(una_abi::SYS_WIN_RESURFACE, win, w, h) as i64 }
}
fn header(off: usize) -> u64 {
    let base = una_abi::args().map_or(0, |a| a.window_base());
    unsafe { ((base + 0x4000 + off as u64) as *const u32).read_volatile() as u64 }
}

fn win_verb(mode: &[u8]) -> ! {
    if mode == b"refuse" {
        let r = create2(0xFFFF, 0xFFFF, 0);
        exit((r == ENOMEM) as u64);
    }
    let mut bits = 0u64;
    if create2(0, 100, 0) == una_abi::EINVAL && create2(100, 100, una_abi::WIN_F_ALL + 1) == una_abi::EINVAL {
        bits |= 0x01;
    }
    // The most there is: min(ask, edge), as the header says it.
    if let Some(a) = Win::find(create2(0xFFFF, 0xFFFF, 0)) {
        let (w, h) = a.size();
        if (w as u64, h as u64) == (header(una_abi::WIN_INFO_EDGE_W), header(una_abi::WIN_INFO_EDGE_H)) && a.word(4) as usize == w * 4 && a.word(6) == u32::MAX {
            bits |= 0x02;
        }
        if a.zero() {
            bits |= 0x04;
        }
        a.paint(0x0030_6090);
        let shown = a.present() == 0;
        // On the panel until `bigwin_selftest` has read where: it answers with a resize event. Five seconds at most.
        for _ in 0..if mode.is_empty() { 1000 } else { 0 } {
            let ev = unsafe { sys1(una_abi::SYS_INPUT_POLL, 0) };
            if (ev as i64) < 0 {
                unsafe { sys1(una_abi::SYS_SLEEP_MS, 5) };
            } else if una_abi::input_ev_type(ev) == una_abi::INPUT_EV_WIN_RESIZE {
                break;
            }
        }
        if shown && a.close() == 0 && a.present() == una_abi::EBADF && a.word(0) == 0 {
            bits |= 0x08;
        }
    }
    let (ew, eh) = (header(una_abi::WIN_INFO_EDGE_W), header(una_abi::WIN_INFO_EDGE_H));
    let (sw, sh) = (ew * 15 / 16, eh * 7 / 8); // `bigwin_selftest` waits for this size
    let Some(s) = Win::find(create2(sw, sh, una_abi::WIN_F_RESIZABLE)) else { exit(bits) };
    if s.size() == (sw as usize, sh as usize) && s.zero() {
        bits |= 0x10;
    }
    s.paint(0x0090_6030);
    // STRIATITLE: its own title bar's words; not text, no window and memory that is not its own are refused.
    let title = |win: u64, at: u64, n: usize| unsafe { sys3(una_abi::SYS_WIN_SET_TITLE, win, at, n as u64) as i64 };
    let (name, junk) = (b"big.txt".as_slice(), [0xFFu8, 0x41]);
    if title(s.id, name.as_ptr() as u64, name.len()) == 0
        && title(s.id, junk.as_ptr() as u64, 2) == una_abi::EINVAL
        && title(u64::MAX, name.as_ptr() as u64, 1) == una_abi::EBADF
        && title(s.id, 0x1000, 8) == una_abi::EFAULT
    {
        bits |= 0x800;
    }
    if s.present() == 0 {
        bits |= 0x20;
    }
    // One row at a time, faster than the panel: the kernel holds some back and keeps its own copy (x86).
    for _ in 0..32 {
        unsafe { sys3(una_abi::SYS_WIN_PRESENT_ROWS, s.id, 0, 1) };
    }
    if mode == b"guard" {
        let granules = (sw * sh * 4).div_ceil(2 << 20);
        unsafe { ((s.surf() as u64 + granules * (2 << 20)) as *mut u32).write_volatile(1) };
        exit(bits); // reached only if the guard was mapped
    }
    // The kernel asks for the edge; the answer is a new surface, zero, shown at the next present.
    let mut asked = 0u64;
    for _ in 0..2000 {
        let ev = unsafe { sys1(una_abi::SYS_INPUT_POLL, 0) };
        if (ev as i64) < 0 {
            unsafe { sys1(una_abi::SYS_SLEEP_MS, 5) };
        } else if una_abi::input_ev_type(ev) == una_abi::INPUT_EV_WIN_RESIZE {
            asked = una_abi::input_ev_payload(ev) & 0xFFFF_FFFF;
            break;
        }
    }
    let fresh = |w: u64, h: u64| resurface(s.id, w, h) == 0 && s.size() == (w as usize, h as usize) && s.zero();
    let old = s.word(7);
    if asked == ew << 16 | eh && fresh(ew, eh) && s.word(7) != old {
        bits |= 0x40;
    }
    s.paint(0x0060_9030);
    if s.present() == 0 {
        bits |= 0x80;
    }
    // Back again, over a surface that is never shown.
    if fresh(100, 100) && fresh(sw, sh) {
        bits |= 0x100;
    }
    s.paint(0x0090_6030);
    if unsafe { sys3(una_abi::SYS_WIN_PRESENT_ROWS, s.id, 0, sh) } == 0 && s.close() == 0 && resurface(s.id, 100, 100) == una_abi::EBADF {
        bits |= 0x200;
    }
    // A SYS_WIN_CREATE window keeps its slot.
    let l = unsafe { sys3(una_abi::SYS_WIN_CREATE, 64, 64, 0) };
    if (l as i64) >= 0 && resurface(l, 100, 100) == una_abi::EINVAL && unsafe { sys1(una_abi::SYS_WIN_CLOSE, l) } == 0 {
        bits |= 0x400;
    }
    exit(bits)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    exit(0xF0)
}

/// EXECNAME (B322, R82): this program's launch declaration — a console program (no SYS_WIN_CREATE): a bare `big` runs in the foreground like `run`.
/// Kept by the x86 link script under a PT_NOTE header; read by `midden_core::app_note_flags`.
#[used]
#[link_section = ".note.unaos.app"]
static APP_NOTE: una_abi::AppNote = una_abi::AppNote::new(0);

// --- ELESSAR: `big shell` — a program that is NOT the desktop program asks for its powers (`tests elessar` reads the bits) ---
//
// Bits: 0x01 SYS_SHELL(READY) | 0x02 SYS_SHELL(LAYER_OPEN) | 0x04 an unknown op, all -EACCES; 0x08 SYS_SPAWN_PATH of the
// desktop image in another case -EACCES; 0x10 a kernel-only verb-30 frame -EINVAL; 0x20 the same frame as `ls` is taken.
fn shell_verb() -> ! {
    let shell = |op: u64| unsafe { sys4(una_abi::SYS_SHELL, op, una_abi::SHELL_BAND_OVERLAY, 64 << 32 | 64, 0) as i64 };
    let mut bits = 0u64;
    for (bit, op) in [(1, una_abi::SHELL_OP_READY), (2, una_abi::SHELL_OP_LAYER_OPEN), (4, 0xFF)] {
        if shell(op) == una_abi::EACCES {
            bits |= bit;
        }
    }
    let p = b"/apps/elessar.elf";
    if unsafe { sys4(una_abi::SYS_SPAWN_PATH, p.as_ptr() as u64, p.len() as u64, 0, 0) as i64 } == una_abi::EACCES {
        bits |= 8;
    }
    let mut f = [0u8; una_abi::BUS_HDR_LEN];
    f[..4].copy_from_slice(&una_abi::BUS_MAGIC);
    f[4] = una_abi::BUS_VERSION;
    f[5] = una_abi::BUS_KIND_REQUEST;
    f[8] = 1;
    let mut send = |verb: u8| {
        f[6] = verb;
        unsafe { sys3(una_abi::SYS_MSEND, f.as_ptr() as u64, f.len() as u64, 0) as i64 }
    };
    if send(una_abi::BUS_VERB_SHELL_EVENT) == una_abi::EINVAL {
        bits |= 0x10;
    }
    if send(una_abi::BUS_VERB_LS) == 0 {
        bits |= 0x20;
    }
    exit(bits)
}
