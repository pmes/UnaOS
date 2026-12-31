// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHARTER: Kernel — driver
//!
//! SELFBUILD7 (LEDGER SR10795) — the pages of mapped files, kept between faults, processes and runs. A compiler maps a
//! 301 MB library and touches most of it; without this every process read every page from the disk again.
//!
//! * Files of the UnaFS volume only, `MAP_PRIVATE` only. A page is read once, in a run of [`RUN`], into a frame of the pool;
//!   an address space maps the frame itself, read-only and copy-on-write (`cow.rs`), so the first store makes the program's
//!   own copy and the kept frame never changes. The cache is one more holder of the frame.
//! * **Never a stale byte.** Every change of a file of the volume, whoever makes it (a Linux program, a native one, the kernel's
//!   own savers), passes one place in the file system, which numbers it (`unafs::UnaFS::change_of`). The bytes are kept under the
//!   number they were read at, and used only while the file still has that number: a write ends them, and nothing is
//!   concluded from blocks, length or time. What the open transaction may be changing is not kept. The memory of a changed file
//!   goes at the next ask for it, or as the longest unused.
//! * At most a quarter of the pool, and nothing more once less than a quarter of it is free; a process that finds no frame
//!   takes the cache's ([`give_back`]) before it is refused.

use super::{cow, vm, PAGE};
use crate::fs::openobj::{ObjKey, ObjRef};
use alloc::collections::BTreeMap;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Pages of one read.
const RUN: u64 = 16;

/// `tests selfbuild7` measures with and without.
static ON: AtomicBool = AtomicBool::new(true);

pub static HITS: AtomicU64 = AtomicU64::new(0);
pub static READS: AtomicU64 = AtomicU64::new(0);
/// Asks this cache did not serve: the volume did not answer, the open transaction may hold a change of the file, the file changed
/// under the read or no frame was free.
pub static NOT: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn no(why: usize) -> Got {
    NOT[why].fetch_add(1, Relaxed);
    Got::No
}

/// Pages let go: evicted, their file changed; and pages read that were not kept.
static GONE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

struct Kept {
    /// The number of the file's last change when its pages were read.
    change: u64,
    size: u64,
    pages: BTreeMap<u64, u64>,
    used: u64,
    /// Where [`Cache::take`] goes on in it; `u64::MAX` = it has been through.
    next: u64,
}

struct Cache {
    files: BTreeMap<u64, Kept>,
    pages: u64,
    clock: u64,
}

static CACHE: crate::sync::Mutex<Cache> = crate::sync::Mutex::new(Cache { files: BTreeMap::new(), pages: 0, clock: 0 });

fn cache<R>(f: impl FnOnce(&mut Cache) -> R) -> R {
    x86_64::instructions::interrupts::without_interrupts(|| f(&mut CACHE.lock()))
}

pub enum Got {
    /// The page: one hold on it is the caller's, given back by `vm::free_frame`.
    Page(u64),
    /// The file ends before it.
    Eof,
    /// Not a page this cache keeps: read it as before.
    No,
}

/// What the volume as a whole is now: its view and root generation; `None` while changes are staged or it does not answer.
pub fn root() -> Option<(u64, u64)> {
    crate::fs::unafs::with_unafs_read(|fs| (!fs.has_staged()).then(|| (fs.view_number(), fs.root_generation()))).ok().flatten()
}

/// The number of the last change of the file `id`; `true` = the open transaction may hold another.
fn change(id: u64) -> Option<(u64, bool)> {
    crate::fs::unafs::with_unafs_read(|fs| fs.change_of(id)).ok()
}

/// The length of the file `id`, with its number of the same hold.
fn look(id: u64) -> Option<(u64, (u64, bool))> {
    let _cost = super::cost::span(super::cost::LOOK);
    crate::fs::unafs::with_unafs_read(|fs| {
        let size = fs.read_inode(id).ok()?.size;
        Some((size, fs.change_of(id)))
    })
    .ok()
    .flatten()
}

impl Cache {
    /// A page of `id` as its change `now` left it, with a hold for the caller.
    fn hit(&mut self, id: u64, now: u64, page: u64) -> Option<Got> {
        self.clock += 1;
        let k = self.files.get_mut(&id).filter(|k| k.change == now)?;
        k.used = self.clock;
        if page * PAGE >= k.size {
            return Some(Got::Eof);
        }
        let f = *k.pages.get(&page)?;
        cow::share(f).then_some(Got::Page(f))
    }

    /// Take frames nobody maps into `out`, from the files longest unused. One call looks at no more than [`LOOKS`] pages and allocates
    /// nothing: it goes on where the one before it stopped. `true` = that was the last page; the next call begins again.
    fn take(&mut self, out: &mut [u64; 256], n: &mut usize) -> bool {
        let mut looks = LOOKS;
        while let Some((id, k)) = self.files.iter_mut().filter(|(_, k)| k.next != u64::MAX).min_by_key(|(_, k)| k.used) {
            let id = *id;
            loop {
                if looks == 0 || *n == out.len() {
                    return false;
                }
                looks -= 1;
                let Some((page, f)) = k.pages.range(k.next..).next().map(|(p, f)| (*p, *f)) else {
                    k.next = u64::MAX;
                    break;
                };
                k.next = page + 1;
                if cow::holders(f) == 1 {
                    k.pages.remove(&page);
                    cow::keep(f, false);
                    out[*n] = f;
                    *n += 1;
                    self.pages -= 1;
                }
            }
            if k.pages.is_empty() {
                self.files.remove(&id);
            }
        }
        self.files.values_mut().for_each(|k| k.next = 0);
        true
    }

    /// Some pages of `id` that are not of its change `now` into `out`, the caller's to give back; the file is forgotten with the last.
    fn forget(&mut self, id: u64, now: u64, out: &mut [u64; 256]) -> usize {
        let Some(k) = self.files.get_mut(&id).filter(|k| k.change != now) else { return 0 };
        let mut n = 0;
        while n < out.len() && let Some((_, f)) = k.pages.pop_first() {
            cow::keep(f, false);
            out[n] = f;
            n += 1;
        }
        if k.pages.is_empty() {
            self.files.remove(&id);
        }
        self.pages -= n as u64;
        n
    }
}

/// The kept pages of `id` that its change `now` made old go, with rests: the file may be gigabytes (SR10978).
fn forget(id: u64, now: u64) {
    let (mut out, mut pace) = ([0u64; 256], super::space::Pace::default());
    loop {
        let n = cache(|c| c.forget(id, now, &mut out));
        out[..n].iter().for_each(|f| vm::free_frame(*f));
        GONE[1].fetch_add(n as u64, Relaxed);
        if n < out.len() {
            return;
        }
        if pace.due(n as u64 * super::space::Pace::GIVEN) {
            crate::fs::diskwait::breathe();
        }
    }
}

/// Pages kept of the object `key`.
#[cfg(feature = "witness")]
pub fn kept_of(key: &ObjKey) -> usize {
    let ObjKey::Native(id) = key else { return 0 };
    cache(|c| c.files.get(id).map_or(0, |k| k.pages.len()))
}

/// Pages one hold of the cache's lock looks at.
const LOOKS: usize = 4096;

/// Give frames nobody maps back to the pool, some hundred at most. `false` = there were none. Needs no memory, and the caller holds no
/// lock that a page's release takes (`FRAMES`, `BUDGET`), nor one that is spun for.
pub fn give_back() -> bool {
    if cow::idle() == 0 {
        return false; // not found out by a walk over all of them (SR10956)
    }
    let mut out = [0u64; 256];
    let (mut ends, mut looks) = (0, 0);
    // From where the last call stopped to the end, then once from the start.
    while ends < 2 {
        let mut n = 0;
        ends += cache(|c| c.take(&mut out, &mut n)) as u32;
        if n > 0 {
            GONE[0].fetch_add(n as u64, Relaxed);
            out[..n].iter().for_each(|f| vm::free_frame(*f));
            return true;
        }
        looks += 1;
        if looks % 4 == 0 {
            crate::fs::diskwait::breathe(); // gigabytes may be kept (SR10956)
        }
    }
    false
}

/// The bytes of kept pages that nobody maps: what [`give_back`] can give. A mapped one stays until its program ends or lets go of it.
pub fn idle_bytes() -> u64 {
    cow::idle() * PAGE
}

/// Page `off / 4096` of the file `pin` holds.
pub fn page(pin: &ObjRef, off: u64) -> Result<Got, crate::fs::vfs::VfsError> {
    let ObjKey::Native(id) = pin.key else { return Ok(Got::No) };
    if !ON.load(Relaxed) {
        return Ok(Got::No);
    }
    let at = off / PAGE;
    let Some((now, _)) = change(id) else { return Ok(no(0)) };
    if let Some(g) = cache(|c| c.hit(id, now, at)) {
        HITS.fetch_add(1, Relaxed);
        return Ok(g);
    }
    let Some((size, (now, open))) = look(id) else { return Ok(no(0)) };
    forget(id, now);
    if open {
        return Ok(no(1));
    }
    if at * PAGE >= size {
        return Ok(Got::Eof);
    }
    // The run that holds the page, from the page on, up to the next one kept.
    let last = (at - at % RUN + RUN).min(size.div_ceil(PAGE));
    let end = cache(|c| c.files.get(&id).and_then(|k| k.pages.range(at..last).next().map(|(p, _)| *p))).unwrap_or(last);
    let want = (size.min(end * PAGE) - at * PAGE) as usize;
    let bytes = {
        let _cost = super::cost::span(super::cost::READ);
        super::filewait::read_page(pin, at * PAGE, want)?
    };
    READS.fetch_add(1, Relaxed);
    // The bytes are this change's only if no other came while they were read.
    if bytes.len() != want || change(id) != Some((now, false)) {
        return Ok(no(2));
    }
    let t = crate::frames::pool_total();
    let (cap, floor) = (vm::pool_total() / 4, (t / 4).max(2 * crate::usermem::reserve(t)));
    let mut mine = None;
    for (i, b) in bytes.chunks(PAGE as usize).enumerate() {
        if cache(|c| c.pages) >= cap || crate::frames::free_bytes() < floor {
            if !give_back() {
                break;
            }
        }
        if vm::heap_low() {
            break; // the list of kept pages is on the kernel heap (SR10809)
        }
        let Some(f) = vm::pool_alloc() else { break };
        // SAFETY: `f` is a fresh, zeroed frame of the pool that only this call knows, reached through the identity map as every
        // frame `populate` fills; `b` is at most one page.
        unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), f as *mut u8, b.len()) };
        let kept = cache(|c| {
            let k = c.files.entry(id).or_insert_with(|| Kept { change: now, size, pages: BTreeMap::new(), used: 0, next: 0 });
            if k.change != now {
                return false;
            }
            if k.pages.contains_key(&(at + i as u64)) {
                return false; // another thread read it meanwhile
            }
            if i == 0 && !cow::share(f) {
                return false;
            }
            k.pages.insert(at + i as u64, f);
            cow::keep(f, true);
            c.pages += 1;
            true
        });
        if !kept {
            GONE[2].fetch_add(1, Relaxed);
        }
        if i == 0 {
            mine = Some(f); // kept or not, this hold is the caller's
        } else if !kept {
            vm::free_frame(f);
        }
    }
    Ok(mine.map_or_else(|| no(2), Got::Page))
}

/// Keep pages from now on, or stop; nothing is kept right after either.
#[cfg(feature = "witness")]
pub fn keep(on: bool) {
    ON.store(on, Relaxed);
    while give_back() {}
}

/// What the cache did since boot, in words.
pub fn say(what: &str) {
    let n = |a: &AtomicU64| a.load(Relaxed);
    let (files, pages) = kept();
    serial_println!(
        "[linuxabi] kept pages: what={} files={} pages={} hits={} reads={} no_answer={} open={} changed={} name_hits={} evicted={} dropped_changed={} not_kept={} free_mib={}",
        what, files, pages, n(&HITS), n(&READS), n(&NOT[0]), n(&NOT[1]), n(&NOT[2]), n(&super::names::HITS),
        n(&GONE[0]), n(&GONE[1]), n(&GONE[2]), crate::frames::free_bytes() >> 20
    );
}

/// `(files, pages)` kept now.
pub fn kept() -> (usize, u64) {
    cache(|c| (c.files.len(), c.pages))
}
