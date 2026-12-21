// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FATCHAINSWAP (SR1300): `replace` cut after EVERY sector write, failed at every write (applied
//! and not), Busy at every call, failed / corrupted at every read-back, failed at every barrier,
//! and — in write-cache mode — cut after every write and barrier with EVERY landing of the
//! unflushed cache checked. After each: the independent checker passes (nothing reachable broken,
//! the rest lost), the answer is true of the image, the second file in the same directory sector
//! and the pad file are byte-identical, and a retry on a working device answers Replaced.

mod support;

use fatswap_core::{replace, Answer, BarrierKind, Fault, Freed, KeptWhy, Outcome, UnsureWhy};
use support::*;

const TARGET: [u8; 11] = *b"TARGET  BIN";
const OTHER: [u8; 11] = *b"OTHER   TXT";
const PAD: [u8; 11] = *b"PAD     DAT";
const FILL: [u8; 11] = *b"FILL    DAT";

type Ans = Answer<DevErr>;

struct Shape {
    name: &'static str,
    old_len: usize,
    new_len: usize,
    /// Nearly full: leave exactly this many clusters free.
    spare: Option<usize>,
    /// A concurrent writer sets the entry's size to old_len - 1 at the publish.
    meddle: bool,
}

struct Base {
    img: Img,
    geo: Geo,
    slot: Slot,
    old: Vec<u8>,
    new: Vec<u8>,
    meddled: Vec<u8>,
    other: Vec<u8>,
    pad: Vec<u8>,
    seed: u64,
}

fn build(sh: &Shape) -> Base {
    let (mut img, geo) = format();
    // PAD: clusters 3..=110 with holes at 20, 40, 60, 80, so a claim is not one run.
    let pad_cl: Vec<u32> = (3..=110).filter(|c| c % 20 != 0).collect();
    let pad = pattern(1, pad_cl.len() * 512);
    lay_file(&mut img, &geo, &PAD, &pad_cl, &pad);
    // TARGET at 120.. (a chain past 127 straddles a FAT sector boundary).
    let old = pattern(2, sh.old_len);
    let tcl: Vec<u32> = (120..120 + sh.old_len.div_ceil(512) as u32).collect();
    let slot = lay_file(&mut img, &geo, &TARGET, &tcl, &old);
    // OTHER: a second live entry in the same directory sector.
    let other = pattern(3, 1900);
    lay_file(&mut img, &geo, &OTHER, &[200, 201, 202, 203], &other);
    if let Some(spare) = sh.spare {
        let free = free_clusters(&img, &geo);
        let fill_cl = &free[spare..];
        let zeros = vec![0u8; fill_cl.len() * 512];
        lay_file(&mut img, &geo, &FILL, fill_cl, &zeros);
    }
    let new = pattern(4 + sh.name.len() as u32, sh.new_len);
    let meddled = old[..sh.old_len.saturating_sub(1)].to_vec();
    let seed = 0x5EED_0000 ^ sh.name.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
    Base { img, geo, slot, old, new, meddled, other, pad, seed }
}

fn ram(b: &Base, sh: &Shape) -> Ram {
    let mut r = Ram::new(b.img.clone(), b.geo);
    if sh.meddle {
        r.meddle = Some(sh.old_len as u32 - 1);
    }
    r
}

/// The Fault an answer carries, if any.
fn fault_of(o: &Outcome<DevErr>) -> Option<Fault<DevErr>> {
    match *o {
        Outcome::Replaced { old: Freed::Leaked(f), .. } => Some(f),
        Outcome::Replaced { .. } => None,
        Outcome::Unsure { why: UnsureWhy::Publish(f) | UnsureWhy::Barrier(f) } => Some(f),
        Outcome::Kept { why, new } => match why {
            KeptWhy::ReadEntry(f)
            | KeptWhy::Claim(f)
            | KeptWhy::Write(f)
            | KeptWhy::ReadBack(f)
            | KeptWhy::Barrier(f)
            | KeptWhy::Publish(f) => Some(f),
            _ => match new {
                Freed::Leaked(f) => Some(f),
                Freed::Yes => None,
            },
        },
    }
}

/// The checker passes on `img` and the answer is true of it; the other files are intact.
fn verify(b: &Base, img: &Img, ans: &Ans, meddled: bool, ctx: &str) -> Report {
    let rep = check(img).unwrap_or_else(|e| panic!("{ctx}: checker: {e}"));
    let t = rep.files.get(&TARGET).unwrap_or_else(|| panic!("{ctx}: TARGET missing"));
    let kept_bytes = if meddled { &b.meddled } else { &b.old };
    let ok = match ans.outcome {
        Outcome::Replaced { .. } => *t == b.new,
        Outcome::Kept { .. } => t == kept_bytes,
        Outcome::Unsure { .. } => *t == b.old || *t == b.new,
    };
    assert!(ok, "{ctx}: answer {:?} is not true of the image (TARGET {} bytes)", ans.outcome, t.len());
    assert_eq!(rep.files.get(&OTHER), Some(&b.other), "{ctx}: OTHER changed");
    assert_eq!(rep.files.get(&PAD), Some(&b.pad), "{ctx}: PAD changed");
    rep
}

/// After a Kept or an Unsure, a second replace on a working device answers Replaced (or, only on a
/// volume with fewer free clusters than the new file needs, Kept(Claim(NoSpace)) with no write).
fn retry(b: &Base, img: &Img, ans: &Ans, rep: &Report, ctx: &str) {
    if matches!(ans.outcome, Outcome::Replaced { .. }) {
        return;
    }
    let mut r = Ram::new(img.clone(), b.geo);
    let a = replace(&mut r, b.slot, &b.new);
    let need = b.new.len().div_ceil(512);
    match a.outcome {
        Outcome::Replaced { old: Freed::Yes, .. } => {}
        Outcome::Kept { why: KeptWhy::Claim(Fault::NoSpace), .. } if rep.free < need => {
            assert_eq!(r.writes, 0, "{ctx}: retry NoSpace wrote");
            return;
        }
        o => panic!("{ctx}: retry after {:?} answered {:?}", ans.outcome, o),
    }
    let rep2 = check(&r.medium).unwrap_or_else(|e| panic!("{ctx}: retry checker: {e}"));
    assert_eq!(rep2.files.get(&TARGET), Some(&b.new), "{ctx}: retry TARGET");
    assert_eq!(rep2.files.get(&OTHER), Some(&b.other), "{ctx}: retry OTHER changed");
}

fn one(b: &Base, img: &Img, ans: &Ans, meddled: bool, ctx: &str) {
    let rep = verify(b, img, ans, meddled, ctx);
    retry(b, img, ans, &rep, ctx);
}

fn enumerate(sh: Shape) {
    let b = build(&sh);
    let tag = |s: String| format!("[{} seed={:#x}] {s}", sh.name, b.seed);

    // Clean run: the counts every enumeration ranges over.
    let mut r0 = ram(&b, &sh);
    let a0 = replace(&mut r0, b.slot, &b.new);
    let rep0 = verify(&b, &r0.medium, &a0, r0.meddled, &tag("clean".into()));
    assert_eq!(a0.order, BarrierKind::Durable);
    let (w, c, rd, bar) = (r0.writes, r0.calls, r0.reads, r0.barriers);
    if sh.spare.is_some_and(|spare| spare < sh.new_len.div_ceil(512)) {
        assert!(matches!(a0.outcome, Outcome::Kept { why: KeptWhy::Claim(Fault::NoSpace), new: Freed::Yes }), "{:?}", a0);
        assert_eq!(w, 0, "a refused claim writes nothing");
    } else if sh.meddle {
        assert!(matches!(a0.outcome, Outcome::Kept { why: KeptWhy::Changed(_), new: Freed::Yes }), "{:?}", a0);
        assert_eq!(rep0.lost, 0, "meddle: the new chain was freed");
    } else {
        assert!(matches!(a0.outcome, Outcome::Replaced { old: Freed::Yes, .. }), "{:?}", a0);
        assert_eq!(rep0.lost, 0, "clean replace leaks nothing");
    }
    retry(&b, &r0.medium, &a0, &rep0, &tag("clean".into()));

    // MEDDLE: the concurrent change is never overwritten. Unsure is possible only when the publish
    // call itself failed before the meddle ran (a cut at that call): the core cannot know then.
    let never_replaced = |a: &Ans, meddled: bool, ctx: &str| {
        if sh.meddle {
            assert!(!matches!(a.outcome, Outcome::Replaced { .. }), "{ctx}: meddle answered {:?}", a.outcome);
            assert!(!(meddled && matches!(a.outcome, Outcome::Unsure { .. })), "{ctx}: meddle answered {:?}", a.outcome);
        }
    };

    // Write-through: cut after write k, fail write k (applied / not applied).
    for k in 1..=w {
        let mut r = ram(&b, &sh);
        r.cut_after_write = Some(k);
        let a = replace(&mut r, b.slot, &b.new);
        let ctx = tag(format!("wt cut after write {k}/{w}"));
        never_replaced(&a, r.meddled, &ctx);
        one(&b, &r.medium, &a, r.meddled, &ctx);
        for applied in [false, true] {
            let mut r = ram(&b, &sh);
            r.fail_write = Some((k, applied));
            let a = replace(&mut r, b.slot, &b.new);
            let ctx = tag(format!("wt fail write {k}/{w} applied={applied}"));
            never_replaced(&a, r.meddled, &ctx);
            one(&b, &r.medium, &a, r.meddled, &ctx);
        }
    }
    // Busy at every call: mutates nothing, surfaces as Busy, never as Device or absent.
    for j in 1..=c {
        let mut r = ram(&b, &sh);
        r.busy_call = Some(j);
        let a = replace(&mut r, b.slot, &b.new);
        let ctx = tag(format!("wt busy call {j}/{c}"));
        assert_eq!(fault_of(&a.outcome), Some(Fault::Busy), "{ctx}: {:?}", a.outcome);
        never_replaced(&a, r.meddled, &ctx);
        one(&b, &r.medium, &a, r.meddled, &ctx);
    }
    // Every read-back read: fail and corrupt -> Kept, the entry never touched.
    for j in 1..=rd {
        for corrupt in [false, true] {
            let mut r = ram(&b, &sh);
            if corrupt {
                r.corrupt_read = Some(j);
            } else {
                r.fail_read = Some(j);
            }
            let a = replace(&mut r, b.slot, &b.new);
            let ctx = tag(format!("wt read-back {j}/{rd} corrupt={corrupt}"));
            match a.outcome {
                Outcome::Kept { why: KeptWhy::ReadBack(_) | KeptWhy::Mismatch { .. }, new: Freed::Yes } => {}
                o => panic!("{ctx}: {o:?}"),
            }
            assert_eq!(r.publishes, 0, "{ctx}: published after a bad read-back");
            one(&b, &r.medium, &a, r.meddled, &ctx);
        }
    }
    // Write cache: cut after every write and every barrier, every landing; and failed barriers
    // with the cache left unflushed.
    let cache_run = |setup: &dyn Fn(&mut Ram), what: String| {
        let mut r = ram(&b, &sh);
        r.cache = true;
        setup(&mut r);
        let a = replace(&mut r, b.slot, &b.new);
        let ctx = tag(what);
        never_replaced(&a, r.meddled, &ctx);
        let ls = landings(&r, 256, 64, b.seed);
        assert!(!ls.is_empty());
        for (i, img) in ls.iter().enumerate() {
            one(&b, img, &a, r.meddled, &format!("{ctx} landing {i}/{}", ls.len()));
        }
    };
    for k in 1..=w {
        cache_run(&|r: &mut Ram| r.cut_after_write = Some(k), format!("cache cut after write {k}/{w}"));
    }
    for j in 1..=bar {
        cache_run(&|r: &mut Ram| r.cut_after_barrier = Some(j), format!("cache cut after barrier {j}/{bar}"));
        // A failed barrier leaves the cache unflushed to the end of the run: every landing of it.
        cache_run(&|r: &mut Ram| r.fail_barrier = Some(j), format!("cache fail barrier {j}/{bar}"));
    }

    // Every barrier failing: the first is Kept, the second Unsure.
    for j in 1..=bar {
        let mut r = ram(&b, &sh);
        r.fail_barrier = Some(j);
        let a = replace(&mut r, b.slot, &b.new);
        let ctx = tag(format!("wt fail barrier {j}/{bar}"));
        match (j, a.outcome) {
            (1, Outcome::Kept { why: KeptWhy::Barrier(_), .. }) => {}
            (2, Outcome::Unsure { why: UnsureWhy::Barrier(_) }) => {}
            (_, o) => panic!("{ctx}: {o:?}"),
        }
        one(&b, &r.medium, &a, r.meddled, &ctx);
    }

    // A device that can only promise issue order says so in the answer.
    let mut r = ram(&b, &sh);
    r.kind = BarrierKind::IssueOrderOnly;
    let a = replace(&mut r, b.slot, &b.new);
    assert_eq!(a.order, BarrierKind::IssueOrderOnly);
    assert_eq!(a.outcome, a0.outcome, "same order, same outcome on a working device");
}

#[test]
fn grow() {
    enumerate(Shape { name: "grow", old_len: 5 * 512 - 100, new_len: 13 * 512 - 37, spare: None, meddle: false });
}

#[test]
fn shrink() {
    enumerate(Shape { name: "shrink", old_len: 13 * 512, new_len: 3 * 512 - 200, spare: None, meddle: false });
}

#[test]
fn same_size() {
    enumerate(Shape { name: "same", old_len: 8 * 512, new_len: 8 * 512, spare: None, meddle: false });
}

#[test]
fn unaligned() {
    enumerate(Shape { name: "unaligned", old_len: 777, new_len: 3001, spare: None, meddle: false });
}

#[test]
fn empty_old() {
    enumerate(Shape { name: "empty_old", old_len: 0, new_len: 6 * 512 - 11, spare: None, meddle: false });
}

#[test]
fn empty_new() {
    enumerate(Shape { name: "empty_new", old_len: 6 * 512 - 11, new_len: 0, spare: None, meddle: false });
}

#[test]
fn old_one_cluster() {
    enumerate(Shape { name: "one_cluster", old_len: 300, new_len: 4 * 512, spare: None, meddle: false });
}

#[test]
fn nearly_full_claim_fails() {
    enumerate(Shape { name: "full_nospace", old_len: 2000, new_len: 10 * 512, spare: Some(9), meddle: false });
}

#[test]
fn nearly_full_exact_room() {
    enumerate(Shape { name: "full_exact", old_len: 2000, new_len: 10 * 512, spare: Some(10), meddle: false });
}

#[test]
fn concurrent_change_between_claim_and_publish() {
    enumerate(Shape { name: "meddle", old_len: 9 * 512 - 50, new_len: 4 * 512, spare: None, meddle: true });
}

#[test]
fn not_a_file_writes_nothing() {
    let sh = Shape { name: "label", old_len: 600, new_len: 900, spare: None, meddle: false };
    let b = build(&sh);
    let mut r = Ram::new(b.img.clone(), b.geo);
    let label_slot = (b.slot.0, 0); // slot 0 of the root is the volume label
    let a = replace(&mut r, label_slot, &b.new);
    assert!(matches!(a.outcome, Outcome::Kept { why: KeptWhy::NotAFile, new: Freed::Yes }), "{:?}", a);
    assert_eq!(r.writes, 0);
}

/// The checker is not a constant: it reds a cross-link, an entry naming a free cluster and a FAT
/// copy mismatch, and counts a fragment running into a free cluster as lost.
#[test]
fn checker_goes_red() {
    let sh = Shape { name: "checker", old_len: 3 * 512, new_len: 0, spare: None, meddle: false };
    let b = build(&sh);
    assert!(check(&b.img).is_ok());
    let fat_put = |img: &mut Img, copy: u64, c: u32, v: u32| {
        let off = c as u64 * 4;
        let lba = b.geo.fat_start + copy * b.geo.fat_sz + off / 512;
        let mut s = img.get(lba);
        let w = (off % 512) as usize;
        s[w..w + 4].copy_from_slice(&v.to_le_bytes());
        img.put(lba, s);
    };
    // Entry names a freed cluster.
    let mut i = b.img.clone();
    fat_put(&mut i, 0, 121, 0);
    fat_put(&mut i, 1, 121, 0);
    assert!(check(&i).unwrap_err().contains("free"), "free");
    // Cross-link: TARGET's tail points into OTHER.
    let mut i = b.img.clone();
    for copy in 0..2 {
        fat_put(&mut i, copy, 122, 201);
    }
    assert!(check(&i).is_err(), "cross-link");
    // Copies differ on a reachable cluster.
    let mut i = b.img.clone();
    fat_put(&mut i, 1, 120, 0x0FFF_FFFF);
    assert!(check(&i).unwrap_err().contains("differ"), "copies");
    // An unreachable fragment that runs into a free cluster is lost, not an error.
    let mut i = b.img.clone();
    fat_put(&mut i, 0, 500, 501);
    let rep = check(&i).expect("a lost fragment is not an error");
    assert_eq!(rep.lost, 1);
}
