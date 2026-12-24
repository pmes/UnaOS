// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! F2 AND CTRL+SHIFT+N IN THE FILE WINDOW (MATRIX-RENAME, LEDGER SR1917). CHARTER: Matrix — shared-core. The name is written where the thing is: in its row, under its
//! picture, in its line by size. Enter gives it, Escape leaves the old one; a click elsewhere gives it where it can be given. A name that is
//! refused stays on the screen to be mended, with the words at the foot, and nothing has changed.

use super::*;
use crate::browse::{grid_name, list_name_x};
use crate::mend::within;

use crate::name::{self, Holds, Line, Writing};
use crate::undo::Step;

/// The Trash is on the way to it, or is it.
fn in_trash(path: &str) -> bool {
    path.split('/').any(|c| c == trash_core::TRASH_DIR_NAME)
}

impl Window {
    /// The name being written. A face then hands on what a person types as letters ([`Key::Char`]).
    pub fn writing(&self) -> Option<&Writing> {
        self.writing.as_ref()
    }

    /// F2: what the keys are on gets another name.
    pub(super) fn write_name(&mut self, files: &mut dyn Files) -> bool {
        let on = match self.by_size() {
            Some(f) => f.key_path().map(|(p, dir)| (String::from(p), dir)),
            None => self.list.selected().map(|i| &self.list.rows()[i]).map(|r| (r.path.clone(), r.kind == matrix_core::Kind::Dir)),
        };
        let Some((path, dir)) = on else { return false };
        let no = if in_trash(&path) { Some(name::IN_TRASH) } else { files.hands().is_none().then_some(name::NOT_HERE) };
        if let Some(why) = no {
            self.note = Some(name::not_renamed(&path, why));
            return true;
        }
        // By size there may be no line for it, in a narrow window or a full one: then in the list.
        if self.by_size().is_some_and(|f| f.line_of(&path).is_none()) {
            self.reveal(&path, files);
        }
        self.write(&path, dir);
        true
    }

    fn write(&mut self, path: &str, dir: bool) {
        self.left();
        if self.by_size().is_none() {
            if let Some(i) = self.list.selected() {
                self.go_to(i, How::Move);
            }
            self.list.escape();
        }
        let old = words::name_of(path);
        self.writing = Some(Writing { path: path.into(), line: Line::new(old, name::stem(old, dir)) });
    }

    /// Ctrl+Shift+N: a folder in the one shown, and its name to be written.
    pub(super) fn make_folder(&mut self, files: &mut dyn Files) {
        let folder = String::from(self.by_size().and_then(|f| f.level_path()).unwrap_or(&self.folder));
        if in_trash(&folder) {
            self.note = Some(name::no_folder("this is the Trash"));
            return;
        }
        let path = match files.hands().map_or(Err(name::NOT_HERE.into()), |h| h.new_folder(&folder)) {
            Ok(p) => p,
            Err(why) => {
                self.note = Some(name::no_folder(&why));
                return;
            }
        };
        if let Some(f) = files.facts(&path) {
            self.undo.push(Step::Made { path: path.clone(), id: f.id });
            let part = Part::one(&path, &f);
            self.follow(&[(None, Some(&path), &Taken::default(), Some(&part))], files);
        }
        self.show_at(&path, &[], &[], files, true);
        if self.list.selected().is_some_and(|i| self.list.rows()[i].path == path) {
            self.write(&path, true);
        }
    }

    pub(super) fn write_input(&mut self, ev: Input, files: &mut dyn Files) -> bool {
        match ev {
            Input::Key(k, m) if keys::heard(&[On::Writing], k, m) => {
                self.note = None;
                match k {
                    Key::Enter => return self.written(files),
                    Key::Esc => self.writing = None,
                    k => return self.writing.as_mut().is_some_and(|w| w.line.key(k, m)),
                }
                true
            }
            Input::Press { x, y, .. } if !self.box_of().is_some_and(|b| b.contains(x, y)) => {
                self.note = None;
                self.written(files);
                self.writing = None;
                true
            }
            _ => false,
        }
    }

    /// The name is given, or the words say why not and it goes on being written.
    fn written(&mut self, files: &mut dyn Files) -> bool {
        let Some(w) = &self.writing else { return false };
        let (path, text) = (w.path.clone(), w.line.text());
        let old = words::name_of(&path);
        // As matrix_core has every name: without the spaces around it.
        let new = if text == old { old } else { text.trim() };
        if new == old {
            self.writing = None;
            return true;
        }
        let r = match name::refused(if new.is_empty() { &text } else { new }, Holds::Any) {
            Some(why) => Err(why),
            None => files.hands().map_or(Err(name::NOT_HERE.into()), |h| h.rename(&path, new)),
        };
        match r {
            Err(why) => self.note = Some(name::not_renamed(&path, &why)),
            Ok(to) => {
                self.writing = None;
                if let Some(f) = files.facts(&to) {
                    self.undo.push(Step::Renamed { from: path.clone(), to: to.clone(), id: f.id });
                }
                let shown = self.has_moved(&path, &to, files);
                self.note = Some(if shown { name::renamed(&path, &to) } else { name::not_shown(&to) });
            }
        }
        true
    }

    /// What was at `from` is at `to`: the sizes, the list, and what is chosen follow. Whether it is on the screen.
    pub(super) fn has_moved(&mut self, from: &str, to: &str, files: &mut dyn Files) -> bool {
        if within(&self.folder, from) {
            // The person is in it.
            self.folder = String::from(to) + &self.folder[from.len()..];
            (self.size, self.by_size, self.wanted) = (None, false, false);
            let folder = self.folder.clone();
            if let Ok(rows) = files.list(&folder) {
                self.list = Pane::new(rows, self.list.mode(), list_view(self.w, self.h, 0), around(self.w, self.h));
            }
            return true;
        }
        self.follow(&[(Some(from), Some(to), &Taken::default(), None)], files);
        self.show_at(to, &[from], &[(from.into(), to.into())], files, false)
    }

    /// `path` came, and `gone` went: shown where it is, the keys on it. `list`: not by size, where it may have no line.
    fn show_at(&mut self, path: &str, gone: &[&str], names: &[(String, String)], files: &mut dyn Files, list: bool) -> bool {
        if self.by_size && !list {
            self.list_as(gone, &[path], names, files);
            return self.size.as_mut().is_some_and(|f| {
                f.choose(path);
                f.selected.contains(path)
            });
        }
        if self.by_size || crate::card::folder_of(path).trim_matches('/') != self.folder.trim_matches('/') {
            self.reveal(path, files);
            return true;
        }
        self.list_as(gone, &[path], names, files);
        let row = self.list.rows().iter().position(|r| r.path == path);
        row.map(|i| self.go_to(i, How::Alone)).is_some()
    }

    /// Ctrl+Z of a name: the old one.
    pub(super) fn call_again(&mut self, from: &str, to: &str, id: u64, files: &mut dyn Files) {
        if files.facts(to).map(|f| f.id) != Some(id) {
            self.note = Some(name::another(to));
            return;
        }
        match files.hands().map_or(Err(name::NOT_HERE.into()), |h| h.rename(to, words::name_of(from))) {
            Err(why) => self.note = Some(name::not_renamed(to, &why)),
            Ok(back) => {
                self.has_moved(to, &back, files);
                self.note = Some(name::called_again(&back));
            }
        }
    }

    /// Ctrl+Z of a new folder: to the Trash, with whatever has come into it.
    pub(super) fn unmake(&mut self, path: &str, id: u64, files: &mut dyn Files) {
        if files.facts(path).map(|f| f.id) != Some(id) {
            self.note = Some(name::another(path));
            return;
        }
        if within(&self.folder, path) {
            self.reveal(path, files);
        }
        match files.bin().map_or(Err("there is no Trash here".into()), |b| b.take(path)) {
            Err(why) => self.note = Some(trash::not_taken(path, &why)),
            Ok(t) => {
                self.follow(&[(Some(path), t.now.as_deref(), &t, None)], files);
                self.list_again(&[path], &[], files);
                self.note = Some(name::unmade(path));
            }
        }
    }

    /// Its thing went meanwhile: nothing is written any more.
    pub(super) fn still_written(&mut self) -> bool {
        let Some(w) = &self.writing else { return false };
        let there = match self.by_size() {
            Some(f) => f.line_of(&w.path).is_some(),
            None => self.list.rows().iter().any(|r| r.path == w.path),
        };
        if !there {
            self.note = Some(words::gone(words::name_of(&w.path)));
            self.writing = None;
        }
        !there
    }

    /// Where the line is, in the window; as far as the view shows its thing.
    fn box_of(&self) -> Option<Rect> {
        let w = self.writing.as_ref()?;
        if let Some(f) = self.by_size() {
            return f.line_of(&w.path);
        }
        let i = self.list.rows().iter().position(|r| r.path == w.path)?;
        let (r, room) = (self.list.row_rect(i), self.list.view().h);
        let b = match self.list.mode() {
            Mode::List => {
                let x = list_name_x(self.list.rows()[i].depth) - 5;
                Rect::new(r.x + x, r.y + 3, (r.w - x - 4).min(420), r.h - 6)
            }
            Mode::Grid => {
                let n = grid_name();
                Rect::new(r.x + 1, r.y + n.y, CELL - 2, 20)
            }
        };
        (b.y >= 0 && b.y + b.h <= room).then_some(Rect::new(b.x, b.y + BAR_H, b.w, b.h))
    }

    pub(super) fn paint_writing(&self, px: &mut [u8], t: Option<&mut dyn Text>) {
        if let (Some(w), Some(b)) = (&self.writing, self.box_of()) {
            w.line.paint(px, self.w, self.h, b, self.dark, t);
        }
    }
}
