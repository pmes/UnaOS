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

//! FSCKFREE (SR10912), the volume's lists: a folder's names, the snapshots, the version ledger, the queue. One that reads empty or
//! short is damage and not absence, and every hold on a repair has an act that ends it (unafs-records.md §R3).

use unafs::fsck::Ways;
use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::{AttributeValue as A, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
type Fs = UnaFS<MemDevice>;

fn vol(mb: u64) -> (Fs, u64) {
    let fs = UnaFS::format(MemDevice::new(), mb).unwrap();
    let r = fs.superblock().root_inode;
    (fs, r)
}
fn with(base: &MemDevice, at: u64, change: impl FnOnce(&mut [u8])) -> MemDevice {
    let mut d = base.clone();
    let mut b = vec![0u8; BLK];
    d.read_block(at, &mut b).unwrap();
    change(&mut b);
    d.write_block(at, &b).unwrap();
    d
}
fn contents(fs: &mut Fs, id: u64) -> u64 {
    fs.read_inode(id).unwrap().chunks[0].physical_block
}
fn accept(ids: &[u64]) -> Ways {
    Ways { accept: ids.to_vec(), ..Ways::default() }
}

/// REPORT-4, 3: the list of a folder of 60 files begins with zeros, or its count is lower than the names behind it.
#[test]
fn a_folder_that_reads_empty_is_damage() {
    let (mut fs, r) = vol(16);
    let home = fs.mkdir(r, "home".into()).unwrap();
    let ids: Vec<u64> = (0..60).map(|k| {
        let f = fs.create_file(home, format!("file {k}")).unwrap();
        fs.write_data(f, 0, &[k as u8; 5000]).unwrap();
        f
    }).collect();
    let at = contents(&mut fs, home);
    let d = fs.into_device();
    for (what, count_only) in [("zeros", false), ("count", true)] {
        let bad = with(&d, at, |b| if count_only { b[0] ^= 4 } else { b[..512].fill(0) });
        let mut fs = UnaFS::mount(bad).unwrap();
        let free = fs.free_blocks();
        assert!(!fs.fsck(false).unwrap().is_clean(), "{what}: called clean");
        assert!(!fs.fsck(true).unwrap().repaired && fs.free_blocks() == free, "{what}: repaired");
        assert!(fs.ls(home).is_err() && fs.ls_visit(home, |_, _| false).is_err(), "{what}: listed");
        assert!(fs.rmdir(r, "home").is_err() && fs.create_file(home, "new".into()).is_err(), "{what}: changed");
        let lost = fs.resolve_path("/home/no such file").unwrap_err();
        assert!(!matches!(lost, unafs::fs::FileSystemError::RootMissing), "{what}: a name is not known to be absent");
        // The way out: the folder is made anew, and its files come back under the names they carry.
        assert!(fs.repair_with(&accept(&[home])).unwrap().repaired, "{what}");
        let rep = fs.fsck(false).unwrap();
        assert!(rep.is_clean(), "{what}: {rep:?}");
        for (k, id) in ids.iter().enumerate() {
            assert_eq!(fs.resolve_path(&format!("/home/file {k}")).unwrap(), *id);
            assert_eq!(fs.read_data(*id, 0, 5000).unwrap(), [k as u8; 5000]);
        }
    }
}

/// An inode that names a parent which does not name it: found, and named again.
#[test]
fn a_file_without_a_name_is_found() {
    let (mut fs, r) = vol(16);
    let (a, b) = (fs.create_file(r, "a".into()).unwrap(), fs.create_file(r, "b".into()).unwrap());
    fs.write_data(b, 0, &[2; 9000]).unwrap();
    let at = contents(&mut fs, r);
    // The entry of b becomes a second one of a (an older sector of the same list looks so).
    let bad = with(&fs.into_device(), at, |x| {
        let k = x.windows(8).rposition(|w| w == b.to_le_bytes()).unwrap();
        x[k - 1] = b'a';
        x[k..k + 8].copy_from_slice(&a.to_le_bytes());
    });
    let mut fs = UnaFS::mount(bad).unwrap();
    assert!(fs.resolve_path("/b").is_err());
    assert!(!fs.fsck(false).unwrap().is_clean());
    fs.fsck(true).unwrap();
    assert_eq!(fs.resolve_path("/b").unwrap(), b);
    assert_eq!(fs.read_data(b, 0, 9000).unwrap(), [2; 9000]);
}

/// Second look, H1: the list of snapshots reads empty.
#[test]
fn a_snapshot_list_that_reads_empty_frees_nothing() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "precious".into()).unwrap();
    fs.write_data(f, 0, &[7; 40_000]).unwrap();
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    fs.unlink(r, "precious").unwrap();
    let at = contents(&mut fs, 3);
    let d = fs.into_device();
    for count_only in [true, false] {
        let bad = with(&d, at, |b| if count_only { b[0] ^= 1 } else { b[..512].fill(0) });
        let mut fs = UnaFS::mount(bad).unwrap();
        let free = fs.free_blocks();
        assert!(!fs.fsck(false).unwrap().is_clean(), "count {count_only}: called clean");
        assert!(!fs.fsck(true).unwrap().repaired && fs.free_blocks() == free, "count {count_only}: freed");
        assert!(fs.snapshot_create("t".into(), "k".into(), 2).is_err(), "a new one would write the old ones off");
        assert!(fs.repair_with(&accept(&[3])).unwrap().repaired);
        assert!(fs.fsck(false).unwrap().is_clean());
        // A wrong count alone loses nothing; a lost list is given up, and its blocks come back.
        assert_eq!(fs.snapshot_index().unwrap().iter().map(|s| s.generation).collect::<Vec<_>>(), if count_only { vec![g] } else { vec![] });
        assert_eq!(fs.free_blocks() > free, !count_only);
    }
}

/// Second look, H2: a damaged file with kept versions, taken away by name or deleted: the repair goes through.
#[test]
fn a_damaged_file_with_versions_goes_whole() {
    let (mut fs, r) = vol(16);
    fs.set_versioning(true);
    let f = fs.create_file(r, "f".into()).unwrap();
    for n in 1..5u8 {
        fs.write_data(f, 0, &[n; 9000]).unwrap();
    }
    let at = fs.inode_block(f).unwrap();
    let d = fs.into_device();
    for (what, all) in [("its versions cannot be read", false), ("it does not parse", true)] {
        let bad = with(&d, at, |b| {
            let k = b.windows(8).position(|w| w == b"UNAFSVR1").unwrap();
            b[if all { 0..BLK } else { k..k + 8 }].fill(0xff)
        });
        for delete in [false, true] {
            let mut fs = UnaFS::mount(bad.clone()).unwrap();
            assert!(!fs.fsck(true).unwrap().repaired);
            if delete {
                fs.unlink(r, "f").unwrap();
            }
            let forget = if delete { vec![] } else { vec![(r, "f".to_string())] };
            let rep = fs.repair_with(&Ways { forget, ..Ways::default() }).unwrap();
            assert!(rep.repaired, "{what}, delete {delete}: {rep:?}");
            let rep = fs.fsck(false).unwrap();
            assert!(rep.is_clean(), "{what}, delete {delete}: {rep:?}");
        }
    }
}

/// Second look, M2: a pointer of b went to a's block, and b was deleted since: a's block counts 0. A person who says that a is
/// whole ends the hold, and a keeps its block.
#[test]
fn a_block_counted_too_low_is_for_a_person() {
    let (mut fs, r) = vol(16);
    let (a, b) = (fs.create_file(r, "a".into()).unwrap(), fs.create_file(r, "b".into()).unwrap());
    fs.write_data(a, 0, &[1; 4096]).unwrap();
    fs.write_data(b, 0, &[2; 4096]).unwrap();
    let (of_a, of_b, at) = (contents(&mut fs, a), contents(&mut fs, b), fs.inode_block(b).unwrap());
    let bad = with(&fs.into_device(), at, |x| {
        let k = x.windows(8).position(|w| w == of_b.to_le_bytes()).unwrap();
        x[k..k + 8].copy_from_slice(&of_a.to_le_bytes());
    });
    let mut fs = UnaFS::mount(bad).unwrap();
    fs.unlink(r, "b").unwrap();
    let rep = fs.fsck(true).unwrap();
    assert_eq!((rep.repaired, rep.damaged_inodes), (false, vec![a]));
    assert!(fs.repair_with(&accept(&[a])).unwrap().repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
    let c = fs.create_file(r, "c".into()).unwrap();
    fs.write_data(c, 0, &[3; 200 * 4096]).unwrap();
    assert_eq!(fs.read_data(a, 0, 4096).unwrap(), [1; 4096]);
}

/// The volume's own four inodes, the whole block gone: it mounts, nothing is freed, and each can be made anew.
#[test]
fn the_volumes_own_inodes_can_be_made_anew() {
    let (mut fs, r) = vol(16);
    let home = fs.mkdir(r, "home".into()).unwrap();
    let f = fs.create_file(home, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 9000]).unwrap();
    fs.set_attribute(f, "colour".into(), A::String("blue".into())).unwrap();
    fs.set_attribute(home, "owner".into(), A::String("user:una#1".into())).unwrap();
    let at = [1, 2, 3, 4, home].map(|i| (i, fs.inode_block(i).unwrap()));
    let d = fs.into_device();
    for (id, at) in at {
        let mut fs = UnaFS::mount(with(&d, at, |b| b.fill(0xff))).unwrap_or_else(|e| panic!("inode {id}: mount: {e}"));
        assert!(!fs.fsck(true).unwrap().repaired, "inode {id}");
        let rep = fs.repair_with(&accept(&[id])).unwrap_or_else(|e| panic!("inode {id}: accept: {e}"));
        assert!(rep.repaired, "inode {id}: {rep:?}");
        let rep = fs.fsck(false).unwrap();
        assert!(rep.is_clean(), "inode {id}: {rep:?}");
        assert_eq!(fs.resolve_path("/home/f").unwrap(), f, "inode {id}");
        assert_eq!(fs.read_data(f, 0, 9000).unwrap(), [5; 9000]);
        assert_eq!(fs.query("colour == \"blue\"").unwrap().len(), 1, "inode {id}");
        // What a folder made anew had for an owner is not known: it is the system's, never everybody's.
        let owner = if id == home { "kernel" } else { "user:una#1" };
        assert_eq!(fs.get_attribute(home, "owner").unwrap(), Some(A::String(owner.into())), "inode {id}");
        let g = fs.create_file(1, "after".into()).unwrap();
        fs.write_data(g, 0, b"x").unwrap();
    }
}

/// The other side: a sound volume of every form the crate writes, with folders that grew and shrank, an object that has no folder, a
/// snapshot, kept versions, and grown, has nothing to say, and a repair changes nothing.
#[test]
fn a_sound_volume_of_every_form_is_clean() {
    for version in 3..=unafs::superblock::VERSION {
        let mut fs = UnaFS::format_with_version(MemDevice::new(), 16, version).unwrap();
        let r = fs.superblock().root_inode;
        fs.set_versioning(version >= 6);
        let mut dir = r;
        for depth in 0..4 {
            for k in 0..90 {
                let f = fs.create_file(dir, format!("a rather long name for file {k}")).unwrap();
                fs.write_data(f, 0, &[k as u8; 300]).unwrap();
            }
            for k in 0..(80 - depth) {
                fs.unlink(dir, &format!("a rather long name for file {k}")).unwrap();
            }
            dir = fs.mkdir(dir, "deeper".into()).unwrap();
        }
        fs.create_inode(Default::default()).unwrap();
        fs.rename(r, "deeper", r, "moved").unwrap();
        if version >= 5 {
            fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
        }
        fs.unlink(r, "a rather long name for file 85").unwrap();
        let mut d = fs.into_device();
        d.write_block(8191, &[0; BLK]).unwrap(); // the disk is larger than the volume
        let (mut fs, _) = unafs::fs::grow(d, 8192).unwrap();
        let (rep, free) = (fs.fsck(false).unwrap(), fs.free_blocks());
        assert!(rep.is_clean() && rep.high_blocks == 0, "v{version}: {rep:?}");
        fs.fsck(true).unwrap();
        assert_eq!(fs.free_blocks(), free, "v{version}");
    }
}
