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

//! FSCKFREE (SR10912), the ways out: what is only stray is written over, and no damage leaves a volume that nothing can mend.

use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::fsck::Ways;
use unafs::{AttributeValue as A, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
type Fs = UnaFS<MemDevice>;

fn vol(mb: u64) -> (Fs, u64) {
    let fs = UnaFS::format(MemDevice::new(), mb).unwrap();
    let r = fs.superblock().root_inode;
    (fs, r)
}
/// The volume with some bytes of block `at` changed.
fn with(base: &MemDevice, at: u64, change: impl FnOnce(&mut [u8])) -> MemDevice {
    let mut d = base.clone();
    let mut b = vec![0u8; BLK];
    d.read_block(at, &mut b).unwrap();
    change(&mut b);
    d.write_block(at, &b).unwrap();
    d
}

/// A volume with a folder "home" that has an attribute stored apart, and files in it and in the root.
fn lived_in() -> (MemDevice, u64, Vec<(u64, u64)>) {
    let (mut fs, r) = vol(16);
    let home = fs.mkdir(r, "home".into()).unwrap();
    fs.set_attribute(home, "owner".into(), A::String("user:una#1".into())).unwrap();
    fs.set_attribute(home, "large".into(), A::Blob(vec![9; 2 * BLK])).unwrap();
    for (d, n) in [(r, "a"), (home, "b")] {
        let f = fs.create_file(d, n.into()).unwrap();
        fs.write_data(f, 0, &[5; 5000]).unwrap();
    }
    assert!(fs.fsck(false).unwrap().is_clean());
    let at = [1, 2, 3, 4, home].map(|id| (id, fs.inode_block(id).unwrap())).to_vec();
    (fs.into_device(), home, at)
}

/// One flipped bit in the zeros after the record of the root, of a system inode, of /home: the volume says so, stays in use, and
/// the first change or the repair mends it.
#[test]
fn a_stray_bit_in_a_folder_or_a_system_inode_is_written_over() {
    let (d, home, all) = lived_in();
    for (id, at) in all {
        for bytes in [&[(BLK - 1, 0x10u8)][..], &[(BLK - 9, 0x41), (BLK - 700, 0xff), (BLK - 701, 1)]] {
            let bad = with(&d, at, |b| bytes.iter().for_each(|(i, v)| b[*i] = *v));
            let mut fs = UnaFS::mount(bad.clone()).unwrap_or_else(|e| panic!("inode {id} {bytes:?}: mount: {e}"));
            let rep = fs.fsck(false).unwrap();
            assert_eq!((rep.is_clean(), rep.stray_inodes), (true, vec![id]), "inode {id}: no fault, and named");
            for dir in [1, home] {
                let f = fs.create_file(dir, "new".into()).unwrap_or_else(|e| panic!("inode {id} {bytes:?}: create: {e}"));
                fs.set_attribute(f, "una:x".into(), A::Int(1)).unwrap();
                fs.rename(dir, "new", dir, "newer").unwrap();
                fs.unlink(dir, "newer").unwrap();
            }
            let mut fs = UnaFS::mount(bad).unwrap();
            let free = fs.free_blocks();
            fs.fsck(true).unwrap();
            let after = fs.fsck(false).unwrap();
            assert!(after.is_clean() && after.stray_inodes.is_empty(), "inode {id} {bytes:?}: not mended: {after:?}");
            assert_eq!(fs.free_blocks(), free);
            assert_eq!(fs.get_attribute(home, "large").unwrap(), Some(A::Blob(vec![9; 2 * BLK])));
        }
    }
}

/// The same bit in a file's inode: the file can be written, or repaired.
#[test]
fn a_stray_bit_in_a_file_is_written_over() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 5000]).unwrap();
    let at = fs.inode_block(f).unwrap();
    let bad = with(&fs.into_device(), at, |b| b[BLK - 1] = 1);
    let mut fs = UnaFS::mount(bad.clone()).unwrap();
    assert_eq!(fs.fsck(false).unwrap().stray_inodes, [f]);
    fs.write_data(f, 5000, b"more").unwrap();
    assert!(fs.fsck(false).unwrap().stray_inodes.is_empty());
    let mut fs = UnaFS::mount(bad).unwrap();
    fs.fsck(true).unwrap();
    assert!(fs.fsck(false).unwrap().stray_inodes.is_empty());
    assert_eq!(fs.read_data(f, 0, 5000).unwrap(), [5; 5000]);
}

/// Every bit of the record of those inode blocks, and one in 97 of the zeros behind it: where the record can be read, the folders can be changed; no repair frees a block.
#[test]
fn no_flip_of_a_folder_or_a_system_inode_shuts_the_volume() {
    let (d, home, all) = lived_in();
    for (id, at) in all {
        let (mut shut, mut freed, mut passed, mut dead) = (vec![], vec![], vec![], 0);
        let mut b = vec![0u8; BLK];
        d.clone().read_block(at, &mut b).unwrap();
        let end = b.iter().rposition(|b| *b != 0).unwrap() + 64;
        for bit in (0..BLK * 8).filter(|b| *b < end * 8 || b % 97 == 0) {
            let bad = with(&d, at, |b| b[bit / 8] ^= 1 << (bit % 8));
            let Ok(mut fs) = UnaFS::mount(bad.clone()) else { dead += 1; continue };
            if fs.read_inode(id).is_err() || fs.ls(1).is_err() || fs.ls(home).is_err() {
                dead += 1;
                continue;
            }
            if fs.fsck(false).is_ok_and(|r| r.is_clean()) {
                passed.push(bit);
            }
            let free = fs.free_blocks();
            let _ = fs.fsck(true);
            if fs.free_blocks() > free {
                freed.push(bit);
            }
            let mut fs = UnaFS::mount(bad).unwrap();
            if let Err(e) = fs.create_file(home, "new".into()).and_then(|_| fs.create_file(1, "new".into())) {
                shut.push((bit, e.to_string()));
            }
        }
        println!("inode {id}: record not readable {dead}, clean says fsck {}: {:?}", passed.len(), ranges(&passed));
        println!("inode {id}: no change possible {}: {:?}", shut.len(), &shut[..shut.len().min(4)]);
        assert!(freed.is_empty(), "inode {id}: freed by {freed:?}");
        // Where the record itself is garbled (a folder's rows, the count of its pieces) a write would lose something, and is refused.
        // Then a person can accept what can be read, and the folder is in use again.
        let refused: Vec<usize> = shut.iter().filter(|s| s.1.contains("not rewritten")).map(|s| s.0).collect();
        println!("inode {id}: refused {:?}", ranges(&refused));
        assert!(refused.len() <= 32, "inode {id}: {}", refused.len());
        for bit in refused {
            let mut fs = UnaFS::mount(with(&d, at, |b| b[bit / 8] ^= 1 << (bit % 8))).unwrap();
            let rep = fs.repair_with(&Ways { accept: vec![id], ..Ways::default() }).unwrap_or_else(|e| panic!("inode {id} bit {bit}: {e}"));
            fs.create_file(if id == home { home } else { 1 }, "new".into()).unwrap_or_else(|e| panic!("inode {id} bit {bit}: after: {e} {rep:?}"));
            let (again, after) = (fs.fsck(true).unwrap(), fs.fsck(false).unwrap());
            assert!(again.repaired && after.is_clean(), "inode {id} bit {bit}: {:?}\n{again:?}\n{after:?}", fs.read_inode(id).unwrap());
        }
    }
}

/// The bytes the bits lie in, as runs.
fn ranges(bits: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for b in bits.iter().map(|b| b / 8) {
        match out.last_mut() {
            Some(l) if b <= l.1 + 1 => l.1 = b,
            _ => out.push((b, b)),
        }
    }
    out
}

/// The rest of the review: no snapshot over an inode not read whole (M3), a folder's own row in doubt is no answer "none" (L6),
/// and a name holds no NUL, which would read as damage (L7).
#[test]
fn small_ways_to_lose_something_are_shut() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "f".into()).unwrap();
    for name in ["a\0b", "\0"] {
        assert!(fs.create_file(r, name.into()).is_err() && fs.mkdir(r, name.into()).is_err() && fs.rename(r, "f", r, name).is_err());
        let one = unafs::fs::BatchFile { name: name.into(), attributes: Default::default(), data: vec![] };
        assert!(fs.create_files_batch(r, vec![one]).is_err());
    }
    assert_eq!((fs.ls(r).unwrap().len(), fs.get_attribute(f, "owner").unwrap()), (1, None));
    let at = fs.inode_block(f).unwrap();
    let mut fs = UnaFS::mount(with(&fs.into_device(), at, |b| b[3000..3100].fill(7))).unwrap();
    let free = fs.free_blocks();
    assert!(fs.snapshot_create("s".into(), "k".into(), 1).is_err());
    assert_eq!((fs.snapshot_index().unwrap().len(), fs.free_blocks()), (0, free));
    assert!(fs.get_attribute(f, "owner").is_err() && fs.get_attribute(f, "grants:x").is_err());
    assert_eq!(fs.get_attribute(f, "note").unwrap(), None);
}

/// A file with a hole beside blocks that nobody owns: the repair holds and names it, and goes on when a person accepts the hole.
#[test]
fn a_hole_beside_a_leak_is_for_a_person() {
    let (mut fs, r) = vol(16);
    let sparse = fs.create_file(r, "sparse".into()).unwrap();
    fs.write_data(sparse, 9 * BLOCK_SIZE, &[1; 100]).unwrap();
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 9000]).unwrap();
    let at = fs.inode_block(f).unwrap();
    let mut fs = UnaFS::mount(with(&fs.into_device(), at, |b| b[9] ^= 0x80)).unwrap();
    assert_eq!(fs.fsck(false).unwrap().damaged_inodes, vec![sparse, f]);
    let generation = fs.root_generation();
    assert!(!fs.repair_with(&Ways::default()).unwrap().repaired && fs.root_generation() == generation, "in doubt nothing is written");
    let forget = vec![(r, "f".to_string())];
    let rep = fs.repair_with(&Ways { forget, ..Ways::default() }).unwrap();
    assert_eq!((rep.repaired, rep.damaged_inodes, rep.gapped_inodes), (false, vec![sparse], vec![sparse]));
    let rep = fs.repair_with(&Ways { accept: vec![sparse], ..Ways::default() }).unwrap();
    assert!(rep.repaired && rep.reclaimed_blocks >= 4, "{rep:?}");
    assert!(fs.fsck(false).unwrap().is_clean());
    assert_eq!(fs.read_data(sparse, 9 * BLOCK_SIZE, 100).unwrap(), [1; 100]);
}

/// Two files on one block (review M2), and a snapshot that names a live file's block: taking away the wrong one frees nothing of
/// the other's, where a plain delete does.
#[test]
fn a_block_of_two_owners_is_never_freed_by_forgetting_one() {
    let (mut fs, r) = vol(16);
    let (a, b) = (fs.create_file(r, "a".into()).unwrap(), fs.create_file(r, "b".into()).unwrap());
    fs.write_data(a, 0, &[1; 4096]).unwrap();
    fs.write_data(b, 0, &[2; 4096]).unwrap();
    let block = |fs: &mut Fs, f| fs.read_inode(f).unwrap().chunks[0].physical_block;
    let (of_a, of_b, at) = (block(&mut fs, a), block(&mut fs, b), fs.inode_block(b).unwrap());
    let mut d = fs.into_device();
    d = with(&d, at, |x| {
        let k = x.windows(8).position(|w| w == of_b.to_le_bytes()).unwrap();
        x[k..k + 8].copy_from_slice(&of_a.to_le_bytes());
    });
    let mut fs = UnaFS::mount(d).unwrap();
    let rep = fs.fsck(true).unwrap();
    assert_eq!((rep.repaired, rep.damaged_inodes, rep.shared_blocks), (false, vec![a, b], vec![(of_a, a, b)]));
    let rep = fs.repair_with(&Ways { forget: vec![(r, "b".into())], ..Ways::default() }).unwrap();
    assert!(rep.repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
    let c = fs.create_file(r, "c".into()).unwrap();
    fs.write_data(c, 0, &[3; 40 * 4096]).unwrap();
    assert_eq!(fs.read_data(a, 0, 4096).unwrap(), [1; 4096]);
}

/// REPORT-3, R11: the attribute file that keeps the access rows of a FAT file whose name has 86 Chinese characters (258 bytes). The
/// name is stored apart; it is read there and is no doubt. `native_acl_row_of` (kernel) asks in this order.
#[test]
fn a_long_name_stored_apart_is_read_there() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "acl-1f-40".into()).unwrap();
    let name = "\u{6587}".repeat(86);
    fs.set_attribute(f, "owner".into(), A::String("user:una#1".into())).unwrap();
    fs.set_attribute(f, "name".into(), A::String(name.clone())).unwrap();
    let ino = fs.read_inode(f).unwrap();
    assert!(!ino.unread && ino.row("owner").unwrap().is_some());
    assert!(ino.row("name").is_err(), "the row alone does not have it");
    assert_eq!(fs.get_attribute(f, "name").unwrap(), Some(A::String(name)));
}
