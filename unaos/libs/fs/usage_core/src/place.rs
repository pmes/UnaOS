// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THE TRASH AS A PLACE (MATRIX-TRASH-EMPTY, LEDGER SR1858; Peter, R140: "should integrate with the file browser and be fully interactive").
//! CHARTER: Matrix — shared-core. What is in it, the last thing first: each thing's picture, its name, where it was, when it
//! went, how big it is, and the browser's own card ([`Pane`]).
//!
//! | here | |
//! |---|---|
//! | click, Up, Down, Page Up, Page Down, Home, End, Space, Ctrl+A | choose, by [`crate::choose`]'s rule |
//! | double click, Enter | everything chosen goes back to where it was |
//! | `e`, a click on "Empty" | the question; `t`, Esc, Backspace, a click on the bar: back to the window |
//!
//! | while it asks | |
//! |---|---|
//! | Enter, Esc, a click elsewhere, any other key | everything is kept |
//! | `e` again, held or pressed | nothing: it is no answer |
//! | Right, then Enter; a click on "Remove them" | they are removed |

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::browse::{Known, Mode, Pane, ROW_H, Row, View, content_h, list_name_x, paint_list_on, scroll_to_show, step, visible};
use crate::card::{Previews, wrap};
use crate::choose::How;
use crate::face::{Input, Key, SEP, Text, fill, frame, rgba, tok};
use crate::grid;
use crate::trash::{self, Agreed, Frees, Question, Thing, Weight, Weights};
use crate::treemap::Rect;
use crate::window::{BAR_H, far_keys, more_keys, trash_mark};
use crate::words;

/// The question's buttons.
const BUTTON_H: i32 = 20;
const LINE: i32 = 16;

pub struct Place {
    things: Vec<Thing>,
    pane: Pane,
    each: Vec<Option<Weight>>,
    all: Option<Frees>,
    unit: u64,
    now: u64,
    /// To be asked as soon as everything is counted.
    pub(crate) asking: bool,
    question: Option<Question>,
    pub(crate) emptying: bool,
}

/// What a person did here, for the window.
pub(crate) enum Does {
    /// `true`: the picture may have changed.
    Here(bool),
    Leave,
    /// These go back.
    Back(Vec<usize>),
    Empty(Agreed),
    Says(&'static str),
}

fn rows(things: &[Thing]) -> Vec<Row> {
    things.iter().map(|t| Row { path: t.at.clone(), name: t.name().into(), kind: t.facts.kind, depth: 0 }).collect()
}

/// The word "Empty" in the bar.
pub fn empty_button(w: i32) -> Rect {
    Rect::new(trash_mark(w).x - 56, 0, 52, BAR_H - 1)
}

impl Place {
    pub(crate) fn new(mut things: Vec<Thing>, view: View, bounds: Rect) -> Place {
        sort(&mut things);
        let pane = Pane::new(rows(&things), Mode::List, view, bounds);
        Place { each: alloc::vec![None; things.len()], things, pane, all: None, unit: 1, now: 0, asking: false, question: None, emptying: false }
    }
    pub fn things(&self) -> &[Thing] {
        &self.things
    }
    pub fn pane(&self) -> &Pane {
        &self.pane
    }
    pub fn question(&self) -> Option<&Question> {
        self.question.as_ref()
    }
    /// How far thing `i` is counted.
    pub fn weight(&self, i: usize) -> Option<Weight> {
        self.each[i]
    }
    /// It changes by itself: it is being counted or emptied.
    pub(crate) fn waits(&self) -> bool {
        self.emptying || (self.all.is_none() && !self.things.is_empty())
    }

    /// What is in the Trash now. Each thing keeps its place; what was selected and is gone gives way to the next.
    pub(crate) fn again(&mut self, mut things: Vec<Thing>) {
        sort(&mut things);
        self.pane.relist(rows(&things), &[]);
        self.each = alloc::vec![None; things.len()];
        (self.things, self.all, self.question) = (things, None, None);
    }

    pub(crate) fn resize(&mut self, view: View, bounds: Rect) {
        self.pane.resize(view, bounds);
    }
    pub(crate) fn scroll(&mut self, dy: i32, ms: u64) -> bool {
        let v = self.pane.view();
        let to = v.scroll.saturating_add(dy).clamp(0, (content_h(Mode::List, v.w, self.things.len()) - v.h).max(0));
        if to != v.scroll {
            self.pane.scroll_to(to, ms);
        }
        to != v.scroll
    }
    pub(crate) fn tick(&mut self, ms: u64) {
        self.pane.tick(ms);
    }
    pub(crate) fn left(&mut self, ms: u64) {
        self.pane.pointer(None, ms);
    }

    pub(crate) fn input(&mut self, ev: Input, (w, h): (i32, i32), ms: u64) -> Does {
        if self.question.is_some() {
            return self.answer(ev, w, h);
        }
        if !matches!(ev, Input::Move { .. } | Input::Release { .. }) {
            self.asking = false;
        }
        match ev {
            Input::Move { x, y } => {
                let had = self.pane.card().is_some();
                self.pane.pointer((y >= BAR_H).then_some((x, y - BAR_H)), ms);
                return Does::Here(had != self.pane.card().is_some());
            }
            Input::Press { x, y, .. } if empty_button(w).contains(x, y) => return self.ask(),
            Input::Press { y, .. } if y < BAR_H => return Does::Leave,
            Input::Press { x, y, clicks, mods } => {
                let Some(row) = self.pane.row_at((x, y - BAR_H)) else { return Does::Here(false) };
                self.pane.go(row, How::click(mods), None);
                if clicks >= 2 {
                    return Does::Back(alloc::vec![row]);
                }
            }
            Input::Key(Key::Esc, _) if self.pane.card().is_some() => self.pane.escape(),
            Input::Key(Key::Esc, _) if self.pane.let_go() => {}
            Input::Key(Key::Esc | Key::Back | Key::Char('t'), _) => return Does::Leave,
            Input::Key(Key::Enter, _) => {
                let chosen = self.pane.chosen();
                if !chosen.is_empty() {
                    return Does::Back(chosen);
                }
                if self.pane.selected().is_some() {
                    return Does::Says(words::NOTHING_CHOSEN);
                }
            }
            Input::Key(Key::All, _) => self.pane.choose_all(),
            Input::Key(Key::Char(' '), _) => return Does::Here(self.pane.toggle()),
            Input::Key(Key::Char('e'), _) => return self.ask(),
            Input::Key(Key::Delete, _) if self.pane.selected().is_some() => return Does::Says(trash::ALREADY),
            Input::Key(k @ (Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End), mods) if !self.things.is_empty() => {
                let v = self.pane.view();
                let Some(to) = step(k, self.pane.selected(), self.things.len(), Mode::List, v) else { return Does::Here(false) };
                self.scroll(scroll_to_show(Mode::List, v, to) - v.scroll, ms);
                self.pane.go(to, How::key(mods), Some(ms));
            }
            _ => return Does::Here(false),
        }
        Does::Here(true)
    }

    /// To be emptied: the question, once everything is counted.
    fn ask(&mut self) -> Does {
        if self.emptying {
            return Does::Says(trash::EMPTYING);
        }
        if self.things.is_empty() {
            return Does::Says(trash::EMPTY);
        }
        self.asking = true;
        self.asked();
        if self.question.is_some() { Does::Here(true) } else { Does::Says(trash::COUNTING) }
    }

    fn asked(&mut self) {
        if let (true, Some(all)) = (self.asking, self.all) {
            self.question = Some(Question::of(&self.things, all, self.unit));
            self.asking = false;
            self.pane.escape();
        }
    }

    fn answer(&mut self, ev: Input, w: i32, h: i32) -> Does {
        let Some(q) = &mut self.question else { return Does::Here(false) };
        let remove = match ev {
            Input::Move { .. } | Input::Release { .. } | Input::Key(Key::Char('e'), _) => return Does::Here(false),
            Input::Key(Key::Right, _) => {
                q.remove = true;
                return Does::Here(true);
            }
            Input::Key(Key::Left, _) => {
                q.remove = false;
                return Does::Here(true);
            }
            Input::Key(Key::Enter, _) => q.remove,
            Input::Press { x, y, .. } => buttons(q, w, h).1.contains(x, y),
            _ => false,
        };
        match self.question.take() {
            Some(q) if remove => Does::Empty(q.yes()),
            _ => Does::Here(true),
        }
    }

    /// The face's frame pass here: what is counted, the card, the pictures.
    pub(crate) fn poll(&mut self, s: Weights, previews: &mut dyn Previews) -> bool {
        let mut changed = false;
        if !self.things.is_empty() && s.each.len() == self.things.len() {
            // As the bin has them; here the last to go is first.
            let each: Vec<Option<Weight>> = self.things.iter().map(|t| s.each[t.order]).collect();
            changed = each != self.each || self.all != s.all;
            (self.each, self.all, self.unit, self.now) = (each, s.all, s.unit, s.now);
        }
        let asks = self.question.is_none();
        self.asked();
        changed |= asks && self.question.is_some();
        let (things, each, unit, now) = (&self.things, &self.each, self.unit, self.now);
        let at = |p: &str| things.iter().position(|t| t.at == p);
        let says = |p: &str| at(p).map_or_else(|| Thing::unknown(p), |i| things[i].content(each[i], unit, now));
        changed | self.pane.poll(Known::Says(&says), &mut |p| at(p).map(|i| things[i].facts.clone()), previews)
    }

    pub(crate) fn paint(&self, px: &mut [u8], w: i32, h: i32, d: bool, mut labels: Option<&mut dyn Text>) {
        use palette_core as p;
        let v = self.pane.view();
        paint_list_on(self.pane.rows(), v, px, h, BAR_H, &|i| (self.pane.is_chosen(i), self.pane.framed(i)), &|q| self.pane.picture(q).cloned(), d, None);
        if let Some(t) = labels.as_deref_mut() {
            let (ink, soft) = (tok(p::TEXT_PRIMARY, d), tok(p::TEXT_SECONDARY, d));
            let x = list_name_x(0);
            // From the right: how big, when, from where; a narrow window drops the last two, in that order.
            let size = w - 84;
            let when = if w >= 420 { size - 108 } else { size };
            let from = if w >= 640 { x + (when - x) * 45 / 100 } else { when };
            for i in visible(Mode::List, v, self.things.len()) {
                let (thing, y) = (&self.things[i], BAR_H + i as i32 * ROW_H - v.scroll + 18);
                let mut put = |s: &str, (x0, x1): (i32, i32), ink| {
                    let s = grid::cut(s, x1 - x0, &mut |s| t.width(s).unwrap_or(s.chars().count() as i32 * words::CHAR_PX));
                    t.text(px, w as u32, h as u32, &s, x0, y, ink, (x0, x1));
                };
                put(thing.name(), (x, from - 10), ink);
                if from < when {
                    put(&thing.from(), (from, when - 10), soft);
                }
                if when < size {
                    put(&thing.when(self.now), (when, size - 10), soft);
                }
                put(&thing.size(self.each[i], self.unit), (size, w - 4), ink);
            }
        }
        fill(px, w, h, Rect::new(0, 0, w, BAR_H), tok(p::SURFACE_SIDEBAR, d));
        fill(px, w, h, Rect::new(0, BAR_H - 1, w, 1), tok(p::LINE_SUBTLE, d));
        paint_trash_mark(px, w, h, trash_mark(w), true, d);
        let b = empty_button(w);
        if !self.things.is_empty() {
            frame(px, w, h, Rect::new(b.x, b.y + 2, b.w, b.h - 4), 1, tok(p::LINE_CONTROL, d));
        }
        if let Some(t) = labels.as_deref_mut() {
            let n = self.things.len();
            let mut s = String::from("Trash");
            if n > 0 {
                s = format!("{s}{SEP}{n} thing{}", if n == 1 { "" } else { "s" });
                if let Some(Frees::Exactly(b) | Frees::AtMost(b)) = self.all {
                    s = format!("{s}{SEP}{}", words::blocks(b, self.unit));
                }
                let chosen = self.pane.how_many();
                if chosen > 1 {
                    s = format!("{s}{SEP}{}", words::chosen(chosen));
                }
                s = format!("{s}{SEP}Enter: put back{SEP}e: empty");
                t.text(px, w as u32, h as u32, "Empty", b.x + 9, 15, tok(p::TEXT_PRIMARY, d), (b.x, b.x + b.w));
            } else {
                s = format!("{s}{SEP}empty");
            }
            s = format!("{s}{SEP}t: leave");
            s.push_str(more_keys(&s, b.x - 12, words::HELP_KEY, t));
            s.push_str(far_keys(&s, b.x - 12, n as i32 * ROW_H > v.h, t));
            t.text(px, w as u32, h as u32, &s, 8, 15, tok(p::TEXT_PRIMARY, d), (8, b.x - 4));
        }
        if let Some(q) = &self.question {
            paint_question(px, w, h, d, &q.words, [trash::KEEP, trash::REMOVE], q.remove, rgba(p::STATUS_CRITICAL), labels);
        }
    }
}

/// The last to go first; then by name.
fn sort(things: &mut [Thing]) {
    things.iter_mut().enumerate().for_each(|(i, t)| t.order = i);
    things.sort_by(|a, b| b.taken.when.cmp(&a.taken.when).then_with(|| a.name().cmp(b.name())).then_with(|| a.at.cmp(&b.at)));
}

/// A question across the foot of a window `w x h`: its sentence, whole, under a line of `edge`; its two answers, the one chosen framed.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_question(px: &mut [u8], w: i32, h: i32, d: bool, says: &str, answer: [&str; 2], second: bool, edge: [u8; 4], t: Option<&mut dyn Text>) {
    use palette_core as p;
    let lines = wrap(says, ((w - 16) / words::CHAR_PX).max(12) as usize);
    let (a, b) = answers(h);
    let top = a.y - 8 - LINE * lines.len() as i32;
    fill(px, w, h, Rect::new(0, top, w, h - top), tok(p::SURFACE_OVERLAY, d));
    fill(px, w, h, Rect::new(0, top, w, 2), edge);
    for (r, on) in [(a, !second), (b, second)] {
        fill(px, w, h, r, tok(p::SURFACE_CONTENT, d));
        frame(px, w, h, r, if on { 2 } else { 1 }, if on { rgba(p::ACCENTS[0]) } else { tok(p::LINE_CONTROL, d) });
    }
    if let Some(t) = t {
        let ink = tok(p::TEXT_PRIMARY, d);
        for (k, s) in lines.iter().enumerate() {
            t.text(px, w as u32, h as u32, s, 8, top + 14 + k as i32 * LINE, ink, (8, w - 8));
        }
        for (r, s) in [(a, answer[0]), (b, answer[1])] {
            t.text(px, w as u32, h as u32, s, r.x + 10, r.y + 14, ink, (r.x, r.x + r.w));
        }
    }
}

/// Where "Keep them" and "Remove them" are, in a window `w x h`.
pub fn buttons(_: &Question, _w: i32, h: i32) -> (Rect, Rect) {
    answers(h)
}

/// The two answers of a question, in a window `h` high.
pub fn answers(h: i32) -> (Rect, Rect) {
    let y = h - BUTTON_H - 6;
    (Rect::new(8, y, 84, BUTTON_H), Rect::new(104, y, 96, BUTTON_H))
}

/// The mark of the Trash: a bin; `open`: its lid is up.
pub(crate) fn paint_trash_mark(px: &mut [u8], w: i32, h: i32, r: Rect, open: bool, dark: bool) {
    let ink = crate::browse::glyph_ink(dark);
    let (x, y) = (r.x + (r.w - 12) / 2, r.y + (r.h - 13) / 2);
    let lid = if open { 0 } else { 1 };
    for (bx, by, bw, bh) in [(4, lid, 4, 1), (0, lid + 1, 12, 1), (1, 4, 1, 9), (10, 4, 1, 9), (1, 12, 10, 1), (4, 5, 1, 6), (7, 5, 1, 6)] {
        fill(px, w, h, Rect::new(x + bx, y + by, bw, bh), ink);
    }
}
