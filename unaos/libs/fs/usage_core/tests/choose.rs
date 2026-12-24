// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEY-TOGGLE (LEDGER SR1916; Peter, R140: "fully interactive"): what is chosen and where the keys are, by one rule in the list, among the
//! pictures, in the Trash and by size; and the one table of the keys.

use std::collections::BTreeSet;

use matrix_core::{Kind, Volume};
use usage_core::browse::{self, Known, Mode, ROW_H, Row, View};
use usage_core::card::{Ask, Preview, Previews};
use usage_core::carry::{Carrying, Ended, Give, HALF, Went};
use usage_core::choose::outermost;
use usage_core::face::{Effect, Input, Key, Mods, Text};
use usage_core::fresh::{Changed, Changes};
use usage_core::held::{Costs, Facts, Held, MemHeld};
use usage_core::keys::{self, KEYS, On, PARTS, With};
use usage_core::model::{Budget, Config, Count, Usage, build};
use usage_core::trash::{Bin, Taken, Thing};
use usage_core::window::{BAR_H, Files, Found, NotFound, Opened, Window};
use usage_core::words;

const CFG: Config = Config { now: 1_790_000_000, old_days: Some(1), old_min_blocks: 0, whole_volume: false };
const NO: Mods = Mods { shift: false, cmd: false };
const SHIFT: Mods = Mods { shift: true, cmd: false };
const CTRL: Mods = Mods { shift: false, cmd: true };
const BOTH: Mods = Mods { shift: true, cmd: true };

/// Nine files `a` to `i` and a folder `z` with two in it; a Trash that takes them out of the listing.
struct Disk {
    vol: std::cell::RefCell<MemHeld>,
    folder: String,
    model: Option<Usage>,
    count: Count,
    trash: Vec<Thing>,
    /// What cannot go, or come back.
    no: Vec<&'static str>,
    news: Option<Changed>,
    lots: Vec<usize>,
    /// A lot under way, until it has an end.
    job: Option<Option<Ended>>,
}
impl Disk {
    fn new() -> Disk {
        let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
        for (i, n) in ["a", "b", "c", "d", "e", "f", "g", "h", "i"].iter().enumerate() {
            m.counted(&format!("/{n}.txt"), 900 - 50 * i as u64, 1_000, 1_700_000_000);
        }
        m.counted("/z/one", 40, 9, 1_700_000_000);
        m.counted("/z/two", 30, 9, 1_700_000_000);
        m.counted("/z/a.txt", 20, 9, 1_700_000_000); // a name that is there twice
        let count = Count::new(m.costs, CFG);
        Disk { vol: m.into(), folder: "/".into(), model: None, count, trash: vec![], no: vec![], news: None, lots: vec![], job: None }
    }
}
impl Changes for Disk {
    fn since(&mut self, _: &[&str]) -> Option<Changed> {
        self.news.take()
    }
}
impl Files for Disk {
    fn list(&mut self, folder: &str) -> Result<Vec<Row>, String> {
        let mut v = self.vol.borrow_mut().list(folder).map_err(|_| String::from("not a folder"))?;
        v.sort_by_key(|e| (e.kind != Kind::Dir, e.name.clone()));
        if self.folder != folder {
            (self.folder, self.model) = (folder.into(), None);
        }
        v.retain(|e| !self.trash.iter().any(|t| t.taken.path == matrix_core::join(folder, &e.name)));
        Ok(v.into_iter().map(|e| Row { path: matrix_core::join(folder, &e.name), name: e.name, kind: e.kind, depth: 0 }).collect())
    }
    fn reveal(&mut self, path: &str, mode: Mode, view: View) -> Result<Found, NotFound> {
        let folder = path.rsplit_once('/').map_or("/", |p| if p.0.is_empty() { "/" } else { p.0 });
        let rows = self.list(folder).map_err(|words| NotFound { words, gone: false })?;
        let at = browse::reveal(&rows, path, mode, view).ok_or(NotFound { words: "gone".into(), gone: true })?;
        Ok(Found { folder: folder.into(), rows, at })
    }
    fn walk(&mut self, wanted: bool) {
        if wanted && self.model.is_none() {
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
        self.vol.borrow_mut().facts(path)
    }
    fn open(&mut self, path: &str) -> Opened {
        Opened::Says(format!("asked for {path}"))
    }
    fn heard(&mut self) -> Option<Option<String>> {
        None
    }
    fn bin(&mut self) -> Option<&mut dyn Bin> {
        Some(self)
    }
    fn hands(&mut self) -> Option<&mut dyn usage_core::name::Hands> {
        Some(self)
    }
    fn refused(&mut self, _: &Effect) -> String {
        "no".into()
    }
}
impl usage_core::name::Hands for Disk {
    fn carry(&mut self, _: Vec<Give>) -> Result<(), String> {
        self.job = Some(None);
        Ok(())
    }
    fn carried(&mut self) -> Option<Carrying> {
        let e = self.job.as_mut()?.take();
        if e.is_some() {
            self.job = None;
        }
        Some(e.map_or(Carrying::Going { things: 1, of: 3, bytes: 2_000, of_bytes: 9_000 }, Carrying::Ended))
    }
}
impl Bin for Disk {
    fn take(&mut self, path: &str) -> Result<Taken, String> {
        if self.no.contains(&path) {
            return Err("not this one".into());
        }
        let facts = self.facts(path).ok_or("it is no longer there")?;
        let taken = Taken { path: path.into(), home: "/h".into(), name: words::name_of(path).into(), when: 5, ..Taken::default() };
        self.trash.push(Thing { at: format!("/h/.Trash/{}", taken.name), taken: taken.clone(), facts, order: self.trash.len() });
        Ok(taken)
    }
    fn take_all(&mut self, paths: &[String]) -> (Vec<Taken>, Option<String>) {
        self.lots.push(paths.len());
        let mut v = vec![];
        for p in paths {
            match self.take(p) {
                Ok(t) => v.push(t),
                Err(e) => return (v, Some(e)),
            }
        }
        (v, None)
    }
    fn put_back(&mut self, t: &Taken) -> Result<(), String> {
        if self.no.contains(&t.path.as_str()) {
            return Err("not this one".into());
        }
        self.trash.retain(|x| x.taken.name != t.name);
        Ok(())
    }
    fn things(&mut self) -> Result<Vec<Thing>, String> {
        Ok(self.trash.clone())
    }
}

struct Pictures;
impl Previews for Pictures {
    fn preview(&mut self, _: &Ask) -> Preview {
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
        Rig { w: Window::open(&mut d, "/", 900, 600).unwrap(), d, t: 1_000 }
    }
    fn after(&mut self, ms: u64) {
        self.t += ms;
        self.w.input(Input::Tick { ms: self.t }, &mut self.d);
        self.w.frame(&mut self.d, &mut Pictures);
    }
    fn on(&mut self, ev: Input) {
        self.w.input(Input::Tick { ms: self.t }, &mut self.d);
        self.w.input(ev, &mut self.d);
        self.w.frame(&mut self.d, &mut Pictures);
    }
    fn key(&mut self, k: Key, m: Mods) {
        self.on(Input::Key(k, m));
    }
    fn size(&mut self) {
        self.key(Key::Char('u'), NO);
        self.after(16);
        assert!(self.w.by_size().is_some());
    }
    /// What is chosen, by its first letter, and `[x]` for what the keys are on where that is drawn.
    fn is(&self) -> String {
        let mut s = String::new();
        let mut put = |name: &str, chosen: bool, framed: bool| match (chosen, framed) {
            (true, true) => s += &format!("[{}]", &name[..1]),
            (true, false) => s += &name[..1],
            (false, true) => s += "[]",
            _ => {}
        };
        match (self.w.place().map(|p| p.pane()), self.w.by_size()) {
            (None, Some(f)) => {
                for (i, r) in f.rows().iter().enumerate() {
                    put(&r.label, f.path_of(r.target).is_some_and(|p| f.selected.contains(p)), f.framed() == Some(i));
                }
            }
            (p, _) => {
                let p = p.unwrap_or(self.w.list());
                p.rows().iter().enumerate().for_each(|(i, r)| put(&r.name, p.is_chosen(i), p.framed(i)));
            }
        }
        s
    }
}

/// The same keys, the same answers, by all four ways of showing things.
#[test]
fn keytoggle_one_rule_in_every_view() {
    for view in ["list", "grid", "size", "trash"] {
        let mut r = Rig::new();
        match view {
            "grid" => r.key(Key::Char('g'), NO),
            "size" => r.size(),
            "trash" => {
                r.key(Key::All, NO);
                r.key(Key::Delete, NO);
                r.key(Key::Char('t'), NO);
            }
            _ => {}
        }
        let (down, up) = if view == "grid" { (Key::Right, Key::Left) } else { (Key::Down, Key::Up) };
        // To `a`, which is second to the folder in the list and first elsewhere.
        r.key(Key::Home, NO);
        while r.is() != "a" {
            r.key(down, NO);
        }
        let mut go = |k: Key, m: Mods| {
            r.key(k, m);
            r.is()
        };
        assert_eq!([go(down, NO), go(down, CTRL), go(down, CTRL)], ["b", "b[]", "b[]"], "{view}: the keys go on, the choice stays");
        assert_eq!(go(Key::Char(' '), NO), "b[d]", "{view}: d is chosen too, and the keys are on it");
        assert_eq!([go(down, CTRL), go(Key::Char(' '), CTRL), go(Key::Char(' '), NO)], ["bd[]", "bd[e]", "bd[]"], "{view}");
        // A stretch: from where the last thing was chosen or let go of, there and back again.
        assert_eq!([go(down, SHIFT), go(down, SHIFT), go(up, SHIFT)], ["e[f]", "ef[g]", "e[f]"], "{view}: and back again, fewer");
        assert_eq!([go(up, SHIFT), go(up, SHIFT)], ["e", "[d]e"], "{view}: the other way");
        // Beside what is chosen.
        assert_eq!([go(up, CTRL), go(up, CTRL), go(Key::Char(' '), NO), go(up, BOTH)], ["[]de", "[]de", "[b]de", "[a]bde"], "{view}");
        assert_eq!(go(down, NO), "b", "{view}: an arrow alone, that thing alone");
        let all = go(Key::All, NO);
        assert_eq!(all.replace(['[', ']'], "").len(), 10, "{view}: {all}");
        assert_eq!(go(Key::Esc, NO), "[]", "{view}: none, and the keys stay where they were");
        assert_eq!((go(Key::Char(' '), NO).as_str(), r.w.folder()), ("b", "/"), "{view}");
    }
}

/// By the pointer likewise.
#[test]
fn keytoggle_by_the_pointer() {
    let mut r = Rig::new();
    let at = |r: &Rig, i: usize| {
        let q = r.w.list().row_rect(i);
        (q.x + 60, q.y + ROW_H / 2 + BAR_H)
    };
    let mut press = |i: usize, mods: Mods| {
        r.after(1_000);
        let (x, y) = at(&r, i);
        r.on(Input::Press { x, y, clicks: 1, mods });
        r.on(Input::Release { x, y });
        r.is()
    };
    assert_eq!([press(1, NO), press(3, CTRL), press(5, SHIFT), press(2, SHIFT)], ["a", "ac", "cde", "bc"]);
    assert_eq!([press(6, CTRL), press(8, BOTH), press(6, CTRL)], ["bcf", "bcfgh", "bcgh"]);
    assert_eq!(press(4, NO), "d");
    // The keys are where the last press was, and from the first key on that is drawn.
    press(2, CTRL);
    r.key(Key::Down, CTRL);
    assert_eq!(r.is(), "b[]d");
}

/// Everything chosen goes in one step, and comes back in one; what is chosen goes on being what a person had.
#[test]
fn keytoggle_delete_and_back_as_one() {
    let mut r = Rig::new();
    r.key(Key::Home, NO);
    for _ in 0..3 {
        r.key(Key::Down, CTRL);
        r.key(Key::Char(' '), NO);
    }
    assert_eq!(r.is(), "zab[c]");
    r.key(Key::Char(' '), NO);
    r.key(Key::Delete, NO);
    assert_eq!((r.w.note(), r.d.lots.as_slice()), (Some("3 things are in the Trash. Ctrl+Z puts them back."), &[3][..]));
    assert_eq!(r.is(), "c", "the thing beside is the one chosen");
    r.key(Key::Undo, NO);
    assert_eq!((r.w.note(), r.is().as_str()), (Some("3 things are back."), "[z]ab"));
    // Nothing chosen: words, and nothing goes.
    r.key(Key::Esc, NO);
    r.key(Key::Delete, NO);
    assert_eq!((r.w.note(), r.d.trash.len()), (Some(words::NOTHING_CHOSEN), 0));
    // One cannot go: what went before it stays gone, what comes after it is left, and all of that is said.
    r.d.no = vec!["/c.txt"];
    r.key(Key::All, NO);
    r.key(Key::Delete, NO);
    assert_eq!(r.w.note(), Some("3 things are in the Trash. Ctrl+Z puts them back. \u{201c}c.txt\u{201d} stays where it is: not this one. 6 more things stay as well."));
    // Two cannot come back.
    r.d.no = vec!["/a.txt", "/z"];
    r.key(Key::Undo, NO);
    assert_eq!(r.w.note(), Some("\u{201c}b.txt\u{201d} is back. \u{201c}a.txt\u{201d} is not put back: not this one. Its Trash is /h/.Trash. 1 more thing stays as well."));
    // In the Trash's place: both, by one Enter.
    r.d.no = vec![];
    r.key(Key::Char('t'), NO);
    r.key(Key::Enter, NO);
    assert_eq!(r.d.trash.len(), 2, "nothing was chosen there");
    r.key(Key::All, NO);
    r.key(Key::Enter, NO);
    assert_eq!((r.w.note(), r.d.trash.len()), (Some("2 things are back."), 0));
    r.key(Key::Char('t'), NO);
    // By size, a folder and what is in it: the folder.
    r.size();
    let inside = vec![String::from("/z/one"), "/z".into(), "/b.txt".into(), "/z/two".into(), "/zz".into()];
    assert_eq!(outermost(inside), ["/z", "/b.txt", "/zz"]);
    assert_eq!(outermost(vec!["Trip".into(), "Trip/a/b".into(), "x".into()]), ["Trip", "x"], "by a window's own names too");
    r.key(Key::Home, NO);
    r.key(Key::Down, SHIFT);
    r.key(Key::Delete, NO);
    r.key(Key::Undo, NO);
    assert_eq!((r.w.note(), r.is().as_str()), (Some("2 things are back."), "[a]b"));
}

/// What comes, goes and is renamed meanwhile; list and pictures and back.
#[test]
fn keytoggle_the_choice_stays_with_its_things() {
    let mut r = Rig::new();
    r.key(Key::End, NO);
    r.key(Key::Up, SHIFT);
    r.key(Key::Up, SHIFT);
    assert_eq!(r.is(), "[g]hi");
    let rows: Vec<Row> = r.w.list().rows().iter().filter(|q| q.name != "h.txt").cloned().map(|mut q| {
        if q.name == "i.txt" {
            (q.name, q.path) = ("y.txt".into(), "/y.txt".into());
        }
        q
    }).collect();
    r.d.news = Some(Changed { rows: Some(rows.clone()), renamed: vec![("/i.txt".into(), "/y.txt".into())], ..Changed::default() });
    r.after(16);
    assert_eq!(r.is(), "[g]y");
    r.key(Key::Char('g'), NO);
    assert_eq!((r.w.list().mode(), r.is().as_str()), (Mode::Grid, "[g]y"));
    r.key(Key::Char('g'), NO);
    // All of it gone: the thing beside; nothing chosen before: nothing after.
    let some = |r: &mut Rig, names: &[&str]| {
        let v = rows.iter().filter(|q| names.contains(&q.name.as_str())).cloned().collect();
        r.d.news = Some(Changed { rows: Some(v), ..Changed::default() });
        r.after(16);
        r.is()
    };
    assert_eq!(some(&mut r, &["a.txt", "b.txt", "f.txt"]), "f");
    r.key(Key::Esc, NO);
    r.w.input(Input::Key(Key::Esc, NO), &mut r.d);
    assert_eq!(some(&mut r, &["a.txt", "b.txt"]), "[]");
}

/// MATRIX-CARRY (LEDGER SR1918): while a lot is under way what is half written is on no list, the foot says how far it is, and a note is over
/// that until the next key; Ctrl+Z waits; the end is taken over once.
#[test]
fn carry_what_is_half_written_is_on_no_list() {
    let mut r = Rig::new();
    [Key::End, Key::Copy, Key::Paste].iter().for_each(|&k| r.key(k, NO));
    let foot = |r: &Rig| says(r).into_iter().find(|s| s.2 == 594).map(|s| s.0);
    assert!(r.w.busy() && r.w.waits());
    assert_eq!(foot(&r).unwrap(), "Copying: 1 of 3 things, 2 KB of 9 KB. Esc stops it.");
    let row = |name: &str| Row { path: format!("/{name}"), name: name.into(), kind: Kind::File, depth: 0 };
    let had: Vec<Row> = r.w.list().rows().to_vec();
    let mut rows = had.clone();
    rows.insert(1, row(&format!("{HALF}77-0")));
    r.d.news = Some(Changed { rows: Some(rows), ..Changed::default() });
    r.after(16);
    assert_eq!(r.w.list().rows(), had);
    r.key(Key::Undo, NO);
    assert_eq!(foot(&r).unwrap(), usage_core::carry::STILL);
    r.d.vol.borrow_mut().counted("/i 2.txt", 9, 9, 1_700_000_000);
    r.d.job = Some(Some(Ended { went: vec![Went { from: "/i.txt".into(), to: "/i 2.txt".into(), id: 0, itself: false, leaves: false, bytes: 9, part: None }], ..Ended::default() }));
    r.after(16);
    assert_eq!((r.w.busy(), foot(&r).unwrap().as_str()), (false, "\u{201c}i 2.txt\u{201d} is copied to \u{201c}\u{201d}. Ctrl+Z takes that back."));
    let i = r.w.list().selected().unwrap();
    assert_eq!(r.w.list().rows()[i].name, "i 2.txt");
}

/// Words, and where: the bar's, the sheet's.
struct Says(Vec<(String, i32, i32)>);
impl Text for Says {
    fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, x: i32, baseline: i32, _: [u8; 4], _: (i32, i32)) {
        self.0.push((s.into(), x, baseline));
    }
}
fn says(r: &Rig) -> Vec<(String, i32, i32)> {
    let mut t = Says(vec![]);
    r.w.paint(Some(&mut t));
    t.0
}

/// The bar carries "?: keys" where it has the room, and where it has not it drops that and nothing else.
#[test]
fn keytoggle_the_bar_names_the_sheet() {
    let bar = |r: &Rig| says(r).into_iter().find(|s| s.2 == 15 && s.0.starts_with("/ ")).unwrap().0;
    let mut r = Rig::new();
    let whole = bar(&r);
    let without = whole.strip_suffix(words::HELP_KEY).expect("there is room");
    assert!(without.ends_with(words::TRASH_KEY), "{without}");
    // Just enough room, and one pixel less.
    let need = whole.chars().count() as i32 * words::CHAR_PX + 8 + 56;
    r.on(Input::Resize { w: need, h: 600 });
    assert_eq!(bar(&r), whole);
    r.on(Input::Resize { w: need - 1, h: 600 });
    assert_eq!(bar(&r), without);
    // In the Trash's place too; and how many are chosen, where it is more than one.
    r.on(Input::Resize { w: 900, h: 600 });
    r.key(Key::All, NO);
    assert_eq!(bar(&r), whole.replacen("g:", "10 chosen \u{b7} g:", 1));
    r.key(Key::Char('t'), NO);
    assert!(says(&r).iter().any(|s| s.0.starts_with("Trash") && s.0.ends_with(words::HELP_KEY)));
}

/// The sheet: over every view, all of the table on it, scrolled to its end, and away again with nothing else done.
#[test]
fn keytoggle_the_sheet_has_every_key() {
    for (w, h) in [(900, 600), (400, 300), (90, 60)] {
        let mut r = Rig::new();
        r.on(Input::Resize { w, h });
        r.key(Key::Down, NO);
        let before = r.w.paint(None);
        r.key(Key::Char('?'), NO);
        assert!(r.w.helped());
        let (mut seen, mut last) = (BTreeSet::new(), 0);
        loop {
            seen.extend(says(&r).into_iter().filter(|s| s.2 > BAR_H).map(|s| s.0));
            let y = says(&r).iter().map(|s| s.2).max();
            assert!(y.is_none_or(|y| y < h));
            if !r.w.scroll(keys::LINE) {
                break;
            }
            last += 1;
        }
        assert!(last > 0 && PARTS.iter().all(|p| seen.contains(p.1)), "{w}: {seen:?}");
        for k in KEYS {
            assert!(seen.contains(k.says), "{w}: {} is not on the sheet", k.says);
            let words: Vec<&str> = k.does.split(' ').collect();
            assert!(!k.says.is_empty() && words.iter().all(|x| seen.iter().any(|s| s.contains(x))), "{w}: {}", k.does);
        }
        // Another key is no key of it; Escape is, and what was chosen is as it was.
        r.key(Key::Delete, NO);
        assert!(r.w.helped() && r.d.trash.is_empty());
        r.key(Key::Esc, NO);
        assert!(!r.w.helped() && r.w.paint(None) == before);
        r.key(Key::Help, NO);
        r.key(Key::Char('?'), NO);
        assert!(!r.w.helped() && r.is() == "z");
    }
}

/// THE TABLE IS TRUE BOTH WAYS. A key that is not in it for the place does nothing at all; each that is in it does something there.
#[test]
fn keytoggle_no_key_is_heard_that_is_not_in_the_table() {
    let mut all: Vec<Key> = vec![Key::Enter, Key::Back, Key::Esc, Key::Up, Key::Down, Key::Left, Key::Right, Key::PageUp, Key::PageDown, Key::Home, Key::End, Key::Delete, Key::Undo, Key::All, Key::Help, Key::Rename, Key::NewFolder, Key::Copy, Key::Cut, Key::Paste];
    all.extend((' '..='~').map(Key::Char));
    let at = |on: On| {
        let mut r = Rig::new();
        match on {
            On::Everywhere | On::Folder => {}
            On::Pictures => r.key(Key::Char('g'), NO),
            On::Size => r.size(),
            On::Outdated => {
                r.size();
                r.key(Key::Char('c'), NO);
            }
            On::Trash => {
                r.key(Key::End, NO);
                (0..4).for_each(|_| r.key(Key::Delete, NO));
                r.key(Key::Char('t'), NO);
            }
            On::Asking => {
                [(Key::Home, NO), (Key::Enter, NO), (Key::Home, NO), (Key::Copy, NO), (Key::Back, NO), (Key::Paste, NO), (Key::Right, NO), (Key::Left, NO)].map(|(k, m)| r.key(k, m));
                assert!(r.w.asks().is_some());
                return r;
            }
            On::Writing => {
                r.key(Key::End, NO);
                r.key(Key::Rename, NO);
                r.key(Key::Right, NO);
                r.key(Key::Left, NO);
                return r;
            }
        }
        if !matches!(on, On::Folder | On::Everywhere) {
            r.key(Key::Home, NO);
        }
        r.key(Key::Down, NO);
        r
    };
    let looks = |r: &Rig| {
        let mut t = Says(vec![]);
        (r.w.paint(Some(&mut t)), t.0, r.w.folder().to_string(), r.w.helped(), r.w.writing().cloned(), r.w.asks().cloned())
    };
    for (on, _) in PARTS {
        let here: &[On] = match on {
            On::Pictures => &[On::Folder, On::Pictures],
            On::Outdated => &[On::Outdated, On::Size],
            On::Everywhere => &[On::Folder],
            ref o => std::slice::from_ref(o),
        };
        for &k in &all {
            for m in [NO, SHIFT, CTRL, BOTH] {
                if keys::heard(here, k, m) {
                    continue;
                }
                let mut r = at(on);
                let was = looks(&r);
                r.key(k, m);
                assert!(looks(&r) == was, "{on:?}: {k:?} {m:?} is not in the table and did something");
            }
        }
        for row in KEYS.iter().filter(|r| r.on == on) {
            for &k in row.hears {
                for w in row.with {
                    let m = match w {
                        With::Nothing => NO,
                        With::Ctrl => CTRL,
                        With::Shift => SHIFT,
                        With::CtrlShift => BOTH,
                    };
                    // From one place or another it does something: some do nothing at an end of the list, or without a card.
                    let moves = (0..6).any(|start| {
                        let mut r = at(on);
                        match start {
                            1 => r.key(Key::End, NO),
                            2 => r.after(2_000),
                            3 => r.key(Key::Home, NO),
                            5 => r.key(Key::Right, NO),
                            4 => [Key::Home, Key::Enter].iter().for_each(|&k| r.key(k, NO)),
                            _ => {}
                        }
                        let was = looks(&r);
                        r.key(k, m);
                        looks(&r) != was
                    });
                    // `v` wants a file with kept versions and `h` a whole disk: tests/face.rs has both.
                    assert!(moves || matches!(k, Key::Char('v' | 'h')), "{on:?}: {k:?} {m:?} is in the table and does nothing");
                }
            }
        }
    }
}
