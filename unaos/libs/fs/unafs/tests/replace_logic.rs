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

//! UNAFSREPLACE (LEDGER SR10243, SAFE-SAVE-PLAN step S2): `replace_data` and `replace_fresh` under every fault at
//! every block write, on the real crate over a RAM block device.
//!
//! The device ([`Dev`]) is a shared base image plus a per-run overlay of written blocks; it counts block writes
//! (`write_block` and the root flip's `write_sector_in_block`, one each) and fails write k in one of five ways:
//! * `ErrBefore` — the write is refused, nothing lands, the device stays up;
//! * `ErrAfter` — the write lands, then answers an error, the device stays up;
//! * `CutBefore` — power cut: that write and every later read, write and flush fail;
//! * `CutAfter` — the write lands, then the power cut;
//! * `Torn` — the write lands as garbage (a root-slot write: that 512 B slot garbage, the other intact), then the cut.
//!
//! For each case, N is the clean run's write count, and for every k in 0..=N and every mode the op runs on a fresh copy
//! of the volume, the volume is remounted from the medium and checked ([`check`]): the newest valid root is the old tree
//! or the new tree; the file is exactly the old bytes or exactly the new; the attribute rows (`owner`, `grants:*`) are
//! the old ones (`replace_data`) or the given ones (`replace_fresh`); the versions are as the verb promises for that
//! side; the verb's answer agrees with the medium wherever the device let it answer; every other file is byte-identical
//! (data, attributes, versions); fsck is clean; the free count is the old tree's or the clean run's; a repair on a copy
//! reclaims 0 blocks; no allocated inode lacks a name; and none of the old file's blocks changed while the op ran (a
//! reader planned on the old root reads the old bytes until the generation moves).
//!
//! Both drivers: autocommit (the op commits itself), and the kernel's split path (`splitwrite::run`'s shape: the op
//! under autocommit off + `hold_fresh`, `take_again`, `stage`, `write_staged`, `flip`; a failed write phase commits
//! whole, a Restage commits, a Lost reruns).
//!
//! UNAFSCONTRACT (LEDGER SR10245): every run is also judged by THE answer rule (`common/replace_harness.rs` `judge`):
//! `Landed` => the remount shows the new tree; `NotLanded` => the old; `Unknown` only when a fault hit at or after a
//! root-slot write, and then `resolve()` (power back) and `Doubt::resolve` on the medium answer the remount's side; a
//! Poisoned or Unknown instance refuses a change with `MustRemount` and writes nothing. Beyond the write faults, READ
//! faults: every read of the clean run failing alone, and every write k in ErrBefore / ErrAfter followed by every read
//! after it (the unwind's reload included) failing. Each case prints its counts per answer (`[contract]` lines).

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

// ---------------------------------------------------------------- the check

struct Reference {
    generation: u64,
    free: u64,
    new_id: u64,
}

fn check(sc: &Scene, verb: Verb, new: &[u8], refr: &Reference, r: &Run, t: &mut Tally, what: &str) {
    assert_eq!(r.watch_bad, 0, "{what}: a block of the old file changed while the op ran");
    let mut m = UnaFS::mount(r.medium.clone()).unwrap_or_else(|e| panic!("{what}: remount: {e:?}"));
    let g = m.root_generation();
    let side = if g == sc.gen0 {
        Side::Old
    } else if g == refr.generation {
        Side::New
    } else {
        // A root that is neither: say what the file holds there (the mix a reader would get).
        let held = match m.resolve_path(DOC) {
            Err(_) => String::from("the name is absent"),
            Ok(id) => {
                let size = m.read_inode(id).map(|i| i.size).unwrap_or(0);
                let d = m.read_data(id, 0, size).unwrap_or_default();
                let kind = if d.is_empty() { "empty" } else if new.starts_with(&d) { "a prefix of the new bytes" } else { "other bytes" };
                format!("{size} bytes, {kind}")
            }
        };
        panic!("{what}: generation {g} is neither the old {} nor the new {}; doc.txt holds {held}", sc.gen0, refr.generation)
    };

    // The verb's answer against the medium (SR10245).
    if let Some(id) = judge(r, side, t, what) {
        match verb {
            Verb::Fresh => assert_eq!(id, refr.new_id, "{what}: returned id"),
            Verb::Data { .. } => assert_eq!(Some(id), sc.old.as_ref().map(|(i, _)| *i), "{what}: returned id"),
        }
    }

    // The file.
    let found = m.resolve_path(DOC).ok();
    match (verb, side) {
        (_, Side::Old) => match &sc.old {
            Some((id, v)) => {
                assert_eq!(found, Some(*id), "{what}: old link");
                assert!(view(&mut m, *id) == *v, "{what}: the old file is not exactly the old file");
            }
            None => assert_eq!(found, None, "{what}: the name appeared on the old side"),
        },
        (Verb::Data { keep }, Side::New) => {
            let (id, v) = sc.old.as_ref().unwrap();
            assert_eq!(found, Some(*id), "{what}: replace_data moved the link");
            let now = view(&mut m, *id);
            assert!(now.data == new, "{what}: the new contents are not exactly the new bytes");
            assert_eq!(now.attrs, v.attrs, "{what}: the rows changed");
            if keep && !v.data.is_empty() {
                assert_eq!(now.versions.len(), v.versions.len() + 1, "{what}: one version kept");
                assert_eq!(&now.versions[1..], &v.versions[..], "{what}: the earlier versions");
                assert!(now.versions[0].2 == v.data, "{what}: the kept version is the old contents");
            } else {
                assert_eq!(now.versions, v.versions, "{what}: no version kept");
            }
        }
        (Verb::Fresh, Side::New) => {
            let id = found.unwrap_or_else(|| panic!("{what}: the new link is missing"));
            assert_eq!(id, refr.new_id, "{what}: the new inode");
            let now = view(&mut m, id);
            assert!(now.data == new, "{what}: the new contents are not exactly the new bytes");
            assert_eq!(now.attrs, new_attrs(), "{what}: the fresh inode's rows");
            // UNAFSPERMIT (SR10262, R3-C-1): the old file's ring is carried (seqs kept) and, versioning on (as `run_with`
            // sets it), the replaced contents are its newest version.
            match &sc.old {
                Some((_, v)) if !v.data.is_empty() => {
                    assert_eq!(now.versions.len(), v.versions.len() + 1, "{what}: the replaced contents kept");
                    assert!(now.versions[0].2 == v.data, "{what}: the newest version is the replaced contents");
                    assert_eq!(&now.versions[1..], &v.versions[..], "{what}: the carried ring");
                }
                Some((_, v)) => assert_eq!(now.versions, v.versions, "{what}: the carried ring"),
                None => assert!(now.versions.is_empty(), "{what}: a fresh inode with no old file has no versions"),
            }
            if let Some((old_id, _)) = &sc.old {
                assert_ne!(id, *old_id);
                assert!(matches!(m.read_inode(*old_id), Err(FileSystemError::NotFound)), "{what}: the old inode was not released");
            }
            assert_eq!(m.query("owner == \"erin\"").unwrap().iter().map(|h| h.inode_id).collect::<Vec<_>>(), vec![id], "{what}: index");
        }
    }
    if side == Side::Old && verb == Verb::Fresh {
        assert!(m.query("owner == \"erin\"").unwrap().is_empty(), "{what}: the new rows leaked into the old index");
    }
    if found.is_some() {
        assert!(m.find_names("doc", 8).unwrap().hits.iter().any(|h| h.path == "/doc.txt"), "{what}: name index");
    }

    // Everything else, and the volume.
    for (p, want) in OTHERS.iter().zip(&sc.others) {
        let id = m.resolve_path(p).unwrap();
        assert!(view(&mut m, id) == *want, "{what}: {p} changed");
    }
    let report = m.fsck(false).unwrap();
    assert!(report.is_clean(), "{what}: fsck {report:?}");
    let want_free = if side == Side::Old { sc.free0 } else { refr.free };
    assert_eq!(m.free_blocks(), want_free, "{what}: free count (a leak or a double free)");
    assert!(unnamed_inodes(&mut m).is_empty(), "{what}: an allocated inode with no name");
    let mut rep = UnaFS::mount(r.medium.clone()).unwrap();
    let rr = rep.fsck(true).unwrap();
    assert_eq!(rr.reclaimed_blocks, 0, "{what}: repair reclaimed blocks");
    assert_eq!(rep.free_blocks(), want_free, "{what}: repair moved the free count");
}

/// The whole enumeration of one case: N from the clean run, then every write k in 0..=N in every mode; every read j of
/// the clean run failing; every write k in ErrBefore / ErrAfter followed by every later read failing.
fn enumerate(name: &str, old: Option<&[u8]>, new: &[u8], verb: Verb, path: Path) -> Tally {
    let sc = scene(old);
    let clean = run(&sc, verb, path, new, None);
    let new_id = match clean.ans {
        Ans::Landed(id) => id,
        ref a => panic!("{name}: clean run answered {a:?}"),
    };
    let (n, nr) = (clean.writes, clean.reads);
    let refr = {
        let m = UnaFS::mount(clean.medium.clone()).unwrap();
        Reference { generation: m.root_generation(), free: m.free_blocks(), new_id }
    };
    let one_commit = refr.generation == sc.gen0 + 1; // asserted after the enumeration, so a second commit shows what a cut between them leaves
    check(&sc, verb, new, &refr, &clean, &mut Tally::default(), &format!("{name} clean"));
    let (mut tw, mut tr, mut tc) = (Tally::default(), Tally::default(), Tally::default());
    let mut spans: Vec<(u64, Mode, u64, u64)> = Vec::new();
    for k in 0..=n {
        for mode in MODES {
            let r = run(&sc, verb, path, new, Some((k, mode)));
            if matches!(mode, Mode::ErrBefore | Mode::ErrAfter) {
                if let Some(a) = r.reads_at_fault {
                    spans.push((k, mode, a, r.reads));
                }
            }
            check(&sc, verb, new, &refr, &r, &mut tw, &format!("{name} {path:?} write k={k}/{n} {mode:?}"));
        }
    }
    for j in 0..nr {
        let r = run_with(&sc, verb, path, new, |d| d.read_fault = Some(j));
        check(&sc, verb, new, &refr, &r, &mut tr, &format!("{name} {path:?} read j={j}/{nr}"));
    }
    let mut want_tc = 0;
    for &(k, mode, a, end) in &spans {
        for j in a..end {
            want_tc += 1;
            let r = run_with(&sc, verb, path, new, |d| {
                d.fault = Some((k, mode));
                d.read_fault = Some(j);
            });
            check(&sc, verb, new, &refr, &r, &mut tc, &format!("{name} {path:?} write k={k} {mode:?} then read j={j}"));
        }
    }
    eprintln!("[contract] case={name} path={path:?} kind=write N={n} {}", tw.line());
    eprintln!("[contract] case={name} path={path:?} kind=read R={nr} {}", tr.line());
    eprintln!("[contract] case={name} path={path:?} kind=write+read {}", tc.line());
    assert!(one_commit, "{name}: one commit");
    assert_eq!(tw.runs, (n + 1) * MODES.len() as u64);
    assert_eq!(tr.runs, nr);
    assert_eq!(tc.runs, want_tc);
    assert!(tw.old > 0 && tw.new > 0, "{name}: both sides reached");
    let mut all = tw;
    all.add(&tr);
    all.add(&tc);
    all
}

fn sizes() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (pattern(20, BLK), pattern(21, 3 * BLK + 100), pattern(22, BIG))
}

// ---------------------------------------------------------------- replace_data

fn data_small(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (b1, sv, _) = sizes();
    let (b1b, svb) = (pattern(30, BLK), pattern(31, 3 * BLK + 100));
    let keep = Verb::Data { keep: true };
    let drop = Verb::Data { keep: false };
    enumerate("data empty->1blk", Some(&e), &b1, keep, path);
    enumerate("data 1blk->empty", Some(&b1), &e, keep, path);
    enumerate("data 1blk->1blk", Some(&b1), &b1b, keep, path);
    enumerate("data 3blk->3blk", Some(&sv), &svb, keep, path);
    enumerate("data 1blk->3blk", Some(&b1), &sv, keep, path);
    enumerate("data 3blk->1blk", Some(&sv), &b1, keep, path);
    enumerate("data 1blk->3blk nokeep", Some(&b1), &sv, drop, path);
    enumerate("data 3blk->1blk nokeep", Some(&sv), &b1, drop, path);
}

fn data_big(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (_, sv, big) = sizes();
    let keep = Verb::Data { keep: true };
    enumerate("data empty->big nokeep", Some(&e), &big, Verb::Data { keep: false }, path);
    enumerate("data empty->big", Some(&e), &big, keep, path);
    enumerate("data 3blk->big", Some(&sv), &big, keep, path);
    enumerate("data big->3blk", Some(&big), &sv, keep, path);
}

#[test]
fn replace_data_small_autocommit() {
    data_small(Path::Auto);
}

#[test]
fn replace_data_small_split() {
    data_small(Path::Split);
}

#[test]
fn replace_data_big_autocommit() {
    data_big(Path::Auto);
}

#[test]
fn replace_data_big_split() {
    data_big(Path::Split);
}

// ---------------------------------------------------------------- replace_fresh

fn fresh_small(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (b1, sv, _) = sizes();
    let (b1b, svb) = (pattern(30, BLK), pattern(31, 3 * BLK + 100));
    let f = Verb::Fresh;
    enumerate("fresh absent->empty", None, &e, f, path);
    enumerate("fresh absent->1blk", None, &b1, f, path);
    enumerate("fresh absent->3blk", None, &sv, f, path);
    enumerate("fresh empty->1blk", Some(&e), &b1, f, path);
    enumerate("fresh 1blk->empty", Some(&b1), &e, f, path);
    enumerate("fresh 1blk->1blk", Some(&b1), &b1b, f, path);
    enumerate("fresh 3blk->3blk", Some(&sv), &svb, f, path);
    enumerate("fresh 1blk->3blk", Some(&b1), &sv, f, path);
    enumerate("fresh 3blk->1blk", Some(&sv), &b1, f, path);
}

fn fresh_big(path: Path) {
    let (_, sv, big) = sizes();
    let f = Verb::Fresh;
    enumerate("fresh absent->big", None, &big, f, path);
    enumerate("fresh 3blk->big", Some(&sv), &big, f, path);
    enumerate("fresh big->3blk", Some(&big), &sv, f, path);
}

#[test]
fn replace_fresh_small_autocommit() {
    fresh_small(Path::Auto);
}

#[test]
fn replace_fresh_small_split() {
    fresh_small(Path::Split);
}

#[test]
fn replace_fresh_big_autocommit() {
    fresh_big(Path::Auto);
}

#[test]
fn replace_fresh_big_split() {
    fresh_big(Path::Split);
}

// ---------------------------------------------------------------- one commit, the reader, the refusals

#[test]
fn each_replace_is_one_commit_and_writes_nothing_under_the_split_op() {
    let (b1, sv, big) = sizes();
    for (verb, old) in [(Verb::Data { keep: true }, Some(&sv)), (Verb::Fresh, Some(&sv)), (Verb::Fresh, None)] {
        for new in [&b1, &big] {
            let sc = scene(old.map(|v| &v[..]));
            let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
            fs.set_versioning(true);
            let c0 = fs.commit_stats().commits;
            fs.set_autocommit(false);
            fs.hold_fresh(true);
            let w0 = fs.test_device_mut().writes;
            let target = sc.old.as_ref().map(|(id, _)| *id).unwrap_or(0);
            match verb {
                Verb::Data { keep } => assert!(matches!(fs.replace_data(target, new, keep), Replaced::Staged(()))),
                Verb::Fresh => assert!(matches!(fs.replace_fresh(sc.root, DOC, &new_attrs(), new), Replaced::Staged(_))),
            }
            assert!(fs.take_again().is_none(), "{verb:?}: a replace never asks for another run");
            assert_eq!(fs.test_device_mut().writes, w0, "{verb:?}: the split op wrote to the medium");
            assert_eq!(fs.commit_stats().held_direct, 0, "{verb:?}: nothing spilled");
            fs.hold_fresh(false);
            let st = fs.stage().unwrap().expect("staged");
            st.write_staged(fs.test_device_mut()).unwrap();
            assert_eq!(fs.flip(&st).unwrap(), FlipOutcome::Landed);
            assert_eq!(fs.commit_stats().commits, c0 + 1, "{verb:?}: exactly one commit");
            assert_eq!(fs.root_generation(), sc.gen0 + 1);
        }
    }
}

#[test]
fn a_reader_planned_on_the_old_root_reads_old_until_the_generation_moves() {
    // The kernel's split read: plan (extents + generation) under the lock, read the blocks off it, then check the
    // generation. Here the plan is taken before two replaces in a row; at every write of both, the planned blocks are
    // read off the medium. Old bytes while the generation is the plan's; once it moved the reader re-plans and reads the
    // new bytes exactly. The second replace may reuse the first one's released blocks (K8a allows it after the first
    // flip), which is why the generation check is the reader's guard.
    let (_, sv, big) = sizes();
    for path in [Path::Auto, Path::Split] {
        for verb in [Verb::Data { keep: false }, Verb::Fresh] {
            let sc = scene(Some(&sv));
            let (id, v) = sc.old.clone().unwrap();
            let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
            let plan_gen = fs.root_generation();
            let inode = fs.read_inode(id).unwrap();
            let plan: Vec<(u64, Vec<u8>)> = inode
                .chunks
                .iter()
                .flat_map(|e| (0..e.length.div_ceil(BLOCK_SIZE)).map(move |i| (e, i)))
                .map(|(e, i)| {
                    let at = e.logical_offset as usize + i as usize * BLK;
                    (e.physical_block + i, v.data[at..(at + BLK).min(v.data.len())].to_vec())
                })
                .collect();
            fs.test_device_mut().watch = plan.clone();
            assert!(matches!(apply(&mut fs, &sc, verb, path, &big), Ans::Landed(_)));
            assert_eq!(fs.test_device_mut().watch_bad, 0, "{verb:?} {path:?}: the old blocks changed under the first replace");
            // The reader reads its plan now: still the old bytes (released, not reused before the flip).
            let read: Vec<u8> = plan.iter().flat_map(|(b, want)| fs.test_device_mut().peek(*b)[..want.len()].to_vec()).collect();
            assert!(read == v.data, "{verb:?} {path:?}: the stale plan read a mix");
            assert_ne!(fs.root_generation(), plan_gen, "the generation moved: the reader re-plans");
            let now = fs.resolve_path(DOC).unwrap();
            let size = fs.read_inode(now).unwrap().size;
            assert!(fs.read_data(now, 0, size).unwrap() == big, "{verb:?} {path:?}: the re-plan reads the new bytes");
            // A second replace may reuse the released blocks: any planned block that changes, changes under a moved
            // generation (never under the plan's).
            let g1 = fs.root_generation();
            fs.test_device_mut().watch_bad = 0;
            let sc2 = Scene { old: Some((now, view(&mut fs, now))), ..scene_like(&sc) };
            assert!(matches!(apply(&mut fs, &sc2, verb, path, &sv), Ans::Landed(_)));
            if fs.test_device_mut().watch_bad > 0 {
                assert!(fs.root_generation() > g1 && g1 > plan_gen);
            }
            eprintln!("[replace] reader verb={verb:?} path={path:?} stale_plan_blocks_reused_by_second={}", fs.test_device_mut().watch_bad);
        }
    }
}

#[test]
fn refusals_change_nothing() {
    let (b1, sv, _) = sizes();
    let sc = scene(Some(&sv));
    let (id, v) = sc.old.clone().unwrap();
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    let dir = fs.resolve_path("/dir").unwrap();
    // A refusal is NotLanded with `unwound = false`: nothing staged, nothing discarded.
    assert!(matches!(fs.replace_data(dir, &b1, true), Replaced::NotLanded { cause: FileSystemError::IsADirectory, unwound: false }));
    let cat = fs.superblock().catalog_inode;
    assert!(matches!(fs.replace_data(cat, &b1, true), Replaced::NotLanded { cause: FileSystemError::NotFound, unwound: false }));
    assert!(matches!(fs.replace_data(4, &b1, true), Replaced::NotLanded { cause: FileSystemError::NotFound, unwound: false }), "the reclaim queue is a system object");
    assert!(matches!(fs.replace_data(999_999, &b1, true), Replaced::NotLanded { cause: FileSystemError::NotFound, unwound: false }));
    assert!(matches!(fs.replace_fresh(id, "x", &new_attrs(), &b1), Replaced::NotLanded { cause: FileSystemError::NotADirectory, unwound: false }));
    assert!(matches!(fs.replace_fresh(sc.root, "dir", &new_attrs(), &b1), Replaced::NotLanded { cause: FileSystemError::IsADirectory, unwound: false }));
    assert_eq!(fs.root_generation(), sc.gen0);
    assert_eq!(fs.test_device_mut().writes, 0, "a refusal writes nothing");
    assert!(view(&mut fs, id) == v);
    assert!(fs.fsck(false).unwrap().is_clean());
}

// ---------------------------------------------------------------- a full volume

#[test]
fn a_full_volume_refuses_honestly_and_keeps_the_old_file() {
    for path in [Path::Auto, Path::Split] {
        // 20 blocks of document, 12 usable blocks left: a replace by 15 blocks (smaller than the old 20) is refused —
        // the old contents keep their blocks until the commit (K8a), so the new ones need room of their own.
        let (mut fs, doc) = full(20, 12, false);
        let (g0, free0) = (fs.root_generation(), fs.free_blocks());
        let new = pattern(5, 15 * BLK);
        let medium0 = medium_of(&fs).flatten();
        let sc = Scene { base: medium0.clone(), root: fs.superblock().root_inode, old: Some((doc, view(&mut fs, doc))), others: Vec::new(), gen0: g0, free0 };
        let r = apply(&mut fs, &sc, Verb::Data { keep: true }, path, &new);
        assert!(matches!(&r, Ans::NotLanded { cause, .. } if cause == "NoSpace"), "{path:?}: {r:?}");
        assert_eq!(fs.no_space_kind(), Some(unafs::refmap::NoSpaceKind::Reserve));
        let r = apply(&mut fs, &sc, Verb::Fresh, path, &new);
        assert!(matches!(&r, Ans::NotLanded { cause, .. } if cause == "NoSpace"), "{path:?} fresh: {r:?}");
        assert_eq!((fs.root_generation(), fs.free_blocks()), (g0, free0), "{path:?}: nothing committed");
        if path == Path::Split {
            assert!(*medium_of(&fs).flatten() == *medium0, "split: the refused op wrote nothing to the medium");
        }
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(view(&mut m, doc) == sc.old.as_ref().unwrap().1, "{path:?}: the old file");
        assert!(m.fsck(false).unwrap().is_clean());
        // And a replace that fits lands.
        let fits = pattern(6, 8 * BLK);
        assert_eq!(apply(&mut fs, &sc, Verb::Data { keep: false }, path, &fits), Ans::Landed(doc));
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(m.read_data(doc, 0, (8 * BLK) as u64).unwrap() == fits);
        assert_eq!(m.read_inode(doc).unwrap().size, (8 * BLK) as u64);
        assert!(m.fsck(false).unwrap().is_clean());
    }
}

#[test]
fn a_full_versioned_volume_spends_old_versions_then_replaces() {
    // UNAFSPERMIT (SR10262): inside a permit listing every version, the listed versions are dropped in ONE commit (a
    // split op's drop its own staged commit) when they can make the room; then the replace lands in one commit. When
    // they cannot, NoSpace and none is dropped. (Without a permit nothing is ever dropped: tests/room_permit.rs.)
    for path in [Path::Auto, Path::Split] {
        let (mut fs, doc) = full(30, 12, true);
        fs.set_versioning(true);
        assert_eq!(fs.versions(doc).unwrap().len(), 1);
        let all: Vec<(u64, u64)> = fs.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect();
        let g0 = fs.root_generation();
        let sc = Scene { base: medium_of(&fs).flatten(), root: fs.superblock().root_inode, old: Some((doc, view(&mut fs, doc))), others: Vec::new(), gen0: g0, free0: fs.free_blocks() };
        let new = pattern(7, 20 * BLK);
        let a = fs.with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| apply(fs, &sc, Verb::Data { keep: false }, path, &new)).unwrap();
        assert_eq!(a, Ans::Landed(doc));
        assert_eq!(fs.root_generation(), g0 + 2, "{path:?}: the drop, then the replace");
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(m.read_data(doc, 0, (20 * BLK) as u64).unwrap() == new);
        assert_eq!(m.versions(doc).unwrap().len(), 0, "{path:?}: the old version paid for the room, none kept");
        assert_eq!(m.get_attribute(doc, "owner").unwrap(), Some(s("alice")));
        assert!(m.fsck(false).unwrap().is_clean());

        // Too big for the versions to pay for: refused, the version kept.
        let (mut fs, doc) = full(30, 12, true);
        fs.set_versioning(true);
        let g0 = fs.root_generation();
        let all: Vec<(u64, u64)> = fs.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect();
        let r = fs.with_room_permit(unafs::RoomPermit::versions(all), |fs| ans(fs.replace_data(doc, &pattern(8, 60 * BLK), true).map(unit_as(doc)))).unwrap();
        assert!(matches!(&r, Ans::NotLanded { cause, .. } if cause == "NoSpace"), "{r:?}");
        assert_eq!(fs.root_generation(), g0, "no drop when the drops cannot make the room");
        assert_eq!(fs.versions(doc).unwrap().len(), 1);
    }
}

// ---------------------------------------------------------------- an older build reads it

#[test]
fn images_for_an_older_build() {
    // With UNAFS_REPLACE_DUMP=<dir>, write two images the verbs produced (a replace_data that kept a version, and a
    // replace_fresh over an existing name) for `tools/unafs` built from the base commit to read and fsck.
    let Ok(dir) = std::env::var("UNAFS_REPLACE_DUMP") else {
        return;
    };
    let (_, sv, big) = sizes();
    for (name, verb) in [("replace_data.img", Verb::Data { keep: true }), ("replace_fresh.img", Verb::Fresh)] {
        let sc = scene(Some(&sv));
        let r = run(&sc, verb, Path::Split, &big, None);
        assert!(matches!(r.ans, Ans::Landed(_)));
        std::fs::write(format!("{dir}/{name}"), &*r.medium.flatten()).unwrap();
    }
    std::fs::write(format!("{dir}/expected_doc.bin"), &big).unwrap();
    std::fs::write(format!("{dir}/expected_version.bin"), &sv).unwrap();
}

// ---------------------------------------------------------------- the standing, the bound, the migration (SR10245)

#[test]
fn a_poisoned_unwind_refuses_every_change_until_remount() {
    // A failed op whose unwind cannot reload (every read fails for a while): NotLanded (no slot write was issued), the
    // instance Poisoned, every change refused with MustRemount and nothing written — and it stays so after reads work
    // again (today's poison was cleared by the next unwind that read). A new mount is Settled.
    let (_, sv, _) = sizes();
    let sc = scene(Some(&sv));
    let (id, v) = sc.old.clone().unwrap();
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    let w0 = fs.test_device_mut().writes;
    fs.test_device_mut().fault = Some((w0, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1_000;
    let a = fs.replace_data(id, &pattern(5, 2 * BLK), true);
    assert!(matches!(a, Replaced::NotLanded { unwound: true, .. }), "{a:?}");
    assert_eq!(fs.standing(), Standing::Poisoned);
    // UNAFSCONTRACT3 (SR10250): the instance hands out no doubt; the answer carried none (NotLanded).
    fs.test_device_mut().revive();
    let w1 = fs.test_device_mut().writes;
    assert!(matches!(fs.create_file(sc.root, "x".into()), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.write_data(id, 0, b"x"), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.unlink(sc.root, DOC), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.commit(), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.stage(), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.fsck(true), Err(FileSystemError::MustRemount)));
    assert!(matches!(fs.replace_fresh(sc.root, DOC, &new_attrs(), b"x"), Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false }));
    assert_eq!(fs.standing(), Standing::Poisoned, "nothing on this instance moves it back");
    assert_eq!(fs.test_device_mut().writes, w1, "a refused instance writes nothing");
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert_eq!(m.standing(), Standing::Settled);
    assert!(view(&mut m, id) == v);
    m.create_file(sc.root, "x".into()).unwrap();
}

#[test]
fn a_kept_version_larger_than_the_bound_is_kept_and_reported() {
    // UNAFSPERMIT (SR10262, R2-5): the 10 % bound of a 4096-block volume is 409 blocks: a replace that keeps a 450-block
    // old file keeps it, and ANOTHER file's older version stays; the bound is a reported figure.
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(4096), 0, unafs::superblock::VERSION).unwrap();
    fs.set_versioning(true);
    let root = fs.superblock().root_inode;
    let other = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(other, 0, &pattern(1, 2 * BLK)).unwrap();
    fs.write_data(other, 0, &pattern(2, 2 * BLK)).unwrap();
    assert_eq!(fs.versions(other).unwrap().len(), 1);
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(3, 450 * BLK)).unwrap();
    let a = fs.replace_data(doc, &pattern(4, BLK), true);
    assert!(matches!(a, Replaced::Landed(())), "{a:?}");
    assert_eq!(fs.versions(doc).unwrap().len(), 1, "the kept version, larger than the bound, stays");
    assert_eq!(fs.versions(other).unwrap().len(), 1, "another file's older version stays");
    assert!(fs.version_census().unwrap().kept > fs.version_bound_blocks(), "reported past the bound");
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn a_v6_volume_whose_first_commit_is_a_replace_answers_landed_when_the_second_migration_commit_fails() {
    // On a v6 volume the first commit migrates the maps: commit 1 (MIGRATE root) carries everything staged — the
    // replace — then block 0, then commit 2. A failure at commit 2's slot write must not turn the answer into NotLanded:
    // the replace is on the medium (a commit call's answer is Landed once any of its commits landed).
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(4096), 0, unafs::superblock::VERSION_INDEXED).unwrap();
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 2 * BLK)).unwrap();
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(2, 3 * BLK);
    let go = |fault: Option<(u64, Mode)>| {
        let mut fs = UnaFS::mount(Dev::over(base.clone(), 4096)).unwrap();
        fs.test_device_mut().writes = 0;
        fs.test_device_mut().fault = fault;
        let a = ans(fs.replace_data(doc, &new, false).map(unit_as(doc)));
        let slots = fs.test_device_mut().slot_writes.clone();
        let st = fs.standing();
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        // UNAFSCONTRACT4 (SR10258): an at-risk doubt, resolved on the medium with the power back, must answer Landed (R1).
        let resolved = match &a {
            Ans::Unknown(d) => Some(d.resolve(&mut fs.test_device_mut().medium())),
            _ => None,
        };
        (a, slots, st, data_of(&mut m, doc) == new, resolved)
    };
    let (a, slots, _, landed, _) = go(None);
    assert!(matches!(a, Ans::Landed(_)) && landed);
    assert_eq!(slots.len(), 2, "the migration's two commits");
    for mode in MODES {
        let (a, _, st, landed, resolved) = go(Some((slots[1], mode)));
        assert!(landed, "{mode:?}: commit 1 carried the replace");
        // UNAFSCONTRACT4 (SR10258): CHANGED. A cut at commit 2's slot write leaves a device that cannot be read back; the
        // crate cannot tell a sector-precise device from one that rewrote both slots, so it answers Unknown with
        // VolumeAtRisk carrying commit 1 (R0, R1) — conservative, never NotLanded — and that doubt resolves Landed once the
        // medium can be read. Every mode with the device left up still answers Landed.
        match &a {
            Ans::Landed(_) => {}
            Ans::Unknown(d) if matches!(mode, Mode::CutBefore | Mode::CutAfter | Mode::Torn) => {
                assert!(d.at_risk() && d.carries_landed(), "{mode:?}: {d:?}");
                assert_eq!(resolved, Some(Landing::Landed), "{mode:?}: the carried doubt on the medium");
            }
            a => panic!("{mode:?}: the answer is {a:?}, the replace is on the medium"),
        }
        if matches!(mode, Mode::CutBefore | Mode::CutAfter | Mode::Torn) {
            assert_ne!(st, Standing::Settled, "{mode:?}: commit 2 in doubt or unreloadable: the instance refuses");
        }
    }
}
