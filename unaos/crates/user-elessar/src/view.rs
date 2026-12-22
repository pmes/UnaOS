// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// What the desktop program draws: a card, the Center, the bezel. Where things sit is `notice_core::lay`; every colour is a
// role of `palette_core`.

use alloc::vec::Vec;
use notice_core::lay::{self, Rect};
use notice_core::model::{Item, Shell};
use notice_core::wire::{Display, Level, LEVELS, LOOK_CONTRAST, LOOK_DARK, LOOK_H24};
use palette_core::Tok;

use crate::draw::{argb, Surf, R};
use crate::glass::Layer;
use crate::text::Text;

/// The look on the glass now, and what draws words and icons in it.
pub struct Look {
    pub d: Display,
    pub text: Option<Text>,
    icons: Vec<(Vec<u8>, usize, Vec<u32>)>,
}

/// Icon pictures kept (posters x two sizes).
const ICONS: usize = 24;

fn r(q: Rect) -> R {
    R(q.0 as f32, q.1 as f32, q.2 as f32, q.3 as f32)
}

impl Look {
    pub fn new() -> Look {
        Look { d: Display { scale_x100: 100, ..Display::default() }, text: Text::load(), icons: Vec::new() }
    }

    /// Take the kernel's record; `true` = the cards must be drawn again (more than the clock or the Center's place changed).
    pub fn take(&mut self, d: Display) -> bool {
        let was = self.d;
        let same = Display { local_min: was.local_min, center_x: was.center_x, center_y: was.center_y, ..d } == was;
        self.d = d;
        if !same {
            if let Some(t) = self.text.as_mut() {
                t.resize(&d);
            }
        }
        !same
    }

    fn k(&self) -> f32 {
        self.d.scale_x100.max(100) as f32 / 100.0
    }
    fn tok(&self, t: Tok) -> u32 {
        palette_core::contrast::rows(self.d.has(LOOK_DARK), self.d.has(LOOK_CONTRAST))[t as usize]
    }
    fn accent(&self) -> u32 {
        palette_core::ACCENTS[(self.d.accent() as usize).min(palette_core::ACCENTS.len() - 1)]
    }
    fn hairline(&self) -> u32 {
        argb(self.tok(Tok::TextPrimary), 31)
    }
    /// A small thing's shadow.
    fn soft(&self) -> u32 {
        argb(palette_core::SCRIM, if self.d.has(LOOK_DARK) { 110 } else { 46 })
    }
    fn knob(&self) -> u32 {
        self.tok(if self.d.has(LOOK_DARK) { Tok::TextPrimary } else { Tok::SurfaceRaised })
    }

    fn icon(&mut self, s: &mut Surf, q: Rect, i: &Item) {
        let n = self.d.px(q.2);
        if !self.icons.iter().any(|(a, m, _)| *a == i.app && *m == n) {
            if self.icons.len() >= ICONS {
                self.icons.remove(0);
            }
            self.icons.push((i.app.clone(), n, crate::icon_of(i.seq, n)));
        }
        let accent = self.accent();
        match self.icons.iter().find(|(a, m, _)| *a == i.app && *m == n) {
            Some((_, _, p)) if !p.is_empty() => s.image(q.0 as f32, q.1 as f32, n, p),
            _ => s.fill(r(q), q.2 as f32 * 0.22, argb(accent, 255)),
        }
    }

    /// Words with their line's top at `at`, ending before `to`.
    fn words(&mut self, s: &mut Surf, at: (f32, f32), to: usize, t: &[u8], tok: Tok, bold: bool) {
        let ink = self.tok(tok);
        if let Some(x) = self.text.as_mut() {
            x.draw(s, at, to as f32, t, ink, bold);
        }
    }
    fn line(&self) -> f32 {
        self.text.as_ref().map_or(16.0, |t| t.line(self.k()))
    }

    fn button(&mut self, s: &mut Surf, q: Rect, label: &[u8]) {
        let k = self.k();
        s.shadow(R(q.0 as f32, q.1 as f32 + 1.0, q.2 as f32, q.3 as f32), 6.0, 2.0, self.soft());
        s.fill(r(q), 6.0, argb(self.knob(), 255));
        s.edge(r(q), 6.0, argb(self.tok(Tok::LineControl), 255));
        let w = self.text.as_mut().map_or(0.0, |t| t.width(label, false, k));
        // The knob is the primary ink on Dark, so its words take the window's own ground there.
        let tok = if self.d.has(LOOK_DARK) { Tok::SurfaceWindow } else { Tok::TextPrimary };
        let at = (q.0 as f32 + ((q.2 as f32 - w) / 2.0).max(0.0), q.1 as f32 + (q.3 as f32 - self.line()) / 2.0);
        self.words(s, at, q.0 + q.2, label, tok, false);
    }

    pub fn card(&mut self, l: &mut Layer, i: &Item, hover: bool) {
        let (w, k) = (l.w, self.k());
        let px = l.px();
        px.fill(0);
        let mut s = Surf { px, w, k };
        let body = R(4.0, 4.0, lay::CARD.0 as f32 - 8.0, lay::CARD.1 as f32 - 8.0);
        s.shadow(R(body.0, body.1 + 1.0, body.2, body.3), 12.0, 3.0, self.soft());
        s.fill(body, 12.0, argb(self.tok(Tok::SurfaceRaised), 255));
        s.edge(body, 12.0, self.hairline());
        self.icon(&mut s, lay::ICON, i);
        let to = if i.has_button() { lay::BUTTON.0 - 6 } else { lay::CARD.0 - 8 };
        let at = |p: (usize, usize)| (p.0 as f32, p.1 as f32);
        self.words(&mut s, at(lay::TITLE_AT), to, &i.title, Tok::TextPrimary, true);
        self.words(&mut s, at(lay::LINE_AT), to, &i.line, Tok::TextPrimary, false);
        if i.has_button() {
            self.button(&mut s, lay::BUTTON, &i.label);
        }
        if hover {
            let c = r(lay::CLOSE);
            s.shadow(R(c.0, c.1 + 1.0, c.2, c.3), 9.0, 2.0, self.soft());
            s.fill(c, 9.0, argb(self.knob(), 255));
            s.edge(c, 9.0, self.hairline());
            let (m, a) = ((c.0 + 9.0, c.1 + 9.0), 3.6);
            let ink = argb(if self.d.has(LOOK_DARK) { self.tok(Tok::SurfaceWindow) } else { self.tok(Tok::TextSecondary) }, 255);
            s.line((m.0 - a, m.1 - a), (m.0 + a, m.1 + a), 1.5, ink);
            s.line((m.0 - a, m.1 + a), (m.0 + a, m.1 - a), 1.5, ink);
        }
    }

    pub fn center(&mut self, l: &mut Layer, sh: &Shell, now: u64) {
        let (w, k, line) = (l.w, self.k(), self.line());
        let mut s = Surf { px: l.px(), w, k };
        let all = R(0.0, 0.0, lay::CENTER.0 as f32, lay::CENTER.1 as f32);
        s.px.fill(argb(self.tok(Tok::SurfaceWindow), 255));
        s.edge(all, 0.0, argb(self.tok(Tok::LineSubtle), 255));
        self.words(&mut s, (12.0, (lay::HEAD_H as f32 - line) / 2.0), lay::CENTER.0, b"Notifications", Tok::TextPrimary, true);
        self.button(&mut s, lay::CLEAR, b"Clear");
        s.fill(R(0.0, lay::HEAD_H as f32, all.2, 1.0), 0.0, argb(self.tok(Tok::LineSubtle), 255));
        if sh.items.is_empty() {
            self.words(&mut s, (12.0, lay::HEAD_H as f32 + 16.0), lay::CENTER.0, b"No Notifications", Tok::TextSecondary, false);
            return;
        }
        let clock = (self.d.local_min != u32::MAX).then_some(self.d.local_min);
        for row in sh.rows() {
            let (i, y) = (&sh.items[row.ix], row.y as f32);
            if row.head {
                self.words(&mut s, (12.0, y + (lay::GROUP_H as f32 - line) / 2.0), lay::CENTER.0, &i.app, Tok::TextSecondary, true);
                continue;
            }
            if !i.read() {
                s.fill(R(5.0, y + lay::ITEM_H as f32 / 2.0 - 3.0, 6.0, 6.0), 3.0, argb(self.accent(), 255));
            }
            self.icon(&mut s, (14, row.y + 6, 28, 28), i);
            self.words(&mut s, (52.0, y + 2.0), lay::AGE_X - 4, &i.title, Tok::TextPrimary, true);
            self.words(&mut s, (52.0, y + 2.0 + line), lay::AGE_X - 4, &i.line, Tok::TextPrimary, false);
            let age = lay::age(now, i.at, clock, self.d.has(LOOK_H24));
            self.words(&mut s, (lay::AGE_X as f32, y + 2.0), lay::DX_X - 2, age.as_bytes(), Tok::TextSecondary, false);
            self.words(&mut s, (lay::DX_X as f32 + 4.0, y + (lay::ITEM_H as f32 - line) / 2.0), lay::CENTER.0 - 8, b"x", Tok::TextSecondary, true);
        }
    }

    pub fn bezel(&mut self, l: &mut Layer, v: Level) {
        use palette_core::{BEZEL_DIM, BEZEL_EDGE, BEZEL_FACE, BEZEL_INK};
        let (w, k) = (l.w, self.k());
        let px = l.px();
        px.fill(0);
        let mut s = Surf { px, w, k };
        let side = lay::BEZEL as f32;
        let all = R(0.0, 0.0, side, side);
        s.fill(all, 18.0, argb(BEZEL_FACE, 255));
        s.edge(all, 18.0, argb(BEZEL_EDGE, 255));
        let ink = argb(BEZEL_INK, 255);
        let (cx, cy) = (100.0, 80.0);
        let lit = match v {
            Level::Brightness(n) => {
                s.fill(R(cx - 16.0, cy - 16.0, 32.0, 32.0), 16.0, ink);
                for (ux, uy) in [(1.0, 0.0), (0.707, 0.707), (0.0, 1.0), (-0.707, 0.707), (-1.0, 0.0), (-0.707, -0.707), (0.0, -1.0), (0.707, -0.707)] {
                    s.line((cx + ux * 25.0, cy + uy * 25.0), (cx + ux * 31.0, cy + uy * 31.0), 6.0, ink);
                }
                n
            }
            Level::Volume(_) | Level::Muted => {
                s.fill(R(50.0, 66.0, 16.0, 28.0), 0.0, ink);
                // the cone: from the box's height out to 60 at x = 90
                s.shape(R(66.0, 50.0, 24.0, 60.0), ink, |x, y| ((y - cy).abs() - 14.0 - (x - 66.0) * 2.0 / 3.0) * 0.83);
                match v {
                    Level::Volume(n) => {
                        let waves = match n {
                            0 => 0,
                            1..=5 => 1,
                            6..=11 => 2,
                            _ => 3,
                        };
                        for i in 0..waves {
                            let rad = 16.0 + 12.0 * i as f32;
                            s.shape(R(90.0, 30.0, 60.0, 100.0), ink, move |x, y| {
                                let (dx, dy) = (x - 88.0, y - cy);
                                let ring = (font_core::fmath::sqrt(dx * dx + dy * dy) - rad).abs() - 2.5;
                                ring.max((5.0 * dy.abs() - 6.0 * dx) / 7.8)
                            });
                        }
                        n
                    }
                    _ => {
                        s.line((106.0, 66.0), (134.0, 94.0), 5.0, ink);
                        s.line((106.0, 94.0), (134.0, 66.0), 5.0, ink);
                        0
                    }
                }
            }
            Level::Play => {
                s.shape(R(76.0, 48.0, 58.0, 64.0), ink, |x, y| (78.0 - x).max(((y - cy).abs() * 52.0 - 30.0 * (130.0 - x)) / 60.0));
                return;
            }
            Level::Pause => {
                s.fill(R(78.0, 54.0, 16.0, 52.0), 0.0, ink);
                s.fill(R(106.0, 54.0, 16.0, 52.0), 0.0, ink);
                return;
            }
        };
        for i in 0..LEVELS {
            s.fill(R(20.0 + 10.0 * i as f32, 166.0, 9.0, 8.0), 0.0, if i < lit { ink } else { argb(BEZEL_DIM, 255) });
        }
    }
}
