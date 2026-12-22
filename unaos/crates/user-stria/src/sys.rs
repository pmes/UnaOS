// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the syscall stubs and the file read — user-aether's sys.rs (AETHERMETAL SR66) shape, with the
// file sized by SYS_STAT first so a whole-file read is ONE allocation (a growing Vec would hold two size classes of a
// large file at once). x86_64: the kernel's `sysretq` tail scrubs rdi/rsi/rdx/r8/r9/r10 on every return, so all
// are declared clobbered.
//
// FILES. `SYS_PATH_READ` (59, absolute paths through the kernel VFS; `stria` implies `selfdiag`, which serves it on
// both arches), and, when that verb is absent (ENOSYS), the classic `SYS_OPEN` + `SYS_READ`.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use una_abi::{ENOSYS, PATH_IO_HDR_LEN, PATH_IO_MAX, PATH_IO_PATH_MAX, SYS_CLOSE, SYS_OPEN, SYS_PATH_READ, SYS_READ, SYS_STAT, USER_STAT_LEN};

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let mut r: u64;
    unsafe { core::arch::asm!("svc #0", inout("x0") a0 => r, in("x1") a1, in("x2") a2, in("x3") a3, in("x8") n, options(nostack)) };
    r
}

#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn sys4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let mut r: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") n => r,
            inlateout("rdi") a0 => _,
            inlateout("rsi") a1 => _,
            inlateout("rdx") a2 => _,
            inlateout("r10") a3 => _,
            lateout("rcx") _, lateout("r11") _, lateout("r8") _, lateout("r9") _,
            options(nostack),
        )
    };
    r
}

/// Raw syscall: the kernel's answer as a signed value (negative = errno).
#[inline(never)]
pub fn sys(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    unsafe { sys4(n, a0, a1, a2, a3) as i64 }
}

pub fn sleep_ms(ms: u64) {
    sys(una_abi::SYS_SLEEP_MS, ms, 0, 0, 0);
}

/// Bytes to the console (fd 1 → the serial wire).
pub fn write(b: &[u8]) {
    sys(una_abi::SYS_WRITE, 1, b.as_ptr() as u64, b.len() as u64, 0);
}

/// Milliseconds since boot (SYS_GETINFO's ticks through the per-arch rate) — the wall clock.
pub fn now_ms() -> u64 {
    let mut info = [0u64; 2];
    if sys(una_abi::SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) < 0 {
        return 0;
    }
    una_abi::getinfo_ticks_to_ms(info[1])
}

/// The program's end, from either thread. The kernel ends one task a call and frees the program with its last one, so the
/// status is left where the other thread reads it: a worker leaves at its next packet, the program's own thread with `code`.
pub fn exit(code: u64) -> ! {
    ENDED.store(code as i64, Ordering::Release);
    if on_worker() {
        thread_exit();
    }
    sys(una_abi::SYS_EXIT, code, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// `exit`'s status (-1: the program runs).
static ENDED: AtomicI64 = AtomicI64::new(-1);

pub fn ended() -> bool {
    ENDED.load(Ordering::Acquire) >= 0
}
/// The program's own thread leaves when a worker ended the program (its panic).
pub fn leave_if_ended() {
    let code = ENDED.load(Ordering::Acquire);
    if code >= 0 {
        exit(code as u64);
    }
}

/// A worker thread's stack: the program's own size (`-z stack-size`, unaos/arroyo), out of the heap.
pub const THREAD_STACK: usize = 256 << 10;
/// The live worker's stack: one at a time.
static STACK: AtomicUsize = AtomicUsize::new(0);

fn on_worker() -> bool {
    let (here, low) = (0u8, STACK.load(Ordering::Acquire));
    low != 0 && (&here as *const u8 as usize).wrapping_sub(low) < THREAD_STACK
}

pub fn thread_exit() -> ! {
    sys(una_abi::SYS_THREAD_EXIT, 0, 0, 0, 0);
    loop {
        core::hint::spin_loop();
    }
}

/// One worker thread on another core (the kernel falls back to this one when no other runs). Dropped = joined: its body has
/// to be told to end first.
pub struct Thread {
    h: i64,
    _stack: Vec<u8>,
}

// The kernel enters a thread with the stack pointer on a 16-byte line; the x86 C ABI has a function begin 8 below one, and
// the decoders' vector code relies on it: the entry makes the call itself. Entry: rdi = arg, rsi unused.
#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    ".pushsection .text.stria_thread_entry,\"ax\",@progbits",
    ".globl stria_thread_entry",
    "stria_thread_entry:",
    "and rsp, -16",
    "xor ebp, ebp",
    "call [rip + {body}]",
    "ud2",
    ".popsection",
    body = sym BODY,
);
#[cfg(target_arch = "x86_64")]
extern "C" {
    fn stria_thread_entry();
}
#[cfg(target_arch = "x86_64")]
static BODY: AtomicUsize = AtomicUsize::new(0);

impl Thread {
    /// `None`: no room for the stack, or the kernel has no thread to give (said on the wire).
    pub fn spawn(body: extern "C" fn(usize) -> !, arg: usize) -> Option<Thread> {
        let mut stack: Vec<u8> = Vec::new();
        stack.try_reserve_exact(THREAD_STACK).ok()?;
        let low = stack.as_ptr() as usize;
        #[cfg(target_arch = "x86_64")]
        let entry = {
            BODY.store(body as usize, Ordering::Release);
            stria_thread_entry as *const () as u64
        };
        #[cfg(not(target_arch = "x86_64"))]
        let entry = body as *const () as u64;
        STACK.store(low, Ordering::Release);
        let h = sys(una_abi::SYS_THREAD_SPAWN, entry, ((low + THREAD_STACK) & !15) as u64, arg as u64, 1);
        if h < 0 {
            STACK.store(0, Ordering::Release);
            crate::Line::new(b":: STRIA: thread refused code=").dec(h).put(b" ::").wire();
            return None;
        }
        Some(Thread { h, _stack: stack })
    }
}

impl Drop for Thread {
    fn drop(&mut self) {
        sys(una_abi::SYS_THREAD_JOIN, self.h as u64, 0, 0, 0);
        STACK.store(0, Ordering::Release);
    }
}

/// What `SYS_STAT` says a file is: its size, and its id and mtime (0 where the volume states none).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub size: u64,
    pub id: u64,
    pub mtime: u64,
}

/// `SYS_STAT(path)`: the file's size, or -errno (a directory is -EISDIR).
pub fn stat_size(path: &[u8]) -> Result<u64, i64> {
    stat(path).map(|s| s.size)
}

/// `SYS_STAT(path)`, or -errno (a directory is -EISDIR).
pub fn stat(path: &[u8]) -> Result<Stat, i64> {
    let mut st = [0u8; USER_STAT_LEN];
    let out = st.as_mut_ptr() as u64;
    let r = while_busy(|| sys(SYS_STAT, path.as_ptr() as u64, path.len() as u64, out, 0));
    if r < 0 {
        return Err(r);
    }
    if u32::from_le_bytes([st[0], st[1], st[2], st[3]]) == 1 {
        return Err(una_abi::EISDIR);
    }
    let word = |o: usize| u64::from_le_bytes([st[o], st[o + 1], st[o + 2], st[o + 3], st[o + 4], st[o + 5], st[o + 6], st[o + 7]]);
    let flags = u32::from_le_bytes([st[4], st[5], st[6], st[7]]);
    let id = if flags & una_abi::STAT_HAS_ID != 0 { word(16) } else { 0 };
    let mtime = if flags & una_abi::STAT_HAS_MTIME != 0 { word(24) } else { 0 };
    Ok(Stat { size: word(8), id, mtime })
}

/// `SYS_PATH_READ` once: bytes read (0 = EOF) or -errno.
fn path_read(path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    if path.is_empty() || path.len() > PATH_IO_PATH_MAX {
        return una_abi::EINVAL;
    }
    let mut req = [0u8; PATH_IO_HDR_LEN + PATH_IO_PATH_MAX];
    req[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
    req[8..16].copy_from_slice(&offset.to_le_bytes());
    req[16..16 + path.len()].copy_from_slice(path);
    let n = PATH_IO_HDR_LEN + path.len();
    let cap = out.len().min(PATH_IO_MAX);
    sys(SYS_PATH_READ, req.as_ptr() as u64, n as u64, out.as_mut_ptr() as u64, cap as u64)
}

/// The names in the folder at `path` (`PATH_R_LIST`: served inside the caller's own home), folders left out.
pub fn list_dir(path: &[u8]) -> Result<Vec<alloc::string::String>, i64> {
    if path.is_empty() || path.len() > PATH_IO_PATH_MAX {
        return Err(una_abi::EINVAL);
    }
    let mut req = [0u8; PATH_IO_HDR_LEN + PATH_IO_PATH_MAX];
    req[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
    req[2..4].copy_from_slice(&una_abi::PATH_R_LIST.to_le_bytes());
    req[16..16 + path.len()].copy_from_slice(path);
    let (mut all, mut buf) = (Vec::new(), alloc::vec![0u8; PATH_IO_MAX]);
    while all.len() < LIST_MAX {
        req[8..16].copy_from_slice(&(all.len() as u64).to_le_bytes());
        match sys(SYS_PATH_READ, req.as_ptr() as u64, (PATH_IO_HDR_LEN + path.len()) as u64, buf.as_mut_ptr() as u64, PATH_IO_MAX as u64) {
            0 => break,
            n if n < 0 => return Err(n),
            n => all.extend_from_slice(&buf[..(n as usize).min(PATH_IO_MAX)]),
        }
    }
    let text = alloc::string::String::from_utf8_lossy(&all);
    Ok(text.split('\n').filter(|n| !n.is_empty() && !n.ends_with('/')).map(alloc::string::String::from).collect())
}

/// The most of a listing that is read.
const LIST_MAX: usize = 1 << 20;

/// How long a refusal that may be the disk being busy is asked again (the kernel answers a busy device -EIO on this tree,
/// -EAGAIN once BLKBUSY SR10274 is in): vein_ring3's -EAGAIN policy is 2 s; a read under the xHCI loan was seen refused past
/// 720 ms (STRIACUT: TEST.OGG, `read fault … code=-5`), so this one waits longer. A real fault says itself this much later.
const BUSY_MS: u64 = 4_000;
/// The longest pause between two asks.
const BUSY_PAUSE_MS: u64 = 200;

/// `call` again while it answers -EIO, -EBUSY or -EAGAIN, 20, 40, … ms apart, for [`BUSY_MS`]; the last answer. Review
/// condition 10: -ENOENT, -EINVAL … are answers.
fn while_busy(mut call: impl FnMut() -> i64) -> i64 {
    let t0 = now_ms();
    let mut r = call();
    let mut pause = 20;
    // the asks are counted too: on a kernel whose clock or sleep stands still the time alone would not end this
    let mut left = 100;
    while (r == una_abi::EIO || r == una_abi::EBUSY || r == una_abi::EAGAIN) && left > 0 && now_ms().saturating_sub(t0) < BUSY_MS {
        sleep_ms(pause);
        pause = (pause + 20).min(BUSY_PAUSE_MS);
        left -= 1;
        r = call();
    }
    r
}

/// `SYS_PATH_READ` at `offset` (at most PATH_IO_MAX bytes), a busy disk asked again ([`while_busy`]): bytes read (0 = EOF)
/// or -errno.
pub fn read_chunk(path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    while_busy(|| path_read(path, offset, out))
}

/// What a read inside a file's length answers when the disk gives no bytes there (no errno: `-EIO` is the disk's own refusal).
pub const SHORT: i64 = 2;

/// [`read_chunk`] at an offset inside the file: no bytes is asked again for [`SHORT_MS`], and then is `Err(SHORT)`.
pub fn read_inside(path: &[u8], offset: u64, out: &mut [u8]) -> Result<usize, i64> {
    let t0 = now_ms();
    for _ in 0..10 {
        match read_chunk(path, offset, out) {
            0 if !out.is_empty() => {}
            r if r < 0 => return Err(r),
            r => return Ok(r as usize),
        }
        if now_ms().saturating_sub(t0) >= SHORT_MS {
            break;
        }
        sleep_ms(BUSY_PAUSE_MS);
    }
    Err(SHORT)
}
const SHORT_MS: u64 = 2_000;

/// Read a whole file of at most `max` bytes (an EDL, a font, a manifest; a media file is read through reader.rs). `Err(code)`: the first refusal (-E2BIG when it is over `max`).
pub fn read_file(path: &[u8], max: usize) -> Result<Vec<u8>, i64> {
    // `exact`: the size is the file's, from stat; else (no SYS_STAT) `size` is only a bound and EOF ends the file
    let (size, exact) = match stat_size(path) {
        Ok(s) if s > max as u64 => return Err(una_abi::E2BIG),
        Ok(s) => (s as usize, true),
        Err(e) if e == ENOSYS => (max.min(PATH_IO_MAX * 64), false),
        Err(e) => return Err(e),
    };
    let mut v: Vec<u8> = Vec::new();
    if v.try_reserve_exact(size).is_err() {
        return Err(una_abi::ENOMEM);
    }
    v.resize(size, 0);
    let mut n = 0usize;
    while n < size {
        let step = PATH_IO_MAX.min(size - n);
        let r = if exact { read_inside(path, n as u64, &mut v[n..n + step]) } else { let r = read_chunk(path, n as u64, &mut v[n..n + step]); if r < 0 { Err(r) } else { Ok(r as usize) } };
        match r {
            Err(ENOSYS) if n == 0 => return read_open(path, max, if exact { Some(size) } else { None }),
            // review B2: a refusal mid-file is the refusal, and with stat's size too few bytes is SHORT: never a shorter file
            Err(e) => return Err(e),
            Ok(0) => break, // EOF, where stat named no size
            Ok(r) => n += r, // a short chunk is asked on from where it stopped, not taken as the end
        }
    }
    v.truncate(n);
    Ok(v)
}

/// `SYS_PATH_WRITE` with no data to write: `path` under `flags`, `to` the rename's other end. 0 or -errno.
fn path_act(path: &[u8], flags: u16, to: &[u8]) -> i64 {
    if path.is_empty() || path.len() > PATH_IO_PATH_MAX || to.len() > PATH_IO_PATH_MAX {
        return una_abi::EINVAL;
    }
    let mut req = [0u8; PATH_IO_HDR_LEN + 2 * PATH_IO_PATH_MAX];
    let (a, b) = (PATH_IO_HDR_LEN + path.len(), PATH_IO_HDR_LEN + path.len() + to.len());
    req[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
    req[2..4].copy_from_slice(&flags.to_le_bytes());
    req[PATH_IO_HDR_LEN..a].copy_from_slice(path);
    req[a..b].copy_from_slice(to);
    sys(una_abi::SYS_PATH_WRITE, req.as_ptr() as u64, b as u64, 0, 0)
}

/// Remove the file at `path`.
pub fn unlink(path: &[u8]) -> i64 {
    while_busy(|| path_act(path, una_abi::PATH_W_UNLINK, &[]))
}

/// Rename `from` to `to` (one native UnaFS volume, `to` absent: una-abi's `PATH_W_RENAME`; FAT answers -ENOTSUP).
pub fn rename(from: &[u8], to: &[u8]) -> i64 {
    let mut asked = 0;
    let r = while_busy(|| {
        asked += 1;
        path_act(from, una_abi::PATH_W_RENAME, to)
    });
    // refused as busy and done all the same: asked again, `from` is gone
    if r == una_abi::ENOENT && asked > 1 && stat_size(to).is_ok() { 0 } else { r }
}

/// `path`'s attributes as SYS_ATTR_LIST's rows (`[key_len u16][key][value wire]`), or -errno (-ENOTSUP: a volume without
/// attributes; -ERANGE: more than one answer holds).
pub fn attrs(path: &[u8]) -> Result<Vec<u8>, i64> {
    let mut out = alloc::vec![0u8; una_abi::ATTR_OUT_MAX];
    match while_busy(|| sys(una_abi::SYS_ATTR_LIST, path.as_ptr() as u64, path.len() as u64, out.as_mut_ptr() as u64, out.len() as u64)) {
        n if n < 0 => Err(n),
        n => {
            out.truncate(n as usize);
            Ok(out)
        }
    }
}

/// The first of [`attrs`]' rows: its key, its value wire, the rows after it.
pub fn attr_row(rows: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let k = u16::from_le_bytes([*rows.first()?, *rows.get(1)?]) as usize;
    let (key, wire) = (rows.get(2..2 + k)?, rows.get(2 + k..)?);
    let (_, _, used) = una_abi::attr_wire_parse(wire).ok()?;
    Some((key, &wire[..used], &wire[used..]))
}

/// The number [`attrs`]' rows hold as `key`.
pub fn attr_int(rows: &[u8], key: &str) -> Option<i64> {
    let mut rest = rows;
    while let Some((k, wire, after)) = attr_row(rest) {
        if k == key.as_bytes() {
            let (tag, v, _) = una_abi::attr_wire_parse(wire).ok()?;
            return if tag == una_abi::ATTR_TAG_INT { Some(i64::from_le_bytes(v.try_into().ok()?)) } else { None };
        }
        rest = after;
    }
    None
}

/// Set attribute `key` of `path` to `wire` (one value wire). 0 or -errno.
pub fn set_attr(path: &[u8], key: &[u8], wire: &[u8]) -> i64 {
    let mut req = alloc::vec![0u8; una_abi::ATTR_REQ_HDR_LEN + path.len() + key.len() + wire.len()];
    match una_abi::attr_req_build(path, key, wire, &mut req) {
        Some(n) => while_busy(|| sys(una_abi::SYS_ATTR_SET, req.as_ptr() as u64, n as u64, 0, 0)),
        None => una_abi::EINVAL,
    }
}

/// `path` made (or emptied) and given `data`, whole.
pub fn write_file(path: &[u8], data: &[u8]) -> Result<(), i64> {
    put(path, 0, true, data)
}

/// `data` written at the end `at` of `path`.
pub fn append(path: &[u8], at: u64, data: &[u8]) -> Result<(), i64> {
    put(path, at, false, data)
}

fn put(path: &[u8], at: u64, new: bool, data: &[u8]) -> Result<(), i64> {
    let mut req = Vec::new();
    if req.try_reserve_exact(PATH_IO_HDR_LEN + PATH_IO_PATH_MAX + PATH_IO_MAX).is_err() {
        return Err(una_abi::ENOMEM);
    }
    req.resize(PATH_IO_HDR_LEN + PATH_IO_PATH_MAX + PATH_IO_MAX, 0u8);
    write_at(path, at, new, data, &mut req)
}

/// `data` at `at` of `path` (`new`: made or emptied first, `at` 0), a request at a time through `req`; each is asked again
/// while the disk is busy ([`while_busy`]): the same bytes at the same place, so a second ask changes nothing.
pub fn write_at(path: &[u8], at: u64, new: bool, data: &[u8], req: &mut [u8]) -> Result<(), i64> {
    let mut done = 0usize;
    while done < data.len() || (new && done == 0 && data.is_empty()) {
        let piece = &data[done..data.len().min(done + PATH_IO_MAX)];
        match while_busy(|| vein_ring3::files::append(vein_ring3::files::Files::Path, path, at + done as u64, new && done == 0, piece, req)) {
            n if n < 0 => return Err(n),
            n if n as usize != piece.len() => return Err(una_abi::EIO),
            _ => done += piece.len(),
        }
        if data.is_empty() {
            break;
        }
    }
    Ok(())
}

/// The classic handle verbs: SYS_OPEN (read-only) + SYS_READ until short.
fn read_open(path: &[u8], max: usize, exact: Option<usize>) -> Result<Vec<u8>, i64> {
    let h = sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, 0, 0);
    if h < 0 {
        return Err(h);
    }
    let mut v: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    // review condition A: a refused read or reserve is the refusal, and with stat's size fewer bytes is Err(EIO) —
    // never a shorter file
    let mut res: Result<(), i64> = Ok(());
    while v.len() < max {
        let k = sys(SYS_READ, h as u64, buf.as_mut_ptr() as u64, buf.len() as u64, 0);
        if k < 0 {
            res = Err(k);
            break;
        }
        if k == 0 {
            break;
        }
        let k = (k as usize).min(max - v.len());
        if v.try_reserve(k).is_err() {
            res = Err(una_abi::ENOMEM);
            break;
        }
        v.extend_from_slice(&buf[..k]);
    }
    sys(SYS_CLOSE, h as u64, 0, 0, 0);
    res?;
    if exact.is_some_and(|n| v.len() < n) {
        return Err(SHORT);
    }
    Ok(v)
}
