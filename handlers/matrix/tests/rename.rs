// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-RENAME (LEDGER SR1917; Peter, R140: "should integrate with the file browser and be fully interactive"): F2 and Ctrl+Shift+N over real files in a
//! temporary folder, by the messages a Surface sends.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use matrix::hands::HostHands;
use usage_core::model::Config;
use usage_core::{trash, words};

struct Person {
    f: FinderFace,
    d: tempfile::TempDir,
}
impl Person {
    fn new() -> Person {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Trip/deep")).unwrap();
        for (n, k) in [("a.txt", 9), ("b.txt", 40), ("Trip/c.txt", 80), ("Trip/deep/d.txt", 30)] {
            std::fs::write(d.path().join(n), vec![b'x'; k * 1000]).unwrap();
        }
        Person { f: open(d.path()), d }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.d.path().join(p)
    }
    fn key(&mut self, k: &str) {
        self.f.on(&SMessage::BrowserKey(k.into()));
        // What GTK says besides, where a key is a letter.
        let mut c = k.chars();
        if let (Some(l), None) = (c.next(), c.next()) {
            self.f.on(&SMessage::BrowserText(l.into()));
        }
        self.f.frame();
    }
    /// Keys, then what the foot says.
    fn keys(&mut self, keys: &str) -> String {
        keys.split(' ').for_each(|k| self.key(k));
        self.note()
    }
    fn write(&mut self, name: &str) -> String {
        for c in name.chars() {
            // A letter's key has a name that is no letter ("period"), and its text.
            self.f.on(&SMessage::BrowserKey(if c.is_ascii_alphanumeric() { c.into() } else { "period".into() }));
            self.f.on(&SMessage::BrowserText(c.into()));
        }
        self.f.frame();
        self.f.window.writing().map_or(String::new(), |w| w.line.text())
    }
    fn note(&self) -> String {
        self.f.window.note().unwrap_or_default().into()
    }
    fn until(&mut self, what: &str, is: impl Fn(&FinderFace) -> bool) {
        let t = Instant::now();
        while !is(&self.f) {
            assert!(t.elapsed() < Duration::from_secs(20), "{what}");
            self.f.frame();
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    fn chosen(&self) -> Vec<String> {
        let l = self.f.window.list();
        l.chosen().iter().map(|&i| l.rows()[i].name.clone()).collect()
    }
    fn names(&self, dir: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.at(dir)).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }
}
fn open(d: &Path) -> FinderFace {
    let config = Config { now: 4_000_000_000, old_days: None, old_min_blocks: 1, whole_volume: false };
    let mut f = FinderFace::open(d.to_path_buf(), config, 900, 400).unwrap();
    f.trash_in(Box::new(HostTrash::new(d.to_path_buf(), Some(d.to_path_buf()))));
    f.hands_in(Box::new(HostHands::new(d.to_path_buf())));
    f
}

#[test]
fn rename_in_the_list_and_among_the_pictures() {
    let mut p = Person::new();
    for grid in [false, true] {
        if grid {
            p.keys("g");
        }
        // To `a.txt`: the stem gives way, the ending stays.
        p.keys(if grid { "Home Right F2" } else { "Home Down F2" });
        assert_eq!(p.write("t"), "t.txt", "`t` is a letter of the name now, not the Trash");
        assert_eq!(p.write("he letter?"), "the letter?.txt");
        assert_eq!(p.keys("BackSpace Return"), "\u{201c}a.txt\u{201d} is called \u{201c}the letter.txt\u{201d} now. Ctrl+Z takes that back.");
        assert_eq!((p.names(""), p.chosen()), (vec!["Trip".into(), "b.txt".into(), "the letter.txt".to_string()], vec!["the letter.txt".to_string()]));
        assert_eq!(std::fs::metadata(p.at("the letter.txt")).unwrap().len(), 9000);
        assert_eq!(p.keys("Ctrl+z"), "\u{201c}a.txt\u{201d} has its old name again.");
        assert_eq!((p.names(""), p.chosen()), (vec!["Trip".into(), "a.txt".into(), "b.txt".to_string()], vec!["a.txt".to_string()]));
    }
    // Escape, and Enter on the name as it was, leave it; neither is a step.
    p.keys("F2");
    p.write("zzz");
    p.keys("Escape");
    p.keys("F2 Return");
    assert!(p.f.window.writing().is_none() && p.keys("Ctrl+z") == trash::NOTHING && p.names("").len() == 3);
}

/// Refused in words; the line stays to be mended; the disk is as it was, to the byte and to the time of the folder.
#[test]
fn rename_refused_before_anything_is_touched() {
    let mut p = Person::new();
    std::os::unix::fs::symlink("nowhere", p.at("way")).unwrap();
    let mut p = Person { f: open(p.d.path()), d: std::mem::replace(&mut p.d, tempfile::tempdir().unwrap()) };
    let stamp = |p: &Person| std::fs::metadata(p.d.path()).unwrap().modified().unwrap();
    let was = (p.names(""), stamp(&p));
    p.keys("Home Down F2 Ctrl+a");
    assert_eq!(p.f.window.writing().unwrap().path, "a.txt");
    for (name, why) in [("b.txt", "something else has this name here"), ("Trip", "something else"), ("way", "something else"), ("x/y", "slash"), ("..", "a folder itself"), ("  ", "spaces alone"), (".Trash", "Trash"), (&"\u{e9}".repeat(200), "too long")] {
        p.keys("Ctrl+a BackSpace");
        p.write(name);
        let said = p.keys("Return");
        assert!(said.starts_with("\u{201c}a.txt\u{201d} keeps its name: ") && said.contains(why), "{name}: {said}");
        assert_eq!((p.names(""), stamp(&p), p.f.window.writing().unwrap().line.text()), (was.0.clone(), was.1, name.into()), "{name}");
    }
    p.keys("Ctrl+a BackSpace");
    assert!(p.keys("Return").contains("at least one letter"));
    assert_eq!(std::fs::read(p.at("b.txt")).unwrap().len(), 40_000);
    // Mended, and given by a click elsewhere.
    p.write("fine");
    p.f.on(&SMessage::BrowserButton { down: true, x: 500.0, y: 390.0, mods: 0, surface: 0 });
    assert!(p.f.window.writing().is_none() && p.at("fine").exists() && !p.at("a.txt").exists());
    // A click elsewhere with a name that is refused: the old one stays, and the words.
    p.keys("F2 Ctrl+a");
    p.write("b.txt");
    p.f.on(&SMessage::BrowserButton { down: true, x: 500.0, y: 390.0, mods: 0, surface: 0 });
    assert!(p.f.window.writing().is_none() && p.at("fine").exists() && p.note().contains("keeps its name"));
    assert!(p.keys("Ctrl+z").contains("\u{201c}a.txt\u{201d} has its old name again."));
}

/// Without hands, as a window that was given none: words, and nothing.
#[test]
fn rename_a_window_that_may_not() {
    let p = Person::new();
    let config = Config { now: 1, old_days: None, old_min_blocks: 1, whole_volume: false };
    let mut f = FinderFace::open(p.d.path().to_path_buf(), config, 900, 400).unwrap();
    for (keys, said) in [(["Down", "F2"], "keeps its name: this window changes nothing."), (["Down", "Ctrl+Shift+N"], "No folder is made here: this window changes nothing.")] {
        keys.iter().for_each(|k| f.on(&SMessage::BrowserKey((*k).into())));
        assert!(f.window.note().unwrap().ends_with(said) && f.window.writing().is_none(), "{:?}", f.window.note());
    }
    assert_eq!(p.names("").len(), 3);
}

#[test]
fn rename_a_new_folder_and_its_name() {
    let mut p = Person::new();
    p.keys("Home Return Ctrl+Shift+N");
    assert_eq!((p.names("Trip"), p.write("")), (vec!["New folder".into(), "c.txt".into(), "deep".to_string()], "New folder".to_string()));
    p.write("Maps");
    p.keys("Return");
    assert_eq!((p.names("Trip"), p.chosen()), (vec!["Maps".into(), "c.txt".into(), "deep".to_string()], vec!["Maps".to_string()]));
    // One whose name is left as it is; the next has a number.
    p.keys("Ctrl+Shift+N Escape Ctrl+Shift+N Return");
    assert_eq!(p.names("Trip"), ["Maps", "New folder", "New folder 2", "c.txt", "deep"]);
    // Back, step by step: made things go to the Trash, whatever came into them.
    std::fs::write(p.at("Trip/New folder 2/mine"), "mine").unwrap();
    assert_eq!(p.keys("Ctrl+z"), "\u{201c}New folder 2\u{201d} is in the Trash.");
    assert_eq!(std::fs::read_to_string(p.at(".Trash/New folder 2/mine")).unwrap(), "mine");
    p.keys("Ctrl+z");
    assert_eq!(p.keys("Ctrl+z"), "\u{201c}New folder\u{201d} has its old name again.");
    p.keys("Ctrl+z");
    assert_eq!((p.names("Trip"), p.keys("Ctrl+z").as_str()), (vec!["c.txt".into(), "deep".to_string()], trash::NOTHING));
    // In a folder nobody may write to it is refused (root may everywhere: then this holds nothing).
    std::fs::set_permissions(p.at("Trip"), std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    let said = p.keys("Ctrl+Shift+N");
    assert!(p.names("Trip").len() == 3 || said == "No folder is made here: this may not be changed here.", "{said}");
    std::fs::set_permissions(p.at("Trip"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// Undo leaves alone what is another thing now, and follows a person who went into the folder.
#[test]
fn rename_back_only_what_is_still_it() {
    let mut p = Person::new();
    p.keys("Home F2");
    p.write("Tour");
    p.keys("Return Return");
    assert_eq!(p.f.window.folder(), "Tour");
    // From inside it: the folder has its old name, and the person is still in it.
    assert_eq!(p.keys("Ctrl+z"), "\u{201c}Trip\u{201d} has its old name again.");
    assert_eq!((p.f.window.folder(), p.f.window.list().rows().len()), ("Trip", 2));
    p.keys("BackSpace Down F2");
    p.write("z");
    p.keys("Return");
    // Somebody else took it away and put another there.
    std::fs::rename(p.at("z.txt"), p.at("kept")).unwrap();
    std::fs::write(p.at("z.txt"), "theirs").unwrap();
    assert_eq!(p.keys("Ctrl+z"), "Nothing is taken back: something else is called \u{201c}z.txt\u{201d} now.");
    assert_eq!(std::fs::read_to_string(p.at("z.txt")).unwrap(), "theirs");
    // The old name is taken meanwhile.
    p.keys("End F2");
    p.write("q");
    p.keys("Return");
    let new = p.chosen()[0].clone();
    let old = if new == "q.txt" { "z.txt" } else { "kept" };
    std::fs::write(p.at(old), "theirs too").unwrap();
    assert!(p.keys("Ctrl+z").ends_with("keeps its name: something else has this name here."), "{}", p.note());
    assert_eq!(std::fs::read_to_string(p.at(old)).unwrap(), "theirs too");
}

/// By size: written in its line; the tree follows without a walk, and says what a walk says.
#[test]
fn rename_by_size() {
    let mut p = Person::new();
    p.keys("Down u");
    p.until("by size", |f| f.window.by_size().is_some());
    let walks = p.f.walks();
    let says = |p: &Person| {
        let u = &p.f.window.by_size().unwrap().usage;
        let mut v: Vec<(String, u64, u64)> = u.nodes.iter().filter(|n| n.parent.is_some()).map(|n| (n.path.clone(), n.blocks, n.items)).collect();
        v.sort();
        (v, u.nodes[u.root].blocks, u.entries)
    };
    let before = says(&p);
    p.keys("Home F2");
    p.write("Tour");
    assert_eq!(p.keys("Return"), "\u{201c}Trip\u{201d} is called \u{201c}Tour\u{201d} now. Ctrl+Z takes that back.");
    let f = p.f.window.by_size().unwrap();
    assert!(f.selected.iter().eq(["Tour"]) && f.usage.find("Tour/deep/d.txt").is_some() && f.usage.find("Trip").is_none());
    let now = says(&p);
    let config = Config { now: 4_000_000_000, old_days: None, old_min_blocks: 1, whole_volume: false };
    let u = usage_core::build(&mut matrix::volume::StdVolume::new(p.d.path()), "", &usage_core::Budget::default(), config).unwrap();
    let mut walked: Vec<(String, u64, u64)> = u.nodes.iter().filter(|n| n.parent.is_some()).map(|n| (n.path.clone(), n.blocks, n.items)).collect();
    walked.sort();
    assert_eq!(now, (walked, u.nodes[u.root].blocks, u.entries));
    p.keys("Ctrl+z");
    assert_eq!((says(&p), p.f.walks()), (before, walks));
    // A folder made there is shown in the list, and by size it is in the figures.
    let entries = p.f.window.by_size().unwrap().usage.entries;
    p.keys("Ctrl+Shift+N Escape");
    assert!(p.f.window.by_size().is_none() && p.chosen() == ["New folder"]);
    p.keys("u");
    assert_eq!((p.f.window.by_size().unwrap().usage.entries, p.f.walks()), (entries + 1, walks));
}

/// The thing goes while its name is written; and one whose new name a list leaves out is said to be so.
#[test]
fn rename_what_is_gone_and_what_is_not_shown() {
    let mut p = Person::new();
    p.keys("Home Down F2");
    std::fs::remove_file(p.at("a.txt")).unwrap();
    p.until("it is seen", |f| f.window.writing().is_none());
    assert_eq!(p.note(), words::gone("a.txt"));
    p.keys("Home F2");
    p.write("target");
    assert!(p.keys("Return").contains("Things of that name are not listed here"), "{}", p.note());
    assert!(p.at("target").exists());
    assert!(p.keys("Ctrl+z").contains("\u{201c}Trip\u{201d} has its old name again.") && p.chosen() == ["Trip"]);
}

/// In the Trash's folder, opened as a folder, nothing is renamed: its notes know things by their names.
#[test]
fn rename_nothing_in_the_trash() {
    let mut p = Person::new();
    p.keys("End Delete");
    let row = p.f.window.list().rows().iter().position(|r| r.name == ".Trash").unwrap();
    p.keys("Home");
    (0..row).for_each(|_| p.key("Down"));
    assert!(p.keys("F2").ends_with("keeps its name: what is in the Trash keeps its name until it is put back."));
    p.keys("Return End");
    assert!(p.f.window.folder() == ".Trash" && p.keys("F2").contains("keeps its name") && p.keys("Ctrl+Shift+N").contains("this is the Trash"));
    assert_eq!(p.names(".Trash").len(), 2);
}
