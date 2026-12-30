// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD-WINDOW (LEDGER SR1829; Peter, R140: "should integrate with the file browser and be fully interactive"): the
//! one window over the browser's list and the by-size view, over a volume in memory: both ways and back by the pointer and
//! by the keys, the selection kept; one walk; a card that opens on what is rested on and does not stay for ever; and
//! nothing that would change a file.

use matrix_core::{Kind, Volume};
use usage_core::browse::{self, CELL, DWELL_MS, Known, Mode, ROW_H, Row, View};
use usage_core::card::{Ask, Preview, Previews};
use usage_core::face::{Effect, Input, Key, Mods};
use usage_core::held::{Costs, Facts, Held, MemHeld};
use usage_core::model::{Budget, Config, Count, Usage, build};
use usage_core::trash::{self, Taken};
use usage_core::window::{BAR_H, Files, Found, LINGER_MS, NotFound, Opened, TWICE_MS, Window, mark};
use usage_core::words;

const NOW: u64 = 1_790_000_000;
const CFG: Config = Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false };
const NO: Mods = Mods { shift: false, cmd: false };

struct Disk {
    vol: std::cell::RefCell<MemHeld>,
    folder: String,
    /// The walk's answer, held back while `slow`.
    model: Option<Usage>,
    count: Count,
    slow: bool,
    walks: usize,
    gone: Vec<String>,
    refused: Vec<Effect>,
    news: Option<usage_core::fresh::Changed>,
    opened: Vec<String>,
    heard: Option<Option<String>>,
    bin: Option<Bin>,
    /// Entries looked at, one by one.
    looks: std::cell::Cell<usize>,
    /// Folders listed for the window.
    lists: usize,
    /// What it was told of being seen.
    seen: Vec<bool>,
}

/// A Trash that writes down what it is asked; `no`: what it refuses.
#[derive(Default)]
struct Bin {
    said: Vec<String>,
    no: Vec<&'static str>,
    /// What it took and has not put back is out of the listing.
    away: Option<Vec<String>>,
}
impl trash::Bin for Bin {
    fn take(&mut self, path: &str) -> Result<Taken, String> {
        self.said.push(format!("take {path}"));
        if let Some(a) = &mut self.away {
            a.push(path.into());
        }
        if self.no.contains(&path) { Err("not this one".into()) } else { Ok(Taken { path: path.into(), home: "/home".into(), name: words::name_of(path).into(), ..Taken::default() }) }
    }
    fn put_back(&mut self, t: &Taken) -> Result<(), String> {
        self.said.push(format!("back {}", t.path));
        if let Some(a) = &mut self.away {
            a.retain(|p| *p != t.path);
        }
        if self.no.contains(&t.path.as_str()) { Err("not this one".into()) } else { Ok(()) }
    }
}

impl Disk {
    fn new() -> Disk {
        let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
        for i in 0..40u64 {
            m.counted(&format!("/Trip/day{}/p{i:02}.jpg", i % 2), 100 + i, (100 + i) * 512, NOW - 86_400 * i);
        }
        m.counted("/Trip/big film.mp4", 9_000, 4_600_000, NOW - 86_400);
        m.counted("/Letters/one.txt", 8, 3_000, NOW);
        m.counted("/plan.pdf", 700, 350_000, NOW - 86_400 * 3);
        let count = Count::new(m.costs, CFG);
        Disk { vol: m.into(), folder: "/".into(), model: None, count, slow: false, walks: 0, gone: vec![], refused: vec![], news: None, opened: vec![], heard: None, bin: None, looks: 0.into(), lists: 0, seen: vec![] }
    }
    fn shown(&mut self, folder: &str) {
        if self.folder != folder {
            (self.folder, self.model, self.count.stopped) = (folder.to_string(), None, false);
        }
    }
}

impl usage_core::fresh::Changes for Disk {
    fn since(&mut self, _: &[&str]) -> Option<usage_core::fresh::Changed> {
        self.news.take()
    }
    fn looking(&mut self, seen: bool) {
        self.seen.push(seen);
    }
}

impl Files for Disk {
    fn list(&mut self, folder: &str) -> Result<Vec<Row>, String> {
        self.lists += 1;
        let mut v = self.vol.borrow_mut().list(folder).map_err(|_| String::from("not a folder"))?;
        v.sort_by_key(|e| (e.kind != Kind::Dir, e.name.clone()));
        self.shown(folder);
        if let Some(away) = self.bin.as_ref().and_then(|b| b.away.as_ref()) {
            v.retain(|e| !away.contains(&matrix_core::join(folder, &e.name)));
        }
        Ok(v.into_iter().map(|e| Row { path: matrix_core::join(folder, &e.name), name: e.name, kind: e.kind, depth: 0 }).collect())
    }
    fn reveal(&mut self, path: &str, mode: Mode, view: View) -> Result<Found, NotFound> {
        if self.gone.iter().any(|g| g == path) {
            return Err(NotFound { words: words::gone(words::name_of(path)), gone: true });
        }
        let folder = match path.rsplit_once('/') {
            Some(("", _)) | None => "/",
            Some((f, _)) => f,
        };
        let rows = self.list(folder).map_err(|words| NotFound { words, gone: false })?;
        let at = browse::reveal(&rows, path, mode, view).unwrap();
        Ok(Found { folder: folder.into(), rows, at })
    }
    fn walk(&mut self, wanted: bool) {
        if wanted && !self.slow && self.model.is_none() && !self.count.stopped {
            self.walks += 1;
            self.model = build(&mut *self.vol.borrow_mut(), &self.folder, &Budget::default(), CFG).ok();
        }
    }
    fn known(&self) -> Known<'_> {
        self.model.as_ref().map_or(Known::SoFar(&self.count), Known::Whole)
    }
    fn mend(&mut self, f: &mut dyn FnMut(&mut Usage) -> bool) {
        if self.model.as_mut().is_some_and(|u| !f(u)) {
            self.model = None;
        }
    }
    fn facts(&self, path: &str) -> Option<Facts> {
        self.looks.set(self.looks.get() + 1);
        self.vol.borrow_mut().facts(path)
    }
    fn open(&mut self, path: &str) -> Opened {
        self.opened.push(path.into());
        if path.ends_with("way") { Opened::Folder("/Trip/day1".into()) } else { Opened::Says(format!("asked for {path}")) }
    }
    fn heard(&mut self) -> Option<Option<String>> {
        self.heard.take()
    }
    fn bin(&mut self) -> Option<&mut dyn trash::Bin> {
        self.bin.as_mut().map(|b| b as _)
    }
    fn refused(&mut self, what: &Effect) -> String {
        self.refused.push(what.clone());
        "Nothing was removed.".into()
    }
}

struct Pictures(usize);
impl Previews for Pictures {
    fn preview(&mut self, _: &Ask) -> Preview {
        self.0 += 1;
        Preview::None
    }
}

struct Rig {
    w: Window,
    d: Disk,
    t: u64,
}

impl Rig {
    fn new() -> Rig {
        let mut d = Disk::new();
        let w = Window::open(&mut d, "/", 900, 600).unwrap();
        Rig { w, d, t: 1_000 }
    }
    fn after(&mut self, ms: u64) {
        self.t += ms;
        self.w.input(Input::Tick { ms: self.t }, &mut self.d);
        self.w.frame(&mut self.d, &mut Pictures(0));
    }
    fn on(&mut self, ev: Input) -> bool {
        self.w.input(Input::Tick { ms: self.t }, &mut self.d);
        let r = self.w.input(ev, &mut self.d);
        self.w.frame(&mut self.d, &mut Pictures(0));
        r
    }
    fn key(&mut self, k: Key) {
        self.on(Input::Key(k, NO));
    }
    /// Where row `name` of the list is, in the window.
    fn row(&self, name: &str) -> (i32, i32) {
        let i = self.w.list().rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"));
        let r = self.w.list().row_rect(i);
        (r.x + 60, r.y + ROW_H / 2 + BAR_H)
    }
    fn press(&mut self, (x, y): (i32, i32)) {
        self.on(Input::Press { x, y, clicks: 1, mods: NO });
        self.on(Input::Release { x, y });
    }
    fn chosen(&self) -> Option<&str> {
        self.w.list().selected().map(|i| self.w.list().rows()[i].name.as_str())
    }
}

#[test]
fn window_there_and_back_by_the_keys() {
    let mut r = Rig::new();
    let names: Vec<&str> = r.w.list().rows().iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Letters", "Trip", "plan.pdf"]);
    r.key(Key::Down);
    r.key(Key::Down);
    assert_eq!(r.chosen(), Some("Trip"));
    r.key(Key::Enter);
    assert_eq!((r.w.folder(), r.w.list().rows().len()), ("/Trip", 3));
    // By size: the folder's one walk, and the view of it.
    r.key(Key::Char('u'));
    r.after(16);
    let f = r.w.by_size().expect("by size");
    assert_eq!((f.usage.nodes[f.usage.root].path.as_str(), f.rows()[0].label.as_str()), ("/Trip", "big film.mp4"));
    assert_eq!(r.d.walks, 2, "one walk for each folder a row was rested on in");
    // Down to the second row, into it, its first picture: `r` shows it in the list, selected.
    r.key(Key::Down);
    r.key(Key::Down);
    let folder = r.w.by_size().unwrap().selected.iter().next().unwrap().clone();
    r.key(Key::Enter);
    r.key(Key::Down);
    let path = r.w.by_size().unwrap().selected.iter().next().unwrap().clone();
    assert!(path.starts_with(&format!("{folder}/p")), "{path}");
    r.key(Key::Char('r'));
    assert!(r.w.by_size().is_none());
    assert_eq!((r.w.folder(), r.chosen()), (folder.as_str(), path.rsplit('/').next()));
    r.after(DWELL_MS);
    assert_eq!(r.w.list().card().map(|c| c.content.path.as_deref()), Some(Some(path.as_str())), "its card opens by itself, as any row's");
    // And back: the by-size view as it was left, one level down, the same thing selected, nothing counted again for it.
    let walks = r.d.walks;
    r.key(Key::Char('u'));
    let f = r.w.by_size().expect("back");
    assert_eq!((f.stack.len(), f.selected.iter().next()), (2, Some(&path)));
    assert_eq!(r.d.walks, walks);
    // Esc goes out of the level, then back to the list as it was.
    r.key(Key::Esc);
    assert_eq!(r.w.by_size().map(|f| f.stack.len()), Some(1));
    r.key(Key::Esc);
    assert_eq!((r.w.by_size().is_some(), r.w.folder(), r.chosen()), (false, folder.as_str(), path.rsplit('/').next()));
    // Up, and up: each time the folder come from is the selected one; at the top it stays.
    r.key(Key::Back);
    assert_eq!((r.w.folder(), r.chosen()), ("/Trip", folder.rsplit('/').next()));
    r.key(Key::Back);
    assert_eq!((r.w.folder(), r.chosen()), ("/", Some("Trip")));
    r.key(Key::Back);
    assert_eq!(r.w.folder(), "/");
    // The view of another folder is not what `u` shows now.
    r.key(Key::Char('u'));
    r.after(16);
    let u = &r.w.by_size().unwrap().usage;
    assert_eq!(u.nodes[u.root].path, "/");
    // Nor when a folder was gone into from the list that view was left for.
    r.key(Key::Char('u'));
    r.key(Key::Enter);
    r.key(Key::Char('u'));
    r.after(16);
    let u = &r.w.by_size().unwrap().usage;
    assert_eq!(u.nodes[u.root].path, "/Trip");
}

#[test]
fn window_there_and_back_by_the_pointer() {
    let mut r = Rig::new();
    let at = r.row("Trip");
    // A click selects; two slow ones do no more; a double click goes in.
    r.press(at);
    assert_eq!((r.chosen(), r.w.folder()), (Some("Trip"), "/"));
    r.after(TWICE_MS + 1);
    r.press(at);
    assert_eq!(r.w.folder(), "/");
    r.after(50);
    r.press(at);
    assert_eq!(r.w.folder(), "/Trip");
    // Rest on a row: its card, whole in the window; the folder's sizes were walked once for it.
    let film = r.row("big film.mp4");
    r.on(Input::Move { x: film.0, y: film.1 });
    r.after(DWELL_MS);
    let c = r.w.list().card().expect("a card").clone();
    assert_eq!((c.content.title.as_str(), r.d.walks), ("big film.mp4", 1));
    assert!(c.rect.x >= 0 && c.rect.y + BAR_H >= 0 && c.rect.x + c.rect.w <= 900 && c.rect.y + BAR_H + c.rect.h <= 600, "{:?}", c.rect);
    assert!((c.rect.x - film.0).abs() < 40 && c.rect.y >= film.1 - BAR_H, "by the pointer, under the row: {:?}", c.rect);
    let with = r.w.paint(None);
    r.on(Input::Move { x: film.0, y: 590 });
    assert!(r.w.list().card().is_none() && r.w.paint(None) != with, "off the rows it goes at once, and it was in the picture");
    // By size from the same walk; its card; and the item in the list by `r` over the card.
    r.key(Key::Char('u'));
    r.after(16);
    assert_eq!((r.w.by_size().is_some(), r.d.walks), (true, 1), "no second walk");
    let p = r.w.by_size().unwrap().pane_rect();
    r.on(Input::Move { x: p.x + 20, y: p.y + 9 });
    r.after(DWELL_MS);
    let theirs = r.w.by_size().unwrap().card.as_ref().expect("the by-size view's card").content.clone();
    assert_eq!(theirs, c.content, "the same card in both");
    r.key(Key::Char('r'));
    assert_eq!((r.w.by_size().is_some(), r.w.folder(), r.chosen()), (false, "/Trip", Some("big film.mp4")));
    // The top bar: out of here.
    r.press((300, 5));
    assert_eq!((r.w.folder(), r.chosen()), ("/", Some("Trip")));
    // A file is opened by whoever the disk asks, and it says so; the words go with the next thing done.
    let plan = r.row("plan.pdf");
    r.press(plan);
    r.press(plan);
    assert_eq!((r.w.folder(), r.w.note(), r.d.opened.as_slice()), ("/", Some("asked for /plan.pdf"), &["/plan.pdf".to_string()][..]));
    r.key(Key::Up);
    assert_eq!(r.w.note(), None);
}

#[test]
fn window_a_card_does_not_stay_for_ever() {
    let mut r = Rig::new();
    let plan = r.row("plan.pdf");
    r.on(Input::Move { x: plan.0, y: plan.1 });
    assert!(r.w.waits());
    r.after(DWELL_MS);
    assert!(r.w.carded() && r.w.waits());
    r.after(LINGER_MS - 10);
    assert!(r.w.carded());
    r.after(10);
    assert!(!r.w.carded(), "its time ran out");
    r.after(DWELL_MS * 4);
    assert!(!r.w.carded() && !r.w.waits(), "it does not come back by itself, and nothing goes on");
    // The least movement brings it back, on the same row.
    r.on(Input::Move { x: plan.0 + 1, y: plan.1 });
    r.after(DWELL_MS);
    assert!(r.w.carded());
    r.w.left();
    assert!(!r.w.carded(), "a surface that can tell closes it at once");
    // One the keys opened goes too, and what was selected stays selected.
    r.key(Key::Down);
    r.after(DWELL_MS);
    assert!(r.w.carded());
    r.after(LINGER_MS);
    assert!(!r.w.carded() && r.chosen().is_some());
    // In the by-size view as well.
    r.key(Key::Char('u'));
    r.after(16);
    for by_key in [false, true] {
        if by_key {
            r.key(Key::Down);
            r.key(Key::Char('i'));
        } else {
            let p = r.w.by_size().unwrap().pane_rect();
            r.on(Input::Move { x: p.x + 20, y: p.y + 9 });
        }
        r.after(DWELL_MS);
        assert!(r.w.carded(), "{by_key}");
        r.after(LINGER_MS);
        assert!(!r.w.carded(), "{by_key}");
    }
    // While a folder is still being counted its card has news, and stays.
    let mut r = Rig::new();
    r.d.slow = true;
    let trip = r.row("Trip");
    r.on(Input::Move { x: trip.0, y: trip.1 });
    r.after(DWELL_MS);
    for n in 1..20 {
        r.d.count.note("/Trip", &usage_core::model::Tally { items: n, blocks: n, ..Default::default() });
        r.after(LINGER_MS / 2);
        assert!(r.w.carded(), "{n}");
    }
}

/// SURFACE-LEAVE (LEDGER SR1836): the card goes with the pointer or the keyboard, in every view, whatever opened it; one can be had
/// in a window without the keyboard; the volume is told whether anybody can see, and nothing else.
#[test]
fn surfaceleave_the_card_goes_with_the_person() {
    let mut r = Rig::new();
    let mut told = vec![];
    for view in ["list", "grid", "by size"] {
        match view {
            "grid" => r.key(Key::Char('g')),
            "by size" => r.key(Key::Char('u')),
            _ => {}
        }
        r.after(DWELL_MS * 4);
        for by_key in [false, true] {
            for (seen, focused, pointer) in [(true, true, false), (true, false, true), (false, false, false)] {
                let p = r.w.by_size().map(|f| f.pane_rect());
                if by_key {
                    r.key(Key::Down);
                    if p.is_some() {
                        r.key(Key::Char('i'));
                    }
                } else {
                    let (x, y) = p.map_or((40, BAR_H + 13), |p| (p.x + 20, p.y + 9));
                    r.on(Input::Move { x, y });
                }
                r.after(DWELL_MS);
                assert!(r.w.carded(), "{view} {by_key}");
                assert!(!r.w.person(true, true, true, &mut r.d) && r.w.carded(), "it stays with the person");
                assert!(r.w.person(seen, focused, pointer, &mut r.d) && !r.w.carded(), "{view} {by_key}");
                assert!(!r.w.person(seen, focused, pointer, &mut r.d));
                r.after(DWELL_MS * 4);
                assert!(!r.w.carded() && !r.w.waits(), "nor does it come back by itself");
                told.extend([true, seen, seen]);
            }
        }
        assert_eq!(r.d.seen, told);
    }
    // Beside the window that has the keyboard: the pointer comes, rests, and has its card.
    let mut r = Rig::new();
    assert!(!r.w.person(true, false, true, &mut r.d));
    let plan = r.row("plan.pdf");
    r.on(Input::Move { x: plan.0, y: plan.1 });
    r.after(DWELL_MS);
    assert!(r.w.carded());
}

#[test]
fn window_says_what_it_waits_for_and_what_it_will_not_do() {
    let mut r = Rig::new();
    r.d.slow = true;
    r.key(Key::Char('u'));
    r.after(16);
    assert_eq!((r.w.by_size().is_some(), r.w.note()), (false, Some(words::BY_SIZE_SOON)));
    assert!(r.w.waits());
    r.d.slow = false;
    r.after(16);
    assert!(r.w.by_size().is_some() && r.w.note().is_none());
    // Delete asks, and is answered in words; the disk was asked for nothing else.
    r.key(Key::Down);
    r.key(Key::Delete);
    assert_eq!((r.w.note(), r.d.refused.len()), (Some("Nothing was removed."), 1));
    assert!(matches!(&r.d.refused[0], Effect::Trash(p) if p == &["/Trip"]));
    // What is no longer there is said, and the view says it is out of date.
    r.d.gone.push("/Trip".into());
    r.key(Key::Char('r'));
    assert!(r.w.by_size().is_some_and(|f| f.stale.is_some()) && r.w.note().unwrap().contains("no longer there"), "{:?}", r.w.note());
    // Too much to count: no by-size view, and it says so once.
    let mut r = Rig::new();
    (r.d.slow, r.d.count.stopped) = (true, true);
    r.key(Key::Char('u'));
    r.after(16);
    assert_eq!((r.w.by_size().is_some(), r.w.note()), (false, Some(words::STOPPED)));
}

#[test]
fn window_long_lists_scroll_with_the_keys_and_the_wheel() {
    let mut r = Rig::new();
    r.on(Input::Resize { w: 300, h: BAR_H + 4 * ROW_H });
    for k in [Key::Down, Key::Down, Key::Enter, Key::Down, Key::Enter] {
        r.key(k);
    }
    assert_eq!((r.w.folder(), r.w.list().rows().len()), ("/Trip/day0", 20));
    for i in 0..20 {
        r.key(Key::Down);
        let q = r.w.list().row_rect(i);
        assert!(r.w.list().selected() == Some(i) && q.y >= 0 && q.y + q.h <= 4 * ROW_H, "{i} {q:?}");
    }
    assert!(!r.w.scroll(500), "already at the end");
    assert!(r.w.scroll(-10_000) && r.w.list().view().scroll == 0);
    assert!(r.w.wheel(2) && r.w.list().view().scroll == 6 * ROW_H, "three rows a notch");
    assert_eq!(r.w.paint(None).len(), (300 * (BAR_H + 4 * ROW_H) * 4) as usize);
    // A size of nothing is no trouble.
    r.on(Input::Resize { w: 0, h: 0 });
    assert!(r.w.paint(None).is_empty());
}

/// BROWSER-GRID (LEDGER SR1831): the grid by its key and by its mark; it stays through folders and the by-size view; the keys
/// go its ways; a double click goes in as in the list.
#[test]
fn window_as_pictures_and_back() {
    let mut r = Rig::new();
    assert_eq!(r.w.list().mode(), Mode::List);
    let list = r.w.paint(None);
    r.key(Key::Down);
    r.key(Key::Down);
    r.key(Key::Char('g'));
    assert_eq!((r.w.list().mode(), r.chosen()), (Mode::Grid, Some("Trip")));
    assert!(r.w.paint(None) != list);
    // Into a folder and out: still pictures, the folder come from selected.
    let at = |r: &Rig, name: &str| {
        let i = r.w.list().rows().iter().position(|x| x.name == name).unwrap_or_else(|| panic!("no {name}"));
        let q = r.w.list().row_rect(i);
        (q.x + 50, q.y + 40 + BAR_H)
    };
    let trip = at(&r, "Trip");
    r.press(trip);
    r.press(trip);
    assert_eq!((r.w.folder(), r.w.list().mode()), ("/Trip", Mode::Grid));
    r.key(Key::Enter);
    r.key(Key::Right);
    assert_eq!(r.chosen(), Some("day0"), "the first key chooses the first");
    r.key(Key::Enter);
    assert_eq!((r.w.folder(), r.w.list().rows().len()), ("/Trip/day0", 20));
    // 900 px hold 8 cells: right and left by one, down and up by a row, into a shorter last row, never past an end.
    let mut go = |k| {
        r.key(k);
        r.w.list().selected().unwrap()
    };
    let walk = [Key::Left, Key::Left, Key::Right, Key::Down, Key::Down, Key::Down, Key::Up, Key::Up, Key::Up].map(&mut go);
    assert_eq!(walk, [0, 0, 1, 9, 17, 17, 9, 1, 1]);
    let walk = [Key::Right, Key::Right, Key::Right, Key::Right, Key::Down, Key::Down, Key::Right, Key::Left].map(&mut go);
    assert_eq!(walk, [2, 3, 4, 5, 13, 19, 19, 18], "from the last but one row to the end of the last");
    // By size and back; the item it shows is selected among the pictures.
    r.key(Key::Char('u'));
    r.after(16);
    assert!(r.w.by_size().is_some());
    r.key(Key::Down);
    let path = r.w.by_size().unwrap().selected.iter().next().unwrap().clone();
    r.key(Key::Char('r'));
    assert_eq!((r.w.list().mode(), r.chosen()), (Mode::Grid, path.rsplit('/').next()));
    r.key(Key::Back);
    assert_eq!((r.w.folder(), r.w.list().mode(), r.chosen()), ("/Trip", Mode::Grid, Some("day0")));
    // The mark, both ways; the bar beside it still goes out of the folder.
    let m = mark(900);
    r.press((m.x + 5, m.y + 5));
    assert_eq!((r.w.folder(), r.w.list().mode(), r.chosen()), ("/Trip", Mode::List, Some("day0")));
    r.after(TWICE_MS + 1);
    r.press((m.x + 5, m.y + 5));
    assert_eq!((r.w.folder(), r.w.list().mode()), ("/Trip", Mode::Grid));
    r.press((m.x - 1, 5));
    assert_eq!((r.w.folder(), r.w.list().mode()), ("/", Mode::Grid));
    // In the list the keys of the grid's own ways do nothing.
    r.key(Key::Char('g'));
    let was = r.chosen().map(String::from);
    r.key(Key::Right);
    assert_eq!(r.chosen(), was.as_deref());
}

#[test]
fn window_the_bar_says_the_keys_and_the_grid_scrolls_to_what_is_chosen() {
    struct Says(Vec<String>);
    impl usage_core::face::Text for Says {
        fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, _: i32, _: i32, _: [u8; 4], _: (i32, i32)) {
            self.0.push(s.into());
        }
    }
    let mut r = Rig::new();
    let mut bar = |r: &Rig| {
        let mut t = Says(vec![]);
        r.w.paint(Some(&mut t));
        t.0.into_iter().find(|s| s.contains("by size")).unwrap()
    };
    assert_eq!(bar(&r), "/ \u{b7} g: as pictures \u{b7} u: by size \u{b7} ?: keys");
    r.key(Key::Char('g'));
    assert_eq!(bar(&r), "/ \u{b7} g: as a list \u{b7} u: by size \u{b7} ?: keys");
    r.on(Input::Resize { w: 2 * CELL, h: BAR_H + CELL + 30 });
    for k in [Key::Down, Key::Right, Key::Enter, Key::Down, Key::Enter] {
        r.key(k);
    }
    assert_eq!((r.w.folder(), r.w.list().rows().len()), ("/Trip/day0", 20));
    for k in [Key::Down; 12].into_iter().chain([Key::Up; 12]) {
        r.key(k);
        let q = r.w.list().row_rect(r.w.list().selected().unwrap());
        assert!(q.y >= 0 && q.y + q.h <= CELL + 30, "{q:?}");
    }
    assert!(r.w.scroll(100_000) && r.w.list().view().scroll == 10 * CELL - CELL - 30);
}

/// BROWSER-FRESH (LEDGER SR1832): what the volume says changed is taken over in the list, also while it is by size, and that
/// view is not gone back to once it is of a folder that is no longer so.
#[test]
fn window_takes_over_what_changed() {
    let mut r = Rig::new();
    r.key(Key::Down);
    r.key(Key::Down);
    r.key(Key::Char('u'));
    r.after(16);
    r.key(Key::Char('u'));
    let news = |r: &mut Rig, name: &str| {
        let mut rows = r.w.list().rows().to_vec();
        rows.insert(0, Row { path: format!("/{name}"), name: name.into(), kind: Kind::File, depth: 0 });
        r.d.news = Some(usage_core::fresh::Changed { rows: Some(rows), ..Default::default() });
    };
    news(&mut r, "a.txt");
    assert!(r.w.frame(&mut r.d, &mut Pictures(0)), "it is drawn anew");
    assert_eq!((r.w.list().rows().len(), r.chosen()), (4, Some("Trip")));
    let walks = r.d.walks;
    r.d.model = None; // the face counts a folder again that changed
    r.key(Key::Char('u'));
    r.after(16);
    assert_eq!((r.w.by_size().is_some(), r.d.walks), (true, walks + 1), "a new view, of the folder as it is");
    news(&mut r, "b.txt");
    r.after(16);
    assert!(r.w.by_size().is_some(), "the view on the screen is not taken away");
    r.key(Key::Char('u'));
    assert_eq!((r.w.list().rows().len(), r.chosen()), (5, Some("Trip")));
}

/// MATRIX-VIEW-OPEN (LEDGER SR1833): Enter and a double click open, in the list and among the pictures; what is heard later
/// changes the line at the foot; a link to a folder goes there; what is no file is never asked about.
#[test]
fn window_opens_by_asking() {
    let mut r = Rig::new();
    let mut rows = r.w.list().rows().to_vec();
    for (name, kind) in [("a way", Kind::Symlink), ("pipe", Kind::Other)] {
        rows.push(Row { path: format!("/{name}"), name: name.into(), kind, depth: 0 });
    }
    r.d.news = Some(usage_core::fresh::Changed { rows: Some(rows), ..Default::default() });
    r.after(16);
    for grid in [false, true] {
        if grid {
            r.key(Key::Char('g'));
        }
        let i = 2; // plan.pdf
        while r.w.list().selected() != Some(i) {
            r.key(if grid { Key::Right } else { Key::Down });
        }
        r.key(Key::Enter);
        assert_eq!(r.w.note(), Some("asked for /plan.pdf"));
        r.d.heard = Some(Some("it could not".into()));
        assert!(r.w.frame(&mut r.d, &mut Pictures(0)));
        assert_eq!(r.w.note(), Some("it could not"));
        r.d.heard = Some(None);
        r.after(16);
        assert_eq!(r.w.note(), None);
        r.key(Key::Up);
        r.key(Key::Up);
        r.key(Key::Left);
    }
    assert_eq!(r.d.opened, ["/plan.pdf", "/plan.pdf"]);
    r.key(Key::Char('g'));
    let pipe = r.row("pipe");
    r.press(pipe);
    r.press(pipe);
    assert_eq!((r.w.note(), r.d.opened.len()), (Some(words::NEVER_OPENED), 2));
    r.after(TWICE_MS + 1);
    let way = r.row("a way");
    r.press(way);
    r.press(way);
    assert_eq!((r.w.folder(), r.d.opened.len()), ("/Trip/day1", 3));
}

#[test]
fn window_each_kind_has_one_opener_and_its_words() {
    use usage_core::card::{Opener, PreviewKind, kind_of, opener_of};
    for (name, kind, who) in [
        ("a.jpg", Some(PreviewKind::Picture), Some(Opener::Facet)),
        ("a.mp4", Some(PreviewKind::Film), Some(Opener::Stria)),
        ("a.mp3", Some(PreviewKind::Sound), Some(Opener::Stria)),
        ("a.txt", Some(PreviewKind::Text), Some(Opener::Tabula)),
        ("a.pdf", Some(PreviewKind::Page), None),
        ("a.xyzzy", None, None),
    ] {
        assert_eq!((kind_of(name), opener_of(name)), (kind, who), "{name}");
    }
    let says = |o| (words::asked(o, "x"), words::not_running(o), words::would_not(o, "no"));
    assert_eq!(says(Opener::Stria), ("Asked Stria to open \u{201c}x\u{201d}.".into(), "Stria opens films and sounds, but it is not running here.".into(), "Stria could not open it: no".into()));
    assert_eq!(says(Opener::Facet).1, "Facet opens pictures, but it is not running here.");
    assert_eq!(says(Opener::Tabula).1, "Tabula opens texts, but it is not running here.");
}

/// MATRIX-VIEW-TRASH (LEDGER SR1855): Delete asks for exactly what is selected, and undo for what went, the last first, in its order
/// turned round. Without a Trash it is words.
#[test]
fn windowtrash_what_is_asked_and_what_is_said() {
    let mut r = Rig::new();
    r.key(Key::Delete);
    assert!(r.w.note().is_none() && r.d.refused.is_empty(), "nothing is selected");
    r.key(Key::Down);
    r.key(Key::Delete);
    assert_eq!((r.w.note(), r.d.refused.len()), (Some("Nothing was removed."), 1));
    r.d.bin = Some(Bin::default());
    r.key(Key::Undo);
    assert_eq!(r.w.note(), Some(trash::NOTHING));
    let name = r.w.list().rows()[r.w.list().selected().unwrap()].path.clone();
    r.key(Key::Delete);
    r.key(Key::Undo);
    assert_eq!(r.d.bin.as_ref().unwrap().said, [format!("take {name}"), format!("back {name}")]);
    // Refused: words, nothing to undo, and the next key takes the words away.
    r.d.bin.as_mut().unwrap().no = vec!["/Letters"];
    assert_eq!(name, "/Letters");
    r.key(Key::Delete);
    assert_eq!(r.w.note(), Some("\u{201c}Letters\u{201d} stays where it is: not this one."));
    r.key(Key::Undo);
    assert_eq!(r.w.note(), Some(trash::NOTHING));
    // By size, several at once: up to the first that cannot go; one Ctrl+Z for all of them.
    r.d.bin = Some(Bin::default());
    r.key(Key::Char('u'));
    r.after(16);
    let shift = Mods { shift: true, cmd: false };
    r.key(Key::Down);
    r.on(Input::Key(Key::Down, shift));
    r.on(Input::Key(Key::Down, shift));
    r.key(Key::Delete);
    assert_eq!(r.w.note(), Some("3 things are in the Trash. Ctrl+Z puts them back."));
    let took = r.d.bin.as_ref().unwrap().said.clone();
    r.key(Key::Undo);
    assert_eq!(r.w.note(), Some("3 things are back."));
    let back: Vec<String> = took.iter().rev().map(|s| s.replace("take", "back")).collect();
    assert_eq!(r.d.bin.as_ref().unwrap().said[3..], back);
    // No more than so many steps are kept. (In the list, which this Trash leaves as it is: by size what is deleted leaves the view.)
    r.key(Key::Char('u'));
    for _ in 0..trash::UNDO + 3 {
        r.key(Key::Delete);
    }
    r.d.bin.as_mut().unwrap().said.clear();
    (0..trash::UNDO + 3).for_each(|_| r.key(Key::Undo));
    assert_eq!((r.w.note(), r.d.bin.as_ref().unwrap().said.len()), (Some(trash::NOTHING), trash::UNDO));
}

/// Words as bars, as long as the text, cut at their columns and at the picture's edges as the shaped ones are.
struct Bars;
impl usage_core::face::Text for Bars {
    fn text(&mut self, px: &mut [u8], w: u32, h: u32, s: &str, x: i32, baseline: i32, rgba: [u8; 4], clip: (i32, i32)) {
        let s = &s.replacen(words::HELP_KEY, "", 1); // SR1916's words in the bar: they are pinned by keytoggle_the_bar_names_the_sheet
        let end = (x + 6 * s.chars().count() as i32).min(clip.1).min(w as i32);
        for y in (baseline - 9).max(0)..(baseline + 3).min(h as i32) {
            for x in x.max(clip.0).max(0)..end {
                px[((y * w as i32 + x) * 4) as usize..][..4].copy_from_slice(&rgba);
            }
        }
    }
}
/// A picture for everything that shows one, in the box asked for.
struct Stills;
impl Previews for Stills {
    fn preview(&mut self, a: &Ask) -> Preview {
        let (w, h) = (a.max_w, a.max_h * 3 / 4);
        let rgba = (0..w * h).flat_map(|i| [i as u8, (i / w) as u8 * 3, a.path.len() as u8 * 9, 255]).collect();
        Preview::Still { still: usage_core::card::Still { w, h, rgba, of: None }, length_ns: None }
    }
}

/// NEW-WINDOW FRAMES (LEDGER SR1859): the list and the grid are painted straight into the window's picture. The digests are of the
/// pictures the road over a picture of their own made (9f84c34d1): every scroll, with and without a selection, a card and a line at the foot.
#[test]
fn newwindow_the_same_pictures_as_by_the_longer_road() {
    let digest = |mode: Mode, dark: bool| {
        let (mut r, mut sum) = (Rig::new(), 0xcbf2_9ce4_8422_2325u64);
        r.w.dark = dark;
        r.key(Key::Down);
        r.key(Key::Down);
        r.key(Key::Enter);
        r.key(Key::Down);
        r.key(Key::Enter);
        if mode == Mode::Grid {
            r.key(Key::Char('g'));
        }
        for (w, h) in [(900, 600), (333, 170), (90, 60), (300, BAR_H), (300, 5)] {
            r.on(Input::Resize { w, h });
            for step in 0..14 {
                match step {
                    3 => r.key(Key::Down),
                    6 => r.after(2 * DWELL_MS),
                    9 => r.key(Key::Delete), // refused: the line at the foot
                    _ => drop(r.w.scroll([7, 13, -5, 90][step % 4])),
                }
                r.after(browse::SETTLE_MS);
                r.w.frame(&mut r.d, &mut Stills);
                for b in r.w.paint(Some(&mut Bars)) {
                    sum = (sum ^ b as u64).wrapping_mul(0x100_0000_01b3);
                }
            }
        }
        sum
    };
    let all = [digest(Mode::List, false), digest(Mode::List, true), digest(Mode::Grid, false), digest(Mode::Grid, true)];
    assert_eq!(all.map(|d| format!("{d:016x}")), ["b82244e9ab97c7b0", "f1ba0f0fc1b56d79", "52b7bc2d07045c53", "f16e6792ba3eae0a"]);
}

/// MATRIX-TRASH-BYSIZE (LEDGER SR1857): a Delete and its way back look at no more than the places a rename touches, whatever the thing
/// holds, and nothing is walked; both copies of the counted tree follow, so the list's card is right too.
#[test]
fn bysize_a_delete_looks_at_nothing_but_where_it_was() {
    let mut r = Rig::new();
    r.d.bin = Some(Bin { away: Some(vec![]), ..Bin::default() });
    r.key(Key::Char('u'));
    r.after(16);
    let total = |r: &Rig| {
        let u = &r.w.by_size().unwrap().usage;
        (u.nodes[u.root].blocks, u.nodes[u.root].items)
    };
    let (walks, all) = (r.d.walks, total(&r));
    r.key(Key::Down);
    assert_eq!(r.w.by_size().unwrap().selected.iter().next().unwrap(), "/Trip", "41 files and two folders");
    r.d.looks.set(0);
    r.d.lists = 0;
    r.key(Key::Delete);
    // The folder it left; it went to a Trash this window does not show. The folder shown is listed once, for the list; nothing else is
    // listed and nothing walked.
    assert_eq!((r.d.looks.get(), r.d.lists, r.d.walks), (1, 1, walks));
    let trip = 9_000 + (100..140).sum::<u64>();
    assert_eq!(total(&r), (all.0 - trip, all.1 - 44));
    assert!(r.w.by_size().unwrap().stale.is_none() && !r.w.by_size().unwrap().crumbs().contains(words::OUT_OF_DATE));
    assert_eq!(r.w.by_size().unwrap().selected.iter().next().unwrap(), "/plan.pdf", "the one after it");
    let Known::Whole(u) = r.d.known() else { panic!("the list's cards count anew") };
    assert_eq!(u.nodes[u.root].blocks, all.0 - trip);
    r.key(Key::Undo);
    assert_eq!((total(&r), r.d.walks), (all, walks));
    assert_eq!(r.w.by_size().unwrap().selected.iter().next().unwrap(), "/Trip");
    // In the list the same, and the view it came from is there, true, at once.
    r.key(Key::Char('u'));
    r.key(Key::Down);
    let gone = r.w.list().rows()[r.w.list().selected().unwrap()].path.clone();
    r.key(Key::Delete);
    r.key(Key::Char('u'));
    assert!(total(&r).0 < all.0 && r.w.by_size().unwrap().usage.find(&gone).is_none() && r.d.walks == walks);
}

/// KEY-PAGES (LEDGER SR1862): where each key goes, in the list and in the grid, from every place and in windows of every size: always a thing that is
/// there; a page is the screen less one row; what a page goes down it comes up again but for the ends.
#[test]
fn keypages_where_each_key_goes() {
    use browse::step;
    let view = |w, h| View { w, h, scroll: 0 };
    // Ten rows on the screen: nine down. In the grid 4 across and 3 rows: two rows down, in the same column.
    let list = |k, at| step(k, at, 100, Mode::List, view(300, 10 * ROW_H + 5));
    assert_eq!([Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Down].map(|k| list(k, Some(50))), [0, 99, 41, 59, 51].map(Some));
    assert_eq!([Key::Home, Key::End, Key::PageUp, Key::PageDown, Key::Down].map(|k| list(k, None)), [0, 99, 0, 0, 0].map(Some), "nothing chosen yet");
    assert_eq!((list(Key::PageDown, Some(95)), list(Key::PageUp, Some(3)), list(Key::Left, Some(3))), (Some(99), Some(0), None));
    let grid = |k, at| step(k, Some(at), 42, Mode::Grid, view(4 * CELL + 9, 3 * CELL)).unwrap();
    assert_eq!([Key::Home, Key::End, Key::PageUp, Key::PageDown].map(|k| grid(k, 21)), [0, 41, 13, 29]);
    // Into the last row, which has two: the same column, else its last; from it no further; from the first row no higher.
    assert_eq!((grid(Key::PageDown, 33), grid(Key::PageDown, 35), grid(Key::PageDown, 40), grid(Key::PageUp, 2)), (41, 41, 40, 2));
    let keys = [Key::Up, Key::Down, Key::Left, Key::Right, Key::PageUp, Key::PageDown, Key::Home, Key::End];
    for mode in [Mode::List, Mode::Grid] {
        for (w, h) in [(1, 1), (50, 20), (300, 170), (900, 578), (1920, 978)] {
            for n in [0, 1, 2, 7, 300] {
                for at in (0..n).map(Some).chain([None]) {
                    for k in keys {
                        let to = step(k, at, n, mode, view(w, h));
                        assert!(to.is_none_or(|t| t < n) && (n > 0 || to.is_none()), "{mode:?} {w}x{h} {n} {at:?} {k:?}: {to:?}");
                    }
                }
            }
        }
    }
}

/// In the window: what is chosen is whole on the screen after every key, by all four ways of showing things, and the bar names the keys
/// where there is more than the screen holds and room to say so.
#[test]
fn keypages_in_every_view() {
    struct Bar(String);
    impl usage_core::face::Text for Bar {
        fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, _: i32, baseline: i32, _: [u8; 4], _: (i32, i32)) {
            if baseline == 15 && self.0.is_empty() {
                self.0 = s.into();
            }
        }
    }
    let bar = |r: &Rig| {
        let mut t = Bar(String::new());
        r.w.paint(Some(&mut t));
        t.0
    };
    let mut r = Rig::new();
    [Key::Down, Key::Down, Key::Enter, Key::Down, Key::Enter].map(|k| r.key(k));
    let n = r.w.list().rows().len();
    assert!(n == 20 && !bar(&r).contains("Page Down"), "all of it is on the screen: {}", bar(&r));
    r.on(Input::Resize { w: 700, h: BAR_H + 6 * ROW_H });
    assert!(bar(&r).ends_with(words::FAR_KEYS));
    r.on(Input::Resize { w: 300, h: BAR_H + 6 * ROW_H });
    assert!(!bar(&r).contains("Page"), "said whole or not at all: {}", bar(&r));
    let whole = |r: &Rig| {
        let c = r.w.list().selected().unwrap();
        let (q, v) = (r.w.list().row_rect(c), r.w.list().view());
        assert!(q.y >= 0 && q.y + q.h <= v.h, "{q:?} in {v:?}");
        c
    };
    let all = [Key::PageDown, Key::PageDown, Key::PageDown, Key::PageUp, Key::End, Key::PageDown, Key::PageUp, Key::Home];
    assert_eq!(all.map(|k| { r.key(k); whole(&r) }), [0, 5, 10, 5, 19, 19, 14, 0]);
    r.key(Key::Char('g'));
    r.on(Input::Resize { w: 3 * CELL, h: BAR_H + 3 * CELL });
    assert_eq!(all.map(|k| { r.key(k); whole(&r) }), [6, 12, 18, 12, 19, 19, 13, 0]);
    r.key(Key::Char('g'));
    // By size: the pane's rows. `/Trip` has two folders of pictures and a film; one of them, 20.
    r.on(Input::Resize { w: 700, h: 200 });
    r.key(Key::Char('u'));
    r.after(16);
    let at = |r: &Rig| {
        let f = r.w.by_size().unwrap();
        f.rows().iter().position(|q| f.path_of(q.target).is_some_and(|p| f.selected.contains(p))).unwrap()
    };
    // (200 - 42) / 18: eight rows, seven down.
    assert_eq!(all.map(|k| { r.key(k); at(&r) }), [0, 7, 14, 7, 19, 19, 12, 0]);
}
