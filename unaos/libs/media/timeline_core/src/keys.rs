// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor's keys: ONE table both faces resolve a press through (ONEKEYS, LEDGER SR1301).
//!
//! CHARTER: Stria — shared-core. Stria's editor keys: ONE table both faces resolve a press through, the help rows it
//! makes, and the names each face delivers for a key (BP-handlers-4, BP-handlers-14). The host face (`stria::nle_face`)
//! re-exports [`HOST_KEYS`] as its `KEYS` and reads [`host_verb`], [`help_rows`], [`key_label`]; the on-UnaOS face (the
//! kernel Player's EDL mode today, STRIA.ELF later) reads [`ring_row`]. One key means one word on both faces.
//!
//! * [`ROWS`]: every key the editor answers, one row per physical key + modifiers ([`Key`], [`CTRL`] / [`ALT`] /
//!   [`SHIFT`] / [`META`]): the host face's spellings of it, the word it fires, its help [`Section`], which dispatch
//!   takes the word ([`Answer`]) and which faces answer it at SR1301's cut ([`Faces`]). The host rows are the host
//!   face's former `KEYS`, in its order (the seven AppKit private-use aliases merged into their key's row); the
//!   ring-only rows ([`Faces::Ring`], no host spelling) are the kernel Player's keys the host face binds nothing to,
//!   kept so the on-UnaOS face loses no key when it reads this table.
//! * THE RING-KEY-NAME MAP: [`NAMED`] (a named key's GTK name, its AppKit private-use character, its UnaOS input ring
//!   byte), [`parse_host`] (a host spelling -> key + modifiers), [`ring_byte`] (key + modifiers -> the byte the ring
//!   delivers; `None` for any modifier but a lone Ctrl on a letter: the ring's key events carry no modifier field yet,
//!   plan A1) and [`ring_key`] (its inverse).
//! * The help: [`HELP`] / [`help_phrase`] (each word as a person reads it) and [`help_rows`] / [`key_label`] (one row
//!   per word of a key table, its keys joined " / ").
//!
//! [`Section`], [`Answer`] and [`Faces`] are DATA ONLY in this arc: no caller branches on them (FACECORE, plan step 4,
//! may change them freely); the tests hold them to the dispatch and to the kernel table they were measured from. ONEKEYSKERNEL
//! (LEDGER SR10254): the ring door (`face::word` on a ring byte) reads [`Faces::Host`]: a host-only row has no ring key.
//!
//! STRIAKEYRULINGS (LEDGER SR1305, RULINGS R134): the two keys SR1301 found with two meanings are ruled. Left / Right
//! step the playhead ONE frame on both faces (`prev` / `next`; Shift+Left / Shift+Right ten, `prev 10` / `next 10`),
//! and b / B are the nudge on both; `h` is history and the digits stay grade / opacity on both, with no row for the
//! kernel's "H then a digit" count undo. Nudge by ten is Ctrl+Left / Ctrl+Right on the host (Alt+arrows are pan).

use alloc::string::String;
use alloc::vec::Vec;

use crate::editor::{KEY_END_BYTE, KEY_HOME_BYTE};

/// The Ctrl modifier bit (GTK `Ctrl+`).
pub const CTRL: u8 = 1;
/// The Alt / Option modifier bit (`Alt+`).
pub const ALT: u8 = 2;
/// The Shift modifier bit (`Shift+`; a shifted character arriving as text carries none: `Z` is its own key).
pub const SHIFT: u8 = 4;
/// The Meta modifier bit (AppKit Cmd, GTK Super: `Meta+`).
pub const META: u8 = 8;

/// A named (non-character) key as the core names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    Delete,
    KpDelete,
    BackSpace,
    Escape,
    Return,
    Insert,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    F3,
}

/// A physical key: the character it types (as delivered: `Z` is Shift+z's text) or a named key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Named(Named),
}

/// The help section a row's word belongs to (data only: the help paints as before).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Play,
    Edit,
    Marks,
    Audio,
    Picture,
    Select,
    Source,
    View,
    File,
    Export,
}

/// Which dispatch takes a row's word: `EditorState::verb` (the ONE editor dispatch) or the face's own transport / view
/// word (data only; the tests hold it to `EditorState::verb`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Editor,
    Face,
}

/// Which faces answer the key (data only): `Both` (the kernel Player's byte table fired the same word at SR1301's cut,
/// or R134 rules that both faces answer it: Left / Right, h and 1..6, whose kernel rewiring onto this table is owed to
/// the bench), `Host` (the host face alone), `Ring` (the kernel alone; the row has no host spelling).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Faces {
    Both,
    Host,
    Ring,
}

/// One key the editor answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyRow {
    pub key: Key,
    pub mods: u8,
    /// The spellings the host face delivers for this key (a one-character spelling arrives as `BrowserText`, any other
    /// as `BrowserKey`); empty for a ring-only row.
    pub host: &'static [&'static str],
    pub verb: &'static str,
    pub section: Section,
    pub answer: Answer,
    pub faces: Faces,
}

const fn row(key: Key, mods: u8, host: &'static [&'static str], verb: &'static str, section: Section, answer: Answer, faces: Faces) -> KeyRow {
    KeyRow { key, mods, host, verb, section, answer, faces }
}

/// Every key the editor answers: the host face's rows in its order, then the ring-only rows (the kernel Player's
/// EDIT_KEYS bytes the host binds nothing to). Unique per (key, modifiers).
pub const ROWS: &[KeyRow] = &[
    row(Key::Char('j'), 0, &["j"], "shuttle-", Section::Play, Answer::Face, Faces::Both),
    row(Key::Char('k'), 0, &["k"], "stop", Section::Play, Answer::Face, Faces::Both),
    row(Key::Char('l'), 0, &["l"], "shuttle+", Section::Play, Answer::Face, Faces::Both),
    row(Key::Char('i'), 0, &["i"], "mark-in", Section::Marks, Answer::Editor, Faces::Both),
    row(Key::Char('o'), 0, &["o"], "mark-out", Section::Marks, Answer::Editor, Faces::Both),
    row(Key::Char(' '), 0, &[" "], "play", Section::Play, Answer::Face, Faces::Both),
    row(Key::Char('+'), 0, &["+"], "zoom+", Section::View, Answer::Editor, Faces::Both),
    row(Key::Char('='), 0, &["="], "zoom+", Section::View, Answer::Editor, Faces::Both),
    row(Key::Char('-'), 0, &["-"], "zoom-", Section::View, Answer::Editor, Faces::Both),
    row(Key::Char('Z'), 0, &["Z"], "redo", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Delete), 0, &["\u{f728}", "Delete"], "delete", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Home), 0, &["\u{f729}", "Home"], "home", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Named(Named::End), 0, &["\u{f72b}", "End"], "end", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Escape), 0, &["Escape"], "cancel", Section::File, Answer::Face, Faces::Host),
    row(Key::Named(Named::KpDelete), 0, &["KP_Delete"], "delete", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::BackSpace), 0, &["BackSpace"], "delete", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('z'), CTRL, &["Ctrl+z"], "undo", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('z'), META, &["Meta+z"], "undo", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Z'), CTRL | SHIFT, &["Ctrl+Shift+Z"], "redo", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Z'), SHIFT | META, &["Meta+Shift+Z"], "redo", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('s'), CTRL, &["Ctrl+s"], "save", Section::File, Answer::Face, Faces::Host),
    row(Key::Char('s'), META, &["Meta+s"], "save", Section::File, Answer::Face, Faces::Host),
    // STRIAKEYRULINGS (LEDGER SR1305, R134): Left / Right step the playhead one frame (`prev` / `next`) and b / B nudge,
    // on both faces; Shift+Left / Shift+Right step it ten frames (`prev 10` / `next 10`, editor.rs `step_words`); nudge
    // by ten moves to Ctrl+Left / Ctrl+Right (the seat's MEASURE, decision 1A: Alt+arrows are pan, Alt+Shift+arrows src).
    row(Key::Named(Named::Left), 0, &["Left", "\u{f702}"], "prev", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Right), 0, &["Right", "\u{f703}"], "next", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Left), SHIFT, &["Shift+Left"], "prev 10", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Right), SHIFT, &["Shift+Right"], "next 10", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('b'), 0, &["b"], "nudge-", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('B'), 0, &["B"], "nudge+", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Left), CTRL, &["Ctrl+Left"], "nudge-10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Named(Named::Right), CTRL, &["Ctrl+Right"], "nudge+10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Char('['), 0, &["["], "[", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char(']'), 0, &["]"], "]", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('I'), 0, &["I"], "mark in", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('O'), 0, &["O"], "mark out", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('X'), 0, &["X"], "mark clear", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char(','), 0, &[","], "slip-", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('.'), 0, &["."], "slip+", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('<'), 0, &["<"], "slide-", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('>'), 0, &[">"], "slide+", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char(','), CTRL, &["Ctrl+comma"], "slip-10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char(','), META, &["Meta+comma"], "slip-10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('.'), CTRL, &["Ctrl+period"], "slip+10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('.'), META, &["Meta+period"], "slip+10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('<'), CTRL | SHIFT, &["Ctrl+Shift+less"], "slide-10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('<'), SHIFT | META, &["Shift+Meta+less"], "slide-10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('>'), CTRL | SHIFT, &["Ctrl+Shift+greater"], "slide+10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('>'), SHIFT | META, &["Shift+Meta+greater"], "slide+10", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('m'), 0, &["m"], "mark", Section::Marks, Answer::Editor, Faces::Both),
    row(Key::Char('('), 0, &["("], "roll-", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char(')'), 0, &[")"], "roll+", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('('), CTRL | SHIFT, &["Ctrl+Shift+parenleft"], "roll-10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Char('('), SHIFT | META, &["Shift+Meta+parenleft"], "roll-10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Char(')'), CTRL | SHIFT, &["Ctrl+Shift+parenright"], "roll+10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Char(')'), SHIFT | META, &["Shift+Meta+parenright"], "roll+10", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Char('t'), 0, &["t"], "tc", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('\\'), 0, &["\\"], "zoom-fit", Section::View, Answer::Face, Faces::Both),
    row(Key::Char('|'), 0, &["|"], "zoom-sel", Section::View, Answer::Face, Faces::Both),
    row(Key::Char('c'), CTRL, &["Ctrl+c"], "copy", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('c'), META, &["Meta+c"], "copy", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('x'), CTRL, &["Ctrl+x"], "cut", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('x'), META, &["Meta+x"], "cut", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('v'), CTRL, &["Ctrl+v"], "paste", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('v'), META, &["Meta+v"], "paste", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('V'), CTRL | SHIFT, &["Ctrl+Shift+V"], "paste-insert", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('V'), SHIFT | META, &["Meta+Shift+V"], "paste-insert", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Up), ALT, &["Alt+Up"], "track-up", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Down), ALT, &["Alt+Down"], "track-down", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Up), 0, &["Up", "\u{f700}"], "cut-", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Down), 0, &["Down", "\u{f701}"], "cut+", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Char(';'), 0, &[";"], "marker-", Section::Marks, Answer::Editor, Faces::Both),
    row(Key::Char('\''), 0, &["'"], "marker+", Section::Marks, Answer::Editor, Faces::Both),
    row(Key::Char('w'), 0, &["w"], "insert", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('d'), 0, &["d"], "overwrite", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('W'), 0, &["W"], "insert-marked", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('D'), 0, &["D"], "overwrite-marked", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('c'), 0, &["c"], "xfade", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('C'), 0, &["C"], "xfade-curve", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('v'), 0, &["v"], "gain-", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('V'), 0, &["V"], "gain+", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char(':'), 0, &[":"], "track-gain-", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('"'), 0, &["\""], "track-gain+", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('Q'), 0, &["Q"], "mute", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('S'), 0, &["S"], "solo", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('h'), 0, &["h"], "history", Section::View, Answer::Face, Faces::Both), // R134: `h` is history on both faces (no row for the kernel's H then a digit)
    row(Key::Char('i'), CTRL, &["Ctrl+i"], "info", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('i'), META, &["Meta+i"], "info", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('n'), 0, &["n"], "snap", Section::View, Answer::Face, Faces::Both),
    row(Key::Char('1'), 0, &["1"], "bright-", Section::Picture, Answer::Editor, Faces::Both), // R134: the digits stay grade / opacity on both faces
    row(Key::Char('2'), 0, &["2"], "bright+", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('3'), 0, &["3"], "contrast-", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('4'), 0, &["4"], "contrast+", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('5'), 0, &["5"], "sat-", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('6'), 0, &["6"], "sat+", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('8'), 0, &["8"], "opacity-", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('9'), 0, &["9"], "opacity+", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('e'), CTRL, &["Ctrl+e"], "clip-off", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('e'), META, &["Meta+e"], "clip-off", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('f'), CTRL | ALT, &["Ctrl+Alt+f"], "select-fwd", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('b'), CTRL | ALT, &["Ctrl+Alt+b"], "select-back", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('t'), CTRL | ALT, &["Ctrl+Alt+t"], "select-track", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('n'), CTRL | ALT, &["Ctrl+Alt+n"], "select-invert", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('u'), CTRL | ALT, &["Ctrl+Alt+u"], "select-under", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('s'), CTRL | ALT, &["Ctrl+Alt+s"], "select-same", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Left), ALT, &["Alt+Left"], "pan-", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('0'), ALT, &["Alt+0"], "pan", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Right), ALT, &["Alt+Right"], "pan+", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('M'), CTRL | SHIFT, &["Ctrl+Shift+M"], "meters-reset", Section::Audio, Answer::Face, Faces::Host),
    row(Key::Char('M'), SHIFT | META, &["Meta+Shift+M"], "meters-reset", Section::Audio, Answer::Face, Faces::Host),
    row(Key::Char('!'), 0, &["!"], "meters-reset", Section::Audio, Answer::Face, Faces::Both),
    row(Key::Char('r'), 0, &["r"], "roll-tool", Section::View, Answer::Face, Faces::Both),
    row(Key::Char('m'), ALT, &["Alt+m"], "unmark all", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('l'), ALT, &["Alt+l"], "crop-l+", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('L'), ALT | SHIFT, &["Alt+Shift+L"], "crop-l-", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('t'), ALT, &["Alt+t"], "crop-t+", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('T'), ALT | SHIFT, &["Alt+Shift+T"], "crop-t-", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('r'), ALT, &["Alt+r"], "crop-r+", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('R'), ALT | SHIFT, &["Alt+Shift+R"], "crop-r-", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('b'), ALT, &["Alt+b"], "crop-b+", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('B'), ALT | SHIFT, &["Alt+Shift+B"], "crop-b-", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('y'), 0, &["y"], "link-av", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('Y'), 0, &["Y"], "unlink", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('l'), CTRL, &["Ctrl+l"], "link", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('l'), META, &["Meta+l"], "link", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('L'), CTRL | SHIFT, &["Ctrl+Shift+L"], "unlink-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('L'), SHIFT | META, &["Shift+Meta+L"], "unlink-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('A'), 0, &["A"], "ripple-all", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('p'), 0, &["p"], "pip key", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('P'), 0, &["P"], "pip unkey", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('s'), ALT, &["Alt+s"], "source", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('u'), ALT, &["Alt+u"], "unload", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Left), ALT | SHIFT, &["Alt+Shift+Left"], "src-prev", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Right), ALT | SHIFT, &["Alt+Shift+Right"], "src-next", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('i'), ALT, &["Alt+i"], "src-in", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('o'), ALT, &["Alt+o"], "src-out", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('f'), ALT, &["Alt+f"], "match", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('F'), ALT | SHIFT, &["Alt+Shift+F"], "match-back", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('_'), 0, &["_"], "dur-", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('*'), 0, &["*"], "dur+", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('e'), ALT, &["Alt+e"], "env", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('E'), ALT | SHIFT, &["Alt+Shift+E"], "env-del", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Down), ALT | SHIFT, &["Alt+Shift+Down"], "env-", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Up), ALT | SHIFT, &["Alt+Shift+Up"], "env+", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('g'), CTRL, &["Ctrl+g"], "enter goto", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('g'), META, &["Meta+g"], "enter goto", Section::Play, Answer::Face, Faces::Host),
    row(Key::Named(Named::Return), CTRL, &["Ctrl+Return"], "enter", Section::File, Answer::Face, Faces::Host),
    row(Key::Named(Named::Return), META, &["Meta+Return"], "enter", Section::File, Answer::Face, Faces::Host),
    row(Key::Char('a'), 0, &["a"], "reverse", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('k'), ALT, &["Alt+k"], "opacity-key", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char('K'), ALT | SHIFT, &["Alt+Shift+K"], "opacity-unkey", Section::Picture, Answer::Editor, Faces::Host),
    row(Key::Char(','), ALT, &["Alt+comma"], "point prev", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('.'), ALT, &["Alt+period"], "point next", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('@'), 0, &["@"], "seqrate", Section::Picture, Answer::Face, Faces::Both),
    row(Key::Char('K'), 0, &["K"], "point prev", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Char('L'), 0, &["L"], "point next", Section::Play, Answer::Editor, Faces::Both),
    row(Key::Char('A'), ALT | SHIFT, &["Alt+Shift+A"], "target", Section::View, Answer::Editor, Faces::Host),
    row(Key::Char('$'), 0, &["$"], "pan-", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('%'), 0, &["%"], "pan+", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('^'), 0, &["^"], "pan-key", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('&'), 0, &["&"], "pan-unkey", Section::Audio, Answer::Editor, Faces::Both),
    row(Key::Char('k'), CTRL, &["Ctrl+k"], "track-lock", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('k'), META, &["Meta+k"], "track-lock", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('K'), CTRL | SHIFT, &["Ctrl+Shift+K"], "split-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('K'), SHIFT | META, &["Meta+Shift+K"], "split-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('N'), 0, &["N"], "label", Section::Picture, Answer::Editor, Faces::Both),
    row(Key::Char('q'), ALT, &["Alt+q"], "top", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('w'), ALT, &["Alt+w"], "tail", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Q'), ALT | SHIFT, &["Alt+Shift+Q"], "top-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('W'), ALT | SHIFT, &["Alt+Shift+W"], "tail-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('y'), ALT, &["Alt+y"], "extend-in", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Y'), ALT | SHIFT, &["Alt+Shift+Y"], "extend-out", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('d'), CTRL, &["Ctrl+d"], "dup", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('d'), META, &["Meta+d"], "dup", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('D'), CTRL | SHIFT, &["Ctrl+Shift+D"], "dup-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('D'), SHIFT | META, &["Meta+Shift+D"], "dup-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::F3), 0, &["F3"], "find-next", Section::Play, Answer::Face, Faces::Host),
    row(Key::Named(Named::F3), SHIFT, &["Shift+F3"], "find-prev", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('f'), CTRL, &["Ctrl+f"], "find-next", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('f'), META, &["Meta+f"], "find-next", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('F'), CTRL | SHIFT, &["Ctrl+Shift+F"], "find-prev", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('F'), SHIFT | META, &["Meta+Shift+F"], "find-prev", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('F'), 0, &["F"], "track-lock", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('#'), 0, &["#"], "split-all", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('M'), ALT | SHIFT, &["Alt+Shift+M"], "split-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('`'), 0, &["`"], "split-marks", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Named(Named::Left), CTRL | ALT, &["Ctrl+Alt+Left"], "swap-prev", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Right), CTRL | ALT, &["Ctrl+Alt+Right"], "swap-next", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('i'), CTRL | ALT, &["Ctrl+Alt+i"], "stats", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('J'), 0, &["J"], "dup", Section::Edit, Answer::Editor, Faces::Both),
    row(Key::Char('B'), CTRL | SHIFT, &["Ctrl+Shift+B"], "fade-both", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('B'), SHIFT | META, &["Meta+Shift+B"], "fade-both", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('y'), CTRL | ALT, &["Ctrl+Alt+y"], "extend-in-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Y'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Y"], "extend-out-ripple", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('r'), CTRL | ALT, &["Ctrl+Alt+r"], "reverse-order", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('m'), CTRL | ALT, &["Ctrl+Alt+m"], "select-marks", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('p'), ALT, &["Alt+p"], "loop", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('S'), CTRL | SHIFT, &["Ctrl+Shift+S"], "snapshot", Section::File, Answer::Editor, Faces::Host),
    row(Key::Char('S'), SHIFT | META, &["Meta+Shift+S"], "snapshot", Section::File, Answer::Editor, Faces::Host),
    row(Key::Char('R'), CTRL | SHIFT, &["Ctrl+Shift+R"], "snapshot-restore", Section::File, Answer::Editor, Faces::Host),
    row(Key::Char('R'), SHIFT | META, &["Meta+Shift+R"], "snapshot-restore", Section::File, Answer::Editor, Faces::Host),
    row(Key::Char('t'), CTRL, &["Ctrl+t"], "trim-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('t'), META, &["Meta+t"], "trim-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('T'), CTRL | SHIFT, &["Ctrl+Shift+T"], "crop-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('T'), SHIFT | META, &["Meta+Shift+T"], "crop-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char(';'), ALT, &["Alt+semicolon"], "lift-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('\''), ALT, &["Alt+apostrophe"], "extract-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('c'), ALT, &["Alt+c"], "replace", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('h'), ALT, &["Alt+h"], "heal", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('a'), ALT, &["Alt+a"], "play-around", Section::Play, Answer::Face, Faces::Host),
    row(Key::Named(Named::Left), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Left"], "swap-prev sync", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Right), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Right"], "swap-next sync", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('g'), ALT, &["Alt+g"], "gap-next", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('G'), ALT | SHIFT, &["Alt+Shift+G"], "gap-prev", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('g'), CTRL | ALT, &["Ctrl+Alt+g"], "gap-close", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('-'), CTRL | ALT, &["Ctrl+Alt+minus"], "rows-", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('='), CTRL | ALT, &["Ctrl+Alt+equal"], "rows+", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('0'), CTRL | ALT, &["Ctrl+Alt+0"], "rows0", Section::View, Answer::Face, Faces::Host),
    row(Key::Named(Named::PageDown), ALT, &["Alt+Page_Down"], "transition-next", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Named(Named::PageUp), ALT, &["Alt+Page_Up"], "transition-prev", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Home), ALT, &["Alt+Home"], "transition-first", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Named(Named::End), ALT, &["Alt+End"], "transition-last", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('k'), CTRL | ALT, &["Ctrl+Alt+k"], "markers", Section::Marks, Answer::Face, Faces::Host),
    row(Key::Named(Named::PageUp), CTRL | ALT, &["Ctrl+Alt+Page_Up"], "clips-up", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::PageDown), CTRL | ALT, &["Ctrl+Alt+Page_Down"], "clips-down", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('p'), CTRL | ALT, &["Ctrl+Alt+p"], "play-marks", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('P'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+P"], "loop-marks", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('j'), CTRL | ALT, &["Ctrl+Alt+j"], "marker-left", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('J'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+J"], "marker-right", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char(','), CTRL | ALT, &["Ctrl+Alt+comma"], "align-start", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('.'), CTRL | ALT, &["Ctrl+Alt+period"], "align-end", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('h'), CTRL | ALT, &["Ctrl+Alt+h"], "align-here", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('H'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+H"], "align-end-here", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('U'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+U"], "used", Section::Select, Answer::Face, Faces::Host),
    row(Key::Char('N'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+N"], "unused", Section::Source, Answer::Face, Faces::Host),
    row(Key::Char('X'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+X"], "purge-unused", Section::Source, Answer::Editor, Faces::Host),
    row(Key::Char('['), CTRL | ALT, &["Ctrl+Alt+bracketleft"], "in-", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char(']'), CTRL | ALT, &["Ctrl+Alt+bracketright"], "in+", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char(';'), CTRL | ALT, &["Ctrl+Alt+semicolon"], "out-", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('\''), CTRL | ALT, &["Ctrl+Alt+apostrophe"], "out+", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('o'), CTRL | ALT, &["Ctrl+Alt+o"], "marks-here", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('w'), CTRL | ALT, &["Ctrl+Alt+w"], "marks-all", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('e'), CTRL | ALT, &["Ctrl+Alt+e"], "goto-edit", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('E'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+E"], "goto-redo", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('G'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+G"], "goto-saved", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('/'), CTRL | ALT, &["Ctrl+Alt+slash"], "clip-center", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('S'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+S"], "mark-selection", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('K'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+K"], "mark-clip", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('T'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+T"], "mark-track", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('q'), CTRL | ALT, &["Ctrl+Alt+q"], "select-linked", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('Q'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Q"], "alone", Section::Select, Answer::Editor, Faces::Host),
    row(Key::Char('z'), CTRL | ALT, &["Ctrl+Alt+z"], "undo-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('Z'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Z"], "redo-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('x'), CTRL | ALT, &["Ctrl+Alt+x"], "undo-saved", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Named(Named::Home), CTRL | ALT, &["Ctrl+Alt+Home"], "marker-first", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Named(Named::End), CTRL | ALT, &["Ctrl+Alt+End"], "marker-last", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('R'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+R"], "play-around", Section::Play, Answer::Face, Faces::Host),
    row(Key::Char('D'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+D"], "copy-here", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('1'), CTRL | ALT, &["Ctrl+Alt+1"], "attrs-copy", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('2'), CTRL | ALT, &["Ctrl+Alt+2"], "attrs-paste", Section::Audio, Answer::Editor, Faces::Host),
    row(Key::Char('W'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+W"], "changed", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('3'), CTRL | ALT, &["Ctrl+Alt+3"], "paste-insert", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Named(Named::Insert), SHIFT, &["Shift+Insert"], "paste", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('M'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+M"], "mark-markers", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Named(Named::PageUp), ALT | SHIFT, &["Alt+Shift+Page_Up"], "rows-up", Section::View, Answer::Face, Faces::Host),
    row(Key::Named(Named::PageDown), ALT | SHIFT, &["Alt+Shift+Page_Down"], "rows-down", Section::View, Answer::Face, Faces::Host),
    row(Key::Char('7'), CTRL | ALT, &["Ctrl+Alt+7"], "gap-close-all", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('8'), CTRL | ALT, &["Ctrl+Alt+8"], "gap-close-tracks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('9'), CTRL | ALT, &["Ctrl+Alt+9"], "gap-close-sync", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('F'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+F"], "fill-gap", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('B'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+B"], "fill-gap-before", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('O'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+O"], "butt", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('6'), CTRL | ALT, &["Ctrl+Alt+6"], "track-dup", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('4'), CTRL | ALT, &["Ctrl+Alt+4"], "used-prev", Section::Select, Answer::Face, Faces::Host),
    row(Key::Char('5'), CTRL | ALT, &["Ctrl+Alt+5"], "used-next", Section::Select, Answer::Face, Faces::Host),
    row(Key::Char('\\'), CTRL | ALT, &["Ctrl+Alt+backslash"], "redo-saved", Section::Edit, Answer::Face, Faces::Host),
    row(Key::Named(Named::Home), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+Home"], "goto-in", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Named(Named::End), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+End"], "goto-out", Section::Play, Answer::Editor, Faces::Host),
    row(Key::Char('?'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+question"], "clip-center-marks", Section::Edit, Answer::Editor, Faces::Host),
    row(Key::Char('I'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+I"], "marker-clips", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('L'), CTRL | ALT | SHIFT, &["Ctrl+Alt+Shift+L"], "marker-selection", Section::Marks, Answer::Editor, Faces::Host),
    row(Key::Char('?'), 0, &["?"], "help", Section::View, Answer::Face, Faces::Both),
    row(Key::Char('E'), 0, &["E"], "export-skip", Section::Export, Answer::Face, Faces::Host),
    row(Key::Named(Named::Escape), SHIFT, &["Shift+Escape"], "export-skip", Section::Export, Answer::Face, Faces::Host),
    row(Key::Char('['), ALT, &["Alt+bracketleft"], "export-up", Section::Export, Answer::Face, Faces::Host),
    row(Key::Char(']'), ALT, &["Alt+bracketright"], "export-down", Section::Export, Answer::Face, Faces::Host),
    row(Key::Named(Named::BackSpace), ALT, &["Alt+BackSpace"], "export-drop", Section::Export, Answer::Face, Faces::Host),
    row(Key::Named(Named::BackSpace), ALT | SHIFT, &["Alt+Shift+BackSpace"], "export-clear", Section::Export, Answer::Face, Faces::Host),
    row(Key::Char('s'), 0, &[], "split", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('x'), 0, &[], "delete", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('u'), 0, &[], "undo", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('z'), 0, &[], "undo", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('{'), 0, &[], "{", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('}'), 0, &[], "}", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('0'), 0, &[], "zoom0", Section::View, Answer::Editor, Faces::Ring),
    row(Key::Char('f'), 0, &[], "size", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('M'), 0, &[], "unmark", Section::Marks, Answer::Editor, Faces::Ring),
    row(Key::Char('g'), 0, &[], "gap", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('G'), 0, &[], "close-gaps sync", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('T'), 0, &[], "track+ video", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('R'), 0, &[], "track-", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('e'), 0, &[], "freeze", Section::Edit, Answer::Editor, Faces::Ring),
    row(Key::Char('~'), 0, &[], "target", Section::View, Answer::Editor, Faces::Ring),
];

// ---- THE RING-KEY-NAME MAP: the names each face delivers for the same physical key ----

/// Each named key: `(key, its GTK name, its AppKit private-use character, the byte the UnaOS input ring delivers)`.
/// The ring bytes are una_abi's (`KEY_LEFT` 0x1D, `KEY_RIGHT` 0x1C, `KEY_DOWN` 0x1E, `KEY_UP` 0x1F, `KEY_ESC` 0x1B,
/// `KEY_PGUP` 0x8F, `KEY_PGDN` 0x90; this crate does not link una_abi), the ASCII bytes of Delete / BackSpace / Return,
/// and editor.rs's proposed [`KEY_HOME_BYTE`] / [`KEY_END_BYTE`]; `None`: the ring delivers no byte for it.
pub const NAMED: [(Named, &str, Option<char>, Option<u8>); 15] = [
    (Named::Delete, "Delete", Some('\u{f728}'), Some(0x7F)),
    (Named::KpDelete, "KP_Delete", None, None),
    (Named::BackSpace, "BackSpace", None, Some(0x08)),
    (Named::Escape, "Escape", None, Some(0x1B)),
    (Named::Return, "Return", None, Some(0x0D)),
    (Named::Insert, "Insert", None, None),
    (Named::Home, "Home", Some('\u{f729}'), Some(KEY_HOME_BYTE)),
    (Named::End, "End", Some('\u{f72b}'), Some(KEY_END_BYTE)),
    (Named::Left, "Left", Some('\u{f702}'), Some(0x1D)),
    (Named::Right, "Right", Some('\u{f703}'), Some(0x1C)),
    (Named::Up, "Up", Some('\u{f700}'), Some(0x1F)),
    (Named::Down, "Down", Some('\u{f701}'), Some(0x1E)),
    (Named::PageUp, "Page_Up", None, Some(0x8F)),
    (Named::PageDown, "Page_Down", None, Some(0x90)),
    (Named::F3, "F3", None, None),
];

/// GTK keysym names of the punctuation a chord spells by name (`Ctrl+comma`), with their characters.
const SYMS: [(&str, char); 15] = [
    ("comma", ','),
    ("period", '.'),
    ("less", '<'),
    ("greater", '>'),
    ("parenleft", '('),
    ("parenright", ')'),
    ("bracketleft", '['),
    ("bracketright", ']'),
    ("semicolon", ';'),
    ("apostrophe", '\''),
    ("slash", '/'),
    ("question", '?'),
    ("backslash", '\\'),
    ("minus", '-'),
    ("equal", '='),
];

/// A host spelling as the core names it: a one-character spelling is that character (an AppKit private-use one its
/// named key); otherwise `Mod+...+name` (the modifiers in any order: GTK spells Ctrl, Alt, Shift, Meta, AppKit
/// `Meta+Shift+`), `name` a [`NAMED`] GTK name, a [`SYMS`] keysym or one character. `None` for anything else.
pub fn parse_host(name: &str) -> Option<(Key, u8)> {
    let mut cs = name.chars();
    if let (Some(c), None) = (cs.next(), cs.next()) {
        return Some(match NAMED.iter().find(|n| n.2 == Some(c)) {
            Some(n) => (Key::Named(n.0), 0),
            None => (Key::Char(c), 0),
        });
    }
    let (mods_part, sym) = match name.rfind('+') {
        Some(i) => (&name[..i], &name[i + 1..]),
        None => ("", name),
    };
    let mut mods = 0u8;
    if !mods_part.is_empty() {
        for m in mods_part.split('+') {
            let bit = match m {
                "Ctrl" => CTRL,
                "Alt" => ALT,
                "Shift" => SHIFT,
                "Meta" => META,
                _ => return None,
            };
            if mods & bit != 0 {
                return None;
            }
            mods |= bit;
        }
    }
    if let Some(n) = NAMED.iter().find(|n| n.1 == sym) {
        return Some((Key::Named(n.0), mods));
    }
    if mods == 0 {
        return None;
    }
    if let Some(s) = SYMS.iter().find(|s| s.0 == sym) {
        return Some((Key::Char(s.1), mods));
    }
    let mut cs = sym.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) => Some((Key::Char(c), mods)),
        _ => None,
    }
}

/// The letters whose Ctrl byte is another key's byte (Ctrl+h = BackSpace 0x08, Ctrl+i = Tab 0x09, Ctrl+m = Return
/// 0x0D): the ring cannot tell them apart, so they have none.
const CTRL_SHARED: [char; 3] = ['h', 'i', 'm'];

/// The byte the UnaOS input ring delivers for `key` + `mods`: a printable ASCII character with no modifier is its
/// byte; Ctrl alone with a lowercase letter is the letter's ASCII control byte (the keyboard's ASCII path, as the
/// Player's 0x05 Ctrl+e); a named key with no modifier is its [`NAMED`] byte. `None` for every other combination: the
/// ring's key events carry no modifier field yet (plan A1).
pub fn ring_byte(key: Key, mods: u8) -> Option<u8> {
    match key {
        Key::Char(c) if mods == 0 && (' '..='~').contains(&c) => Some(c as u8),
        Key::Char(c) if mods == CTRL && c.is_ascii_lowercase() && !CTRL_SHARED.contains(&c) => Some(c as u8 & 0x1F),
        Key::Named(n) if mods == 0 => NAMED.iter().find(|x| x.0 == n).and_then(|x| x.3),
        _ => None,
    }
}

/// The key + modifiers a ring byte names (the inverse of [`ring_byte`]); `None` for a byte no key delivers.
pub fn ring_key(b: u8) -> Option<(Key, u8)> {
    if let Some(n) = NAMED.iter().find(|n| n.3 == Some(b)) {
        return Some((Key::Named(n.0), 0));
    }
    match b {
        0x20..=0x7E => Some((Key::Char(b as char), 0)),
        0x01..=0x1A if !CTRL_SHARED.contains(&((b | 0x60) as char)) => Some((Key::Char((b | 0x60) as char), CTRL)),
        _ => None,
    }
}

/// The row the host face's spelling `name` fires; `None` for a spelling no row holds.
pub fn host_row(name: &str) -> Option<&'static KeyRow> {
    ROWS.iter().find(|r| r.host.contains(&name))
}

/// The word the host face's spelling `name` fires ([`host_row`]).
pub fn host_verb(name: &str) -> Option<&'static str> {
    host_row(name).map(|r| r.verb)
}

/// The row a ring byte fires (the on-UnaOS face's door): the row whose key + modifiers deliver `b`.
pub fn ring_row(b: u8) -> Option<&'static KeyRow> {
    ROWS.iter().find(|r| ring_byte(r.key, r.mods) == Some(b))
}

/// An AppKit private-use key character as its GTK name ([`NAMED`]); `None` for any other character.
pub fn appkit_name(c: char) -> Option<&'static str> {
    NAMED.iter().find(|n| n.2 == Some(c)).map(|n| n.1)
}

/// True for an AppKit private-use key character (U+F700..=U+F8FF).
pub fn appkit_private(c: char) -> bool {
    ('\u{f700}'..='\u{f8ff}').contains(&c)
}

const fn host_len(rows: &[KeyRow]) -> usize {
    let mut n = 0;
    let mut i = 0;
    while i < rows.len() {
        n += rows[i].host.len();
        i += 1;
    }
    n
}

/// The number of host spellings in [`ROWS`].
pub const HOST_LEN: usize = host_len(ROWS);

const fn host_pairs() -> [(&'static str, &'static str); HOST_LEN] {
    let mut out = [("", ""); HOST_LEN];
    let (mut i, mut j) = (0, 0);
    while i < ROWS.len() {
        let mut k = 0;
        while k < ROWS[i].host.len() {
            out[j] = (ROWS[i].host[k], ROWS[i].verb);
            j += 1;
            k += 1;
        }
        i += 1;
    }
    out
}

/// The host face's key table: every host spelling of [`ROWS`] with its word, in row order (the face's `KEYS`).
pub const HOST_KEYS: [(&str, &str); HOST_LEN] = host_pairs();

// ---- the help rows (moved whole from stria nle_face.rs, NLE5DKEYSHELP SR744 / STRIAKEYBOARDMAP SR886) ----

/// A key table name as the help shows it: `" "` is `Space`; an AppKit private-use key (U+F700..=U+F8FF) is not shown.
pub fn key_label(k: &str) -> Option<&str> {
    if k == " " {
        return Some("Space");
    }
    let mut cs = k.chars();
    match (cs.next(), cs.next()) {
        (Some(c), None) if appkit_private(c) => None,
        _ => Some(k),
    }
}

/// The help's rows of a key table, one per action in table order: `(its keys joined " / ", its phrase)`.
pub fn help_rows<S: AsRef<str>>(keys: &[(S, &'static str)]) -> Vec<(String, &'static str)> {
    let mut rows: Vec<(&'static str, String, &'static str)> = Vec::new();
    for (k, act) in keys.iter().map(|(k, a)| (k.as_ref(), *a)) {
        let i = match rows.iter().position(|r| r.0 == act) {
            Some(i) => i,
            None => {
                rows.push((act, String::new(), help_phrase(act)));
                rows.len() - 1
            }
        };
        if let Some(lab) = key_label(k) {
            let keys = &mut rows[i].1;
            if !keys.is_empty() {
                keys.push_str(" / ");
            }
            keys.push_str(lab);
        }
    }
    rows.into_iter().map(|(_, k, p)| (k, p)).collect()
}

// ---- STRIAKHELP (LEDGER SR9128): the keys help's phrases, one table both faces read (named tail block) ----
// The keys help names each action in words a person reads. The table was stria nle_face.rs's own (SR744), a crate the
// kernel does not link, so the Player's help (vplay.rs SR9043 `help_rows`) showed the bare verb word. It lives here now:
// the host face re-exports [`HELP`] / [`help_phrase`] under its old names (its `help_rows`, SR941's `help_action`), and the
// Player's `help_rows` reads [`help_phrase`] for its EDIT_KEYS verbs. Keyed by the word a key names (the host's KEYS
// actions, the Player's EDIT_KEYS verbs: one character, one word on both faces); the phrases are distinct (SR941 inverts
// the lookup). A word with no row shows itself. A new key's phrase is added HERE, never in a face.

/// Each key's word as a person reads it: `(word, phrase)`.
pub const HELP: &[(&str, &str)] = &[
    ("shuttle-", "play backward (again: faster)"),
    ("stop", "stop"),
    ("shuttle+", "play forward (again: faster)"),
    ("mark-in", "trim the clip's start to the playhead"),
    ("mark-out", "trim the clip's end to the playhead"),
    ("play", "play / pause"),
    ("zoom+", "zoom in"),
    ("zoom-", "zoom out"),
    ("redo", "redo"),
    ("delete", "delete the clip and close the gap"),
    ("home", "go to the start"),
    ("end", "go to the end"),
    ("cancel", "cancel the drag, the export or the loudness measure, clear the find"), // STRIAFINDKEYS (SR9242): Escape also clears the stored find-clip text (SR9225)
    ("undo", "undo"),
    ("save", "save"),
    ("nudge-", "move the selection one frame earlier"),
    ("nudge+", "move the selection one frame later"),
    ("nudge-10", "move the selection 10 frames earlier"), // STRIANUDGE (SR855)
    ("nudge+10", "move the selection 10 frames later"),
    ("prev", "playhead one frame back"), ("next", "playhead one frame on"), ("prev 10", "playhead 10 frames back"), ("next 10", "playhead 10 frames on"), // STRIAKEYRULINGS (SR1305, R134): Left / Right and Shift+Left / Shift+Right
    ("[", "clip start one frame earlier; a selected transition one frame shorter"), // STRIATRANSITIONMORE (SR956): the key's two roads (Face::transition_verb first)
    ("]", "clip start one frame later; a selected transition one frame longer"),
    ("mark in", "export from the playhead"),
    ("mark out", "export up to the playhead"),
    ("mark clear", "export the whole timeline"),
    ("slip-", "slip the clip one frame back"),
    ("slip+", "slip the clip one frame on"),
    ("slide-", "slide the clip one frame earlier"),
    ("slide+", "slide the clip one frame later"),
    ("slip-10", "slip the clip 10 frames back"), // NLE3ESLIPSTEP (SR752): the Ctrl / Cmd chords' SLIP_STEP words
    ("slip+10", "slip the clip 10 frames on"),
    ("slide-10", "slide the clip 10 frames earlier"),
    ("slide+10", "slide the clip 10 frames later"),
    ("mark", "drop a marker at the playhead"), // STRIAMARKERS (SR835)
    ("roll-", "roll the cut one frame earlier"), ("roll+", "roll the cut one frame later"), ("roll-10", "roll the cut 10 frames earlier"), ("roll+10", "roll the cut 10 frames later"), // STRIAROLLKEYS (SR893)
    ("tc", "playhead readout: off / timecode / frames / seconds"), // STRIATCSET (SR908)
    ("zoom-fit", "fit the whole timeline in the window"), ("zoom-sel", "fit the selection in the window"), // STRIAZOOMFITKEYS (SR907)
    ("copy", "copy the selection"), ("cut", "cut the selection (the gap stays)"), ("paste", "paste at the playhead"), ("paste-insert", "paste at the playhead, pushing later clips on"), // STRIAPASTEKEYS (SR921): the clipboard chords' phrases
    ("track-up", "move the clip's track up (same kind)"), ("track-down", "move the clip's track down (same kind)"), // STRIATRACKORDERKEYS (SR922)
    ("marker-", "go to the previous marker"), // STRIAMARKERJUMPKEYS (SR923)
    ("marker+", "go to the next marker"),
    ("cut-", "go to the previous clip edge"),
    ("cut+", "go to the next clip edge"),
    ("insert", "insert the clip's source at the playhead"), // STRIAINSERTMARKSKEYS (SR924): the insert words' keys
    ("overwrite", "overwrite at the playhead with the clip's source"),
    ("insert-marked", "insert the clip's source into the in / out marks"),
    ("overwrite-marked", "overwrite the in / out marks with the clip's source"),
    ("xfade", "put / take the selected audio clip's crossfade"), // STRIAXFADECURVEBUTTON (SR925)
    ("xfade-curve", "switch the crossfade's curve linear / equal"),
    ("gain-", "clip gain down one step"), ("gain+", "clip gain up one step"), ("track-gain-", "track gain down 1 dB"), ("track-gain+", "track gain up 1 dB"), ("mute", "mute / unmute the clip's track"), ("solo", "solo / unsolo the clip's track"), // STRIATRACKGAINKEYS (SR926)
    ("history", "list the last undo steps"), ("info", "name the selected clip's source for 5 seconds"), // STRIASOURCEINFOKEY (SR942): the Ctrl+i / Meta+i row
    ("snap", "drag snap on / off (Alt: this drag only)"), // STRIASNAPMORE (SR952)
    ("bright-", "brightness down one step"), ("bright+", "brightness up one step"), ("contrast-", "contrast down one step"), ("contrast+", "contrast up one step"), ("sat-", "saturation down one step"), ("sat+", "saturation up one step"), // STRIAGRADEMORE (SR957): the grade keys' phrases
    ("opacity-", "selection 10 % more transparent"), ("opacity+", "selection 10 % more opaque"), ("clip-off", "switch the selection off / on"), ("select-fwd", "select every clip from the playhead on"), ("select-back", "select every clip up to the playhead"), ("select-track", "select every clip on the track"), ("select-invert", "select every clip not selected"), ("select-under", "select every clip under the playhead"), ("select-same", "select every clip of the same reel"), // STRIACLIPOFFMORE (SR9219); STRIAOPACITYMORE (SR958); STRIATRACKLABEL (SR9248): the select chords' phrases
    ("pan-", "pan the clip one eighth left"), ("pan", "centre the clip's pan"), ("pan+", "pan the clip one eighth right"), // STRIAPANMORE (SR959): the Alt pan keys' phrases
    ("meters-reset", "clear the meters' clip caps and peak holds"), // STRIAMETERSMORE (SR962)
    ("roll-tool", "roll tool on / off: drag a clip edge to roll its cut"), // STRIAROLLMORE (SR954)
    ("unmark all", "remove every marker"), // STRIAMARKERSMORE (SR966)
    ("crop-l+", "crop the left side in"), // STRIACROPMORE (SR960): the crop chords' words
    ("crop-l-", "uncrop the left side"),
    ("crop-t+", "crop the top in"),
    ("crop-t-", "uncrop the top"),
    ("crop-r+", "crop the right side in"),
    ("crop-r-", "uncrop the right side"),
    ("crop-b+", "crop the bottom in"),
    ("crop-b-", "uncrop the bottom"),
    ("link-av", "link each picture to its sound"), ("unlink", "unlink the selected clips"), ("link", "link the selected clips"), ("unlink-all", "unlink every clip"), // STRIALINKAUTOTHREE (SR9039): the link keys' phrases
    ("ripple-all", "ripple all tracks on / off: shift-drag a clip edge to ripple every track"), // STRIARIPPLETHREE (SR9034)
    ("pip key", "set the placement point at the playhead"), ("pip unkey", "remove the placement point at the playhead"), // STRIAKXFORMKEYS (LEDGER SR9073)
    ("source", "load the clip's reel at the playhead (match frame)"), // STRIASOURCEPLAY (SR9080): the source monitor's words
    ("unload", "unload the source"),
    ("src-prev", "source one frame back"),
    ("src-next", "source one frame on"),
    ("src-in", "source in at its playhead"),
    ("src-out", "source out at its playhead"), ("match", "load the timeline frame into the source (match frame)"), ("match-back", "go to where the source frame is used"), // STRIAMATCHKEYS (SR9235): match / match-back as Alt chords (file tail)
    ("dur-", "the clip's transition (its head, else its fade to black) one frame shorter"), ("dur+", "the clip's transition (its head, else its fade to black) one frame longer"), // STRIAKDUR (SR9089)
    ("env", "gain point at the playhead"), ("env-del", "remove the gain point at the playhead"), ("env-", "gain point down one step"), ("env+", "gain point up one step"), // STRIAGAINENVDRAG (SR9082)
    ("enter goto", "go to a typed timecode (Return: go, Escape: cancel)"), // STRIAGOTOMORE (SR9097)
    ("enter", "type a face word (Return: do it, Escape: cancel)"),
    ("reverse", "play the clip backwards (again: forwards)"), // STRIAKREVERSE (SR9095)
    ("export-skip", "skip the running export (the next waiting one starts)"), // STRIAEXPORTQUEUELIST (SR932): the `E` row // STRIAUNDOJUMP (SR934)
    ("opacity-key", "opacity point at the playhead"), ("opacity-unkey", "remove the opacity point at the playhead"), // STRIAOPACITYDRAGPT (SR9113)
    ("split", "split the clip at the playhead"), // the Player's EDIT_KEYS words the host binds no key for
    ("{", "clip end one frame earlier"),
    ("}", "clip end one frame later"),
    ("zoom0", "zoom to the default"),
    ("size", "cycle the clip's size policy"),
    ("point prev", "playhead to the clip's previous point"), ("point next", "playhead to the clip's next point"), // STRIAPANSEEKPT (SR9131): the Alt , / . keys' phrases
    ("export-up", "move the last waiting export up"), ("export-down", "move the first waiting export down"), ("export-drop", "drop the newest waiting export"), ("export-clear", "drop every waiting export (the running one goes on)"), // STRIAEXPORTCLEAR (SR9166): the Alt+BackSpace / Alt+Shift+BackSpace rows (they move to timeline_core editor::HELP with SR9128 at the fold); STRIAEXPORTREORDERKEY (SR9142): the Alt+[ / Alt+] rows
    ("seqrate", "the clip's image sequence: next frame rate"), // STRIAKSEQRATEFACE (SR9151): the `@` key's row
    ("target", "step the insert target track (off, V1, ... , off)"), // STRIAKTARGET (SR9182): moves to timeline_core editor::HELP with SR9128 at the fold
    ("pan-key", "set a pan point at the playhead"), ("pan-unkey", "clear the pan point at the playhead"), // STRIAKPANKEYS (SR9189): the pan point keys' phrases
    ("track-lock", "lock / unlock the selected clip's track"), // STRIATRACKLOCKALL (SR9226)
    ("split-all", "cut every track at the playhead"), // STRIARAZORKEYS (SR9223)
    ("split-marks", "cut every track at the export marks"), // STRIARAZORKERNEL (SR9244)
    ("label", "step the selection's colour label"), // STRIACLIPLABELMORE (SR9227)
    ("top", "cut each clip under the playhead before it"), ("tail", "cut each clip under the playhead after it"), ("top-ripple", "cut before the playhead and close the gap"), ("tail-ripple", "cut after the playhead and close the gap"), ("extend-in", "extend the selection's start to the playhead"), ("extend-out", "extend the selection's end to the playhead"), // STRIATOPTAILKEYS (SR9232)
    ("dup", "duplicate the selection after its last clip"), ("dup-ripple", "duplicate the selection, pushing later clips on"), // STRIACLIPDUPMORE (SR9230): the dup chords' phrases
    ("find-next", "next clip of the last find-clip"), ("find-prev", "previous clip of the last find-clip"), // STRIAFINDKEYS (SR9242)
    ("swap-prev", "swap the selection with the clip before it"), ("swap-next", "swap the selection with the clip after it"), // STRIACLIPSWAPKEYS (SR9246)
    ("stats", "the document's facts on the note"), // STRIASTATSMORE (SR9252)
    ("fade-both", "clear both fades of the selection"), // STRIAFADESLINE (SR9254): the Ctrl / Cmd+Shift+B chord
    ("extend-in-ripple", "extend the selection's start to the playhead, push the rest on"), ("extend-out-ripple", "extend the selection's end to the playhead, push the rest on"), // STRIAEXTENDKEYS (SR9270)
    ("reverse-order", "reverse the order of the selected run"), // STRIAREVERSEKEYS (SR9274)
    ("select-marks", "select the clips inside the in / out marks"), // STRIASELECTMARKSMORE (SR9276)
    ("loop", "loop play between the marks on / off"), // STRIAPLAYLOOPMORE (SR9266)
    ("snapshot", "keep the timeline as the next snap-N"), ("snapshot-restore", "put back the newest kept version"), // STRIASNAPSHOTPICK (SR9273)
    ("trim-marks", "trim clips to the export marks"), ("crop-marks", "trim to the export marks, lift clips outside"), // STRIACROPMARKS (SR9275)
    ("lift-marks", "lift the marked range on every track (gap left)"), ("extract-marks", "extract the marked range on every track (gap closed)"), // STRIAEXTRACTKEYS (SR9280)
    ("replace", "replace the clip's reel with the source from its in"), // STRIAREPLACEKEYS (SR9285)
    ("heal", "heal the selected through edits (none selected: all)"), // STRIACLIPHEALMORE (SR9281)
    ("play-around", "play around the playhead and come back"), // STRIAPLAYAROUNDKEY (SR9383); STRIAPLAYAROUNDMORE (SR9294)
    ("swap-prev sync", "swap the selection and its mirrored tracks with the clip before it"), ("swap-next sync", "swap the selection and its mirrored tracks with the clip after it"), // STRIASWAPSYNCKEYS (SR9297)
    ("gap-next", "playhead to the next gap"), ("gap-prev", "playhead to the previous gap"), ("gap-close", "close the gap under the playhead"), // STRIAGAPWORDSKEYS (SR9307)
    ("rows-", "shorter track rows"), ("rows+", "taller track rows"), ("rows0", "track rows at the default height"), // STRIATRACKHEIGHTMORE (SR9308)
    ("transition-next", "select the next transition"), ("transition-prev", "select the previous transition"), // STRIATRANSITIONSTEPMORE (SR9310)
    ("transition-first", "select the first transition"), ("transition-last", "select the last transition"), // STRIATRANSITIONEDGEKEYS (SR9335)
    ("markers", "note the marker count and the nearest markers"), // STRIAMARKERSNOTEKEY (SR9364)
    ("clips-up", "selection one track up (V1 to V2)"), ("clips-down", "selection one track down (V2 to V1)"), // STRIACLIPSUPDOWNKEYS (SR9362)
    ("play-marks", "play the marked range once"), ("loop-marks", "play the marked range again and again"), // STRIAPLAYMARKSKEYS (SR9366)
    ("marker-left", "move the marker one frame earlier"), // STRIAMARKERSTEPKEYS (SR9370)
    ("marker-right", "move the marker one frame later"),
    ("align-start", "align the selection's starts to the primary clip"), ("align-end", "align the selection's ends to the primary clip"), ("align-here", "move the selection's starts to the playhead"), ("align-end-here", "move the selection's ends to the playhead"), // STRIAALIGNKEYS (SR9365)
    ("used", "select the clips that play this clip's source range"), ("unused", "name the reels no clip plays"), ("purge-unused", "remove the reels no clip plays"), // STRIASOURCEUSEDKEYS (SR9373)
    ("in-", "export in one frame earlier"), ("in+", "export in one frame later"), ("out-", "export out one frame earlier"), ("out+", "export out one frame later"), ("marks-here", "export marks to the playhead, length kept"), ("marks-all", "export marks over the whole programme"), // STRIAMARKSKEYS (SR9367)
    ("goto-edit", "go to where the last edit changed it"), ("goto-redo", "go to where the redo would change it"), ("goto-saved", "go to where it differs from the save"), // STRIAGOTOKEYS (SR9363)
    ("clip-center", "center the selection on the playhead"), // STRIACLIPCENTERKEY (SR9368)
    ("mark-selection", "marks over the selection's span"), ("mark-clip", "marks over the clip at the playhead"), ("mark-track", "marks over the track's span"), // STRIAMARKSPANKEYS (SR9371)
    ("select-linked", "add the selection's linked clips"), ("alone", "select the clip alone, not its group"), // STRIALINKSELECTKEY (SR9372)
    ("undo-all", "undo every step"), ("redo-all", "redo every step"), ("undo-saved", "undo back to the last save"), // STRIAUNDOKEYS (SR9369)
    ("marker-first", "go to the first marker"), ("marker-last", "go to the last marker"), // STRIAMARKEREDGEKEYS (SR9377)
    ("copy-here", "copy the selection to the playhead"), // STRIACOPYHEREKEYS (SR9374): the copy-here chord's phrase
    ("attrs-copy", "copy the clip's gain / fades / opacity"), ("attrs-paste", "paste gain / fades / opacity onto the selection"), // STRIAATTRSCLIPKEYS (SR9384)
    ("changed", "say how it differs from the save"), // STRIACHANGEDKEY (SR9378)
    ("mark-markers", "mark the export range between the markers around the playhead"), // STRIAMARKMARKERSKEY (SR9397)
    ("rows-up", "show the track row above"), ("rows-down", "show the track row below"), // STRIAROWSKEYS (SR9399)
    ("gap-close-all", "close every gap on the track"), ("gap-close-tracks", "close every gap on every track"), ("gap-close-sync", "close the gaps empty on every track"), // STRIAGAPCLOSEKEYS (SR9391)
    ("fill-gap", "clip end out to the next clip"), ("fill-gap-before", "clip start back to the previous clip"), // STRIAFILLGAPKEYS (SR9398)
    ("butt", "close the gaps between the selected clips on each track"), // STRIABUTTKEY (SR9409)
    ("track-dup", "copy the selected clip's track right after it"), // STRIATRACKDUPKEY (SR9408)
    ("used-prev", "select the previous clip of this clip's source"), ("used-next", "select the next clip of this clip's source"), // STRIAUSEDSTEPKEYS (SR9406)
    ("redo-saved", "redo forward to the last save"), // STRIAREDOSAVEDKEY (SR9413)
    ("goto-in", "go to the export in mark"), ("goto-out", "go to the export out mark"), // STRIAMARKSGOTOKEYS (SR9412)
    ("clip-center-marks", "center the selection on the marks' middle"), // STRIACENTERMARKSKEY (SR9410)
    ("marker-clips", "drop a marker at every clip start"), // STRIAMARKCLIPSKEY (SR9417)
    ("marker-selection", "drop a marker at every selected clip start"), // STRIAMARKERSELKEY (SR9442)
    ("help", "show / hide this help"),
    ("seek-", "seek back a step"), ("seek+", "seek forward a step"), // STRIAKHELPTRANSPORT (SR9147): the Player's Left / Right, its transport route's seek (file tail)
    ("key-for", "name the keys bound to a word"), // STRIAKEYFORHELP (SR9889): a keys-file chord bound to key-for reads a phrase
];

/// The phrase for a key's word ([`HELP`]); the word itself when it has none.
pub fn help_phrase(act: &'static str) -> &'static str {
    HELP.iter().find(|(a, _)| *a == act).map_or(act, |&(_, p)| p)
}

#[cfg(test)]
mod onekeys_tests {
    use super::*;
    use crate::editor::{EditorState, CUT_JUMP_KEYS, END_JUMP_KEYS, JUMP_KEYS};
    use crate::{Clip, Kind, Timeline};

    /// The verbs reachable on the host but not on the UnaOS ring (no row of theirs has a ring byte), measured at
    /// SR1301's cut: the cost of plan A1 (modifier bits on ring key events). The count may only shrink, except by a
    /// ruling that adds verbs. SR1301 pinned 143 as a bound (`<=`); the count at its cut (5bb59bf55) measures 141. At
    /// SR1305 (R134, the seat's MEASURE) it is 143 = 141 + `prev 10` / `next 10` (on Shift+Left / Shift+Right, modified
    /// keys the ring cannot carry); `prev` / `next`, `nudge-` / `nudge+`, `history` and the digits keep or gain a ring
    /// byte and `nudge-10` / `nudge+10` stay unreached on Ctrl+Left / Ctrl+Right. `keyrulings_r134_rows` holds it exact.
    const RING_UNREACHED_PIN: usize = 143;

    /// V1 and A1 hold A[0,20)@0 and B[0,10)@30, V2 holds B[0,10)@30; the playhead at 5, V1's first clip selected.
    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl.tracks[2].clips = alloc::vec![Clip::new(b, 0, 10, 30)];
        let mut st = EditorState::new(tl);
        st.seek(5);
        st.selection = Some((0, 0));
        st
    }

    fn verbs() -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for r in ROWS {
            if !out.contains(&r.verb) {
                out.push(r.verb);
            }
        }
        out
    }

    /// No two rows name the same key with the same modifiers, no host spelling is held twice, no ring byte is fired by
    /// two rows.
    #[test]
    fn onekeys_rows_unique() {
        for (i, r) in ROWS.iter().enumerate() {
            for q in &ROWS[..i] {
                assert!(!(q.key == r.key && q.mods == r.mods), "{:?}+{}: two rows ({} / {})", r.key, r.mods, q.verb, r.verb);
                for h in r.host {
                    assert!(!q.host.contains(h), "{h:?}: two rows");
                }
                let b = ring_byte(r.key, r.mods);
                assert!(b.is_none() || b != ring_byte(q.key, q.mods), "ring byte {b:?}: two rows ({} / {})", q.verb, r.verb);
            }
        }
    }

    /// The ring-key-name map is total over the table: every host spelling parses back to its row's key + modifiers,
    /// every ring byte a row has round-trips through [`ring_key`] and fires that row; a host row has a spelling, a
    /// ring-only row has none and has a byte.
    #[test]
    fn onekeys_ring_key_name_map_total() {
        for r in ROWS {
            for h in r.host {
                assert_eq!(parse_host(h), Some((r.key, r.mods)), "{h:?}");
                assert_eq!(host_row(h), Some(r), "{h:?}");
            }
            match ring_byte(r.key, r.mods) {
                Some(b) => {
                    assert_eq!(ring_key(b), Some((r.key, r.mods)), "byte {b:#04x}");
                    assert_eq!(ring_row(b), Some(r), "byte {b:#04x}");
                }
                None => assert_ne!(r.faces, Faces::Ring, "{}: a ring-only row with no byte", r.verb),
            }
            assert_eq!(r.host.is_empty(), r.faces == Faces::Ring, "{}: host spellings vs the faces column", r.verb);
            if r.faces == Faces::Both {
                assert!(ring_byte(r.key, r.mods).is_some(), "{}: answered on both faces with no ring byte", r.verb);
            }
        }
        for b in 0u8..=0xFF {
            if let Some((k, m)) = ring_key(b) {
                assert_eq!(ring_byte(k, m), Some(b), "byte {b:#04x}");
            }
        }
        assert_eq!(parse_host("Meta+Shift+Z"), parse_host("Shift+Meta+Z"), "the modifiers are a set");
        assert_eq!(parse_host("Ctrl+Ctrl+z"), None);
        assert_eq!(parse_host("Hyper+z"), None);
        assert_eq!(ring_byte(Key::Char('h'), CTRL), None, "Ctrl+h is BackSpace's byte");
    }

    /// Every row's word is in the one verb dispatch: an `Editor` row's word is answered by `EditorState::verb`, a
    /// `Face` row's word is not (so the column cannot lie); the rows of one word share one section and one answer.
    #[test]
    fn onekeys_every_verb_dispatches() {
        for r in ROWS {
            let answered = fixture().verb(r.verb).is_some();
            assert_eq!(answered, r.answer == Answer::Editor, "{}: EditorState::verb answered={answered}, column {:?}", r.verb, r.answer);
            for q in ROWS.iter().filter(|q| q.verb == r.verb) {
                assert_eq!((q.section, q.answer), (r.section, r.answer), "{}: two sections or answers", r.verb);
            }
        }
    }

    /// Every help row comes from a table row: one row per word of the host rows, in row order, its phrase the word's,
    /// each shown key a host spelling of a row of that word; the ring-only rows make no host help row.
    #[test]
    fn onekeys_help_rows_come_from_rows() {
        let rows = help_rows(&HOST_KEYS);
        let mut words: Vec<&'static str> = Vec::new();
        for r in ROWS.iter().filter(|r| !r.host.is_empty()) {
            if !words.contains(&r.verb) {
                words.push(r.verb);
            }
        }
        assert_eq!(rows.len(), words.len());
        for ((keys, phrase), w) in rows.iter().zip(&words) {
            assert_eq!(*phrase, help_phrase(w), "{w}");
            let shown: Vec<&str> = ROWS.iter().filter(|r| r.verb == *w).flat_map(|r| r.host.iter().copied()).filter_map(key_label).collect();
            assert_eq!(keys.split(" / ").filter(|k| !k.is_empty()).count(), shown.len(), "{w}: {keys}");
            for k in keys.split(" / ").filter(|k| !k.is_empty()) {
                assert!(shown.contains(&k), "{w}: {k} is no host spelling of its rows");
            }
        }
    }

    /// The host face's table is the rows' spellings in row order.
    #[test]
    fn onekeys_host_keys_are_the_rows() {
        let flat: Vec<(&str, &str)> = ROWS.iter().flat_map(|r| r.host.iter().map(move |h| (*h, r.verb))).collect();
        assert_eq!(HOST_KEYS.len(), HOST_LEN);
        assert_eq!(&HOST_KEYS[..], &flat[..]);
    }

    /// The kernel's jump-byte tables (editor.rs, read by the Player until it reads this table) agree with the map.
    #[test]
    fn onekeys_jump_tables_agree() {
        for (b, w) in JUMP_KEYS {
            assert_eq!(ring_row(b).map(|r| r.verb), Some(w), "byte {b:#04x}");
        }
        for (b, name, w) in CUT_JUMP_KEYS.iter().chain(END_JUMP_KEYS.iter()) {
            assert_eq!(ring_row(*b).map(|r| r.verb), Some(*w), "byte {b:#04x}");
            assert_eq!(host_verb(name), Some(*w), "{name}");
        }
    }

    /// The verbs the host reaches and the ring cannot (every row of theirs needs a modifier the ring does not carry);
    /// pinned so the count only shrinks.
    #[test]
    fn onekeys_ring_unreached_pin() {
        let unreached: Vec<&str> = verbs().into_iter().filter(|w| !ROWS.iter().any(|r| r.verb == *w && ring_byte(r.key, r.mods).is_some())).collect();
        assert!(unreached.len() <= RING_UNREACHED_PIN, "{} verbs unreached on the ring (pin {RING_UNREACHED_PIN}): {unreached:?}", unreached.len());
        assert!(!unreached.is_empty(), "a control: today's ABI carries no modifier");
    }

    /// STRIAKEYRULINGS (SR1305, R134): Left / Right are `prev` / `next` and b / B the nudge on BOTH faces (the host
    /// spelling and the ring byte fire the same row), Shift+Left / Shift+Right step ten, Ctrl+Left / Ctrl+Right nudge ten,
    /// h is history and the digits grade / opacity on both; no row is a count undo or plain H. The steps move only the
    /// playhead (one frame, no commit); the nudge moves the selection (one commit).
    #[test]
    fn keyrulings_r134_rows() {
        let both = [("Left", 0x1D, "prev"), ("Right", 0x1C, "next"), ("b", b'b', "nudge-"), ("B", b'B', "nudge+"), ("h", b'h', "history"), ("1", b'1', "bright-"), ("2", b'2', "bright+"), ("3", b'3', "contrast-"), ("4", b'4', "contrast+"), ("5", b'5', "sat-"), ("6", b'6', "sat+"), ("8", b'8', "opacity-"), ("9", b'9', "opacity+")];
        for (h, b, w) in both {
            assert_eq!(host_verb(h), Some(w), "{h}");
            assert_eq!(ring_row(b).map(|r| (r.verb, r.faces)), Some((w, Faces::Both)), "byte {b:#04x}");
        }
        assert_eq!((host_verb("\u{f702}"), host_verb("\u{f703}")), (Some("prev"), Some("next")), "AppKit's arrows");
        for (h, w) in [("Shift+Left", "prev 10"), ("Shift+Right", "next 10"), ("Ctrl+Left", "nudge-10"), ("Ctrl+Right", "nudge+10")] {
            let r = host_row(h).expect(h);
            assert_eq!((r.verb, r.faces, ring_byte(r.key, r.mods)), (w, Faces::Host, None), "{h}");
        }
        assert!(ROWS.iter().all(|r| !r.verb.starts_with("undo ")), "no count undo row (R134)");
        assert!(!ROWS.iter().any(|r| r.key == Key::Char('H') && r.mods == 0), "no plain H row (R134)");
        assert_eq!(ring_row(b'H'), None);

        let mut st = fixture();
        let (tl0, depth) = (st.timeline.clone(), st.undo_depth());
        for (w, want) in [("next", 6), ("prev", 5), ("next 10", 15), ("prev 10", 5), ("prev 10", 0), ("next 3", 3)] {
            assert_eq!(st.verb(w), Some(Ok(())), "{w}");
            assert_eq!(st.playhead, want, "{w}");
        }
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, depth), "a playhead step commits nothing");
        st.select(0, 0).unwrap(); // the nudge moves the selection set (`move_set`)
        assert_eq!(st.verb("nudge+"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips[0].at, st.undo_depth()), (1, depth + 1));
        assert_eq!(st.verb("nudge-"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips[0].at, st.undo_depth()), (0, depth + 2));

        for (v, d) in [("prev 10", Some(-10)), ("next 10", Some(10)), ("next 1", Some(1)), ("prev 0", None), ("next -3", None), ("prev x", None), ("prev 1 2", None), ("prev", None), ("nudge 10", None)] {
            assert_eq!(crate::editor::step_words(v), d, "{v}");
        }
        let unreached = verbs().into_iter().filter(|w| !ROWS.iter().any(|r| r.verb == *w && ring_byte(r.key, r.mods).is_some())).count();
        assert_eq!(unreached, RING_UNREACHED_PIN, "the pin is the measured count");
    }

    /// STRIAKEYRULINGS (SR1305, R134): the words of the six keys the ruling moved (Left / Right, Shift+Left / Shift+Right,
    /// b / B) and nudge by ten's chord.
    const R134_WORDS: [&str; 8] = ["prev", "next", "prev 10", "next 10", "nudge-", "nudge+", "nudge-10", "nudge+10"];

    /// The host help rows other than the rows of [`R134_WORDS`], as the help shows them (keys / phrase, one per line),
    /// FNV-1a: pinned at SR1301's cut (5bb59bf55, measured on the unchanged table), so `h` and the digits becoming
    /// `Faces::Both` change nothing a host user reads.
    const HELP_REST_FNV: u64 = 0x313a3a81a1e0299d;

    /// R134 moves only the six keys' rows on the host: every other help row is byte-identical to the cut's.
    #[test]
    fn keyrulings_host_help_rest_unchanged() {
        let mut text = String::new();
        let words: Vec<&'static str> = verbs();
        let rows = help_rows(&HOST_KEYS);
        let host_words: Vec<&'static str> = words.into_iter().filter(|w| ROWS.iter().any(|r| r.verb == *w && !r.host.is_empty())).collect();
        assert_eq!(rows.len(), host_words.len());
        for ((keys, phrase), w) in rows.iter().zip(&host_words) {
            if R134_WORDS.contains(w) {
                continue;
            }
            text.push_str(keys);
            text.push_str(" | ");
            text.push_str(phrase);
            text.push('\n');
        }
        let h = crate::view::fnv1a(text.as_bytes());
        assert_eq!(h, HELP_REST_FNV, "the host help rows outside R134's six keys moved: {h:#018x}");
    }
}
