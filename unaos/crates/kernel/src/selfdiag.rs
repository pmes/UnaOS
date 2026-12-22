// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fulfiller
//!
//! SELFDIAG (rmbp-ledger B324, R82) — the kernel half of the smart installer's diagnosis program
//! (`APPS/DIAG.ELF`, crates/user-diag). Two things live here, neither a second implementation of the
//! diagnosis: that is `diag_core`, which this file and the program both link.
//!
//! * The ring-3 path door (`SYS_PATH_READ` / `SYS_PATH_WRITE`) the program reads and writes through is NOT here:
//!   PATHAUTH (LEDGER SR10251) moved it to `fs::pathauth::fulfil`, one body on every build of both arches, always
//!   AS THE CALLER. The installer's path-prefix grant that stood here (`principal_for`: kernel authority over
//!   `/system`, `/SRC`, `/var/log/diag.*` for ANY ring-3 caller) is deleted; the program needs none (the design,
//!   docs/dev/evidence/wave36-local/pathauth/design.md, "Who used the kernel-principal route").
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

/// Create every missing parent directory of `p`.
pub(crate) fn mkdirs(mt: &MountTable, p: &str, who: &str) -> Result<(), VfsError> {
    let mut i = 1;
    while let Some(k) = p[i..].find('/') {
        let d = &p[..i + k];
        match mt.stat(d) {
            Ok(st) if st.kind == NodeKind::Dir => {}
            Ok(_) => return Err(VfsError::NotADirectory),
            Err(VfsError::NoSuchPath) => {
                mt.create(d, NodeKind::Dir, who)?;
            }
            Err(e) => return Err(e), // BUSYKERNEL (SR10235): unreadable is not absent
        }
        i += k + 1;
    }
    Ok(())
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
        crate::tests::register("selfdiag", selftest);
    }
}

/// `tests selfdiag`: the whole pipe with the Echo fixture (see the module note).
pub fn selftest() {
    let (bootlog, n, kept, lost, _) = crate::bootwit::state();
    let mt = crate::shell::vfs_mount_table();
    serial_println!("[selfdiag] bootlog state={} boot={} kept={} lost={} tree={}", bootlog, n, kept, lost, tree_root(&mt).as_deref().unwrap_or("none"));
    let unafs = crate::bootwit::root_is_unafs(&mt);
    let dir: &str = if unafs { "/var/tmp/selfdiag" } else { "/boot/SDFIX" }; if let Some(k) = crate::fs::vfs::home_unwritable(&mt, dir) { serial_println!(":: SELFDIAG: provider=echo dir={} bootlog={} -> SKIP reason=home-not-writable({}) ::", dir, bootlog, k); return; } // QEMUSKIP (B613): the fixture tree is written there first (`stage=mkdirs`)
    // FIXTURESAFE (SR10275): the scratch tree is made fresh by this run (fs::fixture::Fx, an exclusive create) or the
    // fixture SKIPs; a folder of that name already there is left as it is (before, its files were put_file'd over).
    // At the end every name in the tree, all made by this run, is removed, then the folder.
    let (base, leaf) = dir.rsplit_once('/').unwrap_or(("", dir));
    let _ = mkdirs(&mt, dir, KERNEL_PRINCIPAL);
    let mut fx = match crate::fs::fixture::Fx::open(&mt, if base.is_empty() { "/" } else { base }, leaf) {
        Ok(f) => f,
        Err(why) => {
            serial_println!(":: SELFDIAG: provider=echo dir={} bootlog={} -> SKIP reason={} ::", dir, bootlog, why);
            return;
        }
    };
    let ran = run_fixture(&mt, dir);
    fx.own_tree(&mt);
    let _ = fx.close(&mt);
    match ran {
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
