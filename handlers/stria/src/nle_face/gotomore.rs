// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 10755-11825,
//! the blocks STRIAGOTOMORE to STRIAPROXYWORKERSCAN, moved whole.

use super::*;

// ---- STRIAGOTOMORE (LEDGER SR9097): relative `goto`, timecode amounts and the face's entry line (named tail block) ----
// `goto +<tc>` / `goto -<tc>` seek from the playhead (`goto_target`, through `timeline_core::edl::tc_delta`, the signed form
// of THE typed reader `tc_entry`; the seek clamps as every seek does). `slip` / `slide <tc>` and `rtrim in|out <tc>` read a
// signed timecode through the same `tc_delta` and are rewritten to editor.rs's integer words, then go through `Face::verb` again
// (THE dispatch, ONE commit); an integer or a text with no `:` / `;` keeps the old road. The entry line: a KEYS action `enter
// <text>` opens it holding `<text> ` (`Ctrl+g` / `Meta+g`: `goto `), `enter` opens it empty (`Ctrl+Return` / `Meta+Return`);
// while open it takes `BrowserText` (appended), `BackSpace`, `Return` / `KP_Enter` (closes, fires the trimmed line through
// `Face::verb`; a word the face does not take is `last_error`) and `Escape` (closes); every other key is taken and ignored.
// It shows on the message row (`message_text`) as `<text>_`, labels on only, so every labels-off golden is byte-identical.
// Owed: NLE-TC-ENTRY-FADE (BUILT by SR9904) / -MARKER (BUILT by SR9915: `marker-move <tc>` in `tc_amount_verb`) / -NUDGE (BUILT by SR9902: `nudge <tc>` in `tc_amount_verb`), NLE-TC-ENTRY-SRCRATE (BUILT by SR9991: `src_rate_amount` in `tc_amount_verb`), NLE-TC-ENTRY-KERNEL, NLE-TC-ENTRY-CURSOR, NLE-TC-ENTRY-APPKIT-CHORD.


impl Face {
    /// `slip` / `slide <tc>`, `rtrim in|out <tc>`, `fade-in` / `fade-out` / `fade-both <tc>` (SR9904: unsigned), `nudge <tc>` (SR9902) and `marker-move <tc>` (SR9915, a position through `goto_target`): the timecode as ticks, then the integer word through
    /// [`Face::verb`]; a refusal is `last_error`. `None` for any other word, or an amount that is an integer or no timecode.
    pub(super) fn tc_amount_verb(&mut self, v: &str) -> Option<bool> {
        let w: Vec<&str> = v.split_whitespace().collect();
        let (word, x) = match w.as_slice() {
            [h @ ("slip" | "slide"), x] => (String::from(*h), *x),
            [h @ ("fade-in" | "fade-out" | "fade-both"), x] => (String::from(*h), *x), // STRIATCENTRYFADE (SR9904): a fade length (file tail)
            ["rtrim", e, x] if timeline_core::editor::EDGE_WORDS.contains(e) => (format!("rtrim {e}"), *x), // STRIAENTRYWORDS (SR9169): the editor's one edge list (file tail)
            ["nudge", x] => (String::from("nudge"), *x), // STRIATCENTRYNUDGE (SR9902): `nudge <tc>` re-enters as `nudge <d>` (`nudge_verb`, one commit)
            ["marker-move", x] if x.contains([':', ';']) => return Some(self.marker_tc_verb(x)), // STRIATCENTRYMARKER (SR9915): a typed position or signed amount re-enters as `marker-move <tick>` (file tail)
            _ => return None,
        };
        if x.parse::<i64>().is_ok() || !x.contains([':', ';']) {
            return None;
        }
        match amount_reader(&word)(x, &self.state.timeline) { // STRIATCENTRYFADE (SR9904): a fade length reads unsigned through `tc_entry` (file tail)
            Ok(d) => Some(self.verb(&format!("{word} {}", self.src_rate_amount(&w, d)))), // STRIATCENTRYSRCRATE (SR9991): slip / rtrim amounts as the selected clip's source ticks (file tail)
            Err(m) => {
                self.notes.error = Some(format!("{}: {m}{}", w[0], usage_tail(w[0]))); // STRIAENTRYUSAGE (SR9210): the usage tail (file tail)
                Some(true)
            }
        }
    }
    /// A KEYS action `enter <text>` opens the entry line holding `<text> `; `enter` opens it empty. `None` for any other action.
    pub(super) fn entry_open(&mut self, act: &str) -> Option<bool> {
        self.entry.open(act) // STRIAFACECORE (LEDGER SR1304): the ONE `enter` rule, `face::route`'s too; STRIAFACEENTRY (SR1317): timeline_core::face's EntryState
    }
    /// While the entry line is open: the typed text, the caret / edit / recall / Tab keys, Return (fire), Escape (close); any
    /// other key is taken and ignored (`Some(false)`). `None` with the line closed, and for every message that is not a key.
    /// STRIAFACEENTRY (LEDGER SR1317): the road is timeline_core::face's `entry_input`; the face performs an accepted line
    /// through its word road (`<line>: not a face word` when it refuses) and an Escape's header drop (SR10040).
    pub(super) fn entry_input(&mut self, msg: &SMessage) -> Option<bool> {
        let ev = self.event(msg);
        let vocab = EntryVocab { offer: &self.seq_offer };
        Some(match timeline_core::face::entry_input(&ev, &mut self.entry, &vocab, &self.state.timeline)? {
            timeline_core::face::Entered::Taken(r) => r,
            timeline_core::face::Entered::Accept(line) => {
                if !self.verb(&line) {
                    self.notes.error = Some(timeline_core::face::not_a_word_note(&line));
                }
                true
            }
            timeline_core::face::Entered::Cancelled => {
                self.drop_track_grab(); // STRIATRACKORDERDRAGESCMORE (SR10040): the Escape this road takes drops a held header too (file tail)
                true
            }
        })
    }
    /// The open entry line as the message row shows it (`<text>_`); `None` while closed.
    pub(super) fn entry_line(&self) -> Option<String> {
        self.entry.line() // STRIAENTRYMORE (SR9118): `<text>_` at the end, `<before>|<after>` inside; STRIAFACEENTRY (SR1317): timeline_core::face's
    }
    /// The open entry line's text; `None` while closed.
    pub fn entry(&self) -> Option<&str> {
        self.entry.text.as_deref()
    }
}

/// STRIAFACEENTRY (LEDGER SR1317): the host face's platform facts for the entry line (timeline_core::face's `EntryFacts`;
/// STRIAWORDROAD B SR1346: the vocabulary and usage text are timeline_core::face::vocab's): its exporter's words, AAC rates,
/// default rate and usage, and the Seq File offer's note.
pub(super) struct EntryVocab<'a> {
    pub(super) offer: &'a Option<(String, usize, usize, u64)>,
}

impl timeline_core::face::EntryFacts for EntryVocab<'_> {
    fn export_words(&self, _tl: &Timeline) -> Vec<String> {
        export_core::words::completions().into_iter().map(String::from).collect() // STRIAENTRYWORDS (SR9169); STRIAEXPORTWORDS (SR1419): THE table's words
    }
    fn aac_rates(&self, tl: &Timeline) -> Vec<String> {
        aac_rate_words(tl) // STRIAENTRYARGAACRATE (SR9907): the rates this exporter names
    }
    fn default_aac_kbps(&self) -> Option<u32> {
        Some(crate::nle_export::DEFAULT_AAC_KBPS)
    }
    fn export_usage(&self) -> Option<String> {
        Some(export_usage())
    }
    fn offer(&self, line: &str) -> Option<String> {
        let (l, i, n, f) = self.offer.as_ref()?;
        (l == line).then(|| seq_offer_text(*i, *n, *f))
    }
}

/// STRIAWORDROAD B (LEDGER SR1346): THE usage line of `verb` on this face (timeline_core::face::vocab's table over this face's
/// exporter): the usage refusal, the argument tail and `notes::refusal_usage` read it.
pub(super) fn face_usage(verb: &str) -> Option<String> {
    timeline_core::face::vocab::entry_usage(&EntryVocab { offer: &None }, verb)
}

/// STRIAWORDROAD B (SR1346): the host tests' doors onto the core vocabulary over this face's facts (their expectations are
/// the pre-move ones, byte for byte).
#[cfg(test)]
pub(super) fn values_at(tl: &Timeline, verb: &str, k: usize) -> Vec<String> {
    timeline_core::face::vocab::arg_values(tl, &EntryVocab { offer: &None }, verb, k)
}
#[cfg(test)]
pub(super) fn matches_at(tl: &Timeline, verb: &str, k: usize, prefix: &str) -> Vec<String> {
    timeline_core::face::vocab::arg_matches(tl, &EntryVocab { offer: &None }, verb, k, prefix)
}
#[cfg(test)]
pub(super) fn rate_hint_at(verb: &str, k: usize, prefix: &str) -> Option<String> {
    timeline_core::face::vocab::aac_rate_hint(&EntryVocab { offer: &None }, verb, k, prefix)
}

pub use timeline_core::face::vocab::{tc_units, AAC_RATE_RULE, ENTRY_USAGE, IN_USAGE, OUT_USAGE, TC_OFF}; // STRIAWORDROAD B (SR1346): the vocabulary's consts and the tc unit words are timeline_core::face::vocab's

#[cfg(test)]
mod striagotomore_tests {
    use super::*;

    /// `goto_target`: a signed entry is relative to the playhead (clamping is the seek's), a bare one absolute.
    #[test]
    fn striagotomore_goto_target_signs() {
        let tl = Timeline::new(25);
        assert_eq!(goto_target("+00:00:01:00", 12, &tl), Ok(37));
        assert_eq!(goto_target("-5", 12, &tl), Ok(7));
        assert_eq!(goto_target("00:00:01:00", 12, &tl), Ok(25));
        assert_eq!(goto_target("-20", 12, &tl), Ok(-8), "the seek clamps, not the reader");
        assert!(goto_target("+", 12, &tl).is_err());
    }
}

// ---- STRIAEXPORTRANGEBAND (LEDGER SR9099): the running entry's name and the queue depth on the band (named tail block) ----
// The running row (`Face::message_text`) carries ` -> <name>` between the cloud's unchanged `job_line` and SR971's
// `waiting_note` while requests wait, or when the running job is a named entry (`ExportJob.named`: started from the
// queue by SR914's `start_request`, or started idle by SR9075's `export marker(s)`), so the last queued entry and a lone
// marker entry stay named; a lone plain export reads exactly as before. The name is `entry_name`, SR932's rule lifted
// once (export-list calls it). The painted 2 px export band gains one `view::TICK` notch per waiting request at its
// right end (`paint_queue_depth`); none waiting paints nothing, so every golden is byte-identical. NLE-EXPORT-QUEUE-PLAIN
// needs no code: SR881's `export_or_queue` already queues a plain export behind a running one (busy only when full).
// Face thread only, no lock. Owed: NLE-EXPORT-QUEUE-BAND-WITNESS, NLE-EXPORT-QUEUE-BAND-KERNEL.

/// STRIAEXPORTRANGEBAND (SR9099): an export entry's name: its directory's last component, else the whole path
/// (SR932's export-list rule, the one copy).
pub(super) fn entry_name(dir: &std::path::Path, marker: Option<&str>) -> String { // STRIAEXPORTNAMES (SR9124): the marker's real name first
    if let Some(m) = marker { return m.to_string(); } dir.file_name().map_or_else(|| dir.display().to_string(), |f| f.to_string_lossy().into_owned())
}

impl Face {
    /// Mark the running job as a named entry when `res` says it started.
    pub(super) fn mark_named(&mut self, res: &Result<(), String>) {
        if let (Ok(()), Some(j)) = (res, self.export.as_mut()) {
            j.named = true;
        }
    }
    /// The running entry's name while the row names it: a named entry, or any request waiting; `None` otherwise.
    pub fn export_running_name(&self) -> Option<String> {
        self.export.as_ref().filter(|j| j.named || !self.export_queue.is_empty()).map(|j| entry_name(&j.dir, j.marker.as_deref())) // STRIAEXPORTNAMES (SR9124): the marker's real name
    }
    /// The running row's name part: ` -> <name>` ([`Face::export_running_name`]), else empty.
    pub(super) fn running_note(&self) -> String {
        timeline_core::face::notes::running_note(self.export_running_name().as_deref()) // STRIAFACENOTES (SR1322): timeline_core::face's text; the running job is this face's
    }
}

/// STRIAEXPORTRANGEBAND (SR9099): the queue depth over the export band: `n` (at most [`EXPORT_QUEUE_MAX`]) notches on the
/// band's rows (`tracks_y - EXPORT_BAND_H .. tracks_y`), notch i at x `w - 4(i + 1) .. w - 4(i + 1) + 2`, in `view::TICK`.
/// `n == 0` paints nothing.
pub(super) fn paint_queue_depth(px: Vec<u8>, l: Layout, order: PixelOrder, n: usize) -> Vec<u8> {
    if n == 0 {
        return px;
    }
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    let y1 = l.tracks_y as i64;
    for i in 0..n.min(EXPORT_QUEUE_MAX) as i64 {
        let x0 = l.w as i64 - 4 * (i + 1);
        c.rect(x0, y1 - EXPORT_BAND_H as i64, x0 + 2, y1, view::TICK);
    }
    c.px
}
// ---- STRIASEQFACE (LEDGER SR9088): the `seqrate` word on the selected clip's sequence reel (named tail block) ----
// `seqrate [<N|N/D|N.F>]` sets the selected clip's image-sequence reel rate (bare: the next of `nle::SEQ_FACE_RATES`): the
// host computes the rate and the reel's length at it (`Sources::seq_rerate`, it knows the file count) and timeline_core commits
// both in ONE step (`EditorState::set_seq_rate`), so undo restores them and the face reads dirty. The render, the schedule's
// length check, the save and the message row's reel line (`Sources::summary_in`) follow the model's rate. Refusals ride
// `last_error` as `seqrate: <why>`. Not an `EditorState::verb` word: the kernel Player opens no sequence.
impl Face {
    /// STRIASEQFACE (SR9088): the `seqrate` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    pub(super) fn seqrate_verb(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        if w.next() != Some("seqrate") {
            return None;
        }
        let (arg, extra) = (w.next(), w.next());
        if let Err(e) = self.seqrate(arg, extra.is_some()) {
            self.notes.error = Some(format!("seqrate: {e}"));
        }
        Some(true)
    }
    /// STRIASEQFACE: the word's work: nothing selected `EditError::NoClip`'s text; else `<reel>: <why>` for a second
    /// argument, a reel that is no sequence, a bad rate (nle.rs `seq_rerate`) or a clip past the new length.
    fn seqrate(&mut self, arg: Option<&str>, extra: bool) -> Result<(), String> {
        let c = self.state.selected().ok_or_else(|| EditError::NoClip.to_string())?;
        let name = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone());
        if extra {
            return Err(format!("{name}: one rate word"));
        }
        let Some((rate, dur)) = self.sources.seq_rerate(&self.state.timeline, c.src, arg).map_err(|e| format!("{name}: {e}"))? else { return Ok(()) };
        self.state.set_seq_rate(c.src, rate, dur).map_err(|e| format!("{name}: {e}"))
    }
}

// ---- STRIAKMETERRESET (LEDGER SR9101): `!` is the meters-reset word on both faces (named tail block) ----

#[cfg(test)]
mod striakmeterreset_tests {
    use super::*;

    /// M3: `!` (text) is a KEYS row for `meters-reset` (the kernel Player's EDIT_KEYS byte): it clears every latch and
    /// hold, pushes no undo step, does not dirty the document, and the help names it on the meters-reset row.
    #[test]
    fn striakmeterreset_bang_is_meters_reset() {
        assert!(KEYS.contains(&("!", "meters-reset")));
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].clips.iter_mut().for_each(|c| *c = c.gained(2400));
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.verb("play");
        face.tick();
        face.tick();
        face.verb("play");
        assert_eq!(face.meter_clipped(), &[Some(1), None]);
        let (undo, dirty) = (face.state.undo_depth(), face.dirty());
        assert!(face.on(&SMessage::BrowserText("!".into())));
        assert!(face.meter_clipped().is_empty() && !face.meter_hold_pending());
        assert_eq!((face.state.undo_depth(), face.dirty()), (undo, dirty));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        let rows = help_rows();
        let row = rows.iter().find(|r| r.1 == help_phrase("meters-reset")).expect("a meters-reset help row");
        assert!(row.0.split(" / ").any(|k| k == "!"), "{:?}", row.0);
    }
}

// ---- STRIAXFORMHOVER (LEDGER SR9107): the hovered placement handle on the preview picture (named tail block) ----
// NLE-XFORM-HANDLES-HOVER on the face: `paint_role`'s paint line hands [`Face::xform_hover`] to timeline_core's
// `view::paint_xform_hover`: on the one-Surface face, the corner a press at THE pointer (`self.pointer`, the pointer the face
// already keeps) would grab (`view::XformDrag::hover` over the painted state, layout and still); `Face::hover`'s first line
// compares [`Face::xform_hover_corner`] before and after the move, so a bare move repaints only when that corner changed.
// NLE-XFORM-HOVER-DRAG: a live corner drag's held corner is the same square (no new state). Nothing on the tracks Surface,
// under the help, or on the split preview Surface without a drag (its pointer is not the face's: NLE-XFORM-HOVER-SPLIT).

impl Face {
    /// STRIAXFORMHOVER (SR9107): the drag whose `corner` is highlighted on `role`'s paint of `st` over layout `l`
    /// (STRIAFACEBINC, LEDGER SR1311: timeline_core::face's `xform_hover`).
    pub(super) fn xform_hover(&self, st: &EditorState, l: Layout, role: Role) -> Option<view::XformDrag> {
        timeline_core::face::xform_hover(&self.core, st, l, role, self.help.shown, self.still_size())
    }
}

// ---- STRIAKGAINENV (LEDGER SR9111): the press takes timeline_core's ONE press order (named tail block) ----
// The begins the press tried before `begin_with` (the transition edge, the widget pick, the envelope) are timeline_core's
// `Drag::begin_grab`, the same list the kernel Player's `edit_press` calls: Shift adds to the set and skips the envelope,
// Alt / Option turns snapping off, Ctrl / Cmd is the slip modifier and skips the envelope.
// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).
// ---- STRIASOURCEGHOST (LEDGER SR9115): the source frame following a source drag (named tail block) ----
// `paint_role`'s Tracks / Whole chain folds timeline_core view's `paint_source_ghost` over `paint_drag`: while a source
// drag's pointer is over the tracks, a framed thumb of `self.still` (during a source drag, the loaded source's frame the
// preview band rendered: `Drag::shown` carries the source) sits above the pointer. A tracks-only paint outside
// `frames` shows the last preview paint's still. Nothing else paints differently.

#[cfg(test)]
mod striasourceghost_tests {
    use super::*;
    use timeline_core::SourceId;

    fn loaded() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.state.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        f.state.source.as_mut().unwrap().marks = (Some(1), Some(3));
        f
    }

    fn at(px: &[u8], w: u32, x: i64, y: i64) -> [u8; 4] {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    }

    /// One Surface: a source drag over V1 paints the GUIDE-outlined ghost above the pointer, the still being the loaded
    /// source's frame; after the release the ghost is gone.
    #[test]
    fn striasourceghost_one_surface_ghost_follows_the_drag() {
        let mut f = loaded();
        let l = f.layout();
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        let (x, y) = l.point(0, 15);
        assert!(f.on(&SMessage::BrowserMouseMove(x, y, 0)));
        let px = f.paint();
        let want = preview(&f.state.source_view().unwrap(), &f.sources, 0).unwrap();
        assert!(want.is_some(), "B's frame");
        assert_eq!(f.still().cloned(), want, "the ghost's still is the source's frame");
        let (x0, y0) = view::ghost_box(&l, (x, y));
        let foot = y0 + THUMB_H - 1;
        assert_eq!(at(&px, l.w, x0, foot), GUIDE);
        assert_eq!(at(&px, l.w, x0 + THUMB_W - 1, foot), GUIDE);
        assert!(f.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }));
        assert!(f.dragging().is_none());
        let after = f.paint();
        assert_ne!(at(&after, l.w, x0, foot), GUIDE, "no ghost without a live source drag");
    }

    /// Split: the tracks Surface's blit carries the ghost at the translated pointer; the preview's carries none.
    #[test]
    fn striasourceghost_split_tracks_surface_carries_the_ghost() {
        let mut f = loaded().on_surfaces(0, 1);
        let ph = f.split().unwrap().preview_canvas.1 as f64;
        let l = f.layout();
        let (x, yt) = l.point(0, 15);
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        let before = f.paint_role(Role::Preview);
        assert!(f.on(&SMessage::BrowserMouseMove(x, yt + ph, 0)));
        let frames = f.frames();
        let SMessage::SurfaceBlit { pixels: preview_px, .. } = &frames[0] else { panic!("not a blit") };
        let SMessage::SurfaceBlit { pixels: tracks_px, width, .. } = &frames[1] else { panic!("not a blit") };
        assert_eq!(preview_px, &before, "the preview Surface paints no ghost");
        let (x0, y0) = view::ghost_box(&l, (x, yt));
        assert_eq!(at(tracks_px, *width, x0, y0 + THUMB_H - 1), GUIDE);
        assert_eq!(at(tracks_px, *width, x0, y0), GUIDE);
    }
}

// ---- STRIAPROXYSCAN (LEDGER SR9116): the caches and the export judged by the one sources generation (named tail block) ----
// SR9079's `stale_in` dropped a head or a peak table whose job was IN FLIGHT across a reload, but what the face had CACHED
// before the reload stayed: `wave_fill`, `Thumbs::fill` and `fill_strip` ask only for absent keys, so the band painted the old
// media's heads, filmstrip tiles and table for the face's life. And an export whose thread had ended (its clone dropped) but
// was not yet joined let a reload through, then reported a file of the old media with no word of it. RULES:
// * CACHE: `WavePeaks.swept` is the generation of the last sweep. `watch_sources` calls `cache_sweep` once after its loop
//   (beside `trans_still = None`): every `WavePeaks.map` / `Thumbs.map` entry whose source reloaded after `swept`
//   (`stale_in`, the one rule) goes, then `swept` takes `sources_gen`. No job can have inserted at the new generation yet
//   (jobs are sent only from a paint), so the sweep drops exactly the old media's entries; the next paint asks again (on the
//   face's thread, or SR997's worker at the new lease); an old job's queued result is still dropped by `drain_bg`. Another
//   source's entries stay. SR9071 / SR9098's peak FILE cache keys a table by the media's size and mtime, so a reloaded reel
//   misses it by its stamp: the sweep and the file cache agree.
// * EXPORT: `ExportJob.sgen` is the generation at its clone; `finish_export`, after its line is built, calls `export_stale`:
//   any source reloaded later (`sources_stale(None, ..)`) appends `; <reels> reloaded after the export started (it holds
//   the old media)` to every outcome. `job_line` / `export_eta` / `export_json` are untouched.
// No lock: the generation is the face thread's own field. Owed: NLE-PROXY-WATCH-EXPORT-WITNESS (stria-view `export_json`
// carries no stale flag), NLE-PROXY-WATCH-PREVIEW (the clause names every reloaded reel, not only those in the range).

impl Face {
    /// STRIAPROXYSCAN (LEDGER SR9116): drop every cached head, tile and peak table of a source reloaded since the last sweep.
    pub(super) fn cache_sweep(&mut self) {
        let swept = self.peaks.swept;
        if self.sources_gen == swept {
            return;
        }
        let reloaded = &self.reloaded;
        self.peaks.map.retain(|id, _| !stale_in(reloaded, Some(*id), swept));
        self.peaks.thumbs.map.retain(|k, _| !stale_in(reloaded, Some(k.0), swept));
        self.peaks.swept = self.sources_gen;
    }
    /// STRIAPROXYSCAN (LEDGER SR9116): an export cloned at `sgen` before a reload: its result line names the reloaded reels.
    pub(super) fn export_stale(&mut self, sgen: u64, used: Option<&[timeline_core::SourceId]>) { // STRIAPROXYWORKERSCAN (SR9132): `used`, the range's reels (None: every reel)
        let reels = self.stale_reels(sgen, used); if reels.is_empty() { // STRIAEXPORTAGAINSOURCES (SR9900): the one test lifted by a move into `stale_reels` (file tail); STRIAPROXYWORKERSCAN (SR9132): a reload of a reel the range never reads says nothing
            return;
        }
        let clause = format!("{} reloaded after the export started (it holds the old media)", reels.join(", ")); self.watch_seen.export = Some(reels);
        self.notes.error = Some(match self.notes.error.take() {
            Some(l) => format!("{l}; {clause}"),
            None => clause,
        });
    }
}

// ---- STRIAGAINENVDEL (LEDGER SR9110): a Shift-click on an envelope point removes it (named tail block) ----
// The unmoved release of a Shift press on a point of the selected audio clip's painted envelope (timeline_core's
// `Drag::gain_env_removal`) is ONE `set_selected_gain_env` of the envelope without it; the NOTE reads `env: removed at
// <tick>, <n> points` (the point's timeline tick, the points left); a refusal stays `drag: <EditError>` on `last_error`.
impl Face {
    /// The note of a Shift-click's envelope point removal (`face::release`'s `EnvDel`, committed or refused; STRIAFACEDRAG SR1308).
    pub(super) fn gain_env_del_note(&mut self, c: timeline_core::Clip, s: i64, points: usize, r: Result<(), EditError>) -> bool {
        match timeline_core::face::notes::gain_env_del_said(&c, s, points, &r) { // STRIAFACENOTES (SR1320): timeline_core::face's text
            Said::Note(n) => self.notes.set(Some(n)),
            Said::Error(e) => self.notes.error = Some(e),
        }
        true
    }
}

// ---- STRIAOPACITYDRAGPT (LEDGER SR9113): the opacity point drag's press and its note (named tail block) ----
// A press with no Shift / Ctrl / Cmd on the selected video clip's painted opacity curve begins timeline_core's opacity point
// drag (`Drag::begin_opacity_key`, before `begin_with`, as the transition edge); the release's generic `Drag::finish` is its
// ONE `set_selected_opacity_keys`, `Drag::shown` its preview. After the commit the NOTE reads `opacity key: <pct> % at
// <tick>` (SR9048's words: the landed point's percent and timeline tick); a refusal stays `drag: <EditError>` on `last_error`.
// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).
// ---- STRIAXFORMALIGNED (LEDGER SR9126): the split preview Surface's own pointer for the placement hover (named tail block) ----
// NLE-XFORM-HOVER-SPLIT: `takes` drops the split preview Surface's pointer messages (the face's `pointer` is the tracks
// Surface's), and the placement drag already reads that Surface's own coordinates (`xform_drag_surface`). `Face::on`'s first
// call is [`Face::xform_split_pointer`]: every pointer message of the preview Surface writes `xform_at` (a drag's moves and
// release too, so the hover after a release stands where the pointer is); a bare move there (no placement drag live)
// returns whether the lit corner changed; a button goes on to `xform_drag_on`. A pointer message of any other Surface (tracks, bin)
// clears `xform_at`; when a corner was lit it runs `Face::on` once more (the cleared field makes this call fall through)
// and asks the repaint that unlights it. `xform_hover` reads `xform_at` for `Role::Preview`: the corner is still the press
// rule's (`view::XformDrag::hover`), the square still `view::paint_xform_hover`. NLE-XFORM-HOVER-LEAVE built by SR9929 (any
// Surface but the preview clears it); owed NLE-XFORM-HOVER-LEAVE-BUS (no bandy leave message: a pointer that leaves for no Surface keeps the last lit corner).

impl Face {
    /// STRIAXFORMALIGNED (SR9126): the split preview Surface's pointer kept for the hover (`Some(repaint)` for a bare move
    /// there, or another Surface's message that unlit a corner); `None` hands the message on. STRIAFACEBINC (LEDGER SR1311): the
    /// road is timeline_core::face's `xform_split`; a re-offer runs the message from the top here.
    pub(super) fn xform_split_pointer(&mut self, msg: &SMessage) -> Option<bool> {
        let ev = self.event(msg);
        let mut none = |_: &EditorState| None;
        let at = self.preview_at(&mut none);
        match timeline_core::face::xform_split(&ev, &mut self.core, &self.state, &at)? {
            timeline_core::face::SplitPointer::Repaint(r) => Some(r),
            timeline_core::face::SplitPointer::Reoffer => {
                let _ = self.on(msg);
                Some(true)
            }
        }
    }
}

// ---- STRIASOURCESCRUB (LEDGER SR9114): the source ruler's drag scrubs the source with the one scrub burst; its timecode labels (named tail block) ----
// A button press on STRIASOURCEPLAY's strip (`Face::source_ruler_input`) starts a source scrub ([`Face::src_scrub`]: the
// role whose layout maps x); while it lives each `BrowserMouseMove` from the press's Surface seeks the source to the tick
// under x (clamped to the strip's width, any y) and the release does the last seek, ends it and is taken (so it is not
// `release`'s click). Each tick-changing step sounds through STRIAAUDIOSCRUB's ONE `scrub_burst`, run over the reel by
// [`Face::on_source_reel`] (the one reel swap `source_tick` also uses): one render through `PlaySink`, its still keyed on
// the source tick, nothing without a device. A source step the drain gate refuses is dropped, not retried (SR988's retry
// reads the timeline playhead). With labels on, [`paint_source_labels`] draws the source playhead's timecode and each
// mark's in the [`SRC_LABEL_H`] rows above the strip (`EditorState::source_tc`); labels off or nothing loaded: unchanged.

/// The rows above the source ruler strip its timecode labels take (px); no labels on a band shorter than this above it.
pub const SRC_LABEL_H: u32 = 12;


/// With `labels` on and a source loaded: the source playhead's timecode, then each set mark's, each centred on its x on the
/// strip and clamped inside the width, baseline 2 px above the strip; a label that would overlap one already drawn is
/// skipped (the playhead's wins). Labels off, nothing loaded, no strip or under [`SRC_LABEL_H`] above it: `px` unchanged.
pub(super) fn paint_source_labels(px: Vec<u8>, l: Layout, order: PixelOrder, st: &EditorState, labels: Option<&TextStyle>) -> Vec<u8> {
    let Some(style) = labels else { return px };
    let Some(m) = st.source.as_ref() else { return px };
    let Some(dur) = st.timeline.source(m.src).map(|s| s.duration.max(1)) else { return px };
    let Some((y0, _)) = src_ruler_band(l) else { return px };
    if y0 < SRC_LABEL_H as i64 {
        return px;
    }
    let w = l.w as f32;
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    let mut kept: Vec<(f32, f32)> = Vec::new();
    for t in [Some(m.at), m.marks.0, m.marks.1].into_iter().flatten() {
        let s = st.source_tc(t);
        let tw = style.width(&s);
        let cx = (t.clamp(0, dur) * l.w as i64 / dur) as f32;
        let x = (cx - tw / 2.0).clamp(0.0, (w - tw).max(0.0));
        if kept.iter().any(|&(a, b)| x < b && a < x + tw) {
            continue;
        }
        kept.push((x, x + tw));
        view::Text::text(&mut Labels(style, None), &mut c, &s, x, y0 as f32 - 2.0, (0, l.w as i32));
    }
    c.px
}

impl Face {
    /// `f` over an editor holding the loaded source's reel (`EditorState::source_reel`) seeked to the source playhead,
    /// swapped into `self.state` and back: `f`'s result and where it left the reel playhead. `None` when nothing is loaded.
    pub(super) fn on_source_reel<R>(&mut self, f: impl FnOnce(&mut Face) -> R) -> Option<(R, i64)> {
        let reel = self.state.source_reel()?;
        let at = self.state.source.as_ref()?.at;
        let mut inner = EditorState::new(reel);
        inner.seek(at);
        let outer = self.swap_reel(inner); // STRIASOURCEMEMORY (SR9129): the editor and the play memory swap together
        let r = f(self);
        let got = self.state.playhead;
        let _ = self.swap_reel(outer);
        Some((r, got))
    }
    /// STRIAAUDIOSCRUB's `scrub_burst` for a source step off source tick `prev`, over the reel; a refusal it records is kept
    /// as the source's own (the record tagged `ScrubHead::Source`, STRIASOURCESCRUBORDER), a pending timeline record dropped.
    pub(super) fn source_scrub_burst(&mut self, prev: i64) {
        let owed = into_reel(self.play.scrub_retry.take()); // STRIASOURCESCRUBORDER (SR9162): re-tagged for the reel, a timeline record dropped; STRIASOURCESCRUBMORE (SR9149): the source's own record rides into the reel
        if self.on_source_reel(|f| { f.play.scrub_retry = owed; f.scrub_burst(prev) }).is_some() {
            self.play.scrub_retry = out_of_reel(self.play.scrub_retry.take()); // STRIASOURCESCRUBORDER (SR9162): tagged as the source's; STRIASOURCESCRUBMORE (SR9149): the gate's record kept as the source's (the timeline's dropped)
        }
    }
    /// While a source scrub lives: a `BrowserMouseMove` from the press's Surface seeks the source to the tick under x and
    /// sounds it (`Some(moved)`); a `BrowserButton` up does the same, ends the scrub and is taken (`Some(true)`). The help
    /// showing, nothing loaded or no strip ends the scrub (`None`). Anything else, or no scrub: `None`.
    pub(super) fn source_scrub_input(&mut self, msg: &SMessage) -> Option<bool> {
        let (ev, at) = (self.event(msg), self.source_at());
        let s = timeline_core::face::source_scrub(&ev, &mut self.core, &mut self.state, &at)?; // STRIAFACEBIN (LEDGER SR1309): the scrub step is timeline_core::face's
        self.sourced(&s);
        Some(s.repaint)
    }
    /// STRIAFACEBIN (LEDGER SR1309): perform a source strip press or scrub step's sound ([`timeline_core::face::Effect::SourceScrub`])
    /// through STRIAAUDIOSCRUB's burst over the reel.
    pub(super) fn sourced(&mut self, s: &timeline_core::face::Sourced) {
        if let timeline_core::face::Effect::SourceScrub(prev) = s.effect() {
            self.source_scrub_burst(prev);
        }
    }
    /// The source roads' facts (`timeline_core::face::SourceAt`): the help showing, the face's own layout and the preview
    /// Surface's, each with the message row as the labels have it.
    pub(super) fn source_at(&self) -> timeline_core::face::SourceAt {
        let m = self.labels.is_some();
        timeline_core::face::SourceAt { help: self.help.shown, face: self.layout_for(Role::Whole).with_message(m), preview: self.layout_for(Role::Preview).with_message(m) }
    }
}

#[cfg(test)]
mod striasourcescrub_tests {
    use super::playaudio_tests::{face, pushes};
    use super::*;

    fn plain(w: u32, h: u32) -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (w, h), PixelOrder::Rgba, false)
    }

    fn btn(down: bool, x: f64, y: f64, s: u32) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: s }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// A press on the strip then moves scrub the source per tick (any y, x clamped); the release does the last seek and is
    /// taken; the timeline playhead, undo and the document stay; after the release a move is not the strip's.
    #[test]
    fn striasourcescrub_drag_seeks_the_source_per_move() {
        let mut f = plain(320, 160);
        let tl0 = f.state.timeline.clone();
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        assert!(f.verb("source B"));
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0, 0)));
        assert_eq!((at(&f), f.core.src_scrub), (Some(5), Some(Role::Whole)));
        assert!(f.on(&SMessage::BrowserMouseMove(160.0, 2.0, 0)), "any y");
        assert_eq!(at(&f), Some(25));
        assert!(!f.on(&SMessage::BrowserMouseMove(161.0, 2.0, 0)), "the same tick: no repaint");
        assert!(f.on(&btn(false, 400.0, 2.0, 0)), "the release is taken");
        assert_eq!((at(&f), f.core.src_scrub), (Some(49), None), "x clamped to the strip's width");
        f.on(&SMessage::BrowserMouseMove(32.0, y0 as f64 + 1.0, 0));
        assert_eq!(at(&f), Some(49), "the scrub ended");
        assert_eq!((f.state.playhead, &f.state.timeline, f.state.undo_depth(), f.dirty()), (0, &tl0, 0, false));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// On the split preview Surface the press, its moves and its release scrub the source; a move from the tracks Surface is
    /// not the strip's.
    #[test]
    fn striasourcescrub_drag_on_the_split_preview() {
        let mut s = plain(320, 160).on_surfaces(0, 1);
        assert!(s.verb("source B"));
        let (p0, _) = src_ruler_band(s.layout_for(Role::Preview).with_message(false)).unwrap();
        assert!(s.on(&btn(true, 80.0, p0 as f64 + 1.0, 0)));
        assert_eq!((at(&s), s.core.src_scrub), (Some(12), Some(Role::Preview)));
        assert!(s.on(&SMessage::BrowserMouseMove(160.0, 5.0, 0)));
        assert_eq!(at(&s), Some(25));
        s.on(&SMessage::BrowserMouseMove(0.0, 5.0, 1));
        assert_eq!(at(&s), Some(25), "the tracks Surface's move is not the strip's");
        assert!(s.on(&btn(false, 0.0, 5.0, 0)));
        assert_eq!((at(&s), s.core.src_scrub, s.state.playhead), (Some(0), None, 0));
    }

    /// With a device a strip press and each tick-changing move is ONE render through the play road (one push), the paint
    /// takes that render (the reel's frame at the source tick); the same tick renders nothing; no retry is left recorded.
    #[test]
    fn striasourcescrub_step_sounds_through_the_one_scrub_burst() {
        let (mut f, log) = face();
        assert!(f.verb("source B"));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        log.lock().unwrap().clear();
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0, 0)));
        assert_eq!((at(&f), f.played().renders, pushes(&log).len()), (Some(5), 1, 1));
        let _ = f.frames();
        assert!(f.play.pending.is_none(), "the paint took the scrub step's still");
        let want = preview(&f.state.source_reel().unwrap(), &f.sources, 5).unwrap();
        assert_eq!(f.still().cloned(), want, "B's frame 5");
        f.on(&SMessage::BrowserMouseMove(33.0, 2.0, 0));
        assert_eq!((at(&f), f.played().renders), (Some(5), 1), "the same tick sounds nothing");
        assert!(f.on(&SMessage::BrowserMouseMove(160.0, 2.0, 0)));
        assert_eq!((at(&f), f.played().renders, pushes(&log).len()), (Some(25), 2, 2));
        assert!(!f.scrub_pending(), "no retry recorded for a source step");
        assert!(f.on(&btn(false, 160.0, 2.0, 0)));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.playing), (0, 0, false));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// Unload during the drag ends the scrub: the next move is not the strip's.
    #[test]
    fn striasourcescrub_unload_ends_the_scrub() {
        let mut f = plain(320, 160);
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        assert!(f.verb("source B"));
        assert!(f.on(&btn(true, 32.0, y0 as f64 + 1.0, 0)));
        assert!(f.verb("unload"));
        assert_eq!(f.source_scrub_input(&SMessage::BrowserMouseMove(160.0, 2.0, 0)), None);
        assert_eq!((f.core.src_scrub, f.state.source.as_ref()), (None, None));
    }

    /// Labels paint the source playhead's timecode (and each mark's not under it) only above the strip, only with labels
    /// on and a source loaded; a mark at the playhead adds nothing (its label would overlap).
    #[test]
    fn striasourcescrub_labels_only_with_labels_on_and_loaded() {
        let mut f = plain(320, 160);
        let l = f.layout_for(Role::Whole).with_message(true);
        let (y0, _) = src_ruler_band(l).unwrap();
        let style = TextStyle::new(&["sans"], 11.0);
        let blank = vec![0u8; 320 * 160 * 4];
        let lab = |f: &Face, s: Option<&TextStyle>| paint_source_labels(blank.clone(), l, PixelOrder::Rgba, &f.state, s);
        assert_eq!(lab(&f, Some(&style)), blank, "nothing loaded");
        assert!(f.verb("source A"));
        assert_eq!(f.state.source_seek(25), Ok(()));
        assert_eq!(lab(&f, None), blank, "labels off");
        let on = lab(&f, Some(&style));
        assert_ne!(on, blank, "the playhead's timecode");
        let row = |y: i64| y as usize * 320 * 4;
        assert_eq!(on[row(y0)..], blank[row(y0)..], "nothing on or under the strip");
        assert_eq!(on[..row(y0 - SRC_LABEL_H as i64)], blank[..row(y0 - SRC_LABEL_H as i64)], "nothing above the label rows");
        assert!(f.verb("src-in"));
        assert_eq!(lab(&f, Some(&style)), on, "the in mark under the playhead's label is skipped");
        assert_eq!(f.state.source_seek(45), Ok(()));
        assert!(f.verb("src-out"));
        assert_eq!(f.state.source_seek(25), Ok(()));
        assert_ne!(lab(&f, Some(&style)), on, "the out mark's own label");
    }
}
// ---- STRIANORMALIZEPEAKCANCEL (LEDGER SR9120): the peak scan watched; a loudness normalize near the absolute gate measures once more (named tail block) ----
// The served peak scans (one clip, a selection) are SR9086 `LufsRun`s built WATCHED, their watches handed to nle.rs
// `peak_mix_watched` (SR9035's one peak body with SR903's count and stop), so Esc's `cancel_normalize`, the join's
// `cancelled` arm and `normalize_progress` serve them unchanged. `normalize lufs` reads every clip through
// `normalize_lufs_read`: SR9054's `loudness_clip`, then, when the reading or the gained level is within
// `NORMALIZE_LUFS_GATE_BAND_LU` of audio_core's -70 LUFS absolute gate (the one place the gain rule's one-for-one
// assumption fails), ONE re-measure of the clip alone at the rule's gain, read back as the unity-equivalent reading so
// `normalize_lufs_gain_cdb` and every finish stay THE rule. Owed: NLE-NORMALIZE-LUFS-GATE-EXACT (a gated-block count
// from audio_core's `Loudness`); NLE-NORMALIZE-LUFS-GATE-PROGRESS BUILT by SR9146 (the second pass counts as pass 2 of 2).

/// STRIANORMALIZEPEAKCANCEL (SR9120): how near (LU) the -70 LUFS absolute gate a clip, before or after its gain, is
/// re-measured: the relative gate sits 10 LU under the ungated mean, at or under the integrated reading, so a block at
/// the absolute gate can change the reading only inside this band.
pub const NORMALIZE_LUFS_GATE_BAND_LU: f64 = 20.0;

/// STRIANORMALIZEPEAKCANCEL (SR9120): true when a gain of `gain_cdb` off reading `r` can move a block across the
/// absolute gate: a nonzero gain and the reading or the gained level under `LUFS_FLOOR + NORMALIZE_LUFS_GATE_BAND_LU`.
pub fn normalize_lufs_gated(r: &crate::nle::LoudnessReading, gain_cdb: i32) -> bool {
    gain_cdb != 0 && r.lufs.min(r.lufs + gain_cdb as f64 / 100.0) < gneiss_pal::dsp::audio::meter::LUFS_FLOOR + NORMALIZE_LUFS_GATE_BAND_LU
}

/// STRIANORMALIZEPEAKCANCEL (SR9120): reading `r` taken at gain `gain_cdb`, as the clip at unity would read if the gain
/// moved it one-for-one: loudness and true peak less the gain, the range kept.
pub fn normalize_lufs_at_unity(r: &crate::nle::LoudnessReading, gain_cdb: i32) -> crate::nle::LoudnessReading {
    let d = gain_cdb as f64 / 100.0;
    crate::nle::LoudnessReading { lufs: r.lufs - d, range_lu: r.range_lu, true_peak_db: r.true_peak_db - d }
}

/// STRIANORMALIZEPEAKCANCEL (SR9120): clip `idx` of track `track` measured alone for a normalize to `target_cdb`:
/// [`crate::nle::loudness_clip`], and when [`normalize_lufs_gated`] holds for the rule's gain, ONE more measure of the
/// clip alone at that gain (the same watch, its start moved back a span by SR9146: Esc still stops it, the count rises past the span; skipped once cancelled), returned as its
/// [`normalize_lufs_at_unity`] reading. A silent first reading, or a second at the meter's floor, keeps the first.
pub fn normalize_lufs_read(tl: &Timeline, track: usize, idx: usize, sources: &Sources, watch: Option<crate::nle::LoudnessWatch>, target_cdb: i32) -> Result<Option<crate::nle::LoudnessReading>, RenderError> {
    let cancel = watch.as_ref().map(|w| Arc::clone(&w.cancel));
    let Some(r) = crate::nle::loudness_clip(tl, track, idx, sources, watch.clone())? else { return Ok(None) };
    let Some((g, _)) = normalize_lufs_gain_cdb(&r, target_cdb) else { return Ok(Some(r)) };
    if !normalize_lufs_gated(&r, g) || cancel.is_some_and(|c| c.load(Relaxed)) {
        return Ok(Some(r));
    }
    let Some((mut alone, range)) = crate::nle::clip_alone(tl, track, idx) else { return Ok(Some(r)) };
    if let Some(c) = alone.tracks[track].clips.last_mut() {
        c.gain_cdb = g;
    }
    let watch = watch.map(|w| normalize_lufs_second_watch(w, &range)); let Some(r2) = crate::nle::loudness_reading(&alone, range, sources, watch)? else { return Ok(Some(r)) }; // STRIANORMALIZEGATE (SR9146): the second pass counts above the span (file tail)
    if !(r2.lufs.is_finite() && r2.lufs > gneiss_pal::dsp::audio::meter::LUFS_FLOOR) {
        return Ok(Some(r));
    }
    Ok(Some(normalize_lufs_at_unity(&r2, g)))
}
// ---- STRIAENTRYMORE (LEDGER SR9118): the entry line's caret, history and VERBS completion (named tail block) ----
// The parent's entry line (STRIAGOTOMORE, `Face::entry_input`) gains, through ONE fold on its first line (`entry_edit`) and its
// text / BackSpace arms (`entry_insert` / `entry_delete`): a caret (a char index, `None` = at the end) moved by Left / Right /
// Home / End (and the keypad's), BackSpace / Delete at the caret; Up / Down recall the fired lines (at most `ENTRY_HIST`, on the
// face, never saved; the first Up keeps the draft, Down past the newest restores it); Tab completes a VERBS word while the line
// has no whitespace (the first match, a repeated Tab cycles). AppKit's private-use keys (U+F700 Up .. U+F72B End) are mapped
// before any insert, so no glyph lands in the line. The message row shows `<text>_` with the caret at the end (the parent's
// line, byte-for-byte) and `<before>|<after>` inside. Nothing here runs while the entry is closed.
// Owed: NLE-ENTRY-APPKIT-KEYS, NLE-ENTRY-ARG-COMPLETE, NLE-ENTRY-HIST-SAVE.

pub use timeline_core::face::ENTRY_HIST; // STRIAENTRYMORE (SR9118): the fired entry lines a face keeps; STRIAFACEENTRY (SR1317): timeline_core::face's
#[cfg(test)]
use timeline_core::face::entry::{byte_at, caret_line, verb_matches}; // the entry tests read them; STRIAFACEENTRY (LEDGER SR1317): the entry line's editing (EntryEd, entry_edit, the caret / insert / delete / recall / complete keys) moved to timeline_core::face::entry
#[cfg(test)]
use timeline_core::keys::appkit_name as appkit_key; // ONEKEYS (LEDGER SR1301): AppKit's private-use key characters as the GTK names (the entry tests read the core map's alias column)

impl Face {
    /// The entry's caret as a char index (the line's length at the end); 0 while closed.
    pub fn entry_caret(&self) -> usize {
        self.entry.caret() // STRIAFACEENTRY (SR1317): timeline_core::face's EntryState
    }
}

#[cfg(test)]
mod striaentrymore_tests {
    use super::*;

    /// `caret_line` paints the parent's `_` at the end and `|` inside; `byte_at` counts chars, not bytes; `verb_matches`
    /// keeps VERBS order.
    #[test]
    fn striaentrymore_caret_line_and_matches() {
        assert_eq!(caret_line("goto 1", None), "goto 1_");
        assert_eq!(caret_line("goto 1", Some(6)), "goto 1_");
        assert_eq!(caret_line("goto 1", Some(5)), "goto |1");
        assert_eq!(caret_line("", Some(0)), "_");
        assert_eq!(byte_at("é1", 1), 2);
        assert_eq!(byte_at("é1", 5), 3);
        // was: assert_eq!(verb_matches("go"), vec!["goto"]);
        assert_eq!(verb_matches("go"), vec!["goto", "goto-sel", "goto-edit", "goto-redo", "goto-saved", "goto-in", "goto-out"]); // SR9837 (b): later arcs' goto-* VERBS words also start with "go" on the fold
        let want: Vec<&str> = VERBS.iter().copied().filter(|v| v.starts_with("sl")).collect();
        assert_eq!(verb_matches("sl"), want);
        assert_eq!(verb_matches("").len(), VERBS.len());
        assert!(verb_matches("zz").is_empty());
        assert_eq!(appkit_key('\u{f702}'), Some("Left"));
        assert_eq!(appkit_key('a'), None);
    }
}
// ---- STRIAEXPORTNAMES (LEDGER SR9124): the marker entry's name on the result line, the queue's order words (named tail block) ----
// A marker entry (SR9075's `export marker(s)`) carries the marker's REAL name (`ExportRequest.marker` / `ExportJob.marker`;
// `None` for a plain entry): `export_marker_verb` tags the entry it just put on SR881's road (`tag_marker`: the job it
// started idle, else the queue's back), SR914's `start_request` carries it into the job (`carry_marker`), and
// `finish_export` prefixes all three finish lines through `marker_line` (`export: M 2: 6 frames ticks 24..30, .. -> <dir>/M_2`,
// `export: M1: cancelled at ..`). SR9099's lifted `entry_name` takes the optional name first, so the running row and
// export-list read it too (NLE-EXPORT-RANGE-QUEUE-NAME-ROW). export-list numbers its entries `#<k>`; `export-up [<n>]` /
// `export-down [<n>]` swap waiting entry n (export-list's numbers; bare: the last entry up, entry 1 down) with its
// neighbour and show the renumbered list. View words: no commit, no undo step, no dirty document; the running job is
// untouched. Face thread only, no lock. Owed: NLE-EXPORT-QUEUE-REORDER-KEY, NLE-EXPORT-QUEUE-REORDER-WITNESS (BUILT by SR9922).


impl Face {
    /// Tag the entry `export_or_queue` just took with the marker's name: the running job when it started idle, else the
    /// queue's newest request.
    pub(super) fn tag_marker(&mut self, idle: bool, name: &str) {
        let m = Some(name.to_string());
        if idle {
            if let Some(j) = self.export.as_mut() {
                j.marker = m;
            }
        } else if let Some(r) = self.export_queue.back_mut() {
            r.marker = m;
        }
    }
    /// A queued request that started hands its marker name to the running job.
    pub(super) fn carry_marker(&mut self, res: &Result<(), String>, r: &mut ExportRequest) {
        if let (Ok(()), Some(j)) = (res, self.export.as_mut()) {
            j.marker = r.marker.take();
        }
    }
    /// The `export-up [<n>]` / `export-down [<n>]` / `export-drop [<n>]` (STRIAEXPORTREORDERKEY SR9142) words; `None` for any other word. Every outcome is the message row.
    pub(super) fn export_move_verb(&mut self, v: &str) -> Option<bool> {
        let mut words = v.split_whitespace();
        let (w, up) = match words.next() {
            Some("export-up") => ("export-up", true),
            Some("export-down") => ("export-down", false),
            Some("export-drop") => ("export-drop", false), _ => return None, // STRIAEXPORTREORDERKEY (SR9142): the third word (file tail)
        };
        let (arg, extra) = (words.next(), words.next());
        let len = self.export_queue.len();
        let line = if extra.is_some() {
            format!("{w}: usage: {w} [<n>]")
        } else if len == 0 {
            format!("{w}: nothing waiting")
        } else {
            let n = match arg {
                None => Ok(if up || w == "export-drop" { len } else { 1 }), // STRIAEXPORTREORDERKEY (SR9142): a bare drop takes the newest entry
                Some(a) => a.parse::<usize>().map_err(|_| format!("{w}: {a} is not an entry number")),
            };
            match n.and_then(|n| if w == "export-drop" { self.export_drop(n) } else { self.export_move(n, up) }.map_err(|e| format!("{w}: {e}"))) { // STRIAEXPORTREORDERKEY (SR9142): export-drop removes (file tail)
                Ok(()) => self.export_list(),
                Err(e) => e,
            }
        };
        self.notes.error = Some(line);
        Some(true)
    }
    /// Swap waiting entry `n` (1-based, export-list's numbers) with the one before it (`up`) or after it. Refused by name:
    /// `no entry <n> (<len> waiting)`, `entry 1 is first`, `entry <n> is last`.
    pub fn export_move(&mut self, n: usize, up: bool) -> Result<(), String> {
        let len = self.export_queue.len();
        if n == 0 || n > len {
            return Err(format!("no entry {n} ({len} waiting)"));
        }
        if up && n == 1 {
            return Err("entry 1 is first".to_string());
        }
        if !up && n == len {
            return Err(format!("entry {n} is last"));
        }
        let other = if up { n - 2 } else { n };
        self.export_queue.swap(n - 1, other);
        Ok(())
    }
}
// ---- STRIASTACKPAINT (LEDGER SR9119): the lower layers of the playhead's stack carry their layer number (named tail block) ----
// NLE-STACK-FACE-PAINT. `paint_role` passes the painted bytes through [`Face::paint_stack`]: one one-tick
// `schedule::schedule` of the shown state at its playhead, its video step handed to timeline_core's
// [`view::paint_stack`] (a numbered box at each lower layer's body top, beside the playhead). View-only: no commit, no
// dirty, no undo; the Preview Surface, a negative playhead, a timeline that does not schedule and a step of two layers or
// fewer paint nothing, so every golden is unchanged.

impl Face {
    /// STRIASTACKPAINT: `px` with the stack badges of `st`'s playhead step (`px` itself on the Preview Surface).
    pub(super) fn paint_stack(&self, px: Vec<u8>, l: Layout, st: &EditorState, role: Role) -> Vec<u8> {
        let ph = st.playhead;
        if role == Role::Preview || ph < 0 {
            return px;
        }
        let step = self.stack_paint.unwrap_or_else(|| timeline_core::schedule::stack_step(&st.timeline, ph, &*self.sources)).ok().flatten(); // STRIASTACKINDEX (SR9173): a refused step badges nothing (file tail). STRIAKSTACKPAINT (SR9143): the paint's one step (file tail)
        view::paint_stack(px, l, vo(self.order), &st.timeline, step.as_ref())
    }
}
// ---- STRIASOURCEMEMORY (LEDGER SR9129): the play memory per playhead; the mark words mark the loaded source (named tail block) ----
// The play road's memory (`PlayAudio::next` / `shown` / `pending`) belongs to the playhead it played: `PlayAudio`'s own
// fields are the TIMELINE playhead's, [`PlayMemory`] in `PlayAudio::source_mem` the SOURCE playhead's. [`Face::swap_reel`]
// is THE reel swap (the editor AND the memory, always together; `source_tick` calls it for both swaps), so a source play
// followed by a timeline play at the same tick (or the other way) starts from its own memory: no skipped tick, and a run
// that does not continue its own resets the meters and flushes the ring. The paint takes the still of the memory it shows
// ([`PlayAudio::take_still_of`]). A memory is the reel's it was played on: a different reel loaded starts a fresh one.
// While a source is loaded the face's `in` / `out` ([`Face::source_in_out`]) go through timeline_core's `mark in` /
// `mark out`, which mark the source (editor.rs tail STRIASOURCEMEMORY): no commit, no undo step, no dirty.

/// One playhead's play memory: the reel it was played on (`None`: never played), and `PlayAudio`'s three fields.
#[derive(Default)]
pub(super) struct PlayMemory {
    pub(super) src: Option<timeline_core::SourceId>,
    pub(super) next: Option<i64>,
    pub(super) shown: Option<i64>,
    pub(super) pending: Option<(i64, Option<Still>)>,
    pub(super) lost: std::collections::BTreeSet<i64>,
}

impl PlayAudio {
    /// The play memory in use swapped with `source_mem` (twice: as it was).
    fn swap_memory(&mut self) {
        std::mem::swap(&mut self.next, &mut self.source_mem.next);
        std::mem::swap(&mut self.shown, &mut self.source_mem.shown);
        std::mem::swap(&mut self.pending, &mut self.source_mem.pending);
        std::mem::swap(&mut self.lost, &mut self.source_mem.lost);
    }
    /// [`PlayAudio::take_still`] from the memory of the playhead the paint shows: `src` loaded, the source memory's (only
    /// when it was played on that reel), else the timeline's. The other memory's pending still is dropped (a pending still
    /// lives until the next paint).
    pub(super) fn take_still_of(&mut self, src: Option<timeline_core::SourceId>, into: &mut Option<Still>, playhead: i64, live: bool) -> bool {
        let Some(s) = src else {
            self.source_mem.pending = None;
            return self.take_still(into, playhead, live);
        };
        self.pending = None;
        if self.source_mem.src != Some(s) {
            self.source_mem.pending = None;
            return false;
        }
        self.swap_memory();
        let r = self.take_still(into, playhead, live);
        self.swap_memory();
        r
    }
}

impl Face {
    /// THE reel swap: `st` becomes the editor and the old one is returned, the play memory swapped with it. Entering (the
    /// editor going out has a source loaded) a memory played on another reel is reset for the loaded one first.
    fn swap_reel(&mut self, st: EditorState) -> EditorState {
        if let Some(src) = self.state.source.as_ref().map(|m| m.src) {
            if self.play.source_mem.src != Some(src) {
                self.play.source_mem = PlayMemory { src: Some(src), ..PlayMemory::default() };
            }
        }
        self.play.swap_memory();
        std::mem::replace(&mut self.state, st)
    }
}

#[cfg(test)]
mod striasourcememory_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn src_at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B played to 2 and paused, unloaded, the timeline played from 2: its first tick renders 2 (not 3).
    #[test]
    fn striasourcememory_timeline_play_after_source_play_skips_nothing() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("play"));
        for _ in 0..3 {
            assert!(f.tick());
            f.paint();
        }
        assert_eq!(src_at(&f), Some(2));
        assert!(f.verb("play") && f.verb("unload"));
        f.state.seek(2);
        assert!(f.verb("play") && f.tick());
        assert_eq!((f.state.playhead, f.played().renders), (2, 4), "the timeline's first played tick is shown at 2");
        f.paint();
        assert_eq!(f.still().cloned(), preview(&f.state.timeline, &f.sources, 2).unwrap());
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// The timeline played to 2 and paused, B loaded at 2 and played: its first tick renders B's 2 (not 3); the timeline's
    /// memory comes back after unload (a played tick there continues from 2 to 3).
    #[test]
    fn striasourcememory_source_play_after_timeline_play_skips_nothing() {
        let mut f = plain();
        assert!(f.verb("play"));
        for _ in 0..3 {
            assert!(f.tick());
            f.paint();
        }
        assert_eq!(f.state.playhead, 2);
        assert!(f.verb("play") && f.verb("source B"));
        assert_eq!(f.state.source_seek(2), Ok(()));
        assert!(f.verb("play") && f.tick());
        assert_eq!(src_at(&f), Some(2), "the source's first played tick is shown at 2");
        f.paint();
        assert_eq!(f.still().cloned(), preview(&f.state.source_reel().unwrap(), &f.sources, 2).unwrap());
        assert!(f.verb("play") && f.verb("unload") && f.verb("play") && f.tick());
        assert_eq!(f.state.playhead, 3, "the timeline's own memory: 2 was shown, so it steps on");
    }

    /// A source tick's still not yet painted is not the timeline's after unload: the paint renders the timeline's frame and
    /// both memories' pending stills are gone.
    #[test]
    fn striasourcememory_unpainted_source_still_is_not_the_timelines() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("play") && f.tick());
        assert!(f.verb("play") && f.verb("unload"));
        assert_eq!(f.state.playhead, 0);
        f.paint();
        assert_eq!(f.still().cloned(), preview(&f.state.timeline, &f.sources, 0).unwrap());
        assert!(f.play.pending.is_none() && f.play.source_mem.pending.is_none());
    }

    /// With B loaded, `in` / `out` and the keys `I` / `O` / `X` mark B at the source playhead (the timeline's marks, undo
    /// and dirty untouched); a refused mark is named; unloaded they are the timeline's again.
    #[test]
    fn striasourcememory_mark_words_mark_the_loaded_source() {
        let mut f = plain();
        f.state.seek(7);
        let text = |f: &mut Face, k: &str| assert!(f.on(&SMessage::BrowserText(k.into())), "{k}");
        assert!(f.verb("source B") && f.verb("src-next") && f.verb("in"));
        assert!(f.verb("src-next") && f.verb("src-next") && f.verb("out"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), Some(3))));
        assert!(f.verb("src-next"));
        text(&mut f, "I");
        assert_eq!(f.notes.error.take(), Some(format!("mark in: {}", EditError::Marks)), "in not before out");
        text(&mut f, "O");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), Some(4))));
        text(&mut f, "X");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert!(f.verb("out") && f.verb("src-prev") && f.verb("in"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(3), Some(4))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.marks(), f.state.undo_depth(), f.dirty()), ((None, None), 0, true)); // STRIASOURCEMARKSDOC (SR9180): the reel's marks are the document's
        assert!(f.verb("unload") && f.verb("in"));
        assert_eq!((f.marks(), f.state.undo_depth()), ((Some(7), None), 1));
    }
}
// ---- STRIASEQIMPORT (LEDGER SR9122): the `seq` word — an image sequence opened as a new reel at the playhead (named tail block) ----
// `seq <reel> <pattern>[@rate]` opens `pattern` through THE one open road (`Sources::add_sequence`: its `%d` / `%0Nd`, its
// formats, its `@R`, its refusals) as a new source `<reel>` and lays the reel's whole length at the playhead on the first
// video track in ONE commit (`EditorState::add_reel`, the road `add_title` takes too); the new clip is selected, so the
// message row's reel line names it. The face's Sources is mutated only while no export shares the `Arc`. Refusals ride
// `last_error` as `seq: <why>`; bare `seq` (the button) prints the usage. Not an `EditorState::verb` word: the kernel
// Player opens no sequence.

/// STRIASEQIMPORT (SR9122): the `seq` word's usage line (bare `seq`, the Seq button; the picker is `seq-edit`, STRIASEQFACEDIALOG SR9961).
pub const SEQ_USAGE: &str = "seq <reel> <pattern>[@rate]";

impl Face {
    /// STRIASEQIMPORT (SR9122): the `seq` word (taken, refused or not, as `Some(true)`); `None` for any other word
    /// (`seqrate` included).
    pub(super) fn seqimport_verb(&mut self, v: &str) -> Option<bool> {
        let rest = if v == "seq" { "" } else { v.strip_prefix("seq ")?.trim() };
        let (reel, pat) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(r, p)| (r, p.trim()));
        let r = if reel.is_empty() || pat.is_empty() { Err(String::from(SEQ_USAGE)) } else { self.seq_import(reel, &self.seqrelink_docrel(pat)) }; // STRIASEQRELINKDOCREL (SR9942): a relative pattern read against the document's folder (file tail)
        if let Err(e) = r {
            self.notes.error = Some(format!("seq: {e}"));
        }
        Some(true)
    }
    /// STRIASEQIMPORT: the word's work, refused by name in this order: `<reel>: <EdlError::Reel>` (not CMX), `<reel>: reel
    /// taken`, `EditError::NoTrack`, the sources in use ([`SEQ_SOURCES_BUSY`]), `<reel>: <add_sequence's refusal>` (no `%d`, a format,
    /// no file matches, a header, a rate); then ONE commit of the reel and its clip.
    fn seq_import(&mut self, reel: &str, pat: &str) -> Result<(), String> {
        if !timeline_core::edl::reel_ok(reel) {
            return Err(format!("{reel}: {}", timeline_core::edl::EdlError::Reel));
        }
        if self.state.timeline.source_by_reel(reel).is_some() {
            return Err(format!("{reel}: reel taken"));
        }
        if !self.state.timeline.tracks.iter().any(|t| t.kind == Kind::Video) {
            return Err(EditError::NoTrack.to_string());
        }
        let id = timeline_core::SourceId(self.state.timeline.sources.len() as u32);
        self.bg_release(); // STRIASEQLEASEREFUSAL (SR9925): the decode worker's parked lease released first, as watch_sources does (file tail)
        let sources = std::sync::Arc::get_mut(&mut self.sources).ok_or_else(|| format!("{SEQ_SOURCES_BUSY}; import after it ends"))?; // STRIASEQLEASEREFUSAL (SR9925): the one busy clause (file tail)
        sources.add_sequence(id, pat).map_err(|e| format!("{reel}: {e}"))?;
        self.pcache.drop_summary(id); // fold3 r6 (SR918): an id an undone import held may carry that import's cached line
        let (rate, dur) = self.sources.seq_added(id).ok_or_else(|| format!("{reel}: not an image sequence"))?;
        let got = self.state.add_reel(reel, dur, None, rate).map_err(|e| format!("{reel}: {e}"))?;
        debug_assert_eq!(got, id, "add_source's id is its index");
        Ok(())
    }
}
// ---- STRIAPROXYWORKERSCAN (LEDGER SR9132): the idle watch on the clock, the export clause by the range's reels (named tail block) ----
// SR9026's `watch_sources` ran only on an acting input, so an idle face never reloaded a reel changed on disk; and SR9116's
// `export_stale` named every reel reloaded after the clone, even one the exported range never shows or plays. RULES:
// * IDLE: `watch_sources` takes `Option<&SMessage>`; `None` (the clock) passes its gate. `serve`'s clock also runs while
//   reel paths are watched (`watching`), and its arm ORs `watch_idle`: at most one scan (one `proxy_stamp` stat per reel)
//   per second (`Face.watch_at`), through the SAME reload, wait-and-retry note, `cache_sweep` and `proxy_queue`. A scan
//   that changes nothing returns false: no repaint. No thread, no second timer.
// * PREVIEW: `ExportJob.used` is the sorted set of sources the exported span reads (`range_sources`: the video schedule's
//   steps and their transition's outgoing source, and the audio runs' layers unless the audio word is `none`), taken at the
//   clone; `export_stale` names only those. A schedule refusal keeps SR9116's every-reel clause (`None`).
// No lock: face-thread fields. Owed: NLE-PROXY-WATCH-WORKER-SCAN, NLE-PROXY-WATCH-EXPORT-WITNESS, NLE-PROXY-WATCH-IDLE-WAKE
// (the clock wakes at the timeline rate while reels are watched; a 1 s arm in `serve` would be its own select arm).

/// STRIAPROXYWORKERSCAN (LEDGER SR9132): the sources `span` of `tl` reads: video steps (and a transition's outgoing source),
/// and audio layers unless `audio` is [`AudioOut::None`]; sorted, deduplicated. `None` when the schedule refuses.
pub(super) fn range_sources(tl: &Timeline, span: &std::ops::Range<i64>, idx: &dyn timeline_core::SourceIndex, audio: AudioOut) -> Option<Vec<timeline_core::SourceId>> {
    let mut used = Vec::new();
    for st in timeline_core::schedule::schedule(tl, span.clone(), idx).ok()? {
        used.extend(st.src);
        used.extend(st.vmix.and_then(|m| m.src));
    }
    if audio != AudioOut::None {
        for run in timeline_core::schedule::audio_runs(tl, span.clone(), idx).ok()? {
            used.extend(run.layers.iter().map(|l| l.src));
        }
    }
    used.sort();
    used.dedup();
    Some(used)
}

impl Face {
    /// STRIAPROXYWORKERSCAN (LEDGER SR9132): reel paths are watched (`serve`'s clock runs the idle scan).
    pub fn watching(&self) -> bool {
        !self.reel_paths.is_empty()
    }
    /// STRIAPROXYWORKERSCAN (LEDGER SR9132): the clock's idle watch: at most one scan a second, no input needed; true when
    /// it reloaded a reel or moved the note or the message line (the face repaints), false for a quiet or skipped scan.
    pub fn watch_idle(&mut self) -> bool {
        let now = std::time::Instant::now();
        if self.reel_paths.is_empty() || self.watch_at.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1)) {
            return false;
        }
        self.watch_at = Some(now);
        let (g0, note, err) = (self.sources_gen, self.notes.note.clone(), self.notes.error.clone());
        self.watch_sources(None);
        self.sources_gen != g0 || self.notes.note != note || self.notes.error != err
    }
}
