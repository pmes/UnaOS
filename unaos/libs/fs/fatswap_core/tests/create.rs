// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FATCREATE (SR1307): `create` — a first save of an ABSENT name — cut after EVERY sector write,
//! failed at every write (applied and not), Busy at every call, failed / corrupted at every read-back,
//! failed at every barrier, and in write-cache mode cut after every write and barrier with EVERY
//! landing of the unflushed cache checked; each also on an IssueOrderOnly device. After each: the
//! independent checker passes with ONLY the expected names on the volume (the base names, plus the
//! asked name or nothing), every base file byte-identical, the asked name absent or exactly the new
//! bytes as the answer says, and a retry on a working device answers Created.

mod support;

use std::collections::BTreeMap;

use fatswap_core::{create, BarrierKind, CreateAnswer, CreateKept, CreateOutcome, Fault, Freed, UnsureWhy};
use support::*;

const LONG: &str = "Existing long file name.txt"; // 27 units: 3 components + short
const NAME40: &str = "Quarterly report for the north region.md"; // 40 units: 4 components + short
const NAME30: &str = "Holiday photos index list.html"; // 30 units: 3 components + short
const NAME20: &str = "Meeting minutes.text"; // 20 units: 2 components + short
const THIEF: &str = "THIEF.BIN";

type Ans = CreateAnswer<Slot, DevErr>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expect {
    Created,
    NoSpace,
    Present,
    NoRoom,
    Disturbed,
}

#[derive(Clone)]
struct Shape {
    name: &'static str,
    target: &'static str,
    len: usize,
    /// Fill the root with empty 8.3 files until exactly this many slots are free.
    free_left: Option<usize>,
    /// Nearly full: leave exactly this many clusters free.
    spare: Option<usize>,
    /// After the fill, delete (0xE5) the root slots in this inclusive range: a run lands in
    /// tombstones with live entries after it, so no 0x00 terminator can hide a landed short entry.
    holes: Option<(usize, usize)>,
    /// Lay an orphan component run (checksum of the target's short field) right before the first free slot.
    orphan: bool,
    meddle: u8,
    steal: bool,
    tamper: bool,
    expect: Expect,
    /// Barriers the clean run issues.
    barriers: u32,
}

fn shape(name: &'static str, target: &'static str, len: usize, barriers: u32) -> Shape {
    Shape {
        name,
        target,
        len,
        free_left: None,
        holes: None,
        spare: None,
        orphan: false,
        meddle: 0,
        steal: false,
        tamper: false,
        expect: Expect::Created,
        barriers,
    }
}

struct Base {
    img: Img,
    geo: Geo,
    names: BTreeMap<String, Vec<u8>>,
    allowed: Vec<String>,
    new: Vec<u8>,
    meddle_bytes: Vec<u8>,
    seed: u64,
}

fn build(sh: &Shape) -> Base {
    let (mut img, geo) = format();
    // PAD: clusters 3..=110 with holes at 20, 40, 60, 80, so a claim is not one run.
    let pad_cl: Vec<u32> = (3..=110).filter(|c| c % 20 != 0).collect();
    lay_named(&mut img, &geo, "PAD.DAT", &pad_cl, &pattern(1, pad_cl.len() * 512));
    lay_named(&mut img, &geo, "OTHER.TXT", &[200, 201, 202, 203], &pattern(3, 1900));
    // The root is two clusters (32 slots): a run can cross a sector without growing.
    set_chain(&mut img, &geo, &[ROOT, 500]);
    // A long-named file, laid by `create` itself on a working device (slots 3..=6).
    let mut r = Ram::new(img, geo);
    let a = create(&mut r, 0, LONG, &pattern(5, 700));
    assert!(matches!(a.outcome, CreateOutcome::Created { .. }), "setup: {a:?}");
    img = r.medium;
    if let Some(spare) = sh.spare {
        let free = free_clusters(&img, &geo);
        let fill = &free[spare..];
        lay_named(&mut img, &geo, "FULL.DAT", fill, &vec![0u8; fill.len() * 512]);
    }
    if let Some(left) = sh.free_left {
        let total = root_slots(&img, &geo).len();
        let mut n = 0;
        while total - try_first_free(&img, &geo).unwrap_or(total) > left {
            lay_named(&mut img, &geo, &format!("FILL{n:02}.DAT"), &[], &[]);
            n += 1;
        }
    }
    if let Some((a, z)) = sh.holes {
        let slots = root_slots(&img, &geo);
        for &at in &slots[a..=z] {
            let mut sec = img.get(at.0);
            sec[at.1] = 0xE5;
            img.put(at.0, sec);
        }
    }
    if sh.orphan {
        let at = first_free(&img, &geo);
        let slots = root_slots(&img, &geo);
        let short = field_83(sh.target).expect("orphan shape uses an 8.3 target");
        for (k, e) in lfn_slots("Ghost name here", &short).iter().enumerate() {
            put_slot(&mut img, slots[at + k], e);
        }
    }
    // Freed directory leftovers in the free clusters a claim takes first.
    fill_stale(&mut img, &geo, 3..=400);
    let rep = check(&img).expect("base image checks");
    let names = rep.names.clone();
    let mut allowed: Vec<String> = names.keys().cloned().collect();
    allowed.push(sh.target.to_string());
    if sh.steal {
        allowed.push(THIEF.to_string());
    }
    let new = pattern(40 + sh.name.len() as u32, sh.len);
    let seed = 0xC4EA_0000 ^ sh.name.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(b as u64));
    Base { img, geo, names, allowed, new, meddle_bytes: pattern(77, 1000), seed }
}

fn ram(b: &Base, sh: &Shape) -> Ram {
    let mut r = Ram::new(b.img.clone(), b.geo);
    if sh.meddle != 0 {
        r.meddle_name = Some((sh.meddle, sh.target.to_string(), b.meddle_bytes.clone()));
    }
    if sh.steal {
        r.steal = Some(THIEF.to_string());
    }
    r.tamper = sh.tamper;
    r
}

fn fault_of(o: &CreateOutcome<Slot, DevErr>) -> Option<Fault<DevErr>> {
    use CreateKept as K;
    match *o {
        CreateOutcome::Created { .. } => None,
        CreateOutcome::Unsure { why: UnsureWhy::Publish(f) | UnsureWhy::Barrier(f) } => Some(f),
        CreateOutcome::Kept { why, new } => match why {
            K::Lookup(f)
            | K::Claim(f)
            | K::Write(f)
            | K::ReadBack(f)
            | K::Barrier(f)
            | K::Link(f)
            | K::Stage(f)
            | K::StageBarrier(f)
            | K::Publish(f) => Some(f),
            _ => match new {
                Freed::Leaked(f) => Some(f),
                Freed::Yes => None,
            },
        },
    }
}

fn target_of(rep: &Report, target: &str) -> Option<Vec<u8>> {
    rep.names.iter().find(|(k, _)| k.eq_ignore_ascii_case(target)).map(|(_, v)| v.clone())
}

/// Only the expected names; every base file byte-identical; the answer is true of the image.
fn verify(b: &Base, sh: &Shape, img: &Img, ans: &Ans, meddled: bool, ctx: &str) -> Report {
    let rep = check_names(img, &b.allowed).unwrap_or_else(|e| panic!("{ctx}: checker: {e}"));
    for (k, v) in &b.names {
        assert_eq!(rep.names.get(k), Some(v), "{ctx}: base file {k:?} changed");
    }
    if matches!(ans.outcome, CreateOutcome::Created { .. } | CreateOutcome::Kept { why: CreateKept::Present { .. }, .. }) {
        assert_eq!(rep.mirror_tails, 0, "{ctx}: a FAT mirror mismatch under {:?}", ans.outcome);
    }
    let t = target_of(&rep, sh.target);
    if meddled {
        assert!(matches!(ans.outcome, CreateOutcome::Kept { why: CreateKept::Present { .. }, .. }), "{ctx}: meddled, answered {:?}", ans.outcome);
        assert_eq!(t.as_ref(), Some(&b.meddle_bytes), "{ctx}: someone else's file was touched");
        return rep;
    }
    let ok = match ans.outcome {
        CreateOutcome::Created { .. } => t.as_ref() == Some(&b.new),
        CreateOutcome::Kept { why: CreateKept::Present { .. }, .. } => t.is_some() && t.as_ref() != Some(&b.new),
        CreateOutcome::Kept { .. } => t.is_none(),
        CreateOutcome::Unsure { .. } => t.is_none() || t.as_ref() == Some(&b.new),
    };
    assert!(ok, "{ctx}: answer {:?} is not true of the image (target {:?} bytes)", ans.outcome, t.map(|v| v.len()));
    rep
}

/// After a Kept or an Unsure, a create on a working device answers Created; or Kept(Present) when an
/// Unsure had landed (exactly the new bytes) or someone else made the name; or Kept(Claim(NoSpace))
/// on a volume that cannot hold the file and a directory cluster.
fn retry(b: &Base, sh: &Shape, img: &Img, ans: &Ans, rep: &Report, ctx: &str) {
    if matches!(ans.outcome, CreateOutcome::Created { .. }) {
        return;
    }
    let mut r = Ram::new(img.clone(), b.geo);
    let a = create(&mut r, 0, sh.target, &b.new);
    let need = b.new.len().div_ceil(512) + 1;
    match a.outcome {
        CreateOutcome::Created { .. } => {}
        CreateOutcome::Kept { why: CreateKept::Present { .. }, new: Freed::Yes } => {
            let t = target_of(rep, sh.target);
            assert!(t.as_ref() == Some(&b.new) || t.as_ref() == Some(&b.meddle_bytes), "{ctx}: retry Present over {:?}", t.map(|v| v.len()));
            return;
        }
        CreateOutcome::Kept { why: CreateKept::Claim(Fault::NoSpace), new: Freed::Yes } if rep.free < need => return,
        o => panic!("{ctx}: retry after {:?} answered {:?}", ans.outcome, o),
    }
    let rep2 = check_names(&r.medium, &b.allowed).unwrap_or_else(|e| panic!("{ctx}: retry checker: {e}"));
    assert_eq!(target_of(&rep2, sh.target).as_ref(), Some(&b.new), "{ctx}: retry target");
    for (k, v) in &b.names {
        assert_eq!(rep2.names.get(k), Some(v), "{ctx}: retry base file {k:?} changed");
    }
}

fn one(b: &Base, sh: &Shape, img: &Img, ans: &Ans, meddled: bool, ctx: &str) {
    let rep = verify(b, sh, img, ans, meddled, ctx);
    retry(b, sh, img, ans, &rep, ctx);
}

fn enumerate(sh: Shape) {
    let b = build(&sh);
    let tag = |s: String| format!("[{} seed={:#x}] {s}", sh.name, b.seed);

    // Clean run: the counts every enumeration ranges over.
    let mut r0 = ram(&b, &sh);
    let a0 = create(&mut r0, 0, sh.target, &b.new);
    let rep0 = verify(&b, &sh, &r0.medium, &a0, r0.meddled, &tag("clean".into()));
    assert_eq!(a0.order, BarrierKind::Durable);
    let (w, c, rd, bar) = (r0.writes, r0.calls, r0.reads, r0.barriers);
    match sh.expect {
        Expect::Created => {
            assert!(matches!(a0.outcome, CreateOutcome::Created { .. }), "{a0:?}");
            assert_eq!(rep0.lost, 0, "a clean create leaks nothing");
            assert_eq!(bar, sh.barriers, "barrier count for this shape");
        }
        Expect::NoSpace => {
            assert!(matches!(a0.outcome, CreateOutcome::Kept { why: CreateKept::Claim(Fault::NoSpace), new: Freed::Yes }), "{a0:?}");
            assert_eq!(rep0.lost, 0);
        }
        Expect::Present => {
            assert!(matches!(a0.outcome, CreateOutcome::Kept { why: CreateKept::Present { .. }, new: Freed::Yes }), "{a0:?}");
            assert_eq!(rep0.lost, 0, "the claimed chain was freed");
        }
        Expect::NoRoom => {
            assert!(matches!(a0.outcome, CreateOutcome::Kept { why: CreateKept::NoRoom, new: Freed::Yes }), "{a0:?}");
            assert_eq!(rep0.lost, 0);
        }
        Expect::Disturbed => {
            assert!(matches!(a0.outcome, CreateOutcome::Kept { why: CreateKept::Disturbed, new: Freed::Yes }), "{a0:?}");
        }
    }
    retry(&b, &sh, &r0.medium, &a0, &rep0, &tag("clean".into()));

    for kind in [BarrierKind::Durable, BarrierKind::IssueOrderOnly] {
        let k_tag = if kind == BarrierKind::Durable { "" } else { " ioo" };
        let run = |setup: &dyn Fn(&mut Ram), what: String| -> (Ram, Ans, String) {
            let mut r = ram(&b, &sh);
            r.kind = kind;
            setup(&mut r);
            let a = create(&mut r, 0, sh.target, &b.new);
            let ctx = tag(format!("{what}{k_tag}"));
            assert_eq!(a.order, kind, "{ctx}: the answer's order");
            (r, a, ctx)
        };
        // Write-through: cut after write k, fail write k (applied / not applied).
        for k in 1..=w {
            let (r, a, ctx) = run(&|r: &mut Ram| r.cut_after_write = Some(k), format!("wt cut after write {k}/{w}"));
            one(&b, &sh, &r.medium, &a, r.meddled, &ctx);
            for applied in [false, true] {
                let (r, a, ctx) = run(&|r: &mut Ram| r.fail_write = Some((k, applied)), format!("wt fail write {k}/{w} applied={applied}"));
                one(&b, &sh, &r.medium, &a, r.meddled, &ctx);
            }
        }
        // Busy at every call: mutates nothing, surfaces as Busy.
        for j in 1..=c {
            let (r, a, ctx) = run(&|r: &mut Ram| r.busy_call = Some(j), format!("wt busy call {j}/{c}"));
            let busy_free = matches!(a.outcome, CreateOutcome::Kept { new: Freed::Leaked(Fault::Busy), .. });
            assert!(fault_of(&a.outcome) == Some(Fault::Busy) || busy_free, "{ctx}: Busy must surface: {:?}", a.outcome);
            one(&b, &sh, &r.medium, &a, r.meddled, &ctx);
        }
    }

    // Every read-back read: fail and corrupt -> Kept, nothing published.
    for j in 1..=rd {
        for corrupt in [false, true] {
            let mut r = ram(&b, &sh);
            if corrupt {
                r.corrupt_read = Some(j);
            } else {
                r.fail_read = Some(j);
            }
            let a = create(&mut r, 0, sh.target, &b.new);
            let ctx = tag(format!("wt read-back {j}/{rd} corrupt={corrupt}"));
            match a.outcome {
                CreateOutcome::Kept {
                    why: CreateKept::ReadBack(_) | CreateKept::Mismatch { .. } | CreateKept::ZeroMismatch { .. },
                    new: Freed::Yes,
                } => {}
                o => panic!("{ctx}: {o:?}"),
            }
            assert_eq!(r.publishes + r.stages, 0, "{ctx}: staged or published after a bad read-back");
            one(&b, &sh, &r.medium, &a, r.meddled, &ctx);
        }
    }

    // Write cache: cut after every write and every barrier, every landing; failed barriers with the
    // cache left unflushed.
    let cache_run = |setup: &dyn Fn(&mut Ram), what: String| {
        let mut r = ram(&b, &sh);
        r.cache = true;
        setup(&mut r);
        let a = create(&mut r, 0, sh.target, &b.new);
        let ctx = tag(what);
        let ls = landings(&r, 256, 64, b.seed);
        assert!(!ls.is_empty());
        for (i, img) in ls.iter().enumerate() {
            one(&b, &sh, img, &a, r.meddled, &format!("{ctx} landing {i}/{}", ls.len()));
        }
    };
    for k in 1..=w {
        cache_run(&|r: &mut Ram| r.cut_after_write = Some(k), format!("cache cut after write {k}/{w}"));
    }
    for j in 1..=bar {
        cache_run(&|r: &mut Ram| r.cut_after_barrier = Some(j), format!("cache cut after barrier {j}/{bar}"));
        cache_run(&|r: &mut Ram| r.fail_barrier = Some(j), format!("cache fail barrier {j}/{bar}"));
    }

    // Every barrier failing (write-through): 1 -> Kept(Barrier); the last of a Created run ->
    // Unsure; one between them (barrier S) -> Kept(StageBarrier).
    let created = matches!(a0.outcome, CreateOutcome::Created { .. });
    for j in 1..=bar {
        let mut r = ram(&b, &sh);
        r.fail_barrier = Some(j);
        let a = create(&mut r, 0, sh.target, &b.new);
        let ctx = tag(format!("wt fail barrier {j}/{bar}"));
        match (j, a.outcome) {
            (1, CreateOutcome::Kept { why: CreateKept::Barrier(_), .. }) => {}
            (j, CreateOutcome::Unsure { why: UnsureWhy::Barrier(_) }) if j == bar && created && j > 1 => {}
            (j, CreateOutcome::Kept { why: CreateKept::StageBarrier(_), .. }) if j > 1 && !(j == bar && created) => {}
            (_, o) => panic!("{ctx}: {o:?}"),
        }
        one(&b, &sh, &r.medium, &a, r.meddled, &ctx);
    }

    // Same order, same outcome on an IssueOrderOnly device.
    let mut r = ram(&b, &sh);
    r.kind = BarrierKind::IssueOrderOnly;
    let a = create(&mut r, 0, sh.target, &b.new);
    assert_eq!(a.order, BarrierKind::IssueOrderOnly);
    assert_eq!(a.outcome, a0.outcome, "same order, same outcome on a working device");
}

#[test]
fn small_file() {
    enumerate(shape("small", "SMALL.TXT", 300, 2));
}

#[test]
fn multi_cluster_file() {
    enumerate(shape("multi", "MULTI.BIN", 13 * 512 - 37, 2));
}

#[test]
fn empty_file() {
    enumerate(shape("empty", "EMPTY.DAT", 0, 2));
}

/// A 5-slot run at slots 14..=18: two components in the first root cluster, two and the short entry
/// in the second. Stage + barrier S + commit: 3 barriers.
#[test]
fn lfn_run_spans_a_sector_boundary() {
    enumerate(Shape { free_left: Some(18), ..shape("lfn_span", NAME40, 2000, 3) });
}

/// The same 5-slot run across the sector boundary, but into DELETED slots 14..=18 of a full root, with
/// live entries after it: a landing of the short entry's sector without the staged sector would show
/// the file under its alias (mutation C7 makes exactly that red).
#[test]
fn lfn_run_spans_a_sector_boundary_in_tombstones() {
    enumerate(Shape { free_left: Some(0), holes: Some((14, 18)), ..shape("lfn_span_holes", NAME40, 2000, 3) });
}

/// A full root whose LAST slot is deleted and a 5-slot name: the run starts in that tombstone (the old
/// tail cluster) and continues into the grown cluster, where the short entry lands; with no 0x00 in
/// front, a lost staged sector would show the alias.
#[test]
fn growth_run_from_a_tombstone() {
    enumerate(Shape { free_left: Some(0), holes: Some((31, 31)), ..shape("grow_lfn_hole", NAME40, 1500, 3) });
}

/// A 3-slot run inside one sector: one write, no barrier S.
#[test]
fn lfn_run_inside_one_sector() {
    enumerate(shape("lfn_insector", NAME20, 900, 2));
}

#[test]
fn one_free_slot_short_name() {
    enumerate(Shape { free_left: Some(1), ..shape("one_slot_83", "ONE.TXT", 1200, 2) });
}

/// One free slot and a 5-slot name: the directory grows by one cluster and the run starts in the
/// old tail's last slot and continues into the new cluster (a cluster boundary).
#[test]
fn one_free_slot_long_name_grows() {
    enumerate(Shape { free_left: Some(1), ..shape("one_slot_lfn", NAME40, 1500, 3) });
}

/// A full directory: grow by one zeroed cluster (claimed from STALE leftovers), the entry alone in it.
#[test]
fn full_directory_grows_short_name() {
    enumerate(Shape { free_left: Some(0), ..shape("full_83", "FULL1.TXT", 2500, 2) });
}

/// A full directory and a long name wholly inside the new cluster: the entry is reachable only
/// through the link.
#[test]
fn full_directory_grows_long_name() {
    enumerate(Shape { free_left: Some(0), ..shape("full_lfn", NAME30, 700, 2) });
}

#[test]
fn nearly_full_claim_fails() {
    enumerate(Shape { spare: Some(3), expect: Expect::NoSpace, ..shape("nospace", "BIG.BIN", 10 * 512, 0) });
}

/// Room for the data but not for the directory's new cluster.
#[test]
fn nearly_full_growth_claim_fails() {
    enumerate(Shape { spare: Some(2), free_left: Some(0), expect: Expect::NoSpace, ..shape("nospace_grow", "TWO.BIN", 1000, 0) });
}

/// The name appears between the claim and the stage: someone else's file is untouched, ours freed.
#[test]
fn name_appears_before_the_stage() {
    enumerate(Shape { meddle: 1, expect: Expect::Present, ..shape("meddle_stage", "MEDDLE.TXT", 1500, 0) });
}

/// The name appears between the stage and the commit.
#[test]
fn name_appears_before_the_commit() {
    enumerate(Shape { meddle: 2, expect: Expect::Present, ..shape("meddle_commit", "MEDDLE.TXT", 1500, 0) });
}

/// The one free slot is taken by another create at the stage: NoRoom, the name absent.
#[test]
fn slot_stolen() {
    enumerate(Shape { free_left: Some(1), steal: true, expect: Expect::NoRoom, ..shape("steal", "ONE.TXT", 800, 0) });
}

/// A staged component is changed before the commit: Disturbed, nothing written by the commit.
#[test]
fn staged_slot_disturbed() {
    enumerate(Shape { free_left: Some(18), tamper: true, expect: Expect::Disturbed, ..shape("tamper", NAME40, 1000, 0) });
}

/// Orphan component slots carrying the checksum of the target's own short field sit right before
/// the first free slot: the placement rule steps over them with a 0xE5 spacer, so the new 8.3 entry
/// is never read under the stale long name.
#[test]
fn orphan_step_over() {
    enumerate(Shape { orphan: true, ..shape("orphan", "STEP.TXT", 600, 2) });
}

/// A directory that cannot grow (a fixed root): Kept(DirFull) with no write.
#[test]
fn fixed_root_refused() {
    let sh = Shape { free_left: Some(0), ..shape("fixed", "FIXED.TXT", 900, 0) };
    let b = build(&sh);
    let mut r = Ram::new(b.img.clone(), b.geo);
    r.fixed_root = true;
    let a = create(&mut r, 0, sh.target, &b.new);
    assert!(matches!(a.outcome, CreateOutcome::Kept { why: CreateKept::DirFull, new: Freed::Yes }), "{a:?}");
    assert_eq!(r.writes, 0);
}

/// An existing name is refused before any write, and the answer says Present.
#[test]
fn existing_name_refused_case_folded() {
    let sh = shape("exists", "other.txt", 900, 0);
    let b = build(&sh);
    for name in ["other.txt", "existing LONG file name.TXT"] {
        let mut r = Ram::new(b.img.clone(), b.geo);
        let a = create(&mut r, 0, name, &b.new);
        assert!(matches!(a.outcome, CreateOutcome::Kept { why: CreateKept::Present { .. }, new: Freed::Yes }), "{name}: {a:?}");
        assert_eq!(r.writes, 0, "{name}");
    }
}

/// The checker's new rules are not constants: each control must hit.
#[test]
fn checker_controls() {
    let sh = shape("controls", "SMALL.TXT", 300, 2);
    let b = build(&sh);
    let geo = b.geo;
    let base_allowed: Vec<String> = b.names.keys().cloned().collect();
    // A long-named file made by `create`.
    let mut r = Ram::new(b.img.clone(), geo);
    let a = create(&mut r, 0, NAME20, &pattern(9, 400));
    let CreateOutcome::Created { at, .. } = a.outcome else { panic!("{a:?}") };
    let img = r.medium.clone();
    let mut allowed = base_allowed.clone();
    allowed.push(NAME20.to_string());
    // (ii) with its run intact it is named by the long name.
    let rep = check_names(&img, &allowed).expect("intact run");
    assert!(rep.names.contains_key(NAME20));
    // (i) the run removed: the alias alone is on the volume -> RED.
    let slots = root_slots(&img, &geo);
    let si = slots.iter().position(|&s| s == at).unwrap();
    let mut i1 = img.clone();
    for k in 1..=2 {
        let mut e = [0u8; 32];
        e[0] = 0xE5;
        put_slot(&mut i1, slots[si - k], &e);
    }
    let err = check_names(&i1, &allowed).unwrap_err();
    assert!(err.contains("MEETIN~1.TEX"), "alias control: {err}");
    // (iii) an orphan run before the 0x00 terminator: legal, counted.
    let mut i3 = b.img.clone();
    let ff = first_free(&i3, &geo);
    let s3 = root_slots(&i3, &geo);
    let f = field_83("STEP.TXT").unwrap();
    for (k, e) in lfn_slots("Ghost name here", &f).iter().enumerate() {
        put_slot(&mut i3, s3[ff + k], e);
    }
    let rep = check_names(&i3, &base_allowed).expect("orphans are legal");
    assert_eq!(rep.orphan_lfn, 2);
    // (iv) the same orphan run with an 8.3 entry directly after it whose checksum collides (valid
    //      ordinals): the reader attaches the stale long name -> RED (why the placement rule exists).
    let mut i4 = i3.clone();
    put_slot(&mut i4, s3[ff + 2], &short_slot(&f, 0, 0));
    let mut a4 = base_allowed.clone();
    a4.push("STEP.TXT".into());
    let err = check_names(&i4, &a4).unwrap_err();
    assert!(err.contains("Ghost name here"), "stale run control: {err}");
    // A duplicate short field -> RED.
    let mut i5 = b.img.clone();
    put_slot(&mut i5, s3[ff], &short_slot(&field_83("OTHER.TXT").unwrap(), 0, 0));
    assert!(check(&i5).unwrap_err().contains("duplicate short"), "dup short");
    // A long name that case-folds onto another entry's name -> RED.
    let mut i6 = b.img.clone();
    let al = field_83("PAD~1.DAT").unwrap();
    let run = lfn_slots("pad.dat", &al);
    for (k, e) in run.iter().enumerate() {
        put_slot(&mut i6, s3[ff + k], e);
    }
    put_slot(&mut i6, s3[ff + run.len()], &short_slot(&al, 0, 0));
    assert!(check(&i6).unwrap_err().contains("duplicate name"), "dup case-folded");
    // A STALE (unzeroed) cluster linked behind a FULL root (no terminator stops the reader) -> RED.
    let bf = build(&Shape { free_left: Some(0), ..shape("controls_full", "X.TXT", 0, 0) });
    assert!(check(&bf.img).is_ok());
    let mut i7 = bf.img.clone();
    assert!(fat_free(&bf.img, &geo, 60));
    set_chain(&mut i7, &geo, &[ROOT, 500, 60]);
    assert!(check(&i7).is_err(), "stale linked cluster");
    // A cut link's mirror mismatch at the root's tail is tolerated and counted; on a FILE chain it
    // stays RED.
    let mut i8 = bf.img.clone();
    let off = 500u64 * 4;
    let lba = geo.fat_start + off / 512;
    let mut sec = i8.get(lba);
    let w = (off % 512) as usize;
    sec[w..w + 4].copy_from_slice(&111u32.to_le_bytes());
    i8.put(lba, sec);
    let lba111 = geo.fat_start + 111 * 4 / 512;
    for copy in 0..2 {
        let l = lba111 + copy * geo.fat_sz;
        let mut s = i8.get(l);
        let w = (111 * 4 % 512) as usize;
        s[w..w + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
        i8.put(l, s);
    }
    for s in 0..geo.spc {
        i8.put(geo.cluster_lba(111) + s, [0u8; 512]);
    }
    assert!(fat_free(&bf.img, &geo, 111));
    let rep = check(&i8).expect("a cut root link is tolerated");
    assert_eq!(rep.mirror_tails, 1);
    // ... but not at a directory chain's MIDDLE: the root's first cluster (whose successor holds live
    //     entries) with copy 1 at EOC -> RED.
    let mut i10 = bf.img.clone();
    let l2 = geo.fat_start + geo.fat_sz + (ROOT as u64 * 4) / 512;
    let mut s2 = i10.get(l2);
    let w2 = (ROOT as usize * 4) % 512;
    s2[w2..w2 + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    i10.put(l2, s2);
    assert!(check(&i10).unwrap_err().contains("not at the directory's tail"), "mid-chain mirror");
    // ... nor at a tail whose two copies name two DIFFERENT clusters -> RED.
    let mut i11 = i8.clone();
    let off = 500u64 * 4;
    let l1 = geo.fat_start + geo.fat_sz + off / 512;
    let mut s1 = i11.get(l1);
    let w1 = (off % 512) as usize;
    s1[w1..w1 + 4].copy_from_slice(&112u32.to_le_bytes());
    i11.put(l1, s1);
    assert!(check(&i11).unwrap_err().contains("differ"), "two different links");
    let mut i9 = b.img.clone();
    let off = 200u64 * 4; // OTHER.TXT's first cluster
    let lba = geo.fat_start + geo.fat_sz + off / 512;
    let mut sec = i9.get(lba);
    let w = (off % 512) as usize;
    sec[w..w + 4].copy_from_slice(&0x0FFF_FFFFu32.to_le_bytes());
    i9.put(lba, sec);
    assert!(check(&i9).unwrap_err().contains("differ"), "file chain mirror stays strict");
}

fn fat_free(img: &Img, geo: &Geo, c: u32) -> bool {
    free_clusters(img, geo).contains(&c)
}
