// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 3502-4590,
//! the blocks STRIAEXPORTPRESETS to STRIAFACEGOLDENS, moved whole.

use super::*;

// ---- STRIAEXPORTPRESETS (LEDGER SR871): the export verb's `--preset <name>` through the one preset table (named tail block) ----
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); its rule is a row there.

// ---- STRIAAUDIOSCRUB (LEDGER SR865): a ruler scrub step plays one frame through the play road (named tail block) ----

/// STRIAAUDIOSCRUB (SR865): a live Scrub drag is shown at the face's own state (its finish edits nothing), so the paint may
/// take the scrub step's played still instead of rendering `preview` a second time.
pub(super) fn scrubbing(drag: &Option<Drag>) -> bool {
    drag.as_ref().is_some_and(|d| d.kind == DragKind::Scrub)
}

impl Face {
    /// STRIAAUDIOSCRUB (SR865): one scrub step rides the play road for ONE tick: when not playing, with a device, the playhead
    /// moved off `prev`, lies before the end and is not the tick the road last showed, the device is released and
    /// [`Face::play_tick`] renders `playhead..playhead + 1` through `PlaySink` (the still the step's paint takes, the meters,
    /// one frame of sound), with `next` cleared so the meters restart and the ring is flushed (at most one frame queued: the
    /// sound never lags the pointer). `rate` and `play.live` are overridden for that one call and restored. The device stays
    /// released afterwards (an empty ring idles silent) until the next transport change's `sync_audio`.
    pub(super) fn scrub_burst(&mut self, prev: i64) {
        let ph = self.state.playhead;
        if self.playing || ph == prev || self.play.out.is_none() || self.play.shown == Some(ph) || ph >= self.state.timeline.end() || !self.scrub_gate(ph) { // STRIAAUDIOSCRUBNEXT (SR988): the gate records a refused tick; STRIAAUDIOSCRUBMORE (SR947): and the last snippet mostly played (file tail)
            return;
        }
        if let Some(o) = self.play.out.as_mut() {
            o.set_paused(false);
        }
        let (rate, live) = (self.rate, self.play.live);
        (self.rate, self.play.live, self.play.shown, self.play.next) = (1, true, None, None);
        self.scrub_tick(ph); // STRIAAUDIOSCRUBMORE (SR947): the one play_tick, the gate recorded (file tail)
        (self.rate, self.play.live) = (rate, live);
    }
}

#[cfg(test)]
mod audioscrub_tests {
    use super::playaudio_tests::{Ev, face, pushes, still_at};
    use super::*;
    use crate::nle::synth_sample;

    fn btn(down: bool, x: f64, y: f64) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 }
    }

    /// STRIAAUDIOSCRUB M3: a ruler press and each tick-changing move is ONE render through the play road: one push of rate /
    /// fps stereo frames of the tick's own mix, the meters as `MixMeters::feed` of that tick, the still the step's paint takes
    /// (no `preview` render); a move inside the tick and the release render nothing; the transport stays stopped.
    #[test]
    fn striaaudioscrub_step_is_one_render() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        assert!(f.on(&btn(true, 44.0, 70.0)));
        assert_eq!((f.dragging().map(|d| d.kind), f.state.playhead), (Some(DragKind::Scrub), 5));
        assert_eq!(f.played().renders, 1);
        let ev = log.lock().unwrap().clone();
        assert_eq!(ev.len(), 3, "{ev:?}");
        assert_eq!((&ev[0], &ev[1]), (&Ev::Paused(false), &Ev::Flush));
        let p = pushes(&log);
        assert_eq!(p[0].len(), 2 * 1920);
        for (i, fr) in p[0].chunks_exact(2).enumerate() {
            assert_eq!(fr[0], fr[1]);
            assert_eq!(fr[0], synth_sample(0, 18 * 1920 + i as u64) as f32 / 32768.0, "frame {i}");
        }
        let (tl, src) = synth_fixture();
        let mut m = MixMeters::default();
        m.feed(&tl, 5..6, &src).unwrap();
        assert_eq!(f.meters().levels(), m.levels());
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "the paint took the scrub step's still");
        assert_eq!(f.still().cloned(), still_at(5));
        assert!(f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0)));
        assert_eq!((f.state.playhead, f.played().renders), (15, 2));
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "a moved Scrub drag's paint takes the still too");
        assert_eq!(f.still().cloned(), still_at(15));
        f.on(&SMessage::BrowserMouseMove(126.0, 70.0, 0));
        assert_eq!((f.state.playhead, f.played().renders, pushes(&log).len()), (15, 2, 2), "the same tick plays nothing");
        f.on(&btn(false, 126.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders, f.played().pushed), (15, 2, 3840));
        assert!(!f.playing && !f.played().live);
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// STRIAAUDIOSCRUB M3: no burst without a device (the paint is `preview`'s, as before), while playing (the play road
    /// already sounds), at the timeline's end, or on the tick already shown.
    #[test]
    fn striaaudioscrub_refusals() {
        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        mute.on(&btn(true, 44.0, 70.0));
        assert_eq!((mute.state.playhead, mute.played().renders), (5, 0));
        let _ = mute.frames();
        assert_eq!(mute.still().cloned(), still_at(5));

        let (mut f, _) = face();
        f.verb("play");
        f.tick();
        f.on(&btn(true, 44.0, 70.0));
        f.on(&btn(false, 44.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders), (5, 1), "a scrub while playing adds no render");

        let (mut f, _) = face();
        let end = f.state.timeline.end();
        f.state.seek(3);
        f.scrub_burst(0);
        assert_eq!(f.played().renders, 1);
        f.scrub_burst(0);
        assert_eq!(f.played().renders, 1, "the tick already shown");
        f.scrub_burst(3);
        assert_eq!(f.played().renders, 1, "the playhead did not move");
        f.state.seek(end);
        f.scrub_burst(3);
        assert_eq!((f.state.playhead, f.played().renders), (end, 1), "nothing past the end");
    }

    /// STRIAAUDIOSCRUB M3: play after a scrub to 7 steps past the tick it sounded (the resumed-run rule) and continues the
    /// ring: no flush between the burst and the first played tick.
    #[test]
    fn striaaudioscrub_play_after_scrub() {
        let (mut f, log) = face();
        f.on(&btn(true, 60.0, 70.0));
        f.on(&btn(false, 60.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders), (7, 1));
        log.lock().unwrap().clear();
        f.verb("play");
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.played().renders), (8, 2));
        let ev = log.lock().unwrap().clone();
        assert!(!ev.contains(&Ev::Flush), "{ev:?}");
        assert_eq!(pushes(&log).len(), 1);
    }
}

// ---- STRIASLIPVIEW (LEDGER SR858): the slip drag previews the clip's new first and last frame (named tail block) ----

/// STRIASLIPVIEW (SR858): the least wall time between two renders of the slip pair; the window is the larger of this and
/// the last pair's own render time, so the pair takes at most half the face thread however fast the pointer moves.
pub const SLIP_VIEW_MS: u64 = 100;

/// STRIASLIPVIEW (SR858): the cached pair of a live Slip drag: keyed by the shown clip `(track, idx, clip)`, when its
/// render ended and how long it took, and `due` when a paint inside the throttle window kept a stale pair.
pub(super) struct SlipView {
    key: (usize, usize, Clip),
    pub(super) still: Option<Still>,
    pub(super) lost: bool, // SR10969: one of its cells stands for a lost picture
    ended: std::time::Instant,
    took: Duration,
    due: bool,
    pub(super) tcs: Vec<Option<String>>, // STRIASLIPVIEWTHREE (SR9036): each cell's source timecode, a FIELD cell None (file tail)
}

impl SlipView {
    /// The throttle window has passed since the pair was rendered.
    fn open(&self) -> bool {
        std::time::Instant::now() >= self.ended + self.took.max(Duration::from_millis(SLIP_VIEW_MS))
    }
}

impl Face {
    /// STRIASLIPVIEW (SR858): before a paint of `role`: for a `DragKind::Slip` drag whose shown state (`Drag::shown`) is
    /// valid on a video track, the slipped clip's first (`at`) and last (`end - 1`) frame through THE frame road
    /// ([`preview`], twice, over the one-clip timeline [`slip_clip_timeline`]), side by side ([`slip_split`]). A paint with
    /// the shown clip unchanged renders nothing; inside the throttle window the last pair stays and `due` is set (the
    /// serve clock repaints at [`Face::slip_tick`]). Any other drag or none clears it; the tracks Surface leaves it.
    pub(super) fn slip_refresh(&mut self, role: Role, shown: Option<&EditorState>) {
        if role == Role::Tracks {
            return;
        }
        self.slipmore_hold_check(); let cur = match (self.core.drag, shown) { // STRIASLIPVIEWMORE (SR946): a stale word hold goes first (file tail)
            (Some(d), Some(s)) if d.kind == DragKind::Slip => s.timeline.tracks.get(d.track).filter(|t| t.kind == Kind::Video).and_then(|t| t.clips.get(d.idx)).map(|c| ((d.track, d.idx, *c), &s.timeline)),
            _ => slipmore_target(self.core.drag, shown, self.slip_hold.as_ref(), &self.state), // STRIASLIPVIEWMORE (SR946): a Slide drag, or a word slip / slide's hold (file tail)
        };
        let Some((key, tl)) = cur else {
            self.slip_view = None;
            return;
        };
        if let Some(v) = self.slip_view.as_mut() {
            if v.key == key {
                v.due = false;
                return;
            }
            if !v.open() {
                v.due = true;
                return;
            }
        }
        let t0 = std::time::Instant::now();
        let Some(cells) = slip_cells(tl, key.0, key.1, slipmore_slide(self.core.drag, self.slip_hold.as_ref())).map(|c| slipthree_cells(tl, key.0, key.1, slipmore_slide(self.core.drag, self.slip_hold.as_ref()), c)) else { // STRIASLIPVIEWMORE (SR946): a slip's two ticks or a slide's two neighbour edges (file tail); STRIASLIPVIEWTHREE (SR9036): a slide's four cells (file tail)
            self.slip_view = None;
            return;
        };
        let mut lost = false;
        let mut pair: Vec<Option<Still>> = vec![None; cells.len()]; // STRIASLIPVIEWTHREE (SR9036): two cells or a slide's four
        for (i, (one, t)) in cells.iter().enumerate().filter_map(|(i, c)| c.as_ref().map(|(one, t)| (i, (one, *t)))) { // STRIASLIPVIEWTHREE (SR9036): borrowed, the timecodes read the cells after; STRIASLIPVIEWMORE (SR946): a missing side stays FIELD
            pair[i] = match preview_told(&one, &self.sources, t, true) {
                Ok((s, l)) => {
                    lost |= l;
                    s
                }
                Err(e) => {
                    self.notes.error = Some(format!("preview: {e}"));
                    None
                }
            };
        }
        let still = slipthree_split(&pair); // STRIASLIPVIEWTHREE (SR9036): SR858's split, twice nested for four cells (file tail)
        let ended = std::time::Instant::now();
        self.slip_view = Some(SlipView { key, still, lost, ended, took: ended - t0, due: false, tcs: slipthree_tcs(&cells) }); // STRIASLIPVIEWTHREE (SR9036): the cells' source timecodes (file tail)
    }
    /// STRIASLIPVIEW (SR858): the pair the preview shows during a Slip drag (left the new first frame, right the new last).
    pub fn slip_view(&self) -> Option<&Still> {
        self.slip_view.as_ref().and_then(|v| v.still.as_ref())
    }
    /// STRIASLIPVIEW (SR858): a paint inside the throttle window kept a stale pair (the serve clock runs while true).
    pub fn slip_due(&self) -> bool {
        self.slip_view.as_ref().is_some_and(|v| v.due)
    }
    /// STRIASLIPVIEW (SR858): the serve clock's question: a stale pair whose window has passed (true: repaint).
    pub fn slip_tick(&self) -> bool {
        self.slip_view.as_ref().is_some_and(|v| v.due && v.open())
    }
}

/// STRIASLIPVIEW (SR858): `tl` cut to the clip `idx` of track `track` alone (its transitions and the audio crossfades
/// dropped): the clip's own pixels at its own ticks, whatever lies above or beside it.
pub(super) fn slip_clip_timeline(tl: &Timeline, track: usize, idx: usize) -> Option<(Timeline, Clip)> {
    let mut one = tl.clone();
    let mut tr = std::mem::take(&mut one.tracks).into_iter().nth(track)?;
    let c = *tr.clips.get(idx)?;
    tr.clips = vec![c];
    tr.transitions.clear();
    one.tracks = vec![tr];
    one.audio_xfades.clear();
    Some((one, c))
}

/// STRIASLIPVIEW (SR858): two frames side by side in one RGBA still, each cell the first present frame's size (FIELD
/// filled): `a` letterboxed into the left cell and `b` into the right through `Canvas::blit_fit` (the one scaler). A
/// missing side leaves its cell FIELD; both missing: `None`.
pub fn slip_split(a: Option<&Still>, b: Option<&Still>) -> Option<Still> {
    let first = a.or(b)?;
    let (w, h) = (first.width, first.height);
    if w == 0 || h == 0 {
        return None;
    }
    let mut c = Canvas::new(w * 2, h, Order::Rgba);
    c.rect(0, 0, (w * 2) as i64, h as i64, FIELD);
    if let Some(a) = a {
        c.blit_fit(a, 0, 0, w, h);
    }
    if let Some(b) = b {
        c.blit_fit(b, w, 0, w, h);
    }
    Some(Still { width: w * 2, height: h, rgba: c.px })
}

#[cfg(test)]
mod striaslipview_tests {
    use super::*;

    /// Rule: a repaint with the slip delta unchanged renders nothing (a planted pair survives it); a Move drag clears it.
    #[test]
    fn striaslipview_same_delta_keeps_the_cache() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.select_at(0, 12).unwrap();
        let (x, y) = face.layout().point(0, 15);
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: bandy::MOD_CONTROL, surface: 0 });
        face.on(&SMessage::BrowserMouseMove(x + 40.0, y, 0));
        face.paint();
        assert!(face.slip_view().is_some());
        let planted = Still { width: 2, height: 1, rgba: vec![7; 8] };
        face.slip_view.as_mut().unwrap().still = Some(planted.clone());
        face.paint();
        assert_eq!(face.slip_view(), Some(&planted), "same shown clip: no second render");
        face.on(&SMessage::BrowserKey("Escape".into()));
        face.paint();
        assert!(face.slip_view.is_none(), "no drag: cleared");
    }
}

// ---- STRIATRACKADDREMOVE (LEDGER SR856): `track-` names on the message line what it removed (named tail block) ----
// The `track+` / `track-` words are timeline_core's (`EditorState::verb`). A removal takes the track's clips with it, so a
// wrong press must be visible: after a `track-` the face's `note` (read by `message_text` after `last_error`) says
// `track-: removed <ch> (<n> clips)`, the channel word and clip count read before the one commit; a refusal reads
// `<word>: <EditError>` as every verb's does.
impl Face {
    /// A `track-` word through THE dispatch, its removal named on the message line; `None` for any other word.
    pub(super) fn track_remove_verb(&mut self, v: &str) -> Option<bool> {
        let v = &self.headed(v); let target = self.state.track_minus_target(v)?; // STRIATRACKSTHREE (SR9038): bare `track-` names the header's track (file tail)
        let tl = &self.state.timeline;
        let named = target.ok().and_then(|t| tl.track_removed_note(t)); // STRIAKTRACKADD (SR9007): the note's one text, timeline_core's (lib.rs tail)
        match (self.state.verb(v)?, named) {
            (Ok(()), Some(note)) => self.notes.set(Some(note)),
            (Ok(()), None) => {}
            (Err(e), _) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIALOUDNESSREADOUT (LEDGER SR866): the `loudness` word — the export range's integrated loudness on the message line, off the face's thread (named tail block) ----

/// STRIALOUDNESSREADOUT (SR866): a running measure, the export door's shape: a thread over clones of the timeline and
/// the shared sources (no lock), joined on the face clock ([`Face::loudness_tick`]).
pub(super) struct LoudnessJob {
    handle: Option<std::thread::JoinHandle<Result<Option<crate::nle::LoudnessReading>, RenderError>>>, // STRIALOUDNESSNEXT (SR995): all three readings (file tail)
    /// The marked range measured (`None`: the whole timeline), named in the line.
    range: Option<std::ops::Range<i64>>, pub(super) watch: crate::nle::LoudnessWatch, pub(super) total: u64, pub(super) shown: String, pub(super) sgen: u64, pub(super) used: Option<Vec<timeline_core::SourceId>>, // STRIANORMALIZESTALE (SR9168): the sources generation at the clone and the sources the range's audio reads (file tail); STRIALOUDNESSCANCEL (SR903): the stop flag and ticks done, the range's ticks, the progress line last put up (file tail)
}

impl Face {
    /// The `loudness` word: measure the export's range ([`Face::export_range`], else the whole timeline) through
    /// `crate::nle::loudness` on its own thread. A second word cancels a running one (SR903); a range past the end is
    /// [`Face::range_check`]'s refusal. View-only: no undo step, the document untouched. `None` for any other word.
    pub(super) fn loudness_verb(&mut self, v: &str) -> Option<bool> {
        if v != "loudness" {
            return None;
        }
        if self.loudness.is_some() {
            self.cancel_loudness();
            return Some(true);
        }
        let range = self.export_range();
        if let Err(e) = self.range_check(&range) {
            self.notes.error = Some(format!("loudness: {e}"));
            return Some(true);
        }
        let span = range.clone().unwrap_or(0..self.state.timeline.end());
        let (tl, sources) = (self.state.timeline.clone(), Arc::clone(&self.sources)); let (watch, total) = (crate::nle::LoudnessWatch::new(&span), (span.end - span.start).max(0) as u64); let w = watch.clone(); let used = audio_sources(&tl, &span, &*sources); // STRIANORMALIZESTALE (SR9168): the reels the measure reads, taken at the clone (file tail); STRIALOUDNESSCANCEL (SR903)
        match std::thread::Builder::new().name("nle-loudness".into()).spawn(move || crate::nle::loudness_reading(&tl, span, &sources, Some(w))) { // STRIALOUDNESSNEXT (SR995): the measure with its range and true peak (file tail)
            Ok(h) => self.loudness = Some(LoudnessJob { handle: Some(h), range, watch, total, shown: String::new(), sgen: self.sources_gen, used }), // STRIANORMALIZESTALE (SR9168): the generation at the clone (file tail)
            Err(e) => self.notes.error = Some(format!("loudness: {e}")),
        }
        Some(true)
    }
    /// True while a measure's result has not been reported.
    pub fn loudness_pending(&self) -> bool {
        self.loudness.is_some()
    }
    /// One clock tick for the measure: a finished one's line goes to the message line; true when that happened.
    pub fn loudness_tick(&mut self) -> bool {
        if !self.loudness.as_ref().is_some_and(|j| j.handle.as_ref().is_some_and(|h| h.is_finished())) {
            return self.loudness_progress(); // STRIALOUDNESSCANCEL (SR903): the running count on the message line (file tail)
        }
        self.finish_loudness();
        true
    }
    /// Block until the running measure ends and report it as [`Face::loudness_tick`] would; false when none runs.
    pub fn wait_loudness(&mut self) -> bool {
        if self.loudness.is_none() {
            return false;
        }
        self.finish_loudness();
        true
    }
    fn finish_loudness(&mut self) {
        let Some(mut j) = self.loudness.take() else { return };
        let joined = j.handle.take().map(|h| h.join()); // STRIAFACENOTEJOBS (SR10033): the join taken first so its outcome is known
        let ok = matches!(&joined, Some(Ok(Ok(_)))) && !j.watch.cancel.load(Relaxed); // STRIAFACENOTEJOBS (SR10033): a reading (Ok), not cancelled
        self.notes.error = Some(match joined { // STRIAFACENOTEJOBS (SR10033)
            Some(Ok(_)) if j.watch.cancel.load(Relaxed) => "loudness: cancelled".to_string(), Some(Ok(r)) => loudness_reading_line(&r, &j.range), // STRIALOUDNESSNEXT (SR995): the range and true peak after the LUFS (file tail); STRIALOUDNESSCANCEL (SR903): the job's own flag names the cancel, as the export's
            _ => "loudness: the measure thread panicked".to_string(),
        }); let c = self.loudness_stale(&j); self.stale_say(&c); // STRIANORMALIZESTALE (SR9168): a measure cloned before a reload of a reel it read says so (file tail)
        self.job_say(ok); // STRIAFACENOTEJOBS (SR10033): a reading and its clause move to the face note (file tail)
    }
}

/// STRIALOUDNESSREADOUT (SR866): the measure's message line: `loudness: <x.x> LUFS integrated[ ticks a..b]`, the floor
/// naming the gate, `loudness: no audio in the range`, or the render's refusal.
pub fn loudness_line(r: &Result<Option<f64>, RenderError>, range: &Option<std::ops::Range<i64>>) -> String {
    use gneiss_pal::dsp::audio::meter::LUFS_FLOOR;
    match r {
        Ok(Some(l)) if *l <= LUFS_FLOOR => format!("loudness: {LUFS_FLOOR:.1} LUFS integrated{} (nothing above the {LUFS_FLOOR:.0} LUFS gate)", ticks_note(range)),
        Ok(Some(l)) => format!("loudness: {l:.1} LUFS integrated{}", ticks_note(range)),
        Ok(None) => "loudness: no audio in the range".to_string(),
        Err(e) => format!("loudness: {e}"),
    }
}

// ---- STRIAMETERSCLIPHOLD (LEDGER SR862): the meters' 2 s peak hold and the clip latch (named tail block) ----

pub use timeline_core::view::{METER_CLIP, METER_CLIP_DB, METER_CLIP_H, METER_HOLD_S, MeterHold, meter_rect}; // STRIAKMETER (SR9058): the hold, the clip latch and the one meter layout live in timeline_core::view, both faces call them (file tail)

/// The clip caps over a painted canvas: [`METER_CLIP`] across the top [`METER_CLIP_H`] px of each latched meter's rect,
/// playing or stopped. No latch paints nothing.
pub(super) fn paint_meter_clips(px: Vec<u8>, l: Layout, order: PixelOrder, clipped: &[Option<usize>]) -> Vec<u8> {
    view::paint_meter_clips(px, l, vo(order), clipped) // STRIAKMETER (SR9058): the one clip cap paint, timeline_core::view (file tail)
}

impl Face {
    /// One face-clock tick of the meter hold: `METER_HOLD_S * fps` ticks, the readings taken only while playing.
    pub(super) fn meter_hold_tick(&mut self) {
        let ticks = view::meter_hold_ticks(self.state.timeline.fps()); // STRIAKMETER (SR9058): the one hold length, both faces (file tail)
        let levels = self.playing.then(|| self.meters.levels());
        self.meter_hold.step(levels.as_deref(), ticks);
    }
    /// A peak hold still stands: `serve`'s clock keeps ticking until it expires.
    pub fn meter_hold_pending(&self) -> bool {
        self.meter_hold.pending()
    }
    /// The meters latched at the rail (`None` the master).
    pub fn meter_clipped(&self) -> &[Option<usize>] {
        self.meter_hold.clipped()
    }
    /// The latched meter whose bar holds `(x, y)`.
    pub(super) fn meter_clip_at(&self, x: f64, y: f64) -> Option<Option<usize>> {
        let l = self.layout();
        self.meter_hold.clipped().iter().copied().find(|&k| {
            meter_rect(l, k).is_some_and(|(x0, y0, x1, y1)| x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64)
        })
    }
}

#[cfg(test)]
mod striameterscliphold_tests {
    use super::*;
    use gneiss_pal::dsp::audio::meter::dbfs;

    fn lv(track: Option<usize>, peak_db: f64) -> MeterLevel {
        MeterLevel { track, peak_db, rms_db: -40.0 }
    }

    /// M3: a -6 dB peak stands for `2 * fps - 1` ticks over a -20 dB reading and drops at the next; an equal reading does
    /// not re-arm it; a stopped face's ticks age it out.
    #[test]
    fn striameterscliphold_hold_keeps_the_peak_two_seconds() {
        let n = METER_HOLD_S * 25;
        let mut h = MeterHold::default();
        h.step(Some(&[lv(Some(1), -6.0)]), n);
        for k in 1..n {
            h.step(Some(&[lv(Some(1), -20.0)]), n);
            assert_eq!(h.shown(vec![lv(Some(1), -20.0)])[0].peak_db, -6.0, "tick {k}: held");
        }
        h.step(Some(&[lv(Some(1), -20.0)]), n);
        assert_eq!(h.shown(vec![lv(Some(1), -20.0)])[0].peak_db, -20.0, "tick {n}: the hold expired");
        let mut p = MeterHold::default();
        p.step(Some(&[lv(None, -6.0)]), n);
        for _ in 0..10 {
            p.step(Some(&[lv(None, -6.0)]), n);
        }
        assert_eq!(p.held[0].2, n - 10, "an equal reading does not re-arm");
        for _ in 0..n {
            p.step(None, n);
        }
        assert!(!p.pending() && p.clipped().is_empty());
    }

    /// M3: no hold state is the identity: the readings and the painted pixels are unchanged, so the
    /// `nle4c_meter_strip_golden` paint (GOLDEN_METERS) is the same bytes through the new road.
    #[test]
    fn striameterscliphold_no_hold_is_identity() {
        let mut st = EditorState::new(synth_fixture().0);
        st.seek(15);
        let l = Layout::of(320, 160, &st);
        let base = paint(&st, 320, 160, PixelOrder::Rgba, None, None);
        let levels = vec![lv(Some(1), -6.0), lv(None, 0.0)];
        let h = MeterHold::default();
        assert_eq!(h.shown(levels.clone()), levels);
        let bars = paint_meters(base, l, PixelOrder::Rgba, &h.shown(levels.clone()));
        assert_eq!(paint_meter_clips(bars.clone(), l, PixelOrder::Rgba, h.clipped()), bars);
    }

    /// M3: +24 dB drives track 1 and the master to the rail: both latch; the caps paint stopped; a click on the master's
    /// bar clears only it, a press + release on track 1's clears it with the playhead and selection unmoved; with no
    /// latch the strip takes the click as before (a seek by `Layout::hit`). The threshold sits between the rail and the
    /// code below it.
    #[test]
    fn striameterscliphold_clip_latches_and_click_clears() {
        assert!(dbfs(32767.0 / 32768.0) >= METER_CLIP_DB, "a full-scale sample latches");
        assert!(dbfs(32766.0 / 32768.0) < METER_CLIP_DB, "one LSB under does not");
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.verb("play");
        face.tick();
        face.tick();
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.meter_clipped(), &[Some(1), None]);
        face.verb("play");
        assert!(!face.playing);
        let l = face.layout();
        let row = l.row_y(1);
        let px = face.paint();
        let at = |x: usize, y: usize| px[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4].to_vec();
        assert_eq!(at(316, row as usize + 2), METER_CLIP.to_vec());
        assert_eq!(at(316, 1), METER_CLIP.to_vec());
        let (ph, sel) = (face.state.playhead, face.state.selection);
        assert!(face.on(&SMessage::BrowserClick(316.0, 30.0, 0)));
        assert_eq!(face.meter_clipped(), &[Some(1)]);
        let y = row as f64 + 10.0;
        assert!(!face.on(&SMessage::BrowserButton { down: true, x: 316.0, y, mods: 0, surface: 0 }));
        assert!(face.on(&SMessage::BrowserButton { down: false, x: 316.0, y, mods: 0, surface: 0 }));
        assert!(face.meter_clipped().is_empty());
        assert_eq!((face.state.playhead, face.state.selection), (ph, sel), "a latch click moves nothing");
        let px = face.paint();
        assert_ne!(px[((row as usize + 2) * 320 + 316) * 4..((row as usize + 2) * 320 + 316) * 4 + 4], METER_CLIP, "cleared");
        let t = match l.hit(&face.state.timeline, 316.0, y) {
            Hit::Clip(_, _, t) | Hit::Track(_, t) | Hit::Ruler(t) => t,
            Hit::None => panic!("the strip lies over a track row"),
        };
        assert!(face.on(&SMessage::BrowserButton { down: true, x: 316.0, y, mods: 0, surface: 0 }) | face.on(&SMessage::BrowserButton { down: false, x: 316.0, y, mods: 0, surface: 0 }));
        assert_eq!(face.state.playhead, t.min(face.state.timeline.end()), "no latch: the strip's click is the click it always was");
    }

    /// M3: a hold set by played ticks keeps the face clock asked for (`meter_hold_pending`); stopped, `2 * fps` ticks ask
    /// no repaint and age it out.
    #[test]
    fn striameterscliphold_idle_hold_expires() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(!face.meter_hold_pending());
        face.verb("play");
        face.tick();
        face.tick();
        assert!(face.meter_hold_pending());
        face.verb("play");
        let n = METER_HOLD_S * 25;
        assert!((0..n).all(|_| !face.tick()), "an idle hold asks no repaint");
        assert!(!face.meter_hold_pending());
    }
}

// ---- STRIAJKLTRANSPORT (LEDGER SR873): the forward shuttle heard at 2x / 4x through audio_core's WSOLA (named tail block) ----

/// STRIAJKLTRANSPORT (SR873): one stretch stage's ceiling: audio_core's `stretch::MAX_RATE` (4.0), the ceiling of the WSOLA
/// stretch the media Player's `set_rate` uses. A faster shuttle (8x) runs two stages ([`ShuttleStretch`], STRIAJKLMORE SR945).
pub(super) const SHUTTLE_HEARD: i64 = gneiss_pal::dsp::audio::stretch::MAX_RATE as i64;

impl Face {
    /// STRIAJKLTRANSPORT (SR873): a shuttle at 2x..=8x either way (STRIAJKLMORE SR945) with a device keeps ONE
    /// [`ShuttleStretch`] at |rate| (pitch kept; a rate change takes effect at its next hop); 1x, -1x and stop drop it, so the
    /// 1x path is unchanged.
    pub(super) fn shuttle_stretch(&mut self) {
        if self.playing && self.play.out.is_some() && (2..=SHUTTLE_MAX).contains(&self.rate.abs()) {
            let (hz, r) = (self.play.rate, self.rate.abs() as f64);
            self.play.stretch.get_or_insert_with(|| ShuttleStretch::new(hz)).set_rate(r);
        } else {
            self.play.stretch = None;
        }
    }
}

/// STRIAJKLTRANSPORT (SR873): a played tick's stereo on its way to the device: unchanged with no stretch (1x), else pushed
/// through the shuttle's [`ShuttleStretch`] and what it yields so far (a 2x tick's two frames of audio come out as about one).
pub(super) fn shuttle_pcm(w: Option<&mut ShuttleStretch>, stereo: Vec<f32>) -> Vec<f32> {
    let Some(w) = w else { return stereo };
    w.run(&stereo)
}

#[cfg(test)]
mod striajkltransport_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::SYNTH_RATE;
    use std::sync::{Arc, Mutex};

    /// The device's calls: (frames pushed, paused, flushes).
    #[derive(Default)]
    struct Dev {
        pushed: Vec<usize>,
        paused: Vec<bool>,
        flushes: usize,
    }
    struct Out(Arc<Mutex<Dev>>);
    impl AudioOut for Out {
        fn push(&mut self, stereo: &[f32]) -> usize {
            self.0.lock().unwrap().pushed.push(stereo.len() / 2);
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.0.lock().unwrap().pushed.iter().sum::<usize>() as u64
        }
        fn flush(&mut self) {
            self.0.lock().unwrap().flushes += 1;
        }
        fn set_paused(&mut self, p: bool) {
            self.0.lock().unwrap().paused.push(p);
        }
    }

    fn face() -> (Face, Arc<Mutex<Dev>>) {
        let (tl, src) = synth_fixture();
        let dev = Arc::new(Mutex::new(Dev::default()));
        (Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(Out(dev.clone())), SYNTH_RATE), dev)
    }

    fn key(f: &mut Face, k: &str) {
        assert!(f.on(&SMessage::BrowserText(k.into())));
    }

    /// STRIAJKLTRANSPORT M3: L doubles 1, 2, 4, 8 and holds at 8; J mirrors it; L while reversing and J while going forward
    /// start over at 1x; K stops at rate 1; a 4x tick steps 4 frames; the end clamps and stops.
    #[test]
    fn striajkltransport_ladder() {
        let (mut f, _) = face();
        let mut seen = Vec::new();
        for _ in 0..5 {
            key(&mut f, "l");
            seen.push(f.rate);
        }
        assert_eq!(seen, vec![1, 2, 4, 8, 8]);
        key(&mut f, "j");
        assert_eq!((f.playing, f.rate), (true, -1), "J while going forward starts reverse at 1x");
        seen.clear();
        for _ in 0..4 {
            key(&mut f, "j");
            seen.push(f.rate);
        }
        assert_eq!(seen, vec![-2, -4, -8, -8]);
        key(&mut f, "l");
        assert_eq!((f.playing, f.rate), (true, 1), "L while reversing starts forward at 1x");
        key(&mut f, "k");
        assert_eq!((f.playing, f.rate), (false, 1));

        f.state.seek(10);
        key(&mut f, "l");
        key(&mut f, "l");
        key(&mut f, "l");
        assert_eq!(f.rate, 4);
        assert!(f.tick() && f.tick());
        assert_eq!(f.state.playhead, 14, "the first tick is shown at its own playhead, the next steps 4");
        let end = f.state.timeline.end();
        f.state.seek(end - 2);
        while f.tick() {}
        assert_eq!((f.playing, f.state.playhead), (false, end), "the end clamps and stops");
    }

    /// STRIAJKLTRANSPORT M3: 2x and 4x stay released (no pause, no flush on the step up) and keep the device in real time
    /// (N ticks push N x 1920 frames within one WSOLA frame); 8x is released too and pushes (STRIAJKLMORE SR945, seat-granted:
    /// it pinned the owed silence); back at 1x every tick pushes exactly 1920 again (the stretch dropped).
    #[test]
    fn striajkltransport_audio_follows() {
        let per = (SYNTH_RATE / 25) as usize;
        let wsola_n = (SYNTH_RATE as usize / 50) & !1;
        for (keys, rate) in [(2, 2), (3, 4)] {
            let (mut f, dev) = face();
            key(&mut f, "l");
            assert!(f.tick());
            let base = { let d = dev.lock().unwrap(); (d.pushed.iter().sum::<usize>(), d.paused.clone(), d.flushes) };
            assert_eq!(base.0, per);
            for _ in 1..keys {
                key(&mut f, "l");
            }
            assert_eq!(f.rate, rate);
            assert!(f.played().live, "{rate}x is released");
            let n = 6;
            for _ in 0..n {
                assert!(f.tick());
            }
            let d = dev.lock().unwrap();
            assert_eq!((d.paused.clone(), d.flushes), (base.1.clone(), base.2), "{rate}x: no pause, no flush");
            let got = d.pushed.iter().sum::<usize>() - base.0;
            assert!(got + 2 * wsola_n >= n * per && got <= n * per + wsola_n, "{rate}x: {got} frames for {n} ticks");
        }

        let (mut f, dev) = face();
        for _ in 0..4 {
            key(&mut f, "l");
        }
        assert_eq!(f.rate, 8);
        assert!(f.played().live, "STRIAJKLMORE (SR945): 8x is released (two stretch stages)");
        assert_eq!(dev.lock().unwrap().paused.last(), Some(&false));
        let before = dev.lock().unwrap().pushed.iter().sum::<usize>();
        assert!(f.tick() && f.tick() && f.tick());
        assert!(dev.lock().unwrap().pushed.iter().sum::<usize>() > before, "STRIAJKLMORE (SR945): 8x pushes");
        assert!(f.play.stretch.is_some());

        let (mut f, dev) = face();
        key(&mut f, "l");
        key(&mut f, "l");
        assert!(f.tick() && f.tick());
        assert!(f.play.stretch.is_some());
        key(&mut f, "k");
        assert!(f.play.stretch.is_none());
        key(&mut f, "l");
        dev.lock().unwrap().pushed.clear();
        assert!(f.tick() && f.tick() && f.tick());
        assert_eq!(dev.lock().unwrap().pushed, vec![per; 3], "1x after a shuttle is today's path");
    }

    /// STRIAJKLTRANSPORT M3, rewritten by STRIAJKLMORE (SR945, seat-granted: it pinned the owed silence): J keeps the device
    /// released (no pause), its first tick flushes the ring once (the direction change) and its ticks push; a face with no
    /// device never builds a stretch.
    #[test]
    fn striajkltransport_reverse_silent() {
        let (mut f, dev) = face();
        f.state.seek(20);
        key(&mut f, "l");
        assert!(f.tick());
        let flushes = dev.lock().unwrap().flushes;
        key(&mut f, "j");
        assert_eq!((f.playing, f.rate, f.played().live), (true, -1, true));
        let (pushed, last, fl) = { let d = dev.lock().unwrap(); (d.pushed.iter().sum::<usize>(), d.paused.last().copied(), d.flushes) };
        assert_eq!((last, fl), (Some(false), flushes), "STRIAJKLMORE (SR945): J stays released");
        key(&mut f, "j");
        assert!(f.tick() && f.tick());
        assert_eq!(dev.lock().unwrap().flushes, flushes + 1, "STRIAJKLMORE (SR945): the direction change flushes once");
        assert!(dev.lock().unwrap().pushed.iter().sum::<usize>() > pushed, "STRIAJKLMORE (SR945): reverse pushes");
        assert!(f.play.stretch.is_some(), "-2x stretches");

        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        key(&mut mute, "l");
        key(&mut mute, "l");
        assert!(mute.tick());
        assert!(mute.play.stretch.is_none());
    }
}

// ---- STRIAHELPSEARCH (LEDGER SR874): help <word> filters the keys help rows (named tail block) ----
// `help <word>` (the words after `help`, joined by one space) shows the keys help with only THE `help_rows` whose keys or
// phrase contain the query, ASCII case-insensitive; `paint_help` paints them through its one column / `…` road. No row
// matches: refused by name on the one message line (`help: no key matches "<q>"`), the help left as it was. Bare `help`
// (`?`, the button) is SR744's toggle unchanged and clears the query, so it always shows the whole table. View-only: no
// undo step, the document not dirtied. Owed: NLE5D-KEYS-HELP-SEARCH-ACTION (match the action word too: help_rows drops it),
// NLE5D-KEYS-HELP-SEARCH-LIVE (type to filter while shown), NLE5D-KEYS-HELP-SEARCH-BUTTON (a query field on the bar).

/// STRIAHELPSEARCH (SR874): [`help_rows`] whose keys or phrase contain `q` (ASCII case-insensitive).
pub fn help_matching(q: &str) -> Vec<(String, &'static str)> { timeline_core::face::help_filter(&help_rows_in(KEYS), q) } // STRIAFACEHELP (SR1316): the filter is timeline_core::face's
 // STRIAKEYSCONFIG (SR9161): a key table's matching rows; STRIAKEYSDEFAULT (SR1312): over rows already built (the face's HelpTable)

impl Face {
    /// The query the help is filtered by (`help <word>`); `None` for the whole table.
    pub fn help_query(&self) -> Option<&str> {
        self.help.query.as_deref()
    }
    /// The rows the help shows: [`help_matching`] the query, or [`help_rows`] verbatim without one.
    pub fn help_rows_shown(&self) -> Vec<(String, &'static str)> {
        self.help.rows(&self.help_table) // STRIAKEYSDEFAULT (SR1312): the cached table, never rebuilt per read; STRIAFACEHELP (SR1316): timeline_core::face's HelpState
    }
}

// ---- STRIASOURCEINFO (LEDGER SR875): the info word's message line, standing INFO_SECS on the face clock (named tail block) ----
// The idle message already names the selected clip's reel (`reel_line`, SR743), but any hover (SR762 / SR789) or a running
// export's line (SR803) replaces it, and `last_error` is taken after the repaint it causes, so no message stands. `info`
// makes the selected clip's reel line STAND for INFO_SECS: counted in face ticks on THE face clock (`Face::tick`, as the
// SR789 hover dwell is; `serve` runs its clock while `info_pending`), over the hover and export lines, under a fresh error,
// ended by a selection change. View-only: no undo step, the document not dirtied. Owed: STRIA-SOURCE-INFO-KERNEL (the
// kernel face's word), STRIA-SOURCE-INFO-BIN (a source bin's selection, not the clip's), STRIA-SOURCE-INFO-MS (the
// seconds in wall time) and STRIA-SOURCE-INFO-KEY (Ctrl+i / Meta+i) BUILT by SR942 (STRIASOURCEINFOKEY tail block).

/// STRIASOURCEINFO (SR875): the seconds an `info` line stands: wall time, or this times the timeline's frame rate in face ticks, whichever ends first (STRIASOURCEINFOKEY SR942).
pub const INFO_SECS: u32 = 5;

/// STRIASOURCEINFO (SR875): a standing `info` line: the selection it names, its text, the face ticks it has left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SourceInfo {
    sel: (usize, usize),
    text: String,
    left: u32,
    since: std::time::Instant, // STRIASOURCEINFOKEY (SR942): when the line was stood (the wall deadline is since + INFO_SECS)
}

impl Face {
    /// STRIAINFOREEL (SR743) / STRIASOURCEINFO (SR875): clip `c`'s reel line, `<reel name>: <summary>` (`nle::Sources::summary`; a sequence reel's `Sources::summary_in`, fold3 r6);
    /// `None` for a reel with nothing to say. THE one formatter `reel_line` and `info` read.
    pub fn clip_reel_line(&self, c: Clip) -> Option<String> {
        timeline_core::face::info::clip_reel_line(&self.state, c, &self.facts()) // STRIAFACENOTES (SR1319): the line is timeline_core::face's; the summary is this face's fact (`HostFacts::reel_summary`)
    }
    /// STRIASOURCEINFO (SR875): the `info` word: the selected clip's reel line as `info: <reel>: <summary>`, standing
    /// [`INFO_SECS`] (a new `info` restarts it). Refused on the message line: nothing selected `info: no such clip`
    /// (`EditError::NoClip`), a reel with no summary `info: <reel>: no media summary`. `None` for any other word.
    pub(super) fn info_verb(&mut self, v: &str) -> Option<bool> {
        match timeline_core::face::info::info_said(&self.state, v, &self.facts())? { // STRIAFACENOTES (SR1319): the text is timeline_core::face's; the standing line and its clock stay here (4d)
            Said::Note(text) => {
                let Some(sel) = self.state.selection else { return Some(true) };
                let left = INFO_SECS * self.state.timeline.fps().unwrap_or(25).max(1);
                self.info = Some(SourceInfo { sel, text, left, since: std::time::Instant::now() }); // STRIASOURCEINFOKEY (SR942): the wall stamp
            }
            Said::Error(e) => self.notes.error = Some(e),
        }
        Some(true)
    }
    /// STRIASOURCEINFO (SR875): the standing `info` line, only while the selection it names is still the selection.
    pub fn info_text(&self) -> Option<String> {
        self.info.as_ref().filter(|i| self.state.selection == Some(i.sel)).map(|i| i.text.clone())
    }
    /// STRIASOURCEINFO (SR875): one face tick of a standing line: its count falls; at 0, or once the selection changed,
    /// it ends. True only on the tick it ends (the message repaints).
    pub(super) fn info_tick(&mut self) -> bool { self.info_tick_at(std::time::Instant::now()) } // STRIASOURCEINFOKEY (SR942): the wall read on the clock path, as export_tick's (file tail)
    /// STRIASOURCEINFO (SR875): an `info` line stands: `serve` runs its clock.
    pub fn info_pending(&self) -> bool {
        self.info.is_some()
    }
}

// ---- STRIASOURCEINFOKEY (LEDGER SR942): Ctrl / Cmd+I, and the line's seconds in wall time (named tail block) ----
// `info` gains its keys: KEYS rows `Ctrl+i` / `Meta+i` (`i` is `mark-in`, `I` is `mark in`) reach `info_verb` through
// `Face::key`'s VERBS road, with a HELP phrase. SR875 counted the line's INFO_SECS in face ticks only, and `serve`'s clock
// drops the ticks it misses while the face thread is busy (`MissedTickBehavior::Skip`), so on a busy face the line outstayed
// five seconds. The line now ends at the FIRST of INFO_SECS of wall time (stamped at the word, read on the clock path as
// `export_tick` reads it, never in paint), INFO_SECS x fps face ticks (the witness's `tick:N` clock), or a selection change.
// Owed: STRIA-SOURCE-INFO-KEY-MAC (the AppKit surface forwards only Cmd+C/A/S/O: `Meta+i` does not arrive there, as `Meta+z`).

impl Face {
    /// STRIASOURCEINFOKEY (SR942): one face tick of a standing `info` line at wall time `now`: its count falls; at 0, at
    /// `since + INFO_SECS`, or once the selection changed, it ends. True only on the tick it ends (the message repaints).
    pub fn info_tick_at(&mut self, now: std::time::Instant) -> bool {
        let Some(i) = self.info.as_mut() else { return false };
        i.left = i.left.saturating_sub(1);
        if i.left == 0 || now >= i.since + Duration::from_secs(INFO_SECS as u64) || self.state.selection != Some(i.sel) {
            self.info = None;
            return true;
        }
        false
    }
    
}

// ---- STRIAEXPORTQUEUE (LEDGER SR881): queued export requests run in order from export_tick (named tail block) ----
// A second `export` while one runs no longer refuses `busy`: `export_verb`'s parsed request (dir, format word, range, audio)
// waits in `Face.export_queue` (face thread only: the export thread never sees it, no lock) and `export_tick` starts the
// next one through the unchanged `start_export` the moment the running job is reported, so `exporting()` never drops
// between jobs and serve's clock needs no new condition. The running job (`ExportJob`) and its line (`job_line`) are
// unchanged. `export: busy (d/t)` now means running AND `EXPORT_QUEUE_MAX` waiting. Esc (`cancel_export`) cancels the
// running job and drops the queue; `Face::export_skip` cancels the running job only. A queued job exports the timeline
// as it stands when it STARTS (`start_export`'s clone); its range is the one the verb resolved. SR871 (presets) joins as
// ONE more `ExportRequest` field `opts: H264Opts`, set from `export_or_queue`'s new last parameter and passed as
// `start_export`'s last argument in both calls below. Owed: NLE5D-EXPORT-QUEUE-SNAPSHOT, NLE5D-EXPORT-QUEUE-SKIP,
// NLE5D-EXPORT-QUEUE-WITNESS, NLE5D-EXPORT-QUEUE-LINE.

/// STRIAEXPORTQUEUE (SR881): the most export requests that wait behind a running job; one more is refused `export: busy (d/t)`.
pub const EXPORT_QUEUE_MAX: usize = 16;

/// STRIAEXPORTQUEUE (SR881): one parsed `export` request waiting its turn: exactly [`Face::start_export`]'s arguments
/// but the test hold (`pause_at`), as `export_verb` resolved them (the range captured at the verb, `--all` as `None`).
#[derive(Debug, Clone)]
pub struct ExportRequest {
    pub(super) dir: std::path::PathBuf,
    pub(super) fmt: String,
    pub(super) range: Option<std::ops::Range<i64>>,
    pub(super) audio: AudioOut,
    pub(super) opts: (H264Opts, u8), // STRIAEXPORTPRESETS (SR871) at the fold: a queued request carries its preset's H.264 options
    pub(super) plan: ExportPlan, // fold3-trunk: a queued request carries its H264ENCTWOPASSQCOMPFACE (SR1076) plan
    pub(super) timeline: Timeline, pub(super) marker: Option<String>, // STRIAEXPORTNAMES (SR9124): the marker entry's real name (file tail); STRIAEXPORTQUEUESKIP (SR914): the timeline as it stood when queued, swapped in around start_export (file tail)
}

impl Face {
    /// The verb's start: with no job running, [`Face::start_export`] as before; with one running, the request is checked
    /// at once (the format word and [`Face::range_check`], refused by the same words) and queued, the message line
    /// `export: queued (<n> waiting)`.
    pub(super) fn export_or_queue(&mut self, dir: &std::path::Path, fmt: &str, range: Option<std::ops::Range<i64>>, audio: AudioOut, opts: (H264Opts, u8), plan: ExportPlan) -> Result<(), String> {
        if self.export.is_none() {
            return self.start_export(dir, fmt, None, range, audio, opts, plan);
        }
        if !VIDEO_NAMES.contains(&fmt) {
            return Err(format!("unknown format {fmt} ({})", VIDEO_NAMES.join("|")));
        }
        self.range_check(&range)?;
        self.striaaacratecapface_check(&range, audio)?; // STRIAAACRATECAPFACE (SR9871): an aac word above the mix's own cap is refused before it queues (file tail)
        self.export_queue.push_back(ExportRequest { dir: dir.to_path_buf(), fmt: fmt.to_string(), range, audio, opts, plan, timeline: self.state.timeline.clone(), marker: None }); // STRIAEXPORTQUEUESKIP (SR914): the queued snapshot
        self.notes.error = Some(format!("export: queued ({} waiting)", self.export_queue.len()));
        Ok(())
    }
    /// Start the next queued request through [`Face::start_export`] (no job runs: called after `finish_export`). A request
    /// that no longer starts (its directory; its range and timeline are the snapshot taken when queued, SR914) is named after the finished job's line
    /// (`; queued <dir>: <e>`) and the next one is tried, until one starts or the queue is empty.
    pub(super) fn start_queued(&mut self) {
        while self.export.is_none() {
            let Some(mut r) = self.export_queue.pop_front() else { return }; // STRIAEXPORTQUEUESKIP (SR914): mutable for the timeline swap
            if let Err(e) = self.start_request(&mut r) { // STRIAEXPORTQUEUESKIP (SR914): the request's own timeline (file tail); STRIAEXPORT-FIT (SR1460): a request that no longer fits is refused by the check's own sentence, and the next is tried
                let prev = self.notes.error.take().map(|l| format!("{l}; ")).unwrap_or_else(|| "export: ".to_string());
                self.notes.error = Some(format!("{prev}queued {}: {e}", r.dir.display()));
            } else if let Some(l) = self.room_line.take() {
                self.notes.set(Some(format!("export: queued {}: {l}", r.dir.display()))); // STRIAEXPORT-FIT (SR1460): a queued start's tight / may-not-fit line
            }
        }
    }
    /// The test seam over the whole queue: [`Face::wait_export`] the running job, start the next queued request, until
    /// none is left; the number of jobs reported (each one's line on `last_error` in turn, the last one standing).
    pub fn wait_exports(&mut self) -> usize {
        let mut n = 0;
        while self.wait_export() {
            n += 1;
            self.start_queued();
        }
        n
    }
    /// The number of export requests waiting behind the running job.
    pub fn export_queued(&self) -> usize {
        self.export_queue.len()
    }
    /// Cancel the running export only (its next frame refuses, as Esc's [`Face::cancel_export`]), the queue kept: the
    /// next request starts when this one is reported. False when none runs. (NLE5D-EXPORT-QUEUE-SKIP owes its key / word.)
    pub fn export_skip(&mut self) -> bool {
        let Some(j) = self.export.as_ref() else { return false };
        j.cancel.store(true, Relaxed);
        true
    }
}

// ---- STRIAMETERCLIPVERB (LEDGER SR902): the meters-reset word (named tail block) ----
impl Face {
    /// `meters-reset`: clear every clip latch and peak hold (`Some(true)`, a repaint; a view word: no undo step, the
    /// document not dirtied); `None` for any other word.
    pub(super) fn meter_reset_verb(&mut self, v: &str) -> Option<bool> {
        if v != "meters-reset" {
            return None;
        }
        self.meter_hold.clear();
        Some(true)
    }
}
#[cfg(test)]
mod striameterclipverb_tests {
    use super::*;
    fn clipping_face() -> Face {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }
    /// M3: +24 dB latches track 1 and the master and sets holds; `meters-reset` clears both, pushes no undo step,
    /// does not dirty the document or move the timeline, and the stopped paint is a never-latched face's.
    #[test]
    fn striameterclipverb_reset_clears_latches_and_holds() {
        let mut face = clipping_face();
        let mut never = clipping_face();
        face.verb("play");
        face.tick();
        face.tick();
        face.verb("play");
        assert!(!face.playing);
        assert_eq!(face.meter_clipped(), &[Some(1), None]);
        assert!(face.meter_hold_pending());
        let (undo, dirty, tl, ph) = (face.state.undo_depth(), face.dirty(), face.state.timeline.clone(), face.state.playhead);
        assert!(face.verb("meters-reset"));
        assert!(face.meter_clipped().is_empty());
        assert!(!face.meter_hold_pending());
        assert_eq!((face.state.undo_depth(), face.dirty(), &face.state.timeline), (undo, dirty, &tl));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        never.state.seek(ph);
        assert_eq!(face.paint(), never.paint(), "a reset strip paints as one that never latched");
    }
    /// M3: the word sits immediately before `help` (help last); with no latch it is taken and changes no pixel.
    #[test]
    fn striameterclipverb_word_sits_before_help() {
        { let w = ["meters-reset", "help"]; let p: Vec<usize> = w.iter().map(|x| VERBS.iter().position(|v| v == x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(VERBS.last(), Some(&"help")); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' words sit between them on the fold; was: assert_eq!(VERBS[VERBS.len() - 2], "meters-reset");
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let before = face.paint();
        assert!(face.verb("meters-reset"));
        assert_eq!(face.paint(), before);
        assert_eq!(face.state.undo_depth(), 0);
        assert!(!face.dirty());
    }
}
// ---- STRIAFACEGOLDENS (LEDGER SR891): the face golden table at three sizes, one text file, the re-pin road (named tail block) ----
// Seven labels-off RGBA scenes through the ONE painter (`paint` / `paint_in` -> timeline_core `view::paint_in`) at 320x160,
// 1280x720 and 1920x1200, each hashed with `view::fnv1a`; the expected values live in ONE checked-in text file,
// `tests/face_goldens.txt` (`name WxH hash`). `UNAOS_REPIN=1` makes the test rewrite that file from what it measures; a row
// whose hash is `unpinned` prints its measured value and passes. Labels-on paints (the clip names, ruler timecodes, message
// line, help overlay) lean on the host's installed font and are kept out. The six older consts stay where they are.

#[cfg(test)]
mod facegoldens_tests {
    use super::*;

    /// The three canvas sizes every scene is painted at.
    const SIZES: [(u32, u32); 3] = [(320, 160), (1280, 720), (1920, 1200)];

    /// The scenes, in the file's row order.
    const SCENES: [&str; 7] = ["tracks", "set", "transitions", "to-black", "meters", "preview", "keys-tracks"];

    fn table_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("face_goldens.txt")
    }

    fn state() -> (EditorState, Sources) {
        let (tl, src) = synth_fixture();
        (EditorState::new(tl), src)
    }

    /// One scene's RGBA paint on a `w` x `h` canvas: each older golden's set-up as its test has it, plus `preview` (the
    /// frame at 15 scaled into the band) and `keys-tracks` (the kernel keys fixture's tracks band, view.rs `keys_state`).
    fn scene(name: &str, w: u32, h: u32) -> Vec<u8> {
        match name {
            "tracks" => {
                let (mut st, _) = state();
                st.select(0, 1).unwrap();
                st.seek(15);
                paint(&st, w, h, PixelOrder::Rgba, None, None)
            }
            "set" => {
                let (mut st, _) = state();
                st.select(0, 0).unwrap();
                st.select_add(0, 2).unwrap();
                st.seek(15);
                paint(&st, w, h, PixelOrder::Rgba, None, None)
            }
            "transitions" => {
                let (mut st, _) = state();
                let tl = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
                st.timeline = tl.add_transition_from_black(0, 0, TransitionKind::Wipe(WipeDir::Box), 3).unwrap();
                st.select_transition(0, 1).unwrap();
                st.seek(15);
                paint(&st, w, h, PixelOrder::Rgba, None, None)
            }
            "to-black" => {
                let (mut st, _) = state();
                st.timeline = st.timeline.add_transition_to_black(0, 20, TransitionKind::Dissolve, 5).unwrap();
                paint(&st, w, h, PixelOrder::Rgba, None, None)
            }
            "meters" => {
                let mut st = EditorState::new(synth_fixture().0);
                st.seek(15);
                let l = Layout::of(w, h, &st);
                let base = paint(&st, w, h, PixelOrder::Rgba, None, None);
                let levels = [
                    MeterLevel { track: Some(1), peak_db: -6.0, rms_db: -30.0 },
                    MeterLevel { track: None, peak_db: 0.0, rms_db: -15.0 },
                ];
                paint_meters(base, l, PixelOrder::Rgba, &levels)
            }
            "preview" => {
                let (mut st, src) = state();
                st.seek(15);
                let still = preview(&st.timeline, &src, 15).unwrap();
                paint(&st, w, h, PixelOrder::Rgba, None, still.as_ref())
            }
            "keys-tracks" => {
                let mut tl = Timeline::new(25);
                let a = tl.add_source("NLEFXA", 40);
                tl.add_track(Kind::Video);
                tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
                let mut st = EditorState::new(tl.split(0, 8).unwrap());
                st.select_at(0, 8).unwrap();
                st.seek(8);
                let l = Layout::of_role(Role::Tracks, w, h, &st);
                paint_in(&st, l, PixelOrder::Rgba, None, None, None)
            }
            _ => panic!("striafacegoldens: no scene {name}"),
        }
    }

    /// The file's rows: `name WxH hash`, blank and `#` lines skipped.
    fn parse(text: &str) -> Vec<(String, (u32, u32), String)> {
        let mut rows = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            assert_eq!(f.len(), 3, "striafacegoldens: a row is `name WxH hash`: {line:?}");
            let (w, h) = f[1].split_once('x').unwrap_or_else(|| panic!("striafacegoldens: size `WxH`: {line:?}"));
            let size = (w.parse().expect("striafacegoldens: width"), h.parse().expect("striafacegoldens: height"));
            rows.push((f[0].to_string(), size, f[2].to_string()));
        }
        rows
    }

    const HEADER: &str = "# STRIAFACEGOLDENS (LEDGER SR891): the face golden table, `name WxH hash` (FNV-1a 64, view::fnv1a).\n\
# Labels-off RGBA paints through nle_face `paint` / `paint_in` (timeline_core view::paint_in); scenes in nle_face.rs `facegoldens_tests::scene`.\n\
# Re-pin: UNAOS_REPIN=1 cargo test -p stria --lib striafacegoldens_table   (a hash of `unpinned` prints its value and passes)\n";

    /// SR891: every scene at every size hashes to its row in `tests/face_goldens.txt`; `UNAOS_REPIN=1` rewrites the file.
    #[test]
    fn striafacegoldens_table() {
        let mut got: Vec<(String, (u32, u32), String)> = Vec::new();
        for name in SCENES {
            for (w, h) in SIZES {
                got.push((name.to_string(), (w, h), format!("{:016x}", fnv1a(&scene(name, w, h)))));
            }
        }
        let path = table_path();
        if std::env::var("UNAOS_REPIN").is_ok_and(|v| v == "1") {
            let mut out = String::from(HEADER);
            for (name, (w, h), hash) in &got {
                out.push_str(&format!("{name} {w}x{h} {hash}\n"));
            }
            std::fs::write(&path, out).unwrap_or_else(|e| panic!("striafacegoldens: write {}: {e}", path.display()));
            println!("striafacegoldens: repinned {} rows in {}", got.len(), path.display());
            return;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("striafacegoldens: read {}: {e}", path.display()));
        let want = parse(&text);
        let mut bad = Vec::new();
        for (name, (w, h), hash) in &got {
            match want.iter().find(|r| &r.0 == name && r.1 == (*w, *h)) {
                None => bad.push(format!("{name} {w}x{h} missing from the file (got {hash})")),
                Some((_, _, x)) if x == "unpinned" => println!("striafacegoldens: unpinned {name} {w}x{h} {hash}"),
                Some((_, _, x)) if x != hash => bad.push(format!("{name} {w}x{h} want {x} got {hash}")),
                Some(_) => {}
            }
        }
        for (name, (w, h), _) in &want {
            if !got.iter().any(|r| &r.0 == name && r.1 == (*w, *h)) {
                bad.push(format!("{name} {w}x{h} in the file but no scene paints it"));
            }
        }
        assert!(bad.is_empty(), "striafacegoldens: {} row(s) off:\n{}", bad.len(), bad.join("\n"));
    }
}

