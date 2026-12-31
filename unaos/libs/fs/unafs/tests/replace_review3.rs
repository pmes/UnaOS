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

//! UNAFSCONTRACT3 (LEDGER SR10250): the third S2 review's tests x1..x11 (scratch/unafsreview3/zz_review3.rs), adapted to
//! the corrected contract, and the arc's own: the multi-commit census, snapshot_drop's counter rule over every fault, the
//! split path's version-drop flip in doubt, and the digest cost bench (`#[ignore]`).
//! Every answer is judged against the medium as a remount reads it after a cut.

#[path = "common/replace_harness.rs"]
mod harness;
use harness::*;

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const NV: u64 = 4096;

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
    let d = fs.test_device_mut();
    d.writes = 0;
    d.reads = 0;
    d.flushes = 0;
    fs
}

fn v6_doc() -> (Arc<Vec<u8>>, u64) {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(NV), 0, unafs::superblock::VERSION_INDEXED).unwrap();
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.write_data(doc, 0, &pattern(1, 2 * BLK)).unwrap();
    (fs.test_device_mut().flatten(), doc)
}

// ---------------------------------------------------------------- x1: a device whose failed flush forgets, and the latch

/// Write-back over `Dev`. The first flush after a root-slot write fails AND (as Linux does after an fsync EIO) the dirty
/// pages are marked clean: still returned by reads, never written to the medium by a later flush. Outside the device
/// contract (clause F).
struct Forget {
    inner: Dev,
    ghost: HashMap<u64, Vec<u8>>,
    fired: bool,
}

impl BlockDevice for Forget {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), StorageError> {
        if !self.inner.cache.contains_key(&id) {
            if let Some(g) = self.ghost.get(&id) {
                buf.copy_from_slice(g);
                return Ok(());
            }
        }
        self.inner.read_block(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        self.ghost.remove(&id);
        self.inner.write_block(id, buf)
    }
    fn block_count(&self) -> u64 {
        self.inner.block_count()
    }
    fn flush(&mut self) -> Result<(), StorageError> {
        if self.inner.slot_issued && !self.fired {
            self.fired = true;
            for (b, bytes) in std::mem::take(&mut self.inner.cache) {
                self.ghost.insert(b, bytes);
            }
            return Err(io("fsync EIO"));
        }
        self.inner.flush()
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), StorageError> {
        if let Some(g) = self.ghost.remove(&id) {
            self.inner.cache.insert(id, g);
        }
        self.inner.write_sector_in_block(id, sector, buf)
    }
}

fn forget_over(base: &Arc<Vec<u8>>) -> Forget {
    let mut inner = Dev::over(base.clone(), NV);
    inner.write_back = true;
    Forget { inner, ghost: HashMap::new(), fired: false }
}

#[test]
fn x1_a_flush_that_fails_and_forgets_is_out_of_contract_and_the_latch_closes_it() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    // Raw: the recorded price of a device outside clause F (the host FileDevice before SR10250).
    let mut fs = UnaFS::mount(forget_over(&base)).unwrap();
    fs.test_device_mut().inner.slot_issued = false;
    let landed = matches!(fs.replace_data(a, &new_a, false), Replaced::Landed(()));
    let mut m = UnaFS::mount(fs.test_device_mut().inner.medium()).unwrap();
    let raw_new = data_of(&mut m, a) == new_a;
    eprintln!("[x1] raw forgetting device: answer Landed={landed} medium new={raw_new}");
    assert!(landed && !raw_new, "the out-of-contract false Landed should reproduce on the raw device");
    // Latched: the first failed flush fails every later call, so no resolve can read the forgotten cache as landed.
    let mut fs = UnaFS::mount(unafs::storage::Latch::new(forget_over(&base))).unwrap();
    fs.test_device_mut().inner_mut().inner.slot_issued = false;
    let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let mut m = UnaFS::mount(fs.test_device_mut().inner_mut().inner.medium()).unwrap();
    let on_new = data_of(&mut m, a) == new_a;
    eprintln!("[x1] latched: answer {r:?} medium new={on_new} standing={:?}", fs.standing());
    assert!(matches!(r, Ans::Unknown(_)), "latched: {r:?}");
    assert!(!on_new);
    assert_eq!(fs.standing(), Standing::Unknown);
}

#[test]
fn x1b_file_device_latches_its_first_write_or_flush_error_for_the_file() {
    use unafs::BlockDevice as _;
    let path = "/dev/full";
    if !std::path::Path::new(path).exists() {
        eprintln!("[x1b] no /dev/full on this host: skipped");
        return;
    }
    let mut buf = vec![0u8; BLK];
    // A failed write latches; reads (which /dev/full serves) fail from then on, in this value and in a reopened one.
    let mut d = unafs::FileDevice::open(path).unwrap();
    let before = d.read_block(0, &mut buf).is_ok();
    let w = d.write_block(0, &buf);
    let after = d.read_block(0, &mut buf);
    let fl = d.flush();
    let mut again = unafs::FileDevice::open(path).unwrap();
    let reopened = again.read_block(0, &mut buf);
    eprintln!("[x1b] /dev/full: read before={before} write={w:?} read after={after:?} flush={fl:?} reopened read={reopened:?}");
    // /dev/full fails every write (ENOSPC) and every fsync (EINVAL) on Linux: the first failure latches the file.
    assert!(w.is_err() && after.is_err() && fl.is_err() && reopened.is_err());
}

// ---------------------------------------------------------------- x2, x3: late resolves that are true

#[test]
fn x2_late_resolve_after_identical_rerun_is_landed_and_true() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let opa = |fs: &mut UnaFS<Dev>| ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let k = {
        let mut fs = mount(&base, NV);
        assert!(matches!(opa(&mut fs), Ans::Landed(_)));
        fs.test_device_mut().slot_writes[0]
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let Ans::Unknown(d) = opa(&mut fs) else { panic!() };
    let mut m2 = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert!(matches!(opa(&mut m2), Ans::Landed(_)));
    let late = d.resolve(&mut m2.test_device_mut().medium());
    let mut m3 = UnaFS::mount(m2.test_device_mut().medium()).unwrap();
    let new = data_of(&mut m3, a) == new_a;
    eprintln!("[x2] late resolve after the identical re-run = {late:?}; medium new={new}");
    assert!(late != Landing::Landed || new, "a late Landed with other bytes on the medium");
    assert!(matches!(late, Landing::Landed | Landing::Unknown(_)), "never NotLanded once another commit landed: {late:?}");
}

#[test]
fn x3_empty_commit_doubt_and_late_resolve() {
    let (base, _root, _a, _b) = two_files();
    let k = {
        let mut fs = mount(&base, NV);
        fs.commit().unwrap();
        assert!(!fs.test_device_mut().slot_writes.is_empty(), "an empty commit writes a root slot");
        fs.test_device_mut().slot_writes[0]
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let e = fs.commit_answer().unwrap_err();
    let CommitFate::Unknown(d) = e.fate else { panic!("{e:?}") };
    let mut m2 = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    m2.commit().unwrap();
    let active = unafs::root::read_active(m2.test_device_mut()).unwrap().unwrap().0;
    let late = d.resolve(&mut m2.test_device_mut().medium());
    eprintln!("[x3] doubt ident_blocks={:?}; after another empty commit: record equal={} late={late:?}", d.ident_blocks(), active == d.new_root());
    // An empty commit writes no tree block: its identity is empty. The other mount's empty commit from the same root
    // writes a record equal in every field, so the active tree IS the tree the doubt's commit names (the reviewer's
    // "identical tree; not false"). A late Landed must never come with another record.
    if late == Landing::Landed {
        assert_eq!(active, d.new_root(), "a late Landed with a different active record");
    }
}

// ---------------------------------------------------------------- x4: ten existing verbs, the slot write lands and errors

type Op = Box<dyn Fn(&mut UnaFS<Dev>, &Ids) -> Result<u64, FileSystemError>>;
struct Ids {
    root: u64,
    a: u64,
    b: u64,
}

fn verbs() -> Vec<(&'static str, Op)> {
    vec![
        ("write_data", Box::new(|fs, i| fs.write_data(i.a, 0, &pattern(5, 2 * BLK)).map(|_| 0))),
        ("truncate_data", Box::new(|fs, i| fs.truncate_data(i.a, 10).map(|_| 0))),
        ("unlink", Box::new(|fs, i| fs.unlink(i.root, "b.txt"))),
        ("create_file", Box::new(|fs, i| fs.create_file(i.root, "c.txt".into()))),
        ("mkdir", Box::new(|fs, i| fs.mkdir(i.root, "d".into()))),
        ("rename", Box::new(|fs, i| fs.rename(i.root, "a.txt", i.root, "z.txt").map(|_| 0))),
        ("set_attribute", Box::new(|fs, i| fs.set_attribute(i.b, "k".into(), s("v")).map(|_| 0))),
        ("set_times", Box::new(|fs, i| fs.set_times(i.b, 1, 2, 3).map(|_| 0))),
        ("snapshot_create", Box::new(|fs, _| fs.snapshot_create("s".into(), "t".into(), 9))),
        ("replace_data", Box::new(|fs, i| match fs.replace_data(i.a, &pattern(6, BLK), false) {
            Replaced::Landed(()) => Ok(0),
            Replaced::NotLanded { cause, .. } | Replaced::Unknown { cause, .. } => Err(cause),
            o => panic!("{o:?}"),
        })),
    ]
}

#[test]
fn x4_existing_verbs_when_the_slot_write_errors() {
    let (base, root, a, b) = two_files();
    let ids = Ids { root, a, b };
    let mut bad = Vec::new();
    let mut runs = 0;
    for (name, op) in verbs() {
        let mut clean = mount(&base, NV);
        let want = op(&mut clean, &ids).unwrap();
        let slots = clean.test_device_mut().slot_writes.clone();
        assert_eq!(slots.len(), 1, "{name}: one commit");
        let clean_img = clean.test_device_mut().medium().flatten();
        for mode in [Mode::ErrAfter, Mode::ErrBefore] {
            let mut fs = mount(&base, NV);
            fs.test_device_mut().fault = Some((slots[0], mode));
            let r = op(&mut fs, &ids);
            let img = fs.test_device_mut().medium().flatten();
            let act = |im: Arc<Vec<u8>>| unafs::root::read_active(&mut Dev::over(im, NV)).unwrap().unwrap().0;
            let line = format!("{name} {mode:?}: r={r:?} standing={:?}", fs.standing());
            runs += 1;
            match &r {
                Ok(v) if *v == want && img == clean_img => {}
                Err(_) if act(img.clone()) == act(base.clone()) => {}
                _ => bad.push(line),
            }
        }
    }
    eprintln!("[x4] {runs} runs (ten verbs x ErrAfter/ErrBefore on the slot write), {} wrong", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
}

// ---------------------------------------------------------------- x5: the read view after a read-back Landed

#[test]
fn x5_read_view_reads_committed_tree_after_failed_reload() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let k = {
        let mut fs = mount(&base, NV);
        assert!(matches!(fs.replace_data(a, &new_a, false), Replaced::Landed(())));
        fs.test_device_mut().slot_writes[0]
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrAfter));
    let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let view = data_of(&mut fs, a);
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    let medium = data_of(&mut m, a);
    eprintln!("[x5] answer={r:?} standing={:?} view new={} medium new={}", fs.standing(), view == new_a, medium == new_a);
    assert!(matches!(r, Ans::Landed(_)));
    assert_eq!(view, medium, "the read view is the medium's tree");
}

// ---------------------------------------------------------------- x6: the old digest's crafted second preimage

/// fs.rs `block_digest` as SR10246 shipped it (a 64-bit multiply-xorshift), copied to craft the collision.
fn old_digest(block: u64, bytes: &[u8]) -> u64 {
    const M: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h = block.wrapping_mul(M) ^ (bytes.len() as u64);
    for w in bytes.chunks_exact(8) {
        h = (h ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(M);
        h ^= h >> 29;
    }
    h ^= h >> 32;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^ (h >> 32)
}

/// Bytes different from `a` everywhere but with the same OLD digest at `block` (the last word solves for the state).
fn collide(block: u64, a: &[u8], tag: u8) -> Vec<u8> {
    const M: u64 = 0x9E37_79B9_7F4A_7C15;
    let run = |bytes: &[u8]| {
        let mut h = block.wrapping_mul(M) ^ (a.len() as u64);
        for w in bytes.chunks_exact(8) {
            h = (h ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(M);
            h ^= h >> 29;
        }
        h
    };
    let target = run(a);
    let mut b = pattern(tag, a.len());
    let n = b.len();
    let h = run(&b[..n - 8]);
    let mut x = target;
    for _ in 0..3 {
        x = target ^ (x >> 29);
    }
    let minv = {
        let mut inv: u64 = 1;
        for _ in 0..7 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(M.wrapping_mul(inv)));
        }
        inv
    };
    let w = x.wrapping_mul(minv) ^ h;
    b[n - 8..].copy_from_slice(&w.to_le_bytes());
    assert_eq!(old_digest(block, a), old_digest(block, &b));
    assert_ne!(a, &b[..]);
    b
}

#[test]
fn x6_late_resolve_after_a_crafted_colliding_save_is_unknown() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let opa = |fs: &mut UnaFS<Dev>, bytes: &[u8]| ans(fs.replace_data(a, bytes, false).map(unit_as(a)));
    let (k, data_block) = {
        let mut fs = mount(&base, NV);
        assert!(matches!(opa(&mut fs, &new_a), Ans::Landed(_)));
        let blk = fs.test_device_mut().over.iter().find(|(_, v)| v[..] == new_a[..]).map(|(b, _)| *b).unwrap();
        (fs.test_device_mut().slot_writes[0], blk)
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let Ans::Unknown(d) = opa(&mut fs, &new_a) else { panic!() };
    let evil = collide(data_block, &new_a, 0x5A);
    let mut m2 = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    assert!(matches!(opa(&mut m2, &evil), Ans::Landed(_)));
    let late = d.resolve(&mut m2.test_device_mut().medium());
    let mut m3 = UnaFS::mount(m2.test_device_mut().medium()).unwrap();
    let on = data_of(&mut m3, a);
    eprintln!("[x6] data block {data_block}; the crafted save landed there; late resolve = {late:?}; medium holds the doubt's bytes = {}", on == new_a);
    assert!(on != new_a, "the crafted bytes are on the medium");
    assert!(matches!(late, Landing::Unknown(_)), "SHA-256 identity: the crafted block must not match: {late:?}");
}

// ---------------------------------------------------------------- x7: snapshot_drop's counter rule

#[test]
fn x7_snapshot_drop_err_after_its_enqueue_commit_landed_is_on_the_medium() {
    let (base, _root, _a, _b) = two_files();
    let base2 = {
        let mut fs = mount(&base, NV);
        fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
        fs.test_device_mut().flatten()
    };
    let g = mount(&base2, NV).snapshot_index().unwrap()[0].generation;
    let slots = {
        let mut fs = mount(&base2, NV);
        fs.snapshot_drop(g).unwrap();
        fs.test_device_mut().slot_writes.clone()
    };
    assert_eq!(slots.len(), 2, "enqueue commit, drain commit");
    for rf in [0u64, 1] {
        let mut fs = mount(&base2, NV);
        fs.test_device_mut().fault = Some((slots[1], Mode::ErrBefore));
        fs.test_device_mut().arm_read_fail = rf;
        let c0 = fs.commit_stats().commits;
        let r = fs.snapshot_drop(g);
        let moved = fs.commit_stats().commits - c0;
        let left = UnaFS::mount(fs.test_device_mut().medium()).unwrap().snapshot_index().unwrap().len();
        eprintln!("[x7] rf={rf}: answer={r:?} standing={:?} commits+{moved}; snapshots on the medium after = {left}", fs.standing());
        assert!(r.is_err() && moved >= 1 && left == 0, "the counter rule: Err with commits moved = the drop is on the medium");
    }
}

/// THE snapshot_drop rule (SR10250), judged against the medium.
fn snapshot_rule(r: &Result<(), FileSystemError>, moved: u64, st: Standing, on_medium_dropped: bool) -> &'static str {
    match r {
        Ok(()) => {
            assert!(on_medium_dropped, "Ok and the snapshot is still on the medium");
            "ok"
        }
        Err(_) if moved > 0 => {
            assert!(on_medium_dropped, "Err with commits moved and the snapshot still on the medium");
            "err-dropped"
        }
        Err(e) if st == Standing::Unknown && !matches!(e, FileSystemError::MustRemount) => "err-maybe",
        Err(_) => {
            assert!(!on_medium_dropped, "Err, unmoved, not in doubt, and the drop IS on the medium");
            "err-kept"
        }
    }
}

#[test]
fn snapshot_drop_every_fault_by_the_counter_rule() {
    let mut tally: std::collections::BTreeMap<&str, u64> = Default::default();
    for v6 in [false, true] {
        let (base, _) = if v6 { v6_doc() } else { let (b, _, a, _) = two_files(); (b, a) };
        let base2 = {
            let mut fs = mount(&base, NV);
            fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
            fs.test_device_mut().flatten()
        };
        let g = mount(&base2, NV).snapshot_index().unwrap()[0].generation;
        let writes = {
            let mut fs = mount(&base2, NV);
            fs.snapshot_drop(g).unwrap();
            fs.test_device_mut().writes
        };
        for k in 0..writes {
            for mode in MODES {
                for rf in [0u64, 1, 1000] {
                    let mut fs = mount(&base2, NV);
                    fs.test_device_mut().fault = Some((k, mode));
                    fs.test_device_mut().arm_read_fail = rf;
                    let c0 = fs.commit_stats().commits;
                    let r = fs.snapshot_drop(g);
                    let moved = fs.commit_stats().commits - c0;
                    let st = fs.standing();
                    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
                    let dropped = m.snapshot_index().unwrap().is_empty();
                    assert!(m.fsck(false).unwrap().is_clean(), "v6={v6} k={k} {mode:?} rf={rf}: fsck");
                    *tally.entry(snapshot_rule(&r, moved, st, dropped)).or_default() += 1;
                }
            }
        }
    }
    eprintln!("[snapdrop] every write fault x 5 modes x read-back {{ok, 1 failed, all failed}}, v7 and v6: {tally:?}");
    assert!(tally.get("err-dropped").copied().unwrap_or(0) > 0 && tally.get("err-kept").copied().unwrap_or(0) > 0);
}

// ---------------------------------------------------------------- x8: a doubt that is not the save's, four shapes

#[test]
fn x8_a_doubt_the_answer_did_not_carry_never_answers_the_save() {
    // (a) v6: the second migration commit in doubt after the save landed.
    let (base, doc) = v6_doc();
    let new = pattern(2, 3 * BLK);
    let slots = {
        let mut fs = mount(&base, NV);
        assert!(matches!(fs.replace_data(doc, &new, false), Replaced::Landed(())));
        fs.test_device_mut().slot_writes.clone()
    };
    assert!(slots.len() >= 2);
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((*slots.last().unwrap(), Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let r = ans(fs.replace_data(doc, &new, false).map(unit_as(doc)));
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    let saved = data_of(&mut m, doc) == new;
    eprintln!("[x8a] v6 second migration commit in doubt: verb={r:?} standing={:?} medium has the save={saved}", fs.standing());
    // UNAFSCONTRACT4 (SR10258): CHANGED. The slot write itself failed and the settle could not read block 1 back, so the
    // crate cannot show the root block whole (on a read-modify-write device both slots could be gone): Unknown with
    // VolumeAtRisk carrying the landed first commit (R0, R1) — conservative where Landed was true — and that doubt resolves
    // Landed on the medium, never NotLanded.
    assert!(saved && fs.standing() == Standing::Unknown);
    match &r {
        Ans::Landed(_) => {}
        Ans::Unknown(d) => {
            assert!(d.at_risk() && d.carries_landed(), "{d:?}");
            assert_eq!(d.resolve(&mut fs.test_device_mut().medium()), Landing::Landed);
        }
        r => panic!("v6 second commit in doubt: {r:?}"),
    }

    // (b) and (d): a full versioned volume, the version-drop commit's slot write in doubt, autocommit and split.
    for path in [Path::Auto, Path::Split] {
        let (mut fs0, doc) = full(6, 4, true);
        let all: Vec<(u64, u64)> = fs0.versions(doc).unwrap().iter().map(|v| (doc, v.seq)).collect(); // UNAFSPERMIT (SR10262)
        let base = fs0.test_device_mut().flatten();
        let new = pattern(5, 6 * BLK);
        let op = |fs: &mut UnaFS<Dev>| fs.replace_data(doc, &new, true).map(unit_as(doc));
        let go = |arm: Option<(u64, u64)>| {
            let mut fs = mount(&base, 512);
            fs.set_versioning(true);
            if let Some((k, rf)) = arm {
                fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
                fs.test_device_mut().arm_read_fail = rf;
            }
            let a = fs
                .with_room_permit(unafs::RoomPermit::versions(all.clone()), |fs| match path {
                    Path::Auto => ans(op(fs)),
                    Path::Split => ans(split_drive(fs, op)),
                })
                .unwrap();
            (fs, a)
        };
        let (mut clean, a) = go(None);
        assert!(matches!(a, Ans::Landed(_)), "{path:?}: {a:?}");
        let drop_slot = clean.test_device_mut().slot_writes[0];
        let (mut fs, r) = go(Some((drop_slot, 1)));
        let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
        let saved = data_of(&mut m, doc) == new;
        eprintln!("[x8{}] full volume, the drop's slot write in doubt, {path:?}: verb={r:?} standing={:?} medium has the save={saved}", if path == Path::Auto { "b" } else { "d" }, fs.standing());
        // UNAFSCONTRACT4 (SR10258): NotLanded, its cause MustRemount or (the drop's slot write failed and block 1 could not
        // be read back) VolumeAtRisk. UNAFSCONTRACT5 (SR10261): on the autocommit path the drop's own doubt rides in the
        // cause (`DropInDoubt` / `DropVolumeAtRisk`); the split path's flip answers for the drop alone (its doubt stays
        // with the driver, and the cause is the flip's own: its I/O error when the look read the volume whole, WHOLE).
        assert!(
            matches!(&r, Ans::NotLanded { cause, .. } if cause == "MustRemount" || cause == "VolumeAtRisk" || cause.starts_with("DropInDoubt(") || cause.starts_with("DropVolumeAtRisk(")
                || (path == Path::Split && cause.starts_with("Storage(Io("))),
            "{path:?}: the save never ran: {r:?}"
        );
        assert!(!saved && fs.standing() == Standing::Unknown);
    }

    // (c) snapshot_drop: the drain commit in doubt after the enqueue commit landed.
    let (base, _root, _a, _b) = two_files();
    let base2 = {
        let mut fs = mount(&base, NV);
        fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
        fs.test_device_mut().flatten()
    };
    let g = mount(&base2, NV).snapshot_index().unwrap()[0].generation;
    let slots = {
        let mut fs = mount(&base2, NV);
        fs.snapshot_drop(g).unwrap();
        fs.test_device_mut().slot_writes.clone()
    };
    let mut fs = mount(&base2, NV);
    fs.test_device_mut().fault = Some((slots[1], Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let c0 = fs.commit_stats().commits;
    let r = fs.snapshot_drop(g);
    let moved = fs.commit_stats().commits - c0;
    let left = UnaFS::mount(fs.test_device_mut().medium()).unwrap().snapshot_index().unwrap().len();
    eprintln!("[x8c] snapshot drain in doubt: answer={r:?} standing={:?} commits+{moved} snapshots left={left}", fs.standing());
    assert!(r.is_err() && moved == 1 && left == 0 && fs.standing() == Standing::Unknown);
}

// ---------------------------------------------------------------- x9: the identity covers every tree block written

#[test]
fn x9_identity_is_every_block_the_transaction_wrote() {
    let (base, root, a, _b) = two_files();
    let ops: Vec<(&str, Box<dyn Fn(&mut UnaFS<Dev>) -> Ans>)> = vec![
        ("replace_data", Box::new(move |fs| ans(fs.replace_data(a, &pattern(7, 3 * BLK), false).map(unit_as(a))))),
        ("replace_fresh", Box::new(move |fs| ans(fs.replace_fresh(root, "a.txt", &new_attrs(), &pattern(8, 2 * BLK))))),
    ];
    for (name, op) in ops {
        let k = {
            let mut fs = mount(&base, NV);
            assert!(matches!(op(&mut fs), Ans::Landed(_)));
            fs.test_device_mut().slot_writes[0]
        };
        let mut fs = mount(&base, NV);
        fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
        fs.test_device_mut().arm_read_fail = 1;
        let Ans::Unknown(d) = op(&mut fs) else { panic!("{name}") };
        let written: BTreeSet<u64> =
            fs.test_device_mut().over.keys().copied().filter(|&b| b != 0 && b != unafs::root::ROOT_BLOCK).collect();
        eprintln!("[x9] {name}: blocks written {} identity {:?}", written.len(), d.ident_blocks());
        assert_eq!(d.ident_blocks(), Some(written.len()), "{name}: the identity must name every tree block written");
    }
}

#[test]
fn x9b_identity_on_the_split_path() {
    let (base, _root, a, _b) = two_files();
    let op = move |fs: &mut UnaFS<Dev>| fs.replace_data(a, &pattern(7, 3 * BLK), false).map(unit_as(a));
    let k = {
        let mut fs = mount(&base, NV);
        assert!(matches!(ans(split_drive(&mut fs, op)), Ans::Landed(_)));
        fs.test_device_mut().slot_writes[0]
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k, Mode::ErrBefore));
    fs.test_device_mut().arm_read_fail = 1;
    let Ans::Unknown(d) = ans(split_drive(&mut fs, op)) else { panic!() };
    let written: BTreeSet<u64> =
        fs.test_device_mut().over.keys().copied().filter(|&b| b != 0 && b != unafs::root::ROOT_BLOCK).collect();
    eprintln!("[x9b] split: blocks written {} identity {:?}", written.len(), d.ident_blocks());
    assert_eq!(d.ident_blocks(), Some(written.len()));
}

// ---------------------------------------------------------------- x10: the read view on a device whose flush keeps failing

#[test]
fn x10_read_view_never_serves_an_unflushed_slot_from_the_cache() {
    let (base, _root, a, _b) = two_files();
    let new_a = pattern(7, BLK);
    let mut fs = mount(&base, NV);
    fs.test_device_mut().write_back = true;
    let f = {
        let mut p = mount(&base, NV);
        p.test_device_mut().write_back = true;
        assert!(matches!(p.replace_data(a, &new_a, false), Replaced::Landed(())));
        p.test_device_mut().flushes - 1
    };
    fs.test_device_mut().flush_fault = Some((f, true));
    let r = ans(fs.replace_data(a, &new_a, false).map(unit_as(a)));
    let st = fs.standing();
    let read = fs.read_inode(a).and_then(|i| fs.read_data(a, 0, i.size));
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    let medium_new = data_of(&mut m, a) == new_a;
    eprintln!("[x10] answer={r:?} standing={st:?} read ok={} medium new={medium_new}", read.is_ok());
    assert!(matches!(read, Err(FileSystemError::MustRemount)), "no Ok flush: the read view cannot be installed: {read:?}");
}

// ---------------------------------------------------------------- x11: v6, read-back-landed first commit, superblock write fails

#[test]
fn x11_v6_readback_landed_first_commit_then_superblock_write_fails() {
    let (base, doc) = v6_doc();
    let new = pattern(2, 3 * BLK);
    let k0 = {
        let mut fs = mount(&base, NV);
        assert!(matches!(fs.replace_data(doc, &new, false), Replaced::Landed(())));
        fs.test_device_mut().slot_writes[0]
    };
    let mut fs = mount(&base, NV);
    fs.test_device_mut().fault = Some((k0, Mode::ErrAfter));
    fs.test_device_mut().fault2 = Some((k0 + 1, Mode::ErrBefore));
    let r = ans(fs.replace_data(doc, &new, false).map(unit_as(doc)));
    let mut m = UnaFS::mount(fs.test_device_mut().medium()).unwrap();
    let saved = data_of(&mut m, doc) == new;
    eprintln!("[x11] answer={r:?} standing={:?} medium has the save={saved}", fs.standing());
    assert!(matches!(r, Ans::Landed(_)), "{r:?}");
    assert!(saved);
}

// ---------------------------------------------------------------- the multi-commit census

#[test]
fn multi_commit_census() {
    let mut lines = Vec::new();
    for v6 in [false, true] {
        let sc = if v6 { None } else { Some(scene(Some(&pattern(21, 3 * BLK + 100)))) };
        let (base, doc, root, blocks) = match &sc {
            Some(sc) => (sc.base.clone(), sc.old.as_ref().unwrap().0, sc.root, VOL),
            None => {
                let (b, d) = v6_doc();
                (b, d, unafs::superblock::ROOT_INODE_ID, NV)
            }
        };
        let base_snap = {
            let mut fs = UnaFS::mount(Dev::over(base.clone(), blocks)).unwrap();
            fs.snapshot_create("s".into(), "t".into(), 1).unwrap();
            fs.test_device_mut().flatten()
        };
        type C = Box<dyn Fn(&mut UnaFS<Dev>) -> Result<(), String>>;
        let e = |r: Result<(), FileSystemError>| r.map_err(|e| format!("{e:?}"));
        let ops: Vec<(&str, C)> = vec![
            ("commit", Box::new(move |fs| e(fs.commit()))),
            ("sync_metadata", Box::new(move |fs| e(fs.sync_metadata()))),
            ("create_inode", Box::new(move |fs| e(fs.create_inode(Default::default()).map(|_| ())))),
            ("write_data", Box::new(move |fs| e(fs.write_data(doc, 0, b"x")))),
            ("truncate_data", Box::new(move |fs| e(fs.truncate_data(doc, 1)))),
            ("replace_data", Box::new(move |fs| match fs.replace_data(doc, b"x", false) { Replaced::Landed(()) => Ok(()), o => Err(format!("{o:?}")) })),
            ("replace_fresh", Box::new(move |fs| match fs.replace_fresh(root, DOC, &new_attrs(), b"x") { Replaced::Landed(_) => Ok(()), o => Err(format!("{o:?}")) })),
            ("mkdir", Box::new(move |fs| e(fs.mkdir(root, "nd".into()).map(|_| ())))),
            ("create_file", Box::new(move |fs| e(fs.create_file(root, "n".into()).map(|_| ())))),
            ("create_files_batch", Box::new(move |fs| e(fs.create_files_batch(root, vec![unafs::BatchFile { name: "bf".into(), data: vec![1], attributes: Default::default() }]).map(|_| ())))),
            ("set_attribute", Box::new(move |fs| e(fs.set_attribute(doc, "k".into(), s("v"))))),
            ("unlink", Box::new(move |fs| e(fs.unlink(root, DOC).map(|_| ())))),
            ("rename", Box::new(move |fs| e(fs.rename(root, DOC, root, "z.txt")))),
            ("set_times", Box::new(move |fs| e(fs.set_times(doc, 1, 2, 3)))),
            ("snapshot_create", Box::new(move |fs| e(fs.snapshot_create("s2".into(), "c".into(), 1).map(|_| ())))),
            ("reclaim_enqueue", Box::new(move |fs| e(fs.reclaim_enqueue(unafs::ReclaimEntry { generation: 99, blocks: vec![] })))),
            ("reclaim_drain", Box::new(move |fs| e(fs.reclaim_drain()))),
            ("name_index_mark", Box::new(move |fs| e(fs.name_index_mark()))),
            ("reindex_names", Box::new(move |fs| e(fs.reindex_names().map(|_| ())))),
            ("fsck(true)", Box::new(move |fs| e(fs.fsck(true).map(|_| ())))),
            ("grow", Box::new(move |fs| e(fs.grow(fs.superblock().block_count + 64).map(|_| ())))),
        ];
        for (name, op) in ops {
            let grow = name == "grow";
            let img = if grow {
                let mut v = (*base).clone();
                v.resize(v.len() + 64 * BLK, 0);
                Arc::new(v)
            } else {
                base.clone()
            };
            let mut fs = UnaFS::mount(Dev::over(img, blocks + if grow { 64 } else { 0 })).unwrap();
            let s0 = fs.commit_stats().slot_writes_issued;
            let r = op(&mut fs);
            let n = fs.commit_stats().slot_writes_issued - s0;
            lines.push(format!("{} {name}: slot writes {n} ({})", if v6 { "v6" } else { "v7" }, if r.is_ok() { "Ok" } else { "Err" }));
        }
        // snapshot_drop on a volume with one snapshot
        let mut fs = UnaFS::mount(Dev::over(base_snap.clone(), blocks)).unwrap();
        let g = fs.snapshot_index().unwrap()[0].generation;
        let s0 = fs.commit_stats().slot_writes_issued;
        let r = fs.snapshot_drop(g);
        lines.push(format!("{} snapshot_drop: slot writes {} ({})", if v6 { "v6" } else { "v7" }, fs.commit_stats().slot_writes_issued - s0, if r.is_ok() { "Ok" } else { "Err" }));
    }
    for l in &lines {
        eprintln!("[census] {l}");
    }
    let n = |op: &str, v: &str| -> u64 {
        let l = lines.iter().find(|l| l.starts_with(&format!("{v} {op}:"))).unwrap();
        l.split("slot writes ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap()
    };
    assert_eq!(n("reclaim_enqueue", "v7"), 1, "reclaim_enqueue is one commit");
    assert_eq!(n("snapshot_drop", "v7"), 2, "snapshot_drop is two commits");
    assert_eq!(n("grow", "v7"), 2, "grow is two commits");
    assert_eq!(n("unlink", "v6"), 2, "on v6 a single-commit op is the migration's two");
}

// ---------------------------------------------------------------- the digest's cost (run once for the evidence)

#[test]
#[ignore]
fn digest_cost_4mib_replace() {
    use std::time::Instant;
    let mut fs = UnaFS::format_with_version(unafs::MemDevice::with_blocks(32768), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    let id = fs.create_file(root, "f".into()).unwrap();
    fs.write_data(id, 0, &vec![1u8; 4 << 20]).unwrap();
    let mut t = Vec::new();
    for k in 0..21u8 {
        let data = vec![k.wrapping_add(2); 4 << 20];
        let s = Instant::now();
        assert!(matches!(fs.replace_data(id, &data, false), Replaced::Landed(())));
        t.push(s.elapsed().as_secs_f64() * 1e3);
    }
    t.sort_by(|a, b| a.partial_cmp(b).unwrap());
    eprintln!("[cost] replace_data 4 MiB on MemDevice: median {:.3} ms over 21 runs (min {:.3}); last_commit_blocks={}", t[10], t[0], fs.commit_stats().last_commit_blocks);
}
