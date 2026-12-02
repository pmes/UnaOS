// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LUMENUX M4 (rmbp-ledger B348): whole files for a ring-3 caller — read a file, create it, append to it —
//! over whichever surface the running kernel offers, probed once:
//!
//! * **PATH** — SELFDIAG's `SYS_PATH_READ`/`SYS_PATH_WRITE` (B324) with RING3ABI2's `SYS_WHOAMI` (B333) for
//!   the home: absolute paths through the kernel VFS (UnaFS or FAT), parents created by `PATH_W_MKDIRS`.
//!   Those numbers are NOT in this branch's una-abi (they are on `exec-rmbp-merge12`); [`next`] carries
//!   them verbatim until the fold, where they become `una_abi::` names (LUMENUX.md §Notes for the fold).
//! * **OPEN** — the classic handle verbs (`SYS_OPEN` O_CREAT, `SYS_SEEK`, `SYS_WRITE`, `SYS_READ`) on a path
//!   RELATIVE to the session home (the EL0 resolver starts a relative path at `/home/<user>`), inside the
//!   40-byte `SYS_OPEN` cap. Needs the x86 storage service (`irqstorage`) and an existing directory: this
//!   surface has no mkdir.
//!
//! Neither present ⇒ [`Files::None`] and the caller says "history off" with the reason.
//!
//! BUSYAPPS (LEDGER SR10236): this module is also THE ring-3 file reader every UnaOS app links ([`read_whole`],
//! [`read_whole_into`], [`list_whole`], [`stat`], [`read_at`], and [`read`] / [`size`] / [`exists`] fixed in place) — whole
//! or an error, a zero read the only end of file, storage busy asked again on ONE wall-clock budget
//! ([`BUSY_BUDGET_MS`]); see the block above [`BUSY_BUDGET_MS`] for the rules. No app keeps a read loop of its own.

use crate::sys::sys;
use alloc::vec::Vec;
use una_abi::{ENOENT, ENOSYS, O_CREAT, SYS_CLOSE, SYS_OPEN, SYS_READ, SYS_SEEK, SYS_WRITE};

/// The merge12 numbers (SELFDIAG B324, RING3ABI2 B333), verbatim from that branch's una-abi tail.
pub mod next {
    pub const SYS_PATH_READ: u64 = 59;
    pub const SYS_PATH_WRITE: u64 = 60;
    pub const SYS_WHOAMI: u64 = 61;
    pub const PATH_W_TRUNC: u16 = 1 << 0;
    pub const PATH_W_MKDIRS: u16 = 1 << 1;
    pub const PATH_IO_HDR_LEN: usize = 16;
    pub const PATH_IO_PATH_MAX: usize = 255;
    pub const PATH_IO_MAX: usize = 32 * 1024;
    pub const WHOAMI_HDR_LEN: usize = 16;
    pub const WHOAMI_MAX: usize = WHOAMI_HDR_LEN + 255 + 255;
}

/// Which surface [`probe`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Files {
    /// `SYS_PATH_*` with the home from `SYS_WHOAMI`: `home[..home_n]` is the home path.
    Path,
    /// `SYS_OPEN` on home-relative paths.
    Open,
    /// No file surface (the code is why: ENOSYS / ENOENT from the probes).
    None(i64),
}

impl Files {
    pub fn as_str(self) -> &'static str {
        match self {
            Files::Path => "path",
            Files::Open => "open",
            Files::None(_) => "off",
        }
    }
}

/// The caller's home (`SYS_WHOAMI`), at most 255 bytes.
pub struct Home {
    pub b: [u8; 256],
    pub n: usize,
}

/// Probe the file surfaces: PATH when `SYS_WHOAMI` names a home and `SYS_PATH_READ` is not ENOSYS; else
/// OPEN when a home-relative `SYS_OPEN` of `.config` answers anything but ENOENT (without the storage
/// service every non-staged name is ENOENT, so a missing `.config` reads as no surface — and OPEN could
/// not make the directories anyway).
pub fn probe(home: &mut Home) -> Files {
    let mut w = [0u8; next::WHOAMI_MAX];
    let r = sys(next::SYS_WHOAMI, w.as_mut_ptr() as u64, w.len() as u64, 0, 0);
    if r >= next::WHOAMI_HDR_LEN as i64 {
        let nl = u16::from_le_bytes([w[8], w[9]]) as usize;
        let hl = u16::from_le_bytes([w[10], w[11]]) as usize;
        let a = next::WHOAMI_HDR_LEN + nl;
        if hl > 0 && hl <= 255 && a + hl <= r as usize {
            home.b[..hl].copy_from_slice(&w[a..a + hl]);
            home.n = hl;
            // the read verb itself: a missing file is ENOENT, an absent verb ENOSYS
            let mut one = [0u8; 1];
            let pr = path_read(b"/", 0, &mut one);
            if pr != ENOSYS {
                return Files::Path;
            }
        }
    }
    let d = b".config";
    let h = sys(SYS_OPEN, d.as_ptr() as u64, d.len() as u64, 0, 0);
    if h >= 0 {
        sys(SYS_CLOSE, h as u64, 0, 0, 0);
    }
    if h != ENOENT {
        return Files::Open;
    }
    Files::None(if r < 0 { r } else { h })
}

fn path_req(path: &[u8], flags: u16, offset: u64, data: &[u8], req: &mut [u8]) -> Option<usize> {
    if path.is_empty() || path.len() > next::PATH_IO_PATH_MAX {
        return None;
    }
    let n = next::PATH_IO_HDR_LEN + path.len() + data.len();
    if n > req.len() {
        return None;
    }
    req[0..2].copy_from_slice(&(path.len() as u16).to_le_bytes());
    req[2..4].copy_from_slice(&flags.to_le_bytes());
    req[4..8].fill(0);
    req[8..16].copy_from_slice(&offset.to_le_bytes());
    req[16..16 + path.len()].copy_from_slice(path);
    req[16 + path.len()..n].copy_from_slice(data);
    Some(n)
}

/// `SYS_PATH_READ` one call: bytes read (0 = EOF) or -errno.
pub fn path_read(path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    path_read_flags(path, 0, offset, out)
}

/// `SYS_PATH_READ` one call with request `flags` (0 = the file's bytes, `PATH_R_LIST` = a directory listing).
fn path_read_flags(path: &[u8], flags: u16, offset: u64, out: &mut [u8]) -> i64 {
    let mut req = [0u8; next::PATH_IO_HDR_LEN + next::PATH_IO_PATH_MAX];
    let Some(n) = path_req(path, flags, offset, &[], &mut req) else { return una_abi::EINVAL };
    let cap = out.len().min(next::PATH_IO_MAX);
    sys(next::SYS_PATH_READ, req.as_ptr() as u64, n as u64, out.as_mut_ptr() as u64, cap as u64)
}

// ---- BUSYAPPS (LEDGER SR10236): the ONE ring-3 reader ------------------------------------------------------------
//
// Every UnaOS app reads a file through the functions below; no app keeps a read loop of its own. The rules:
// * the end of a file is a ZERO read and nothing else (a short answer is followed by the next read);
// * a whole-file read returns the whole file or an error, never a part: a refusal at any offset is `Err`, a file
//   larger than the caller's bound is `Err(-E2BIG)` (found by one read past the bound), and on the PATH surface a
//   file shorter than its SYS_STAT size is `Err(-EIO)` (cut short);
// * storage busy (`-EAGAIN`) is asked again, BUSY_PAUSE_MS apart, for at most BUSY_BUDGET_MS of WALL-CLOCK time per
//   position, measured from BEFORE the first ask (SYS_GETINFO's ticks). A kernel that already retried inside that ask
//   (x86: up to 2000 ms) has used the budget up, so the two retries never stack; on a kernel with no retry of its own
//   (aarch64 today) this budget is the whole wait. Worst case per position: BUSY_BUDGET_MS + one kernel round + one
//   pause. No clock = no retry. Only reads, stats, opens and seeks are retried — never a write;
// * the handle verbs (SYS_OPEN + SYS_SEEK + SYS_READ) are used only when SYS_PATH_READ answers `-ENOSYS`, and there the
//   SYS_STAT hint is not used (SYS_STAT answers for the VFS mount table, which on an aarch64 kernel without
//   `selfdiag` is not where SYS_OPEN resolves the name).

/// The most wall-clock time one position is asked again while the volume answers busy (`-EAGAIN`).
pub const BUSY_BUDGET_MS: u64 = 1000;
/// The pause between two asks of a busy volume.
pub const BUSY_PAUSE_MS: u64 = 5;
/// A backstop only (the clock ends the loop first: BUSY_BUDGET_MS / BUSY_PAUSE_MS = 200 asks).
pub const BUSY_ASKS_MAX: u32 = 1000;

/// The clock and the pause [`retry_busy`] uses (a fake on the host).
pub trait Pace {
    /// Milliseconds on a monotonic clock, or `None` when the clock cannot be read.
    fn now_ms(&mut self) -> Option<u64>;
    fn pause(&mut self);
}

/// SYS_GETINFO's ticks and SYS_SLEEP_MS.
pub struct SysPace;

impl Pace for SysPace {
    fn now_ms(&mut self) -> Option<u64> {
        let mut info = [0u64; 2];
        if sys(una_abi::SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) < 0 {
            return None;
        }
        Some(una_abi::getinfo_ticks_to_ms(info[1]))
    }
    fn pause(&mut self) {
        sys(una_abi::SYS_SLEEP_MS, BUSY_PAUSE_MS, 0, 0, 0);
    }
}

/// Ask `op` until it answers something other than `-EAGAIN`, or the busy budget (wall clock, from before the first
/// ask) is spent: then the `-EAGAIN` is the answer.
pub fn retry_busy<P: Pace + ?Sized>(p: &mut P, mut op: impl FnMut() -> i64) -> i64 {
    let t0 = p.now_ms();
    let mut asks = 0u32;
    loop {
        let r = op();
        asks += 1;
        if r != una_abi::EAGAIN {
            return r;
        }
        let (Some(t0), Some(now)) = (t0, p.now_ms()) else { return r };
        if now.saturating_sub(t0) >= BUSY_BUDGET_MS || asks >= BUSY_ASKS_MAX {
            return r;
        }
        p.pause();
    }
}

/// One positional read verb: bytes read into `out` from `off` (0 = end of file) or -errno. One ask, no retry.
pub trait ReadAt {
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> i64;
}

impl<F: FnMut(u64, &mut [u8]) -> i64> ReadAt for F {
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> i64 {
        self(off, out)
    }
}

/// SYS_PATH_READ on an absolute path (`flags` 0, or `PATH_R_LIST` for a listing).
struct PathSrc<'a> {
    path: &'a [u8],
    flags: u16,
}

impl ReadAt for PathSrc<'_> {
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> i64 {
        path_read_flags(self.path, self.flags, off, out)
    }
}

/// An open SYS_OPEN handle read positionally: SYS_SEEK to `off` whenever the handle's position is not known to be
/// `off` (always after a refusal), so asking again after a busy answer is idempotent.
struct OpenSrc {
    h: i64,
    pos: Option<u64>,
}

impl ReadAt for OpenSrc {
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> i64 {
        if self.pos != Some(off) {
            let s = sys(SYS_SEEK, self.h as u64, off, 0, 0);
            if s < 0 {
                self.pos = None;
                return s;
            }
            self.pos = Some(off);
        }
        let k = sys(SYS_READ, self.h as u64, out.as_mut_ptr() as u64, out.len() as u64, 0);
        self.pos = if k < 0 { None } else { Some(off + k as u64) };
        k
    }
}

impl OpenSrc {
    fn open<P: Pace + ?Sized>(p: &mut P, path: &[u8]) -> Result<OpenSrc, i64> {
        let h = retry_busy(p, || sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, 0, 0));
        if h < 0 {
            return Err(h);
        }
        Ok(OpenSrc { h, pos: Some(0) })
    }
    fn close(self) {
        sys(SYS_CLOSE, self.h as u64, 0, 0, 0);
    }
}

/// A refusal at `at`: `-ENOENT` past offset 0 means the file went away mid-read, which is `-EIO`, so `-ENOENT` from
/// these functions always means "absent from the start".
fn refusal(r: i64, at: u64) -> i64 {
    if r == una_abi::ENOENT && at > 0 { una_abi::EIO } else { r }
}

/// Zero `b` so a refused read leaves no secret bytes behind (HOLOCRON's store, the key file).
fn wipe(b: &mut [u8]) {
    for x in b.iter_mut() {
        // SAFETY: a valid, aligned, exclusive reference.
        unsafe { core::ptr::write_volatile(x, 0) };
    }
}

/// Fill `out` from `off`: fewer bytes than `out.len()` ONLY when a read answered 0 (the end of the file). A short
/// answer is followed by the next read, `-EAGAIN` goes through [`retry_busy`], any other refusal is `Err` (never the
/// bytes so far), an answer larger than asked is `Err(-EIO)`.
pub fn fill_at<S: ReadAt + ?Sized, P: Pace + ?Sized>(src: &mut S, p: &mut P, off: u64, out: &mut [u8]) -> Result<usize, i64> {
    let mut got = 0usize;
    while got < out.len() {
        let at = off + got as u64;
        let want = out.len() - got;
        let r = retry_busy(p, || src.read_at(at, &mut out[got..]));
        if r < 0 {
            return Err(refusal(r, at));
        }
        if r == 0 {
            break;
        }
        if r as usize > want {
            return Err(una_abi::EIO);
        }
        got += r as usize;
    }
    Ok(got)
}

/// The whole file through `src`, at most `max` bytes, into ONE allocation of `hint` bytes when a size is known.
/// `hint` is also the floor: ending (a zero read) before `hint` bytes is `Err(-EIO)`. Over `max` is `Err(-E2BIG)`.
/// A refused read's partial buffer is wiped before it is dropped.
pub fn read_whole_from<S: ReadAt + ?Sized, P: Pace + ?Sized>(src: &mut S, p: &mut P, max: usize, hint: Option<u64>) -> Result<Vec<u8>, i64> {
    if hint.is_some_and(|h| h > max as u64) {
        return Err(una_abi::E2BIG);
    }
    let mut v: Vec<u8> = Vec::new();
    if let Some(h) = hint {
        if v.try_reserve_exact(h as usize).is_err() {
            return Err(una_abi::ENOMEM);
        }
    }
    match whole_loop(src, p, max, hint, &mut v) {
        Ok(()) => Ok(v),
        Err(e) => {
            let cap = v.capacity();
            v.resize(cap, 0);
            wipe(&mut v);
            Err(e)
        }
    }
}

fn whole_loop<S: ReadAt + ?Sized, P: Pace + ?Sized>(src: &mut S, p: &mut P, max: usize, hint: Option<u64>, v: &mut Vec<u8>) -> Result<(), i64> {
    loop {
        let n = v.len();
        if n >= max || (n == v.capacity() && hint == Some(n as u64)) {
            // at the bound, or at the stated size: one byte more decides end of file / too large / grew
            let mut one = [0u8; 1];
            let k = fill_at(src, p, n as u64, &mut one)?;
            if k == 0 {
                break;
            }
            if n >= max {
                return Err(una_abi::E2BIG);
            }
            if v.try_reserve(1 + next::PATH_IO_MAX.min(max - n)).is_err() {
                return Err(una_abi::ENOMEM);
            }
            v.push(one[0]);
            continue;
        }
        if n == v.capacity() && v.try_reserve(next::PATH_IO_MAX.min(max - n)).is_err() {
            return Err(una_abi::ENOMEM);
        }
        let step = (v.capacity() - n).min(next::PATH_IO_MAX).min(max - n);
        v.resize(n + step, 0);
        let r = retry_busy(p, || src.read_at(n as u64, &mut v[n..n + step]));
        if r < 0 {
            return Err(refusal(r, n as u64));
        }
        if r as usize > step {
            return Err(una_abi::EIO);
        }
        v.truncate(n + r as usize);
        if r == 0 {
            break;
        }
    }
    if hint.is_some_and(|h| (v.len() as u64) < h) {
        return Err(una_abi::EIO);
    }
    Ok(())
}

/// The whole file through `src` into `out` (no heap): its length, `Err(-E2BIG)` when it does not fit, `Err(-EIO)` when
/// it ends before `hint`. On `Err` `out` is wiped.
pub fn read_whole_into_from<S: ReadAt + ?Sized, P: Pace + ?Sized>(src: &mut S, p: &mut P, out: &mut [u8], hint: Option<u64>) -> Result<usize, i64> {
    let r = whole_into(src, p, out, hint);
    if r.is_err() {
        wipe(out);
    }
    r
}

fn whole_into<S: ReadAt + ?Sized, P: Pace + ?Sized>(src: &mut S, p: &mut P, out: &mut [u8], hint: Option<u64>) -> Result<usize, i64> {
    if hint.is_some_and(|h| h > out.len() as u64) {
        return Err(una_abi::E2BIG);
    }
    let n = fill_at(src, p, 0, out)?;
    if n == out.len() {
        let mut one = [0u8; 1];
        if fill_at(src, p, n as u64, &mut one)? > 0 {
            return Err(una_abi::E2BIG);
        }
    }
    if hint.is_some_and(|h| (n as u64) < h) {
        return Err(una_abi::EIO);
    }
    Ok(n)
}

/// `SYS_STAT`'s record (`una_abi::UserStat`): kind 0 file / 1 directory, flags (`STAT_HAS_ID`, `STAT_HAS_MTIME`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub kind: u32,
    pub flags: u32,
    pub size: u64,
    pub id: u64,
    pub mtime: u64,
}

/// `SYS_STAT(path)` (absolute), `-EAGAIN` asked again within the busy budget.
pub fn stat(path: &[u8]) -> Result<Stat, i64> {
    let mut st = [0u8; una_abi::USER_STAT_LEN];
    let r = retry_busy(&mut SysPace, || sys(una_abi::SYS_STAT, path.as_ptr() as u64, path.len() as u64, st.as_mut_ptr() as u64, 0));
    if r < 0 {
        return Err(r);
    }
    let u32_at = |o: usize| u32::from_le_bytes([st[o], st[o + 1], st[o + 2], st[o + 3]]);
    let u64_at = |o: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&st[o..o + 8]);
        u64::from_le_bytes(b)
    };
    Ok(Stat { kind: u32_at(0), flags: u32_at(4), size: u64_at(8), id: u64_at(16), mtime: u64_at(24) })
}

/// Which surface answered a whole-file read (an app's start line says it: `src=path` / `src=open`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Path,
    Open,
}

impl Surface {
    pub fn as_str(self) -> &'static [u8] {
        match self {
            Surface::Path => b"path",
            Surface::Open => b"open",
        }
    }
}

/// Whether SYS_PATH_READ serves `path` (`Ok(true)`), is absent from this kernel (`Ok(false)`: use the handle verbs), or
/// refused it (`Err`).
fn path_surface<P: Pace + ?Sized>(p: &mut P, path: &[u8]) -> Result<bool, i64> {
    let mut one = [0u8; 1];
    let r = retry_busy(p, || path_read(path, 0, &mut one));
    if r == una_abi::ENOSYS {
        return Ok(false);
    }
    if r < 0 {
        return Err(r);
    }
    Ok(true)
}

/// The SYS_STAT size hint for a PATH read: `Err(-EISDIR)` for a directory, `None` when the stat is refused (the read
/// then decides).
fn path_hint(path: &[u8]) -> Result<Option<u64>, i64> {
    match stat(path) {
        Ok(s) if s.kind == 1 => Err(una_abi::EISDIR),
        Ok(s) => Ok(Some(s.size)),
        Err(_) => Ok(None),
    }
}

/// THE whole-file read: all of `path` (absolute), at most `max` bytes, or the refusal (see the rules above).
pub fn read_whole(path: &[u8], max: usize) -> Result<Vec<u8>, i64> {
    read_whole_src(path, max).map(|(v, _)| v)
}

/// [`read_whole`] and the surface that answered.
pub fn read_whole_src(path: &[u8], max: usize) -> Result<(Vec<u8>, Surface), i64> {
    let mut p = SysPace;
    if path_surface(&mut p, path)? {
        let hint = path_hint(path)?;
        let v = read_whole_from(&mut PathSrc { path, flags: 0 }, &mut p, max, hint)?;
        return Ok((v, Surface::Path));
    }
    let mut h = OpenSrc::open(&mut p, path)?;
    let r = read_whole_from(&mut h, &mut p, max, None);
    h.close();
    r.map(|v| (v, Surface::Open))
}

/// [`read_whole`] into the caller's buffer (no heap copy): the length, or the refusal (`-E2BIG` when it does not fit).
/// On a refusal `out` is wiped.
pub fn read_whole_into(path: &[u8], out: &mut [u8]) -> Result<usize, i64> {
    let mut p = SysPace;
    let surface = match path_surface(&mut p, path) {
        Ok(s) => s,
        Err(e) => {
            wipe(out);
            return Err(e);
        }
    };
    if surface {
        let hint = path_hint(path)?;
        return read_whole_into_from(&mut PathSrc { path, flags: 0 }, &mut p, out, hint);
    }
    let mut h = OpenSrc::open(&mut p, path)?;
    let r = read_whole_into_from(&mut h, &mut p, out, None);
    h.close();
    r
}

/// A whole directory listing (`PATH_R_LIST`: names `\n`-joined, a directory with a trailing `/`), at most `max` bytes
/// (`-E2BIG` past it, never a cut listing). PATH surface only: the handle verbs have no listing.
pub fn list_whole(path: &[u8], max: usize) -> Result<Vec<u8>, i64> {
    read_whole_from(&mut PathSrc { path, flags: una_abi::PATH_R_LIST }, &mut SysPace, max, None)
}

/// One SYS_PATH_READ at `offset`, `-EAGAIN` asked again within the busy budget: bytes read (0 = EOF) or -errno. For a
/// caller with its own positional loop (diag_core's `ReadAt`).
pub fn read_at(path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    retry_busy(&mut SysPace, || path_read(path, offset, out))
}

/// Read `out.len()` bytes of `path` from `offset` through `f`: the bytes read — fewer than `out.len()` ONLY at the end
/// of the file — or -errno (never the bytes so far). `path` is absolute for [`Files::Path`], home-relative for
/// [`Files::Open`]. BUSYAPPS (SR10236): before, an error after the first chunk returned the bytes so far, and the
/// OPEN arm took any refusal for the end.
pub fn read(f: Files, path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    let mut p = SysPace;
    let r = match f {
        Files::Path => fill_at(&mut PathSrc { path, flags: 0 }, &mut p, offset, out),
        Files::Open => {
            let mut h = match OpenSrc::open(&mut p, path) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let r = fill_at(&mut h, &mut p, offset, out);
            h.close();
            r
        }
        Files::None(e) => return e,
    };
    match r {
        Ok(n) => n as i64,
        Err(e) => e,
    }
}

/// The size of a file, or -errno: SYS_STAT on PATH; on OPEN (no stat for a relative path) read through to the end in
/// `scratch`-sized steps, any refusal an error (BUSYAPPS SR10236: before, a refusal after offset 0 returned the
/// offset reached as the size).
pub fn size(f: Files, path: &[u8], scratch: &mut [u8]) -> i64 {
    match f {
        Files::Path => match stat(path) {
            Ok(s) if s.kind == 1 => una_abi::EISDIR,
            Ok(s) => s.size as i64,
            Err(e) => e,
        },
        Files::Open => {
            if scratch.is_empty() {
                return una_abi::EINVAL;
            }
            let mut p = SysPace;
            let mut h = match OpenSrc::open(&mut p, path) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let mut off = 0u64;
            let r = loop {
                match fill_at(&mut h, &mut p, off, scratch) {
                    Ok(n) => {
                        off += n as u64;
                        if n < scratch.len() {
                            break off as i64;
                        }
                    }
                    Err(e) => break e,
                }
            };
            h.close();
            r
        }
        Files::None(e) => e,
    }
}

/// Write `data` at `offset` (= the current size: an append), creating the file (and, on PATH, its parent
/// directories) when `create`. Bytes written or -errno.
pub fn append(f: Files, path: &[u8], offset: u64, create: bool, data: &[u8], req: &mut [u8]) -> i64 {
    match f {
        Files::Path => {
            let mut done = 0usize;
            while done < data.len() || (create && done == 0 && data.is_empty()) {
                let step = (data.len() - done).min(next::PATH_IO_MAX).min(req.len().saturating_sub(next::PATH_IO_HDR_LEN + path.len()));
                let first = done == 0 && create;
                let flags = if first { next::PATH_W_TRUNC | next::PATH_W_MKDIRS } else { 0 };
                let at = if first { 0 } else { offset + done as u64 };
                let Some(n) = path_req(path, flags, at, &data[done..done + step], req) else { return una_abi::EINVAL };
                let r = sys(next::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, 0, 0);
                if r < 0 {
                    return r;
                }
                if r == 0 && step > 0 {
                    return una_abi::EIO;
                }
                done += r as usize;
                if data.is_empty() {
                    break;
                }
            }
            done as i64
        }
        Files::Open => {
            let mode = 1 | if create { O_CREAT } else { 0 };
            let h = sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, mode, 0);
            if h < 0 {
                return h;
            }
            let s = sys(SYS_SEEK, h as u64, offset, 0, 0);
            if s < 0 {
                sys(SYS_CLOSE, h as u64, 0, 0, 0);
                return s;
            }
            let mut done = 0usize;
            while done < data.len() {
                let step = (data.len() - done).min(4096);
                let k = sys(SYS_WRITE, h as u64, data[done..].as_ptr() as u64, step as u64, 0);
                if k <= 0 {
                    sys(SYS_CLOSE, h as u64, 0, 0, 0);
                    return if k < 0 { k } else { una_abi::EIO };
                }
                done += k as usize;
            }
            sys(SYS_CLOSE, h as u64, 0, 0, 0);
            done as i64
        }
        Files::None(e) => e,
    }
}

/// Does the file exist? `Ok(false)` only for `-ENOENT`; any other refusal is `Err` — a read error is never "absent"
/// (BUSYAPPS SR10236: before, every refusal answered false).
pub fn exists(f: Files, path: &[u8]) -> Result<bool, i64> {
    let mut one = [0u8; 1];
    let r = read(f, path, 0, &mut one);
    if r >= 0 {
        return Ok(true);
    }
    if r == ENOENT {
        return Ok(false);
    }
    Err(r)
}

#[cfg(test)]
mod tests {
    //! BUSYAPPS (LEDGER SR10236): the ONE reader over a FAKE positional verb and a FAKE clock (no kernel on the host).
    use super::*;
    use core::cell::Cell;
    use una_abi::{E2BIG, EAGAIN, EIO, ENOENT};

    const PIO: usize = next::PATH_IO_MAX;

    /// A clock that the fake source moves (`cost` per ask) and `pause` moves by BUSY_PAUSE_MS.
    struct Clock<'a> {
        t: &'a Cell<u64>,
        pauses: u32,
        lost_after: Option<u32>,
        reads: u32,
    }

    impl Pace for Clock<'_> {
        fn now_ms(&mut self) -> Option<u64> {
            self.reads += 1;
            if self.lost_after.is_some_and(|n| self.reads > n) {
                return None;
            }
            Some(self.t.get())
        }
        fn pause(&mut self) {
            self.pauses += 1;
            self.t.set(self.t.get() + BUSY_PAUSE_MS);
        }
    }

    fn clock(t: &Cell<u64>) -> Clock<'_> {
        Clock { t, pauses: 0, lost_after: None, reads: 0 }
    }

    fn file(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i % 251) as u8).collect()
    }

    /// SYS_PATH_READ over `f`: at most min(buf, PATH_IO_MAX, `short`) bytes from `off`, 0 at the end.
    fn serve(f: &[u8], short: usize) -> impl FnMut(u64, &mut [u8]) -> i64 + '_ {
        move |off, buf| {
            let off = (off as usize).min(f.len());
            let n = buf.len().min(PIO).min(short).min(f.len() - off);
            buf[..n].copy_from_slice(&f[off..off + n]);
            n as i64
        }
    }

    #[test]
    fn whole_file_multi_chunk_and_short_reads() {
        let t = Cell::new(0);
        let f = file(2 * PIO + 123);
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), 1 << 20, None).unwrap(), f);
        // a short answer is NOT the end (fake_short_reads): 1000-byte answers still give the whole file
        assert_eq!(read_whole_from(&mut serve(&f, 1000), &mut clock(&t), 1 << 20, None).unwrap(), f);
        assert_eq!(read_whole_from(&mut serve(&f, 1000), &mut clock(&t), 1 << 20, Some(f.len() as u64)).unwrap(), f);
        // exactly one chunk, and empty
        let one = file(PIO);
        assert_eq!(read_whole_from(&mut serve(&one, usize::MAX), &mut clock(&t), 1 << 20, None).unwrap(), one);
        assert_eq!(read_whole_from(&mut serve(&[], usize::MAX), &mut clock(&t), 1 << 20, None).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn error_mid_file_is_err_never_partial() {
        let t = Cell::new(0);
        let f = file(3 * PIO);
        let mut inner = serve(&f, usize::MAX);
        let mut mid = |off: u64, buf: &mut [u8]| if off < PIO as u64 { inner(off, buf) } else { EIO };
        assert_eq!(read_whole_from(&mut mid, &mut clock(&t), 1 << 20, None), Err(EIO));
        let mut out = alloc::vec![0u8; f.len()];
        let mut inner = serve(&f, usize::MAX);
        let mut mid = |off: u64, buf: &mut [u8]| if off < PIO as u64 { inner(off, buf) } else { EIO };
        assert_eq!(fill_at(&mut mid, &mut clock(&t), 0, &mut out), Err(EIO));
        // the caller-buffer form wipes what it had read
        let mut inner = serve(&f, usize::MAX);
        let mut mid = |off: u64, buf: &mut [u8]| if off < PIO as u64 { inner(off, buf) } else { EIO };
        assert_eq!(read_whole_into_from(&mut mid, &mut clock(&t), &mut out, None), Err(EIO));
        assert!(out.iter().all(|&b| b == 0));
        // a file that vanishes mid-read is EIO, never ENOENT ("absent")
        let mut inner = serve(&f, usize::MAX);
        let mut gone = |off: u64, buf: &mut [u8]| if off < PIO as u64 { inner(off, buf) } else { ENOENT };
        assert_eq!(read_whole_from(&mut gone, &mut clock(&t), 1 << 20, None), Err(EIO));
        assert_eq!(read_whole_from(&mut |_, _: &mut [u8]| ENOENT, &mut clock(&t), 1 << 20, None), Err(ENOENT));
    }

    #[test]
    fn oversize_is_e2big_never_truncated_ok() {
        let t = Cell::new(0);
        let f = file(PIO + 10);
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), PIO, None), Err(E2BIG));
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), f.len() - 1, None), Err(E2BIG));
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), f.len(), None).unwrap(), f);
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), PIO, Some(f.len() as u64)), Err(E2BIG));
        let mut out = alloc::vec![0u8; f.len() - 1];
        assert_eq!(read_whole_into_from(&mut serve(&f, usize::MAX), &mut clock(&t), &mut out, None), Err(E2BIG));
        let mut out = alloc::vec![0u8; f.len()];
        assert_eq!(read_whole_into_from(&mut serve(&f, usize::MAX), &mut clock(&t), &mut out, None), Ok(f.len()));
        assert_eq!(out, f);
    }

    #[test]
    fn stat_floor_cut_short_is_eio_and_growth_is_read() {
        let t = Cell::new(0);
        let f = file(2 * PIO);
        // SYS_STAT said 2 chunks + 5, the file ends at 2 chunks: cut short
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), 1 << 20, Some(f.len() as u64 + 5)), Err(EIO));
        let mut out = alloc::vec![0u8; f.len() + 5];
        assert_eq!(read_whole_into_from(&mut serve(&f, usize::MAX), &mut clock(&t), &mut out, Some(f.len() as u64 + 5)), Err(EIO));
        // the stat said less than there is (the file grew): the rest is read, not dropped
        assert_eq!(read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), 1 << 20, Some(100)).unwrap(), f);
        // ONE allocation of exactly the stated size
        let v = read_whole_from(&mut serve(&f, usize::MAX), &mut clock(&t), 1 << 20, Some(f.len() as u64)).unwrap();
        assert_eq!(v.capacity(), f.len());
    }

    #[test]
    fn busy_then_data_is_retried() {
        let t = Cell::new(0);
        let f = file(2 * PIO);
        let mut busy = 3;
        let mut inner = serve(&f, usize::MAX);
        let mut src = |off: u64, buf: &mut [u8]| {
            if off == PIO as u64 && busy > 0 {
                busy -= 1;
                return EAGAIN;
            }
            inner(off, buf)
        };
        let mut c = clock(&t);
        assert_eq!(read_whole_from(&mut src, &mut c, 1 << 20, None).unwrap(), f);
        assert_eq!(c.pauses, 3);
    }

    #[test]
    fn budget_is_wall_clock_and_does_not_stack_on_a_kernel_retry() {
        // a kernel that retried 2000 ms inside each ask: the budget is spent by the first ask -> ONE ask, then EAGAIN
        let t = Cell::new(0);
        let mut asks = 0;
        let mut src = |_: u64, _: &mut [u8]| {
            asks += 1;
            t.set(t.get() + 2000);
            EAGAIN
        };
        let mut c = clock(&t);
        assert_eq!(read_whole_from(&mut src, &mut c, 1 << 20, None), Err(EAGAIN));
        assert_eq!(asks, 1);
        assert_eq!(c.pauses, 0);
        // a kernel with no retry of its own: asked until BUSY_BUDGET_MS of clock has passed, then EAGAIN
        let t = Cell::new(0);
        let mut asks = 0u32;
        let mut src = |_: u64, _: &mut [u8]| {
            asks += 1;
            EAGAIN
        };
        let mut c = clock(&t);
        assert_eq!(read_whole_from(&mut src, &mut c, 1 << 20, None), Err(EAGAIN));
        assert_eq!(t.get(), BUSY_BUDGET_MS);
        assert_eq!(asks as u64, BUSY_BUDGET_MS / BUSY_PAUSE_MS + 1);
    }

    #[test]
    fn no_clock_no_retry_and_clock_lost_mid_loop_stops() {
        let t = Cell::new(0);
        let mut asks = 0;
        let mut src = |_: u64, _: &mut [u8]| {
            asks += 1;
            EAGAIN
        };
        let mut c = Clock { t: &t, pauses: 0, lost_after: Some(0), reads: 0 };
        assert_eq!(read_whole_from(&mut src, &mut c, 1 << 20, None), Err(EAGAIN));
        assert_eq!(asks, 1);
        let mut asks = 0;
        let mut src = |_: u64, _: &mut [u8]| {
            asks += 1;
            EAGAIN
        };
        let mut c = Clock { t: &t, pauses: 0, lost_after: Some(4), reads: 0 };
        assert_eq!(read_whole_from(&mut src, &mut c, 1 << 20, None), Err(EAGAIN));
        assert_eq!(asks, 4);
    }

    #[test]
    fn a_clock_that_never_moves_stops_at_the_backstop() {
        struct Frozen(u32);
        impl Pace for Frozen {
            fn now_ms(&mut self) -> Option<u64> {
                Some(7)
            }
            fn pause(&mut self) {
                self.0 += 1;
            }
        }
        let mut f = Frozen(0);
        assert_eq!(retry_busy(&mut f, || EAGAIN), EAGAIN);
        assert_eq!(f.0, BUSY_ASKS_MAX - 1);
    }

    #[test]
    fn fill_at_is_ranged_and_honest() {
        let t = Cell::new(0);
        let f = file(3 * PIO);
        let mut out = alloc::vec![0u8; PIO + 7];
        assert_eq!(fill_at(&mut serve(&f, 999), &mut clock(&t), 5, &mut out), Ok(PIO + 7));
        assert_eq!(&out[..], &f[5..5 + PIO + 7]);
        // fewer only at the end
        assert_eq!(fill_at(&mut serve(&f, 999), &mut clock(&t), (3 * PIO - 3) as u64, &mut out), Ok(3));
        // an answer bigger than asked is a kernel fault, not data
        assert_eq!(fill_at(&mut |_, b: &mut [u8]| b.len() as i64 + 1, &mut clock(&t), 0, &mut out), Err(EIO));
    }

    #[test]
    fn listing_shape_over_the_same_core() {
        let t = Cell::new(0);
        let names = b"a.md\nb/\nc.md\n".repeat(4000);
        assert_eq!(read_whole_from(&mut serve(&names, usize::MAX), &mut clock(&t), 1 << 20, None).unwrap(), names);
        assert_eq!(read_whole_from(&mut serve(&names, usize::MAX), &mut clock(&t), 1000, None), Err(E2BIG));
    }
}
