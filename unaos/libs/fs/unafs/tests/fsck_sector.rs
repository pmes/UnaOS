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

//! FSCKFREE (SR10912): a sector of an inode block that reads as zeros. It parses. The first test is probe R10 of the cold reader
//! (docs/dev/evidence/cloud-read/advcures on `exec-rmbp-advcures`), asserting what is right.

use std::collections::BTreeSet;
use unafs::storage::{BLOCK_SIZE, BlockDevice, MemDevice};
use unafs::{AttributeValue as A, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
type Fs = UnaFS<MemDevice>;

fn vol(mb: u64) -> (Fs, u64) {
    let fs = UnaFS::format(MemDevice::new(), mb).unwrap();
    let r = fs.superblock().root_inode;
    (fs, r)
}
fn blocks(e: &[unafs::Extent]) -> impl Iterator<Item = u64> + '_ {
    e.iter().flat_map(|e| e.physical_block..e.physical_block + e.length.div_ceil(BLOCK_SIZE))
}
/// All the blocks a file's record names: contents and rows (the ring's pieces are in the file's earlier contents).
fn own(fs: &mut Fs, f: u64) -> BTreeSet<u64> {
    let i = fs.read_inode(f).unwrap();
    blocks(&i.chunks).chain(i.large_attributes.values().flat_map(|e| blocks(e).collect::<Vec<_>>())).collect()
}
struct Case {
    what: String,
    base: MemDevice,
    at: u64,
    owned: BTreeSet<u64>,
}
/// Each sector of the block that is not all zeros already, made so.
fn zeroed(c: &Case) -> Vec<(usize, MemDevice)> {
    let mut out = vec![];
    for sec in 0..8 {
        let mut d = c.base.clone();
        let mut b = vec![0u8; BLK];
        d.read_block(c.at, &mut b).unwrap();
        let part = &mut b[sec * 512..][..512];
        if part.iter().any(|x| *x != 0) {
            part.fill(0);
            d.write_block(c.at, &b).unwrap();
            out.push((sec, d));
        }
    }
    out
}
/// No repair frees a block of the file, and none is called clean; also not after another change and a second repair.
fn hold(cases: &[Case]) {
    let (mut n, mut freed, mut clean, mut quiet) = (0, vec![], vec![], vec![]);
    for c in cases {
        for (sec, d) in zeroed(c) {
            n += 1;
            let who = format!("{}, sector {sec}", c.what);
            let Ok(mut fs) = UnaFS::mount(d) else { continue };
            match fs.fsck(false) {
                Ok(r) if r.is_clean() => clean.push(who.clone()),
                // (All blocks owned and only the name or the times gone: a bad link, which is not of this rule.)
                Ok(r) if !r.leaked_blocks.is_empty() && !r.in_doubt() => quiet.push(format!("{who}: {} without an owner", r.leaked_blocks.len())),
                _ => {}
            }
            let free = fs.free_blocks();
            for _ in 0..2 {
                let _ = fs.fsck(true);
                if fs.free_blocks() > free {
                    freed.push(format!("{who}: {} blocks", fs.free_blocks() - free));
                    break;
                }
            }
            let root = fs.superblock().root_inode;
            if let Ok(g) = fs.create_file(root, "next".into()) {
                let _ = fs.fsck(true);
                let _ = fs.write_data(g, 0, &vec![0xEE; 300 * BLK]);
                let over = own(&mut fs, g).intersection(&c.owned).count();
                if over > 0 {
                    freed.push(format!("{who}: the next file lies on {over} of its blocks"));
                }
            }
        }
    }
    println!("{n} cases; the dry run says clean: {clean:#?}\nnot clean, but no damaged inode named: {quiet:#?}\nfreed: {freed:#?}");
    assert!(freed.is_empty(), "{} of {n} cases freed a live file's blocks", freed.len());
    assert!(quiet.is_empty(), "{} of {n} cases name no damaged inode", quiet.len());
    assert!(clean.is_empty(), "{} of {n} cases are called clean", clean.len());
}
fn pieces(n: u64) -> Case {
    let (mut fs, r) = vol(64);
    let f = fs.create_file(r, "precious".into()).unwrap();
    for k in 0..n {
        fs.write_data(f, k * 3 * BLOCK_SIZE, &[k as u8 | 1; 4096]).unwrap();
    }
    let (at, owned) = (fs.inode_block(f).unwrap(), own(&mut fs, f));
    Case { what: format!("{n} pieces"), base: fs.into_device(), at, owned }
}

#[test]
fn a_zero_sector_in_a_file_in_pieces_frees_nothing() {
    hold(&[40, 100, 150, 400].map(pieces));
}

/// With kept versions, rows stored apart, and the rows filling the block so that the parts lie in different sectors.
#[test]
fn a_zero_sector_in_a_file_with_rows_and_versions_frees_nothing() {
    let mut cases = vec![];
    for rows in [0, 6, 14, 24] {
        let (mut fs, r) = vol(64);
        fs.set_versioning(true);
        let f = fs.create_file(r, "rich".into()).unwrap();
        let mut owned = BTreeSet::new();
        for k in 0..rows {
            fs.set_attribute(f, format!("row{k:02}"), A::String("v".repeat(120))).unwrap();
        }
        fs.set_attribute(f, "large".into(), A::Blob(vec![9; 2 * BLK])).unwrap();
        for n in 0..5u8 {
            fs.write_data(f, 0, &vec![n + 1; 3 * BLK]).unwrap();
            owned.append(&mut own(&mut fs, f));
        }
        let at = fs.inode_block(f).unwrap();
        cases.push(Case { what: format!("{rows} rows, versions"), base: fs.into_device(), at, owned });
    }
    hold(&cases);
}

/// Folders and the system inodes, on a volume with versions and with a folder that has many rows: what an install copies.
#[test]
fn a_zero_sector_in_a_folder_or_a_system_inode_is_seen() {
    let (mut fs, r) = vol(64);
    fs.set_versioning(true);
    let home = fs.mkdir(r, "home".into()).unwrap();
    for k in 0..20 {
        fs.set_attribute(home, format!("row{k:02}"), A::String("v".repeat(120))).unwrap();
        let f = fs.create_file(home, format!("file {k}")).unwrap();
        for n in 0..4u8 {
            fs.write_data(f, 0, &vec![n + 1; 2 * BLK]).unwrap();
        }
    }
    let ids = [1, 2, 3, 4, home].map(|id| (id, fs.inode_block(id).unwrap()));
    let d = fs.into_device();
    hold(&ids.map(|(id, at)| Case { what: format!("inode {id}"), base: d.clone(), at, owned: BTreeSet::new() }));
}

/// The inode only a snapshot holds.
#[test]
fn a_zero_sector_in_a_snapshots_inode_frees_nothing() {
    let mut cases = vec![];
    for n in [100u64, 400] {
        let mut c = pieces(n);
        let mut fs = UnaFS::mount(c.base).unwrap();
        fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
        let r = fs.superblock().root_inode;
        fs.unlink(r, "precious").unwrap();
        c.base = fs.into_device();
        c.what = format!("a snapshot's file of {n} pieces");
        cases.push(c);
    }
    hold(&cases);
}

/// A folder names an inode that the inode map does not have: that is damage, not absence. The slot is not made empty here; the
/// entry is made to name another number, which comes to the same for the walk.
#[test]
fn a_name_without_an_inode_is_damage() {
    // Version 5: no inode says its place, so nothing says whose name it was.
    let mut fs = UnaFS::format_with_version(MemDevice::new(), 16, 5).unwrap();
    let r = fs.superblock().root_inode;
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[5; 9000]).unwrap();
    let at = fs.read_inode(r).unwrap().chunks[0].physical_block;
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(at, &mut b).unwrap();
    let k = b.windows(8).position(|w| w == f.to_le_bytes()).unwrap();
    b[k..k + 8].copy_from_slice(&4000u64.to_le_bytes());
    d.write_block(at, &b).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    let free = fs.free_blocks();
    let rep = fs.fsck(true).unwrap();
    assert_eq!((rep.damaged_inodes.clone(), rep.repaired, fs.free_blocks()), (vec![4000], false, free));
    // From version 6 on the file says that the name is its own, and gets it back (ENTRYNUMBER).
    let (mut fs, r) = vol(16);
    let f = fs.create_file(r, "f".into()).unwrap();
    let at = fs.read_inode(r).unwrap().chunks[0].physical_block;
    let mut d = fs.into_device();
    d.read_block(at, &mut b).unwrap();
    let k = b.windows(8).position(|w| w == f.to_le_bytes()).unwrap();
    b[k..k + 8].copy_from_slice(&4000u64.to_le_bytes());
    d.write_block(at, &b).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    assert_eq!(fs.fsck(false).unwrap().wrong_names, [(r, "f".into(), 4000)]);
    assert!(fs.fsck(true).unwrap().repaired);
    assert!(fs.resolve_path("/f").unwrap() == f && fs.fsck(false).unwrap().is_clean());
}

/// Records that do not parse, in a file and in the snapshot that shares its block (probe R4): the file can be deleted, the
/// snapshot dropped, nothing is freed on their word, and then the repair has its proof.
#[test]
fn a_record_that_does_not_parse_leaves_a_way_out() {
    let (mut fs, r) = vol(16);
    fs.create_file(r, "other".into()).unwrap();
    let f = fs.create_file(r, "f".into()).unwrap();
    fs.write_data(f, 0, &[1; 9000]).unwrap();
    let at = fs.inode_block(f).unwrap();
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    let mut d = fs.into_device();
    let mut b = vec![0u8; BLK];
    d.read_block(at, &mut b).unwrap();
    b[9] ^= 0x80; // the kind
    d.write_block(at, &b).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    let rep = fs.fsck(true).unwrap();
    assert_eq!((rep.damaged_inodes, rep.damaged_snapshots, rep.repaired), (vec![f], vec![g], false));
    let free = fs.free_blocks();
    fs.unlink(r, "f").unwrap();
    let rep = fs.fsck(true).unwrap();
    assert_eq!((rep.damaged_inodes, rep.damaged_snapshots, rep.repaired), (vec![], vec![g], false));
    fs.snapshot_drop(g).unwrap();
    assert!(fs.free_blocks() <= free + 24, "only the snapshot's own maps and blocks");
    assert!(fs.fsck(true).unwrap().repaired);
    assert!(fs.fsck(false).unwrap().is_clean());
}
