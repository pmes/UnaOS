// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-TRASH-BYSIZE (LEDGER SR1857): Delete and Ctrl+Z in the file window over real files: the by-size view is, after each, what a walk of the
//! disk says now, and none was made. Everything is in a temporary folder with a home and a Trash of its own.

#[path = "../../../unaos/libs/fs/usage_core/tests/common/says.rs"]
mod says;

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use bandy::SMessage;
use matrix::StdVolume;
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use usage_core::model::{Budget, Config, build};
use usage_core::words;

const CONFIG: Config = Config { now: 2_000_000_000, old_days: Some(365), old_min_blocks: 16, whole_volume: false };

/// Files of different sizes, one of them sparse, one a link, one name three times.
fn disk() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let mut k = 0u64;
    for f in ["docs", "docs/a", "docs/a/deep", "docs/b", "pics", "pics/b"] {
        std::fs::create_dir_all(d.path().join(f)).unwrap();
        for n in ["one.txt", "two.jpg", "x.mp4"] {
            k += 1;
            let p = d.path().join(f).join(n);
            std::fs::write(&p, vec![k as u8; (k * 4096) as usize]).unwrap();
            std::fs::File::open(&p).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000 + k * 1000)).unwrap();
        }
    }
    let mut sparse = std::fs::File::create(d.path().join("docs/b/sparse.bin")).unwrap();
    sparse.seek(SeekFrom::Start(50_000_000)).unwrap();
    sparse.write_all(&[1; 9000]).unwrap();
    std::os::unix::fs::symlink("one.txt", d.path().join("docs/way")).unwrap();
    d
}
fn open(root: &Path, home: &Path) -> FinderFace {
    let mut f = FinderFace::open(root.to_path_buf(), CONFIG, 900, 600).unwrap();
    f.trash_in(Box::new(HostTrash::new(root.to_path_buf(), Some(home.to_path_buf()))));
    f
}
fn key(f: &mut FinderFace, k: &str) -> String {
    f.on(&SMessage::BrowserKey(k.into()));
    f.window.note().unwrap_or_default().to_string()
}
fn until(f: &mut FinderFace, what: &str, is: impl Fn(&FinderFace) -> bool) {
    let t = Instant::now();
    while !is(f) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        f.frame();
        std::thread::sleep(Duration::from_millis(3));
    }
}
/// The by-size view on screen against the disk.
fn true_now(f: &FinderFace, root: &Path, what: &str) {
    let u = &f.window.by_size().unwrap().usage;
    let walked = build(&mut StdVolume::new(root), &u.nodes[u.root].path, &Budget::default(), CONFIG).unwrap();
    says::same(u, &walked, what);
}

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Any keys, by size and in the list, with the Trash inside what is shown and beside it: one walk in all, and never a wrong figure.
#[test]
fn trashbysize_is_what_the_disk_says() {
    let (mut gone, mut back, mut alone) = (0, 0, 0);
    for (at, seeds) in [("", 0..12u64), ("docs", 12..24)] {
        for seed in seeds {
            let d = disk();
            let root = std::fs::canonicalize(d.path().join(at)).unwrap();
            let home = std::fs::canonicalize(d.path()).unwrap();
            let mut dice = Dice((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            let mut f = open(&root, &home);
            key(&mut f, "u");
            until(&mut f, "counted", |f| f.window.by_size().is_some());
            // A thing that comes back to another folder takes the list there, and that folder has sizes of its own.
            let (mut folder, mut other) = (f.window.folder().to_string(), 0);
            for step in 0..40 {
                let by_size = f.window.by_size().is_some();
                let k = ["Down", "Down", "Down", "Up", "Delete", "Delete", "Ctrl+z", "Ctrl+z", "Return", "Escape", "u"][dice.roll(11)];
                // Out of the folder shown is another folder, whose sizes would be counted.
                if !by_size && (k == "Return" || k == "Escape") {
                    continue;
                }
                let line = key(&mut f, k);
                (gone, back) = (gone + line.contains("in the Trash. ") as u32, back + line.ends_with("is back.") as u32);
                assert!(!line.contains(words::COUNTING_AGAIN), "{line}");
                f.frame();
                if f.window.folder() != folder {
                    folder = f.window.folder().to_string();
                    other += 1;
                }
                if f.window.by_size().is_some() {
                    true_now(&f, &root, &format!("root {at:?}, seed {seed}, step {step}, {k}: {line}"));
                }
            }
            if f.window.by_size().is_none() {
                key(&mut f, "u");
                assert!(f.window.by_size().is_some(), "seed {seed}: it is still there, and true");
                true_now(&f, &root, "at the end");
            }
            // (There a Delete can fall into the count under way, which is then begun again.)
            assert!(other > 0 || f.walks() == 1, "root {at:?}, seed {seed}: {} walks", f.walks());
            alone += (other == 0) as u32;
        }
    }
    assert!(gone > 100 && back > 60 && alone > 8, "{gone} {back} {alone}");
}

/// The two things only a walk can say: a file of several names, and a folder the tree had not kept. They are counted again while the
/// old picture stays, the person where they were, and the line says so.
#[test]
fn trashbysize_counts_again_only_where_it_must() {
    let d = disk();
    let root = std::fs::canonicalize(d.path()).unwrap();
    std::fs::hard_link(root.join("docs/x.mp4"), root.join("pics/same.mp4")).unwrap();
    let mut f = open(&root, &root);
    key(&mut f, "u");
    until(&mut f, "counted", |f| f.window.by_size().is_some());
    // Onto the file of two names, in the folder where the walk met it first: under its other name it holds nothing.
    let u = &f.window.by_size().unwrap().usage;
    let first = u.nodes[u.find("docs/x.mp4").unwrap()].blocks > 0;
    let (folder, name) = if first { ("docs", "x.mp4") } else { ("pics", "same.mp4") };
    let at = |f: &FinderFace, n: &str| f.window.by_size().unwrap().rows().iter().position(|r| r.label == n).unwrap();
    let to = at(&f, folder);
    (0..=to).for_each(|_| drop(key(&mut f, "Down")));
    key(&mut f, "Return");
    let to = at(&f, name);
    (0..=to).for_each(|_| drop(key(&mut f, "Down")));
    assert!(f.window.by_size().unwrap().selected.contains(&format!("{folder}/{name}")));
    let line = key(&mut f, "Delete");
    assert_eq!(line, format!("\u{201c}{name}\u{201d} is in the Trash. Ctrl+Z puts it back.") + " The sizes are being counted again.");
    assert!(f.window.by_size().is_some_and(|f| f.stack.len() == 2 && f.crumbs() == format!("This folder \u{203a} {folder}")));
    until(&mut f, "counted again", |f| f.walks() == 2 && !f.window.note().unwrap().contains("again"));
    assert_eq!(f.window.note(), Some(format!("\u{201c}{name}\u{201d} is in the Trash. Ctrl+Z puts it back.").as_str()));
    assert_eq!(f.window.by_size().unwrap().crumbs(), format!("This folder \u{203a} {folder}"));
    true_now(&f, &root, "a file of two names");
    // It comes back the same way.
    key(&mut f, "Ctrl+z");
    until(&mut f, "counted a third time", |f| f.walks() == 3 && !f.window.note().unwrap().contains("again"));
    true_now(&f, &root, "a file of two names, back");
}

/// Somebody else's file comes in the moment of a Delete: the sizes know nothing of it, and are counted again.
#[test]
fn trashbysize_what_others_did_is_counted() {
    let d = disk();
    let root = std::fs::canonicalize(d.path()).unwrap();
    let mut f = open(&root, &root);
    key(&mut f, "u");
    until(&mut f, "counted", |f| f.window.by_size().is_some());
    std::fs::write(root.join("theirs.bin"), vec![1; 700_000]).unwrap();
    key(&mut f, "Down");
    assert!(key(&mut f, "Delete").ends_with(words::COUNTING_AGAIN));
    until(&mut f, "counted again", |f| f.walks() == 2 && !f.window.note().unwrap().contains("again"));
    true_now(&f, &root, "with theirs");
}

/// A measure: `BYSIZE_HOME` is a folder with a million entries to be made in it (and removed). What one Delete and one Ctrl+Z take.
#[test]
#[ignore = "a measurement: a tree of a million entries"]
fn trashbysize_measure() {
    let home = tempfile::tempdir_in(std::env::var("BYSIZE_HOME").expect("BYSIZE_HOME: a folder with a million inodes free")).unwrap();
    let root = std::fs::canonicalize(home.path()).unwrap();
    let parts = std::env::var("BYSIZE_PARTS").map_or(100, |n| n.parse().unwrap());
    for a in 0..100 {
        for b in 0..parts {
            let f = root.join(format!("folder{a:02}/part{b:02}"));
            std::fs::create_dir_all(&f).unwrap();
            for c in 0..100 {
                std::fs::write(f.join(format!("file{c:02}.txt")), if c < a { "x" } else { "" }).unwrap();
            }
        }
    }
    let rss = || std::fs::read_to_string("/proc/self/statm").unwrap().split(' ').nth(1).unwrap().parse::<u64>().unwrap() * 4;
    let mut f = FinderFace::open(root.clone(), CONFIG, 1920, 1000).unwrap();
    f.trash_in(Box::new(HostTrash::new(root.clone(), Some(root.clone()))));
    let t = Instant::now();
    key(&mut f, "u");
    let old = Instant::now();
    while f.window.by_size().is_none() {
        assert!(old.elapsed() < Duration::from_secs(600));
        f.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    f.frame();
    let u = &f.window.by_size().unwrap().usage;
    println!("MEASURE one walk: {} entries, {:.1} s; the tree keeps {} nodes, {} KB", u.entries, t.elapsed().as_secs_f64(), u.nodes.len(), u.heap_estimate() / 1024);
    let cpu = || {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        Duration::new(t.tv_sec as u64, t.tv_nsec as u32).as_secs_f64() * 1e3
    };
    // The first row is "Everything else".
    (0..2).for_each(|_| drop(key(&mut f, "Down")));
    let before = rss();
    let (mut del, mut back) = (vec![], vec![]);
    let mut shown = 0.0f64;
    for _ in 0..20 {
        let c = cpu();
        let line = key(&mut f, "Delete");
        del.push(cpu() - c);
        assert!(line.ends_with("Ctrl+Z puts it back."), "{line:?}");
        let c = cpu();
        f.frame().expect("a new picture");
        shown = shown.max(cpu() - c);
        let c = cpu();
        let line = key(&mut f, "Ctrl+z");
        back.push(cpu() - c);
        assert!(line.ends_with("is back."), "{line:?}");
    }
    assert!(key(&mut f, "Delete").ends_with("Ctrl+Z puts it back."));
    let after = rss();
    let of = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        format!("middle {:.2} longest {:.2} ms", v[v.len() / 2], v[v.len() - 1])
    };
    println!("MEASURE a folder of 10,101 entries deleted, 20 times: {}; put back: {}; the longest frame after: {shown:.1} ms (processor time)", of(&mut del), of(&mut back));
    println!("MEASURE the process held {before} KB before them and {after} KB after; walks {}", f.walks());
    let u = &f.window.by_size().unwrap().usage;
    let w = build(&mut StdVolume::new(&root), "", &Budget { max_entries: 4_000_000, ..Budget::default() }, CONFIG).unwrap();
    println!("MEASURE blocks and entries mended {} {}, walked {} {}", u.nodes[u.root].blocks, u.entries, w.nodes[w.root].blocks, w.entries);
    assert_eq!((u.nodes[u.root].blocks, u.entries), (w.nodes[w.root].blocks, w.entries));
}
