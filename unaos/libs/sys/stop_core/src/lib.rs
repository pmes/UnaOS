// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STOPCORE: the family of running programs, one line for each program row.
//!
//! A program that ends leaves its children to its own parent, so whoever descends from a running program is found from it.
//! [`Family::ask`] marks a program and everybody who descends from it in one step, before any of them is ended: the caller
//! holds one lock around each call here. A child that a marked program still starts is marked with it. [`Family::next`]
//! then gives out who is to be ended, one after the other, until none is left.

#![no_std]

/// A program for its whole life: its row, and which life of the row it is.
pub type Who = (usize, u64);

#[derive(Clone, Copy)]
struct Line {
    /// The life of the program in this row, if one runs.
    life: Option<u64>,
    up: Option<Who>,
    /// 0 until it has one.
    pid: u64,
    /// It was asked to stop and has no way to be told.
    ending: bool,
    /// Somebody is ending it.
    taken: bool,
}
const NOBODY: Line = Line { life: None, up: None, pid: 0, ending: false, taken: false };

pub struct Family<const N: usize> {
    lines: [Line; N],
}

/// What an [`Family::ask`] came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub told: usize,
    /// These are ending now: they were not before.
    pub ending: usize,
    /// The program asked about is among them.
    pub first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// End this one; its pid. It is given out once, unless [`Family::again`] gives it back.
    End(Who, u64),
    /// Some are still ending, or have no pid yet: look again later.
    Wait,
    /// None is ending.
    Done,
}

impl<const N: usize> Default for Family<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Family<N> {
    pub const fn new() -> Self {
        Family { lines: [NOBODY; N] }
    }

    fn line(&mut self, who: Who) -> Option<&mut Line> {
        self.lines.get_mut(who.0).filter(|l| l.life == Some(who.1))
    }

    /// `child` is about to run, started by the running program `up`, or by the kernel.
    pub fn starts(&mut self, child: Who, up: Option<Who>) {
        let mut ending = false;
        if let Some(up) = up {
            match self.line(up) {
                Some(l) => ending = l.ending,
                None => self.starts(up, None), // the kernel started it and did not say so
            }
        }
        if let Some(l) = self.lines.get_mut(child.0) {
            *l = Line { life: Some(child.1), up, ending, ..NOBODY };
        }
    }

    pub fn named(&mut self, who: Who, pid: u64) {
        if let Some(l) = self.line(who) {
            l.pid = pid;
        }
    }

    /// `who` has ended.
    pub fn gone(&mut self, who: Who) {
        let Some(l) = self.line(who) else { return };
        let up = l.up;
        *l = NOBODY;
        for l in self.lines.iter_mut().filter(|l| l.up == Some(who)) {
            l.up = up;
        }
    }

    fn descends(&self, mut row: usize, from: Who) -> bool {
        // A parent is older than its child, so this ends.
        loop {
            let l = &self.lines[row];
            match l.up {
                _ if l.life.is_none() => return false,
                _ if (row, l.life) == (from.0, Some(from.1)) => return true,
                Some(up) if up.0 < N && self.lines[up.0].life == Some(up.1) => row = up.0,
                _ => return false,
            }
        }
    }

    /// Ask `who` and all its descendants to stop. `tell(row)` tells a program that wants to be told, and says if it does;
    /// the others are ending from now on. `None`: `who` does not run.
    pub fn ask(&mut self, who: Who, mut tell: impl FnMut(usize) -> bool) -> Option<Asked> {
        self.line(who)?;
        let mut n = Asked { told: 0, ending: 0, first: false };
        for row in 0..N {
            if self.lines[row].ending || !self.descends(row, who) {
                continue;
            }
            if tell(row) {
                n.told += 1;
            } else {
                self.lines[row].ending = true;
                n.ending += 1;
                n.first |= row == who.0;
            }
        }
        Some(n)
    }

    /// `who` is ended by somebody who does not ask [`Family::next`].
    pub fn take(&mut self, who: Who) {
        if let Some(l) = self.line(who) {
            l.taken = true;
        }
    }

    /// `who`, given out by [`Family::next`], could not be ended yet.
    pub fn again(&mut self, who: Who) {
        if let Some(l) = self.line(who) {
            l.taken = false;
        }
    }

    pub fn next(&mut self) -> Next {
        let mut answer = Next::Done;
        for (row, l) in self.lines.iter_mut().enumerate() {
            let Some(life) = l.life.filter(|_| l.ending) else { continue };
            if !l.taken && l.pid != 0 {
                l.taken = true;
                return Next::End((row, life), l.pid);
            }
            answer = Next::Wait;
        }
        answer
    }
}
