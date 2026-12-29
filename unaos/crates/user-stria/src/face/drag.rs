// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the pointer on the tracks, moved from the kernel's vplay.rs (`edit_press`, `edit_drag_move`,
// `edit_drag_end`, `release_arm`). What a press takes, what a move does and which arm a release is are timeline_core's
// (`face::press`, `drag_move`, `release`, `perform::commit`); this performs the answer. The kernel posted a press's word for
// a later pass; here it waits for the release in the same way (`Pressed::Verb`).

use timeline_core::editor::drag_refusal_note;
use timeline_core::face::{self, notes, perform, At, Input, Mods, Moved, Pressed, ReleaseArm, Said};
use timeline_core::view::DragKind;

use super::keys::AfterWalk;
use super::Edit;

impl Edit {
    /// The pointer's place on the band's canvas.
    fn place(&self, win: &crate::Win, x: i32, y: i32) -> (f64, f64) {
        let k = self.f.k as f64;
        (x as f64 / k, (y as f64 - win.pic_h() as f64) / k)
    }

    /// The meter under `(x, y)` that latched at the rail: a click on it clears it.
    fn latched(&self, l: timeline_core::view::Layout, x: f64, y: f64) -> Option<Option<usize>> {
        let on = |k: Option<usize>| timeline_core::view::meter_rect(l, k).is_some_and(|(x0, y0, x1, y1)| x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64);
        self.p.meters.as_ref()?.hold.clipped().iter().copied().find(|&k| on(k))
    }

    /// Row `y` (window pixels) is on the band.
    pub fn on_band(&self, win: &crate::Win, y: i32) -> bool {
        y >= win.pic_h() as i32 && y < (win.pic_h() + win.band) as i32
    }

    /// The left button went down on the band, `mods` (una_abi `input_ev_mods`) held.
    pub fn press(&mut self, win: &crate::Win, x: i32, y: i32, mods: u8) {
        let (x, y) = self.place(win, x, y);
        self.f.held = true;
        self.f.verb = None;
        let input = Input::Press { x, y, mods: held(mods) };
        match self.walk(input) {
            AfterWalk::Done => return,
            AfterWalk::Line(l) => return self.line(&l),
            AfterWalk::Band => {}
        }
        let layout = self.layout();
        let meter = self.latched(layout, x, y);
        let f = &mut self.f;
        let at = At { layout, peaks: &f.scan, split: true, meter };
        let Some(p) = face::press(&input, &mut f.st, &mut self.p.st, &at) else { return };
        let plan = perform::pressed(&p, &self.p.st);
        match &p {
            Pressed::Verb(w) => f.verb = Some(*w),
            Pressed::Refused(why) => f.notes.error = Some(alloc::format!("{}", why)),
            Pressed::Taken(_) | Pressed::Began(_) => {}
        }
        f.dirty |= plan.repaint || f.st.drag.is_some();
        if let Some(t) = plan.seek {
            self.scrub(t);
        }
    }

    /// The pointer moved with the button held.
    pub fn drag(&mut self, win: &crate::Win, x: i32, y: i32) {
        let (x, y) = self.place(win, x, y);
        let l = self.layout();
        let Some(m) = face::drag_move(&Input::Move { x, y }, &mut self.f.st, &mut self.p.st, l) else { return };
        let plan = perform::moved(&m, &self.p.st);
        if plan.repaint {
            let (f, ed) = (&mut self.f, &self.p.st);
            f.dirty = true;
            f.live = match m {
                Moved::Header { now, .. } => notes::track_drop_live(&ed.timeline, now),
                Moved::Grade(g) => g.map(notes::grade_slider_live),
                Moved::Drag { .. } => f.st.drag.as_ref().and_then(|d| notes::drag_live(ed, d)),
                Moved::Hover(_) => None,
            };
        }
        if let Some(t) = plan.seek {
            self.scrub(t);
        }
    }

    /// The button came up.
    pub fn release(&mut self, win: &crate::Win, x: i32, y: i32, mods: u8) {
        self.f.held = false;
        (self.f.dirty, self.f.live) = (true, None);
        let (x, y) = self.place(win, x, y);
        let input = Input::Release { x, y, mods: held(mods) };
        match self.walk(input) {
            AfterWalk::Done => {}
            AfterWalk::Line(l) => self.line(&l),
            AfterWalk::Band => {
                let layout = self.layout();
                let meter = self.latched(layout, x, y);
                let f = &mut self.f;
                let at = At { layout, peaks: &f.scan, split: true, meter };
                if let Some(r) = face::release(&input, &mut f.st, &mut self.p.st, &at) {
                    if r.quiet {
                        f.notes.clear();
                    }
                    self.arm(r.arm);
                }
            }
        }
        self.scrub_end();
        if let Some(w) = self.f.verb.take() {
            self.word(w, false);
        }
    }

    /// THE performer of a release's arm, every arm.
    pub(super) fn arm(&mut self, arm: ReleaseArm) {
        let (f, ed) = (&mut self.f, &mut self.p.st);
        let mut what = "drag";
        let plan = match &arm {
            ReleaseArm::Commit(d) => {
                what = match d.kind {
                    _ if d.roll => "drag roll",
                    DragKind::Marquee => "drag marquee",
                    _ => d.kind.drag_word(),
                };
                let tc = f.st.tc;
                perform::commit(&mut f.st, ed, &mut f.notes, *d, tc).0
            }
            _ => perform::released(&arm, ed, false),
        };
        match arm {
            ReleaseArm::Commit(_) | ReleaseArm::Scrubbed | ReleaseArm::Toggled | ReleaseArm::Badge => {}
            ReleaseArm::Click(c) => match c {
                Some(face::Clicked::Meter(k)) => {
                    if let Some(m) = self.p.meters.as_mut() {
                        m.hold.unclip(k);
                    }
                }
                Some(face::Clicked::Target(w, r)) => match r {
                    Ok(()) => f.notes.set(timeline_core::editor::edit_note(ed, &w)),
                    Err(why) => f.notes.error = Some(timeline_core::editor::refusal_note(&w, &why)),
                },
                Some(face::Clicked::Picked(Err(why))) => f.notes.error = Some(alloc::format!("{}", why)),
                _ => {}
            },
            ReleaseArm::EnvDel { clip, s, points, result } => said(f, notes::gain_env_del_said(&clip, s, points, &result)),
            ReleaseArm::OpacityDel { clip, s, result } => said(f, notes::opacity_key_del_said(&clip, s, &result)),
            ReleaseArm::Track { from, to, names, result, .. } => f.notes.error = Some(notes::track_moved_note(from, to, &names, &result)),
            ReleaseArm::Graded { grade, result } => match result {
                Ok(()) => (f.notes.error, f.notes.note) = (None, Some(notes::grade_slider_line(grade))),
                Err(why) => f.notes.error = Some(drag_refusal_note(&why)),
            },
        }
        self.done(plan, what);
    }
}

/// The two modifiers a button event says (INPUT_EV_BUTTON's payload [15:8]).
fn held(mods: u8) -> Mods {
    let bit = |on: u8, key: u8| if mods & on != 0 { key } else { 0 };
    Mods::Known(bit(una_abi::INPUT_MOD_SHIFT, timeline_core::keys::SHIFT) | bit(una_abi::INPUT_MOD_OPTION, timeline_core::keys::ALT))
}

fn said(f: &mut super::Face, s: Said) {
    match s {
        Said::Note(n) => f.notes.set(Some(n)),
        Said::Error(e) => f.notes.error = Some(e),
    }
}
