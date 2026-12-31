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

//! FSCKFREE (SR10912): a repair never frees a block on the word of a record it could not read whole. The first test is probe
//! P10 of the cold reader (docs/dev/evidence/cloud-read/advcures on `exec-rmbp-advcures`), asserting what is right.

use unafs::inode::INODE_META_MAGIC;
use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::{AttributeValue as A, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
type Fs = UnaFS<MemDevice>;

fn vol(mb: u64) -> (Fs, u64) {
    let fs = UnaFS::format(MemDevice::new(), mb).unwrap();
    let r = fs.superblock().root_inode;
    (fs, r)
}
fn pieces(fs: &mut Fs, dir: u64, name: &str, n: u64) -> u64 {
    let f = fs.create_file(dir, name.into()).unwrap();
    for k in 0..n {
        fs.write_data(f, k * 3 * BLOCK_SIZE, &[7; 16]).unwrap();
    }
    f
}
fn raw(d: &mut MemDevice, b: u64) -> Vec<u8> {
    let mut v = vec![0u8; BLK];
    d.read_block(b, &mut v).unwrap();
    v
}
fn meta_at(b: &[u8]) -> usize {
    b.windows(8).position(|w| w == INODE_META_MAGIC.to_le_bytes()).unwrap()
}
/// The volume with one bit of block `at` flipped.
fn flipped(base: &MemDevice, at: u64, bit: usize) -> MemDevice {
    let mut d = base.clone();
    let mut b = raw(&mut d, at);
    b[bit / 8] ^= 1 << (bit % 8);
    d.write_block(at, &b).unwrap();
    d
}

/// P10: a file of 400 pieces, one bit of the length of its name. The repair freed 279 blocks of it and said "clean".
#[test]
fn a_bad_name_length_frees_nothing() {
    let (mut fs, r) = vol(64);
    let f = pieces(&mut fs, r, "precious", 400);
    let last = 399 * 3 * BLOCK_SIZE;
    let at = fs.inode_block(f).unwrap();
    let mut d = fs.into_device();
    let good = raw(&mut d, at);
    let len = meta_at(&good) + 40;
    let mut fs = UnaFS::mount(flipped(&d, at, len * 8 + 3)).unwrap();
    let free = fs.free_blocks();
    let dry = fs.fsck(false).unwrap();
    assert_eq!((dry.damaged_inodes.clone(), dry.leaked_blocks.len(), dry.is_clean()), (vec![f], 0, false));
    assert!(dry.held_blocks.len() >= 279, "{}", dry.held_blocks.len());
    let gen0 = fs.root_generation();
    for _ in 0..2 {
        let rep = fs.fsck(true).unwrap();
        assert_eq!((rep.reclaimed_blocks, rep.repaired, rep.is_clean()), (0, false, false));
    }
    assert_eq!((fs.free_blocks(), fs.root_generation()), (free, gen0), "a repair in doubt writes nothing");
    // An ordinary change may not write the short list back, or the next repair would have its proof.
    assert!(fs.write_data(f, 0, b"x").is_err() && fs.rename(r, "precious", r, "other").is_err());
    fs.create_file(r, "beside".into()).unwrap();
    assert_eq!(fs.fsck(true).unwrap().damaged_inodes, vec![f]);
    // With the bit put right, all of it is there.
    let mut fs = UnaFS::mount(flipped(&fs.into_device(), at, len * 8 + 3)).unwrap();
    assert!(fs.fsck(true).unwrap().is_clean());
    assert_eq!(fs.read_data(f, last, 16).unwrap(), [7; 16]);
}

/// The way out: the person deletes the file. The delete frees nothing it cannot read; the repair then has its proof.
#[test]
fn a_deleted_damaged_file_gives_its_blocks_back() {
    let (mut fs, r) = vol(64);
    fs.create_file(r, "first".into()).unwrap();
    let f = pieces(&mut fs, r, "precious", 400);
    let at = fs.inode_block(f).unwrap();
    let mut d = fs.into_device();
    let bit = (meta_at(&raw(&mut d, at)) + 40) * 8 + 3;
    let mut fs = UnaFS::mount(flipped(&d, at, bit)).unwrap();
    fs.unlink(r, "precious").unwrap();
    let dry = fs.fsck(false).unwrap();
    assert!(!dry.in_doubt() && dry.leaked_blocks.len() >= 400, "{dry:?}");
    assert_eq!(fs.fsck(true).unwrap().reclaimed_blocks, dry.leaked_blocks.len() as u64);
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// Every bit of an inode block, one at a time, two repairs with a change between: no block in use becomes free.
fn sweep(what: &str, base: &MemDevice, f: u64) {
    let mut fs = UnaFS::mount(base.clone()).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean(), "{what}");
    let at = fs.inode_block(f).unwrap();
    let r = fs.superblock().root_inode;
    let (mut quiet, mut freed) = (0, vec![]);
    for bit in 0..BLK * 8 {
        let Ok(mut fs) = UnaFS::mount(flipped(base, at, bit)) else { continue };
        let before = fs.free_blocks();
        let first = fs.fsck(true);
        let after = fs.free_blocks();
        quiet += first.is_ok_and(|r| r.is_clean()) as u32;
        if after > before {
            freed.push(bit);
            continue;
        }
        let _ = fs.create_file(r, "between".into());
        let before = fs.free_blocks();
        let _ = fs.fsck(true);
        if fs.free_blocks() > before {
            freed.push(bit);
        }
    }
    println!("{what}: repair called it clean for {quiet} flips");
    assert!(freed.is_empty(), "{what}: {} flips made a repair free live blocks, first {:?}", freed.len(), &freed[..freed.len().min(9)]);
}

#[test]
fn no_flip_of_a_plain_file_frees_a_block() {
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "plain".into()).unwrap();
    fs.write_data(f, 0, &vec![3; 5 * BLK + 9]).unwrap();
    fs.create_file(r, "beside".into()).unwrap();
    sweep("plain", &fs.into_device(), f);
}

#[test]
fn no_flip_of_a_file_in_pieces_frees_a_block() {
    let (mut fs, r) = vol(16);
    let f = pieces(&mut fs, r, "precious", 200);
    sweep("pieces", &fs.into_device(), f);
}

#[test]
fn no_flip_of_a_file_with_attributes_and_versions_frees_a_block() {
    let (mut fs, r) = vol(16);
    fs.set_versioning(true);
    let f = fs.create_file(r, "rich".into()).unwrap();
    for n in 0..4u8 {
        fs.write_data(f, 0, &vec![n; 3 * BLK]).unwrap();
    }
    fs.set_attribute(f, "small".into(), A::Int(4)).unwrap();
    fs.set_attribute(f, "large".into(), A::Blob(vec![9; 2 * BLK])).unwrap();
    sweep("rich", &fs.into_device(), f);
}

/// A dropped snapshot must not take a damaged file's blocks with it: its list of blocks to free is made from the same record.
#[test]
fn a_snapshot_dropped_over_a_damaged_file_frees_nothing_of_it() {
    let (mut fs, r) = vol(64);
    let f = pieces(&mut fs, r, "precious", 400);
    let generation = fs.snapshot_create("s".into(), "p".into(), 1).unwrap();
    let at = fs.inode_block(f).unwrap();
    let mut d = fs.into_device();
    let bit = (meta_at(&raw(&mut d, at)) + 40) * 8 + 3;
    let mut fs = UnaFS::mount(flipped(&d, at, bit)).unwrap();
    assert_eq!(fs.fsck(true).unwrap().damaged_snapshots, vec![generation]);
    fs.snapshot_drop(generation).unwrap();
    assert_eq!(fs.fsck(true).unwrap().damaged_inodes, vec![f]);
    let mut fs = UnaFS::mount(flipped(&fs.into_device(), at, bit)).unwrap();
    assert_eq!(fs.fsck(true).unwrap().damaged_inodes, vec![0u64; 0]);
    assert_eq!(fs.read_data(f, 399 * 3 * BLOCK_SIZE, 16).unwrap(), [7; 16]);
    assert!(fs.fsck(false).unwrap().is_clean());
}
