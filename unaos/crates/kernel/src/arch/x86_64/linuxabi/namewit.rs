// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel. `tests linuxnames` (LEDGER SR10795): no answer about a name is older than the change that made it wrong. Each leg asks
//! about its names twice, changes the volume, and asks again; the answer must be the one the volume gives when nothing is kept. First every
//! leg runs with the cache made to trust all it holds: each must then give a wrong answer, or the leg shows nothing. Last, a change
//! in another folder must take nothing away: the answer comes from memory and no folder is read.
//!
//! `:: LINUXNAMES: legs=<n> stale_seen=<n> wrong=<n> unmoved=<n> failed=<n> kept=<0|1> reads=<n> -> PASS|FAIL ::`

use super::{names, sys};
use crate::fs::vfs::{AttrValue, MountTable, NodeKind, VfsError, KERNEL_PRINCIPAL as K};
use alloc::string::String;
use core::sync::atomic::Ordering::Relaxed;

const W: &str = "/var/namewit";
const WHO: &str = "namewit";

type Op = fn(&MountTable) -> Result<(), VfsError>;

fn p(rel: &str) -> String {
    alloc::format!("{}/{}", W, rel)
}

fn make(mt: &MountTable, rel: &str, kind: NodeKind) -> Result<(), VfsError> {
    mt.create(&p(rel), kind, K).map(|_| ())
}

fn mv(mt: &MountTable, a: &str, b: &str) -> Result<(), VfsError> {
    mt.rename(&p(a), &p(b), K)
}

fn owner(mt: &MountTable, rel: &str, who: &str) -> Result<(), VfsError> {
    mt.set_attr(&p(rel), "owner", AttrValue::Str(String::from(who)), K)
}

const LEGS: &[(&str, &[&str], Op)] = &[
    ("create", &["a/n", "a"], |m| make(m, "a/n", NodeKind::File)),
    ("write", &["a/n"], |m| m.write(&p("a/n"), 0, b"seven..", K).map(|_| ())),
    ("rename", &["a/n", "a/two"], |m| mv(m, "a/n", "a/two")),
    ("rename-across", &["a/two", "b/two"], |m| mv(m, "a/two", "b/two")),
    ("folder-renamed", &["b/two", "c/two"], |m| mv(m, "b", "c")),
    ("folder-replaced", &["c/two", "c/x"], |m| {
        make(m, "d", NodeKind::Dir)?;
        make(m, "d/x", NodeKind::File)?;
        mv(m, "c", "old")?;
        mv(m, "d", "c")
    }),
    ("right-taken", &["c/x", "c/none"], |m| owner(m, "c", "another")),
    ("right-given", &["c/x", "c/none"], |m| owner(m, "c", WHO)),
    ("unlink", &["c/x"], |m| m.unlink(&p("c/x"), K)),
    ("file-for-folder", &["old", "old/two"], |m| {
        m.unlink(&p("old/two"), K)?;
        m.remove_dir(&p("old"), K)?;
        make(m, "old", NodeKind::File)
    }),
];

fn clean(mt: &MountTable) {
    for f in ["a/n", "a/two", "b/two", "c/two", "c/x", "d/x", "old/two", "old", "a/far"] {
        let _ = mt.unlink(&p(f), K);
    }
    for d in ["a", "b", "c", "d", "old"] {
        let _ = mt.remove_dir(&p(d), K);
    }
    let _ = mt.remove_dir(W, K);
}

fn lay(mt: &MountTable) -> Result<(), VfsError> {
    clean(mt);
    mt.create(W, NodeKind::Dir, K)?;
    mt.set_attr(W, "owner", AttrValue::Str(String::from(WHO)), K)?;
    make(mt, "a", NodeKind::Dir)?;
    make(mt, "b", NodeKind::Dir)
}

/// All legs once: (legs with a wrong answer, legs that moved no answer, legs whose change failed).
fn round(mt: &MountTable, say: bool) -> (usize, usize, usize) {
    if let Err(e) = lay(mt) {
        serial_println!("[linuxnames] the folders could not be made: {:?}", e);
        return (0, 0, LEGS.len());
    }
    let (mut wrong, mut unmoved, mut failed) = (0, 0, 0);
    for (what, asks, op) in LEGS {
        names::forget();
        let before: alloc::vec::Vec<_> = asks.iter().map(|a| (sys::stat_meta(&p(a), WHO), sys::stat_meta(&p(a), WHO)).1).collect();
        if let Err(e) = op(mt) {
            serial_println!("[linuxnames] leg={} change failed: {:?}", what, e);
            failed += 1;
            continue;
        }
        let (mut bad, mut moved) = (false, false);
        for (a, was) in asks.iter().zip(before) {
            let (got, now) = (sys::stat_meta(&p(a), WHO), sys::ask_meta(&p(a), WHO));
            moved |= now != was;
            if got != now {
                bad = true;
                if say {
                    serial_println!("[linuxnames] leg={} name={} got={:?} now={:?}", what, a, got, now);
                }
            }
        }
        wrong += bad as usize;
        unmoved += !moved as usize;
    }
    (wrong, unmoved, failed)
}

pub fn selftest() {
    let mt = crate::fs::bootdisk::live_table();
    names::STALE.store(true, Relaxed);
    let (stale, _, f0) = round(&mt, false);
    names::STALE.store(false, Relaxed);
    let (wrong, unmoved, f1) = round(&mt, true);
    // `c` is there still; a change in `a` is none of its business.
    names::forget();
    let far = p("c/none");
    let first = sys::stat_meta(&far, WHO);
    let made = make(&mt, "a/far", NodeKind::File).is_ok();
    let (h, r) = (names::HITS.load(Relaxed), names::READS.load(Relaxed));
    let kept = made && first == Err(-2) && sys::stat_meta(&far, WHO) == first && names::HITS.load(Relaxed) > h;
    let reads = names::READS.load(Relaxed) - r;
    clean(&mt);
    names::forget();
    let failed = f0 + f1;
    let pass = stale == LEGS.len() && wrong + unmoved + failed == 0 && kept && reads == 0;
    serial_println!(
        ":: LINUXNAMES: legs={} stale_seen={} wrong={} unmoved={} failed={} kept={} reads={} -> {} ::",
        LEGS.len(), stale, wrong, unmoved, failed, kept as u8, reads, if pass { "PASS" } else { "FAIL" }
    );
}

/// `tests ticketwait` (LEDGER SR10885): a read beside a commit of 3 s, by the old rule (it must be refused, or the fault is not shown) and
/// by the rule as it is.
/// `:: TICKETWAIT: held_ms=3000 old=<busy|answered>/<ms> now=<busy|answered>/<ms> -> PASS|FAIL ::`
#[cfg(feature = "wc")]
pub fn ticketwait() {
    let word = |ok: bool| if ok { "answered" } else { "busy" };
    let (old, old_ms) = crate::fs::unafs::splitwrite::slow_commit_leg(true);
    let (ok, ms) = crate::fs::unafs::splitwrite::slow_commit_leg(false);
    let pass = !old && ok && ms >= 2000;
    serial_println!(":: TICKETWAIT: held_ms=3000 old={}/{} now={}/{} -> {} ::", word(old), old_ms, word(ok), ms, if pass { "PASS" } else { "FAIL" });
}
