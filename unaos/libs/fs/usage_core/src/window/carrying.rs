// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CTRL+C, CTRL+X, CTRL+V IN THE FILE WINDOW (MATRIX-CARRY, LEDGER SR1918). CHARTER: Matrix — shared-core. What was cut or copied is the window's own to know. It is
//! put into the folder shown: at once where every name is free, else after one question for the lot. The face does it and is asked once a frame
//! how far it is; meanwhile the window goes on.

use super::*;
use crate::carry::{self, Asks, Carrying, Ended, Give, HALF, Held, Plan, Went};
use crate::face::rgba;
use crate::mend::within;
use crate::name::NOT_HERE;
use crate::place::{answers, paint_question};
use crate::undo::Step;

fn in_trash(path: &str) -> bool {
    path.split('/').any(|c| c == trash_core::TRASH_DIR_NAME)
}

/// A lot under way: what the foot says of it, and, where it takes a step back, what was already done of that.
pub(super) struct Busy {
    line: String,
    back: Option<String>,
}

impl Window {
    /// Something is being copied or moved.
    pub fn busy(&self) -> bool {
        self.busy.is_some()
    }
    /// The question about names that are taken.
    pub fn asks(&self) -> Option<&Asks> {
        self.asks.as_ref()
    }
    /// What was copied or cut here, while it is held.
    pub fn held(&self) -> Option<&Held> {
        self.held.as_ref()
    }
    /// The same, once, right after it was taken up: for a face's clipboard.
    pub fn just_held(&mut self) -> Option<&Held> {
        if core::mem::take(&mut self.new_held) { self.held.as_ref() } else { None }
    }
    /// The person has copied something else since, in another program: what is held here is not what they mean now. True: there was
    /// something, and Ctrl+V would have been heard.
    pub fn held_no_more(&mut self) -> bool {
        let hears = self.writing.is_none() && self.asks.is_none() && self.help.is_none() && self.place.is_none();
        if !hears || self.held.is_none() {
            return false;
        }
        self.held = None;
        self.note = Some(carry::OTHERS.into());
        true
    }
    pub(super) fn busy_line(&self) -> Option<&String> {
        self.busy.as_ref().map(|b| &b.line)
    }
    pub(super) fn stop_carrying(&mut self, files: &mut dyn Files) {
        if let Some(h) = files.hands() {
            h.stop();
        }
        self.note = Some(carry::STOPPING.into());
    }

    /// Ctrl+C, Ctrl+X: everything chosen is held, by path and number.
    pub(super) fn hold(&mut self, cut: bool, files: &mut dyn Files) -> bool {
        let (paths, on): (Vec<String>, bool) = match self.by_size() {
            Some(f) => (f.selected.iter().cloned().collect(), f.on_a_thing()),
            None => (self.list.chosen().iter().map(|&i| self.list.rows()[i].path.clone()).collect(), self.list.selected().is_some()),
        };
        if paths.is_empty() {
            self.note = on.then(|| words::NOTHING_CHOSEN.into());
            return on;
        }
        if paths.iter().any(|p| in_trash(p)) {
            self.note = Some(carry::FROM_TRASH.into());
            return true;
        }
        let things: Vec<(String, u64)> = outermost(paths).into_iter().filter_map(|p| files.facts(&p).map(|f| (p, f.id))).collect();
        let held = Held { cut, things };
        self.note = Some(if held.things.is_empty() { carry::ALL_GONE.into() } else { carry::held(&held) });
        self.held = Some(held).filter(|h| !h.things.is_empty());
        self.new_held = true;
        true
    }

    /// Ctrl+V: into the folder shown.
    pub(super) fn paste(&mut self, files: &mut dyn Files) {
        let folder = String::from(self.by_size().and_then(|f| f.level_path()).unwrap_or(&self.folder));
        let Some(h) = self.held.clone() else {
            self.note = Some(carry::HOLDS_NOTHING.into());
            return;
        };
        let no = if self.busy() {
            Some(carry::STILL.into())
        } else if in_trash(&folder) {
            Some(carry::INTO_TRASH.into())
        } else {
            h.things.iter().find(|(p, _)| within(&folder, p)).map(|(p, _)| carry::into_itself(p))
        };
        if no.is_some() {
            self.note = no;
            return;
        }
        let beside = |p: &str| crate::card::folder_of(p).trim_matches('/') == folder.trim_matches('/');
        let mut what = Vec::new();
        for (path, id) in &h.things {
            if h.cut && beside(path) {
                continue; // it is there
            }
            // One that has gone, or is another now, is the face's to say, with the others.
            let dir = files.facts(path).is_some_and(|f| f.kind == matrix_core::Kind::Dir);
            what.push(Plan { from: path.clone(), id: *id, dir, beside: beside(path) });
        }
        if what.is_empty() {
            self.note = Some(carry::HERE_ALREADY.into());
            return;
        }
        let asks = carry::plan(what, &folder, h.cut, &mut |n| files.facts(&matrix_core::join(&folder, n)).is_some());
        if asks.gives.iter().any(|g| g.1) {
            self.left();
            self.asks = Some(asks);
        } else {
            self.begin(asks.answered(), None, files);
        }
    }

    fn begin(&mut self, gives: Vec<Give>, back: Option<String>, files: &mut dyn Files) {
        if gives.is_empty() {
            self.note = Some(carry::NOTHING_DONE.into());
            return;
        }
        match files.hands().map_or(Err(NOT_HERE.into()), |h| h.carry(gives)) {
            Ok(()) => {
                self.note = None;
                self.busy = Some(Busy { line: carry::so_far(&Carrying::Counting { things: 0, bytes: 0 }), back });
            }
            Err(why) => self.note = Some(alloc::format!("{}: {why}.", carry::NOTHING_DONE.trim_end_matches('.'))),
        }
    }

    pub(super) fn ask_input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        let Some(a) = &mut self.asks else { return false };
        let go = match ev {
            Input::Key(Key::Left | Key::Right, _) => {
                a.skip = matches!(ev, Input::Key(Key::Right, _));
                return true;
            }
            Input::Key(Key::Enter, _) => true,
            Input::Key(Key::Esc, _) => false,
            Input::Press { x, y, .. } => {
                let (keep, skip) = answers(self.h);
                a.skip = skip.contains(x, y);
                keep.contains(x, y) || a.skip
            }
            _ => return false,
        };
        match self.asks.take() {
            Some(a) if go => self.begin(a.answered(), None, files),
            _ => self.note = Some(carry::NOTHING_DONE.into()),
        }
        true
    }

    pub(super) fn paint_asks(&self, px: &mut [u8], t: Option<&mut dyn Text>) {
        if let Some(a) = &self.asks {
            paint_question(px, self.w, self.h, self.dark, &a.words, [carry::KEEP, carry::SKIP], a.skip, rgba(palette_core::ACCENTS[0]), t);
        }
    }

    /// The frame's look at what is under way. True: something is different.
    pub(super) fn carried(&mut self, files: &mut dyn Files) -> bool {
        let Some(b) = &mut self.busy else { return false };
        match files.hands().and_then(|h| h.carried()) {
            Some(Carrying::Ended(e)) => {
                let back = self.busy.take().and_then(|b| b.back);
                self.has_ended(e, back, files);
                true
            }
            Some(c) => {
                let line = carry::so_far(&c);
                core::mem::replace(&mut b.line, line) != b.line
            }
            None => {
                self.busy = None;
                true
            }
        }
    }

    /// THE ONE PLACE that says what becomes of the originals of a move to another disk (a question put to Peter): they go to their own disk's Trash,
    /// so that nothing but its question removes them, and Ctrl+Z has them.
    fn originals(&mut self, paths: &[String], files: &mut dyn Files) -> (Vec<Taken>, Option<String>) {
        files.bin().map_or_else(|| (Vec::new(), Some("there is no Trash here".into())), |b| b.take_all(paths))
    }

    fn has_ended(&mut self, e: Ended, back: Option<String>, files: &mut dyn Files) {
        let left: Vec<&Went> = e.went.iter().filter(|w| w.leaves).collect();
        let paths: Vec<String> = left.iter().map(|w| w.from.clone()).collect();
        let (taken, why) = if paths.is_empty() { (Vec::new(), None) } else { self.originals(&paths, files) };
        let bytes = left[..taken.len()].iter().map(|w| w.bytes).sum();
        // The sizes: what was renamed, what is new, what is in a Trash.
        let none = Taken::default();
        let mut moves: Vec<(Option<&str>, Option<&str>, &Taken, Option<&Part>)> = Vec::new();
        for w in &e.went {
            moves.push(if w.itself { (Some(&w.from), Some(&w.to), &none, None) } else { (None, Some(&w.to), &none, w.part.as_ref()) });
        }
        moves.extend(taken.iter().map(|t| (Some(t.path.as_str()), t.now.as_deref(), t, None)));
        if !moves.is_empty() {
            let parts = self.follow(&moves, files);
            let originals: Vec<(Taken, Option<Part>)> = taken.iter().cloned().zip(parts.into_iter().skip(e.went.len())).collect();
            let id = |w: &&Went| (w.from.clone(), w.to.clone(), w.id);
            if back.is_none() {
                self.undo.push(Step::Carried { moved: e.went.iter().filter(|w| w.itself).map(|w| id(&w)).collect(), copied: e.went.iter().filter(|w| !w.itself).map(|w| (w.to.clone(), w.id)).collect(), originals });
            }
        }
        // The list, where the person is now: it may be in something that has moved.
        if let Some(w) = e.went.iter().find(|w| w.itself && within(&self.folder, &w.from)) {
            self.has_moved(&w.from, &w.to, files);
        }
        let gone: Vec<&str> = e.went.iter().filter(|w| w.itself).map(|w| w.from.as_str()).chain(taken.iter().map(|t| t.path.as_str())).collect();
        let came: Vec<&str> = e.went.iter().map(|w| w.to.as_str()).collect();
        self.list_as(&gone, &came, &[], files);
        self.trash_again(files);
        if let Some(first) = came.first() {
            if let Some(f) = self.size.as_mut().filter(|_| self.by_size) {
                f.choose(first);
                f.choose_also(&came);
            } else if let Some(i) = self.list.rows().iter().position(|r| r.path == *first) {
                self.go_to(i, How::Alone);
                self.list.choose_also(&came);
            }
        }
        if let Some(h) = &mut self.held {
            // What was moved is where it is; what was copied can be copied again.
            h.things.retain(|(p, _)| !(h.cut && e.went.iter().any(|w| w.from == *p)));
            if h.things.is_empty() {
                self.held = None;
            }
        }
        let folder = e.went.first().map_or("", |w| crate::card::folder_of(&w.to));
        let said = carry::ended(&e, folder, back.is_some(), (!taken.is_empty()).then_some((taken.len(), bytes)));
        let said = match why {
            Some(why) => trash::partly(&said, &carry::stays_too(&paths[taken.len()], &why), paths.len() - taken.len() - 1),
            None => said,
        };
        self.note = Some(match back.filter(|b| !b.is_empty()) {
            Some(b) => b + " " + &said,
            None => said,
        });
    }

    /// Ctrl+Z of a lot: the copies go to the Trash, the originals another disk has in its Trash come back, and what was moved moves back.
    pub(super) fn uncarry(&mut self, moved: Vec<(String, String, u64)>, copied: Vec<(String, u64)>, originals: Vec<(Taken, Option<Part>)>, files: &mut dyn Files) {
        let mut said = String::new();
        if !copied.is_empty() {
            let still: Vec<String> = copied.iter().filter(|(p, id)| files.facts(p).is_some_and(|f| f.id == *id)).map(|c| c.0.clone()).collect();
            if let Some(p) = still.iter().find(|p| within(&self.folder, p)).cloned() {
                self.reveal(&p, files);
            }
            let (taken, why) = if still.is_empty() { (Vec::new(), None) } else { files.bin().map_or_else(|| (Vec::new(), Some("there is no Trash here".into())), |b| b.take_all(&still)) };
            let gone: Vec<_> = taken.iter().map(|t| (Some(t.path.as_str()), t.now.as_deref(), t, None)).collect();
            self.follow(&gone, files);
            let gone: Vec<&str> = taken.iter().map(|t| t.path.as_str()).collect();
            self.list_again(&gone, &[], files);
            said = carry::copies_back(taken.len(), copied.len() - still.len());
            if let Some(why) = why {
                said = trash::partly(&said, &trash::not_taken(&still[taken.len()], &why), still.len() - taken.len() - 1);
            }
        }
        if !originals.is_empty() {
            self.bring_back(originals, files);
            said = trash::partly(&said, self.note.as_deref().unwrap_or(""), 0);
        }
        self.note = Some(said.clone());
        if !moved.is_empty() {
            let gives = moved.into_iter().map(|(from, to, id)| Give { folder: crate::card::folder_of(&from).into(), name: words::name_of(&from).into(), from: to, id, cut: true }).collect();
            self.begin(gives, Some(said), files);
        }
    }

    /// `rows` without what is still being written.
    pub(super) fn whole(&self, mut rows: Vec<Row>) -> Vec<Row> {
        if self.busy() {
            rows.retain(|r| !r.name.starts_with(HALF));
        }
        rows
    }
}
