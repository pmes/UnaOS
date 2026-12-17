// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 12827-13903,
//! the blocks STRIAEXPORTAGAIN to STRIABINSORT, moved whole.

use super::*;

// ---- STRIAEXPORTAGAIN (LEDGER SR9183): export-again replays the last reported export (named tail block) ----
// Every export job ends in `finish_export` (finished, cancelled, or failed: all three stay replayable), which keeps the
// ended request in `Face.last_export` (`remember_export`): its directory, format word, audio word, encoder settings (SR9908) and where its range
// came from (read off the job: no range = the whole timeline, a range with no marker = the marks, a marker name = an
// `export marker(s)` entry). `export-again` puts that request back on SR881's ONE queue road (`export_or_queue`: idle
// starts at once, running queues it, the message is the queue line), the range re-read at the word: the marks through
// `export_range`, a marker entry through SR9075's `export_marker_ranges` by its name (then `tag_marker` / `mark_named`
// as `export marker` does). Refused by name: nothing ended yet, busy (running and `EXPORT_QUEUE_MAX` waiting), the marks
// cleared, no ranged marker of that name. The LIVE timeline is exported, as a fresh `export`. A view word: no commit, no
// undo step, no dirty document. Face thread only, no lock (the export thread never sees it).
// Owed: NLE-EXPORT-AGAIN-KEY, NLE-EXPORT-AGAIN-KERNEL (NLE-EXPORT-AGAIN-SNAPSHOT BUILT by SR9887: `export-again as-exported`, file tail).

/// STRIAEXPORTAGAIN (SR9183): where an ended export's range came from, re-read when `export-again` replays it.
#[derive(Debug, Clone, PartialEq)]
enum AgainRange {
    /// `--all`, or no marks set: the whole timeline.
    Whole,
    /// The marks (the range they gave then, named when they are gone).
    Marks(std::ops::Range<i64>),
    /// An `export marker(s)` entry: the marker's real name.
    Marker(String),
}

/// STRIAEXPORTAGAIN (SR9183): the last ended export request as `export-again` replays it.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportAgain {
    dir: std::path::PathBuf,
    fmt: String,
    range: AgainRange,
    audio: AudioOut,
    pub(super) timeline: Option<Timeline>, // STRIAEXPORTAGAINSNAPSHOT (SR9887): the timeline the job rendered (`None`: a preset run keeps none) (file tail)
    pub(super) sgen: u64, pub(super) used: Option<Vec<timeline_core::SourceId>>, // STRIAEXPORTAGAINSOURCES (SR9900): the sources generation and the range's reels the job cloned at (file tail)
    opts: (H264Opts, u8), // STRIAEXPORTAGAINOPTS (SR9908): the H.264 options and scale the job ran with (a preset run: its knob word's, else the defaults, STRIAEXPORTPRESETOPTS SR9917) (file tail)
    two_pass: bool, // keeper fold SR10233: the job ran H264ENCTWOPASSQCOMPFACE's (SR1076) planned pass (`ExportJob.passes` 2); the replay plans again from a first pass
    layout: (Container, bool), // STRIAEXPORTWORDS (SR1419): the job's container and crash-safe word, replayed as they ran
}

impl Face {
    /// Keep the ended job's request for `export-again` (called by `finish_export` for every outcome).
    pub(super) fn remember_export(&mut self, j: &ExportJob) {
        let range = match (&j.marker, &j.range) {
            (Some(m), _) => AgainRange::Marker(m.clone()),
            (None, Some(r)) => AgainRange::Marks(r.clone()),
            (None, None) => AgainRange::Whole,
        };
        self.last_export = Some(ExportAgain { dir: j.dir.clone(), fmt: j.video.clone(), range, audio: j.audio, timeline: Some(j.timeline.clone()), sgen: j.sgen, used: j.used.clone(), opts: j.opts.clone(), two_pass: j.passes > 1, layout: j.layout }); // keeper fold SR10233: the plan kept beside the options // STRIAEXPORTAGAINSOURCES (SR9900): the job's generation and reels kept (file tail); STRIAEXPORTAGAINSNAPSHOT (SR9887): the rendered timeline kept (file tail)
    }
    /// The directory `export-again` would export into; `None` before any export has ended.
    pub fn last_export_dir(&self) -> Option<&std::path::Path> {
        self.last_export.as_ref().map(|a| a.dir.as_path())
    }
    /// The `export-again` word; `None` for any other word. Every outcome is the message row: a refusal
    /// (`export-again: nothing finished yet`, `export-again: busy (d/t)`, `export-again: no marks (the last export took
    /// ticks a..b)`, `export-again: no ranged marker named <name>`, `export-again: <e>`) or `export_or_queue`'s own line.
    pub(super) fn export_again_verb(&mut self, v: &str) -> Option<bool> {
        if v != "export-again" {
            return self.export_again_snapshot_verb(v); // STRIAEXPORTAGAINSNAPSHOT (SR9887): `export-again as-exported` and the usage (file tail)
        }
        let Some(a) = self.last_export.clone() else {
            self.notes.error = Some("export-again: nothing finished yet".to_string());
            return Some(true);
        };
        Some(self.replay_export("export-again", a))
    }
    /// STRIAEXPORTPRESET (SR9198): THE replay both `export-again` and `export-preset run` call: `a` back on SR881's one
    /// queue road, its range re-read now; every outcome is the message row, each refusal prefixed `<word>: `. True always.
    pub(super) fn replay_export(&mut self, word: &str, a: ExportAgain) -> bool {
        if let Some((d, t)) = self.export_progress().filter(|_| self.export_queue.len() >= EXPORT_QUEUE_MAX) {
            self.notes.error = Some(format!("{word}: busy ({d}/{t})"));
            return true;
        }
        let range = match &a.range {
            AgainRange::Whole => None,
            AgainRange::Marks(old) => match self.export_range() {
                Some(r) => Some(r),
                None => {
                    self.notes.error = Some(format!("{word}: no marks (the last export took ticks {}..{})", old.start, old.end));
                    return true;
                }
            },
            AgainRange::Marker(name) => match self.export_marker_ranges().0.into_iter().find(|e| e.0 == *name) {
                Some((_, _, r)) => Some(r),
                None => {
                    self.notes.error = Some(format!("{word}: no ranged marker named {name}"));
                    return true;
                }
            },
        };
        let idle = self.export.is_none();
        if let Err(e) = self.export_or_queue(&a.dir, &a.fmt, range, a.audio, a.opts.clone(), ExportPlan { opts: a.opts.0.clone(), two_pass: a.two_pass, container: a.layout.0, fragmented: a.layout.1, said: String::new(), skip_space: false }) { // STRIAEXPORTAGAINOPTS (SR9908): the settings the replayed job ran with (file tail); keeper fold SR10233: and its plan, so a two-pass job replays both passes
            self.notes.error = Some(format!("{word}: {e}"));
            return true;
        }
        if let AgainRange::Marker(name) = &a.range {
            self.tag_marker(idle, name);
            if idle {
                self.mark_named(&Ok(()));
            }
        }
        true
    }
}

// ---- STRIAEXPORTPRESET (LEDGER SR9198): named export presets kept in the document (named tail block) ----
// `export-preset save <name>` stores SR9183's last ended export request (`Face.last_export`: directory, format word, audio
// word (its encoder settings only as the knob preset's word they match: STRIAEXPORTPRESETOPTS SR9917), and whether it took the whole timeline, the marks, or a named marker) as a timeline_core `ExportPreset` on the
// document (`Timeline.export_presets`, `* UNA EXPORT` in the EDL) through `EditorState::save_export_preset`: ONE commit (a
// same-named preset replaced in place; an identical one refused). `export-preset drop <name>` removes one (ONE commit).
// `export-preset run <name>` turns the preset back into an `ExportAgain` and replays it through `replay_export`, THE replay
// `export-again` calls (SR881's one queue road, the marks re-read, a marker looked up by name). `export-presets` (the VERBS
// word, with its button) names them on the message row. run / export-presets are view words (no commit, no undo step, no
// dirty document); save / drop dirty the document. Every refusal by name. Face thread only, no lock.
// Owed: NLE-EXPORT-PRESET-KEY, NLE-EXPORT-PRESET-WITNESS, NLE-EXPORT-PRESET-KERNEL, NLE-EXPORT-PRESET-RELDIR.

/// STRIAEXPORTPRESET (SR9198): the typed words' usage, the message for a malformed `export-preset` word.
const EXPORT_PRESET_USAGE: &str = "export-preset: usage: export-preset save|run|drop <name> (export-presets lists them)";

impl Face {
    /// The document's presets as one message line: `export-presets: none saved`, else `export-presets: <n> saved: <name>, ...`.
    pub fn export_presets_line(&self) -> String {
        timeline_core::face::notes::export_presets_line(&self.state.timeline) // STRIAFACENOTES (SR1322): timeline_core::face's
    }
    /// `export-presets` and `export-preset save|run|drop <name>`; `None` for any other word.
    pub(super) fn export_preset_verb(&mut self, v: &str) -> Option<bool> {
        let v = v.trim();
        if v == "export-presets" {
            self.notes.error = Some(self.export_presets_line());
            return Some(true);
        }
        let rest = v.strip_prefix("export-preset")?;
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let rest = rest.trim();
        let (sub, name) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(a, b)| (a, b.trim()));
        match sub {
            _ if name.is_empty() => self.notes.error = Some(EXPORT_PRESET_USAGE.to_string()),
            "save" => match preset_name_refusal(name) { Some(e) => self.notes.error = Some(e), None => self.save_preset(name) }, // STRIAEXPORTPRESETWITNESS (SR9234): a name holding `:` or `,` refused by name (file tail)
            "run" => self.run_preset(name),
            "drop" => {
                if self.state.drop_export_preset(name) {
                    self.notes.set(Some(format!("export-preset: dropped {name}")));
                } else {
                    self.notes.error = Some(format!("export-preset drop: no preset named {name}"));
                }
            }
            _ => self.notes.error = Some(EXPORT_PRESET_USAGE.to_string()),
        }
        Some(true)
    }
    /// `export-preset save <name>`: the last ended export request onto the document as ONE commit.
    fn save_preset(&mut self, name: &str) {
        let Some(a) = self.last_export.clone() else {
            self.notes.error = Some("export-preset save: nothing finished yet".to_string());
            return;
        };
        let Some(dir) = a.dir.to_str() else {
            self.notes.error = Some(format!("export-preset save: {} is not UTF-8", a.dir.display()));
            return;
        };
        let range = match &a.range {
            AgainRange::Whole => timeline_core::PresetRange::Whole,
            AgainRange::Marks(r) if r.start >= 0 && r.start < r.end => timeline_core::PresetRange::Marks(r.start, r.end),
            AgainRange::Marks(r) => {
                self.notes.error = Some(format!("export-preset save: the last export's range {}..{} is empty", r.start, r.end));
                return;
            }
            AgainRange::Marker(m) => timeline_core::PresetRange::Marker(m.clone()),
        };
        let p = timeline_core::ExportPreset { name: name.to_string(), dir: crate::nle::preset_store_dir(std::path::Path::new(dir), self.doc_path.as_deref()), fmt: a.fmt.clone(), audio: crate::nle_export::audio_word(&a.audio), range, knob: knob_word(&a.opts).map(String::from) }; // STRIAEXPORTPRESETOPTS (SR9917): the knob preset's word the settings match (file tail); STRIAEXPORTPRESETDIR (SR9218): the directory made absolute, then relative to the document's folder when under it (nle.rs tail)
        if self.state.save_export_preset(p) {
            self.notes.set(Some(format!("export-preset: saved {name}{}", opts_not_kept(&a.opts)))); // STRIAEXPORTAGAINOPTS (SR9908): a non-default export says its settings are not kept (file tail)
        } else {
            self.notes.error = Some(format!("export-preset save: {name} is already saved"));
        }
    }
    /// `export-preset run <name>`: the preset replayed through [`Face::replay_export`] (idle starts, running queues).
    fn run_preset(&mut self, name: &str) {
        let word = format!("export-preset run {name}");
        let Some(p) = self.state.timeline.export_preset(name).cloned() else {
            self.notes.error = Some(format!("export-preset run: no preset named {name}"));
            return;
        };
        let Some(audio) = crate::nle_export::audio_named(&p.audio) else {
            self.notes.error = Some(format!("{word}: unknown audio {}", p.audio));
            return;
        };
        let range = match p.range {
            timeline_core::PresetRange::Whole => AgainRange::Whole,
            timeline_core::PresetRange::Marks(a, b) => AgainRange::Marks(a..b),
            timeline_core::PresetRange::Marker(m) => AgainRange::Marker(m),
        };
        self.replay_export(&word, ExportAgain { dir: std::path::PathBuf::from(crate::nle::preset_doc_resolve(&p.dir, self.doc_path.as_deref())), fmt: p.fmt, range, audio, timeline: None, sgen: 0, used: None, opts: knob_opts(p.knob.as_deref()), two_pass: false, layout: (Container::Mp4, false) }); // STRIAEXPORTPRESETOPTS (SR9917): the kept knob word's settings through the one lookup (file tail); STRIAEXPORTAGAINSOURCES (SR9900): read only by `as-exported`, which refuses a preset first (file tail); STRIAEXPORTAGAINSNAPSHOT (SR9887): a preset keeps no timeline (file tail); STRIAEXPORTPRESETDIR (SR9218): a relative directory read against the document's folder (nle.rs tail)
    }
}

// ---- STRIASOURCESCRUBSNAP (LEDGER SR9184): the source scrub snaps to the reel's marks and ends (named tail block) ----
// SR9162 owed NLE-SOURCE-SCRUB-SNAP. Each source scrub step (the strip press `Face::source_ruler_input` and its moves /
// release `Face::source_scrub_input`) takes its tick through timeline_core::face's `src_snap_tick`: the targets are the reel ends (0 and
// the last seekable tick `dur - 1`) and the loaded source's set in / out marks, each at its strip x (the map
// `paint_source_ruler` paints); timeline_core's ONE snap rule `view::snap_to` is called over the strip's layout re-based so
// its x_of is the identity in strip pixels (`zoom: 1, t0: 0`), and the px it returns maps back to the earliest target there
// (snap_to's own tie rule). Alt at the press turns the snap off for that scrub, as on the timeline (`Drag.snap`); a bare
// click (a surface sending no buttons) is no scrub and seeks snapped by the `snap` default, no guide. While a live scrub holds a snap
// [`Face::paint_source_snap`] paints a 1 px GUIDE line at the snapped x over the strip and the [`SRC_RULER_H`] band rows
// above it; no snap, no scrub or nothing loaded: nothing painted, so every golden stays byte-identical.

/// STRIASOURCESCRUBSNAP (SR9184): the live source scrub's snap state (STRIAFACEBIN, LEDGER SR1309: declared in timeline_core::face
/// with the strip press's snap rule and the step's snapped tick, the source roads' own).
pub use timeline_core::face::SrcSnap;

impl Face {
    /// While a live source scrub holds a snap on a loaded source: a 1 px GUIDE line at the snapped tick's strip x (clamped
    /// inside the width) from [`SRC_RULER_H`] rows above the strip to its foot. Otherwise `px` unchanged.
    pub(super) fn paint_source_snap(&self, px: Vec<u8>, l: Layout, st: &EditorState) -> Vec<u8> {
        let (Some(_), Some(t)) = (self.core.src_scrub, self.core.src_snap.guide) else { return px };
        let Some(m) = st.source.as_ref() else { return px };
        let Some(dur) = st.timeline.source(m.src).map(|s| s.duration.max(1)) else { return px };
        let Some((y0, y1)) = src_ruler_band(l) else { return px };
        let x = (t.clamp(0, dur) * l.w as i64 / dur).min(l.w as i64 - 1);
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        c.rect(x, (y0 - SRC_RULER_H as i64).max(0), x + 1, y1, view::GUIDE);
        c.px
    }
}

#[cfg(test)]
mod striasourcescrubsnap_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B (50 ticks) loaded with in 10 / out 40, the strip 320 px wide (6.4 px a tick).
    fn marked() -> (Face, f64) {
        let mut f = plain();
        assert!(f.verb("source B"));
        assert_eq!(f.state.source_seek(10), Ok(()));
        assert!(f.verb("src-in"));
        assert_eq!(f.state.source_seek(40), Ok(()));
        assert!(f.verb("src-out"));
        assert_eq!(f.state.source_seek(0), Ok(()));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        (f, y0 as f64 + 1.0)
    }

    /// The press and each move snap to the in / out marks and the reel ends within `SNAP_PX` through `snap_to`, the guide
    /// set while a snap holds; a guide going off at the same tick is a taken move; the release ends the scrub.
    #[test]
    fn striasourcescrubsnap_snaps_to_marks_and_ends() {
        let (mut f, y) = marked();
        assert!(f.on(&btn(true, 60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), Some(10)), "raw 9, 4 px from the in mark");
        f.on(&SMessage::BrowserMouseMove(70.0, 2.0, 0));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), Some(10)));
        assert!(f.on(&SMessage::BrowserMouseMove(70.2, 2.0, 0)), "the guide went off at the same tick: repaint");
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), None));
        assert!(f.on(&SMessage::BrowserMouseMove(75.0, 2.0, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(11), None));
        assert!(f.on(&SMessage::BrowserMouseMove(252.0, 2.0, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(40), Some(40)), "raw 39, 4 px from the out mark");
        assert!(f.on(&SMessage::BrowserMouseMove(3.0, 2.0, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(0), Some(0)), "the reel's start");
        assert!(f.on(&SMessage::BrowserMouseMove(316.0, 2.0, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(49), Some(49)), "the reel's last tick");
        f.on(&SMessage::BrowserMouseMove(400.0, 2.0, 0));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(49), None), "past the strip: clamped, no snap");
        assert!(f.on(&btn(false, 400.0, 2.0, 0)));
        assert_eq!(f.core.src_scrub, None);
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, true)); // SR9837 (b): STRIASOURCEMARKSDOC (SR9180): the reel's marks are the document's
    }

    /// Alt at the press turns the snap off for the whole scrub; the next plain press snaps again.
    #[test]
    fn striasourcescrubsnap_alt_at_the_press_turns_it_off() {
        let (mut f, y) = marked();
        assert!(f.on(&btn(true, 60.0, y, bandy::MOD_ALT)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(9), None));
        assert!(f.on(&SMessage::BrowserMouseMove(252.0, 2.0, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(39), None));
        assert!(f.on(&btn(false, 252.0, 2.0, 0)));
        assert!(f.on(&btn(true, 60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), Some(10)));
    }

    /// A bare click (a surface sending no buttons) is no scrub: it seeks snapped by the `snap` default (SR9990).
    #[test]
    fn striasourcescrubsnap_bare_click_seeks_snapped() {
        let (mut f, y) = marked();
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide, f.core.src_scrub), (Some(10), Some(10), None)); // STRIASOURCESCRUBSNAPCLICK (SR9990): raw 9, 4 px from the in mark (file tail)
    }

    /// The guide paints on the strip and the band rows above it only while a live scrub holds a snap; after the release the
    /// strip shows the playhead there again; no scrub: `paint_source_snap` leaves the canvas unchanged.
    #[test]
    fn striasourcescrubsnap_guide_paints_only_while_snapped() {
        let (mut f, y) = marked();
        let l = f.layout_for(Role::Whole).with_message(false);
        let (y0, _) = src_ruler_band(l).unwrap();
        let blank = vec![0u8; 320 * 160 * 4];
        assert_eq!(f.paint_source_snap(blank.clone(), l, &f.state), blank, "no scrub");
        let px = |p: &[u8], x: i64, y: i64| {
            let i = (y as usize * l.w as usize + x as usize) * 4;
            [p[i], p[i + 1], p[i + 2], p[i + 3]]
        };
        let x = 10 * 320 / 50;
        assert!(f.on(&btn(true, 60.0, y, 0)));
        let p = f.paint();
        assert_eq!(px(&p, x, y0), GUIDE, "the strip at the snapped tick");
        assert_eq!(px(&p, x, y0 - 1), GUIDE, "and the band row above it");
        assert!(f.on(&SMessage::BrowserMouseMove(75.0, 2.0, 0)));
        assert_ne!(px(&f.paint(), x, y0 - 1), GUIDE, "no snap: no guide");
        f.on(&SMessage::BrowserMouseMove(64.0, 2.0, 0));
        assert_eq!(f.core.src_snap.guide, Some(10));
        assert!(f.on(&btn(false, 64.0, 2.0, 0)));
        let p = f.paint();
        assert_eq!(px(&p, x, y0), PLAYHEAD, "released: the playhead line");
        assert_ne!(px(&p, x, y0 - 1), GUIDE, "released: no guide");
    }
}
// ---- STRIAWATCHRELINK (LEDGER SR9181): lost reels said once, the relink word (named tail block) ----
// SR9026's watch skipped a vanished reel file silently on every scan and remembered nothing of a reel that would not
// reopen; both keep their last good frames (the old `Media` stays: `Sources::add` opens before it replaces). RULES:
// * LOST: `WatchSeen.lost` holds (reel, vanished). A reel whose file is gone (no stamp now) and whose recorded stamp is
//   non-empty (it was read before; a file missing at open is not lost) enters once and says
//   `watch: A: <path> is gone; keeps its last frames` on `last_error`; a refused reopen enters with its existing
//   `watch: A: <why>` line as the one message. A successful reload removes the reel; a vanished entry whose file is back
//   unchanged leaves at the next scan; a reel already lost says nothing again. The witness prints `"lost":[..]`.
// * RELINK: `relink <reel> <path>` (a typed word reached through `Face::verb`; not in VERBS) checks the new file against
//   the reel's open media (`Sources::relink_check`: picture size, track layout, duration within one tick), repoints
//   `reel_paths`, forgets the reel's recorded stamp and runs the ONE reload, `watch_sources(None)` (the same reopen,
//   generation, proxy detach + rebuild beside the new path, `cache_sweep`, note, and wait-and-retry while a job holds the
//   sources). No undo step; STRIAWATCHRELINKSAVE (SR9931): the new file rides the document, so it reads dirty. Refused by name as `relink: <reel>: <why>`.
// No lock: face-thread fields. Owed: NLE-WATCH-RELINK-BUTTON, NLE-WATCH-RELINK-SIZE-TEST (NLE-WATCH-RELINK-SAVE BUILT by SR9931, file tail).

impl Face {
    /// STRIAWATCHRELINK (LEDGER SR9181): this scan's vanished reels (`gone`): a vanished entry whose file is back leaves
    /// `lost`; a reel read before and newly gone enters it and is said once on `last_error`.
    pub(super) fn watch_vanished(&mut self, gone: Vec<(String, std::path::PathBuf)>) {
        self.watch_seen.lost.retain(|(r, vanished)| !*vanished || gone.iter().any(|(g, _)| g == r));
        let mut said = Vec::new();
        for (reel, path) in gone {
            if self.watched.iter().find(|(r, _)| *r == reel).is_none_or(|(_, s)| s.is_empty()) {
                continue;
            }
            if self.watch_seen.lost.iter().any(|(r, _)| *r == reel) {
                continue;
            }
            said.push(format!("watch: {reel}: {} is gone; keeps its last frames", path.display()));
            self.watch_seen.lost.push((reel, true));
        }
        if !said.is_empty() {
            let line = said.join("; ");
            self.notes.error = Some(match self.notes.error.take() {
                Some(l) => format!("{l}; {line}"),
                None => line,
            });
        }
    }
    /// STRIAWATCHRELINK (LEDGER SR9181): the `relink <reel> <path>` word; `None` for any other word.
    pub(super) fn relink_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("relink")?;
        if !rest.is_empty() && !rest.starts_with(' ') {
            return None;
        }
        let mut it = rest.trim_start().splitn(2, ' ');
        let reel = it.next().filter(|s| !s.is_empty());
        let path = it.next().map(str::trim).filter(|s| !s.is_empty());
        let (Some(reel), Some(path)) = (reel, path) else {
            self.notes.error = Some("relink: usage: relink <reel> <path>".into());
            return Some(true);
        };
        let reel = reel.to_string();
        if let Err(e) = self.relink(&reel, std::path::Path::new(path)) {
            self.notes.error = Some(format!("relink: {reel}: {e}"));
        }
        Some(true)
    }
    /// STRIAWATCHRELINK (LEDGER SR9181): point `reel` at `path` after [`Sources::relink_check`], then reload it through
    /// `watch_sources` (its note, or its wait-and-retry note while a job holds the sources).
    fn relink(&mut self, reel: &str, path: &std::path::Path) -> Result<(), String> {
        let src = self.state.timeline.source_by_reel(reel).map(|s| s.id).ok_or_else(|| "no such reel".to_string())?;
        self.sources.relink_check_file(src, path).map_err(|e| match e { crate::nle::FileError::Io(e) => format!("{}: {e}", path.display()), e => e.to_string() })?; // DEMUX-READ-SPANS (SR1427)
        match self.reel_paths.iter_mut().find(|(r, _)| r == reel) {
            Some(e) => e.1 = path.to_path_buf(),
            None => self.reel_paths.push((reel.to_string(), path.to_path_buf())),
        }
        self.watched.retain(|(r, _)| r != reel);
        self.watch_sources(None);
        self.state.keep_media_path(src, std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string()).map_err(|e| e.to_string())?; // STRIAWATCHRELINKSAVE (SR9931): the new file on the document, no undo step (file tail)
        Ok(())
    }
    /// STRIAWATCHRELINK (LEDGER SR9181): the lost reels (file gone, or it would not reopen), in the order they were lost.
    pub fn watch_lost(&self) -> Vec<String> {
        self.watch_seen.lost.iter().map(|(r, _)| r.clone()).collect()
    }
}
// ---- STRIASOURCEMARKSDOC (LEDGER SR9180): each reel keeps its own source marks, on the document (named tail block) ----
// The face's source mark writes go through timeline_core's `EditorState::keep_source_marks` (the loaded monitor and its
// reel's `Source::marks`), so a reel loaded again shows its own marks, the document is dirty while they differ from the
// saved ones, and `save` writes them (`* UNA SRCMARK`, timeline_core edl.rs tail). No undo step.

#[cfg(test)]
mod striasourcemarksdoc_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// B's marks survive loading A and B again, and the document's text carries them: reopened, B shows them.
    #[test]
    fn striasourcemarksdoc_face_reel_marks_survive_reload_and_save() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next") && f.verb("in"));
        assert!(f.verb("source A") && f.verb("src-next") && f.verb("src-next") && f.verb("out"));
        assert!(f.verb("source B"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), None)), "B's marks again");
        assert!(f.verb("source A"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, Some(2))), "A's marks again");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let text = timeline_core::edl::write(&f.state.timeline, "SRCMARK").unwrap();
        assert!(text.contains("* UNA SRCMARK A - 2\n* UNA SRCMARK B 1 -\n"), "{text}");
        let (_, src) = synth_fixture();
        let mut g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.verb("source B"));
        assert_eq!(g.state.source_line().as_deref(), Some("source B 00:00:00:00  in 00:00:00:01  out --"));
        assert!(!g.dirty(), "opened: clean");
    }

    /// A source mark dirties the document and makes no undo step; cleared back to the saved marks it reads clean.
    #[test]
    fn striasourcemarksdoc_face_marking_dirties() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next") && f.verb("in"));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, true));
        assert!(f.verb("in"), "in again at its mark clears it");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
    }
}
// ---- STRIANORMALIZESTALE (LEDGER SR9168): a scan cloned before a reload says so on its line (named tail block) ----
// SR9079's reload goes through `Arc::get_mut`, so it lands only once a scan's thread has dropped its clone of the shared
// sources: a normalize or loudness scan that ENDED but is not yet joined (the window SR9116's `export_stale` covers for
// the export) let a reel reload, then reported a reading of the old bytes with no word of it. RULES:
// * GENERATION: `NormalizeJob.sgen` / `LoudnessJob.sgen` are `Face.sources_gen` at the clone (each literal, one line).
// * READS: a normalize scan reads its run's clips' sources (`NormalizeJob::reads`: one clip, or the selection);
//   the loudness measure reads the audio layers of its span (`audio_sources`, the audio half of SR9132's
//   `range_sources`: the measure decodes no video, SR961), taken at the clone; a schedule refusal reads every source.
// * THE ONE RULE: `scan_stale` asks SR9079's `sources_stale` per read source; a stale reading names the reels:
//   `; <A, B> reloaded after the measure started (the reading is of the old bytes)`, appended by `stale_say` to the
//   outcome's line (`last_error`, else the note a `normalize lufs` success puts up) on every outcome. The gain is still
//   set: a reload leaves the timeline untouched, so the scan's selection still stands.
// No lock: face-thread fields, read at the clone and at the join. Owed: NLE-PROXY-WATCH-EXPORT-RULE (`export_stale`
// inlines the generation compare instead of calling `sources_stale`), NLE-PROXY-WATCH-SCAN-WITNESS (the witness's
// normalize / loudness lines carry no stale flag).

impl NormalizeJob {
    /// STRIANORMALIZESTALE (LEDGER SR9168): the sources this scan reads: its run's clips, else the one clip.
    pub(super) fn reads(&self) -> Vec<timeline_core::SourceId> {
        let mut r: Vec<timeline_core::SourceId> = match &self.lufs {
            Some(run) => run.clips.iter().map(|(_, c)| c.src).collect(),
            None => vec![self.clip.src],
        };
        r.sort();
        r.dedup();
        r
    }
}

/// STRIANORMALIZESTALE (LEDGER SR9168): the sources the audio of `span` reads (the schedule's audio runs' layers), sorted
/// and deduplicated; `None` when the schedule refuses.
pub(super) fn audio_sources(tl: &Timeline, span: &std::ops::Range<i64>, idx: &dyn timeline_core::SourceIndex) -> Option<Vec<timeline_core::SourceId>> {
    let mut used = Vec::new();
    for run in timeline_core::schedule::audio_runs(tl, span.clone(), idx).ok()? {
        used.extend(run.layers.iter().map(|l| l.src));
    }
    used.sort();
    used.dedup();
    Some(used)
}

impl Face {
    /// STRIANORMALIZESTALE (LEDGER SR9168): the clause for a reading taken at `sgen` over `reads`, when any of them
    /// reloaded later (SR9079's [`Face::sources_stale`], the one rule); `None` for a fresh reading.
    fn scan_stale(&self, sgen: u64, reads: &[timeline_core::SourceId]) -> Option<String> {
        let reels = self.scan_reels(sgen, reads); // STRIASTALEWITNESS (SR9209): the one walk
        if reels.is_empty() {
            return None;
        }
        Some(format!("{} reloaded after the measure started (the reading is of the old bytes)", reels.join(", ")))
    }
    /// STRIANORMALIZESTALE (LEDGER SR9168): the loudness measure's clause: its range's audio sources, else (a schedule
    /// refusal at the clone) every source of the timeline.
    pub(super) fn loudness_stale(&mut self, j: &LoudnessJob) -> Option<String> { // STRIASTALEWITNESS (SR9209): records the verdict
        match &j.used {
            Some(u) => self.scan_see("loudness", j.sgen, u),
            None => {
                let all: Vec<timeline_core::SourceId> = self.state.timeline.sources.iter().map(|s| s.id).collect();
                self.scan_see("loudness", j.sgen, &all)
            }
        }
    }
    /// STRIANORMALIZESTALE (LEDGER SR9168): append `; <clause>` to the line the outcome put up (`last_error`, else the
    /// note); true when a clause was appended.
    pub(super) fn stale_say(&mut self, clause: &Option<String>) -> bool {
        let Some(c) = clause else { return false };
        if let Some(l) = self.notes.error.as_mut() {
            *l = format!("{l}; {c}");
        } else if let Some(n) = self.notes.note.as_mut() {
            *n = format!("{n}; {c}");
        } else {
            self.notes.error = Some(c.clone());
        }
        true
    }
}
// ---- STRIAENTRYHINT (LEDGER SR9193): the entry line's hint — a known verb's usage, or what Tab would cycle (named tail block) ----
// While the entry line is open and holds a character, `Face::entry_hint` says what the word under the caret can be. In the
// first word: a verb with an `ENTRY_USAGE` row shows its usage, else the count and first `ENTRY_HINT_SHOWN` VERBS matches
// (`verb_matches`). Past it: the count and first matches of `arg_values` (SR9141 / SR9169's table; SR9907's `arg_matches` adds the aac:<k> rates and an unmatched aac:<k> names the rate rule) under the prefix
// `entry_arg_complete` cycles (the `EntryEd.tab` prefix while cycling), else the first word's usage. The usage rows read what
// each refusal reads: `GOTO_USAGE`, `export_usage`, and `tc_units` (which `tc_set`'s refusal reads too). It paints after the
// typed text in the ruler ticks' dimmer ink (`view::TICK`), labels on only, through `paint_message`'s one fold; the entry
// text, every key, the undo stack and the document are unchanged, and nothing paints with the entry closed or empty.
// Owed: NLE-ENTRY-HINT-USAGE-MORE, NLE-ENTRY-HINT-ELIDE, NLE-ENTRY-HINT-WITNESS.





/// STRIAENTRYHINT (SR9193): how many candidates the hint names after their count.
pub use timeline_core::face::ENTRY_HINT_SHOWN; // STRIAFACEENTRY (SR1317): timeline_core::face's

/// STRIAENTRYHINT (SR9193): the gap (px) between the typed text and the hint.
const ENTRY_HINT_GAP: f32 = 8.0;


impl Face {
    /// STRIAENTRYHINT (SR9193): what the word under the entry's caret can be (see the block comment); `None` while the
    /// entry is closed or holds nothing but whitespace, and when nothing is known; first the Seq File offer's run note (STRIASEQFACEDIALOGSCANCOUNT SR10032, file tail).
    pub fn entry_hint(&self) -> Option<String> {
        timeline_core::face::entry_hint(&self.entry, &EntryVocab { offer: &self.seq_offer }, &self.state.timeline) // STRIAFACEENTRY (LEDGER SR1317): timeline_core::face's hint over this face's vocabulary (the Seq File offer first: SR10032)
    }
    /// STRIAENTRYHINT (SR9193): the hint after the painted entry `text` on the message row, in `view::TICK`, at the entry's
    /// own baseline and clip; nothing with labels off, the entry closed, or no hint.
    pub(super) fn paint_entry_hint(&self, c: &mut Canvas, l: Layout, text: &str) {
        let (Some(style), Some(hint)) = (self.labels.as_ref(), self.entry_hint()) else { return };
        let x = (self.tc_split(l) + 4) as f32 + style.width(text) + ENTRY_HINT_GAP;
        let baseline = (l.message_y + l.message_h) as f32 - 4.0;
        let (w, h, order) = (c.w, c.h, po(c.order));
        style.shape(&elide_hint(style, &hint, l.w as f32 - x)).paint(&mut c.px, w, h, w as usize * 4, order, x, baseline, view::TICK, (self.tc_split(l) as i32, l.w as i32)); // STRIAENTRYUSAGE (SR9210): a hint wider than the row ends in an ellipsis (file tail)
    }
}

#[cfg(test)]
mod striaentryhint_tests {
    use super::*;

    /// The entry set to `e` (caret at the end, no cycle), then its hint.
    fn hint(f: &mut Face, e: &str) -> Option<String> {
        f.entry.text = Some(e.to_string());
        (f.entry.caret, f.entry.hist, f.entry.back, f.entry.tab) = Default::default();
        f.entry_hint()
    }

    /// A known verb's usage from the one table; otherwise the count and first candidates of the completion tables; nothing
    /// closed, empty or unknown; the tc refusal still spells its units byte-for-byte; nothing commits.
    #[test]
    fn striaentryhint_usage_and_candidates() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.entry_hint(), None);
        assert_eq!(hint(&mut f, ""), None);
        assert_eq!(hint(&mut f, "goto ").as_deref(), Some("goto <timecode|frames>"));
        assert_eq!(hint(&mut f, "goto 12").as_deref(), Some("goto <timecode|frames>"));
        assert_eq!(hint(&mut f, "tc ").as_deref(), Some("4: timecode frames seconds"));
        assert_eq!(hint(&mut f, "tc f").as_deref(), Some("1: frames"));
        // was: assert_eq!(hint(&mut f, "go").as_deref(), Some("1: goto"));
        assert_eq!(hint(&mut f, "go").as_deref(), Some("7: goto goto-sel goto-edit")); // SR9837 (b): later arcs' goto-* VERBS words also match "go" on the fold
        assert_eq!(hint(&mut f, "tc").as_deref(), Some("tc [timecode / frames / seconds / off]"));
        assert_eq!(hint(&mut f, "qq"), None);
        assert_eq!(hint(&mut f, "size ").as_deref(), Some("2: A B"));
        let n = VIDEO_NAMES.len() + crate::nle_export::AUDIO_NAMES.len() + 1;
        assert!(hint(&mut f, "export ").is_some_and(|h| h.starts_with(&format!("{n}: "))));
        assert!(ENTRY_USAGE.iter().all(|(v, _)| VERBS.contains(v) || ["mark", "rtrim", "slip", "slide"].contains(v))); // STRIAENTRYUSAGE (SR9210): and the typed-only argument words
        f.entry.text = None;
        assert!(f.verb("tc x"));
        assert_eq!(f.notes.error.take().as_deref(), Some("tc: unknown unit x (timecode / frames / seconds / off)"));
        assert_eq!(f.state.undo_depth(), 0);
    }
}
// ---- STRIASEQBIN (LEDGER SR9187): the bin's reel facts and a lost sequence reel's refused click (named tail block) ----
// The bin's painter (`view::paint_bin`) takes the face's facts lookup: an image sequence reel's row names THE reel line
// (`nle::Sources::bin_facts` -> `summary_in`: range, size, rate), a document sequence that failed to open names `lost: <why>`
// instead of passing for an ordinary row. A click on a lost row is refused on the message row by name: no edit, no undo
// step, the document not dirtied (a clip with no media would only fail at the preview). The Shift-release load into the
// source monitor refuses a lost row by the same text (STRIABINMONITOR SR9919, `Face::bin_load`).

impl Face {
    /// STRIASEQBIN: source `id`'s bin facts (`nle::Sources::bin_facts`): a sequence reel's line, a lost reel's
    /// `lost: <why>`, else `None`.
    pub fn bin_facts(&self, id: timeline_core::SourceId) -> Option<String> {
        self.sources.bin_facts(&self.state.timeline, id)
    }
}
// ---- STRIASEQHOLESALL (LEDGER SR9194): `seq-retry all` and the reel line's mark counts (named tail block) ----
// `seq-retry all` runs SR9178's clear over every sequence reel the face's `Sources` holds (nle.rs `Sources::seq_retry_all`):
// no selection needed, a view word (no undo step, not dirty), refusals `seq-retry: all: <why>`; bare `seq-retry` and any
// other argument stay SR9178's. The reel line names the count of each kind of the KEPT strip marks on the reel's clips
// (` marks <m> missing <s> skipped <f> forward`, a zero kind left out): no stat, nothing before the first paint or after a
// retry. Owed NLE-SEQ-HOLES-COUNT-ALL: every tick of the reel, not the visible ones.

impl Face {
    /// STRIASEQHOLESALL (SR9194): `seq-retry all`: a second word `all: no argument`; no sequence reel `all: no image sequence`;
    /// else every reel's skipped record cleared and the kept hole ticks dropped (the next paint recomputes).
    pub(super) fn seqretry_all(&mut self, extra: bool) -> Result<(), String> {
        if extra {
            return Err(String::from("all: no argument"));
        }
        if self.sources.seq_retry_all() == 0 {
            return Err(String::from("all: no image sequence"));
        }
        self.seq_hole_cache = None; self.seq_count_cache = None; // STRIASEQHOLESCOUNTALL (SR9842): the count dropped too (file tail)
        Ok(())
    }
}

/// STRIASEQHOLESALL: the reel line's mark token for source `src`: the kept marks whose tick lies in a clip of `src` on
/// their row, counted missing / skipped / forward; empty with none. A free fn over the face's count cache since
/// STRIAHOSTROADS N (SR1353): `HostFacts` reads it from field borrows.
pub(super) fn seq_marks_fact(cache: &SeqHoleCache, tl: &Timeline, src: timeline_core::SourceId) -> String {
    {
        let Some((_, marks)) = cache.as_ref() else { return String::new() }; // STRIASEQHOLESCOUNTALL (SR9842): every tick of the reel, not the visible ones (file tail)
        let (mut missing, mut skipped, mut forward, mut unserved) = (0usize, 0usize, 0usize, 0usize); // STRIASEQHOLESUPFAIL (SR9858): the unserved count too (file tail)
        for &(row, t, k) in marks {
            if !tl.tracks.get(row).is_some_and(|tr| tr.clips.iter().any(|c| c.src == src && c.at <= t && t < c.end())) {
                continue;
            }
            if k.skipped { skipped += 1 } else { missing += 1 } unserved += usize::from(k.unserved); // STRIASEQHOLESUPFAIL (SR9858): a tick no file serves (file tail)
            if k.forward {
                forward += 1;
            }
        }
        let parts: Vec<String> = [(missing, "missing"), (skipped, "skipped"), (forward, "forward"), (unserved, "unserved")].iter().filter(|p| p.0 > 0).map(|(n, w)| format!("{n} {w}")).collect(); // STRIASEQHOLESUPFAIL (SR9858): the unserved kind (file tail)
        if parts.is_empty() {
            return String::new();
        }
        format!(" marks {}", parts.join(" "))
    }
}
// ---- STRIASEQRELINKUNDO (LEDGER SR9196): undo / redo reopen a sequence reel whose pattern they change (named tail block) ----
// `undo` and `redo` still run through timeline_core's ONE dispatch (`EditorState::verb`), which only swaps the timeline;
// the open files are not in the snapshot. So the face compares each reel's `seq_path` before and after, and reopens a
// reel whose pattern changed from the model through THE document open road (nle.rs `Sources::seq_reopen` ->
// `add_doc_sequence`). A refusal leaves the reel lost and rides `last_error` as `<undo|redo>: <reel>: <why>`; the undo
// stands either way. While an export or a background job holds the sources nothing reopens then (named); the follow is kept (`seq_owed`) and runs when the export ends or at the next acting input (SR9936).
impl Face {
    /// STRIASEQRELINKUNDO (SR9196): the `undo` / `redo` words (taken as `Some(true)`); `None` for any other word. Wholly unreached since fold3 r6: it takes only `undo` / `redo`, and `undo_count_word`, earlier on `Face::verb`'s line, always takes both and calls `seq_follow` itself. Kept on the shared dispatch line.
    pub(super) fn sequndo_verb(&mut self, v: &str) -> Option<bool> {
        if v != "undo" && v != "redo" {
            return None;
        }
        let before = self.state.timeline.sources.clone();
        if let Some(Err(e)) = self.state.verb(v) {
            self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)); // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        self.seq_follow(&before, v);
        Some(true)
    }
    /// STRIASEQRELINKUNDO: reopen every untitled reel in both `before` and the model whose `seq_path` changed, and (STRIASEQAUTOSAVEOPEN SR10177) every untitled reel new since `before` that names a pattern and is not open as a sequence; refusals
    /// joined `; ` on `last_error` as `<v>: <reel>: <why>`.
    pub(super) fn seq_follow(&mut self, before: &[timeline_core::Source], v: &str) {
        let moved: Vec<timeline_core::Source> = self.state.timeline.sources.iter().filter(|s| s.title.is_none() && (before.iter().any(|b| b.id == s.id && b.seq_path != s.seq_path) || (s.seq_path.is_some() && !self.sources.is_seq(s.id) && before.iter().all(|b| b.id != s.id)))).cloned().collect(); // STRIASEQAUTOSAVEOPEN (SR10177): or a reel new since `before` that names a pattern the Sources do not hold open (file tail)
        if moved.is_empty() {
            return;
        }
        self.bg_release(); // STRIASEQLEASEREFUSAL (SR9925): the decode worker's parked lease released first, as watch_sources does (file tail)
        let Some(sources) = std::sync::Arc::get_mut(&mut self.sources) else {
            self.seq_owe(&moved); // STRIASEQUNDOEXPORT (SR9936): the refused follow is kept, run when the holder lets go (file tail)
            self.notes.error = Some(format!("{v}: {SEQ_SOURCES_BUSY}; the reel follows after it ends")); // STRIASEQLEASEREFUSAL (SR9925): the one busy clause (file tail)
            return;
        };
        let errs: Vec<String> = moved.iter().filter_map(|s| sources.seq_reopen(s, self.doc_path.as_deref()).err()).collect();
        for s in &moved { self.pcache.drop_summary(s.id); } // fold3 r6 (SR918): each moved reel was reopened, or dropped as lost on a refusal; its line is read again
        if !errs.is_empty() {
            self.notes.error = Some(format!("{v}: {}", errs.join("; ")));
        }
    }
}

// ---- STRIASOURCEKEPT (LEDGER SR9206): the source monitor reopens from the document (named tail block) ----
// `save` writes the loaded monitor onto the document (timeline_core's `EditorState::keep_source_mon`, `* UNA SOURCEMON`)
// and every face open loads it back here through timeline_core's `EditorState::open_source_mon` (the one load road). A
// saved reel the document lacks, or a tick past it, opens with nothing loaded and the message row names it
// (`sourcemon: <why>`). Loading, stepping or playing the monitor does not dirty the document.

impl Face {
    /// The face with the document's saved source monitor loaded; a refusal is `last_error`.
    pub(super) fn source_mon_opened(mut self) -> Face {
        if let Err(e) = self.state.open_source_mon() {
            self.notes.error = Some(format!("{SOURCEMON_REFUSED}{e}")); // STRIAVIEWSTATEAUTOSAVE (SR9927): the one refusal text, shared with recover (file tail)
        }
        self
    }
}

#[cfg(test)]
mod striasourcekept_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// B loaded and stepped to 3 does not dirty; the saved text carries it and a face opened on it shows B at 3, clean.
    #[test]
    fn striasourcekept_face_reopens_the_saved_monitor() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next") && f.verb("src-next") && f.verb("src-next"));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false), "a monitor change is not an edit");
        f.state.keep_source_mon();
        let text = timeline_core::edl::write(&f.state.timeline, "SOURCEMON").unwrap();
        assert!(text.contains("* UNA SOURCEMON B 3\n"), "{text}");
        let (_, src) = synth_fixture();
        let g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!(g.state.source_line().as_deref(), Some("source B 00:00:00:03  in --  out --"));
        assert_eq!((g.state.undo_depth(), g.dirty()), (0, false), "opened: clean");
    }

    /// A saved reel the document lacks opens the document with nothing loaded, named on the message row.
    #[test]
    fn striasourcekept_face_unknown_reel_opens_unloaded() {
        let (mut tl, src) = synth_fixture();
        tl.source_mon = Some(("Z".to_string(), 1));
        let f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.state.source, None);
        assert_eq!(f.notes.error.as_deref(), Some("sourcemon: no such source"));
        assert_eq!((f.state.timeline.clone(), f.dirty()), (tl, false));
    }
}

// ---- STRIASTALEWITNESS (LEDGER SR9209): the last ended scan's stale verdict for the witness; the export asks the one rule (named tail block) ----
// SR9168's stale clause on a normalize or loudness line reached the witness only inside its `"errors"` text, and SR9116 /
// SR9132's `export_stale` repeated the generation compare inline instead of asking SR9079's `sources_stale`. RULES:
// * EXPORT: `export_stale` asks `sources_stale(Some(s), sgen)` per reloaded entry (one entry per source): one rule, three
//   callers (export, normalize, loudness). Its clause, order and range filter are unchanged.
// * SCAN: `scan_reels` is the one walk (the reels a reading at `sgen` over `reads` names); `scan_stale` builds its clause
//   from it, and `scan_see` (called at both joins where `scan_stale` was) records `(kind, reels)` on `NormalizeScan.seen`
//   on every joined outcome; empty reels: fresh. Read through `scan_seen`; stria-view prints its own `"scan"` object.
// No lock: face-thread fields. An unserved (synchronous) normalize has no clone and no join: nothing is recorded.

impl Face {
    /// STRIASTALEWITNESS (LEDGER SR9209): the reels among `reads` that reloaded after `sgen` (SR9079's
    /// [`Face::sources_stale`], the one rule), in `reads` order.
    fn scan_reels(&self, sgen: u64, reads: &[timeline_core::SourceId]) -> Vec<String> {
        reads
            .iter()
            .filter(|s| self.sources_stale(Some(**s), sgen))
            .map(|s| self.state.timeline.source(*s).map(|x| x.reel.clone()).unwrap_or_else(|| format!("{s:?}")))
            .collect()
    }
    /// STRIASTALEWITNESS (LEDGER SR9209): record the joined scan `kind`'s stale reels, then its clause ([`Face::scan_stale`]).
    pub(super) fn scan_see(&mut self, kind: &'static str, sgen: u64, reads: &[timeline_core::SourceId]) -> Option<String> {
        let reels = self.scan_reels(sgen, reads);
        self.scan.seen = Some((kind, reels));
        self.scan_stale(sgen, reads)
    }
    /// STRIASTALEWITNESS (LEDGER SR9209): `None` before any scan was joined; else the last joined scan's kind
    /// (`normalize` / `loudness`) and the reels it read that reloaded after its clone (empty: fresh).
    pub fn scan_seen(&self) -> Option<(&'static str, &[String])> {
        self.scan.seen.as_ref().map(|(k, r)| (*k, r.as_slice()))
    }
}
// ---- STRIAMATCHFRAME (LEDGER SR9201): the source strip scrub snaps to the matched tick (named tail block) ----
// SR9184 owed NLE-SOURCE-SCRUB-SNAP-PLAYHEAD. `match` (timeline_core's word, VERBS before `help`) loads the reel of the
// clip under the timeline playhead and records the source tick it showed (`SourceMon::matched`); timeline_core::face's `src_snap_tick`
// takes that tick as one more target beside the reel ends and the marks. No match: the same targets as before, so every
// golden and SR9184 test is unchanged. No new face fn: the word rides `Face::verb` into `EditorState::verb`.

#[cfg(test)]
mod striamatchframe_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    fn strip_y(f: &Face) -> f64 {
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        y0 as f64 + 1.0
    }

    /// After `match` at 15 (B 0..10 at 10: tick 5, marks 0 / 10) a press 3 px from tick 5's strip x (32) seeks 5 with the
    /// guide there; the same press with B loaded by `source B` (no matched tick) seeks the raw tick 4, no guide.
    #[test]
    fn striamatchframe_scrub_snaps_to_matched_tick() {
        let mut f = plain();
        f.state.seek(15);
        assert!(f.verb("match"));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.source.as_ref().map(|m| (m.at, m.marks, m.matched)), Some((5, (Some(0), Some(10)), Some(5))));
        assert_eq!(f.state.source_seek(30), Ok(()));
        let y = strip_y(&f);
        assert!(f.on(&btn(true, 29.0, y, 0)));
        assert_eq!((f.state.source.as_ref().map(|m| m.at), f.core.src_snap.guide), (Some(5), Some(5)));
        f.on(&btn(false, 29.0, y, 0));
        let mut g = plain();
        assert!(g.verb("source B"));
        assert_eq!(g.state.source_seek(30), Ok(()));
        let y = strip_y(&g);
        assert!(g.on(&btn(true, 29.0, y, 0)));
        assert_eq!((g.state.source.as_ref().map(|m| m.at), g.core.src_snap.guide), (Some(4), None));
    }

    /// `match` is a view word just before `help`: no undo step, not dirty, the timeline playhead kept; a gap is refused on
    /// the message line by name.
    #[test]
    fn striamatchframe_match_is_a_view_word() {
        { let w = ["match", "match-back", "help"]; let p: Vec<usize> = w.iter().map(|x| VERBS.iter().position(|v| v == x).expect(x)).collect(); assert!(p.windows(2).all(|q| q[0] < q[1]), "{w:?} in this relative order"); } assert_eq!(VERBS.last(), Some(&"help")); // SR9837 (b): the words in this relative order, help last (seat ruling 9's precedent, d7c7fe82e), later arcs' words sit between them on the fold; was: assert_eq!(VERBS[VERBS.len() - 3..], ["match", "match-back", "help"]); // STRIAMATCHREVERSE (SR9224): match-back before help
        let mut f = plain();
        f.state.seek(15);
        assert!(f.verb("match"));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.playhead), (0, false, 15));
        let mut g = plain();
        g.state.seek(22);
        assert!(g.verb("match"));
        assert_eq!(g.notes.error.as_deref(), Some("match: no such clip"));
        assert_eq!(g.state.source, None);
    }
}
// ---- STRIACLIPFIND (LEDGER SR9211): `find-clip <text>`, the clips of a reel selected and stepped through (named tail block) ----
// A typed view word: timeline_core's `EditorState::find` selects every clip whose reel contains the text (the one
// selection road), moves the playhead to the first match at or after it, and a repeat steps to the next. No undo step,
// the document is not dirtied. A success is the face note `find-clip: 3 clips of B` (the text as typed); a refusal is
// `last_error`: a bare word (usage), `@<marker>` (no named markers at this cut: NLE-CLIP-FIND-MARKER), or no match
// (`find-clip: no clip of <text>`, the selection and the playhead as they were).

impl Face {
}

// ---- STRIAENTRYUSAGE (LEDGER SR9210): every argument word's usage — its refusal and the hint read one row (named tail block) ----
// SR9193's `ENTRY_USAGE` holds ONE row per word that takes an argument (goto, export, tc, size, kind, ease, mark, rtrim, slip,
// slide, in, out); timeline_core's words read their const through `timeline_core::editor::usage_of` (SR9238), the face's `in` / `out`
// read `IN_USAGE` / `OUT_USAGE` here. The refusals read the same row: a word the dispatch could not parse at all (bare or
// malformed `mark`, `rtrim`, `slip`, `slide`, which the editor answers `None`) is `<word>: usage: <row>` (`Face::usage_refusal`;
// a word with no row stays no face word); an argument the dispatch refused (`size` Policy / NoSource, `kind` / `ease` on a
// selected transition, a bad timecode for `in` / `out` / `goto` / `slip` / `slide` / `rtrim`) gains `; usage: <row>` after its
// reason (`Face::refusal_usage`, `usage_tail`); a state refusal (`mark out` past the in mark, nothing selected) is unchanged. The
// hint paints at most to the row's right edge: a wider one ends in "…" (`elide_hint`). No undo step, no dirty, the kernel and the
// editor's dispatch unchanged. Owed: NLE-ENTRY-USAGE-KERNEL.

/// STRIAENTRYUSAGE (SR9210): the end of a hint that does not fit the row. NLE-CLIP-NAME-ELIDE-FOLD (SR10169): the core's
/// one char, [`view::ELLIPSIS`].
pub(super) const ENTRY_ELLIPSIS: char = view::ELLIPSIS;

/// STRIAENTRYUSAGE (SR9210): `; usage: <row>` for a word with an [`ENTRY_USAGE`] row, else empty.
pub(super) fn usage_tail(word: &str) -> String {
    timeline_core::face::notes::usage_tail(face_usage(word).as_deref()) // STRIAFACENOTES (SR1322): timeline_core::face's text over this face's usage table (ENTRY_USAGE, WORDROADS)
}

/// STRIAENTRYUSAGE (SR9210): `s` when it is at most `w` px wide in `style`, else its longest head that fits with
/// [`ENTRY_ELLIPSIS`] after it (the ellipsis alone when nothing does). NLE-CLIP-NAME-ELIDE-FOLD (SR10169): through the
/// core's one [`view::elide`] over the shaper's width.
pub(super) fn elide_hint(style: &TextStyle, s: &str, w: f32) -> String {
    view::elide(s, w, |t| style.width(t))
}

impl Face {
    /// STRIAENTRYUSAGE (SR9210): the dispatch answered `None` for `v`: a first word with a usage row is refused with it
    /// (`<word>: usage: <row>`, true); any other word is no face word (false, nothing set).
    pub(super) fn usage_refusal(&mut self, v: &str) -> bool {
        let word = v.split_whitespace().next().unwrap_or("");
        let Some(u) = face_usage(word) else { return false };
        self.notes.error = Some(timeline_core::face::notes::usage_line(word, &u)); // STRIAFACENOTES (SR1322): timeline_core::face's text
        true
    }
    /// STRIAENTRYUSAGE (SR9210): the usage tail for the refusal `e` of `v`, only when `v` carries an argument and `e` is that
    /// argument's: `size` (no such policy / source), `kind` / `ease` (a transition is selected, so the code or word was refused).
    pub(super) fn refusal_usage(&self, v: &str, e: &EditError) -> String {
        timeline_core::face::notes::refusal_usage(&self.state, v, e, face_usage) // STRIAFACENOTES (SR1322): the rule and the text are timeline_core::face's; the usage table is this face's
    }
}

#[cfg(test)]
mod striaentryusage_tests {
    use super::*;

    /// A bare or unparsed argument word is refused with its row; a refused argument gains the row after its reason; a state
    /// refusal and a word with no row are unchanged; the hint reads the same rows; a wide hint ends in the ellipsis; nothing
    /// commits.
    #[test]
    fn striaentryusage_refusals_and_rows() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let before = f.state.timeline.clone();
        for (v, want) in [("rtrim", "rtrim: usage: rtrim in|out <delta>"), ("rtrim in", "rtrim: usage: rtrim in|out <delta>"), ("slip", "slip: usage: slip <delta>"), ("slide sideways", "slide: usage: slide <delta>")] {
            assert!(f.verb(v), "{v}");
            assert_eq!(f.notes.error.take().as_deref(), Some(want), "{v}");
        }
        for v in ["slip+7", "tcx", "bogus"] {
            assert!(!f.verb(v), "{v}");
            assert_eq!(f.notes.error.take(), None, "{v}");
        }
        assert!(f.verb("size Z fill"));
        assert_eq!(f.notes.error.take(), Some(format!("size Z fill: {}; usage: {}", EditError::NoSource, timeline_core::editor::SIZE_USAGE)));
        assert!(f.verb("kind W007"));
        assert_eq!(f.notes.error.take(), Some(format!("kind W007: {}", EditError::Transition)), "nothing selected: no tail");
        for (v, u) in [("in 1:2:3:4:5", IN_USAGE), ("goto x", "goto <timecode|frames>")] {
            assert!(f.verb(v), "{v}");
            let e = f.notes.error.take().unwrap_or_default();
            assert!(e.ends_with(&format!("; usage: {u}")), "{e}");
        }
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&before, 0));
        for w in ["goto", "export", "tc", "size", "kind", "ease", "mark", "rtrim", "slip", "slide", "in", "out"] {
            assert!(face_usage(w).is_some_and(|u| u.starts_with(w)), "{w}");
        }
        f.entry.text = Some("mark".into());
        (f.entry.caret, f.entry.hist, f.entry.back, f.entry.tab) = Default::default();
        assert_eq!(f.entry_hint().as_deref(), Some("mark in|out|clear"));
        f.entry.text = Some("rtrim in ".into());
        assert_eq!(f.entry_hint().as_deref(), Some("rtrim in|out <delta>"));
        let (tl, src) = synth_fixture(); // SR10226: bare `mark` and `mark <name>` are SR835's marker words (LEDGER SR835), never a usage refusal
        let mut g = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.verb("mark"));
        assert_eq!(g.notes.error.take(), None);
        assert!(g.verb("next"));
        assert!(g.verb("mark x"));
        assert_eq!(g.notes.error.take(), None);
        assert_eq!(g.state.timeline.markers.len(), 2);
        let st = TextStyle::new(&["sans"], 11.0);
        let s = "size [<reel> letterbox|fill|stretch|adopt]";
        assert_eq!(elide_hint(&st, s, f32::MAX), s);
        let half = st.width(s) / 2.0;
        let e = elide_hint(&st, s, half);
        assert!(e.ends_with(ENTRY_ELLIPSIS) && st.width(&e) <= half && s.starts_with(e.trim_end_matches(ENTRY_ELLIPSIS)), "{e}");
    }
}
// ---- STRIAMATCHREVERSE (LEDGER SR9224): `match-back` on the face (named tail block) ----
// SR9201 owed NLE-MATCH-FRAME-REVERSE. `match-back` (timeline_core's word, VERBS before `help`) selects the next clip of
// the loaded reel that uses the source playhead tick and seeks the timeline playhead to where it shows it. No new face
// fn: the word rides `Face::verb` into `EditorState::verb`; a refusal lands on the message line by name.

#[cfg(test)]
mod striamatchreverse_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// `match` at 15 then `match-back` from 0: the playhead back on 15, B 0..10 at 10 selected, a view word (no undo
    /// step, not dirty); after `unload` the word is refused on the message line by name.
    #[test]
    fn striamatchreverse_face_round_trip_and_refusal() {
        let mut f = plain();
        f.state.seek(15);
        assert!(f.verb("match"));
        f.state.seek(0);
        assert!(f.verb("match-back"));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.playhead, 15);
        assert_eq!(f.state.selected().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 10)));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        assert!(f.verb("unload"));
        assert!(f.verb("match-back"));
        assert_eq!(f.notes.error.as_deref(), Some("match-back: no such source"));
        assert_eq!(f.state.playhead, 15);
    }
}
// ---- STRIAWITNESSWAIT (LEDGER SR9222): the face's background work by kind, and the one clock tick (named tail block) ----
// `serve`'s clock guard listed the pending predicates inline and its body the ticks inline, and the stria-view witness had
// no token that waits for an export, proxy, normalize, loudness measure or thumbnail decode to end. RULES:
// * BUSY: `busy(kind)` is the one list: each of `BUSY_KINDS` reads its own predicate, `""` any of them, another word
//   false. `serve`'s guard is `playing || hover_pending() || busy("")` (playback and a hover dwell are the clock's own
//   work, not background jobs).
// * TICK: `clock_tick` is the one clock body (`serve` and the witness's `wait` token both call it), the same `|` order.
// * SYNC: an unserved normalize records `("normalize", [])` through SR9209's `scan_see` on each synchronous road.
// No lock: face-thread fields; the jobs are read through their existing predicates.

/// STRIAWITNESSWAIT (SR9222): the background work `Face::busy` names, the words the witness's `wait:<kind>` takes.
pub const BUSY_KINDS: &[&str] = &["export", "proxy", "normalize", "loudness", "thumbs"];

impl Face {
    /// STRIAWITNESSWAIT (SR9222): true while background work of `kind` has not been reported (`""`: any of
    /// [`BUSY_KINDS`]); false for any other word.
    pub fn busy(&self, kind: &str) -> bool {
        match kind {
            "export" => self.exporting(),
            "proxy" => self.proxying(),
            "normalize" => self.normalizing(),
            "loudness" => self.loudness_pending(),
            "thumbs" => self.thumbs_pending(),
            "" => BUSY_KINDS.iter().any(|k| self.busy(k)),
            _ => false,
        }
    }
    /// STRIAWITNESSWAIT (SR9222): one tick of the face clock (`serve`'s body): playback / hover, the export, the loudness
    /// measure, the normalize scan and its progress, the proxy job, the thumbnails; true when the face should repaint.
    pub fn clock_tick(&mut self) -> bool {
        self.tick() | self.export_tick() | self.loudness_tick() | self.normalize_tick() | self.normalize_progress() | self.proxy_tick() | self.thumbs_tick() | self.slip_tick() | self.autosave_tick() // fold: the clock's sibling ticks (the old serve body); STRIATHUMBSBGWAKE (SR9928): the decode worker repaints only on a tick that lands a result (file tail)
    }
}
// ---- STRIATRANSITIONALL (LEDGER SR9217): a refused `transition-all` names its first refused cut (named tail block) ----
// `transition-all [<kind>] [<ticks>]` goes through timeline_core's ONE verb dispatch (one commit); when the add op refuses
// a cut, the message row reads `transition-all: cut at V<n> <tick>: <EditError>` (the fold's first refused cut, nothing
// changed); any other refusal reads `<word>: <EditError>`. `transition-none` keeps `Face::verb`'s generic road.

impl Face {
    /// STRIATRANSITIONALL: the `transition-all` word through the one dispatch; `None` for any other word.
    pub(super) fn transition_all_word(&mut self, v: &str) -> Option<bool> {
        if v.split_ascii_whitespace().next() != Some("transition-all") {
            return None;
        }
        if let Err(e) = self.state.verb(v).unwrap_or(Err(EditError::Transition)) {
            let cut = self.state.transition_all_args(v).and_then(|(kind, dur)| self.state.transition_all_fold(kind, dur).err());
            self.notes.error = Some(match cut {
                Some((t, at, why)) => format!("transition-all: cut at {} {at}: {why}", self.state.timeline.track_label(t)), // STRIATRANSITIONALLMORE (SR9236): the track by kind and number
                None => format!("transition-all: {e}"),
            });
        }
        Some(true)
    }
}
// ---- STRIABINSORT (LEDGER SR9214): the bin's sort and filter words, the face's view of its bin (named tail block) ----
// `bin-sort <doc|name|dur|kind>` orders the bin's rows (bare: the next order of the cycle, the button) and `bin-filter
// <text>` narrows them to the reels whose name or facts contain the text (bare: clears). Both set the face's
// [`view::BinView`] only: no `commit`, no undo step, the document not dirtied, and the kernel Player (which calls
// `EditorState::verb`, never these) never sees them. The painter, the click and the witness all read THE shown order,
// timeline_core view's `bin_shown`; the header names a non-default view on a free slot only.

impl Face {
    /// STRIABINSORT: the bin's sort and filter.
    pub fn bin_view(&self) -> &view::BinView {
        &self.bin_view
    }
    /// STRIABINSORT: the slots the bin's header takes now (0 or 1; `view::bin_top` over the shown rows and the canvas).
    pub fn bin_top(&self) -> usize {
        let h = self.bin().map_or(self.canvas.1, |b| b.canvas.1);
        timeline_core::face::bin_slots(&self.state.timeline, h, &self.bin_view, &BinSrc(&self.sources)) // STRIAFACEBINB (LEDGER SR1310): the core's one header rule (face/bin.rs)
    }
    /// STRIABINSORT: the view words (`Some(repaint)`); `None` for any other word. An unknown order is refused by name.
    pub(super) fn binsort_verb(&mut self, v: &str) -> Option<bool> {
        let (w, rest) = v.split_once(' ').map_or((v, ""), |(w, r)| (w, r.trim()));
        match w {
            "bin-sort" if rest.is_empty() => { self.bin_view.sort = self.bin_view.sort.next(); self.bin_view.desc = false; } // STRIABINSORTMORE (SR9240): the cycle is ascending (file tail)
            "bin-sort" => match self.bin_view.sort_word(rest) { // STRIABINSORTMORE (SR9240): `<order> [desc]`, a repeat toggles (timeline_core view)
                Some((s, d)) => { self.bin_view.sort = s; self.bin_view.desc = d; } // STRIABINSORTMORE (SR9240): the order and its direction (timeline_core view)
                None => self.notes.error = Some(format!("bin-sort: unknown order {rest} ({})", view::BinSort::NAMES.join("|"))),
            },
            "bin-filter" => self.bin_view.filter = rest.to_string(),
            _ => return None,
        }
        Some(true)
    }
}
