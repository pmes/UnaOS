// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERUSAGE (SR1358): the Finder's by-size view. The host walk is this handler's own `StdVolume` (a hard link
//! counted once, the sums the host's own `st_blocks`); the view's Delete goes through the Finder's interlock
//! (`NeedsConfirm` first) and, confirmed, lands in trash_core's Trash on a vault THIS TEST built — the only removal.

use std::sync::{Arc, Mutex};

use bandy::state::FsOutcome;
use matrix::Finder;
use matrix::trash::{TrashItem, TrashStore, VaultTrash};
use matrix::usage::{Routed, UsageView};
use unafs::{MemDevice, UnaFS};
use usage_core::face::{Input, Key, Mods, Target};
use usage_core::model::Config;

const NOW: u64 = 1_800_000_000;

fn cfg() -> Config {
    Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false }
}

fn centre(v: &UsageView, path: &str) -> (i32, i32) {
    let f = &v.face;
    f.cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell {path}"))
        .cell
        .rect
        .centre()
}

#[cfg(unix)]
fn st_blocks(p: &std::path::Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(p).unwrap().blocks()
}

#[cfg(unix)]
#[test]
fn the_host_walk_counts_a_hard_link_once() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    std::fs::create_dir_all(r.join("a")).unwrap();
    std::fs::create_dir_all(r.join("b")).unwrap();
    std::fs::write(r.join("a/one.txt"), vec![1u8; 40_000]).unwrap();
    std::fs::hard_link(r.join("a/one.txt"), r.join("b/same.txt")).unwrap();
    std::fs::write(r.join("big.bin"), vec![2u8; 300_000]).unwrap();
    let v = UsageView::of_folder(r.to_path_buf(), "", cfg(), 800, 500).unwrap();
    let u = &v.face.usage;
    let want = st_blocks(r) + st_blocks(&r.join("a")) + st_blocks(&r.join("b")) + st_blocks(&r.join("a/one.txt")) + st_blocks(&r.join("big.bin"));
    assert_eq!(u.nodes[u.root].blocks, want, "the link's blocks once");
    assert!(u.parts.is_none(), "a host folder states only the folder");
    assert_eq!(v.face.crumbs(), "This folder");
    assert!(v.face.status().ends_with("This computer's free space was not read."), "{}", v.face.status());
}

/// A TrashStore the test can look into after the Finder holds it.
struct Shared(Arc<Mutex<VaultTrash<MemDevice>>>);

impl TrashStore for Shared {
    fn trash(&mut self, path: &str) -> Result<String, String> {
        self.0.lock().unwrap().trash(path)
    }
    fn restore(&mut self, name: &str) -> Result<String, String> {
        self.0.lock().unwrap().restore(name)
    }
    fn empty(&mut self) -> Result<usize, String> {
        self.0.lock().unwrap().empty()
    }
    fn items(&mut self) -> Result<Vec<TrashItem>, String> {
        self.0.lock().unwrap().items()
    }
}

#[test]
fn the_views_delete_goes_through_the_finders_interlock() {
    let mut fs = UnaFS::format(MemDevice::new(), 8).unwrap();
    let root = fs.resolve_path("/").unwrap();
    let h = fs.mkdir(root, "home".into()).unwrap();
    let u = fs.mkdir(h, "una".into()).unwrap();
    let big = fs.create_file(u, "old-film.mp4".into()).unwrap();
    fs.write_data(big, 0, &vec![7u8; 40 * 4096]).unwrap();
    let note = fs.create_file(u, "note.txt".into()).unwrap();
    fs.write_data(note, 0, b"keep me").unwrap();
    let shared = Arc::new(Mutex::new(VaultTrash::new(fs, "una")));
    let mut view = {
        let mut g = shared.lock().unwrap();
        UsageView::of_vault(g.fs(), cfg(), 960, 600).unwrap()
    };
    let t = tempfile::tempdir().unwrap();
    let finder = Finder::with_trash(t.path().to_path_buf(), Box::new(Shared(shared.clone())));
    // Into /home/una, select the film in the map.
    for p in ["/home", "/home/una"] {
        let (x, y) = centre(&view, p);
        assert!(view.input(&finder, Input::Press { x, y, clicks: 2, mods: Mods::default() }, false).is_empty());
    }
    let (x, y) = centre(&view, "/home/una/old-film.mp4");
    view.input(&finder, Input::Press { x, y, clicks: 1, mods: Mods::default() }, false);
    // Delete: the Finder asks first; nothing has moved.
    let asked = view.input(&finder, Input::Key(Key::Delete, Mods::default()), false);
    assert_eq!(asked, vec![Routed::Delete { path: "/home/una/old-film.mp4".into(), outcome: FsOutcome::NeedsConfirm }]);
    assert!(shared.lock().unwrap().items().unwrap().is_empty());
    assert!(shared.lock().unwrap().fs().resolve_path("/home/una/old-film.mp4").is_ok());
    // The person confirms: the ONE Trash, by trash_core.
    let done = view.input(&finder, Input::Key(Key::Delete, Mods::default()), true);
    assert_eq!(done, vec![Routed::Delete { path: "/home/una/old-film.mp4".into(), outcome: FsOutcome::Ok { path: "old-film.mp4".into() } }]);
    let items = shared.lock().unwrap().items().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].origin, "/home/una/old-film.mp4");
    // Reveal names the folder the item is in.
    let r = view.input(&finder, Input::Key(Key::Char('r'), Mods::default()), false);
    assert_eq!(r, vec![Routed::Reveal { path: "/home/una/old-film.mp4".into(), folder: "/home/una".into() }]);
}

// AMBERHOVER (SR1380)'s bus-road tests left with the road (AMBERTHUMBS SR1485, C8: no picture of a person's file
// leaves the process); the host's previews are tests/thumbs.rs.
