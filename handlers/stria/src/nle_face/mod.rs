// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor face (NLE2, LEDGER SR201): the model, the one painter and the bus service behind every native face.
//!
//! CHARTER: Stria — the non-linear editor's face model over `timeline_core` (shared-core, BP-handlers-4/-14).
//!
//! * [`EditorState`] (timeline_core's `editor` since NLE6 SR207, re-exported here): the timeline, the selected clip, the playhead, the zoom (px per tick) and the undo / redo stacks.
//!   Every edit is ONE of timeline_core's pure ops (`split`, `trim_in`, `trim_out`, `ripple_delete`) and goes through
//!   ONE `commit`: the op's returned `Timeline` replaces the current one, which goes on the undo stack (undo is the
//!   stack of returned values; there are no inverse ops). A refused edit leaves the state unchanged.
//! * [`Layout`]: ONE geometry (preview band on top, the ruler, one row per track) read by both [`paint`] and
//!   [`Layout::hit`], so a click lands on what was drawn.
//! * [`paint`]: the face's pixels, host-side, in the order the face's surface reads ([`PixelOrder`]): clips as
//!   reel-coloured rects named through `text_host` (optional: a golden paints without glyphs), the selected clip's
//!   outline and trim handles, the ruler, the playhead and the preview frame.
//! * [`preview`]: the frame at a tick is `stria::nle::render` of that one tick (no decoder or seek of its own).
//! * [`Face`] + [`serve`]: the bus side. The vessel's tetra tree (one `Surface` [`SURFACE`] and a row of buttons
//!   firing `SMessage::Input { target: SURFACE, text: <verb> }`) is evaluated by Quartzite's `eval_tetra` on AppKit and
//!   GTK; the surface's `BrowserClick` / `BrowserResize` and the buttons' verbs come in, `SurfaceBlit`s go out.
//! * [`Drag`] + [`KEYS`] (NLE2B, LEDGER SR208): the gestures. A `BrowserButton` press on a drawn trim handle or a clip
//!   body begins a drag, `BrowserMouseMove` updates it (a preview timeline is painted, nothing committed), the release
//!   commits ONE `trim` / `move_selected`, Esc cancels; the wheel zooms about the pointer's tick (over the header column it scrolls the track rows); J/K/L shuttle on the
//!   serve clock, I/O trim at the playhead, and the other keys map onto the transport verbs.
//! * NLE2c (LEDGER SR217): the selection is a SET (`EditorState::set`, `selection` its primary): a shift-press adds, a
//!   marquee from an empty track spot selects what it crosses ([`Layout::crossing`]), `BrowserSelectAll` takes all; delete
//!   / lift / a drag / the arrows edit the set through ONE of timeline_core's set ops; a drag's moving edge snaps to clip
//!   edges and the playhead within [`SNAP_PX`] (the guide line painted by `paint_drag`); a press on the ruler scrubs.
//!   NLE2-MODS (LEDGER SR306): shift-add and the no-snap Alt / Option come on the press itself (`BrowserButton`'s
//!   `mods`, bandy's `MOD_SHIFT` / `MOD_ALT`), so both faces have them and no keydown latch exists.
//! * NLEHOSTSAVE (LEDGER SR677): `save` (button, `Ctrl+s` / `Meta+s`) writes the timeline through `edl::write` to the path the document was opened from.
//! * NLEPLAYAUDIO (LEDGER SR676): a forward played tick is ONE `render` through `PlaySink` (the still, the meters, the mix to a `media::AudioOut` installed by [`Face::with_audio`]).
//! * STRIAAUDIOSCRUB (LEDGER SR865): a ruler scrub step (with a device, not playing) is ONE `play_tick` of that tick: its still, the meters, one frame of sound.
//! * STRIAAUDIOSCRUBMORE (LEDGER SR947): a clip / track click sounds its frame too; a scrub burst waits until the last snippet is mostly played; the meter strip shows the last sounded scrub step.
//! * STRIAAUDIOSCRUBNEXT (LEDGER SR988): a scrub step the gate refused sounds on a later face clock tick.
//! * STRIAKSCRUB (LEDGER SR9060): the scrub step's tick is `Drag::scrub_tick` (timeline_core), the kernel Player's per-step seek reads the same fn.

use std::time::Duration;

use bandy::{SMessage, Synapse};
pub use text_host::line::PixelOrder;
use text_host::line::TextStyle;
use timeline_core::{Clip, EditError, Kind, Timeline};

use crate::nle::{MeterLevel, MixMeters, RenderError, RenderSink, Sources, render, synth_source};

/// The editor surface's id (the tetra `Surface` and every `SurfaceBlit` / `Input` target).
pub const SURFACE: &str = "stria.nle";
/// NLE6 (SR207): the editor state is timeline_core's (`timeline_core::editor`), shared with the on-UnaOS face.
pub use timeline_core::editor::{Edge, EditorState, UNDO_MAX, ZOOM_DEFAULT, ZOOM_MAX, ZOOM_MIN};

// ---------------------------------------------------------------------------------------------------------------------
// THE ONE GEOMETRY AND THE ONE PAINTER (timeline_core::view since NLE6KEYS, rmbp-ledger B961)
// ---------------------------------------------------------------------------------------------------------------------

/// NLE6KEYS (rmbp-ledger B961): the geometry ([`Layout`], [`Hit`], [`Role`]) and the painter are timeline_core's
/// (`timeline_core::view`), the ONE view the kernel Player's EDL band paints too; re-exported so every `nle_face::` path stands.
pub use timeline_core::view::{Drag, DragKind, DragShown, Grab, HANDLE_W, Hit, Layout, MARQUEE_MIN, ROW_H, RULER_H, Role, SNAP_PX, Still, THUMB_H, THUMB_W, TRANS_H, TRANS_MIN_W, fnv1a, snap_targets, snap_to, transition_mid}; // NLE6FACEDRAG (rmbp-ledger B975): the drag model moved to timeline_core::view, both faces call it
use timeline_core::view::{self, Canvas, FIELD, Order, TRANS};
#[cfg(test)]
use timeline_core::view::{GUIDE, HANDLE, PLAYHEAD, ROW, SELECT, TRANS_FILL, clip_colour};
#[cfg(test)]
use timeline_core::{TransitionKind, WipeDir};

const LABEL: [u8; 4] = view::LABEL; // NLE6KEYSLABELS (rmbp-ledger B968): the view's colour table holds the one literal

/// The view's byte order for a surface's [`PixelOrder`].
fn vo(o: PixelOrder) -> Order {
    match o {
        PixelOrder::Rgba => Order::Rgba,
        PixelOrder::Bgra => Order::Bgra,
    }
}

/// A [`PixelOrder`] for the view's byte order (the label shaper's).
fn po(o: Order) -> PixelOrder {
    match o {
        Order::Rgba => PixelOrder::Rgba,
        Order::Bgra => PixelOrder::Bgra,
    }
}

/// The view's label hook over text_host: the clip names and the ruler's seconds.
struct Labels<'a>(&'a TextStyle, Option<&'a LabelCache>); // STRIAPERFLABELSHAPE (SR935): the face's shaped-line cache, `None` shapes every call (file tail)

impl view::Text for Labels<'_> { fn width(&self, s: &str) -> Option<f32> { Some(self.0.width(s)) } // STRIACLIPNAMESET (SR9251): the clip label is fitted by the shaper's advance
    fn text(&mut self, c: &mut Canvas, s: &str, x: f32, baseline: f32, clip: (i32, i32)) {
        let (w, h, order) = (c.w, c.h, po(c.order));
        shaped(self.0, self.1, s).paint(&mut c.px, w, h, w as usize * 4, order, x, baseline, LABEL, clip); // STRIAPERFLABELSHAPE (SR935): a cached line by text (file tail)
    }
}

/// Paint the editor on a `w` x `h` canvas in `order` (see the module docs). `labels` names the clips (and the
/// seconds on the ruler) through text_host; `preview` is the frame at the playhead.
pub fn paint(st: &EditorState, w: u32, h: u32, order: PixelOrder, labels: Option<&TextStyle>, preview: Option<&Still>) -> Vec<u8> {
    paint_in(st, Layout::of(w, h, st), order, labels, preview, None)
}

/// [`paint`] in a given layout (the face's view, which a wheel zoom anchors at the pointer: [`Face::layout`]): timeline_core's
/// `view::paint_in`, the labels through [`Labels`].
pub fn paint_in(st: &EditorState, l: Layout, order: PixelOrder, labels: Option<&TextStyle>, preview: Option<&Still>, peaks: Option<&dyn view::PeakSource>) -> Vec<u8> {
    let lab = labels.map(|s| Labels(s, None)); // STRIAPERFLABELSHAPE (SR935): the free paint shapes uncached (file tail)
    paint_labelled(st, l, order, lab, preview, peaks) // STRIAPERFLABELSHAPE (SR935): the one view::paint_in call (file tail), peaks
}

// ---------------------------------------------------------------------------------------------------------------------
// THE PREVIEW
// ---------------------------------------------------------------------------------------------------------------------

struct OneFrame(Option<Still>, bool); // STRIAPROXYSAVEFRAME (SR10142): .1 = an attached proxy decodes (the preview); false for a saved frame

impl RenderSink for OneFrame {
    fn frame(&mut self, _out_t: i64, width: u32, height: u32, rgba: &[u8]) {
        self.0 = Some(Still { width, height, rgba: rgba.to_vec() });
    }
    fn pcm(&mut self, _out_t: i64, _rate: u32, _channels: u16, _interleaved: &[f32]) {}
    fn proxy(&self) -> bool { self.1 } // STRIAPROXYMEDIA (SR882): the preview decodes a source's attached proxy (file tail); STRIAPROXYSAVEFRAME (SR10142): a saved frame does not
}

/// The frame tick `t` shows: `stria::nle::render` of `t..t+1` over the video tracks (the audio is not this face's).
/// `None` when nothing on the timeline sizes a frame there.
pub fn preview(tl: &Timeline, sources: &Sources, t: i64) -> Result<Option<Still>, RenderError> {
    preview_as(tl, sources, t, true) // STRIAPROXYSAVEFRAME (SR10142): the one projection and render (file tail), the preview's proxy on
}

/// NLE1's two-source fixture (`tests/nle.rs`): 25 fps, V1 + A1, A[13,23)@0, B[0,10)@10, A[23,33)@25 on both tracks,
/// over `synth_source(0, 50, 25)` (reel A) and `synth_source(1000, 50, 25)` (reel B).
pub fn synth_fixture() -> (Timeline, Sources) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    let mut src = Sources::new(&tl);
    for (id, base) in [(a, 0u32), (b, 1000)] {
        // synth_source writes demux_core's own test MP4: opening it is infallible by construction.
        src.add(id, synth_source(base, 50, 25)).expect("synthetic source opens");
    }
    (tl, src)
}

// ---------------------------------------------------------------------------------------------------------------------
// THE BUS FACE
// ---------------------------------------------------------------------------------------------------------------------

/// The transport verbs a button (or the headless witness) fires as `SMessage::Input { target: SURFACE, text }`.
/// NLESIZEPOLICYUI (SR402): `size` cycles the selected clip's reel's size policy (timeline_core's `EditorState::verb`).
/// NLEHOSTSAVE (SR677): `save` writes the timeline to the document's path through timeline_core's ONE writer.
pub use timeline_core::face::VERBS; // STRIAFACECORE (LEDGER SR1304): the words live in timeline_core::face, the face core both faces link

/// One editor window's model: the state, the media, the canvas size and pixel order, the transport.
pub struct Face {
    pub state: EditorState,
    sources: std::sync::Arc<Sources>, // NLEFACEEXPORT (SR694): shared by the preview and a running export
    pub canvas: (u32, u32),
    pub order: PixelOrder,
    pub playing: bool,
    labels: Option<TextStyle>,
    still: Option<Still>,
    still_lost: bool, // SR10969: `still` stands for a lost picture of the film
    pub notes: timeline_core::face::NoteState, // STRIAFACENOTES (LEDGER SR1320): the message row's stored lines (error, note, the placement and preset lines), timeline_core::face's: ONE writer `NoteState::set`, ONE clear, ONE rule `NoteState::clear_on` (STRIATRACKSMORE SR955 / STRIANOTEONE SR9243's note, `last_error`, STRIAXFORMPRESETS SR938's `xform_note`, STRIAEXPORTPRESETSMORE SR948's `preset_note`)
    /// The shuttle rate in frames per clock tick (J/K/L; 1 for play).
    pub rate: i64,
    core: timeline_core::face::State, // STRIAFACEPRESS (LEDGER SR1306): the pointer state the press / click / move / release / wheel roads read and write (drag, pointer, buttons, headers, snap_off, roll_tool, ripple_all, track_grab, grade_slider, bin_carried; STRIAFACEDRAG SR1308: wheel, view, row0, row_step, drag_noted, hover_ticks), timeline_core::face's
    drag_shown: DragShown, // STRIAPERFDRAGSHOWN (SR936): the drag preview, replayed only when the drag or its state changes
    /// NLE3d (SR302): the selected transition's thumbnail, keyed `(track, idx, dur, at)` (rendered once per change).
    trans_still: Option<((usize, usize, i64, i64), Option<Still>)>,
    /// NLE4C (SR301): the per-track and master meters, fed by each played tick's render.
    meters: MixMeters,
    /// SURFACEID (SR332): the Surface number this face's pointer comes from (`None`: every surface, one-surface trees).
    surface: Option<u32>,
    /// NLE2-SPLIT (SR339): the preview on its own Surface ([`Face::on_surfaces`]); `canvas` is then the tracks Surface's.
    split: Option<Split>,
    /// NLEHOSTSAVE (SR677): the EDL this face was opened from ([`Face::with_doc`]); `None` (the synth fixture): `save` refuses.
    doc_path: Option<std::path::PathBuf>,
    /// NLEHOSTSAVE (SR677): the timeline as last opened or saved; [`Face::dirty`] is the current one differing from it.
    clean: Timeline,
    /// NLEPLAYAUDIO (SR676): the play path (the device, the played still, where the last played render ended).
    play: PlayAudio,
    /// NLEFACEEXPORT (SR694): the running export ([`ExportJob`]), cleared when its result is reported.
    export: Option<ExportJob>,
    /// NLE5DKEYSHELP (SR744): the keys help overlay is shown over the timeline band ([`Face::paint_help`]); STRIAHELPSEARCH
    /// (SR874): its query. STRIAFACEHELP (LEDGER SR1316): timeline_core::face's `HelpState`, its roads the core's.
    help: timeline_core::face::HelpState,
    proxy: Option<ProxyJob>, reel_paths: Vec<(String, std::path::PathBuf)>, proxy_queue: Vec<(timeline_core::SourceId, String)>, proxy_hold: Option<u64>, // STRIAPROXYOFF (SR915): the `proxy all` queue and the job's hold seam (file tail); STRIAPROXYMEDIA (SR882): the running proxy job and each reel's source file (file tail)
    bin_view: view::BinView, binsort_sink: Option<Box<dyn FnMut(&str) + Send>>, // STRIABINSORT (SR9214): the bin's sort and filter, not the document (file tail)
    loudness: Option<LoudnessJob>, seq_hole_cache: SeqHoleCache, seq_count_cache: SeqHoleCache, // STRIAUNDOMORE (SR973): the message row's note, read after last_error (file tail); STRIATITLESTYLEFACE (SR9077): the message row's note, cleared by the next input (file tail); STRIASEQSKIPFACE (SR9178): the strip's hole ticks as last computed (file tail); STRIASEQHOLESCOUNTALL (SR9842): the whole-range hole ticks the reel line counts (file tail)
    frame_saved: Option<std::path::PathBuf>, // STRIAEXPORTFRAME (SR830): the file the last `frame` wrote (file tail)
    pub scan: NormalizeScan, // STRIANORMALIZELUFS (SR9054): a success line on the message row, read after last_error, cleared by the next acting input (file tail); STRIANORMALIZETHREE (SR9035): the normalize scan (synchronous, or off the face's thread under `serve`; file tail)
    sources_gen: u64, reloaded: Vec<(timeline_core::SourceId, u64)>, watch_at: Option<std::time::Instant>, watch_seen: WatchSeen, // STRIAPROXYWORKERSCAN (SR9132): the idle watch's last scan (file tail); STRIAPROXYWATCH (SR9079): the one sources generation and each source's last reload generation (file tail)
    peaks: WavePeaks, // STRIAWAVEFORM (SR827): each audio source's peak table, scanned once at the first paint that shows it (file tail)
    slip_view: Option<SlipView>, // STRIASLIPVIEW (SR858): a slip drag's first / last frame pair, cached and throttled (file tail)
    meter_hold: MeterHold, // STRIAMETERSCLIPHOLD (SR862): the meters' 2 s peak hold and the clip latch (file tail)
    info: Option<SourceInfo>, // STRIASOURCEINFO (SR875): the `info` word's standing line and its face ticks left (file tail)
    export_queue: std::collections::VecDeque<ExportRequest>, last_export: Option<ExportAgain>, // STRIAEXPORTAGAIN (SR9183): the last ended export request, replayed by `export-again` (file tail); STRIAEXPORTQUEUE (SR881): export requests waiting behind the running job, started in order from export_tick (file tail)
    autosave: Autosave, // STRIAAUTOSAVE (SR883): what `<stem>.autosave.edl` holds and the edits / ticks since it was written (file tail)
    keymap: Keymap, // STRIAKEYBOARDMAP (SR886): the key overlay over KEYS, consulted first ([`Face::with_keys`], file tail)
    help_table: timeline_core::face::HelpTable, // STRIAKEYSDEFAULT (SR1312): the help rows of `keys`, built once and rebuilt only where `keys` is replaced (file tail)
    pcache: PreviewCache, // STRIAPERFPREVIEWCACHE (SR918): the preview still's key and the reel summaries (file tail)
    laid: Option<String>, keys: Vec<(String, &'static str)>, looping: bool, // STRIAINSERTMARKSKEYS (SR924): the last laid insert's line (file tail); STRIAPLAYLOOP (SR9253): `loop` is on: a forward play wraps at the out mark (or the end) to the in mark (or 0) (file tail)
    lcache: LabelCache, // STRIAPERFLABELSHAPE (SR935): the shaped label lines by text (file tail)
    export_preset: Option<&'static crate::nle_export::ExportPreset>, // STRIAEXPORTPRESETSMORE (SR948): the picked entry of THE preset table a bare `export` takes, and the `preset` word's success note (cleared by the next taken input) (file tail)
    slip_hold: Option<SlipHold>, // STRIASLIPVIEWMORE (SR946): a word slip / slide's pair held until the next action (file tail)
    watched: Vec<(String, String)>, // STRIAPROXYTHREE (SR9026): each reel's file stamp as last opened (file tail)
    entry: timeline_core::face::EntryState, // STRIAGOTOMORE (SR9097) / STRIAENTRYMORE (SR9118): the entry line (its text, caret, fired lines, Tab cycle); STRIAFACEENTRY (LEDGER SR1317): timeline_core::face's EntryState, its roads the core's
    seq_offer: Option<(String, usize, usize, u64)>, // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the line the Seq File press opened, the offered run's index, the run count and its file count (was EntryEd's; the host's file scan) (file tail)
    /// STRIAKSTACKPAINT (SR9143): the paint's ONE one-tick video step, set and cleared on `paint_role`'s paint line ([`Face::stack_cache`]).
    stack_paint: Option<Result<Option<timeline_core::schedule::Step>, timeline_core::schedule::ScheduleError>>, // STRIASTACKINDEX (SR9173): a refusal the real index makes rides the cache (file tail)
    pub words: timeline_core::face::WordState, // STRIAFINDNEXT (SR9225) / STRIAHOSTROADS P (SR1355): the word road's memory (the last matched `find-clip` text), timeline_core::face's; the readout's unit is `core.tc`
    around: Option<Around>, // STRIAPLAYAROUND (SR9278): a bounded play-around: where it stops, where the playhead goes back to (file tail)
    through_marks: bool, // STRIATHROUGHMARK (SR9299): the painter marks every through edit (`through-marks`, off by default: file tail)
    recent: Vec<String>, // STRIARECENTOPEN (SR9816): the recent documents as Principia's `stria.recent` lists them, newest first (`Face::with_recent`; refolded by an open; file tail)
    seq_owed: Vec<timeline_core::SourceId>, // STRIASEQUNDOEXPORT (SR9936): the reels whose undo / redo follow a held clone refused, run by `seq_follow_owed` (file tail)
    room_of: fn(&std::path::Path) -> Box<dyn export_core::fit::Room>, room_line: Option<String>, // STRIAEXPORT-FIT (SR1460): the destination volume's reader (the host's; a test hands its own through `with_room`) and the line its check said at the last start (file tail)
    presets: &'static [crate::nle_export::ExportPreset], // STRIAEXPORTPRESETUSER (SR9891): the face's preset table, the built-ins then the operator's rows (`with_export_presets`, file tail)
}

impl Face {
    /// `labels`: name the clips through the host font stack (off for a golden).
    pub fn new(state: EditorState, sources: Sources, canvas: (u32, u32), order: PixelOrder, labels: bool) -> Face {
        let labels = labels.then(|| TextStyle::new(&["sans"], 11.0));
        let lost = sources.seq_lost(); Face { core: timeline_core::face::State::default(), help_table: timeline_core::face::HelpTable::host(&keys_builtin()), clean: state.timeline.clone(), doc_path: None, state, sources: std::sync::Arc::new(sources), export: None, canvas, order, playing: false, labels, still: None, still_lost: false, notes: timeline_core::face::NoteState { error: lost, ..Default::default() }, rate: 1, trans_still: None, meters: MixMeters::default(), surface: None, split: None, play: PlayAudio::default(), help: timeline_core::face::HelpState::default(), frame_saved: None, peaks: WavePeaks::default(),  slip_view: None, loudness: None, meter_hold: MeterHold::default(), info: None, export_queue: std::collections::VecDeque::new(), autosave: Autosave::default(), keymap: Keymap::default(), proxy: None, reel_paths: Vec::new(), pcache: PreviewCache::default(), proxy_queue: Vec::new(), proxy_hold: None, lcache: LabelCache::default(), export_preset: None, slip_hold: None, watched: Vec::new(), scan: NormalizeScan::default(), sources_gen: 0, reloaded: Vec::new(), entry: timeline_core::face::EntryState::default(), seq_offer: None, watch_at: None, stack_paint: None, watch_seen: WatchSeen::default(), laid: None, keys: keys_builtin(), seq_hole_cache: None, seq_count_cache: None, last_export: None, bin_view: Default::default(), binsort_sink: None, words: timeline_core::face::WordState::default(), looping: false, around: None, drag_shown: DragShown::default(), through_marks: false, recent: Vec::new(), seq_owed: Vec::new(), presets: &crate::nle_export::PRESETS, room_of: crate::nle_export::host_room, room_line: None }.source_mon_opened() // STRIASEQUNDOEXPORT (SR9936): no follow owed (file tail); STRIASEQPATH (SR9144): a document sequence pattern that failed to open is on the message row (nle.rs `Sources::seq_lost`); STRIASOURCEKEPT (SR9206): the document's saved source monitor loaded (file tail); STRIABINDRAGCANCELMARKS (SR10039): no bin carry (file tail); STRIASEQHOLESCOUNTALL (SR9842): no count kept (file tail)
            .through_marks_opened() // STRIACLIPTHROUGHMARKSAVE (SR9913): the document's saved through-marks flag (file tail)
    }
    /// The preview frame of the last [`Face::frame`].
    pub fn still(&self) -> Option<&Still> {
        self.still.as_ref()
    }
    /// One message from the surface or the buttons; true when the canvas must be repainted.
    pub fn on(&mut self, msg: &SMessage) -> bool {
        let ev = self.event(msg);
        timeline_core::face::dispatch(&ev, |road| self.offer(msg, road)) // STRIAFACEBIN (LEDGER SR1309): the input order is timeline_core::face's (`face::ORDER`, one walk `face::dispatch`; `Takes` is the core's); each row is answered by `offer`
    }
    /// STRIAFACEBIN (LEDGER SR1309): the face's answer to one row of the input order ([`timeline_core::face::Road`]): the
    /// core's road for the rows it holds (leave, the stale grab, the source monitor), the host's own fns for the bin's and
    /// the preview's interceptors until cuts 4b-iii-b / 4b-iii-c move them, the face's remaining roads and the band.
    fn offer(&mut self, msg: &SMessage, road: timeline_core::face::Road) -> Option<bool> {
        use timeline_core::face::Road;
        match road {
            Road::Leave => self.pointer_leave(msg), // STRIACLIPINFOHOVERLEAVE (SR9909): another Surface's pointer message clears the face's pointer (file tail)
            Road::StaleGrab => {
                self.drop_stale_grab(msg); // STRIATRACKORDERDRAGSTALE (SR10022): any press, whichever road takes it, drops a stale header hold (file tail)
                None
            }
            Road::SourceScrub => self.source_scrub_input(msg),
            Road::SourceRuler => self.source_ruler_input(msg),
            Road::SourceDrag => self.source_drag_input(msg),
            Road::XformSplit => self.xform_split_pointer(msg),
            Road::Bin => self.bin_input(msg),
            Road::PreviewMeter => self.preview_meter_input(msg),
            Road::Crop => self.crop_drag_on(msg),
            Road::Xform => self.xform_drag_on(msg),
            Road::PreviewHistory => self.preview_history_input(msg),
            Road::Takes => None, // answered by the core (`Surfaces::takes`), never offered
            Road::HistoryPick => self.history_pick(msg),
            Road::Rest => {
                self.notes.clear_on(self.note_input(msg).as_ref(), &mut self.core); // STRIAFACENOTES (LEDGER SR1320): THE clear rule is timeline_core::face's (`NoteState::clear_on`: the placement and preset lines on every input here, the note on an acting one, the drag note's spare reset)
                self.watch_sources(Some(msg)); if let Some(r) = self.on_preview_resize(msg) { return Some(r); } if let Some(r) = self.help_input(msg) { return Some(r); } if let Some(r) = self.clipboard_key(msg) { return Some(r); } if let Some(r) = self.entry_input(msg) { return Some(r); } // STRIAPASTEKEYS (SR921): BrowserCopy / BrowserPaste reach Face::key as the Ctrl+c / Ctrl+v chords (file tail); NLE2-SPLIT (SR339): the preview Surface's resize; SURFACEID (SR332): another Surface's pointer is not this face's; STRIAPROJECTBIN (SR885): the bin Surface's pointer first (file tail); STRIATRACKGAINTHREE (SR9024): an acting input clears the note (file tail); STRIATITLESTYLEFACE (SR9077): an input clears the note (file tail); STRIASOURCEDRAG (SR9081): the split preview Surface's source drag (file tail); STRIAXFORMALIGNED (SR9126): the split preview Surface's pointer kept for the hover (file tail); SR9837 COMPOSED: SR973's history_pick runs before SR9026's clear_note and before SR9243's laid_clear, which since STRIANOTEONE clears the same `note` (it reads the note a press picks from, then clears it and re-dispatches); SR9837 COMPOSED: SR9114 / SR9080 / SR9081's source scrub, ruler and drag inputs ahead of SR9126's xform_split_pointer (its base, orig 0e032735f, had none of them; it takes every move on the split preview Surface)
                None
            }
            Road::Band => {
                if self.acting(msg) { self.seq_follow_owed(); } // STRIASEQUNDOEXPORT (SR9936): an acting input runs a follow a held clone refused (file tail)
                let primary = (self.state.selection, self.state.transition); let taken = match msg { // STRIATRACKSCROLLFOLLOW (SR9382): the primary before the input (file tail); STRIASCROLLFOLLOWMORE (SR9404): and the selected transition
                    SMessage::Input { target, text } if target == SURFACE => self.verb(text), SMessage::ConsoleInput(q) => self.help_field(q), // STRIAHELPMORE (SR977): the bar's help query field, its Enter (file tail)
                    SMessage::BrowserClick(x, y, _) if !self.core.buttons => self.click(*x, *y),
                    SMessage::BrowserResize(w, h, _) if *w > 0 && *h > 0 && (*w, *h) != self.canvas => {
                        self.canvas = (*w, *h); let w = self.layout().w; let _ = timeline_core::face::words::refit(&mut self.core, &mut self.state, &mut self.notes, w); // STRIAZOOMFITKEYS (SR907): refit while the last view word was a fit; STRIAWORDROAD (SR1345): the rule and its memory are timeline_core::face::words'
                        true
                    }
                    SMessage::BrowserButton { down: true, x, y, mods, .. } => self.press(*x, *y, *mods),
                    SMessage::BrowserButton { down: false, x, y, .. } => self.release(*x, *y),
                    SMessage::BrowserMouseMove(x, y, _) => self.hover(*x, *y),
                    SMessage::BrowserScroll(_, dy, _) => self.scroll(*dy),
                    SMessage::BrowserZoom(d) if *d != 0 => {
                        self.state.zoom_by(*d);
                        true
                    }
                    SMessage::BrowserSelectAll => {
                        self.state.select_all();
                        true
                    }
                    SMessage::BrowserKey(k) => self.key(k, false),
                    SMessage::BrowserText(t) => self.key(t, true),
                    _ => false,
                }; Some(self.follow_primary(primary) | taken) // STRIATRACKSCROLLFOLLOW (SR9382): a primary moved to a row out of view brings that row in (file tail)
            }
        }
    }
    /// A transport verb ([`VERBS`]); false for any other word.
    fn verb_unnamed(&mut self, v: &str) -> bool {
        if let Some(r) = self.seq_edit_word(v) { return r; } // STRIASEQFACEDIALOG (SR9961): the Seq File button opens the entry line on a seq import (file tail)
        if let Some(r) = self.relink_edit_word(v) { return r; } // STRIAWATCHRELINKBUTTON (SR9941): the Relink Reel button opens the entry line (file tail)
        if let Some(r) = self.open_recent_verb(v) { return r; } if let Some(r) = self.reel_length_verb(v) { return r; } if let Some(r) = self.marks_decor_word(v) { return r; } if let Some(r) = self.marks_lock_word(v) { return r; } if let Some(r) = self.extract_markers_word(v) { return r; } if let Some(r) = self.select_here_kind_alone_word(v) { return r; } if let Some(r) = self.select_kind_word(v) { return r; } if let Some(r) = self.marker_trim_marks_verb(v) { return r; } if let Some(r) = self.playhead_snap_verb(v) { return r; } if let Some(r) = self.marker_renumber_verb(v) { return r; } if let Some(r) = self.select_here_kind_word(v) { return r; } if let Some(r) = self.marker_snap_verb(v) { return r; } if let Some(r) = self.marker_keep_marks_verb(v) { return r; } if let Some(r) = self.razor_note_word(v) { return r; } if let Some(r) = self.marker_every_verb(v) { return r; } if let Some(r) = self.select_here_word(v) { return r; } if let Some(r) = self.marker_clear_marks_verb(v) { return r; } if let Some(r) = self.marker_at_marks_verb(v) { return r; } if let Some(r) = self.fill_gaps_word(v) { return r; } if let Some(r) = self.move_note_word(v) { return r; } if let Some(r) = self.marker_selection_verb(v) { return r; } if let Some(r) = self.redo_saved_word(v) { return r; } if let Some(r) = self.changed_word(v) { return r; } if let Some(r) = self.purge_word(v) { return r; } if let Some(r) = self.undo_saved_word(v) { return r; } if let Some(r) = self.center_word(v) { return r; } if let Some(r) = self.goto_saved_word(v) { return r; } if let Some(r) = self.mark_span_note(v) { return r; } if let Some(r) = self.goto_redo_word(v) { return r; } if let Some(r) = self.marks_step_word(v) { return r; } if let Some(r) = self.match_attrs_word(v) { return r; } if let Some(r) = self.undo_count_word(v) { return r; } if let Some(r) = self.gap_word(v) { return r; } if let Some(r) = self.marks_play_word(v) { return r; } if let Some(r) = self.goto_edit_word(v) { return r; } if let Some(r) = self.duration_word(v) { return r; } if let Some(r) = self.short_word(v) { return r; } if let Some(r) = self.through_marks_word(v) { return r; } if let Some(r) = self.transition_seek_word(v) { return r; } if let Some(r) = self.goto_sel_word(v) { return r; } if let Some(r) = self.through_word(v) { return r; } if let Some(r) = self.around_word(v) { return r; } if let Some(r) = self.loop_word(v) { return r; } if let Some(r) = self.snapshot_word(v) { return r; } if let Some(r) = self.transition_all_note_word(v) { return r; } if let Some(r) = self.label_word(v) { return r; } if let Some(r) = self.link_note_word(v) { return r; } if let Some(r) = self.select_word(v) { return r; } if let Some(r) = self.track_lock_word(v) { return r; } if let Some(r) = self.binsort_kept_verb(v) { return r; } if let Some(r) = self.transition_all_word(v) { return r; } if let Some(r) = self.keys_verb(v) { return r; } if let Some(r) = self.relink_verb(v) { return r; } if let Some(r) = self.sequndo_verb(v) { return r; } if let Some(r) = self.seqrelink_verb(v) { return r; } if let Some(r) = self.env_curve_face_verb(v) { return r; } if let Some(r) = self.transition_step_note(v) { return r; } if let Some(r) = self.env_face_verb(v) { return r; } if let Some(r) = self.normalize_lufs_verb(v) { return r; } if let Some(r) = self.opacity_key_word(v) { return r; } if let Some(r) = self.target_verb(v) { return r; } if let Some(r) = self.proxy_words(v) { return r; } if let Some(r) = self.opacity_word(v) { return r; } if let Some(r) = self.meter_reset_verb(v) { return r; } if let Some(r) = self.normalize_verb(v) { return r; } if let Some(r) = self.proxy_verb(v) { return r; } if let Some(r) = self.gaps_note_verb(v) { return r; } if let Some(r) = self.track_order_word(v) { return r; } if let Some(r) = self.laid_verb(v) { return r; } if let Some(r) = self.xform_note_verb(v) { return r; } if let Some(r) = self.preset_verb(v) { return r; } if let Some(r) = self.transition_len_verb(v) { return r; } if let Some(r) = self.track_flag_face_verb(v) { return r; } if let Some(r) = self.seqimport_verb(v) { return r; } if let Some(r) = self.seqretry_verb(v) { return r; } if let Some(r) = self.seqholes_verb(v) { return r; } if let Some(r) = self.seqrate_verb(v) { return r; } if let Some(r) = self.marker_clips_verb(v) { return r; } if let Some(r) = self.transition_verb(v) { return r; } if let Some(r) = self.info_verb(v) { return r; } if let Some(r) = self.save_verb(v) { return r; } if let Some(r) = self.export_marker_verb(v) { return r; } if let Some(r) = self.export_verb(v) { return r; } if let Some(r) = self.frame_verb(v) { return r; } if let Some(r) = self.clip_audio_verb(v) { return r; } if let Some(r) = self.marker_verb(v) { return r; } if let Some(r) = self.nudge_verb(v) { return r; } if let Some(r) = self.track_remove_verb(v) { return r; } if let Some(r) = self.loudness_verb(v) { return r; } if let Some(r) = self.autosave_verb(v) { return r; } if let Some(r) = self.pan_face_verb(v) { return r; } if let Some(r) = self.track_gain_face_verb(v) { return r; } if let Some(r) = self.export_queue_verb(v) { return r; } if let Some(r) = self.jump_verb(v) { return r; } if let Some(r) = self.marker_style_verb(v) { return r; } if let Some(r) = self.marker_marks_verb(v) { return r; } if let Some(r) = self.tc_amount_verb(v) { return r; } if let Some(r) = self.export_again_verb(v) { return r; } if let Some(r) = self.export_preset_verb(v) { return r; } if let Some(r) = self.marker_step_verb(v) { return r; } if let Some(r) = self.mark_markers_verb(v) { return r; } // STRIANORMALIZE (SR878): the normalize word (file tail); STRIACLIPGAINFACE (SR838): the gain / fade words and their message (file tail); STRIATRACKGAINSTEP (SR901): the track gain words and their message (file tail); STRIAOPACITYFACE (SR898): the opacity step words name the percent (file tail); STRIAPANFACE (SR897): the pan words and their readout (file tail); STRIATRACKORDERKEYS (SR922): the track words name the move (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIATRACKADDREMOVE (SR856): `track-` names what went (file tail); STRIAGAPSBLACK (SR909): the close-gaps note of removed black fades (file tail); STRIAINSERTMARKSKEYSNEXT (SR985): `target` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); STRIATRACKGAINTHREE (SR9024): mute / solo and their note (file tail); STRIATRACKSTHREE (SR9038): `headers` (file tail); STRIAMARKERRANGES (SR9052): `marker marks` (file tail); STRIAOPACITYKEYS (SR9048): `opacity-key` / `opacity-unkey` and their note (file tail); STRIAGAINENVELOPE (SR9047): the env words and their note (file tail); STRIAGAINENVCURVE (SR9083): `env-curve` and its note (file tail); STRIAEXPORTRANGE (SR9075): `export marker(s)` before `export` takes the words (file tail); STRIASEQFACE (SR9088): the `seqrate` word (file tail); STRIASEQIMPORT (SR9122): the `seq` word (file tail); STRIASEQSKIPFACE (SR9178): the `seq-retry` word (file tail); STRIAEXPORTAGAIN (SR9183): export-again (file tail); STRIAKEYSLIVE (SR9195): `keys-save` / `keys-load` (file tail); STRIASEQRELINKUNDO (SR9196): unreached since fold3 r6, `undo_count_word` takes undo / redo first and runs the follow (file tail); STRIAEXPORTPRESET (SR9198): export-presets / export-preset save|run|drop <name> (file tail); STRIACLIPFIND (SR9211): `find-clip <text>` selects and steps through the clips of a reel (file tail); STRIATRANSITIONALL (SR9217): a refused `transition-all` names its first refused cut (file tail); STRIABINSORT (SR9214): the bin's view words (file tail); STRIATRACKLOCKALL (SR9226): every `track-lock` word names the locked tracks on the note (file tail); STRIAFINDNEXT (SR9225): `find-next` / `find-prev` (file tail); STRIACLIPLABELMORE (SR9227): the label words and their note (file tail); STRIASELECTMORE (SR9231): the select words name what they selected on the note (file tail); STRIATIMELINEINFO (SR9228): `stats [<reel>]` on the note, no commit (file tail); STRIATRANSITIONALLMORE (SR9236): both transition-all words write their count note (file tail); STRIASNAPSHOT (SR9239): the snapshot words and their note (file tail); STRIAPLAYAROUND (SR9278): the bounded play-around word (file tail); STRIACLIPHEALMORE (SR9281): `through` and its count note (file tail); STRIAGOTOSELECTION (SR9288): `goto-sel` and its note (file tail); STRIATRACKHEIGHT (SR9290): the row height view words, no undo step (file tail); STRIATHROUGHMARK (SR9299): the `through-marks` view toggle and its note (file tail); STRIASELECTSHORT (SR9296): `select-short` / `select-gaps-short` and their note (file tail); STRIADURATIONFACE (SR9302): the duration words and the length note (file tail); STRIAGOTOEDIT (SR9305): `goto-edit` and its note (file tail); STRIAPLAYMARKS (SR9313): the marked range on the same bound (file tail); STRIAGAPWORDSKEYS (SR9307): the gap words and their note (file tail); STRIAUNDOCOUNT (SR9311): undo / redo name the two depths or refuse by name, then the open sequence files follow the model (file tail); STRIASOURCEUSED (SR9316): `used [all]` and its note (file tail); STRIAMARKSNUDGE (SR9312): the marks step words and their note (file tail); STRIAGOTOREDO (SR9326): `goto-redo` and its note (file tail); STRIAMARKSELECTIONNOTE (SR9333): the mark words name the span they set (file tail); STRIAGOTOSAVED (SR9344): `goto-saved` and its note (file tail); STRIAMARKERSNOTE (SR9342): the markers note (file tail); STRIACLIPCENTERMORE (SR9346): `clip-center` and its note (file tail); STRIAUNDOSAVED (SR9347): `undo-saved` refuses or walks back to the save (file tail); STRIAMARKERSTEP (SR9343): `marker-left` / `marker-right` (file tail); STRIACHANGEDNOTE (SR9360): `changed` and its note (file tail); STRIAMARKBETWEENMARKERS (SR9376): the span note (file tail); STRIASOURCEUSEDNEXT (SR9387): `used-next` / `used-prev` and their note (file tail); STRIAUNDOSAVEDREDO (SR9392): `redo-saved` refuses or walks forward to the save (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips`, first (file tail); STRIALINKNOTE (SR9394): the link words' selection note (file tail); STRIAGAPSNOTE (SR9416): the `gaps` note, read-only (file tail); STRIASELECTIONNOTE (SR9421): the selection word's note (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection`, first (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIAMOVEHOPNOTE (SR9419): `clips-up` / `clips-down` / `clips-to` leave a note (file tail); STRIACLIPINFO (SR9422): the clip-info note (file tail); STRIATRACKINFO (SR9423): the track note (file tail); STRIAMARKSINFO (SR9425): the marks-info view word (file tail); STRIAUNDOINFO (SR9434): `undo-info` leaves the history note (file tail); STRIATRANSITIONINFO (SR9439): the selected transition's note (file tail); STRIAMARKERINFO (SR9440): `marker-info` (file tail); STRIAPLAYHEADINFO (SR9438): the playhead note (file tail); STRIASOURCESINFO (SR9441): `sources-info` and its note (file tail); STRIAVIEWINFO (SR9449): the shown span and rows note, view only (file tail); STRIADOCINFO (SR9455): `doc-info` leaves the document note (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks`, first (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks`, first (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIASELECTHERE (SR9461): the select-here note (file tail); STRIAMARKERLIST (SR9468): `marker-list` (file tail); STRIAMARKEREVERY (SR9459): `marker-every <seconds>`, first (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIASELECTVIEW (SR9473): select the clips wholly in view, view only (file tail); STRIARAZORNOTE (SR9469): split-all / split-sel name what they cut (file tail); STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks`, first (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIATRANSITIONLIST (SR9478): a track's transitions on the note (file tail); STRIAMARKERSNAP (SR9477): `marker-snap`, first (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection`, first (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIATRACKLIST (SR9487): the track list note (file tail); STRIASELECTIONLIST (SR9488): the selection-list word's note (file tail); STRIAVIEWSELECTION (SR9490): bring the selection into view, view only (file tail); STRIACLIPLIST (SR9485): the clip-list note (file tail); STRIASELECTHEREKIND (SR9496): `select-here video|audio` (file tail); STRIAMARKERRENUMBER (SR9494): `marker-renumber`, first (file tail); STRIAMARKEREVERY (SR9459): `marker-every <seconds>` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIATRANSITIONPICK (SR9497): the n-th listed transition (file tail); STRIAPLAYHEADSNAP (SR9500): `playhead-snap`, first (file tail); STRIAMARKERSNAP (SR9477): `marker-snap` (file tail); STRIAMARKERMARKS (SR9458): `marker-at-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection`, first (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIACLIPBOARDNOTE (SR9501): the clipboard-info note (file tail); STRIADESELECTTRACK (SR9506): the deselect-track note (file tail); STRIACLIPPICK (SR9509): the clip-pick word (file tail); STRIASOURCESELECT (SR9510): `source-select <name>` and its note (file tail); STRIAMARKERTRIMMARKS (SR9512): `marker-trim-marks`, first (file tail); STRIAMARKERKEEPMARKS (SR9479): `marker-keep-marks` (file tail); STRIAMARKERCLEARMARKS (SR9457): `marker-clear-marks` (file tail); STRIAMARKERSELECTION (SR9418): `marker-selection` (file tail); STRIAMARKERCLIPS (SR9396): `marker-clips` (file tail); STRIAMARKERJUMPKEYSNEXT (SR984): `marker colour` / `marker range` (file tail); NLEHOSTSAVE (SR677): the save verb (file tail); STRIAMARKERPICK (SR9511): `marker-pick <n>` (file tail); STRIASELECTKIND (SR9505): the select-kind note (file tail); SR9837 COMPOSED: SR9227's label_word and SR9394's link_note_word ahead of SR9231's select_word (its `select-` catch-all was written on a base with no select-label / select-linked); STRIARECENTOPEN (SR9816): `open-recent <n>` (file tail); STRIATITLEEDITBUTTON (SR9881): the Retitle button opens the entry line on the selected title (file tail); STRIAPROXYWATCHLENGTH (SR9958): `reel-length <reel>` (file tail); STRIAEXTRACTMARKERS (SR9824): `extract-marks` names the markers it moves or the two that would share a tick, first (file tail); STRIAEXTRACTMARKSLOCKS (SR9827): lift-marks / extract-marks over locked tracks, first (file tail); STRIAEXTRACTXFADENOTE (SR10092): the range words name the joins they dropped / trimmed on the note, first (file tail)
        let r = match v {
            "play" => {
                self.playing = !self.playing;
                self.rate = 1; self.around = None; self.sync_audio(); // NLEPLAYAUDIO (SR676): the device follows the transport
                Ok(())
            }
            // STRIAHOSTROADS E (SR1354): `rspeed`, `speed [<q>]` and `title [<text>]` are THE dispatch's first arm now (timeline_core editor.rs tail), so they reach `self.state.verb` below
            v if slipslide_word(v).is_some() => self.slip_word(v), // STRIASLIPVIEWMORE (SR946): the same call, then a slip / slide holds its pair (file tail); NLE3ESLIPFACE (SR737): the one-frame words onto SR704's `slip <d>` / `slide <d>` (file tail); NLE3ESLIPSTEP (SR752): and the SLIP_STEP words `slip-10` ... (keys only)
            _ => match self.state.verb(v) {
                Some(r) => self.source_reloaded(v, r), // NLE6KEYS (rmbp-ledger B961): timeline_core's ONE verb dispatch (the kernel Player's keys call it too); STRIASOURCEMARKS (SR9145): a source load starts its play memory fresh (file tail)
                None => return self.usage_refusal(v), // STRIAENTRYUSAGE (SR9210): a bare or unparsed argument word names its usage (file tail)
            },
        };
        if r.is_ok() { if let Some(s) = self.state.xfade_reading(v) { self.notes.set(Some(format!("xfade: {s}"))); } } if r.is_ok() { self.title_style_note(v); } if let Err(e) = r { // STRIAXFADECURVEBUTTON (SR925): after any xfade word the message row reads the crossfade (`xfade: 12 equal`); STRIATITLESTYLEFACE (SR9077): a title step word's note (file tail)
            self.notes.error = Some(match self.state.xfade_refusal(v, e).or_else(|| self.state.xfade_curve_refusal(v, e)) { Some(s) => format!("{v}: {s}"), None => format!("{}{}", timeline_core::editor::refusal_note(v, &e), self.refusal_usage(v, &e)) }); // STRIAXFADECURVE (SR904): an `xfade` refusal's audio wording (timeline_core editor.rs tail); STRIAXFADECURVEBUTTON (SR925): and `xfade-curve`'s; STRIAENTRYUSAGE (SR9210): the usage tail (file tail); SR9837 COMPOSED: SR9156's refusal_note on the general arm (the fold stacked its line after this one and overwrote the xfade text)
            if let Some(s) = self.state.paste_gone_note(v) { self.notes.error = Some(s); } // STRIACLIPBOARDSTALEPASTE (SR9846): a paste refused for a removed copied track names the count (timeline_core editor.rs tail)
        }
        true
    }
    /// A click on the surface (buffer pixels): the ruler scrubs, a clip is selected and scrubbed to, an empty track
    /// spot scrubs and deselects.
    fn click(&mut self, x: f64, y: f64) -> bool {
        let at = timeline_core::face::At { layout: self.layout(), peaks: &self.peaks, split: self.split.is_some(), meter: self.meter_clip_at(x, y) };
        let input = timeline_core::face::Input::Click { x, y };
        let c = timeline_core::face::click(&input, &mut self.core, &mut self.state, &at); // STRIAFACEPRESS (LEDGER SR1306): the click order is timeline_core::face's
        self.clicked(c)
    }
    /// STRIAFACEDRAG (LEDGER SR1308): THE performer of a click's outcome (a click, and a release that was one).
    fn clicked(&mut self, c: Option<timeline_core::face::Clicked>) -> bool {
        match c {
            Some(timeline_core::face::Clicked::Meter(k)) => self.meter_hold.unclip(k), // a click on a latched meter clears its latch
            Some(timeline_core::face::Clicked::Target(w, r)) => {
                match r {
                    Ok(()) => self.notes.set(timeline_core::editor::edit_note(&self.state, &w)), // STRIAKBANDSAVE (SR9140): the target note is timeline_core's edit_note (both faces)
                    Err(e) => {
                        self.notes.set(None);
                        self.notes.error = Some(timeline_core::editor::refusal_note(&w, &e)); // STRIAKBANDREFUSAL (SR9156)
                    }
                }
                true
            }
            Some(timeline_core::face::Clicked::Picked(r)) => {
                if let Err(e) = r {
                    self.notes.error = Some(format!("transition: {e}"));
                }
                true
            }
            Some(timeline_core::face::Clicked::Seeked) => {
                let plan = timeline_core::face::perform::clicked(&c, &self.state); // STRIAUNITEDK (SR10259): the click's plan, the kernel Player's too
                if let Some(timeline_core::face::Effect::Scrub(i64::MIN)) = plan.sound {
                    self.click_burst(); // STRIAAUDIOSCRUBMORE (SR947): a clip / track / ruler click sounds its frame (file tail)
                }
                plan.repaint
            }
            Some(timeline_core::face::Clicked::Missed) | None => false,
        }
    }
    /// One playback tick: the playhead steps `rate` frames (back when negative); playback stops at the end going
    /// forward and at 0 going back. True when it moved or stopped.
    pub fn tick(&mut self) -> bool {
        if crate::nle::face_walk_tick(&self.sources, &self.state.timeline, self.state.playhead, &mut self.notes) && self.playing { return true; } // NOCUES-EDITOR (LEDGER SR1536): the laid cue-less reels walk each tick; the playhead holds and the message row says `waiting` while the reel under it is not walked (nle/walk.rs)
        if (self.info_tick() | (self.hover_dwell_tick()) | self.scrub_retry_tick()) && !self.playing { return true; } // STRIAINFOREELHOVERDELAY (SR789): the hover dwell counts on THE face clock; the crossing tick repaints (file tail); STRIAAUDIOSCRUBNEXT (SR988): a refused scrub step retried on the same clock (file tail)
        if !self.playing { self.meter_hold_tick();
            return false;
        }
        if let Some(r) = self.source_tick() { return r; } self.around_watch(); let ph = self.state.playhead; // STRIASOURCEPLAY (SR9080): a loaded source plays through this same body over its reel (file tail); STRIAPLAYAROUND (SR9278): a moved playhead or a changed rate drops the bound (file tail)
        if self.rate <= 0 && ph <= self.loop_range().0 && self.loop_wrap() { return true; } if (self.rate > 0 && ph >= self.play_end().min(self.state.timeline.end_playing()) && !self.looping) || (self.rate <= 0 && ph <= 0) { // STRIACLIPOFFMORE (SR9219): play stops at the programme's end; STRIAPLAYLOOP (SR9253): a looping forward play at the end falls through to `play_tick`, which wraps; STRIAPLAYLOOPMORE (SR9266): a reverse loop wraps at the in mark to the out mark - 1 (file tail)
            self.playing = false; self.sync_audio(); self.around_settle(); // NLEPLAYAUDIO (SR676)
            return true;
        }
        if !self.play_tick(ph) { self.feed_meters(ph, self.rate); self.state.nudge(self.rate.max(self.play_stop() - ph)); } self.meter_hold_tick(); self.around_settle(); // NLEPLAYAUDIO (SR676): a forward played tick is ONE render, shown at its own playhead; STRIAPLAYLOOPMORE (SR9266): a reverse step lands on the loop start, never below it (file tail)
        !std::mem::take(&mut self.play.pace.held) // STRIAPLAYSYNCPACE (SR9055): a held tick (the still waits for the AudioClock) asks no repaint (file tail)
    }
    /// The canvas as painted now (the preview at the playhead rendered first). While a drag is live the drag's
    /// preview state ([`Drag::shown`]) is painted: the edit as it would commit, the timeline itself untouched.
    pub fn paint(&mut self) -> Vec<u8> {
        let r = self.pointer_role();
        self.paint_role(r)
    }
    /// The canvas as the surface's blit.
    pub fn frame(&mut self) -> SMessage {
        let (width, height) = self.canvas;
        SMessage::SurfaceBlit { url: SURFACE.into(), width, height, pixels: self.paint(), damage: None, scroll: None }
    }
}

/// Serve one editor face on the bus: the first frame, then every surface / button message through [`Face::on`] and a
/// fresh blit after each change; while playing, a clock at the timeline's frame rate steps the playhead.
pub async fn serve(bus: Synapse, mut rx: tokio::sync::broadcast::Receiver<SMessage>, mut face: Face) {
    use tokio::sync::broadcast::error::RecvError; face.serve_threads(); // STRIAWITNESSWAITMORE (SR9237): the served pair (decode worker, threaded scans) is one fn the witness's `--served` calls too (file tail); STRIATHUMBNAILSNEXT (SR997): the served face decodes heads and peak tables off its thread (file tail)
    for m in face.frames() { bus.fire(m); } // STRIAWITNESSWAITMORE (SR9237): `scan.thread` is set inside `Face::serve_threads` (file tail)
    let fps = face.state.timeline.fps().unwrap_or(25).max(1);
    let mut clock = tokio::time::interval(Duration::from_nanos(clock_ns(face.state.timeline.tb, fps))); clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip); let mut watch_clock = tokio::time::interval(Duration::from_secs(1)); watch_clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip); // STRIAINFOREELHOVERDELAY (SR789): a clock idle under its guard skips the missed ticks (no catch-up burst); STRIATCTHREE (SR9030): `clock_ns` plays an NTSC base at its real rate (file tail); STRIAPROXYIDLEWAKE (SR9153): the idle watch's own 1 s clock
    loop {
        tokio::select! {
            m = rx.recv() => match m {
                Ok(m) => {
                    if face.on(&m) {
                        for m in face.frames() { bus.fire(m); }
                    }
                    if let Some(c) = face.cursor_changed() { bus.fire(c); } if let Some(e) = face.notes.error.take() { // STRIAXFORMALIGNMORE (SR9148): the placement cursor fired on a change (file tail)
                        log::warn!("[nle-face] {e}");
                    }
                }
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            },
            _ = clock.tick(), if face.playing || face.hover_pending() || face.busy("") || face.autosave_pending() || face.info_pending() || face.meter_hold_pending() || face.slip_due() || face.scrub_pending() => { // fold: the clock's sibling waits (SR789 .. SR988) beside busy; // STRIAWITNESSWAIT (SR9222): the background work is the one list `Face::busy` reads; STRIAPROXYIDLEWAKE (SR9153): watched reels wake on their own 1 s arm, not this clock; STRIATHUMBNAILS (SR839): and heads left undecoded; STRIAPROXYMEDIA (SR882): and a running proxy job; STRIAINFOREELHOVERDELAY (SR789): and a counting hover dwell; NLEFACEEXPORT (SR694): the clock also paints a running export's band; STRIAINFOREELHOVERDELAY (SR789): and a counting hover dwell; NLEFACEEXPORT (SR694): the clock also paints a running export's band
                if face.clock_tick() { // STRIAWITNESSWAIT (SR9222): the one clock body, `Face::clock_tick`, the witness's `wait` calls too; STRIAPROXYIDLEWAKE (SR9153): the idle watch moved to its own arm; STRIAPROXYMEDIA (SR882): a finished proxy attaches and repaints; STRIATHUMBNAILS (SR839): an idle face paints its remaining heads on the clock; STRIANORMALIZELUFSMORE (SR9086): a running clip measure's progress line (file tail)
                    for m in face.frames() { bus.fire(m); } if let Some(c) = face.cursor_changed() { bus.fire(c); } // STRIABANDCURSORS (SR9167): a played tick refreshes the cursor without a pointer message (file tail)
                }
            }
            _ = watch_clock.tick(), if face.watching() => { if face.watch_wake() { for m in face.frames() { bus.fire(m); } } } // STRIAPROXYIDLEWAKE (SR9153): watched reels scan once a second on this arm; a quiet scan paints nothing
        }
    }
}


// ---- STRIA-FACE-FILE-CAP (LEDGER SR1549): the face's parts (named tail block) ----
// nle_face.rs split at its own block markers into parts in file order; each opens with `use super::*` and imports no
// sibling by name; its items are re-exported here, so every `stria::nle_face::...` path resolves as before.
// A new block goes into the LAST part until that part reaches the 1,500-line cap; then a new part after it.
mod gestures;
#[allow(unused_imports)]
pub use gestures::*;
mod surfaceid;
#[allow(unused_imports)]
pub use surfaceid::*;
mod nletransitionface;
#[allow(unused_imports)]
pub use nletransitionface::*;
mod exportpresets;
#[allow(unused_imports)]
pub use exportpresets::*;
mod exportaacbitrate;
#[allow(unused_imports)]
pub use exportaacbitrate::*;
mod keymapstore;
#[allow(unused_imports)]
pub use keymapstore::*;
mod jklmore;
#[allow(unused_imports)]
pub use jklmore::*;
mod helpmore;
#[allow(unused_imports)]
pub use helpmore::*;
mod ripplethree;
#[allow(unused_imports)]
pub use ripplethree::*;
mod titlestyleface;
#[allow(unused_imports)]
pub use titlestyleface::*;
mod gotomore;
#[allow(unused_imports)]
pub use gotomore::*;
mod seqholes;
#[allow(unused_imports)]
pub use seqholes::*;
mod exportagain;
#[allow(unused_imports)]
pub use exportagain::*;
mod tracklockall;
#[allow(unused_imports)]
pub use tracklockall::*;
mod markselectionnote;
#[allow(unused_imports)]
pub use markselectionnote::*;
mod gapsnotelen;
#[allow(unused_imports)]
pub use gapsnotelen::*;
mod bindrag;
#[allow(unused_imports)]
pub use bindrag::*;
mod seqfacedialogscan;
#[allow(unused_imports)]
pub use seqfacedialogscan::*;
mod seqrelinkdocrel;
#[allow(unused_imports)]
pub use seqrelinkdocrel::*;
mod undostatusjump;
#[allow(unused_imports)]
pub use undostatusjump::*;
