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

use unafs::fs::FileSystemError;
use unafs::{BLOCK_SIZE, MemDevice, UnaFS};

fn vol(blocks: u64) -> UnaFS<MemDevice> {
    let mut fs = UnaFS::format(MemDevice::with_blocks(blocks), 0).expect("format");
    fs.set_versioning(true);
    fs
}

fn content(tag: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| tag.wrapping_mul(31).wrapping_add(i as u8)).collect()
}

const BLK: usize = BLOCK_SIZE as usize;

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
