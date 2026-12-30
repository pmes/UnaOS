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

//! KEPTPAGES (SR10795): a kept page of a file ends with the write that changes the file. `change_of` is what it is kept under:
//! after any change of the file, by any door, the number is another, also when length, blocks and times are what they were.

use unafs::storage::MemDevice;
use unafs::UnaFS;

const BLK: usize = 4096;

fn bytes(fs: &mut UnaFS<MemDevice>, id: u64) -> Option<Vec<u8>> {
    let n = fs.read_inode(id).ok()?.size;
    fs.read_data(id, 0, n).ok()
}

#[test]
fn every_change_has_its_own_number() {
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let a = fs.create_file(root, "a".into()).unwrap();
    let b = fs.create_file(root, "b".into()).unwrap();
    fs.write_data(a, 0, &[1; 2 * BLK]).unwrap();
    fs.write_data(b, 0, &[9; BLK]).unwrap();
    let (other, _) = fs.change_of(b);
    let mut seen = vec![fs.change_of(a).0];
    type Step = (&'static str, fn(&mut UnaFS<MemDevice>, u64, u64));
    let steps: [Step; 6] = [
        ("write", |fs, a, _| { fs.write_data(a, 0, &[2; 2 * BLK]).unwrap(); }),
        ("one byte", |fs, a, _| { fs.write_data(a, 5, &[3]).unwrap(); }),
        ("truncate", |fs, a, _| fs.truncate_data(a, 100).unwrap()),
        ("grow", |fs, a, _| { fs.write_data(a, 100, &[4; BLK]).unwrap(); }),
        ("times", |fs, a, _| fs.set_times(a, 1, 1, 1).unwrap()),
        ("unlink", |fs, _, root| { fs.unlink(root, "a").unwrap(); }),
    ];
    for (what, step) in steps {
        step(&mut fs, a, root);
        let (n, open) = fs.change_of(a);
        assert!(!open, "{what}: landed");
        assert!(!seen.contains(&n), "{what}: the number {n} was given before");
        seen.push(n);
        assert_eq!(fs.change_of(b), (other, false), "{what}: the other file is as it was");
    }
    let old = fs.view_number();
    fs.reload().unwrap();
    assert_ne!(fs.view_number(), old);
    assert_ne!(fs.change_of(b).0, other, "a tree read anew is another tree");
}

/// The case no comparison sees: the same length, the same blocks, the same times, other bytes.
#[test]
fn the_same_blocks_length_and_times_are_not_the_same_file() {
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let a = fs.create_file(root, "a".into()).unwrap();
    let mut seen: Vec<(Vec<unafs::inode::Extent>, u64, u8)> = Vec::new();
    // The allocator goes round the volume before it comes back to a block.
    for v in (1..=255u8).cycle().take(20_000) {
        fs.write_data(a, 0, &[v; BLK]).unwrap();
        fs.set_times(a, 7, 7, 7).unwrap();
        let (i, n) = (fs.read_inode(a).unwrap(), fs.change_of(a).0);
        assert_eq!((i.size, i.ctime, i.mtime), (BLK as u64, 7, 7));
        if let Some((_, was, old)) = seen.iter().find(|s| s.0 == i.chunks && s.2 != v) {
            assert_eq!(bytes(&mut fs, a).unwrap(), vec![v; BLK], "not the {old} a comparison would have kept");
            assert_ne!(n, *was);
            return;
        }
        seen.push((i.chunks, n, v));
    }
    panic!("no block came round again: this test did not meet its case");
}

/// While changes are staged the number stands beside `true`: what is read then may be the bytes before them.
#[test]
fn a_staged_change_says_so() {
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let a = fs.create_file(root, "a".into()).unwrap();
    let (n, _) = fs.change_of(a);
    fs.set_autocommit(false);
    fs.write_data(a, 0, &[1; BLK]).unwrap();
    let (m, open) = fs.change_of(a);
    assert!(open && m != n);
    fs.commit().unwrap();
    assert_eq!(fs.change_of(a), (m, false));
}
