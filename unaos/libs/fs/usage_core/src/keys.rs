// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE KEYS OF THE FILE WINDOW (KEY-TOGGLE, LEDGER SR1916). CHARTER: Matrix — shared-core. [`KEYS`] is the one table of them: the window hears no key
//! that is not in it for the place the person is in ([`heard`]), and the sheet that `?` opens is drawn from it, so there is no key a
//! person cannot find there.

use alloc::string::String;
use alloc::vec::Vec;

use crate::card::wrap;
use crate::face::{Key, Mods, Text, fill, tok};
use crate::treemap::Rect;
use crate::words;

/// Where a person is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    /// The list, and the pictures.
    Folder,
    /// The pictures alone.
    Pictures,
    Size,
    /// By size, the list of what could go.
    Outdated,
    Trash,
    /// While a name is written, and then nothing else is heard.
    Writing,
    /// While it asks about names that are taken, likewise.
    Asking,
    Everywhere,
}

/// What is held with a key that goes somewhere; with any other key it makes no difference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum With {
    Nothing,
    Ctrl,
    Shift,
    CtrlShift,
}

/// A line of the table: where, how a person reads the key, what it does, and what the window hears.
pub struct Row {
    pub on: On,
    pub says: &'static str,
    pub does: &'static str,
    pub with: &'static [With],
    pub hears: &'static [Key],
}

const fn row(on: On, says: &'static str, does: &'static str, with: &'static [With], hears: &'static [Key]) -> Row {
    Row { on, says, does, with, hears }
}

const UP_DOWN: &[Key] = &[Key::Up, Key::Down];
const SIDES: &[Key] = &[Key::Left, Key::Right];
const FAR: &[Key] = &[Key::PageUp, Key::PageDown, Key::Home, Key::End];
const GOES: &[Key] = &[Key::Up, Key::Down, Key::PageUp, Key::PageDown, Key::Home, Key::End];
const FAR_SAYS: &str = "Page Up, Page Down, Home, End";
const FAR_DOES: &str = "a screen up or down, the first, the last";
const ALONE: &str = "choose the one before or after";
const SPACE: &str = "choose what the keys are on too, or no longer";
const HOLD: &str = "copy, or cut, everything chosen, for this window";
const PASTE: &str = "put it into the folder shown";
const F2_SAYS: &str = "F2";
const F2: &str = "give what the keys are on another name";
const FOLDER: &str = "make a folder here, and write its name";
const HELD_SAYS: &str = "Ctrl, Shift with any of these";
const HELD_DOES: &str = "as in a folder";
const BARE: &[With] = &[With::Nothing];
const HELD: &[With] = &[With::Ctrl, With::Shift, With::CtrlShift];

pub const KEYS: &[Row] = &[
    row(On::Everywhere, "?, F1", "this sheet, and away again", BARE, &[Key::Char('?'), Key::Help]),
    row(On::Everywhere, "t", "the Trash, and back", BARE, &[Key::Char('t')]),
    row(On::Everywhere, "Ctrl+Z", "take the last step back", BARE, &[Key::Undo]),
    row(On::Everywhere, "Esc, while something is copied", "stop that; what is whole stays", BARE, &[Key::Esc]),
    row(On::Folder, "Up, Down", ALONE, BARE, UP_DOWN),
    row(On::Folder, FAR_SAYS, FAR_DOES, BARE, FAR),
    row(On::Folder, "Ctrl with any of these", "go there, and leave what is chosen as it is", &[With::Ctrl], GOES),
    row(On::Folder, "Shift with any of these", "choose everything from here to there", &[With::Shift], GOES),
    row(On::Folder, "Ctrl+Shift with any of these", "the same, beside what is chosen already", &[With::CtrlShift], GOES),
    row(On::Folder, "Space", SPACE, BARE, &[Key::Char(' ')]),
    row(On::Folder, "Ctrl+A", "choose everything but the Trash itself", BARE, &[Key::All]),
    row(On::Folder, "Enter", "go into a folder, open a file", BARE, &[Key::Enter]),
    row(On::Folder, "Backspace", "the folder around this one", BARE, &[Key::Back]),
    row(On::Folder, "Esc", "close the card, then choose nothing", BARE, &[Key::Esc]),
    row(On::Folder, "Delete", "move everything chosen to the Trash", BARE, &[Key::Delete]),
    row(On::Folder, "Ctrl+C, Ctrl+X", HOLD, BARE, &[Key::Copy, Key::Cut]),
    row(On::Folder, "Ctrl+V, Shift+Insert", PASTE, BARE, &[Key::Paste]),
    row(On::Folder, F2_SAYS, F2, BARE, &[Key::Rename]),
    row(On::Folder, "Ctrl+Shift+N", FOLDER, BARE, &[Key::NewFolder]),
    row(On::Folder, "g", "as pictures, or as a list", BARE, &[Key::Char('g')]),
    row(On::Folder, "u", "by size", BARE, &[Key::Char('u')]),
    row(On::Pictures, "Left, Right", "choose the one beside; with Ctrl and Shift as above", &[With::Nothing, With::Ctrl, With::Shift, With::CtrlShift], SIDES),
    row(On::Size, "Up, Down", ALONE, BARE, UP_DOWN),
    row(On::Size, FAR_SAYS, FAR_DOES, BARE, FAR),
    row(On::Size, HELD_SAYS, HELD_DOES, HELD, GOES),
    row(On::Size, "Space", SPACE, BARE, &[Key::Char(' ')]),
    row(On::Size, "Ctrl+A", "choose everything that has a line of its own, but the Trash itself", BARE, &[Key::All]),
    row(On::Size, "Enter", "go into a folder", BARE, &[Key::Enter]),
    row(On::Size, "Backspace, Esc", "close what is open, choose nothing, then go back out", BARE, &[Key::Back, Key::Esc]),
    row(On::Size, "Delete", "move everything chosen to the Trash", BARE, &[Key::Delete]),
    row(On::Size, "Ctrl+C, Ctrl+X", HOLD, BARE, &[Key::Copy, Key::Cut]),
    row(On::Size, "Ctrl+V, Shift+Insert", PASTE, BARE, &[Key::Paste]),
    row(On::Size, F2_SAYS, F2, BARE, &[Key::Rename]),
    row(On::Size, "Ctrl+Shift+N", FOLDER, BARE, &[Key::NewFolder]),
    row(On::Size, "i", "the card of what the keys are on", BARE, &[Key::Char('i')]),
    row(On::Size, "r", "show it in the list", BARE, &[Key::Char('r')]),
    row(On::Size, "v", "a file\u{2019}s kept versions", BARE, &[Key::Char('v')]),
    row(On::Size, "m", "colours by kind, or by age", BARE, &[Key::Char('m')]),
    row(On::Size, "h", "how the hidden parts are shown", BARE, &[Key::Char('h')]),
    row(On::Size, "c", "what is old and could go, and back", BARE, &[Key::Char('c')]),
    row(On::Size, "u", "back to the list", BARE, &[Key::Char('u')]),
    row(On::Outdated, "Up, Down, Page Up, Page Down, Home, End", "go through them", BARE, GOES),
    row(On::Outdated, "Space, Enter", "pick one, or put it back", BARE, &[Key::Char(' '), Key::Enter]),
    row(On::Writing, "Enter", "give the name", BARE, &[Key::Enter]),
    row(On::Writing, "Esc", "leave the old one", BARE, &[Key::Esc]),
    row(On::Writing, "Left, Right, Home, End", "go there; with Shift, mark what is between", &[With::Nothing, With::Shift], &[Key::Left, Key::Right, Key::Home, Key::End]),
    row(On::Writing, "Backspace, Delete", "take away what is marked, or the letter before or after", BARE, &[Key::Back, Key::Delete]),
    row(On::Writing, "Ctrl+A", "mark all of it", BARE, &[Key::All]),
    row(On::Asking, "Left, Right", "one answer or the other", &[With::Nothing, With::Ctrl, With::Shift, With::CtrlShift], SIDES),
    row(On::Asking, "Enter", "give that answer", BARE, &[Key::Enter]),
    row(On::Asking, "Esc", "do nothing at all", BARE, &[Key::Esc]),
    row(On::Trash, "Up, Down", ALONE, BARE, UP_DOWN),
    row(On::Trash, FAR_SAYS, FAR_DOES, BARE, FAR),
    row(On::Trash, HELD_SAYS, HELD_DOES, HELD, GOES),
    row(On::Trash, "Space", SPACE, BARE, &[Key::Char(' ')]),
    row(On::Trash, "Ctrl+A", "choose everything", BARE, &[Key::All]),
    row(On::Trash, "Enter", "put everything chosen back where it was", BARE, &[Key::Enter]),
    row(On::Trash, "e", "empty the Trash: it asks first", BARE, &[Key::Char('e')]),
    row(On::Trash, "Backspace, Esc", "close the card, choose nothing, then leave", BARE, &[Key::Back, Key::Esc]),
    row(On::Trash, "Delete", "says how a thing here goes for good", BARE, &[Key::Delete]),
];

/// The table's parts in the sheet's order.
pub const PARTS: [(On, &str); 8] = [
    (On::Everywhere, "Everywhere"),
    (On::Folder, "In a folder"),
    (On::Pictures, "Among the pictures, besides"),
    (On::Size, "By size"),
    (On::Outdated, "By size, what is old and could go"),
    (On::Trash, "In the Trash"),
    (On::Writing, "While a name is written"),
    (On::Asking, "While it asks about names that are taken"),
];

/// The window hears `k` where the person is.
pub fn heard(on: &[On], k: Key, m: Mods) -> bool {
    let with = match (GOES.contains(&k) || SIDES.contains(&k), m.cmd, m.shift) {
        (true, true, true) => With::CtrlShift,
        (true, true, false) => With::Ctrl,
        (true, false, true) => With::Shift,
        _ => With::Nothing,
    };
    let (writing, asking) = (on.contains(&On::Writing), on.contains(&On::Asking));
    // Every letter is one of the name.
    (writing && matches!(k, Key::Char(_))) || KEYS.iter().any(|r| ((r.on == On::Everywhere && !writing && !asking) || on.contains(&r.on)) && r.with.contains(&with) && r.hears.contains(&k))
}

/// The sheet's lines are this high.
pub const LINE: i32 = 18;

/// A line of the sheet: the head of a part, or a key and what it does (the rest of it, where it takes more than a line).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub head: bool,
    pub key: &'static str,
    pub text: String,
}

/// The sheet in a window `w` wide: every line of the table.
pub fn lines(w: i32) -> Vec<Line> {
    let (x, beside) = does_x(w);
    let mut v = Vec::new();
    for (on, head) in PARTS {
        v.push(Line { head: true, key: "", text: head.into() });
        for r in KEYS.iter().filter(|r| r.on == on) {
            if !beside {
                v.push(Line { head: false, key: r.says, text: String::new() });
            }
            for (k, s) in wrap(r.does, ((w - x - 8) / words::CHAR_PX).max(12) as usize).into_iter().enumerate() {
                v.push(Line { head: false, key: if beside && k == 0 { r.says } else { "" }, text: s });
            }
        }
    }
    v
}

/// Where what a key does begins, and whether that is beside the key or under it.
fn does_x(w: i32) -> (i32, bool) {
    if w >= 560 { (290, true) } else { (32, false) }
}

/// How far the sheet can be scrolled in a window `w x h` of which it has all below `top`.
pub fn end(w: i32, h: i32, top: i32) -> i32 {
    (lines(w).len() as i32 * LINE + 12 - (h - top)).max(0)
}

/// What the bar says over it.
pub const TITLE: &str = "The keys of this window \u{b7} Esc: back";

/// The sheet over everything below `top`, scrolled by `scroll`, and its name in the bar.
pub(crate) fn paint(w: i32, h: i32, top: i32, scroll: i32, d: bool, t: Option<&mut dyn Text>) -> Vec<u8> {
    use palette_core as p;
    let mut all = alloc::vec![0u8; (w as usize) * (h as usize) * 4];
    let px = &mut all;
    fill(px, w, h, Rect::new(0, top, w, h - top), tok(p::SURFACE_OVERLAY, d));
    fill(px, w, h, Rect::new(0, 0, w, top - 1), tok(p::SURFACE_SIDEBAR, d));
    let Some(t) = t else { return all };
    t.text(px, w as u32, h as u32, TITLE, 8, 15, tok(p::TEXT_PRIMARY, d), (8, w - 8));
    let (ink, soft, x) = (tok(p::TEXT_PRIMARY, d), tok(p::TEXT_SECONDARY, d), does_x(w).0);
    for (k, l) in lines(w).iter().enumerate() {
        let y = top + 6 + k as i32 * LINE - scroll;
        if y < top || y + LINE > h {
            continue; // whole lines only: the bar is above
        }
        if l.head {
            fill(px, w, h, Rect::new(8, y + LINE - 1, w - 16, 1), tok(p::LINE_SUBTLE, d));
            t.text(px, w as u32, h as u32, &l.text, 8, y + 13, soft, (8, w - 8));
        } else {
            t.text(px, w as u32, h as u32, l.key, 16, y + 13, ink, (16, w - 8));
            t.text(px, w as u32, h as u32, &l.text, x, y + 13, ink, (x, w - 8));
        }
    }
    all
}
