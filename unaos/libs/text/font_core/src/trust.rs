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
//! A record ages out ([`FORGET_MS`], or [`FORGET_ASKED`] questions when nobody tells the time), so no face is lost for good; each wait
//! with a strike in it is twice as long as the last. Hence a hostile font costs its strikes again after each wait, not one time ever.
//! A heap with no room is never a strike.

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
/// A face struck again waits twice as long as the last time, up to 2^6 times [`FORGET_MS`]: some eleven hours. One that kept clean for
/// as long as that begins anew.
const DOUBLINGS: u32 = 6;
/// Steps a face may spend on making dear things again, before the debt is forgotten: about a quarter of a second with software float. And
/// so many whole budgets of the thing, or one large title in a small cache would be enough.
const DEBT: u64 = 1 << 28;
const DEBT_BUDGETS: u64 = 8;
/// A debt that put no face out is kept for so many [`FORGET_MS`].
const DEBT_WAITS: u64 = 8;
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
    /// When it is to be forgotten: 0 for no record. All a sound face is asked at every question.
    until: Cell<u64>,
    /// Records with a strike in them that were forgotten, and when the last was.
    rounds: Cell<u32>,
    forgiven: Cell<u64>,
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
    /// `key` went over a budget, at `now` ms.
    pub fn strike(&self, key: u64, now: u64) {
        let mut o = self.over.borrow_mut();
        if !o.contains(&key) && o.len() < STRIKES {
            if o.is_empty() && now.saturating_sub(self.forgiven.get()) > FORGET_MS << DOUBLINGS {
                self.rounds.set(0);
            }
            o.push(key);
            self.since.set(now);
        }
        if o.len() >= STRIKES {
            self.broken.set(true);
        }
        drop(o);
        self.date();
    }
    /// Says anew when the record is old enough.
    fn date(&self) {
        // A debt alone puts nothing out, so there is no haste to forget it.
        let wait = if self.strikes() == 0 && self.trusted() { FORGET_MS * DEBT_WAITS } else { FORGET_MS << self.rounds.get().min(DOUBLINGS) };
        let none = self.debt.get() == 0 && self.strikes() == 0 && self.trusted();
        self.until.set(if none { 0 } else { self.since.get().saturating_add(wait) });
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
                self.broken.set(true);
            }
        }
        *w |= b;
        self.date();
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
        if self.until.get() == 0 || now < self.until.get() {
            return false;
        }
        let was = self.strikes() != 0 || !self.trusted();
        self.over.borrow_mut().clear();
        self.seen.borrow_mut().clear();
        self.debt.set(0);
        self.broken.set(false);
        self.until.set(0);
        if was {
            self.rounds.set(self.rounds.get().saturating_add(1));
            self.forgiven.set(now);
        }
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

/// The time records age by. A caller that tells the time ([`Clock::set`]) is believed. For one that never does, or whose time stands
/// still for [`STILL`] questions, the questions it asks are the clock: so many of them ([`FORGET_ASKED`]) are [`FORGET_MS`], few enough
/// that a screen that hardly changes gets its face back while it is looked at, and enough that a hostile font's strikes are spread thin.
/// A console's cell, and a text of one character, is a 64th of a question ([`CELLS`]): a screen of them is 20,000, and would bring a
/// hostile font back at every few lines of output; and a screen that draws nothing else gets its face back too.
#[derive(Default)]
pub(crate) struct Clock {
    now: u64,
    told: Option<u64>,
    /// Questions since the time last moved.
    still: u64,
    looked: u64,
    /// Characters asked for one at a time since the last whole question.
    cells: u32,
}

/// A record is forgotten after so many questions when nobody tells the time.
pub const FORGET_ASKED: u64 = 1024;
const STILL: u64 = 1 << 16;
/// So many characters asked for one at a time are one question.
pub const CELLS: u32 = 64;
/// How often the records are looked at when the time is told. When it is not, at every question: one comparison for each face.
const LOOK_MS: u64 = 1000;

impl Clock {
    pub fn now(&self) -> u64 {
        self.now
    }
    pub fn set(&mut self, ms: u64) -> bool {
        let moved = ms.saturating_sub(self.told.unwrap_or(ms));
        // One that went back counts on from there.
        if self.told != Some(ms) {
            self.still = 0;
        }
        self.told = Some(ms);
        self.now = self.now.saturating_add(moved);
        self.due()
    }
    /// One character of a grid.
    #[inline]
    pub fn cell(&mut self) -> bool {
        self.cells += 1;
        self.cells >= CELLS && {
            self.cells = 0;
            self.tick()
        }
    }
    /// One more question. `true` when the records are to be looked at.
    #[inline]
    pub fn tick(&mut self) -> bool {
        self.still += 1;
        if self.told.is_some() && self.still <= STILL {
            return false;
        }
        self.now = self.now.saturating_add(FORGET_MS.div_ceil(FORGET_ASKED));
        true
    }
    fn due(&mut self) -> bool {
        let due = self.now >= self.looked.saturating_add(LOOK_MS);
        if due {
            self.looked = self.now;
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
/// trusted, or known to go over on this, is left out, and one that goes over now is left out of a second try; a character that only it
/// has is still drawn from it, unshaped, while it is trusted. `advance` is the caller's memory of advances read from `gvar`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape(fonts: &[&Font], trust: &[&Trust], name: u64, now: u64, frame: Option<&FrameBudget>, text: &str, opts: &ShapeOptions, dir: Direction, extra: &[Tag], usable: &dyn Fn(usize, char) -> bool, advance: &dyn Fn(usize, u16) -> u16) -> (Vec<(usize, GlyphPos)>, Answer) {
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
        let glyphs = shape_fallback_on(&some, text, opts, dir, extra, &|k, c| usable(sel[k], c), &works, Some(&|k, g| advance(sel[k], g)));
        out = Some((glyphs.into_iter().map(|(k, g)| (sel[k], g)).collect::<Vec<_>>(), sel.len()));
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
        Some((mut o, asked)) => {
            if (0..fonts.len()).filter(|&i| trust[i].trusted()).count() > asked {
                for (i, g) in o.iter_mut().filter(|(_, g)| g.glyph == 0) {
                    let Some(c) = text.get(g.cluster..).and_then(|t| t.chars().next()) else { continue };
                    if let [(k, p)] = plain(fonts, trust, c.encode_utf8(&mut [0; 4]), usable)[..] {
                        if p.glyph != 0 {
                            (*i, *g) = (k, GlyphPos { cluster: g.cluster, ..p });
                        }
                    }
                }
            }
            (o, Answer::Whole)
        }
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

/// The advance of `gid`, and whether it may be kept. One that is known to go over, or goes over now, is the one `hmtx` stores. In the
/// middle of a text (`begun`) the frame pays and is not asked.
pub(crate) fn advance(font: &Font, trust: &Trust, now: u64, frame: Option<&FrameBudget>, begun: bool, gid: u16) -> (u16, bool) {
    let (name, stored) = (key(&[4, gid as u64], b""), font.advance_stored(gid));
    if !font.is_instanced() || !trust.trusted() || trust.knows(name) {
        return (stored, true);
    }
    if !begun && frame.is_some_and(|f| !f.open()) {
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
    advances: RefCell<BTreeMap<(u32, u16), u16>>,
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
            let was = self.trust.values().fold(false, |was, t| t.forgive(now) || was);
            if was {
                self.advances.borrow_mut().clear();
            }
            was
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
        let advance = |k: usize, g: u16| self.kept_advance(ids[k], fonts[k], trust[k], true, g);
        shape(fonts, &trust, key(&[2, opts.ligatures as u64], text.as_bytes()), self.clock.now(), self.frame.as_ref(), text, opts, dir, extra, usable, &advance)
    }
    /// The advance of `gid` in font units.
    pub fn advance(&mut self, id: u32, font: &Font, gid: u16) -> u16 {
        if !font.is_instanced() {
            return font.advance_stored(gid);
        }
        self.trust.entry(id).or_default();
        self.kept_advance(id, font, &self.trust[&id], false, gid)
    }
    fn kept_advance(&self, id: u32, font: &Font, trust: &Trust, begun: bool, gid: u16) -> u16 {
        if let Some(&a) = self.advances.borrow().get(&(id, gid)) {
            return a;
        }
        let (a, keep) = advance(font, trust, self.clock.now(), self.frame.as_ref(), begun, gid);
        if keep {
            let mut kept = self.advances.borrow_mut();
            if kept.len() >= KEPT {
                kept.clear();
            }
            kept.insert((id, gid), a);
        }
        a
    }
}
