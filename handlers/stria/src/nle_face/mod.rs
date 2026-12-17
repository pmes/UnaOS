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
        let lost = sources.seq_lost(); Face { core: timeline_core::face::State::default(), help_table: timeline_core::face::HelpTable::host(&keys_builtin()), clean: state.timeline.clone(), doc_path: None, state, sources: std::sync::Arc::new(sources), export: None, canvas, order, playing: false, labels, still: None, notes: timeline_core::face::NoteState { error: lost, ..Default::default() }, rate: 1, trans_still: None, meters: MixMeters::default(), surface: None, split: None, play: PlayAudio::default(), help: timeline_core::face::HelpState::default(), frame_saved: None, peaks: WavePeaks::default(),  slip_view: None, loudness: None, meter_hold: MeterHold::default(), info: None, export_queue: std::collections::VecDeque::new(), autosave: Autosave::default(), keymap: Keymap::default(), proxy: None, reel_paths: Vec::new(), pcache: PreviewCache::default(), proxy_queue: Vec::new(), proxy_hold: None, lcache: LabelCache::default(), export_preset: None, slip_hold: None, watched: Vec::new(), scan: NormalizeScan::default(), sources_gen: 0, reloaded: Vec::new(), entry: timeline_core::face::EntryState::default(), seq_offer: None, watch_at: None, stack_paint: None, watch_seen: WatchSeen::default(), laid: None, keys: keys_builtin(), seq_hole_cache: None, seq_count_cache: None, last_export: None, bin_view: Default::default(), binsort_sink: None, words: timeline_core::face::WordState::default(), looping: false, around: None, drag_shown: DragShown::default(), through_marks: false, recent: Vec::new(), seq_owed: Vec::new(), presets: &crate::nle_export::PRESETS, room_of: crate::nle_export::host_room, room_line: None }.source_mon_opened() // STRIASEQUNDOEXPORT (SR9936): no follow owed (file tail); STRIASEQPATH (SR9144): a document sequence pattern that failed to open is on the message row (nle.rs `Sources::seq_lost`); STRIASOURCEKEPT (SR9206): the document's saved source monitor loaded (file tail); STRIABINDRAGCANCELMARKS (SR10039): no bin carry (file tail); STRIASEQHOLESCOUNTALL (SR9842): no count kept (file tail)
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

// ---- STRIAGAPSNOTELEN (LEDGER SR9454): gaps all lengths and gaps longest (named tail block) ----
// `gaps all` writes each track's summed gap length after its count, `gaps: V1 2 gaps <length>, A1 1 gap <length>; 1
// common, <length>`, summed off the spans of the parent's one `track_gaps` call per track. `gaps longest` (taken by the
// parent `gaps_arg_word`) notes the longest gap on the gap words' track, `gaps: longest on V1 is <length> at <time>`
// (the gap's start; a tie takes the earlier; no gap: `gaps: none on V1`; no track: `gaps: <EditError>` as the bare word
// refuses). Lengths through `gaps_len`, points in time through `gaps_at` (the rule `gap_word` uses too). A view word: no
// commit, no undo step, not dirty, the playhead untouched.



impl Face {
}
// ---- STRIAMARKERMARKS (LEDGER SR9458): the marker-at-marks word's note and refusals (named tail block) ----
// `marker-at-marks` (the Mark In/Out button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-at-marks: 1 marker added` / `marker-at-marks: <n> markers added`), a
// refusal is `last_error` (`marker-at-marks: no in or out mark is set`, `marker-at-marks: every set mark already has a
// marker`, `marker-at-marks: <e>`).

impl Face {
    /// The `marker-at-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_at_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_at_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-at-marks: 1 marker added") } else { format!("marker-at-marks: {n} markers added") }));
            }
            Err(EditError::Marks) => self.notes.error = Some(String::from("marker-at-marks: no in or out mark is set")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-at-marks: every set mark already has a marker")),
            Err(e) => self.notes.error = Some(format!("marker-at-marks: {e}")),
        }
        Some(true)
    }
}

// ---- STRIATRANSITIONINFOMORE (LEDGER SR9460): from / to black and the joined clips (named tail block) ----
// The `transition-info` note says a fade from / to black after the kind (`D from black on V1 ..`, `D to black on V1 ..`;
// the model's two flags) and, for a plain transition, names the clips it joins after the ease (`, <outgoing reel> to
// <incoming reel>`), found by THE lookup `Track::transition_clips`.


// ---- STRIAMARKERCLEARMARKS (LEDGER SR9457): the marker-clear-marks word's note and refusals (named tail block) ----
// `marker-clear-marks` (the Clear Markers In Marks button) is timeline_core's `EditorState::verb` word (ONE commit); the
// face words the result: a success is the face `note` (`marker-clear-marks: 1 marker removed` / `marker-clear-marks: <n>
// markers removed`), a refusal is `last_error` (`marker-clear-marks: no in or out mark is set`, `marker-clear-marks: no
// marker between the marks`, `marker-clear-marks: <e>`).

impl Face {
    /// The `marker-clear-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_clear_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_clear_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = before.saturating_sub(self.state.timeline.markers.len());
                self.notes.set(Some((if n == 1 { String::from("marker-clear-marks: 1 marker removed") } else { format!("marker-clear-marks: {n} markers removed") }) + &straddle_note(self.state.marker_straddles()))); // STRIAMARKERMARKSRANGES (SR9495): the straddlers kept (file tail)
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-clear-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-clear-marks: no marker between the marks") + &straddle_refusal(self.state.marker_straddles())), // STRIAMARKERMARKSRANGES (SR9495): the straddlers named (file tail)
            Err(e) => self.notes.error = Some(format!("marker-clear-marks: {e}")),
        }
        Some(true)
    }
}

// ---- STRIASELECTMARKERCLIPS (LEDGER SR9463): the select-at-markers view word's note and refusals (named tail block) ----
// `select-at-markers` (the Select At Markers button) selects every clip starting on a marker through timeline_core's
// `EditorState::select_at_markers` (no commit: no undo step, not dirty). A success clears a stale error and notes
// `select-at-markers: 1 clip selected` / `select-at-markers: <n> clips selected`; a refusal is `last_error`, the selection
// kept: `select-at-markers: no marker` (marker-info's words), `select-at-markers: no clip starts on a marker`.

impl Face {
}

// ---- STRIASELECTHERE (LEDGER SR9461): the select-here note (named tail block) ----
// `select-here` runs through timeline_core's ONE verb dispatch (`EditorState::select_here`); a success is the face note
// `select-here: 1 clip selected` / `select-here: <n> clips selected` (n the whole set, link mates included); no clip under
// the playhead reads `select-here: no clip under the playhead` in `last_error`, the selection kept. A view word: no undo
// step, not dirty.

impl Face {
    /// STRIASELECTHERE: the `select-here` word, the selection it leaves on the note; `None` for any other word.
    fn select_here_word(&mut self, v: &str) -> Option<bool> {
        if v != "select-here" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let n = self.state.set.len();
                self.notes.set(Some(format!("select-here: {n} clip{} selected", if n == 1 { "" } else { "s" })));
            }
            Err(EditError::NoClip) => self.notes.error = Some(String::from("select-here: no clip under the playhead")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIAMARKERLIST (LEDGER SR9468): the marker-list view word's note; the one nearest-marker search (named tail block) ----
// `marker-list` (the Markers ? button) is a face view word like `marker-info`: no `EditorState::verb` call, no commit (no
// undo step, not dirty), the playhead, the selection and the marks untouched. It notes at most five markers around the
// marker under the playhead or the nearest one (`marker_near`, SR9440's search lifted here so both words read ONE search),
// that one in square brackets: `marker-list: [.. ]M1 <tc>, [M2 <tc>], M3 <tc>[ ..][; <n> markers]`, `.. ` when earlier
// markers are left out, ` ..` when later ones are, the count when more than five exist; `marker-list: no marker`. Times
// through `marker_tc` (THE `editor::jump_tc` rule).

impl Face {
}
// ---- STRIAPLAYAROUNDTC (LEDGER SR9465): play-around takes a timecode (named tail block) ----
// `play-around 00:00:01:12` / `play-around 00:00:00:05 2` / `play-around 0 00:00:00:08`: the parent `around_len`'s one
// closure reads an argument holding `:` through THE one timecode parser `timeline_core::edl::parse_tc` (made `pub`) into
// ticks, marked as frames so the parent `around_ticks` passes them through (a tick is a frame on `Timeline::new(fps)`); the
// limit is the same 30 seconds (00:00:00:01 to 00:00:30:00; 00:00:00:00 allowed in the pair, not both 0). A drop-frame,
// short or out-of-range timecode takes the widened refusal. A time base with no whole frame rate has no timecode: the word
// refuses by name and starts nothing. Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS (hundredths), NLE-PLAY-AROUND-FRAC-NTSC.

/// STRIAPLAYAROUNDTC (SR9465): the refusal for a timecode argument when the time base is not an integer fps.
fn around_no_tc(v: &str) -> String {
    let arg = v.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
    format!("play-around: {arg} is a timecode and the time base is not an integer fps")
}
// ---- STRIATRACKINFOHOVER (LEDGER SR9467): the track row under the pointer (named tail block) ----
// With nothing selected `track-info` describes the row under the pointer, head `track-info (hover)`: THE layout hit
// (`Layout::hit` through `Face::layout` at `Face::pointer`, the call `hovered_clip` makes) on a clip or an empty spot of a
// track. The ruler, off the band, no pointer or a live drag: no row, the parent's fallback. A selection wins.
// NLE-TRACK-INFO-HOVER-BUTTON built by SR9950 (`TRACK_INFO_BUTTON`: the Track ? button's form reads no pointer).

// ---- STRIATRACKINFOPAIRED (LEDGER SR9474): the paired crossfades in the track note (named tail block) ----
// An audio track's crossfade count is its explicit `Timeline::audio_xfades` records plus the crossfades a video transition
// implies on its cuts (`Timeline::audio_crossfade`, THE pairing rule, called per cut). A cut carrying both is ONE
// crossfade, the explicit one (`Timeline::crossfade_at` takes the record first; the record overrides the implied one).
// Read-only. NLE-TRACK-INFO-BLACK BUILT by SR9483 (`track_info_fades`: the fades from / to silence a BL transition implies).


// ---- STRIATRACKINFOBLACK (LEDGER SR9483): the BL fades in the track note (named tail block) ----
// An audio track's fades from / to silence a video transition from / to black implies, read through the model's OWN
// accessors the schedule reads: `Timeline::crossfade_at` at each clip's head (a fade, never a crossfade, when its partner
// is `Partner::Silence`: that only sits where no clip butts the head) and `Timeline::fade_to_silence` at each clip's tail.
// Printed `, <f> fade(s)` after the crossfade part, left out at zero. Read-only.


// ---- STRIAVIEWINFOMORE (LEDGER SR9472): the playhead and coverage clauses (named tail block) ----
// NLE-VIEW-INFO-PLAYHEAD. The `view-info` note (STRIAVIEWINFO above) gains, after its rows, how much of the timeline
// the shown span covers (`, <p>% of the timeline`: the shown ticks `first..=last` inside `0..end` over `end`, integer,
// 100 at most; left out when `Timeline::end` is 0) and, last, where the playhead stands against that span
// (`, playhead in view` / `, playhead <length> left of view` / `, playhead <length> right of view`). The edges are the
// parent's two `Layout::tick_at` ticks and the length goes through the parent's one time rule [`view_info_time`].


#[cfg(test)]
mod striaviewinfomore_tests {
    use super::*;

    /// A wheel zoom about x 319 keeps tick 39 there at zoom 16: the view is ticks 20..39 while the playhead stays at 0,
    /// 20 ticks left of it; 15 of the timeline's 35 ticks are shown. View only: no undo step, not dirty.
    #[test]
    fn striaviewinfomore_playhead_left() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.zoom_at(1, 319.0));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:20 .. 00:00:01:14, all rows, 42% of the timeline, playhead 00:00:00:20 left of view"));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, false, None));
        println!("striaviewinfomore: {:?}", f.notes.note);
    }

    /// The playhead at the end (35), then a wheel zoom about x 0: the view is ticks 0..19, the playhead 16 ticks right
    /// of it; 20 of 35 ticks are shown.
    #[test]
    fn striaviewinfomore_playhead_right() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.seek(35);
        assert!(f.zoom_at(1, 0.0));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:00:19, all rows, 57% of the timeline, playhead 00:00:00:16 right of view"));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (35, 0, false));
        println!("striaviewinfomore: {:?}", f.notes.note);
    }

    /// An empty timeline (every clip cleared) has no coverage clause; the playhead at 0 is in view.
    #[test]
    fn striaviewinfomore_empty_timeline() {
        let (mut tl, src) = synth_fixture();
        for t in &mut tl.tracks {
            t.clips.clear();
        }
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("view-info"));
        let note = f.notes.note.clone().unwrap_or_default();
        assert!(note.starts_with("view-info: ") && note.ends_with(", playhead in view") && !note.contains("% of the timeline"), "{note}");
        println!("striaviewinfomore: {note:?}");
    }

    /// The clauses alone: a span wider than the timeline caps at 100 %; a span past the end shows 0 %.
    #[test]
    fn striaviewinfomore_more_unit() {
        let (tl, _src) = synth_fixture();
        assert_eq!(view_info_more(&tl, 0, 0, 79), ", 100% of the timeline, playhead in view");
        assert_eq!(view_info_more(&tl, 0, 40, 79), ", 0% of the timeline, playhead 00:00:01:15 left of view");
        assert_eq!(view_info_more(&tl, 35, 0, 19), ", 57% of the timeline, playhead 00:00:00:16 right of view");
    }
}

// ---- STRIAWORDS (LEDGER SR9471): the words word lists the VERBS words a text names (named tail block) ----
// `words <text>` (the Words ? button sends the bare word) is a view word: it touches no state, so no undo step and the
// document is not dirty. It walks the ONE word list ([`VERBS`], in its order) for the words containing the text (ASCII
// case-insensitive) and names each word's first key through the parent's ONE lookup [`keys_for_in`] over [`Face::keys`]: a success is the face
// `note` (`words zoom: zoom- (-), zoom+ (+)`, at most [`WORDS_SHOWN`] then `; <n> words`; a bare `words` notes the
// count), a refusal `last_error` (`words: nothing matches '<text>'`).
// Owed: NLE-WORDS-KERNEL (the kernel Player's words), NLE-WORDS-ARGS (KEYS-only actions and argument words).


impl Face {
}
// ---- STRIAMARKEREVERY (LEDGER SR9459): the marker-every word's note and refusals (named tail block) ----
// `marker-every <step>` (seconds `10`, frames `12f` or a timecode `00:00:02:12`: STRIAMARKEREVERYTC SR9489; the Mark /10s
// button sends `marker-every 10`) is timeline_core's `EditorState::verb` word (ONE commit through SR9418's `mark_starts`);
// the face words the result: the plan's refusals first, from `EditorState::marker_every_ticks` (no verb call):
// `<w>: <MARKER_EVERY_FORMS>` (all three forms), `<w>: the timeline has no whole-number frame rate, so a step does not map
// to frames`, `<w>: the timeline is empty and no range is marked`, `<w>: <k> markers in one go is more than 500`; then a
// success is the face `note` (`marker-every <step>: 1 marker added` / `marker-every <step>: <k> markers added`) and nothing
// to add is `<w>: every <n>-second tick is marked` (frames / timecode: `every 12f tick is marked`).

impl Face {
    /// The `marker-every` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_every_verb(&mut self, v: &str) -> Option<bool> {
        use timeline_core::editor::{MARKER_EVERY_FORMS, MARKER_EVERY_MAX, MarkerEvery};
        let step = timeline_core::editor::marker_every_word(v)?;
        let w = v.trim();
        if let Err(why) = self.state.marker_every_ticks(step) {
            self.notes.error = Some(match why {
                MarkerEvery::Step => format!("{w}: {MARKER_EVERY_FORMS}"),
                MarkerEvery::NoRate => format!("{w}: the timeline has no whole-number frame rate, so a step does not map to frames"),
                MarkerEvery::Empty => format!("{w}: the timeline is empty and no range is marked"),
                MarkerEvery::TooMany(k) => format!("{w}: {k} markers in one go is more than {MARKER_EVERY_MAX}"),
            });
            return Some(true);
        }
        let (n, unit) = step.map_or((String::new(), String::new()), |s| (s.to_string(), s.unit_label()));
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let k = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if k == 1 { format!("marker-every {n}: 1 marker added") } else { format!("marker-every {n}: {k} markers added") }));
            }
            Err(EditError::Marker) => self.notes.error = Some(format!("{w}: every {unit} tick is marked")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(w, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIASELECTVIEW (LEDGER SR9473): select the clips wholly in view (named tail block) ----
// NLE-SELECT-VIEW. `select-view` (VERBS, the `Select View` button before help) selects every clip that lies wholly inside the
// shown span on the shown rows, read by the parent's [`Face::view_shown`] (the tick under the band's left edge to the tick
// under its last pixel column; the rows `Layout::row0` and the fit off `Layout::row0_max`), through the editor's ONE set
// road `EditorState::select_many` (no commit). No clip wholly in view refuses by name and keeps the selection. View state
// only: no `EditorState::verb`, no undo step, not dirty; the playhead, zoom, page and first row untouched (the new primary
// lies on a shown row, so `follow_primary` does not move the band). No editor fn: the span and rows are the face's layout.

impl Face {
}

#[cfg(test)]
mod striaselectview_tests {
    use super::*;

    /// The default 320x160 face shows ticks 0..39 and both rows: all six clips are wholly in view. View only: no undo step,
    /// not dirty, no error; the playhead, zoom and first row unchanged.
    #[test]
    fn striaselectview_selects_all_in_view() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("select-view"));
        assert_eq!(f.notes.note.as_deref(), Some("select-view: 6 clips selected"));
        assert_eq!(f.state.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)]);
        assert_eq!(f.state.selection, Some((0, 0)));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        assert_eq!((f.state.playhead, f.state.zoom, f.row0()), (0, timeline_core::editor::ZOOM_DEFAULT, 0));
        println!("striaselectview: {:?}", f.notes.note);
    }

    /// 320x100 at 64 px shows one row: track 0's three clips, then track 1's after `rows-down`; at zoom 16 with the playhead
    /// at 25 the page is ticks 20..39 and only [25,35) on track 1 is wholly in it.
    #[test]
    fn striaselectview_rows_and_page() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone()), (Some("select-view: 3 clips selected"), vec![(0, 0), (0, 1), (0, 2)]));
        assert!(f.verb("rows-down"));
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone()), (Some("select-view: 3 clips selected"), vec![(1, 0), (1, 1), (1, 2)]));
        assert!(f.verb("zoom+"));
        f.state.seek(25);
        assert!(f.verb("select-view"));
        assert_eq!((f.notes.note.as_deref(), f.state.set.clone(), f.state.selection), (Some("select-view: 1 clip selected"), vec![(1, 2)], Some((1, 2))));
        assert_eq!((f.state.playhead, f.row0(), f.state.undo_depth(), f.notes.error.take()), (25, 1, 0, None));
        println!("striaselectview: {:?}", f.notes.note);
    }

    /// At 32 px per tick with the playhead at 22 the page is ticks 20..29: no clip lies wholly in it, so the word refuses
    /// by name and the selection stays.
    #[test]
    fn striaselectview_refuses_and_keeps() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        f.state.zoom = 32;
        f.state.seek(22);
        assert!(f.verb("select-view"));
        assert_eq!(f.notes.error.take(), Some("select-view: no clip lies wholly in view".to_string()));
        assert_eq!((f.state.selection, f.state.undo_depth(), f.dirty()), (Some((0, 0)), 0, false));
        println!("striaselectview: refused at ticks 20..29");
    }

    /// `select-view` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaselectview_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("select-view").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIADRAGNOTE (LEDGER SR9466): every finished drag's note (named tail block) ----
// NLE-DRAG-NOTE. STRIAMOVENOTEDRAG's `drag_move_note` (the ONE hook on `Face::release`'s commit) hands every drag it does
// not word here. SR10228: ONE family, `<word>: <what> by <signed amount>, <where it lands>`, the same while dragging
// (with ` ..`) and after the release, so a person reads which clip or edge, which way, how far and the result:
// a move along its own rows `move: 1 clip by +<length>, at <start>` / `move: <n> clips by -<length>`,
// a trim `trim: <reel> in by +<length>, duration <length>` / `trim: <reel> out by -<length>, duration <length>`,
// a slip `slip: <reel> by +<length>, source in <time>`, a slide `slide: <reel> by +<length>, at <start>`,
// a transition edge `transition: in by -<length>, duration <length>` / `transition: out by +<length>, duration <length>`
// (the edge's own move, so a drag clamped at one tick says how far the edge really went); a marquee leaves none.
// The words `duration` and `transition` are the ones the typed length words leave (SR9818, SR991).
// The sign is the edge's or clip's move, later `+`, earlier `-`; the refusal line `drag: <EditError>` is untouched (a refusal never arrives). A written
// note sets `drag_noted`, so the `BrowserClick` a surface sends after the button-up does not clear it; the next taken
// message resets the flag and an input clears the note as before.


#[cfg(test)]
mod striadragnote_tests {
    use super::*;
    use timeline_core::TransitionKind;

    /// A 4-tick dissolve on V1's cut at 10 (NLE1's fixture; the widget's right edge zone at x 108..112, y 113 at zoom 8):
    /// its right edge dragged +24 px (3 ticks) leaves `transition: out by +00:00:00:03, duration 00:00:00:07` (SR10228); the
    /// trailing click keeps it.
    #[test]
    fn striadragnote_transition_edge_notes_length() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 110.0, y: 113.0, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserMouseMove(134.0, 113.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x: 134.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.state.selected_transition().map(|x| x.dur), Some(7));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"));
        face.on(&SMessage::BrowserClick(134.0, 113.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"), "the trailing click keeps it");
    }

    /// SR10228: the left edge dragged +48 px (6 ticks) past the 4-tick dissolve's far side lands the one-tick floor, and
    /// the note says how far the edge really went (+3), not how far the pointer went.
    #[test]
    fn striadragnote_transition_edge_clamped_names_the_real_move() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 82.0, y: 113.0, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserMouseMove(130.0, 113.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x: 130.0, y: 113.0, mods: 0, surface: 0 });
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.state.selected_transition().map(|x| x.dur), Some(1));
        assert_eq!(face.notes.note.as_deref(), Some("transition: in by +00:00:00:03, duration 00:00:00:01"));
    }
}
// ---- STRIARAZORNOTE (LEDGER SR9469): split-all / split-sel name what they cut on the face note (named tail block) ----
// NLE-SPLIT-ALL-NOTE. The two razor words go through timeline_core's ONE verb dispatch (one commit). After an accepted
// cut the editor's set holds exactly one pick per cut track (the right halves, `split_tracks`), so its length is the count:
// the note reads `<word>: 1 clip split` / `<word>: <n> clips split`. Nothing to cut (`NoClip`) reads true on the message
// line: `split-all: no clip under the playhead` / `split-sel: no selected clip under the playhead`; any other refusal
// (a cut inside a transition) reads `<word>: <EditError>` as every verb's does.
// STRIASPLITMARKSNOTE (SR9493, NLE-SPLIT-MARKS-NOTE): `split-marks` too; its set is the clips BETWEEN the marks, so its count is the
// cuts, read as the growth of the clip total around the one verb call (each split makes one clip two; a refusal commits nothing).
impl Face {
    /// STRIARAZORNOTE: `split-all` / `split-sel` through the one dispatch, the count on the note; `None` for any other word.
    fn razor_note_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "split-all" | "split-sel" | "split-marks") {
            return None;
        }
        let n0: usize = self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum(); let k = self.state.razor_locked(v); // STRIASPLITMARKSNOTE (SR9493): the clip total before the word; STRIARAZORALLLOCK (SR9820): the locked tracks the word skips (file tail)
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                let n = if v == "split-marks" { self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum::<usize>() - n0 } else { self.state.set.len() }; // STRIASPLITMARKSNOTE (SR9493): split-marks counts its cuts
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::razor_note(v, n, k))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(EditError::NoClip) => self.notes.error = Some(timeline_core::face::notes::razor_no_clip(v)),
            Err(e) => self.notes.error = Some(timeline_core::face::notes::razor_locked_text(v, e, k)),
        }
        Some(true)
    }
}
// ---- STRIADOCINFOPATH (LEDGER SR9475): doc-info path and what the document holds (named tail block) ----
// NLE-DOC-INFO-PATH. `doc-info path` notes the document's whole path (lossy, as the name is written) or
// `doc-info: untitled, no path`; any other argument refuses `doc-info: '<arg>' is not path`. The bare note gains
// `, <n> clips on <k> tracks, ends at <time>` (`, empty` for a timeline with no clip). A view word: no walk, no commit.

impl Face {
    /// STRIADOCINFOPATH: `, <n> clip(s) on <k> track(s), ends at <time>`, or `, empty` with no clip on any track.
    fn doc_info_holds(&self) -> String {
        timeline_core::face::info::doc_info_holds(&self.state.timeline) // STRIAFACENOTES (SR1319): timeline_core::face's
    }
}

// ---- STRIAMARKERKEEPMARKS (LEDGER SR9479): the marker-keep-marks word's note and refusals (named tail block) ----
// `marker-keep-marks` (the Keep Markers In Marks button) is timeline_core's `EditorState::verb` word (ONE commit through the
// parent's one removal walk); the face words the result: a success is the face `note` (`marker-keep-marks: 1 marker
// removed` / `marker-keep-marks: <n> markers removed`), a refusal is `last_error` (`marker-keep-marks: no in or out mark is
// set`, `marker-keep-marks: no marker outside the marks`, `marker-keep-marks: <e>`).

impl Face {
    /// The `marker-keep-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_keep_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_keep_marks_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = before.saturating_sub(self.state.timeline.markers.len());
                self.notes.set(Some((if n == 1 { String::from("marker-keep-marks: 1 marker removed") } else { format!("marker-keep-marks: {n} markers removed") }) + &straddle_note(self.state.marker_straddles()))); // STRIAMARKERMARKSRANGES (SR9495): the straddlers kept (file tail)
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-keep-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-keep-marks: no marker outside the marks") + &straddle_refusal(self.state.marker_straddles())), // STRIAMARKERMARKSRANGES (SR9495): the straddlers named (file tail)
            Err(e) => self.notes.error = Some(format!("marker-keep-marks: {e}")),
        }
        Some(true)
    }
}
// ---- STRIATRANSITIONLIST (LEDGER SR9478): a track's transitions on the note (named tail block) ----
// `transition-list` is a VIEW word: it writes the face note and nothing else, no undo step, not dirty, the playhead, the
// selection and the marks untouched. The track is the selected transition's, else the selected clip's, else the last
// video track (schedule `top`'s ranking): `transition-list: V1: D <time>, [W001 <time>], D to black <time>`, at most
// five items centred on the selected transition (in square brackets) or else from the first, `.. ` / ` ..` where others
// are left out, then `; <n> transitions` when more than five exist. Each item through the parent's fns (`edl::kind_code`,
// `transition_info_more`'s black words, `transition_info_tc`, `transition_info_label`). A track with none: `transition-list:
// no transition on <label>`; no track: `transition-list: no such track` in `last_error`. Owed NLE-TRANSITION-LIST-KERNEL
// (the Player has no note line), NLE-TRANSITION-LIST-KEY (no key or chord).

impl Face {
}

// ---- STRIAGAPLONGEST (LEDGER SR9476): gap-longest, the playhead to the longest gap (named tail block) ----
// `gap-longest` (VERBS, the transport's `Longest Gap` button; taken by the parent `gap_word`, the gap words' one
// dispatch) moves the playhead to the start of the longest gap of the gap words' track (`EditorState::gap_words_track`),
// the gap found by `gaps_extreme` (the search `gaps longest` notes; a tie takes the earlier), landing through
// `EditorState::seek`, the fn `gap-next` / `gap-prev` land through. The note is the gap words' `gap-longest: gap <start>
// - <end>`. No gap: `gap-longest: no gap on <label>`; no track: `gap-longest: <EditError>`; a refusal leaves the note.
// A view word: no commit, no undo step, not dirty, the selection untouched. Owed: NLE-GAP-LONGEST-KEY,
// NLE-GAP-LONGEST-KERNEL.

impl Face {
}
// ---- STRIAMARKERSNAP (LEDGER SR9477): the marker-snap word's note and refusals (named tail block) ----
// `marker-snap` (the Snap Markers button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-snap: 1 marker moved` / `marker-snap: <n> markers moved`), a refusal is
// `last_error` (`marker-snap: no marker`, `marker-snap: no marker within one second of a free clip edge`,
// `marker-snap: <e>`).

impl Face {
    /// The `marker-snap` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_snap_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_snap_word(v) {
            return None;
        }
        let before: Vec<i64> = self.state.timeline.markers.iter().map(|m| m.at).collect();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                // A landing tick held no marker before (a marker on an edge never moves), so this counts the moves.
                let n = self.state.timeline.markers.iter().filter(|m| before.binary_search(&m.at).is_err()).count();
                self.notes.set(Some(if n == 1 { String::from("marker-snap: 1 marker moved") } else { format!("marker-snap: {n} markers moved") }));
            }
            Err(EditError::Marker) if before.is_empty() => self.notes.error = Some(String::from("marker-snap: no marker")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-snap: no marker within one second of a free clip edge")),
            Err(e) => self.notes.error = Some(format!("marker-snap: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAWORDSARGS (LEDGER SR9484): words lists the KEYS-only actions too (named tail block) ----
// `words <text>` walks the KEYS actions that are not VERBS words after the words (one walk, one filter, one lookup
// [`keys_for`], one cap [`WORDS_SHOWN`]): each reads `<action> (<first key>)`. The actions come from the parent's ONE
// table accessor [`key_table`], deduped, in table order. The count suffix says `words and actions` when an action is
// among the hits; the bare note counts both kinds. NLE-WORDS-SYNTAX BUILT by SR9937 (STRIAWORDSSYNTAX tail block).


// ---- STRIASELECTSAMEATTRS (LEDGER SR9480): the select-same-attrs note on the face's note road (named tail block) ----
// `select-same-attrs` goes through timeline_core's ONE verb dispatch (`EditorState::select_same_attrs`, no commit); a
// success puts `select-same-attrs: <n> clips selected` (the primary counted) on [`Face::note`]; a refusal reads
// `<word>: <EditError>` in `last_error` through the parent's `match_attrs_word`.
impl Face {
    /// STRIASELECTSAMEATTRS: the success note of `select-same-attrs` over the selected set; `None` for any other word.
    fn select_same_note(&self, v: &str) -> Option<String> {
        timeline_core::face::notes::select_same_note(&self.state, v) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIATRACKLIST (LEDGER SR9487): the track-list view word's note (named tail block) ----
// `track-list` lists every track on the face note: the video tracks from the top (the largest video index) down, then the
// audio tracks from A1, each `<label> <n> clip(s)` or `<label> empty` through SR9423's label and count fns, the primary
// selection's track label in brackets, at most eight then ` ..; <n> tracks`; no track: `track-list: no track`. A view
// word: read-only calls only, no undo step, the timeline, playhead, selection and marks untouched. Owed
// NLE-TRACK-LIST-KEY, NLE-TRACK-LIST-KERNEL.

impl Face {
}

// ---- STRIASELECTIONLIST (LEDGER SR9488): the selection-list word's note (named tail block) ----
// NLE-SELECTION-LIST. `selection-list` is a view word: it writes the face note listing the selected clips in set order
// (track, then index) and changes nothing (no `commit`, no undo step, the document stays clean, playhead, selection and
// marks untouched). Each entry is `<reel> on <V1> at <time>` through the parent's `selection_label` / `selection_tc`, the
// primary's in square brackets. At most five entries, then ` ..; <n> clips`; when the primary falls past the fifth, the
// first four, then ` .., ` and the primary, then the count. Nothing selected: `selection-list: none`. Owed
// NLE-SELECTION-LIST-KERNEL (the Player has no note line), NLE-SELECTION-LIST-KEY (no key or chord).

impl Face {
}
// ---- STRIASOURCELIST (LEDGER SR9486): `source-list`, each source's clip count in bin order (named tail block) ----
// A view word (no undo step, not dirty, the playhead, the selection and the marks untouched): the face note
// `source-list: A 3 clips, B 1 clip, C unused` (each source's reel and its clip count over every track, in bin order; a
// zero count reads `unused`), at most six then ` ..; <n> sources`; no source is `source-list: no source`; any
// `source-list <x>` is the usage line. The counts come from ONE private pass (`source_clip_counts`): timeline_core's
// `Timeline::unused_sources` lists only the unused ids and gives no count, so it is not called (a zero count IS unused).
impl Face {
}
// ---- STRIAVIEWSELECTION (LEDGER SR9490): bring the selection into view (named tail block) ----
// NLE-VIEW-SELECTION. `view-selection` (VERBS, the `View Selection` button before help) brings the selection into view
// without changing it: the primary's row through the face's one band move [`Face::show_row`], and, when the selection's
// span `[s, e)` (the set's first `at` to its last `end`) is not wholly inside the parent's shown ticks ([`Face::view_shown`]),
// the page starts at `s` through the face's one page road besides the playhead: the wheel anchor `Face.view` (written by
// `Face::zoom_at`), anchored at the unmoved playhead so `Face::layout` keeps it until the playhead leaves the shown page.
// Nothing selected refuses by name; a selection wholly in view (span and primary row) notes so and moves nothing. View
// state only: no `EditorState::verb`, no undo step, not dirty; the playhead, zoom and selection untouched.
impl Face {
}
#[cfg(test)]
mod striaviewselection_tests {
    use super::*;
    /// Nothing selected: the word refuses by name and moves nothing.
    #[test]
    fn striaviewselection_refuses_nothing_selected() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.error.take(), Some("view-selection: nothing is selected".to_string()));
        assert_eq!((f.layout().t0, f.row0(), f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, 0, 0, false));
        println!("striaviewselection: refused with nothing selected");
    }
    /// The default 320x160 face shows ticks 0..39 and both rows: clip (0,0) [0,10) is already in view.
    #[test]
    fn striaviewselection_already_in_view() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: the selection is already in view"));
        assert_eq!((f.layout().t0, f.row0(), f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, 0, false, None));
        println!("striaviewselection: {:?}", f.notes.note);
    }
    /// At 32 px per tick the page is 10 ticks: selecting (1,2) [25,35) moves the page to start at 25 with the playhead
    /// left at 0; a set (0,1) [10,20) + (1,2) from page 0 starts the page at 10 and names the primary's row 1.
    #[test]
    fn striaviewselection_moves_page_not_playhead() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
        f.state.zoom = 32;
        f.state.select(1, 2).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:01:00 .. 00:00:01:09, row 2"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.zoom, f.state.selection), (25, 0, 32, Some((1, 2))));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        let (_, src) = synth_fixture();
        let mut g = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        g.state.zoom = 32;
        g.state.select_many(&[(0, 1), (1, 2)], false);
        assert!(g.verb("view-selection"));
        assert_eq!(g.notes.note.as_deref(), Some("view-selection: showing 00:00:00:10 .. 00:00:00:19, row 1"));
        assert_eq!((g.layout().t0, g.state.playhead, g.state.set.clone()), (10, 0, vec![(0, 1), (1, 2)]));
        println!("striaviewselection: {:?} / {:?}", f.notes.note, g.notes.note);
    }
    /// 320x100 at 64 px shows one row: selecting (1,0) [0,10) moves the band to row 1 and leaves the page at 0.
    #[test]
    fn striaviewselection_moves_band() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        f.state.select(1, 0).unwrap();
        assert_eq!(f.row0(), 0);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:00 .. 00:00:01:14, row 2"));
        assert_eq!((f.row0(), f.layout().t0, f.state.playhead, f.state.undo_depth(), f.notes.error.take()), (1, 0, 0, 0, None));
        println!("striaviewselection: {:?}", f.notes.note);
    }
    /// `view-selection` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaviewselection_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("view-selection").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIACLIPLIST (LEDGER SR9485): the clip-list word lists the clips around the playhead (named tail block) ----
// `clip-list` is a view word: on the primary selection's track (nothing selected: the highest video track) it notes at
// most five clips around the playhead, `clip-list: V1: A <time>, [B <time>], A <time>`, centred on the clip under the
// playhead (in square brackets) or else the first clip after it (else the last clip), `.. ` / ` ..` where others are left
// out, then `; <n> clips` when more than five exist. A track with no clip notes `clip-list: no clip on <label>`; no track
// refuses `clip-list: no such track`. Labels and times through the parent's `clip_info_track` / `clip_info_time` (fold
// swaps `Timeline::track_label` / `timeline_core::editor::jump_tc`), the reel through `clip_info_reel`. No commit: undo,
// dirty, playhead, selection and marks untouched. Owed NLE-CLIP-LIST-KEY, NLE-CLIP-LIST-KERNEL.


impl Face {
}

// ---- STRIAMARKERMARKSRANGES (LEDGER SR9495): the straddling range markers in the two marks words' texts (named tail block) ----
// A range marker that straddles an export mark is removed by neither `marker-clear-marks` nor `marker-keep-marks`
// (timeline_core `marker_side`); the face counts them through `EditorState::marker_straddles` and appends the count to
// the note (`, 1 straddling kept`) and to the nothing-to-remove refusal (`, 1 straddles a mark` / `, <n> straddle a
// mark`). Zero appends nothing, so every text without a range marker is the parents'.


// ---- STRIASELECTHEREKIND (LEDGER SR9496): the select-here video|audio note (named tail block) ----
// `select-here video` / `select-here audio` run through timeline_core's ONE verb dispatch (`EditorState::select_here_kind`,
// the parent walk filtered by the track kind); a success is the note `select-here <kind>: <n> clip(s) selected` (n the
// whole set, link mates included); no clip of that kind under the playhead reads `select-here <kind>: no <kind> clip under
// the playhead` in `last_error`, the selection kept; any other argument `select-here: '<arg>' is not video or audio`. The
// bare word (or the word with blanks alone) stays the parent's `select_here_word`. A view word: no undo step, not dirty.
impl Face {
    /// STRIASELECTHEREKIND: the `select-here <arg>` words and their note (blanks alone: the bare word's arm); `None` for
    /// any other word.
    fn select_here_kind_word(&mut self, v: &str) -> Option<bool> {
        let arg = v.strip_prefix("select-here ")?.trim();
        if arg.is_empty() {
            return self.select_here_word("select-here");
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let n = self.state.set.len();
                self.notes.set(Some(format!("select-here {arg}: {n} clip{} selected", if n == 1 { "" } else { "s" })));
            }
            Err(EditError::NoClip) => self.notes.error = Some(format!("select-here {arg}: no {arg} clip under the playhead")),
            Err(EditError::NotKind) => self.notes.error = Some(format!("select-here: '{arg}' is not video or audio")),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAMARKERRENUMBER (LEDGER SR9494): the marker-renumber word's note and refusals (named tail block) ----
// `marker-renumber` (the Renumber Markers button) is timeline_core's `EditorState::verb` word (ONE commit); the face words
// the result. Refusals first, from the plan (no verb call): `marker-renumber: no marker`, `marker-renumber: no marker has
// an M<n> name`, `marker-renumber: the one auto-named marker already reads M1` / `marker-renumber: the <k> auto-named
// markers already run M1 to M<k> in time order`; a success is the face `note` (`marker-renumber: 1 marker renamed` /
// `marker-renumber: <n> markers renamed`, only names that changed counted).

impl Face {
    /// The `marker-renumber` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_renumber_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_renumber_word(v) {
            return None;
        }
        let w = v.trim();
        let auto = self.state.timeline.markers.iter().filter(|m| timeline_core::editor::marker_auto(&m.name)).count();
        let n = self.state.marker_renumber_plan().len();
        let refusal = if self.state.timeline.markers.is_empty() {
            Some(format!("{w}: no marker"))
        } else if auto == 0 {
            Some(format!("{w}: no marker has an M<n> name"))
        } else if n == 0 {
            Some(if auto == 1 { format!("{w}: the one auto-named marker already reads M1") } else { format!("{w}: the {auto} auto-named markers already run M1 to M{auto} in time order") })
        } else {
            None
        };
        if let Some(r) = refusal {
            self.notes.error = Some(r);
            return Some(true);
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => self.notes.set(Some(if n == 1 { format!("{w}: 1 marker renamed") } else { format!("{w}: {n} markers renamed") })),
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(w, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

// ---- STRIAGAPSHORTEST (LEDGER SR9499): gaps shortest and gap-shortest (named tail block) ----
// The twin of `gaps longest` / `gap-longest`, with no new fn: the parents' one search `gaps_extreme` takes which end to
// pick (`shortest`; a tie takes the earlier at both ends), `gaps_arg_word` takes `shortest` and hands it to
// `gaps_longest_word` as the note's end word, `gaps: shortest on V1 is <length> at <time>`, and the gap words' one
// dispatch `gap_word` hands the word itself to `gap_longest_word`, which lands `gap-shortest` on the shortest gap's
// start through `EditorState::seek` with the note `gap-shortest: gap <start> - <end>` (no gap: `gap-shortest: no gap
// on <label>`; no track: `gap-shortest: <EditError>`). The refusal names all three: `gaps: '<arg>' is not all, longest
// or shortest`. VERBS `gap-shortest` before `help`; stria-view `Shortest Gap`. A view word: no commit, no undo step,
// not dirty, the selection untouched. Owed: NLE-GAP-SHORTEST-KEY, NLE-GAP-SHORTEST-KERNEL.
// ---- STRIADRAGLIVE (LEDGER SR9491): the live drag line (named tail block) ----
// NLE-DRAG-NOTE-LIVE. While a drag is live the message row says what the release would do, in the finished note's words
// (STRIADRAGNOTE's ONE `drag_note_text`) with ` ..` after them: `Face::hover` calls `drag_live` when the drag changed on
// that move, and it words the drag from `Drag::shown` (the scratch commit the painter previews), so a move onto another
// row reads `move: 2 clips to V2 ..`. A drag that has not moved, would refuse, or is a marquee or a scrub shows nothing. A
// pointer move never clears the note (`clear_note`); Escape / cancel / a press clear it as inputs; the release clears it
// before the commit's note is written, so a refusal leaves only its `drag: <EditError>` line.

impl Face {
    /// STRIADRAGLIVE: the live line for the live drag; see the block comment.
    fn drag_live(&mut self) {
        let Some(d) = self.core.drag else { return };
        self.notes.set(timeline_core::face::notes::drag_live(&self.state, &d)); // STRIAFACENOTES (SR1320): timeline_core::face's live line
    }
}

#[cfg(test)]
mod striadraglive_tests {
    use super::*;
    use timeline_core::TransitionKind;

    /// STRIADRAGNOTE's transition fixture: the right edge dragged +24 px (3 ticks) reads `transition: out by +00:00:00:03,
    /// duration 00:00:00:07 ..` while the button is held (nothing committed), and the release leaves the same line without
    /// ` ..` (SR10228).
    #[test]
    fn striadraglive_transition_edge_live_line() {
        let (tl, src) = synth_fixture();
        let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.on(&SMessage::BrowserButton { down: true, x: 110.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.notes.note, None, "a drag that has not moved shows nothing");
        face.on(&SMessage::BrowserMouseMove(134.0, 113.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07 .."));
        assert_eq!((face.state.selected_transition().map(|x| x.dur), face.state.undo_depth()), (Some(4), 0), "nothing committed yet");
        face.on(&SMessage::BrowserButton { down: false, x: 134.0, y: 113.0, mods: 0, surface: 0 });
        assert_eq!(face.notes.note.as_deref(), Some("transition: out by +00:00:00:03, duration 00:00:00:07"));
    }
}


// ---- STRIATRANSITIONPICK (LEDGER SR9497): pick the n-th transition of the listed track (named tail block) ----
// `transition-pick <n>` selects the n-th transition (1-based, in time order) of the track `transition-list` lists
// (`transition_list_track`), through THE select-transition road `EditorState::select_transition` (it drops the clip
// selection), and writes `transition_info_line` (THE one info wording) as the note. A VIEW word: no undo step, not dirty,
// the playhead untouched (the step words `transition-next` .. seek; this does not). Refusals in `last_error`, each naming
// the count. Owed NLE-TRANSITION-PICK-KERNEL, NLE-TRANSITION-PICK-KEY, NLE-TRANSITION-PICK-SEEK.

impl Face {
}

// ---- STRIAKEYOF (LEDGER SR9502): the key-of word names the action a key fires (named tail block) ----
// `key-of <key name>` (the Key Of ? button sends the bare word) is a view word: it touches no state, so no undo step
// and the document is not dirty. The name is matched whole, ASCII case-sensitive, against the parent's ONE key table
// [`Face::keys`] (SR9889) as the key road matches it, or against a key's shown name through the ONE [`key_label`] (`Space` finds
// the space key). A success is the face `note` (`key-of Ctrl+Alt+Shift+I: marker-clips (drop a marker at every clip
// start)`, the phrase through the ONE [`help_phrase`] and left out when it is the action itself; `key-of F5: no
// action`), the bare word a refusal `last_error` (`key-of: name a key (key-of <key name>)`).
// Owed: NLE-KEY-OF-KERNEL (the kernel Player names the action of an EDIT_KEYS key).

/// The action the key named `name` fires: the first [`key_table`] entry whose name is `name`, or whose shown name
/// ([`key_label`]) is `name`. `None` when no key of that name fires anything.
pub fn action_of(name: &str) -> Option<&'static str> {
    action_of_in(key_table(), name) // STRIAKEYFORHELP (SR9889): the one find, over the built-in table
}

impl Face {
}

// ---- STRIAPLAYHEADSNAP (LEDGER SR9500): the playhead-snap word's note and refusals (named tail block) ----
// `playhead-snap` (the Snap Playhead button) is timeline_core's `EditorState::verb` view word (no commit); the face words
// the result: a move is the face `note` (`playhead-snap: <tc>, <length> earlier` / `later`, both by THE tc rule
// `timeline_core::editor::jump_tc`, the length on the distance moved), a still playhead is `last_error` from
// `EditorState::playhead_snap_target` (`playhead-snap: already on an edge or a marker`, `playhead-snap: no clip edge or
// marker to snap to`).

impl Face {
    /// The `playhead-snap` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn playhead_snap_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::playhead_snap_word(v) {
            return None;
        }
        let ph = self.state.playhead;
        if let Err(e) = self.state.verb(v).unwrap_or(Ok(())) {
            self.notes.error = Some(format!("playhead-snap: {e}"));
            return Some(true);
        }
        let now = self.state.playhead;
        if now != ph {
            let tl = &self.state.timeline;
            let dir = if now < ph { "earlier" } else { "later" };
            self.notes.set(Some(format!("playhead-snap: {}, {} {dir}", timeline_core::editor::jump_tc(tl, now), timeline_core::editor::jump_tc(tl, (now - ph).abs()))));
        } else {
            self.notes.error = self.state.playhead_snap_target().err().map(|e| format!("playhead-snap: {e}"));
        }
        Some(true)
    }
}
// ---- STRIACLIPBOARDNOTE (LEDGER SR9501): the clipboard-info word's note (named tail block) ----
// NLE-CLIPBOARD-INFO. `clipboard-info` (a VERBS word, the `Clipboard ?` button) reads the editor's clipboard (SR854's pub
// `EditorState.clipboard`: each entry the track index and kind recorded at copy time, and the clip) and leaves the face
// note `clipboard-info: <n> clip(s) from <tracks>, <length>` or `clipboard-info: empty`. A view word: no edit, no undo
// step, not dirty; the playhead, the selection and the marks untouched. Owed: NLE-CLIPBOARD-INFO-KEY,
// NLE-CLIPBOARD-INFO-KERNEL, NLE-CLIPBOARD-INFO-STALE-TRACK.

impl Face {
}


// ---- STRIAVIEWTRANSITION (LEDGER SR9507): view-selection shows a selected transition (named tail block) ----
// NLE-VIEW-SELECTION-TRANSITION. The parent's span-and-row choice, lifted into one fn so `view-selection` keeps one road:
// a clip selection gives the primary's row and the set's first `at` to its last `end` (exactly the parent's fold); with
// no clip selected, the selected transition (`EditorState::selected_transition`) gives its track's row and its tick span
// `at .. at + dur`, the span timeline_core view's `Layout::transition_rect` draws; neither selected is `None` (the
// parent's refusal). Everything after (the in-view test, `Face::show_row`, the anchor `Face.view`, the note) is shared.

impl Face {
}

#[cfg(test)]
mod striaviewtransition_tests {
    use super::*;

    /// The fixture with a 4-tick dissolve on V1's cut at 10, that transition selected (no clip).
    fn transition_face(size: (u32, u32)) -> Face {
        let (tl, src) = synth_fixture();
        let mut st = EditorState::new(tl);
        st.timeline = st.timeline.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        st.select_transition(0, 0).unwrap();
        Face::new(st, src, size, PixelOrder::Rgba, false)
    }

    /// At 32 px per tick the page is 10 ticks (0..9): the transition [10,14) moves the page to start at 10, playhead kept.
    #[test]
    fn striaviewtransition_moves_page() {
        let mut f = transition_face((320, 160));
        f.state.zoom = 32;
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:10 .. 00:00:00:19, row 1"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.zoom, f.state.transition, f.state.selection), (10, 0, 32, Some((0, 0)), None));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// At the default zoom the face shows ticks 0..39 and both rows: the transition is already in view.
    #[test]
    fn striaviewtransition_already_in_view() {
        let mut f = transition_face((320, 160));
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: the selection is already in view"));
        assert_eq!((f.layout().t0, f.row0(), f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, 0, 0, false, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// A clip selected beside the transition wins: (1,2) [25,35) at 32 px starts the page at 25; the transition stays selected.
    #[test]
    fn striaviewtransition_clip_wins() {
        let mut f = transition_face((320, 160));
        f.state.zoom = 32;
        f.state.select(1, 2).unwrap();
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:01:00 .. 00:00:01:09, row 2"));
        assert_eq!((f.layout().t0, f.state.playhead, f.state.transition), (25, 0, Some((0, 0))));
        println!("striaviewtransition: {:?}", f.notes.note);
    }

    /// 320x100 after `rows+` shows one row: with the band on row 1, the transition on row 0 moves the band back to 0.
    #[test]
    fn striaviewtransition_moves_band() {
        let mut f = transition_face((320, 100));
        assert!(f.verb("rows+"));
        f.show_row(1);
        assert_eq!(f.row0(), 1);
        assert!(f.verb("view-selection"));
        assert_eq!(f.notes.note.as_deref(), Some("view-selection: showing 00:00:00:00 .. 00:00:01:14, row 1"));
        assert_eq!((f.row0(), f.layout().t0, f.state.playhead, f.state.undo_depth(), f.notes.error.take()), (0, 0, 0, 0, None));
        println!("striaviewtransition: {:?}", f.notes.note);
    }
}

// ---- STRIASAVENOTE (LEDGER SR9508): the save leaves a note (named tail block) ----
// NLE-SAVE-NOTE. A successful `save` (the word, Ctrl+s / Meta+s, the button, the witness token) leaves the face note
// `save: <name><holds>` (the name through `doc_info_name`, the holds through the parent's `doc_info_holds`), or
// `save: <name>, nothing changed` when the face was clean before the write; `save` still writes either way and its
// refusals, file, saved state and return value are untouched.

impl Face {
    /// STRIASAVENOTE: [`Face::save`], and on success the save note (see the block comment); the result unchanged.
    /// SR10224: a declined autosave kept during the save (`note_keep`) is joined to the save line, so both are said once;
    /// a message standing on `last_error` is left for the user to read, never wiped by the success. SR10230: except the
    /// save's or autosave's own failure (`save_failed`), which the written document makes moot: the user reads the save line.
    fn save_noted(&mut self) -> Result<usize, String> {
        let changed = self.dirty();
        let before = self.notes.note.take();
        let r = self.save();
        let keep = self.notes.note.take();
        if r.is_err() {
            self.notes.set(keep.or(before));
            return r;
        }
        let failed = self.autosave.failed.take();
        if failed.is_some() && self.notes.error == failed {
            self.notes.error = None;
        }
        self.notes.set(Some(timeline_core::face::notes::save_note(&self.doc_info_name(), &self.doc_info_holds(), changed, keep))); // STRIAFACENOTES (SR1321): timeline_core::face's text
        r
    }
    /// SR10230: a save or autosave failure on the message row, remembered as the save path's own so a later successful save
    /// clears it (and only it: a message that replaced it stands).
    fn save_failed(&mut self, line: String) {
        self.autosave.failed = Some(line.clone());
        self.notes.error = Some(line);
    }
    /// STRIASAVENOTE: the document's name, the path's last component (lossy), `untitled` without a path; the one name
    /// rule `doc-info` and the save note share (lifted from STRIADOCINFO's `doc_info_word`).
    fn doc_info_name(&self) -> String {
        timeline_core::face::info::doc_info_name(&self.facts()) // STRIAFACENOTES (SR1319): timeline_core::face's
    }
}

// ---- STRIADESELECTTRACK (LEDGER SR9506): the deselect-track view word's note (named tail block) ----
// `deselect-track` drops every clip on the primary's track from the selected set through timeline_core's ONE narrowing
// fn (`EditorState::deselect_track`) and keeps the rest, the first remaining pick the new primary; the note reads
// `deselect-track: <n> clip(s) on <label> dropped, <m> kept`, the label through SR9423's `track_info_label` taken
// before the call. Refusals in `last_error`, the selection kept: `deselect-track: every selected clip is on <label>`,
// `deselect-track: nothing selected`. A view word: no undo step, not dirty. Owed NLE-DESELECT-TRACK-KEY,
// NLE-DESELECT-TRACK-KERNEL.

impl Face {
}

// ---- STRIACLIPPICK (LEDGER SR9509): the clip-pick word selects the n-th clip of clip-list's track (named tail block) ----
// `clip-pick <n>` selects the n-th clip (1-based, in time order) of the track `clip-list` lists (the ONE track rule,
// `Face::clip_list_track`, lifted out of the parent's word) through THE select road `EditorState::select` (the linked
// mates come along), after clearing a selected transition as the face's click does, and notes the clip through the one
// note wording `clip_info_note` under the head `clip-pick`. A bare word, a number that is not 1 to the count, extra
// words, or a track with no clip refuse on `last_error` naming the count; no track refuses `clip-pick: no such track`.
// A view word: no commit, so undo, dirty, timeline, marks and playhead are untouched. Owed NLE-CLIP-PICK-KEY,
// NLE-CLIP-PICK-KERNEL.

impl Face {

}

// ---- STRIASOURCESELECT (LEDGER SR9510): `source-select <name>`, every clip of the named source selected (named tail block) ----
// A view word (no undo step, not dirty, the playhead and the marks untouched). The name is a source's reel as
// `source-list` prints it, matched whole and ASCII case-sensitive through timeline_core's `Timeline::source_by_reel` (two
// sources sharing a reel: the first in bin order). The source's first clip (track then time order) is found and
// `Timeline::uses_of(.., true)` lists every clip of its source; they are selected through the ONE select-set road
// (`EditorState::select_many`, not additive: the primary is the first pick in track then time order). The note is
// `source-select <name>: <n> clips selected` (`1 clip selected`). Refusals keep the selection: the bare word is the usage
// line, an unknown name `source-select: no source named <name>`, a source no clip plays `source-select: <name> is unused`.
// Not `used` / `used all`: those start from the selected clip and keep it as the primary; this starts from a name.
// STRIASOURCESELECTBINID (SR10137): everything after the name lookup is `source_select_pick`, shared with the bin's
// Ctrl / Cmd release, which hands over its row's own SourceId (so a duplicated reel's later row selects its own clips).
impl Face {
}

// ---- STRIAMARKERTRIMMARKS (LEDGER SR9512): the marker-trim-marks word's note and refusals (named tail block) ----
// `marker-trim-marks` (the Trim Markers To Marks button) is timeline_core's `EditorState::verb` word (ONE commit); `verb`
// drops the counts, so the face reads them from `EditorState::marker_straddles` before and after: a trimmed marker no
// longer straddles, a left one (its new start taken) still does. A success is the face `note` (`marker-trim-marks: 1
// marker trimmed` / `<n> markers trimmed`, with `, 1 left (its start is taken)` / `, <k> left (their starts are taken)`
// when any); a refusal is `last_error` (`no in or out mark is set`, `no marker straddles a mark`, `no marker trimmed, <k>
// left (...)`, `<e>`).

impl Face {
    /// The `marker-trim-marks` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_trim_marks_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_trim_marks_word(v) {
            return None;
        }
        let before = self.state.marker_straddles();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let left = self.state.marker_straddles();
                let n = before.saturating_sub(left);
                self.notes.set(Some((if n == 1 { String::from("marker-trim-marks: 1 marker trimmed") } else { format!("marker-trim-marks: {n} markers trimmed") }) + &trim_left(left)));
            }
            Err(e @ EditError::NoMarks(_)) => self.notes.error = Some(format!("marker-trim-marks: {e}")), // SR10230: the refusal names the missing mark
            Err(EditError::Marker) if before == 0 => self.notes.error = Some(String::from("marker-trim-marks: no marker straddles a mark")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-trim-marks: no marker trimmed") + &trim_left(before)),
            Err(e) => self.notes.error = Some(format!("marker-trim-marks: {e}")),
        }
        Some(true)
    }
}

/// STRIAMARKERTRIMMARKS (SR9512): the tail for `k` markers left because their new start is taken; empty at 0.
fn trim_left(k: usize) -> String {
    match k {
        0 => String::new(),
        1 => String::from(", 1 left (its start is taken)"),
        _ => format!(", {k} left (their starts are taken)"),
    }
}

// ---- STRIAMARKERPICK (LEDGER SR9511): the marker-pick view word lands on the n-th marker (named tail block) ----
// `marker-pick <n>` (the Pick Marker button sends `marker-pick 1`) is a face view word: no `EditorState::verb` call, no
// commit (no undo step, not dirty), the selection and the marks untouched. It counts SR894's ONE marker list
// `EditorState::jump_targets(Jump::Marker)` (time order, as `marker-list` / `marker-info` count), refuses a marker past
// `EditorState::jump_end()` (the marker jump's ONE landing limit: the jump skips it), else moves the playhead there through
// THE `EditorState::seek` and leaves the `marker-info` note (`marker_info_verb`, the ONE note road). Refusals on
// `last_error`: `marker-pick: no marker`, `marker-pick: no number, 1 to 3, 3 markers`, `marker-pick: 'x' is not 1 to 3,
// 3 markers`, `marker-pick: 7 is not 1 to 3, 3 markers`, `marker-pick: marker past the end at <tc>`.

impl Face {
}

// ---- STRIASELECTKIND (LEDGER SR9505): the select-video / select-audio words' note (named tail block) ----
// Both words run through timeline_core's ONE verb dispatch (`EditorState::select_kind`); a success is the face note
// `<word>: <n> clip(s) selected on <k> track(s)` (SR9423's `track_info_count` pluralises), k the distinct tracks of the
// sorted set; a timeline with no clip of the kind reads `<word>: no video clip` / `no audio clip` in `last_error`, the
// selection kept. A view word: no undo step, not dirty. Owed NLE-SELECT-KIND-KEY, NLE-SELECT-KIND-KERNEL.

impl Face {
    /// STRIASELECTKIND: a select-kind word through the one dispatch, the count on the note; `None` for any other word.
    fn select_kind_word(&mut self, v: &str) -> Option<bool> {
        let kind = match v {
            "select-video" => "video",
            "select-audio" => "audio",
            _ => return None,
        };
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                let mut ts: Vec<usize> = self.state.set.iter().map(|p| p.0).collect();
                ts.dedup();
                self.notes.set(Some(format!("{v}: {} selected on {}", track_info_count(self.state.set.len(), "clip"), track_info_count(ts.len(), "track"))));
            }
            Err(_) => self.notes.error = Some(format!("{v}: no {kind} clip")),
        }
        Some(true)
    }
}

// ---- STRIABINDRAG (LEDGER SR9981): a bin row dragged onto the tracks becomes the source drag (named tail block) ----
// SR885 / SR9025 owed NLE-BIN-DRAG. A press on a bin row arms SR9025's `BinGrab::Range`; the first move that leaves the
// bin upward (y < 0: the witness tree is `VStack[preview, transport, tracks, bin]`, so the bin sits directly below the
// tracks at the same x and bin (x, y) is tracks (x, y + canvas.1)) CARRIES it: SR9045's ONE load `Face::bin_load` puts
// the row's reel in the source monitor (replacing a loaded source and its marks), its marks set to the range the bin
// would lay (`view::bin_range` from the press x to the crossing x when at least `view::BIN_RANGE_MIN` px, else the reel's
// kept marks as `bin_load` read them, unset edges 0 / duration: NLE-BIN-DRAG-KEPT-MARKS, SR10006), and SR9081's `Face::begin_source_drag` begins THE
// drag model's `DragKind::Source` (Insert, as the bin click's `insert`). The platform's implicit grab keeps the moves and
// the release on the bin Surface: while that drag lives they are the existing `hover` / `release` in tracks pixels, so the
// tracks paint the reel laid at the drop and the release is ONE `EditorState::drop_source` (one commit, one undo step);
// released back over the bin, nothing is laid and the reel stays loaded; either way the monitor's marks return to the reel's kept marks after the release (SR10020). A thumb grab or a move inside the bin is as before.

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striabindrag_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with the bin on Surface 2.
    fn binned() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// Row B pressed and moved straight up onto V1 at tick 10 (B's start: the snap keeps it): the source drag lives with
    /// B loaded and marked 0..50 and V1 under the pointer, nothing committed; the release inserts B 0..50 at 10 on V1 and
    /// A1 in ONE undo step.
    #[test]
    fn striabindrag_row_carried_onto_v1_inserts_the_reel() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        assert!(f.on(&mv((x, yt - th))));
        assert_eq!(f.dragging().map(|d| (d.kind, d.to_track)), Some((DragKind::Source, 0)));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (None, None)))); // STRIABINDRAGKEPTMARKS (SR10006): B keeps no marks, so the carry sets none (0..50 at the drop)
        assert_eq!(f.core.bin.grab, None, "the range bar goes");
        assert_eq!((&f.state.timeline, f.state.undo_depth()), (&tl0, 0));
        assert!(f.on(&button(false, (x, yt - th))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, laid(&tl0, 0, 50, 10));
        assert_eq!((f.state.undo_depth(), f.dragging().is_none()), (1, true));
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// A drag along row B from the strip's start to its middle (SR9025's 0..25), then up onto V1 at tick 10: the carried
    /// range is the one the bin would lay.
    #[test]
    fn striabindrag_ranged_row_carries_its_range() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        let w = f.bin().unwrap().canvas.0;
        assert_eq!(view::bin_range(&f.state.timeline, w, 1, 20.0, 168.0), Some((0, 25)));
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        let (x, _) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// Carried onto V1, then moved back over the bin and released there: nothing laid, no undo step, B left loaded.
    #[test]
    fn striabindrag_released_over_the_bin_lays_nothing() {
        let mut f = binned();
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        f.on(&mv((x, yt - th)));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        f.on(&mv((x + 30.0, yb)));
        f.on(&button(false, (x + 30.0, yb)));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dragging().is_none()), (&tl0, 0, true));
        assert_eq!(f.state.source.as_ref().map(|m| m.src), Some(SourceId(1)));
    }

    /// A thumb grab moved above the bin carries nothing: no drag, nothing loaded.
    #[test]
    fn striabindrag_thumb_grab_does_not_carry() {
        let mut f = binned();
        assert!(f.on(&SMessage::BrowserResize(320, view::BIN_ROW_H, 2)));
        let (y0, _) = view::bin_thumb(&f.state.timeline, view::BIN_ROW_H, 0).unwrap();
        f.on(&button(true, (319.0, y0 as f64 + 1.0)));
        f.on(&mv((319.0, -5.0)));
        assert!(f.dragging().is_none());
        assert!(f.state.source.is_none());
    }
}

// ---- STRIABINDRAGKEPTMARKS (LEDGER SR10006): a whole-reel bin carry lays the reel's kept marks (named tail block) ----
// SR9981 owed NLE-BIN-DRAG-KEPT-MARKS. `Face::bin_carry_begin` (STRIABINDRAG tail) no longer overwrites the marks SR9045's
// `bin_load` read (SR9180's kept marks, through `load_source_at`) when the carry is not ranged: the monitor keeps mirroring
// the document and SR9081's `drop_source` lays `source_marked` (in or 0 .. out or duration). A ranged carry still sets the
// monitor's marks to its range for the drag (monitor only; after the release they return to the kept marks: SR10020). The bin click is unchanged: it still lays the
// whole reel, so on a reel with kept marks the click and the carry now differ (NLE-BIN-CLICK-KEPT-MARKS owed).

#[cfg(test)]
mod striabindragkeptmarks_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// B keeps 5..20; row B carried straight up onto V1 at tick 10: the monitor shows B's kept marks, the release inserts
    /// B 5..20 at 10 on V1 and A1 in ONE undo step, and undo restores the timeline with B's marks kept.
    #[test]
    fn striabindragkeptmarks_whole_reel_carry_lays_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        assert!(f.on(&mv((x, yt - th))));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
        assert!(f.on(&button(false, (x, yt - th))));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.state.timeline, laid(&tl0, 5, 20, 10));
        assert_eq!(f.state.undo_depth(), 1);
        assert!(f.verb("undo"));
        assert_eq!(f.state.timeline, tl0);
    }

    /// B keeps an in mark only (30): the carry lays B 30..50 (the unset out is the reel's end) and the monitor's marks
    /// stay the document's, the out unset.
    #[test]
    fn striabindragkeptmarks_in_only_lays_to_the_reel_end() {
        let mut f = kept((Some(30), None));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (x, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (x, yb)));
        f.on(&mv((x, yt - th)));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(30), None)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 30, 50, 10));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// B keeps 5..20 but the row is dragged along (SR9025's 0..25) before it leaves the bin: the range wins and B 0..25
    /// is laid at 10; B's kept marks on the document are untouched.
    #[test]
    fn striabindragkeptmarks_ranged_carry_lays_its_range() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        let (x, _) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.timeline.source(SourceId(1)).map(|s| s.marks), Some((Some(5), Some(20))));
    }
}

// ---- STRIABINDRAGRANGEMARKS (LEDGER SR10020): after a bin carry's release the monitor shows the reel's kept marks again (named tail block) ----
// SR10006 owed NLE-BIN-DRAG-RANGE-MARKS. A ranged carry sets the monitor's marks to its range for the drag (SR9081's
// `drop_source` and `Drag::shown` read only the monitor), and the parent left them there after the release, so the monitor
// stopped mirroring the reel's kept marks on the document. `Face::bin_carry_release` runs the existing `release`, then puts
// the monitor's marks back to the reel's kept marks (its document `Source.marks`, read as `load_source_at` reads them),
// laid or not. The seat's direction: a drag never overwrites marks the person kept, so the document's marks are written
// only by the mark words and a ranged lay keeps no marks by design; the drop stays ONE commit (one undo step). Keeping the
// carried range as the reel's marks is the other direction, Peter's to ask for. Escape mid-carry returns the monitor to
// the reel's kept marks too (NLE-BIN-DRAG-CANCEL-MARKS, SR10039: the shared "cancel" line's first link).

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

#[cfg(test)]
mod striabindragrangemarks_tests {
    use super::*;
    use timeline_core::{Mode, SourceId};

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// `tl` with B `a..z` inserted at tick `at` on V1 and A1.
    fn laid(tl: &Timeline, a: i64, z: i64, at: i64) -> Timeline {
        let c = Clip::new(SourceId(1), a, z, at);
        tl.place(0, c, Mode::Insert).unwrap().place(1, c, Mode::Insert).unwrap().link_laid(&[0, 1], c) // STRIALINKAUTOINSERT (SR9811): the AV lay links its pair
    }

    /// Row B dragged along (SR9025's 0..25), then up onto the tracks: the monitor holds the range for the drag.
    fn carry_ranged(f: &mut Face) {
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
    }

    /// B keeps 5..20; a ranged carry lays B 0..25 at 10 in ONE undo step, B's document marks stay 5..20 and the monitor
    /// shows them again after the release.
    #[test]
    fn striabindragrangemarks_laid_carry_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        carry_ranged(&mut f);
        assert_eq!(f.state.timeline, tl0, "the drag writes nothing on the document");
        let (x, yt) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.timeline.source(SourceId(1)).map(|s| s.marks), Some((Some(5), Some(20))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(5), Some(20))));
        assert_eq!(f.state.undo_depth(), 1);
    }

    /// B keeps 5..20; a ranged carry released back over the bin lays nothing, takes no undo step and leaves the monitor
    /// on B's kept marks.
    #[test]
    fn striabindragrangemarks_unlaid_carry_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        let yb = view::bin_point(1).1;
        carry_ranged(&mut f);
        f.on(&mv((198.0, yb)));
        f.on(&button(false, (198.0, yb)));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dragging().is_none()), (&tl0, 0, true));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
    }

    /// B keeps no marks; a ranged carry laid at 10 lays B 0..25 and the monitor shows no marks after the release.
    #[test]
    fn striabindragrangemarks_no_kept_marks_clears_the_monitor() {
        let mut f = kept((None, None));
        let tl0 = f.state.timeline.clone();
        let th = f.canvas.1 as f64;
        carry_ranged(&mut f);
        let (x, yt) = f.layout().point(0, 10);
        f.on(&mv((x, yt - th)));
        assert!(f.on(&button(false, (x, yt - th))));
        assert_eq!(f.state.timeline, laid(&tl0, 0, 25, 10));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
    }
}

// ---- STRIABINDRAGCANCELMARKS (LEDGER SR10039): Escape mid-carry returns the monitor to the reel's kept marks (named tail block) ----
// SR10020 owed NLE-BIN-DRAG-CANCEL-MARKS. Escape's cancel arm (`Face::key`'s "cancel", KEYS `Escape`) took a live bin
// carry's drag and left the carried range on the monitor until the next load. A source drag is also begun from the preview,
// where the monitor's marks may differ from the document by design (`EditorState::match_frame` writes the monitor only), so
// the face marks a bin carry (`bin_carried`: cleared by `begin_source_drag`, set by `bin_carry_begin` after it, cleared
// again when a carry ends). The cancel arm's FIRST link, `bin_carry_cancel` (a `|`: every existing link runs as before),
// restores the reel's kept marks for a live bin carry only, through the ONE restore `bin_carry_kept_marks` that
// `bin_carry_release` also calls. Nothing is written on the document: no commit, no undo step, no dirty. Owed
// NLE-BIN-DRAG-CANCEL-CLICK: after Escape mid-carry the button-up still reaches the bin Surface, and over a bin row it is the
// bin click (`bin_release` with no grab -> `bin_click`) and lays that row's whole reel; over the tracks it does nothing.

#[cfg(test)]
mod striabindragcancelmarks_tests {
    use super::*;
    use timeline_core::SourceId;

    fn button(down: bool, (x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods: 0, surface: 2 }
    }

    fn mv((x, y): (f64, f64)) -> SMessage {
        SMessage::BrowserMouseMove(x, y, 2)
    }

    fn escape(f: &mut Face) -> bool {
        f.on(&SMessage::BrowserKey("Escape".into()))
    }

    /// The split fixture (A, B on V1 / A1) with B keeping marks `m` on the document and the bin on Surface 2.
    fn kept(m: (Option<i64>, Option<i64>)) -> Face {
        let (tl, src) = synth_fixture();
        let tl = tl.set_source_marks(SourceId(1), m).unwrap();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).on_surfaces(0, 1).with_bin(2)
    }

    /// Row B dragged along (SR9025's 0..25), then up onto the tracks: the monitor holds the range for the drag.
    fn carry_ranged(f: &mut Face) {
        let th = f.canvas.1 as f64;
        let (_, yt) = f.layout().point(0, 10);
        let yb = view::bin_point(1).1;
        f.on(&button(true, (20.0, yb)));
        f.on(&mv((168.0, yb)));
        assert!(f.on(&mv((168.0, yt - th))));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(0), Some(25))));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
    }

    /// B keeps 5..20; Escape mid-carry drops the drag uncommitted and the monitor shows B's kept marks again; the document
    /// is untouched, no undo step, not dirty.
    #[test]
    fn striabindragcancelmarks_escape_returns_the_monitor_to_the_kept_marks() {
        let mut f = kept((Some(5), Some(20)));
        let tl0 = f.state.timeline.clone();
        carry_ranged(&mut f);
        assert!(escape(&mut f));
        assert!(f.dragging().is_none());
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.marks)), Some((SourceId(1), (Some(5), Some(20)))));
        assert_eq!((&f.state.timeline, f.state.undo_depth(), f.dirty()), (&tl0, 0, false));
    }

    /// B keeps no marks; Escape mid-carry leaves the monitor with no marks.
    #[test]
    fn striabindragcancelmarks_no_kept_marks_clears_the_monitor() {
        let mut f = kept((None, None));
        let tl0 = f.state.timeline.clone();
        carry_ranged(&mut f);
        assert!(escape(&mut f));
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((None, None)));
        assert_eq!(f.state.timeline, tl0);
    }

    /// After a carry released over the bin, the monitor's marks set by hand to 1..3 (monitor only, as `match_frame` leaves
    /// them); a preview Surface source drag cancelled by Escape keeps them: only a bin carry is restored.
    #[test]
    fn striabindragcancelmarks_preview_drag_escape_keeps_the_monitor_marks() {
        let mut f = kept((Some(5), Some(20)));
        let yb = view::bin_point(1).1;
        carry_ranged(&mut f);
        f.on(&mv((198.0, yb)));
        f.on(&button(false, (198.0, yb)));
        assert!(f.dragging().is_none());
        f.state.source.as_mut().unwrap().marks = (Some(1), Some(3));
        assert!(f.on(&SMessage::BrowserButton { down: true, x: 20.0, y: 10.0, mods: bandy::MOD_ALT, surface: 0 }));
        assert_eq!(f.dragging().map(|d| d.kind), Some(DragKind::Source));
        assert!(escape(&mut f));
        assert!(f.dragging().is_none());
        assert_eq!(f.state.source.as_ref().map(|m| m.marks), Some((Some(1), Some(3))));
    }
}

// ---- STRIABINMONITORUNUSEDLAY (LEDGER SR10012): the bin's plain click lays an unused sequence reel (named tail block) ----
// No fn of its own: `Face::bin_unused` takes its kinds from SR9919's `nle::Sources::feeds`, so an unused open image sequence
// reel's plain click (or row range) lays it on the first video track in ONE commit instead of falling to the word road.
// ---- STRIABINLOSTRANGE (LEDGER SR10019): a row range on a lost sequence row is refused by the click's text (named tail block) ----
// SR9187's lost rule, read by row: `Face::bin_lost_at` (the click, the Shift-load) hits its point then asks `bin_lost_row`;
// the release of a row range drag (`Face::bin_release`) asks `bin_lost_row` for the pressed row before `bin_lay`, so a lost
// sequence row's range is refused as `<reel>: lost: <why>` and lays nothing (no edit, no undo step, not dirty).

impl Face {
    /// STRIABINLOSTRANGE: the refusal for source row `i` when it is a lost sequence reel (`<reel>: lost: <why>`); `None`
    /// for any other row (SR9187's rule, moved from `bin_lost_at`). STRIAFACEBINB (LEDGER SR1310): the text note fn; its
    /// predicate reaches the core through [`BinSrc`]'s `BinFacts::lost`.
    fn bin_lost_row(&self, i: usize) -> Option<String> {
        lost_text(&self.sources, &self.state.timeline, i)
    }
}
// ---- STRIABINLOSTRANGEPAINT (LEDGER SR10030): no range bar on a lost sequence row (named tail block) ----
// No fn of its own: SR9025's `Face::bin_range_paint` guard asks SR10019's `Face::bin_lost_row` for the armed row, so a row
// the release will refuse (`<reel>: lost: <why>`) paints no bar during its drag; every other row paints as before.
// ---- STRIATRACKORDERDRAG (LEDGER SR9988): drag a track header onto another (named tail block) ----
// NLE-TRACK-ORDER-DRAG: while the header column shows (SR9038), a press on a row's header (`Layout::header_at`) holds that
// track (`track_grab`) instead of beginning a marquee; the release on ANOTHER header moves the held track to that slot
// through timeline_core's `EditorState::move_track_to` (SR877's same-kind swaps, ONE commit, one undo step). A release on
// the same header or off the column is the click it always was (`pick_header`: THE `target` word). The message row names
// the move as SR922's line does, the tracks named as they were before it: `track drag: A1 below A2`; a refusal is
// `track drag: <why>` (kinds differ, a locked track, an implied crossfade). The drop line and live note while held are
// NLE-TRACK-ORDER-DRAG-PAINT (SR10021's block below); Escape drops the hold (NLE-TRACK-ORDER-DRAG-ESC, SR10005's block below).



impl Face {
    /// The release of a held header on another header (`face::release`'s `Track`, STRIAFACEDRAG SR1308): the move (or its
    /// refusal) on the message row, the tracks named as they were before it; the meters follow the move.
    fn track_moved_say(&mut self, from: usize, to: usize, names: &(String, String), mark: (usize, usize), r: Result<(), EditError>) -> bool {
        self.notes.error = Some(timeline_core::face::notes::track_moved_note(from, to, names, &r)); // STRIAFACENOTES (SR1320): timeline_core::face's text; STRIATRACKORDERDRAGPAINT (SR10021): named as the tracks were before the move, on the error line as before
        self.meters_follow(mark); // STRIATRACKDUPMETERSDRAG (SR10181): the move's TrackMap::Move takes the meters, holds and latches with their tracks; a refusal commits nothing and moves nothing (file tail)
        true
    }
}
// ---- STRIATRACKORDERDRAGESC (LEDGER SR10005): Escape drops a held header (named tail block) ----
// NLE-TRACK-ORDER-DRAG-ESC: the one cancel arm (`Face::key`'s "cancel", KEYS `Escape`) drops a held header right after a
// live drag and before the export / measure / proxy cancels, so an Escape with a header held drops the hold and does not
// cancel a running export; a second Escape does. Nothing is committed and no message is written; the release that follows
// is the click it always was. `Face::press` clears a stale hold on its first lines, before any early return. Owed:
// NLE-TRACK-ORDER-DRAG-STALE (a press taken by an `on` interceptor before `press` does not clear the hold, and Escape
// dismissing help does not drop it): BUILT by SR10022's block below.

impl Face {
    /// Escape's share after a live drag: drop the held header; true when one was held (nothing committed, no message).
    fn drop_track_grab(&mut self) -> bool {
        let l = self.layout();
        let d = timeline_core::face::drop_track_grab(&mut self.core, &self.state, &l); // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
        if d.noted { self.notes.set(None); } // FOLD famorder (SR10021's fold note x the SR10022 / SR10040 clears): a dropped hold takes its live note with it
        d.held
    }
}
// ---- STRIATRACKORDERDRAGSTALE (LEDGER SR10022): every press and a help-dismissing Escape drop a stale header hold (named tail block) ----
// NLE-TRACK-ORDER-DRAG-STALE: `Face::on`'s first line drops a held header on every button press, on any Surface (the
// button went down again, so the held header's release is lost), before the nine interceptors, `help_input` and the rest
// can take the press; a press on a header then reaches `press_track_header`, which sets the fresh hold after this clear.
// `Face::key` drops a held header when the bound action is "cancel" and the help shows, right before the help dismiss
// returns; any other key that dismisses the help keeps the hold. Nothing is committed and no message is written. FOLD:
// the parent's clear in `Face::press` (SR10005) is redundant after this block. Owed: NLE-TRACK-ORDER-DRAG-ESCMORE (an
// Escape taken earlier, by `entry_input` closing the entry line or `crop_drag_on` / `xform_drag_on` dropping their drags,
// keeps a held header): BUILT by SR10040's block below.

impl Face {
    /// Every button press, on any Surface, drops a stale header hold (nothing committed, no message).
    fn drop_stale_grab(&mut self, msg: &SMessage) {
        let (ev, l) = (self.event(msg), self.layout());
        if timeline_core::face::drop_stale_grab(&ev, &mut self.core, &self.state, &l).noted { // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
            self.notes.set(None);
        }
    }
    /// With the help shown, the bound "cancel" action (KEYS `Escape`) drops a held header before the help dismiss.
    fn help_cancel_grab(&mut self, act: &str) {
        if self.help.shown && act == "cancel" {
            self.drop_track_grab();
        }
    }
}
// ---- STRIATRACKORDERDRAGESCMORE (LEDGER SR10040): an Escape taken by the entry line, the crop drag or the placement drag drops a held header (named tail block) ----
// NLE-TRACK-ORDER-DRAG-ESCMORE: three roads take the raw key "Escape" before `Face::key` can see it: `entry_input`
// closing the entry line, `crop_drag_on` dropping a live crop drag and `xform_drag_on` dropping a live placement drag.
// Each of those Escape arms calls SR10005's one `drop_track_grab` on its own line, so the Escape the road takes drops a
// held header too, the same shape as SR10022's help drop (which reads the bound "cancel" action; these three read the raw
// key, as the roads themselves do). The drop sits in the arms, not at `on`'s top: dropping on every Escape there would
// empty the hold before `key`'s cancel arm and cancel a running export on the same Escape. Return values unchanged,
// nothing committed, no message. No new fn. Owed: NLE-TRACK-ORDER-DRAG-ESCMORE-XFORM-TEST (no test drives the
// placement-drag Escape with a held header: it needs a PiP placement fixture): BUILT by SR10047's test (nle.rs tail).
// ---- STRIATRACKORDERDRAGPAINT (LEDGER SR10021): the held header's drop line and live note (named tail block) ----
// NLE-TRACK-ORDER-DRAG-PAINT: while a header is held (`track_grab`) and the pointer is over ANOTHER header of the same kind
// (`Layout::header_at` through `Face::layout`, the query the release reads; a kind mismatch is `move_track_to`'s first
// refusal, the one known without a trial), the face paints a drop line and the message row reads the release's own words
// with ` ..` after them (STRIADRAGLIVE SR9491's live-line form): `track drag: A1 below A2 ..`. The line is the drag snap
// guide's ink (`view::GUIDE`) as a 1 px horizontal rule (`Canvas::rect`, the shape of the placement drag's horizontal guide)
// across the canvas width: at the top edge of the target row for a move up (`above`), on its bottom pixel row for a move
// down (`below`). The target is derived from the hold and the pointer, no field of its own: with no header held nothing
// paints and nothing is written, so every golden is byte-identical with no header held. The release clears the note and
// words the move or its refusal on `last_error`; a press or Escape clears it through `clear_note` (acting inputs). Fold
// note: a branch that adds a clear of `track_grab` (exec-rmbp-striatrackorderdragstale, SR10022) must clear `note` with
// it when the live note shows. Owed: NLE-TRACK-ORDER-DRAG-PAINT-REFUSE (over a locked track or a target the implied
// crossfade rule refuses, the line and the note still show and only the release says no), NLE-TRACK-ORDER-DRAG-PAINT-HELD
// (the held header itself is not marked).

impl Face {
    /// The held header and the same-kind header under the pointer the release would move it to; `None` with no hold, the
    /// pointer off the column, on the held header itself, or on a header of the other kind.
    fn track_drop(&self) -> Option<(usize, usize)> {
        timeline_core::face::track_drop(&self.core, &self.state, &self.layout()) // STRIAFACEDRAG (LEDGER SR1308): timeline_core::face's
    }
    /// A pointer move with a header held: the pointer follows and the live note is the drop target's words with ` ..`
    /// (none off a target). Written on EVERY held move: `Face::on` clears `note` before each input (STRIATITLESTYLEFACE
    /// SR9077), so a move that keeps its target keeps its note. The repaint: the target changed (`face::drag_move`'s `Header`).
    fn track_drop_note(&mut self, was: Option<(usize, usize)>, now: Option<(usize, usize)>) -> bool {
        self.notes.set(timeline_core::face::notes::track_drop_live(&self.state.timeline, now)); // STRIAFACENOTES (SR1320): timeline_core::face's live line
        now != was
    }
    /// The drop line over the painted canvas; `px` untouched with no drop target (see the block comment).
    fn paint_track_drop(&self, px: Vec<u8>, l: Layout) -> Vec<u8> {
        let Some((from, to)) = self.track_drop() else { return px };
        let y = if to < from { l.row_y(to) } else { l.row_y(to) + l.row_h as i64 - 1 };
        let mut c = Canvas { w: l.w, h: l.h, order: vo(self.order), px };
        c.rect(0, y, l.w as i64, y + 1, view::GUIDE);
        c.px
    }
}

// ---- STRIAFACENOTEUSERS (LEDGER SR9938): synchronous word successes on the face note (named tail block) ----
// SR980 owed NLE-FACE-NOTE-USERS: success lines that rode `last_error` (the road `serve` warns on and the witness lists under
// errors). `track-up` / `track-down` (SR922), the marker words (SR835 / SR895) and `frame` (SR830) now write their success
// line, its text unchanged, through SR9243's one writer `set_note` with `last_error` cleared; a refusal stays on `last_error`.
// FOLD NOTE: this block carried SR9880 / SR9893's `track_gain_note`, same name, signature and body, written here because those
// branches were not ancestors of its cut; the fold keeps ONE copy: fold3 round three (SR10077) kept SR9880's own, in the
// STRIATRACKGAINMSG block, and took this one out.

// ---- STRIAFACENOTEJOBS (LEDGER SR10033): job success and progress lines on the face note (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-JOBS: the loudness, normalize and proxy jobs put their start, progress and success lines in
// `last_error`, the road `serve` warns on and the witness lists under errors. Those lines, text unchanged, now go through
// SR9880 / SR9893's `track_gain_note`; a failure, refusal, `busy` or cancel stays on `last_error` (the code's own Result
// decides). A `proxy all` chain moves only when its head was a success on the note and every start in it succeeded; the
// watch reload's rebuild (no head) keeps `last_error`, so its watch note stands (owed NLE-FACE-NOTE-PROXYWATCH).
impl Face {
    /// A job's line already on `last_error` moves to the face note when `ok` (a success or progress line).
    fn job_say(&mut self, ok: bool) {
        if ok && self.notes.error.is_some() {
            let l = self.notes.error.take();
            self.track_gain_note(l);
        }
    }
    /// `proxy_next`'s head (and `proxy_purge`'s, SR10045): a standing `last_error` (`false`: it stays there), else a `proxy: ` note taken (`true`), else
    /// none (`false`: the watch path keeps today's road).
    fn proxy_line_take(&mut self) -> (Option<String>, bool) {
        if let Some(l) = self.notes.error.take() {
            return (Some(l), false);
        }
        if self.notes.note.as_deref().is_some_and(|n| n.starts_with("proxy: ")) {
            return (self.notes.note.take(), true);
        }
        (None, false)
    }
}

// ---- STRIAFACENOTEPROXYWORDS (LEDGER SR10045): the proxy words' lines on the face note (named tail block) ----
// SR10033 owed NLE-FACE-NOTE-PROXYWORDS: `proxy off`, `proxy purge`, `proxy purge all` and the open-time auto-attach wrote
// their lines in `last_error`. A line written on the word's completion path now moves, text unchanged, through SR10033's
// `job_say` (`proxy_purge` takes `proxy_off`'s line as its head through `proxy_line_take`): `no proxy attached`, `no proxy
// files` and `no source path` move as completed outcomes. Every early-return refusal (no clip, the source's own busy job,
// no reels, the usage) and every composed line with a busy part or a refused reel stays on `last_error`. No new fn.

// ---- STRIAFACENOTEUNDO (LEDGER SR10044): the count jump's landing line on the face note (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-UNDO: timeline_core `EditorState::undo_jump_word` returns ONE String for a landing and a
// refusal. A landing steps n in 1..=depth entries, so the stacks always move; a refusal returns before any step. The face
// reads the two depths around the one core call (never the line's wording): moved, the landing line goes to the note
// through `track_gain_note` (`last_error` cleared); unmoved, the refusal stays on `last_error`. Text unchanged.
impl Face {
    /// STRIAFACENOTEUNDO: `undo <n>` / `redo <n>` through the one core rule, its line on the note or the error line;
    /// `None` for any other word.
    fn undo_jump_say(&mut self, v: &str) -> Option<()> {
        let was = (self.state.undo_depth(), self.state.redo_depth());
        let line = self.undo_jump_status(v)?; // fold line (SR10044 x SR9934 STRIAUNDOSTATUSJUMP): the core call through SR9934's status, so a landing carries both depths
        if (self.state.undo_depth(), self.state.redo_depth()) == was {
            self.notes.error = Some(line);
        } else {
            self.track_gain_note(Some(line));
        }
        Some(())
    }
}

// ---- STRIAFACENOTEHISTORY (LEDGER SR10051): the history line on the face note alone (named tail block) ----
// SR9938 owed NLE-FACE-NOTE-HISTORY: `history` and `history <n>` wrote both fields, `last_error` the bare line and the note
// SR9027's `with_redo` line, and `message_text` reads `last_error` first, so the row showed the bare line until `serve` / the
// witness took it and a pick worked only after that. A success (the word's road, `history: nothing to undo` included) now
// writes the note alone through `track_gain_note` (`last_error` cleared); the count refusal stays on `last_error`. Text unchanged.
impl Face {
}

// ---- STRIASOURCESCRUBSNAPCLICK (LEDGER SR9990): a bare strip click snaps (named tail block) ----
// SR9184 owed NLE-SOURCE-SCRUB-SNAP-CLICK: a strip click on a surface sending no buttons ran the one snap road
// (`Face::source_ruler_input` -> timeline_core::face's `src_snap_tick`) but timeline_core::face's `src_snap_press` turned the snap off for anything that
// was not a `BrowserButton`. The press now reads the face's ONE snap default through timeline_core's `view::press_nosnap`
// (Alt != `snap_off`), as the timeline press does: a click (no Alt) snaps unless the `snap` word turned the default off;
// with `snap` off a plain source press no longer snaps and Alt snaps. A click is no live scrub, so no guide paints.

#[cfg(test)]
mod striasourcescrubsnapclick_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    fn at(f: &Face) -> Option<i64> {
        f.state.source.as_ref().map(|m| m.at)
    }

    /// B (50 ticks) loaded with in 10 / out 40, the strip 320 px wide (6.4 px a tick: the targets at px 0, 64, 256, 313).
    fn marked() -> (Face, f64) {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("source B"));
        assert_eq!(f.state.source_seek(10), Ok(()));
        assert!(f.verb("src-in"));
        assert_eq!(f.state.source_seek(40), Ok(()));
        assert!(f.verb("src-out"));
        assert_eq!(f.state.source_seek(0), Ok(()));
        let (y0, _) = src_ruler_band(f.layout_for(Role::Whole).with_message(false)).unwrap();
        (f, y0 as f64 + 1.0)
    }

    /// A bare click snaps to the marks and the reel's start within `SNAP_PX`, starts no scrub and paints no guide.
    #[test]
    fn striasourcescrubsnapclick_click_snaps_without_a_guide() {
        let (mut f, y) = marked();
        let l = f.layout_for(Role::Whole).with_message(false);
        let blank = vec![0u8; 320 * 160 * 4];
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_scrub), (Some(10), None), "raw 9, 4 px from the in mark");
        assert_eq!(f.paint_source_snap(blank.clone(), l, &f.state), blank, "a click is no live scrub: no guide");
        assert!(f.on(&SMessage::BrowserClick(252.0, y, 0)));
        assert_eq!(at(&f), Some(40), "raw 39, 4 px from the out mark");
        assert!(f.on(&SMessage::BrowserClick(3.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(0), Some(0)), "the reel's start");
    }

    /// With the `snap` word's default off a click seeks the raw tick; a plain press seeks raw and an Alt press snaps.
    #[test]
    fn striasourcescrubsnapclick_snap_off_clicks_raw() {
        let (mut f, y) = marked();
        assert!(f.verb("snap"));
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(9), None));
        assert!(f.on(&btn(true, 60.0, y, 0)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(9), None), "snap off: a plain press is raw");
        assert!(f.on(&btn(false, 60.0, y, 0)));
        assert!(f.on(&btn(true, 60.0, y, bandy::MOD_ALT)));
        assert_eq!((at(&f), f.core.src_snap.guide), (Some(10), Some(10)), "snap off: Alt snaps");
    }

    /// A snapped click is a view act: no undo step, not dirty, the timeline playhead unmoved.
    #[test]
    fn striasourcescrubsnapclick_click_is_no_undo_step() {
        let (mut f, y) = marked();
        f.clean = f.state.timeline.clone(); // the fixture's src-in / src-out keep the reel's marks in the document (SR9180): start clean
        assert!(f.on(&SMessage::BrowserClick(60.0, y, 0)));
        assert_eq!(at(&f), Some(10));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false));
    }
}

// ---- STRIARULERCLICKSNAP (LEDGER SR9965): a bare ruler click snaps by the face's snap default (named tail block) ----
// SR9990 owed NLE-RULER-CLICK-SNAP: a timeline ruler click on a surface sending no buttons (`BrowserClick` while
// `!self.buttons`) reached `Face::click`'s `Hit::Ruler` arm and seeked the raw tick, while the button road's ruler press is
// a Scrub drag whose release snaps (`Drag::update` -> `snap_delta`'s Scrub arm). The click now seeks the tick that same
// scrub snap gives: timeline_core's `Drag::hit_with` (pure) + `Drag::update` + `Drag::scrub_tick`, with the face's ONE
// snap default through `view::press_nosnap(false, snap_off)` (a click carries no Alt). The targets are the scrub's: clip
// edges, tick 0 and the in / out marks (no playhead, no audio onsets: SR9989's onset list fills only on a press that snaps).
// A click is no live drag, so no guide paints. Hazard for the witness: on a face zoomed under 7 px a tick a stria-view
// `ruler:<t>` token can land on a target beside t (owed NLE-RULER-CLICK-SNAP-TOKEN).

// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striarulerclicksnap_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// synth_fixture at 320x160 (zoom 8, no headers): the ruler targets are ticks 0, 10, 20, 25 and 35; `y` is a ruler row.
    fn ruled() -> (Face, Layout, f64) {
        let (tl, src) = synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let l = f.layout();
        (f, l, l.ruler_y as f64 + 1.0)
    }

    /// A bare ruler click snaps to a target within `SNAP_PX` (hand-worked: x 155 is raw 19, 5 px from 20; x 196 is raw 24,
    /// 4 px from 25) and seeks raw with none in range (x 180 is raw 22, 20 px from 20 and 25).
    #[test]
    fn striarulerclicksnap_bare_click_snaps() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert_eq!(l.hit(&f.state.timeline, x, y), Hit::Ruler(19));
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!(f.state.playhead, 20, "raw 19, 5 px from 20");
        assert!(f.on(&SMessage::BrowserClick(l.x_of(25) as f64 - 4.0, y, 0)));
        assert_eq!(f.state.playhead, 25, "raw 24, 4 px from 25");
        assert!(f.on(&SMessage::BrowserClick(l.x_of(22) as f64 + 4.0, y, 0)));
        assert_eq!(f.state.playhead, 22, "no target in range");
    }

    /// With the `snap` word's default off a bare ruler click seeks the raw tick.
    #[test]
    fn striarulerclicksnap_snap_off_clicks_raw() {
        let (mut f, l, y) = ruled();
        assert!(f.verb("snap"));
        assert!(f.on(&SMessage::BrowserClick(l.x_of(20) as f64 - 5.0, y, 0)));
        assert_eq!(f.state.playhead, 19);
    }

    /// The button road is unchanged: a still press / release snaps through the Scrub drag's release; an Alt still press /
    /// release stays raw (the `buttons` gate keeps `click` raw there).
    #[test]
    fn striarulerclicksnap_buttons_unchanged() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        f.on(&btn(true, x, y, 0));
        assert!(f.on(&btn(false, x, y, 0)));
        assert_eq!(f.state.playhead, 20, "the drag's snap, as before");
        f.on(&btn(true, x, y, bandy::MOD_ALT));
        assert!(f.on(&btn(false, x, y, bandy::MOD_ALT)));
        assert_eq!(f.state.playhead, 19, "Alt: raw");
    }

    /// A snapped click is a view act: no undo step, not dirty, no drag left.
    #[test]
    fn striarulerclicksnap_click_is_no_undo_step() {
        let (mut f, l, y) = ruled();
        assert!(f.on(&SMessage::BrowserClick(l.x_of(20) as f64 - 5.0, y, 0)));
        assert_eq!(f.state.playhead, 20);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.dragging().is_none()), (0, false, true));
    }
}

// ---- STRIARULERPRESSSNAP (LEDGER SR10028): a ruler press seeks the Scrub drag's snapped tick (named tail block) ----
// SR9965 owed NLE-RULER-PRESS-SNAP: a button press on the timeline ruler begins a Scrub drag and `Face::press` seeked its
// raw `origin_tick`, while the first move (`Face::hover`) and the release (`Face::release`) seek the tick the drag's own
// snap gives (`Drag::update` -> `snap_delta`'s Scrub arm, read by `Drag::scrub_tick`), so the playhead jumped on the first
// move. The press now updates its own stored drag at the press point and seeks that same tick: the playhead, the drag's
// delta and its guide agree from the press on, and the guide paints from the press as it does on the first move. Alt or
// the `snap` word off leave the drag unsnapped (delta 0): the raw origin, as before. The release re-updates at the release
// point (unchanged). Fold fact: the still-click head guard in `snap_delta` (SR9999 / its edge child) names trim, slide and
// edge kinds only; Scrub is not in it, so a still ruler press snaps, which is wanted here (a ruler press is a seek, not an
// edit). The kernel Player's `edit_press` stores its begun drag unupdated (owed NLE-RULER-PRESS-SNAP-KERNEL).

// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striarulerpresssnap_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// synth_fixture at 320x160 (zoom 8, no headers): the ruler targets are ticks 0, 10, 20, 25 and 35; `y` is a ruler row.
    fn ruled() -> (Face, Layout, f64) {
        let (tl, src) = synth_fixture();
        let f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let l = f.layout();
        (f, l, l.ruler_y as f64 + 1.0)
    }

    /// A ruler press within `SNAP_PX` of a target seeks it at the press (hand-worked: x 155 is raw 19, 5 px from 20), the
    /// drag's delta and guide agree; the release keeps it; no undo step.
    #[test]
    fn striarulerpresssnap_press_seeks_snapped() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert_eq!(l.hit(&f.state.timeline, x, y), Hit::Ruler(19));
        assert!(f.on(&btn(true, x, y, 0)));
        assert_eq!(f.state.playhead, 20, "snapped at the press");
        assert_eq!(f.dragging().map(|d| (d.kind, d.delta, d.guide)), Some((DragKind::Scrub, 1, Some(20))));
        assert!(f.on(&btn(false, x, y, 0)));
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (20, 0, false));
    }

    /// With no target in range the press seeks the raw tick (hand-worked: x 180 is raw 22, 20 px from 20 and 25).
    #[test]
    fn striarulerpresssnap_press_raw_out_of_range() {
        let (mut f, l, y) = ruled();
        assert!(f.on(&btn(true, l.x_of(22) as f64 + 4.0, y, 0)));
        assert_eq!(f.state.playhead, 22);
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((0, None)));
    }

    /// Alt, or the `snap` word off, leaves the press raw.
    #[test]
    fn striarulerpresssnap_alt_and_snap_off_raw() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        assert!(f.on(&btn(true, x, y, bandy::MOD_ALT)));
        assert_eq!(f.state.playhead, 19, "Alt: raw");
        assert_eq!(f.dragging().map(|d| d.guide), Some(None));
        f.on(&btn(false, x, y, bandy::MOD_ALT));
        assert!(f.verb("snap"));
        f.state.seek(0);
        assert!(f.on(&btn(true, x, y, 0)));
        assert_eq!(f.state.playhead, 19, "snap off: raw");
    }

    /// After a snapped press a move scrubs on to the next target and the release keeps it (hand-worked: x 196 is raw 24,
    /// 4 px from 25).
    #[test]
    fn striarulerpresssnap_move_after_press() {
        let (mut f, l, y) = ruled();
        let x = l.x_of(20) as f64 - 5.0;
        f.on(&btn(true, x, y, 0));
        assert_eq!(f.state.playhead, 20);
        let x2 = l.x_of(25) as f64 - 4.0;
        assert!(f.on(&SMessage::BrowserMouseMove(x2, y, 0)));
        assert_eq!(f.state.playhead, 25);
        assert!(f.on(&btn(false, x2, y, 0)));
        assert_eq!((f.state.playhead, f.state.undo_depth()), (25, 0));
    }
}
// ---- STRIASNAPMAGNETAUDIO (LEDGER SR9989): a snapping press finds the audio onsets (named tail block) ----
// `press` (one line, in place) fills `state.magnets` through timeline_core's `view::magnets_of` over the face's peak
// tables when the press snaps (its own `view::press_nosnap` answer is off) and clears it when it does not, so a
// no-snap press scans nothing and a stale list never serves a later drag. The snap itself is timeline_core's
// (`view::snap_targets`); no word, key, button or witness field changes.

#[cfg(test)]
mod striasnapmagnetaudio_tests {
    use super::*;

    fn btn(down: bool, x: f64, y: f64, mods: u8) -> SMessage {
        SMessage::BrowserButton { down, x, y, mods, surface: 0 }
    }

    /// NLE1's fixture; with `hit`, source A's table holds one onset at source tick 16 (bucket 64), on A1's first clip
    /// (A[13,23)@0) at tick 3.
    fn face(hit: bool) -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        if hit {
            let mut b = vec![0u8; 200];
            b[64] = 200;
            let a = f.state.timeline.tracks[1].clips[0].src;
            f.peaks.map.insert(a, Some(view::Peaks { per_sec: view::PEAKS_PER_SEC, buckets: b, chans: Vec::new(), lod: Vec::new() }));
        }
        f
    }

    /// M3: a snapping press on V1's B[0,10)@10 fills the onsets; moved 59 px left (raw 8 ticks) its in edge lands 3 px
    /// from the onset at 3 and snaps to it (delta -7, the guide at 3). An Alt press clears the field and does not snap;
    /// with no table the raw delta stands.
    #[test]
    fn striasnapmagnetaudio_face_press_fills_and_drag_snaps() {
        let mut f = face(true);
        let l = f.layout();
        let (x, y) = (l.x_of(15) as f64 + 1.0, l.row_y(0) as f64 + l.row_h as f64 / 2.0);
        let to = x - 59.0;
        f.on(&btn(true, x, y, 0));
        assert_eq!(f.state.magnets, vec![(1, 0, 3)]);
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.kind, d.idx, d.delta, d.guide)), Some((DragKind::Move, 1, -7, Some(3))));
        f.on(&btn(false, to, y, 0));
        let mut f = face(true);
        f.state.magnets = vec![(1, 0, 3)];
        f.on(&btn(true, x, y, bandy::MOD_ALT));
        assert!(f.state.magnets.is_empty(), "a no-snap press clears the onsets");
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((-8, None)));
        let mut f = face(false);
        f.on(&btn(true, x, y, 0));
        assert!(f.state.magnets.is_empty(), "no table: no onsets");
        f.on(&SMessage::BrowserMouseMove(to, y, 0));
        assert_eq!(f.dragging().map(|d| (d.delta, d.guide)), Some((-8, None)));
    }
}
// ---- STRIATITLEINKFIELD (LEDGER SR9976): the Ink Field button opens the entry line on the selected title's ink (named tail block) ----
// NLE-TITLE-INK-FIELD: SR9077's `title-ink` only cycles four inks; SR9029's `title-style ink=RRGGBB` already takes any ink
// through the ONE `EditorState::title_style` commit but had no field on the face. The word `title-ink-edit` (VERBS before
// `help`, stria-view's Ink Field button) opens SR9097's entry line through `Face::entry_open` holding `title-style ink=<RRGGBB> `,
// the selected title's current ink read by SR9077's `selected_title_style` and written by SR9029's `TitleStyle::words` (its
// third word, so there is one hex writer). The person edits the six digits; Return fires the unchanged `title-style` word
// through `Face::verb`, so the edit is one undo step (an unchanged ink no step; a bad hex the existing style refusal). No title
// selected: `TITLE_INK_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no commit, the document not
// dirtied. No key opens the field. NLE-TITLE-SIZE-FIELD (the same field for `size=` / `align=`) is BUILT by SR9940 below. NLE-TITLE-INK-FIELD-NOTE
// (a typed `title-style` wrote no `title style:` note; only the step words did) is BUILT by SR10000 at the file tail.



impl Face {
}

#[cfg(test)]
mod striatitleinkfield_tests {
    use super::*;

    /// The line names the ink as six upper-case hex digits after `ink=`, and `with_words` reads it back to the same ink.
    #[test]
    fn striatitleinkfield_title_ink_line() {
        let d = timeline_core::TitleStyle::DEFAULT;
        assert_eq!(title_ink_line(d), "title-style ink=FFFFFF");
        let s = timeline_core::TitleStyle { ink: [0x12, 0xAB, 0x00], ..d };
        assert_eq!(title_ink_line(s), "title-style ink=12AB00");
        let back = d.with_words(title_ink_line(s).strip_prefix("title-style ").unwrap_or(""));
        assert_eq!(back, Some(s), "the line reads back to the same style over the default");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is the refusal, the entry closed,
    /// no undo step, the document not dirtied.
    #[test]
    fn striatitleinkfield_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "title-ink-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("title-ink-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(TITLE_INK_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIATITLESIZEFIELD (LEDGER SR9940): the Size Field button opens the entry line on the selected title's size and alignment (named tail block) ----
// NLE-TITLE-SIZE-FIELD: SR9976's `title-ink-edit` opened the entry line on the selected title's ink only; SR9029's
// `title-style size=N align=A` already restyles a title's size and alignment through the ONE `EditorState::title_style`
// commit. The word `title-size-edit` (VERBS before `help`, stria-view's Size Field button) rides SR9976's
// `Face::title_ink_edit_word` and its one dispatch call: it opens the same entry line holding `title-style size=<n> align=<a> `,
// the values as `TitleStyle::words` writes them (its first two words, so there is one writer). Return fires the unchanged
// `title-style` word through `Face::verb`: one undo step, an unchanged style no step, a bad size or alignment the existing
// style refusal. No title selected: `TITLE_SIZE_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no
// commit, the document not dirtied. No key opens the field. NLE-TITLE-INK-FIELD-NOTE (a typed `title-style` wrote no
// `title style:` note; only the step words did) is BUILT by SR10000 at the file tail.



#[cfg(test)]
mod striatitlesizefield_tests {
    use super::*;

    /// The line names the size and the alignment after `size=` / `align=`, and `with_words` reads it back to the same style.
    #[test]
    fn striatitlesizefield_title_size_line() {
        let d = timeline_core::TitleStyle::DEFAULT;
        assert_eq!(title_size_line(d), "title-style size=10 align=centre");
        let s = timeline_core::TitleStyle { size: 25, align: timeline_core::TitleAlign::Right, ..d };
        assert_eq!(title_size_line(s), "title-style size=25 align=right");
        let back = d.with_words(title_size_line(s).strip_prefix("title-style ").unwrap_or(""));
        assert_eq!(back, Some(s), "the line reads back to the same style over the default");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is its own refusal, the entry closed,
    /// no undo step, the document not dirtied.
    #[test]
    fn striatitlesizefield_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "title-size-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("title-size-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(TITLE_SIZE_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIATITLEINKFIELDNOTE (LEDGER SR10000): a typed title-style writes the title style note (named tail block) ----
// NLE-TITLE-INK-FIELD-NOTE: SR9077's `Face::title_style_note` wrote `title style: <size> <align> <RRGGBB>` after an Ok title
// step word only, so a typed `title-style [<pairs>]` (and the Ink / Size Field entry line's Return, which fires that word)
// left the message row bare. Its guard line now also lets [`title_style_typed`] through; the note's one writer and its
// wording are unchanged. An unchanged style still writes the note and makes no undo step; a refusal writes none.

/// STRIATITLEINKFIELDNOTE (SR10000): `v` is the typed `title-style` word: bare, or `title-style <pairs>` (the two forms
/// timeline_core's `title_style_verb` reads).
pub fn title_style_typed(v: &str) -> bool {
    v == "title-style" || v.starts_with("title-style ")
}

#[cfg(test)]
mod striatitleinkfieldnote_tests {
    use super::*;

    /// Bare and paired `title-style` are the typed word; a longer word, a step word and `title` are not.
    #[test]
    fn striatitleinkfieldnote_title_style_typed() {
        assert!(title_style_typed("title-style"));
        assert!(title_style_typed("title-style size=20"));
        for v in ["title-styles", "title-size+", "title", "title-style-x", "title Hello"] {
            assert!(!title_style_typed(v), "{v}");
        }
    }
}

// ---- STRIASEQFACEDIALOG (LEDGER SR9961): the Seq File button opens the entry line on a seq import (named tail block) ----
// SR9122's row owed a picker behind the Seq button (NLE-SEQ-FACE-DIALOG, BUILT here). R108 allows a pane nothing
// widget-shaped, so the picker is SR9097's ONE entry line: the face word `seq-edit` (VERBS, stria-view's Seq File button)
// opens it through `entry_open` holding `seq <reel> <folder>/`. The reel is the first of `SEQ1`, `SEQ2`, ... no source
// holds (`seq_free_reel`), and the user can type over it; the folder is the document's (`doc_path`'s parent, when it has
// one), so only the file pattern is typed. No document: the line holds `seq <reel> ` and the pattern is typed whole.
// Return fires SR9122's unchanged `seq` word (its ONE commit, its refusals by name); Escape closes. A view word: the press
// commits nothing and leaves the document clean. A new word and button rather than the Seq button itself: the stria-view
// pins hold one button per VERBS word, and bare `seq` keeps printing its usage. No lock: face-thread fields.
// Owed: NLE-SEQ-FACE-DIALOG-SCAN (BUILT by STRIASEQFACEDIALOGSCAN SR10014: the press offers the folder's numbered runs),
// NLE-SEQ-FACE-DIALOG-DOCREL (with no document the typed pattern is read against the working directory).

/// STRIASEQFACEDIALOG (SR9961): the first of `SEQ1`, `SEQ2`, ... that no source of `tl` holds as its reel.
fn seq_free_reel(tl: &Timeline) -> String {
    (1u32..).map(|n| format!("SEQ{n}")).find(|r| tl.source_by_reel(r).is_none()).unwrap_or_default()
}

impl Face {
    /// STRIASEQFACEDIALOG (SR9961): the `seq-edit` word (always taken, as `Some(true)`); `None` for any other word.
    fn seq_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "seq-edit" {
            return None;
        }
        let reel = seq_free_reel(&self.state.timeline);
        let folder = self.doc_path().and_then(std::path::Path::parent).filter(|p| !p.as_os_str().is_empty()).map(std::path::Path::to_path_buf);
        let offer = folder.as_deref().and_then(|d| self.seq_scan_offer(d, &reel)); // STRIASEQFACEDIALOGSCAN (SR10014): the folder's run to offer, read before the line is replaced (file tail)
        self.entry_open(&format!("enter seq {reel}"));
        self.entry.caret = None;
        if let Some(d) = folder {
            self.entry.insert(&format!("{}/{}", d.display(), offer.as_ref().map_or("", |o| o.0.as_str()))); // STRIASEQFACEDIALOGSCAN (SR10014): the offered run (file tail)
        }
        self.seq_offer_keep(offer.map(|o| (o.1, o.2, o.3))); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the offered run's index and counts for the entry hint, None with no offer (file tail)
        self.notes.error = None;
        Some(true)
    }
}

#[cfg(test)]
mod striaseqfacedialog_tests {
    use super::*;

    /// `seq-edit` sits immediately before `help`; over the synth fixture (reels A and B, no document) it opens the entry
    /// line holding `seq SEQ1 `, commits nothing and leaves the document clean.
    #[test]
    fn striaseqfacedialog_word_before_help_and_free_reel() {
        let n = VERBS.len();
        assert_eq!(&VERBS[n - 3..], &["seq-edit", "grade-slider", "help"]); // famtitle fold: SR9986's grade-slider composed after seq-edit
        let (tl, src) = synth_fixture();
        assert_eq!(seq_free_reel(&tl), "SEQ1");
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let depth = f.state.undo_depth();
        assert!(f.verb("seq-edit"));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.entry(), Some("seq SEQ1 "));
        assert_eq!(f.state.undo_depth(), depth, "the press commits nothing");
        assert!(!f.dirty());
    }
}

// ---- STRIASEQFACEDIALOGSCAN (LEDGER SR10014): the Seq File press offers the folder's numbered runs (named tail block) ----
// SR9961's row owed offering the folder's numbered runs (NLE-SEQ-FACE-DIALOG-SCAN, BUILT here). With a document folder the
// press opens the entry line holding `seq <reel> <folder>/<stem>%0<w>d<suffix>` (`%d` at width 0) for the folder's first
// run (timeline_core `seq::dir_runs`: byte order of the stem, then the suffix; the largest run is not first), so Return
// imports it as is through SR9122's unchanged `seq`. A press again while the line holds run i's offer offers run i + 1,
// wrapping. No run, or no document: the line is SR9961's, byte for byte. A view word still: nothing is committed.
// While a run is offered the open entry line wins the message row; the run's place, the counts and the press-again cycle
// show on the dim entry hint after it (NLE-SEQ-FACE-DIALOG-SCAN-COUNT, BUILT by STRIASEQFACEDIALOGSCANCOUNT SR10032).
// The folder reader is nle's `dir_names`, the walk add_sequence reads too (NLE-SEQ-DIR-NAMES-LIFT, BUILT by STRIASEQDIRNAMES SR10171). No lock: face-thread fields.

/// STRIASEQFACEDIALOGSCAN (SR10014): a run's pattern as the `seq` word reads it: `<stem>%0<width>d<suffix>`, `%d` at width 0.
fn seq_run_pattern(stem: &str, width: usize, suffix: &str) -> String {
    if width == 0 {
        format!("{stem}%d{suffix}")
    } else {
        format!("{stem}%0{width}d{suffix}")
    }
}

impl Face {
    /// STRIASEQFACEDIALOGSCAN (SR10014): the pattern the Seq File press offers for `dir`: the run after the one the open
    /// entry line holds as `seq <reel> <dir>/<pattern>` (wrapping), else the first run; `None` when `dir` holds no run. With the run's index, the run count and the run's file count (STRIASEQFACEDIALOGSCANCOUNT SR10032).
    fn seq_scan_offer(&self, dir: &std::path::Path, reel: &str) -> Option<(String, usize, usize, u64)> {
        let names: Vec<String> = crate::nle::dir_names(dir).map(|n| n.collect()).unwrap_or_default(); // STRIASEQDIRNAMES (SR10171): nle's one walk; an unreadable folder offers nothing
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let pats: Vec<(String, u64)> = timeline_core::seq::dir_runs(&refs).iter().map(|r| (seq_run_pattern(&r.0, r.1, &r.2), r.3)).collect(); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): each pattern with its file count
        if pats.is_empty() {
            return None;
        }
        let base = format!("seq {reel} {}/", dir.display());
        let shown = self.entry.text.as_deref().and_then(|e| e.strip_prefix(base.as_str())).and_then(|p| pats.iter().position(|q| q.0 == p)); // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the pattern of the pair
        let i = shown.map_or(0, |k| (k + 1) % pats.len());
        Some((pats[i].0.clone(), i, pats.len(), pats[i].1)) // STRIASEQFACEDIALOGSCANCOUNT (SR10032): the index, run count and file count for the hint
    }
}

#[cfg(test)]
mod striaseqfacedialogscan_tests {
    use super::*;

    /// A run's pattern is spelt as the `seq` word reads it: `%0<w>d` padded, `%d` at width 0, the stem may be empty.
    #[test]
    fn striaseqfacedialogscan_pattern_spelling() {
        assert_eq!(seq_run_pattern("frame_", 4, ".png"), "frame_%04d.png");
        assert_eq!(seq_run_pattern("shot", 0, ".jpg"), "shot%d.jpg");
        assert_eq!(seq_run_pattern("", 4, ".PNG"), "%04d.PNG");
    }
}

// ---- STRIASEQFACEDIALOGSCANCOUNT (LEDGER SR10032): the offered run's count on the entry hint (named tail block) ----
// SR10014's row owed showing the run count and the press-again cycle while a run is offered (NLE-SEQ-FACE-DIALOG-SCAN-COUNT,
// BUILT here). The open entry line wins the message row, and for the offered `seq` line STRIAENTRYHINT's dim hint was empty,
// so the note paints there, after the typed line on the same row: `run <i> of <n> runs, <f> files; Seq File again: the next`
// (`1 run, <f> files` for a single run, where a press again re-offers it). The press keeps (the line it opened, the run's
// index, the run count, the run's file count) in `EntryEd.seq_offer`; the note stands only while the entry holds exactly that
// line, so a typed char, BackSpace, Tab or a recall falls back to SR9193's hint, and nothing paints with the entry closed:
// every picture with the entry closed is byte-identical. A view note: no undo step, the document clean, last_error untouched.
// On a narrow row a long folder path pushes the hint to an ellipsis or off the row, so the count can still be hidden (kept
// owed NLE-ENTRY-HINT-ELIDE). No lock: face-thread fields.



impl Face {
    /// STRIASEQFACEDIALOGSCANCOUNT (SR10032): keep the offer the Seq File press just opened (the entry line as it stands, with
    /// `at` = (index, run count, file count)); `None` clears it.
    fn seq_offer_keep(&mut self, at: Option<(usize, usize, u64)>) {
        let line = self.entry.text.clone().unwrap_or_default();
        self.seq_offer = at.map(|(i, n, f)| (line, i, n, f));
    }
}

#[cfg(test)]
mod striaseqfacedialogscancount_tests {
    use super::*;

    /// The note names the run's place, both counts (pluralised) and the button; one run has no cycle phrase.
    #[test]
    fn striaseqfacedialogscancount_text() {
        assert_eq!(seq_offer_text(0, 2, 3), "run 1 of 2 runs, 3 files; Seq File again: the next");
        assert_eq!(seq_offer_text(1, 3, 1), "run 2 of 3 runs, 1 file; Seq File again: the next");
        assert_eq!(seq_offer_text(0, 1, 3), "1 run, 3 files");
        assert!(seq_offer_text(0, 2, 2).ends_with(SEQ_OFFER_AGAIN));
    }

    /// The hint shows the note only while the entry holds the kept line: a typed char falls back (None for a seq line),
    /// closed is None; nothing commits.
    #[test]
    fn striaseqfacedialogscancount_hint_only_on_the_offered_line() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.png"));
        f.seq_offer_keep(Some((0, 2, 3)));
        assert_eq!(f.entry_hint().as_deref(), Some("run 1 of 2 runs, 3 files; Seq File again: the next"));
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.pngx"));
        assert_eq!(f.entry_hint(), None);
        f.entry.text = None;
        assert_eq!(f.entry_hint(), None);
        f.entry.text = Some(String::from("seq SEQ1 /d/frame_%04d.png"));
        f.seq_offer_keep(None);
        assert_eq!(f.entry_hint(), None);
        assert_eq!(f.state.undo_depth(), 0);
    }
}

// ---- STRIAGRADESLIDER (LEDGER SR9986): the armed grade slider (named tail block) ----
// NLE-GRADE-SLIDER: `grade-slider` (a VERBS word, its `Grade Slider` button) arms the face's grade slider on one grade
// value: bare it cycles off -> bright -> contrast -> sat -> off; `grade-slider bright|contrast|sat|off` sets it. It is
// view-only (no commit, no undo step, the document stays clean); the note says `grade-slider: <value>`. While armed, a
// press (no Shift / Ctrl / Super) on the SELECTED VIDEO clip's body between its trim handles begins timeline_core's
// `view::GradeDrag` instead of a move: while the tool is armed a body press on the selected video clip no longer moves
// it. The pointer's x steps that value (clamped to the grade range); the preview shows the clip at the reached grade
// (`paint_role`'s `shown` chain); the note reads `grade-slider: bright <b> contrast <c> sat <s> ..` while held and
// without ` ..` after the release's ONE commit (`GradeDrag::finish`: one undo step; a set moves each video member by the
// primary's delta). A release that moved nothing is the click it always was. A refusal is `drag: <EditError>` in
// `last_error`. The arm stays on until `grade-slider off`. Every other press is unchanged.





impl Face {
    /// STRIAGRADESLIDER (SR9986): a move while a grade slider drag is live (`face::drag_move`'s `Grade`): the note reads the
    /// reached grade with ` ..` when it changed (the repaint).
    fn grade_slider_live(&mut self, g: Option<timeline_core::Grade>) -> bool {
        let Some(g) = g else { return false };
        self.notes.set(Some(timeline_core::face::notes::grade_slider_live(g))); // STRIAFACENOTES (SR1320): timeline_core::face's live line
        true
    }
    /// STRIAGRADESLIDER (SR9986): the note of a moved grade slider drag's ONE commit (`face::release`'s `Graded`), or
    /// `drag: <EditError>` (the drag note flag is the core's).
    fn grade_slider_note(&mut self, g: timeline_core::Grade, r: Result<(), EditError>) -> bool {
        match r {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::grade_slider_line(g))); // STRIAFACENOTES (SR1320): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::drag_refusal_note(&e)),
        }
        true
    }
}
// ---- STRIADRAGPREVIEWSOURCE (LEDGER SR10038): a source change during a source drag rebuilds the preview picture (named tail block) ----
// timeline_core editor.rs `load_source_at` (reached by Alt+s `source`, Alt+f `match` and `source <reel>`) writes the loaded
// source without `settle`, so `st.edits()` and SR9282's `drag_key` stayed equal mid source drag and `preview_programme` showed
// the cached picture of the OLD reel's drop while the tracks band replayed (SR10027). `DragKey` now holds the loaded source
// as `Drag::shown` copies it (view's `shown_source`, the one copy rule; `None` for every other drag). Cost, as a fact: a moved
// source playhead during a source drag rebuilds the view once per step. No new fn.
// ---- STRIACROPDRAGHANDLES (LEDGER SR9984): the crop handles on the preview picture (named tail block) ----
// NLE-CROP-DRAG-HANDLES on the face: `paint_role`'s paint line hands [`Face::crop_hover`] to timeline_core's
// `view::paint_crop_hover`: the crop drag a press at THE pointer would begin (`view::CropDrag::hover`, the press rule
// `crop_drag_on` runs, over the painted state, the layout the press reads and the preview still's size), the pointer being
// SR9107's `pointer` on one Surface and SR9126's `xform_at` on the split preview Surface. `Face::hover`'s first line compares
// [`Face::hover_key`] and `xform_split_pointer` compares [`Face::preview_key`] before and after a move (the placement corner
// and the crop grab together), so a bare move repaints only when one changed. Nothing on the tracks Surface, under the
// help, or with a crop or placement drag live (the drag paints itself). A placed clip's picture edge shows crop handles too:
// the press there is the crop drag's (`crop_drag_on` runs before `xform_drag_on`). Read-only: no undo step, no dirty.

impl Face {
    /// STRIACROPDRAGHANDLES (SR9984): the crop grab shown on `role`'s paint of `st` over layout `l` (STRIAFACEBINC, LEDGER
    /// SR1311: timeline_core::face's `crop_hover`).
    fn crop_hover(&self, st: &EditorState, l: Layout, role: Role) -> Option<view::CropDrag> {
        timeline_core::face::crop_hover(&self.core, st, l, role, self.help.shown, self.still_size())
    }
    /// STRIACROPDRAGHANDLES (SR9984): what the pointer's Surface lights now: the placement corner and the crop grab
    /// (STRIAFACEBINC, LEDGER SR1311: timeline_core::face's `lit`).
    fn hover_key(&self) -> (Option<u8>, u8) {
        let mut none = |_: &EditorState| None;
        timeline_core::face::lit(&self.core, &self.state, &self.preview_at(&mut none), self.pointer_role())
    }
}
// ---- STRIACROPHOVERCURSOR (LEDGER SR9971): the crop grab's cursor on the bus (named tail block) ----
// NLE-CROP-HOVER-CURSOR on the face: [`Face::xform_cursor_now`] names the crop grab in the press order `Face::on` runs
// (`crop_drag_on` before `xform_drag_on`): a live crop drag names its own grab, and before the placement's press rule the
// crop drag a press at the pointer would begin ([`Face::crop_hover`], SR9984's `view::CropDrag::begin` at `pointer` /
// `xform_at`) is named by `view::CropDrag::cursor` (an edge `ew-resize` / `ns-resize`, a corner its diagonal, a cropped
// rect's inside `move`). `cursor_changed` and `serve` fire it unchanged. Nothing is painted, edited or dirtied. A placed
// clip's handle within the crop grab of the picture's edge names the crop's cursor, because the press there crops
// (NLE-CROP-XFORM-ORDER is Peter's question: if the placement goes first, this order moves with it). The kernel Player
// has no crop drag and fires no cursor.
// ---- STRIATRACKGAINDRAG (LEDGER SR9987): the track gain badge drag's note (named tail block) ----
// timeline_core's `DragKind::TrackGain` (begun by `Drag::begin_track_gain` through `press_track_gain`, SR10043, committed by the generic
// `Drag::finish`) words itself through `drag_note_text`'s one arm, `Drag::track_gain_note`: the live line
// `track-gain: A1 -3.0 dB ..` while held, the same line as the note after the release. The face adds no fn.

#[cfg(test)]
mod striatrackgaindrag_tests {
    use super::*;

    /// M3: A1 at -6 dB; a press on its badge, 6 px up and the release set -3 dB in ONE undo step with the note
    /// `track-gain: A1 -3.0 dB` (live with ` ..` before the release); a still click on the badge leaves the gain.
    #[test]
    fn striatrackgaindrag_face_drag_sets_gain_and_note() {
        let (tl, src) = synth_fixture();
        let tl = tl.set_track_gain(1, -600).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let (x, y) = (4.0, face.layout().row_y(1) as f64 + 4.0);
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
        face.on(&SMessage::BrowserMouseMove(x, y - 6.0, 0));
        assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -3.0 dB .."));
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-600, 0), "nothing committed yet");
        face.on(&SMessage::BrowserButton { down: false, x, y: y - 6.0, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-300, 1));
        assert_eq!(face.notes.note.as_deref(), Some("track-gain: A1 -3.0 dB"));
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        face.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (-300, 1), "a still click sets nothing");
    }
}
// ---- STRIATRACKGAINDRAGHOSTORDER (LEDGER SR10043): the badge press first on the host (named tail block) ----
// NLE-TRACK-GAIN-DRAG-HOSTORDER. With the header column off the gain badge sits on the lane, so before this a plain press
// on it went to whichever earlier begin of `Face::press` lay under it: the selected audio clip's envelope line, the selected
// video clip's opacity curve, a transition widget at the 24 px row (and a latched meter on a canvas under about 65 px wide),
// while the kernel Player (`edit_begin` -> `Drag::begin_grab`) began the badge drag. `Face::press` now calls SR9987's ONE
// `Drag::begin_track_gain` first, with `press_grab`'s modifier rule (Shift; Ctrl / Cmd the slip modifier), so the badge is
// first on both faces; anywhere off a badge the press is the chain it always was.
// STRIAFACEPRESS (LEDGER SR1306): this block's press fn moved into timeline_core::face (`face::press` / `face::click`, the press and click order).

#[cfg(test)]
mod striatrackgaindraghostorder_tests {
    use super::*;

    /// A1 at -3 dB, its first clip selected with an envelope flat at +12 dB, and the point `(12, gain line)` on both the
    /// badge and the envelope line.
    fn badge_over_envelope() -> (Face, f64, f64) {
        let (tl, src) = synth_fixture();
        let env = timeline_core::GainEnv::EMPTY.with(13, 1200).unwrap().with(22, 1200).unwrap();
        let tl = tl.set_gain_env(1, 0, env).unwrap().set_track_gain(1, -300).unwrap();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.state.select(1, 0).unwrap();
        let l = face.layout();
        let (top, bottom) = view::gain_env_rows(&l, 1);
        let (x, y) = (12.0, view::gain_y(1200, top, bottom) as f64);
        let r = view::track_gain_badge_rect(&l, &face.state.timeline, 1).unwrap();
        assert!(x >= r.0 as f64 && x < r.2 as f64 && y >= r.1 as f64 && y < r.3 as f64, "the point is on the badge");
        let clip = face.state.timeline.tracks[1].clips[0];
        assert!(view::env_grab(&l, 1, &clip, x, y).is_some(), "the point is on the envelope line");
        (face, x, y)
    }

    /// M3: the plain press on the shared point begins the badge drag (it began the envelope drag before); 6 px up and the
    /// release set 0 dB in ONE undo step with the envelope untouched; with the badge gone the same press is the envelope's.
    #[test]
    fn striatrackgaindraghostorder_badge_beats_the_envelope() {
        let (mut face, x, y) = badge_over_envelope();
        let env0 = face.state.timeline.tracks[1].clips[0].gain_env;
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
        face.on(&SMessage::BrowserMouseMove(x, y - 6.0, 0));
        face.on(&SMessage::BrowserButton { down: false, x, y: y - 6.0, mods: 0, surface: 0 });
        assert_eq!((face.state.timeline.tracks[1].gain_cdb, face.state.undo_depth()), (0, 1));
        assert_eq!(face.state.timeline.tracks[1].clips[0].gain_env, env0, "the envelope untouched");
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::GainEnv), "a 0 dB track paints no badge");
    }

    /// M3: a Shift press on the badge is not the badge's (`press_grab`'s modifier rule): it falls through the chain.
    #[test]
    fn striatrackgaindraghostorder_shift_falls_through() {
        let (mut face, x, y) = badge_over_envelope();
        face.on(&SMessage::BrowserButton { down: true, x, y, mods: bandy::MOD_SHIFT, surface: 0 });
        assert_ne!(face.dragging().map(|d| d.kind), Some(DragKind::TrackGain));
    }
}
// ---- STRIATCENTRYSRCRATE (LEDGER SR9991): slip / rtrim timecode amounts through the selected clip's rate (named tail block) ----
// SR9097's `tc_amount_verb` reads a typed timecode as TIMELINE ticks and rewrote it to `slip <d>` / `rtrim in|out <d>`,
// whose `d` is SOURCE ticks, so on a re-rated clip the edit moved another span than typed. Its `Ok(d)` arm now passes `d`
// through `src_rate_amount`: `slip` and `rtrim` go through timeline_core's `EditorState::tc_src_delta` (the slip scaled
// at the clip's rate, an edge through the existing `edge_delta`), every other word (`slide`, and the siblings' fade /
// nudge / marker-move arms) keeps `d`. At 1x nothing changes; a plain integer amount never reaches here (source ticks).
// FOLD NOTE: the SR9097 tail's "Owed:" comment line is edited in place by SR9902 (STRIATCENTRYNUDGE), SR9915
// (STRIATCENTRYMARKER) and this arc: the fold keeps the union of the three edits on that one line. SR9904 (fade) and
// SR9915 edit `tc_amount_verb`'s doc line and add arms; SR9904 edits the `match` line; none touches the `Ok(d)` line.
impl Face {
    /// STRIATCENTRYSRCRATE (SR9991): the integer a timecode amount `d` (timeline ticks) becomes for the word `w`:
    /// the selected clip's source ticks for `slip` / `rtrim in|out`, `d` for any other word.
    fn src_rate_amount(&self, w: &[&str], d: i64) -> i64 {
        match w {
            ["slip", _] => self.state.tc_src_delta(None, d),
            ["rtrim", e, _] => self.state.tc_src_delta(Some(if *e == timeline_core::editor::EDGE_IN { Edge::In } else { Edge::Out }), d),
            _ => d,
        }
    }
}
// ---- STRIACLIPSWAPSYNCBUTTON (LEDGER SR9968): the sync swap buttons' words (named tail block) ----
// The stria-view buttons `Swap < Sync` / `Swap > Sync` send the VERBS words `swap-prev-sync` / `swap-next-sync`, read on
// `Face::verb`'s first line as `swap-prev sync` / `swap-next sync` (SR930's `proxy_alias` way): timeline_core's one dispatch
// (`EditorState::verb`, `swap_sync_word`, `swap_selected_by`), one commit, the undo entry and any refusal naming the sync
// form as the SR9297 chords do. The alias sits on the face, not in a word fn: the swap word fn is timeline_core's.

// ---- STRIAEXPORTPRESETEDLCOLON (LEDGER SR9970): presets a --do token cannot reach, named at open (named tail block) ----
// SR9234 owed NLE-EXPORT-PRESET-EDLCOLON: the save word refuses a `:` / `,` name, but an EDL may still carry one (the
// `* UNA EXPORT` grammar takes any non-empty name, so the document opens on the host and in the kernel Player alike). The
// open road (`Face::with_doc`) adds ONE clause to its message row (`last_error`, after the autosave offers) naming each
// preset whose name timeline_core's ONE rule `preset_name_unreachable` flags. Measured: the typed words split their name
// on whitespace only (`export_preset_verb` takes the trimmed rest), so `export-preset run|drop <name>` still reach it; no
// rename word exists, and the save word refuses the name. No commit, no undo step, no dirty document.


impl Face {
    /// The open road's clause: `export-presets: "<name>", ...: <PRESET_UNREACHABLE_NOTE>` joined after any message already
    /// on the row; nothing when every preset name can be carried.
    fn note_unreachable_presets(&mut self) {
        let Some(clause) = timeline_core::face::notes::unreachable_presets_clause(&self.state.timeline) else { return }; // STRIAFACENOTES (SR1322): timeline_core::face's text
        self.notes.error = Some(timeline_core::face::notes::error_clause(self.notes.error.take(), clause));
    }
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): the `close-gaps keep all` / `close-gaps keep sync` message row (named tail block) ----
// Both words ride timeline_core's ONE verb dispatch (one commit). SR9028's note rule: `close-gaps keep all: closed 1 gap,
// kept 1 gap` stands on the face note only when a faded gap stayed open (gaps counted by `gap_count_all`, the sync form by
// `sync_gaps`). A refusal is on last_error: `close-gaps keep all: A1: <why>` names the refusing track (`track_name`, the op
// asked again), `close-gaps keep sync: <why>`. Any other `close-gaps keep <x>` refuses naming every form (`GAPS_KEEP_FORMS`).
impl Face {
    /// The `close-gaps keep all` / `close-gaps keep sync` words with their notes, and the usage refusal for any other
    /// `close-gaps keep <x>`; `None` for any other word (bare `close-gaps keep` is SR9028's).
    fn gaps_keep_all_note_verb(&mut self, v: &str) -> Option<bool> {
        let w: Vec<&str> = v.split_ascii_whitespace().collect();
        let sync = match w.as_slice() {
            ["close-gaps", "keep", "all"] => false,
            ["close-gaps", "keep", "sync"] => true,
            ["close-gaps", "keep", _, ..] => {
                self.notes.error = Some(timeline_core::face::notes::close_gaps_keep_forms_refusal());
                return Some(true);
            }
            _ => return None,
        };
        let word = if sync { "close-gaps keep sync" } else { "close-gaps keep all" };
        let gaps = |tl: &Timeline| if sync { tl.sync_gaps().len() } else { tl.gap_count_all() };
        let before = gaps(&self.state.timeline);
        match self.state.verb(word) {
            Some(Err(e)) => self.notes.error = Some(timeline_core::face::notes::close_gaps_keep_all_refusal(&self.state.timeline, sync, word, &e)), // STRIAFACENOTES (SR1321): timeline_core::face's text
            Some(Ok(())) => {
                let kept = gaps(&self.state.timeline);
                if let Some(n) = timeline_core::face::notes::close_gaps_keep_all_note(word, before.saturating_sub(kept), kept) {
                    self.notes.set(Some(n)); // STRIAFACENOTES (SR1321): timeline_core::face's text
                }
            }
            None => return Some(false),
        }
        Some(true)
    }
}

// ---- STRIAGAPTRACKSLINK (LEDGER SR9813): a gap-close-tracks that would part a linked clip names it (named tail block) ----
// The parent `gap_word`'s refusal line asks `link_split_text` first: on `EditError::LinkSplit` it names the first linked
// clip the close would part, by track label and 1-based index, read through timeline_core's
// `Timeline::close_gaps_tracks_split` on the untouched timeline, around the ONE Display text:
// `<word>: <label> clip <n>: <EditError>; use gap-close-sync`. Any other refusal (or no clip found): `None`, so the
// parent's `<word>: <EditError>` stands.
impl Face {
    /// STRIAGAPTRACKSLINK: the named refusal text for a `LinkSplit`; `None` for any other error.
    fn link_split_text(&self, v: &str, e: EditError) -> Option<String> {
        timeline_core::face::notes::link_split_text(&self.state.timeline, v, e) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}

// ---- STRIABINSORTPERSIST (LEDGER SR9868): the bin's order kept in Principia's stria.binsort (named tail block) ----
// The bin's order and direction (SR9214's sort, SR9240's `desc`) are a preference: Principia's `stria.binsort` row,
// `<order>[ desc]`. The face reads no store (the SR884 / SR917 road): stria-view hands it the stored row and a write sink
// at a window's open ([`Face::with_binsort`]); the one sort word fn `binsort_verb` is wrapped by `binsort_kept_verb`, which
// hands the sink the row only when the order or the direction changed. The open itself never calls the sink. The filter
// text is not kept: a kept filter would hide reels on the next launch with nothing on screen saying why. The witness never
// reads the person's store. The row's schema declaration is owed (NLE-BIN-SORT-SCHEMA; an undeclared key passes the check).

/// STRIABINSORTPERSIST (SR9868): Principia's namespace for the bin's order row.
pub const BINSORT_NS: &str = "stria";
/// STRIABINSORTPERSIST (SR9868): Principia's key for the bin's order row (`stria.binsort`).
pub const BINSORT_KEY: &str = "binsort";

/// STRIABINSORTPERSIST (SR9868): the stored row of a bin view: the order's word, then ` desc` when reversed. Pure; the
/// filter is not in it. `BinView::sort_word` from a default view reads it back.
pub fn binsort_row(bv: &view::BinView) -> String {
    format!("{}{}", bv.sort.name(), if bv.desc { " desc" } else { "" })
}

impl Face {
    /// STRIABINSORTPERSIST: the bin's order from the stored row (`None` or empty: document order) and the sink each later
    /// change of the order is handed to. A row no order names keeps document order and says why on the message row,
    /// naming every form. The sink is not called here.
    pub fn with_binsort(mut self, stored: Option<&str>, sink: impl FnMut(&str) + Send + 'static) -> Face {
        let row = stored.unwrap_or("").trim();
        if !row.is_empty() {
            match view::BinView::default().sort_word(row) {
                Some((s, d)) => {
                    self.bin_view.sort = s;
                    self.bin_view.desc = d;
                }
                None => self.notes.error = Some(format!("bin-sort: stored stria.binsort {row} unknown ({} [desc])", view::BinSort::NAMES.join("|"))),
            }
        }
        self.binsort_sink = Some(Box::new(sink));
        self
    }
    /// STRIABINSORTPERSIST: `binsort_verb`, then the row to the sink when the order or its direction changed (a filter, a
    /// refusal or an unchanged order writes nothing); `None` for any other word.
    fn binsort_kept_verb(&mut self, v: &str) -> Option<bool> {
        let was = (self.bin_view.sort, self.bin_view.desc);
        let r = self.binsort_verb(v)?;
        if was != (self.bin_view.sort, self.bin_view.desc) {
            let row = binsort_row(&self.bin_view);
            if let Some(sink) = self.binsort_sink.as_mut() {
                sink(&row);
            }
        }
        Some(r)
    }
}

// ---- STRIARECENTOPEN (LEDGER SR9816): open-recent <n> opens the n-th recent document (named tail block) ----
// A face's document was fixed at `Face::new` (SR884's NLE-RECENT-OPEN). `open-recent <n>` (1-based, in the order
// `--do recent` prints Principia's `stria.recent`; entry 1 is the window's own document) opens that file IN this face: the
// EDL read and parsed once (`edl::parse`), its reels found by THE reel walk stria-view's `load` calls too
// ([`add_doc_reels`]: this session's reel paths by reel name, then the document's `* UNA MEDIAPATH`, else its `* UNA SEQPATH`), then a FRESH face built
// through `Face::new` and its own builders (`with_doc`, `with_reel_paths`, `with_audio`, `serve_threads`) takes the person's
// session state across ([`Face::carry_session`]) and replaces this one. Everything the document owns (undo, marks, caches,
// peaks, autosave, watch) starts as a launch on that file would. No undo step; the face is clean after.
// Refused by name, the face untouched, in this order: no recent document; the usage (bare, not a number, out of range);
// the document already open; unsaved changes; background work running (each of BUSY_KINDS: its result would be lost);
// the file's read / parse error; another timebase (serve's clock is fixed at launch); a reel this session has no path for
// and the document carries no media path nor sequence pattern for (an EDL names no movie file). What the face cannot reach is owed: the
// window title stays the launch file's (NLE-RECENT-OPEN-TITLE); the store is not rewritten by an in-session open, so the
// face's refolded list and Principia's row can differ until the next launch (NLE-RECENT-OPEN-REMEMBER).

/// STRIARECENTOPEN (SR9816): THE reel walk (lifted from stria-view's `load`): each non-title source of `tl` added to
/// `sources` from `paths` by reel name, then the document's `* UNA MEDIAPATH` files (nle.rs `media_doc_paths`, read against `doc`'s folder; a `paths` entry wins; a `%0Nd` path a PNG sequence, else the file's bytes), else from the document's
/// `* UNA SEQPATH` (read against `doc`'s folder; a failure there is `Sources::seq_lost`'s named refusal, the document
/// still loads), else refused: `no --src for reel <reel>`; a read or decode error is `<path>: <error>`. `peak`: `Some(dir)`
/// notes each file and the per-user peak dir for the opt-in peak cache.
pub fn add_doc_reels(sources: &mut Sources, tl: &Timeline, doc: &std::path::Path, paths: &[(String, std::path::PathBuf)], peak: Option<Option<std::path::PathBuf>>) -> Result<(), String> {
    let paths: Vec<(String, std::path::PathBuf)> = paths.iter().cloned().chain(crate::nle::media_doc_paths(tl, doc).into_iter().map(|(r, p)| (r, p.into()))).collect(); // STRIARECENTMEDIAPATH (SR10081): the document's `* UNA MEDIAPATH` files after `paths`, so `load` and `open-recent` read them alike (nle.rs `media_doc_paths`)
    for s in tl.sources.iter().filter(|s| s.title.is_none()) {
        let Some((_, path)) = paths.iter().find(|(r, _)| *r == s.reel) else {
            if sources.add_doc_sequence(&crate::nle::seq_doc_resolve(s, doc)).is_some() {
                continue;
            }
            return Err(format!("no --src for reel {}", s.reel));
        };
        let p = path.to_string_lossy();
        if crate::nle::seq_pattern(&p).is_some() {
            sources.add_sequence(s.id, &p).map_err(|e| format!("{p}: {e}"))?;
            continue;
        }
        sources.add_file(s.id, path).map_err(|e| format!("{p}: {e}"))?; // DEMUX-READ-SPANS (SR1427): the reel read through its file
        if let Some(dir) = &peak {
            sources.note_path(s.id, path);
            sources.note_peak_dir(dir.clone());
        }
    }
    Ok(())
}

/// STRIARECENTOPEN (SR9816): a timebase as the refusal names it (`25 fps`, else `<num>/<den> s ticks`).
fn tb_words(tl: &Timeline) -> String {
    tl.fps().map(|f| format!("{f} fps")).unwrap_or_else(|| format!("{}/{} s ticks", tl.tb.num, tl.tb.den))
}

impl Face {
    /// STRIARECENTOPEN (SR9816): the recent documents, newest first, as [`recent_docs`] reads Principia's row (stria-view's
    /// window hands them in at the open; the witness never reads the person's store).
    pub fn with_recent(mut self, recent: Vec<String>) -> Face {
        self.recent = recent;
        self
    }
    /// STRIARECENTOPEN (SR9816): the face's recent documents, newest first.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }
    /// STRIARECENTOPEN (SR9816): the `open-recent <n>` word; every refusal is `open-recent: <why>` on the message row.
    fn open_recent_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.trim().strip_prefix("open-recent")?;
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let k = self.recent.len();
        if k == 0 {
            self.notes.error = Some("open-recent: no recent document".to_string());
            return Some(true);
        }
        let n = match rest.trim().parse::<usize>() {
            Ok(n) if (1..=k).contains(&n) => n,
            _ => {
                self.notes.error = Some(format!("open-recent: usage: open-recent <n>, 1 to {k}, {k} recent document{}", if k == 1 { "" } else { "s" }));
                return Some(true);
            }
        };
        let path = std::path::PathBuf::from(&self.recent[n - 1]);
        match self.open_doc(&path) {
            Ok(()) => {
                let clips: usize = self.state.timeline.tracks.iter().map(|t| t.clips.len()).sum();
                let name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
                self.notes.set(Some(format!("open-recent: {name} opened, {clips} clip{}", if clips == 1 { "" } else { "s" })));
            }
            Err(e) => self.notes.error = Some(format!("open-recent: {e}")),
        }
        Some(true)
    }
    /// STRIARECENTOPEN (SR9816): open the EDL at `path` in this face (the refusals in the block comment, each leaving the
    /// face untouched); the list is refolded with `path` first.
    pub fn open_doc(&mut self, path: &std::path::Path) -> Result<(), String> {
        let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if self.doc_path.as_deref().is_some_and(|d| canon(d) == canon(path)) {
            return Err(format!("{} is already open", path.display()));
        }
        if self.dirty() {
            return Err("unsaved changes; save first".to_string());
        }
        if let Some(kind) = BUSY_KINDS.iter().find(|k| self.busy(k)) {
            return Err(format!("{kind} running; open after it ends"));
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let tl = timeline_core::edl::parse(&text, self.state.timeline.fps().unwrap_or(25)).map_err(|e| format!("{}: {e}", path.display()))?;
        if tl.tb != self.state.timeline.tb {
            return Err(format!("{}: {}, this window's clock runs {}", path.display(), tb_words(&tl), tb_words(&self.state.timeline)));
        }
        let mut sources = Sources::new(&tl);
        add_doc_reels(&mut sources, &tl, path, &self.reel_paths, None).map_err(|e| format!("{}: {e}", path.display()))?;
        self.reopen(path, tl, sources);
        Ok(())
    }
    /// STRIARECENTOPEN (SR9816): replace this face by a fresh one on (`path`, `tl`, `sources`) through `Face::new` and its
    /// builders; the device, the session state ([`Face::carry_session`]) and the served threads come across.
    fn reopen(&mut self, path: &std::path::Path, tl: Timeline, sources: Sources) {
        let mut fresh = Face::new(EditorState::new(tl), sources, self.canvas, self.order, self.labels.is_some()).with_doc(Some(path)).with_reel_paths(self.reel_paths.clone());
        if let Some(out) = self.play.out.take() {
            fresh = fresh.with_audio(out, self.play.rate);
        }
        fresh.carry_session(self);
        if self.scan.thread {
            fresh.serve_threads();
        }
        if let Some(row) = remember_doc(path, Some(&fresh.recent.join("\n"))) { // the carried list
            fresh.recent = recent_docs(Some(&row));
        }
        *self = fresh;
    }
    /// STRIARECENTOPEN (SR9816): THE person-level state a document open keeps (the surfaces, the keys, the view's tools and
    /// toggles, the readout, the entry line's history, the picked export preset, the recent list, the bin order's store sink, the preset table). A NEW field that belongs
    /// to the person, not the document, must be added HERE (and to `striarecentopen_carry_session_keeps_every_field`);
    /// a field left out starts fresh with the opened document.
    fn carry_session(&mut self, old: &mut Face) {
        self.surface = old.surface;
        self.split = old.split;
        self.keymap = std::mem::take(&mut old.keymap);
        self.keys = std::mem::take(&mut old.keys);
        self.help_table = std::mem::take(&mut old.help_table); // STRIAKEYSDEFAULT (SR1312): the help rows of the carried keys
        self.core.headers = old.core.headers;
        self.bin_view = std::mem::take(&mut old.bin_view);
        self.binsort_sink = old.binsort_sink.take(); // STRIARECENTCARRYSINKS (SR10080): the bin order's store sink (SR9868) follows the order it writes
        self.core.snap_off = old.core.snap_off;
        self.core.roll_tool = old.core.roll_tool;
        self.core.ripple_all = old.core.ripple_all;
        self.core.row_step = old.core.row_step;
        self.through_marks = old.through_marks;
        self.core.tc = old.core.tc;
        self.entry = timeline_core::face::EntryState { text: None, ..std::mem::take(&mut old.entry) }; // STRIAFACEENTRY (SR1317): the caret / fired lines / cycle carry, the open text does not (as EntryEd did)
        self.seq_offer = std::mem::take(&mut old.seq_offer);
        self.export_preset = old.export_preset;
        self.presets = old.presets; // STRIARECENTCARRYSINKS (SR10080): the operator's preset table (SR9891) the carried pick may name
        self.recent = std::mem::take(&mut old.recent);
    }
}

#[cfg(test)]
mod striarecentopen_tests {
    use super::*;

    /// Every carried field set away from its default survives `reopen`; the document's own state starts fresh.
    #[test]
    fn striarecentopen_carry_session_keeps_every_field() {
        let (tl, src) = synth_fixture();
        let one = std::path::PathBuf::from("striarecentopen-no-such-dir/one.edl"); // never read or written: reopen is handed the timeline
        let mut f = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(&one)).with_recent(vec!["/a.edl".into(), "/b.edl".into()]);
        let kept = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = kept.clone();
        f = f.with_binsort(None, move |row: &str| sink.lock().unwrap().push(row.to_string()));
        f = f.with_export_presets("tiny: h264 + aac:48 crf=40 scale=1/4");
        f.surface = Some(7);
        f.split = Some(Split { preview: 3, tracks: 7, preview_canvas: (320, 90), bin: None });
        f.keymap = Keymap::from_pairs(vec![("q".to_string(), Some("play"))]);
        f.keys = vec![("x".to_string(), "play")];
        f.core.headers = true;
        f.bin_view.filter = "B".to_string();
        f.core.snap_off = true;
        f.core.roll_tool = true;
        f.core.ripple_all = true;
        f.core.row_step = view::ROW_DEFAULT + 1;
        f.through_marks = true;
        f.core.tc = Some(TcUnit::Frames);
        f.entry.hist.push("goto 10".to_string());
        f.export_preset = crate::nle_export::preset_named("web");
        f.state.seek(17);
        let two = std::path::PathBuf::from("striarecentopen-no-such-dir/two.edl");
        let (tl2, src2) = synth_fixture();
        f.reopen(&two, tl2, src2);
        assert_eq!(f.doc_path(), Some(two.as_path()));
        assert_eq!((f.surface, f.split.map(|s| s.preview)), (Some(7), Some(3)));
        assert_eq!(f.keymap, Keymap::from_pairs(vec![("q".to_string(), Some("play"))]));
        assert_eq!(f.keys, vec![("x".to_string(), "play")]);
        assert!(f.core.headers && f.core.snap_off && f.core.roll_tool && f.core.ripple_all && f.through_marks);
        assert_eq!(f.bin_view.filter, "B");
        assert_eq!(f.core.row_step, view::ROW_DEFAULT + 1);
        assert_eq!(f.core.tc, Some(TcUnit::Frames));
        assert_eq!(f.entry.hist, vec!["goto 10".to_string()]);
        assert_eq!(f.export_preset.map(|p| p.name), Some("web"));
        assert_eq!(f.recent()[0], two.to_string_lossy(), "the list refolded, the opened document first");
        assert_eq!(f.recent()[1..], ["/a.edl".to_string(), "/b.edl".to_string()]);
        assert_eq!((f.state.playhead, f.state.undo_depth(), f.dirty()), (0, 0, false), "the document's state starts fresh");
        assert!(kept.lock().unwrap().is_empty(), "the open never calls the carried sink");
        assert!(f.verb("bin-sort name"));
        assert_eq!(kept.lock().unwrap().clone(), ["name"], "a sort change after the open is still kept (SR9868's sink carried)");
        assert_eq!(f.preset_table().iter().map(|p| p.name).collect::<Vec<_>>(), ["web", "archive", "proxy", "tiny"], "the operator's rows carried (SR9891)");
        assert!(f.verb("preset tiny"));
        assert_eq!(f.export_preset().map(|p| p.name), Some("tiny"), "THE lookup over the carried table");
    }
}

// ---- STRIATITLEEDITBUTTON (LEDGER SR9881): the Retitle button opens the entry line on the selected title's text (named tail block) ----
// SR970's `retitle <text>` needed a text field to have a button; SR9097's entry line is that field. The word `retitle-edit`
// (VERBS before `help`, stria-view's Retitle button) opens the entry line through `Face::entry_open` holding `retitle <text> `,
// the selected title's current text with each line break written back as the two typed characters `\n` (`retitle_line`, the
// inverse of SR9029's `title_lines`); the person edits it there and Return fires it through `Face::verb`, so SR970's ONE
// `EditorState::retitle` commit is the edit (one undo step; an unchanged line no step). The title lookup and its refusals are
// SR9077's `selected_title_style`. A view word: no commit, the document not dirtied. Round-trip loss, named: a title text
// holding a backslash followed by `n` as two characters (reachable only from an EDL or `Timeline::set_title`, since a typed
// `\n` is already a break) refires as a line break. Owed: NLE-TITLE-EDIT-BUTTON-STATE (a Tetra Button carries no state, so the
// button is not greyed off a title: the refusal on the message row stands in).



impl Face {
}

#[cfg(test)]
mod striatitleeditbutton_tests {
    use super::*;

    /// `retitle_line` writes a break as `\n`, and `title_lines` reads it back; the named loss: a literal backslash-n
    /// (two characters) comes back as a break.
    #[test]
    fn striatitleeditbutton_retitle_line_round_trip() {
        let back = |t: &str| timeline_core::editor::title_lines(retitle_line(t).strip_prefix("retitle ").unwrap_or(""));
        assert_eq!(retitle_line("Hello"), "retitle Hello");
        assert_eq!(retitle_line("Top\nBottom"), "retitle Top\\nBottom");
        assert_eq!(back("Top\nBottom"), "Top\nBottom");
        assert_eq!(back("Hello"), "Hello");
        assert_eq!(back("a\\nb"), "a\nb", "the named loss: a literal backslash-n refires as a break");
    }

    /// The word sits before `help` (help last); on a fresh face (nothing selected) it is the refusal, the entry closed,
    /// no undo step.
    #[test]
    fn striatitleeditbutton_word_before_help_refuses_without_a_title() {
        let at = VERBS.iter().position(|v| *v == "retitle-edit").expect("a VERBS word");
        assert!(at < VERBS.len() - 1 && VERBS.last() == Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("retitle-edit"));
        assert_eq!(face.notes.error.as_deref(), Some(RETITLE_EDIT_REFUSAL));
        assert_eq!((face.entry(), face.state.undo_depth(), face.dirty()), (None, 0, false));
    }
}

// ---- STRIAWATCHRELINKBUTTON (LEDGER SR9941): the Relink Reel button opens the entry line on a reel's relink (named tail block) ----
// SR9181's `relink <reel> <path>` owed its button because a button carries no path (NLE-WATCH-RELINK-BUTTON, BUILT here).
// The face word `relink-edit` (VERBS, stria-view's Relink Reel button) opens SR9097's entry line through `entry_open`
// holding `relink <reel> <its file> `: the reel is the FIRST lost reel (`watch_lost`), else the selected (primary) clip's
// reel when `reel_paths` holds a file for it; the file is that reel's `reel_paths` entry, so the user edits the old path.
// Return fires SR9181's unchanged `relink` (it takes the rest of the line as the path, so a path holding a space rides).
// Nothing to relink: `RELINK_EDIT_REFUSAL` on the message row, the entry line untouched. A view word: no commit, the
// document untouched. Facts: with several lost reels the button opens the first, and a second press opens the same one;
// the button is never greyed (a Tetra Button carries no state), the refusal says it instead. No lock: face-thread fields.

/// STRIAWATCHRELINKBUTTON (SR9941): `relink-edit` with no lost reel and no selected clip on a reel with a file.
pub const RELINK_EDIT_REFUSAL: &str = "relink-edit: no lost reel, and no selected clip on a reel with a file";

impl Face {
    /// STRIAWATCHRELINKBUTTON (SR9941): the `relink-edit` word (taken, refused or not, as `Some(true)`); `None` for any
    /// other word.
    fn relink_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "relink-edit" {
            return None;
        }
        let selected = self.state.selected().and_then(|c| self.state.timeline.source(c.src).map(|s| s.reel.clone()));
        let reel = self.watch_lost().into_iter().next().or(selected);
        let found = reel.and_then(|r| self.reel_paths.iter().find(|(p, _)| *p == r).map(|(p, f)| (p.clone(), f.clone())));
        match found {
            Some((reel, file)) => {
                self.entry_open(&format!("enter relink {reel} {}", file.display()));
                self.notes.error = None;
            }
            None => self.notes.error = Some(RELINK_EDIT_REFUSAL.into()),
        }
        Some(true)
    }
}

#[cfg(test)]
mod striawatchrelinkbutton_tests {
    use super::*;

    /// `relink-edit` sits immediately before `help`; on a face with no reel files it refuses by the const, the entry line
    /// stays closed and nothing is committed.
    #[test]
    fn striawatchrelinkbutton_word_before_help_and_refuses() {
        let n = VERBS.len();
        assert_eq!(&VERBS[n - 8..n - 6], &["relink-edit", "swap-prev-sync"]); // fold3 round three (SR10077): the first batch's six words (swap-prev-sync .. grade-slider) sit between relink-edit and help; was: assert_eq!(&VERBS[n - 2..], &["relink-edit", "help"]);
        assert_eq!(VERBS.last(), Some(&"help"));
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 0).unwrap();
        let depth = f.state.undo_depth();
        assert!(f.verb("relink-edit"));
        assert_eq!(f.notes.error.as_deref(), Some(RELINK_EDIT_REFUSAL));
        assert_eq!(f.entry(), None);
        assert_eq!(f.state.undo_depth(), depth);
    }
}

// ---- STRIACLIPINFOHOVERLEAVE (LEDGER SR9909): another Surface's pointer message clears the face's pointer (named tail block) ----
// NLE-CLIP-INFO-HOVER-LEAVE: `Face.pointer` is the last position the face's own Surface reported, and `takes` drops every
// other Surface's pointer message, so a pointer gone to the preview, bin or aux Surface left `hovered_clip` (and the
// `clip-info (hover)` road, the reel hover line, `track-info`'s hover, the band cursor, the wheel anchor) on a stale spot.
// `Face::on`'s first call is [`Face::pointer_leave`]: a pointer message (not a resize) stamped with another Surface clears
// `pointer`, unless a drag or a source scrub is live (those write `pointer` from the preview Surface themselves). When a
// dwelt reel hover line goes out it runs `self.on(msg)` once more and asks the repaint. That recursion ends after one step:
// the cleared field makes the second call's `pointer_leave` return `None`, so the message goes on down the usual road.
// Owed: NLE-CLIP-INFO-HOVER-LEAVE-BUS (bandy carries no window-leave message: a pointer that leaves for no Surface keeps
// its last position until bandy sends one).

impl Face {
    /// STRIACLIPINFOHOVERLEAVE: another Surface's pointer message clears the face's pointer (`Some(true)` when a dwelt
    /// hover line went out; the message was handed on once); `None` hands the message on unchanged.
    fn pointer_leave(&mut self, msg: &SMessage) -> Option<bool> {
        let (ev, l) = (self.event(msg), self.layout());
        if !timeline_core::face::leave(&ev, &mut self.core, &self.state, &l, self.labels.is_some()) { // STRIAFACEBIN (LEDGER SR1309): timeline_core::face's
            return None;
        }
        let _ = self.on(msg);
        Some(true)
    }
}
// ---- STRIAKEYFORHELP (LEDGER SR9889): key-for, key-of and words read the help's key table (named tail block) ----
// NLE-KEY-FOR-HELP. The help paints [`Face::keys`] (SR9161: the built-in [`KEYS`] or a keys file's), while `key-for`,
// `key-of` and `words` read the built-in table, so with a keys file loaded they named chords the help did not show. The
// one filter and the one find now take a table: `key-for`, `key-of` and `words` pass the face's own, [`keys_for`] and
// [`action_of`] stay one-line delegates over the built-in table. timeline_core's HELP gains `key-for`'s phrase, so a
// keys-file chord bound to it reads a phrase in the help. View words still: no undo step, not dirty.

pub use timeline_core::face::{action_of_in, keys_for_in}; // STRIAHOSTROADS N (SR1353): the key table lookups are timeline_core::face's (beside HelpTable::keys)
pub use timeline_core::face::info::playhead_info_line; // STRIAHOSTROADS N (SR1353): the `playhead-info` line is timeline_core::face::info's
pub use timeline_core::editor::{add_title, next_speed, rspeed_cycle, speed_verb, speed_word, SPEED_CYCLE, TITLE_SECS}; // STRIAHOSTROADS E (SR1354): the speed and title words are THE dispatch's (timeline_core editor.rs tail)
pub use timeline_core::face::notes::{RETITLE_EDIT_REFUSAL, TITLE_INK_EDIT_REFUSAL, TITLE_SIZE_EDIT_REFUSAL}; // STRIAHOSTROADS E (SR1354): the title fields' refusals are timeline_core::face's
#[cfg(test)]
use timeline_core::face::edits::mark_arg; // STRIADROPFRAMEFACE's inline KAT reads it (moved to timeline_core::face::edits, SR1354)
use timeline_core::face::says::{gaps_at, gaps_len};
pub use timeline_core::face::picks::{goto_target, tc_unit_of, GRADE_SLIDER_USAGE}; // STRIAHOSTROADS P (SR1355): goto's target, the tc unit words and the grade slider's usage are timeline_core::face::picks' // STRIAHOSTROADS N (SR1353): the gap lengths' rules are timeline_core::face::says' (the close-gaps lines read them)

// ---- STRIASOURCESELECTBIN (LEDGER SR9903): a Ctrl / Cmd release on a bin row selects every clip of its source (named tail block) ----
// NLE-SOURCE-SELECT-BIN (SR9510's owed "a click on a bin entry"). A plain release on a bin row inserts its reel (SR885 /
// SR9025) and a Shift release loads it (SR9045), so the select act rides Control or Super (Mac Cmd) on the release, the
// pair `Drag::begin_with` reads; Shift wins (Shift+Ctrl stays the load). The row (`view::bin_hit_from`, the stored
// source order: SR9214's shown order is not threaded there) hands its own SourceId to SR9510's `source_select_pick`
// (STRIASOURCESELECTBINID, SR10137), the pick the `source-select` word makes after its name lookup: the select-set road,
// the note and the unused refusal. No name is looked up, so a duplicated reel's later row selects its own clips, and a
// row with an empty or edge-spaced reel selects too, its note naming the reel as stored (`source-select : 1 clip
// selected` for an empty one). A view act: no undo step, not dirty. A live range drag is dropped, not laid.
// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.
// ---- STRIATRACKINFOHOVERBTN (LEDGER SR9950): the Track ? button's word reads no pointer (named tail block) ----
// NLE-TRACK-INFO-HOVER-BUTTON: a button press is `SMessage::Input` with no Surface (bandy's `SMessage::surface` is `None`),
// and the transport row is a Button, not a Surface, so nothing clears or updates `Face.pointer` when it fires: the bare
// `track-info` would describe the row the pointer last crossed on its way to the button. The face cannot tell a press from
// the typed word (both send the same text), so the `Track ?` button fires its own form, [`TRACK_INFO_BUTTON`]:
// `track_info_word` reads it as `track-info` with no hover (the selection's track, else the highest video track; the note
// head `track-info`). The bare word (typed, `--do track-info`) keeps SR9467's hover.

// ---- STRIAKEYSSTORELIVE (LEDGER SR9905): the key map re-taken while open (named tail block) ----
// NLE-KEYS-STORE-LIVE: a changed key map text (Principia's `stria.keys`, SR917) takes effect on an open face through
// [`Face::set_keymap`], THE one road SR886's [`parse_keymap`] match lives on ([`Face::with_keymap`] is its delegate at the
// open). A refused text keeps the overlay in force, whatever it is, and names why on `last_error` by the same
// [`KeymapError`] text; "" is the empty map (the built-in table). View-only: no undo step, nothing dirtied, no paint change.
// The face reads no store. Owed NLE-KEYS-STORE-WATCH, the lane (stria-view hears no Principia broadcast today): on
// `SMessage::Principia(PrincipiaCommand::PrefChanged { ns, key, value, .. }) if ns == nle_face::KEYS_NS && key ==
// nle_face::KEYS_KEY` -> `face.set_keymap(&nle_face::keys_text(c.keymap.as_deref(), || value.and_then(Str text)))`
// (`value: None` = unset -> "" the built-in table; the flag still wins).
impl Face {
    /// STRIAKEYSSTORELIVE (SR9905): the face's key overlay re-taken from `text` ([`parse_keymap`]); a refusal is
    /// `last_error` and the overlay in force is kept.
    pub fn set_keymap(&mut self, text: &str) {
        match parse_keymap(text) {
            Ok(m) => self.keymap = m,
            Err(e) => self.notes.error = Some(e.to_string()),
        }
    }
}
// ---- STRIAWORDSSYNTAX (LEDGER SR9937): words names each listed word's argument form (named tail block) ----
// NLE-WORDS-SYNTAX. `words <text>` lists each word with a usage row as `<word> <args> (<key>)`: the args are the row of
// the ONE word -> usage lookup [`entry_usage`] (the entry hint and the usage refusals read it) after its leading word, so
// `goto <timecode|frames>`, `mark in|out|clear (m)` (`mark`'s row lists no name form); a word without a row is
// byte-identical. The finished note is fitted to the message row through the entry hint's ONE [`elide_hint`] (the row's
// text width; labels off: whole), so `words export` ends in an ellipsis on a narrow glass. A view word still: no undo
// step, not dirty. Owed: NLE-WORDS-KERNEL.


impl Face {
}
// ---- STRIAXFORMHOVERLEAVE (LEDGER SR9929): any Surface but the split preview's clears its hover pointer (named tail block) ----
// NLE-XFORM-HOVER-LEAVE: SR9126's clear-and-unlight branch in [`Face::xform_split_pointer`] ran only for the tracks Surface,
// so a bin Surface pointer message (or any other numbered Surface's) left `xform_at`, the lit handle and the preview grab
// cursor stale. Its test is now "any Surface but the preview" (resize still kept out, the one re-entry still ends after one
// step because the second call sees `xform_at == None`). The later `if got != s.preview { return None; }` is now
// unreachable; it is left untouched so the edit stays one line. Owed: NLE-XFORM-HOVER-LEAVE-BUS (bandy carries no leave
// message), the same bus need as SR9909's NLE-CLIP-INFO-HOVER-LEAVE-BUS.

// ---- STRIACLIPTHROUGHMARKSAVE (LEDGER SR9913): the through-marks flag rides the document (named tail block) ----
// SR9299's `through-marks` flag is the face's own view state. `save` copies it onto the document
// (`Timeline::through_marks`, timeline_core's `* UNA THROUGHMARKS`) just before the one EDL writer, and every face open
// (`Face::new`) reads it back. The toggle word itself still touches no timeline: no undo step, `dirty` unchanged; a
// flag-only change is kept by an explicit save. The ticks are derived from `Timeline::through`, so nothing per cut is kept.
// NLE-CLIP-THROUGH-MARK-SAVE-AUTO BUILT by STRIAVIEWSTATEAUTOSAVE (SR9927): `doc_text` (the autosave text) writes `doc_timeline`, a clone carrying this copy.

impl Face {
    /// STRIACLIPTHROUGHMARKSAVE (SR9913): the document's flag set from the face's (called by `save` before it writes).
    fn keep_through_marks(&mut self) {
        self.state.timeline.through_marks = self.through_marks;
    }
    /// STRIACLIPTHROUGHMARKSAVE (SR9913): the face with the document's saved through-marks flag.
    fn through_marks_opened(mut self) -> Face {
        self.through_marks = self.state.timeline.through_marks;
        self
    }
}

#[cfg(test)]
mod striaclipthroughmarksave_tests {
    use super::*;

    /// The synth fixture with B split at 15 (one through edit), deselected, the playhead at 0.
    fn split() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 1).unwrap();
        f.state.seek(15);
        assert!(f.verb("split"));
        f.state.deselect();
        f.state.seek(0);
        f
    }

    /// On: the toggle alone dirties nothing; the saved text carries the line; a face opened on it has the flag on, is
    /// clean, and paints the saving face's bytes.
    #[test]
    fn striaclipthroughmarksave_on_reopens_on() {
        let mut f = split();
        let (depth, dirty) = (f.state.undo_depth(), f.dirty());
        assert!(f.verb("through-marks"));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.state.timeline.through_marks), (depth, dirty, false), "the toggle is a view word");
        f.keep_through_marks();
        let text = timeline_core::edl::write(&f.state.timeline, "THRU").unwrap();
        assert!(text.contains("* UNA THROUGHMARKS\n"), "{text}");
        let (_, src) = synth_fixture();
        let mut g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.through_marks && g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!((g.state.undo_depth(), g.dirty()), (0, false), "opened: clean");
        assert_eq!(g.paint_role(Role::Whole), f.paint_role(Role::Whole), "the same ticks");
    }

    /// Off (the default, or toggled back off): no line is written and the reopened face has the flag off.
    #[test]
    fn striaclipthroughmarksave_off_writes_nothing() {
        let mut f = split();
        assert!(f.verb("through-marks") && f.verb("through-marks"));
        f.keep_through_marks();
        let text = timeline_core::edl::write(&f.state.timeline, "THRU").unwrap();
        assert!(!text.contains("THROUGHMARKS"), "{text}");
        let (_, src) = synth_fixture();
        let g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(!g.through_marks);
    }
}
// ---- STRIAVIEWSTATEAUTOSAVE (LEDGER SR9927): the timeline as saved, one fn for save and the autosave (named tail block) ----
// `doc_timeline` is the document AS SAVED: a clone of the live timeline carrying the face's view state kept on the document
// (SR9913's through-marks flag, SR9206's source monitor). `save` and the autosave text (`doc_text`) both write it, so the two
// roads cannot disagree. In `save` it runs after the two keep lines, which have already copied both onto the live timeline,
// so the clone equals the live timeline there and the saved bytes are unchanged. `doc_text` takes `&self`: the clone moves
// nothing on the face (`dirty` still compares the live timeline with `clean`; no undo step; the autosave counts untouched).
// `recover` applies the recovered flag and monitor to the face, as an open does. A view-only change after the last
// autosave is not rewritten until the next edit (`autosave.written` compares the live timeline).

/// STRIAVIEWSTATEAUTOSAVE (SR9927): the prefix of the refusal when a document's saved source monitor cannot load (open, recover).
const SOURCEMON_REFUSED: &str = "sourcemon: ";

impl Face {
    /// STRIAVIEWSTATEAUTOSAVE (SR9927): the timeline as saved (a clone; the live timeline is not touched).
    fn doc_timeline(&self) -> Timeline {
        let mut tl = self.state.timeline.clone();
        tl.through_marks = self.through_marks;
        tl.source_mon = self.state.source_mon_kept();
        tl
    }
    /// STRIAVIEWSTATEAUTOSAVE (SR9927): after `recover`, the face's through-marks flag and source monitor from the recovered
    /// timeline; a monitor refusal is `last_error`.
    fn view_state_recovered(&mut self) {
        self.through_marks = self.state.timeline.through_marks;
        if let Err(e) = self.state.open_source_mon() {
            self.notes.error = Some(format!("{SOURCEMON_REFUSED}{e}"));
        }
    }
}

#[cfg(test)]
mod striaviewstateautosave_tests {
    use super::*;

    /// The synth fixture with B split at 15, deselected, the playhead at 0.
    fn split() -> Face {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        f.state.select(0, 1).unwrap();
        f.state.seek(15);
        assert!(f.verb("split"));
        f.state.deselect();
        f.state.seek(0);
        f
    }

    /// The autosave text carries the through-marks flag and the loaded monitor; the live face is not moved (no undo step,
    /// dirty unchanged, the live timeline unchanged); a face opened on the text has both, clean.
    #[test]
    fn striaviewstateautosave_autosave_text_keeps_view_state() {
        let mut f = split();
        assert!(f.verb("through-marks"));
        assert!(f.verb("source B") && f.verb("src-next"));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let (depth, dirty, live) = (f.state.undo_depth(), f.dirty(), f.state.timeline.clone());
        let text = f.doc_text(std::path::Path::new("cut.edl")).unwrap();
        assert!(text.contains("* UNA THROUGHMARKS\n"), "{text}");
        assert!(text.contains("* UNA SOURCEMON B 1\n"), "{text}");
        assert_eq!(text, timeline_core::edl::write(&f.doc_timeline(), "cut").unwrap());
        assert_eq!((f.state.undo_depth(), f.dirty()), (depth, dirty), "the autosave text is not an edit");
        assert_eq!(f.state.timeline, live, "the live timeline is not touched");
        assert_eq!((f.state.timeline.through_marks, f.state.timeline.source_mon.clone()), (false, None));
        let (_, src) = synth_fixture();
        let g = Face::new(EditorState::open(&text, 25).unwrap(), src, (320, 160), PixelOrder::Rgba, false);
        assert!(g.through_marks && g.notes.error.is_none(), "{:?}", g.notes.error);
        assert_eq!(g.state.source_line().as_deref(), Some("source B 00:00:00:01  in --  out --"));
        assert_eq!((g.state.undo_depth(), g.dirty()), (0, false), "opened: clean");
    }

    /// The flag off and nothing loaded: the autosave text is the live timeline's bytes (the existing autosave tests' text).
    #[test]
    fn striaviewstateautosave_plain_text_is_the_live_bytes() {
        let f = split();
        let text = f.doc_text(std::path::Path::new("cut.edl")).unwrap();
        assert_eq!(text, timeline_core::edl::write(&f.state.timeline, "cut").unwrap());
    }
}
// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): a relinked reel's file on the document (named tail block) ----
// `relink` keeps the reel's new file on the document through timeline_core's `EditorState::keep_media_path` (no undo step;
// the face reads dirty; `save` writes `* UNA MEDIAPATH` through nle.rs `seq_doc_rel`), and a face opened on that document
// watches the reel at that file: `with_reel_paths` adds each nle.rs `media_doc_paths` reel its caller did not name (a
// `--src` wins). No lock: face-thread fields.

impl Face {
    /// STRIAWATCHRELINKSAVE: `paths` with each document file (resolved against the document's folder) whose reel it lacks.
    fn doc_reel_paths(&self, mut paths: Vec<(String, std::path::PathBuf)>) -> Vec<(String, std::path::PathBuf)> {
        let Some(doc) = self.doc_path.as_deref() else { return paths };
        for (reel, p) in crate::nle::media_doc_paths(&self.state.timeline, doc) {
            if !paths.iter().any(|(r, _)| *r == reel) {
                paths.push((reel, p.into()));
            }
        }
        paths
    }
}

// ---- STRIASNAPSHOTEDL (LEDGER SR9918): the kept versions ride the document (named tail block) ----
// `save` writes each kept version after the document through timeline_core's `edl::write_kept` (each through the same
// `Sources::seq_rated` and `nle::seq_doc_rel` as the main timeline); `with_doc` reads them back (`edl::parse_kept`) and
// installs them through `EditorState::keep_snapshots` (the parent's keep rule, re-keyed by reel). An unreadable document
// adds nothing (its open road reports it); a refusal reads `snapshots: <path>: <why>` on the message row unless an autosave
// offer holds it, and the document still opens with the versions kept before the refusal. A keep or drop still does not
// dirty the document (SR9239), so a version kept after the last save is lost when the face quits unsaved.

/// STRIASNAPSHOTEDL: the message-row prefix of a refused read of the document's kept versions.
const SNAPSHOT_LOAD: &str = "snapshots";

impl Face {
    /// STRIASNAPSHOTEDL: the kept versions as `save` writes them for the document at `path`.
    fn snapshot_doc(&self, path: &std::path::Path) -> Vec<(String, Timeline)> {
        self.state.snapshots_kept().iter().map(|(n, t)| (n.clone(), crate::nle::seq_doc_rel(self.sources.seq_rated(t), path))).collect()
    }
    /// STRIASNAPSHOTEDL: the document's kept versions installed on the store (see the block comment).
    fn load_snapshots(&mut self) {
        let Some(path) = self.doc_path.clone() else { return };
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        self.install_snapshots(&text, &path); // STRIASNAPSHOTEDLAUTOSAVE (SR10090): the one read-and-install rule, shared with `recover` (file tail)
    }
}
// ---- STRIAPROXYWATCHLENGTH (LEDGER SR9958): the watch says a reloaded file's length; `reel-length` adopts it (named tail block) ----
// SR9026's watch reloads a reel whose file changed on disk, but the document's `Source.duration` (every trim, handle and
// `validate` limit) stayed the old length silently. RULES:
// * SAY: on a reload (acting input, idle clock, `watch_wake`, `relink`: all `watch_sources`) where the file's own length
//   moved (`SourceIndex::duration` before and after the reopen differ, both known) and differs from the document's, the
//   reel's note part gains `, <now> ticks (the document reads <old>)`. Nothing is committed: no undo step, the document
//   clean (a reload can come from the idle clock with no user act).
// * ADOPT: the typed word `reel-length <reel>` (reached through `Face::verb`; not in VERBS, no button, no key) sets the
//   document's length to the open file's through timeline_core `EditorState::set_source_lengths`: ONE commit, history word
//   `reel-length`. The note reads `reel-length: A: <now> ticks (was <old>)`, or `reel-length: A: <n> ticks, already the
//   file's length` (nothing committed). Refused on `last_error` as `reel-length: <reel>: <why>`: the usage, no such reel,
//   no media open for the reel, a sequence reel (its length is the `seqrate` word's), and a clip past the file's end
//   naming both lengths. Facts: a sequence reel is not watched (its files are not in `reel_paths`); a reel with no media
//   before the reload (lost at open) says no length clause (no length moved).

/// STRIAPROXYWATCHLENGTH: the `reel-length` word's usage line.
const REEL_LENGTH_USAGE: &str = "reel-length: usage: reel-length <reel>";
/// STRIAPROXYWATCHLENGTH: the refusal for a reel the document does not hold.
const REEL_LENGTH_NO_REEL: &str = "no such reel";
/// STRIAPROXYWATCHLENGTH: the refusal for a reel with no media open (a title, or a file that never opened).
const REEL_LENGTH_NO_MEDIA: &str = "no media open for the reel";
/// STRIAPROXYWATCHLENGTH: the refusal for a sequence reel.
const REEL_LENGTH_SEQ: &str = "a sequence reel: its length is the seqrate word's";
/// STRIAPROXYWATCHLENGTH: the tail of the refusal when a clip runs past the file's end.
const REEL_LENGTH_PAST: &str = "a clip runs past the file's end";
/// STRIAPROXYWATCHLENGTH: the note when the document already reads the file's length.
const REEL_LENGTH_SAME: &str = "already the file's length";
/// STRIAPROXYWATCHLENGTH: the watch clause's words before the document's length.
const WATCH_LENGTH_DOC: &str = "the document reads";

impl Face {
    /// STRIAPROXYWATCHLENGTH: each reloaded reel (reel, ticks before, ticks after) whose file's length moved and differs
    /// from the document's gains the length clause on its `<reel>: reloaded ` part. Reads only; commits nothing.
    fn watch_length(&self, lengths: Vec<(String, Option<i64>, Option<i64>)>, parts: &mut [String]) {
        for (reel, was, now) in lengths {
            let (Some(was), Some(now)) = (was, now) else { continue };
            if was == now {
                continue;
            }
            let Some(old) = self.state.timeline.source_by_reel(&reel).map(|s| s.duration) else { continue };
            if old == now {
                continue;
            }
            let head = format!("{reel}: reloaded ");
            if let Some(p) = parts.iter_mut().find(|p| p.starts_with(&head)) {
                p.push_str(&format!(", {now} ticks ({WATCH_LENGTH_DOC} {old})"));
            }
        }
    }
    /// STRIAPROXYWATCHLENGTH: the `reel-length <reel>` word; `None` for any other word.
    fn reel_length_verb(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("reel-length")?;
        if !rest.is_empty() && !rest.starts_with(' ') {
            return None;
        }
        let mut it = rest.split_ascii_whitespace();
        let (Some(reel), None) = (it.next(), it.next()) else {
            self.notes.error = Some(REEL_LENGTH_USAGE.into());
            return Some(true);
        };
        let reel = reel.to_string();
        match self.reel_length(&reel) {
            Ok(n) => {
                self.notes.error = None;
                self.notes.set(Some(format!("reel-length: {reel}: {n}")));
            }
            Err(e) => self.notes.error = Some(format!("reel-length: {reel}: {e}")),
        }
        Some(true)
    }
    /// STRIAPROXYWATCHLENGTH: the document's length of `reel` set to its open file's in ONE commit; the note's words, or
    /// the refusal's.
    fn reel_length(&mut self, reel: &str) -> Result<String, String> {
        let s = self.state.timeline.source_by_reel(reel).ok_or(REEL_LENGTH_NO_REEL)?;
        let (src, old) = (s.id, s.duration);
        if self.sources.seq_added(src).is_some() {
            return Err(REEL_LENGTH_SEQ.into());
        }
        let now = timeline_core::SourceIndex::duration(&*self.sources, src).ok_or(REEL_LENGTH_NO_MEDIA)?;
        if now == old {
            return Ok(format!("{now} ticks, {REEL_LENGTH_SAME}"));
        }
        let r = self.state.set_source_lengths(&[(src, now)]).map_err(|e| e.to_string())?;
        match r.first().map(|(_, r)| *r) {
            Some(Ok(_)) => Ok(format!("{now} ticks (was {old})")),
            Some(Err(EditError::OutOfSource)) => Err(format!("the file lasts {now} ticks, the document {old}; {REEL_LENGTH_PAST}")),
            Some(Err(e)) => Err(e.to_string()),
            None => Err(REEL_LENGTH_NO_REEL.into()),
        }
    }
}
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
    fn seqrelink_docrel(&self, pat: &str) -> String {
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
fn seq_count_fill(cache: &mut SeqHoleCache, sources: &Sources, tl: &Timeline, shown: Option<timeline_core::SourceId>) {
    if shown.is_none() {
        *cache = None;
        return;
    }
    let _ = seq_holes_cached(cache, sources, tl, SEQ_COUNT_ALL, true);
}

impl Face {
    /// STRIASEQHOLESCOUNTALL (SR9842): THE clip the reel line names: the hovered clip once dwelt, else the selected one.
    fn reel_line_clip(&self) -> Option<Clip> {
        self.hover_dwelt().and_then(|(t, i)| self.state.timeline.tracks.get(t)?.clips.get(i).copied()).or_else(|| self.state.selected())
    }
    /// STRIASEQHOLESCOUNTALL: the reel line's source when it is an open image sequence under hold (the reels
    /// `Sources::seq_hole_ticks` walks); `None` otherwise.
    fn seq_count_src(&self) -> Option<timeline_core::SourceId> {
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
    fn seq_owe(&mut self, moved: &[timeline_core::Source]) {
        for s in moved {
            if !self.seq_owed.contains(&s.id) {
                self.seq_owed.push(s.id);
            }
        }
    }
    /// STRIASEQUNDOEXPORT (SR9936): reopen every owed untitled reel at the model's pattern through `Sources::seq_reopen`
    /// once no other clone of the sources lives; nothing while an export runs or a clone is held (still owed). Refusals
    /// joined `; ` after `<SEQ_FOLLOW_TAG>: ` and appended to `last_error` after `; ` (alone when none stands).
    fn seq_follow_owed(&mut self) {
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
    fn export_again_snapshot_verb(&mut self, v: &str) -> Option<bool> {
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
    fn stale_reels(&self, sgen: u64, used: Option<&[timeline_core::SourceId]>) -> Vec<String> {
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
fn opts_not_kept(o: &(H264Opts, u8)) -> &'static str {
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
fn knob_word(o: &(H264Opts, u8)) -> Option<&'static str> {
    if *o == (H264Opts::default(), 1) {
        return None;
    }
    crate::nle_export::PRESETS.iter().find(|p| (p.opts(), p.scale) == *o).map(|p| p.name)
}

/// STRIAEXPORTPRESETOPTS (SR9917): the settings a kept knob word names through THE one lookup; the defaults for none.
fn knob_opts(w: Option<&str>) -> (H264Opts, u8) {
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
    fn striaaacratecapface_span(&self, range: &Option<std::ops::Range<i64>>) -> std::ops::Range<i64> {
        range.clone().unwrap_or(0..self.state.timeline.end_playing())
    }
    /// Every export road's check before any dir, thread or queue entry ([`Face::start_export`], the queued branch of
    /// [`Face::export_or_queue`]): an `aac:<k>` above the cap of the mix the render would give the span
    /// ([`crate::nle::mix_format`], render's own format walk) is refused by the sink's own error
    /// ([`crate::nle_export::striaaacratecap_check`], `aac: aac:<k> is above the AAC-LC cap of <c> kb/s for <n> channel(s)
    /// at <rate> Hz (6144 bits a channel a frame)`). Any other audio word, a span with no audio (no mix format: the job
    /// runs as before), or a walk error (the job names the render error as before): `Ok`.
    fn striaaacratecapface_check(&self, range: &Option<std::ops::Range<i64>>, audio: AudioOut) -> Result<(), String> {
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
fn aac_rate_words(tl: &Timeline) -> Vec<String> {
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
    fn gap_sync_error(&self, v: &str, e: &EditError, mk: &Result<usize, (timeline_core::Marker, timeline_core::Marker, i64)>) -> String {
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
    fn extract_markers_word(&mut self, v: &str) -> Option<bool> {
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
    fn marks_lock_word(&mut self, v: &str) -> Option<bool> {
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
    fn marks_decor_word(&mut self, v: &str) -> Option<bool> {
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
    fn duration_before(&self) -> (Vec<(usize, usize)>, Vec<i64>, Option<String>) {
        (self.state.set.clone(), self.state.selection_lens(), self.notes.note.clone())
    }
    /// STRIACLIPDURNOTEALL: after a taken word that changed the selection's lengths (set unchanged, no refusal, no note of
    /// its own) the note is the length line. SR10228: a bare undo / redo (and `undo-all` / `redo-all`) always leaves its
    /// own depths note (SR9311), and the row says undo / redo that restore a length leave the length note too: the length
    /// line is joined after the depths (`undo: 0 back, 1 forward; duration: 10 (00:00:00:10)`), so both are said once.
    fn duration_after(&mut self, v: &str, taken: bool, before: (Vec<(usize, usize)>, Vec<i64>, Option<String>)) {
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
    fn select_here_kind_alone_word(&mut self, v: &str) -> Option<bool> {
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
    fn track_gain_note(&mut self, line: Option<String>) {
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
    fn end_paint(&mut self, tl: &Timeline, l: &Layout) {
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
fn bg_skip(job: BgJob, gone: &std::sync::Mutex<std::collections::BTreeSet<(timeline_core::SourceId, i64)>>) -> Result<BgJob, BgDone> {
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
    fn bg_dropped(&mut self, k: (timeline_core::SourceId, i64)) {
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

// ---- STRIAUNDOSTATUSJUMP (LEDGER SR9934): the jump's landing line carries both depths (named tail block) ----
// NLE-UNDO-STATUS-JUMP. `undo <n>` / `redo <n>` run timeline_core's ONE jump rule (`EditorState::undo_jump_word`, its line
// and the kernel Player's line unchanged); when the jump moved the stacks, the face's landing line gains SR9311's depth
// words: `undo 2: back to before "delete" (1 back, 2 forward)`. A refusal moves nothing and reads as before. The depth
// words live in ONE fn, `depths_text`, which SR9311's bare `undo` / `redo` note also reads.

impl Face {
    /// STRIAUNDOSTATUSJUMP: `<u> back, <r> forward`, the two stacks' depths now.
    fn depths_text(&self) -> String {
        timeline_core::face::notes::depths_text(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }

    /// STRIAUNDOSTATUSJUMP: the jump's line from the one core rule, with the depths when it moved; `None` for any other
    /// word.
    fn undo_jump_status(&mut self, v: &str) -> Option<String> {
        let was = (self.state.undo_depth(), self.state.redo_depth());
        let line = self.state.undo_jump_word(v)?;
        if (self.state.undo_depth(), self.state.redo_depth()) == was {
            return Some(line);
        }
        Some(format!("{line} ({})", self.depths_text()))
    }
}
// ---- STRIATCENTRYFADE (LEDGER SR9904): fade lengths through the typed timecode reader (named tail block) ----
// `fade-in` / `fade-out` / `fade-both <tc>` ride SR9097's `Face::tc_amount_verb` (called first by SR838's `clip_audio_verb`,
// which the dispatch reaches before `tc_amount_verb`'s own place): the length reads through `timeline_core::edl::tc_entry`
// (unsigned, so `+` / `-` is refused by its own shape text; the owed text said `tc_delta`, but a length has no direction),
// the integer word then goes through the one dispatch (ONE commit) and a fault is named on `last_error`. An integer or a
// text with no `:` / `;` keeps the old road byte for byte. The core road (editor.rs `ticks_of`) reads the same `tc_entry`.
// FOLD NOTE: SR9902 (STRIATCENTRYNUDGE) adds a `nudge` arm to `tc_amount_verb`'s match: the union keeps both new arm lines.

/// STRIATCENTRYFADE (SR9904): the typed reader for `word`'s amount: `tc_entry` (unsigned) for a fade length, else `tc_delta`.
fn amount_reader(word: &str) -> fn(&str, &Timeline) -> Result<i64, String> {
    if word.starts_with("fade-") { timeline_core::edl::tc_entry } else { timeline_core::edl::tc_delta }
}

#[cfg(test)]
mod striatcentryfade_tests {
    use super::*;

    /// A fade length reads unsigned through `tc_entry`; the other amount words keep `tc_delta`'s sign.
    #[test]
    fn striatcentryfade_amount_reader_picks_the_unsigned_reader() {
        let tl = Timeline::new(25);
        assert_eq!(amount_reader("fade-in")("00:00:01:00", &tl), Ok(25));
        assert!(amount_reader("fade-both")("-00:00:00:05", &tl).is_err(), "a length takes no sign");
        assert!(amount_reader("fade-out")("+00:00:00:05", &tl).is_err());
        assert_eq!(amount_reader("slip")("-00:00:00:05", &tl), Ok(-5));
        assert_eq!(amount_reader("rtrim in")("+00:00:00:05", &tl), Ok(5));
    }
}
// ---- STRIAMARKSELNOTETC (LEDGER SR9817): the face's private tc copies call THE tc rule (named tail block) ----
// NLE-MARK-SELECTION-NOTE-TC. Every private fn here whose body was the `timeline_core::editor::jump_tc` rule (timecode on
// an integer fps, else the bare tick) is a one-line delegate of it: `span_tc`, `center_tc`, `selection_tc`,
// `clip_info_time`, `track_info_time`, `transition_info_tc`, `playhead_info_time`, `view_info_time`, `clipboard_len`.
// Left alone (a different rule): `info_time` (`<t> ticks`), `tick_words` (`(tick <t>)`), `clip_info_len` / `gaps_len` /
// `sources_len_words` (`tick(s)`), `mark_text` (`unset`, takes fps), `gaps_at` (takes fps), `doc_info_tc` (fps else 25).
// ---- STRIATCENTRYMARKER (LEDGER SR9915): marker-move reads a typed position or a signed amount (named tail block) ----
// NLE-TC-ENTRY-MARKER. `marker-move <tc>` (any argument holding `:` or `;`; `tc_amount_verb`'s one arm) reads through
// `goto_target`, THE position-or-relative fn over `edl::tc_entry` / `edl::tc_delta`: `marker-move 00:00:01:00` absolute
// (the drop-frame label on a 29.97 / 59.94 base), `marker-move +00:00:00:08` / `-00:00:00:05` from the marker at the
// playhead. The tick re-enters `Face::verb` as `marker-move <tick>` (`marker_step_verb` -> `EditorState::step_marker`,
// ONE commit, its note and refusals). A bad timecode is refused by the reader's own text; a relative move below 0 by
// `MARKER_TC_BEFORE`. An integer or a text with no `:` / `;` keeps the old road.

/// STRIATCENTRYMARKER (SR9915): the refusal tail of a relative `marker-move` that lands below tick 0.
const MARKER_TC_BEFORE: &str = "lands before the start";

impl Face {
    /// STRIATCENTRYMARKER (SR9915): `marker-move <x>` with a timecode `x`: the tick through [`goto_target`], then
    /// `marker-move <tick>` through [`Face::verb`]; a refusal is `last_error`. Always taken.
    fn marker_tc_verb(&mut self, x: &str) -> bool {
        match goto_target(x, self.state.playhead, &self.state.timeline) {
            Ok(t) if t >= 0 => self.verb(&format!("marker-move {t}")),
            Ok(_) => {
                self.notes.error = Some(format!("marker-move: {x} {MARKER_TC_BEFORE}{}", usage_tail("marker-move")));
                true
            }
            Err(m) => {
                self.notes.error = Some(format!("marker-move: {m}{}", usage_tail("marker-move")));
                true
            }
        }
    }
}
// ---- STRIATRANSSTEPNOTEFOLD (LEDGER SR9901): one transition length phrase (named tail block) ----
// SR991's length note (`Face::transition_note`) and SR9291's step note (`Face::transition_seek_line`) both word a
// transition's length; this fn is the one phrase they share: `HH:MM:SS:FF (<n> ticks)` (`edl::timecode` at the
// timeline's integer fps), `<n> ticks` off a 1/fps time base. Every existing text is byte-identical.


#[cfg(test)]
mod striatransstepnotefold_tests {
    use super::*;

    /// At 25 fps 5 ticks read `00:00:00:05 (5 ticks)`; off a 1/fps time base (1001/30000) they read `5 ticks`.
    #[test]
    fn striatransstepnotefold_phrase_both_forms() {
        let mut tl = Timeline::new(25);
        assert_eq!(transition_len_phrase(&tl, 5), "00:00:00:05 (5 ticks)");
        tl.tb = timeline_core::Timebase { num: 1001, den: 30000 };
        assert_eq!(tl.fps(), None);
        assert_eq!(transition_len_phrase(&tl, 5), "5 ticks");
    }
}
// ---- STRIACLIPFINDMARKER (LEDGER SR9805): find-clip @<text> usage and refusals (named tail block) ----
// NLE-CLIP-FIND-MARKER. `find-clip @<marker text>` rides the parent's road: timeline_core's `Timeline::find_reel` reads an
// `@`-led text as the clips at every marker whose name holds the rest, so `EditorState::find`, the note
// (`find-clip: 2 clips of @intro`) and find-next / find-prev are the parent's. This block holds the ONE usage text (the bare
// word and a bare `@`) and the `@` form's refusals, each a true text: no marker at all, no name holding the text, no clip
// at the markers that hold it. A refusal leaves the selection and the playhead; nothing is committed.


impl Face {
}

// ---- STRIAPLAYMARKSLOOPRULER (LEDGER SR9874): the looped span on the ruler (named tail block) ----
// While `loop-marks` repeats (SR9328's `Around.loop_from` set), the ruler carries a LOOP_BAND_H px band in view's GUIDE (the
// mark columns' and the export band's token) over the looped span, at rows `tracks_y - 5 .. tracks_y - 3`: above the short
// ticks and SR694's export band, below the labels and the marker triangles. It rides the face's ONE ruler overlay chain
// (`Face::paint`, after the cached band), inside `paint_marks` so the mark columns stay on top. The span is ONE rule,
// `marks_loop_span`, which SR9349's `marks_loop_line` reads too. The band always covers the columns `x_of(from)` through
// `x_of(to)` inclusive, so a span narrower than one pixel paints the one column its two ends share; a span partly off the
// canvas is clipped by `Canvas::rect`, one wholly off paints nothing. Not looping paints nothing: every golden is unchanged.
// View only: no undo step, the document not dirtied. The kernel Player has no loop-marks (NLE-PLAY-MARKS-LOOP-KERNEL).

/// STRIAPLAYMARKSLOOPRULER: the loop band's height (px) on the ruler.
pub const LOOP_BAND_H: u32 = 2;

impl Face {
    /// STRIAPLAYMARKSLOOPRULER: `(from, to)` of the looped span while `loop-marks` repeats (to never past the programme
    /// end); `None` otherwise.
    pub fn marks_loop_span(&self) -> Option<(i64, i64)> {
        let a = self.around?;
        let from = a.loop_from?;
        Some((from, a.stop_at.min(self.state.timeline.end())))
    }
}

/// STRIAPLAYMARKSLOOPRULER: the loop band over a painted canvas: rows `tracks_y - EXPORT_BAND_H - LOOP_BAND_H - 1 ..
/// tracks_y - EXPORT_BAND_H - 1`, columns `x_of(from) ..= x_of(to)` (clipped to the canvas), in view's `GUIDE`. `None`
/// paints nothing.
pub fn paint_loop_band(px: Vec<u8>, l: Layout, order: PixelOrder, span: Option<(i64, i64)>) -> Vec<u8> {
    let Some((from, to)) = span else { return px };
    let mut c = Canvas { w: l.w, h: l.h, order: vo(order), px };
    let y1 = l.tracks_y as i64 - EXPORT_BAND_H as i64 - 1;
    c.rect(l.x_of(from), y1 - LOOP_BAND_H as i64, l.x_of(to) + 1, y1, view::GUIDE);
    c.px
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the meters follow a track-list word through its track map (named tail block) ----
// NLE-TRACK-DUP-METERS: the meters (`MixMeters`), their holds and latches (`MeterHold`) are keyed by track index and reset
// only at a seek / restart, so `track-dup` (or `track+` / `track-` / `track-up` / `track-down`, or a plain `undo` / `redo` of
// one) while playing left a reading on its old index: painted in another track's row, its own track restarted from silence.
// `Face::verb` takes `(commits(), undo_depth())` before the word; after it, timeline_core's `EditorState::track_step` names
// the ONE step's SR955 `TrackMap` and its direction (no field: read from the undo / redo maps), and both remap through
// it. A word that made no step or a plain edit moves nothing. STRIATRACKDUPMETERSDRAG (SR10181): the steps are read by
// `EditorState::track_steps` and composed by applying each step's existing `fwd` / `inv` in step order, so a multi-step
// word (`undo <n>` / `redo <n>` through `undo_jump_verb`; `undo-all`, `redo-all`, `undo-saved`, `redo-saved` through this
// hook) moves them too; the header drag's release (`release_track_header`, a click road) calls this fn as well. Steps
// that are not all one direction (a mix of undo and commit) or several commits at UNDO_MAX read `None`: the meters stay
// as before (NLE-TRACK-DUP-METERS-MAX owed).
impl Face {
    /// STRIATRACKDUPMETERS: the meters, holds and latches through the track maps of the steps since `mark`.
    fn meters_follow(&mut self, mark: (usize, usize)) {
        let Some((s, fwd)) = self.state.track_steps(mark.0, mark.1) else {
            return;
        };
        let maps: Vec<timeline_core::editor::TrackMap> = s.iter().flatten().copied().collect();
        if maps.is_empty() {
            return;
        }
        let f = |t: usize| maps.iter().try_fold(t, |t, m| if fwd { m.fwd(t) } else { m.inv(t) });
        self.meters.retrack(&f);
        self.meter_hold.retrack(&f);
    }
}
#[cfg(test)]
mod striatrackdupmeters_tests {
    use super::*;
    /// The meter keys of the face, in order.
    fn keys(face: &Face) -> Vec<Option<usize>> {
        face.meters().levels().iter().map(|l| l.track).collect()
    }
    /// synth_fixture (V1 = 0, A1 = 1), V1's first clip selected, playing one tick: A1's meter is key 1. `track-dup` puts
    /// the copy V1' at 1 (`TrackMap::Insert(1)`: fwd(1) = 2, hand-worked), so A1's meter is key 2 with the SAME reading
    /// and the hold moved with it (no key 1 left to paint in V1''s row); `undo` brings it back to key 1 (inv(2) = 1).
    #[test]
    fn striatrackdupmeters_meters_follow_dup_and_undo() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let _ = face.state.select(0, 0);
        face.verb("play");
        assert!(face.tick());
        face.meter_hold_tick();
        assert_eq!(keys(&face), vec![Some(1), None]);
        let a1 = face.meters().levels()[0];
        assert!(face.verb("track-dup"));
        assert!(face.notes.error.is_none(), "{:?}", face.notes.error);
        assert_eq!(face.state.timeline.tracks.len(), 3);
        assert_eq!(keys(&face), vec![Some(2), None], "A1's meter follows A1 to index 2");
        let moved = face.meters().levels()[0];
        assert_eq!((moved.peak_db, moved.rms_db), (a1.peak_db, a1.rms_db), "the same meter, not one from silence");
        assert!(face.meter_hold.held().iter().all(|h| h.0 != Some(1)), "no hold left on V1''s row");
        assert!(face.meter_hold.held().iter().any(|h| h.0 == Some(2)), "A1's hold moved with it");
        assert!(face.verb("undo"));
        assert_eq!(face.state.timeline.tracks.len(), 2);
        assert_eq!(keys(&face), vec![Some(1), None], "undo takes A1's meter back to index 1");
        assert!(face.meter_hold.held().iter().all(|h| h.0 != Some(2)), "no hold past the last track");
        println!("striatrackdupmeters: A1's meter 1 -> 2 at track-dup, 2 -> 1 at undo, reading and hold kept");
    }
    /// A plain edit (`split`) while playing moves no meter key.
    #[test]
    fn striatrackdupmeters_plain_edit_moves_nothing() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        face.verb("play");
        assert!(face.tick());
        let before = keys(&face);
        let _ = face.state.select(0, 1);
        face.state.seek(15);
        face.verb("split");
        assert_eq!(keys(&face), before);
    }
    // ---- STRIATRACKDUPMETERSDRAG (LEDGER SR10181): the header drag and the undo jump move the meters too (tests) ----
    /// The (peak, rms) reading on key `k`, if a meter stands there.
    fn reading(face: &Face, k: usize) -> Option<(f64, f64)> {
        face.meters().levels().iter().find(|l| l.track == Some(k)).map(|l| (l.peak_db, l.rms_db))
    }
    /// The held value on key `k`, if a hold stands there.
    fn hold(face: &Face, k: usize) -> Option<f64> {
        face.meter_hold.held().iter().find(|h| h.0 == Some(k)).map(|h| h.1)
    }
    /// synth_fixture, `headers`, `track+ audio` (A2 empty at 2), A1's first clip selected, playing one tick: A1's meter on
    /// key 1. A1's header pressed and released on A2's: `move_track_to(1, 2)` tags Move(1, 2, 0b110), move_slot takes 1 to
    /// 2 (hand-worked), so A1's reading and hold are on key 2 after the release; a plain `undo` takes them back to key 1.
    /// Written, not run.
    #[test]
    fn striatrackdupmetersdrag_header_drag_moves_meters() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let input = |w: &str| SMessage::Input { target: SURFACE.into(), text: w.into() };
        let button = |down: bool, x: f64, y: f64| SMessage::BrowserButton { down, x, y, mods: 0, surface: 0 };
        assert!(face.on(&input("headers")));
        assert!(face.on(&input("track+ audio")));
        face.state.select(1, 0).unwrap();
        face.verb("play");
        assert!(face.tick());
        face.meter_hold_tick();
        let a1 = reading(&face, 1).expect("A1 metered on key 1");
        let h1 = hold(&face, 1).expect("A1 held on key 1");
        let l = face.layout();
        let mid = |row: usize| l.row_y(row) as f64 + 1.0;
        face.on(&button(true, 5.0, mid(1)));
        assert!(face.on(&button(false, 5.0, mid(2))));
        assert_eq!(face.notes.error.take().as_deref(), Some("track drag: A1 below A2"));
        assert_eq!(reading(&face, 2), Some(a1), "A1's meter follows A1 to index 2");
        assert_eq!(hold(&face, 2), Some(h1), "A1's hold moved with it");
        assert!(face.verb("undo"));
        assert_eq!(reading(&face, 1), Some(a1), "undo takes A1's meter back to index 1");
        assert_eq!(hold(&face, 1), Some(h1));
        println!("striatrackdupmetersdrag: header drag A1 -> A2's slot moves A1's meter 1 -> 2, undo 2 -> 1");
    }
    /// synth_fixture, V1's first clip selected, playing one tick (A1 on key 1). `track-dup` (Insert(1)) moves it to 2;
    /// `track+ audio` (Insert(3)) leaves it at 2. `undo 2`: inv(3) keeps 2, then inv(1) takes it to 1 (hand-worked), and
    /// no meter is left past A1; `redo 2`: fwd(1) = 2, fwd(3) keeps 2. Written, not run.
    #[test]
    fn striatrackdupmetersdrag_undo_jump_composes() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let _ = face.state.select(0, 0);
        face.verb("play");
        assert!(face.tick());
        let a1 = reading(&face, 1).expect("A1 metered on key 1");
        assert!(face.verb("track-dup"));
        assert!(face.verb("track+ audio"));
        assert_eq!(face.state.timeline.tracks.len(), 4);
        assert_eq!(reading(&face, 2), Some(a1));
        assert!(face.verb("undo 2"));
        assert_eq!(face.state.timeline.tracks.len(), 2);
        assert_eq!(reading(&face, 1), Some(a1), "the jump takes A1's meter back to index 1");
        assert!(keys(&face).iter().all(|k| k.is_none_or(|k| k < 2)), "no meter past the last track");
        assert!(face.verb("redo 2"));
        assert_eq!(reading(&face, 2), Some(a1), "the jump forward takes it to index 2 again");
        println!("striatrackdupmetersdrag: undo 2 composes inv(3), inv(1): A1's meter 2 -> 1; redo 2: 1 -> 2");
    }
}
// ---- STRIASNAPSHOTEDLAUTOSAVE (LEDGER SR10090): the autosave carries the kept versions; recover installs them (named tail block) ----
// The autosave text (`doc_text`) is `edl::write_kept` over the timeline as saved and the store's versions as `save` writes
// them (STRIASEQAUTOSAVE SR10161: `snapshot_doc`, `seq_rated` / `seq_doc_rel` per version; no longer raw). `recover` (and
// `recover 1`), after its one commit succeeded, reads the same file's `* UNA SNAPSHOT` lines through the one installer the
// open uses: `edl::parse_kept`, then `EditorState::keep_snapshots` (the parent's keep rule, re-keyed by reel, no commit).
// The store is MERGED: a same name is replaced by the autosave's, every other version stays, so a version dropped in the
// lost session comes back when the document still holds it. A refused recover (lock, parse, "matches the timeline")
// installs nothing. A keep or drop alone writes no autosave (the counts are commits): owed NLE-SNAPSHOT-EDL-AUTOSAVE-KEEP.

impl Face {
    /// STRIASNAPSHOTEDLAUTOSAVE: the kept versions in `text` (read from `path`) installed on the store; a refusal reads
    /// `snapshots: <path>: <why>` on the message row unless an error already stands there (the versions before it kept).
    fn install_snapshots(&mut self, text: &str, path: &std::path::Path) {
        let fps = self.state.timeline.fps().unwrap_or(25);
        let r = timeline_core::edl::parse_kept(text, fps).map_err(|e| e.to_string()).and_then(|kept| self.state.keep_snapshots(kept).map_err(|e| e.to_string()));
        if let Err(e) = r {
            if self.notes.error.is_none() {
                self.notes.error = Some(format!("{SNAPSHOT_LOAD}: {}: {e}", path.display()));
            }
        }
    }
}

// ---- STRIABINLOSTRANGEMOVE (LEDGER SR10110): a move on a lost sequence row asks no repaint (named tail block) ----
// No fn of its own: SR9025's `Face::bin_move` narrows its `changed` by `Face::bin_bar` (SR10150), the one bar rule SR10030's
// `bin_range_paint` asks, so a range move on a lost row (whose bar never paints) stores its x and returns false.

// ---- STRIAPROXYSAVEFRAME (LEDGER SR10142): a saved frame reads the original, never the proxy (named tail block) ----
// SR882's rule: only the preview decodes a source's attached proxy (`RenderSink::proxy`), so an export reads the original.
// A saved frame (`frame`, `nle frame`: SR830's "export frame") is an export: `save_frame` asks `preview_as` with the proxy
// off, while `preview` and the paint's `preview_in` ask with it on. ONE projection (`preview_as`), ONE render-a-tick body
// (`frame_in`, the `OneFrame` sink carrying the flag): the bytes without a proxy attached are the same either way.

/// STRIAPROXYSAVEFRAME (SR10142): the frame tick `t` shows over the timeline's video projection (the playing view, its one
/// copy), an attached proxy decoding when `proxy` (the preview) and never otherwise (a saved frame).
pub fn preview_as(tl: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<Option<Still>, RenderError> {
    let video = video_of(&tl.playing()); // STRIAPERFMORE (SR974): the one video projection the still depends on (file tail); STRIACLIPOFFMORE (SR9219): the preview's one copy is the playing view (timeline_core `Timeline::playing`)
    frame_in(&video, sources, t, proxy) // STRIACLIPONKERNEL (SR9264): the one render-a-tick body
}

/// STRIAPROXYSAVEFRAME (SR10142): the render-a-tick body (moved from `preview_in`): `video` holds only video tracks; `None`
/// when it has no track or nothing sizes a frame there. `proxy` is the sink's answer to `RenderSink::proxy`.
fn frame_in(video: &Timeline, sources: &Sources, t: i64, proxy: bool) -> Result<Option<Still>, RenderError> {
    if video.tracks.is_empty() {
        return Ok(None);
    }
    let mut sink = OneFrame(None, proxy);
    match render(video, t..t + 1, sources, &mut sink) {
        Ok(_) => Ok(sink.0),
        Err(RenderError::NoSize) => Ok(None),
        Err(e) => Err(e),
    }
}

// ---- STRIABINRANGEMINMOVE (LEDGER SR10150): a range move repaints only when its bar changes (named tail block) ----
// SR9025's range-min rule and SR10019's lost rule, lifted from SR10030's `bin_range_paint` guard into ONE fn, `Face::bin_bar`,
// which the painter and `Face::bin_move` both ask: a move under `view::BIN_RANGE_MIN` (or on a lost row) paints no bar, so it
// returns false. A bar move past the strip ends returns false too: `bin_bar` clamps to `view::bin_strip` (NLE-BIN-RANGE-CLAMP-MOVE BUILT by SR10174).

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.

// ---- STRIASEQAUTOSAVE (LEDGER SR10161): the autosave is save's text, sequence reels and versions included (named tail block) ----
// No fn of its own. `doc_text` writes what `save` writes: the timeline as saved (`doc_timeline`) through nle.rs
// `Sources::seq_rated` (each open sequence reel's rate, pattern and frame size) and `seq_doc_rel` (a pattern or media path
// under the document's folder written relative to it), the kept versions through `snapshot_doc`; `save` writes
// `doc_text`'s bytes, so the two cannot disagree. The path handed to `seq_doc_rel` is the DOCUMENT's (`doc_path`), and the
// autosave sits beside it (`autosave_path`: same folder), so a relative pattern names the same files when `recover` reads
// it back: the model keeps the text, as an open does, and every later reader (the next open's `seq_doc_resolve`,
// `seq_reopen` on undo / redo, `media_doc_paths`) joins it onto that same folder. Before, a reel imported in the lost
// session (`seq`) recovered with no pattern and the next save dropped it. `autosave.written` still holds the live
// timeline (pending / tick compare unchanged). NLE-SEQ-AUTOSAVE-OPEN BUILT by SR10177 (`recover` runs SR9196's
// `seq_follow`, which opens a recovered sequence reel the face's Sources lack: file tail).
// ---- STRIAELIDEFOLD (LEDGER SR10169): the entry hint elides through the core's one rule (named tail block) ----
// NLE-CLIP-NAME-ELIDE-FOLD: `elide_hint` is a one-line call into `view::elide` over the shaper's width and
// `ENTRY_ELLIPSIS` reads `view::ELLIPSIS`; the hint and the `words` note paint the same strings as before.

#[cfg(test)]
mod striaelidefold_tests {
    use super::*;

    /// Hand-worked with one px per char, s = "in [<timecode|frames>]" (22 chars): at 22 it fits whole; at 10 the head
    /// "in [<time" + U+2026 is 10 wide; at 4 the head "in " trims to "in" + U+2026 (3 wide). Written, not run.
    #[test]
    fn striaelidefold_hint_rides_core() {
        assert_eq!(ENTRY_ELLIPSIS, '\u{2026}');
        let s = "in [<timecode|frames>]";
        let f = |x: &str| x.chars().count() as f32;
        assert_eq!(view::elide(s, 22.0, f), s);
        assert_eq!(view::elide(s, 10.0, f), "in [<time\u{2026}");
        assert_eq!(view::elide(s, 4.0, f), "in\u{2026}");
        let st = TextStyle::new(&["sans"], 11.0);
        for w in [f32::MAX, st.width(s) / 2.0] {
            assert_eq!(elide_hint(&st, s, w), view::elide(s, w, |t| st.width(t)), "{w}");
        }
    }
}
// ---- STRIATHUMBSTRIPWANT (LEDGER SR10173): every face's fill marks the keys its paint wants (named tail block) ----
// SR9044's `want` marking was lost at SR9019's fold: `fill`'s `have` closure only read the map, and SR9935's `end_paint`
// marks a served face only, so an unserved face's `wanted` stayed empty and `insert` evicted oldest-first, visible or not.
// `fill`'s one loop now lends `wanted` to `view::thumb_want`'s `have` closure (a RefCell: the closure is `&dyn Fn`), the
// shape of 0644ff7c6 (STRIAREPAIRFACE ruling 11, the seat line): every head / tile key the paint asks about is marked, then
// the same keyed test. `end_paint` is unchanged: a served face marks through both, the same visible set.

#[cfg(test)]
mod striathumbstripwant_tests {
    use super::*;
    use timeline_core::SourceId;

    /// Hand-worked (written, not run): Layout 320x160, one video track (zoom 8, t0 0): clip A (src a, 0..10 at 0) body x
    /// 1..79, clip B (src b, 0..10 at 10) body x 81..159; no media, so each head caches None with no decode.
    #[test]
    fn striathumbstripwant_unserved_paint_spares_a_wanted_head() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("a", 10);
        let b = tl.add_source("b", 10);
        let v = tl.add_track(Kind::Video);
        tl.tracks[v].clips.push(Clip::new(a, 0, 10, 0));
        tl.tracks[v].clips.push(Clip::new(b, 0, 10, 10));
        let sources = Sources::new(&tl);
        let st = EditorState::new(tl.clone());
        let l = Layout::of(320, 160, &st);
        let mut t = Thumbs::default();
        t.insert((a, 0), None);
        t.fill(&tl, &sources, l);
        let both: std::collections::BTreeSet<(SourceId, i64)> = [(a, 0), (b, 0)].into_iter().collect();
        assert_eq!(t.wanted, both, "paint 1 marked both heads it asked about");
        t.map.remove(&(b, 0));
        let junk = SourceId(9);
        for i in 0..255 {
            t.insert((junk, i), None);
        }
        assert_eq!(t.map.len(), THUMB_CACHE, "A is the oldest of 256");
        t.fill(&tl, &sources, l);
        assert_eq!(t.map.len(), THUMB_CACHE);
        assert!(t.map.contains_key(&(a, 0)), "the head on screen in both paints was spared");
        assert!(t.map.contains_key(&(b, 0)));
        assert!(!t.map.contains_key(&(junk, 0)), "the oldest unwanted key went instead");
        assert_eq!(t.decodes, 0, "no media: no decode");
        println!("striathumbstripwant: map {} with A spared, (9,0) evicted", t.map.len());
    }
}

// ---- STRIASEQAUTOSAVEOPEN (LEDGER SR10177): recover opens a recovered sequence reel (named tail block) ----
// No fn of its own. `recover_from` keeps the model's reels before its one commit and then runs SR9196's `seq_follow`
// (word `recover`), the one reopen road: `Sources::seq_reopen` -> `add_doc_sequence` -> `add_sequence`, the opener the
// `seq` word uses, the pattern read against the document's folder (SR10161's base). `seq_follow`'s filter now also takes
// an untitled reel absent from `before` that names a pattern and is not open as a sequence, for every caller: an undo or
// redo that brings back such a reel (undo of `purge-unused` over a reel lost at open) tries its pattern again and names a
// refusal `undo: <reel>: <why>`. A refusal on recover reads `recover: <reel>: <why>` and the recover stands; it replaces a
// source-monitor refusal (`view_state_recovered` runs first) and a snapshot refusal yields to it (`install_snapshots`
// writes only when none stands). Busy Sources owe the follow (SR9936). A same-session recover reopens a reel already open
// at that pattern, once per recover. The lock guard (SR9836) is untouched; a refused recover follows nothing.
// Owed: NLE-SEQ-SNAPSHOT-RESTORE-OPEN (`snapshot-restore` of a version holding a sequence reel the Sources lack opens nothing).

// ---- REDREVIEW (LEDGER SR10230): a played tick over a video gap, and a picture-less reel said once (named tail block) ----
// SR10226's blind pass (`PlaySink.blind`) plays a gap tick's sound with no still. These tests hold it to one push, one
// meter feed, no still and no error, forward and reverse; a video clip whose source has no video stream is not a gap
// (schedule refuses it: no stream to seek): the tick plays with it off (`nle::picture_off`) and `Face::note_no_picture`
// says `play: <reel> has no picture` once a run.

#[cfg(test)]
mod redreview_gap_tests {
    use super::playaudio_tests::{face, pushes};
    use super::*;
    use crate::nle::SYNTH_RATE;

    const PER: usize = (SYNTH_RATE / 25) as usize;

    /// The synth fixture with V1's B@10 lifted: a video gap 10..20 over A1's B.
    fn gap_face() -> (Face, std::sync::Arc<std::sync::Mutex<Vec<super::playaudio_tests::Ev>>>) {
        let (mut f, log) = face();
        f.state.timeline.tracks[0].clips.remove(1);
        (f, log)
    }

    /// The meters a full fixture (V1 intact: the audio is the same) holds after ONE feed of `range`.
    fn meters_once(range: std::ops::Range<i64>) -> Vec<crate::nle::MeterLevel> {
        let (tl, src) = synth_fixture();
        let mut m = MixMeters::default();
        m.feed(&tl, range, &src).unwrap();
        m.levels()
    }

    /// Forward over the gap at 12: one push of one tick, the same samples a full fixture pushes there, the meters fed once,
    /// no still, no error.
    #[test]
    fn redreview_gap_tick_forward_once() {
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick());
        let ahead = pushes(&flog);
        let (mut f, log) = gap_face();
        f.state.seek(12);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error, None);
        let p = pushes(&log);
        assert_eq!(p.len(), 1, "one push for one tick");
        assert_eq!(p[0].len(), 2 * PER);
        assert_eq!(p, ahead, "the gap tick's sound is the full fixture's");
        assert_eq!(f.played().pushed, PER as u64);
        assert_eq!(f.meters().levels(), meters_once(12..13), "the meters fed once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((12, true)), "no still: the preview's gap");
        println!("redreview: gap tick forward -> 1 push of {} frames, meters once, no still", PER);
    }

    /// Reverse over the gap from 13: one push of one tick (the full fixture's 12..13 frames reversed), the meters fed once,
    /// no still, no error.
    #[test]
    fn redreview_gap_tick_reverse_once() {
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick());
        let ahead = pushes(&flog).concat();
        let (mut f, log) = gap_face();
        f.state.seek(13);
        assert!(f.on(&SMessage::BrowserText("j".into())));
        assert_eq!((f.playing, f.rate, f.played().live), (true, -1, true));
        assert!(f.tick());
        assert_eq!(f.notes.error, None);
        let p = pushes(&log);
        assert_eq!(p.len(), 1, "one push for one tick");
        assert_eq!(p[0], reversed_frames(&ahead), "the full fixture's sound, frames reversed");
        assert_eq!(f.meters().levels(), meters_once(12..13), "the meters fed once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((12, true)), "no still: the preview's gap");
        assert_eq!(f.state.playhead, 12);
        println!("redreview: gap tick reverse -> 1 push, meters once, no still");
    }

    /// V1's B@10 replaced by C, a reel with sound and no video stream: the first tick on it says `play: C has no picture`,
    /// the next tick of the run says nothing, its sound plays each tick; a new run says it again.
    #[test]
    fn redreview_pictureless_reel_said_once() {
        let (mut tl, _) = synth_fixture();
        let c = tl.add_source("C", 50);
        tl.tracks[0].clips[1] = Clip::new(c, 0, 10, 10);
        let mut src = Sources::new(&tl);
        let (a, b) = (tl.tracks[0].clips[0].src, tl.tracks[1].clips[1].src);
        src.add(a, crate::nle::synth_source(0, 50, 25)).unwrap();
        src.add(b, crate::nle::synth_source(1000, 50, 25)).unwrap();
        let frames = 50 * PER as u64;
        let mut wav = crate::nle_export::wav_header(SYNTH_RATE, 1, frames).to_vec();
        wav.extend((0..frames).flat_map(|i| ((i % 1000) as i16 * 8).to_le_bytes()));
        src.add(c, wav).unwrap();
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_audio(Box::new(super::playaudio_tests::RecordingOut(log.clone())), SYNTH_RATE);
        f.state.seek(12);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error.take().as_deref(), Some("play: C has no picture"));
        assert!(f.tick());
        assert_eq!(f.notes.error.take(), None, "said once, not every tick");
        let (mut full, flog) = face();
        full.state.seek(12);
        full.verb("play");
        assert!(full.tick() && full.tick());
        assert_eq!(pushes(&log), pushes(&flog), "A1's sound plays each tick, once");
        assert_eq!(f.play.pending.as_ref().map(|p| (p.0, p.1.is_none())), Some((13, true)), "no picture");
        f.verb("play");
        f.state.seek(15);
        f.verb("play");
        assert!(f.tick());
        assert_eq!(f.notes.error.take().as_deref(), Some("play: C has no picture"), "a new run says it again");
        f.verb("play");
        f.state.seek(18);
        assert!(f.on(&SMessage::BrowserText("j".into())));
        assert!(f.tick());
        assert_eq!((f.state.playhead, f.notes.error.take().as_deref()), (17, Some("play: C has no picture")), "reverse too");
        assert!(f.tick());
        assert_eq!(f.notes.error.take(), None, "once a run in reverse");
        println!("redreview: picture-less reel -> said once a run");
    }
}

// ---- H264ENCTWOPASSQCOMPFACE (LEDGER SR1076): the face's rate and two-pass plan words (named tail block) ----
// The face's export took only positional words, so `nle export`'s rate road and its planned pass's four knobs (SR753 / SR766 /
// SR773, gathered by SR790) had no face. The words parse through the lib's ONE parse (`pass2_cli_of`, last wins by
// `Pass2Cli::over`), land on the ONE table's options (`video_named_with`), and a two-pass export runs the lib's ONE first pass
// (`nle_export::pass1_stats`, moved from tools/nle) on the export thread. Owed: H264ENC-TWOPASS-PLAN-WORDS-WITNESS (stria-view's
// export JSON names no knob), NLE-FACE-EXPORT-COMPLETIONS, H264ENC-TWOPASS-QCOMP-KERNEL, H264ENC-TWOPASS-FACE-PROGRESS (the band
// reads 0 through pass 1), NLE-FACE-EXPORT-QP-WORDS (qp / gop / crf / scenecut / aq / hrd).

/// The export's H.264 rate and plan: `opts` the ONE table's options ([`crate::nle_export::video_named_with`]), `two_pass` the
/// planned pass asked for (its first-pass records are made on the export thread). Default = the face's constant-QP export.
#[derive(Debug, Clone)]
pub struct ExportPlan {
    /// `bitrate` and the planned pass's four (`qcomp`, `cplxblur`, `qblur_q8`, `qpstep`); every other field the Default's.
    pub opts: H264Opts,
    /// `two-pass`: the export is planned from a first pass at `opts.bitrate`.
    pub two_pass: bool,
    /// STRIAEXPORTWORDS (SR1419): `mkv` (else MP4) and `crash-safe` (the MP4 written fragmented).
    pub container: Container,
    pub fragmented: bool,
    /// STRIAEXPORTWORDS (SR1419): the choice in words (`Choice::words`) for the result line; empty: the video and audio pair.
    pub said: String,
    /// STRIAEXPORT-FIT (SR1460): `skip-space-check`: start even when the space check refuses.
    pub skip_space: bool,
}

impl Default for ExportPlan {
    fn default() -> Self {
        ExportPlan { opts: H264Opts::default(), two_pass: false, container: Container::Mp4, fragmented: false, said: String::new(), skip_space: false }
    }
}

impl ExportPlan {
    /// STRIAEXPORTWORDS (SR1419): a parsed choice's plan: its H.264 options, its in-process two-pass, its layout and its words.
    pub fn of(c: &export_core::words::Choice) -> Self {
        ExportPlan { opts: c.h264.clone(), two_pass: c.two_pass == TwoPass::InProcess, container: c.container, fragmented: c.fragmented, said: c.words(), skip_space: c.skip_space }
    }
}




/// The export thread's encoder: the ONE table ([`video_named_with`]) with the plan's options; under `two-pass` the lib's first pass
/// ([`pass1_stats`], `<dir>/pass1/` at the table's GOP) runs first and its records plan this pass. A first-pass refusal is the
/// export's (`ExportError::Io`).
fn face_video(fmt: &str, tl: &Timeline, span: std::ops::Range<i64>, sources: &Sources, dir: &std::path::Path, plan: ExportPlan, progress: &mut dyn FnMut(u64, u64) -> Result<(), ExportError>) -> Result<Box<dyn VideoEncoder>, ExportError> {
    let ExportPlan { mut opts, two_pass, .. } = plan;
    if two_pass && fmt == "h264" {
        let (num, den) = (tl.tb.num.max(1) as u32, tl.tb.den.max(1) as u32);
        let gop = opts.gop.unwrap_or((den / num).max(1));
        let mut held = None; // H264ENCTWOPASSFACEPROGRESS (SR1093): the closure's own refusal (the face's cancel), handed back unchanged
        let stats = pass1_stats(tl, span, sources, dir, opts.qp, gop, opts.bitrate.unwrap_or_default(), opts.scenecut, opts.aq, Container::Mp4, &mut |n, of| progress(n, 2 * of).map_err(|e| { let s = e.to_string(); held = Some(e); ExportError::Io(std::io::Error::other(s)) }));
        let stats = stats.map_err(|e| held.take().unwrap_or_else(|| ExportError::Io(std::io::Error::other(e))))?;
        opts.two_pass_stats = Some(stats);
    }
    Ok(video_named_with(fmt, tl.tb, opts).expect("a VIDEO_NAMES word"))
}

/// The export verb's rate and plan words as [`ExportPlan`] (the test seam: `export_plan_of("bitrate 400 two-pass qcomp 0.6")`);
/// the positional words are ignored, a refusal is the verb's text after `export: `.
pub fn export_plan_of(words: &str) -> Result<ExportPlan, String> {
    let w: Vec<&str> = words.split_whitespace().collect();
    export_core::words::parse(&w, &crate::nle_export::PRESETS, Road::Face, None).map(|c| ExportPlan::of(&c)).map_err(|e| e.to_string()) // STRIAEXPORTWORDS (SR1419): THE table's parse
}

// ---- NLEFACEEXPORTQPWORDS (LEDGER SR1091): the CLI's rate words on the face's export (named tail block) ----
// SR1076 gave the face's export the two-pass plan words; `nle export`'s rate knobs (`--qp` `--gop` `--crf` `--scenecut [K]`
// `--min-keyint` `--aq [K]` `--hrd`) stayed CLI-only. They are words of `export_plan_words` now, each value through the lib's ONE
// parse (`nle_export::rate_word_into` / `knob_or_default`, moved from tools/nle), onto the ONE table's options. Owed:
// NLE-FACE-EXPORT-COMPLETIONS, H264ENC-TWOPASS-FACE-PROGRESS, NLE-FACE-EXPORT-PRESETS, NLE-FACE-EXPORT-WORDS-ONE-TABLE.
// STRIAEXPORTWORDS (SR1419): this block's parse moved into THE export word table (`export_core::words`); NLE-FACE-EXPORT-WORDS-ONE-TABLE is paid.



// ---- H264ENCTWOPASSFACEPROGRESS (LEDGER SR1093): the hold seam with a plan (named tail block) ----
// SR1076's two-pass export ran its first pass before the job's progress closure existed: the band read 0 and Esc was unread
// for half the export. The first pass now reads the same closure (`nle_export::pass1_stats` through `export_as_with`'s
// `Ticked`), total = 2 x frames under two-pass (pass 1 n, pass 2 frames + n). Owed: NLE-FACE-EXPORT-PASS-WORD (the band has
// no text slot; the message row's `export_line` is the natural one).

impl Face {
    /// [`Face::export_paused_at`] with the export's plan: the job holds after reading `k` (the combined counter: under two-pass
    /// `k <= frames` is a first-pass frame) until it is cancelled.
    pub fn export_paused_plan(&mut self, dir: &std::path::Path, fmt: &str, k: u64, plan: ExportPlan) -> Result<(), String> {
        self.start_export(dir, fmt, Some(k), self.export_range(), AudioOut::Wav, (plan.opts.clone(), 1), plan) // fold3-trunk: the plan's options ride the options tuple (SR871 / SR989), unscaled
    }
}

// ---- NLEFACEEXPORTPASSWORD (LEDGER SR1095): the pass word on the export message row (named tail block) ----
// SR1093 made a two-pass export's reading monotone over passes x frames, so the row read `export: 40 / 70` with no word of
// the pass. `ExportJob.passes` (set once in `start_export`) reaches `job_line` through `export_line_passes`, which composes ON
// `export_line` (its text and pins unchanged): the band, `export_progress` and the cancel line keep the combined reading.
// Owed: NLE-FACE-EXPORT-PASS-JSON (stria-view's `"export"` object gains the pass).


// ---- NLEFACEEXPORTPASSJSON (LEDGER SR1097): the pass on the witness's export object (named tail block) ----
// SR1095 gave the message row the pass word; the witness JSON (stria-view's `export_json`) still carried the combined reading
// only. ONE rule for the pass, `pass_of` (lifted from `export_line_passes`, which reads it), and ONE accessor over it,
// `Face::export_pass`, so the row and the JSON cannot disagree. Owed: NLE-FACE-EXPORT-JSON-SCHEMA (the export object's fields
// listed once for the bench).


impl Face {
    /// The running export's pass `(k, n)` ([`pass_of`] over the job's combined reading), `Some` only while a job with more
    /// than one pass runs (the witness's `"pass"` / `"passes"` fields).
    pub fn export_pass(&self) -> Option<(u8, u8)> {
        let j = self.export.as_ref().filter(|j| j.passes > 1)?;
        let (k, n) = pass_of(j.done.load(Relaxed), j.total.load(Relaxed), j.passes);
        Some((k as u8, n as u8))
    }
}

// ---- KEEPER FOLD (LEDGER SR10233): a rate or plan word beside a preset is refused by the word typed (named tail block) ----
// SR871's `--preset` and SR948's picked preset set the H.264 options whole; SR1076 / SR1091's rate and plan words set them
// one by one. SR10233 refused a rate or plan word beside a preset in force, naming the word and the preset; keeperfix
// (SR10234) made the picked preset's rule ONE (no `--preset`, at most one word, and that word no format or audio word).
// STRIAEXPORTWORDS (SR1419, F4): a preset is a starting point. A word written after it changes that one value (the last
// word written wins, as the CLI already read SR948's `--bitrate` after a crf preset), and the pre-run and result lines
// name the override once (`preset web, with bitrate 4000 in place of its crf`). SR10234's rule is unchanged and lives in
// the table (`export_core::words::picked_preset_in_force`). The tests below keep their names and pin the new answers.

#[cfg(test)]
mod keeperpresetplan_tests {
    use super::*;

    fn choice(words: &str, picked: Option<&str>) -> Result<export_core::words::Choice, export_core::words::Refusal> {
        let w: Vec<&str> = words.split_whitespace().collect();
        export_core::words::parse(&w, &crate::nle_export::PRESETS, Road::Face, picked.and_then(crate::nle_export::preset_named))
    }

    /// STRIAEXPORTWORDS (SR1419, F4; was SR10233's refusal): a rate or plan word beside a named or a picked preset sets its
    /// one value over the preset's, and the choice's words name it once; a plan word the preset leaves without its bitrate is
    /// refused by the table's own sentence.
    #[test]
    fn keeperpresetplan_refused_by_the_word_typed() {
        let c = choice("--preset web scenecut", None).unwrap();
        assert_eq!((c.preset, c.h264.scenecut), (Some("web"), Some(40)));
        assert_eq!(c.words(), "preset web, with scenecut in place of its scenecut: h264 + aac crf=23 aq=10 scenecut=40");
        let c = choice("out --preset web bitrate 400", None).unwrap();
        assert_eq!((c.h264.bitrate, c.h264.crf), (Some(400), None), "bitrate after a crf preset drops its crf");
        assert_eq!(c.words(), "preset web, with bitrate 400 in place of its crf: h264 + aac bitrate=400 aq=10 scenecut=40");
        assert_eq!(choice("--preset web two-pass", None).unwrap_err().to_string(), "two-pass needs bitrate");
        assert_eq!(choice("--preset web hrd", None).unwrap_err().to_string(), "hrd needs bitrate");
        assert_eq!(choice("aq", Some("web")).unwrap().words(), "preset web, with aq in place of its aq: h264 + aac crf=23 aq=10 scenecut=40", "a bare `export aq`: the pick is in force");
        assert_eq!(choice("two-pass", Some("proxy")).unwrap_err().to_string(), "two-pass needs bitrate");
        assert_eq!(choice("bitrate 400 two-pass", Some("proxy")).unwrap().words(), "h264 + wav bitrate=400 two-pass", "keeperfix SR10234: three words, the pick is not in force");
        assert_eq!(choice("out bitrate 400", Some("web")).unwrap().words(), "h264 + wav bitrate=400", "keeperfix SR10234: the pick is not in force");
        assert_eq!(choice("h264 bitrate 400", Some("web")).unwrap().preset, None, "a format word: the pick is not in force");
        assert_eq!(choice("--preset web", None).unwrap().words(), "preset web: h264 + aac crf=23 aq=10 scenecut=40");
        assert_eq!(choice("--preset", None).unwrap_err().to_string(), "--preset: a value is required");
        assert_eq!(choice("out", Some("web")).unwrap().preset, Some("web"));
    }

    /// keeperfix (SR10234): one rule decides whether the picked preset is in force; THE parse applies the pick exactly where
    /// the rule says (the inputs SR10234 pinned, unchanged).
    #[test]
    fn keeperfix_picked_preset_one_rule() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("preset web"));
        let picked = face.export_preset().map(|p| p.name);
        assert_eq!(picked, Some("web"));
        for args in [&[][..], &["out"], &["aq"], &["two-pass"], &["h264"], &["wav"], &["out", "bitrate", "400"], &["bitrate", "400"], &["--preset", "proxy"], &["out", "--preset", "proxy"]] {
            let in_force = export_core::words::picked_preset_in_force(args);
            assert_eq!(in_force, matches!(args, [] | ["out"] | ["aq"] | ["two-pass"]), "{args:?}");
            match choice(&args.join(" "), picked) {
                Ok(c) => assert_eq!(c.preset == Some("web"), in_force, "{args:?}"),
                Err(e) => assert!(in_force && args == ["two-pass"], "{args:?}: {e}"),
            }
        }
    }

    /// STRIAEXPORTWORDS (SR1419, F4; was SR10233's refusal through the verb): `export --preset web scenecut` and a picked
    /// preset with a bare `export aq` are taken; with no document path the next word the verb reads is the directory's.
    #[test]
    fn keeperpresetplan_face_refuses_and_starts_nothing() {
        let (tl, src) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(face.verb("export --preset web scenecut"));
        assert_eq!(face.notes.error.take().as_deref(), Some("export: no directory (no document path)"));
        assert!(face.export_progress().is_none());
        assert!(face.verb("preset web"));
        assert!(face.verb("export aq"));
        assert_eq!(face.notes.error.take().as_deref(), Some("export: no directory (no document path)"));
        assert!(face.export_progress().is_none());
    }
}

// ---- STRIAKEYSDEFAULT (LEDGER SR1312): the face's help rows are its cached HelpTable (named tail block) ----
#[cfg(test)]
mod keysdefault_tests {
    use super::*;

    /// The cached table equals a fresh build of the face's key table after construction, a keys file and a reopen (the
    /// keys-load road: stria tests/nle.rs `keysdefault_host_help_after_keys_load`), so the per-paint read never shows stale rows.
    #[test]
    fn keysdefault_host_help_cached() {
        let fresh = |f: &Face| timeline_core::keys::help_rows(f.keys());
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert_eq!(f.help_rows_shown(), fresh(&f));
        assert_eq!(f.help_rows_shown(), help_rows(), "the built-in table's rows");
        f = f.with_keys("q = play\n? = help\n");
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        assert_eq!(f.help_rows_shown(), fresh(&f));
        assert_ne!(f.help_rows_shown(), help_rows(), "a keys file changes the rows");
        let (tl2, src2) = synth_fixture();
        f.reopen(std::path::Path::new("keysdefault-no-such-dir/two.edl"), tl2, src2); // never read or written: reopen is handed the timeline
        assert_eq!(f.help_rows_shown(), fresh(&f), "the carried keys keep their rows");
        assert!(f.keys().iter().any(|k| *k == ("q".to_string(), "play")), "the keys were carried");
    }
}

// ---- STRIAFACENOTES (LEDGER SR1319): the host face's platform facts and its info writes (named tail block) ----
// The info lines are timeline_core::face::info's (FACECORE 4c-iv). What this face hands them is the platform: the reel's
// media summary (its decoded `Sources`, a sequence reel's scan), the document's path and name, the saved timeline and the
// face's timecode unit, through `NoteFacts`. A word road keeps its match and its writes: a `Said::Note` clears the error
// line and stands on the note, a `Said::Error` stands on the error line.
struct HostFacts<'a> {
    sources: &'a Sources,
    pcache: &'a PreviewCache,
    seq_count_cache: &'a SeqHoleCache,
    doc_path: &'a Option<std::path::PathBuf>,
    clean: &'a Timeline,
    tc: Option<view::TcUnit>,
    labels: &'a Option<TextStyle>,
    /// The message row's width for a fitted line (`words`): the face's width less the timecode readout's half and 4 px.
    row_w: f32,
    /// The face's canvas and role (`face::picks::lay`), STRIAHOSTROADS P (SR1355).
    canvas: (Role, u32, u32),
}

/// The face's facts over its fields (STRIAHOSTROADS N, SR1353: field borrows, so a word road holding the face's `&mut`
/// states can hold them beside it; `Face::facts` builds the same from a whole-face borrow).
macro_rules! host_facts {
    ($f:expr, $l:expr) => {
        HostFacts { sources: &$f.sources, pcache: &$f.pcache, seq_count_cache: &$f.seq_count_cache, doc_path: &$f.doc_path, clean: &$f.clean, tc: $f.core.tc, labels: &$f.labels, canvas: ($f.pointer_role(), $f.canvas.0, $f.canvas.1), row_w: $l.w as f32 - ((if $f.core.tc.is_some() { $l.w / 2 } else { 0 }) + 4) as f32 }
    };
}

impl Face {
    /// This face's platform facts (`NoteFacts`).
    fn facts(&self) -> HostFacts<'_> {
        let l = self.layout();
        host_facts!(self, l)
    }
}

impl timeline_core::face::NoteFacts for HostFacts<'_> {
    fn reel_summary(&self, ed: &EditorState, c: &Clip) -> Option<String> {
        let f = self;
        let s = if f.sources.is_seq(c.src) { f.sources.summary_in(&ed.timeline, c.src) } else { f.pcache.summary(f.sources, c.src) }; // STRIAPERFPREVIEWCACHE (SR918): read once per reel; fold3 r6: a sequence reel's line reads `Sources::summary_in` uncached
        s.map(|s| s + &seq_marks_fact(f.seq_count_cache, &ed.timeline, c.src)) // STRIASEQHOLESCOUNTALL (SR9842): SR9194's mark counts on the line
    }
    fn doc_path(&self) -> Option<String> {
        self.doc_path.as_deref().map(|p| p.to_string_lossy().into_owned())
    }
    fn doc_name(&self) -> Option<String> {
        self.doc_path.as_deref().and_then(std::path::Path::file_name).map(|n| n.to_string_lossy().into_owned())
    }
    fn saved(&self) -> Option<&Timeline> {
        Some(self.clean)
    }
    fn tc(&self) -> Option<view::TcUnit> {
        self.tc
    }
    fn canvas(&self) -> Option<(Role, u32, u32)> {
        Some(self.canvas)
    }
    fn fit(&self, line: String) -> String {
        match self.labels.as_ref() { Some(style) => elide_hint(style, &line, self.row_w), None => line } // STRIAWORDSSYNTAX (SR9937): the note fitted to the row (was `words_fit`)
    }
}

impl Face {
    /// STRIAFACENOTES (SR1320): `msg` as the note rule reads it: every `Input` message is a word (whatever its target, as
    /// STRIANOTEONE's rule read it), else the face's input mapping ([`Face::event`]).
    fn note_input<'m>(&self, msg: &'m SMessage) -> Option<timeline_core::face::Input<'m>> {
        match msg {
            SMessage::Input { text, .. } => Some(timeline_core::face::Input::Word(text)),
            _ => self.event(msg).input,
        }
    }
    /// STRIAPROXYTHREE (SR9026): an acting input, by timeline_core::face's rule (`notes::acting`).
    fn acting(&self, msg: &SMessage) -> bool {
        self.note_input(msg).as_ref().is_some_and(timeline_core::face::notes::acting)
    }
}

// ---- STRIAWORDROAD (LEDGER SR1345): the face word road is timeline_core::face::words' (named tail block) ----
// Every word this face takes (a typed line, a button's, a key's `Route::Verb`) is classed by ONE table, `face::WORDS`, and
// a Core word (help, roll-tool, snap, zoom-fit / zoom-sel, enter, history, headers, ripple-all, rows+ / rows- / rows0) is
// performed by `face::word_road` on this face's states (the former `roll_tool_verb`, `snap_verb`, `fit_verb` / `fit_mark` /
// `refit_on_resize` and the `zoom_fit` field, `headers_verb`, `ripple_all_verb`, `rows_word`'s step, `history_rows_verb`,
// the `help` arm and `help_search_verb`). The transport's typed words `stop`, `shuttle-` / `shuttle+` and `cancel` take the
// key road's ONE performer, `transport` (they were key-only before: typed, they read as not a face word). Every other word
// goes on to this face's own road (an editor word, a platform word, a host-road word: `face::Class`).

impl Face {
    /// THE face word road for word `v`: `Some(repaint)` when the core performed it (a Core word) or it is a typed transport
    /// word; `None`: this face's own road answers it.
    fn core_word(&mut self, v: &str) -> Option<bool> {
        use timeline_core::face::{Plat, Worded};
        let layout = self.layout();
        let facts = host_facts!(self, layout); // STRIAHOSTROADS N (SR1353): the face's facts over its fields, beside the `&mut` states
        let vocab = EntryVocab { offer: &self.seq_offer };
        let faced = timeline_core::face::Faced { ed: &mut self.state, st: &mut self.core, help: &mut self.help, table: &self.help_table, entry: &mut self.entry, notes: &mut self.notes, layout, facts: &facts, vocab: &vocab, words: &mut self.words };
        match timeline_core::face::word_road(v, faced) {
            Worded::Done(plan) => Some(plan.repaint),
            Worded::Platform(p @ (Plat::Shuttle(_) | Plat::Stop | Plat::Cancel)) => {
                if !self.transport(p) && p == Plat::Cancel {
                    self.notes.set(Some(timeline_core::face::notes::nothing_to_cancel_note())); // STRIACANCELDECLINES (SR1352): a typed cancel that ended nothing says so (the key declines instead)
                }
                Some(true) // a typed transport word is taken even when it had nothing to do (nothing playing; nothing to cancel, noted)
            }
            Worded::Editor | Worded::Platform(_) | Worded::NotAWord => None,
        }
    }
    /// The transport's performer, for a key (`Face::key`'s Shuttle / Stop / Cancel roads) and a typed word alike: a shuttle
    /// step plays at the next rate; stop stops at 1x; cancel drops the live drag or stops the running job (true when it did).
    fn transport(&mut self, p: timeline_core::face::Plat) -> bool {
        match p {
            timeline_core::face::Plat::Shuttle(w) => {
                self.rate = timeline_core::editor::shuttle_rate(w, self.playing, self.rate, SHUTTLE_MAX); // STRIAKSHUTTLE (SR9061): the ONE ladder both faces call (timeline_core editor.rs tail)
                self.playing = true;
                self.sync_audio(); // NLEPLAYAUDIO (SR676): the device follows the transport (`Route::effects`' Sound)
                true
            }
            timeline_core::face::Plat::Stop => {
                self.playing = false;
                self.rate = 1; self.around = None;
                self.sync_audio();
                true
            }
            timeline_core::face::Plat::Cancel => { let l = self.layout(); let c = timeline_core::face::cancel_live(&mut self.core, &mut self.state, &l, Some(&mut self.words.find)); if c.noted { self.notes.set(None); } c.ended | (!c.chain && (self.cancel_export() || self.cancel_loudness() || self.cancel_proxy() || self.cancel_normalize())) } // STRIACANCELDECLINES (SR1352): the core ends its live things in this face's order (bin carry | find | (drag || header)) and says whether any ended; this face's platform jobs follow only when no drag or header did. STRIAPROXYOFF (SR915), NLEFACEEXPORT (SR694), STRIANORMALIZELUFSMORE (SR9086): the running jobs, in that order
            _ => false,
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
