// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHOOSING THINGS (KEY-TOGGLE, LEDGER SR1916; Peter, R140: "should integrate with the file browser and be fully interactive"). CHARTER: Matrix
//! — shared-core. What is chosen is one thing, and where the keys are is another. ONE rule for the list, the pictures, the Trash and by size:
//!
//! | | chosen then | |
//! |---|---|---|
//! | an arrow, a click | that thing alone | [`How::Alone`] |
//! | Ctrl and an arrow | what was | [`How::Move`] |
//! | Space, Ctrl and a click | that thing too, or no longer | [`How::Toggle`] |
//! | Shift and an arrow or a click | all from where the last of the others was, to here; back again, fewer | [`How::Stretch`] |
//! | Ctrl, Shift and either | those besides what was | [`How::More`] |
//!
//! The things are the rows of a view, by number; what is chosen is kept by path, so it stays with its things.

use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use crate::card::folder_of;
use crate::face::Mods;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Alone,
    Move,
    Toggle,
    Stretch,
    More,
}

impl How {
    /// A key that goes somewhere, with these held.
    pub fn key(m: Mods) -> How {
        match (m.shift, m.cmd) {
            (true, true) => How::More,
            (true, false) => How::Stretch,
            (false, true) => How::Move,
            _ => How::Alone,
        }
    }
    /// A press of the pointer, likewise.
    pub fn click(m: Mods) -> How {
        if m.cmd && !m.shift { How::Toggle } else { How::key(m) }
    }
}

/// The person went to row `to`, from `at` if the keys were anywhere. `from` is where a stretch begins; `path` is a row's, None where it
/// has none to be chosen by.
pub fn choose<'a>(set: &mut BTreeSet<String>, from: &mut Option<usize>, at: Option<usize>, to: usize, how: How, path: impl Fn(usize) -> Option<&'a str>) {
    match how {
        How::Move => return,
        How::Alone => {
            set.clear();
            set.extend(path(to).map(String::from));
        }
        How::Toggle => {
            if let Some(p) = path(to) {
                if !set.remove(p) {
                    set.insert(p.into());
                }
            }
        }
        How::Stretch | How::More => {
            let a = *from.get_or_insert(at.unwrap_or(to));
            if how == How::Stretch {
                set.clear();
            }
            set.extend((a.min(to)..=a.max(to)).filter_map(path).map(String::from));
            return;
        }
    }
    *from = Some(to);
}

/// `paths` without those that lie in another of them: what is done to a folder is done to what is in it.
pub fn outermost(paths: Vec<String>) -> Vec<String> {
    let all: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    let inside = |p: &str| {
        let mut p = p;
        loop {
            let up = folder_of(p);
            if up.is_empty() || up.len() >= p.len() {
                return false;
            }
            if all.contains(up) {
                return true;
            }
            p = up;
        }
    };
    let keep: Vec<bool> = paths.iter().map(|p| !inside(p)).collect();
    paths.into_iter().zip(keep).filter(|k| k.1).map(|k| k.0).collect()
}
