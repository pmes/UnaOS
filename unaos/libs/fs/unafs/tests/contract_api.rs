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

//! UNAFSCONTRACT2 (LEDGER SR10246): the WHOLE public API of `UnaFS` on an instance that is not Settled.
//!
//! The list of entry points is derived from the source: every `pub fn` inside an `impl<D: BlockDevice> UnaFS<D>` block
//! of `src/fs.rs`, `src/versions.rs`, `src/nameindex.rs` and `src/fsck.rs`. Each name must be classified in [`CLASSES`];
//! a name in the source and not here, or here and not in the source, fails [`every_public_fn_is_classified`], and the
//! count of each class is pinned, so a new public function cannot arrive unclassified or slip into an exempt class
//! unnoticed. Every Mutate entry is then called on a Poisoned and on an Unknown instance, autocommit on and off: it must
//! answer `MustRemount` (the verbs `NotLanded { MustRemount, unwound: false }`, the `*_answer` twins `Refused`) with zero
//! device reads and zero writes. Every Read entry must answer exactly what the same read answers on a new mount of the
//! medium (the read view), with zero writes, and `MustRemount` when the device cannot be read.

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// Changes the volume (or would): refused with `MustRemount` before any I/O on a non-Settled instance.
    Mutate,
    /// Reads the tree: the read view (the committed tree), never RAM of a transaction that did not land.
    Read,
    /// Infallible, describes this instance (rustdoc says what on a non-Settled one).
    Accessor,
    /// Instance configuration, no I/O.
    Config,
    /// Makes an instance.
    Lifecycle,
    /// Settles a doubt.
    Resolve,
}
use Class::*;

const CLASSES: &[(&str, Class)] = &[
    ("format", Lifecycle),
    ("format_with_version", Lifecycle),
    ("mount", Lifecycle),
    ("mount_with_key", Lifecycle),
    ("mount_with", Lifecycle),
    ("set_autocommit", Config),
    ("set_map_cache_budget", Config),
    ("hold_fresh", Config),
    ("take_again", Config),
    ("resume_again", Config),
    ("set_versioning", Config),
    ("root_generation", Accessor),
    ("rocompat", Accessor),
    ("read_only", Accessor),
    ("standing", Accessor),
    ("doubt", Accessor),
    ("free_blocks", Accessor),
    ("reserve_blocks", Accessor),
    ("no_space_kind", Accessor),
    ("commit_stats", Accessor),
    ("map_stats", Accessor),
    ("map_shape", Accessor),
    ("map_block_total", Accessor),
    ("key_slot", Accessor),
    ("has_staged", Accessor),
    ("holds_staged", Accessor),
    ("fresh_held", Accessor),
    ("inode_block", Accessor),
    ("versioning", Accessor),
    ("version_bound_blocks", Accessor),
    ("resolve", Resolve),
    ("set_key_slot", Mutate),
    ("replace_key_slot", Mutate),
    ("commit", Mutate),
    ("commit_answer", Mutate),
    ("stage", Mutate),
    ("stage_answer", Mutate),
    ("flip", Mutate),
    ("flip_answer", Mutate),
    ("sync_metadata", Mutate),
    ("create_inode", Mutate),
    ("write_data", Mutate),
    ("truncate_data", Mutate),
    ("replace_data", Mutate),
    ("replace_fresh", Mutate),
    ("mkdir", Mutate),
    ("create_file", Mutate),
    ("create_files_batch", Mutate),
    ("set_attribute", Mutate),
    ("unlink", Mutate),
    ("rmdir", Mutate),
    ("rename", Mutate),
    ("remove_attribute", Mutate),
    ("snapshot_create", Mutate),
    ("snapshot_drop", Mutate),
    ("snapshot_drop_enqueue", Mutate),
    ("reclaim_enqueue", Mutate),
    ("reclaim_drain", Mutate),
    ("set_times", Mutate),
    ("grow", Mutate),
    ("grow_interrupted_before_superblock", Mutate),
    ("migrate_interrupted_before_superblock", Mutate),
    ("restore_version", Mutate),
    ("name_index_build_step", Mutate),
    ("name_index_mark", Mutate),
    ("reindex_names", Mutate),
    ("name_index_drop", Mutate),
    ("fsck", Mutate), // fsck(true); fsck(false) is checked with the reads
    ("recover", Mutate),
    ("read_inode", Read),
    ("read_data", Read),
    ("ls", Read),
    ("resolve_path", Read),
    ("get_attribute", Read),
    ("snapshot_index", Read),
    ("open_snapshot", Read),
    ("reclaim_queue", Read),
    ("query", Read),
    ("query_inodes", Read),
    ("catalog_record", Read),
    ("path_of", Read),
    ("stat", Read),
    ("version_ledger", Read),
    ("versions", Read),
    ("read_version", Read),
    ("version_census", Read),
    ("name_index_ready", Read),
    ("name_index_count", Read),
    ("name_index_check", Read),
    ("find_names", Read),
    ("is_dirty", Read),
];

/// Pinned counts per class: a change here is a deliberate classification, never an accident.
const PINNED: &[(Class, usize)] = &[(Mutate, 38), (Read, 22), (Accessor, 19), (Config, 6), (Lifecycle, 5), (Resolve, 1)];

/// Every `pub fn` inside an `impl<D: BlockDevice> UnaFS<D>` block of the four source files.
fn public_fns() -> BTreeSet<String> {
    let sources = [
        include_str!("../src/fs.rs"),
        include_str!("../src/versions.rs"),
        include_str!("../src/nameindex.rs"),
        include_str!("../src/fsck.rs"),
    ];
    let mut out = BTreeSet::new();
    let mut blocks = 0;
    for src in sources {
        let mut inside = false;
        for line in src.lines() {
            if line.starts_with("impl<D: BlockDevice> UnaFS<D> {") {
                inside = true;
                blocks += 1;
                continue;
            }
            if inside && line.starts_with('}') {
                inside = false;
                continue;
            }
            if let Some(rest) = line.strip_prefix("    pub fn ").filter(|_| inside) {
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                assert!(out.insert(name.clone()), "{name} twice");
            }
        }
    }
    assert!(blocks >= 6, "the parser found {blocks} impl blocks (control: there are six)");
    out
}

#[test]
fn every_public_fn_is_classified() {
    let src = public_fns();
    let table: BTreeSet<String> = CLASSES.iter().map(|(n, _)| n.to_string()).collect();
    assert_eq!(table.len(), CLASSES.len(), "a name is classified twice");
    let missing: Vec<_> = src.difference(&table).collect();
    let stale: Vec<_> = table.difference(&src).collect();
    assert!(missing.is_empty(), "public UnaFS fns with no class (gate them and classify them): {missing:?}");
    assert!(stale.is_empty(), "classified fns that are not in the source: {stale:?}");
    let mut counts = BTreeMap::new();
    for (_, c) in CLASSES {
        *counts.entry(*c).or_insert(0usize) += 1;
    }
    for (c, n) in PINNED {
        assert_eq!(counts.get(c).copied().unwrap_or(0), *n, "{c:?}: the pinned count moved");
    }
    eprintln!("[api] {} public fns: {counts:?}", src.len());
}

// ---------------------------------------------------------------- the instances

/// The scene volume and its doc.txt id.
fn scene_doc() -> (Scene, u64) {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let id = sc.old.as_ref().unwrap().0;
    (sc, id)
}

/// A Poisoned instance (a failed replace whose unwind could not reload), the device then healthy.
fn poisoned(sc: &Scene, id: u64) -> UnaFS<Dev> {
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    let w0 = fs.device.writes;
    fs.device.fault = Some((w0, Mode::ErrBefore));
    fs.device.arm_read_fail = 1_000;
    assert!(matches!(fs.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::NotLanded { .. }));
    assert_eq!(fs.standing(), Standing::Poisoned);
    fs.device.revive();
    fs
}

/// An Unknown instance (the replace's slot write refused, the read-back failed), the device then healthy.
fn unknown(sc: &Scene, id: u64) -> UnaFS<Dev> {
    let mut probe = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    probe.set_versioning(true);
    probe.device.writes = 0;
    assert!(matches!(probe.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::Landed(())));
    let k = probe.device.slot_writes[0];
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    fs.device.writes = 0;
    fs.device.fault = Some((k, Mode::ErrBefore));
    fs.device.arm_read_fail = 1;
    assert!(matches!(fs.replace_data(id, &pattern(5, 2 * BLK), true), Replaced::Unknown { .. }));
    assert_eq!(fs.standing(), Standing::Unknown);
    fs.device.revive();
    fs
}

type MutOp = Box<dyn Fn(&mut UnaFS<Dev>) -> Result<(), String>>;

fn mr<T: std::fmt::Debug>(r: Result<T, FileSystemError>) -> Result<(), String> {
    match r {
        Err(FileSystemError::MustRemount) => Ok(()),
        o => Err(format!("{o:?}")),
    }
}

fn refused<T: std::fmt::Debug>(r: Result<T, CommitError>) -> Result<(), String> {
    match r {
        Err(CommitError { cause: FileSystemError::MustRemount, fate: CommitFate::Refused }) => Ok(()),
        o => Err(format!("{o:?}")),
    }
}

fn mutations(sc: &Scene, id: u64, ver: u64) -> Vec<(&'static str, MutOp)> {
    let root = sc.root;
    // A StagedCommit from a Settled instance (flip must refuse before it looks at it).
    let staged = {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.set_autocommit(false);
        fs.create_file(root, "staged.txt".into()).unwrap();
        std::rc::Rc::new(fs.stage().unwrap().unwrap())
    };
    let (s1, s2) = (staged.clone(), staged.clone());
    vec![
        ("set_key_slot", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.set_key_slot(test_slot())))),
        ("replace_key_slot", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.replace_key_slot(test_slot())))),
        ("commit", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.commit()))),
        ("commit_answer", Box::new(|fs: &mut UnaFS<Dev>| refused(fs.commit_answer()))),
        ("stage", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.stage().map(|s| s.is_some())))),
        ("stage_answer", Box::new(|fs: &mut UnaFS<Dev>| refused(fs.stage_answer().map(|s| s.is_some())))),
        ("flip", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.flip(&s1)))),
        ("flip_answer", Box::new(move |fs: &mut UnaFS<Dev>| refused(fs.flip_answer(&s2)))),
        ("sync_metadata", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.sync_metadata()))),
        ("create_inode", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.create_inode(BTreeMap::new())))),
        ("write_data", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.write_data(id, 0, b"x")))),
        ("truncate_data", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.truncate_data(id, 1)))),
        ("replace_data", Box::new(move |fs: &mut UnaFS<Dev>| match fs.replace_data(id, b"x", true) {
            Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false } => Ok(()),
            o => Err(format!("{o:?}")),
        })),
        ("replace_fresh", Box::new(move |fs: &mut UnaFS<Dev>| match fs.replace_fresh(root, DOC, &new_attrs(), b"x") {
            Replaced::NotLanded { cause: FileSystemError::MustRemount, unwound: false } => Ok(()),
            o => Err(format!("{o:?}")),
        })),
        ("mkdir", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.mkdir(root, "nd".into())))),
        ("create_file", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.create_file(root, "n".into())))),
        ("create_files_batch", Box::new(move |fs: &mut UnaFS<Dev>| {
            mr(fs.create_files_batch(root, vec![unafs::BatchFile { name: "bf".into(), data: vec![1], attributes: BTreeMap::new() }]))
        })),
        ("set_attribute", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.set_attribute(id, "k".into(), s("v"))))),
        ("unlink", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.unlink(root, DOC)))),
        ("rmdir", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.rmdir(root, "dir")))),
        ("rename", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.rename(root, DOC, root, "z.txt")))),
        ("remove_attribute", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.remove_attribute(id, "note")))),
        ("snapshot_create", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_create("s".into(), "c".into(), 1)))),
        ("snapshot_drop", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_drop(999)))),
        ("snapshot_drop_enqueue", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.snapshot_drop_enqueue(999)))),
        ("reclaim_enqueue", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reclaim_enqueue(unafs::ReclaimEntry { generation: 1, blocks: vec![] })))),
        ("reclaim_drain", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reclaim_drain()))),
        ("set_times", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.set_times(id, 1, 2, 3)))),
        ("grow", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.grow(VOL + 64)))),
        ("grow_interrupted_before_superblock", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.grow_interrupted_before_superblock(VOL + 64)))),
        ("migrate_interrupted_before_superblock", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.migrate_interrupted_before_superblock()))),
        ("restore_version", Box::new(move |fs: &mut UnaFS<Dev>| mr(fs.restore_version(ver, 0)))),
        ("name_index_build_step", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_build_step(0, 8)))),
        ("name_index_mark", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_mark()))),
        ("reindex_names", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.reindex_names()))),
        ("name_index_drop", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.name_index_drop()))),
        ("fsck", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.fsck(true)))),
        ("recover", Box::new(|fs: &mut UnaFS<Dev>| mr(fs.recover()))),
    ]
}

/// A plaintext key slot (`cipher = 0`), made once (Argon2id is slow) and cloned.
fn test_slot() -> unafs::KeySlot {
    use std::sync::OnceLock;
    static SLOT: OnceLock<unafs::KeySlot> = OnceLock::new();
    SLOT.get_or_init(|| {
        let mut n = 0u8;
        let mut rng = |b: &mut [u8]| {
            for x in b {
                n = n.wrapping_add(1);
                *x = n;
            }
        };
        unafs::KeySlot::seal(b"pw", unafs::KdfParams::FLOOR, &mut rng).expect("slot").0
    })
    .clone()
}

type ReadOp = Box<dyn Fn(&mut UnaFS<Dev>) -> String>;

fn reads(sc: &Scene, id: u64, ver: u64) -> Vec<(&'static str, ReadOp)> {
    let root = sc.root;
    vec![
        ("read_inode", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_inode(id)))),
        ("read_data", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_data(id, 0, 1 << 20)))),
        ("ls", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.ls(root)))),
        ("resolve_path", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.resolve_path("/doc.txt")))),
        ("get_attribute", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.get_attribute(id, "owner")))),
        ("snapshot_index", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.snapshot_index()))),
        ("open_snapshot", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.open_snapshot(1).map(|v| v.generation())))),
        ("reclaim_queue", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.reclaim_queue()))),
        ("query", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query("owner == \"alice\"")))),
        ("query_inodes", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.query_inodes("owner == \"alice\"")))),
        ("catalog_record", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.catalog_record()))),
        ("path_of", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.path_of(id)))),
        ("stat", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.stat(id)))),
        ("version_ledger", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.version_ledger().map(|l| l.kept())))),
        ("versions", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.versions(ver)))),
        ("read_version", Box::new(move |fs: &mut UnaFS<Dev>| format!("{:?}", fs.read_version(ver, 0, 0, 1 << 20)))),
        ("version_census", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.version_census()))),
        ("name_index_ready", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_ready()))),
        ("name_index_count", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_count()))),
        ("name_index_check", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.name_index_check()))),
        ("find_names", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.find_names("doc", 8)))),
        ("is_dirty", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.is_dirty()))),
        ("fsck(false)", Box::new(|fs: &mut UnaFS<Dev>| format!("{:?}", fs.fsck(false)))),
    ]
}

#[test]
fn every_mutating_entry_point_refuses_on_a_non_settled_instance_before_any_io() {
    let (sc, id) = scene_doc();
    let ver = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap().resolve_path("/ver.txt").unwrap();
    let ops = mutations(&sc, id, ver);
    let mutate: BTreeSet<&str> = CLASSES.iter().filter(|(_, c)| *c == Mutate).map(|(n, _)| *n).collect();
    let tested: BTreeSet<&str> = ops.iter().map(|(n, _)| *n).collect();
    assert_eq!(mutate, tested, "every Mutate entry point has its call here");
    let mut bad = Vec::new();
    let mut runs = 0;
    for kind in ["Poisoned", "Unknown"] {
        for autocommit in [true, false] {
            for (name, op) in &ops {
                let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
                fs.set_autocommit(autocommit);
                let (w0, r0) = (fs.device.writes, fs.device.reads);
                let r = op(&mut fs);
                let (w, rd) = (fs.device.writes - w0, fs.device.reads - r0);
                runs += 1;
                if r.is_err() || w != 0 || rd != 0 {
                    bad.push(format!("{kind} autocommit={autocommit} {name}: {r:?} writes={w} reads={rd}"));
                }
                assert_ne!(fs.standing(), Standing::Settled, "{name} cleared the standing");
            }
        }
    }
    eprintln!("[api] mutate: {runs} calls, {} wrong", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn every_read_on_a_non_settled_instance_answers_the_committed_tree() {
    let (sc, id) = scene_doc();
    let ver = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap().resolve_path("/ver.txt").unwrap();
    let ops = reads(&sc, id, ver);
    let read: BTreeSet<&str> = CLASSES.iter().filter(|(_, c)| *c == Read).map(|(n, _)| *n).collect();
    let tested: BTreeSet<&str> = ops.iter().map(|(n, _)| *n).filter(|n| *n != "fsck(false)").collect();
    assert_eq!(read, tested, "every Read entry point has its call here");
    let mut bad = Vec::new();
    let mut runs = 0;
    for kind in ["Poisoned", "Unknown"] {
        for (name, op) in &ops {
            let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
            let w0 = fs.device.writes;
            let here = op(&mut fs);
            let mut m = UnaFS::mount(fs.device.medium()).unwrap();
            let there = op(&mut m);
            runs += 1;
            if here != there || fs.device.writes != w0 {
                bad.push(format!("{kind} {name}: instance {here} / new mount {there} / writes {}", fs.device.writes - w0));
            }
            // A device that cannot be read: MustRemount, never RAM bytes.
            let mut fs = if kind == "Poisoned" { poisoned(&sc, id) } else { unknown(&sc, id) };
            fs.device.dead = true;
            let stopped = op(&mut fs);
            if !stopped.contains("MustRemount") {
                bad.push(format!("{kind} {name} on a stopped device: {stopped}"));
            }
        }
    }
    eprintln!("[api] read: {runs} calls (and as many on a stopped device), {} wrong", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}
