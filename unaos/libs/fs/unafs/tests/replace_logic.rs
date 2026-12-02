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

//! UNAFSREPLACE (LEDGER SR10243, SAFE-SAVE-PLAN step S2): `replace_data` and `replace_fresh` under every fault at
//! every block write, on the real crate over a RAM block device.
//!
//! The device ([`Dev`]) is a shared base image plus a per-run overlay of written blocks; it counts block writes
//! (`write_block` and the root flip's `write_sector_in_block`, one each) and fails write k in one of five ways:
//! * `ErrBefore` — the write is refused, nothing lands, the device stays up;
//! * `ErrAfter` — the write lands, then answers an error, the device stays up;
//! * `CutBefore` — power cut: that write and every later read, write and flush fail;
//! * `CutAfter` — the write lands, then the power cut;
//! * `Torn` — the write lands as garbage (a root-slot write: that 512 B slot garbage, the other intact), then the cut.
//!
//! For each case, N is the clean run's write count, and for every k in 0..=N and every mode the op runs on a fresh copy
//! of the volume, the volume is remounted from the medium and checked ([`check`]): the newest valid root is the old tree
//! or the new tree; the file is exactly the old bytes or exactly the new; the attribute rows (`owner`, `grants:*`) are
//! the old ones (`replace_data`) or the given ones (`replace_fresh`); the versions are as the verb promises for that
//! side; the verb's answer agrees with the medium wherever the device let it answer; every other file is byte-identical
//! (data, attributes, versions); fsck is clean; the free count is the old tree's or the clean run's; a repair on a copy
//! reclaims 0 blocks; no allocated inode lacks a name; and none of the old file's blocks changed while the op ran (a
//! reader planned on the old root reads the old bytes until the generation moves).
//!
//! Both drivers: autocommit (the op commits itself), and the kernel's split path (`splitwrite::run`'s shape: the op
//! under autocommit off + `hold_fresh`, `take_again`, `stage`, `write_staged`, `flip`; a failed write phase commits
//! whole, a Restage commits, a Lost reruns).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use unafs::fs::{FileSystemError, FlipOutcome};
use unafs::inode::{AttributeValue, FileKind};
use unafs::storage::Error as StorageError;
use unafs::{BLOCK_SIZE, BlockDevice, UnaFS};

const BLK: usize = BLOCK_SIZE as usize;
/// Over the split write's chunk threshold (`CHUNK_BLOCKS` blocks): one block and 37 bytes past it.
const BIG: usize = unafs::fs::CHUNK_BLOCKS as usize * BLK + BLK + 37;
/// 48 MiB: a version of the BIG file fits the 10 % volume bound.
const VOL: u64 = 12288;
const DOC: &str = "doc.txt";

// ---------------------------------------------------------------- the fault device

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    ErrBefore,
    ErrAfter,
    CutBefore,
    CutAfter,
    Torn,
}
const MODES: [Mode; 5] = [Mode::ErrBefore, Mode::ErrAfter, Mode::CutBefore, Mode::CutAfter, Mode::Torn];

#[derive(Clone)]
struct Dev {
    base: Arc<Vec<u8>>,
    over: HashMap<u64, Vec<u8>>,
    blocks: u64,
    writes: u64,
    fault: Option<(u64, Mode)>,
    dead: bool,
    /// Blocks a reader planned on (block, the bytes the old file holds there): checked after every write.
    watch: Vec<(u64, Vec<u8>)>,
    watch_bad: u64,
}

fn io(s: &str) -> StorageError {
    StorageError::Io(s.into())
}

impl Dev {
    fn blank(blocks: u64) -> Dev {
        Dev::over(Arc::new(vec![0u8; blocks as usize * BLK]), blocks)
    }

    fn over(base: Arc<Vec<u8>>, blocks: u64) -> Dev {
        Dev { base, over: HashMap::new(), blocks, writes: 0, fault: None, dead: false, watch: Vec::new(), watch_bad: 0 }
    }

    /// What is on the medium now, as a healthy device (the remount after the cut).
    fn medium(&self) -> Dev {
        Dev { over: self.over.clone(), ..Dev::over(self.base.clone(), self.blocks) }
    }

    /// The medium as one image (a new base).
    fn flatten(&self) -> Arc<Vec<u8>> {
        let mut img = (*self.base).clone();
        for (b, bytes) in &self.over {
            img[*b as usize * BLK..(*b as usize + 1) * BLK].copy_from_slice(bytes);
        }
        Arc::new(img)
    }

    fn peek(&self, id: u64) -> &[u8] {
        match self.over.get(&id) {
            Some(b) => b,
            None => &self.base[id as usize * BLK..(id as usize + 1) * BLK],
        }
    }

    fn check_watch(&mut self) {
        let bad = self.watch.iter().filter(|(b, want)| &self.peek(*b)[..want.len()] != &want[..]).count() as u64;
        self.watch_bad += bad;
    }

    /// One write: count it, apply the fault, land `land(block)` when the mode lets it.
    fn write_with(&mut self, id: u64, land: impl FnOnce(&mut Vec<u8>, bool)) -> Result<(), StorageError> {
        if self.dead {
            return Err(io("device stopped"));
        }
        if id >= self.blocks {
            return Err(StorageError::OutOfBounds(id));
        }
        let k = self.writes;
        self.writes += 1;
        let mode = match self.fault {
            Some((at, m)) if at == k => Some(m),
            _ => None,
        };
        let lands = !matches!(mode, Some(Mode::ErrBefore) | Some(Mode::CutBefore));
        if lands {
            let mut block = self.peek(id).to_vec();
            land(&mut block, mode == Some(Mode::Torn));
            self.over.insert(id, block);
            self.check_watch();
        }
        match mode {
            None => Ok(()),
            Some(Mode::ErrBefore) | Some(Mode::ErrAfter) => Err(io("write fault")),
            Some(_) => {
                self.dead = true;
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
        buf.copy_from_slice(self.peek(id));
        Ok(())
    }

    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), StorageError> {
        if buf.len() != BLK {
            return Err(StorageError::BadBlockSize(buf.len(), BLOCK_SIZE));
        }
        self.write_with(id, |block, torn| {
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
        if self.dead { Err(io("device stopped")) } else { Ok(()) }
    }

    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), StorageError> {
        if buf.len() != 512 || sector >= BLK / 512 {
            return Err(StorageError::BadBlockSize(buf.len(), 512));
        }
        self.write_with(id, |block, torn| {
            let s = &mut block[sector * 512..(sector + 1) * 512];
            if torn { s.fill(0xE7) } else { s.copy_from_slice(buf) }
        })
    }
}

// ---------------------------------------------------------------- the volume

fn clock() {
    unafs::clock::set_clock_hook(|| 1_790_000_000);
}

fn pattern(tag: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| tag.wrapping_mul(37) ^ (i as u8).wrapping_mul(7) ^ (i / BLK) as u8).collect()
}

fn s(v: &str) -> AttributeValue {
    AttributeValue::String(v.into())
}

fn old_attrs() -> BTreeMap<String, AttributeValue> {
    BTreeMap::from([("owner".into(), s("alice")), ("grants:dave".into(), s("rw")), ("note".into(), AttributeValue::Int(7))])
}

fn new_attrs() -> BTreeMap<String, AttributeValue> {
    BTreeMap::from([("owner".into(), s("erin")), ("grants:frank".into(), s("r"))])
}

/// A file as a reader sees it: bytes, every attribute, every version with its bytes.
#[derive(Debug, Clone, PartialEq)]
struct FileView {
    data: Vec<u8>,
    attrs: BTreeMap<String, AttributeValue>,
    versions: Vec<(u64, u64, Vec<u8>)>,
}

fn view(fs: &mut UnaFS<Dev>, id: u64) -> FileView {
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

const OTHERS: [&str; 3] = ["/other.txt", "/dir/inner.bin", "/ver.txt"];

struct Scene {
    base: Arc<Vec<u8>>,
    root: u64,
    /// The file `doc.txt` before the op (`None`: the name is absent).
    old: Option<(u64, FileView)>,
    others: Vec<FileView>,
    gen0: u64,
    free0: u64,
}

/// A volume with three other files (one with attributes, one in a directory, one with a version) and `doc.txt`
/// holding `old` (its rows `old_attrs`, one earlier version) — or no `doc.txt`.
fn scene(old: Option<&[u8]>) -> Scene {
    clock();
    let mut fs = UnaFS::format(Dev::blank(VOL), 0).expect("format");
    fs.set_versioning(true);
    let root = fs.superblock.root_inode;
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
    let others = OTHERS.iter().map(|p| {
        let id = fs.resolve_path(p).unwrap();
        view(&mut fs, id)
    }).collect();
    let old = old.map(|_| {
        let id = fs.resolve_path(DOC).unwrap();
        (id, view(&mut fs, id))
    });
    let base = fs.device.flatten();
    Scene { base, root, old, others, gen0, free0 }
}

// ---------------------------------------------------------------- the ops and the drivers

#[derive(Clone, Copy, Debug, PartialEq)]
enum Verb {
    Data { keep: bool },
    Fresh,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Path {
    Auto,
    Split,
}

/// The kernel's `splitwrite::run` in miniature (the shape `tests/commit_split.rs` `drive` takes, with its error arms).
fn split_drive<R>(fs: &mut UnaFS<Dev>, mut op: impl FnMut(&mut UnaFS<Dev>) -> Result<R, FileSystemError>) -> Result<R, FileSystemError> {
    let (mut again, mut lost) = (None, 0);
    for _ in 0..32 {
        fs.set_autocommit(false);
        fs.hold_fresh(true);
        if let Some(a) = again.take() {
            fs.resume_again(a);
        }
        let r = op(fs);
        let next = fs.take_again();
        fs.hold_fresh(false);
        fs.set_autocommit(true);
        if !fs.has_staged() {
            return if next.is_some() { Err(FileSystemError::CorruptVolume("short op")) } else { r };
        }
        let st = match fs.stage() {
            Ok(Some(st)) => st,
            Ok(None) => match next {
                Some(a) => {
                    again = Some(a);
                    continue;
                }
                None => return r,
            },
            Err(e) => return Err(e),
        };
        let wrote = st.write_staged(&mut fs.device).is_ok();
        let out = if !wrote {
            if fs.holds_staged(&st) { Some(fs.commit()) } else { None }
        } else {
            match fs.flip(&st) {
                Ok(FlipOutcome::Landed) => Some(Ok(())),
                Ok(FlipOutcome::Restage) => Some(fs.commit()),
                Ok(FlipOutcome::Lost) => None,
                Err(e) => Some(Err(e)),
            }
        };
        match out {
            Some(Ok(())) => match next {
                Some(a) => again = Some(a),
                None => return r,
            },
            Some(Err(e)) => return Err(e),
            None => {
                lost += 1;
                if lost >= 3 {
                    return Err(FileSystemError::CorruptVolume("lost"));
                }
            }
        }
    }
    Err(FileSystemError::CorruptVolume("unbounded"))
}

fn apply(fs: &mut UnaFS<Dev>, sc: &Scene, verb: Verb, path: Path, new: &[u8]) -> Result<u64, FileSystemError> {
    let root = sc.root;
    let target = sc.old.as_ref().map(|(id, _)| *id).unwrap_or(0);
    let attrs = new_attrs();
    let op = |fs: &mut UnaFS<Dev>| match verb {
        Verb::Data { keep } => fs.replace_data(target, new, keep).map(|_| target),
        Verb::Fresh => fs.replace_fresh(root, DOC, &attrs, new),
    };
    match path {
        Path::Auto => op(fs),
        Path::Split => split_drive(fs, op),
    }
}

struct Run {
    result: Result<u64, FileSystemError>,
    gen_before: u64,
    gen_after: u64,
    alive: bool,
    writes: u64,
    watch_bad: u64,
    medium: Dev,
}

fn run(sc: &Scene, verb: Verb, path: Path, new: &[u8], fault: Option<(u64, Mode)>) -> Run {
    let mut dev = Dev::over(sc.base.clone(), VOL);
    if let Some((_, v)) = &sc.old {
        // The reader's plan: the old file's blocks and the bytes they hold.
        let mut fs = UnaFS::mount(dev.clone()).expect("mount");
        let id = sc.old.as_ref().unwrap().0;
        let inode = fs.read_inode(id).unwrap();
        for e in &inode.chunks {
            for i in 0..e.length.div_ceil(BLOCK_SIZE) {
                let at = (e.logical_offset as usize) + i as usize * BLK;
                let end = (at + BLK).min(v.data.len());
                dev.watch.push((e.physical_block + i, v.data[at..end].to_vec()));
            }
        }
    }
    dev.fault = fault;
    let mut fs = UnaFS::mount(dev).expect("mount");
    fs.set_versioning(true);
    let gen_before = fs.root_generation();
    let result = apply(&mut fs, sc, verb, path, new);
    let r = Run {
        result,
        gen_before,
        gen_after: fs.root_generation(),
        alive: !fs.device.dead,
        writes: fs.device.writes,
        watch_bad: fs.device.watch_bad,
        medium: fs.device.medium(),
    };
    drop(fs);
    r
}

// ---------------------------------------------------------------- the check

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Old,
    New,
}

#[derive(Default, Debug)]
struct Tally {
    runs: u64,
    old: u64,
    new: u64,
    /// `Err` from a dead device with the new tree on the medium (the caller's "unsure").
    unsure_new: u64,
    unsure_old: u64,
    /// `Err` from a live device whose instance reloaded the new root (generation moved).
    err_landed: u64,
}

/// Every allocated inode id must be named (fsck counts an unnamed allocated inode as live, so it cannot see this leak).
fn unnamed_inodes(m: &mut UnaFS<Dev>) -> Vec<u64> {
    let (rec, _) = unafs::root::read_active(&mut m.device).unwrap().unwrap();
    let mut named = BTreeSet::from([1u64, 2, 3, 4]);
    let mut stack = vec![m.superblock.root_inode];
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

struct Reference {
    generation: u64,
    free: u64,
    new_id: u64,
}

fn check(sc: &Scene, verb: Verb, new: &[u8], refr: &Reference, r: &Run, t: &mut Tally, what: &str) {
    assert_eq!(r.watch_bad, 0, "{what}: a block of the old file changed while the op ran");
    let mut m = UnaFS::mount(r.medium.clone()).unwrap_or_else(|e| panic!("{what}: remount: {e:?}"));
    let g = m.root_generation();
    let side = if g == sc.gen0 {
        Side::Old
    } else if g == refr.generation {
        Side::New
    } else {
        // A root that is neither: say what the file holds there (the mix a reader would get).
        let held = match m.resolve_path(DOC) {
            Err(_) => String::from("the name is absent"),
            Ok(id) => {
                let size = m.read_inode(id).map(|i| i.size).unwrap_or(0);
                let d = m.read_data(id, 0, size).unwrap_or_default();
                let kind = if d.is_empty() { "empty" } else if new.starts_with(&d) { "a prefix of the new bytes" } else { "other bytes" };
                format!("{size} bytes, {kind}")
            }
        };
        panic!("{what}: generation {g} is neither the old {} nor the new {}; doc.txt holds {held}", sc.gen0, refr.generation)
    };

    // The verb's answer against the medium.
    match (&r.result, r.alive, r.gen_after > r.gen_before) {
        (Ok(id), _, _) => {
            assert_eq!(side, Side::New, "{what}: Ok but the medium holds the old tree");
            if verb == Verb::Fresh {
                assert_eq!(*id, refr.new_id, "{what}: returned id");
            }
        }
        (Err(_), _, true) => {
            assert_eq!(side, Side::New, "{what}: the instance reloaded a new root the medium does not hold");
            t.err_landed += 1;
        }
        (Err(e), true, false) => assert_eq!(side, Side::Old, "{what}: Err({e:?}) on a live device but the new tree landed"),
        (Err(_), false, false) => {
            if side == Side::New { t.unsure_new += 1 } else { t.unsure_old += 1 }
        }
    }

    // The file.
    let found = m.resolve_path(DOC).ok();
    match (verb, side) {
        (_, Side::Old) => match &sc.old {
            Some((id, v)) => {
                assert_eq!(found, Some(*id), "{what}: old link");
                assert!(view(&mut m, *id) == *v, "{what}: the old file is not exactly the old file");
            }
            None => assert_eq!(found, None, "{what}: the name appeared on the old side"),
        },
        (Verb::Data { keep }, Side::New) => {
            let (id, v) = sc.old.as_ref().unwrap();
            assert_eq!(found, Some(*id), "{what}: replace_data moved the link");
            let now = view(&mut m, *id);
            assert!(now.data == new, "{what}: the new contents are not exactly the new bytes");
            assert_eq!(now.attrs, v.attrs, "{what}: the rows changed");
            if keep && !v.data.is_empty() {
                assert_eq!(now.versions.len(), v.versions.len() + 1, "{what}: one version kept");
                assert_eq!(&now.versions[1..], &v.versions[..], "{what}: the earlier versions");
                assert!(now.versions[0].2 == v.data, "{what}: the kept version is the old contents");
            } else {
                assert_eq!(now.versions, v.versions, "{what}: no version kept");
            }
        }
        (Verb::Fresh, Side::New) => {
            let id = found.unwrap_or_else(|| panic!("{what}: the new link is missing"));
            assert_eq!(id, refr.new_id, "{what}: the new inode");
            let now = view(&mut m, id);
            assert!(now.data == new, "{what}: the new contents are not exactly the new bytes");
            assert_eq!(now.attrs, new_attrs(), "{what}: the fresh inode's rows");
            assert!(now.versions.is_empty(), "{what}: a fresh inode has no versions");
            if let Some((old_id, _)) = &sc.old {
                assert_ne!(id, *old_id);
                assert!(matches!(m.read_inode(*old_id), Err(FileSystemError::NotFound)), "{what}: the old inode was not released");
            }
            assert_eq!(m.query("owner == \"erin\"").unwrap().iter().map(|h| h.inode_id).collect::<Vec<_>>(), vec![id], "{what}: index");
        }
    }
    if side == Side::Old && verb == Verb::Fresh {
        assert!(m.query("owner == \"erin\"").unwrap().is_empty(), "{what}: the new rows leaked into the old index");
    }
    if found.is_some() {
        assert!(m.find_names("doc", 8).unwrap().hits.iter().any(|h| h.path == "/doc.txt"), "{what}: name index");
    }

    // Everything else, and the volume.
    for (p, want) in OTHERS.iter().zip(&sc.others) {
        let id = m.resolve_path(p).unwrap();
        assert!(view(&mut m, id) == *want, "{what}: {p} changed");
    }
    let report = m.fsck(false).unwrap();
    assert!(report.is_clean(), "{what}: fsck {report:?}");
    let want_free = if side == Side::Old { sc.free0 } else { refr.free };
    assert_eq!(m.free_blocks(), want_free, "{what}: free count (a leak or a double free)");
    assert!(unnamed_inodes(&mut m).is_empty(), "{what}: an allocated inode with no name");
    let mut rep = UnaFS::mount(r.medium.clone()).unwrap();
    let rr = rep.fsck(true).unwrap();
    assert_eq!(rr.reclaimed_blocks, 0, "{what}: repair reclaimed blocks");
    assert_eq!(rep.free_blocks(), want_free, "{what}: repair moved the free count");

    t.runs += 1;
    if side == Side::Old { t.old += 1 } else { t.new += 1 }
}

/// The whole enumeration of one case: N from the clean run, then every k in 0..=N in every mode.
fn enumerate(name: &str, old: Option<&[u8]>, new: &[u8], verb: Verb, path: Path) -> Tally {
    let sc = scene(old);
    let clean = run(&sc, verb, path, new, None);
    let new_id = clean.result.as_ref().copied().unwrap_or_else(|e| panic!("{name}: clean run: {e:?}"));
    let n = clean.writes;
    let refr = {
        let m = UnaFS::mount(clean.medium.clone()).unwrap();
        Reference { generation: m.root_generation(), free: m.free_blocks(), new_id }
    };
    let one_commit = clean.gen_after == sc.gen0 + 1; // asserted after the enumeration, so a second commit shows what a cut between them leaves
    let mut t = Tally::default();
    check(&sc, verb, new, &refr, &clean, &mut t, &format!("{name} clean"));
    t = Tally::default();
    for k in 0..=n {
        for mode in MODES {
            let r = run(&sc, verb, path, new, Some((k, mode)));
            check(&sc, verb, new, &refr, &r, &mut t, &format!("{name} {path:?} k={k}/{n} {mode:?}"));
        }
    }
    eprintln!(
        "[replace] case={name} verb={verb:?} path={path:?} N={n} runs={} old={} new={} err_landed={} unsure_new={} unsure_old={}",
        t.runs, t.old, t.new, t.err_landed, t.unsure_new, t.unsure_old
    );
    assert!(one_commit, "{name}: one commit");
    assert_eq!(t.runs, (n + 1) * MODES.len() as u64);
    assert!(t.old > 0 && t.new > 0, "{name}: both sides reached");
    t
}

fn sizes() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (pattern(20, BLK), pattern(21, 3 * BLK + 100), pattern(22, BIG))
}

// ---------------------------------------------------------------- replace_data

fn data_small(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (b1, sv, _) = sizes();
    let (b1b, svb) = (pattern(30, BLK), pattern(31, 3 * BLK + 100));
    let keep = Verb::Data { keep: true };
    let drop = Verb::Data { keep: false };
    enumerate("data empty->1blk", Some(&e), &b1, keep, path);
    enumerate("data 1blk->empty", Some(&b1), &e, keep, path);
    enumerate("data 1blk->1blk", Some(&b1), &b1b, keep, path);
    enumerate("data 3blk->3blk", Some(&sv), &svb, keep, path);
    enumerate("data 1blk->3blk", Some(&b1), &sv, keep, path);
    enumerate("data 3blk->1blk", Some(&sv), &b1, keep, path);
    enumerate("data 1blk->3blk nokeep", Some(&b1), &sv, drop, path);
    enumerate("data 3blk->1blk nokeep", Some(&sv), &b1, drop, path);
}

fn data_big(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (_, sv, big) = sizes();
    let keep = Verb::Data { keep: true };
    enumerate("data empty->big nokeep", Some(&e), &big, Verb::Data { keep: false }, path);
    enumerate("data empty->big", Some(&e), &big, keep, path);
    enumerate("data 3blk->big", Some(&sv), &big, keep, path);
    enumerate("data big->3blk", Some(&big), &sv, keep, path);
}

#[test]
fn replace_data_small_autocommit() {
    data_small(Path::Auto);
}

#[test]
fn replace_data_small_split() {
    data_small(Path::Split);
}

#[test]
fn replace_data_big_autocommit() {
    data_big(Path::Auto);
}

#[test]
fn replace_data_big_split() {
    data_big(Path::Split);
}

// ---------------------------------------------------------------- replace_fresh

fn fresh_small(path: Path) {
    let e: Vec<u8> = Vec::new();
    let (b1, sv, _) = sizes();
    let (b1b, svb) = (pattern(30, BLK), pattern(31, 3 * BLK + 100));
    let f = Verb::Fresh;
    enumerate("fresh absent->empty", None, &e, f, path);
    enumerate("fresh absent->1blk", None, &b1, f, path);
    enumerate("fresh absent->3blk", None, &sv, f, path);
    enumerate("fresh empty->1blk", Some(&e), &b1, f, path);
    enumerate("fresh 1blk->empty", Some(&b1), &e, f, path);
    enumerate("fresh 1blk->1blk", Some(&b1), &b1b, f, path);
    enumerate("fresh 3blk->3blk", Some(&sv), &svb, f, path);
    enumerate("fresh 1blk->3blk", Some(&b1), &sv, f, path);
    enumerate("fresh 3blk->1blk", Some(&sv), &b1, f, path);
}

fn fresh_big(path: Path) {
    let (_, sv, big) = sizes();
    let f = Verb::Fresh;
    enumerate("fresh absent->big", None, &big, f, path);
    enumerate("fresh 3blk->big", Some(&sv), &big, f, path);
    enumerate("fresh big->3blk", Some(&big), &sv, f, path);
}

#[test]
fn replace_fresh_small_autocommit() {
    fresh_small(Path::Auto);
}

#[test]
fn replace_fresh_small_split() {
    fresh_small(Path::Split);
}

#[test]
fn replace_fresh_big_autocommit() {
    fresh_big(Path::Auto);
}

#[test]
fn replace_fresh_big_split() {
    fresh_big(Path::Split);
}

// ---------------------------------------------------------------- one commit, the reader, the refusals

#[test]
fn each_replace_is_one_commit_and_writes_nothing_under_the_split_op() {
    let (b1, sv, big) = sizes();
    for (verb, old) in [(Verb::Data { keep: true }, Some(&sv)), (Verb::Fresh, Some(&sv)), (Verb::Fresh, None)] {
        for new in [&b1, &big] {
            let sc = scene(old.map(|v| &v[..]));
            let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
            fs.set_versioning(true);
            let c0 = fs.commit_stats().commits;
            fs.set_autocommit(false);
            fs.hold_fresh(true);
            let w0 = fs.device.writes;
            let target = sc.old.as_ref().map(|(id, _)| *id).unwrap_or(0);
            match verb {
                Verb::Data { keep } => fs.replace_data(target, new, keep).unwrap(),
                Verb::Fresh => {
                    fs.replace_fresh(sc.root, DOC, &new_attrs(), new).unwrap();
                }
            }
            assert!(fs.take_again().is_none(), "{verb:?}: a replace never asks for another run");
            assert_eq!(fs.device.writes, w0, "{verb:?}: the split op wrote to the medium");
            assert_eq!(fs.commit_stats().held_direct, 0, "{verb:?}: nothing spilled");
            fs.hold_fresh(false);
            let st = fs.stage().unwrap().expect("staged");
            st.write_staged(&mut fs.device).unwrap();
            assert_eq!(fs.flip(&st).unwrap(), FlipOutcome::Landed);
            assert_eq!(fs.commit_stats().commits, c0 + 1, "{verb:?}: exactly one commit");
            assert_eq!(fs.root_generation(), sc.gen0 + 1);
        }
    }
}

#[test]
fn a_reader_planned_on_the_old_root_reads_old_until_the_generation_moves() {
    // The kernel's split read: plan (extents + generation) under the lock, read the blocks off it, then check the
    // generation. Here the plan is taken before two replaces in a row; at every write of both, the planned blocks are
    // read off the medium. Old bytes while the generation is the plan's; once it moved the reader re-plans and reads the
    // new bytes exactly. The second replace may reuse the first one's released blocks (K8a allows it after the first
    // flip), which is why the generation check is the reader's guard.
    let (_, sv, big) = sizes();
    for path in [Path::Auto, Path::Split] {
        for verb in [Verb::Data { keep: false }, Verb::Fresh] {
            let sc = scene(Some(&sv));
            let (id, v) = sc.old.clone().unwrap();
            let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
            let plan_gen = fs.root_generation();
            let inode = fs.read_inode(id).unwrap();
            let plan: Vec<(u64, Vec<u8>)> = inode
                .chunks
                .iter()
                .flat_map(|e| (0..e.length.div_ceil(BLOCK_SIZE)).map(move |i| (e, i)))
                .map(|(e, i)| {
                    let at = e.logical_offset as usize + i as usize * BLK;
                    (e.physical_block + i, v.data[at..(at + BLK).min(v.data.len())].to_vec())
                })
                .collect();
            fs.device.watch = plan.clone();
            apply(&mut fs, &sc, verb, path, &big).unwrap();
            assert_eq!(fs.device.watch_bad, 0, "{verb:?} {path:?}: the old blocks changed under the first replace");
            // The reader reads its plan now: still the old bytes (released, not reused before the flip).
            let read: Vec<u8> = plan.iter().flat_map(|(b, want)| fs.device.peek(*b)[..want.len()].to_vec()).collect();
            assert!(read == v.data, "{verb:?} {path:?}: the stale plan read a mix");
            assert_ne!(fs.root_generation(), plan_gen, "the generation moved: the reader re-plans");
            let now = fs.resolve_path(DOC).unwrap();
            let size = fs.read_inode(now).unwrap().size;
            assert!(fs.read_data(now, 0, size).unwrap() == big, "{verb:?} {path:?}: the re-plan reads the new bytes");
            // A second replace may reuse the released blocks: any planned block that changes, changes under a moved
            // generation (never under the plan's).
            let g1 = fs.root_generation();
            fs.device.watch_bad = 0;
            let sc2 = Scene { old: Some((now, view(&mut fs, now))), ..scene_like(&sc) };
            apply(&mut fs, &sc2, verb, path, &sv).unwrap();
            if fs.device.watch_bad > 0 {
                assert!(fs.root_generation() > g1 && g1 > plan_gen);
            }
            eprintln!("[replace] reader verb={verb:?} path={path:?} stale_plan_blocks_reused_by_second={}", fs.device.watch_bad);
        }
    }
}

fn scene_like(sc: &Scene) -> Scene {
    Scene { base: sc.base.clone(), root: sc.root, old: None, others: sc.others.clone(), gen0: sc.gen0, free0: sc.free0 }
}

#[test]
fn refusals_change_nothing() {
    let (b1, sv, _) = sizes();
    let sc = scene(Some(&sv));
    let (id, v) = sc.old.clone().unwrap();
    let mut fs = UnaFS::mount(Dev::over(sc.base.clone(), VOL)).unwrap();
    fs.set_versioning(true);
    let dir = fs.resolve_path("/dir").unwrap();
    assert!(matches!(fs.replace_data(dir, &b1, true), Err(FileSystemError::IsADirectory)));
    assert!(matches!(fs.replace_data(fs.superblock.catalog_inode, &b1, true), Err(FileSystemError::NotFound)));
    assert!(matches!(fs.replace_data(4, &b1, true), Err(FileSystemError::NotFound)), "the reclaim queue is a system object");
    assert!(matches!(fs.replace_data(999_999, &b1, true), Err(FileSystemError::NotFound)));
    assert!(matches!(fs.replace_fresh(id, "x", &new_attrs(), &b1), Err(FileSystemError::NotADirectory)));
    assert!(matches!(fs.replace_fresh(sc.root, "dir", &new_attrs(), &b1), Err(FileSystemError::IsADirectory)));
    assert_eq!(fs.root_generation(), sc.gen0);
    assert_eq!(fs.device.writes, 0, "a refusal writes nothing");
    assert!(view(&mut fs, id) == v);
    assert!(fs.fsck(false).unwrap().is_clean());
}

// ---------------------------------------------------------------- a full volume

/// `doc.txt` of `doc_blocks` blocks, then a filler until at most `left` usable blocks remain.
fn full(doc_blocks: usize, left: u64, versioned_doc: bool) -> (UnaFS<Dev>, u64) {
    clock();
    let mut fs = UnaFS::format(Dev::blank(512), 0).expect("format");
    let root = fs.superblock.root_inode;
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

fn medium_of(fs: &UnaFS<Dev>) -> Dev {
    fs.device.medium()
}

#[test]
fn a_full_volume_refuses_honestly_and_keeps_the_old_file() {
    for path in [Path::Auto, Path::Split] {
        // 20 blocks of document, 12 usable blocks left: a replace by 15 blocks (smaller than the old 20) is refused —
        // the old contents keep their blocks until the commit (K8a), so the new ones need room of their own.
        let (mut fs, doc) = full(20, 12, false);
        let (g0, free0) = (fs.root_generation(), fs.free_blocks());
        let new = pattern(5, 15 * BLK);
        let medium0 = medium_of(&fs).flatten();
        let sc = Scene { base: medium0.clone(), root: fs.superblock.root_inode, old: Some((doc, view(&mut fs, doc))), others: Vec::new(), gen0: g0, free0 };
        let r = apply(&mut fs, &sc, Verb::Data { keep: true }, path, &new);
        assert!(matches!(r, Err(FileSystemError::NoSpace)), "{path:?}: {r:?}");
        assert_eq!(fs.no_space_kind(), Some(unafs::refmap::NoSpaceKind::Reserve));
        let r = apply(&mut fs, &sc, Verb::Fresh, path, &new);
        assert!(matches!(r, Err(FileSystemError::NoSpace)), "{path:?} fresh: {r:?}");
        assert_eq!((fs.root_generation(), fs.free_blocks()), (g0, free0), "{path:?}: nothing committed");
        if path == Path::Split {
            assert!(*medium_of(&fs).flatten() == *medium0, "split: the refused op wrote nothing to the medium");
        }
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(view(&mut m, doc) == sc.old.as_ref().unwrap().1, "{path:?}: the old file");
        assert!(m.fsck(false).unwrap().is_clean());
        // And a replace that fits lands.
        let fits = pattern(6, 8 * BLK);
        apply(&mut fs, &sc, Verb::Data { keep: false }, path, &fits).unwrap();
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(m.read_data(doc, 0, (8 * BLK) as u64).unwrap() == fits);
        assert_eq!(m.read_inode(doc).unwrap().size, (8 * BLK) as u64);
        assert!(m.fsck(false).unwrap().is_clean());
    }
}

#[test]
fn a_full_versioned_volume_spends_old_versions_then_replaces() {
    // Versioning on: the oldest versions are dropped (each its own commit, a split op's drop its own staged commit)
    // when they can make the room; then the replace lands in one commit. When they cannot, NoSpace and none is dropped.
    for path in [Path::Auto, Path::Split] {
        let (mut fs, doc) = full(30, 12, true);
        fs.set_versioning(true);
        assert_eq!(fs.versions(doc).unwrap().len(), 1);
        let g0 = fs.root_generation();
        let sc = Scene { base: medium_of(&fs).flatten(), root: fs.superblock.root_inode, old: Some((doc, view(&mut fs, doc))), others: Vec::new(), gen0: g0, free0: fs.free_blocks() };
        let new = pattern(7, 20 * BLK);
        apply(&mut fs, &sc, Verb::Data { keep: false }, path, &new).unwrap();
        assert_eq!(fs.root_generation(), g0 + 2, "{path:?}: the drop, then the replace");
        let mut m = UnaFS::mount(medium_of(&fs)).unwrap();
        assert!(m.read_data(doc, 0, (20 * BLK) as u64).unwrap() == new);
        assert_eq!(m.versions(doc).unwrap().len(), 0, "{path:?}: the old version paid for the room, none kept");
        assert_eq!(m.get_attribute(doc, "owner").unwrap(), Some(s("alice")));
        assert!(m.fsck(false).unwrap().is_clean());

        // Too big for the versions to pay for: refused, the version kept.
        let (mut fs, doc) = full(30, 12, true);
        fs.set_versioning(true);
        let g0 = fs.root_generation();
        let r = fs.replace_data(doc, &pattern(8, 60 * BLK), true);
        assert!(matches!(r, Err(FileSystemError::NoSpace)), "{r:?}");
        assert_eq!(fs.root_generation(), g0, "no drop when the drops cannot make the room");
        assert_eq!(fs.versions(doc).unwrap().len(), 1);
    }
}

// ---------------------------------------------------------------- an older build reads it

#[test]
fn images_for_an_older_build() {
    // With UNAFS_REPLACE_DUMP=<dir>, write two images the verbs produced (a replace_data that kept a version, and a
    // replace_fresh over an existing name) for `tools/unafs` built from the base commit to read and fsck.
    let Ok(dir) = std::env::var("UNAFS_REPLACE_DUMP") else {
        return;
    };
    let (_, sv, big) = sizes();
    for (name, verb) in [("replace_data.img", Verb::Data { keep: true }), ("replace_fresh.img", Verb::Fresh)] {
        let sc = scene(Some(&sv));
        let r = run(&sc, verb, Path::Split, &big, None);
        r.result.unwrap();
        std::fs::write(format!("{dir}/{name}"), &*r.medium.flatten()).unwrap();
    }
    std::fs::write(format!("{dir}/expected_doc.bin"), &big).unwrap();
    std::fs::write(format!("{dir}/expected_version.bin"), &sv).unwrap();
}
