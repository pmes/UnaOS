// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10646, SR10649): the sound of an edit does not run on over a picture that stands. When the picture that
//! is due has not come for [`LATE_MS`], the clock and the sound stand too: so an edit whose pictures cannot keep up plays at
//! the speed they can, and its sound with them. It begins so as well: with its first picture.
//!
//! And it does not play in crumbs. After a stand it goes on when all the pictures of the next second are made ([`want`],
//! [`Store`]), so what is heard between two stands is a second or more. Where there is no memory for that second it goes on
//! without it, and when it stands again within ten seconds it stays on its picture, paused.
//!
//! No calls to the kernel here (play.rs makes them); handlers/stria/tests/stria_pace.rs compiles this file.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Sound goes on this long over the last picture, ms: a picture that is a little late is passed over, as in a film.
pub const LATE_MS: u64 = 200;
/// The window says that the edit plays with pauses when it stands again within this much play (ms) after the last time, or
/// has stood this long (ms). The wait for the first picture after a start or a move is neither.
const AGAIN_MS: u64 = 10_000;
const LONG_MS: u64 = 2_000;

/// What the pass has to do about the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    On,
    /// The clock stands from now: the stream is closed, what it has not played is kept.
    Stand,
    /// The pictures are there: the clock and the sound go on.
    Go,
    /// It goes on standing, and there is no memory to make a second of pictures first: the edit stays on this one, paused.
    Pause,
}

/// How the pictures of the next second are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Second {
    Made,
    Making,
    /// They are more than there is memory for.
    NoRoom,
}

#[derive(Default)]
pub struct Pace {
    /// Since when a picture is due and not there.
    owed: Option<u64>,
    /// Since when the clock stands.
    stood: Option<u64>,
    /// It stood in the middle of play: from here on pictures are made ahead.
    ahead: bool,
    /// When it last went on after that.
    went: Option<u64>,
    /// This stand, or the last, came too soon after that; and one of them did.
    soon: bool,
    again: bool,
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

    /// Pictures are made before they are due, and kept.
    pub fn ahead(&self) -> bool {
        self.ahead
    }

    /// The pass at `now` asked for its picture; `owed`: it is due and not there.
    pub fn seen(&mut self, now: u64, owed: bool, second: Second, rate: i64) -> Turn {
        if owed {
            let since = *self.owed.get_or_insert(now);
            if rate != 1 || self.stands() || now.saturating_sub(since) < LATE_MS {
                return Turn::On;
            }
            self.soon = self.went.is_some_and(|t| now.saturating_sub(t) < AGAIN_MS);
            self.again |= self.soon;
            (self.stood, self.ahead) = (Some(now), true);
            return Turn::Stand;
        }
        self.owed = None;
        if !self.stands() {
            return Turn::On;
        }
        match second {
            Second::Making if self.ahead => return Turn::On,
            Second::NoRoom if self.soon => return Turn::Pause, // one late picture is not enough (C64)
            _ => {}
        }
        self.stood = None;
        if self.ahead {
            self.went = Some(now);
        }
        Turn::Go
    }

    /// It stands again so soon that without room for a second it is paused.
    pub fn soon(&self) -> bool {
        self.stands() && self.soon
    }

    /// Whether the edit plays with pauses, as the window says it.
    pub fn slow(&self, now: u64) -> bool {
        self.again || self.ahead && self.stood.is_some_and(|t| now.saturating_sub(t) >= LONG_MS)
    }
}

/// What to make next: up to which tick the renderer is asked, or `None`: every picture that is due before `now + second` is
/// made. `next`: the first step not made yet, `None` at the edit's end. A step that is past already is passed over.
pub fn want(next: Option<i64>, now: i64, second: i64) -> Option<i64> {
    next.filter(|t| *t <= now.saturating_add(second)).map(|t| t.max(now))
}

/// Pictures are kept in pieces of this size: the heap serves a size by the next power of two, and a picture of 1080 lines
/// in one piece would take twice what it is.
const PIECE: usize = 1 << 20;
/// Where the pictures of a second do not fit, they are kept at a half, then a quarter, of their sides: softer, and it plays.
const SHRINK: [usize; 3] = [1, 2, 4];
/// So many kept pictures are made smaller for one new one at most.
const AGAIN: usize = 2;

struct Ready<H> {
    out_t: i64,
    size: (u32, u32),
    pieces: Vec<Vec<u8>>,
    /// It is kept at one over this of its sides.
    k: usize,
    cost: usize,
    _held: H,
}

impl<H> Ready<H> {
    /// It at its own size; `keep` made the room of `out`.
    fn whole(&self, out: &mut Vec<u8>) {
        let k = self.k;
        out.clear();
        if k == 1 {
            self.pieces.iter().for_each(|c| out.extend_from_slice(c));
            return;
        }
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        let kw = w.div_ceil(k);
        for y in 0..h {
            for x in 0..w {
                let at = (y / k * kw + x / k) * 4;
                out.extend_from_slice(&self.pieces[at / PIECE][at % PIECE..][..4]);
            }
        }
    }
}

/// Pictures (RGBA) made and not shown yet, in their order. `H`: what holds a picture's bytes in the program's account.
pub struct Store<H> {
    pics: VecDeque<Ready<H>>,
    /// What they take, and may take, with `whole`.
    bytes: usize,
    cap: usize,
    /// The next is kept at one over this of its sides.
    shrink: usize,
    exact: bool,
    /// The one on its way to the window.
    whole: Vec<u8>,
}

impl<H> Store<H> {
    pub fn new() -> Store<H> {
        Store { pics: VecDeque::new(), bytes: 0, cap: 0, shrink: 1, exact: false, whole: Vec::new() }
    }

    /// What a picture takes, kept at one over `k` of its sides.
    pub fn cost(size: (u32, u32), k: usize) -> usize {
        let side = |n: u32| (n as usize).div_ceil(k);
        let len = side(size.0).saturating_mul(side(size.1)).saturating_mul(4);
        let last = len % PIECE;
        (len - last).saturating_add(if last == 0 { 0 } else { last.next_power_of_two() })
    }

    fn one(size: (u32, u32)) -> usize {
        (size.0 as usize).saturating_mul(size.1 as usize).saturating_mul(4).checked_next_power_of_two().unwrap_or(usize::MAX)
    }

    /// Empty, for `n` pictures of `size` in `cap` bytes; `exact`: only at their own size. `false`: they do not fit.
    pub fn open(&mut self, cap: usize, n: usize, size: (u32, u32), exact: bool) -> bool {
        self.clear();
        (self.cap, self.exact) = (cap, exact);
        let fits = |k: &usize| Self::cost(size, *k).saturating_mul(n).saturating_add(Self::one(size)) <= cap;
        let k = SHRINK.into_iter().take(if exact { 1 } else { SHRINK.len() }).find(fits);
        self.shrink = k.unwrap_or(1);
        k.is_some()
    }

    pub fn shrink(&self) -> usize {
        self.shrink
    }

    pub fn clear(&mut self) {
        *self = Store::new();
    }

    pub fn is_empty(&self) -> bool {
        self.pics.is_empty()
    }

    /// Keep the picture of tick `out_t`. `false`: there is no memory for it.
    pub fn keep(&mut self, out_t: i64, size: (u32, u32), px: &[u8], hold: impl FnOnce(usize) -> Option<H>) -> bool {
        self.try_keep(out_t, size, px, hold).is_some()
    }

    /// The same, and where there is no memory for it, at the next smaller size before it gives up. Those kept before make room for
    /// it one at a time, the last first, [`AGAIN`] in one call at most: each is written out whole on the window's thread (C75).
    pub fn fit(&mut self, out_t: i64, size: (u32, u32), px: &[u8], hold: impl Fn(usize) -> Option<H>) -> bool {
        let mut again = 0;
        loop {
            if self.keep(out_t, size, px, &hold) {
                return true;
            }
            if self.exact {
                return false;
            }
            if let Some(i) = self.pics.iter().rposition(|p| p.k < self.shrink).filter(|_| again < AGAIN) {
                again += 1;
                self.smaller(i, &hold);
            } else if let Some(k) = SHRINK.into_iter().find(|k| *k > self.shrink) {
                self.shrink = k;
            } else {
                return false;
            }
        }
    }

    /// The `i`-th picture kept, at the size the next is kept at. Its own bytes are given back before the smaller ones are asked
    /// for, so only another program that takes them meanwhile loses it.
    fn smaller(&mut self, i: usize, hold: impl Fn(usize) -> Option<H>) {
        let Some(p) = self.pics.remove(i) else { return };
        let (out_t, size) = (p.out_t, p.size);
        self.bytes -= p.cost;
        p.whole(&mut self.whole);
        drop(p);
        let px = core::mem::take(&mut self.whole);
        if self.put(out_t, size, &px, hold).is_some() {
            // `put` adds at the end
            self.pics.make_contiguous()[i..].rotate_right(1);
        }
        self.whole = px;
    }

    fn try_keep(&mut self, out_t: i64, size: (u32, u32), px: &[u8], hold: impl FnOnce(usize) -> Option<H>) -> Option<()> {
        let (w, h) = (size.0 as usize, size.1 as usize);
        if w == 0 || h == 0 || px.len() != w.checked_mul(h)?.checked_mul(4)? {
            return None;
        }
        self.whole.clear();
        self.whole.try_reserve_exact(px.len()).ok()?;
        self.put(out_t, size, px, hold)
    }

    fn put(&mut self, out_t: i64, size: (u32, u32), px: &[u8], hold: impl FnOnce(usize) -> Option<H>) -> Option<()> {
        let (w, h, k) = (size.0 as usize, size.1 as usize, self.shrink);
        let cost = Self::cost(size, k);
        let bytes = self.bytes.checked_add(cost)?;
        if bytes.checked_add(Self::one(size))? > self.cap {
            return None;
        }
        self.pics.try_reserve(1).ok()?;
        let held = hold(cost)?;
        let (kw, kh) = (w.div_ceil(k), h.div_ceil(k));
        let len = kw * kh * 4;
        let mut pieces: Vec<Vec<u8>> = Vec::new();
        pieces.try_reserve_exact(len.div_ceil(PIECE)).ok()?;
        for at in (0..len).step_by(PIECE) {
            let mut v = Vec::new();
            v.try_reserve_exact(PIECE.min(len - at)).ok()?;
            if k == 1 {
                v.extend_from_slice(&px[at..len.min(at + PIECE)]);
            } else {
                // each kept pixel is the mean of the `k` by `k` it stands for
                for i in at / 4..len.min(at + PIECE) / 4 {
                    let (x, y) = (i % kw * k, i / kw * k);
                    let (mut sum, mut n) = ([0u32; 4], 0);
                    for r in y..h.min(y + k) {
                        for p in px[(r * w + x) * 4..(r * w + w.min(x + k)) * 4].chunks_exact(4) {
                            (0..4).for_each(|c| sum[c] += p[c] as u32);
                            n += 1;
                        }
                    }
                    v.extend_from_slice(&sum.map(|s| (s / n) as u8));
                }
            }
            pieces.push(v);
        }
        self.bytes = bytes;
        self.pics.push_back(Ready { out_t, size, pieces, k, cost, _held: held });
        Some(())
    }

    /// The newest picture due at `now`: its tick, its size and its pixels, and how many before it were passed over.
    pub fn due(&mut self, now: i64) -> Option<(i64, (u32, u32), &[u8], u64)> {
        let n = self.pics.iter().take_while(|p| p.out_t <= now).count();
        let mut last = None;
        for _ in 0..n {
            last = self.pics.pop_front();
            self.bytes -= last.as_ref().map_or(0, |p| p.cost);
        }
        let p = last?;
        p.whole(&mut self.whole);
        Some((p.out_t, p.size, &self.whole, n as u64 - 1))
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
