// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEYBOARD-ONLY (LEDGER SR1863): every road of the file window walked by keys alone, over real files in a temporary folder with a home and a Trash
//! of its own. Nothing here moves a pointer.

use std::path::Path;
use std::time::{Duration, Instant};

use bandy::{SMessage, TabulaCommand};
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use matrix::hands::HostHands;
use usage_core::Panel;
use usage_core::browse::Mode;
use usage_core::model::Config;
use usage_core::{trash, words};

struct Person(FinderFace);
impl Person {
    fn at(d: &Path) -> Person {
        let config = Config { now: 4_000_000_000, old_days: Some(365), old_min_blocks: 1, whole_volume: false };
        let mut f = FinderFace::open(d.to_path_buf(), config, 900, 400).unwrap();
        f.trash_in(Box::new(HostTrash::new(d.to_path_buf(), Some(d.to_path_buf()))));
        f.hands_in(Box::new(HostHands::new(d.to_path_buf())));
        Person(f)
    }
    /// THE ONLY WAY anything is said to the window here. What the line at the foot says then.
    fn keys(&mut self, keys: &str) -> String {
        for k in keys.split(' ') {
            self.0.on(&match k {
                // As GTK says these.
                "Ctrl+c" => SMessage::BrowserCopy,
                "Ctrl+a" => SMessage::BrowserSelectAll,
                k => SMessage::BrowserKey(k.into()),
            });
            let mut c = k.chars();
            if let (Some(l), None) = (c.next(), c.next()) {
                self.0.on(&SMessage::BrowserText(l.into()));
            }
            self.0.frame();
        }
        self.0.window.note().unwrap_or_default().to_string()
    }
    fn until(&mut self, what: &str, is: impl Fn(&FinderFace) -> bool) {
        let t = Instant::now();
        while !is(&self.0) {
            assert!(t.elapsed() < Duration::from_secs(20), "{what}");
            self.0.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn chosen(&self) -> &str {
        let l = self.0.window.list();
        l.selected().map_or("", |i| &l.rows()[i].name)
    }
}

fn folder() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("Trip/day")).unwrap();
    for i in 0..60 {
        std::fs::write(d.path().join(format!("file{i:02}.txt")), vec![b'a'; 1000 * (i + 1)]).unwrap();
    }
    for (n, k) in [("Trip/a.txt", 3), ("Trip/b.txt", 90), ("Trip/day/c.txt", 200)] {
        std::fs::write(d.path().join(n), vec![b'b'; k * 1000]).unwrap();
    }
    d
}

#[test]
fn keyboard_every_road_without_a_pointer() {
    let d = folder();
    let mut p = Person::at(d.path());
    // THE LIST: to the end and back, a screen at a time; a card by resting; into a folder and out.
    p.keys("End");
    assert_eq!(p.chosen(), "file59.txt");
    p.keys("Page_Up Page_Up Page_Down Home");
    assert_eq!(p.chosen(), "Trip");
    p.until("the card of what is chosen", |f| f.window.list().card().is_some());
    p.keys("Escape");
    assert!(p.0.window.list().card().is_none() && p.chosen() == "Trip", "Escape closes the card alone");
    p.keys("Return");
    assert_eq!(p.0.window.folder(), "Trip");
    p.keys("BackSpace");
    assert_eq!((p.0.window.folder(), p.chosen()), ("", "Trip"));
    // A file, opened.
    p.0.says();
    assert_eq!(p.keys("End Return"), "Asked Tabula to open \u{201c}file59.txt\u{201d}.");
    assert!(p.0.says().iter().any(|m| matches!(m, SMessage::Tabula(TabulaCommand::EditorOpen { path, .. }) if path.ends_with("/file59.txt"))));
    // THE GRID, the same things.
    p.keys("g Home Right Down Left Up");
    assert!(p.0.window.list().mode() == Mode::Grid && p.chosen() == "Trip");
    p.keys("End Page_Up Page_Down");
    p.until("a card in the grid", |f| f.window.list().card().is_some());
    p.keys("Escape Home Return BackSpace g");
    assert!(p.0.window.list().mode() == Mode::List && p.chosen() == "Trip");
    // BY SIZE: in, a card, down two levels and out, the colours, the hidden parts, the outdated list and its picks.
    p.keys("u");
    p.until("by size", |f| f.window.by_size().is_some());
    p.keys("Home i");
    assert!(p.0.window.by_size().unwrap().card.is_some());
    p.keys("i Return Down Return");
    assert_eq!(p.0.window.by_size().unwrap().crumbs(), "This folder \u{203a} Trip \u{203a} day");
    p.keys("BackSpace Escape End Page_Up Page_Down Home m m h h h");
    assert_eq!(p.0.window.by_size().unwrap().stack.len(), 1);
    p.keys("c End Home space Down space");
    let f = p.0.window.by_size().unwrap();
    assert!(f.panel == Panel::Candidates && f.picked == [0, 1], "{:?}", f.picked);
    // Several next to each other, by Shift; to the Trash together, and back.
    p.keys("c Home Shift+Down Shift+Down");
    assert_eq!(p.0.window.by_size().unwrap().selected.len(), 3);
    assert_eq!(p.keys("Delete"), "3 things are in the Trash. Ctrl+Z puts them back.");
    assert_eq!(p.keys("Ctrl+z"), "3 things are back.");
    // What is chosen there, in the list; and the by-size view again as it was.
    p.keys("Home r");
    assert!(p.0.window.by_size().is_none() && p.chosen() == "Trip");
    p.keys("u Escape");
    assert!(p.0.window.by_size().is_none());
    // THE TRASH: two things in, one card, one put back; then the question, kept, and answered.
    p.keys("End Delete Delete t");
    let names = |p: &Person| p.0.window.place().unwrap().things().len();
    assert_eq!(names(&p), 2);
    p.keys("Home End Page_Up");
    p.until("a card in the Trash", |f| f.window.place().unwrap().pane().card().is_some());
    p.keys("Escape");
    assert!(p.0.window.place().is_some());
    assert!(p.keys("Return").ends_with("is back in this folder."));
    p.keys("e");
    p.until("it asks", |f| f.window.place().unwrap().question().is_some());
    p.keys("Return");
    assert_eq!(names(&p), 1);
    p.keys("e Right Return");
    p.until("it is empty", |f| f.window.place().unwrap().things().is_empty());
    assert_eq!(p.0.window.note(), Some("1 thing is removed for good."));
    assert_eq!(p.keys("e"), trash::EMPTY);
    p.keys("t");
    assert!(p.0.window.place().is_none() && p.0.window.list().rows().iter().filter(|r| r.name.ends_with(".txt")).count() == 59);
    // KEY-TOGGLE (LEDGER SR1916): things that do not lie next to each other, in the list, among the pictures, by size and in the Trash.
    let texts = |p: &Person| p.0.window.list().rows().iter().filter(|r| r.name.ends_with(".txt")).count();
    for view in ["End", "g End"] {
        let up = if view == "End" { "Ctrl+Up" } else { "Ctrl+Left" };
        p.keys(&format!("{view} {up} {up} space {up} {up} space space space"));
        assert_eq!(p.0.window.list().chosen().len(), 3);
        assert_eq!(p.keys("Delete"), "3 things are in the Trash. Ctrl+Z puts them back.");
        assert_eq!((texts(&p), p.keys("Ctrl+z").as_str()), (56, "3 things are back."));
    }
    p.keys("g u");
    p.until("by size", |f| f.window.by_size().is_some());
    p.keys("Home Ctrl+Down Ctrl+Down space Ctrl+Down Ctrl+Down space");
    assert_eq!(p.0.window.by_size().unwrap().selected.len(), 3);
    assert_eq!(p.keys("Delete"), "3 things are in the Trash. Ctrl+Z puts them back.");
    p.keys("t Home Ctrl+Down Ctrl+Down space");
    assert_eq!(p.keys("Return"), "2 things are back.");
    assert_eq!(p.0.window.place().unwrap().things().len(), 1);
    p.keys("Ctrl+a Return t Escape Escape");
    assert!(p.0.window.by_size().is_none() && texts(&p) == 59);
    // THE SHEET: down, up, to its end, away; by its other key; nothing else is done meanwhile.
    p.keys("Shift+question Down Page_Down End Up Home Delete e");
    assert!(p.0.window.helped());
    p.keys("Escape F1 F1");
    assert!(!p.0.window.helped() && texts(&p) == 59);
}

/// KEY-TOGGLE (LEDGER SR1916): 5,000 chosen by one key, to the Trash and back.
#[test]
fn keyboard_five_thousand_at_once() {
    let d = tempfile::tempdir().unwrap();
    (0..5000).for_each(|i| std::fs::write(d.path().join(format!("f{i:04}")), "x").unwrap());
    let mut p = Person::at(d.path());
    let (t, said) = (Instant::now(), p.keys("Ctrl+a Delete"));
    let went = t.elapsed();
    assert_eq!(said, "5000 things are in the Trash. Ctrl+Z puts them back.");
    assert_eq!(p.0.window.list().rows().iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), [".Trash"]);
    let (t, said) = (Instant::now(), p.keys("Ctrl+z"));
    let back = t.elapsed();
    println!("MEASURE 5,000 things: to the Trash {went:?}, back {back:?}");
    assert_eq!(said, "5000 things are back.");
    assert_eq!(p.0.window.list().chosen().len(), 5000);
    // The Trash itself is not one of them.
    assert_eq!((p.keys("Ctrl+a Delete").as_str(), p.0.window.list().rows().len()), ("5000 things are in the Trash. Ctrl+Z puts them back.", 1));
}

/// Every key the window's own help names does something, wherever it is named.
#[test]
fn keyboard_what_the_bar_says_is_true() {
    for (help, keys) in [(words::LIST_KEYS, ["g", "u"]), (words::GRID_KEYS, ["g", "u"]), (words::TRASH_KEY, ["t", "t"])] {
        assert!(keys.iter().all(|k| help.contains(&format!("{k}: "))), "{help}");
    }
    let d = folder();
    for (key, far) in [("Page_Down", "Page Down"), ("End", "End")] {
        let mut p = Person::at(d.path());
        p.keys("Home");
        p.keys(key);
        assert!(words::FAR_KEYS.contains(far) && p.0.window.list().selected().unwrap() > 1);
        p.keys(if key == "End" { "Home" } else { "Page_Up" });
        assert!(p.0.window.list().selected() == Some(0));
    }
}

/// By size what has a line of its own is chosen; and a counted tree follows a lot from the list without a stop a person sees.
#[test]
fn keyboard_a_lot_and_the_sizes() {
    let d = tempfile::tempdir().unwrap();
    (0..2000).for_each(|i| std::fs::write(d.path().join(format!("f{i:04}")), vec![b'x'; 5000 + i]).unwrap());
    let mut p = Person::at(d.path());
    p.keys("Down u");
    p.until("by size", |f| f.window.by_size().is_some());
    assert_eq!(p.keys("Ctrl+a Delete"), "64 things are in the Trash. Ctrl+Z puts them back.");
    assert_eq!((p.keys("Ctrl+z").as_str(), p.0.window.by_size().unwrap().selected.len()), ("64 things are back.", 64));
    let walks = p.0.walks();
    p.keys("u");
    let (t, said) = (Instant::now(), p.keys("Ctrl+a Delete"));
    let went = t.elapsed();
    assert_eq!(said, "2000 things are in the Trash. Ctrl+Z puts them back.");
    let (t, said) = (Instant::now(), p.keys("Ctrl+z"));
    println!("MEASURE 2,000 with their sizes counted: to the Trash {went:?}, back {:?}", t.elapsed());
    assert_eq!((said.as_str(), p.0.walks()), ("2000 things are back.", walks));
}

/// MATRIX-RENAME and MATRIX-CARRY (LEDGER SR1917, SR1918) without a pointer: a folder made and named, things moved into it and copied back, the question
/// about a taken name both ways, a name given and taken back, all of it undone; in the list, among the pictures and by size.
#[test]
fn keyboard_names_and_copies_without_a_pointer() {
    let d = folder();
    let mut p = Person::at(d.path());
    let was: Vec<_> = p.0.window.list().rows().to_vec();
    let done = |p: &mut Person| {
        p.until("it is done", |f| !f.window.busy());
        p.0.window.note().unwrap_or_default().to_string()
    };
    p.keys("Ctrl+Shift+N N e w Return");
    assert_eq!(p.chosen(), "New");
    p.keys("End Shift+Up Ctrl+x");
    while p.chosen() != "New" {
        p.keys("Up");
    }
    p.keys("Return Shift+Insert");
    assert_eq!(done(&mut p), "2 things are moved to \u{201c}New\u{201d}. Ctrl+Z takes that back.");
    // Among the pictures: one copied beside itself, then into the folder around, where nothing has its name.
    p.keys("g Home Ctrl+c Shift+Insert");
    assert!(done(&mut p).contains("file58 2.txt"));
    p.keys("Ctrl+c BackSpace Shift+Insert");
    assert!(done(&mut p).contains("\u{201c}file58 2.txt\u{201d} is copied"));
    // Again: its name is taken. Escape, then the one answer, then the other.
    p.keys("Shift+Insert Escape");
    assert_eq!(p.0.window.note(), Some(usage_core::carry::NOTHING_DONE));
    p.keys("Shift+Insert Right Return");
    assert_eq!(p.0.window.note(), Some(usage_core::carry::NOTHING_DONE));
    p.keys("Shift+Insert Return");
    assert!(done(&mut p).contains("\u{201c}file58 2 2.txt\u{201d} is copied"));
    // Its name, by size.
    p.keys("g u");
    p.until("by size", |f| f.window.by_size().is_some());
    p.keys("Home F2 Ctrl+a B i g Return");
    assert!(p.0.window.note().unwrap().contains("is called \u{201c}Big\u{201d} now"));
    // All of it back, the last first.
    let mut steps = 0;
    while { p.keys("Ctrl+z"); done(&mut p) != trash::NOTHING } {
        steps += 1;
        assert!(steps < 20);
    }
    assert_eq!(steps, 7);
    p.keys("Escape Escape");
    let now: Vec<_> = p.0.window.list().rows().iter().filter(|r| r.name != ".Trash").cloned().collect();
    assert_eq!(now, was);
}
