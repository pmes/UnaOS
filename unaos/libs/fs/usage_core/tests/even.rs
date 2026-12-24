// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BYSIZE-NODES-EVEN (LEDGER SR1923; R139 "graphically showing disk usage"): a tree of more parts than are kept one by one opens its LARGEST folders,
//! not those the walk met first; every figure is what it was. Checked against a plain sum over the same entries.

#[path = "common/says.rs"]
mod says;

use std::collections::BTreeMap;
use std::time::Instant;

use matrix_core::{Entry, Kind, Stat, Volume};
use usage_core::held::{Blocks, Costs, Facts, Held, MemHeld, Totals};
use usage_core::model::{Budget, Config, NodeKind, Usage, build};

const CFG: Config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// What a folder holds, summed the plain way: blocks, entries, oldest, newest.
type Sum = (u64, u64, u64, u64);

/// A random tree of at most five levels, and every folder's plain sum.
fn tree(seed: u64, files: usize) -> (MemHeld, BTreeMap<String, Sum>) {
    let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    let mut dirs = vec![String::new()];
    let facts = |kind, own, mtime| Facts { id: 1, kind, mtime, size: 0, own: Blocks::Count(own), versions: vec![], trashed_at: None, link_id: None };
    m.put("/", facts(Kind::Dir, 1, 5));
    for k in 0..files / 8 {
        let up = dirs[dice.roll(dirs.len() as u64) as usize].clone();
        if up.matches('/').count() < 4 {
            let d = format!("{up}/d{k}");
            m.put(&d, facts(Kind::Dir, 1, 5));
            dirs.push(d);
        }
    }
    let mut all: Vec<(String, u64, u64)> = dirs.iter().map(|d| (d.clone(), u64::from(!d.is_empty()), 0)).collect(); // "/" itself takes nothing here
    for k in 0..files {
        let d = &dirs[dice.roll(dirs.len() as u64) as usize];
        let most = 1 << (1 + dice.roll(12));
        let (p, own, t) = (format!("{d}/f{k}"), dice.roll(most), 1_000_000 + dice.roll(1_000_000));
        m.put(&p, facts(Kind::File, own, t));
        all.push((p, own, t));
    }
    for d in &dirs {
        let mut s: Sum = (0, 0, 0, 0);
        for (p, own, t) in &all {
            if p == d || p.strip_prefix(d.as_str()).is_some_and(|r| r.starts_with('/')) {
                s.0 += own;
                s.1 += 1;
                if *t > 0 {
                    s.2 = if s.2 == 0 { *t } else { s.2.min(*t) };
                    s.3 = s.3.max(*t);
                }
            }
        }
        sums.insert(if d.is_empty() { "/".into() } else { d.clone() }, s);
    }
    (m, sums)
}

/// The largest folder that was closed though it holds something, and the smallest that is open, but the root.
fn bounds(u: &Usage) -> (Option<u64>, Option<u64>) {
    let dirs = || u.nodes.iter().enumerate().filter(|(i, n)| *i != u.root && n.kind == NodeKind::Dir && n.items > 1);
    let open = |n: &usage_core::Node| n.children.iter().any(|&c| !matches!(u.nodes[c].kind, NodeKind::Rest { .. }));
    (dirs().filter(|(_, n)| !open(n)).map(|(_, n)| n.blocks).max(), dirs().filter(|(_, n)| open(n)).map(|(_, n)| n.blocks).min())
}

#[test]
fn even_the_largest_folders_are_open_and_no_figure_moves() {
    let (mut thinned, mut whole) = (0, 0);
    for seed in 1..=120u64 {
        let (mut m, sums) = tree(seed, 100 + 10 * seed as usize);
        // Little enough room that a folder's own list always fits, five levels deep.
        let b = Budget { max_nodes: 260, top_n: 12, ..Budget::default() };
        let u = build(&mut m, "/", &b, CFG).unwrap();
        for n in u.nodes.iter().filter(|n| n.kind == NodeKind::Dir) {
            assert_eq!((n.blocks, n.items, n.oldest, n.newest), sums[&n.path], "seed {seed}: {}", n.path);
            let kids: (u64, u64) = n.children.iter().map(|&c| (u.nodes[c].blocks, u.nodes[c].items)).fold((0, 0), |a, k| (a.0 + k.0, a.1 + k.1));
            assert_eq!((kids.0 + n.own, kids.1 + 1), (n.blocks, n.items), "seed {seed}: {}", n.path);
            let of = |f: fn(&usage_core::Node) -> u64| n.children.iter().map(|&c| f(&u.nodes[c])).filter(|&t| t > 0).collect::<Vec<u64>>();
            let (old, new) = (of(|n| n.oldest).into_iter().min(), of(|n| n.newest).into_iter().max());
            assert_eq!((old.unwrap_or(0), new.unwrap_or(0)), (n.oldest, n.newest), "seed {seed}: {}", n.path);
        }
        let all = build(&mut m, "/", &Budget { max_nodes: usize::MAX, ..b }, CFG).unwrap();
        assert_eq!((u.entries, u.nodes[u.root].largest.clone()), (all.entries, all.nodes[all.root].largest.clone()));
        let (closed, open) = bounds(&u);
        match closed {
            Some(c) => {
                thinned += 1;
                assert!(open.is_none_or(|o| o > c), "seed {seed}: one of {open:?} is open, one of {closed:?} is not");
                // Those with a line of their own at the top are the same as with room for everything.
                let top = |u: &Usage| u.nodes[u.root].children.iter().map(|&c| (u.nodes[c].path.clone(), u.nodes[c].blocks)).collect::<Vec<_>>();
                assert_eq!(top(&u), top(&all), "seed {seed}");
            }
            // Within the limit: the same to the last field.
            None => {
                whole += 1;
                says::same(&u, &all, "within the limit");
            }
        }
        assert!(u.nodes.len() <= b.max_nodes + b.top_n, "{}", u.nodes.len());
    }
    assert!(thinned > 60 && whole > 5, "{thinned} {whole}");
}

/// 100 folders of 100 of 100 files, nothing stored; folder `k` of each level is a little larger than the one before it.
struct Million;
impl Million {
    fn at(p: &str) -> Vec<u64> {
        p.split('/').filter(|s| !s.is_empty()).map(|s| s[1..].parse().unwrap()).collect()
    }
}
impl Volume for Million {
    type Error = ();
    fn list(&mut self, dir: &str) -> Result<Vec<Entry>, ()> {
        let kind = if Million::at(dir).len() == 2 { Kind::File } else { Kind::Dir };
        Ok((0..100).map(|i| Entry { name: format!("n{i:02}"), kind, size: 0 }).collect())
    }
    fn stat(&mut self, _: &str) -> Option<Stat> {
        None
    }
    fn read(&mut self, _: &str) -> Option<Vec<u8>> {
        None
    }
}
impl Held for Million {
    fn facts(&mut self, path: &str) -> Option<Facts> {
        let at = Million::at(path);
        let (kind, own) = if at.len() == 3 { (Kind::File, 1 + at[0] + at[1] / 10) } else { (Kind::Dir, 0) };
        Some(Facts { id: 0, kind, mtime: 1, size: 0, own: Blocks::Count(own), versions: vec![], trashed_at: None, link_id: None })
    }
    fn costs(&self) -> Costs {
        Costs { unit: 512, per_file_blocks: 0, write_margin: 0 }
    }
    fn totals(&mut self) -> Option<Totals> {
        None
    }
}

/// What a person sees of it: every folder with a line of its own at the top is drawn with what is in it.
#[test]
fn even_a_million_entries_every_top_folder_is_open() {
    let t = Instant::now();
    let u = build(&mut Million, "", &Budget::default(), CFG).unwrap();
    let top: Vec<&usage_core::Node> = u.nodes[u.root].children.iter().map(|&c| &u.nodes[c]).collect();
    let open = |n: &usage_core::Node| n.children.iter().filter(|&&c| u.nodes[c].kind == NodeKind::Dir).count();
    println!("MEASURE a million entries: {:.2} s, {} parts kept in {} KB, {} of {} top folders open", t.elapsed().as_secs_f64(), u.nodes.len(), u.heap_estimate() / 1024, top.iter().filter(|n| open(n) > 0).count(), top.len() - 1);
    assert_eq!((u.entries, top.len()), (1_010_101, 65));
    assert!(top[..64].iter().enumerate().all(|(k, n)| n.name == format!("n{:02}", 99 - k) && open(n) == 64), "the 64 largest, each with the 64 largest in it");
    assert!(u.nodes.len() <= Budget::default().max_nodes);
    let plain: u64 = (0..100).map(|a| (0..100).map(|b| 100 * (1 + a + b / 10)).sum::<u64>()).sum();
    assert_eq!(u.nodes[u.root].blocks, plain);
}
