// UNAFSCONTRACT4 (LEDGER SR10258): committed from origin/exec-rmbp-sheets docs/dev/evidence/wave36-seat/unafsreview4/,
// unchanged but for ONE assertion of `r4_notlanded_after_a_version_drop_landed` (marked CHANGED there, with why), and
// the five heavy enumerations marked ignored under debug_assertions (the debug host-test leg of `./arroyo check`); every
// run of this file quoted in the evidence is `--release`, where all eleven run.
// REVIEW 4 (independent reviewer, wave36): untracked. Own device model written from the device contract text (W, F, R,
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
    CutBefore,  // power cut before the write: device stops
    CutAfter,   // power cut with the write in the volatile cache: device stops
    // OUTSIDE the contract (a real kernel device may do it)
    OkLost,  // Ok, never lands, reads keep returning the old bytes (W broken: Orin without CMD13)
    OkGhost, // Ok, readable from the cache, silently dropped by the next flush which answers Ok (F broken)
    ErrLate, // Err, not readable, NOT settled by a flush that answers Ok, lands later (F broken: SD CMD24 timeout)
    ErrSeen, // Err, never lands, but readable from a cache until power is lost (R broken: a cache filled by a failed write)
}
const IN_W: [WF; 7] = [WF::ErrNever, WF::ErrNow, WF::ErrPend, WF::ErrGarbage, WF::ErrTorn, WF::CutBefore, WF::CutAfter];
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
}

fn io(s: &str) -> SE {
    SE::Io(s.into())
}

impl Core {
    fn new(med: Vec<u8>, through: bool, rmw: bool) -> Core {
        let blocks = (med.len() / BLK) as u64;
        Core { med, blocks, pend: Vec::new(), through, rmw, nw: 0, nf: 0, nr: 0, plan: Plan::default(), flush_fail: 0, read_fail: 0, dead: false, fired: 0, slot_writes: Vec::new() }
    }
    fn arm(&mut self, plan: Plan) {
        self.nw = 0;
        self.nf = 0;
        self.nr = 0;
        self.fired = 0;
        self.slot_writes.clear();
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
        if line.contains("ErrGarbage") && line.contains("NoMount") {
            self.wfr_only.push(line);
        } else {
            self.false_answers.push(line);
        }
    }
    fn note(&mut self, k: &str) {
        *self.notes.entry(k.to_string()).or_insert(0) += 1;
    }
    fn line(&self) -> String {
        format!(
            "runs={} Landed={} NotLanded={} Unknown={} | standing settled={} poisoned={} unknown={} | resolves={} (Landed={} NotLanded={} Unknown={}) | same-bytes-again: Landed={} Unknown={} | wrong-device: certain={} false={} | FALSE={} | W,F,R kept and S broken by the failed write: {} | Settled-but-refusing: {}",
            self.runs, self.landed, self.not_landed, self.unknown, self.settled, self.poisoned, self.st_unknown, self.resolves, self.res_landed, self.res_not, self.res_unknown, self.same_again_landed,
            self.same_again_unknown, self.wrong_dev_certain, self.wrong_dev_false, self.false_answers.len(), self.wfr_only.len(), self.liveness.len()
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
        Fin::NotLanded(c) => {
            t.not_landed += 1;
            judge(&h.0.borrow(), sc, &Landing::NotLanded, rng, &format!("{what} answer NotLanded({c})"), t);
        }
        Fin::Unknown(_) => {
            t.unknown += 1;
            if standing == Standing::Settled {
                t.wrong(format!("{what}: Unknown answer on a Settled instance"));
            }
            // crash consistency: whatever a cut lands now, a fresh mount reads the old file or the new one
            for (label, img) in h.0.borrow().cut_images(rng, 3) {
                let seen = look(&img, &sc.old, &sc.new, &sc.other);
                if seen != Seen::Old && seen != Seen::New {
                    t.wrong(format!("{what}: answer Unknown; a fresh mount of the medium (cut image '{label}') reads neither file: {seen:?}"));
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
                    let agrees = (seen == Seen::New && d == sc.new) || (seen == Seen::Old && d == sc.old);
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
    for l in t.wfr_only.iter().take(6) {
        eprintln!("[r4]   WFR-ONLY: {l}");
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
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn r4_inside_contract_every_write_flush_read() {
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
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn r4_inside_contract_random_multi_fault() {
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
                            let kind = IN_W[rng.below(5) as usize]; // the five that leave the device up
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
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn r4_outside_contract_weak_devices() {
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
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn r4_result_ops_by_the_for_s3_rule() {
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
                        for kind in &IN_W[..5] {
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
fn r4_settled_instance_refuses_after_one_read_fault() {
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
fn r4_v6_landed_then_block0_holds_other_bytes() {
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
fn r4_doubt_resolved_through_an_older_copy_of_the_volume() {
    let sc = scenes().into_iter().find(|s| s.name == "small/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, false, false);
    let h = H::new(Core::new(sc.img.clone(), false, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    // the slot write is accepted (Ok, in the cache), the flush after it and the resolve's own flush fail
    // (flush 0 is the one a fresh mount owes before its first save, UNWINDPOISON SR10338; flush 1 the barrier)
    h.0.borrow_mut().arm(Plan { f: BTreeMap::from([(2, FF::Err)]), post: Some(Post::Flush(2)), ..Plan::default() });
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
fn r4_late_resolve_after_the_same_bytes_are_saved_again() {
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
#[cfg_attr(debug_assertions, ignore = "heavy enumeration: run with --release (UNAFSCONTRACT4, SR10258)")]
fn r4_big_replace_sampled() {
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

/// What "NotLanded" leaves on a full versioned volume: the version-drop commit landed, the replace's own commit did not.
/// Prints the file's contents and version count on a fresh mount before and after (FOR-S3 section 8: "not saved; the
/// old file is untouched").
#[test]
fn r4_notlanded_after_a_version_drop_landed() {
    let sc = scenes().into_iter().find(|s| s.name == "full-versioned/data/auto").unwrap();
    let (_, _, _, slots) = census(&sc, true, false);
    let versions = |img: &[u8]| {
        let mut m = UnaFS::mount(MemDevice::from_bytes(img.to_vec())).unwrap();
        let id = m.resolve_path("/doc.txt").unwrap();
        m.versions(id).unwrap().len()
    };
    let before = versions(&sc.img);
    let h = H::new(Core::new(sc.img.clone(), true, false));
    let mut fs = UnaFS::mount(h.clone()).unwrap();
    fs.set_versioning(true);
    h.0.borrow_mut().arm(Plan { w: BTreeMap::from([(*slots.last().unwrap(), WF::ErrNever)]), post: Some(Post::Healthy), ..Plan::default() });
    let id = fs.resolve_path("/doc.txt").unwrap();
    let st0 = fs.commit_stats().clone();
    let ans = fin_of(fs.replace_data(id, &sc.new, false)).unwrap();
    let st1 = fs.commit_stats().clone();
    let img = h.0.borrow().med.clone();
    let seen = look(&img, &sc.old, &sc.new, &sc.other);
    let after = versions(&img);
    eprintln!("[r4 drop] slot writes {slots:?}; the replace's own slot write fails and never lands: verb={ans:?} standing={:?}; fresh mount: contents {seen:?}, versions of doc.txt {before} -> {after}", fs.standing());
    assert!(matches!(ans, Fin::NotLanded(_)) && seen == Seen::Old);
    // UNAFSPERMIT (SR10262): REVERTED to the reviewer's `assert_eq!(before, after)`: with no permit a full volume removes
    // nothing (R141), so NotLanded leaves every version; neither counter moves.
    assert_eq!(before, after, "NotLanded, and the versions changed");
    assert_eq!(st1.versions_dropped, st0.versions_dropped);
    assert_eq!(st1.versions_permitted, st0.versions_permitted);
}


/// The pre-flip barrier, held from the medium's side: the barrier flush answers an error (the cache is kept), and power
/// is cut at the next root-slot write if one is issued, the cut landing ANY subset of the cache (the root sector alone
/// included). Every image must read the old file or the new one, and a Landed / NotLanded answer must match it.
#[test]
fn r4_barrier_flush_error_then_a_cut_at_the_slot_write() {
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
