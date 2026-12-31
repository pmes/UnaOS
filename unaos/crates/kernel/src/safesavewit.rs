//! CHARTER: Kernel — kernel-by-ruling (R90: the witness of the programs' saves under a power cut: `tests safesave`)
// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SAFESAVE: no program loses a file when the power goes during a save. Each program of [`SAVES`] is run as the person at the desk,
//! `<program> savedrill <file> <bytes>` (vein_ring3's `drill.rs`): it makes its own save over a file that is there. The power goes at
//! the first write to the disk, then at the second, and so on until a run is not cut any more; each time the volume is mounted from
//! what the disk has, and the file must be whole, the old one or the new one, and the new one if the program said "saved". The last
//! run must leave the new file and nothing beside it. An append may lose its own record, never an earlier one. On the person's own
//! volume and on the removable FAT disk.
//!
//! Wire: `:: SAFESAVE: unafs: <program>=<ok|FAIL|not-run> cuts=<n> ... fat: ... -> <PASS|FAIL|NOT RUN reason=...> ::`

use crate::arch::syscall::{self as sc, BgPoll};
use crate::fs::fat::{self, replace::wrhook, BlockSource};
use crate::fs::unafs::powercut;
use crate::fs::vfs::MountTable;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

const LEAF: &str = "SAVEDRIL.TXT";
/// The program, and whether it saves on a FAT too (Holocron keeps secrets on the person's own volume only).
const SAVES: [(&str, &str, bool); 6] = [
    ("library", "/apps/FILES.ELF", true),
    ("una", "/apps/UNA.ELF", true),
    ("aether", "/apps/AETHER.ELF", true),
    ("midden", "/apps/MIDDEN.ELF", true),
    ("stria", "/apps/STRIA.ELF", true),
    ("holocron", "/apps/HOLOCRON.ELF", false),
];
/// More than one request of the older write call holds (32 KiB): a save in pieces.
const NEW: usize = 40_000;
const RECORD: usize = 700;
const CUTS_MAX: u32 = 3000;
const RUN_MS: u64 = 60_000;

/// As `drill.rs` makes it.
fn text(n: usize) -> Vec<u8> {
    (0..n).map(|i| if i % 19 == 18 { b'\n' } else { b'A' + (i % 19) as u8 }).collect()
}
fn old() -> Vec<u8> {
    (0..9000).map(|i| if i % 23 == 7 || i == 8999 { b'\n' } else { b'a' + (i % 23) as u8 }).collect()
}

fn whole(mt: &MountTable, p: &str) -> Option<Vec<u8>> {
    let st = mt.stat(p).ok()?;
    mt.read(p, 0, st.size as usize).ok().filter(|b| b.len() as u64 == st.size)
}

/// Where the power goes.
#[derive(Clone, Copy)]
enum Disk {
    Unafs,
    Fat(BlockSource),
}

impl Disk {
    fn cut_at(self, k: u32) {
        match self {
            Disk::Unafs => powercut::arm(k),
            Disk::Fat(src) => wrhook::arm(src, wrhook::CUT, k, None),
        }
    }
    /// The power is back and the volume is mended as at its next mount. How many writes there were.
    fn mend(self) -> Result<u32, String> {
        match self {
            Disk::Unafs => Ok(powercut::mend()),
            Disk::Fat(src) => {
                let n = wrhook::disarm();
                let fs = fat::mount_source(src).map_err(|e| format!("mount {:?}", e))?;
                if fs.resolve_duplicates("fixture").skipped { Err(String::from("not mended")) } else { Ok(n) }
            }
        }
    }
}

/// The program to its end: did it say "saved"?
fn run(bytes: &[u8], argv: &[&str]) -> Result<bool, String> {
    let (pid, slot, _) = sc::spawn_user_image_bg_argv(bytes, argv).map_err(String::from)?;
    let t0 = crate::arch::ms();
    loop {
        match sc::bg_poll(pid, false) {
            BgPoll::Running if crate::arch::ms().saturating_sub(t0) < RUN_MS => crate::arch::sched::yield_now(),
            BgPoll::Running => {
                sc::bg_kill(pid, slot);
                let _ = sc::bg_poll(pid, true);
                return Err(String::from("it did not end"));
            }
            BgPoll::Exited(s) => {
                let _ = sc::bg_poll(pid, true);
                return Ok(s == 0);
            }
            _ => return Err(String::from("it faulted")),
        }
    }
}

/// What a file may be after a cut.
fn good(append: bool, was: &[u8], new: &[u8], now: &[u8]) -> bool {
    if append { now.strip_prefix(was).is_some_and(|t| new.starts_with(t)) } else { now == was || now == new }
}

struct Place<'a> {
    mt: &'a MountTable,
    disk: Disk,
    dir: &'a str,
    who: &'a str,
}

/// One program, cut at each write in turn: how many cuts, and what went wrong first.
fn sweep(p: &Place, elf: &str, append: bool) -> (u32, Option<String>) {
    let Some(bytes) = whole(p.mt, elf) else { return (0, Some(String::from("not-run: it is not on this volume"))) };
    let file = format!("{}/{}", p.dir, LEAF);
    let (was, new) = (old(), text(if append { RECORD } else { NEW }));
    let n = format!("{}", new.len());
    let argv = ["drill", if append { "appenddrill" } else { "savedrill" }, file.as_str(), n.as_str()];
    for k in 0..CUTS_MAX {
        if p.mt.put_file(&file, &was, p.who).is_err() || whole(p.mt, &file).as_ref() != Some(&was) {
            return (k, Some(format!("k={} not-run: the old file could not be written", k)));
        }
        p.disk.cut_at(k);
        let said = run(&bytes, &argv);
        let writes = match p.disk.mend() {
            Ok(n) => n,
            Err(e) => return (k, Some(format!("k={} {}", k, e))),
        };
        let now = whole(p.mt, &file);
        let cut = writes > k;
        let ok = match (&now, &said) {
            (Some(now), Ok(saved)) => {
                let done = now.len() == if append { was.len() + new.len() } else { new.len() };
                // On the FAT the cut writes are dropped and not refused, so there a cut program may well believe that it saved.
                good(append, &was, &new, now) && (done || cut && (!saved || matches!(p.disk, Disk::Fat(_))))
            }
            _ => false,
        };
        if !ok {
            return (k, Some(format!("k={} writes={} said={:?} the file has {:?} bytes (old {}, new {})", k, writes, said, now.map(|v| v.len()), was.len(), new.len())));
        }
        if !cut {
            let beside: Vec<String> = p.mt.read_dir(p.dir).unwrap_or_default().into_iter().map(|e| e.name).filter(|n| n != "." && n != ".." && !n.eq_ignore_ascii_case(LEAF)).collect();
            return (k, (!beside.is_empty() || said != Ok(true)).then(|| format!("whole run: said={:?} left beside={:?}", said, beside)));
        }
        if append {
            // The next append after the cut: the earlier records and it, each on a line of its own.
            let again = run(&bytes, &argv);
            let end = whole(p.mt, &file).unwrap_or_default();
            let torn = now.as_ref().is_some_and(|v| v.last() != Some(&b'\n'));
            let at = now.as_ref().map_or(0, |v| v.len()) + torn as usize;
            if again != Ok(true) || !end.starts_with(&was) || end.get(at..) != Some(&new[..]) {
                return (k, Some(format!("k={} the append after the cut: said={:?} {} bytes torn={}", k, again, end.len(), torn)));
            }
        }
    }
    (CUTS_MAX, Some(String::from("it never came to a run without a cut")))
}

pub fn selftest() {
    let not_run = |why: &str| serial_println!(":: SAFESAVE: -> NOT RUN reason={} ::", why);
    if !powercut::CAN {
        return not_run("this image cannot cut the disk: UNAOS_ZENBOOK_ONLY=safesave builds one that can");
    }
    let mt = crate::shell::vfs_mount_table();
    let Some((who, home)) = crate::nativefilewit::home() else { return not_run("nobody is logged in, and a program that is nobody's may write nowhere") };
    let fat = crate::fs::removable::mounted_names().into_iter().find_map(|n| {
        let s = crate::fs::removable::source_named(&n)?;
        fat::mount_source(s).ok()?.write_veto().is_none().then(|| (format!("/volumes/{}", n), s))
    });
    let Some((stick, src)) = fat else { return not_run("no removable FAT disk that can be written") };
    if mt.stat(&home).map_or(true, |s| s.id.is_none()) {
        return not_run("the home is not on a UnaFS volume");
    }
    let (mut line, mut bad, mut missing) = (String::new(), false, false);
    for (vol, disk, at) in [("unafs", Disk::Unafs, &home), ("fat", Disk::Fat(src), &stick)] {
        let mut fx = match crate::fs::fixture::Fx::open_as(&mt, at, "SAFESAVE", &who) {
            Ok(fx) => fx,
            Err(why) => return not_run(&why),
        };
        let dir = String::from(fx.dir());
        let p = Place { mt: &mt, disk, dir: &dir, who: &who };
        line.push_str(&format!("{}: ", vol));
        let saves = SAVES.iter().filter(|s| s.2 || vol == "unafs").map(|s| (s.0, s.1, false));
        for (name, elf, append) in saves.chain([("append", SAVES[0].1, true)]) {
            let t0 = crate::arch::ms();
            let (cuts, why) = sweep(&p, elf, append);
            let word = match &why {
                None => "ok",
                Some(w) if w.contains("not-run") => { missing = true; "not-run" }
                Some(_) => { bad = true; "FAIL" }
            };
            serial_println!("[safesave] {} {} {} cuts={} ms={} {}", vol, name, word, cuts, crate::arch::ms().saturating_sub(t0), why.unwrap_or_default());
            line.push_str(&format!("{}={} cuts={} ", name, word, cuts));
        }
        fx.own_tree(&mt);
        fx.close(&mt);
    }
    let end = if bad { "FAIL" } else if missing { "NOT RUN reason=a leg did not run" } else { "PASS" };
    serial_println!(":: SAFESAVE: {}-> {} ::", line, end);
}
