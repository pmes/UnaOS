// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the transport bar — the window's bottom BAR_H logical rows, laid out left to right (STRIACUT, SR10301:
// at the window's live width and the panel's scale; the track takes what the rest leaves):
//
//   [ play/pause ] [ m:ss/m:ss ] [ ======o------ the track ] [ speaker + five volume steps ]
//
// A click on the button toggles play; on the track seeks to that fraction of the duration; on the speaker mutes;
// on a step sets the volume. `hit` answers what a window-px point is over; `over_control` drives the pointer shape
// (CURSORSHAPE B550: the hand over a control, the arrow elsewhere — the compositor draws it, this program never does).

use crate::ui::{self, Surf};
use crate::{ACCENT, DIM, INK};

/// The bar's height, logical pixels.
pub const BAR_H: i32 = 28;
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
    pub y0: i32,
    pub h: i32,
    s100: i32,
}

impl Geo {
    pub fn new(w: i32, h: i32, s100: i32) -> Geo {
        let bh = (BAR_H * s100 / 100).min(h);
        Geo { w, y0: h - bh, h: bh, s100 }
    }
    fn px(&self, n: i32) -> i32 {
        n * self.s100 / 100
    }
    /// The seek track's ends: after the time (13 glyphs), before the speaker.
    fn track(&self) -> (i32, i32) {
        let x0 = self.px(28) + 13 * 8 * (self.s100 / 100).max(1);
        (x0, self.vol0() - self.px(8))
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
}

/// Paint the bar for `s` at volume `vol` (muted or not) into the window.
pub fn paint(fb: &mut Surf, s: &Pos, vol: i32, muted: bool) {
    let g = Geo::new(fb.w, fb.h, fb.s100);
    let cy = g.y0 + g.h / 2;
    let p = |n: i32| g.px(n);
    ui::fill(fb, 0, g.y0, g.w, g.h, BAR_BG);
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
    // the time
    let t = if s.dur_ms > 0 && s.dur_ms < 6_000_000 {
        alloc::format!("{}/{}", ui::clock_text(s.media_ms.min(s.dur_ms)), ui::clock_text(s.dur_ms))
    } else {
        ui::clock_text(s.media_ms)
    };
    let k = fb.k();
    ui::text(fb, p(28), cy - 4 * k, &t, INK);
    // the track
    let (x0, x1) = g.track();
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
    if y < g.y0 || y >= g.y0 + g.h || x < 0 || x >= g.w {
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
