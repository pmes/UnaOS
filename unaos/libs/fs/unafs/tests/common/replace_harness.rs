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

//! UNAFSREPLACE (SR10243) / UNAFSCONTRACT (SR10245): the harness `tests/replace_logic.rs` and `tests/replace_review.rs`
//! share (`#[path]`-included by both): the fault device, the scene, the split driver (the kernel's `splitwrite::run`
//! shape), and THE answer rule ([`judge`]): `Landed` => the remount shows the new tree; `NotLanded` => the old tree;
//! `Unknown` only when a fault hit at or after a root-slot write, and then the resolve step answers the remount's side;
//! a Poisoned or Unknown instance refuses a change with `MustRemount` and writes nothing.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
pub use unafs::fs::{CommitError, CommitFate, Doubt, FileSystemError, FlipOutcome, Landing, Replaced, Standing};
pub use unafs::inode::{AttributeValue, FileKind};
pub use unafs::storage::Error as StorageError;
pub use unafs::{BLOCK_SIZE, BlockDevice, UnaFS};

pub const BLK: usize = BLOCK_SIZE as usize;
/// Over the split write's chunk threshold (`CHUNK_BLOCKS` blocks): one block and 37 bytes past it.
pub const BIG: usize = unafs::fs::CHUNK_BLOCKS as usize * BLK + BLK + 37;
/// 48 MiB: a version of the BIG file fits the 10 % volume bound.
pub const VOL: u64 = 12288;
pub const DOC: &str = "doc.txt";

// ---------------------------------------------------------------- the fault device

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    ErrBefore,
    ErrAfter,
    CutBefore,
    CutAfter,
    Torn,
    /// UNAFSCONTRACT4 (SR10258): the write answers Err and leaves OTHER bytes on the medium, inside the bytes it covers
    /// (the whole block, or the one sector of a sector-precise slot write): zeros.
    ErrZeros,
    /// UNAFSCONTRACT4: Err, a torn mix by 512 B sector — old, new, old, new ... (within the bytes it covers).
    ErrMixON,
    /// UNAFSCONTRACT4: Err, a torn mix by sector — new, old, new, old ...
    ErrMixNO,
    /// UNAFSCONTRACT4: Err, the old bytes with one sector zeroed: on a read-modify-write slot write the OTHER slot's sector
    /// (the active record), on a block write sector 0, on a sector-precise slot write the written sector.
    ErrStaleZero,
}

/// UNAFSCONTRACT4 (SR10258): the write fault kinds of the fault-kind enumeration — a write that answers Err and leaves the
/// old bytes, the new bytes, zeros, two torn mixes, and the old bytes with the active slot's sector zeroed.
pub const ERR_KINDS: [Mode; 6] = [Mode::ErrBefore, Mode::ErrAfter, Mode::ErrZeros, Mode::ErrMixON, Mode::ErrMixNO, Mode::ErrStaleZero];

impl Mode {
    /// A new UNAFSCONTRACT4 kind: Err, other bytes put straight on the medium.
    fn other_bytes(self) -> bool {
        matches!(self, Mode::ErrZeros | Mode::ErrMixON | Mode::ErrMixNO | Mode::ErrStaleZero)
    }
}
pub const MODES: [Mode; 5] = [Mode::ErrBefore, Mode::ErrAfter, Mode::CutBefore, Mode::CutAfter, Mode::Torn];

#[derive(Clone)]
pub struct Dev {
    pub base: Arc<Vec<u8>>,
    pub over: HashMap<u64, Vec<u8>>,
    pub blocks: u64,
    /// Block writes so far (`write_block` and `write_sector_in_block`, one each).
    pub writes: u64,
    /// Block reads so far.
    pub reads: u64,
    pub fault: Option<(u64, Mode)>,
    /// The reviewer's second write fault.
    pub fault2: Option<(u64, Mode)>,
    /// Fail exactly read number j (the device stays up).
    pub read_fault: Option<u64>,
    /// The reviewer's shape: after a write fault that leaves the device up, fail the next n reads.
    pub arm_read_fail: u64,
    read_fail: u64,
    pub dead: bool,
    /// A root-slot write (`write_sector_in_block`) was issued in this run.
    pub slot_issued: bool,
    /// A fault (read or write) fired at or after a root-slot write issued in this run.
    pub after_slot: bool,
    /// The write numbers of the root-slot writes issued.
    pub slot_writes: Vec<u64>,
    /// The read counter when the first write fault fired (`None`: none fired).
    pub reads_at_fault: Option<u64>,
    /// Blocks a reader planned on (block, the bytes the old file holds there): checked after every write.
    pub watch: Vec<(u64, Vec<u8>)>,
    pub watch_bad: u64,
    /// UNAFSCONTRACT2 (SR10246): a write-back cache — writes land in `cache` (reads see it); a flush that answers Ok
    /// moves it to the medium (`over`); a cut and `revive` drop it. `false`: write-through (the medium at once).
    pub write_back: bool,
    pub cache: HashMap<u64, Vec<u8>>,
    /// Flushes so far, and the flush fault: `(f, persistent)` = flush number f answers an error (and every later one
    /// when persistent); the cache is kept.
    pub flushes: u64,
    pub flush_fault: Option<(u64, bool)>,
    /// When the first write fault fires, every flush from then on fails too (a device that stays failed).
    pub fail_flushes_after_fault: bool,
    /// UNAFSCONTRACT4 (SR10258): the root-slot write is the trait default's read-modify-write of the whole block (a read,
    /// then one block write) instead of a single-sector write — `MemDevice` and `FileDevice` are this shape.
    pub rmw: bool,
    /// UNAFSCONTRACT4: the block id of every write, in order (write number = index).
    pub wrote: Vec<u64>,
}

pub fn io(s: &str) -> StorageError {
    StorageError::Io(s.into())
}

impl Dev {
    pub fn blank(blocks: u64) -> Dev {
        Dev::over(Arc::new(vec![0u8; blocks as usize * BLK]), blocks)
    }

    pub fn over(base: Arc<Vec<u8>>, blocks: u64) -> Dev {
        Dev {
            base,
            over: HashMap::new(),
            blocks,
            writes: 0,
            reads: 0,
            fault: None,
            fault2: None,
            read_fault: None,
            arm_read_fail: 0,
            read_fail: 0,
            dead: false,
            slot_issued: false,
            after_slot: false,
            slot_writes: Vec::new(),
            reads_at_fault: None,
            watch: Vec::new(),
            watch_bad: 0,
            write_back: false,
            cache: HashMap::new(),
            flushes: 0,
            flush_fault: None,
            fail_flushes_after_fault: false,
            rmw: false,
            wrote: Vec::new(),
        }
    }

    /// What is on the medium now, as a healthy device (the remount after the cut: a write-back cache is lost).
    pub fn medium(&self) -> Dev {
        Dev { over: self.over.clone(), ..Dev::over(self.base.clone(), self.blocks) }
    }

    /// Power back on, the same medium, no fault armed (the device a resolve re-reads through).
    pub fn revive(&mut self) {
        self.cache.clear(); // a power cycle drops a write-back cache
        self.flush_fault = None;
        self.dead = false;
        self.fault = None;
        self.fault2 = None;
        self.read_fault = None;
        self.read_fail = 0;
        self.arm_read_fail = 0;
    }

    /// The medium as one image (a new base).
    pub fn flatten(&self) -> Arc<Vec<u8>> {
        let mut img = (*self.base).clone();
        for (b, bytes) in &self.over {
            img[*b as usize * BLK..(*b as usize + 1) * BLK].copy_from_slice(bytes);
        }
        Arc::new(img)
    }

    pub fn peek(&self, id: u64) -> &[u8] {
        match self.over.get(&id) {
            Some(b) => b,
            None => &self.base[id as usize * BLK..(id as usize + 1) * BLK],
        }
    }

    /// What a read sees: the write-back cache first, then the medium.
    pub fn visible(&self, id: u64) -> &[u8] {
        match self.cache.get(&id) {
            Some(b) => b,
            None => self.peek(id),
        }
    }

    fn check_watch(&mut self) {
        let bad = self.watch.iter().filter(|(b, want)| &self.peek(*b)[..want.len()] != &want[..]).count() as u64;
        self.watch_bad += bad;
    }

    fn fired(&mut self) {
        if self.slot_issued {
            self.after_slot = true;
        }
    }

    /// One write: count it, apply the fault, land `land(block)` when the mode lets it. `span` = the bytes the write covers
    /// (other bytes stay inside it); `stale` = the sector `ErrStaleZero` zeroes.
    fn write_with(&mut self, id: u64, slot: bool, span: core::ops::Range<usize>, stale: usize, land: impl Fn(&mut Vec<u8>, bool)) -> Result<(), StorageError> {
        if self.dead {
            return Err(io("device stopped"));
        }
        if id >= self.blocks {
            return Err(StorageError::OutOfBounds(id));
        }
        let k = self.writes;
        self.wrote.push(id);
        if slot {
            self.slot_issued = true;
            self.slot_writes.push(k);
        }
        self.writes += 1;
        let mode = match (self.fault, self.fault2) {
            (Some((at, m)), _) if at == k => Some(m),
            (_, Some((at, m))) if at == k => Some(m),
            _ => None,
        };
        if let Some(m) = mode.filter(|m| m.other_bytes()) {
            // UNAFSCONTRACT4: other bytes, straight on the medium (a write that reached it and errored).
            let old = self.visible(id).to_vec();
            let mut new = old.clone();
            land(&mut new, false);
            let mut out = old.clone();
            for sec in 0..BLK / 512 {
                let r = sec * 512..(sec + 1) * 512;
                if r.start < span.start || r.end > span.end {
                    continue;
                }
                match m {
                    Mode::ErrZeros => out[r].fill(0),
                    Mode::ErrMixON => {
                        if sec % 2 == 1 {
                            out[r.clone()].copy_from_slice(&new[r]);
                        }
                    }
                    Mode::ErrMixNO => {
                        if sec % 2 == 0 {
                            out[r.clone()].copy_from_slice(&new[r]);
                        }
                    }
                    _ => {}
                }
            }
            if m == Mode::ErrStaleZero {
                out[stale * 512..(stale + 1) * 512].fill(0);
            }
            self.cache.remove(&id);
            self.over.insert(id, out);
            self.check_watch();
            if self.fail_flushes_after_fault && self.flush_fault.is_none() {
                self.flush_fault = Some((self.flushes, true));
            }
            self.fired();
            if self.reads_at_fault.is_none() {
                self.reads_at_fault = Some(self.reads);
            }
            self.read_fail = self.arm_read_fail;
            return Err(io("write fault (other bytes)"));
        }
        let lands = !matches!(mode, Some(Mode::ErrBefore) | Some(Mode::CutBefore));
        if lands {
            let mut block = self.visible(id).to_vec();
            land(&mut block, mode == Some(Mode::Torn));
            if self.write_back {
                self.cache.insert(id, block);
            } else {
                self.over.insert(id, block);
                self.check_watch();
            }
        }
        if mode.is_some() {
            if self.fail_flushes_after_fault && self.flush_fault.is_none() {
                self.flush_fault = Some((self.flushes, true));
            }
            self.fired();
            if self.reads_at_fault.is_none() {
                self.reads_at_fault = Some(self.reads);
            }
        }
        match mode {
            None => Ok(()),
            Some(Mode::ErrBefore) | Some(Mode::ErrAfter) => {
                self.read_fail = self.arm_read_fail;
                Err(io("write fault"))
            }
            Some(_) => {
                self.dead = true;
                self.cache.clear(); // the cut loses a write-back cache
                Err(io("power cut"))
            }
        }
    }
}

impl BlockDevice for Dev {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), StorageError> {
        if self.dead {
            return Err(io("device stopped"));
        }
        if id >= self.blocks || buf.len() != BLK {
            return Err(StorageError::OutOfBounds(id));
        }
        let j = self.reads;
        self.reads += 1;
        if self.read_fault == Some(j) || self.read_fail > 0 {
            self.read_fail = self.read_fail.saturating_sub(1);
            self.fired();
            return Err(io("read fault"));
        }
        buf.copy_from_slice(self.visible(id));
        Ok(())
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        if buf.len() != BLK {
            return Err(StorageError::BadBlockSize(buf.len(), BLOCK_SIZE));
        }
        self.write_with(id, false, 0..BLK, 0, |block, torn| {
            block.copy_from_slice(buf);
            if torn {
                // A torn block: its first sector new, the rest garbage.
                block[512..].fill(0xE7);
            }
        })
    }

    fn block_count(&self) -> u64 {
        self.blocks
    }

    fn flush(&mut self) -> Result<(), StorageError> {
        if self.dead {
            return Err(io("device stopped"));
        }
        let f = self.flushes;
        self.flushes += 1;
        if let Some((at, persistent)) = self.flush_fault {
            if f == at || (persistent && f > at) {
                self.fired();
                return Err(io("flush fault"));
            }
        }
        if !self.cache.is_empty() {
            for (b, bytes) in std::mem::take(&mut self.cache) {
                self.over.insert(b, bytes);
            }
            self.check_watch();
        }
        Ok(())
    }

    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), StorageError> {
        if buf.len() != 512 || sector >= BLK / 512 {
            return Err(StorageError::BadBlockSize(buf.len(), 512));
        }
        if self.rmw {
            // UNAFSCONTRACT4: the trait default's shape — read the block (a counted read), then ONE whole-block write.
            let mut block = vec![0u8; BLK];
            self.read_block(id, &mut block)?;
            block[sector * 512..(sector + 1) * 512].copy_from_slice(buf);
            let other = if sector < 2 { 1 - sector } else { 0 };
            return self.write_with(id, id == unafs::root::ROOT_BLOCK, 0..BLK, other, |b, torn| {
                b.copy_from_slice(&block);
                if torn {
                    b[512..].fill(0xE7);
                }
            });
        }
        self.write_with(id, id == unafs::root::ROOT_BLOCK, sector * 512..(sector + 1) * 512, sector, |block, torn| {
            let s = &mut block[sector * 512..(sector + 1) * 512];
            if torn { s.fill(0xE7) } else { s.copy_from_slice(buf) }
        })
    }
}

// ---------------------------------------------------------------- the volume

pub fn clock() {
    unafs::clock::set_clock_hook(|| 1_790_000_000);
}

pub fn pattern(tag: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| tag.wrapping_mul(37) ^ (i as u8).wrapping_mul(7) ^ (i / BLK) as u8).collect()
}

pub fn s(v: &str) -> AttributeValue {
    AttributeValue::String(v.into())
}

pub fn old_attrs() -> BTreeMap<String, AttributeValue> {
    BTreeMap::from([("owner".into(), s("alice")), ("grants:dave".into(), s("rw")), ("note".into(), AttributeValue::Int(7))])
}

pub fn new_attrs() -> BTreeMap<String, AttributeValue> {
    BTreeMap::from([("owner".into(), s("erin")), ("grants:frank".into(), s("r"))])
}

/// A file as a reader sees it: bytes, every attribute, every version with its bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct FileView {
    pub data: Vec<u8>,
    pub attrs: BTreeMap<String, AttributeValue>,
    pub versions: Vec<(u64, u64, Vec<u8>)>,
}

pub fn view(fs: &mut UnaFS<Dev>, id: u64) -> FileView {
    let inode = fs.read_inode(id).expect("inode");
    let data = fs.read_data(id, 0, inode.size).expect("data");
    let mut attrs = BTreeMap::new();
    let keys: BTreeSet<String> = inode.attributes.keys().chain(inode.large_attributes.keys()).cloned().collect();
    for k in keys {
        attrs.insert(k.clone(), fs.get_attribute(id, &k).expect("attr").expect("present"));
    }
    let mut versions = Vec::new();
    for v in fs.versions(id).expect("versions") {
        versions.push((v.seq, v.size, fs.read_version(id, v.n, 0, v.size).expect("version bytes")));
    }
    FileView { data, attrs, versions }
}

pub fn data_of(m: &mut UnaFS<Dev>, id: u64) -> Vec<u8> {
    let size = m.read_inode(id).unwrap().size;
    m.read_data(id, 0, size).unwrap()
}

pub const OTHERS: [&str; 3] = ["/other.txt", "/dir/inner.bin", "/ver.txt"];

pub struct Scene {
    pub base: Arc<Vec<u8>>,
    pub root: u64,
    /// The file `doc.txt` before the op (`None`: the name is absent).
    pub old: Option<(u64, FileView)>,
    pub others: Vec<FileView>,
    pub gen0: u64,
    pub free0: u64,
}

/// A volume with three other files (one with attributes, one in a directory, one with a version) and `doc.txt`
/// holding `old` (its rows `old_attrs`, one earlier version) — or no `doc.txt`.
pub fn scene(old: Option<&[u8]>) -> Scene {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(VOL), 0, unafs::superblock::VERSION).expect("format");
    fs.set_versioning(true);
    let root = fs.superblock().root_inode;
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(o, 0, &pattern(1, 2 * BLK + 5)).unwrap();
    fs.set_attribute(o, "owner".into(), s("bob")).unwrap();
    fs.set_attribute(o, "grants:carol".into(), s("r")).unwrap();
    let d = fs.mkdir(root, "dir".into()).unwrap();
    let i = fs.create_file(d, "inner.bin".into()).unwrap();
    fs.write_data(i, 0, &pattern(2, BLK + 3)).unwrap();
    let v = fs.create_file(root, "ver.txt".into()).unwrap();
    fs.write_data(v, 0, &pattern(3, 2 * BLK)).unwrap();
    fs.write_data(v, 0, &pattern(4, 2 * BLK)).unwrap(); // one version
    if let Some(bytes) = old {
        let id = fs.create_file(root, DOC.into()).unwrap();
        for (k, val) in old_attrs() {
            fs.set_attribute(id, k, val).unwrap();
        }
        fs.write_data(id, 0, &pattern(9, BLK)).unwrap();
        fs.truncate_data(id, 0).unwrap(); // one version: the 1-block first contents
        fs.write_data(id, 0, bytes).unwrap(); // an append to an empty file: no version
    }
    let gen0 = fs.root_generation();
    let free0 = fs.free_blocks();
    let others = OTHERS
        .iter()
        .map(|p| {
            let id = fs.resolve_path(p).unwrap();
            view(&mut fs, id)
        })
        .collect();
    let old = old.map(|_| {
        let id = fs.resolve_path(DOC).unwrap();
        (id, view(&mut fs, id))
    });
    let base = fs.test_device_mut().flatten();
    Scene { base, root, old, others, gen0, free0 }
}

pub fn scene_like(sc: &Scene) -> Scene {
    Scene { base: sc.base.clone(), root: sc.root, old: None, others: sc.others.clone(), gen0: sc.gen0, free0: sc.free0 }
}

/// `doc.txt` of `doc_blocks` blocks, then a filler until at most `left` usable blocks remain (a 512-block volume).
pub fn full(doc_blocks: usize, left: u64, versioned_doc: bool) -> (UnaFS<Dev>, u64) {
    clock();
    let mut fs = UnaFS::format_with_version(Dev::blank(512), 0, unafs::superblock::VERSION).expect("format");
    let root = fs.superblock().root_inode;
    let doc = fs.create_file(root, DOC.into()).unwrap();
    fs.set_attribute(doc, "owner".into(), s("alice")).unwrap();
    if versioned_doc {
        fs.set_versioning(true);
        fs.write_data(doc, 0, &pattern(1, doc_blocks * BLK)).unwrap();
        fs.write_data(doc, 0, &pattern(2, doc_blocks * BLK)).unwrap(); // one version of doc_blocks blocks
        fs.set_versioning(false);
    } else {
        fs.write_data(doc, 0, &pattern(2, doc_blocks * BLK)).unwrap();
    }
    let fill = fs.create_file(root, "fill.bin".into()).unwrap();
    let mut at = 0u64;
    while fs.free_blocks() > left {
        fs.write_data(fill, at, &pattern(9, BLK)).unwrap();
        at += BLOCK_SIZE;
    }
    (fs, doc)
}

pub fn medium_of(fs: &UnaFS<Dev>) -> Dev {
    fs.device().medium()
}

// ---------------------------------------------------------------- the ops and the drivers

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verb {
    Data { keep: bool },
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Path {
    Auto,
    Split,
}

/// What the driver's one commit attempt did.
enum Out {
    Landed,
    Lost,
    Fail(FileSystemError, Landing),
}

fn attempt(r: Result<(), CommitError>) -> Out {
    match r {
        Ok(()) => Out::Landed,
        Err(e) => fail(e),
    }
}

/// A commit call's error as the driver's fate (SR10246: the fate is the call's own answer).
fn fail(e: CommitError) -> Out {
    match e.fate {
        CommitFate::Unknown(d) => Out::Fail(e.cause, Landing::Unknown(d)),
        CommitFate::NotLanded | CommitFate::Refused => Out::Fail(e.cause, Landing::NotLanded),
    }
}

/// The kernel's `splitwrite::run` in miniature, on the SR10245 contract — the model FOR-S3.md describes: the op under
/// autocommit off + `hold_fresh` answers `Staged` (or `RunAgain`, or an error answer, returned as it is); the stage,
/// write and flip land it; every commit call's fate is its own answer (`stage_answer` / `flip_answer` / `commit_answer`,
/// SR10246): `Ok` = landed (also a read-back landing), NotLanded = not landed, Unknown = `Replaced::Unknown` with its
/// doubt (for a version drop's commit, which never carries the replace, the replace is NotLanded and the instance
/// refuses changes).
pub fn split_drive<T>(fs: &mut UnaFS<Dev>, mut op: impl FnMut(&mut UnaFS<Dev>) -> Replaced<T>) -> Replaced<T> {
    let (mut again, mut lost) = (None, 0);
    for _ in 0..32 {
        fs.set_autocommit(false);
        fs.hold_fresh(true);
        if let Some(a) = again.take() {
            fs.resume_again(a);
        }
        let ans = op(fs);
        let next = fs.take_again();
        fs.hold_fresh(false);
        fs.set_autocommit(true);
        let v = match ans {
            Replaced::Staged(v) => {
                assert!(next.is_none(), "a replace never asks for another run after Staged");
                Some(v)
            }
            Replaced::RunAgain => {
                assert!(next.is_some_and(|a| a.drop), "RunAgain is a staged drop");
                None
            }
            Replaced::Landed(_) => panic!("a split op never lands itself"),
            other => return other,
        };
        assert!(fs.has_staged(), "Staged / RunAgain with nothing staged");
        let out = match fs.stage_answer() {
            Ok(Some(st)) => {
                if st.write_staged(fs.test_device_mut()).is_err() {
                    if fs.holds_staged(&st) {
                        attempt(fs.commit_answer())
                    } else {
                        Out::Lost
                    }
                } else {
                    match fs.flip_answer(&st) {
                        Ok(FlipOutcome::Landed) => Out::Landed,
                        Ok(FlipOutcome::Restage) => attempt(fs.commit_answer()),
                        Ok(FlipOutcome::Lost) => Out::Lost,
                        Err(e) => fail(e),
                    }
                }
            }
            Ok(None) => Out::Landed, // the v6 -> v7 migration committed whole
            Err(e) => fail(e),
        };
        match out {
            Out::Landed | Out::Fail(_, Landing::Landed) => match v {
                Some(v) => return Replaced::Landed(v),
                None => again = next, // the drop landed: run the replace again
            },
            Out::Lost => {
                lost += 1;
                if lost >= 3 {
                    return Replaced::NotLanded { cause: FileSystemError::CorruptVolume("lost"), unwound: true };
                }
            }
            Out::Fail(cause, Landing::NotLanded) => return Replaced::NotLanded { cause, unwound: true },
            Out::Fail(cause, Landing::Unknown(doubt)) => {
                return match v {
                    Some(_) => Replaced::Unknown { cause, doubt },
                    None => Replaced::NotLanded { cause, unwound: true },
                };
            }
        }
    }
    Replaced::NotLanded { cause: FileSystemError::CorruptVolume("unbounded"), unwound: true }
}

/// An answer, summarised (the `Replaced` value holds a non-Clone error).
#[derive(Debug, Clone, PartialEq)]
pub enum Ans {
    Landed(u64),
    Staged(u64),
    RunAgain,
    NotLanded { cause: String, unwound: bool },
    Unknown(Doubt),
}

pub fn ans<T: Into<u64>>(r: Replaced<T>) -> Ans {
    match r {
        Replaced::Landed(v) => Ans::Landed(v.into()),
        Replaced::Staged(v) => Ans::Staged(v.into()),
        Replaced::RunAgain => Ans::RunAgain,
        Replaced::NotLanded { cause, unwound } => Ans::NotLanded { cause: format!("{cause:?}"), unwound },
        Replaced::Unknown { doubt, .. } => Ans::Unknown(doubt),
    }
}

/// `replace_data`'s `()` as the id of the file it replaced, for one summary type.
pub fn unit_as(id: u64) -> impl FnOnce(()) -> u64 {
    move |()| id
}

pub fn apply(fs: &mut UnaFS<Dev>, sc: &Scene, verb: Verb, path: Path, new: &[u8]) -> Ans {
    let root = sc.root;
    let target = sc.old.as_ref().map(|(id, _)| *id).unwrap_or(0);
    let attrs = new_attrs();
    let op = |fs: &mut UnaFS<Dev>| match verb {
        Verb::Data { keep } => fs.replace_data(target, new, keep).map(unit_as(target)),
        Verb::Fresh => fs.replace_fresh(root, DOC, &attrs, new),
    };
    match path {
        Path::Auto => ans(op(fs)),
        Path::Split => ans(split_drive(fs, op)),
    }
}

/// One run's outcome and what the instance said after it.
pub struct Run {
    pub ans: Ans,
    pub alive: bool,
    pub writes: u64,
    pub reads: u64,
    pub reads_at_fault: Option<u64>,
    pub after_slot: bool,
    pub watch_bad: u64,
    pub medium: Dev,
    pub standing: Standing,
    /// A change on a non-Settled instance: `Some(true)` = refused `MustRemount` with no write; `None` = Settled.
    pub refused: Option<bool>,
    /// `resolve()` on the instance's device as the run left it, and again with the power back.
    pub resolve_now: Option<Landing>,
    pub resolve_revived: Option<Landing>,
}

/// After the op: snapshot the medium FIRST, then question the instance (nothing below may write the medium).
pub fn finish(mut fs: UnaFS<Dev>, ans: Ans, root: u64) -> Run {
    let medium = fs.test_device_mut().medium();
    let (alive, writes, reads, reads_at_fault, after_slot, watch_bad) =
        (!fs.test_device_mut().dead, fs.test_device_mut().writes, fs.test_device_mut().reads, fs.test_device_mut().reads_at_fault, fs.test_device_mut().after_slot, fs.test_device_mut().watch_bad);
    let standing = fs.standing();
    let refused = if standing == Standing::Settled {
        None
    } else {
        let w0 = fs.test_device_mut().writes;
        let r = fs.create_file(root, "probe-after-run".into());
        Some(matches!(r, Err(FileSystemError::MustRemount)) && fs.test_device_mut().writes == w0)
    };
    // UNAFSCONTRACT3 (SR10250): only the doubt the answer carried is resolved (the instance hands out none).
    let resolve_now = match &ans {
        Ans::Unknown(d) => Some(fs.resolve_doubt(d)),
        _ => None,
    };
    fs.test_device_mut().revive();
    let resolve_revived = match &ans {
        Ans::Unknown(d) => Some(fs.resolve_doubt(d)),
        _ => None,
    };
    Run { ans, alive, writes, reads, reads_at_fault, after_slot, watch_bad, medium, standing, refused, resolve_now, resolve_revived }
}

pub fn run_with(sc: &Scene, verb: Verb, path: Path, new: &[u8], arm: impl FnOnce(&mut Dev)) -> Run {
    let mut dev = Dev::over(sc.base.clone(), VOL);
    if let Some((id, v)) = &sc.old {
        // The reader's plan: the old file's blocks and the bytes they hold.
        let mut fs = UnaFS::mount(dev.clone()).expect("mount");
        let inode = fs.read_inode(*id).unwrap();
        for e in &inode.chunks {
            for i in 0..e.length.div_ceil(BLOCK_SIZE) {
                let at = (e.logical_offset as usize) + i as usize * BLK;
                let end = (at + BLK).min(v.data.len());
                dev.watch.push((e.physical_block + i, v.data[at..end].to_vec()));
            }
        }
    }
    let mut fs = UnaFS::mount(dev).expect("mount");
    fs.set_versioning(true);
    // The counters start at the op (the mount's own reads are not the op's).
    fs.test_device_mut().writes = 0;
    fs.test_device_mut().reads = 0;
    arm(fs.test_device_mut());
    let a = apply(&mut fs, sc, verb, path, new);
    finish(fs, a, sc.root)
}

pub fn run(sc: &Scene, verb: Verb, path: Path, new: &[u8], fault: Option<(u64, Mode)>) -> Run {
    run_with(sc, verb, path, new, |d| d.fault = fault)
}

// ---------------------------------------------------------------- the answer rule

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Tally {
    pub runs: u64,
    pub old: u64,
    pub new: u64,
    pub landed: u64,
    pub not_landed: u64,
    pub unknown: u64,
    /// Unknown runs whose resolve (power back) answered Landed / NotLanded.
    pub unknown_resolved_new: u64,
    pub unknown_resolved_old: u64,
    /// Runs that left the instance refusing changes.
    pub poisoned: u64,
    pub unknown_standing: u64,
}

impl Tally {
    pub fn add(&mut self, o: &Tally) {
        self.runs += o.runs;
        self.old += o.old;
        self.new += o.new;
        self.landed += o.landed;
        self.not_landed += o.not_landed;
        self.unknown += o.unknown;
        self.unknown_resolved_new += o.unknown_resolved_new;
        self.unknown_resolved_old += o.unknown_resolved_old;
        self.poisoned += o.poisoned;
        self.unknown_standing += o.unknown_standing;
    }

    pub fn line(&self) -> String {
        format!(
            "runs={} old={} new={} Landed={} NotLanded={} Unknown={} (resolved new={} old={}) standing_poisoned={} standing_unknown={}",
            self.runs, self.old, self.new, self.landed, self.not_landed, self.unknown, self.unknown_resolved_new, self.unknown_resolved_old, self.poisoned,
            self.unknown_standing
        )
    }
}

/// THE answer rule (SR10245), for one run whose remount showed `side`. Returns the Landed id, if any.
pub fn judge(r: &Run, side: Side, t: &mut Tally, what: &str) -> Option<u64> {
    let mut id = None;
    match &r.ans {
        Ans::Landed(v) => {
            assert_eq!(side, Side::New, "{what}: Landed but the medium holds the old tree");
            t.landed += 1;
            id = Some(*v);
        }
        Ans::NotLanded { cause, .. } => {
            assert_eq!(side, Side::Old, "{what}: NotLanded({cause}) but the medium holds the new tree");
            t.not_landed += 1;
        }
        Ans::Unknown(doubt) => {
            assert!(r.after_slot, "{what}: Unknown though no fault hit at or after a root-slot write");
            assert_eq!(r.standing, Standing::Unknown, "{what}: Unknown answer, standing {:?}", r.standing);
            let want = if side == Side::New { Landing::Landed } else { Landing::NotLanded };
            assert_eq!(r.resolve_revived, Some(want.clone()), "{what}: resolve (power back) disagrees with the remount");
            assert_eq!(doubt.resolve(&mut r.medium.clone()), want, "{what}: Doubt::resolve on the medium disagrees with the remount");
            if !r.alive {
                assert!(matches!(r.resolve_now, Some(Landing::Unknown(_))), "{what}: resolve on a stopped device answered {:?}", r.resolve_now);
            }
            t.unknown += 1;
            if side == Side::New { t.unknown_resolved_new += 1 } else { t.unknown_resolved_old += 1 }
        }
        a => panic!("{what}: {a:?} is never a final answer of autocommit or of the driver"),
    }
    match r.standing {
        Standing::Settled => assert!(r.resolve_now.is_none(), "{what}: Settled with a doubt"),
        Standing::Poisoned => {
            assert_eq!(r.refused, Some(true), "{what}: a Poisoned instance did not refuse with MustRemount");
            t.poisoned += 1;
        }
        Standing::Unknown => {
            assert_eq!(r.refused, Some(true), "{what}: an Unknown instance did not refuse with MustRemount");
            t.unknown_standing += 1;
        }
    }
    t.runs += 1;
    if side == Side::Old { t.old += 1 } else { t.new += 1 }
    id
}

/// Every allocated inode id must be named (fsck counts an unnamed allocated inode as live, so it cannot see this leak).
pub fn unnamed_inodes(m: &mut UnaFS<Dev>) -> Vec<u64> {
    let (rec, _) = unafs::root::read_active(m.test_device_mut()).unwrap().unwrap();
    let mut named = BTreeSet::from([1u64, 2, 3, 4]);
    let mut stack = vec![m.superblock().root_inode];
    while let Some(d) = stack.pop() {
        for e in m.ls(d).unwrap() {
            named.insert(e.inode_id);
            if e.kind == FileKind::Directory {
                stack.push(e.inode_id);
            }
        }
    }
    (1..rec.next_inode).filter(|id| m.inode_block(*id).is_some() && !named.contains(id)).collect()
}
