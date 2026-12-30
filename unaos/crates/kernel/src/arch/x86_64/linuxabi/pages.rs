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
//! * **Never a stale byte.** UnaFS writes a file's data to new blocks and then flips the root. While the root generation is the
//!   one the file was last looked at under, nothing on the volume has changed. When it is another, the file's record is read
//!   again: the same blocks, size and stamps are the same bytes; anything else drops the file's pages. Blocks could in
//!   principle be freed and come back with other bytes under the same stamp only within the second of a stamp, so a file is
//!   not kept until its stamps are [`SETTLED`] seconds old, and one with no stamp is not kept at all. While changes are staged
//!   (made, not yet committed) the generation says nothing, and the record is read at every ask.
//! * At most a quarter of the pool, and nothing more once less than a quarter of it is free; a process that finds no frame
//!   takes the cache's ([`give_back`]) before it is refused.

use super::{cow, vm, PAGE};
use crate::fs::openobj::{ObjKey, ObjRef};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Pages of one read.
const RUN: u64 = 16;
/// Seconds a file's stamps must be old.
const SETTLED: u64 = 3;

/// `tests selfbuild7` measures with and without.
static ON: AtomicBool = AtomicBool::new(true);

pub static HITS: AtomicU64 = AtomicU64::new(0);
pub static READS: AtomicU64 = AtomicU64::new(0);
/// Asks this cache did not serve: the volume or the record did not answer, the stamps are too young or none, the file changed
/// under the read or no frame was free; and the asks made while changes were staged.
pub static NOT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn no(why: usize) -> Got {
    NOT[why].fetch_add(1, Relaxed);
    Got::No
}

/// Pages let go: evicted, their file changed, their file young; and pages read that were not kept.
static GONE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// What a file was when its pages were read: equal = the same bytes.
#[derive(Clone, PartialEq)]
struct Look {
    chunks: ::unafs::ExtentList,
    size: u64,
    ctime: u64,
    mtime: u64,
}

struct Kept {
    look: Look,
    /// The root generation `look` was last seen true under.
    root: Option<u64>,
    pages: BTreeMap<u64, u64>,
    used: u64,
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

/// The root generation, `None` while changes are staged or the volume does not answer.
pub fn root() -> Option<u64> {
    crate::fs::unafs::with_unafs_read(|fs| (!fs.has_staged()).then(|| fs.root_generation())).ok().flatten()
}

/// The file `id` as it is now, with the root generation of the same hold.
fn look(id: u64) -> Option<(Look, Option<u64>)> {
    let _cost = super::cost::span(super::cost::LOOK);
    crate::fs::unafs::with_unafs_read(|fs| {
        let i = fs.read_inode(id).ok()?;
        Some((Look { chunks: i.chunks, size: i.size, ctime: i.ctime, mtime: i.mtime }, (!fs.has_staged()).then(|| fs.root_generation())))
    })
    .ok()
    .flatten()
}

fn settled(l: &Look) -> bool {
    let newest = l.ctime.max(l.mtime);
    // `dev::now_ms` keeps the last reading: a clock whose lock is held for a moment does not make an old file young.
    l.mtime != 0 && super::dev::now_ms(0) / 1000 >= newest.saturating_add(SETTLED)
}

impl Cache {
    /// A page of `id` as `root` has it, with a hold for the caller.
    fn hit(&mut self, id: u64, ok: impl Fn(&Kept) -> bool, page: u64) -> Option<Got> {
        self.clock += 1;
        let k = self.files.get_mut(&id).filter(|k| ok(k))?;
        k.used = self.clock;
        if page * PAGE >= k.look.size {
            return Some(Got::Eof);
        }
        let f = *k.pages.get(&page)?;
        cow::share(f);
        Some(Got::Page(f))
    }

    /// Up to `n` frames nobody maps, from the files longest unused.
    fn take(&mut self, n: usize, out: &mut Vec<u64>) {
        let mut order: Vec<(u64, u64)> = self.files.iter().map(|(id, k)| (k.used, *id)).collect();
        order.sort_unstable();
        for (_, id) in order {
            let Some(k) = self.files.get_mut(&id) else { continue };
            let idle: Vec<u64> = k.pages.iter().filter(|(_, f)| cow::holders(**f) == 1).map(|(p, _)| *p).take(n - out.len()).collect();
            for p in idle {
                out.extend(k.pages.remove(&p));
                self.pages -= 1;
            }
            if k.pages.is_empty() {
                self.files.remove(&id);
            }
            if out.len() >= n {
                return;
            }
        }
    }

    /// Forget file `id`; its frames are the caller's to give back.
    fn forget(&mut self, id: u64) -> Vec<u64> {
        let old: Vec<u64> = self.files.remove(&id).map_or(Vec::new(), |k| k.pages.into_values().collect());
        self.pages -= old.len() as u64;
        old
    }
}

fn free(frames: Vec<u64>) {
    frames.into_iter().for_each(vm::free_frame);
}

/// Give frames nobody maps back to the pool. `false` = there were none.
pub fn give_back() -> bool {
    let mut out = Vec::new();
    cache(|c| c.take(256, &mut out));
    let any = !out.is_empty();
    GONE[0].fetch_add(out.len() as u64, Relaxed);
    free(out);
    any
}

/// Page `off / 4096` of the file `pin` holds.
pub fn page(pin: &ObjRef, off: u64) -> Result<Got, crate::fs::vfs::VfsError> {
    let ObjKey::Native(id) = pin.key else { return Ok(Got::No) };
    if !ON.load(Relaxed) {
        return Ok(Got::No);
    }
    let at = off / PAGE;
    let now = root();
    if let Some(g) = cache(|c| c.hit(id, |k| now.is_some() && k.root == now, at)) {
        HITS.fetch_add(1, Relaxed);
        return Ok(g);
    }
    if now.is_none() {
        NOT[3].fetch_add(1, Relaxed);
    }
    let Some((seen, now)) = look(id) else { return Ok(no(0)) };
    // A file that is still what it was when its first page was kept was old enough then.
    if !cache(|c| c.files.get(&id).is_some_and(|k| k.look == seen)) && !settled(&seen) {
        let old = cache(|c| c.forget(id));
        GONE[2].fetch_add(old.len() as u64, Relaxed);
        free(old);
        return Ok(no(1));
    }
    let size = seen.size;
    let (hit, old) = cache(|c| {
        let mut old = Vec::new();
        if c.files.get(&id).is_some_and(|k| k.look != seen) {
            old = c.forget(id);
        }
        c.files.entry(id).or_insert_with(|| Kept { look: seen.clone(), root: now, pages: BTreeMap::new(), used: 0 }).root = now;
        (c.hit(id, |k| k.look == seen, at), old)
    });
    GONE[1].fetch_add(old.len() as u64, Relaxed);
    free(old);
    if let Some(g) = hit {
        HITS.fetch_add(1, Relaxed);
        return Ok(g);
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
    // The bytes are this look's only if the file is still what it was.
    if bytes.len() != want || ((now.is_none() || root() != now) && look(id).is_none_or(|(l, _)| l != seen)) {
        return Ok(no(2));
    }
    let (cap, floor) = (vm::pool_total() / 4, crate::frames::pool_total() / 4);
    let mut mine = None;
    for (i, b) in bytes.chunks(PAGE as usize).enumerate() {
        if cache(|c| c.pages) >= cap || crate::frames::free_bytes() < floor {
            if !give_back() {
                break;
            }
        }
        let Some(f) = vm::pool_alloc() else { break };
        // SAFETY: `f` is a fresh, zeroed frame of the pool that only this call knows, reached through the identity map as every
        // frame `populate` fills; `b` is at most one page.
        unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), f as *mut u8, b.len()) };
        let kept = cache(|c| {
            let Some(k) = c.files.get_mut(&id).filter(|k| k.look == seen) else { return false };
            if k.pages.contains_key(&(at + i as u64)) {
                return false; // another thread read it meanwhile
            }
            k.pages.insert(at + i as u64, f);
            c.pages += 1;
            if i == 0 {
                cow::share(f);
            }
            true
        });
        if !kept {
            GONE[3].fetch_add(1, Relaxed);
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
        "[linuxabi] kept pages: what={} files={} pages={} hits={} reads={} no_record={} young={} changed={} staged_asks={} name_hits={} evicted={} dropped_changed={} dropped_young={} not_kept={} free_mib={} floor_mib={}",
        what, files, pages, n(&HITS), n(&READS), n(&NOT[0]), n(&NOT[1]), n(&NOT[2]), n(&NOT[3]), n(&super::names::HITS),
        n(&GONE[0]), n(&GONE[1]), n(&GONE[2]), n(&GONE[3]), crate::frames::free_bytes() >> 20, crate::frames::pool_total() >> 22
    );
}

/// `(files, pages)` kept now.
pub fn kept() -> (usize, u64) {
    cache(|c| (c.files.len(), c.pages))
}
