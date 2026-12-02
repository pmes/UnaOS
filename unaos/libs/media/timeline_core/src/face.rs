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

use alloc::vec::Vec;
use alloc::{format, string::{String, ToString}};

use crate::keys;

/// The modifiers a key or a press arrived with: `Known` bits ([`keys::CTRL`], [`keys::ALT`], [`keys::SHIFT`],
/// [`keys::META`]) or `Unknown` (the UnaOS input ring carries no modifier field yet, plan A1: a ring byte says which key,
/// never which modifiers were held).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mods {
    Known(u8),
    Unknown,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    Key(KeyIn<'a>),
}

/// What a face asks the outside to do (the EFFECT seam): plain data, never performed inside the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The audio output follows the transport (the host face's `sync_audio`; the Player's mixer source on UnaOS).
    Sound,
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
/// else the first `table` row naming it. A ring byte: [`keys::ring_row`]'s word. At 4a a person's key map does NOT
/// reach the ring (the overlay and `table` are keyed by host spellings and the ring had none): owed FACECORE-RING-KEYMAP,
/// before STRIA.ELF takes this face.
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
        Input::Key(KeyIn::Ring(b)) => keys::ring_row(b).map(|r| r.verb),
    }
}

/// The road that answers `act` (a word [`word`] gave), in the face's order: the help shown dismisses; `help`; the entry
/// line; the face's word road (a [`VERBS`] word, a slip / slide / nudge / roll word, a `crop-` word, `pip key` /
/// `pip unkey`, a top / tail / extend word, a sync swap word); the transport; the editor's words; cancel. `None`: not taken.
pub fn route(act: &'static str, help_shown: bool) -> Option<Route> {
    if help_shown {
        return Some(Route::Dismiss);
    }
    if act == "help" {
        return Some(Route::Verb(act));
    }
    if let Some(t) = entry_text(act) {
        return Some(Route::Entry(t));
    }
    if VERBS.contains(&act) || slipslide_word(act).is_some() || act.starts_with("crop-") || matches!(act, "pip key" | "pip unkey") || toptail_key(act) || swap_sync_key(act) {
        return Some(Route::Verb(act));
    }
    Some(match act {
        "shuttle+" | "shuttle-" => Route::Shuttle(act),
        "stop" => Route::Stop,
        "mark-in" | "mark-out" | "home" | "end" | "nudge-" | "nudge+" | "mark in" | "mark out" | "mark clear" | "point prev" | "point next" => Route::Editor(act),
        "cancel" => Route::Cancel,
        _ => return None,
    })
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
    crate::editor::slipslide_word(v).or_else(|| { // STRIAKSLIP (LEDGER SR9002): the rule lives in timeline_core, THE dispatch calls it too
        let (word, rest) = match v.strip_prefix("nudge") { Some(r) => ("nudge", r), None => ("roll", v.strip_prefix("roll")?) }; // STRIANUDGE (SR855): and `nudge±[10]` -> `nudge <d>`; STRIAROLLKEYS (SR893): the roll words ride the same rewrite onto SR851's `roll <d>`
        crate::editor::slipslide_word(&format!("slip{rest}")).map(|w| format!("{word}{}", &w["slip".len()..])) // SR9837: host-only prefixes over the one step rule (the editor takes nudge± / roll± in its own arms)
    })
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

    /// Every row the ring can deliver fires its row's word through `word`, and a ring key says its modifiers are unknown;
    /// a host spelling says its own.
    #[test]
    fn facecore_ring_word_every_row() {
        let mut n = 0;
        for r in keys::ROWS {
            let Some(b) = keys::ring_byte(r.key, r.mods) else { continue };
            let k = KeyIn::Ring(b);
            assert_eq!(word(&Input::Key(k), &Keymap::default(), KEYS), keys::ring_row(b).map(|r| r.verb), "{b:#04x}");
            assert!(word(&Input::Key(k), &Keymap::default(), KEYS).is_some());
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
                v if VERBS.contains(&v) || slipslide_word(v).is_some() || v.starts_with("crop-") || toptail_key(v) || swap_sync_key(v) || matches!(v, "pip key" | "pip unkey") => Route::Verb(v),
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
