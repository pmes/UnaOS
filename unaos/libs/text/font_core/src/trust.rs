// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FONTSIZE (LEDGER SR10610): what is remembered of a face that went over a budget. An advance, a metric, a glyph or a text that went
//! over is a STRIKE and is not tried again while the record stands; a face with [`STRIKES`] of them is not trusted, and every question
//! about it is answered without a look at the font. The budgets are at least four times the largest need known of a real font.
//!
//! A face can also stay inside every budget and make things so large, or so dear, that the caches cannot keep them: each redraw would
//! make them again. Only what no real glyph comes near counts ([`dear`], [`VAST_EM2`]), and only when it is made AGAIN. Nothing pays
//! that back but time: an answer out of a cache says nothing about the font.
//!
//! A record ages out ([`FORGET_MS`]), so no face is lost for good; one that was put out waits twice as long each time. Hence a hostile
//! font costs its strikes again after each wait, not one time ever. A heap with no room is never a strike.

use crate::bidi::Direction;
use crate::budget::{FrameBudget, GlyphWork, ShapeWork, Work, ITEM};
use crate::layout::Tag;
use crate::shape::{shape_fallback_on, GlyphPos, ShapeOptions};
use crate::Font;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

/// Times a face may go over a budget before it is not trusted.
pub const STRIKES: usize = 8;
/// A record is forgotten this long after the face's last new strike: ten minutes.
pub const FORGET_MS: u64 = 10 * 60 * 1000;
/// A face put out again waits twice as long as the last time, up to 2^6 times [`FORGET_MS`]: some eleven hours.
const DOUBLINGS: u32 = 6;
/// Steps a face may spend on making dear things again, within one [`FORGET_MS`]: about a quarter of a second with software float. And
/// so many whole budgets of the thing, or one large title in a small cache would be enough.
const DEBT: u64 = 1 << 28;
const DEBT_BUDGETS: u64 = 8;
/// The largest box a real glyph is known to have is some 11 square ems of the size asked for; past this, and the pixels of a small
/// one's margins, it is vast.
pub(crate) const VAST_EM2: f32 = 16.0;
pub(crate) const VAST_MARGIN: f32 = 1024.0;
/// Words of the set of dear things made, one bit each.
const SEEN: usize = 64;

/// One face's record. Shared by reference: asking is not changing the engine.
#[derive(Default)]
pub struct Trust {
    /// What went over, by [`key`]: at most [`STRIKES`].
    over: RefCell<Vec<u64>>,
    broken: Cell<bool>,
    debt: Cell<u64>,
    /// When the record was begun or last added to, in ms.
    since: Cell<u64>,
    /// Times the face was put out.
    outs: Cell<u32>,
    /// All it has been charged.
    pub(crate) paid: Cell<u64>,
    seen: RefCell<Vec<u64>>,
}

impl Trust {
    #[inline]
    pub fn trusted(&self) -> bool {
        !self.broken.get()
    }
    /// Went over before.
    #[inline]
    pub fn knows(&self, key: u64) -> bool {
        self.over.borrow().contains(&key)
    }
    pub fn strikes(&self) -> usize {
        self.over.borrow().len()
    }
    fn out(&self) {
        if !self.broken.replace(true) {
            self.outs.set(self.outs.get() + 1);
        }
    }
    /// `key` went over a budget, at `now` ms.
    pub fn strike(&self, key: u64, now: u64) {
        let mut o = self.over.borrow_mut();
        if !o.contains(&key) && o.len() < STRIKES {
            o.push(key);
            self.since.set(now);
        }
        if o.len() >= STRIKES {
            self.out();
        }
    }
    pub(crate) fn pay(&self, steps: u64) {
        self.paid.set(self.paid.get().saturating_add(steps));
    }
    /// Something dear was made for `steps` of the `had` it might have cost: free the first time.
    pub(crate) fn made(&self, key: u64, steps: u64, had: u64, now: u64) {
        let mut s = self.seen.borrow_mut();
        if s.is_empty() {
            s.resize(SEEN, 0);
        }
        let (w, b) = (&mut s[(key >> 6) as usize % SEEN], 1u64 << (key & 63));
        if *w & b != 0 {
            if self.debt.get() == 0 && self.strikes() == 0 {
                self.since.set(now);
            }
            self.debt.set(self.debt.get().saturating_add(steps));
            if self.debt.get() > DEBT.max(had.saturating_mul(DEBT_BUDGETS)) {
                self.since.set(now);
                self.out();
            }
        }
        *w |= b;
    }
    /// `work` is what the thing named `key` was charged: past its budget is a strike, a dear one is noted. Whether it was over.
    pub(crate) fn charge(&self, key: u64, work: &Work, now: u64) -> bool {
        let (paid, had) = work.count();
        self.pay(paid);
        if work.spent() {
            self.strike(key, now);
        } else if dear(paid, had) {
            self.made(key, paid, had, now);
        }
        work.spent()
    }
    /// Forgets a record that is old enough. `true` when something was remembered as over, so what was kept in its place is to go too.
    pub fn forgive(&self, now: u64) -> bool {
        let wait = FORGET_MS << self.outs.get().saturating_sub(1).min(DOUBLINGS);
        if self.debt.get() == 0 && self.strikes() == 0 && self.trusted() || now.saturating_sub(self.since.get()) < wait {
            return false;
        }
        let was = self.strikes() != 0 || !self.trusted();
        self.over.borrow_mut().clear();
        self.seen.borrow_mut().clear();
        self.debt.set(0);
        self.broken.set(false);
        was
    }
}

/// A quarter of the budget is the most a real font is known to need: more than that is dear.
pub(crate) fn dear(paid: u64, had: u64) -> bool {
    paid > had / 4
}

/// The name a thing is remembered by: FNV-1a over what it is asked with, mixed so its low bits are as good as its high ones.
pub fn key(parts: &[u64], text: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in parts.iter().flat_map(|p| p.to_le_bytes()).chain(text.iter().copied()) {
        h = (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h ^ h >> 32
}

/// The time records age by. A caller that tells the time ([`Clock::set`]) is believed; for one that never does, the questions it asks
/// are a slow clock: eight to the millisecond, so ten minutes are some five million cells or lines drawn.
#[derive(Default)]
pub(crate) struct Clock {
    asked: u64,
    told: Option<u64>,
    looked: u64,
}

const ASKED_PER_MS: u64 = 8;
/// How often the records are looked at.
const LOOK_MS: u64 = 1000;

impl Clock {
    pub fn now(&self) -> u64 {
        self.told.unwrap_or(self.asked / ASKED_PER_MS)
    }
    pub fn set(&mut self, ms: u64) -> bool {
        self.told = Some(ms.max(self.told.unwrap_or(0)));
        self.due()
    }
    /// One more question. `true` when the records are to be looked at.
    #[inline]
    pub fn tick(&mut self) -> bool {
        self.asked += 1;
        self.asked % (ASKED_PER_MS * LOOK_MS) == 0 && self.told.is_none() && self.due()
    }
    fn due(&mut self) -> bool {
        let now = self.now();
        let due = now >= self.looked.saturating_add(LOOK_MS);
        if due {
            self.looked = now;
        }
        due
    }
}

/// How an answer came about, and so whether it may be kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The font's own.
    Whole,
    /// Every face that is left went over a budget on this before: characters side by side, no layout tables. It may be kept.
    Plain,
    /// The same, because the [`FrameBudget`] is spent: for this frame only.
    PutOff,
}

/// The one road of shaping for callers that remember: `fonts` with their records, the thing asked named `name`. A face that is not
/// trusted, or known to go over on this, is left out, and one that goes over now is left out of a second try.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape(fonts: &[&Font], trust: &[&Trust], name: u64, now: u64, frame: Option<&FrameBudget>, text: &str, opts: &ShapeOptions, dir: Direction, extra: &[Tag], usable: &dyn Fn(usize, char) -> bool) -> (Vec<(usize, GlyphPos)>, Answer) {
    let mut out = None;
    for _ in 0..2 {
        let sel: Vec<usize> = (0..fonts.len()).filter(|&i| trust[i].trusted() && !trust[i].knows(name)).collect();
        if sel.is_empty() {
            break;
        }
        if frame.is_some_and(|f| !f.open()) {
            return (plain(fonts, trust, text, usable), Answer::PutOff);
        }
        let some: Vec<&Font> = sel.iter().map(|&i| fonts[i]).collect();
        let works: Vec<ShapeWork> = sel.iter().map(|_| ShapeWork::of("")).collect();
        let glyphs = shape_fallback_on(&some, text, opts, dir, extra, &|k, c| usable(sel[k], c), &works);
        out = Some(glyphs.into_iter().map(|(k, g)| (sel[k], g)).collect());
        let mut over = false;
        for (&i, w) in sel.iter().zip(&works) {
            trust[i].charge(name, &w.steps, now);
            if w.over() {
                trust[i].strike(name, now);
                over = true;
            }
            if let Some(f) = frame {
                f.pay(w.steps.count().0);
            }
        }
        if !over {
            break;
        }
    }
    match out {
        Some(o) => (o, Answer::Whole),
        None => (plain(fonts, trust, text, usable), Answer::Plain),
    }
}

/// Characters side by side, each from the first trusted face that has it, at the advance `hmtx` gives: a few searches each.
fn plain(fonts: &[&Font], trust: &[&Trust], text: &str, usable: &dyn Fn(usize, char) -> bool) -> Vec<(usize, GlyphPos)> {
    let sel: Vec<usize> = (0..fonts.len()).filter(|&i| trust[i].trusted()).collect();
    let Some(&first) = sel.first() else { return Vec::new() };
    let ink = text.char_indices().filter(|&(_, c)| !crate::ucd::is_default_ignorable(c) && !c.is_control());
    ink.map(|(cluster, c)| {
        let has = |&i: &usize| Some((i, fonts[i].glyph_index(c))).filter(|&(_, g)| g != 0 && usable(i, c));
        let (i, glyph) = sel.iter().find_map(has).unwrap_or((first, 0));
        (i, GlyphPos { glyph, cluster, x_advance: fonts[i].advance_stored(glyph) as i32, x_offset: 0, y_offset: 0 })
    })
    .collect()
}

/// The advance of `gid`, and whether it may be kept. One that is known to go over, or goes over now, is the one `hmtx` stores.
pub(crate) fn advance(font: &Font, trust: &Trust, now: u64, frame: Option<&FrameBudget>, gid: u16) -> (u16, bool) {
    let (name, stored) = (key(&[4, gid as u64], b""), font.advance_stored(gid));
    if !font.is_instanced() || !trust.trusted() || trust.knows(name) {
        return (stored, true);
    }
    if frame.is_some_and(|f| !f.open()) {
        return (stored, false);
    }
    let work = Work::new(ITEM);
    let a = font.advance_in(gid, &work);
    let over = trust.charge(name, &work, now);
    if let Some(f) = frame {
        f.pay(work.count().0);
    }
    (if over { stored } else { a }, true)
}

/// For a program that keeps its own caches of shaped texts and glyphs: the records of its faces, by the ids it gives them, their
/// advances, its clock and its frame. Everything it asks of a font goes through here, so it asks as [`crate::ui::Engine`] does.
#[derive(Default)]
pub struct Book {
    trust: BTreeMap<u32, Trust>,
    advances: BTreeMap<(u32, u16), u16>,
    clock: Clock,
    frame: Option<FrameBudget>,
}

/// Advances a [`Book`] or an engine keeps.
pub(crate) const KEPT: usize = 1 << 14;

impl Book {
    /// The time, in ms from any start. `true` when a record was forgotten: glyphs and texts kept in place of what went over are to go.
    pub fn set_now(&mut self, ms: u64) -> bool {
        self.clock.set(ms) && {
            let now = self.clock.now();
            self.trust.values().fold(false, |was, t| t.forgive(now) || was)
        }
    }
    pub fn begin_frame(&mut self, frame: FrameBudget) {
        self.frame = Some(frame);
    }
    /// The frame that was begun, to be asked whether it put something off and what the next may cost.
    pub fn end_frame(&mut self) -> Option<FrameBudget> {
        self.frame.take()
    }
    /// Whether a frame is begun and something was put off in it.
    pub fn put_off(&self) -> bool {
        self.frame.as_ref().is_some_and(FrameBudget::put_off)
    }
    pub fn framed(&self) -> bool {
        self.frame.is_some()
    }
    pub fn trusted(&self, id: u32) -> bool {
        self.trust.get(&id).is_none_or(Trust::trusted)
    }
    pub fn knows(&self, id: u32, key: u64) -> bool {
        self.trust.get(&id).is_some_and(|t| t.knows(key))
    }
    pub fn strike(&mut self, id: u32, key: u64) {
        let now = self.clock.now();
        self.trust.entry(id).or_default().strike(key, now);
    }
    /// Whether the frame has room for one more new thing; [`Book::pay`] says what it took.
    pub fn open(&self) -> bool {
        self.frame.as_ref().is_none_or(FrameBudget::open)
    }
    pub fn pay(&self, steps: u64) {
        if let Some(f) = &self.frame {
            f.pay(steps);
        }
    }
    /// The outline of `gid`, for a caller that draws it itself; `None` when it is missing or malformed, and past its budget too, which
    /// is a strike under `name`.
    pub fn glyph_path(&mut self, id: u32, font: &Font, gid: u16, name: u64) -> Option<crate::Path> {
        let work = GlyphWork::new();
        let p = font.glyph_path_in(gid, &work);
        self.pay(work.steps.count().0);
        if work.steps.spent() || work.components.spent() {
            self.strike(id, name);
        }
        p
    }
    /// `text` over the faces `ids`, whose fonts are `fonts`.
    #[allow(clippy::too_many_arguments)]
    pub fn shape(&mut self, ids: &[u32], fonts: &[&Font], text: &str, opts: &ShapeOptions, dir: Direction, extra: &[Tag], usable: &dyn Fn(usize, char) -> bool) -> (Vec<(usize, GlyphPos)>, Answer) {
        for &id in ids {
            self.trust.entry(id).or_default();
        }
        let trust: Vec<&Trust> = ids.iter().filter_map(|id| self.trust.get(id)).collect();
        shape(fonts, &trust, key(&[2, opts.ligatures as u64], text.as_bytes()), self.clock.now(), self.frame.as_ref(), text, opts, dir, extra, usable)
    }
    /// The advance of `gid` in font units.
    pub fn advance(&mut self, id: u32, font: &Font, gid: u16) -> u16 {
        if !font.is_instanced() {
            return font.advance_stored(gid);
        }
        if let Some(&a) = self.advances.get(&(id, gid)) {
            return a;
        }
        let (a, keep) = advance(font, self.trust.entry(id).or_default(), self.clock.now(), self.frame.as_ref(), gid);
        if keep {
            if self.advances.len() >= KEPT {
                self.advances.clear();
            }
            self.advances.insert((id, gid), a);
        }
        a
    }
}
