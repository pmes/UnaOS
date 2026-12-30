// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-CARRY (LEDGER SR1918; Peter, R140: "should integrate with the file browser and be fully interactive"): Ctrl+C, Ctrl+X and Ctrl+V over real files in a
//! temporary folder, by the messages a Surface sends. What the thread does with a file is held by handlers/matrix/src/carry.rs.
#[path = "../../../unaos/libs/test_fetch.rs"]
mod test_fetch;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::bin::HostTrash;
use matrix::face::FinderFace;
use matrix::hands::HostHands;
use matrix::volume::StdVolume;
use usage_core::model::Config;
use usage_core::{Budget, build, carry, trash};

const CONFIG: Config = Config { now: 4_000_000_000, old_days: None, old_min_blocks: 1, whole_volume: false };

struct Person {
    f: FinderFace,
    d: tempfile::TempDir,
    /// The clipboard of this person's computer.
    clip: String,
}
impl Person {
    /// `a.txt`, `b.txt`, `Trip` with `a.txt`, `c.txt` and `deep/d.txt`, `Box` with nothing.
    fn new() -> Person {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("Trip/deep")).unwrap();
        std::fs::create_dir(d.path().join("Box")).unwrap();
        for (n, k) in [("a.txt", 9), ("b.txt", 40), ("Trip/a.txt", 20), ("Trip/c.txt", 80), ("Trip/deep/d.txt", 30)] {
            std::fs::write(d.path().join(n), n.repeat(k * 100)).unwrap();
        }
        Person { f: Person::open(d.path()), d, clip: "somebody's words".into() }
    }
    fn open(d: &Path) -> FinderFace {
        let mut f = FinderFace::open(d.to_path_buf(), CONFIG, 900, 400).unwrap();
        f.trash_in(Box::new(HostTrash::new(d.to_path_buf(), Some(d.to_path_buf()))));
        f.hands_in(Box::new(HostHands::new(d.to_path_buf())));
        f
    }
    fn at(&self, p: &str) -> PathBuf {
        self.d.path().join(p)
    }
    /// Keys as GTK sends them, and what the foot says once nothing is under way.
    fn keys(&mut self, keys: &str) -> String {
        for k in keys.split(' ') {
            self.f.on(&match k {
                "Ctrl+c" => SMessage::BrowserCopy,
                "Ctrl+a" => SMessage::BrowserSelectAll,
                "Ctrl+v" => SMessage::BrowserPaste(self.clip.clone()),
                k => SMessage::BrowserKey(k.into()),
            });
            for m in self.f.says() {
                if let SMessage::BrowserClipboardSet(t) = m {
                    self.clip = t;
                }
            }
            self.until("it is done", |f| !f.window.busy());
        }
        self.f.window.note().unwrap_or_default().into()
    }
    fn until(&mut self, what: &str, is: impl Fn(&FinderFace) -> bool) {
        let t = Instant::now();
        loop {
            self.f.frame();
            if is(&self.f) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// To `name` in the list.
    fn go(&mut self, name: &str) {
        self.keys("Home");
        while self.chosen() != [name] {
            let was = self.chosen();
            self.keys("Down");
            assert_ne!(self.chosen(), was, "no {name}");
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
    fn read(&self, p: &str) -> String {
        std::fs::read_to_string(self.at(p)).unwrap()
    }
    /// All that is there: names and contents.
    fn all(&self) -> Vec<(String, String)> {
        fn walk(d: &Path, at: &Path, v: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name() != ".Trash") {
                let (p, dir) = (e.path(), e.file_type().unwrap().is_dir());
                v.push((p.strip_prefix(at).unwrap().to_str().unwrap().into(), if dir { String::new() } else { std::fs::read_to_string(&p).unwrap() }));
                if dir {
                    walk(&p, at, v);
                }
            }
        }
        let mut v = Vec::new();
        walk(self.d.path(), self.d.path(), &mut v);
        v.sort();
        v
    }
    /// The counted tree on the screen is what a walk says now.
    fn as_walked(&self, what: &str) {
        let says = |u: &usage_core::Usage| {
            let mut v: Vec<(String, u64, u64, u64)> = u.nodes.iter().filter(|n| n.parent.is_some()).map(|n| (n.path.clone(), n.blocks, n.items, n.newest)).collect();
            v.sort();
            (v, u.nodes[u.root].blocks, u.entries)
        };
        let w = build(&mut StdVolume::new(self.d.path()), self.f.window.folder(), &Budget::default(), CONFIG).unwrap();
        assert_eq!(says(&self.f.window.by_size().unwrap().usage), says(&w), "{what}");
    }
}

#[test]
fn carry_copy_and_back() {
    let mut p = Person::new();
    let was = p.all();
    // Two things into `Box`: a file and a folder.
    p.go("Trip");
    p.keys("Ctrl+Down space");
    assert_eq!(p.keys("Ctrl+c"), "2 things are to be copied. Ctrl+V in any folder copies.");
    p.go("Box");
    p.keys("Return");
    assert_eq!(p.keys("Ctrl+v"), "2 things are copied to \u{201c}Box\u{201d}. Ctrl+Z takes that back.");
    assert_eq!((p.names("Box"), p.chosen()), (vec!["Trip".to_string(), "a.txt".into()], vec!["Trip".to_string(), "a.txt".into()]));
    assert!(p.read("Box/Trip/deep/d.txt") == p.read("Trip/deep/d.txt") && p.read("a.txt") == p.read("Box/a.txt"));
    // Again, for it is still held: both names are taken now, one question.
    p.keys("Ctrl+v");
    assert_eq!(p.f.window.asks().unwrap().words, "2 of these 2 things have a name that is taken here.");
    assert_eq!(p.keys("Return"), "2 things are copied to \u{201c}Box\u{201d}. Ctrl+Z takes that back.");
    assert_eq!(p.names("Box"), ["Trip", "Trip 2", "a 2.txt", "a.txt"]);
    // Back, lot by lot, to the Trash; the held things stay held.
    assert_eq!(p.keys("Ctrl+z"), "The 2 copies are in the Trash.");
    assert_eq!(p.keys("Ctrl+z"), "The 2 copies are in the Trash.");
    assert_eq!((p.all(), p.keys("Ctrl+z").as_str()), (was, trash::NOTHING));
    assert_eq!(p.names(".Trash").len(), 5);
}

#[test]
fn carry_move_and_back() {
    let mut p = Person::new();
    let was = p.all();
    let inode = |p: &Person, f: &str| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(p.at(f)).unwrap());
    let is = inode(&p, "Trip/deep/d.txt");
    p.go("Trip");
    assert_eq!(p.keys("Ctrl+x"), "\u{201c}Trip\u{201d} is to be moved. Ctrl+V in another folder moves.");
    assert_eq!(p.keys("Ctrl+v"), carry::HERE_ALREADY);
    p.keys("Return");
    assert_eq!(p.keys("Ctrl+v"), "\u{201c}Trip\u{201d} cannot go into itself.");
    p.keys("Home Return");
    assert_eq!((p.f.window.folder().to_string().as_str(), p.keys("Ctrl+v").as_str()), ("Trip/deep", "\u{201c}Trip\u{201d} cannot go into itself."));
    p.keys("BackSpace BackSpace");
    p.go("Box");
    p.keys("Return");
    assert_eq!(p.keys("Shift+Insert"), "\u{201c}Trip\u{201d} is moved to \u{201c}Box\u{201d}. Ctrl+Z takes that back.");
    assert_eq!((p.names("Box/Trip/deep"), p.names("").contains(&"Trip".into()), inode(&p, "Box/Trip/deep/d.txt")), (vec!["d.txt".to_string()], false, is));
    // What was cut is where it is: nothing is held any more.
    assert_eq!(p.keys("Ctrl+v"), carry::HOLDS_NOTHING);
    // Back, from inside it.
    p.keys("Home Return");
    assert_eq!(p.keys("Ctrl+z"), "\u{201c}Trip\u{201d} is back where it was.");
    assert_eq!((p.all(), p.f.window.folder()), (was, "Trip"));
    assert_eq!(inode(&p, "Trip/deep/d.txt"), is);
}

/// Names that are taken: one question, three answers; nothing is ever gone over.
#[test]
fn carry_one_question_for_the_lot() {
    let mut p = Person::new();
    p.go("a.txt");
    p.keys("Shift+Down Ctrl+c");
    p.go("Trip");
    p.keys("Return");
    let was = p.all();
    p.keys("Ctrl+v");
    assert_eq!(p.f.window.asks().unwrap().words, "1 of these 2 things has a name that is taken here.");
    // Nothing else is heard, and Escape does nothing at all.
    p.keys("Delete t F2 Ctrl+v ?");
    assert!(p.f.window.asks().is_some());
    assert_eq!((p.keys("Escape").as_str(), p.all() == was), (carry::NOTHING_DONE, true));
    // Skip: the other one goes.
    p.keys("Ctrl+v Right");
    assert_eq!(p.keys("Return"), "\u{201c}b.txt\u{201d} is copied to \u{201c}Trip\u{201d}. Ctrl+Z takes that back.");
    assert!(p.names("Trip") == ["a.txt", "b.txt", "c.txt", "deep"] && p.read("Trip/a.txt").starts_with("Trip/a.txt"));
    p.keys("Ctrl+z");
    // Both, by a click on it.
    p.keys("Ctrl+v");
    let (keep, _) = usage_core::place::answers(400);
    p.f.on(&SMessage::BrowserButton { down: true, x: keep.x as f64 + 5.0, y: keep.y as f64 + 5.0, mods: 0, surface: 0 });
    p.until("copied", |f| !f.window.busy());
    assert_eq!(p.names("Trip"), ["a 2.txt", "a.txt", "b.txt", "c.txt", "deep"]);
    assert!(p.read("Trip/a.txt").starts_with("Trip/a.txt") && p.read("Trip/a 2.txt").starts_with("a.txt"));
    // Into its own folder: the next number without a question.
    p.go("a 2.txt");
    p.keys("Ctrl+c");
    assert_eq!((p.keys("Ctrl+v").as_str(), p.f.window.asks()), ("\u{201c}a 2 2.txt\u{201d} is copied to \u{201c}Trip\u{201d}. Ctrl+Z takes that back.", None));
}

/// Undo leaves alone what is something else now, and says what it did and what not.
#[test]
fn carry_back_in_part() {
    let mut p = Person::new();
    p.go("a.txt");
    p.keys("Shift+Down Ctrl+x");
    p.go("Box");
    p.keys("Return Ctrl+v");
    assert_eq!(p.names("Box"), ["a.txt", "b.txt"]);
    std::fs::write(p.at("a.txt"), "theirs").unwrap(); // its old place is taken
    let said = p.keys("Ctrl+z");
    assert_eq!(said, "\u{201c}b.txt\u{201d} is back where it was. \u{201c}a.txt\u{201d} did not go: something else has this name here.");
    assert_eq!((p.read("a.txt").as_str(), p.names("Box")), ("theirs", vec!["a.txt".to_string()]));
    // Copies: one is another file by now, one is as it was.
    p.keys("BackSpace");
    p.go("Trip");
    p.keys("Return End Shift+Up Ctrl+c BackSpace");
    p.go("Box");
    p.keys("Return Ctrl+v Return");
    assert_eq!(p.names("Box"), ["a 2.txt", "a.txt", "c.txt"]);
    std::fs::write(p.at("Box/c.txt.new"), "theirs").unwrap();
    std::fs::rename(p.at("Box/c.txt.new"), p.at("Box/c.txt")).unwrap();
    let said = p.keys("Ctrl+z");
    assert_eq!((said.as_str(), p.read("Box/c.txt").as_str()), ("The copy is in the Trash. 1 copy is left alone: something else has its place now, or nothing.", "theirs"));
}

/// By size: into the folder shown there, and the tree says what a walk says, after a copy, a move, and each taken back; no walk.
#[test]
fn carry_by_size() {
    let mut p = Person::new();
    p.keys("Down u");
    p.until("by size", |f| f.window.by_size().is_some());
    let walks = p.f.walks();
    let to = |p: &mut Person, name: &str| {
        p.keys("Home");
        for _ in 0..12 {
            if p.f.window.by_size().unwrap().selected.iter().eq([name]) {
                return;
            }
            p.keys("Down");
        }
        panic!("no {name}");
    };
    to(&mut p, "b.txt");
    p.keys("Ctrl+c");
    to(&mut p, "Trip");
    assert_eq!(p.keys("Return Ctrl+v"), "\u{201c}b.txt\u{201d} is copied to \u{201c}Trip\u{201d}. Ctrl+Z takes that back.");
    assert!(p.f.window.by_size().unwrap().selected.iter().eq(["Trip/b.txt"]));
    p.as_walked("a copy");
    p.keys("Ctrl+z");
    p.as_walked("and back");
    to(&mut p, "Trip/deep");
    p.keys("Ctrl+x BackSpace Ctrl+v");
    assert!(p.at("deep/d.txt").exists() && !p.at("Trip/deep").exists());
    p.as_walked("a move");
    p.keys("Ctrl+z");
    p.as_walked("and back");
    // A folder copied beside itself: counted by the thread that copied it.
    to(&mut p, "Trip");
    p.keys("Ctrl+c Ctrl+v");
    assert_eq!(p.names("Trip 2"), ["a.txt", "c.txt", "deep"]);
    p.as_walked("a folder beside itself");
    assert_eq!(p.f.walks(), walks, "nothing was walked");
}

/// It goes on by itself; Escape stops it; what is still being written is on no list; the window can be closed in the middle.
#[test]
fn carry_the_window_goes_on() {
    let mut p = Person::new();
    let d = p.at("Many");
    std::fs::create_dir(&d).unwrap();
    (0..3000).for_each(|i| std::fs::write(d.join(format!("f{i}")), vec![b'x'; 3000]).unwrap());
    p.f = Person::open(p.d.path());
    p.go("Many");
    p.keys("Ctrl+c");
    p.go("Box");
    p.keys("Return");
    let mut stopped = false;
    for _ in 0..20 {
        p.f.on(&SMessage::BrowserKey("Shift+Insert".into()));
        assert!(p.f.window.busy() && p.f.waits());
        p.f.frame();
        let halves = p.names("Box").iter().any(|n| n.starts_with(carry::HALF));
        assert!(p.f.window.list().rows().iter().all(|r| !r.name.starts_with(carry::HALF)), "{halves}");
        p.f.on(&SMessage::BrowserKey("Ctrl+z".into()));
        assert_eq!(p.f.window.note(), Some(carry::STILL));
        p.f.on(&SMessage::BrowserKey("Escape".into()));
        assert!(!p.f.window.busy() || p.f.window.note() == Some(carry::STOPPING));
        let said = p.keys("Escape");
        if said.starts_with("Stopped") {
            assert_eq!((said.as_str(), p.names("Box").len()), ("Stopped: 1 thing not begun or not whole, and nothing of it left behind.", 0));
            stopped = true;
            break;
        }
        p.keys("Ctrl+z");
    }
    assert!(stopped, "it was always faster than a person");
    // Closed in the middle: nothing half is left.
    p.f.on(&SMessage::BrowserKey("Shift+Insert".into()));
    p.f.frame();
    p.f = Person::open(p.d.path());
    assert!(p.names("Box").iter().all(|n| !n.starts_with(carry::HALF)), "{:?}", p.names("Box"));
}

/// The clipboard has the paths as text, for any program; and by its text the window knows whether what it holds is still meant.
#[test]
fn carry_and_the_clipboard() {
    let mut p = Person::new();
    let whole = |p: &Person, n: &str| p.at(n).to_str().unwrap().to_string();
    p.go("a.txt");
    p.keys("Shift+Down Ctrl+c");
    assert_eq!(p.clip, format!("{}\n{}", whole(&p, "a.txt"), whole(&p, "b.txt")));
    p.go("Box");
    p.keys("Return");
    // The same text: the files.
    assert!(p.keys("Ctrl+v").starts_with("2 things are copied"));
    // Another: no files, the words, and nothing is held any more.
    for other in ["something else", "", &format!("{}\n", p.clip)] {
        p.keys("BackSpace");
        p.go("a.txt");
        p.keys("Ctrl+x");
        p.go("Box");
        p.keys("Return");
        let was = p.all();
        p.clip = other.into();
        assert_eq!((p.keys("Ctrl+v").as_str(), p.all() == was), ("The clipboard no longer holds these files.", true), "{other:?}");
        assert_eq!((p.keys("Ctrl+v").as_str(), p.f.window.held()), (carry::HOLDS_NOTHING, None));
    }
    // Shift+Insert asks no clipboard. Nothing chosen: the clipboard keeps what it has.
    p.keys("BackSpace");
    p.go("b.txt");
    p.keys("Ctrl+c");
    p.clip = "kept".into();
    p.keys("Escape Ctrl+c");
    assert_eq!((p.clip.as_str(), p.f.window.note()), ("kept", Some(usage_core::words::NOTHING_CHOSEN)));
    p.go("Box");
    assert!(p.keys("Return Shift+Insert").starts_with("\u{201c}b") || p.f.window.asks().is_some());
}

/// Nothing out of the Trash's folder and nothing into it; a window without hands copies nothing.
#[test]
fn carry_not_the_trash_and_not_without_hands() {
    let mut p = Person::new();
    p.go("b.txt");
    p.keys("Ctrl+c Delete");
    p.go(".Trash");
    assert_eq!(p.keys("Ctrl+x"), carry::FROM_TRASH);
    p.keys("Return End");
    assert_eq!((p.f.window.folder().to_string().as_str(), p.keys("Ctrl+c").as_str(), p.keys("Ctrl+v").as_str()), (".Trash", carry::FROM_TRASH, carry::INTO_TRASH));
    // What was held is in the Trash now, so it is not where it was.
    p.keys("BackSpace");
    assert_eq!(p.keys("Ctrl+v"), "\u{201c}b.txt\u{201d} did not go: it is no longer there.");
    let mut f = FinderFace::open(p.d.path().to_path_buf(), CONFIG, 900, 400).unwrap();
    f.on(&SMessage::BrowserKey("End".into()));
    f.on(&SMessage::BrowserCopy);
    f.on(&SMessage::BrowserKey("Shift+Insert".into()));
    assert_eq!(f.window.note(), Some("Nothing was copied or moved: this window changes nothing."));
}

/// A move to another disk: a copy there, the original in the Trash of its own, both taken back by one Ctrl+Z. It wants the right to mount.
#[test]
fn carry_to_another_disk_and_back() {
    let mut p = Person::new();
    let at = p.at("Box");
    let mounted = std::process::Command::new("mount").args(["-t", "tmpfs", "-o", "size=8m", "tmpfs"]).arg(&at).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
    if !mounted {
        test_fetch::skipped("nothing can be mounted here, so nothing was tested");
        return;
    }
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        p.f = Person::open(p.d.path());
        let was = p.all();
        p.go("Trip");
        p.keys("Ctrl+x");
        p.go("Box");
        p.keys("Return");
        let said = p.keys("Ctrl+v");
        assert!(said.starts_with("\u{201c}Trip\u{201d} is moved to \u{201c}Box\u{201d}. The original is in the Trash of the other disk: ") && said.ends_with(" are free there once that is emptied."), "{said}");
        assert_eq!((p.names("Box/Trip"), p.names(".Trash"), p.at("Trip").exists()), (vec!["a.txt".to_string(), "c.txt".into(), "deep".into()], vec![".index".to_string(), "Trip".into()], false));
        let said = p.keys("Ctrl+z");
        assert_eq!(said, "The copy is in the Trash. \u{201c}Trip\u{201d} is back.");
        assert_eq!((p.all(), p.names("Box"), p.names(".Trash")), (was, vec![".Trash".to_string()], vec![".index".to_string()]));
    }));
    p.f = Person::open(&std::env::temp_dir()); // lets go of the disk
    assert!(std::process::Command::new("umount").arg(&at).status().unwrap().success());
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}
