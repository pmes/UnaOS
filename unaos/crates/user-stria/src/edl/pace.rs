// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10646): the sound of an edit does not run on over a picture that stands. When the picture that is due
//! has not come for [`LATE_MS`], the clock and the sound stand too, until it is there: so an edit whose pictures cannot keep
//! up plays at the speed they can, and its sound with them. It begins so as well: with its first picture.
//!
//! No calls to the kernel here (play.rs makes them); handlers/stria/tests/stria_pace.rs compiles this file.

use alloc::collections::VecDeque;

/// Sound goes on this long over the last picture, ms: a picture that is a little late is passed over, as in a film.
pub const LATE_MS: u64 = 200;
/// A stand of this length, ms, or a second one, and the window says why.
const SAY_MS: u64 = 500;

/// What the pass has to do about the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    On,
    /// The clock stands from now: the stream is closed, what it has not played is kept.
    Stand,
    /// The picture is there: the clock and the sound go on.
    Go,
}

#[derive(Default)]
pub struct Pace {
    /// Since when a picture is due and not there.
    owed: Option<u64>,
    /// Since when the clock stands.
    stood: Option<u64>,
    stands: u32,
    said: bool,
}

impl Pace {
    /// A renderer begins: with a sound (`rate` 1) the clock stands until its first picture. The shuttle has none, and only
    /// passes pictures over.
    pub fn start(now: u64, rate: i64) -> Pace {
        Pace { stood: (rate == 1).then_some(now), ..Pace::default() }
    }

    pub fn stands(&self) -> bool {
        self.stood.is_some()
    }

    /// The pass at `now` asked for its picture; `owed`: it is due and not there.
    pub fn seen(&mut self, now: u64, owed: bool, rate: i64) -> Turn {
        if !owed {
            self.owed = None;
            return if self.stood.take().is_some() { Turn::Go } else { Turn::On };
        }
        let since = *self.owed.get_or_insert(now);
        if rate != 1 || self.stands() || now.saturating_sub(since) < LATE_MS {
            return Turn::On;
        }
        (self.stood, self.stands) = (Some(now), self.stands + 1);
        Turn::Stand
    }

    /// Whether the window is to say now that the edit is slowed: once a renderer.
    pub fn say(&mut self, now: u64) -> bool {
        let long = self.stood.is_some_and(|t| now.saturating_sub(t) >= SAY_MS);
        !self.said && (long || self.stands >= 2) && {
            self.said = true;
            true
        }
    }
}

/// The sound a stream was given and has not played, in whole frames of [`FRAME`] bytes: at most what the stream itself holds.
/// When the clock stands the stream is closed and drops it, and the next one is given it first: no frame is lost or heard twice.
#[derive(Default)]
pub struct Queue {
    bytes: VecDeque<u8>,
    /// The programme's place (frames) of the first of them.
    from: u64,
    /// So many of them, from the first, the stream that is open now has.
    given: usize,
}

/// Bytes a frame: two channels of 16 bits.
pub const FRAME: usize = 4;

impl Queue {
    /// The stream took `pcm`, whose first frame is the programme's `at`.
    pub fn took(&mut self, at: u64, pcm: &[u8]) {
        if self.bytes.is_empty() {
            self.from = at;
        }
        self.bytes.extend(pcm);
        self.given = self.bytes.len();
    }

    /// The stream has played up to the programme's frame `at`.
    pub fn played(&mut self, at: u64) {
        let n = usize::try_from(at.saturating_sub(self.from)).unwrap_or(usize::MAX).saturating_mul(FRAME).min(self.given);
        self.bytes.drain(..n);
        self.given -= n;
        self.from += (n / FRAME) as u64;
    }

    /// The stream is closed: another has none of it yet.
    pub fn closed(&mut self) {
        self.given = 0;
    }

    /// Nothing waits to be given to the stream.
    pub fn given(&self) -> bool {
        self.given == self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// The programme's place of its first frame.
    pub fn from(&self) -> u64 {
        self.from
    }

    /// What waits is offered to `write`, which answers the bytes it took (whole frames; 0: no more now). The frames given.
    pub fn give(&mut self, max: usize, mut write: impl FnMut(&[u8]) -> usize) -> u64 {
        let mut frames = 0;
        while !self.given() {
            let (a, b) = self.bytes.as_slices();
            let next = if self.given < a.len() { &a[self.given..] } else { &b[self.given - a.len()..] };
            // the ring's end may be inside a frame
            let split;
            let next = if next.len() < FRAME {
                let mut f = [0; FRAME];
                (0..FRAME).for_each(|i| f[i] = self.bytes[self.given + i]);
                split = f;
                &split[..]
            } else {
                &next[..(next.len().min(max) / FRAME * FRAME).max(FRAME)]
            };
            let n = write(next) / FRAME * FRAME;
            if n == 0 {
                break;
            }
            self.given += n;
            frames += (n / FRAME) as u64;
        }
        frames
    }
}
