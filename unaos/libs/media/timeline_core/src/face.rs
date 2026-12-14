// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's core (FACECORE, ONE-STRIA-PLAN step 4; 4a STRIAFACECORE, LEDGER SR1304): the key road.
//!
//! CHARTER: Stria — shared-core. The face behaviour both Stria faces run (BP-shape-2, BP-handlers-4, BP-handlers-14): the
//! host face (`stria::nle_face`, its `Face::key` an adapter over this module) and the on-UnaOS face (the kernel Player's
//! EDL mode today, STRIA.ELF later). It reads [`crate::keys`] and [`crate::editor`]; nothing there reads it.
//!
//! * INPUT: [`Input`], what a face receives. 4a carries [`Input::Key`]: a key as it was delivered, [`KeyIn::Host`] (a host
//!   spelling, which names its own modifiers) or [`KeyIn::Ring`] (a UnaOS input ring byte: [`Mods::Unknown`], the ring
//!   has no modifier field yet, plan A1). The later roads join with the step that dispatches them: the pointer press /
//!   drag / release and the wheel (4b, press and drag order), the entry line's text (4c), the clock tick (4d, shuttle).
//! * THE DISPATCH: [`word`] (a key -> the word it fires: the face's overlay [`Keymap`], then its key table) and [`route`]
//!   (a word -> the road that answers it, [`Route`]): the editor's ONE verb dispatch (`EditorState::verb`, [`Route::Editor`])
//!   or the face's own roads ([`Route::Verb`] its word road, the help, the entry line, the transport, cancel).
//! * EFFECT: [`Effect`], what the face asks the outside to do, as plain data the core never performs ([`Route::effects`]).
//!   4a's one variant is [`Effect::Sound`]. The later steps add theirs with their callers (measured in SR1304's M1):
//!   4d the played tick's render and the clock tick, 4e the loudness / normalize measure, the word roads the save, the
//!   export, the open and the bus post. The host trait (the few synchronous asks) lands with its first method and
//!   caller in 4d (`now_ms`); the 4a road asks nothing synchronously.
//! * Moved whole from `stria::nle_face` (re-exported there under the same names): [`VERBS`], [`KEYS`], the key overlay
//!   ([`Keymap`], [`parse_keymap`], [`KeymapError`], [`KEYMAP_UNBIND`]), the help rows ([`help_rows`], [`help_rows_with`])
//!   and the key-word predicates ([`slipslide_word`], [`toptail_key`], [`swap_sync_key`], [`entry_text`]).
//! * 4b-i (STRIAFACEPRESS, LEDGER SR1306): the pointer PRESS and CLICK order. [`Input::Press`] / [`Input::Click`] enter
//!   [`press`] / [`click`], which try the face's regions in the host face's order over the state they need, ONE
//!   [`State`]; every region test is an existing [`crate::view`] call (the drag model). The host answers what the core
//!   does not hold yet in [`At`]; what the outside must perform comes back as data ([`Pressed`], [`Clicked`],
//!   [`Effect::Scrub`]). The drag's move / release / the wheel are 4b-ii's, the preview-surface and bin pointer roads 4b-iii's.
//! * 4b-ii (STRIAFACEDRAG, LEDGER SR1308): the pointer DRAG road, the child module [`drag`]. [`Input::Move`] /
//!   [`Input::Release`] / [`Input::Scroll`] enter [`drag_move`] / [`release`] / [`scroll`] (and [`zoom_at`]) in the host
//!   face's order; [`State`] gains the wheel's travel, the anchored view, the first shown row, the row step, the drag note
//!   flag and the hover dwell count. The outcomes are data ([`Moved`], [`Released`]); the text, the sound and the meters
//!   stay the face's (4c, the engine, 4e).
//! * 4b-iii-a (STRIAFACEBIN, LEDGER SR1309): the INPUT ORDER, the child module [`route`]: the order in which a face offers
//!   one input to its pointer interceptors and then to the band roads, as data ([`ORDER`]) and one walk ([`dispatch`]) over
//!   an [`Event`] (the input and the [`Surfaces`] it came from; [`Input::Resize`] joins); the pointer leaving for another
//!   Surface ([`leave`]), the stale header hold a press drops ([`drop_stale_grab`]); and the source monitor's pointer roads,
//!   the child module [`source`] ([`source_ruler`], [`source_scrub`], [`source_drag`], [`Effect::SourceScrub`]). [`State`]
//!   gains the live source scrub and its snap. The bin's and the preview's interceptors are offered to the face in their
//!   rows until cuts 4b-iii-b / 4b-iii-c move them.
//! * 4b-iii-b (STRIAFACEBINB, LEDGER SR1310): the source BIN Surface's pointer roads, the child module [`bin`]: [`bin`]
//!   answers the order's `Bin` row (the thumb and row-range drag, the lay, the header sort, the wheel, the Shift load, the
//!   Ctrl / Cmd select, the carry onto the tracks); the host's file facts enter through [`BinFacts`]; [`State`] gains the bin's
//!   pointer state ([`BinState`]); [`Input::Release`] carries the release's modifiers.
//! * 4b-iii-c (STRIAFACEBINC, LEDGER SR1311): the PREVIEW picture's interceptors, the child module [`preview`]: the split
//!   preview's hover pointer ([`xform_split`]), the latched master meter's press ([`preview_meter`]), the crop and placement
//!   drags ([`crop`], [`xform`]), the history line's pick on either Surface ([`history`], [`preview_history`]), the hover
//!   lights ([`lit`]) and the cursor keyword ([`cursor`], [`cursor_changed`]); the picture's size is asked through ONE
//!   callback ([`PreviewAt::picture`]); [`State`] gains the two picture drags, the split preview's pointer and the cursor
//!   keyword last fired.
//! * 4c-i (STRIAFACEHELP, LEDGER SR1316): the keys HELP overlay, the child module [`help`]: its state ([`HelpState`], held
//!   beside [`State`]: shown and the search query), the pointer and the typing while it shows ([`help_input`]), the
//!   `help <q>` search and its no-match rule ([`help_search`]), the rows it shows ([`HelpState::rows`] over the ONE cached
//!   [`HelpTable`]); a key's dismiss stays [`route`]'s. The paint stays the face's.
//! * 4c-ii (STRIAFACEENTRY, LEDGER SR1317): the ENTRY LINE, the child module [`entry`]: its state ([`EntryState`], held
//!   beside [`State`]: the text, caret, fired lines, recall draft and Tab cycle), its keys ([`entry_input`]: caret, edit,
//!   recall, completion, accept as one word for the face's word road, cancel; a ring byte through the same arms) and its
//!   hint ([`entry_hint`]); the face's argument vocabulary enters through [`EntryFacts`]. The paint stays the face's.
//! * 4c-iii (STRIAFACEHISTORY, LEDGER SR1318): the HISTORY NOTE's life, beside [`preview`]'s pick: its text
//!   ([`history_note`], [`REDO_SEP`]), the `history [<n>]` words ([`history_word`]), the stack note ([`stack_note`]) and its
//!   clear-and-re-offer on a word, a key or select-all ([`history`]'s arms; [`Input::Word`] and [`Input::SelectAll`] join the
//!   input seam). The note's storage stays the face's one note (4c-v NOTES).
//! * 4c-iv (STRIAFACENOTES, LEDGER SR1319): the INFO lines, the child module [`info`] (the clip, track, transition, marks,
//!   marker, view, undo, sources and document lines and the `stats` / `info` words), and [`notes`]' one shape: a fn takes the
//!   word or outcome, the states and the face's platform facts ([`NoteFacts`], [`NoFacts`] the face with none) and answers.
//! * 4c-v-a (STRIAFACENOTES, LEDGER SR1320): the message row's STORAGE ([`NoteState`] beside [`State`]: one writer, one clear,
//!   one clear rule) and the release's `Commit` PERFORMED in the core ([`perform::commit`]: the ONE `Drag::finish` and its notes).
//! * 4c-v-b / 4c-vi (STRIAFACENOTES, LEDGER SR1321 / SR1322): the edit and word notes, the refusals and readings, the export
//!   lines and the usage helpers, all in [`notes`]; the host face keeps each word road's match, performer and platform facts.

use alloc::vec::Vec;
use alloc::{format, string::{String, ToString}};

use crate::editor::EditorState;
use crate::keys;
use crate::view::{self, Drag, DragKind, Grab, Hit, Layout};
use crate::{EditError, Kind};

/// The modifiers a key or a press arrived with: `Known` bits ([`keys::CTRL`], [`keys::ALT`], [`keys::SHIFT`],
/// [`keys::META`]) or `Unknown` (the UnaOS input ring carries no modifier field yet, plan A1: a ring byte says which key,
/// never which modifiers were held).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mods {
    Known(u8),
    Unknown,
}

impl Mods {
    /// Whether modifier `bit` was held. `Unknown` answers `false` for every bit, so a press from the UnaOS input ring takes
    /// every unmodified road and none of the modified ones (Shift's add-to-set and ripple trim, Alt's no-snap, Ctrl / Cmd's
    /// slip, the Shift-gated envelope / opacity / slider skips): a person on UnaOS loses every modified press road today,
    /// and that is the ring ABI's limit (no modifier field, ONE-STRIA-PLAN A1), never a modifier to guess here.
    pub fn held(self, bit: u8) -> bool {
        matches!(self, Mods::Known(b) if b & bit != 0)
    }
}

/// A key as a face received it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyIn<'a> {
    /// A host spelling (`"j"`, `"Ctrl+z"`, `"Delete"`, an AppKit private-use character); `text`: it came as text (a
    /// one-character key is read only from text, a named key only from a key event: GTK sends both for a printable key).
    Host { name: &'a str, text: bool },
    /// A UnaOS input ring byte ([`keys::ring_row`]).
    Ring(u8),
}

impl KeyIn<'_> {
    /// The modifiers this key says it carries: a host spelling's own bits ([`keys::parse_host`]; `Known(0)` for a
    /// spelling it does not parse); a ring byte's are [`Mods::Unknown`].
    pub fn mods(&self) -> Mods {
        match self {
            KeyIn::Host { name, .. } => Mods::Known(keys::parse_host(name).map_or(0, |(_, m)| m)),
            KeyIn::Ring(_) => Mods::Unknown,
        }
    }
}

/// What a face receives (the INPUT seam). 4a dispatches keys; see the module docs for the roads the later steps add.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input<'a> {
    Key(KeyIn<'a>),
    /// The pointer button went down at `(x, y)` (the face's pixels) with `mods` ([`press`]).
    Press { x: f64, y: f64, mods: Mods },
    /// A click at `(x, y)`: a surface that sends no button events, or a press released where it went down ([`click`]).
    Click { x: f64, y: f64 },
    /// The pointer moved to `(x, y)` ([`drag_move`]).
    Move { x: f64, y: f64 },
    /// The pointer button came up at `(x, y)` ([`release`]) with `mods` held (STRIAFACEBINB, LEDGER SR1310): the bin reads
    /// Shift (load the row into the source monitor) and Ctrl / Cmd (select the row's clips, [`bin`]). `Mods::Unknown` holds
    /// neither, so a person on UnaOS loses the bin release's load and select until the ring ABI carries modifier bits
    /// (ONE-STRIA-PLAN A1); every other release road reads no modifier.
    Release { x: f64, y: f64, mods: Mods },
    /// The wheel moved `dy` (the surface's units; [`WHEEL_STEP`] a notch, up negative; [`scroll`]).
    Scroll { dy: f64 },
    /// The surface was resized to `w` x `h` (the input order reads it: [`leave`] refuses it, [`Surfaces::takes`] lets the split
    /// preview's through).
    Resize { w: u32, h: u32 },
    /// A word for the face's word road, as one input (the host: a button's or a typed word's `Input` message to the face's
    /// Surface); no Surface. STRIAFACEHISTORY (LEDGER SR1318): the history note reads it ([`history`]: it clears the note).
    Word(&'a str),
    /// Select every clip (the host: the platform's select-all); no Surface. STRIAFACEHISTORY (SR1318): it clears the history note.
    SelectAll,
}

/// What a face asks the outside to do (the EFFECT seam): plain data, never performed inside the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The audio output follows the transport (the host face's `sync_audio`; the Player's mixer source on UnaOS).
    Sound,
    /// The frame at the playhead sounds once (a scrub step; the host's `scrub_burst(from)`): `from` is the playhead before
    /// the step, `i64::MIN` for a click (the host's `click_burst`).
    Scrub(i64),
    /// The source monitor's frame at its shown tick sounds once, over the reel (a source strip press or scrub step; the host's
    /// `source_scrub_burst(from)`): `from` is the shown tick before the step.
    SourceScrub(i64),
}

/// The road that answers a key's word ([`route`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// The help is shown: the key only dismisses it (not applied).
    Dismiss,
    /// The face's word road (`Face::verb`; `help` toggles the help through it).
    Verb(&'static str),
    /// Open the entry line holding this text ([`entry_text`]).
    Entry(String),
    /// A shuttle step (`shuttle+` / `shuttle-`: `editor::shuttle_rate`), playing.
    Shuttle(&'static str),
    /// Stop, back to 1x.
    Stop,
    /// The editor's ONE verb dispatch (`EditorState::verb`).
    Editor(&'static str),
    /// Cancel the live drag or the running job (the face's own order).
    Cancel,
}

impl Route {
    /// The effects this road asks for once applied: the transport roads move the audio output with them.
    pub fn effects(&self) -> &'static [Effect] {
        match self {
            Route::Shuttle(_) | Route::Stop => &[Effect::Sound],
            _ => &[],
        }
    }
}

/// The word `input` fires, or `None` for a key the face does not take. A host key: a one-character spelling only as
/// text, any other spelling only as a key event; then the overlay's entry for it (`None` when the overlay unbinds it),
/// else the first `table` row naming it. A ring byte: the ring door, [`keys::ring_row`]'s word unless that row is
/// [`keys::Faces::Host`] (the host face alone: its word needs a performer the UnaOS face lacks, [`keys::HOST_PERFORMERS`]).
/// A person's key map does NOT reach the ring (the overlay and `table` are keyed by host spellings): owed
/// FACECORE-RING-KEYMAP, before STRIA.ELF takes this face.
pub fn word<S: AsRef<str>>(input: &Input, overlay: &Keymap, table: &[(S, &'static str)]) -> Option<&'static str> {
    match *input {
        Input::Key(KeyIn::Host { name, text }) => {
            if (name.chars().count() == 1) != text {
                return None;
            }
            match overlay.lookup(name) {
                Some(a) => a,
                None => table.iter().find(|(k, _)| k.as_ref() == name).map(|&(_, a)| a),
            }
        }
        Input::Key(KeyIn::Ring(b)) => ring_word_row(b).map(|r| r.verb), // ONEKEYSKERNEL (SR10254): the ONE ring door skips the host-only rows (file tail)
        Input::Press { .. } | Input::Click { .. } | Input::Move { .. } | Input::Release { .. } | Input::Scroll { .. } | Input::Resize { .. } | Input::Word(_) | Input::SelectAll => None, // STRIAFACEHISTORY (SR1318): a word or select-all is no key
    }
}

/// The road that answers `act` (a word [`word`] gave), in the face's order: the help shown dismisses; else THE word table's
/// class ([`words::class_of`], STRIAWORDROAD SR1345: the key road is that table entered at a key's word): the entry line
/// opens; the transport's shuttle / stop and the cancel road; an editor word the face's word road does not wrap goes to the
/// editor's dispatch; every other word to the face's word road (a [`VERBS`] word, a slip / slide / nudge / roll word, a
/// `crop-` word, `pip key` / `pip unkey`, a top / tail / extend word, a sync swap word, and every face word). `None`: no row.
pub fn route(act: &'static str, help_shown: bool) -> Option<Route> {
    if help_shown {
        return Some(Route::Dismiss);
    }
    Some(match words::class_of(act)?.1 {
        words::Class::Core(words::Own::Entry) => Route::Entry(entry_text(act)?),
        words::Class::Platform(words::Plat::Shuttle(_)) => Route::Shuttle(act),
        words::Class::Platform(words::Plat::Stop) => Route::Stop,
        words::Class::Platform(words::Plat::Cancel) => Route::Cancel,
        words::Class::Editor if !face_road(act) => Route::Editor(act),
        _ => Route::Verb(act),
    })
}

/// The editor words the face's word road wraps with its notes when a key fires them ([`Route::Verb`], not
/// [`Route::Editor`]): a [`VERBS`] word and the key word families (STRIAKEYSDEFAULT SR1312: `close-gaps sync`).
fn face_road(act: &str) -> bool {
    VERBS.contains(&act) || slipslide_word(act).is_some() || act.starts_with("crop-") || matches!(act, "pip key" | "pip unkey" | "close-gaps sync") || toptail_key(act) || swap_sync_key(act)
}

/// A KEYS action `enter <text>` opens the entry line holding `<text> `; `enter` opens it empty. `None` for any other action.
pub fn entry_text(act: &str) -> Option<String> {
    Some(if act == "enter" { String::new() } else { format!("{} ", act.strip_prefix("enter ")?) })
}

impl Keymap {
    /// A map from its entries (`(key, Some(action) | None = unbound)`, text order), unchecked ([`parse_keymap`] checks).
    pub fn from_pairs(pairs: Vec<(String, Option<&'static str>)>) -> Keymap {
        Keymap(pairs)
    }
    /// The map's entry for key `k`: `Some(Some(action))` bound, `Some(None)` unbound here, `None` not named.
    pub fn lookup(&self, k: &str) -> Option<Option<&'static str>> {
        self.0.iter().find(|(m, _)| m == k).map(|&(_, a)| a)
    }
}

// ---- moved whole from stria nle_face.rs (STRIAFACECORE 4a): the face words, the key table, the overlay, the help rows ----

/// The face's word-road words (the stria-view buttons and the typed words `Face::verb` takes; moved from stria nle_face.rs).
pub const VERBS: [&str; 342] = ["play", "prev", "next", "split", "delete", "undo", "redo", "zoom-", "zoom+", "[", "]", "{", "}", "lift", "size", "save", "export", "frame", "in", "out", "kind", "ease", "slip-", "slip+", "slide-", "slide+", "preset", "export-skip", "export-clear", "export-list", "close-sync", "close-all", "gap", "pip", "crop", "history", "recover", "snap", "meters-reset", "track-up", "track-down", "info", "loudness", "link", "unlink", "track+ video", "track+ audio", "track-", "close-gaps", "copy", "cut", "paste", "paste-insert", "paste-over", "tc", "xfade", "zoom-fit", "zoom-sel", "insert", "overwrite", "roll-", "roll+", "mark", "unmark", "speed", "mute", "solo", "title", "gain-", "gain+", "gain", "fade-in", "fade-out", "track-gain", "opacity-", "opacity+", "bright-", "bright+", "contrast-", "contrast+", "sat-", "sat+", "normalize", "freeze", "pan-", "pan", "pan+", "proxy", "marker-", "marker+", "cut-", "cut+", "insert-marked", "overwrite-marked", "track-gain-", "track-gain+", "unlink-all", "link-av", "freeze-all", "xfade-curve", "proxy-off", "proxy-all", "scale-", "scale+", "roll-tool", "unmark all", "alone", "insert-all", "insert-marked-all", "target", "marker colour", "marker range", "ripple-all", "rspeed", "headers", "marker marks", "pip left", "export marker", "export markers", "pip right", "pip up", "pip down", "source", "src-prev", "src-next", "src-in", "src-out", "unload", "pan-key", "pan-unkey", "env", "env-", "env+", "env-del", "pip key", "pip unkey", "title-size-", "title-size+", "title-align", "title-ink", "goto", "reverse", "dur-", "dur+", "env-curve", "opacity-key", "opacity-unkey", "seqrate", "export-up", "export-down", "seq", "seq-holes", "export-drop", "seq-retry", "seq-relink", "export-again", "export-presets", "clip-off", "swap-prev", "swap-next", "split-all", "split-sel", "match", "track-lock", "label", "opacity-ease", "dup", "dup-ripple", "select-fwd", "select-back", "select-track", "match-back", "bin-sort", "bin-filter", "find-prev", "find-next", "split-marks", "select-invert", "select-under", "select-same", "stats", "fade-both", "transition-all", "transition-none", "loop", "snapshots", "trim-marks", "select-marks", "reverse-order", "lift-marks", "extract-marks", "heal", "replace", "snapshot", "snapshot-restore", "mark-selection", "mark-clip", "crop-marks", "play-around", "through", "goto-sel", "move-here", "rows-", "rows+", "rows0", "transition-prev", "transition-next", "through-marks", "match-attrs", "duration-", "duration+", "align-start", "align-end", "goto-edit", "play-marks", "gap-prev", "gap-next", "gap-select", "gap-close", "reset-attrs", "used", "transitions", "in-", "in+", "out-", "out+", "marks-here", "clips-up", "clips-down", "copy-here", "goto-redo", "clip-center", "undo-all", "redo-all", "align-here", "loop-marks", "unused", "in--", "in++", "out--", "out++", "gap-close-all", "transition-first", "transition-last", "track-dup", "track-clear", "goto-saved", "markers", "align-end-here", "marks-all", "undo-saved", "marker-left", "marker-right", "mark-track", "select-linked", "purge-unused", "gap-close-tracks", "marker-first", "marker-last", "changed", "fill-gap", "track-clear-after", "track-clear-before", "rows-up", "rows-down", "attrs-copy", "attrs-paste", "gap-close-sync", "mark-markers", "fill-gap-before", "track-clear-marks", "used-prev", "used-next", "butt", "clip-center-marks", "goto-in", "goto-out", "redo-saved", "marker-clips", "attrs", "track-cut-marks", "gaps", "selection", "marker-selection", "fill-gaps", "clip-info", "track-info", "marks-info", "undo-info", "transition-info", "marker-info", "playhead-info", "sources-info", "fill-gaps-before", "key-for", "view-info", "doc-info", "marker-at-marks", "marker-clear-marks", "select-at-markers", "select-here", "marker-list", "words", "marker-every", "select-view", "marker-keep-marks", "transition-list", "gap-longest", "marker-snap", "select-same-attrs", "track-list", "selection-list", "source-list", "view-selection", "clip-list", "marker-renumber", "gap-shortest", "transition-pick", "key-of", "playhead-snap", "clipboard-info", "deselect-track", "clip-pick", "source-select", "marker-trim-marks", "marker-pick", "select-video", "select-audio", "duration-ripple", "duration+ripple", "pitch", "close-gaps keep", "open-recent", "retitle-edit", "relink-edit", "swap-prev-sync", "swap-next-sync", "title-ink-edit", "title-size-edit", "seq-edit", "grade-slider", "help"]; // STRIATRACKGAINSTEP (SR901): `track-gain-` / `track-gain+` step the selected clip's track one dB (timeline_core's verb; the message line in the file tail); STRIATRACKGAIN (SR864): `track-gain [<dB>]` the selected clip's track (timeline_core's `EditorState::verb`; bare = unity); STRIANORMALIZE (SR878): the selected clip's gain to its exact peak (file tail); STRIACLIPGAINFACE (SR838): the selected clip's gain / fades (timeline_core's `EditorState::verb`; file tail); STRIAOPACITYFACE (SR898): `opacity-` / `opacity+` step the selection's opacity 10 % (file tail); STRIAGRADEFACE (SR899): the six grade step words (timeline_core editor.rs tail); STRIAPANFACE (SR897): `pan-` / `pan` / `pan+` step / centre the selected clip's pan (file tail); STRIAPROXYBUTTONS (SR930): `proxy-off` / `proxy-all` are the buttons' words for `proxy off` / `proxy all` (file tail); STRIAPROXYMEDIA (SR882): `proxy` renders the selected clip's source at half size once and previews from it (file tail); NLEFACEEXPORT (SR694): `export [<dir>] [h264|png|i420|y4m|raw]` off the face's thread (file tail); NLETRANSITIONFACE (SR691): `kind` / `ease` cycle the selected transition (file tail); NLE5DEXPORTRANGE (SR717): `in` / `out` mark the export range (file tail); NLE3ESLIPFACE (SR737): one-frame slip / slide (file tail); NLE5DKEYSHELPBUTTON (SR765): help (file tail); STRIAEXPORTFRAME (SR830): `frame [<path>]` the playhead frame as a PNG (file tail); STRIATITLECLIP (SR828): title (file tail); STRIATRACKMUTESOLO (SR837): mute / solo the selected clip's track (timeline_core's verb), before help; STRIACLIPSPEED (SR829): speed (file tail); STRIAMARKERS (SR835): `mark [<name>]` / `unmark` at the playhead (file tail); STRIAROLLEDIT (SR851): one-frame roll of the cut at the selected clip's out edge (timeline_core editor tail); STRIAINSERTOVERWRITE (SR852): insert / overwrite at the playhead (timeline_core); STRIAZOOMTOFIT (SR859): zoom-fit / zoom-sel (file tail); STRIAAUDIOCROSSFADE (SR860): xfade puts / takes the selected audio clip's head crossfade (timeline_core editor.rs tail); STRIATIMECODEDISPLAY (SR872): `tc` cycles the playhead readout (file tail); STRIACOPYPASTE (SR854): copy / cut / paste of the selection at the playhead (timeline_core editor.rs); STRIAGAPCLOSE (SR857): `close-gaps` closes every gap on the selected track (timeline_core `EditorState::verb`; `gap <n>` an argument word, no button); STRIATRACKADDREMOVE (SR856): track add / remove (timeline_core's verb; file tail); STRIACLIPLINK (SR863): `link` / `unlink` the selection's clip group (timeline_core editor.rs tail); STRIATRACKREORDER (SR877): `track-up` / `track-down` swap the selected clip's track with its same-kind neighbour (timeline_core editor.rs file tail); STRIAMETERCLIPVERB (SR902): meters-reset clears every clip latch and peak hold (file tail); STRIAPASTEINSERT (SR896): paste-insert / paste-over (timeline_core editor.rs); STRIASNAPTOGGLE (SR892): snap flips the drag snap default (file tail); STRIAAUTOSAVE (SR883): `recover` loads the autosave (file tail); STRIAUNDOHISTORY (SR876): history (file tail); STRIAFREEZEFRAME (SR880): freeze (timeline_core `EditorState::verb`); STRIACROPFACE (SR900): `crop` clears the selection's crop (timeline_core editor.rs file tail); STRIAPOSITIONSCALE (SR879): `pip` (timeline_core editor.rs tail); STRIAMARKERJUMP (SR894): `marker-` / `marker+` / `cut-` / `cut+` jump the playhead to the previous / next marker / clip edge (timeline_core editor.rs tail); STRIAINSERTMARKS (SR905): insert / overwrite into the in / out marks (timeline_core); STRIALINKAUTO (SR911): `unlink-all` parts every link (timeline_core editor.rs tail); STRIAGAPSBLACK (SR909): bare `gap` opens one second at the playhead (before `close-gaps`; timeline_core `EditorState::verb`); STRIAEXPORTQUEUESKIP (SR914): export-skip / export-clear (file tail); STRIAFREEZELEN (SR916): `freeze [<len>]` / `freeze-all [<len>]` (every track ripples; timeline_core `freeze_words`); STRIAXFADECURVEBUTTON (SR925): xfade-curve swaps that crossfade's curve (timeline_core editor.rs tail); STRIALINKAUTOFUZZ (SR928): `link-av` links the V1 / A1 pairs, near ones too (timeline_core editor.rs tail); STRIAEXPORTQUEUELIST (SR932): export-list (file tail); STRIAXFORMPRESETS (SR938): `scale-` / `scale+` (timeline_core editor.rs tail); STRIAEXPORTPRESETSMORE (SR948): `preset` picks the face's export preset (file tail); STRIAROLLMORE (SR954): the roll tool on / off (file tail); STRIAMARKERSMORE (SR966): `unmark all` (file tail); STRIAGAPSMORE (SR969): `close-all` the Close All button's word for `close-gaps all` (before `gap`; file tail); STRIAINSERTMARKSKEYSNEXT (SR985): the all-tracks inserts and the target track (timeline_core); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour [<name>]` / `marker range` style the playhead's marker (file tail); STRIAGAPSTHREE (SR9028): `close-sync` the Close Sync button's word for `close-gaps sync` (before `close-all`; file tail); STRIARIPPLETHREE (SR9034): the ripple-all tool on / off (file tail); STRIACLIPSPEEDTHREE (SR9031): rspeed (file tail); STRIATRACKSTHREE (SR9038): the header column (file tail); STRIAMARKERRANGES (SR9052): `marker marks` sets the export marks to the playhead's marker's range (file tail); STRIAXFORMTHREE (SR9033): `pip left` / `pip right` / `pip up` / `pip down`, SR975's nudge words (timeline_core editor.rs tail); STRIASOURCEVIEWER (SR9045): the source monitor's words (timeline_core); STRIAPANAUTOMATION (SR9050): `pan-key` / `pan-unkey` set / clear the selected clip's pan point at the playhead (timeline_core editor.rs tail); STRIAGAINENVELOPE (SR9047): the selected clip's gain envelope point at the playhead (timeline_core's verb; the note in the file tail); STRIAXFORMKEYSNAV (SR9069): `pip key` / `pip unkey` (timeline_core editor.rs SR9049 tail); STRIATITLESTYLEFACE (SR9077): the title step words (timeline_core `title_step`); STRIADROPFRAMEFACE (SR9078): `goto <timecode|frames>` seeks the playhead (file tail); STRIASPEEDREVERSE (SR9067): reverse (timeline_core's `EditorState::verb`); STRIAKDUR (SR9089): `dur-` / `dur+` step the clip's transition (file tail); STRIAGAINENVCURVE (SR9083): `env-curve` toggles the selected clip's envelope curve (timeline_core's verb; the note in the file tail); STRIAOPACITYKEYSFACE (SR9085): `opacity-key` / `opacity-unkey` are transport buttons (the point at the playhead); STRIAEXPORTRANGE (SR9075): `export marker` / `export markers` queue the marker ranges as export-queue entries (file tail); STRIASEQFACE (SR9088): seqrate (file tail); STRIAEXPORTNAMES (SR9124): `export-up [<n>]` / `export-down [<n>]` move a waiting export entry (file tail); STRIASEQIMPORT (SR9122): seq (file tail); STRIASEQHOLES (SR9137): seq-holes (file tail); STRIAEXPORTREORDERKEY (SR9142): `export-drop [<n>]` removes a waiting export entry (file tail); STRIASEQSKIPFACE (SR9178): seq-retry (file tail); STRIASEQRELINK (SR9174): seq-relink (file tail); STRIAEXPORTAGAIN (SR9183): `export-again` replays the last ended export request (file tail); STRIAEXPORTPRESET (SR9198): `export-presets` lists the document's export presets; `export-preset save|run|drop <name>` are typed words (file tail); STRIACLIPDISABLE (SR9199): `clip-off` toggles the selection's switch (timeline_core editor.rs tail); STRIACLIPSWAP (SR9204): `swap-prev` / `swap-next` trade the selected clip with its neighbour (timeline_core's one verb dispatch); STRIARAZORALL (SR9205): `split-all` / `split-sel` cut every track / the selected clips at the playhead in one commit (timeline_core editor.rs tail); STRIAMATCHFRAME (SR9201): match (timeline_core); STRIATRACKLOCK (SR9200): `track-lock` toggles the selected clip's track lock (timeline_core's verb), before help; STRIACLIPLABEL (SR9203): `label` steps the selection's colour label (timeline_core's `label` word); STRIAOPACITYEASEFACE (SR9212): `opacity-ease` cycles the leave of the point at the playhead (file tail); STRIACLIPDUP (SR9202): dup / dup-ripple lay the set's copies after its last clip (timeline_core editor.rs); STRIASELECTFWD (SR9216): `select-fwd` / `select-back` / `select-track` select from the playhead or the track (timeline_core editor.rs tail); STRIAMATCHREVERSE (SR9224): match-back (timeline_core); STRIABINSORT (SR9214): bin-sort / bin-filter, the bin's view (file tail); STRIAFINDNEXT (SR9225): `find-prev` / `find-next` step the last find-clip text (file tail); STRIARAZORKEYS (SR9223): `split-marks` cuts every track at the export marks in one commit and selects the clips between (timeline_core editor.rs tail); STRIASELECTMORE (SR9231): `select-invert` / `select-under` / `select-same` (timeline_core editor.rs tail); STRIATIMELINEINFO (SR9228): `stats [<reel>]` names the document's facts on the note (file tail); STRIAFADEBOTH (SR9233): `fade-both [<n>]` both fades of the selection, bare clears (timeline_core's `EditorState::verb`); STRIATRANSITIONALLMORE (SR9236): `transition-all` / `transition-none` are transport buttons (file tail); STRIAPLAYLOOP (SR9253): `loop` on / off, a play wraps at the out mark (file tail); STRIASNAPSHOTFACE (SR9258): `snapshots` lists the kept names on the note (file tail); STRIATRIMMARKS (SR9256): `trim-marks` trims the selection (or every clip the marks cut) to the export marks; STRIASELECTMARKS (SR9262): `select-marks [touch]` selects inside the in / out marks (timeline_core editor.rs tail); STRIAREVERSEORDER (SR9260): `reverse-order` mirrors the selected run inside its span (timeline_core's one verb dispatch); STRIAEXTRACTMARKS (SR9263): `lift-marks` / `extract-marks` lift / extract the marked range on every track (timeline_core editor.rs tail); STRIACLIPHEAL (SR9261): `heal` joins the selected through edits (timeline_core's one dispatch); STRIACLIPREPLACE (SR9257): `replace` swaps the selected clip's source for the loaded one (timeline_core editor.rs tail); STRIASNAPSHOTPICK (SR9273): a bare `snapshot` keeps the next `snap-N`, a bare `snapshot-restore` puts back the newest (file tail); STRIAMARKSELECTION (SR9272): `mark-selection` / `mark-clip` set the export marks to the selection's / the shown clip's span (timeline_core editor.rs tail); STRIACROPMARKS (SR9275): `crop-marks` trims every clip to the export marks and lifts the clips wholly outside; STRIAPLAYAROUND (SR9278): `play-around` plays two seconds either side of the playhead and puts it back (file tail); STRIACLIPHEALMORE (SR9281): `through` selects every clip on a through edit, its count a note (file tail); STRIAGOTOSELECTION (SR9288): `goto-sel [end|next|prev]` seeks to the selection (file tail); STRIAMOVETOPLAYHEAD (SR9287): `move-here` moves the selection onto the playhead (timeline_core editor.rs tail); STRIATRACKHEIGHT (SR9290): `rows-` / `rows+` / `rows0` step the face's row height ladder (view only, file tail); STRIASELECTTRANSITIONS (SR9291): `transition-prev` / `transition-next` step the transition selection, the note names it (file tail); STRIATHROUGHMARK (SR9299): `through-marks` shows / hides the dashed tick on every through edit, a view word with no undo step (file tail); STRIAMATCHATTRS (SR9295): `match-attrs` copies the primary clip's gain / fades / opacity onto the other selected clips (timeline_core editor.rs tail); STRIADURATIONFACE (SR9302): `duration-` / `duration+` step every selected clip one frame and the note names the length (file tail); STRIAALIGNCLIPS (SR9306): `align-start` / `align-end` align the selection to the primary clip (timeline_core's verb); STRIAGOTOEDIT (SR9305): `goto-edit` seeks to where the last edit changed the timeline (file tail); STRIAPLAYMARKS (SR9313): `play-marks` plays the marked range once and stops at the out mark (file tail); STRIAGAPWORDSKEYS (SR9307): the four gap words are transport buttons (file tail); STRIASOURCEUSED (SR9316): `used` selects the clips that play the selection's source range (file tail); STRIATRANSITIONSTEPMORE (SR9310): `transitions` notes the count and the kinds (file tail); STRIAMARKSNUDGE (SR9312): `in-` / `in+` / `out-` / `out+` step an export mark a frame, `marks-here` moves both to the playhead (file tail); STRIAMOVETRACKS (SR9317): `clips-up` / `clips-down` move the selection one track of its kind (timeline_core editor.rs tail); STRIAPASTEHERE (SR9318): `copy-here [insert]` a copy of the selection at the playhead (timeline_core editor.rs tail); STRIAGOTOREDO (SR9326): `goto-redo` seeks to where the next redo changes the timeline (file tail); STRIACLIPCENTER (SR9323): `clip-center` puts the selected clip's middle at the playhead (timeline_core editor.rs file tail); STRIAUNDOALL (SR9330): `undo-all` / `redo-all` walk the whole stack (timeline_core editor.rs tail); STRIAALIGNMORE (SR9325): `align-here` moves the selection to the playhead (timeline_core's verb); STRIAPLAYMARKSLOOP (SR9328): `loop-marks` plays the marked range again and again until play, stop, a seek or a rate change (file tail); STRIAMARKSNUDGETEN (SR9338): `in--` / `in++` / `out--` / `out++` step an export mark ten frames (parent tail); STRIAGAPCLOSEALL (SR9329): `gap-close-all` closes every gap of the gap words' track (file tail); STRIATRANSITIONEDGEKEYS (SR9335): `transition-first` / `transition-last` are transport buttons (Alt+Home / Alt+End), the parent's edge words; STRIATRACKDUP (SR9320): `track-dup` copies the selected clip's track right after it (timeline_core editor.rs file tail); STRIATRACKCLEAR (SR9321): `track-clear [<row>]` empties the selected clip's track (timeline_core editor.rs file tail); STRIAGOTOSAVED (SR9344): `goto-saved` seeks to where the timeline differs from the saved one (file tail); STRIAMARKERSNOTE (SR9342): `markers` notes the count and the nearest markers (file tail); STRIAALIGNENDHERE (SR9348): `align-end-here` moves the selection's ends to the playhead (timeline_core's verb); STRIAMARKSALL (SR9352): `marks-all` sets the export marks to the whole programme (editor.rs tail); STRIAUNDOSAVED (SR9347): `undo-saved` walks the undo stack back to the saved timeline (file tail); STRIAMARKERSTEP (SR9343): `marker-left` / `marker-right` move the playhead's marker one tick (file tail); STRIAMARKTRACK (SR9353): `mark-track` sets the export marks to one track's span (timeline_core editor.rs tail); STRIALINKSELECT (SR9355): `select-linked` (timeline_core editor.rs tail); STRIASOURCEPURGE (SR9350): `purge-unused` removes the reels no clip plays (file tail); STRIAGAPCLOSETRACKS (SR9351): `gap-close-tracks` closes every gap on every track (file tail); STRIAMARKEREDGE (SR9354): `marker-first` / `marker-last` seek the first / last marker (timeline_core editor.rs tail); STRIACHANGEDNOTE (SR9360): `changed` notes how the timeline differs from the saved one; STRIACLIPFILLGAP (SR9361): `fill-gap` puts the selected clip's out edge on the next clip's start (timeline_core editor.rs tail); STRIATRACKCLEARSIDE (SR9359): `track-clear-after` / `track-clear-before [<row>]` clear the clips starting at / after or ending at / before the playhead (timeline_core editor.rs file tail); STRIATRACKHEIGHTSCROLL (SR9356): `rows-up` / `rows-down` step the tracks band's first shown row (view only, refused by name at either end, file tail); STRIAATTRSCLIP (SR9358): `attrs-copy` / `attrs-paste [gain|fades|opacity]` carry clip attributes across selections (timeline_core editor.rs tail); STRIAGAPCLOSESYNC (SR9375): `gap-close-sync` closes the spans empty on every track (file tail); STRIAMARKBETWEENMARKERS (SR9376): `mark-markers` sets the export marks to the span between markers (file tail); STRIACLIPFILLGAPMORE (SR9379): `fill-gap-before` puts the selected clips' in edges on the previous clip's end, and both fill words act on the whole selection (timeline_core editor.rs tail); STRIATRACKCLEARMARKS (SR9380): `track-clear-marks [<row>]` clears the clips wholly between the export marks (timeline_core editor.rs file tail); STRIASOURCEUSEDNEXT (SR9387): `used-prev` / `used-next` step to the previous / next clip of the selection's source (file tail); STRIACLIPSBUTT (SR9386): `butt` closes the gaps between each track's selected clips (timeline_core's verb); STRIACLIPCENTERMARKS (SR9390): `clip-center-marks` centers the selection on the marks' middle (timeline_core editor.rs file tail); STRIAMARKSGOTO (SR9388): `goto-in` / `goto-out` seek the playhead to an export mark (editor.rs tail); STRIAUNDOSAVEDREDO (SR9392): `redo-saved` walks the redo stack forward to the saved timeline (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` marks every clip start on the target track (file tail); STRIAATTRSSHOW (SR9403): `attrs` leaves a note with the primary clip's gain / fades / opacity and the slot's (timeline_core editor.rs tail); STRIATRACKCUTMARKS (SR9407): `track-cut-marks [<row>]` removes the clips wholly between the export marks and closes the span on one track (timeline_core editor.rs file tail); STRIAGAPSNOTE (SR9416): `gaps` notes the gap words' track's gaps and the common spans, read-only (file tail); STRIASELECTIONNOTE (SR9421): `selection` notes the selection (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` marks every selected clip start (file tail); STRIAFILLGAPSALL (SR9420): `fill-gaps` fills every gap on the selection's track, its counts on the note (file tail); STRIACLIPINFO (SR9422): `clip-info` notes the primary selected clip (file tail); STRIATRACKINFO (SR9423): track-info (file tail); STRIAMARKSINFO (SR9425): `marks-info` describes the export marks on the note (file tail); STRIAUNDOINFO (SR9434): `undo-info` names both depths and where the save sits (file tail); STRIATRANSITIONINFO (SR9439): `transition-info` notes the selected transition (file tail); STRIAMARKERINFO (SR9440): `marker-info` notes the playhead's or the nearest marker (file tail); STRIAPLAYHEADINFO (SR9438): `playhead-info` leaves the playhead note (file tail); STRIASOURCESINFO (SR9441): `sources-info` notes the source bin's count, unused count and length (file tail); STRIAFILLGAPSBEFORE (SR9446): `fill-gaps-before` the in-edge walk over the selection's track; STRIAKEYFOR (SR9450): `key-for <word>` notes the keys bound to a word (file tail); STRIAVIEWINFO (SR9449): `view-info` notes the shown time span and rows (view only, file tail); STRIADOCINFO (SR9455): `doc-info` names the document and where it stands against the save (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks` drops a marker at the in / out marks (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` removes every marker inside the export marks (file tail); STRIASELECTMARKERCLIPS (SR9463): `select-at-markers` selects every clip starting on a marker (file tail); STRIASELECTHERE (SR9461): `select-here` selects every clip under the playhead (timeline_core editor.rs tail, its note at the file tail); STRIAMARKERLIST (SR9468): `marker-list` lists up to five markers around the playhead (file tail); STRIAWORDS (SR9471): `words [<text>]` lists the VERBS words containing the text (file tail); STRIAMARKEREVERY (SR9459): `marker-every <seconds>` marks every N seconds over the range or timeline (file tail); STRIASELECTVIEW (SR9473): `select-view` selects the clips wholly in view (view only, file tail); STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks` removes every marker outside the export marks (file tail); STRIATRANSITIONLIST (SR9478): `transition-list` lists a track's transitions (file tail); STRIAGAPLONGEST (SR9476): `gap-longest` moves the playhead to the start of the longest gap of the gap words' track (file tail); STRIAMARKERSNAP (SR9477): `marker-snap` moves markers within one second of a clip edge onto it (file tail); STRIASELECTSAMEATTRS (SR9480): `select-same-attrs` selects the primary clip and every clip with its gain / fades / opacity (timeline_core editor.rs tail); STRIATRACKLIST (SR9487): track-list (file tail); STRIASELECTIONLIST (SR9488): `selection-list` lists the selection (file tail); STRIASOURCELIST (SR9486): `source-list` notes each source's clip count in bin order (file tail); STRIAVIEWSELECTION (SR9490): `view-selection` brings the selection into view (view only, file tail); STRIACLIPLIST (SR9485): `clip-list` lists the clips around the playhead (file tail); STRIAMARKERRENUMBER (SR9494): `marker-renumber` renames the auto-named markers M1, M2, .. in time order (file tail); STRIAGAPSHORTEST (SR9499): `gap-shortest` moves the playhead to the start of the shortest gap of the gap words' track (file tail); STRIATRANSITIONPICK (SR9497): `transition-pick <n>` selects the n-th listed transition (file tail); STRIAKEYOF (SR9502): `key-of <key name>` notes the action a key fires (file tail); STRIAPLAYHEADSNAP (SR9500): `playhead-snap` seeks the nearest clip edge or marker (file tail); STRIACLIPBOARDNOTE (SR9501): `clipboard-info` notes what copy / cut put on the clipboard (file tail); STRIADESELECTTRACK (SR9506): deselect-track (file tail); STRIACLIPPICK (SR9509): `clip-pick <n>` selects the n-th clip of clip-list's track (file tail); STRIASOURCESELECT (SR9510): `source-select <name>` selects every clip of the named source (file tail); STRIAMARKERTRIMMARKS (SR9512): `marker-trim-marks` shortens every straddling range marker to the export marks (file tail); STRIAMARKERPICK (SR9511): `marker-pick <n>` moves the playhead to the n-th marker (file tail); STRIASELECTKIND (SR9505): select-video / select-audio (timeline_core editor.rs tail); STRIATITLESIZEFIELD (SR9940): `title-size-edit` opens the entry line on the selected title's size and alignment (parent tail); STRIASEQFACEDIALOG (SR9961): `seq-edit` opens the entry line on a seq import (file tail); STRIAGRADESLIDER (SR9986): grade-slider arms the grade slider (file tail; fold: compose with the union's retitle-edit, duration-ripple, duration+ripple, pitch, relink-edit, swap-prev-sync, swap-next-sync, title-ink-edit); STRIASPEEDPITCHPRESERVE (SR9921): `pitch` keeps the selected clip's pitch at its speed (timeline_core's verb); STRIAGAPSKEEPBUTTON (SR9857): `close-gaps keep` the Close Keep button's word (timeline_core's one verb dispatch, SR9028's note); STRIARECENTOPEN (SR9816): `open-recent <n>` opens the n-th recent document (file tail); STRIATITLEEDITBUTTON (SR9881): retitle-edit (file tail); STRIAWATCHRELINKBUTTON (SR9941): relink-edit (file tail); STRIACLIPDURSTEPRIPPLEBUTTONS (SR9897): `duration-ripple` / `duration+ripple` are the buttons' words for `duration- ripple` / `duration+ ripple` (file tail)


/// The keys the face takes (key -> action): timeline_core's ONE key table's host spellings (ONEKEYS, LEDGER SR1301:
/// `crate::keys::ROWS`, the rows both faces resolve a press through). A ONE-character key is read only from
/// `BrowserText`, a named key only from `BrowserKey`: GTK sends both for a printable key (`BrowserKey("j")` +
/// `BrowserText("j")`), AppKit only the text (its Delete / Home / End arrive as the private-use U+F728 / U+F729 / U+F72B).
/// An action that is a [`VERBS`] word goes through `Face::verb`.
pub const KEYS: &[(&str, &str)] = &crate::keys::HOST_KEYS;

/// STRIAKEYBOARDMAP (SR886): the map's word that unbinds a key.
pub const KEYMAP_UNBIND: &str = "none";

/// STRIAKEYBOARDMAP (SR886): a parsed key overlay: `(key, Some(action) | None = unbound)` in text order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keymap(Vec<(String, Option<&'static str>)>);

/// STRIAKEYBOARDMAP (SR886): why a key map was refused (`line` counts entries from 1, blank and `#` entries included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeymapError {
    UnknownAction { line: usize, word: String },
    DuplicateKey { line: usize, key: String },
    NoAction { line: usize, key: String },
    HelpUnbound,
}

impl core::fmt::Display for KeymapError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            KeymapError::UnknownAction { line, word } => write!(f, "keys: line {line}: unknown action \"{word}\""),
            KeymapError::DuplicateKey { line, key } => write!(f, "keys: line {line}: \"{key}\" is bound twice"),
            KeymapError::NoAction { line, key } => write!(f, "keys: line {line}: \"{key}\" names no action"),
            KeymapError::HelpUnbound => write!(f, "keys: no key shows the help"),
        }
    }
}

/// STRIAKEYBOARDMAP (SR886): a word `Face::key` can dispatch, as its table's `&'static str` (VERBS first, then KEYS).
fn keymap_vocab(w: &str) -> Option<&'static str> {
    VERBS.iter().copied().find(|v| *v == w).or_else(|| KEYS.iter().map(|&(_, a)| a).find(|a| *a == w))
}

/// STRIAKEYBOARDMAP (SR886): a map's text as a [`Keymap`], or the first refusal.
pub fn parse_keymap(text: &str) -> Result<Keymap, KeymapError> {
    let mut map: Vec<(String, Option<&'static str>)> = Vec::new();
    for (i, entry) in text.split(['\n', ';']).enumerate() {
        let line = i + 1;
        let entry = entry.trim();
        if entry.is_empty() || entry.starts_with('#') {
            continue;
        }
        let (name, word) = match entry.split_once(char::is_whitespace) {
            Some((n, w)) => (n, w.trim()),
            None => (entry, ""),
        };
        let key = if name == "Space" { " ".to_string() } else { name.to_string() };
        if word.is_empty() {
            return Err(KeymapError::NoAction { line, key: name.to_string() });
        }
        let act = if word == KEYMAP_UNBIND {
            None
        } else {
            Some(keymap_vocab(word).ok_or_else(|| KeymapError::UnknownAction { line, word: word.to_string() })?)
        };
        if map.iter().any(|(k, _)| *k == key) {
            return Err(KeymapError::DuplicateKey { line, key: name.to_string() });
        }
        map.push((key, act));
    }
    let map = Keymap(map);
    if !map.bindings().iter().any(|&(_, a)| a == "help") {
        return Err(KeymapError::HelpUnbound);
    }
    Ok(map)
}

impl Keymap {
    /// The effective bindings: KEYS rows whose key the map does not name (KEYS order), then the map's bound rows (text order).
    pub fn bindings(&self) -> Vec<(&str, &'static str)> {
        let mut out: Vec<(&str, &'static str)> = KEYS.iter().filter(|(k, _)| !self.0.iter().any(|(m, _)| m == k)).map(|&(k, a)| (k, a)).collect();
        out.extend(self.0.iter().filter_map(|(k, a)| a.map(|a| (k.as_str(), a))));
        out
    }
    /// The action a key names: the map's entry when it names the key (`None` when unbound there), else KEYS's.
    pub fn action(&self, k: &str) -> Option<&'static str> {
        match self.0.iter().find(|(m, _)| m == k) {
            Some(&(_, a)) => a,
            None => crate::keys::host_verb(k), // ONEKEYS (LEDGER SR1301): the core row whose host spellings hold `k`
        }
    }
    /// The map has no entries (the static table alone).
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// The help's rows, one per KEYS action in KEYS order: `(its keys joined " / ", its phrase)`.
pub fn help_rows() -> Vec<(String, &'static str)> {
    keys::help_rows(KEYS)
}
/// STRIAKEYBOARDMAP (SR886): the same rows over a key overlay's effective bindings ([`Keymap::bindings`]).
pub fn help_rows_with(map: &Keymap) -> Vec<(String, &'static str)> {
    keys::help_rows(&map.bindings())
}

/// `slip-` -> `slip -1`, `slip+` -> `slip 1`, `slide-` -> `slide -1`, `slide+` -> `slide 1` (one frame, in ticks);
/// `slip-10` -> `slip -10` ... (the count exactly [`crate::editor::SLIP_STEP`]); None for any other word; roll-/roll+/roll-10/roll+10 -> roll <d> (STRIAROLLKEYS SR893).
pub fn slipslide_word(v: &str) -> Option<String> {
    crate::editor::slipslide_word(v) // STRIAKSLIP (LEDGER SR9002): the rule lives in timeline_core; STRIAHOSTROADS E (SR1354): its nudge / roll prefixes too, so THE dispatch answers `nudge-10` / `roll+10` on both faces
}

/// STRIATOPTAILKEYS: a KEYS action that is one of the editor's trim-to-playhead or extend words.
pub fn toptail_key(act: &str) -> bool {
    matches!(act, "top" | "tail" | "top-ripple" | "tail-ripple" | "extend-in" | "extend-out" | "extend-in-ripple" | "extend-out-ripple")
}

/// STRIASWAPSYNCKEYS: the KEYS actions that are the sync swap words (not VERBS words: they carry an argument); `Face::key`
/// sends them to `Face::verb`, which hands them to timeline_core's one dispatch (`swap-next sync` / `swap-prev sync`).
pub fn swap_sync_key(act: &str) -> bool {
    matches!(act, "swap-prev sync" | "swap-next sync")
}

// ---- STRIAFACEPRESS (LEDGER SR1306): FACECORE 4b-i, the pointer press and click order and the state they need ----
// Transcribed from stria nle_face.rs `Face::press` / `Face::click` (the host face's order at 79eb80c59, moved whole with
// their region fns); the region tests are the existing view calls. The ORDER is written as data in exactly one place, the
// precedence table of `facepress_tests` (`PRESS_ORDER`), which `press`'s body must follow: a reorder goes red there.

/// STRIAGRADESLIDER (SR9986): the armed grade value (`None`: off, the default) and the live slider drag (moved from stria
/// nle_face.rs).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GradeSlider {
    pub ch: Option<u8>,
    pub drag: Option<view::GradeDrag>,
}

/// The face's pointer state (FACECORE 4b-i, 4b-ii): what the press, click, move, release and wheel roads read and write.
/// The editor state ([`EditorState`]) is passed beside it, never copied into it. The defaults are the face's opening state
/// (`Default`, by hand: the row step's opening is not 0).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    /// The live drag ([`view::Drag`]).
    pub drag: Option<Drag>,
    /// The last pointer position the surface reported.
    pub pointer: Option<(f64, f64)>,
    /// The surface sends button events (its release then stands for a click).
    pub buttons: bool,
    /// STRIATRACKSTHREE (SR9038): the header column on / off.
    pub headers: bool,
    /// STRIASNAPTOGGLE (SR892): the drag snap default is off (`snap` flips it; Alt at the press inverts it).
    pub snap_off: bool,
    /// STRIAROLLMORE (SR954): a trim-handle drag rolls its cut.
    pub roll_tool: bool,
    /// STRIARIPPLETHREE (SR9034): a ripple drag runs on every track.
    pub ripple_all: bool,
    /// STRIATRACKORDERDRAG (SR9988): the track whose header the button holds.
    pub track_grab: Option<usize>,
    /// STRIAGRADESLIDER (SR9986): the armed grade slider and its live drag.
    pub grade_slider: GradeSlider,
    /// STRIABINDRAGCANCELMARKS (SR10039): the live source drag began as a bin carry.
    pub bin_carried: bool,
    /// The wheel travel not yet spent on a step ([`WHEEL_STEP`] a step; STRIAFACEDRAG 4b-ii, as the fields below).
    pub wheel: f64,
    /// A wheel zoom's anchored view: `(t0, the playhead it was anchored at)` (`view::Layout::anchor`).
    pub view: Option<(i64, i64)>,
    /// STRIATRACKHEIGHTSCROLL (SR9356): the first track row the face asks to show (view state; the layout clamps it:
    /// `Layout::with_row0`).
    pub row0: usize,
    /// STRIATRACKHEIGHT (SR9290): the face's step on `view::ROW_LADDER` (view state: not the document, no undo step).
    pub row_step: usize,
    /// STRIATIMECODEDISPLAY (SR872; moved from the host face by STRIAHOSTROADS P, SR1355): the playhead readout's unit (`None`:
    /// off, the default), set by the `tc` word (`face::picks`).
    pub tc: Option<view::TcUnit>,
    /// STRIADRAGNOTE (SR9466): a drag note was just written; the click that trails its release spares it.
    pub drag_noted: bool,
    /// STRIAINFOREELHOVERDELAY (SR789): the hovered clip and the face ticks it has stood ([`HOVER_DWELL`]).
    pub hover_ticks: Option<((usize, usize), u16)>,
    /// STRIASOURCESCRUB (SR9114): the live source ruler scrub, by the role whose layout maps its x (STRIAFACEBIN 4b-iii-a, as
    /// the field below).
    pub src_scrub: Option<view::Role>,
    /// STRIASOURCESCRUBSNAP (SR9184): the source scrub's snap: off under Alt at the press, the guide while a snap holds.
    pub src_snap: SrcSnap,
    /// STRIAPROJECTBIN (SR885) / STRIABINSCROLL (SR939) / STRIABINTHREE (SR9025): the bin Surface's pointer state (STRIAFACEBINB
    /// 4b-iii-b).
    pub bin: BinState,
    /// STRIACROPMORE (SR960): the live crop drag on the preview picture (STRIAFACEBINC 4b-iii-c, as the three below).
    pub crop_drag: Option<view::CropDrag>,
    /// STRIAXFORMTHREE (SR9033): the live placement drag on the preview picture.
    pub xform_drag: Option<view::XformDrag>,
    /// STRIAXFORMALIGNED (SR9126): the split preview Surface's own pointer (the placement hover reads it there).
    pub xform_at: Option<(f64, f64)>,
    /// STRIAXFORMALIGNMORE (SR9148): the pointer cursor keyword last fired.
    pub xform_cursor: &'static str,
    /// STRIAUNITEDK (SR10259): the `(commits, peaks generation)` the editor's `magnets` were filled under ([`perform::magnets`]).
    pub magnets_at: Option<(usize, u64)>,
    /// STRIAWORDROAD (SR1345): the last fit word's `(sel, scale, view)` (STRIAZOOMFITKEYS SR907, the host's former `zoom_fit`
    /// and the kernel's `Edit.fit`), read by [`words::refit`] after a width change.
    pub fit: Option<(bool, (u32, u32), Option<(i64, i64)>)>,
}

impl Default for State {
    /// The face's opening state: nothing live, every switch off, row 0 at the row ladder's default step.
    fn default() -> State {
        State {
            drag: None,
            pointer: None,
            buttons: false,
            headers: false,
            snap_off: false,
            roll_tool: false,
            ripple_all: false,
            track_grab: None,
            grade_slider: GradeSlider::default(),
            bin_carried: false,
            wheel: 0.0,
            view: None,
            row0: 0,
            row_step: view::ROW_DEFAULT,
            drag_noted: false,
            hover_ticks: None,
            src_scrub: None,
            src_snap: SrcSnap::default(),
            bin: BinState::default(),
            crop_drag: None,
            xform_drag: None,
            xform_at: None,
            xform_cursor: "default",
            magnets_at: None,
            fit: None,
            tc: None, // STRIAHOSTROADS P (SR1355): the readout off, the host face's default
        }
    }
}

pub mod drag;
pub use drag::{drag_move, hover_moved, hovered_clip, release, scroll, track_drop, zoom_at, Moved, ReleaseArm, Released, HOVER_DWELL, WHEEL_STEP};
pub mod route;
pub use route::{dispatch, drop_stale_grab, drop_track_grab, leave, Dropped, Event, Road, Surfaces, ORDER};
pub mod bin;
pub use bin::{bin, bin_bar, bin_carry_cancel, bin_carry_kept_marks, bin_slots, select_source, BinAct, BinAt, BinFacts, BinGrab, BinState, Binned, Load};
pub mod preview;
pub use preview::{crop, crop_hover, cursor, cursor_changed, history, history_entry_at, history_note, history_word, is_history_note, stack_note, HISTORY_NOTE, REDO_SEP, lit, preview_history, preview_meter, redo_entry_at, xform, xform_hover, xform_split, Meter, Note, Picked, Pictured, PreviewAt, SplitPointer};
pub mod help; // STRIAFACEHELP (SR1316): the keys help overlay's state and roads (4c-i)
pub mod entry; // STRIAFACEENTRY (SR1317): the entry line's state and roads (4c-ii)
pub use entry::{entry_hint, entry_input, not_a_word_note, EntryFacts, EntryState, Entered, NoVocab, ENTRY_HINT_SHOWN, ENTRY_HIST};
pub use help::{help_field_word, help_filter, help_input, help_search, no_match_note, HelpAct, HelpState, Searched};
pub mod source;
pub mod perform; // STRIAUNITEDK (SR10259): what a face performs after an answer (both faces read it)
pub mod info; // STRIAFACENOTES (SR1319): the info lines (4c-iv)
pub mod vocab; // STRIAWORDROAD B (SR1346): the entry line's argument vocabulary and usage lines (both faces)
pub mod words; // STRIAWORDROAD (SR1345): THE word table and THE face word road (both faces)
pub mod says; // STRIAHOSTROADS N (SR1353): the list and info words' lines (both faces)
pub mod edits; // STRIAHOSTROADS E (SR1354): in / out and the title fields' entry-line words (both faces)
pub mod picks; // STRIAHOSTROADS P (SR1355): the pick / select / find / goto words, tc, grade-slider and the ONE layout rule (both faces)
pub use picks::WordState;
pub use says::Line;
pub use words::{cancel_live, class_of, not_here_note, word_road, Cancelled, Class, Faced, Own, Plat, Worded, WORDS};
pub mod notes; // STRIAFACENOTES (SR1319 .. SR1322): the message row's text and storage (4c-iv .. 4c-vi)
pub use notes::{NoFacts, NoteFacts, NoteState, Said};
pub use source::{source_drag, source_ruler, source_scrub, src_ruler_band, SourceAt, SourceDragged, Sourced, SrcSnap, SRC_RULER_H};

/// What the host answers for one pointer input, the facts the core does not hold yet: the face's geometry (the host's
/// layout: its role, view, header column and rows), the audio peaks a snapping press reads its magnets from, whether the
/// preview has its own Surface (then no source band on this one), and the latched meter under the pointer (the meters
/// are 4e's state).
pub struct At<'a> {
    pub layout: Layout,
    pub peaks: &'a dyn view::PeakSource,
    pub split: bool,
    pub meter: Option<Option<usize>>,
}

/// The fall-through press (`Drag::begin_with`): what it began against what was there before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Began {
    /// A live drag was dropped uncommitted.
    pub dropped: bool,
    pub sel: Option<(usize, usize)>,
    pub set: Vec<(usize, usize)>,
    pub ph: i64,
    /// The press began a ruler scrub (seeked at the press).
    pub scrub: bool,
}

impl Began {
    /// The repaint: a drag dropped, or the selection, the set or the playhead moved. Read AFTER [`Began::effect`] is
    /// performed (the host face read it after its scrub sound).
    pub fn repaint(&self, ed: &EditorState) -> bool {
        self.dropped || ed.selection != self.sel || ed.set != self.set || ed.playhead != self.ph
    }
    /// A ruler scrub sounds its frame.
    pub fn effect(&self) -> Option<Effect> {
        self.scrub.then_some(Effect::Scrub(self.ph))
    }
}

/// What a press did ([`press`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Pressed {
    /// Taken; `true`: repaint.
    Taken(bool),
    /// The snap-off badge: the word road answers this word (no drag).
    Verb(&'static str),
    /// A transition widget picked and its selection refused (taken, repaint; the host writes the refusal).
    Refused(EditError),
    /// The fall-through begin.
    Began(Began),
}

/// What a click did ([`click`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Clicked {
    /// A latched meter: the host clears that latch (the meters are 4e's state).
    Meter(Option<usize>),
    /// A track header: the editor's `target` word ran (`target off` / `target V<n>` / `target A<n>`).
    Target(String, Result<(), EditError>),
    /// A transition widget picked (`Err`: its selection refused).
    Picked(Result<(), EditError>),
    /// The ruler, a clip or an empty track spot: the playhead seeked (and a clip selected / the selection cleared).
    Seeked,
    /// Nothing under the click: not taken.
    Missed,
}

impl Clicked {
    /// A seeking click sounds its frame.
    pub fn effect(&self) -> Option<Effect> {
        matches!(self, Clicked::Seeked).then_some(Effect::Scrub(i64::MIN))
    }
}

/// A press: the face's regions tried in the host face's order (the order is the `PRESS_ORDER` table of this module's
/// tests, its one written form), each region's own view call deciding whether it takes the press. `None`: not a press.
///
/// THE ONE BEHAVIOUR this fn owns (seat, SR1308; the kernel Player's EDL press differed and follows this): a snapping
/// press fills the audio onsets (`view::magnets_of`), so the drag also snaps to them (pinned by the host test
/// `striasnapmagnetaudio_face_press_fills_and_drag_snaps`); a press on an audio crossfade bracket's edge drags the
/// crossfade (`Drag::begin_xfade_edge`; `striaxfadethree_face_drags_the_xfade_bracket`, stria tests/nle.rs); a ruler press
/// moves the playhead at the press, to the snapped tick (`striarulerpresssnap_press_seeks_snapped`).
pub fn press(input: &Input, st: &mut State, ed: &mut EditorState, at: &At) -> Option<Pressed> {
    let Input::Press { x, y, mods } = *input else { return None };
    let l = at.layout;
    st.buttons = true;
    st.track_grab = None; // STRIATRACKORDERDRAGESC (SR10005): every press drops a stale header hold before any early return
    st.pointer = Some((x, y));
    if st.snap_off && view::snap_badge_hit(&l, x, y) { // STRIAKSNAPSHOW (SR9104): the snap-off badge turns snap on, no scrub
        st.drag = None;
        return Some(Pressed::Verb("snap"));
    }
    let (shift, alt, slip) = (mods.held(keys::SHIFT), mods.held(keys::ALT), mods.held(keys::CTRL) || mods.held(keys::META));
    perform::magnets(st, ed, at.peaks, view::press_nosnap(alt, st.snap_off)); // STRIASNAPMAGNETAUDIO (SR9989); STRIAUNITEDK (SR10259): refilled only when the document or the peaks changed
    if let (Some(ch), false) = (st.grade_slider.ch, shift || slip) { // STRIAGRADESLIDER (SR9986): the armed slider on the selected video clip's body
        if let Some(d) = view::GradeDrag::begin(ed, l, x, y, ch) {
            st.drag = None;
            st.grade_slider.drag = Some(d);
            return Some(Pressed::Taken(true));
        }
    }
    if let Some(d) = Drag::begin_track_gain(ed, l, x, y, shift, slip) { // STRIATRACKGAINDRAGHOSTORDER (SR10043): the gain badge
        st.drag = Some(d);
        return Some(Pressed::Taken(true));
    }
    if at.meter.is_some() { // a latched meter takes the press (its click clears the latch)
        return Some(Pressed::Taken(false));
    }
    if !at.split && ed.source.is_some() && x >= 0.0 && y >= 0.0 && x < l.w as f64 && y < l.ruler_y as f64 && begin_source(st, ed, l, x, y, mods) { // STRIASOURCEDRAG (SR9081)
        return Some(Pressed::Taken(true));
    }
    if let Some(d) = Drag::begin_transition_edge(ed, l, x, y, view::press_nosnap(alt, st.snap_off)).or_else(|| Drag::begin_xfade_edge(ed, l, x, y, alt)) { // STRIAXFADETHREE (SR9023): else a crossfade bracket's edge
        st.drag = Some(d);
        return Some(Pressed::Taken(true));
    }
    if let Some(r) = pick_transition(st, ed, l, x, y) {
        return Some(r.map_or_else(Pressed::Refused, |()| Pressed::Taken(true)));
    }
    if !(shift || slip) { // STRIAGAINENVDEL (SR9110) / STRIAOPACITYDRAGDEL (SR9138): Alt turns the point snap off
        if let Some(mut d) = Drag::begin_gain_env(ed, l, x, y) {
            d.snap = !alt;
            st.drag = Some(d);
            return Some(Pressed::Taken(true));
        }
        if let Some(mut d) = Drag::begin_opacity_key(ed, l, x, y) {
            d.snap = !alt;
            st.drag = Some(d);
            return Some(Pressed::Taken(true));
        }
    }
    if st.headers { // STRIATRACKORDERDRAG (SR9988): a header press holds it, no marquee
        if let Some(row) = l.header_at(x, y) {
            st.track_grab = Some(row);
            return Some(Pressed::Taken(st.drag.take().is_some()));
        }
    }
    match Drag::begin_grab(ed, l, x, y, shift, alt, slip) { // STRIAKGAINENV (SR9111): THE ordered list both faces call
        Some(Grab::Drag(d)) => {
            st.drag = Some(d);
            return Some(Pressed::Taken(true));
        }
        Some(Grab::Pick(r)) => {
            st.drag = None;
            return Some(r.map_or_else(Pressed::Refused, |()| Pressed::Taken(true)));
        }
        None => {}
    }
    let dropped = st.drag.take().is_some();
    let (sel, set, ph) = (ed.selection, ed.set.clone(), ed.playhead);
    let (roll, all) = (st.roll_tool, st.ripple_all);
    st.drag = Drag::begin_with(ed, l, x, y, shift, view::press_nosnap(alt, st.snap_off), slip).map(|d| d.rolled(ed, roll)).map(|d| d.synced(all)); // STRIAROLLMORE (SR954) / STRIARIPPLETHREE (SR9034)
    let scrub = match st.drag.filter(|d| d.kind == DragKind::Scrub) {
        Some(mut d) => { // STRIARULERPRESSSNAP (SR10028): the press seeks the Scrub drag's snapped tick, as the first move would
            d.update(ed, x, y);
            st.drag = Some(d);
            ed.seek(d.scrub_tick().unwrap_or(d.origin_tick));
            true
        }
        None => false,
    };
    Some(Pressed::Began(Began { dropped, sel, set, ph, scrub }))
}

/// A click: a latched meter, a track header (the `target` word), a transition widget, then the ruler / a clip / an empty
/// track spot (the host face's order). `None`: not a click.
pub fn click(input: &Input, st: &mut State, ed: &mut EditorState, at: &At) -> Option<Clicked> {
    let Input::Click { x, y } = *input else { return None };
    let l = at.layout;
    if let Some(k) = at.meter {
        return Some(Clicked::Meter(k));
    }
    if let Some(w) = header_word(st, ed, l, x, y) { // STRIATRACKSTHREE (SR9038): a header names the target
        if let Some(r) = ed.verb(&w) {
            return Some(Clicked::Target(w, r));
        }
    }
    if let Some(r) = pick_transition(st, ed, l, x, y) {
        return Some(Clicked::Picked(r));
    }
    match l.hit(&ed.timeline, x, y) {
        Hit::Ruler(t) => {
            let t = ruler_click_tick(st, ed, l, x, y, t);
            ed.seek(t);
        }
        Hit::Clip(row, idx, t) => {
            ed.seek(t);
            let _ = ed.select(row, idx);
        }
        Hit::Track(_, t) => {
            ed.seek(t);
            ed.deselect();
        }
        Hit::None => return Some(Clicked::Missed),
    }
    Some(Clicked::Seeked)
}

/// The source drag at `(x, y)` (a live drag dropped uncommitted): `true` begun; `false` with nothing loaded or off the
/// source. Every source drag starts as no bin carry (STRIABINDRAGCANCELMARKS SR10039). Shift inserts, Alt turns snap off.
pub fn begin_source(st: &mut State, ed: &EditorState, l: Layout, x: f64, y: f64, mods: Mods) -> bool {
    st.bin_carried = false;
    match Drag::begin_source(ed, l, x, y, mods.held(keys::SHIFT), mods.held(keys::ALT)) {
        Some(d) => {
            st.drag = Some(d);
            true
        }
        None => false,
    }
}

/// A press or click on a transition's widget selects it (any live drag dropped): `Some(the selection's result)`; anywhere
/// else the transition selection goes (`None`).
fn pick_transition(st: &mut State, ed: &mut EditorState, l: Layout, x: f64, y: f64) -> Option<Result<(), EditError>> {
    match l.transition_at(&ed.timeline, x, y) {
        Some((t, i)) => {
            st.drag = None;
            Some(ed.select_transition(t, i))
        }
        None => {
            ed.transition = None;
            None
        }
    }
}

/// STRIATRACKSTHREE (SR9038): the target word a click on a header names: `target off` on the target row, else `target V<n>`
/// / `target A<n>`; `None` with the column off or off it.
fn header_word(st: &State, ed: &EditorState, l: Layout, x: f64, y: f64) -> Option<String> {
    if !st.headers {
        return None;
    }
    let row = l.header_at(x, y)?;
    let tl = &ed.timeline;
    Some(match ed.target == Some(row) {
        true => String::from("target off"),
        false => format!("target {}{}", if tl.tracks.get(row)?.kind == Kind::Video { 'V' } else { 'A' }, tl.track_number(row)?),
    })
}

/// STRIARULERCLICKSNAP (SR9965): a bare ruler click's tick snaps as the ruler scrub does; a button surface's ruler press
/// was a Scrub drag whose release snapped already, so a click reaching here there stays raw.
fn ruler_click_tick(st: &State, ed: &EditorState, l: Layout, x: f64, y: f64, t: i64) -> i64 {
    if st.buttons {
        return t;
    }
    let Some(mut d) = Drag::hit_with(ed, l, x, y, false, view::press_nosnap(false, st.snap_off), false) else { return t };
    d.update(ed, x, y);
    d.scrub_tick().unwrap_or(t)
}

// ---- STRIAFACECORE (LEDGER SR1304): the key road's tests, driven over `keys::ROWS` (named tail block) ----
// Generic over the table: no test names a key by its word, so a ruling that rebinds a row (STRIAKEYRULINGS) moves no test.
#[cfg(test)]
mod facecore_tests {
    use super::*;
    use alloc::vec;

    fn host(name: &str) -> Input<'_> {
        Input::Key(KeyIn::Host { name, text: name.chars().count() == 1 })
    }

    /// Every host spelling of every row fires, through `word`, the word the face's lookup gave before (`Face::bound`
    /// with no overlay over the built-in table: the first KEYS pair naming the spelling); the wrong channel takes nothing.
    #[test]
    fn facecore_host_word_every_row() {
        let none = Keymap::default();
        let mut n = 0;
        for r in keys::ROWS {
            for &h in r.host {
                let before = KEYS.iter().find(|(k, _)| *k == h).map(|&(_, a)| a);
                assert!(before.is_some(), "{h:?}");
                assert_eq!(word(&host(h), &none, KEYS), before, "{h:?}");
                let wrong = Input::Key(KeyIn::Host { name: h, text: h.chars().count() != 1 });
                assert_eq!(word(&wrong, &none, KEYS), None, "{h:?} on the wrong channel");
                n += 1;
            }
        }
        assert_eq!(n, keys::HOST_LEN);
    }

    /// Every row the ring can deliver fires its row's word through `word` unless the row is host-only (the ring door), and
    /// a ring key says its modifiers are unknown; a host spelling says its own.
    #[test]
    fn facecore_ring_word_every_row() {
        let mut n = 0;
        for r in keys::ROWS {
            let Some(b) = keys::ring_byte(r.key, r.mods) else { continue };
            let k = KeyIn::Ring(b);
            let want = keys::ring_row(b).filter(|r| r.faces != keys::Faces::Host).map(|r| r.verb); // ONEKEYSKERNEL (SR10254): the ring door's rule, host-only rows none (was: ring_row's verb, is_some for every row)
            assert_eq!(word(&Input::Key(k), &Keymap::default(), KEYS), want, "{b:#04x}");
            assert_eq!(word(&Input::Key(k), &Keymap::default(), KEYS).is_some(), r.faces != keys::Faces::Host, "{b:#04x}");
            assert_eq!(k.mods(), Mods::Unknown);
            n += 1;
        }
        assert!(n > 0);
        for r in keys::ROWS {
            for &h in r.host {
                let m = keys::parse_host(h).map_or(0, |(_, m)| m);
                assert_eq!(KeyIn::Host { name: h, text: h.chars().count() == 1 }.mods(), Mods::Known(m), "{h:?}");
            }
        }
        assert_eq!(KeyIn::Host { name: "Ctrl+z", text: false }.mods(), Mods::Known(keys::CTRL));
    }

    /// The overlay's entry wins over the table; `None` there unbinds the key; a key it does not name falls to the table.
    #[test]
    fn facecore_overlay() {
        let ones: Vec<(&str, &'static str)> = KEYS.iter().copied().filter(|(k, _)| k.chars().count() == 1).collect();
        let (k0, v0) = ones[0];
        let (k1, _) = *ones.iter().find(|(k, _)| *k != k0).unwrap();
        let v1 = KEYS.iter().map(|&(_, a)| a).find(|a| *a != v0).unwrap();
        let rebound = Keymap::from_pairs(vec![(k0.to_string(), Some(v1))]);
        assert_eq!(word(&host(k0), &rebound, KEYS), Some(v1));
        assert_eq!(rebound.lookup(k0), Some(Some(v1)));
        let unbound = Keymap::from_pairs(vec![(k0.to_string(), None)]);
        assert_eq!(word(&host(k0), &unbound, KEYS), None);
        assert_eq!(word(&host(k1), &unbound, KEYS), word(&host(k1), &Keymap::default(), KEYS));
        assert_eq!(unbound.lookup(k1), None);
    }

    /// Every word a host row fires is taken by a road; the help shown turns every one into a dismiss; the transport,
    /// stop and cancel words take their own roads, the editor's words the editor's dispatch, the rest the word road.
    #[test]
    fn facecore_route_every_row() {
        let mut seen = vec![];
        for r in keys::ROWS.iter().filter(|r| !r.host.is_empty()) {
            let got = route(r.verb, false).unwrap_or_else(|| panic!("{} not taken", r.verb));
            assert_eq!(route(r.verb, true), Some(Route::Dismiss), "{}", r.verb);
            let want = match r.verb {
                v if v == "help" => Route::Verb(v),
                v if entry_text(v).is_some() => Route::Entry(entry_text(v).unwrap()),
                v if VERBS.contains(&v) || slipslide_word(v).is_some() || v.starts_with("crop-") || toptail_key(v) || swap_sync_key(v) || matches!(v, "pip key" | "pip unkey" | "close-gaps sync") => Route::Verb(v),
                v if v.starts_with("shuttle") => Route::Shuttle(v),
                "stop" => Route::Stop,
                "cancel" => Route::Cancel,
                v => Route::Editor(v),
            };
            assert_eq!(got, want, "{}", r.verb);
            let tag = core::mem::discriminant(&got);
            if !seen.contains(&tag) {
                seen.push(tag);
            }
        }
        for want in [Route::Verb("help"), Route::Shuttle("shuttle+"), Route::Stop, Route::Editor("mark-in"), Route::Cancel] {
            assert!(seen.contains(&core::mem::discriminant(&want)), "{want:?} reached by no row");
        }
        assert_eq!(route("enter", false), Some(Route::Entry(String::new())));
        assert_eq!(route("enter title", false), Some(Route::Entry("title ".to_string())));
        assert_eq!(route("no-such-face-word", false), None);
        assert_eq!(route("no-such-face-word", true), Some(Route::Dismiss));
    }

    /// The transport roads ask for the sound to follow; no other road asks for an effect (every Effect variant produced).
    #[test]
    fn facecore_effects() {
        assert_eq!(route("shuttle+", false).unwrap().effects(), &[Effect::Sound]);
        assert_eq!(route("shuttle-", false).unwrap().effects(), &[Effect::Sound]);
        assert_eq!(route("stop", false).unwrap().effects(), &[Effect::Sound]);
        for r in [Route::Dismiss, Route::Verb("help"), Route::Entry(String::new()), Route::Editor("mark-in"), Route::Cancel] {
            assert!(r.effects().is_empty(), "{r:?}");
        }
    }

    /// The key map's refusals and their text (core::fmt).
    #[test]
    fn facecore_keymap_refusals() {
        let e = parse_keymap("q no-such-face-word").unwrap_err();
        assert_eq!(e, KeymapError::UnknownAction { line: 1, word: "no-such-face-word".to_string() });
        assert_eq!(format!("{e}"), "keys: line 1: unknown action \"no-such-face-word\"");
        assert_eq!(format!("{}", parse_keymap("q play;q play").unwrap_err()), "keys: line 2: \"q\" is bound twice");
        assert_eq!(format!("{}", parse_keymap("# c\nq").unwrap_err()), "keys: line 2: \"q\" names no action");
        let help: Vec<&str> = KEYS.iter().filter(|(_, a)| *a == "help").map(|&(k, _)| k).collect();
        let off: String = help.iter().map(|k| format!("{} {};", if *k == " " { "Space" } else { k }, KEYMAP_UNBIND)).collect();
        assert_eq!(parse_keymap(&off), Err(KeymapError::HelpUnbound));
        assert_eq!(format!("{}", KeymapError::HelpUnbound), "keys: no key shows the help");
        let map = parse_keymap("q play").unwrap();
        assert_eq!(map, Keymap::from_pairs(vec![("q".to_string(), Some("play"))]));
        assert_eq!(help_rows_with(&Keymap::default()), help_rows());
    }

    /// The input seam: a key from each door.
    #[test]
    fn facecore_input_seam() {
        let r = keys::ROWS.iter().find(|r| keys::ring_byte(r.key, r.mods).is_some() && !r.host.is_empty()).unwrap();
        let b = keys::ring_byte(r.key, r.mods).unwrap();
        let ring = Input::Key(KeyIn::Ring(b));
        assert_eq!(word(&ring, &Keymap::default(), KEYS), Some(r.verb));
        assert!(matches!(ring, Input::Key(k) if k.mods() == Mods::Unknown));
        assert!(word(&host(r.host[0]), &Keymap::default(), KEYS).is_some());
    }
}

// ---- STRIAFACEPRESS (LEDGER SR1306): the press and click order's tests (named tail block) ----
// `PRESS_ORDER` is the ONE written form of the press order (the host face's `Face::press` at 79eb80c59, nle_face.rs:422-441):
// the reference walker below tries the regions in that order and `press` must answer as it does at every swept pixel.
#[cfg(test)]
mod facepress_tests {
    use super::*;
    use crate::view::{Role, ROW_LADDER};
    use crate::{Clip, SourceId, Timeline, TransitionKind};
    use alloc::vec;

    /// The face's pressable regions.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Region { SnapBadge, GradeSlider, TrackGain, Meter, Source, Edge, Pick, Envelope, Opacity, Header, Grab, Begin }

    /// THE press order (precedence, first wins), derived from the host face's `Face::press`.
    const PRESS_ORDER: [Region; 12] = [Region::SnapBadge, Region::GradeSlider, Region::TrackGain, Region::Meter, Region::Source, Region::Edge, Region::Pick, Region::Envelope, Region::Opacity, Region::Header, Region::Grab, Region::Begin];

    pub(super) struct NoPeaks;
    impl view::PeakSource for NoPeaks {
        fn peaks(&self, _src: SourceId) -> Option<&view::Peaks> {
            None
        }
        fn gain_q16(&self, _cdb: i32) -> i64 {
            1 << 16
        }
    }

    /// NLE1's fixture (stria nle_face.rs `synth_fixture`'s timeline): 25 fps, V1 + A1, A[13,23)@0, B[0,10)@10, A[23,33)@25.
    pub(super) fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        tl
    }

    /// The host face's geometry at 320x160 (`Face::layout`: one Surface; the state's anchored view, row step and first row).
    pub(super) fn layout(ed: &EditorState, st: &State) -> Layout {
        Layout::of_role(Role::Whole, 320, 160, ed).anchor(st.view, ed.playhead).with_headers(st.headers, ed).with_rows(Role::Whole, ROW_LADDER[st.row_step.min(ROW_LADDER.len() - 1)]).with_row0(st.row0)
    }

    /// One scene: the editor state, the face state and a latched meter rect (`x0, y0, x1, y1`), if any.
    pub(super) struct Scene {
        pub(super) ed: EditorState,
        pub(super) st: State,
        pub(super) meter: Option<(f64, f64, f64, f64)>,
        pub(super) split: bool,
    }

    pub(super) fn scenes() -> Vec<Scene> {
        let mut out = vec![];
        let plain = |f: &dyn Fn(&mut EditorState, &mut State)| {
            let mut ed = EditorState::new(fixture());
            let mut st = State::default();
            f(&mut ed, &mut st);
            Scene { ed, st, meter: None, split: true }
        };
        out.push(plain(&|ed, _| {
            ed.select(0, 1).unwrap();
            ed.timeline.tracks[1].gain_cdb = -600; // a painted gain badge on A1
        }));
        out.push(plain(&|ed, _| {
            ed.timeline = ed.timeline.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
            ed.select(1, 2).unwrap();
            ed.seek(28);
            let _ = ed.verb("env");
        }));
        out.push(plain(&|ed, _| {
            ed.select(0, 2).unwrap();
            ed.seek(28);
            let _ = ed.verb("opacity-key");
        }));
        out.push(plain(&|ed, st| {
            st.headers = true;
            ed.select(0, 0).unwrap();
        }));
        out.push(plain(&|ed, st| {
            st.snap_off = true;
            ed.select(0, 1).unwrap();
        }));
        out.push(plain(&|ed, st| {
            st.grade_slider.ch = Some(0);
            ed.select(0, 2).unwrap();
        }));
        let mut m = plain(&|ed, _| ed.select(0, 1).unwrap());
        m.meter = Some((200.0, 84.0, 240.0, 130.0));
        out.push(m);
        let mut src = plain(&|ed, _| {
            ed.load_source(SourceId(0), &[Kind::Video, Kind::Audio]).unwrap();
        });
        src.split = false;
        out.push(src);
        out.push(plain(&|ed, _| { // STRIAFACEDRAG (SR1308): a 4-tick audio crossfade on A1's cut at 10 (striaxfadethree's), unselected
            ed.select(1, 1).unwrap();
            assert!(matches!(ed.verb("xfade 4"), Some(Ok(()))));
            ed.deselect();
        }));
        out
    }

    pub(super) fn at_of<'a>(sc: &Scene, p: &'a NoPeaks, l: Layout, x: f64, y: f64) -> At<'a> {
        let meter = sc.meter.filter(|r| x >= r.0 && x < r.2 && y >= r.1 && y < r.3).map(|_| None);
        At { layout: l, peaks: p, split: sc.split, meter }
    }

    /// Region `r`'s own claim on a press (its view call and its writes), `None` when it declines (with its decline's write).
    fn claim(r: Region, st: &mut State, ed: &mut EditorState, at: &At, x: f64, y: f64, m: Mods) -> Option<Pressed> {
        let l = at.layout;
        let (shift, alt, slip) = (m.held(keys::SHIFT), m.held(keys::ALT), m.held(keys::CTRL) || m.held(keys::META));
        match r {
            Region::SnapBadge => (st.snap_off && view::snap_badge_hit(&l, x, y)).then(|| {
                st.drag = None;
                Pressed::Verb("snap")
            }),
            Region::GradeSlider => {
                let d = view::GradeDrag::begin(ed, l, x, y, st.grade_slider.ch.filter(|_| !(shift || slip))?)?;
                st.drag = None;
                st.grade_slider.drag = Some(d);
                Some(Pressed::Taken(true))
            }
            Region::TrackGain => Drag::begin_track_gain(ed, l, x, y, shift, slip).map(|d| {
                st.drag = Some(d);
                Pressed::Taken(true)
            }),
            Region::Meter => at.meter.map(|_| Pressed::Taken(false)),
            Region::Source => (!at.split && ed.source.is_some() && x >= 0.0 && y >= 0.0 && x < l.w as f64 && y < l.ruler_y as f64 && begin_source(st, ed, l, x, y, m)).then_some(Pressed::Taken(true)),
            Region::Edge => Drag::begin_transition_edge(ed, l, x, y, view::press_nosnap(alt, st.snap_off)).or_else(|| Drag::begin_xfade_edge(ed, l, x, y, alt)).map(|d| {
                st.drag = Some(d);
                Pressed::Taken(true)
            }),
            Region::Pick => pick_transition(st, ed, l, x, y).map(|r| r.map_or_else(Pressed::Refused, |()| Pressed::Taken(true))),
            Region::Envelope | Region::Opacity => {
                if shift || slip {
                    return None;
                }
                let mut d = if r == Region::Envelope { Drag::begin_gain_env(ed, l, x, y) } else { Drag::begin_opacity_key(ed, l, x, y) }?;
                d.snap = !alt;
                st.drag = Some(d);
                Some(Pressed::Taken(true))
            }
            Region::Header => {
                let row = l.header_at(x, y).filter(|_| st.headers)?;
                st.track_grab = Some(row);
                Some(Pressed::Taken(st.drag.take().is_some()))
            }
            Region::Grab => match Drag::begin_grab(ed, l, x, y, shift, alt, slip)? {
                Grab::Drag(d) => {
                    st.drag = Some(d);
                    Some(Pressed::Taken(true))
                }
                Grab::Pick(r) => {
                    st.drag = None;
                    Some(r.map_or_else(Pressed::Refused, |()| Pressed::Taken(true)))
                }
            },
            Region::Begin => {
                let dropped = st.drag.take().is_some();
                let (sel, set, ph) = (ed.selection, ed.set.clone(), ed.playhead);
                st.drag = Drag::begin_with(ed, l, x, y, shift, view::press_nosnap(alt, st.snap_off), slip).map(|d| d.rolled(ed, st.roll_tool)).map(|d| d.synced(st.ripple_all));
                let scrub = match st.drag.filter(|d| d.kind == DragKind::Scrub) {
                    Some(mut d) => {
                        d.update(ed, x, y);
                        st.drag = Some(d);
                        ed.seek(d.scrub_tick().unwrap_or(d.origin_tick));
                        true
                    }
                    None => false,
                };
                Some(Pressed::Began(Began { dropped, sel, set, ph, scrub }))
            }
        }
    }

    /// The reference: the press's opening writes, then `PRESS_ORDER` walked (the magnets before the first region after the
    /// badge), the first region that claims answering. Returns the answering region too.
    fn reference(st: &mut State, ed: &mut EditorState, at: &At, x: f64, y: f64, m: Mods) -> (Region, Pressed) {
        st.buttons = true;
        st.track_grab = None;
        st.pointer = Some((x, y));
        let mut magnets = false;
        for r in PRESS_ORDER {
            if r != Region::SnapBadge && !magnets {
                magnets = true;
                ed.magnets = if view::press_nosnap(m.held(keys::ALT), st.snap_off) { Vec::new() } else { view::magnets_of(ed, at.peaks) };
            }
            if let Some(p) = claim(r, st, ed, at, x, y, m) {
                return (r, p);
            }
        }
        unreachable!("Begin always answers")
    }

    pub(super) fn sweep(mut f: impl FnMut(&Scene, f64, f64)) {
        for sc in scenes() {
            for yi in 0..80 {
                for xi in 0..320 {
                    f(&sc, xi as f64 + 0.5, (yi * 2) as f64 + 0.5);
                }
            }
        }
    }

    fn press_on(sc: &Scene, x: f64, y: f64, m: Mods) -> (Option<Pressed>, State, EditorState) {
        let (mut st, mut ed) = (sc.st, sc.ed.clone());
        let p = NoPeaks;
        let at = at_of(sc, &p, layout(&ed, &st), x, y);
        let r = press(&Input::Press { x, y, mods: m }, &mut st, &mut ed, &at);
        (r, st, ed)
    }

    /// The press order: at every swept pixel of every scene `press` answers as the reference walking `PRESS_ORDER` does
    /// (result, face state and editor state); every region but `Grab` answers somewhere (`Drag::begin_grab`'s members are
    /// all tried earlier in the host's order, so the shared list's own arms are shadowed on this face); and every region but
    /// the source band and the header column (areas no later region reaches) wins somewhere over a later claimant, so a
    /// reorder of `press` goes red there.
    #[test]
    fn facepress_order_table() {
        let p = NoPeaks;
        let mut won: Vec<Region> = vec![];
        let mut beat: Vec<Region> = vec![];
        let mut xfade = false;
        sweep(|sc, x, y| {
            let m = Mods::Known(0);
            let (got, gst, ged) = press_on(sc, x, y, m);
            xfade |= got == Some(Pressed::Taken(true)) && matches!(gst.drag.map(|d| d.kind), Some(DragKind::XfadeIn | DragKind::XfadeOut)); // STRIAFACEDRAG (SR1308): the crossfade scene reaches the edge arm
            let (mut st, mut ed) = (sc.st, sc.ed.clone());
            let at = at_of(sc, &p, layout(&ed, &st), x, y);
            let (r, want) = reference(&mut st, &mut ed, &at, x, y, m);
            assert_eq!(got, Some(want), "({x}, {y}) {r:?}");
            assert_eq!((gst, ged), (st, ed), "({x}, {y}) {r:?}");
            if !won.contains(&r) {
                won.push(r);
            }
            // Another region later in the order claims this point too (`Begin` when it begins a drag): the winner beat it.
            let i = PRESS_ORDER.iter().position(|&q| q == r).unwrap();
            let later = PRESS_ORDER[i + 1..].iter().any(|&q| {
                let (mut st, mut ed) = (sc.st, sc.ed.clone());
                st.pointer = Some((x, y));
                let at = at_of(sc, &p, layout(&ed, &st), x, y);
                claim(q, &mut st, &mut ed, &at, x, y, m).is_some() && (q != Region::Begin || st.drag.is_some())
            });
            if later && !beat.contains(&r) {
                beat.push(r);
            }
        });
        for r in PRESS_ORDER {
            assert_eq!(won.contains(&r), r != Region::Grab, "{r:?} answering: {won:?}");
        }
        assert!(xfade, "a swept press begins a crossfade edge drag");
        for r in PRESS_ORDER.into_iter().filter(|r| !matches!(r, Region::Source | Region::Header | Region::Grab | Region::Begin)) {
            assert!(beat.contains(&r), "{r:?} overlaps no later region: {beat:?}");
        }
    }

    /// A press whose modifiers are unknown (the UnaOS ring) takes the unmodified road at every swept pixel; Shift, Alt and
    /// Ctrl each take a different road somewhere (the modified roads the ring never takes).
    #[test]
    fn facepress_unknown_mods() {
        let mut differs = [false; 3];
        sweep(|sc, x, y| {
            let plain = press_on(sc, x, y, Mods::Known(0));
            assert_eq!(press_on(sc, x, y, Mods::Unknown), plain, "({x}, {y})");
            for (i, bit) in [keys::SHIFT, keys::ALT, keys::CTRL].into_iter().enumerate() {
                if !differs[i] && press_on(sc, x, y, Mods::Known(bit)) != plain {
                    differs[i] = true;
                }
            }
        });
        assert_eq!(differs, [true; 3]);
    }

    fn drive(ed: &mut EditorState, st: &mut State, (x, y): (f64, f64), to: (f64, f64)) -> Drag {
        let p = NoPeaks;
        let at = At { layout: layout(ed, st), peaks: &p, split: true, meter: None };
        assert!(matches!(press(&Input::Press { x, y, mods: Mods::Known(0) }, st, ed, &at), Some(Pressed::Began(_) | Pressed::Taken(true))));
        let mut d = st.drag.expect("a drag began");
        let kind = d.kind;
        d.update(ed, to.0, to.1);
        assert_eq!(d.kind, kind);
        d
    }

    /// Host `nle2b_drag_trim_is_one_trim` (stria nle_face.rs:842), its numbers: a press at (81, 100) on the selected B's
    /// in handle is TrimIn; moved to 105 and committed it is `trim_in(0, 1, 3)`, undo 1, playhead 0, selection (0, 1).
    #[test]
    fn facepress_drag_trim_as_host() {
        let tl0 = fixture();
        let (mut ed, mut st) = (EditorState::new(tl0.clone()), State::default());
        ed.select(0, 1).unwrap();
        let d = drive(&mut ed, &mut st, (81.0, 100.0), (105.0, 100.0));
        assert_eq!(d.kind, DragKind::TrimIn);
        assert_eq!(ed.timeline, tl0, "nothing commits per move");
        d.finish(&mut ed).unwrap();
        assert_eq!(ed.timeline, tl0.trim_in(0, 1, 3).unwrap());
        assert_eq!((ed.undo_depth(), ed.playhead, ed.selection), (1, 0, Some((0, 1))));
    }

    /// Host `nle2b_drag_move_is_move_clip` (:874), its numbers: a press on A[23,33)@25 selects (0, 2) and is a Move; +32 /
    /// +40 px is (delta 4, track 0); committed it is `move_clip(0, 2, 0, 29)`, the selected clip A[23,33)@29, undo 1.
    #[test]
    fn facepress_drag_move_as_host() {
        let tl0 = fixture();
        let (mut ed, mut st) = (EditorState::new(tl0.clone()), State::default());
        let (x, y) = layout(&ed, &st).point(0, 28);
        let d = drive(&mut ed, &mut st, (x, y), (x + 32.0, y + 40.0));
        assert_eq!((d.kind, ed.selection), (DragKind::Move, Some((0, 2))));
        assert_eq!((d.delta, d.to_track), (4, 0));
        d.finish(&mut ed).unwrap();
        assert_eq!(ed.timeline, tl0.move_clip(0, 2, 0, 29).unwrap());
        assert_eq!(ed.selected(), Some(Clip::new(SourceId(0), 23, 33, 29)));
        assert_eq!(ed.undo_depth(), 1);
    }

    /// Host `nletransitionface_right_edge_drag_is_one_set_dur` (:2446), its numbers: on a 4-tick dissolve at V1's cut 10 a
    /// press at (110, 113) is TransitionOut and selects (0, 0); at 134 it is (delta 3, no guide); committed it is
    /// `add_transition(0, 10, Dissolve, 7)`, the transition (0, 0), undo 1; undo restores.
    #[test]
    fn facepress_drag_transition_edge_as_host() {
        let tl0 = fixture().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let (mut ed, mut st) = (EditorState::new(tl0.clone()), State::default());
        let d = drive(&mut ed, &mut st, (110.0, 113.0), (134.0, 113.0));
        assert_eq!((d.kind, ed.transition), (DragKind::TransitionOut, Some((0, 0))));
        assert_eq!((d.delta, d.guide), (3, None));
        assert_eq!(ed.timeline, tl0, "a move commits nothing");
        d.finish(&mut ed).unwrap();
        assert_eq!(ed.timeline, tl0.add_transition(0, 10, TransitionKind::Dissolve, 7).unwrap());
        assert_eq!((ed.transition, ed.undo_depth()), (Some((0, 0)), 1));
        assert!(ed.undo());
        assert_eq!(ed.timeline, tl0);
    }

    fn click_on(ed: &mut EditorState, st: &mut State, x: f64, y: f64, meter: Option<Option<usize>>) -> Option<Clicked> {
        let p = NoPeaks;
        let at = At { layout: layout(ed, st), peaks: &p, split: true, meter };
        click(&Input::Click { x, y }, st, ed, &at)
    }

    /// The click order: a latched meter first, then a header names the target, a transition widget is picked, the ruler /
    /// a clip / an empty track spot seek (a clip selected, the selection cleared), and nothing under the click is missed;
    /// a seek sounds its frame (`Scrub(i64::MIN)`), no other click does.
    #[test]
    fn facepress_click_order() {
        let tl = fixture().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let (mut ed, mut st) = (EditorState::new(tl), State::default());
        let l = layout(&ed, &st);
        let (cx, cy) = l.point(0, 28);
        assert_eq!(click_on(&mut ed, &mut st, cx, cy, Some(Some(1))), Some(Clicked::Meter(Some(1))), "the meter latch is first");
        assert_eq!(ed.selection, None);
        let got = click_on(&mut ed, &mut st, cx, cy, None).unwrap();
        assert_eq!((got.clone(), ed.selection, ed.playhead), (Clicked::Seeked, Some((0, 2)), 28));
        assert_eq!(got.effect(), Some(Effect::Scrub(i64::MIN)));
        assert_eq!(click_on(&mut ed, &mut st, 100.0, 113.0, None), Some(Clicked::Picked(Ok(()))));
        assert_eq!(ed.transition, Some((0, 0)));
        let (tx, ty) = l.point(0, 22); // V1's gap 20..25
        assert_eq!(click_on(&mut ed, &mut st, tx, ty, None), Some(Clicked::Seeked));
        assert_eq!((ed.selection, ed.playhead, ed.transition), (None, 22, None));
        let ry = l.ruler_y as f64 + 1.0;
        assert_eq!(click_on(&mut ed, &mut st, l.point(0, 5).0, ry, None), Some(Clicked::Seeked));
        assert_eq!(ed.playhead, 5);
        st.headers = true;
        let lh = layout(&ed, &st);
        let (hx, hy) = (1.0, lh.point(0, 0).1);
        assert_eq!(lh.header_at(hx, hy), Some(0));
        let got = click_on(&mut ed, &mut st, hx, hy, None).unwrap();
        assert!(matches!(&got, Clicked::Target(w, Ok(())) if w == "target V1"), "{got:?}");
        assert_eq!((ed.target, got.effect()), (Some(0), None));
        assert!(matches!(click_on(&mut ed, &mut st, hx, hy, None), Some(Clicked::Target(w, Ok(()))) if w == "target off"));
        assert_eq!(ed.target, None);
        st.headers = false;
        let missed = (0..160).flat_map(|y| (0..320).map(move |x| (x as f64 + 0.5, y as f64 + 0.5))).find(|&(x, y)| matches!(l.hit(&ed.timeline, x, y), Hit::None) && l.transition_at(&ed.timeline, x, y).is_none());
        let (mx, my) = missed.expect("a point over nothing");
        assert_eq!(click_on(&mut ed, &mut st, mx, my, None), Some(Clicked::Missed));
    }

    /// The input seam's pointer doors: a ring press carries `Mods::Unknown` and holds no modifier; neither pointer input is
    /// a key word, a press is no click and a click no press.
    #[test]
    fn facepress_input_seam() {
        let ring = Input::Press { x: 1.0, y: 2.0, mods: Mods::Unknown };
        assert!([keys::CTRL, keys::ALT, keys::SHIFT, keys::META].iter().all(|&b| !Mods::Unknown.held(b)));
        assert!(Mods::Known(keys::SHIFT).held(keys::SHIFT) && !Mods::Known(keys::SHIFT).held(keys::ALT));
        let tap = Input::Click { x: 1.0, y: 2.0 };
        assert_eq!(word(&ring, &Keymap::default(), KEYS), None);
        assert_eq!(word(&tap, &Keymap::default(), KEYS), None);
        let (mut st, mut ed) = (State::default(), EditorState::new(fixture()));
        let p = NoPeaks;
        let at = At { layout: layout(&ed, &st), peaks: &p, split: true, meter: None };
        assert_eq!(click(&ring, &mut st, &mut ed, &at), None);
        assert_eq!(press(&tap, &mut st, &mut ed, &at), None);
        assert_eq!(st, State::default());
    }
}
// ---- ONEKEYSKERNEL (LEDGER SR10254): the on-UnaOS face's door and help, read from the ONE table (named tail block) ----
// The kernel Player's EDL mode (vplay.rs) held its own byte table (EDIT_KEYS), its own help rows and a "H then a digit"
// count undo. It now runs this module's key road: a ring byte -> [`word`] (its `KeyIn::Ring` arm reads
// [`ring_word_row`], the ONE ring door), the help toggle / dismiss -> [`route`], the help rows -> [`ring_help_rows`] over
// the existing [`keys::help_rows`]. The door answers the rows the table says the on-UnaOS face answers: a
// [`keys::Faces::Host`] row (the host face alone) has no key on the ring even when its byte arrives (Ctrl+s, Ctrl+g, ..; Escape and Ctrl+Return are Both since STRIAWORDROAD C SR1347).
// Which bytes ARRIVE is the platform's fact (the kernel's keyboard fold; Home / End send none yet): the face hands it in.

/// The row the ring door answers for a ring byte: [`keys::ring_row`]'s row unless the table gives it to the host face alone.
fn ring_word_row(b: u8) -> Option<&'static keys::KeyRow> {
    keys::ring_row(b).filter(|r| r.faces != keys::Faces::Host)
}

/// A ring-deliverable row's key as the help names it (the host help's spellings): `Space`, the character, `Ctrl+<letter>`,
/// or the named key's GTK name ([`keys::NAMED`]: `Delete`, `BackSpace`, `Left`, `Page_Up`). `None`: no ring byte.
pub fn ring_label(r: &keys::KeyRow) -> Option<String> {
    keys::ring_byte(r.key, r.mods)?;
    Some(match (r.key, r.mods) {
        (keys::Key::Char(' '), 0) => "Space".to_string(),
        (keys::Key::Char(c), 0) => c.to_string(),
        (keys::Key::Char(c), keys::CTRL) => format!("Ctrl+{c}"),
        (keys::Key::Named(n), _) => keys::NAMED.iter().find(|x| x.0 == n)?.1.to_string(),
        _ => return None,
    })
}

/// The on-UnaOS face's help rows: `HelpTable::ring(arrives)`'s rows (the kernel Player's current call; STRIAKEYSDEFAULT
/// SR1312: the face should hold the table, [`HelpTable`], and read it per paint instead).
pub fn ring_help_rows(arrives: &dyn Fn(u8) -> bool) -> Vec<(String, &'static str)> {
    HelpTable::ring(arrives).rows
}

// ---- STRIAKEYSDEFAULT (LEDGER SR1312): ONE cached help table both faces hold (named tail block) ----
// The help's rows were rebuilt on every paint on both faces (the host's `paint_help` -> `help_rows_shown` ->
// `keys::help_rows`; the kernel's `help_over` -> `ring_help` -> `ring_help_rows`, ~1024 fold calls and the row scans under
// its EDIT lock). A face builds a [`HelpTable`] once from its key table and the predicate "this key reaches this face" and
// holds it beside its [`State`]; it rebuilds it only when its key table or its predicate changes.

/// A face's help rows, built once: `(keys joined " / ", phrase)` per action, through the ONE builder [`keys::help_rows`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelpTable {
    rows: Vec<(String, &'static str)>,
    /// STRIAHOSTROADS N (SR1353): the `(key, word)` pairs the rows were built from (the host's spellings, the ring's labels),
    /// so `key-for` / `key-of` / `words` read the face's ONE key table, the one the help reads ([`HelpTable::keys`]).
    keys: Vec<(String, &'static str)>,
}

impl HelpTable {
    /// The host face's table over its key table (`KEYS`, or a keys file's): every spelling reaches the host.
    pub fn host<S: AsRef<str>>(keys: &[(S, &'static str)]) -> HelpTable {
        HelpTable { rows: keys::help_rows(keys), keys: keys.iter().map(|(k, a)| (String::from(k.as_ref()), *a)).collect() }
    }
    /// A ring face's table: `(ring_label, word)` of every [`keys::ROWS`] row the ring door answers for its byte and whose
    /// byte `arrives` (the face's fact: what its keyboard sends and its own door does not take first), in ROWS order, one
    /// row per word; then one `(<n>, reason)` row per reason the remaining `n` words have no key here
    /// ([`keys::no_ring_key`], a word counted under its strongest reason): the chord, the face's own door, then each
    /// performer in [`keys::HOST_PERFORMERS`] order.
    pub fn ring(arrives: &dyn Fn(u8) -> bool) -> HelpTable {
        let pairs: Vec<(String, &'static str)> = keys::ROWS
            .iter()
            .filter(|r| keys::no_ring_key(r, arrives).is_none())
            .filter_map(|r| Some((ring_label(r)?, r.verb)))
            .collect();
        let mut rows = keys::help_rows(&pairs);
        let mut why: Vec<(&'static str, keys::NoRingKey)> = Vec::new();
        for r in keys::ROWS {
            if pairs.iter().any(|p| p.1 == r.verb) {
                continue;
            }
            let Some(n) = keys::no_ring_key(r, arrives) else { continue };
            match why.iter_mut().find(|w| w.0 == r.verb) {
                Some(w) if n.strength() > w.1.strength() => w.1 = n,
                Some(_) => {}
                None => why.push((r.verb, n)),
            }
        }
        let mut order = alloc::vec![keys::NoRingKey::Chord, keys::NoRingKey::Taken];
        for p in keys::HOST_PERFORMERS {
            if !order.contains(&keys::NoRingKey::Performer(p.1)) {
                order.push(keys::NoRingKey::Performer(p.1));
            }
        }
        for n in order {
            let c = why.iter().filter(|w| w.1 == n).count();
            if c > 0 {
                rows.push((format!("{c}"), n.reason()));
            }
        }
        HelpTable { rows, keys: pairs }
    }
    /// The rows, read per paint.
    pub fn rows(&self) -> &[(String, &'static str)] {
        &self.rows
    }
    /// STRIAHOSTROADS N (SR1353): the face's key table, `(key, word)`: the host's spellings (its `KEYS` or keys file), the
    /// ring's labels (one per row the ring door answers and whose byte arrives).
    pub fn keys(&self) -> &[(String, &'static str)] {
        &self.keys
    }
}

/// STRIAKEYFORHELP (SR9889; moved from stria nle_face.rs by STRIAHOSTROADS N, SR1353): the labels of every key of `keys`
/// that fires `act`, in table order (a key with no label, an AppKit private character, is left out).
pub fn keys_for_in<'a, S: AsRef<str>>(keys: &'a [(S, &'static str)], act: &str) -> Vec<&'a str> {
    keys.iter().filter(|(_, a)| *a == act).filter_map(|(k, _)| keys::key_label(k.as_ref())).collect()
}

/// STRIAKEYFORHELP (SR9889; moved by SR1353): the word the key named `name` fires (its spelling or its label), if any.
pub fn action_of_in<S: AsRef<str>>(keys: &[(S, &'static str)], name: &str) -> Option<&'static str> {
    keys.iter().find(|(k, _)| k.as_ref() == name || keys::key_label(k.as_ref()) == Some(name)).map(|(_, a)| *a)
}

#[cfg(test)]
mod onekeyskernel_tests {
    use super::*;

    fn ring(b: u8) -> Option<&'static str> {
        word(&Input::Key(KeyIn::Ring(b)), &Keymap::default(), KEYS)
    }

    /// The door over every byte: ring_row's word minus the host-only rows; the 8 host-only rows that reach the ring get none
    /// (20 at 83c08902e; STRIAKEYSDEFAULT SR1312 made 13 Both and gave Ctrl+Return its byte).
    #[test]
    fn onekeyskernel_door_is_ring_row_minus_host() {
        let mut host_only = 0;
        for b in 0..=255u8 {
            let r = keys::ring_row(b);
            assert_eq!(ring(b), r.filter(|r| r.faces != keys::Faces::Host).map(|r| r.verb), "{b:#04x}");
            host_only += r.is_some_and(|r| r.faces == keys::Faces::Host) as usize;
        }
        assert_eq!(host_only, keys::HOST_PERFORMERS.len(), "host-only rows with a ring byte: one per HOST_PERFORMERS word");
        // the kernel Player's witness keys (player.rs `tests nle` keys leg): s ] u, then f
        assert_eq!([ring(b's'), ring(b']'), ring(b'u'), ring(b'f')], [Some("split"), Some("]"), Some("undo"), Some("size")]);
        assert_eq!(ring(0x1B), Some("cancel"), "Escape is Both (STRIAWORDROAD C SR1347; was the host's cancel, None on the ring)");
        assert_eq!(ring(0x8E), Some("enter"), "Ctrl+Return opens the entry line on both faces (STRIAWORDROAD C SR1347)");
    }

    /// R134 on the ring: h history, 1..6 grade, b / B nudge, Left / Right one frame; H and 7 nothing.
    #[test]
    fn onekeyskernel_r134_on_the_ring() {
        let want = [(b'h', "history"), (b'1', "bright-"), (b'2', "bright+"), (b'3', "contrast-"), (b'4', "contrast+"), (b'5', "sat-"), (b'6', "sat+"), (b'8', "opacity-"), (b'9', "opacity+"), (b'b', "nudge-"), (b'B', "nudge+"), (0x1D, "prev"), (0x1C, "next")];
        for (b, w) in want {
            assert_eq!(ring(b), Some(w), "{b:#04x}");
        }
        assert_eq!(ring(b'H'), None);
        assert_eq!(ring(b'7'), None);
    }

    /// Every help row comes from ROWS through help_rows; the reason rows count the words with no answered row (STRIAKEYSDEFAULT
    /// SR1312: one row per reason, was one sentence); a refused byte drops its row and raises the `Taken` count; with every
    /// byte arriving h, 1..6, b / B and Left / Right are listed, H nowhere.
    #[test]
    fn onekeyskernel_help_rows() {
        let all = ring_help_rows(&|_| true);
        let reason = |p: &str| keys::ROWS.iter().any(|r| keys::no_ring_key(r, &|_| true).is_some_and(|n| n.reason() == p)) || p == keys::NoRingKey::Taken.reason();
        let split = all.iter().position(|(_, p)| reason(p)).unwrap();
        let (body, tail) = all.split_at(split);
        assert!(tail.iter().all(|(_, p)| reason(p)), "the reason rows come last");
        let answered: Vec<&str> = keys::ROWS.iter().filter(|r| keys::ring_byte(r.key, r.mods).and_then(ring_word_row).is_some_and(|w| *w == **r)).map(|r| r.verb).collect();
        let mut distinct: Vec<&str> = Vec::new();
        for r in keys::ROWS {
            if !distinct.contains(&r.verb) {
                distinct.push(r.verb);
            }
        }
        let mut ans: Vec<&str> = Vec::new();
        for w in &answered {
            if !ans.contains(w) {
                ans.push(w);
            }
        }
        assert_eq!(body.len(), ans.len());
        let counted: usize = tail.iter().map(|(n, _)| n.parse::<usize>().unwrap()).sum();
        assert_eq!(counted, distinct.len() - ans.len(), "every word without a key here is counted once");
        for (k, p) in body {
            assert!(keys::HELP.iter().any(|h| h.1 == *p) || keys::ROWS.iter().any(|r| r.verb == *p), "{p}");
            assert!(!k.is_empty());
        }
        let has = |rows: &[(String, &str)], key: &str, w: &'static str| rows.iter().any(|(k, p)| *p == keys::help_phrase(w) && k.split(" / ").any(|x| x == key));
        for (k, w) in [("h", "history"), ("1", "bright-"), ("6", "sat+"), ("b", "nudge-"), ("B", "nudge+"), ("Left", "prev"), ("Right", "next"), ("Space", "play"), ("Delete", "delete"), ("BackSpace", "delete"), ("Ctrl+e", "clip-off"), ("?", "help")] {
            assert!(has(body, k, w), "{k} {w}");
        }
        assert!(!body.iter().any(|(k, _)| k.split(" / ").any(|x| x == "H")));
        let no_arrows = ring_help_rows(&|b| b != 0x1D && b != 0x1C);
        assert!(!has(&no_arrows, "Left", "prev") && !has(&no_arrows, "Right", "next"));
        let taken = |rows: &[(String, &str)]| rows.iter().find(|(_, p)| *p == keys::NoRingKey::Taken.reason()).map_or(0, |r| r.0.parse::<usize>().unwrap());
        assert_eq!(taken(&no_arrows), taken(&all) + 2, "prev / next have no other ring key: the face takes them");
    }
}
