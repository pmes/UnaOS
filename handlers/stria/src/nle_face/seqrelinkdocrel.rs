// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Stria — face (a part of `nle_face`). STRIA-FACE-FILE-CAP (LEDGER SR1549): nle_face.rs lines 19263-20338,
//! the blocks STRIASEQRELINKDOCREL to STRIAMARKKEYUNDONAME, moved whole.

use super::*;

// ---- STRIASEQRELINKDOCREL (LEDGER SR9942): `seq` / `seq-relink` read a relative pattern against the document's folder (named tail block) ----
// On a face with a document, the `seq` and `seq-relink` words hand THE one open road (`Sources::add_sequence`, through
// `seq_import` / `Sources::seq_relink`) a relative pattern joined onto the document's folder by the loaders' one join
// (nle.rs `seq_doc_join`); an absolute pattern, or any pattern on a face with no document, goes on as typed. The stored
// pattern is unchanged in rule: the save's `seq_doc_rel` writes one under the folder relative to it. A refusal from the
// open road now names the absolute pattern it read. Face thread only, no lock, no new state. Kernel: no line (the Player
// opens no sequence and never sees either word).

impl Face {
    /// STRIASEQRELINKDOCREL (SR9942): the pattern `pat` a `seq` / `seq-relink` word opens: joined onto the document's
    /// folder ([`crate::nle::seq_doc_join`]) when the face has a document, else as typed.
    pub(super) fn seqrelink_docrel(&self, pat: &str) -> String {
        match &self.doc_path {
            Some(doc) => crate::nle::seq_doc_join(pat, doc),
            None => String::from(pat),
        }
    }
}
// ---- STRIASEQHOLESCOUNTALL (LEDGER SR9842): the reel line counts every tick of the reel (named tail block) ----
// SR9194's reel-line count (`seq_marks_fact`) read the strip's VISIBLE kept marks; it now reads a second kept list, THE walk
// (nle.rs `Sources::seq_hole_ticks`) over the whole timeline through THE cache fn `seq_holes_cached`, so an off-screen
// hole counts too. The whole-range walk stats every file of every hold reel's clips, so it runs only on a paint where the
// reel line shows a hold reel ([`Face::seq_count_src`]: THE line's clip [`Face::reel_line_clip`], hovered-dwelt else
// selected, whose source is an open image sequence the model holds), at most once a second while that stays true; the
// list is dropped when it stops (no stat at all with no hold reel on the line) and by `seq-retry` / `seq-retry all`.
// Also restores SR9194's wire (the count on the line) lost in the fold2 pick. Not an `EditorState::verb` word. Kernel: no line.

/// STRIASEQHOLESCOUNTALL (LEDGER SR9842): the whole timeline as a tick range for the count's walk.
const SEQ_COUNT_ALL: std::ops::Range<i64> = i64::MIN..i64::MAX;

/// STRIASEQHOLESCOUNTALL: keep the whole-range hole ticks in `cache` while the reel line shows hold reel `shown`
/// (recomputed when empty or older than [`SEQ_HOLE_EVERY`]); drop them when it shows none. Fields, not `&mut Face`.
pub(super) fn seq_count_fill(cache: &mut SeqHoleCache, sources: &Sources, tl: &Timeline, shown: Option<timeline_core::SourceId>) {
    if shown.is_none() {
        *cache = None;
        return;
    }
    let _ = seq_holes_cached(cache, sources, tl, SEQ_COUNT_ALL, true);
}

impl Face {
    /// STRIASEQHOLESCOUNTALL (SR9842): THE clip the reel line names: the hovered clip once dwelt, else the selected one.
    pub(super) fn reel_line_clip(&self) -> Option<Clip> {
        self.hover_dwelt().and_then(|(t, i)| self.state.timeline.tracks.get(t)?.clips.get(i).copied()).or_else(|| self.state.selected())
    }
    /// STRIASEQHOLESCOUNTALL: the reel line's source when it is an open image sequence under hold (the reels
    /// `Sources::seq_hole_ticks` walks); `None` otherwise.
    pub(super) fn seq_count_src(&self) -> Option<timeline_core::SourceId> {
        self.reel_line_clip().map(|c| c.src).filter(|&s| self.sources.is_seq(s) && self.state.timeline.source(s).is_some_and(|x| x.seq_holes))
    }
    /// STRIASEQHOLESCOUNTALL: whether the reel line's whole-range count is kept (a walk has run and is not dropped).
    pub fn seq_count_kept(&self) -> bool {
        self.seq_count_cache.is_some()
    }
}

// ---- STRIASEQLEASEREFUSAL (LEDGER SR9925): the sequence sites release the decode worker's lease; one true busy clause (named tail block) ----
// SR9079's `bg_lease` parks a clone of the face's `Arc<Sources>` on the decode worker at every paint of a served face, and
// only `watch_sources` released it (`bg_release`) before its `Arc::get_mut`. `seq_import`, `seq_relink` and `seq_follow`
// took `get_mut` without it, so a served face that had painted refused every sequence import, relink or follow with a
// text blaming an export that was not running. Each now calls the one `bg_release` first. The refusal that still stands
// (a clone held by an export, a worker job in flight, a proxy build or a loudness / normalize scan) reads ONE clause,
// `SEQ_SOURCES_BUSY`, with each site's own tail. No generation moves: a relink or follow reopens media without moving
// `sources_gen`, so heads and tables cached from the old frames stay (as before). Face thread only, no lock.

/// STRIASEQLEASEREFUSAL (SR9925): the clause a sequence import, relink or follow is refused with while another clone of
/// the face's sources lives.
pub const SEQ_SOURCES_BUSY: &str = "the sources are in use by an export or a background job";

// ---- STRIASEQUNDOEXPORT (LEDGER SR9936): an undo's sequence follow waits out the export (named tail block) ----
// SR9196's `seq_follow` reopens each reel whose pattern an undo or redo changed; while another clone of the face's
// sources lived (an export, a proxy build, a scan, a worker job) it named the refusal and dropped the moved reels, so the
// open files never followed. The refused reels are now kept in `seq_owed` (`seq_owe`, each once) and `seq_follow_owed`
// reopens them through the SAME `Sources::seq_reopen` at the model's pattern when it runs: at the end of an export
// (`finish_export`, before a queued export takes the sources) and at the next acting input (`Face::on`). A second undo
// or redo of a reel already owed leaves it owed once: it is reopened once, at the pattern the model holds when the
// follow runs. A clone still held leaves the list owed, silent (the busy refusal was already named). A refused reopen is
// appended to the message row after the export's own line as `follow: <reel>: <why>`. The idle clock does not run it.
// Face thread only, no lock; no generation moves.

/// STRIASEQUNDOEXPORT (SR9936): the prefix of a refused owed follow on the message row.
pub const SEQ_FOLLOW_TAG: &str = "follow";

impl Face {
    /// STRIASEQUNDOEXPORT (SR9936): keep each of `moved`'s ids not already owed.
    pub(super) fn seq_owe(&mut self, moved: &[timeline_core::Source]) {
        for s in moved {
            if !self.seq_owed.contains(&s.id) {
                self.seq_owed.push(s.id);
            }
        }
    }
    /// STRIASEQUNDOEXPORT (SR9936): reopen every owed untitled reel at the model's pattern through `Sources::seq_reopen`
    /// once no other clone of the sources lives; nothing while an export runs or a clone is held (still owed). Refusals
    /// joined `; ` after `<SEQ_FOLLOW_TAG>: ` and appended to `last_error` after `; ` (alone when none stands).
    pub(super) fn seq_follow_owed(&mut self) {
        if self.seq_owed.is_empty() || self.export.is_some() {
            return;
        }
        self.bg_release();
        let Some(sources) = std::sync::Arc::get_mut(&mut self.sources) else {
            return;
        };
        let owed = std::mem::take(&mut self.seq_owed);
        let errs: Vec<String> = self.state.timeline.sources.iter().filter(|s| s.title.is_none() && owed.contains(&s.id)).filter_map(|s| sources.seq_reopen(s, self.doc_path.as_deref()).err()).collect();
        for id in &owed { self.pcache.drop_summary(*id); } // fold3 r6 (SR918): each owed reel was reopened, or dropped as lost on a refusal; its line is read again. fold3 r7: an owed id the filter skipped (titled now, or gone from the model) is neither reopened nor dropped; only its cached summary goes, read again at its next paint
        if errs.is_empty() {
            return;
        }
        let tail = format!("{SEQ_FOLLOW_TAG}: {}", errs.join("; "));
        self.notes.error = Some(match self.notes.error.take() {
            Some(l) => format!("{l}; {tail}"),
            None => tail,
        });
    }
}

// ---- STRIAEXPORTAGAINSNAPSHOT (LEDGER SR9887): export-again as-exported replays the timeline the last export rendered (named tail block) ----
// SR9183 owed NLE-EXPORT-AGAIN-SNAPSHOT (replay the timeline as exported). Every job keeps the timeline `start_export`
// rendered (`ExportJob.timeline`, the clone the thread takes; under SR914's `start_request` swap that is the queued
// snapshot) and `remember_export` keeps it in `ExportAgain.timeline`. `export-again as-exported` swaps that timeline into
// `self.state.timeline` around SR9198's ONE replay `replay_export` (SR914's swap, the same road a queued start takes), so
// the range is re-read off the snapshot's own marks / markers (the range as exported), an idle face starts over the
// snapshot and a running job queues it (`export_or_queue`'s `ExportRequest.timeline` clone is then the snapshot). The live
// timeline is swapped back on every road out of the replay. Bare `export-again` is unchanged (the live timeline). A view
// word: no commit, no undo step, no dirty document. Face thread only, no lock. The replay reads the live `sources` (named by SR9900 when reloaded, by SR9912 when relinked).
// Owed: none (NLE-EXPORT-AGAIN-SNAPSHOT-SOURCES BUILT by SR9900, file tail).

/// STRIAEXPORTAGAINSNAPSHOT (SR9887): the one argument `export-again` takes: replay the timeline the last export rendered.
const AGAIN_AS_EXPORTED: &str = "as-exported";
/// STRIAEXPORTAGAINSNAPSHOT (SR9887): the message for any other `export-again <form>`.
const EXPORT_AGAIN_USAGE: &str = "export-again: usage: export-again [as-exported]";
/// STRIAEXPORTAGAINSNAPSHOT (SR9887): `export-again as-exported` before any export has ended.
const AGAIN_AS_EXPORTED_NONE: &str = "export-again as-exported: nothing finished yet";
/// STRIAEXPORTAGAINSNAPSHOT (SR9887): `export-again as-exported` over a remembered request that kept no timeline.
const AGAIN_AS_EXPORTED_NO_TIMELINE: &str = "export-again as-exported: the last export kept no timeline";

impl Face {
    /// `export-again <form>`; `None` for any other word and for bare `export-again` with spaces (unchanged). `as-exported`
    /// replays the last ended request over the timeline that job rendered through [`Face::replay_export`]; any other form
    /// is [`EXPORT_AGAIN_USAGE`]. Every outcome is the message row.
    pub(super) fn export_again_snapshot_verb(&mut self, v: &str) -> Option<bool> {
        let mut words = v.split_whitespace();
        if words.next() != Some("export-again") {
            return None;
        }
        let form: Vec<&str> = words.collect();
        if form.is_empty() {
            return None;
        }
        if form != [AGAIN_AS_EXPORTED] {
            self.notes.error = Some(EXPORT_AGAIN_USAGE.to_string());
            return Some(true);
        }
        let Some(mut a) = self.last_export.clone() else {
            self.notes.error = Some(AGAIN_AS_EXPORTED_NONE.to_string());
            return Some(true);
        };
        let Some(mut tl) = a.timeline.take() else {
            self.notes.error = Some(AGAIN_AS_EXPORTED_NO_TIMELINE.to_string());
            return Some(true);
        };
        let word = format!("export-again {AGAIN_AS_EXPORTED}");
        let stale = self.again_stale_reels(&tl, a.sgen, a.used.as_deref()); // STRIAEXPORTAGAINRELINK (SR9912): and those relinked since (file tail); STRIAEXPORTAGAINSOURCES (SR9900): the range's reels reloaded since that export (file tail)
        let before = (self.export.is_some(), self.export_queue.len()); // STRIAEXPORTAGAINSOURCES (SR9900): whether the replay takes (file tail)
        std::mem::swap(&mut self.state.timeline, &mut tl);
        let taken = self.replay_export(&word, a);
        std::mem::swap(&mut self.state.timeline, &mut tl);
        self.again_stale_note(&stale, before); // STRIAEXPORTAGAINSOURCES (SR9900): the clause, only when the replay took (file tail)
        Some(taken)
    }
}

// ---- STRIAEXPORTAGAINSOURCES (LEDGER SR9900): export-again as-exported names the range's reels reloaded since that export (named tail block) ----
// SR9887 owed NLE-EXPORT-AGAIN-SNAPSHOT-SOURCES: the as-exported replay swaps the kept timeline in but reads the LIVE
// `sources`. Every media change (`watch_sources`, `seq_import`, `seq_relink`, `seq_follow`) mutates IN PLACE behind the one
// `Arc<Sources>` through `Arc::get_mut`, refused while another clone lives, so no old media survives a reload, and keeping
// the job's Arc in `ExportAgain` would block every later reload, relink and import. So the replay is true about its media
// instead: `ExportAgain` keeps the job's `sgen` and `used`, and `export-again as-exported` names on the message row the
// range's reels reloaded or relinked since that export (`AGAIN_AS_EXPORTED_STALE`), through SR9116's one staleness test lifted by a move
// into the pure `stale_reels` (`export_stale` calls it and keeps its own text and its `watch_seen.export`). Only when the
// replay took (started or queued); a refusal carries no clause. The replay still runs, over the current media. Face thread
// only, no lock. Owed: none (NLE-EXPORT-AGAIN-SNAPSHOT-RELINK BUILT by SR9912: a relinked sequence reel named by the
// kept snapshot against the live model, file tail).


impl Face {
    /// STRIAEXPORTAGAINSOURCES (SR9900): the reels (by name) a job cloned at `sgen` would read that reloaded later, `used`
    /// the range's reels (`None`: every reel). Pure: SR9116's one rule, moved out of [`Face::export_stale`].
    pub(super) fn stale_reels(&self, sgen: u64, used: Option<&[timeline_core::SourceId]>) -> Vec<String> {
        self.reloaded
            .iter()
            .filter(|(s, _)| self.sources_stale(Some(*s), sgen) && used.is_none_or(|u| u.contains(s))) // STRIAPROXYWORKERSCAN (SR9132); STRIASTALEWITNESS (SR9209): the one rule
            .map(|(s, _)| self.state.timeline.source(*s).map(|x| x.reel.clone()).unwrap_or_else(|| format!("{s:?}")))
            .collect()
    }
    /// STRIAEXPORTAGAINSOURCES (SR9900): append `<reels> reloaded or relinked since that export (...)` to the message row when the replay
    /// took (`before`, the running job and queue length before it, changed) and a reel of its range reloaded since.
    fn again_stale_note(&mut self, stale: &[String], before: (bool, usize)) {
        if stale.is_empty() || (self.export.is_some(), self.export_queue.len()) == before {
            return;
        }
        self.notes.error = Some(timeline_core::face::notes::error_clause(self.notes.error.take(), timeline_core::face::notes::again_stale_clause(stale))); // STRIAFACENOTES (SR1322): timeline_core::face's text
    }
}

// ---- STRIAEXPORTAGAINRELINK (LEDGER SR9912): export-again as-exported also names the range's sequence reels relinked since that export (named tail block) ----
// SR9900 owed NLE-EXPORT-AGAIN-SNAPSHOT-RELINK: `seq_import`, `seq_relink` and `seq_follow` reopen a sequence reel's media
// in place without moving `sources_gen` or `reloaded`, so `stale_reels` never named a reel relinked since that export.
// Recording them the way a reload is recorded would wake `proxy_stale`, `scan_see` / `loudness_stale`, `drain_bg`,
// `cache_sweep` and `export_stale` beyond naming, so the fact is read where it already lives: the kept snapshot
// (`ExportAgain.timeline`) holds each reel's `seq_path`, and every sequence media change moves the live model's `seq_path`
// (`set_seq_path`, the undo / redo model) or its `reel` (an id re-used after an undone import). `relinked_reels` compares
// the two; `again_stale_reels` joins its names after `stale_reels`'s, each once. A relink undone back to the same pattern
// reopens the same files: silent. No generation moves; `stale_reels` and `export_stale` are untouched. Face thread only,
// no lock. Owed: NLE-SEQ-LEASE-REFUSAL.

impl Face {
    /// STRIAEXPORTAGAINRELINK (SR9912): the reels (by their live name) of `snap` in `used` (`None`: every reel) whose live
    /// source has another sequence pattern or another reel name than the snapshot's. Pure.
    fn relinked_reels(&self, snap: &Timeline, used: Option<&[timeline_core::SourceId]>) -> Vec<String> {
        snap.sources
            .iter()
            .filter(|s| used.is_none_or(|u| u.contains(&s.id)))
            .filter_map(|s| self.state.timeline.source(s.id).filter(|x| x.seq_path != s.seq_path || x.reel != s.reel))
            .map(|x| x.reel.clone())
            .collect()
    }
    /// STRIAEXPORTAGAINRELINK (SR9912): the range's reels reloaded since `sgen` ([`Face::stale_reels`]), then those relinked
    /// since `snap` ([`Face::relinked_reels`]) not already named.
    fn again_stale_reels(&self, snap: &Timeline, sgen: u64, used: Option<&[timeline_core::SourceId]>) -> Vec<String> {
        let mut reels = self.stale_reels(sgen, used);
        for r in self.relinked_reels(snap, used) {
            if !reels.contains(&r) {
                reels.push(r);
            }
        }
        reels
    }
}

// ---- STRIAEXPORTAGAINOPTS (LEDGER SR9908): export-again keeps the export's encoder settings (named tail block) ----
// `start_export` (the one start) keeps a clone of its `(H264Opts, scale)` on the job (`ExportJob.opts`) before the
// export thread takes them; `finish_export` -> `remember_export` copies them into `Face.last_export`, and `replay_export`
// (THE replay `export-again` and `export-preset run` call) passes them back to `export_or_queue`. So `export-again` after
// an `export --preset <p>` (or a picked preset) renders with that preset's settings where it rendered at the defaults.
// A document preset (`timeline_core::ExportPreset`) keeps the settings only as the knob preset's word they match
// (`* UNA EXPORTKNOB`, STRIAEXPORTPRESETOPTS SR9917): `run_preset` replays that word's settings, else the defaults, and
// `save_preset`'s note says so when the last export ran with settings no knob preset names.

/// STRIAEXPORTAGAINOPTS (SR9908): the save note's suffix when the saved export ran with non-default encoder settings.
const PRESET_OPTS_NOT_KEPT: &str = " (encoder settings not kept: a run uses the defaults)";

/// STRIAEXPORTAGAINOPTS (SR9908): [`PRESET_OPTS_NOT_KEPT`] for settings that are neither the face's defaults nor a knob preset's (STRIAEXPORTPRESETOPTS SR9917), else "".
pub(super) fn opts_not_kept(o: &(H264Opts, u8)) -> &'static str {
    if *o == (H264Opts::default(), 1) || knob_word(o).is_some() { // STRIAEXPORTPRESETOPTS (SR9917): a knob preset's settings are kept as its word (file tail)
        ""
    } else {
        PRESET_OPTS_NOT_KEPT
    }
}

// ---- STRIAEXPORTPRESETOPTS (LEDGER SR9917): a document preset keeps the knob preset's word (named tail block) ----
// `export-preset save` stores the knob preset's word (`ExportPreset::knob`, `* UNA EXPORTKNOB` in the EDL) recovered from
// the last export's kept `(H264Opts, scale)` through THE table: the first `PRESETS` row whose settings are exactly that pair
// (none for the face's defaults, which `archive`'s pair equals). `export-preset run` looks the word back up through THE one
// lookup `preset_named` and replays its settings. Exact while every non-default pair the face can hold is a table row
// (`export --preset` and the picked preset are its only sources): an export with settings no row names (an operator row of
// SR9891's) keeps no word and `PRESET_OPTS_NOT_KEPT` still says so. Face thread only, no lock.
// Owed: NLE-EXPORT-PRESET-OPTS-USER (a word from the operator's own rows: the core parser judges only `PRESETS`).

/// STRIAEXPORTPRESETOPTS (SR9917): the knob preset's word whose settings are exactly `o`; None for the defaults or a pair
/// no row of the table sets.
pub(super) fn knob_word(o: &(H264Opts, u8)) -> Option<&'static str> {
    if *o == (H264Opts::default(), 1) {
        return None;
    }
    crate::nle_export::PRESETS.iter().find(|p| (p.opts(), p.scale) == *o).map(|p| p.name)
}

/// STRIAEXPORTPRESETOPTS (SR9917): the settings a kept knob word names through THE one lookup; the defaults for none.
pub(super) fn knob_opts(w: Option<&str>) -> (H264Opts, u8) {
    w.and_then(crate::nle_export::preset_named).map(|p| (p.opts(), p.scale)).unwrap_or((H264Opts::default(), 1))
}

// ---- STRIAEXPORTPRESETUSER (LEDGER SR9891): the operator's export preset rows through THE lookup (named tail block) ----
// NLE-EXPORT-PRESET-USER: the operator's own rows of THE knob table, in the form `ExportPreset::words` prints
// (timeline_core `export_presets::USER_PRESET_FORM`, one parser `parse_user_presets`). `Face::with_export_presets` takes the
// text at open (the `with_keymap` shape): the core parser reads the rows, then the host's tables judge each row's words
// (`VIDEO_NAMES`, `audio_named`); accepted, the face's table `Face.presets` is the built-ins then the rows (the text and the
// table leaked ONCE at open, the table's `&'static str` fields being what the kernel's export reads too); refused, the
// built-in table is kept and the one refusal line (`user_preset_refusal`, naming the row) is on the message row. Every
// reader of the table goes through THE lookup (`preset_in` / `preset_words_in`): `export --preset <name>`, the `preset`
// word and its bare cycle, a bare export's pick; a queued request copies its options. No commit, no undo step, no dirty
// document; face thread only, set before `serve`, immutable after, no lock. No store row exists yet (owed
// NLE-EXPORT-PRESET-USER-STORE: Principia's `stria.export_presets` and the one stria-view line that hands it here).

/// STRIAEXPORTPRESETUSER (SR9891): a row's video word is no `VIDEO_NAMES` word.
const USER_PRESET_FORMAT: &str = "has an unknown format";
/// STRIAEXPORTPRESETUSER (SR9891): a row's audio word is no `audio_named` word.
const USER_PRESET_AUDIO: &str = "has an unknown audio";

impl Face {
    /// STRIAEXPORT-FIT (SR1460): the face with `room` as its destination volume's reader (the library's entry a test hands a
    /// synthetic volume through; the product's is the host's, `nle_export::host_room`).
    pub fn with_room(mut self, room: fn(&std::path::Path) -> Box<dyn export_core::fit::Room>) -> Face {
        self.room_of = room;
        self
    }
    /// STRIAEXPORTPRESETUSER (SR9891): the face with the operator's preset rows after the built-in table. Empty text (or
    /// only blank rows): the built-in table, nothing said. A refused text keeps the built-in table and puts the one refusal
    /// line on the message row (`last_error`). View-only: no undo step, no dirty.
    pub fn with_export_presets(mut self, text: &str) -> Face {
        if timeline_core::export_presets::user_preset_rows(text).next().is_none() {
            return self;
        }
        let text: &'static str = Box::leak(text.to_string().into_boxed_str());
        let rows = match timeline_core::export_presets::parse_user_presets(text, &crate::nle_export::PRESETS) {
            Ok(rows) => rows,
            Err(e) => {
                self.notes.error = Some(e);
                return self;
            }
        };
        for (row, p) in timeline_core::export_presets::user_preset_rows(text).zip(rows.iter()) {
            let why = if !VIDEO_NAMES.contains(&p.video) {
                format!("{USER_PRESET_FORMAT} {} ({})", p.video, VIDEO_NAMES.join("|"))
            } else if crate::nle_export::audio_named(p.audio).is_none() {
                format!("{USER_PRESET_AUDIO} {} ({})", p.audio, crate::nle_export::AUDIO_NAMES.join("|"))
            } else {
                continue;
            };
            self.notes.error = Some(timeline_core::export_presets::user_preset_refusal(row, &why));
            return self;
        }
        self.presets = Vec::leak(crate::nle_export::PRESETS.iter().copied().chain(rows).collect());
        self
    }
    /// STRIAEXPORTPRESETUSER (SR9891): the face's preset table, the built-ins then the operator's rows.
    pub fn preset_table(&self) -> &'static [crate::nle_export::ExportPreset] {
        self.presets
    }
}

// ---- STRIAEXPORTQUEUEREORDER (LEDGER SR9922): the waiting entries in order (named tail block) ----
// NLE-EXPORT-QUEUE-REORDER-WITNESS. [`Face::export_queue_entries`] names every waiting export entry front first (the
// order `start_queued` starts them and the numbers export-list / export-up / export-down / export-drop use), each as
// (`entry_name`, the format word): the one name rule, so a marker entry reads its real name. export-list's line (capped at
// `EXPORT_LIST_SHOWN`) is untouched; stria-view's `"queue"` field reads this accessor. Read-only: no commit, no undo step,
// no dirty document. Face thread only, no lock.

impl Face {
    /// STRIAEXPORTQUEUEREORDER (SR9922): every waiting export entry, front first, as (its name, its format word).
    pub fn export_queue_entries(&self) -> Vec<(String, String)> {
        self.export_queue.iter().map(|r| (entry_name(&r.dir, r.marker.as_deref()), r.fmt.clone())).collect()
    }
}

// ---- STRIAAACRATECAP (LEDGER SR9867): an AAC rate above the ceiling no mix lifts, refused before any job (named tail block) ----
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); its rule is a row there.

// ---- STRIAAACRATECAPFACE (LEDGER SR9871): the mix's own AAC cap, refused before any job (named tail block) ----
impl Face {
    /// The span an export of `range` reads: the marked range, else the whole programme (`0..end_playing`). ONE rule:
    /// [`Face::start_export`]'s span and [`Face::striaaacratecapface_check`] both call it.
    pub(super) fn striaaacratecapface_span(&self, range: &Option<std::ops::Range<i64>>) -> std::ops::Range<i64> {
        range.clone().unwrap_or(0..self.state.timeline.end_playing())
    }
    /// Every export road's check before any dir, thread or queue entry ([`Face::start_export`], the queued branch of
    /// [`Face::export_or_queue`]): an `aac:<k>` above the cap of the mix the render would give the span
    /// ([`crate::nle::mix_format`], render's own format walk) is refused by the sink's own error
    /// ([`crate::nle_export::striaaacratecap_check`], `aac: aac:<k> is above the AAC-LC cap of <c> kb/s for <n> channel(s)
    /// at <rate> Hz (6144 bits a channel a frame)`). Any other audio word, a span with no audio (no mix format: the job
    /// runs as before), or a walk error (the job names the render error as before): `Ok`.
    pub(super) fn striaaacratecapface_check(&self, range: &Option<std::ops::Range<i64>>, audio: AudioOut) -> Result<(), String> {
        if !matches!(audio, AudioOut::Aac(_)) {
            return Ok(());
        }
        let span = self.striaaacratecapface_span(range);
        let Ok(Some((rate, ch))) = crate::nle::mix_format(&self.state.timeline, span, &self.sources) else { return Ok(()) };
        crate::nle_export::striaaacratecap_check(audio, rate, ch).map_err(|e| e.to_string())
    }
}

// ---- STRIAENTRYARGAACRATE (LEDGER SR9907): Tab completes aac:<k> from the rates the model names (named tail block) ----
// NLE-ENTRY-ARG-AAC-RATE: SR9169's Export row held the bare `aac` only, so `aac:` matched nothing and Tab never offered a
// rate. `arg_matches` is now THE filtered list both `Face::entry_arg_complete` and `Face::entry_hint` read: SR9141's
// `arg_values` under the prefix, then, at an Export position with a typed word starting `aac`, the `aac:<k>` rates the
// model already names (`aac_rate_words`: the default, the built-in presets', the timeline's saved presets', each parsed
// through the one audio table `nle_export::audio_named`); no rate ladder is invented. An `aac:<k>` that matches none of
// them hints the rate rule (`aac_rate_hint`) from `AAC_RATE_RULE`, the one const SR887's refusal reads too. View-only:
// no undo step, no dirty document, no paint change with the entry closed.



/// STRIAENTRYARGAACRATE (SR9907): `aac:<k>` for the default rate, every built-in preset's AAC rate and every saved preset's
/// AAC rate on `tl`, each read through `audio_named`; ascending k, one word per rate.
pub(super) fn aac_rate_words(tl: &Timeline) -> Vec<String> {
    let named = timeline_core::export_presets::PRESETS.iter().map(|p| p.audio.to_string());
    let saved = tl.export_presets.iter().map(|p| p.audio.clone());
    let mut ks: Vec<u32> = core::iter::once(String::from("aac")).chain(named).chain(saved).filter_map(|w| match crate::nle_export::audio_named(&w) {
        Some(crate::nle_export::AudioOut::Aac(k)) => Some(k),
        _ => None,
    }).collect();
    ks.push(crate::nle_export::DEFAULT_AAC_KBPS);
    ks.sort_unstable();
    ks.dedup();
    ks.into_iter().map(|k| format!("aac:{k}")).collect()
}



#[cfg(test)]
mod striaentryargaacrate_tests {
    use super::*;

    /// A word starting `aac` also offers the rates the model names, ascending, each one the audio table takes; a saved
    /// preset's rate joins in order; other prefixes are unchanged; an unmatched `aac:<k>` hints the rule the refusal reads.
    #[test]
    fn striaentryargaacrate_rates_and_rule() {
        let (mut tl, _) = synth_fixture();
        assert_eq!(matches_at(&tl, "export", 0, "aac"), ["aac", "aac:64", "aac:128"]);
        assert_eq!(matches_at(&tl, "export", 0, "aac:"), ["aac:64", "aac:128"]);
        assert_eq!(matches_at(&tl, "export", 2, "aac:1"), ["aac:128"]);
        assert!(matches_at(&tl, "export", 0, "aac:9").is_empty());
        assert_eq!(matches_at(&tl, "export", 0, "w"), ["wav"]);
        assert_eq!(matches_at(&tl, "export", 0, ""), values_at(&tl, "export", 0));
        assert!(matches_at(&tl, "tc", 0, "aac").is_empty());
        assert!(aac_rate_words(&tl).iter().all(|w| matches!(crate::nle_export::audio_named(w), Some(crate::nle_export::AudioOut::Aac(_)))));
        tl.export_presets.push(timeline_core::ExportPreset { name: "mine".into(), dir: "out".into(), fmt: "h264".into(), audio: "aac:96".into(), range: timeline_core::PresetRange::Whole, knob: None }); // fold3 round three: SR9917 added the knob field
        assert_eq!(matches_at(&tl, "export", 1, "aac:"), ["aac:64", "aac:96", "aac:128"]);
        assert_eq!(rate_hint_at("export", 0, "aac:9").as_deref(), Some("aac:KBPS takes a whole number of kb/s above 0 (aac alone: 128)"));
        assert_eq!(rate_hint_at("export", 0, "aac"), None);
        assert_eq!(rate_hint_at("tc", 0, "aac:9"), None);
        let e = export_core::words::parse(&["out", "aac:0"], &crate::nle_export::PRESETS, Road::Face, None).unwrap_err().to_string(); // STRIAEXPORTWORDS (SR1419): THE table's parse
        assert!(e.starts_with("aac rate \"0\": aac:KBPS takes a whole number of kb/s above 0; the words are export "), "{e}");
    }
}

// ---- STRIAENTRYARGTRACK (LEDGER SR9906): Tab completes a track label through the one table (named tail block) ----
// SR9141's table (`ENTRY_ARGS`) gains ONE kind `ArgKind::Track` and a row for each word whose first argument is a track:
// `mute`, `solo`, `track-`, `track-gain`, `track-gain-`, `track-gain+`, `track-lock` and `clips-to`. Its values are the
// document's tracks in track order through `Timeline::track_label` (`V1`, `A2`: THE spelling, which every parser of a track
// word reads back). Tab (`Face::entry_arg_complete`) and the hint (`Face::entry_hint`) both read it through `arg_values`.
// `copy-here track <label>` is not positional (the label follows a fixed word), `track-lock all|none|others` has no const a
// row could read, and `track+ video|audio` is not completed.


#[cfg(test)]
mod striaentryargtrack_tests {
    use super::*;
    use timeline_core::face::notes::track_labels; // STRIAWORDROAD B (SR1346): the vocabulary that read it moved to timeline_core::face::vocab

    /// Each track row reads `track_label` in track order; each label names its own track back; no second position, and a
    /// word with no row offers nothing.
    #[test]
    fn striaentryargtrack_rows_read_track_label() {
        let (tl, _) = synth_fixture();
        for w in ["mute", "solo", "track-", "track-gain", "track-gain-", "track-gain+", "track-lock", "clips-to"] {
            assert_eq!(values_at(&tl, w, 0), ["V1", "A1"], "{w}");
            assert!(values_at(&tl, w, 1).is_empty(), "{w}");
        }
        for (t, l) in track_labels(&tl).iter().enumerate() {
            assert_eq!(tl.track_named(l), Some(t), "{l}");
        }
        assert!(values_at(&tl, "copy-here", 0).is_empty());
    }
}

// ---- STRIAEXPORTFRAMEFORMAT (LEDGER SR9948): a frame path whose extension is not png is refused (named tail block) ----
// The frame road has ONE image writer, pixel_core's PNG `encode_rgba`; pixel_core reads jpeg and webp but has no encoder for
// either. Before this block `frame x.jpg` (face word, Frame button road, `nle frame`) wrote PNG bytes under the `.jpg` name and
// reported success; now `save_frame`'s first line refuses such a path through `frame_format`, writing nothing. A path with no
// extension stays a PNG, byte-identical. Owed: NLE-EXPORT-FRAME-FORMAT (jpeg / webp once pixel_core has an encoder).

/// STRIAEXPORTFRAMEFORMAT (SR9948): the ONE refusal text of a non-png frame path, after `<path>: `.
pub const FRAME_FORMATS: &str = "only .png is written (jpeg / webp owed: pixel_core has no encoder for either)";

/// STRIAEXPORTFRAMEFORMAT (SR9948): `Ok` for a path with no extension or the extension `png` in any case; any other extension
/// is [`FrameError::Format`] naming the path.
pub fn frame_format(path: &std::path::Path) -> Result<(), FrameError> {
    match path.extension() {
        None => Ok(()),
        Some(e) if e.eq_ignore_ascii_case("png") => Ok(()),
        Some(_) => Err(FrameError::Format(path.to_path_buf())),
    }
}

// ---- STRIAEXPORTLONEAUDIO (LEDGER SR9856): a lone audio word on the export verb is the audio (named tail block) ----
// `export aac:96` made a directory named `aac:96` (SR887's owed NLE-EXPORT-LONE-AUDIO): `export_audio_word`'s arm took the
// audio word only of two or three words, so one word fell to `export_args`' directory slot. Now a lone audio word
// (`wav` / `aac` / `aac:K` / `mp4` / `none`) is the audio with the default directory and h264, for `export` and
// `export marker(s)` alike (the one fn); a lone bad `aac:K` meets SR887's refusal; a picked preset leaves a lone audio
// word as it is (`picked_preset_words`), and `--preset` beside a lone audio or format word is refused by SR871's own
// `--preset <p> takes only [<dir>]` (it made a directory named `png` / `aac` before). A directory of such a name is
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); SR1419 (F4) reverses the `--preset` refusal: the last word written wins.
// written `./wav`.

// ---- STRIARESTORELOCK (LEDGER SR9836): recover's lock refusal named (named tail block) ----
// NLE-COMMIT-RESULT-DROPPED-B. `recover_from` applies the autosave through `EditorState::restore_result`; over a locked
// track whose content the autosave changes, `commit`'s guard refuses it and the face says which tracks
// (`recover: A1 is locked; unlock it first`, `recover: V1, A1 are locked; unlock them first`). The refusal returns before
// the face's autosave state is reset, and the file is never removed here, so nothing is lost: unlock, then `recover`.
// Each named track is found by THE guard itself (`Timeline::lock_guard_replace`, SR9855) on a probe with only that track locked; the
// guard's rule is not restated here.


// ---- STRIARAZORALLLOCK (LEDGER SR9820): the razor words' skipped locked tracks on the note (named tail block) ----
// NLE-RAZOR-ALL-LOCK. timeline_core's razor words skip a locked track (`EditorState::razor_locked` counts them, read
// before the word). An accepted cut's note gains `, 1 locked track skipped` / `, <k> locked tracks skipped` (nothing
// when none was skipped: the parent's note byte-identical). When every track the word would cut is locked the word is
// refused `EditError::Locked` and the message line names the count and the place: `split-all: 2 locked tracks under the
// playhead, nothing else to cut` (`split-sel` the same place, `split-marks` `under the in or out mark`).


// ---- STRIAGAPSYNCMARKERS (LEDGER SR9812): gap-close-sync words the markers it moves (named tail block) ----
// `gap_word` reads timeline_core's `Timeline::common_gaps_markers` before the close (beside the spans and ticks): the note
// gains `, 1 marker moved` / `, <k> markers moved` only when k > 0 (moved = the tick or the length changed), so with no
// marker the note is byte-identical; a close refused because two markers would share a tick reads
// `gap-close-sync: markers <first> and <second> would share <tc>`, each marker by its name (an unnamed one by its own
// timecode through THE tc rule `marker_tc`); every other refusal keeps `<word>: <EditError>`.


impl Face {
    /// STRIAGAPSYNCMARKERS: a gap word's refusal text: the two markers that would share a tick for `gap-close-sync`'s
    /// `Marker`, else `<word>: <EditError>`.
    pub(super) fn gap_sync_error(&self, v: &str, e: &EditError, mk: &Result<usize, (timeline_core::Marker, timeline_core::Marker, i64)>) -> String {
        match (v, e, mk) {
            (_, EditError::Marker, Err((p, q, t))) => { // STRIAEXTRACTMARKERS (SR9824): any word that passes an `Err` mk (gap-close-sync, extract-marks; file tail)
                let name = |m: &timeline_core::Marker| if m.name.is_empty() { self.marker_tc(m.at) } else { m.name.clone() };
                format!("{v}: markers {} and {} would share {}", name(p), name(q), self.marker_tc(*t))
            }
            _ => timeline_core::editor::refusal_note(v, e), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
    }
}
// ---- STRIAEXTRACTMARKERS (LEDGER SR9824): extract-marks words the markers it moves (named tail block) ----
// NLE-EXTRACT-MARKERS. timeline_core's `extract_range` now rides the markers over the extracted range (SR9812's map).
// `extract_markers_word` takes `extract-marks` first in the chain (SR10092 `marks_decor_word` may hand it the word): it reads `Timeline::spans_markers(&[(in, out)])`
// before the verb (with a mark unset: `Ok(0)`, and the verb refuses `NoMarks` as before), runs THE one dispatch
// `EditorState::verb` (one commit, one undo step), and only when k > 0 leaves the note
// `extract-marks: <range length> closed, <k> marker(s) moved` (the length through THE gap notes' writer `gaps_len`, the
// tail through the parent's `sync_markers_note`); with no marker moved the face is byte-identical to the generic road
// (no note, `last_error` untouched on success). A refusal goes through the parent's `gap_sync_error`, whose clash arm is
// now any word: its ONLY two callers are `gap_word` (an `Err` mk only for `gap-close-sync`, `Ok(0)` for every other gap
// word) and `extract_markers_word` (an `Err` mk only from `spans_markers`), so the clash reads
// `extract-marks: markers <a> and <b> would share <tc>` and every other refusal keeps `<word>: <EditError>`, the text
// `refusal_note` wrote before (a one-token word has no usage tail).
impl Face {
    /// STRIAEXTRACTMARKERS: `extract-marks` with its markers note / clash refusal; `None` for any other word.
    pub(super) fn extract_markers_word(&mut self, v: &str) -> Option<bool> {
        if v != "extract-marks" {
            return None;
        }
        let ab = match self.state.timeline.marks {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        };
        let mk = ab.map_or(Ok(0), |(a, b)| self.state.timeline.spans_markers(&[(a, b)]));
        match self.state.verb(v)? {
            Ok(()) => {
                if let (Some((a, b)), Ok(k)) = (ab, &mk) {
                    if *k > 0 {
                        self.notes.set(Some(format!("{v}: {} closed{}", gaps_len(&self.state.timeline, b - a), sync_markers_note(&mk))));
                    }
                }
            }
            Err(e) => self.notes.error = Some(self.gap_sync_error(v, &e, &mk)),
        }
        Some(true)
    }
}

// ---- STRIAEXTRACTMARKSLOCKS (LEDGER SR9827): the range words' locked tracks on the note and the message row (named tail block) ----
// NLE-EXTRACT-MARKS-LOCKS. Only when `EditorState::marks_locked` names a locked track does this word answer (else `None`:
// every unlocked form keeps its road byte-identical, sibling SR9824's `extract_markers_word` included; fold note: this
// call stands BEFORE SR9824's on the dispatch line, and SR9824 also edits lib.rs `extract_range`'s `let lifted` line).
// A taken `lift-marks` notes `lift-marks: 1 locked track skipped (A1)` / `lift-marks: 2 locked tracks skipped (V2 A1)`;
// a lift with only locked material between the marks reads `lift-marks: 2 locked tracks between the marks (V1 A1),
// nothing else to lift`; an extract that would change a locked track reads `extract-marks: A1 locked; extract closes
// the gap on every track, unlock it or use lift-marks` (`unlock them` for two or more); any other refusal `refusal_note`.
impl Face {
    /// STRIAEXTRACTMARKSLOCKS: `lift-marks` / `extract-marks` while a locked track is concerned; `None` otherwise.
    pub(super) fn marks_lock_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "lift-marks" | "extract-marks") {
            return None;
        }
        let ks = self.state.marks_locked(v);
        if ks.is_empty() {
            return None;
        }
        let tags = ks.iter().map(|&t| self.state.timeline.track_tag(t)).collect::<Vec<String>>().join(" ");
        let (k, s) = (ks.len(), if ks.len() == 1 { "" } else { "s" });
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(format!("{v}: {k} locked track{s} skipped ({tags})")));
            }
            Err(EditError::Locked) if v == "extract-marks" => {
                self.notes.error = Some(format!("{v}: {tags} locked; extract closes the gap on every track, unlock {} or use lift-marks", if k == 1 { "it" } else { "them" }));
            }
            Err(EditError::Locked) => self.notes.error = Some(format!("{v}: {k} locked track{s} between the marks ({tags}), nothing else to lift")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIAEXTRACTXFADENOTE (LEDGER SR10092): the range words name the joins they dropped and trimmed on the note (named tail block) ----
// NLE-EXTRACT-MARKS-XFADE-NOTE. Before `lift-marks` / `extract-marks` runs, `marks_decor_word` reads timeline_core's
// `Timeline::range_decor_counts` at the marks (the parent SR9869's own decor steps, diffed) and its ONE text
// `Timeline::range_decor_line`. With nothing dropped or trimmed (or a mark unset, or the count refused) it answers `None`
// and every road stays byte-identical. Otherwise it hands the word to SR9827's `marks_lock_word`, then SR9824's
// `extract_markers_word`, else runs THE verb with SR9827's Err arm (`refusal_note`, the generic road's text for a
// one-token word); when the word committed (SR913's `commits()` moved, no line read) the join line rides the note:
// `lift-marks: 2 joins trimmed to the in mark`, or after another note `<that note>, 1 join dropped`. A refusal stays on
// `last_error` as before, with no note. The kernel Player's band note is `edit_note`, read after the verb: it shows no
// join line (owed NLE-EXTRACT-MARKS-XFADE-NOTE-KERNEL).
impl Face {
    /// STRIAEXTRACTXFADENOTE: `lift-marks` / `extract-marks` when the range drops or trims a join; `None` otherwise.
    pub(super) fn marks_decor_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "lift-marks" | "extract-marks") {
            return None;
        }
        let (Some(a), Some(b)) = self.state.timeline.marks else { return None };
        let (d, t) = self.state.timeline.range_decor_counts(a, b).ok()?;
        let line = Timeline::range_decor_line(d, t)?;
        let mark = self.state.commits();
        let taken = match self.marks_lock_word(v).or_else(|| self.extract_markers_word(v)) {
            Some(r) => r,
            None => {
                if let Some(Err(e)) = self.state.verb(v) {
                    self.notes.error = Some(timeline_core::editor::refusal_note(v, &e));
                }
                true
            }
        };
        if self.state.commits() != mark {
            let note = match self.notes.note.take() {
                Some(n) => format!("{n}, {line}"),
                None => format!("{v}: {line}"),
            };
            self.notes.set(Some(note));
        }
        Some(taken)
    }
}

// ---- STRIACLIPDURSTEPRIPPLEBUTTONS (LEDGER SR9897): the ripple step buttons' words (named tail block) ----
// The stria-view buttons `Dur - Ripple` / `Dur + Ripple` send the VERBS words `duration-ripple` / `duration+ripple`, read by
// `Face::duration_word` as `duration- ripple` / `duration+ ripple`: THE parent's one walk (timeline_core
// `EditorState::step_duration` with its ripple flag, SR9878), one commit, the length on the note.


// ---- STRIACLIPDURNOTEALL (LEDGER SR9818): the length note after every word that changes the selection's clips (named tail block) ----
// `Face::verb` (the one road words and bound keys share) reads the set, its lengths (timeline_core
// `EditorState::selection_lens`, the walk `duration_note` words) and the note before `verb_unnamed`; after a taken word the
// note becomes `EditorState::duration_note` (through `set_note`) when the lengths changed, the set did not (a selection move
// is not a clip change), and the word left no refusal or success line in `last_error` and no note of its own (the opacity /
// xfade / title / duration notes stand). View-only: no commit, no dirty. Known gap: the `undo <n>` / `redo <n>` and history
// row words return before the hook in `Face::verb` and leave no length note.
// SR10228: a bare undo / redo / undo-all / redo-all keeps its own depths line first and the length line follows it after `; `.
impl Face {
    /// STRIACLIPDURNOTEALL: the selection set, its clip lengths and the note, read before a word.
    pub(super) fn duration_before(&self) -> (Vec<(usize, usize)>, Vec<i64>, Option<String>) {
        (self.state.set.clone(), self.state.selection_lens(), self.notes.note.clone())
    }
    /// STRIACLIPDURNOTEALL: after a taken word that changed the selection's lengths (set unchanged, no refusal, no note of
    /// its own) the note is the length line. SR10228: a bare undo / redo (and `undo-all` / `redo-all`) always leaves its
    /// own depths note (SR9311), and the row says undo / redo that restore a length leave the length note too: the length
    /// line is joined after the depths (`undo: 0 back, 1 forward; duration: 10 (00:00:00:10)`), so both are said once.
    pub(super) fn duration_after(&mut self, v: &str, taken: bool, before: (Vec<(usize, usize)>, Vec<i64>, Option<String>)) {
        let (set, lens, note) = before;
        let stepped = matches!(v, "undo" | "redo" | "undo-all" | "redo-all");
        if taken && self.notes.error.is_none() && (self.notes.note == note || stepped) && self.state.set == set && self.state.selection_lens() != lens {
            let line = self.state.duration_note();
            if let Some(line) = line {
                let joined = match self.notes.note.take() {
                    Some(own) if stepped && note.as_deref() != Some(own.as_str()) => format!("{own}; {line}"),
                    _ => line,
                };
                self.notes.set(Some(joined));
            }
        }
    }
}

// ---- STRIASELECTHEREKINDALONE (LEDGER SR9828): the select-here video|audio alone note (named tail block) ----
// `select-here video alone` / `select-here audio alone` run through timeline_core's ONE verb dispatch
// (`EditorState::select_here_kind_alone`: SR9496's kind walk, then the set narrowed to the kind, no link mate of the other
// kind); a success is the note `select-here <kind> alone: <n> clip(s) selected` (pluralised); no clip of the kind under
// the playhead reads `select-here <kind> alone: no <kind> clip under the playhead`, the selection kept; any other kind
// word and the bare `select-here alone` refuse with the ONE usage text `SELECT_HERE_ALONE_USAGE`, naming both forms. A view
// word: no undo step, not dirty. Fold note: claims only `select-here <w> alone` / `select-here alone` (last word `alone`,
// at most one word before it), so the unfolded `select-here add [kind]` / `select-here toggle [kind]` words pass by.

/// STRIASELECTHEREKINDALONE: the one usage text of both `alone` refusals.
const SELECT_HERE_ALONE_USAGE: &str = "select-here video alone | select-here audio alone";

impl Face {
    /// STRIASELECTHEREKINDALONE: the `select-here <w> alone` / `select-here alone` words and their note; `None` for any
    /// other word.
    pub(super) fn select_here_kind_alone_word(&mut self, v: &str) -> Option<bool> {
        let words: Vec<&str> = v.strip_prefix("select-here ")?.split_whitespace().collect();
        let kind = match words.as_slice() {
            [k, "alone"] => *k,
            ["alone"] => "",
            _ => return None,
        };
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let n = self.state.set.len();
                self.notes.set(Some(format!("select-here {kind} alone: {n} clip{} selected", if n == 1 { "" } else { "s" })));
            }
            Err(EditError::NoClip) => self.notes.error = Some(format!("select-here {kind} alone: no {kind} clip under the playhead")),
            Err(EditError::NotKind) if kind.is_empty() => self.notes.error = Some(format!("select-here alone: name a kind ({SELECT_HERE_ALONE_USAGE})")),
            Err(EditError::NotKind) => self.notes.error = Some(format!("select-here: '{kind}' is not video or audio ({SELECT_HERE_ALONE_USAGE})")),
            Err(e) => self.notes.error = Some(format!("{}: {e}", v.trim())),
        }
        Some(true)
    }
}

// ---- STRIATRACKGAINMSG (LEDGER SR9880): the track gain success line on the face note (named tail block) ----
// SR901's track gain words put `track-gain: A1 -6.0 dB` (the track `gain_track` names, `track_word`, `db_words`) on the
// face note through SR9243's one writer `set_note`, as SR9024's mute / solo do; `last_error` is cleared so the note shows
// (`message_text` reads `last_error` first). A refusal stays `<the word as typed>: <EditError>` on `last_error`.
// STRIACLIPGAINMSG (SR9893): SR838's clip gain / fade words hand their `audio_line` to the same fn (each caller builds its line).
impl Face {
    /// STRIATRACKGAINMSG (SR9880): the success line of a track or clip gain word, built by its caller, on the note.
    pub(super) fn track_gain_note(&mut self, line: Option<String>) {
        self.notes.error = None;
        self.notes.set(line);
    }
}
// ---- STRIADRAGNOTESTCHOST (LEDGER SR9969): the drag note's tick in the face's tc unit (named tail block) ----
// NLE-DRAG-NOTES-TC-HOST. `Face::release` hands `Drag::finish_note` (SR9170 / SR9190's ONE tick formatter) this fn: with
// the face's `tc` unit set a note's tick reads in it through `view::tc_readout`, THE readout text (the fps rule and SR964's
// NTSC base), so the note and the readout say one time; with the unit off it is `note_ticks`, byte for byte as before. No
// word of any note changes.

// ---- STRIATHUMBSBGCANCEL (LEDGER SR9935): a queued head the view no longer shows is not decoded (named tail block) ----
// SR997's worker decoded every queued job in order, so a head asked by one paint and scrolled off by the next still ran its
// decode ahead of the heads the view now shows. RULES:
// * MARK: a served face's `fill` ends (both its exits) in `Thumbs::end_paint`: ONE `view::thumb_want` call whose `have` records
//   every key it tests and answers each as asked, so the one want rule walks the whole visible set; the keys go into SR9044's
//   `wanted` (every face also marks in `fill`'s loop since SR10173; a served face marks through both, the same visible set).
// * CANCEL: `bg_cancel` sets `Bg.gone` to the in-flight heads not in THIS paint's `wanted` (a key one paint off the view is
//   skipped, and asked again if it comes back).
// * SKIP: the worker reads `gone` before each head decode (`bg_skip`); a gone head is dropped with its sources clone before the
//   send and answered `BgDone::Dropped`. Scans never cancel (`peaks_want` wants every audio clip's source, scrolled or not).
// * LAND: `WavePeaks::bg_dropped` counts it off `out` and removes its placeholder, so the paint that drains it (the drain runs
//   before `fill`) asks again if the key is shown.
// LOCK `Bg.gone` (one std Mutex): WRITTEN by the face thread once per served paint (`bg_cancel`, replaced wholesale);
// READ by the worker once per head job, before its decode (`bg_skip`);
// never held across a decode, a send or another lock. A poisoned lock panics neither side: both take the inner value.
// Owed: NLE-THUMBNAILS-BG-CANCEL-RUNNING (a head already decoding, or a dropped face's running job, finishes).

impl Thumbs {
    /// STRIATHUMBSBGCANCEL (SR9935): a served paint ends: every visible key into `wanted` through the one want rule, then the
    /// in-flight heads outside it cancelled. No worker: nothing.
    pub(super) fn end_paint(&mut self, tl: &Timeline, l: &Layout) {
        if self.bg.is_none() {
            return;
        }
        let seen = std::cell::RefCell::new(std::collections::BTreeSet::new());
        let _ = view::thumb_want(tl, l, &|s, t| {
            seen.borrow_mut().insert((s, t));
            Some(self.map.get(&(s, t)).and_then(|e| e.1.as_ref().map(|st| st.width as i64)))
        });
        self.wanted.extend(seen.into_inner());
        self.bg_cancel();
    }
    /// STRIATHUMBSBGCANCEL (SR9935): the cancel set becomes the in-flight heads this paint did not want.
    fn bg_cancel(&self) {
        let Some(bg) = self.bg.as_ref() else { return };
        let gone: std::collections::BTreeSet<(timeline_core::SourceId, i64)> = bg.heads.iter().filter(|k| !self.wanted.contains(k)).copied().collect();
        *bg.gone.lock().unwrap_or_else(|e| e.into_inner()) = gone;
    }
}

/// STRIATHUMBSBGCANCEL (SR9935): the worker's check before a decode: a head in `gone` is dropped (its sources clone with it)
/// and answered `Dropped`; any other job is handed back unchanged.
pub(super) fn bg_skip(job: BgJob, gone: &std::sync::Mutex<std::collections::BTreeSet<(timeline_core::SourceId, i64)>>) -> Result<BgJob, BgDone> {
    let key = match &job {
        BgJob::Head(_, src, src_in, _, _) => Some((*src, *src_in)),
        BgJob::Scan(..) => None,
    };
    let Some(key) = key else { return Ok(job) };
    let is_gone = gone.lock().unwrap_or_else(|e| e.into_inner()).contains(&key);
    if !is_gone {
        return Ok(job);
    }
    drop(job);
    Err(BgDone::Dropped(key))
}

impl WavePeaks {
    /// STRIATHUMBSBGCANCEL (SR9935): a skipped head landed: off `out` and `heads`, counted, its placeholder removed.
    pub(super) fn bg_dropped(&mut self, k: (timeline_core::SourceId, i64)) {
        if let Some(bg) = self.thumbs.bg.as_mut() {
            bg.out = bg.out.saturating_sub(1);
            bg.heads.retain(|h| *h != k);
            bg.dropped += 1;
        }
        if self.thumbs.map.get(&k).is_some_and(|e| e.1.is_none()) {
            self.thumbs.map.remove(&k);
        }
    }
}

impl Face {
    /// STRIATHUMBSBGCANCEL (SR9935): the queued heads the worker skipped because the view no longer showed them.
    pub fn bg_cancelled(&self) -> u32 {
        self.peaks.thumbs.bg.as_ref().map_or(0, |b| b.dropped)
    }
}

#[cfg(test)]
mod striathumbsbgcancel_tests {
    use super::*;

    fn gone_of(keys: &[(timeline_core::SourceId, i64)]) -> std::sync::Mutex<std::collections::BTreeSet<(timeline_core::SourceId, i64)>> {
        std::sync::Mutex::new(keys.iter().copied().collect())
    }

    #[test]
    fn striathumbsbgcancel_skip_answers_a_gone_head_only() {
        let id = timeline_core::SourceId(0);
        let tl = Timeline::new(25);
        let sources = Arc::new(Sources::new(&tl));
        let gone = gone_of(&[(id, 5)]);
        match bg_skip(BgJob::Head(tl.clone(), id, 5, sources.clone(), 0), &gone) {
            Err(BgDone::Dropped(k)) => assert_eq!(k, (id, 5)),
            _ => panic!("a gone head is answered Dropped"),
        }
        assert!(matches!(bg_skip(BgJob::Head(tl.clone(), id, 6, sources.clone(), 0), &gone), Ok(BgJob::Head(_, _, 6, _, _))), "a shown head decodes");
        assert!(matches!(bg_skip(BgJob::Scan(id, sources.clone(), 0), &gone), Ok(BgJob::Scan(..))), "a scan never cancels");
        assert_eq!(Arc::strong_count(&sources), 1, "every job's sources clone was dropped");
        println!("striathumbsbgcancel: gone head dropped, shown head and scan handed back");
    }

    #[test]
    fn striathumbsbgcancel_unshown_in_flight_heads_cancel_and_land() {
        let id = timeline_core::SourceId(0);
        let (a, b) = ((id, 1), (id, 2));
        let (tx, _jobs) = std::sync::mpsc::channel::<BgJob>();
        let (done, rx) = std::sync::mpsc::channel::<BgDone>();
        let gone = Arc::new(gone_of(&[]));
        let mut p = WavePeaks::default();
        p.thumbs.bg = Some(Bg { tx, rx, out: 2, heads: vec![a, b], scans: Vec::new(), lease: None, gone: gone.clone(), dropped: 0 });
        p.thumbs.insert(a, None);
        p.thumbs.insert(b, None);
        p.thumbs.wanted.insert(b);
        p.thumbs.bg_cancel();
        assert_eq!(*gone.lock().unwrap(), [a].into_iter().collect::<std::collections::BTreeSet<_>>(), "only the unshown in-flight head is gone");
        done.send(BgDone::Dropped(a)).unwrap();
        p.drain_bg(false, &[]);
        let bg = p.thumbs.bg.as_ref().unwrap();
        assert_eq!((bg.out, bg.dropped, bg.heads.clone()), (1, 1, vec![b]), "the skip counted off out and heads");
        assert!(!p.thumbs.map.contains_key(&a), "the skipped head's placeholder is gone: a view back asks again");
        assert!(p.thumbs.map.contains_key(&b), "the shown head's placeholder stays");
        println!("striathumbsbgcancel: gone={{a}}, out 2->1, dropped 1");
    }
}
// ---- STRIATHUMBSBGWAKE (LEDGER SR9928): the clock repaints for the decode worker only when a result lands (named tail block) ----
// SR997's served face held `serve`'s clock while a decode job was out and `clock_tick` reported `thumbs_pending`, so the whole
// canvas repainted on every tick until the worker emptied, finished results or not. RULES:
// * DRAIN: the clock tick runs SR997's ONE drain, `WavePeaks::drain_bg(false, ..)`, as the paint does (`wave_fill`).
// * REPAINT: the tick asks a repaint only when that drain moved the out count (a result landed, a stale one was dropped with its
//   placeholder, or the worker was lost and its placeholders removed) or the last paint's bound left wanted heads unasked
//   (`Thumbs.pending`). The clock guard is unchanged: while a job is out the clock still ticks, polling, without painting.
// * ORDER: the tick and the paint both run on the face thread and `serve`'s select runs one arm at a time, so a tick's drain is
//   wholly before or after a paint's ask-and-drain; each result is received from the channel once and decrements `out` once,
//   and a landed head is in the map (through `Thumbs::insert`) before the paint that reads it.
// An unserved face (no worker) reports exactly the old `thumbs_pending()`. No lock, thread, timer or field.

impl WavePeaks {
    /// STRIATHUMBSBGWAKE (SR9928): drain the worker's finished jobs without blocking; true when the out count moved.
    fn drain_landed(&mut self, reloaded: &[(timeline_core::SourceId, u64)]) -> bool {
        let before = self.thumbs.bg.as_ref().map(|b| b.out);
        if before.unwrap_or(0) == 0 {
            return false;
        }
        self.drain_bg(false, reloaded);
        self.thumbs.bg.as_ref().map(|b| b.out) != before
    }
}

impl Face {
    /// STRIATHUMBSBGWAKE (SR9928): the clock's thumbnail tick: true when a worker result landed on this tick or the last
    /// paint left wanted heads unasked (an unserved face: exactly [`Face::thumbs_pending`]).
    pub fn thumbs_tick(&mut self) -> bool {
        let landed = self.peaks.drain_landed(&self.reloaded);
        landed || self.peaks.thumbs.pending
    }
}
// ---- STRIATRACKHEIGHTWHEEL (LEDGER SR9920): the wheel over the header column scrolls the track rows (named tail block) ----
// The wheel message carries no modifier bits, so the form is by place: while the header column shows, the wheel over a
// track header (timeline_core view's `Layout::header_at`, the one header hit) steps `Face.row0` one row per `WHEEL_STEP`
// notch (down = later rows) through the parent's `view::row0_step` and its own `rows-up` / `rows-down` words. At either end
// it is taken and swallowed silently (SR939's bin wheel precedent): no zoom, no message. Everywhere else the wheel zooms as
// before. View state only: no `EditorState::verb`, no commit, not dirty.

// STRIAFACEDRAG (LEDGER SR1308): this block's `rows_wheel` moved into timeline_core::face (`face::scroll`, the wheel order).

#[cfg(test)]
mod striatrackheightwheel_tests {
    use super::*;

    /// A 320x100 face at 64 px rows with the header column: one row shows, so the band scrolls.
    fn scrolling_face() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        assert!(f.verb("headers"));
        assert_eq!(f.layout().row0_max(), 1);
        f
    }

    fn wheel(dy: f64) -> SMessage {
        SMessage::BrowserScroll(0.0, dy, 0)
    }

    /// Over a header a notch down shows row 1 and a second is swallowed at the end (no zoom, no message); half a notch is
    /// no step; a notch up shows row 0 again; the zoom never moves; no undo step, not dirty.
    #[test]
    fn striatrackheightwheel_header_wheel_steps_rows() {
        let mut f = scrolling_face();
        let z = f.state.scale();
        let y = f.layout().tracks_y as f64 + 2.0;
        f.on(&SMessage::BrowserMouseMove(4.0, y, 0));
        assert!(f.on(&wheel(WHEEL_STEP)));
        assert_eq!((f.row0(), f.state.scale()), (1, z));
        assert!(!f.on(&wheel(WHEEL_STEP)), "the last row is in view: swallowed");
        assert_eq!((f.row0(), f.state.scale(), f.notes.error.clone()), (1, z, None));
        assert!(!f.on(&wheel(-WHEEL_STEP / 2.0)), "half a notch is no step");
        assert!(f.on(&wheel(-WHEEL_STEP / 2.0)));
        assert_eq!((f.row0(), f.state.scale()), (0, z));
        assert!(!f.on(&wheel(-WHEEL_STEP)), "the first row is at the top: swallowed");
        assert_eq!((f.row0(), f.state.scale(), f.notes.error.clone()), (0, z, None));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatrackheightwheel: header wheel down -> row0 1, both ends swallowed, zoom {z:?} kept");
    }

    /// Right of the column, over the ruler's corner, and with the column off, the wheel zooms and the first row stays.
    #[test]
    fn striatrackheightwheel_elsewhere_still_zooms() {
        let mut f = scrolling_face();
        let l = f.layout();
        for (x, y) in [(l.left as f64 + 40.0, l.tracks_y as f64 + 2.0), (4.0, l.ruler_y as f64 + 2.0)] {
            let z = f.state.scale();
            f.on(&SMessage::BrowserMouseMove(x, y, 0));
            assert!(f.on(&wheel(-WHEEL_STEP)), "zoom in at ({x}, {y})");
            assert_ne!(f.state.scale(), z);
            assert_eq!(f.row0(), 0);
        }
        assert!(f.verb("headers"));
        let z = f.state.scale();
        f.on(&SMessage::BrowserMouseMove(4.0, l.tracks_y as f64 + 2.0, 0));
        assert!(f.on(&wheel(WHEEL_STEP)), "no column: the wheel zooms out");
        assert_ne!(f.state.scale(), z);
        assert_eq!(f.row0(), 0);
    }
}
// ---- STRIAMARKWORDTOGGLE (LEDGER SR9807): the typed mark words toggle through the editor's one toggle (named tail block) ----
// NLE-MARK-WORD-TOGGLE. The typed / `--do` words `mark in` / `mark out` fall through [`Face::verb`] to timeline_core's
// `EditorState::verb`, whose mark words now try `mark_toggle_word` first, so they clear a mark at its tick as the keys do.
// [`Face::source_in_out`] keeps no toggle of its own: its `mark in` / `mark out` call toggles the loaded source's mark.

#[cfg(test)]
mod striamarkwordtoggle_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// The typed `mark in` again at its tick clears the timeline's in mark; a refused out keeps its text.
    #[test]
    fn striamarkwordtoggle_typed_words_toggle_the_timeline_mark() {
        let mut f = plain();
        f.state.seek(5);
        assert!(f.verb("mark in"));
        assert_eq!(f.marks(), (Some(5), None));
        assert!(f.verb("mark in"));
        assert_eq!((f.marks(), f.state.undo_depth(), f.notes.error.take()), ((None, None), 2, None), "mark in again at 5 clears in");
        assert!(f.verb("mark in"));
        f.state.seek(2);
        assert!(f.verb("mark out"));
        assert_eq!(f.notes.error.take().as_deref(), Some("mark out: the in mark is not before the out mark"));
        assert_eq!(f.marks(), (Some(5), None));
    }

    /// With B loaded the face's `in` again at the source tick clears B's in mark through the editor's word; no commit.
    #[test]
    fn striamarkwordtoggle_face_in_toggles_the_source_mark() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next"));
        assert!(f.verb("in"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), None)));
        assert!(f.verb("in"));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)), "in again at 1 clears B's in");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!((f.marks(), f.state.undo_depth(), f.dirty()), ((None, None), 0, false));
    }
}
// ---- STRIAMARKKEYUNDONAME (LEDGER SR9840): the keys I / O clear through THE verb, named (named tail block) ----
// NLE-MARK-KEY-UNDO-NAME. The keys `I` / `O` (`mark in` / `mark out`) call timeline_core's `EditorState::verb` alone: since
// SR9807 its `marks_verb` tries `mark_toggle_word` first, so a key at its timeline mark clears it in the same one commit,
// now named by the word (it read `(unnamed)` when the key tried the toggle outside `verb`). A loaded source's clear is
// session state (no commit) and the set road is unchanged.

#[cfg(test)]
mod striamarkkeyundoname_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    fn text(f: &mut Face, k: &str) {
        assert!(f.on(&SMessage::BrowserText(k.into())), "{k}");
    }

    /// `I` / `O` again at their timeline mark clear it in one commit named `mark in` / `mark out`; undo puts it back.
    #[test]
    fn striamarkkeyundoname_key_clear_is_named() {
        let mut f = plain();
        f.state.seek(5);
        text(&mut f, "I");
        text(&mut f, "I");
        assert_eq!((f.marks(), f.state.undo_depth()), ((None, None), 2), "I again at 5 clears in");
        assert_eq!(f.state.history(2), vec![(2, Some("mark in")), (1, Some("mark in"))]);
        f.state.seek(15);
        text(&mut f, "O");
        text(&mut f, "O");
        assert_eq!((f.marks(), f.state.undo_depth()), ((None, None), 4), "O again at 15 clears out");
        assert_eq!(f.state.history(1), vec![(4, Some("mark out"))]);
        assert!(f.on(&SMessage::BrowserKey("Ctrl+z".into())));
        assert_eq!(f.marks(), (None, Some(15)), "undo restores the cleared out mark");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }

    /// The key road and the typed word leave the same marks, undo depth, history and dirty.
    #[test]
    fn striamarkkeyundoname_key_and_word_clear_alike() {
        let (mut k, mut w) = (plain(), plain());
        k.state.seek(5);
        w.state.seek(5);
        text(&mut k, "I");
        text(&mut k, "I");
        assert!(w.verb("mark in") && w.verb("mark in"));
        assert_eq!((k.marks(), k.state.undo_depth(), k.dirty()), (w.marks(), w.state.undo_depth(), w.dirty()));
        assert_eq!(k.state.history(2), w.state.history(2));
        assert!(k.notes.error.is_none() && w.notes.error.is_none());
    }

    /// With B loaded, `I` again at the source tick clears B's in mark: no commit, no undo step, no history entry.
    #[test]
    fn striamarkkeyundoname_source_key_clear_makes_no_commit() {
        let mut f = plain();
        assert!(f.verb("source B") && f.verb("src-next"));
        text(&mut f, "I");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), None)));
        text(&mut f, "I");
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)), "I again at 1 clears B's in");
        assert_eq!((f.marks(), f.state.undo_depth()), ((None, None), 0));
        assert!(f.state.history(1).is_empty());
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
    }
}

