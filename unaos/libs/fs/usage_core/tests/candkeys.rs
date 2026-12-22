// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! USAGE-CANDIDATES-KEYS (LEDGER SR1615; R140: "it should integrate with the file browser and be fully interactive"): the
//! outdated list is worked by the keyboard as by the pointer: `c` opens it, Up and Down move a framed row, Space or
//! Enter picks it or puts it back, Delete hands the plan over. Until then those keys moved the hidden list's
//! selection, and Enter went into a folder nobody saw. Nothing is ever removed here: the view only asks.

mod common;
use common::*;

use usage_core::face::{Effect, Face, Input, Key, Mods, Panel, paint};

const NONE: Mods = Mods { shift: false, cmd: false };

fn key(f: &mut Face, k: Key) -> Vec<Effect> {
    f.input(Input::Key(k, NONE))
}
fn click(f: &mut Face, row: usize) {
    let pr = f.pane_rect();
    let (x, y) = (pr.x + 20, pr.y + row as i32 * 18 + 9);
    f.input(Input::Press { x, y, clicks: 1, mods: NONE });
    f.input(Input::Release { x, y });
}

#[test]
fn candkeys_the_keyboard_picks_what_the_pointer_does() {
    let u = usage_of(&mut volume());
    let (mut by_key, mut by_hand) = (Face::new(u.clone(), 960, 600), Face::new(u, 960, 600));
    for f in [&mut by_key, &mut by_hand] {
        key(f, Key::Char('c'));
        assert_eq!(f.panel, Panel::Candidates);
        assert!(f.cands.len() >= 3, "{}", f.cands.len());
    }
    let (crumbs, unmoved) = (by_key.crumbs(), paint(&by_key, None));
    // Nothing is picked before a row is chosen.
    key(&mut by_key, Key::Enter);
    assert!(by_key.picked.is_empty() && by_key.candidate_row().is_none());
    key(&mut by_key, Key::Down);
    assert_eq!(by_key.candidate_row(), Some(0));
    assert_ne!(paint(&by_key, None), unmoved, "the row is framed");
    key(&mut by_key, Key::Char(' '));
    key(&mut by_key, Key::Down);
    key(&mut by_key, Key::Down);
    key(&mut by_key, Key::Enter);
    click(&mut by_hand, 0);
    click(&mut by_hand, 2);
    assert_eq!((&by_key.picked, by_key.candidate_row()), (&vec![0, 2], Some(2)));
    assert_eq!(by_key.picked, by_hand.picked);
    assert_eq!(by_key.status(), by_hand.status());
    // The hidden list was not touched, and nothing was gone into.
    assert!(by_key.selected.is_empty());
    assert_eq!((by_key.crumbs(), by_key.panel), (crumbs, Panel::Candidates));
    // The same plan; the same key puts one back.
    let plan = |f: &mut Face| match key(f, Key::Delete).as_slice() {
        [Effect::Plan(p)] => p.clone(),
        o => panic!("{o:?}"),
    };
    assert_eq!(plan(&mut by_key), plan(&mut by_hand));
    key(&mut by_key, Key::Enter);
    assert_eq!(by_key.picked, [0]);
    // A click leaves the keyboard there, unframed (its frame is the keyboard's alone), and the next key goes on from it.
    click(&mut by_key, 1);
    assert_eq!(by_key.candidate_row(), None);
    key(&mut by_key, Key::Up);
    assert_eq!(by_key.candidate_row(), Some(0));
    // Both ends hold, and only rows on the screen are reached.
    key(&mut by_key, Key::Up);
    assert_eq!(by_key.candidate_row(), Some(0));
    for _ in 0..500 {
        key(&mut by_key, Key::Down);
    }
    let last = by_key.candidate_row().unwrap();
    assert!(last < by_key.cands.len() && (last as i32 + 1) * 18 <= by_key.pane_rect().h, "{last}");
    by_key.input(Input::Resize { w: 960, h: 90 });
    key(&mut by_key, Key::Up);
    assert!(by_key.candidate_row().is_none_or(|r| (r as i32 + 1) * 18 <= by_key.pane_rect().h));
    // Left and opened again: it starts afresh; the picks stay.
    key(&mut by_key, Key::Char('c'));
    assert_eq!(by_key.panel, Panel::List);
    key(&mut by_key, Key::Char('c'));
    assert_eq!((by_key.candidate_row(), by_key.picked.len()), (None, 2));
}
