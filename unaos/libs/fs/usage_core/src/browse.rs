// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE BROWSER'S RULE (FINDERTHUMBS, LEDGER SR1498; Peter, R144: "images could show thumbnails or maybe better
//! everything hovered over could have something pop up to give user context"). CHARTER: Matrix — shared-core (the
//! Finder's browser, over matrix_core's listing and type_core's one table). What a row or a grid cell of the file
//! browser shows, where, what it asks the face's [`Previews`] for and when, and when its card shows. A face (the GTK
//! sidebar today, the UNA tree pane owed) only draws widgets and feeds its clocks; it chooses nothing.
//!
//! * **What shows.** A picture for a picture's or a film's file ([`crate::card::kind_of`]); for every other kind,
//!   and for a picture until its picture arrives, a glyph from the ONE table [`GLYPHS`] (which kinds, which glyph:
//!   the face draws [`glyph_rgba`], never its own icon).
//! * **Where.** List: a [`PIC_W`] x [`PIC_H`] picture at the name's start in a [`ROW_H`] px row, indented [`INDENT`]
//!   px a depth. Grid: [`CELL`] px cells, a [`GRID_PIC_W`] x [`GRID_PIC_H`] picture over the name.
//! * **What is asked.** Only the visible picture and film rows (a folder, a link, a special file never), nearest the
//!   viewport's centre first, at most [`MAX_ASKS`], each at its own picture size ([`asks`]); then, for as many as are left,
//!   in the grid those of the next screen the way the view last went ([`ahead`], BROWSER-GRID SR1831).
//! * **When.** Only once the viewport has rested [`SETTLE_MS`] (a fling shows glyphs and makes nothing), or while it moves
//!   slower than a screen a second; a row's card
//!   after the pointer (or the keyboard's focus) has rested on it [`DWELL_MS`]; Escape closes it. The clock is the
//!   HOST's: [`Browse`] is fed its milliseconds and keeps none of its own.
//! * **The card** is the usage view's ONE card ([`crate::card::content_of_entry`], [`crate::card::Open`]).
//! * **A face holds one [`Pane`]** a folder (BROWSER-CARD, LEDGER SR1786): all of the above behind one call a frame.
//!
//! [`paint_list`] draws the same rule as pixels: the frames for Peter, and the UNA tree pane's painter when it links
//! this rule (owed).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::card::{self, Ask, Open, Preview, PreviewKind, Previews, Still, kind_of};
use crate::choose::{How, choose};
use crate::face::{Key, Text, blit, fill, frame, rgba, tok};
use crate::held::Facts;
use crate::model::{Count, Usage};
use crate::treemap::Rect;

/// The host's settle: asks wait until the viewport has not moved for this long.
pub const SETTLE_MS: u64 = 80;
/// The host's dwell: a row's card shows once the pointer or the focus has rested on it this long (the usage view's).
pub const DWELL_MS: u64 = 500;
/// The most asks one browser makes in a pass: every picture a viewport can show. A grid on a 3840 x 2160 screen has 680
/// cells, on 1920 x 1000 it has 153. THUMB-FIRST-SCREEN (LEDGER SR1608): at 64, taken of ALL the visible items whether
/// answered or not, a window with more never showed the rest.
pub const MAX_ASKS: usize = 1024;

/// The list's row, its indent a depth, its picture (at the name's start) and the gap before the name.
pub const ROW_H: i32 = 27;
pub const ROW_PAD_X: i32 = 10;
pub const INDENT: i32 = 20;
pub const PIC_W: i32 = 24;
pub const PIC_H: i32 = 18;
pub const NAME_GAP: i32 = 6;
/// The grid's cell, its picture (over the name) and the picture's margin.
pub const CELL: i32 = 112;
pub const GRID_PIC_W: i32 = 96;
pub const GRID_PIC_H: i32 = 72;
pub const GRID_PAD: i32 = 8;
/// A glyph's side (drawn centred in the picture's place).
pub const GLYPH: i32 = 16;

/// The kinds a row can show a glyph for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Glyph {
    Folder,
    Picture,
    Film,
    Sound,
    Text,
    Archive,
    File,
    Link,
    Special,
}

/// THE ONE GLYPH TABLE: each kind's 16 x 16 mask (`#` ink, `.` clear), top row first.
pub const GLYPHS: [(Glyph, [&str; 16]); 9] = [
    (Glyph::Folder, [
        "................", "................", ".#####..........", "#.....#.........", "#......#######..", "#.............#.", "#.............#.", "#.............#.",
        "#.............#.", "#.............#.", "#.............#.", "#.............#.", "###############.", "................", "................", "................",
    ]),
    (Glyph::Picture, [
        "................", "################", "#..............#", "#..........##..#", "#..........##..#", "#..............#", "#.....#........#", "#....###.......#",
        "#...#####...#..#", "#..#######.###.#", "#.############.#", "#..............#", "################", "................", "................", "................",
    ]),
    (Glyph::Film, [
        "................", "################", "#.#..........#.#", "###..........###", "#.#..........#.#", "###..........###", "#.#..........#.#", "###..........###",
        "#.#..........#.#", "###..........###", "#.#..........#.#", "###..........###", "################", "................", "................", "................",
    ]),
    (Glyph::Sound, [
        "................", ".........######.", ".........#....#.", ".........######.", ".........#....#.", ".........#....#.", ".........#....#.", ".........#....#.",
        ".........#....#.", "......####.####.", ".....#####.####.", ".....#####.####.", "......###...##..", "................", "................", "................",
    ]),
    (Glyph::Text, [
        "..##########....", "..#.........#...", "..#.#####...##..", "..#..........#..", "..#.#######..#..", "..#..........#..", "..#.######...#..", "..#..........#..",
        "..#.#######..#..", "..#..........#..", "..#.#####....#..", "..#..........#..", "..#..........#..", "..############..", "................", "................",
    ]),
    (Glyph::Archive, [
        "................", ".##############.", ".#......##....#.", ".##############.", ".#.....#.#....#.", ".#.....##.....#.", ".#.....#.#....#.", ".#.....##.....#.",
        ".#.....#.#....#.", ".#.....###....#.", ".#.....###....#.", ".#............#.", ".##############.", "................", "................", "................",
    ]),
    (Glyph::File, [
        "..########......", "..#......##.....", "..#......#.#....", "..#......#..#...", "..#......####...", "..#.........#...", "..#.........#...", "..#.........#...",
        "..#.........#...", "..#.........#...", "..#.........#...", "..#.........#...", "..#.........#...", "..###########...", "................", "................",
    ]),
    (Glyph::Link, [
        "................", "................", "..........#.....", "..........##....", "...########.#...", "..#.........#...", "..#..######.#...", "..#..#....##....",
        "..#..#....#.....", "..#..#..........", "..#..#..........", "..#..#..........", "..####..........", "................", "................", "................",
    ]),
    (Glyph::Special, [
        "................", ".......##.......", "......####......", ".....##..##.....", "....##....##....", "...##......##...", "..##...##...##..", ".##...####...##.",
        "..##...##...##..", "...##......##...", "....##....##....", ".....##..##.....", "......####......", ".......##.......", "................", "................",
    ]),
];

/// The glyph of an entry named `name` of `kind` (type_core's one table for a file's kind).
pub fn glyph_of(name: &str, kind: matrix_core::Kind) -> Glyph {
    match kind {
        matrix_core::Kind::Dir => Glyph::Folder,
        matrix_core::Kind::Symlink => Glyph::Link,
        matrix_core::Kind::Other => Glyph::Special,
        matrix_core::Kind::File => match kind_of(name) {
            Some(PreviewKind::Picture) => Glyph::Picture,
            Some(PreviewKind::Film) => Glyph::Film,
            Some(PreviewKind::Sound) => Glyph::Sound,
            Some(PreviewKind::Text) => Glyph::Text,
            Some(PreviewKind::Page) => Glyph::File,
            None if type_core::by_extension(name).is_some_and(|m| m.contains("zip") || m.contains("tar") || m.contains("compress") || m.contains("7z")) => Glyph::Archive,
            None => Glyph::File,
        },
    }
}

/// What a row or cell shows in its picture's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// A picture (a picture's, a film's or a document's file), its glyph until the picture arrives.
    Picture(PreviewKind, Glyph),
    /// A glyph only.
    Glyph(Glyph),
}

/// What an entry named `name` of `kind` shows.
pub fn shows(name: &str, kind: matrix_core::Kind) -> Shows {
    let g = glyph_of(name, kind);
    match (kind, kind_of(name)) {
        (matrix_core::Kind::File, Some(k)) if k.pictured() => Shows::Picture(k, g),
        _ => Shows::Glyph(g),
    }
}

/// `g`'s mask as `side x side` RGBA in `ink` (clear elsewhere): nearest-sampled from the table, the face draws it.
pub fn glyph_rgba(g: Glyph, side: i32, ink: [u8; 4]) -> Vec<u8> {
    let side = side.max(1);
    let mask = &GLYPHS.iter().find(|e| e.0 == g).expect("every glyph is in the table").1;
    let mut px = alloc::vec![0u8; (side * side * 4) as usize];
    for y in 0..side {
        let row = mask[(y * 16 / side) as usize].as_bytes();
        for x in 0..side {
            if row[(x * 16 / side) as usize] == b'#' {
                let o = ((y * side + x) * 4) as usize;
                px[o..o + 4].copy_from_slice(&ink);
            }
        }
    }
    px
}

/// The glyphs' ink (palette_core's secondary text).
pub fn glyph_ink(dark: bool) -> [u8; 4] {
    tok(palette_core::TEXT_SECONDARY, dark)
}

// ---- geometry ----

/// The list or the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    List,
    Grid,
}

/// The browser's viewport: its size and how far it is scrolled (pixels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub w: i32,
    pub h: i32,
    pub scroll: i32,
}

/// A list row's picture place, relative to the row's corner.
pub fn list_picture(depth: u32) -> Rect {
    Rect::new(ROW_PAD_X + depth as i32 * INDENT, (ROW_H - PIC_H) / 2, PIC_W, PIC_H)
}

/// Where a list row's name starts, relative to the row's corner.
pub fn list_name_x(depth: u32) -> i32 {
    let p = list_picture(depth);
    p.x + p.w + NAME_GAP
}

/// How many cells a grid `w` px wide holds across (at least one).
pub fn grid_columns(w: i32) -> i32 {
    (w / CELL).max(1)
}

/// The rectangle of item `i` in the content (unscrolled): a full-width row, or a grid cell.
pub fn item_rect(mode: Mode, w: i32, i: usize) -> Rect {
    match mode {
        Mode::List => Rect::new(0, i as i32 * ROW_H, w, ROW_H),
        Mode::Grid => {
            let c = grid_columns(w);
            Rect::new((i as i32 % c) * CELL, (i as i32 / c) * CELL, CELL, CELL)
        }
    }
}

/// A grid cell's picture place, relative to the cell's corner.
pub fn grid_picture() -> Rect {
    Rect::new(GRID_PAD, GRID_PAD, GRID_PIC_W, GRID_PIC_H)
}

/// A grid cell's name band, relative to the cell's corner (under the picture).
pub fn grid_name() -> Rect {
    Rect::new(4, GRID_PAD + GRID_PIC_H + 4, CELL - 8, CELL - GRID_PAD - GRID_PIC_H - 8)
}

/// The items any part of which is inside the viewport, of `n`.
pub fn visible(mode: Mode, view: View, n: usize) -> Range<usize> {
    let (top, bottom) = (view.scroll.max(0), view.scroll.max(0) + view.h.max(0));
    let (per, line) = match mode {
        Mode::List => (1, ROW_H),
        Mode::Grid => (grid_columns(view.w) as usize, CELL),
    };
    let first = (top / line) as usize * per;
    let last = (((bottom + line - 1) / line) as usize * per).min(n);
    first.min(n)..last
}

/// BROWSER-GRID (LEDGER SR1831): the items of the screen after the one in view, going `down` or up, that are not in view.
pub fn ahead(mode: Mode, view: View, n: usize, down: bool) -> Range<usize> {
    let seen = visible(mode, view, n);
    if down {
        let next = visible(mode, View { scroll: view.scroll.max(0) + view.h.max(0), ..view }, n);
        seen.end..next.end.max(seen.end)
    } else {
        let next = visible(mode, View { h: view.h.min(view.scroll.max(0)), scroll: (view.scroll - view.h).max(0), ..view }, n);
        next.start.min(seen.start)..seen.start
    }
}

/// KEY-PAGES (LEDGER SR1862): the item a key goes to from `at`, of `n`; None: the key goes nowhere here. A page is what is on the screen
/// less one row; in the grid the column stays as far as the last row has it.
pub fn step(k: Key, at: Option<usize>, n: usize, mode: Mode, view: View) -> Option<usize> {
    let last = n.checked_sub(1)?;
    let (per, row) = if mode == Mode::Grid { (grid_columns(view.w) as usize, CELL) } else { (1, ROW_H) };
    let page = ((view.h / row).max(0) as usize).saturating_sub(1).max(1);
    let down = |c: usize, by: usize| ((c / per + by).min(last / per) * per + c % per).min(last);
    Some(match (k, at) {
        (Key::Left | Key::Right, _) if mode == Mode::List => return None,
        (Key::Home, _) => 0,
        (Key::End, _) => last,
        (Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown, None) => 0,
        (Key::Right, Some(c)) => (c + 1).min(last),
        (Key::Left, Some(c)) => c.saturating_sub(1),
        // From the last but one row, into a last row that is shorter; from the last, nowhere.
        (Key::Down, Some(c)) => if c / per < last / per { down(c, 1) } else { c },
        (Key::PageDown, Some(c)) => if c / per < last / per { down(c, page) } else { c },
        (Key::Up, Some(c)) => if c >= per { c - per } else { c },
        (Key::PageUp, Some(c)) => c - (c / per).min(page) * per,
        _ => return None,
    })
}

/// The scroll that shows item `i` whole, moved from `view`'s as little as it takes.
pub fn scroll_to_show(mode: Mode, view: View, i: usize) -> i32 {
    let r = item_rect(mode, view.w, i);
    view.scroll.max(r.y + r.h - view.h).min(r.y)
}

/// How tall `n` items are, unscrolled.
pub fn content_h(mode: Mode, w: i32, n: usize) -> i32 {
    match mode {
        Mode::List => n as i32 * ROW_H,
        Mode::Grid => (n as i32 + grid_columns(w) - 1) / grid_columns(w) * CELL,
    }
}

/// USAGE-REVEAL (LEDGER SR1594; R140: "it should integrate with the file browser"): where an item another view asked to
/// show is in this one: its row, and the scroll that shows it whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reveal {
    pub row: usize,
    pub scroll: i32,
}

/// Where `path` is among `rows`: None when it is not one of them (never a neighbour). The scroll stays when the row
/// is already whole on screen, else centres it, inside the content's two ends.
pub fn reveal(rows: &[Row], path: &str, mode: Mode, view: View) -> Option<Reveal> {
    let row = rows.iter().position(|r| r.path == path)?;
    let r = item_rect(mode, view.w, row);
    let whole = r.y >= view.scroll && r.y + r.h <= view.scroll + view.h;
    let end = (content_h(mode, view.w, rows.len()) - view.h).max(0);
    let scroll = if whole { view.scroll } else { r.y + r.h / 2 - view.h / 2 };
    Some(Reveal { row, scroll: scroll.clamp(0, end) })
}

/// A row of the browser: its path (the one a preview is asked for), its name, its kind and its depth (list).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub name: String,
    pub kind: matrix_core::Kind,
    pub depth: u32,
}

/// The picture size a row or cell asks at.
fn ask_size(mode: Mode) -> (u32, u32) {
    match mode {
        Mode::List => (PIC_W as u32, PIC_H as u32),
        Mode::Grid => (GRID_PIC_W as u32, GRID_PIC_H as u32),
    }
}

/// The asks for `rows` in `view`: only the visible picture and film rows (never a folder, a link, a special file),
/// nearest the viewport's centre first (then in order), at most [`MAX_ASKS`], each at its picture size.
pub fn asks(rows: &[Row], mode: Mode, view: View) -> Vec<Ask> {
    asks_of(rows, mode, view, visible(mode, view, rows.len())).into_iter().map(|a| a.1).collect()
}

/// [`asks`] for the rows `of`, each with its row.
fn asks_of(rows: &[Row], mode: Mode, view: View, of: Range<usize>) -> Vec<(usize, Ask)> {
    let (cx, cy) = (view.w / 2, view.scroll + view.h / 2);
    let (w, h) = ask_size(mode);
    let mut v: Vec<(i64, usize, Ask)> = of
        .filter_map(|i| {
            let r = &rows[i];
            let Shows::Picture(kind, _) = shows(&r.name, r.kind) else { return None };
            let (x, y) = item_rect(mode, view.w, i).centre();
            let d = (x - cx) as i64 * (x - cx) as i64 + (y - cy) as i64 * (y - cy) as i64;
            Some((d, i, Ask::at(r.path.clone(), kind, w, h)))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    v.into_iter().map(|e| (e.1, e.2)).take(MAX_ASKS).collect()
}

// ---- when: the host's clocks fed to the rule ----

/// The browser's timing state: when the viewport last moved, where the pointer or the focus rests, the card showing.
/// Every time is a millisecond the HOST hands in; nothing here reads a clock.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Browse {
    now: u64,
    moved_at: Option<u64>,
    /// The row rested on, since when, and whether by the keyboard's focus.
    rest: Option<(usize, u64, bool)>,
    card: Option<(usize, bool)>,
    /// Escape closed the card of the row rested on: it stays closed until the rest moves.
    dismissed: bool,
    /// USAGE-REVEAL (SR1594): the selected row (the keyboard's focus, or what was revealed).
    selected: Option<usize>,
}

impl Browse {
    pub fn new() -> Browse {
        Browse::default()
    }

    /// The viewport moved at `ms`: the asks wait for it to settle, and the card closes (the row under it moved).
    pub fn scrolled(&mut self, ms: u64) {
        self.now = self.now.max(ms);
        self.moved_at = Some(ms);
        self.card = None;
        self.rest = self.rest.filter(|r| r.2).map(|(i, _, k)| (i, ms, k));
    }

    /// The pointer is over `row` (None: over no row, or gone) at `ms`.
    pub fn pointer(&mut self, row: Option<usize>, ms: u64) {
        self.rest_on(row, ms, false);
    }

    /// The keyboard's focus is on `row` at `ms`.
    pub fn focus(&mut self, row: Option<usize>, ms: u64) {
        self.rest_on(row, ms, true);
        self.selected = row;
    }

    /// USAGE-REVEAL (SR1594): another view opened the browser on `row` (a [`reveal`]) at `ms`: the viewport moved, the
    /// row is selected and has the focus, so its card opens after the dwell as any focused row's does.
    pub fn reveal(&mut self, row: usize, ms: u64) {
        self.scrolled(ms);
        self.rest = None;
        self.focus(Some(row), ms);
    }

    /// The selected row.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn rest_on(&mut self, row: Option<usize>, ms: u64, by_key: bool) {
        self.now = self.now.max(ms);
        if self.rest.map(|r| (r.0, r.2)) == row.map(|i| (i, by_key)) {
            return;
        }
        self.rest = row.map(|i| (i, ms, by_key));
        self.dismissed = false;
        if self.card.map(|c| c.0) != row {
            self.card = None;
        }
    }

    /// Escape: the card closes, and stays closed until the pointer or the focus moves to another row.
    pub fn escape(&mut self) {
        self.card = None;
        self.dismissed = true;
    }

    /// The host's clock at `ms`. True when the card opened or closed.
    pub fn tick(&mut self, ms: u64) -> bool {
        self.now = self.now.max(ms);
        let was = self.card;
        if let Some((i, since, k)) = self.rest {
            if self.card.is_none() && !self.dismissed && self.settled() && self.now.saturating_sub(since) >= DWELL_MS {
                self.card = Some((i, k));
            }
        }
        was != self.card
    }

    /// Row `i` is row `to[i]` now, or gone; `near` it is where what was selected goes then (BROWSER-FRESH SR1832).
    pub(crate) fn relisted(&mut self, to: &[Option<usize>], near: impl Fn(usize) -> Option<usize>) {
        self.selected = self.selected.and_then(near);
        let (now, selected) = (self.now, self.selected);
        self.rest = self.rest.and_then(|(i, since, by_key)| match to[i] {
            Some(j) => Some((j, since, by_key)),
            None => selected.filter(|_| by_key).map(|j| (j, now, true)),
        });
        self.card = self.card.and_then(|(i, by_key)| Some((to[i]?, by_key)));
    }

    /// What lies under a pointer that has not moved is another thing now: it rests on nothing until it moves (the
    /// keyboard's row is what it was).
    pub(crate) fn lift(&mut self) {
        self.rest = self.rest.filter(|r| r.2);
    }

    /// The viewport has rested [`SETTLE_MS`] (or never moved).
    pub fn settled(&self) -> bool {
        self.moved_at.map_or(true, |t| self.now.saturating_sub(t) >= SETTLE_MS)
    }

    /// The row whose card shows, and whether the keyboard's focus opened it.
    pub fn card(&self) -> Option<(usize, bool)> {
        self.card
    }

    /// The pass's asks: none until the viewport has settled, then [`asks`].
    pub fn asks(&self, rows: &[Row], mode: Mode, view: View) -> Vec<Ask> {
        if self.settled() { asks(rows, mode, view) } else { Vec::new() }
    }
}

// ---- the card of a row ----

/// The card of the row `row` (its rectangle in the view), number `i`: the usage view's words for the same thing
/// ([`card::content_of_entry`]) at the card's full width, for it is its own surface over the window, not cut by a narrow
/// pane. `bounds` is where in the view's coordinates it may stand.
pub fn row_card(i: usize, u: &Usage, facts: &Facts, path: &str, row: Rect, bounds: Rect, by_key: bool) -> Open<usize> {
    Open::new(i, card::content_of_entry(u, facts, path), card::CARD_W + 16, (row.x + row.w, row.y + row.h / 2), row, bounds, by_key)
}

/// What a face knows of its folder's sizes (BROWSER-CARD-BIG, LEDGER SR1828).
#[derive(Clone, Copy)]
pub enum Known<'a> {
    /// The folder's usage, walked to its end.
    Whole(&'a Usage),
    /// The walk is under way, or was given up: what it has counted.
    SoFar(&'a Count),
    /// The face's own words for the thing at a path (the Trash's place, MATRIX-TRASH-EMPTY SR1858).
    Says(&'a dyn Fn(&str) -> card::Content),
}

/// ONE FOLDER OF THE BROWSER (BROWSER-CARD, LEDGER SR1786): its rows, what they show, and the card. A face hands it the
/// pointer, the keyboard's row, the scroll and its clock, calls [`Pane::poll`] on its frame pass, and draws.
pub struct Pane {
    pub(crate) rows: Vec<Row>,
    pub(crate) mode: Mode,
    pub(crate) view: View,
    pub(crate) bounds: Rect,
    pub(crate) browse: Browse,
    pub(crate) card: Option<Open<usize>>,
    /// The card opened before the folder's sizes were in: its entry's facts, until it is filled with them.
    early: Option<Facts>,
    /// Where along its row the pointer last was.
    along: i32,
    /// The answers of the rows in view and of the screen ahead.
    pub(crate) pics: BTreeMap<String, Preview>,
    /// Those of them whose files changed since (BROWSER-FRESH SR1832), and the answer of a card to be put together again.
    pub(crate) stale: BTreeSet<String>,
    pub(crate) again: Option<(Preview, crate::about::About)>,
    /// Each row's picture's size in its cell ((0, 0): not known), for its place until it comes ([`crate::grid`]).
    pub(crate) shapes: Vec<(u16, u16)>,
    /// The way the view last went.
    down: bool,
    /// The view moves slower than a screen a second, by where it was a while ago.
    slow: bool,
    pace: (u64, i32),
    /// The view the last step between list and grid left.
    pub(crate) back: Option<crate::grid::Left>,
    /// What is chosen, by path (KEY-TOGGLE, LEDGER SR1916), and the row a stretch of it begins at. Where the keys are is [`Pane::selected`].
    pub(crate) chosen: BTreeSet<String>,
    pub(crate) from: Option<usize>,
    /// A key was the last to say where the keys are: then that is drawn. After a press a person knows where they are.
    keyed: bool,
}

impl Pane {
    /// `rows` in `view`; a card may stand anywhere in `bounds` (the view's own coordinates: the window around it).
    pub fn new(rows: Vec<Row>, mode: Mode, view: View, bounds: Rect) -> Pane {
        let shapes = alloc::vec![(0, 0); rows.len()];
        Pane { rows, mode, view, bounds, browse: Browse::new(), card: None, early: None, along: 0, pics: BTreeMap::new(), stale: BTreeSet::new(), again: None, shapes, down: true, slow: false, pace: (0, 0), back: None, chosen: BTreeSet::new(), from: None, keyed: false }
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn mode(&self) -> Mode {
        self.mode
    }
    pub fn view(&self) -> View {
        self.view
    }
    /// The row the keys are on.
    pub fn selected(&self) -> Option<usize> {
        self.browse.selected()
    }
    /// Row `i` is chosen.
    pub fn is_chosen(&self, i: usize) -> bool {
        self.chosen.contains(&self.rows[i].path)
    }
    /// The rows chosen, in their order.
    pub fn chosen(&self) -> Vec<usize> {
        if self.chosen.is_empty() { Vec::new() } else { (0..self.rows.len()).filter(|&i| self.is_chosen(i)).collect() }
    }
    /// How many are.
    pub fn how_many(&self) -> usize {
        self.chosen.len()
    }
    /// The keys are on row `i`, by a key, and that has to be drawn: it is not the one thing chosen.
    pub fn framed(&self, i: usize) -> bool {
        self.keyed && self.selected() == Some(i) && !(self.chosen.len() == 1 && self.is_chosen(i))
    }
    /// A person went to row `to`: by the keys, which are on it then, or by a press, and the pointer rests where it is.
    pub fn go(&mut self, to: usize, how: How, key: Option<u64>) {
        self.keyed = false;
        let rows = &self.rows;
        choose(&mut self.chosen, &mut self.from, self.browse.selected, to, how, |i| rows.get(i).map(|r| r.path.as_str()));
        match key {
            Some(ms) => {
                self.keyed = true;
                self.browse.focus(Some(to), ms);
                self.close();
            }
            None => self.browse.selected = Some(to),
        }
    }
    /// What the keys are on is chosen too, or no longer. False: they are on nothing.
    pub fn toggle(&mut self) -> bool {
        let is = self.selected().map(|at| self.go(at, How::Toggle, None)).is_some();
        self.keyed = is;
        is
    }
    /// Everything but the Trash itself, with which nothing that is done to things can be done.
    pub fn choose_all(&mut self) {
        self.chosen = self.rows.iter().filter(|r| r.name != trash_core::TRASH_DIR_NAME).map(|r| r.path.clone()).collect();
        self.browse.selected = self.browse.selected.or((!self.rows.is_empty()).then_some(0));
        self.keyed = true;
    }
    /// These too, where they are rows.
    pub(crate) fn choose_also(&mut self, paths: &[&str]) {
        let these: BTreeSet<&str> = paths.iter().map(|p| p.trim_matches('/')).collect();
        self.chosen.extend(self.rows.iter().filter(|r| these.contains(r.path.trim_matches('/'))).map(|r| r.path.clone()));
    }
    /// Nothing is chosen. False: it was no more than the one thing the keys are on.
    pub fn let_go(&mut self) -> bool {
        let more = self.chosen.len() > 1 || (!self.chosen.is_empty() && self.selected().is_none_or(|i| !self.is_chosen(i)));
        self.keyed = true;
        self.chosen.clear();
        more
    }
    /// Row `i` alone, or nothing.
    fn alone(&mut self, i: Option<usize>) {
        self.chosen = i.map(|i| self.rows[i].path.clone()).into_iter().collect();
        self.from = i;
    }
    /// The card on screen.
    pub fn card(&self) -> Option<&Open<usize>> {
        self.card.as_ref()
    }
    /// The picture that came for the row at `path`.
    pub fn picture(&self, path: &str) -> Option<&Still> {
        match self.pics.get(path) {
            Some(Preview::Still { still, .. } | Preview::Stored(still)) => Some(still),
            _ => None,
        }
    }
    /// The pointer or the keyboard rests on a row: its card will want the folder's model.
    pub fn resting(&self) -> bool {
        self.browse.rest.is_some()
    }
    /// Row `i` where the view shows it.
    pub fn row_rect(&self, i: usize) -> Rect {
        let r = item_rect(self.mode, self.view.w, i);
        Rect::new(r.x, r.y - self.view.scroll, r.w, r.h)
    }
    /// The row at a point of the view.
    pub fn row_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        if !Rect::new(0, 0, self.view.w, self.view.h).contains(x, y) {
            return None;
        }
        visible(self.mode, self.view, self.rows.len()).find(|&i| self.row_rect(i).contains(x, y))
    }

    /// The pointer is at `at` in the view (None: gone) at `ms`.
    pub fn pointer(&mut self, at: Option<(i32, i32)>, ms: u64) {
        let row = at.and_then(|p| self.row_at(p));
        self.along = at.map_or(self.along, |p| p.0);
        self.browse.pointer(row, ms);
        self.close();
    }
    /// The keyboard's focus is on `row` at `ms`.
    pub fn focus(&mut self, row: Option<usize>, ms: u64) {
        let row = row.filter(|&i| i < self.rows.len());
        self.alone(row);
        self.browse.focus(row, ms);
        self.close();
    }
    /// A press on `row`: it is the selected one. The pointer goes on resting where it is.
    pub fn select(&mut self, row: usize) {
        self.browse.selected = Some(row).filter(|&i| i < self.rows.len());
        self.alone(self.browse.selected);
    }
    pub fn scroll_to(&mut self, scroll: i32, ms: u64) {
        let was = self.view.scroll;
        if scroll != was {
            self.down = scroll > was;
        }
        // From rest: measured from here. Under way: over the last while, never over a moment too short to tell.
        if self.browse.moved_at.is_none_or(|t| ms.saturating_sub(t) >= SETTLE_MS) {
            (self.pace, self.slow) = ((ms, was), false);
        }
        let (t, gone) = (ms.saturating_sub(self.pace.0), scroll.abs_diff(self.pace.1) as u64);
        if t >= SETTLE_MS {
            self.slow = gone * 1000 <= self.view.h.max(0) as u64 * t;
            if t >= 3 * SETTLE_MS {
                self.pace = (ms, scroll);
            }
        }
        self.view.scroll = scroll;
        self.browse.scrolled(ms);
        self.close();
    }
    /// Another view opened the browser on an item ([`reveal`]).
    pub fn reveal(&mut self, at: Reveal, ms: u64) {
        self.view.scroll = at.scroll;
        self.browse.reveal(at.row, ms);
        self.alone(self.browse.selected.filter(|&i| i < self.rows.len()));
        self.close();
    }
    pub fn escape(&mut self) {
        self.browse.escape();
        self.close();
    }
    pub fn resize(&mut self, view: View, bounds: Rect) {
        let first = self.first_whole().filter(|_| self.mode == Mode::Grid).map(|i| (i, self.row_rect(i).y));
        (self.view, self.bounds) = (view, bounds);
        if let Some((i, y)) = first {
            self.view.scroll = self.scroll_for(i, y);
        }
        self.browse.scrolled(self.browse.now);
        self.close();
    }
    pub fn tick(&mut self, ms: u64) {
        self.browse.tick(ms);
    }

    /// The card goes at once when the rule closed it, or has moved on to another row.
    fn close(&mut self) {
        if self.card.as_ref().map(|c| (c.item, c.by_key)) != self.browse.card() {
            self.card = None;
            self.again = None;
        }
    }

    /// Where the card of the row at `row` opens from: the row's end, over the window beside the list; where the list leaves
    /// no room there (BROWSER-CARD-WINDOW SR1829), the pointer, or for the keyboard's row a little into the row.
    pub(crate) fn anchor(&self, row: Rect, by_key: bool) -> (i32, i32) {
        let end = row.x + row.w;
        let beside = end + card::OFFSET + card::CARD_W <= self.bounds.x + self.bounds.w;
        let into = if self.mode == Mode::Grid { row.w / 2 } else { card::BOX_W as i32 };
        (if beside { end } else if by_key { row.x + into } else { self.along }, row.y + row.h / 2)
    }

    /// THE FACE'S ONE CALL A FRAME, as [`crate::Face::poll`] is the usage view's: open the card whose time has come, ask for
    /// its preview, then for the visible rows' pictures. `known` is what the face has of the folder's sizes: a card opens
    /// with what there is, and is filled as more comes, never moving (BROWSER-CARD-BIG SR1828); `facts` is the platform's
    /// look at one entry, never following a link, once a card. True when something changed.
    pub fn poll(&mut self, known: Known, facts: &mut dyn FnMut(&str) -> Option<Facts>, previews: &mut dyn Previews) -> bool {
        let mut changed = false;
        if let (None, Some((i, by_key))) = (&self.card, self.browse.card()) {
            let path = &self.rows[i].path;
            self.early = None;
            match (facts(path), known) {
                (Some(f), Known::Whole(u)) => {
                    let row = self.row_rect(i);
                    self.card = Some(Open::new(i, card::content_of_entry(u, &f, path), card::CARD_W + 16, self.anchor(row, by_key), row, self.bounds, by_key));
                }
                (Some(f), Known::SoFar(c)) => {
                    let row = self.row_rect(i);
                    self.card = Some(Open::early(i, c, &f, path, card::CARD_W + 16, self.anchor(row, by_key), row, self.bounds, by_key));
                    self.early = Some(f);
                }
                (Some(_), Known::Says(says)) => {
                    let row = self.row_rect(i);
                    self.card = Some(Open::new(i, says(path), card::CARD_W + 16, self.anchor(row, by_key), row, self.bounds, by_key));
                }
                (None, _) => self.browse.escape(), // it is no longer there
            }
            self.resume();
            changed = self.card.is_some();
        } else if let (Some(c), Some(f)) = (&mut self.card, &self.early) {
            let path = &self.rows[c.item].path;
            match known {
                Known::Whole(u) => {
                    changed = c.fill_whole(u, f, path);
                    self.early = None;
                }
                // Figures once shown stay until there are newer ones (a face keeps only so many finished folders).
                Known::SoFar(n) if n.stopped || f.kind != matrix_core::Kind::Dir || n.of(path).is_some() => changed = c.fill(card::content_so_far(n, f, path)),
                Known::SoFar(_) | Known::Says(_) => {}
            }
        } else if let (Some(c), Known::Says(says)) = (&mut self.card, known) {
            changed = c.fill(says(&self.rows[c.item].path));
        }
        previews.pass();
        changed |= self.card.as_mut().is_some_and(|c| c.poll(previews));
        let seen = visible(self.mode, self.view, self.rows.len());
        let ahead = if self.mode == Mode::Grid { ahead(self.mode, self.view, self.rows.len(), self.down) } else { seen.end..seen.end };
        let held: BTreeSet<&str> = self.rows[seen.start.min(ahead.start)..seen.end.max(ahead.end)].iter().map(|r| r.path.as_str()).collect();
        self.pics.retain(|p, _| held.contains(p.as_str()));
        self.stale.retain(|p| held.contains(p.as_str()));
        if self.browse.settled() || self.slow {
            let now = asks_of(&self.rows, self.mode, self.view, seen);
            let mut next = asks_of(&self.rows, self.mode, self.view, ahead);
            next.truncate(MAX_ASKS - now.len());
            changed |= self.ask(now, previews);
            previews.ahead();
            self.ask(next, previews); // not on the screen: nothing to draw
        }
        changed
    }

    fn ask(&mut self, asks: Vec<(usize, Ask)>, previews: &mut dyn Previews) -> bool {
        let mut changed = false;
        for (i, ask) in asks {
            let mut stale = self.stale.contains(&ask.path);
            if let Some(a) = card::news(&ask, self.pics.get(&ask.path), &mut stale, previews) {
                changed |= a != Preview::Pending;
                self.pics.insert(ask.path.clone(), a);
            }
            if !stale {
                self.stale.remove(&ask.path);
            }
            if self.mode == Mode::Grid && self.shapes[i] == (0, 0) {
                if let Some((w, h)) = previews.size(&ask).filter(|s| (1..=ask.max_w).contains(&s.0) && (1..=ask.max_h).contains(&s.1)) {
                    self.shapes[i] = (w as u16, h as u16);
                    changed = true;
                }
            }
        }
        changed
    }
}

/// Copy a `at.w x at.h` RGBA picture (a card) onto `px` (`w x h`) at `at`, clipped.
pub fn compose(px: &mut [u8], w: i32, h: i32, at: Rect, src: &[u8]) {
    blit(px, w, h, at, src);
}

// ---- the same rule as pixels ----

/// Draw the list in `view` (`view.w x view.h` RGBA): each visible row's picture (`pic(path)`, centred, never
/// enlarged) or its glyph, its name, the selected row's band. `labels` draws the names.
pub fn paint_list(rows: &[Row], view: View, selected: Option<usize>, pic: &dyn Fn(&str) -> Option<Still>, dark: bool, labels: Option<&mut dyn Text>) -> Vec<u8> {
    let (w, h) = (view.w.max(0), view.h.max(0));
    let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
    paint_list_on(rows, view, &mut px, h, 0, &|i| (selected == Some(i), false), pic, dark, labels);
    px
}

/// The same straight into a larger picture, as [`crate::grid`]'s `paint_on` (SR1859). `is`: a row is chosen, and the keys' frame is on it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_list_on(rows: &[Row], view: View, px: &mut [u8], h: i32, down: i32, is: &dyn Fn(usize) -> (bool, bool), pic: &dyn Fn(&str) -> Option<Still>, dark: bool, mut labels: Option<&mut dyn Text>) {
    use palette_core as p;
    let w = view.w.max(0);
    fill(px, w, h, Rect::new(0, down, w, view.h), tok(p::SURFACE_SIDEBAR, dark));
    let ink = glyph_ink(dark);
    for i in visible(Mode::List, view, rows.len()) {
        let r = &rows[i];
        let mut rr = item_rect(Mode::List, w, i);
        rr.y += down - view.scroll;
        let (chosen, framed) = is(i);
        if chosen {
            fill(px, w, h, rr, tok(p::SURFACE_SUNKEN, dark));
            fill(px, w, h, Rect::new(rr.x, rr.y, 3, rr.h), rgba(p::ACCENTS[0]));
        }
        if framed {
            frame(px, w, h, rr, 1, tok(p::TEXT_PRIMARY, dark));
        }
        let mut b = list_picture(r.depth);
        b.x += rr.x;
        b.y += rr.y;
        let shown = match shows(&r.name, r.kind) {
            Shows::Picture(..) => pic(&r.path).filter(|s| s.w as i32 <= b.w && s.h as i32 <= b.h && s.rgba.len() == (s.w * s.h * 4) as usize),
            Shows::Glyph(_) => None,
        };
        match shown {
            Some(s) => {
                let at = Rect::new(b.x + (b.w - s.w as i32) / 2, b.y + (b.h - s.h as i32) / 2, s.w as i32, s.h as i32);
                blit(px, w, h, at, &s.rgba);
            }
            None => {
                let g = match shows(&r.name, r.kind) {
                    Shows::Picture(_, g) | Shows::Glyph(g) => g,
                };
                let gp = glyph_rgba(g, GLYPH, ink);
                let at = Rect::new(b.x + (b.w - GLYPH) / 2, b.y + (b.h - GLYPH) / 2, GLYPH, GLYPH);
                // The glyph's clear pixels keep the row's colour.
                for yy in 0..GLYPH {
                    for xx in 0..GLYPH {
                        let s = ((yy * GLYPH + xx) * 4) as usize;
                        let (qx, qy) = (at.x + xx, at.y + yy);
                        if gp[s + 3] == 0 || qx < 0 || qy < 0 || qx >= w || qy >= h {
                            continue;
                        }
                        let o = ((qy * w + qx) * 4) as usize;
                        px[o..o + 4].copy_from_slice(&gp[s..s + 4]);
                    }
                }
            }
        }
        if let Some(t) = labels.as_deref_mut() {
            let x = rr.x + list_name_x(r.depth);
            t.text(px, w as u32, h as u32, &r.name, x, rr.y + 18, tok(p::TEXT_PRIMARY, dark), (x, w - 4));
        }
    }
}
