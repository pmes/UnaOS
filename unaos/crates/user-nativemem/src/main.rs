#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NATIVEMEMORY — MEMORY.ELF: a large program that uses each memory call against its contract in una-abi. The kernel's
//! `nativetest.rs` starts it once per way of ending. Its first word says which:
//!   parts     every part below; the exit status has one bit per part that held ([`PARTS`])
//!   write     writes into memory that became code: the program must end by a fault
//!   reserved  touches memory without rights: a fault
//!   deep      calls itself until the stack is used up: a fault, on the page below it
use core::hint::black_box;
use core::sync::atomic::{AtomicU32, Ordering::*};
use una_abi::*;

const MIB: u64 = 1 << 20;
const PG: u64 = MAP_PAGE;

#[cfg(target_arch = "x86_64")]
fn sys(n: u64, a: [u64; 4]) -> i64 {
    let r: u64;
    // SAFETY: the kernel's `sysretq` tail clears the argument registers, so all are declared.
    unsafe {
        core::arch::asm!("syscall", inlateout("rax") n => r, inlateout("rdi") a[0] => _, inlateout("rsi") a[1] => _,
            inlateout("rdx") a[2] => _, inlateout("r10") a[3] => _, lateout("rcx") _, lateout("r11") _, lateout("r8") _,
            lateout("r9") _, options(nostack))
    };
    r as i64
}
#[cfg(target_arch = "aarch64")]
fn sys(n: u64, a: [u64; 4]) -> i64 {
    let r: u64;
    unsafe {
        core::arch::asm!("svc #0", in("x8") n, inlateout("x0") a[0] => r, inlateout("x1") a[1] => _, inlateout("x2") a[2] => _,
            inlateout("x3") a[3] => _, lateout("x4") _, lateout("x5") _, options(nostack))
    };
    r as i64
}

// ── What makes it large: pages that each begin with their number, and a table of their addresses that the loader puts
// right and then makes read-only (PT_GNU_RELRO). ──
const PAGES: usize = {
    let mib = match option_env!("UNAOS_MEMORY_MIB") {
        Some(s) => {
            let (b, mut i, mut n) = (s.as_bytes(), 0, 0);
            while i < b.len() {
                n = n * 10 + (b[i] - b'0') as usize;
                i += 1;
            }
            n
        }
        None => 8,
    };
    mib * 256
};
core::arch::global_asm!(
    ".section .rodata.big,\"a\"", ".balign 4096", "big_pages:", ".set i, 0",
    ".rept {n}", ".quad i + 0x5EED0000", ".fill 1022, 4, 0x5A5A5A5A", ".set i, i + 1", ".endr",
    ".section .data.rel.ro.big,\"aw\"", ".balign 8", ".globl big_table", "big_table:", ".set i, 0",
    ".rept {n}", ".quad big_pages + i * 4096", ".set i, i + 1", ".endr",
    ".text", n = const PAGES);
// Two pieces of code of one length that say which they are; and one that is reached through a map of this file.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "xor ebp, ebp", "call {main}", "2: jmp 2b",
    ".balign 64, 0x90",
    ".text", ".globl thread_entry", "thread_entry:", "xor ebp, ebp", "call {thread}", "2: jmp 2b",
    ".balign 16", ".globl says_1", "says_1:", "mov eax, 1", "ret", ".balign 16", ".globl says_2", "says_2:", "mov eax, 2", "ret", ".balign 16",
    main = sym main, thread = sym thread);
#[cfg(target_arch = "aarch64")]
core::arch::global_asm!(
    ".section .text.entry,\"ax\"", ".globl _start", "_start:", "mov x29, xzr", "bl {main}", "brk #1",
    ".text", ".globl thread_entry", "thread_entry:", "mov x29, xzr", "bl {thread}", "brk #1",
    ".balign 16", ".globl says_1", "says_1:", "mov w0, #1", "ret", ".balign 16", ".globl says_2", "says_2:", "mov w0, #2", "ret", ".balign 16",
    main = sym main, thread = sym thread);
unsafe extern "C" {
    static big_table: [&'static u64; PAGES];
    static __ehdr_start: u8;
    fn thread_entry();
    fn says_1() -> u32;
    fn says_2() -> u32;
}

fn map(len: u64, prot: u64) -> i64 {
    sys(SYS_MAP, [0, len, prot, 0])
}
fn unmap(at: i64, len: u64) -> i64 {
    sys(SYS_UNMAP, [at as u64, len, 0, 0])
}
fn protect(at: i64, len: u64, prot: u64) -> i64 {
    sys(SYS_PROTECT, [at as u64, len, prot, 0])
}
fn poke(at: i64, v: u64) {
    // SAFETY: the callers have the page mapped to write.
    unsafe { (at as *mut u64).write_volatile(v) }
}
fn peek(at: i64) -> u64 {
    // SAFETY: the callers have the page mapped.
    unsafe { (at as *const u64).read_volatile() }
}
const RW: u64 = PROT_READ | PROT_WRITE;
const RX: u64 = PROT_READ | PROT_EXEC;

// ── the parts ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// Zeroed pages, each its own; what is refused.
fn zeroed() -> bool {
    let len = 64 * MIB;
    let a = map(len, RW);
    if a <= 0 {
        return false;
    }
    let at = |i: u64| a + (i * PG) as i64;
    let mut ok = a as u64 % PG == 0;
    for i in (0..len / PG).step_by(31) {
        ok &= peek(at(i)) == 0;
        poke(at(i), i + 1);
    }
    ok &= (0..len / PG).step_by(31).all(|i| peek(at(i)) == i + 1);
    ok && unmap(a, len) == 0
        && unmap(a, len) == EINVAL
        && map(0, RW) == EINVAL
        && map(PG, PROT_WRITE | PROT_EXEC) == EINVAL
        && map(PG, 8) == EINVAL
        && sys(SYS_MAP, [a as u64, PG, RW, 0]) == EINVAL
}
fn put_code(at: i64, f: unsafe extern "C" fn() -> u32) {
    for k in 0..2 {
        poke(at + k * 8, peek(f as usize as i64 + k * 8));
    }
}
fn run(at: i64) -> u32 {
    // SAFETY: `put_code` wrote a whole function there, or the file has one there.
    unsafe { core::mem::transmute::<usize, extern "C" fn() -> u32>(at as usize)() }
}
/// Memory that was written runs; other code at the same address after it runs as itself, never as the first.
fn code() -> bool {
    let mut last = 0;
    for turn in 0..64u32 {
        let a = map(PG, RW);
        if a <= 0 || (turn != 0 && a != last) {
            return false; // the lowest hole is the one just left
        }
        last = a;
        put_code(a, if turn % 2 == 0 { says_1 } else { says_2 });
        if protect(a, PG, PROT_WRITE | PROT_EXEC) != EINVAL || protect(a, PG, RX) != 0 || run(a) != 1 + turn % 2 {
            return false;
        }
        // In place too: written again, run again.
        if protect(a, PG, RW) != 0 {
            return false;
        }
        put_code(a, if turn % 2 == 0 { says_2 } else { says_1 });
        if protect(a, PG, RX) != 0 || run(a) != 2 - turn % 2 || unmap(a, PG) != 0 {
            return false;
        }
    }
    true
}
/// Addresses first, memory later; what is given back is gone.
fn reserve() -> bool {
    let len = 1 << 30;
    let a = map(len, PROT_NONE);
    let mid = a + (512 * MIB) as i64 - PG as i64; // over a border of the tables
    let ok = a > 0 && protect(mid, 2 * MIB, RW) == 0 && peek(mid) == 0 && {
        poke(mid, 7);
        poke(mid + MIB as i64, 8);
        true
    };
    ok && protect(mid, MIB, PROT_NONE) == 0
        && protect(mid, MIB, RW) == 0
        && peek(mid) == 0
        && peek(mid + MIB as i64) == 8
        && protect(mid, MIB, PROT_READ) == 0
        && peek(mid) == 0
        && unmap(a, len) == 0
}
/// A range over the border of two maps; the rest of both stays.
fn border() -> bool {
    let (a, b) = (map(4 * PG, RW), map(4 * PG, PROT_READ));
    if a <= 0 || b != a + 4 * PG as i64 {
        return false;
    }
    poke(a, 1);
    unmap(a + 2 * PG as i64, 4 * PG) == 0
        && peek(a) == 1
        && peek(b + 3 * PG as i64) == 0
        && unmap(a, 8 * PG) == EINVAL
        && protect(a + PG as i64, 2 * PG, RW) == EINVAL
        && unmap(a, 2 * PG) == 0
        && unmap(b + 2 * PG as i64, 2 * PG) == 0
}
/// More memory than there is, is an answer; addresses without memory are not counted.
fn short() -> bool {
    let len = 20 << 30;
    let r = map(len, RW);
    let a = map(len, PROT_NONE);
    r == ENOMEM && a > 0 && protect(a, len, RW) == ENOMEM && protect(a, PG, RW) == 0 && peek(a) == 0 && unmap(a, len) == 0
}
/// The first stack grows as it is used, to nearly its whole size.
fn stack() -> bool {
    /// Down to 7 MiB below `top`; each frame's words must still be its own on the way back.
    #[inline(never)]
    fn down(top: usize, n: u64) -> bool {
        let b = black_box([n; 128]);
        let deep = top - b.as_ptr() as usize >= (USER_STACK_MAIN - MIB) as usize;
        (deep || down(top, n + 1)) && black_box(&b).iter().all(|&w| w == n)
    }
    let here = 0u8;
    down(black_box(&here) as *const u8 as usize, 0)
}
/// This program: each page is the one its address in the table says.
fn image() -> bool {
    // SAFETY: the table above.
    let t = unsafe { &big_table };
    let step = (PAGES / 512).max(1);
    (0..PAGES).step_by(step).chain([PAGES - 1]).all(|i| {
        let p = black_box(t)[i] as *const u64;
        // SAFETY: the page is 4096 bytes.
        unsafe { p.read_volatile() == 0x5EED_0000 + i as u64 && p.add(511).read_volatile() == 0x5A5A_5A5A_5A5A_5A5A }
    })
}

fn open_self() -> i64 {
    let p = b"/apps/MEMORY.ELF";
    sys(SYS_FILE_OPEN, [p.as_ptr() as u64, p.len() as u64, FILE_O_READ, 0])
}
fn map_file(h: i64, off: u64, len: u64, prot: u64) -> i64 {
    sys(SYS_MAP_FILE, [h as u64, off, len, prot])
}
/// The file's bytes, after the handle is closed; what is written is the program's own; the end.
fn file() -> bool {
    let h = open_self();
    let size = sys(SYS_FILE_SEEK, [h as u64, 0, 2, 0]);
    if h < 0 || size <= 0 {
        return false;
    }
    let last = (size as u64 - 1) & !(PG - 1);
    let (a, b) = (map_file(h, PG, 40 * PG, RW), map_file(h, PG, 40 * PG, PROT_READ));
    let c = map_file(h, last, PG, PROT_READ);
    let refused = map_file(h, 1, PG, PROT_READ) == EINVAL
        && map_file(h, last + PG, PG, PROT_READ) == EINVAL
        && map_file(h, last, 2 * PG, PROT_READ) == EINVAL
        && map_file(h, 0, PG, PROT_WRITE | PROT_EXEC) == EINVAL;
    static mut BUF: [u8; 40 * PG as usize] = [0; 40 * PG as usize];
    let buf = &raw mut BUF;
    let read = sys(SYS_FILE_READ, [h as u64, buf as u64, 40 * PG, PG]) == 40 * PG as i64;
    let closed = sys(SYS_FILE_CLOSE, [h as u64, 0, 0, 0]) == 0;
    if a <= 0 || b <= 0 || c <= 0 || !(refused && read && closed) {
        return false;
    }
    // SAFETY: both are 40 pages, mapped; BUF is this thread's.
    let (m, buf) = unsafe { (core::slice::from_raw_parts(b as *const u8, 40 * PG as usize), &*buf) };
    let same = m == buf;
    let was = peek(a);
    poke(a, !was);
    let own = peek(b) == was && peek(a) == !was;
    let end = (size as u64 - last) as usize;
    // SAFETY: the last page.
    let zeros = unsafe { core::slice::from_raw_parts(c as *const u8, PG as usize) }[end..].iter().all(|&b| b == 0);
    same && own && zeros && unmap(a, 40 * PG) == 0 && unmap(b, 40 * PG) == 0 && unmap(c, PG) == 0
}
/// Code that is run from a map of this file: `says_2`, wherever the file has it.
fn file_code() -> bool {
    // SAFETY: the linker's name for the first byte of the program, its headers.
    let base = (&raw const __ehdr_start) as i64;
    let half = |at: i64| (peek(at & !7) >> ((at & 7) * 8)) as u16 as i64;
    let va = says_2 as *const () as i64 - base;
    let (phoff, size, n) = (peek(base + 32) as i64, half(base + 54), half(base + 56));
    let Some(off) = (0..n).map(|i| base + phoff + i * size).find_map(|p| {
        let (kind, off, at, len) = (peek(p) as u32, peek(p + 8) as i64, peek(p + 16) as i64, peek(p + 32) as i64);
        (kind == 1 && va >= at && va < at + len).then_some(va - at + off)
    }) else {
        return false;
    };
    let h = open_self();
    let page = off as u64 & !(PG - 1);
    let len = (2 * PG).min(sys(SYS_FILE_SEEK, [h as u64, 0, 2, 0]) as u64 - page);
    let a = map_file(h, page, len, RX);
    sys(SYS_FILE_CLOSE, [h as u64, 0, 0, 0]);
    a > 0 && run(a + off - page as i64) == 2 && unmap(a, len) == 0
}

static GO: AtomicU32 = AtomicU32::new(0);
static mut WHERE: i64 = 0;
fn start(job: extern "C" fn(), len: u64) -> (i64, i64) {
    let a = map(len, RW);
    let d = ThreadStart {
        entry: thread_entry as *const () as u64,
        sp: a as u64 + len,
        arg: job as usize as u64,
        tp: 0,
        map_addr: a as u64,
        map_len: len,
        flags: 0,
    };
    (if a > 0 { sys(SYS_THREAD_START, [&d as *const _ as u64, core::mem::size_of::<ThreadStart>() as u64, 0, 0]) } else { a }, a)
}
extern "C" fn thread(job: extern "C" fn()) -> ! {
    job();
    sys(SYS_THREAD_EXIT, [0; 4]);
    loop {}
}
/// A thread's stack goes with it: after the join its addresses are nobody's.
fn thread_stack() -> bool {
    extern "C" fn nothing() {}
    (0..50).all(|_| {
        let (h, a) = start(nothing, 2 * MIB);
        h >= 0 && sys(SYS_THREAD_JOIN, [h as u64, 0, 0, 0]) == 0 && unmap(a, 2 * MIB) == EINVAL
    })
}
/// One thread has the kernel copy into memory that another takes away. Each copy is whole or refused, and neither the
/// program nor the kernel ends by it.
fn race() -> bool {
    extern "C" fn reads() {
        let h = open_self();
        while GO.load(Acquire) == 0 {
            // SAFETY: written before the thread began.
            let r = sys(SYS_FILE_READ, [h as u64, unsafe { WHERE } as u64, 256 * 1024, 0]);
            if r != 256 * 1024 && r != EFAULT && r != EAGAIN {
                GO.store(2, Release);
            }
        }
        sys(SYS_FILE_CLOSE, [h as u64, 0, 0, 0]);
    }
    let len = 256 * 1024;
    let a = map(len, PROT_NONE);
    unsafe { WHERE = a };
    let (h, _) = start(reads, 64 * 1024);
    let mut ok = a > 0 && h >= 0;
    for _ in 0..300 {
        ok &= protect(a, len, RW) == 0;
        sys(SYS_YIELD, [0; 4]);
        ok &= protect(a, len, PROT_NONE) == 0;
    }
    ok &= GO.swap(1, AcqRel) == 0;
    ok && sys(SYS_THREAD_JOIN, [h as u64, 0, 0, 0]) == 0 && unmap(a, len) == 0
}

/// How many parts there are; the kernel's half has the same number.
const PARTS: usize = 11;

#[inline(never)]
#[allow(unconditional_recursion)] // that is what it is for
fn deep(n: u64) -> u64 {
    let b = black_box([n; 64]);
    deep(n + 1) + b[(n % 64) as usize]
}

extern "C" fn main() -> ! {
    let code = match args().and_then(|a| a.get(1)).and_then(|w| core::str::from_utf8(w).ok()) {
        Some("parts") => {
            let parts: [fn() -> bool; PARTS] = [zeroed, code, reserve, border, short, stack, image, file, file_code, thread_stack, race];
            parts.iter().enumerate().fold(0u64, |bits, (i, p)| bits | (p() as u64) << i)
        }
        // The last three do not come back.
        Some("write") => {
            let a = map(PG, RW);
            put_code(a, says_1);
            if protect(a, PG, RX) == 0 && run(a) == 1 {
                poke(a, 0);
            }
            1
        }
        Some("reserved") => {
            poke(map(PG, PROT_NONE), 1);
            1
        }
        Some("deep") => deep(0),
        _ => 2,
    };
    sys(SYS_EXIT, [code, 0, 0, 0]);
    loop {}
}

#[used]
#[unsafe(link_section = ".note.unaos.app")]
static APP_NOTE: AppNote = AppNote::new(0);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sys(SYS_EXIT, [3, 0, 0, 0]);
    loop {}
}
