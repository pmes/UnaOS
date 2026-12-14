// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERUSAGE (SR1357) on a UnaFS volume built in the test: the parts sum to the volume (T1); every "frees X" IS the
//! change in free blocks when the test really removes that item through the unafs lib's own API on a clone (T2);
//! the full-save answer's default is the set the lib itself drops (T3); a volume with a snapshot gets only the
//! figures it can prove (S1). Nothing outside a volume this file built is ever touched.

mod common;
use common::*;

use usage_core::candidates::{CandidateKind, Returns, candidates, plan};
use usage_core::fullsave::full_save;
use usage_core::model::{NodeKind, Who};

fn node<'a>(u: &'a usage_core::Usage, p: &str) -> &'a usage_core::Node {
    &u.nodes[u.find(p).unwrap_or_else(|| panic!("no node {p}"))]
}

#[test]
fn parts_sum_to_the_volume() {
    let mut fs = volume();
    let u = usage_of(&mut fs);
    let p = u.parts.expect("whole-volume parts");
    assert!(p.exact, "{p:?}");
    assert!(!p.at_reserve);
    assert_eq!(p.sum(), p.block_count, "{p:?}");
    assert_eq!(p.block_count, 2048);
    assert_eq!(p.free, fs.free_blocks());
    assert_eq!(p.reserve, fs.reserve_blocks());
    assert!(p.meta_min > 0 && p.overhead >= p.meta_min, "{p:?}");
    // Kept versions: notes.txt 1 + 1, draft.odt 2 (the blocks only they hold).
    assert_eq!(p.versions, 4);
    // The root holds files + kept versions + the Trash.
    assert_eq!(u.nodes[u.root].blocks, p.files + p.versions + p.trash);
    // Every folder: its own record plus its children.
    for n in &u.nodes {
        if n.kind == NodeKind::Dir {
            let kids: u64 = n.children.iter().map(|&c| u.nodes[c].blocks).sum();
            assert_eq!(n.blocks, n.own + kids, "{}", n.path);
        }
    }
    // Files: contents + one inode block; versions beside them.
    for (path, own, vers) in [
        ("/home/una/Media/holiday-2019.mp4", 61, 0),
        ("/home/una/Media/song.mp3", 11, 0),
        ("/home/una/Media/photo.jpg", 7, 0),
        ("/home/una/Documents/report.pdf", 4, 0),
        ("/home/una/Documents/notes.txt", 5, 2),
        ("/home/una/Documents/draft.odt", 3, 2),
        ("/apps/TOOL.ELF", 3, 0),
    ] {
        let n = node(&u, path);
        assert_eq!((n.own, n.vers, n.blocks), (own, vers, own + vers), "{path}");
    }
    // The Trash: its own cell of the volume's total, the two items inside it.
    assert_eq!(u.trash_dirs.len(), 1);
    assert_eq!(u.trash_items.len(), 2);
    assert_eq!(p.trash, u.trash_dirs[0].blocks);
    assert_eq!(node(&u, "/home/una/.Trash/old-scan.png").blocks, 6);
    assert_eq!(node(&u, "/home/una").trash_b, p.trash);
}

#[test]
fn the_walk_changes_nothing() {
    let mut fs = volume();
    let before = fs.device.as_bytes().to_vec();
    let _ = usage_of(&mut fs);
    assert!(fs.device.as_bytes() == &before[..], "the usage walk wrote to the volume");
}

#[test]
fn returns_are_the_free_block_change() {
    let mut fs = volume();
    let u = usage_of(&mut fs);
    let cands = candidates(&u);
    let mut checked = 0;
    for c in &cands {
        let want = match c.returns {
            Returns::Exact(n) => n,
            other => panic!("no snapshot here, yet {other:?}"),
        };
        let mut f = clone_of(&fs);
        let f0 = f.free_blocks();
        match &c.kind {
            CandidateKind::EmptyTrash(_) => {
                trash_core::empty(&mut TestVault(&mut f), "/home/una").unwrap();
            }
            CandidateKind::TrashItem(_) => {
                // One item removed for good: its contents, then the folder.
                let mut v = TestVault(&mut f);
                remove_tree(&mut v, &c.path);
            }
            CandidateKind::OldFile(_) => {
                unlink(&mut f, &c.path).unwrap();
            }
            CandidateKind::Version { .. } | CandidateKind::Snapshot(_) => continue,
        }
        assert!(f.free_blocks() > 0);
        assert_eq!(f.free_blocks() - f0, want, "{c:?}");
        checked += 1;
    }
    assert_eq!(checked, 4, "empty Trash, two Trash items, the old video");
    // A file with kept versions returns its live blocks, its versions' and its inode block (not its size alone).
    let n = node(&u, "/home/una/Documents/notes.txt").clone();
    let mut f = clone_of(&fs);
    let f0 = f.free_blocks();
    unlink(&mut f, "/home/una/Documents/notes.txt").unwrap();
    assert_eq!(f.free_blocks() - f0, n.blocks);
    assert_eq!(n.blocks, 7);
    assert_ne!(n.blocks, n.size.div_ceil(4096));
}

fn remove_tree(v: &mut TestVault<'_>, path: &str) {
    use trash_core::TrashFs;
    if v.stat(path).is_some_and(|n| n.dir) {
        for name in v.list(path).unwrap() {
            remove_tree(v, &format!("{path}/{name}"));
        }
        v.rmdir(path).unwrap();
    } else {
        v.unlink(path).unwrap();
    }
}

/// Drive one person's save of `blocks` new blocks on a full volume through the lib's own split path (hold_fresh,
/// autocommit off): every round the lib stages ONLY the drop of the oldest version, the test lands it and records
/// the free-block change, until the write itself lands. Returns the per-drop changes.
fn lib_drops(fs: &mut unafs::UnaFS<unafs::MemDevice>, id: u64, blocks: usize) -> Vec<u64> {
    let mut drops = Vec::new();
    fs.set_autocommit(false);
    fs.hold_fresh(true);
    for _ in 0..12 {
        let f0 = fs.free_blocks();
        fs.write_data(id, 0, &vec![0xAB; blocks * BS]).unwrap();
        let again = fs.take_again();
        if let Some(st) = fs.stage().unwrap() {
            st.write_staged(&mut fs.device).unwrap();
            fs.flip(&st).unwrap();
        }
        match again {
            Some(a) if a.drop => drops.push(fs.free_blocks() - f0),
            _ => break,
        }
    }
    fs.hold_fresh(false);
    fs.set_autocommit(true);
    drops
}

#[test]
fn the_full_save_default_is_what_the_lib_drops() {
    let mut fs = volume();
    fill_to(&mut fs, 8);
    let pid = fs.resolve_path("/home/una/Documents").unwrap();
    let id = fs.create_file(pid, "letter.txt".into()).unwrap();
    let free = fs.free_blocks();
    assert!(free > 0, "the test must stay out of the reserve (free_blocks saturates there)");
    let k = (free + 3) as usize; // three blocks short of the data alone
    let u = usage_of(&mut fs);
    let cands = candidates(&u);
    // The person's question.
    let a = full_save(&u, (k * BS) as u64, 0, Who::Person);
    assert_eq!(a.free, free);
    assert_eq!(a.need, k as u64 + 1, "contents + the lib's own write margin (Costs)");
    assert_eq!(a.short_by, 4);
    assert!(a.enough);
    let seqs: Vec<u64> = a.removes.iter().map(|r| r.1).collect();
    assert_eq!(seqs, vec![1, 2, 3], "oldest first, the fewest that free 4");
    assert_eq!(a.frees, 4);
    let p = plan(&u, &cands, &a.default);
    let cum: Vec<u64> = p.steps.iter().map(|s| s.1).collect();
    assert_eq!(cum, vec![1, 2, 4]);
    assert_eq!(p.irreversible.len(), 3);
    // Dropping the last of the default no longer suffices.
    assert!(cum[cum.len() - 2] < a.short_by);
    // The lib, asked to make the same room, drops the same versions one by one: the same free-block changes.
    let drops = lib_drops(&mut fs, id, k);
    assert_eq!(drops, vec![1, 1, 2], "each round frees what the plan's step adds");
    let notes = fs.resolve_path("/home/una/Documents/notes.txt").unwrap();
    assert!(fs.versions(notes).unwrap().is_empty());
    assert_eq!(fs.read_inode(id).unwrap().size, (k * BS) as u64, "the save landed");
    // Anyone but a person is offered no version (R141): it is told what they hold.
    let b = full_save(&u, (k * BS) as u64, 0, Who::Unattended);
    assert!(b.default.is_empty() && b.removes.is_empty() && !b.enough);
    assert_eq!(b.versions_held, 4);
    let s = full_save(&u, (k * BS) as u64, 0, Who::System);
    assert!(s.default.is_empty());
}

#[test]
fn a_snapshot_volume_gets_only_what_can_be_proven() {
    let mut fs = volume();
    let gen_ = fs.snapshot_create("before".into(), "una".into(), NOW).unwrap();
    unlink(&mut fs, "/home/una/Media/holiday-2019.mp4").unwrap();
    let u = usage_of(&mut fs);
    let p = u.parts.unwrap();
    assert!(p.exact, "{p:?}");
    assert_eq!(p.sum(), p.block_count);
    // The video's 60 blocks, plus the Media folder's old listing (the unlink rewrote it; only the snapshot still
    // reaches the old copy).
    assert_eq!(p.snapshots, 61, "what only the snapshot still reaches");
    let cands = candidates(&u);
    for c in &cands {
        let mut f = clone_of(&fs);
        let f0 = f.free_blocks() as i64;
        match (&c.kind, c.returns) {
            (CandidateKind::Snapshot(_), Returns::AtLeast(n)) => {
                assert_eq!(n, 61);
                f.snapshot_drop(gen_).unwrap();
                assert!(f.free_blocks() as i64 - f0 >= n as i64);
            }
            (CandidateKind::TrashItem(_), Returns::AtMost(n)) | (CandidateKind::EmptyTrash(_), Returns::AtMost(n)) => {
                if matches!(c.kind, CandidateKind::EmptyTrash(_)) {
                    trash_core::empty(&mut TestVault(&mut f), "/home/una").unwrap();
                } else {
                    remove_tree(&mut TestVault(&mut f), &c.path);
                }
                assert!(f.free_blocks() as i64 - f0 <= n as i64, "{c:?}");
            }
            (CandidateKind::Version { .. }, Returns::Pinned { generation }) => assert_eq!(generation, gen_),
            (_, r) => assert!(!matches!(r, Returns::Exact(_)), "an exact figure on a snapshot volume: {c:?}"),
        }
    }
    // A file the snapshot reaches frees nothing: unlinking it COSTS room (its folder's record is kept twice).
    let mut f = clone_of(&fs);
    let f0 = f.free_blocks() as i64;
    unlink(&mut f, "/home/una/Media/photo.jpg").unwrap();
    assert!(f.free_blocks() as i64 - f0 <= 0);
}
