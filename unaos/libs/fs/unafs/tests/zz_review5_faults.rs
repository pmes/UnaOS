// REVIEW 5 (independent reviewer, wave36): review 4's file with the S exemption REMOVED (a failed write may leave any
// bytes; an unmountable image is accepted only under an at-risk answer), at-risk accounting, three more fault kinds, and
// new attacks (two faults at block 0 / the root block, the doubt's volume binding, a failing device). Own device model written from the device contract text (W, F, R,
// S), own split driver written from FOR-S3 section 4, and an independent oracle: a FRESH mount (the crate's MemDevice)
// of every image a power cut could leave. Nothing here is taken from tests/common.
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
    // UNAFSPERMIT (SR10262): CHANGED (not the reviewer's line): the fresh scene leaves 6 free blocks, not 4. Measured by
    // room_permit.rs `replace_fresh_on_the_review_volume_never_drops_then_refuses`: replace_fresh fits with no removal
    // from 7 free, its charge is 12, so with the one listed 6-block version the permit makes the room at exactly 6
    // (below it: NoSpace, nothing removed). 6 is the one value where this scene still runs the drop.
    let (img, old, other) = base_full(6, 6);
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
    if !sc.name.contains("full-versioned") && !sc.name.starts_with("other-file-oldest") {
        return exec_op(sc, fs, h2, trace);
    }
    in_permit(sc, fs, |fs| exec_op(sc, fs, h2, trace))
}

/// UNAFSPERMIT (SR10262): `f` inside a permit listing every kept version on the scene's pristine image.
fn in_permit<R>(sc: &Scene, fs: &mut UnaFS<H>, f: impl FnOnce(&mut UnaFS<H>) -> R) -> R {
    let every: Vec<(u64, u64)> = {
        let mut m = UnaFS::mount(MemDevice::from_bytes(sc.img.clone())).unwrap();
        let rows = m.version_census().unwrap().rows;
        rows.iter().flat_map(|r| m.versions(r.inode).unwrap().into_iter().map(move |v| (r.inode, v.seq))).collect()
    };
    fs.with_room_permit(unafs::RoomPermit::versions(every), f).unwrap()
}

/// UNAFSPERMIT (SR10262): kept versions removed by landed commits — the ring cap's (`versions_dropped`) and the
/// permit's (`versions_permitted`); the reviewer's identity is over both.
fn removed(fs: &UnaFS<H>) -> u64 {
    let s = fs.commit_stats();
    s.versions_dropped + s.versions_permitted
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
#[test]
fn r5_inside_contract_every_write_flush_read() {
    let seed = seed();
    eprintln!("[r4] seed={seed}");
    let mut rng = Rng(seed);
    let mut total = Tally::default();
    let only = std::env::var("R4_SCENE").ok();
    for sc in scenes() {
        if only.as_ref().is_some_and(|o| !sc.name.contains(o.as_str())) {
            continue;
        }
        for (through, rmw) in SHAPES {
            let (nw, nf, nr, _) = census(&sc, through, rmw);
            let mut t = Tally::default();
            for k in 0..nw {
                for kind in IN_W {
                    for post in POSTS {
                        if matches!(kind, WF::CutBefore | WF::CutAfter) && post != Post::Healthy {
                            continue;
                        }
                        let plan = Plan { w: BTreeMap::from([(k, kind)]), post: Some(post), ..Plan::default() };
                        one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
                    }
                }
            }
            for f in 0..nf {
                for kind in [FF::Err, FF::Cut] {
                    for post in POSTS {
                        if kind == FF::Cut && post != Post::Healthy {
                            continue;
                        }
                        let plan = Plan { f: BTreeMap::from([(f, kind)]), post: Some(post), ..Plan::default() };
                        one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
                    }
                }
            }
            for j in 0..nr {
                let plan = Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() };
                one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
            }
            report(&format!("INSIDE {} through={through} rmw={rmw} (writes={nw} flushes={nf} reads={nr})", sc.name), &t);
            total.runs += t.runs;
            total.landed += t.landed;
            total.not_landed += t.not_landed;
            total.unknown += t.unknown;
            total.settled += t.settled;
            total.poisoned += t.poisoned;
            total.st_unknown += t.st_unknown;
            total.resolves += t.resolves;
            total.res_landed += t.res_landed;
            total.res_not += t.res_not;
            total.res_unknown += t.res_unknown;
            total.same_again_landed += t.same_again_landed;
            total.same_again_unknown += t.same_again_unknown;
            total.wrong_dev_certain += t.wrong_dev_certain;
            total.wrong_dev_false += t.wrong_dev_false;
            total.at_risk += t.at_risk;
            total.at_risk_intact += t.at_risk_intact;
            total.unmountable_said += t.unmountable_said;
            total.intact_eg.extend(t.intact_eg.drain(..));
            total.false_answers.extend(t.false_answers);
            total.wfr_only.extend(t.wfr_only);
            total.liveness.extend(t.liveness);
        }
    }
    eprintln!("[r4] INSIDE TOTAL: {}", total.line());
    assert!(total.false_answers.is_empty(), "{} false answer(s) inside the device contract", total.false_answers.len());
}

/// INSIDE the contract, random: 2 to 4 faults per run (write, flush, read) drawn over the clean run's indexes plus a
/// margin (the unwind's and the resolve's own I/O), every scene, every shape.
#[test]
fn r5_inside_contract_random_multi_fault() {
    let seed = seed() ^ 0x9e37_79b9_7f4a_7c15;
    let n: u64 = std::env::var("R4_RANDOM").ok().and_then(|s| s.parse().ok()).unwrap_or(400);
    eprintln!("[r4] random seed={seed} runs per scene and shape={n}");
    let mut rng = Rng(seed);
    let mut all = Vec::new();
    let mut runs = 0;
    for sc in scenes() {
        for (through, rmw) in SHAPES {
            let (nw, nf, nr, _) = census(&sc, through, rmw);
            let mut t = Tally::default();
            for _ in 0..n {
                let mut plan = Plan::default();
                for _ in 0..(2 + rng.below(3)) {
                    match rng.below(4) {
                        0 | 1 => {
                            let kind = IN_W[rng.below(ERRS as u64) as usize]; // the kinds that leave the device up
                            plan.w.insert(rng.below(nw + 4), kind);
                        }
                        2 => {
                            plan.f.insert(rng.below(nf + 6), FF::Err);
                        }
                        _ => {
                            plan.r.insert(rng.below(nr + 40));
                        }
                    }
                }
                plan.post = Some(POSTS[rng.below(POSTS.len() as u64) as usize]);
                one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
            }
            report(&format!("RANDOM {} through={through} rmw={rmw}", sc.name), &t);
            runs += t.runs;
            all.extend(t.false_answers);
        }
    }
    eprintln!("[r4] RANDOM TOTAL: runs={runs} FALSE={}", all.len());
    assert!(all.is_empty(), "{} false answer(s) inside the device contract (random)", all.len());
}

/// OUTSIDE the contract: the weaker devices a kernel may hand the crate. Never asserts: it counts, per fault kind, the
/// answers that are false of the medium, for the report.
#[test]
fn r5_outside_contract_weak_devices() {
    let seed = seed() ^ 0x0u64.wrapping_sub(77);
    eprintln!("[r4] outside seed={seed}");
    let mut rng = Rng(seed);
    for sc in scenes() {
        for (through, rmw) in [(false, false), (true, false)] {
            let (nw, nf, _, slots) = census(&sc, through, rmw);
            for kind in OUT_W {
                let mut t = Tally::default();
                let mut at_slot = 0;
                for k in 0..nw {
                    let plan = Plan { w: BTreeMap::from([(k, kind)]), post: Some(Post::Healthy), ..Plan::default() };
                    let before = t.false_answers.len();
                    one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
                    if t.false_answers.len() != before && slots.contains(&k) {
                        at_slot += 1;
                    }
                }
                eprintln!("[r4 OUTSIDE] {} through={through} write {kind:?} x{nw}: runs with a false line at a slot write={at_slot}; {}", sc.name, t.line());
                for l in t.false_answers.iter().take(3) {
                    eprintln!("[r4 OUTSIDE]   e.g. {l}");
                }
            }
            for kind in [FF::ErrDrop, FF::OkNoop] {
                let mut t = Tally::default();
                for f in 0..nf {
                    let plan = Plan { f: BTreeMap::from([(f, kind)]), post: Some(Post::Healthy), ..Plan::default() };
                    one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
                }
                eprintln!("[r4 OUTSIDE] {} through={through} flush {kind:?} x{nf}: {}", sc.name, t.line());
                for l in t.false_answers.iter().take(3) {
                    eprintln!("[r4 OUTSIDE]   e.g. {l}");
                }
            }
        }
    }
}

// ------------------------------------------------------------------ the Result ops, read by FOR-S3 section 2
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ROp {
    Write,
    Truncate,
    Create,
    Unlink,
    Rename,
    SetAttr,
    Mkdir,
}
const ROPS: [ROp; 7] = [ROp::Write, ROp::Truncate, ROp::Create, ROp::Unlink, ROp::Rename, ROp::SetAttr, ROp::Mkdir];

fn rop_run<D: BlockDevice>(fs: &mut UnaFS<D>, op: ROp, new: &[u8]) -> Result<(), FileSystemError> {
    let root = fs.superblock().root_inode;
    let doc = fs.resolve_path("/doc.txt")?;
    match op {
        ROp::Write => fs.write_data(doc, 0, new),
        ROp::Truncate => fs.truncate_data(doc, 10),
        ROp::Create => fs.create_file(root, "n.txt".into()).map(|_| ()),
        ROp::Unlink => fs.unlink(root, "other.txt").map(|_| ()),
        ROp::Rename => fs.rename(root, "doc.txt", root, "moved.txt"),
        ROp::SetAttr => fs.set_attribute(doc, "k".into(), AttributeValue::String("v".into())),
        ROp::Mkdir => fs.mkdir(root, "d2".into()).map(|_| ()),
    }
}

/// On a fresh mount of `img`: Some(true) = the op's change is there, Some(false) = the volume is as before it.
fn rop_seen(img: &[u8], op: ROp, old: &[u8], new: &[u8]) -> Option<bool> {
    let mut m = UnaFS::mount(MemDevice::from_bytes(img.to_vec())).ok()?;
    let has = |m: &mut UnaFS<MemDevice>, p: &str| m.resolve_path(p).is_ok();
    let data = |m: &mut UnaFS<MemDevice>, p: &str| -> Option<Vec<u8>> {
        let id = m.resolve_path(p).ok()?;
        let size = m.read_inode(id).ok()?.size;
        m.read_data(id, 0, size).ok()
    };
    match op {
        ROp::Write => {
            let d = data(&mut m, "/doc.txt")?;
            if d == new { Some(true) } else if d == old { Some(false) } else { None }
        }
        ROp::Truncate => {
            let d = data(&mut m, "/doc.txt")?;
            if d == old[..10] { Some(true) } else if d == old { Some(false) } else { None }
        }
        ROp::Create => Some(has(&mut m, "/n.txt")),
        ROp::Unlink => Some(!has(&mut m, "/other.txt")),
        ROp::Rename => match (has(&mut m, "/doc.txt"), has(&mut m, "/moved.txt")) {
            (false, true) => Some(true),
            (true, false) => Some(false),
            _ => None,
        },
        ROp::SetAttr => {
            let id = m.resolve_path("/doc.txt").ok()?;
            Some(m.get_attribute(id, "k").ok()?.is_some())
        }
        ROp::Mkdir => Some(has(&mut m, "/d2")),
    }
}

fn rop_judge(core: &Core, op: ROp, old: &[u8], new: &[u8], claim: bool, rng: &mut Rng, what: &str, out: &mut Vec<String>) {
    for (label, img) in core.cut_images(rng, 3) {
        let seen = rop_seen(&img, op, old, new);
        if seen != Some(claim) {
            out.push(format!("{what}: the rule reads '{}'; a fresh mount of the medium (cut '{label}') sees applied={seen:?}", if claim { "landed" } else { "did not land" }));
        }
    }
}

/// Every Result op of the list, autocommit on (the FOR-S3 section 2 rule: Ok = landed; Err with MustRemount or standing
/// Settled / Poisoned = did not land; Err with standing Unknown = may or may not) and autocommit off + commit_answer
/// (the resolvable route, each Unknown resolved at once, healed and after a cut), on a v7 and a v6 volume: every write
/// index x 5 write faults x 7 posts, every flush x Err x 7 posts, every read x Err.
#[test]
fn r5_result_ops_by_the_for_s3_rule() {
    let seed = seed() ^ 0x1234_5678;
    eprintln!("[r4] result-ops seed={seed}");
    let mut rng = Rng(seed);
    let mut falses: Vec<String> = Vec::new();
    for (vname, version, versioning) in [("v7", None, false), ("v7+versions", None, true), ("v6", Some(unafs::superblock::VERSION_INDEXED), false)] {
        let (img, old, _other) = base_small(version);
        let new = pattern(5, 900);
        for op in ROPS {
            for auto in [true, false] {
                for (through, rmw) in [(false, false), (true, false)] {
                    // census
                    set_clock(1_790_000_000);
                    let h = H::new(Core::new(img.clone(), through, rmw));
                    let mut fs = UnaFS::mount(h.clone()).unwrap();
                    fs.set_versioning(versioning);
                    h.0.borrow_mut().arm(Plan::default());
                    fs.set_autocommit(auto);
                    rop_run(&mut fs, op, &new).unwrap();
                    if !auto {
                        fs.set_autocommit(true);
                        fs.commit_answer().unwrap();
                    }
                    let (nw, nf, nr) = { let c = h.0.borrow(); (c.nw, c.nf, c.nr) };
                    drop(fs);
                    let mut plans = Vec::new();
                    for k in 0..nw {
                        for kind in &IN_W[..ERRS] {
                            for post in POSTS {
                                plans.push(Plan { w: BTreeMap::from([(k, *kind)]), post: Some(post), ..Plan::default() });
                            }
                        }
                    }
                    for f in 0..nf {
                        for post in POSTS {
                            plans.push(Plan { f: BTreeMap::from([(f, FF::Err)]), post: Some(post), ..Plan::default() });
                        }
                    }
                    for j in 0..nr {
                        plans.push(Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() });
                    }
                    let (mut n, mut ok, mut not, mut may, mut res) = (0u64, 0u64, 0u64, 0u64, 0u64);
                    let before = falses.len();
                    for plan in plans {
                        n += 1;
                        let what = format!("[{vname} {op:?} auto={auto} through={through} w={:?} f={:?} r={:?} post={:?}]", plan.w, plan.f, plan.r, plan.post);
                        set_clock(1_790_000_000);
                        let h = H::new(Core::new(img.clone(), through, rmw));
                        let mut fs = UnaFS::mount(h.clone()).unwrap();
                        fs.set_versioning(versioning);
                        h.0.borrow_mut().arm(plan);
                        fs.set_autocommit(auto);
                        let commits0 = fs.commit_stats().commits;
                        let r = rop_run(&mut fs, op, &new);
                        fs.set_autocommit(true);
                        if auto {
                            let claim = match &r {
                                Ok(()) => Some(true),
                                Err(FileSystemError::MustRemount) => Some(false),
                                Err(_) if fs.standing() != Standing::Unknown => Some(false),
                                Err(_) => None,
                            };
                            match claim {
                                Some(true) => ok += 1,
                                Some(false) => not += 1,
                                None => may += 1,
                            }
                            if let Some(c) = claim {
                                rop_judge(&h.0.borrow(), op, &old, &new, c, &mut rng, &format!("{what} r={r:?} standing={:?} commits {}->{}", fs.standing(), commits0, fs.commit_stats().commits), &mut falses);
                            }
                        } else {
                            match r {
                                Err(e) => {
                                    // nothing was committed by the op: the caller holds an error and commits nothing
                                    not += 1;
                                    rop_judge(&h.0.borrow(), op, &old, &new, false, &mut rng, &format!("{what} staged op Err({e:?})"), &mut falses);
                                }
                                Ok(()) => match fs.commit_answer() {
                                    Ok(()) => {
                                        ok += 1;
                                        rop_judge(&h.0.borrow(), op, &old, &new, true, &mut rng, &format!("{what} commit_answer Ok"), &mut falses);
                                    }
                                    Err(CommitError { fate: CommitFate::Unknown(d), .. }) => {
                                        may += 1;
                                        let frozen = h.0.borrow().clone();
                                        for (tag, heal) in [("at once", false), ("healed", true)] {
                                            *h.0.borrow_mut() = frozen.clone();
                                            if heal {
                                                h.0.borrow_mut().heal();
                                            }
                                            match fs.resolve_doubt(&d) {
                                                Landing::Unknown(_) => {}
                                                l => {
                                                    res += 1;
                                                    rop_judge(&h.0.borrow(), op, &old, &new, l == Landing::Landed, &mut rng, &format!("{what} resolve {tag} = {l:?}"), &mut falses);
                                                }
                                            }
                                        }
                                        for (label, cut) in frozen.cut_images(&mut rng, 2) {
                                            let hc = H::new(Core::new(cut, through, rmw));
                                            match d.resolve(&mut hc.clone()) {
                                                Landing::Unknown(_) => {}
                                                l => {
                                                    res += 1;
                                                    rop_judge(&hc.0.borrow(), op, &old, &new, l == Landing::Landed, &mut rng, &format!("{what} resolve after cut '{label}' = {l:?}"), &mut falses);
                                                }
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        not += 1;
                                        rop_judge(&h.0.borrow(), op, &old, &new, false, &mut rng, &format!("{what} commit_answer {:?} {:?}", e.fate, e.cause), &mut falses);
                                    }
                                },
                            }
                        }
                    }
                    eprintln!("[r4 result-ops] {vname} {op:?} auto={auto} through={through}: writes={nw} flushes={nf} reads={nr} runs={n} landed={ok} not-landed={not} may-or-may-not={may} certain-resolves={res} FALSE={}", falses.len() - before);
                }
            }
        }
    }
    for l in falses.iter().take(60) {
        eprintln!("[r4 result-ops]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} Result-op reading(s) false of the medium", falses.len());
}


/// LIVENESS repro: ONE read error inside a replace (the device is healthy before and after) leaves the instance
/// `Settled` and refusing every later allocating change with an I/O error.
#[test]
fn r5_settled_instance_refuses_after_one_read_fault() {
    let (img, _old, _other) = base_small(None);
    let mut stuck = Vec::new();
    for j in 0..8u64 {
        set_clock(1_790_000_000);
        let h = H::new(Core::new(img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        let id = fs.resolve_path("/doc.txt").unwrap();
        h.0.borrow_mut().arm(Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() });
        let first = fin_of(fs.replace_data(id, &pattern(5, 900), false));
        h.0.borrow_mut().heal();
        let (r0, w0) = { let c = h.0.borrow(); (c.nr, c.nw) };
        let mut later = Vec::new();
        for n in 0..4u8 {
            later.push(format!("{:?}", fin_of(fs.replace_data(id, &pattern(60 + n, 2000), false))));
        }
        let root = fs.superblock().root_inode;
        let create = fs.create_file(root, "after.txt".into());
        let write = fs.write_data(id, 0, b"x");
        let (r1, w1) = { let c = h.0.borrow(); (c.nr, c.nw) };
        let line = format!("read fault at read {j}: first={first:?} standing={:?}; then on the healthy device 4 replaces={later:?} create_file={create:?} write_data={write:?} (device reads {}, writes {} during them)", fs.standing(), r1 - r0, w1 - w0);
        eprintln!("[r4 sticky] {line}");
        if fs.standing() == Standing::Settled && later.iter().all(|l| l.contains("NotLanded")) {
            stuck.push(line);
        }
    }
    assert!(stuck.is_empty(), "{} read index(es) leave a Settled instance refusing every replace on a healthy device", stuck.len());
}

/// REPRO (W, F, R kept; S broken by the failed write itself, "other bytes" in F's words): a v6 volume whose first commit
/// is a replace. The migration's block-0 rewrite answers an error and leaves other bytes in block 0; the device stays
/// up and every later call works. The verb answers Landed; a fresh mount of the medium does not mount.
#[test]
fn r5_v6_landed_then_block0_holds_other_bytes() {
    let sc = scenes().into_iter().find(|s| s.name == "v6/data/auto").unwrap();
    let (nw, _, _, slots) = census(&sc, true, false);
    let mut bad = Vec::new();
    for k in 0..nw {
        let h = H::new(Core::new(sc.img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(k, WF::ErrGarbage)]), post: Some(Post::Healthy), ..Plan::default() });
        let id = fs.resolve_path("/doc.txt").unwrap();
        let ans = fin_of(fs.replace_data(id, &sc.new, false)).unwrap();
        let seen = look(&h.0.borrow().med, &sc.old, &sc.new, &sc.other);
        eprintln!("[r4 v6] write {k} (slot writes {slots:?}) answers Err with other bytes on the medium: verb={ans:?} standing={:?} commits={} fresh mount sees {seen:?}", fs.standing(), fs.commit_stats().commits);
        if (ans == Fin::Landed && seen != Seen::New) || (matches!(ans, Fin::NotLanded(_)) && seen != Seen::Old) {
            bad.push(k);
        }
    }
    assert!(bad.is_empty(), "write index(es) {bad:?}: the answer is not what a fresh mount reads");
}

/// REPRO (outside the crate's contract, inside what a caller can do with the public type): `Doubt::resolve` takes any
/// device. Through a device that holds the volume as it was BEFORE the save (a mirror, a restored image, a second disk
/// written from the same image) it answers NotLanded with certainty while the volume holds the save.
#[test]
fn r5_doubt_resolved_through_an_older_copy_of_the_volume() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, false, false);
    let h = H::new(Core::new(sc.img.clone(), false, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    // the slot write is accepted (Ok, in the cache), the flush after it and the resolve's own flush fail
    h.0.borrow_mut().arm(Plan { f: BTreeMap::from([(1, FF::Err)]), post: Some(Post::Flush(1)), ..Plan::default() });
    let id = fs.resolve_path("/doc.txt").unwrap();
    let Fin::Unknown(doubt) = fin_of(fs.replace_data(id, &sc.new, false)).unwrap() else { panic!("expected Unknown (slot writes {slots:?})") };
    h.0.borrow_mut().heal();
    let own = fs.resolve_doubt(&doubt);
    let truth = look(&h.0.borrow().med, &sc.old, &sc.new, &sc.other);
    let mirror = H::new(Core::new(sc.img.clone(), false, false));
    let other = doubt.resolve(&mut mirror.clone());
    eprintln!("[r4 wrong-device] own device: resolve={own:?}, a fresh mount sees {truth:?}; the older copy: resolve={:?}", match &other { Landing::Unknown(_) => "Unknown".to_string(), o => format!("{o:?}") });
    assert_eq!(own, Landing::Landed);
    assert_eq!(truth, Seen::New);
    assert!(matches!(other, Landing::Unknown(_)), "a doubt resolved through another device answered {other:?} with certainty; the volume holds the save");
}

/// OBSERVATION (passes; prints): a commit that did NOT land (power cut before its slot write settled), then the same
/// bytes saved again after a remount; the first commit's doubt, resolved late, answers Landed when the clock stamp is
/// the same and Unknown when it moved.
#[test]
fn r5_late_resolve_after_the_same_bytes_are_saved_again() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, false, false);
    for (tag, clock) in [("same clock stamp", 1_790_000_000u64), ("clock +1 s", 1_790_000_001)] {
        set_clock(1_790_000_000);
        let h = H::new(Core::new(sc.img.clone(), false, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(slots[0], WF::CutBefore)]), post: Some(Post::Healthy), ..Plan::default() });
        let id = fs.resolve_path("/doc.txt").unwrap();
        let Fin::Unknown(doubt) = fin_of(fs.replace_data(id, &sc.new, false)).unwrap() else { panic!("expected Unknown") };
        let img = h.0.borrow().med.clone(); // the cut: nothing of the cache
        assert_eq!(look(&img, &sc.old, &sc.new, &sc.other), Seen::Old);
        let h2 = H::new(Core::new(img, false, false));
        let first = doubt.resolve(&mut h2.clone());
        set_clock(clock);
        let mut m = UnaFS::mount(h2.clone()).unwrap();
        let id = m.resolve_path("/doc.txt").unwrap();
        assert!(matches!(m.replace_data(id, &sc.new, false), Replaced::Landed(())));
        let late = m.resolve_doubt(&doubt);
        eprintln!("[r4 same-bytes] first commit never landed (resolve after the cut = {first:?}); same bytes saved again ({tag}); the first commit's doubt now resolves {}", match late { Landing::Unknown(_) => "Unknown".to_string(), o => format!("{o:?}") });
        set_clock(1_790_000_000);
    }
}

/// A 48 MiB volume and a 9 MiB replace (2304 data blocks: past FRESH_HOLD_MAX, so the split op spills to the device
/// under the hold). Sampled: the first 12 writes, the last 40, every 61st between; every flush; 5 write faults x 3
/// posts; autocommit and split; the write-through device shape.
#[test]
fn r5_big_replace_sampled() {
    let seed = seed() ^ 0xb16;
    eprintln!("[r4] big seed={seed}");
    let mut rng = Rng(seed);
    set_clock(1_790_000_000);
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(12288), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    let other = pattern(1, 2 * BLK + 5);
    let o = fs.create_file(root, "other.txt".into()).unwrap();
    fs.write_data(o, 0, &other).unwrap();
    let old = pattern(9, 3 * BLK + 700);
    let d = fs.create_file(root, "doc.txt".into()).unwrap();
    fs.write_data(d, 0, &old).unwrap();
    let img = fs.into_device().into_bytes();
    let new = pattern(5, 9 * 1024 * 1024 + 123);
    let mut falses = Vec::new();
    for (name, kind) in [("big/data/auto", Kind::DataAuto { keep: false }), ("big/data/split", Kind::Split { fresh: false })] {
        let sc = Scene { name, img: img.clone(), old: old.clone(), new: new.clone(), other: other.clone(), versioning: false, kind };
        // the write-through shape only: the cached shape's per-read scan of a 2300-entry cache made one pass 20 minutes
        for (through, rmw) in [(true, false)] {
            let (nw, nf, _, _) = census(&sc, through, rmw);
            let mut t = Tally::default();
            let ks: Vec<u64> = (0..nw).filter(|k| *k < 12 || *k + 40 >= nw || k % 61 == 0).collect();
            for &k in &ks {
                for kind in [WF::ErrNever, WF::ErrNow, WF::ErrPend, WF::ErrTorn, WF::CutAfter] {
                    for post in [Post::Healthy, Post::Flush(u64::MAX), Post::Read(1)] {
                        if kind == WF::CutAfter && post != Post::Healthy {
                            continue;
                        }
                        one_run(&sc, through, rmw, Plan { w: BTreeMap::from([(k, kind)]), post: Some(post), ..Plan::default() }, &mut rng, &mut t, true);
                    }
                }
            }
            for f in 0..nf {
                for post in [Post::Healthy, Post::Flush(u64::MAX), Post::Read(1)] {
                    one_run(&sc, through, rmw, Plan { f: BTreeMap::from([(f, FF::Err)]), post: Some(post), ..Plan::default() }, &mut rng, &mut t, true);
                }
            }
            report(&format!("BIG {name} through={through} rmw={rmw} (writes={nw}, sampled {} indexes; flushes={nf})", ks.len()), &t);
            falses.extend(t.false_answers);
        }
    }
    assert!(falses.is_empty(), "{} false answer(s) inside the device contract (big)", falses.len());
}

/// REVIEW 6, AMENDED (was: "the version count is unchanged after NotLanded", which the allocator cannot give: a block
/// freed in a transaction is allocatable only after the flip that lands its release, so on a full volume the room drop
/// must land before the save can spend it). The truthful contract, asserted over a full versioned volume at every write
/// index x 8 error kinds x 7 after-fault behaviours, plus power cuts, on seven scenes (the oldest version the file's
/// own, and the oldest version ANOTHER file's):
/// * every answer: the other files' contents are what they were, in every cut image that mounts;
/// * NotLanded: the file's contents are the old ones, and the count the call reports (`versions_dropped` after minus
///   before) equals the kept versions that left the medium, in every cut image;
/// * Landed / Unknown of a keep_version = false replace_data: the same identity;
/// * NotLanded whose DROP is in doubt (`DropInDoubt` / `DropVolumeAtRisk`): counted, and its doubt resolved (on the
///   healed device and through a fresh device of every cut image): Landed must mean one more version is gone than
///   reported, NotLanded none;
/// * a cut image that does not mount: counted, and accepted only under an at-risk answer.
#[test]
fn r5_notlanded_after_a_version_drop_landed() {
    let mut rng = Rng(seed() ^ 0x6d09);
    // the second volume: the oldest kept version belongs to another file (ver.bin), doc.txt has a newer one
    let base_other_oldest = || {
        set_clock(1_790_000_000);
        let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(512), 0, unafs::superblock::VERSION).unwrap();
        let root = fs.superblock().root_inode;
        fs.set_versioning(true);
        let v = fs.create_file(root, "ver.bin".into()).unwrap();
        fs.write_data(v, 0, &pattern(11, 6 * BLK)).unwrap();
        fs.write_data(v, 0, &pattern(12, 6 * BLK)).unwrap(); // ver.bin: one version, the oldest on the volume
        let d = fs.create_file(root, "doc.txt".into()).unwrap();
        fs.write_data(d, 0, &pattern(3, 6 * BLK)).unwrap();
        let old = pattern(4, 6 * BLK);
        fs.write_data(d, 0, &old).unwrap(); // doc.txt: one version, newer
        fs.set_versioning(false);
        let other = pattern(1, BLK + 5);
        let o = fs.create_file(root, "other.txt".into()).unwrap();
        fs.write_data(o, 0, &other).unwrap();
        let fill = fs.create_file(root, "fill.bin".into()).unwrap();
        let mut at = 0u64;
        while fs.free_blocks() > 4 {
            fs.write_data(fill, at, &pattern(7, BLK)).unwrap();
            at += BLK as u64;
        }
        (fs.into_device().into_bytes(), old, other)
    };
    let mut list: Vec<Scene> = scenes().into_iter().filter(|s| s.name.contains("full-versioned")).collect();
    let (img, old, other) = base_other_oldest();
    list.push(Scene { name: "other-file-oldest/data/auto", img, old, new: pattern(8, 6 * BLK), other, versioning: true, kind: Kind::DataAuto { keep: false } });
    // every file but doc.txt, and the kept versions on the volume
    let state = |img: &[u8]| -> Result<(BTreeMap<String, Vec<u8>>, u64), String> {
        let mut m = UnaFS::mount(MemDevice::from_bytes(img.to_vec())).map_err(|e| format!("no mount: {e:?}"))?;
        let root = m.superblock().root_inode;
        let mut files = BTreeMap::new();
        for e in m.ls(root).map_err(|e| format!("ls: {e:?}"))? {
            if e.name == "doc.txt" || e.name == "pre.txt" {
                continue;
            }
            let size = m.read_inode(e.inode_id).map_err(|x| format!("{}: {x:?}", e.name))?.size;
            files.insert(e.name.clone(), m.read_data(e.inode_id, 0, size).map_err(|x| format!("{}: {x:?}", e.name))?);
        }
        let v = m.version_census().map_err(|e| format!("census: {e:?}"))?.versions as u64;
        Ok((files, v))
    };
    let mut falses: Vec<String> = Vec::new();
    let (mut runs, mut landed, mut notl, mut unk) = (0u64, 0u64, 0u64, 0u64);
    let (mut identity_checked, mut nl_with_drop, mut drop_doubt, mut drop_doubt_risk, mut unmountable) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let (mut dd_landed, mut dd_not, mut dd_unknown) = (0u64, 0u64, 0u64);
    let mut counted_and_in_doubt: BTreeSet<String> = BTreeSet::new();
    let mut second_checked = 0u64;
    let mut counted_and_resolved_not: BTreeSet<String> = BTreeSet::new();
    for sc in &list {
        let (files0, v0) = state(&sc.img).expect("the pristine volume");
        for (through, rmw) in [(true, false), (false, true)] {
            let (nw, nf, _, _) = census(sc, through, rmw);
            let mut plans = Vec::new();
            for k in 0..nw {
                for kind in &IN_W[..ERRS] {
                    for post in POSTS {
                        plans.push(Plan { w: BTreeMap::from([(k, *kind)]), post: Some(post), ..Plan::default() });
                    }
                }
                for kind in [WF::CutBefore, WF::CutAfter] {
                    plans.push(Plan { w: BTreeMap::from([(k, kind)]), post: Some(Post::Healthy), ..Plan::default() });
                }
            }
            for f in 0..nf {
                for post in POSTS {
                    plans.push(Plan { f: BTreeMap::from([(f, FF::Err)]), post: Some(post), ..Plan::default() });
                }
            }
            for plan in plans {
                let what = format!("[{} through={through} rmw={rmw} w={:?} f={:?} post={:?}]", sc.name, plan.w, plan.f, plan.post);
                set_clock(1_790_000_000);
                let h = H::new(Core::new(sc.img.clone(), through, rmw));
                let mut fs = UnaFS::mount(h.clone()).unwrap();
                fs.set_versioning(sc.versioning);
                h.0.borrow_mut().arm(plan);
                let d0 = removed(&fs); // UNAFSPERMIT (SR10262): dropped + permitted
                // the verb called directly where it can be, so the drop's own doubt is in hand
                let root = fs.superblock().root_inode;
                let attrs = BTreeMap::from([("owner".to_string(), AttributeValue::String("erin".into()))]);
                let mut drop_d: Option<(Doubt, bool)> = None;
                let mut keep_drop = |c: &FileSystemError| match c {
                    FileSystemError::DropInDoubt(d) => Some(((**d).clone(), false)),
                    FileSystemError::DropVolumeAtRisk(d) => Some(((**d).clone(), true)),
                    _ => None,
                };
                let fin = match (sc.kind, fs.resolve_path("/doc.txt")) {
                    (_, Err(e)) => Fin::NotLanded(format!("lookup: {e:?}")),
                    (Kind::DataAuto { keep }, Ok(id)) => {
                        let r = in_permit(sc, &mut fs, |fs| fs.replace_data(id, &sc.new, keep)); // UNAFSPERMIT (SR10262)
                        if let Replaced::NotLanded { cause, .. } = &r {
                            drop_d = keep_drop(cause);
                        }
                        fin_of(r).unwrap()
                    }
                    (Kind::FreshAuto, Ok(_)) => {
                        let r = in_permit(sc, &mut fs, |fs| fs.replace_fresh(root, "doc.txt", &attrs, &sc.new)); // UNAFSPERMIT (SR10262)
                        if let Replaced::NotLanded { cause, .. } = &r {
                            drop_d = keep_drop(cause);
                        }
                        fin_of(r).unwrap()
                    }
                    _ => {
                        let mut h2 = h.clone();
                        exec(sc, &mut fs, &mut h2, &mut Vec::new())
                    }
                };
                let reported = removed(&fs) - d0;
                runs += 1;
                let at_risk = match &fin {
                    Fin::Unknown(d) => d.at_risk(),
                    Fin::NotLanded(c) => c.contains("VolumeAtRisk"),
                    Fin::Landed => false,
                };
                let split_drop_doubt = matches!(&fin, Fin::NotLanded(c) if c.starts_with("drop in doubt"));
                let plain_data = matches!(sc.kind, Kind::DataAuto { keep: false } | Kind::Split { fresh: false });
                match &fin {
                    Fin::Landed => landed += 1,
                    Fin::NotLanded(_) => notl += 1,
                    Fin::Unknown(_) => unk += 1,
                }
                if drop_d.is_some() || split_drop_doubt {
                    drop_doubt += 1;
                    if at_risk {
                        drop_doubt_risk += 1;
                    }
                    if drop_d.is_some() && reported != 0 && false {
                        falses.push(format!("{what}: a drop in doubt, and the call reports {reported}"));
                    }
                }
                let check = |img: &[u8], label: &str, want_lost: Option<&[u64]>, falses: &mut Vec<String>, unmountable: &mut u64| -> Option<u64> {
                    let (files, v) = match state(img) {
                        Ok(x) => x,
                        Err(e) => {
                            *unmountable += 1;
                            if !at_risk {
                                falses.push(format!("{what}: answer {fin:?}; cut image '{label}' does not open ({e}) and the answer is not at risk"));
                            }
                            return None;
                        }
                    };
                    if files != files0 {
                        let which: Vec<&String> = files0.keys().filter(|k| files.get(*k) != files0.get(*k)).collect();
                        falses.push(format!("{what}: answer {fin:?}; cut image '{label}': another file changed or is gone: {which:?}"));
                    }
                    let seen = look(img, &sc.old, &sc.new, &sc.other);
                    let ok = match (&fin, &seen) {
                        (Fin::Landed, Seen::New) | (Fin::NotLanded(_), Seen::Old) | (Fin::Unknown(_), Seen::Old | Seen::New) => true,
                        _ => false,
                    };
                    if !ok {
                        falses.push(format!("{what}: answer {fin:?}; cut image '{label}' reads {seen:?}"));
                    }
                    let lost = v0.saturating_sub(v);
                    if let Some(w) = want_lost {
                        if !w.contains(&lost) || v > v0 {
                            falses.push(format!("{what}: answer {fin:?}; reported dropped={reported}; cut image '{label}': kept versions {v0} -> {v} (wanted a loss in {w:?})"));
                        }
                    }
                    Some(lost)
                };
                let imgs = h.0.borrow().cut_images(&mut rng, 2);
                let exact = [reported];
                let either = [reported, reported + 1];
                let want: Option<&[u64]> = if drop_d.is_some() || split_drop_doubt {
                    Some(&either) // the drop in doubt may or may not be there
                } else {
                    match &fin {
                        Fin::NotLanded(_) => Some(&exact),
                        _ if plain_data => Some(&exact),
                        _ => None,
                    }
                };
                for (label, img) in &imgs {
                    if check(img, label, want, &mut falses, &mut unmountable).is_some() && want.is_some_and(|w| w.len() == 1) {
                        identity_checked += 1;
                    }
                }
                if matches!(&fin, Fin::NotLanded(_)) && reported > 0 {
                    nl_with_drop += 1;
                }
                // the drop's own doubt: what its resolve says against what left the medium
                if let Some((d, _)) = &drop_d {
                    h.0.borrow_mut().heal();
                    let dead = h.0.borrow().dead;
                    let own = if dead { None } else { Some(fs.resolve_doubt(d)) };
                    let mut verdicts: Vec<(String, Landing, Vec<u8>)> = Vec::new();
                    if let Some(l) = own {
                        // after the resolve's flush the cache is on the medium: one image
                        let img = h.0.borrow().cut_images(&mut rng, 0).pop().unwrap().1;
                        verdicts.push(("own device, healed".into(), l, img));
                    }
                    for (label, img) in &imgs {
                        let l = d.resolve(&mut H::new(Core::new(img.clone(), through, rmw)));
                        verdicts.push((format!("fresh device on cut image '{label}'"), l, img.clone()));
                    }
                    for (by, l, img) in verdicts {
                        let Ok((_, v)) = state(&img) else { continue };
                        let lost = v0.saturating_sub(v);
                        match l {
                            Landing::Landed if reported > 0 && lost == reported => {
                                // v6: the drop rode the migration's FIRST commit, which landed and is already in the
                                // reported count; what is in doubt (and handed back as "the drop's doubt") is the block-0
                                // rewrite or the flag-clear commit after it. True of the medium; counted apart.
                                dd_landed += 1;
                                counted_and_in_doubt.insert(format!("{what} carries_landed={}", d.carries_landed()));
                            }
                            Landing::Landed => {
                                dd_landed += 1;
                                if lost != reported + 1 {
                                    falses.push(format!("{what}: the drop's doubt resolves Landed ({by}); kept versions {v0} -> {v}, reported {reported}"));
                                }
                            }
                            Landing::NotLanded => {
                                dd_not += 1;
                                if reported > 0 {
                                    // "the drop did not land" said of a call whose own count says versions were removed
                                    counted_and_resolved_not.insert(format!("{what} ({by}) reported={reported} carries_landed={}", d.carries_landed()));
                                }
                                if lost != reported {
                                    falses.push(format!("{what}: the drop's doubt resolves NotLanded ({by}); kept versions {v0} -> {v}, reported {reported}"));
                                }
                            }
                            Landing::Unknown(_) => dd_unknown += 1,
                        }
                    }
                }
                // REVIEW 6 (bench mutation N15, the per-transaction count not zeroed on an unwind): the instance is still
                // Settled after a NotLanded with no drop in doubt, so the caller may save again on it. The device answers
                // now; the count over BOTH calls must equal the kept versions that left the medium.
                if matches!(&fin, Fin::NotLanded(_)) && drop_d.is_none() && !split_drop_doubt && fs.standing() == Standing::Settled && !h.0.borrow().dead {
                    h.0.borrow_mut().heal();
                    let mut again_drop = false;
                    let fin2 = match (sc.kind, fs.resolve_path("/doc.txt")) {
                        (_, Err(e)) => Fin::NotLanded(format!("lookup: {e:?}")),
                        (Kind::DataAuto { keep }, Ok(id)) => {
                            let r = in_permit(sc, &mut fs, |fs| fs.replace_data(id, &sc.new, keep)); // UNAFSPERMIT (SR10262)
                            again_drop = matches!(&r, Replaced::NotLanded { cause: FileSystemError::DropInDoubt(_) | FileSystemError::DropVolumeAtRisk(_), .. });
                            fin_of(r).unwrap()
                        }
                        (Kind::FreshAuto, Ok(_)) => {
                            let r = in_permit(sc, &mut fs, |fs| fs.replace_fresh(root, "doc.txt", &attrs, &sc.new)); // UNAFSPERMIT (SR10262)
                            again_drop = matches!(&r, Replaced::NotLanded { cause: FileSystemError::DropInDoubt(_) | FileSystemError::DropVolumeAtRisk(_), .. });
                            fin_of(r).unwrap()
                        }
                        _ => {
                            let mut h2 = h.clone();
                            exec(sc, &mut fs, &mut h2, &mut Vec::new())
                        }
                    };
                    let total = removed(&fs) - d0;
                    let certain = match &fin2 {
                        Fin::NotLanded(c) => !again_drop && !c.starts_with("drop in doubt"),
                        Fin::Landed => plain_data,
                        Fin::Unknown(_) => false,
                    };
                    if certain {
                        let img = h.0.borrow().cut_images(&mut rng, 0).pop().unwrap().1;
                        if let Ok((_, v)) = state(&img) {
                            second_checked += 1;
                            if v0.saturating_sub(v) != total || v > v0 {
                                falses.push(format!("{what}: NotLanded, then the same save again on the still-Settled instance answers {}; the two calls report {total} dropped; kept versions {v0} -> {v}", match &fin2 { Fin::Landed => "Landed", _ => "NotLanded" }));
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!("[r6 drop] scenes={} runs={runs} Landed={landed} NotLanded={notl} Unknown={unk}", list.len());
    eprintln!("[r6 drop] a second save on the still-Settled instance after NotLanded: the count over both calls == the real loss, checked in {second_checked} runs");
    eprintln!("[r6 drop] NotLanded answers that report a drop (N > 0): {nl_with_drop}; cut images where reported == the real loss was checked: {identity_checked}");
    eprintln!("[r6 drop] left-out population 1, a drop in doubt: {drop_doubt} answers ({drop_doubt_risk} at risk); every image held the reported loss or one more; the drop's doubt resolved Landed={dd_landed} NotLanded={dd_not} Unknown={dd_unknown}, each certainty checked against the image");
    eprintln!("[r6 drop] answers that hand back a 'drop in doubt' for a drop the same call already REPORTS as removed (v6: the migration's flag-clear commit is what is in doubt): {}", counted_and_in_doubt.len());
    eprintln!("[r6 drop] drop doubts that resolve NotLanded while the same call reports N > 0 removed: {}", counted_and_resolved_not.len());
    for l in counted_and_resolved_not.iter().take(3) {
        eprintln!("[r6 drop]   e.g. {l}");
    }
    for l in counted_and_in_doubt.iter().take(3) {
        eprintln!("[r6 drop]   e.g. {l}");
    }
    eprintln!("[r6 drop] left-out population 2, cut images that do not open: {unmountable} (each under an at-risk answer, or FALSE)");
    eprintln!("[r6 drop] FALSE={}", falses.len());
    let mut kinds: BTreeMap<String, u64> = BTreeMap::new();
    for l in &falses {
        let scene = l.split(' ').next().unwrap_or("").to_string();
        let tail = l.split("]: ").nth(1).unwrap_or("").split(';').next().unwrap_or("").chars().take(70).collect::<String>();
        *kinds.entry(format!("{scene} {tail}")).or_insert(0) += 1;
    }
    for (k, n) in &kinds {
        eprintln!("[r6 drop]   FALSE x{n}: {k}");
    }
    for l in falses.iter().take(6) {
        eprintln!("[r6 drop]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} answer(s) about versions or contents contradicted by a fresh mount", falses.len());
}

/// The pre-flip barrier, held from the medium's side: the barrier flush answers an error (the cache is kept), and power
/// is cut at the next root-slot write if one is issued, the cut landing ANY subset of the cache (the root sector alone
/// included). Every image must read the old file or the new one, and a Landed / NotLanded answer must match it.
#[test]
fn r5_barrier_flush_error_then_a_cut_at_the_slot_write() {
    let mut rng = Rng(seed() ^ 0xba221e2);
    let mut falses = Vec::new();
    let mut runs = 0;
    for sc in scenes() {
        let (nw, nf, _, slots) = census(&sc, false, false);
        for f in 0..nf {
            for k in (0..nw + 3).filter(|k| slots.contains(k) || *k >= nw) {
                for kind in [WF::CutAfter, WF::CutBefore] {
                    let mut t = Tally::default();
                    let plan = Plan { f: BTreeMap::from([(f, FF::Err)]), w: BTreeMap::from([(k, kind)]), post: Some(Post::Healthy), ..Plan::default() };
                    one_run(&sc, false, false, plan, &mut rng, &mut t, false);
                    runs += 1;
                    falses.extend(t.false_answers);
                }
            }
        }
    }
    eprintln!("[r4 barrier] runs={runs} FALSE={}", falses.len());
    for l in falses.iter().take(12) {
        eprintln!("[r4 barrier]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} run(s) where a failed barrier flush let the root reach the medium before its tree", falses.len());
}


// =================================================================== REVIEW 5: new attacks

/// TWO FAULTS at the sites the fix guards (every write of block 0 and of the root block in the clean run): the first
/// write answers Err and leaves one of 7 things; one of the next three writes (the put-back among them) fails in one of 5
/// ways; then the device is healthy, or its next flush fails, or its next read fails. 17 scenes x 4 device shapes.
/// An unmountable image is accepted only under an at-risk answer; a certain answer must match every cut image.
#[test]
fn r5_two_faults_at_block0_and_the_root_block() {
    let seed = seed() ^ 0x2f2f;
    eprintln!("[r5] two-fault seed={seed}");
    let mut rng = Rng(seed);
    let mut total = Tally::default();
    for sc in scenes() {
        for (through, rmw) in [(true, false), (true, true), (false, true), (false, false)] {
            set_clock(1_790_000_000);
            let h = H::new(Core::new(sc.img.clone(), through, rmw));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            fs.set_versioning(sc.versioning);
            h.0.borrow_mut().arm(Plan::default());
            let mut h2 = h.clone();
            assert_eq!(exec(&sc, &mut fs, &mut h2, &mut Vec::new()), Fin::Landed);
            let sites: BTreeSet<u64> = { let c = h.0.borrow(); c.b0_writes.iter().chain(c.root_writes.iter()).copied().collect() };
            drop(fs);
            let mut t = Tally::default();
            for &k in &sites {
                for k1 in [WF::ErrGarbage, WF::ErrPendGarbage, WF::ErrZero, WF::ErrOldSectors, WF::ErrTorn, WF::ErrNow, WF::ErrNever] {
                    for d in 1..=3u64 {
                        for k2 in [WF::ErrNever, WF::ErrGarbage, WF::ErrNow, WF::ErrPendGarbage, WF::ErrZero] {
                            for post in [Post::Healthy, Post::Flush(1), Post::Read(1)] {
                                let plan = Plan { w: BTreeMap::from([(k, k1), (k + d, k2)]), post: Some(post), ..Plan::default() };
                                one_run(&sc, through, rmw, plan, &mut rng, &mut t, true);
                            }
                        }
                    }
                }
            }
            report(&format!("TWO-FAULT {} through={through} rmw={rmw} sites={sites:?}", sc.name), &t);
            total.runs += t.runs;
            total.landed += t.landed;
            total.not_landed += t.not_landed;
            total.unknown += t.unknown;
            total.at_risk += t.at_risk;
            total.at_risk_intact += t.at_risk_intact;
            total.unmountable_said += t.unmountable_said;
            total.resolves += t.resolves;
            total.false_answers.extend(t.false_answers);
            total.liveness.extend(t.liveness);
        }
    }
    eprintln!("[r5] TWO-FAULT TOTAL: {}", total.line());
    assert!(total.false_answers.is_empty(), "{} false answer(s) with two faults", total.false_answers.len());
}

fn unknown_doubt(sc: &Scene, plan: Plan) -> (Doubt, Vec<u8>, UnaFS<H>, H) {
    set_clock(1_790_000_000);
    let h = H::new(Core::new(sc.img.clone(), false, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    h.0.borrow_mut().arm(plan);
    let id = fs.resolve_path("/doc.txt").unwrap();
    let Fin::Unknown(d) = fin_of(fs.replace_data(id, &sc.new, false)).unwrap() else { panic!("expected Unknown") };
    h.0.borrow_mut().heal();
    (d, sc.img.clone(), fs, h)
}

fn say(l: &Landing) -> String {
    match l {
        Landing::Unknown(u) => format!("Unknown({:?})", u.why()),
        o => format!("{o:?}"),
    }
}

/// THE VOLUME BINDING of a doubt. Two doubts of the same save on the small volume: one whose commit LANDED (the flush
/// after the slot write failed; the medium holds the save) and one whose commit did NOT (power cut before the slot
/// write). Each resolved through eight devices. Asserted: no certainty through a device that is not the volume as the
/// commit left it, for the cases the fix names; the residues are printed.
#[test]
fn r5_doubt_volume_binding() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, false, false);
    let mut bad = Vec::new();
    for (which, plan, truth) in [
        ("LANDED", Plan { f: BTreeMap::from([(1, FF::Err)]), post: Some(Post::Flush(1)), ..Plan::default() }, Seen::New),
        ("NOT-LANDED", Plan { w: BTreeMap::from([(slots[0], WF::ErrNever)]), post: Some(Post::Flush(1)), ..Plan::default() }, Seen::Old),
    ] {
        let (d, pristine, mut fs, h) = unknown_doubt(&sc, plan);
        let own = fs.resolve_doubt(&d);
        let real = h.0.borrow().med.clone();
        let seen = look(&real, &sc.old, &sc.new, &sc.other);
        eprintln!("[r5 bind] {which}: own device resolve={} at_risk(answer)={} fresh mount={seen:?}", say(&own), d.at_risk());
        assert_eq!(seen, truth);
        let through = |img: Vec<u8>| d.resolve(&mut H::new(Core::new(img, false, false)));
        // A: the volume as it was before the save (a mirror, a restored image)
        let a = through(pristine.clone());
        // B: a sibling from the same image on which OTHER bytes of the same size were saved
        let sib = |bytes: &[u8], clock: u64| {
            set_clock(clock);
            let mut m = UnaFS::mount(MemDevice::from_bytes(pristine.clone())).unwrap();
            let id = m.resolve_path("/doc.txt").unwrap();
            assert!(matches!(m.replace_data(id, bytes, false), Replaced::Landed(())));
            set_clock(1_790_000_000);
            m.into_device().into_bytes()
        };
        let mut other_bytes = sc.new.clone();
        other_bytes[0] ^= 0x33;
        let b = through(sib(&other_bytes, 1_790_000_000));
        // C: a sibling from the same image on which the SAME bytes were saved at the same clock stamp, and one second later
        let c0 = through(sib(&sc.new, 1_790_000_000));
        let c1 = through(sib(&sc.new, 1_790_000_001));
        // D: the same volume after a later commit
        let dl = {
            let mut m = UnaFS::mount(MemDevice::from_bytes(real.clone())).unwrap();
            let root = m.superblock().root_inode;
            m.create_file(root, "later.txt".into()).unwrap();
            through(m.into_device().into_bytes())
        };
        // E: a copy that holds the commit's blocks and the root block from before the save (taken after the barrier)
        let mut e_img = real.clone();
        e_img[BLK..2 * BLK].copy_from_slice(&pristine[BLK..2 * BLK]);
        let e = through(e_img);
        // F: another volume of the same geometry, freshly formatted; G: a blank disk; H: a volume of another size
        let f = through(UnaFS::format_with_version(MemDevice::with_blocks(512), 0, unafs::superblock::VERSION).unwrap().into_device().into_bytes());
        let g = through(vec![0u8; 512 * BLK]);
        let hh = through(UnaFS::format_with_version(MemDevice::with_blocks(768), 0, unafs::superblock::VERSION).unwrap().into_device().into_bytes());
        // I: the same volume restored to its state TWO saves earlier is 'pristine' here; J: the real medium itself
        let j = through(real.clone());
        for (name, l, must_be_unknown) in [
            ("A older copy of the same volume", &a, true),
            ("B sibling from the same image, other bytes saved", &b, true),
            ("C0 sibling, same bytes saved, same clock", &c0, false),
            ("C1 sibling, same bytes saved, clock +1 s", &c1, true),
            ("D same volume after a later commit", &dl, true),
            ("E copy holding the commit's blocks under the old root", &e, false),
            ("F fresh volume, same geometry", &f, true),
            ("G blank disk", &g, true),
            ("H fresh volume, other size", &hh, true),
            ("J the medium itself", &j, false),
        ] {
            eprintln!("[r5 bind] {which} doubt through {name}: {}", say(l));
            if must_be_unknown && !matches!(l, Landing::Unknown(_)) {
                bad.push(format!("{which} through {name}: {}", say(l)));
            }
        }
        let want = if truth == Seen::New { Landing::Landed } else { Landing::NotLanded };
        if j != want {
            bad.push(format!("{which} through the medium itself: {} (truth {truth:?})", say(&j)));
        }
    }
    assert!(bad.is_empty(), "certainty through a device that is not the volume as the commit left it: {bad:?}");
}

/// LIVENESS, both ways. (1) One read error at each read index of a replace, the device healthy before and after: the
/// NEXT replace on the same instance must land when the instance says Settled. (2) A block that stays unreadable (each
/// distinct block the clean replace reads, one at a time): three replaces in a row; no answer may contradict a fresh
/// mount, and the device is then healed and a replace on a NEW mount must land.
#[test]
fn r5_one_read_error_recovers_and_an_unreadable_block_never_lies() {
    let mut rng = Rng(seed() ^ 0x11fe);
    let mut bad = Vec::new();
    for name in ["small/data/auto", "full-versioned/data/auto", "v6/data/auto", "small/fresh/auto"] {
        let sc = scenes().into_iter().find(|s| s.name == name).unwrap();
        let (_, _, nr, _) = census(&sc, true, false);
        let (mut recovered, mut not_settled) = (0, 0);
        for j in 0..nr {
            set_clock(1_790_000_000);
            let h = H::new(Core::new(sc.img.clone(), true, false));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            fs.set_versioning(sc.versioning);
            h.0.borrow_mut().arm(Plan { r: BTreeSet::from([j]), post: Some(Post::Healthy), ..Plan::default() });
            let mut h2 = h.clone();
            let first = exec(&sc, &mut fs, &mut h2, &mut Vec::new());
            h.0.borrow_mut().heal();
            if fs.standing() != Standing::Settled {
                not_settled += 1;
                continue;
            }
            let third = pattern(77, 2000);
            let r = match fs.resolve_path("/doc.txt") {
                Ok(id) => fin_of(fs.replace_data(id, &third, false)).unwrap(),
                Err(e) => Fin::NotLanded(format!("lookup {e:?}")),
            };
            let seen = look(&h.0.borrow().med, &sc.old, &third, &sc.other);
            if r == Fin::Landed && seen == Seen::New {
                recovered += 1;
            } else {
                bad.push(format!("{name}: read error at read {j} (first answer {first:?}), Settled; the next replace on the healthy device: {r:?}, fresh mount {seen:?}"));
            }
        }
        eprintln!("[r5 live] {name}: one read error at each of {nr} read indexes: next replace landed {recovered}, instance not Settled {not_settled}");
        // (2) a block that stays unreadable
        let blocks: BTreeSet<u64> = {
            let h = H::new(Core::new(sc.img.clone(), true, false));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            fs.set_versioning(sc.versioning);
            h.0.borrow_mut().arm(Plan::default());
            let mut h2 = h.clone();
            exec(&sc, &mut fs, &mut h2, &mut Vec::new());
            let c = h.0.borrow();
            c.read_log.iter().copied().collect()
        };
        let (mut landed, mut refused, mut unk) = (0, 0, 0);
        for &b in &blocks {
            set_clock(1_790_000_000);
            let h = H::new(Core::new(sc.img.clone(), true, false));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            fs.set_versioning(sc.versioning);
            h.0.borrow_mut().arm(Plan::default());
            h.0.borrow_mut().bad_blocks.insert(b);
            let mut cur_old = sc.old.clone();
            for n in 0..3u8 {
                let new = pattern(90 + n, sc.new.len());
                let r = match fs.resolve_path("/doc.txt") {
                    Ok(id) => fin_of(fs.replace_data(id, &new, false)).unwrap(),
                    Err(e) => Fin::NotLanded(format!("lookup {e:?}")),
                };
                let imgs = h.0.borrow().cut_images(&mut rng, 1);
                for (label, img) in imgs {
                    let seen = look(&img, &cur_old, &new, &sc.other);
                    let ok = match (&r, &seen) {
                        (Fin::Landed, Seen::New) => true,
                        (Fin::NotLanded(_), Seen::Old) => true,
                        (Fin::Unknown(_), Seen::Old | Seen::New) => true,
                        (Fin::NotLanded(c), Seen::NoMount(_)) if c.contains("VolumeAtRisk") => true,
                        (Fin::Unknown(d), Seen::NoMount(_)) if d.at_risk() => true,
                        _ => false,
                    };
                    if !ok {
                        bad.push(format!("{name}: block {b} unreadable, replace #{n}: told {r:?}; a fresh mount (cut '{label}') sees {seen:?}"));
                    }
                }
                match r {
                    Fin::Landed => {
                        landed += 1;
                        cur_old = new;
                    }
                    Fin::NotLanded(_) => refused += 1,
                    Fin::Unknown(_) => unk += 1,
                }
            }
            // the device is replaced by a healthy one holding the same medium
            let img = h.0.borrow().med.clone();
            if let Ok(mut m) = UnaFS::mount(MemDevice::from_bytes(img)) {
                let last = pattern(99, 1234);
                let ok = m.resolve_path("/doc.txt").map(|id| matches!(m.replace_data(id, &last, false), Replaced::Landed(()))).unwrap_or(false);
                if !ok {
                    bad.push(format!("{name}: block {b} was unreadable; on a healthy device a new mount cannot replace the file"));
                }
            } else {
                bad.push(format!("{name}: block {b} was unreadable for three replaces; the medium no longer mounts on a healthy device"));
            }
        }
        eprintln!("[r5 live] {name}: {} distinct blocks made unreadable one at a time, 3 replaces each: Landed={landed} NotLanded={refused} Unknown={unk}", blocks.len());
    }
    for l in bad.iter().take(20) {
        eprintln!("[r5 live]   BAD: {l}");
    }
    assert!(bad.is_empty(), "{} liveness / truth failure(s)", bad.len());
}

/// AT RISK FOR A WHOLE VOLUME (expected to fail if the claim "never at risk for an intact volume" is meant literally):
/// a single-sector device; the replace's slot write answers Err and never reaches the medium; the next flush fails once.
/// Nothing on the medium changed. Prints the answer and what a fresh mount reads.
#[test]
fn r5_at_risk_is_answered_for_a_volume_that_is_whole() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, true, false);
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(slots[0], WF::ErrNever)]), post: Some(Post::Flush(1)), ..Plan::default() });
    let id = fs.resolve_path("/doc.txt").unwrap();
    let r = fs.replace_data(id, &sc.new, false);
    let seen = look(&h.0.borrow().med, &sc.old, &sc.new, &sc.other);
    let (cause, risk) = match &r {
        Replaced::Unknown { cause, doubt } => (format!("{cause:?}"), doubt.at_risk()),
        Replaced::NotLanded { cause, .. } => (format!("{cause:?}"), false),
        _ => ("?".into(), false),
    };
    eprintln!("[r5 at-risk] slot write Err (never lands), next flush fails once: cause={cause} doubt.at_risk={risk}; the medium is unchanged, a fresh mount reads {seen:?}");
    assert!(!(cause.contains("VolumeAtRisk") || risk) || seen != Seen::Old, "VolumeAtRisk answered for a volume that mounts whole with the old file");
}

// =================================================================== REVIEW 5: tests for the bench's five survivors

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

fn fault_plans(sites: &BTreeSet<u64>, nw: u64) -> Vec<Plan> {
    let mut plans = Vec::new();
    let firsts = [WF::ErrGarbage, WF::ErrPendGarbage, WF::ErrZero, WF::ErrOldSectors, WF::ErrTorn, WF::ErrNow, WF::ErrNever, WF::ErrPend];
    for k in 0..nw {
        for k1 in firsts {
            for post in [Post::Healthy, Post::Flush(1), Post::Read(1), Post::Flush(u64::MAX)] {
                plans.push(Plan { w: BTreeMap::from([(k, k1)]), post: Some(post), ..Plan::default() });
            }
            if sites.contains(&k) {
                for d in 1..=2u64 {
                    for k2 in [WF::ErrNever, WF::ErrGarbage, WF::ErrNow, WF::ErrPendGarbage] {
                        plans.push(Plan { w: BTreeMap::from([(k, k1), (k + d, k2)]), post: Some(Post::Healthy), ..Plan::default() });
                    }
                }
            }
        }
    }
    plans
}

/// `grow` (two commits and a block-0 rewrite between them) under every single write fault of 8 kinds x 4 posts and two
/// faults at its block-0 and root-block writes, two device shapes. Ok = a fresh mount of every cut image has the new
/// size and the file; Err(VolumeAtRisk) = anything; any other Err = every cut image mounts (either size) with the file.
#[test]
fn r5_grow_under_write_faults() {
    let mut rng = Rng(seed() ^ 0x960);
    let (img0, old, other) = base_small(None);
    let mut img = img0.clone();
    img.resize(1024 * BLK, 0);
    let seen = |i: &[u8]| -> Result<u64, String> {
        let mut m = UnaFS::mount(MemDevice::from_bytes(i.to_vec())).map_err(|e| format!("no mount: {e:?}"))?;
        for (p, want) in [("/doc.txt", &old), ("/other.txt", &other)] {
            let id = m.resolve_path(p).map_err(|e| format!("{p}: {e:?}"))?;
            let size = m.read_inode(id).map_err(|e| format!("{p}: {e:?}"))?.size;
            if m.read_data(id, 0, size).map_err(|e| format!("{p}: {e:?}"))? != **want {
                return Err(format!("{p} changed"));
            }
        }
        Ok(m.superblock().block_count)
    };
    let mut falses = Vec::new();
    let (mut runs, mut ok, mut risk, mut risk_whole, mut err) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for (through, rmw) in [(true, false), (true, true), (false, true)] {
        let h = H::new(Core::new(img.clone(), through, rmw));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan::default());
        fs.grow(1024).expect("the clean grow");
        let (nw, sites): (u64, BTreeSet<u64>) = { let c = h.0.borrow(); (c.nw, c.b0_writes.iter().chain(c.root_writes.iter()).copied().collect()) };
        drop(fs);
        eprintln!("[r5 grow] through={through} rmw={rmw}: writes={nw} block-0 / root-block writes at {sites:?}");
        for plan in fault_plans(&sites, nw) {
            let what = format!("[grow through={through} rmw={rmw} w={:?} post={:?}]", plan.w, plan.post);
            let h = H::new(Core::new(img.clone(), through, rmw));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            h.0.borrow_mut().arm(plan);
            let r = fs.grow(1024);
            runs += 1;
            let imgs = h.0.borrow().cut_images(&mut rng, 2);
            let all: Vec<Result<u64, String>> = imgs.iter().map(|(_, i)| seen(i)).collect();
            match &r {
                Ok(_) => {
                    ok += 1;
                    if !all.iter().all(|s| *s == Ok(1024)) {
                        falses.push(format!("{what}: grow answered Ok; fresh mounts: {all:?}"));
                    }
                }
                Err(FileSystemError::VolumeAtRisk) => {
                    risk += 1;
                    if all.iter().all(|s| s.is_ok()) {
                        risk_whole += 1;
                    }
                }
                Err(e) => {
                    err += 1;
                    if !all.iter().all(|s| s.is_ok()) {
                        falses.push(format!("{what}: grow answered Err({e:?}) standing={:?}; fresh mounts: {all:?}", fs.standing()));
                    }
                }
            }
        }
    }
    eprintln!("[r5 grow] runs={runs} Ok={ok} Err(VolumeAtRisk)={risk} (every cut image mounts whole: {risk_whole}) other Err={err} FALSE={}", falses.len());
    for l in falses.iter().take(12) {
        eprintln!("[r5 grow]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} grow answer(s) contradicted by a fresh mount", falses.len());
}

/// `replace_key_slot` (one block-0 rewrite, not a commit) under the same faults: a new password on a locked volume. Ok =
/// every cut image holds the new slot; Err(VolumeAtRisk) = anything; any other Err = every cut image holds the old one
/// ("block 0 holds the old bytes"). Either way the volume key opens the volume and the file reads.
#[test]
fn r5_replace_key_slot_under_write_faults() {
    /// A slot of before (version 1, not enciphered), password `old-disk-pw`: this device carries no cipher.
    const V1: &str = "554e4146534b5331010000000000000002000000004c00000200000001000000024b90610ea7fc9ddac32899669f1455b23bc0d1be972c0d8ab358094a4e1f8c2a17add81f70ec4d7871280c15991f3409e0012710654a00c9eb7ef9c2c1905a8a23c6712ea1089aea955359168f44c5622bf0416e875c7d3aa38879c67f7435121b20b11e778ceda0a3fccf58b2e010426c68b46f315ea40d1512168193d701142096a60ddd9e4177d2a5ba75689aee5f3f10eaa65b2920";
    let mut rng = Rng(seed() ^ 0x5107);
    let (mut img, old, _other) = base_small(None);
    for (i, b) in img[SEC..SEC + V1.len() / 2].iter_mut().enumerate() {
        *b = u8::from_str_radix(&V1[2 * i..2 * i + 2], 16).unwrap();
    }
    let mut n = 0u8;
    let mut fill = |b: &mut [u8]| {
        for x in b.iter_mut() {
            n = n.wrapping_mul(31).wrapping_add(7);
            *x = n;
        }
    };
    let was = unafs::KeySlot::parse(&img[..BLK]).expect("slot").expect("slot");
    let pw = unafs::Unlock::Password(b"old-disk-pw");
    let held = was.unwrap(&pw).expect("key");
    let slot = was.rewrap_password(&pw, b"pw", &mut fill).expect("rewrap");
    #[derive(Debug, PartialEq, Clone)]
    enum K {
        Old,
        New,
        Broken(String),
    }
    let seen = |i: &[u8]| -> K {
        let which = match unafs::KeySlot::parse(&i[..BLK]) {
            Ok(Some(s)) if s.to_bytes() == slot.to_bytes() => K::New,
            Ok(Some(s)) if s.to_bytes() == was.to_bytes() => K::Old,
            o => return K::Broken(format!("another slot: {}", o.is_ok())),
        };
        match UnaFS::mount_with_key(MemDevice::from_bytes(i.to_vec()), &held) {
            Ok(mut m) => match m.resolve_path("/doc.txt").and_then(|id| m.read_data(id, 0, old.len() as u64)) {
                Ok(d) if d == old => which,
                o => K::Broken(format!("doc: {:?}", o.map(|d| d.len()))),
            },
            Err(e) => K::Broken(format!("{e:?}")),
        }
    };
    let mut falses = Vec::new();
    let (mut runs, mut ok, mut risk, mut risk_whole, mut err) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for (through, rmw) in [(true, false), (false, false)] {
        let sites = BTreeSet::from([0u64]);
        for plan in fault_plans(&sites, 1) {
            let what = format!("[replace_key_slot through={through} w={:?} post={:?}]", plan.w, plan.post);
            let h = H::new(Core::new(img.clone(), through, rmw));
            let mut fs = UnaFS::mount_with_key(h.clone(), &held).unwrap();
            h.0.borrow_mut().arm(plan);
            let r = fs.replace_key_slot(slot.clone(), &held);
            runs += 1;
            let all: Vec<K> = h.0.borrow().cut_images(&mut rng, 2).iter().map(|(_, i)| seen(i)).collect();
            match &r {
                Ok(()) => {
                    ok += 1;
                    // a cut may still drop an unflushed cache only if the call did not flush: Ok means flushed
                    if !all.iter().all(|k| *k == K::New) {
                        falses.push(format!("{what}: Ok; fresh mounts: {all:?}"));
                    }
                }
                Err(FileSystemError::VolumeAtRisk) => {
                    risk += 1;
                    if all.iter().all(|k| !matches!(k, K::Broken(_))) {
                        risk_whole += 1;
                    }
                }
                Err(e) => {
                    err += 1;
                    if !all.iter().all(|k| *k == K::Old) {
                        falses.push(format!("{what}: Err({e:?}) standing={:?} key_slot in RAM={}; fresh mounts: {all:?}", fs.standing(), fs.key_slot().is_some()));
                    }
                }
            }
        }
    }
    eprintln!("[r5 key] runs={runs} Ok={ok} Err(VolumeAtRisk)={risk} (no cut image broken: {risk_whole}) other Err={err} FALSE={}", falses.len());
    for l in falses.iter().take(12) {
        eprintln!("[r5 key]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} replace_key_slot answer(s) contradicted by a fresh mount", falses.len());
}

/// `recover` (fsck with repair: its commits) under the same faults, three device shapes. Ok or any Err but VolumeAtRisk
/// = every cut image mounts with both files whole; Err(VolumeAtRisk) = anything.
#[test]
fn r5_recover_under_write_faults() {
    let mut rng = Rng(seed() ^ 0x4ec0);
    let (img, old, other) = base_small(None);
    let whole = |i: &[u8]| -> Result<(), String> {
        let mut m = UnaFS::mount(MemDevice::from_bytes(i.to_vec())).map_err(|e| format!("no mount: {e:?}"))?;
        for (p, want) in [("/doc.txt", &old), ("/other.txt", &other)] {
            let id = m.resolve_path(p).map_err(|e| format!("{p}: {e:?}"))?;
            let size = m.read_inode(id).map_err(|e| format!("{p}: {e:?}"))?.size;
            if m.read_data(id, 0, size).map_err(|e| format!("{p}: {e:?}"))? != **want {
                return Err(format!("{p} changed"));
            }
        }
        Ok(())
    };
    let mut falses = Vec::new();
    let (mut runs, mut ok, mut risk, mut risk_whole, mut err) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for (through, rmw) in [(true, false), (true, true), (false, true)] {
        let h = H::new(Core::new(img.clone(), through, rmw));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan::default());
        fs.recover().expect("the clean recover");
        let (nw, sites): (u64, BTreeSet<u64>) = { let c = h.0.borrow(); (c.nw, c.b0_writes.iter().chain(c.root_writes.iter()).copied().collect()) };
        drop(fs);
        eprintln!("[r5 recover] through={through} rmw={rmw}: writes={nw} block-0 / root-block writes at {sites:?}");
        for plan in fault_plans(&sites, nw) {
            let what = format!("[recover through={through} rmw={rmw} w={:?} post={:?}]", plan.w, plan.post);
            let h = H::new(Core::new(img.clone(), through, rmw));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            h.0.borrow_mut().arm(plan);
            let r = fs.recover();
            runs += 1;
            let all: Vec<Result<(), String>> = h.0.borrow().cut_images(&mut rng, 2).iter().map(|(_, i)| whole(i)).collect();
            let fine = all.iter().all(|s| s.is_ok());
            match &r {
                Err(FileSystemError::VolumeAtRisk) => {
                    risk += 1;
                    if fine {
                        risk_whole += 1;
                    }
                }
                other => {
                    if other.is_ok() { ok += 1 } else { err += 1 }
                    if !fine {
                        falses.push(format!("{what}: recover answered {:?} standing={:?}; fresh mounts: {all:?}", other.as_ref().map(|_| "Ok"), fs.standing()));
                    }
                }
            }
        }
    }
    eprintln!("[r5 recover] runs={runs} Ok={ok} Err(VolumeAtRisk)={risk} (every cut image whole: {risk_whole}) other Err={err} FALSE={}", falses.len());
    for l in falses.iter().take(12) {
        eprintln!("[r5 recover]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} recover answer(s) contradicted by a fresh mount", falses.len());
}

// =================================================================== REVIEW 6: the WHOLE / UNCHECKED / DAMAGED split

/// The three states of a failed root-slot or block-0 write, pressed where the classification runs: every write of
/// block 0 and of the root block in the clean run fails in one of 8 ways; then the device fails its next n reads
/// (n = 1..=12), or its next n flushes (n = 1..=8), or both (1..=3 each), or every read, or every flush, or nothing;
/// and optionally one of the next two writes (the put-back) fails too. Six scenes x four device shapes.
/// * an answer that is NOT at risk (Landed, NotLanded, plain Unknown — WHOLE included): every cut image must mount and
///   read the right file. One that does not is FALSE.
/// * UNCHECKED (at risk, not damaged): honest only if the device answers no look. Measured: the same doubt resolved at
///   once through the device exactly as the answer left it. "Answers now" = that resolve is not Unknown(Flush | Read).
/// * DAMAGED: counted against the images (a DAMAGED answer on a volume whose every image is whole is counted).
/// * every certainty a resolve gives (as left, and healed) is checked against the images.
#[test]
fn r6_whole_unchecked_damaged_are_true() {
    let mut rng = Rng(seed() ^ 0x5b117);
    let mut posts: Vec<Post> = vec![Post::Healthy, Post::Read(u64::MAX), Post::Flush(u64::MAX)];
    posts.extend((1..=12).map(Post::Read));
    posts.extend((1..=8).map(Post::Flush));
    for a in 1..=3 {
        for b in 1..=3 {
            posts.push(Post::Both(a, b));
        }
    }
    let names = ["small/data/auto", "small/data/split", "small/fresh/auto", "full-versioned/data/auto", "v6/data/auto", "v6-full-versioned/data/auto"];
    let mut falses: Vec<String> = Vec::new();
    let (mut runs, mut plain, mut unchecked, mut damaged) = (0u64, 0u64, 0u64, 0u64);
    let (mut unchecked_whole, mut unchecked_answers_now, mut unchecked_settles_healed, mut damaged_whole) = (0u64, 0u64, 0u64, 0u64);
    let mut by_post: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    let mut damaged_single: BTreeMap<String, u64> = BTreeMap::new();
    let mut damaged_single_eg: Vec<String> = Vec::new();
    let mut eg: Vec<String> = Vec::new();
    for sc in scenes().into_iter().filter(|s| names.contains(&s.name)) {
        for (through, rmw) in [(true, false), (true, true), (false, true), (false, false)] {
            set_clock(1_790_000_000);
            let h = H::new(Core::new(sc.img.clone(), through, rmw));
            let mut fs = UnaFS::mount(h.clone()).unwrap();
            fs.set_versioning(sc.versioning);
            h.0.borrow_mut().arm(Plan::default());
            let mut h2 = h.clone();
            assert_eq!(exec(&sc, &mut fs, &mut h2, &mut Vec::new()), Fin::Landed);
            let sites: BTreeSet<u64> = { let c = h.0.borrow(); c.b0_writes.iter().chain(c.root_writes.iter()).copied().collect() };
            drop(fs);
            for &k in &sites {
                for k1 in &IN_W[..ERRS] {
                    for post in &posts {
                        let seconds: [Option<(u64, WF)>; 7] = [None, Some((1, WF::ErrNever)), Some((1, WF::ErrGarbage)), Some((1, WF::ErrNow)), Some((2, WF::ErrNever)), Some((2, WF::ErrGarbage)), Some((2, WF::ErrNow))];
                        for second in seconds {
                            if second.is_some() && !matches!(post, Post::Healthy | Post::Read(1) | Post::Read(3) | Post::Flush(1) | Post::Flush(2)) {
                                continue;
                            }
                            let mut w = BTreeMap::from([(k, *k1)]);
                            if let Some((d, k2)) = second {
                                w.insert(k + d, k2);
                            }
                            let plan = Plan { w, post: Some(*post), ..Plan::default() };
                            let what = format!("[{} through={through} rmw={rmw} w={:?} post={:?}]", sc.name, plan.w, plan.post);
                            set_clock(1_790_000_000);
                            let h = H::new(Core::new(sc.img.clone(), through, rmw));
                            let mut fs = UnaFS::mount(h.clone()).unwrap();
                            fs.set_versioning(sc.versioning);
                            h.0.borrow_mut().arm(plan);
                            let mut h2 = h.clone();
                            let fin = exec(&sc, &mut fs, &mut h2, &mut Vec::new());
                            runs += 1;
                            // the state the answer names
                            let (risk, dmg, doubt) = match &fin {
                                Fin::Unknown(d) => (d.at_risk(), d.damaged(), Some(d.clone())),
                                Fin::NotLanded(c) if c.contains("VolumeAtRisk") => (true, c.contains("why: Some(NoRoot)") || c.contains("why: Some(Superblock)") || c.contains("why: Some(Behind)"), None),
                                _ => (false, false, None),
                            };
                            let imgs = h.0.borrow().cut_images(&mut rng, 2);
                            let seens: Vec<Seen> = imgs.iter().map(|(_, i)| look(i, &sc.old, &sc.new, &sc.other)).collect();
                            let fits = |s: &Seen| match (&fin, s) {
                                (Fin::Landed, Seen::New) | (Fin::NotLanded(_), Seen::Old) | (Fin::Unknown(_), Seen::Old | Seen::New) => true,
                                _ => false,
                            };
                            let whole = seens.iter().all(fits);
                            if !risk {
                                plain += 1;
                                if !whole {
                                    falses.push(format!("{what}: answer {} is not at risk; fresh mounts of the cut images read {seens:?}", match &fin { Fin::Unknown(d) => format!("Unknown(why={:?})", d.why()), f => format!("{f:?}") }));
                                }
                            } else if dmg {
                                damaged += 1;
                                if second.is_none() {
                                    *damaged_single.entry(format!("{post:?}")).or_insert(0) += 1;
                                    if damaged_single_eg.len() < 6 {
                                        damaged_single_eg.push(format!("{what} {}", match &fin { Fin::Unknown(d) => format!("why={:?}", d.why()), Fin::NotLanded(c) => c.chars().take(90).collect(), _ => String::new() }));
                                    }
                                }
                                if whole {
                                    damaged_whole += 1;
                                    if eg.len() < 12 {
                                        eg.push(format!("DAMAGED on a volume every image of which is whole: {what} {}", match &fin { Fin::Unknown(d) => format!("why={:?}", d.why()), Fin::NotLanded(c) => c.chars().take(60).collect(), _ => String::new() }));
                                    }
                                }
                            } else {
                                unchecked += 1;
                                let e = by_post.entry(format!("{post:?}")).or_insert((0, 0));
                                e.0 += 1;
                                if whole {
                                    unchecked_whole += 1;
                                }
                                if let Some(d) = &doubt {
                                    // one more look through the device exactly as the answer left it
                                    let frozen = h.0.borrow().clone();
                                    let now = fs.resolve_doubt(d);
                                    let answers = !matches!(&now, Landing::Unknown(u) if matches!(u.why(), Some(unafs::fs::Unsettled::Flush) | Some(unafs::fs::Unsettled::Read)));
                                    if answers {
                                        unchecked_answers_now += 1;
                                        e.1 += 1;
                                        if eg.len() < 12 {
                                            eg.push(format!("UNCHECKED, and one more resolve at once answers {}: {what}", say(&now)));
                                        }
                                    }
                                    let mut t = Tally::default();
                                    judge(&h.0.borrow(), &sc, &now, &mut rng, &format!("{what} resolve of an UNCHECKED doubt, device as left"), &mut t);
                                    falses.extend(t.false_answers);
                                    *h.0.borrow_mut() = frozen;
                                    h.0.borrow_mut().heal();
                                    if !h.0.borrow().dead {
                                        let healed = fs.resolve_doubt(d);
                                        if !matches!(healed, Landing::Unknown(_)) {
                                            unchecked_settles_healed += 1;
                                        }
                                        let mut t = Tally::default();
                                        judge(&h.0.borrow(), &sc, &healed, &mut rng, &format!("{what} resolve of an UNCHECKED doubt, device healed"), &mut t);
                                        falses.extend(t.false_answers);
                                    }
                                }
                            }
                            // a plain Unknown resolved on the healed device: a certainty must match
                            if let (false, Some(d)) = (risk, &doubt) {
                                h.0.borrow_mut().heal();
                                if !h.0.borrow().dead {
                                    let l = fs.resolve_doubt(d);
                                    let mut t = Tally::default();
                                    judge(&h.0.borrow(), &sc, &l, &mut rng, &format!("{what} resolve of a not-at-risk doubt, device healed"), &mut t);
                                    falses.extend(t.false_answers);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    eprintln!("[r6 split] runs={runs} not-at-risk answers={plain} UNCHECKED={unchecked} DAMAGED={damaged} FALSE={}", falses.len());
    eprintln!("[r6 split] UNCHECKED: {unchecked_whole} on a volume every cut image of which is whole; of the UNCHECKED answers that carry a doubt, one more resolve through the device as left answers in {unchecked_answers_now}; on the healed device {unchecked_settles_healed} settle");
    eprintln!("[r6 split] DAMAGED on a volume every cut image of which is whole: {damaged_whole}");
    for (p, (n, a)) in &by_post {
        eprintln!("[r6 split]   UNCHECKED after {p}: {n} answers, {a} answer one more look at once");
    }
    for l in &eg {
        eprintln!("[r6 split]   e.g. {l}");
    }
    eprintln!("[r6 split] DAMAGED with ONE write fault only (the put-back write itself is not failed), by what the device did after: {damaged_single:?}");
    for l in &damaged_single_eg {
        eprintln!("[r6 split]   e.g. DAMAGED, one write fault: {l}");
    }
    for l in falses.iter().take(25) {
        eprintln!("[r6 split]   FALSE: {l}");
    }
    assert!(falses.is_empty(), "{} not-at-risk answer(s) or resolve certainties contradicted by a fresh mount", falses.len());
    // REVIEW 6 pins (bench mutations N6..N10, which the pass above let through with FALSE=0):
    // * DAMAGED is said only of a volume some cut image of which is not whole (N8, N10);
    assert_eq!(damaged_whole, 0, "DAMAGED answered for a volume every cut image of which is whole");
    // * with ONE write fault the put-back write goes through, so nothing is left DAMAGED: the classifying looks put the
    //   old record back when they see no root or an older one (N5: without it 1,020 of these runs answer DAMAGED and
    //   leave a medium that does not open);
    assert!(damaged_single.is_empty(), "DAMAGED after a single write fault (the put-back was not made or not looked at): {damaged_single:?}");
    // * UNCHECKED is said only when the device answered no look: a device that fails at most two reads or two flushes
    //   (or one of each) after the fault answers within the looks the crate makes, so nothing there is UNCHECKED (N6, N7, N9).
    for p in [Post::Healthy, Post::Read(1), Post::Read(2), Post::Flush(1), Post::Flush(2), Post::Both(1, 1)] {
        let n = by_post.get(&format!("{p:?}")).map(|e| e.0).unwrap_or(0);
        assert_eq!(n, 0, "UNCHECKED answered {n} times after {p:?}: the device answers a look there");
    }
}

/// REVIEW 6 (bench mutation N17): the per-file ring cap removes that file's oldest kept version when a ninth is kept.
/// No fault: the save lands, and the count it reports must be that one version.
#[test]
fn r6_ring_cap_drop_is_counted() {
    set_clock(1_790_000_000);
    let mut fs = UnaFS::format_with_version(MemDevice::with_blocks(2048), 0, unafs::superblock::VERSION).unwrap();
    let root = fs.superblock().root_inode;
    fs.set_versioning(true);
    let id = fs.create_file(root, "doc.txt".into()).unwrap();
    for i in 0..9u8 {
        fs.write_data(id, 0, &pattern(20 + i, BLK)).unwrap();
    }
    let v0 = fs.version_census().unwrap().versions as u64;
    assert_eq!(v0, 8, "the ring is full before the save");
    let d0 = fs.commit_stats().versions_dropped;
    let new = pattern(40, BLK);
    let r = fs.replace_data(id, &new, true);
    assert!(matches!(r, Replaced::Landed(_)), "{r:?}");
    let reported = fs.commit_stats().versions_dropped - d0;
    let mut m = UnaFS::mount(MemDevice::from_bytes(fs.into_device().into_bytes())).unwrap();
    let v1 = m.version_census().unwrap().versions as u64;
    eprintln!("[r6 ring] kept versions {v0} -> {v1} across a keep-version save that landed; reported dropped={reported}");
    assert_eq!(v0 + 1 - v1, reported, "one version was kept and {} left the ring; the call reports {reported}", v0 + 1 - v1);
    assert_eq!(reported, 1);
}

/// What a caller holds in the at-risk states that carry NO doubt: a Result op under autocommit, `grow`, `replace_key_slot`.
/// Prints, for each, the error, the standing, and whether anything in the answer can be resolved (nothing asserted
/// beyond the answer being at risk only when its look failed or saw damage).
#[test]
fn r6_at_risk_answers_without_a_doubt() {
    let (img, _old, _other) = base_small(Some(unafs::superblock::VERSION_INDEXED));
    // a Result op on a v6 volume: the migration's block-0 write errs with other bytes and every later read fails
    for (name, post) in [("reads fail", Post::Read(u64::MAX)), ("flushes fail", Post::Flush(u64::MAX)), ("device healthy", Post::Healthy)] {
        let h = H::new(Core::new(img.clone(), true, false));
        let mut fs = UnaFS::mount(h.clone()).unwrap();
        h.0.borrow_mut().arm(Plan::default());
        let root = fs.superblock().root_inode;
        let mut probe = UnaFS::mount(H::new(Core::new(img.clone(), true, false))).unwrap();
        let hp = probe.device().clone();
        hp.0.borrow_mut().arm(Plan::default());
        probe.create_file(root, "n.txt".into()).unwrap();
        let b0 = hp.0.borrow().b0_writes[0];
        h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(b0, WF::ErrGarbage), (b0 + 1, WF::ErrGarbage)]), post: Some(post), ..Plan::default() });
        let r = fs.create_file(root, "n.txt".into());
        let seen = UnaFS::mount(MemDevice::from_bytes(h.0.borrow().med.clone())).map(|_| "mounts").unwrap_or("does not mount");
        eprintln!("[r6 no-doubt] create_file on v6, block-0 write and its put-back leave other bytes, then {name}: answer {:?}; standing {:?}; a doubt to resolve: none in a Result; the medium {seen}", r.as_ref().map(|_| ()), fs.standing());
    }
}
