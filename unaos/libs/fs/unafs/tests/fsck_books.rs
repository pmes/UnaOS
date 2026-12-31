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
use unafs::fs::Replaced;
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

/// REPORT-5, 7: a flipped bit in the magic of the meta trailer is a byte that every earlier build reads: put right, named, not
/// clean, no hold, and laid down whole by the repair. One in the zeros is none of that.
#[test]
fn a_flipped_magic_is_not_stray() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 5000]).unwrap();
    let at = fs.inode_block(f).unwrap();
    let d = fs.into_device();
    for bit in 0..64 {
        let bad = with(&d, at, |b| {
            let k = b.windows(8).position(|w| w == b"UNAFSMT1").unwrap();
            b[k + bit / 8] ^= 1 << (bit % 8);
        });
        let mut fs = UnaFS::mount(bad).unwrap();
        let rep = fs.fsck(false).unwrap();
        assert_eq!((rep.is_clean(), rep.in_doubt(), rep.stray_inodes.len()), (false, false, 0), "bit {bit}");
        assert!(fs.fsck(true).unwrap().repaired);
        assert!(fs.fsck(false).unwrap().is_clean());
        let at = fs.inode_block(f).unwrap();
        let mut b = vec![0u8; BLK];
        fs.into_device().read_block(at, &mut b).unwrap();
        assert!(b.windows(8).any(|w| w == b"UNAFSMT1"), "bit {bit}: not laid down whole");
    }
}

/// REPORT-5, 8: a file its folder lost, its name taken and `found-<n>` too.
#[test]
fn a_lost_file_always_finds_a_name() {
    let (mut fs, r) = vol(16);
    let (a, b) = (fs.create_file(r, "a".into()).unwrap(), fs.create_file(r, "b".into()).unwrap());
    for n in [format!("found-{b}"), format!("found-{b}-2")] {
        fs.create_file(r, n).unwrap();
    }
    let at = contents(&mut fs, r);
    // The entry of b becomes a second one of a under b's name.
    let bad = with(&fs.into_device(), at, |x| {
        let k = x.windows(8).position(|w| w == b.to_le_bytes()).unwrap();
        x[k..k + 8].copy_from_slice(&a.to_le_bytes());
    });
    let mut fs = UnaFS::mount(bad.clone()).unwrap();
    assert!(!fs.fsck(false).unwrap().is_clean());
    fs.fsck(true).unwrap();
    assert_eq!((fs.resolve_path("/a").unwrap(), fs.resolve_path("/b").unwrap()), (a, b), "it says which name was its own");
    // And its own word for its name is damaged as well: that name is a's.
    let at = UnaFS::mount(bad.clone()).unwrap().inode_block(b).unwrap();
    let bad = with(&bad, at, |x| {
        let k = x.windows(8).position(|w| w == b"UNAFSMT1").unwrap();
        assert_eq!(x[k + 42], b'b');
        x[k + 42] = b'a';
    });
    let mut fs = UnaFS::mount(bad).unwrap();
    assert!(fs.fsck(true).unwrap().repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
    assert_eq!((fs.resolve_path("/a").unwrap(), fs.resolve_path(&format!("/found-{b}-3")).unwrap()), (a, b));
}

/// REPORT-6, 2: the times trailer that a build of today writes behind the last part of an inode with fine times, whole. Such a
/// volume is sound, whether this crate reads the trailer or passes it over.
#[test]
fn a_whole_times_trailer_is_no_damage() {
    let (mut fs, r) = vol(16);
    let home = fs.mkdir(r, "home".into()).unwrap();
    let f = fs.create_file(home, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 5000]).unwrap();
    let at = [r, home, f].map(|i| fs.inode_block(i).unwrap());
    let mut d = fs.into_device();
    for at in at {
        d = with(&d, at, |b| {
            // Without fine times the last part is the name; a trailer this crate has written there already is laid over.
            let end = b.windows(8).position(|w| w == b"UNAFSNS1").unwrap_or_else(|| b.iter().rposition(|x| *x != 0).unwrap() + 1);
            b[end..end + 8].copy_from_slice(b"UNAFSNS1");
            for (k, v) in [24u32, 123_456_789, 999_999_999, 1].iter().enumerate() {
                b[end + 8 + 4 * k..end + 12 + 4 * k].copy_from_slice(&v.to_le_bytes());
            }
        });
    }
    let mut fs = UnaFS::mount(d).unwrap();
    let (rep, free) = (fs.fsck(false).unwrap(), fs.free_blocks());
    assert!(rep.is_clean() && rep.stray_inodes.is_empty(), "{rep:?}");
    fs.fsck(true).unwrap();
    assert_eq!(fs.free_blocks(), free);
    assert_eq!(fs.read_data(f, 0, 5000).unwrap(), [5; 5000]);
}

/// A name found in the readable part of a damaged folder is for copying the file out. While the folder is damaged nothing is made,
/// renamed or deleted in it, nothing is written into it, and not one byte of the volume changes.
#[test]
fn a_damaged_folder_is_only_read() {
    let (mut fs, r) = vol(16);
    let (home, other) = (fs.mkdir(r, "home".into()).unwrap(), fs.mkdir(r, "other".into()).unwrap());
    let out = fs.create_file(other, "out".into()).unwrap();
    let ids: Vec<u64> = (0..60).map(|k| fs.create_file(home, format!("file {k}")).unwrap()).collect();
    fs.write_data(ids[0], 0, &[7; 5000]).unwrap();
    let sub = fs.mkdir(home, "sub".into()).unwrap();
    let (list, rec) = (contents(&mut fs, home), fs.inode_block(home).unwrap());
    let d = fs.into_device();
    let count = with(&d, list, |b| b[0] -= 1);
    let zeros = with(&d, list, |b| b[..512].fill(0));
    let size = with(&d, rec, |b| b[12..20].fill(0)); // id 8, kind 4, then the size
    for (what, bad) in [("count", count), ("zeros", zeros), ("size 0", size)] {
        let mut fs = UnaFS::mount(bad).unwrap();
        if what == "count" {
            assert_eq!(fs.resolve_path("/home/file 0").unwrap(), ids[0]);
            assert_eq!(fs.read_data(ids[0], 0, 5000).unwrap(), [7; 5000]);
        }
        let (free, generation) = (fs.free_blocks(), fs.root_generation());
        let mut tries: Vec<(&str, bool)> = Vec::new();
        tries.push(("create", fs.create_file(home, "new".into()).is_ok()));
        tries.push(("mkdir", fs.mkdir(home, "new".into()).is_ok()));
        tries.push(("save in one step", matches!(fs.replace_fresh(home, "file 0", &Default::default(), b"x"), Replaced::Landed(_))));
        tries.push(("rename inside", fs.rename(home, "file 0", home, "x").is_ok()));
        tries.push(("rename out", fs.rename(home, "file 0", other, "x").is_ok()));
        tries.push(("rename in", fs.rename(other, "out", home, "x").is_ok()));
        tries.push(("rename over", matches!(fs.rename_over(other, "out", home, "file 0", true, &[]), Replaced::Landed(_))));
        tries.push(("unlink", fs.unlink(home, "file 0").is_ok()));
        tries.push(("rmdir in it", fs.rmdir(home, "sub").is_ok()));
        tries.push(("rmdir of it", fs.rmdir(r, "home").is_ok()));
        tries.push(("write", fs.write_data(home, 0, b"x").is_ok()));
        tries.push(("truncate", fs.truncate_data(home, 0).is_ok()));
        tries.push(("replace", matches!(fs.replace_data(home, b"x", false), Replaced::Landed(_))));
        let went: Vec<_> = tries.iter().filter(|t| t.1).map(|t| t.0).collect();
        assert!(went.is_empty(), "{what}: not refused: {went:?}");
        assert_eq!((fs.free_blocks(), fs.root_generation()), (free, generation), "{what}: something was written");
        assert!(fs.inode_block(out).is_some() && fs.inode_block(sub).is_some());
    }
}

/// A folder /home of 90 files and 2 folders, its list's bytes on the disk, and every name with its number.
fn crowded() -> (MemDevice, u64, Vec<u64>, usize, Vec<(String, u64)>) {
    let (mut fs, r) = vol(16);
    let home = fs.mkdir(r, "home".into()).unwrap();
    let mut names: Vec<(String, u64)> = (0..90).map(|k| {
        let f = fs.create_file(home, format!("file {k}")).unwrap();
        fs.write_data(f, 0, &f.to_le_bytes()).unwrap();
        (format!("file {k}"), f)
    }).collect();
    for n in ["sub", "tub"] {
        names.push((n.into(), fs.mkdir(home, n.into()).unwrap()));
    }
    let i = fs.read_inode(home).unwrap();
    let at = i.chunks.iter().flat_map(|e| (0..e.length.div_ceil(4096)).map(|k| e.physical_block + k)).collect();
    (fs.into_device(), home, at, i.size as usize, names)
}
/// Every name leads to its file and the file has its contents.
fn all_there(fs: &mut Fs, names: &[(String, u64)]) -> bool {
    names.iter().all(|(n, id)| fs.resolve_path(&format!("/home/{n}")).is_ok_and(|i| i == *id) && (n.ends_with("ub") || fs.read_data(*id, 0, 8).unwrap() == id.to_le_bytes()))
}

/// REPORT-8: every bit of the list flipped once. Where the list is still taken as whole and a name has another number: not clean, no
/// verb acts through that name and nothing changes; the repair gives every file its name back, with no word from a person.
#[test]
fn the_number_of_an_entry_is_not_believed() {
    let (d, home, at, size, names) = crowded();
    let (mut astray, mut wrong) = (0, Vec::new());
    for bit in 0..size * 8 {
        let bad = with(&d, at[bit / 8 / BLK], |b| b[bit / 8 % BLK] ^= 1 << (bit % 8));
        let mut fs = UnaFS::mount(bad).unwrap();
        let Ok(list) = fs.ls(home) else { continue };
        let Some((name, id)) = names.iter().find(|(n, id)| list.iter().any(|e| e.name == *n && e.inode_id != *id)) else { continue };
        astray += 1;
        let mut faults = Vec::new();
        let (free, generation) = (fs.free_blocks(), fs.root_generation());
        faults.push(("clean", fs.fsck(false).unwrap().is_clean()));
        // Two of one name, the right one first: that one is found and acted on, and only the check and the repair speak.
        let first = list.iter().find(|e| e.name == *name).unwrap().inode_id == *id;
        if first {
            faults.push(("not found", fs.resolve_path(&format!("/home/{name}")).unwrap() != *id));
        } else {
            faults.push(("found", fs.resolve_path(&format!("/home/{name}")).is_ok()));
            faults.push(("unlink", fs.unlink(home, name).is_ok()));
            faults.push(("rmdir", fs.rmdir(home, name).is_ok()));
            faults.push(("rename", fs.rename(home, name, home, "x").is_ok()));
            faults.push(("rename over", matches!(fs.rename_over(home, if name == "file 1" { "file 2" } else { "file 1" }, home, name, false, &[]), Replaced::Landed(_))));
            faults.push(("save", matches!(fs.replace_fresh(home, name, &Default::default(), b"x"), Replaced::Landed(_))));
        }
        faults.push(("changed", (free, generation) != (fs.free_blocks(), fs.root_generation())));
        if faults.iter().all(|f| !f.1) && astray % 9 == 0 { // the repair of every ninth: each reads 92 files twice
            let rep = fs.fsck(true).unwrap();
            faults.push(("held", !rep.repaired));
            faults.push(("not mended", !fs.fsck(false).unwrap().is_clean() || !all_there(&mut fs, &names)));
        }
        if faults.iter().any(|f| f.1) {
            wrong.push((bit, name.clone(), *id, faults.iter().filter(|f| f.1).map(|f| f.0).collect::<Vec<_>>()));
        }
    }
    println!("{astray} of {} flips lead a name astray", size * 8);
    assert!(astray > 500 && wrong.is_empty(), "{} of {astray}, first {:?}", wrong.len(), &wrong[..wrong.len().min(4)]);
}

/// The disk with the entry `name` of /home saying `number`.
fn renumbered(d: &MemDevice, at: &[u64], name: &str, number: u64) -> MemDevice {
    let mut d = d.clone();
    for at in at {
        d = with(&d, *at, |b| {
            if let Some(k) = b.windows(name.len() + 8).position(|w| w[..8] == (name.len() as u64).to_le_bytes() && &w[8..] == name.as_bytes()) {
                b[k + 8 + name.len()..][..8].copy_from_slice(&number.to_le_bytes());
            }
        });
    }
    d
}

/// A name whose number reads 1, 2, 3, 4, its own folder or another folder: deleting it is refused and nothing is lost.
#[test]
fn a_delete_never_reaches_the_volumes_own() {
    let (d, home, at, _, names) = crowded();
    let sub = names[90].1;
    for number in [1, 2, 3, 4, home, sub] {
        let mut fs = UnaFS::mount(renumbered(&d, &at, "file 7", number)).unwrap();
        assert!(fs.unlink(home, "file 7").is_err(), "{number}: deleted");
        let mut fs = UnaFS::mount(fs.into_device()).unwrap_or_else(|e| panic!("{number}: {e}"));
        assert!(!fs.fsck(false).unwrap().is_clean(), "{number}");
        assert!(fs.fsck(true).unwrap().repaired, "{number}");
        assert!(fs.fsck(false).unwrap().is_clean() && all_there(&mut fs, &names), "{number}");
    }
}

/// `--forget` of such a name takes the name, never the inode it leads to.
#[test]
fn forget_of_a_wrong_name_takes_the_name_only() {
    let (d, home, at, _, names) = crowded();
    for number in [1, 4, names[20].1, names[90].1] {
        let mut fs = UnaFS::mount(renumbered(&d, &at, "file 7", number)).unwrap();
        let rep = fs.repair_with(&Ways { forget: vec![(home, "file 7".into())], ..Ways::default() });
        assert!(rep.is_ok_and(|r| r.repaired), "{number}");
        let mut fs = UnaFS::mount(fs.into_device()).unwrap();
        assert!(fs.fsck(false).unwrap().is_clean() && all_there(&mut fs, &names), "{number}");
    }
}

/// Before version 6 no inode says its place: two names of one file are named, and a person takes one away. And a folder made anew
/// there gives no name twice (REPORT-8, 5.1).
#[test]
fn an_old_volume_with_a_wrong_number() {
    let mut fs = UnaFS::format_with_version(MemDevice::new(), 16, 5).unwrap();
    let r = fs.superblock().root_inode;
    let home = fs.mkdir(r, "home".into()).unwrap();
    let ids = ["a", "b", "c"].map(|n| fs.create_file(home, n.into()).unwrap());
    fs.write_data(ids[1], 0, b"bee").unwrap();
    fs.create_file(home, format!("found-{}", ids[0])).unwrap();
    let at = contents(&mut fs, home);
    let mut fs = UnaFS::mount(renumbered(&fs.into_device(), &[at], "a", ids[1])).unwrap();
    assert!(!fs.fsck(false).unwrap().is_clean(), "two names of one inode");
    assert!(fs.repair_with(&Ways { forget: vec![(home, "a".into())], ..Ways::default() }).unwrap().repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
    assert_eq!(fs.read_data(ids[1], 0, 3).unwrap(), b"bee");
    // The file that was called "a" has no name now. The list of the folder is lost as well: it is made anew.
    let at = contents(&mut fs, home);
    let mut fs = UnaFS::mount(with(&fs.into_device(), at, |b| b[0] ^= 1)).unwrap();
    assert!(fs.repair_with(&accept(&[home])).unwrap().repaired);
    let list = fs.ls(home).unwrap();
    let names: std::collections::BTreeSet<_> = list.iter().map(|e| &e.name).collect();
    assert_eq!((list.len(), names.len()), (4, 4), "{names:?}");
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// REPORT-8, 5.2: a torn inode that a snapshot holds too: the volume is clean again once a person gives the snapshot up.
#[test]
fn a_torn_inode_in_a_snapshot_goes_with_it() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 5000]).unwrap();
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    let at = fs.inode_block(f).unwrap();
    let bad = with(&fs.into_device(), at, |b| {
        let k = b.windows(8).position(|w| w == b"UNAFSMT1").unwrap();
        b[k] ^= 1;
    });
    let mut fs = UnaFS::mount(bad).unwrap();
    assert!(fs.fsck(true).unwrap().repaired);
    assert_eq!(fs.fsck(false).unwrap().torn_snapshots, [g]);
    assert!(fs.repair_with(&Ways { forget_snapshots: vec![g], ..Ways::default() }).unwrap().repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
    assert_eq!(fs.read_data(f, 0, 5000).unwrap(), [5; 5000]);
}

/// A cut inside the deletion of a snapshot leaves its blocks on the queue, and nothing is damaged by that: clean. A repair leaves them to
/// the queue, or the next mount would give them back a second time, under files made since.
#[test]
fn a_waiting_queue_is_no_damage_and_a_repair_leaves_it_alone() {
    for v in 3..=7 {
        for repair in [false, true] {
            let mut fs = UnaFS::format_with_version(MemDevice::new(), 16, v).unwrap();
            let r = fs.superblock().root_inode;
            let ids: Vec<u64> = (0..8u8).map(|k| {
                let f = fs.create_file(r, format!("f{k}")).unwrap();
                fs.write_data(f, 0, &[k; 20000]).unwrap();
                f
            }).collect();
            let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
            for (k, f) in ids.iter().enumerate().skip(4) {
                fs.write_data(*f, 0, &[k as u8 + 100; 20000]).unwrap();
            }
            fs.snapshot_drop_enqueue(g).unwrap(); // the power goes here
            assert!(!fs.reclaim_queue().unwrap().is_empty());
            let mut view = UnaFS::mount_view(fs.device().clone()).unwrap();
            let rep = view.fsck(false).unwrap();
            assert!(rep.is_clean(), "v{v}: the view: {:?}", rep.why());
            let rep = fs.fsck(false).unwrap();
            assert!(rep.is_clean(), "v{v}: {:?}", rep.why());
            if repair {
                assert_eq!(fs.fsck(true).unwrap().reclaimed_blocks, 0, "v{v}");
            }
            let mut fs = UnaFS::mount(fs.into_device()).unwrap();
            assert!(fs.reclaim_queue().unwrap().is_empty(), "v{v}: the mount does the work");
            assert!(fs.fsck(false).unwrap().is_clean(), "v{v} repair {repair}: after the next mount");
            // New files take nothing of the old ones.
            for k in 0..40u8 {
                let f = fs.create_file(r, format!("n{k}")).unwrap();
                fs.write_data(f, 0, &[200; 20000]).unwrap();
            }
            for (k, f) in ids.iter().enumerate() {
                assert_eq!(fs.read_data(*f, 0, 20000).unwrap(), [if k < 4 { k } else { k + 100 } as u8; 20000], "v{v} repair {repair}: file {k}");
            }
            assert!(fs.fsck(false).unwrap().is_clean());
        }
    }
}

/// QUEUECHECK (SR10912): the blocks on the disk that hold `pat`.
fn holding(d: &mut MemDevice, pat: &[u8]) -> Vec<(u64, usize)> {
    let mut b = vec![0u8; BLK];
    (2..d.block_count()).filter_map(|n| {
        d.read_block(n, &mut b).unwrap();
        b.windows(pat.len()).position(|w| w == pat).map(|at| (n, at))
    }).collect()
}
/// Eight files; a snapshot; four of them written anew after it.
fn eight(mb: u64) -> (Fs, u64, Vec<u64>, u64) {
    let (mut fs, r) = vol(mb);
    let ids: Vec<u64> = (0..8u8).map(|k| {
        let f = fs.create_file(r, format!("f{k}")).unwrap();
        fs.write_data(f, 0, &[k; 20000]).unwrap();
        f
    }).collect();
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    for (k, f) in ids.iter().enumerate().skip(4) {
        fs.write_data(*f, 0, &[k as u8 + 100; 20000]).unwrap();
    }
    (fs, r, ids, g)
}
/// New files over whatever is free; then: are the eight still themselves?
fn whole_after_new_files(fs: &mut Fs, r: u64, ids: &[u64]) -> bool {
    for k in 0..12u8 {
        let Ok(f) = fs.create_file(r, format!("n{k}")) else { break };
        if fs.write_data(f, 0, &[200; 200_000]).is_err() { break }
    }
    ids.iter().enumerate().all(|(k, f)| fs.read_data(*f, 0, 20000).is_ok_and(|d| d == [if k < 4 { k } else { k + 100 } as u8; 20000]))
}

/// REPORT-3, 6 (A5): one flipped bit in a waiting queue names a live block; the mount's drain gave it back.
#[test]
fn a_flipped_queue_frees_no_live_block_at_the_mount() {
    let (mut fs, r, ids, g) = eight(4);
    fs.snapshot_drop_enqueue(g).unwrap(); // the power goes here
    let queued = fs.reclaim_queue().unwrap()[0].blocks.clone();
    let pat: Vec<u8> = queued[..4].iter().flat_map(|b| b.to_le_bytes()).collect();
    let mut d = fs.into_device();
    let at = holding(&mut d, &pat);
    assert_eq!(at.len(), 1);
    let (n, from) = at[0];
    let (mut lost, mut held, mut mended) = (vec![], 0, 0);
    for bit in (0..queued.len()).flat_map(|k| (0..10).map(move |b| k * 64 + b)) {
        let bad = with(&d, n, |b| b[from + bit / 8] ^= 1 << (bit % 8));
        let mut fs = UnaFS::mount(bad.clone()).expect("a queue never refuses the mount");
        let waits = !fs.reclaim_queue().unwrap().is_empty();
        held += waits as u32;
        if !whole_after_new_files(&mut fs, r, &ids) {
            lost.push(bit);
        }
        if waits && bit % 64 < 4 {
            // The way out: the check names what the queue points at, a person takes it as it reads, the next mount drains.
            let mut fs = UnaFS::mount(bad).unwrap();
            let rep = fs.fsck(false).unwrap();
            assert!(rep.waiting_blocks != 0);
            let ways = Ways { accept: rep.damaged_inodes.clone(), ..Ways::default() };
            if rep.damaged_snapshots.is_empty() && fs.repair_with(&ways).is_ok_and(|r| r.repaired) {
                let mut fs = UnaFS::mount(fs.into_device()).unwrap();
                assert!(fs.reclaim_queue().unwrap().is_empty(), "bit {bit}: drained after the repair");
                let rep = fs.fsck(false).unwrap();
                assert!(rep.is_clean(), "bit {bit}: {:?}", rep.why());
                assert!(whole_after_new_files(&mut fs, r, &ids), "bit {bit}: after the repair");
                mended += 1;
            } else {
                panic!("bit {bit}: no way out: {:?}", rep.why());
            }
        }
    }
    println!("{} flips: {held} held back, {mended} mended, {} lost a live block", queued.len() * 10, lost.len());
    assert!(lost.is_empty(), "{} flips lost a live block, the first {:?}", lost.len(), lost.first());
    assert!(held > 0 && mended > 0);
}

/// The same for the pointer in a snapshot's inode, before the snapshot is dropped.
#[test]
fn a_flipped_snapshot_inode_frees_no_live_block_at_the_drop() {
    let (mut fs, r, ids, g) = eight(4);
    // The snapshot's own inode of file 5: in what the drop would free, and in no live record.
    let old = {
        let mut c = UnaFS::mount(fs.device().clone()).unwrap();
        c.snapshot_drop_enqueue(g).unwrap();
        c.reclaim_queue().unwrap()[0].blocks.clone()
    };
    let mut d = fs.device().clone();
    let live = contents(&mut fs, ids[5]);
    let first = { let mut b = vec![0u8; BLK]; *old.iter().find(|n| { d.read_block(**n, &mut b).unwrap(); **n != live && b[..200] == [5u8; 200] }).unwrap() };
    let at: Vec<_> = holding(&mut d, &first.to_le_bytes()).into_iter().filter(|h| old.contains(&h.0)).collect();
    assert_eq!(at.len(), 1, "{at:?}");
    let (mut lost, mut held) = (vec![], 0);
    for bit in 0..10 {
        let mut fs = UnaFS::mount(with(&d, at[0].0, |b| b[at[0].1 + bit / 8] ^= 1 << (bit % 8))).unwrap();
        if fs.snapshot_drop(g).is_err() {
            continue;
        }
        held += !fs.reclaim_queue().unwrap().is_empty() as u32;
        if !whole_after_new_files(&mut fs, r, &ids) {
            lost.push(bit);
        }
    }
    println!("drop: {held} of 10 held back, {} lost a live block", lost.len());
    assert!(lost.is_empty(), "bits {lost:?} lost a live block");
}
