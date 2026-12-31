// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 6474-7550,
//! the blocks STRIAJKLMORE to STRIAPERFMORE, moved whole.

use super::*;

// ---- STRIAJKLMORE (LEDGER SR945): the 8x and reverse shuttle heard, the rate on the message line (named tail block) ----
// SR873's ONE shuttle stretch becomes two audio_core `Wsola` stages: stage a at |rate| up to `MAX_RATE` (4), stage b at 4
// only past it (8x = 2 x 4, pitch kept). A reverse tick with a released device is ONE `nle::render` of `ph + rate..ph`
// through the same `PlaySink` (its `rev` collects the stereo, its `frame` keeps the first frame = the new playhead), heard
// with its frames reversed through the same stretch; without a device the old silent nudge path stands. The message line
// reads `shuttle <rate>x` while playing at any rate but 1 (after an error and the export line, before the reel line).
// Owed: NLE-SHUTTLE-KERNEL (the kernel Player's EDIT_KEYS: kernel file), NLE-SHUTTLE-KHOLD (needs a key-release SMessage).

/// STRIAJKLMORE (SR945): the shuttle's stretch: stage `a` at |rate| (<= [`SHUTTLE_HEARD`]), stage `b` at `SHUTTLE_HEARD` only
/// when |rate| is past it, so 8x is 2x then 4x, the pitch kept by both.
pub(super) struct ShuttleStretch {
    a: gneiss_pal::dsp::audio::stretch::Wsola,
    b: Option<gneiss_pal::dsp::audio::stretch::Wsola>,
    hz: u32,
}

impl ShuttleStretch {
    pub(super) fn new(hz: u32) -> ShuttleStretch {
        ShuttleStretch { a: gneiss_pal::dsp::audio::stretch::Wsola::new(hz, 2), b: None, hz }
    }
    /// The shuttle's |rate|: one stage up to [`SHUTTLE_HEARD`], two past it (each change takes effect at its next hop).
    pub(super) fn set_rate(&mut self, r: f64) {
        let top = SHUTTLE_HEARD as f64;
        if r > top {
            self.a.set_rate(r / top);
            let hz = self.hz;
            self.b.get_or_insert_with(|| gneiss_pal::dsp::audio::stretch::Wsola::new(hz, 2)).set_rate(top);
        } else {
            self.a.set_rate(r);
            self.b = None;
        }
    }
    /// Both stages from silence (the ring was flushed).
    pub(super) fn reset(&mut self) {
        self.a.reset();
        if let Some(b) = self.b.as_mut() {
            b.reset();
        }
    }
    /// Stereo through the stages: what they yield so far.
    pub(super) fn run(&mut self, stereo: &[f32]) -> Vec<f32> {
        self.a.push(stereo);
        let mut mid = Vec::new();
        self.a.pull(&mut mid);
        let Some(b) = self.b.as_mut() else { return mid };
        b.push(&mid);
        let mut out = Vec::new();
        b.pull(&mut out);
        out
    }
}

/// STRIAJKLMORE (SR945): interleaved stereo with its frames in reverse order (the last frame first; each frame's L / R kept).
pub(super) fn reversed_frames(stereo: &[f32]) -> Vec<f32> {
    stereo.chunks_exact(2).rev().flatten().copied().collect()
}

impl Face {
    /// STRIAJKLMORE (SR945): one reverse tick at playhead `ph` with a released device: ONE render of `max(ph + rate, 0)..ph`
    /// through [`PlaySink`] (the meters fed, the first frame kept, the stereo collected), its frames reversed and pushed
    /// through the shuttle's stretch, the playhead at the range's start with that frame shown. A jump (the last reverse render
    /// did not begin at `ph`) flushes the ring and resets the stretch and the meters, as `play_tick` does. False with no
    /// device or a paused one (the silent nudge path). An error is `last_error` and resets the meters.
    pub(super) fn reverse_tick(&mut self, ph: i64) -> bool {
        if self.rate >= 0 || !self.play.live || self.play.out.is_none() {
            return false;
        }
        self.play.pending = None;
        let lo = (ph + self.rate).max(0);
        if lo >= ph {
            self.playing = false;
            self.sync_audio();
            return true;
        }
        if self.play.rev_next != Some(ph) {
            self.play.lost.clear();
            self.play.no_picture = None; // SR10230: a new run says a picture-less reel again
            self.meters.reset();
            if let Some(w) = self.play.stretch.as_mut() {
                w.reset();
            }
            if let Some(o) = self.play.out.as_mut() {
                o.flush();
            }
        }
        let mut sink = PlaySink { meters: &mut self.meters, out: None, still: None, lost: (false, false), blind: false, pushed: 0, stretch: None, rev: Some(Vec::new()) };
        let mut r = render(&self.state.timeline, lo..ph, &self.sources, &mut sink);
        if matches!(r, Err(RenderError::NoSize)) { // SR10226: a reverse tick wholly in a video gap: its sound, no still (the forward tick's rule)
            sink.blind = true;
            r = render(&self.state.timeline, lo..ph, &self.sources, &mut sink);
        }
        let mut no_picture = None;
        if let Err(RenderError::Schedule(timeline_core::schedule::ScheduleError::NoKeyframe(_))) = r { // SR10230: a picture-less reel's clip: the tick plays with it off, said once a run (the forward tick's rule)
            if let Some((tl, src)) = crate::nle::picture_off(&self.state.timeline, &self.sources) {
                r = render(&tl, lo..ph, &self.sources, &mut sink);
                if matches!(r, Err(RenderError::NoSize)) {
                    sink.blind = true;
                    r = render(&tl, lo..ph, &self.sources, &mut sink);
                }
                no_picture = r.is_ok().then_some(src);
            }
        }
        let (still, lost, back) = (sink.still, sink.lost.1, sink.rev.unwrap_or_default());
        self.play.stands_in(lo, lost);
        self.note_no_picture(no_picture);
        self.play.renders += 1;
        if let Some(o) = self.play.out.as_mut() {
            let took = o.push(&shuttle_pcm(self.play.stretch.as_mut(), reversed_frames(&back)));
            self.play.pushed += (took / 2) as u64;
        }
        match r {
            Ok(_) => self.play.pending = Some((lo, still)),
            Err(e) => {
                self.notes.error = Some(format!("meters: {e}"));
                self.meters.reset();
            }
        }
        self.state.seek(lo);
        (self.play.shown, self.play.next, self.play.rev_next) = (None, None, Some(lo));
        true
    }
    /// STRIAJKLMORE (SR945): the shuttle rate as the message line reads it, `shuttle <rate>x` (`shuttle 8x`, `shuttle -2x`),
    /// while playing at any rate but 1; `None` at play speed or stopped.
    pub fn shuttle_line(&self) -> Option<String> {
        (self.playing && self.rate != 1).then(|| format!("shuttle {}x", self.rate))
    }
}

#[cfg(test)]
mod striajklmore_tests {
    use super::*;
    use crate::media::AudioOut;
    use crate::nle::SYNTH_RATE;
    use std::sync::{Arc, Mutex};

    /// The device's calls: every push's frames and samples, the pause states, the flushes.
    #[derive(Default)]
    struct Dev {
        pushes: Vec<usize>,
        samples: Vec<f32>,
        paused: Vec<bool>,
        flushes: usize,
    }
    struct Out(Arc<Mutex<Dev>>);
    impl AudioOut for Out {
        fn push(&mut self, stereo: &[f32]) -> usize {
            let mut d = self.0.lock().unwrap();
            d.pushes.push(stereo.len() / 2);
            d.samples.extend_from_slice(stereo);
            stereo.len()
        }
        fn consumed(&self) -> u64 {
            self.0.lock().unwrap().pushes.iter().sum::<usize>() as u64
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

    fn mute() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn key(f: &mut Face, k: &str) {
        assert!(f.on(&SMessage::BrowserText(k.into())));
    }

    fn pushed(dev: &Arc<Mutex<Dev>>) -> usize {
        dev.lock().unwrap().pushes.iter().sum()
    }

    const PER: usize = (SYNTH_RATE / 25) as usize;
    const WSOLA_N: usize = (SYNTH_RATE as usize / 50) & !1;

    /// STRIAJKLMORE M3: L x4 is 8x and released, the 4x -> 8x step neither pauses nor flushes, two stages run; four 8x ticks
    /// (1..33 of the 35-tick fixture) keep the device in real time (4 x 1920 frames, within four WSOLA frames under and two
    /// over); K drops the stretch.
    #[test]
    fn striajklmore_eight_heard() {
        let (mut f, dev) = face();
        key(&mut f, "l");
        assert!(f.tick(), "a 1x tick first: the run is under way");
        key(&mut f, "l");
        key(&mut f, "l");
        assert_eq!(f.rate, 4);
        let (paused, flushes) = { let d = dev.lock().unwrap(); (d.paused.clone(), d.flushes) };
        key(&mut f, "l");
        assert_eq!((f.rate, f.played().live), (8, true));
        assert!(f.play.stretch.as_ref().is_some_and(|s| s.b.is_some()), "8x runs two stages");
        let base = pushed(&dev);
        let n = 4;
        for _ in 0..n {
            assert!(f.tick());
        }
        let d = dev.lock().unwrap();
        assert_eq!((d.paused.clone(), d.flushes), (paused, flushes), "8x: no pause, no flush");
        let got = d.pushes.iter().sum::<usize>() - base;
        assert!(got + 4 * WSOLA_N >= n * PER && got <= n * PER + 2 * WSOLA_N, "8x: {got} frames for {n} ticks");
        drop(d);
        key(&mut f, "k");
        assert!(f.play.stretch.is_none());
        assert_eq!(f.shuttle_line(), None);
    }

    /// STRIAJKLMORE M3: J at 20 stays released; one -1x tick is ONE push of 1920 frames, exactly a forward face's push for
    /// 19..20 with its frames reversed, and shows tick 19's frame at playhead 19; -4x keeps the device in real time; the run
    /// to 0 stops, pauses and flushes; L after J flushes once (the direction change).
    #[test]
    fn striajklmore_reverse_heard() {
        let (mut fwd, fdev) = face();
        fwd.state.seek(19);
        key(&mut fwd, "l");
        assert!(fwd.tick());
        let ahead = fdev.lock().unwrap().samples.clone();
        assert_eq!(ahead.len(), 2 * PER);
        let ahead_still = fwd.play.pending.clone().expect("the forward still");

        let (mut f, dev) = face();
        f.state.seek(20);
        key(&mut f, "j");
        assert_eq!((f.playing, f.rate, f.played().live), (true, -1, true));
        assert_eq!(dev.lock().unwrap().paused.last(), Some(&false), "J releases the device");
        assert!(f.tick());
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.playhead, 19);
        {
            let d = dev.lock().unwrap();
            assert_eq!(d.pushes, vec![PER], "one push of one tick");
            assert_eq!(d.samples, reversed_frames(&ahead), "the forward audio, frames reversed");
        }
        let still = f.play.pending.clone().expect("the reverse still");
        assert_eq!(still.0, 19);
        assert_eq!(still.1.map(|s| s.rgba), ahead_still.1.map(|s| s.rgba), "tick 19's frame");

        let (mut f, dev) = face();
        let end = f.state.timeline.end();
        f.state.seek(end);
        for _ in 0..3 {
            key(&mut f, "j");
        }
        assert_eq!(f.rate, -4);
        let n = 4;
        for _ in 0..n {
            assert!(f.tick());
        }
        assert_eq!(f.state.playhead, end - 4 * n as i64);
        let got = pushed(&dev);
        assert!(got + 2 * WSOLA_N >= n * PER && got <= n * PER + WSOLA_N, "-4x: {got} frames for {n} ticks");
        let flushes = dev.lock().unwrap().flushes;
        while f.tick() {}
        assert_eq!((f.playing, f.state.playhead), (false, 0), "the run to 0 stops");
        let d = dev.lock().unwrap();
        assert_eq!((d.paused.last().copied(), d.flushes), (Some(true), flushes + 1), "stopped: paused and flushed");
        drop(d);

        let (mut f, dev) = face();
        f.state.seek(20);
        key(&mut f, "j");
        assert!(f.tick() && f.tick());
        let flushes = dev.lock().unwrap().flushes;
        key(&mut f, "l");
        assert!(f.tick());
        assert_eq!(dev.lock().unwrap().flushes, flushes + 1, "the direction change flushes once");
        assert!(f.tick());
        assert_eq!(dev.lock().unwrap().flushes, flushes + 1, "then the forward run is continuous");
    }

    /// STRIAJKLMORE M3: with no device a reverse tick is the old path: the playhead nudges back, the meters stay empty, no
    /// render, no stretch.
    #[test]
    fn striajklmore_reverse_without_device() {
        let mut f = mute();
        f.state.seek(5);
        key(&mut f, "j");
        key(&mut f, "j");
        assert_eq!(f.rate, -2);
        assert!(f.tick());
        assert_eq!(f.state.playhead, 3);
        assert!(f.meters().levels().is_empty());
        assert_eq!(f.played().renders, 0);
        assert!(f.play.stretch.is_none());
    }

    /// STRIAJKLMORE M3: the message line: nothing stopped or at 1x; `shuttle 2x`, `shuttle 8x`, `shuttle -1x` while
    /// shuttling; an error wins; K clears it.
    #[test]
    fn striajklmore_readout() {
        let mut f = mute();
        assert_eq!(f.message_text(), None);
        key(&mut f, "l");
        assert_eq!(f.message_text(), None, "1x: no readout");
        key(&mut f, "l");
        assert_eq!(f.message_text().as_deref(), Some("shuttle 2x"));
        key(&mut f, "l");
        key(&mut f, "l");
        assert_eq!(f.message_text().as_deref(), Some("shuttle 8x"));
        key(&mut f, "j");
        assert_eq!(f.message_text().as_deref(), Some("shuttle -1x"));
        f.notes.error = Some("split: no such clip".into());
        assert_eq!(f.message_text().as_deref(), Some("split: no such clip"), "an error wins");
        f.notes.error = None;
        key(&mut f, "k");
        assert_eq!(f.message_text(), None);
    }
}

// ---- STRIAAUDIOSCRUBMORE (LEDGER SR947): clicks sound, bursts wait for the device, the strip shows a scrub (named tail block) ----

impl Face {
    /// STRIAAUDIOSCRUBMORE (SR947): a click on a clip, a track or the ruler is a fresh scrub step (no previous tick): SR865's
    /// `play.shown` test alone keeps a ruler click after its own press silent (one render, as before).
    pub(super) fn click_burst(&mut self) {
        self.scrub_burst(i64::MIN)
    }
    /// STRIAAUDIOSCRUBMORE (SR947): SR865's one `play_tick` of a scrub step, with the gate recorded: what the device had
    /// consumed before the burst and how many frames the burst pushed.
    pub(super) fn scrub_tick(&mut self, ph: i64) {
        let (c0, p0) = (self.play.out.as_ref().map_or(0, |o| o.consumed()), self.play.pushed);
        self.play_tick(ph);
        self.play.scrub = Some((c0, self.play.pushed - p0));
    }
    /// STRIAAUDIOSCRUBMORE (SR947): the next scrub burst may flush the ring once the last burst's snippet is at least three
    /// quarters played by the device's own `consumed` counter (the quarter slack covers a resampler holding back a source
    /// frame, so a drained ring never stalls the gate). No record or no device: due.
    pub(super) fn scrub_due(&self) -> bool {
        match (self.play.scrub, self.play.out.as_ref()) {
            (Some((c0, n)), Some(o)) => o.consumed() + n / 4 >= c0 + n,
            _ => true,
        }
    }
    /// STRIAAUDIOSCRUBMORE (SR947): the meter strip shows the last sounded scrub step while the Scrub drag lives; a release,
    /// a click or a face without a device paints none (never a frozen reading).
    pub(super) fn scrub_metered(&self) -> bool {
        (scrubbing(&self.core.drag) || self.core.src_scrub.is_some()) && self.play.scrub.is_some() // STRIASOURCESCRUBMORE (SR9149): and while a source scrub lives (file tail)
    }
}

#[cfg(test)]
mod audioscrubmore_tests {
    use super::playaudio_tests::{Ev, face, pushes, still_at};
    use super::*;

    fn btn(down: bool, x: f64, y: f64) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 }
    }

    /// STRIAAUDIOSCRUBMORE M3: a click on a clip seeks, selects and sounds its frame (one render, one push); the same click
    /// again plays nothing (the tick already shown); a click on an empty track spot sounds too; no device, no render.
    #[test]
    fn striaaudioscrubmore_click_sounds() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        let (x, y) = f.layout().point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.playhead, f.state.selection), (12, Some((1, 1))));
        assert_eq!((f.played().renders, pushes(&log).len()), (1, 1));
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.played().renders, pushes(&log).len()), (1, 1), "the tick already shown");
        let (x, y) = f.layout().point(0, 22);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.playhead, f.state.selection, f.played().renders), (22, None, 2));
        assert!(!f.playing && !f.played().live);

        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = mute.layout().point(1, 12);
        mute.on(&SMessage::BrowserClick(x, y, 0));
        assert_eq!((mute.state.playhead, mute.played().renders), (12, 0));
    }

    /// STRIAAUDIOSCRUBMORE M3: a ruler press and its unmoved release sound the tick once: the release's click is refused by
    /// the tick the press already showed.
    #[test]
    fn striaaudioscrubmore_ruler_click_once() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 60.0, 70.0));
        f.on(&btn(false, 60.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders, pushes(&log).len()), (7, 1, 1));
    }

    /// STRIAAUDIOSCRUBMORE M3: a scrub step waits until the device has played three quarters of the last burst: a refused
    /// step still seeks and its paint renders `preview`; once `consumed` reaches the threshold the next step sounds; a
    /// transport change drops the gate.
    #[test]
    fn striaaudioscrubmore_gate_waits() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        assert!(f.on(&btn(true, 44.0, 70.0)));
        assert_eq!((f.state.playhead, f.played().renders), (5, 1));
        assert_eq!(f.play.scrub, Some((0, 1920)));
        log.lock().unwrap().clear();
        assert!(!f.scrub_due());
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert_eq!((f.state.playhead, f.played().renders), (15, 1), "the last snippet is not played yet");
        let _ = f.frames();
        assert_eq!(f.still().cloned(), still_at(15));
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1439]));
        assert!(!f.scrub_due(), "1439 of 1920 played");
        log.lock().unwrap().clear();
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.scrub_due(), "1440 of 1920 played");
        f.on(&SMessage::BrowserMouseMove(140.0, 70.0, 0));
        assert_eq!((f.state.playhead, f.played().renders), (17, 2));
        f.on(&btn(false, 140.0, 70.0));
        f.verb("play");
        f.verb("play");
        assert!(f.play.scrub.is_none(), "a transport change ends the gate");
    }

    /// STRIAAUDIOSCRUBMORE M3: the meter strip paints the scrub's reading while the Scrub drag lives and nothing after the
    /// release; a face without a device paints none.
    #[test]
    fn striaaudioscrubmore_meters_strip() {
        let (mut f, _) = face();
        assert!(f.meter_levels().is_empty());
        f.on(&btn(true, 44.0, 70.0));
        let lv = f.meter_levels();
        assert!(!lv.is_empty());
        assert_eq!(lv, f.meters().levels());
        f.on(&btn(false, 44.0, 70.0));
        assert!(f.meter_levels().is_empty(), "released: no strip");

        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        mute.on(&btn(true, 44.0, 70.0));
        assert!(mute.meter_levels().is_empty());
    }
}

// ---- STRIAEXPORTPRESETSMORE (LEDGER SR948): the face's picked export preset (named tail block) ----
impl Face {
    /// The `preset` word (the transport's `Preset` button): bare, it steps the picked preset through THE table
    /// (the face's table, SR9891: [`crate::nle_export::PRESETS`] then the operator's rows, in order) and back to none; `preset <name>` / `preset none` set it. The success line
    /// is the face's note (`preset web: h264 + aac crf=23 aq=10 scenecut=40`, `preset none: export's own words`, read by
    /// [`Face::message_text`] after `last_error`); an unknown name is refused on `last_error` by name, the pick unchanged.
    /// A view-only word: no undo step, the document untouched.
    pub(super) fn preset_verb(&mut self, v: &str) -> Option<bool> {
        let mut words = v.split_whitespace();
        if words.next() != Some("preset") {
            return None;
        }
        let presets: &'static [crate::nle_export::ExportPreset] = self.presets; // STRIAEXPORTPRESETUSER (SR9891): the built-ins then the operator's rows
        let next = match (words.next(), words.next()) {
            (None, _) => match self.export_preset.and_then(|p| presets.iter().position(|q| q == p)) {
                None => presets.first(),
                Some(i) => presets.get(i + 1),
            },
            (Some("none"), None) => None,
            (Some(w), None) => match crate::nle_export::preset_in(presets, w) { // STRIAEXPORTPRESETUSER (SR9891): THE lookup over the face's table
                Some(p) => Some(p),
                None => {
                    self.notes.error = Some(format!("preset: unknown preset {w} ({})", crate::nle_export::preset_words_in(presets))); // STRIAEXPORTPRESETUSER (SR9891)
                    return Some(true);
                }
            },
            (Some(_), Some(_)) => {
                self.notes.error = Some(format!("preset: usage: preset [none|{}]", crate::nle_export::preset_words_in(presets))); // STRIAEXPORTPRESETUSER (SR9891)
                return Some(true);
            }
        };
        self.export_preset = next;
        self.notes.preset = Some(match next {
            Some(p) => format!("preset {}", p.words()),
            None => "preset none: export's own words".to_string(),
        });
        Some(true)
    }
    /// The picked export preset a bare `export` takes (None: the export's own words).
    pub fn export_preset(&self) -> Option<&'static crate::nle_export::ExportPreset> {
        self.export_preset
    }
}

// ---- STRIAGRADEMORE (LEDGER SR957): the grade's keys and a summary-less reel's note (named tail block) ----
// NLE-GRADE-KEYS: KEYS binds `1`..`6` (text keys) to SR899's six grade step words; `Face::key` routes a VERBS action through
// `Face::verb`, so the keys and the buttons are ONE road, and HELP carries their phrases. NLE-GRADE-NOTE-NOSUMMARY:
// [`Face::reel_line`] reads its line through [`reel_words`], so a graded clip on a reel with nothing to say still shows its grade.


// ---- STRIALOUDNESSMORE (LEDGER SR961): the running measure on the export band (named tail block) ----

impl Face {
    /// STRIALOUDNESSMORE (SR961): the running loudness measure's done fraction (SR903's ticks done over the range's
    /// ticks, clamped to 1; 0.0 for an empty range), `None` when no measure runs. `export_frac` falls back to it, so the
    /// export's band (SR694's `paint_export`) shows the measure; a running export's reading comes first.
    pub fn loudness_frac(&self) -> Option<f64> {
        let j = self.loudness.as_ref()?;
        let done = j.watch.done.load(Relaxed);
        Some(if j.total == 0 { 0.0 } else { (done.min(j.total) as f64 / j.total as f64).min(1.0) })
    }
}

// ---- STRIAMETERSMORE (LEDGER SR962): the held peaks for the witness and the split preview's master latch click (named tail block) ----
impl Face {
    /// The meters' standing peak holds `(key, held dBFS)` (`None` the master), in hold order.
    pub fn meter_held(&self) -> Vec<(Option<usize>, f64)> {
        self.meter_hold.held()
    }
    /// A split face's preview Surface carries the master meter and its clip cap but takes no pointer message
    /// ([`Face::takes`]); a press there on the latched master's bar is taken and begins nothing (`Some(false)`), a release or
    /// click there clears the master's latch (`Some(unclipped)`). STRIAFACEBINC (LEDGER SR1311): the road is
    /// timeline_core::face's `preview_meter`; the latch is the face's (4e).
    pub(super) fn preview_meter_input(&mut self, msg: &SMessage) -> Option<bool> {
        let ev = self.event(msg);
        let mut none = |_: &EditorState| None;
        let at = self.preview_at(&mut none);
        match timeline_core::face::preview_meter(&ev, &at)? {
            timeline_core::face::Meter::Pressed => Some(false),
            timeline_core::face::Meter::Unclip => Some(self.meter_hold.unclip(None)),
        }
    }
}
#[cfg(test)]
mod striametersmore_tests {
    use super::*;
    fn clipping_face() -> Face {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }
    fn latch(face: &mut Face) {
        face.verb("play");
        face.tick();
        face.tick();
        face.verb("play");
        assert!(!face.playing);
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
    }
    /// M3: no hold, nothing held; two played ticks at +24 dB hold track 1 and the master (each at least its reading);
    /// `2 * fps` idle ticks age every hold out.
    #[test]
    fn striametersmore_held_lists_holds_in_order() {
        let mut face = clipping_face();
        assert!(face.meter_held().is_empty());
        latch(&mut face);
        let held = face.meter_held();
        let keys: Vec<Option<usize>> = held.iter().map(|h| h.0).collect();
        assert!(keys.contains(&Some(1)) && keys.contains(&None), "{held:?}");
        assert!(held.iter().all(|h| h.1 >= METER_VIEW_DB), "{held:?}");
        for _ in 0..METER_HOLD_S * 25 {
            face.tick();
        }
        assert!(face.meter_held().is_empty());
    }
    /// M3: Ctrl+Shift+M and Meta+Shift+M (BrowserKey) clear every latch and hold through `meters-reset`: no undo step,
    /// the document not dirtied; the help names both chords on the meters-reset row.
    #[test]
    fn striametersmore_reset_key_clears() {
        for k in ["Ctrl+Shift+M", "Meta+Shift+M"] {
            let mut face = clipping_face();
            latch(&mut face);
            assert_eq!(face.meter_clipped(), &[Some(1), None]);
            let (undo, dirty) = (face.state.undo_depth(), face.dirty());
            assert!(face.on(&SMessage::BrowserKey(k.into())), "{k}");
            assert!(face.meter_clipped().is_empty() && !face.meter_hold_pending(), "{k}");
            assert_eq!((face.state.undo_depth(), face.dirty()), (undo, dirty));
            assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        }
        let rows = help_rows();
        let row = rows.iter().find(|r| r.1 == help_phrase("meters-reset")).expect("a meters-reset help row");
        assert!(row.0.split(" / ").any(|k| k == "Ctrl+Shift+M") && row.0.split(" / ").any(|k| k == "Meta+Shift+M"), "{:?}", row.0);
    }
    /// M3: split 0 / 1, the master latched: a press on the preview Surface's master bar is taken and begins nothing, its
    /// release clears the master's latch only (track 1 stays), the timeline, playhead and selection unmoved; with no
    /// master latch the same press is the preview Surface's untaken pointer message it always was.
    #[test]
    fn striametersmore_split_master_latch_clicks_off() {
        let mut face = clipping_face().on_surfaces(0, 1);
        latch(&mut face);
        assert_eq!(face.meter_clipped(), &[Some(1), None]);
        let (tl, ph, sel, undo) = (face.state.timeline.clone(), face.state.playhead, face.state.selection, face.state.undo_depth());
        let (x, y) = (316.0, 10.0);
        assert!(!face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 }));
        assert!(face.dragging().is_none());
        assert!(face.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }));
        assert_eq!(face.meter_clipped(), &[Some(1)]);
        assert!(!face.on(&SMessage::BrowserClick(x, y, 0)), "no master latch: the preview Surface takes no click");
        assert_eq!((&face.state.timeline, face.state.playhead, face.state.selection, face.state.undo_depth()), (&tl, ph, sel, undo));
        assert!(!face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 }));
        assert!(face.dragging().is_none());
    }
}
// ---- STRIATHUMBNAILSMORE (LEDGER SR949): a wide video clip's filmstrip and tail stills (named tail block) ----
// STRIAKTHUMBS (SR9019): SR949's `Thumbs::fill_strip` rule (a wide body's filmstrip and tail tiles after every head, a body
// starting left of the canvas asking its head first) is timeline_core view.rs `thumb_want`'s second pass; `Thumbs::fill`
// loops over it. Owed: NLE-THUMBNAILS-STRIP-CACHE; NLE-THUMBNAILS-RATE BUILT by SR9952 (SR829's `src_at` in `head_tiles`; its tail by SR10084; a reversed strip in played order by SR10154).
// ---- STRIAROLLMORE (LEDGER SR954): the roll tool — a face mode that turns the trim-handle drag into a roll (named tail block) ----
// Every gesture on the selected clip's edge zone is taken (none = trim, Alt = no snap, Ctrl / Cmd = slide, Shift = ripple,
// Shift + Ctrl / Cmd = slip), so the roll drag is a TOOL: `roll-tool` (a VERBS word, the `r` key, stria-view's Roll tool
// button) toggles it; while on, `press` hands the begun drag to timeline_core's `Drag::rolled`, so a trim-handle drag whose
// cut has a butted neighbour commits ONE `EditorState::roll_selected` (SR851's op) on release. The word is view-only: no
// undo step, the document stays clean; a live drag is dropped uncommitted. While on, the message line names the tool after
// the export line (default off: every golden is unchanged). Owed: NLE-ROLL-TOOL-KERNEL, NLE-ROLL-TOOL-PAINT.


impl Face {
    /// The roll tool is on.
    pub fn roll_tool(&self) -> bool {
        self.core.roll_tool
    }
    /// The message line's note while the tool is on ([`ROLL_TOOL_NOTE`]).
    pub(super) fn roll_tool_note(&self) -> Option<String> {
        timeline_core::face::notes::roll_tool_note(&self.core) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIATCMORE (LEDGER SR964): the readout reads the time base (named tail block) ----
// `Timeline::fps` is `Some` only for a `1/n` base, so a 30000/1001 timeline read at the fallback 25 fps. An NTSC base
// `1001/(k*1000)` reads at its real rate: timecode drop-frame for k 30 / 60 (`edl::timecode_drop`), non-drop at k otherwise
// (23.976 at 24); frames the tick count; seconds `t * 1001 / den`. Every other base is `tc_text` as before (byte-identical).
// Owed: NLE-TC-DROPFRAME-MODEL (no road builds a 1001 timeline; the EDL refuses drop-frame), NLE-TC-DROPFRAME-RULER.

// STRIAKTC (SR9018): `tc_text_tb` lives in timeline_core::view now (re-exported at the SR872 block).

#[cfg(test)]
mod striatcmore_tests {
    use super::*;
    use timeline_core::Timebase;

    /// NTSC bases read drop-frame (30, 60) or non-drop (24) at the real rate; a 1/n base and any other base are `tc_text`.
    #[test]
    fn striatcmore_tc_text_tb_units() {
        let ntsc = Timebase { num: 1001, den: 30000 };
        assert_eq!(tc_text_tb(1800, ntsc, 25, TcUnit::Timecode), "00:01:00;02");
        assert_eq!(tc_text_tb(1800, ntsc, 25, TcUnit::Frames), "1800");
        assert_eq!(tc_text_tb(1800, ntsc, 25, TcUnit::Seconds), "60.06 s");
        assert_eq!(tc_text_tb(3600, Timebase { num: 1001, den: 60000 }, 25, TcUnit::Timecode), "00:01:00;04");
        assert_eq!(tc_text_tb(48, Timebase { num: 1001, den: 24000 }, 25, TcUnit::Timecode), "00:00:02:00");
        assert_eq!(tc_text_tb(-3, ntsc, 25, TcUnit::Timecode), "00:00:00;00");
        for u in [TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds] {
            assert_eq!(tc_text_tb(312, Timebase { num: 1, den: 25 }, 25, u), tc_text(312, 25, u));
            assert_eq!(tc_text_tb(312, Timebase { num: 1, den: 1000 }, 25, u), tc_text(312, 25, u), "any other base: the fallback");
        }
    }
}
// ---- STRIASLIPVIEWMORE (LEDGER SR946): the slide drag's cuts, the word slips' hold, the witness size (named tail block) ----
// Three new SOURCES of SR858's one pair (`Face::slip_refresh`: its render through `preview`, its cache, its throttle and the
// serve clock unchanged). A Ctrl / Cmd Slide drag (`DragKind::Slide`, `Drag::shown` valid, a video track) shows the two
// frames a slide moves: the butted previous clip's new last frame (left) and the butted next clip's new first frame (right);
// a side with no butted neighbour stays FIELD, neither: no pair. A word slip / slide (`slip-` .. `slide+10`, the keys and
// buttons, through `Face::verb`'s one arm) holds its pair of the selected clip until the next action: the hold is a
// snapshot condition (`slipmore_hold_check`), dropped with its pair when a drag is live, the face plays, or the timeline,
// playhead or selection differ from the snapshot; zoom, hover, resize, the help and a refused word leave it. Only `slip` /
// `slide` words hold (a sibling's `roll` words through the same arm hold nothing). The witness reads the pair's size
// (stria-view `slip_json`). Owed: NLE3E-SLIP-VIEW-ASYNC, NLE3E-SLIP-VIEW-KERNEL, NLE3E-SLIP-VIEW-TIMECODE, NLE3E-SLIDE-VIEW-FOUR.
/// STRIASLIPVIEWMORE (SR946): the state a word slip / slide left, its pair shown while the face still stands there.
pub(super) struct SlipHold {
    slide: bool,
    timeline: Timeline,
    playhead: i64,
    selection: Option<(usize, usize)>,
}
impl Face {
    /// STRIASLIPVIEWMORE (SR946): a slip / slide word through THE dispatch (`slipslide_word` onto `EditorState::verb`, one
    /// commit); on Ok a `slip` / `slide` word holds its pair (a refused word leaves the state and any hold as they were).
    pub(super) fn slip_word(&mut self, v: &str) -> Result<(), EditError> {
        let r = slipslide_word(v).and_then(|w| self.state.verb(&w)).unwrap_or(Err(EditError::NoClip));
        let slide = v.starts_with("slide");
        if r.is_ok() && (slide || v.starts_with("slip")) {
            self.slip_hold = Some(SlipHold { slide, timeline: self.state.timeline.clone(), playhead: self.state.playhead, selection: self.state.selection });
        }
        r
    }
    /// STRIASLIPVIEWMORE (SR946): the next action ends a hold: a live drag, playing, or a timeline / playhead / selection
    /// other than the hold's drops it and its pair.
    pub(super) fn slipmore_hold_check(&mut self) {
        let st = &self.state;
        let stale = self.slip_hold.as_ref().is_some_and(|h| self.core.drag.is_some() || self.playing || h.playhead != st.playhead || h.selection != st.selection || h.timeline != st.timeline);
        if stale {
            self.slip_hold = None;
            self.slip_view = None;
        }
    }
    /// STRIASLIPVIEWMORE (SR946): a word slip / slide's pair is held (until the next action).
    pub fn slip_held(&self) -> bool {
        self.slip_hold.is_some()
    }
}
/// STRIASLIPVIEWMORE (SR946): the pair's clip besides SR858's Slip drag: a valid Slide drag's shown clip, or with no drag a
/// held word's selected clip; a video track only. The key is SR858's `(track, idx, clip)`.
pub(super) fn slipmore_target<'a>(drag: Option<Drag>, shown: Option<&'a EditorState>, hold: Option<&SlipHold>, st: &'a EditorState) -> Option<((usize, usize, Clip), &'a Timeline)> {
    let (track, idx, tl) = match (drag, shown, hold) {
        (Some(d), Some(s), _) if d.kind == DragKind::Slide => (d.track, d.idx, &s.timeline),
        (None, _, Some(_)) => {
            let (t, i) = st.selection?;
            (t, i, &st.timeline)
        }
        _ => return None,
    };
    let c = *tl.tracks.get(track).filter(|t| t.kind == Kind::Video)?.clips.get(idx)?;
    Some(((track, idx, c), tl))
}
/// STRIASLIPVIEWMORE (SR946): the pair shows a slide's cuts (a Slide drag, or a held `slide` word), else a slip's edges.
pub(super) fn slipmore_slide(drag: Option<Drag>, hold: Option<&SlipHold>) -> bool {
    drag.map_or(hold.is_some_and(|h| h.slide), |d| d.kind == DragKind::Slide)
}
/// STRIASLIPVIEWMORE (SR946): the pair's two cells, each a one-clip timeline ([`slip_clip_timeline`]) and the tick to show.
/// A slip: clip `idx`'s first (`at`) and last (`end - 1`) frame. A slide: the butted previous clip's last frame and the
/// butted next clip's first; a side with no butted neighbour is `None`; neither: `None` (no pair).
pub(super) fn slip_cells(tl: &Timeline, track: usize, idx: usize, slide: bool) -> Option<[Option<(Timeline, i64)>; 2]> {
    if !slide {
        let (one, c) = slip_clip_timeline(tl, track, idx)?;
        return Some([Some((one.clone(), c.at)), Some((one, c.end() - 1))]);
    }
    let tr = tl.tracks.get(track)?;
    let c = *tr.clips.get(idx)?;
    let prev = idx.checked_sub(1).filter(|&i| tr.clips[i].end() == c.at).and_then(|i| slip_clip_timeline(tl, track, i)).map(|(one, p)| (one, p.end() - 1));
    let next = tr.clips.get(idx + 1).filter(|n| n.at == c.end()).and_then(|_| slip_clip_timeline(tl, track, idx + 1)).map(|(one, n)| (one, n.at));
    (prev.is_some() || next.is_some()).then_some([prev, next])
}
#[cfg(test)]
mod striaslipviewmore_tests {
    use super::*;
    /// The cell's (clip, tick): the one clip its timeline holds and the tick it shows.
    fn cell(c: &Option<(Timeline, i64)>) -> Option<(Clip, i64)> {
        c.as_ref().map(|(one, t)| {
            assert_eq!((one.tracks.len(), one.tracks[0].clips.len()), (1, 1), "a one-clip timeline");
            (one.tracks[0].clips[0], *t)
        })
    }
    /// Rule: a slip's cells are the clip's own first and last frame; a slide's are the butted neighbours' moving edges (a
    /// side with no butted neighbour None, neither None).
    #[test]
    fn striaslipviewmore_slip_cells_kats() {
        let (mut tl, _src) = synth_fixture();
        let (a, b) = (tl.tracks[0].clips[0], tl.tracks[0].clips[1]);
        let s = slip_cells(&tl, 0, 1, false).expect("slip cells");
        assert_eq!((cell(&s[0]), cell(&s[1])), (Some((b, 10)), Some((b, 19))));
        let s = slip_cells(&tl, 0, 1, true).expect("A butts B");
        assert_eq!((cell(&s[0]), cell(&s[1])), (Some((a, 9)), None), "A@25 is not butted to B's end 20");
        assert!(slip_cells(&tl, 0, 2, true).is_none(), "A@25 butts nothing");
        tl.tracks[0].clips[2].at = 20;
        let n = tl.tracks[0].clips[2];
        let s = slip_cells(&tl, 0, 1, true).expect("both butted");
        assert_eq!((cell(&s[0]), cell(&s[1])), (Some((a, 9)), Some((n, 20))));
        assert!(slip_cells(&tl, 0, 9, false).is_none() && slip_cells(&tl, 0, 9, true).is_none(), "no clip");
    }
}
// ---- STRIAAUTOSAVEMORE (LEDGER SR972): the kept autosave offered at open (named tail block) ----
// At open (`with_doc`), after SR883's offer, SR913's kept `<stem>.autosave.1.edl` strictly newer than the document (the
// rename keeps the original autosave's mtime: an older session's autosave declined and the document never saved after
// it) is offered on the same message row, naming SR933's word `recover 1`. Nothing is read or applied here. A standing
// message that is not SR883's offer is never replaced. `autosave_newer` is the one mtime rule (SR883's offer reads it).
// Owed: NLE-HOST-AUTOSAVE-KERNEL (the kernel Player's face).

/// STRIAAUTOSAVEMORE (SR972): the autosave file of `generation` beside `doc` ([`autosave_generation_path`]) is strictly
/// newer than `doc`; false when either is missing or the generation is refused.
pub fn autosave_newer(doc: &std::path::Path, generation: usize) -> bool {
    let Ok(path) = autosave_generation_path(doc, generation) else { return false };
    let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified());
    match (modified(&path), modified(doc)) {
        (Ok(a), Ok(d)) => a > d,
        _ => false,
    }
}

impl Face {
    /// STRIAAUTOSAVEMORE (SR972): offer the kept autosave newer than the document: its own line, or appended to SR883's
    /// offer (`...; <kept> too: the word recover 1 loads it`); any other standing note is left alone.
    pub(super) fn offer_kept_autosave(&mut self) {
        let Some(doc) = self.doc_path.clone() else { return };
        if !autosave_newer(&doc, 1) {
            return;
        }
        let name = |p: &std::path::Path| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
        let keep = autosave_keep_path(&doc);
        let line = match self.notes.note.take() { // STRIAFACENOTEAUTOSAVE (SR10053): the offer rides the note
            None => format!("autosave: {} is newer than {}; the word recover 1 loads it", name(&keep), name(&doc)),
            Some(offer) if autosave_newer(&doc, 0) => format!("{offer}; {} too: the word recover 1 loads it", name(&keep)), // STRIAFACENOTEAUTOSAVE (SR10053): SR883's offer stands by the mtime rule, never by its wording
            Some(other) => other,
        };
        self.notes.set(Some(line)); // STRIAFACENOTEAUTOSAVE (SR10053): the offer is the face note
    }
}
// ---- STRIAEXPORTQUEUEMORE (LEDGER SR971): the queue's range / audio on the list, the Esc and running counts (named tail block) ----
// SR932's `export-list` entry names the request's marked range (` ticks <a>..<b>`, `ticks_note`) and its audio word when not
// the default `wav` (`nle_export::audio_word`), so SR932's plain lines are unchanged. Esc (`cancel_export`) drops the waiting
// requests through `drop_queue_on_cancel`, which names them `export: cancelling (dropped <n> waiting)` (none waiting: no
// message, as before); the cancel line replaces it when the job is reported, as SR914's skipping line. The running row
// (`message_text`) carries ` (<n> waiting)` after the cloud's unchanged `job_line` while requests wait. Face thread only.
// Owed: NLE5D-EXPORT-QUEUE-ESC-GTK (a GTK `Shift+Escape` alias: a new key).

/// STRIAEXPORTQUEUEMORE (SR971): an `export-list` entry's tail after `<name> <fmt>`: ` ticks <a>..<b>` for a marked range,
/// then ` <audio>` when the audio is not the default `wav`; empty for a whole-timeline `wav` request.
pub(super) fn list_entry_note(r: &ExportRequest) -> String {
    let audio = if r.audio == AudioOut::Wav { String::new() } else { format!(" {}", crate::nle_export::audio_word(&r.audio)) };
    format!("{}{audio}", ticks_note(&r.range))
}

impl Face {
    /// Esc's queue arm: drop the waiting requests; when any were dropped the message line names them
    /// (`export: cancelling (dropped <n> waiting)`).
    pub(super) fn drop_queue_on_cancel(&mut self) {
        let n = self.export_queue.len();
        self.export_queue.clear();
        if n > 0 {
            self.notes.error = Some(format!("export: cancelling (dropped {n} waiting)"));
        }
    }
    /// The running row's waiting count: ` (<n> waiting)` while requests wait, else empty.
    pub(super) fn waiting_note(&self) -> String {
        timeline_core::face::notes::waiting_note(self.export_queue.len()) // STRIAFACENOTES (SR1322): timeline_core::face's text; the queue is this face's job
    }
}
// ---- STRIACROPMORE (LEDGER SR960): the crop drag on the preview picture and its routing (named tail block) ----
// NLE-CROP-DRAG on the face: `Face::on`'s first line hands every message here first. A press on the preview picture's edge
// (the split face's preview Surface, or an unsplit face's preview band through `takes`) begins timeline_core's
// `view::CropDrag` over the layout the face paints that band with (`layout_for(..).with_message(..)`) and the preview still's
// size (`self.still`, else ONE `preview` call: THE frame road); while live, that Surface's moves update it, its release
// commits ONCE (`CropDrag::finish`: `EditorState::crop_set`; a refusal on the message row as `crop-drag: <e>`), Escape drops
// it; the one-Surface face keeps its `pointer` through them as `press` / `release` do. Anything else (no drag, a press off
// the edge, the help shown) returns `None`: the old road, unchanged. At the fold this call follows SR962's meter click on
// the same `Face::on` line (both ahead of `takes` for the preview Surface).
// NLE-CROP-KEYS: `Alt+l` / `Alt+Shift+L` (t, r, b) are KEYS rows onto SR900's `crop-<side>±` words through `Face::key`'s
// one `Face::verb` road (GTK names; AppKit forwards no Option chord: NLE-CROP-KEYS-MAC owed).

impl Face {
    /// STRIACROPMORE (SR960): the live crop drag on the preview picture.
    pub fn crop_dragging(&self) -> Option<&view::CropDrag> {
        self.core.crop_drag.as_ref()
    }
    /// The crop drag's messages (`Some(repaint)`); `None` hands the message on to [`Face::on`]'s road. STRIAFACEBINC (LEDGER
    /// SR1311): the road is timeline_core::face's `crop`; this performs its answer (the refusal's text).
    pub(super) fn crop_drag_on(&mut self, msg: &SMessage) -> Option<bool> {
        let r = self.picture_road(msg, timeline_core::face::crop)?;
        Some(match r {
            timeline_core::face::Pictured::Moved(r) => r,
            timeline_core::face::Pictured::Done { result, .. } => {
                if let Err(e) = result {
                    self.notes.error = Some(format!("crop-drag: {e}"));
                }
                true
            }
            timeline_core::face::Pictured::Escaped(d) => {
                if d.noted { self.notes.set(None); } // STRIATRACKORDERDRAGESCMORE (SR10040): the Escape this road takes drops a held header too, its live note with it
                true
            }
            timeline_core::face::Pictured::Began => true,
        })
    }
}
// ---- STRIAUNDOMORE (LEDGER SR973): pick an undo step on the history line (named tail block) ----
// The history words (SR876 `history`, SR912 `history <n>`) also hold their line in `Face.note`, which `message_text` reads
// after `last_error`, so the line stays on the message row after `serve` takes `last_error`. While the row shows that line
// (labels on, the whole layout), a press (a click on a click-only surface) on an entry `<p> <word>` runs SR934's one jump
// road, `undo <depth + 1 - p>`: back to before that entry, named on the message line. A press on the row off any entry is
// taken and changes nothing. The next key / text / Input / select-all, or a press or click elsewhere, clears the note and
// runs as before; moves, releases, scroll, zoom, resize and every other message keep it. Owed: NLE-UNDO-PICK-SPLIT (split
// mode: the row is on the preview Surface the face does not take), NLE-UNDO-PICK-REDO (the line lists undo entries only).
impl Face {
    /// STRIAUNDOMORE (SR973): a pick on the noted history line (`Some(true)`), a press on the row off any entry
    /// (`Some(false)`), an input that clears the note (then [`Face::on`] as before, `Some(true)`); `None`: no note, or a
    /// message that keeps it. STRIAFACEBINC (LEDGER SR1311): the pointer pick is timeline_core::face's `history`; the clear on
    /// the face's word, a key and select-all, and the re-offer, stay here (4c: the history note's state).
    pub(super) fn history_pick(&mut self, msg: &SMessage) -> Option<bool> {
        self.notes.note.as_deref().filter(|n| timeline_core::face::is_history_note(n))?; // SR9837 COMPOSED: only the history note (never SR9079's watch note); the core's one rule, asked first so no other message builds the pick's facts
        let p = self.history_road(msg, false)?; // STRIAFACEHISTORY (LEDGER SR1318): the note guard (SR9837 COMPOSED: only the history note, never SR9079's watch note), the pick and the clear on the word / a key / select-all are timeline_core::face's `history`
        self.history_picked(msg, p)
    }
    /// STRIAFACEBINC (LEDGER SR1311): one history pick road with the face's facts: the note, whether the message row shows it,
    /// the history line's redo separator and the face's font hit (`preview`: the split preview's `face::preview_history`, else
    /// `face::history`).
    pub(super) fn history_road(&mut self, msg: &SMessage, preview: bool) -> Option<timeline_core::face::Picked> {
        let ev = self.event(msg);
        let text = self.notes.note.clone();
        let shown = text.is_some() && self.message_text() == text;
        let mut none = |_: &EditorState| None;
        let at = self.preview_at(&mut none);
        let labels = &self.labels;
        let hit = |t: &str, x: f32| labels.as_ref().map_or(0, |s| s.shape(t).hit(t, x));
        let note = timeline_core::face::Note { text: text.as_deref(), shown, sep: REDO_SEP, hit: labels.as_ref().map(|_| &hit as &dyn Fn(&str, f32) -> usize) };
        match preview {
            true => timeline_core::face::preview_history(&ev, &mut self.core, &self.state, &at, &note),
            false => timeline_core::face::history(&ev, &mut self.core, &self.state, &at, &note),
        }
    }
    /// STRIAFACEBINC (LEDGER SR1311): perform a history pick: an entry runs `undo <k>` / `redo <q>` (the note goes), off an
    /// entry is taken, a press off the row clears the note and re-offers the message.
    pub(super) fn history_picked(&mut self, msg: &SMessage, p: timeline_core::face::Picked) -> Option<bool> {
        match p {
            timeline_core::face::Picked::Undo(k) => {
                self.notes.clear();
                self.verb(&format!("undo {k}"));
                Some(true)
            }
            timeline_core::face::Picked::Redo(q) => {
                self.notes.clear();
                self.verb(&format!("redo {q}")); // STRIAUNDOTHREE (SR9027)
                Some(true)
            }
            timeline_core::face::Picked::Off => Some(false),
            timeline_core::face::Picked::Clear => {
                self.notes.clear(); // STRIAFACENOTES (SR1320): the ONE clear (timeline_core::face::NoteState)
                self.on(msg);
                Some(true)
            }
        }
    }
}

// ---- STRIAGAPSMORE (LEDGER SR969): the Close All button word and the `close-gaps sync` message row (named tail block) ----
// `close-all` (VERBS, the Close All button) is the one argument word `close-gaps all` (SR929's note and refusal unchanged);
// `close-gaps sync` rides timeline_core's ONE verb dispatch (one commit, every track moving alike) and follows SR909's note
// rule: a refusal is `close-gaps sync: <why>`, and `close-gaps sync: closed 2 gaps, removed 2 fades` only when a fade went.
impl Face {
    /// The `close-all` / `close-gaps sync` words with their notes; `None` for any other word.
    pub(super) fn gaps_more_note_verb(&mut self, v: &str) -> Option<bool> {
        if !v.split_ascii_whitespace().eq(["close-gaps", "sync"]) {
            return None;
        }
        let fades = |tl: &Timeline| tl.tracks.iter().map(|k| k.transitions.len()).sum::<usize>();
        let (gaps, before) = (self.state.timeline.sync_gaps().len(), fades(&self.state.timeline));
        match self.state.verb(v) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note("close-gaps sync", &e)),
            Some(Ok(())) => {
                let gone = before.saturating_sub(fades(&self.state.timeline));
                if let Some(n) = timeline_core::face::notes::close_gaps_note("close-gaps sync", gaps, gone) {
                    self.notes.set(Some(n)); // STRIAGAPSTHREE (SR9028): a success line is a note; STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)
    }
}

// ---- STRIAGAPSTHREE (LEDGER SR9028): the face note, the Close Sync button word, the `close-gaps keep` note (named tail block) ----
// `Face.note` (SR990's settled shape) is read by `message_text` after `last_error` (an error wins) and before the export and
// reel lines; `serve` and the witness never take it, so a gap success line stands across repaints until the next acting input
// clears it. `close-sync` (VERBS, the Close Sync button) is the one argument word `close-gaps sync`; `close-gaps keep` rides
// timeline_core's ONE verb dispatch (one commit): a refusal is `close-gaps keep: <why>` on last_error, and the note
// `close-gaps keep: closed 1 gap, kept 1` stands only when a faded gap stayed open.
impl Face {

    /// The `close-sync` / `close-gaps keep` words with their notes; `None` for any other word.
    pub(super) fn gaps_three_note_verb(&mut self, v: &str) -> Option<bool> {
        if !v.split_ascii_whitespace().eq(["close-gaps", "keep"]) {
            return None;
        }
        let track = self.state.selection.map(|(t, _)| t);
        let gaps = |tl: &Timeline| track.map_or(0, |t| tl.gap_count(t));
        let before = gaps(&self.state.timeline);
        match self.state.verb(v) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note("close-gaps keep", &e)),
            Some(Ok(())) => {
                let kept = gaps(&self.state.timeline);
                if let Some(n) = timeline_core::face::notes::close_gaps_keep_note(before.saturating_sub(kept), kept) {
                    self.notes.set(Some(n)); // STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)

    }
}
// ---- STRIAPERFMORE (LEDGER SR974): the preview key on the video projection, seeded by a one-tick played render (named tail block) ----
// SR918's key compared the whole timeline, so an audio-only edit re-rendered the unchanged video still, and a taken played
// still dropped the key, so the first idle paint after a played tick (a stop, a select, a hover) re-rendered the frame it had
// just shown. `preview` renders only the video projection of the timeline ([`video_of`], its one copy): a whole-timeline miss
// at the same playhead whose projection equals the key's keeps the still. A rate-1 played render is `preview`'s frame for the
// timeline the tick read (the NLEPLAYAUDIO pins), so a taken one-tick still seeds the key with THAT timeline (an edit made
// between the tick and its paint then misses on the next paint); a shuttle's still (tick end-1, tagged ph) seeds nothing.
// Owed: NLE-PERF-PREVIEW-SCALE, NLE-PERF-DAMAGE, NLE-PERF-LABEL-STRING, NLE-PERF-HELP-COLS.

/// STRIAPERFMORE (SR974): the timeline `preview` renders: `tl` with its video tracks only.
pub(super) fn video_of(tl: &Timeline) -> Timeline {
    let mut video = tl.clone();
    video.tracks.retain(|tr| tr.kind == Kind::Video);
    video
}

impl PreviewCache {
    /// STRIAPERFMORE (SR974): true when the key is at `t` and its video projection is `tl`'s (the still is the one a render
    /// would give); the key then becomes `(tl, t)` so the next paint is the whole-timeline hit.
    pub(super) fn video_hit(&mut self, tl: &Timeline, t: i64) -> bool {
        let Some((k, kt)) = self.key.as_ref() else { return false };
        if *kt != t || video_of(k) != video_of(tl) {
            return false;
        }
        self.key = Some((tl.clone(), t));
        true
    }
    /// STRIAPERFMORE (SR974): a played render of `tl` over `ph..end`: its (timeline, playhead) when it rendered one tick,
    /// else none (a shuttle's still is not `preview`'s at `ph`).
    pub(super) fn played(&mut self, tl: &Timeline, ph: i64, end: i64) {
        self.played = (end == ph + 1).then(|| (tl.clone(), ph));
    }
}

#[cfg(test)]
mod striaperfmore_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false)
    }

    fn pixels(blits: Vec<SMessage>) -> Vec<u8> {
        match blits.into_iter().last() {
            Some(SMessage::SurfaceBlit { pixels, .. }) => pixels,
            _ => panic!("a blit"),
        }
    }

    /// STRIAPERFMORE M3: an audio-only edit keeps the still; a video edit renders.
    #[test]
    fn striaperfmore_audio_edit_keeps_still() {
        let mut f = face();
        f.state.playhead = 3;
        f.frames();
        assert_eq!(f.preview_renders(), 1);
        assert_eq!(f.state.timeline.tracks[1].kind, Kind::Audio);
        f.state.timeline.tracks[1].clips.pop();
        f.frames();
        f.frames();
        assert_eq!(f.preview_renders(), 1, "an A1 edit: the video projection is unchanged");
        let want = preview(&f.state.timeline, &f.sources, 3).expect("renders");
        assert_eq!(f.still().cloned(), want);
        f.state.timeline.tracks[0].clips.pop();
        f.frames();
        assert_eq!(f.preview_renders(), 2, "a V1 edit renders");
    }

    /// STRIAPERFMORE M3: a taken one-tick played still seeds the key: the stopped repaint renders nothing and paints the bytes
    /// a fresh face paints.
    #[test]
    fn striaperfmore_played_tick_seeds_key() {
        let mut f = face();
        assert!(f.verb("play"));
        assert!(f.tick());
        f.frames();
        assert_eq!(f.preview_renders(), 0, "the paint took the played still");
        assert!(f.verb("play"));
        assert!(!f.playing);
        let got = pixels(f.frames());
        assert_eq!(f.preview_renders(), 0, "the seeded key holds");
        assert_eq!(f.state.playhead, 0);
        let want = preview(&f.state.timeline, &f.sources, 0).expect("renders");
        assert_eq!(f.still().cloned(), want);
        let mut fresh = face();
        assert_eq!(got, pixels(fresh.frames()));
    }

    /// STRIAPERFMORE M3: a shuttle's still seeds nothing, and an edit between a tick and its paint misses on the next paint.
    #[test]
    fn striaperfmore_shuttle_and_stale_do_not_seed() {
        let mut f = face();
        f.on(&SMessage::BrowserText("l".into()));
        f.on(&SMessage::BrowserText("l".into()));
        assert_eq!((f.playing, f.rate), (true, 2));
        assert!(f.tick());
        f.frames();
        f.frames();
        assert_eq!(f.preview_renders(), 1, "a rate-2 still is not preview's: the next paint renders");

        let mut g = face();
        assert!(g.verb("play"));
        assert!(g.tick());
        g.state.timeline.tracks[0].clips.remove(0);
        g.frames();
        assert_eq!(g.preview_renders(), 0, "the taken still, as before");
        g.frames();
        assert_eq!(g.preview_renders(), 1, "the seeded key is the timeline the tick read");
        let want = preview(&g.state.timeline, &g.sources, g.state.playhead).expect("renders");
        assert_eq!(g.still().cloned(), want);
    }
}
