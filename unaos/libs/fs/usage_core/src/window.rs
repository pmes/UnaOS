// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FILE WINDOW (BROWSER-CARD-WINDOW, LEDGER SR1829; Peter, R140: the usage screen "should integrate with the file
//! browser and be fully interactive"). CHARTER: Matrix — shared-core. One window that shows a folder as the browser's list
//! ([`Pane`]) or by size ([`Face`]), what every key and click does in it, the way between the two and back, and its
//! pixels. A face hands it [`Input`] and its clock, calls [`Window::frame`] once a frame and shows [`Window::paint`]; the
//! disk is behind [`Files`].
//!
//! | in the list | |
//! |---|---|
//! | click, Up, Down | select |
//! | double click, Enter | go into a folder; a file is opened by the program for its kind ([`Files::open`]), none by the window |
//! | Backspace, a click on the top bar | the folder around this one, this one selected |
//! | `u` | by size; the by-size view it came from, while it still shows what that opened |
//! | `g`, a click on the mark at the top bar's end | the same folder as a grid of pictures, and back ([`crate::grid`]) |
//! | Left, Right | in the grid: the thing beside |
//! | Delete | what is selected goes to the Trash ([`crate::trash`]), here and by size |
//! | Ctrl+Z ([`Key::Undo`]) | the last thing that went there comes back, up to [`trash::UNDO`] of them, here and by size |
//!
//! | by size | |
//! |---|---|
//! | the by-size view's own keys | ([`crate::face`]); `r` shows the item in the list, selected |
//! | `u`; Esc or Backspace with nothing left to close | the list, as it was left |
//!
//! **Nothing here removes a file.** Delete moves one to the Trash of [`Files::bin`], which can only take and put back; a face
//! without one answers in words ([`Files::refused`]), and so does everything else the by-size view asks to remove.
//!
//! **A card does not stay for ever.** A surface may not say that the pointer has left it, so a card goes [`LINGER_MS`] after
//! the last thing a person did and the last news in it. Moving the pointer again brings it back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::browse::{CELL, DWELL_MS, Known, Mode, Pane, ROW_H, Reveal, Row, View, compose, content_h, grid_columns, item_rect, paint_list_on};
use crate::card::Previews;
use crate::face::{self, Effect, Face, Input, Key, Panel, Text, fill, tok};
use crate::fresh::Changes;
use crate::grid;
use crate::held::Facts;
use crate::mend::{Move, Part};
use crate::model::Usage;
use crate::trash::{self, Bin, Taken};
use crate::treemap::Rect;
use crate::words;

/// The top bar (where this is), and the line at the foot when there is something to say.
pub const BAR_H: i32 = 22;
pub const NOTE_H: i32 = 20;
/// How long a card stays with nothing done and nothing new in it.
pub const LINGER_MS: u64 = 10_000;
/// Two presses this close, in one place, are a double click.
pub const TWICE_MS: u64 = 400;

/// The folder an item is in, listed, and where the item is ([`crate::browse::reveal`]).
pub struct Found {
    pub folder: String,
    pub rows: Vec<Row>,
    pub at: Reveal,
}

/// Why an item is not shown, for a person; `gone`: it is no longer there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotFound {
    pub words: String,
    pub gone: bool,
}

/// What came of opening something that is no folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// A link to this folder: go there.
    Folder(String),
    /// The line for the foot.
    Says(String),
}

/// The disk, as the window asks for it. Nothing is written through it but by [`Files::bin`]. What changes under the window it says by
/// [`Changes::since`], asked once a frame.
pub trait Files: Changes {
    /// What is in `folder`, or why not. It is the folder shown from now on: [`Files::known`] is of it.
    fn list(&mut self, folder: &str) -> Result<Vec<Row>, String>;
    /// The folder `path` is in, listed for `view` as `mode` shows it; shown from now on when found.
    fn reveal(&mut self, path: &str, mode: Mode, view: View) -> Result<Found, NotFound>;
    /// The frame pass of the folder's ONE walk, never waited for: begun the first time it is `wanted`.
    fn walk(&mut self, wanted: bool);
    /// What that walk has said.
    fn known(&self) -> Known<'_>;
    /// MATRIX-TRASH-BYSIZE (LEDGER SR1857): `f` keeps true what [`Files::known`] has of the folder's sizes, if it has them whole; false: it
    /// could not, and they are counted anew the next time they are `wanted`. A count under way when this is called did not see
    /// what happened and is not the answer either. The default, for a face that keeps none.
    fn mend(&mut self, _f: &mut dyn FnMut(&mut Usage) -> bool) {}
    /// One look at one entry, never following a link.
    fn facts(&self, path: &str) -> Option<Facts>;
    /// Open `path`, a file or a link: whoever opens its kind ([`crate::card::opener_of`]) is asked, nothing is started.
    fn open(&mut self, path: &str) -> Opened;
    /// What was heard since about the last file opened: the line for the foot, or Some(None) where all is well and the line may
    /// go. Asked once a frame.
    fn heard(&mut self) -> Option<Option<String>>;
    /// The Trash, where this face has one.
    fn bin(&mut self) -> Option<&mut dyn Bin> {
        None
    }
    /// `what` was asked for, which this window does not do: the words for it.
    fn refused(&mut self, what: &Effect) -> String;
}

/// The window.
pub struct Window {
    w: i32,
    h: i32,
    pub dark: bool,
    folder: String,
    list: Pane,
    /// The by-size view: on screen when `by_size`, else the one the list was opened from.
    size: Option<Face>,
    by_size: bool,
    /// By size was asked for before the folder's sizes were in.
    wanted: bool,
    note: Option<String>,
    now: u64,
    /// When something was last done, or last new in the card.
    quiet: u64,
    pressed: Option<(u64, i32, i32)>,
    /// What each Delete took, the last one last, and what the by-size view had counted of it.
    undo: Vec<Vec<(Taken, Option<Part>)>>,
}

fn list_view(w: i32, h: i32, scroll: i32) -> View {
    View { w, h: (h - BAR_H).max(0), scroll }
}

/// The window around the list, in the list's own coordinates: where a card may stand.
fn around(w: i32, h: i32) -> Rect {
    Rect::new(0, -BAR_H, w, h)
}

/// The mark at the top bar's end: the way to the other of list and grid.
pub fn mark(w: i32) -> Rect {
    Rect::new(w - 28, 0, 28, BAR_H - 1)
}

fn parent(folder: &str) -> Option<&str> {
    let f = folder.trim_end_matches('/');
    if f.is_empty() { None } else { Some(f) }
}

impl Window {
    /// The window on `folder`, `w x h`.
    pub fn open(files: &mut dyn Files, folder: &str, w: i32, h: i32) -> Result<Window, String> {
        let rows = files.list(folder)?;
        Ok(Window {
            w,
            h,
            dark: false,
            folder: String::from(folder),
            list: Pane::new(rows, Mode::List, list_view(w, h, 0), around(w, h)),
            size: None,
            by_size: false,
            wanted: false,
            note: None,
            now: 0,
            quiet: 0,
            pressed: None,
            undo: Vec::new(),
        })
    }
    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    /// The folder the list shows.
    pub fn folder(&self) -> &str {
        &self.folder
    }
    pub fn list(&self) -> &Pane {
        &self.list
    }
    /// The by-size view, while it is on screen.
    pub fn by_size(&self) -> Option<&Face> {
        self.size.as_ref().filter(|_| self.by_size)
    }
    /// The line at the foot.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
    /// A card is on screen.
    pub fn carded(&self) -> bool {
        self.by_size().map_or(self.list.card().is_some(), |f| f.card.is_some())
    }
    /// The window needs its clock and its frames; false: until the next input nothing changes by itself.
    pub fn waits(&self) -> bool {
        self.wanted || self.carded() || self.now.saturating_sub(self.quiet) <= DWELL_MS * 2
    }

    /// One event. True when the picture may have changed.
    pub fn input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        if let Input::Tick { ms } = ev {
            self.now = self.now.max(ms);
            return self.tick();
        }
        self.quiet = self.now;
        if let Input::Resize { w, h } = ev {
            (self.w, self.h) = (w.max(0), h.max(0));
            self.list.resize(list_view(self.w, self.h, self.list.view().scroll), around(self.w, self.h));
            if let Some(f) = &mut self.size {
                f.input(ev);
            }
            return true;
        }
        let ev = self.counted(ev);
        if !matches!(ev, Input::Move { .. } | Input::Release { .. }) {
            self.note = None;
        }
        if let Input::Key(Key::Undo, _) = ev {
            self.put_back(files);
            return true;
        }
        if self.by_size { self.size_input(ev, files) } else { self.list_input(ev, files) }
    }

    /// A press as the second of two in one place, if it is.
    fn counted(&mut self, ev: Input) -> Input {
        let Input::Press { x, y, clicks, mods } = ev else { return ev };
        let twice = self.pressed.is_some_and(|(t, px, py)| self.now.saturating_sub(t) <= TWICE_MS && (x - px).abs() <= 4 && (y - py).abs() <= 4);
        self.pressed = if twice { None } else { Some((self.now, x, y)) };
        Input::Press { x, y, clicks: if twice { 2 } else { clicks }, mods }
    }

    /// The wheel moved the list by `dy` pixels (down: more than 0).
    pub fn scroll(&mut self, dy: i32) -> bool {
        self.quiet = self.now;
        if self.by_size {
            return false;
        }
        let v = self.list.view();
        let end = (content_h(self.list.mode(), v.w, self.list.rows().len()) - v.h).max(0);
        let to = v.scroll.saturating_add(dy).clamp(0, end);
        if to != v.scroll {
            self.list.scroll_to(to, self.now);
        }
        to != v.scroll
    }

    /// A mouse's wheel turned by `notches` (down: more than 0): a row of the grid each, three of the list.
    pub fn wheel(&mut self, notches: i32) -> bool {
        self.scroll(notches * if self.list.mode() == Mode::Grid { CELL } else { 3 * ROW_H })
    }

    /// The pointer has left the window (a surface that can tell says so; else a card's time runs out).
    pub fn left(&mut self) {
        self.list.pointer(None, self.now);
        if let Some(f) = &mut self.size {
            f.input(Input::Move { x: -1, y: -1 });
            f.card = None;
        }
    }

    fn tick(&mut self) -> bool {
        if self.carded() && self.now.saturating_sub(self.quiet) >= LINGER_MS {
            self.left();
            return true;
        }
        match &mut self.size {
            Some(f) if self.by_size => {
                let was = f.card.is_some();
                f.input(Input::Tick { ms: self.now });
                was != f.card.is_some()
            }
            _ => {
                self.list.tick(self.now);
                false // its card opens in `frame`
            }
        }
    }

    fn list_input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        match ev {
            Input::Move { x, y } => {
                let had = self.list.card().is_some();
                self.list.pointer((y >= BAR_H).then_some((x, y - BAR_H)), self.now);
                return had != self.list.card().is_some();
            }
            Input::Press { x, y, .. } if mark(self.w).contains(x, y) => self.switch(),
            Input::Press { y, .. } if y < BAR_H => self.up(files),
            Input::Press { x, y, clicks, .. } => {
                let Some(row) = self.list.row_at((x, y - BAR_H)) else { return false };
                self.list.select(row);
                if clicks >= 2 {
                    self.enter(row, files);
                }
            }
            Input::Key(Key::Esc, _) => self.list.escape(),
            Input::Key(Key::Back, _) => self.up(files),
            Input::Key(Key::Enter, _) => {
                if let Some(row) = self.list.selected() {
                    self.enter(row, files);
                }
            }
            Input::Key(k @ (Key::Up | Key::Down | Key::Left | Key::Right), _) => {
                let (n, v, mode) = (self.list.rows().len(), self.list.view(), self.list.mode());
                let line = if mode == Mode::Grid { grid_columns(v.w) as usize } else { 1 };
                let to = match (k, self.list.selected()) {
                    (Key::Left | Key::Right, _) if mode == Mode::List => return false,
                    (_, None) => 0,
                    (Key::Right, Some(c)) => (c + 1).min(n.saturating_sub(1)),
                    (Key::Left, Some(c)) => c.saturating_sub(1),
                    // A row down; from the last but one, into a last row that is shorter.
                    (Key::Down, Some(c)) if c / line < n.saturating_sub(1) / line => (c + line).min(n - 1),
                    (Key::Up, Some(c)) if c >= line => c - line,
                    (_, Some(c)) => c,
                };
                if to < n {
                    self.go_to(to);
                }
            }
            Input::Key(Key::Delete, _) => {
                let Some(row) = self.list.selected() else { return false };
                let path = self.list.rows()[row].path.clone();
                self.trash(alloc::vec![path], files);
            }
            Input::Key(Key::Char('g'), _) => self.switch(),
            Input::Key(Key::Char('u'), _) => {
                if self.size.is_some() {
                    self.by_size = true;
                } else {
                    self.wanted = true;
                    self.note = Some(String::from(words::BY_SIZE_SOON));
                }
            }
            _ => return false,
        }
        true
    }

    fn size_input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        let Some(f) = &mut self.size else { return false };
        let top = f.stack.len() == 1 && f.panel == Panel::List;
        let back = match ev {
            Input::Key(Key::Char('u'), _) => true,
            Input::Key(Key::Esc, _) => top && f.card.is_none(),
            Input::Key(Key::Back, _) => top,
            Input::Press { y, .. } => top && y < BAR_H,
            _ => false,
        };
        if back {
            f.input(Input::Move { x: -1, y: -1 });
            f.card = None;
            self.by_size = false;
            if core::mem::take(&mut self.wanted) {
                self.size = None; // it was being counted again
            }
            return true;
        }
        let was = (f.hover.as_ref().map(|i| i.target), f.card.is_some());
        let asked = f.input(ev);
        let moved = matches!(ev, Input::Move { .. });
        let changed = !moved || was != (f.hover.as_ref().map(|i| i.target), f.card.is_some());
        for a in asked {
            match a {
                Effect::Reveal(path) => self.reveal(&path, files),
                Effect::Versions(_) => {} // the view shows them itself
                Effect::Trash(paths) => self.trash(paths, files),
                a => self.note = Some(files.refused(&a)),
            }
        }
        changed
    }

    /// Row `to` selected, and whole on the screen.
    fn go_to(&mut self, to: usize) {
        let (v, r) = (self.list.view(), item_rect(self.list.mode(), self.list.view().w, to));
        let scroll = v.scroll.max(r.y + r.h - v.h).min(r.y);
        if scroll != v.scroll {
            self.list.scroll_to(scroll, self.now);
        }
        self.list.focus(Some(to), self.now);
    }

    /// `paths` go to the Trash, up to the first that cannot; what was selected gives way to the thing beside it.
    fn trash(&mut self, paths: Vec<String>, files: &mut dyn Files) {
        let Some(bin) = files.bin() else {
            self.note = Some(files.refused(&Effect::Trash(paths)));
            return;
        };
        let (mut taken, mut line) = (Vec::new(), None);
        for p in &paths {
            match bin.take(p) {
                Ok(t) => taken.push(t),
                Err(why) => {
                    line = Some(trash::not_taken(p, &why));
                    break;
                }
            }
        }
        self.note = line.or_else(|| Some(trash::taken(&taken)));
        if taken.is_empty() {
            return;
        }
        let step: Vec<(Taken, Option<Part>)> = taken
            .into_iter()
            .map(|t| {
                let part = self.follow(Some(&t.path), t.now.as_deref(), &t, None, files);
                (t, part)
            })
            .collect();
        let gone: Vec<&str> = step.iter().map(|s| s.0.path.as_str()).collect();
        self.list_again(&gone, &[], files);
        self.undo.push(step);
        if self.undo.len() > trash::UNDO {
            self.undo.remove(0);
        }
    }

    /// `from` is at `to` now: the by-size view and the folder's sizes follow, by a look at each place it touched and no walk; where
    /// they cannot, they are counted anew, and what is on the screen stays until that is done. What was counted of it.
    fn follow(&mut self, from: Option<&str>, to: Option<&str>, t: &Taken, kept: Option<&Part>, files: &mut dyn Files) -> Option<Part> {
        if self.size.is_none() && matches!(files.known(), Known::SoFar(_)) {
            files.mend(&mut |_| false);
            return None;
        }
        let trash = t.now.as_deref().map(crate::card::folder_of);
        let notes = trash.map(|d| matrix_core::join(d, trash_core::INDEX));
        let places = [from.map(crate::card::folder_of), to.map(crate::card::folder_of), notes.as_deref(), to, trash.filter(|_| t.made).map(crate::card::folder_of)];
        let looked: Vec<(String, Facts)> = places.into_iter().flatten().filter_map(|p| Some((p.into(), files.facts(p)?))).collect();
        let (m, mut part) = (Move { from, to, when: t.when, made: t.made && from == Some(t.path.as_str()) }, None);
        let mut follows = |u: &mut Usage| match u.moved(m, kept, &looked) {
            Ok(p) => {
                part = part.take().or(p);
                true
            }
            Err(_) => false,
        };
        let sure = self.size.as_mut().is_none_or(|f| f.mended(&mut follows));
        files.mend(&mut follows);
        if !sure {
            self.count_again(files);
        }
        part
    }

    /// The sizes shown are no longer sure: they are counted again, those on the screen staying until then.
    fn count_again(&mut self, files: &mut dyn Files) {
        files.mend(&mut |_| false);
        if !self.by_size {
            self.size = None;
        } else if !core::mem::replace(&mut self.wanted, true) {
            self.note = Some(self.note.take().map_or(String::from(words::COUNTING_AGAIN), |n| n + " " + words::COUNTING_AGAIN));
        }
    }

    /// What the last Delete took comes back, and is selected.
    fn put_back(&mut self, files: &mut dyn Files) {
        match self.undo.pop() {
            Some(step) => self.bring_back(step, files),
            None => self.note = Some(String::from(trash::NOTHING)),
        }
    }

    /// The one way out of the Trash: `step`, the last thing first; the first of them is selected then. What cannot come stays in the
    /// Trash, and the line says where.
    fn bring_back(&mut self, mut step: Vec<(Taken, Option<Part>)>, files: &mut dyn Files) {
        let mut line = None;
        step.reverse();
        step.retain(|(t, _)| match files.bin().map_or(Err(String::from("there is no Trash here")), |b| b.put_back(t)) {
            Ok(()) => true,
            Err(why) => {
                line = Some(trash::not_back(t, &why));
                false
            }
        });
        let back: Vec<Taken> = step.iter().map(|s| s.0.clone()).collect();
        self.note = line.or_else(|| Some(trash::back(&back)));
        for (t, part) in &step {
            self.follow(t.now.as_deref(), Some(&t.path), t, part.as_ref(), files);
        }
        let Some(path) = back.last().map(|t| t.path.clone()) else { return };
        let paths: Vec<&str> = back.iter().map(|t| t.path.as_str()).collect();
        let whole = path.trim_matches('/');
        if self.by_size {
            self.list_again(&[], &paths, files);
            if let Some(f) = &mut self.size {
                f.choose(&path);
            }
            return;
        }
        if whole.rsplit_once('/').map_or("", |p| p.0) != self.folder.trim_matches('/') {
            let note = self.note.take();
            self.reveal(&path, files);
            self.note = self.note.take().or(note);
            return;
        }
        self.list_again(&[], &paths, files);
        if let Some(row) = self.list.rows().iter().position(|r| r.path.trim_matches('/') == whole) {
            self.go_to(row);
        }
    }

    /// The folder shown changed by this window's own doing: `gone` and `back` are what it did. What else is different somebody
    /// else did meanwhile, and the sizes know nothing of that.
    fn list_again(&mut self, gone: &[&str], back: &[&str], files: &mut dyn Files) {
        let Ok(rows) = files.list(&self.folder) else { return };
        let ours = |r: &&Row, what: &[&str]| what.contains(&r.path.as_str()) || r.name == trash_core::TRASH_DIR_NAME;
        let was = self.list.rows().iter().filter(|r| !ours(r, gone));
        let same = was.map(|r| &r.path).eq(rows.iter().filter(|r| !ours(r, back)).map(|r| &r.path));
        self.list.relist(rows, &[]);
        if !same {
            self.count_again(files);
        }
    }

    /// The same folder as the other of list and grid; what is selected, where the person was and the card stay.
    fn switch(&mut self) {
        self.list.switch(if self.list.mode() == Mode::List { Mode::Grid } else { Mode::List });
    }

    /// Show the item the by-size view named in the list; the view waits where it was.
    fn reveal(&mut self, path: &str, files: &mut dyn Files) {
        match files.reveal(path, self.list.mode(), list_view(self.w, self.h, 0)) {
            Ok(found) => {
                self.show(found);
                self.by_size = false;
                if let Some(f) = &mut self.size {
                    f.input(Input::Move { x: -1, y: -1 });
                    f.card = None;
                }
            }
            Err(n) => {
                if let Some(f) = self.size.as_mut().filter(|_| n.gone) {
                    f.mark_stale(path);
                }
                self.note = Some(n.words);
            }
        }
    }

    fn show(&mut self, found: Found) {
        self.folder = found.folder;
        self.list = Pane::new(found.rows, self.list.mode(), list_view(self.w, self.h, 0), around(self.w, self.h));
        self.list.reveal(found.at, self.now);
        self.wanted = false;
    }

    /// Row `row`, if it is a folder or a link to one, is the folder shown; else it is opened.
    fn enter(&mut self, row: usize, files: &mut dyn Files) {
        let r = &self.list.rows()[row];
        let mut folder = r.path.clone();
        match r.kind {
            matrix_core::Kind::Dir => {}
            matrix_core::Kind::Other => {
                self.note = Some(String::from(words::NEVER_OPENED));
                return;
            }
            _ => match files.open(&folder) {
                Opened::Folder(to) => folder = to,
                Opened::Says(line) => {
                    self.note = Some(line);
                    return;
                }
            },
        }
        match files.list(&folder) {
            Ok(rows) => {
                self.list = Pane::new(rows, self.list.mode(), list_view(self.w, self.h, 0), around(self.w, self.h));
                (self.folder, self.size, self.wanted) = (folder, None, false);
            }
            Err(why) => self.note = Some(why),
        }
    }

    /// The folder around this one, this one selected.
    fn up(&mut self, files: &mut dyn Files) {
        let Some(me) = parent(&self.folder).map(String::from) else { return };
        match files.reveal(&me, self.list.mode(), list_view(self.w, self.h, 0)) {
            Ok(found) => {
                self.size = None;
                self.show(found);
            }
            Err(n) => self.note = Some(n.words),
        }
    }

    /// THE FACE'S ONE CALL A FRAME: the folder's walk looked at, the card opened, filled and asked for, the pictures on
    /// screen asked for. Never waits. True when the picture changed.
    pub fn frame(&mut self, files: &mut dyn Files, previews: &mut dyn Previews) -> bool {
        let mut changed = false;
        if let Some(c) = files.since(&self.list.on_screen()) {
            if let Some(rows) = c.rows {
                changed = self.list.relist(rows, &c.renamed);
                if changed && !self.by_size {
                    self.size = None; // it is of the folder as it was
                }
            }
            self.list.changed(&c.files);
        }
        if let Some(line) = files.heard() {
            changed |= self.note != line;
            self.note = line;
        }
        files.walk(self.wanted || (!self.by_size && self.list.resting()));
        if self.wanted {
            match files.known() {
                Known::Whole(u) if self.by_size => {
                    if let Some(f) = &mut self.size {
                        f.mended(|old| *old = u.clone());
                        f.stale = None;
                    }
                    (self.wanted, changed) = (false, true);
                    self.note = self.note.take().map(|n| n.replace(words::COUNTING_AGAIN, "").trim_end().into()).filter(|n: &String| !n.is_empty());
                }
                Known::Whole(u) => {
                    let mut f = Face::new(u.clone(), self.w, self.h);
                    f.dark = self.dark;
                    f.input(Input::Tick { ms: self.now });
                    (self.size, self.by_size, self.wanted, self.note) = (Some(f), true, false, None);
                    self.list.pointer(None, self.now);
                    changed = true;
                }
                Known::SoFar(c) if c.stopped => {
                    (self.wanted, self.note) = (false, Some(String::from(words::STOPPED)));
                    changed = true;
                }
                Known::SoFar(_) => {}
            }
        }
        let new = match &mut self.size {
            Some(f) if self.by_size => f.poll(previews),
            _ => self.list.poll(files.known(), &mut |p| files.facts(p), previews),
        };
        if new {
            self.quiet = self.now;
        }
        changed || new
    }

    /// The window's picture, `w x h` RGBA, top row first.
    pub fn paint(&self, mut labels: Option<&mut dyn Text>) -> Vec<u8> {
        use palette_core as p;
        let (w, h, d) = (self.w, self.h, self.dark);
        let mut px = match self.by_size() {
            Some(f) => face::paint(f, labels.as_mut().map(|t| &mut **t as &mut dyn Text)),
            None => {
                let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
                let v = self.list.view();
                let words = labels.as_mut().map(|t| &mut **t as &mut dyn Text);
                match self.list.mode() {
                    Mode::List => paint_list_on(self.list.rows(), v, &mut px, h, BAR_H, self.list.selected(), &|q| self.list.picture(q).cloned(), d, words),
                    Mode::Grid => grid::paint_on(&self.list, &mut px, h, BAR_H, d, words),
                }
                fill(&mut px, w, h, Rect::new(0, 0, w, BAR_H), tok(p::SURFACE_SIDEBAR, d));
                fill(&mut px, w, h, Rect::new(0, BAR_H - 1, w, 1), tok(p::LINE_SUBTLE, d));
                grid::paint_mark(&mut px, w, h, mark(w), self.list.mode(), d);
                if let Some(t) = labels.as_mut() {
                    let keys = if self.list.mode() == Mode::List { words::LIST_KEYS } else { words::GRID_KEYS };
                    let place = if self.folder.is_empty() { String::from("This folder") } else { self.folder.clone() };
                    t.text(&mut px, w as u32, h as u32, &format!("{place} \u{b7} {keys}"), 8, 15, tok(p::TEXT_PRIMARY, d), (8, mark(w).x));
                }
                px
            }
        };
        if let Some(n) = &self.note {
            fill(&mut px, w, h, Rect::new(0, h - NOTE_H, w, NOTE_H), tok(p::SURFACE_SIDEBAR, d));
            fill(&mut px, w, h, Rect::new(0, h - NOTE_H, w, 1), tok(p::LINE_SUBTLE, d));
            if let Some(t) = labels.as_mut() {
                t.text(&mut px, w as u32, h as u32, n, 8, h - 6, tok(p::TEXT_PRIMARY, d), (8, w - 8));
            }
        }
        if let (None, Some(c)) = (self.by_size(), self.list.card()) {
            let card = c.paint(d, labels);
            compose(&mut px, w, h, Rect::new(c.rect.x, c.rect.y + BAR_H, c.rect.w, c.rect.h), &card);
        }
        px
    }
}
