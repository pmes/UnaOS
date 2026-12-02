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
//! [`read_whole_into`], [`list_whole`], [`stat`], [`read_at`], and [`read`] / [`size`] / [`exists`] fixed in place).
//! BUSYJOIN (LEDGER SR10237), carried by READSIDE (LEDGER SR10244): the RULES those stand on — what ends a file, what is
//! an error, oversize, the stat floor, the busy retry and its deadline — live in ONE place, `wholefile_core`
//! (unaos/libs/fs/wholefile_core), the crate the kernel's mount table links too; this module keeps only the syscalls,
//! the clock, ring 3's errno numbers, which verbs ring 3 may retry, and the wipe. A whole-file SAVE is still each app's
//! create-or-truncate call plus appends ([`append`] with `create`): a refusal after the first call leaves the file cut,
//! and every caller says so; the safe replace is a later step (the SAFE-SAVE plan, S5/S7). See the block above
//! [`BUSY_PAUSE_MS`].

use crate::sys::sys;
use alloc::vec::Vec;
use una_abi::{ENOENT, ENOSYS, O_CREAT, SYS_CLOSE, SYS_OPEN, SYS_READ, SYS_SEEK, SYS_WRITE};
use wholefile_core as wf;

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

// ---- BUSYAPPS (SR10236) + BUSYJOIN (SR10237): the ONE ring-3 reader, standing on wholefile_core ---------------------
//
// Every UnaOS app reads a file through the functions below; no app keeps a read loop of its own. The RULES are
// wholefile_core's (one crate for both rings): a zero read is the only end of a file; a whole-file read is the whole file
// or an error; over the caller's bound is `-E2BIG`; on the PATH surface a file shorter than its SYS_STAT size is `-EIO`;
// a busy answer is asked again in ONE layer against ONE wall-clock budget.
//
// What stays HERE, each caller-only:
// * the syscalls (SYS_PATH_READ / SYS_PATH_WRITE / SYS_STAT / the handle verbs) and ring 3's errno numbers (`map`);
// * the clock (SYS_GETINFO's ticks; `None` when it cannot be read) and the pause (SYS_SLEEP_MS, BUSY_PAUSE_MS);
// * WHICH verbs ring 3 retries — busykernel's errno contract (R7): SYS_PATH_READ is retried by the KERNEL (2000 ms), so
//   its `-EAGAIN` means that budget is spent and ring 3 asks ONCE; SYS_STAT, the handle verbs (SYS_OPEN / SYS_SEEK /
//   SYS_READ) and each identical SYS_PATH_WRITE / unlink request are not retried by the kernel, so ring 3 retries them on
//   `wholefile_core::RING3_BUSY_BUDGET` (the one layer for them); a rename is never re-asked (one that landed and
//   answered busy would be asked into `-ENOENT`);
// * the surface choice (SYS_PATH_READ first, the handle verbs only on `-ENOSYS`, the stat hint only on PATH: on aarch64
//   without `selfdiag` two different files can stand behind one name);
// * `wipe` (a volatile zero needs `unsafe`, which wholefile_core forbids).

/// The pause between two asks of a busy verb ring 3 retries.
pub const BUSY_PAUSE_MS: u64 = 5;

/// The clock and the pause the ring-3 retry uses (a fake on the host).
pub trait Pace {
    /// Milliseconds on a monotonic clock, or `None` when the clock cannot be read (no retry then).
    fn now_ms(&self) -> Option<u64>;
    fn pause(&self);
}

/// SYS_GETINFO's ticks and SYS_SLEEP_MS.
pub struct SysPace;

impl Pace for SysPace {
    fn now_ms(&self) -> Option<u64> {
        let mut info = [0u64; 2];
        if sys(una_abi::SYS_GETINFO, info.as_mut_ptr() as u64, 0, 0, 0) < 0 {
            return None;
        }
        Some(una_abi::getinfo_ticks_to_ms(info[1]))
    }
    fn pause(&self) {
        sys(una_abi::SYS_SLEEP_MS, BUSY_PAUSE_MS, 0, 0, 0);
    }
}

/// One verb the kernel does not retry, asked again on `-EAGAIN` by `wholefile_core::retry_busy` with ring 3's budget.
pub fn retried<P: Pace + ?Sized>(p: &P, mut op: impl FnMut() -> i64) -> i64 {
    let r = wf::retry_busy(wf::RING3_BUSY_BUDGET, || p.now_ms(), || {
        p.pause();
        true
    }, |e: &i64| *e == una_abi::EAGAIN, || {
        let r = op();
        if r < 0 { Err(r) } else { Ok(r) }
    });
    match r.result {
        Ok(v) | Err(v) => v,
    }
}

/// A source whose every ask goes through [`retried`] (only for verbs the kernel does not retry).
pub struct Retried<'p, S, P: ?Sized> {
    pub src: S,
    pub pace: &'p P,
}

impl<S: wf::ReadAt<Err = i64>, P: Pace + ?Sized> wf::ReadAt for Retried<'_, S, P> {
    type Err = i64;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, i64> {
        let src = &mut self.src;
        let r = retried(self.pace, || match src.read_at(off, out) {
            Ok(n) => n as i64,
            Err(e) => e,
        });
        if r < 0 { Err(r) } else { Ok(r as usize) }
    }
}

/// SYS_PATH_READ on an absolute path (`flags` 0, or `PATH_R_LIST` for a listing). ONE ask: the kernel retried it.
struct PathSrc<'a> {
    path: &'a [u8],
    flags: u16,
}

impl wf::ReadAt for PathSrc<'_> {
    type Err = i64;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, i64> {
        let r = path_read_flags(self.path, self.flags, off, out);
        if r < 0 { Err(r) } else { Ok(r as usize) }
    }
}

/// An open SYS_OPEN handle read positionally: SYS_SEEK to `off` whenever the handle's position is not known to be `off`
/// (always after a refusal), so asking again after a busy answer is idempotent.
struct Handle {
    h: i64,
    pos: Option<u64>,
}

impl wf::ReadAt for Handle {
    type Err = i64;
    fn read_at(&mut self, off: u64, out: &mut [u8]) -> Result<usize, i64> {
        if self.pos != Some(off) {
            let s = sys(SYS_SEEK, self.h as u64, off, 0, 0);
            if s < 0 {
                self.pos = None;
                return Err(s);
            }
            self.pos = Some(off);
        }
        let k = sys(SYS_READ, self.h as u64, out.as_mut_ptr() as u64, out.len() as u64, 0);
        self.pos = if k < 0 { None } else { Some(off + k as u64) };
        if k < 0 { Err(k) } else { Ok(k as usize) }
    }
}

/// The handle surface: the kernel does not retry these verbs, so ring 3 does (its one layer).
type OpenSrc<'p> = Retried<'p, Handle, SysPace>;

fn open_src<'p>(p: &'p SysPace, path: &[u8]) -> Result<OpenSrc<'p>, i64> {
    let h = retried(p, || sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, 0, 0));
    if h < 0 {
        return Err(h);
    }
    Ok(Retried { src: Handle { h, pos: Some(0) }, pace: p })
}

fn close(s: OpenSrc<'_>) {
    sys(SYS_CLOSE, s.src.h as u64, 0, 0, 0);
}

/// A read refusal in ring 3's errno numbers: over the bound `-E2BIG`, cut short or a lying answer `-EIO`, no memory
/// `-ENOMEM`, the source's own errno otherwise — except `-ENOENT` past offset 0 (the file went away mid-read), which is
/// `-EIO`, so `-ENOENT` from these functions always means "absent from the start".
fn map(r: wf::Refusal<i64>) -> i64 {
    match r {
        wf::Refusal::TooBig { .. } => una_abi::E2BIG,
        wf::Refusal::Short { .. } | wf::Refusal::Long { .. } => una_abi::EIO,
        wf::Refusal::NoMemory { .. } => una_abi::ENOMEM,
        wf::Refusal::Failed { at, err } if err == ENOENT && at > 0 => una_abi::EIO,
        wf::Refusal::Failed { err, .. } => err,
    }
}

/// Zero `b` so a refused read leaves no secret bytes behind (HOLOCRON's store, the key file).
fn wipe(b: &mut [u8]) {
    for x in b.iter_mut() {
        // SAFETY: a valid, aligned, exclusive reference.
        unsafe { core::ptr::write_volatile(x, 0) };
    }
}

/// Fill `out` from `off` (wholefile_core's `fill_at`: fewer bytes than `out.len()` ONLY at the end of the file).
pub fn fill_at<S: wf::ReadAt<Err = i64> + ?Sized>(src: &mut S, off: u64, out: &mut [u8]) -> Result<usize, i64> {
    wf::fill_at(src, off, out).map_err(map)
}

fn size_of(hint: Option<u64>) -> wf::Size {
    match hint {
        Some(s) => wf::Size::AtLeast(s),
        None => wf::Size::Unknown,
    }
}

/// The whole file through `src` (wholefile_core's `read_to_end`, at most `max` bytes, `hint` = a SYS_STAT size: the one
/// allocation and the floor). A refused read's buffer is wiped before it is dropped.
pub fn read_whole_from<S: wf::ReadAt<Err = i64> + ?Sized>(src: &mut S, max: usize, hint: Option<u64>) -> Result<Vec<u8>, i64> {
    let mut v: Vec<u8> = Vec::new();
    match wf::read_to_end(src, &mut v, size_of(hint), max, next::PATH_IO_MAX) {
        Ok(()) => Ok(v),
        Err(r) => {
            let cap = v.capacity();
            v.resize(cap, 0);
            wipe(&mut v);
            Err(map(r))
        }
    }
}

/// The whole file through `src` into `out` (no heap; wholefile_core's `read_into`). On `Err` `out` is wiped.
pub fn read_whole_into_from<S: wf::ReadAt<Err = i64> + ?Sized>(src: &mut S, out: &mut [u8], hint: Option<u64>) -> Result<usize, i64> {
    let r = wf::read_into(src, out, size_of(hint)).map_err(map);
    if r.is_err() {
        wipe(out);
    }
    r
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

/// `SYS_STAT(path)` (absolute). Not under the kernel's busy pause, so a busy answer is asked again here (ring 3's one
/// layer for this verb).
pub fn stat(path: &[u8]) -> Result<Stat, i64> {
    let mut st = [0u8; una_abi::USER_STAT_LEN];
    let r = retried(&SysPace, || sys(una_abi::SYS_STAT, path.as_ptr() as u64, path.len() as u64, st.as_mut_ptr() as u64, 0));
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
/// refused it (`Err`). ONE ask of SYS_PATH_READ.
fn path_surface(path: &[u8]) -> Result<bool, i64> {
    let mut one = [0u8; 1];
    let r = path_read(path, 0, &mut one);
    if r == ENOSYS {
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
    if path_surface(path)? {
        let hint = path_hint(path)?;
        let v = read_whole_from(&mut PathSrc { path, flags: 0 }, max, hint)?;
        return Ok((v, Surface::Path));
    }
    let p = SysPace;
    let mut h = open_src(&p, path)?;
    let r = read_whole_from(&mut h, max, None);
    close(h);
    r.map(|v| (v, Surface::Open))
}

/// [`read_whole`] into the caller's buffer (no heap copy): the length, or the refusal (`-E2BIG` when it does not fit).
/// On a refusal `out` is wiped.
pub fn read_whole_into(path: &[u8], out: &mut [u8]) -> Result<usize, i64> {
    let r = (|| {
        if path_surface(path)? {
            let hint = path_hint(path)?;
            return read_whole_into_from(&mut PathSrc { path, flags: 0 }, out, hint);
        }
        let p = SysPace;
        let mut h = open_src(&p, path)?;
        let r = read_whole_into_from(&mut h, out, None);
        close(h);
        r
    })();
    if r.is_err() {
        wipe(out);
    }
    r
}

/// A whole directory listing (`PATH_R_LIST`: names `\n`-joined, a directory with a trailing `/`), at most `max` bytes
/// (`-E2BIG` past it, never a cut listing). PATH surface only: the handle verbs have no listing.
pub fn list_whole(path: &[u8], max: usize) -> Result<Vec<u8>, i64> {
    read_whole_from(&mut PathSrc { path, flags: una_abi::PATH_R_LIST }, max, None)
}

/// One SYS_PATH_READ at `offset`: bytes read (0 = EOF) or -errno. ONE ask (the kernel retried it): for a caller with its
/// own positional loop over wholefile_core's rule (diag_core's `ReadAt`).
pub fn read_at(path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    path_read(path, offset, out)
}

/// Read `out.len()` bytes of `path` from `offset` through `f`: the bytes read — fewer than `out.len()` ONLY at the end
/// of the file — or -errno (never the bytes so far). `path` is absolute for [`Files::Path`], home-relative for
/// [`Files::Open`].
pub fn read(f: Files, path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    let r = match f {
        Files::Path => fill_at(&mut PathSrc { path, flags: 0 }, offset, out),
        Files::Open => {
            let p = SysPace;
            let mut h = match open_src(&p, path) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let r = fill_at(&mut h, offset, out);
            close(h);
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
/// `scratch`-sized steps, any refusal an error.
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
            let p = SysPace;
            let mut h = match open_src(&p, path) {
                Ok(h) => h,
                Err(e) => return e,
            };
            let mut off = 0u64;
            let r = loop {
                match fill_at(&mut h, off, scratch) {
                    Ok(n) => {
                        off += n as u64;
                        if n < scratch.len() {
                            break off as i64;
                        }
                    }
                    Err(e) => break e,
                }
            };
            close(h);
            r
        }
        Files::None(e) => e,
    }
}

/// One SYS_PATH_WRITE of the built request `req[..n]`, the identical request asked again on `-EAGAIN` (busykernel R7:
/// the kernel never repeats a write; repeating the identical request is safe). Never used for a rename.
fn path_write1(req: &[u8], n: usize) -> i64 {
    retried(&SysPace, || sys(next::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, 0, 0))
}

/// The PATH arm of [`append`], its one write injected (`write1` = one SYS_PATH_WRITE of the request, -EAGAIN asked again
/// by [`path_write1`]). READSIDEFIX (LEDGER SR10249, F5b): every request is OFFSET-ADDRESSED — the first of a create is
/// TRUNC at 0, each later one is at `offset + done` — so a request replayed after a busy answer (even one whose write had
/// landed) rewrites the same bytes at the same offset: replay never duplicates or shifts a byte. Callers read for this:
/// Midden `write_at` (main.rs: history rewrite TRUNC 0, append at `hist_size`, `history -c` TRUNC empty) and Lumen's
/// history (`append` at `a.hist.size`, the rewrite TRUNC 0, the trash folder's empty marker); none re-reads a size
/// between a refused call and its retry.
fn path_append(path: &[u8], offset: u64, create: bool, data: &[u8], req: &mut [u8], write1: &mut dyn FnMut(&[u8]) -> i64) -> i64 {
    let mut done = 0usize;
    while done < data.len() || (create && done == 0 && data.is_empty()) {
        let step = (data.len() - done).min(next::PATH_IO_MAX).min(req.len().saturating_sub(next::PATH_IO_HDR_LEN + path.len()));
        let first = done == 0 && create;
        let flags = if first { next::PATH_W_TRUNC | next::PATH_W_MKDIRS } else { 0 };
        let at = if first { 0 } else { offset + done as u64 };
        let Some(n) = path_req(path, flags, at, &data[done..done + step], req) else { return una_abi::EINVAL };
        let r = write1(&req[..n]);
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

/// Write `data` at `offset` (= the current size: an append), creating the file (and, on PATH, its parent
/// directories) when `create`. Bytes written or -errno. With `create` on PATH the first call is CREATE-OR-TRUNCATE: a
/// refusal of any later call leaves the file cut (READSIDE SR10244: until the safe replace lands, a caller that rewrites
/// a whole file this way reports a refusal as "the file may be cut", never as "kept").
pub fn append(f: Files, path: &[u8], offset: u64, create: bool, data: &[u8], req: &mut [u8]) -> i64 {
    match f {
        Files::Path => path_append(path, offset, create, data, req, &mut |q: &[u8]| path_write1(q, q.len())),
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

/// Does the file exist? `Ok(false)` only for `-ENOENT`; any other refusal is `Err` — a read error is never "absent".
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
    //! BUSYJOIN (LEDGER SR10237): what is caller-only here — the errno map, which verbs ring 3 retries, the wipe. The
    //! rules themselves are tested in wholefile_core.
    use super::*;
    use core::cell::Cell;
    use una_abi::{E2BIG, EAGAIN, EIO, ENOENT};

    struct Clock<'a> {
        t: &'a Cell<u64>,
        pauses: Cell<u32>,
    }

    impl Pace for Clock<'_> {
        fn now_ms(&self) -> Option<u64> {
            Some(self.t.get())
        }
        fn pause(&self) {
            self.pauses.set(self.pauses.get() + 1);
            self.t.set(self.t.get() + BUSY_PAUSE_MS);
        }
    }

    fn src<'a>(f: &'a [u8], busy: &'a Cell<u32>, asks: &'a Cell<u32>) -> wf::FnRead<impl FnMut(u64, &mut [u8]) -> Result<usize, i64> + 'a> {
        wf::FnRead(move |off: u64, out: &mut [u8]| {
            asks.set(asks.get() + 1);
            if busy.get() > 0 {
                busy.set(busy.get() - 1);
                return Err(EAGAIN);
            }
            let off = (off as usize).min(f.len());
            let n = out.len().min(f.len() - off);
            out[..n].copy_from_slice(&f[off..off + n]);
            Ok(n)
        })
    }

    #[test]
    fn a_kernel_retried_verb_is_asked_once() {
        // SYS_PATH_READ's shape: -EAGAIN means the kernel spent its budget; the reader must not ask again
        let f = alloc::vec![7u8; 100];
        let (busy, asks) = (Cell::new(1), Cell::new(0));
        assert_eq!(read_whole_from(&mut src(&f, &busy, &asks), 1 << 20, None), Err(EAGAIN));
        assert_eq!(asks.get(), 1);
    }

    #[test]
    fn a_verb_the_kernel_does_not_retry_is_retried_on_ring_threes_budget() {
        let f = alloc::vec![7u8; 100];
        let t = Cell::new(0);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        let (busy, asks) = (Cell::new(3), Cell::new(0));
        let mut r = Retried { src: src(&f, &busy, &asks), pace: &c };
        assert_eq!(read_whole_from(&mut r, 1 << 20, None).unwrap(), f);
        assert_eq!(c.pauses.get(), 3);
        // persistent: ends at wholefile_core::RING3_BUSY_BUDGET of wall clock, the -EAGAIN the answer
        let t = Cell::new(0);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        let (busy, asks) = (Cell::new(u32::MAX), Cell::new(0));
        let mut r = Retried { src: src(&f, &busy, &asks), pace: &c };
        assert_eq!(read_whole_from(&mut r, 1 << 20, None), Err(EAGAIN));
        assert_eq!(t.get(), wf::RING3_BUSY_BUDGET.ms);
        assert_eq!(retried(&c, || 5), 5);
    }

    #[test]
    fn refusals_in_ring_threes_errno_numbers() {
        assert_eq!(map(wf::Refusal::TooBig { size: 9, max: 8 }), E2BIG);
        assert_eq!(map(wf::Refusal::Short { got: 1, size: 2 }), EIO);
        assert_eq!(map(wf::Refusal::Long { at: 0, asked: 1, got: 2 }), EIO);
        assert_eq!(map(wf::Refusal::NoMemory { size: 1 }), una_abi::ENOMEM);
        assert_eq!(map(wf::Refusal::Failed { at: 0, err: ENOENT }), ENOENT);
        assert_eq!(map(wf::Refusal::Failed { at: 5, err: ENOENT }), EIO); // gone mid-read is not "absent"
        assert_eq!(map(wf::Refusal::Failed { at: 5, err: EAGAIN }), EAGAIN);
    }

    /// READSIDEFIX (SR10249, F5b): a model volume that applies a SYS_PATH_WRITE request (TRUNC / offset write).
    fn apply(file: &mut alloc::vec::Vec<u8>, q: &[u8]) -> i64 {
        let plen = u16::from_le_bytes([q[0], q[1]]) as usize;
        let flags = u16::from_le_bytes([q[2], q[3]]);
        let mut o = [0u8; 8];
        o.copy_from_slice(&q[8..16]);
        let off = u64::from_le_bytes(o) as usize;
        let data = &q[next::PATH_IO_HDR_LEN + plen..];
        if flags & next::PATH_W_TRUNC != 0 {
            file.clear();
        }
        if file.len() < off + data.len() {
            file.resize(off + data.len(), 0);
        }
        file[off..off + data.len()].copy_from_slice(data);
        data.len() as i64
    }

    #[test]
    fn a_replayed_path_write_is_the_same_request_and_never_duplicates() {
        let data: alloc::vec::Vec<u8> = (0..(next::PATH_IO_MAX * 2 + 100)).map(|i| i as u8).collect();
        let mut req = alloc::vec![0u8; next::PATH_IO_HDR_LEN + 64 + next::PATH_IO_MAX];
        // the reference: every request lands once
        let mut once = alloc::vec::Vec::new();
        assert_eq!(path_append(b"/h/x", 0, true, &data, &mut req, &mut |q| apply(&mut once, q)), data.len() as i64);
        assert_eq!(once, data); // the model, independent of the loop: the file is exactly the data
        // the worst case: every request LANDS and then answers -EAGAIN once; the retry layer replays it
        let mut file = alloc::vec::Vec::new();
        let mut seen: alloc::vec::Vec<alloc::vec::Vec<u8>> = alloc::vec::Vec::new();
        let t = Cell::new(0);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        let mut write1 = |q: &[u8]| {
            let mut first = true;
            retried(&c, || {
                let r = apply(&mut file, q);
                seen.push(q.to_vec());
                if core::mem::take(&mut first) { EAGAIN } else { r }
            })
        };
        assert_eq!(path_append(b"/h/x", 0, true, &data, &mut req, &mut write1), data.len() as i64);
        assert_eq!(file, once); // no byte duplicated or shifted
        for pair in seen.chunks(2) {
            assert_eq!(pair[0], pair[1]); // the replay is the identical request (same flags, same offset, same bytes)
        }
        // an append at a remembered offset, replayed, ends identical too
        let mut a = once.clone();
        let mut b = once.clone();
        let tail = b"tail bytes";
        let n = once.len() as u64;
        let _ = path_append(b"/h/x", n, false, tail, &mut req, &mut |q| apply(&mut a, q));
        let mut again = true;
        let _ = path_append(b"/h/x", n, false, tail, &mut req, &mut |q| {
            let r = apply(&mut b, q);
            if core::mem::take(&mut again) {
                let _ = apply(&mut b, q); // landed twice (the replay)
            }
            r
        });
        assert_eq!(a, b);
        let mut want = once.clone();
        want.extend_from_slice(tail);
        assert_eq!(a, want);
    }

    #[test]
    fn a_refused_read_leaves_no_bytes_behind() {
        let f = alloc::vec![0xA5u8; 50_000];
        let mut inner = wf::FnRead(|off: u64, out: &mut [u8]| {
            if off >= 40_000 {
                return Err(EIO);
            }
            let n = out.len().min(f.len() - off as usize);
            out[..n].copy_from_slice(&f[off as usize..off as usize + n]);
            Ok(n)
        });
        let mut out = alloc::vec![0u8; 60_000];
        assert_eq!(read_whole_into_from(&mut inner, &mut out, None), Err(EIO));
        assert!(out.iter().all(|&b| b == 0));
    }

}
