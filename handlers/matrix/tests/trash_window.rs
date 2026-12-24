// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-VIEW-TRASH (LEDGER SR1855): Delete in the file window and Ctrl+Z after it, as a person presses them. Everything happens in a
//! temporary folder, whose own home folder holds the Trash; the person's real one is never named.

use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use bandy::SMessage;
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use usage_core::browse::Mode;
use usage_core::model::Config;

/// Everything under a folder but the Trash: its bytes, its time to the nanosecond, its number and its mode.
fn all(d: &Path) -> BTreeMap<String, (Vec<u8>, i64, i64, u64, u32)> {
    let mut out = BTreeMap::new();
    let mut todo = vec![d.to_path_buf()];
    while let Some(f) = todo.pop() {
        for e in std::fs::read_dir(f).unwrap().flatten().filter(|e| e.file_name() != ".Trash") {
            let m = e.metadata().unwrap();
            let bytes = if m.is_dir() { todo.push(e.path()); vec![] } else { std::fs::read(e.path()).unwrap() };
            // A folder's own time moves when something in it comes and goes.
            let (s, ns) = if m.is_dir() { (0, 0) } else { (m.mtime(), m.mtime_nsec()) };
            out.insert(e.path().strip_prefix(d).unwrap().to_string_lossy().into_owned(), (bytes, s, ns, m.ino(), m.mode()));
        }
    }
    out
}

fn folder() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("Trip/day1")).unwrap();
    for (n, b) in [("a.txt", "one"), ("b.jpg", "two"), ("c.txt", "three"), ("Trip/b.jpg", "four"), ("Trip/day1/x.txt", "five")] {
        std::fs::write(d.path().join(n), b).unwrap();
        std::fs::File::open(d.path().join(n)).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::new(1_500_000_000, 123_456_789)).unwrap();
    }
    d
}
fn open(d: &Path) -> FinderFace {
    let config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };
    let mut f = FinderFace::open(d.to_path_buf(), config, 700, 500).unwrap();
    f.trash_in(Box::new(HostTrash::new(d.to_path_buf(), Some(d.to_path_buf()))));
    f
}
fn key(f: &mut FinderFace, k: &str) -> String {
    f.on(&SMessage::BrowserKey(k.into()));
    f.window.note().unwrap_or_default().to_string()
}
fn choose(f: &mut FinderFace, name: &str) {
    let i = f.window.list().rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"));
    (0..20).for_each(|_| drop(key(f, "Left")));
    (0..20).for_each(|_| drop(key(f, "Up")));
    let step = if f.window.list().mode() == Mode::Grid { "Right" } else { "Down" };
    (0..i).for_each(|_| drop(key(f, step)));
    assert_eq!(selected(f), name);
}
fn selected(f: &FinderFace) -> String {
    f.window.list().selected().map_or(String::new(), |i| f.window.list().rows()[i].name.clone())
}

#[test]
fn trashwindow_delete_and_back_changes_nothing() {
    let d = folder();
    let before = all(d.path());
    let mut f = open(d.path());
    for mode in ["the list", "the pictures"] {
        // What goes, and what is selected then: the thing after it, else before.
        for (name, next) in [("a.txt", "b.jpg"), ("b.jpg", "c.txt"), ("c.txt", "b.jpg"), ("Trip", "a.txt")] {
            choose(&mut f, name);
            assert_eq!(key(&mut f, "Delete"), format!("\u{201c}{name}\u{201d} is in the Trash. Ctrl+Z puts it back."), "{mode}");
            assert!(!d.path().join(name).exists() && d.path().join(".Trash").join(name).exists());
            assert_eq!((selected(&f).as_str(), f.window.list().rows().iter().any(|r| r.name == name)), (next, false), "{mode}");
            if name == "Trip" {
                assert_eq!(std::fs::read_to_string(d.path().join(".Trash/Trip/day1/x.txt")).unwrap(), "five", "a folder goes whole");
            }
            assert_eq!(key(&mut f, "Ctrl+z"), format!("\u{201c}{name}\u{201d} is back."));
            assert_eq!(selected(&f), name);
            assert_eq!(all(d.path()), before, "{mode}: {name}");
        }
        key(&mut f, "g");
    }
    assert_eq!(key(&mut f, "Ctrl+z"), "There is nothing to put back.");
}

#[test]
fn trashwindow_the_last_first_and_from_another_folder() {
    let d = folder();
    let before = all(d.path());
    let mut f = open(d.path());
    choose(&mut f, "b.jpg");
    key(&mut f, "Delete");
    choose(&mut f, "Trip");
    key(&mut f, "Return");
    choose(&mut f, "b.jpg");
    key(&mut f, "Delete");
    // Two of one name, and each knows where it was.
    assert_eq!(std::fs::read_to_string(d.path().join(".Trash/b.jpg~1")).unwrap(), "four");
    key(&mut f, "Ctrl+z");
    assert_eq!((f.window.folder(), selected(&f).as_str()), ("Trip", "b.jpg"));
    // The one before was in the folder around: the window goes there and shows it.
    assert_eq!(key(&mut f, "Ctrl+z"), "\u{201c}b.jpg\u{201d} is back.");
    assert_eq!((f.window.folder(), selected(&f).as_str()), ("", "b.jpg"));
    assert_eq!(all(d.path()), before);
}

#[test]
fn trashwindow_nothing_is_ever_written_over() {
    let d = folder();
    let mut f = open(d.path());
    choose(&mut f, "b.jpg");
    key(&mut f, "Delete");
    std::fs::write(d.path().join("b.jpg"), "a new one").unwrap();
    let line = key(&mut f, "Ctrl+z");
    assert_eq!(line, format!("\u{201c}b.jpg\u{201d} is not put back: something else has its name there now. Its Trash is {}/.Trash.", d.path().canonicalize().unwrap().display()));
    assert_eq!(std::fs::read_to_string(d.path().join("b.jpg")).unwrap(), "a new one");
    assert_eq!(std::fs::read_to_string(d.path().join(".Trash/b.jpg")).unwrap(), "two");
    // Its folder is gone.
    choose(&mut f, "Trip");
    key(&mut f, "Return");
    choose(&mut f, "b.jpg");
    key(&mut f, "Delete");
    std::fs::rename(d.path().join("Trip"), d.path().join("Away")).unwrap();
    assert!(key(&mut f, "Ctrl+z").contains("the folder it was in is gone"));
}

/// By size as well: what is selected goes, and the view is true at once (trash_bysize.rs has the figures).
#[test]
fn trashwindow_by_size() {
    let d = folder();
    std::fs::write(d.path().join("big.bin"), vec![7u8; 900_000]).unwrap();
    let before = all(d.path());
    let mut f = open(d.path());
    key(&mut f, "u");
    let t = Instant::now();
    while f.window.by_size().is_none() {
        assert!(t.elapsed() < Duration::from_secs(20));
        f.frame();
        std::thread::sleep(Duration::from_millis(5));
    }
    key(&mut f, "Down");
    assert_eq!(key(&mut f, "Delete"), "\u{201c}big.bin\u{201d} is in the Trash. Ctrl+Z puts it back.");
    assert!(!d.path().join("big.bin").exists() && f.window.by_size().unwrap().stale.is_none());
    assert_eq!(key(&mut f, "Ctrl+z"), "\u{201c}big.bin\u{201d} is back.");
    assert!(f.window.by_size().unwrap().selected.contains("big.bin"));
    assert_eq!(all(d.path()), before);
}

/// No key destroys a file, whatever is pressed, but Right and then Enter at the question in the Trash (trash_place.rs): all that was there is there, or in the Trash.
#[test]
fn trashwindow_no_key_destroys_anything() {
    let d = folder();
    let bytes = |d: &Path| -> Vec<Vec<u8>> {
        let mut v: Vec<_> = all(d).into_values().map(|x| x.0).filter(|b| !b.is_empty()).collect();
        if d.join(".Trash").exists() {
            v.extend(all(&d.join(".Trash")).into_iter().filter(|(n, _)| n != ".index").map(|(_, x)| x.0).filter(|b| !b.is_empty()));
        }
        v.sort();
        v
    };
    let before = bytes(d.path());
    let mut f = open(d.path());
    for k in ["Down", "Delete", "Shift+Delete", "g", "Right", "Ctrl+Delete", "Delete", "Delete", "u", "c", "space", "Delete", "Return", "x", "Ctrl+z", "Escape", "Ctrl+z", "Delete", "t", "Delete", "e", "e", "Return", "e", "Return", "e", "space", "Shift+Delete", "Down", "Return", "e", "Escape", "Escape", "t", "e", "Right", "Left", "Return", "t", "Ctrl+z", "Ctrl+z", "Ctrl+z", "Ctrl+z", "Ctrl+z", "Ctrl+z"] {
        key(&mut f, k);
        (0..3).for_each(|_| { f.frame(); std::thread::sleep(Duration::from_millis(10)); });
        assert_eq!(bytes(d.path()), before, "{k}");
    }
}
