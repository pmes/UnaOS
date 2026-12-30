// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! The live log: a window of bounded size over a file that grows, and the places of the lines that look like errors.
//!
//! The end is in sight at once; the marks are found behind it, [`STEP`] bytes a turn. A log may be 500 MB: what is held is one
//! window, the marks and one cut line.

use crate::clean::clean;
use crate::host::{Refused, Stat};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

const WINDOW: u64 = 256 * 1024;
const CHUNK: usize = 64 * 1024;
/// Read for marks in one turn.
pub const STEP: usize = 4 * 1024 * 1024;
/// Characters of a line that are shown.
pub const LINE: usize = 4096;
/// Bytes at the start of a line that are looked at for a mark.
const LOOK: usize = 8 * 1024;
pub const MARKS: usize = 1_000;

/// What makes a line look like an error. The first six are `FAULT_PATTERNS` of unaos/arroyo (a test reads them there); the rest are
/// cargo's, rustc's, libtest's and arroyo's own. A mark only helps to find a place: it decides nothing.
pub const LOOKS_RED: &[&str] = &[
    "-> FAIL", "FAIL ::", "FAIL — ", "PANIC", "panicked at ", "EXCEPTION:",
    "error: ", "error[", "... FAILED", "test result: FAILED", "❌", "✖", "Traceback (most recent call last)", ": FAILED", " FAILED:",
];

pub fn looks_red(text: &str) -> bool {
    LOOKS_RED.iter().any(|p| text.contains(p))
}

/// The one file being looked at.
pub trait Source {
    fn stat(&mut self) -> Result<Stat, Refused>;
    fn read(&mut self, at: u64, buf: &mut [u8]) -> Result<usize, Refused>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Where the line starts in the file.
    pub at: u64,
    pub text: String,
    pub more: usize,
    pub red: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Log {
    stat: Option<Stat>,
    pub refused: Option<Refused>,
    /// It got shorter, or is another file, since it was opened here.
    pub started_over: bool,
    pub following: bool,
    /// The first line in sight, when not following.
    top: u64,
    /// The red line last gone to.
    pub at: Option<u64>,
    win_at: u64,
    /// The window begins at the start of a line; else its first line is the rest of one and is left out.
    win_whole: bool,
    win: Vec<u8>,
    marks: Vec<u64>,
    pub more_marks: bool,
    scanned: u64,
    /// The start of the line the scan stands in, and as much of it as is looked at.
    line_at: u64,
    line: Vec<u8>,
}

impl Log {
    pub fn new() -> Log {
        Log { following: true, ..Log::default() }
    }
    pub fn len(&self) -> u64 {
        self.stat.map_or(0, |s| s.len)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn written(&self) -> Option<u64> {
        self.stat.map(|s| s.written)
    }
    pub fn marks(&self) -> usize {
        self.marks.len()
    }
    /// How far the search for marks has come, while it is behind.
    pub fn reading(&self) -> Option<u64> {
        (self.scanned < self.len()).then_some(self.scanned)
    }

    /// One turn: looks at the file again and reads what is new, within bounds. True if anything changed.
    pub fn turn(&mut self, src: &mut dyn Source) -> bool {
        let stat = match src.stat() {
            Ok(s) => s,
            Err(e) => {
                // What was read stays in sight.
                let new = self.refused != Some(e);
                self.refused = Some(e);
                return new;
            }
        };
        let mut changed = self.refused.take().is_some() || self.stat != Some(stat);
        if self.stat.is_some_and(|old| old.id != stat.id || stat.len < old.len) {
            *self = Log { started_over: true, ..Log::new() };
        }
        self.stat = Some(stat);
        if changed && self.following {
            self.load(src, stat.len.saturating_sub(WINDOW), false);
        } else if changed && (self.win.len() as u64) < WINDOW {
            self.load(src, self.win_at, self.win_whole); // the end of the file was in the window, and has moved on
        }
        changed |= self.scan(src);
        changed
    }

    fn load(&mut self, src: &mut dyn Source, at: u64, whole: bool) {
        let want = usize::try_from(self.len().saturating_sub(at).min(WINDOW)).unwrap_or(0);
        let mut buf = vec![0u8; want];
        let mut got = 0;
        while got < want {
            match src.read(at.saturating_add(got as u64), &mut buf[got..]) {
                Ok(0) => break,
                Ok(n) => got = got.saturating_add(n).min(want),
                Err(e) => {
                    self.refused = Some(e);
                    break;
                }
            }
        }
        buf.truncate(got);
        self.win = buf;
        self.win_at = at;
        self.win_whole = whole || at == 0;
    }

    fn scan(&mut self, src: &mut dyn Source) -> bool {
        let mut left = STEP;
        let mut buf = vec![0u8; CHUNK];
        let from = self.scanned;
        while left > 0 && self.scanned < self.len() {
            let want = usize::try_from(self.len() - self.scanned).unwrap_or(CHUNK).min(CHUNK);
            let got = match src.read(self.scanned, &mut buf[..want]) {
                Ok(n) if n > 0 => n.min(want),
                Ok(_) => break,
                Err(e) => {
                    self.refused = Some(e);
                    break;
                }
            };
            for part in buf[..got].split_inclusive(|&b| b == b'\n') {
                let room = LOOK.saturating_sub(self.line.len()).min(part.len());
                self.line.extend_from_slice(&part[..room]);
                self.scanned = self.scanned.saturating_add(part.len() as u64);
                if part.last() == Some(&b'\n') {
                    let red = looks_red(&clean(&self.line, LOOK).0);
                    if red && self.marks.len() < MARKS {
                        self.marks.push(self.line_at);
                    } else if red {
                        self.more_marks = true;
                    }
                    self.line.clear();
                    self.line_at = self.scanned;
                }
            }
            left = left.saturating_sub(got);
        }
        self.scanned != from
    }

    /// The lines of the window: (start in the file, start and end in the window). The first is left out when it began before it.
    fn lines(&self) -> Vec<(u64, usize, usize)> {
        let mut out = Vec::new();
        let mut from = 0usize;
        if !self.win_whole {
            from = self.win.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
        }
        while from < self.win.len() {
            let to = self.win[from..].iter().position(|&b| b == b'\n').map_or(self.win.len(), |i| from + i + 1);
            out.push((self.win_at.saturating_add(from as u64), from, to));
            from = to;
        }
        out
    }

    fn row(&self, &(at, from, to): &(u64, usize, usize)) -> Row {
        let (text, more) = clean(&self.win[from..to], LINE);
        let red = looks_red(&text);
        Row { at, text, more, red }
    }

    /// At most `rows` lines in sight.
    pub fn rows(&self, rows: usize) -> Vec<Row> {
        let lines = self.lines();
        let from = if self.following {
            lines.len().saturating_sub(rows)
        } else {
            lines.iter().position(|l| l.0 >= self.top).unwrap_or(lines.len().saturating_sub(1))
        };
        lines.iter().skip(from).take(rows).map(|l| self.row(l)).collect()
    }

    /// Stands on the line at `at`, with half a window before it.
    fn stand(&mut self, src: &mut dyn Source, at: u64) {
        self.following = false;
        self.top = at;
        self.load(src, at.saturating_sub(WINDOW / 2), false);
        if !self.lines().iter().any(|l| l.0 == at) {
            self.load(src, at, true); // a line longer than half a window comes before it
        }
    }

    /// Moves by lines: up is negative. Past the last line it follows again.
    pub fn step(&mut self, src: &mut dyn Source, by: isize, rows: usize) {
        if self.following {
            if by >= 0 {
                return;
            }
            let lines = self.lines();
            self.top = lines.get(lines.len().saturating_sub(rows)).map_or(0, |l| l.0);
        }
        self.at = None;
        let top = self.top;
        self.stand(src, top);
        let lines = self.lines();
        let here = lines.iter().position(|l| l.0 >= top).unwrap_or(0);
        let to = here.saturating_add_signed(by);
        let last = lines.len().saturating_sub(rows);
        let at_end = self.win_at.saturating_add(self.win.len() as u64) >= self.len();
        if by > 0 && to >= last && at_end {
            self.end(src);
        } else if let Some(l) = lines.get(to.min(lines.len().saturating_sub(1))) {
            self.top = l.0;
        }
    }

    pub fn home(&mut self, src: &mut dyn Source) {
        self.at = None;
        self.stand(src, 0);
    }

    pub fn end(&mut self, src: &mut dyn Source) {
        self.at = None;
        self.following = true;
        self.load(src, self.len().saturating_sub(WINDOW), false);
    }

    fn go(&mut self, src: &mut dyn Source, mark: Option<u64>) -> bool {
        let Some(m) = mark else { return false };
        self.stand(src, m);
        // Two lines before it, so that it is read in its place.
        let lines = self.lines();
        if let Some(i) = lines.iter().position(|l| l.0 == m) {
            self.top = lines[i.saturating_sub(2)].0;
        }
        self.at = Some(m);
        true
    }
    pub fn first_red(&mut self, src: &mut dyn Source) -> bool {
        let m = self.marks.first().copied();
        self.go(src, m)
    }
    pub fn next_red(&mut self, src: &mut dyn Source) -> bool {
        let from = self.at.map_or(self.top, |a| a.saturating_add(1));
        let m = if self.following { None } else { self.marks.iter().copied().find(|&m| m >= from) };
        self.go(src, m)
    }
    pub fn previous_red(&mut self, src: &mut dyn Source) -> bool {
        let to = if self.following { u64::MAX } else { self.at.unwrap_or(self.top) };
        let m = self.marks.iter().copied().rev().find(|&m| m < to);
        self.go(src, m)
    }
}
