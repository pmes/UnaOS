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

//! QUEUECHECK (SR10912): where the kernel gives no time to look through the volume, a mount leaves a waiting queue to the next one and
//! says so, and the drop of a snapshot goes on as it always did. One test: the hook is the process's.

use core::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use unafs::{MemDevice, UnaFS};

/// u64::MAX = not here; else ms, and each look at it takes `STEP`.
static AT: AtomicU64 = AtomicU64::new(u64::MAX);
static STEP: AtomicU64 = AtomicU64::new(0);
static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn look() -> Option<u64> {
    (AT.load(SeqCst) != u64::MAX).then(|| AT.fetch_add(STEP.load(SeqCst), SeqCst))
}

#[test]
fn a_mount_without_time_leaves_the_queue_and_opens() {
    unafs::clock::set_look_hook(look);
    unafs::warnlog::set_warn_hook(|m| SAID.lock().unwrap().push(m.into()));
    let mut fs = UnaFS::format(MemDevice::new(), 8).unwrap();
    let r = fs.superblock().root_inode;
    let ids: Vec<u64> = (0..40u8).map(|k| {
        let f = fs.create_file(r, format!("f{k}")).unwrap();
        fs.write_data(f, 0, &[k; 9000]).unwrap();
        f
    }).collect();
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    for f in &ids { fs.write_data(*f, 0, &[200; 9000]).unwrap(); }
    fs.snapshot_drop_enqueue(g).unwrap();
    let mut free = fs.free_blocks();
    for (at, step) in [(u64::MAX, 0), (5, 100)] { // not here; and 1 s is over after 10 of 40 files
        AT.store(at, SeqCst);
        STEP.store(step, SeqCst);
        SAID.lock().unwrap().clear();
        fs = UnaFS::mount(fs.into_device()).unwrap();
        assert!(!fs.reclaim_queue().unwrap().is_empty() && fs.free_blocks() == free, "{at}");
        assert_eq!(SAID.lock().unwrap().iter().filter(|m| m.contains("held back: no time")).count(), 1, "{at}");
        let rep = fs.fsck(false).unwrap();
        assert!(rep.is_clean() && rep.waiting_blocks != 0, "work left is no damage: {:?}", rep.why());
        fs.write_data(ids[0], 0, b"works").unwrap(); // and it is a whole volume
        free = fs.free_blocks();
    }
    // With time the next mount does it.
    STEP.store(1, SeqCst);
    AT.store(0, SeqCst);
    let mut fs = UnaFS::mount(fs.into_device()).unwrap();
    assert!(fs.reclaim_queue().unwrap().is_empty() && fs.free_blocks() > free);
    // A drop where there is no time.
    AT.store(u64::MAX, SeqCst);
    let g = fs.snapshot_create("s".into(), "k".into(), 1).unwrap();
    fs.snapshot_drop(g).unwrap();
    assert!(fs.reclaim_queue().unwrap().is_empty() && fs.fsck(false).unwrap().is_clean());
}
