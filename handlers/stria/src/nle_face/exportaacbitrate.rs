// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 4591-5669,
//! the blocks STRIAEXPORTAACBITRATE to STRIAEXPORTQUEUESKIP, moved whole.

use super::*;

// ---- STRIAEXPORTAACBITRATE (LEDGER SR887): a bad aac rate refused by name (named tail block) ----
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); its rule is a row there.

// ---- STRIALOUDNESSCANCEL (LEDGER SR903): Esc / a second `loudness` cancels the measure; its progress on the message line (named tail block) ----

impl Face {
    /// Esc's (and a second `loudness` word's) arm: ask the running measure to stop ([`crate::nle::LoudnessWatch`]'s flag,
    /// read by `RenderSink::stop` before the next step's decode); false when none runs. The line `loudness: cancelled`
    /// comes when the thread is joined ([`Face::loudness_tick`] / [`Face::wait_loudness`]).
    pub fn cancel_loudness(&mut self) -> bool {
        let Some(j) = self.loudness.as_ref() else { return false };
        j.watch.cancel.store(true, Relaxed);
        true
    }
    /// The running measure's count on the message line ([`loudness_progress_line`]); true (a repaint) only when the
    /// line moved since the last one put up.
    pub(super) fn loudness_progress(&mut self) -> bool {
        let Some(j) = self.loudness.as_mut() else { return false };
        let line = loudness_progress_line(j.watch.done.load(Relaxed), j.total);
        if line == j.shown {
            return false;
        }
        j.shown = line.clone();
        self.track_gain_note(Some(line)); // STRIAFACENOTEJOBS (SR10033): a progress line is the face note (file tail)
        true
    }
}

/// STRIALOUDNESSCANCEL (SR903): `loudness: measuring <ticks done>/<total>` (done clamped to the total).
pub fn loudness_progress_line(done: u64, total: u64) -> String {
    format!("loudness: measuring {}/{total}", done.min(total))
}

// ---- STRIAOPACITYFACE (LEDGER SR898): the opacity step buttons and their message (named tail block) ----
// `opacity-` / `opacity+` (VERBS, the transport's two buttons) go through timeline_core's ONE verb dispatch
// (`EditorState::step_opacity`, one commit) and the message line then reads `opacity: <pct> %` (the primary selected clip's
// percent); a refusal reads `opacity: <EditError>`. The typed `opacity <pct>` keeps SR868's road (silent on success).

impl Face {
    /// STRIAOPACITYFACE: an opacity step word through the one dispatch, its percent on the message line; `None` for any
    /// other word.
    pub(super) fn opacity_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "opacity-" | "opacity+") {
            return None;
        }
        self.notes.error = Some(match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => { self.notes.error = None; self.notes.set(Some(format!("opacity: {} %", self.state.acting().map_or(timeline_core::OPAQUE, |c| c.opacity_at(self.state.playhead))))); return Some(true); } // STRIAOPACITYKEYSFACE (SR9085): a keyed clip names its curve at the playhead; STRIAOPACITYNEXT (SR993): the step's percent is a note, not an error (file tail)
            Err(e) => format!("opacity: {e}"),
        });
        Some(true)
    }
}

// ---- STRIASNAPTOGGLE (LEDGER SR892): the drag snap default on / off (named tail block) ----
// SR836's snap (timeline_core view's `snap_targets` / `snap_to`) is switched per press by the `nosnap` bool of
// `Drag::begin_with` / `Drag::begin_transition_edge`; the face holds the default and passes `(Alt held) != snap_off`,
// so Alt inverts whichever default stands. The `snap` word is a view word: no commit, no undo step, not dirty; the
// message row names the new state.
impl Face {
    /// A plain press snaps (the default; Alt at the press inverts it).
    pub fn snap_on(&self) -> bool {
        !self.core.snap_off
    }
}

// ---- STRIARECENTFILES (LEDGER SR884): the recent documents, Principia's stria.recent (named tail block) ----
// The list is a preference: its store is Principia's (one key, the SAVERECENT SR391 `aether.recent` shape), never a file
// of Stria's own. The face folds the row; the vessel reads and writes it through quartzite `chrome_rows::stored_str` /
// `store_str`. Opening one of them from the face is owed (NLE-RECENT-OPEN: the face's document is fixed at `Face::new`).

/// STRIARECENTFILES (SR884): Principia's namespace of the recent documents row.
pub const RECENT_NS: &str = "stria";
/// STRIARECENTFILES (SR884): Principia's key for the recent documents, newest first, one path per line.
pub const RECENT_KEY: &str = "recent";
/// STRIARECENTFILES (SR884): how many recent documents are kept.
pub const RECENT_MAX: usize = 5;

/// STRIARECENTFILES (SR884): the stored recent documents, newest first (blank lines dropped, at most [`RECENT_MAX`];
/// empty when unset).
pub fn recent_docs(stored: Option<&str>) -> Vec<String> {
    stored.map(|s| s.lines().filter(|l| !l.is_empty()).take(RECENT_MAX).map(str::to_string).collect()).unwrap_or_default()
}

/// STRIARECENTFILES (SR884): the row with `path` opened: `path` first, an equal older entry dropped, at most
/// [`RECENT_MAX`], one per line. `None` for a path holding a line break (the row is one path per line). Pure.
pub fn remember_doc(path: &std::path::Path, stored: Option<&str>) -> Option<String> {
    let p = path.to_string_lossy().into_owned();
    if p.is_empty() || p.contains('\n') || p.contains('\r') {
        return None;
    }
    let mut recent = vec![p.clone()];
    recent.extend(recent_docs(stored).into_iter().filter(|r| *r != p));
    recent.truncate(RECENT_MAX);
    Some(recent.join("\n"))
}

// ---- STRIAGRADEFACE (LEDGER SR899): the message row reads the clip's grade (named tail block) ----

// ---- STRIANORMALIZE (LEDGER SR878): the normalize word over the clip's exact peak (named tail block) ----
// `normalize [<dBFS>]` (default -1 dBFS) sets the selected audio clip's gain so its peak lands on the target, never above
// it: the peak is EXACT (nle.rs `peak_of`, the render's own audio road over the clip's source range, beside SR827's
// `scan_peaks`; the u8 waveform table clamps at full scale, rounds to nearest and straddles the clip's edges), the gain
// absolute (the clip's current gain ignored; fades only lower the level) and set through SR838's ONE road
// (`EditorState::set_selected_gain`: `Timeline::set_gain`'s validate, one commit, one undo step; the same gain commits
// nothing). A host-face word: the editor holds no media, so the kernel Player never sees it (the gain it writes is the
// `* UNA GAIN` the kernel already reads). Every outcome is on the message line; a refusal leaves the timeline.

/// STRIANORMALIZE (SR878): the word's default target, centi-dB (-1 dBFS).
pub const NORMALIZE_TARGET_CDB: i32 = -100;

impl Face {
    /// The `normalize [<dBFS>]` word; `None` for any other word.
    pub(super) fn normalize_verb(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        w.next().filter(|w| *w == "normalize")?;
        let toks: Vec<&str> = w.collect(); let os = if toks.contains(&"tp") { crate::nle::TRUE_PEAK_OS } else { 1 }; let mut rest = toks.into_iter().filter(|t| *t != "tp"); let (arg, extra) = (rest.next(), rest.next()); // STRIANORMALIZEMORE (SR963): a `tp` token measures the true (oversampled) peak (file tail)
        let r = self.normalize(arg, extra, os); // STRIAFACENOTEJOBS (SR10033): the outcome first (one &mut borrow at a time)
        Some(self.normalize_lufs_say(r)) // STRIAFACENOTEJOBS (SR10033): a success or `measuring` on the note, a refusal on last_error (SR9054's one writer)
    }
    /// The rule behind [`Face::normalize_verb`]: `Ok` the success line, `Err` the refusal (the timeline unmoved).
    fn normalize(&mut self, arg: Option<&str>, extra: Option<&str>, os: u32) -> Result<String, String> {
        if let Some(x) = extra {
            return Err(format!("{x} is not a dBFS level"));
        }
        let target = match arg {
            None => NORMALIZE_TARGET_CDB,
            Some(a) => timeline_core::editor::cdb_of(a).ok_or_else(|| format!("{a} is not a dBFS level"))?,
        };
        if target > 0 {
            return Err("target above 0 dBFS".to_string());
        }
        if let Some(r) = self.normalize_peak_many(target, os) { return r; } let (track, _) = self.state.selection.ok_or_else(|| EditError::NoClip.to_string())?; // STRIANORMALIZELUFSMORE (SR9086): two or more selected audio clips, each clip's own peak (file tail)
        let c = self.state.selected().ok_or_else(|| EditError::NoClip.to_string())?;
        if self.state.timeline.tracks.get(track).map(|t| t.kind) != Some(Kind::Audio) {
            return Err("not an audio clip".to_string());
        }
        let tb = self.state.timeline.tb;
        let Some(peak) = self.normalize_peak(track, c, crate::nle::played_ns(tb, &c), target, os)? else { return Ok(NORMALIZE_SCANNING.to_string()) }; // STRIANORMALIZETHREE (SR9035): at the mix's rate, off the thread when served (file tail); STRIANORMALIZERATE (SR10136): the span the mix plays, rated or reversed (nle.rs tail)
        self.normalize_finish(peak, target, os) // STRIANORMALIZETHREE (SR9035): the gain and its line moved to `normalize_finish` (file tail)
    }
}

/// STRIANORMALIZE (SR878): the gain (centi-dB) that brings a linear `peak` (full scale 1.0) to `target_cdb`, rounded DOWN
/// so the result is never above the target: `floor(target_cdb - 2000 log10 peak)`. `None` for a peak that is not a
/// positive finite number (a silent clip). The cast saturates; `validate` refuses an out-of-range gain by name.
pub fn normalize_gain_cdb(peak: f32, target_cdb: i32) -> Option<i32> {
    let p = peak as f64;
    if !(p.is_finite() && p > 0.0) {
        return None;
    }
    Some((target_cdb as f64 - 2000.0 * p.log10()).floor() as i32)
}

// ---- STRIAAUTOSAVE (LEDGER SR883): <doc>.autosave.edl beside the document; recover at open (named tail block) ----
// The autosave is `save`'s text (`doc_text`: `edl::write` titled by the document's stem, as `save` titles it) written to the
// sibling `<stem>.autosave.edl` through `<stem>.autosave.edl.tmp` + rename; the document itself is never written. It is
// written on `serve`'s clock (`autosave_tick`; the clock runs while `autosave_pending`) after AUTOSAVE_EDITS edits (the undo
// depth's distance from the last write) or AUTOSAVE_SECS of clock ticks at the timeline's frame rate, synchronously on the
// face's thread (a 60-clip EDL is ~6 KB: the cost `save` already pays inline). `save` and a return to the clean timeline
// remove it. At open (`with_doc`) an autosave newer than the document is OFFERED on the message row; only the word
// `recover` reads it, and applies it as ONE commit (`EditorState::restore`). Owed: NLE-HOST-AUTOSAVE-KERNEL (the kernel
// Player's face). STRIAAUTOSAVECAP (SR913) built NLE-HOST-AUTOSAVE-WITNESS (stria-view's `"autosaved"`), NLE-HOST-AUTOSAVE-CAP
// (the edits are `EditorState::commits`, monotonic past `UNDO_MAX`), NLE-HOST-AUTOSAVE-KEEP (a declined autosave is kept as `.autosave.1.edl`).

/// STRIAAUTOSAVE (SR883): the edits (`EditorState::commits` distance, SR913) after which a dirty face writes its autosave.
pub const AUTOSAVE_EDITS: usize = 8;
/// STRIAAUTOSAVE (SR883): the seconds of `serve` clock ticks (at the timeline's frame rate) after which it writes anyway.
pub const AUTOSAVE_SECS: u32 = 60;

/// STRIAAUTOSAVE (SR883): the autosave beside `doc` (`cut.edl` -> `cut.autosave.edl`).
pub fn autosave_path(doc: &std::path::Path) -> std::path::PathBuf {
    doc.with_extension("autosave.edl")
}

/// STRIAAUTOSAVE (SR883): the timeline the autosave file holds (`None`: no file this face wrote), the commit count (`EditorState::commits`, SR913) at the last
/// write (or open / save) and the clock ticks counted since the timeline last differed from it.
#[derive(Default)]
pub(super) struct Autosave {
    pub(super) written: Option<Timeline>,
    depth: usize,
    ticks: u32,
    pub(super) failed: Option<String>, // SR10230: the message the save or autosave path last put on `last_error`; a successful save clears that message only (`save_noted`)
}

impl Face {
    /// STRIAAUTOSAVE (SR883): an autosave is owed (dirty and unwritten) or owed removal (clean with one written): `serve`
    /// runs its clock. Never without a document path.
    pub fn autosave_pending(&self) -> bool {
        if self.doc_path.is_none() {
            return false;
        }
        if self.dirty() { self.autosave.written.as_ref() != Some(&self.state.timeline) } else { self.autosave.written.is_some() }
    }
    /// STRIAAUTOSAVE (SR883): one clock tick of the autosave: a clean face removes the file it wrote; a dirty unwritten one
    /// counts the tick and writes once AUTOSAVE_EDITS edits or AUTOSAVE_SECS of ticks have passed. True only when a write
    /// failed (`autosave: <path>: <why>` on the message row: repaint) or the keep was named (SR933); each attempt restarts both counts.
    pub fn autosave_tick(&mut self) -> bool {
        let Some(doc) = self.doc_path.clone() else { return false };
        if !self.dirty() {
            if self.autosave.written.is_some() {
                self.drop_autosave();
            } else {
                self.autosave.depth = self.state.commits();
                self.autosave.ticks = 0;
            }
            return false;
        }
        if self.autosave.written.as_ref() == Some(&self.state.timeline) {
            return false;
        }
        self.autosave.ticks = self.autosave.ticks.saturating_add(1);
        let fps = self.state.timeline.fps().unwrap_or(25).max(1);
        let edits = self.state.commits().wrapping_sub(self.autosave.depth);
        if edits < AUTOSAVE_EDITS && self.autosave.ticks < AUTOSAVE_SECS.saturating_mul(fps) {
            return false;
        }
        self.autosave.ticks = 0;
        self.autosave.depth = self.state.commits();
        let noted = self.notes.note.clone(); // SR10224: the keep is the note
        match self.write_autosave(&doc) { // STRIAAUTOSAVEKEEPREAD (SR933): a keep note repaints
            Ok(()) => self.notes.note != noted,
            Err(e) => {
                self.save_failed(format!("autosave: {e}"));
                true
            }
        }
    }
    /// STRIAAUTOSAVE (SR883): the timeline the autosave file holds, when this face wrote (or recovered) one.
    pub fn autosaved(&self) -> Option<&Timeline> {
        self.autosave.written.as_ref()
    }
    /// STRIAAUTOSAVE (SR883): `save`'s text for `doc` (the ONE writer, titled by the document's stem).
    pub(super) fn doc_text(&self, doc: &std::path::Path) -> Result<String, String> {
        let title = doc.file_stem().and_then(|s| s.to_str()).unwrap_or("untitled");
        let tl = crate::nle::seq_doc_rel(self.sources.seq_rated(&self.doc_timeline()), doc); // STRIASEQAUTOSAVE (SR10161): save's sequence rate, pattern and size, and paths relative to the document's folder (file tail)
        timeline_core::edl::write_kept(&tl, title, &self.snapshot_doc(doc)).map_err(|e| format!("{}: {e}", doc.display())) // STRIASEQAUTOSAVE (SR10161): the kept versions as save writes them, `snapshot_doc` (file tail); STRIASNAPSHOTEDLAUTOSAVE (SR10090): the kept versions after it (file tail); STRIAVIEWSTATEAUTOSAVE (SR9927): the timeline as saved, a clone carrying the through-marks flag and the source monitor (file tail)
    }
    /// STRIAAUTOSAVE (SR883): write the autosave atomically (the `.tmp` sibling, then rename over the autosave).
    fn write_autosave(&mut self, doc: &std::path::Path) -> Result<(), String> {
        let path = autosave_path(doc); self.keep_foreign_autosave(doc)?;
        let text = self.doc_text(doc)?;
        let mut tmp = path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = std::path::PathBuf::from(tmp);
        std::fs::write(&tmp, text.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        if let Err(e) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("{}: {e}", path.display()));
        }
        self.autosave.written = Some(self.state.timeline.clone());
        Ok(())
    }
    /// STRIAAUTOSAVE (SR883): remove the autosave (a saved document) and restart the counts from the current undo depth.
    pub(super) fn drop_autosave(&mut self) {
        if let Some(doc) = self.doc_path.clone() {
            if self.keep_foreign_autosave(&doc).is_ok() { let _ = std::fs::remove_file(autosave_path(&doc)); }
        }
        self.autosave = Autosave { written: None, depth: self.state.commits(), ticks: 0, failed: self.autosave.failed.take() };
    }
    /// STRIAAUTOSAVE (SR883): at open, an autosave strictly newer than the document is offered on the message row. Nothing
    /// is read or applied here.
    pub(super) fn offer_autosave(&mut self) {
        let Some(doc) = self.doc_path.clone() else { return };
        let path = autosave_path(&doc);
        let newer = autosave_newer(&doc, 0); // STRIAAUTOSAVEMORE (SR972): the one mtime rule (file tail)
        if newer {
            let name = |p: &std::path::Path| p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
            self.notes.set(Some(format!("autosave: {} is newer than {}; the word recover loads it", name(&path), name(&doc)))); // STRIAFACENOTEAUTOSAVE (SR10053): the offer is the face note; a refusal at open stays on last_error
        }
    }
    /// STRIAAUTOSAVE (SR883): the `recover` word; a refusal is `recover: <why>` on the message row.
    pub(super) fn autosave_verb(&mut self, v: &str) -> Option<bool> {
        if recover_generation(v).is_none() { // STRIAAUTOSAVEKEEPREAD (SR933): `recover` or `recover <n>` (file tail)
            return None;
        }
        if let Err(e) = self.recover_from(recover_generation(v).unwrap_or(0)) {
            self.notes.error = Some(format!("recover: {e}"));
        }
        Some(true)
    }
    /// STRIAAUTOSAVE (SR883): read the autosave and apply it as ONE commit; the face is then dirty against the document and
    /// the file stays (it holds the timeline) until `save`.
    pub fn recover(&mut self) -> Result<(), String> { self.recover_from(0) } pub fn recover_from(&mut self, generation: usize) -> Result<(), String> { // STRIAAUTOSAVEKEEPREAD (SR933): 1 reads the kept file (file tail)
        let Some(doc) = self.doc_path.clone() else { return Err("no document path".into()) };
        let path = autosave_generation_path(&doc, generation)?;
        if !path.is_file() {
            return Err(format!("no autosave ({})", path.display()));
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let tl = timeline_core::edl::parse(&text, self.state.timeline.fps().unwrap_or(25)).map_err(|e| format!("{}: {e}", path.display()))?;
        let before = self.state.timeline.sources.clone(); // STRIASEQAUTOSAVEOPEN (SR10177): the reels before the recover, for SR9196's follow (file tail)
        if !self.state.restore_result(tl.clone()).map_err(|e| recover_refusal(&self.state.timeline, &tl, e))? { // STRIARESTORELOCK (SR9836): the lock refusal named, the autosave kept (file tail)
            return Err("the autosave matches the timeline".into());
        }
        self.autosave = Autosave { written: (generation == 0).then(|| self.state.timeline.clone()), depth: self.state.commits(), ticks: 0, failed: self.autosave.failed.take() };
        self.view_state_recovered(); // STRIAVIEWSTATEAUTOSAVE (SR9927): the recovered through-marks flag and source monitor applied to the face (file tail)
        self.seq_follow(&before, "recover"); // STRIASEQAUTOSAVEOPEN (SR10177): a recovered sequence reel opened through the one follow, `Sources::seq_reopen`; its refusal replaces a monitor refusal, a snapshot refusal yields to it (file tail)
        self.install_snapshots(&text, &path); // STRIASNAPSHOTEDLAUTOSAVE (SR10090): the autosave's kept versions merged into the store, no commit (file tail)
        Ok(())
    }
}

// ---- STRIAUNDOHISTORY (LEDGER SR876): the face's `history` word and its verbs named on the undo steps (named tail block) ----
// The public [`Face::verb`] arms its word on the editor state (`EditorState::arm_word`) around the face's dispatch
// (`verb_unnamed`), so every undo step a face word commits carries that word, the face's own roads too (a selected
// transition's `delete` / `[` / `]`, the `in` / `out` marks); the outer word wins over the editor word it calls (`slip+`, not
// `slip 1`). `history` is view-only: the last `HISTORY_N` undo entries, newest first, as ONE line on the message row
// (the face note alone, STRIAFACENOTEHISTORY SR10051: `serve` no longer warns on it); it commits nothing and dirties nothing.
impl Face {
    /// A transport verb ([`VERBS`]); false for any other word.
    pub fn verb(&mut self, v: &str) -> bool {
        let v = timeline_core::editor::spelled(v); // STRIACLIPSWAPSYNCBUTTON (SR9968) / STRIAHOSTROADS E (SR1354): a button word's spelling is its form (`editor::SPELLINGS`), before the undo entry is named
        if let Some(r) = self.undo_jump_verb(v) { return r; } if let Some(r) = self.core_word(v) { return r; } // STRIAWORDROAD (SR1345): THE face word road, timeline_core::face::words (a Core word performed there, the typed transport words here; file tail)
        let mark = (self.state.commits(), self.state.undo_depth()); // STRIATRACKDUPMETERS (SR10121): the step count and undo depth before the word (file tail)
        let armed = self.state.arm_word(v);
        let before = self.duration_before(); // STRIACLIPDURNOTEALL (SR9818): the set, its lengths and the note before the word (file tail)
        let r = self.verb_unnamed(v);
        let t = timeline_core::face::notes::acted_tail(&self.state); if !t.is_empty() { let n = self.notes.note.take().unwrap_or_else(|| v.to_string()); self.notes.set(Some(format!("{n}{t}"))); } // STRIANOSEL (SR1338): a word that acted with nothing selected names the clip (or the locked track a cut left)
        self.duration_after(v, r, before); // STRIACLIPDURNOTEALL (SR9818): a word that changed the selection's lengths leaves the length note (file tail)
        self.meters_follow(mark); // STRIATRACKDUPMETERS (SR10121): a track-list word, or its plain undo / redo, moves the meters, holds and latches with its tracks (file tail)
        self.state.disarm_word(armed);
        r
    }
}

// ---- STRIAKEYBOARDMAP (LEDGER SR886): the key overlay — parse, refusals, lookup (named tail block) ----
// A person's key map is TEXT handed to the face by its caller (`Face::with_keys`; stria-view `--keys MAP`): the face reads
// no file and owns no settings path (a preference is Principia's: NLE5D-KEYS-CONFIG-STORE owed). Entries split on a newline
// or `;`; a blank entry or one starting `#` is skipped; an entry is `<key> <action>`: the first whitespace token is the key
// (`Space` names " "; any other token verbatim, so `Face::key`'s one-char-from-text / name-from-BrowserKey rule decides how
// it arrives), the rest is the action: a VERBS word or a KEYS action (the words `Face::key` dispatches), or `none` (the key
// is unbound). The overlay is consulted BEFORE KEYS and never mutates it; the help rows show the effective bindings. A map
// is taken whole or not at all: an unknown action, a key named twice, a key with no action, or a map under which no key
// shows the help is refused by name and the static table stays.

pub use timeline_core::face::{KEYMAP_UNBIND, Keymap, KeymapError, parse_keymap};
pub use timeline_core::face::info::{grade_note, info_line, reel_places_line, reel_words, INFO_CAP, TRACK_INFO_BUTTON}; // STRIAFACENOTES (LEDGER SR1319): the info lines live in timeline_core::face::info (re-exported under the same names)
pub(super) use timeline_core::face::info::track_info_count;
#[cfg(test)]
pub(super) use timeline_core::face::info::view_info_more; // STRIAVIEWINFOMORE's inline KAT reads it
pub(super) use timeline_core::face::Said;
pub use timeline_core::face::notes::db_words; // STRIAFACENOTES (LEDGER SR1320): the gain words' text lives in timeline_core::face::notes (re-exported under the same name)
pub(super) use timeline_core::face::notes::{audio_line, move_note};
pub use timeline_core::face::notes::{export_line, export_line_passes, pass_of, GOTO_USAGE}; // STRIAFACENOTES (LEDGER SR1322): the export lines and usage helpers live in timeline_core::face::notes (re-exported under the same names)
pub(super) use timeline_core::face::notes::{marker_move_refusal, preset_name_refusal, recover_refusal, straddle_refusal};
pub use timeline_core::face::notes::{retitle_line, title_ink_line, title_size_line, title_text, RIPPLE_ALL_NOTE, ROLL_TOOL_NOTE}; // STRIAFACENOTES (LEDGER SR1321): the edit notes live in timeline_core::face::notes (re-exported under the same names)
pub use timeline_core::editor::pan_line; // STRIAPANKEYNOTE (SR9177): the one reading, timeline_core's
pub(super) use timeline_core::face::notes::{changed_label, goto_mark_note, marker_line, marks_note, placement_note, seq_offer_text, straddle_note, sync_markers_note, tick_words};
#[cfg(test)]
pub(super) use timeline_core::face::notes::{transition_len_phrase, SEQ_OFFER_AGAIN}; // the inline KATs read them
#[cfg(test)]
pub(super) use timeline_core::face::notes::{fades_words, range_words, set_words}; // the gain / fade line KATs read them // STRIAFACECORE (LEDGER SR1304): the overlay, its parse and refusals live in timeline_core::face

impl Face {
    /// STRIAKEYBOARDMAP (SR886): the face with a person's key map ([`parse_keymap`]); a refused map leaves the static table
    /// and its reason on the message row (`last_error`). Empty text is the empty map. View-only: no undo step, no dirty.
    pub fn with_keymap(mut self, text: &str) -> Face { // fold: SR886's with_keys renamed; with_keys is SR9161's keys file (KEYMAP-TWO-TABLES)
        self.set_keymap(text); // STRIAKEYSSTORELIVE (SR9905): THE match lives in `set_keymap` (file tail)
        self
    }
    /// STRIAKEYBOARDMAP (SR886): the face's key overlay.
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }
}

// ---- STRIAPANFACE (LEDGER SR897): the pan words on the face and their message-row readout (named tail block) ----
// The three face words `pan-` / `pan` / `pan+` (VERBS, with their stria-view buttons) go through timeline_core's ONE verb
// dispatch (SR861's `pan_verb` -> `set_selected_pan` -> one `commit`); after it the message row reads the selected clip's
// pan ([`pan_line`]), or `pan: <why>` on a refusal. `pan <x>` (SR861) stays silent: it is not one of these words.
impl Face {
    /// The `pan-` / `pan` / `pan+` words; `None` for any other word.
    pub(super) fn pan_face_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::pan_note_word(v) { // STRIAPANKEYNOTE (SR9177): and `pan-key [<x>]` / `pan-unkey` leave the note (timeline_core editor.rs tail)
            return None;
        }
        let Some(r) = self.state.verb(v) else { return Some(false) };
        if r.is_ok() { self.notes.set(Some(self.state.pan_note())); return Some(true); } self.notes.set(None); self.notes.error = Some(match r { // STRIAPANAUTOWRITE (SR9084): the pan shown at the playhead (file tail); STRIAPANNEXT (SR994): the reading is the note, a refusal last_error (file tail)
            Ok(()) => self.state.pan_note(), // STRIAPANAUTOWRITE (SR9084): the pan shown at the playhead (file tail)
            Err(e) => format!("pan: {e}"),
        });
        Some(true)
    }
}


// ---- STRIAPROXYMEDIA (LEDGER SR882): the `proxy` verb — a half-size H.264 of a source, previewed from (named tail block) ----
// `proxy` (VERBS, the Proxy button) takes the SELECTED clip's source: its file (the reel's path, [`Face::with_reel_paths`]:
// stria-view's `--src`) renders ONCE through the one export door, `nle_export::export_as_with`, over the h264 table encoder
// wrapped in `nle_export::HalfSize` (half each side through yuv_core's nearest_rows), off the face's thread on the export
// door's shape (a job, two AtomicU64 readings, a join at the face's clock), into `<name>.proxy.mp4` beside the source, with a
// `<name>.proxy.stamp` of the source's `<len> <mtime ns>` taken at the job's start. The finished proxy is attached to the
// shared `Sources` (`Sources::set_proxy`); the preview's sinks then decode it, an export never does. A proxy whose stamp no
// longer matches its source is STALE and rebuilt; one that matches is reused. View-only: no undo step, the document clean.
// Owed: NLE-PROXY-OFF, NLE-PROXY-ALL, NLE-PROXY-CANCEL, NLE-PROXY-AUTO, NLE-PROXY-WATCH, NLE-PROXY-ADOPT, NLE-PROXY-AUDIO,
// NLE-PROXY-SAVEFRAME built by SR10142 (a saved frame of a proxied reel reads the original: `save_frame` asks `preview_as` with the proxy off).

/// STRIAPROXYMEDIA (LEDGER SR882): one proxy render running off the face's thread; the thread returns the frames encoded.
pub struct ProxyJob {
    pub(super) src: timeline_core::SourceId,
    pub(super) reel: String,
    path: std::path::PathBuf,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    pub(super) handle: Option<std::thread::JoinHandle<Result<u64, String>>>,
    pub(super) cancel: Arc<AtomicBool>, // STRIAPROXYOFF (SR915): Esc's ask to stop (`Face::cancel_proxy`)
    pub(super) sgen: u64, // STRIAPROXYWATCH (SR9079): the sources generation the job cloned (file tail)
}

/// STRIAPROXYMEDIA (LEDGER SR882): the proxy, its stamp and its transient export directory beside source file `src`
/// (`clip.mp4` -> `clip.proxy.mp4`, `clip.proxy.stamp`, `clip.proxy.d`).
pub fn proxy_paths(src: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    (src.with_extension("proxy.mp4"), src.with_extension("proxy.stamp"), src.with_extension("proxy.d"))
}

/// STRIAPROXYMEDIA (LEDGER SR882): source file `src`'s stamp now: `<len> <mtime ns>\n`; `None` when it cannot be read.
pub fn proxy_stamp(src: &std::path::Path) -> Option<String> {
    let m = std::fs::metadata(src).ok()?;
    let ns = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{} {ns}\n", m.len()))
}

/// STRIAPROXYMEDIA (LEDGER SR882): the proxy beside `src` exists and its stamp equals the source's now (size and mtime);
/// false = absent or STALE.
pub fn proxy_fresh(src: &std::path::Path) -> bool {
    let (proxy, stamp, _) = proxy_paths(src);
    proxy.is_file() && proxy_stamp(src).is_some_and(|now| std::fs::read_to_string(stamp).is_ok_and(|s| s == now))
}

impl Face {
    /// Each reel's source file (reel name, path), the files `proxy` renders from and writes beside.
    pub fn with_reel_paths(mut self, paths: Vec<(String, std::path::PathBuf)>) -> Face {
        let paths = self.doc_reel_paths(paths); // STRIAWATCHRELINKSAVE (SR9931): the document's relinked reels watched too (file tail)
        self.reel_paths = paths; self.proxy_auto(); self.watch_arm(); // STRIAPROXYOFF (SR915): a fresh proxy beside a reel attaches at open (file tail)
        self
    }
    /// True while a proxy job's result has not been reported.
    pub fn proxying(&self) -> bool {
        self.proxy.is_some()
    }
    /// The running proxy job's reading `(frames done, frames total)`.
    pub fn proxy_progress(&self) -> Option<(u64, u64)> {
        self.proxy.as_ref().map(|j| (j.done.load(Relaxed), j.total.load(Relaxed)))
    }
    /// The `proxy` verb: every outcome is the message line `proxy: ..` (`proxy: no clip selected`, `proxy: busy (d/t)`, or
    /// `proxy: <reel>: <outcome>`).
    pub(super) fn proxy_verb(&mut self, v: &str) -> Option<bool> {
        if v.trim() != "proxy" {
            return None;
        }
        let Some(c) = self.state.selected() else {
            self.notes.error = Some("proxy: no clip selected".into());
            return Some(true);
        };
        if let Some((d, t)) = self.proxy_progress() {
            self.notes.error = Some(format!("proxy: busy ({d}/{t})"));
            return Some(true);
        }
        let reel = self.state.timeline.source(c.src).map_or_else(|| c.src.0.to_string(), |s| s.reel.clone());
        let r = self.proxy_start(c.src, &reel); // STRIAFACENOTEJOBS (SR10033): the start's outcome kept
        let ok = r.is_ok(); // STRIAFACENOTEJOBS (SR10033)
        let line = r.unwrap_or_else(|e| e); // STRIAFACENOTEJOBS (SR10033)
        self.notes.error = Some(format!("proxy: {reel}: {line}"));
        self.job_say(ok); // STRIAFACENOTEJOBS (SR10033): a start (reused / building) is the face note (file tail)
        Some(true)
    }
    /// Reuse a fresh proxy (`reused <path>`) or start the job (`building (new|stale) -> <path>`); refused by name: `no source
    /// path`, `<file>: unreadable`, `stale (the file changed since it was opened)`, `no video stream`, a `set_proxy` refusal.
    pub(super) fn proxy_start(&mut self, src: timeline_core::SourceId, reel: &str) -> Result<String, String> {
        let file = self.reel_paths.iter().find(|(r, _)| r == reel).map(|(_, p)| p.clone()).ok_or("no source path")?;
        let now = proxy_stamp(&file).ok_or_else(|| format!("{}: unreadable", file.display()))?;
        if std::fs::metadata(&file).map(|m| m.len()).ok() != self.sources.byte_len(src) {
            return Err("stale (the file changed since it was opened)".into());
        }
        let (proxy, stamp, work) = proxy_paths(&file);
        if proxy_fresh(&file) {
            self.sources.set_proxy_file(src, &proxy).map_err(|e| match e { crate::nle::FileError::Io(e) => format!("{}: {e}", proxy.display()), e => e.to_string() })?; // DEMUX-READ-SPANS (SR1427): read through the file
            return Ok(format!("reused {}", proxy.display()));
        }
        let why = if proxy.exists() { "stale" } else { "new" };
        let n = self.sources.video_ticks(src).ok_or("no video stream")?;
        let mut tl = self.state.timeline.clone();
        tl.tracks.clear();
        let t = tl.add_track(Kind::Video);
        tl.tracks[t].clips = vec![Clip::new(src, 0, n, 0)];
        std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
        let (done, total) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(n.max(0) as u64))); let cancel = Arc::new(AtomicBool::new(false)); // STRIAPROXYOFF (SR915): the job's cancel flag
        let (d, tt, sources, out, dir) = (Arc::clone(&done), Arc::clone(&total), Arc::clone(&self.sources), proxy.clone(), work.clone()); let (c, hold) = (Arc::clone(&cancel), self.proxy_hold); // STRIAPROXYOFF (SR915): the flag and the hold the closure reads
        let handle = std::thread::Builder::new()
            .name("nle-proxy".into())
            .spawn(move || -> Result<u64, String> {
                let video: Box<dyn crate::nle_export::VideoEncoder> = Box::new(crate::nle_export::HalfSize(crate::nle_export::video_named("h264", tl.tb).expect("h264 is a VIDEO_NAMES word")));
                let mut progress = |k: u64, of: u64| -> Result<(), ExportError> {
                    d.store(k, Relaxed);
                    tt.store(of, Relaxed);
                    proxy_gate(&c, hold, k) // STRIAPROXYOFF (SR915): the hold, then Esc's refusal (file tail)
                };
                let r = export_as_with(&tl, 0..n, &sources, &dir, video, AudioOut::None, Container::Mp4, &mut progress).map_err(|e| { let _ = std::fs::remove_dir_all(&dir); e.to_string() })?; // STRIAPROXYOFF (SR915): a failed or cancelled job leaves no work dir
                std::fs::rename(dir.join("video.mp4"), &out).map_err(|e| format!("{}: {e}", out.display()))?;
                std::fs::write(&stamp, now).map_err(|e| format!("{}: {e}", stamp.display()))?;
                let _ = std::fs::remove_dir_all(&dir);
                Ok(r.frames)
            })
            .map_err(|e| format!("{}: {e}", work.display()))?;
        self.proxy = Some(ProxyJob { src, reel: reel.to_string(), path: proxy.clone(), done, total, handle: Some(handle), cancel, sgen: self.sources_gen });
        Ok(format!("building ({why}) -> {}", proxy.display()))
    }
    /// One clock tick for the proxy job: a finished job attaches its proxy and reports; true then (the preview repaints).
    pub fn proxy_tick(&mut self) -> bool {
        if !self.proxy.as_ref().is_some_and(|j| j.handle.as_ref().is_some_and(|h| h.is_finished())) {
            return false;
        }
        self.finish_proxy();
        true
    }
    /// Block until the running proxy job ends and report it as [`Face::proxy_tick`] would; false when none runs.
    pub fn wait_proxy(&mut self) -> bool {
        if self.proxy.is_none() {
            return false;
        }
        self.finish_proxy();
        true
    }
    /// Join the job, attach the proxy (`Sources::set_proxy`) and put `proxy: <reel>: <n> frames -> <path>` (or the refusal)
    /// on the message line.
    fn finish_proxy(&mut self) {
        let Some(mut j) = self.proxy.take() else { return }; if self.proxy_stale(&mut j) { return; } // STRIAPROXYWATCH (SR9079): a job cloned before its reel reloaded attaches nothing and rebuilds (file tail)
        let r = match j.handle.take().map(|h| h.join()) {
            Some(Ok(Ok(frames))) => std::fs::read(&j.path)
                .map_err(|e| format!("{}: {e}", j.path.display()))
                .and_then(|b| self.sources.set_proxy(j.src, b).map_err(|e| e.to_string()))
                .map(|()| format!("{frames} frames -> {}", j.path.display())),
            Some(Ok(Err(e))) => Err(if j.cancel.load(Relaxed) { format!("cancelled at {}/{} frames", j.done.load(Relaxed), j.total.load(Relaxed)) } else { e }), // STRIAPROXYOFF (SR915): Esc's stop by name
            _ => Err("the proxy thread panicked".to_string()),
        };
        let ok = r.is_ok(); // STRIAFACENOTEJOBS (SR10033)
        self.notes.error = Some(format!("proxy: {}: {}", j.reel, r.unwrap_or_else(|e| e)));
        self.job_say(ok); // STRIAFACENOTEJOBS (SR10033): a finished build is the face note (file tail)
        self.proxy_next(); // STRIAPROXYOFF (SR915): `proxy all` chains the next reel (file tail)
    }
}

// ---- STRIAPROJECTBIN (LEDGER SR885): the source bin Surface (named tail block) ----
// The split editor's third Surface, [`BIN_SURFACE`]: timeline_core view's `paint_bin` (one row per source: the reel, its
// duration as timecode, the kind read from the tracks its clips sit on) and `bin_hit`. A click on a row is SR852's word
// `insert <reel> 0 <duration>` (`view::bin_word`) through [`Face::verb`]: the reel's whole range at the playhead on the first
// track holding it, ONE commit and one undo step, a refusal on the message line by name. A row dragged up off the bin
// onto the tracks becomes SR9081's source drag (NLE-BIN-DRAG: STRIABINDRAG SR9981, file tail).

/// The split editor's bin Surface (the sources list).
pub const BIN_SURFACE: &str = "stria.nle.bin";

/// The bin's Surface as the face stores it (in [`Split::bin`]): its tetra number and its canvas. STRIAFACEBINB (LEDGER
/// SR1310): its pointer state (buttons, the first shown row, the wheel's remainder, the press's drag) is
/// timeline_core::face's `BinState`, `Face::core.bin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinPane {
    pub n: u32,
    pub canvas: (u32, u32),
}

/// What [`Face::bin`] answers: the bin's number and canvas, and its first shown row (STRIABINSCROLL SR939; read from the core's
/// `BinState::top`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BinSurface {
    pub n: u32,
    pub canvas: (u32, u32),
    pub top: usize,
}

/// STRIAFACEBINB (LEDGER SR1310): the face's file facts as the bin core reads them (`timeline_core::face::BinFacts`): the
/// reel's facts line, a lost sequence row, the kinds its media feeds — `nle::Sources`, the host's file access.
pub(super) struct BinSrc<'a>(pub(super) &'a Sources);

impl timeline_core::face::BinFacts for BinSrc<'_> {
    fn facts(&self, tl: &Timeline, id: timeline_core::SourceId) -> Option<String> {
        self.0.bin_facts(tl, id)
    }
    fn lost(&self, tl: &Timeline, row: usize) -> bool {
        lost_text(self.0, tl, row).is_some()
    }
    fn feeds(&self, src: timeline_core::SourceId, kind: Kind) -> bool {
        self.0.feeds(src, kind)
    }
}

/// STRIABINLOSTRANGE (SR10019): the refusal text for source row `i` when it is a lost sequence reel (`<reel>: <facts>`);
/// `None` for any other row (SR9187's rule; [`Face::bin_lost_row`] and [`BinSrc`]'s `lost` both read it).
pub(super) fn lost_text(sources: &Sources, tl: &Timeline, i: usize) -> Option<String> {
    let s = tl.sources.get(i)?;
    if sources.seq_lost_of(&s.reel).is_none() || s.seq_path.is_none() {
        return None;
    }
    sources.bin_facts(tl, s.id).map(|f| format!("{}: {f}", s.reel))
}

impl Face {
    /// Put the source bin on Surface `n` of a split face ([`Face::on_surfaces`] first; an unsplit face is returned
    /// unchanged). Its canvas starts at the tracks' width, one [`view::BIN_ROW_H`] row per source.
    pub fn with_bin(mut self, n: u32) -> Face {
        let Some(s) = self.split else { return self };
        let rows = self.state.timeline.sources.len().max(1) as u32;
        self.split = Some(Split { bin: Some(BinPane { n, canvas: (self.canvas.0, view::BIN_ROW_H * rows) }), ..s });
        self.core.bin = timeline_core::face::BinState::default(); // STRIABINSCROLL (SR939): row 0, no wheel remainder; STRIABINTHREE (SR9025): no drag; STRIAFACEBINB (LEDGER SR1310): the core's
        self
    }
    /// The bin's Surface, when the face has one.
    pub fn bin(&self) -> Option<BinSurface> {
        self.split.and_then(|s| s.bin).map(|b| BinSurface { n: b.n, canvas: b.canvas, top: self.core.bin.top })
    }
    /// A pointer message from the bin Surface (`Some(repaint)`); `None` for every other message. STRIAFACEBINB (LEDGER
    /// SR1310): the roads are timeline_core::face's `bin` (face/bin.rs); this hands it the face's facts and performs its answer
    /// ([`Face::binned`]).
    pub(super) fn bin_input(&mut self, msg: &SMessage) -> Option<bool> {
        let b = self.split?.bin?;
        let ev = self.event(msg);
        let th = self.canvas.1 as f64;
        let pt = match ev.input { Some(timeline_core::face::Input::Move { x, y } | timeline_core::face::Input::Release { x, y, .. }) => Some((x, y + th)), _ => None }; // the tracks point a carried release's click reads its meter at
        let hc = self.hover_key(); // the preview highlight before a carried move, as `hover` reads it
        let at = timeline_core::face::BinAt { canvas: b.canvas, view: &self.bin_view, src: &BinSrc(&self.sources), tracks: timeline_core::face::At { layout: self.layout(), peaks: &self.peaks, split: self.split.is_some(), meter: pt.and_then(|(x, y)| self.meter_clip_at(x, y)) }, th };
        let r = timeline_core::face::bin(&ev, &mut self.core, &mut self.state, &at)?;
        Some(self.binned(hc, r))
    }
    /// STRIAFACEBINB (LEDGER SR1310): THE performer of a bin answer, in its contract's order: the load (the source play memory
    /// forgotten, or the refusal's text), then the act (the canvas stored, the word road, the refusal texts, the select note,
    /// the ONE move / release performers; a carried release, then the kept marks).
    fn binned(&mut self, hc: (Option<u8>, u8), b: timeline_core::face::Binned) -> bool {
        use timeline_core::face::{BinAct, Load};
        match b.load {
            Some(Load::Loaded) => self.forget_source_play(), // STRIASOURCEMARKS (SR9145): a load starts its play memory fresh
            Some(Load::Refused(e)) => self.notes.error = Some(format!("source: {e}")),
            Some(Load::Lost(r)) => if let Some(e) = self.bin_lost_row(r) { self.notes.error = Some(format!("source: {e}")); }, // STRIABINMONITOR (SR9919): a lost sequence row is refused, nothing loaded
            Some(Load::Missed) | None => {}
        }
        match b.act {
            BinAct::Taken(r) => r,
            BinAct::Canvas { w, h } => {
                if let Some(s) = self.split { self.split = Some(Split { bin: s.bin.map(|p| BinPane { canvas: (w, h), ..p }), ..s }); }
                true
            }
            BinAct::Verb(w) => self.verb(&w), // a row's word, the header's `bin-sort` (STRIABINSORTMORE SR9240)
            BinAct::Lost(r) => {
                if let Some(e) = self.bin_lost_row(r) { self.notes.error = Some(e); } // STRIASEQBIN (SR9187) / STRIABINLOSTRANGE (SR10019)
                true
            }
            BinAct::LayRefused { word, e } => {
                self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)); // STRIABINSCROLL (SR939): an unused reel's lay refused by its word // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
                true
            }
            BinAct::Picked { row, n } => {
                let reel = self.state.timeline.sources.get(row).map(|s| s.reel.clone()).unwrap_or_default();
                timeline_core::face::picks::source_select_line(&reel, n).write(&mut self.notes); // STRIASOURCESELECTBIN (SR9903); STRIAHOSTROADS P (SR1355): the line is timeline_core::face::picks'
                true
            }
            BinAct::Moved(m) => self.moved(hc, m), // STRIABINDRAG (SR9981): the carried drag's move
            BinAct::Released(r) => {
                let r = self.released(r);
                timeline_core::face::bin_carry_kept_marks(&mut self.core, &mut self.state); // STRIABINDRAGRANGEMARKS (SR10020): after the release
                r
            }
        }
    }
    /// The bin's pixels (`Role::Bin`): timeline_core view's `paint_bin`, the labels through [`Labels`].
    pub(super) fn paint_bin(&self) -> Vec<u8> {
        let (w, h) = self.bin().map(|b| b.canvas).unwrap_or(self.canvas);
        let mut lab = self.labels.as_ref().map(|s| Labels(s, Some(&self.lcache)));
        self.bin_range_paint(view::paint_bin_thumb_in(&self.state.timeline, w, h, self.bin().map_or(0, |b| b.top), vo(self.order), lab.as_mut().map(|t| t as &mut dyn view::Text), Some(&(|id: timeline_core::SourceId| self.bin_facts(id)) as &dyn Fn(timeline_core::SourceId) -> Option<String>), Some(&self.bin_view))) // STRIABINTHREE (SR9025): a row drag's range bar (file tail); STRIABINSCROLL (SR939): the rows from the first shown one (timeline_core view.rs tail); STRIABINMORE (SR976): the scroll thumb on overflow (view.rs tail); STRIASEQBIN (SR9187): each row's reel facts (file tail)
    }
    /// [`Face::frames`]' blits, with the bin's appended when the face has one.
    pub(super) fn bin_blit(&mut self, mut v: Vec<SMessage>) -> Vec<SMessage> {
        if let Some(b) = self.bin() {
            let pixels = self.paint_role(Role::Bin);
            v.push(SMessage::SurfaceBlit { url: BIN_SURFACE.into(), width: b.canvas.0, height: b.canvas.1, pixels, damage: None, scroll: None });
        }
        v
    }
}

#[cfg(test)]
mod striaprojectbin_tests {
    use super::*;
    use timeline_core::{Mode, SourceId, edl};

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn face() -> Face {
        plain().on_surfaces(0, 1).with_bin(2)
    }

    fn click(n: u32, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserClick(x, y, n)
    }

    fn blit(m: &SMessage) -> (&str, u32, u32, &[u8]) {
        let SMessage::SurfaceBlit { url, width, height, pixels, .. } = m else { panic!("not a blit: {m:?}") };
        (url.as_str(), *width, *height, pixels.as_slice())
    }

    /// The bin is the third blit, painted by timeline_core view's `paint_bin`; a split face without a bin and an unsplit
    /// face keep their blits.
    #[test]
    fn striaprojectbin_frames_carry_the_bin_last() {
        let mut f = face();
        assert_eq!(f.bin().map(|b| (b.n, b.canvas)), Some((2, (320, 2 * view::BIN_ROW_H))));
        let frames = f.frames();
        assert_eq!(frames.len(), 3);
        assert_eq!(blit(&frames[0]).0, PREVIEW_SURFACE);
        assert_eq!(blit(&frames[1]).0, TRACKS_SURFACE);
        let want = view::paint_bin(&f.state.timeline, 320, 36, Order::Rgba, None, None, None);
        assert_eq!(blit(&frames[2]), (BIN_SURFACE, 320, 36, want.as_slice()));
        assert_eq!(f.paint_role(Role::Bin), want);
        assert_eq!(plain().on_surfaces(0, 1).frames().len(), 2, "no bin: the two split blits");
        let mut unsplit = plain().with_bin(2);
        assert!(unsplit.bin().is_none());
        assert_eq!(unsplit.frames().len(), 1);
    }

    /// A click on bin row B is SR852's `insert B 0 50`: B's whole range laid at the playhead on V1, one undo step, the EDL
    /// round trip; the same pixels on the tracks Surface are the clip face's click, not an insert.
    #[test]
    fn striaprojectbin_click_inserts_the_reel_at_the_playhead() {
        let mut f = face();
        let tl0 = f.state.timeline.clone();
        f.state.seek(15);
        assert!(f.on(&click(1, view::bin_point(1))), "the tracks Surface takes its own click");
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0), "no insert from the tracks Surface");
        f.state.deselect();
        f.state.seek(15);
        assert!(f.on(&click(2, view::bin_point(1))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, tl0.place(0, Clip::new(SourceId(1), 0, 50, 15), Mode::Insert).unwrap());
        assert_eq!(f.state.timeline.tracks[1], tl0.tracks[1], "only the reel's first track moves");
        assert_eq!((f.state.selected(), f.state.playhead, f.state.undo_depth()), (Some(Clip::new(SourceId(1), 0, 50, 15)), 65, 1));
        let text = edl::write(&f.state.timeline, "BIN").unwrap();
        assert_eq!(edl::parse(&text, 25).unwrap(), f.state.timeline);
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0, "one undo restores");
        assert!(!f.on(&click(2, (5.0, 40.0))), "under the last row (the canvas is 36 px): nothing");
        assert_eq!(f.state.timeline, tl0);
    }

    /// A press / release pair is ONE insert (the trailing click is not a second); a reel on no track is refused by name.
    #[test]
    fn striaprojectbin_release_is_the_click_and_refusal_by_name() {
        let mut f = face();
        let (x, y) = view::bin_point(0);
        f.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 2 });
        assert_eq!(f.state.undo_depth(), 0, "a press changes nothing");
        f.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 2 });
        f.on(&click(2, (x, y)));
        assert_eq!(f.state.undo_depth(), 1, "one insert per press / release");
        let (mut tl, src) = synth_fixture();
        tl.add_source("C", 25);
        let mut g = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2);
        assert_eq!(g.bin().unwrap().canvas, (320, 3 * view::BIN_ROW_H));
        assert!(g.on(&click(2, view::bin_point(2))));
        assert_eq!(g.notes.error.take(), Some(format!("insert C 0 25: {}", EditError::NoTrack)));
        assert_eq!((&g.state.timeline, g.state.undo_depth()), (&tl, 0));
    }

    /// The bin Surface's resize sizes its canvas only; a move on it is taken and changes nothing.
    #[test]
    fn striaprojectbin_resize_and_move_stay_on_the_bin() {
        let mut f = face();
        let (canvas, preview) = (f.canvas, f.split().unwrap().preview_canvas);
        assert!(f.on(&SMessage::BrowserResize(200, 54, 2)));
        assert!(!f.on(&SMessage::BrowserResize(200, 54, 2)), "the same size: no repaint");
        assert_eq!(f.bin().unwrap().canvas, (200, 54));
        assert_eq!((f.canvas, f.split().unwrap().preview_canvas), (canvas, preview));
        assert!(!f.on(&SMessage::BrowserMouseMove(5.0, 5.0, 2)));
        assert!(f.pointer().is_none(), "the bin's pointer is not the tracks'");
        assert_eq!(blit(&f.frames()[2]).1, 200);
    }
}

// ---- STRIATCSET (LEDGER SR908): `tc <unit>` sets the readout directly; `t` keys `tc` (named tail block) ----
// `tc timecode|frames|seconds|off` sets SR872's readout unit (`off`: none) through `Face::tc_verb`'s first line; bare `tc`
// still cycles. A view word: no undo step, no dirty. An unknown or extra argument keeps the unit and names itself in
// `last_error`. The key `t` (a KEYS row, its HELP phrase) fires bare `tc` through `Face::verb`. Stria-view: `tc:<unit>`.
// Owed: NLE-TC-KERNEL, NLE-TC-DROPFRAME (SR872's), NLE-TC-SET-BUTTON (the one TC button cycles).


impl Face {
}

#[cfg(test)]
mod striatcset_tests {
    use super::*;

    /// Every unit's word parses back to it; `off` is none; anything else is not a unit.
    #[test]
    fn striatcset_unit_words_round_trip() {
        for u in [TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds] {
            assert_eq!(tc_unit_of(u.word()), Some(Some(u)));
        }
        assert_eq!(tc_unit_of("off"), Some(None));
        for w in ["Frames", "", "fps", "tc"] {
            assert_eq!(tc_unit_of(w), None, "{w:?}");
        }
    }
}

// ---- STRIAZOOMFITKEYS (LEDGER SR907): fit keys and the refit on resize (named tail block) ----
// `\` and `|` are KEYS rows naming the VERBS words `zoom-fit` / `zoom-sel` (Shift+Z, the usual fit key, is redo here), so
// they reach `fit_verb` through `Face::key`'s VERBS road; HELP names both. A successful fit remembers `(sel, zoom, view)`;
// the tracks resize arm of `Face::on` refits at the new width while the zoom and the view still equal what the fit set
// (every other view word, the wheel, `BrowserZoom`, `zoom-` / `zoom+` / `zoom0`, changes one of them). The memory is taken
// before the refit: a refused refit (the set emptied) reports once through `fit_verb`'s own road and is not repeated. A view
// change: no undo step, the document not dirtied. Owed: NLE-ZOOMFIT-KEYS-KERNEL (the Player's EDIT_KEYS byte, after its fit).

impl Face {
}

// ---- STRIATRACKGAINSTEP (LEDGER SR901): the track gain words' message line (named tail block) ----
// `track-gain [<dB>]` / `track-gain-` / `track-gain+` ride timeline_core's ONE verb dispatch (SR864's
// `set_selected_track_gain`); the face puts the outcome on its message row (the face note since SR9880; a refusal on `last_error`): `track-gain: A2
// -6.0 dB` (the selected clip's track, [`db_words`]) after an edit, `<the word as typed>: <EditError>` for a refusal.
impl Face {
    /// The track gain words; `None` for any other word.
    pub(super) fn track_gain_face_verb(&mut self, v: &str) -> Option<bool> {
        v.split_ascii_whitespace().next().filter(|w| matches!(*w, "track-gain" | "track-gain-" | "track-gain+"))?;
        match self.state.verb(v) {
            Some(Ok(())) => {
                self.track_gain_note(self.gain_track(v).and_then(|t| self.state.timeline.tracks.get(t).map(|tr| format!("track-gain: {} {}", track_word(&self.state.timeline, t), db_words(tr.gain_cdb))))); // STRIATRACKGAINMSG (SR9880): the success line is the face note (file tail); STRIACLIPGAINMSG (SR9893): the line built here, handed in
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            None => return None,
        }
        Some(true)
    }
}

/// A track as a person names it: its kind's letter and its 1-based number within the kind (`V1`, `A2`).
pub(super) fn track_word(tl: &Timeline, ti: usize) -> String {
    tl.track_name(ti).unwrap_or_else(|| String::from("A1")) // STRIATRACKGAINKEYSNEXT (SR983): timeline_core's ONE name rule
}

// ---- STRIAGAPSBLACK (LEDGER SR909): the close-gaps message row names the black fades it removed (named tail block) ----
// `close-gaps` still rides timeline_core's ONE verb dispatch (one commit); this only reads the selected track before and after
// to name what went: a refusal is the usual `close-gaps: <why>`, and a close that removed a closed gap's to-black / from-black
// says so (`close-gaps: closed 2 gaps, removed 1 fade`). A close with no fade removed stays silent, as before.
impl Face {
    /// The `close-gaps` word with its note; `None` for any other word.
    pub(super) fn gaps_note_verb(&mut self, v: &str) -> Option<bool> {
        if let Some(r) = self.gaps_keep_all_note_verb(v) { return Some(r); } if let Some(r) = self.gaps_three_note_verb(v) { return Some(r); } if let Some(r) = self.gaps_more_note_verb(v) { return Some(r); } if let Some(r) = self.gaps_all_note_verb(v) { return Some(r); } if v != "close-gaps" { // STRIAGAPSALLTRACKS (SR929): `close-gaps all` and its note (file tail); STRIAGAPSMORE (SR969): `close-all` and `close-gaps sync` (file tail); STRIAGAPSTHREE (SR9028): `close-sync` and `close-gaps keep` (file tail); STRIAGAPSKEEPALL (SR9829): `close-gaps keep all` / `close-gaps keep sync` and their notes (file tail)
            return None;
        }
        let track = self.state.selection.map(|(t, _)| t);
        let count = |tl: &Timeline, t: Option<usize>| t.and_then(|t| tl.tracks.get(t)).map_or(0, |k| k.transitions.len());
        let (gaps, fades) = (track.map_or(0, |t| self.state.timeline.gap_count(t)), count(&self.state.timeline, track));
        match self.state.verb(v) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
            Some(Ok(())) => {
                let gone = fades.saturating_sub(count(&self.state.timeline, track));
                if let Some(n) = timeline_core::face::notes::close_gaps_note(v, gaps, gone) {
                    self.notes.set(Some(n)); // STRIAGAPSTHREE (SR9028): a success line is a note; STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)
    }
}

// ---- STRIAPERFPREVIEWCACHE (LEDGER SR918): the preview still and the reel summaries cached by key (named tail block) ----
// SR890 measured the paint's hot spot: `paint_role` re-rendered `preview` on every paint a played tick did not feed (a select, a
// hover tick, a message, a help toggle each re-decoded the unchanged playhead frame), and `reel_line` re-read
// `Sources::summary` every paint. The still is now kept by key like `trans_still`: (the timeline as painted, the playhead; while a source is loaded its reel and the source playhead, SR9837 round eight); a
// paint with the same key renders nothing and shows the still a render would give (render is deterministic per
// (timeline, sources, t); the face's `Arc<Sources>` is fixed after `Face::new`), so every golden is byte-identical. A played
// still drops the key (the next idle paint renders once, as before); a preview error drops it (an error re-reports every paint,
// as before). A reel's summary is read once per SourceId, again after `seq_relink` reopens that reel (fold3 r5) and after `seq_follow`, `seq_follow_owed`, `seq_import` and `watch_sources` reopen it (fold3 r6, `drop_summary`). Owed: NLE-PERF-PREVIEW-CACHE-AUDIO, NLE-PERF-PREVIEW-PLAYED-KEY,
// NLE-PERF-MESSAGE-SHAPE.

use timeline_core::SourceId;

/// STRIAPERFPREVIEWCACHE (SR918): the key of the face's preview still, the count of `preview` renders the paint made, and the
/// reel summaries read so far with their count (locked only for a lookup or a push, never across a summary).
#[derive(Default)]
pub(super) struct PreviewCache {
    pub(super) key: Option<(Timeline, i64)>,
    renders: u64,
    pub(super) played: Option<(Timeline, i64)>, // STRIAPERFMORE (SR974): the last played render's (timeline, playhead) when it rendered one tick (file tail)
    pub(super) band: std::sync::Mutex<Option<BandPx>>, // STRIAPERFTHREE (SR9037): the painted preview band kept by still (file tail)
    summaries: std::sync::Mutex<(Vec<(SourceId, Option<String>)>, u64)>,
}

impl PreviewCache {
    /// `taken`: a played tick's still was taken; it drops the key. Returns `taken`.
    pub(super) fn taken(&mut self, taken: bool) -> bool {
        if taken {
            self.key = self.played.take(); // STRIAPERFMORE (SR974): a taken one-tick still is preview's for that key (file tail)
        }
        taken
    }
    /// True when the still was rendered for `(tl, t)`; otherwise the key becomes `(tl, t)`, one render is counted, and the
    /// caller renders `preview`.
    pub(super) fn hit(&mut self, tl: &Timeline, t: i64) -> bool {
        if self.key.as_ref().is_some_and(|(k, kt)| *kt == t && k == tl) || self.video_hit(tl, t) { // STRIAPERFMORE (SR974): an audio-only change keeps the still (file tail)
            return true;
        }
        self.key = Some((tl.clone(), t));
        self.renders += 1;
        false
    }
    /// The render failed: no key (the next paint renders again).
    pub(super) fn miss(&mut self) {
        self.key = None;
    }
    /// Source `id`'s `Sources::summary`, read once per id (`drop_summary` drops a reopened reel's entry).
    pub(super) fn summary(&self, src: &Sources, id: SourceId) -> Option<String> {
        if let Some((_, s)) = self.summaries.lock().unwrap_or_else(|e| e.into_inner()).0.iter().find(|(i, _)| *i == id) {
            return s.clone();
        }
        let s = src.summary(id);
        let mut g = self.summaries.lock().unwrap_or_else(|e| e.into_inner());
        g.0.push((id, s.clone()));
        g.1 += 1;
        s
    }
    /// fold3 r6 (SR918): drop source `id`'s cached summary, read again at the next reel line; called right after a site
    /// reopens that reel's media (`seq_relink`, `seq_follow`, `seq_follow_owed`, `seq_import`, `watch_sources`). No generation moves (SR9912).
    pub(super) fn drop_summary(&mut self, id: SourceId) {
        self.summaries.get_mut().unwrap_or_else(|e| e.into_inner()).0.retain(|(s, _)| *s != id); // fold3 r5 (SR9953 x SR918): the reopened reel's cached summary dropped by its SourceId (moved here from `seq_relink`, body unchanged)
    }
}

impl Face {
    /// STRIAPERFPREVIEWCACHE (SR918): how many `preview` renders the paint has made (one per changed key).
    pub fn preview_renders(&self) -> u64 {
        self.pcache.renders
    }
    /// STRIAPERFPREVIEWCACHE (SR918): how many `Sources::summary` reads the message row has made (one per reel).
    pub fn summary_reads(&self) -> u64 {
        self.pcache.summaries.lock().unwrap_or_else(|e| e.into_inner()).1
    }
}

#[cfg(test)]
mod striaperfpreviewcache_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false);
        f.state.playhead = 3;
        f
    }

    fn pixels(blits: Vec<SMessage>) -> Vec<u8> {
        match blits.into_iter().last() {
            Some(SMessage::SurfaceBlit { pixels, .. }) => pixels,
            _ => panic!("a blit"),
        }
    }

    /// STRIAPERFPREVIEWCACHE M3: a help toggle, a message and a select with the playhead and timeline unchanged decode nothing.
    #[test]
    fn striaperfpreviewcache_same_key_decodes_once() {
        let mut f = face();
        f.frames();
        assert_eq!(f.preview_renders(), 1);
        assert!(f.verb("help"));
        f.frames();
        assert!(f.verb("help"));
        f.frames();
        f.notes.error = Some("a message".into());
        f.frames();
        f.state.select(0, 0).expect("clip 0 on V1");
        f.frames();
        assert_eq!(f.state.playhead, 3);
        assert_eq!(f.preview_renders(), 1, "same (timeline, playhead): no second render");
        let want = preview(&f.state.timeline, &f.sources, 3).expect("renders");
        assert_eq!(f.still().cloned(), want);
    }

    /// STRIAPERFPREVIEWCACHE M3: a playhead move, an edit and its undo each render once; split, the tracks Surface renders none.
    #[test]
    fn striaperfpreviewcache_key_change_renders() {
        let mut f = face();
        f.frames();
        f.state.playhead = 14;
        f.frames();
        assert_eq!(f.preview_renders(), 2);
        f.state.select(0, 1).expect("reel B clip under tick 14");
        f.frames();
        assert_eq!(f.preview_renders(), 2, "a select keeps the key");
        assert_eq!(f.state.verb("split"), Some(Ok(())));
        f.frames();
        assert_eq!(f.preview_renders(), 3);
        assert_eq!(f.state.verb("undo"), Some(Ok(())));
        f.frames();
        f.frames();
        assert_eq!(f.preview_renders(), 4, "the cache holds one key");
        let mut s = face().on_surfaces(1, 2);
        assert_eq!(s.frames().len(), 2);
        assert_eq!(s.frames().len(), 2);
        assert_eq!(s.preview_renders(), 1, "split: one render per key");
    }

    /// STRIAPERFPREVIEWCACHE M3: a paint from the cached still is byte-identical to a fresh face's paint of the same state.
    #[test]
    fn striaperfpreviewcache_bytes_identical() {
        let mut a = face();
        a.frames();
        assert!(a.verb("help"));
        assert!(a.verb("help"));
        let cached = pixels(a.frames());
        assert_eq!(a.preview_renders(), 1);
        let mut b = face();
        assert_eq!(cached, pixels(b.frames()));
    }

    /// STRIAPERFPREVIEWCACHE M3: the message row reads a reel's summary once.
    #[test]
    fn striaperfpreviewcache_summary_once_per_reel() {
        let mut f = face();
        let (a, b) = (f.state.timeline.tracks[0].clips[0].src, f.state.timeline.tracks[0].clips[1].src);
        f.state.select(0, 0).expect("reel A clip");
        let line = f.reel_line();
        assert_eq!(f.reel_line(), line);
        assert_eq!(f.reel_line(), line);
        assert_eq!(f.summary_reads(), 1);
        assert_eq!(line, f.sources.summary(a).map(|s| format!("A: {s}")));
        f.state.select(0, 1).expect("reel B clip");
        assert_eq!(f.reel_line(), f.sources.summary(b).map(|s| format!("B: {s}")));
        assert_eq!(f.summary_reads(), 2);
        f.state.select(0, 0).expect("reel A clip");
        assert_eq!(f.reel_line(), line);
        assert_eq!(f.summary_reads(), 2);
    }
}

// ---- STRIAEXPORTQUEUESKIP (LEDGER SR914): the queue's skip / clear words and the queued-timeline snapshot (named tail block) ----
// `export-skip` cancels the running export through SR881's `Face::export_skip` (the next queued request starts when
// `export_tick` reports the cancel); `export-clear` drops the waiting requests and leaves the running job. Both are view
// words: no `commit`, no undo step, no dirty document. Each queued request carries the timeline as it stood when queued
// (`ExportRequest.timeline`); `start_request` swaps it into `self.state.timeline` around the unchanged `start_export`
// (face thread only, nothing paints in between), so its range check, total, span and the thread's clone all read the
// snapshot. Owed: NLE5D-EXPORT-QUEUE-KEY (a key for export-skip; Esc stays cancel-all).

impl Face {
    /// Start a queued request over its own snapshot timeline through the unchanged [`Face::start_export`]; the live
    /// timeline is back in place before this returns, whatever the outcome.
    pub(super) fn start_request(&mut self, r: &mut ExportRequest) -> Result<(), String> {
        std::mem::swap(&mut self.state.timeline, &mut r.timeline);
        let res = self.start_export(&r.dir, &r.fmt, None, r.range.clone(), r.audio, r.opts.clone(), r.plan.clone()); self.mark_named(&res); self.carry_marker(&res, r); // STRIAEXPORTRANGEBAND (SR9099): a queued start is named on the running row (file tail); STRIAEXPORTNAMES (SR9124): the marker name rides into the job (file tail)
        std::mem::swap(&mut self.state.timeline, &mut r.timeline);
        res
    }
    /// The queue's words: `export-skip` (`export: skipping (<n> waiting)`, or `export-skip: no export running`) and
    /// `export-clear` (`export: dropped <n> waiting`); `None` for any other word.
    pub(super) fn export_queue_verb(&mut self, v: &str) -> Option<bool> {
        match v {
            "export-skip" => {
                let line = if self.export_skip() { format!("export: skipping ({} waiting)", self.export_queue.len()) } else { "export-skip: no export running".to_string() };
                self.notes.error = Some(line);
                Some(true)
            }
            "export-clear" => {
                let n = self.export_clear();
                self.notes.error = Some(format!("export: dropped {n} waiting"));
                Some(true)
            }
            "export-list" => { self.notes.error = Some(self.export_list()); Some(true) } // STRIAEXPORTQUEUELIST (SR932): the waiting requests on the message row, a view word (file tail)
            _ => self.export_move_verb(v), // STRIAEXPORTNAMES (SR9124): export-up / export-down (file tail)
        }
    }
    /// Drop the waiting export requests, the running job untouched; the number dropped.
    pub fn export_clear(&mut self) -> usize {
        let n = self.export_queue.len();
        self.export_queue.clear();
        n
    }
}

