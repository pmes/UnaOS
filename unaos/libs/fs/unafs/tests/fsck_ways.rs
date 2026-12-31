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
            assert!(!fs.fsck(false).unwrap().is_clean(), "inode {id}: nothing said");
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
            assert!(after.is_clean(), "inode {id} {bytes:?}: not mended: {after:?}");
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
    assert!(!fs.fsck(false).unwrap().is_clean());
    fs.write_data(f, 5000, b"more").unwrap();
    assert!(fs.fsck(false).unwrap().is_clean());
    let mut fs = UnaFS::mount(bad).unwrap();
    fs.fsck(true).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean());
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
        let refused: Vec<usize> = shut.iter().filter(|s| s.1.contains("not rewritten")).map(|s| s.0).collect();
        // Left: in a folder with rows, the lengths and counts of the rows themselves. Its owner row, or the blocks of the row
        // stored apart, would be dropped by a write.
        assert!(refused.len() <= if id == home { 7 } else { 0 }, "inode {id}: shut by the refusal: {} {:?}", refused.len(), ranges(&refused));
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
