// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel (tests). `tests movecut`: a file moved between two volumes, cut after each step.
//!
//! No verb of this kernel moves across volumes (`mv` refuses, a drag copies), so the mover is a Linux program: it copies in pieces,
//! then deletes its source, and calls no fsync. This does the same through the same mount table, from the boot volume (FAT) to the home folder (UnaFS)
//! and back. A cut is made before each piece, before the delete and after it: the UnaFS mount is dropped and read again from the disk, and for FAT
//! a directory entry that is still held back (`fat::dirent_pending`) counts as not written, which is what a cut would leave. At every cut one
//! whole copy must be there. It does not cut the power of a drive, so what a drive holds in its own cache is not asked. A copy that fails half way is
//! the mover's to see: `errs=` counts the steps that failed here, and there may be none.
//!
//! `:: MOVECUT: to_unafs=<cuts>/<lost> to_fat=<cuts>/<lost> held=<n> errs=0 rename=<errno> -> PASS|FAIL ::`

use crate::fs::vfs::{MountTable, KERNEL_PRINCIPAL as K};
use alloc::vec::Vec;

const FAT: &str = "/boot/MVCUT.TXT";
const UNA: &str = "/home/una/MVCUT.TXT";
const PIECE: usize = 64 * 1024;
const LEN: usize = 5 * PIECE + 777;

struct Leg {
    cuts: u32,
    lost: u32,
    held: u32,
    errs: u32,
}

/// Is `path` whole when only what reached the disk is asked?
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

fn cut(mt: &MountTable, l: &mut Leg, want: &[u8]) {
    let held = crate::fs::fat::dirent_pending(); // asked before anything reads the entry's sector, which writes it out
    crate::fs::unafs::force_remount();
    l.cuts += 1;
    l.held += held as u32;
    let una = whole(mt, UNA, want);
    let fat = !held && whole(mt, FAT, want);
    l.lost += !(una || fat) as u32;
}

fn leg(mt: &MountTable, from: &str, to: &str, want: &[u8]) -> Leg {
    let mut l = Leg { cuts: 0, lost: 0, held: 0, errs: 0 };
    let _ = mt.unlink(to, K);
    l.errs += mt.put_file(from, want, K).is_err() as u32;
    crate::fs::fat::flush_pending_dirent();
    l.errs += mt.put_file(to, &[], K).is_err() as u32;
    for (i, p) in want.chunks(PIECE).enumerate() {
        cut(mt, &mut l, want);
        l.errs += mt.write_all_at(to, (i * PIECE) as u64, p, K).is_err() as u32;
    }
    cut(mt, &mut l, want);
    // The source goes with nothing read or flushed in between, as a program does it: written again first, so that the last piece is new.
    l.errs += mt.write_all_at(to, ((want.len() / PIECE) * PIECE) as u64, &want[want.len() / PIECE * PIECE..], K).is_err() as u32;
    l.errs += mt.unlink(from, K).is_err() as u32;
    cut(mt, &mut l, want);
    let _ = mt.unlink(to, K);
    l
}

pub fn selftest() {
    let mt = crate::fs::bootdisk::live_table();
    if mt.same_volume(FAT, UNA) != Ok(false) || mt.stat(FAT).is_ok() || mt.stat(UNA).is_ok() {
        serial_println!(":: MOVECUT: -> SKIP reason=not-two-volumes ::");
        return;
    }
    let want: Vec<u8> = (0..LEN).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[3]).collect();
    let there = leg(&mt, FAT, UNA, &want);
    let back = leg(&mt, UNA, FAT, &want);
    // What a Linux program is told when it asks to rename across: only EXDEV (-18) makes it copy.
    let _ = mt.put_file(FAT, b"x", K);
    let rename = mt.rename(FAT, UNA, K).map_or_else(|e| super::sys::errno(e, -13), |()| 0);
    let _ = mt.unlink(FAT, K);
    let errs = there.errs + back.errs;
    let pass = there.lost == 0 && back.lost == 0 && errs == 0;
    serial_println!(
        ":: MOVECUT: to_unafs={}/{} to_fat={}/{} held={} errs={} rename={} -> {} ::",
        there.cuts, there.lost, back.cuts, back.lost, there.held + back.held, errs, rename, if pass { "PASS" } else { "FAIL" }
    );
}
