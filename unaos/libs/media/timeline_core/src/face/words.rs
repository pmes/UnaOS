// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's WORD ROAD (STRIAWORDROAD, LEDGER SR1345): what answers an accepted word, for both Stria faces.
//!
//! CHARTER: Stria — shared-core. What answers an accepted word, for both faces: ONE table [`WORDS`], ONE lookup
//! [`class_of`], ONE road [`word_road`]. A child of [`super`] (the face core both Stria faces run). Every word a face
//! takes (the [`super::VERBS`] words, the keys ROWS words, the argument heads) has exactly ONE row and ONE [`Class`]:
//! * [`Class::Editor`]: `EditorState::verb` answers it (through the nothing-selected rule); the face runs it on its editor
//!   road, with its notes and `perform::verb`'s plan.
//! * [`Class::Core`]: a face word whose state lives in the face core ([`super::State`], [`super::HelpState`],
//!   [`super::EntryState`], the note storage [`super::NoteState`]): [`word_road`] performs it here. It never saves, never
//!   seeks and leaves the document, the undo stack and the selection as they were, so a face may run it at the press.
//! * [`Class::Platform`]: a face word whose performer is the platform's (the transport, the file system, an engine, a
//!   Surface): the core names the piece ([`Plat`]); the face performs it, or says it has no such piece ([`not_here_note`]).
//!
//! STRIAHOSTROADS (LEDGER SR1352-SR1355) emptied and deleted the fourth class SR1345 named (`HostRoad`, the host face's own
//! road): every word is answered here, by the editor, or by a named platform piece.
//!
//! The key road, [`super::route`], is this table entered at a key's word: ONE classifier. The lookup is the editor's ONE
//! word-table lookup (`editor::lookup`, NOSEL's shape).

use alloc::format;
use alloc::string::String;

use super::perform::Plan;
use super::{EntryState, HelpState, HelpTable, NoteState, Searched, State, WordState};
use crate::editor::EditorState;
use crate::EditError;

/// What answers a word ([`WORDS`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// `EditorState::verb` answers it (through nosel); the face runs it on its editor road.
    Editor,
    /// A face word the core performs here on the face's core states ([`word_road`]).
    Core(Own),
    /// A face word whose performer is the platform's: the face performs it, or says it has no such piece.
    Platform(Plat),
}

/// The face words the core performs ([`Class::Core`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// `help` (the help on / off) and `help <q>` (the search).
    Help,
    /// `roll-tool`: the trim handles roll; a live drag is dropped.
    RollTool,
    /// `snap`: the drag snap default flips.
    Snap,
    /// `zoom-fit` / `zoom-sel`: the timeline (or the selection) fills the face's width; the fit is remembered ([`refit`]).
    Fit,
    /// `enter` / `enter <text>`: the entry line opens.
    Entry,
    /// `history` / `history <n>`: the undo history note.
    History,
    /// `headers`: the track header column on / off.
    Headers,
    /// `ripple-all`: a ripple drag runs on every track.
    RippleAll,
    /// `rows+` / `rows-` / `rows0`: the track row height step.
    Rows,
    /// STRIAHOSTROADS N (SR1353): a list / info word: says its line ([`super::says`]); it moves nothing.
    Note,
    /// STRIAHOSTROADS N (SR1353): a step word that seeks or selects, then says its line ([`super::says`]): its plan seeks.
    Pick,
    /// STRIAHOSTROADS E (SR1354): `in` / `out [<tc>]`: the marks, one commit through `EditorState::set_marks` ([`super::edits`]);
    /// their refusals are composed text an `EditError` cannot carry. The plan saves when the marks changed.
    Marks,
    /// STRIAHOSTROADS E (SR1354): `title-ink-edit` / `title-size-edit` / `retitle-edit`: the entry line opens on the selected
    /// title's field ([`super::edits`]).
    EntryEdit,
    /// STRIAHOSTROADS P (SR1355): `tc` / `tc <unit>`: the readout's unit, [`super::State::tc`] ([`super::picks`]).
    Tc,
    /// STRIAHOSTROADS P (SR1355): `find-clip <text>`, `find-next`, `find-prev`: the text kept in [`WordState`] ([`super::picks`]).
    Find,
    /// STRIAHOSTROADS P (SR1355): `grade-slider [<channel>|off]`: the slider's armed channel ([`super::picks`]).
    GradeSlider,
}

impl Own {
    /// The Own rows a face may run at the press (SR1345 item 6): view state only, never a save, a seek, a selection or a
    /// line written by the document's words (the 13 rows of SR1345's table).
    pub fn at_press(self) -> bool {
        matches!(self, Own::Help | Own::RollTool | Own::Snap | Own::Fit | Own::Entry | Own::History | Own::Headers | Own::RippleAll | Own::Rows)
    }
}

/// The platform piece a [`Class::Platform`] word needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plat {
    /// `play`: play / pause.
    Play,
    /// `shuttle-` / `shuttle+`: a shuttle step (the row's word).
    Shuttle(&'static str),
    /// `stop`: stop, back to 1x.
    Stop,
    /// The transport's ranges: `loop`, `loop-marks`, `play-around`, `play-marks`, `through-marks`.
    Loop,
    /// `cancel`: the face's cancel road (the drag, the running jobs).
    Cancel,
    /// `meters-reset`: the meters' audio-fed holds (`view::MeterHold::clear`).
    Meters,
    /// `seqrate`: an image sequence reel's rate over its file count (`seq::rerate`).
    SeqRate,
    /// The image sequence reels on disk: `seq`, `seq-holes`, `seq-retry`, `seq-relink`, `seq-edit`.
    Sequence,
    /// The saved document: `save`, `recover`, `changed`, `undo-saved`, `redo-saved`, `goto-saved`.
    Document,
    /// Opening files: `open-recent`, `relink-edit`.
    Open,
    /// The exporter and its queue: `export...`, `preset`.
    Export,
    /// The loudness engine: `loudness`, `normalize`.
    Measure,
    /// The proxy transcoder: `proxy`, `proxy-off`, `proxy-all`.
    Proxy,
    /// A still written to a file: `frame`.
    Still,
    /// The source bin Surface: `bin-sort`, `bin-filter`.
    Bin,
    /// STRIAHOSTROADS N (SR1353): `info`: the standing info line over the picture, held for its seconds by the face's clock
    /// (the host's `INFO_SECS` and wall stamp); its text is the core's (`face::info::info_said`).
    InfoLine,
}

/// THE word table: one row per word a face takes, measured at 6c5b1b124 (STRIAWORDROAD's probe: `EditorState::verb` on a
/// two-track fixture, bare, selected, `<w> 1`, `<w> in 1`; the host's word handler for every other word). The coverage
/// tests hold it to [`super::VERBS`], the keys ROWS, the argument heads and the host's census words, and the Editor rows
/// to the dispatch; the host's `tests/wordroad.rs` types every row into the host face.
pub const WORDS: &[(&str, Class)] = &[
    // face::VERBS, in its order
    ("play", Class::Platform(Plat::Play)), ("prev", Class::Editor), ("next", Class::Editor), ("split", Class::Editor),
    ("delete", Class::Editor), ("undo", Class::Editor), ("redo", Class::Editor), ("zoom-", Class::Editor), ("zoom+", Class::Editor),
    ("[", Class::Editor), ("]", Class::Editor), ("{", Class::Editor), ("}", Class::Editor), ("lift", Class::Editor),
    ("size", Class::Editor), ("save", Class::Platform(Plat::Document)), ("export", Class::Platform(Plat::Export)),
    ("frame", Class::Platform(Plat::Still)), ("in", Class::Core(Own::Marks)), ("out", Class::Core(Own::Marks)), ("kind", Class::Editor),
    ("ease", Class::Editor), ("slip-", Class::Editor), ("slip+", Class::Editor), ("slide-", Class::Editor), ("slide+", Class::Editor),
    ("preset", Class::Platform(Plat::Export)), ("export-skip", Class::Platform(Plat::Export)),
    ("export-clear", Class::Platform(Plat::Export)), ("export-list", Class::Platform(Plat::Export)), ("close-sync", Class::Editor),
    ("close-all", Class::Editor), ("gap", Class::Editor), ("pip", Class::Editor), ("crop", Class::Editor),
    ("history", Class::Core(Own::History)), ("recover", Class::Platform(Plat::Document)), ("snap", Class::Core(Own::Snap)),
    ("meters-reset", Class::Platform(Plat::Meters)), ("track-up", Class::Editor), ("track-down", Class::Editor), ("info", Class::Platform(Plat::InfoLine)),
    ("loudness", Class::Platform(Plat::Measure)), ("link", Class::Editor), ("unlink", Class::Editor), ("track+ video", Class::Editor),
    ("track+ audio", Class::Editor), ("track-", Class::Editor), ("close-gaps", Class::Editor), ("copy", Class::Editor),
    ("cut", Class::Editor), ("paste", Class::Editor), ("paste-insert", Class::Editor), ("paste-over", Class::Editor),
    ("tc", Class::Core(Own::Tc)), ("xfade", Class::Editor), ("zoom-fit", Class::Core(Own::Fit)), ("zoom-sel", Class::Core(Own::Fit)),
    ("insert", Class::Editor), ("overwrite", Class::Editor), ("roll-", Class::Editor), ("roll+", Class::Editor), ("mark", Class::Editor),
    ("unmark", Class::Editor), ("speed", Class::Editor), ("mute", Class::Editor), ("solo", Class::Editor), ("title", Class::Editor),
    ("gain-", Class::Editor), ("gain+", Class::Editor), ("gain", Class::Editor), ("fade-in", Class::Editor), ("fade-out", Class::Editor),
    ("track-gain", Class::Editor), ("opacity-", Class::Editor), ("opacity+", Class::Editor), ("bright-", Class::Editor),
    ("bright+", Class::Editor), ("contrast-", Class::Editor), ("contrast+", Class::Editor), ("sat-", Class::Editor),
    ("sat+", Class::Editor), ("normalize", Class::Platform(Plat::Measure)), ("freeze", Class::Editor), ("pan-", Class::Editor),
    ("pan", Class::Editor), ("pan+", Class::Editor), ("proxy", Class::Platform(Plat::Proxy)), ("marker-", Class::Editor),
    ("marker+", Class::Editor), ("cut-", Class::Editor), ("cut+", Class::Editor), ("insert-marked", Class::Editor),
    ("overwrite-marked", Class::Editor), ("track-gain-", Class::Editor), ("track-gain+", Class::Editor), ("unlink-all", Class::Editor),
    ("link-av", Class::Editor), ("freeze-all", Class::Editor), ("xfade-curve", Class::Editor), ("proxy-off", Class::Platform(Plat::Proxy)),
    ("proxy-all", Class::Platform(Plat::Proxy)), ("scale-", Class::Editor), ("scale+", Class::Editor),
    ("roll-tool", Class::Core(Own::RollTool)), ("unmark all", Class::Editor), ("alone", Class::Editor), ("insert-all", Class::Editor),
    ("insert-marked-all", Class::Editor), ("target", Class::Editor), ("marker colour", Class::Editor), ("marker range", Class::Editor),
    ("ripple-all", Class::Core(Own::RippleAll)), ("rspeed", Class::Editor), ("headers", Class::Core(Own::Headers)),
    ("marker marks", Class::Editor), ("pip left", Class::Editor), ("export marker", Class::Platform(Plat::Export)),
    ("export markers", Class::Platform(Plat::Export)), ("pip right", Class::Editor), ("pip up", Class::Editor), ("pip down", Class::Editor),
    ("source", Class::Editor), ("src-prev", Class::Editor), ("src-next", Class::Editor), ("src-in", Class::Editor),
    ("src-out", Class::Editor), ("unload", Class::Editor), ("pan-key", Class::Editor), ("pan-unkey", Class::Editor), ("env", Class::Editor),
    ("env-", Class::Editor), ("env+", Class::Editor), ("env-del", Class::Editor), ("pip key", Class::Editor), ("pip unkey", Class::Editor),
    ("title-size-", Class::Editor), ("title-size+", Class::Editor), ("title-align", Class::Editor), ("title-ink", Class::Editor),
    ("goto", Class::Core(Own::Pick)), ("reverse", Class::Editor), ("dur-", Class::Editor), ("dur+", Class::Editor), ("env-curve", Class::Editor),
    ("opacity-key", Class::Editor), ("opacity-unkey", Class::Editor), ("seqrate", Class::Platform(Plat::SeqRate)),
    ("export-up", Class::Platform(Plat::Export)), ("export-down", Class::Platform(Plat::Export)), ("seq", Class::Platform(Plat::Sequence)),
    ("seq-holes", Class::Platform(Plat::Sequence)), ("export-drop", Class::Platform(Plat::Export)),
    ("seq-retry", Class::Platform(Plat::Sequence)), ("seq-relink", Class::Platform(Plat::Sequence)),
    ("export-again", Class::Platform(Plat::Export)), ("export-presets", Class::Platform(Plat::Export)), ("clip-off", Class::Editor),
    ("swap-prev", Class::Editor), ("swap-next", Class::Editor), ("split-all", Class::Editor), ("split-sel", Class::Editor),
    ("match", Class::Editor), ("track-lock", Class::Editor), ("label", Class::Editor), ("opacity-ease", Class::Editor),
    ("dup", Class::Editor), ("dup-ripple", Class::Editor), ("select-fwd", Class::Editor), ("select-back", Class::Editor),
    ("select-track", Class::Editor), ("match-back", Class::Editor), ("bin-sort", Class::Platform(Plat::Bin)),
    ("bin-filter", Class::Platform(Plat::Bin)), ("find-prev", Class::Core(Own::Find)), ("find-next", Class::Core(Own::Find)),
    ("split-marks", Class::Editor), ("select-invert", Class::Editor), ("select-under", Class::Editor), ("select-same", Class::Editor),
    ("stats", Class::Core(Own::Note)), ("fade-both", Class::Editor), ("transition-all", Class::Editor), ("transition-none", Class::Editor),
    ("loop", Class::Platform(Plat::Loop)), ("snapshots", Class::Editor), ("trim-marks", Class::Editor), ("select-marks", Class::Editor),
    ("reverse-order", Class::Editor), ("lift-marks", Class::Editor), ("extract-marks", Class::Editor), ("heal", Class::Editor),
    ("replace", Class::Editor), ("snapshot", Class::Editor), ("snapshot-restore", Class::Editor), ("mark-selection", Class::Editor),
    ("mark-clip", Class::Editor), ("crop-marks", Class::Editor), ("play-around", Class::Platform(Plat::Loop)), ("through", Class::Editor),
    ("goto-sel", Class::Editor), ("move-here", Class::Editor), ("rows-", Class::Core(Own::Rows)), ("rows+", Class::Core(Own::Rows)),
    ("rows0", Class::Core(Own::Rows)), ("transition-prev", Class::Editor), ("transition-next", Class::Editor),
    ("through-marks", Class::Platform(Plat::Loop)), ("match-attrs", Class::Editor), ("duration-", Class::Editor),
    ("duration+", Class::Editor), ("align-start", Class::Editor), ("align-end", Class::Editor), ("goto-edit", Class::Editor),
    ("play-marks", Class::Platform(Plat::Loop)), ("gap-prev", Class::Editor), ("gap-next", Class::Editor), ("gap-select", Class::Editor),
    ("gap-close", Class::Editor), ("reset-attrs", Class::Editor), ("used", Class::Core(Own::Note)), ("transitions", Class::Core(Own::Note)),
    ("in-", Class::Editor), ("in+", Class::Editor), ("out-", Class::Editor), ("out+", Class::Editor), ("marks-here", Class::Editor),
    ("clips-up", Class::Editor), ("clips-down", Class::Editor), ("copy-here", Class::Editor), ("goto-redo", Class::Editor),
    ("clip-center", Class::Editor), ("undo-all", Class::Editor), ("redo-all", Class::Editor), ("align-here", Class::Editor),
    ("loop-marks", Class::Platform(Plat::Loop)), ("unused", Class::Core(Own::Note)), ("in--", Class::Editor), ("in++", Class::Editor),
    ("out--", Class::Editor), ("out++", Class::Editor), ("gap-close-all", Class::Editor), ("transition-first", Class::Editor),
    ("transition-last", Class::Editor), ("track-dup", Class::Editor), ("track-clear", Class::Editor),
    ("goto-saved", Class::Platform(Plat::Document)), ("markers", Class::Core(Own::Note)), ("align-end-here", Class::Editor),
    ("marks-all", Class::Editor), ("undo-saved", Class::Platform(Plat::Document)), ("marker-left", Class::Editor),
    ("marker-right", Class::Editor), ("mark-track", Class::Editor), ("select-linked", Class::Editor), ("purge-unused", Class::Editor),
    ("gap-close-tracks", Class::Editor), ("marker-first", Class::Editor), ("marker-last", Class::Editor),
    ("changed", Class::Platform(Plat::Document)), ("fill-gap", Class::Editor), ("track-clear-after", Class::Editor),
    ("track-clear-before", Class::Editor), ("rows-up", Class::Core(Own::Rows)), ("rows-down", Class::Core(Own::Rows)), ("attrs-copy", Class::Editor),
    ("attrs-paste", Class::Editor), ("gap-close-sync", Class::Editor), ("mark-markers", Class::Editor), ("fill-gap-before", Class::Editor),
    ("track-clear-marks", Class::Editor), ("used-prev", Class::Core(Own::Pick)), ("used-next", Class::Core(Own::Pick)), ("butt", Class::Editor),
    ("clip-center-marks", Class::Editor), ("goto-in", Class::Editor), ("goto-out", Class::Editor),
    ("redo-saved", Class::Platform(Plat::Document)), ("marker-clips", Class::Editor), ("attrs", Class::Editor),
    ("track-cut-marks", Class::Editor), ("gaps", Class::Core(Own::Note)), ("selection", Class::Core(Own::Note)), ("marker-selection", Class::Editor),
    ("fill-gaps", Class::Editor), ("clip-info", Class::Core(Own::Note)), ("track-info", Class::Core(Own::Note)), ("marks-info", Class::Core(Own::Note)),
    ("undo-info", Class::Core(Own::Note)), ("transition-info", Class::Core(Own::Note)), ("marker-info", Class::Core(Own::Note)),
    ("playhead-info", Class::Core(Own::Note)), ("sources-info", Class::Core(Own::Note)), ("fill-gaps-before", Class::Editor),
    ("key-for", Class::Core(Own::Note)), ("view-info", Class::Core(Own::Note)), ("doc-info", Class::Core(Own::Note)), ("marker-at-marks", Class::Editor),
    ("marker-clear-marks", Class::Editor), ("select-at-markers", Class::Core(Own::Pick)), ("select-here", Class::Editor),
    ("marker-list", Class::Core(Own::Note)), ("words", Class::Core(Own::Note)), ("marker-every", Class::Editor), ("select-view", Class::Core(Own::Pick)),
    ("marker-keep-marks", Class::Editor), ("transition-list", Class::Core(Own::Note)), ("gap-longest", Class::Core(Own::Pick)),
    ("marker-snap", Class::Editor), ("select-same-attrs", Class::Editor), ("track-list", Class::Core(Own::Note)),
    ("selection-list", Class::Core(Own::Note)), ("source-list", Class::Core(Own::Note)), ("view-selection", Class::Core(Own::Pick)),
    ("clip-list", Class::Core(Own::Note)), ("marker-renumber", Class::Editor), ("gap-shortest", Class::Core(Own::Pick)),
    ("transition-pick", Class::Core(Own::Pick)), ("key-of", Class::Core(Own::Note)), ("playhead-snap", Class::Editor),
    ("clipboard-info", Class::Core(Own::Note)), ("deselect-track", Class::Core(Own::Pick)), ("clip-pick", Class::Core(Own::Pick)),
    ("source-select", Class::Core(Own::Pick)), ("marker-trim-marks", Class::Editor), ("marker-pick", Class::Core(Own::Pick)),
    ("select-video", Class::Editor), ("select-audio", Class::Editor), ("duration-ripple", Class::Editor),
    ("duration+ripple", Class::Editor), ("pitch", Class::Editor), ("close-gaps keep", Class::Editor),
    ("open-recent", Class::Platform(Plat::Open)), ("retitle-edit", Class::Core(Own::EntryEdit)), ("relink-edit", Class::Platform(Plat::Open)),
    ("swap-prev-sync", Class::Editor), ("swap-next-sync", Class::Editor), ("title-ink-edit", Class::Core(Own::EntryEdit)),
    ("title-size-edit", Class::Core(Own::EntryEdit)), ("seq-edit", Class::Platform(Plat::Sequence)), ("grade-slider", Class::Core(Own::GradeSlider)),
    ("help", Class::Core(Own::Help)),
    // the keys ROWS words not in VERBS, in ROWS order
    ("shuttle-", Class::Platform(Plat::Shuttle("shuttle-"))), ("stop", Class::Platform(Plat::Stop)),
    ("shuttle+", Class::Platform(Plat::Shuttle("shuttle+"))), ("mark-in", Class::Editor), ("mark-out", Class::Editor),
    ("home", Class::Editor), ("end", Class::Editor), ("cancel", Class::Platform(Plat::Cancel)), ("prev 10", Class::Editor),
    ("next 10", Class::Editor), ("nudge-", Class::Editor), ("nudge+", Class::Editor), ("nudge-10", Class::Editor),
    ("nudge+10", Class::Editor), ("mark in", Class::Editor), ("mark out", Class::Editor), ("mark clear", Class::Editor),
    ("slip-10", Class::Editor), ("slip+10", Class::Editor), ("slide-10", Class::Editor), ("slide+10", Class::Editor),
    ("roll-10", Class::Editor), ("roll+10", Class::Editor), ("crop-l+", Class::Editor), ("crop-l-", Class::Editor),
    ("crop-t+", Class::Editor), ("crop-t-", Class::Editor), ("crop-r+", Class::Editor), ("crop-r-", Class::Editor),
    ("crop-b+", Class::Editor), ("crop-b-", Class::Editor), ("enter goto", Class::Core(Own::Entry)), ("enter", Class::Core(Own::Entry)),
    ("point prev", Class::Editor), ("point next", Class::Editor), ("top", Class::Editor), ("tail", Class::Editor),
    ("top-ripple", Class::Editor), ("tail-ripple", Class::Editor), ("extend-in", Class::Editor), ("extend-out", Class::Editor),
    ("extend-in-ripple", Class::Editor), ("extend-out-ripple", Class::Editor), ("swap-prev sync", Class::Editor),
    ("swap-next sync", Class::Editor), ("zoom0", Class::Editor), ("close-gaps sync", Class::Editor),
    // the argument heads (ENTRY_ARGS / ENTRY_USAGE / editor::usage_of) not above
    ("rtrim", Class::Editor), ("slip", Class::Editor), ("slide", Class::Editor), ("nudge", Class::Editor), ("clips-to", Class::Editor),
    // the host face's words in none of the lists above (the content census of its word literals, SR1345 evidence)
    ("title-style", Class::Editor), ("snapshot-drop", Class::Editor), ("select-label", Class::Editor), ("select-short", Class::Editor),
    ("select-gaps-short", Class::Editor), ("reel-length", Class::Platform(Plat::Open)), ("find-clip", Class::Core(Own::Find)),
    ("export-preset", Class::Platform(Plat::Export)), ("relink", Class::Platform(Plat::Open)), ("keys-save", Class::Platform(Plat::Open)),
    ("keys-save!", Class::Platform(Plat::Open)), ("keys-load", Class::Platform(Plat::Open)),
];

/// The row answering `word`: the exact word, else its first token, else the row whose word less a trailing `-` / `+` is
/// that token (the editor's ONE word-table lookup); `None`: not a face word.
pub fn class_of(word: &str) -> Option<(&'static str, Class)> {
    crate::editor::lookup(WORDS, word)
}

/// The face's states a word may act on ([`word_road`]): the editor, the face core, the help and its table (with the face's
/// key table), the entry line, the note storage, the face's layout and its platform and usage facts.
pub struct Faced<'a> {
    pub ed: &'a mut EditorState,
    pub st: &'a mut State,
    pub help: &'a mut HelpState,
    pub table: &'a HelpTable,
    pub entry: &'a mut EntryState,
    pub notes: &'a mut NoteState,
    /// STRIAHOSTROADS N (SR1353): the face's laid-out tracks (its width is what the fit words fill; the hover, view and row
    /// words read the rest).
    pub layout: crate::view::Layout,
    /// The face's platform facts a line needs (the document's path and saved state, the row's fitting): `&NoFacts` for none.
    pub facts: &'a dyn super::NoteFacts,
    /// The face's usage facts (its exporter's words): `&NoVocab` for none.
    pub vocab: &'a dyn super::EntryFacts,
    /// STRIAHOSTROADS P (SR1355): the word road's own memory (the last find text).
    pub words: &'a mut WordState,
}

/// What [`word_road`] answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worded {
    /// An editor word: the face runs `EditorState::verb` on its editor road (nosel inside), its notes and `perform::verb`.
    Editor,
    /// Performed here on the face's states (a [`Class::Core`] word): the face does what the plan says (it never saves).
    Done(Plan),
    /// A platform word: the face performs this piece, or says it has none ([`not_here_note`]).
    Platform(Plat),
    /// Not a face word (no row, or a Core word in a form its arm does not take): `face::not_a_word_note`.
    NotAWord,
}

/// What a performed Core word asks of the face: repaint; never a save, a seek or a sound.
const DONE: Worded = Worded::Done(Plan { repaint: true, save: false, seek: None, sound: None });

/// THE face word road: `w` (an accepted line, a key's or a button's word) classed by [`WORDS`]; a [`Class::Core`] word is
/// performed on `f`'s states, writing the note storage exactly as the host face's arm did (each arm says how).
pub fn word_road(w: &str, f: Faced) -> Worded {
    let Some((row, class)) = class_of(w) else { return Worded::NotAWord };
    match class {
        Class::Editor => Worded::Editor,
        Class::Platform(Plat::Play | Plat::Shuttle(_) | Plat::Stop | Plat::Cancel) if row != w.trim() => Worded::NotAWord, // the transport words take no argument and no family form (`shuttle` alone is no word)
        Class::Platform(p) => Worded::Platform(p),
        Class::Core(own) => perform(own, row, w, f),
    }
}

/// A Core word, performed (each arm the host face's former arm, moved whole).
fn perform(own: Own, row: &str, w: &str, mut f: Faced) -> Worded {
    match own {
        Own::Help => match super::help_search(f.help, f.table, w) {
            None if w == "help" => {
                f.help.toggle(); // NLE5DKEYSHELP (SR744): the bare word; STRIAFACEHELP (SR1316): the core's HelpState
                DONE
            }
            None => Worded::NotAWord,
            Some(Searched::Toggle) => {
                f.help.toggle();
                DONE
            }
            Some(Searched::Refused(note)) => {
                f.notes.error = Some(note);
                DONE
            }
            Some(Searched::Shown) => DONE,
        },
        Own::RollTool if w == "roll-tool" => {
            f.st.roll_tool = !f.st.roll_tool; // STRIAROLLMORE (SR954): the trim handles roll; a live drag is dropped
            f.st.drag = None;
            DONE
        }
        Own::Snap if w == "snap" => {
            f.st.snap_off = !f.st.snap_off; // STRIASNAPTOGGLE (SR892); STRIASNAPNEXT (SR990): the success line is a note
            f.notes.set(Some(format!("snap: {}", if f.st.snap_off { "off" } else { "on" })));
            DONE
        }
        Own::Fit if w == "zoom-fit" || w == "zoom-sel" => {
            let _ = fit(w == "zoom-sel", f.st, f.ed, f.notes, f.layout.w);
            DONE
        }
        Own::Entry => match f.entry.open(w) {
            Some(_) => DONE, // STRIAFACEENTRY (SR1317): `enter` empty, `enter <text>` seeded (`face::entry_text`)
            None => Worded::NotAWord,
        },
        Own::History => match super::history_word(w) {
            Some(Ok(n)) => {
                f.notes.error = None; // STRIAFACEHISTORY (SR1318): the host's note writer for the line (error cleared, then the note)
                f.notes.set(Some(super::history_note(f.ed, n)));
                DONE
            }
            Some(Err(refusal)) => {
                f.notes.error = Some(refusal);
                DONE
            }
            None => Worded::NotAWord,
        },
        Own::Headers if w == "headers" => {
            f.st.headers = !f.st.headers; // STRIATRACKSTHREE (SR9038)
            DONE
        }
        Own::RippleAll if w == "ripple-all" => {
            f.st.ripple_all = !f.st.ripple_all; // STRIARIPPLETHREE (SR9034)
            DONE
        }
        Own::Rows => match crate::view::row_step(f.st.row_step, w) {
            Some(s) => {
                f.st.row_step = s; // STRIATRACKHEIGHT (SR9290): view state, no undo step
                DONE
            }
            None => match crate::view::row0_step(&f.layout, w) { // STRIAROWSKEYS (SR9399) / STRIAHOSTROADS P (SR1355): `rows-up` / `rows-down` scroll the shown rows
                Some(Ok(r)) => {
                    f.st.row0 = r;
                    DONE
                }
                Some(Err(e)) => {
                    f.notes.error = Some(format!("{w}: {e}"));
                    DONE
                }
                None => Worded::NotAWord,
            },
        },
        Own::Pick | Own::Tc | Own::Find | Own::GradeSlider if row != "used-prev" && row != "used-next" && row != "gap-longest" && row != "gap-shortest" => {
            let at = f.ed.playhead;
            match super::picks::perform(row, w, &mut f) {
                Some(()) => Worded::Done(Plan { repaint: true, save: false, seek: (f.ed.playhead != at).then_some(f.ed.playhead), sound: None }),
                None => Worded::NotAWord,
            }
        }
        Own::Note | Own::Pick | Own::Tc | Own::Find | Own::GradeSlider => {
            let at = f.ed.playhead;
            match super::says::said(row, w, &mut f) {
                Some(line) => {
                    line.write(f.notes);
                    Worded::Done(Plan { repaint: true, save: false, seek: (f.ed.playhead != at).then_some(f.ed.playhead), sound: None })
                }
                None => Worded::NotAWord,
            }
        }
        Own::Marks | Own::EntryEdit => {
            let armed = f.ed.arm_word(w); // the word names its undo step, as the host face's `Face::verb` armed it around its arm
            let n = f.ed.commits();
            let done = if own == Own::Marks { super::edits::marks(w, &mut f) } else { super::edits::entry_edit(w, &mut f) };
            let changed = f.ed.commits() != n;
            f.ed.disarm_word(armed);
            match done {
                Some(()) => Worded::Done(Plan { repaint: true, save: changed, seek: None, sound: None }),
                None => Worded::NotAWord,
            }
        }
        Own::RollTool | Own::Snap | Own::Fit | Own::Headers | Own::RippleAll => Worded::NotAWord, // a form the arm does not take
    }
}

/// STRIAZOOMFITKEYS (SR907) / STRIAZOOMFITTHREE (SR9040): fit the timeline (`sel`: the selection) into `width` px; the
/// anchored view and the fit memory `(sel, scale, view)` on success, `<word>: <why>` on the error line on refusal.
fn fit(sel: bool, st: &mut State, ed: &mut EditorState, notes: &mut NoteState, width: u32) -> Result<i64, EditError> {
    match ed.fit(width, sel) {
        Ok(t0) => {
            st.view = Some((t0, ed.playhead));
            st.fit = Some((sel, ed.scale(), st.view));
            Ok(t0)
        }
        Err(e) => {
            notes.error = Some(format!("{}: {e}", if sel { "zoom-sel" } else { "zoom-fit" }));
            Err(e)
        }
    }
}

/// After the face's tracks width changed to `width`: while the last view word was a fit whose zoom and view still hold, fit
/// again (the same word, its note on refusal); `None` when no fit is remembered or the view moved since (the memory goes
/// either way, as the host's `refit_on_resize` and the kernel's `edit_refit` did).
pub fn refit(st: &mut State, ed: &mut EditorState, notes: &mut NoteState, width: u32) -> Option<Result<i64, EditError>> {
    let (sel, scale, view) = st.fit.take()?;
    if scale != ed.scale() || view != st.view {
        return None;
    }
    Some(fit(sel, st, ed, notes, width))
}

/// What Escape / `cancel` ended of the face core's live things ([`cancel_live`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cancelled {
    /// Something core-live ended: a bin carry, the find text, the live drag or a held header.
    pub ended: bool,
    /// The drag or the held header ended: the face's platform jobs are NOT asked (the host's `||` order).
    pub chain: bool,
    /// The dropped header had a live note: the face clears its note line (the host's `drop_track_grab` adapter).
    pub noted: bool,
}

/// STRIACANCELDECLINES (LEDGER SR1352): THE answer to "is there anything to cancel", from the face core's own states, ending
/// each live thing in the host face's order (its `transport(Cancel)` at 672feab4d): the bin carry (back to the reel's kept
/// marks) | the find text (`find`: the face's stored find-clip text, `None` on a face that keeps none) | (the live drag ||
/// a held header). The help and the entry line are ended by their own roads before the cancel road; the face's PLATFORM jobs
/// (the host's export, loudness, proxy and normalize) are the face's to stop, and only when `chain` is false. `l` is read
/// only for a held header, which is reached only when no drag was live and no bin carry ended, so nothing before it has
/// moved the layout. A face DECLINES the key when nothing ended (no core thing, no job): its key road answers false.
pub fn cancel_live(st: &mut State, ed: &mut EditorState, l: &crate::view::Layout, find: Option<&mut Option<String>>) -> Cancelled {
    let carry = super::bin_carry_cancel(st, ed); // STRIABINDRAGCANCELMARKS (SR10039): a live bin carry's monitor back first
    let found = find.is_some_and(|f| f.take().is_some()); // STRIAFINDNEXT (SR9225): Escape always clears the stored find text
    let mut noted = false;
    let chain = st.drag.take().is_some() || { // NLEFACEEXPORT (SR694): a live drag first
        let d = super::drop_track_grab(st, ed, l); // STRIATRACKORDERDRAGESC (SR10005): a held header next
        noted = d.noted;
        d.held
    };
    Cancelled { ended: carry | found | chain, chain, noted }
}

/// The note a face shows for a [`Class::Platform`] word whose piece it lacks (since STRIAHOSTROADS P, SR1355, the only
/// words a face can lack: every other word is the core's or the editor's).
pub fn not_here_note(w: &str) -> String {
    format!("{}: not on this face yet", w.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::face::{dispatch, entry_text, slipslide_word, swap_sync_key, toptail_key, Event, Input, Road, Route, Surfaces, KEYS, VERBS};
    use crate::{Clip, Kind, Timeline};
    use alloc::vec::Vec;

    /// The words that take arguments and appear in neither VERBS nor ROWS' words: ENTRY_ARGS' and ENTRY_USAGE's rows and
    /// `editor::usage_of`'s (host nle_face.rs at 6c5b1b124; the vocabulary moves into the core with SR1346).
    const ARG_HEADS: [&str; 21] = ["size", "kind", "ease", "mark", "rtrim", "slip", "slide", "nudge", "goto", "export", "tc", "in", "out", "mute", "solo", "track-", "track-gain", "track-gain-", "track-gain+", "track-lock", "clips-to"];

    /// The host face's words in none of the lists above, found by the content census of its word literals (nle_face.rs at
    /// 6c5b1b124: `v == "w"`, match arms, `strip_prefix`, `matches!(word, ..)`; evidence verb-unnamed-census.txt).
    const HOST_WORDS: [&str; 12] = ["title-style", "snapshot-drop", "select-label", "select-short", "select-gaps-short", "reel-length", "find-clip", "export-preset", "relink", "keys-save", "keys-save!", "keys-load"];

    fn population() -> Vec<&'static str> {
        let mut p: Vec<&'static str> = VERBS.to_vec();
        for w in crate::keys::ROWS.iter().map(|r| r.verb).chain(ARG_HEADS).chain(HOST_WORDS) {
            if !p.contains(&w) {
                p.push(w);
            }
        }
        p
    }

    /// The probe's fixture: two tracks of the host's synth cut list, the playhead inside the first clip.
    fn fixture() -> EditorState {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        let mut st = EditorState::new(tl);
        st.seek(5);
        st
    }

    /// Whether `EditorState::verb` answers `w` in any of the probe's four forms.
    fn dispatch_answers(w: &str) -> bool {
        let sel = || {
            let mut s = fixture();
            let _ = s.select(0, 0);
            s
        };
        fixture().verb(w).is_some() || sel().verb(w).is_some() || sel().verb(&format!("{w} 1")).is_some() || sel().verb(&format!("{w} in 1")).is_some()
    }

    /// Every word of the population has EXACTLY one row; no row twice; every row's word is of the population.
    #[test]
    fn words_table_covers_the_population() {
        let p = population();
        assert_eq!(p.len(), 406, "VERBS 342 + ROWS-only 47 + argument heads 5 + the host's census words 12 at 6c5b1b124");
        for w in &p {
            assert_eq!(WORDS.iter().filter(|r| r.0 == *w).count(), 1, "{w}: one row");
        }
        for (i, r) in WORDS.iter().enumerate() {
            assert!(p.contains(&r.0), "{}: a row with no word of the population", r.0);
            assert!(!WORDS[..i].iter().any(|q| q.0 == r.0), "{}: two rows", r.0);
        }
        assert_eq!(WORDS.len(), p.len());
        let n = |f: fn(&Class) -> bool| WORDS.iter().filter(|r| f(&r.1)).count();
        assert_eq!((n(|c| *c == Class::Editor), n(|c| matches!(c, Class::Core(_))), n(|c| matches!(c, Class::Platform(_)))), (289, 65, 52)); // STRIAHOSTROADS N (SR1353): 31 HostRoad rows -> Core (Note 27, Pick 4), `info` -> Platform(InfoLine); E (SR1354): 12 -> Editor, 5 -> Core (Marks 2, EntryEdit 3); P (SR1355): 16 -> Core (Pick 9, Tc, Find 3, GradeSlider, Rows 2), `reel-length` -> Platform(Open): HostRoad gone
    }

    /// An Editor row is answered by `EditorState::verb` in one of the four forms; no other row in any (one meaning a word).
    #[test]
    fn words_editor_rows_are_the_dispatch() {
        for (w, c) in WORDS {
            assert_eq!(dispatch_answers(w), *c == Class::Editor, "{w}: {c:?}");
        }
    }

    /// `route` before SR1345 (face.rs at 6c5b1b124), transcribed: the table's projection must answer every word the same.
    fn route_reference(act: &'static str, help_shown: bool) -> Option<Route> {
        if help_shown {
            return Some(Route::Dismiss);
        }
        if act == "help" {
            return Some(Route::Verb(act));
        }
        if let Some(t) = entry_text(act) {
            return Some(Route::Entry(t));
        }
        if VERBS.contains(&act) || slipslide_word(act).is_some() || act.starts_with("crop-") || matches!(act, "pip key" | "pip unkey" | "close-gaps sync") || toptail_key(act) || swap_sync_key(act) {
            return Some(Route::Verb(act));
        }
        Some(match act {
            "shuttle+" | "shuttle-" => Route::Shuttle(act),
            "stop" => Route::Stop,
            "mark-in" | "mark-out" | "home" | "end" | "nudge-" | "nudge+" | "prev 10" | "next 10" | "mark in" | "mark out" | "mark clear" | "point prev" | "point next" | "zoom0" => Route::Editor(act),
            "cancel" => Route::Cancel,
            _ => return None,
        })
    }

    /// The key road is the table entered at a key's word: every ROWS word (and every KEYS action) routes as before, both
    /// help states.
    #[test]
    fn words_route_is_the_table() {
        for act in crate::keys::ROWS.iter().map(|r| r.verb).chain(KEYS.iter().map(|k| k.1)) {
            for shown in [false, true] {
                assert_eq!(crate::face::route(act, shown), route_reference(act, shown), "{act} shown={shown}");
            }
        }
    }

    struct Face {
        ed: EditorState,
        st: State,
        help: HelpState,
        table: HelpTable,
        entry: EntryState,
        notes: NoteState,
        words: WordState,
    }

    impl Face {
        fn new() -> Face {
            let mut ed = fixture();
            let _ = ed.select(0, 1);
            let _ = ed.verb("split");
            let _ = ed.verb("undo");
            let _ = ed.select(0, 0);
            Face { ed, st: State::default(), help: HelpState::default(), table: HelpTable::host(KEYS), entry: EntryState::default(), notes: NoteState::default(), words: WordState::default() }
        }
        fn word(&mut self, w: &str) -> Worded {
            let layout = crate::view::Layout::of(320, 160, &self.ed);
            word_road(w, Faced { ed: &mut self.ed, st: &mut self.st, help: &mut self.help, table: &self.table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &crate::face::NoFacts, vocab: &crate::face::NoVocab, words: &mut self.words })
        }
    }

    /// Every at-press Core word (SR1345, the seat's condition 3; `Own::at_press`, SR1353): performed, it never saves or seeks, and the editor's state is
    /// byte-equal after it but the fit words' zoom (view state): the timeline, the undo and redo stacks with their names,
    /// the selection and the set, the playhead. So a face may run it at the press.
    #[test]
    fn words_core_words_never_save_or_touch_the_document() {
        let forms = ["help", "help split", "help zzzz", "roll-tool", "snap", "zoom-fit", "zoom-sel", "enter", "enter goto", "history", "history 2", "history 0", "headers", "ripple-all", "rows+", "rows-", "rows0", "rows-up", "rows-down"]; // STRIAHOSTROADS P (SR1355): rows-up / rows-down joined Own::Rows (view state: the first shown row)
        for (w, c) in WORDS.iter().filter(|r| matches!(r.1, Class::Core(o) if o.at_press())) {
            assert!(forms.iter().any(|f| f.split_ascii_whitespace().next() == w.split_ascii_whitespace().next()), "{w}: {c:?} has a form here");
        }
        for w in forms {
            let mut f = Face::new();
            let before = f.ed.clone();
            let r = f.word(w);
            assert_eq!(r, DONE, "{w}");
            let Worded::Done(plan) = r else { unreachable!() };
            assert!(!plan.save && plan.seek.is_none() && plan.sound.is_none(), "{w}");
            let mut after = f.ed.clone();
            after.zoom = before.zoom;
            after.squeeze = before.squeeze;
            assert_eq!(after, before, "{w}: the editor's state is untouched");
        }
    }

    /// One KAT per Core arm: what each performs on the face's states and writes on its note storage.
    #[test]
    fn words_core_arms() {
        let mut f = Face::new();
        assert_eq!(f.word("help"), DONE);
        assert!(f.help.shown);
        assert_eq!(f.word("help"), DONE);
        assert!(!f.help.shown);
        assert_eq!(f.word("help split"), DONE);
        assert!(f.help.shown && f.help.query.as_deref() == Some("split"));
        assert_eq!(f.word("help zzzz"), DONE);
        assert!(f.notes.error.as_deref().is_some_and(|e| e.contains("zzzz")), "{:?}", f.notes.error);
        let mut probe = f.ed.clone();
        let l = crate::view::Layout::of(320, 160, &probe);
        f.st.drag = (0..160).find_map(|y| crate::view::Drag::begin(&mut probe.clone(), l, 20.0, y as f64)); // the first press in the band that begins a drag
        assert!(f.st.drag.is_some(), "the fixture's press begins a drag");
        assert_eq!(f.word("roll-tool"), DONE);
        assert!(f.st.roll_tool && f.st.drag.is_none(), "the tool on, the live drag dropped");
        assert_eq!(f.word("roll-tool x"), Worded::NotAWord);
        assert_eq!(f.word("snap"), DONE);
        assert!(f.st.snap_off);
        assert_eq!(f.notes.note.as_deref(), Some("snap: off"));
        assert_eq!(f.word("snap"), DONE);
        assert_eq!(f.notes.note.as_deref(), Some("snap: on"));
        assert_eq!(f.word("headers"), DONE);
        assert!(f.st.headers);
        assert_eq!(f.word("ripple-all"), DONE);
        assert!(f.st.ripple_all);
        let step = f.st.row_step;
        assert_eq!(f.word("rows+"), DONE);
        assert_eq!(f.st.row_step, step + 1);
        assert_eq!(f.word("rows0"), DONE);
        assert_eq!(f.st.row_step, step);
        assert_eq!(f.word("enter goto"), DONE);
        assert_eq!(f.entry.text.as_deref(), Some("goto "));
        f.notes.error = Some(String::from("x"));
        assert_eq!(f.word("history"), DONE);
        assert_eq!(f.notes.note, Some(crate::face::history_note(&f.ed, crate::editor::HISTORY_N)));
        assert_eq!(f.notes.error, None, "the history line clears the error (the host's `track_gain_note`)");
        assert_eq!(f.word("history 0"), DONE);
        assert_eq!(f.notes.error, crate::face::history_word("history 0").and_then(|r| r.err()));
    }

    /// The fit words: the anchored view and the memory on success; a refit at a new width while the memory holds; a moved
    /// view drops it; a refusal's text is the host's.
    #[test]
    fn words_fit_and_refit() {
        let mut f = Face::new();
        assert_eq!(f.word("zoom-fit"), DONE);
        let t0 = f.ed.fit(320, false).unwrap();
        assert_eq!(f.st.view, Some((t0, f.ed.playhead)));
        assert_eq!(f.st.fit, Some((false, f.ed.scale(), f.st.view)));
        let wide = f.ed.scale();
        assert!(refit(&mut f.st, &mut f.ed, &mut f.notes, 1280).is_some_and(|r| r.is_ok()));
        assert_ne!(f.ed.scale(), wide, "a wider face fits again");
        f.st.view = Some((0, 0));
        assert_eq!(refit(&mut f.st, &mut f.ed, &mut f.notes, 640), None, "the view moved: no refit");
        assert_eq!(f.st.fit, None, "and the memory is gone");
        let mut g = Face::new();
        g.ed.deselect();
        assert_eq!(g.word("zoom-sel"), DONE);
        assert_eq!(g.notes.error, Some(format!("zoom-sel: {}", EditError::NoClip)));
        assert_eq!(g.st.fit, None);
    }

    /// One word of each class through THE input order (`face::dispatch` with `Input::Word`, the band answering through
    /// `word_road`), and the Platform note.
    #[test]
    fn words_through_dispatch() {
        let mut f = Face::new();
        let mut got = None;
        for (w, want) in [("split", Worded::Editor), ("snap", DONE), ("play", Worded::Platform(Plat::Play)), ("tc", DONE), ("qz", Worded::NotAWord), ("stop", Worded::Platform(Plat::Stop)), ("shuttle", Worded::NotAWord), ("stop now", Worded::NotAWord)] {
            let ev = Event { input: Some(Input::Word(w)), from: Surfaces::default() };
            let taken = dispatch(&ev, |road| match road {
                Road::Band => {
                    got = Some(f.word(w));
                    Some(true)
                }
                _ => None,
            });
            assert!(taken, "{w}");
            assert_eq!(got.take(), Some(want), "{w}");
        }
        assert_eq!(not_here_note(" tc "), "tc: not on this face yet");
        assert_eq!(class_of("goto 00:00:01:00").map(|r| r.0), Some("goto"), "an argument word takes its head's row");
        assert_eq!(class_of("gain 3").map(|r| r.0), Some("gain"));
        assert_eq!(class_of("shuttle+").map(|r| r.1), Some(Class::Platform(Plat::Shuttle("shuttle+"))));
    }
}
