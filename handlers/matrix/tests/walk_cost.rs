// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! What the usage walk costs over real files (WALK-STAT-ONCE, LEDGER SR1827; BROWSER-CARD-BIG, SR1828). The probe walks
//! `WALK_TREE` and prints what it found and how long it took; run under `strace -c` it says how often a file was looked at.

use std::time::Instant;

use matrix::StdVolume;
use usage_core::model::{Budget, Config, build, build_watched};

#[test]
#[ignore = "walks WALK_TREE and prints what it cost"]
fn walk_probe() {
    let root = std::env::var("WALK_TREE").expect("WALK_TREE: a folder");
    let b = Budget { max_entries: 4_000_000, ..Budget::default() };
    let t = Instant::now();
    let (cfg, mut said) = (Config { now: 2_000_000_000, old_days: Some(1), old_min_blocks: 1, whole_volume: false }, 0u64);
    // `WALK_WATCHED`: as the file browser walks, told as it goes (BROWSER-CARD-BIG SR1828).
    let mut vol = StdVolume::new(root);
    let u = match std::env::var_os("WALK_WATCHED") {
        Some(_) => build_watched(&mut vol, "", &b, cfg, &mut |_, _| said += 1).unwrap(),
        None => build(&mut vol, "", &b, cfg).unwrap(),
    };
    let secs = t.elapsed().as_secs_f64();
    let r = &u.nodes[u.root];
    let all = digest(&format!("{:?}{:?}", u.nodes, u.old));
    println!("MEASURE walk entries={} unreadable={} blocks={} items={} nodes={} digest={all:016x} secs={secs:.2} peak_mb={} said={said}", u.entries, u.unreadable, r.blocks, r.items, u.nodes.len(), peak_mb());
}

/// The most this process has held, in MB (0 where the system does not say).
fn peak_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines().find_map(|l| l.strip_prefix("VmHWM:")).and_then(|l| l.trim().trim_end_matches(" kB").parse::<u64>().ok()).unwrap_or(0) / 1024
}

/// The walk asks for names only and looks at each entry once: `list`, which looks at every file for its size, is not
/// called, and the figures are those of a volume that has only `list`.
#[test]
fn walk_looks_at_each_file_once() {
    use matrix_core::{Entry, Stat, Volume};
    use usage_core::{Costs, Facts, Held, Totals};
    struct Seen {
        vol: StdVolume,
        /// As the walk was before: by `list` alone.
        by_list: bool,
        lists: usize,
        looks: usize,
    }
    impl Volume for Seen {
        type Error = std::io::Error;
        fn list(&mut self, dir: &str) -> std::io::Result<Vec<Entry>> {
            self.lists += 1;
            self.vol.list(dir)
        }
        fn stat(&mut self, path: &str) -> Option<Stat> {
            self.looks += 1;
            self.vol.stat(path)
        }
        fn read(&mut self, _: &str) -> Option<Vec<u8>> {
            panic!("the walk reads no file")
        }
    }
    impl Held for Seen {
        fn names(&mut self, dir: &str) -> std::io::Result<Vec<String>> {
            if self.by_list { Ok(self.list(dir)?.into_iter().map(|e| e.name).collect()) } else { self.vol.names(dir) }
        }
        fn facts(&mut self, path: &str) -> Option<Facts> {
            self.looks += 1;
            self.vol.facts(path)
        }
        fn totals(&mut self) -> Option<Totals> {
            None
        }
        fn costs(&self) -> Costs {
            self.vol.costs()
        }
    }
    let d = tempfile::tempdir().unwrap();
    for i in 0..300usize {
        let dir = d.path().join(format!("d{}/e{}", i % 7, i % 3));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("f{i}")), vec![1u8; i * 97]).unwrap();
    }
    std::fs::hard_link(d.path().join("d1/e1/f1"), d.path().join("d0/again")).unwrap();
    std::os::unix::fs::symlink("d1", d.path().join("link")).unwrap();
    let walked = |by_list: bool| {
        let mut v = Seen { vol: StdVolume::new(d.path()), by_list, lists: 0, looks: 0 };
        let u = build(&mut v, "", &Budget::default(), Config { now: 2_000_000_000, old_days: Some(1), old_min_blocks: 1, whole_volume: false }).unwrap();
        (format!("{:?}{:?}{}", u.nodes, u.old, u.entries), u.entries, v.lists, v.looks)
    };
    let (new, old) = (walked(false), walked(true));
    assert_eq!((new.2, new.3 as u64), (0, new.1), "one look an entry, no listing with sizes");
    assert!(new.0 == old.0, "the same model, to the bit");
    assert_eq!(old.2, 1 + 7 + 21, "by list, every folder's files were looked at once more");
}

/// FNV-1a: the same model says the same number.
fn digest(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}
