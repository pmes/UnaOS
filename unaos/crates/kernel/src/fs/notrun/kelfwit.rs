// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `tests kelfstage` (KELFSTAGE B720, STAGEWINDOW B733, BUSYLEFT SR10242), moved here from tests.rs. Test images only.

use crate::install::{abimage, abslot};

/// Stage `path` as the operator's verb does.
pub fn stage(path: &str) -> Result<abimage::Staged, &'static str> {
    abimage::stage_core(&crate::shell::vfs_mount_table(), path, path, "-", false)
}

/// FIXTURESAFE (SR10275): the first slot file now on the ESP that [`abimage::unstage`] would remove, with why
/// (`name-exists name=…`), or `None`. The fixtures that stage and unstage run only on `None`.
pub fn slot_taken() -> Option<alloc::string::String> {
    let mt = crate::shell::vfs_mount_table();
    let esp = |n: &str| alloc::format!("/boot/{}", n);
    [abslot::STAGE, abslot::NEW, abimage::NXT, abimage::PRV, abimage::SIDECAR, abslot::SHUTDOWN].into_iter().find(|n| crate::fs::fixture::taken(&mt, &esp(n)))
        .map(|n| alloc::format!("{} name={}", crate::fs::fixture::taken_word(&mt, &esp(n)), n))
}

/// `KELF.SHA`'s bytes: `Ok(None)` when absent, `Err` unreadable.
fn kelf_record() -> Result<Option<alloc::vec::Vec<u8>>, &'static str> {
    use crate::fs::vfs::VfsError;
    match crate::shell::vfs_mount_table().read_whole(&alloc::format!("/boot/{}", abimage::kelfsha::NAME), abimage::kelfsha::MAX) {
        Ok(b) => Ok(Some(b)),
        Err(VfsError::NoSuchPath | VfsError::NoSuchVolume) => Ok(None),
        Err(_) => Err("esp-unreadable"),
    }
}

// KELFSTAGE (rmbp-ledger B720, BP-boot-17, BP-bar-8). KELF.SHA follows ABIMAGE's slots: the stage
// writes the slot-B row, the promotion respells it as slot A, and the loader's A->B hash fallback is a TRIAL the next
// DESKTOPBUILT PASS promotes (`install/abimage.rs`, `crates/bootloader/src/kelfsha.rs`). `tests kelfstage`: stage the
// running image's own `/boot/KERNEL.ELF`, check the two rows, simulate the promotion on the record (the pure rewrite;
// the boot volume's kernel is never renamed by a fixture), check the trial rules, unstage and check the B row went.
// `:: KELFSTAGE: rows=2 promoted_row=ok fallback_trial=ok cuts=<n> halts=0 healed=<n>/<n> keyed=ok -> PASS ::` (STAGEWINDOW
// B733 adds the cut leg, `kelfstage_cuts` below).


pub fn kelfstage_selftest() {
    use crate::install::abimage::kelfsha;
    // FIXTURESAFE (SR10275): a staged image (the person's pending update) SKIPs; `unstage` below would drop it.
    if let Some(n) = slot_taken() {
        serial_println!(":: KELFSTAGE: -> SKIP reason={} (an image is staged; the fixture leaves it) ::", n);
        return;
    }
    // The fallback trial: the loader's A->B fallback marks `why=trial` with no stage; the kernel promotes a trial only
    // when it is running slot B; an older loader keeps ABIMAGE's rule; the loader's next decision on that record is ELF.
    let cases: [(&str, bool, bool, Option<u8>, bool); 5] = [
        ("fallback-nostage", false, true, Some(1), true),
        ("fallback-staged", true, true, Some(1), true),
        ("torn-new-ran-A", true, true, Some(0), false),
        ("old-loader", true, true, None, true),
        ("no-trial", true, false, Some(1), false),
    ];
    let mut case_ok = 0u32;
    for (name, st, tr, booted, want) in cases {
        let got = abimage::should_promote(st, tr, booted);
        case_ok += (got == want) as u32;
        serial_println!("[kelfstage] case={} promote={} -> {}", name, got as u8, if got == want { "ok" } else { "WRONG" });
    }
    let d = abslot::decide(None, Some(abslot::REC_TRIAL));
    let fallback_ok = case_ok == 5 && d.slot == abslot::Slot::Elf && d.why == abslot::Why::Normal;
    if crate::fs::bootfat::no_update().is_some() {
        // This disk's boot partition takes no writes: nothing can be staged on it, so only the rules and the cuts are judged.
        let cut = kelfstage_cuts();
        serial_println!(":: KELFSTAGE: rows: boot=refuses-writes -> NOT RUN ::");
        serial_println!(
            ":: KELFSTAGE: boot=refuses-writes fallback_trial={} cuts={} halts={} healed={}/{} keyed={} unreadable={} -> {} ::",
            if fallback_ok { "ok" } else { "bad" }, cut.cuts, cut.halts, cut.healed, cut.cuts, cut.keyed as u8, cut.unreadable as u8, if fallback_ok && cut.pass() { "PASS" } else { "FAIL" }
        );
        return;
    }
    let before = kelf_record().ok().flatten(); // BUSYLEFT (SR10242): an unreadable record fails the legs below
    let a_before = before.as_deref().and_then(|r| kelfsha::find(r, kelfsha::SLOT_A));
    let src = alloc::format!("/boot/{}", abslot::ELF);
    let staged = stage(&src);
    let rec = kelf_record().ok().flatten();
    // The bytes the stage left as KERNEL.NEW, read back whole: the B row must be THEIR sha256 and pass the loader's check.
    let new_bytes = {
        let mt = crate::shell::vfs_mount_table();
        let p = alloc::format!("/boot/{}", abslot::NEW);
        mt.stat(&p).ok().and_then(|st| mt.read(&p, 0, st.size as usize).ok())
    };
    let (rows, rows_ok, b_sha) = match (&staged, rec.as_deref(), new_bytes.as_deref()) {
        (Ok(st), Some(r), Some(nb)) => {
            let n = r.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count();
            let sha = crypto_core::sha2::sha256(nb);
            let b = kelfsha::find(r, kelfsha::SLOT_B);
            let a_kept = a_before.is_none() || kelfsha::find(r, kelfsha::SLOT_A) == a_before;
            let ok = b.is_some_and(|b| b.sha == sha && b.sha == st.sha)
                && kelf_chk(Some(r), kelfsha::SLOT_B, nb) == kelfsha::Check::Ok
                && a_kept
                && n == if a_before.is_some() { 2 } else { 1 };
            (n, ok, Some(sha))
        }
        _ => (0, false, None),
    };
    // The promotion's rewrite, on the record: one row, slot A, file=KERNEL.ELF, B's sha — and the loader's A check
    // of the promoted bytes (KERNEL.NEW's) says ok.
    let promoted_ok = match (rec.as_deref(), b_sha, new_bytes.as_deref()) {
        (Some(r), Some(sha), Some(nb)) => {
            let mut out = [0u8; kelfsha::MAX];
            kelfsha::promoted(r, &mut out).is_some_and(|n| {
                let p = &out[..n];
                p.split(|&c| c == b'\n').filter(|l| !l.is_empty()).count() == 1
                    && kelfsha::find(p, kelfsha::SLOT_B).is_none()
                    && kelfsha::find(p, kelfsha::SLOT_A).is_some_and(|a| a.sha == sha)
                    && p.windows(16).any(|w| w == b"file=KERNEL.ELF ")
                    && kelf_chk(Some(p), kelfsha::SLOT_A, nb) == kelfsha::Check::Ok
            })
        }
        _ => false,
    };
    let cleaned = abimage::unstage().is_ok();
    let after_r = kelf_record();
    let after = after_r.clone().ok().flatten();
    let unstaged_ok = cleaned
        && after_r.is_ok()
        && after.as_deref().map_or(true, |r| kelfsha::find(r, kelfsha::SLOT_B).is_none())
        && after.as_deref().and_then(|r| kelfsha::find(r, kelfsha::SLOT_A)) == a_before;
    serial_println!(
        "[kelfstage] stage={} rows={} a_row={} unstaged={}",
        match &staged { Ok(_) => "ok", Err(e) => *e },
        rows,
        if a_before.is_some() { "builder" } else { "absent" },
        unstaged_ok as u8
    );
    let cut = kelfstage_cuts(); // STAGEWINDOW (B733): every power cut of THE promotion, on a RAM directory
    let pass = rows == 2 && rows_ok && promoted_ok && fallback_ok && unstaged_ok && cut.pass();
    let w = |b: bool| if b { "ok" } else { "bad" };
    serial_println!(
        ":: KELFSTAGE: rows={} promoted_row={} fallback_trial={} cuts={} halts={} healed={}/{} keyed={} unreadable={} -> {} ::",
        rows, w(rows_ok && promoted_ok), w(fallback_ok && unstaged_ok), cut.cuts, cut.halts, cut.healed, cut.cuts, w(cut.keyed), w(cut.unreadable), if pass { "PASS" } else { "FAIL" }
    );
}

// STAGEWINDOW (rmbp-ledger B733, BP-boot-17, BP-bar-8)  — the body of `tests kelfstage`'s cut leg. THE
// promotion (`install::abimage::promote_on`) runs on a RAM directory (`RamEsp`: case-blind names, a rename onto an
// existing name refused — the FAT's rules) seeded as a passed trial whose two images SHARE one `kelf=` max, with the
// power lost after k writes (k = 0 .. done) and, when the cut write is a file write, half its bytes landed. At every
// cut the loader is modelled with its own shared fns (`abslot::decide`, the missing-file open, `kelfsha::record`,
// `kelfsha::check`, the other-slot fallback) and must read ok or unverified — never the halt; then
// `abimage::heal_on` runs with the power back and the loader must read slot A ok. keyed: another build with the
// same `kelf=` max reads stale, an appended byte stale, a byte flipped past the 4 KiB head a mismatch.

fn kelf_chk(rec: Option<&[u8]>, slot: u8, bytes: &[u8]) -> crate::install::abimage::kelfsha::Check {
    use crate::install::abimage::kelfsha;
    let sha = crypto_core::sha2::sha256(bytes);
    let key = kelfsha::key_of(bytes, bytes.len() as u64, &crypto_core::sha2::sha256(kelfsha::head(bytes)));
    kelfsha::check(rec, slot, &sha, key.as_ref())
}

/// The ESP's root directory in RAM, losing power after `budget` mutations (`torn`: the cut write lands half).
#[derive(Clone)]
struct RamEsp {
    files: alloc::vec::Vec<(alloc::string::String, alloc::vec::Vec<u8>)>,
    budget: u32,
    torn: bool,
    dead: bool,
    tore: bool,
    /// BUSYLEFT (SR10242): a name whose stat / read answers an error (a busy device) instead of its bytes.
    bad: Option<&'static str>,
}

impl RamEsp {
    fn at(&self, name: &str) -> Option<usize> {
        self.files.iter().position(|(n, _)| n.eq_ignore_ascii_case(name))
    }
    fn file(&self, name: &str) -> Option<&[u8]> {
        self.at(name).map(|i| self.files[i].1.as_slice())
    }
    fn land(&mut self, name: &str, bytes: alloc::vec::Vec<u8>) {
        match self.at(name) {
            Some(i) => self.files[i].1 = bytes,
            None => self.files.push((alloc::string::String::from(name), bytes)),
        }
    }
    fn spend(&mut self) -> Result<(), &'static str> {
        if self.dead || self.budget == 0 {
            self.dead = true;
            return Err("power-lost");
        }
        self.budget -= 1;
        Ok(())
    }
}

impl crate::install::abimage::Esp for RamEsp {
    fn has(&mut self, name: &str) -> Result<bool, &'static str> {
        if self.bad.is_some_and(|b| b.eq_ignore_ascii_case(name)) {
            return Err("esp-unreadable");
        }
        Ok(self.at(name).is_some())
    }
    fn get(&mut self, name: &str) -> Result<Option<alloc::vec::Vec<u8>>, &'static str> {
        if self.bad.is_some_and(|b| b.eq_ignore_ascii_case(name)) {
            return Err("esp-unreadable");
        }
        let max = crate::install::abimage::kelfsha::MAX;
        Ok(self.file(name).map(|b| b[..b.len().min(max)].to_vec()))
    }
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if !self.dead && self.budget == 0 && self.torn {
            self.land(name, bytes[..bytes.len() / 2].to_vec());
            self.dead = true;
            self.tore = true;
            return Err("power-lost");
        }
        self.spend()?;
        self.land(name, bytes.to_vec());
        Ok(())
    }
    fn mv(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        let Some(i) = self.at(from) else { return Err("not-found") };
        if self.at(to).is_some() {
            return Err("exists");
        }
        self.spend()?;
        self.files[i].0 = alloc::string::String::from(to);
        Ok(())
    }
    fn rm(&mut self, name: &str) -> Result<(), &'static str> {
        let Some(i) = self.at(name) else { return Ok(()) };
        self.spend()?;
        self.files.remove(i);
        Ok(())
    }
}

/// The loader on a RAM directory: the slot it boots and the verdict, `None` = the halt (both slots Bad or absent).
fn kelf_loader_reads(e: &RamEsp) -> Option<(u8, crate::install::abimage::kelfsha::Check)> {
    use crate::install::abimage::kelfsha::{self, Check};
    let letter = |s: u8| if s == 0 { kelfsha::SLOT_A } else { kelfsha::SLOT_B };
    let d = abslot::decide(e.file(abslot::STAGE), e.file(abslot::SHUTDOWN));
    let first: u8 = if d.slot == abslot::Slot::Elf { 0 } else { 1 };
    let (slot, bytes) = match e.file(kelfsha::file_of(letter(first))) {
        Some(b) => (first, b),
        None => (1 - first, e.file(kelfsha::file_of(letter(1 - first)))?),
    };
    let rec = kelfsha::record(e.file(kelfsha::NAME), e.file(kelfsha::NEXT));
    let c = kelf_chk(rec, letter(slot), bytes);
    if c != Check::Bad {
        return Some((slot, c));
    }
    let other = 1 - slot;
    let c2 = kelf_chk(rec, letter(other), e.file(kelfsha::file_of(letter(other)))?);
    if c2 != Check::Bad { Some((other, c2)) } else { None }
}

/// A little-endian ELF64 of `len` bytes, one PT_LOAD (so `KELF max=` 0x300000 for every `fill`), body bytes `i ^ fill`.
fn kelf_image(fill: u8, len: usize) -> alloc::vec::Vec<u8> {
    let mut e = alloc::vec![0u8; len];
    e[..4].copy_from_slice(crate::install::abimage::kelfsha::ELF_MAGIC);
    e[4] = 2;
    e[5] = 1;
    e[0x20..0x28].copy_from_slice(&64u64.to_le_bytes());
    e[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
    e[0x38..0x3a].copy_from_slice(&1u16.to_le_bytes());
    e[64..68].copy_from_slice(&1u32.to_le_bytes());
    e[64 + 0x10..64 + 0x18].copy_from_slice(&0x20_0000u64.to_le_bytes());
    e[64 + 0x28..64 + 0x30].copy_from_slice(&0x10_0000u64.to_le_bytes());
    for (i, b) in e[120..].iter_mut().enumerate() {
        *b = (i as u8) ^ fill;
    }
    e
}

/// One keyed row through THE spelling (`kelfsha::row`).
fn kelf_row_of(slot: u8, img: &[u8]) -> alloc::vec::Vec<u8> {
    use crate::install::abimage::kelfsha;
    let sha = crypto_core::sha2::sha256(img);
    let Some(key) = kelfsha::key_of(img, img.len() as u64, &crypto_core::sha2::sha256(kelfsha::head(img))) else {
        return alloc::vec::Vec::new();
    };
    let mut out = [0u8; kelfsha::ROW_MAX];
    let n = kelfsha::row(&kelfsha::Row::new(sha, slot, key), &mut out);
    out[..n].to_vec()
}

struct KelfCuts {
    cuts: u32,
    halts: u32,
    healed: u32,
    keyed: bool,
    done: bool,
    /// BUSYLEFT (SR10242): an unreadable record or name stops the promotion and the heal with the directory unchanged.
    unreadable: bool,
}

impl KelfCuts {
    fn pass(&self) -> bool {
        self.done && self.cuts > 0 && self.halts == 0 && self.healed == self.cuts && self.keyed && self.unreadable
    }
}

fn kelfstage_cuts() -> KelfCuts {
    use crate::install::abimage::kelfsha::{self, Check};
    let old = kelf_image(0x5a, 8192);
    let new = kelf_image(0xa5, 8192); // another build: the same `kelf=` max and size, another head
    // keyed: the same-max build never aliases; a size change is stale; a tear past the head is a mismatch.
    let rec_old = kelf_row_of(kelfsha::SLOT_A, &old);
    let mut longer = old.clone();
    longer.push(0);
    let mut torn = old.clone();
    torn[6000] ^= 1;
    let keyed = kelfsha::kelf_of(&old) == kelfsha::kelf_of(&new)
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &old) == Check::Ok
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &new) == Check::Stale
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &longer) == Check::Stale
        && kelf_chk(Some(rec_old.as_slice()), kelfsha::SLOT_A, &torn) == Check::Bad;
    // The seed: a trial of `new` that passed — ELF=old, NEW=new, KELF.SHA {A:old, B:new}, STAGE.REC, why=trial.
    let mut r1 = [0u8; kelfsha::MAX];
    let mut r2 = [0u8; kelfsha::MAX];
    let n1 = kelfsha::with_row(&[], kelfsha::SLOT_A, Some(rec_old.as_slice()), &mut r1).unwrap_or(0);
    let n2 = kelfsha::with_row(&r1[..n1], kelfsha::SLOT_B, Some(kelf_row_of(kelfsha::SLOT_B, &new).as_slice()), &mut r2).unwrap_or(0);
    let mut sr = [0u8; abslot::REC_MAX];
    let sn = abslot::stage_record(kelfsha::kelf_of(&new).unwrap_or(0), new.len() as u64, 0, &mut sr);
    let seed = RamEsp {
        files: alloc::vec![
            (alloc::string::String::from(abslot::ELF), old.clone()),
            (alloc::string::String::from(abslot::NEW), new.clone()),
            (alloc::string::String::from(kelfsha::NAME), r2[..n2].to_vec()),
            (alloc::string::String::from(abslot::STAGE), sr[..sn].to_vec()),
            (alloc::string::String::from(abslot::SHUTDOWN), abslot::REC_TRIAL.to_vec()),
        ],
        budget: u32::MAX,
        torn: false,
        dead: false,
        tore: false,
        bad: None,
    };
    let unreadable = kelfstage_unreadable(&seed);
    let mut out = KelfCuts { cuts: 0, halts: 0, healed: 0, keyed, done: false, unreadable };
    for k in 0..32u32 {
        for tear in [false, true] {
            let mut e = seed.clone();
            e.budget = k;
            e.torn = tear;
            let r = abimage::promote_on(&mut e);
            if !e.dead {
                if tear {
                    continue; // ran to the end: the clean pass already counts it
                }
                out.done = r.is_ok();
            } else if tear && !e.tore {
                continue; // the cut fell on a rename or an unlink: nothing to tear
            }
            out.cuts += 1;
            let v = kelf_loader_reads(&e);
            out.halts += v.is_none() as u32;
            let mut h = e.clone();
            h.budget = u32::MAX;
            h.dead = false;
            h.torn = false;
            let hv = abimage::heal_on(&mut h).ok().and_then(|_| kelf_loader_reads(&h));
            let healed = hv == Some((0, Check::Ok));
            out.healed += healed as u32;
            let say = |v: Option<(u8, Check)>| match v {
                None => alloc::string::String::from("HALT"),
                Some((s, c)) => alloc::format!("{}:{}", if s == 0 { "A" } else { "B" }, c.why_word()),
            };
            serial_println!("[kelfstage] cut writes={} torn={} loader={} healed={} -> {}", k, tear as u8, say(v), say(hv), if v.is_some() && healed { "ok" } else { "WRONG" });
        }
        if out.done {
            break;
        }
    }
    out
}

/// BUSYLEFT (SR10242) — `tests kelfstage`'s unreadable leg: on the passed-trial seed, a stat or read that
/// fails for KELF.SHA, KELF.SHA.NEW or KERNEL.NEW makes `promote_on`, and for those or KERNEL.ELF makes `heal_on` (on
/// the torn state: no KERNEL.ELF, KERNEL.NEW present) answer `Err` with the RAM directory byte-identical — never a
/// promotion without its record, never a heal that renamed on a read it could not make.
fn kelfstage_unreadable(seed: &RamEsp) -> bool {
    use crate::install::abimage::kelfsha;
    let names: [&'static str; 4] = [kelfsha::NAME, kelfsha::NEXT, abslot::ELF, abslot::NEW];
    let mut torn = seed.clone();
    torn.files.retain(|(n, _)| !n.eq_ignore_ascii_case(abslot::ELF));
    let mut ok = true;
    for bad in names {
        let mut e = seed.clone();
        e.bad = Some(bad);
        let p = abimage::promote_on(&mut e);
        let p_ok = bad == abslot::ELF || (p.is_err() && e.files == seed.files); // the promotion never READS KERNEL.ELF (it renames it): that name is the heal's
        let mut h = torn.clone();
        h.bad = Some(bad);
        let r = abimage::heal_on(&mut h);
        let h_ok = r.is_err() && h.files == torn.files;
        serial_println!("[kelfstage] unreadable name={} promote={} heal={} -> {}", bad, if bad == abslot::ELF { "-" } else if p.is_err() { "refused" } else { "RAN" }, if r.is_err() { "refused" } else { "RAN" }, if p_ok && h_ok { "ok" } else { "WRONG" });
        ok &= p_ok && h_ok;
    }
    ok
}
