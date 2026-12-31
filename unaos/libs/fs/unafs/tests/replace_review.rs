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

//! UNAFSCONTRACT (LEDGER SR10245): the independent S2 review's attacks on `replace_data` / `replace_fresh`
//! (scratch/unafsreview/replace_logic.review.rs and zz_fp.rs, ~100,000 fault runs), brought into the suite and
//! adapted to the three-answer contract ([`Replaced`]). Every enumerated run is judged by THE answer rule
//! (`common/replace_harness.rs` `judge`). Specifically:
//! * `review_generation_not_enough` — the slot write lands and answers an error, the unwind's root read fails: the
//!   answer is `Unknown` (never `NotLanded`), the instance refuses changes, and the resolve step answers `Landed`
//!   with the new file on the remount;
//! * `review_caller_open_transaction` — inside a caller's open transaction the answer is `Staged`; a failing replace
//!   there is `NotLanded { unwound: true }` and the caller's staged file is gone;
//! * `review_split_drop_returns_ok_without_replacing` — the split op on a full versioned volume answers `RunAgain`;
//! * `review_rocompat_leak_*` — a failed replace (or write) leaves no VERSIONS bit for the next unrelated commit;
//! * `review_unlink_fingerprint` — unlink's write sequence (FNV-1a over every block and sector written) equals the one
//!   measured at d63dae472, before the S2 refactor.

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::BTreeMap;
use std::sync::Arc;

type OpFn<'a> = &'a dyn Fn(&mut UnaFS<Dev>) -> Replaced<u64>;
type Verify<'a> = &'a dyn Fn(&mut UnaFS<Dev>, &str);

fn rv_run_with(base: &Arc<Vec<u8>>, blocks: u64, path: Path, versioning: bool, op: OpFn, arm: impl FnOnce(&mut Dev)) -> Run {
    let mut fs = UnaFS::mount(Dev::over(base.clone(), blocks)).expect("mount");
    fs.set_versioning(versioning);
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().reads = 0;
    arm(fs.test_device_mut());
    let root = fs.superblock().root_inode;
    let a = match path {
        Path::Auto => ans(op(&mut fs)),
        Path::Split => ans(split_drive(&mut fs, |fs| op(fs))),
    };
    finish(fs, a, root)
}

fn rv_run(base: &Arc<Vec<u8>>, blocks: u64, path: Path, versioning: bool, op: OpFn, f1: Option<(u64, Mode)>, f2: Option<(u64, Mode)>) -> Run {
    rv_run_with(base, blocks, path, versioning, op, |d| {
        d.fault = f1;
        d.fault2 = f2;
    })
}

struct RvRef {
    gen0: u64,
    free0: u64,
    gen1: u64,
    free1: u64,
}

fn rv_check(r: &Run, rf: &RvRef, vo: Verify, vn: Verify, t: &mut Tally, what: &str) {
    let mut m = UnaFS::mount(r.medium.clone()).unwrap_or_else(|e| panic!("{what}: remount {e:?}"));
    let g = m.root_generation();
    let side = if g == rf.gen0 {
        Side::Old
    } else if g == rf.gen1 {
        Side::New
    } else {
        panic!("{what}: generation {g} neither {} nor {}", rf.gen0, rf.gen1)
    };
    judge(r, side, t, what);
    if side == Side::Old { vo(&mut m, what) } else { vn(&mut m, what) }
    let rep = m.fsck(false).unwrap();
    assert!(rep.is_clean(), "{what}: fsck {rep:?}");
    let want = if side == Side::Old { rf.free0 } else { rf.free1 };
    assert_eq!(m.free_blocks(), want, "{what}: free count");
    assert!(unnamed_inodes(&mut m).is_empty(), "{what}: unnamed allocated inode {:?}", unnamed_inodes(&mut m));
    let mut rep = UnaFS::mount(r.medium.clone()).unwrap();
    assert_eq!(rep.fsck(true).unwrap().reclaimed_blocks, 0, "{what}: repair reclaimed");
}

/// Every k x every mode; with `double`, every (k1 in ErrBefore/ErrAfter) then (k2 > k1 in Cut*/Torn/ErrAfter) pair.
#[allow(clippy::too_many_arguments)]
fn rv_enum(name: &str, base: &Arc<Vec<u8>>, blocks: u64, path: Path, versioning: bool, op: OpFn, vo: Verify, vn: Verify, double: bool) -> Tally {
    let (gen0, free0) = {
        let m = UnaFS::mount(Dev::over(base.clone(), blocks)).unwrap();
        (m.root_generation(), m.free_blocks())
    };
    let clean = rv_run(base, blocks, path, versioning, op, None, None);
    assert!(matches!(clean.ans, Ans::Landed(_)), "{name}: clean {:?}", clean.ans);
    let (gen1, free1) = {
        let m = UnaFS::mount(clean.medium.clone()).unwrap();
        (m.root_generation(), m.free_blocks())
    };
    let rf = RvRef { gen0, free0, gen1, free1 };
    rv_check(&clean, &rf, vo, vn, &mut Tally::default(), &format!("{name} clean"));
    let mut t = Tally::default();
    let n = clean.writes;
    for k in 0..=n {
        for mode in MODES {
            let r = rv_run(base, blocks, path, versioning, op, Some((k, mode)), None);
            rv_check(&r, &rf, vo, vn, &mut t, &format!("{name} {path:?} k={k}/{n} {mode:?}"));
        }
    }
    if double {
        for k in 0..n {
            for m1 in [Mode::ErrBefore, Mode::ErrAfter] {
                for j in (k + 1)..=(2 * n + 2) {
                    for m2 in [Mode::CutBefore, Mode::CutAfter, Mode::Torn, Mode::ErrAfter] {
                        let r = rv_run(base, blocks, path, versioning, op, Some((k, m1)), Some((j, m2)));
                        rv_check(&r, &rf, vo, vn, &mut t, &format!("{name} {path:?} k={k}{m1:?} j={j}{m2:?}"));
                    }
                }
            }
        }
    }
    eprintln!("[review] {name} path={path:?} N={n} double={double} {}", t.line());
    assert_eq!(gen1, gen0 + 1, "{name}: one commit");
    t
}

fn small_vol(blocks: u64) -> UnaFS<Dev> {
    clock();
    UnaFS::format_with_version(Dev::blank(blocks), 0, unafs::superblock::VERSION).expect("format")
}

/// A caller's own transaction around `f` (autocommit off), ended by the caller's commit: the commit's fate is its own
/// answer (`commit_answer`, SR10246).
fn caller_txn(fs: &mut UnaFS<Dev>, f: impl FnOnce(&mut UnaFS<Dev>) -> Replaced<u64>) -> Replaced<u64> {
    fs.set_autocommit(false);
    let a = f(fs);
    let out = match a {
        Replaced::Staged(n) => match fs.commit_answer() {
            Ok(()) => Replaced::Landed(n),
            Err(CommitError { cause, fate: CommitFate::Unknown(doubt) }) => Replaced::Unknown { cause, doubt },
            Err(CommitError { cause, .. }) => Replaced::NotLanded { cause, unwound: true },
        },
        other => other,
    };
    fs.set_autocommit(true);
    out
}

// ---- R1: two faults in one operation (an error, then a cut/err later), both verbs, both paths
#[test]
fn review_two_faults() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let base = sc.base.clone();
    let (id, ov) = sc.old.clone().unwrap();
    let root = sc.root;
    let new = pattern(40, 2 * BLK + 9);
    let vo = |m: &mut UnaFS<Dev>, w: &str| {
        assert_eq!(m.resolve_path(DOC).unwrap(), id, "{w}");
        assert!(view(m, id) == ov, "{w}: old view");
    };
    let vnd = |m: &mut UnaFS<Dev>, w: &str| {
        assert_eq!(m.resolve_path(DOC).unwrap(), id, "{w}");
        assert!(data_of(m, id) == new, "{w}: new data");
        assert_eq!(m.versions(id).unwrap().len(), ov.versions.len() + 1, "{w}");
    };
    let vnf = |m: &mut UnaFS<Dev>, w: &str| {
        let nid = m.resolve_path(DOC).unwrap();
        assert_ne!(nid, id, "{w}");
        assert!(data_of(m, nid) == new, "{w}: new data");
        assert!(matches!(m.read_inode(id), Err(FileSystemError::NotFound)), "{w}");
    };
    let opd = |fs: &mut UnaFS<Dev>| fs.replace_data(id, &new, true).map(unit_as(id));
    let opf = |fs: &mut UnaFS<Dev>| fs.replace_fresh(root, DOC, &new_attrs(), &new);
    let mut all = Tally::default();
    for path in [Path::Split, Path::Auto] {
        all.add(&rv_enum("2fault data", &base, VOL, path, true, &opd, &vo, &vnd, true));
        all.add(&rv_enum("2fault fresh", &base, VOL, path, true, &opf, &vo, &vnf, true));
    }
    eprintln!("[review] 2fault total {}", all.line());
}

// ---- R2: a fault during the remount / recovery (mount, fsck repair) after every cut
#[test]
fn review_fault_during_recovery() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, _) = sc.old.clone().unwrap();
    let new = pattern(41, 5 * BLK);
    let op = |fs: &mut UnaFS<Dev>| fs.replace_data(id, &new, true).map(unit_as(id));
    let clean = rv_run(&sc.base, VOL, Path::Auto, true, &op, None, None);
    let n = clean.writes;
    let mut mount_writes_max = 0;
    let mut repair_runs = 0;
    for k in 0..=n {
        for mode in [Mode::CutBefore, Mode::CutAfter, Mode::Torn] {
            let r = rv_run(&sc.base, VOL, Path::Auto, true, &op, Some((k, mode)), None);
            let mut m = UnaFS::mount(r.medium.clone()).unwrap();
            mount_writes_max = mount_writes_max.max(m.test_device_mut().writes);
            drop(m);
            // a repair after the cut, itself cut at every write it makes
            let mut probe = UnaFS::mount(r.medium.clone()).unwrap();
            let w0 = probe.test_device_mut().writes;
            probe.fsck(true).unwrap();
            let rn = probe.test_device_mut().writes - w0;
            for j in 0..rn {
                for m2 in MODES {
                    let mut fs = UnaFS::mount(r.medium.clone()).unwrap();
                    fs.test_device_mut().fault = Some((fs.test_device_mut().writes + j, m2));
                    let _ = fs.fsck(true);
                    let d = fs.test_device_mut().medium();
                    drop(fs);
                    let mut m = UnaFS::mount(d).unwrap_or_else(|e| panic!("k={k} {mode:?} repair cut j={j} {m2:?}: remount {e:?}"));
                    let data = data_of(&mut m, id);
                    assert!(data == new || data == sc.old.as_ref().unwrap().1.data, "k={k} repair j={j}: mix");
                    assert!(m.fsck(false).unwrap().is_clean(), "k={k} {mode:?} repair cut j={j} {m2:?}: fsck");
                    repair_runs += 1;
                }
            }
        }
    }
    eprintln!("[review] recovery: N={n} mount_writes_max={mount_writes_max} repair_fault_runs={repair_runs}");
    assert_eq!(mount_writes_max, 0, "a mount writes nothing");
}

// ---- R3: the VERSIONS rocompat bit must not leak from an unwound replace into the next commit (D4)
#[test]
fn review_rocompat_leak_after_unwind() {
    let mut fs = small_vol(4096);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 3 * BLK)).unwrap();
    assert_eq!(fs.rocompat(), 0, "a volume that never kept a version");
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(2, 2 * BLK);
    let op = |fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, true).map(unit_as(doc));
    let clean = rv_run(&base, 4096, Path::Auto, false, &op, None, None);
    let n = clean.writes;
    let (mut leaks, mut tried) = (Vec::new(), 0);
    for k in 0..=n {
        for mode in [Mode::ErrBefore, Mode::ErrAfter] {
            let mut dev = Dev::over(base.clone(), 4096);
            dev.fault = Some((k, mode));
            let mut fs = UnaFS::mount(dev).unwrap();
            let r = fs.replace_data(doc, &new, true);
            if matches!(r, Replaced::NotLanded { .. }) && fs.standing() == Standing::Settled {
                tried += 1;
                assert_eq!(fs.rocompat(), 0, "k={k} {mode:?}: the unwind left the VERSIONS bit in RAM");
                // the caller carries on: an unrelated op commits
                fs.create_file(root, "after.txt".into()).unwrap();
                let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
                let c = m.version_census().unwrap();
                if m.rocompat() != 0 && c.versions == 0 {
                    leaks.push((k, mode));
                }
            }
        }
    }
    eprintln!("[review] rocompat after a NotLanded replace_data(keep), then an unrelated commit: {} leaks of {tried} runs", leaks.len());
    assert!(tried > 0);
    assert!(leaks.is_empty(), "VERSIONS bit set on a volume that holds no version: {leaks:?}");
}

// ---- R4: inside a caller's open transaction the answer is Staged; a failing replace discards the caller's staged work
#[test]
fn review_caller_open_transaction() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, ov) = sc.old.clone().unwrap();
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    fs.set_autocommit(false);
    let pre = fs.create_file(sc.root, "pre.txt".into()).unwrap();
    fs.write_data(pre, 0, b"caller's staged work").unwrap();
    let a = fs.replace_data(id, &pattern(50, BLK), true);
    assert!(matches!(a, Replaced::Staged(())), "inside a caller's open transaction: {a:?}");
    let m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert_eq!(m.root_generation(), sc.gen0, "Staged: nothing on the medium");
    drop(m);
    assert!(fs.commit_answer().is_ok(), "the caller's commit lands");
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert!(data_of(&mut m, id) == pattern(50, BLK), "the caller's commit lands it");

    // A replace that fails inside the caller's transaction (ErrBefore at its first data write) discards that whole
    // transaction, and says so.
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    fs.set_autocommit(false);
    let pre = fs.create_file(sc.root, "pre.txt".into()).unwrap();
    fs.write_data(pre, 0, b"caller's staged work").unwrap();
    fs.test_device_mut().fault = Some((fs.test_device_mut().writes, Mode::ErrBefore));
    let a = fs.replace_data(id, &pattern(50, BLK), true);
    assert!(matches!(a, Replaced::NotLanded { unwound: true, .. }), "{a:?}");
    assert!(fs.resolve_path("/pre.txt").is_err(), "unwound: the caller's staged file is gone");
    assert_eq!(fs.standing(), Standing::Settled);
    fs.test_device_mut().fault = None;
    fs.commit().unwrap();
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert!(view(&mut m, id) == ov);
    assert!(m.resolve_path("/pre.txt").is_err(), "and never reaches the medium");

    // A refusal inside the caller's transaction stages nothing and discards nothing.
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_autocommit(false);
    let pre = fs.create_file(sc.root, "pre.txt".into()).unwrap();
    let a = fs.replace_data(999_999, b"x", false);
    assert!(matches!(a, Replaced::NotLanded { cause: FileSystemError::NotFound, unwound: false }), "{a:?}");
    assert_eq!(fs.resolve_path("/pre.txt").unwrap(), pre, "not unwound: the caller's staged file is kept");
}

// ---- R5: hard links do not exist in this crate (no link verb, no nlink field) — nothing to test.

// ---- R6: a file with a full ring of 8 fragmented versions (versions_store spilled, inode extents spilled)
fn many_versions_base(extents: usize) -> (Arc<Vec<u8>>, u64, u64, FileView, FileView) {
    let mut fs = small_vol(8192);
    fs.set_versioning(true);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
    fs.set_autocommit(false);
    for j in 0..extents {
        fs.write_data(doc, (2 * j * BLK) as u64, &pattern(j as u8, BLK)).unwrap();
    }
    fs.commit().unwrap();
    fs.set_autocommit(true);
    for v in 0..9u8 {
        fs.write_data(doc, 0, &pattern(100 + v, BLK)).unwrap(); // each keeps a version of the whole fragmented file
    }
    let other = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(other, 0, &pattern(7, BLK)).unwrap();
    fs.write_data(other, 0, &pattern(8, BLK)).unwrap();
    let ov = view(&mut fs, doc);
    let oo = view(&mut fs, other);
    assert_eq!(ov.versions.len(), 8, "ring full");
    (fs.test_device_mut().flatten(), doc, other, ov, oo)
}

#[test]
fn review_many_versions() {
    let (base, doc, other, ov, oo) = many_versions_base(200);
    let new = pattern(60, 3 * BLK + 1);
    let vo = |m: &mut UnaFS<Dev>, w: &str| {
        assert!(view(m, doc) == ov, "{w}: old");
        assert!(view(m, other) == oo, "{w}: other");
    };
    let vnd = |m: &mut UnaFS<Dev>, w: &str| {
        let v = view(m, doc);
        assert!(v.data == new, "{w}");
        assert_eq!(v.versions.len(), 8, "{w}");
        assert!(v.versions[0].2 == ov.data, "{w}: newest version = old contents");
        assert_eq!(&v.versions[1..], &ov.versions[..7], "{w}: ring shifted, oldest dropped");
        assert!(view(m, other) == oo, "{w}: other");
    };
    let vnf = |m: &mut UnaFS<Dev>, w: &str| {
        let nid = m.resolve_path(DOC).unwrap();
        assert!(data_of(m, nid) == new, "{w}");
        assert!(matches!(m.read_inode(doc), Err(FileSystemError::NotFound)), "{w}");
        let c = m.version_census().unwrap();
        assert!(c.rows.iter().all(|r| r.inode != doc), "{w}: ledger row of the old inode");
        let l = m.version_ledger().unwrap();
        assert!(l.rows.iter().all(|r| r.inode != doc), "{w}: ledger row of the old inode (stored ledger)");
        assert!(view(m, other) == oo, "{w}: other");
    };
    for path in [Path::Auto, Path::Split] {
        rv_enum("manyver data keep", &base, 8192, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, true).map(unit_as(doc)), &vo, &vnd, false);
        rv_enum("manyver fresh", &base, 8192, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(1, DOC, &new_attrs(), &new), &vo, &vnf, false);
    }
}

// ---- R7: large attributes (spilled), many attributes, index entries follow
#[test]
fn review_large_attributes() {
    let mut fs = small_vol(4096);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
    fs.set_attribute(doc, "tag".into(), s("oldtag")).unwrap();
    fs.set_attribute(doc, "big".into(), AttributeValue::Blob(vec![0xAB; 3000])).unwrap();
    fs.set_attribute(doc, "longs".into(), s(&"x".repeat(700))).unwrap();
    fs.write_data(doc, 0, &pattern(3, 2 * BLK)).unwrap();
    let ov = view(&mut fs, doc);
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let mut na = new_attrs();
    na.insert("big2".into(), AttributeValue::Blob(vec![0xCD; 5000]));
    na.insert("tag".into(), s("newtag"));
    for i in 0..40 {
        na.insert(format!("k{i:03}"), s(&format!("value-{i}")));
    }
    let new = pattern(61, BLK + 5);
    let vo = |m: &mut UnaFS<Dev>, w: &str| {
        assert!(view(m, doc) == ov, "{w}");
        assert_eq!(m.query("tag == \"oldtag\"").unwrap().iter().map(|h| h.inode_id).collect::<Vec<_>>(), vec![doc], "{w}: old index");
        assert!(m.query("tag == \"newtag\"").unwrap().is_empty(), "{w}");
    };
    let na2 = na.clone();
    let vn = |m: &mut UnaFS<Dev>, w: &str| {
        let nid = m.resolve_path(DOC).unwrap();
        let v = view(m, nid);
        assert!(v.data == new, "{w}");
        assert_eq!(v.attrs, na2, "{w}: attrs (exactly the ones passed)");
        assert!(m.query("tag == \"oldtag\"").unwrap().is_empty(), "{w}: old facts gone");
        assert_eq!(m.query("tag == \"newtag\"").unwrap().iter().map(|h| h.inode_id).collect::<Vec<_>>(), vec![nid], "{w}: new facts");
        assert_eq!(m.query("k017 == \"value-17\"").unwrap().len(), 1, "{w}");
    };
    for path in [Path::Auto, Path::Split] {
        rv_enum("largeattrs fresh", &base, 4096, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(1, DOC, &na, &new), &vo, &vn, false);
    }
    // replace_data keeps every row and every fact
    let vnd = |m: &mut UnaFS<Dev>, w: &str| {
        let v = view(m, doc);
        assert!(v.data == new, "{w}");
        assert_eq!(v.attrs, ov.attrs, "{w}");
        assert_eq!(m.query("tag == \"oldtag\"").unwrap().len(), 1, "{w}");
    };
    rv_enum("largeattrs data", &base, 4096, Path::Split, true, &|fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, false).map(unit_as(doc)), &vo, &vnd, false);
    // a very large attribute set that cannot fit an inode: refused and nothing changes, or landed whole
    let mut huge = BTreeMap::new();
    for i in 0..400 {
        huge.insert(format!("attribute-key-{i:04}"), s(&format!("a-value-of-some-length-{i:04}")));
    }
    let mut fs = UnaFS::mount(Dev::over(base.clone(), 4096)).unwrap();
    let g0 = fs.root_generation();
    let a = ans(fs.replace_fresh(1, DOC, &huge, &new));
    eprintln!("[review] huge attribute set (400 inline rows): replace_fresh -> {a:?}");
    match a {
        Ans::NotLanded { .. } => {
            assert_eq!(fs.root_generation(), g0);
            assert!(view(&mut fs, doc) == ov);
            assert!(fs.fsck(false).unwrap().is_clean());
        }
        Ans::Landed(_) => {
            let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
            let nid = m.resolve_path(DOC).unwrap();
            assert_eq!(view(&mut m, nid).attrs, huge);
            assert!(m.fsck(false).unwrap().is_clean());
        }
        a => panic!("{a:?}"),
    }
}

// ---- R8: a big directory; name absent and present
#[test]
fn review_big_directory() {
    let mut fs = small_vol(4096);
    let root = fs.superblock().root_inode;
    let d = fs.mkdir(root, "d".into()).unwrap();
    let batch: Vec<unafs::fs::BatchFile> = (0..1500)
        .map(|i| unafs::fs::BatchFile { name: format!("entry-with-a-longish-name-{i:05}"), attributes: BTreeMap::new(), data: Vec::new() })
        .collect();
    fs.create_files_batch(d, batch).unwrap();
    let doc = fs.create_file(d, "zz-doc".into()).unwrap();
    fs.write_data(doc, 0, &pattern(5, BLK)).unwrap();
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(62, 2 * BLK);
    let vo_abs = |m: &mut UnaFS<Dev>, w: &str| {
        assert!(m.resolve_path("/d/aa-new").is_err(), "{w}");
        assert_eq!(m.ls(d).unwrap().len(), 1501, "{w}");
    };
    let vn_abs = |m: &mut UnaFS<Dev>, w: &str| {
        let id = m.resolve_path("/d/aa-new").unwrap();
        assert!(data_of(m, id) == new, "{w}");
        assert_eq!(m.ls(d).unwrap().len(), 1502, "{w}");
    };
    let vo_pre = |m: &mut UnaFS<Dev>, w: &str| {
        assert_eq!(m.resolve_path("/d/zz-doc").unwrap(), doc, "{w}");
        assert!(data_of(m, doc) == pattern(5, BLK), "{w}");
    };
    let vn_pre = |m: &mut UnaFS<Dev>, w: &str| {
        let id = m.resolve_path("/d/zz-doc").unwrap();
        assert_ne!(id, doc, "{w}");
        assert!(data_of(m, id) == new, "{w}");
        assert_eq!(m.ls(d).unwrap().len(), 1501, "{w}");
    };
    rv_enum("bigdir absent", &base, 4096, Path::Auto, false, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(d, "aa-new", &new_attrs(), &new), &vo_abs, &vn_abs, false);
    rv_enum("bigdir present", &base, 4096, Path::Split, false, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(d, "zz-doc", &new_attrs(), &new), &vo_pre, &vn_pre, false);
}

// ---- R9: exactly enough free space, and one block too few; replace_fresh needs one block more than replace_data
#[test]
fn review_space_threshold() {
    let mut first: Vec<(Verb, Path, u64)> = Vec::new();
    for verb in [Verb::Data { keep: false }, Verb::Data { keep: true }, Verb::Fresh] {
        for path in [Path::Auto, Path::Split] {
            let mut found = None;
            for left in 0..40u64 {
                let (mut fs, doc) = full(20, left, false);
                fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
                let root = fs.superblock().root_inode;
                let new = pattern(5, 15 * BLK);
                let base = fs.test_device_mut().flatten();
                let free_before = fs.free_blocks();
                drop(fs);
                let op = |fs: &mut UnaFS<Dev>| match verb {
                    Verb::Data { keep } => fs.replace_data(doc, &new, keep).map(unit_as(doc)),
                    Verb::Fresh => fs.replace_fresh(root, DOC, &new_attrs(), &new),
                };
                let r = rv_run(&base, 512, path, false, &op, None, None);
                let mut m = UnaFS::mount(r.medium.clone()).unwrap();
                assert!(m.fsck(false).unwrap().is_clean());
                match &r.ans {
                    Ans::NotLanded { cause, .. } if cause == "NoSpace" => {
                        let g0 = UnaFS::mount(Dev::over(base.clone(), 512)).unwrap().root_generation();
                        assert_eq!(m.root_generation(), g0, "{verb:?} {path:?} left={left}: refused but committed");
                        assert!(data_of(&mut m, doc) == pattern(2, 20 * BLK));
                    }
                    Ans::Landed(_) => {
                        found = Some(free_before);
                        // the threshold case: enumerate every fault
                        let ov = {
                            let mut m0 = UnaFS::mount(Dev::over(base.clone(), 512)).unwrap();
                            view(&mut m0, doc)
                        };
                        let vo = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, doc) == ov, "{w}");
                        let vn = |m: &mut UnaFS<Dev>, w: &str| {
                            let id = m.resolve_path(DOC).unwrap();
                            assert!(data_of(m, id) == new, "{w}");
                        };
                        rv_enum(&format!("threshold {verb:?} left={left}"), &base, 512, path, false, &op, &vo, &vn, false);
                        break;
                    }
                    a => panic!("{verb:?} {path:?} left={left}: {a:?}"),
                }
            }
            eprintln!("[review] space threshold {verb:?} {path:?}: first success with {found:?} usable blocks free (15-block replace of a 20-block file)");
            first.push((verb, path, found.expect("a threshold")));
        }
    }
    for path in [Path::Auto, Path::Split] {
        let at = |v: Verb| first.iter().find(|(x, p, _)| *x == v && *p == path).unwrap().2;
        assert_eq!(at(Verb::Fresh), at(Verb::Data { keep: false }) + 1, "{path:?}: replace_fresh needs one block more than replace_data");
    }
}

// ---- R10: a reader through a retained snapshot; identical bytes; zero->zero
#[test]
fn review_snapshot_identical_zero() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, ov) = sc.old.clone().unwrap();
    for verb in [Verb::Data { keep: true }, Verb::Fresh] {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.set_versioning(true);
        let g = fs.snapshot_create("s".into(), "alice".into(), 1).unwrap();
        let a = match verb {
            Verb::Data { keep } => ans(fs.replace_data(id, &pattern(70, 4 * BLK), keep).map(unit_as(id))),
            Verb::Fresh => ans(fs.replace_fresh(sc.root, DOC, &new_attrs(), &pattern(70, 4 * BLK))),
        };
        assert!(matches!(a, Ans::Landed(_)), "{verb:?}: {a:?}");
        {
            let mut sv = fs.open_snapshot(g).unwrap();
            let sid = sv.resolve_path(DOC).unwrap();
            assert_eq!(sid, id);
            let size = sv.read_inode(sid).unwrap().size;
            assert!(sv.read_data(sid, 0, size).unwrap() == ov.data, "{verb:?}: snapshot reads the old bytes");
        }
        assert!(fs.fsck(false).unwrap().is_clean(), "{verb:?}: fsck with snapshot");
        fs.snapshot_drop(g).unwrap();
        assert!(fs.fsck(false).unwrap().is_clean(), "{verb:?}: fsck after drop");
        let mut rep = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        assert_eq!(rep.fsck(true).unwrap().reclaimed_blocks, 0, "{verb:?}: leak after snapshot drop");
    }
    // identical bytes, and zero -> zero, enumerated
    let vo = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, id) == ov, "{w}");
    let ident = ov.data.clone();
    let vn_same = |m: &mut UnaFS<Dev>, w: &str| {
        let v = view(m, id);
        assert!(v.data == ident, "{w}");
        assert_eq!(v.versions.len(), ov.versions.len() + 1, "{w}: identical bytes still keep a version");
    };
    for path in [Path::Auto, Path::Split] {
        rv_enum("identical keep", &sc.base, VOL, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_data(id, &ident, true).map(unit_as(id)), &vo, &vn_same, false);
    }
    let sc0 = scene(Some(&[]));
    let (id0, ov0) = sc0.old.clone().unwrap();
    let vo0 = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, id0) == ov0, "{w}");
    let vn0 = |m: &mut UnaFS<Dev>, w: &str| {
        let v = view(m, id0);
        assert!(v.data.is_empty() && v.versions == ov0.versions, "{w}");
    };
    for path in [Path::Auto, Path::Split] {
        rv_enum("zero->zero data", &sc0.base, VOL, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_data(id0, &[], true).map(unit_as(id0)), &vo0, &vn0, false);
        let vn0f = |m: &mut UnaFS<Dev>, w: &str| {
            let n = m.resolve_path(DOC).unwrap();
            assert_ne!(n, id0, "{w}");
            assert!(data_of(m, n).is_empty(), "{w}");
        };
        rv_enum("zero->zero fresh", &sc0.base, VOL, path, true, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(1, DOC, &new_attrs(), &[]), &vo0, &vn0f, false);
    }
}

// ---- R11: extent boundaries: fragmented free space so the new contents straddle the inline-extent wall
#[test]
fn review_extent_wall() {
    let mut fs = small_vol(4096);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    fs.set_autocommit(false);
    for j in 0..900u64 {
        fs.write_data(a, j * BLOCK_SIZE, &pattern(1, BLK)).unwrap();
        fs.write_data(b, j * BLOCK_SIZE, &pattern(2, BLK)).unwrap();
    }
    fs.commit().unwrap();
    fs.set_autocommit(true);
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(3, 2 * BLK)).unwrap();
    fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
    fs.unlink(root, "b").unwrap(); // free space: every other block
    let base = fs.test_device_mut().flatten();
    let ov = view(&mut fs, doc);
    drop(fs);
    for nblk in [165usize, 167, 168, 169, 170, 171, 172] {
        let new = pattern(10, nblk * BLK - 17);
        let vo = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, doc) == ov, "{w}");
        let vn = |m: &mut UnaFS<Dev>, w: &str| assert!(data_of(m, doc) == new, "{w}");
        let vnf = |m: &mut UnaFS<Dev>, w: &str| {
            let id = m.resolve_path(DOC).unwrap();
            assert!(data_of(m, id) == new, "{w}");
        };
        rv_enum(&format!("wall data {nblk}"), &base, 4096, Path::Split, false, &|fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, false).map(unit_as(doc)), &vo, &vn, false);
        rv_enum(&format!("wall fresh {nblk}"), &base, 4096, Path::Auto, false, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(root, DOC, &new_attrs(), &new), &vo, &vnf, false);
    }
}

// ---- R12: the held-block spill boundary (FRESH_HOLD_MAX = 8 MiB) in the split path, every fault
#[test]
fn review_spill_boundary_split() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, ov) = sc.old.clone().unwrap();
    let new = pattern(80, unafs::fs::FRESH_HOLD_MAX * BLK + 3 * BLK + 11);
    let vo = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, id) == ov, "{w}");
    let vn = |m: &mut UnaFS<Dev>, w: &str| assert!(data_of(m, id) == new, "{w}");
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_autocommit(false);
    fs.hold_fresh(true);
    assert!(matches!(fs.replace_data(id, &new, false), Replaced::Staged(())));
    assert!(fs.commit_stats().held_direct > 0, "the op spilled held blocks to the device");
    drop(fs);
    rv_enum("spill data", &sc.base, VOL, Path::Split, true, &|fs: &mut UnaFS<Dev>| fs.replace_data(id, &new, false).map(unit_as(id)), &vo, &vn, false);
}

// ---- R13: both verbs back to back inside one transaction (the split driver's op doing both; a caller's transaction)
#[test]
fn review_back_to_back() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, ov) = sc.old.clone().unwrap();
    let root = sc.root;
    let a = pattern(90, 2 * BLK);
    let b = pattern(91, 3 * BLK);
    let vo = |m: &mut UnaFS<Dev>, w: &str| {
        assert_eq!(m.resolve_path(DOC).unwrap(), id, "{w}");
        assert!(view(m, id) == ov, "{w}");
    };
    let vn = |m: &mut UnaFS<Dev>, w: &str| {
        let n = m.resolve_path(DOC).unwrap();
        assert_ne!(n, id, "{w}");
        assert!(data_of(m, n) == b, "{w}");
        // UNAFSPERMIT (SR10262, R3-C-1): the ring is carried (the replace_data's kept version included) and the replaced
        // contents `a` are the newest version.
        assert_eq!(m.versions(n).unwrap().len(), ov.versions.len() + 2, "{w}");
        assert!(m.read_version(n, 0, 0, a.len() as u64).unwrap() == a, "{w}");
        assert!(matches!(m.read_inode(id), Err(FileSystemError::NotFound)), "{w}");
    };
    let both = |fs: &mut UnaFS<Dev>| match fs.replace_data(id, &a, true) {
        Replaced::Staged(()) => fs.replace_fresh(root, DOC, &new_attrs(), &b),
        other => other.map(unit_as(0)),
    };
    let both_caller = |fs: &mut UnaFS<Dev>| caller_txn(fs, both);
    rv_enum("b2b split", &sc.base, VOL, Path::Split, true, &both, &vo, &vn, false);
    rv_enum("b2b caller-txn", &sc.base, VOL, Path::Auto, true, &both_caller, &vo, &vn, false);
    // fresh, then data on the new id
    let vn2 = |m: &mut UnaFS<Dev>, w: &str| {
        let n = m.resolve_path(DOC).unwrap();
        assert!(data_of(m, n) == a, "{w}");
        // UNAFSPERMIT (SR10262, R3-C-1): the fresh inode carries the old ring and the old contents; the data replace adds b.
        assert_eq!(m.versions(n).unwrap().len(), ov.versions.len() + 2, "{w}");
        assert!(m.read_version(n, 0, 0, b.len() as u64).unwrap() == b, "{w}");
    };
    let op2 = |fs: &mut UnaFS<Dev>| match fs.replace_fresh(root, DOC, &new_attrs(), &b) {
        Replaced::Staged(n) => fs.replace_data(n, &a, true).map(unit_as(n)),
        other => other,
    };
    rv_enum("b2b fresh-then-data split", &sc.base, VOL, Path::Split, true, &op2, &vo, &vn2, false);
}

// ---- R14: the inode last in its inode-map leaf; the new id opens a new leaf
#[test]
fn review_imap_leaf_edge() {
    let per = unafs::fs::IMAP_ENTRIES_PER_LEAF;
    let mut fs = small_vol(8192);
    let root = fs.superblock().root_inode;
    let mut last = 0;
    let mut n = 0;
    while last + 1 < per - 1 {
        let batch: Vec<unafs::fs::BatchFile> = (0..((per - 2 - last).min(200)))
            .map(|i| unafs::fs::BatchFile { name: format!("f{n}-{i}"), attributes: BTreeMap::new(), data: Vec::new() })
            .collect();
        n += 1;
        last = *fs.create_files_batch(root, batch).unwrap().last().unwrap();
    }
    let doc = fs.create_file(root, DOC.into()).unwrap();
    assert_eq!(doc, per - 1, "doc is the last id of leaf 0");
    fs.write_data(doc, 0, &pattern(4, BLK)).unwrap();
    let ov = view(&mut fs, doc);
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(95, 2 * BLK);
    let vo = |m: &mut UnaFS<Dev>, w: &str| assert!(view(m, doc) == ov, "{w}");
    let vn = |m: &mut UnaFS<Dev>, w: &str| {
        let id = m.resolve_path(DOC).unwrap();
        assert_eq!(id, per, "{w}: the new id opens leaf 1");
        assert!(data_of(m, id) == new, "{w}");
        assert!(m.inode_block(doc).is_none(), "{w}");
    };
    for path in [Path::Auto, Path::Split] {
        rv_enum("imap edge fresh", &base, 8192, path, false, &|fs: &mut UnaFS<Dev>| fs.replace_fresh(root, DOC, &new_attrs(), &new), &vo, &vn, false);
    }
}

// ---- R15 (and zz_fp.rs): unlink's I/O sequence is the one measured at d63dae472, before the S2 refactor moved its
// steps 1 and 3 into `unlink_facts` / `release_inode`. Measured there with this same function (a throwaway worktree at
// d63dae472, `scratch/unafscontract/fp/`): writes=24 fnv=fee120ae5470eed3.
mod fingerprint {
    use unafs::inode::AttributeValue;
    use unafs::{BLOCK_SIZE, BlockDevice, MemDevice, UnaFS};

    fn fnv(h: &mut u64, bytes: &[u8]) {
        for b in bytes {
            *h ^= *b as u64;
            *h = h.wrapping_mul(0x100_0000_01b3);
        }
    }

    struct Rec {
        inner: MemDevice,
        log: Vec<(u64, Vec<u8>)>,
    }
    impl BlockDevice for Rec {
        fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), unafs::storage::Error> {
            self.inner.read_block(id, buf)
        }
        fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), unafs::storage::Error> {
            self.log.push((id, buf.to_vec()));
            self.inner.write_block(id, buf)
        }
        fn block_count(&self) -> u64 {
            self.inner.block_count()
        }
        fn flush(&mut self) -> Result<(), unafs::storage::Error> {
            self.inner.flush()
        }
        fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), unafs::storage::Error> {
            self.log.push((id | (1 << 63) | ((sector as u64) << 48), buf.to_vec()));
            self.inner.write_sector_in_block(id, sector, buf)
        }
    }

    pub fn unlink_fingerprint() -> (usize, u64) {
        unafs::clock::set_clock_hook(|| 1_790_000_000);
        let mut d = MemDevice::new();
        d.write_block(2047, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
        let mut fs = UnaFS::format_with_version(Rec { inner: d, log: Vec::new() }, 0, unafs::superblock::VERSION).unwrap();
        fs.set_versioning(true);
        let root = fs.superblock().root_inode;
        let x = fs.create_file(root, "x".into()).unwrap();
        fs.set_attribute(x, "owner".into(), AttributeValue::String("bob".into())).unwrap();
        fs.set_attribute(x, "big".into(), AttributeValue::Blob(vec![1; 2000])).unwrap();
        fs.write_data(x, 0, &vec![7u8; 5 * 4096]).unwrap();
        fs.write_data(x, 0, &vec![9u8; 2 * 4096]).unwrap();
        let y = fs.create_file(root, "y".into()).unwrap();
        fs.write_data(y, 0, b"hello").unwrap();
        let n0 = fs.test_device_mut().log.len();
        fs.unlink(root, "x").unwrap();
        fs.set_autocommit(false);
        fs.unlink(root, "y").unwrap();
        fs.commit().unwrap();
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for (id, bytes) in &fs.test_device_mut().log[n0..] {
            fnv(&mut h, &id.to_le_bytes());
            fnv(&mut h, bytes);
        }
        (fs.test_device_mut().log.len() - n0, h)
    }
}

#[test]
fn review_unlink_fingerprint() {
    let (n, h) = fingerprint::unlink_fingerprint();
    eprintln!("[review] unlink fingerprint writes={n} fnv={h:016x}");
    assert_eq!((n, h), (24, 0xfee1_20ae_5470_eed3), "unlink's I/O sequence differs from the one at d63dae472");
}

// ---- R16: the slot write lands and answers an error, then a read fails (the device stays up): the answer is Unknown,
// never NotLanded; the instance refuses changes; the resolve step answers Landed with the new file on the medium.
#[test]
fn review_generation_not_enough() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, ov) = sc.old.clone().unwrap();
    let new = pattern(42, 2 * BLK);
    let op = |fs: &mut UnaFS<Dev>| fs.replace_data(id, &new, true).map(unit_as(id));
    let mut t = Tally::default();
    for path in [Path::Auto, Path::Split] {
        let clean = rv_run(&sc.base, VOL, path, true, &op, None, None);
        let n = clean.writes;
        let (mut unknown_new, mut runs) = (0, 0);
        for k in 0..n {
            for reads in [1u64, 2, 8] {
                let r = rv_run_with(&sc.base, VOL, path, true, &op, |d| {
                    d.fault = Some((k, Mode::ErrAfter));
                    d.arm_read_fail = reads;
                });
                let mut m = UnaFS::mount(r.medium.clone()).unwrap();
                let landed = data_of(&mut m, id) == new;
                if !landed {
                    assert!(view(&mut m, id).data == ov.data);
                }
                assert!(m.fsck(false).unwrap().is_clean());
                let side = if landed { Side::New } else { Side::Old };
                judge(&r, side, &mut t, &format!("{path:?} k={k} ErrAfter reads={reads}"));
                if landed && r.alive {
                    // The reviewer's case: Err, the generation unmoved, the device up, the NEW file on the medium.
                    assert!(matches!(r.ans, Ans::Unknown(_) | Ans::Landed(_)), "{path:?} k={k} reads={reads}: {:?}", r.ans);
                    if let Ans::Unknown(_) = r.ans {
                        // The device is up: once its reads work, resolve answers Landed (with reads=1 the one failed read
                        // was the unwind's, so resolve on the same device already does; with more the reads still fail).
                        assert_eq!(r.resolve_revived, Some(Landing::Landed), "{path:?} k={k} reads={reads}: resolve");
                        if reads == 1 {
                            assert_eq!(r.resolve_now, Some(Landing::Landed), "{path:?} k={k}: resolve on the device as it is");
                        } else {
                            assert!(matches!(r.resolve_now, Some(Landing::Unknown(_)) | Some(Landing::Landed)), "{path:?} k={k}");
                        }
                        assert_eq!(r.refused, Some(true));
                        unknown_new += 1;
                    }
                }
                runs += 1;
            }
        }
        eprintln!("[review] generation-not-enough {path:?}: {runs} runs, Unknown with the new file on the medium (resolve Landed) = {unknown_new}");
        assert!(unknown_new > 0, "{path:?}: the reviewer's case was reached");
    }
    eprintln!("[review] generation-not-enough total {}", t.line());
}

// ---- R17: a split replace on a full versioned volume answers RunAgain (never an Ok that replaced nothing, never id 0)
#[test]
fn review_split_drop_returns_ok_without_replacing() {
    let new = pattern(7, 20 * BLK);
    for verb in [Verb::Data { keep: false }, Verb::Fresh] {
        let (mut fs, doc) = full(30, 12, true);
        let old = data_of(&mut fs, doc);
        fs.set_versioning(true);
        fs.set_autocommit(false);
        fs.hold_fresh(true);
        let root = fs.superblock().root_inode;
        // UNAFSPERMIT (SR10262): the drop needs a permit naming the version.
        let all: Vec<(u64, u64)> = fs.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect();
        let a = fs
            .with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| match verb {
                Verb::Data { keep } => ans(fs.replace_data(doc, &new, keep).map(unit_as(doc))),
                Verb::Fresh => ans(fs.replace_fresh(root, DOC, &new_attrs(), &new)),
            })
            .unwrap();
        let again = fs.take_again();
        assert_eq!(a, Ans::RunAgain, "{verb:?}");
        assert!(again.is_some_and(|x| x.drop), "{verb:?}: the drop is what is staged");
        assert!(fs.resolve_path(DOC).ok().map(|d| data_of(&mut fs, d)) == Some(old.clone()), "{verb:?}: nothing replaced");
        // The driver lands the drop and runs again: the replace lands.
        fs.hold_fresh(false);
        fs.set_autocommit(true);
        let mut fs2 = full(30, 12, true).0;
        fs2.set_versioning(true);
        let got = fs2
            .with_room_permit(unafs::RoomPermit::versions(all), |fs2| match verb {
                Verb::Data { keep } => ans(split_drive(fs2, |fs| fs.replace_data(doc, &new, keep).map(unit_as(doc)))),
                Verb::Fresh => ans(split_drive(fs2, |fs| fs.replace_fresh(root, DOC, &new_attrs(), &new))),
            })
            .unwrap();
        assert!(matches!(got, Ans::Landed(_)), "{verb:?}: {got:?}");
        let mut m = UnaFS::mount(fs2.test_device_mut().medium()).unwrap();
        let d = m.resolve_path(DOC).unwrap();
        assert!(data_of(&mut m, d) == new);
    }
}

// ---- R18: the rocompat leak through write_data (the same cause, D4)
#[test]
fn review_rocompat_leak_write_data_baseline() {
    let mut fs = small_vol(4096);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 3 * BLK)).unwrap();
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let (mut leaks, mut tried) = (0, 0);
    for k in 0..30 {
        for mode in [Mode::ErrBefore, Mode::ErrAfter] {
            let mut dev = Dev::over(base.clone(), 4096);
            dev.fault = Some((k, mode));
            let mut fs = UnaFS::mount(dev).unwrap();
            fs.set_versioning(true);
            let g0 = fs.root_generation();
            let r = fs.write_data(doc, 0, &pattern(2, 2 * BLK));
            if r.is_err() && fs.root_generation() == g0 && fs.standing() == Standing::Settled {
                tried += 1;
                fs.set_versioning(false);
                fs.create_file(root, "after.txt".into()).unwrap();
                let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
                if m.rocompat() != 0 && m.version_census().unwrap().versions == 0 {
                    leaks += 1;
                }
            }
        }
    }
    eprintln!("[review] write_data rocompat leaks: {leaks} of {tried} failed writes");
    assert!(tried > 0);
    assert_eq!(leaks, 0);
}
