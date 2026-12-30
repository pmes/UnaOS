// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MEMROOM (SBRKCEIL D1): `ls_visit` streams a directory in 64 KiB pieces and must visit exactly what `ls`
//! returns, in order, including entries that straddle a piece boundary, and stop when asked.

use std::collections::BTreeMap;
use unafs::{BLOCK_SIZE, BatchFile, BlockDevice, FileKind, MemDevice, UnaFS};

fn fresh_fs(block_count: u64) -> UnaFS<MemDevice> {
    let mut device = MemDevice::new();
    device.write_block(block_count - 1, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
    UnaFS::format(device, 20).unwrap()
}

#[test]
fn ls_visit_matches_ls_across_pieces_and_stops() {
    let mut fs = fresh_fs(20000);
    let root = fs.superblock().root_inode;
    let dir = fs.mkdir(root, "big".into()).unwrap();
    // 3000 names of 50-80 bytes: a blob of ~250 KiB, four 64 KiB pieces, entries straddling each boundary.
    let files: Vec<BatchFile> = (0..3000)
        .map(|i| BatchFile {
            name: format!("{:05}-{}", i, "n".repeat(44 + i % 31)),
            data: Vec::new(),
            attributes: BTreeMap::new(),
        })
        .collect();
    fs.create_files_batch(dir, files).unwrap();
    let want: Vec<(String, FileKind)> = fs.ls(dir).unwrap().into_iter().map(|e| (e.name, e.kind)).collect();
    assert_eq!(want.len(), 3000);

    let mut got = Vec::new();
    fs.ls_visit(dir, |n, k| {
        got.push((n.to_string(), k));
        false
    })
    .unwrap();
    assert_eq!(got, want, "every entry, in order");

    let mut seen = 0usize;
    fs.ls_visit(dir, |_, _| {
        seen += 1;
        seen == 1234
    })
    .unwrap();
    assert_eq!(seen, 1234, "visit returning true stops the walk");

    let mut none = 0usize;
    let empty = fs.mkdir(root, "empty".into()).unwrap();
    fs.ls_visit(empty, |_, _| {
        none += 1;
        false
    })
    .unwrap();
    assert_eq!(none, 0);
    let f = fs.create_file(root, "f".into()).unwrap();
    assert!(fs.ls_visit(f, |_, _| false).is_err(), "a file is not a directory");
}
