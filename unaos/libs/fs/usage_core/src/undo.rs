// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ONE STEP BACK (MATRIX-RENAME, LEDGER SR1917). CHARTER: Matrix — shared-core. What the window did, the last thing last: at most [`trash::UNDO`] steps,
//! in memory, for this window. Ctrl+Z does the opposite of one, by the same verbs, over nothing, and removes nothing: what was made goes to
//! the Trash. A thing is known by its number on the disk, so what has come to its place since is left alone.

use alloc::string::String;
use alloc::vec::Vec;

use crate::mend::Part;
use crate::trash::{self, Taken};

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// These went to the Trash, with what the by-size view had counted of each.
    ToTrash(Vec<(Taken, Option<Part>)>),
    /// What was at `from` is at `to`, in the same folder.
    Renamed { from: String, to: String, id: u64 },
    /// These went to another folder: moved (from, to, number), copied (to, number), and the originals of what is on another disk now.
    Carried { moved: Vec<(String, String, u64)>, copied: Vec<(String, u64)>, originals: Vec<(Taken, Option<Part>)> },
    /// A folder that was not there before.
    Made { path: String, id: u64 },
}

#[derive(Default)]
pub struct Journal(Vec<Step>);

impl Journal {
    pub fn push(&mut self, s: Step) {
        self.0.push(s);
        if self.0.len() > trash::UNDO {
            self.0.remove(0);
        }
    }
    pub fn pop(&mut self) -> Option<Step> {
        self.0.pop()
    }
    /// What `is` in the Trash no longer: no step brings it back.
    pub fn forget(&mut self, is: impl Fn(&Taken) -> bool) {
        for s in &mut self.0 {
            if let Step::ToTrash(v) | Step::Carried { originals: v, .. } = s {
                v.retain(|(t, _)| !is(t));
            }
        }
        self.0.retain(|s| !matches!(s, Step::ToTrash(v) if v.is_empty()));
    }
}
