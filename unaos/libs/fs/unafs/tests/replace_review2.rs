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

//! UNAFSCONTRACT2 (LEDGER SR10246): the second independent S2 review's tests (scratch/unafsreview2/zz_review2.rs, r2 to
//! r14), brought into the suite and each asserting the corrected behaviour, plus r15 (a valid record that is neither
//! the doubt's old nor its new root is Unknown). The one question each answers: can a caller be told something false.

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::BTreeMap;
use std::sync::Arc;

const NV: u64 = 4096;

/// A volume with a.txt and b.txt, each one block, no versioning.
fn two_files() -> (Arc<Vec<u8>>, u64, u64, u64) {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(NV), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a.txt".into()).unwrap();
    fs.write_data(a, 0, &pattern(1, BLK)).unwrap();
    let b = fs.create_file(root, "b.txt".into()).unwrap();
    fs.write_data(b, 0, &pattern(2, BLK)).unwrap();
    (fs.test_device_mut().flatten(), root, a, b)
}

fn mount(base: &Arc<Vec<u8>>, blocks: u64) -> UnaFS<Dev> {
    let mut fs = UnaFS::mount(Dev::over(base.clone(), blocks)).unwrap();
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().reads = 0;
    fs.test_device_mut().flushes = 0;
    fs
}

/// The write index of the first root-slot write of `op` on a clean mount.
fn slot_k(base: &Arc<Vec<u8>>, blocks: u64, op: &dyn Fn(&mut UnaFS<Dev>) -> Ans) -> u64 {
    let mut fs = mount(base, blocks);
    let a = op(&mut fs);
    assert!(matches!(a, Ans::Landed(_)), "{a:?}");
    fs.test_device_mut().slot_writes[0]
}

/// The doubt of a replace of a.txt whose slot write did not land and whose read-back failed.
fn doubt_of_a(base: &Arc<Vec<u8>>, a: u64, new_a: &[u8]) -> (Doubt, Dev) {
    let opa = |fs: &mut UnaFS<Dev>| ans(fs.replace_data(a, new_a, false).map(unit_as(a)));
    let k = slot_k(base, NV, &opa);
    let mut fs = mount(base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let r = opa(&mut fs);
    let Ans::Unknown(d) = r else { panic!("expected Unknown, got {r:?}") };
    assert_eq!(fs.standing(), Standing::Unknown);
    (d, fs.test_device_mut().medium())
}

// ------------------------------------------------------------------ r2, r2b, r2c: resolve run late

#[test]
fn r2_resolve_late_after_another_same_shape_commit_is_unknown() {
    let (base, _root, a, b) = two_files();
    let new_a = pattern(7, BLK);
    let (d, medium) = doubt_of_a(&base, a, &new_a);
    // Against FOR-S3: the volume is remounted and ANOTHER save commits first — b.txt, same shape, a record equal in
    // every field to the doubt's new one.
    let mut m2 = UnaFS::mount(medium).unwrap();
    assert!(matches!(m2.replace_data(b, &pattern(8, BLK), false), Replaced::Landed(())));
    let active = unafs::root::read_active(m2.test_device_mut()).unwrap().unwrap().0;
    let late = d.resolve(&mut m2.test_device_mut().medium());
    let mut m3 = UnaFS::mount(m2.test_device_mut().medium()).unwrap();
    let a_is_new = data_of(&mut m3, a) == new_a;
    eprintln!("[r2] records equal={} late resolve={late:?} a.txt new={a_is_new}", active == d.new_root());
    assert!(!a_is_new);
    assert!(matches!(late, Landing::Unknown(_)), "a late resolve must not answer {late:?}: a.txt holds the OLD bytes");
}

#[test]
fn r2b_resolve_late_after_another_save_of_the_same_file_is_unknown() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let (d, medium) = doubt_of_a(&base, a, &new_a);
    let mut m2 = UnaFS::mount(medium).unwrap();
    let other = pattern(9, BLK);
    assert!(matches!(m2.replace_data(a, &other, false), Replaced::Landed(())));
    let active = unafs::root::read_active(m2.test_device_mut()).unwrap().unwrap().0;
    let late = d.resolve(&mut m2.test_device_mut().medium());
    eprintln!("[r2b] records equal={} late resolve={late:?} (the file holds the OTHER bytes)", active == d.new_root());
    assert!(matches!(late, Landing::Unknown(_)), "a late resolve must not answer {late:?}");
}

#[test]
fn r2c_resolve_with_nothing_landed_since_answers_the_medium() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let opa = |fs: &mut UnaFS<Dev>| ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let k = slot_k(&base, NV, &opa);
    for (mode, want_new) in [(Mode::ErrBefore, false), (Mode::ErrAfter, true)] {
        let mut fs = mount(&base, NV);
        fs.test_device_mut().fault = Some((k, mode));
        fs.test_device_mut().arm_read_fail = 1;
        let Ans::Unknown(d) = opa(&mut fs) else { panic!("{mode:?}") };
        let got = d.resolve(&mut fs.test_device_mut().medium());
        assert_eq!(got, if want_new { Landing::Landed } else { Landing::NotLanded }, "{mode:?}");
        // UNAFSCONTRACT3 (SR10250): the answer's own doubt through the instance's device (no instance resolve).
        assert_eq!(d.resolve(fs.test_device_mut()), got, "{mode:?}: the answer's doubt through the instance's device");
    }
}

// ------------------------------------------------------------------ r3: resolve after a mount that drains (commits)

#[test]
fn r3_resolve_after_a_draining_mount_never_answers_a_wrong_side() {
    let (base, _root, a, _b) = two_files();
    let mut fs = mount(&base, NV);
    let g = fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
    fs.write_data(a, 0, &pattern(3, BLK)).unwrap();
    fs.snapshot_drop_enqueue(g).unwrap();
    let base2 = fs.test_device_mut().flatten();
    drop(fs);
    let new_a = pattern(7, BLK);
    for land in [false, true] {
        let mut fs = mount(&base2, NV);
        let g2 = fs.snapshot_create("s2".into(), "t".into(), 2).unwrap();
        fs.write_data(a, 0, &pattern(4, BLK)).unwrap();
        fs.snapshot_drop_enqueue(g2).unwrap();
        let w = fs.test_device_mut().writes;
        let mut probe = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        probe.test_device_mut().writes = 0;
        let _ = probe.replace_data(a, &new_a, false);
        let k = w + probe.test_device_mut().slot_writes[0];
        drop(probe);
        fs.test_device_mut().fault = Some((k, if land { Mode::ErrAfter } else { Mode::ErrBefore }));
        fs.test_device_mut().arm_read_fail = 1;
        let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
        let Ans::Unknown(d) = r else { panic!("land={land}: {r:?}") };
        let mut m2 = UnaFS::mount(fs.test_device_mut().medium()).unwrap(); // drains: a commit
        let late = d.resolve(&mut m2.test_device_mut().medium());
        let mut m3 = UnaFS::mount(m2.test_device_mut().medium()).unwrap();
        let is_new = data_of(&mut m3, a) == new_a;
        eprintln!("[r3] land={land}: resolve after a draining mount = {late:?}; medium new={is_new}");
        match late {
            Landing::Landed => assert!(is_new),
            Landing::NotLanded => assert!(!is_new),
            Landing::Unknown(_) => {}
        }
    }
}

// ------------------------------------------------------------------ r4: a write that answers an error and lands later

/// A device whose FIRST root-slot write is queued: it answers an error (a timeout), reads still see the old bytes, and
/// the write lands later. `flush`: `Drain` lands the queued write first (a device that waits for its outstanding
/// command — clause F kept); `Fail` answers an error while it is queued (clause E: treated as failed); `Lie` answers Ok
/// and leaves it queued (the case the device contract excludes).
#[derive(Clone, Copy, Debug, PartialEq)]
enum QFlush {
    Drain,
    Fail,
    Lie,
}

struct Queued {
    d: Dev,
    policy: QFlush,
    armed: bool,
    queued: Option<(u64, usize, Vec<u8>)>,
}

impl Queued {
    fn land_queued(&mut self) {
        if let Some((id, sector, bytes)) = self.queued.take() {
            let mut b = self.d.peek(id).to_vec();
            b[sector * 512..(sector + 1) * 512].copy_from_slice(&bytes);
            self.d.over.insert(id, b);
        }
    }
}

impl BlockDevice for Queued {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), StorageError> {
        self.d.read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        self.d.write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.d.block_count()
    }
    fn flush(&mut self) -> Result<(), StorageError> {
        if self.queued.is_some() {
            match self.policy {
                QFlush::Drain => self.land_queued(),
                QFlush::Fail => return Err(io("command still outstanding")),
                QFlush::Lie => {}
            }
        }
        self.d.flush()
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), StorageError> {
        if self.armed && id == unafs::root::ROOT_BLOCK {
            self.armed = false;
            self.queued = Some((id, sector, buf.to_vec()));
            return Err(io("command timeout"));
        }
        self.d.write_sector_in_block(id, sector, buf)
    }
}

#[test]
fn r4_a_write_that_lands_after_its_error_under_the_device_contract() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    for policy in [QFlush::Drain, QFlush::Fail, QFlush::Lie] {
        let mut fs = UnaFS::mount(Queued { d: Dev::over(base.clone(), NV), policy, armed: true, queued: None }).unwrap();
        let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
        let st = fs.standing();
        fs.test_device_mut().land_queued(); // the controller completes the timed-out write, whatever was answered
        let mut m = UnaFS::mount(fs.test_device_mut().d.medium()).unwrap();
        let is_new = data_of(&mut m, a) == new_a;
        eprintln!("[r4] flush={policy:?}: answer {r:?} standing {st:?}; after the late landing the medium holds new={is_new}");
        match policy {
            // Clause F kept: the flush waited for the command, the read-back saw it: Landed, and true.
            QFlush::Drain => assert!(matches!(r, Ans::Landed(_)) && is_new, "{r:?} new={is_new}"),
            // Clause E kept: the device answers errors while the command is outstanding: Unknown, never NotLanded.
            QFlush::Fail => assert!(matches!(r, Ans::Unknown(_)) && st == Standing::Unknown, "{r:?}"),
            // The case the contract excludes (a flush that answers Ok with the command still outstanding): the crate
            // answers NotLanded and the later landing makes it false. Recorded as the assumption's price, not as a
            // true answer: the kernel's drivers must never do this (FOR-S3.md).
            QFlush::Lie => assert!(matches!(r, Ans::NotLanded { .. }) && is_new, "the excluded case changed shape: {r:?}"),
        }
    }
}

// ------------------------------------------------------------------ r5, r6: a failed flush, write-back and write-through

fn flush_case(write_back: bool, single: bool) -> (u64, u64, u64) {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let mut fs = mount(&base, NV);
    fs.test_device_mut().write_back = write_back;
    assert!(matches!(fs.replace_data(a, &new_a, false), Replaced::Landed(())));
    let n = fs.test_device_mut().flushes;
    let (mut landed, mut not, mut unk) = (0, 0, 0);
    for j in 0..n {
        let mut fs = mount(&base, NV);
        fs.test_device_mut().write_back = write_back;
        fs.test_device_mut().flush_fault = Some((j, !single));
        let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
        // The power cut now: the cache is lost.
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        let is_new = data_of(&mut m, a) == new_a;
        eprintln!("[r5/r6] write_back={write_back} single={single} flush {j}/{n} fails: {r:?} standing {:?}; after the cut new={is_new}", fs.standing());
        match r {
            Ans::Landed(_) => {
                assert!(is_new, "Landed, and the cut shows the OLD file");
                landed += 1
            }
            Ans::NotLanded { .. } => {
                assert!(!is_new, "NotLanded, and the cut shows the NEW file");
                not += 1
            }
            Ans::Unknown(d) => {
                let want = if is_new { Landing::Landed } else { Landing::NotLanded };
                assert_eq!(d.resolve(&mut fs.test_device_mut().medium()), want);
                unk += 1
            }
            o => panic!("{o:?}"),
        }
    }
    (landed, not, unk)
}

#[test]
fn r5_a_failed_flush_on_a_write_back_device_is_never_landed_by_the_cache() {
    for single in [true, false] {
        let (l, n, u) = flush_case(true, single);
        eprintln!("[r5] write-back single={single}: Landed={l} NotLanded={n} Unknown={u}");
        if !single {
            assert!(u > 0, "a persistent flush failure after the slot write is Unknown");
        }
    }
}

#[test]
fn r6_a_failed_flush_on_a_write_through_device() {
    for single in [true, false] {
        let (l, n, u) = flush_case(false, single);
        eprintln!("[r6] write-through single={single}: Landed={l} NotLanded={n} Unknown={u}");
    }
}

// ------------------------------------------------------------------ r7: reads on a Poisoned or Unknown instance

#[test]
fn r7_reads_on_a_non_settled_instance_show_only_the_committed_tree() {
    let (base, _root, a, _b) = two_files();
    let old_a = pattern(1, BLK);
    let new_a = pattern(7, BLK);
    let opa = |fs: &mut UnaFS<Dev>| ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let k = slot_k(&base, NV, &opa);
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    let _ = opa(&mut fs);
    let rf = fs.test_device_mut().reads_at_fault.unwrap();
    // (i) Poisoned: the read-back works (old = NotLanded), the reload fails. Every read: the OLD bytes (the medium).
    let mut poisoned = 0;
    // UNAFSCONTRACT4 (SR10258): the settle now also reads block 0 and every identity block (NotLanded is bound to the
    // medium), so the reload's reads start later: the window is widened from 1..8.
    for skip in 1..64u64 {
        let mut fs = mount(&base, NV);
        fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
        fs.test_device_mut().read_fault = Some(rf + skip);
        let r = opa(&mut fs);
        if fs.standing() != Standing::Poisoned {
            continue;
        }
        poisoned += 1;
        assert!(matches!(r, Ans::NotLanded { .. }), "{r:?}");
        fs.test_device_mut().read_fault = None;
        let w0 = fs.test_device_mut().writes;
        assert_eq!(data_of(&mut fs, a), old_a, "a reader on the Poisoned instance sees only the committed (old) file");
        assert_eq!(fs.test_device_mut().writes, w0, "the read view writes nothing");
    }
    assert!(poisoned > 0, "the Poisoned case was reached");
    // (ii) Unknown with the old tree on the medium: reads show the medium's tree (old), not the RAM of the doubt.
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    assert!(matches!(opa(&mut fs), Ans::Unknown(_)));
    assert_eq!(data_of(&mut fs, a), old_a, "Unknown, old on the medium: the reader sees old");
    // (iii) Unknown with the new tree on the medium (ErrAfter): the reader sees new — what the medium holds.
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrAfter));
    fs.test_device_mut().arm_read_fail = 1;
    assert!(matches!(opa(&mut fs), Ans::Unknown(_)));
    assert_eq!(data_of(&mut fs, a), new_a, "Unknown, new on the medium: the reader sees new");
    // (iv) A read view that cannot be installed (the device stopped) answers MustRemount, never RAM bytes.
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::CutBefore));
    assert!(matches!(opa(&mut fs), Ans::Unknown(_)));
    assert!(matches!(fs.read_data(a, 0, BLK as u64), Err(FileSystemError::MustRemount)));
    assert_eq!(fs.inode_block(a), None, "no RAM inode map shown before a read view");
}

#[test]
fn r7b_an_unwind_on_a_non_settled_instance_drops_the_read_view() {
    // An op that leaves the instance Poisoned mid-op, then fsck(false) on it answers exactly what fsck(false) on a new
    // mount of the medium answers.
    let (base, root, a, _b) = two_files();
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((0, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1_000;
    let _ = fs.replace_data(a, &pattern(5, 2 * BLK), true);
    assert_eq!(fs.standing(), Standing::Poisoned);
    fs.test_device_mut().revive();
    assert!(matches!(fs.create_file(root, "x".into()), Err(FileSystemError::MustRemount)));
    let here = format!("{:?}", fs.fsck(false));
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    let there = format!("{:?}", m.fsck(false));
    assert_eq!(here, there, "the read view's fsck is the medium's");
}

// ------------------------------------------------------------------ r8: every change on a Poisoned instance refuses

#[test]
fn r8_every_mutation_on_a_poisoned_instance_answers_mustremount_and_writes_nothing() {
    let sc = scene(Some(&pattern(21, 3 * BLK + 100)));
    let (id, _) = sc.old.clone().unwrap();
    let root = sc.root;
    let poisoned = || {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.set_versioning(true);
        let w0 = fs.test_device_mut().writes;
        fs.test_device_mut().fault = Some((w0, Mode::ErrBefore));
        fs.test_device_mut().arm_read_fail = 1_000;
        let a = fs.replace_data(id, &pattern(5, 2 * BLK), true);
        assert!(matches!(a, Replaced::NotLanded { .. }));
        assert_eq!(fs.standing(), Standing::Poisoned);
        fs.test_device_mut().revive();
        fs
    };
    let ver = {
        let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
        fs.resolve_path("/ver.txt").unwrap()
    };
    type Op = Box<dyn Fn(&mut UnaFS<Dev>) -> Result<(), FileSystemError>>;
    let ops: Vec<(&str, Op)> = vec![
        ("create_inode", Box::new(|fs| fs.create_inode(BTreeMap::new()).map(|_| ()))),
        ("create_file", Box::new(move |fs| fs.create_file(root, "n".into()).map(|_| ()))),
        ("mkdir", Box::new(move |fs| fs.mkdir(root, "nd".into()).map(|_| ()))),
        ("create_files_batch", Box::new(move |fs| fs.create_files_batch(root, vec![unafs::BatchFile { name: "bf".into(), data: vec![1], attributes: BTreeMap::new() }]).map(|_| ()))),
        ("write_data", Box::new(move |fs| fs.write_data(id, 0, b"x"))),
        ("truncate_data", Box::new(move |fs| fs.truncate_data(id, 1))),
        ("set_attribute", Box::new(move |fs| fs.set_attribute(id, "k".into(), s("v")))),
        ("remove_attribute", Box::new(move |fs| fs.remove_attribute(id, "note"))),
        ("set_times", Box::new(move |fs| fs.set_times(id, 1, 2, 3))),
        ("rename", Box::new(move |fs| fs.rename(root, DOC, root, "z.txt"))),
        ("unlink", Box::new(move |fs| fs.unlink(root, DOC).map(|_| ()))),
        ("rmdir", Box::new(move |fs| fs.rmdir(root, "dir").map(|_| ()))),
        ("restore_version", Box::new(move |fs| fs.restore_version(ver, 0))),
        ("snapshot_create", Box::new(|fs| fs.snapshot_create("s".into(), "c".into(), 1).map(|_| ()))),
        ("snapshot_drop(missing)", Box::new(|fs| fs.snapshot_drop(999))),
        ("reclaim_enqueue", Box::new(|fs| fs.reclaim_enqueue(unafs::ReclaimEntry { generation: 1, blocks: vec![] }))),
        ("reclaim_drain", Box::new(|fs| fs.reclaim_drain())),
        ("name_index_build_step", Box::new(|fs| fs.name_index_build_step(0, 8).map(|_| ()))),
        ("name_index_mark", Box::new(|fs| fs.name_index_mark())),
        ("reindex_names", Box::new(|fs| fs.reindex_names().map(|_| ()))),
        ("name_index_drop", Box::new(|fs| fs.name_index_drop().map(|_| ()))),
        ("grow", Box::new(|fs| fs.grow(VOL + 64).map(|_| ()))),
        ("commit", Box::new(|fs| fs.commit())),
        ("sync_metadata", Box::new(|fs| fs.sync_metadata())),
        ("stage", Box::new(|fs| fs.stage().map(|_| ()))),
        ("fsck(true)", Box::new(|fs| fs.fsck(true).map(|_| ()))),
        ("recover", Box::new(|fs| fs.recover().map(|_| ()))),
        ("replace_data", Box::new(move |fs| match fs.replace_data(id, b"x", false) {
            Replaced::NotLanded { cause, unwound: false } => Err(cause),
            o => panic!("{o:?}"),
        })),
    ];
    let mut bad = Vec::new();
    for autocommit in [true, false] {
        for (name, op) in &ops {
            let mut fs = poisoned();
            fs.set_autocommit(autocommit);
            let w0 = fs.test_device_mut().writes;
            let r = op(&mut fs);
            let wrote = fs.test_device_mut().writes - w0;
            if !(matches!(r, Err(FileSystemError::MustRemount)) && wrote == 0) {
                bad.push(format!("autocommit={autocommit} {name}: {r:?} writes={wrote}"));
            }
            assert_ne!(fs.standing(), Standing::Settled, "{name} cleared the standing");
        }
    }
    assert!(bad.is_empty(), "not MustRemount-with-no-write: {bad:#?}");
}

// ------------------------------------------------------------------ r9: the counters the kernel's fence relies on

#[test]
fn r9_commits_count_every_landed_commit_and_issued_counts_every_slot_write() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let opa = |fs: &mut UnaFS<Dev>| ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let k = slot_k(&base, NV, &opa);
    // Read-back Landed: both move by one.
    let mut fs = mount(&base, NV);
    let s0 = fs.commit_stats();
    fs.test_device_mut().fault = Some((k, Mode::ErrAfter));
    let r = opa(&mut fs);
    let s1 = fs.commit_stats();
    eprintln!("[r9] ErrAfter on the slot write: {r:?}; commits {} -> {}, issued {} -> {}", s0.commits, s1.commits, s0.slot_writes_issued, s1.slot_writes_issued);
    assert!(matches!(r, Ans::Landed(_)));
    assert_eq!(s1.commits, s0.commits + 1, "a commit settled Landed by read-back is counted");
    assert_eq!(s1.slot_writes_issued, s0.slot_writes_issued + 1);
    // N2 NotLanded (ErrBefore, the read-back works): issued moves, commits does not.
    let mut fs = mount(&base, NV);
    let s0 = fs.commit_stats();
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    assert!(matches!(opa(&mut fs), Ans::NotLanded { .. }));
    let s1 = fs.commit_stats();
    assert_eq!((s1.commits, s1.slot_writes_issued), (s0.commits, s0.slot_writes_issued + 1));
    // Unknown: issued moves, commits does not.
    let mut fs = mount(&base, NV);
    let s0 = fs.commit_stats();
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    assert!(matches!(opa(&mut fs), Ans::Unknown(_)));
    let s1 = fs.commit_stats();
    assert_eq!((s1.commits, s1.slot_writes_issued), (s0.commits, s0.slot_writes_issued + 1));
    // N1 (a data write refused): neither moves — "nothing issued since I looked" holds.
    let mut fs = mount(&base, NV);
    let s0 = fs.commit_stats();
    fs.test_device_mut().fault = Some((0, Mode::ErrBefore));
    assert!(matches!(opa(&mut fs), Ans::NotLanded { .. }));
    let s1 = fs.commit_stats();
    assert_eq!((s1.commits, s1.slot_writes_issued), (s0.commits, s0.slot_writes_issued));
    // A clean replace: both by one.
    let mut fs = mount(&base, NV);
    let s0 = fs.commit_stats();
    assert!(matches!(opa(&mut fs), Ans::Landed(_)));
    let s1 = fs.commit_stats();
    assert_eq!((s1.commits, s1.slot_writes_issued), (s0.commits + 1, s0.slot_writes_issued + 1));
}

// ------------------------------------------------------------------ r10: no standalone fate

#[test]
fn r10_a_fresh_mount_carries_no_fate_and_a_refusal_moves_nothing() {
    let (base, root, _a, _b) = two_files();
    let mut fs = UnaFS::mount(Dev::over(base.clone(), NV)).unwrap();
    assert_eq!(fs.standing(), Standing::Settled);
    assert_eq!((fs.commit_stats().commits, fs.commit_stats().slot_writes_issued), (0, 0));
    fs.create_file(root, "c".into()).unwrap();
    let s0 = fs.commit_stats();
    assert!(fs.write_data(999_999, 0, b"x").is_err());
    let r = fs.replace_data(999_999, b"x", false);
    assert!(matches!(r, Replaced::NotLanded { cause: FileSystemError::NotFound, unwound: false }), "{r:?}");
    assert_eq!(fs.commit_stats().slot_writes_issued, s0.slot_writes_issued, "a refusal issues no slot write");
    // An empty commit lands (a new root) and its answer says so; nothing else carries a fate.
    assert!(fs.commit_answer().is_ok());
}

// ------------------------------------------------------------------ r11: the caller's open transaction under faults

#[test]
fn r11_caller_transaction_never_half_applied() {
    let (base, root, a, _b) = two_files();
    let old_a = pattern(1, BLK);
    let new_a = pattern(7, 3 * BLK);
    let xdata = pattern(5, 2 * BLK);
    let setup = |fs: &mut UnaFS<Dev>| {
        fs.set_autocommit(false);
        let x = fs.create_file(root, "x.txt".into()).unwrap();
        fs.write_data(x, 0, &xdata).unwrap();
        fs.test_device_mut().writes = 0;
        fs.test_device_mut().reads = 0;
    };
    let mut fs = mount(&base, NV);
    setup(&mut fs);
    assert!(matches!(fs.replace_data(a, &new_a, false), Replaced::Staged(())));
    let (nw, nr) = (fs.test_device_mut().writes, fs.test_device_mut().reads);
    let mut counts = BTreeMap::<String, u64>::new();
    let mut cases: Vec<Box<dyn Fn(&mut Dev)>> = Vec::new();
    for k in 0..nw {
        for m in [Mode::ErrBefore, Mode::ErrAfter] {
            cases.push(Box::new(move |d: &mut Dev| d.fault = Some((k, m))));
            cases.push(Box::new(move |d: &mut Dev| {
                d.fault = Some((k, m));
                d.arm_read_fail = 3;
            }));
        }
    }
    for j in 0..nr {
        cases.push(Box::new(move |d: &mut Dev| d.read_fault = Some(j)));
    }
    for arm in &cases {
        let mut fs = mount(&base, NV);
        setup(&mut fs);
        arm(fs.test_device_mut());
        let r = fs.replace_data(a, &new_a, false);
        let st = fs.standing();
        fs.test_device_mut().revive();
        let (tag, expect_x, expect_new) = match &r {
            Replaced::Staged(()) => ("Staged", true, true),
            Replaced::NotLanded { unwound: false, .. } => ("NotLanded-kept", true, false),
            Replaced::NotLanded { unwound: true, .. } => ("NotLanded-unwound", false, false),
            o => panic!("{o:?}"),
        };
        *counts.entry(format!("{tag} {st:?}")).or_default() += 1;
        if st != Standing::Settled {
            continue;
        }
        assert!(fs.commit_answer().is_ok(), "{tag}: the caller's commit");
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        let x = m.resolve_path("/x.txt");
        assert_eq!(x.is_ok(), expect_x, "{tag}: x.txt presence");
        if let Ok(x) = x {
            assert_eq!(data_of(&mut m, x), xdata, "{tag}: x.txt half applied");
        }
        let d = data_of(&mut m, a);
        assert!(d == old_a || d == new_a, "{tag}: a.txt neither old nor new");
        assert_eq!(d == new_a, expect_new, "{tag}: a.txt");
        assert!(m.fsck(false).unwrap().is_clean(), "{tag}: fsck");
    }
    eprintln!("[r11] {} runs: {counts:?}", cases.len());
}

// ------------------------------------------------------------------ r12: v6 -> v7 migration then replace, every fault

#[test]
fn r12_v6_volume_replace_every_fault() {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(NV), 0, unafs::superblock::VERSION_INDEXED).unwrap();
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 2 * BLK)).unwrap();
    let old = pattern(1, 2 * BLK);
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(2, 3 * BLK);
    let mut t = Tally::default();
    for path in [Path::Auto, Path::Split] {
        let op = |fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, false).map(unit_as(doc));
        let go = |arm: &dyn Fn(&mut Dev)| {
            let mut fs = mount(&base, NV);
            arm(fs.test_device_mut());
            let a = match path {
                Path::Auto => ans(op(&mut fs)),
                Path::Split => ans(split_drive(&mut fs, op)),
            };
            finish(fs, a, root)
        };
        let clean = go(&|_| {});
        assert!(matches!(clean.ans, Ans::Landed(_)));
        for k in 0..clean.writes {
            for mode in MODES {
                for rf in [0u64, 1, 2, 1000] {
                    let r = go(&|d: &mut Dev| {
                        d.fault = Some((k, mode));
                        d.arm_read_fail = rf;
                    });
                    let mut m = UnaFS::mount(r.medium.clone()).unwrap();
                    let d = data_of(&mut m, doc);
                    assert!(d == old || d == new, "{path:?} k={k} {mode:?} rf={rf}: torn");
                    assert!(m.fsck(false).unwrap().is_clean(), "{path:?} k={k} {mode:?} rf={rf}: fsck");
                    let side = if d == new { Side::New } else { Side::Old };
                    judge(&r, side, &mut t, &format!("v6 {path:?} k={k} {mode:?} rf={rf}"));
                }
            }
        }
    }
    eprintln!("[r12] v6 every fault: {}", t.line());
}

#[test]
fn r12b_a_read_back_landed_first_migration_commit_finishes_and_the_volume_stays_paged() {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(NV), 0, unafs::superblock::VERSION_INDEXED).unwrap();
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 2 * BLK)).unwrap();
    let base = fs.test_device_mut().flatten();
    drop(fs);
    let new = pattern(2, 3 * BLK);
    let mut fs = mount(&base, NV);
    assert!(matches!(fs.replace_data(doc, &new, false), Replaced::Landed(())));
    let first = fs.test_device_mut().slot_writes[0];
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((first, Mode::ErrAfter));
    let r = fs.replace_data(doc, &new, false);
    assert!(matches!(r, Replaced::Landed(())), "{r:?}");
    assert_eq!(fs.standing(), Standing::Settled);
    fs.create_file(root, "after.txt".into()).unwrap(); // another commit on the same instance
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert_eq!(m.superblock().version, unafs::superblock::VERSION_PAGED_MAPS, "the migration finished");
    assert_eq!(data_of(&mut m, doc), new);
    assert!(m.resolve_path("/after.txt").is_ok());
    assert!(m.fsck(false).unwrap().is_clean());
}

// ------------------------------------------------------------------ r13: a full versioned volume, the drops' commits

#[test]
fn r13_full_volume_drop_commit_faults() {
    let mut t = Tally::default();
    for path in [Path::Auto, Path::Split] {
        let (mut fs0, doc) = full(6, 4, true);
        let all: Vec<(u64, u64)> = fs0.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect(); // UNAFSPERMIT (SR10262)
        let base = fs0.test_device_mut().flatten();
        let root = fs0.superblock().root_inode;
        let old = {
            let mut f = fs0;
            data_of(&mut f, doc)
        };
        let new = pattern(5, 6 * BLK);
        let op = |fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, true).map(unit_as(doc));
        let go = |arm: &dyn Fn(&mut Dev)| {
            let mut fs = mount(&base, 512);
            fs.set_versioning(true);
            arm(fs.test_device_mut());
            let a = fs
                .with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| match path {
                    Path::Auto => ans(op(fs)),
                    Path::Split => ans(split_drive(fs, op)),
                })
                .unwrap();
            finish(fs, a, root)
        };
        let clean = go(&|_| {});
        for k in 0..clean.writes {
            for mode in MODES {
                for rf in [0u64, 1, 1000] {
                    let r = go(&|d: &mut Dev| {
                        d.fault = Some((k, mode));
                        d.arm_read_fail = rf;
                    });
                    if let Ans::NotLanded { cause, .. } = &r.ans {
                        assert!(!(cause.contains("NoSpace") && r.standing != Standing::Settled), "full {path:?} k={k} {mode:?} rf={rf}: NoSpace from a non-Settled instance");
                    }
                    let mut m = UnaFS::mount(r.medium.clone()).unwrap();
                    let d = data_of(&mut m, doc);
                    assert!(d == old || d == new, "{path:?} k={k} {mode:?}: torn");
                    let side = if d == new { Side::New } else { Side::Old };
                    judge(&r, side, &mut t, &format!("full {path:?} k={k} {mode:?} rf={rf}"));
                }
            }
        }
    }
    eprintln!("[r13] full-volume drops: {}", t.line());
}

#[test]
fn r13b_full_volume_reaches_the_drop() {
    let (mut fs0, doc) = full(6, 4, true);
    let all: Vec<(u64, u64)> = fs0.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect(); // UNAFSPERMIT (SR10262)
    let base = fs0.test_device_mut().flatten();
    let mut fs = mount(&base, 512);
    fs.set_versioning(true);
    let r = fs.with_room_permit(unafs::RoomPermit::versions(all), |fs| ans(fs.replace_data(doc, &pattern(5, 6 * BLK), true).map(unit_as(doc)))).unwrap();
    assert!(matches!(r, Ans::Landed(_)), "{r:?}");
    assert!(fs.test_device_mut().slot_writes.len() >= 2, "no drop commit");
}

// ------------------------------------------------------------------ r14: a drop lands, the retry fails

#[test]
fn r14_a_landed_drop_then_a_failed_retry_is_notlanded_and_the_permit_names_the_drop() {
    // UNAFSPERMIT (SR10262): CHANGED — the drop runs inside a permit, and what it removed is named: `last_permitted` is
    // the listed version and `versions_permitted` moved by one, though the replace is NotLanded.
    let (mut fs0, doc) = full(6, 4, true);
    let all: Vec<(u64, u64)> = fs0.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect();
    let base = fs0.test_device_mut().flatten();
    let new = pattern(5, 6 * BLK);
    let mut fs = mount(&base, 512);
    fs.set_versioning(true);
    let _ = fs.with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| fs.replace_data(doc, &new, true).map(unit_as(doc))).unwrap();
    let slots = fs.test_device_mut().slot_writes.clone();
    let mut hits = 0;
    for k in (slots[0] + 1)..slots[1] {
        let mut fs = mount(&base, 512);
        fs.set_versioning(true);
        let (c0, p0) = (fs.commit_stats().commits, fs.commit_stats().versions_permitted);
        fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
        let r = fs.with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| ans(fs.replace_data(doc, &new, true).map(unit_as(doc)))).unwrap();
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        let is_new = data_of(&mut m, doc) == new;
        assert!(matches!(r, Ans::NotLanded { .. }), "k={k}: {r:?}");
        assert!(!is_new, "k={k}: NotLanded and the medium holds the new file");
        assert_eq!(fs.commit_stats().commits, c0 + 1, "k={k}: the drop's commit (it carries no change of the replace)");
        assert_eq!(fs.commit_stats().versions_permitted, p0 + 1, "k={k}: the drop is counted");
        assert_eq!(fs.last_permitted(), &all[..], "k={k}: the drop is named");
        hits += 1;
    }
    eprintln!("[r14] runs where the drop landed and the retry failed: {hits}, each NotLanded with the old file");
    assert!(hits > 0);
}

// ------------------------------------------------------------------ r15: a valid record that is neither old nor new

/// A device that, at its first root-slot write, puts a DIFFERENT valid record in that slot (another writer, a misdirected
/// write) and answers an error.
struct Third {
    d: Dev,
    armed: bool,
}

impl BlockDevice for Third {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), StorageError> {
        self.d.read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        self.d.write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.d.block_count()
    }
    fn flush(&mut self) -> Result<(), StorageError> {
        self.d.flush()
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), StorageError> {
        if self.armed && id == unafs::root::ROOT_BLOCK {
            self.armed = false;
            let mut rec = unafs::root::RootRecord::from_sector(buf).expect("a root record");
            rec.free_blocks ^= 1; // valid (checksummed), the new generation, and neither the old nor the new record
            let mut sector_bytes = [0u8; 512];
            sector_bytes[..unafs::ROOT_RECORD_SIZE].copy_from_slice(&rec.to_bytes());
            self.d.write_sector_in_block(id, sector, &sector_bytes)?;
            return Err(io("misdirected"));
        }
        self.d.write_sector_in_block(id, sector, buf)
    }
}

#[test]
fn r15_a_valid_record_that_is_neither_old_nor_new_is_unknown() {
    let (base, _root, a, b) = two_files();
    let new_a = pattern(7, BLK);
    // In the instance: the unwind's read-back finds a third valid record.
    let mut fs = UnaFS::mount(Third { d: Dev::over(base.clone(), NV), armed: true }).unwrap();
    let r = fs.replace_data(a, &new_a, false);
    assert!(matches!(r, Replaced::Unknown { .. }), "a third valid record must be Unknown: {r:?}");
    assert_eq!(fs.standing(), Standing::Unknown);
    let Replaced::Unknown { doubt, .. } = r else { unreachable!() };
    assert!(matches!(doubt.resolve(fs.test_device_mut()), Landing::Unknown(_)));
    // Late: a doubt whose medium now carries another valid record of a different shape.
    let (d, medium) = doubt_of_a(&base, a, &new_a);
    let mut m2 = UnaFS::mount(medium).unwrap();
    assert!(matches!(m2.replace_data(b, &pattern(8, 3 * BLK), false), Replaced::Landed(())));
    let active = unafs::root::read_active(m2.test_device_mut()).unwrap().unwrap().0;
    assert!(active != d.old() && active != d.new_root(), "the medium carries a third record");
    assert!(matches!(d.resolve(&mut m2.test_device_mut().medium()), Landing::Unknown(_)));
}

// ------------------------------------------------------------------ grow after a read-back landing

#[test]
fn grow_whose_grow_commit_lands_by_read_back_finishes() {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(NV), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    fs.create_file(root, "g.txt".into()).unwrap();
    let mut img = (*fs.test_device_mut().flatten()).clone();
    drop(fs);
    let to = NV + 256;
    img.resize((NV as usize + 512) * BLK, 0);
    let base = Arc::new(img);
    let dev = || Dev::over(base.clone(), NV + 512);
    let mut probe = UnaFS::mount(dev()).unwrap();
    probe.test_device_mut().writes = 0;
    probe.grow(to).unwrap();
    let grow_slot = probe.test_device_mut().slot_writes[0];
    // ErrAfter: the GROW root lands and the write answers an error; the read-back settles it Landed and grow re-runs
    // itself from the top (the interrupted-grow path); ErrBefore: N2, NotLanded, grow answers Err with nothing landed.
    for (mode, want_ok) in [(Mode::ErrAfter, true), (Mode::ErrBefore, false)] {
        let mut fs = UnaFS::mount(dev()).unwrap();
        fs.test_device_mut().writes = 0;
        fs.test_device_mut().fault = Some((grow_slot, mode));
        let c0 = fs.commit_stats().commits;
        let r = fs.grow(to);
        let moved = fs.commit_stats().commits - c0;
        eprintln!("[grow] GROW commit {mode:?}: {r:?} standing {:?} commits moved {moved}", fs.standing());
        assert_eq!(r.is_ok(), want_ok, "{mode:?}: {r:?}");
        if !want_ok {
            assert_eq!(moved, 0, "{mode:?}: nothing of the grow landed");
        }
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        if m.superblock().block_count != to {
            assert!(r.is_err());
            m.grow(to).unwrap(); // a new mount and grow run it
        }
        let mut m = UnaFS::mount(m.test_device_mut().medium()).unwrap();
        assert_eq!(m.superblock().block_count, to);
        assert!(m.resolve_path("/g.txt").is_ok());
        assert!(m.fsck(false).unwrap().is_clean());
    }
}
