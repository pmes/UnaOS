// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Mica — shared-core
//!
//! UNAOSVOLUME (rmbp-ledger B427) — **the jobs on the UnaOS volume, as the kernel reads them.** Peter, 2026-10-06:
//! "we could use the image we write to our boot disk as the working drive so whenever UnaOS is ready to run on its
//! own everything is already in place".
//!
//! The store is `/jobs` on the UnaFS root (the card build puts it there with `mica jobs build --into`, the same
//! builder as `./arroyo jobs-image`); its layout and attribute names are `jobs_core`'s, the ONE core Mica
//! (`handlers/mica`, CODEX §2's Ledger, the only writer) links too. The kernel is a READER this arc: Quarry lists
//! `/jobs/...` as ordinary folders with ATTRCOLUMNS' columns (`una:view`, written by the builder), and
//! `/jobs/queries/Open jobs` is QUERYFOLDER's saved-query shape — no second store, no second query engine.
//!
//! [`owe`] runs at `login ok` (R93: what the session has is said when it opens); the count is a SCAN, not an inline
//! read (JOBSCAN, B497 — flight 27: the inline read on the render task held the glass 17 s, one IRQ-masked UnaFS
//! transaction per directory with an inode read per row, 10.9 s masked): on x86 it runs on the `jobs-scan` task on a
//! worker core (never the render core), AFTER the bar is painted (`desktopbuild::settled`), one directory blob per
//! chunk ([`MountTable::read_dir_kinds`] — names and kinds, no inode reads), a 1 ms sleep between chunks. Then the
//! worker reads the stamp the login owed (`assoc::stamp_owed`, first, CONTINUEIGNITE B1115) and builds the registry (`assoc::build_owed`), off the device-service pass. Lines:
//!   `[jobs] scan pending at=login on=<worker|inline> [cpu=<c>]`
//!   `[jobs] scan chunk=<n>/<m> records=<r> ms=<ms>` (one per directory)
//!   `[jobs] volume=/jobs records=<n> claims=<n> ledger=<n> queue=<n> queries=<n> on=<worker|inline> chunks=<m>
//!    max_chunk_ms=<ms> waited_ms=<bar wait> ms=<total>` (or `volume=absent records=0`).
//! [`counts`] is `None` (pending) until the scan lands. `tests jobscan` (R80: only when asked):
//!   `:: JOBSCAN: on=<worker|inline> chunks=<n> bar_ms=<ms> max_chunk_ms=<ms> pages=<n> -> PASS|FAIL :: state=<s>
//!    bound_ms=50 fallbacks=<n>`.
//!
//! JOBSCAN2 (rmbp-ledger B551) — flight 32: `max_chunk_ms=58` against the bound of 50 (B497's, returned to 50 by
//! VFSTXCOST B522; the input path's 16 ms is HIDSTALL's and is not this walk's). A chunk was ONE whole directory blob
//! (`read_dir_kinds`: path resolve + the full `Vec<DirEntry>` record in one masked transaction), so a big folder
//! (`status/` holds 382 rows) was one hold however the walk was sliced. Now each directory on the native volume is read
//! in PAGES ([`Pager`]): one masked transaction reads the directory's inode and one byte range of its entry blob
//! (`UnaFS::read_data`, no path resolve — the inode id comes from the parent's own entry, `/jobs`'s from its `stat`),
//! the page cursor (byte offset, entries left, an entry split across the page edge) is carried to the next pass, the
//! core breathes between pages, and the page is SIZED BY TIME (halved when one took over half the bound, doubled when
//! one took under an eighth). A page that cannot be read or decoded, or a blob that changed size mid-walk, falls back
//! to the whole-blob listing for that directory (`fallbacks=`). The chunk the bound measures is now the page.
//!   `[jobs] scan chunk=<n>/<m> records=<r> pages=<p> page_max_ms=<ms> ms=<ms>` (one per directory)

use crate::fs::vfs::{MountTable, NodeKind};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering::{AcqRel, Acquire, Relaxed, Release}};

/// 0 = never asked, 1 = pending (the scan is running), 2 = landed.
static STATE: AtomicU8 = AtomicU8::new(0);
static CLAIMS: AtomicU32 = AtomicU32::new(0);
static LEDGER: AtomicU32 = AtomicU32::new(0);
static QUEUE: AtomicU32 = AtomicU32::new(0);
static QUERIES: AtomicU32 = AtomicU32::new(0);
static CHUNKS: AtomicU32 = AtomicU32::new(0);
static MAX_CHUNK_MS: AtomicU64 = AtomicU64::new(0);
/// JOBSCAN2 (B551): the page transactions the last scan took, and the directories that fell back to one whole blob.
static PAGES: AtomicU32 = AtomicU32::new(0);
static FALLBACKS: AtomicU32 = AtomicU32::new(0);
/// The bound one chunk (one page transaction) is held to — B497's 50 ms, returned by VFSTXCOST (B522).
pub const CHUNK_BOUND_MS: u64 = 50;
/// A page's byte range: start, floor, ceiling (time decides between floor and ceiling).
const PAGE_START: u64 = 8 * 1024;
const PAGE_MIN: u64 = 4 * 1024;
const PAGE_MAX: u64 = 64 * 1024;
/// A directory entry's name longer than this is a corrupt blob (the walk falls back).
const NAME_MAX: u64 = 4096;
static ON_WORKER: AtomicBool = AtomicBool::new(false);
/// How long the worker waits for the bar before scanning anyway.
pub const BAR_WAIT_MS: u64 = 10_000; // KVMLAT2 (B576): also the HDA bring-up's fallback (`drivers/hda.rs` `bar_holds`)

/// What `/jobs` holds, once the scan has landed.
#[derive(Clone, Copy)]
pub struct Counts {
    pub records: u32,
    pub claims: u32,
    pub ledger: u32,
    pub queue: u32,
    pub queries: u32,
}

/// The counts, or `None` while the scan is pending (or was never asked). No UI reads them yet (the numbers live on
/// the wire line; Quarry lists `/jobs/...` directly) — this is the read a surface takes.
pub fn counts() -> Option<Counts> {
    if STATE.load(Acquire) != 2 {
        return None;
    }
    let (c, l, q) = (CLAIMS.load(Relaxed), LEDGER.load(Relaxed), QUEUE.load(Relaxed));
    Some(Counts { records: c + l + q, claims: c, ledger: l, queue: q, queries: QUERIES.load(Relaxed) })
}

/// `idle` · `pending` · `landed`.
pub fn state() -> &'static str {
    match STATE.load(Acquire) {
        1 => "pending",
        2 => "landed",
        _ => "idle",
    }
}

fn sub(name: &str) -> String {
    format!("{}/{}", jobs_core::ROOT, name)
}

/// `login ok`: the scan is owed. It runs on the `jobs-scan` worker task (x86 and aarch64, JOBS-INLINE-ARM B1136); with no worker core, inline (still chunked).
pub fn owe() {
    #[cfg(not(feature = "tests-at-boot"))]
    ensure_tests();
    if STATE.swap(1, AcqRel) == 1 {
        return; // a scan is already in flight
    }
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if let Some(cpu) = worker_place() {
        crate::fs::assoc::take_to_worker();
        ON_WORKER.store(true, Relaxed);
        if !crate::boot::session_fold() { serial_println!("[jobs] scan pending at=login on=worker cpu={}", cpu); } // CONTINUEREST (rmbp-ledger B1121): folds on the session press into `[session] opened … deferred=` (boot.rs tail); the inline arm below always prints. LINE-NEUTRAL, code first
        spawn_scan(cpu);
        return;
    }
    ON_WORKER.store(false, Relaxed);
    serial_println!("[jobs] scan pending at=login on=inline");
    scan(0);
}

/// Is the bar painted (the desktop built and its first paint read back)? `true` where no desktop object exists.
fn bar_settled() -> bool {
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    {
        crate::video::desktopbuild::settled()
    }
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    {
        true
    }
}

/// `jobs-scan`: wait (bounded) for the bar, scan, then build the registry the login owed. Exits when done.
#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
fn worker(_: usize) {
    let t0 = crate::arch::ms(); let mut waits = 0u64; // JOBS-INLINE-ARM (B1136): `waits` bounds the bar wait where the clock is stuck (QEMU raspi4b; file tail)
    while !bar_settled() && !bar_wait_over(t0, &mut waits) {
        nap(10);
    }
    #[cfg(feature = "wc")] { crate::fs::assoc::stamp_owed(); } scan(crate::arch::ms().saturating_sub(t0)); // CONTINUEIGNITE (B1115): the login's stamp read is the worker's FIRST job after the bar (before the /jobs walk: the shortest unpublished window). LINE-NEUTRAL, code first
    crate::fs::assoc::build_owed(); // FILETYPES (B423): the owed registry, here — not on the pass that pumps hid and paints the bar
}

/// One chunk: one directory blob (one UnaFS transaction). `(files, sub-folders, ms)`. JOBSCAN2 (B551): the fallback — a
/// non-native volume, or a directory whose paged walk failed.
fn chunk(mt: &MountTable, dir: &str, nested: bool) -> (u32, Vec<String>, u64) {
    let c0 = crate::arch::ms();
    let mut files = 0u32;
    let mut subs = Vec::new();
    if let Ok(list) = mt.read_dir_kinds(dir) {
        for (name, kind) in list {
            match kind {
                NodeKind::File => files += 1,
                NodeKind::Dir if nested => subs.push(format!("{}/{}", dir, name)),
                NodeKind::Dir => {}
            }
        }
    }
    (files, subs, crate::arch::ms().saturating_sub(c0))
}

/// Between chunks: the core is unmasked and the scheduler runs the rest (the hid pump, the IPIs).
fn breathe() {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if ON_WORKER.load(Relaxed) {
        nap(1);
    }
}

/// JOBSCAN2 (B551): ONE directory of the native volume read in pages. The blob is UnaFS's `Vec<DirEntry>` record
/// (unafs `codec.rs` §R1: a `u64` count, then per entry `u64` name length ‖ UTF-8 ‖ `u64` inode id ‖ `u32` kind, all
/// LE); the fields below are the CURSOR carried from one page transaction to the next.
struct Pager {
    id: u64,
    /// The blob's size at the first page; a different size later (the directory changed mid-walk) fails the walk.
    size: u64,
    /// The next unread byte of the blob.
    off: u64,
    /// Entries not yet decoded (the count header, once read).
    left: u64,
    head: bool,
    /// The bytes of an entry split across the page edge, kept for the next page (never re-read).
    carry: Vec<u8>,
    pages: u32,
    max_ms: u64,
}

fn le64(b: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[..8]);
    u64::from_le_bytes(a)
}

impl Pager {
    fn new(id: u64) -> Self {
        Pager { id, size: 0, off: 0, left: 0, head: false, carry: Vec::new(), pages: 0, max_ms: 0 }
    }

    /// One page: one MOUNT transaction (`with_unafs_read`: masked on an xHCI-backed mount, before the first bind or off x86 `wc`; preempt-off with interrupts on on a card/AHCI/NVMe one) — the inode, then `want` bytes from the cursor — decoded outside it.
    /// `Ok(true)` once every entry is decoded; `Err` = fall back to the whole blob.
    fn page(&mut self, want: &mut u64, on: &mut dyn FnMut(&str, u64, u32)) -> Result<bool, ()> {
        let (id, off, size0, first, w) = (self.id, self.off, self.size, self.pages == 0, *want);
        let c0 = crate::arch::ms();
        let got = crate::fs::unafs::with_unafs_read(|fs| -> Result<(u64, Vec<u8>), ()> {
            let ino = fs.read_inode(id).map_err(|_| ())?;
            if ino.kind != ::unafs::FileKind::Directory || (!first && ino.size != size0) {
                return Err(());
            }
            let n = w.min(ino.size.saturating_sub(off));
            let b = if n == 0 { Vec::new() } else { fs.read_data(id, off, n).map_err(|_| ())? };
            Ok((ino.size, b))
        });
        let ms = crate::arch::ms().saturating_sub(c0);
        self.pages += 1;
        self.max_ms = self.max_ms.max(ms);
        // Sized by TIME: the next page halves past half the bound, doubles under an eighth of it.
        if ms * 2 > CHUNK_BOUND_MS {
            *want = (*want / 2).max(PAGE_MIN);
        } else if ms * 8 < CHUNK_BOUND_MS {
            *want = (*want * 2).min(PAGE_MAX);
        }
        let (size, bytes) = match got {
            Ok(Ok(v)) => v,
            _ => return Err(()),
        };
        if first {
            self.size = size;
            if size == 0 {
                return Ok(true); // an empty directory has no record at all
            }
        }
        if bytes.is_empty() && self.off < self.size {
            return Err(()); // no progress
        }
        self.off += bytes.len() as u64;
        let mut buf = core::mem::take(&mut self.carry);
        buf.extend_from_slice(&bytes);
        let mut pos = 0usize;
        if !self.head {
            if buf.len() < 8 {
                self.carry = buf;
                return if self.off >= self.size { Err(()) } else { Ok(false) };
            }
            self.left = le64(&buf);
            if self.left > self.size / 20 {
                return Err(()); // a count the blob cannot hold (an entry is at least 20 bytes)
            }
            self.head = true;
            pos = 8;
        }
        while self.left > 0 {
            let rem = buf.len() - pos;
            if rem < 8 {
                break;
            }
            let nl = le64(&buf[pos..]);
            if nl > NAME_MAX {
                return Err(());
            }
            let need = 8 + nl as usize + 12;
            if rem < need {
                break;
            }
            let name = core::str::from_utf8(&buf[pos + 8..pos + 8 + nl as usize]).map_err(|_| ())?;
            let ino = le64(&buf[pos + 8 + nl as usize..]);
            let k = &buf[pos + 16 + nl as usize..pos + need];
            let kind = u32::from_le_bytes([k[0], k[1], k[2], k[3]]);
            if kind > 3 {
                return Err(());
            }
            on(name, ino, kind);
            pos += need;
            self.left -= 1;
        }
        if self.left == 0 {
            return Ok(true);
        }
        self.carry = buf[pos..].to_vec();
        if self.off >= self.size { Err(()) } else { Ok(false) }
    }
}

/// What one directory's walk yields: `(files, sub-folders (path, inode id), pages, page_max_ms, ms)`.
type Walked = (u32, Vec<(String, u64)>, u32, u64, u64);

/// JOBSCAN2 (B551): `dir` (inode `id`) in pages, the core breathing between them; `nested` keeps its sub-folders.
/// `None` = a page failed — the caller lists the whole blob instead.
fn walk_paged(dir: &str, id: u64, nested: bool, want: &mut u64) -> Option<Walked> {
    let t0 = crate::arch::ms();
    let mut p = Pager::new(id);
    let mut files = 0u32;
    let mut subs: Vec<(String, u64)> = Vec::new();
    loop {
        let r = p.page(want, &mut |name: &str, ino: u64, kind: u32| {
            if name == "." || name == ".." || kind == 3 {
                return; // `.`/`..` and unafs's System objects are not names here (vfs.rs `read_dir_kinds`' filter)
            }
            match kind {
                1 if nested => subs.push((format!("{}/{}", dir, name), ino)),
                1 => {}
                _ => files += 1, // File and Symlink: vfs.rs `native_kind` calls both a file
            }
        });
        match r {
            Ok(true) => break,
            Ok(false) => breathe(),
            Err(()) => {
                PAGES.fetch_add(p.pages, Relaxed);
                MAX_CHUNK_MS.fetch_max(p.max_ms, Relaxed);
                return None;
            }
        }
    }
    PAGES.fetch_add(p.pages, Relaxed);
    breathe();
    Some((files, subs, p.pages, p.max_ms, crate::arch::ms().saturating_sub(t0)))
}

/// One directory: paged when its inode id is known (the native volume), else — or when a page fails — one whole
/// blob (`chunk`, counted in `fallbacks=`).
fn walk(mt: &MountTable, dir: &str, id: Option<u64>, nested: bool, want: &mut u64) -> Walked {
    if let Some(id) = id {
        if let Some(w) = walk_paged(dir, id, nested, want) {
            return w;
        }
        FALLBACKS.fetch_add(1, Relaxed);
    }
    let (f, subs, ms) = chunk(mt, dir, nested);
    PAGES.fetch_add(1, Relaxed); // one whole-blob transaction
    breathe();
    (f, subs.into_iter().map(|p| (p, 0u64)).collect(), 1, ms, ms)
}

fn scan(waited_ms: u64) {
    let t0 = crate::arch::ms();
    let mt = crate::shell::vfs_mount_table();
    PAGES.store(0, Relaxed);
    FALLBACKS.store(0, Relaxed);
    MAX_CHUNK_MS.store(0, Relaxed);
    let root_id = match mt.stat(jobs_core::ROOT) {
        Ok(s) if matches!(s.kind, NodeKind::Dir) => s.id,
        _ => {
            for a in [&CLAIMS, &LEDGER, &QUEUE, &QUERIES, &CHUNKS] {
                a.store(0, Relaxed);
            }
            STATE.store(2, Release);
            serial_println!("[jobs] volume=absent records=0");
            ensure_tests();
            return;
        }
    };
    // JOBSCAN2 (B551): pages need the native volume's inode ids — `/jobs`'s from its stat, each folder's from its
    // parent's entry. Any other volume (or no id) walks whole blobs as before.
    let native = mt.volume_name(jobs_core::ROOT).map(|n| n == "native").unwrap_or(false);
    let mut want = PAGE_START;
    let mut ids: Vec<(String, u64)> = Vec::new();
    let mut max_ms = 0u64;
    if let (true, Some(rid)) = (native, root_id) {
        match walk_paged(jobs_core::ROOT, rid, true, &mut want) {
            Some((_, subs, _, pm, _)) => {
                ids = subs;
                max_ms = pm;
            }
            None => {
                FALLBACKS.fetch_add(1, Relaxed);
            }
        }
    }
    let paged = !ids.is_empty();
    let id_of = |path: &str| -> Option<u64> { ids.iter().find(|(p, _)| p == path).map(|(_, i)| *i) };
    // The four top folders first (m is known once their sub-folders are), then ledger/queue's sub-folders.
    let top: [(&str, bool, &AtomicU32); 4] =
        [(jobs_core::STATUS_DIR, false, &CLAIMS), (jobs_core::LEDGER_DIR, true, &LEDGER), (jobs_core::QUEUE_DIR, true, &QUEUE), (jobs_core::QUERIES_DIR, false, &QUERIES)];
    let mut tally = [0u32; 4];
    let mut said: Vec<(u32, u32, u64, u64)> = Vec::new();
    let mut rest: Vec<(usize, String, u64)> = Vec::new();
    for (i, (name, nested, _)) in top.iter().enumerate() {
        let path = sub(name);
        // A top folder absent from `/jobs`'s own listing counts 0 (the whole-blob read of it would fail the same way).
        let id = if paged { id_of(&path) } else { None };
        let (f, subs, pages, pm, ms) = if paged && id.is_none() { (0, Vec::new(), 0, 0, 0) } else { walk(&mt, &path, id, *nested, &mut want) };
        tally[i] += f;
        max_ms = max_ms.max(pm);
        said.push((f, pages, pm, ms));
        rest.extend(subs.into_iter().map(|(p, id)| (i, p, id)));
    }
    let m = said.len() + rest.len();
    for (n, (f, pages, pm, ms)) in said.iter().enumerate() {
        serial_println!("[jobs] scan chunk={}/{} records={} pages={} page_max_ms={} ms={}", n + 1, m, f, pages, pm, ms);
    }
    for (k, (i, path, id)) in rest.iter().enumerate() {
        let id = if paged && *id != 0 { Some(*id) } else { None };
        let (f, _, pages, pm, ms) = walk(&mt, path, id, false, &mut want);
        tally[*i] += f;
        max_ms = max_ms.max(pm);
        serial_println!("[jobs] scan chunk={}/{} records={} pages={} page_max_ms={} ms={}", said.len() + k + 1, m, f, pages, pm, ms);
    }
    for (i, (_, _, a)) in top.iter().enumerate() {
        a.store(tally[i], Relaxed);
    }
    CHUNKS.store(m as u32, Relaxed);
    let max_ms = max_ms.max(MAX_CHUNK_MS.load(Relaxed)); // + a failed walk's pages (counted before it fell back)
    MAX_CHUNK_MS.store(max_ms, Relaxed);
    STATE.store(2, Release);
    serial_println!(
        "[jobs] volume={} records={} claims={} ledger={} queue={} queries={} on={} chunks={} max_chunk_ms={} waited_ms={} ms={} pages={} fallbacks={} paged={} page_bytes={}",
        jobs_core::ROOT,
        tally[0] + tally[1] + tally[2],
        tally[0],
        tally[1],
        tally[2],
        tally[3],
        if ON_WORKER.load(Relaxed) { "worker" } else { "inline" },
        m,
        max_ms,
        waited_ms,
        crate::arch::ms().saturating_sub(t0),
        PAGES.load(Relaxed),
        FALLBACKS.load(Relaxed),
        if paged { "yes" } else { "no" },
        want
    );
    ensure_tests(); // where the tests run as they are registered, there is a scan to judge only now
}

/// Register `tests jobscan` once (from [`owe`]).
fn ensure_tests() {
    static DONE: AtomicBool = AtomicBool::new(false);
    if !DONE.swap(true, AcqRel) {
        crate::tests::register("jobscan", selftest); crate::tests::register("jobsui", ui_selftest); // JOBSUI (B511): `tests jobsui`
    }
}

/// `tests jobscan` (R80: only when asked) — reads what the login's scan recorded; runs nothing.
fn selftest() {
    let landed = STATE.load(Acquire) == 2;
    let on = if ON_WORKER.load(Relaxed) { "worker" } else { "inline" };
    let (chunks, max_ms) = (CHUNKS.load(Relaxed), MAX_CHUNK_MS.load(Relaxed));
    #[cfg(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware")))]
    let bar_ms = crate::video::desktopbuild::last_bar_ms();
    #[cfg(not(any(all(target_arch = "x86_64", feature = "wc"), all(target_arch = "aarch64", feature = "desktop_firmware"))))]
    let bar_ms: Option<u64> = None;
    let bar_ok = bar_ms.map_or(true, |b| b <= 200);
    let pass = landed && on == "worker" && max_ms <= CHUNK_BOUND_MS && bar_ok; // VFSTXCOST (B522): the chunk bound is 50 again — the fixed per-transaction cost was the one-window read-ahead cache (fs/unafs.rs `RaSet`); JOBSCAN2 (B551): the chunk is one PAGE now
    let bar = bar_ms.map_or(String::from("none"), |b| format!("{}", b));
    serial_println!(
        ":: JOBSCAN: on={} chunks={} bar_ms={} max_chunk_ms={} pages={} -> {} :: state={} bound_ms={} fallbacks={}",
        on, chunks, bar, max_ms, PAGES.load(Relaxed), if pass { "PASS" } else { "FAIL" }, state(), CHUNK_BOUND_MS, FALLBACKS.load(Relaxed)
    );
}

// ── JOBSNEXT (rmbp-ledger B506): `jobs next [n] [track]` — the next wave on the glass ─────────────────────────────
// Peter, 2026-10-07: "why do i have to tell you that there's more to do after every single boot". The shell's
// `jobs next` reads `/jobs/owed` (the flight's §3, written by Mica) and the track's records through the VFS and
// prints `jobs_core::rank_next` — the SAME ranking `mica jobs next` prints on the host (R79: one ranker). A verb
// Peter types, never a boot step (R80).
//
// JOBSNEXTMASK (rmbp-ledger B519). Flight 28 (f28-boot1.log 12:22:43–12:23:14Z): `jobs next` asked the volume's
// attribute index (`mt.query`) — ONE `with_unafs` transaction per expression, each a whole-volume walk under the
// IRQ mask (`job:status == "open"` matches across all 1707 records) — and the render task's console-launch step sat
// behind that hold 35 s (`handler=console-launch masked_ms=36303`); the whole verb took 111 s. Now `jobs next` reads
// the way JOBSCAN does: the track's two folders one directory blob per chunk (`read_dir_kinds`, no inode read per
// row), then one record per chunk (its attributes; for a record `rank_next` reads — `job:status == "open"` or a §3
// `job:arc` — its body), the core unmasked and a 1 ms sleep between chunks. The subset is the one the index returned,
// so `rank_next` returns what it returned. It never runs on the render task: on the x86 desktop the verb POSTS the
// read to a `jobs-read` task on JOBSCAN's worker core (`smp::worker_cpu(0)`, never the render core), says so, and
// returns; the worker prints the ranked wave to the wire and into the shell transcript (`shelltask::out`) when done.
// The records it read stay RESIDENT (the kernel only reads `/jobs` — Mica writes it on the host, a new card is a new
// boot): the next `jobs next` for that track ranks from them without touching the volume (`via=resident`). JOBSCAN's
// own scan keeps names and counts only, not records, so the first `jobs next` of a boot always reads.
// LOCKREG (B414): each chunk's transaction holds `unafs::MOUNT` (a `sync::Mutex`, so a registered class) under the
// mask; a hold over 50 ms is named by `[lock] held-too-long name=unafs.rs:…` and the line's `max_chunk_ms` bounds it.
// Wire: `[jobs] next posted track=<t> n=<n> on=worker cpu=<c>` (the shell's line), then
// `[jobs] next flight=f<n> track=rmbp owed=<k> open=<m> ranked=<n> gpu=kepler:<id>,intel:<id> read=<r>
//  via=<walk|resident> on=<worker|inline|resident> ms=<t> chunks=<n> max_chunk_ms=<ms>`
// then one tab-separated row per rank (`<rank> <id> <name> <status> <ledger row> -`).

use crate::fs::vfs::AttrValue;
use alloc::string::ToString;

/// The track the glass ranks when none is typed (the rMBP's own queue).
pub const NEXT_TRACK: &str = "rmbp";

/// What a `jobs next` read left resident: the track, `/jobs/owed`'s flight and names, the records `rank_next` reads.
struct Resident {
    track: String,
    flight: String,
    names: Vec<String>,
    recs: Vec<jobs_core::Record>,
}

static RESIDENT: crate::sync::Mutex<Option<Resident>> = crate::sync::Mutex::new(None);
/// A `jobs-read` task is running (one at a time; a second ask is told so, never queued behind it).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static READ_BUSY: AtomicBool = AtomicBool::new(false);
/// The posted read: (`0` = `jobs next`, `1` = the `jobs` items), n, track (`""` = every queue).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
static READ_REQ: crate::sync::Mutex<Option<(u8, usize, String, u32)>> = crate::sync::Mutex::new(None);

/// Between a read's chunks: on the worker, the core is unmasked and the scheduler runs the rest.
fn rest(on_worker: bool) {
    #[cfg(target_arch = "x86_64")]
    if on_worker {
        crate::arch::sched::sleep_ms(1);
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = on_worker;
}

/// A record from its `list_attrs` answer and its body.
fn record_of(kv: Vec<(String, AttrValue)>, body: String) -> Option<jobs_core::Record> {
    let mut attrs: Vec<(String, String)> = Vec::new();
    let mut seq = 0i64;
    for (k, v) in kv {
        match v {
            AttrValue::Int(i) if k == jobs_core::K_SEQ => seq = i,
            AttrValue::Str(s) if k.starts_with(jobs_core::job_ns()) => attrs.push((k, s)),
            _ => {}
        }
    }
    jobs_core::record_from_volume(&attrs, seq, body)
}

/// A file's body (one `stat`, one `read`: two short transactions).
fn body_of(mt: &MountTable, path: &str) -> Option<String> {
    let b = mt.read_whole(path, 1 << 20).ok()?; // BUSYACCOUNTS (SR10241): the whole body or nothing — an unreadable body is never "" (the record would carry an empty body)
    Some(String::from_utf8(b).unwrap_or_default())
}

/// `/jobs/owed` back: (`f<n>`, names); empty when the card's volume predates it.
fn owed(mt: &MountTable) -> (String, Vec<String>) {
    let path = sub(jobs_core::OWED_FILE);
    let flight = match mt.get_attr(&path, jobs_core::K_FLIGHT, crate::fs::vfs::KERNEL_PRINCIPAL) {
        Ok(AttrValue::Str(s)) => s,
        _ => String::new(),
    };
    let body = body_of(mt, &path).unwrap_or_default(); // the owed list is display (the `jobs` verb's header), never written back
    (flight, body.lines().filter(|l| !l.is_empty()).map(|l| l.to_string()).collect())
}

/// The ranked lines (header first) from records in hand.
fn rank_lines(r: &Resident, n: usize, read: usize, via: &str, on: &str, t0: u64, chunks: u32, max_ms: u64) -> Vec<String> {
    let ranked = jobs_core::rank_next(&r.recs, &r.names, &r.track, n);
    let head = jobs_core::next_header(&r.recs, &ranked, &r.flight, r.names.len(), &r.track);
    let mut out = alloc::vec![format!(
        "{} read={} via={} on={} ms={} chunks={} max_chunk_ms={}",
        head,
        read,
        via,
        on,
        crate::arch::ms().saturating_sub(t0),
        chunks,
        max_ms
    )];
    for (k, t) in ranked.iter().enumerate() {
        out.push(jobs_core::next_row(&r.recs, k + 1, t, ""));
    }
    out
}

/// The resident records' ranking for `track`, or `None` (nothing resident for it). Touches no volume.
fn next_resident(n: usize, track: &str) -> Option<Vec<String>> {
    let t0 = crate::arch::ms();
    let g = RESIDENT.lock();
    let r = g.as_ref().filter(|r| r.track == track)?;
    Some(rank_lines(r, n, r.recs.len(), "resident", "resident", t0, 0, 0))
}

/// THE READ, chunked: `/jobs/owed`, the track's queue and ledger folders one blob each, then one record per chunk.
fn next_read(n: usize, track: &str, on_worker: bool) -> Vec<String> {
    let t0 = crate::arch::ms();
    let mt = crate::shell::vfs_mount_table();
    if !matches!(mt.stat(jobs_core::ROOT), Ok(s) if matches!(s.kind, NodeKind::Dir)) {
        return alloc::vec![String::from("[jobs] next volume=absent ranked=0")];
    }
    let mut chunks = 1u32;
    let c0 = crate::arch::ms();
    let (flight, names) = owed(&mt);
    let mut max_ms = crate::arch::ms().saturating_sub(c0);
    rest(on_worker);
    let mut paths: Vec<String> = Vec::new();
    for top in [jobs_core::QUEUE_DIR, jobs_core::LEDGER_DIR] {
        let dir = format!("{}/{}", sub(top), track);
        let c0 = crate::arch::ms();
        if let Ok(list) = mt.read_dir_kinds(&dir) {
            paths.extend(list.into_iter().filter(|(_, k)| matches!(k, NodeKind::File)).map(|(nm, _)| format!("{}/{}", dir, nm)));
        }
        chunks += 1;
        max_ms = max_ms.max(crate::arch::ms().saturating_sub(c0));
        rest(on_worker);
    }
    let mut recs: Vec<jobs_core::Record> = Vec::new();
    for p in &paths {
        let c0 = crate::arch::ms();
        if let Ok(kv) = mt.list_attrs(p, crate::fs::vfs::KERNEL_PRINCIPAL) {
            // The index's subset: every OPEN record and every record carrying a §3 name.
            let s = |key: &str| kv.iter().find(|(a, _)| a == key).and_then(|(_, v)| match v {
                AttrValue::Str(s) => Some(s.as_str()),
                _ => None,
            });
            let keep = s(jobs_core::K_STATUS) == Some("open") || s(jobs_core::K_ARC).is_some_and(|a| names.iter().any(|nm| nm == a));
            if keep {
                if let Some(r) = body_of(&mt, p).and_then(|b| record_of(kv, b)) { // BUSYACCOUNTS (SR10241): an unreadable body leaves the record out, never an empty body
                    recs.push(r);
                }
            }
        }
        chunks += 1;
        max_ms = max_ms.max(crate::arch::ms().saturating_sub(c0));
        rest(on_worker);
    }
    let r = Resident { track: track.to_string(), flight, names, recs };
    let out = rank_lines(&r, n, r.recs.len(), "walk", if on_worker { "worker" } else { "inline" }, t0, chunks, max_ms);
    *RESIDENT.lock() = Some(r);
    out
}

/// Post a read to the `jobs-read` task on JOBSCAN's worker core; `Some(cpu)` when posted, `None` when this build has
/// no worker (the caller reads inline, still chunked). `Err` = a read is already running.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn post(kind: u8, n: usize, track: &str) -> Result<Option<usize>, ()> {
    let Some(cpu) = crate::arch::smp::worker_cpu(0) else { return Ok(None) };
    if READ_BUSY.swap(true, AcqRel) {
        return Err(());
    }
    *READ_REQ.lock() = Some((kind, n, track.to_string(), crate::fs::pathauth::session_gen()));
    crate::arch::sched::spawn("jobs-read", read_worker, 0, cpu, crate::arch::sched::PRIO_NORMAL);
    Ok(Some(cpu))
}

#[cfg(not(all(target_arch = "x86_64", feature = "wc")))]
fn post(_kind: u8, _n: usize, _track: &str) -> Result<Option<usize>, ()> {
    Ok(None)
}

/// A line the worker answers with: the wire, and the shell transcript (the render pass drains it, never waits).
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
/// JOBSLATELINE (SR10468): the transcript is the open login's, so an answer asked for in one that has ended (`born`) goes to
/// the wire alone.
fn say(l: &str, born: u32) {
    serial_println!("{}", l);
    if crate::fs::pathauth::session_gen() != born {
        return;
    }
    crate::shelltask::out(&l.replace('\t', "  "));
}

/// `jobs-read`: run the posted read, print its answer, exit.
#[cfg(all(target_arch = "x86_64", feature = "wc"))]
fn read_worker(_: usize) {
    let req = READ_REQ.lock().take();
    if let Some((kind, n, track, born)) = req {
        if kind == 0 {
            for l in next_read(n, &track, true) {
                say(&l, born);
            }
        } else {
            let t0 = crate::arch::ms();
            let (items, read, chunks, max_ms) = open_items_at(n, if track.is_empty() { None } else { Some(track.as_str()) }, true);
            for l in item_lines(&items) {
                say(&l, born);
            }
            UI_ITEMS_SHOWN.store(items.len() as u32, Relaxed);
            serial_println!(
                "[jobsui] verb=jobs items_shown={} read={} on=worker chunks={} max_chunk_ms={} ms={}",
                items.len(),
                read,
                chunks,
                max_ms,
                crate::arch::ms().saturating_sub(t0)
            );
        }
    }
    READ_BUSY.store(false, Release);
}

/// `jobs next [n] [track]` from the shell: the resident ranking if there is one (no volume), else the read POSTED to
/// the worker (one line back: `[jobs] next posted …`; the wave prints when it lands), else — no worker in this build —
/// the same chunked read inline. Both the console and the serial wire get the lines returned.
pub fn next_lines(n: usize, track: &str) -> Vec<String> {
    if let Some(l) = next_resident(n, track) {
        return l;
    }
    match post(0, n, track) {
        Ok(Some(cpu)) => alloc::vec![format!("[jobs] next posted track={} n={} on=worker cpu={} (the wave prints when the worker lands it)", track, n, cpu)],
        Err(()) => alloc::vec![String::from("[jobs] next busy: a /jobs read is running on the worker — its answer prints when it lands")],
        Ok(None) => next_read(n, track, false),
    }
}

// ── JOBSUI (rmbp-ledger B511) — the jobs on the glass ─────────────────────────────────────────────────────────────────
// Peter (2026-10-07): "what happened to the new jobs queue?" — the counts and the queue's open items, VISIBLE, not only
// on the wire. Mica (`handlers/mica`, CODEX §2's Ledger) owns the view's shape — `jobs_core`'s `counts_line` /
// `item_row` / `shown_open` / `last_flight`, which `mica jobs view` renders on the host; the kernel FULFILS the reads
// (R79): the four counts from the landed scan ([`counts`]), the items straight off `/jobs/queue/<track>` through the
// VFS. Surfaces: the `jobs` shell verb ([`shell_verb`]) and Quarry's status line under `/jobs` ([`status_text`]).
// While the scan is pending every surface says `jobs scanning…` (`scanning...` on the glass), never zeros.
// Wire: `[jobsui] verb=jobs counts=<landed|pending> items_shown=<n> read=<files> ms=<ms>`;
//       `[jobsui] quarry status=<pending|landed> text=<the line drawn>` (once per change);
//       `tests jobsui` → `:: JOBSUI: counts=ok pending_said=1 items_shown=<n> -> PASS :: …` (R80: only when asked).

/// Times a surface drew the pending line (the live half of `pending_said`).
static UI_PENDING_DRAWN: AtomicU32 = AtomicU32::new(0);
/// The last `jobs` verb's item count.
static UI_ITEMS_SHOWN: AtomicU32 = AtomicU32::new(0);
/// Files the item read examines at most (a queue whose first ranks are all closed cannot turn one verb into a scan).
const UI_READ_CAP: u32 = 160;
/// Bytes of an item's line read for its done mark and the flight it names.
const UI_BODY_BYTES: usize = 4096;

/// One open queue item, as the view shows it.
pub struct ViewItem {
    pub name: String,
    pub track: &'static str,
    pub status: String,
    pub flight: String,
}

/// The four counts in `jobs_core`'s view order (records, claims, ledger, queue); `None` while the scan is pending.
pub fn view_counts() -> Option<[u64; 4]> {
    counts().map(|c| [c.records as u64, c.claims as u64, c.ledger as u64, c.queue as u64])
}

/// The counts line a glass surface draws (`jobs records=… claims=… ledger=… queue=…`, or `jobs scanning...`).
pub fn status_text() -> String {
    let c = view_counts();
    if c.is_none() {
        UI_PENDING_DRAWN.fetch_add(1, Relaxed);
    }
    jobs_core::glass(&jobs_core::counts_line(c))
}

/// The queue's open items by rank (track by track in `jobs_core::QUEUES` order, each in its `job:seq` order), at most
/// `n`, optionally one `track` only. Reads `/jobs` through the VFS: one listing per track, then per item one attribute
/// read (its `job:status`) and, for an open one, its line's head. `(items, files examined)`.
pub fn open_items(n: usize, track: Option<&str>) -> (Vec<ViewItem>, u32) {
    let (items, read, _, _) = open_items_at(n, track, false);
    (items, read)
}

/// [`open_items`] as JOBSCAN's chunked reader (JOBSNEXTMASK, B519): each listing and each item is its own chunk, and
/// on the worker ([`rest`]) the core sleeps 1 ms between them. `(items, files examined, chunks, max_chunk_ms)`.
fn open_items_at(n: usize, track: Option<&str>, on_worker: bool) -> (Vec<ViewItem>, u32, u32, u64) {
    let mt = crate::shell::vfs_mount_table();
    let mut out: Vec<ViewItem> = Vec::new();
    let mut read = 0u32;
    let (mut chunks, mut max_ms) = (0u32, 0u64);
    for (t, _) in jobs_core::QUEUES.iter() {
        if out.len() >= n || read >= UI_READ_CAP {
            break;
        }
        if track.is_some_and(|w| w != *t) {
            continue;
        }
        let dir = format!("{}/{}/{}", jobs_core::ROOT, jobs_core::QUEUE_DIR, t);
        let c0 = crate::arch::ms();
        let listed = mt.read_dir_kinds(&dir);
        chunks += 1;
        max_ms = max_ms.max(crate::arch::ms().saturating_sub(c0));
        rest(on_worker);
        let Ok(list) = listed else { continue };
        let mut names: Vec<String> = list.into_iter().filter(|(_, k)| matches!(k, NodeKind::File)).map(|(nm, _)| nm).collect();
        jobs_core::rank_order(&mut names);
        for nm in names {
            if out.len() >= n || read >= UI_READ_CAP {
                break;
            }
            read += 1;
            let path = format!("{}/{}", dir, nm);
            let c0 = crate::arch::ms();
            let item = open_item(&mt, &path, &nm, *t);
            chunks += 1;
            max_ms = max_ms.max(crate::arch::ms().saturating_sub(c0));
            rest(on_worker);
            if let Some(it) = item {
                out.push(it);
            }
        }
    }
    (out, read, chunks, max_ms)
}

/// One queue file as a view item, or `None` (unreadable, not open, or marked done in its line).
fn open_item(mt: &MountTable, path: &str, nm: &str, t: &'static str) -> Option<ViewItem> {
    let Ok(attrs) = mt.list_attrs(path, crate::fs::vfs::KERNEL_PRINCIPAL) else { return None };
    let attr = |k: &str| -> String {
        attrs.iter().find(|(a, _)| a == k).and_then(|(_, v)| match v {
            crate::fs::vfs::AttrValue::Str(s) => Some(s.clone()),
            _ => None,
        }).unwrap_or_default()
    };
    let status = attr(jobs_core::K_STATUS);
    if status != "open" {
        return None;
    }
    let head = mt.read(path, 0, UI_BODY_BYTES).unwrap_or_default();
    let body = match core::str::from_utf8(&head) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&head[..e.valid_up_to()]).unwrap_or(""),
    };
    if !jobs_core::shown_open(&status, body) {
        return None;
    }
    let flight = jobs_core::last_flight(&attr(jobs_core::K_FLIGHT), body);
    Some(ViewItem { name: jobs_core::queue_name(nm).1, track: t, status, flight })
}

/// The item section the `jobs` verb prints (the same words inline or from the worker).
fn item_lines(items: &[ViewItem]) -> Vec<String> {
    if items.is_empty() {
        return alloc::vec![String::from("  no open queue items on /jobs")];
    }
    let mut out = alloc::vec![String::from("  open queue items (rank = the queue's order):")];
    for (i, it) in items.iter().enumerate() {
        out.push(jobs_core::glass(&jobs_core::item_row(i + 1, &it.name, it.track, &it.status, &it.flight)));
    }
    out
}

/// `jobs [<track>|bg|next]` — the read: the counts, then the queue's top ten open items. Returns `true` when the
/// caller lists its background programs after (bare `jobs` keeps BGRUN-1's reaper; `jobs bg` is that list alone).
pub fn shell_verb(args: &[&str], console: &mut crate::console::Console) -> bool {
    let track = match args.first().copied() {
        None => None,
        Some("bg") => return true,
        Some("next") => {
            // `shell::jobs_next_verb` answers `jobs next` before this verb is reached; the same post if one arrives here.
            let n = args.get(1).and_then(|s| s.parse::<usize>().ok()).unwrap_or(13).clamp(1, 64);
            for l in next_lines(n, args.get(2).copied().unwrap_or(NEXT_TRACK)) {
                serial_println!("{}", l);
                console.println(&l.replace('\t', "  "));
            }
            return false;
        }
        Some(w) if jobs_core::QUEUES.iter().any(|(t, _)| *t == w) => Some(w),
        Some(_) => {
            console.println("usage: jobs [rmbp|orin|pi|trunk|bg|next]   (the jobs on /jobs, then background programs)");
            return false;
        }
    };
    let t0 = crate::arch::ms();
    if state() == "idle" {
        owe(); // asked (R80): a session that never logged in scans now, the same chunked scan
    }
    let landed = counts().is_some();
    console.println(&status_text());
    // JOBSNEXTMASK (B519): the item read goes to the worker (JOBSCAN's chunked reader); the counts above are resident.
    match post(1, jobs_core::VIEW_ITEMS, track.unwrap_or("")) {
        Ok(Some(cpu)) => {
            console.println("  open queue items: reading /jobs on the worker — they print when it lands");
            serial_println!("[jobsui] verb=jobs counts={} items=posted on=worker cpu={} ms={}", if landed { "landed" } else { "pending" }, cpu, crate::arch::ms().saturating_sub(t0));
        }
        Err(()) => console.println("  open queue items: a /jobs read is running on the worker — its answer prints when it lands"),
        Ok(None) => {
            let (items, read) = open_items(jobs_core::VIEW_ITEMS, track);
            for l in item_lines(&items) {
                console.println(&l);
            }
            UI_ITEMS_SHOWN.store(items.len() as u32, Relaxed);
            serial_println!(
                "[jobsui] verb=jobs counts={} items_shown={} read={} ms={}",
                if landed { "landed" } else { "pending" },
                items.len(),
                read,
                crate::arch::ms().saturating_sub(t0)
            );
        }
    }
    if track.is_none() {
        console.println("background programs:");
    }
    track.is_none()
}

/// `tests jobsui` (R80: only when asked) — the counts as drawn, the pending line's words, the items the view shows.
fn ui_selftest() {
    let c = view_counts();
    let counts = match c {
        Some(v) => {
            let l = jobs_core::counts_line(Some(v));
            if v[0] == v[1] + v[2] + v[3] && l.contains(&format!("queue={}", v[3])) && !jobs_core::says_pending(&l) { "ok" } else { "FAIL" }
        }
        None => "pending",
    };
    // The pending line both surfaces draw (wire and glass spellings): the word, never a number.
    let pend = jobs_core::counts_line(None);
    let pending_said = jobs_core::says_pending(&pend) && jobs_core::says_pending(&jobs_core::glass(&pend));
    let (items, read) = open_items(jobs_core::VIEW_ITEMS, None);
    let queue = c.map_or(0, |v| v[3]);
    let pass = counts == "ok" && pending_said && (!items.is_empty() || queue == 0);
    serial_println!(
        ":: JOBSUI: counts={} pending_said={} items_shown={} -> {} :: state={} live_pending={} verb_items={} read={} first={}",
        counts,
        pending_said as u8,
        items.len(),
        if pass { "PASS" } else { "FAIL" },
        state(),
        UI_PENDING_DRAWN.load(Relaxed),
        UI_ITEMS_SHOWN.load(Relaxed),
        read,
        items.first().map_or("-", |i| i.name.as_str())
    );
}

// ── JOBS-INLINE-ARM (rmbp-ledger B1136) — FILE-TAIL append. F39CONTINUECLOSEDRAIN (B1129) measured that aarch64 had no
// `jobs-scan` worker: every Pi or Orin session press (`UNAOS_UNAFS=1` on both lines) scanned /jobs inline. The worker arm
// is now `any(x86_64, aarch64)`; the arch differences are these four fns. The aarch64 placement is
// `sched::worker_cpu_apart` (the lowest online secondary that is neither the caller's core, the press's render task, nor
// the hid pump's: c2 on the Pi, c1 on the Orin, `None` -> inline as before). aarch64 has no `sleep_ms`: a nap is
// `sleep_ticks` where the tick is live, else one cooperative yield; and `arch::ms()` is stuck at 0 under QEMU raspi4b, so
// the bar wait is also bounded by a yield count there.

/// JOBS-INLINE-ARM: the worker's core (x86: JOBSCAN's `smp::worker_cpu(0)`, never the render core).
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn worker_place() -> Option<usize> {
    crate::arch::smp::worker_cpu(0)
}

/// JOBS-INLINE-ARM: the worker's core (aarch64: neither the press's core nor the hid pump's).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn worker_place() -> Option<usize> {
    crate::arch::sched::worker_cpu_apart()
}

/// JOBS-INLINE-ARM: spawn the `jobs-scan` worker on `cpu`.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn spawn_scan(cpu: usize) {
    crate::arch::sched::spawn("jobs-scan", worker, 0, cpu, crate::arch::sched::PRIO_NORMAL);
}

/// JOBS-INLINE-ARM: spawn the `jobs-scan` worker on `cpu` (aarch64's spawn is PRIO_NORMAL and returns the tid).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn spawn_scan(cpu: usize) {
    let _ = crate::arch::sched::spawn_stack("jobs-scan", worker, 0, cpu, 48 * 1024); // SR10335: 20,896 B by direct calls on the Orin image
}

/// JOBS-INLINE-ARM: the worker's nap of about `ms`.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn nap(ms: u64) {
    crate::arch::sched::sleep_ms(ms);
}

/// JOBS-INLINE-ARM: the worker's nap of about `ms` — `sleep_ticks` where the tick IRQ wakes it, else one yield (QEMU
/// raspi4b, the Orin past its EL1 drop: `sleep_ticks` would park with nothing to wake it).
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn nap(ms: u64) {
    if crate::arch::timer::is_live() {
        crate::arch::sched::sleep_ticks((ms * crate::arch::timer::TICK_HZ / 1000).max(1));
    } else {
        crate::arch::sched::yield_now();
    }
}

/// JOBS-INLINE-ARM: has the worker waited the bar long enough? (x86: JOBSCAN's `BAR_WAIT_MS`.)
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn bar_wait_over(t0: u64, _waits: &mut u64) -> bool {
    crate::arch::ms().saturating_sub(t0) >= BAR_WAIT_MS
}

/// JOBS-INLINE-ARM: the stuck-clock bound — this many naps, when `arch::ms()` never moves.
#[cfg(target_arch = "aarch64")]
const BAR_WAIT_YIELDS: u64 = 1_000_000;

/// JOBS-INLINE-ARM: has the worker waited the bar long enough? (aarch64: `BAR_WAIT_MS`, or `BAR_WAIT_YIELDS` naps.)
#[cfg(target_arch = "aarch64")]
#[inline(always)]
fn bar_wait_over(t0: u64, waits: &mut u64) -> bool {
    *waits += 1;
    crate::arch::ms().saturating_sub(t0) >= BAR_WAIT_MS || *waits >= BAR_WAIT_YIELDS
}
