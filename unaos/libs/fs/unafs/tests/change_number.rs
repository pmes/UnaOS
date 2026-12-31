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

/// A name kept from a folder ends with every change of the folder's names, by any door; the other folder's names stand.
#[test]
fn a_folder_has_a_new_number_for_every_change_of_its_names() {
    let mut fs = UnaFS::format(MemDevice::new(), 16).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let d = fs.mkdir(root, "d".into()).unwrap();
    let e = fs.mkdir(root, "e".into()).unwrap();
    type Step = (&'static str, bool, fn(&mut UnaFS<MemDevice>, u64, u64));
    // The name, whether the other folder's names change too, the step.
    let steps: [Step; 8] = [
        ("create", false, |fs, d, _| { fs.create_file(d, "a".into()).unwrap(); }),
        ("mkdir", false, |fs, d, _| { fs.mkdir(d, "sub".into()).unwrap(); }),
        ("rename in it", false, |fs, d, _| { fs.rename(d, "a", d, "b").unwrap(); }),
        ("rename over", false, |fs, d, _| {
            fs.create_file(d, "new".into()).unwrap();
            assert!(matches!(fs.rename_over(d, "new", d, "b", false, &[]), unafs::Replaced::Landed(_)));
        }),
        ("rename out", true, |fs, d, e| { fs.rename(d, "b", e, "b").unwrap(); }),
        ("rename back", true, |fs, d, e| { fs.rename(e, "b", d, "b").unwrap(); }),
        ("unlink", false, |fs, d, _| { fs.unlink(d, "b").unwrap(); }),
        ("rmdir", false, |fs, d, _| { fs.rmdir(d, "sub").unwrap(); }),
    ];
    let mut seen = vec![fs.change_of(d).0, fs.change_of(e).0];
    for (what, both, step) in steps {
        let other = fs.change_of(e).0;
        step(&mut fs, d, e);
        let n = fs.change_of(d).0;
        assert!(!seen.contains(&n), "{what}: the folder's number {n} was given before");
        seen.push(n);
        assert_eq!(fs.change_of(e).0 != other, both, "{what}: the other folder");
        if both {
            seen.push(fs.change_of(e).0);
        }
    }
}
