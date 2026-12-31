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

//! UNAFSPERMIT (SR10262; rulings R138, R141): removing a kept version to make room needs a person's yes, carried
//! into the crate as a `RoomPermit`. An unattended writer (no permit) never removes a version: out of room it stops
//! with `NoSpace`. Design: docs/dev/evidence/wave36-local/unafspermit/DESIGN.md.

#[path = "common/replace_harness.rs"]
#[allow(dead_code)]
mod harness;
use harness::*;

use std::collections::BTreeMap;
use unafs::fs::FileSystemError;
use unafs::inode::AttributeValue;
use unafs::{BLOCK_SIZE, MemDevice, Replaced, RoomPermit, UnaFS};

fn vol(blocks: u64) -> UnaFS<MemDevice> {
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(blocks), 0, unafs::superblock::VERSION).expect("format");
    fs.set_versioning(true);
    fs
}

fn content(tag: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| tag.wrapping_mul(31).wrapping_add(i as u8)).collect()
}

/// Append one block at a time to `fill` (versioning off, so the filler keeps nothing) until at most `left` usable
/// blocks are free.
fn fill_to<D: unafs::BlockDevice>(fs: &mut UnaFS<D>, left: u64) {
    let v = fs.versioning();
    fs.set_versioning(false);
    let root = fs.superblock().root_inode;
    let fill = match fs.resolve_path("/fill.bin") {
        Ok(id) => id,
        Err(_) => fs.create_file(root, "fill.bin".into()).unwrap(),
    };
    let mut at = fs.read_inode(fill).unwrap().size;
    while fs.free_blocks() > left {
        fs.write_data(fill, at, &content(9, BLK)).unwrap();
        at += BLOCK_SIZE;
    }
    fs.set_versioning(v);
}

/// Every kept version of the listed files, as (inode, seq) pairs, oldest first.
fn kept<D: unafs::BlockDevice>(fs: &mut UnaFS<D>, ids: &[u64]) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    for &id in ids {
        if let Ok(v) = fs.versions(id) {
            out.extend(v.iter().map(|i| (id, i.seq)));
        }
    }
    out.sort_by_key(|&(id, seq)| (seq, id));
    out
}

/// The cloud's probe1: an appending fill with no permit removed another file's kept version. RED before the permit.
#[test]
fn permit_unattended_fill_keeps_another_files_version() {
    let mut fs = vol(2048); // 8 MiB
    let root = fs.superblock().root_inode;
    let c = fs.create_file(root, "c".into()).unwrap();
    fs.write_data(c, 0, &content(1, 4 * BLK)).unwrap();
    fs.write_data(c, 0, &content(2, 2 * BLK)).unwrap(); // one version, kept 2
    let before = fs.versions(c).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].kept_blocks, 2);
    let dropped0 = fs.commit_stats().versions_dropped;
    let fill = fs.create_file(root, "fill".into()).unwrap();
    let mut at = 0u64;
    let last = loop {
        match fs.write_data(fill, at, &content(9, BLK)) {
            Ok(()) => at += BLOCK_SIZE,
            Err(e) => break e,
        }
        assert!(at < 4096 * BLOCK_SIZE, "the fill never stopped");
    };
    assert!(matches!(last, FileSystemError::NoSpace), "the fill stops with NoSpace: {last:?}");
    assert_eq!(fs.versions(c).unwrap(), before, "c keeps its version: the fill had no permit");
    assert_eq!(fs.commit_stats().versions_dropped, dropped0, "nothing removed");
}

/// R2-5: the 10 % bound is a reported figure; an unattended overwrite past it removes nothing.
#[test]
fn unattended_overwrite_past_the_bound_keeps_another_files_version() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    fs.write_data(a, 0, &content(1, 10 * BLK)).unwrap();
    fs.write_data(a, 0, &content(2, 10 * BLK)).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    fs.write_data(b, 0, &content(3, 50 * BLK)).unwrap();
    let st0 = fs.commit_stats();
    fs.write_data(b, 0, &content(4, 50 * BLK)).unwrap();
    assert_eq!(fs.versions(a).unwrap().len(), 1, "a keeps its version");
    assert_eq!(fs.versions(b).unwrap().len(), 1);
    let kept_blocks = fs.version_census().unwrap().kept;
    assert!(kept_blocks > fs.version_bound_blocks(), "past the bound: {kept_blocks} vs {}", fs.version_bound_blocks());
    let st1 = fs.commit_stats();
    assert_eq!(st1.versions_dropped, st0.versions_dropped);
    assert_eq!(st1.versions_permitted, st0.versions_permitted);
}

/// R2-1 step 3: listed versions that free less than the op needs remove nothing.
#[test]
fn short_permit_removes_nothing() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, "doc".into()).unwrap();
    fs.write_data(doc, 0, &content(1, 4 * BLK)).unwrap();
    fs.write_data(doc, 0, &content(2, 4 * BLK)).unwrap();
    fill_to(&mut fs, 2);
    let listed = kept(&mut fs, &[doc]);
    let big = fs.create_file(root, "big".into()).unwrap();
    let st0 = fs.commit_stats();
    let r = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.write_data(big, 0, &content(5, 20 * BLK))).unwrap();
    assert!(matches!(r, Err(FileSystemError::NoSpace)), "{r:?}");
    let st1 = fs.commit_stats();
    assert_eq!(kept(&mut fs, &[doc]), listed, "every listed version still kept");
    assert_eq!(st1.versions_permitted, st0.versions_permitted);
    assert_eq!(st1.slot_writes_issued, st0.slot_writes_issued, "no drop commit issued");
}

/// More than eight listed versions across files: ONE drop commit removes the needed oldest prefix, then the op lands.
#[test]
fn permit_longer_than_eight() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let mut ids = Vec::new();
    for i in 0..10u8 {
        let id = fs.create_file(root, format!("f{i}")).unwrap();
        fs.write_data(id, 0, &content(i, 3 * BLK)).unwrap();
        fs.write_data(id, 0, &content(i + 50, 3 * BLK)).unwrap();
        ids.push(id);
    }
    fill_to(&mut fs, 0);
    let listed = kept(&mut fs, &ids);
    assert_eq!(listed.len(), 10);
    let big = fs.create_file(root, "big".into()).unwrap();
    let st0 = fs.commit_stats();
    let r = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.write_data(big, 0, &content(7, 20 * BLK))).unwrap();
    r.expect("the listed versions make the room");
    let st1 = fs.commit_stats();
    let k = (st1.versions_permitted - st0.versions_permitted) as usize;
    assert!((7..=10).contains(&k), "k={k}");
    assert_eq!(st1.commits - st0.commits, 2, "one drop commit, one write");
    let mut want = listed[..k].to_vec();
    want.sort_unstable();
    let mut got = fs.last_permitted().to_vec();
    got.sort_unstable();
    assert_eq!(got, want, "the oldest k, exactly");
    assert_eq!(kept(&mut fs, &ids), listed[k..].to_vec(), "the rest kept");
    assert_eq!(fs.read_data(big, 0, 20 * BLOCK_SIZE).unwrap(), content(7, 20 * BLK));
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// A listed pair no longer kept (a seq the ring does not hold, an inode that does not exist) removes nothing else.
#[test]
fn stale_pair_is_skipped() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, "doc".into()).unwrap();
    fs.write_data(doc, 0, &content(1, 2 * BLK)).unwrap();
    fs.write_data(doc, 0, &content(2, 2 * BLK)).unwrap();
    fs.write_data(doc, 0, &content(3, 2 * BLK)).unwrap();
    let v = kept(&mut fs, &[doc]);
    assert_eq!(v.len(), 2);
    let d = fs.drop_versions(RoomPermit::versions([v[0], (doc, 9999), (9999, 1)])).unwrap();
    assert_eq!(d.removed, vec![v[0]]);
    assert_eq!(kept(&mut fs, &[doc]), vec![v[1]]);
    let d2 = fs.drop_versions(RoomPermit::versions([v[0]])).unwrap();
    assert!(d2.removed.is_empty(), "already gone: nothing");
    assert_eq!(kept(&mut fs, &[doc]), vec![v[1]]);
}

/// R2-6: the permit belongs to the first top-level call; an unrelated write first spends it unused.
#[test]
fn unrelated_write_inside_the_scope_spends_the_permit() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, "doc".into()).unwrap();
    fs.write_data(doc, 0, &content(1, 30 * BLK)).unwrap();
    fs.write_data(doc, 0, &content(2, 30 * BLK)).unwrap();
    let small = fs.create_file(root, "small".into()).unwrap();
    let big = fs.create_file(root, "big".into()).unwrap();
    fill_to(&mut fs, 3);
    let listed = kept(&mut fs, &[doc]);
    let (a, b) = fs
        .with_room_permit(RoomPermit::versions(listed.clone()), |fs| {
            let a = fs.write_data(small, 0, b"one block");
            let b = fs.write_data(big, 0, &content(5, 20 * BLK));
            (a, b)
        })
        .unwrap();
    a.expect("the small write needs no room");
    assert!(matches!(b, Err(FileSystemError::NoSpace)), "the permit was spent by the first call: {b:?}");
    assert_eq!(kept(&mut fs, &[doc]), listed);
}

#[test]
fn nested_permit_is_refused() {
    let mut fs = vol(256);
    let r = fs.with_room_permit(RoomPermit::versions([]), |fs| fs.with_room_permit(RoomPermit::versions([]), |_| 7)).unwrap();
    assert!(matches!(r, Err(FileSystemError::RoomPermitNested)), "{r:?}");
    assert_eq!(fs.with_room_permit(RoomPermit::versions([]), |_| 8).unwrap(), 8, "the scope closed with the outer call");
}

/// R2-10: a ring-cap removal and a permitted removal each move their own counter.
#[test]
fn permitted_and_other_counts_stay_apart() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let x = fs.create_file(root, "x".into()).unwrap();
    let st0 = fs.commit_stats();
    for i in 0..10u8 {
        fs.write_data(x, 0, &content(i, BLK)).unwrap(); // nine captures: the ring cap removes one
    }
    let st1 = fs.commit_stats();
    assert_eq!(st1.versions_dropped - st0.versions_dropped, 1);
    assert_eq!(st1.versions_permitted, st0.versions_permitted);
    let v = kept(&mut fs, &[x]);
    fs.drop_versions(RoomPermit::versions([v[0]])).unwrap();
    let st2 = fs.commit_stats();
    assert_eq!(st2.versions_permitted - st1.versions_permitted, 1);
    assert_eq!(st2.versions_dropped, st1.versions_dropped);
}

#[test]
fn drop_versions_removes_exactly_the_list_in_one_commit() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    for id in [a, b] {
        for t in 0..3u8 {
            fs.write_data(id, 0, &content(t, 4 * BLK)).unwrap();
        }
    }
    let va = kept(&mut fs, &[a]);
    let vb = kept(&mut fs, &[b]);
    assert_eq!((va.len(), vb.len()), (2, 2));
    let st0 = fs.commit_stats();
    let list = vec![va[1], vb[0]];
    let d = fs.drop_versions(RoomPermit::versions(list.clone())).unwrap();
    let st1 = fs.commit_stats();
    assert_eq!(st1.commits - st0.commits, 1);
    assert_eq!(st1.versions_permitted - st0.versions_permitted, 2);
    let mut removed = d.removed.clone();
    removed.sort_unstable();
    let mut want = list.clone();
    want.sort_unstable();
    assert_eq!(removed, want);
    let mut last = fs.last_permitted().to_vec();
    last.sort_unstable();
    assert_eq!(last, want);
    assert_eq!(kept(&mut fs, &[a]), vec![va[0]]);
    assert_eq!(kept(&mut fs, &[b]), vec![vb[1]]);
    assert!(d.map_change > 0 && d.data_free_change > 0, "{d:?}");
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// Condition 4: versions whose blocks a snapshot also pins free nothing, and the drop commit's metadata costs: the
/// map's change is negative, the usable change 0.
#[test]
fn drop_versions_map_change_can_be_negative() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    fs.write_data(a, 0, &content(1, 4 * BLK)).unwrap();
    fs.write_data(a, 0, &content(2, 4 * BLK)).unwrap();
    fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
    let v = kept(&mut fs, &[a]);
    let d = fs.drop_versions(RoomPermit::versions(v.clone())).unwrap();
    assert_eq!(d.removed, v);
    assert!(d.map_change < 0, "{d:?}");
    assert_eq!(d.data_free_change, 0, "{d:?}");
}

/// R3-B1(c): m(b) counts only the prefix's own references. v1 and v2 share four blocks; v1 alone frees only its
/// two private blocks. Whatever the room, a drop that lands is followed by a landed op (never a short prefix).
#[test]
fn prefix_counts_only_its_own_references() {
    let mut base = vol(512);
    let root = base.superblock().root_inode;
    let f = base.create_file(root, "f".into()).unwrap();
    base.write_data(f, 0, &content(1, 6 * BLK)).unwrap(); // A
    base.write_data(f, 0, &content(2, 2 * BLK)).unwrap(); // v1 = A (6); live = B0 B1 A2..A5
    base.write_data(f, 0, &content(3, 6 * BLK)).unwrap(); // v2 = B0 B1 A2..A5; live = C
    let v = kept(&mut base, &[f]);
    assert_eq!(v.len(), 2);
    let target = base.create_file(root, "t".into()).unwrap();
    fill_to(&mut base, 12);
    let bytes = base.test_device_mut().as_bytes().to_vec();
    let (mut only_v1, mut both) = (0, 0);
    for left in (0..=12u64).rev() {
        let mut fs = UnaFS::mount(MemDevice::from_bytes(bytes.clone())).unwrap();
        fill_to(&mut fs, left);
        let st0 = fs.commit_stats();
        let r = fs.with_room_permit(RoomPermit::versions(v.clone()), |fs| fs.write_data(target, 0, &content(8, 9 * BLK))).unwrap();
        let k = fs.commit_stats().versions_permitted - st0.versions_permitted;
        match r {
            Ok(()) => assert_eq!(fs.read_data(target, 0, 9 * BLOCK_SIZE).unwrap(), content(8, 9 * BLK)),
            Err(FileSystemError::NoSpace) => assert_eq!(k, 0, "left={left}: a drop landed and the op answered NoSpace"),
            Err(e) => panic!("left={left}: {e:?}"),
        }
        if k == 1 {
            only_v1 += 1;
            assert_eq!(kept(&mut fs, &[f]), vec![v[1]]);
        }
        if k == 2 {
            both += 1;
        }
    }
    assert!(both > 0, "some room needed v2's blocks too (v1 alone frees only its private two)");
    let _ = only_v1;
}

/// Condition 3 (seat): a write `chunk_span` splits carries no permit; the same write unsplit (autocommit) does.
#[test]
fn split_write_refuses_a_permit() {
    let n = unafs::fs::CHUNK_BLOCKS as usize + 8;
    let mut base = vol(4096);
    let root = base.superblock().root_inode;
    let doc = base.create_file(root, "doc".into()).unwrap();
    base.write_data(doc, 0, &content(1, 1500 * BLK)).unwrap();
    base.write_data(doc, 0, &content(2, 1500 * BLK)).unwrap(); // a 1500-block version
    let target = base.create_file(root, "t".into()).unwrap();
    fill_to(&mut base, 100);
    let listed = kept(&mut base, &[doc]);
    let bytes = base.test_device_mut().as_bytes().to_vec();
    let data = content(6, n * BLK);

    let mut fs = UnaFS::mount(MemDevice::from_bytes(bytes.clone())).unwrap();
    let st0 = fs.commit_stats();
    let r = fs
        .with_room_permit(RoomPermit::versions(listed.clone()), |fs| {
            fs.set_autocommit(false);
            fs.hold_fresh(true);
            let r = fs.write_data(target, 0, &data);
            fs.hold_fresh(false);
            fs.set_autocommit(true);
            r
        })
        .unwrap();
    assert!(matches!(r, Err(FileSystemError::NoSpace)), "the split write carries no permit: {r:?}");
    assert_eq!(kept(&mut fs, &[doc]), listed);
    assert_eq!(fs.commit_stats().versions_permitted, st0.versions_permitted);

    let mut fs = UnaFS::mount(MemDevice::from_bytes(bytes)).unwrap();
    let r = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.write_data(target, 0, &data)).unwrap();
    r.expect("unsplit, the permit makes the room");
    assert!(kept(&mut fs, &[doc]).is_empty());
}

/// R3-C-1, condition 10: `replace_fresh` carries the ring (entries keep their seq; the ledger row moves to the new id)
/// and keeps the replaced contents as the newest version; under the cap that file's own oldest goes, counted in
/// `versions_dropped`, never `versions_permitted`, also inside a permit.
#[test]
fn replace_fresh_keeps_the_replaced_contents_as_newest() {
    let mut fs = vol(1024);
    let root = fs.superblock().root_inode;
    let old = fs.create_file(root, "doc".into()).unwrap();
    fs.write_data(old, 0, &content(1, 2 * BLK)).unwrap();
    fs.write_data(old, 0, &content(2, 2 * BLK)).unwrap(); // ring [1]
    let before = fs.versions(old).unwrap();
    let attrs = BTreeMap::from([("owner".to_string(), AttributeValue::String("alice".into()))]);
    let new = match fs.replace_fresh(root, "doc", &attrs, &content(3, 3 * BLK)) {
        Replaced::Landed(id) => id,
        r => panic!("{r:?}"),
    };
    assert_ne!(new, old);
    let v = fs.versions(new).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!(fs.read_version(new, 0, 0, 2 * BLOCK_SIZE).unwrap(), content(2, 2 * BLK), "the replaced contents, newest");
    assert_eq!(fs.read_version(new, 1, 0, 2 * BLOCK_SIZE).unwrap(), content(1, 2 * BLK));
    assert_eq!(v[1].seq, before[0].seq, "a carried entry keeps its seq");
    let ledger = fs.version_ledger().unwrap();
    assert!(ledger.rows.iter().any(|r| r.inode == new && r.count == 2), "{ledger:?}");
    assert!(!ledger.rows.iter().any(|r| r.inode == old), "the old id's row is gone: {ledger:?}");
    // fill the ring to the cap, then replace inside a permit: the push removes the file's own oldest.
    let mut cur = new;
    for t in 4..10u8 {
        fs.write_data(cur, 0, &content(t, 2 * BLK)).unwrap();
    }
    assert_eq!(fs.versions(cur).unwrap().len(), 8);
    let oldest = *kept(&mut fs, &[cur]).first().unwrap();
    let st0 = fs.commit_stats();
    let listed = kept(&mut fs, &[cur]);
    let r = fs.with_room_permit(RoomPermit::versions(listed), |fs| fs.replace_fresh(root, "doc", &attrs, &content(11, BLK))).unwrap();
    cur = match r {
        Replaced::Landed(id) => id,
        r => panic!("{r:?}"),
    };
    let st1 = fs.commit_stats();
    assert_eq!(fs.versions(cur).unwrap().len(), 8);
    assert!(!kept(&mut fs, &[cur]).iter().any(|&(_, s)| s == oldest.1), "the file's own oldest went");
    assert_eq!(st1.versions_dropped - st0.versions_dropped, 1);
    assert_eq!(st1.versions_permitted, st0.versions_permitted, "no room was short: the permit removed nothing");
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// R3-C-2: after a `replace_fresh` the old versions are read under the NEW inode's owner and grants; the crate sets
/// exactly the attributes given (the save road must carry the old rows).
#[test]
fn replace_fresh_versions_follow_the_new_owner() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let old = fs.create_file(root, "doc".into()).unwrap();
    fs.set_attribute(old, "owner".into(), AttributeValue::String("alice".into())).unwrap();
    fs.write_data(old, 0, &content(1, BLK)).unwrap();
    let attrs = BTreeMap::from([("owner".to_string(), AttributeValue::String("erin".into()))]);
    let new = match fs.replace_fresh(root, "doc", &attrs, &content(2, BLK)) {
        Replaced::Landed(id) => id,
        r => panic!("{r:?}"),
    };
    assert_eq!(fs.get_attribute(new, "owner").unwrap(), Some(AttributeValue::String("erin".into())));
    assert_eq!(fs.read_version(new, 0, 0, BLOCK_SIZE).unwrap(), content(1, BLK), "alice's contents, under erin's row");
}

/// R2-6: a panic caught around `with_room_permit` leaves no permit.
#[test]
fn permit_cleared_after_a_caught_panic() {
    let mut fs = vol(512);
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, "doc".into()).unwrap();
    fs.write_data(doc, 0, &content(1, 30 * BLK)).unwrap();
    fs.write_data(doc, 0, &content(2, 30 * BLK)).unwrap();
    let big = fs.create_file(root, "big".into()).unwrap();
    fill_to(&mut fs, 2);
    let listed = kept(&mut fs, &[doc]);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = fs.with_room_permit(RoomPermit::versions(listed.clone()), |_| panic!("inside the scope"));
    }));
    assert!(caught.is_err());
    assert!(matches!(fs.write_data(big, 0, &content(5, 20 * BLK)), Err(FileSystemError::NoSpace)));
    assert_eq!(kept(&mut fs, &[doc]), listed);
    assert!(fs.with_room_permit(RoomPermit::versions([]), |_| ()).is_ok(), "no scope left open");
}

// ---- R3-B1, conditions 1-2: the threshold of every verb ----

#[derive(Clone, Copy, Debug)]
enum Op {
    WriteOver,
    WriteExtend,
    Truncate,
    Data { keep: bool },
    Fresh { versioning: bool },
}

/// Inline attributes that leave the inode little room for inline extents, two that spill, and the owner.
fn spill_attrs() -> BTreeMap<String, AttributeValue> {
    let mut m = BTreeMap::new();
    m.insert("owner".to_string(), s("erin"));
    m.insert("blob".to_string(), AttributeValue::Blob(vec![7u8; 3 * BLK + 100]));
    m.insert("note".to_string(), AttributeValue::String("n".repeat(600)));
    for i in 0..22 {
        m.insert(format!("k{i:02}"), AttributeValue::String("x".repeat(110)));
    }
    m
}

/// A volume with `doc` (one 60-block version) and `o` (one 40-block version) under `parent` (the root, or a directory
/// of long-named entries whose rewrite nearly spends the reserve), filled to `top` usable blocks.
fn threshold_base(bigdir: bool, top: u64) -> (std::sync::Arc<Vec<u8>>, u64, u64, u64, Vec<(u64, u64)>) {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(2048), 0, unafs::superblock::VERSION).expect("format");
    let root = fs.superblock().root_inode;
    let parent = if bigdir {
        let d = fs.mkdir(root, "d".into()).unwrap();
        let reserve = fs.reserve_blocks();
        let mut n = 0;
        while fs.read_inode(d).unwrap().size < reserve * BLOCK_SIZE * 9 / 10 {
            fs.create_file(d, format!("{n:04}{}", "e".repeat(240))).unwrap();
            n += 1;
        }
        d
    } else {
        root
    };
    let doc = fs.create_file(parent, DOC.into()).unwrap();
    fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
    let o = fs.create_file(parent, "o".into()).unwrap();
    fs.set_versioning(true);
    fs.write_data(doc, 0, &pattern(1, 60 * BLK)).unwrap();
    fs.write_data(doc, 0, &pattern(2, 60 * BLK)).unwrap();
    fs.write_data(o, 0, &pattern(3, 40 * BLK)).unwrap();
    fs.write_data(o, 0, &pattern(4, 40 * BLK)).unwrap();
    fs.set_versioning(false);
    let listed = kept(&mut fs, &[doc, o]);
    fill_to(&mut fs, top);
    (fs.test_device_mut().flatten(), parent, doc, o, listed)
}

fn run_op(fs: &mut UnaFS<Dev>, op: Op, path: Path, parent: u64, doc: u64, o: u64, new: &[u8]) -> Result<(), String> {
    let attrs = spill_attrs();
    let ok = |r: Result<(), FileSystemError>| r.map_err(|e| format!("{e:?}"));
    let rep = |r: Replaced<u64>| match r {
        Replaced::Landed(_) => Ok(()),
        Replaced::NotLanded { cause, .. } => Err(format!("{cause:?}")),
        r => Err(format!("other {r:?}")),
    };
    match op {
        Op::WriteOver => ok(fs.write_data(doc, 0, new)),
        Op::WriteExtend => ok(fs.write_data(o, 40 * BLOCK_SIZE, new)),
        Op::Truncate => ok(fs.truncate_data(o, 40 * BLOCK_SIZE + new.len() as u64)),
        Op::Data { keep } => {
            let f = |fs: &mut UnaFS<Dev>| fs.replace_data(doc, new, keep).map(unit_as(doc));
            rep(match path {
                Path::Auto => f(fs),
                Path::Split => split_drive(fs, f),
            })
        }
        Op::Fresh { versioning } => {
            fs.set_versioning(versioning);
            let f = |fs: &mut UnaFS<Dev>| fs.replace_fresh(parent, DOC, &attrs, new);
            rep(match path {
                Path::Auto => f(fs),
                Path::Split => split_drive(fs, f),
            })
        }
    }
}

/// R3-B1(a)(b), conditions 1 and 2: inside a permit listing every version, at every amount of room around each
/// verb's threshold, a run either lands, or answers NoSpace with nothing removed and no slot write. A drop that lands
/// is never followed by an op that answers NoSpace (the charge is an upper bound): large attributes, an inode whose
/// inline attributes push its extents into the spill, and a directory whose rewrite nearly spends the reserve
/// included.
#[test]
fn room_threshold_per_verb() {
    let new = pattern(5, 15 * BLK);
    let ops: [(Op, Path); 11] = [
        (Op::WriteOver, Path::Auto),
        (Op::WriteExtend, Path::Auto),
        (Op::Truncate, Path::Auto),
        (Op::Data { keep: false }, Path::Auto),
        (Op::Data { keep: false }, Path::Split),
        (Op::Data { keep: true }, Path::Auto),
        (Op::Data { keep: true }, Path::Split),
        (Op::Fresh { versioning: false }, Path::Auto),
        (Op::Fresh { versioning: false }, Path::Split),
        (Op::Fresh { versioning: true }, Path::Auto),
        (Op::Fresh { versioning: true }, Path::Split),
    ];
    const TOP: u64 = 40;
    for bigdir in [false, true] {
        let (base, parent, doc, o, listed) = threshold_base(bigdir, TOP);
        for &(op, path) in &ops {
            let (mut dropped, mut refused) = (0, 0);
            for left in 0..=TOP {
                let mut fs = UnaFS::mount(Dev::over(base.clone(), 2048)).unwrap();
                fill_to(&mut fs, left);
                let st0 = fs.commit_stats();
                let r = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| run_op(fs, op, path, parent, doc, o, &new)).unwrap();
                fs.set_versioning(false);
                let st1 = fs.commit_stats();
                let k = st1.versions_permitted - st0.versions_permitted;
                let w = format!("{op:?} {path:?} bigdir={bigdir} left={left}");
                match r {
                    Ok(()) => {
                        if k > 0 {
                            dropped += 1;
                        }
                        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
                        assert!(m.fsck(false).unwrap().is_clean(), "{w}");
                    }
                    Err(e) if e == "NoSpace" => {
                        refused += 1;
                        assert_eq!(k, 0, "{w}: a permitted drop landed and the op answered NoSpace");
                        assert_eq!(kept(&mut fs, &[doc, o]), listed, "{w}: refused but a version went");
                        assert_eq!(st1.slot_writes_issued, st0.slot_writes_issued, "{w}: refused but a slot was written");
                    }
                    Err(e) => panic!("{w}: {e}"),
                }
            }
            eprintln!("[permit] threshold {op:?} {path:?} bigdir={bigdir}: {dropped} landed through a drop, {refused} refused");
            assert!(dropped > 0, "{op:?} {path:?} bigdir={bigdir}: no run reached the drop");
        }
    }
}

/// R3-D: `snapshot_blocks` is the set fsck walks for a snapshot (crate `snapshot_reach`), as merged runs: sorted, not overlapping, every pinned block
/// once; an unknown generation answers `SnapshotNotFound`. Two generations share blocks, so their runs overlap.
#[test]
fn snapshot_blocks_are_merged_runs_shared_between_generations() {
    let mut fs = vol(1024);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    fs.write_data(a, 0, &content(1, 6 * BLK)).unwrap();
    fs.write_data(a, 0, &content(2, 2 * BLK)).unwrap(); // a version
    let g1 = fs.snapshot_create("s1".into(), "t".into(), 1).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    fs.write_data(b, 0, &content(3, 3 * BLK)).unwrap();
    let g2 = fs.snapshot_create("s2".into(), "t".into(), 2).unwrap();
    let r1 = fs.snapshot_blocks(g1).unwrap();
    let r2 = fs.snapshot_blocks(g2).unwrap();
    for r in [&r1, &r2] {
        assert!(!r.is_empty());
        for w in r.windows(2) {
            assert!(w[0].0 + w[0].1 < w[1].0, "sorted, merged, not overlapping: {w:?}");
        }
        assert!(r.iter().all(|&(_, n)| n > 0));
    }
    let set = |r: &[(u64, u64)]| r.iter().flat_map(|&(s, n)| s..s + n).collect::<std::collections::BTreeSet<u64>>();
    let (s1, s2) = (set(&r1), set(&r2));
    assert!(s1.intersection(&s2).count() > 0, "the two generations share blocks");
    // Every pinned block carries a reference from its snapshot: refcount >= the generations that pin it.
    let report = fs.fsck(false).unwrap();
    assert!(report.is_clean(), "{report:?}");
    assert!(matches!(fs.snapshot_blocks(999_999), Err(FileSystemError::SnapshotNotFound(999_999))));
    fs.snapshot_drop(g1).unwrap();
    assert!(matches!(fs.snapshot_blocks(g1), Err(FileSystemError::SnapshotNotFound(_))));
}

/// The cloud seat's addition: `permit_frees` answers, removing nothing, exactly the `data_free_change` that
/// `drop_versions` then reports — on a volume where blocks are shared INSIDE the list (two listed versions name one
/// block) and OUTSIDE it (a listed version shares blocks with the live file and with an unlisted version), with a
/// stale pair counted apart.
#[test]
fn permit_frees_equals_what_drop_versions_reports() {
    let mut fs = vol(1024);
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a".into()).unwrap();
    fs.write_data(a, 0, &content(1, 4 * BLK)).unwrap();
    fs.write_data(a, 0, &content(2, BLK)).unwrap(); // v1 = the 4 first blocks; live shares blocks 1..3
    fs.write_data(a, BLOCK_SIZE, &content(3, BLK)).unwrap(); // v2 shares block 0' with live, blocks 1..3 with v1
    fs.write_data(a, 2 * BLOCK_SIZE, &content(4, BLK)).unwrap(); // v3 (unlisted) shares blocks with v2 and live
    let b = fs.create_file(root, "b".into()).unwrap();
    fs.write_data(b, 0, &content(5, 3 * BLK)).unwrap();
    fs.write_data(b, 0, &content(6, 3 * BLK)).unwrap(); // b's version shares nothing
    let va = kept(&mut fs, &[a]);
    let vb = kept(&mut fs, &[b]);
    assert_eq!((va.len(), vb.len()), (3, 1));
    let listed = vec![va[0], va[1], vb[0], (a, 9999)];
    let permit = RoomPermit::versions(listed.clone());
    let (free0, st0) = (fs.free_blocks(), fs.commit_stats());
    let est = fs.permit_frees(&permit).unwrap();
    assert_eq!((est.live, est.stale), (3, 1), "{est:?}");
    assert_eq!((fs.free_blocks(), fs.commit_stats()), (free0, st0), "the estimate removed nothing and wrote nothing");
    assert_eq!(kept(&mut fs, &[a, b]).len(), 4);
    // v1's block 0 (only v1) and blocks only v1 and v2 name are freed; blocks the live file or v3 also name are not.
    assert!(est.data_free_change >= 3 + 1, "{est:?}");
    let d = fs.drop_versions(permit).unwrap();
    assert_eq!(d.removed.len(), 3);
    assert_eq!(d.data_free_change, est.data_free_change, "the estimate and the act agree on an unchanged volume: {est:?} {d:?}");
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// The review files' `full-versioned/fresh` volume (512 blocks; a 6-block doc with one 6-block version), swept over the
/// room left. Without a permit: where `replace_fresh` itself first fits. Inside a permit listing the version: a NoSpace
/// must have removed NOTHING (never a landed drop and then a short op), and a removal must be followed by a landing.
/// Prints both thresholds, so what the charge refuses beyond what the op needs is a number, not an estimate.
#[test]
fn replace_fresh_on_the_review_volume_never_drops_then_refuses() {
    let base = |left: u64| {
        let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(512), 0, unafs::superblock::VERSION).unwrap();
        let root = fs.superblock().root_inode;
        let d = fs.create_file(root, "doc.txt".into()).unwrap();
        fs.set_versioning(true);
        fs.write_data(d, 0, &content(3, 6 * BLK)).unwrap();
        fs.write_data(d, 0, &content(4, 6 * BLK)).unwrap();
        fill_to(&mut fs, left);
        (fs, root, d)
    };
    let attrs = BTreeMap::from([("owner".to_string(), AttributeValue::String("erin".into()))]);
    let (mut bare, mut permitted, mut dropped_at) = (None, None, Vec::new());
    for left in 0..=20u64 {
        let (mut fs, root, _) = base(left);
        if matches!(fs.replace_fresh(root, "doc.txt", &attrs, &content(8, 6 * BLK)), Replaced::Landed(_)) && bare.is_none() {
            bare = Some(left);
        }
        let (mut fs, root, d) = base(left);
        let listed = kept(&mut fs, &[d]);
        let st0 = fs.commit_stats();
        let r = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.replace_fresh(root, "doc.txt", &attrs, &content(8, 6 * BLK))).unwrap();
        let st1 = fs.commit_stats();
        let k = st1.versions_permitted - st0.versions_permitted;
        match r {
            Replaced::Landed(_) => {
                permitted.get_or_insert(left);
                if k > 0 {
                    dropped_at.push(left);
                }
            }
            Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => {
                assert_eq!((k, st1.slot_writes_issued), (0, st0.slot_writes_issued), "left={left}: NoSpace after a drop");
                assert_eq!(kept(&mut fs, &[d]), listed, "left={left}: NoSpace, and a listed version is gone");
            }
            o => panic!("left={left}: {o:?}"),
        }
    }
    eprintln!("[fresh room] lands with no permit from left={bare:?}; inside a permit from left={permitted:?}; the drop ran at left={dropped_at:?}");
    // zz_review4_faults.rs / zz_review5_faults.rs build their `full-versioned/fresh` scene at exactly this room.
    assert_eq!((bare, permitted, dropped_at), (Some(7), Some(6), vec![6]));
}

/// Review L2: a snapshot on the volume. Six files each hold one old version whose every block the snapshot pins (removing
/// one frees nothing), and `doc` holds a newer version nothing pins. At every amount of room, by both paths: the pinned
/// versions stay (they free nothing), a drop that lands is followed by a landed write, and a refusal removed nothing.
#[test]
fn a_snapshot_never_makes_the_drop_land_and_the_save_refuse() {
    let mut base = UnaFS::format_with_version(Dev::blank(1024), 0, unafs::superblock::VERSION).unwrap();
    base.set_versioning(true);
    let root = base.superblock().root_inode;
    let mut pinned_files = Vec::new();
    for i in 0..6u8 {
        let f = base.create_file(root, format!("p{i}")).unwrap();
        base.write_data(f, 0, &content(i, 2 * BLK)).unwrap();
        base.write_data(f, 0, &content(i + 50, 2 * BLK)).unwrap();
        pinned_files.push(f);
    }
    let doc = base.create_file(root, "doc".into()).unwrap();
    let target = base.create_file(root, "t".into()).unwrap();
    base.snapshot_create("s".into(), "t".into(), 1).unwrap();
    base.write_data(doc, 0, &content(1, 20 * BLK)).unwrap();
    base.write_data(doc, 0, &content(2, 20 * BLK)).unwrap(); // its version: 20 blocks written after the snapshot
    let pinned = kept(&mut base, &pinned_files);
    let docs = kept(&mut base, &[doc]);
    assert_eq!((pinned.len(), docs.len()), (6, 1));
    let listed: Vec<(u64, u64)> = pinned.iter().chain(&docs).copied().collect();
    fill_to(&mut base, 30);
    let bytes = base.test_device_mut().flatten();
    for split in [false, true] {
        let (mut dropped, mut refused) = (0, 0);
        for left in 0..=30u64 {
            let mut fs = UnaFS::mount(Dev::over(bytes.clone(), 1024)).unwrap();
            fill_to(&mut fs, left);
            let st0 = fs.commit_stats();
            let new = content(8, 18 * BLK);
            let r = fs
                .with_room_permit(RoomPermit::versions(listed.clone()), |fs| {
                    let f = |fs: &mut UnaFS<Dev>| fs.replace_data(target, &new, false).map(unit_as(target));
                    if split { split_drive(fs, f) } else { f(fs) }
                })
                .unwrap();
            let k = fs.commit_stats().versions_permitted - st0.versions_permitted;
            let w = format!("split={split} left={left}");
            assert_eq!(kept(&mut fs, &pinned_files), pinned, "{w}: a version that frees nothing was removed");
            match r {
                Replaced::Landed(_) => dropped += (k > 0) as u32,
                Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => {
                    refused += 1;
                    assert_eq!(k, 0, "{w}: the drop landed and the save was refused");
                }
                o => panic!("{w}: {o:?}"),
            }
        }
        eprintln!("[permit] snapshot split={split}: {dropped} landed through a drop, {refused} refused");
        assert!(dropped > 0, "split={split}: no run reached the drop");
    }
}

/// Review: a write or a truncate past the volume's own end answers `NoSpace` with room free. Inside a permit that is a
/// plain refusal (nothing removed, no panic in a debug build), whatever room there is.
#[test]
fn past_the_volumes_end_is_a_plain_refusal() {
    for left in [2u64, 200] {
        let mut fs = vol(512);
        let root = fs.superblock().root_inode;
        let doc = fs.create_file(root, "doc".into()).unwrap();
        fs.write_data(doc, 0, &content(1, 4 * BLK)).unwrap();
        fs.write_data(doc, 0, &content(2, 4 * BLK)).unwrap();
        fill_to(&mut fs, left);
        let listed = kept(&mut fs, &[doc]);
        let end = 512 * BLOCK_SIZE;
        let w = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.write_data(doc, end, b"x")).unwrap();
        assert!(matches!(w, Err(FileSystemError::NoSpace)), "left={left}: {w:?}");
        let t = fs.with_room_permit(RoomPermit::versions(listed.clone()), |fs| fs.truncate_data(doc, end + 1)).unwrap();
        assert!(matches!(t, Err(FileSystemError::NoSpace)), "left={left}: {t:?}");
        assert_eq!(kept(&mut fs, &[doc]), listed, "left={left}");
    }
}

/// Review A1: `replace_fresh_room` is the number the verb refuses by: a list that brings the room to exactly it lands,
/// and at one block less the permit is refused with nothing removed.
#[test]
fn replace_fresh_room_is_the_verbs_own_charge() {
    let attrs = spill_attrs();
    let new = pattern(5, 15 * BLK);
    for bigdir in [false, true] {
        let (base, parent, _, _, listed) = threshold_base(bigdir, 40);
        for versioning in [false, true] {
            let (mut landed, mut refused) = (0, 0);
            for left in 0..=40u64 {
                let mut fs = UnaFS::mount(Dev::over(base.clone(), 2048)).unwrap();
                fill_to(&mut fs, left);
                fs.set_versioning(versioning);
                let room = fs.replace_fresh_room(parent, DOC, &attrs, new.len() as u64).unwrap();
                assert!(room > 15 + unafs::fs::ROOM_MARGIN_REPLACE_FRESH, "the constant is not the charge: {room}");
                // The version nothing pins and nothing shares: 60 blocks; one listed pair, so what it frees is exact.
                let one = RoomPermit::versions([listed[0]]);
                let frees = fs.permit_frees(&one).unwrap().data_free_change;
                let have = fs.free_blocks() + frees;
                let r = fs.with_room_permit(one, |fs| fs.replace_fresh(parent, DOC, &attrs, &new)).unwrap();
                match r {
                    Replaced::Landed(_) => landed += 1,
                    Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => {
                        refused += 1;
                        assert!(have < room, "bigdir={bigdir} versioning={versioning} left={left}: {have} of {room} and refused");
                    }
                    o => panic!("{o:?}"),
                }
            }
            eprintln!("[permit] fresh_room bigdir={bigdir} versioning={versioning}: {landed} landed, {refused} refused");
            assert!(landed > 0);
        }
    }
}
