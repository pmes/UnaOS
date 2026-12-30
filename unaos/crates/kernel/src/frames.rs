// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// CHARTER: Kernel — shared-core (physical frames, both arches)
//
// BIGWIN F1 — the kernel's physical-frames allocator, both arches.
//
// The pool is the RAM the board reports, less every range the kernel or the firmware already owns (the per-board `cut=`
// list), kept as whole 2 MiB granules: at most 32 sorted, disjoint ranges, at most 65,536 granules (128 GiB). State is
// two granule bitmaps in `.bss` (`USED`: taken whole or split; `SPLIT`: split into 4 KiB pages) and, for a split
// granule, a map in the granule's own first page (`bits`, `free`, `magic`). Pages come from the TOP (the highest split
// granule with room, else split the highest free granule); runs of >= 2 MiB are whole granules, first fit from the
// BOTTOM, never across a range boundary. A split granule whose pages all come back re-joins: its bits clear and it is
// whole and free again.
//
// RULE: `alloc_page` and `alloc_run` hand out memory NOT zeroed, and page 0 of a re-joined granule keeps the old map
// bytes. Any memory that reaches ring 3 must come through `alloc_page_zeroed` or `zero_run`.
//
// Never DMA: `dma.rs` allocates from the heap and never calls this module (on aarch64 `dma_bus` answers `None` outside
// the heap). One lock, `FRAMES`, always taken inside `arch::without_interrupts`; nothing is called and nothing is
// allocated under it, and zeroing happens after it is dropped. `RANGES` is written once in `init` and published by the
// Release store of `N_RANGES`; `contains` reads it without the lock.
//
// Call order (main.rs, one line): `frames::stage(&*boot_info)` BEFORE `memory::init` consumes boot_info, then
// `frames::init()` after the heap is up. `init` is idempotent (the Orin calls it from `tegra_early_stop`).

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use unaos_boot_info::BootInfo;

const GRANULE: u64 = 2 << 20;
const PAGE: u64 = 4096;
const MAX_RANGES: usize = 32;
const MAX_GRANULES: usize = 65_536;
const WORDS: usize = MAX_GRANULES / 64;
const MAP_MAGIC: u32 = 0x4753_5246; // 'FRSG' — a debug aid; SPLIT is the only thing decisions read
const PAGES_PER: u32 = (GRANULE / PAGE) as u32; // 512; page 0 is the map, 1..=511 are handed out
const RAW_MAX: usize = 64; // working ranges before the final round-in / merge

#[derive(Clone, Copy, PartialEq)]
pub enum Source { None = 0, Uefi = 1, Dtb = 2, Mailbox = 3 }

impl Source {
    fn name(self) -> &'static str {
        match self { Source::None => "none", Source::Uefi => "uefi", Source::Dtb => "dtb", Source::Mailbox => "mailbox" }
    }
}

/// A contiguous allocation: whole granules (`granules > 0`) or pages of one split granule (`pages > 0`), never both.
/// Not `Copy`: `free_run` takes it by value, so a run is given back once.
pub struct Run { pa: u64, granules: u32, pages: u32 }

struct Shared<T>(UnsafeCell<T>);
unsafe impl<T> Sync for Shared<T> {}

static RANGES: Shared<[(u64, u64, u32); MAX_RANGES]> = Shared(UnsafeCell::new([(0, 0, 0); MAX_RANGES]));
static N_RANGES: AtomicUsize = AtomicUsize::new(0);
static N_GRANULES: AtomicUsize = AtomicUsize::new(0);
static USED: Shared<[u64; WORDS]> = Shared(UnsafeCell::new([0; WORDS]));
static SPLIT: Shared<[u64; WORDS]> = Shared(UnsafeCell::new([0; WORDS]));
static FREE_BYTES: AtomicU64 = AtomicU64::new(0);
static TOTAL_BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE_PAGES: AtomicU64 = AtomicU64::new(0);
static SOURCE: AtomicU8 = AtomicU8::new(0);
static INIT_DONE: AtomicBool = AtomicBool::new(false);
static FRAMES: crate::sync::Mutex<()> = crate::sync::Mutex::new(());

/// The map in a split granule's first page (identity-addressed).
#[repr(C)]
struct Map { bits: [u64; 8], free: u32, magic: u32 }

// ---------------------------------------------------------------------------------------------------------------
// Ranges and bitmaps
// ---------------------------------------------------------------------------------------------------------------

fn ranges() -> &'static [(u64, u64, u32)] {
    let n = N_RANGES.load(Ordering::Acquire);
    unsafe { &(&*RANGES.0.get())[..n] }
}

/// `pa` lies inside a pool range (lock-free; false before `init`).
pub fn contains(pa: u64) -> bool {
    ranges().iter().any(|&(b, e, _)| pa >= b && pa < e)
}

fn granule_of(pa: u64) -> Option<usize> {
    ranges().iter().find(|&&(b, e, _)| pa >= b && pa < e).map(|&(b, _, f)| f as usize + ((pa - b) / GRANULE) as usize)
}

fn granule_pa(g: usize) -> u64 {
    for &(b, e, f) in ranges() {
        let cnt = ((e - b) / GRANULE) as usize;
        if g >= f as usize && g < f as usize + cnt {
            return b + (g - f as usize) as u64 * GRANULE;
        }
    }
    0
}

/// The [first, end) granule indices of the range holding granule `g`.
fn range_span(g: usize) -> (usize, usize) {
    for &(b, e, f) in ranges() {
        let end = f as usize + ((e - b) / GRANULE) as usize;
        if g >= f as usize && g < end {
            return (f as usize, end);
        }
    }
    (0, 0)
}

struct St { used: &'static mut [u64; WORDS], split: &'static mut [u64; WORDS] }

impl St {
    fn used(&self, g: usize) -> bool { self.used[g / 64] >> (g % 64) & 1 != 0 }
    fn split(&self, g: usize) -> bool { self.split[g / 64] >> (g % 64) & 1 != 0 }
    fn set(bm: &mut [u64; WORDS], g: usize, on: bool) {
        if on { bm[g / 64] |= 1 << (g % 64) } else { bm[g / 64] &= !(1 << (g % 64)) }
    }
}

fn locked<R>(f: impl FnOnce(&mut St) -> R) -> R {
    crate::arch::without_interrupts(|| {
        let _g = FRAMES.lock();
        let mut st = unsafe { St { used: &mut *USED.0.get(), split: &mut *SPLIT.0.get() } };
        f(&mut st)
    })
}

fn map(g: usize) -> *mut Map {
    granule_pa(g) as *mut Map
}

fn page_free(m: *mut Map, k: u32) -> bool {
    unsafe { (*m).bits[(k / 64) as usize] >> (k % 64) & 1 == 0 }
}

fn page_mark(m: *mut Map, k: u32, taken: bool) {
    unsafe {
        let w = &mut (*m).bits[(k / 64) as usize];
        if taken { *w |= 1 << (k % 64) } else { *w &= !(1 << (k % 64)) }
    }
}

/// Under the lock: split free granule `g` into pages (writes the map, then SPLIT and USED). Costs the map page.
fn split_granule(st: &mut St, g: usize) {
    let m = map(g);
    unsafe {
        (*m).bits = [0; 8];
        (*m).bits[0] = 1;
        (*m).free = PAGES_PER - 1;
        (*m).magic = MAP_MAGIC;
    }
    St::set(st.split, g, true);
    St::set(st.used, g, true);
    FREE_BYTES.fetch_sub(PAGE, Ordering::Relaxed);
}

/// The highest start page `k >= 1` of `n` contiguous free pages in map `m`.
fn find_pages(m: *mut Map, n: u32) -> Option<u32> {
    if unsafe { (*m).free } < n {
        return None;
    }
    let mut run = 0u32;
    let mut k = PAGES_PER - 1;
    while k >= 1 {
        if page_free(m, k) {
            run += 1;
            if run == n {
                return Some(k);
            }
        } else {
            run = 0;
        }
        k -= 1;
    }
    None
}

/// Under the lock: `n` (1..=511) contiguous pages from the top; returns the lowest page's PA.
fn take_pages(st: &mut St, n: u32) -> Option<u64> {
    let ng = N_GRANULES.load(Ordering::Relaxed);
    let mut hit: Option<(usize, u32)> = None;
    'scan: for w in (0..WORDS).rev() {
        let mut bits = st.split[w];
        while bits != 0 {
            let b = 63 - bits.leading_zeros() as usize;
            let g = w * 64 + b;
            if g < ng {
                if let Some(k) = find_pages(map(g), n) {
                    hit = Some((g, k));
                    break 'scan;
                }
            }
            bits &= !(1u64 << b);
        }
    }
    if hit.is_none() {
        let g = (0..ng).rev().find(|&g| !st.used(g))?;
        split_granule(st, g);
        hit = Some((g, PAGES_PER - n));
    }
    let (g, k) = hit?;
    let m = map(g);
    for p in k..k + n {
        page_mark(m, p, true);
    }
    unsafe { (*m).free -= n };
    FREE_BYTES.fetch_sub(n as u64 * PAGE, Ordering::Relaxed);
    LIVE_PAGES.fetch_add(n as u64, Ordering::Relaxed);
    Some(granule_pa(g) + k as u64 * PAGE)
}

/// Under the lock: `n` consecutive free granules inside one range, first fit from the bottom.
fn take_granules(st: &mut St, n: u32) -> Option<u64> {
    let n = n as usize;
    for &(b, e, f) in ranges() {
        let (f, end) = (f as usize, f as usize + ((e - b) / GRANULE) as usize);
        let mut run = 0usize;
        for g in f..end {
            if st.used(g) { run = 0; continue; }
            run += 1;
            if run == n {
                let first = g + 1 - n;
                for x in first..=g {
                    St::set(st.used, x, true);
                }
                FREE_BYTES.fetch_sub(n as u64 * GRANULE, Ordering::Relaxed);
                LIVE_PAGES.fetch_add(n as u64 * PAGES_PER as u64, Ordering::Relaxed);
                return Some(granule_pa(first));
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
enum Why { Align = 0, Whole = 1, Map = 2, Double = 3 }

const WHY: [&str; 4] = ["align", "whole", "map", "double"];
static BAD_SAID: [AtomicBool; 4] = [AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false)];
static FOREIGN_SAID: AtomicBool = AtomicBool::new(false);

fn say_bad(pa: u64, why: Why) {
    if !BAD_SAID[why as usize].swap(true, Ordering::AcqRel) {
        serial_println!("[frames] free-bad pa={:#x} why={}", pa, WHY[why as usize]);
    }
}

fn say_foreign(pa: u64) {
    if !FOREIGN_SAID.swap(true, Ordering::AcqRel) {
        serial_println!("[frames] free-foreign pa={:#x}", pa);
    }
}

/// Under the lock: give back `n` pages starting at `pa` (validated before anything changes); re-join at 511 free.
fn release_pages(st: &mut St, pa: u64, n: u32) -> Result<(), Why> {
    let g = granule_of(pa).ok_or(Why::Double)?;
    if !st.split(g) {
        return Err(Why::Whole);
    }
    let k = ((pa - granule_pa(g)) / PAGE) as u32;
    if k == 0 {
        return Err(Why::Map);
    }
    let m = map(g);
    if k + n > PAGES_PER || (k..k + n).any(|p| page_free(m, p)) {
        return Err(Why::Double);
    }
    for p in k..k + n {
        page_mark(m, p, false);
    }
    let free = unsafe { (*m).free += n; (*m).free };
    FREE_BYTES.fetch_add(n as u64 * PAGE, Ordering::Relaxed);
    LIVE_PAGES.fetch_sub(n as u64, Ordering::Relaxed);
    if free == PAGES_PER - 1 {
        // Re-join: only the map page is left; the granule is whole and free again.
        unsafe { (*m).magic = 0 };
        St::set(st.split, g, false);
        St::set(st.used, g, false);
        FREE_BYTES.fetch_add(PAGE, Ordering::Relaxed);
    }
    Ok(())
}

/// Under the lock: give back `n` whole granules starting at `pa` (all checked taken first).
fn release_granules(st: &mut St, pa: u64, n: u32) -> Result<(), Why> {
    let g = granule_of(pa).ok_or(Why::Double)?;
    let (_, end) = range_span(g);
    let n = n as usize;
    if g + n > end || (g..g + n).any(|x| !st.used(x) || st.split(x)) {
        return Err(Why::Double);
    }
    for x in g..g + n {
        St::set(st.used, x, false);
    }
    FREE_BYTES.fetch_add(n as u64 * GRANULE, Ordering::Relaxed);
    LIVE_PAGES.fetch_sub(n as u64 * PAGES_PER as u64, Ordering::Relaxed);
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// The interface
// ---------------------------------------------------------------------------------------------------------------

/// One 4 KiB page, NOT zeroed, from the top of the pool.
pub fn alloc_page() -> Option<u64> {
    locked(|st| take_pages(st, 1))
}

/// One 4 KiB page, zeroed after the lock is dropped.
pub fn alloc_page_zeroed() -> Option<u64> {
    let pa = alloc_page()?;
    unsafe { core::ptr::write_bytes(pa as *mut u8, 0, PAGE as usize) };
    Some(pa)
}

/// Give back one page; `true` when it was released. Outside the pool: `[frames] free-foreign` once, ignored. Invalid:
/// `[frames] free-bad` once per kind, no state change; both answer `false`.
pub fn free_page(pa: u64) -> bool {
    if !contains(pa) {
        say_foreign(pa);
        return false;
    }
    if pa & (PAGE - 1) != 0 {
        say_bad(pa, Why::Align);
        return false;
    }
    match locked(|st| release_pages(st, pa, 1)) {
        Ok(()) => true,
        Err(w) => {
            say_bad(pa, w);
            false
        }
    }
}

/// `bytes >= 2 MiB`: whole granules, first fit from the bottom, inside one range. `0 < bytes < 2 MiB`: contiguous
/// pages of one split granule from the top (a request past 511 pages takes one whole granule). NOT zeroed.
pub fn alloc_run(bytes: u64) -> Option<Run> {
    if bytes == 0 {
        return None;
    }
    RUN_ALLOCS.fetch_add(1, Ordering::Relaxed);
    let pages = bytes.div_ceil(PAGE);
    if bytes >= GRANULE || pages > (PAGES_PER - 1) as u64 {
        let n = bytes.div_ceil(GRANULE).min(u32::MAX as u64) as u32;
        let pa = locked(|st| take_granules(st, n))?;
        return Some(Run { pa, granules: n, pages: 0 });
    }
    let n = pages as u32;
    let pa = locked(|st| take_pages(st, n))?;
    Some(Run { pa, granules: 0, pages: n })
}

/// As [`alloc_run`], from the highest free granules (small runs are taken high already): the kernel's own copies stay
/// away from the granules the window surfaces come back to.
pub fn alloc_run_top(bytes: u64) -> Option<Run> {
    if bytes < GRANULE && bytes.div_ceil(PAGE) <= (PAGES_PER - 1) as u64 {
        let n = bytes.div_ceil(PAGE) as u32;
        let pa = if n == 0 { None } else { locked(|st| take_pages(st, n)) }?;
        return Some(Run { pa, granules: 0, pages: n });
    }
    let n = bytes.div_ceil(GRANULE).min(u32::MAX as u64) as u32;
    let pa = locked(|st| {
        for &(b, e, f) in ranges().iter().rev() {
            let (f, end) = (f as usize, f as usize + ((e - b) / GRANULE) as usize);
            let mut run = 0u32;
            for g in (f..end).rev() {
                run = if st.used(g) { 0 } else { run + 1 };
                if run == n {
                    (g..g + n as usize).for_each(|x| St::set(st.used, x, true));
                    FREE_BYTES.fetch_sub(n as u64 * GRANULE, Ordering::Relaxed);
                    LIVE_PAGES.fetch_add(n as u64 * PAGES_PER as u64, Ordering::Relaxed);
                    return Some(granule_pa(g));
                }
            }
        }
        None
    })?;
    Some(Run { pa, granules: n, pages: 0 })
}

/// Zero a run in 1 MiB chunks with no lock held, calling `between()` after each chunk.
pub fn zero_run(r: &Run, between: fn()) {
    const CHUNK: u64 = 1 << 20;
    let (mut at, end) = (r.pa, r.pa + run_bytes(r));
    while at < end {
        let len = CHUNK.min(end - at);
        unsafe { core::ptr::write_bytes(at as *mut u8, 0, len as usize) };
        at += len;
        between();
    }
}

/// Give back a run (every page or granule it covers is checked taken before any is freed).
pub fn free_run(r: Run) {
    if !contains(r.pa) {
        return say_foreign(r.pa);
    }
    let align = if r.granules > 0 { GRANULE } else { PAGE };
    if r.pa & (align - 1) != 0 {
        return say_bad(r.pa, Why::Align);
    }
    let res = locked(|st| if r.granules > 0 { release_granules(st, r.pa, r.granules) } else { release_pages(st, r.pa, r.pages) });
    if let Err(w) = res {
        say_bad(r.pa, w);
    }
}

/// Calls of [`alloc_run`] since boot: a test that reads two PAs asks whether another taker came between.
pub fn run_allocs() -> u64 { RUN_ALLOCS.load(Ordering::Relaxed) }
static RUN_ALLOCS: AtomicU64 = AtomicU64::new(0);
pub fn run_pa(r: &Run) -> u64 { r.pa }
pub fn run_bytes(r: &Run) -> u64 { r.granules as u64 * GRANULE + r.pages as u64 * PAGE }
pub fn free_bytes() -> u64 { FREE_BYTES.load(Ordering::Relaxed) }
/// Granules x 2 MiB after the cuts; fixed at `init` (a split's map page counts only against `free_bytes`).
pub fn pool_total() -> u64 { TOTAL_BYTES.load(Ordering::Relaxed) }
pub fn live_pages() -> u64 { LIVE_PAGES.load(Ordering::Relaxed) }
pub fn source() -> Source {
    match SOURCE.load(Ordering::Relaxed) { 1 => Source::Uefi, 2 => Source::Dtb, 3 => Source::Mailbox, _ => Source::None }
}

// ---------------------------------------------------------------------------------------------------------------
// Building the pool: raw RAM, cuts (rounded OUT to 2 MiB), then round IN, sort, merge, cap
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Build { raw: [(u64, u64); RAW_MAX], n: usize, capped: bool, names: [&'static str; 12], nn: usize }

impl Build {
    const fn new() -> Self { Build { raw: [(0, 0); RAW_MAX], n: 0, capped: false, names: [""; 12], nn: 0 } }

    fn ram(&mut self, a: u64, b: u64) {
        if a >= b { return; }
        if self.n == RAW_MAX { self.capped = true; return; }
        self.raw[self.n] = (a, b);
        self.n += 1;
    }

    fn name(&mut self, s: &'static str) {
        if self.nn < self.names.len() { self.names[self.nn] = s; self.nn += 1; }
    }

    #[cfg_attr(target_arch = "x86_64", allow(dead_code))] // x86's cuts are inside the lifted discovery
    fn cut(&mut self, a: u64, b: u64) {
        if a >= b { return; }
        let a = a & !(GRANULE - 1);
        let b = b.checked_add(GRANULE - 1).map_or(u64::MAX, |x| x & !(GRANULE - 1));
        let old = self.raw;
        let on = self.n;
        self.n = 0;
        for &(s, e) in &old[..on] {
            if b <= s || a >= e {
                self.ram(s, e);
            } else {
                self.ram(s, a.max(s));
                self.ram(b.min(e), e);
            }
        }
    }

    /// Round in, sort, merge, cap; write RANGES, the counters and (last, Release) N_RANGES.
    fn publish(mut self) -> (usize, usize, bool) {
        let mut v = [(0u64, 0u64); RAW_MAX];
        let mut n = 0;
        for &(s, e) in &self.raw[..self.n] {
            let s = s.checked_add(GRANULE - 1).map_or(u64::MAX, |x| x & !(GRANULE - 1));
            let e = e & !(GRANULE - 1);
            if e > s { v[n] = (s, e); n += 1; }
        }
        v[..n].sort_unstable();
        let mut m = 0;
        for i in 0..n {
            if m > 0 && v[i].0 <= v[m - 1].1 {
                v[m - 1].1 = v[m - 1].1.max(v[i].1);
            } else {
                v[m] = v[i];
                m += 1;
            }
        }
        let tab = unsafe { &mut *RANGES.0.get() };
        let (mut nr, mut ng) = (0usize, 0usize);
        for &(s, e) in &v[..m] {
            if nr == MAX_RANGES || ng == MAX_GRANULES { self.capped = true; break; }
            let mut cnt = ((e - s) / GRANULE) as usize;
            if ng + cnt > MAX_GRANULES { cnt = MAX_GRANULES - ng; self.capped = true; }
            tab[nr] = (s, s + cnt as u64 * GRANULE, ng as u32);
            nr += 1;
            ng += cnt;
        }
        N_GRANULES.store(ng, Ordering::Relaxed);
        TOTAL_BYTES.store(ng as u64 * GRANULE, Ordering::Relaxed);
        FREE_BYTES.store(ng as u64 * GRANULE, Ordering::Relaxed);
        N_RANGES.store(nr, Ordering::Release);
        (nr, ng, self.capped)
    }
}

/// What `stage` copies out of boot_info before `memory::init` consumes it (each board reads its own fields).
#[allow(dead_code)]
struct Stage { regs: [(u64, u64); 32], n: usize, capped: bool, dtb: (u64, usize), fb: (u64, usize), gib_mask: u64 }
static STAGE: Shared<Stage> = Shared(UnsafeCell::new(Stage { regs: [(0, 0); 32], n: 0, capped: false, dtb: (0, 0), fb: (0, 0), gib_mask: 0 }));

/// BEFORE `memory::init`: copy what `init` needs out of boot_info (x86: nothing; virt and Orin: the Usable regions, the
/// DTB, the RAM-GiB mask; Pi: the DTB and the firmware framebuffer). Boot core, single-threaded.
pub fn stage(bi: &BootInfo) {
    let s = unsafe { &mut *STAGE.0.get() };
    s.dtb = (bi.dtb_addr, bi.dtb_size);
    s.fb = (bi.framebuffer_addr, bi.framebuffer_size);
    #[cfg(all(target_arch = "aarch64", not(feature = "pi")))]
    if bi.memory_regions_addr != 0 && bi.memory_regions_len != 0 {
        use unaos_boot_info::{MemoryRegion, MemoryRegionKind};
        let regions = unsafe { core::slice::from_raw_parts(bi.memory_regions_addr as *const MemoryRegion, bi.memory_regions_len) };
        for r in regions {
            if r.page_count == 0 { continue; }
            let (a, b) = (r.phys_start, r.phys_start + r.page_count * PAGE);
            if matches!(r.kind, MemoryRegionKind::Usable | MemoryRegionKind::Bootloader) {
                // The RAM-GiB mask, classified as `boot_virt::ram_gib_mask` does (Usable | Bootloader, GiB 1..64).
                for g in (a >> 30)..=((b - 1) >> 30) {
                    if (1..64).contains(&g) { s.gib_mask |= 1u64 << g; }
                }
            }
            if r.kind == MemoryRegionKind::Usable {
                if s.n == s.regs.len() { s.capped = true; continue; }
                s.regs[s.n] = (a, b);
                s.n += 1;
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
fn sources(b: &mut Build) -> Source {
    from_uefi(b);
    for n in ["heap", "reserve2", "below-user-window", "above-1tib", "unreachable"] { b.name(n); }
    Source::Uefi
}

/// Physical addresses at/above PML4[2] (1 TiB) alias the process's private window in its own CR3: never pooled.
#[cfg(target_arch = "x86_64")]
const POOL_CEIL: u64 = 0x0000_0100_0000_0000;

/// The x86 discovery, lifted from the Linux shim's `pool_init` (was `linuxabi/vm.rs`): Usable RAM above the user window
/// (the `reserve2` cut inside `selfbuild3_usable_ram`), less the heap window, below `POOL_CEIL`, the identity-reachable
/// prefix only.
#[cfg(target_arch = "x86_64")]
fn from_uefi(out: &mut Build) {
    use crate::arch::memory;
    const MIB2: u64 = GRANULE;
    let (hs, hl) = memory::selfbuild3_heap_window();
    let mut cut: alloc::vec::Vec<(u64, u64)> = alloc::vec::Vec::new();
    for (s, e) in memory::selfbuild3_usable_ram() {
        let s = ((s.max(una_abi::USER_WINDOW_BYTES)) + PAGE - 1) & !(PAGE - 1); // above the 64 MiB fixed-image window — a pooled frame there would be shadowed by a process's image
        let e = e.min(POOL_CEIL) & !(PAGE - 1);
        if s >= e {
            continue;
        }
        // Subtract the heap window.
        let (h0, h1) = (hs, hs + hl);
        let parts = if hl == 0 || h1 <= s || h0 >= e {
            [(s, e), (0, 0)]
        } else {
            [(s, h0.max(s)), (h1.min(e), e)]
        };
        for (a, b) in parts {
            if a >= b {
                continue;
            }
            // Keep the prefix the identity map really reaches (VA == PA), probed every 2 MiB and at the last page.
            let mut end = a;
            let mut probe = a;
            while probe < b {
                if memory::translate(probe) != Some(probe) {
                    break;
                }
                end = ((probe & !(MIB2 - 1)) + MIB2).min(b);
                probe = end;
            }
            if end > a && memory::translate(end - PAGE) != Some(end - PAGE) {
                end = a;
            }
            if end > a {
                cut.push((a, end));
            }
        }
    }
    for (a, b) in cut {
        out.ram(a, b);
    }
}

/// QEMU virt: the staged Usable regions, less the heap, the DTB blob, GiB 0 and every GiB the firmware map does not
/// declare RAM (and everything at or above 64 GiB).
#[cfg(all(target_arch = "aarch64", not(feature = "pi"), not(feature = "tegra")))]
fn sources(b: &mut Build) -> Source {
    let s = unsafe { &*STAGE.0.get() };
    for &(a, e) in &s.regs[..s.n] { b.ram(a, e); }
    b.capped |= s.capped;
    let (h0, h1) = crate::allocator::heap_bounds();
    b.cut(h0 as u64, h1 as u64); b.name("heap");
    b.cut(s.dtb.0, s.dtb.0 + s.dtb.1 as u64); b.name("dtb");
    b.cut(0, 1 << 30); b.name("gib0");
    cut_unmapped(b, s.gib_mask); b.name("unmapped");
    Source::Uefi
}

#[cfg(all(target_arch = "aarch64", not(feature = "pi")))]
fn cut_unmapped(b: &mut Build, mask: u64) {
    for g in 0..64u64 {
        if mask >> g & 1 == 0 { b.cut(g << 30, (g + 1) << 30); }
    }
    b.cut(64 << 30, u64::MAX);
}

/// Orin: the staged Usable regions, less every window `memory::init` seated (heap, NET-4B, NET-4A, GA10B4), the DTB
/// `/reserved-memory` carve-outs with a `reg` (a full 64-entry buffer empties the pool), the protected holes, the DTB
/// blob and every GiB not declared RAM.
#[cfg(all(target_arch = "aarch64", feature = "tegra", not(feature = "pi")))]
fn sources(b: &mut Build) -> Source {
    use crate::arch::mmu_tegra;
    let s = unsafe { &*STAGE.0.get() };
    for &(a, e) in &s.regs[..s.n] { b.ram(a, e); }
    b.capped |= s.capped;
    let (h0, h1) = crate::allocator::heap_bounds();
    b.cut(h0 as u64, h1 as u64); b.name("heap");
    let (x, l) = mmu_tegra::net4b_nc_window(); b.cut(x, x + l); b.name("nc4b");
    let (x, l) = mmu_tegra::net4a_low_nc_window(); b.cut(x, x + l); b.name("nc4a");
    #[cfg(feature = "ga10bprobe4a")]
    { let (x, l) = mmu_tegra::ga10b4_nc_window(); b.cut(x, x + l); b.name("ga10b4"); }
    let mut rv = [(0u64, 0u64); 64];
    let n = crate::arch::fdt_tegra::reserved_carveouts(s.dtb.0, s.dtb.1, &mut rv);
    if n == rv.len() {
        // The carve-out buffer filled: entries past it would go uncut. Fail closed (an empty pool), say capped.
        b.capped = true;
        return Source::None;
    }
    for &(x, l) in &rv[..n] { b.cut(x, x.saturating_add(l)); }
    b.name("resv");
    let mut holes = [(0u64, 0u64, 0u8); mmu_tegra::MAX_HOLES];
    let n = mmu_tegra::carveout_holes(&mut holes);
    for &(x, l, _) in &holes[..n] { b.cut(x, x.saturating_add(l)); }
    b.name("holes");
    b.cut(s.dtb.0, s.dtb.0 + s.dtb.1 as u64); b.name("dtb");
    cut_unmapped(b, s.gib_mask); b.name("unmapped");
    Source::Uefi
}

/// The Pi's RAM less every range that is not ours to take, before the heap has a place: what `heap_window` picks from
/// and `sources` starts from. `ram` = the banks' sum before the cuts.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
struct Base { b: Build, src: Source, ram: u64, done: bool }
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static BASE: Shared<Base> = Shared(UnsafeCell::new(Base { b: Build::new(), src: Source::None, ram: 0, done: false }));

/// Built once, by the first of `heap_window` and `sources` (boot core, before SMP: `STAGE`'s rule), so the mailbox and
/// the DTB are read once. After `stage`.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn base() -> &'static Base {
    if !unsafe { (*BASE.0.get()).done } { // set on the boot core, before SMP; only read afterwards
        let s = unsafe { &mut *BASE.0.get() }; // the first call, `STAGE`'s single-threaded boot window: no other borrow yet
        s.src = reserved(&mut s.b, &mut s.ram);
        s.done = true;
    }
    unsafe { &*BASE.0.get() } // nothing writes it any more, so any task may hold this
}

/// The Pi's pool: the base list less the first 96 MiB (the low cut it always had) and the heap.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn sources(b: &mut Build) -> Source {
    let s = base();
    *b = s.b;
    b.cut(0, 96 << 20); b.name("low96");
    let (h0, h1) = crate::allocator::heap_bounds();
    b.cut(h0 as u64, h1 as u64); b.name("heap");
    #[cfg(feature = "heapprobe")]
    { let (lo, hi) = probe_range(); b.cut(lo, hi); b.name("probe"); }
    s.src
}

/// Pi 4: RAM from the DTB `/memory` banks, else the firmware's ARM-memory tag (inside the first GiB), else none. Cuts:
/// `[0, 32 MiB)` (armstub, spin table, image, `.bss`, boot stack: the linker refuses an image past it), the `L2_USER`
/// block, the DTB blob, its `/memreserve/` list and `/reserved-memory` (an entry of either it cannot keep empties the
/// pool; a child with no `reg` marks no range and is printed), the VideoCore carve-out (`novc`: the firmware gave none),
/// the firmware framebuffer when it lies in a bank, and everything from 3 GiB up (the identity map ends there).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn reserved(b: &mut Build, ram: &mut u64) -> Source {
    use crate::arch::{fdt_tegra, mailbox};
    unsafe extern "C" { static __stack_top: u8; }
    let s = unsafe { &*STAGE.0.get() };
    let mut banks = [(0u64, 0u64); 8];
    let mut capped = false;
    let n = if s.dtb.1 > 0 { fdt_tegra::mem_banks(s.dtb.0, s.dtb.1, false, &mut banks, &mut capped) } else { 0 };
    let (src, nb) = if n > 0 {
        (Source::Dtb, n)
    } else if let Some((base, size)) = mailbox::get_arm_memory().filter(|&(b0, l)| l > 0 && b0.saturating_add(l) <= 1 << 30) {
        // Accepted only inside the first GiB (the L1[0] identity block); any other answer leaves the pool empty.
        banks[0] = (base, size);
        (Source::Mailbox, 1)
    } else {
        return Source::None;
    };
    b.capped |= capped;
    for &(a, l) in &banks[..nb] { b.ram(a, a.saturating_add(l)); *ram = ram.saturating_add(l); }
    let top = ((&raw const __stack_top as u64) + GRANULE - 1) & !(GRANULE - 1);
    b.cut(0, top.max(HEAP_LO)); b.name("low32");
    let (x, e) = crate::arch::boot::user_l2_block(); b.cut(x, e); b.name("l2user");
    b.cut(s.dtb.0, s.dtb.0 + s.dtb.1 as u64); b.name("dtb");
    if s.dtb.1 > 0 {
        let mut rv = [(0u64, 0u64); 16];
        let mut c = false;
        let n = fdt_tegra::mem_banks(s.dtb.0, s.dtb.1, true, &mut rv, &mut c);
        if c {
            // A /reserved-memory entry could not be read or kept: fail closed (an empty pool), say capped.
            b.capped = true;
            return Source::None;
        }
        for &(x, l) in &rv[..n] { b.cut(x, x.saturating_add(l)); }
        b.name("resv");
        let n = fdt_tegra::mem_reserve(s.dtb.0, s.dtb.1, &mut rv, &mut c);
        if c {
            b.capped = true;
            return Source::None;
        }
        for &(x, l) in &rv[..n] { b.cut(x, x.saturating_add(l)); }
        b.name("memresv");
        fdt_tegra::reserved_unplaced(s.dtb.0, s.dtb.1, |name, size| serial_println!("[frames] resv-unplaced name={} size={:#x} (no reg: it asks for a place and marks none; nothing cut)", name, size));
    }
    if let Some((x, l)) = mailbox::get_vc_memory() { b.cut(x, x + l); b.name("vc"); } else { b.name("novc"); }
    let (fa, fl) = (s.fb.0, s.fb.0 + s.fb.1 as u64);
    if s.fb.1 > 0 && banks[..nb].iter().any(|&(a, l)| fa < a.saturating_add(l) && fl > a) { b.cut(fa, fl); b.name("fb"); }
    b.cut(3 << 30, u64::MAX); b.name("above3g");
    src
}

// ---------------------------------------------------------------------------------------------------------------
// HEAPSIZE (LEDGER SR10720): where the aarch64 kernel heap goes, and the `[heap]` line
// ---------------------------------------------------------------------------------------------------------------

/// The heap's search window on the Pi: above the image, inside the first GiB.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const HEAP_LO: u64 = 32 << 20;
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
const HEAP_HI: u64 = 1 << 30;

/// The lowest 2 MiB-aligned `[start, start + size)` that is free in `b`, inside `[HEAP_LO, HEAP_HI)`. Two banks that touch
/// are one piece of RAM: the end of a range runs on through every range that begins at or before it.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn lowest(b: &Build, size: u64) -> Option<u64> {
    let raw = &b.raw[..b.n];
    raw.iter().filter_map(|&(s, mut e)| {
        while let Some(&(_, on)) = raw.iter().find(|&&(a, z)| a <= e && z > e) { e = on; }
        let s = s.max(HEAP_LO).checked_add(GRANULE - 1)? & !(GRANULE - 1);
        (s.checked_add(size)? <= e.min(HEAP_HI)).then_some(s)
    }).min()
}

/// THE RULE: 256 MiB on a board with at least 900 MiB, else the largest of 128, 64 and 48 MiB that fits, at the lowest
/// free place. `held`: 48 MiB whatever the board has. `(start, size, why)`; `None` when not even 48 MiB fits.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn pick(b: &Build, ram: u64, held: bool) -> Option<(u64, u64, &'static str)> {
    let sizes: &[u64] = if held { &[48] } else if ram >= 900 << 20 { &[256, 128, 64, 48] } else { &[128, 64, 48] };
    for (i, &mib) in sizes.iter().enumerate() {
        if let Some(s) = lowest(b, mib << 20) {
            return Some((s, mib << 20, if held { "held" } else if i == 0 { "rule" } else { "gap" }));
        }
    }
    None
}

/// Why the heap `memory::init` placed is that size; read by `heap_say`.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static HEAP_WHY: Shared<&'static str> = Shared(UnsafeCell::new("fallback"));

/// The Pi's heap window, for `arch::memory::init` (after `stage`, before the heap: allocates nothing). It grows only when
/// two things hold. The build says so: the `heapgrow` feature, which arroyo arms in `kernel8-test` and `kernel8-run` and
/// refuses in every verb that makes a card (scripts/heapgrow-check.py). And the board looks like QEMU raspi4b: the RAM
/// figure came from the mailbox and x0 named no DTB. A real board passes a DTB, so a test image written to a card by
/// mistake still holds at 48 MiB there. Neither is enough alone: a real Pi with no DTB on its card reads the mailbox too.
/// The probe's own build always holds: it must measure the range the heap would take. All this until the bench boot of
/// `heapprobe` has been read (QUEUE HEAPMETAL).
/// `None` (no RAM source, or no 48 MiB hole): the caller takes the boot region it always took.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn heap_window() -> Option<(u64, usize)> {
    #[cfg(feature = "heapprobe")]
    { let s = unsafe { &*STAGE.0.get() }; crate::heapprobe::report(s.dtb, s.fb); } // written by `stage`, same core, before
    #[cfg(feature = "heapgrow")]
    serial_println!("[heap] heapgrow image: the window may pass 48 MiB (a QEMU test build, never a card)");
    let s = base();
    if s.src == Source::None {
        return None;
    }
    let dtb = unsafe { (*STAGE.0.get()).dtb }; // written by `stage`, same core, before this call
    let grows = cfg!(feature = "heapgrow") && !cfg!(feature = "heapprobe") && s.src == Source::Mailbox && dtb.1 == 0 && dtb.0 < HEAP_LO;
    let (start, size, why) = pick(&s.b, s.ram, !grows)?;
    unsafe { *HEAP_WHY.0.get() = why }; // before SMP; only read afterwards
    Some((start, size as usize))
}

/// The one `[heap]` line, at boot (right after the heap exists) and again with the desktop up: where the RAM figure came
/// from, the window, and what is free. QEMU virt keeps the first Usable region that holds 48 MiB (`why=held`).
#[cfg(all(target_arch = "aarch64", not(feature = "tegra")))]
pub fn heap_say(at: &str) {
    #[cfg(feature = "baremetal")]
    let (src, ram, why) = { let s = base(); (s.src, s.ram, unsafe { *HEAP_WHY.0.get() }) };
    #[cfg(not(feature = "baremetal"))]
    let (src, ram, why) = {
        let s = unsafe { &*STAGE.0.get() }; // written by `stage` on the boot core, before SMP; only read afterwards
        (if s.n > 0 { Source::Uefi } else { Source::None }, s.regs[..s.n].iter().map(|&(a, e)| e - a).sum::<u64>(), "held")
    };
    let (lo, hi) = crate::allocator::heap_bounds();
    serial_println!(
        "[heap] source={} ram_mib={} window=[{:#x},{:#x}) mib={} why={} free_kb={} at={}",
        src.name(), ram >> 20, lo, hi, crate::allocator::heap_size() >> 20, why, crate::allocator::heap_free() >> 10, at
    );
}

/// Milliseconds on the architected counter (it runs before any timer is armed).
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn cnt_ms() -> u64 {
    crate::arch::timer::cntpct() / (crate::arch::timer::cntfrq() / 1000).max(1)
}

/// `cnt_ms` when the Pi's desktop came up (0 = not yet), and whether its `[heap]` line is out.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static DESK_MS: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
static DESK_SAID: AtomicBool = AtomicBool::new(false);

/// The Pi's render task, on its first pass with the desktop armed.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn desktop_up() {
    let _ = DESK_MS.compare_exchange(0, cnt_ms().max(1), Ordering::Relaxed, Ordering::Relaxed);
}

/// The render task's paced pass: ten seconds after `desktop_up`, the `[heap]` line once more.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
pub fn desktop_tick() {
    let up = DESK_MS.load(Ordering::Relaxed);
    #[cfg(feature = "heapprobe")]
    crate::heapprobe::tick(up);
    if up != 0 && !DESK_SAID.load(Ordering::Relaxed) && cnt_ms().saturating_sub(up) >= 10_000 && !DESK_SAID.swap(true, Ordering::Relaxed) {
        heap_say("desktop");
    }
}

/// HEAPPROBE: the window the heap would take on this board if it grew, `[start, end)`; `(0, 0)` when there is none.
/// The window is picked from what is free, so a reserve in the way moves it; it never lies over one. On the board we
/// expect it starts where the held heap does; `probe_pieces` cuts the heap out wherever the two meet.
#[cfg(all(target_arch = "aarch64", feature = "heapprobe"))]
pub fn probe_range() -> (u64, u64) {
    let s = base();
    pick(&s.b, s.ram, false).map_or((0, 0), |(a, l, _)| (a, a + l))
}

/// HEAPPROBE: the parts of `[lo, hi)` that are free RAM and not the heap, as page-aligned `(start, end)` in `out`; the
/// count. Those parts are in no pool: `sources` cuts all of `probe_range` under the knob.
#[cfg(all(target_arch = "aarch64", feature = "heapprobe"))]
pub fn probe_pieces(lo: u64, hi: u64, out: &mut [(u64, u64)]) -> usize {
    let s = base();
    if s.src == Source::None {
        return 0;
    }
    let mut b = s.b;
    let (h0, h1) = crate::allocator::heap_bounds();
    b.cut(h0 as u64, h1 as u64);
    b.cut(0, lo);
    b.cut(hi, u64::MAX);
    let mut n = 0;
    for &(a, e) in &b.raw[..b.n] {
        let (a, e) = ((a + PAGE - 1) & !(PAGE - 1), e & !(PAGE - 1));
        if a < e && n < out.len() { out[n] = (a, e); n += 1; }
    }
    n
}

/// The `window=` leg of `tests frames`: `pick` on made-up boards whose maps are built through `Build::cut`, as the real
/// one is. QEMU has one board; these are the others.
#[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
fn window_leg() -> bool {
    const M: u64 = 1 << 20;
    let board = |banks: &[(u64, u64)], cuts: &[(u64, u64)], held: bool| {
        let (mut b, mut ram) = (Build::new(), 0);
        for &(a, l) in banks { b.ram(a * M, (a + l) * M); ram += l * M; }
        b.cut(0, HEAP_LO);
        for &(a, l) in cuts { b.cut(a * M, (a + l) * M); }
        pick(&b, ram, held).map(|(s, l, why)| (s / M, l / M, why))
    };
    board(&[(0, 948)], &[(752, 1)], false) == Some((32, 256, "rule"))
        && board(&[(0, 948), (1024, 7104)], &[(752, 1)], true) == Some((32, 48, "held"))
        && board(&[(0, 948)], &[(200, 1)], false) == Some((202, 256, "rule")) // a cut inside the lowest window moves it
        && board(&[(0, 948)], &[(50, 1)], true) == Some((52, 48, "held"))
        && board(&[(0, 948)], &[(200, 1), (400, 1), (600, 1), (800, 1)], false) == Some((32, 128, "gap"))
        && board(&[(0, 448)], &[], false) == Some((32, 128, "rule"))
        && board(&[(0, 100)], &[], false) == Some((32, 64, "gap"))
        && board(&[(0, 60)], &[], false).is_none()
        && board(&[(200, 748), (0, 200)], &[], false) == Some((32, 256, "rule")) // two banks that touch are one
}

/// A `pi` build without the bare-metal boot path has no RAM source here.
#[cfg(all(target_arch = "aarch64", feature = "pi", not(feature = "baremetal")))]
fn sources(_b: &mut Build) -> Source {
    Source::None
}

/// AFTER `memory::init`: build the pool, print the one pool line, run (tests-at-boot) or register `tests frames`.
/// Idempotent.
pub fn init() {
    if INIT_DONE.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut b = Build::new();
    let src = sources(&mut b);
    let none_capped = b.capped;
    if src == Source::None {
        b = Build::new();
    }
    let mut names = alloc::string::String::new();
    for (i, n) in b.names[..b.nn].iter().enumerate() {
        if i > 0 { names.push(','); }
        names.push_str(n);
    }
    let (nr, ng, capped) = b.publish();
    SOURCE.store(src as u8, Ordering::Relaxed);
    #[cfg(all(feature = "heapprobe", target_arch = "aarch64"))]
    crate::heapprobe::fill();
    if src == Source::None {
        crate::bootlog_println!("[frames] pool source=none ranges=0 granules=0 mib=0 cut=- capped={}", none_capped as u8); // capped=1: a fail-closed source
    } else {
        crate::bootlog_println!("[frames] pool source={} ranges={} granules={} mib={} cut={} capped={}", src.name(), nr, ng, ng * 2, names, capped as u8);
    }
    selftest();
}

// ---------------------------------------------------------------------------------------------------------------
// `tests frames`
// ---------------------------------------------------------------------------------------------------------------

fn split_bit(g: usize) -> bool {
    locked(|st| st.split(g))
}

/// `tests frames`: runs, pages, re-join, refused frees, a page run and zeroing on the live pool, leaving it as found.
/// On `tests-at-boot` builds it runs at `init`'s tail (nothing allocated yet); elsewhere `tests frames` fires it.
/// The Orin SKIPs before allocating: dynamically placed `/reserved-memory` entries are not cut yet (CONDITIONS-F1 13).
pub fn selftest() {
    if crate::tests::defer("frames", selftest) {
        return;
    }
    let src = source();
    let ng = N_GRANULES.load(Ordering::Relaxed);
    if src == Source::None {
        serial_println!(":: FRAMES: src=none granules=0 -> SKIP reason=no-pool ::");
        return;
    }
    if cfg!(feature = "tegra") {
        serial_println!(":: FRAMES: src={} granules={} -> SKIP reason=board-residual ::", src.name(), ng);
        return;
    }
    if live_pages() != 0 {
        serial_println!(":: FRAMES: src={} granules={} live={} -> SKIP reason=busy ::", src.name(), ng, live_pages());
        return;
    }
    let f0 = free_bytes();
    // One scan under the lock, plain integers only (nothing is allocated under FRAMES).
    let (lo_g, hi_g, nfree, next_free) = locked(|st| {
        let (mut lo, mut hi, mut n) = (None, None, 0usize);
        for g in 0..ng {
            if !st.used(g) {
                if lo.is_none() { lo = Some(g); }
                hi = Some(g);
                n += 1;
            }
        }
        let next = lo.is_some_and(|g| g + 1 < range_span(g).1 && !st.used(g + 1));
        (lo, hi, n, next)
    });
    let (Some(lo_g), Some(hi_g)) = (lo_g, hi_g) else {
        serial_println!(":: FRAMES: src={} granules={} -> SKIP reason=small-pool ::", src.name(), ng);
        return;
    };
    let (lo, hi) = (granule_pa(lo_g), granule_pa(hi_g));
    if nfree < 4 || !next_free {
        serial_println!(":: FRAMES: src={} granules={} lo={:#x} hi={:#x} -> SKIP reason=small-pool ::", src.name(), ng, lo, hi);
        return;
    }
    let mut why: &str = "";
    let mut fail = |w: &'static str, ok: bool| if !ok && why.is_empty() { why = w; };
    // 2. Two 2 MiB runs: bottom-up and contiguous.
    let r1 = alloc_run(GRANULE);
    let r2 = alloc_run(GRANULE);
    let runs_ok = matches!((&r1, &r2), (Some(a), Some(b)) if run_pa(a) == lo && run_pa(b) == lo + GRANULE);
    fail("runs", runs_ok);
    // 3. Three pages: the first splits the HIGHEST granule; pages go down from its top.
    let (p1, p2, p3) = (alloc_page(), alloc_page(), alloc_page());
    let top = hi + GRANULE - PAGE;
    let pages_ok = p1 == Some(top) && p2 == Some(top - PAGE) && p3 == Some(top - 2 * PAGE) && split_bit(hi_g);
    fail("pages", pages_ok);
    for p in [p1, p2, p3].into_iter().flatten() {
        unsafe { core::ptr::write_bytes(p as *mut u8, 0xA5, PAGE as usize) };
    }
    // 7(b). The map page of the split granule is refused; 7(c). a page inside a WHOLE taken granule (r1) is refused.
    let fb = free_bytes();
    let map_refused = !free_page(hi) && free_bytes() == fb && split_bit(hi_g);
    let whole_refused = !free_page(lo + PAGE) && free_bytes() == fb;
    // 4. Free them: the granule re-joins and only the two runs stay out.
    for p in [p3, p2, p1].into_iter().flatten() {
        free_page(p);
    }
    let rejoin = !split_bit(hi_g) && free_bytes() == f0 - 2 * GRANULE;
    fail("rejoin", rejoin);
    // 7(a). A second free of p1 after the re-join changes nothing.
    let fb = free_bytes();
    let double_refused = p1.is_some_and(|p| !free_page(p)) && free_bytes() == fb;
    fail("refuse-map", map_refused);
    fail("refuse-whole", whole_refused);
    fail("refuse-double", double_refused);
    // 5. Free the runs.
    for r in [r2, r1].into_iter().flatten() {
        free_run(r);
    }
    fail("runs-free", free_bytes() == f0);
    // 6. A zeroed page lands where p1 was (it held 0xA5) and reads all zero.
    let z = alloc_page_zeroed();
    let zero = z.is_some() && z == p1 && (0..512).all(|i| unsafe { core::ptr::read_volatile((z.unwrap_or(0) as *const u64).add(i)) } == 0);
    if let Some(z) = z {
        free_page(z);
    }
    fail("zero", zero);
    // 7(d). A three-page run: contiguous at the top of the (re-)split highest granule; 0xA5, zero_run, reads zero,
    // free_run, the granule re-joins.
    let pagerun = match alloc_run(3 * PAGE) {
        Some(r) => {
            let at = run_pa(&r);
            let placed = at == hi + GRANULE - 3 * PAGE && run_bytes(&r) == 3 * PAGE && split_bit(hi_g);
            unsafe { core::ptr::write_bytes(at as *mut u8, 0xA5, 3 * PAGE as usize) };
            zero_run(&r, || {});
            let zeroed = (0..3 * 512).all(|i| unsafe { core::ptr::read_volatile((at as *const u64).add(i)) } == 0);
            free_run(r);
            placed && zeroed && !split_bit(hi_g) && free_bytes() == f0
        }
        None => false,
    };
    fail("pagerun", pagerun);
    let end = free_bytes();
    fail("end", end == f0 && !split_bit(hi_g));
    let refuse = map_refused && whole_refused && double_refused;
    #[cfg(all(target_arch = "aarch64", feature = "baremetal"))]
    let window = window_leg();
    #[cfg(not(all(target_arch = "aarch64", feature = "baremetal")))]
    let window = true;
    fail("window", window);
    serial_println!(
        ":: FRAMES: src={} granules={} lo={:#x} hi={:#x} runs={} pages={} rejoin={} refuse={} pagerun={} zero={} window={} free_kb={}->{} -> {} ::",
        src.name(), ng, lo, hi,
        if runs_ok { "bottom-contig" } else { "bad" },
        if pages_ok { "top" } else { "bad" },
        rejoin as u8, refuse as u8, pagerun as u8, zero as u8, window as u8, f0 / 1024, end / 1024,
        if why.is_empty() { alloc::string::String::from("PASS") } else { alloc::format!("FAIL reason={}", why) }
    );
}
