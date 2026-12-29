// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! KEEPING WHAT IS SHOWN TRUE (BROWSER-FRESH, LEDGER SR1832; Peter: "creating and keeping thumbnails up to date is something all
//! OSes struggle with"). CHARTER: Matrix — shared-core. A folder on the screen goes on living: a photo is saved over, a file
//! comes, goes or gets another name. [`Changes`] is the one question a view asks about that, and [`Pane`] what it does with
//! the answer: a changed file's picture stays until the new one is in, and what was selected, where the person was and the
//! card stay with their things.
//!
//! **Who answers is the volume's business, not the view's.** A host looks: at what is on the screen, every so often
//! (`matrix::fresh`). UnaFS need not be asked over and over: a file's contents number comes with one stat, and its own
//! changes can tell the face by themselves (docs/dev/evidence/wave36-seat/thumbcards/unafs-needs.md).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::browse::{Pane, Row};
use crate::card::{Open, Preview};

/// What changed since it was last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    /// Files with other contents than what is shown of them was made from.
    pub files: Vec<String>,
    /// The folder's rows, when something came, went or has another name.
    pub rows: Option<Vec<Row>>,
    /// The path a thing had and the one it has, where the volume knows it to be the same.
    pub renamed: Vec<(String, String)>,
}

/// What a view asks of the volume under it.
pub trait Changes {
    /// What changed, in the folder shown and in the files `on_screen`, since the last answer; never waited for.
    fn since(&mut self, on_screen: &[&str]) -> Option<Changed>;
    /// SURFACE-LEAVE (LEDGER SR1836): whether what is shown can be seen at all. While it cannot, nothing need be looked at; when it can
    /// again, what changed meanwhile is to be found at once. The default, for who is told and does not look: nothing.
    fn looking(&mut self, _seen: bool) {}
}

impl Pane {
    /// The paths of the rows in view.
    pub fn on_screen(&self) -> Vec<&str> {
        self.rows()[crate::browse::visible(self.mode, self.view, self.rows().len())].iter().map(|r| r.path.as_str()).collect()
    }

    /// These files have other contents now: what is shown of them stays until what replaces it is in.
    pub fn changed(&mut self, files: &[String]) {
        for f in files {
            if self.pics.contains_key(f) {
                self.stale.insert(f.clone());
            }
            if let Some(i) = self.rows().iter().position(|r| r.path == *f) {
                self.shapes[i] = (0, 0);
            }
            if self.card.as_ref().is_some_and(|c| self.rows()[c.item].path == *f) {
                self.reopen();
            }
        }
    }

    /// The card is put together again from what its thing is now, the answer it has shown until there is another.
    fn reopen(&mut self) {
        self.again = self.card.take().and_then(|c| Some((c.answer?, c.about)));
    }

    /// The answer a card put together again had, asked for anew.
    pub(crate) fn resume(&mut self) {
        if let (Some(c), Some(a)) = (self.card.as_mut(), self.again.take()) {
            c.resume(a);
        }
    }

    /// The folder's rows are `rows` now. Each thing is known by its path, or by the name it has now; what was chosen and is
    /// gone is no longer; if that was all of it, the thing after what the keys were on is, else the one before it. The first thing on the screen keeps its height (at the top of the
    /// folder the view stays at the top). True when anything is different.
    pub fn relist(&mut self, rows: Vec<Row>, renamed: &[(String, String)]) -> bool {
        if rows == self.rows() {
            return false;
        }
        let first = self.first_whole().map(|i| (i, self.row_rect(i).y));
        let new_name: BTreeMap<&str, &str> = renamed.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let place: BTreeMap<&str, usize> = rows.iter().enumerate().map(|(i, r)| (r.path.as_str(), i)).collect();
        let to: Vec<Option<usize>> = self
            .rows()
            .iter()
            .map(|r| place.get(r.path.as_str()).or_else(|| place.get(new_name.get(r.path.as_str())?)).copied())
            .collect();
        let near = |i: usize| to[i..].iter().flatten().next().or_else(|| to[..i].iter().flatten().next_back()).copied();
        let mut shapes = alloc::vec![(0, 0); rows.len()];
        for (i, t) in to.iter().enumerate() {
            if let Some(t) = t {
                shapes[*t] = self.shapes[i];
            }
        }
        for (a, b) in renamed {
            if let Some(p) = self.pics.remove(a) {
                self.pics.insert(b.clone(), p);
            }
            if self.stale.remove(a) {
                self.stale.insert(b.clone());
            }
        }
        // The card: with its thing, or closed; one with another name says so.
        let named = self.card.as_ref().and_then(|c| to[c.item]).map(|t| rows[t].path.clone());
        let same = self.card.as_ref().is_some_and(|c| Some(&self.rows()[c.item].path) == named.as_ref());
        let had = !self.chosen.is_empty();
        self.chosen = self.rows().iter().zip(&to).filter(|(r, _)| self.chosen.contains(&r.path)).filter_map(|(_, t)| Some(rows[(*t)?].path.clone())).collect();
        self.from = self.from.and_then(near);
        self.browse.relisted(&to, near);
        if had && self.chosen.is_empty() {
            self.chosen.extend(self.browse.selected().map(|i| rows[i].path.clone()));
        }
        let first = first.and_then(|(i, y)| Some((near(i)?, y)));
        (self.shapes, self.back) = (shapes, None);
        let card = self.card.take();
        self.rows = rows;
        self.view.scroll = match first {
            Some((i, y)) if self.view.scroll > 0 => self.scroll_for(i, y),
            _ => 0,
        };
        if let (Some(mut c), Some(t)) = (card, self.browse.card().map(|c| c.0)) {
            let row = self.row_rect(t);
            if (c.item, c.cell) != (t, row) {
                c.item = t;
                c.moved(self.anchor(row, c.by_key), row, self.bounds);
            }
            self.card = Some(c);
            if !same {
                self.reopen();
            }
        }
        true
    }
}

impl<T> Open<T> {
    /// The answer it had before it was put together again, until the one asked for now is in.
    pub(crate) fn resume(&mut self, (had, about): (Preview, crate::About)) {
        self.about = about;
        if had != Preview::Pending {
            (self.answer, self.stale) = (Some(had), true);
        }
    }
}

