// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE FILE WINDOW (BROWSER-CARD-WINDOW, LEDGER SR1829; Peter, R140: the usage screen "should integrate with the file
//! browser and be fully interactive"). CHARTER: Matrix — shared-core. One window that shows a folder as the browser's list
//! ([`Pane`]) or by size ([`Face`]), what every key and click does in it, the way between the two and back, and its
//! pixels. A face hands it [`Input`] and its clock, calls [`Window::frame`] once a frame and shows [`Window::paint`]; the
//! disk is behind [`Files`].
//!
//! What it hears and what that does is [`crate::keys`]'s table, which `?` shows; what choosing is, [`crate::choose`]'s. In short:
//!
//! | in the list | |
//! |---|---|
//! | click, Up, Down, Space, Ctrl, Shift, Ctrl+A | choose |
//! | double click, Enter | go into a folder; a file is opened by the program for its kind ([`Files::open`]), none by the window |
//! | Backspace, a click on the top bar | the folder around this one, this one selected |
//! | `u` | by size; the by-size view it came from, while it still shows what that opened |
//! | Page Up, Page Down, Home, End | a screen less one row, the first, the last; here, by size and in the Trash |
//! | `g`, a click on the mark at the top bar's end | the same folder as a grid of pictures, and back ([`crate::grid`]) |
//! | Left, Right | in the grid: the thing beside |
//! | Delete | everything chosen goes to the Trash, one step of undo ([`crate::trash`]), here and by size |
//! | `t`, a click on the bin in the top bar | the Trash as a place ([`crate::place`]), here and by size |
//! | Ctrl+C, Ctrl+X, Ctrl+V | copy and move, within this window ([`crate::carry`]) |
//! | F2, Ctrl+Shift+N | another name, a new folder ([`crate::name`]) |
//! | Ctrl+Z ([`Key::Undo`]) | the last of these is taken back, up to [`trash::UNDO`] of them, here and by size |
//!
//! | by size | |
//! |---|---|
//! | the by-size view's own keys | ([`crate::face`]); `r` shows the item in the list, selected |
//! | `u`; Esc or Backspace with nothing left to close | the list, as it was left |
//!
//! **Only one road here removes anything:** the question in the Trash's place, answered "Remove them" ([`crate::trash::Agreed`]). Delete moves a
//! thing to the Trash of [`Files::bin`]; a face without one answers in words ([`Files::refused`]), and so does everything else the
//! by-size view asks to remove.
//!
//! **A card does not stay for ever.** It goes when the pointer or the keyboard leaves the window ([`Window::person`]). A surface may
//! not say so, and a person may leave the pointer where it is: then it goes [`LINGER_MS`] after the last thing a person did and the
//! last news in it. Moving the pointer again brings it back.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::browse::{CELL, DWELL_MS, Known, Mode, Pane, ROW_H, Reveal, Row, View, compose, content_h, paint_list_on, scroll_to_show, step};
use crate::card::Previews;
use crate::carry::{Asks, Held};
use crate::choose::{How, outermost};
use crate::face::{self, Effect, Face, Input, Key, Panel, Text, fill, tok};
use crate::fresh::Changes;
use crate::grid;
use crate::held::Facts;
use crate::keys::{self, On};
use crate::mend::{Move, Part};
use crate::model::Usage;
use crate::place::{Does, Place, paint_trash_mark};
use crate::trash::{self, Bin, Emptied, Taken};
use crate::treemap::Rect;
use crate::name::{Hands, Writing};
use crate::undo::{Journal, Step};
use crate::words;

mod carrying; // MATRIX-CARRY (SR1918): Ctrl+C, Ctrl+X and Ctrl+V
mod writing; // MATRIX-RENAME (SR1917): F2 and Ctrl+Shift+N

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
    /// Another name for a thing, a new folder ([`crate::name`]), where this face may do so.
    fn hands(&mut self) -> Option<&mut dyn Hands> {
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
    undo: Journal,
    writing: Option<Writing>,
    /// What was copied or cut, the question about names that are taken, and what is under way.
    held: Option<Held>,
    new_held: bool,
    asks: Option<Asks>,
    busy: Option<carrying::Busy>,
    /// The Trash's place, while it is what is on the screen; and whether there is one to go to.
    place: Option<Place>,
    binned: bool,
    /// The sheet of the keys is up, scrolled so far.
    help: Option<i32>,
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

/// The mark of the Trash, beside it.
pub fn trash_mark(w: i32) -> Rect {
    Rect::new(w - 56, 0, 28, BAR_H - 1)
}

/// The keys that go far, for a bar that says `bar` in `room` pixels: where there is `more` than the screen holds, and room for all of it.
pub(crate) fn far_keys(bar: &str, room: i32, more: bool, t: &mut dyn Text) -> &'static str {
    if more { more_keys(bar, room, words::FAR_KEYS, t) } else { "" }
}

/// `keys` after `bar`, where there is room for all of it.
pub(crate) fn more_keys(bar: &str, room: i32, keys: &'static str, t: &mut dyn Text) -> &'static str {
    let whole = String::from(bar) + keys;
    let wide = t.width(&whole).unwrap_or(whole.chars().count() as i32 * words::CHAR_PX);
    if wide <= room { keys } else { "" }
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
            undo: Journal::default(),
            writing: None,
            held: None,
            new_held: false,
            asks: None,
            busy: None,
            place: None,
            binned: files.bin().is_some(),
            help: None,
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
        self.size.as_ref().filter(|_| self.by_size && self.place.is_none())
    }
    /// The Trash's place, while it is on screen.
    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }
    /// The sheet of the keys is over the window.
    pub fn helped(&self) -> bool {
        self.help.is_some()
    }
    /// The line at the foot.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }
    /// A card is on screen.
    pub fn carded(&self) -> bool {
        match (&self.place, self.by_size()) {
            (Some(p), _) => p.pane().card().is_some(),
            (_, Some(f)) => f.card.is_some(),
            _ => self.list.card().is_some(),
        }
    }
    /// The window needs its clock and its frames; false: until the next input nothing changes by itself.
    pub fn waits(&self) -> bool {
        self.wanted || self.busy() || self.place.as_ref().is_some_and(Place::waits) || self.carded() || self.now.saturating_sub(self.quiet) <= DWELL_MS * 2
    }

    /// One event. True when the picture may have changed.
    pub fn input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        if let Input::Tick { ms } = ev {
            self.now = self.now.max(ms);
            return self.tick();
        }
        self.quiet = self.now;
        self.binned = files.bin().is_some();
        if let Input::Resize { w, h } = ev {
            (self.w, self.h) = (w.max(0), h.max(0));
            self.list.resize(list_view(self.w, self.h, self.list.view().scroll), around(self.w, self.h));
            if let Some(f) = &mut self.size {
                f.input(ev);
            }
            if let Some(p) = &mut self.place {
                p.resize(list_view(self.w, self.h, p.pane().view().scroll), around(self.w, self.h));
            }
            return true;
        }
        let ev = self.counted(ev);
        // While it asks, nothing else is heard.
        if self.place.as_ref().is_some_and(|p| p.question().is_some()) {
            return self.place_input(ev, files);
        }
        if self.help.is_some() {
            return self.help_input(ev);
        }
        if self.writing.is_some() {
            return self.write_input(ev, files);
        }
        if self.asks.is_some() {
            return self.ask_input(ev, files);
        }
        let said = self.note.is_some();
        if !matches!(ev, Input::Move { .. } | Input::Release { .. }) {
            self.note = None;
        }
        if let Input::Key(k, m) = ev {
            if !keys::heard(self.on(), k, m) {
                return said;
            }
            if k == Key::Esc && self.busy() && !self.carded() {
                self.stop_carrying(files);
                return true;
            }
            if matches!(k, Key::Help | Key::Char('?')) {
                self.left();
                self.help = Some(0);
                return true;
            }
        }
        if let Input::Key(Key::Undo, _) = ev {
            self.put_back(files);
            return true;
        }
        if self.place.is_some() {
            return self.place_input(ev, files);
        }
        let marked = matches!(ev, Input::Press { x, y, .. } if !self.by_size && trash_mark(self.w).contains(x, y));
        if self.binned && (marked || matches!(ev, Input::Key(Key::Char('t'), _))) {
            self.go_to_trash(files);
            return true;
        }
        match ev {
            Input::Key(Key::Rename, _) => return self.write_name(files),
            Input::Key(Key::Copy, _) => return self.hold(false, files),
            Input::Key(Key::Cut, _) => return self.hold(true, files),
            Input::Key(Key::Paste, _) => {
                self.paste(files);
                return true;
            }
            Input::Key(Key::NewFolder, _) => {
                self.make_folder(files);
                return true;
            }
            _ => {}
        }
        if self.by_size { self.size_input(ev, files) } else { self.list_input(ev, files) }
    }

    /// Where the person is, for the table of the keys.
    fn on(&self) -> &'static [On] {
        match (&self.place, self.by_size()) {
            (Some(_), _) => &[On::Trash],
            (_, Some(f)) if f.panel == Panel::Candidates => &[On::Outdated, On::Size],
            (_, Some(_)) => &[On::Size],
            _ if self.list.mode() == Mode::Grid => &[On::Folder, On::Pictures],
            _ => &[On::Folder],
        }
    }

    /// The sheet: it scrolls, and goes.
    fn help_input(&mut self, ev: Input) -> bool {
        let page = self.h - BAR_H - keys::LINE;
        match ev {
            Input::Key(Key::Esc | Key::Help | Key::Char('?'), _) | Input::Press { .. } => self.help = None,
            Input::Key(Key::Up, _) => return self.scroll(-keys::LINE),
            Input::Key(Key::Down, _) => return self.scroll(keys::LINE),
            Input::Key(Key::PageUp, _) => return self.scroll(-page),
            Input::Key(Key::PageDown, _) => return self.scroll(page),
            Input::Key(Key::Home, _) => return self.scroll(-i32::MAX),
            Input::Key(Key::End, _) => return self.scroll(i32::MAX),
            _ => return false,
        }
        true
    }

    /// The Trash's place, over what is on the screen; that is there again when it is left.
    fn go_to_trash(&mut self, files: &mut dyn Files) {
        match files.bin().map(|b| b.things()) {
            Some(Ok(things)) => {
                self.left();
                self.place = Some(Place::new(things, list_view(self.w, self.h, 0), around(self.w, self.h)));
            }
            Some(Err(why)) => self.note = Some(format!("The Trash cannot be shown: {why}.")),
            None => {}
        }
    }

    fn place_input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        let (size, now) = ((self.w, self.h), self.now);
        let Some(p) = &mut self.place else { return false };
        match p.input(ev, size, now) {
            Does::Here(changed) => return changed,
            Does::Leave => self.place = None,
            Does::Says(line) => self.note = Some(line.into()),
            Does::Back(all) => {
                let things: Vec<(Taken, String)> = all.iter().map(|&i| &p.things()[i]).filter(|t| !t.taken.path.is_empty()).map(|t| (t.taken.clone(), t.at.clone())).collect();
                let lost = all.len() - things.len();
                // What each holds, where this window's tree does not reach it: from the counted Trash.
                let trees = files.bin().map(|b| b.sizes().trees).unwrap_or_default();
                let step: Vec<_> = things.into_iter().map(|(t, at)| (t, trees.iter().find_map(|u| Part::from_tree(u, &at)))).collect();
                if !step.is_empty() {
                    self.bring_back(step, files);
                }
                if lost > 0 {
                    self.note = Some(trash::partly(self.note.as_deref().unwrap_or(""), &trash::nowhere(lost), 0));
                }
            }
            Does::Empty(yes) => match files.bin().map(|b| b.empty(yes)) {
                Some(Ok(())) => {
                    p.emptying = true;
                    self.note = Some(trash::EMPTYING.into());
                }
                Some(Err(why)) => self.note = Some(format!("Nothing was removed: {why}.")),
                None => {}
            },
        }
        true
    }

    /// The Trash's place shows what is in it now; the steps of undo whose thing is no longer there go.
    fn trash_again(&mut self, files: &mut dyn Files) {
        let Some(p) = &mut self.place else { return };
        if let Some(Ok(things)) = files.bin().map(|b| b.things()) {
            p.again(things);
        }
    }

    /// The Trash was emptied, or some of it: everything that shows it follows.
    fn after_empty(&mut self, e: &Emptied, files: &mut dyn Files) {
        let unread = if matches!(e, Emptied::Done(_)) { files.bin().map_or(0, |b| b.unread()) } else { 0 };
        self.note = Some(trash::emptied(e) + &trash::kept(unread));
        let had: Vec<Taken> = self.place.as_ref().map_or(Vec::new(), |p| p.things().iter().map(|t| t.taken.clone()).collect());
        if let Some(p) = &mut self.place {
            p.emptying = false;
        }
        self.trash_again(files);
        if *e == Emptied::Changed {
            if let Some(p) = &mut self.place {
                p.asking = !p.things().is_empty();
            }
            return;
        }
        let stays = |t: &Taken| self.place.as_ref().is_some_and(|p| p.things().iter().any(|x| (&x.taken.home, &x.taken.name) == (&t.home, &t.name)));
        let gone: Vec<Taken> = had.into_iter().filter(|t| !stays(t)).collect();
        self.undo.forget(|t| gone.iter().any(|g| (&g.home, &g.name) == (&t.home, &t.name)));
        let mut dirs: Vec<&str> = gone.iter().filter_map(|t| t.now.as_deref()).map(crate::card::folder_of).collect();
        dirs.sort();
        dirs.dedup();
        if self.size.is_none() && matches!(files.known(), Known::SoFar(_)) {
            files.mend(&mut |_| false);
        } else if matches!(e, Emptied::Done(_)) {
            for dir in dirs {
                let places = [String::from(dir), matrix_core::join(dir, trash_core::INDEX)];
                let looked: Vec<(String, Facts)> = places.into_iter().filter_map(|p| files.facts(&p).map(|f| (p, f))).collect();
                let mut follows = |u: &mut Usage| u.emptied(dir, &looked).is_ok();
                let sure = self.size.as_mut().is_none_or(|f| f.mended(&mut follows));
                files.mend(&mut follows);
                if !sure {
                    self.count_again(files);
                }
            }
        } else if !dirs.is_empty() {
            self.count_again(files); // which of it is gone, and how much that was, only a walk says
        }
        let gone: Vec<&str> = gone.iter().filter_map(|t| t.now.as_deref()).collect();
        self.list_again(&gone, &[], files);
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
        if let Some(at) = self.help.filter(|_| self.place.as_ref().is_none_or(|p| p.question().is_none())) {
            let to = at.saturating_add(dy).clamp(0, keys::end(self.w, self.h, BAR_H));
            self.help = Some(to);
            return to != at;
        }
        if let Some(p) = &mut self.place {
            return p.question().is_none() && p.scroll(dy, self.now);
        }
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
        self.scroll(notches * if self.list.mode() == Mode::Grid && self.place.is_none() { CELL } else { 3 * ROW_H })
    }

    /// SURFACE-LEAVE (LEDGER SR1836): how the person has the window now, at each change of it: it can be seen at all, it has the keyboard,
    /// the pointer is over it. A card goes with the pointer or the keyboard. What is shown is kept true while it can be seen, with
    /// or without the keyboard: a window beside the one a person works in is still read. True when the picture may have changed.
    pub fn person(&mut self, seen: bool, focused: bool, pointer: bool, files: &mut dyn Files) -> bool {
        files.looking(seen);
        let marked = |w: &Window| w.carded() || w.by_size().is_some_and(|f| f.hover.is_some());
        let was = marked(self);
        if !(seen && focused && pointer) {
            self.left();
        }
        was != marked(self)
    }

    /// The pointer has left the window (a surface that can tell says so; else a card's time runs out).
    pub fn left(&mut self) {
        if let Some(p) = &mut self.place {
            p.left(self.now);
        }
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
        if let Some(p) = &mut self.place {
            p.tick(self.now);
            return false;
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
            Input::Press { x, y, clicks, mods } => {
                let Some(row) = self.list.row_at((x, y - BAR_H)) else { return false };
                self.list.go(row, How::click(mods), None);
                if clicks >= 2 {
                    self.enter(row, files);
                }
            }
            Input::Key(Key::Esc, _) => {
                if self.list.card().is_none() {
                    self.list.let_go();
                }
                self.list.escape();
            }
            Input::Key(Key::All, _) => self.list.choose_all(),
            Input::Key(Key::Char(' '), _) => return self.list.toggle(),
            Input::Key(Key::Back, _) => self.up(files),
            Input::Key(Key::Enter, _) => {
                if let Some(row) = self.list.selected() {
                    self.enter(row, files);
                }
            }
            Input::Key(k @ (Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End), mods) => {
                let (mode, v, n) = (self.list.mode(), self.list.view(), self.list.rows().len());
                match step(k, self.list.selected(), n, mode, v) {
                    Some(to) => self.go_to(to, How::key(mods)),
                    None => return mode == Mode::Grid || matches!(k, Key::Up | Key::Down),
                }
            }
            Input::Key(Key::Delete, _) => {
                if self.list.selected().is_none() {
                    return false;
                }
                let paths: Vec<String> = self.list.chosen().iter().map(|&i| self.list.rows()[i].path.clone()).collect();
                if paths.is_empty() {
                    self.note = Some(words::NOTHING_CHOSEN.into());
                } else {
                    self.trash(paths, files);
                }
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
            Input::Key(Key::Esc, _) => top && f.card.is_none() && !f.more_chosen(),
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
        if matches!(ev, Input::Key(Key::Delete, _)) && asked.is_empty() && f.selected.is_empty() && f.panel == Panel::List && f.on_a_thing() {
            self.note = Some(words::NOTHING_CHOSEN.into());
        }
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

    /// The keys on row `to`, and it whole on the screen; what is chosen then `how` says.
    fn go_to(&mut self, to: usize, how: How) {
        let (v, scroll) = (self.list.view(), scroll_to_show(self.list.mode(), self.list.view(), to));
        if scroll != v.scroll {
            self.list.scroll_to(scroll, self.now);
        }
        self.list.go(to, how, Some(self.now));
    }

    /// `paths` go to the Trash in one step, up to the first that cannot; what was selected gives way to the thing beside it.
    fn trash(&mut self, paths: Vec<String>, files: &mut dyn Files) {
        let paths = outermost(paths);
        let Some(bin) = files.bin() else {
            self.note = Some(files.refused(&Effect::Trash(paths)));
            return;
        };
        let (taken, why) = bin.take_all(&paths);
        let went = if taken.is_empty() { String::new() } else { trash::taken(&taken) };
        self.note = Some(match why {
            Some(why) => trash::partly(&went, &trash::not_taken(&paths[taken.len()], &why), paths.len() - taken.len() - 1),
            None => went,
        });
        if taken.is_empty() {
            return;
        }
        let gone: Vec<_> = taken.iter().map(|t| (Some(t.path.as_str()), t.now.as_deref(), t, None)).collect();
        let parts = self.follow(&gone, files);
        let step: Vec<(Taken, Option<Part>)> = taken.into_iter().zip(parts).collect();
        let gone: Vec<&str> = step.iter().map(|s| s.0.path.as_str()).collect();
        self.list_again(&gone, &[], files);
        self.undo.push(Step::ToTrash(step));
    }

    /// Each of these, `from`, `to`, is at `to` now: the by-size view and the folder's sizes follow, by a look at each place they touched and no
    /// walk; where they cannot, they are counted anew, and what is on the screen stays until that is done. What was counted of each.
    fn follow(&mut self, moves: &[(Option<&str>, Option<&str>, &Taken, Option<&Part>)], files: &mut dyn Files) -> Vec<Option<Part>> {
        let mut parts: Vec<Option<Part>> = alloc::vec![None; moves.len()];
        if self.size.is_none() && matches!(files.known(), Known::SoFar(_)) {
            files.mend(&mut |_| false);
            return parts;
        }
        let around = crate::card::folder_of;
        let look = |p: &str| Some((String::from(p), files.facts(p)?));
        // Each thing where it is now, and the folder of a Trash made for it; then the places they share, once.
        let own: Vec<Vec<(String, Facts)>> = moves
            .iter()
            .map(|&(_, to, t, _)| {
                let made = t.now.as_deref().map(around).filter(|_| t.made);
                [to, made, made.map(around)].into_iter().flatten().filter_map(look).collect()
            })
            .collect();
        let mut shared: Vec<String> = Vec::new();
        for &(from, to, t, _) in moves {
            let trash = t.now.as_deref().map(around);
            shared.extend([from.map(around), to.map(around), trash].into_iter().flatten().map(String::from));
            shared.extend(trash.map(|d| matrix_core::join(d, trash_core::INDEX)));
        }
        shared.sort();
        shared.dedup();
        shared.retain(|p| !own.iter().flatten().any(|o| o.0 == *p));
        let shared: Vec<(String, Facts)> = shared.iter().filter_map(|p| look(p)).collect();
        let mut follows = |u: &mut Usage| {
            u.moved_all(&shared, |u| {
                let mut sure = true;
                for (k, &(from, to, t, kept)) in moves.iter().enumerate() {
                    let m = Move { from, to, when: t.when, made: t.made && from == Some(t.path.as_str()) };
                    match u.moved(m, kept, &own[k]) {
                        Ok(p) => parts[k] = parts[k].take().or(p),
                        Err(_) => sure = false,
                    }
                }
                sure
            })
        };
        let sure = self.size.as_mut().is_none_or(|f| f.mended(&mut follows));
        files.mend(&mut follows);
        if !sure {
            self.count_again(files);
        }
        parts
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

    /// The last step the other way; what it was about is selected.
    fn put_back(&mut self, files: &mut dyn Files) {
        if self.busy() {
            self.note = Some(crate::carry::STILL.into());
            return;
        }
        match self.undo.pop() {
            Some(Step::ToTrash(step)) => self.bring_back(step, files),
            Some(Step::Renamed { from, to, id }) => self.call_again(&from, &to, id, files),
            Some(Step::Carried { moved, copied, originals }) => self.uncarry(moved, copied, originals, files),
            Some(Step::Made { path, id }) => self.unmake(&path, id, files),
            None => self.note = Some(String::from(trash::NOTHING)),
        }
    }

    /// The one way out of the Trash, by Ctrl+Z and from its place: `step`, the last thing first; the first of them is selected then. What
    /// cannot come stays in the Trash, and the line says where.
    fn bring_back(&mut self, mut step: Vec<(Taken, Option<Part>)>, files: &mut dyn Files) {
        let (mut line, mut stay) = (None, 0);
        step.reverse();
        let all: Vec<Taken> = step.iter().map(|s| s.0.clone()).collect();
        let mut not = files.bin().map_or_else(|| all.iter().map(|_| Some(String::from("there is no Trash here"))).collect(), |b| b.put_all(&all)).into_iter();
        step.retain(|(t, _)| match not.next().flatten() {
            None => true,
            Some(why) => {
                line.get_or_insert_with(|| trash::not_back(t, &why));
                stay += 1;
                false
            }
        });
        let back: Vec<Taken> = step.iter().map(|s| s.0.clone()).collect();
        let came = if back.is_empty() { String::new() } else { trash::back(&back) };
        self.note = Some(line.as_ref().map_or(came.clone(), |not| trash::partly(&came, not, stay - 1)));
        let came: Vec<_> = step.iter().map(|(t, part)| (t.now.as_deref(), Some(t.path.as_str()), t, part.as_ref())).collect();
        self.follow(&came, files);
        let Some(path) = back.last().map(|t| t.path.clone()) else { return };
        let paths: Vec<&str> = back.iter().map(|t| t.path.as_str()).collect();
        let whole = path.trim_matches('/');
        if self.place.is_some() {
            // The person stays in the Trash; what is behind it is true when they leave.
            // It may be a thing whose step is still to be undone.
            self.undo.forget(|t| back.iter().any(|b| (&b.home, &b.name) == (&t.home, &t.name)));
            if let ([one], None) = (&back[..], line) {
                self.note = Some(trash::back_in(one));
            }
            self.list_again(&[], &paths, files);
            self.trash_again(files);
            return;
        }
        if self.by_size {
            self.list_again(&[], &paths, files);
            if let Some(f) = &mut self.size {
                f.choose(&path);
                f.choose_also(&paths);
            }
            return;
        }
        if whole.rsplit_once('/').map_or("", |p| p.0) != self.folder.trim_matches('/') {
            let note = self.note.take();
            self.reveal(&path, files);
            self.list.choose_also(&paths);
            self.note = self.note.take().or(note);
            return;
        }
        self.list_again(&[], &paths, files);
        if let Some(row) = self.list.rows().iter().position(|r| r.path.trim_matches('/') == whole) {
            self.go_to(row, How::Alone);
            self.list.choose_also(&paths);
        }
    }

    /// The folder shown changed by this window's own doing: `gone` and `back` are what it did. What else is different somebody
    /// else did meanwhile, and the sizes know nothing of that.
    fn list_again(&mut self, gone: &[&str], back: &[&str], files: &mut dyn Files) {
        self.list_as(gone, back, &[], files);
    }

    /// The same, `names` being what has another name now.
    fn list_as(&mut self, gone: &[&str], back: &[&str], names: &[(String, String)], files: &mut dyn Files) {
        let Ok(rows) = files.list(&self.folder) else { return };
        let rows = self.whole(rows);
        let ours = |r: &&Row, what: &[&str]| what.contains(&r.path.as_str()) || r.name == trash_core::TRASH_DIR_NAME;
        let was = self.list.rows().iter().filter(|r| !ours(r, gone));
        let same = was.map(|r| &r.path).eq(rows.iter().filter(|r| !ours(r, back)).map(|r| &r.path));
        self.list.relist(rows, names);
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
        self.list = Pane::new(self.whole(found.rows), self.list.mode(), list_view(self.w, self.h, 0), around(self.w, self.h));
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
                self.list = Pane::new(self.whole(rows), self.list.mode(), list_view(self.w, self.h, 0), around(self.w, self.h));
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
        let mut changed = core::mem::replace(&mut self.binned, files.bin().is_some()) != self.binned;
        if let Some(e) = files.bin().and_then(|b| b.emptied()) {
            self.after_empty(&e, files);
            changed = true;
        }
        if let Some(c) = files.since(&self.list.on_screen()) {
            if let Some(rows) = c.rows {
                let rows = self.whole(rows);
                changed = self.list.relist(rows, &c.renamed);
                if changed && !self.by_size {
                    self.size = None; // it is of the folder as it was
                }
            }
            self.list.changed(&c.files);
        }
        changed |= self.still_written();
        changed |= self.carried(files);
        if let Some(line) = files.heard() {
            changed |= self.note != line;
            self.note = line;
        }
        files.walk(self.wanted || (!self.by_size && self.place.is_none() && self.list.resting()));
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
                Known::SoFar(_) | Known::Says(_) => {}
            }
        }
        let new = match (&mut self.place, &mut self.size) {
            (Some(p), _) => files.bin().is_some_and(|b| p.poll(b.sizes(), previews)),
            (_, Some(f)) if self.by_size => f.poll(previews),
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
        let asks = self.asks.is_some() || self.place.as_ref().is_some_and(|p| p.question().is_some());
        if let Some(at) = self.help.filter(|_| !asks) {
            return keys::paint(w, h, BAR_H, at, d, labels);
        }
        let mut px = match (&self.place, self.by_size()) {
            (Some(p), _) => {
                let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
                p.paint(&mut px, w, h, d, labels.as_mut().map(|t| &mut **t as &mut dyn Text));
                px
            }
            (_, Some(f)) => face::paint(f, labels.as_mut().map(|t| &mut **t as &mut dyn Text)),
            _ => {
                let mut px = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
                let v = self.list.view();
                let words = labels.as_mut().map(|t| &mut **t as &mut dyn Text);
                match self.list.mode() {
                    Mode::List => paint_list_on(self.list.rows(), v, &mut px, h, BAR_H, &|i| (self.list.is_chosen(i), self.list.framed(i)), &|q| self.list.picture(q).cloned(), d, words),
                    Mode::Grid => grid::paint_on(&self.list, &mut px, h, BAR_H, d, words),
                }
                fill(&mut px, w, h, Rect::new(0, 0, w, BAR_H), tok(p::SURFACE_SIDEBAR, d));
                fill(&mut px, w, h, Rect::new(0, BAR_H - 1, w, 1), tok(p::LINE_SUBTLE, d));
                grid::paint_mark(&mut px, w, h, mark(w), self.list.mode(), d);
                let mut end = mark(w).x;
                if self.binned {
                    paint_trash_mark(&mut px, w, h, trash_mark(w), false, d);
                    end = trash_mark(w).x;
                }
                if let Some(t) = labels.as_mut() {
                    let keys = if self.list.mode() == Mode::List { words::LIST_KEYS } else { words::GRID_KEYS };
                    let place = if self.folder.is_empty() { String::from("This folder") } else { self.folder.clone() };
                    let chosen = if self.list.how_many() > 1 { words::chosen(self.list.how_many()) + face::SEP } else { String::new() };
                    let mut bar = format!("{place} \u{b7} {chosen}{keys}{}", if self.binned { words::TRASH_KEY } else { "" });
                    bar.push_str(more_keys(&bar, end - 8, words::HELP_KEY, *t));
                    bar.push_str(far_keys(&bar, end - 8, content_h(self.list.mode(), v.w, self.list.rows().len()) > v.h, *t));
                    t.text(&mut px, w as u32, h as u32, &bar, 8, 15, tok(p::TEXT_PRIMARY, d), (8, end));
                }
                px
            }
        };
        if let Some(n) = self.note.as_ref().or(self.busy_line()).filter(|_| !asks) {
            fill(&mut px, w, h, Rect::new(0, h - NOTE_H, w, NOTE_H), tok(p::SURFACE_SIDEBAR, d));
            fill(&mut px, w, h, Rect::new(0, h - NOTE_H, w, 1), tok(p::LINE_SUBTLE, d));
            if let Some(t) = labels.as_mut() {
                t.text(&mut px, w as u32, h as u32, n, 8, h - 6, tok(p::TEXT_PRIMARY, d), (8, w - 8));
            }
        }
        self.paint_asks(&mut px, labels.as_mut().map(|t| &mut **t as &mut dyn Text));
        self.paint_writing(&mut px, labels.as_mut().map(|t| &mut **t as &mut dyn Text));
        let card = match (&self.place, self.by_size()) {
            (Some(p), _) => p.pane().card(),
            (_, Some(_)) => None,
            _ => self.list.card(),
        };
        if let Some(c) = card {
            let card = c.paint(d, labels);
            compose(&mut px, w, h, Rect::new(c.rect.x, c.rect.y + BAR_H, c.rect.w, c.rect.h), &card);
        }
        px
    }
}
