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
    /// And this many flushes after that one.
    flush_more: Rc<Cell<i32>>,
    /// The next write of the root record reaches the disk and is answered with an error.
    root_lies: Rc<Cell<bool>>,
    /// The disk goes away at the write after this many. Negative = never.
    write_after: Rc<Cell<i32>>,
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
        let n = self.1.write_after.get();
        self.1.write_after.set((n - 1).max(-1));
        if self.1.dead_writes.get() || n == 0 {
            self.1.dead_writes.set(true);
            self.1.dead_reads.set(true); // the disk goes away at the write
            return Err(Error::Io("refused".into()));
        }
        self.0.borrow_mut().write_block(id, buf)?;
        if id == 1 && self.1.root_lies.take() {
            return Err(Error::Io("answered late".into()));
        }
        Ok(())
    }
    fn block_count(&self) -> u64 {
        self.0.borrow().block_count()
    }
    fn flush(&mut self) -> Result<(), Error> {
        let n = self.1.flush_after.get();
        self.1.flush_after.set((n - 1).max(-1));
        let more = self.1.flush_more.get();
        if n == 0 || (n < 0 && more > 0) {
            self.1.flush_more.set(if n == 0 { more } else { more - 1 });
            return Err(Error::Io("flush refused".into()));
        }
        self.0.borrow_mut().flush()
    }
}

fn volume() -> (UnaFS<Flaky>, Flaky, u64) {
    let d = Flaky(Rc::new(RefCell::new(MemDevice::new())), Knobs::default());
    d.1.refuse_after.set(-1);
    d.1.flush_after.set(-1);
    d.1.write_after.set(-1);
    d.0.borrow_mut().write_block(3999, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
    let mut fs = UnaFS::format_with_version(d.clone(), 20, unafs::superblock::VERSION).unwrap();
    let id = fs.create_file(fs.superblock().root_inode, "keep.txt".into()).unwrap();
    fs.write_data(id, 0, b"committed").unwrap();
    drop(fs);
    let mut fs = UnaFS::mount(d.clone()).unwrap();
    fs.set_auto_reopen(true); // the owner of these tests lets every write ask the disk again
    (fs, d, id)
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
    assert!(matches!(fs.commit(), Err(FileSystemError::MustRemount)));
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
    let root = fs.superblock().root_inode;
    let before = fs.commit_stats().commits;
    d.1.flush_after.set(2); // the first is the one a fresh mount owes, the second the barrier before the root record
    let r = fs.create_file(root, "once.txt".into());
    assert_eq!(d.1.flush_after.get(), -1, "the flush after the root was not reached");
    assert!(r.is_ok(), "the read-back's own flush was answered and found the new root: {r:?}");
    assert_eq!(fs.commit_stats().commits, before + 1, "the landed commit was not counted");
    assert!(fs.resolve_path("/once.txt").is_ok());
    assert!(!fs.writes_closed());
    fs.create_file(root, "next.txt".into()).unwrap();
    let mut fs = UnaFS::mount(d).unwrap();
    assert!(fs.resolve_path("/once.txt").is_ok() && fs.resolve_path("/next.txt").is_ok());
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// The same with every flush refused: nothing can say which root the medium holds. The mount closes with the commit in
/// doubt (an owner must not run it again), reads answer the state last known saved, and a reopen shows the medium's.
#[test]
fn a_root_whose_flush_is_never_answered_is_in_doubt() {
    let (mut fs, d, _) = volume();
    let root = fs.superblock().root_inode;
    fs.set_auto_reopen(false);
    fs.set_saved_reads(true);
    d.1.flush_after.set(2);
    d.1.flush_more.set(1000);
    assert!(fs.create_file(root, "once.txt".into()).is_err());
    assert!(fs.writes_closed() && fs.root_write_in_doubt());
    assert!(!fs.has_staged(), "what a closed volume can never land reads as staged, and no file opens");
    d.1.dead_reads.set(true);
    assert!(fs.standing() == unafs::Standing::Unknown);
    d.1.dead_reads.set(false);
    assert!(fs.resolve_path("/once.txt").is_err(), "a commit in doubt is shown as saved");
    assert!(fs.resolve_path("/keep.txt").is_ok(), "the saved state does not read");
    fs.reopen_writes().unwrap();
    assert!(!fs.root_write_in_doubt() && fs.resolve_path("/once.txt").is_ok());
    assert!(fs.create_file(root, "next.txt".into()).is_err() && fs.flush_held(), "a write went on before the owed flush");
    d.1.flush_more.set(0);
    fs.create_file(root, "next.txt".into()).unwrap();
    assert!(fs.flush_settled() && fs.fsck(false).unwrap().is_clean());
}

/// A save that failed is never shown: wherever the disk went away, a volume closed to writes reads its last SAVED state,
/// also for the names, and the same after it opens again.
#[test]
fn a_closed_volume_shows_the_saved_state() {
    let mut closed = 0;
    for n in 0..64 {
        let (mut fs, d, id) = volume();
        let root = fs.superblock().root_inode;
        fs.write_data(id, 0, b"committed").unwrap();
        fs.set_auto_reopen(false);
        d.1.write_after.set(n);
        let failed = fs.write_data(id, 0, b"lost save").is_err() || fs.create_file(root, "lost.txt".into()).is_err();
        if !failed {
            break;
        }
        assert!(fs.writes_closed(), "write {n}");
        let wrote = fs.commit_stats().commits;
        d.1.dead_reads.set(false); // reads work again, writes do not; nothing asks for the saved state yet
        let was = if wrote > 1 { &b"lost save"[..] } else { &b"committed"[..] };
        assert_eq!(fs.read_data(id, 0, 9).unwrap(), was, "write {n}: a save that failed is shown");
        assert!(fs.resolve_path("/lost.txt").is_err(), "write {n}: a name that was not saved is shown");
        let hits = fs.gate_hits();
        assert!(fs.write_data(id, 0, b"again").is_err() && fs.writes_closed() && fs.gate_hits() == hits + 1);
        d.1.dead_writes.set(false);
        fs.reopen_writes().unwrap();
        assert_eq!(fs.read_data(id, 0, 9).unwrap(), was);
        fs.write_data(id, 0, b"after").unwrap();
        assert!(fs.fsck(false).unwrap().is_clean());
        closed += 1;
    }
    assert!(closed > 3, "the disk never went away inside a write");
}

/// A disk with a write cache: what is written since the last flush may reach the medium in any order, or not at all.
#[derive(Clone)]
struct Cached {
    seen: Rc<RefCell<MemDevice>>,
    medium: Rc<RefCell<MemDevice>>,
    pending: Rc<RefCell<Vec<(u64, Vec<u8>)>>>,
    k: Knobs,
}

impl Cached {
    /// The power goes: every pending block reached the medium except the root record's (block 1).
    fn cut(&self) -> MemDevice {
        let mut d = self.medium.borrow().clone();
        for (b, bytes) in self.pending.borrow().iter().filter(|(b, _)| *b != 1) {
            d.write_block(*b, bytes).unwrap();
        }
        d
    }
}

impl BlockDevice for Cached {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.seen.borrow_mut().read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), Error> {
        let n = self.k.write_after.get();
        self.k.write_after.set((n - 1).max(-1));
        if n == 0 {
            return Err(Error::Io("the power went".into()));
        }
        self.pending.borrow_mut().push((id, buf.to_vec()));
        self.seen.borrow_mut().write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.seen.borrow().block_count()
    }
    fn flush(&mut self) -> Result<(), Error> {
        let n = self.k.flush_after.get();
        self.k.flush_after.set((n - 1).max(-1));
        let more = self.k.flush_more.get();
        if n == 0 || (n < 0 && more > 0) {
            self.k.flush_more.set(if n == 0 { more } else { more - 1 });
            return Err(Error::Io("flush refused".into()));
        }
        for (b, bytes) in self.pending.borrow_mut().drain(..) {
            self.medium.borrow_mut().write_block(b, &bytes)?;
        }
        Ok(())
    }
}

/// The flush after a root record is refused, the next save runs, and the power goes inside it. The medium still holds the
/// OLD root: every block of its tree must still be there, so nothing of it is reused before a flush was answered. The same
/// after a remount, which cannot know what the mount before it left in the cache.
#[test]
fn a_cut_after_a_refused_flush_keeps_a_whole_tree() {
    for remount in [false, true] {
        let mut reached = 0;
        for n in 0..64 {
            let blank = || {
                let mut d = MemDevice::new();
                d.write_block(3999, &vec![0u8; BLOCK_SIZE as usize]).unwrap();
                Rc::new(RefCell::new(d))
            };
            let d = Cached { seen: blank(), medium: blank(), pending: Rc::default(), k: Knobs::default() };
            d.k.flush_after.set(-1);
            d.k.write_after.set(-1);
            let mut fs = UnaFS::format_with_version(d.clone(), 20, unafs::superblock::VERSION).unwrap();
            let id = fs.create_file(fs.superblock().root_inode, "keep.txt".into()).unwrap();
            fs.write_data(id, 0, &[b'a'; 9000]).unwrap();
            assert!(d.pending.borrow().is_empty(), "the last flush was answered");
            fs.set_auto_reopen(true);
            d.k.flush_after.set(1); // the barrier is answered, the flush after the root record is not, nor the read-back's
            d.k.flush_more.set(1);
            assert!(fs.write_data(id, 0, &[b'b'; 9000]).is_err());
            if remount {
                fs = UnaFS::mount(d.clone()).unwrap();
            }
            d.k.write_after.set(n);
            let landed = fs.write_data(id, 0, &[b'c'; 9000]).is_ok();
            let mut cut = UnaFS::mount(d.cut()).unwrap_or_else(|e| panic!("remount={remount} write {n}: no tree left: {e:?}"));
            let data = cut.read_data(id, 0, 9000).unwrap_or_else(|e| panic!("remount={remount} write {n}: the file is gone: {e:?}"));
            assert!([b'a', b'b', b'c'].iter().any(|c| data == [*c; 9000]), "remount={remount} write {n}: the file is a mixture");
            assert!(cut.fsck(false).unwrap().is_clean(), "remount={remount} write {n}: fsck");
            if landed {
                break;
            }
            reached += 1;
        }
        assert!(reached > 3, "the power never went inside the save");
    }
}

/// Nothing but the caller's own ask opens a closed volume: not a refused snapshot drop, a drain or a grow, though the
/// disk reads again.
#[test]
fn a_refused_operation_never_opens_a_closed_volume() {
    let (mut fs, d, id) = volume();
    let gen_ = fs.snapshot_create("s".into(), "kernel".into(), 1).unwrap();
    fs.set_auto_reopen(false);
    fs.set_saved_reads(true);
    close(&mut fs, &d, id);
    d.1.dead_reads.set(false);
    d.1.dead_writes.set(false);
    assert!(fs.snapshot_drop(gen_ + 1000).is_err() && fs.writes_closed(), "a snapshot that does not exist opened it");
    assert!(fs.snapshot_drop(gen_).is_err() && fs.writes_closed(), "a snapshot drop opened it");
    let _ = fs.reclaim_drain();
    assert!(fs.writes_closed(), "a drain opened it");
    assert!(fs.grow(4096).is_err() && fs.writes_closed(), "a grow opened it");
    assert!(fs.create_files_batch(fs.superblock().root_inode, Vec::new()).is_err() && fs.writes_closed());
    fs.reopen_writes().unwrap();
    fs.snapshot_drop(gen_).unwrap();
    assert!(fs.fsck(false).unwrap().is_clean());
}

/// The root record reached the disk and the write was answered with an error: the clean-up finds the new state. It landed:
/// it is counted, and nothing is applied twice.
#[test]
fn a_root_write_that_landed_with_an_error_is_counted() {
    let (mut fs, d, _) = volume();
    let root = fs.superblock().root_inode;
    let before = fs.commit_stats().commits;
    d.1.root_lies.set(true);
    assert!(fs.create_file(root, "once.txt".into()).is_ok(), "the read-back finds the new root");
    assert!(fs.resolve_path("/once.txt").is_ok() && !d.1.root_lies.get(), "the case was not reached");
    assert_eq!(fs.commit_stats().commits, before + 1, "the landed commit was not counted");
}

/// `rename_over` (UNLINKRING-SAVE) asks the closed gate like every other change: refused before anything is staged, both
/// files as saved; once the volume is open again the same call lands and keeps the replaced content.
#[test]
fn rename_over_asks_the_closed_gate() {
    let (mut fs, d, id) = volume();
    let root = fs.superblock().root_inode;
    let new = fs.create_file(root, "keep.new".into()).unwrap();
    fs.write_data(new, 0, b"new text").unwrap();
    fs.set_auto_reopen(false);
    fs.set_saved_reads(true);
    close(&mut fs, &d, id);
    d.1.dead_reads.set(false);
    d.1.dead_writes.set(false);
    let (free, hits) = (fs.free_blocks(), fs.gate_hits());
    let r = fs.rename_over(root, "keep.new", root, "keep.txt", true, &[]);
    assert!(matches!(r, unafs::Replaced::NotLanded { .. }) && fs.writes_closed() && fs.gate_hits() == hits + 1);
    assert_eq!(fs.free_blocks(), free);
    assert!(fs.resolve_path("/keep.new").unwrap() == new && fs.resolve_path("/keep.txt").unwrap() == id);
    fs.reopen_writes().unwrap();
    let r = fs.rename_over(root, "keep.new", root, "keep.txt", true, &[]);
    assert!(matches!(r, unafs::Replaced::Landed(_)));
    assert!(fs.resolve_path("/keep.new").is_err() && fs.resolve_path("/keep.txt").unwrap() == new);
    assert!(fs.fsck(false).unwrap().is_clean());
}
