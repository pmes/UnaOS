// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the transport bar — the window's bottom rows, laid out left to right (STRIACUT, SR10301:
// at the window's live width and the panel's scale; the track takes what the rest leaves):
//
//   [ the file's name   its codecs, size, sound and length                          playing ]
//   [ play/pause ] [ m:ss ] [ ======o------ the track ] [ -m:ss ] [ speaker + five volume steps ]
//
// The upper row is the kernel Player's name, info line and state word; the time left stands where it stood, right of the
// track (its player.rs `paint`). A name the window has no room for keeps its end, the codecs go first.
//
// A click on the button toggles play; on the track seeks to that fraction of the duration; on the speaker mutes;
// on a step sets the volume. `hit` answers what a window-px point is over; `over_control` drives the pointer shape
// (CURSORSHAPE B550: the hand over a control, the arrow elsewhere — the compositor draws it, this program never does).

use alloc::string::String;

use crate::ui::{self, Surf};
use crate::{ACCENT, DIM, INK};

/// The bar's two rows, logical pixels: what plays, and the controls.
const INFO_H: i32 = 20;
const ROW_H: i32 = 28;
/// The glyphs a time takes: `-999:59`.
const TIME_W: i32 = 7;
const BAR_BG: u32 = 0x1C_1C22;
const TRACK_BG: u32 = 0x3A_3A44;
const STEP_W: i32 = 8;
/// The drawn volume steps.
const STEPS: i32 = 5;
/// The volume scale: 0 (silent) ..= VOL_MAX, the system's own (volume.rs).
pub const VOL_MAX: i32 = 16;

/// What a point on the bar is over.
pub enum Hit {
    Play,
    Seek(u64),
    Mute,
    Vol(i32),
    Nothing,
}

/// Where the bar's parts are in a window of `w x h` pixels at scale `s100` (pixels, all of them).
#[derive(Clone, Copy)]
pub struct Geo {
    pub w: i32,
    /// The bar's first row, and the controls' first row and height.
    pub y0: i32,
    row: i32,
    h: i32,
    s100: i32,
}

impl Geo {
    pub fn new(w: i32, h: i32, s100: i32) -> Geo {
        let bh = (ROW_H * s100 / 100).min(h);
        let row = h - bh;
        Geo { w, y0: (row - INFO_H * s100 / 100).max(0), row, h: bh, s100 }
    }
    fn px(&self, n: i32) -> i32 {
        n * self.s100 / 100
    }
    /// The seek track's ends: after the time, before the time left.
    fn track(&self) -> (i32, i32) {
        let time = TIME_W * 8 * (self.s100 / 100).max(1);
        (self.px(28) + time, self.vol0() - self.px(12) - time)
    }
    fn vol0(&self) -> i32 {
        self.w - self.px(12 + STEP_W * STEPS + 6)
    }
    fn steps_x(&self) -> i32 {
        self.vol0() + self.px(12)
    }
    /// The volume a pointer at `x` asks for: 1 ..= VOL_MAX along the steps, 0 left of the first.
    pub fn vol_at(&self, x: i32) -> i32 {
        let d = x - self.steps_x();
        if d < 0 { 0 } else { (d * VOL_MAX / self.px(STEP_W * STEPS).max(1) + 1).min(VOL_MAX) }
    }
    /// The time a pointer at `x` asks for, clamped to the track: a press on it, or a drag begun there.
    pub fn seek_at(&self, x: i32, dur_ms: u64) -> u64 {
        let (a, b) = self.track();
        if b <= a {
            return 0;
        }
        (x - a).clamp(0, b - a) as u64 * dur_ms / (b - a) as u64
    }
}

/// STRIAHOME C4: what the bar reads of whatever plays (a film's `Session` or an EDL's `edl::Player`, both through
/// `Play::pos`): the clock, the length and whether it plays.
#[derive(Clone, Copy)]
pub struct Pos {
    pub media_ms: u64,
    pub dur_ms: u64,
    pub playing: bool,
    /// It stands still because it played out, or because it could not go on.
    pub ended: bool,
    pub stopped: bool,
}

impl Pos {
    /// What the bar shows of the clock: it is painted again when the second changes or the knob moves by a 400th of the track.
    pub fn mark(&self) -> u64 {
        (!self.playing as u64) << 62 | (self.media_ms / 1000) << 10 | (self.media_ms * 400 / self.dur_ms.max(1)).min(1023)
    }
    /// The state in a word (the kernel Player's four).
    fn word(&self) -> &'static str {
        if self.stopped {
            "stopped"
        } else if self.ended {
            "ended"
        } else if self.playing {
            "playing"
        } else {
            "paused"
        }
    }
}

/// What the upper row says of the open file.
#[derive(Clone, Default)]
pub struct Info {
    pub name: String,
    pub facts: String,
}

/// The upper row: the name, the facts after it as far as they fit, `word` at the right.
pub fn info(fb: &mut Surf, i: &Info, word: &str) {
    let g = Geo::new(fb.w, fb.h, fb.s100);
    ui::fill(fb, 0, g.y0, g.w, g.row - g.y0, BAR_BG);
    let (k, x, y) = (fb.k(), g.px(8), g.y0 + (g.row - g.y0) / 2 - 3 * fb.k());
    let right = g.w - x - ui::text_w(fb, word.len());
    let cols = ((right - 2 * x) / (8 * k)).max(0) as usize;
    if cols < 4 {
        return;
    }
    let pen = ui::text(fb, x, y, &ui::fit(&i.name, cols), INK);
    let left = ((right - x - pen) / (8 * k) - 2).max(0) as usize;
    let facts: String = i.facts.chars().take(left).collect();
    ui::text(fb, pen + 16 * k, y, &facts, DIM);
    ui::text(fb, right, y, word, DIM);
}

/// Paint the bar for `s` at volume `vol` (muted or not) into the window.
pub fn paint(fb: &mut Surf, s: &Pos, i: &Info, vol: i32, muted: bool) {
    info(fb, i, s.word());
    let g = Geo::new(fb.w, fb.h, fb.s100);
    let cy = g.row + g.h / 2;
    let p = |n: i32| g.px(n);
    ui::fill(fb, 0, g.row, g.w, g.h, BAR_BG);
    // play / pause
    if s.playing {
        ui::fill(fb, p(8), cy - p(7), p(4), p(14), INK);
        ui::fill(fb, p(15), cy - p(7), p(4), p(14), INK);
    } else {
        let n = p(14);
        for r in 0..n {
            let w = if r < n / 2 { r + 1 } else { n - r };
            ui::fill(fb, p(9), cy - n / 2 + r, w * 3 / 2, 1, INK);
        }
    }
    // the time, and the time left
    let k = fb.k();
    let (x0, x1) = g.track();
    ui::text(fb, p(28), cy - 4 * k, &ui::clock_text(if s.dur_ms > 0 { s.media_ms.min(s.dur_ms) } else { s.media_ms }), INK);
    if s.dur_ms > 0 {
        ui::text(fb, x1 + p(6), cy - 4 * k, &alloc::format!("-{}", ui::clock_text(s.dur_ms.saturating_sub(s.media_ms))), INK);
    }
    // the track
    if x1 > x0 {
        ui::fill(fb, x0, cy - p(2), x1 - x0, p(4), TRACK_BG);
        if s.dur_ms > 0 {
            let at = (s.media_ms.min(s.dur_ms) * (x1 - x0) as u64 / s.dur_ms) as i32;
            ui::fill(fb, x0, cy - p(2), at, p(4), ACCENT);
            ui::fill(fb, x0 + at - p(2), cy - p(5), p(4), p(10), INK);
        }
    }
    // the speaker, struck through when muted, and the steps
    let v = g.vol0();
    ui::fill(fb, v, cy - p(2), p(3), p(5), INK);
    for r in 0..p(9) {
        let h = r.min(p(9) - 1 - r);
        ui::fill(fb, v + p(3), cy - p(4) + r, 1 + h, 1, INK);
    }
    if muted {
        for d in 0..p(8) {
            ui::fill(fb, v + d, cy - p(4) + d, k, k, 0xFF_5050);
        }
    }
    let on = if vol > 0 && !muted { ((vol * STEPS + VOL_MAX / 2) / VOL_MAX).max(1) } else { 0 };
    for i in 0..STEPS {
        let h = p(4 + i * 2);
        let lit = i < on;
        ui::fill(fb, g.steps_x() + p(i * STEP_W), cy + p(5) - h, p(STEP_W - 3), h, if lit { ACCENT } else { DIM });
    }
}

/// What `(x, y)` (window px) is over, for the session `s`.
pub fn hit(g: &Geo, x: i32, y: i32, s: &Pos) -> Hit {
    if y < g.row || y >= g.row + g.h || x < 0 || x >= g.w {
        return Hit::Nothing;
    }
    if (g.px(4)..g.px(24)).contains(&x) {
        return Hit::Play;
    }
    let (x0, x1) = g.track();
    if (x0 - g.px(3)..x1 + g.px(3)).contains(&x) {
        return if s.dur_ms == 0 { Hit::Nothing } else { Hit::Seek(g.seek_at(x, s.dur_ms)) };
    }
    let sx = g.steps_x();
    if (g.vol0()..sx - g.px(2)).contains(&x) {
        return Hit::Mute;
    }
    if (sx..sx + g.px(STEP_W * STEPS)).contains(&x) {
        return Hit::Vol(g.vol_at(x));
    }
    Hit::Nothing
}

/// Is `(x, y)` over something a click acts on (the pointer's hand)?
pub fn over_control(g: &Geo, x: i32, y: i32, s: &Pos) -> bool {
    !matches!(hit(g, x, y, s), Hit::Nothing)
}
