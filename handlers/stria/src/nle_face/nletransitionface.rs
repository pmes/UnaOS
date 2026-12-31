// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 2414-3501,
//! the blocks NLETRANSITIONFACE to STRIANUDGE, moved whole.

use super::*;

// ---- NLETRANSITIONFACE (LEDGER SR691): the transition widget's edge drag and kind / ease (named tail block) ----

/// NLETRANSITIONFACE (SR691): a press on a transition widget's edge zone begins timeline_core's edge drag (through `Drag::begin_grab`, STRIAKGAINENV SR9111)
/// (`Drag::begin_transition_edge`; the release's generic `Drag::finish` is its ONE `set_transition_dur`, the paint's
/// `Drag::shown` / `paint_drag` its preview and guide); the `kind` / `ease` words are timeline_core's verbs
/// (`EditorState::verb`), with the selected transition's thumbnail re-rendered after them.
impl Face {
    /// A `kind` / `ease` word on the selected transition: timeline_core's verb; the thumbnail (keyed without the kind
    /// and the ease) is dropped so the next frame renders it again.
    pub(super) fn look_verb(&mut self, v: &str) -> Result<(), EditError> {
        self.trans_still = None;
        self.state.verb(v).unwrap_or(Err(EditError::Transition))
    }
}

#[cfg(test)]
mod transitionface_tests {
    use super::*;
    use timeline_core::{Ease, TransitionKind, WipeDir, edl};

    /// NLE1's fixture with a 4-tick dissolve on V1's cut at 10 (the widget x 80..112, y 108..118 at zoom 8).
    fn dissolve_face() -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// M3: a press on the right edge zone is `TransitionOut`; +24 px (3 ticks, no target within `SNAP_PX`) released is
    /// ONE `set_transition_dur(4 + 3)` = `add_transition(0, 10, D, 7)`; nothing commits per move; undo restores.
    #[test]
    fn nletransitionface_right_edge_drag_is_one_set_dur() {
        let mut face = dissolve_face();
        let tl0 = face.state.timeline.clone();
        assert!(face.on(&btn(true, 110.0, 113.0, 0)));
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TransitionOut));
        assert_eq!(face.state.transition, Some((0, 0)));
        assert!(face.on(&SMessage::BrowserMouseMove(134.0, 113.0, 0)));
        assert_eq!(face.dragging().map(|d| (d.delta, d.guide)), Some((3, None)));
        assert_eq!(face.state.timeline, tl0, "a move commits nothing");
        face.paint();
        assert!(face.on(&btn(false, 134.0, 113.0, 0)));
        assert_eq!(face.state.timeline, tl0.add_transition(0, 10, TransitionKind::Dissolve, 7).unwrap());
        assert_eq!((face.state.transition, face.state.undo_depth()), (Some((0, 0)), 1));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert!(face.state.undo());
        assert_eq!(face.state.timeline, tl0);
    }

    /// M3: released at x 160 the raw delta is 7 ticks, but the right edge (at + dur = 14, at x 112 + 50 = 162) lies
    /// within `SNAP_PX` of B's end at 20 (x 160): delta 6, the guide at 20, dur 10.
    #[test]
    fn nletransitionface_right_edge_snaps_to_a_clip_edge() {
        let mut face = dissolve_face();
        let tl0 = face.state.timeline.clone();
        face.on(&btn(true, 110.0, 113.0, 0));
        face.on(&SMessage::BrowserMouseMove(160.0, 113.0, 0));
        let l = face.layout();
        assert_eq!(l.tick_at(160.0) - l.tick_at(110.0), 7, "the raw delta");
        assert_eq!(face.dragging().map(|d| (d.delta, d.guide)), Some((6, Some(20))));
        face.on(&btn(false, 160.0, 113.0, 0));
        assert_eq!(face.state.timeline, tl0.add_transition(0, 10, TransitionKind::Dissolve, 10).unwrap());
    }

    /// M3: released at x 168 (raw 8 ticks, no target within `SNAP_PX`) the length 12 runs past B's 10 ticks: refused,
    /// the state unchanged, the refusal named.
    #[test]
    fn nletransitionface_past_the_handle_is_refused() {
        let mut face = dissolve_face();
        face.on(&btn(true, 110.0, 113.0, 0));
        let before = face.state.clone();
        face.on(&SMessage::BrowserMouseMove(168.0, 113.0, 0));
        assert_eq!(face.dragging().map(|d| (d.delta, d.guide)), Some((8, None)));
        assert!(face.on(&btn(false, 168.0, 113.0, 0)));
        assert_eq!(face.state, before);
        assert_eq!(face.notes.error.take(), Some(format!("drag: {}", EditError::Handle)));
    }

    /// M3: the left edge zone (x 80..84) is `TransitionIn`; with Alt (no snap) -16 px is -2 ticks: dur 4 + 2 = 6 at the
    /// same cut. The widget's middle stays the NLE3d click (no drag).
    #[test]
    fn nletransitionface_left_edge_and_middle() {
        let mut face = dissolve_face();
        let tl0 = face.state.timeline.clone();
        face.on(&btn(true, 82.0, 113.0, bandy::MOD_ALT));
        assert_eq!(face.dragging().map(|d| (d.kind, d.snap)), Some((DragKind::TransitionIn, false)));
        face.on(&SMessage::BrowserMouseMove(66.0, 113.0, 0));
        face.on(&btn(false, 66.0, 113.0, 0));
        assert_eq!(face.state.timeline, tl0.add_transition(0, 10, TransitionKind::Dissolve, 6).unwrap());
        assert!(face.on(&btn(true, 96.0, 113.0, 0)));
        assert!(face.dragging().is_none(), "the middle is a click");
    }

    /// M3: `kind W007` re-puts the dissolve as fourBoxWipe cornersIn (dur, ease kept) and the EDL carries it; `C`,
    /// a refused `W008` and junk are refused leaving the state; bare `kind` steps D -> W001 and wraps W214 -> D; bare
    /// `ease` cycles `Ease::ALL`; an ease survives a kind change; each is ONE undo step; no selection is refused.
    #[test]
    fn nletransitionface_kind_and_ease_verbs() {
        let mut face = dissolve_face();
        let tl0 = face.state.timeline.clone();
        let ph = face.state.playhead; face.state.playhead = face.state.timeline.end() + 10; // NOSEL-VERBS-ALL NV4 (SR1392): the refusal measured with no transition in reach (at the old playhead `kind` now steps the dissolve at the nearest cut)
        assert!(face.verb("kind"));
        assert_eq!(face.notes.error.take(), Some(format!("kind: {}", EditError::Transition)), "no transition selected");
        assert_eq!(face.state.timeline, tl0);
        face.state.playhead = ph;
        face.state.select_transition(0, 0).unwrap();
        let kind = |f: &Face| f.state.selected_transition().map(|x| (x.kind, x.dur, x.ease));
        assert!(face.on(&SMessage::Input { target: SURFACE.into(), text: "kind W007".into() }));
        assert_eq!(kind(&face), Some((TransitionKind::Wipe(WipeDir::FourBoxCornersIn), 4, Ease::Linear)));
        let text = edl::write(&face.state.timeline, "NLEKIND").unwrap();
        assert!(text.contains("W007 004"), "{text}");
        assert_eq!(edl::parse(&text, 25).unwrap().tracks[0].transitions, face.state.timeline.tracks[0].transitions);
        for bad in ["kind C", "kind W008", "kind X", "kind D W001", "ease fast"] {
            let before = face.state.clone();
            assert!(face.verb(bad), "{bad}");
            assert_eq!(face.state, before, "{bad}");
            assert!(face.notes.error.take().is_some(), "{bad}");
        }
        assert!(face.verb("kind D"));
        assert!(face.verb("kind"));
        assert_eq!(kind(&face).map(|k| k.0), Some(TransitionKind::Wipe(WipeDir::LeftToRight)));
        face.state.set_transition_kind(TransitionKind::Wipe(WipeDir::DoubleFanHorizontal)).unwrap();
        assert!(face.verb("kind"));
        assert_eq!(kind(&face).map(|k| k.0), Some(TransitionKind::Dissolve), "W214 wraps to D");
        for want in [Ease::In, Ease::Out, Ease::InOut, Ease::Linear] {
            assert!(face.verb("ease"));
            assert_eq!(kind(&face).map(|k| k.2), Some(want));
        }
        assert!(face.verb("ease in"));
        assert!(face.verb("kind W001"));
        assert_eq!(kind(&face), Some((TransitionKind::Wipe(WipeDir::LeftToRight), 4, Ease::In)), "a kind change keeps the ease");
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        let depth = face.state.undo_depth();
        assert!(face.verb("kind W001"));
        assert_eq!(face.state.undo_depth(), depth, "the same kind commits nothing");
        assert!(face.state.undo());
        assert_eq!(kind(&face), Some((TransitionKind::Dissolve, 4, Ease::In)));
        assert!(face.state.undo());
        assert_eq!(kind(&face), Some((TransitionKind::Dissolve, 4, Ease::Linear)));
        while face.state.undo() {}
        assert_eq!(face.state.timeline, tl0);
    }
}

// ---- NLE3ESLIPFACE (LEDGER SR737): the face's one-frame slip / slide words (named tail block) ----
// A button or a key carries no number, so the face's four words are SR704's `slip <d>` / `slide <d>` at one frame: the
// timeline's time base is `1/fps` (`Timeline::new`, its only constructor), so one frame is one tick, the step `nudge-` /
// `nudge+` and `[` / `]` already take. `Face::verb` hands the rewritten word to THE dispatch (`EditorState::verb`).
// NLE3ESLIPSTEP (LEDGER SR752): the coarse step is the same words with a `SLIP_STEP` count (`slip+10` -> `slip 10`), bound
// to Ctrl / Cmd chords in KEYS, not VERBS (no button); any other count is not a face word (`slip <d>` takes free counts).

/// NLE3ESLIPSTEP (SR752): the coarse slip / slide step (frames = ticks), the Ctrl / Cmd chords' count.
pub use timeline_core::editor::SLIP_STEP; // STRIAKSLIP (LEDGER SR9002): lifted into timeline_core with the words

pub(super) use timeline_core::face::slipslide_word; // STRIAFACECORE (LEDGER SR1304): the face's slip / slide / nudge / roll words (timeline_core::face)

// ---- NLE5DKEYSHELP (LEDGER SR744): the keys help overlay over the timeline band (named tail block) ----
// `?` (a KEYS row) or the word `help` (`Face::verb`) toggles it; while shown the face paints `help_rows()` over the timeline
// band (`Layout` ruler_y..h: the ruler and the tracks; the preview band's foot is the message line's) through the face's own
// `Labels` hook, LABEL ink over a BG fill, only when labels are on, so every labels-off golden is byte-identical. One row per
// KEYS action: its keys joined " / " (" " shown `Space`, the AppKit private-use aliases U+F700..=U+F8FF skipped: each names a
// key another row of the same action names), its phrase from `HELP` (an action with no phrase shows the word itself, so a new
// KEYS row is never missing). The band is 16 + 40 x rows px at every window size: the rows run in columns, each its own width,
// as many as the canvas width holds, the last painted line `…` when rows remain. Stria's rule: the input that dismisses the
// help is NOT applied — a key the face takes (a KEYS row, Escape included) only dismisses it, a press is taken and ignored and
// its release (or click) dismisses; a key the face does not bind (a bare modifier, GTK's `Shift+question`) leaves it shown.
// Owed: NLE5D-KEYS-HELP-KERNEL (the kernel Player paints the same table from EDIT_KEYS), NLE5D-KEYS-HELP-BUTTON (a `?` button).

pub use timeline_core::editor::{HELP, help_phrase}; // STRIAKHELP (SR9128): the phrases and their lookup live in timeline_core, the one table the kernel Player reads too (file tail)
/// NLE5DKEYSHELP (SR744): the help's inset from the band's top and left (px).
pub(super) const HELP_PAD: f32 = 4.0;
/// NLE5DKEYSHELP (SR744): the gap between a row's keys and its phrase (px).
const HELP_KEY_GAP: f32 = 12.0;
/// NLE5DKEYSHELP (SR744): the gap between two columns (px).
const HELP_COL_GAP: f32 = 16.0;

pub(super) use timeline_core::keys::help_rows as help_rows_in; // ONEKEYS (LEDGER SR1301): the help's label rule and row builder are timeline_core's, moved whole (keys.rs)

/// The help's rows, one per KEYS action in KEYS order: `(its keys joined " / ", its phrase)`.
pub use timeline_core::face::{help_rows, help_rows_with}; // STRIAFACECORE (LEDGER SR1304): the rows over KEYS / a key overlay are timeline_core::face's

impl Face {
    /// The keys help is shown.
    pub fn help_shown(&self) -> bool {
        self.help.shown
    }
    /// While the help shows: the pointer's buttons (a press taken and ignored, its release or click dismisses, not applied)
    /// and the typing (a character narrows the query, BackSpace widens it, Enter or a chord dismisses); `None` for every other
    /// message, or with the help hidden. STRIAFACEHELP (LEDGER SR1316): the road is timeline_core::face's `help_input` (the
    /// host's `help_type_input` folded into it); a refused character's note goes on the message line.
    pub(super) fn help_input(&mut self, msg: &SMessage) -> Option<bool> {
        let ev = self.event(msg);
        Some(match timeline_core::face::help_input(&ev, &mut self.core, &mut self.help, &self.help_table)? {
            timeline_core::face::HelpAct::Taken(r) => r,
            timeline_core::face::HelpAct::Refused(note) => {
                self.notes.error = Some(note);
                true
            }
        })
    }
    /// The help over a painted canvas: the timeline band (`ruler_y..h`) filled BG, then [`help_rows`] in columns through
    /// [`Labels`]; unchanged with labels off, with the help hidden, or a band under one line.
    pub(super) fn paint_help(&self, px: Vec<u8>, l: Layout) -> Vec<u8> {
        let Some(style) = self.labels.as_ref() else { return px };
        if !self.help.shown || l.ruler_y >= l.h {
            return px;
        }
        let (ascent, descent, gap) = self.lcache.metrics(style); // STRIAPERFLABELSHAPE (SR935): metrics once per style (file tail)
        let pitch = (ascent + descent + gap).max(1.0);
        let top = l.ruler_y as f32 + HELP_PAD + self.help_query_line(pitch); // STRIAHELPMORE (SR977): a query takes the band's first line (file tail)
        let per = ((l.h as f32 - top) / pitch).floor().max(0.0) as usize;
        if per == 0 {
            return px;
        }
        let shown = self.help.rows(&self.help_table); // STRIAKEYSDEFAULT (SR1312): the face's HelpTable read per paint; STRIAFACEHELP (SR1316): the rows timeline_core::face's HelpState shows
        let rows: &[(String, &'static str)] = &shown;
        // The columns: (first row, keys width, phrase width), as many as the width holds, at least one.
        let mut cols: Vec<(usize, f32, f32)> = Vec::new();
        let (mut x, mut start) = (HELP_PAD, 0usize);
        while start < rows.len() {
            let chunk = &rows[start..(start + per).min(rows.len())];
            let kw = chunk.iter().map(|r| self.lcache.width(style, &r.0)).fold(0.0f32, f32::max); // STRIAPERFLABELSHAPE (SR935): a cached width (file tail)
            let pw = chunk.iter().map(|r| self.lcache.width(style, r.1)).fold(0.0f32, f32::max); // STRIAPERFLABELSHAPE (SR935): a cached width (file tail)
            if !cols.is_empty() && x + kw + HELP_KEY_GAP + pw > l.w as f32 {
                break;
            }
            cols.push((start, kw, pw));
            x += kw + HELP_KEY_GAP + pw + HELP_COL_GAP;
            start += per;
        }
        let cut = start < rows.len();
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        c.rect(0, l.ruler_y as i64, l.w as i64, l.h as i64, view::BG);
        let mut lab = Labels(style, Some(&self.lcache)); self.paint_help_query(&mut lab, &mut c, l, ascent); // STRIAPERFLABELSHAPE (SR935): the help rows through the cache (file tail); STRIAHELPMORE (SR977): the query drawn on the band's first line (file tail)
        let mut x = HELP_PAD;
        for (ci, &(first, kw, pw)) in cols.iter().enumerate() {
            let end = (first + per).min(rows.len());
            let clip = (x as i32, (x + kw + HELP_KEY_GAP + pw).ceil().min(l.w as f32) as i32);
            for (n, (keys, phrase)) in rows[first..end].iter().enumerate() {
                let baseline = top + ascent + n as f32 * pitch;
                if cut && ci + 1 == cols.len() && first + n + 1 == end {
                    view::Text::text(&mut lab, &mut c, "…", x, baseline, clip);
                } else {
                    view::Text::text(&mut lab, &mut c, keys, x, baseline, clip);
                    view::Text::text(&mut lab, &mut c, phrase, x + kw + HELP_KEY_GAP, baseline, clip);
                }
            }
            x += kw + HELP_KEY_GAP + pw + HELP_COL_GAP;
        }
        c.px
    }
}

// ---- NLE5DEXPORTMESSAGEAUDIO (LEDGER SR756): the result line and the refusal name the words (named tail block) ----
/// The result line's words for what was written: `<video> + <audio>` (the audio as the table spells it,
/// [`crate::nle_export::audio_word`]: `wav`, `mp4`, `aac`, `aac:K`), or `<video>, no audio` under `AudioOut::None`; then ` in <t>`, the job's wall time ([`wall_words`], NLE5DEXPORTMESSAGEDURATION SR775), and ` (<r> fps, <m>x)` ([`rate_words`], NLE5DEXPORTMESSAGERATE SR785; the multiple of real time at the timeline's frame rate `fps` as (num, den), [`realtime_words`], SR794).
pub(super) fn export_words(video: &str, audio: AudioOut, said: &str, wall: Duration, frames: u64, fps: (u64, u64)) -> String {
    let rate = rate_words(frames, wall, fps).map(|r| format!(" ({r})")).unwrap_or_default();
    let plain = said.is_empty() || said == format!("{video} + {}", crate::nle_export::audio_word(&audio)); // STRIAEXPORTWORDS (SR1419): a choice that says more than its pair says it all
    match audio {
        _ if !plain => format!("{said} in {}{rate}", wall_words(wall)),
        AudioOut::None => format!("{video}, no audio in {}{rate}", wall_words(wall)),
        a => format!("{video} + {} in {}{rate}", crate::nle_export::audio_word(&a), wall_words(wall)),
    }
}

/// The `export` verb's usage: THE word table's ([`export_core::words::usage`], STRIAEXPORTWORDS SR1419). The usage refusal
/// and the unknown-audio refusal both name it.
pub(super) fn export_usage() -> String {
    export_core::words::usage(&crate::nle_export::PRESETS) // STRIAEXPORTWORDS (SR1419): THE table's usage
}

impl Face {
    /// The running export's audio word ([`crate::nle_export::audio_word`]), `None` when no export runs (the witness's
    /// `"audio"` field).
    pub fn export_audio(&self) -> Option<String> {
        self.export.as_ref().map(|j| crate::nle_export::audio_word(&j.audio))
    }
}

// ---- STRIAINFOREELHOVER (LEDGER SR762): the message names the clip under the pointer (named tail block) ----
// Every editor names the hovered clip in its status line. The face keeps no hover state: the clip under the pointer is THE hit
// test (`Layout::hit` through `Face::layout`, the geometry `press` / `click` use) at THE pointer (`Face::pointer`), read when
// the message is (`reel_line`); a bare move asks a repaint only when that clip changed and labels are on (labels off: false, as
// before). Owed: STRIA-INFO-REEL-HOVER-DELAY (a dwell before the hover line shows: the face has no timer),
// STRIA-INFO-REEL-HOVER-KERNEL (the kernel face), STRIA-INFO-REEL-HOVER-WITNESS-DOC (stria-view's `reel_json` doc line).

impl Face {
    /// STRIAINFOREELHOVER (SR762): the clip under the pointer when it is not the selected one (`face::hovered_clip`).
    pub fn hovered_clip(&self) -> Option<(usize, usize)> {
        timeline_core::face::hovered_clip(&self.core, &self.state, &self.layout()) // STRIAFACEDRAG (LEDGER SR1308): timeline_core::face's
    }
    // STRIAFACEDRAG (LEDGER SR1308): the move's hover arm (`hover_message`) is timeline_core::face's `drag_move`.
}

// ---- STRIAINFOREELHOVERDELAY (LEDGER SR789): a dwell of HOVER_DWELL face ticks before the hover line replaces the selected one (named tail block) ----
// SR762 swapped the message line on the very move that entered a clip, so a pointer crossing the timeline flickered the line
// through every clip it passed; every editor dwells first (Chromium's hover intent ~300 ms, macOS tooltips 500 ms). The dwell
// counts on THE face clock (`serve`'s one interval, `Face::tick`): no timer, no Instant, no thread. `hover_ticks` keys the count
// to its clip, so a change with no move (an edit, a select, a playback scroll) is seen at the next tick. `serve` runs the clock
// while a dwell counts (`hover_pending`) and skips the ticks missed while it was idle. Owed: STRIA-INFO-REEL-HOVER-DWELL-MS
// (the dwell in wall ms: today HOVER_DWELL frames of the timeline's rate), STRIA-PLAY-IDLE-BURST (pin play after idle under Skip).

/// STRIAINFOREELHOVERDELAY (SR789): the face ticks a hover must stand before its line shows (timeline_core::face's).
pub use timeline_core::face::HOVER_DWELL; // STRIAFACEDRAG (LEDGER SR1308): read by the core's `hover_moved`

impl Face {
    /// STRIAINFOREELHOVERDELAY (SR789): one face tick of the dwell: the same hovered clip counts on, another starts at 1,
    /// none clears it. True only on the tick the count reaches [`HOVER_DWELL`], and only with labels on (the message paints).
    pub(super) fn hover_dwell_tick(&mut self) -> bool {
        let next = match (self.core.hover_ticks, self.hovered_clip()) {
            (Some((c, n)), Some(h)) if c == h => Some((c, n.saturating_add(1))),
            (_, Some(h)) => Some((h, 1)),
            (_, None) => None,
        };
        self.core.hover_ticks = next;
        self.labels.is_some() && next.is_some_and(|(_, n)| n == HOVER_DWELL)
    }
    /// STRIAINFOREELHOVERDELAY (SR789): the hovered clip once it has stood [`HOVER_DWELL`] ticks (the line `reel_line` names).
    pub fn hover_dwelt(&self) -> Option<(usize, usize)> {
        let h = self.hovered_clip()?;
        self.core.hover_ticks.filter(|&(c, n)| c == h && n >= HOVER_DWELL).map(|(c, _)| c)
    }
    /// STRIAINFOREELHOVERDELAY (SR789): a dwell is counting (labels on, a hovered clip not yet dwelt): `serve` runs its clock.
    pub fn hover_pending(&self) -> bool {
        self.labels.is_some() && self.hovered_clip().is_some() && self.hover_dwelt().is_none()
    }
    /// STRIAINFOREELHOVERDELAY (SR789): the pointer moved off `was`: when the hovered clip changed the count resets, and the
    /// answer is whether `was` had dwelt (its line was showing); false when the hovered clip is unchanged.
    fn hover_moved(&mut self, was: Option<(usize, usize)>) -> bool {
        let l = self.layout();
        timeline_core::face::hover_moved(&mut self.core, &self.state, &l, was) // STRIAFACEDRAG (LEDGER SR1308): timeline_core::face's
    }
}

// ---- NLE5DEXPORTMESSAGEDURATION (LEDGER SR775): the export's wall time on the result line (named tail block) ----
// `ExportJob.started` is set in `start_export` and read after the join in `finish_export`, both on the face's thread;
// the export thread never sees it. Owed: NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (the elapsed on stria-view's export
// JSON), NLE5D-EXPORT-MESSAGE-RATE (the export's frames per second).

/// A wall time as a person reads it, the way a stopwatch reads (each unit FLOORED, so nothing carries): under 10 s one
/// decimal (`0.8 s`, `9.9 s`), under a minute whole seconds (`12 s`), under an hour minutes and zero-padded seconds
/// (`1 min 05 s`), else hours and zero-padded minutes (`1 h 02 min`, `25 h 00 min`).
pub fn wall_words(d: Duration) -> String {
    let ms = d.as_millis();
    let s = ms / 1000;
    if s < 10 {
        format!("{s}.{} s", (ms % 1000) / 100)
    } else if s < 60 {
        format!("{s} s")
    } else if s < 3600 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{} h {:02} min", s / 3600, (s % 3600) / 60)
    }
}

// ---- NLE5DEXPORTMESSAGERATE (LEDGER SR785): the export's frames per second on the result line (named tail block) ----
// `export_words` takes the frame count the line prints (`ExportReport.frames`, the ONE caller's `r.frames`) beside the
// wall time and appends ` (<r> fps)` after ` in <t>`. Owed: NLE5D-EXPORT-MESSAGE-RATE-REALTIME (the rate as a multiple
// of real time, `2.1x`, beside the fps).

/// An export's speed as a person reads it (every encoder prints one: x264's `42.1 fps`): `frames` over `wall`, rounded
/// half up in integer arithmetic on microseconds; 100 or more a whole number (`120 fps`, `500 fps`), below that one
/// decimal (`43.8 fps`, `3.0 fps`, `0.3 fps`). `None` for 0 frames or a wall under 1 ms: such an export says nothing of speed.
pub fn rate_words(frames: u64, wall: Duration, fps: (u64, u64)) -> Option<String> {
    if frames == 0 || wall < Duration::from_millis(1) {
        return None;
    }
    let (f, us) = (frames as u128, wall.as_micros());
    let tenths = (f * 20_000_000 + us) / (2 * us);
    Some(format!("{}{}", if tenths >= 1000 { format!("{} fps", (f * 2_000_000 + us) / (2 * us)) } else { format!("{}.{} fps", tenths / 10, tenths % 10) }, realtime_words(frames, wall, fps).map(|m| format!(", {m}")).unwrap_or_default()))
}

// ---- NLE5DEXPORTMESSAGERATEREALTIME (LEDGER SR794): the export's speed as a multiple of real time (named tail block) ----
// `rate_words` takes the timeline's frame rate as (num, den) — `(tb.den, tb.num)` from the face's `Timeline.tb` (seconds
// per tick; written only by `Timeline::new`, so the face's timeline carries the exported clone's rate) — and appends
// `, <m>x` inside its parenthesis. Owed: NLE5D-EXPORT-MESSAGE-ETA (a running export's remaining time from the multiple so
// far, on the progress band and stria-view's export JSON), NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// An export's speed as a multiple of real time (`1.8x`: it ran 1.8 times faster than the timeline plays; `0.40x`:
/// slower): `frames` over `wall`, divided by the frame rate `fps` = (num, den) frames per second, each grade rounded half up
/// in integer arithmetic on microseconds (the [`rate_words`] road); 10 or more a whole number (`12x`, `20x`), 1 to 10 one
/// decimal (`1.8x`), below 1 two decimals (`0.40x`). `None` for 0 frames, a wall under 1 ms, a rate with a zero term (a
/// timeline without a rate), or an overflow.
pub fn realtime_words(frames: u64, wall: Duration, fps: (u64, u64)) -> Option<String> {
    let (num, den) = fps;
    if frames == 0 || num == 0 || den == 0 || wall < Duration::from_millis(1) {
        return None;
    }
    let top = (frames as u128).checked_mul(den as u128)?;
    let bot = wall.as_micros().checked_mul(num as u128)?;
    let q = |k: u128| -> Option<u128> { Some(top.checked_mul(k * 2_000_000)?.checked_add(bot)? / bot.checked_mul(2)?) };
    let tenths = q(10)?;
    Some(if tenths >= 100 {
        format!("{}x", q(1)?)
    } else if tenths >= 10 {
        format!("{}.{}x", tenths / 10, tenths % 10)
    } else {
        let h = q(100)?;
        format!("{}.{:02}x", h / 100, h % 100)
    })
}

// ---- NLE5DEXPORTMESSAGEETA (LEDGER SR796): a running export's remaining time from the rate so far (named tail block) ----
// `Face::export_eta` reads the job's `started` (SR756, face thread only) and the `export_progress` pair through ONE formula
// (`eta_of`); the words and stria-view's `"eta_secs"` read ONE rounding (`eta_secs`). The band stays a bar. Owed:
// NLE5D-EXPORT-MESSAGE-ETA-BAND (a painted `~12 s` on the band or the message line), NLE5D-EXPORT-MESSAGE-ETA-SMOOTH (an EMA
// of the rate so a slow start does not pin a long eta), NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// The remaining time of an export `done` of `total` frames in after `elapsed`: `(total - done) x elapsed / done` in integer
/// microseconds. `None` while `done` is 0 or `elapsed` is under 1 ms (no estimate yet), or on an overflow.
fn eta_of(done: u64, total: u64, elapsed: Duration) -> Option<Duration> {
    if done == 0 || elapsed < Duration::from_millis(1) {
        return None;
    }
    let us = (total.saturating_sub(done) as u128).checked_mul(elapsed.as_micros())? / done as u128;
    Some(Duration::from_micros(u64::try_from(us).ok()?))
}

/// A remaining time in whole seconds, rounded half up: THE rounding the words ([`eta_words`]) and the witness's
/// `"eta_secs"` both read, so they never disagree.
pub fn eta_secs(d: Duration) -> u64 {
    ((d.as_micros() + 500_000) / 1_000_000) as u64
}

/// A running export's remaining time as a person reads it, the tilde saying estimate: under a minute whole seconds
/// (`~12 s`, `~0 s` under half a second), under an hour minutes and seconds (`~1:05`), else hours (`~1:02:03`); the grade is
/// chosen after the rounding ([`eta_secs`]), so 59.6 s reads `~1:00`. `None` while there is no estimate ([`eta_of`]).
pub fn eta_words(done: u64, total: u64, elapsed: Duration) -> Option<String> {
    eta_of(done, total, elapsed).map(eta_words_of)
}

// ---- NLE5DEXPORTMESSAGEETABAND (LEDGER SR803): the running export's line on the message line (named tail block) ----
// While an export runs, `Face::message_text` reads `job_line` after `last_error` and before the hovered / selected reel line,
// so the one line under the preview says `export: 3 / 35 ~12 s` (labels on only: `paint_message`'s gate, so every labels-off
// paint is byte-identical); the 2 px band stays the glance. `export_tick` keeps the fnv1a of this line in `ExportJob.shown`, so
// the face repaints when the eta word moves with done fixed (labels off: frames re-fired ~1/s, pixels unchanged). Owed:
// NLE5D-EXPORT-MESSAGE-ETA-TOTAL (the real count before frame 1: total is 0 until the export thread's first reading),
// NLE5D-EXPORT-MESSAGE-ETA-KERNEL (the kernel Player paints the same line), NLE5D-EXPORT-MESSAGE-ETA-SMOOTH (carried),
// NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).


/// The running job's [`export_line`]: its `done` / `total` reading (as [`Face::export_progress`] reads it) and SR796's
/// [`eta_words`] over its `started`. A free fn over the job, so [`Face::export_tick`] calls it under its live `&mut` borrow.
/// A stall past [`STALL_AFTER`] trades the eta word for [`stall_words`] (`export: 3 / 35 stalled 7 s`, NLE5DEXPORTMESSAGEETASTALLWORD SR817).
pub(super) fn job_line(j: &ExportJob) -> String {
    let (d, t) = (j.done.load(Relaxed), j.total.load(Relaxed));
    export_line_passes(d, t, j.passes, finishing_words(d, t).or_else(|| stall_words(j.rate_at.0.elapsed(), j.rate_ema)).or_else(|| job_eta(j, d, t).map(eta_words_of)))
}

// ---- NLE5DEXPORTMESSAGEETASMOOTH (LEDGER SR808): a time-based EMA of the export rate for the eta (named tail block) ----
// SR796's eta divided the remaining frames by the MEAN rate since the start, so a slow first frame (the encoder warming, a
// cold cache, the first keyframe) pinned a long eta that collapsed as the export ran. `ExportJob` now carries `rate_ema`
// (frames per second, 0.0 = no estimate yet) and `rate_at` (the last sample: its instant and `done`; built `(started, 0)`),
// written only by `eta_sample` from `Face::export_tick` on the face's thread (no lock: `done` stays the export thread's
// atomic). THE TIME RULE: `ema_step` weighs a sample by `1 - exp(-dt / ETA_TAU)`, so N steps of dt are one step of N x dt and
// the smoothing is the same at the serve clock's 25 or 60 Hz. THE HAND-OFF: the first sampled move (the warm-up span from
// `started`) only records `rate_at`; the second seeds `rate_ema` with its span's rate; later moves step the EMA; a tick where
// `done` did not move changes nothing (a paused job keeps its rate). `job_eta` is the ONE eta both the message line
// (`job_line`) and `Face::export_eta` (stria-view's `"eta_secs"`) read: SR796's `eta_of` while `rate_ema` is 0, else
// `eta_of_rate(total - done, rate_ema)`; the words are SR796's one grammar (`eta_words_of`). Owed:
// NLE5D-EXPORT-MESSAGE-ETA-STALL (a stalled export's eta freezes; it should grow by the overdue time), NLE5D-EXPORT-MESSAGE-ETA-KERNEL,
// NLE5D-EXPORT-MESSAGE-ETA-TOTAL, NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// The EMA's time constant (seconds): a sample `ETA_TAU` old weighs 1/e of a fresh one.
pub const ETA_TAU: f64 = 2.0;

/// One time-based EMA step: `prev + (1 - exp(-dt / tau)) x (sample - prev)` (`dt`, `tau` in seconds). `dt` 0 keeps `prev`;
/// `dt == tau` moves 1 - 1/e of the way; N steps of `dt` equal one step of N x `dt` (the tick-rate independence).
pub fn ema_step(prev: f64, sample: f64, dt: f64, tau: f64) -> f64 {
    prev + (1.0 - (-dt / tau).exp()) * (sample - prev)
}

/// One sample of a running export's rate, pure: `(ema, at)` is the job's `(rate_ema, rate_at)`, `done` the reading at `now`.
/// No move (or no time) since `at`: unchanged. The first move (from 0, the warm-up span) records `(now, done)` with the EMA
/// still 0; the second seeds the EMA with its span's frames per second; later moves [`ema_step`] it over [`ETA_TAU`].
pub fn ema_sample(ema: f64, at: (std::time::Instant, u64), done: u64, now: std::time::Instant) -> (f64, (std::time::Instant, u64)) {
    let dt = now.saturating_duration_since(at.0).as_secs_f64();
    if done <= at.1 || dt <= 0.0 {
        return (ema, at);
    }
    if at.1 == 0 {
        return (0.0, (now, done));
    }
    let rate = (done - at.1) as f64 / dt;
    (if ema > 0.0 { ema_step(ema, rate, dt, ETA_TAU) } else { rate }, (now, done))
}

/// [`ema_sample`] over the job's two fields (face thread only), from [`Face::export_tick`].
pub(super) fn eta_sample(j: &mut ExportJob, now: std::time::Instant) {
    let (ema, at) = ema_sample(j.rate_ema, j.rate_at, j.done.load(Relaxed), now);
    j.rate_ema = ema;
    j.rate_at = at;
}

/// The remaining time of `remaining` frames at `rate` frames per second. `None` for a rate that is not positive and finite,
/// or a time a `Duration` cannot hold; plus `since_last` (the time since the last sampled move) beyond one frame interval `1 / rate`, never negative, so a stalled export's eta grows (NLE5DEXPORTMESSAGEETASTALL SR811).
pub fn eta_of_rate(remaining: u64, rate: f64, since_last: Duration) -> Option<Duration> {
    if !(rate > 0.0 && rate.is_finite()) {
        return None;
    }
    Duration::try_from_secs_f64(remaining as f64 / rate + (since_last.as_secs_f64() - 1.0 / rate).max(0.0)).ok()
}

/// THE eta of a running job at the reading `(d, t)`: [`eta_of_rate`] over the EMA once it has a rate, else SR796's mean
/// ([`eta_of`] over `started`), so a job sampled fewer than two moves (every paused fixture) reads the mean unchanged.
pub(super) fn job_eta(j: &ExportJob, d: u64, t: u64) -> Option<Duration> {
    if j.rate_ema > 0.0 {
        eta_of_rate(t.saturating_sub(d), j.rate_ema, j.rate_at.0.elapsed())
    } else {
        eta_of(d, t, j.started.elapsed())
    }
}

/// A remaining time as a person reads it (SR796's grammar, moved here so the EMA's eta and [`eta_words`] share it): under a
/// minute whole seconds (`~12 s`), under an hour `~1:05`, else `~1:02:03`, graded after the rounding ([`eta_secs`]).
pub fn eta_words_of(d: Duration) -> String {
    let s = eta_secs(d);
    if s < 60 {
        format!("~{s} s")
    } else if s < 3600 {
        format!("~{}:{:02}", s / 60, s % 60)
    } else {
        format!("~{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    }
}

// ---- NLE5DEXPORTMESSAGEETASTALLWORD (LEDGER SR817): a stalled export's line names the stall (named tail block) ----
// SR811 grows a stalled export's eta, but the line still read like progress (`export: 3 / 35 ~19 s` climbing). THE STALL
// RULE: `job_line` passes `stall_words(rate_at.0.elapsed(), rate_ema)` in place of the eta word when the time since the last
// sampled move exceeds max(STALL_AFTER, STALL_FRAMES / rate) for a positive finite EMA rate (a slow-but-moving export is not
// called stalled), else a flat STALL_AFTER (the mean road, before the EMA has a rate: `rate_at.0` is `started` until the first
// sampled move, so a first frame that never comes still names its stall). The seconds read SR796's one grammar
// (`eta_words_of`, half up through `eta_secs`) without the tilde. `export_line`, `job_eta`, `Face::export_eta` and stria-view's
// `"eta_secs"` are unchanged; the word returns to the eta at the next move. Owed: NLE5D-EXPORT-MESSAGE-ETA-STALL-WITNESS (the
// stall seconds on stria-view's export JSON), NLE5D-EXPORT-MESSAGE-ETA-STALL-FINALIZE (done == total: name the finalise, not a
// stall), NLE5D-EXPORT-MESSAGE-ETA-KERNEL, NLE5D-EXPORT-MESSAGE-ETA-TOTAL, NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// The least time since the last sampled move that reads as a stall.
pub const STALL_AFTER: Duration = Duration::from_secs(5);

/// The frame intervals at the EMA rate that must also pass before a moving-but-slow export reads as stalled.
pub const STALL_FRAMES: f64 = 10.0;

/// A running export's stall as a person reads it: `stalled 7 s` (`stalled 4:10` past a minute, [`eta_words_of`]'s grammar
/// without the tilde) when `since_last` (the time since the last sampled move) is strictly over max([`STALL_AFTER`],
/// [`STALL_FRAMES`] / `rate`), or over a flat [`STALL_AFTER`] while `rate` is not positive and finite; else `None`.
pub fn stall_words(since_last: Duration, rate: f64) -> Option<String> {
    stall_since(since_last, rate).map(|d| format!("stalled {}", eta_words_of(d).trim_start_matches('~')))
}

// ---- NLE5DEXPORTMESSAGEETASTALLWITNESS (LEDGER SR825): the stall rule's predicate for the witness; the finalise named (named tail block) ----
// SR817 named a stall on the face's line only: stria-view's JSON carried a growing `eta_secs` and no word, and an export whose
// frames were all in but whose finalise (the mp4 close, the wav header: `export_as_with`'s `sink.finish` after the last
// `progress(total, total)`) ran past 5 s read `35 / 35 stalled 6 s`. SR817's predicate moves verbatim into `stall_since`;
// `stall_words` (the word) and `Face::export_stall` (the witness's `"stalled_secs"`) read that ONE rule. `job_line` puts
// `finishing_words` before the stall word, so done == total (total > 0) reads `export: 35 / 35 finishing` (no eta, no stall)
// until the job joins and the finished line replaces it; `export_stall` is None there too. Owed:
// NLE5D-EXPORT-MESSAGE-FINISHING-WITNESS (a `"finishing":true` key if the local session wants it), NLE5D-EXPORT-MESSAGE-ETA-KERNEL,
// NLE5D-EXPORT-MESSAGE-DURATION-WITNESS (carried).

/// SR817's stall rule as a time: `Some(since_last)` when `since_last` (the time since the last sampled move) is strictly over
/// max([`STALL_AFTER`], [`STALL_FRAMES`] / `rate`) for a positive finite `rate`, or over a flat [`STALL_AFTER`] otherwise; else
/// `None`. [`stall_words`] is its word; [`Face::export_stall`] its witness.
pub fn stall_since(since_last: Duration, rate: f64) -> Option<Duration> {
    let after = STALL_AFTER.as_secs_f64();
    let limit = if rate > 0.0 && rate.is_finite() { after.max(STALL_FRAMES / rate) } else { after };
    (since_last.as_secs_f64() > limit).then_some(since_last)
}

/// The finalise's word: `finishing` when every frame is in (`done == total`, `total > 0`) and the job has not joined (the mp4
/// close, the wav header); else `None`. [`job_line`] reads it before the stall word.
pub fn finishing_words(done: u64, total: u64) -> Option<String> {
    (total > 0 && done == total).then(|| "finishing".to_string())
}

impl Face {
    /// The running export's stall ([`stall_since`] over the job's `rate_at` and `rate_ema`, the rule [`job_line`]'s word reads),
    /// the sibling of [`Face::export_eta`]; `None` with no export, while not stalled, and while finishing ([`finishing_words`]).
    pub fn export_stall(&self) -> Option<Duration> {
        let j = self.export.as_ref()?;
        let (d, t) = self.export_progress()?;
        if finishing_words(d, t).is_some() {
            return None;
        }
        stall_since(j.rate_at.0.elapsed(), j.rate_ema)
    }
}

// ---- STRIAEXPORTFRAME (LEDGER SR830): the playhead frame as a PNG (named tail block) ----
// `frame [<path>]` saves the frame under the playhead: THE preview road (`preview_as`, the proxy off since SR10142, one tick, the render's own frame size,
// never the face's scaled paint) through pixel_core's ONE PNG writer (`gneiss_pal::dsp::image::encode_rgba`, the one
// `PngSequence` calls), written synchronously on the face's thread. The outcome is THE message (`last_error`): `frame: <file
// name>` or `frame: <why>`; `frame_saved` keeps the path the last `frame` wrote for the witness. `nle frame` calls the same
// `save_frame`. Owed: NLE-EXPORT-FRAME-FORMAT, NLE-EXPORT-FRAME-RANGE closed by SR10129 (SR717 /
// SR9154: the export door's `png` over the marks), NLE-EXPORT-FRAME-KERNEL, NLE-EXPORT-FRAME-USAGE, NLE-EXPORT-FRAME-TC.

use gneiss_pal::dsp::image::PngError;

/// STRIAEXPORTFRAME (SR830): why a frame was not saved.
#[derive(Debug)]
pub enum FrameError {
    /// The render refused the tick.
    Render(RenderError),
    /// Nothing on the timeline sizes a video frame at this tick.
    NoFrame(i64),
    /// pixel_core's writer refused the picture.
    Png(PngError),
    /// The file could not be written (the path named).
    Io(std::path::PathBuf, std::io::Error),
    Format(std::path::PathBuf), // STRIAEXPORTFRAMEFORMAT (SR9948): the path's extension is not png (`frame_format`); nothing written
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::Render(e) => write!(f, "{e}"),
            FrameError::NoFrame(t) => write!(f, "no video frame at tick {t}"),
            FrameError::Png(e) => write!(f, "png: {e:?}"),
            FrameError::Io(p, e) => write!(f, "{}: {e}", p.display()),
            FrameError::Format(p) => write!(f, "{}: {FRAME_FORMATS}", p.display()),
        }
    }
}

/// STRIAEXPORTFRAME (SR830): the default file of a saved frame: `<document dir>/<stem>-<tc>.png` (`tc` with `:` as `-`); no
/// document: the cwd-relative `untitled-<tc>.png` (the export / save stem fallback word).
pub fn frame_path(doc: Option<&std::path::Path>, tc: &str) -> std::path::PathBuf {
    let tc = tc.replace(':', "-");
    match doc {
        Some(p) => p.with_file_name(format!("{}-{tc}.png", p.file_stem().and_then(|s| s.to_str()).unwrap_or("untitled"))),
        None => std::path::PathBuf::from(format!("untitled-{tc}.png")),
    }
}

/// STRIAEXPORTFRAME (SR830): the frame tick `t` shows ([`preview_as`] with the proxy off, SR10142: an attached proxy never reaches the file) as one PNG ([`gneiss_pal::dsp::image::encode_rgba`]) at
/// `path`; its size. Nothing is written when the render or the encoder refuses.
pub fn save_frame(tl: &Timeline, sources: &Sources, t: i64, path: &std::path::Path) -> Result<(u32, u32), FrameError> {
    save_frame_told(tl, sources, t, path).map(|(size, _)| size)
}

/// What a saved frame's line ends with where the film's own picture at its time is lost, and the one before it (or black) was saved (SR10962).
pub const FRAME_LOST: &str = " (stands for a lost picture)";

/// [`save_frame`], and what its line must end with: [`FRAME_LOST`] or nothing.
pub fn save_frame_told(tl: &Timeline, sources: &Sources, t: i64, path: &std::path::Path) -> Result<((u32, u32), &'static str), FrameError> {
    frame_format(path)?;
    let (still, lost) = preview_told(tl, sources, t, false).map_err(FrameError::Render)?;
    let still = still.ok_or(FrameError::NoFrame(t))?; // STRIAPROXYSAVEFRAME (SR10142): a saved frame reads the original (file tail)
    let png = gneiss_pal::dsp::image::encode_rgba(still.width, still.height, &still.rgba).map_err(FrameError::Png)?;
    std::fs::write(path, &png).map_err(|e| FrameError::Io(path.to_path_buf(), e))?;
    Ok(((still.width, still.height), if lost { FRAME_LOST } else { "" }))
}

impl Face {
    /// SR10969: whether what the preview shows stands for a lost picture of the film: the frame at the playhead, or a cell of a slip's view.
    pub fn frame_lost(&self) -> bool {
        self.slip_view.as_ref().filter(|v| v.still.is_some()).map_or(self.still_lost, |v| v.lost)
    }
    /// SR10969: the message row over such a frame says so first, where a narrow row does not cut it off, in a saved still's words. A line being typed
    /// and an error stand alone, and a line that has the words has them once.
    pub(super) fn with_frame_lost(&self, line: Option<String>) -> Option<String> {
        if !self.frame_lost() || self.entry().is_some() || self.notes.error.is_some() {
            return line;
        }
        Some(match line {
            Some(l) if l.contains(FRAME_LOST) => l,
            Some(l) => format!("frame{FRAME_LOST} | {l}"),
            None => format!("frame{FRAME_LOST}"),
        })
    }
    /// The `frame [<path>]` verb (the rest after the word, trimmed, is the path): the playhead frame through [`save_frame`]
    /// into the path, else [`frame_path`] beside the document at the playhead's timecode. No path and no document is refused
    /// by name, as `export` refuses. `None` for any other word.
    pub(super) fn frame_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("frame")?;
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return None;
        }
        let rest = rest.trim();
        let ph = self.state.playhead;
        let path = if !rest.is_empty() {
            std::path::PathBuf::from(rest)
        } else if self.doc_path.is_some() {
            let tc = self.state.timeline.fps().map_or_else(|| ph.to_string(), |f| timeline_core::edl::timecode(ph, f));
            frame_path(self.doc_path.as_deref(), &tc)
        } else {
            self.notes.error = Some("frame: no file (no document path)".into());
            self.frame_saved = None;
            return Some(true);
        };
        match save_frame_told(&self.state.timeline, &self.sources, ph, &path) {
            Ok((_, told)) => {
                let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
                self.track_gain_note(Some(format!("frame: {name}{told}"))); // STRIAFACENOTEUSERS (SR9938): the success line is the face note (file tail)
                self.frame_saved = Some(path);
            }
            Err(e) => {
                self.notes.error = Some(format!("frame: {e}"));
                self.frame_saved = None;
            }
        }
        Some(true)
    }
    /// The message while it is a `frame` line (`frame: <why>` on `last_error`, `frame: <name>` on the note since SR9938).
    pub fn frame_message(&self) -> Option<&str> {
        self.notes.error.as_deref().filter(|m| m.starts_with("frame: ")).or_else(|| self.notes.note.as_deref().filter(|m| m.starts_with("frame: "))) // STRIAFACENOTEUSERS (SR9938): a saved frame's line is the note
    }
    /// The file the last `frame` verb wrote (`None` on a fresh face or after a refused `frame`).
    pub fn frame_saved(&self) -> Option<&std::path::Path> {
        self.frame_saved.as_deref()
    }
}

// ---- STRIAWAVEFORM (LEDGER SR827): the face's peak tables, scanned once per source (named tail block) ----
// An audio clip's body shows its waveform (timeline_core view.rs `paint_peaks`, through `paint_in`'s `PeakSource` hook). The
// tables live here, beside `sources`, never in the EDL. LAZY: `paint_role`'s first line calls `wave_fill`, which scans each
// source on an audio track the first time a paint sees it (`nle::scan_peaks`, the render's own decoder) and never again: the
// tables are immutable, so no paint invalidates them. The scan runs on the face's thread, so the first paint that shows a long
// source waits for its whole decode (owed NLE-WAVEFORM-SCAN-THREAD). A source that fails to scan stays flat (logged at debug,
// never in `last_error`, so no message row changes).

/// STRIAWAVEFORM (SR827): every scanned source's table (`None`: scanned, no audio or refused) and the scans made.
#[derive(Default)]
pub struct WavePeaks {
    pub(super) map: std::collections::BTreeMap<timeline_core::SourceId, Option<view::Peaks>>,
    pub(super) scans: u32,
    pub(super) swept: u64, // STRIAPROXYSCAN (SR9116): the sources generation of the last cache sweep (file tail)
    pub(super) thumbs: Thumbs, // STRIATHUMBNAILS (SR839): each video clip head's still, decoded once per (source, src_in) (file tail)
}

impl view::PeakSource for WavePeaks {
    fn peaks(&self, src: timeline_core::SourceId) -> Option<&view::Peaks> {
        self.map.get(&src).and_then(|p| p.as_ref())
    }
    /// The mix's ONE gain curve (nle.rs `mix_into`'s).
    fn gain_q16(&self, cdb: i32) -> i64 {
        gneiss_pal::dsp::audio::ramp::gain_q16(cdb)
    }
    /// STRIATHUMBNAILS (SR839): the head still the face decoded for `(src, src_tick)`.
    fn thumb(&self, src: timeline_core::SourceId, src_tick: i64) -> Option<&Still> {
        self.thumbs.get(src, src_tick)
    }
}

impl Face {
    /// STRIAWAVEFORM (SR827): scan every audio-track source not scanned yet (once per source for the face's life).
    pub(super) fn wave_fill(&mut self) {
        self.bg_lease(); self.peaks.drain_bg(false, &self.reloaded); // STRIAPROXYWATCH (SR9079): the worker's lease re-taken at the generation, a stale result dropped; STRIATHUMBNAILSNEXT (SR997): the worker's finished heads and tables land first (file tail)
        loop { let Some(id) = view::peaks_want(&self.state.timeline, &|s| self.peaks.map.contains_key(&s)) else { break }; if self.peaks.thumbs.ask_scan(id) { self.peaks.map.insert(id, None); continue; } // STRIAKWAVEFORM (LEDGER SR9059): the next source by timeline_core's ONE want rule `view::peaks_want` (view.rs tail). STRIATHUMBNAILSNEXT (SR997): a served face queues the scan, the placeholder keeps the body flat (file tail)
            let p = match crate::nle::scan_peaks(&self.sources, id, view::PEAKS_PER_SEC) {
                Ok(p) => p,
                Err(e) => {
                    log::debug!("[nle-face] waveform {id:?}: {e}");
                    None
                }
            };
            self.peaks.map.insert(id, p);
            self.peaks.scans += 1;
        }
    }
/// STRIAWAVEFORM (SR827): the peak scans this face has made.
    pub fn wave_scans(&self) -> u32 {
        self.peaks.scans
    }
    /// STRIAWAVEFORM (SR827): source `id`'s peak table, once a paint has scanned it.
    pub fn wave_peaks(&self, id: timeline_core::SourceId) -> Option<&view::Peaks> {
        self.peaks.map.get(&id).and_then(|p| p.as_ref())
    }
}
// ---- STRIATITLECLIP (LEDGER SR828): the `title` word — a title card at the playhead (named tail block) ----



// ---- STRIACLIPGAINFACE (LEDGER SR838): the gain / fade words and their message line (named tail block) ----
// `gain-` / `gain+` / `gain [<dB>]` / `fade-in [<frames|tc>]` / `fade-out [<frames|tc>]` ride timeline_core's ONE verb
// dispatch (`EditorState::verb`: `Timeline::set_gain` / `set_fades` through the one commit). The face puts the outcome on
// its message row (the face note since SR9893; a refusal on `last_error`): `gain -3.0 dB` / `fade-in 10, fade-out 0` after an edit (finish_export's precedent for a success
// line), `<word>: <EditError>` for a refusal (the edit dropped).
impl Face {
    /// The gain / fade words; `None` for any other word.
    pub(super) fn clip_audio_verb(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next().filter(|w| matches!(*w, "gain-" | "gain+" | "gain" | "fade-in" | "fade-out" | "fade-both"))?; // STRIAFADEBOTH (SR9233): the message line prints both fades
        if let Some(r) = self.tc_amount_verb(v) { return Some(r); } // STRIATCENTRYFADE (SR9904): a timecode length through the typed reader, its fault named (file tail)
        match self.state.verb(v) {
            Some(Ok(())) => self.track_gain_note(self.state.acting().map(|c| audio_line(word, &c, &self.state.set_clips()))), // STRIANOSEL (SR1338): the clip a nothing-selected word acted on too; // STRIAFADESLINE (SR9254): the line names the set (file tail); STRIACLIPGAINMSG (SR9893): the success line is the face note (file tail)
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            None => return None,
        }
        Some(true)
    }
}



// ---- STRIAFADESLINE (LEDGER SR9254): the set's fades on the message line and the fade-both chord (named tail block) ----
// `audio_line` (THE one writer of the gain / fade message) reads every clip of NLE2c's `set`: after a fade word on a set of
// two or more the line is the primary's fades plus ` on <n> clips` when every clip of the set has them, else
// `fade-in <lo..hi>, fade-out <lo..hi> on <n> clips` (STRIAGAINRANGE SR9284) (a bare fade-in / fade-out skips a clip the playhead is off). A one-clip line is unchanged.
// `Ctrl+Shift+B` / `Meta+Shift+B` (KEYS) fire the bare `fade-both` word (clear) through `Face::verb`.
// STRIAWORDROAD C (LEDGER SR1347): the set's clips are timeline_core's `EditorState::set_clips` (both faces).


#[cfg(test)]
mod striafadesline_tests {
    use super::*;
    use timeline_core::SourceId;

    #[test]
    fn striafadesline_fades_words_one_same_differ() {
        let fade = |fi: i64, fo: i64| Clip { fade_in: fi, fade_out: fo, ..Clip::new(SourceId(0), 0, 10, 0) };
        let (a, b) = (fade(2, 3), fade(5, 3));
        assert_eq!(fades_words(&a, &[]), "fade-in 2, fade-out 3");
        assert_eq!(fades_words(&a, &[a]), "fade-in 2, fade-out 3", "a one-clip set reads as today");
        assert_eq!(fades_words(&a, &[a, a]), "fade-in 2, fade-out 3 on 2 clips");
        assert_eq!(fades_words(&a, &[a, b, a]), "fade-in 2..5, fade-out 3 on 3 clips"); // STRIAGAINRANGE (SR9284): the range
        assert_eq!(audio_line("fade-both", &a, &[a, a]), "fade-in 2, fade-out 3 on 2 clips");
        assert_eq!(audio_line("gain", &a, &[a, b]), "gain 0.0 dB on 2 clips", "the gain line names the set"); // STRIAGAINSLINE (SR9267)
    }
}

// ---- STRIAGAINSLINE (LEDGER SR9267): the set's gains on the message line (named tail block) ----
// `audio_line` (THE one writer) names the selection's set after a gain word as STRIAFADESLINE does after a fade word: the
// three cases (one clip / all equal / differing) live in ONE helper, `set_words`, which both the gain branch and
// `fades_words` call. `gain+` / `gain-` step every clip by its own gain (`EditorState::gain_set`), so a set whose gains
// differed reads `gain <lo>..<hi> dB on <n> clips` (STRIAGAINRANGE SR9284); an absolute `gain [<dB>]` reads `gain <dB> on <n> clips`.


#[cfg(test)]
mod striagainsline_tests {
    use super::*;
    use timeline_core::SourceId;

    #[test]
    fn striagainsline_set_words_and_gain_line() {
        let clip = |g: i32, fi: i64| Clip { gain_cdb: g, fade_in: fi, ..Clip::new(SourceId(0), 0, 10, 0) };
        let (a, b) = (clip(100, 2), clip(-300, 2));
        assert_eq!(set_words("x".into(), "y", 0, false), "x");
        assert_eq!(set_words("x".into(), "y", 1, false), "x", "a one-clip set reads as today");
        assert_eq!(set_words("x".into(), "y", 2, true), "x on 2 clips");
        assert_eq!(set_words("x".into(), "y", 3, false), "y on 3 clips");
        assert_eq!(audio_line("gain+", &a, &[]), "gain +1.0 dB");
        assert_eq!(audio_line("gain+", &a, &[a]), "gain +1.0 dB", "one clip unchanged");
        assert_eq!(audio_line("gain+", &a, &[a, a]), "gain +1.0 dB on 2 clips");
        assert_eq!(audio_line("gain-", &a, &[a, b, a]), "gain -3.0..+1.0 dB on 3 clips"); // STRIAGAINRANGE (SR9284): the range
        assert_eq!(audio_line("fade-in", &a, &[a, b]), "fade-in 2, fade-out 0 on 2 clips", "equal fades, differing gains");
    }
}

// ---- STRIATHUMBNAILS (LEDGER SR839): each video clip head's still, decoded once and cached (named tail block) ----
// A video clip's body shows its head (timeline_core view.rs `paint_head`, through SR827's `PeakSource` hook, its `thumb`
// method). The stills live in `Face.peaks` (`WavePeaks.thumbs`), beside the peak tables, never in the EDL. LAZY: `paint_role`
// calls `Thumbs::fill` once the drag's shown timeline exists (a slip drag's new head fills live) and before `paint_in`. RULES:
// * fill walks VIDEO tracks only, rows on the canvas, clips whose body left `x_of(at) + 1` lies in `0..w` (paint_head's rule)
//   and whose body is at least THUMB_MIN_W px wide, not yet keyed; it always decodes the first wanted head, then stops once
//   THUMBS_PER_PAINT heads are decoded or the fill has spent more than THUMB_BUDGET_MS; `pending` says a wanted head was left,
//   and `serve`'s clock runs while it is set, so an idle face fills its heads at the timeline's frame rate.
// * thumb_for keys `(src, src_in)` (a trim or slip changes the key; an entry never changes). A source `Sources` holds no media
//   for (`SourceIndex::duration` none: a titled source (STRIATITLECLIP SR828) or a reel that failed to open) caches `None` with
//   no decode; otherwise ONE `preview` of a one-clip timeline at tick 0 (the preview band's road: keyframe, run-up, colour,
//   size policy, stand-in), scaled by `view::head_still`. A refusal is logged at debug (never `last_error`) and cached `None`.
// * EVICTION: at THUMB_CACHE entries the OLDEST decoded (smallest insertion seq) goes before the insert; a hit refreshes nothing.
// The decode runs on the face's thread (owed NLE-THUMBNAILS-BACKGROUND): on a long-GOP source one head costs a run-up of up
// to one GOP, and the budget makes that one head per paint.

/// STRIATHUMBNAILS (SR839): the most head stills a face keeps.
pub const THUMB_CACHE: usize = 256;
/// STRIATHUMBNAILS (SR839): the most heads one paint decodes.
pub const THUMBS_PER_PAINT: u32 = 4;
/// STRIATHUMBNAILS (SR839): a paint's fill stops past this many ms (after its first head).
pub const THUMB_BUDGET_MS: u64 = 100;
/// STRIATHUMBNAILS (SR839): a clip body narrower than this (px) asks for no head.
pub const THUMB_MIN_W: i64 = view::THUMB_MIN_W; // STRIAKTHUMBS (SR9019): the want rule's own, lifted to timeline_core view.rs

/// STRIATHUMBNAILS (SR839): the head stills by `(source, src_in)` (`None`: asked, no picture), each with its insertion seq.
#[derive(Default)]
pub struct Thumbs {
    pub(super) map: std::collections::BTreeMap<(timeline_core::SourceId, i64), (u64, Option<Still>)>,
    seq: u64,
    pub(super) decodes: u32,
    pub(super) pending: bool,
    pub(super) bg: Option<Bg>, // STRIATHUMBNAILSNEXT (SR997): the served face's decode worker (None: decode on the face's thread) (file tail)
    pub(super) wanted: std::collections::BTreeSet<(timeline_core::SourceId, i64)>, pub(super) kept: std::collections::BTreeSet<(timeline_core::SourceId, i64)>, // STRIATHUMBNAILSTHREE (SR9044): the keys this paint and the last one wanted, never evicted (file tail)
}

impl Thumbs {
    pub(super) fn get(&self, src: timeline_core::SourceId, src_in: i64) -> Option<&Still> {
        self.map.get(&(src, src_in)).and_then(|e| e.1.as_ref())
    }
    /// The visible video heads not keyed yet, decoded within this paint's bounds (see the block's RULES). STRIAKTHUMBS
    /// (SR9019): WHICH key is next is timeline_core's `view::thumb_want` (the kernel Player reads it too): heads first, then
    /// SR949's filmstrip and tail tiles; every decode through `thumb_for`, the same THUMBS_PER_PAINT / THUMB_BUDGET_MS bound.
    pub(super) fn fill(&mut self, tl: &Timeline, sources: &Sources, l: Layout) {
        let t0 = std::time::Instant::now();
        let mut done = 0u32;
        self.pending = false; self.begin_paint(); // STRIATHUMBNAILSTHREE (SR9044): the wanted keys roll and the map trims back (file tail)
        loop {
            let marked = std::cell::RefCell::new(std::mem::take(&mut self.wanted)); // STRIATHUMBSTRIPWANT (SR10173): SR9044's lost `want` marking, 0644ff7c6's shape (seat ruling 11): each key this paint asks about is marked wanted, then the same keyed test (file tail)
            let want = view::thumb_want(tl, &l, &|s, t| {
                marked.borrow_mut().insert((s, t));
                self.map.get(&(s, t)).map(|e| e.1.as_ref().map(|st| st.width as i64))
            });
            self.wanted = marked.into_inner();
            let Some((src, tick)) = want else { break };
            if done >= THUMBS_PER_PAINT || (done > 0 && t0.elapsed() > Duration::from_millis(THUMB_BUDGET_MS)) {
                self.pending = true;
                self.end_paint(tl, &l); // STRIATHUMBSBGCANCEL (SR9935): a served face marks the visible keys and cancels the rest (file tail)
                return;
            }
            let _ = self.thumb_for(tl, sources, src, tick);
            done += 1;
        }
        self.end_paint(tl, &l); // STRIATHUMBSBGCANCEL (SR9935): a served face marks the visible keys and cancels the rest (file tail)
    }
    /// The head of `src` at `src_in`: cached, else decoded once (see the block's RULES).
    pub(super) fn thumb_for(&mut self, tl: &Timeline, sources: &Sources, src: timeline_core::SourceId, src_in: i64) -> Option<&Still> {
        use timeline_core::SourceIndex as _; if self.ask_head(tl, src, src_in) { return None; } // STRIATHUMBNAILSNEXT (SR997): a served face queues the head, a None placeholder holds the bar (file tail)
        if !self.map.contains_key(&(src, src_in)) {
            let still = if sources.duration(src).is_none() {
                None
            } else {
                self.decodes += 1;
                let mut one = tl.clone();
                one.tracks.clear();
                let v = one.add_track(Kind::Video);
                one.tracks[v].clips.push(Clip::new(src, src_in, src_in + 1, 0));
                match preview(&one, sources, 0) {
                    Ok(f) => f.and_then(|f| view::head_still(&f)),
                    Err(e) => {
                        log::debug!("[nle-face] head {src:?}@{src_in}: {e}");
                        None
                    }
                }
            };
            self.insert((src, src_in), still);
        }
        self.get(src, src_in)
    }
    /// Key `k` takes `v`, the oldest entry dropped first at THUMB_CACHE.
    pub(super) fn insert(&mut self, k: (timeline_core::SourceId, i64), v: Option<Still>) {
        if !self.map.contains_key(&k) && self.map.len() >= THUMB_CACHE {
            if let Some(old) = self.map.iter().filter(|e| !self.spared(e.0)).min_by_key(|e| (e.1).0).map(|e| *e.0) { // STRIATHUMBNAILSTHREE (SR9044): a key this or the last paint wanted is never evicted (file tail)
                self.map.remove(&old);
            }
        }
        self.seq += 1;
        self.map.insert(k, (self.seq, v));
    }
}

impl Face {
    /// STRIATHUMBNAILS (SR839): the head decodes (`preview` calls) this face has made.
    pub fn thumb_decodes(&self) -> u32 {
        self.peaks.thumbs.decodes
    }
    /// STRIATHUMBNAILS (SR839): the head still of `(src, src_in)`, once a paint has decoded it.
    pub fn thumb(&self, src: timeline_core::SourceId, src_in: i64) -> Option<&Still> {
        self.peaks.thumbs.get(src, src_in)
    }
    /// STRIATHUMBNAILS (SR839): the last paint's fill left a wanted head undecoded (`serve`'s clock runs while it is true).
    pub fn thumbs_pending(&self) -> bool {
        self.peaks.thumbs.pending || self.peaks.thumbs.bg_busy() // STRIATHUMBNAILSNEXT (SR997): and while the worker holds a job (file tail)
    }
}

#[cfg(test)]
mod thumb_tests {
    use super::*;

    #[test]
    fn thumb_cache_drops_the_oldest() {
        let mut t = Thumbs::default();
        let s = Still { width: 1, height: 1, rgba: vec![1, 2, 3, 255] };
        for i in 0..=THUMB_CACHE as i64 {
            t.insert((timeline_core::SourceId(0), i), Some(s.clone()));
        }
        assert_eq!(t.map.len(), THUMB_CACHE);
        assert!(t.get(timeline_core::SourceId(0), 0).is_none(), "the first key went");
        assert!(t.get(timeline_core::SourceId(0), 1).is_some() && t.get(timeline_core::SourceId(0), THUMB_CACHE as i64).is_some());
        println!("striathumbnails: cache {} entries after {} inserts, oldest dropped", t.map.len(), THUMB_CACHE + 1);
    }
}

// ---- STRIACLIPSPEED (LEDGER SR829): the `speed` word — the selected clip's rate through the one commit (named tail block) ----



// ---- STRIAMARKERS (LEDGER SR835): the marker words' message line (named tail block) ----
// `mark [<name>]` / `unmark` (the Mark / Unmark buttons, the `m` key) are timeline_core's `EditorState::verb` words (ONE commit
// each); the face only words THE message around them (a success on the face note since SR9938, a refusal on `last_error`): `marked <name> at <tc>`, `unmarked <name> at <tc>`,
// `mark: <name> is already at <tc>`, `unmark: no marker at <tc>` (tc the playhead's `HH:MM:SS:FF`, its tick when the rate is
// not an integer fps).

impl Face {
    /// The marker words (`timeline_core::editor::marker_word`) through the one dispatch, with their message; `None` for any
    /// other word.
    pub(super) fn marker_verb(&mut self, v: &str) -> Option<bool> {
        let word = timeline_core::editor::marker_word(v)?;
        let ph = self.state.playhead;
        let tc = timeline_core::editor::jump_tc(&self.state.timeline, ph); // STRIAJUMPTCONE (SR9319): THE tc rule (timeline_core editor.rs)
        let before = self.state.timeline.marker_at(ph).map(|m| m.name.clone()); let count = self.state.timeline.markers.len(); // STRIAMARKERRENAME (SR895): the count `unmark all` reports
        let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
        let now = self.state.timeline.marker_at(ph).map(|m| m.name.clone());
        let ok = r.is_ok(); // STRIAFACENOTEUSERS (SR9938): a success goes to the note (file tail)
        let line = match (word, r, before) {
            (timeline_core::editor::MarkerWord::Mark(Some(_)), Ok(()), Some(b)) => format!("renamed {b} to {} at {tc}", now.clone().unwrap_or_default()), // STRIAMARKERRENAME (SR895)
            (timeline_core::editor::MarkerWord::Mark(_), Ok(()), _) => format!("marked {} at {tc}", now.unwrap_or_default()),
            (timeline_core::editor::MarkerWord::Unmark, Ok(()), b) => format!("unmarked {} at {tc}", b.unwrap_or_default()),
            (timeline_core::editor::MarkerWord::Mark(_), Err(EditError::Marker), Some(b)) => format!("mark: {b} is already at {tc}"),
            (timeline_core::editor::MarkerWord::Unmark, Err(EditError::Marker), None) => format!("unmark: no marker at {tc}"),
            (timeline_core::editor::MarkerWord::UnmarkAll, Ok(()), _) => format!("unmarked {count} markers"), // STRIAMARKERRENAME (SR895)
            (timeline_core::editor::MarkerWord::UnmarkAll, Err(EditError::Marker), _) => "unmark all: no markers".to_string(), // STRIAMARKERRENAME (SR895)
            (_, Err(e), _) => format!("{}: {e}", v.trim()),
        };
        if ok { // STRIAFACENOTEUSERS (SR9938): the success line is the face note (file tail)
            self.track_gain_note(Some(line));
        } else {
            self.notes.error = Some(line);
        }
        Some(true)
    }
}

// ---- STRIAZOOMTOFIT (LEDGER SR859): `zoom-fit` / `zoom-sel` fit the timeline or the selection set in the window (named tail block) ----
// timeline_core's `EditorState::fit` sets the one zoom from the face's width; the origin it returns is written into THE
// view anchor the wheel's `zoom_at` writes (`Face.view`), which `Face::layout` applies unchanged. A view change: no undo
// step, the document not dirtied. A refusal (nothing to fit) is `last_error` through `Face::verb`'s `<v>: <e>` text.

impl Face {
}

// ---- STRIATIMECODEDISPLAY (LEDGER SR872): the playhead readout on the message row's left half (named tail block) ----
// `tc` (a view word: no undo step, no dirty) cycles off -> timecode -> frames -> seconds -> off; off is the default, so every
// paint is today's (an existing pin holds the labels-on row all BG with no message). On, the readout paints inside
// `paint_message` through the one `Labels` hook at x 4 clipped to the row's left half and the message moves to the right half;
// the row exists only with labels on, as the message's. Timecode is `edl::timecode`; fps is the ruler's (`fps()` else 25).
// Owed: NLE-TC-KERNEL (the kernel Player's message row), NLE-TC-KEY, NLE-TC-SET (`tc <unit>`), NLE-TC-DROPFRAME.

pub use timeline_core::view::{TcUnit, tc_text, tc_text_tb}; // STRIAKTC (SR9018): the readout's unit and text, lifted into timeline_core::view (the kernel Player's band calls them too)

impl Face {
    /// The readout's unit (`None`: off).
    pub fn tc_unit(&self) -> Option<TcUnit> {
        self.core.tc
    }
    /// The playhead in the readout's unit while it is on.
    pub fn tc_readout(&self) -> Option<String> {
        self.core.tc.map(|u| view::tc_readout(&self.state.timeline, self.state.playhead, u)) // STRIAKTC (SR9018): THE readout text, timeline_core's (the fps rule and SR964's NTSC base; the Player's band reads it too)
    }
    /// The message's left edge: 0 with the readout off, the row's middle with it on.
    pub(super) fn tc_split(&self, l: Layout) -> u32 {
        if self.core.tc.is_some() { l.w / 2 } else { 0 }
    }
    /// The readout over the message row's left half (called by `paint_message` once the row is known to show); unchanged off.
    pub(super) fn paint_tc(&self, px: Vec<u8>, l: Layout) -> Vec<u8> {
        let (Some(style), Some(text)) = (self.labels.as_ref(), self.tc_readout()) else { return px };
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        view::Text::text(&mut Labels(style, None), &mut c, &text, 4.0, (l.message_y + l.message_h) as f32 - 4.0, (0, (l.w / 2) as i32));
        c.px
    }
}

#[cfg(test)]
mod striatimecodedisplay_tests {
    use super::*;

    /// The three units at 312 @ 25 fps, tick 0, 30 fps, and a negative tick (read as 0).
    #[test]
    fn striatimecodedisplay_tc_text_units() {
        assert_eq!(tc_text(312, 25, TcUnit::Timecode), "00:00:12:12");
        assert_eq!(tc_text(312, 25, TcUnit::Frames), "312");
        assert_eq!(tc_text(312, 25, TcUnit::Seconds), "12.48 s");
        assert_eq!(tc_text(0, 25, TcUnit::Seconds), "0.00 s");
        assert_eq!(tc_text(45, 30, TcUnit::Timecode), "00:00:01:15");
        assert_eq!(tc_text(45, 30, TcUnit::Seconds), "1.50 s");
        assert_eq!(tc_text(-3, 25, TcUnit::Timecode), "00:00:00:00");
        assert_eq!(tc_text(-3, 25, TcUnit::Frames), "0");
        assert_eq!(tc_text(-3, 25, TcUnit::Seconds), "0.00 s");
        assert_eq!([TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds].map(TcUnit::word), ["timecode", "frames", "seconds"]);
    }
}

// ---- STRIANUDGE (LEDGER SR855): the ten-frame nudge and the `at` on the message line (named tail block) ----
// `nudge-` / `nudge+` (b / B since R134, SR1305) and `nudge-10` / `nudge+10` (Ctrl+Left / Ctrl+Right since SR1305, KEYS only, no button) are
// rewritten by `slipslide_word` to timeline_core's `nudge <d>` (THE dispatch: `EditorState::move_set`, ONE commit). A
// refusal is the message `nudge: <why>` as before; a move puts the primary clip's new `at` on the message line. Owed:
// NLE-NUDGE-KERNEL (the Player binds no nudge key), NLE-NUDGE-MACSHIFT (AppKit sends a modified arrow as the plain U+F702 /
// U+F703 text: a one-frame playhead step there, no Ctrl+arrow nudge by ten), NLE-NUDGE-DOWORD (stria-view `--do` takes VERBS only).
impl Face {
    /// A `nudge±[10]` word: timeline_core's `nudge <d>`, the message line set either way; `None` for any other word.
    pub(super) fn nudge_verb(&mut self, v: &str) -> Option<bool> {
        if !v.starts_with("nudge") {
            return None;
        }
        let w = slipslide_word(v).or_else(|| timeline_core::editor::nudge_words(v).map(|d| format!("nudge {d}")))?; // STRIANUDGEMORE (SR944): and a free `nudge <d>` (its message line too)
        let r = self.state.verb(&w).unwrap_or(Err(EditError::NoClip));
        self.notes.error = match r {
            Ok(()) => self.nudge_line(),
            Err(e) => Some(timeline_core::editor::refusal_note("nudge", &e)), // STRIANOSEL (SR1338, G2): the refusal text both faces show (a kind-2 `NoClip` says what it needs)
        };
        Some(true)
    }
    /// The selection's new place: `nudge: at <at> (<HH:MM:SS:FF>)` for one clip, `nudge: <n> clips, at <at> (<tc>)` for a
    /// set of `n` (the primary's `at`); `None` with nothing selected.
    pub fn nudge_line(&self) -> Option<String> {
        timeline_core::face::notes::nudge_line(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}

