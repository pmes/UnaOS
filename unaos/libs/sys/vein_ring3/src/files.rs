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
//! an error, oversize, the stat floor — live in ONE place, `wholefile_core`
//! (unaos/libs/fs/wholefile_core), the crate the kernel's mount table links too; this module keeps only the syscalls,
//! ring 3's errno numbers, its one -EAGAIN policy ([`BUSY_RETRY_MS`]), and the wipe. A whole-file SAVE is still each app's
//! create-or-truncate call plus appends ([`append`] with `create`): a refusal after the first call leaves the file cut,
//! and every caller says so; the safe replace is a later step (the SAFE-SAVE plan, S5/S7).

use crate::sys::{now_ms, sleep_ms, sys};
use alloc::vec::Vec;
use una_abi::{EAGAIN, ENOENT, ENOSYS, O_CREAT, SYS_CLOSE, SYS_OPEN, SYS_READ, SYS_SEEK, SYS_WRITE};
use wholefile_core as wf;

/// BLKBUSY (SR10274), READSIDE9 (SR10256): THE ring-3 policy for -EAGAIN (the storage device stayed busy; nothing was written),
/// the only one: the call again 20 ms apart until 2 s of `SYS_GETINFO` time have passed SINCE ITS FIRST ASK, with a 100-try
/// backstop. The clock starts before the first ask, so a call the kernel already waited on for that long (x86's park, ~6 s) is
/// not asked again: there is one sleeping wait on the road, the kernel's or this one. This one serves the calls the kernel
/// answers at once (SYS_STAT, the handle verbs, a UnaFS root, aarch64 writes: PARK-ARM). On QEMU raspi4b the ticks are frozen
/// and `SYS_SLEEP_MS` is a yield, so only the backstop bounds it there and the retry is nearly instant (stated in SR10274).
pub const BUSY_RETRY_MS: u64 = 2000;
pub const BUSY_RETRY_SLEEP_MS: u64 = 20;
pub const BUSY_RETRY_MAX: u32 = 100;

/// The clock and the pause of [`retry_busy`] (a fake on the host).
trait Pace {
    fn now_ms(&self) -> u64;
    fn sleep_ms(&self, ms: u64);
}

/// SYS_GETINFO's ticks and SYS_SLEEP_MS.
struct SysPace;

impl Pace for SysPace {
    fn now_ms(&self) -> u64 {
        now_ms()
    }
    fn sleep_ms(&self, ms: u64) {
        sleep_ms(ms)
    }
}

/// `call` again while it answers -EAGAIN, within the bound above; the last answer. Only for a call that is safe to repeat
/// identically (never a rename: one that landed and answered busy would be asked into `-ENOENT`).
fn retry_busy(call: impl FnMut() -> i64) -> i64 {
    retry_busy_on(&SysPace, call)
}

fn retry_busy_on<P: Pace>(p: &P, mut call: impl FnMut() -> i64) -> i64 {
    let t0 = p.now_ms();
    let mut r = call();
    let mut n = 0u32;
    while r == EAGAIN && n < BUSY_RETRY_MAX && p.now_ms().saturating_sub(t0) < BUSY_RETRY_MS {
        p.sleep_ms(BUSY_RETRY_SLEEP_MS);
        r = call();
        n += 1;
    }
    r
}

/// BLKBUSY: the words a person reads after a failed file call's code (`history: append failed (-11, the disk stayed busy)`);
/// empty when there are none to add.
pub fn why(code: i64) -> &'static [u8] {
    match code {
        EAGAIN => b"the disk stayed busy",
        una_abi::EIO => b"the disk reported an error",
        _ => b"",
    }
}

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
    let mut ask = || sys(next::SYS_PATH_READ, req.as_ptr() as u64, n as u64, out.as_mut_ptr() as u64, cap as u64);
    // aarch64 (PARK-ARM): the kernel's VFS wait has always run on this verb, so its -EAGAIN is final: asked once.
    if cfg!(target_arch = "aarch64") { ask() } else { retry_busy(ask) }
}

// ---- BUSYAPPS (SR10236) + BUSYJOIN (SR10237): the ONE ring-3 reader, standing on wholefile_core ---------------------
//
// Every UnaOS app reads a file through the functions below; no app keeps a read loop of its own. The RULES are
// wholefile_core's (one crate for both rings): a zero read is the only end of a file; a whole-file read is the whole file
// or an error; over the caller's bound is `-E2BIG`; on the PATH surface a file shorter than its SYS_STAT size is `-EIO`;
// a busy answer has ONE sleeping wait on its road (`retry_busy` above says which side has it).
//
// What stays HERE, each caller-only:
// * the syscalls (SYS_PATH_READ / SYS_PATH_WRITE / SYS_STAT / the handle verbs) and ring 3's errno numbers (`map`);
// * the -EAGAIN policy ([`retry_busy`]) and which calls it covers: every one here but a rename;
// * the surface choice (SYS_PATH_READ first, the handle verbs only on `-ENOSYS`, the stat hint only on PATH: on aarch64
//   without `selfdiag` two different files can stand behind one name);
// * `wipe` (a volatile zero needs `unsafe`, which wholefile_core forbids).

/// SYS_PATH_READ on an absolute path (`flags` 0, or `PATH_R_LIST` for a listing).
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
        let k = retry_busy(|| {
            if self.pos != Some(off) {
                let s = sys(SYS_SEEK, self.h as u64, off, 0, 0);
                if s < 0 {
                    self.pos = None;
                    return s;
                }
            }
            let k = sys(SYS_READ, self.h as u64, out.as_mut_ptr() as u64, out.len() as u64, 0);
            self.pos = if k < 0 { None } else { Some(off + k as u64) };
            k
        });
        if k < 0 { Err(k) } else { Ok(k as usize) }
    }
}

/// The handle surface.
fn open_src(path: &[u8]) -> Result<Handle, i64> {
    let h = retry_busy(|| sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, 0, 0));
    if h < 0 {
        return Err(h);
    }
    Ok(Handle { h, pos: Some(0) })
}

fn close(s: Handle) {
    sys(SYS_CLOSE, s.h as u64, 0, 0, 0);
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

/// `SYS_STAT(path)` (absolute). The kernel answers a busy device at once on this verb, so [`retry_busy`] is its one wait.
pub fn stat(path: &[u8]) -> Result<Stat, i64> {
    let mut st = [0u8; una_abi::USER_STAT_LEN];
    let r = retry_busy(|| sys(una_abi::SYS_STAT, path.as_ptr() as u64, path.len() as u64, st.as_mut_ptr() as u64, 0));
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
    let mut h = open_src(path)?;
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
        let mut h = open_src(path)?;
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

/// One SYS_PATH_READ at `offset`: bytes read (0 = EOF) or -errno, for a caller with its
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
            let mut h = match open_src(path) {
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
            let mut h = match open_src(path) {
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
/// the kernel never repeats a write; repeating the identical request is safe). READSIDE10 (SR10256): THE one road to
/// SYS_PATH_WRITE for every ring-3 program. Two requests are not plain repeats: a rename is asked once (one that landed and
/// answered busy would be asked into `-ENOENT`), and an unlink that finds nothing AFTER a busy answer has landed (0).
pub fn path_write1(req: &[u8], n: usize) -> i64 {
    write1_on(req, |f| retry_busy(f), &mut || sys(next::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, 0, 0))
}

fn write1_on(req: &[u8], retry: impl FnOnce(&mut dyn FnMut() -> i64) -> i64, call: &mut dyn FnMut() -> i64) -> i64 {
    let flags = if req.len() >= 4 { u16::from_le_bytes([req[2], req[3]]) } else { 0 };
    if flags & una_abi::PATH_W_RENAME != 0 {
        return call();
    }
    let mut asks = 0u32;
    let r = retry(&mut || {
        asks += 1;
        call()
    });
    if r == ENOENT && asks > 1 && flags & una_abi::PATH_W_UNLINK != 0 { 0 } else { r }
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
                let k = retry_busy(|| sys(SYS_WRITE, h as u64, data[done..].as_ptr() as u64, step as u64, 0)); // BLKBUSY (SR10274): an EAGAIN never advanced the file offset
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
    use una_abi::{E2BIG, EIO};

    struct Clock<'a> {
        t: &'a Cell<u64>,
        pauses: Cell<u32>,
    }

    impl Pace for Clock<'_> {
        fn now_ms(&self) -> u64 {
            self.t.get()
        }
        fn sleep_ms(&self, ms: u64) {
            self.pauses.set(self.pauses.get() + 1);
            self.t.set(self.t.get() + ms);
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
    fn the_reader_itself_never_asks_a_busy_source_again() {
        // the policy is per syscall (`retry_busy`); nothing above it adds a second one
        let f = alloc::vec![7u8; 100];
        let (busy, asks) = (Cell::new(1), Cell::new(0));
        assert_eq!(read_whole_from(&mut src(&f, &busy, &asks), 1 << 20, None), Err(EAGAIN));
        assert_eq!(asks.get(), 1);
    }

    #[test]
    fn a_call_the_kernel_waited_on_is_asked_once() {
        // x86's park: the call itself took 6 s and answered -EAGAIN; the clock started before it
        let t = Cell::new(5);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        let mut asks = 0;
        assert_eq!(retry_busy_on(&c, || { asks += 1; t.set(t.get() + 6000); EAGAIN }), EAGAIN);
        assert_eq!((asks, c.pauses.get()), (1, 0));
    }

    #[test]
    fn a_call_refused_at_once_is_asked_for_two_seconds() {
        let t = Cell::new(0);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        let mut left = 3;
        assert_eq!(retry_busy_on(&c, || if left > 0 { left -= 1; EAGAIN } else { 7 }), 7);
        assert_eq!((c.pauses.get(), t.get()), (3, 60));
        let t = Cell::new(0);
        let c = Clock { t: &t, pauses: Cell::new(0) };
        assert_eq!(retry_busy_on(&c, || EAGAIN), EAGAIN);
        assert_eq!(t.get(), BUSY_RETRY_MS);
        assert_eq!(retry_busy_on(&c, || EIO), EIO); // any other answer stands
    }

    #[test]
    fn a_rename_is_asked_once_and_a_landed_unlink_is_done() {
        // The kernel's side: busy first, then what a request that HAD landed finds.
        let run = |flags: u16| {
            let mut req = [0u8; 16];
            req[2..4].copy_from_slice(&flags.to_le_bytes());
            let t = Cell::new(0);
            let c = Clock { t: &t, pauses: Cell::new(0) };
            let mut asks = 0;
            let r = write1_on(&req, |f| retry_busy_on(&c, f), &mut || { asks += 1; if asks == 1 { EAGAIN } else { ENOENT } });
            (r, asks)
        };
        assert_eq!(run(una_abi::PATH_W_RENAME), (EAGAIN, 1));
        assert_eq!(run(una_abi::PATH_W_UNLINK), (0, 2));
        assert_eq!(run(una_abi::PATH_W_TRUNC), (ENOENT, 2));
    }

    #[test]
    fn a_frozen_clock_ends_at_the_try_cap() {
        struct Frozen(Cell<u32>);
        impl Pace for Frozen {
            fn now_ms(&self) -> u64 {
                9
            }
            fn sleep_ms(&self, _: u64) {
                self.0.set(self.0.get() + 1);
            }
        }
        let c = Frozen(Cell::new(0));
        assert_eq!(retry_busy_on(&c, || EAGAIN), EAGAIN);
        assert_eq!(c.0.get(), BUSY_RETRY_MAX);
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
            retry_busy_on(&c, || {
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

// ---- VUGF2 S1: the whole-file save as ONE kernel call (PATH_W_REPLACE), its answer, and the whole-file read ----
// The save is one `SYS_PATH_WRITE` with `una_abi::PATH_W_REPLACE`: the request carries the path only, the body is the
// call's 3rd and 4th arguments. No `.new`, no read-back, no adopt, no probing in ring 3 (VUGF2 DESIGN §R3.1, §C-ABI).
// The answer is decoded against the final encoding in una-abi; until the kernel serves the flag (K1) every save
// answers -EINVAL, which [`save_sentence`] names as "cannot save yet".

/// The kernel's path rule (`selfdiag::path_ok`, kernel selfdiag.rs:55): absolute, at most `PATH_IO_PATH_MAX` bytes,
/// not `/` alone, no empty, `.` or `..` component. A path that fails it is never sent, so an `-EINVAL` that comes back
/// from [`replace`] means the kernel has no `PATH_W_REPLACE`.
pub fn path_ok(p: &[u8]) -> bool {
    if p.first() != Some(&b'/') || p.len() > una_abi::PATH_IO_PATH_MAX || p.len() < 2 {
        return false;
    }
    core::str::from_utf8(p).is_ok() && p[1..].split(|&b| b == b'/').all(|c| !c.is_empty() && c != b"." && c != b"..")
}

/// What one [`replace`] answered, decoded against una-abi's PATHREPLACE encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Save {
    /// Saved. `plain`: bit 0, the volume keeps no versions (FAT); `dropped`: bits 1.., the oldest kept versions
    /// removed to make room.
    Saved { plain: bool, dropped: u64 },
    /// `PATH_REPLACE_IN_DOUBT`: the file may hold the old contents or the new.
    InDoubt,
    /// The path fails [`path_ok`]: nothing was sent.
    BadName,
    /// Any other negative answer: not saved, the file unchanged.
    Errno(i64),
}

impl Save {
    /// The kernel's answer `r` read by the una-abi encoding.
    pub fn decode(r: i64) -> Save {
        if r >= 0 {
            Save::Saved { plain: r & una_abi::PATH_REPLACE_PLAIN != 0, dropped: (r >> 1) as u64 }
        } else if r == una_abi::PATH_REPLACE_IN_DOUBT {
            Save::InDoubt
        } else {
            Save::Errno(r)
        }
    }
}

/// Replace the whole contents of the absolute `path` with `body` in ONE `SYS_PATH_WRITE` + `PATH_W_REPLACE`.
/// `Files::Open` and `Files::None` have no whole-file replace: `Errno(-ENOSYS)`.
pub fn replace(f: Files, path: &[u8], body: &[u8]) -> Save {
    if f != Files::Path {
        return Save::Errno(ENOSYS);
    }
    if !path_ok(path) {
        return Save::BadName;
    }
    let mut req = [0u8; una_abi::PATH_IO_HDR_LEN + una_abi::PATH_IO_PATH_MAX];
    let Some(n) = path_req(path, una_abi::PATH_W_REPLACE, 0, &[], &mut req) else { return Save::BadName };
    Save::decode(sys(una_abi::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, body.as_ptr() as u64, body.len() as u64))
}

/// The one sentence the person reads for a save's answer: `Ok` when saved, `Err` when not (or in doubt). `name` is
/// the file's name as the face shows it. One row per answer (VUGF2 DESIGN §C-ABI's table; `-EIO` by the seat's word).
pub fn save_sentence(s: Save, name: &str) -> Result<alloc::string::String, alloc::string::String> {
    use alloc::format;
    match s {
        Save::Saved { plain: true, .. } => Ok(format!("Saved {name}. This disk keeps no earlier versions.")),
        Save::Saved { plain: false, dropped: 0 } => Ok(format!("Saved {name}.")),
        Save::Saved { plain: false, dropped: n } => Ok(format!("Saved {name}. The oldest {n} kept versions were removed to make room.")),
        Save::InDoubt => Err(format!("{name} may or may not be on the disk. Save again when the disk is back.")),
        Save::BadName => Err(format!("Not saved: {name} is not a valid file name.")),
        Save::Errno(e) => Err(match e {
            una_abi::ENOMEM => format!("Not saved: not enough memory for this save. {name} is unchanged."),
            una_abi::ENOSPC => format!("Not saved: the disk is full. {name} is unchanged."),
            una_abi::EACCES => format!("Not saved: you may not change {name}. It is unchanged."),
            una_abi::EISDIR => format!("Not saved: {name} is a folder."),
            una_abi::EBUSY => format!("Not saved: another save is in progress. {name} is unchanged."),
            una_abi::EIO => format!("{name} could not be written. It is unchanged."),
            una_abi::EINVAL => format!("This system cannot save yet. {name} is unchanged."),
            una_abi::ENOSYS => format!("This system cannot save files from apps. {name} is unchanged."),
            e => format!("Not saved (error {e}). {name} is unchanged."),
        }),
    }
}

/// `SYS_STAT` of an absolute path: (kind, size) — kind 0 a file, 1 a directory — or -errno.
pub fn stat(path: &[u8]) -> Result<(u32, u64), i64> {
    let mut out = [0u8; una_abi::USER_STAT_LEN];
    let r = sys(una_abi::SYS_STAT, path.as_ptr() as u64, path.len() as u64, out.as_mut_ptr() as u64, 0);
    if r < 0 {
        return Err(r);
    }
    let kind = u32::from_le_bytes([out[0], out[1], out[2], out[3]]);
    let mut s8 = [0u8; 8];
    s8.copy_from_slice(&out[8..16]);
    Ok((kind, u64::from_le_bytes(s8)))
}

/// Unlink an absolute path (`PATH_W_UNLINK`, as the caller): 0 or -errno.
pub fn unlink(path: &[u8]) -> i64 {
    let mut req = [0u8; una_abi::PATH_IO_HDR_LEN + una_abi::PATH_IO_PATH_MAX];
    let Some(n) = path_req(path, una_abi::PATH_W_UNLINK, 0, &[], &mut req) else { return una_abi::EINVAL };
    sys(una_abi::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, 0, 0)
}

/// A whole file on the PATH surface, sized once: `SYS_STAT`, ONE `try_reserve_exact(size)` (a refusal is `-ENOMEM`,
/// nothing allocated), then reads to the size. A directory is `-EISDIR`; a read that returns fewer bytes than the stat
/// gave is `-EIO` (VUGF2 review condition 5: a short read is never a whole file), never a truncated `Ok`.
pub fn read_whole(f: Files, path: &[u8]) -> Result<alloc::vec::Vec<u8>, i64> {
    if f != Files::Path {
        return Err(ENOSYS);
    }
    let (kind, size) = stat(path)?;
    if kind == 1 {
        return Err(una_abi::EISDIR);
    }
    let size = usize::try_from(size).map_err(|_| una_abi::ENOMEM)?;
    let mut v = alloc::vec::Vec::new();
    v.try_reserve_exact(size).map_err(|_| una_abi::ENOMEM)?;
    v.resize(size, 0);
    let r = read(f, path, 0, &mut v);
    whole(r, size)?;
    Ok(v)
}

/// `read_whole`'s answer for one read of a `size`-byte file that returned `r`: the errno, `-EIO` short, else `Ok`.
fn whole(r: i64, size: usize) -> Result<(), i64> {
    if r < 0 {
        return Err(r);
    }
    if r as u64 != size as u64 {
        return Err(una_abi::EIO);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_rule_is_the_kernels() {
        for ok in [&b"/a"[..], b"/home/u/x.vug", b"/a/b.c/d"] {
            assert!(path_ok(ok), "{:?}", core::str::from_utf8(ok));
        }
        for bad in [&b""[..], b"/", b"a/b", b"/a//b", b"/a/./b", b"/a/../b", b"/a/", &[b'/', 0xFF][..]] {
            assert!(!path_ok(bad), "{:?}", bad);
        }
        let long = [b'/'].iter().chain([b'a'; 255].iter()).copied().collect::<alloc::vec::Vec<u8>>();
        assert_eq!(long.len(), 256);
        assert!(!path_ok(&long));
        assert!(path_ok(&long[..255]));
    }

    #[test]
    fn answers_decode_by_the_encoding() {
        assert_eq!(Save::decode(0), Save::Saved { plain: false, dropped: 0 });
        assert_eq!(Save::decode(una_abi::PATH_REPLACE_PLAIN), Save::Saved { plain: true, dropped: 0 });
        assert_eq!(Save::decode(3 << 1), Save::Saved { plain: false, dropped: 3 });
        assert_eq!(Save::decode(una_abi::PATH_REPLACE_IN_DOUBT), Save::InDoubt);
        assert_eq!(Save::decode(una_abi::EINVAL), Save::Errno(una_abi::EINVAL));
    }

    #[test]
    fn one_sentence_per_answer() {
        let n = "part.vug";
        assert_eq!(save_sentence(Save::decode(0), n), Ok("Saved part.vug.".into()));
        assert_eq!(save_sentence(Save::decode(1), n), Ok("Saved part.vug. This disk keeps no earlier versions.".into()));
        assert_eq!(save_sentence(Save::decode(4), n), Ok("Saved part.vug. The oldest 2 kept versions were removed to make room.".into()));
        assert_eq!(save_sentence(Save::InDoubt, n), Err("part.vug may or may not be on the disk. Save again when the disk is back.".into()));
        assert_eq!(save_sentence(Save::BadName, n), Err("Not saved: part.vug is not a valid file name.".into()));
        assert_eq!(save_sentence(Save::Errno(una_abi::EINVAL), n), Err("This system cannot save yet. part.vug is unchanged.".into()));
        assert_eq!(save_sentence(Save::Errno(una_abi::ENOSYS), n), Err("This system cannot save files from apps. part.vug is unchanged.".into()));
        assert_eq!(save_sentence(Save::Errno(una_abi::EIO), n), Err("part.vug could not be written. It is unchanged.".into()));
        assert_eq!(save_sentence(Save::Errno(-7), n), Err("Not saved (error -7). part.vug is unchanged.".into()));
        // every named errno has its own sentence, none falls to the catch-all
        for e in [una_abi::ENOMEM, una_abi::ENOSPC, una_abi::EACCES, una_abi::EISDIR, una_abi::EBUSY, una_abi::EIO, una_abi::EINVAL, una_abi::ENOSYS] {
            assert!(!save_sentence(Save::Errno(e), n).unwrap_err().contains("(error"), "{e}");
        }
    }

    #[test]
    fn a_short_read_is_eio_never_a_cut_file() {
        assert_eq!(whole(10, 10), Ok(()));
        assert_eq!(whole(0, 0), Ok(()));
        assert_eq!(whole(9, 10), Err(una_abi::EIO));
        assert_eq!(whole(0, 10), Err(una_abi::EIO));
        assert_eq!(whole(11, 10), Err(una_abi::EIO));
        assert_eq!(whole(una_abi::EACCES, 10), Err(una_abi::EACCES));
    }

    #[test]
    fn no_surface_is_enosys_and_a_bad_name_is_never_sent() {
        assert_eq!(replace(Files::Open, b"/a", b"x"), Save::Errno(ENOSYS));
        assert_eq!(replace(Files::None(-2), b"/a", b"x"), Save::Errno(ENOSYS));
        assert_eq!(replace(Files::Path, b"rel/a", b"x"), Save::BadName);
    }
}
