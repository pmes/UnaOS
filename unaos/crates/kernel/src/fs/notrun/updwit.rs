// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Kernel — fs-core
//!
//! `tests updateui` (UPDATEUI B726, NOUPDATEWORDS SR10718): Settings > About > System image, driven through its own latches,
//! and what it tells a person when a stage stops. Compiled into test images only.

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
        t.mount(&format!("/volumes/{}", name), alloc::boxed::Box::new(RamVol { name: String::from(name), files, no }));
    };
    vol("NOIMG", alloc::vec![stamp()], None);
    vol("NOSHA", alloc::vec![elf()], None);
    vol("BUSYVOL", Vec::new(), Some(VfsError::Backend(crate::fs::vfs::BUSY)));
    vol("LOST", Vec::new(), Some(VfsError::Backend("io")));
    vol("BADELF", alloc::vec![elf(), stamp()], None);
    let mut asked: Vec<(String, String)> = Vec::new();
    let mut road = |name: &str, want: String| asked.push((abimage::stage_from_in(&t, name).err().unwrap_or_default(), want));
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
        Ok(self.files.iter().map(|(n, d)| DirEnt { name: n.clone(), kind: NodeKind::File, size: d.len() as u64, mtime: None }).collect())
    }
    fn stat(&self, rel: &str) -> Result<Stat, VfsError> {
        if rel.trim_start_matches('/').is_empty() {
            return Ok(Stat { kind: NodeKind::Dir, size: 0, id: None, mtime: None });
        }
        self.find(rel).map(|d| Stat { kind: NodeKind::File, size: d.len() as u64, id: None, mtime: None }).ok_or(VfsError::NoSuchPath)
    }
    fn read(&self, rel: &str, offset: u64, len: usize) -> Result<Vec<u8>, VfsError> {
        let d = self.find(rel).ok_or(VfsError::NoSuchPath)?;
        let a = (offset as usize).min(d.len());
        Ok(d[a..(a + len).min(d.len())].to_vec())
    }
    fn authorize_read(&self, _rel: &str, _principal: &str) -> Result<(), VfsError> {
        Ok(())
    }
}

/// The fixture's two sticks, read-only in RAM: `/volumes/UPDTEST` (a copy of the running `KERNEL.ELF` + a `SRC.SHA`
/// stamp) and `/volumes/NOSHA` (a kernel and no stamp). Returns the table and the two leaves.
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
    let head = elf[..elf.len().min(64 << 10)].to_vec();
    let stamp = b"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  SRC.TGZ\ncommit 7e57ab1e00000000000000000000000000000000\n".to_vec();
    let (a, b) = (String::from("UPDTEST"), String::from("NOSHA"));
    let mut t = MountTable::new();
    t.mount(&format!("/volumes/{}", a), alloc::boxed::Box::new(RamVol { name: a.clone(), files: alloc::vec![(String::from("KERNEL.ELF"), elf), (String::from("SRC.SHA"), stamp)], no: None }));
    t.mount(&format!("/volumes/{}", b), alloc::boxed::Box::new(RamVol { name: b.clone(), files: alloc::vec![(String::from("KERNEL.ELF"), head)], no: None }));
    Ok((t, [a, b]))
}

/// `tests updateui`: `:: UPDATEUI: listed=1 staged=1 refused=1 text=ok sentences=<n>/<n> -> PASS ::` — the System image pane's model driven
/// through its own latches (`sysimg::pick` / `remove`, run by `sysimg::run_in`, the service pass's body) over two RAM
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
        sysimg::pick(good);
        sysimg::run_in(&t, Some(&vols));
        let after = sysimg::lines()[2] == w;
        let staged = abimage::status().staged.is_some();
        sysimg::stale();
        let (right, legs) = sentences(false);
        serial_println!(":: UPDATEUI: boot=refuses-writes said_before={} said_after={} staged={} sentences={}/{} -> {} ::", before as u8, after as u8, staged as u8, right, legs, if before && after && !staged && right == legs { "PASS" } else { "FAIL" });
        return;
    }
    // (1) the list
    sysimg::stale();
    sysimg::run_in(&t, Some(&vols));
    let (offered, _) = sysimg::listed();
    let listed = offered.len();
    let list_ok = listed == 1 && offered[0] == good;
    // (2) the stage through the pane
    sysimg::pick(good);
    sysimg::run_in(&t, Some(&vols));
    let st = abimage::status();
    let staged = st.staged.as_ref().is_some_and(|s| s.src == good && s.sha == "7e57ab1e");
    let rows1 = sysimg::lines();
    let text1 = rows1[1].starts_with("7e57ab1e from UPDTEST") && rows1[2] == sysimg::NOTE_STAGED;
    // (3) the refusal: no SRC.SHA on the stick; the stage made in (2) is untouched
    sysimg::pick(bad);
    sysimg::run_in(&t, Some(&vols));
    let (_, said) = sysimg::listed();
    let kept = abimage::status().staged.is_some_and(|s| s.src == good);
    let refused = said == NO_STAMP && kept;
    // (4) the loader's fallback (stood in for), the next boot's note, the row
    let n = abimage::fixture_fallback();
    sysimg::run_in(&t, Some(&vols));
    let rows2 = sysimg::lines();
    let text2 = n.is_some() && rows2[1] == "set aside" && rows2[2].starts_with("The staged image did not reach the desktop and was set aside (boot ");
    // (5) Remove
    sysimg::remove();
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
    let pass = list_ok && staged && refused && text && right == legs;
    serial_println!(
        ":: UPDATEUI: listed={} staged={} refused={} text={} sentences={}/{} -> {} ::",
        listed, staged as u8, refused as u8, if text { "ok" } else { "bad" }, right, legs, if pass { "PASS" } else { "FAIL" }
    );
}
