// SPDX-License-Identifier: GPL-3.0-or-later
// CHARTER: Kernel — shared-core (NATIVEMEMORY: the memory a native program asks for; no preference, no store)
//! NATIVEMEMORY — SYS_MAP, SYS_UNMAP, SYS_PROTECT, SYS_MAP_FILE and a program's first stack, one body for both arches.
//!
//! A program has a part of its address space for this (`umem::AREA`), and a list of regions in it: a page range, its
//! rights, and what fills it (zeros, or a file). A page is filled at its first touch. What the pages and their tables
//! may take is asked of `usermem` when the rights are given, so a map that cannot be kept is refused by the call; only
//! the first stack asks as it grows. A range without rights is addresses only.
//!
//! What keeps it sound:
//! - A frame goes back only after every core dropped the mapping of it ([`clear`]).
//! - The disk is read with no lock held ([`file_in`]); the region is looked up again before a page is put in.
//! - A thread may be ended for good at any sleep or yield here, and nothing on its stack is dropped then. So what it
//!   holds across one is in the program's record: the file it reads (`handle::Using`), the frames of a batch.
//! - A system call fills the range it was given before it copies ([`back`]). If another thread takes the range away
//!   meanwhile, the copy lands in the program's `sink`: a frame of its own, never in ring 3's reach, that [`bury`] gives
//!   back when no thread of the program is left that could be copying ([`kernel_fault`]).
//!
//! `arch::umem` supplies the area, the root table, the descriptors and the flushes. Both arches have the same shape
//! below the root: 1 GiB, 2 MiB and 4 KiB steps of 512 entries, bit 0 = valid.

use crate::arch::{sched, umem};
use crate::handle::{self, Object, ObjectRef};
use crate::procslot::SlotVec;
use crate::usermem::{self as um, Ask, Pool, What};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use una_abi::*;

const PG: u64 = 4096;
const PT: u64 = 512 * PG;
const GIB: u64 = 512 * PT;
/// A touch fills this much around it, a file read brings in this much.
const AROUND: u64 = 16 * PG;
const ADDR: u64 = 0x0000_FFFF_FFFF_F000;
/// Table entries looked at, and tables made, between two yields.
const STEP: usize = 8192;
const TABLES: u64 = 32;

#[derive(Clone)]
enum Of {
    Zero,
    /// The first stack: charged as it is touched.
    Stack,
    /// The file, and the place in it of the region's first byte.
    File(ObjectRef, u64),
}

#[derive(Clone)]
struct Region {
    lo: u64,
    hi: u64,
    prot: u64,
    of: Of,
}

impl Region {
    /// What was asked of `usermem` for its pages.
    fn charge(&self) -> u64 {
        if self.prot == PROT_NONE || matches!(self.of, Of::Stack) { 0 } else { self.hi - self.lo }
    }
}

struct Space {
    /// In order, none over another.
    regions: Vec<Region>,
    /// Bytes held in `usermem` for pages and tables, and for the list itself.
    held: u64,
    most: u64,
    list: u64,
    /// Frames out of the tables, until every core dropped them.
    batch: Vec<u64>,
    sink: u64,
    /// The sink was put in some table entry of this program.
    sunk: bool,
    /// The root's entries, when the program is gone.
    tops: Vec<u64>,
    next: Option<Box<Space>>,
}

struct Cell {
    space: crate::sync::Mutex<Option<Box<Space>>>,
    /// The task that changes the list, 0 = none: the calls of one program go one after the other. Faults do not wait here.
    turn: AtomicU64,
}
const fn cell() -> Cell {
    Cell { space: crate::sync::Mutex::new(None), turn: AtomicU64::new(0) }
}
static SPACES: SlotVec<Cell> = SlotVec::new(cell, cell());

/// The slot is claimed: its cell exists before anything runs in it.
pub fn warm(s: usize) {
    SPACES.warm(s);
}

fn with<R>(s: usize, f: impl FnOnce(&mut Space) -> R) -> Option<R> {
    let c = SPACES.peek(s)?;
    crate::arch::without_interrupts(|| c.space.lock().as_mut().map(|b| f(b)))
}

struct Turn(usize);
impl Turn {
    /// `None` = no memory for the program's record.
    fn take(s: usize) -> Option<Turn> {
        let word = &SPACES.peek(s)?.turn;
        while word.compare_exchange(0, handle::me(), Acquire, Relaxed).is_err() {
            sched::yield_now();
        }
        let t = Turn(s);
        if with(s, |_| ()).is_none() {
            let sink = frame(s)?;
            let mut n = Space { regions: Vec::new(), held: 0, most: 0, list: 0, batch: Vec::new(), sink, sunk: false, tops: Vec::new(), next: None };
            if n.batch.try_reserve_exact(512).is_err() || n.tops.try_reserve_exact(512).is_err() {
                give(sink);
                return None;
            }
            sweeper_start();
            let (c, n) = (SPACES.peek(s)?, Box::new(n));
            crate::arch::without_interrupts(|| *c.space.lock() = Some(n));
        }
        Some(t)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(c) = SPACES.peek(self.0) {
            c.turn.store(0, Release);
        }
    }
}

// ── Frames ───────────────────────────────────────────────────────────────────────────────────────────────────────

const PAGE: core::alloc::Layout = match core::alloc::Layout::from_size_align(PG as usize, PG as usize) {
    Ok(l) => l,
    Err(_) => panic!(),
};
/// A zeroed page of the pool the program lives from. The heap is mapped at its physical address on both arches.
fn frame(s: usize) -> Option<u64> {
    match um::slot_pool(s) {
        Pool::Frames => crate::frames::alloc_page_zeroed(),
        Pool::Heap => {
            // SAFETY: the layout is not empty.
            let p = unsafe { alloc::alloc::alloc_zeroed(PAGE) };
            (!p.is_null()).then_some(p as u64)
        }
    }
}
fn give(pa: u64) {
    if crate::frames::contains(pa) {
        crate::frames::free_page(pa);
    } else {
        // SAFETY: not of the frames pool, so `frame` took it from the heap with this layout.
        unsafe { alloc::alloc::dealloc(pa as *mut u8, PAGE) };
    }
}

fn charge(s: usize, bytes: u64) -> Result<(), i64> {
    if bytes == 0 {
        return Ok(());
    }
    match um::ask(Ask { slot: s, pool: um::slot_pool(s), bytes, kernel_extra: 0, limit: u64::MAX, what: What::Heap }) {
        Ok(g) => um::commit(g),
        Err(r) => return Err(um::refuse(r)),
    }
    um::granted(s);
    with(s, |p| {
        p.held += bytes;
        p.most = p.most.max(p.held);
    });
    Ok(())
}
fn release(s: usize, bytes: u64) {
    if bytes != 0 {
        with(s, |p| p.held -= bytes);
        um::release_what(s, um::slot_pool(s), What::Heap, bytes);
    }
}

// ── Tables ───────────────────────────────────────────────────────────────────────────────────────────────────────

fn at(table: u64, va: u64, shift: u32) -> *mut u64 {
    ((table & ADDR) as *mut u64).wrapping_add((va >> shift) as usize & 511)
}
fn get(e: *mut u64) -> u64 {
    // SAFETY: every caller has `e` from `at` on a root of a slot or on a table a valid entry names: tables are made by
    // `wire` and stay until `bury`.
    unsafe { e.read_volatile() }
}
fn put(e: *mut u64, v: u64) {
    // SAFETY: as `get`; the caller holds the program's lock, or the program is gone.
    unsafe { e.write_volatile(v) }
}
/// The entry for `va`, if its tables are there.
fn leaf(s: usize, va: u64) -> Option<*mut u64> {
    let l1 = get(at(umem::root(s), va, 30));
    let l2 = if l1 & 1 != 0 { get(at(l1, va, 21)) } else { 0 };
    (l2 & 1 != 0).then(|| at(l2, va, 12))
}
/// How many tables `[lo, hi)` needs that are not there.
fn missing(s: usize, lo: u64, hi: u64) -> u64 {
    let (mut n, mut va) = (0, lo & !(PT - 1));
    while va < hi {
        let l1 = get(at(umem::root(s), va, 30));
        if l1 & 1 == 0 {
            let end = hi.min((va & !(GIB - 1)) + GIB);
            n += 1 + (end - va).div_ceil(PT);
            va = end;
        } else {
            n += (get(at(l1, va, 21)) & 1 == 0) as u64;
            va += PT;
        }
    }
    n
}
/// Make the tables of `[lo, hi)`. `false` = no frame; those made stay.
fn wire(s: usize, lo: u64, hi: u64) -> bool {
    let mut va = lo & !(PT - 1);
    while va < hi {
        let end = hi.min(va + TABLES * PT);
        let ok = with(s, |_| {
            while va < end {
                let mut t = umem::root(s);
                for shift in [30, 21] {
                    let e = at(t, va, shift);
                    if get(e) & 1 == 0 {
                        let Some(f) = frame(s) else { return false };
                        umem::wrote(); // the zeros before the link
                        put(e, umem::table(f));
                    }
                    t = get(e);
                }
                va += PT;
            }
            umem::wrote();
            true
        });
        if ok != Some(true) {
            return false;
        }
        if va < hi {
            sched::yield_now();
        }
    }
    true
}
/// Pay for `pages` bytes of pages and the tables of `[lo, hi)`, and make the tables.
fn afford(s: usize, pages: u64, lo: u64, hi: u64) -> Result<(), i64> {
    charge(s, pages + missing(s, lo, hi) * PG)?;
    if wire(s, lo, hi) {
        return Ok(());
    }
    release(s, pages + missing(s, lo, hi) * PG);
    Err(ENOMEM)
}

fn rights(prot: u64) -> (bool, bool) {
    (prot & PROT_WRITE != 0, prot & PROT_EXEC != 0)
}

// ── The list ─────────────────────────────────────────────────────────────────────────────────────────────────────

impl Space {
    fn find(&self, va: u64) -> Option<usize> {
        let i = self.regions.partition_point(|r| r.hi <= va);
        (i < self.regions.len() && self.regions[i].lo <= va).then_some(i)
    }
    /// The regions of `[lo, hi)`, if every page of it is in one.
    fn cover(&self, lo: u64, hi: u64) -> Option<core::ops::Range<usize>> {
        let a = self.find(lo)?;
        let (mut i, mut to) = (a, lo);
        while to < hi {
            to = self.regions.get(i).filter(|r| r.lo <= to)?.hi;
            i += 1;
        }
        Some(a..i)
    }
    /// Make `[lo, hi)` begin and end at a region's border: its regions.
    fn cut(&mut self, lo: u64, hi: u64) -> core::ops::Range<usize> {
        for va in [lo, hi] {
            if let Some(i) = self.find(va).filter(|&i| self.regions[i].lo < va) {
                let mut b = self.regions[i].clone();
                if let Of::File(_, off) = &mut b.of {
                    *off += va - b.lo;
                }
                b.lo = va;
                self.regions[i].hi = va;
                self.regions.insert(i + 1, b);
            }
        }
        self.cover(lo, hi).unwrap_or(0..0)
    }
    /// Neighbours of the same kind become one, so the list is no longer than the program's memory is different.
    fn join(&mut self, lo: u64, hi: u64) {
        let mut i = self.regions.partition_point(|r| r.hi < lo).max(1);
        while i < self.regions.len() && self.regions[i].lo <= hi {
            let (a, b) = (&self.regions[i - 1], &self.regions[i]);
            let same = match (&a.of, &b.of) {
                (Of::Zero, Of::Zero) => true,
                (Of::File(f, x), Of::File(g, y)) => Arc::ptr_eq(f, g) && x + (a.hi - a.lo) == *y,
                _ => false,
            };
            if same && a.hi == b.lo && a.prot == b.prot {
                self.regions[i - 1].hi = self.regions[i].hi;
                self.regions.remove(i);
            } else {
                i += 1;
            }
        }
    }
    /// Is nothing of `[lo, hi)` in a region?
    fn free(&self, lo: u64, hi: u64) -> bool {
        self.regions.get(self.regions.partition_point(|r| r.hi <= lo)).is_none_or(|r| r.lo >= hi)
    }
    /// The first hole of `len` bytes.
    fn hole(&self, len: u64) -> Option<u64> {
        let mut to = umem::AREA.0;
        for r in &self.regions {
            if r.lo - to >= len {
                return Some(to);
            }
            to = r.hi;
        }
        (umem::AREA.1 - to >= len).then_some(to)
    }
}

/// Room in the list for the two regions a change may add. Paid for, like all a program makes the kernel hold.
fn list_room(s: usize) -> Result<(), i64> {
    let Some((len, cap)) = with(s, |p| (p.regions.len(), p.regions.capacity())) else { return Err(ENOMEM) };
    if cap - len >= 2 {
        return Ok(());
    }
    let new = (cap * 2).max(32);
    let bytes = ((new - cap) * core::mem::size_of::<Region>()) as u64;
    match um::ask(Ask { slot: s, pool: Pool::Heap, bytes, kernel_extra: 0, limit: u64::MAX, what: What::Table }) {
        Ok(g) => um::commit(g),
        Err(r) => return Err(um::refuse(r)),
    }
    let mut v: Vec<Region> = Vec::new();
    if v.try_reserve_exact(new).is_err() {
        um::release_what(s, Pool::Heap, What::Table, bytes);
        return Err(ENOMEM);
    }
    let old = with(s, |p| {
        v.append(&mut p.regions);
        p.list += bytes;
        core::mem::replace(&mut p.regions, v)
    });
    drop(old); // empty; its memory goes back outside the lock
    Ok(())
}

// ── Taking pages out ─────────────────────────────────────────────────────────────────────────────────────────────

/// Empty the entries of `[lo, hi)`; the frames go back after every core dropped them. How many frames.
fn clear(s: usize, lo: u64, hi: u64) -> u64 {
    let (mut va, mut n) = (lo, 0);
    while va < hi {
        let (some, any) = with(s, |p| {
            let (mut left, mut any) = (STEP, false);
            while va < hi && left > 0 && p.batch.len() < p.batch.capacity() {
                left -= 1;
                let Some(e) = leaf(s, va) else {
                    va = (va & !(PT - 1)) + PT;
                    continue;
                };
                let old = get(e);
                if old & 1 != 0 {
                    put(e, 0);
                    any = true;
                    if old & ADDR != p.sink {
                        p.batch.push(old & ADDR);
                    }
                }
                va += PG;
            }
            (p.batch.len() as u64, any)
        })
        .unwrap_or((0, false));
        n += some;
        if any {
            umem::flush(s);
            while with(s, |p| (0..64).map_while(|_| p.batch.pop()).map(give).count()).unwrap_or(0) != 0 {}
        }
        if va < hi {
            sched::yield_now();
        }
    }
    n
}

fn range(addr: u64, len: u64) -> Option<(u64, u64)> {
    let hi = addr.checked_add(len.checked_next_multiple_of(PG)?)?;
    (addr % PG == 0 && len != 0 && addr >= umem::AREA.0 && hi <= umem::AREA.1).then_some((addr, hi))
}
fn prot_ok(prot: u64) -> bool {
    prot & !(PROT_READ | PROT_WRITE | PROT_EXEC) == 0 && prot & (PROT_WRITE | PROT_EXEC) != PROT_WRITE | PROT_EXEC
}

/// `of` is asked at the end, when nothing here sleeps any more. `at`: the loader names the place.
fn map_region(s: usize, at: Option<u64>, len: u64, prot: u64, of: impl FnOnce() -> Result<Of, i64>) -> Result<u64, i64> {
    let len = len.checked_next_multiple_of(PG).filter(|l| *l != 0).ok_or(EINVAL)?;
    let _turn = Turn::take(s).ok_or(ENOMEM)?;
    list_room(s)?;
    let Some((Some(lo), sunk)) = with(s, |p| (at.map_or_else(|| p.hole(len), |a| p.free(a, a + len).then_some(a)), p.sunk)) else { return Err(ENOMEM) };
    let hi = lo + len;
    if prot != PROT_NONE {
        afford(s, len, lo, hi)?;
    }
    if sunk {
        clear(s, lo, hi); // the sink may lie in the hole
    }
    let of = of().inspect_err(|_| if prot != PROT_NONE { release(s, len) })?;
    with(s, |p| {
        let i = p.regions.partition_point(|x| x.hi <= lo);
        p.regions.insert(i, Region { lo, hi, prot, of });
        p.join(lo, hi);
    });
    Ok(lo)
}
fn answer(r: Result<u64, i64>) -> i64 {
    r.map_or_else(|e| e, |v| v as i64)
}

pub fn sys_map(addr: u64, len: u64, prot: u64) -> i64 {
    let Some(s) = umem::current() else { return EINVAL };
    if addr != 0 || !prot_ok(prot) {
        return EINVAL;
    }
    answer(map_region(s, None, len, prot, || Ok(Of::Zero)))
}

pub fn sys_map_file(h: u64, off: u64, len: u64, prot: u64) -> i64 {
    let Some(s) = umem::current() else { return EINVAL };
    if off % PG != 0 || len == 0 || !prot_ok(prot) {
        return EINVAL;
    }
    let u = match handle::Using::handle(umem::row(s), h, Vec::new()) {
        Ok(u) => u,
        Err(e) => return e,
    };
    let Some(f) = u.object().as_file() else { return EINVAL };
    let size = match f.may_map() {
        Ok(n) => n,
        Err(e) => return e,
    };
    // The last page begins before the file's end.
    if !off.checked_add(len).is_some_and(|end| (end - 1) & !(PG - 1) < size) {
        return EINVAL;
    }
    answer(map_region(s, None, len, prot, || match handle::get(umem::row(s), h) {
        Ok(o) if core::ptr::addr_eq(Arc::as_ptr(&o), u.object()) => Ok(Of::File(o, off)),
        _ => Err(EBADF), // another thread closed the number meanwhile
    }))
}

pub fn sys_unmap(addr: u64, len: u64) -> i64 {
    umem::current().map_or(EINVAL, |s| unmap(s, addr, len))
}
pub fn unmap(s: usize, addr: u64, len: u64) -> i64 {
    let Some((lo, hi)) = range(addr, len) else { return EINVAL };
    if let Err(e) = none(s, lo, hi, true) {
        return e;
    }
    // One at a time: what a region holds is dropped outside the lock.
    while let Some(Some(r)) = with(s, |p| p.find(lo).or_else(|| Some(p.regions.partition_point(|r| r.hi <= lo)).filter(|&i| i < p.regions.len() && p.regions[i].lo < hi)).map(|i| p.regions.remove(i))) {
        drop(r);
    }
    SPACES[s].turn.store(0, Release);
    0
}
/// Take the rights and the pages of `[lo, hi)` away. With `keep` the turn is still the caller's after it.
fn none(s: usize, lo: u64, hi: u64, keep: bool) -> Result<(), i64> {
    let turn = Turn::take(s).ok_or(ENOMEM)?;
    if with(s, |p| p.cover(lo, hi).is_some()) != Some(true) {
        return Err(EINVAL);
    }
    list_room(s)?;
    let (owed, stack) = with(s, |p| {
        let (mut owed, mut stack) = (0, false);
        for i in p.cut(lo, hi) {
            owed += p.regions[i].charge();
            stack |= matches!(p.regions[i].of, Of::Stack);
            p.regions[i].prot = PROT_NONE; // from here on a touch is refused
        }
        (owed, stack)
    })
    .unwrap_or((0, false));
    let n = clear(s, lo, hi);
    release(s, owed + if stack { n * PG } else { 0 });
    if keep {
        core::mem::forget(turn);
    }
    Ok(())
}

pub fn sys_protect(addr: u64, len: u64, prot: u64) -> i64 {
    let Some(s) = umem::current() else { return EINVAL };
    let Some((lo, hi)) = range(addr, len).filter(|_| prot_ok(prot)) else { return EINVAL };
    let r = if prot == PROT_NONE { none(s, lo, hi, false) } else { allow(s, lo, hi, prot) };
    with(s, |p| p.join(lo, hi));
    r.map_or_else(|e| e, |()| 0)
}
fn allow(s: usize, lo: u64, hi: u64, prot: u64) -> Result<(), i64> {
    let _turn = Turn::take(s).ok_or(ENOMEM)?;
    // What had no rights is paid for now.
    let new = with(s, |p| {
        let c = p.cover(lo, hi)?;
        Some(p.regions[c].iter().filter(|r| r.prot == PROT_NONE && !matches!(r.of, Of::Stack)).map(|r| r.hi.min(hi) - r.lo.max(lo)).sum::<u64>())
    });
    let Some(Some(new)) = new else { return Err(EINVAL) };
    list_room(s)?;
    afford(s, new, lo, hi)?;
    with(s, |p| p.cut(lo, hi));
    // Memory that becomes code is first nobody's to write, on every core; then it is made ready to run.
    let first = if prot & PROT_EXEC != 0 { PROT_READ } else { prot };
    set(s, lo, hi, first, prot);
    umem::flush(s);
    if first != prot {
        set(s, lo, hi, prot, prot);
    }
    Ok(())
}
/// Give the regions of `[lo, hi)` the rights `now`, and their pages with them; those that have `last` already keep it.
fn set(s: usize, lo: u64, hi: u64, now: u64, last: u64) {
    let mut va = lo;
    while va < hi {
        with(s, |p| {
            let Some(i) = p.find(va) else {
                va = hi;
                return;
            };
            let r = &mut p.regions[i];
            if r.prot == last && now != last {
                va = r.hi;
                return;
            }
            r.prot = now;
            let (end, (w, x)) = (r.hi.min(hi), rights(now));
            let mut left = if x { 64 } else { STEP };
            while va < end && left > 0 {
                left -= 1;
                let Some(e) = leaf(s, va) else {
                    va = (va & !(PT - 1)) + PT;
                    continue;
                };
                let old = get(e);
                if old & 1 != 0 && old & ADDR != p.sink {
                    if x {
                        umem::code_ready(old & ADDR);
                    }
                    put(e, umem::leaf(old & ADDR, w, x));
                }
                va += PG;
            }
            va = va.min(end);
        });
        if va < hi {
            sched::yield_now();
        }
    }
    umem::wrote();
}

// ── Filling pages ────────────────────────────────────────────────────────────────────────────────────────────────

enum Next {
    Done,
    No,
    /// The page is the file's: read it (its place in the file, its address) and look again.
    Read(ObjectRef, u64, u64),
    /// The sink lies here: it goes first.
    Sunk,
    /// The stack grows by this.
    Grow(u64, u64),
}

/// Put a frame at every empty entry of `[lo, hi)`. How many.
fn zeros(s: usize, lo: u64, hi: u64, w: bool, x: bool) -> u64 {
    let mut n = 0;
    for a in (lo..hi).step_by(PG as usize) {
        let Some(e) = leaf(s, a).filter(|e| get(*e) & 1 == 0) else { continue };
        let Some(f) = frame(s) else { break }; // paid for, and the pool is empty all the same
        if x {
            umem::code_ready(f);
        }
        umem::wrote();
        put(e, umem::leaf(f, w, x));
        n += 1;
    }
    umem::wrote();
    n
}

/// Make `va` usable, if the region gives these rights. Under the lock.
fn touch(s: usize, p: &mut Space, va: u64, write: bool, exec: bool) -> Next {
    let Some(r) = p.find(va).map(|i| &p.regions[i]) else { return Next::No };
    let (w, x) = rights(r.prot);
    if r.prot == PROT_NONE || (write && !w) || (exec && !x) {
        return Next::No;
    }
    let Some(e) = leaf(s, va) else { return Next::No };
    let old = get(e);
    if old & 1 != 0 {
        if old & ADDR == p.sink {
            return Next::Sunk;
        }
        // Another thread was first, or this core remembers older rights.
        put(e, umem::leaf(old & ADDR, w, x));
        umem::wrote();
        umem::flush_here(va);
        return Next::Done;
    }
    let (lo, hi) = (r.lo.max(va & !(AROUND - 1)), r.hi.min((va & !(AROUND - 1)) + AROUND));
    match &r.of {
        Of::File(o, off) => return Next::Read(o.clone(), off + (lo - r.lo), lo),
        Of::Stack => return Next::Grow(lo, hi),
        Of::Zero => zeros(s, lo, hi, w, x),
    };
    if get(e) & 1 != 0 { Next::Done } else { Next::No }
}

/// The stack's pages of `[lo, hi)` are asked for now. `false` = there is no memory for them.
fn grow(s: usize, lo: u64, hi: u64) -> bool {
    let most = (hi - lo) / PG;
    if charge(s, most * PG).is_err() {
        return false;
    }
    // None if another thread filled them, or took the stack's rights away: then the next look says so.
    let took = with(s, |p| match p.find(lo).map(|i| &p.regions[i]) {
        Some(r) if matches!(r.of, Of::Stack) && r.prot != PROT_NONE => {
            let (w, x) = rights(r.prot);
            Some(zeros(s, lo, hi.min(r.hi), w, x))
        }
        _ => None,
    });
    let took = took.flatten();
    release(s, (most - took.unwrap_or(0)) * PG);
    took != Some(0) || leaf(s, lo).is_some_and(|e| get(e) & 1 != 0)
}

/// Read the pages at `lo` (`off` in the file) and put them in, if the region is still that file's there. No lock is held
/// over the read; a disk that is busy is waited for in `diskwait`.
fn file_in(s: usize, o: ObjectRef, off: u64, lo: u64) -> bool {
    let Ok(u) = handle::Using::new(umem::row(s), o, Vec::new()) else { return false };
    let Some(f) = u.object().as_file() else { return false };
    match read_piece(f, off, AROUND as usize) {
        Ok((b, end)) => {
            place(s, u.object(), off, lo, &b, end);
            true
        }
        Err(e) => {
            serial_println!("[usermap] a file's page for {:#x} could not be read: {}", lo, e);
            false
        }
    }
}
/// `len` bytes at `off`, fewer only at the file's end, and whether that is where they end. A busy disk is waited for.
pub fn read_piece(f: &crate::fs::nativefile::OpenFile, off: u64, len: usize) -> Result<(Vec<u8>, bool), i64> {
    let t0 = crate::arch::ms();
    loop {
        match f.read_for_map(off, len) {
            Err(EAGAIN) if crate::arch::ms() - t0 < crate::fs::diskwait::BOUND_MS => sched::yield_now(),
            r => return r,
        }
    }
}
/// `end`: the file has no byte after `b`, so the rest of its last page is zeros.
fn place(s: usize, o: &dyn Object, off: u64, lo: u64, b: &[u8], end: bool) {
    for (i, part) in b.chunks(PG as usize).enumerate() {
        let (va, from) = (lo + i as u64 * PG, off + i as u64 * PG);
        if part.len() < PG as usize && !end {
            return;
        }
        with(s, |p| {
            let Some(r) = p.find(va).map(|k| &p.regions[k]) else { return };
            let same = matches!(&r.of, Of::File(f, at) if core::ptr::addr_eq(Arc::as_ptr(f), o) && at + (va - r.lo) == from);
            let Some(e) = leaf(s, va).filter(|e| same && r.prot != PROT_NONE && get(*e) & 1 == 0) else { return };
            let Some(f) = frame(s) else { return };
            let (w, x) = rights(r.prot);
            // SAFETY: the frame is ours alone until the entry names it.
            unsafe { core::ptr::copy_nonoverlapping(part.as_ptr(), f as *mut u8, part.len()) };
            if x {
                umem::code_ready(f);
            }
            umem::wrote();
            put(e, umem::leaf(f, w, x));
            umem::wrote();
        });
    }
}

/// Fill `va` for the running program, sleeping if it must. `false` = it has no such right there, or it could not be had.
fn fill(s: usize, va: u64, write: bool, exec: bool) -> bool {
    // A file that got shorter since it was mapped has no page to give: twice around is enough to see that.
    let mut reads = 0;
    loop {
        match with(s, |p| touch(s, p, va, write, exec)) {
            Some(Next::Done) => return true,
            Some(Next::No) | None => return false,
            Some(Next::Sunk) => {
                let Some(_turn) = Turn::take(s) else { return false };
                clear(s, va & !(PG - 1), (va & !(PG - 1)) + PG);
            }
            Some(Next::Grow(lo, hi)) => {
                if !grow(s, lo, hi) {
                    return false;
                }
            }
            Some(Next::Read(o, off, lo)) => {
                reads += 1;
                if reads > 2 || !file_in(s, o, off, lo) {
                    return false;
                }
            }
        }
    }
}

/// A program touched `va` and it was not there. `true` = it is now. The thread's own fault, on its kernel stack.
pub fn fault(va: u64, write: bool, exec: bool) -> bool {
    umem::holds(va) && umem::current().is_some_and(|s| fill(s, va, write, exec))
}

/// Is `[va, va + len)` memory of the running program with this right? Its pages are there on `true`. For a system call,
/// before it copies, with no lock held. A `len` of 0 asks about `va`'s page.
pub fn back(va: u64, len: u64, write: bool) -> bool {
    let (Some(s), Some(last)) = (umem::current(), va.checked_add(len.max(1) - 1)) else { return false };
    if !umem::holds(va) || !umem::holds(last) {
        return false;
    }
    let mut a = va & !(PG - 1);
    while a <= last {
        // The common case: a run of pages that are there, in one hold.
        let there = with(s, |p| {
            let mut n = a;
            if let Some(r) = p.find(a).map(|i| &p.regions[i]).filter(|r| r.prot != PROT_NONE && (!write || r.prot & PROT_WRITE != 0)) {
                let stop = r.hi.min(a + 512 * PG);
                while n < stop && n <= last && leaf(s, n).map(get).is_some_and(|v| v & 1 != 0 && v & ADDR != p.sink && umem::user(v, write)) {
                    n += PG;
                }
            }
            n
        });
        match there {
            Some(n) if n > a => a = n,
            _ if fill(s, a, write, false) => a += PG,
            _ => return false,
        }
    }
    true
}

/// The kernel touched `va` on behalf of the running program and it was not there: another thread changed the range after
/// [`back`]. `true` = the access can go on. Never sleeps; interrupts may be off.
pub fn kernel_fault(va: u64, write: bool) -> bool {
    let Some(s) = umem::current().filter(|_| umem::holds(va)) else { return false };
    with(s, |p| {
        let Some(e) = leaf(s, va) else { return false }; // `back` saw its table, and tables stay: a bug, not a race
        if get(e) & 1 == 0 {
            let zero = p.find(va).is_some_and(|i| p.regions[i].prot != PROT_NONE && matches!(p.regions[i].of, Of::Zero));
            if !zero || !matches!(touch(s, p, va, false, false), Next::Done) {
                p.sunk = true;
                put(e, umem::kernel_leaf(p.sink));
            }
        }
        if write && !umem::writable(get(e)) {
            // The page became read-only: the copy that was allowed before ends in it. The program's next touch puts its
            // rights back.
            put(e, umem::kernel_leaf(get(e) & ADDR));
        }
        umem::wrote();
        umem::flush_here(va);
        true
    })
    .unwrap_or(false)
}

// ── What the loader and the thread calls ask for ─────────────────────────────────────────────────────────────────

/// A program's first stack: `bytes` at the top of the area, over a page that is never mapped. The stack's top.
pub fn stack(s: usize, bytes: u64) -> Result<u64, i64> {
    let _turn = Turn::take(s).ok_or(ENOMEM)?;
    list_room(s)?;
    let hi = umem::AREA.1;
    // Half of the area at most; the rest is for maps.
    let lo = hi.checked_sub(bytes).filter(|_| bytes <= (umem::AREA.1 - umem::AREA.0) / 2).ok_or(ENOMEM)?;
    afford(s, 0, lo, hi)?;
    with(s, |p| {
        p.regions.push(Region { lo: lo - PG, hi: lo, prot: PROT_NONE, of: Of::Zero });
        p.regions.push(Region { lo, hi, prot: PROT_READ | PROT_WRITE, of: Of::Stack });
    });
    if grow(s, hi - AROUND, hi) { Ok(hi) } else { Err(ENOMEM) }
}
/// Where the stack of a program goes that declares `asked` bytes for it (PT_GNU_STACK): `Some(bytes)`, here, or `None`, the
/// ELF window, exactly as large as declared. Here goes one that says nothing, or `USER_STACK_MAX` or more: that was the
/// most there was to ask for, so who asked for it wants what there is.
pub fn main_stack(asked: u64) -> Option<u64> {
    let whole = asked.checked_next_multiple_of(PG).unwrap_or(u64::MAX);
    (asked == 0 || asked >= USER_STACK_MAX).then_some(whole.max(USER_STACK_MAIN))
}
/// The loader's maps, at the place the program is linked for.
pub fn zeros_at(s: usize, at: u64, len: u64, prot: u64) -> Result<u64, i64> {
    map_region(s, Some(at), len, prot, || Ok(Of::Zero))
}
pub fn file_at(s: usize, at: u64, len: u64, prot: u64, o: ObjectRef, off: u64) -> Result<u64, i64> {
    map_region(s, Some(at), len, prot, || Ok(Of::File(o, off)))
}
pub fn protect(s: usize, lo: u64, hi: u64, prot: u64) -> Result<(), i64> {
    allow(s, lo, hi, prot)
}
/// Write `bytes` into the program's memory at `va`, whatever the program itself may do there. For the loader, before the
/// program runs.
pub fn poke(s: usize, mut va: u64, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        let n = bytes.len().min((PG - va % PG) as usize);
        let (now, rest) = bytes.split_at(n);
        let put = |p: &mut Space| {
            let e = leaf(s, va).map(get).filter(|e| e & 1 != 0 && e & ADDR != p.sink)?;
            let pa = e & ADDR;
            // SAFETY: a page of this program, which its entry names, under the program's lock; `n` ends inside it.
            unsafe { core::ptr::copy_nonoverlapping(now.as_ptr(), (pa + va % PG) as *mut u8, n) };
            if p.find(va).is_some_and(|i| p.regions[i].prot & PROT_EXEC != 0) {
                umem::code_ready(pa);
            }
            Some(())
        };
        if with(s, put).flatten().is_none() {
            if !fill(s, va, false, false) {
                return false;
            }
            continue;
        }
        (va, bytes) = (va + n as u64, rest);
    }
    true
}
/// What the running program has at `va`, for the line that says how it ended.
pub fn word(va: u64) -> &'static str {
    umem::current()
        .and_then(|s| {
            with(s, |p| match p.find(va).map(|i| &p.regions[i]) {
                None => "no-map",
                Some(r) if matches!(r.of, Of::Stack) => "stack",
                Some(r) if r.prot == PROT_NONE && p.regions.iter().any(|t| t.lo == r.hi && matches!(t.of, Of::Stack)) => "stack-guard",
                Some(r) if r.prot == PROT_NONE => "map-no-rights",
                Some(r) if matches!(r.of, Of::File(..)) => "map-file",
                Some(_) => "map",
            })
        })
        .unwrap_or("none")
}
/// `(held now, the most at once)` for pages and tables, bytes.
pub fn held(s: usize) -> (u64, u64) {
    with(s, |p| (p.held, p.most)).unwrap_or((0, 0))
}
/// Is `[addr, addr + len)` whole pages, all of them mapped?
pub fn mapped(addr: u64, len: u64) -> bool {
    let (Some(s), Some((lo, hi))) = (umem::current(), range(addr, len)) else { return false };
    len % PG == 0 && with(s, |p| p.cover(lo, hi).is_some()) == Some(true)
}

// ── The end ──────────────────────────────────────────────────────────────────────────────────────────────────────

static GRAVES: crate::sync::Mutex<Option<Box<Space>>> = crate::sync::Mutex::new(None);
static BURY: sched::Semaphore = sched::Semaphore::new(0);
static BURIER: AtomicBool = AtomicBool::new(false);

/// The program is gone and no thread is left in it. Its tables leave the root here, and its books are closed; the frames
/// go back in a task of their own, because a program may leave gigabytes and interrupts may be off here.
pub fn slot_free(s: usize) {
    let Some(c) = SPACES.peek(s) else { return };
    c.turn.store(0, Release);
    let Some(mut b) = crate::arch::without_interrupts(|| c.space.lock().take()) else { return };
    for va in (umem::AREA.0..umem::AREA.1).step_by(GIB as usize) {
        let e = at(umem::root(s), va, 30);
        if get(e) & 1 != 0 {
            b.tops.push(get(e) & ADDR);
            put(e, 0);
        }
    }
    umem::wrote();
    if b.most >= 1 << 20 {
        serial_println!("[usermap] slot={} ended: the most it held at once was {} KiB, now {} KiB go back", s, b.most >> 10, b.held >> 10);
    }
    um::release_what(s, um::slot_pool(s), What::Heap, b.held);
    um::release_what(s, Pool::Heap, What::Table, b.list);
    crate::arch::without_interrupts(|| {
        let mut g = GRAVES.lock();
        b.next = g.take();
        *g = Some(b);
    });
    BURY.post();
}

fn sweeper_start() {
    if !BURIER.swap(true, AcqRel) {
        #[cfg(target_arch = "aarch64")]
        sched::spawn("memsweep", bury, 0, sched::CPU_AUTO);
        #[cfg(target_arch = "x86_64")]
        sched::spawn("memsweep", bury, 0, sched::CPU_AUTO, sched::PRIO_NORMAL);
    }
}

fn bury(_: usize) {
    while BURY.wait() {
        let Some(mut b) = crate::arch::without_interrupts(|| {
            let mut g = GRAVES.lock();
            let mut b = g.take()?;
            *g = b.next.take();
            Some(b)
        }) else {
            continue;
        };
        umem::flush_gone(); // a core may still remember tables of a root it last ran on
        for l2 in b.tops.drain(..) {
            for l3 in (0..512).map(|i| get(at(l2, i << 21, 21))).filter(|v| v & 1 != 0).map(|v| v & ADDR) {
                (0..512).map(|i| get(at(l3, i << 12, 12))).filter(|v| v & 1 != 0 && v & ADDR != b.sink).for_each(|v| give(v & ADDR));
                give(l3);
                sched::yield_now();
            }
            give(l2);
        }
        b.batch.drain(..).for_each(give);
        give(b.sink);
        drop(b); // and with it the files it had mapped
        if crate::fs::openobj::REAP_PENDING.load(Acquire) {
            crate::fs::openobj::reap();
        }
    }
}
