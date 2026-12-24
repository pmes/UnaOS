// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEYBOARD-ONLY (LEDGER SR1863): every road of the file window walked by keys alone, over real files in a temporary folder with a home and a Trash
//! of its own. Nothing here moves a pointer. What a person cannot do without one is in the ledger by name: KEY-TOGGLE (by size, choosing
//! things that do not lie next to each other).

use std::path::Path;
use std::time::{Duration, Instant};

use bandy::{SMessage, TabulaCommand};
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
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
        Person(f)
    }
    /// THE ONLY WAY anything is said to the window here. What the line at the foot says then.
    fn keys(&mut self, keys: &str) -> String {
        for k in keys.split(' ') {
            self.0.on(&SMessage::BrowserKey(k.into()));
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
