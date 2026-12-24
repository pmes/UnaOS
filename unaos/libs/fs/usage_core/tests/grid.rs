// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-GRID (LEDGER SR1831): the same rows as a grid of pictures. Where things are before and after their pictures
//! come; what is asked for ahead and when; the step between list and grid and back; names; the glyphs of what has no picture.

use std::collections::{BTreeMap, BTreeSet};

use matrix_core::Kind;
use usage_core::browse::{CELL, DWELL_MS, GRID_PIC_H, GRID_PIC_W, Glyph, Known, MAX_ASKS, Mode, Pane, ROW_H, Row, SETTLE_MS, View, ahead, asks, content_h, visible};
use usage_core::card::{Ask, Preview, Previews, Still};
use usage_core::face::Text;
use usage_core::grid::{self, Cell, LARGE};
use usage_core::held::{Blocks, Costs, Facts};
use usage_core::model::{Config, Count};
use usage_core::treemap::Rect;
use usage_core::words::{self, CHAR_PX};

fn row(name: &str, kind: Kind) -> Row {
    Row { path: format!("/{name}"), name: name.into(), kind, depth: 0 }
}
fn photos(n: usize) -> Vec<Row> {
    (0..n).map(|i| row(&format!("IMG_{i:04}.jpg"), Kind::File)).collect()
}
const V: View = View { w: 900, h: 578, scroll: 0 };
const ROOM: Rect = Rect { x: 0, y: -22, w: 900, h: 600 };

fn grid(rows: Vec<Row>) -> Pane {
    Pane::new(rows, Mode::Grid, V, ROOM)
}

/// A face that knows sizes and hands over pictures only for what it is told to.
#[derive(Default)]
struct Face {
    sizes: BTreeMap<String, (u32, u32)>,
    ready: BTreeSet<String>,
    all: bool,
    /// The last pass's asks, on the screen and ahead.
    now: Vec<String>,
    next: Vec<String>,
    later: bool,
}
impl Previews for Face {
    fn pass(&mut self) {
        (self.now, self.next, self.later) = (vec![], vec![], false);
    }
    fn ahead(&mut self) {
        self.later = true;
    }
    fn preview(&mut self, a: &Ask) -> Preview {
        if self.later { &mut self.next } else { &mut self.now }.push(a.path.clone());
        if !self.all && !self.ready.contains(&a.path) {
            return Preview::Pending;
        }
        let (w, h) = self.sizes.get(&a.path).copied().unwrap_or((96, 54));
        Preview::Still { still: Still { w, h, rgba: vec![200; (w * h * 4) as usize], of: None }, length_ns: None }
    }
    fn size(&self, a: &Ask) -> Option<(u32, u32)> {
        self.sizes.get(&a.path).copied()
    }
}

fn poll(p: &mut Pane, f: &mut Face) -> bool {
    let c = Count::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 }, Config { now: 9, old_days: None, old_min_blocks: 0, whole_volume: false });
    let facts = Facts { id: 1, kind: Kind::File, mtime: 5, size: 9, own: Blocks::Count(1), versions: vec![], trashed_at: None, link_id: None };
    p.poll(Known::SoFar(&c), &mut |_| Some(facts.clone()), f)
}

fn place(c: Cell) -> Option<Rect> {
    match c {
        Cell::Glyph(_, r) | Cell::Picture(_, r) => Some(r),
        Cell::Coming(r, _) => r,
    }
}

#[test]
fn grid_nothing_moves_when_a_picture_comes() {
    let shapes = [(96, 64), (54, 72), (96, 24), (72, 72), (20, 16)];
    let mut rows = photos(40);
    rows[7] = row("film.mp4", Kind::File);
    rows[9] = row("notes.txt", Kind::File);
    let mut f = Face::default();
    for (i, r) in rows.iter().enumerate().filter(|e| e.1.name.ends_with("jpg")) {
        f.sizes.insert(r.path.clone(), shapes[i % 5]);
    }
    f.sizes.insert("/film.mp4".into(), (96, 40));
    let mut p = grid(rows);
    assert!(matches!(p.cell(0), Cell::Coming(None, Glyph::Picture)), "its size is not known: no rectangle is guessed at");
    assert!(poll(&mut p, &mut f), "the places are news");
    let cells: Vec<Rect> = (0..40).map(|i| p.row_rect(i)).collect();
    let before: Vec<Option<Rect>> = (0..40).map(|i| place(p.cell(i))).collect();
    assert!((0..40).all(|i| i == 9 || matches!(p.cell(i), Cell::Coming(Some(_), _))));
    let waiting = grid::paint(&p, false, None);
    f.all = true;
    assert!(poll(&mut p, &mut f));
    assert!((0..40).all(|i| i == 9 || matches!(p.cell(i), Cell::Picture(..))));
    assert_eq!((0..40).map(|i| p.row_rect(i)).collect::<Vec<_>>(), cells);
    assert_eq!((0..40).map(|i| place(p.cell(i))).collect::<Vec<_>>(), before);
    // In the pixels too: nothing outside the places that were kept is another colour.
    let done = grid::paint(&p, false, None);
    let inside = |x: i32, y: i32| before.iter().flatten().any(|r| r.contains(x, y));
    let mut inner = 0;
    for (k, (a, b)) in waiting.chunks(4).zip(done.chunks(4)).enumerate() {
        let (x, y) = (k as i32 % V.w, k as i32 / V.w);
        assert!(a == b || inside(x, y), "{x},{y}");
        inner += (a != b) as usize;
    }
    assert!(inner > 100_000, "{inner}");
    // A place is as large as its picture; a film's is its plate, whatever its poster.
    let c = grid_box(&p, 0);
    assert_eq!((before[0].unwrap().w, before[0].unwrap().h), (96, 64));
    assert_eq!(before[7], Some(grid_box(&p, 7)));
    assert!(before[4].is_some_and(|r| (r.w, r.h) == (20, 16)), "a small one is not enlarged");
    assert_eq!(c.w, GRID_PIC_W);
}

fn grid_box(p: &Pane, i: usize) -> Rect {
    let (r, q) = (p.row_rect(i), usage_core::browse::grid_picture());
    Rect::new(r.x + q.x, r.y + q.y, GRID_PIC_W, GRID_PIC_H)
}

#[test]
fn grid_one_screen_ahead_the_way_it_goes() {
    let rows = photos(5000);
    let all = asks(&rows, Mode::Grid, V).len();
    assert_eq!(all, 48);
    let mut p = grid(rows.clone());
    let mut f = Face::default();
    let names = |r: std::ops::Range<usize>| -> BTreeSet<String> { r.map(|i| rows[i].path.clone()).collect() };
    let set = |v: &[String]| v.iter().cloned().collect::<BTreeSet<_>>();
    poll(&mut p, &mut f);
    assert_eq!((set(&f.now), set(&f.next)), (names(0..48), names(48..88)), "down at first");
    // To the middle, at rest: down again, the nearest first.
    p.scroll_to(100 * CELL, 1_000);
    p.tick(1_000 + SETTLE_MS);
    poll(&mut p, &mut f);
    assert_eq!((set(&f.now), set(&f.next)), (names(800..848), names(848..888)));
    assert!(f.next.iter().position(|q| *q == rows[850].path) < f.next.iter().position(|q| *q == rows[882].path));
    // It turns: what is ahead is above now, and nothing below is asked for any more.
    p.scroll_to(100 * CELL - 8, 5_000);
    p.tick(5_000 + SETTLE_MS);
    poll(&mut p, &mut f);
    assert!(f.next.iter().all(|q| *q < rows[792].path), "{:?}", f.next);
    assert_eq!(set(&f.next), names(752..792));
    // At the ends there is nothing on that side.
    assert_eq!(ahead(Mode::Grid, V, 5000, false), 0..0);
    assert!(ahead(Mode::Grid, View { scroll: content_h(Mode::Grid, 900, 5000) - 578, ..V }, 5000, true).is_empty());
    // What is ahead never takes a place from what is on the screen.
    let huge = View { w: 6000, h: 2700, scroll: 0 };
    let mut p = Pane::new(rows.clone(), Mode::Grid, huge, ROOM);
    poll(&mut p, &mut f);
    assert_eq!((f.now.len(), f.next.len()), (MAX_ASKS, 0));
    // Another folder's pane asks for its own only.
    let mut q = grid(vec![row("other.png", Kind::File)]);
    poll(&mut q, &mut f);
    assert_eq!((f.now.as_slice(), f.next.len()), (&["/other.png".to_string()][..], 0));
}

#[test]
fn grid_a_steady_scroll_meets_pictures_and_a_fling_asks_for_nothing() {
    let mut f = Face { all: true, ..Face::default() };
    // `px` a frame of 16 ms, for two seconds: the passes that asked, and the most pictures ever held.
    let mut go = |px: i32| {
        let mut p = grid(photos(5000));
        let (mut asked, mut held, mut bare) = (0, 0, 0);
        for k in 1..=125 {
            let ms = 1_000 + 16 * k as u64;
            p.scroll_to(px * k, ms);
            p.tick(ms);
            poll(&mut p, &mut f);
            asked += !f.now.is_empty() as usize;
            let seen = visible(Mode::Grid, p.view(), 5000);
            if k > 10 {
                bare += seen.clone().filter(|&i| !matches!(p.cell(i), Cell::Picture(..))).count();
            }
            held = held.max((0..5000).filter(|&i| matches!(p.cell(i), Cell::Picture(..))).count());
        }
        (asked, bare, held)
    };
    let (_, bare, held) = go(8); // 500 px a second, a screen is 578
    assert_eq!(bare, 0);
    assert!(held <= 2 * 48 + 16, "two screens of pictures at most: {held}");
    let (asked, ..) = go(60);
    assert_eq!(asked, 0, "a fling asks for nothing until it rests");
}

#[test]
fn grid_and_back_keeps_the_thing_the_place_and_the_card() {
    let mut p = Pane::new(photos(5000), Mode::List, V, ROOM);
    let mut f = Face { all: true, ..Face::default() };
    // Nothing selected: the first whole row keeps its height; back is exactly where it was.
    p.scroll_to(400 * ROW_H + 5, 1_000);
    let y = p.row_rect(401).y;
    p.switch(Mode::Grid);
    assert_eq!(p.row_rect(401).y, y);
    p.switch(Mode::List);
    assert_eq!(p.view().scroll, 400 * ROW_H + 5);
    // Selected and in view: that one, whole, and still selected.
    p.select(419);
    let y = p.row_rect(419).y;
    p.switch(Mode::Grid);
    let r = p.row_rect(419);
    assert!(p.selected() == Some(419) && r.y == y.min(V.h - CELL) && r.y + CELL <= V.h, "{r:?}");
    // Moved since: no jump back to the old place; the selected one is out of view, so the first whole one leads.
    p.scroll_to(p.view().scroll + 40 * CELL, 2_000);
    let first = visible(Mode::Grid, p.view(), 5000).find(|&i| p.row_rect(i).y >= 0).unwrap();
    let y = p.row_rect(first).y;
    p.switch(Mode::List);
    assert_eq!((p.row_rect(first).y, p.selected()), (y, Some(419)));
    // Selected in the grid while nothing scrolled: that one leads, not the place left.
    let mut p = Pane::new(photos(5000), Mode::List, V, ROOM);
    p.switch(Mode::Grid);
    p.select(45);
    p.switch(Mode::List);
    let r = p.row_rect(45);
    assert!(r.y >= 0 && r.y + r.h <= V.h, "{r:?}");
    // A card: on the same thing, its answer in it, beside the thing's new place, until the pointer moves.
    let mut p = Pane::new(photos(5000), Mode::Grid, V, ROOM);
    p.pointer(Some((3 * CELL + 50, 2 * CELL + 50)), 1_000);
    p.tick(1_000 + DWELL_MS);
    poll(&mut p, &mut f);
    let was = p.card().unwrap().clone();
    assert!(was.item == 19 && was.answer.is_some());
    for mode in [Mode::List, Mode::Grid] {
        p.switch(mode);
        poll(&mut p, &mut f);
        let c = p.card().unwrap();
        assert_eq!((c.item, &c.content, &c.answer, (c.rect.w, c.rect.h)), (19, &was.content, &was.answer, (was.rect.w, was.rect.h)));
        assert_eq!(c.cell, p.row_rect(19));
        assert!(!c.rect.intersects(&c.cell) && c.rect.y >= ROOM.y && c.rect.y + c.rect.h <= ROOM.y + ROOM.h, "{:?} {:?}", c.rect, c.cell);
    }
    p.pointer(Some((5 * CELL + 50, 2 * CELL + 50)), 3_000);
    assert!(p.card().is_none());
    // Rested on, no card yet: what is under a still pointer after the step is another thing, and no card opens for the old.
    p.tick(3_000 + DWELL_MS - 10);
    p.switch(Mode::List);
    p.tick(3_000 + 9 * DWELL_MS);
    poll(&mut p, &mut f);
    assert!(p.card().is_none());
    // Nothing in the folder; a view of no size.
    let mut p = Pane::new(vec![], Mode::List, View { w: 0, h: 0, scroll: 0 }, ROOM);
    p.switch(Mode::Grid);
    assert!(p.mode() == Mode::Grid && grid::paint(&p, true, None).is_empty());
}

#[test]
fn grid_a_wider_window_keeps_its_first_thing() {
    let mut p = grid(photos(5000));
    p.scroll_to(60 * CELL, 1_000);
    assert_eq!(p.row_rect(480).y, 0);
    p.resize(View { w: 1400, h: 700, scroll: p.view().scroll }, ROOM);
    assert_eq!(p.row_rect(480).y, 0);
    // At the end of the folder there is no empty room under it.
    p.scroll_to(content_h(Mode::Grid, 1400, 5000) - 700, 2_000);
    p.resize(View { w: 1400, h: 1100, scroll: p.view().scroll }, ROOM);
    assert_eq!(p.view().scroll, content_h(Mode::Grid, 1400, 5000) - 1100);
}

#[test]
fn grid_what_has_no_picture_shows_its_glyph() {
    let mixed = [
        ("Trip", Kind::Dir, Glyph::Folder),
        ("notes.txt", Kind::File, Glyph::Text),
        ("song.mp3", Kind::File, Glyph::Sound),
        ("old.tar", Kind::File, Glyph::Archive),
        ("thing.xyzzy", Kind::File, Glyph::File),
        ("here.jpg", Kind::Symlink, Glyph::Link),
        ("pipe", Kind::Other, Glyph::Special),
    ];
    let mut p = grid(mixed.iter().map(|m| row(m.0, m.1)).chain([row("broken.jpg", Kind::File)]).collect());
    struct None_;
    impl Previews for None_ {
        fn preview(&mut self, a: &Ask) -> Preview {
            assert_eq!(a.path, "/broken.jpg", "nothing else is ever asked for");
            Preview::None
        }
    }
    let c = Count::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 }, Config { now: 9, old_days: None, old_min_blocks: 0, whole_volume: false });
    p.poll(Known::SoFar(&c), &mut |_| None, &mut None_);
    for (i, m) in mixed.iter().enumerate() {
        let Cell::Glyph(g, r) = p.cell(i) else { panic!("{}", m.0) };
        assert_eq!((g, r.w, r.h), (m.2, LARGE, LARGE), "{}", m.0);
    }
    assert!(matches!(p.cell(7), Cell::Glyph(Glyph::Picture, _)), "a picture that cannot be read is not waited for");
}

/// Every letter `CHAR_PX` wide; keeps what was drawn.
struct Letters(Vec<(String, i32, (i32, i32))>);
impl Text for Letters {
    fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, x: i32, _: i32, _: [u8; 4], clip: (i32, i32)) {
        self.0.push((s.into(), x, clip));
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(s.chars().count() as i32 * CHAR_PX)
    }
}

#[test]
fn grid_a_long_name_is_cut_by_letters_in_its_middle() {
    let of = |name: &str, letters: i32| grid::cut(name, letters * CHAR_PX, &mut |s| s.chars().count() as i32 * CHAR_PX);
    assert_eq!(of("short.jpg", 17), "short.jpg");
    assert_eq!(of("Fête_à_la_plage_été_2019_Équihen.jpeg", 17), "Fête_à_l\u{2026}hen.jpeg");
    assert_eq!(of("夏休みの海辺の写真その一二三四五六七八九十.jpg", 12), "夏休みの海辺\u{2026}十.jpg");
    assert_eq!(of("Ελλάδα", 6), "Ελλάδα", "six letters are six, though twelve bytes");
    assert_eq!(words::shorten_middle("Ελλάδα", 4).chars().count(), 5);
    // In the picture: one line, inside its own cell, its end kept.
    let p = grid(vec![row("Fête_à_la_plage_été_2019_Équihen.jpeg", Kind::File), row("a.png", Kind::File)]);
    let mut t = Letters(vec![]);
    grid::paint(&p, false, Some(&mut t));
    assert_eq!(t.0.len(), 2);
    for (i, (s, x, clip)) in t.0.iter().enumerate() {
        let c = p.row_rect(i);
        assert!(*x >= c.x && x + s.chars().count() as i32 * CHAR_PX <= c.x + c.w && clip.0 >= c.x && clip.1 <= c.x + c.w, "{s} {x} {clip:?}");
    }
    assert!(t.0[0].0.ends_with(".jpeg") && t.0[0].0.contains('\u{2026}'));
}

/// GRID-FLING (LEDGER SR1839): the cut found by a few tries is the one a search through every length finds, whatever the letters
/// are wide; a try is a string to shape.
#[test]
fn gridfling_a_cut_is_the_longest_that_fits_in_few_tries() {
    // Narrow, middling and wide letters, and an ellipsis of its own width.
    let wide = |s: &str| -> i32 { s.chars().map(|c| match c { 'i' | 'l' | '.' | '1' => 3, 'm' | 'W' | '\u{2026}' => 10, c if c > '\u{3000}' => 12, _ => 6 }).sum() };
    let names = ["IMG_0001_edited_copy.jpeg", "iiiiiiiiiiiiiiiiiiiiiiiiiiWWWWWWWWWWWWWW", "WWWWWWWWiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiil.jpg", "\u{590f}\u{4f11}\u{307f}\u{306e}\u{6d77}\u{8fba}\u{306e}\u{5199}\u{771f}\u{305d}\u{306e}\u{4e00}\u{4e8c}.jpg", "ab"];
    let mut most = 0;
    for name in names {
        for max in 1..260 {
            let mut tries = 0;
            let got = grid::cut(name, max, &mut |s| { tries += 1; wide(s) });
            let n = name.chars().count();
            let want = if wide(name) <= max { name.to_string() } else {
                let k = (1..=n.min(max as usize)).rev().find(|&k| wide(&words::shorten_middle(name, k)) <= max).unwrap_or(1);
                words::shorten_middle(name, k)
            };
            assert_eq!(got, want, "{name} in {max}");
            most = most.max(tries);
        }
    }
    // The worst is a name of narrow letters and then wide ones, whose own width says least about a part of it.
    assert!(most <= 9, "{most} tries");
    // A name of letters much alike: itself, and two or three more.
    let mut tries = 0;
    grid::cut("Holiday at the lake house 0001 (edited copy).jpg", 104, &mut |s| { tries += 1; wide(s) });
    assert!(tries <= 4, "{tries}");
}

/// A face with time for `left` names a frame.
struct Slow {
    known: BTreeSet<String>,
    left: usize,
    drawn: Vec<(String, i32, i32)>,
}
impl Text for Slow {
    fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, x: i32, y: i32, _: [u8; 4], _: (i32, i32)) {
        self.drawn.push((s.into(), x, y));
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(s.chars().count() as i32 * CHAR_PX)
    }
    fn ready(&mut self, s: &str) -> bool {
        if !self.known.contains(s) && self.left > 0 {
            self.left -= 1;
            self.known.insert(s.into());
        }
        self.known.contains(s)
    }
}

/// Names a frame has no time for come with the next ones, from the top down; nothing on the screen moves when they do.
#[test]
fn gridfling_names_there_is_no_time_for_come_later_and_move_nothing() {
    let p = grid(photos(200));
    let all = visible(Mode::Grid, V, 200).len();
    let mut whole = Slow { known: BTreeSet::new(), left: all, drawn: vec![] };
    let done = grid::paint(&p, false, Some(&mut whole));
    let mut t = Slow { known: BTreeSet::new(), left: 0, drawn: vec![] };
    let mut frames = 0;
    while t.drawn.len() < all {
        frames += 1;
        t.left = 20;
        t.drawn.clear();
        assert_eq!(grid::paint(&p, false, Some(&mut t)), done, "every place is there, named or not");
        assert_eq!(t.drawn[..], whole.drawn[..(frames * 20).min(all)]);
    }
    assert_eq!(frames, all.div_ceil(20));
}
