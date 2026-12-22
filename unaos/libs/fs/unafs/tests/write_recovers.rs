// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! UNWINDPOISON (LEDGER SR10338): one failed write never closes the volume to the writes after it.
//!
//! * a write fails and its clean-up cannot read the disk either: the mount is closed, reads answer, and once the disk
//!   answers the next write lands without a remount;
//! * while the disk still refuses, a write answers the disk's error, never "no space";
//! * one unreadable count leaf fails one write, not every later one;
//! * a closed mount never commits what the failed write left in RAM.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use unafs::fs::FileSystemError;
use unafs::storage::Error;
use unafs::{BLOCK_SIZE, BlockDevice, MemDevice, UnaFS};

#[derive(Clone, Default)]
struct Knobs {
    /// Refuse every read / write from now on (the first refused write takes the reads with it).
    dead_reads: Rc<Cell<bool>>,
    dead_writes: Rc<Cell<bool>>,
    /// Refuse exactly one read: the one after this many. Negative = none.
    refuse_after: Rc<Cell<i32>>,
    reads: Rc<Cell<u32>>,
    /// Refuse exactly one flush: the one after this many. Negative = none.
    flush_after: Rc<Cell<i32>>,
}

#[derive(Clone)]
struct Flaky(Rc<RefCell<MemDevice>>, Knobs);

impl BlockDevice for Flaky {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.1.reads.set(self.1.reads.get() + 1);
        let n = self.1.refuse_after.get();
        self.1.refuse_after.set((n - 1).max(-1));
        if self.1.dead_reads.get() || n == 0 {
            return Err(Error::Io("refused".into()));
        }
        self.0.borrow_mut().read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        if self.1.dead_writes.get() {
            self.1.dead_reads.set(true); // the disk goes away at the write
            return Err(Error::Io("refused".into()));
        }
        self.0.borrow_mut().write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.0.borrow().block_count()
    }
    fn flush(&mut self) -> Result<(), Error> {
        let n = self.1.flush_after.get();
        self.1.flush_after.set((n - 1).max(-1));
        if n == 0 {
            return Err(Error::Io("flush refused".into()));
        }
        self.0.borrow_mut().flush()
    }
}

fn volume() -> (UnaFS<Flaky>, Flaky, u64) {
    let d = Flaky(Rc::new(RefCell::new(MemDevice::new())), Knobs::default());
    d.1.refuse_after.set(-1);
    d.1.flush_after.set(-1);
    d.0.borrow_mut().write_block(3999, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
    let mut fs = UnaFS::format(d.clone(), 20).unwrap();
    let id = fs.create_file(fs.superblock.root_inode, "keep.txt".into()).unwrap();
    fs.write_data(id, 0, b"committed").unwrap();
    drop(fs);
    (UnaFS::mount(d.clone()).unwrap(), d, id)
}

/// A write that fails, and whose clean-up fails too.
fn close(fs: &mut UnaFS<Flaky>, d: &Flaky, id: u64) {
    let k = &d.1;
    // The counts and the file are resident first, so the write reaches the medium before it fails.
    fs.write_data(id, 0, b"committed").unwrap();
    k.dead_writes.set(true);
    assert!(fs.write_data(id, 0, b"lost write").is_err());
    assert!(fs.writes_closed(), "the clean-up could not read the disk");
}

#[test]
fn the_next_write_lands_once_the_disk_answers() {
    let (mut fs, d, id) = volume();
    let k = &d.1;
    close(&mut fs, &d, id);
    k.dead_reads.set(false);
    k.dead_writes.set(false);
    fs.write_data(id, 0, b"second try").unwrap();
    assert!(!fs.writes_closed());
    let mut fs = UnaFS::mount(d.clone()).unwrap();
    assert_eq!(fs.read_data(id, 0, 10).unwrap(), b"second try");
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn a_refusing_disk_is_not_a_full_disk() {
    let (mut fs, d, id) = volume();
    let k = &d.1;
    close(&mut fs, &d, id);
    assert!(matches!(fs.write_data(id, 0, b"x"), Err(FileSystemError::Storage(_))));
    assert!(matches!(fs.commit(), Err(FileSystemError::Storage(_))));
    k.dead_reads.set(false);
    k.dead_writes.set(false);
    // Nothing of the failed write is on the disk.
    let mut fs = UnaFS::mount(d.clone()).unwrap();
    assert_eq!(fs.read_data(id, 0, 9).unwrap(), b"committed");
    assert!(fs.fsck(false).unwrap().is_clean());
}

#[test]
fn one_unreadable_block_fails_one_write() {
    // How many reads the write makes on a cold mount; then refuse each of them in turn.
    let reads = {
        let (mut fs, d, id) = volume();
        let r0 = d.1.reads.get();
        fs.write_data(id, 0, b"maybe lost").unwrap();
        d.1.reads.get() - r0
    };
    let mut failed = 0;
    for n in 0..reads as i32 {
        let (mut fs, d, id) = volume();
        d.1.refuse_after.set(n);
        let r = fs.write_data(id, 0, b"maybe lost");
        d.1.refuse_after.set(-1);
        failed += r.is_err() as u32;
        assert!(!matches!(r, Err(FileSystemError::NoSpace)), "read {n} refused: the disk is not full");
        fs.write_data(id, 0, b"after that").unwrap_or_else(|e| panic!("read {n} refused: a later write failed: {e:?}"));
        assert_eq!(fs.read_data(id, 0, 10).unwrap(), b"after that");
        drop(fs);
        assert!(UnaFS::mount(d).unwrap().fsck(false).unwrap().is_clean());
    }
    assert!(failed > 0, "no write failed: the case was not reached");
}

/// The root record is on the disk and the flush after it is refused: the operation LANDED. It is counted (the kernel runs
/// a call again only when no commit was counted), the mount goes on from it, and nothing is applied twice.
#[test]
fn a_refused_flush_after_the_root_is_a_landed_commit() {
    let (mut fs, d, _) = volume();
    let root = fs.superblock.root_inode;
    let before = fs.commit_stats().commits;
    d.1.flush_after.set(1); // the first is the barrier before the root record
    let r = fs.create_file(root, "once.txt".into());
    assert_eq!(d.1.flush_after.get(), -1, "the flush after the root was not reached");
    assert!(r.is_err(), "the disk did not say the bytes are out of its cache");
    assert_eq!(fs.commit_stats().commits, before + 1, "the landed commit was not counted");
    assert!(fs.resolve_path("/once.txt").is_ok());
    assert!(!fs.writes_closed());
    fs.create_file(root, "next.txt".into()).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    assert!(fs.resolve_path("/once.txt").is_ok() && fs.resolve_path("/next.txt").is_ok());
    assert!(fs.fsck(false).unwrap().is_clean());
}
