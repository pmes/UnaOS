// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE BUDGET (T7): a walk of a million entries must not exhaust a ring-3 heap. The volume here is generated on the
//! fly (1,000 folders of 1,000 files; nothing stored), a counting allocator measures the heap's high-water mark, a
//! limit is refused BEFORE the model allocates past it, and under the default budget the model keeps at most
//! `top_n` children per folder with an "everything else" node whose size is exact.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use matrix_core::{Entry, Kind, Stat, Volume};
use usage_core::held::{Blocks, Costs, Facts, Held, Totals};
use usage_core::model::{Budget, Config, NodeKind, Refusal, build};

struct Counting;
static NOW_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ONE: Mutex<()> = Mutex::new(());

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let n = NOW_BYTES.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(n, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        NOW_BYTES.fetch_sub(l.size(), Relaxed);
    }
}

#[global_allocator]
static A: Counting = Counting;

/// `dirs` folders of `files` files each under the root; file `i` of folder `d` holds `1 + (i % 7)` blocks at a
/// distinct place.
struct Gen {
    dirs: u64,
    files: u64,
}

impl Gen {
    fn parse(p: &str) -> (Option<u64>, Option<u64>) {
        let mut it = p.trim_start_matches('/').split('/').filter(|s| !s.is_empty());
        let d = it.next().and_then(|s| s.strip_prefix('d')).and_then(|s| s.parse().ok());
        let f = it.next().and_then(|s| s.strip_prefix('f')).and_then(|s| s.parse().ok());
        (d, f)
    }
    fn total(&self) -> u64 {
        self.dirs * (0..self.files).map(|i| 1 + i % 7).sum::<u64>()
    }
}

impl Volume for Gen {
    type Error = ();
    fn list(&mut self, dir: &str) -> Result<Vec<Entry>, ()> {
        match Gen::parse(dir) {
            (None, None) => Ok((0..self.dirs).map(|d| Entry { name: format!("d{d}"), kind: Kind::Dir, size: 0 }).collect()),
            (Some(_), None) => Ok((0..self.files).map(|i| Entry { name: format!("f{i}"), kind: Kind::File, size: 4096 }).collect()),
            _ => Err(()),
        }
    }
    fn stat(&mut self, _p: &str) -> Option<Stat> {
        None
    }
    fn read(&mut self, _p: &str) -> Option<Vec<u8>> {
        None
    }
}

impl Held for Gen {
    fn facts(&mut self, path: &str) -> Option<Facts> {
        let (d, f) = Gen::parse(path);
        let (kind, own) = match (d, f) {
            (_, Some(i)) => (Kind::File, Blocks::Runs(vec![(10_000 + d.unwrap() * 8_000 + i * 8, 1 + i % 7)])),
            _ => (Kind::Dir, Blocks::Runs(Vec::new())),
        };
        Some(Facts { id: 0, kind, mtime: 1, size: 4096, own, versions: Vec::new(), trashed_at: None, link_id: None })
    }
    fn totals(&mut self) -> Option<Totals> {
        Some(Totals { block_count: 8_100_000, free: 0, reserve: 0 })
    }
    fn costs(&self) -> Costs {
        Costs { unit: 4096, per_file_blocks: 1, write_margin: 1 }
    }
}

fn cfg() -> Config {
    Config { now: 2, old_days: None, old_min_blocks: 0, whole_volume: true }
}

#[test]
fn a_limit_is_refused_before_the_model_allocates_past_it() {
    let _g = ONE.lock().unwrap();
    let mut v = Gen { dirs: 1_000, files: 1_000 };
    let b = Budget { max_entries: 5_000, ..Budget::default() };
    let base = NOW_BYTES.load(Relaxed);
    PEAK.store(base, Relaxed);
    let r = build(&mut v, "/", &b, cfg());
    let peak = PEAK.load(Relaxed) - base;
    match r {
        Err(Refusal::Budget { what: "entries", seen, limit: 5_000 }) => assert!(seen > 5_000),
        other => panic!("{:?}", other.map(|u| u.entries)),
    }
    println!("refused after a peak of {peak} bytes");
    assert!(peak < 2 << 20, "refused within 2 MiB, not after a walk: {peak}");
    // The bitmap the totals imply is checked before it is allocated.
    let small = Budget { max_bitmap_bytes: 1_000, ..Budget::default() };
    let peak0 = NOW_BYTES.load(Relaxed);
    PEAK.store(peak0, Relaxed);
    assert!(matches!(build(&mut v, "/", &small, cfg()), Err(Refusal::Budget { what: "block bitmap bytes", .. })));
    assert!(PEAK.load(Relaxed) - peak0 < 64 << 10);
}

#[test]
fn a_million_entries_within_the_budget() {
    let _g = ONE.lock().unwrap();
    let mut v = Gen { dirs: 1_000, files: 1_000 };
    let b = Budget::default();
    let base = NOW_BYTES.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t = std::time::Instant::now();
    let u = build(&mut v, "/", &b, cfg()).unwrap();
    let secs = t.elapsed().as_secs_f64();
    let peak = PEAK.load(Relaxed) - base;
    assert_eq!(u.entries, 1_000 * 1_000 + 1_000 + 1);
    // Every sum is exact although most nodes were not kept.
    assert_eq!(u.nodes[u.root].blocks, v.total());
    assert!(u.nodes.len() <= b.max_nodes, "{}", u.nodes.len());
    for n in &u.nodes {
        assert!(n.children.len() <= b.top_n + 1);
        if n.kind == NodeKind::Dir && !n.children.is_empty() {
            let kids: u64 = n.children.iter().map(|&c| u.nodes[c].blocks).sum();
            assert_eq!(n.blocks, n.own + kids);
        }
    }
    let rest = u.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Rest { .. })).count();
    assert!(rest > 0);
    println!(
        "1,001,001 entries in {secs:.2}s; peak heap {} KiB; model {} nodes, ~{} KiB",
        peak / 1024,
        u.nodes.len(),
        u.heap_estimate() / 1024
    );
    assert!(peak < 1 << 30, "under 1 GiB: {peak}");
    assert!(secs < 60.0);
}

/// WALK-LARGEST (LEDGER SR1826): a folder of more entries than the model may hold nodes: what it names as largest, and
/// what it keeps, is what is largest, wherever the walk met it.
#[test]
fn walk_largest_is_looked_for_in_the_whole_folder() {
    let _g = ONE.lock().unwrap();
    struct Flat(Gen);
    impl Volume for Flat {
        type Error = ();
        fn list(&mut self, d: &str) -> Result<Vec<Entry>, ()> {
            self.0.list(d)
        }
        fn stat(&mut self, _: &str) -> Option<Stat> {
            None
        }
        fn read(&mut self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }
    impl Held for Flat {
        fn facts(&mut self, p: &str) -> Option<Facts> {
            let mut f = self.0.facts(p)?;
            if let (_, Some(i)) = Gen::parse(p) {
                // The largest come last of all; f7 is the largest of what comes first.
                f.own = Blocks::Count(match i { 7 => 50, 24_996 => 900, 24_998 => 800, 24_999 => 700, _ => 1 + i % 7 });
            }
            Some(f)
        }
        fn totals(&mut self) -> Option<Totals> {
            None
        }
        fn costs(&self) -> Costs {
            self.0.costs()
        }
    }
    // Room for every node, for fewer than the folder has, and for hardly any.
    let mut seen = Vec::new();
    for max_nodes in [100_000, 20_000, 60] {
        let b = Budget { max_nodes, ..Budget::default() };
        let u = build(&mut Flat(Gen { dirs: 1, files: 25_000 }), "/", &b, Config { whole_volume: false, ..cfg() }).unwrap();
        let d = &u.nodes[u.find("/d0").unwrap()];
        let largest: Vec<(&str, u64)> = d.largest.iter().map(|l| (l.name.as_str(), l.blocks)).collect();
        assert_eq!(largest, [("f24996", 900), ("f24998", 800), ("f24999", 700)], "room for {max_nodes} nodes");
        assert_eq!(d.items, 25_001);
        if max_nodes > 60 {
            assert_eq!(d.children.iter().take(4).map(|&c| u.nodes[c].blocks).collect::<Vec<_>>(), [900, 800, 700, 50]);
        }
        seen.push(format!("{:?}", if max_nodes > 60 { u.nodes } else { Vec::new() }));
    }
    assert!(seen[0] == seen[1], "the model does not depend on the room, while a folder's share fits");
}
