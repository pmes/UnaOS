// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-TRASH-EMPTY (LEDGER SR1858): the Trash as a place in the file window, and the one road that removes anything, as a person walks it. All
//! of it in a temporary folder with a home and a Trash of its own; the person's real one is never named.

#[path = "../../../unaos/libs/fs/usage_core/tests/common/says.rs"]
mod says;

use std::path::Path;
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::StdVolume;
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use usage_core::browse::DWELL_MS;
use usage_core::face::{Input, Key, Mods};
use usage_core::model::{Budget, Config, build};
use usage_core::{place, trash, words};

const CONFIG: Config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };

fn folder() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("Trip/day1")).unwrap();
    for (n, k) in [("a.txt", 1), ("b.txt", 20), ("c.txt", 300), ("Trip/b.txt", 40), ("Trip/day1/x.txt", 5)] {
        std::fs::write(d.path().join(n), vec![b'x'; k * 1000]).unwrap();
    }
    d
}
fn open_at(root: &Path, home: &Path) -> FinderFace {
    let mut f = FinderFace::open(root.to_path_buf(), CONFIG, 900, 500).unwrap();
    f.trash_in(Box::new(HostTrash::new(root.to_path_buf(), Some(home.to_path_buf()))));
    f
}
fn open(d: &Path) -> FinderFace {
    open_at(d, d)
}
fn key(f: &mut FinderFace, k: &str) -> String {
    f.on(&SMessage::BrowserKey(k.into()));
    f.window.note().unwrap_or_default().to_string()
}
fn press(f: &mut FinderFace, (x, y): (i32, i32)) {
    f.on(&SMessage::BrowserButton { down: true, x: x as f64, y: y as f64, mods: 0, surface: 0 });
    f.on(&SMessage::BrowserButton { down: false, x: x as f64, y: y as f64, mods: 0, surface: 0 });
}
fn until(f: &mut FinderFace, what: &str, is: impl Fn(&FinderFace) -> bool) {
    let t = Instant::now();
    while !is(f) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: {:?}", f.window.note());
        f.frame();
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn delete(f: &mut FinderFace, name: &str) {
    let i = f.window.list().rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"));
    (0..30).for_each(|_| drop(key(f, "Up")));
    (0..i).for_each(|_| drop(key(f, "Down")));
    assert!(key(f, "Delete").contains("is in the Trash."), "{name}");
}
fn there(f: &FinderFace) -> Vec<String> {
    f.window.place().unwrap().things().iter().map(|t| t.name().to_string()).collect()
}
fn asked(f: &FinderFace) -> Option<(String, bool)> {
    f.window.place()?.question().map(|q| (q.words.clone(), q.remove))
}
fn go(f: &mut FinderFace) {
    assert_eq!(key(f, "t"), "");
    assert!(f.window.place().is_some());
}

#[test]
fn trashplace_shows_what_is_in_it_and_puts_back() {
    let d = folder();
    let mut f = open(d.path());
    for n in ["a.txt", "Trip", "c.txt"] {
        delete(&mut f, n);
    }
    // One that nobody of ours put there.
    std::fs::write(d.path().join(".Trash/loose.txt"), "x").unwrap();
    go(&mut f);
    let mut names = there(&f);
    assert_eq!(names.pop().as_deref(), Some("loose.txt"), "what has no note is last");
    names.sort();
    assert_eq!(names, ["Trip", "a.txt", "c.txt"]);
    until(&mut f, "counted", |f| (0..4).all(|i| f.window.place().unwrap().weight(i).is_some_and(|w| w.done)));
    // The card of the folder: the browser's own, with the Trash's words.
    let p = f.window.place().unwrap();
    let trip = p.things().iter().position(|t| t.name() == "Trip").unwrap();
    let (r, w) = (p.pane().row_rect(trip), p.weight(trip).unwrap());
    f.on(&SMessage::BrowserMouseMove(120.0, (r.y + 22 + 8) as f64, 0));
    std::thread::sleep(Duration::from_millis(DWELL_MS + 50));
    f.frame();
    let c = f.window.place().unwrap().pane().card().expect("its card").content.clone();
    assert_eq!(c.title, "Trip");
    assert_eq!(c.facts, ["Folder", "Was in this folder", &format!("{} \u{b7} 3 items", words::blocks(w.blocks, 512)), "Moved to the Trash today", "Enter puts it back."]);
    // Put back: by the same road as Ctrl+Z, and never over anything.
    std::fs::create_dir(d.path().join("Trip")).unwrap();
    (0..5).for_each(|_| drop(key(&mut f, "Up")));
    (0..trip).for_each(|_| drop(key(&mut f, "Down")));
    let home = d.path().canonicalize().unwrap();
    assert_eq!(key(&mut f, "Return"), format!("\u{201c}Trip\u{201d} is not put back: something else has its name there now. Its Trash is {}/.Trash.", home.display()));
    std::fs::remove_dir(d.path().join("Trip")).unwrap();
    assert_eq!(key(&mut f, "Return"), "\u{201c}Trip\u{201d} is back in this folder.");
    assert_eq!(std::fs::read(d.path().join("Trip/day1/x.txt")).unwrap().len(), 5000);
    assert!(f.window.place().is_some() && !there(&f).contains(&"Trip".to_string()), "the person stays, and it is gone from there");
    // Nobody wrote down where this one was.
    (0..5).for_each(|_| drop(key(&mut f, "Down")));
    assert_eq!(key(&mut f, "Return"), trash::NOWHERE);
    assert_eq!(key(&mut f, "Delete"), trash::ALREADY);
    // Back at the list, it is true, and Ctrl+Z knows that Trip has gone back already: the next is c.txt, then a.txt.
    key(&mut f, "Escape");
    assert!(f.window.place().is_none() && f.window.list().rows().iter().any(|r| r.name == "Trip"));
    assert_eq!([key(&mut f, "Ctrl+z"), key(&mut f, "Ctrl+z"), key(&mut f, "Ctrl+z")], ["\u{201c}c.txt\u{201d} is back.", "\u{201c}a.txt\u{201d} is back.", trash::NOTHING]);
}

/// A photo in the Trash has its picture, by a client that reaches the Trash alone, though the window is on another folder.
#[test]
fn trashplace_has_pictures_from_outside_the_window() {
    let d = folder();
    std::fs::create_dir(d.path().join("Photos")).unwrap();
    let px: Vec<u8> = (0..40 * 30).flat_map(|i| [i as u8, 90, 200, 255]).collect();
    let png = pixel_core::png::encode::encode_rgba(40, 30, &px).unwrap();
    std::fs::write(d.path().join("Photos/p.png"), png).unwrap();
    let mut f = open_at(&d.path().join("Photos"), d.path());
    delete(&mut f, "p.png");
    go(&mut f);
    let at = f.window.place().unwrap().things()[0].at.clone();
    assert!(at.ends_with("/.Trash/p.png") && f.window.place().unwrap().things()[0].taken.now.is_none());
    until(&mut f, "its picture", |f| f.window.place().unwrap().pane().picture(&at).is_some());
    assert_eq!(key(&mut f, "Down"), "");
    assert_eq!(key(&mut f, "Return"), "\u{201c}p.png\u{201d} is back in this folder.");
}

/// The sentence, with one and with many, its figure the by-size view's; and everything that is no Yes.
#[test]
fn trashplace_the_question_and_every_way_to_keep() {
    let d = folder();
    let mut f = open(d.path());
    go(&mut f);
    assert_eq!(key(&mut f, "e"), trash::EMPTY);
    key(&mut f, "t");
    delete(&mut f, "c.txt");
    go(&mut f);
    key(&mut f, "e");
    until(&mut f, "asked", |f| asked(f).is_some());
    let one = words::blocks(build(&mut StdVolume::new(d.path().join(".Trash")), "", &Budget::default(), CONFIG).unwrap().nodes.iter().find(|n| n.name == "c.txt").unwrap().blocks, 512);
    assert_eq!(asked(&f), Some((format!("Remove the 1 thing in the Trash for good? This frees {one} and cannot be undone."), false)));
    key(&mut f, "Escape");
    key(&mut f, "t");
    for n in ["b.txt", "Trip"] {
        delete(&mut f, n);
    }
    go(&mut f);
    let all = |d: &Path| {
        let u = build(&mut StdVolume::new(d), ".Trash", &Budget::default(), CONFIG).unwrap();
        let top = &u.nodes[u.root];
        words::blocks(top.children.iter().map(|&c| &u.nodes[c]).filter(|n| n.name != ".index").map(|n| n.blocks).sum(), 512)
    };
    let many = format!("Remove the 3 things in the Trash for good? This frees {} and cannot be undone.", all(d.path()));
    let still = |f: &FinderFace, how: &str| {
        assert!(asked(f).is_none() && f.window.place().is_some(), "{how}: it no longer asks");
        assert_eq!(std::fs::read_dir(d.path().join(".Trash")).unwrap().count(), 4, "{how}: all is there, and the notes");
    };
    for how in ["Return", "Escape", "Down", "x", "Delete", "Ctrl+z", "t", "space"] {
        key(&mut f, "e");
        until(&mut f, "asked", |f| asked(f).is_some());
        // Held down, or pressed again and again, it is no answer.
        for n in 0..20 {
            key(&mut f, "e");
            assert_eq!(asked(&f), Some((many.clone(), false)), "{how}, e {n} times more");
        }
        key(&mut f, how);
        (0..5).for_each(|_| drop(f.frame()));
        still(&f, how);
    }
    // Chosen, then not.
    ["e", "Right", "Left", "Return"].iter().for_each(|k| drop(key(&mut f, k)));
    still(&f, "Right, Left, Enter");
    // By the pointer: elsewhere, and on "Keep them".
    for keep in [true, false] {
        press(&mut f, place::empty_button(900).centre());
        let (k, _) = place::buttons(f.window.place().unwrap().question().unwrap(), 900, 500);
        press(&mut f, if keep { k.centre() } else { (700, 200) });
        still(&f, if keep { "Keep them" } else { "a click elsewhere" });
    }
    // The window closes while it asks.
    key(&mut f, "e");
    key(&mut f, "Right");
    assert_eq!(asked(&f).map(|a| a.1), Some(true));
    drop(f);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(std::fs::read_dir(d.path().join(".Trash")).unwrap().count(), 4);
}

/// "Remove them": all that was counted goes, what is behind follows without a walk, and undo does not promise what is gone.
#[test]
fn trashplace_emptied_and_everything_follows() {
    let d = folder();
    let root = d.path().canonicalize().unwrap();
    let mut f = open(&root);
    key(&mut f, "u");
    until(&mut f, "counted", |f| f.window.by_size().is_some());
    key(&mut f, "u");
    for n in ["c.txt", "Trip"] {
        delete(&mut f, n);
    }
    // A line that names nothing is kept, and the person is told.
    let index = root.join(".Trash/.index");
    let notes = [&b"dear diary\n"[..], &std::fs::read(&index).unwrap()].concat();
    std::fs::write(&index, notes).unwrap();
    go(&mut f);
    key(&mut f, "e");
    until(&mut f, "asked", |f| asked(f).is_some());
    let (_, remove) = place::buttons(f.window.place().unwrap().question().unwrap(), 900, 500);
    press(&mut f, remove.centre());
    assert_eq!(f.window.note(), Some(trash::EMPTYING));
    until(&mut f, "emptied", |f| f.window.note() != Some(trash::EMPTYING));
    assert_eq!(f.window.note(), Some("2 things are removed for good. 1 line of its notes could not be read and is kept."));
    assert_eq!(std::fs::read(&index).unwrap(), b"dear diary\n");
    assert!(there(&f).is_empty() && f.window.place().is_some());
    assert_eq!(std::fs::read_dir(root.join(".Trash")).unwrap().count(), 1, "its notes");
    assert!(root.join("a.txt").exists() && root.join("b.txt").exists());
    assert_eq!(key(&mut f, "Ctrl+z"), trash::NOTHING);
    key(&mut f, "t");
    key(&mut f, "u");
    let u = &f.window.by_size().expect("still there").usage;
    says::same(u, &build(&mut StdVolume::new(&root), "", &Budget::default(), CONFIG).unwrap(), "after the Trash was emptied");
    assert_eq!(f.walks(), 1);
}

/// The by-size view is true after a put-back from the Trash's place, with that Trash in the window's folder and beside it.
#[test]
fn trashplace_the_by_size_view_follows_a_put_back() {
    for at in ["", "Trip"] {
        let d = folder();
        let home = d.path().canonicalize().unwrap();
        let root = home.join(at);
        let first = if at.is_empty() { "Trip" } else { "day1" };
        // It went in another window.
        let mut before = open_at(&root, &home);
        delete(&mut before, first);
        let mut f = open_at(&root, &home);
        key(&mut f, "u");
        until(&mut f, "counted", |f| f.window.by_size().is_some());
        // The Trash over the by-size view, and what is behind it as it was.
        go(&mut f);
        until(&mut f, "counted", |f| f.window.place().unwrap().weight(0).is_some_and(|w| w.done));
        until(&mut f, "whole", |f| !f.waits());
        key(&mut f, "Down");
        assert!(key(&mut f, "Return").ends_with("is back in this folder."), "{:?}", f.window.note());
        key(&mut f, "t");
        let u = &f.window.by_size().unwrap().usage;
        says::same(u, &build(&mut StdVolume::new(&root), "", &Budget::default(), CONFIG).unwrap(), at);
        assert_eq!(f.walks(), 1, "{at:?}");
    }
}

/// Another window puts something in while this one asks: nothing is removed, and it asks anew with that in the figures.
#[test]
fn trashplace_what_came_meanwhile_survives() {
    let d = folder();
    let (mut f, mut other) = (open(d.path()), open(d.path()));
    delete(&mut f, "c.txt");
    go(&mut f);
    key(&mut f, "e");
    until(&mut f, "asked", |f| asked(f).is_some());
    delete(&mut other, "b.txt");
    key(&mut f, "Right");
    key(&mut f, "Return");
    until(&mut f, "asked anew", |f| asked(f).is_some());
    assert!(asked(&f).unwrap().0.starts_with("Remove the 2 things") && !asked(&f).unwrap().1);
    assert_eq!(f.window.note(), Some("Something else is in the Trash now. Nothing was removed."));
    assert!(d.path().join(".Trash/b.txt").exists() && d.path().join(".Trash/c.txt").exists());
    // While it is being emptied nothing goes in or out.
    key(&mut f, "Right");
    key(&mut f, "Return");
    let line = key(&mut f, "Ctrl+z");
    assert!(line.contains("the Trash is being emptied") || line == trash::NOTHING, "{line}");
    until(&mut f, "emptied", |f| f.window.place().unwrap().things().is_empty());
    assert!(!d.path().join(".Trash/b.txt").exists() && d.path().join("a.txt").exists());
}

/// The same window over UnaFS: the core's Trash by attributes, and the same question.
#[test]
fn trashplace_on_unafs() {
    use matrix::trash::VaultTrash;
    use usage_core::browse::{Known, Mode, Row, View};
    use usage_core::face::Effect;
    use usage_core::fresh::{Changed, Changes};
    use usage_core::held::{Costs, Facts};
    use usage_core::model::Count;
    use usage_core::window::{Files, Found, NotFound, Opened, Window};
    struct Vault {
        t: VaultTrash<unafs::MemDevice>,
        none: Count,
    }
    impl Changes for Vault {
        fn since(&mut self, _: &[&str]) -> Option<Changed> {
            None
        }
    }
    impl Files for Vault {
        fn list(&mut self, folder: &str) -> Result<Vec<Row>, String> {
            let fs = self.t.fs();
            let id = fs.resolve_path(folder).map_err(|e| format!("{e:?}"))?;
            let v = fs.ls(id).map_err(|e| format!("{e:?}"))?;
            Ok(v.into_iter().filter(|e| e.name != ".Trash").map(|e| Row { path: format!("{folder}/{}", e.name), name: e.name, kind: matrix_core::Kind::File, depth: 0 }).collect())
        }
        fn reveal(&mut self, _: &str, _: Mode, _: View) -> Result<Found, NotFound> {
            Err(NotFound { words: "no".into(), gone: false })
        }
        fn walk(&mut self, _: bool) {}
        fn known(&self) -> Known<'_> {
            Known::SoFar(&self.none)
        }
        fn facts(&self, _: &str) -> Option<Facts> {
            None
        }
        fn open(&mut self, _: &str) -> Opened {
            Opened::Says("no".into())
        }
        fn heard(&mut self) -> Option<Option<String>> {
            None
        }
        fn bin(&mut self) -> Option<&mut dyn trash::Bin> {
            Some(&mut self.t)
        }
        fn refused(&mut self, _: &Effect) -> String {
            "no".into()
        }
    }
    struct NoPictures;
    impl usage_core::Previews for NoPictures {
        fn preview(&mut self, _: &usage_core::Ask) -> usage_core::Preview {
            usage_core::Preview::None
        }
    }
    let mut fs = unafs::UnaFS::format(unafs::MemDevice::new(), 64).unwrap();
    let mut at = fs.resolve_path("/").unwrap();
    for d in ["home", "una"] {
        at = fs.mkdir(at, d.into()).unwrap();
    }
    for n in ["a.txt", "b.txt", "keep.txt"] {
        let f = fs.create_file(at, n.into()).unwrap();
        fs.write_data(f, 0, &[7; 20_000]).unwrap();
    }
    let none = Count::new(Costs { unit: 4096, per_file_blocks: 0, write_margin: 0 }, CONFIG);
    let mut v = Vault { t: VaultTrash::new(fs, "una"), none };
    let mut w = Window::open(&mut v, "/home/una", 700, 400).unwrap();
    let key = |w: &mut Window, v: &mut Vault, k| {
        w.input(Input::Key(k, Mods::default()), v);
        w.frame(v, &mut NoPictures);
    };
    for k in [Key::Down, Key::Delete, Key::Delete, Key::Char('t'), Key::Char('e')] {
        key(&mut w, &mut v, k);
    }
    let p = w.place().unwrap();
    assert_eq!((p.things().len(), p.things()[0].from().as_str()), (2, "/home/una"));
    // A trashed object holds its own record beside its contents: as the by-size view says.
    let q = p.question().expect("counted at once").words.clone();
    assert!(q.starts_with("Remove the 2 things in the Trash for good? This frees ") && !q.contains("at most"), "{q}");
    for k in [Key::Right, Key::Enter] {
        key(&mut w, &mut v, k);
    }
    assert_eq!((w.note(), w.place().unwrap().things().len()), (Some("2 things are removed for good."), 0));
    let fs = v.t.fs();
    assert!(fs.resolve_path("/home/una/keep.txt").is_ok() && fs.resolve_path("/home/una/a.txt").is_err());
    assert!(fs.query(una_abi::TRASH_QUERY).unwrap().is_empty());
}
