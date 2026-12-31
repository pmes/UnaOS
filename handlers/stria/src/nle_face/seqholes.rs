// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 11826-12826,
//! the blocks STRIASEQHOLES to STRIASEQRELINK, moved whole.

use super::*;

// ---- STRIASEQHOLES (LEDGER SR9137): the `seq-holes` word on the selected clip's sequence reel (named tail block) ----
// `seq-holes [hold|refuse]` sets the selected clip's image-sequence reel hole policy (bare: toggles; the Holes button): under
// hold the render shows the nearest present file for a missing one (nle.rs `Seq::present`), under refuse (the default) a
// missing file is refused by name. timeline_core commits it in ONE step (`EditorState::set_seq_holes`), so undo restores it
// and the face reads dirty; the save writes `* UNA SEQHOLES`; the reel line names ` holes hold`. Refusals ride `last_error`
// as `seq-holes: <why>`. Not an `EditorState::verb` word: the kernel Player opens no sequence.
impl Face {
    /// STRIASEQHOLES (SR9137): the `seq-holes` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    pub(super) fn seqholes_verb(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("seq-holes") {
            return None;
        }
        let (arg, extra) = (w.next(), w.next());
        if let Err(e) = self.seqholes(arg, extra.is_some()) {
            self.notes.error = Some(format!("seq-holes: {e}"));
        }
        Some(true)
    }
    /// STRIASEQHOLES: the word's work: nothing selected `EditError::NoClip`'s text; else `<reel>: <why>` for a second
    /// argument, a reel that is no sequence, or a word other than `hold` / `refuse`.
    fn seqholes(&mut self, arg: Option<&str>, extra: bool) -> Result<(), String> {
        let c = self.state.selected().ok_or_else(|| EditError::NoClip.to_string())?;
        let name = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone());
        if extra {
            return Err(format!("{name}: one policy word"));
        }
        if !self.sources.is_seq(c.src) {
            return Err(format!("{name}: not an image sequence"));
        }
        let now = self.state.timeline.source(c.src).is_some_and(|s| s.seq_holes);
        let hold = match arg {
            None => !now,
            Some("hold") => true,
            Some("refuse") => false,
            Some(a) => return Err(format!("{name}: \"{a}\" is not hold or refuse")),
        };
        self.state.set_seq_holes(c.src, hold).map_err(|e| format!("{name}: {e}"))
    }
}
// ---- STRIAOPACITYDRAGDEL (LEDGER SR9138): a Shift-click on an opacity point removes it (named tail block) ----
// The unmoved release of a Shift press on a point of the selected video clip's painted opacity curve (timeline_core's
// `Drag::opacity_key_removal`) is ONE `set_selected_opacity_keys` of the points without it; the NOTE reads `opacity key
// cleared at <tick>` (the `opacity-unkey` word's own note, SR9048; the point's timeline tick, `Clip::key_at`: SR10017); a refusal stays `drag:
// <EditError>` on `last_error`.
impl Face {
    /// The note of a Shift-click's opacity point removal (`face::release`'s `OpacityDel`, committed or refused; STRIAFACEDRAG SR1308).
    pub(super) fn opacity_key_del_note(&mut self, c: timeline_core::Clip, s: i64, r: Result<(), EditError>) -> bool {
        match timeline_core::face::notes::opacity_key_del_said(&c, s, &r) { // STRIAFACENOTES (SR1320): timeline_core::face's text; STRIAOPACITYUNKEYNOTERATE (SR10017): the tick that shows the point
            Said::Note(n) => self.notes.set(Some(n)),
            Said::Error(e) => self.notes.error = Some(e),
        }
        true
    }
}
// ---- STRIASOURCESCRUBMORE (LEDGER SR9149): a refused source scrub step is retried over the reel; the meter strip shows a source scrub (named tail block) ----
// A source scrub step SR947's gate refused is recorded in `PlayAudio::scrub_retry` tagged Source (STRIASOURCESCRUBORDER; never compared with the
// timeline playhead) by STRIASOURCESCRUB's `source_scrub_burst`. On the face clock, with no timeline record pending,
// STRIAAUDIOSCRUBNEXT's `scrub_retry_tick` hands over to [`Face::source_retry_tick`], which runs that SAME retry tick over
// the reel (`on_source_reel`), where the playhead is the source tick: one retry rule, two records. `scrub_pending` counts
// it, a transport change drops it, unload drops it on the next tick. SR947's `scrub_metered` also counts a live source scrub.

impl Face {
    /// One face clock tick of a refused source step: SR988's `scrub_retry_tick` over the reel with the source's record as
    /// its own (dropped when playing or the source playhead moved off it, kept until the device drained, else sounded);
    /// what it leaves recorded stays the source's. Nothing owed or nothing loaded: false (the record dropped).
    pub(super) fn source_retry_tick(&mut self) -> bool {
        let Some(owed) = into_reel(self.play.scrub_retry.take()) else { return false }; // STRIASOURCESCRUBORDER (SR9162): the Source-tagged record, re-tagged for the reel
        let Some((r, _)) = self.on_source_reel(|f| {
            f.play.scrub_retry = Some(owed);
            f.scrub_retry_tick()
        }) else {
            return false;
        };
        self.play.scrub_retry = out_of_reel(self.play.scrub_retry.take()); // STRIASOURCESCRUBORDER (SR9162): what it leaves stays the source's
        r
    }
}

#[cfg(test)]
mod striasourcescrubmore_tests {
    use super::playaudio_tests::{Ev, face, still_at};
    use super::*;

    fn btn(down: bool, x: f64, y: f64) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B loaded, a strip press sounds tick 5; with the device not drained the move to 25 is refused and owed as the SOURCE
    /// tick (the timeline's record empty).
    fn refused_at_25() -> (Face, std::sync::Arc<std::sync::Mutex<Vec<Ev>>>) {
        let (mut f, log) = face();
        assert!(f.verb("source B"));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        log.lock().unwrap().clear();
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0)));
        assert_eq!((at(&f), f.played().renders), (Some(5), 1));
        log.lock().unwrap().clear();
        assert!(f.on(&SMessage::BrowserMouseMove(160.0, 2.0, 0)));
        assert_eq!((at(&f), f.played().renders), (Some(25), 1), "refused: the last snippet is not played yet");
        assert_eq!(f.play.scrub_retry, Some((25, ScrubHead::Source))); // STRIASOURCESCRUBORDER (SR9162): the one tagged record
        assert!(f.scrub_pending());
        (f, log)
    }

    /// A clock tick before the drain keeps the source's record, the tick after sounds it (one render) and the paint takes
    /// the reel's frame at the source tick; the timeline playhead, undo and transport stay.
    #[test]
    fn striasourcescrubmore_retry_sounds() {
        let (mut f, log) = refused_at_25();
        assert!(!f.tick(), "not drained yet");
        assert_eq!((f.played().renders, f.play.scrub_retry), (1, Some((25, ScrubHead::Source)))); // STRIASOURCESCRUBORDER (SR9162): the one tagged record
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.tick());
        assert_eq!((at(&f), f.played().renders), (Some(25), 2));
        assert!(!f.scrub_pending());
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "the paint took the retried still");
        let want = preview(&f.state.source_reel().unwrap(), &f.sources, 25).unwrap();
        assert_eq!(f.still().cloned(), want, "B's frame 25");
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.playing), (0, 0, false));
        assert!(f.on(&btn(false, 160.0, 2.0)));
    }

    /// The source playhead moved off the owed tick drops it at the next tick; unload drops it; a transport change drops it.
    #[test]
    fn striasourcescrubmore_retry_dropped() {
        let (mut f, log) = refused_at_25();
        assert_eq!(f.state.source_seek(3), Ok(()));
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(!f.tick());
        assert!(!f.scrub_pending());
        assert_eq!(f.played().renders, 1);

        let (mut f, log) = refused_at_25();
        assert!(f.verb("unload"));
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(!f.tick());
        assert!(!f.scrub_pending(), "unloaded: dropped");
        assert_eq!(f.played().renders, 1);

        let (mut f, _) = refused_at_25();
        f.on(&btn(false, 160.0, 2.0));
        f.verb("play");
        assert!(!f.scrub_pending(), "a transport change drops the source's retry");
    }

    /// Nothing loaded: a timeline refusal takes SR988's road unchanged (no source record) and sounds at the timeline playhead.
    #[test]
    fn striasourcescrubmore_timeline_retry_kept_apart() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 44.0, 70.0));
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert_eq!((f.state.playhead, f.play.scrub_retry), (15, Some((15, ScrubHead::Timeline)))); // STRIASOURCESCRUBORDER (SR9162): the one tagged record
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.tick());
        assert_eq!((f.played().renders, f.play.scrub_retry), (2, None)); // STRIASOURCESCRUBORDER (SR9162): the one tagged record
        assert!(!f.scrub_pending());
        let _ = f.frames();
        assert_eq!(f.still().cloned(), still_at(15));
    }

    /// The meter strip shows a sounded source step while the source scrub lives and nothing after its release; no device, none.
    #[test]
    fn striasourcescrubmore_meters_strip() {
        let (mut f, _) = face();
        assert!(f.verb("source B"));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        assert!(f.meter_levels().is_empty());
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0)));
        let lv = f.meter_levels();
        assert!(!lv.is_empty());
        assert_eq!(lv, f.meters().levels());
        assert!(f.on(&btn(false, 32.0, y0 as f64 + 1.0)));
        assert!(f.meter_levels().is_empty(), "released: no strip");

        let (tl, src) = synth_fixture();
        let mut mute = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(mute.verb("source B"));
        mute.on(&btn(true, 32.0, y0 as f64 + 1.0));
        assert!(mute.meter_levels().is_empty());
    }
}
// ---- STRIASOURCEMARKS (LEDGER SR9145): the face's in / out toggle the source marks; a load starts its play memory fresh (named tail block) ----
// With a source loaded the face's `in` / `out` ([`Face::source_in_out`]) pressed again at the source tick its mark already
// sits on clear that source mark, as they toggle the timeline's marks unloaded (the editor's `mark in` / `mark out`, SR9807; session
// state: no commit, no undo step, no dirty). Every successful load on the face's two load roads (a `source` word through
// [`Face::verb`], the bin's Shift release [`Face::bin_load`]) starts the source playhead's play memory fresh
// ([`Face::forget_source_play`]), so a reload of the same reel at the tick last shown plays that tick (no skip, meters
// reset). A refused load and `unload` keep the memory. The kernel Player never loads a source: unchanged.

impl Face {
    /// The source playhead's play memory forgotten: the next source play starts fresh (its reel stamped by `swap_reel`).
    pub(super) fn forget_source_play(&mut self) {
        self.play.source_mem = PlayMemory::default();
    }
    /// `r`, timeline_core's answer to word `v`; a successful `source` word (a load) forgets the source play memory first.
    pub(super) fn source_reloaded(&mut self, v: &str, r: Result<(), EditError>) -> Result<(), EditError> {
        if r.is_ok() && v.split_ascii_whitespace().next() == Some("source") {
            self.forget_source_play();
        }
        r
    }
}

#[cfg(test)]
mod striasourcemarks_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn src_marks(f: &Face) -> Option<(Option<i64>, Option<i64>)> {
        f.state.source.as_ref().map(|m| m.marks)
    }

    /// With B loaded, `in` / `out` again at the source tick the mark sits on clear that mark (the other kept); the
    /// timeline's marks, undo and dirty stay.
    #[test]
    fn striasourcemarks_in_out_again_clears_the_source_mark() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next") && f.verb("in"));
        assert!(f.verb("src-next") && f.verb("src-next") && f.verb("out"));
        assert_eq!(src_marks(&f), Some((Some(1), Some(3))));
        assert!(f.verb("out"));
        assert_eq!(src_marks(&f), Some((Some(1), None)), "out again at 3 clears out");
        assert!(f.verb("src-prev") && f.verb("src-prev") && f.verb("in"));
        assert_eq!(src_marks(&f), Some((None, None)), "in again at 1 clears in");
        assert!(f.verb("in"));
        assert_eq!(src_marks(&f), Some((Some(1), None)), "and sets it again");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.marks(), f.state.undo_depth(), f.dirty()), ((None, None), 0, true)); // STRIASOURCEMARKSDOC (SR9180): the reel's marks are the document's
    }

    /// B played to 2 and paused, reloaded (after `unload`, then while loaded) and sought to 2: the first played tick
    /// renders 2, not 3, and the paint shows B's frame 2.
    #[test]
    fn striasourcemarks_reload_resets_the_play_memory() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("play"));
        for _ in 0..3 {
            assert!(f.tick());
            f.paint();
        }
        assert_eq!(f.state.source.as_ref().map(|m| m.at), Some(2));
        assert!(f.verb("play") && f.verb("unload") && f.verb("source B"));
        assert_eq!(f.state.source_seek(2), Ok(()));
        assert!(f.verb("play") && f.tick());
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.played().renders), (Some(2), 4), "reloaded: 2 is played");
        f.paint();
        assert_eq!(f.still().cloned(), preview(&f.state.source_reel().unwrap(), &f.sources, 2).unwrap());
        assert!(f.verb("play") && f.verb("source B"));
        assert_eq!(f.state.source_seek(2), Ok(()));
        assert!(f.verb("play") && f.tick());
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.played().renders), (Some(2), 5), "loaded again while loaded: 2 is played");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false));
    }

    /// The bin's Shift release is a load road too: B played after a bin load, paused, loaded again from the bin: the
    /// source play memory is fresh.
    #[test]
    fn striasourcemarks_bin_load_resets_the_play_memory() {
        let mut f = plain().on_surfaces(0, 1).with_bin(2);
        let (x, y) = view::bin_point(1);
        let shift_up = SMessage::BrowserButton { down: false, x, y, mods: bandy::MOD_SHIFT, surface: 2 };
        assert!(f.on(&shift_up));
        assert!(f.verb("play"));
        for _ in 0..3 {
            assert!(f.tick());
        }
        assert!(f.verb("play"));
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.play.source_mem.shown), (Some(2), Some(2)));
        assert!(f.on(&shift_up));
        let m = &f.play.source_mem;
        assert!(m.src.is_none() && m.shown.is_none() && m.next.is_none() && m.pending.is_none());
        assert_eq!(f.state.source.as_ref().map(|m| m.at), Some(0));
    }
}
// ---- STRIAPROXYIDLEWAKE (LEDGER SR9153): the idle watch on its own 1 s arm (named tail block) ----
// SR9132 ran the idle watch from `serve`'s fps clock, whose guard ORed `watching()`: with reels watched an idle served face
// woke at the timeline rate for a scan that runs once a second. RULES:
// * `serve` keeps a second interval (`watch_clock`, 1 s, Skip) with its own select arm guarded by `watching()`; the fps
//   clock's guard and body no longer name the watch, so an idle face with watched reels wakes once a second.
// * The arm calls `watch_wake`: `watch_at` cleared, then SR9132's `watch_idle` unchanged (the same reload, note,
//   `cache_sweep`, `proxy_queue`; a quiet scan returns false and paints nothing). The arm's interval is the throttle on the
//   served road, so a tick a few ms early against a late `watch_at` never skips a second. `watch_idle` keeps its own
//   throttle for direct callers.
// No lock: face-thread field; the interval lives on `serve`'s stack. Owed: NLE-PROXY-WATCH-WORKER-SCAN (the normalize and
// loudness scans are not on this lineage), NLE-PROXY-WATCH-EXPORT-WITNESS.

impl Face {
    /// STRIAPROXYIDLEWAKE (LEDGER SR9153): one idle scan now, as `serve`'s 1 s arm asks (that arm is the throttle); true
    /// when it reloaded a reel or moved the note or the message line.
    pub fn watch_wake(&mut self) -> bool {
        self.watch_at = None;
        self.watch_idle()
    }
}
// ---- STRIAEXPORTREORDERKEY (LEDGER SR9142): export-drop and the queue order chords (named tail block) ----
// `export-drop [<n>]` removes waiting entry n (export-list's numbers; bare: the newest entry) through SR9124's one parser
// (`export_move_verb`'s third word: the same usage / nothing-waiting / not-a-number refusals, the renumbered list on
// success, `export: nothing waiting` once empty). The running job is untouched. A view word: no commit, no undo step, no
// dirty document. KEYS `Alt+bracketleft` / `Alt+bracketright` (GTK's names; AppKit sends no Alt chords) fire the bare
// `export-up` / `export-down` through `Face::key`'s VERBS road; HELP phrases name them. Face thread only, no lock.
// Owed: NLE-EXPORT-QUEUE-DROP-KEY, NLE-EXPORT-QUEUE-CHORDS-APPKIT, NLE-EXPORT-QUEUE-REORDER-WITNESS (BUILT by SR9922).

impl Face {
    /// Remove waiting entry `n` (1-based, export-list's numbers). Refused by name: `no entry <n> (<len> waiting)`.
    pub fn export_drop(&mut self, n: usize) -> Result<(), String> {
        let len = self.export_queue.len();
        if n == 0 || n > len {
            return Err(format!("no entry {n} ({len} waiting)"));
        }
        self.export_queue.remove(n - 1);
        Ok(())
    }
}
// ---- STRIAXFORMALIGNMORE (LEDGER SR9148): the placement drag's pointer cursor on the bus (named tail block) ----
// NLE-XFORM-HOVER-CURSOR on the face: the bus already carries `SMessage::BrowserCursorChanged` (a css-ui-4 keyword), and the
// Surface widget on both backends applies it (quartzite image_view: GTK `set_cursor_from_name`, AppKit `set_page_cursor`).
// [`Face::cursor_changed`] reads the cursor at the pointer the hover already keeps (a crop grab first: STRIACROPHOVERCURSOR, file tail): a live placement drag's grab, else the
// press rule (`view::XformDrag::begin`) at `xform_at` (the split preview Surface's) or `pointer` (one Surface), named by
// `view::XformDrag::cursor`; anything else (the help, the tracks Surface, no still, no placed selected clip) is `default`.
// `serve` fires it after each message only when it changed. Nothing is painted. Owed: NLE-XFORM-HOVER-LEAVE,
// NLE-XFORM-CURSOR-SCOPE (the message names no Surface: every Surface on the bus applies it), NLE-XFORM-CURSOR-MAC-DIAG
// (AppKit's map has no diagonal resize), NLE-XFORM-CURSOR-TICK (a played tick does not refresh it).

impl Face {
    /// STRIAXFORMALIGNMORE (SR9148): the `BrowserCursorChanged` to fire when the cursor keyword changed since the last one
    /// (kept); `None` when it stands. STRIAFACEBINC (LEDGER SR1311): the keyword is timeline_core::face's `cursor_changed`.
    pub fn cursor_changed(&mut self) -> Option<SMessage> {
        let mut none = |_: &EditorState| None;
        let at = self.preview_at(&mut none);
        timeline_core::face::cursor_changed(&mut self.core, &self.state, &at).map(|k| SMessage::BrowserCursorChanged(k.into()))
    }
}
// ---- STRIANORMALIZEGATE (LEDGER SR9146): the second pass near the gate counts as its own pass (named tail block) ----
// SR9120's second measure near the -70 LUFS gate was handed the SAME watch as the first, so SR903's `seen`
// (`fetch_max(out_t - start)`) could not raise `done` past pass one and the line sat full. The second pass now gets
// that watch with its `start` moved back by the clip's span (the same `done` / `cancel` Arcs: Esc unchanged), so its
// count runs from the span to twice the span. `LufsRun::done` still clamps each clip at its span (pass one's line is
// byte-identical); `LufsRun::line` names a clip counted above its span as `measuring 2/2 <d2>/<span>`. A peak run's
// count is clamped at its span (`peak_watch`), so it never reads as a second pass.

/// STRIANORMALIZEGATE (SR9146): watch `w` for the second measure of `range`: its start moved back by the range's ticks,
/// sharing `w`'s ticks-done count and cancel flag, so that measure counts from the span up.
pub fn normalize_lufs_second_watch(w: crate::nle::LoudnessWatch, range: &std::ops::Range<i64>) -> crate::nle::LoudnessWatch {
    crate::nle::LoudnessWatch { start: w.start - (range.end - range.start).max(0), ..w }
}

/// STRIANORMALIZEGATE (SR9146): over a run's raw counts `done` and each clip's `spans` (ticks), the newest clip with a
/// nonzero count, when that count is above its span: `Some((second-pass ticks, span))`, the ticks clamped to the span.
pub fn normalize_second_pass(done: &[u64], spans: &[u64]) -> Option<(u64, u64)> {
    let (d, s) = done.iter().zip(spans).rev().find(|(d, s)| **d > 0 && **s > 0).map(|(d, s)| (*d, *s))?;
    (d > s).then(|| ((d - s).min(s), s))
}

/// STRIANORMALIZEGATE (SR9146): `normalize: measuring 2/2 <ticks done>/<total>` (done clamped to the total).
pub fn normalize_progress_line_second(done: u64, total: u64) -> String {
    format!("normalize: {NORMALIZE_SCANNING} 2/2 {}/{total}", done.min(total))
}

impl LufsRun {
    /// The run's progress line: a clip in its second pass ([`normalize_second_pass`]) as pass 2 of 2 in its own ticks,
    /// else THE run line ([`normalize_progress_line`]).
    pub(super) fn line(&self) -> String {
        let done: Vec<u64> = self.watches.iter().map(|w| w.done.load(Relaxed)).collect();
        let spans: Vec<u64> = self.clips.iter().map(|(_, c)| (c.end() - c.at).max(0) as u64).collect();
        normalize_second_pass(&done, &spans).map_or_else(|| normalize_progress_line(self.done(), self.total), |(d, s)| normalize_progress_line_second(d, s))
    }
}
// ---- STRIAENTRYARGS (LEDGER SR9141): Tab completes an argument through one verb table (named tail block) ----
// The parent's Tab (STRIAENTRYMORE, `Face::entry_complete`) completes the first word over VERBS. ONE fold on its first line
// hands a Tab whose caret is past the first word to `entry_arg_complete`: the word under the caret completes through
// `ENTRY_ARGS`, the ONE table of which verb takes what, with values from the model's own lists (the timeline's reels,
// `SizePolicy::ALL`, `Ease::ALL`); the cycle and wrap are the parent's (`EntryEd.tab`, reset by every other key in
// `entry_edit`). Nothing here runs while the entry is closed.
// Owed: NLE-ENTRY-ARG-MARKER (no named marker on this cut), NLE-ENTRY-ARG-TRACK (built by STRIAENTRYARGTRACK, SR9906, file tail), NLE-ENTRY-ARG-WORDS.




#[cfg(test)]
use timeline_core::face::entry::word_at; // the args tests read it; STRIAENTRYARGS (SR9141): the word under the caret; STRIAFACEENTRY (LEDGER SR1317): it and `entry_arg_complete` moved to timeline_core::face::entry (the argument values stay this file's `arg_matches`, behind `EntryVocab`)

#[cfg(test)]
mod striaentryargs_tests {
    use super::*;

    /// `arg_values` reads the one table and the model's own lists; `word_at` finds the word under the caret mid-line and
    /// at a trailing space.
    #[test]
    fn striaentryargs_table_and_word() {
        let (tl, _) = synth_fixture();
        assert_eq!(values_at(&tl, "size", 0), vec!["A".to_string(), "B".to_string()]);
        let pol: Vec<String> = timeline_core::SizePolicy::ALL.iter().map(|p| p.name().to_string()).collect();
        assert_eq!(values_at(&tl, "size", 1), pol);
        let ease: Vec<String> = timeline_core::Ease::ALL.iter().map(|e| e.name().to_string()).collect();
        assert_eq!(values_at(&tl, "ease", 0), ease);
        assert!(values_at(&tl, "size", 2).is_empty());
        assert!(values_at(&tl, "goto", 0).is_empty());
        assert_eq!(word_at("size B fill", 6), (5, 6, vec!["size"]));
        assert_eq!(word_at("size  fill", 5), (5, 5, vec!["size"]));
        assert_eq!(word_at("size A f", 8), (7, 8, vec!["size", "A"]));
    }
}
// ---- STRIAKSTACKPAINT (LEDGER SR9143): one one-tick schedule per paint for the stack note and the badges (named tail block) ----
// NLE-STACK-FACE-CACHE. `paint_role` sets [`Face::stack_paint`] from [`Face::stack_cache`] before its paint line and
// clears it after: [`Face::paint_stack`] (the badges) and [`Face::stack_note`] (through `message_text`, the note) read
// that one `schedule::video_step` of the PAINTED state instead of each scheduling. Outside a paint `stack_note` schedules
// the committed state as before. A paint that reads neither (the Preview Surface with labels off) schedules nothing.

impl Face {
    /// STRIAKSTACKPAINT: the one step this paint of `role` reads (`Some`), or `None` when it reads none.
    pub(super) fn stack_cache(&self, st: &EditorState, role: Role) -> Option<Result<Option<timeline_core::schedule::Step>, timeline_core::schedule::ScheduleError>> { // STRIASTACKINDEX (SR9173): the refusal kept (file tail)
        (role != Role::Preview || self.labels.is_some()).then(|| timeline_core::schedule::stack_step(&st.timeline, st.playhead, &*self.sources)) // STRIASTACKINDEX (SR9173): THE one stack read (file tail)
    }
}
// ---- STRIAMARKKEYSTOGGLE (LEDGER SR9163): keys I / O go through the one mark toggle (named tail block) ----
// The keys `I` / `O` try timeline_core's `EditorState::mark_toggle_word` before the editor's set road, so pressed again at
// the tick their mark sits on they clear it: the timeline's (one commit) or, with a source loaded, the source's (session
// state). The face's `in` / `out` toggles ([`Face::mark_verb`], and through the editor's word [`Face::source_in_out`]) read the same pure
// `timeline_core::editor::mark_toggle`. The editor's `mark in` / `mark out` words toggle through it too (STRIAMARKWORDTOGGLE SR9807).

#[cfg(test)]
mod striamarkkeystoggle_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn text(f: &mut Face, k: &str) {
        assert!(f.on(&SMessage::BrowserText(k.into())), "{k}");
    }

    /// Unloaded, `I` / `O` again at the tick the mark sits on clear the timeline's mark (one commit each, undo-able).
    #[test]
    fn striamarkkeystoggle_keys_i_o_again_clear_the_timeline_mark() {
        let mut f = plain();
        f.state.seek(5);
        text(&mut f, "I");
        assert_eq!((f.marks(), f.state.undo_depth()), ((Some(5), None), 1));
        text(&mut f, "I");
        assert_eq!((f.marks(), f.state.undo_depth()), ((None, None), 2), "I again at 5 clears in");
        f.state.seek(15);
        text(&mut f, "O");
        assert_eq!(f.marks(), (None, Some(15)));
        text(&mut f, "O");
        assert_eq!((f.marks(), f.state.undo_depth()), ((None, None), 4), "O again at 15 clears out");
        assert!(f.on(&SMessage::BrowserKey("Ctrl+z".into())));
        assert_eq!(f.marks(), (None, Some(15)), "undo restores the cleared out mark");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// With B loaded, `I` / `O` again at the source tick the mark sits on clear the source's mark; the timeline's marks,
    /// undo and dirty stay.
    #[test]
    fn striamarkkeystoggle_keys_i_o_again_clear_the_source_mark() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next"));
        text(&mut f, "I");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), None)));
        text(&mut f, "I");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)), "I again at 1 clears in");
        assert!(f.verb("src-next") && f.verb("src-next"));
        text(&mut f, "O");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, Some(3))));
        text(&mut f, "O");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)), "O again at 3 clears out");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.marks(), f.state.undo_depth(), f.dirty()), ((None, None), 0, false));
    }
}
// ---- STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the watch's reading for the witness (named tail block) ----
// SR9026's reload note lived on `Face::note`, which the next acting input clears, and SR9116 / SR9132's stale verdict of a
// finished export lived only inside its message line. RULES:
// * `Face.watch_seen.note` takes the note each time `watch_sources` sets one (reloaded, or waiting on a running job); no
//   input clears it.
// * `finish_export` sets `watch_seen.export` to `Some([])` on every outcome before `export_stale`, which records the reels it
//   already names by the range rule (`Some(reels)`); `None` until an export finishes. Nothing is recomputed.
// * Read through `watch_reels` / `sources_gen` / `watch_note` / `export_stale_reels`; stria-view's own `"watch"` object
//   prints them while reels are watched. `job_line` / `export_eta` / `export_json` are untouched.
// No lock: face-thread fields. Owed: NLE-PROXY-WATCH-WITNESS-REFUSAL, NLE-PROXY-WATCH-WITNESS-KERNEL.

/// STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the last watch note and the last finished export's stale reels.
#[derive(Default)]
pub(super) struct WatchSeen {
    pub(super) note: Option<String>,
    pub(super) export: Option<Vec<String>>, pub(super) lost: Vec<(String, bool)>, // STRIAWATCHRELINK (SR9181): each lost reel (true: its file vanished; false: it would not reopen)
}

impl Face {
    /// STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the watched reels, in the order their paths were given.
    pub fn watch_reels(&self) -> Vec<String> {
        self.reel_paths.iter().map(|(r, _)| r.clone()).collect()
    }
    /// STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the one sources generation (moves once per reel reloaded).
    pub fn sources_gen(&self) -> u64 {
        self.sources_gen
    }
    /// STRIAPROXYEXPORTWITNESS (LEDGER SR9164): the last watch note, kept after the next input clears `note`.
    pub fn watch_note(&self) -> Option<&str> {
        self.watch_seen.note.as_deref()
    }
    /// STRIAPROXYEXPORTWITNESS (LEDGER SR9164): `None` before any export finished; else the reels the last finished export's
    /// range read that reloaded after it started (empty: it was fresh).
    pub fn export_stale_reels(&self) -> Option<&[String]> {
        self.watch_seen.export.as_deref()
    }
}

// ---- STRIAEXPORTCLEAR (LEDGER SR9166): Alt+BackSpace keys export-drop, Alt+Shift+BackSpace keys export-clear (named tail block) ----
// Two KEYS tuples on SR9142's chord line: GTK's `Alt+BackSpace` fires the bare `export-drop` (SR9142's third word of
// `export_move_verb`: the newest waiting entry goes, the renumbered list on the message row) and `Alt+Shift+BackSpace`
// fires SR914's `export-clear` (`export_queue_verb` -> `export_clear`: every waiting entry goes, the running job stays).
// Both are VERBS words, so `Face::key` hands them to `Face::verb`: no new fn, no second drop or clear, no commit, no undo
// step, no dirty document. Two HELP tuples on SR9142's HELP line phrase them (they move to timeline_core `editor::HELP`
// with SR9128 at the fold). AppKit sends no Alt chords. Face thread only, no lock.
// Owed: NLE-EXPORT-QUEUE-CHORDS-APPKIT (carried), NLE-EXPORT-QUEUE-REORDER-WITNESS (BUILT by SR9922).

// ---- STRIASOURCESCRUBORDER (LEDGER SR9162): one tagged scrub retry record, the newest step wins (named tail block) ----
// SR988's `PlayAudio::scrub_retry` is the ONE record of a refused scrub step, tagged with the playhead it belongs to
// ([`ScrubHead`]); STRIASOURCESCRUBMORE's second field is folded into it. Every step's gate (`scrub_gate`) writes it, so the
// newest step wins whichever playhead it moved (a timeline step drops an owed source step, as a source step already
// dropped an owed timeline one). The one retry tick, `scrub_retry_tick`, takes a Timeline record itself and hands a Source
// record to `source_retry_tick` over the reel. Inside the reel swap the reel IS the playhead, so a record crossing it is
// re-tagged by [`into_reel`] and [`out_of_reel`]. The source strip's PLAYHEAD line already follows every source scrub step
// (`paint_source_ruler` paints `m.at`, which each step seeks): no new paint; a test pins it.

/// Which playhead a refused scrub step's record belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScrubHead {
    /// The timeline playhead (or, inside the reel swap, the reel's own playhead).
    Timeline,
    /// The loaded source's playhead (outside the reel swap).
    Source,
}

/// A record carried into the reel swap: the source's record becomes the reel playhead's; a timeline record is dropped.
pub(super) fn into_reel(r: Option<(i64, ScrubHead)>) -> Option<(i64, ScrubHead)> {
    match r {
        Some((t, ScrubHead::Source)) => Some((t, ScrubHead::Timeline)),
        _ => None,
    }
}

/// A record the reel swap leaves recorded: it belongs to the source playhead.
pub(super) fn out_of_reel(r: Option<(i64, ScrubHead)>) -> Option<(i64, ScrubHead)> {
    r.map(|(t, _)| (t, ScrubHead::Source))
}

#[cfg(test)]
mod striasourcescruborder_tests {
    use super::playaudio_tests::{Ev, face};
    use super::*;

    type Log = std::sync::Arc<std::sync::Mutex<Vec<Ev>>>;

    fn btn(down: bool, x: f64, y: f64) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B loaded, a strip press sounds source tick 5, the move to 25 is refused (device not drained), the release, unload:
    /// the source's record is owed (unload drops it only on the next tick).
    fn source_refused() -> (Face, Log) {
        let (mut f, log) = face();
        assert!(f.verb("source B"));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        log.lock().unwrap().clear();
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0)));
        log.lock().unwrap().clear();
        assert!(f.on(&SMessage::BrowserMouseMove(160.0, 2.0, 0)));
        assert!(f.on(&btn(false, 160.0, 2.0)));
        assert!(f.verb("unload"));
        assert_eq!((f.play.scrub_retry, f.played().renders), (Some((25, ScrubHead::Source)), 1));
        (f, log)
    }

    /// A newer timeline step the gate refuses replaces the owed source step: the tick after the drain sounds the timeline's.
    #[test]
    fn striasourcescruborder_timeline_refusal_drops_source() {
        let (mut f, log) = source_refused();
        f.on(&btn(true, 60.0, 70.0));
        assert_eq!((f.state.playhead, f.play.scrub_retry), (7, Some((7, ScrubHead::Timeline))));
        assert_eq!(f.played().renders, 1, "refused");
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.played().renders), (7, 2));
        assert!(!f.scrub_pending());
    }

    /// A newer timeline step that sounds leaves no older source step owed.
    #[test]
    fn striasourcescruborder_timeline_sound_drops_source() {
        let (mut f, log) = source_refused();
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        f.on(&btn(true, 60.0, 70.0));
        assert_eq!((f.state.playhead, f.played().renders), (7, 2));
        assert_eq!(f.play.scrub_retry, None);
        assert!(!f.scrub_pending(), "the stale source step is not owed");
        assert!(!f.tick());
        assert_eq!(f.played().renders, 2);
    }

    /// A newer source step the gate refuses replaces the owed timeline step, tagged Source; the tick after the drain sounds
    /// it at the source tick and the timeline playhead stays.
    #[test]
    fn striasourcescruborder_source_refusal_drops_timeline() {
        let (mut f, log) = face();
        log.lock().unwrap().clear();
        f.on(&btn(true, 44.0, 70.0));
        log.lock().unwrap().clear();
        f.on(&SMessage::BrowserMouseMove(124.0, 70.0, 0));
        assert_eq!(f.play.scrub_retry, Some((15, ScrubHead::Timeline)));
        f.on(&btn(false, 124.0, 70.0));
        assert!(f.verb("source B"));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        assert!(f.on(&btn(true, 64.0, y0 as f64 + 1.0)));
        assert_eq!((at(&f), f.play.scrub_retry), (Some(10), Some((10, ScrubHead::Source))));
        log.lock().unwrap().push(Ev::Push(vec![0.0; 2 * 1440]));
        assert!(f.tick());
        assert_eq!((at(&f), f.state.playhead, f.played().renders), (Some(10), 15, 2));
        assert!(!f.scrub_pending());
        assert!(f.on(&btn(false, 64.0, y0 as f64 + 1.0)));
    }

    /// The source strip's PLAYHEAD line follows each source scrub step and leaves the last step's x; after unload the paint
    /// is the never-loaded paint (no new paint: goldens unchanged).
    #[test]
    fn striasourcescruborder_strip_follows_scrub() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let off = f.paint();
        assert!(f.verb("source B"));
        let l = f.layout_for(Role::Whole).with_message(f.labels.is_some());
        let (y0, _) = src_ruler_band(l).unwrap();
        let dur = f.state.source.as_ref().and_then(|m| f.state.timeline.source(m.src)).map(|s| s.duration.max(1)).unwrap();
        let px = |p: &[u8], t: i64| {
            let x = (t.clamp(0, dur) * l.w as i64 / dur).min(l.w as i64 - 1) as usize;
            let i = (y0 as usize * l.w as usize + x) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0)));
        let mut last = at(&f).unwrap();
        let p = f.paint();
        assert_eq!(px(&p, last), PLAYHEAD, "the press's step");
        for x in [96.0, 160.0] {
            assert!(f.on(&SMessage::BrowserMouseMove(x, 2.0, 0)));
            let now = at(&f).unwrap();
            assert_ne!(now, last);
            let p = f.paint();
            assert_eq!(px(&p, now), PLAYHEAD, "the strip's playhead follows the scrub step");
            assert_ne!(px(&p, last), PLAYHEAD, "and leaves the last step's x");
            last = now;
        }
        assert!(f.on(&btn(false, 160.0, 2.0)));
        assert!(f.verb("unload"));
        assert_eq!(f.paint(), off, "unloaded: byte-identical");
    }
}
// ---- STRIAKEYSCONFIG (LEDGER SR9161): the face's key map rebound from a keys file (named tail block) ----
// The const [`KEYS`] is the BUILT-IN map. Each face owns its key table (built from KEYS at `Face::new`) and every face
// reader takes it through ONE accessor, [`Face::keys`]: `key`, `laid_clear`, and the help (`help_rows_in` /
// `help_filter` over the face's HelpTable under `help_rows_shown`, `help_search_verb`, `help_type_input`), so the help shows the rebound chords,
// phrased by timeline_core's one HELP table. [`Face::with_keys`] takes a keys file's text (stria-view `--keys <file>`):
// `chord = action` lines (`#`-first and blank lines skipped; split at the LAST `=`, so `= = zoom+` binds `=`; the chord
// `Space` is the KEYS name " "); each line replaces a built-in chord's action in place or appends a new chord. The first
// unparsable line, unknown action (not a KEYS action or a VERBS word) or chord named twice refuses the WHOLE file by name
// on `last_error` and the face keeps the built-in map. `key`'s rule is unchanged: a one-character chord is read only from
// BrowserText, a named one only from BrowserKey. View-only: no undo step, nothing dirtied, no paint change by default.
// Owed: NLE5D-KEYS-CONFIG-PRINCIPIA (a kept per-person map is a Principia preference), NLE5D-KEYS-CONFIG-UNBIND (a line
// cannot remove a built-in chord), NLE5D-KEYS-CONFIG-KERNEL (the Player's EDIT_KEYS stay fixed).

/// STRIAKEYSCONFIG (SR9161): the built-in map [`KEYS`] as a face's own table.
pub(super) fn keys_builtin() -> Vec<(String, &'static str)> {
    KEYS.iter().map(|&(k, a)| (k.to_string(), a)).collect()
}

/// STRIAKEYSCONFIG (SR9161): the action word a keys file names, as the tables' own `&'static str` (a KEYS action or a
/// [`VERBS`] word); `None` for any other word.
fn keys_action(a: &str) -> Option<&'static str> {
    KEYS.iter().map(|&(_, x)| x).chain(VERBS.iter().copied()).find(|&x| x == a)
}

/// STRIAKEYSCONFIG (SR9161): the key table a keys file makes: the built-in map with each `chord = action` line applied
/// (a known chord's row replaced in place, a new chord appended); the first bad line refuses the whole file by name.
pub fn parse_keys(text: &str) -> Result<Vec<(String, &'static str)>, String> {
    let mut keys = keys_builtin();
    let mut seen: Vec<&str> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let bad = || format!("keys: line {}: not \"chord = action\": \"{t}\"", n + 1); if t == "reset" { keys_reset(&mut keys, &seen, n)?; continue; } // STRIAKEYSLIVE (SR9195): a first line `reset` clears the built-in map (file tail)
        let Some((c, a)) = t.rsplit_once('=') else { return Err(bad()) };
        let (c, a) = (c.trim(), a.trim());
        if c.is_empty() || c.chars().any(char::is_whitespace) {
            return Err(bad());
        }
        let chord = if c == "Space" { " " } else { c }; if a.is_empty() { keys_unbind(&mut keys, &mut seen, chord, c, n)?; continue; } // STRIAKEYSUNBIND (SR9185): `chord =` removes the chord (file tail)
        let Some(act) = keys_action(a) else { return Err(format!("keys: line {}: unknown action \"{a}\"", n + 1)) };
        if seen.contains(&chord) {
            return Err(format!("keys: line {}: chord \"{c}\" named twice", n + 1));
        }
        seen.push(chord);
        match keys.iter_mut().find(|(k, _)| k.as_str() == chord) {
            Some(row) => row.1 = act,
            None => keys.push((chord.to_string(), act)),
        }
    }
    keys_reach_help(keys) // STRIAKEYSLIVE (SR9195): a table with no `help` chord is refused by name (file tail)
}

impl Face {
    /// STRIAKEYSCONFIG (SR9161): the face with its key table rebound by a keys file's text ([`parse_keys`]); a refusal
    /// is the face's `last_error` and the built-in map is kept.
    pub fn with_keys(mut self, text: &str) -> Face {
        match parse_keys(text) {
            Ok(keys) => {
                self.help_table = timeline_core::face::HelpTable::host(&keys); // STRIAKEYSDEFAULT (SR1312): the help follows the table
                self.keys = keys;
            }
            Err(e) => self.notes.error = Some(e),
        }
        self
    }
    /// STRIAKEYSCONFIG (SR9161): THE key table this face reads (key -> action): the built-in [`KEYS`] or a keys file's.
    pub fn keys(&self) -> &[(String, &'static str)] {
        &self.keys
    }
}
// ---- STRIABANDCURSORS (LEDGER SR9167): the tracks band's cursor (named tail block) ----
// NLE-XFORM-CURSOR-TICK and the band cursors: off the preview's placed rect, [`Face::xform_cursor_now`] falls through to the
// band's press rule at the pointer the hover keeps ([`Drag::press_at`] on the layout `press` uses: the face's press order on a
// the pure press halves (SR9191), so a hover selects nothing), named by [`Drag::cursor`]; a live band drag names its own grab; `serve`'s clock
// branch fires a changed cursor after a played tick. Owed: NLE-BAND-CURSOR-MODS (the move message carries no modifier bits),
// NLE-BAND-CURSOR-ROLL BUILT by SR9980 (the roll tool's cursor), NLE-BAND-CURSOR-KERNEL; NLE-BAND-CURSOR-TRANSITION-PICK and
// NLE-BAND-CURSOR-COST BUILT by SR9191 (the pure press halves: no clone per read; a widget's middle `pointer`).

// STRIAFACEBINC (LEDGER SR1311): this block's fn moved to timeline_core::face (face/preview.rs, `cursor`); `Face::cursor_changed` hands it the face's facts.
// ---- STRIAENTRYWORDS (LEDGER SR9169): Tab completes the fixed argument words, each row reading its parser's list (named tail block) ----
// SR9141's table (`ENTRY_ARGS`) gains one row per verb whose argument is one of a fixed set, through ONE `ArgKind::Word`
// variant: `tc` (`TcUnit::ALL` then `TC_OFF`, the lists `tc_unit_of` reads), `export` (`VIDEO_NAMES`, `AUDIO_NAMES` and
// `EXPORT_ALL`, the lists `export_verb` / `audio_named` read; every position, since a directory may sit anywhere), `kind`
// (`edl::kind_codes`, filtered through the EDL's one code parser), `mark` (`editor::MARK_WORDS`) and `rtrim`
// (`editor::EDGE_WORDS`, also read by `tc_amount_verb`). No word list is copied: each parser reads the same consts.
// Owed: NLE-ENTRY-ARG-AAC-RATE (`aac:KBPS` completes only as `aac`; BUILT by SR9907, `arg_matches` at the file tail), NLE-ENTRY-ARG-TC-MSG (`tc_set`'s refusal spells the units).

// fold: `TcUnit::ALL` lives with TcUnit in timeline_core view.rs (the type moved there)

/// STRIAENTRYWORDS (SR9169): the export word that ignores the marks (`export_verb` reads it).
pub const EXPORT_ALL: &str = "--all";



#[cfg(test)]
mod striaentrywords_tests {
    use super::*;

    /// Each new row reads its parser's list: every `tc` word parses through `tc_unit_of`, every export word is a format or
    /// an audio word or `--all`, every `kind` code through the EDL's parser count, `mark` / `rtrim` the editor's arrays.
    #[test]
    fn striaentrywords_rows_read_the_parsers_lists() {
        let (tl, _) = synth_fixture();
        let tc = values_at(&tl, "tc", 0);
        assert_eq!(tc, ["timecode", "frames", "seconds", "off"]);
        assert!(tc.iter().all(|w| tc_unit_of(w).is_some()));
        let ex = values_at(&tl, "export", 0);
        assert_eq!(ex.len(), VIDEO_NAMES.len() + crate::nle_export::AUDIO_NAMES.len() + 1);
        assert!(ex.iter().all(|w| VIDEO_NAMES.contains(&w.as_str()) || crate::nle_export::audio_named(w).is_some() || w == EXPORT_ALL));
        assert_eq!(values_at(&tl, "export", 3), ex);
        assert!(values_at(&tl, "export", 4).is_empty());
        assert_eq!(values_at(&tl, "kind", 0), timeline_core::edl::kind_codes());
        assert_eq!(values_at(&tl, "kind", 0).first().map(String::as_str), Some("D"));
        assert_eq!(values_at(&tl, "mark", 0), ["in", "out", "clear"]);
        assert_eq!(values_at(&tl, "rtrim", 0), ["in", "out"]);
        assert!(values_at(&tl, "rtrim", 1).is_empty());
    }
}
// ---- STRIASEQSKIPFACE (LEDGER SR9178): the `seq-retry` word and the strip's hole marks (named tail block) ----
// `seq-retry` clears the selected clip's image-sequence reel skipped record (nle.rs `Sources::seq_retry`, SR9159's record) so
// a hold tries its files again: a view word, no undo step, not dirty; refusals ride `last_error` as `seq-retry: <why>`. The
// strip marks each visible tick of a sequence clip under hold whose own file is missing or skipped (nle.rs
// `Sources::seq_hole_ticks`, painted by timeline_core's `view::paint_tick_marks`). The list is kept on the face with the
// instant it was computed: a stopped face recomputes on every paint, a playing one at most once a second (a playing face does
// not stat every visible file each tick); `seq-retry` drops it. No hold reel: an empty list, nothing painted (goldens
// unchanged). Not an `EditorState::verb` word: the kernel Player opens no sequence.

/// STRIASEQSKIPFACE (LEDGER SR9178): the strip's hole ticks `(track row, tick)` and the instant they were computed.
pub(super) type SeqHoleCache = Option<(std::time::Instant, Vec<(usize, i64, view::TickMark)>)>; // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)

/// STRIASEQSKIPFACE: a playing face recomputes its hole ticks at most this often.
const SEQ_HOLE_EVERY: Duration = Duration::from_secs(1);

/// STRIASEQSKIPFACE: the hole ticks of `tl` over `ticks`: recomputed (and kept in `cache`) when the face is not `playing`, the
/// cache is empty or older than [`SEQ_HOLE_EVERY`]; else the kept list. Fields, not `&mut Face`: the painted state may borrow
/// the face's own `state`.
pub(super) fn seq_holes_cached(cache: &mut SeqHoleCache, sources: &Sources, tl: &Timeline, ticks: std::ops::Range<i64>, playing: bool) -> Vec<(usize, i64, view::TickMark)> { // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)
    if let Some((_, v)) = cache.as_ref().filter(|(at, _)| playing && at.elapsed() < SEQ_HOLE_EVERY) {
        return v.clone();
    }
    let v = sources.seq_hole_ticks(tl, ticks);
    *cache = Some((std::time::Instant::now(), v.clone()));
    v
}

impl Face {
    /// STRIASEQSKIPFACE (SR9178): the `seq-retry` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    pub(super) fn seqretry_verb(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("seq-retry") {
            return None;
        }
        if let Err(e) = match w.next() { Some("all") => self.seqretry_all(w.next().is_some()), a => self.seqretry(a.is_some()) } { // STRIASEQHOLESALL (SR9194): `seq-retry all` clears every sequence reel (file tail)
            self.notes.error = Some(format!("seq-retry: {e}"));
        }
        Some(true)
    }
    /// STRIASEQSKIPFACE: the word's work: nothing selected `EditError::NoClip`'s text; else `<reel>: <why>` for an argument or a
    /// reel that is no sequence. Clears the reel's skipped record and drops the kept hole ticks (the next paint recomputes).
    fn seqretry(&mut self, extra: bool) -> Result<(), String> {
        let c = self.state.selected().ok_or_else(|| EditError::NoClip.to_string())?;
        let name = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone());
        if extra {
            return Err(format!("{name}: no argument"));
        }
        if !self.sources.is_seq(c.src) {
            return Err(format!("{name}: not an image sequence"));
        }
        self.sources.seq_retry(c.src);
        self.seq_hole_cache = None; self.seq_count_cache = None; // STRIASEQHOLESCOUNTALL (SR9842): the count dropped too (file tail)
        Ok(())
    }
}

// ---- STRIAKEYSUNBIND (LEDGER SR9185): unbind a chord and dump the table as a keys file (named tail block) ----
// A keys file line `chord =` (an empty action) removes that chord from the table [`parse_keys`] builds; a chord not bound
// at that line (not built in, not added above, or already removed) is refused by name, and a chord named twice keeps
// SR9161's refusal. [`keys_dump`] writes a key table as a keys file: in table order one `# <phrase>` line (THE `HELP`
// table's, via `help_phrase`) before each action's first chord, then `chord = action` lines (`Space` for " ", every other
// chord verbatim); then, after one `# unbound` line, `chord =` for each built-in chord the table lacks, so
// `parse_keys(&keys_dump(&t)) == Ok(t)` for every table parse_keys makes. stria-view `--keys-dump` prints it.
// View-only: no undo step, nothing dirtied, no paint change. Owed: NLE5D-KEYS-DUMP-FACE (a face word writing the live
// table to a file), NLE5D-KEYS-CONFIG-RESET (a line form clearing the whole built-in map).

/// STRIAKEYSUNBIND (SR9185): line `n`'s `chord =` (the chord as written `c`, read as `chord`): the chord's row removed
/// from `keys`; refused by name when the chord was named above or is not bound.
fn keys_unbind<'a>(keys: &mut Vec<(String, &'static str)>, seen: &mut Vec<&'a str>, chord: &'a str, c: &str, n: usize) -> Result<(), String> {
    if seen.contains(&chord) {
        return Err(format!("keys: line {}: chord \"{c}\" named twice", n + 1));
    }
    seen.push(chord);
    let Some(i) = keys.iter().position(|(k, _)| k.as_str() == chord) else {
        return Err(format!("keys: line {}: chord \"{c}\" is not bound", n + 1));
    };
    keys.remove(i);
    Ok(())
}

/// STRIAKEYSUNBIND (SR9185): a key table as a keys file that [`parse_keys`] reads back to the same table.
pub fn keys_dump(keys: &[(String, &'static str)]) -> String {
    let chord = |k: &str| if k == " " { "Space".to_string() } else { k.to_string() };
    let mut out = String::new();
    let mut named: Vec<&'static str> = Vec::new();
    for (k, act) in keys {
        if !named.contains(act) {
            named.push(*act);
            out.push_str(&format!("# {}\n", help_phrase(*act)));
        }
        out.push_str(&format!("{} = {act}\n", chord(k.as_str())));
    }
    let unbound: Vec<&str> = KEYS.iter().map(|&(k, _)| k).filter(|k| !keys.iter().any(|(x, _)| x.as_str() == *k)).collect();
    if !unbound.is_empty() {
        out.push_str("# unbound\n");
        for k in unbound {
            out.push_str(&format!("{} =\n", chord(k)));
        }
    }
    if parse_keys(&out).as_deref() == Ok(keys) { out } else { format!("reset\n{}", out.split("# unbound\n").next().unwrap_or("")) } // STRIAKEYSLIVE (SR9195): a table made after `reset` dumps as `reset` + its rows (file tail)
}

// ---- STRIAKEYSLIVE (LEDGER SR9195): keys-save / keys-load from the window, `reset` in a keys file (named tail block) ----
// Two typed view words reach the face's key table from the window (`SMessage::Input` into `Face::verb`; not VERBS words, so
// no button: each takes a path): `keys-save <path>` writes THE dump ([`keys_dump`] of [`Face::keys`]) and never overwrites
// (an existing file is refused by name; `keys-save! <path>` overwrites), `keys-load <path>` reads a keys file through THE
// one parser [`parse_keys`] and replaces the table (a refusal keeps the table in use). Every refusal is `last_error` by
// name. A keys file whose first line (after blanks and `#` comments) is `reset` clears the built-in map, so the file
// defines the whole table; `reset` anywhere else, or twice, is refused by name. Every table parse_keys makes must keep a
// chord whose action is `help`, else it is refused by name. `keys_dump` writes `reset` + the rows for a table that its
// plain form would not read back to (one made after `reset`). View-only: no undo step, nothing dirtied, no paint change.
// Owed: NLE5D-KEYS-SAVE-PATH (a default per-person keys path or a file dialog), NLE5D-KEYS-LOAD-FIELD (the bar's field
// takes only help queries).

/// STRIAKEYSLIVE (SR9195): line `n`'s `reset`: the table cleared; refused by name after any chord line or a second time.
fn keys_reset(keys: &mut Vec<(String, &'static str)>, seen: &[&str], n: usize) -> Result<(), String> {
    if !seen.is_empty() || keys.is_empty() {
        return Err(format!("keys: line {}: \"reset\" must be the first line", n + 1));
    }
    keys.clear();
    Ok(())
}

/// STRIAKEYSLIVE (SR9195): the table when a chord reaches `help`; refused by name otherwise.
fn keys_reach_help(keys: Vec<(String, &'static str)>) -> Result<Vec<(String, &'static str)>, String> {
    if keys.iter().any(|(_, a)| *a == "help") {
        Ok(keys)
    } else {
        Err("keys: no chord reaches \"help\"".to_string())
    }
}

impl Face {
    /// STRIAKEYSLIVE (SR9195): `keys-save <path>` / `keys-save! <path>` / `keys-load <path>`; `None` for any other word.
    pub(super) fn keys_verb(&mut self, v: &str) -> Option<bool> {
        let (word, path) = v.split_once(' ').map_or((v, ""), |(w, p)| (w, p.trim()));
        if !matches!(word, "keys-save" | "keys-save!" | "keys-load") {
            return None;
        }
        if path.is_empty() {
            self.notes.error = Some(format!("{word}: no path"));
            return Some(true);
        }
        let r = match word {
            "keys-save" => {
                use std::io::Write;
                let text = keys_dump(self.keys());
                match std::fs::OpenOptions::new().write(true).create_new(true).open(path) {
                    Ok(mut f) => f.write_all(text.as_bytes()).map_err(|e| e.to_string()),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!("exists (keys-save! {path} overwrites)")),
                    Err(e) => Err(e.to_string()),
                }
            }
            "keys-save!" => gneiss_pal::fs::save_bytes(std::path::Path::new(path), keys_dump(self.keys()).as_bytes()).map_err(|e| e.to_string()),
            _ => match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|text| parse_keys(&text)) {
                Ok(keys) => {
                    self.help_table = timeline_core::face::HelpTable::host(&keys); // STRIAKEYSDEFAULT (SR1312): the help follows the table
                    self.keys = keys;
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };
        if let Err(e) = r {
            self.notes.error = Some(format!("{word}: {path}: {e}"));
        }
        Some(true)
    }
}
// ---- STRIASEQRELINK (LEDGER SR9174): the `seq-relink` word — a lost or moved sequence reel pointed at a new pattern (named tail block) ----
// `seq-relink <reel> <pattern>[@rate]` reopens the reel's files through THE one open road (nle.rs `Sources::seq_relink` ->
// `add_sequence`), refused by name, the old reel kept, when the new files differ in length or size from the model; then the
// model's `seq_path` takes the new pattern (relative to the document's folder when under it, nle.rs `seq_doc_rel_path`) in
// ONE commit (`EditorState::set_seq_path`): a relink to where the reel already points commits nothing. Undo restores the
// model's pattern, not the open files (owed NLE-SEQ-RELINK-UNDO). Refusals ride `last_error` as `seq-relink: <why>`; bare
// `seq-relink` (the button) prints the usage. Not an `EditorState::verb` word: the kernel Player opens no sequence.

/// STRIASEQRELINK (SR9174): the `seq-relink` word's usage line (bare `seq-relink`, the Relink button).
pub const SEQ_RELINK_USAGE: &str = "seq-relink <reel> <pattern>[@rate]";

impl Face {
    /// STRIASEQRELINK (SR9174): the `seq-relink` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    pub(super) fn seqrelink_verb(&mut self, v: &str) -> Option<bool> {
        let rest = if v == "seq-relink" { "" } else { v.strip_prefix("seq-relink ")?.trim() };
        let (reel, pat) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(r, p)| (r, p.trim()));
        let r = if reel.is_empty() || pat.is_empty() { Err(String::from(SEQ_RELINK_USAGE)) } else { self.seq_relink(reel, &self.seqrelink_docrel(pat)) }; // STRIASEQRELINKDOCREL (SR9942): a relative pattern read against the document's folder (file tail)
        if let Err(e) = r {
            self.notes.error = Some(format!("seq-relink: {e}"));
        }
        Some(true)
    }
    /// STRIASEQRELINK: the word's work, refused by name in this order: `<reel>: no such reel`, the sources in use
    /// ([`SEQ_SOURCES_BUSY`]), `<reel>: <Sources::seq_relink's refusal>`; then at most ONE commit of the model's pattern.
    fn seq_relink(&mut self, reel: &str, pat: &str) -> Result<(), String> {
        let id = self.state.timeline.source_by_reel(reel).map(|s| s.id).ok_or_else(|| format!("{reel}: no such reel"))?;
        self.bg_release(); // STRIASEQLEASEREFUSAL (SR9925): the decode worker's parked lease released first, as watch_sources does (file tail)
        let sources = std::sync::Arc::get_mut(&mut self.sources).ok_or_else(|| format!("{SEQ_SOURCES_BUSY}; relink after it ends"))?; // STRIASEQLEASEREFUSAL (SR9925): the one busy clause (file tail)
        let abs = sources.seq_relink(&self.state.timeline, id, pat).map_err(|e| format!("{reel}: {e}"))?;
        self.pcache.drop_summary(id); // fold3 r5 (SR9953 x SR918): the reopened reel's cached summary dropped by its SourceId, read again at the next reel line (no generation moves: SR9912); fold3 r6: through the one tail fn
        let want = match &self.doc_path {
            Some(doc) => crate::nle::seq_doc_rel_path(&abs, doc),
            None => abs,
        };
        self.state.set_seq_path(id, want).map_err(|e| format!("{reel}: {e}"))
    }
}
