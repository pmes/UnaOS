// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 7551-8622,
//! the blocks STRIAHELPMORE to STRIAEXPORTQUEUETHREE, moved whole.

use super::*;

// ---- STRIAHELPMORE (LEDGER SR977): the help query field on the bar and drawn on the band (named tail block) ----
// The bar's query field (stria-view's TextField `HELP_FIELD`, firing `SMessage::ConsoleInput` on Enter) is a second door
// onto THE `help <word>` road (`help_search_verb`): its text filters, a text no row matches is refused by name and the help
// left as it was, a blank Enter is the bare `help` toggle. Every ConsoleInput the face takes is a help query (stria reads
// no other). While a query is set, `paint_help` draws it on the band's first line (`find: <q>_`, the `_` the caret) and its
// rows start one line lower; with no query nothing moves, so the bare help paints byte-identically. View-only.
// Owed: NLE5D-KEYS-HELP-FIELD-SYNC (the field's text is not updated when keys change the query: quartzite has no set-text
// message for a TextField), NLE5D-KEYS-HELP-BUTTON-STATE (a Tetra Button carries no state).

/// STRIAHELPMORE (SR977): the id of the bar's help query field (stria-view's `TextField`).
pub const HELP_FIELD: &str = "help_query";

impl Face {
    /// The bar's query field's Enter: `help <q>` through [`Face::help_search_verb`] (a blank text is the bare `help`).
    pub(super) fn help_field(&mut self, q: &str) -> bool {
        self.verb(&timeline_core::face::help_field_word(q)) // STRIAFACEHELP (SR1316): the field's word is timeline_core::face's
    }
    /// The query line the help draws on the band while a query is set (`find: <q>_`); `None` without one.
    pub fn help_query_text(&self) -> Option<String> {
        self.help.query_line() // STRIAFACEHELP (SR1316): timeline_core::face's HelpState
    }
    /// The height the query line takes from the band's top: one `pitch` while a query is set, else nothing.
    pub(super) fn help_query_line(&self, pitch: f32) -> f32 {
        if self.help.query.is_some() { pitch } else { 0.0 }
    }
    /// Draw [`Face::help_query_text`] on the band's first line; nothing without a query.
    pub(super) fn paint_help_query(&self, lab: &mut Labels<'_>, c: &mut Canvas, l: Layout, ascent: f32) {
        let Some(s) = self.help_query_text() else { return };
        view::Text::text(lab, c, &s, HELP_PAD, l.ruler_y as f32 + HELP_PAD + ascent, (0, l.w as i32));
    }
}
// ---- STRIABINMORE (LEDGER SR976): the unused AV reel's lay on every kind its media holds, the bin's thumb (named tail block) ----
// No fn of its own: `bin_unused` lays an unused reel on the first track of EVERY kind its media holds through timeline_core
// `EditorState::place_tracks_at_playhead` (ONE commit, one undo step), and `paint_bin` paints view's `paint_bin_thumb`
// (SR939's rows plus a scroll thumb only when they overflow). The laid V / A pair is not linked (NLE-BIN-AVLINK-GROUP owed).

#[cfg(test)]
mod striabinmore_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn click(n: u32, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserClick(x, y, n)
    }

    /// The fixture plus reel C (synth media: video and audio) on no track.
    fn with_unused() -> (Face, SourceId) {
        let (mut tl, mut src) = synth_fixture();
        let c = tl.add_source("C", 50);
        src.add(c, synth_source(2000, 50, 25)).expect("synthetic source opens");
        (Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2), c)
    }

    /// An unused AV reel lands on V1 and A1 at the playhead in ONE commit; one undo takes both away.
    #[test]
    fn striabinmore_unused_av_reel_lays_video_and_audio() {
        let (mut f, c) = with_unused();
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        assert!(f.on(&click(2, view::bin_point(2))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let laid = Clip::new(c, 0, 50, 15);
        assert_eq!(f.state.timeline, tl0.place(0, laid, Mode::Insert).unwrap().place(1, laid, Mode::Insert).unwrap().link_laid(&[0, 1], laid)); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!((f.state.selection.map(|p| p.0), f.state.selected(), f.state.playhead, f.state.undo_depth()), (Some(0), Some(Clip { group: 1, ..laid }), 65, 1)); // STRIALINKAUTOINSERT (SR9811): the laid clip carries its link
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0, "one undo restores both tracks");
    }

    /// The bin paints a thumb at its right edge only when the rows overflow its canvas.
    #[test]
    fn striabinmore_bin_paint_carries_the_thumb_on_overflow() {
        let (mut f, _) = with_unused();
        let fit = f.paint_role(Role::Bin);
        let (w, h) = f.bin().unwrap().canvas;
        assert_eq!(fit, view::paint_bin_from(&f.state.timeline, w, h, 0, Order::Rgba, None), "every row fits: no thumb");
        assert!(f.on(&SMessage::BrowserResize(320, view::BIN_ROW_H, 2)));
        let got = f.paint_role(Role::Bin);
        assert_eq!(got, view::paint_bin_thumb(&f.state.timeline, 320, view::BIN_ROW_H, 0, Order::Rgba, None));
        assert_ne!(got, view::paint_bin_from(&f.state.timeline, 320, view::BIN_ROW_H, 0, Order::Rgba, None), "the thumb shows");
    }
}
// ---- STRIAAUDIOSCRUBNEXT (LEDGER SR988): a refused scrub step is retried on the face clock (named tail block) ----

impl Face {
    /// STRIAAUDIOSCRUBNEXT (SR988): SR947's gate with the refusal recorded: not due records `ph` as the tick a later face
    /// clock tick owes its sound; due drops the record. Reached only when every other clause of `scrub_burst`'s guard passed.
    pub(super) fn scrub_gate(&mut self, ph: i64) -> bool {
        let due = self.scrub_due();
        self.play.scrub_retry = if due { None } else { Some((ph, ScrubHead::Timeline)) }; // STRIASOURCESCRUBORDER (SR9162): the newest step's record replaces either playhead's (over the reel the caller re-tags it)
        due
    }
    /// STRIAAUDIOSCRUBNEXT (SR988): a refused scrub step is owed its sound: `serve` runs its clock.
    pub fn scrub_pending(&self) -> bool {
        self.play.scrub_retry.is_some() // STRIASOURCESCRUBORDER (SR9162): the one record, either playhead's (file tail)
    }
    /// STRIAAUDIOSCRUBNEXT (SR988): one face clock tick of the retry: playing or a playhead moved off the recorded tick
    /// drops it; not yet due keeps it; due runs SR865's `scrub_burst` itself (the whole guard re-checked) and drops it.
    /// True only when a render happened (the repaint takes its still).
    pub(super) fn scrub_retry_tick(&mut self) -> bool {
        let Some((t, ScrubHead::Timeline)) = self.play.scrub_retry else { return self.source_retry_tick() }; // STRIASOURCESCRUBORDER (SR9162): a timeline-tagged record only; STRIASOURCESCRUBMORE (SR9149): no timeline record: the source's, over the reel (file tail)
        if self.playing || t != self.state.playhead {
            self.play.scrub_retry = None;
            return false;
        }
        if !self.scrub_due() {
            return false;
        }
        let n = self.play.renders;
        self.scrub_burst(i64::MIN);
        self.play.scrub_retry = None;
        self.play.renders != n
    }
}

#[cfg(test)]
mod audioscrubnext_tests {
    use super::playaudio_tests::{Ev, face, still_at};
    use super::*;

    fn btn(down: bool, x: f64, y: f64) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 }
    }

    /// STRIAAUDIOSCRUBNEXT M3: a step the gate refused is owed; a clock tick before the device drained keeps it; the tick
    /// after sounds it (one render) and the paint takes its still.
    #[test]
    fn striaaudioscrubnext_retry_sounds() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 44.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders), (5, 1));
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert_eq!((f.state.playhead, f.played().renders), (15, 1));
        assert!(f.scrub_pending());
        assert!(!f.tick(), "not drained yet");
        assert_eq!(f.played().renders, 1);
        assert!(f.scrub_pending());
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.played().renders), (15, 2));
        assert!(!f.scrub_pending());
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "the paint took the retried still");
        assert_eq!(f.still().cloned(), still_at(15));
        assert!(!f.playing);
    }

    /// STRIAAUDIOSCRUBNEXT M3: a playhead moved off the refused tick drops the retry; play drops it too.
    #[test]
    fn striaaudioscrubnext_retry_dropped() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 44.0, 70.0));
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert!(f.scrub_pending());
        f.state.seek(3);
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(!f.tick());
        assert!(!f.scrub_pending());
        assert_eq!(f.played().renders, 1);

        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 44.0, 70.0));
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert!(f.scrub_pending());
        f.on(&btn(false, 124.0, 70.0));
        f.verb("play");
        assert!(!f.scrub_pending(), "a transport change drops the retry");
    }

    /// STRIAAUDIOSCRUBNEXT M3: a face without a device never owes a retry.
    #[test]
    fn striaaudioscrubnext_no_device() {
        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        mute.on(&btn(true, 44.0, 70.0));
        mute.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert!(!mute.scrub_pending());
        assert!(!mute.tick());
    }
}
// ---- STRIASNAPNEXT (LEDGER SR990): the face note — a success line on the message row (named tail block) ----
// `Face.note` is read by `message_text` after `last_error` (an error wins) and before the export line and the reel
// line; `serve` and the witness never take it, so it stands across repaints until the next acting input clears it.
// ---- STRIAXFADEMORE (LEDGER SR980): the face's note — a success reading on the message row, not an error (named tail block) ----
// SR925 owed NLE-XFADE-READING-STATUS: the crossfade reading (`xfade: 10 equal`) rode `last_error`, so `serve` logged a
// success as a warn and the witness listed it under `"errors"`. It is now `Face::note`, which `message_text` reads after
// `last_error`; the next input that acts clears it at the top of `Face::on` (a typed word, a click, a press, select-all, a
// taken key by `Face::key`'s rule: a one-character key from `BrowserText`, a named one from `BrowserKey`); a pointer move,
// a wheel, a resize or a zoom leaves it. Owed: NLE-FACE-NOTE-USERS (the export's done line still rides `last_error`).

// ---- STRIATRANSITIONNEXT (LEDGER SR991): the new transition length on the message row (named tail block) ----
// A successful length change of the selected transition (`dur ...`, `[` / `]` by button, witness or key: one road through
// `Face::verb`) sets the face `note` `transition: HH:MM:SS:FF (<n> ticks)` (`edl::timecode` at the timeline's fps;
// `transition: <n> ticks` off a 1/fps time base). `message_text` reads it after `last_error`; a refusal stays the error.
// `clear_note` drops it on the next taken command input (an Input, a click, a press, select-all, a named key, a typed
// character); a move, a release, the wheel, a zoom and a resize keep it. The length ops are unchanged:
// `transition_verb` (`set_transition_dur`) and `EditorState::verb` (`dur`). Owed: NLE-TRANSITION-LENGTH-NOTE-DRAG (the
// edge drag's release sets no note), NLE-TRANSITION-LENGTH-KERNEL (the Player selects no transition).

impl Face {
    /// `[`, `]` or `dur ...` with a transition selected: the length change through its one road, then the note on success.
    /// `None` with no transition selected or any other verb (the caller's roads, refusals included, as before).
    pub(super) fn transition_len_verb(&mut self, v: &str) -> Option<bool> {
        self.state.selected_transition()?;
        let failed = match v {
            "[" | "]" => {
                let e0 = self.notes.error.clone();
                self.transition_verb(v)?;
                self.notes.error.is_some() && self.notes.error != e0
            }
            _ if v.split_ascii_whitespace().next() == Some("dur") => match self.state.verb(v)? {
                Ok(()) => false,
                Err(e) => {
                    self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)); // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
                    true
                }
            },
            _ => return None,
        };
        if !failed {
            self.notes.set(self.transition_note());
        }
        Some(true)
    }
    /// The selected transition's length as the note's text; `None` with none selected.
    fn transition_note(&self) -> Option<String> {
        timeline_core::face::notes::transition_note(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}

// ---- STRIAMETERSNEXT (LEDGER SR996): one meter layout for the strip, its clip caps and its clicks (named tail block) ----

#[cfg(test)]
mod striametersnext_tests {
    use super::*;

    /// M3: full bars (0 dB RMS and peak) fill exactly each meter's [`meter_rect`]: every pixel inside is the RMS fill or
    /// the peak line, the row at `y1` and the column at `x1` stay the base; a meter with no rect paints nothing.
    #[test]
    fn striametersnext_strip_paints_exactly_meter_rect() {
        let mut st = EditorState::new(synth_fixture().0);
        st.seek(15);
        let l = Layout::of(320, 160, &st);
        let base = paint(&st, 320, 160, PixelOrder::Rgba, None, None);
        let keys = [Some(1), None];
        let levels: Vec<MeterLevel> = keys.iter().map(|&track| MeterLevel { track, peak_db: 0.0, rms_db: 0.0 }).collect();
        let rgba = paint_meters(base.clone(), l, PixelOrder::Rgba, &levels);
        let at = |px: &[u8], x: i64, y: i64| px[((y as usize) * 320 + x as usize) * 4..((y as usize) * 320 + x as usize) * 4 + 4].to_vec();
        for k in keys {
            let (x0, y0, x1, y1) = meter_rect(l, k).expect("a bar");
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = at(&rgba, x, y);
                    assert!(p == METER_RMS.to_vec() || p == METER_PEAK.to_vec(), "{k:?} ({x}, {y})");
                }
                assert_eq!(at(&rgba, x1, y), at(&base, x1, y), "{k:?} column x1 untouched");
            }
            for x in x0..x1 {
                assert_eq!(at(&rgba, x, y1), at(&base, x, y1), "{k:?} row y1 untouched");
            }
        }
        let off = Some(l.rows + 5);
        assert!(meter_rect(l, off).is_none());
        let none = [MeterLevel { track: off, peak_db: 0.0, rms_db: 0.0 }];
        assert_eq!(paint_meters(base.clone(), l, PixelOrder::Rgba, &none), base, "no rect paints nothing");
    }
}
// ---- STRIAINSERTMARKSKEYSNEXT (LEDGER SR985): the all-tracks insert words and the target track on the face (named tail block) ----
// `insert-all` / `insert-marked-all` are SR924's laid words too (the laid line names the clip they lay); `target` goes through
// timeline_core's ONE dispatch (`EditorState::verb`: session state, no undo step, the document stays clean) and leaves
// `target: V2` / `target: off` in SR924's `laid` note (cleared by the next taken input); a refusal is `<word>: <why>`.
// NLE-INSERT-TARGET-PAINT: timeline_core view.rs `paint_target` marks the target row, no face code (STRIATARGETPAINT SR9197); NLE-INSERT-TARGET-HEADER-CLICK BUILT by SR9215 (`pick_header` fires `target <label>`).

impl Face {
    /// The `target` words: timeline_core's dispatch, then the note (`Some(true)`); `None` for any other word.
    pub(super) fn target_verb(&mut self, v: &str) -> Option<bool> {
        if v.split_ascii_whitespace().next()? != "target" {
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => self.notes.set(timeline_core::editor::edit_note(&self.state, v)), // STRIAKBANDSAVE (SR9140): the target note is timeline_core's edit_note (both faces)
            Err(e) => {
                self.notes.set(None);
                self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)); // STRIAKBANDREFUSAL (SR9156): timeline_core's refusal_note, the text the kernel Player's band shows too
            }
        }
        Some(true)
    }
}
// ---- STRIAEXPORTPRESETSNEXT (LEDGER SR989): the picked export preset named on the message row (named tail block) ----
impl Face {
    /// The message row's last fallback while a preset is picked ([`Face::export_preset`]): `export preset <name>`, shown
    /// whenever nothing else is said (an error, a note, a running job and a reel line all win). None without a pick, so
    /// the default face paints nothing new.
    pub(super) fn picked_line(&self) -> Option<String> {
        timeline_core::face::notes::picked_line(self.export_preset.map(|p| p.name)) // STRIAFACENOTES (SR1322): timeline_core::face's text
    }
}
// ---- STRIAJKLNEXT (LEDGER SR987): NLEPLAY-SYNC, the face's A/V offset against consumed (named tail block) ----
// A played tick shows its still as it pushes its sound, so the picture leads by the ring's fill. The face keeps ONE gneiss_pal
// `avsync::AudioClock` per heard 1x run (the clock media.rs's `MasterClock::Audio` wraps), fed by the device's `consumed` delta,
// and ONE `DriftMeter` that records each shown tick's pts against it (pts - clock > 0: the picture leads). Measurement only.
// Seeded at a run's first tick and at every discontinuity (`play.next != Some(ph)`, play_tick's flush test); nothing is
// recorded on a seed tick; not measured at rate != 1, muted or paused (the clock drops, 1x reseeds). Latency 0 and no wall
// interpolation (seat ruling): the clock reads exactly what the device consumed. Wire: `[STRIA] :: nle play sync av_max_ms=
// av_mean_ms= ticks=` once per heard run that recorded a tick; `Face::play_sync`. Owed: NLEPLAY-SYNC-PACE (the picture
// shown at the clock's tick), NLEPLAY-SYNC-SHUTTLE (measured at 2x..8x / reverse through `set_rate_ppm`).

/// STRIAJKLNEXT (SR987): the heard run's clock (None until seeded), the consumed count it was last fed at, the run's offsets.
pub(super) struct PlaySync {
    pub(super) clock: Option<gneiss_pal::dsp::avsync::AudioClock>,
    seen: u64,
    pub(super) meter: gneiss_pal::dsp::avsync::DriftMeter,
}

impl Default for PlaySync {
    fn default() -> Self {
        PlaySync { clock: None, seen: 0, meter: gneiss_pal::dsp::avsync::DriftMeter::default() }
    }
}

impl Face {
    /// STRIAJKLNEXT (SR987): a heard run starts (`live`: a fresh clock and meter) or ends (the offsets logged once, the clock
    /// dropped; the meter stays readable until the next run).
    pub(super) fn sync_run(&mut self, live: bool) {
        if live {
            self.play.sync = PlaySync::default();
            return;
        }
        self.play.sync.clock = None;
        let r = self.play.sync.meter.report();
        if r.av_count > 0 {
            log::info!("[STRIA] :: nle play sync av_max_ms={} av_mean_ms={:.1} ticks={}", r.av_max_ns / 1_000_000, r.av_mean_ns / 1e6, r.av_count);
        }
    }
    /// STRIAJKLNEXT (SR987): the played forward tick shown at `ph`, before its push: seed the clock at `ph` (the first tick, a
    /// discontinuity), else feed it the consumed delta and record `ph`'s pts against it. Not at rate != 1, muted or paused.
    pub(super) fn sync_mark(&mut self, ph: i64) {
        let consumed = match self.play.out.as_ref() {
            Some(o) if self.play.live && self.rate == 1 => o.consumed(),
            _ => {
                self.play.sync.clock = None;
                return;
            }
        };
        let pts = self.state.timeline.tb.to_ns(ph);
        let jump = self.play.next != Some(ph);
        let s = &mut self.play.sync;
        if !jump && s.clock.is_some() {
            if let Some(c) = s.clock.as_mut() {
                c.on_played(consumed.saturating_sub(s.seen));
                // STRIAPLAYSYNCPACE (SR9055): the offset is recorded when the still is presented, `Face::pace` (file tail)
            }
            s.seen = consumed;
        } else {
            let src: std::sync::Arc<dyn gneiss_pal::dsp::avsync::TimeSource> = std::sync::Arc::new(gneiss_pal::dsp::avsync::SystemTime::new());
            let mut c = gneiss_pal::dsp::avsync::AudioClock::new(src, self.play.rate, 0, 0);
            c.seek(pts);
            c.play();
            s.clock = Some(c);
            s.seen = consumed;
        }
    }
    /// STRIAJKLNEXT (SR987): the A/V offsets of the current (or last) heard 1x run: each shown tick's pts minus the AudioClock
    /// fed by the device's `consumed` (max / mean / count).
    pub fn play_sync(&self) -> gneiss_pal::dsp::avsync::DriftReport {
        self.play.sync.meter.report()
    }
}

#[cfg(test)]
mod striajklnext_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::SYNTH_RATE;
    use std::sync::{Arc, Mutex};

    /// The tests' device: takes every sample; `consumed` lags what was pushed by `lag` frames.
    struct Out {
        pushed: Arc<Mutex<u64>>,
        lag: u64,
    }
    impl AudioOut for Out {
        fn push(&mut self, stereo: &[f32]) -> usize {
            *self.pushed.lock().unwrap() += (stereo.len() / 2) as u64;
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.pushed.lock().unwrap().saturating_sub(self.lag)
        }
    }

    fn face(lag: u64) -> Face {
        let (tl, src) = synth_fixture();
        let out = Out { pushed: Arc::new(Mutex::new(0)), lag };
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(out), SYNTH_RATE)
    }

    /// STRIAJKLNEXT M3: a device that has played all it was given: three 1x ticks, the first seeds, two offsets, both 0.
    #[test]
    fn striajklnext_sync_heard_device() {
        let mut f = face(0);
        f.verb("play");
        for _ in 0..3 {
            assert!(f.tick());
        }
        let r = f.play_sync();
        assert_eq!((r.av_count, r.av_max_ns), (2, 0), "{r:?}");
    }

    /// STRIAJKLNEXT M3: a device 960 frames behind (20 ms at 48 kHz): every recorded offset is the picture leading by 20 ms,
    /// within one frame.
    #[test]
    fn striajklnext_sync_reads_ring_lag() {
        let mut f = face(960);
        f.verb("play");
        for _ in 0..3 {
            assert!(f.tick());
        }
        let r = f.play_sync();
        assert_eq!(r.av_count, 2, "{r:?}");
        assert!((r.av_max_ns - 20_000_000).abs() <= 21_000, "{r:?}");
        assert!((r.av_mean_ns - 20_000_000.0).abs() <= 21_000.0, "{r:?}");
    }

    /// STRIAJKLNEXT M3: a 2x shuttle is not measured: one 1x tick seeds, the 2x ticks drop the clock, nothing is recorded.
    #[test]
    fn striajklnext_sync_not_shuttle() {
        let mut f = face(0);
        assert!(f.on(&SMessage::BrowserText("l".into())));
        assert!(f.tick());
        assert!(f.on(&SMessage::BrowserText("l".into())));
        assert_eq!(f.rate, 2);
        for _ in 0..3 {
            assert!(f.tick());
        }
        assert_eq!(f.play_sync().av_count, 0);
        assert!(f.play.sync.clock.is_none());
    }

    /// STRIAJKLNEXT M3: no device, nothing measured.
    #[test]
    fn striajklnext_sync_muted() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.verb("play");
        for _ in 0..3 {
            assert!(f.tick());
        }
        assert_eq!(f.play_sync().av_count, 0);
        assert!(f.play.sync.clock.is_none());
    }
}
// ---- STRIAOPACITYNEXT (LEDGER SR993): the face note, a success line that is not an error (named tail block) ----
// NLE-OPACITY-MORE-NOTE. `Face.note` holds a success line (the opacity step's `opacity: <pct> %`); `message_text` reads it
// after `last_error`, so the witness and `serve`, which take `last_error`, never report it as an error. The next taken
// input clears it: a typed word, a click, a press, select-all, a named key, a one-character text; a pointer move, a
// release, the wheel, a zoom or a resize keeps it.

// ---- STRIAROLLNEXT (LEDGER SR999): the roll tool's cue and GTK's order for the slide-ten chords (named tail block) ----
// While the roll tool is on and no drag is live, `paint_role` paints timeline_core's `view::paint_roll_cue` under the drag
// overlay: a ROLL_CUE column over each cut a press on the primary's handles would roll (the press road and SR954's
// `Drag::rolled` asked on a probe state); off, the canvas is untouched. SR752's Cmd slide-ten rows take GTK's chord order
// (`Shift+Meta+less` / `Shift+Meta+greater`), as SR954 did for the roll rows. Owed: NLE-ROLL-TOOL-CUE-KERNEL.
// ---- STRIATHUMBNAILSNEXT (LEDGER SR997): heads and peak tables decoded off the face's thread (named tail block) ----
// SR839's heads (`Thumbs::thumb_for`) and SR827's peak tables (`nle::scan_peaks`) were decoded on the face's thread inside the
// paint: a long-GOP head held a paint for its run-up, a long source's first paint for its whole audio decode. `serve` (the
// windowed face; its only caller is stria-view's window) now calls `Face::decode_off_thread`, which starts ONE worker thread
// taking the face's `Arc<Sources>` per job (STRIAPROXYWATCH SR9079: no lifelong clone; see its tail block). RULES:
// * ASK: with a worker, `thumb_for` sends a `BgJob::Head` for an absent key and caches a `None` placeholder (the body keeps its
//   bar; `fill`'s `contains_key` asks once); `wave_fill` sends a `BgJob::Scan` and caches `None` (the body stays flat). The
//   THUMBS_PER_PAINT / THUMB_BUDGET_MS rules are unchanged: they bound the requests one paint makes.
// * DECODE: the worker runs THE SAME roads: `thumb_for` on a scratch `Thumbs` (no worker: synchronous) and `scan_peaks`.
// * TAKE: `WavePeaks::drain_bg`, at `wave_fill`'s start (every paint), moves each finished job into the face's maps (a head
//   through `Thumbs::insert`, overwriting its placeholder; `decodes` / `scans` counted as they land).
// * WAKE: `thumbs_pending` is also true while a job is out, so `serve`'s existing clock runs until the results land (STRIATHUMBSBGWAKE SR9928: it repaints only on a tick that lands one).
// * LOST: a worker gone (its channel disconnected) is dropped and its in-flight keys are removed, so the face's own thread asks
//   again. A face not served (the witness, every test) never starts a worker and stays synchronous (its frames unchanged).
// No lock but SR9935's cancel set: the maps stay the face thread's; the results move by channel. NLE-THUMBNAILS-BG-WAKE BUILT by SR9928 (file tail).
// NLE-THUMBNAILS-BG-CANCEL BUILT by SR9935 (a queued head the view no longer shows is skipped; file tail); owed NLE-THUMBNAILS-BG-CANCEL-RUNNING (a head decoding, or a
// dropped face's running job, finishes).

/// STRIATHUMBNAILSNEXT (SR997): one job for the decode worker.
pub(super) enum BgJob {
    /// A head: the face's timeline with its tracks cleared (`thumb_for` builds its one-clip timeline from it) and the key.
    Head(Timeline, timeline_core::SourceId, i64, Arc<Sources>, u64), // STRIAPROXYWATCH (SR9079): the job's own clone and its generation
    /// A source's peak table.
    Scan(timeline_core::SourceId, Arc<Sources>, u64), // STRIAPROXYWATCH (SR9079): the job's own clone and its generation
}

/// STRIATHUMBNAILSNEXT (SR997): one finished job (a head with the worker's decode count; a table).
pub(super) enum BgDone {
    Head((timeline_core::SourceId, i64), Option<Still>, u32, u64), // STRIAPROXYWATCH (SR9079): + the job's generation
    Scan(timeline_core::SourceId, Option<view::Peaks>, u64), // STRIAPROXYWATCH (SR9079): + the job's generation
    Dropped((timeline_core::SourceId, i64)), // STRIATHUMBSBGCANCEL (SR9935): a queued head the view no longer showed, answered without its decode (file tail)
}

/// STRIATHUMBNAILSNEXT (SR997): the decode worker's channel ends and the jobs in flight.
pub(super) struct Bg {
    pub(super) tx: std::sync::mpsc::Sender<BgJob>,
    pub(super) rx: std::sync::mpsc::Receiver<BgDone>,
    pub(super) out: u32,
    pub(super) heads: Vec<(timeline_core::SourceId, i64)>,
    pub(super) scans: Vec<timeline_core::SourceId>,
    pub(super) lease: Option<(Arc<Sources>, u64)>, // STRIAPROXYWATCH (SR9079): the face's parked clone and generation, taken at a paint, released by a reload
    pub(super) gone: Arc<std::sync::Mutex<std::collections::BTreeSet<(timeline_core::SourceId, i64)>>>, // STRIATHUMBSBGCANCEL (SR9935): the in-flight heads the last served paint did not show (file tail)
    pub(super) dropped: u32, // STRIATHUMBSBGCANCEL (SR9935): the heads answered `Dropped` so far (file tail)
}

impl Bg {
    /// The worker thread over `sources`; it ends when the face's job sender drops. A refused spawn: `None` (synchronous).
    fn start() -> Option<Bg> { // STRIAPROXYWATCH (SR9079): no lifelong clone: each job carries its own
        let (tx, jobs) = std::sync::mpsc::channel::<BgJob>();
        let (done, rx) = std::sync::mpsc::channel::<BgDone>();
        let gone = Arc::new(std::sync::Mutex::new(std::collections::BTreeSet::new())); // STRIATHUMBSBGCANCEL (SR9935): the cancel set (file tail)
        let worker_gone = gone.clone(); // STRIATHUMBSBGCANCEL (SR9935): the worker's handle on it
        let spawned = std::thread::Builder::new().name("nle-face-decode".into()).spawn(move || {
            for job in jobs {
                let job = match bg_skip(job, &worker_gone) { // STRIATHUMBSBGCANCEL (SR9935): a head the view no longer shows is answered without its decode (file tail)
                    Ok(j) => j,
                    Err(d) => {
                        if done.send(d).is_err() {
                            break;
                        }
                        continue;
                    }
                };
                let d = match job {
                    BgJob::Head(tl, src, src_in, sources, sgen) => {
                        let mut t = Thumbs::default();
                        let s = t.thumb_for(&tl, &sources, src, src_in).cloned();
                        drop(sources);
                        BgDone::Head((src, src_in), s, t.decodes, sgen)
                    }
                    BgJob::Scan(id, sources, sgen) => {
                        let p = match crate::nle::scan_peaks(&sources, id, view::PEAKS_PER_SEC) {
                            Ok(p) => p,
                            Err(e) => {
                                log::debug!("[nle-face] waveform {id:?}: {e}");
                                None
                            }
                        };
                        drop(sources);
                        BgDone::Scan(id, p, sgen)
                    }
                };
                if done.send(d).is_err() {
                    break;
                }
            }
        });
        match spawned {
            Ok(_) => Some(Bg { tx, rx, out: 0, heads: Vec::new(), scans: Vec::new(), lease: None, gone, dropped: 0 }), // STRIATHUMBSBGCANCEL (SR9935): + the cancel set and its count
            Err(e) => {
                log::warn!("[nle-face] decode worker: {e} (decoding on the face's thread)");
                None
            }
        }
    }
}

impl Thumbs {
    /// STRIATHUMBNAILSNEXT (SR997): with a worker and `(src, src_in)` not keyed, queue its head and cache the `None`
    /// placeholder (true); otherwise false (the synchronous road runs).
    pub(super) fn ask_head(&mut self, tl: &Timeline, src: timeline_core::SourceId, src_in: i64) -> bool {
        if self.map.contains_key(&(src, src_in)) {
            return false;
        }
        let sent = match self.bg.as_mut() {
            None => false,
            Some(bg) => {
                let mut one = tl.clone();
                one.tracks.clear();
                let ok = bg.lease.clone().is_some_and(|(s, g)| bg.tx.send(BgJob::Head(one, src, src_in, s, g)).is_ok()); // STRIAPROXYWATCH (SR9079): no lease: the face's own road
                if ok {
                    bg.out += 1;
                    bg.heads.push((src, src_in));
                }
                ok
            }
        };
        if sent {
            self.insert((src, src_in), None);
        }
        sent
    }
    /// STRIATHUMBNAILSNEXT (SR997): with a worker, queue source `id`'s peak scan (true: the caller caches the placeholder).
    pub(super) fn ask_scan(&mut self, id: timeline_core::SourceId) -> bool {
        match self.bg.as_mut() {
            None => false,
            Some(bg) => {
                let ok = bg.lease.clone().is_some_and(|(s, g)| bg.tx.send(BgJob::Scan(id, s, g)).is_ok()); // STRIAPROXYWATCH (SR9079): no lease: the face's own road
                if ok {
                    bg.out += 1;
                    bg.scans.push(id);
                }
                ok
            }
        }
    }
    /// STRIATHUMBNAILSNEXT (SR997): a job is out on the worker.
    pub(super) fn bg_busy(&self) -> bool {
        self.bg.as_ref().is_some_and(|b| b.out > 0)
    }
}

impl WavePeaks {
    /// STRIATHUMBNAILSNEXT (SR997): every finished job into the face's maps; `block`: wait until no job is out.
    pub(super) fn drain_bg(&mut self, block: bool, reloaded: &[(timeline_core::SourceId, u64)]) { // STRIAPROXYWATCH (SR9079): `reloaded` judges each result's generation
        use std::sync::mpsc::TryRecvError;
        loop {
            let Some(bg) = self.thumbs.bg.as_mut() else { return };
            if bg.out == 0 {
                return;
            }
            let got = if block { bg.rx.recv().map_err(|_| TryRecvError::Disconnected) } else { bg.rx.try_recv() };
            match got {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.bg_lost();
                    return;
                }
                Ok(BgDone::Head(k, s, n, g)) => {
                    bg.out = bg.out.saturating_sub(1);
                    bg.heads.retain(|h| *h != k); if stale_in(reloaded, Some(k.0), g) { self.thumbs.map.remove(&k); continue; } // STRIAPROXYWATCH (SR9079): a head of the media before a reload: dropped with its placeholder (the face asks again)
                    self.thumbs.decodes += n;
                    self.thumbs.insert(k, s);
                }
                Ok(BgDone::Scan(id, p, g)) => {
                    bg.out = bg.out.saturating_sub(1);
                    bg.scans.retain(|x| *x != id); if stale_in(reloaded, Some(id), g) { self.map.remove(&id); continue; } // STRIAPROXYWATCH (SR9079): a table of the media before a reload: dropped with its placeholder
                    self.map.insert(id, p);
                    self.scans += 1;
                }
                Ok(BgDone::Dropped(k)) => self.bg_dropped(k), // STRIATHUMBSBGCANCEL (SR9935): a skipped head's placeholder removed (file tail)
            }
        }
    }
    /// STRIATHUMBNAILSNEXT (SR997): the worker is gone: drop it and its in-flight placeholders (the face's thread asks again).
    fn bg_lost(&mut self) {
        if let Some(bg) = self.thumbs.bg.take() {
            log::warn!("[nle-face] decode worker gone: {} jobs back on the face's thread", bg.out);
            for k in &bg.heads {
                self.thumbs.map.remove(k);
            }
            for id in &bg.scans {
                self.map.remove(id);
            }
        }
    }
}

impl Face {
    /// STRIATHUMBNAILSNEXT (SR997): decode heads and peak tables on one worker thread from now on (`serve` calls it once).
    pub fn decode_off_thread(&mut self) {
        if self.peaks.thumbs.bg.is_none() {
            self.peaks.thumbs.bg = Bg::start(); // STRIAPROXYWATCH (SR9079): the lease is taken at the next paint
        }
    }
    /// STRIATHUMBNAILSNEXT (SR997): wait until the worker holds no job, every result in the face's maps.
    pub fn bg_settle(&mut self) {
        self.peaks.drain_bg(true, &self.reloaded); // STRIAPROXYWATCH (SR9079)
    }
    /// STRIATHUMBNAILSNEXT (SR997): the face decodes off its thread.
    pub fn bg_running(&self) -> bool {
        self.peaks.thumbs.bg.is_some()
    }
}
// ---- STRIALOUDNESSNEXT (LEDGER SR995): the loudness range and true peak on the loudness line (named tail block) ----

/// STRIALOUDNESSNEXT (SR995): the finished measure's line: [`loudness_line`] of its LUFS with `, LRA <x.x> LU, true peak
/// <y.y> dBTP` right after `LUFS integrated` (before the ticks note and the floor's gate phrase); no audio and a
/// refusal read exactly as [`loudness_line`].
pub fn loudness_reading_line(r: &Result<Option<crate::nle::LoudnessReading>, RenderError>, range: &Option<std::ops::Range<i64>>) -> String {
    match r {
        Ok(Some(x)) => loudness_line(&Ok(Some(x.lufs)), range).replacen("LUFS integrated", &format!("LUFS integrated, LRA {:.1} LU, true peak {:.1} dBTP", x.range_lu, x.true_peak_db), 1),
        Ok(None) => loudness_line(&Ok(None), range),
        Err(e) => loudness_line(&Err(e.clone()), range),
    }
}
// ---- STRIAPANNEXT (LEDGER SR994): the face note — a success line after last_error, and the pan drag's reading (named tail block) ----
// `Face::note` holds a success line (SR897's pan reading `pan: R 25`, a committed pan drag's): `message_text` reads it after
// `last_error` and before the export / reel lines; `serve` and the witness do not take it (they take `last_error`), so it stays on
// the message row until the next taken input clears it: an `Input`, a `BrowserClick`, a button press, `BrowserSelectAll`, a
// named `BrowserKey` or a one-character `BrowserText` (a pointer move, a button release, a resize keep it).
// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): the marker style words' note and refusals; the face note (named tail block) ----
// `marker colour [<name>]` / `marker range` (the Marker Colour / Marker Range buttons) are timeline_core's `EditorState::verb`
// words (ONE commit each); the face words the result: a success is the face `note` (`marker M1 colour red at <tc>`,
// `marker M1 range <tc>..<tc>`, `marker M1 range cleared at <tc>`), a refusal is `last_error` (`marker colour: no marker at
// <tc>`, `marker colour: M1 is already red`, `marker colour: no colour <x> (orange, red, ...)`, `marker range: no marker
// at or before <tc>`, `marker range: M1 already ends at <tc>`). `Face.note` is read by `message_text` after `last_error`
// and cleared by `clear_note` on the next acting input (the rule SR980 / SR990 / SR991 wrote).

impl Face {
    /// The playhead tick `t` as the message rows word it (`HH:MM:SS:FF`, the tick when the rate is not an integer fps).
    pub(super) fn marker_tc(&self, t: i64) -> String {
        timeline_core::editor::jump_tc(&self.state.timeline, t) // STRIAJUMPTCONE (SR9319): THE tc rule (timeline_core editor.rs)
    }
    /// The marker style words (`timeline_core::editor::marker_style_word`) through the one dispatch, with their note or
    /// refusal; `None` for any other word.
    pub(super) fn marker_style_verb(&mut self, v: &str) -> Option<bool> {
        let ph = self.state.playhead;
        let Some(word) = timeline_core::editor::marker_style_word(v) else {
            let mut w = v.split_ascii_whitespace();
            if let (Some("marker"), Some("colour"), Some(x), None) = (w.next(), w.next(), w.next(), w.next()) {
                self.notes.error = Some(format!("marker colour: no colour {x} ({})", timeline_core::MARKER_COLOURS.join(", ")));
                return Some(true);
            }
            return None;
        };
        let colour_name = |c: u8| timeline_core::MARKER_COLOURS.get(usize::from(c)).copied().unwrap_or("?");
        match word {
            timeline_core::editor::MarkerStyle::Colour(c) => {
                let before = self.state.timeline.marker_at(ph).map(|m| (m.name.clone(), m.colour));
                let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
                let now = self.state.timeline.marker_at(ph).map(|m| (m.name.clone(), m.colour));
                match (r, before, now) {
                    (Ok(()), _, Some((name, k))) => self.notes.set(Some(format!("marker {name} colour {} at {}", colour_name(k), self.marker_tc(ph)))),
                    (Err(EditError::Marker), None, _) => self.notes.error = Some(format!("marker colour: no marker at {}", self.marker_tc(ph))),
                    (Err(EditError::Marker), Some((name, k)), _) if c == Some(k) => self.notes.error = Some(format!("marker colour: {name} is already {}", colour_name(k))),
                    (r, _, _) => self.notes.error = Some(format!("marker colour: {}", r.err().map_or_else(String::new, |e| e.to_string()))),
                }
            }
            timeline_core::editor::MarkerStyle::Range => {
                let before = self.state.timeline.marker_before(ph).map(|m| (m.name.clone(), m.at, m.len));
                let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
                match (r, before) {
                    (Ok(()), Some((name, at, _))) if ph == at => self.notes.set(Some(format!("marker {name} range cleared at {}", self.marker_tc(at)))),
                    (Ok(()), Some((name, at, _))) => self.notes.set(Some(format!("marker {name} range {}..{}", self.marker_tc(at), self.marker_tc(ph)))),
                    (Err(EditError::Marker), None) => self.notes.error = Some(format!("marker range: no marker at or before {}", self.marker_tc(ph))),
                    (Err(EditError::Marker), Some((name, at, len))) => self.notes.error = Some(format!("marker range: {name} already ends at {}", self.marker_tc(at + len))),
                    (r, _) => self.notes.error = Some(format!("marker range: {}", r.err().map_or_else(String::new, |e| e.to_string()))),
                }
            }
        }
        Some(true)
    }
}
// ---- STRIATRACKGAINTHREE (LEDGER SR9024): the face note, mute / solo's success line, the gain line's track (named tail block) ----
// THE NOTE: `Face::note` is a success line (never an error): `message_text` reads it right after `last_error`, and
// `clear_note` drops it on the next acting input (`Input`, `BrowserClick`, a pressed `BrowserButton`, `BrowserSelectAll`, a
// named `BrowserKey`, a one-char `BrowserText`); a hover, scroll or resize keeps it. `mute` / `solo` (bare: the selected
// clip's track, SR837; `<ch>`: the named track, SR983) ride timeline_core's ONE verb dispatch; after an edit the note reads
// `mute: A2 on` / `solo: V1 off` (the track's flag after the toggle); a refusal stays `<the word as typed>: <EditError>` on
// `last_error`. The track gain words' line names the channel word's track when one is given, else the selection's.
impl Face {
    /// The track a track word acts on: its second word's named track, else the selected clip's track.
    pub(super) fn gain_track(&self, v: &str) -> Option<usize> {
        v.split_ascii_whitespace().nth(1).and_then(|ch| self.state.timeline.track_named(ch)).or_else(|| self.state.selection.map(|(t, _)| t))
    }
    /// The `mute` / `solo` words (bare and `<ch>`) and their note; `None` for any other word.
    pub(super) fn track_flag_face_verb(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next().filter(|w| matches!(*w, "mute" | "solo"))?;
        let track = self.gain_track(v);
        match self.state.verb(v) {
            Some(Ok(())) => {
                let tl = &self.state.timeline;
                self.notes.set(track.and_then(|t| tl.tracks.get(t).map(|tr| format!("{word}: {} {}", track_word(tl, t), if (if word == "solo" { tr.solo } else { tr.muted }) { "on" } else { "off" }))));
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            None => return None,
        }
        Some(true)
    }
}

// ---- STRIAUNDOTHREE (LEDGER SR9027): redo entries on the noted history line, picked by pointer (named tail block) ----
// The history words' note (SR973) carries the redo entries after the undo line: `history: 1 split || redo: r1 delete | r2
// slip +1` (the top n redo entries, next first, from timeline_core's ONE name store through `EditorState::redo_history`);
// with an empty redo stack the note is the history line unchanged. The line rides the note alone (SR10051: `last_error` is
// cleared, so serve does not warn and stria-view lists it under note). A press on an entry `r<q> <word>` runs SR934's one jump road, `redo <q>`: forward to after that entry,
// named on the message line; a press elsewhere in the redo part is taken and moves nothing. Owed: NLE-UNDO-PICK-SPLIT.

// STRIAUNDOTHREE (SR9027): the separator between the undo line and the redo entries on the note.
pub(super) use timeline_core::face::REDO_SEP; // STRIAUNDOTHREE (SR9027); STRIAFACEHISTORY (SR1318): timeline_core::face's

impl Face {
}

// ---- STRIAPROXYTHREE (LEDGER SR9026): a reel changed on disk reloads, its proxy follows; the face note (named tail block) ----
// `Face::note` (SR994's shape) holds a success line: `message_text` reads it after `last_error`; `clear_note` clears it on the
// next acting input. WATCH: at each acting input (`Face::on`, after `takes`) every reel path's SR882 `proxy_stamp` is compared
// with the stamp recorded at open (`watch_arm`, from `with_reel_paths`; a file already off the opened bytes' length records ""
// so the first acting input reloads it). A changed reel reopens through the ONE reopen, `Sources::add` (its old media stays on
// a refusal), only while no export / proxy job holds the shared `Arc<Sources>` (else the note says it waits and the next acting
// input retries); a proxy it carried is detached (`Sources::clear_proxy`: it is the old content's) and queued on SR915's
// `proxy_queue`, so SR882's one `proxy_start` rebuilds it. The timeline is untouched (Source.duration is the document's; a
// file whose length moved only says so, STRIAPROXYWATCHLENGTH SR9958, file tail): no undo step, the document clean.


impl Face {
    /// Record each reel file's stamp as opened; a file whose length is not the opened bytes' records "" (reloads at once).
    pub(super) fn watch_arm(&mut self) {
        let mut watched = Vec::new();
        for (reel, path) in &self.reel_paths {
            let src = self.state.timeline.source_by_reel(reel).map(|s| s.id);
            let same = src.is_some_and(|s| std::fs::metadata(path).map(|m| m.len()).ok() == self.sources.byte_len(s));
            watched.push((reel.clone(), if same { proxy_stamp(path).unwrap_or_default() } else { String::new() }));
        }
        self.watched = watched;
    }
    /// On an acting input: reload every reel whose file stamp moved since it was recorded. The note reads
    /// `watch: A: reloaded <n> bytes[, proxy rebuilds]; ..` (or `watch: A: changed on disk; reloads after the running job`);
    /// a refusal is `watch: A: <why>` on `last_error`; a queued rebuild runs SR915's `proxy_next`.
    pub(super) fn watch_sources(&mut self, msg: Option<&SMessage>) { // STRIAPROXYWORKERSCAN (SR9132): `None` is the clock's idle scan (file tail)
        if !msg.is_none_or(|m| self.acting(m)) || self.reel_paths.is_empty() { // STRIAPROXYWORKERSCAN (SR9132): an idle scan passes the gate (file tail)
            return;
        }
        let (mut changed, mut gone) = (Vec::new(), Vec::new()); // STRIAWATCHRELINK (SR9181): the reels whose file vanished (file tail)
        for (reel, path) in &self.reel_paths {
            let Some(now) = proxy_stamp(path) else { gone.push((reel.clone(), path.clone())); continue }; // STRIAWATCHRELINK (SR9181)
            let Some(src) = self.state.timeline.source_by_reel(reel).map(|s| s.id) else { continue };
            if self.watched.iter().find(|(r, _)| r == reel).map(|(_, s)| s.as_str()) != Some(now.as_str()) {
                changed.push((src, reel.clone(), path.clone(), now));
            }
        }
        self.watch_vanished(gone); if changed.is_empty() { // STRIAWATCHRELINK (SR9181): a vanished reel is lost, said once (file tail)
            return;
        }
        self.bg_release(); let Some(sources) = Arc::get_mut(&mut self.sources) else { // STRIAPROXYWATCH (SR9079): the decode worker's parked lease released first (file tail)
            let reels: Vec<String> = changed.into_iter().map(|(_, r, _, _)| r).collect();
            self.notes.set(Some(format!("watch: {}: changed on disk; reloads after the running job", reels.join(", ")))); self.watch_seen.note = self.notes.note.clone();
            return;
        };
        let (mut parts, mut refused, mut queue) = (Vec::new(), Vec::new(), Vec::new());
        let mut lengths = Vec::new(); // STRIAPROXYWATCHLENGTH (SR9958): (reel, ticks before, ticks after) per reloaded reel
        for (src, reel, path, now) in changed {
            let was = timeline_core::SourceIndex::duration(&*sources, src); // STRIAPROXYWATCHLENGTH (SR9958): the media's ticks before the reopen
            let r = sources.add_file(src, &path).map(|n| n as usize).map_err(|e| match e { crate::nle::FileError::Io(e) => format!("{}: {e}", path.display()), e => e.to_string() }); // DEMUX-READ-SPANS (SR1427): the reel reopened through its file
            match r {
                Ok(n) => { self.sources_gen += 1; self.reloaded.retain(|(s, _)| *s != src); self.reloaded.push((src, self.sources_gen)); self.watch_seen.lost.retain(|(r, _)| *r != reel); // STRIAWATCHRELINK (SR9181): a reloaded reel is found; STRIAPROXYWATCH (SR9079): the one generation moves (file tail)
                    lengths.push((reel.clone(), was, timeline_core::SourceIndex::duration(&*sources, src))); // STRIAPROXYWATCHLENGTH (SR9958)
                    self.pcache.drop_summary(src); // fold3 r6 (SR918): the reloaded file's line is read again (`relink` reloads through here)
                    let follow = sources.clear_proxy(src);
                    if follow {
                        queue.push((src, reel.clone()));
                    }
                    parts.push(format!("{reel}: reloaded {n} bytes{}", if follow { ", proxy rebuilds" } else { "" }));
                }
                Err(e) => { self.watch_seen.lost.retain(|(r, _)| *r != reel); self.watch_seen.lost.push((reel.clone(), false)); refused.push(format!("watch: {reel}: {e}")) } // STRIAWATCHRELINK (SR9181): a refused reopen is lost (its line is the one message)
            }
            self.watched.retain(|(r, _)| *r != reel);
            self.watched.push((reel, now));
        }
        self.trans_still = None; self.cache_sweep(); // STRIAPROXYSCAN (SR9116): heads, tiles and tables of the reloaded reels dropped (file tail)
        self.meters.reset();
        self.watch_length(lengths, &mut parts); // STRIAPROXYWATCHLENGTH (SR9958): a file whose length moved says so on its part (file tail)
        if !parts.is_empty() {
            self.notes.set(Some(format!("watch: {}", parts.join("; ")))); self.watch_seen.note = self.notes.note.clone();
        }
        if !refused.is_empty() {
            let line = refused.join("; ");
            self.notes.error = Some(match self.notes.error.take() {
                Some(l) => format!("{l}; {line}"),
                None => line,
            });
        }
        if !queue.is_empty() {
            self.proxy_queue.extend(queue);
            self.proxy_next();
        }
    }
}

// ---- STRIABINTHREE (LEDGER SR9025): the bin's thumb drag and row range drag (named tail block) ----
// A press on the bin (a Surface that sends `BrowserButton`) starts ONE drag, [`BinGrab`]: on SR976's thumb (its column, only
// when the rows overflow) the moves set the first shown row through timeline_core view's `bin_thumb_top` (the thumb's own
// geometry inverted, clamped by SR939's `bin_clamp`) and the release lays nothing; on a row the moves show a range bar
// (view's `paint_bin_range`) and a release at least `view::BIN_RANGE_MIN` px away lays the source range `view::bin_range`
// through [`Face::bin_lay`], the ONE lay road the click also takes (an unused reel by its media's kinds, else SR852's
// `insert <reel> <in> <out>` through `Face::verb`: ONE commit, one undo step). A shorter drag is the click (the whole reel).
// No grab paints nothing; a Surface that sends only clicks keeps the click.

/// The bin press's drag: the thumb or a row's range (STRIAFACEBINB, LEDGER SR1310: declared in timeline_core::face).
pub use timeline_core::face::BinGrab;

impl Face {
    /// `px` with the range bar of a live row drag of at least `view::BIN_RANGE_MIN` px on a row the release would lay (a lost sequence row paints none, `Face::bin_lost_row`); unchanged otherwise.
    pub(super) fn bin_range_paint(&self, px: Vec<u8>) -> Vec<u8> {
        match self.bin() {
            Some(b) => match timeline_core::face::bin_bar(&self.state.timeline, b.canvas.0, self.core.bin.grab, &BinSrc(&self.sources)) { // STRIABINRANGEMINMOVE (SR10150): the bar's one rule; STRIAFACEBINB (LEDGER SR1310): the core's (face/bin.rs)
                Some((row, a, b2)) => view::paint_bin_range(&self.state.timeline, px, b.canvas, b.top, vo(self.order), row, (a, b2)), // STRIABINRANGECLAMPMOVE (SR10174): the span as `bin_bar` clamps it; STRIABINLOSTRANGEPAINT (SR10030): no bar on a lost sequence row
                _ => px,
            },
            None => px,
        }
    }
}

#[cfg(test)]
mod striabinthree_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The fixture (A, B on V1 / A1) plus reel C (synth media: video and audio) on no track, the bin on Surface 2.
    fn with_unused() -> (Face, SourceId) {
        let (mut tl, mut src) = synth_fixture();
        let c = tl.add_source("C", 50);
        src.add(c, synth_source(2000, 50, 25)).expect("synthetic source opens");
        (Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2), c)
    }

    /// On a one-row bin a press on the thumb and a move down scroll the rows through `bin_thumb_top`; the release lays
    /// nothing; a press in the column of a bin whose rows fit is a row's press.
    #[test]
    fn striabinthree_thumb_drag_scrolls_and_lays_nothing() {
        let (mut f, _) = with_unused();
        assert!(f.on(&SMessage::BrowserResize(320, view::BIN_ROW_H, 2)));
        let tl0 = f.state.timeline.clone();
        let h = view::BIN_ROW_H;
        let (y0, _) = view::bin_thumb(&f.state.timeline, h, 0).unwrap();
        f.on(&button(true, (319.0, y0 as f64 + 1.0)));
        assert_eq!(f.bin().unwrap().top, 0, "a press on the thumb itself does not move it");
        assert!(f.on(&mv((319.0, y0 as f64 + 1.0 + 12.0))));
        let want = view::bin_thumb_top(&f.state.timeline, h, y0 as f64 + 12.0);
        assert_eq!(f.bin().unwrap().top, want);
        assert!(want > 0);
        assert!(f.on(&button(false, (319.0, y0 as f64 + 13.0))));
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0), "the thumb lays nothing");
        assert!(!f.on(&mv((319.0, 2.0))), "no grab after the release");
        assert_eq!(f.bin().unwrap().top, want);
    }

    /// A drag along row B from the strip's start to its middle lays `insert B 0 25` at the playhead on V1: one undo step;
    /// the range bar paints only while the drag shows.
    #[test]
    fn striabinthree_row_drag_lays_the_range() {
        let (mut f, _) = with_unused();
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        let y = view::bin_point(1).1;
        let rest = f.paint_role(Role::Bin);
        f.on(&button(true, (20.0, y)));
        assert_eq!(f.paint_role(Role::Bin), rest, "a press alone paints nothing");
        assert!(f.on(&mv((168.0, y))));
        let (w, h) = f.bin().unwrap().canvas;
        assert_eq!(f.paint_role(Role::Bin), view::paint_bin_range(&f.state.timeline, rest.clone(), (w, h), 0, Order::Rgba, 1, (20, 168)));
        assert_eq!(view::bin_range(&f.state.timeline, w, 1, 20.0, 168.0), Some((0, 25)));
        assert!(f.on(&button(false, (168.0, y))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 25, 15), Mode::Insert).unwrap());
        assert_eq!(f.state.undo_depth(), 1);
        assert_eq!(f.core.bin.grab, None);
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// A drag shorter than `BIN_RANGE_MIN` is the click: the whole reel.
    #[test]
    fn striabinthree_short_drag_is_the_click() {
        let (mut f, _) = with_unused();
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        let y = view::bin_point(1).1;
        f.on(&button(true, (40.0, y)));
        f.on(&mv((42.0, y)));
        assert!(f.on(&button(false, (42.0, y))));
        assert_eq!(f.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap());
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// A range drag on the unused AV reel C lays that range on V1 and A1 in ONE commit.
    #[test]
    fn striabinthree_unused_reel_range_lays_video_and_audio() {
        let (mut f, c) = with_unused();
        let tl0 = f.state.timeline.clone();
        f.state.deselect();
        f.state.seek(15);
        let y = view::bin_point(2).1;
        f.on(&button(true, (168.0, y)));
        f.on(&mv((316.0, y)));
        assert!(f.on(&button(false, (316.0, y))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let laid = Clip::new(c, 25, 50, 15);
        assert_eq!(f.state.timeline, tl0.place(0, laid, Mode::Insert).unwrap().place(1, laid, Mode::Insert).unwrap().link_laid(&[0, 1], laid)); // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
        assert_eq!(f.state.undo_depth(), 1);
    }
}
// ---- STRIANORMALIZETHREE (LEDGER SR9035): normalize at the mix's rate, its scan off the face's thread (named tail block) ----
// The peak is measured at the rate the mix plays the source (nle.rs `peak_mix`: the project rate `with_audio` sets, so an
// overshoot the mix's resample builds is seen), through SR963's one peak body. An unserved face (the tests, the stria-view
// witness) scans synchronously; `serve` sets `scan.thread`, and the scan runs on its own thread over an `Arc` clone of the
// sources (no lock held across the decode), `normalize_tick` on the clock joins it and sets the gain only if the
// selection still stands (same track, index and clip). Every line rides the parent's road, `last_error`.

/// STRIANORMALIZETHREE (SR9035): the line while a served face's scan runs (`normalize: measuring`).
pub const NORMALIZE_SCANNING: &str = "measuring";

/// STRIANORMALIZETHREE (SR9035): the face's normalize scan: `thread` false (the default) measures on the caller's thread.
#[derive(Default)]
pub struct NormalizeScan {
    pub thread: bool,
    pub(super) job: Option<NormalizeJob>, pub(super) seen: Option<(&'static str, Vec<String>)>, // STRIASTALEWITNESS (SR9209): the last joined scan's kind and its stale reels (file tail)
}

/// STRIANORMALIZETHREE (SR9035): one running scan: the clip it measures (re-checked at the join) and its target.
pub(super) struct NormalizeJob {
    pub(super) track: usize,
    pub(super) index: usize,
    pub(super) clip: Clip,
    pub(super) target: i32,
    pub(super) os: u32, pub(super) lufs: Option<LufsRun>, pub(super) sgen: u64, // STRIANORMALIZESTALE (SR9168): the sources generation at the scan's clone (file tail); STRIANORMALIZELUFSMORE (SR9086): the clip measure's watches and the selection it measures (file tail)
    pub(super) handle: std::thread::JoinHandle<Result<Option<NormalizeRead>, String>>, // STRIANORMALIZELUFS (SR9054): a peak or a loudness reading (file tail)
}

impl Face {
    /// The peak of the selected clip `c` (track `track`) over source time `ns` at the mix's rate: `Ok(Some)` measured
    /// here, `Ok(None)` a scan started on its own thread (served face), `Err` a refusal by name (`busy`, `no audio`, the decode error).
    pub(super) fn normalize_peak(&mut self, track: usize, c: Clip, ns: std::ops::Range<i64>, target: i32, os: u32) -> Result<Option<f32>, String> {
        if !self.scan.thread { let _ = self.scan_see("normalize", self.sources_gen, &[]); // STRIAWITNESSWAIT (SR9222): a synchronous measure reads at the current generation: a fresh verdict (file tail)
            return crate::nle::peak_mix(&self.sources, c.src, ns, os).map_err(|e| e.to_string())?.ok_or_else(|| "no audio".to_string()).map(Some);
        }
        if self.scan.job.is_some() {
            return Err("busy".to_string());
        }
        let index = self.state.selection.map_or(0, |(_, i)| i);
        let sources = self.sources.clone(); let run = LufsRun::new(&[((track, index), c)], true); let (w, span) = (run.watches[0].clone(), (c.end() - c.at).max(0) as u64); // STRIANORMALIZEPEAKCANCEL (SR9120): the peak scan is a watched run (file tail)
        let handle = std::thread::spawn(move || crate::nle::peak_mix_watched(&sources, c.src, ns, os, Some((&w, span))).map(|p| p.map(NormalizeRead::Peak)).map_err(|e| e.to_string())); // STRIANORMALIZEPEAKCANCEL (SR9120): watched (file tail); STRIANORMALIZELUFS (SR9054): the peak as a NormalizeRead (file tail)
        self.scan.job = Some(NormalizeJob { track, index, clip: c, target, os, lufs: Some(run), handle, sgen: self.sources_gen }); // STRIANORMALIZEPEAKCANCEL (SR9120): the run rides the job, Esc and the progress line reach it (file tail)
        Ok(None)
    }
    /// The gain from a measured `peak` set through SR838's one road, and its line (SR878's rule, moved here).
    pub(super) fn normalize_finish(&mut self, peak: f32, target: i32, os: u32) -> Result<String, String> {
        let cdb = normalize_gain_cdb(peak, target).ok_or_else(|| "silent clip".to_string())?;
        self.state.set_selected_gain(cdb).map_err(|e| e.to_string())?;
        let peak_cdb = (2000.0 * (peak as f64).log10()).round() as i32;
        Ok(format!("{} {} -> gain {}", if os > 1 { "true peak" } else { "peak" }, db_words(peak_cdb), db_words(cdb)))
    }
    /// True while a scan's result has not been reported (the bus face's clock runs).
    pub fn normalizing(&self) -> bool {
        self.scan.job.is_some()
    }
    /// One clock tick for the scan: a finished scan is joined and its gain set if the selection still stands (else
    /// `the selection moved`, the timeline unmoved); the line goes to the message row. True when that happened (repaint).
    pub fn normalize_tick(&mut self) -> bool {
        if !self.scan.job.as_ref().is_some_and(|j| j.handle.is_finished()) {
            return false;
        }
        let Some(j) = self.scan.job.take() else { return false }; let stale = self.scan_see("normalize", j.sgen, &j.reads()); // STRIANORMALIZESTALE (SR9168): a scan cloned before a reload of a reel it read says so (file tail)
        let got = j.handle.join().unwrap_or_else(|_| Err("scan failed".to_string()));
        let stands = self.state.selection == Some((j.track, j.index)) && self.state.selected() == Some(j.clip);
        let r = match got {
            _ if j.lufs.as_ref().is_some_and(LufsRun::cancelled) => Err("cancelled".to_string()), Err(e) => Err(e), // STRIANORMALIZELUFSMORE (SR9086): the job's own flag names the cancel, the timeline unmoved (file tail)
            Ok(None) => Err("no audio".to_string()),
            Ok(Some(_)) if !stands => Err("the selection moved".to_string()),
            Ok(Some(NormalizeRead::Peak(peak))) => self.normalize_finish(peak, j.target, j.os), Ok(Some(NormalizeRead::Lufs(l))) => { let r = self.normalize_lufs_finish(l, j.target); return self.normalize_lufs_say(r) | self.stale_say(&stale); } Ok(Some(NormalizeRead::LufsMany(rs))) => { let r = self.normalize_lufs_many_finish(j.lufs.as_ref(), rs, j.target); return self.normalize_lufs_say(r) | self.stale_say(&stale); } Ok(Some(NormalizeRead::PeakMany(ps))) => self.normalize_peak_many_finish(j.lufs.as_ref(), ps, j.target, j.os), // STRIANORMALIZELUFSMORE (SR9086): a selection's readings set every gain in one commit (file tail); STRIANORMALIZELUFS (SR9054): a loudness reading sets the gain through its own finish (file tail)
        };
        self.normalize_lufs_say(r); // STRIAFACENOTEJOBS (SR10033): a success on the note, a refusal or cancel on last_error (SR9054's one writer)
        self.stale_say(&stale); true // STRIANORMALIZESTALE (SR9168): the clause after the outcome (file tail)
    }
}

// ---- STRIAEXPORTQUEUETHREE (LEDGER SR9042): GTK's Shift+Escape keys export-skip (named tail block) ----
// GTK names Shift+Esc `Shift+Escape` (a BrowserKey, no BrowserText); one KEYS row keys SR914's `export-skip` word through
// `Face::key` -> `Face::verb` -> `export_queue_verb`, so the queue is kept and the next request starts. Esc stays cancel-all
// (`cancel_export`); AppKit drops Escape, `E` is its key. The help row (`help_rows`) reads `E / Shift+Escape`. No new fn.
