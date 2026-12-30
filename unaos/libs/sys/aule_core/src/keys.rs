// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The ONE key table: what a key does, and what the help sheet says of it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Left,
    Right,
    Enter,
    /// Esc or Backspace.
    Back,
    Help,
    Char(char),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Move(Key),
    Open,
    Back,
    Log,
    First,
    Next,
    Previous,
    Help,
    Quit,
}

/// (keys as shown, what they do, the keys, the act).
pub const KEYS: &[(&str, &str, &[Key], Act)] = &[
    ("Up, Down", "move", &[], Act::Move(Key::Up)),
    ("Page Up, Page Down", "move by a page", &[], Act::Move(Key::PageUp)),
    ("Home, End", "go to the start, the end; in a log, End shows new lines as they come", &[], Act::Move(Key::Home)),
    ("Left, Right", "in a log, see the rest of long lines", &[], Act::Move(Key::Left)),
    ("Enter", "open", &[Key::Enter], Act::Open),
    ("Esc", "back", &[Key::Back], Act::Back),
    ("l", "open the live log", &[Key::Char('l')], Act::Log),
    ("f", "first line that looks like an error", &[Key::Char('f')], Act::First),
    ("n, N", "the next, the previous one", &[Key::Char('n')], Act::Next),
    ("?", "these keys", &[Key::Char('?'), Key::Help], Act::Help),
    ("q", "quit; the builds go on", &[Key::Char('q')], Act::Quit),
];

pub fn act(key: Key) -> Option<Act> {
    match key {
        Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Left | Key::Right => Some(Act::Move(key)),
        Key::Char('N') => Some(Act::Previous),
        k => KEYS.iter().find(|r| r.2.contains(&k)).map(|r| r.3),
    }
}
