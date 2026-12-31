// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A static program with no libc: each case makes the calls itself and prints `name=value`. What it is told is what any
//! static program is told. Built by tests/lane.rs.

#![no_std]
#![no_main]

use core::arch::{asm, global_asm};

global_asm!(".globl _start", "_start:", "mov rdi, rsp", "and rsp, -16", "call main");

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sys(231, [99, 0, 0, 0, 0, 0]);
    loop {}
}

// no libc: the compiler's own calls
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(d: *mut core::ffi::c_void, c: i32, n: usize) -> *mut core::ffi::c_void {
    unsafe { asm!("rep stosb", inout("rcx") n => _, inout("rdi") d => _, in("al") c as u8) };
    d
}
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(d: *mut core::ffi::c_void, s: *const core::ffi::c_void, n: usize) -> *mut core::ffi::c_void {
    unsafe { asm!("rep movsb", inout("rcx") n => _, inout("rdi") d => _, inout("rsi") s => _) };
    d
}

#[unsafe(no_mangle)]
extern "C" fn rust_eh_personality() {}

fn sys(nr: u64, a: [u64; 6]) -> i64 {
    let r: i64;
    unsafe {
        asm!("syscall", inlateout("rax") nr as i64 => r, in("rdi") a[0], in("rsi") a[1], in("rdx") a[2], in("r10") a[3], in("r8") a[4],
            in("r9") a[5], out("rcx") _, out("r11") _);
    }
    r
}

fn s3(nr: u64, a: u64, b: u64, c: u64) -> i64 {
    sys(nr, [a, b, c, 0, 0, 0])
}

fn put(b: &[u8]) {
    s3(1, 1, b.as_ptr() as u64, b.len() as u64);
}

fn say(name: &str, v: i64) {
    let (mut b, mut n, mut x) = ([0u8; 24], 24, v.unsigned_abs());
    loop {
        n -= 1;
        b[n] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 {
            break;
        }
    }
    if v < 0 {
        n -= 1;
        b[n] = b'-';
    }
    put(name.as_bytes());
    put(b"=");
    put(&b[n..]);
    put(b"\n");
}

const RW: u64 = 0o102; // O_RDWR | O_CREAT
const CWD: u64 = -100i64 as u64;

fn at_of(v: &[u64]) -> u64 {
    v.as_ptr() as u64
}

fn open(p: &[u8], fl: u64) -> i64 {
    s3(2, p.as_ptr() as u64, fl, 0o644)
}

fn word(b: &[u8], at: usize, n: usize) -> i64 {
    let mut v = 0i64;
    for i in 0..n {
        v |= (b[at + i] as i64) << (8 * i);
    }
    v
}

static mut NAMES: [u8; 390] = [0; 390];

/// A thread that asks the lane one thing, sleeps and ends itself.
unsafe extern "C" fn sleeper() -> ! {
    s3(63, (&raw mut NAMES) as u64, 0, 0);
    let t = [0u64, 400_000_000];
    s3(35, t.as_ptr() as u64, 0, 0);
    s3(60, 0, 0, 0);
    loop {}
}

static mut STACKS: [[u64; 256]; 80] = [[0; 256]; 80];
static mut BIG: [u8; 3 << 20] = [0; 3 << 20];

fn thread(i: usize) -> i64 {
    unsafe {
        let top = (&raw mut STACKS[i]).cast::<u64>().add(255);
        let r: i64;
        asm!("syscall", "test rax, rax", "jnz 2f", "jmp {f}", "2:", f = sym sleeper, inlateout("rax") 56i64 => r, in("rdi") 0x10f00u64,
            in("rsi") top, in("rdx") 0, in("r10") 0, in("r8") 0, out("rcx") _, out("r11") _);
        r
    }
}

fn fork() -> i64 {
    s3(57, 0, 0, 0)
}

fn exec(path: &[u8], argv: *const u64) -> i64 {
    s3(59, path.as_ptr() as u64, argv as u64, 0)
}

/// The image's own auxiliary vector gives the vDSO, as a libc finds it.
fn vdso_clock(sp: *const u64, id: u64) -> (i64, i64) {
    unsafe {
        let argc = *sp as usize;
        let mut p = sp.add(argc + 2);
        while *p != 0 {
            p = p.add(1);
        }
        p = p.add(1);
        while *p != 33 {
            if *p == 0 {
                return (-1, -1);
            }
            p = p.add(2);
        }
        let base = *p.add(1);
        let rd = |o: u64| *((base + o) as *const u64);
        let rw = |o: u64| *((base + o) as *const u32) as u64;
        let (sh, n) = (rd(40), *((base + 60) as *const u16) as u64);
        for i in 0..n {
            let s = sh + i * 64;
            if rw(s + 4) != 11 {
                continue;
            }
            let strs = rd(sh + rw(s + 40) * 64 + 24);
            let mut e = rd(s + 24);
            while e < rd(s + 24) + rd(s + 32) {
                let name = (base + strs + rw(e)) as *const u8;
                let want = b"__vdso_clock_gettime\0";
                if (0..want.len()).all(|k| *name.add(k) == want[k]) {
                    let f: extern "C" fn(u64, *mut i64) -> i32 = core::mem::transmute(base + rd(e + 8));
                    let mut t = [0i64; 2];
                    let r = f(id, t.as_mut_ptr());
                    return if r == 0 { (t[0], t[1]) } else { (r as i64, 0) };
                }
                e += 24;
            }
        }
        (-2, -2)
    }
}

#[unsafe(no_mangle)]
extern "C" fn main(sp: *const u64) -> ! {
    let arg = |i: usize| -> &'static [u8] {
        unsafe {
            if i as u64 >= *sp {
                return b"\0";
            }
            let p = *sp.add(1 + i) as *const u8;
            let mut n = 0;
            while p.add(n).read_volatile() != 0 {
                n += 1;
            }
            core::slice::from_raw_parts(p, n + 1)
        }
    };
    let case = arg(1);
    let case = core::str::from_utf8(&case[..case.len() - 1]).unwrap_or("?");
    let mut b = [0u8; 512];
    let bp = b.as_mut_ptr() as u64;
    // the thread pointer first, as every libc does
    s3(158, 0x1002, bp, 0);
    match case {
        // every number asked for, its answer: `absent 23 41 …`
        "absent" => {
            for i in 2.. {
                let a = arg(i);
                if a.len() < 2 {
                    break;
                }
                let n = a[..a.len() - 1].iter().fold(0u64, |n, d| n * 10 + (*d - b'0') as u64);
                say(core::str::from_utf8(&a[..a.len() - 1]).unwrap_or("?"), sys(n, [0; 6]));
            }
        }
        "ioctl" => {
            let mut p = [0i32; 2];
            s3(293, p.as_mut_ptr() as u64, 0, 0);
            let one = 1i32;
            say("fionbio", s3(16, p[0] as u64, 0x5421, &one as *const i32 as u64));
            say("tcgets_pipe", s3(16, p[0] as u64, 0x5401, bp));
            say("tcgets_console", s3(16, 1, 0x5401, bp));
            say("winsize", s3(16, 1, 0x5413, bp));
            say("rows", word(&b, 0, 2));
            say("cols", word(&b, 2, 2));
        }
        "fcntl" => {
            let f = open(b"f\0", RW) as u64;
            let l = [1u64, 0, 1, 0];
            say("setlk", s3(72, f, 6, l.as_ptr() as u64));
            say("dupfd", (s3(72, f, 1030, 20) >= 20) as i64);
            say("getfd", s3(72, f, 1, 0));
            say("setfl", s3(72, f, 4, 0o4000));
        }
        "prctl" => {
            say("setname", s3(157, 15, b"x\0".as_ptr() as u64, 0));
            say("getname", s3(157, 16, bp, 0));
            say("name0", b[0] as i64);
            say("dumpable", s3(157, 3, 0, 0));
            say("arch", s3(158, 0x1001, 0, 0));
        }
        "futex" => {
            let w = 1u32;
            let u = &w as *const u32 as u64;
            say("wake", s3(202, u, 129, 1));
            say("wait", s3(202, u, 128, 0));
            say("lock_pi", s3(202, u, 134, 0));
        }
        "stat" => {
            say("mk", open(b"x.sh\0", RW));
            s3(90, b"x.sh\0".as_ptr() as u64, 0o755, 0);
            say("stat", s3(4, b"run.sh\0".as_ptr() as u64, bp, 0));
            say("mode", word(&b, 24, 4));
            say("mtime", word(&b, 88, 8));
            say("nlink", word(&b, 16, 8));
            say("inode", word(&b, 8, 8));
            let f = open(b"run.sh\0", 0) as u64;
            say("fstat", s3(5, f, bp, 0));
            say("fmtime", word(&b, 88, 8));
            say("statx", sys(332, [CWD, b"run.sh\0".as_ptr() as u64, 0, 0xfff, bp, 0]));
            say("xmtime", word(&b, 112, 8));
            say("xnsec", word(&b, 120, 4));
            say("fstatx", sys(332, [f, b"\0".as_ptr() as u64, 0x1000, 0xfff, bp, 0]));
            say("fxmtime", word(&b, 112, 8));
            say("missing", s3(4, b"nope\0".as_ptr() as u64, bp, 0));
            say("access_x", s3(21, b"plain\0".as_ptr() as u64, 1, 0));
            say("access_w", s3(21, b"/etc/passwd\0".as_ptr() as u64, 2, 0));
        }
        "stamps" => {
            let at = |p: &[u8], b: &mut [u8]| {
                s3(4, p.as_ptr() as u64, b.as_mut_ptr() as u64, 0);
                word(b, 88, 8) * 1_000_000_000 + word(b, 96, 8)
            };
            at(b"../elsewhere\0", &mut b); // a file of another volume, dated ahead
            // written a, b, c in one breath, asked for in the other order
            for p in [b"a\0", b"b\0", b"c\0"] {
                let f = open(p, RW) as u64;
                s3(1, f, p.as_ptr() as u64, 1);
                s3(3, f, 0, 0);
            }
            let (tc, tb, ta) = (at(b"c\0", &mut b), at(b"b\0", &mut b), at(b"a\0", &mut b));
            say("rising", (ta < tb && tb < tc) as i64);
            say("a_ns", ta % 1_000_000_000);
            say("a_sec", ta / 1_000_000_000);
            say("b_ns", tb % 1_000_000_000);
            say("c_above_b", (tc > tb) as i64);
            say("again", (at(b"b\0", &mut b) == tb) as i64);
            let f = open(b"b\0", 0) as u64;
            s3(5, f, b.as_mut_ptr() as u64, 0);
            say("by_fd", (word(&b, 88, 8) * 1_000_000_000 + word(&b, 96, 8) == tb) as i64);
            // utimensat: a given time, UTIME_OMIT, UTIME_NOW
            let mut t = [0u64, 0x3fff_fffe, 1_000_000_000, 7];
            say("set", sys(280, [CWD, b"a\0".as_ptr() as u64, t.as_ptr() as u64, 0, 0, 0]));
            say("given", at(b"a\0", &mut b));
            t[3] = 0x3fff_fffe;
            sys(280, [CWD, b"a\0".as_ptr() as u64, t.as_ptr() as u64, 0, 0, 0]);
            say("omitted", at(b"a\0", &mut b));
            // a given time ahead (by less than what would count as a clock set back) is no part of the sequence: what is stamped after is below it
            let ahead = tc + 1_500_000_000;
            let far = [0u64, 0x3fff_fffe, (ahead / 1_000_000_000) as u64, (ahead % 1_000_000_000) as u64];
            sys(280, [CWD, b"c\0".as_ptr() as u64, far.as_ptr() as u64, 0, 0, 0]);
            t[3] = 0x3fff_ffff;
            sys(280, [CWD, b"a\0".as_ptr() as u64, t.as_ptr() as u64, 0, 0, 0]);
            say("fresh", (at(b"a\0", &mut b) > tc) as i64);
            say("below_given", (at(b"a\0", &mut b) < ahead) as i64);
            t[3] = 1_000_000_000;
            say("odd", sys(280, [CWD, b"a\0".as_ptr() as u64, t.as_ptr() as u64, 0, 0, 0]));
            // utimes and futimesat, in seconds and microseconds, where the copy has them
            let u = [5u64, 6, 1_000_000_000, 8];
            say("utimes", s3(235, b"a\0".as_ptr() as u64, u.as_ptr() as u64, 0));
            say("by_utimes", at(b"a\0", &mut b));
            let u = [5u64, 6, 1_000_000_001, 9];
            say("futimesat", s3(261, CWD, b"a\0".as_ptr() as u64, u.as_ptr() as u64));
            say("by_futimesat", at(b"a\0", &mut b));
            let u = [5u64, 6, 7, 1_000_000];
            say("utimes_odd", s3(235, b"a\0".as_ptr() as u64, u.as_ptr() as u64, 0));
            s3(3, f, 0, 0);
            // a rename over a file: the one that was written keeps its stamp
            say("over", s3(82, b"c\0".as_ptr() as u64, b"b\0".as_ptr() as u64, 0));
            say("over_kept", (at(b"b\0", &mut b) == ahead) as i64);
        }
        "reuse" => {
            // a thread's number, once the thread has ended, becomes a process's
            let t = thread(0);
            let ms = [0u64, 800_000_000];
            s3(35, ms.as_ptr() as u64, 0, 0);
            let (mut n, mut v) = ([0u8; 8], t - 1);
            for i in (0..8).rev() {
                n[i] = b'0' + (v % 10) as u8;
                v /= 10;
            }
            let f = open(b"/proc/sys/kernel/ns_last_pid\0", 1);
            s3(1, f as u64, n.as_ptr() as u64, 8);
            s3(3, f as u64, 0, 0);
            if fork() == 0 {
                say("same_number", (s3(39, 0, 0, 0) == t) as i64);
                let f = open(b"plain\0", 0) as u64;
                say("fstat", s3(5, f, bp, 0));
                say("size", word(&b, 48, 8));
                s3(231, 0, 0, 0);
            }
            sys(61, [u64::MAX, 0, 0, 0, 0, 0]);
        }
        "paths" => {
            say("null", open(b"/dev/null\0", 0));
            say("maps", open(b"/proc/self/maps\0", 0));
            say("cgroup", open(b"/sys/kernel\0", 0));
            say("dotdot", open(b"/etc/../dev/null\0", 0));
            say("statproc", s3(4, b"/proc\0".as_ptr() as u64, bp, 0));
            say("chdir", s3(80, b"/proc\0".as_ptr() as u64, 0, 0));
            say("exe", (s3(89, b"/proc/self/exe\0".as_ptr() as u64, bp, 500) > 0) as i64);
            say("exe0", b[0] as i64);
            say("link", s3(89, b"/etc/passwd\0".as_ptr() as u64, bp, 500));
            say("nolink", s3(89, b"/etc/nope\0".as_ptr() as u64, bp, 500));
        }
        "write" => {
            say("inside", (open(b"new\0", RW) >= 0) as i64);
            say("outside", open(b"/etc/una-lane-probe\0", RW));
            say("existing", open(b"/etc/passwd\0", 1));
            say("mkdir", s3(83, b"/etc/una-lane-probe\0".as_ptr() as u64, 0o755, 0));
            say("unlink", s3(87, b"/etc/una-lane-nope\0".as_ptr() as u64, 0, 0));
            open(b"a\0", RW);
            open(b"b\0", RW);
            say("onto", s3(82, b"a\0".as_ptr() as u64, b"b\0".as_ptr() as u64, 0));
            say("fresh", s3(82, b"a\0".as_ptr() as u64, b"c\0".as_ptr() as u64, 0));
        }
        "files" => {
            let f = open(b"big\0", RW) as u64;
            say("limit", s3(77, f, 128 << 20, 0));
            say("over", s3(77, f, (128 << 20) + 1, 0));
            say("back", s3(77, f, 0, 0));
            unsafe {
                let p = (&raw mut BIG).cast::<u8>();
                *p.add((1 << 20) - 1) = 7;
                say("write", s3(1, f, p as u64, 3 << 20));
                say("at", s3(8, f, 0, 1));
                *p.add((1 << 20) - 1) = 0;
                s3(77, f, 3 << 20, 0);
                s3(8, f, 0, 0);
                say("read", s3(0, f, p as u64, 3 << 20));
                say("last", *p.add((1 << 20) - 1) as i64);
            }
            say("punch", sys(285, [f, 3, 0, 4096, 0, 0]));
            say("whence", s3(8, f, 0, 4));
            say("sync", s3(74, f, 0, 0));
            say("fds", {
                let mut n = 0;
                while s3(32, 1, 0, 0) >= 0 {
                    n += 1;
                }
                n + 4
            });
        }
        "memory" => {
            say("mmap_wx", sys(9, [0, 4096, 7, 0x22, u64::MAX, 0]));
            let m = sys(9, [0, 4096, 3, 0x22, u64::MAX, 0]);
            say("mmap", (m > 0) as i64);
            say("protect_wx", s3(10, m as u64, 4096, 7));
            say("protect", s3(10, m as u64, 4096, 5));
            say("hint", s3(28, m as u64, 4096, 0x4242));
            say("dontneed", s3(28, m as u64, 4096, 4));
        }
        "machine" => {
            say("uname", s3(63, bp, 0, 0));
            say("release0", b[130] as i64);
            say("sys_u", (b[65] == b'u') as i64);
            say("affinity", s3(204, 0, 8, bp));
            say("mask", word(&b, 0, 8));
            say("rlimit", sys(302, [0, 7, 0, bp, 0, 0]));
            say("files", word(&b, 0, 8));
            let new = [1u64, 1];
            say("setlimit", sys(302, [0, 7, new.as_ptr() as u64, 0, 0, 0]));
            say("dup_after", (s3(32, 1, 0, 0) >= 0) as i64);
            say("usage", s3(98, 0, bp, 0));
        }
        "clock" => {
            let mut t = [0i64; 2];
            say("call", s3(228, 0, t.as_mut_ptr() as u64, 0));
            say("sec", t[0]);
            say("rest", t[1] % 1_000_000);
            let (s, n) = vdso_clock(sp, 0);
            say("vsec", s);
            say("vrest", n % 1_000_000);
            say("vbad", (vdso_clock(sp, 0).0 >= t[0]) as i64);
        }
        "threads" => {
            let mut n = 0;
            let mut last = 0;
            for i in 0..80 {
                last = thread(i);
                if last < 0 {
                    break;
                }
                n += 1;
            }
            say("started", n);
            say("last", if last < 0 { last } else { 0 });
        }
        "procs" => {
            let mut n = 1;
            let mut last = 0;
            for _ in 0..40 {
                last = fork();
                if last == 0 {
                    let t = [0u64, 400_000_000];
                    s3(35, t.as_ptr() as u64, 0, 0);
                    s3(231, 0, 0, 0);
                }
                if last < 0 {
                    break;
                }
                n += 1;
            }
            say("running", n);
            say("last", if last < 0 { last } else { 0 });
        }
        // posix_spawn's own shape: memory shared, the parent waiting. On UnaOS neither is so.
        "spawn" => {
            static mut SHARED: u64 = 0;
            let mut stack = [0u64; 128];
            let args: [u64; 11] = [0x4100, 0, 0, 0, 17, stack.as_mut_ptr() as u64, 1024, 0, 0, 0, 0];
            let r: i64;
            unsafe {
                asm!("syscall", "test rax, rax", "jnz 2f", "mov qword ptr [{s}], 5", "mov eax, 231", "xor edi, edi", "syscall", "2:",
                    s = in(reg) &raw mut SHARED, inlateout("rax") 435i64 => r, in("rdi") args.as_ptr(), in("rsi") 64, out("rcx") _, out("r11") _);
                let mut st = 0i32;
                sys(61, [r as u64, &mut st as *mut i32 as u64, 0, 0, 0, 0]);
                say("child", (r > 0) as i64);
                say("seen", *(&raw const SHARED) as i64);
            }
        }
        "exec" => {
            say("script", exec(b"run.sh\0", [b"x\0".as_ptr() as u64, 0].as_ptr()));
            let one = b"x\0".as_ptr() as u64;
            let mut many = [one; 260];
            many[257] = 0;
            say("args257", exec(b"/no/such\0", many.as_ptr()));
            say("window", exec(b"high.elf\0", [one, 0].as_ptr()));
            say("missing", exec(b"/no/such\0", [one, 0].as_ptr()));
            let p = fork();
            if p == 0 {
                exec(b"noexec.elf\0", [one, b"ok\0".as_ptr() as u64, 0].as_ptr());
                s3(231, 9, 0, 0);
            }
            let mut st = 0i32;
            sys(61, [p as u64, &mut st as *mut i32 as u64, 0, 0, 0, 0]);
            say("nobit", (st >> 8) as i64);
        }
        // what a layer answers that keeps times, dates and open files (hand-bench.tsv)
        "kept" => {
            let at = |b: &[u8]| b.as_ptr() as u64;
            let run = at(b"run.sh\0");
            say("mode_script", (s3(4, run, bp, 0) == 0) as i64 * word(&b, 24, 4));
            say("mode_plain", (s3(4, at(b"plain\0"), bp, 0) == 0) as i64 * word(&b, 24, 4));
            say("mode_noexec", (s3(4, at(b"noexec.elf\0"), bp, 0) == 0) as i64 * word(&b, 24, 4));
            let when = [1_000_000_000u64, 123_456_789, 1_100_000_000, 987_654_321];
            say("utimens", sys(280, [CWD, run, at_of(&when), 0, 0, 0]));
            let f = open(b"run.sh\0", 0) as u64;
            for (n, a) in [("stat", [4, run, bp, 0, 0]), ("lstat", [6, run, bp, 0, 0]), ("fstat", [5, f, bp, 0, 0]), ("newfstatat", [262, CWD, run, bp, 0])] {
                say(n, sys(a[0], [a[1], a[2], a[3], a[4], 0, 0]));
                say("atime", word(&b, 72, 8));
                say("atime_ns", word(&b, 80, 8));
                say("mtime", word(&b, 88, 8));
                say("mtime_ns", word(&b, 96, 8));
                b[72..120].fill(0);
            }
            say("statx", sys(332, [CWD, run, 0, 0xfff, bp, 0]));
            say("xmtime", word(&b, 112, 8));
            say("xmtime_ns", word(&b, 120, 4));
            // the two older calls: seconds and microseconds
            let us = [1_200_000_000u64, 654_321, 1_300_000_000, 123_456];
            for (n, a) in [("utimes", [235, run, at_of(&us), 0]), ("futimesat", [261, CWD, run, at_of(&us)])] {
                sys(280, [CWD, run, at_of(&when), 0, 0, 0]);
                say(n, sys(a[0], [a[1], a[2], a[3], 0, 0, 0]));
                s3(4, run, bp, 0);
                say("us_mtime", word(&b, 88, 8));
                say("us_mtime_ns", word(&b, 96, 8));
            }
            say("utimens_out", sys(280, [CWD, at(b"/etc/passwd\0"), 0, 0, 0, 0]));
            say("utimens_none", sys(280, [CWD, at(b"nope\0"), 0, 0, 0, 0]));
            say("utimens_flag", sys(280, [CWD, run, 0, 0x1000, 0, 0]));
            say("mkdir_there", s3(83, at(b"/etc\0"), 0o755, 0));
            say("mkdir_out", s3(83, at(b"/etc/una-lane-probe\0"), 0o755, 0));
            say("unlink_none", s3(87, at(b"/etc/una-lane-nope\0"), 0, 0));
            say("unlink_out", s3(87, at(b"/etc/passwd\0"), 0, 0));
            s3(3, open(b"a\0", RW) as u64, 0, 0);
            s3(3, open(b"b\0", RW) as u64, 0, 0);
            say("onto", s3(82, at(b"a\0"), at(b"b\0"), 0));
            let held = open(b"c\0", RW) as u64;
            say("onto_open", s3(82, at(b"b\0"), at(b"c\0"), 0));
            s3(3, held, 0, 0);
            s3(83, at(b"d\0"), 0o755, 0);
            say("onto_folder", s3(82, at(b"b\0"), at(b"d\0"), 0));
            say("chmod", s3(90, run, 0o644, 0));
            say("chmod_ro", s3(90, run, 0o444, 0));
            say("fchmod_ro", s3(91, f, 0o444, 0));
            say("chown", s3(92, run, 0, u64::MAX));
            say("chown_other", s3(92, run, 5, 5));
            say("fchown_other", s3(93, f, 5, 5));
            say("link", s3(86, at(b"b\0"), at(b"b2\0"), 0));
            say("link_there", s3(86, at(b"b\0"), at(b"c\0"), 0));
            say("link_none", s3(86, at(b"nope\0"), at(b"b2\0"), 0));
            say("statfs", s3(137, at(b".\0"), bp, 0));
            say("volume", word(&b, 0, 8));
            say("free", (word(&b, 24, 8) > 0 && word(&b, 24, 8) < word(&b, 16, 8)) as i64);
            say("fstatfs", s3(138, f, bp, 0));
            say("access2", sys(439, [CWD, run, 4, 0, 0, 0]));
            let (one, now) = ([1u64, 1], [256u64, 256]);
            say("limit", sys(302, [0, 7, at_of(&one), 0, 0, 0]));
            say("limit_same", s3(160, 7, at_of(&now), 0));
            say("clock_bad", s3(228, 12, bp, 0));
            let mut t = [0i64; 2];
            for (n, id) in [("date", 0), ("uptime", 1)] {
                s3(228, id, t.as_mut_ptr() as u64, 0);
                say(n, t[0]);
            }
            say("rest", t[1] % 1_000_000);
            for (n, id) in [("vdate", 0), ("vcoarse", 5), ("vuptime", 1), ("vbad", 12)] {
                say(n, vdso_clock(sp, id).0);
            }
            say("time", s3(201, 0, 0, 0));
            say("null", (open(b"/dev/null\0", 1) >= 0) as i64);
            say("null_mode", (s3(4, at(b"/dev/null\0"), bp, 0) == 0) as i64 * word(&b, 24, 4));
            say("tty", open(b"/dev/tty\0", 0));
            // as root the next ones would strike the host's own device: only where the lane answers for /dev
            let shaped = open(b"/dev/una-lane-probe\0", RW);
            say("new_dev", shaped);
            if shaped == -13 {
                say("onto_null", s3(82, at(b"b\0"), at(b"/dev/null\0"), 0));
                say("rmdir_dev", s3(84, at(b"/dev/null\0"), 0, 0));
                say("unlink_dev", s3(87, at(b"/dev/null\0"), 0, 0));
                say("mkdir_dev", s3(83, at(b"/dev/una-lane-probe\0"), 0o755, 0));
            }
            let l = [1u64, 0, 1, 0];
            let w = open(b"b\0", 2) as u64;
            say("access_x", s3(21, run, 1, 0));
            say("access_x_plain", s3(21, at(b"plain\0"), 1, 0));
            say("access_x_elf", s3(21, at(b"noexec.elf\0"), 1, 0));
            say("access_x_null", s3(21, at(b"/dev/null\0"), 1, 0));
            say("access_bad", s3(21, run, 8, 0));
            say("exec_plain", exec(b"plain\0", [run, 0].as_ptr()));
            say("exec_folder", exec(b"d\0", [run, 0].as_ptr()));
            let done = |path: &[u8]| {
                let p = fork();
                if p == 0 {
                    exec(path, [run, at(b"ok\0"), 0].as_ptr());
                    s3(231, 99, 0, 0);
                }
                let mut st = 0i32;
                sys(61, [p as u64, &mut st as *mut i32 as u64, 0, 0, 0, 0]);
                (st >> 8) as i64
            };
            say("exec_script", done(b"run.sh\0"));
            say("exec_elf", done(b"noexec.elf\0"));
            let mut pipe = [0i32; 2];
            s3(293, pipe.as_mut_ptr() as u64, 0, 0);
            say("winsize_pipe", s3(16, pipe[0] as u64, 0x5413, bp));
            // a pipe under a standard descriptor is no terminal
            s3(33, pipe[0] as u64, 0, 0);
            say("winsize_pipe0", s3(16, 0, 0x5413, bp));
            say("winsize", s3(16, 1, 0x5413, bp));
            let folder = open(b".\0", 0) as u64;
            say("sync_folder", s3(74, folder, 0, 0));
            say("sync_file", s3(75, w, 0, 0));
            say("sync_pipe", s3(74, pipe[0] as u64, 0, 0));
            // both widths of AT_FDCWD
            say("cwd64", sys(262, [CWD, run, bp, 0, 0, 0]));
            say("cwd32", sys(262, [CWD as u32 as u64, run, bp, 0, 0, 0]));
            let (mut t0, mut t1, past) = ([0u64; 2], [0u64; 2], [1u64, 0]);
            s3(228, 1, at_of(&t0), 0);
            say("sleep_until_past", sys(230, [1, 1, at_of(&past), 0, 0, 0]));
            let until = [t0[0], t0[1]];
            say("sleep_until_now", sys(230, [1, 1, at_of(&until), 0, 0, 0]));
            s3(228, 1, at_of(&t1), 0);
            say("slept_s", (t1[0] - t0[0]) as i64);
            t0[0] = 0;
            t1[0] = 0;
            say("futimes", s3(280, f, 0, at_of(&when)));
            say("setlk", s3(72, w, 6, at_of(&l)));
            say("ofd", s3(72, w, 37, at_of(&l)));
        }
        "socket" => {
            let mut v = [0i32; 2];
            say("inet", s3(41, 2, 1, 0));
            say("pair_inet", sys(53, [2, 1, 0, v.as_mut_ptr() as u64, 0, 0]));
            say("pair", sys(53, [1, 5, 0, v.as_mut_ptr() as u64, 0, 0]));
            say("name", s3(51, v[0] as u64, bp, bp));
        }
        "poll" => {
            let v = [[0u32, 0]; 257];
            say("many", s3(7, v.as_ptr() as u64, 257, 0));
            say("few", (s3(7, v.as_ptr() as u64, 1, 0) >= 0) as i64);
            say("random", s3(318, (&raw mut BIG) as u64, 5000, 0));
            say("waitid", sys(247, [3, 0, bp, 4, 0, 0]));
        }
        "unshaped" => {
            let w = 0u32;
            s3(202, &w as *const u32 as u64, 1, 1);
            let d = open(b".\0", 0) as u64;
            s3(217, d, bp, 512);
            let f = open(b"held\0", RW);
            s3(82, b"held\0".as_ptr() as u64, b"held2\0".as_ptr() as u64, 0);
            s3(87, b"held2\0".as_ptr() as u64, 0, 0);
            s3(3, f as u64, 0, 0);
            let o = open(b"synced\0", RW | 0o4010000) as u64;
            s3(74, o, 0, 0);
            s3(75, o, 0, 0);
            let m = sys(9, [0, 4096, 3, 0x22, u64::MAX, 0]) as u64;
            s3(26, m, 4096, 4);
            // syncfs has no arm
            say("syncs", (s3(306, o, 0, 0) == 0) as i64);
            say("done", 1);
        }
        "wait" => {
            say("up", 1);
            let t = [2u64, 0];
            s3(35, t.as_ptr() as u64, 0, 0);
        }
        "ok" => {}
        _ => say("unknown_case", 1),
    }
    s3(231, 0, 0, 0);
    loop {}
}
