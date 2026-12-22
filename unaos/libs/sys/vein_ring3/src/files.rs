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

use crate::sys::{now_ms, sleep_ms, sys};
use una_abi::{EAGAIN, ENOENT, ENOSYS, ENOTDIR, O_CREAT, SYS_CLOSE, SYS_OPEN, SYS_READ, SYS_SEEK, SYS_WRITE};

/// BLKBUSY (SR10274): how long a call answered -EAGAIN (the storage device stayed busy past the kernel's own wait;
/// nothing was written) is re-tried: 20 ms apart, for 2 s of `SYS_GETINFO` time (`now_ms`, through the per-arch
/// `GETINFO_TICK_HZ`), with a 100-try backstop. On QEMU raspi4b the ticks are frozen and `SYS_SLEEP_MS` is a yield, so
/// only the backstop bounds it there and the retry is nearly instant (stated in SR10274).
const BUSY_RETRY_MS: u64 = 2000;
const BUSY_RETRY_SLEEP_MS: u64 = 20;
const BUSY_RETRY_MAX: u32 = 100;

/// BLKBUSY: `call` again while it answers -EAGAIN, within the bound above; the last answer.
fn retry_busy(mut call: impl FnMut() -> i64) -> i64 {
    let t0 = now_ms();
    let mut r = call();
    let mut n = 0u32;
    while r == EAGAIN && n < BUSY_RETRY_MAX && now_ms().saturating_sub(t0) < BUSY_RETRY_MS {
        sleep_ms(BUSY_RETRY_SLEEP_MS);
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
    let mut req = [0u8; next::PATH_IO_HDR_LEN + next::PATH_IO_PATH_MAX];
    let Some(n) = path_req(path, 0, offset, &[], &mut req) else { return una_abi::EINVAL };
    let cap = out.len().min(next::PATH_IO_MAX);
    retry_busy(|| sys(next::SYS_PATH_READ, req.as_ptr() as u64, n as u64, out.as_mut_ptr() as u64, cap as u64))
}

/// Read a whole file (or its first `out.len()` bytes from `offset`) through `f`: bytes read or -errno. A refusal part way
/// is the refusal, never a shorter file (SR10299).
/// `path` is absolute for [`Files::Path`], home-relative for [`Files::Open`].
pub fn read(f: Files, path: &[u8], offset: u64, out: &mut [u8]) -> i64 {
    match f {
        Files::Path => {
            let mut got = 0usize;
            while got < out.len() {
                let r = path_read(path, offset + got as u64, &mut out[got..]);
                if r < 0 {
                    return r; // BLKBUSY (SR10274): an errno after some bytes is the errno, never a short count reported as success
                }
                if r == 0 {
                    break;
                }
                got += r as usize;
            }
            got as i64
        }
        Files::Open => {
            let h = sys(SYS_OPEN, path.as_ptr() as u64, path.len() as u64, 0, 0);
            if h < 0 {
                return h;
            }
            if offset > 0 {
                let s = sys(SYS_SEEK, h as u64, offset, 0, 0);
                if s < 0 {
                    sys(SYS_CLOSE, h as u64, 0, 0, 0);
                    return s;
                }
            }
            let mut got = 0usize;
            while got < out.len() {
                let k = retry_busy(|| sys(SYS_READ, h as u64, out[got..].as_mut_ptr() as u64, (out.len() - got) as u64, 0));
                if k < 0 {
                    sys(SYS_CLOSE, h as u64, 0, 0, 0);
                    return k; // BLKBUSY (SR10274): the errno, never the bytes so far as success
                }
                if k == 0 {
                    break;
                }
                got += k as usize;
            }
            sys(SYS_CLOSE, h as u64, 0, 0, 0);
            got as i64
        }
        Files::None(e) => e,
    }
}

/// The size of a file: read it through to the end in `scratch`-sized steps (neither surface has a
/// stat for a relative path). -errno if absent.
pub fn size(f: Files, path: &[u8], scratch: &mut [u8]) -> i64 {
    let mut off = 0u64;
    loop {
        let r = read(f, path, off, scratch);
        if r < 0 {
            return r; // BLKBUSY (SR10274): an errno part-way is the errno, never a short size
        }
        off += r as u64;
        if (r as usize) < scratch.len() {
            return off as i64;
        }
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
                let r = retry_busy(|| sys(next::SYS_PATH_WRITE, req.as_ptr() as u64, n as u64, 0, 0)); // BLKBUSY (SR10274): a refused TRUNC mutated nothing (the swap kept the old file); a refused later chunk reuses the clusters it linked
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

/// Is there no such file? `Ok(true)` only when the volume said ENOENT; a refusal (a busy disk) is `Err`, and nothing may
/// be created over that name (SR10299).
pub fn absent(f: Files, path: &[u8]) -> Result<bool, i64> {
    let mut one = [0u8; 1];
    match read(f, path, 0, &mut one) {
        r if r == ENOENT => Ok(true),
        r if r < 0 => Err(r),
        _ => Ok(false),
    }
}

/// Does the file exist? BLKBUSY (SR10274): only ENOENT / ENOTDIR (and no file surface) answer false, so a device that stayed
/// busy (-EAGAIN after the retry) is never read as an absent file.
pub fn exists(f: Files, path: &[u8]) -> bool {
    if matches!(f, Files::None(_)) {
        return false;
    }
    let mut one = [0u8; 1];
    let r = read(f, path, 0, &mut one);
    r >= 0 || (r != ENOENT && r != ENOTDIR)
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
