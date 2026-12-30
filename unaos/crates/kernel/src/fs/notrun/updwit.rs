// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `tests updateui` (UPDATEUI B726, NOUPDATEWORDS SR10718): Settings > About > System image, driven through its own latches,
//! what it tells a person when a stage stops, and that an update staged earlier outlives a stage that fails (STAGEKEEP
//! SR10991). `tests abimage` (ABIMAGE B683): the slots' records. Compiled into test images only.

use crate::fs::vfs::{DirEnt, MountTable, NodeKind, Stat, VfsBackend, VfsError};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const CHUNK: usize = 1 << 20;
const NO_STAMP: &str = "NOSHA does not say which UnaOS it holds: its SRC.SHA file is missing or damaged. Make it again.";

/// Each cause a stage can stop for, and its sentence: through the stager's own road for what a volume can do (`whole`: also
/// what is read after the boot partition agreed), from the table for a full or busy startup partition. `(right, asked)`.
fn sentences(whole: bool) -> (u32, u32) {
    use crate::install::abimage;
    const SAME: &str = "The UnaOS you are running was not changed.";
    let stamp = || (String::from("SRC.SHA"), format!("{:064x}  SRC.TGZ\n", 7).into_bytes());
    let elf = || (String::from("KERNEL.ELF"), b"not a program".to_vec());
    let mut t = MountTable::new();
    let mut vol = |name: &str, files: Vec<(String, Vec<u8>)>, no: Option<VfsError>| {
        t.mount(&format!("/volumes/{}", name), alloc::boxed::Box::new(RamVol { name: String::from(name), files, no, ends: None }));
    };
    vol("NOIMG", alloc::vec![stamp()], None);
    vol("NOSHA", alloc::vec![elf()], None);
    vol("BUSYVOL", Vec::new(), Some(VfsError::Backend(crate::fs::vfs::BUSY)));
    vol("LOST", Vec::new(), Some(VfsError::Backend("io")));
    vol("BADELF", alloc::vec![elf(), stamp()], None);
    let mut asked: Vec<(String, String)> = Vec::new();
    let mut road = |name: &str, want: String| asked.push((abimage::stage_from_in(&t, name, false).err().unwrap_or_default(), want));
    road("NOIMG", String::from("There is no UnaOS image on NOIMG."));
    road("NOSHA", String::from(NO_STAMP));
    road("BUSYVOL", String::from("BUSYVOL is busy. Try again."));
    road("LOST", format!("LOST could not be read. Connect it again and try again. {}", SAME));
    if whole {
        road("BADELF", String::from("The image on BADELF is damaged or is not UnaOS. Make it again."));
    }
    asked.push((abimage::says("esp-full", "X", 130 << 20), format!("The startup partition is full. The update needs 131 MB free there. {}", SAME)));
    asked.push((abimage::says("esp-busy", "X", 0), format!("The startup partition is busy. Try again. {}", SAME)));
    asked.push((abimage::says("new-write", "X", 0), format!("The update could not be written to the startup partition. Try again. {}", SAME)));
    let gone = |w: &'static str| abimage::after(abimage::says(w, "X", 130 << 20), true);
    asked.push((gone("new-write"), format!("The update could not be written to the startup partition. Try again. {} No update is set aside now.", SAME)));
    asked.push((gone("source-read"), format!("X could not be read. Connect it again and try again. {} No update is set aside now.", SAME)));
    let mut right = 0;
    for (said, want) in &asked {
        serial_println!("[update] sentence \"{}\"{}", said, if said == want { "" } else { " <- not what was expected" });
        right += (said == want) as u32;
    }
    (right, asked.len() as u32)
}

/// `tests updateui`'s RAM volume: a flat, read-only name -> bytes map mounted under `/volumes/<name>` in the fixture's
/// own table (nothing in the namespace sees it).
struct RamVol {
    name: String,
    files: Vec<(String, Vec<u8>)>,
    /// What a listing of it answers instead (a busy or lost disk).
    no: Option<VfsError>,
    /// The size its files claim, where the volume is lost once the bytes they hold are read.
    ends: Option<u64>,
}

impl RamVol {
    fn find(&self, rel: &str) -> Option<&Vec<u8>> {
        let leaf = rel.trim_start_matches('/');
        self.files.iter().find(|(n, _)| n.eq_ignore_ascii_case(leaf)).map(|(_, d)| d)
    }
}

impl VfsBackend for RamVol {
    fn volume_name(&self) -> &str {
        &self.name
    }
    fn volume_id(&self) -> Option<u64> {
        None
    }
    fn read_dir(&self, rel: &str) -> Result<Vec<DirEnt>, VfsError> {
        if let Some(e) = &self.no {
            return Err(e.clone());
        }
        if !rel.trim_start_matches('/').is_empty() {
            return Err(VfsError::NoSuchPath);
        }
        Ok(self.files.iter().map(|(n, d)| DirEnt { name: n.clone(), kind: NodeKind::File, size: self.ends.unwrap_or(d.len() as u64), mtime: None }).collect())
    }
    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        if rel.trim_start_matches('/').is_empty() {
            return Ok(Stat { kind: NodeKind::Dir, size: 0, id: None, mtime: None });
        }
        self.find(rel).map(|d| Stat { kind: NodeKind::File, size: self.ends.unwrap_or(d.len() as u64), id: None, mtime: None }).ok_or(VfsError::NoSuchPath)
    }
    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        let d = self.find(rel).ok_or(VfsError::NoSuchPath)?;
        if self.ends.is_some() && offset >= d.len() as u64 {
            return Err(VfsError::Backend("io"));
        }
        let a = (offset as usize).min(d.len());
        Ok(d[a..(a + len).min(d.len())].to_vec())
    }
    fn authorize_read(&self, _rel: &str, _principal: &str) -> Result<(), VfsError> {
        Ok(())
    }
}

/// The fixture's two sticks, read-only in RAM: `/volumes/UPDTEST` (a copy of the running `KERNEL.ELF` + a `SRC.SHA`
/// stamp) and `/volumes/NOSHA` (a kernel and no stamp); and `PARTWAY`, lost after the first MiB of its image. Returns the table and the two leaves.
fn fixture_table() -> Result<(MountTable, [String; 2]), &'static str> {
    let mt = crate::shell::vfs_mount_table();
    let src = String::from("/boot/KERNEL.ELF");
    let st = mt.stat(&src).map_err(|_| "no-running-kernel")?;
    let mut elf = Vec::new();
    let mut off = 0u64;
    while off < st.size {
        let want = ((st.size - off) as usize).min(CHUNK);
        let b = mt.read(&src, off, want).map_err(|_| "kernel-read")?;
        if b.len() != want {
            return Err("kernel-short");
        }
        elf.extend_from_slice(&b);
        off += want as u64;
    }
    let part = elf[..elf.len().min(CHUNK)].to_vec();
    let head = elf[..elf.len().min(64 << 10)].to_vec();
    let stamp = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  SRC.TGZ\ncommit 7e57ab1e00000000000000000000000000000000\n".to_vec();
    let (a, b) = (String::from("UPDTEST"), String::from("NOSHA"));
    let mut t = MountTable::new();
    t.mount("/volumes/PARTWAY", alloc::boxed::Box::new(RamVol { name: String::from("PARTWAY"), files: alloc::vec![(String::from("KERNEL.ELF"), part), (String::from("SRC.SHA"), stamp.clone())], no: None, ends: Some(3 * CHUNK as u64) }));
    t.mount(&format!("/volumes/{}", a), alloc::boxed::Box::new(RamVol { name: a.clone(), files: alloc::vec![(String::from("KERNEL.ELF"), elf), (String::from("SRC.SHA"), stamp)], no: None, ends: None }));
    t.mount(&format!("/volumes/{}", b), alloc::boxed::Box::new(RamVol { name: b.clone(), files: alloc::vec![(String::from("KERNEL.ELF"), head)], no: None, ends: None }));
    Ok((t, [a, b]))
}

/// `tests updateui`: `:: UPDATEUI: listed=1 staged=1 refused=1 partway=kept text=ok sentences=<n>/<n> keeps=<n>/<n> -> PASS ::` — the System image pane's model driven
/// through its own latches (`sysimg::Owed`, run by `sysimg::run_in`, the service pass's body) over two RAM
/// sticks in the fixture's own mount table (`fixture_table`: `UPDTEST` = a copy of the running kernel + a
/// `SRC.SHA` stamp, `NOSHA` = a kernel and no stamp): (1) the list offers `UPDTEST` alone; (2) a pick stages it (the
/// `stage` verb's path) and the rows read `7e57ab1e from UPDTEST` and "Restart to try it — …"; (3) a pick of `NOSHA` is
/// refused (the sentence of a volume with no `SRC.SHA`) and changes nothing; (4) the loader's fallback write is stood in for, the next boot's note
/// taken, and the rows read "… set aside (boot <n>)"; (5) Remove leaves no stage and nothing set aside. SKIP when the
/// user has a stage (the fixture never replaces it).
pub fn updateui_selftest() {
    use crate::install::abimage;
    use crate::video::settings::sysimg;
    let pre = abimage::status();
    if pre.staged.is_some() || pre.set_aside.is_some() {
        serial_println!(":: UPDATEUI: listed=- staged=- refused=- text=- -> SKIP :: reason=a-stage-exists (the fixture never replaces the user's stage) ::");
        return;
    }
    let (t, vols) = match fixture_table() {
        Ok(x) => x,
        Err(w) => {
            serial_println!(":: UPDATEUI: listed=0 staged=0 refused=0 text=- -> FAIL :: reason={} ::", w);
            return;
        }
    };
    let (good, bad) = (vols[0].as_str(), vols[1].as_str());
    if let Some(w) = crate::fs::bootfat::no_update() {
        // This disk's boot partition takes no writes: the pane says so before a pick, and a pick changes nothing.
        sysimg::stale();
        sysimg::run_in(&t, Some(&vols));
        let before = sysimg::lines()[2] == w;
        owe(sysimg::Owed::Stage(String::from(good)));
        sysimg::run_in(&t, Some(&vols));
        let after = sysimg::lines()[2] == w;
        let staged = abimage::status().staged.is_some();
        sysimg::stale();
        let (right, legs) = sentences(false);
        let (kept, cuts) = keeps();
        serial_println!(":: UPDATEUI: boot=refuses-writes said_before={} said_after={} staged={} sentences={}/{} keeps={}/{} -> {} ::", before as u8, after as u8, staged as u8, right, legs, kept, cuts, if before && after && !staged && right == legs && kept == cuts { "PASS" } else { "FAIL" });
        return;
    }
    // (1) the list
    sysimg::stale();
    sysimg::run_in(&t, Some(&vols));
    let offered: Vec<String> = sysimg::M.lock().cands.iter().map(|c| c.vol.clone()).collect();
    let listed = offered.len();
    let list_ok = listed == 1 && offered[0] == good;
    // (2) the stage through the pane
    owe(sysimg::Owed::Stage(String::from(good)));
    sysimg::run_in(&t, Some(&vols));
    let st = abimage::status();
    let staged = st.staged.as_ref().is_some_and(|s| s.src == good && s.sha == "7e57ab1e");
    let rows1 = sysimg::lines();
    let text1 = rows1[1].starts_with("7e57ab1e from UPDTEST") && rows1[2] == sysimg::NOTE_STAGED;
    // (3) the refusal: no SRC.SHA on the stick; the stage made in (2) is untouched
    owe(sysimg::Owed::Stage(String::from(bad)));
    sysimg::run_in(&t, Some(&vols));
    let said = &sysimg::lines()[2];
    let kept = abimage::status().staged.is_some_and(|s| s.src == good);
    let refused = *said == NO_STAMP && kept;
    // (3b) a stage that is lost partway: the update staged in (2) is still there, whole, and the pane shows it and says why
    owe(sysimg::Owed::Stage(String::from("PARTWAY")));
    sysimg::run_in(&t, Some(&vols));
    let rows3 = sysimg::lines();
    let whole = staged_whole();
    let partway = whole && rows3[1] == rows1[1] && rows3[2] == "PARTWAY could not be read. Connect it again and try again. The UnaOS you are running was not changed.";
    serial_println!("[update] partway staged_row=\"{}\" note=\"{}\" earlier_whole={}", rows3[1], rows3[2], whole as u8);
    sysimg::stale();
    // (4) the loader's fallback (stood in for), the next boot's note, the row
    let n = fallback();
    sysimg::run_in(&t, Some(&vols));
    let rows2 = sysimg::lines();
    let text2 = n.is_some() && rows2[1] == "set aside" && rows2[2].starts_with("The staged image did not reach the desktop and was set aside (boot ");
    // (5) Remove
    owe(sysimg::Owed::Remove);
    sysimg::run_in(&t, Some(&vols));
    let after = abimage::status();
    let clean = after.staged.is_none() && after.set_aside.is_none();
    if !clean {
        let _ = abimage::unstage();
    }
    sysimg::stale();
    serial_println!("[update] ui fixture staged_row=\"{}\" note=\"{}\" aside_note=\"{}\" removed={}", rows1[1], rows1[2], rows2[2], clean as u8);
    let text = text1 && text2 && clean;
    let (right, legs) = sentences(true);
    let (kept, cuts) = keeps();
    let pass = list_ok && staged && refused && partway && text && right == legs && kept == cuts;
    serial_println!(
        ":: UPDATEUI: listed={} staged={} refused={} partway={} text={} sentences={}/{} keeps={}/{} -> {} ::",
        listed, staged as u8, refused as u8, if partway { "kept" } else { "LOST" }, if text { "ok" } else { "bad" }, right, legs, kept, cuts, if pass { "PASS" } else { "FAIL" }
    );
}

/// Owe the pane's service pass `what`, as a press does.
fn owe(what: crate::video::settings::sysimg::Owed) {
    crate::video::settings::sysimg::M.lock().owed = what;
}

/// Is the staged image on the startup partition the one its record describes, with nothing of another stage beside it?
fn staged_whole() -> bool {
    use crate::install::{abimage, abslot};
    let mt = crate::shell::vfs_mount_table();
    let rec = abimage::read_rec(&mt, abslot::STAGE).ok().flatten();
    let Some(want) = rec.as_deref().and_then(|r| abslot::field(r, b"crc")).and_then(abslot::parse_hex) else { return false };
    let p = format!("/boot/{}", abslot::NEW);
    let Ok(st) = mt.stat(&p) else { return false };
    let mut crc = crate::hash::Crc32::new();
    let mut off = 0;
    while off < st.size {
        match mt.read(&p, off, ((st.size - off) as usize).min(CHUNK)) {
            Ok(b) if !b.is_empty() => {
                crc.update(&b);
                off += b.len() as u64;
            }
            _ => return false,
        }
    }
    crc.finish() as u64 == want && [abimage::NXT, abimage::PRV].iter().all(|n| mt.stat(&format!("/boot/{}", n)) == Err(VfsError::NoSuchPath))
}

/// A startup partition in RAM: the change numbered `at` fails; `dead`: and all after it (the power is lost), the failing
/// write landing empty.
#[derive(Clone)]
struct RamBoot {
    files: Vec<(String, Vec<u8>)>,
    at: u32,
    dead: bool,
    n: u32,
}

impl RamBoot {
    fn get_file(&self, name: &str) -> Option<&Vec<u8>> {
        self.files.iter().find(|(n, _)| n == name).map(|(_, b)| b)
    }
    fn step(&mut self) -> Result<(), &'static str> {
        self.n += 1;
        if self.n == self.at || (self.dead && self.n > self.at) { Err("planted") } else { Ok(()) }
    }
    fn land(&mut self, name: &str, b: &[u8]) {
        self.files.retain(|(n, _)| n != name);
        self.files.push((String::from(name), b.to_vec()));
    }
}

impl crate::install::abimage::Esp for RamBoot {
    fn has(&mut self, name: &str) -> Result<bool, &'static str> {
        Ok(self.get_file(name).is_some())
    }
    fn get(&mut self, name: &str) -> Result<Option<Vec<u8>>, &'static str> {
        Ok(self.get_file(name).cloned())
    }
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        let r = self.step();
        if r.is_ok() || self.n == self.at {
            self.land(name, if r.is_ok() { bytes } else { &[] });
        }
        r
    }
    fn mv(&mut self, from: &str, to: &str) -> Result<(), &'static str> {
        if self.get_file(to).is_some() {
            return Err("exists");
        }
        let b = self.get_file(from).cloned().ok_or("not-found")?;
        self.step()?;
        self.files.retain(|(n, _)| n != from);
        self.land(to, &b);
        Ok(())
    }
    fn rm(&mut self, name: &str) -> Result<(), &'static str> {
        if self.get_file(name).is_none() {
            return Ok(());
        }
        self.step()?;
        self.files.retain(|(n, _)| n != name);
        Ok(())
    }
}

/// STAGEKEEP (SR10991): the room table; then the swap over an update staged earlier with each of its changes failing in
/// turn (every file is as it was, or the new update is whole), and with the power lost at each (after the next boot's heal
/// one of the two is staged whole and nothing is left beside it). `(right, asked)`.
fn keeps() -> (u32, u32) {
    use crate::install::abimage::{heal_on, pending, room, swap_on, NXT, ONE_ROOM, PRV, SIDECAR};
    use crate::install::abslot;
    const M: u64 = 1 << 20;
    let (mut right, mut asked) = (0, 0);
    let mut leg = |name: &str, k: u32, ok: bool| {
        asked += 1;
        right += ok as u32;
        if !ok {
            serial_println!("[update] keeps {} {} <- not what was expected", name, k);
        }
    };
    for (k, (got, want)) in [
        (room(Some(300 * M), 130 * M, 130 * M, true, false), Ok(false)),
        (room(Some(50 * M), 130 * M, 130 * M, true, false), Err(ONE_ROOM)),
        (room(Some(50 * M), 130 * M, 130 * M, true, true), Ok(true)),
        (room(Some(50 * M), 130 * M, 130 * M, false, false), Ok(true)),
        (room(Some(50 * M), 0, 130 * M, false, false), Err("esp-full")),
        (room(Some(1 * M), 20 * M, 130 * M, true, true), Err("esp-full")),
        (room(None, 130 * M, 130 * M, true, false), Ok(false)),
    ].into_iter().enumerate() {
        leg("room", k as u32, got == want);
    }
    let f = |n: &str, b: &[u8]| (String::from(n), b.to_vec());
    let (old, new) = (b"stage=1 kelf=0x1 bytes=3 crc=0x00000001\n", b"stage=1 kelf=0x2 bytes=3 crc=0x00000002\n");
    let seed = RamBoot {
        files: alloc::vec![f(abslot::ELF, b"run"), f(abslot::NEW, b"old"), f(NXT, b"new"), f(abslot::STAGE, old), f(SIDECAR, b"src=OLD kelf=0x1\n"), f(abslot::SHUTDOWN, abslot::REC_STAGED)],
        at: 0,
        dead: false,
        n: 0,
    };
    let sorted = |e: &RamBoot| {
        let mut v = e.files.clone();
        v.retain(|(n, _)| n != NXT);
        v.sort();
        v
    };
    let mut swap = |e: &mut RamBoot| swap_on(e, b"", new, b"src=NEW kelf=0x2\n");
    let mut clean = seed.clone();
    let done = swap(&mut clean).is_ok() && clean.get_file(abslot::NEW).is_some_and(|b| b == b"new") && clean.get_file(abslot::STAGE).is_some_and(|b| b == new) && clean.get_file(PRV).is_none() && clean.get_file(NXT).is_none();
    leg("swap", 0, done);
    let steps = clean.n;
    for at in 1..=steps {
        let mut e = RamBoot { at, ..seed.clone() };
        let r = swap(&mut e);
        // the last change is the note: without it the new update is staged all the same
        let ok = if at == steps { r.is_ok() && e.get_file(abslot::NEW).is_some_and(|b| b == b"new") } else { r.is_err() && e.get_file(NXT).is_none() && sorted(&e) == sorted(&seed) };
        leg("failed-step", at, ok);
        let mut e = RamBoot { at, dead: true, ..seed.clone() };
        let _ = swap(&mut e);
        let elf = e.get_file(abslot::ELF).is_some_and(|b| b == b"run") && abslot::decide(e.get_file(abslot::STAGE).map(|b| &b[..]), e.get_file(abslot::SHUTDOWN).map(|b| &b[..])).slot == abslot::Slot::Elf;
        e.at = 0;
        e.dead = false;
        let healed = heal_on(&mut e).is_ok() && pending(&mut e) == Ok(true) && e.get_file(abslot::NEW).is_some_and(|b| b == b"old" || b == b"new");
        let mine = e.get_file(SIDECAR).is_none_or(|s| s.is_empty() || (s.starts_with(b"src=OLD")) == e.get_file(abslot::NEW).is_some_and(|b| b == b"old"));
        leg("power-lost", at, elf && healed && mine && e.get_file(PRV).is_none() && e.get_file(NXT).is_none());
    }
    (right, asked)
}

/// `tests abimage` — stage a copy of the running kernel, assert the record, assert the loader's decision function's
/// four cases, remove the stage; stage it again through [`verb`], assert its line and record, remove that stage.
pub fn abimage_selftest() {
    use crate::install::abimage::{read_rec, unstage, verb};
    use super::kelfwit::{slot_taken, stage};
    use crate::install::abslot::{self, Slot, Why, Write};
    // FIXTURESAFE (SR10275): the fixture stages and unstages the A/B slot, so a pending update of the person's would be
    // dropped by it. With any slot file present it SKIPs and touches nothing.
    if let Some(n) = slot_taken() {
        serial_println!(":: ABIMAGE: -> SKIP reason={} (an image is staged; the fixture leaves it) ::", n);
        return;
    }
    let s = abslot::REC_STAGED;
    let cases: [(&str, Option<&[u8]>, Option<&[u8]>, Slot, Why, Write); 4] = [
        ("unstaged", None, Some(abslot::REC_USER), Slot::Elf, Why::Normal, Write::None),
        ("user", Some(&b"stage=1 kelf=0x1"[..]), Some(abslot::REC_USER), Slot::New, Why::UserRestart, Write::Trial),
        ("trial", Some(&b"stage=1 kelf=0x1"[..]), Some(abslot::REC_TRIAL), Slot::Elf, Why::Fallback, Write::Fallback),
        ("crash", Some(&b"stage=1 kelf=0x1"[..]), Some(s), Slot::Elf, Why::Normal, Write::None),
    ];
    let mut dec_ok = 0u32;
    for (name, st, sh, slot, why, w) in cases {
        let d = abslot::decide(st, sh);
        let ok = d.slot == slot && d.why == why && d.write == w;
        dec_ok += ok as u32;
        serial_println!("[update] abimage case={} slot={} why={} -> {}", name, d.slot.word(), d.why.word(), if ok { "ok" } else { "WRONG" });
    }
    let src = format!("/boot/{}", abslot::ELF);
    if let Some(w) = crate::fs::bootfat::no_update() {
        // This disk's boot partition takes no writes: a stage and the verb both say so, and no slot file appears.
        let mut said = String::new();
        let stage = stage(&src).err();
        verb(&mut |s: &str| said.push_str(s), &[src.as_str()]);
        let none = slot_taken().is_none();
        serial_println!(":: ABIMAGE: boot=refuses-writes decide={}/4 stage_said={} verb_said={} left={} -> {} ::", dec_ok, (stage == Some(w)) as u8, (said == w) as u8, !none as u8, if dec_ok == 4 && stage == Some(w) && said == w && none { "PASS" } else { "FAIL" });
        return;
    }
    let (stage_w, rec_ok, kelf) = match stage(&src) {
        Ok(st) => {
            let mt = crate::shell::vfs_mount_table();
            let rec = read_rec(&mt, abslot::STAGE).ok().flatten(); // fixture: an unreadable record fails the leg
            let shut = read_rec(&mt, abslot::SHUTDOWN).ok().flatten();
            let r = rec.as_deref();
            let ok = abslot::staged(r)
                && r.and_then(|r| abslot::field(r, b"kelf")).and_then(abslot::parse_hex) == Some(st.kelf)
                && r.and_then(|r| abslot::field(r, b"crc")).and_then(abslot::parse_hex) == Some(st.crc as u64)
                && shut.as_deref() == Some(abslot::REC_STAGED)
                && abslot::decide(r, shut.as_deref()).slot == Slot::Elf;
            (String::from("staged"), ok, st.kelf)
        }
        Err(e) => (format!("refused:{}", e), false, 0),
    };
    let cleaned = unstage().is_ok();
    // STAGEVERB (B690): the operator's verb on a copy of the same image — its line names the kelf the record holds.
    let mut said = String::new();
    verb(&mut |s: &str| said.push_str(s), &[src.as_str()]);
    let verb_ok = {
        let mt = crate::shell::vfs_mount_table();
        let rec = read_rec(&mt, abslot::STAGE).ok().flatten(); // fixture: an unreadable record fails the leg
        let r = rec.as_deref();
        let k = r.and_then(|r| abslot::field(r, b"kelf")).and_then(abslot::parse_hex);
        abslot::staged(r) && k.is_some_and(|k| said.contains(&format!("staged kelf={:#x} ", k)))
    };
    serial_println!("[update] abimage verb=stage said=\"{}\" -> {}", said, if verb_ok { "ok" } else { "WRONG" });
    let cleaned = unstage().is_ok() && cleaned;
    let pass = dec_ok == 4 && rec_ok && verb_ok && cleaned;
    serial_println!(
        ":: ABIMAGE: decide={}/4 stage={} kelf={:#x} record={} verb={} unstaged={} -> {} ::",
        dec_ok, stage_w, kelf, if rec_ok { "ok" } else { "bad" }, if verb_ok { "ok" } else { "bad" }, cleaned as u8, if pass { "PASS" } else { "FAIL" }
    );
}

/// Stands in for the LOADER's fallback write (`abslot::Write::Fallback`: `why=fallback`, `STAGE.REC` removed), then the
/// next boot's note. `Some(boot n)` when the note was written.
fn fallback() -> Option<u64> {
    use crate::fs::bootfat::{allows, fat_unlock, Writer};
    use crate::install::{abimage, abslot};
    let mt = crate::shell::vfs_mount_table();
    {
        let _unlock = fat_unlock(Writer::Updater, "fixture: the loader's fallback write");
        if !allows() || abimage::drop_file(&mt, abslot::STAGE).is_err() || abimage::put(&mt, abslot::SHUTDOWN, abslot::REC_FALLBACK).is_err() {
            return None;
        }
    }
    abimage::settle(&mt)
}
