// UNAFSCONTRACT5 (SR10261): the BENCH's copy of review 5's harness (zz_review5_faults.rs lines 1-1106, unedited but for
// this header) and of its three survivor-killing tests (X8, X10+X11, X12, lines 1961-2123, unedited), so the debug leg of
// `./arroyo check` (`cargo test -p unafs`) runs them: the reviewer's own file is gated behind the `review5-heavy` feature
// and runs in the heavy (release) stage only (see Cargo.toml). Plus the bench's own test on the scene of
// `r5_notlanded_after_a_version_drop_landed` (seat ruling R-1b (i)): NotLanded, contents Old, and the reported
// `versions_dropped` difference equals the kept versions before minus after on a fresh mount.
#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use unafs::fs::{CommitError, CommitFate, Doubt, FileSystemError, FlipOutcome, Landing, Replaced, Standing};
use unafs::inode::AttributeValue;
use unafs::storage::Error as SE;
use unafs::{BlockDevice, MemDevice, UnaFS};

const BLK: usize = 4096;
const SEC: usize = 512;

thread_local! { static CLOCK: Cell<u64> = const { Cell::new(1_790_000_000) }; }
fn clock_hook() -> u64 {
    CLOCK.with(|c| c.get())
}
fn set_clock(v: u64) {
    unafs::clock::set_clock_hook(clock_hook);
    CLOCK.with(|c| c.set(v));
}

// ------------------------------------------------------------------ rng (seed printed by every sampler)
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

// ------------------------------------------------------------------ the device
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum WF {
    // inside W, F, R
    ErrNever,   // Err; never reaches the medium
    ErrNow,     // Err; whole on the medium at once
    ErrPend,    // Err; not readable; settles whole at the next Ok flush; at a cut it may or may not land
    ErrGarbage, // Err; "other bytes" (0xE7) over the span, on the medium at once
    ErrTorn,    // Err; the first half of the span new, the rest old, on the medium at once
    ErrPendGarbage, // Err; not readable; other bytes land at the next Ok flush (or at a cut)
    ErrZero,    // Err; zeros over the span, on the medium at once
    ErrOldSectors, // Err; the span's odd 512 B sectors new, the even ones zero (a mix by sector)
    CutBefore,  // power cut before the write: device stops
    CutAfter,   // power cut with the write in the volatile cache: device stops
    // OUTSIDE the contract (a real kernel device may do it)
    OkLost,  // Ok, never lands, reads keep returning the old bytes (W broken: Orin without CMD13)
    OkGhost, // Ok, readable from the cache, silently dropped by the next flush which answers Ok (F broken)
    ErrLate, // Err, not readable, NOT settled by a flush that answers Ok, lands later (F broken: SD CMD24 timeout)
    ErrSeen, // Err, never lands, but readable from a cache until power is lost (R broken: a cache filled by a failed write)
}
const IN_W: [WF; 10] = [WF::ErrNever, WF::ErrNow, WF::ErrPend, WF::ErrGarbage, WF::ErrTorn, WF::ErrPendGarbage, WF::ErrZero, WF::ErrOldSectors, WF::CutBefore, WF::CutAfter];
const ERRS: usize = 8; // the kinds that leave the device up
const OUT_W: [WF; 4] = [WF::OkLost, WF::OkGhost, WF::ErrLate, WF::ErrSeen];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum FF {
    Err,     // Err; the cache is kept (inside)
    Cut,     // power cut at the flush (inside)
    ErrDrop, // Err and the cache is dropped; the next flush answers Ok (OUTSIDE: fsync-once semantics)
    OkNoop,  // Ok, nothing drained (OUTSIDE: USB without SYNCHRONIZE CACHE)
}

/// What the device does after its first fault fired (the device stays up).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Post {
    Healthy,
    Flush(u64), // the next n flushes answer Err (u64::MAX: all)
    Read(u64),  // the next n reads answer Err
    Both(u64, u64),
}
const POSTS: [Post; 7] = [Post::Healthy, Post::Flush(1), Post::Flush(u64::MAX), Post::Read(1), Post::Read(2), Post::Read(u64::MAX), Post::Both(1, 1)];

#[derive(Clone, Debug)]
struct Pend {
    blk: u64,
    off: usize,
    bytes: Vec<u8>,
    visible: bool, // reads see it
    on_flush: bool, // an Ok flush puts it on the medium
    on_cut: bool,   // a power cut may put it on the medium
    ghost: bool,    // dropped by the next flush
}

#[derive(Clone, Debug, Default)]
struct Plan {
    w: BTreeMap<u64, WF>,
    f: BTreeMap<u64, FF>,
    r: BTreeSet<u64>,
    post: Option<Post>,
}

#[derive(Clone)]
struct Core {
    med: Vec<u8>,
    blocks: u64,
    pend: Vec<Pend>,
    /// true: an Ok write is on the medium at once (a synchronous device); false: it waits in the volatile cache.
    through: bool,
    /// true: a sector write is a read-modify-write of the whole block (the trait default: MemDevice, FileDevice).
    rmw: bool,
    nw: u64,
    nf: u64,
    nr: u64,
    plan: Plan,
    flush_fail: u64,
    read_fail: u64,
    dead: bool,
    fired: u64,
    slot_writes: Vec<u64>,
    b0_writes: Vec<u64>,
    root_writes: Vec<u64>,
    bad_blocks: BTreeSet<u64>,
    read_log: Vec<u64>,
}

fn io(s: &str) -> SE {
    SE::Io(s.into())
}

impl Core {
    fn new(med: Vec<u8>, through: bool, rmw: bool) -> Core {
        let blocks = (med.len() / BLK) as u64;
        Core { med, blocks, pend: Vec::new(), through, rmw, nw: 0, nf: 0, nr: 0, plan: Plan::default(), flush_fail: 0, read_fail: 0, dead: false, fired: 0, slot_writes: Vec::new(), b0_writes: Vec::new(), root_writes: Vec::new(), bad_blocks: BTreeSet::new(), read_log: Vec::new() }
    }
    fn arm(&mut self, plan: Plan) {
        self.nw = 0;
        self.nf = 0;
        self.nr = 0;
        self.fired = 0;
        self.slot_writes.clear();
        self.b0_writes.clear();
        self.read_log.clear();
        self.root_writes.clear();
        self.plan = plan;
    }
    /// No fault from now on; power stays on (the cache is kept).
    fn heal(&mut self) {
        self.plan = Plan::default();
        self.flush_fail = 0;
        self.read_fail = 0;
    }
    fn fire(&mut self) {
        self.fired += 1;
        if self.fired == 1 {
            match self.plan.post.unwrap_or(Post::Healthy) {
                Post::Healthy => {}
                Post::Flush(n) => self.flush_fail = n,
                Post::Read(n) => self.read_fail = n,
                Post::Both(f, r) => {
                    self.flush_fail = f;
                    self.read_fail = r;
                }
            }
        }
    }
    fn view(&self, blk: u64) -> Vec<u8> {
        let mut b = self.med[blk as usize * BLK..(blk as usize + 1) * BLK].to_vec();
        for p in self.pend.iter().filter(|p| p.blk == blk && p.visible) {
            b[p.off..p.off + p.bytes.len()].copy_from_slice(&p.bytes);
        }
        b
    }
    fn put(&mut self, blk: u64, off: usize, bytes: &[u8]) {
        let at = blk as usize * BLK + off;
        self.med[at..at + bytes.len()].copy_from_slice(bytes);
    }
    fn read(&mut self, blk: u64, buf: &mut [u8]) -> Result<(), SE> {
        if self.dead {
            return Err(io("r4: device stopped"));
        }
        if blk >= self.blocks || buf.len() != BLK {
            return Err(SE::OutOfBounds(blk));
        }
        let j = self.nr;
        self.nr += 1;
        self.read_log.push(blk);
        if self.bad_blocks.contains(&blk) {
            return Err(io("r5: unreadable block"));
        }
        if self.plan.r.contains(&j) {
            self.fire();
            return Err(io("r4: read fault"));
        }
        if self.read_fail > 0 {
            self.read_fail = self.read_fail.saturating_sub(if self.read_fail == u64::MAX { 0 } else { 1 });
            return Err(io("r4: read fault (post)"));
        }
        buf.copy_from_slice(&self.view(blk));
        Ok(())
    }
    fn write(&mut self, blk: u64, off: usize, bytes: &[u8], slot: bool) -> Result<(), SE> {
        if self.dead {
            return Err(io("r4: device stopped"));
        }
        if blk >= self.blocks {
            return Err(SE::OutOfBounds(blk));
        }
        let k = self.nw;
        self.nw += 1;
        if slot {
            self.slot_writes.push(k);
        }
        if blk == 0 {
            self.b0_writes.push(k);
        }
        if blk == 1 {
            self.root_writes.push(k);
        }
        // Inside W and F a failed write that is still on its way never lands OVER a later write of the same block: the
        // device settles it first (order kept). The OUTSIDE kind ErrLate keeps the hazard on purpose.
        if self.pend.iter().any(|p| p.blk == blk && p.on_flush && !p.visible) {
            let pend = std::mem::take(&mut self.pend);
            for p in pend {
                if p.blk == blk && p.on_flush && !p.visible {
                    self.put(p.blk, p.off, &p.bytes);
                } else {
                    self.pend.push(p);
                }
            }
        }
        let Some(kind) = self.plan.w.get(&k).copied() else {
            if self.through {
                self.put(blk, off, bytes);
            } else {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: true, on_flush: true, on_cut: true, ghost: false });
            }
            return Ok(());
        };
        self.fire();
        match kind {
            WF::ErrNever => Err(io("r4: write fault (never lands)")),
            WF::ErrNow => {
                self.put(blk, off, bytes);
                Err(io("r4: write fault (landed)"))
            }
            WF::ErrPend => {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: false, on_flush: true, on_cut: true, ghost: false });
                Err(io("r4: write fault (pending)"))
            }
            WF::ErrGarbage => {
                self.put(blk, off, &vec![0xE7u8; bytes.len()]);
                Err(io("r4: write fault (garbage)"))
            }
            WF::ErrTorn => {
                self.put(blk, off, &bytes[..bytes.len() / 2]);
                Err(io("r4: write fault (torn)"))
            }
            WF::ErrPendGarbage => {
                self.pend.push(Pend { blk, off, bytes: vec![0xE7u8; bytes.len()], visible: false, on_flush: true, on_cut: false, ghost: false });
                Err(io("r4: write fault (garbage pending)"))
            }
            WF::ErrZero => {
                self.put(blk, off, &vec![0u8; bytes.len()]);
                Err(io("r4: write fault (zeros)"))
            }
            WF::ErrOldSectors => {
                let mut mix = bytes.to_vec();
                for (i, c) in mix.chunks_mut(SEC).enumerate() {
                    if i % 2 == 0 {
                        c.fill(0);
                    }
                }
                self.put(blk, off, &mix);
                Err(io("r4: write fault (sector mix)"))
            }
            WF::CutBefore => {
                self.dead = true;
                Err(io("r4: power cut"))
            }
            WF::CutAfter => {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: false, on_flush: false, on_cut: true, ghost: false });
                self.dead = true;
                Err(io("r4: power cut"))
            }
            WF::OkLost => Ok(()),
            WF::OkGhost => {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: true, on_flush: false, on_cut: false, ghost: true });
                Ok(())
            }
            WF::ErrLate => {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: false, on_flush: false, on_cut: true, ghost: false });
                Err(io("r4: write timeout (lands later)"))
            }
            WF::ErrSeen => {
                self.pend.push(Pend { blk, off, bytes: bytes.to_vec(), visible: true, on_flush: false, on_cut: false, ghost: false });
                Err(io("r4: write fault (cached)"))
            }
        }
    }
    fn drain(&mut self) {
        let pend = std::mem::take(&mut self.pend);
        for p in pend {
            if p.on_flush {
                self.put(p.blk, p.off, &p.bytes);
            } else if p.ghost {
                // OkGhost: silently dropped by the flush
            } else {
                self.pend.push(p); // ErrLate / ErrSeen: a flush neither settles nor drops it
            }
        }
    }
    fn flush(&mut self) -> Result<(), SE> {
        if self.dead {
            return Err(io("r4: device stopped"));
        }
        let f = self.nf;
        self.nf += 1;
        if let Some(kind) = self.plan.f.get(&f).copied() {
            self.fire();
            match kind {
                FF::Err => return Err(io("r4: flush fault")),
                FF::Cut => {
                    self.dead = true;
                    return Err(io("r4: power cut"));
                }
                FF::ErrDrop => {
                    self.pend.clear();
                    return Err(io("r4: flush fault (cache dropped)"));
                }
                FF::OkNoop => return Ok(()),
            }
        }
        if self.flush_fail > 0 {
            if self.flush_fail != u64::MAX {
                self.flush_fail -= 1;
            }
            return Err(io("r4: flush fault (post)"));
        }
        self.drain();
        Ok(())
    }
    /// Every image a power cut now could leave (label, image): nothing of the cache, all of it in order, and `n`
    /// random subsets applied in random order.
    fn cut_images(&self, rng: &mut Rng, n: usize) -> Vec<(String, Vec<u8>)> {
        let landable: Vec<&Pend> = self.pend.iter().filter(|p| p.on_cut).collect();
        let mut out = vec![("none".to_string(), self.med.clone())];
        if landable.is_empty() {
            return out;
        }
        let apply = |order: &[usize]| {
            let mut img = self.med.clone();
            for &i in order {
                let p = landable[i];
                let at = p.blk as usize * BLK + p.off;
                img[at..at + p.bytes.len()].copy_from_slice(&p.bytes);
            }
            img
        };
        let all: Vec<usize> = (0..landable.len()).collect();
        out.push(("all".to_string(), apply(&all)));
        // the root block's writes alone, and everything but them
        let roots: Vec<usize> = all.iter().copied().filter(|&i| landable[i].blk == 1).collect();
        if !roots.is_empty() && roots.len() != all.len() {
            out.push(("root-only".to_string(), apply(&roots)));
            let rest: Vec<usize> = all.iter().copied().filter(|&i| landable[i].blk != 1).collect();
            out.push(("all-but-root".to_string(), apply(&rest)));
        }
        for s in 0..n {
            let mut order: Vec<usize> = all.iter().copied().filter(|_| rng.below(2) == 0).collect();
            for i in (1..order.len()).rev() {
                order.swap(i, rng.below(i as u64 + 1) as usize);
            }
            out.push((format!("subset{s}"), apply(&order)));
        }
        out
    }
}

#[derive(Clone)]
struct H(Rc<RefCell<Core>>);
impl H {
    fn new(core: Core) -> H {
        H(Rc::new(RefCell::new(core)))
    }
}
impl BlockDevice for H {
    fn read_block(&mut self, id: u64, buf: &mut [u8]) -> Result<(), SE> {
        self.0.borrow_mut().read(id, buf)
    }
    fn write_block(&mut self, id: u64, buf: &[u8]) -> Result<(), SE> {
        if buf.len() != BLK {
            return Err(SE::BadBlockSize(buf.len(), BLK as u64));
        }
        self.0.borrow_mut().write(id, 0, buf, false)
    }
    fn block_count(&self) -> u64 {
        self.0.borrow().blocks
    }
    fn flush(&mut self) -> Result<(), SE> {
        self.0.borrow_mut().flush()
    }
    fn write_sector_in_block(&mut self, id: u64, sector: usize, buf: &[u8]) -> Result<(), SE> {
        if buf.len() != SEC || sector >= BLK / SEC {
            return Err(SE::BadBlockSize(buf.len(), SEC as u64));
        }
        let rmw = self.0.borrow().rmw;
        if rmw {
            let mut block = vec![0u8; BLK];
            self.0.borrow_mut().read(id, &mut block)?;
            block[sector * SEC..(sector + 1) * SEC].copy_from_slice(buf);
            self.0.borrow_mut().write(id, 0, &block, id == 1)
        } else {
            self.0.borrow_mut().write(id, sector * SEC, buf, id == 1)
        }
    }
}

// ------------------------------------------------------------------ scenes
fn pattern(tag: u8, len: usize) -> Vec<u8> {
    (0..len).map(|i| tag.wrapping_mul(41) ^ (i as u8).wrapping_mul(13) ^ (i / BLK) as u8 ^ ((i / 251) as u8)).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    DataAuto { keep: bool },
    FreshAuto,
    OpenTxn,
    Split { fresh: bool },
}

struct Scene {
    name: &'static str,
    img: Vec<u8>,
    old: Vec<u8>,
    new: Vec<u8>,
    other: Vec<u8>,
    versioning: bool,
    kind: Kind,
}

fn base_small(version: Option<u32>) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    set_clock(1_790_000_000);
    let dev = MemDevice::with_blocks(512);
    let mut fs = match version {
        Some(v) => UnaFS::format_with_version(dev, 0, v).unwrap(),
        None => UnaFS::format_with_version(dev, 0, unafs::superblock::VERSION).unwrap(),
    };
    let root = fs.superblock().root_inode;
    let other = pattern(1, 2 * BLK + 5);
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(o, 0, &other).unwrap();
    let old = pattern(9, 700);
    let d = fs.create_file(root, "doc.txt".into()).unwrap();
    fs.set_attribute(d, "owner".into(), AttributeValue::String("alice".into())).unwrap();
    fs.write_data(d, 0, &old).unwrap();
    (fs.into_device().into_bytes(), old, other)
}

fn base_multi() -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    set_clock(1_790_000_000);
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(512), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    let d = fs.create_file(root, "doc.txt".into()).unwrap();
    let (mut old, mut other) = (Vec::new(), Vec::new());
    for i in 0..6usize {
        let a = pattern(20 + i as u8, BLK);
        let b = pattern(40 + i as u8, BLK);
        fs.write_data(d, (i * BLK) as u64, &a).unwrap();
        fs.write_data(o, (i * BLK) as u64, &b).unwrap();
        old.extend_from_slice(&a);
        other.extend_from_slice(&b);
    }
    let n = fs.read_inode(d).unwrap().chunks.len();
    assert!(n >= 3, "the multi-extent scene has {n} extents");
    (fs.into_device().into_bytes(), old, other)
}

/// A 512-block volume, doc.txt of `doc_blocks` with one version of the same size, then a filler to `left` free blocks.
fn base_full(doc_blocks: usize, left: u64) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    base_full_v(doc_blocks, left, unafs::superblock::VERSION)
}

fn base_full_v(doc_blocks: usize, left: u64, version: u32) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    set_clock(1_790_000_000);
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(512), 0, version).unwrap();
    let root = fs.superblock().root_inode;
    let d = fs.create_file(root, "doc.txt".into()).unwrap();
    fs.set_versioning(true);
    fs.write_data(d, 0, &pattern(3, doc_blocks * BLK)).unwrap();
    let old = pattern(4, doc_blocks * BLK);
    fs.write_data(d, 0, &old).unwrap();
    fs.set_versioning(false);
    let other = pattern(1, BLK + 5);
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(o, 0, &other).unwrap();
    let fill = fs.create_file(root, "fill.bin".into()).unwrap();
    let mut at = 0u64;
    while fs.free_blocks() > left {
        fs.write_data(fill, at, &pattern(7, BLK)).unwrap();
        at += BLK as u64;
    }
    (fs.into_device().into_bytes(), old, other)
}

fn scenes() -> Vec<Scene> {
    let mut v = Vec::new();
    let (img, old, other) = base_small(None);
    let new = pattern(5, 900);
    v.push(Scene { name: "small/data/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::DataAuto { keep: false } });
    v.push(Scene { name: "small/data-keep/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: true, kind: Kind::DataAuto { keep: true } });
    v.push(Scene { name: "small/fresh/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::FreshAuto });
    v.push(Scene { name: "small/data/open-txn", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::OpenTxn });
    v.push(Scene { name: "small/data/split", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::Split { fresh: false } });
    v.push(Scene { name: "small/fresh/split", img, old, new, other, versioning: false, kind: Kind::Split { fresh: true } });
    let (img, old, other) = base_multi();
    v.push(Scene { name: "multi-extent/data/auto", img, old, new: pattern(6, 5 * BLK + 100), other, versioning: false, kind: Kind::DataAuto { keep: false } });
    let (img, old, other) = base_full(6, 4);
    let new = pattern(8, 6 * BLK);
    v.push(Scene { name: "full-versioned/data/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: true, kind: Kind::DataAuto { keep: false } });
    v.push(Scene { name: "full-versioned/data/split", img, old, new, other, versioning: true, kind: Kind::Split { fresh: false } });
    let (img, old, other) = base_small(Some(unafs::superblock::VERSION_INDEXED));
    let new = pattern(5, 900);
    v.push(Scene { name: "v6/data/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::DataAuto { keep: false } });
    v.push(Scene { name: "v6/data/split", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::Split { fresh: false } });
    v.push(Scene { name: "v6/fresh/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind: Kind::FreshAuto });
    v.push(Scene { name: "v6/data/open-txn", img, old, new, other, versioning: false, kind: Kind::OpenTxn });
    let (img, old, other) = base_full(6, 4);
    let new = pattern(8, 6 * BLK);
    v.push(Scene { name: "full-versioned/data-keep/auto", img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: true, kind: Kind::DataAuto { keep: true } });
    v.push(Scene { name: "full-versioned/fresh/auto", img, old, new, other, versioning: true, kind: Kind::FreshAuto });
    let (img, old, other) = base_full_v(6, 4, unafs::superblock::VERSION_INDEXED);
    v.push(Scene { name: "v6-full-versioned/data/auto", img: img.clone(), old: old.clone(), new: pattern(8, 6 * BLK), other: other.clone(), versioning: true, kind: Kind::DataAuto { keep: false } });
    v.push(Scene { name: "v6-full-versioned/data/split", img, old, new: pattern(8, 6 * BLK), other, versioning: true, kind: Kind::Split { fresh: false } });
    v
}

// ------------------------------------------------------------------ the oracle: a fresh mount of an image
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seen {
    Old,
    New,
    Other(String),
    NoMount(String),
}

fn look(img: &[u8], old: &[u8], new: &[u8], other: &[u8]) -> Seen {
    let mut m = match UnaFS::mount(MemDevice::from_bytes(img.to_vec())) {
        Ok(m) => m,
        Err(e) => return Seen::NoMount(format!("{e:?}")),
    };
    let rd = |m: &mut UnaFS<MemDevice>, p: &str| -> Result<Vec<u8>, String> {
        let id = m.resolve_path(p).map_err(|e| format!("{p}: {e:?}"))?;
        let size = m.read_inode(id).map_err(|e| format!("{p}: {e:?}"))?.size;
        m.read_data(id, 0, size).map_err(|e| format!("{p}: {e:?}"))
    };
    match rd(&mut m, "/other.txt") {
        Ok(d) if d == other => {}
        Ok(_) => return Seen::Other("other.txt changed".into()),
        Err(e) => return Seen::Other(e),
    }
    match rd(&mut m, "/doc.txt") {
        Ok(d) if d == new => Seen::New,
        Ok(d) if d == old => Seen::Old,
        Ok(d) => Seen::Other(format!("doc.txt holds {} bytes that are neither", d.len())),
        Err(e) => Seen::Other(e),
    }
}

// ------------------------------------------------------------------ the answer and my split driver (FOR-S3 section 4)
#[derive(Clone, Debug, PartialEq)]
enum Fin {
    Landed,
    NotLanded(String),
    Unknown(Doubt),
}

fn fin_of<T>(r: Replaced<T>) -> Result<Fin, &'static str> {
    Ok(match r {
        Replaced::Landed(_) => Fin::Landed,
        Replaced::NotLanded { cause, unwound } => Fin::NotLanded(format!("{cause:?} unwound={unwound}")),
        Replaced::Unknown { doubt, .. } => Fin::Unknown(doubt),
        Replaced::Staged(_) => return Err("Staged"),
        Replaced::RunAgain => return Err("RunAgain"),
    })
}

fn fate_fin(e: CommitError, carried_op: bool) -> Fin {
    match e.fate {
        CommitFate::NotLanded => Fin::NotLanded(format!("{:?}", e.cause)),
        CommitFate::Refused => Fin::NotLanded(format!("refused {:?}", e.cause)),
        CommitFate::Unknown(d) if carried_op => Fin::Unknown(d),
        CommitFate::Unknown(_) => Fin::NotLanded(format!("drop in doubt {:?}", e.cause)),
    }
}

/// FOR-S3 section 4 as written: HOLD 1 the op (Staged / RunAgain / an error answer, final), the stage, the write with
/// the lock "released" through ANOTHER device value on the same medium, HOLD 2 the flip.
fn drive<T>(fs: &mut UnaFS<H>, other_dev: &mut H, mut op: impl FnMut(&mut UnaFS<H>) -> Replaced<T>, trace: &mut Vec<String>) -> Fin {
    let (mut again, mut lost) = (None, 0);
    for _ in 0..24 {
        fs.set_autocommit(false);
        fs.hold_fresh(true);
        if let Some(a) = again.take() {
            fs.resume_again(a);
        }
        let ans = op(fs);
        let next = fs.take_again();
        fs.hold_fresh(false);
        fs.set_autocommit(true);
        let carried_op = match ans {
            Replaced::Staged(_) => true,
            Replaced::RunAgain => false,
            Replaced::Landed(_) => {
                trace.push("DRIVER: a split op answered Landed".into());
                return Fin::Landed;
            }
            Replaced::NotLanded { cause, unwound } => return Fin::NotLanded(format!("{cause:?} unwound={unwound}")),
            Replaced::Unknown { doubt, .. } => {
                trace.push("DRIVER: a split op answered Unknown (FOR-S3 says never)".into());
                return Fin::Unknown(doubt);
            }
        };
        trace.push(if carried_op { "staged".into() } else { "run-again".into() });
        enum Out {
            L,
            Lost,
            E(CommitError),
        }
        let whole = |fs: &mut UnaFS<H>| match fs.commit_answer() {
            Ok(()) => Out::L,
            Err(e) => Out::E(e),
        };
        let out = match fs.stage_answer() {
            Ok(Some(st)) => match st.write_staged(other_dev) {
                Ok(()) => match fs.flip_answer(&st) {
                    Ok(FlipOutcome::Landed) => Out::L,
                    Ok(FlipOutcome::Restage) => whole(fs),
                    Ok(FlipOutcome::Lost) => Out::Lost,
                    Err(e) => Out::E(e),
                },
                Err(_) => {
                    if fs.holds_staged(&st) {
                        whole(fs)
                    } else {
                        Out::Lost
                    }
                }
            },
            Ok(None) => Out::L,
            Err(e) => Out::E(e),
        };
        match out {
            Out::L if carried_op => return Fin::Landed,
            Out::L => {
                trace.push("drop landed".into());
                again = next;
            }
            Out::Lost => {
                trace.push("lost".into());
                lost += 1;
                if lost >= 3 {
                    return Fin::NotLanded("LOST_RUNS".into());
                }
            }
            Out::E(e) => return fate_fin(e, carried_op),
        }
    }
    Fin::NotLanded("driver bound".into())
}

/// Run the scene's operation; the caller's final answer.
/// UNAFSPERMIT (SR10262): CHANGED (a line the measurer named, not the reviewer's): a full versioned scene's op runs
/// inside a permit listing every version on the scene's image — without one a full volume removes nothing and
/// answers NoSpace (tests/room_permit.rs, fault_kinds.rs `full_versioned_without_a_permit_refuses_and_keeps_every_version`).
fn exec(sc: &Scene, fs: &mut UnaFS<H>, h2: &mut H, trace: &mut Vec<String>) -> Fin {
    if !sc.name.contains("full-versioned") {
        return exec_op(sc, fs, h2, trace);
    }
    let every: Vec<(u64, u64)> = {
        let mut m = UnaFS::mount(MemDevice::from_bytes(sc.img.clone())).unwrap();
        let rows = m.version_census().unwrap().rows;
        rows.iter().flat_map(|r| m.versions(r.inode).unwrap().into_iter().map(move |v| (r.inode, v.seq))).collect()
    };
    fs.with_room_permit(unafs::RoomPermit::versions(every), |fs| exec_op(sc, fs, h2, trace)).unwrap()
}

fn exec_op(sc: &Scene, fs: &mut UnaFS<H>, h2: &mut H, trace: &mut Vec<String>) -> Fin {
    let root = fs.superblock().root_inode;
    let id = match fs.resolve_path("/doc.txt") {
        Ok(id) => id,
        Err(e) => return Fin::NotLanded(format!("lookup: {e:?}")),
    };
    let attrs = BTreeMap::from([("owner".to_string(), AttributeValue::String("erin".into()))]);
    match sc.kind {
        Kind::DataAuto { keep } => fin_of(fs.replace_data(id, &sc.new, keep)).expect("autocommit answers no Staged/RunAgain"),
        Kind::FreshAuto => fin_of(fs.replace_fresh(root, "doc.txt", &attrs, &sc.new)).expect("autocommit answers no Staged/RunAgain"),
        Kind::OpenTxn => {
            fs.set_autocommit(false);
            // the caller's own open transaction: a staged file before the replace
            if let Err(e) = fs.create_file(root, "pre.txt".into()) {
                fs.set_autocommit(true);
                return Fin::NotLanded(format!("pre: {e:?}"));
            }
            let r = fs.replace_data(id, &sc.new, false);
            fs.set_autocommit(true);
            match r {
                Replaced::Staged(()) => match fs.commit_answer() {
                    Ok(()) => Fin::Landed,
                    Err(e) => fate_fin(e, true),
                },
                Replaced::RunAgain => Fin::NotLanded("RunAgain outside a split op".into()),
                o => fin_of(o).unwrap(),
            }
        }
        Kind::Split { fresh: false } => drive(fs, h2, |fs| fs.replace_data(id, &sc.new, false), trace),
        Kind::Split { fresh: true } => drive(fs, h2, |fs| fs.replace_fresh(root, "doc.txt", &attrs, &sc.new), trace),
    }
}

// ------------------------------------------------------------------ one run, judged
#[derive(Default)]
struct Tally {
    runs: u64,
    landed: u64,
    not_landed: u64,
    unknown: u64,
    settled: u64,
    poisoned: u64,
    st_unknown: u64,
    resolves: u64,
    res_landed: u64,
    res_not: u64,
    res_unknown: u64,
    same_again_landed: u64,
    same_again_unknown: u64,
    wrong_dev_certain: u64,
    wrong_dev_false: u64,
    at_risk: u64,
    at_risk_intact: u64,
    unmountable_said: u64,
    intact_eg: Vec<String>,
    false_answers: Vec<String>,
    /// False of a fresh mount, with W, F, R kept and S broken by the failed write itself ("other bytes", F's own words).
    wfr_only: Vec<String>,
    /// The instance says Settled and refuses changes on a healthy device (no answer about the medium is false).
    liveness: Vec<String>,
    notes: BTreeMap<String, u64>,
}
impl Tally {
    /// One line that contradicts the medium, filed by what the device did.
    fn wrong(&mut self, line: String) {
        self.false_answers.push(line);
    }
    fn note(&mut self, k: &str) {
        *self.notes.entry(k.to_string()).or_insert(0) += 1;
    }
    fn line(&self) -> String {
        format!(
            "runs={} Landed={} NotLanded={} Unknown={} | standing settled={} poisoned={} unknown={} | resolves={} (Landed={} NotLanded={} Unknown={}) | same-bytes-again: Landed={} Unknown={} | wrong-device: certain={} false={} | FALSE={} | at-risk answers={} (of them every cut image mounts whole: {}) unmountable images under an at-risk answer={} | Settled-but-refusing: {}",
            self.runs, self.landed, self.not_landed, self.unknown, self.settled, self.poisoned, self.st_unknown, self.resolves, self.res_landed, self.res_not, self.res_unknown, self.same_again_landed,
            self.same_again_unknown, self.wrong_dev_certain, self.wrong_dev_false, self.false_answers.len(), self.at_risk, self.at_risk_intact, self.unmountable_said, self.liveness.len()
        )
    }
}

/// `claim` (Landed / NotLanded) against every image a power cut now could leave.
fn judge(core: &Core, sc: &Scene, claim: &Landing, rng: &mut Rng, what: &str, t: &mut Tally) {
    let want = match claim {
        Landing::Landed => Seen::New,
        Landing::NotLanded => Seen::Old,
        Landing::Unknown(_) => return,
    };
    for (label, img) in core.cut_images(rng, 3) {
        let seen = look(&img, &sc.old, &sc.new, &sc.other);
        if seen != want {
            let told = if want == Seen::New { "Landed" } else { "NotLanded" };
            t.wrong(format!("{what}: told {told}; a fresh mount of the medium (cut image '{label}') sees {seen:?}"));
        }
    }
}

fn count(l: &Landing, t: &mut Tally) {
    t.resolves += 1;
    match l {
        Landing::Landed => t.res_landed += 1,
        Landing::NotLanded => t.res_not += 1,
        Landing::Unknown(_) => t.res_unknown += 1,
    }
}

fn one_run(sc: &Scene, through: bool, rmw: bool, plan: Plan, rng: &mut Rng, t: &mut Tally, deep: bool) -> Fin {
    set_clock(1_790_000_000);
    let what = format!("[{} through={through} rmw={rmw} w={:?} f={:?} r={:?} post={:?}]", sc.name, plan.w, plan.f, plan.r, plan.post);
    let h = H::new(Core::new(sc.img.clone(), through, rmw));
    let mut fs = UnaFS::mount(h.clone()).expect("clean mount");
    fs.set_versioning(sc.versioning);
    h.0.borrow_mut().arm(plan);
    let mut h2 = h.clone();
    let mut trace = Vec::new();
    let fin = exec(sc, &mut fs, &mut h2, &mut trace);
    for l in trace.iter().filter(|l| l.starts_with("DRIVER")) {
        t.note(l);
    }
    t.runs += 1;
    let standing = fs.standing();
    match standing {
        Standing::Settled => t.settled += 1,
        Standing::Poisoned => t.poisoned += 1,
        Standing::Unknown => t.st_unknown += 1,
    }
    // THE answer against the medium as left.
    match &fin {
        Fin::Landed => {
            t.landed += 1;
            judge(&h.0.borrow(), sc, &Landing::Landed, rng, &format!("{what} answer"), t);
        }
        Fin::NotLanded(c) if c.contains("VolumeAtRisk") => {
            t.not_landed += 1;
            t.at_risk += 1;
            let mut intact = true;
            for (label, img) in h.0.borrow().cut_images(rng, 3) {
                match look(&img, &sc.old, &sc.new, &sc.other) {
                    Seen::Old => {}
                    Seen::NoMount(_) => {
                        intact = false;
                        t.unmountable_said += 1;
                    }
                    seen => {
                        intact = false;
                        t.wrong(format!("{what} answer NotLanded({c}): told not saved (at risk); a fresh mount (cut image '{label}') sees {seen:?}"));
                    }
                }
            }
            if intact {
                t.at_risk_intact += 1;
                if t.intact_eg.len() < 4 {
                    t.intact_eg.push(format!("{what} NotLanded({c})"));
                }
            }
        }
        Fin::NotLanded(c) => {
            t.not_landed += 1;
            judge(&h.0.borrow(), sc, &Landing::NotLanded, rng, &format!("{what} answer NotLanded({c})"), t);
        }
        Fin::Unknown(_) => {
            t.unknown += 1;
            if standing == Standing::Settled {
                t.wrong(format!("{what}: Unknown answer on a Settled instance"));
            }
            // whatever a cut lands now, a fresh mount reads the old file or the new one — or does not mount, and then
            // only under a doubt that says at risk
            let risk = matches!(&fin, Fin::Unknown(d) if d.at_risk());
            if risk {
                t.at_risk += 1;
            }
            let mut intact = true;
            for (label, img) in h.0.borrow().cut_images(rng, 3) {
                let seen = look(&img, &sc.old, &sc.new, &sc.other);
                match seen {
                    Seen::Old | Seen::New => {}
                    Seen::NoMount(_) if risk => {
                        intact = false;
                        t.unmountable_said += 1;
                    }
                    seen => t.wrong(format!("{what}: answer Unknown (at_risk={risk}); a fresh mount of the medium (cut image '{label}') reads neither file: {seen:?}")),
                }
            }
            if risk && intact {
                t.at_risk_intact += 1;
                if t.intact_eg.len() < 4 {
                    t.intact_eg.push(format!("{what} Unknown(why={:?})", match &fin { Fin::Unknown(d) => d.why(), _ => None }));
                }
            }
        }
    }
    if !deep {
        return fin;
    }
    let frozen: Core = h.0.borrow().clone(); // the device exactly as the answer left it

    // The standing. Settled: the instance's own read agrees with every cut image, and it can be used again.
    if standing == Standing::Settled && !frozen.dead {
        let mine = fs.resolve_path("/doc.txt").and_then(|id| {
            let size = fs.read_inode(id)?.size;
            fs.read_data(id, 0, size)
        });
        for (label, img) in h.0.borrow().cut_images(rng, 2) {
            let seen = look(&img, &sc.old, &sc.new, &sc.other);
            let agrees = match (&mine, &seen) {
                (Err(_), _) => true, // a read that answers an error claims nothing
                (Ok(d), Seen::New) => *d == sc.new,
                (Ok(d), Seen::Old) => *d == sc.old,
                _ => false,
            };
            if !agrees {
                t.wrong(format!("{what}: standing Settled but the instance reads {:?} bytes and the medium (cut '{label}') sees {seen:?}", mine.as_ref().map(|d| d.len())));
            }
        }
        // use it again on a healed device: a third contents must land and the volume must stay whole
        h.0.borrow_mut().heal();
        let third = pattern(77, 3 * BLK + 11);
        match fs.resolve_path("/doc.txt") {
            Ok(id) => match fs.replace_data(id, &third, false) {
                Replaced::Landed(()) => {
                    for (label, img) in h.0.borrow().cut_images(rng, 2) {
                        let seen = look(&img, &sc.old, &third, &sc.other);
                        if seen != Seen::New {
                            t.wrong(format!("{what}: Settled instance reused: third replace told Landed, the medium (cut '{label}') sees {seen:?}"));
                        } else if let Ok(mut m) = UnaFS::mount(MemDevice::from_bytes(img)) {
                            match m.fsck(false) {
                                Ok(rep) if rep.leaked_blocks.is_empty() && rep.orphan_inodes.is_empty() => {}
                                Ok(rep) => t.note(&format!("fsck after reuse: leaked={} orphans={}", rep.leaked_blocks.len(), rep.orphan_inodes.len())),
                                Err(e) => t.wrong(format!("{what}: Settled instance reused: fsck of the medium fails {e:?}")),
                            }
                        }
                    }
                }
                Replaced::NotLanded { cause: FileSystemError::NoSpace, .. } => t.note("reuse: NoSpace"),
                o => {
                    // once more: a refusal that clears on the retry is a liveness note, one that stays is a finding
                    let first = format!("{:?}", fin_of(o));
                    match fs.replace_data(id, &third, false) {
                        Replaced::Landed(()) => t.note(&format!("Settled instance, healed device: FIRST replace refused ({first}), the retry landed")),
                        o2 => t.liveness.push(format!("{what}: Settled instance on a healed device refused a replace twice: {first} then {:?}", fin_of(o2))),
                    }
                }
            },
            Err(e) => t.wrong(format!("{what}: Settled instance cannot find doc.txt: {e:?}")),
        }
        return fin;
    }
    if standing != Standing::Settled {
        // refuses every change with no write
        let w0 = h.0.borrow().nw;
        let root = fs.superblock().root_inode;
        let r = fs.create_file(root, "probe".into());
        if !matches!(r, Err(FileSystemError::MustRemount)) || h.0.borrow().nw != w0 {
            t.wrong(format!("{what}: a {standing:?} instance answered {r:?} to a change (writes {} -> {})", w0, h.0.borrow().nw));
        }
        // the read view: bytes it returns are the medium's, whatever a cut does next
        if !frozen.dead {
            let mine = fs.resolve_path("/doc.txt").and_then(|id| {
                let size = fs.read_inode(id)?.size;
                fs.read_data(id, 0, size)
            });
            if let Ok(d) = mine {
                for (label, img) in h.0.borrow().cut_images(rng, 2) {
                    let seen = look(&img, &sc.old, &sc.new, &sc.other);
                    let said = matches!(seen, Seen::NoMount(_)) && match &fin { Fin::Unknown(u) => u.at_risk(), Fin::NotLanded(c) => c.contains("VolumeAtRisk"), _ => false };
                    let agrees = said || (seen == Seen::New && d == sc.new) || (seen == Seen::Old && d == sc.old);
                    if !agrees {
                        t.wrong(format!("{what}: read view of a {standing:?} instance returned {} bytes; the medium (cut '{label}') sees {seen:?}", d.len()));
                    }
                }
            }
        }
    }
    let Fin::Unknown(doubt) = &fin else {
        return fin;
    };
    // ---- every Unknown answer: its own doubt, resolved (a) at once (b) after a later commit (c) after a remount
    // (d) on a second instance over the same device (e) after the same bytes are saved again; each against the oracle.
    // (a) at once, on the instance, the device exactly as left (restore the frozen state first: the read view above flushed)
    *h.0.borrow_mut() = frozen.clone();
    let l = fs.resolve_doubt(doubt);
    count(&l, t);
    judge(&h.0.borrow(), sc, &l, rng, &format!("{what} resolve(a: at once)"), t);
    // (a2) the device healed, power kept
    h.0.borrow_mut().heal();
    if !frozen.dead {
        let l = fs.resolve_doubt(doubt);
        count(&l, t);
        judge(&h.0.borrow(), sc, &l, rng, &format!("{what} resolve(a2: healed)"), t);
        // (d) a second instance over the same powered device
        *h.0.borrow_mut() = frozen.clone();
        h.0.borrow_mut().heal();
        if let Ok(mut second) = UnaFS::mount(h.clone()) {
            let l = second.resolve_doubt(doubt);
            count(&l, t);
            judge(&h.0.borrow(), sc, &l, rng, &format!("{what} resolve(d: second instance)"), t);
        } else {
            t.note("second instance: mount failed");
        }
    }
    // (c) after a power cut and a remount, for every cut image
    for (label, img) in frozen.cut_images(rng, 2) {
        let truth = look(&img, &sc.old, &sc.new, &sc.other);
        let hc = H::new(Core::new(img.clone(), through, rmw));
        // straight through a device on the medium (the instance discarded, no new mount)
        let l = doubt.resolve(&mut hc.clone());
        count(&l, t);
        judge(&hc.0.borrow(), sc, &l, rng, &format!("{what} resolve(c0: cut '{label}', new device, no mount)"), t);
        let Ok(mut m) = UnaFS::mount(hc.clone()) else {
            t.note(&format!("remount failed after cut (truth {})", matches!(truth, Seen::NoMount(_))));
            continue;
        };
        m.set_versioning(sc.versioning);
        let l = m.resolve_doubt(doubt);
        count(&l, t);
        judge(&hc.0.borrow(), sc, &l, rng, &format!("{what} resolve(c: cut '{label}', remounted)"), t);
        // (b) after a successful later commit on the new instance
        let root = m.superblock().root_inode;
        if m.create_file(root, "later.txt".into()).is_ok() {
            let l = m.resolve_doubt(doubt);
            count(&l, t);
            judge(&hc.0.borrow(), sc, &l, rng, &format!("{what} resolve(b: cut '{label}', after a later commit)"), t);
        }
        drop(m);
        // (e) the same bytes saved again on a fresh mount of the cut image, same clock and a later clock
        for (tag, clock) in [("same clock", 1_790_000_000u64), ("clock+7s", 1_790_000_007)] {
            set_clock(clock);
            let he = H::new(Core::new(img.clone(), through, rmw));
            let Ok(mut m) = UnaFS::mount(he.clone()) else { continue };
            m.set_versioning(sc.versioning);
            let mut he2 = he.clone();
            let again = exec(sc, &mut m, &mut he2, &mut Vec::new());
            set_clock(1_790_000_000);
            if again != Fin::Landed {
                t.note(&format!("same-bytes-again did not land: {}", match again { Fin::NotLanded(c) => c, _ => "unknown".into() }));
                continue;
            }
            let l = m.resolve_doubt(doubt);
            count(&l, t);
            match &l {
                Landing::Landed => {
                    t.same_again_landed += 1;
                    if truth != Seen::New {
                        t.note(&format!("resolve(e {tag}): Landed for a commit that had NOT landed (truth before the second save: Old); the medium now holds identical bytes"));
                    }
                }
                Landing::Unknown(_) => t.same_again_unknown += 1,
                Landing::NotLanded => {}
            }
            // the medium now holds the new contents: NotLanded would be told for a saved file
            judge(&he.0.borrow(), sc, &l, rng, &format!("{what} resolve(e: cut '{label}', same bytes saved again, {tag})"), t);
        }
        // (f) different bytes saved instead, same size as the new contents
        {
            let hf = H::new(Core::new(img.clone(), through, rmw));
            if let Ok(mut m) = UnaFS::mount(hf.clone()) {
                m.set_versioning(sc.versioning);
                let mut diff = sc.new.clone();
                let last = diff.len() - 1;
                diff[last] ^= 0x55;
                if let Ok(id) = m.resolve_path("/doc.txt") {
                    if let Replaced::Landed(()) = m.replace_data(id, &diff, false) {
                        let l = m.resolve_doubt(doubt);
                        count(&l, t);
                        // truth now: neither old nor new
                        if !matches!(l, Landing::Unknown(_)) {
                            t.wrong(format!("{what} resolve(f: cut '{label}', OTHER bytes saved since): told {l:?}; the medium holds a third contents"));
                        }
                    }
                }
            }
        }
    }
    // (g) the wrong device: a pristine copy of the volume as it was before the save (a mirror / a restored backup)
    {
        let truth_all: Vec<Seen> = frozen.cut_images(rng, 0).iter().map(|(_, i)| look(i, &sc.old, &sc.new, &sc.other)).collect();
        let hw = H::new(Core::new(sc.img.clone(), through, rmw));
        let l = doubt.resolve(&mut hw.clone());
        if !matches!(l, Landing::Unknown(_)) {
            t.wrong_dev_certain += 1;
            t.wrong(format!("{what} resolve(g: through the volume as it was BEFORE the save): told {l:?}"));
            if matches!(l, Landing::NotLanded) && truth_all.iter().any(|s| *s == Seen::New) {
                t.wrong_dev_false += 1;
            }
        }
    }
    fin
}

/// The clean run: its answer, and how many writes, flushes and reads the op issues.
fn census(sc: &Scene, through: bool, rmw: bool) -> (u64, u64, u64, Vec<u64>) {
    set_clock(1_790_000_000);
    let h = H::new(Core::new(sc.img.clone(), through, rmw));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    fs.set_versioning(sc.versioning);
    h.0.borrow_mut().arm(Plan::default());
    let mut h2 = h.clone();
    let mut trace = Vec::new();
    let fin = exec(sc, &mut fs, &mut h2, &mut trace);
    assert_eq!(fin, Fin::Landed, "{}: the clean run", sc.name);
    let c = h.0.borrow();
    let img = c.cut_images(&mut Rng(1), 0);
    assert!(img.iter().all(|(_, i)| look(i, &sc.old, &sc.new, &sc.other) == Seen::New), "{}: the clean run is on the medium", sc.name);
    eprintln!("[r4 census] {} through={through} rmw={rmw}: writes={} flushes={} reads={} slot_writes={:?} trace={:?}", sc.name, c.nw, c.nf, c.nr, c.slot_writes, trace);
    (c.nw, c.nf, c.nr, c.slot_writes.clone())
}

fn report(name: &str, t: &Tally) {
    eprintln!("[r4] {name}: {}", t.line());
    for (k, n) in &t.notes {
        eprintln!("[r4]   note x{n}: {k}");
    }
    for l in t.false_answers.iter().take(40) {
        eprintln!("[r4]   FALSE: {l}");
    }
    for l in t.intact_eg.iter().take(2) {
        eprintln!("[r4]   AT-RISK-BUT-WHOLE e.g.: {l}");
    }
    for l in t.liveness.iter().take(4) {
        eprintln!("[r4]   LIVENESS: {l}");
    }
    if t.false_answers.len() > 40 {
        eprintln!("[r4]   ... {} more", t.false_answers.len() - 40);
    }
}

fn seed() -> u64 {
    std::env::var("R4_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0x5eed_0004_2026_1202)
}

/// Device shapes: (write-through, sector write as whole-block read-modify-write).
const SHAPES: [(bool, bool); 3] = [(false, false), (true, false), (false, true)];

/// INSIDE the contract: every write index x 7 write faults x 7 post behaviours, every flush index x 2 flush faults x 7
/// posts, every read index x a read error — per scene, per device shape.

// =================================================================== BENCH (SR10261): the drop is told, by count

/// UNAFSPERMIT (SR10262): with NO permit the full volume removes nothing: NotLanded(NoSpace), the old file, every
/// version kept, both counters unmoved.
#[test]
fn bench5_notlanded_without_a_permit_removes_nothing() {
    let sc = scenes().into_iter().find(|s| s.name == "full-versioned/data/auto").unwrap();
    let versions = |img: &[u8]| {
        let mut m = UnaFS::mount(MemDevice::from_bytes(img.to_vec())).unwrap();
        m.version_census().unwrap().versions
    };
    let before = versions(&sc.img);
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    fs.set_versioning(true);
    h.0.borrow_mut().arm(Plan::default());
    let id = fs.resolve_path("/doc.txt").unwrap();
    let st0 = fs.commit_stats();
    let ans = fin_of(fs.replace_data(id, &sc.new, false)).unwrap();
    let st1 = fs.commit_stats();
    let img = h.0.borrow().med.clone();
    let seen = look(&img, &sc.old, &sc.new, &sc.other);
    let after = versions(&img);
    eprintln!("[bench5 no permit] verb={ans:?}; fresh mount: contents {seen:?}, kept versions {before} -> {after}");
    assert!(matches!(&ans, Fin::NotLanded(c) if c.contains("NoSpace")) && seen == Seen::Old, "{ans:?} {seen:?}");
    assert_eq!(before, after, "nothing removed");
    assert_eq!((st1.versions_dropped, st1.versions_permitted, st1.slot_writes_issued), (st0.versions_dropped, st0.versions_permitted, st0.slot_writes_issued));
}

/// UNAFSPERMIT (SR10262): inside a permit listing every version, the drop lands and the save's own slot write fails:
/// NotLanded with the old file, and the answer's stats name what left the medium as PERMITTED (never as dropped).
#[test]
fn bench5_notlanded_after_a_permitted_drop_tells_the_count() {
    let sc = scenes().into_iter().find(|s| s.name == "full-versioned/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, true, false);
    let versions = |img: &[u8]| {
        let mut m = UnaFS::mount(MemDevice::from_bytes(img.to_vec())).unwrap();
        m.version_census().unwrap().versions
    };
    let before = versions(&sc.img);
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    fs.set_versioning(true);
    h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(*slots.last().unwrap(), WF::ErrNever)]), post: Some(Post::Healthy), ..Plan::default() });
    let st0 = fs.commit_stats();
    let mut h2 = h.clone();
    let ans = exec(&sc, &mut fs, &mut h2, &mut Vec::new());
    let st1 = fs.commit_stats();
    let img = h.0.borrow().med.clone();
    let seen = look(&img, &sc.old, &sc.new, &sc.other);
    let after = versions(&img);
    let permitted = st1.versions_permitted - st0.versions_permitted;
    eprintln!("[bench5 permit] slot writes {slots:?}: verb={ans:?}; fresh mount: contents {seen:?}, kept versions {before} -> {after}; permitted={permitted} last={:?}", fs.last_permitted());
    assert!(matches!(ans, Fin::NotLanded(_)) && seen == Seen::Old, "the save's own slot write failed and never landed: {ans:?} {seen:?}");
    assert!(permitted > 0, "the permitted drop landed, so the answer must tell it");
    assert_eq!(before - after, permitted, "the reported count is not what left the medium");
    assert_eq!(st1.versions_dropped, st0.versions_dropped, "a permitted removal is never counted as dropped");
    assert_eq!(fs.last_permitted().len() as u64, permitted);
}

// =================================================================== the reviewer's three killers (lines 1958-2123)
/// X8 (block 0's first read-back skipped): a v6 volume, the migration's block-0 write answers Err AFTER the new bytes
/// reached the medium. The read-back must find the new superblock and the migration must finish: a fresh mount reads a
/// v7 superblock, the new file, and the instance landed both commits.
#[test]
fn r5_x8_block0_write_that_errs_after_landing_finishes_the_migration() {
    let sc = scenes().into_iter().find(|s| s.name == "v6/data/auto").unwrap();
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    h.0.borrow_mut().arm(Plan::default());
    let id = fs.resolve_path("/doc.txt").unwrap();
    assert!(matches!(fs.replace_data(id, &sc.new, false), Replaced::Landed(())));
    let b0 = h.0.borrow().b0_writes.clone();
    assert_eq!(b0.len(), 1, "one block-0 write in the clean migration");
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(b0[0], WF::ErrNow)]), post: Some(Post::Healthy), ..Plan::default() });
    let id = fs.resolve_path("/doc.txt").unwrap();
    let ans = fin_of(fs.replace_data(id, &sc.new, false)).unwrap();
    let img = h.0.borrow().med.clone();
    let m = UnaFS::mount(MemDevice::from_bytes(img.clone())).unwrap();
    let (ver, b0w) = (m.superblock().version, h.0.borrow().b0_writes.len());
    eprintln!("[r5 x8] block-0 write Err after landing: verb={ans:?} commits={} block-0 writes issued={b0w} fresh mount superblock version={ver} file={:?}", fs.commit_stats().commits, look(&img, &sc.old, &sc.new, &sc.other));
    assert_eq!(ans, Fin::Landed);
    assert_eq!(ver, unafs::superblock::VERSION_PAGED_MAPS, "the new superblock landed and was read back: the migration must not be put back to v6");
    assert_eq!(b0w, 1, "no put-back write when the read-back shows the new bytes");
}

/// X10 and X11 together (the fault unwind at the failing call's exit; the fault drop at the next call's entry).
/// (a) a read error on a refcount-map leaf INSIDE a replace: the failing call itself must leave no fault behind, so the
///     next COMMIT (not a guarded op) on the healthy device lands (X10 leaves the fault for it).
/// (b) a read error on a refcount-map leaf OUTSIDE any transaction (fsck's dry run): the next replace must land at the
///     first try (X11 keeps the fault and refuses it once).
#[test]
fn r5_x10_x11_a_read_fault_belongs_to_the_call_that_met_it() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, nr, _) = census(&sc, true, false);
    // (a)
    let mut a_hits = 0;
    for j in 0..nr {
        let h = H::new(Core::new(sc.img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() });
        let first = match fs.resolve_path("/doc.txt") {
            Ok(id) => fs.replace_data(id, &sc.new, false),
            Err(_) => continue,
        };
        let Replaced::NotLanded { cause, unwound } = first else { continue };
        if !format!("{cause:?}").contains("refcount map leaf unreadable") {
            continue;
        }
        a_hits += 1;
        h.0.borrow_mut().heal();
        let root = fs.superblock().root_inode;
        fs.set_autocommit(false);
        fs.create_file(root, "after.txt".into()).expect("a staged create on the healthy device");
        fs.set_autocommit(true);
        let c = fs.commit_answer();
        eprintln!("[r5 x10] read {j}: replace NotLanded(leaf unreadable, unwound={unwound}); then a staged create and commit_answer on the healthy device: {:?}", c.as_ref().map_err(|e| format!("{:?} {:?}", e.cause, e.fate)));
        assert!(unwound, "the call that met the fault unwinds its own transaction");
        assert!(c.is_ok(), "the commit after a call that met a read fault must land on the healthy device");
    }
    assert!(a_hits > 0, "no read index produced a refcount-map leaf fault inside the replace");
    // (b)
    let mut b_hits = 0;
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut probe = UnaFS::mount(h.clone()).unwrap();
    h.0.borrow_mut().arm(Plan::default());
    let _ = probe.fsck(false);
    let n_fsck = h.0.borrow().nr;
    drop(probe);
    for j in 0..n_fsck {
        let h = H::new(Core::new(sc.img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() });
        let rep = fs.fsck(false);
        h.0.borrow_mut().heal();
        let id = match fs.resolve_path("/doc.txt") {
            Ok(id) => id,
            Err(_) => continue,
        };
        let r = fin_of(fs.replace_data(id, &sc.new, false)).unwrap();
        if r != Fin::Landed {
            eprintln!("[r5 x11] fsck(false) with a read error at read {j} (fsck answered ok={}), then the first replace on the healthy device: {r:?}", rep.is_ok());
            b_hits += 1;
        }
    }
    eprintln!("[r5 x11] fsck dry run: {n_fsck} read indexes; first replace afterwards NOT landed in {b_hits}");
    assert_eq!(b_hits, 0, "a read fault met outside any transaction must not refuse the next replace");
}

/// X12 (the fault unwinds a caller's staged transaction too): reach the kept-fault branch. A 160 MiB volume (40 refcount
/// leaves, the leaf cache cut to its minimum of 16 pages and cycled by a dry fsck) whose only low free blocks are the 8 a deleted file left; autocommit off; a staged create spends from them;
/// then a 64-block replace runs past them into a leaf not read yet, and that leaf's block is unreadable. The replace
/// must answer NotLanded with `unwound = false` and the caller's staged create must still be there; the caller's
/// commit then answers NotLanded; after that the instance, on the healthy device, works.
#[test]
fn r5_x12_a_read_fault_inside_a_callers_open_transaction() {
    set_clock(1_790_000_000);
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(40960), 0, unafs::superblock::VERSION).unwrap(); // 40 refcount leaves; the cache is cut to 16
    let root = fs.superblock().root_inode;
    let a = fs.create_file(root, "a.bin".into()).unwrap();
    fs.write_data(a, 0, &pattern(1, 8 * BLK)).unwrap();
    let fill = fs.create_file(root, "fill.bin".into()).unwrap();
    fs.write_data(fill, 0, &pattern(2, 1400 * BLK)).unwrap();
    let b = fs.create_file(root, "b.bin".into()).unwrap(); // in the second refcount leaf
    fs.write_data(b, 0, &pattern(3, 100 * BLK)).unwrap();
    let fill2 = fs.create_file(root, "fill2.bin".into()).unwrap();
    fs.write_data(fill2, 0, &vec![0x5Au8; 20000 * BLK]).unwrap();
    let d = fs.create_file(root, "doc.txt".into()).unwrap();
    let old = pattern(9, 4 * BLK);
    fs.write_data(d, 0, &old).unwrap();
    fs.unlink(root, "a.bin").unwrap();
    fs.unlink(root, "b.bin").unwrap();
    let img = fs.into_device().into_bytes();
    let new = pattern(5, 64 * BLK);
    // the blocks the open transaction reads on a healthy device, in order, and those read only by the replace
    let run = |bad: Option<u64>| {
        let h = H::new(Core::new(img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        let root = fs.superblock().root_inode;
        fs.set_map_cache_budget(16 * BLK); // the smallest leaf cache: 16 pages
        let _ = fs.fsck(false); // walks every leaf: the low leaves fall out of the cache
        h.0.borrow_mut().arm(Plan::default());
        fs.set_autocommit(false);
        fs.create_file(root, "pre.txt".into()).unwrap();
        let before: BTreeSet<u64> = h.0.borrow().read_log.iter().copied().collect();
        if let Some(b) = bad {
            h.0.borrow_mut().bad_blocks.insert(b);
        }
        let id = fs.resolve_path("/doc.txt");
        let r = id.map(|id| fs.replace_data(id, &new, false));
        let during: Vec<u64> = h.0.borrow().read_log.iter().copied().filter(|b| !before.contains(b)).collect();
        (fs, h, r, during)
    };
    let (fs0, h0, r, during) = run(None);
    eprintln!("[r5 x12] clean run: every block read from the mount on: {:?}; read only by the replace: {during:?}; free blocks now {}", h0.0.borrow().read_log, fs0.free_blocks());
    drop(fs0);
    assert!(matches!(r, Ok(Replaced::Staged(()))), "the clean open transaction stages the replace");
    let cands: BTreeSet<u64> = during.into_iter().collect();
    let mut reached = 0;
    for &b in &cands {
        let (mut fs, h, r, _) = run(Some(b));
        eprintln!("[r5 x12] block {b} unreadable: the replace answers {:?}, staged kept={}", r.as_ref().map(|x| match x { Replaced::NotLanded { cause, unwound } => format!("NotLanded({cause:?}, unwound={unwound})"), Replaced::Staged(()) => "Staged".to_string(), _ => "other".to_string() }), fs.has_staged());
        let Ok(Replaced::NotLanded { cause, unwound }) = r else { continue };
        if !format!("{cause:?}").contains("refcount map leaf unreadable") {
            continue;
        }
        reached += 1;
        let staged = fs.has_staged();
        fs.set_autocommit(true);
        let c = fs.commit_answer();
        let fate = c.as_ref().map_err(|e| format!("{:?} / {:?}", e.cause, matches!(e.fate, CommitFate::NotLanded)));
        h.0.borrow_mut().bad_blocks.clear();
        let id = fs.resolve_path("/doc.txt").unwrap();
        let again = fin_of(fs.replace_data(id, &new, false)).unwrap();
        eprintln!("[r5 x12] refcount leaf block {b} unreadable inside the caller's open transaction: replace NotLanded(unwound={unwound}), staged work kept={staged}, the caller's commit={fate:?}, standing={:?}; then on the healthy device a replace: {again:?}", fs.standing());
        assert!(!unwound && staged, "a read fault must not discard the caller's staged transaction (unwound={unwound}, staged={staged})");
        assert!(matches!(c, Err(CommitError { fate: CommitFate::NotLanded, .. })), "the caller's commit refuses on the recorded fault");
        assert_eq!(again, Fin::Landed, "after the refused commit the instance works on the healthy device");
    }
    eprintln!("[r5 x12] {} candidate blocks, the kept-fault branch reached {reached} time(s)", cands.len());
    assert!(reached > 0, "no candidate block reached the kept-fault branch");
}

// =================================================================== REVIEW 5: the other block-0 rewrites (grow, key slot)

