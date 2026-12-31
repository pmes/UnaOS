// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests movecut` (LEDGER SR11054): a file moved between two volumes, cut and refused at each step.
//!
//! No verb of this kernel moves across volumes (`mv` refuses, a drag copies), so the mover is a Linux program: its rename must be answered
//! `EXDEV`, and then it copies in pieces, closes, and deletes its source, with no fsync. (1) A real Linux program asks for the rename, both ways, and exits
//! with the errno (`rename=18/18`). (2) The copy and the delete go through the same mount table as a Linux program's, from a FAT volume named MOVES (a USB stick, which the lane lays; the start volume and other inside disks are read-only) to the home
//! folder (UnaFS) and back, and stop where a cut would stop them: before each piece, after the last one, after the delete. Then the UnaFS mount is dropped and
//! read again from the disk; for FAT a directory entry that is still held back counts as not written. (3) The disk of the new file refuses from
//! one write on, for each write in turn: the mover stops at the first error it is told, and deletes only after none. At every stop one whole copy must be there.
//!
//! (2) and (3) go through the mount table and not through a real `mv`; (4) is BusyBox `mv` itself, uncut.
//!
//! What is not asked: the drive's own cache (no power is cut), and the MacBook's card reader, whose driver holds the last directory entry back
//! (`held=` counts it; no guest has that reader).
//!
//! `:: MOVECUT: rename=18/18 mv=0/0 to_unafs=<cuts>/<lost> to_fat=<cuts>/<lost> refused=<stops>/<lost> unsaid=0 held=0 errs=0 -> PASS|FAIL ::`

use crate::fs::fat::{self, replace::wrhook};
use crate::fs::vfs::{MountTable, VfsError, KERNEL_PRINCIPAL as K};
use alloc::vec::Vec;

core::arch::global_asm!(
    ".pushsection .rodata.movecut,\"a\",@progbits",
    ".global movecut_start",
    ".global movecut_end",
    ".type movecut_start, @object",
    ".type movecut_end, @object",
    "movecut_start:",
    "mov rdi, [rsp+16]", // argv[1], argv[2]
    "mov rsi, [rsp+24]",
    "mov eax, 82", // rename
    "syscall",
    "neg eax",
    "mov edi, eax",
    "mov eax, 231",
    "syscall",
    "ud2",
    "movecut_end:",
    ".size movecut_start, movecut_end - movecut_start",
    ".byte 0",
    ".size movecut_end, 1",
    ".popsection",
);

unsafe extern "C" {
    static movecut_start: u8;
    static movecut_end: u8;
}

const PROG: &str = "/home/una/MOVECUT.LNX";
const FAT: &str = "/volumes/MOVES/MVCUT.TXT";
const UNA: &str = "/home/una/MVCUT.TXT";
const SH: &str = "/apps/PROBE.LNX";
const PIECE: usize = 64 * 1024;
const LEN: usize = 3 * PIECE + 777;

#[derive(Default)]
struct Sum {
    stops: u32,
    lost: u32,
    held: u32,
    errs: u32,
    /// A write was refused by the disk, and the mover was told that all is well.
    unsaid: u32,
}

fn whole(mt: &MountTable, path: &str, want: &[u8]) -> bool {
    let mut off = 0;
    while off < want.len() {
        match mt.read(path, off as u64, PIECE) {
            Ok(b) if !b.is_empty() && want[off..].starts_with(&b) => off += b.len(),
            _ => return false,
        }
    }
    mt.stat(path).is_ok_and(|s| s.size == want.len() as u64)
}

/// The machine stops here: what is on the disks?
fn cut(mt: &MountTable, l: &mut Sum, want: &[u8]) {
    let held = fat::dirent_pending(); // asked before anything reads the entry's sector, which writes it out
    crate::fs::unafs::force_remount();
    l.stops += 1;
    l.held += held as u32;
    l.lost += !(whole(mt, UNA, want) || (!held && whole(mt, FAT, want))) as u32;
}

/// The mover, for its first `steps` steps: make the new file, write each piece, delete the old one. It stops at the first error.
fn mover(mt: &MountTable, from: &str, to: &str, want: &[u8], steps: usize) -> Result<(), VfsError> {
    if steps > 0 {
        mt.put_file(to, &[], K)?;
    }
    for (i, p) in want.chunks(PIECE).enumerate().take(steps.saturating_sub(1)) {
        mt.write_all_at(to, (i * PIECE) as u64, p, K)?;
    }
    if steps > 1 + want.len().div_ceil(PIECE) {
        mt.unlink(from, K)?;
    }
    Ok(())
}

/// The old file whole, no new one.
fn lay(mt: &MountTable, from: &str, to: &str, want: &[u8], l: &mut Sum) {
    for p in [from, to] {
        if mt.stat(p).is_ok() {
            l.errs += mt.unlink(p, K).is_err() as u32;
        }
    }
    l.errs += mt.put_file(from, want, K).is_err() as u32;
    fat::flush_pending_dirent();
}

fn cuts(mt: &MountTable, from: &str, to: &str, want: &[u8]) -> Sum {
    let mut l = Sum::default();
    for steps in 0..=2 + want.len().div_ceil(PIECE) {
        lay(mt, from, to, want, &mut l);
        l.errs += mover(mt, from, to, want, steps).is_err() as u32;
        cut(mt, &mut l, want);
    }
    l
}

/// The new file's disk refuses from write `at` on. `None`: the move has no such write, all are tried.
fn refused_fat(mt: &MountTable, src: fat::BlockSource, want: &[u8], at: u32, l: &mut Sum) -> Option<()> {
    lay(mt, UNA, FAT, want, l);
    wrhook::arm(src, wrhook::CUT, at, None);
    let r = mover(mt, UNA, FAT, want, usize::MAX);
    let hit = wrhook::disarm() > at;
    l.unsaid += (hit && r.is_ok()) as u32;
    cut(mt, l, want);
    hit.then_some(())
}

/// UnaFS refuses to land anything from step `at` on.
fn refused_unafs(mt: &MountTable, want: &[u8], at: usize, l: &mut Sum) {
    lay(mt, FAT, UNA, want, l);
    let last = 2 + want.len().div_ceil(PIECE);
    let a = mover(mt, FAT, UNA, want, at).is_ok();
    let armed = a && crate::fs::unafs::writeheal::refuse_mine(true);
    // The step that is refused, and then the delete if the mover was told Ok.
    let r = match at {
        0 => mt.put_file(UNA, &[], K).map(|_| ()),
        n => want.chunks(PIECE).nth(n - 1).map_or(Ok(()), |p| mt.write_all_at(UNA, ((n - 1) * PIECE) as u64, p, K).map(|_| ())),
    };
    let _ = crate::fs::unafs::writeheal::refuse_mine(false);
    l.errs += !armed as u32;
    if at < last - 1 && r.is_ok() {
        l.unsaid += 1;
        l.errs += mt.unlink(FAT, K).is_err() as u32;
    }
    cut(mt, l, want);
}

fn rename_errno(from: &str, to: &str) -> i64 {
    match super::run_path(PROG, &[PROG, from, to], 10_000, false, &mut |_| {}) {
        Ok(r) => r.exit.parse().unwrap_or(-1),
        Err(_) => -2,
    }
}

/// (4) What a person runs: BusyBox `mv`, as the person who is signed in. The new file is whole and the old one gone, or it says no and the old one is whole.
/// Its exit code; 1000 more when neither holds.
fn real_mv(mt: &MountTable, from: &str, to: &str, want: &[u8], who: &str) -> i64 {
    for p in [from, to] {
        let _ = mt.unlink(p, K);
    }
    if mt.put_file(from, want, who).is_err() {
        return -3;
    }
    let exit = match super::run_path(SH, &["mv", from, to], 30_000, false, &mut |l| serial_println!("[movecut] mv: {}", l)) {
        Ok(r) => r.exit.parse().unwrap_or(-1),
        Err(_) => -2,
    };
    crate::fs::unafs::force_remount();
    let kept = if exit == 0 { whole(mt, to, want) && mt.stat(from).is_err() } else { whole(mt, from, want) };
    if kept { exit } else { exit + 1000 }
}

pub fn selftest() {
    let skip = |why: &str| serial_println!(":: MOVECUT: -> SKIP reason={} ::", why);
    let mt = crate::fs::bootdisk::live_table();
    if mt.same_volume(FAT, UNA) != Ok(false) || [FAT, UNA, PROG].iter().any(|p| mt.stat(p).is_ok()) {
        return skip("no-second-volume-or-the-names-exist");
    }
    let Some(src) = mt.fat_source_of(FAT) else { return skip("not-a-fat") };
    // SAFETY: the two labels bound the bytes assembled above, in the kernel's read-only data.
    let code = unsafe {
        let (a, z) = (&raw const movecut_start, &raw const movecut_end);
        core::slice::from_raw_parts(a, z as usize - a as usize)
    };
    let who = super::sys::who();
    let laid = mt.put_file(PROG, &super::history::elf(code), &who).is_ok() && mt.put_file(FAT, b"x", K).is_ok();
    let there = rename_errno(FAT, "/home/una/MVCUT2.TXT");
    let _ = mt.unlink(FAT, K);
    let back = if mt.put_file(UNA, b"x", &who).is_ok() { rename_errno(UNA, "/volumes/MOVES/MVCUT2.TXT") } else { -3 };
    let _ = mt.unlink(PROG, K);

    let want: Vec<u8> = (0..LEN).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3]).collect();
    let a = cuts(&mt, FAT, UNA, &want);
    let b = cuts(&mt, UNA, FAT, &want);
    let mut r = Sum::default();
    let mut at = 0;
    while at < 200 && refused_fat(&mt, src, &want, at, &mut r).is_some() {
        at += 1;
    }
    for at in 0..=want.len().div_ceil(PIECE) {
        refused_unafs(&mt, &want, at, &mut r);
    }
    let (mv, vm) = (real_mv(&mt, FAT, UNA, &want, &who), real_mv(&mt, UNA, FAT, &want, &who));
    for p in [FAT, UNA] {
        let _ = mt.unlink(p, K);
    }
    let (held, errs) = (a.held + b.held + r.held, a.errs + b.errs + r.errs);
    let pass = laid && there == 18 && back == 18 && mv == 0 && vm == 0 && a.lost + b.lost + r.lost + r.unsaid + errs == 0 && at < 200;
    serial_println!(
        ":: MOVECUT: rename={}/{} mv={}/{} to_unafs={}/{} to_fat={}/{} refused={}/{} unsaid={} held={} errs={} -> {} ::",
        there, back, mv, vm, a.stops, a.lost, b.stops, b.lost, r.stops, r.lost, r.unsaid, held, errs, if pass { "PASS" } else { "FAIL" }
    );
}
