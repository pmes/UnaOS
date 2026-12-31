#![no_std]
#![no_main]
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// NATIVEFILE: FILES.ELF, a program that uses every call of una-abi's NATIVEFILE block. `tests nativefile` launches it:
//
//   legs <folder>     every leg below, in that empty folder; one line for each that is not good; exit(ran << 15 | passed)
//   append <file>     write RECORDS records of its own to the end of the file, then end
//   more <folder>     as `legs`, for locks, times and handle flags; fatmore the same on a FAT
//   keep <file>       lock the file alone, write "k" to its end, and wait for a key: the kernel test kills it there
//   wait <file>       lock the file alone, waiting for it, and write "x" to its end; waits: the same shared, with "s"
//   first <file>     make the file and write "first" to it; the status is the errno, 0 = made
//   temp              ask for the folder of temporary files, make "FILES.TST" in it with that path as its contents; the status as `first`
//   hold <folder>     open a file, remove it, say so, and wait for a key: the kernel test kills it there
use una_abi::*;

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

// ── the calls ──

fn path1(n: u64, p: &[u8]) -> i64 {
    sys(n, p.as_ptr() as u64, p.len() as u64, 0, 0)
}
fn open(p: &[u8], flags: u64) -> i64 {
    sys(SYS_FILE_OPEN, p.as_ptr() as u64, p.len() as u64, flags, 0)
}
fn read(h: i64, b: &mut [u8], at: u64) -> i64 {
    sys(SYS_FILE_READ, h as u64, b.as_mut_ptr() as u64, b.len() as u64, at)
}
fn write(h: i64, b: &[u8], at: u64) -> i64 {
    sys(SYS_FILE_WRITE, h as u64, b.as_ptr() as u64, b.len() as u64, at)
}
fn seek(h: i64, off: i64, whence: u64) -> i64 {
    sys(SYS_FILE_SEEK, h as u64, off as u64, whence, 0)
}
fn close(h: i64) -> i64 {
    sys(SYS_FILE_CLOSE, h as u64, 0, 0, 0)
}
fn dup(h: i64, onto: u64) -> i64 {
    sys(SYS_FILE_DUP, h as u64, onto, 0, 0)
}
fn set_len(h: i64, n: u64) -> i64 {
    sys(SYS_FILE_SET_LEN, h as u64, n, 0, 0)
}
fn rename(a: &[u8], b: &[u8]) -> i64 {
    sys(SYS_PATH_RENAME, a.as_ptr() as u64, a.len() as u64, b.as_ptr() as u64, b.len() as u64)
}
fn stat(h: i64) -> (i64, FileStat) {
    let mut s = FileStat::default();
    let r = sys(SYS_FILE_STAT, h as u64, &mut s as *mut FileStat as u64, FILE_STAT_LEN as u64, 0);
    // SAFETY: a live local; read as the kernel left it.
    (r, unsafe { core::ptr::read_volatile(&s) })
}
fn path_stat(p: &[u8]) -> (i64, FileStat) {
    let mut s = FileStat::default();
    let r = sys(SYS_PATH_STAT, p.as_ptr() as u64, p.len() as u64, &mut s as *mut FileStat as u64, FILE_STAT_LEN as u64);
    // SAFETY: as `stat`.
    (r, unsafe { core::ptr::read_volatile(&s) })
}

const RW: u64 = FILE_O_READ | FILE_O_WRITE;

/// A new file `p` with `data` in it.
fn make(p: &[u8], data: &[u8]) -> bool {
    let h = open(p, FILE_O_WRITE | FILE_O_CREATE_NEW);
    let ok = h >= 0 && write(h, data, FILE_AT_POS) == data.len() as i64;
    close(h);
    ok
}
/// Does the file `p` hold exactly `data`?
fn holds(p: &[u8], data: &[u8]) -> bool {
    let h = open(p, FILE_O_READ);
    let r = h >= 0 && holds_h(h, data);
    close(h);
    r
}
fn holds_h(h: i64, data: &[u8]) -> bool {
    let mut b = [0xEEu8; 256];
    let n = read(h, &mut b, 0);
    n == data.len() as i64 && b[..data.len()] == *data
}

// ── words ──

struct Line {
    b: [u8; 160],
    n: usize,
}
impl Line {
    fn new() -> Line {
        Line { b: [0; 160], n: 0 }
    }
    fn put(&mut self, s: &[u8]) -> &mut Line {
        let n = s.len().min(self.b.len() - self.n);
        self.b[self.n..self.n + n].copy_from_slice(&s[..n]);
        self.n += n;
        self
    }
    fn dec(&mut self, v: i64) -> &mut Line {
        if v < 0 {
            self.put(b"-");
        }
        let (mut u, mut d, mut i) = (v.unsigned_abs(), [0u8; 20], 20);
        loop {
            i -= 1;
            d[i] = b'0' + (u % 10) as u8;
            u /= 10;
            if u == 0 {
                return self.put(&d[i..]);
            }
        }
    }
    fn say(&mut self) {
        self.put(b"\n");
        write(1, &self.b[..self.n], FILE_AT_POS);
    }
}

/// argv[i] from the kernel-written args page (empty when absent).
fn arg(i: usize) -> &'static [u8] {
    let va = USER_ARGS_VA;
    // SAFETY: the launcher maps this process's 4 KiB args page (ring-3 read-only) at `USER_ARGS_VA`.
    let page = unsafe { core::slice::from_raw_parts(va as *const u8, 4096) };
    Args::parse(page, va).and_then(|a| a.get(i)).unwrap_or(b"")
}

// ── the legs ──

/// The steps of one leg: the first that is not as it must be is said, with what it answered.
struct Leg {
    name: &'static [u8],
    ok: bool,
}
impl Leg {
    fn is(&mut self, step: &[u8], got: i64, want: i64) -> &mut Leg {
        if got != want && self.ok {
            self.ok = false;
            Line::new().put(b"[files] leg=").put(self.name).put(b" step=").put(step).put(b" got=").dec(got).put(b" want=").dec(want).say();
        }
        self
    }
    fn yes(&mut self, step: &[u8], ok: bool) -> &mut Leg {
        self.is(step, ok as i64, 1)
    }
}

fn leg_open(l: &mut Leg) {
    l.is(b"absent", open(b"a", FILE_O_READ), ENOENT);
    l.is(b"no-parent", open(b"none/a", FILE_O_WRITE | FILE_O_CREATE), ENOENT);
    l.is(b"no-flags", open(b"a", 0), EINVAL);
    l.is(b"create-to-read", open(b"a", FILE_O_READ | FILE_O_CREATE), EINVAL);
    let h = open(b"a", RW | FILE_O_CREATE);
    l.is(b"first-free", h, 3);
    l.is(b"new-taken", open(b"a", FILE_O_WRITE | FILE_O_CREATE_NEW), EEXIST);
    l.is(b"folder-to-write", open(b".", RW), EISDIR);
    l.is(b"write", write(h, b"12345", FILE_AT_POS), 5);
    let t = open(b"a", FILE_O_WRITE | FILE_O_TRUNCATE);
    l.is(b"emptied", stat(h).1.size as i64, 0);
    l.is(b"read-a-writer", read(t, &mut [0; 4], FILE_AT_POS), EBADF);
    l.is(b"close", close(h), 0).is(b"closed", close(h), EBADF).is(b"free-again", open(b"a", FILE_O_READ), h);
    l.is(b"write-a-reader", write(h, b"x", FILE_AT_POS), EBADF);
    l.is(b"bad-pointer", sys(SYS_FILE_OPEN, 8, 4, FILE_O_READ, 0), EFAULT);
    close(h);
    close(t);
}

fn leg_rw(l: &mut Leg) {
    let h = open(b"rw", RW | FILE_O_CREATE_NEW);
    let mut b = [0u8; 16];
    l.is(b"write", write(h, b"0123456789", FILE_AT_POS), 10);
    l.is(b"at", write(h, b"AB", 2), 2).is(b"kept", seek(h, 0, FILE_SEEK_CURRENT), 10);
    l.is(b"back", seek(h, -8, FILE_SEEK_END), 2).is(b"read", read(h, &mut b[..4], FILE_AT_POS), 4).yes(b"bytes", b[..4] == *b"AB45");
    l.is(b"moved", seek(h, 0, FILE_SEEK_CURRENT), 6).is(b"read-at", read(h, &mut b[..2], 0), 2).is(b"unmoved", seek(h, 0, FILE_SEEK_CURRENT), 6);
    l.is(b"before-0", seek(h, -1, FILE_SEEK_START), EINVAL).is(b"past", seek(h, 14, FILE_SEEK_START), 14);
    l.is(b"end", read(h, &mut b, FILE_AT_POS), 0).is(b"gap", write(h, b"Z", FILE_AT_POS), 1);
    l.yes(b"zeros", holds(b"rw", b"01AB456789\0\0\0\0Z"));
    l.is(b"sync", (sys(SYS_FILE_SYNC, h as u64, 0, 0, 0) >= 0) as i64, 1);
    l.is(b"bad-buffer", sys(SYS_FILE_READ, h as u64, 8, 4, 0), EFAULT);
    close(h);
}

fn leg_append(l: &mut Leg) {
    let f = FILE_O_WRITE | FILE_O_APPEND | FILE_O_CREATE;
    let (a, b) = (open(b"ap", f), open(b"ap", f));
    l.is(b"a", write(a, b"one", FILE_AT_POS), 3).is(b"b", write(b, b"two", FILE_AT_POS), 3);
    l.is(b"a2", write(a, b"three", FILE_AT_POS), 5).is(b"offset", write(b, b"!", 0), 1);
    l.yes(b"bytes", holds(b"ap", b"onetwothree!"));
    close(a);
    close(b);
}

const RECORDS: usize = 100;
const REC: usize = 16;

/// `RECORDS` records of `who` to the end of `p`. The first answer that is not `REC`, or `REC`.
fn records(p: &[u8], who: u8) -> i64 {
    let h = open(p, FILE_O_WRITE | FILE_O_APPEND);
    if h < 0 {
        return h;
    }
    let mut r = REC as i64;
    for _ in 0..RECORDS {
        r = write(h, &[who; REC], FILE_AT_POS);
        if r != REC as i64 {
            break;
        }
    }
    close(h);
    r
}

fn leg_two(l: &mut Leg) {
    const ME: &[u8] = b"/apps/FILES.ELF";
    // The child has a current folder of its own: it is given the whole path.
    let mut p = [0u8; 200];
    let n = sys(SYS_FOLDER_GET, p.as_mut_ptr() as u64, 190, 0, 0).clamp(0, 190) as usize;
    p[n..n + 4].copy_from_slice(b"/two");
    let p = &p[..n + 4];
    l.yes(b"make", make(b"two", b""));
    let w = |s: &[u8]| SpawnArg { ptr: s.as_ptr() as u64, len: s.len() as u64 };
    let v = [w(ME), w(b"append"), w(p)];
    let pid = sys(SYS_SPAWN_PATH, ME.as_ptr() as u64, ME.len() as u64, v.as_ptr() as u64, 3);
    l.yes(b"child", pid > 0);
    l.is(b"mine", records(b"two", b'P'), REC as i64);
    let all = (2 * RECORDS * REC) as i64;
    let h = open(b"two", FILE_O_READ);
    for _ in 0..600 {
        if stat(h).1.size as i64 >= all {
            break;
        }
        sys(SYS_SLEEP_MS, 50, 0, 0, 0);
    }
    l.is(b"length", stat(h).1.size as i64, all);
    let (mut mine, mut its, mut torn) = (0, 0, 0);
    let mut b = [0u8; REC];
    while read(h, &mut b, FILE_AT_POS) == REC as i64 {
        match b[0] {
            _ if b != [b[0]; REC] => torn += 1,
            b'P' => mine += 1,
            b'C' => its += 1,
            _ => torn += 1,
        }
    }
    l.is(b"torn", torn, 0).is(b"mine-kept", mine, RECORDS as i64).is(b"its-kept", its, RECORDS as i64);
    close(h);
}

fn leg_stat(l: &mut Leg) {
    l.yes(b"make", make(b"st", b"1234567"));
    let h = open(b"st", FILE_O_READ);
    let ((r, s), (q, p)) = (stat(h), path_stat(b"st"));
    l.is(b"rc", r, 0).is(b"path-rc", q, 0).yes(b"same", s == p);
    l.is(b"kind", s.kind as i64, FILE_KIND_FILE as i64).is(b"size", s.size as i64, 7);
    l.yes(b"id", s.flags & STAT_HAS_ID != 0 && s.id != 0).yes(b"time", s.flags & STAT_HAS_MTIME == 0 || s.modified > 0);
    l.is(b"folder", path_stat(b".").1.kind as i64, FILE_KIND_FOLDER as i64).is(b"absent", path_stat(b"none").0, ENOENT);
    l.is(b"through-a-file", path_stat(b"st/x").0, ENOTDIR).is(b"open-through", open(b"st/x", FILE_O_WRITE | FILE_O_CREATE), ENOTDIR);
    l.is(b"folder-through", path1(SYS_FOLDER_MAKE, b"st/x"), ENOTDIR).yes(b"make-2", make(b"st2", b"2"));
    l.is(b"rename-through", rename(b"st2", b"st/x"), ENOTDIR).is(b"new-through", rename_new(b"st2", b"st/x"), ENOTDIR).is(b"rm-2", path1(SYS_PATH_REMOVE, b"st2"), 0);
    // What this program made is its own; `/system` is somebody else's.
    let own = STAT_HAS_OWNER | STAT_OWNED;
    let (r, sys_) = path_stat(b"/system");
    let mine = if sys_.volume == s.volume { own } else { 0 }; // a FAT keeps no owners
    l.is(b"system", r, 0).is(b"mine", (s.flags & own) as i64, mine as i64).is(b"theirs", (sys_.flags & own) as i64, STAT_HAS_OWNER as i64);
    let mut u = [0xAAu8; 40];
    l.is(b"short", sys(SYS_FILE_STAT, h as u64, u.as_mut_ptr() as u64, 32, 0), 0);
    // SAFETY: a live local; read as the kernel left it.
    l.yes(b"no-more", unsafe { core::ptr::read_volatile(&u) }[32..] == [0xAA; 8]);
    l.is(b"too-short", sys(SYS_FILE_STAT, h as u64, u.as_mut_ptr() as u64, 31, 0), EINVAL);
    close(h);
}

fn leg_length(l: &mut Leg) {
    l.yes(b"make", make(b"ln", b"abcdef"));
    let h = open(b"ln", RW);
    l.is(b"cut", set_len(h, 3), 0).yes(b"cut-bytes", holds_h(h, b"abc"));
    l.is(b"grow", set_len(h, 6), 0).yes(b"grown", holds_h(h, b"abc\0\0\0")).is(b"still", seek(h, 0, FILE_SEEK_CURRENT), 0);
    l.is(b"far", set_len(h, 5 << 20), 0).is(b"far-size", stat(h).1.size as i64, 5 << 20);
    let mut b = [9u8; 4];
    l.is(b"far-read", read(h, &mut b, (5 << 20) - 4), 4).yes(b"far-zeros", b == [0; 4]);
    l.is(b"none", set_len(h, 0), 0).is(b"empty", stat(h).1.size as i64, 0);
    close(h);
}

fn leg_dup(l: &mut Leg) {
    l.yes(b"make", make(b"du", b"abcdef"));
    let h = open(b"du", FILE_O_READ);
    let d = dup(h, FILE_DUP_ANY);
    let mut b = [0u8; 2];
    l.is(b"lowest", d, h + 1).is(b"first", read(h, &mut b, FILE_AT_POS), 2);
    l.is(b"second", read(d, &mut b, FILE_AT_POS), 2).yes(b"one-position", b == *b"cd").is(b"close", close(h), 0);
    l.is(b"lives", read(d, &mut b, FILE_AT_POS), 2).yes(b"last", b == *b"ef");
    l.is(b"onto", dup(d, 40), 40).is(b"onto-itself", dup(40, 40), 40).is(b"past", dup(d, FILE_HANDLES_MAX as u64), EBADF);
    let o = open(b"du", FILE_O_READ);
    l.is(b"onto-open", dup(o, 40), 40).is(b"its-position", seek(40, 0, FILE_SEEK_CURRENT), 0).is(b"other-stays", seek(d, 0, FILE_SEEK_CURRENT), 6);
    l.is(b"not-open", dup(41, FILE_DUP_ANY), EBADF);
    close(d);
    close(o);
    close(40);
}

fn leg_folders(l: &mut Leg) {
    l.is(b"make", path1(SYS_FOLDER_MAKE, b"d"), 0).is(b"again", path1(SYS_FOLDER_MAKE, b"d"), EEXIST);
    l.is(b"no-parent", path1(SYS_FOLDER_MAKE, b"none/d"), ENOENT).yes(b"file", make(b"d/f", b"x"));
    l.is(b"full", path1(SYS_FOLDER_REMOVE, b"d"), ENOTEMPTY).is(b"a-file", path1(SYS_FOLDER_REMOVE, b"d/f"), ENOTDIR);
    l.is(b"as-file", path1(SYS_PATH_REMOVE, b"d"), EISDIR).is(b"rm", path1(SYS_PATH_REMOVE, b"d/f"), 0);
    l.is(b"remove", path1(SYS_FOLDER_REMOVE, b"d"), 0).is(b"gone", path_stat(b"d").0, ENOENT);
}

const NAMES: usize = 60;

fn name(i: usize) -> [u8; 5] {
    [b'l', b'/', b'n', b'0' + (i / 10) as u8, b'0' + (i % 10) as u8]
}

fn leg_list(l: &mut Leg) {
    l.is(b"folder", path1(SYS_FOLDER_MAKE, b"l"), 0);
    for i in 0..NAMES {
        l.yes(b"make", make(&name(i), b""));
    }
    l.yes(b"line-break", make(b"l/a\nb", b""));
    let h = open(b"l", FILE_O_READ);
    // Twice over: the second time from the start again.
    for turn in 0..2 {
        let (mut seen, mut broken, mut other, mut calls) = ([0u8; NAMES], 0, 0, 0);
        let mut b = [0u8; LIST_MIN];
        loop {
            let n = sys(SYS_FILE_LIST, h as u64, b.as_mut_ptr() as u64, b.len() as u64, 0);
            if n <= 0 {
                l.is(b"end", n, 0);
                break;
            }
            calls += 1;
            let mut at = 0;
            while at + LIST_ENTRY_LEN <= n as usize {
                let word = |i: usize| u16::from_le_bytes([b[at + i], b[at + i + 1]]) as usize;
                let (size, len) = (word(8), word(10));
                let nm = &b[at + LIST_ENTRY_LEN..at + LIST_ENTRY_LEN + len];
                match nm {
                    b"a\nb" => broken += 1,
                    [b'n', t, o] => seen[(t - b'0') as usize * 10 + (o - b'0') as usize] += 1,
                    _ => other += 1,
                }
                at += size;
            }
            if calls == 1 && turn == 0 {
                l.is(b"meanwhile-gone", path1(SYS_PATH_REMOVE, &name(30)), 0).yes(b"meanwhile-new", make(b"l/zz", b""));
            }
        }
        let once = (0..NAMES).filter(|&i| i != 30 && seen[i] == 1).count();
        l.is(b"each-once", once as i64, NAMES as i64 - 1).is(b"line-break-once", broken, 1).yes(b"pieces", calls >= 2);
        l.yes(b"changed", seen[30] <= (turn == 0) as u8 && other <= 1);
        l.is(b"again", seek(h, 0, FILE_SEEK_START), 0);
    }
    l.is(b"too-short", sys(SYS_FILE_LIST, h as u64, [0u8; 8].as_mut_ptr() as u64, 8, 0), EINVAL);
    close(h);
    // Not the program's own folder: where the programs are.
    let h = open(b"/apps", FILE_O_READ);
    let mut b = [0u8; LIST_MIN];
    l.yes(b"apps", sys(SYS_FILE_LIST, h as u64, b.as_mut_ptr() as u64, b.len() as u64, 0) > 0);
    close(h);
    for i in (0..NAMES).filter(|i| *i != 30) {
        l.is(b"clean", path1(SYS_PATH_REMOVE, &name(i)), 0);
    }
    l.is(b"clean-a", path1(SYS_PATH_REMOVE, b"l/a\nb"), 0).is(b"clean-z", path1(SYS_PATH_REMOVE, b"l/zz"), 0);
    l.is(b"empty", path1(SYS_FOLDER_REMOVE, b"l"), 0);
}

fn leg_many(l: &mut Leg) {
    l.yes(b"make", make(b"my", b"m"));
    let mut n = 3;
    let last = loop {
        let h = open(b"my", FILE_O_READ);
        if h < 0 {
            break h;
        }
        n += 1;
    };
    l.is(b"errno", last, EMFILE).is(b"count", n, FILE_HANDLES_MAX as i64);
    for h in 3..n {
        l.is(b"close", close(h), 0);
    }
}

fn leg_replace(l: &mut Leg) {
    l.yes(b"old", make(b"to", b"old")).yes(b"new", make(b"from", b"newer"));
    let (o, f) = (open(b"to", RW), open(b"from", FILE_O_READ));
    l.is(b"rename", rename(b"from", b"to"), 0).yes(b"name", holds(b"to", b"newer")).is(b"gone", path_stat(b"from").0, ENOENT);
    l.yes(b"open-old", holds_h(o, b"old")).is(b"write-old", write(o, b"O", 0), 1).yes(b"apart", holds(b"to", b"newer") && holds_h(o, b"Old"));
    l.yes(b"follows", holds_h(f, b"newer"));
    close(o);
    close(f);
    l.yes(b"closed-target", make(b"from", b"3rd")).is(b"rename-2", rename(b"from", b"to"), 0).yes(b"name-2", holds(b"to", b"3rd"));
    l.is(b"itself", rename(b"to", b"to"), 0).is(b"absent", rename(b"none", b"to"), ENOENT).yes(b"kept", holds(b"to", b"3rd"));
    path1(SYS_FOLDER_MAKE, b"r1");
    path1(SYS_FOLDER_MAKE, b"r2");
    l.yes(b"inside", make(b"r1/x", b"x")).is(b"file-on-folder", rename(b"to", b"r2"), EISDIR).is(b"folder-on-file", rename(b"r2", b"to"), ENOTDIR);
    l.is(b"folder-on-full", rename(b"r2", b"r1"), ENOTEMPTY).is(b"into-itself", rename(b"r1", b"r1/y"), EINVAL);
    l.is(b"folder-on-empty", rename(b"r1", b"r2"), 0).yes(b"moved", holds(b"r2/x", b"x")).is(b"r1-gone", path_stat(b"r1").0, ENOENT);
    l.is(b"clean", path1(SYS_PATH_REMOVE, b"r2/x") | path1(SYS_FOLDER_REMOVE, b"r2"), 0);
}

fn leg_remove(l: &mut Leg) {
    l.yes(b"make", make(b"rm", b"here"));
    let h = open(b"rm", RW);
    l.is(b"remove", path1(SYS_PATH_REMOVE, b"rm"), 0).is(b"again", path1(SYS_PATH_REMOVE, b"rm"), ENOENT);
    l.yes(b"open-lives", holds_h(h, b"here")).is(b"grows", write(h, b"!", 4), 1).yes(b"new-of-name", make(b"rm", b"other"));
    l.yes(b"apart", holds_h(h, b"here!") && holds(b"rm", b"other"));
    close(h);
}

fn leg_folder(l: &mut Leg) {
    let dir = arg(2);
    let mut b = [0u8; 200];
    let get = |b: &mut [u8]| sys(SYS_FOLDER_GET, b.as_mut_ptr() as u64, b.len() as u64, 0, 0);
    l.is(b"length", get(&mut b), dir.len() as i64).yes(b"is", b[..dir.len()] == *dir).is(b"no-room", get(&mut b[..1]), dir.len() as i64);
    l.is(b"make", path1(SYS_FOLDER_MAKE, b"in"), 0).is(b"set", path1(SYS_FOLDER_SET, b"in"), 0).yes(b"file", make(b"f", b"1"));
    l.is(b"file-as-folder", path1(SYS_FOLDER_SET, b"f"), ENOTDIR).is(b"none", path1(SYS_FOLDER_SET, b"none"), ENOENT);
    l.is(b"up", path1(SYS_FOLDER_SET, b"./x/../.."), 0).is(b"back", get(&mut b), dir.len() as i64).yes(b"there", holds(b"in/f", b"1"));
    l.is(b"clean", path1(SYS_PATH_REMOVE, b"in/f") | path1(SYS_FOLDER_REMOVE, b"in"), 0);
}

/// Words the kernel test records after `files`: `wa`, `wb`, ... More than the argument page holds.
const WORDS: usize = 3000;

fn leg_start(l: &mut Leg) {
    let mut b = [0u8; 200];
    let info = |w: u64, b: &mut [u8]| sys(SYS_START_INFO, w, b.as_mut_ptr() as u64, b.len() as u64, 0);
    // The kernel test records it beside the start, as the spawn call will before it: wait for it.
    for _ in 0..500 {
        if info(START_ENV, &mut b) != 0 {
            break;
        }
        sys(SYS_SLEEP_MS, 10, 0, 0, 0);
    }
    l.is(b"env-length", info(START_ENV, &mut b), 16).yes(b"env", b[..16] == *b"A=1\0LONG=a\nb =\0\0");
    let n = info(START_FOLDER, &mut b);
    l.is(b"folder-length", n, 1).yes(b"folder", b[0] == b'/');
    l.is(b"program", info(START_PROGRAM, &mut b), 15).yes(b"program-is", b[..15] == *b"/apps/FILES.ELF");
    l.is(b"unknown", info(99, &mut b), EINVAL);
    const ALL: usize = 6 + 3 * WORDS;
    let mut a = [0u8; ALL + 1];
    l.is(b"args-length", info(START_ARGS, &mut []), ALL as i64).is(b"args", info(START_ARGS, &mut a), ALL as i64);
    let good = (0..WORDS).all(|i| a[6 + 3 * i..9 + 3 * i] == [b'w', b'a' + (i % 26) as u8, 0]);
    l.yes(b"args-first", a[..6] == *b"files\0").yes(b"args-words", good && a[ALL] == 0);
}

fn leg_console(l: &mut Leg) {
    for h in 0..3 {
        l.is(b"kind", stat(h).1.kind as i64, FILE_KIND_CONSOLE as i64);
    }
    l.is(b"seek", seek(1, 0, FILE_SEEK_START), ESPIPE).is(b"offset", write(1, b"x", 0), ESPIPE);
    l.is(b"sync", sys(SYS_FILE_SYNC, 1, 0, 0, 0), EINVAL).is(b"list", sys(SYS_FILE_LIST, 1, 0, 0, 0), ENOTDIR);
    // A character cut between two writes, and a byte that is none.
    l.is(b"cut", write(1, b"[files] cut \xC3", FILE_AT_POS), 13).is(b"rest", write(1, b"\xA9 \xFF\n", FILE_AT_POS), 4);
}

fn lock(h: i64, op: u64) -> i64 {
    sys(SYS_FILE_LOCK, h as u64, op, 0, 0)
}

/// Start this program again as `files <mode> <file of the current folder>`.
fn again(mode: &[u8], file: &[u8]) -> i64 {
    const ME: &[u8] = b"/apps/FILES.ELF";
    let mut p = [0u8; 200];
    let n = sys(SYS_FOLDER_GET, p.as_mut_ptr() as u64, 190, 0, 0).clamp(0, 190) as usize;
    p[n] = b'/';
    p[n + 1..n + 1 + file.len()].copy_from_slice(file);
    let w = |s: &[u8]| SpawnArg { ptr: s.as_ptr() as u64, len: s.len() as u64 };
    let v = [w(ME), w(mode), w(&p[..n + 1 + file.len()])];
    sys(SYS_SPAWN_PATH, ME.as_ptr() as u64, ME.len() as u64, v.as_ptr() as u64, 3)
}

/// `n` bytes in the file, within `ms`?
fn grows_to(h: i64, n: u64, ms: u64) -> bool {
    for _ in 0..ms / 20 {
        if stat(h).1.size >= n {
            break;
        }
        sys(SYS_SLEEP_MS, 20, 0, 0, 0);
    }
    stat(h).1.size >= n
}

fn leg_lock(l: &mut Leg) {
    use una_abi::{FILE_LOCK_EXCLUSIVE as X, FILE_LOCK_SHARED as S, FILE_LOCK_TRY_EXCLUSIVE as TX, FILE_LOCK_TRY_SHARED as TS, FILE_LOCK_UNLOCK as U};
    l.yes(b"make", make(b"lk", b""));
    let (a, b) = (open(b"lk", RW), open(b"lk", FILE_O_READ));
    let d = dup(a, FILE_DUP_ANY);
    l.is(b"alone", lock(a, X), 0).is(b"other", lock(b, TS), EAGAIN).is(b"other-x", lock(b, TX), EAGAIN).is(b"dup", lock(d, X), 0);
    l.is(b"write-goes", write(open(b"lk", RW), b"", 0), 0).is(b"eased", lock(a, S), 0).is(b"both", lock(b, TS), 0);
    l.is(b"upgrade", lock(a, TX), EAGAIN).is(b"kept", lock(b, TX), EAGAIN).is(b"unlock", lock(b, U), 0).is(b"again", lock(b, U), 0);
    l.is(b"upgrade-2", lock(a, TX), 0).is(b"close", close(a), 0).is(b"dup-keeps", lock(b, TS), EAGAIN);
    l.is(b"move", rename(b"lk", b"lk2"), 0).yes(b"new-of-name", make(b"lk", b""));
    let (n, o) = (open(b"lk", FILE_O_READ), open(b"lk2", FILE_O_READ));
    l.is(b"new-free", lock(n, TX), 0).is(b"moved-held", lock(o, TX), EAGAIN).is(b"close-last", close(d), 0).is(b"free", lock(o, X), 0);
    l.is(b"op-0", lock(o, 0), EINVAL).is(b"op-6", lock(o, 6), EINVAL).is(b"console", lock(1, TS), EINVAL).is(b"none", lock(900, TS), EBADF);
    let f = open(b".", FILE_O_READ);
    l.is(b"folder", lock(f, X), 0);
    for h in [b, n, o, f] {
        close(h);
    }
    // Two others wait while this one holds it shared: first one that wants it alone, then a shared one, which may not pass it.
    let a = open(b"lk", RW);
    l.is(b"hold", lock(a, S), 0).yes(b"child-x", again(b"wait", b"lk") > 0);
    sys(SYS_SLEEP_MS, 700, 0, 0, 0);
    l.yes(b"child-s", again(b"waits", b"lk") > 0);
    sys(SYS_SLEEP_MS, 700, 0, 0, 0);
    l.is(b"both-wait", stat(a).1.size as i64, 0).is(b"let-go", lock(a, U), 0);
    l.yes(b"both-went", grows_to(a, 2, 20_000)).yes(b"in-order", holds(b"lk", b"xs"));
    close(a);
}

fn leg_times(l: &mut Leg) {
    const T: u64 = 1_600_000_000; // even, for a FAT
    const DAY: u64 = 86_400;
    let set = |h: i64, t: &FileTimes, len: usize| sys(SYS_FILE_SET_TIMES, h as u64, t as *const FileTimes as u64, len as u64, 0);
    let both = STAT_HAS_MTIME | STAT_HAS_ACCESSED;
    let t = FileTimes { flags: both, modified: T, accessed: T, ..FileTimes::default() };
    l.yes(b"make", make(b"tm", b"abc"));
    let r = open(b"tm", FILE_O_READ);
    l.is(b"set", set(r, &t, FILE_TIMES_LEN), both as i64);
    let s = stat(r).1;
    l.is(b"modified", s.modified as i64, T as i64).yes(b"accessed", s.flags & both == both && s.accessed / DAY == T / DAY);
    l.is(b"one", set(r, &FileTimes { flags: STAT_HAS_MTIME, modified: T + 3 * DAY + 1, modified_ns: 999_999_999, ..t }, FILE_TIMES_LEN), STAT_HAS_MTIME as i64);
    l.is(b"down", ((T + 3 * DAY + 1 - stat(r).1.modified) < 2) as i64, 1).is(b"other-kept", (stat(r).1.accessed / DAY) as i64, (T / DAY) as i64);
    let was = stat(r).1;
    l.is(b"nothing", set(r, &FileTimes { flags: 0, ..t }, FILE_TIMES_LEN), 0).is(b"flag", set(r, &FileTimes { flags: STAT_HAS_CREATED, ..t }, FILE_TIMES_LEN), EINVAL);
    l.is(b"ns", set(r, &FileTimes { accessed_ns: 1_000_000_000, ..t }, FILE_TIMES_LEN), EINVAL).is(b"length", set(r, &t, 31), EINVAL);
    l.is(b"console", set(1, &t, FILE_TIMES_LEN), EINVAL).is(b"pointer", sys(SYS_FILE_SET_TIMES, r as u64, 8, 32, 0), EFAULT);
    l.yes(b"unchanged", stat(r).1 == was);
    // Neither a sync nor the close of a writer changes it back.
    let w = open(b"tm", RW);
    l.is(b"writer", set(w, &t, FILE_TIMES_LEN), both as i64);
    l.yes(b"sync", sys(SYS_FILE_SYNC, w as u64, 0, 0, 0) >= 0).is(b"close", close(w), 0).is(b"holds", path_stat(b"tm").1.modified as i64, T as i64);
    l.is(b"folder", path1(SYS_FOLDER_MAKE, b"tmd"), 0);
    let f = open(b"tmd", FILE_O_READ);
    l.is(b"folder-set", set(f, &t, FILE_TIMES_LEN), both as i64).is(b"folder-is", path_stat(b"tmd").1.modified as i64, T as i64);
    // No program's: the machine's own settings, which the kernel alone writes.
    let p = open(b"/settings", FILE_O_READ);
    l.yes(b"settings", p >= 0).is(b"not-mine", set(p, &t, FILE_TIMES_LEN), EACCES);
    for h in [r, f, p] {
        close(h);
    }
}

fn leg_flags(l: &mut Leg) {
    let flags = |h: i64, mask: u64, value: u64| sys(SYS_FILE_FLAGS, h as u64, mask, value, 0);
    let on = FILE_FLAG_NOWAIT;
    let c = dup(0, FILE_DUP_ANY);
    l.is(b"none", flags(c, 0, 0), 0).is(b"set", flags(c, on, on), 0).is(b"ask", flags(c, 0, on), 1).is(b"unknown", flags(c, 2, 2), EINVAL);
    l.is(b"empty", read(c, &mut [0; 8], FILE_AT_POS), EAGAIN).is(b"nothing", read(c, &mut [], FILE_AT_POS), 0);
    let d = dup(c, FILE_DUP_ANY);
    l.is(b"dup", flags(d, 0, 0), 0).is(b"onto", dup(d, c as u64), c).is(b"onto-waits", flags(c, 0, 0), 0);
    l.is(b"set-2", flags(c, on, on), 0).is(b"clear", flags(c, on, 0), 1).is(b"cleared", flags(c, 0, 0), 0);
    l.is(b"not-open", flags(900, 0, 0), EBADF).yes(b"file", make(b"fl", b"abc"));
    let f = open(b"fl", FILE_O_READ);
    l.is(b"file-set", flags(f, on, on), 0).yes(b"file-reads", holds_h(f, b"abc"));
    for h in [c, d, f] {
        close(h);
    }
}

fn at(n: u64, folder: i64, name: &[u8], a3: u64) -> i64 {
    sys(n, folder as u64, name.as_ptr() as u64, name.len() as u64, a3)
}
fn stat_at(folder: i64, name: &[u8]) -> (i64, FileStat) {
    let mut s = FileStat::default();
    let r = at(SYS_STAT_AT, folder, name, &mut s as *mut FileStat as u64);
    // SAFETY: as `stat`.
    (r, unsafe { core::ptr::read_volatile(&s) })
}
fn rename_at(from: i64, a: &[u8], to: i64, b: &[u8], flags: u32) -> i64 {
    let r = RenameAt {
        from_folder: from as u64,
        from_ptr: a.as_ptr() as u64,
        from_len: a.len() as u64,
        to_folder: to as u64,
        to_ptr: b.as_ptr() as u64,
        to_len: b.len() as u64,
        flags,
        reserved: 0,
    };
    sys(SYS_RENAME_AT, &r as *const RenameAt as u64, RENAME_AT_LEN as u64, 0, 0)
}
fn rename_new(a: &[u8], b: &[u8]) -> i64 {
    sys(SYS_FILE_RENAME_NEW, a.as_ptr() as u64, a.len() as u64, b.as_ptr() as u64, b.len() as u64)
}
/// How many names the folder handle still gives.
fn names(h: i64) -> i64 {
    let (mut b, mut count) = ([0u8; LIST_MIN], 0);
    loop {
        let n = sys(SYS_FILE_LIST, h as u64, b.as_mut_ptr() as u64, b.len() as u64, 0);
        if n <= 0 {
            return if n == 0 { count } else { n };
        }
        let mut i = 0;
        while i + LIST_ENTRY_LEN <= n as usize {
            count += 1;
            i += u16::from_le_bytes([b[i + 8], b[i + 9]]).max(1) as usize;
        }
    }
}
/// The open folder `d`, renamed to `e` since, with a file `f` ("mine") in it; and a new folder `d` with its own `f` ("other").
fn moved(l: &mut Leg) -> i64 {
    l.is(b"folder", path1(SYS_FOLDER_MAKE, b"d"), 0).yes(b"file", make(b"d/f", b"mine"));
    let d = open(b"d", FILE_O_READ);
    l.is(b"move", rename(b"d", b"e"), 0).is(b"other", path1(SYS_FOLDER_MAKE, b"d"), 0).yes(b"other-file", make(b"d/f", b"other"));
    d
}
fn unmoved(l: &mut Leg, d: i64) {
    close(d);
    path1(SYS_PATH_REMOVE, b"d/f");
    path1(SYS_PATH_REMOVE, b"e/f");
    l.is(b"clean", path1(SYS_FOLDER_REMOVE, b"d") | path1(SYS_FOLDER_REMOVE, b"e"), 0);
}

fn leg_at_open(l: &mut Leg) {
    let d = moved(l);
    let f = at(SYS_FILE_OPEN_AT, d, b"f", RW);
    l.yes(b"follows", holds_h(f, b"mine")).is(b"not-a-folder", at(SYS_FILE_OPEN_AT, f, b"f", FILE_O_READ), ENOTDIR);
    l.is(b"no-handle", at(SYS_FILE_OPEN_AT, 900, b"f", FILE_O_READ), EBADF).is(b"absent", at(SYS_FILE_OPEN_AT, d, b"none", FILE_O_READ), ENOENT);
    for bad in [&b"/f"[..], b"..", b"../d/f", b"./f", b"f/", b"a//b", b"a\0b", b"\xff"] {
        l.is(b"bad-name", at(SYS_FILE_OPEN_AT, d, bad, FILE_O_READ), EINVAL);
    }
    let n = at(SYS_FILE_OPEN_AT, d, b"new", FILE_O_WRITE | FILE_O_CREATE_NEW);
    l.is(b"new", write(n, b"n", FILE_AT_POS), 1).yes(b"new-there", holds(b"e/new", b"n")).is(b"new-not-there", path_stat(b"d/new").0, ENOENT);
    l.is(b"new-taken", at(SYS_FILE_OPEN_AT, d, b"new", FILE_O_WRITE | FILE_O_CREATE_NEW), EEXIST);
    close(n);
    close(f);
    // An empty name: the folder itself, with a place in the listing of its own; it follows too.
    let s = at(SYS_FILE_OPEN_AT, d, b"", FILE_O_READ);
    l.is(b"same", (stat(s).1.id == stat(d).1.id) as i64, 1).is(b"names", names(d), 2).is(b"names-2", names(s), 2);
    l.is(b"to-write", at(SYS_FILE_OPEN_AT, d, b"", RW), EISDIR).is(b"move-2", rename(b"e", b"g"), 0);
    let f = at(SYS_FILE_OPEN_AT, s, b"f", FILE_O_READ);
    l.yes(b"follows-2", holds_h(f, b"mine")).is(b"move-back", rename(b"g", b"e"), 0);
    close(f);
    // The rules of paths hold from a folder too.
    let root = open(b"/", FILE_O_READ);
    l.is(b"kept-out", at(SYS_FILE_OPEN_AT, root, b"var/FILESAT.TST", FILE_O_WRITE | FILE_O_CREATE_NEW), EACCES);
    close(root);
    l.is(b"empty-it", path1(SYS_PATH_REMOVE, b"e/new") | path1(SYS_PATH_REMOVE, b"e/f") | path1(SYS_FOLDER_REMOVE, b"e"), 0);
    l.is(b"removed", at(SYS_FILE_OPEN_AT, d, b"f", FILE_O_WRITE | FILE_O_CREATE), ENOENT).is(b"removed-itself", at(SYS_FILE_OPEN_AT, d, b"", FILE_O_READ), ENOENT);
    close(s);
    path1(SYS_FOLDER_MAKE, b"e");
    unmoved(l, d);
}

fn leg_at_stat(l: &mut Leg) {
    let d = moved(l);
    l.is(b"file", stat_at(d, b"f").0, 0).is(b"size", stat_at(d, b"f").1.size as i64, 4).is(b"absent", stat_at(d, b"none").0, ENOENT);
    let (r, s) = stat_at(d, b"");
    l.is(b"itself", r, 0).yes(b"same", s == stat(d).1).is(b"through-a-file", stat_at(d, b"f/x").0, ENOTDIR);
    unmoved(l, d);
}

fn leg_at_remove(l: &mut Leg) {
    let d = moved(l);
    l.is(b"make", path1(SYS_FOLDER_MAKE, b"e/s"), 0);
    let rm = |name: &[u8], what: u64| at(SYS_REMOVE_AT, d, name, what);
    l.is(b"empty-name", rm(b"", REMOVE_FOLDER), EINVAL).is(b"what", rm(b"f", 2), EINVAL).is(b"absent", rm(b"none", REMOVE_FILE), ENOENT);
    l.is(b"folder-as-file", rm(b"s", REMOVE_FILE), EISDIR).is(b"file-as-folder", rm(b"f", REMOVE_FOLDER), ENOTDIR);
    l.is(b"file", rm(b"f", REMOVE_FILE), 0).is(b"gone", path_stat(b"e/f").0, ENOENT).yes(b"other-kept", holds(b"d/f", b"other"));
    l.yes(b"inside", make(b"e/s/x", b"")).is(b"full", rm(b"s", REMOVE_FOLDER), ENOTEMPTY).is(b"deep", rm(b"s/x", REMOVE_FILE), 0);
    l.is(b"folder", rm(b"s", REMOVE_FOLDER), 0).is(b"empty-now", names(d), 0);
    unmoved(l, d);
}

fn leg_at_make(l: &mut Leg) {
    let d = moved(l);
    let mk = |name: &[u8]| at(SYS_FOLDER_MAKE_AT, d, name, 0);
    l.is(b"empty-name", mk(b""), EINVAL).is(b"make", mk(b"s"), 0).is(b"again", mk(b"s"), EEXIST).is(b"no-parent", mk(b"none/s"), ENOENT);
    l.is(b"there", path_stat(b"e/s").0, 0).is(b"not-there", path_stat(b"d/s").0, ENOENT);
    l.is(b"remove", path1(SYS_FOLDER_REMOVE, b"e/s"), 0);
    unmoved(l, d);
}

fn leg_at_rename(l: &mut Leg) {
    let d = moved(l);
    let o = open(b"d", FILE_O_READ);
    l.is(b"empty-name", rename_at(d, b"", o, b"x", 0), EINVAL).is(b"empty-to", rename_at(d, b"f", o, b"", 0), EINVAL).is(b"flag", rename_at(d, b"f", o, b"x", 2), EINVAL);
    l.is(b"new-taken", rename_at(d, b"f", o, b"f", RENAME_NEW), EEXIST).yes(b"both-kept", holds(b"e/f", b"mine") && holds(b"d/f", b"other"));
    l.is(b"new-itself", rename_at(d, b"f", d, b"f", RENAME_NEW), EEXIST).is(b"itself", rename_at(d, b"f", d, b"f", 0), 0).yes(b"kept", holds(b"e/f", b"mine"));
    l.is(b"replace", rename_at(d, b"f", o, b"f", 0), 0).yes(b"replaced", holds(b"d/f", b"mine")).is(b"left", path_stat(b"e/f").0, ENOENT);
    l.is(b"new", rename_at(o, b"f", d, b"n", RENAME_NEW), 0).yes(b"named", holds(b"e/n", b"mine")).is(b"absent", rename_at(o, b"f", d, b"n", 0), ENOENT);
    l.is(b"folder", at(SYS_FOLDER_MAKE_AT, d, b"s", 0), 0);
    let s = at(SYS_FILE_OPEN_AT, d, b"s", FILE_O_READ);
    l.is(b"into-itself", rename_at(d, b"s", s, b"t", 0), EINVAL);
    close(s);
    // The root is another volume than a FAT disk, and nobody's to write in.
    let root = open(b"/", FILE_O_READ);
    l.is(b"to-the-root", rename_at(d, b"n", root, b"FILESAT.TST", 0), if arg(1) == b"fatmore" { EXDEV } else { EACCES }).yes(b"still", holds(b"e/n", b"mine"));
    close(root);
    close(o);
    l.is(b"remove", path1(SYS_PATH_REMOVE, b"e/n") | path1(SYS_FOLDER_REMOVE, b"e/s"), 0);
    unmoved(l, d);
}

fn leg_rename_new(l: &mut Leg) {
    l.yes(b"make", make(b"a1", b"one") && make(b"a2", b"two"));
    l.is(b"taken", rename_new(b"a1", b"a2"), EEXIST).is(b"itself", rename_new(b"a1", b"a1"), EEXIST).yes(b"kept", holds(b"a1", b"one") && holds(b"a2", b"two"));
    l.is(b"absent", rename_new(b"none", b"a3"), ENOENT).is(b"absent-itself", rename_new(b"none", b"none"), ENOENT);
    l.is(b"new", rename_new(b"a1", b"a3"), 0).yes(b"there", holds(b"a3", b"one")).is(b"gone", path_stat(b"a1").0, ENOENT);
    l.is(b"clean", path1(SYS_PATH_REMOVE, b"a2") | path1(SYS_PATH_REMOVE, b"a3"), 0);
}

fn leg_volume(l: &mut Leg) {
    let room = |h: i64, size: usize| {
        let mut v = VolumeStat::default();
        let r = sys(SYS_VOLUME_STAT, h as u64, &mut v as *mut VolumeStat as u64, size as u64, 0);
        // SAFETY: as `stat`.
        (r, unsafe { core::ptr::read_volatile(&v) })
    };
    let d = open(b".", FILE_O_READ);
    let (r, a) = room(d, VOLUME_STAT_LEN);
    l.is(b"folder", r, 0).is(b"size", room(d, 56).0, EINVAL).is(b"console", room(0, VOLUME_STAT_LEN).0, ENOTSUP).is(b"none", room(900, VOLUME_STAT_LEN).0, EBADF);
    l.yes(b"sane", a.block >= 512 && a.free > 0 && a.free < a.total && a.available <= a.free && a.free % a.block as u64 == 0 && a.name_max == 255);
    l.is(b"flags", a.flags as i64, 0).is(b"volume", (a.volume == stat(d).1.volume) as i64, 1);
    // A file of 40 KiB takes at least its own size from what is free, and asked of the file the answer is the same volume's.
    l.yes(b"make", make(b"v", b"v"));
    let h = open(b"v", RW);
    for i in 0..10 {
        l.is(b"grow", write(h, &[i as u8 + 1; 4096], i * 4096), 4096);
    }
    let (r, b) = room(h, VOLUME_STAT_LEN);
    l.is(b"file", r, 0).yes(b"less", b.volume == a.volume && b.total == a.total && b.free + 40960 <= a.free);
    close(h);
    close(d);
    l.is(b"clean", path1(SYS_PATH_REMOVE, b"v"), 0);
}

const MORE: [(&[u8], fn(&mut Leg)); 10] = [
    (b"volume", leg_volume),
    (b"lock", leg_lock),
    (b"times", leg_times),
    (b"flags", leg_flags),
    (b"at-open", leg_at_open),
    (b"at-stat", leg_at_stat),
    (b"at-remove", leg_at_remove),
    (b"at-make", leg_at_make),
    (b"at-rename", leg_at_rename),
    (b"rename-new", leg_rename_new),
];

/// Lock `p` as `op` says and write `b` to its end; the handle, or an errno.
fn locked(p: &[u8], op: u64, b: &[u8]) -> i64 {
    let h = open(p, FILE_O_WRITE | FILE_O_APPEND);
    if h < 0 || lock(h, op) != 0 || write(h, b, FILE_AT_POS) != 1 {
        return EIO;
    }
    h
}

const LEGS: [(&[u8], fn(&mut Leg)); 15] = [
    (b"start", leg_start),
    (b"folder", leg_folder),
    (b"open", leg_open),
    (b"rw", leg_rw),
    (b"append", leg_append),
    (b"two", leg_two),
    (b"stat", leg_stat),
    (b"length", leg_length),
    (b"dup", leg_dup),
    (b"folders", leg_folders),
    (b"list", leg_list),
    (b"many", leg_many),
    (b"replace", leg_replace),
    (b"remove", leg_remove),
    (b"console", leg_console),
];

/// Those that ask for nothing a FAT does not have (it keeps no lower case in short names, and no file without a name grows on it).
const FAT_LEGS: [&[u8]; 9] = [b"open", b"rw", b"append", b"stat", b"length", b"dup", b"folders", b"many", b"replace"];

/// The status of a program that could not do its part.
const COULD_NOT: u64 = 0;

#[no_mangle]
#[link_section = ".text.entry"]
pub extern "C" fn _start() -> ! {
    match arg(1) {
        b"legs" | b"fat" => {
            let fat = arg(1) == b"fat";
            if fat && path1(SYS_FOLDER_SET, arg(2)) != 0 {
                exit(COULD_NOT);
            }
            let mut bits = 0u64;
            for (i, (name, f)) in LEGS.iter().enumerate() {
                if fat && !FAT_LEGS.contains(name) {
                    continue;
                }
                if i == 1 && path1(SYS_FOLDER_SET, arg(2)) != 0 {
                    break; // the rest has no place to work in
                }
                let mut l = Leg { name, ok: true };
                f(&mut l);
                bits |= (1 << 15 | l.ok as u64) << i;
            }
            exit(bits)
        }
        b"more" | b"fatmore" => {
            if path1(SYS_FOLDER_SET, arg(2)) != 0 {
                exit(COULD_NOT);
            }
            let mut bits = 0u64;
            for (i, (name, f)) in MORE.iter().enumerate() {
                let mut l = Leg { name, ok: true };
                f(&mut l);
                bits |= (1 << 15 | l.ok as u64) << i;
            }
            exit(bits)
        }
        b"keep" => {
            if locked(arg(2), FILE_LOCK_EXCLUSIVE, b"k") >= 0 {
                read(0, &mut [0; 8], FILE_AT_POS);
            }
            exit(COULD_NOT)
        }
        b"wait" => exit((locked(arg(2), FILE_LOCK_EXCLUSIVE, b"x") >= 0) as u64),
        b"waits" => exit((locked(arg(2), FILE_LOCK_SHARED, b"s") >= 0) as u64),
        b"append" => exit((records(arg(2), b'C') == REC as i64) as u64),
        b"first" => {
            let h = open(arg(2), FILE_O_WRITE | FILE_O_CREATE_NEW);
            let n = if h < 0 { h } else { write(h, b"first", FILE_AT_POS) };
            exit(if n == 5 { 0 } else { n.min(-1).unsigned_abs() })
        }
        b"temp" => {
            let mut b = [0u8; 200];
            let n = sys(SYS_START_INFO, START_TEMP, b.as_mut_ptr() as u64, 180, 0);
            if !(1..=180).contains(&n) {
                exit(if n < 0 { n.unsigned_abs() } else { COULD_NOT });
            }
            let n = n as usize;
            b[n..n + 10].copy_from_slice(b"/FILES.TST");
            let h = open(&b[..n + 10], FILE_O_WRITE | FILE_O_CREATE_NEW);
            let w = if h < 0 { h } else { write(h, &b[..n], FILE_AT_POS) };
            exit(if w == n as i64 { 0 } else { w.min(-1).unsigned_abs() })
        }
        b"hold" => {
            path1(SYS_FOLDER_SET, arg(2));
            if !make(b"held", b"held") {
                exit(COULD_NOT);
            }
            let h = open(b"held", FILE_O_READ);
            if h != 3 || path1(SYS_PATH_REMOVE, b"held") != 0 {
                exit(COULD_NOT);
            }
            read(0, &mut [0; 8], FILE_AT_POS);
            exit(COULD_NOT)
        }
        _ => {
            Line::new().put(b"FILES.ELF: run it with `tests nativefile`").say();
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
static APP_NOTE: AppNote = AppNote::new(0);
