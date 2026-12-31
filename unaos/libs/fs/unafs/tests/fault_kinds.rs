// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU Lesser General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! UNAFSCONTRACT4 (LEDGER SR10258): THE FAULT-KIND ENUMERATION — the power-cut enumeration of the suite extended with the
//! fault kind of the fourth S2 review. At every device write index of every verb (replace_data, replace_data keeping a
//! version, replace_fresh, a split replace_data, create + write + commit_answer), on v7, on v6 (the migration), and on a
//! full versioned volume (the version-drop commit), the write answers Err and leaves each of: the old bytes, the new bytes,
//! zeros, two torn mixes by sector, and the old bytes with the active root slot's sector zeroed; and a read error at every
//! read index; after each write fault the device stays healthy, or fails every later flush, or the next read, or the next
//! write (the settle's read-back and the put-back are reached by those). Four device shapes: write-through / write-back x a single-sector root write / the trait default's
//! read-modify-write of block 1. NO assumption S: a failed write may leave other bytes anywhere it covers.
//!
//! Each run is judged by its answer and a FRESH mount of the medium (write-back: with the cache dropped and with it landed):
//! Landed -> the new file whole; NotLanded -> the old file whole; Unknown -> the old or the new file whole, and a resolve on
//! the same medium (the instance's, power back; and `Doubt::resolve` through a fresh device of the image) answers Landed
//! iff new and NotLanded iff old. An unmountable medium is accepted only when the answer says so (`VolumeAtRisk`, or a
//! doubt that is `at_risk()`), and every such site is listed. The other files must read back whole in every mountable image.
//! Every run prints one `[fk]` line (scene, shape, fault, answer, what a fresh mount reads).

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::BTreeMap;
use unafs::fs::Unsettled;
use std::sync::Arc;

// The two calls of this arc's API, in one place (the base-tree comparison run replaces them by `false`).
fn doubt_at_risk(d: &Doubt) -> bool {
    d.at_risk() // BASE-STUB
}

fn doubt_why(d: &Doubt) -> String {
    format!("{:?}", d.why()) // BASE-STUB-WHY
}

fn cause_at_risk(cause: &str) -> bool {
    cause.contains("VolumeAtRisk")
}

// UNAFSCONTRACT5 (SR10261): the two calls of this arc's API, in one place.
fn doubt_damaged(d: &Doubt) -> bool {
    d.damaged()
}

fn versions_dropped(fs: &UnaFS<Dev>) -> u64 {
    fs.commit_stats().versions_dropped
}

std::thread_local! {
    /// UNAFSCONTRACT5 (SR10261): the write indices of the healthy run's root-slot writes (the census), so a run can say
    /// whether its faulted write was a root-slot write (a not-at-risk Unknown after one is WHOLE).
    static SLOTS: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
    /// UNAFSCONTRACT5 (SR10261): the drop doubt a NotLanded answer's cause carried (`DropInDoubt` / `DropVolumeAtRisk`).
    static DROP_DOUBT: std::cell::RefCell<Option<Doubt>> = const { std::cell::RefCell::new(None) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum V {
    Data { keep: bool },
    Fresh,
    Split,
    CreateCommit,
}

struct Sc {
    name: &'static str,
    base: Arc<Vec<u8>>,
    blocks: u64,
    versioning: bool,
    verb: V,
    /// The doc's bytes before (None: create, the file is absent).
    old: Option<Vec<u8>>,
    new: Vec<u8>,
    others: Vec<(String, Vec<u8>)>,
    /// UNAFSPERMIT (SR10262): the op runs inside a permit listing these versions (every version on the base image), or
    /// with no permit (`None`).
    permit: Option<Vec<(u64, u64)>>,
}

fn flat(fs: &mut UnaFS<Dev>) -> Arc<Vec<u8>> {
    fs.test_device_mut().flatten()
}

fn small_v7() -> (Arc<Vec<u8>>, u64, Vec<(String, Vec<u8>)>, Vec<u8>) {
    let old = pattern(21, 3 * BLK + 100);
    let sc = scene(Some(&old));
    let others = OTHERS.iter().zip(sc.others.iter()).map(|(p, v)| (p.to_string(), v.data.clone())).collect();
    (sc.base, VOL, others, old)
}

fn small_v6() -> (Arc<Vec<u8>>, u64, Vec<(String, Vec<u8>)>, Vec<u8>) {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(2048), 0, 6).expect("format v6");
    let root = fs.superblock().root_inode;
    let other = pattern(1, 2 * BLK + 5);
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(o, 0, &other).unwrap();
    let old = pattern(9, 2 * BLK + 300);
    let d = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(d, 0, &old).unwrap();
    assert_eq!(fs.superblock().version, 6);
    (flat(&mut fs), 2048, vec![("/other.txt".into(), other)], old)
}

fn full_versioned() -> (Arc<Vec<u8>>, u64, Vec<(String, Vec<u8>)>, Vec<u8>) {
    let (mut fs, doc) = full(8, 4, true);
    let old = data_of(&mut fs, doc);
    (flat(&mut fs), 512, Vec::new(), old)
}

fn scenes() -> Vec<Sc> {
    let mut v = Vec::new();
    let (b7, n7, o7, old7) = small_v7();
    let new7 = pattern(33, 2 * BLK + 900);
    for (name, verb) in [("v7/data", V::Data { keep: false }), ("v7/data-keep", V::Data { keep: true }), ("v7/fresh", V::Fresh), ("v7/split", V::Split)] {
        v.push(Sc { name, base: b7.clone(), blocks: n7, versioning: true, verb, old: Some(old7.clone()), new: new7.clone(), others: o7.clone(), permit: None });
    }
    v.push(Sc { name: "v7/create-commit", base: b7.clone(), blocks: n7, versioning: true, verb: V::CreateCommit, old: None, new: new7.clone(), others: o7.clone(), permit: None });
    let (b6, n6, o6, old6) = small_v6();
    let new6 = pattern(44, BLK + 77);
    for (name, verb) in [("v6/data", V::Data { keep: false }), ("v6/fresh", V::Fresh), ("v6/split", V::Split)] {
        v.push(Sc { name, base: b6.clone(), blocks: n6, versioning: false, verb, old: Some(old6.clone()), new: new6.clone(), others: o6.clone(), permit: None });
    }
    v.push(Sc { name: "v6/create-commit", base: b6.clone(), blocks: n6, versioning: false, verb: V::CreateCommit, old: None, new: new6.clone(), others: o6.clone(), permit: None });
    let (bf, nf, of, oldf) = full_versioned();
    let newf = pattern(55, 8 * BLK);
    // UNAFSPERMIT (SR10262): the full volume's drop paths run inside a permit listing every version on the base.
    let every = every_version(&bf, nf);
    for (name, verb) in [("full-versioned/data", V::Data { keep: false }), ("full-versioned/split", V::Split)] {
        v.push(Sc { name, base: bf.clone(), blocks: nf, versioning: true, verb, old: Some(oldf.clone()), new: newf.clone(), others: of.clone(), permit: Some(every.clone()) });
    }
    v
}

/// The answer, summarised.
#[derive(Debug, Clone)]
enum A {
    Landed,
    NotLanded(String),
    Unknown(Doubt, String),
}

fn of_commit(r: Result<(), CommitError>) -> A {
    match r {
        Ok(()) => A::Landed,
        Err(e) => match e.fate {
            CommitFate::Unknown(d) => A::Unknown(d, format!("{:?}", e.cause)),
            CommitFate::NotLanded | CommitFate::Refused => A::NotLanded(format!("{:?}", e.cause)),
        },
    }
}

fn of_replace<T>(r: Replaced<T>) -> A {
    match r {
        Replaced::Landed(_) => A::Landed,
        Replaced::NotLanded { cause, .. } => {
            if let FileSystemError::DropInDoubt(d) | FileSystemError::DropVolumeAtRisk(d) = &cause {
                DROP_DOUBT.with(|x| *x.borrow_mut() = Some((**d).clone()));
            }
            A::NotLanded(format!("{cause:?}"))
        }
        Replaced::Unknown { cause, doubt } => A::Unknown(doubt, format!("{cause:?}")),
        Replaced::Staged(_) | Replaced::RunAgain => panic!("a final answer is never Staged or RunAgain here"),
    }
}

/// UNAFSPERMIT (SR10262): every kept version on an image, as (inode, seq) pairs.
fn every_version(img: &Arc<Vec<u8>>, blocks: u64) -> Vec<(u64, u64)> {
    let mut m = UnaFS::mount(Dev::over(img.clone(), blocks)).unwrap();
    let rows = m.version_census().unwrap().rows;
    rows.iter().flat_map(|r| m.versions(r.inode).unwrap().into_iter().map(move |v| (r.inode, v.seq))).collect()
}

fn exec(sc: &Sc, fs: &mut UnaFS<Dev>) -> A {
    match &sc.permit {
        Some(list) => fs.with_room_permit(unafs::RoomPermit::versions(list.clone()), |fs| exec_op(sc, fs)).unwrap(),
        None => exec_op(sc, fs),
    }
}

fn exec_op(sc: &Sc, fs: &mut UnaFS<Dev>) -> A {
    let root = fs.superblock().root_inode;
    match sc.verb {
        V::Data { keep } => {
            let Ok(id) = fs.resolve_path(DOC) else { return A::NotLanded("lookup failed (nothing written)".into()) };
            of_replace(fs.replace_data(id, &sc.new, keep))
        }
        V::Fresh => of_replace(fs.replace_fresh(root, DOC, &new_attrs(), &sc.new)),
        V::Split => {
            let Ok(id) = fs.resolve_path(DOC) else { return A::NotLanded("lookup failed (nothing written)".into()) };
            let new = sc.new.clone();
            of_replace(split_drive(fs, |fs| fs.replace_data(id, &new, false)))
        }
        V::CreateCommit => {
            fs.set_autocommit(false);
            let r = fs.create_file(root, "new.txt".into()).and_then(|id| fs.write_data(id, 0, &sc.new));
            let a = match r {
                Ok(()) => of_commit(fs.commit_answer()),
                Err(e) => A::NotLanded(format!("{e:?}")),
            };
            fs.set_autocommit(true);
            a
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Seen {
    Old,
    New,
    Other(String),
    NoMount(String),
}

fn look(sc: &Sc, img: Arc<Vec<u8>>) -> Seen {
    let mut m = match UnaFS::mount(Dev::over(img, sc.blocks)) {
        Ok(m) => m,
        Err(e) => return Seen::NoMount(format!("{e:?}")),
    };
    for (p, want) in &sc.others {
        let ok = m.resolve_path(p).ok().and_then(|id| m.read_inode(id).ok().map(|i| (id, i.size))).and_then(|(id, n)| m.read_data(id, 0, n).ok());
        if ok.as_deref() != Some(&want[..]) {
            return Seen::Other(format!("{p} not whole"));
        }
    }
    let path = if sc.old.is_none() { "/new.txt" } else { DOC };
    let Ok(id) = m.resolve_path(path) else {
        return if sc.old.is_none() { Seen::Old } else { Seen::Other("doc absent".into()) };
    };
    let Ok(inode) = m.read_inode(id) else { return Seen::Other("inode unreadable".into()) };
    let Ok(data) = m.read_data(id, 0, inode.size) else { return Seen::Other("data unreadable".into()) };
    if data == sc.new {
        Seen::New
    } else if sc.old.as_deref() == Some(&data[..]) {
        Seen::Old
    } else {
        Seen::Other(format!("{} bytes that are neither", data.len()))
    }
}

/// The medium with the write-back cache landed.
fn with_cache(d: &Dev) -> Arc<Vec<u8>> {
    let mut m = d.medium();
    for (b, bytes) in &d.cache {
        m.over.insert(*b, bytes.clone());
    }
    m.flatten()
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    W(u64, Mode, Post),
    R(u64),
}

/// What the device does after the write fault: stays healthy; fails every later flush (until power cycles); fails the
/// next read; fails the next write (old bytes kept) — the last three reach the settle's read-back and the put-back.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Post {
    Healthy,
    FlushesFail,
    NextRead,
    NextWrite,
}

const POSTS: [Post; 4] = [Post::Healthy, Post::FlushesFail, Post::NextRead, Post::NextWrite];

#[derive(Default)]
struct Out {
    runs: u64,
    landed: u64,
    not_landed: u64,
    unknown: u64,
    at_risk_answers: u64,
    unmountable_said: Vec<String>,
    falses: Vec<String>,
    /// UNAFSCONTRACT5 (SR10261): per state, (answers, FALSE, answers whose every image mounts whole).
    states: BTreeMap<&'static str, (u64, u64, u64)>,
    /// Version identity checks run, and the two populations left out of it (with their reason).
    version_checked: u64,
    version_skip_unmountable: u64,
    version_skip_drop_in_doubt: u64,
    /// UNAFSCONTRACT5 (SR10261): per state, the resolves made (own, fresh, fresh+cache) and how many answered a certainty
    /// (Landed / NotLanded) that a fresh mount of that image agrees with.
    resolves: BTreeMap<&'static str, (u64, u64)>,
    /// The runs left out of the version identity, by (reason, the answer's state = what the caller is told).
    skipped: BTreeMap<(&'static str, &'static str), u64>,
}

/// UNAFSCONTRACT5 (SR10261): every kept version on a fresh mount of the image (`None`: it does not mount).
fn versions_on(sc: &Sc, img: Arc<Vec<u8>>) -> Option<u64> {
    let mut m = UnaFS::mount(Dev::over(img, sc.blocks)).ok()?;
    m.version_census().ok().map(|c| c.versions)
}

fn census(sc: &Sc, through: bool, rmw: bool) -> (u64, u64, Vec<u64>) {
    let mut dev = Dev::over(sc.base.clone(), sc.blocks);
    dev.write_back = !through;
    dev.rmw = rmw;
    let mut fs = UnaFS::mount(dev).unwrap();
    fs.set_versioning(sc.versioning);
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().reads = 0;
    let a = exec(sc, &mut fs);
    assert!(matches!(a, A::Landed), "{}: the healthy run answered {a:?}", sc.name);
    let d = fs.test_device_mut();
    (d.writes, d.reads, d.slot_writes.clone())
}

fn one(sc: &Sc, through: bool, rmw: bool, f: Fault, o: &mut Out) {
    let mut dev = Dev::over(sc.base.clone(), sc.blocks);
    dev.write_back = !through;
    dev.rmw = rmw;
    let mut fs = UnaFS::mount(dev).unwrap();
    fs.set_versioning(sc.versioning);
    {
        let d = fs.test_device_mut();
        d.writes = 0;
        d.reads = 0;
        match f {
            Fault::W(k, m, post) => {
                d.fault = Some((k, m));
                match post {
                    Post::Healthy => {}
                    Post::FlushesFail => d.fail_flushes_after_fault = true,
                    Post::NextRead => d.arm_read_fail = 1,
                    Post::NextWrite => d.fault2 = Some((k + 1, Mode::ErrBefore)),
                }
            }
            Fault::R(j) => d.read_fault = Some(j),
        }
    }
    let v0 = versions_dropped(&fs);
    let p0 = fs.commit_stats().versions_permitted; // UNAFSPERMIT (SR10262)
    DROP_DOUBT.with(|x| *x.borrow_mut() = None);
    let a = exec(sc, &mut fs);
    let reported = versions_dropped(&fs) - v0;
    let permitted = fs.commit_stats().versions_permitted - p0;
    let drop_doubt = DROP_DOUBT.with(|x| x.borrow_mut().take());
    let falses0 = o.falses.len();
    let mut resolved: Option<u64> = None;
    let (img_a, img_b) = {
        let d = fs.test_device_mut();
        (d.medium().flatten(), with_cache(d))
    };
    let (sa, sb) = (look(sc, img_a.clone()), look(sc, img_b.clone()));
    let what = format!("{} through={through} rmw={rmw} {f:?}", sc.name);
    o.runs += 1;
    let mut bad = |why: String| o.falses.push(format!("{what}: {why}"));
    let say = match &a {
        A::Landed => "Landed".to_string(),
        A::NotLanded(c) => format!("NotLanded({c})"),
        A::Unknown(d, c) => format!("Unknown({c}, why={}, at_risk={})", doubt_why(d), doubt_at_risk(d)),
    };
    println!("[fk] {what} -> {say} | fresh mount: {sa:?} / with cache {sb:?}");
    match &a {
        A::Landed => {
            o.landed += 1;
            for s in [&sa, &sb] {
                if *s != Seen::New {
                    bad(format!("Landed but a fresh mount reads {s:?}"));
                }
            }
        }
        A::NotLanded(cause) => {
            o.not_landed += 1;
            let risk = cause_at_risk(cause);
            if risk {
                o.at_risk_answers += 1;
            }
            for s in [&sa, &sb] {
                match s {
                    Seen::Old => {}
                    Seen::NoMount(e) if risk => o.unmountable_said.push(format!("{what}: NotLanded(VolumeAtRisk), the medium does not mount: {e}")),
                    s => bad(format!("NotLanded({cause}) but a fresh mount reads {s:?}")),
                }
            }
        }
        A::Unknown(d, cause) => {
            o.unknown += 1;
            let risk = doubt_at_risk(d) || cause_at_risk(cause);
            if risk {
                o.at_risk_answers += 1;
            }
            for s in [&sa, &sb] {
                match s {
                    Seen::Old | Seen::New => {}
                    Seen::NoMount(e) if risk => o.unmountable_said.push(format!("{what}: Unknown(at risk), the medium does not mount: {e}")),
                    s => bad(format!("Unknown but a fresh mount reads {s:?}")),
                }
            }
            // The resolve on the same medium: the instance's own (power back), and through a fresh device of each image.
            fs.test_device_mut().revive();
            let own = fs.resolve_doubt(d);
            let mut agree = 0u64;
            for (img, s, by) in [(img_a.clone(), &sa, "own"), (img_a.clone(), &sa, "fresh"), (img_b.clone(), &sb, "fresh+cache")] {
                let l = if by == "own" { own.clone() } else { d.resolve(&mut Dev::over(img, sc.blocks)) };
                match (s, &l) {
                    (Seen::New, Landing::Landed) | (Seen::Old, Landing::NotLanded) => agree += 1,
                    (Seen::NoMount(_), Landing::Unknown(_)) if risk => {}
                    (s, l) => bad(format!("Unknown, then resolve ({by}) answers {:?} while a fresh mount reads {s:?}", match l {
                        Landing::Unknown(u) => format!("Unknown(why={})", doubt_why(u)),
                        l => format!("{l:?}"),
                    })),
                }
            }
            resolved = Some(agree);
        }
    }
    // UNAFSCONTRACT5 (SR10261): the per-state counts, and the version identity (R-1b (ii)).
    let slot_err = match f {
        Fault::W(k, m, _) => !matches!(m, Mode::CutBefore | Mode::CutAfter) && SLOTS.with(|x| x.borrow().contains(&k)),
        Fault::R(_) => false,
    };
    let split_drop = sc.verb == V::Split && matches!(a, A::NotLanded(_)) && matches!(fs.standing(), Standing::Unknown);
    let st = state_of(&a, slot_err, &drop_doubt, split_drop);
    let mounts = !matches!(sa, Seen::NoMount(_)) && !matches!(sb, Seen::NoMount(_));
    let drop_in_doubt = st.starts_with("NotLanded drop-in-doubt") || st.starts_with("NotLanded split drop");
    if !matches!(a, A::Unknown(..)) {
        if !mounts {
            o.version_skip_unmountable += 1;
            *o.skipped.entry(("image unmountable", st)).or_default() += 1;
        } else if drop_in_doubt {
            o.version_skip_drop_in_doubt += 1;
            *o.skipped.entry(("drop in doubt", st)).or_default() += 1;
        } else {
            o.version_checked += 1;
            let before = versions_on(sc, sc.base.clone()).expect("the base mounts");
            let landed = matches!(a, A::Landed);
            // UNAFSPERMIT (SR10262, R3-C-1): replace_fresh carries the ring (releases none) and, versioning on, keeps the
            // replaced contents as one more version, as replace_data(keep) does.
            let keeps = sc.verb == (V::Data { keep: true }) || (sc.verb == V::Fresh && sc.versioning);
            let pushed = u64::from(landed && keeps && sc.old.as_ref().is_some_and(|o| !o.is_empty()));
            for (img, by) in [(img_a.clone(), "fresh"), (img_b.clone(), "fresh+cache")] {
                let after = versions_on(sc, img).expect("it mounts");
                if before + pushed != after + reported + permitted {
                    o.falses.push(format!(
                        "{what}: {st}: versions before={before} pushed={pushed} after={after} ({by}) but the answer reports {reported} dropped, {permitted} permitted"
                    ));
                }
            }
        }
    }
    if let Some(agree) = resolved {
        // WHOLE: the look read the volume whole, so a resolve that reads the medium must be a certainty that a fresh
        // mount agrees with, in every case (the reviewer's sharpest point); anything else is a FALSE.
        if st == "Unknown WHOLE" && agree != 3 {
            o.falses.push(format!("{what}: Unknown WHOLE, but only {agree} of 3 resolves answered a certainty a fresh mount agrees with"));
        }
        let r = o.resolves.entry(st).or_default();
        r.0 += 3;
        r.1 += agree;
    }
    let e = o.states.entry(st).or_default();
    e.0 += 1;
    e.1 += (o.falses.len() - falses0) as u64;
    e.2 += u64::from(mounts);
}

/// UNAFSCONTRACT5 (SR10261): the state of an answer, for the per-state counts.
fn state_of(a: &A, slot_err: bool, drop_doubt: &Option<Doubt>, split_drop: bool) -> &'static str {
    match a {
        A::Landed => "Landed",
        A::NotLanded(c) if c.starts_with("DropVolumeAtRisk(") => match drop_doubt {
            Some(d) if doubt_damaged(d) => "NotLanded drop-in-doubt DAMAGED",
            _ => "NotLanded drop-in-doubt UNCHECKED",
        },
        A::NotLanded(c) if c.starts_with("DropInDoubt(") => "NotLanded drop-in-doubt (not at risk)",
        A::NotLanded(c) if split_drop && cause_at_risk(c) => "NotLanded split drop flip in doubt, VolumeAtRisk",
        A::NotLanded(_) if split_drop => "NotLanded split drop flip in doubt",
        A::NotLanded(c) if cause_at_risk(c) => "NotLanded VolumeAtRisk (no doubt)",
        A::NotLanded(_) => "NotLanded",
        A::Unknown(d, _) if doubt_damaged(d) => "Unknown DAMAGED",
        A::Unknown(d, _) if doubt_at_risk(d) => "Unknown UNCHECKED",
        A::Unknown(_, _) if slot_err => "Unknown WHOLE",
        A::Unknown(_, _) => "Unknown (write Ok, flush or read failed)",
    }
}

fn shapes() -> [(bool, bool); 4] {
    [(true, false), (false, false), (true, true), (false, true)]
}

/// THE enumeration (step 3 of the brief): every write index x every kind, every read index, every shape, every scene.
#[test]
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn fault_kinds_every_write_and_read_index() {
    let mut total = Out::default();
    let mut per = BTreeMap::new();
    for sc in scenes() {
        for (through, rmw) in shapes() {
            let (nw, nr, slots) = census(&sc, through, rmw);
            SLOTS.with(|x| *x.borrow_mut() = slots.clone());
            let mut o = Out::default();
            for k in 0..nw {
                for m in ERR_KINDS {
                    for post in POSTS {
                        one(&sc, through, rmw, Fault::W(k, m, post), &mut o);
                    }
                }
            }
            for j in 0..nr {
                one(&sc, through, rmw, Fault::R(j), &mut o);
            }
            eprintln!(
                "[fk] {} through={through} rmw={rmw}: writes={nw} reads={nr} slot_writes={slots:?} runs={} Landed={} NotLanded={} Unknown={} at-risk answers={} unmountable-and-said={} FALSE={}",
                sc.name, o.runs, o.landed, o.not_landed, o.unknown, o.at_risk_answers, o.unmountable_said.len(), o.falses.len()
            );
            per.insert(format!("{} {through} {rmw}", sc.name), o.runs);
            total.runs += o.runs;
            total.landed += o.landed;
            total.not_landed += o.not_landed;
            total.unknown += o.unknown;
            total.at_risk_answers += o.at_risk_answers;
            total.unmountable_said.extend(o.unmountable_said);
            total.falses.extend(o.falses);
            for (k, (n, f, m)) in o.states {
                let e = total.states.entry(k).or_default();
                e.0 += n;
                e.1 += f;
                e.2 += m;
            }
            for (k, n) in o.skipped {
                *total.skipped.entry(k).or_default() += n;
            }
            for (k, (n, a)) in o.resolves {
                let e = total.resolves.entry(k).or_default();
                e.0 += n;
                e.1 += a;
            }
            total.version_checked += o.version_checked;
            total.version_skip_unmountable += o.version_skip_unmountable;
            total.version_skip_drop_in_doubt += o.version_skip_drop_in_doubt;
        }
        SLOTS.with(|x| x.borrow_mut().clear());
    }
    // UNAFSCONTRACT5 (SR10261): R-3 — per state, answers and FALSE; the at-risk population split; the version identity.
    for (k, (n, f, m)) in &total.states {
        eprintln!("[fk5] STATE {k}: answers={n} FALSE={f} every-image-mounts={m}");
    }
    for ((why, st), n) in &total.skipped {
        eprintln!("[fk5] LEFT OUT of the version identity ({why}): told {st}: {n}");
    }
    for (k, (n, a)) in &total.resolves {
        eprintln!("[fk5] RESOLVE {k}: resolves={n} certain-and-a-fresh-mount-agrees={a}");
    }
    let at_risk: u64 = total.states.iter().filter(|(k, _)| k.contains("DAMAGED") || k.contains("UNCHECKED") || k.contains("VolumeAtRisk")).map(|(_, v)| v.0).sum();
    let at_risk_whole: u64 = total.states.iter().filter(|(k, _)| k.contains("DAMAGED") || k.contains("UNCHECKED") || k.contains("VolumeAtRisk")).map(|(_, v)| v.2).sum();
    eprintln!("[fk5] AT-RISK answers={at_risk}, of them on a volume every image of which mounts={at_risk_whole} (review 5: 5,315 of 5,798 at review-4 code)");
    eprintln!(
        "[fk5] VERSION identity checked={} left out: image unmountable (only under an at-risk answer)={} NotLanded with the drop in doubt (the count is the drop doubt's to settle)={} Unknown (the call's own commit in doubt; not part of the identity)={}",
        total.version_checked,
        total.version_skip_unmountable,
        total.version_skip_drop_in_doubt,
        total.unknown
    );
    eprintln!(
        "[fk] TOTAL runs={} Landed={} NotLanded={} Unknown={} at-risk answers={} unmountable-and-said={} FALSE={}",
        total.runs, total.landed, total.not_landed, total.unknown, total.at_risk_answers, total.unmountable_said.len(), total.falses.len()
    );
    for l in &total.unmountable_said {
        eprintln!("[fk] UNMOUNTABLE (said): {l}");
    }
    for l in total.falses.iter().take(40) {
        eprintln!("[fk] FALSE: {l}");
    }
    assert!(total.falses.is_empty(), "{} false answer(s)", total.falses.len());
}

// ---------------------------------------------------------------- BASE-CUT: two faults: the put-back itself fails

fn scene_named(n: &str) -> Sc {
    scenes().into_iter().find(|s| s.name == n).unwrap()
}

fn mounted(sc: &Sc, rmw: bool) -> UnaFS<Dev> {
    let mut dev = Dev::over(sc.base.clone(), sc.blocks);
    dev.rmw = rmw;
    let mut fs = UnaFS::mount(dev).unwrap();
    fs.set_versioning(sc.versioning);
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().reads = 0;
    fs.test_device_mut().wrote.clear();
    fs
}

/// The v6 migration's block-0 rewrite leaves zeros AND the put-back of the v6 bytes fails: the call is never Landed; it
/// answers Unknown with `VolumeAtRisk`, and a fresh mount indeed does not mount.
#[test]
fn b0_rewrite_put_back_fails_is_at_risk() {
    let sc = scene_named("v6/data");
    let mut probe = mounted(&sc, false);
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let k0 = probe.test_device_mut().wrote.iter().position(|b| *b == 0).expect("a block-0 write") as u64;
    // One fault: the zeros are put back to the v6 bytes; the first commit carried the save: Landed, and it mounts.
    let mut fs = mounted(&sc, false);
    fs.test_device_mut().fault = Some((k0, Mode::ErrZeros));
    let a = exec(&sc, &mut fs);
    assert!(matches!(a, A::Landed), "block-0 zeros with the put-back working: {a:?}");
    assert_eq!(look(&sc, fs.test_device_mut().medium().flatten()), Seen::New);
    let mut fs = mounted(&sc, false);
    fs.test_device_mut().fault = Some((k0, Mode::ErrZeros));
    fs.test_device_mut().fault2 = Some((k0 + 1, Mode::ErrBefore));
    let a = exec(&sc, &mut fs);
    let img = fs.test_device_mut().medium().flatten();
    let seen = look(&sc, img.clone());
    eprintln!("[fk b0] block-0 write {k0} leaves zeros, the put-back fails: {a:?} standing={:?} fresh mount {seen:?}", fs.standing());
    let A::Unknown(d, cause) = a else { panic!("expected Unknown, got {a:?}") };
    assert!(cause_at_risk(&cause) && doubt_at_risk(&d), "cause {cause}, at_risk {}", doubt_at_risk(&d));
    assert_eq!(fs.standing(), Standing::Unknown);
    assert!(matches!(seen, Seen::NoMount(_)), "{seen:?}");
    assert!(matches!(d.resolve(&mut Dev::over(img, sc.blocks)), Landing::Unknown(_)));
    // The pre-call image (block 0 v6, the root before the first commit) is not the medium the commit wrote: Unknown.
    assert!(matches!(d.resolve(&mut Dev::over(sc.base.clone(), sc.blocks)), Landing::Unknown(_)), "the pre-call image answered with certainty");
    // With block 0 put right (the v6 bytes), the same doubt resolves Landed: the first commit carried the save.
    let mut fixed = Dev::over(sc.base.clone(), sc.blocks).medium();
    fixed.over = fs.test_device_mut().medium().over.clone();
    fixed.over.insert(0, sc.base[..BLK].to_vec());
    assert_eq!(look(&sc, fixed.flatten()), Seen::New);
    assert_eq!(d.resolve(&mut fixed), Landing::Landed);
}

/// A root-slot write on a read-modify-write device leaves zeros over block 1 (both slots) AND the put-back of the old
/// record fails: Unknown, at risk, never NotLanded.
#[test]
fn slot_repair_write_fails_is_at_risk() {
    let sc = scene_named("v7/data");
    let mut probe = mounted(&sc, true);
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let s = probe.test_device_mut().slot_writes[0];
    let mut fs = mounted(&sc, true);
    fs.test_device_mut().fault = Some((s, Mode::ErrZeros));
    fs.test_device_mut().fault2 = Some((s + 1, Mode::ErrBefore));
    let a = exec(&sc, &mut fs);
    let seen = look(&sc, fs.test_device_mut().medium().flatten());
    eprintln!("[fk slot] slot write {s} leaves zeros over block 1, the put-back fails: {a:?} fresh mount {seen:?}");
    let A::Unknown(d, cause) = a else { panic!("expected Unknown, got {a:?}") };
    assert!(cause_at_risk(&cause) && doubt_at_risk(&d));
    assert!(matches!(seen, Seen::NoMount(_)));
    // The same with the put-back working: NotLanded, the old file whole.
    let mut fs = mounted(&sc, true);
    fs.test_device_mut().fault = Some((s, Mode::ErrZeros));
    let a = exec(&sc, &mut fs);
    let seen = look(&sc, fs.test_device_mut().medium().flatten());
    assert!(matches!(a, A::NotLanded(_)), "{a:?}");
    assert_eq!(seen, Seen::Old);
    assert_eq!(fs.standing(), Standing::Settled);
}

/// A root-slot write on a read-modify-write device errors after zeroing the OTHER sector of block 1 (the active slot)
/// while its own slot keeps the older record: the doubt reads Behind, the old record is put back, and the call answers
/// NotLanded with the volume settled and the old file whole — not an at-risk Unknown. (Mutation X21 of the
/// UNAFSCONTRACT4 pass: the put-back on Behind.)
#[test]
fn stale_slot_after_a_failed_rmw_slot_write_is_put_back() {
    let mut behind = 0;
    for sc in scenes() {
        let mut probe = mounted(&sc, true);
        if !matches!(exec(&sc, &mut probe), A::Landed) {
            continue;
        }
        let s = probe.test_device_mut().slot_writes[0];
        let mut fs = mounted(&sc, true);
        let before = fs.test_device_mut().medium().flatten();
        let b1 = &before[BLK..2 * BLK];
        let both = unafs::root::RootRecord::from_sector(&b1[..512]).is_some() && unafs::root::RootRecord::from_sector(&b1[512..1024]).is_some();
        fs.test_device_mut().fault = Some((s, Mode::ErrStaleZero));
        let a = exec(&sc, &mut fs);
        let img = fs.test_device_mut().medium().flatten();
        let seen = look(&sc, img);
        eprintln!("[fk stale] {} slot write {s} zeroes the active slot: {a:?} standing={:?} fresh mount {seen:?}", sc.name, fs.standing());
        assert!(matches!(a, A::NotLanded(_)), "{}: {a:?}", sc.name);
        assert_eq!(seen, Seen::Old, "{}", sc.name);
        assert_eq!(fs.standing(), Standing::Settled, "{}", sc.name);
        if both {
            behind += 1;
        }
    }
    assert!(behind > 0, "no scene left an older record in the other slot");
}

/// R1: the v6 migration's flag-clear commit (second slot write) leaves zeros over block 1 on an RMW device and the put-back
/// fails: Unknown, at risk, carrying the first commit; once block 1 holds the first commit's record again, the doubt
/// resolves Landed — never NotLanded, whatever the medium.
#[test]
fn migration_second_commit_at_risk_resolves_landed() {
    let sc = scene_named("v6/data");
    let mut probe = mounted(&sc, true);
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let slots = probe.test_device_mut().slot_writes.clone();
    assert_eq!(slots.len(), 2, "v6: two commits");
    let s2 = slots[1];
    let mut fs = mounted(&sc, true);
    fs.test_device_mut().fault = Some((s2, Mode::ErrZeros));
    fs.test_device_mut().fault2 = Some((s2 + 1, Mode::ErrBefore));
    let a = exec(&sc, &mut fs);
    eprintln!("[fk r1] flag-clear slot write {s2} zeros + failed put-back: {a:?}");
    let A::Unknown(d, cause) = a else { panic!("expected Unknown, got {a:?}") };
    assert!(cause_at_risk(&cause) && doubt_at_risk(&d) && d.carries_landed());
    let broken = fs.test_device_mut().medium();
    assert!(matches!(d.resolve(&mut broken.clone()), Landing::Unknown(_)));
    // Repair block 1 with the first commit's record (the doubt's old root) in slot A.
    let mut fixed = broken.clone();
    fixed.over.insert(unafs::root::ROOT_BLOCK, vec![0u8; BLK]);
    unafs::root::write_slot(&mut fixed, unafs::root::RootSlot::A, &d.old()).unwrap();
    let fixed = Dev::over(fixed.flatten(), sc.blocks);
    assert_eq!(look(&sc, fixed.flatten()), Seen::New);
    assert_eq!(d.resolve(&mut fixed.clone()), Landing::Landed);
    // UNAFSCONTRACT5 (SR10261), mutation X14: the carried commit's identity is checked. The same repaired medium with
    // one block of the new file zeroed reads neither file, so the resolve must not answer Landed.
    let img = fixed.flatten();
    let first = &sc.new[..BLK];
    let held = (0..sc.blocks).find(|b| &img[(*b as usize) * BLK..(*b as usize + 1) * BLK] == first).expect("the new file's first block");
    let mut bad = (*img).clone();
    bad[held as usize * BLK..(held as usize + 1) * BLK].fill(0);
    let bad = Arc::new(bad);
    assert!(look(&sc, bad.clone()) != Seen::New);
    let l = d.resolve(&mut Dev::over(bad, sc.blocks));
    assert!(matches!(l, Landing::Unknown(_)), "the carried commit's identity was not checked: {l:?}");
    // Never NotLanded: the pre-call image (the root before the first commit) answers Unknown.
    assert!(matches!(d.resolve(&mut Dev::over(sc.base.clone(), sc.blocks)), Landing::Unknown(_)));
}

// ---------------------------------------------------------------- defect 3: the doubt is bound to the medium

/// An Unknown answer whose commit landed, resolved through: the medium (Landed); an older copy (Unknown, OtherVolume); a
/// copy one generation behind the old root (Unknown, Behind); another volume of the same size (Unknown). Never certain off
/// the medium the commit wrote.
#[test]
fn resolve_through_another_volume_is_unknown() {
    let sc = scene_named("v7/data");
    // one more commit so the doubt's old root is one generation past the scene's image
    let mut m = UnaFS::mount(Dev::over(sc.base.clone(), sc.blocks)).unwrap();
    let root = m.superblock().root_inode;
    m.create_file(root, "gen.txt".into()).unwrap();
    let later = m.test_device_mut().flatten();
    let mut dev = Dev::over(later.clone(), sc.blocks);
    dev.write_back = true;
    let mut fs = UnaFS::mount(dev).unwrap();
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().flushes = 0;
    // the slot write lands in the cache; the flush after it and every later flush fail; then power stays (no cut)
    let mut probe = UnaFS::mount(Dev::over(later.clone(), sc.blocks)).unwrap();
    probe.test_device_mut().write_back = true;
    probe.test_device_mut().flushes = 0;
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let nf = probe.test_device_mut().flushes;
    fs.test_device_mut().flush_fault = Some((nf - 1, true));
    let a = exec(&sc, &mut fs);
    let A::Unknown(d, _) = a else { panic!("expected Unknown, got {a:?}") };
    fs.test_device_mut().revive();
    fs.test_device_mut().flush_fault = None;
    // power back with the cache kept would be outside the model; land it as a healthy device would
    let mut real = fs.test_device_mut().clone();
    real.cache.clear();
    let own = d.resolve(&mut real);
    let older = d.resolve(&mut Dev::over(later.clone(), sc.blocks));
    let behind = d.resolve(&mut Dev::over(sc.base.clone(), sc.blocks));
    clock();
    let other_vol = UnaFS::format_with_version(Dev::blank(sc.blocks), 0, unafs::superblock::VERSION).unwrap().test_device_mut().flatten();
    let other = d.resolve(&mut Dev::over(other_vol, sc.blocks));
    let why = |l: &Landing| match l {
        Landing::Unknown(u) => format!("Unknown({:?})", u.why()),
        l => format!("{l:?}"),
    };
    eprintln!("[fk bind] medium {} older copy {} behind {} another volume {}", why(&own), why(&older), why(&behind), why(&other));
    assert!(matches!(own, Landing::NotLanded | Landing::Unknown(_)), "the cache was dropped: the medium holds the old root");
    assert!(matches!(&older, Landing::Unknown(u) if u.why() == Some(Unsettled::OtherVolume)), "{}", why(&older));
    assert!(matches!(&behind, Landing::Unknown(u) if u.why() == Some(Unsettled::Behind)), "{}", why(&behind));
    assert!(matches!(other, Landing::Unknown(_)), "{}", why(&other));
}

// ---------------------------------------------------------------- defect 4: a read fault is one call's

/// A read error at every read index of `create_file` (the refcount map's first leaf among them): never NoSpace, and the
/// next create_file on the healthy device lands.
#[test]
fn one_read_fault_is_one_call() {
    let sc = scene_named("v7/create-commit");
    let mut probe = mounted(&sc, false);
    let root = probe.superblock().root_inode;
    probe.create_file(root, "a.txt".into()).unwrap();
    let nr = probe.test_device_mut().reads;
    let mut io_seen = 0;
    for j in 0..nr {
        let mut fs = mounted(&sc, false);
        fs.test_device_mut().read_fault = Some(j);
        let r = fs.create_file(root, "a.txt".into());
        assert!(!matches!(r, Err(FileSystemError::NoSpace)), "read {j}: a read error answered NoSpace");
        if r.is_err() {
            io_seen += 1;
        }
        let r2 = fs.create_file(root, "b.txt".into());
        assert!(r2.is_ok() || fs.standing() != Standing::Settled, "read {j}: the next call on a healthy Settled instance answered {r2:?}");
    }
    eprintln!("[fk read] create_file: {nr} read indexes, {io_seen} answered an error, none NoSpace, every next call landed");
    assert!(io_seen > 0);
}

/// A caller's open transaction and a later op of it that meets a read fault (third op: a 1100-block `write_data` over another file,
/// which allocates without growing the inode map). The op answers an error, never NoSpace. When that error is the
/// refcount-map fault (`refcount map leaf unreadable`) the caller's transaction is KEPT (`has_staged()` still true) and its
/// commit answers NotLanded with nothing of it on the medium; when the failed op had staged something it discards the
/// whole transaction (the rule before this arc), which the caller reads as `has_staged() == false`. Never Landed without
/// the earlier work while it was still staged. The next transaction lands.
#[test]
fn open_transaction_keeps_its_work_and_its_fault() {
    let sc = scene_named("v7/create-commit");
    // past the first refcount-map leaf (1024 blocks): the op must read a leaf the transaction has not loaded
    let more = pattern(77, 1100 * BLK);
    let run = |j: Option<u64>| {
        let mut fs = mounted(&sc, false);
        let root = fs.superblock().root_inode;
        let other = fs.resolve_path("/other.txt").unwrap();
        fs.set_autocommit(false);
        let a = fs.create_file(root, "a.txt".into()).unwrap();
        fs.write_data(a, 0, b"first").unwrap();
        let r0 = fs.test_device_mut().reads;
        fs.test_device_mut().read_fault = j;
        let r = fs.write_data(other, 0, &more);
        (fs, r0, r, root)
    };
    let (mut probe, r0, r, _) = run(None);
    assert!(r.is_ok());
    let r1 = probe.test_device_mut().reads;
    let (mut kept, mut dropped) = (0, 0);
    for j in r0..r1 {
        let (mut fs, _, r, root) = run(Some(j));
        assert!(!matches!(r, Err(FileSystemError::NoSpace)), "read {j}: NoSpace for a read error");
        let fault = matches!(&r, Err(FileSystemError::Storage(e)) if format!("{e}").contains("refcount map leaf unreadable"));
        if fault {
            assert!(fs.has_staged(), "read {j}: the refcount-map fault discarded the caller's transaction");
            kept += 1;
        }
        let discarded = r.is_err() && !fs.has_staged();
        if discarded {
            dropped += 1;
        }
        let c = fs.commit_answer();
        let img = fs.test_device_mut().medium().flatten();
        let mut m = UnaFS::mount(Dev::over(img, sc.blocks)).unwrap();
        let has_a = m.resolve_path("/a.txt").is_ok();
        match &c {
            Ok(()) => assert!(has_a || discarded, "read {j}: Landed and a.txt is not on the medium, though the transaction was not discarded"),
            Err(e) => assert!(!has_a, "read {j}: the commit answered {:?} and a.txt is on the medium", e.fate),
        }
        if fault {
            assert!(c.is_err(), "read {j}: a transaction holding the fault landed");
        }
        fs.set_autocommit(true);
        assert!(fs.create_file(root, "c.txt".into()).is_ok() || fs.standing() != Standing::Settled, "read {j}: the next transaction did not land");
    }
    // Measured: no read index of this op reaches the refcount-map fault with the caller's transaction staged (the
    // transaction's first op already loaded the leaf the op allocates from; a free region past it is a hole, never read):
    // the kept-fault branch of `txn_guard` is not reached by this test (listed as a survivor in the evidence).
    eprintln!("[fk txn] {} read indexes inside the caller's write_data; {kept} met the refcount-map fault and kept the transaction (its commit NotLanded); {dropped} discarded it", r1 - r0);
}

// ---------------------------------------------------------------- the survivors M11 and M14

/// M11 (fs.rs `ident_check`'s missing identity): with the identity incomplete (the test seam), a slot write that errs after
/// landing and one that errs without landing both answer Unknown — never Landed, never NotLanded.
#[test]
fn incomplete_identity_never_settles() {
    let sc = scene_named("v7/data");
    let mut probe = mounted(&sc, false);
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let s = probe.test_device_mut().slot_writes[0];
    for m in [Mode::ErrAfter, Mode::ErrBefore] {
        let mut fs = mounted(&sc, false);
        fs.test_identity_cap(Some(1));
        fs.test_device_mut().fault = Some((s, m));
        let a = exec(&sc, &mut fs);
        eprintln!("[fk m11] identity capped, slot write {m:?}: {a:?}");
        let A::Unknown(d, _) = a else { panic!("{m:?}: expected Unknown with an incomplete identity, got {a:?}") };
        assert_eq!(d.ident_blocks(), None);
        assert_eq!(d.why(), Some(Unsettled::NoIdentity));
    }
}

/// M14 (fs.rs `drop_cause`): on a full versioned volume, the version drop's commit is in doubt (its slot write Ok, the flush
/// after it and the settle's flush fail): the replace answers NotLanded with cause MustRemount, not the drop's I/O error.
#[test]
fn drop_commit_doubt_answers_mustremount() {
    let sc = scene_named("full-versioned/data");
    let mut probe = mounted(&sc, false);
    probe.test_device_mut().flushes = 0;
    assert!(matches!(exec(&sc, &mut probe), A::Landed));
    let nf = probe.test_device_mut().flushes;
    let mut hits = 0;
    for f in 0..nf {
        let mut fs = mounted(&sc, false);
        fs.test_device_mut().flushes = 0;
        fs.test_device_mut().flush_fault = Some((f, true));
        let slots0 = fs.commit_stats().slot_writes_issued;
        let a = exec(&sc, &mut fs);
        let issued = fs.commit_stats().slot_writes_issued - slots0;
        if let A::NotLanded(cause) = &a {
            if fs.standing() == Standing::Unknown && issued == 1 {
                hits += 1;
                eprintln!("[fk m14] flush {f} fails for good: the drop commit is in doubt -> NotLanded({cause})");
                // UNAFSCONTRACT5 (SR10261): CHANGED from `MustRemount` — the drop's own doubt is handed back in the cause
                // (not at risk: its slot write returned Ok), never the flush's I/O error and never as the replace's doubt.
                assert!(cause.starts_with("DropInDoubt("), "the drop commit's own cause leaked into the replace's answer: {cause}");
            }
        }
    }
    assert!(hits > 0, "no run reached a drop commit in doubt");
}

// ---------------------------------------------------------------- UNAFSCONTRACT5 (SR10261): M16 in the quick stage

/// The held blocks of a split replace are in the doubt's identity. A split replace (`hold_fresh`, `Staged`) committed
/// WHOLE (`commit_answer` after Staged: the held blocks are written by the commit itself), its root-slot write lands and
/// answers Err, every later flush fails: Unknown, the doubt UNCHECKED. Then one of the NEW file's blocks (a held block)
/// is zeroed on the medium: a fresh mount reads neither file, so a resolve through that medium must not answer Landed.
/// Under review 4's M16 (the commit skips noting held blocks into the identity) it answers Landed.
#[test]
fn m16_a_held_block_is_in_the_doubts_identity() {
    let sc = scene_named("v7/split");
    let run = |fault: Option<u64>| {
        let mut fs = mounted(&sc, false);
        let id = fs.resolve_path(DOC).unwrap();
        fs.set_autocommit(false);
        fs.hold_fresh(true);
        let r = fs.replace_data(id, &sc.new, false);
        fs.hold_fresh(false);
        assert!(matches!(r, Replaced::Staged(_)), "the split replace stages: {:?}", of_replace(r));
        if let Some(k) = fault {
            let d = fs.test_device_mut();
            d.fault = Some((k, Mode::ErrAfter));
            d.fail_flushes_after_fault = true;
        }
        let a = of_commit(fs.commit_answer());
        fs.set_autocommit(true);
        (fs, a)
    };
    let (mut probe, a) = run(None);
    assert!(matches!(a, A::Landed), "the healthy run: {a:?}");
    let k = *probe.test_device_mut().slot_writes.last().expect("a root-slot write");
    let (mut fs, a) = run(Some(k));
    let A::Unknown(doubt, cause) = a else { panic!("the slot write landed and erred, flushes fail: {a:?}") };
    eprintln!("[m16] slot write {k} ErrAfter, flushes fail: Unknown({cause}) at_risk={} damaged={}", doubt_at_risk(&doubt), doubt_damaged(&doubt));
    let img = with_cache(fs.test_device_mut());
    assert_eq!(look(&sc, img.clone()), Seen::New, "the commit's every block reached the medium");
    assert!(matches!(doubt.resolve(&mut Dev::over(img.clone(), sc.blocks)), Landing::Landed), "the whole medium resolves Landed");
    // A held block: one holding the new file's first block of bytes.
    let first = &sc.new[..BLK];
    let held = (0..sc.blocks).find(|b| &img[(*b as usize) * BLK..(*b as usize + 1) * BLK] == first).expect("the new file's first block on the medium");
    let mut bad = (*img).clone();
    bad[held as usize * BLK..(held as usize + 1) * BLK].fill(0);
    let bad = Arc::new(bad);
    assert!(look(&sc, bad.clone()) != Seen::New, "zeroing block {held} spoils the new file");
    let l = doubt.resolve(&mut Dev::over(bad, sc.blocks));
    eprintln!("[m16] held block {held} zeroed: resolve -> {}", match &l {
        Landing::Unknown(u) => format!("Unknown(why={})", doubt_why(u)),
        l => format!("{l:?}"),
    });
    assert!(matches!(l, Landing::Unknown(_)), "a held block is not in the doubt's identity: the resolve answers {l:?} for a medium that reads neither file");
}

// ---------------------------------------------------------------- UNAFSPERMIT (SR10262): the full scenes without a permit

/// The `full-versioned/*` scenes with NO permit (an unattended writer): the healthy run answers NotLanded(NoSpace),
/// issues no root-slot write, and every version stays on the medium.
#[test]
fn full_versioned_without_a_permit_refuses_and_keeps_every_version() {
    for n in ["full-versioned/data", "full-versioned/split"] {
        let mut sc = scene_named(n);
        sc.permit = None;
        let mut fs = mounted(&sc, false);
        let st0 = fs.commit_stats();
        let a = exec(&sc, &mut fs);
        let st1 = fs.commit_stats();
        assert!(matches!(&a, A::NotLanded(c) if c == "NoSpace"), "{n}: {a:?}");
        assert_eq!(st1.slot_writes_issued, st0.slot_writes_issued, "{n}: no slot write");
        assert_eq!((st1.versions_dropped, st1.versions_permitted), (st0.versions_dropped, st0.versions_permitted), "{n}");
        let img = fs.test_device_mut().medium().flatten();
        assert_eq!(versions_on(&sc, img), versions_on(&sc, sc.base.clone()), "{n}: every version kept");
    }
}
