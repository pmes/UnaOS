// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A NAME, WRITTEN IN ITS PLACE (MATRIX-RENAME, LEDGER SR1917; Peter, R140: "should integrate with the file browser and be fully interactive").
//! CHARTER: Matrix — shared-core. The line a person writes a name in, what of the old name is marked at first ([`stem`]), and which names are refused in
//! words before anything is touched ([`refused`]). The disk is behind [`Hands`]; nothing here goes over anything.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::carry::{Carrying, Give};
use crate::face::{Key, Mods, Text, fill, frame, rgba, tok};
use crate::treemap::Rect;
use crate::words;

/// What a window may do to a person's things besides the Trash ([`crate::window::Files::hands`]). Refusals are words for a person, and then
/// nothing has changed. Each word refuses where a face has not filled it.
pub trait Hands {
    /// `path` is called `name` from now on, in the same folder, over nothing that is there: its new path.
    fn rename(&mut self, _path: &str, _name: &str) -> Result<String, String> {
        Err(NOT_HERE.into())
    }
    /// A new folder in `folder`, by the first free name of [`nth`] of [`NEW_FOLDER`]: its path.
    fn new_folder(&mut self, _folder: &str) -> Result<String, String> {
        Err(NOT_HERE.into())
    }
    /// Copy or move all of these, as [`crate::carry`] says: begun here, and never waited for. One lot at a time.
    fn carry(&mut self, _what: Vec<Give>) -> Result<(), String> {
        Err(NOT_HERE.into())
    }
    /// How far that is, asked once a frame; its end is said once.
    fn carried(&mut self) -> Option<Carrying> {
        None
    }
    /// Stop it: what is whole stays, of what is not nothing is left.
    fn stop(&mut self) {}
}

pub const NOT_HERE: &str = "this window changes nothing";
pub const NEW_FOLDER: &str = "New folder";
pub const IN_TRASH: &str = "what is in the Trash keeps its name until it is put back";
pub const TAKEN: &str = "something else has this name here";

/// The endings that are two.
const DOUBLE: &str = ".tar";

/// How many letters of `name` come before its ending. A folder has none, nor has a name that begins with its only dot.
pub fn stem(name: &str, folder: bool) -> usize {
    let all = name.chars().count();
    let Some(dot) = name.rfind('.').filter(|&d| d > 0 && d + 1 < name.len() && !folder) else { return all };
    let s = &name[..dot];
    let s = s.strip_suffix(DOUBLE).filter(|s| !s.is_empty()).unwrap_or(s);
    s.chars().count()
}

/// `name`, and from the second on with its number before its ending: "photo.jpg", "photo 2.jpg".
pub fn nth(name: &str, folder: bool, n: usize) -> String {
    if n < 2 {
        return name.into();
    }
    let at = name.char_indices().nth(stem(name, folder)).map_or(name.len(), |c| c.0);
    format!("{} {n}{}", &name[..at], &name[at..])
}

/// What a volume can have in a name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Holds {
    /// Anything but a slash, up to 255 bytes.
    #[default]
    Any,
    /// FAT, exFAT and NTFS: some signs mean something else there, a dot or a space at the end is lost, up to 255 units of UTF-16.
    Windows,
}

/// Why nothing can be called `name` there; None: it can, as far as is known beforehand.
pub fn refused(name: &str, on: Holds) -> Option<String> {
    let s = |s: &str| Some(String::from(s));
    if name.is_empty() {
        return s("a name needs at least one letter or sign");
    }
    if name.trim().is_empty() {
        return s("a name of spaces alone could not be seen");
    }
    if name.contains(['/', '\\']) {
        return s("a name cannot have a slash in it");
    }
    if name.chars().any(char::is_control) {
        return s("a name cannot have a tab or a line break in it");
    }
    // The rule of every one of this window's names (matrix_core), whatever is left for it to refuse.
    if matrix_core::bare_name(name).is_none() {
        return s("this name means a folder itself, or the one around it");
    }
    if name.eq_ignore_ascii_case(trash_core::TRASH_DIR_NAME) {
        return s("this name is the Trash\u{2019}s");
    }
    match on {
        Holds::Any if name.len() > 255 => s("this name is too long for a disk"),
        Holds::Windows if name.encode_utf16().count() > 255 => s("this name is too long for a disk"),
        Holds::Windows => {
            if let Some(c) = name.chars().find(|c| "\"*:<>?|".contains(*c)) {
                return Some(format!("the disk it is on cannot have \u{201c}{c}\u{201d} in a name"));
            }
            if name.ends_with(['.', ' ']) { s("on the disk it is on a name cannot end with a dot or a space") } else { None }
        }
        _ => None,
    }
}

/// The line: its letters, where the caret is, and the other end of what is marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    text: Vec<char>,
    at: usize,
    from: usize,
}

impl Line {
    /// `name`, its first `marked` letters marked.
    pub fn new(name: &str, marked: usize) -> Line {
        let text: Vec<char> = name.chars().collect();
        Line { at: marked.min(text.len()), text, from: 0 }
    }
    pub fn text(&self) -> String {
        self.text.iter().collect()
    }
    /// The marked letters.
    pub fn marked(&self) -> core::ops::Range<usize> {
        self.at.min(self.from)..self.at.max(self.from)
    }
    pub fn caret(&self) -> usize {
        self.at
    }
    fn put(&mut self, new: Option<char>) {
        let m = self.marked();
        self.at = m.start + new.is_some() as usize;
        self.from = self.at;
        self.text.splice(m, new);
    }
    /// A key: true when the line heard it.
    pub fn key(&mut self, k: Key, m: Mods) -> bool {
        let marked = self.marked();
        let to = match k {
            Key::Char(c) => {
                self.put(Some(c));
                return true;
            }
            Key::Back | Key::Delete => {
                if marked.is_empty() {
                    match k {
                        Key::Back => self.at = self.at.saturating_sub(1),
                        _ => self.at = (self.at + 1).min(self.text.len()),
                    }
                }
                self.put(None);
                return true;
            }
            Key::All => {
                (self.from, self.at) = (0, self.text.len());
                return true;
            }
            // Out of what is marked, to that end of it.
            Key::Left if !m.shift && !marked.is_empty() => marked.start,
            Key::Right if !m.shift && !marked.is_empty() => marked.end,
            Key::Left => self.at.saturating_sub(1),
            Key::Right => (self.at + 1).min(self.text.len()),
            Key::Home | Key::Up => 0,
            Key::End | Key::Down => self.text.len(),
            _ => return false,
        };
        self.at = to;
        if !m.shift {
            self.from = to;
        }
        true
    }

    /// The line in `r`, the caret always in sight.
    pub fn paint(&self, px: &mut [u8], w: i32, h: i32, r: Rect, d: bool, t: Option<&mut dyn Text>) {
        use palette_core as p;
        fill(px, w, h, r, tok(p::SURFACE_CONTENT, d));
        frame(px, w, h, r, 1, rgba(p::ACCENTS[0]));
        let Some(t) = t else { return };
        let wide = |t: &mut dyn Text, n: usize| {
            let s: String = self.text[..n].iter().collect();
            if s.is_empty() { 0 } else { t.width(&s).unwrap_or(n as i32 * words::CHAR_PX) }
        };
        let room = (r.w - 9).max(1);
        let caret = wide(t, self.at);
        let x0 = r.x + 4 - (caret - room).max(0);
        let (left, right) = (r.x + 2, r.x + r.w - 2);
        let m = self.marked();
        if !m.is_empty() {
            let (a, b) = ((x0 + wide(t, m.start)).max(left), (x0 + wide(t, m.end)).min(right));
            fill(px, w, h, Rect::new(a, r.y + 2, (b - a).max(0), r.h - 4), tok(p::SURFACE_SUNKEN, d));
            fill(px, w, h, Rect::new(a, r.y + r.h - 4, (b - a).max(0), 2), rgba(p::ACCENTS[0]));
        }
        t.text(px, w as u32, h as u32, &self.text.iter().collect::<String>(), x0, r.y + r.h / 2 + 4, tok(p::TEXT_PRIMARY, d), (left, right));
        fill(px, w, h, Rect::new((x0 + caret).clamp(left, right - 1), r.y + 3, 1, r.h - 6), tok(p::TEXT_PRIMARY, d));
    }
}

/// A name being written: whose, and the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Writing {
    pub path: String,
    pub line: Line,
}

/// The lines at the foot.
pub fn renamed(from: &str, to: &str) -> String {
    format!("\u{201c}{}\u{201d} is called \u{201c}{}\u{201d} now. Ctrl+Z takes that back.", words::name_of(from), words::name_of(to))
}
pub fn not_renamed(path: &str, why: &str) -> String {
    format!("\u{201c}{}\u{201d} keeps its name: {why}.", words::name_of(path))
}
/// It has the name, and this window does not show it: names a list leaves out ([`matrix_core::BUILD_NOISE`]).
pub fn not_shown(to: &str) -> String {
    format!("It is called \u{201c}{}\u{201d} now. Things of that name are not listed here; Ctrl+Z takes it back.", words::name_of(to))
}
pub fn called_again(path: &str) -> String {
    format!("\u{201c}{}\u{201d} has its old name again.", words::name_of(path))
}
pub fn no_folder(why: &str) -> String {
    format!("No folder is made here: {why}.")
}
pub fn unmade(path: &str) -> String {
    format!("\u{201c}{}\u{201d} is in the Trash.", words::name_of(path))
}
pub fn another(path: &str) -> String {
    format!("Nothing is taken back: something else is called \u{201c}{}\u{201d} now.", words::name_of(path))
}
