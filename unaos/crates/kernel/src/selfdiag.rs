// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fulfiller
//!
//! SELFDIAG (rmbp-ledger B324, R82) — the kernel half of the smart installer's diagnosis program
//! (`APPS/DIAG.ELF`, crates/user-diag). Two things live here, neither a second implementation of the
//! diagnosis: that is `diag_core`, which this file and the program both link.
//!
//! * [`path_fulfil`] — `SYS_PATH_READ` (59) / `SYS_PATH_WRITE` (60): whole-path file I/O for ring 3, the
//!   kernel FULFILLING the volume's verbs over the VFS (the ATTRSURF pattern: one request buffer, the path
//!   resolved in the live namespace, the caller's principal). Layout in una-abi's SELFDIAG block. The
//!   diagnosis program reads `/var/log/boot.<n>.witness` and the selfhost tree and writes its record and
//!   the patched tree through these two numbers.
//! * [`principal_for`] — the installer's grant, PATH-scoped: the selfhost tree (`/SRC/`, `/boot/SRC/`), the
//!   system table (`/system/`, `/boot/system/`) and the diagnosis records (`/var/log/diag.*`) are read and
//!   written with the kernel's authority (the tree is root-owned by DIRNS rule; FAT's volume principal is
//!   the kernel). Every other path runs under the caller's principal. Program-scoped identity (only the
//!   installer may write the tree) is OWED (Holocron).
//! * [`selftest`] — `tests selfdiag`: the WHOLE pipe in the kernel over the VFS with the Echo fixture and
//!   no network — witness text → FAIL select → owner → prompt → Echo answer → parse → locate (fuzz) →
//!   stream-apply to `<file>~dgn` → copy back → verify bytes → record → the next boot's verdict.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::fs::vfs::{MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL};
use diag_core::apply::{self, ReadAt, Span};
use diag_core::{diff, fixture, owners, prompt, record, witness, Out};

/// Lines of an owner's section on each side of the site.
pub const SECTION_RADIUS: u32 = 40;

fn errno(e: &VfsError) -> i64 {
    crate::fs::attrsys::errno_of(e)
}

/// Whether `p` is `root` or lies under it.
fn under(p: &str, root: &str) -> bool {
    p == root || (p.len() > root.len() && p.starts_with(root) && p.as_bytes()[root.len()] == b'/')
}

/// The principal a path-I/O request runs under (the installer's path-scoped grant, see the module note).
pub fn principal_for<'a>(path: &str, caller: &'a str) -> &'a str {
    let granted = under(path, "/SRC")
        || under(path, "/boot/SRC")
        || under(path, "/system")
        || under(path, "/boot/system")
        || (path.starts_with("/var/log/diag.") && !path[1..].contains("/.."));
    if granted { KERNEL_PRINCIPAL } else { caller }
}

/// A path the surface accepts: absolute, 1..=PATH_IO_PATH_MAX bytes, no empty/`.`/`..` component.
pub fn path_ok(p: &str) -> bool {
    if !p.starts_with('/') || p.len() > una_abi::PATH_IO_PATH_MAX || p.len() < 2 {
        return false;
    }
    p[1..].split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Create every missing parent directory of `p`.
pub(crate) fn mkdirs(mt: &MountTable, p: &str, who: &str) -> Result<(), VfsError> {
    let mut i = 1;
    while let Some(k) = p[i..].find('/') {
        let d = &p[..i + k];
        match mt.stat(d) {
            Ok(st) if st.kind == NodeKind::Dir => {}
            Ok(_) => return Err(VfsError::NotADirectory),
            Err(_) => {
                mt.create(d, NodeKind::Dir, who)?;
            }
        }
        i += k + 1;
    }
    Ok(())
}

/// `SYS_PATH_READ` / `SYS_PATH_WRITE` over the VFS. `inb` is the whole request; `cap` the read ceiling.
/// Returns `(bytes to copy out, return value)` or `-errno`.
pub fn path_fulfil(nr: u64, inb: &[u8], caller: &str, cap: usize) -> Result<(Vec<u8>, i64), i64> {
    let h = una_abi::PATH_IO_HDR_LEN;
    if inb.len() < h {
        return Err(una_abi::EINVAL);
    }
    let plen = u16::from_le_bytes([inb[0], inb[1]]) as usize;
    let flags = u16::from_le_bytes([inb[2], inb[3]]);
    let rsv = u32::from_le_bytes([inb[4], inb[5], inb[6], inb[7]]);
    let mut o8 = [0u8; 8];
    o8.copy_from_slice(&inb[8..16]);
    let off = u64::from_le_bytes(o8);
    if rsv != 0 || plen == 0 || inb.len() < h + plen {
        return Err(una_abi::EINVAL);
    }
    let path = core::str::from_utf8(&inb[h..h + plen]).map_err(|_| una_abi::EINVAL)?;
    if !path_ok(path) && !(path == "/" && nr == una_abi::SYS_PATH_READ && flags & una_abi::PATH_R_LIST != 0) {
        return Err(una_abi::EINVAL); // RING3EXEC (B521): `/` itself is a path only for a listing (`ls /`)
    }
    let data = &inb[h + plen..];
    let who = principal_for(path, caller);
    if nr == una_abi::SYS_PATH_READ && flags == 0 && data.is_empty() && who == KERNEL_PRINCIPAL {
        if let Some(b) = crate::video::text::resident_read(path, off, cap) {
            let k = b.len() as i64;
            return Ok((b, k)); // LUMENFAST (B507): a face the kernel holds, from that copy — no mount table, no volume walk
        }
    }
    if nr == una_abi::SYS_PATH_WRITE {
        crate::video::text::resident_forget(path); // LUMENFAST (B507): the file changes; the resident copy no longer stands for it
    }
    #[cfg(feature = "sonde")] if nr == una_abi::SYS_PATH_READ && path == crate::sonde::DEPTH0_PATH { return crate::sonde::depth0_read(off, cap); } let mt = crate::shell::vfs_mount_table(); // SONDE2 (SR105): the published depth frame, read by name before any volume walk
    if nr == una_abi::SYS_PATH_READ {
        if !data.is_empty() {
            return Err(una_abi::EINVAL);
        }
        if flags & una_abi::PATH_R_LIST != 0 {
            return list_dir(&mt, path, caller, off, cap); // HOLOCRON2 (B355): a directory's names — RING3EXEC (B521): under the ownership ACL, as the caller
        }
        let st = if who == KERNEL_PRINCIPAL { mt.stat(path) } else { mt.open_read(path, who) }.map_err(|e| errno(&e))?;
        if st.kind == NodeKind::Dir {
            return Err(una_abi::EISDIR);
        }
        if off >= st.size || cap == 0 {
            return Ok((Vec::new(), 0));
        }
        let n = ((st.size - off) as usize).min(cap);
        let b = mt.read(path, off, n).map_err(|e| errno(&e))?;
        let k = b.len() as i64;
        return Ok((b, k));
    }
    if nr != una_abi::SYS_PATH_WRITE || data.len() > una_abi::PATH_IO_MAX {
        return Err(una_abi::EINVAL);
    }
    if flags == una_abi::PATH_W_RENAME { crate::video::text::resident_forget(core::str::from_utf8(data).unwrap_or("")); let r = crate::fs::vfs::ring3_rename(&mt, path, off, data, caller); return if r < 0 { Err(r) } else { Ok((Vec::new(), 0)) }; } if flags & !(una_abi::PATH_W_TRUNC | una_abi::PATH_W_MKDIRS | una_abi::PATH_W_UNLINK) != 0 { // RING3RENAME (B608): the rename flag, alone, AS THE CALLER (never `principal_for`'s installer grant) through the one body x86's default kernel calls too. LINE-NEUTRAL append, before this comment.
        return Err(una_abi::EINVAL);
    }
    if flags & una_abi::PATH_W_UNLINK != 0 {
        if !data.is_empty() || off != 0 {
            return Err(una_abi::EINVAL);
        }
        mt.unlink(path, who).map_err(|e| errno(&e))?;
        return Ok((Vec::new(), 0));
    }
    if flags & una_abi::PATH_W_MKDIRS != 0 {
        mkdirs(&mt, path, who).map_err(|e| errno(&e))?;
    }
    if flags & una_abi::PATH_W_TRUNC != 0 {
        if off != 0 {
            return Err(una_abi::EINVAL);
        }
        let made = match mt.stat(path) { Ok(st) if st.kind == NodeKind::Dir => return Err(una_abi::EISDIR), Ok(_) => mt.truncate(path, 0, who).map(|_| ()), Err(_) => mt.create(path, NodeKind::File, who).map(|_| ()) }; made.map_err(|e| errno(&e))?; // UNAFSPERMIT (SR10262): in place, as x86 `path_write_as` (owner/grant rows kept; no `<path>.new`)
        let w = mt.write_all_at(path, 0, data, who).map_err(|e| errno(&e))?; return Ok((Vec::new(), w as i64));
    }
    let st = mt.stat(path).map_err(|e| errno(&e))?;
    if st.kind == NodeKind::Dir {
        return Err(una_abi::EISDIR);
    }
    if off > st.size {
        return Err(una_abi::EINVAL);
    }
    let w = mt.write_all_at(path, off, data, who).map_err(|e| errno(&e))?;
    Ok((Vec::new(), w as i64))
}

// ── tests selfdiag ──────────────────────────────────────────────────────────────────────────────────

/// A VFS file as a `diag_core::apply::ReadAt` source (the program's twin reads through SYS_PATH_READ).
struct VfsSrc<'a> {
    mt: &'a MountTable,
    p: &'a str,
    size: u64,
}

impl ReadAt for VfsSrc<'_> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> Result<usize, i64> {
        if off >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let n = ((self.size - off) as usize).min(buf.len());
        let b = self.mt.read(self.p, off, n).map_err(|e| errno(&e))?;
        buf[..b.len()].copy_from_slice(&b);
        Ok(b.len())
    }
}

fn src_of<'a>(mt: &'a MountTable, p: &'a str) -> Result<VfsSrc<'a>, i64> {
    let st = mt.stat(p).map_err(|e| errno(&e))?;
    Ok(VfsSrc { mt, p, size: st.size })
}

/// Register `tests selfdiag` once.
pub fn ensure() {
    use core::sync::atomic::{AtomicBool, Ordering};
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, Ordering::AcqRel) {
        crate::tests::register("selfdiag", selftest); crate::tests::register("selfdiagtrunc", trunc_selftest); // UNAFSPERMIT (SR10262) condition 5: `tests selfdiagtrunc`
    }
}

/// `tests selfdiag`: the whole pipe with the Echo fixture (see the module note).
pub fn selftest() {
    let (bootlog, n, kept, lost, _) = crate::bootwit::state();
    let mt = crate::shell::vfs_mount_table();
    serial_println!("[selfdiag] bootlog state={} boot={} kept={} lost={} tree={}", bootlog, n, kept, lost, tree_root(&mt).as_deref().unwrap_or("none"));
    let unafs = crate::bootwit::root_is_unafs(&mt);
    let dir: &str = if unafs { "/var/tmp/selfdiag" } else { "/boot/SDFIX" }; if let Some(k) = crate::fs::vfs::home_unwritable(&mt, dir) { serial_println!(":: SELFDIAG: provider=echo dir={} bootlog={} -> SKIP reason=home-not-writable({}) ::", dir, bootlog, k); return; } // QEMUSKIP (B613): the fixture tree is written there first (`stage=mkdirs`)
    match run_fixture(&mt, dir) {
        Ok(f) => {
            serial_println!("[selfdiag] fx root={} dir={} prompt={} answer={} hunks={} next={}", if unafs { "unafs" } else { "fat" }, dir, f.prompt, f.answer, f.hunks, f.next);
            let pass = f.fails == 1 && f.patched == 1 && f.refused == 0 && f.next == "fixed";
            serial_println!(":: SELFDIAG: provider=echo fails={} patched={} asked={} refused={} next={} bootlog={} -> {} ::",
                f.fails, f.patched, f.asked, f.refused, f.next, bootlog, if pass { "PASS" } else { "FAIL" });
        }
        Err((stage, e)) => {
            serial_println!(":: SELFDIAG: provider=echo stage={} err={} dir={} bootlog={} -> FAIL ::", stage, e, dir, bootlog);
        }
    }
}

struct Fx {
    fails: usize,
    asked: usize,
    patched: usize,
    refused: usize,
    prompt: usize,
    answer: usize,
    hunks: usize,
    next: &'static str,
}

fn run_fixture(mt: &MountTable, dir: &str) -> Result<Fx, (&'static str, i64)> {
    let k = KERNEL_PRINCIPAL;
    let io = |s: &'static str| move |e: VfsError| (s, errno(&e));
    // 1. A boot's witness text with one canned FAIL among other lines.
    let wit = format!("# boot 0 witness fixture\n:: AHCI: port=0 -> PASS ::\n{}\n:: BOOT: total=1 ms ::\n", fixture::LINE);
    let fl: Vec<&str> = witness::fails(&wit).collect();
    // 2. Lay the fixture source and its owners table under the scratch tree.
    let src_path = format!("{}/{}", dir, fixture::PATH);
    mkdirs(mt, &src_path, k).map_err(io("mkdirs"))?;
    mt.put_file(&src_path, fixture::SOURCE.as_bytes(), k).map_err(io("lay"))?;
    let own_path = format!("{}/witness-owners.txt", dir);
    mt.put_file(&own_path, fixture::OWNERS.as_bytes(), k).map_err(io("lay-owners"))?;
    let table = mt.read(&own_path, 0, fixture::OWNERS.len()).map_err(io("read-owners"))?;
    let table = core::str::from_utf8(&table).map_err(|_| ("owners-utf8", 0))?;
    // 3. Prompt: each FAIL with its owner and section, read back off the volume.
    let mut pbuf = alloc::vec![0u8; 16 * 1024];
    let mut sec = alloc::vec![0u8; 8 * 1024];
    let mut scratch = alloc::vec![0u8; 4096];
    let mut o = Out::new(&mut pbuf);
    prompt::begin(&mut o, 0, fl.len(), Some(dir));
    let mut asked = 0usize;
    let mut answers: Vec<&'static str> = Vec::new();
    for (i, line) in fl.iter().enumerate() {
        let tag = witness::tag(line).unwrap_or("?");
        let owner = owners::lookup(table, tag);
        let mut section = None;
        let mut sn = 0usize;
        let mut first = 0u32;
        if let Some((p, site)) = owner {
            let fp = format!("{}/{}", dir, p);
            let mut s = src_of(mt, &fp).map_err(|e| ("section", e))?;
            first = site.saturating_sub(SECTION_RADIUS).max(1);
            let (b, _) = apply::read_lines(&mut s, first, 2 * SECTION_RADIUS + 1, &mut sec, &mut scratch).map_err(|r| ("section", r_code(r)))?;
            sn = b;
        }
        if sn > 0 {
            section = core::str::from_utf8(&sec[..sn]).ok().map(|t| (t, first));
        }
        prompt::item(&mut o, i, &prompt::Item { line, tag, owner, section }, 12 * 1024);
        // 4. The Echo provider answers the canned line.
        asked += 1;
        if let Some(a) = fixture::answer(line) {
            answers.push(a);
        }
    }
    prompt::end(&mut o);
    let plen = o.done().ok_or(("prompt-overflow", 0))?;
    let answer = *answers.first().ok_or(("echo-silent", 0))?;
    // 5. Parse, resolve every hunk of every file, then apply (stream to ~dgn, copy back, unlink).
    let patch = diff::parse(diff::extract(answer).ok_or(("no-diff", 0))?).map_err(|r| ("parse", r_code(r)))?;
    let mut spans: Vec<Vec<Span>> = Vec::new();
    for (fi, f) in patch.files().iter().enumerate() {
        let hs = patch.hunks_of(f);
        let mut sp = alloc::vec![Span::default(); hs.len()];
        let fp = format!("{}/{}", dir, f.path);
        let mut s = src_of(mt, &fp).map_err(|e| ("open", e))?;
        apply::resolve(&mut s, hs, &mut sp, &mut scratch, fi).map_err(|r| ("resolve", r_code(r)))?;
        spans.push(sp);
    }
    let mut patched = 0usize;
    for (fi, f) in patch.files().iter().enumerate() {
        let fp = format!("{}/{}", dir, f.path);
        let tmp = format!("{}~dgn", fp);
        let mut out: Vec<u8> = Vec::new();
        {
            let mut s = src_of(mt, &fp).map_err(|e| ("open", e))?;
            apply::emit(&mut s, patch.hunks_of(f), &spans[fi], &mut scratch, &mut |b| {
                out.extend_from_slice(b);
                Ok(())
            })
            .map_err(|r| ("emit", r_code(r)))?;
        }
        mt.put_file(&tmp, &out, k).map_err(io("write-dgn"))?;
        let back = mt.read(&tmp, 0, out.len()).map_err(io("read-dgn"))?;
        mt.put_file(&fp, &back, k).map_err(io("copy-back"))?;
        let _ = mt.unlink(&tmp, k);
        patched += 1;
    }
    // 6. Verify the bytes on the volume.
    let got = mt.read(&src_path, 0, fixture::PATCHED.len() + 64).map_err(io("verify"))?;
    if got != fixture::PATCHED.as_bytes() {
        return Err(("verify-bytes", got.len() as i64));
    }
    // 7. The record, then the NEXT boot's verdict on it (the bootwit half of the loop).
    let tags: Vec<&str> = fl.iter().filter_map(|l| witness::tag(l)).collect();
    let mut rbuf = alloc::vec![0u8; 24 * 1024];
    let mut r = Out::new(&mut rbuf);
    record::head(&mut r, 0, "echo", &tags, asked, patched, 0, "patched");
    record::section(&mut r, "prompt", &pbuf[..plen]);
    record::section(&mut r, "answer", answer.as_bytes());
    record::rebuild(&mut r);
    let rn = r.done().ok_or(("record-overflow", 0))?;
    let md_path = format!("{}/diag.0.md", dir);
    mt.put_file(&md_path, &rbuf[..rn], k).map_err(io("record"))?;
    let md = mt.read(&md_path, 0, rn).map_err(io("record-read"))?;
    let mds = core::str::from_utf8(&md).map_err(|_| ("record-utf8", 0))?;
    let mut nb = [0u8; 512];
    let mut no = Out::new(&mut nb);
    let next = if record::next_boot(mds, 1, ":: SDFIX: probe=1 -> PASS ::\n", &mut no) {
        let t = core::str::from_utf8(no.bytes()).unwrap_or("");
        if t.contains("verdict: fixed") { "fixed" } else if t.contains("still-failing") { "still-failing" } else { "unseen" }
    } else {
        "none"
    };
    Ok(Fx { fails: fl.len(), asked, patched, refused: 0, prompt: plen, answer: answer.len(), hunks: patch.total_hunks(), next })
}

fn r_code(r: diff::Refuse) -> i64 {
    match r {
        diff::Refuse::Io(e) => e,
        diff::Refuse::Mismatch(f, h) => -(1000 + f as i64 * 100 + h as i64),
        _ => -1,
    }
}

/// The selfhost tree's root on this boot (`/SRC` on a FAT root, `/boot/SRC` beside a UnaFS root), if
/// `src extract` has materialised it.
pub fn tree_root(mt: &MountTable) -> Option<String> {
    for r in ["/boot/SRC", "/SRC"] {
        if matches!(mt.stat(r), Ok(st) if st.kind == NodeKind::Dir) {
            return Some(String::from(r));
        }
    }
    None
}

// ── HOLOCRON2 (rmbp-ledger B355): `PATH_R_LIST` — RING3EXEC (B521): under the ownership ACL ─────────────
/// A directory's entry names for ring 3 (`\n`-joined; a directory gets a trailing `/`), from byte `off` of
/// that listing, at most `cap` bytes. RING3EXEC (B521): the directory is listed iff `caller` (the ATTRSURF
/// principal `user:<name>#<uid>`, or `anon`) may READ it by the volume's ACL — `MountTable::list_as` opens it
/// as the caller (native: the directory inode's `owner`/`grants:` rows through `unafs::read_authz`, ROOTACL's
/// `system` public; foreign: the mount capability); a refusal is `-EACCES` by the ACL's word. HOLOCRON2's
/// home-only rule is retired: it stood in for this check (the old body read the directory with no principal),
/// and a home the user owns still lists because its owner row says so. Always the CALLER's principal, never
/// `principal_for`'s installer grant — the grant is a write authority and stays scoped to `path_fulfil`'s
/// file verbs. Names are what the directory holds — the medium's authority, so Holocron's `SecretList` has no
/// index file to drift from it.
fn list_dir(mt: &MountTable, path: &str, caller: &str, off: u64, cap: usize) -> Result<(Vec<u8>, i64), i64> {
    let ents = mt.list_as(path, caller).map_err(|e| errno(&e))?;
    let out = crate::fs::vfs::listing_window(&ents, off, cap);
    let n = out.len() as i64;
    Ok((out, n))
}

// UNAFSPERMIT (SR10262, condition 5) — TAIL-APPENDED. `tests selfdiagtrunc`: a ring-3 PATH_W_TRUNC over an existing
// file on a selfdiag kernel writes IN PLACE (truncate to 0, then write), as x86's default kernel's `path_write_as`:
// the same object (stat id), its `owner` and `grants:` rows kept, and a `<path>.new` of the caller's untouched.
// `:: SELFDIAGTRUNC: inplace=ok id=ok rows=ok dotnew=ok -> PASS|FAIL|SKIP ::` (SKIP when the root is not UnaFS: FAT has
// no object identity and no rows).
pub fn trunc_selftest() {
    use crate::fs::vfs::AttrValue;
    let mt = crate::shell::vfs_mount_table();
    let dir = "/var/tmp/selfdiag";
    if !crate::bootwit::root_is_unafs(&mt) {
        serial_println!(":: SELFDIAGTRUNC: inplace=- id=- rows=- dotnew=- -> SKIP reason=root-not-unafs ::");
        return;
    }
    if let Some(k) = crate::fs::vfs::home_unwritable(&mt, dir) {
        serial_println!(":: SELFDIAGTRUNC: inplace=- id=- rows=- dotnew=- -> SKIP reason=home-not-writable({}) ::", k);
        return;
    }
    let k = KERNEL_PRINCIPAL;
    let path = format!("{}/trunc.txt", dir);
    let dotnew = format!("{}.new", path);
    let _ = mkdirs(&mt, &path, k);
    let _ = mt.unlink(&path, k);
    let laid = mt.put_file(&path, b"the old contents, longer than the new", k).is_ok()
        && mt.set_attr(&path, "owner", AttrValue::Str(String::from("sdtrunc-owner")), k).is_ok() // a kernel-made file has no owner row of its own
        && mt.set_attr(&path, "grants:sdtrunc", AttrValue::Int(3), k).is_ok()
        && mt.put_file(&dotnew, b"the caller's own .new", k).is_ok();
    let id0 = mt.stat(&path).ok().and_then(|s| s.id);
    let rows = |mt: &MountTable| (mt.get_attr(&path, "owner", k).ok(), mt.get_attr(&path, "grants:sdtrunc", k).ok());
    let rows0 = rows(&mt);
    let mut req = Vec::new();
    req.extend_from_slice(&(path.len() as u16).to_le_bytes());
    req.extend_from_slice(&una_abi::PATH_W_TRUNC.to_le_bytes());
    req.extend_from_slice(&0u32.to_le_bytes());
    req.extend_from_slice(&0u64.to_le_bytes());
    req.extend_from_slice(path.as_bytes());
    req.extend_from_slice(b"new");
    let r = path_fulfil(una_abi::SYS_PATH_WRITE, &req, k, 0);
    let ok = |b: bool| if b { "ok" } else { "FAIL" };
    let inplace = matches!(r, Ok((_, 3))) && mt.read(&path, 0, 64).is_ok_and(|d| d == b"new");
    let id = id0.is_some() && mt.stat(&path).ok().and_then(|s| s.id) == id0;
    let rows1 = rows(&mt);
    let rows_kept = rows0.0.is_some() && rows0.1 == Some(AttrValue::Int(3)) && rows1 == rows0;
    let dn = mt.read(&dotnew, 0, 64).is_ok_and(|d| d == b"the caller's own .new");
    serial_println!("[selfdiagtrunc] r={:?} id0={:?} rows0={:?} rows1={:?} laid={}", r.map(|(_, n)| n), id0, rows0, rows1, laid);
    let _ = mt.unlink(&path, k);
    let _ = mt.unlink(&dotnew, k);
    let pass = laid && inplace && id && rows_kept && dn;
    serial_println!(":: SELFDIAGTRUNC: inplace={} id={} rows={} dotnew={} -> {} ::", ok(inplace), ok(id), ok(rows_kept), ok(dn), if pass { "PASS" } else { "FAIL" });
}
