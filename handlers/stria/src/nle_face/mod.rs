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
    fn tc_amount_verb(&mut self, v: &str) -> Option<bool> {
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
    fn entry_open(&mut self, act: &str) -> Option<bool> {
        self.entry.open(act) // STRIAFACECORE (LEDGER SR1304): the ONE `enter` rule, `face::route`'s too; STRIAFACEENTRY (SR1317): timeline_core::face's EntryState
    }
    /// While the entry line is open: the typed text, the caret / edit / recall / Tab keys, Return (fire), Escape (close); any
    /// other key is taken and ignored (`Some(false)`). `None` with the line closed, and for every message that is not a key.
    /// STRIAFACEENTRY (LEDGER SR1317): the road is timeline_core::face's `entry_input`; the face performs an accepted line
    /// through its word road (`<line>: not a face word` when it refuses) and an Escape's header drop (SR10040).
    fn entry_input(&mut self, msg: &SMessage) -> Option<bool> {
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
    fn entry_line(&self) -> Option<String> {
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
struct EntryVocab<'a> {
    offer: &'a Option<(String, usize, usize, u64)>,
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
fn face_usage(verb: &str) -> Option<String> {
    timeline_core::face::vocab::entry_usage(&EntryVocab { offer: &None }, verb)
}

/// STRIAWORDROAD B (SR1346): the host tests' doors onto the core vocabulary over this face's facts (their expectations are
/// the pre-move ones, byte for byte).
#[cfg(test)]
fn values_at(tl: &Timeline, verb: &str, k: usize) -> Vec<String> {
    timeline_core::face::vocab::arg_values(tl, &EntryVocab { offer: &None }, verb, k)
}
#[cfg(test)]
fn matches_at(tl: &Timeline, verb: &str, k: usize, prefix: &str) -> Vec<String> {
    timeline_core::face::vocab::arg_matches(tl, &EntryVocab { offer: &None }, verb, k, prefix)
}
#[cfg(test)]
fn rate_hint_at(verb: &str, k: usize, prefix: &str) -> Option<String> {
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
fn entry_name(dir: &std::path::Path, marker: Option<&str>) -> String { // STRIAEXPORTNAMES (SR9124): the marker's real name first
    if let Some(m) = marker { return m.to_string(); } dir.file_name().map_or_else(|| dir.display().to_string(), |f| f.to_string_lossy().into_owned())
}

impl Face {
    /// Mark the running job as a named entry when `res` says it started.
    fn mark_named(&mut self, res: &Result<(), String>) {
        if let (Ok(()), Some(j)) = (res, self.export.as_mut()) {
            j.named = true;
        }
    }
    /// The running entry's name while the row names it: a named entry, or any request waiting; `None` otherwise.
    pub fn export_running_name(&self) -> Option<String> {
        self.export.as_ref().filter(|j| j.named || !self.export_queue.is_empty()).map(|j| entry_name(&j.dir, j.marker.as_deref())) // STRIAEXPORTNAMES (SR9124): the marker's real name
    }
    /// The running row's name part: ` -> <name>` ([`Face::export_running_name`]), else empty.
    fn running_note(&self) -> String {
        timeline_core::face::notes::running_note(self.export_running_name().as_deref()) // STRIAFACENOTES (SR1322): timeline_core::face's text; the running job is this face's
    }
}

/// STRIAEXPORTRANGEBAND (SR9099): the queue depth over the export band: `n` (at most [`EXPORT_QUEUE_MAX`]) notches on the
/// band's rows (`tracks_y - EXPORT_BAND_H .. tracks_y`), notch i at x `w - 4(i + 1) .. w - 4(i + 1) + 2`, in `view::TICK`.
/// `n == 0` paints nothing.
fn paint_queue_depth(px: Vec<u8>, l: Layout, order: PixelOrder, n: usize) -> Vec<u8> {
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
    fn seqrate_verb(&mut self, v: &str) -> Option<bool> {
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
    fn xform_hover(&self, st: &EditorState, l: Layout, role: Role) -> Option<view::XformDrag> {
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
    fn cache_sweep(&mut self) {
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
    fn export_stale(&mut self, sgen: u64, used: Option<&[timeline_core::SourceId]>) { // STRIAPROXYWORKERSCAN (SR9132): `used`, the range's reels (None: every reel)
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
    fn gain_env_del_note(&mut self, c: timeline_core::Clip, s: i64, points: usize, r: Result<(), EditError>) -> bool {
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
    fn xform_split_pointer(&mut self, msg: &SMessage) -> Option<bool> {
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
fn paint_source_labels(px: Vec<u8>, l: Layout, order: PixelOrder, st: &EditorState, labels: Option<&TextStyle>) -> Vec<u8> {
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
    fn on_source_reel<R>(&mut self, f: impl FnOnce(&mut Face) -> R) -> Option<(R, i64)> {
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
    fn source_scrub_burst(&mut self, prev: i64) {
        let owed = into_reel(self.play.scrub_retry.take()); // STRIASOURCESCRUBORDER (SR9162): re-tagged for the reel, a timeline record dropped; STRIASOURCESCRUBMORE (SR9149): the source's own record rides into the reel
        if self.on_source_reel(|f| { f.play.scrub_retry = owed; f.scrub_burst(prev) }).is_some() {
            self.play.scrub_retry = out_of_reel(self.play.scrub_retry.take()); // STRIASOURCESCRUBORDER (SR9162): tagged as the source's; STRIASOURCESCRUBMORE (SR9149): the gate's record kept as the source's (the timeline's dropped)
        }
    }
    /// While a source scrub lives: a `BrowserMouseMove` from the press's Surface seeks the source to the tick under x and
    /// sounds it (`Some(moved)`); a `BrowserButton` up does the same, ends the scrub and is taken (`Some(true)`). The help
    /// showing, nothing loaded or no strip ends the scrub (`None`). Anything else, or no scrub: `None`.
    fn source_scrub_input(&mut self, msg: &SMessage) -> Option<bool> {
        let (ev, at) = (self.event(msg), self.source_at());
        let s = timeline_core::face::source_scrub(&ev, &mut self.core, &mut self.state, &at)?; // STRIAFACEBIN (LEDGER SR1309): the scrub step is timeline_core::face's
        self.sourced(&s);
        Some(s.repaint)
    }
    /// STRIAFACEBIN (LEDGER SR1309): perform a source strip press or scrub step's sound ([`timeline_core::face::Effect::SourceScrub`])
    /// through STRIAAUDIOSCRUB's burst over the reel.
    fn sourced(&mut self, s: &timeline_core::face::Sourced) {
        if let timeline_core::face::Effect::SourceScrub(prev) = s.effect() {
            self.source_scrub_burst(prev);
        }
    }
    /// The source roads' facts (`timeline_core::face::SourceAt`): the help showing, the face's own layout and the preview
    /// Surface's, each with the message row as the labels have it.
    fn source_at(&self) -> timeline_core::face::SourceAt {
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
    fn tag_marker(&mut self, idle: bool, name: &str) {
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
    fn carry_marker(&mut self, res: &Result<(), String>, r: &mut ExportRequest) {
        if let (Ok(()), Some(j)) = (res, self.export.as_mut()) {
            j.marker = r.marker.take();
        }
    }
    /// The `export-up [<n>]` / `export-down [<n>]` / `export-drop [<n>]` (STRIAEXPORTREORDERKEY SR9142) words; `None` for any other word. Every outcome is the message row.
    fn export_move_verb(&mut self, v: &str) -> Option<bool> {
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
    fn paint_stack(&self, px: Vec<u8>, l: Layout, st: &EditorState, role: Role) -> Vec<u8> {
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
struct PlayMemory {
    src: Option<timeline_core::SourceId>,
    next: Option<i64>,
    shown: Option<i64>,
    pending: Option<(i64, Option<Still>)>,
}

impl PlayAudio {
    /// The play memory in use swapped with `source_mem` (twice: as it was).
    fn swap_memory(&mut self) {
        std::mem::swap(&mut self.next, &mut self.source_mem.next);
        std::mem::swap(&mut self.shown, &mut self.source_mem.shown);
        std::mem::swap(&mut self.pending, &mut self.source_mem.pending);
    }
    /// [`PlayAudio::take_still`] from the memory of the playhead the paint shows: `src` loaded, the source memory's (only
    /// when it was played on that reel), else the timeline's. The other memory's pending still is dropped (a pending still
    /// lives until the next paint).
    fn take_still_of(&mut self, src: Option<timeline_core::SourceId>, into: &mut Option<Still>, playhead: i64, live: bool) -> bool {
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
    fn seqimport_verb(&mut self, v: &str) -> Option<bool> {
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
fn range_sources(tl: &Timeline, span: &std::ops::Range<i64>, idx: &dyn timeline_core::SourceIndex, audio: AudioOut) -> Option<Vec<timeline_core::SourceId>> {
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
// ---- STRIASEQHOLES (LEDGER SR9137): the `seq-holes` word on the selected clip's sequence reel (named tail block) ----
// `seq-holes [hold|refuse]` sets the selected clip's image-sequence reel hole policy (bare: toggles; the Holes button): under
// hold the render shows the nearest present file for a missing one (nle.rs `Seq::present`), under refuse (the default) a
// missing file is refused by name. timeline_core commits it in ONE step (`EditorState::set_seq_holes`), so undo restores it
// and the face reads dirty; the save writes `* UNA SEQHOLES`; the reel line names ` holes hold`. Refusals ride `last_error`
// as `seq-holes: <why>`. Not an `EditorState::verb` word: the kernel Player opens no sequence.
impl Face {
    /// STRIASEQHOLES (SR9137): the `seq-holes` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    fn seqholes_verb(&mut self, v: &str) -> Option<bool> {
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
    fn opacity_key_del_note(&mut self, c: timeline_core::Clip, s: i64, r: Result<(), EditError>) -> bool {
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
    fn source_retry_tick(&mut self) -> bool {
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
    fn forget_source_play(&mut self) {
        self.play.source_mem = PlayMemory::default();
    }
    /// `r`, timeline_core's answer to word `v`; a successful `source` word (a load) forgets the source play memory first.
    fn source_reloaded(&mut self, v: &str, r: Result<(), EditError>) -> Result<(), EditError> {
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
    fn line(&self) -> String {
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
    fn stack_cache(&self, st: &EditorState, role: Role) -> Option<Result<Option<timeline_core::schedule::Step>, timeline_core::schedule::ScheduleError>> { // STRIASTACKINDEX (SR9173): the refusal kept (file tail)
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
struct WatchSeen {
    note: Option<String>,
    export: Option<Vec<String>>, lost: Vec<(String, bool)>, // STRIAWATCHRELINK (SR9181): each lost reel (true: its file vanished; false: it would not reopen)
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
enum ScrubHead {
    /// The timeline playhead (or, inside the reel swap, the reel's own playhead).
    Timeline,
    /// The loaded source's playhead (outside the reel swap).
    Source,
}

/// A record carried into the reel swap: the source's record becomes the reel playhead's; a timeline record is dropped.
fn into_reel(r: Option<(i64, ScrubHead)>) -> Option<(i64, ScrubHead)> {
    match r {
        Some((t, ScrubHead::Source)) => Some((t, ScrubHead::Timeline)),
        _ => None,
    }
}

/// A record the reel swap leaves recorded: it belongs to the source playhead.
fn out_of_reel(r: Option<(i64, ScrubHead)>) -> Option<(i64, ScrubHead)> {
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
fn keys_builtin() -> Vec<(String, &'static str)> {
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
type SeqHoleCache = Option<(std::time::Instant, Vec<(usize, i64, view::TickMark)>)>; // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)

/// STRIASEQSKIPFACE: a playing face recomputes its hole ticks at most this often.
const SEQ_HOLE_EVERY: Duration = Duration::from_secs(1);

/// STRIASEQSKIPFACE: the hole ticks of `tl` over `ticks`: recomputed (and kept in `cache`) when the face is not `playing`, the
/// cache is empty or older than [`SEQ_HOLE_EVERY`]; else the kept list. Fields, not `&mut Face`: the painted state may borrow
/// the face's own `state`.
fn seq_holes_cached(cache: &mut SeqHoleCache, sources: &Sources, tl: &Timeline, ticks: std::ops::Range<i64>, playing: bool) -> Vec<(usize, i64, view::TickMark)> { // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)
    if let Some((_, v)) = cache.as_ref().filter(|(at, _)| playing && at.elapsed() < SEQ_HOLE_EVERY) {
        return v.clone();
    }
    let v = sources.seq_hole_ticks(tl, ticks);
    *cache = Some((std::time::Instant::now(), v.clone()));
    v
}

impl Face {
    /// STRIASEQSKIPFACE (SR9178): the `seq-retry` word (taken, refused or not, as `Some(true)`); `None` for any other word.
    fn seqretry_verb(&mut self, v: &str) -> Option<bool> {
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
    fn keys_verb(&mut self, v: &str) -> Option<bool> {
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
            "keys-save!" => std::fs::write(path, keys_dump(self.keys()).as_bytes()).map_err(|e| e.to_string()),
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
    fn seqrelink_verb(&mut self, v: &str) -> Option<bool> {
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
    timeline: Option<Timeline>, // STRIAEXPORTAGAINSNAPSHOT (SR9887): the timeline the job rendered (`None`: a preset run keeps none) (file tail)
    sgen: u64, used: Option<Vec<timeline_core::SourceId>>, // STRIAEXPORTAGAINSOURCES (SR9900): the sources generation and the range's reels the job cloned at (file tail)
    opts: (H264Opts, u8), // STRIAEXPORTAGAINOPTS (SR9908): the H.264 options and scale the job ran with (a preset run: its knob word's, else the defaults, STRIAEXPORTPRESETOPTS SR9917) (file tail)
    two_pass: bool, // keeper fold SR10233: the job ran H264ENCTWOPASSQCOMPFACE's (SR1076) planned pass (`ExportJob.passes` 2); the replay plans again from a first pass
    layout: (Container, bool), // STRIAEXPORTWORDS (SR1419): the job's container and crash-safe word, replayed as they ran
}

impl Face {
    /// Keep the ended job's request for `export-again` (called by `finish_export` for every outcome).
    fn remember_export(&mut self, j: &ExportJob) {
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
    fn export_again_verb(&mut self, v: &str) -> Option<bool> {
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
    fn replay_export(&mut self, word: &str, a: ExportAgain) -> bool {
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
    fn export_preset_verb(&mut self, v: &str) -> Option<bool> {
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
    fn paint_source_snap(&self, px: Vec<u8>, l: Layout, st: &EditorState) -> Vec<u8> {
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
    fn watch_vanished(&mut self, gone: Vec<(String, std::path::PathBuf)>) {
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
    fn relink_verb(&mut self, v: &str) -> Option<bool> {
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
    fn reads(&self) -> Vec<timeline_core::SourceId> {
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
fn audio_sources(tl: &Timeline, span: &std::ops::Range<i64>, idx: &dyn timeline_core::SourceIndex) -> Option<Vec<timeline_core::SourceId>> {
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
    fn loudness_stale(&mut self, j: &LoudnessJob) -> Option<String> { // STRIASTALEWITNESS (SR9209): records the verdict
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
    fn stale_say(&mut self, clause: &Option<String>) -> bool {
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
    fn paint_entry_hint(&self, c: &mut Canvas, l: Layout, text: &str) {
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
    fn seqretry_all(&mut self, extra: bool) -> Result<(), String> {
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
fn seq_marks_fact(cache: &SeqHoleCache, tl: &Timeline, src: timeline_core::SourceId) -> String {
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
    fn sequndo_verb(&mut self, v: &str) -> Option<bool> {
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
    fn seq_follow(&mut self, before: &[timeline_core::Source], v: &str) {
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
    fn source_mon_opened(mut self) -> Face {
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
    fn scan_see(&mut self, kind: &'static str, sgen: u64, reads: &[timeline_core::SourceId]) -> Option<String> {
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
const ENTRY_ELLIPSIS: char = view::ELLIPSIS;

/// STRIAENTRYUSAGE (SR9210): `; usage: <row>` for a word with an [`ENTRY_USAGE`] row, else empty.
fn usage_tail(word: &str) -> String {
    timeline_core::face::notes::usage_tail(face_usage(word).as_deref()) // STRIAFACENOTES (SR1322): timeline_core::face's text over this face's usage table (ENTRY_USAGE, WORDROADS)
}

/// STRIAENTRYUSAGE (SR9210): `s` when it is at most `w` px wide in `style`, else its longest head that fits with
/// [`ENTRY_ELLIPSIS`] after it (the ellipsis alone when nothing does). NLE-CLIP-NAME-ELIDE-FOLD (SR10169): through the
/// core's one [`view::elide`] over the shaper's width.
fn elide_hint(style: &TextStyle, s: &str, w: f32) -> String {
    view::elide(s, w, |t| style.width(t))
}

impl Face {
    /// STRIAENTRYUSAGE (SR9210): the dispatch answered `None` for `v`: a first word with a usage row is refused with it
    /// (`<word>: usage: <row>`, true); any other word is no face word (false, nothing set).
    fn usage_refusal(&mut self, v: &str) -> bool {
        let word = v.split_whitespace().next().unwrap_or("");
        let Some(u) = face_usage(word) else { return false };
        self.notes.error = Some(timeline_core::face::notes::usage_line(word, &u)); // STRIAFACENOTES (SR1322): timeline_core::face's text
        true
    }
    /// STRIAENTRYUSAGE (SR9210): the usage tail for the refusal `e` of `v`, only when `v` carries an argument and `e` is that
    /// argument's: `size` (no such policy / source), `kind` / `ease` (a transition is selected, so the code or word was refused).
    fn refusal_usage(&self, v: &str, e: &EditError) -> String {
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
    fn transition_all_word(&mut self, v: &str) -> Option<bool> {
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
    fn binsort_verb(&mut self, v: &str) -> Option<bool> {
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
// ---- STRIATRACKLOCKALL (LEDGER SR9226): every lock word names the locked tracks on the note (named tail block) ----
// `track-lock [<label> | all | none | others]` (the Lock button, the Ctrl / Cmd+Shift+L chord, a typed word) goes through
// timeline_core's ONE verb dispatch; a success is the face note `track-lock: V1 A1 locked` (each locked track by its kind
// and number, in track order) or `track-lock: no track locked`; a refusal reads `track-lock: <EditError>` in `last_error`.

impl Face {
    /// STRIATRACKLOCKALL: a `track-lock` word through the one dispatch, the locked tracks on the note; `None` for any other word.
    fn track_lock_word(&mut self, v: &str) -> Option<bool> {
        if v.split_ascii_whitespace().next()? != "track-lock" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoTrack)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(self.state.timeline.locked_line())); // STRIATRACKLOCKKERNEL (SR9241): the ONE wording is timeline_core's
            }
            Err(e) => self.notes.error = Some(format!("track-lock: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAFINDNEXT (LEDGER SR9225): `find-next` / `find-prev` step the last find-clip text (named tail block) ----
// NLE-CLIP-FIND-KEY. A `find-clip <text>` that matched keeps its text in `Face.find_text`; the two VERBS words (the
// transport's `Find <` / `Find >` buttons) walk the same matches through the ONE walk, timeline_core's
// `EditorState::find(text, back)`, and the note names the position: `find-clip: 2 of 3 clips of B`. Before any matched
// find-clip (or after Escape cleared the text) the word is refused by name; when no clip of the text is left (an edit
// removed them) it is refused as find-clip's no match, the text kept. View-only: no undo step, the document not dirtied.

impl Face {
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the label words' note and the reel line's label tag (named tail block) ----
// `label [<w>]` / `select-label [<w>]` go through timeline_core's ONE verb dispatch; a success is the face note
// timeline_core's `EditorState::label_note` writes (`label: red on 2 clips`, `select-label: 3 clips of red`), a refusal
// `<word>: <EditError>` in `last_error`. The reel line names a labelled clip's label (` [red]`; nothing when unlabelled).

impl Face {
    /// STRIACLIPLABELMORE: a label word through the one dispatch, its note on the message line; `None` for any other word.
    fn label_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "label" | "select-label") {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Label)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.state.label_note(v));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIASELECTMORE (LEDGER SR9231): the select words name what they selected (named tail block) ----
// NLE-SELECT-FWD-NOTE. The six `select-...` words (SR9216's three and SR9231's three) go through timeline_core's ONE verb
// dispatch (view words: no commit, the document not dirtied); a success is the face note
// `EditorState::select_note` writes (`select-fwd: 2 clips on V1`), a refusal `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIASELECTMORE: a select word through the one dispatch, its count on the note; `None` for any other word.
    fn select_word(&mut self, v: &str) -> Option<bool> {
        if !v.starts_with("select-") {
            return None;
        }
        match self.state.verb(v)? {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(self.state.select_note(v)));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIATOPTAILKEYS (LEDGER SR9232): the KEYS actions that are the editor's top / tail / extend words (named tail block) ----
// The Alt chords' actions are typed words, not VERBS (no button): `Face::key` hands them to `Face::verb`, whose fallthrough is
// timeline_core's ONE dispatch (`EditorState::verb`: `top_tail` / `extend`), so a refusal reads `<word>: <EditError>`.

// STRIAFACECORE (LEDGER SR1304): `toptail_key` lives in timeline_core::face, read by its `route` (the key road)
// ---- STRIACLIPNAME (LEDGER SR9221): the reel line names a named clip (named tail block) ----
// ---- STRIATIMELINEINFO (LEDGER SR9228): the `stats` word, the document's facts on the note (named tail block) ----
// NLE-TIMELINE-INFO. `stats` (VERBS, the `Stats` button) words timeline_core's ONE count (`Timeline::info`) on the face note
// (SR993's success road): `stats: 3 tracks (2 V, 1 A), 12 clips, 00:00:41:10, 2 transitions, reels 4 used 1 unused (C)`;
// `stats <reel>` words `Timeline::reel_places`: `stats: B on V1 at 00:00:00:10, 00:00:12:00; A1 at 00:00:00:10`, or
// `stats: C unused`. Timecodes through `edl::timecode` (ticks when the time base is no `1/fps`); lists capped at
// [`INFO_CAP`] then `+N`. Refusals in `last_error` by name: `stats: <reel>: no such reel`, `stats: usage: stats [<reel>]`.
// Reads only: no undo step, the document not dirtied, nothing painted.





impl Face {
}

// ---- STRIAMATCHKEYS (LEDGER SR9235): Alt+f / Alt+Shift+F fire match / match-back (named tail block) ----
// SR9201 owed NLE-MATCH-FRAME-KEY, SR9224 owed NLE-MATCH-BACK-KEY. Two KEYS rows on the source words' Alt line name the
// VERBS words `match` / `match-back`, so `Face::key` sends them down the one `verb` road (no new fn); two HELP phrases
// on the `src-out` line give the keys help its rows (between the source rows and `?`).

#[cfg(test)]
mod striamatchkeys_tests {
    use super::*;

    fn plain() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// `Alt+f` at 15 loads B at its tick 5 (matched); `Alt+Shift+F` from 0 seeks back to 15 with B 0..10 at 10 selected;
    /// both view words (no undo step, not dirty); a bare `f` / `F` text is not the chord.
    #[test]
    fn striamatchkeys_chords_fire_match_and_match_back() {
        let mut f = plain();
        f.state.seek(15);
        assert!(f.on(&SMessage::BrowserKey("Alt+f".into())));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.matched)), Some((timeline_core::SourceId(1), Some(5))));
        f.state.seek(0);
        assert!(f.on(&SMessage::BrowserKey("Alt+Shift+F".into())));
        assert_eq!(f.notes.error, None);
        assert_eq!(f.state.playhead, 15);
        assert_eq!(f.state.selected().map(|c| (c.src_in, c.src_out, c.at)), Some((0, 10, 10)));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        assert!(f.verb("unload"));
        assert_eq!(KEYS.iter().find(|k| k.0 == "f").map(|k| k.1), Some("size"), "the text f is the size key (SR1312; was asserted no key), not match"); // no input sent
        assert_eq!(KEYS.iter().find(|k| k.0 == "F").map(|k| k.1), Some("track-lock"), "the text F is SR9241's track lock, not match-back"); // SR10223: F was bound after SR9235 (the old assert called it no key)
        assert_eq!(f.state.source, None, "a bare text key does not match");
    }

    /// Refusals land on the message line by name: nothing loaded `match-back: no such source`; a gap `match: no such clip`.
    #[test]
    fn striamatchkeys_refusal_lands_by_name() {
        let mut f = plain();
        assert!(f.on(&SMessage::BrowserKey("Alt+Shift+F".into())));
        assert_eq!(f.notes.error.as_deref(), Some("match-back: no such source"));
        let mut g = plain();
        g.state.seek(22);
        assert!(g.on(&SMessage::BrowserKey("Alt+f".into())));
        assert_eq!(g.notes.error.as_deref(), Some("match: no such clip"));
        assert_eq!(g.state.source, None);
    }

    /// The keys help names both chords with their phrases (not the bare words); `?` stays the last KEYS row.
    #[test]
    fn striamatchkeys_help_rows_name_the_chords() {
        let rows = help_rows();
        for (k, w) in [("Alt+f", "match"), ("Alt+Shift+F", "match-back")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        // was: assert_eq!(KEYS.last(), Some(&("?", "help")));
        assert_eq!(KEYS.iter().position(|r| *r == ("?", "help")), Some(KEYS.len() - 7)); // SR9837 (b): SR932 / SR9042 / SR9142 / SR9166 lay six export queue rows after ? on the fold
    }
}

// ---- STRIAENTRYUSAGEKERNEL (LEDGER SR9238): the core words' usage rows are timeline_core's one lookup (named tail block) ----
// `ENTRY_USAGE` holds ONLY the face's own words (goto, export, tc, in, out); a word of timeline_core's dispatch (size, kind,
// ease, mark, rtrim, slip, slide, nudge (STRIATCENTRYNUDGE SR9902)) has its row in ONE place, `timeline_core::editor::usage_of`, which `entry_usage` falls back
// to, so the hint, `usage_tail` and `usage_refusal` read it through the one host lookup. The strings are SR9210's consts,
// unchanged. Owed: NLE-ENTRY-USAGE-KERNEL-LINE (no argument word reaches the kernel Player's keys at this cut).

#[cfg(test)]
mod striaentryusagekernel_tests {
    use super::*;
    use timeline_core::editor::usage_of;

    /// No word has a row in both tables; the core words answer through `usage_of`, the face words through `ENTRY_USAGE`;
    /// the refusals read the same rows as before; nothing commits.
    #[test]
    fn striaentryusagekernel_one_table() {
        assert!(ENTRY_USAGE.iter().all(|(v, _)| usage_of(v).is_none()));
        for w in ["size", "kind", "ease", "mark", "rtrim", "slip", "slide"] {
            assert!(usage_of(w).is_some(), "{w}");
            assert_eq!(face_usage(w).as_deref(), usage_of(w), "{w}");
        }
        for w in ["goto", "export", "tc", "in", "out"] {
            assert!(face_usage(w).is_some_and(|u| u.starts_with(w)), "{w}");
        }
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.verb("size Z fill"));
        assert_eq!(f.notes.error.take(), Some(format!("size Z fill: {}; usage: {}", EditError::NoSource, timeline_core::editor::SIZE_USAGE)));
        assert!(f.verb("rtrim")); // SR10226: bare `mark` is SR835's marker word (LEDGER SR835); `rtrim` is a core word with no bare form
        assert_eq!(f.notes.error.take(), Some(format!("rtrim: usage: {}", timeline_core::editor::RTRIM_USAGE)));
        assert_eq!(f.state.undo_depth(), 0);
    }
}

// ---- STRIAWITNESSWAITMORE (LEDGER SR9237): the served face's threads, one fn (named tail block) ----
// `serve` made a face served with two statements no fn held (SR997's decode worker, SR9035's threaded scans), so the
// stria-view witness could not run its face as `serve` does. `serve_threads` is that pair; `serve` and the witness's
// `--served` both call it. No lock: face-thread fields and the existing worker.

impl Face {
    /// STRIAWITNESSWAITMORE (SR9237): run this face as `serve` does: heads and peak tables decode on the `Bg` worker
    /// ([`Face::decode_off_thread`]) and normalize scans run on their own thread (`scan.thread`).
    pub fn serve_threads(&mut self) {
        self.decode_off_thread();
        self.scan.thread = true;
    }
}
// ---- STRIAEXPORTPRESETWITNESS (LEDGER SR9234): a preset name the witness can carry (named tail block) ----
// ---- STRIANOTEONE (LEDGER SR9243): one success line, one setter, one clear rule (named tail block) ----
// The face's success line is ONE field, `note` (the laid insert / target lines of SR924 / SR985 and `track-`'s removed line
// of SR856 / SR955): every writer goes through `set_note`, `laid_clear` (the next taken input: a word, a click, a press, a
// bound key; a click twin of a buttons surface's release is not one) is its one clear rule, and `message_text` shows it after
// `last_error`, over a running export's line. The text is still timeline_core's `edit_note` / the `track-` format.
// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): the transition-all / transition-none count note (named tail block) ----
// Both words (now VERBS words, the transport's `All Trans` / `No Trans` buttons) count the selected cuts carrying a
// transition before the word; a success is the face note timeline_core writes (`EditorState::transition_all_note`:
// `transition-all: <n> cuts gained a transition` / `transition-none: <n> cuts lost a transition`); a refusal keeps its
// road (`transition_all_word`'s cut naming; `transition-none: <EditError>`) in `last_error`.

impl Face {
    /// STRIATRANSITIONALLMORE: `transition-all` / `transition-none` and their count note; `None` for any other word.
    fn transition_all_note_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "transition-all" | "transition-none") {
            return None;
        }
        let before = self.state.selected_transitions();
        self.notes.error = None;
        if word == "transition-all" {
            self.transition_all_word(v);
        } else if let Err(e) = self.state.verb(v).unwrap_or(Err(EditError::Transition)) {
            self.notes.error = Some(timeline_core::editor::refusal_note(v, &e));
        }
        if self.notes.error.is_none() {
            self.notes.set(Some(self.state.transition_all_note(word, before)));
        }
        Some(true)
    }
}
// ---- STRIASNAPSHOT (LEDGER SR9239): the snapshot words and their note (named tail block) ----
// `snapshot <name>` / `snapshot-restore <name>` / `snapshots` (typed words) go through timeline_core's ONE verb dispatch
// (`EditorState::snapshot` keeps, no commit; `snapshot_restore` puts back, one commit); a success is the face note
// `snapshot kept: <name>`, `snapshot restored: <name>` or `snapshots: <a, b, ...>` (`snapshots: none`); a refusal reads
// `<the typed word>: <EditError>` in `last_error` (`snapshot-restore nope: no such snapshot`).

impl Face {
    /// STRIASNAPSHOT: a snapshot word through the one dispatch, its result on the note; `None` for any other word.
    fn snapshot_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "snapshot" | "snapshot-restore" | "snapshots" | "snapshot-drop") { // STRIASNAPSHOTFACE (SR9258): `snapshot-drop <name>`
            return None;
        }
        let name = v.trim_start()[word.len()..].trim().to_string();
        match self.state.verb(v).unwrap_or(Err(EditError::Snapshot)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(match word {
                    "snapshot" => format!("snapshot kept: {}", self.snapshot_shown(&name)), // STRIASNAPSHOTPICK (SR9273): a bare keep names its snap-N
                    "snapshot-restore" => format!("snapshot restored: {}", self.snapshot_shown(&name)), // STRIASNAPSHOTPICK (SR9273): a bare restore names the newest
                    "snapshot-drop" => format!("snapshot dropped: {name}"), // STRIASNAPSHOTFACE (SR9258): the drop's note
                    _ if self.state.snapshot_names().is_empty() => "snapshots: none".to_string(),
                    _ => format!("snapshots: {}", self.state.snapshot_names().join(", ")),
                }));
            }
            Err(e) => self.notes.error = Some(format!("{}: {e}", v.trim())),
        }
        Some(true)
    }
}

// ---- STRIABINSORTMORE (LEDGER SR9240): a click on the bin's header cycles its order (named tail block) ----
// The header is painted only on a FREE slot (timeline_core view's `bin_top`), so it steals no source row; a click there is
// the Sort button's word, bare `bin-sort`, through [`Face::verb`]: the next order, ascending, no undo step, not dirty.

// STRIAFACEBINB (LEDGER SR1310): this block's fns moved to timeline_core::face (face/bin.rs); `Face::bin_input` hands it the face's facts and `Face::binned` performs its answer.
// ---- STRIACLIPOFFKERNEL (LEDGER SR9245): one playing view per edit for the play step and the meters (named tail block) ----
// While a clip is off, the play step and the meters render `Timeline::playing` (THE one playing view) from a copy the
// face keeps, rebuilt only when the editor's settled-edit count (`EditorState::edits`) moves; with no clip off they
// render the timeline itself (no copy). `render`'s own `playing()` then borrows (the cached view has no clip off).

/// STRIACLIPOFFKERNEL: the timeline the play step and the meters render (see the block head); `views` counts rebuilds.
fn programme<'a>(cache: &'a mut Option<(u64, Timeline)>, views: &mut u64, st: &'a EditorState) -> &'a Timeline {
    if !st.timeline.tracks.iter().any(|t| t.clips.iter().any(|c| c.off)) {
        return &st.timeline;
    }
    if cache.as_ref().map(|c| c.0) != Some(st.edits()) {
        *cache = Some((st.edits(), st.timeline.playing().into_owned()));
        *views += 1;
    }
    match cache {
        Some((_, tl)) => tl,
        None => &st.timeline,
    }
}

impl Face {
    /// STRIACLIPOFFKERNEL: how many times the play step / meters rebuilt their cached playing view.
    pub fn playing_views(&self) -> u64 {
        self.play.views
    }
}
// ---- STRIAPLAYLOOP (LEDGER SR9253): the play loop word and its wrap (named tail block) ----
// `loop` (VERBS, the transport's Loop button) toggles [`Face::looping`]: a view word, no undo step, not dirty, the note
// `loop: on` / `loop: off`. While on, a forward play (`play_tick`, rate > 0) renders up to the out mark (min the end; the
// end when unset) and its ONE stop line wraps to the in mark (or 0) instead of stopping; the re-entered tick finds the
// playhead off where the last render ended and takes the seek-while-playing road (meters reset, ring flush, the same
// device), never a second feed. Rule: a playhead at or past the out mark when play starts wraps at once to the in mark.
// A range with start >= stop (an in mark at or past the end) does not loop: play stops as before. Reverse play never
// loops. Owed: NLE-PLAY-LOOP-KERNEL, -REVERSE, -KEY, -PAINT, -GAPLESS.

impl Face {
    /// STRIAPLAYLOOP: the `loop` word toggles the loop and names it on the note; `None` for any other word.
    fn loop_word(&mut self, v: &str) -> Option<bool> {
        if v != "loop" {
            return None;
        }
        self.looping = !self.looping;
        self.notes.error = None;
        self.notes.set(Some(if self.looping { "loop: on" } else { "loop: off" }.to_string()));
        Some(true)
    }
    /// STRIAPLAYLOOP: the loop is on.
    pub fn looping(&self) -> bool {
        self.looping
    }
    /// STRIAPLAYLOOP: the loop range `(start, stop)`: the in mark (or 0) and the out mark (min the end; the end when unset),
    /// each mark read alone.
    fn loop_range(&self) -> (i64, i64) {
        let end = self.state.timeline.end();
        let (a, b) = self.state.timeline.marks;
        (a.unwrap_or(0).max(0), b.map_or(end, |b| b.min(end)))
    }
    /// STRIAPLAYLOOP: where a forward played render stops: the loop's stop while looping, else the timeline's end.
    fn play_stop(&self) -> i64 {
        if self.rate <= 0 { return if self.looping && self.loop_range().0 < self.loop_range().1 { self.loop_range().0.min(self.state.playhead) } else { 0 }; } // STRIAPLAYLOOPMORE (SR9266): the reverse clamp: the loop start (min the playhead) while looping over a non-empty range, else 0
        if self.looping { self.loop_range().1 } else { self.state.timeline.end() }
    }
    /// STRIAPLAYLOOP: at the play stop line: when looping over a non-empty range, seek to its start and say so (the caller
    /// re-enters `play_tick` there); false otherwise (play stops as before).
    fn loop_wrap(&mut self) -> bool {
        if !self.looping {
            return false;
        }
        let (start, stop) = self.loop_range();
        if start >= stop {
            return false;
        }
        self.state.seek(if self.rate > 0 { start } else { stop - 1 }); // STRIAPLAYLOOPMORE (SR9266): reverse wraps to the loop's last frame
        true
    }
}

// ---- STRIACLIPONKERNEL (LEDGER SR9264): the paint's preview reads the one playing view (named tail block) ----
// The paint (no live drag) previews from a video-only copy of `programme` (THE cached playing view), rebuilt only when
// `EditorState::edits` moves, instead of copying the whole timeline on every paint; a live drag's state is a fresh
// `EditorState` whose count collides with the face's, so it keeps `preview`. Same bytes: `programme` is `playing()` of the
// timeline in both of its branches, then the same video retain and the same render. A direct write to the pub
// `timeline` after a paint shows a stale preview until the next edit (edit through the undo road, as `programme`).

/// STRIACLIPONKERNEL: the frame tick `t` shows over `video`, a timeline holding only video tracks and no clip off (the
/// paint's road after its cached copy; SR10142: `frame_in` with the proxy on, as `preview`). `None` when it has no track or nothing sizes a frame there.
pub fn preview_in(video: &Timeline, sources: &Sources, t: i64) -> Result<Option<Still>, RenderError> {
    frame_in(video, sources, t, true) // STRIAPROXYSAVEFRAME (SR10142): the one render-a-tick body (file tail), the preview's proxy on
}

/// STRIACLIPONKERNEL: the video-only playing view the paint previews (see the block head); `video_views` counts rebuilds.
/// STRIADRAGPREVIEWCOST (SR9282): `drag` is the live drag and its shown state; the key is `st`'s edits plus the drag's
/// [`drag_key`], so a drag rebuilds the view once per change of the drag, not per paint.
fn preview_programme<'a>(cache: &mut Option<(u64, Timeline)>, views: &mut u64, video: &'a mut Option<(u64, Option<DragKey>, Timeline)>, video_views: &mut u64, st: &EditorState, drag: Option<(&Drag, &EditorState)>) -> &'a Timeline {
    let key = (st.edits(), drag.map(|(d, _)| drag_key(d, st)));
    if video.as_ref().map(|c| (c.0, &c.1)) != Some((key.0, &key.1)) {
        let mut v = match drag {
            Some((_, shown)) => shown.timeline.playing().into_owned(),
            None => programme(cache, views, st).clone(),
        };
        v.tracks.retain(|tr| tr.kind == Kind::Video);
        *video = Some((key.0, key.1, v));
        *video_views += 1;
    }
    &video.as_ref().expect("set above").2
}

impl Face {
    /// STRIACLIPONKERNEL: how many times the paint rebuilt its cached video-only playing view.
    pub fn preview_views(&self) -> u64 {
        self.play.video_views
    }
}

// ---- STRIAEXTENDKEYS (LEDGER SR9270): the Ctrl+Alt chords of the ripple extend words (named tail block) ----
// `Ctrl+Alt+y` fires `extend-in-ripple`, `Ctrl+Alt+Shift+Y` `extend-out-ripple` (the GTK surface's BrowserKey spelling:
// Ctrl+ Alt+ Shift+ Meta+ then the keyval name). `toptail_key` names both words, so `Face::key` hands them to `Face::verb`
// and on to timeline_core's ONE dispatch (`EditorState::verb` -> `extend_verb` -> `extend(edge, true)`): one commit, a
// refusal reads `<word>: <EditError>`. AppKit sends these chords as plain text (owed: NLE-EXTEND-RIPPLE-KEYS-MAC).
// ---- STRIAPLAYLOOPMORE (LEDGER SR9266): the loop chord and the reverse wrap (named tail block) ----
// `Alt+p` (a KEYS row, its HELP phrase "loop play between the marks on / off") fires the VERBS word `loop` through
// `Face::verb` (the parent's `loop_word`). A reverse / shuttle-back play (rate <= 0) never enters `play_tick`: `tick` asks
// the parent's `loop_wrap` before the reverse stop line, which for rate <= 0 seeks to the loop's last frame (the out mark
// - 1; the out mark is exclusive, a forward loop never shows it); the reverse nudge is clamped by the parent's `play_stop`
// (its reverse branch: the loop start, min the playhead) so a shuttle-back lands ON the in mark, never below it. Reverse is
// silent (`sync_audio` keeps the device paused unless rate == 1), so its seek road is `EditorState::seek` alone. Rule: a
// reverse play started at or below the in mark wraps at once to the out mark - 1; one started past the out mark plays back
// into the range. Loop off or an empty range: every reverse line behaves as before. No new fn: both are branches of the
// parent's fns. Owed: NLE-PLAY-LOOP-KERNEL, -PAINT, -GAPLESS, NLE-PLAY-LOOP-KEY-MAC (whether AppKit sends `Alt+p` as a key).
// ---- STRIASNAPSHOTPICK (LEDGER SR9273): the note names the version a bare keep / restore chose (named tail block) ----

impl Face {
    /// STRIASNAPSHOTPICK: the typed name, else the newest kept name (a bare keep pushes its `snap-N` last; a restore keeps
    /// the store's order, so the newest is the one it put back).
    fn snapshot_shown(&self, name: &str) -> String {
        if !name.is_empty() {
            return name.to_string();
        }
        self.state.snapshot_newest().map(|n| n.to_string()).unwrap_or_default() // STRIASNAPSHOTNEWESTONE (SR10166): the one newest rule (SR10143's snapshot_newest)
    }
}
// ---- STRIADRAGPREVIEWCOST (LEDGER SR9282): the drag's preview reads the one cached view (named tail block) ----
// A live drag's shown state is a fresh `EditorState` (its edit count collides with the face's), so the one cached
// video-only view (`preview_programme`) is keyed on the drag itself too: the `Drag` with its pixel-only fields
// normalised plus the selection and set `Drag::shown` copies and `Drag::finish` reads, and for a Source drag the loaded source (view's `shown_source`, SR10038). One view per change of the drag.

/// STRIADRAGPREVIEWCOST: the drag's part of the preview key (None in the key: no shown drag).
type DragKey = (Drag, Option<(usize, usize)>, Vec<(usize, usize)>, Option<timeline_core::editor::SourceMon>); // STRIADRAGPREVIEWSOURCE (SR10038): the loaded source as `shown` copies it (file tail)

/// STRIADRAGPREVIEWCOST: the key of `d`'s preview over `st`: a pointer move that leaves the delta and the row is the same key.
fn drag_key(d: &Drag, st: &EditorState) -> DragKey {
    (Drag { at: d.origin, guide: None, ..*d }, st.selection, st.set.clone(), view::shown_source(d, st)) // STRIADRAGPREVIEWSOURCE (SR10038): a source change mid source drag is a new key (file tail)
}
// ---- STRIAPLAYAROUND (LEDGER SR9278): the bounded play-around and its return (named tail block) ----
// `play-around` (VERBS, the transport's Around button) plays from AROUND_SECS before the playhead to AROUND_SECS after it
// (clamped to 0 and the programme end) on THE play road (`Face::tick` / `play_tick`, whose stop lines read `play_end`), then
// stops with the playhead put back where it was. A view word: no undo step, the document not dirtied. The note reads
// `play-around: <from tc> .. <to tc>` (`edl::timecode`; the `to` tick is the exclusive bound). Pressing play or the stop key
// clears the bound (play pauses where it is); a seek (no common hook: seen at the next tick as a playhead other than the one
// the last bounded tick left) or a rate change drops it and play goes on unbounded. The word again during a run re-centres
// on the same return tick. Owed: NLE-PLAY-AROUND-KERNEL, NLE-PLAY-AROUND-KEY, NLE-PLAY-AROUND-LEN, NLE-PLAY-AROUND-REVERSE.

/// STRIAPLAYAROUND (SR9278): the pre-roll and the post-roll of `play-around`, in seconds.
pub const AROUND_SECS: i64 = 2;

/// STRIAPLAYAROUND (SR9278): a running play-around: the exclusive tick play stops at, the tick the playhead goes back to,
/// and the playhead the last bounded tick left (a different one at the next tick was sought).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Around {
    stop_at: i64,
    return_to: i64,
    expect: i64, loop_from: Option<i64>, // STRIAPLAYMARKSLOOP (SR9328): Some(the range start) while `loop-marks` repeats; the settle restarts there (file tail)
}

impl Face {
    /// STRIAPLAYAROUND: the `play-around` word; `None` for any other word.
    fn around_word(&mut self, v: &str) -> Option<bool> {
        if around_len(v, 1).is_none() { // STRIAPLAYAROUNDFRAMES (SR9445): the gate reads the word only; STRIAPLAYAROUNDLEN (SR9395): the bare word or `play-around <secs>` (file tail)
            return None;
        }
        let fps = self.state.timeline.fps().unwrap_or(25).max(1); if self.state.timeline.fps().is_none() && v.contains(':') { self.notes.error = Some(around_no_tc(v)); return Some(true); } // STRIAPLAYAROUNDTC (SR9465): a timecode needs a whole frame rate (file tail)
        let (pre, post) = match around_len(v, fps) { Some(Ok(s)) => s, Some(Err(e)) => { self.notes.error = Some(e); return Some(true); } None => return None }; let (pre, post) = (around_ticks(pre, fps), around_ticks(post, fps)); if pre + post == 0 { self.notes.error = Some(around_short(v, fps)); return Some(true); } // STRIAPLAYAROUNDFRAC (SR9426): tenths to the nearest tick, a half up; under one frame both sides refuses (file tail); STRIAPLAYAROUNDASYM (SR9414): the pre- and post-roll; STRIAPLAYAROUNDLEN (SR9395): the length from the word; a bad one refuses and starts nothing (file tail)
        let at = self.around.map_or(self.state.playhead, |a| a.return_to);
        let (from, to) = ((at - pre).max(0), (at + post).min(self.state.timeline.end())); // STRIAPLAYAROUNDASYM (SR9414): each side its own length (file tail)
        if from >= to {
            self.notes.error = Some(format!("play-around: nothing to play around tick {at}"));
            return Some(true);
        }
        self.around_start(from, to, at); // STRIAPLAYMARKS (SR9313): the one start of the bound (file tail)
        self.notes.set(Some(format!("play-around: {} .. {}", timeline_core::edl::timecode(from, fps), timeline_core::edl::timecode(to, fps))));
        Some(true)
    }
    /// STRIAPLAYAROUND: at a tick, before the play step: a changed rate or a playhead moved since the last bounded tick drops
    /// the bound (the return is cancelled; play goes on unbounded).
    fn around_watch(&mut self) {
        if self.around.is_some_and(|a| self.rate != 1 || self.state.playhead != a.expect) {
            self.around = None;
        }
    }
    /// STRIAPLAYAROUND: after a tick: still playing, the bound remembers the playhead; stopped, the playhead goes back and the
    /// bound is cleared.
    fn around_settle(&mut self) {
        let Some(a) = self.around.as_mut() else { return };
        if self.playing {
            a.expect = self.state.playhead;
            return;
        }
        let back = a.return_to; if self.marks_loop_again() { return; } // STRIAPLAYMARKSLOOP (SR9328): a looping bound restarts at its start instead of returning (file tail)
        self.around = None;
        self.state.seek(back);
    }
    /// STRIAPLAYAROUND: the exclusive tick forward play stops at: the bound's (never past the programme end), else the end.
    fn play_end(&self) -> i64 {
        let end = self.state.timeline.end();
        self.around.map_or(end, |a| a.stop_at.min(end))
    }
    /// STRIAPLAYAROUND: the running play-around as `(stop_at, return_to)`; `None` when none runs.
    pub fn around(&self) -> Option<(i64, i64)> {
        self.around.map(|a| (a.stop_at, a.return_to))
    }
}
// ---- STRIAGAINRANGE (LEDGER SR9284): a differing set names its range (named tail block) ----
// When the gains (or the fades) of NLE2c's set differ, `set_words`' differ text is computed by its two callers: the gain
// branch of `audio_line` prints `gain <lo>..<hi> dB on <n> clips`, `fades_words` prints `fade-in <lo..hi>, fade-out <lo..hi>
// on <n> clips`. `range_words` prints each span; a side whose values print the same prints once (`fade-out 2`), and two
// gains that round to one tenth print once too (honest at display precision).


#[cfg(test)]
mod striagainrange_tests {
    use super::*;
    use timeline_core::SourceId;

    #[test]
    fn striagainrange_range_words_and_lines() {
        let clip = |g: i32, fi: i64, fo: i64| Clip { gain_cdb: g, fade_in: fi, fade_out: fo, ..Clip::new(SourceId(0), 0, 10, 0) };
        let num = |v: i64| v.to_string();
        let (a, b, c) = (clip(100, 0, 2), clip(-300, 12, 2), clip(-150, 4, 2));
        assert_eq!(range_words(&[], |k: &Clip| k.fade_in, num), "");
        assert_eq!(range_words(&[a, b, c], |k| k.fade_in, num), "0..12");
        assert_eq!(range_words(&[a, b, c], |k| k.fade_out, num), "2", "an equal side prints once");
        assert_eq!(range_words(&[clip(100, 0, 0), clip(104, 0, 0)], |k| k.gain_cdb, |v| db_words(v).replace(" dB", "")), "+1.0", "rounding to one tenth prints once");
        assert_eq!(audio_line("gain-", &a, &[a, b, c]), "gain -3.0..+1.0 dB on 3 clips");
        assert_eq!(audio_line("gain", &b, &[clip(-600, 0, 0), clip(-150, 0, 0)]), "gain -6.0..-1.5 dB on 2 clips", "a negative-only range");
        assert_eq!(audio_line("fade-in", &a, &[a, b, c]), "fade-in 0..12, fade-out 2 on 3 clips");
        assert_eq!(audio_line("fade-out", &a, &[a, a]), "fade-in 0, fade-out 2 on 2 clips", "an equal set is unchanged");
        assert_eq!(audio_line("gain+", &a, &[a]), "gain +1.0 dB", "a one-clip line is unchanged");
    }
}
// ---- STRIAREPLACEKEYS (LEDGER SR9285): Alt+c fires `replace`, with its help row (named tail block) ----
#[cfg(test)]
mod striareplacekeys_tests {
    use super::*;

    /// B loaded at 3 by Alt+s (match frame on V1's B clip), then V1's A clip selected: Alt+c makes it B 3..13 at 0, ONE
    /// undo step, no message; the help row for `replace` lists Alt+c.
    #[test]
    fn striareplacekeys_alt_c_fires_replace() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        assert!(f.state.select(0, 1).is_ok());
        f.state.seek(13);
        assert!(f.on(&SMessage::BrowserKey("Alt+s".into())));
        assert_eq!(f.state.source.as_ref().map(|m| (m.src, m.at)), Some((timeline_core::SourceId(1), 3)));
        assert!(f.state.select(0, 0).is_ok());
        let depth = f.state.undo_depth();
        assert!(f.on(&SMessage::BrowserKey("Alt+c".into())));
        assert!(f.notes.error.is_none(), "{:?}", f.notes.error);
        let c = f.state.timeline.tracks[0].clips[0];
        assert_eq!((c.src, c.src_in, c.src_out, c.at), (timeline_core::SourceId(1), 3, 13, 0));
        assert_eq!(f.state.undo_depth(), depth + 1);
        let rows = help_rows();
        assert!(rows.iter().any(|(keys, p)| *p == help_phrase("replace") && keys.split(" / ").any(|x| x == "Alt+c")));
        assert_ne!(help_phrase("replace"), "replace", "a phrase, not the word");
    }
}
// ---- STRIACLIPHEALMORE (LEDGER SR9281): the `through` view word and its count note (named tail block) ----
// `through` rides timeline_core's one dispatch (`EditorState::verb` -> `select_through`: every clip on a through edit selected
// through the one selection road, no commit, the document not dirtied); the face names the count on the note road
// (`through edits: <n> clips`, 0 when none, the selection then empty).
impl Face {
    /// STRIACLIPHEALMORE: the `through` word, its count on the note; `None` for any other word.
    fn through_word(&mut self, v: &str) -> Option<bool> {
        if v != "through" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(format!("through edits: {} clips", self.state.set.len())));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAGOTOSELECTION (LEDGER SR9288): the playhead to the selection and its note (named tail block) ----
// `goto-sel [end|next|prev]` (the bare word is a VERBS word, the transport's `Go Sel` button) goes through timeline_core's
// ONE verb dispatch (`EditorState::goto_selection`, THE one seek: no undo step, not dirty); a success is the face note
// `goto-sel: <HH:MM:SS:FF> (tick <t>)`, a refusal `goto-sel: <EditError>` in `last_error`, a bad word [`GOTO_SEL_USAGE`].

/// STRIAGOTOSELECTION (SR9288): the message of a `goto-sel` with a bad or extra word.
pub const GOTO_SEL_USAGE: &str = "goto-sel: usage: goto-sel [end|next|prev]";

impl Face {
    /// STRIAGOTOSELECTION: a `goto-sel` word through the one seek, the tick as timecode on the note; `None` for any other word.
    fn goto_sel_word(&mut self, v: &str) -> Option<bool> {
        let Some(how) = timeline_core::editor::goto_sel_words(v)? else {
            self.notes.error = Some(String::from(GOTO_SEL_USAGE));
            return Some(true);
        };
        match self.state.goto_selection(how) {
            Ok(t) => {
                self.notes.error = None;
                self.notes.set(Some(match self.state.timeline.fps() {
                    Some(fps) => format!("goto-sel: {} (tick {t})", timeline_core::edl::timecode(t, fps)),
                    None => format!("goto-sel: tick {t}"),
                }));
            }
            Err(e) => self.notes.error = Some(format!("goto-sel: {e}")),
        }
        Some(true)
    }
}

// ---- STRIADRAGSHOWNCOST (LEDGER SR9293): the drag's shown state built once per change (named tail block) ----
// `Drag::shown` clones the whole timeline and re-runs the drag's commit; the paint road called it on every paint of a
// live drag (twice per split repaint). The face keeps the state it built in ONE slot beside the drag, keyed on the edit
// count, SR9282's `drag_key` and, for a marquee only, its pointer (its commit reads the rectangle `drag_key` normalises).
// Playhead and zoom are only copied (then clamped by `settle`'s seek) by `shown`, so each read refreshes them the same
// way. The slot is dropped at the first paint with no drag. timeline_core `Drag::shown` is unchanged.

// fold: DRAG-SHOWN-TWO (seat ruling owed): SR936 STRIAPERFDRAGSHOWN already keeps the drag's shown state in ONE
// slot (timeline_core view `DragShown`, which also carries the crop and placement drags); this branch's second slot
// (its DragShown, drag_shown, shown_builds) is not folded in, and paint_role keeps SR936's read.
// SR10228: SR936's slot now skips the rebuild on a seek or a same-delta pointer move for the drags whose preview reads
// neither (timeline_core view.rs `Drag::shown_playhead_free`), so this block's test holds on that one slot.

impl Face {
    /// STRIADRAGSHOWNCOST: how many times the paint built the live drag's shown state (fold: SR936's slot's `replays`).
    pub fn shown_builds(&self) -> u64 {
        self.drag_shown.replays
    }
}

// ---- STRIAPLAYAROUNDMORE (LEDGER SR9294): play-around's optional length and its key (named tail block) ----
// `play-around <seconds>` (a whole number 1 to AROUND_MAX_SECS) plays that many seconds each side of the playhead instead
// of AROUND_SECS, through the one word fn (`Face::around_word`); the bare word is unchanged. Any other length (0, past the
// cap, a sign, not digits, a second argument) is refused by name on the message row and leaves a running play-around and
// the playhead as they are. KEYS `Alt+a` (GTK's name: Alt held fires no text) fires the bare word through `Face::key`'s
// VERBS road; HELP carries its phrase. Owed: NLE-PLAY-AROUND-KEY-APPKIT (AppKit sends no Option chord to the face).

// fold: AROUND_MAX_SECS / around_len are STRIAPLAYAROUNDLEN's (SR9395, the later copy of the same rule; its refusal
// text), kept ONCE.
// ---- STRIATRACKHEIGHT (LEDGER SR9290): the row height view words (named tail block) ----
// `rows-` / `rows+` / `rows0` (VERBS, three transport buttons before help) step the face's `row_step` on timeline_core view's
// `ROW_LADDER` (24 / 40 / 64 px; clamped at the ends, no error). View state only: no `EditorState::verb`, no commit, the
// timeline untouched (not dirty). `Face::layout` applies it through `Layout::with_rows`, so every click, press, hover, drag
// and paint reads the same row height; at the default the layout and every golden are unchanged.

impl Face {
    /// STRIATRACKHEIGHT: the row height this face shows (px).
    pub fn row_h(&self) -> u32 {
        view::ROW_LADDER[self.core.row_step.min(view::ROW_LADDER.len() - 1)]
    }
}

#[cfg(test)]
mod striatrackheight_tests {
    use super::*;

    fn face() -> Face {
        let (tl, src) = synth_fixture();
        Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
    }

    /// The three words step 40 -> 64 (clamped) -> 24 (clamped) -> 40 with no undo step, no dirt and no error; a click reads
    /// the tall layout; the default paint is byte-identical after a round trip.
    #[test]
    fn striatrackheight_words_are_view_only() {
        let mut f = face();
        let before = f.paint();
        assert_eq!(f.row_h(), ROW_H);
        assert!(f.verb("rows+"));
        assert!(f.verb("rows+"));
        assert_eq!(f.row_h(), 64);
        assert_eq!((f.layout().row_h, f.layout().tracks_y), (64, 32));
        let (x, y) = f.layout().point(0, 12);
        assert_eq!(Layout::of(320, 160, &f.state).hit(&f.state.timeline, x, y), Hit::Ruler(12), "the default layout has the ruler there");
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.selection, f.state.playhead), (Some((0, 1)), 12));
        for _ in 0..3 {
            assert!(f.verb("rows-"));
        }
        assert_eq!(f.row_h(), 24);
        assert!(f.verb("rows0"));
        assert_eq!(f.row_h(), ROW_H);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        f.state.deselect();
        f.state.seek(0);
        assert_eq!(f.paint(), before, "the default paint is unchanged");
        println!("striatrackheight: rows+ x2 -> 64, rows- x3 -> 24, rows0 -> {}", f.row_h());
    }

    /// The three words are VERBS, in order, immediately before `help` (the last).
    #[test]
    fn striatrackheight_verbs_before_help() {
        let n = VERBS.len();
        assert_eq!(VERBS.iter().position(|v| *v == "rows-").map(|k| &VERBS[k..k + 3]), Some(&["rows-", "rows+", "rows0"][..])); assert_eq!(VERBS[n - 1], "help"); // STRIATRACKHEIGHTSCROLL (SR9356): found by position (the scroll words now sit before help)
    }
}
// ---- STRIASELECTTRANSITIONS (LEDGER SR9291): the transition step words and their note (named tail block) ----
// `transition-next` / `transition-prev` (VERBS, two transport buttons) go through timeline_core's ONE verb dispatch
// (`EditorState::step_transition`: the one transition selection, the playhead at its cut, no undo step, not dirty); a
// success is the face note `transition: <D|Wnnn>[ from black| to black] <timecode> (<n> ticks) on <V|A><n>`, a refusal
// `<word>: <EditError>` in `last_error` (none on the timeline: `no transition on the timeline`).

impl Face {
    /// STRIASELECTTRANSITIONS: a transition step word through the one dispatch, the pick on the note; `None` for any other word.
    fn transition_seek_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "transition-next" | "transition-prev" | "transition-first" | "transition-last") { // STRIATRANSITIONSTEPMORE (SR9310): the edge words write the same note
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoTransition)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.transition_seek_line());
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
    /// The selected transition's kind, length and track as the note's text; `None` with none selected.
    fn transition_seek_line(&self) -> Option<String> {
        timeline_core::face::notes::transition_seek_line(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIATHROUGHMARK (LEDGER SR9299): the `through-marks` view word and its note (named tail block) ----
// `through-marks` (VERBS, the transport's `Thru Marks` button) toggles the face's flag that `paint_role` hands the painter
// through `Layout::with_through_marks`: on, timeline_core's `paint_in` draws a dashed amber tick on every cut where
// `Timeline::through` holds (what a bare `heal` would join). A view word: no `EditorState` call, so no undo step, and the
// timeline is untouched (`dirty` unchanged). The note reads `through marks: on` / `through marks: off`.

impl Face {
    /// STRIATHROUGHMARK (SR9299): `through-marks` toggles the through edits' marks and notes the new state; `None` for any
    /// other word.
    fn through_marks_word(&mut self, v: &str) -> Option<bool> {
        if v != "through-marks" {
            return None;
        }
        self.through_marks = !self.through_marks;
        self.notes.error = None;
        self.notes.set(Some(format!("through marks: {}", if self.through_marks { "on" } else { "off" })));
        Some(true)
    }
}
// ---- STRIASELECTSHORT (LEDGER SR9296): the flash-frame view words and their note (named tail block) ----
// `select-short <len>` / `select-gaps-short <len>` (typed words) go through timeline_core's ONE verb dispatch (view
// words: no undo step, not dirty); a success is the face note `select-short: <n> clip(s) shorter than <len>` or
// `select-gaps-short: <len>-tick gap at <start> on <track>` (the gap at the playhead the word moved to); a refusal reads
// `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIASELECTSHORT: a flash-frame word through the one dispatch, its result on the note; `None` for any other word.
    fn short_word(&mut self, v: &str) -> Option<bool> {
        let mut w = v.split_ascii_whitespace();
        let word = w.next()?;
        if !matches!(word, "select-short" | "select-gaps-short") {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoShort)) {
            Ok(()) => {
                let n = w.next().and_then(|len| self.state.short_len(len).ok()).unwrap_or(0);
                let tl = &self.state.timeline;
                self.notes.error = None;
                self.notes.set(Some(if word == "select-short" {
                    let k = self.state.set.len();
                    format!("select-short: {k} clip{} shorter than {n}", if k == 1 { "" } else { "s" })
                } else {
                    match tl.gap_shorter_from(self.state.playhead - 1, n) {
                        Some((t, start, len)) => format!("select-gaps-short: {len}-tick gap at {start} on {}", tl.track_label(t)),
                        None => format!("select-gaps-short: at {}", self.state.playhead),
                    }
                }));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIASWAPSYNCKEYS (LEDGER SR9297): the sync swap chords take the key road to `Face::verb` (named tail block) ----
// STRIAFACECORE (LEDGER SR1304): `swap_sync_key` lives in timeline_core::face, read by its `route` (the key road)
// ---- STRIADURATIONFACE (LEDGER SR9302): the duration words and the length note (named tail block) ----
// Bare `duration` (typed) is a READ: the note reads timeline_core's `EditorState::duration_note` (`duration: <ticks>
// (<timecode>)` for one clip, `duration: <lo>..<hi> on <n> clips` for a set); no dispatch, no commit, no dirty. `duration
// <n> [ripple]` and the transport's `duration-` / `duration+` go through THE one dispatch (`EditorState::verb`, one commit)
// and on success the note names the new length; a refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIADURATIONFACE: a duration word, its length on the note; `None` for any other word.
    fn duration_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "duration" | "duration-" | "duration+") {
            return None;
        }
        let r = if v.trim() == "duration" { Ok(()) } else { self.state.verb(v).unwrap_or(Err(EditError::NoClip)) };
        match r.and_then(|()| self.state.duration_note().ok_or(EditError::NoClip)) {
            Ok(n) => {
                self.notes.error = None;
                self.notes.set(Some(n));
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIAGOTOEDIT (LEDGER SR9305): the playhead to the last edit and its note (named tail block) ----
// `goto-edit` (a VERBS word, the transport's `Go Edit` button) goes through timeline_core's `EditorState::goto_edit`
// (THE one seek: no undo step, not dirty); a success is the face note `goto-edit: <HH:MM:SS:FF> (tick <t>)`
// (`goto-edit: tick <t>` without a frame rate), a refusal `goto-edit: <EditError>` in `last_error`.

impl Face {
    /// STRIAGOTOEDIT: the `goto-edit` word through the one seek, the tick as timecode on the note; `None` for any other word.
    fn goto_edit_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-edit" {
            return None;
        }
        let r = self.state.goto_edit();
        self.goto_note("goto-edit", r)
    }
    /// STRIAGOTOEDIT / STRIAGOTOREDO (SR9326 lift): THE note both goto words write: `<word>: <HH:MM:SS:FF> (tick <t>)`
    /// (`<word>: tick <t>` without a frame rate), a refusal `<word>: <EditError>` in `last_error`.
    fn goto_note(&mut self, word: &str, r: Result<i64, EditError>) -> Option<bool> {
        match timeline_core::face::notes::goto_said(&self.state.timeline, word, r) { // STRIAFACENOTES (SR1321): timeline_core::face's text
            Said::Note(n) => {
                self.notes.error = None;
                self.notes.set(Some(n));
            }
            Said::Error(e) => self.notes.error = Some(e),
        }
        Some(true)
    }
}

// ---- STRIAPLAYMARKS (LEDGER SR9313): play the marked range once on the one play-around bound (named tail block) ----
// `play-marks` (VERBS, the transport's Play Marks button) plays from the in mark (or 0) to the out mark (or the programme
// end) on THE play road through the parent's ONE bound (`Around`, `play_end`, `around_watch`, `around_settle`), with
// `return_to` = the stop tick: the play road stops AT `stop_at`, so the settle leaves the playhead at the out mark. A view
// word: no undo step, the document not dirtied. The note reads `play-marks: <from tc> .. <to tc>`, and names the whole
// programme when neither mark is set. Play, the stop key, a seek or a rate change cancel it as they cancel play-around.
// Owed: NLE-PLAY-MARKS-KERNEL, NLE-PLAY-MARKS-KEY, NLE-PLAY-MARKS-LOOP.

impl Face {
    /// STRIAPLAYMARKS: THE start of a bounded play (both `play-around` and `play-marks`): the playhead to `from`, the bound
    /// set to stop at `to` and go back to `back`, play forward at rate 1 with the device following.
    fn around_start(&mut self, from: i64, to: i64, back: i64) {
        self.state.seek(from);
        self.around = Some(Around { stop_at: to, return_to: back, expect: self.state.playhead, loop_from: None });
        self.playing = true;
        self.rate = 1;
        self.play.shown = None;
        self.sync_audio();
    }
    /// STRIAPLAYMARKS: the `play-marks` word; `None` for any other word.
    fn marks_play_word(&mut self, v: &str) -> Option<bool> {
        if v != "play-marks" && v != "loop-marks" {
            return None;
        }
        let fps = self.state.timeline.fps().unwrap_or(25).max(1);
        let end = self.state.timeline.end();
        let (a, b) = self.state.timeline.marks;
        let (from, to) = (a.unwrap_or(0), b.unwrap_or(end).min(end));
        let tc = |t: i64| timeline_core::edl::timecode(t, fps);
        if from >= to {
            self.notes.error = Some(format!("{v}: nothing to play in {} .. {}", tc(from), tc(to)));
            return Some(true);
        }
        self.around_start(from, to, to); self.marks_loop_arm(v, from); // STRIAPLAYMARKSLOOP (SR9328): `loop-marks` arms the repeat on the same bound (file tail)
        let whole = if (a, b) == (None, None) { " (no marks: the whole programme)" } else { "" };
        self.notes.set(Some(format!("{v}: {} .. {}{whole}", tc(from), tc(to))));
        Some(true)
    }
}

// ---- STRIAGAPWORDSKEYS (LEDGER SR9307): the gap words' buttons, chords and note (named tail block) ----
// `gap-prev` / `gap-next` / `gap-select` / `gap-close` (VERBS, the transport's four buttons; `Alt+Shift+G` / `Alt+g` /
// `Ctrl+Alt+g` on GTK, KEYS) go through timeline_core's ONE verb dispatch (SR9289's words). A success is the face note
// `<word>: gap <start> - <end>` naming the span (`edl::timecode` when the time base is `1/fps`, else the bare tick): for
// `gap-close` the gap it closed (read before), else the gap under the playhead after (the marked gap, the gap stepped to).
// A refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIAGAPWORDSKEYS: a gap word through the one dispatch, its span on the note; `None` for any other word.
    fn gap_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "gap-prev" | "gap-next" | "gap-select" | "gap-close" | "gap-close-all" | "gap-close-tracks" | "gap-close-sync") { // STRIAGAPSHORTEST (SR9499): `gap-shortest` too, the word as the parameter; STRIAGAPLONGEST (SR9476): `gap-longest` through the gap words' one dispatch (file tail)
            return None;
        }
        let before = self.state.gap_here(); let n = self.state.gap_count(); let (gn, gm) = self.state.gap_tally(); let sync = self.state.timeline.common_gaps(); let (sn, st) = (sync.len(), sync.iter().map(|(a, b)| b - a).sum::<i64>()); let mk = if v == "gap-close-sync" { self.state.timeline.common_gaps_markers() } else { Ok(0) }; // STRIAGAPCLOSESYNC (SR9375): the spans and ticks `gap-close-sync` will close (file tail); STRIAGAPCLOSETRACKS (SR9351): the gaps and tracks `gap-close-tracks` will close (file tail); STRIAGAPCLOSEALL (SR9329): the gaps `gap-close-all` will close (file tail); STRIAGAPSYNCMARKERS (SR9812): the markers the close moves, or the two that would share a tick (file tail)
        match self.state.verb(v).unwrap_or(Err(EditError::Gap)) {
            Ok(()) => {
                let span = if v == "gap-close" { before } else { self.state.gap_here() };
                let fps = self.state.timeline.fps();
                let at = |t: i64| gaps_at(fps, t); // STRIAGAPSNOTELEN (SR9454): the point-in-time rule, one fn (file tail)
                self.notes.error = None;
                self.notes.set(if v == "gap-close-sync" { Some(format!("{v}: {sn} span{} closed, {st} ticks{}", if sn == 1 { "" } else { "s" }, sync_markers_note(&mk))) } else if v == "gap-close-tracks" { Some(format!("{v}: {gn} gap{} closed on {gm} track{}", if gn == 1 { "" } else { "s" }, if gm == 1 { "" } else { "s" })) } else if v == "gap-close-all" { Some(format!("{v}: {n} gap{} closed", if n == 1 { "" } else { "s" })) } else { span.map(|(a, b)| format!("{v}: gap {} - {}", at(a), at(b))) }); // STRIAGAPCLOSETRACKS (SR9351): the gaps and tracks closed (file tail); STRIAGAPCLOSEALL (SR9329): the count closed (file tail); STRIAGAPCLOSESYNC (SR9375): the spans and ticks closed (file tail); STRIAGAPSYNCMARKERS (SR9812): `, <k> markers moved` when k > 0 (file tail)
            }
            Err(e) => self.notes.error = Some(self.link_split_text(v, e).unwrap_or_else(|| self.gap_sync_error(v, &e, &mk))), // STRIAGAPTRACKSLINK (SR9813): a LinkSplit refusal names the clip (file tail); STRIAGAPSYNCMARKERS (SR9812): the two markers that would share a tick, else `<word>: <EditError>` (file tail)
        }
        Some(true)
    }
}
// ---- STRIAUNDOCOUNT (LEDGER SR9311): undo / redo say where the history stands (named tail block) ----
// NLE-UNDO-STATUS. A bare `undo` / `redo` (button, typed word or key) whose stack is empty is refused by name on the
// message row (`undo: nothing to undo` / `redo: nothing to redo`, SR934's text) and nothing moves; otherwise it runs
// timeline_core's ONE dispatch and the face note reads `<word>: <n> back, <m> forward` (the two stacks' depths after the
// step). `undo <n>` / `redo <n>` are not taken here. A bare `undo` / `redo` that stepped then runs SR9196's `seq_follow` (fold3 r6).

impl Face {
    /// STRIAUNDOCOUNT: a bare undo / redo word (and SR9330's `undo-all` / `redo-all`), refused by name on an empty stack,
    /// else its depths on the note; a bare `undo` / `redo` that stepped then runs SR9196's `seq_follow` (fold3 r6: the one
    /// road for both rows, `sequndo_verb` is no longer reached); `None` for any other word.
    fn undo_count_word(&mut self, v: &str) -> Option<bool> {
        let (word, depth) = match v {
            "undo" | "undo-all" => (v, self.state.undo_depth()), // STRIAUNDOALL (SR9330): and the whole-stack word
            "redo" | "redo-all" => (v, self.state.redo_depth()), // STRIAUNDOALL (SR9330): and the whole-stack word
            _ => return None,
        };
        if depth == 0 {
            self.notes.error = Some(format!("{word}: nothing to {}", &word[..4])); // STRIAUNDOALL (SR9330): the stack's name (`undo-all: nothing to undo`)
            return Some(true);
        }
        let before = (word == "undo" || word == "redo").then(|| self.state.timeline.sources.clone()); // fold3 r6 (SR9311 x SR9196): the reels before the swap, for SR9196's follow; fold3 r7: taken for the two words that follow only, none for `undo-all` / `redo-all`
        if let Some(Err(e)) = self.state.verb(word) {
            self.notes.error = Some(timeline_core::editor::refusal_note(&word, &e)); // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
            return Some(true);
        }
        self.notes.error = None;
        self.notes.set(Some(format!("{word}: {}", self.depths_text()))); // STRIAUNDOSTATUSJUMP (SR9934): the depth words from ONE fn (file tail)
        if let Some(before) = before { self.seq_follow(&before, word); } // fold3 r6 (SR9311 x SR9196): STRIASEQRELINKUNDO's follow after the one step; its refusal rides `last_error`, the note keeps the depths
        Some(true)
    }
}
// ---- STRIAMATCHATTRSNOTE (LEDGER SR9314): the match-attrs note on the face's note road (named tail block) ----
// `match-attrs [gain|fades|opacity]` goes through timeline_core's ONE verb dispatch (one commit, none when unchanged); a
// success puts the text timeline_core writes (`EditorState::match_attrs_note`: `match-attrs: gain, fades, opacity onto 3
// clips`) on [`Face::note`], also when nothing changed; a refusal reads `<word>: <EditError>` in `last_error`, as before.

impl Face {
    /// STRIAMATCHATTRSNOTE: the `match-attrs` word through the one dispatch, its note on the note road; `None` for any other word.
    fn match_attrs_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v.split_ascii_whitespace().next(), Some("match-attrs" | "reset-attrs" | "attrs-copy" | "attrs-paste" | "attrs" | "select-same-attrs")) { // STRIASELECTSAMEATTRS (SR9480): the select word too; STRIAATTRSSHOW (SR9403): the values view word too; STRIAATTRSCLIP (SR9358): the attrs clipboard words too; STRIARESETATTRSNOTE (SR9331): `reset-attrs` too
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Match)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(self.state.match_attrs_note(v).or_else(|| self.state.reset_attrs_note(v)).or_else(|| self.state.attrs_clip_note(v)).or_else(|| self.select_same_note(v))); // STRIASELECTSAMEATTRS (SR9480): the count note (file tail); STRIAATTRSCLIP (SR9358): the copy / paste note (timeline_core tail); STRIARESETATTRSNOTE (SR9331): the reset note (timeline_core tail)
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIATRACKHEIGHTMORE (LEDGER SR9308): the row height chords (named tail block) ----
// `Ctrl+Alt+minus` / `Ctrl+Alt+equal` / `Ctrl+Alt+0` (KEYS, GTK's chord names) send SR9290's `rows-` / `rows+` / `rows0`: VERBS
// words, so `Face::key` hands them to `Face::verb` (view state only: no undo step, not dirty). The help names them (HELP).
// The clip label's place on a short row is timeline_core view's `Layout::label_baseline`.
// STRIATRACKHEIGHTFIT (LEDGER SR9332): `Labels::width` hands the view `TextStyle::width`, so a label a widget rises into moves to the columns it leaves.

#[cfg(test)]
mod striatrackheightmore_tests {
    use super::*;

    /// The chords step 40 -> 64 (clamped) -> 24 (clamped) -> 40 with no undo step and no dirt; as text they are not taken;
    /// each chord is in its word's help row with the word's phrase.
    #[test]
    fn striatrackheightmore_chords_step_the_rows() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let key = |f: &mut Face, k: &str| f.on(&SMessage::BrowserKey(k.into()));
        assert!(key(&mut f, "Ctrl+Alt+equal"));
        assert!(key(&mut f, "Ctrl+Alt+equal"));
        assert_eq!(f.row_h(), 64);
        for _ in 0..3 {
            assert!(key(&mut f, "Ctrl+Alt+minus"));
        }
        assert_eq!(f.row_h(), 24);
        assert!(key(&mut f, "Ctrl+Alt+0"));
        assert_eq!(f.row_h(), ROW_H);
        assert!(!f.on(&SMessage::BrowserText("Ctrl+Alt+0".into())), "a named chord is read from BrowserKey only");
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        let rows = help_rows();
        for (k, w) in [("Ctrl+Alt+minus", "rows-"), ("Ctrl+Alt+equal", "rows+"), ("Ctrl+Alt+0", "rows0")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        println!("striatrackheightmore: chords + + - - - 0 -> {} px, help rows named", f.row_h());
    }
}
// ---- STRIASOURCEUSED (LEDGER SR9316): `used [all]`, the clips that play the selection's source range (named tail block) ----
// A view word (no undo step, not dirty): timeline_core's `EditorState::used` selects every clip on every track whose
// source range overlaps the primary's (`used all`: every clip of its source) through the one selection road and keeps the
// primary. A success is the face note `used: <n> clips of <reel> overlap <in>..<out>` / `used all: <n> clips of <reel>`;
// a clip alone in its use says so and keeps the selection; nothing selected is `last_error` `used: no clip selected`;
// any other `used <x>` is the usage line.
impl Face {
}
// ---- STRIATRANSITIONSTEPMORE (LEDGER SR9310): the `transitions` note and the one transition kind label (named tail block) ----
// `transitions` (VERBS, a transport button) is a view word: it reads timeline_core's ONE order
// (`EditorState::transitions_in_order`) and writes the face note `transitions: <n> (<k> D, <k> Wnnn, ...)` (D first, then
// the wipes by code ascending), none: `transitions: none`. No undo step, not dirty. `transition_kind_label` is the
// `D` / `Wnnn` label (the step note's too), read from `timeline_core::edl::kind_code` (SR9883).


impl Face {
    /// The note's text: the total and each kind's count, D first, then the wipes by code ascending.
    pub fn transitions_line(&self) -> String {
        timeline_core::face::notes::transitions_line(&self.state) // STRIAFACENOTES (SR1321): timeline_core::face's
    }
}
// ---- STRIAMARKSNUDGE (LEDGER SR9312): the marks step words and their timecode note (named tail block) ----
// `in-` / `in+` / `out-` / `out+` / `marks-here` (VERBS, five transport buttons) go through timeline_core's ONE verb
// dispatch (`EditorState::step_mark` / `marks_here`, one commit each); a success is the face note `marks: <in> .. <out>`,
// each mark as `HH:MM:SS:FF` when the time base is `1/fps` (`Timeline::fps`), else the bare tick, an unset mark `unset`;
// a refusal reads `<word>: <EditError>` in `last_error`.

impl Face {
    /// STRIAMARKSNUDGE: a marks step word through the one dispatch, the marks on the note; `None` for any other word.
    fn marks_step_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "in-" | "in+" | "out-" | "out+" | "marks-here" | "in--" | "in++" | "out--" | "out++" | "marks-all" | "goto-in" | "goto-out") { // STRIAMARKSGOTO (SR9388): the playhead to an export mark; STRIAMARKSALL (SR9352): the whole-programme marks; STRIAMARKSNUDGETEN (SR9338): the ten-frame steps
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(marks_note(self.state.timeline.marks, self.state.timeline.fps()))); if v.starts_with("goto-") { self.notes.set(Some(goto_mark_note(v, self.state.timeline.marks, self.state.playhead, self.state.timeline.fps()))); } // STRIAMARKSGOTO (SR9388): the goto words note the tick (file tail)
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}


// ---- STRIAMARKSGOTO (LEDGER SR9388): the goto-mark words' note and the one mark text rule (named tail block) ----
// `goto-in` / `goto-out` (VERBS, the Go In / Go Out buttons) go through the parent's `marks_step_word` and timeline_core's
// `EditorState::goto_mark` (the one seek: no commit, not dirty); a success is the note `<word>: <tc>`, the playhead by
// [`mark_text`] (the rule `marks_note` uses, lifted here); a mark past the programme end seeks to the end and the note adds
// ` (the mark <tc> is past the programme end)`. An unset mark reads `<word>: that mark is not set` in `last_error`.


// ---- STRIAGOTOREDO (LEDGER SR9326): the playhead to where the next redo changes the timeline (named tail block) ----
// `goto-redo` (a VERBS word, the transport's `Go Redo` button) goes through timeline_core's `EditorState::goto_redo`
// (THE one seek: no undo step, not dirty) and writes the goto note through the parent's `goto_note`.

impl Face {
    /// STRIAGOTOREDO: the `goto-redo` word through the one seek, the tick on the shared goto note; `None` for any other word.
    fn goto_redo_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-redo" {
            return None;
        }
        let r = self.state.goto_redo();
        self.goto_note("goto-redo", r)
    }
}
// ---- STRIAPLAYMARKSLOOP (LEDGER SR9328): loop the marked range on the one play-around bound (named tail block) ----
// `loop-marks` (VERBS, the transport's Loop Marks button) is the parent's `marks_play_word` (the same range: the in mark or 0
// to the out mark or the end; the same refusal and note, worded `loop-marks: <tc> .. <tc>`) with ONE field armed on the
// parent's ONE bound: `Around.loop_from`. Every stop of a bounded play passes through `around_settle`; with the field set it
// restarts through the parent's `around_start` instead of the return. Play, the stop key, a seek or a rate change cancel it
// through the parent's lines (`around = None` / `around_watch`); `play-around` and `play-marks` build the bound with the
// field `None`, so they stay one-shot. A view word: no undo step, the document not dirtied.
// Owed: NLE-PLAY-MARKS-LOOP-KEY, NLE-PLAY-MARKS-LOOP-KERNEL, NLE-PLAY-MARKS-LOOP-PAINT.

impl Face {
    /// STRIAPLAYMARKSLOOP: after `marks_play_word` started the bound: the word `loop-marks` arms the repeat from `from`.
    fn marks_loop_arm(&mut self, v: &str, from: i64) {
        if v != "loop-marks" {
            return;
        }
        if let Some(a) = self.around.as_mut() {
            a.loop_from = Some(from);
        }
    }
    /// STRIAPLAYMARKSLOOP: at a stop of the bound (from `around_settle`): a looping bound whose start is still before its stop
    /// restarts there through `around_start` and is re-armed (true); anything else is the parent's return (false).
    fn marks_loop_again(&mut self) -> bool {
        let end = self.state.timeline.end();
        let Some(a) = self.around else { return false };
        let Some(from) = a.loop_from.filter(|&f| f < a.stop_at.min(end)) else { return false };
        self.around_start(from, a.stop_at, a.return_to);
        self.marks_loop_arm("loop-marks", from);
        true
    }
    /// STRIAPLAYMARKSLOOP: true while `loop-marks` repeats the marked range.
    pub fn marks_looping(&self) -> bool {
        self.around.is_some_and(|a| a.loop_from.is_some())
    }
}

// ---- STRIASOURCEUNUSED (LEDGER SR9334): `unused`, the reels no clip plays (named tail block) ----
// A view word (no undo step, not dirty, the selection kept): timeline_core's `Timeline::unused_sources` lists the sources
// no clip plays, in source order. The face note names at most four reels: `unused: 1 reel: <a>` / `unused: <n> reels:
// <a>, <b>, ..` (`, ..` past four), or `unused: every reel is used`; any `unused <x>` is the usage line.
impl Face {
}

// ---- STRIAGAPCLOSEALL (LEDGER SR9329): gap-close-all on the transport (named tail block) ----
// `gap-close-all` (VERBS, the transport's `Close Gaps` button; `Ctrl+Alt+7` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the parent
// `gap_word` (one word list, the one dispatch): every gap of the gap words' track closed in ONE undo step, the note
// `gap-close-all: <n> gaps closed` (`1 gap closed`), the count read before the close; a refusal reads
// `gap-close-all: <EditError>` in `last_error`. No new fn.
// ---- STRIAMARKSELECTIONNOTE (LEDGER SR9333): the mark words' span note (named tail block) ----
// NLE-MARK-SELECTION-NOTE. `mark-selection` / `mark-clip` still run through timeline_core's ONE verb dispatch
// (`EditorState::mark_selection` / `mark_clip`, one `set_marks` commit); a success, also one that left the marks as they
// were, is the face note `<word>: <in> .. <out>` naming the span the marks now hold; a refusal stays `<word>: <EditError>`
// in `last_error`, byte-identical to the fall-through.

impl Face {
    /// STRIAMARKSELECTIONNOTE: a mark span word through the one dispatch, the marks' span on the note; `None` for any
    /// other word.
    fn mark_span_note(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "mark-selection" | "mark-clip" | "mark-track") { // STRIAMARKTRACK (SR9353): and `mark-track`
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::mark_span_note(&self.state.timeline, v))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}

// ---- STRIAGOTOSAVED (LEDGER SR9344): the playhead to where the timeline differs from the saved one (named tail block) ----
// `goto-saved` (a VERBS word, the transport's `Go Saved` button) reads the face's saved timeline (the one `dirty` compares
// against: as last opened or saved) through ONE accessor, seeks to the parent's `Timeline::first_difference` against it
// through THE one seek (no undo step, not dirty) and writes the goto note through the parent's `goto_note`; an equal
// timeline refuses `goto-saved: nothing changed since the save` (`EditError::UnchangedSinceSave`).

impl Face {
    /// STRIAGOTOSAVED: the timeline as last opened or saved (the one [`Face::dirty`] compares against).
    fn saved_timeline(&self) -> &Timeline {
        &self.clean
    }
    /// STRIAGOTOSAVED: the `goto-saved` word through the one seek, the tick on the shared goto note; `None` for any other word.
    fn goto_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "goto-saved" {
            return None;
        }
        let r = match self.state.timeline.first_difference(self.saved_timeline()) {
            Some(t) => {
                self.state.seek(t);
                Ok(self.state.playhead)
            }
            None => Err(EditError::UnchangedSinceSave),
        };
        self.goto_note("goto-saved", r)
    }
}
// ---- STRIAMARKERSNOTE (LEDGER SR9342): the `markers` word's note (named tail block) ----
// `markers` (the Markers ? button) is a view word: the face places timeline_core's `EditorState::markers_note` (`markers: 2,
// previous <tc>, next <tc>`, `markers: none`) on the note slot; no dispatch, no commit (no undo step, not dirty).

impl Face {
}
// ---- STRIALOOPMARKSPAINT (LEDGER SR9349): the loop on the message row (named tail block) ----
// While `loop-marks` repeats (the parent's `Around.loop_from` set), the message row's idle text reads `loop: <in tc> .. <out tc>`:
// one link of `message_text`'s ONE chain, after the error, the note and the export line, before the reel line. The start
// note is dropped on the next taken input; this line stays until play, stop, a seek or a rate change ends the loop. `None`
// when not looping, so every message line outside a loop (and every labels-off golden) is byte-identical.
// NLE-PLAY-MARKS-LOOP-RULER (a loop badge on the ruler's marked span) BUILT by STRIAPLAYMARKSLOOPRULER SR9874 (file tail).

impl Face {
    /// STRIALOOPMARKSPAINT: `loop: <in tc> .. <out tc>` while `loop-marks` repeats; `None` otherwise.
    pub fn marks_loop_line(&self) -> Option<String> {
        let (from, to) = self.marks_loop_span()?; // STRIAPLAYMARKSLOOPRULER (SR9874): the one span rule (file tail)
        let fps = self.state.timeline.fps().unwrap_or(25).max(1);
        Some(format!("loop: {} .. {}", timeline_core::edl::timecode(from, fps), timeline_core::edl::timecode(to, fps)))
    }
}
// ---- STRIACLIPCENTERMORE (LEDGER SR9346): the clip-center note (named tail block) ----
// `clip-center` runs through timeline_core's ONE verb dispatch (`EditorState::center_selected`: a set moves whole by the
// primary's delta through `move_set`, a single clip through `move_selected`, one commit); a success is the face note
// `clip-center: <tc>` naming the primary clip's new start (already centered: its unchanged start); a refusal reads
// `clip-center: <EditError>` in `last_error`, byte-identical to the fall-through of `Face::verb`.

impl Face {
    /// STRIACLIPCENTERMORE: the `clip-center` word through the one dispatch, its new start on the note; `None` for any
    /// other word.
    fn center_word(&mut self, v: &str) -> Option<bool> {
        if v != "clip-center" && v != "clip-center-marks" { // STRIACLIPCENTERMARKS (SR9390): the marks word notes through this fn too
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Center)) {
            Ok(()) => {
                self.notes.error = None;
                if let Some(c) = self.state.selected() {
                    self.notes.set(Some(format!("{v}: {}", center_tc(&self.state.timeline, c.at)))); // STRIACLIPCENTERMARKS (SR9390): the note carries the word pressed
                }
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}

/// STRIACLIPCENTERMORE: tick `t` as the message row words it: `HH:MM:SS:FF`, or the tick when the time base is not an
/// integer fps. The fold swaps this for `timeline_core::editor::jump_tc` (SR9303), the same rule (owed NLE-CLIP-CENTER-TC).
fn center_tc(tl: &Timeline, t: i64) -> String {
    timeline_core::editor::jump_tc(tl, t) // STRIAMARKSELNOTETC (SR9817): the fold swap done, THE tc rule (timeline_core editor.rs)
}
// ---- STRIAUNDOSAVED (LEDGER SR9347): undo-saved walks the undo stack back to the saved timeline (named tail block) ----
// NLE-UNDO-TO-SAVED. The saved timeline is the face's (`clean`, the one `dirty` compares against). A clean document is
// refused (`undo-saved: nothing changed since the save`), so is one whose undo stack does not hold the saved timeline
// (`undo-saved: the saved state is not in the undo history`), both before any step; otherwise timeline_core's ONE walk
// (`EditorState::walk_until`) steps the undo arm back until the timeline is the saved one, and the note is the depth
// note (`undo-saved: <n> back, <m> forward`). No commit: the walk pushes no undo step.

impl Face {
    /// STRIAUNDOSAVED: the `undo-saved` word; `None` for any other word.
    fn undo_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "undo-saved" {
            return None;
        }
        if !self.dirty() {
            self.notes.error = Some("undo-saved: nothing changed since the save".into());
            return Some(true);
        }
        if self.state.undo_holds(&self.clean).is_none() {
            self.notes.error = Some(if self.state.redo_holds(&self.clean).is_some() { "undo-saved: the saved state is ahead: redo-saved" } else { "undo-saved: the saved state is not in the undo history" }.into()); // STRIAUNDOSAVEDREDO (SR9392): a save ahead names the word that reaches it
            return Some(true);
        }
        self.state.walk_until("undo", Some(&self.clean));
        self.notes.error = None;
        self.notes.set(Some(format!("undo-saved: {} back, {} forward", self.state.undo_depth(), self.state.redo_depth())));
        Some(true)
    }
}
// ---- STRIAMARKERSTEP (LEDGER SR9343): the marker step words' note and refusals (named tail block) ----
// `marker-left` / `marker-right` (the Move Marker < / Move Marker > buttons) are timeline_core's `EditorState::verb` words
// (`EditorState::step_marker`, ONE commit); the face words the result: a success is the face `note`
// (`marker-right: M1 at <tc>`, tc the new playhead through `marker_tc`, THE `editor::jump_tc` rule), a refusal is
// `last_error`: `marker-right: no marker at <tc>`, `marker-right: M2 is already at <tc>`, `marker-left: M1 is at the start
// <tc>`, `marker-right: M1 is at the end <tc>`. STRIAMARKERMOVE (SR9385): `marker-move <tick>` (no button; the witness's
// `marker-move:<tick>` token) moves it to the tick: note `marker-move: M1 at <tc>`, refusals as above plus
// `marker-move: 'x' is not a tick` and `marker-move: <tc> is past the end <tc>`.

impl Face {
    /// The marker step words (`timeline_core::editor::marker_step_word`) through the one dispatch, with their note or
    /// refusal; `None` for any other word.
    fn marker_step_verb(&mut self, v: &str) -> Option<bool> {
        let ph = self.state.playhead;
        let to = timeline_core::editor::marker_step_word(v, ph, self.state.timeline.fps())?;
        let w = v.split_ascii_whitespace().next().unwrap_or("");
        let Some(to) = to else {
            let _ = self.state.verb(v);
            let rest = v.trim().strip_prefix(w).unwrap_or("").trim();
            self.notes.error = Some(marker_move_refusal(&self.state.timeline, w, rest));
            return Some(true);
        };
        let before = self.state.timeline.marker_at(ph).map(|m| m.name.clone());
        let r = self.state.verb(v).unwrap_or(Err(EditError::Marker));
        let other = self.state.timeline.marker_at(to).map(|m| m.name.clone());
        match (r, before) {
            (Ok(()), Some(name)) => self.notes.set(Some(format!("{w}: {name} at {}", self.marker_tc(self.state.playhead)))),
            (Err(EditError::Marker), None) => self.notes.error = Some(format!("{w}: no marker at {}", self.marker_tc(ph))),
            (Err(EditError::Negative), Some(name)) => self.notes.error = Some(format!("{w}: {name} is at the start {}", self.marker_tc(ph))),
            (Err(EditError::Marker), Some(_)) if w == "marker-move" && other.is_none() && to > self.state.timeline.end().max(0) => self.notes.error = Some(format!("{w}: {} is past the end {}", self.marker_tc(to), self.marker_tc(self.state.timeline.end().max(0)))),
            (Err(EditError::Marker), Some(_)) if other.is_some() => self.notes.error = Some(format!("{w}: {} is already at {}", other.unwrap_or_default(), self.marker_tc(to))),
            (Err(EditError::Marker), Some(name)) => self.notes.error = Some(format!("{w}: {name} is at the end {}", self.marker_tc(ph))),
            (r, _) => self.notes.error = Some(format!("{w}: {}", r.err().map_or_else(String::new, |e| e.to_string()))),
        }
        Some(true)
    }
}
// ---- STRIASOURCEPURGE (LEDGER SR9350): `purge-unused`, the reels no clip plays removed (named tail block) ----
// An editing word through timeline_core's ONE verb dispatch (`EditorState::purge_unused`, one commit, one undo step; the
// document reads dirty, the selection is kept). A success is the face note `purge-unused: 1 reel removed` /
// `purge-unused: <n> reels removed`; nothing unused is `last_error` `purge-unused: every reel is used`; any
// `purge-unused <x>` is the usage line.
impl Face {
    /// STRIASOURCEPURGE: the `purge-unused` word; `None` for any other word.
    fn purge_word(&mut self, v: &str) -> Option<bool> {
        let rest = v.strip_prefix("purge-unused")?;
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return None;
        }
        if !rest.trim().is_empty() {
            self.notes.error = Some("purge-unused: usage: purge-unused".into());
            return Some(true);
        }
        let before = self.state.timeline.sources.len();
        match self.state.verb("purge-unused").unwrap_or(Err(EditError::NothingUnused)) {
            Ok(()) => {
                let n = before - self.state.timeline.sources.len();
                self.notes.error = None;
                self.notes.set(Some(if n == 1 { "purge-unused: 1 reel removed".to_string() } else { format!("purge-unused: {n} reels removed") }));
            }
            Err(e) => self.notes.error = Some(format!("purge-unused: {e}")),
        }
        Some(true)
    }
}

// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): gap-close-tracks on the transport (named tail block) ----
// `gap-close-tracks` (VERBS, the transport's `Close All Gaps` button; `Ctrl+Alt+8` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the
// parent `gap_word` (one word list, the one dispatch): every gap on every track closed in ONE undo step, the note
// `gap-close-tracks: <n> gaps closed on <m> tracks` (`1 gap`, `1 track`), the tally read before the close; a refusal reads
// `gap-close-tracks: <EditError>` in `last_error` (a paired audio fade that would come apart: `EditError::Pairing`). No new fn.

// ---- STRIACHANGEDNOTE (LEDGER SR9360): how the timeline differs from the saved one, as a note (named tail block) ----
// `changed` (a VERBS word, the transport's `Changed ?` button) reads the saved timeline through the parent's ONE accessor
// `saved_timeline` and notes `changed: <labels> differ, first at <tick words>` (`V1 differs`, `the marks differ`
// when only a field off the tracks differs: STRIACHANGEDDETAIL `changed_what`) or `changed: nothing since the save`; the tick
// through the lifted `tick_words`. A view word: no seek, no undo step, not dirty.

impl Face {
    /// STRIACHANGEDNOTE: the `changed` word's note; `None` for any other word.
    fn changed_word(&mut self, v: &str) -> Option<bool> {
        if v != "changed" {
            return None;
        }
        let saved = self.saved_timeline();
        let first = self.state.timeline.first_difference(saved);
        let tracks = changed_what(&self.state.timeline, saved);
        self.notes.error = None;
        self.notes.set(Some(match first {
            None => "changed: nothing since the save".to_string(),
            Some(t) => {
                format!("changed: {tracks}, first at {}", tick_words(&self.state.timeline, t))
            }
        }));
        Some(true)
    }
}
// ---- STRIATRACKHEIGHTSCROLL (LEDGER SR9356): the tracks band's first shown row (named tail block) ----
// `rows-up` / `rows-down` (VERBS, two transport buttons before help) step `Face.row0` through timeline_core view's `row0_step`
// on the face's own layout, refused by name at either end (the message row names it). View state only: no `EditorState::verb`,
// no commit, not dirty. `Face::layout` applies it through `Layout::with_row0` (clamped), so every click, press, hover, drag and
// paint reads the same first row; at 0 (the default) the layout and every golden are unchanged.

impl Face {
    /// STRIATRACKHEIGHTSCROLL: the first track row this face shows (its layout's, clamped).
    pub fn row0(&self) -> usize {
        self.layout().row0
    }
}

#[cfg(test)]
mod striatrackheightscroll_tests {
    use super::*;

    /// A 320x100 face: two rows fit at 40 px (`rows-down` refused); at 64 px one shows, `rows-down` reaches the second and a
    /// click there selects on track 1; each end refuses by name; no undo step, not dirty.
    #[test]
    fn striatrackheightscroll_words_scroll_and_refuse() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-down: the last track row is in view".to_string())));
        assert!(f.verb("rows+"));
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        let l = f.layout();
        assert_eq!(l.row_y(1), l.tracks_y as i64);
        let (x, y) = l.point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!(f.state.selection, Some((1, 1)));
        assert!(f.verb("rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, Some("rows-down: the last track row is in view".to_string())));
        assert!(f.verb("rows-up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, None));
        assert!(f.verb("rows-up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-up: the first track row is at the top".to_string())));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatrackheightscroll: rows+ rows-down -> row0 1, both ends refused");
    }

    /// The two words are VERBS immediately before `help` (the last).
    #[test]
    fn striatrackheightscroll_verbs_before_help() {
        let n = VERBS.len();
        assert_eq!(VERBS.iter().position(|v| *v == "rows-up").map(|k| &VERBS[k..k + 2]), Some(&["rows-up", "rows-down"][..])); assert_eq!(VERBS[n - 1], "help"); // STRIAVIEWINFO (SR9449): found by position (view-info now sits before help)
    }
}
// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): gap-close-sync on the transport (named tail block) ----
// `gap-close-sync` (VERBS, the transport's `Close Sync Gaps` button; `Ctrl+Alt+9` on GTK, STRIAGAPCLOSEKEYS SR9391) goes through the
// parent `gap_word` (one word list, the one dispatch): every span empty on every track closed in ONE undo step, every later
// clip on every track moving by the same amount, the note `gap-close-sync: <n> spans closed, <t> ticks` (`1 span`), the
// spans read before the close; a refusal reads `gap-close-sync: <EditError>` in `last_error`. No new fn.

// ---- STRIAMARKBETWEENMARKERS (LEDGER SR9376): the `mark-markers` word's note and refusal (named tail block) ----
// `mark-markers` (the Mark Markers button) is timeline_core's `EditorState::verb` word (ONE commit through `set_marks`); the
// face words the result: the note `mark-markers: <in> .. <out>` (each through THE tc rule `jump_tc`), the refusal
// `mark-markers: no marker on the timeline`, any other refusal `mark-markers: <e>`.

impl Face {
    /// The `mark-markers` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn mark_markers_verb(&mut self, v: &str) -> Option<bool> {
        if v.trim() != "mark-markers" {
            return None;
        }
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let (a, b) = self.state.timeline.marks;
                self.notes.set(Some(format!("mark-markers: {} .. {}", self.marker_tc(a.unwrap_or(0)), self.marker_tc(b.unwrap_or(0)))));
            }
            Err(_) if self.state.timeline.markers.is_empty() => self.notes.error = Some(String::from("mark-markers: no marker on the timeline")),
            Err(e) => self.notes.error = Some(format!("mark-markers: {e}")),
        }
        Some(true)
    }
}
// ---- STRIATRACKSCROLLFOLLOW (LEDGER SR9382): the band follows the primary selection (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW. `Face::on` keeps the primary selection from before the input and, after the input,
// calls [`Face::follow_primary`] once: when the primary moved to a row that is not wholly in the tracks band, `Face.row0`
// becomes the nearest first row that shows it (timeline_core view's `Layout::row0_showing`, clamped by the parent's
// `row0_max`). Nothing moves while a drag is live, when the primary is unchanged or gone, or when its row is shown; with the
// rows fitting `row0_showing` is the identity, so `on` returns what it returned and every golden is unchanged. View state
// only: no undo step, not dirty, no message.

impl Face {
    /// STRIATRACKSCROLLFOLLOW: after a taken input, bring a moved primary's row into view (true: the band moved).
    /// STRIASCROLLFOLLOWMORE (SR9404): `before` is `(primary, transition)`; the row followed is the primary clip's when the
    /// primary changed to Some, else the selected transition's when it changed to Some (the primary wins).
    fn follow_primary(&mut self, before: (Option<(usize, usize)>, Option<(usize, usize)>)) -> bool {
        if self.core.drag.is_some() {
            return false;
        }
        let clip = self.state.selection.filter(|_| self.state.selection != before.0);
        let trans = self.state.transition.filter(|_| self.state.transition != before.1);
        let Some((row, _)) = clip.or(trans) else { return false };
        self.show_row(row) // STRIASCROLLFOLLOWAT (SR9415): the one band move (file tail)
    }
}

#[cfg(test)]
mod striatrackscrollfollow_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at 64 px shows one row: scrolled to row 1, select-all puts the primary on row 0 and the band follows it;
    /// `rows-down` then scrolls away again with no snap back (the primary did not change); a click on the shown row 1
    /// moves the primary without moving the band; no undo step, not dirty.
    #[test]
    fn striatrackscrollfollow_select_all_brings_row_in() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        assert_eq!(f.row0(), 1);
        assert!(f.on(&SMessage::BrowserSelectAll));
        assert_eq!((f.state.selection, f.row0()), (Some((0, 0)), 0));
        assert!(word(&mut f, "rows-down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        let (x, y) = f.layout().point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        assert_eq!((f.state.selection, f.row0()), (Some((1, 1)), 1));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striatrackscrollfollow: select-all at row0 1 -> row0 0; rows-down holds; a shown click keeps row0 1");
    }

    /// With the rows fitting (the default face) a moved primary leaves the first row 0 and the paint equals a face whose
    /// selection was set by hand.
    #[test]
    fn striatrackscrollfollow_fitting_rows_are_identity() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false);
        let (tl2, src2) = synth_fixture();
        let mut hand = Face::new(EditorState::new(tl2), src2, (320, 240), PixelOrder::Rgba, false);
        assert_eq!(f.layout().row0_max(), 0);
        assert!(f.on(&SMessage::BrowserSelectAll));
        hand.state.select_all();
        assert_eq!(f.row0(), 0);
        assert_eq!(f.paint(), hand.paint());
        let (x, y) = f.layout().point(1, 12);
        assert!(f.on(&SMessage::BrowserClick(x, y, 0)));
        hand.state.seek(12);
        hand.state.select(1, 1).unwrap();
        assert_eq!((f.state.selection, f.row0()), (Some((1, 1)), 0));
        assert_eq!(f.paint(), hand.paint());
    }

    /// While a drag is live the band does not follow: a press on row 1's clip at row0 1, then select-all, keeps row0 1.
    #[test]
    fn striatrackscrollfollow_not_while_dragging() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        let (x, y) = f.layout().point(1, 14);
        f.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
        assert!(f.dragging().is_some());
        f.on(&SMessage::BrowserSelectAll);
        assert_eq!((f.state.selection, f.row0()), (Some((0, 0)), 1));
    }
}
// ---- STRIASOURCEUSEDNEXT (LEDGER SR9387): `used-next` / `used-prev`, step to the next / previous clip of the source (named tail block) ----
// A view word (no undo step, not dirty): timeline_core's `EditorState::used_step` selects the next / previous clip that
// plays the primary's source (start tick, then track; no wrap) and seeks the playhead to its start. A success is the face
// note `<word>: <reel> at <tick>`; no clip that way is `last_error` `used-next: no later clip of <reel>` / `used-prev: no
// earlier clip of <reel>`; nothing selected is `<word>: no clip selected`; any `<word> <x>` is the usage line.
// The note carries the BARE tick: no face timecode rule is on this cut; `timeline_core::editor::jump_tc` is the fold swap.
impl Face {
}
// ---- STRIAUNDOSAVEDREDO (LEDGER SR9392): redo-saved walks the redo stack forward to the saved timeline (named tail block) ----
// NLE-UNDO-SAVED-REDO. The mirror of `undo-saved` for a save that lies AHEAD (undone past): a clean document is refused
// (`redo-saved: nothing changed since the save`), so is one whose redo stack does not hold the saved timeline
// (`redo-saved: the saved state is not in the redo history`), both before any step; otherwise timeline_core's ONE walk
// (`EditorState::walk_until`) steps the redo arm forward until the timeline is the saved one, and the note is the depth
// note (`redo-saved: <n> back, <m> forward`). No commit: the walk pushes no undo step.

impl Face {
    /// STRIAUNDOSAVEDREDO: the `redo-saved` word; `None` for any other word.
    fn redo_saved_word(&mut self, v: &str) -> Option<bool> {
        if v != "redo-saved" {
            return None;
        }
        if !self.dirty() {
            self.notes.error = Some("redo-saved: nothing changed since the save".into());
            return Some(true);
        }
        if self.state.redo_holds(&self.clean).is_none() {
            self.notes.error = Some("redo-saved: the saved state is not in the redo history".into());
            return Some(true);
        }
        self.state.walk_until("redo", Some(&self.clean));
        self.notes.error = None;
        self.notes.set(Some(format!("redo-saved: {} back, {} forward", self.state.undo_depth(), self.state.redo_depth())));
        Some(true)
    }
}
// ---- STRIAPLAYAROUNDLEN (LEDGER SR9395): play-around <seconds> (named tail block) ----
// `play-around <seconds>` plays that many seconds either side of the playhead (1 to AROUND_MAX_SECS, a plain integer) on the
// parent's ONE bound and ONE start: the parent `around_word` reads the length here; the bare word keeps `AROUND_SECS`. Any
// other argument refuses by name on the message row (`play-around: <arg> is not 1 to 30 seconds`) and starts (and stops)
// nothing. The witness token `play-around:<n>` carries the form. STRIAPLAYAROUNDASYM (SR9414): `play-around <pre> <post>`. Owed: NLE-PLAY-AROUND-LEN-KEY, NLE-PLAY-AROUND-LEN-FRAC,
// NLE-PLAY-AROUND-LEN-ASYM.

/// STRIAPLAYAROUNDLEN (SR9395): the longest pre-roll / post-roll `play-around <seconds>` takes.
pub const AROUND_MAX_SECS: i64 = 30;

/// STRIAPLAYAROUNDLEN: `None` when `v` is not the `play-around` word; the seconds either side (the bare word: `AROUND_SECS`);
/// or the refusal line for a bad length. STRIAPLAYAROUNDASYM (SR9414): the pair (pre, post); `<pre> <post>` each 0 to 30, not both 0. STRIAPLAYAROUNDFRAC (SR9426): in TENTHS of a second. STRIAPLAYAROUNDFRAMES (SR9445): each length with its unit (true: frames).
fn around_len(v: &str, fps: u32) -> Option<Result<((i64, bool), (i64, bool)), String>> {
    let mut words = v.split_whitespace();
    if words.next() != Some("play-around") {
        return None;
    }
    let rest: Vec<&str> = words.collect();
    let secs = |n: &str, lo: i64| -> Option<(i64, bool)> { if n.contains(':') { return timeline_core::edl::parse_tc(n, fps, 0).ok().filter(|s| (lo..=AROUND_MAX_SECS * fps as i64).contains(s)).map(|s| (s, true)); } if let Some(d) = n.strip_suffix('f') { if d.is_empty() || d.len() > 9 || !d.bytes().all(|b| b.is_ascii_digit()) { return None; } return d.parse::<i64>().ok().filter(|s| (lo..=AROUND_MAX_SECS * fps as i64).contains(s)).map(|s| (s, true)); } let (i, f) = n.split_once('.').unwrap_or((n, "0")); if i.is_empty() || i.len() > 4 || f.len() != 1 || !i.bytes().chain(f.bytes()).all(|b| b.is_ascii_digit()) { return None; } Some(i.parse::<i64>().ok()? * 10 + f.parse::<i64>().ok()?).filter(|s| (lo..=AROUND_MAX_SECS * 10).contains(s)).map(|s| (s, false)) }; // STRIAPLAYAROUNDTC (SR9465): `HH:MM:SS:FF` through `edl::parse_tc` in ticks (a frame each), 30 s at most; STRIAPLAYAROUNDFRAMES (SR9445): `<digits>f` in frames, 1f to 30 s through the frame rate; STRIAPLAYAROUNDFRAC (SR9426): `<digits>` or `<digits>.<one digit>` in tenths, integer math; STRIAPLAYAROUNDASYM (SR9414): the one digit test, both forms
    let ok = match rest.as_slice() {
        [] => return Some(Ok(((AROUND_SECS * 10, false), (AROUND_SECS * 10, false)))), // STRIAPLAYAROUNDFRAMES (SR9445): tenths, not frames; STRIAPLAYAROUNDFRAC (SR9426): in tenths
        [n] => secs(*n, 1).map(|s| (s, s)),
        [a, b] => secs(*a, 0).zip(secs(*b, 0)).filter(|&((p, _), (q, _))| p + q > 0), // STRIAPLAYAROUNDFRAMES (SR9445): the values, either unit; STRIAPLAYAROUNDASYM (SR9414): `<pre> <post>`
        _ => None,
    };
    Some(ok.ok_or_else(|| format!("play-around: {} is not 0.1 to {AROUND_MAX_SECS} seconds (tenths at most), 1f to {}f or a timecode {} to {} at {fps} fps, or a pre-roll and post-roll of 0 to {AROUND_MAX_SECS} (not both 0)", rest.join(" "), AROUND_MAX_SECS * fps as i64, timeline_core::edl::timecode(1, fps), timeline_core::edl::timecode(AROUND_MAX_SECS * fps as i64, fps)))) // STRIAPLAYAROUNDTC (SR9465): the timecode limit named; STRIAPLAYAROUNDFRAMES (SR9445): the frame limit named
}
// ---- STRIAROWSKEYS (LEDGER SR9399): the first-shown-row chords (named tail block) ----
// GTK's `Alt+Shift+Page_Up` / `Alt+Shift+Page_Down` (KEYS; GDK names the Page keys the same under Shift) send SR9356's
// `rows-up` / `rows-down`: VERBS words, so `Face::key` hands them to `Face::verb` and the parent's `rows_scroll_word` (view
// state only: no undo step, not dirty, refused by name at either end). The help names them (HELP).

#[cfg(test)]
mod striarowskeys_tests {
    use super::*;

    /// A 320x100 face at 64 px rows: Page_Down reaches the second row and is refused at the last, Page_Up comes back and is
    /// refused at the first; as text the chords are not taken; no undo step, not dirty; each chord is in its word's help row.
    #[test]
    fn striarowskeys_chords_scroll_and_refuse() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        let key = |f: &mut Face, k: &str| f.on(&SMessage::BrowserKey(k.into()));
        assert!(f.verb("rows+"));
        assert!(key(&mut f, "Alt+Shift+Page_Down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, None));
        assert!(key(&mut f, "Alt+Shift+Page_Down"));
        assert_eq!((f.row0(), f.notes.error.take()), (1, Some("rows-down: the last track row is in view".to_string())));
        assert!(key(&mut f, "Alt+Shift+Page_Up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, None));
        assert!(key(&mut f, "Alt+Shift+Page_Up"));
        assert_eq!((f.row0(), f.notes.error.take()), (0, Some("rows-up: the first track row is at the top".to_string())));
        assert!(!f.on(&SMessage::BrowserText("Alt+Shift+Page_Up".into())), "a named chord is read from BrowserKey only");
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        let rows = help_rows();
        for (k, w) in [("Alt+Shift+Page_Up", "rows-up"), ("Alt+Shift+Page_Down", "rows-down")] {
            assert!(KEYS.contains(&(k, w)), "{k}");
            let row = rows.iter().find(|r| r.0.split(" / ").any(|x| x == k)).expect("a help row");
            assert_eq!(row.1, help_phrase(w));
            assert_ne!(row.1, w, "{w}: a phrase, not the word");
        }
        println!("striarowskeys: Page_Down -> row0 1, both ends refused by name, help rows named");
    }
}
// ---- STRIAGAPCLOSEKEYS (LEDGER SR9391): the gap close chords (named tail block) ----
// `Ctrl+Alt+7` / `Ctrl+Alt+8` / `Ctrl+Alt+9` (GTK `BrowserKey` spellings: quartzite's image_view swallows Ctrl only with
// a, c or v and names a digit key by its digit) are KEYS rows sending `gap-close-all` / `gap-close-tracks` /
// `gap-close-sync`. Each is a VERBS word, so `Face::key` hands it to `Face::verb` and the parent `gap_word`: the same
// road, undo step and note as its transport button. Each has a HELP phrase, so the keys help names the chord. No new fn.
// Owed: NLE-GAP-CLOSE-KEYS-MAC (AppKit spellings), NLE-GAP-CLOSE-KEYS-ALTGR (layouts where Ctrl+Alt is AltGr).

// ---- STRIAMARKERCLIPS (LEDGER SR9396): the marker-clips word's note and refusals (named tail block) ----
// `marker-clips` (the Mark Clips button) is timeline_core's `EditorState::verb` word (ONE commit); the face words the
// result: a success is the face `note` (`marker-clips: 1 marker added` / `marker-clips: <n> markers added`), a refusal is
// `last_error` (`marker-clips: no clip on the track`, `marker-clips: every clip start is marked`, `marker-clips: <e>`).

impl Face {
    /// The `marker-clips` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_clips_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_clips_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        let empty = self.state.marker_clips_track().and_then(|t| self.state.timeline.tracks.get(t)).is_some_and(|tr| tr.clips.is_empty());
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-clips: 1 marker added") } else { format!("marker-clips: {n} markers added") }));
            }
            Err(EditError::Marker) if empty => self.notes.error = Some(String::from("marker-clips: no clip on the track")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-clips: every clip start is marked")),
            Err(e) => self.notes.error = Some(format!("marker-clips: {e}")),
        }
        Some(true)
    }
}
// ---- STRIALINKNOTE (LEDGER SR9394): the link words' selection note (named tail block) ----
// `link`, `unlink`, `alone` and `select-linked` run through timeline_core's ONE verb dispatch; a success is the face note
// `<word>: <n> clip(s) selected, <g> linked` (`1 clip` / `<n> clips`), g the selected clips in a link group
// (`EditorState::linked_count`; an `unlink` that unlinked g clips ends `, <g> unlinked`, g read before it, SR9884); a refusal reads `<word>: <EditError>` in `last_error`, byte-identical to `Face::verb`'s
// fall-through. Owed NLE-LINK-NOTE-KERNEL (the Player has no note line).

impl Face {
    /// STRIALINKNOTE: a link word through the one dispatch, the selection it leaves on the note; `None` for any other word.
    fn link_note_word(&mut self, v: &str) -> Option<bool> {
        if !matches!(v, "link" | "unlink" | "alone" | "select-linked") {
            return None;
        }
        let before = if v == "unlink" { self.state.linked_count() } else { 0 }; // STRIALINKNOTECOUNTUNLINK (SR9884): the clips `unlink` will unlink, read before the dispatch
        match self.state.verb(v).unwrap_or(Err(EditError::NoClip)) {
            Ok(()) => {
                self.notes.error = None;
                self.notes.set(Some(timeline_core::face::notes::link_note(&self.state, v, before))); // STRIAFACENOTES (SR1321): timeline_core::face's text
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}
// ---- STRIAMARKERMOVETC (LEDGER SR9401): marker-move's malformed-argument refusal names both forms (named tail block) ----
// `marker-move` takes a tick or `HH:MM:SS:FF` (timeline_core `editor::marker_move_tick`, through `edl::parse_tc`); a
// malformed argument is refused on `last_error` naming both forms, and a timecode under a non-integral time base (no
// timecode there) is refused by name, the tick form kept.
// STRIATCENTRYMARKER (SR9915): a lone timecode argument now meets `edl::tc_entry` first (`tc_amount_verb`), so the face reaches the non-integer-fps branch only for a `:` argument of more than one word (`marker-move 00:00 x`).

impl Face {
}

// ---- STRIASCROLLFOLLOWMORE (LEDGER SR9404): the band follows a selected transition (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-TRANSITION. SR9382's `Face::follow_primary` (above, generalised in place) follows ONE
// optional row: the primary clip's when it changed to Some, else a newly selected transition's. A transition on a row out
// of view is selected by a pointer past the canvas bottom (what stria-view's `transition:T:I` token sends). Tests only here.

#[cfg(test)]
mod striascrollfollowmore_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// `synth_fixture` with track 1 made Video and a 4-tick dissolve on its cut at 10.
    fn face(size: (u32, u32)) -> Face {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].kind = Kind::Video;
        let tl = tl.add_transition(1, 10, TransitionKind::Dissolve, 4).unwrap();
        Face::new(EditorState::new(tl), src, size, PixelOrder::Rgba, false)
    }

    /// A click at row `row`'s transition `i` widget centre (the witness token's point).
    fn click_transition(f: &mut Face, row: usize, i: usize) -> bool {
        let x = f.state.timeline.tracks[row].transitions[i];
        let (x0, y0, x1, y1) = f.layout().transition_rect(row, &x);
        f.on(&SMessage::BrowserClick((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0, 0))
    }

    /// 320x100 at the taller row shows one row: a transition selected on row 1 (out of view) brings row 1 in; view state
    /// only (no undo step, not dirty).
    #[test]
    fn striascrollfollowmore_transition_brings_row_in() {
        let mut f = face((320, 138)); // STRIASCROLLFOLLOWHIT (SR9429): row 1 shown in part, its widget on the canvas
        assert!(word(&mut f, "rows+"));
        assert!(f.layout().row0_max() >= 1);
        assert_eq!(f.row0(), 0);
        assert!(click_transition(&mut f, 1, 0));
        assert_eq!((f.state.transition, f.state.selection, f.row0()), (Some((1, 0)), None, 1));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striascrollfollowmore: transition (1, 0) selected at row0 0 -> row0 1");
    }

    /// With the transition unchanged nothing follows: `rows-up` scrolls away and `]` (same tuple) does not snap back.
    #[test]
    fn striascrollfollowmore_unchanged_transition_holds() {
        let mut f = face((320, 138)); // STRIASCROLLFOLLOWHIT (SR9429): row 1 shown in part, its widget on the canvas
        assert!(word(&mut f, "rows+"));
        assert!(click_transition(&mut f, 1, 0));
        assert_eq!(f.row0(), 1);
        assert!(word(&mut f, "rows-up"));
        assert_eq!(f.row0(), 0);
        assert!(word(&mut f, "]"));
        assert_eq!((f.state.transition, f.state.undo_depth(), f.row0()), (Some((1, 0)), 1, 0));
    }

    /// With every row fitting the click selects the transition, the first row stays 0 and the paint equals a face given
    /// the selection by hand.
    #[test]
    fn striascrollfollowmore_fitting_rows_are_identity() {
        let mut f = face((320, 160));
        let mut hand = face((320, 160));
        assert_eq!(f.layout().row0_max(), 0);
        assert!(click_transition(&mut f, 1, 0));
        hand.state.select_transition(1, 0).unwrap();
        assert_eq!((f.state.transition, f.row0()), (Some((1, 0)), 0));
        assert_eq!(f.paint(), hand.paint());
    }
}

// ---- STRIAPLAYAROUNDASYM (LEDGER SR9414): play-around <pre> <post> (named tail block) ----
// `play-around <pre> <post>` plays <pre> seconds before the playhead and <post> after it (each 0 to AROUND_MAX_SECS, plain
// integers, not both 0) on the parent's ONE bound and ONE start: the parent `around_len` returns the pair and `around_word`
// reads both; the one-number form and the bare word are unchanged; the note is the parent note. Anything else refuses as
// `play-around: <arg> is not 1 to 30 seconds, or a pre-roll and post-roll of 0 to 30 (not both 0)` and starts nothing. The
// witness spells it `play-around:<pre> <post>` (a space inside the arg). Owed: NLE-PLAY-AROUND-ASYM-TOKEN.

// ---- STRIASCROLLFOLLOWAT (LEDGER SR9415): show a track row on request (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-AT. [`Face::show_row`] is the face's one band move: `Face.row0` becomes the nearest first
// row that shows `row` wholly (timeline_core view's `Layout::row0_showing`, the one fit rule). It does nothing for a row
// past the last, when the rows fit, or when the row is already shown, so a caller on a fitting face sees no change. The
// parent's `follow_primary` calls it; the stria-view witness's `at:<tick>:<track>` asks it before its click. View state
// only: no undo step, not dirty, no message.

impl Face {
    /// STRIASCROLLFOLLOWAT: bring track row `row` wholly into the tracks band (true: the band moved).
    pub fn show_row(&mut self, row: usize) -> bool {
        let l = self.layout();
        if row >= l.rows {
            return false;
        }
        let r = l.row0_showing(row);
        if r == l.row0 {
            return false;
        }
        self.core.row0 = r;
        true
    }
}

#[cfg(test)]
mod striascrollfollowat_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at 64 px shows one row: scrolled to row 1, `show_row(1)` holds, `show_row(0)` moves the band to 0, and a
    /// row past the last moves nothing; no undo step, not dirty.
    #[test]
    fn striascrollfollowat_show_row_moves_and_holds() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        assert!(word(&mut f, "rows-down"));
        assert_eq!(f.row0(), 1);
        assert!(!f.show_row(1));
        assert_eq!(f.row0(), 1);
        assert!(f.show_row(0));
        assert_eq!(f.row0(), 0);
        assert!(!f.show_row(9));
        assert_eq!(f.row0(), 0);
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        println!("striascrollfollowat: row0 1 -> show_row(0) -> 0; show_row(9) refused");
    }

    /// With the rows fitting (the default face) `show_row` moves nothing and the paint equals an untouched face's.
    #[test]
    fn striascrollfollowat_show_row_fitting_is_noop() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 240), PixelOrder::Rgba, false);
        let (tl2, src2) = synth_fixture();
        let mut hand = Face::new(EditorState::new(tl2), src2, (320, 240), PixelOrder::Rgba, false);
        assert!(!f.show_row(0));
        assert!(!f.show_row(1));
        assert_eq!(f.row0(), 0);
        assert_eq!(f.paint(), hand.paint());
    }
}
// ---- STRIACHANGEDDETAIL (LEDGER SR9402): the changed note names the tracks or the field (named tail block) ----
// `changed_what` words the parent `changed` note's middle: the tracks `Timeline::differing_tracks` lists, each labelled
// by kind and `Timeline::track_number` on the side that has it (at most 4, then `, ..`), `V1 differs` / `V1, A1 differ`,
// then every field `Timeline::off_track_differences` names (STRIACHANGEDALL SR9432: `V1, A1 and the marks differ`,
// `the sources and the marks differ`); with nothing named, the parent's `no track differs`.


/// STRIACHANGEDDETAIL: what differs between the current and the saved timeline, as the `changed` note words it.
fn changed_what(now: &Timeline, saved: &Timeline) -> String {
    let ix = now.differing_tracks(saved);
    let fields = now.off_track_differences(saved);
    let mut parts: Vec<String> = Vec::new();
    if !ix.is_empty() {
        let mut labels: Vec<String> = ix.iter().take(4).map(|&i| changed_label(if i < now.tracks.len() { now } else { saved }, i)).collect();
        if ix.len() > 4 {
            labels.push("..".to_string());
        }
        parts.push(labels.join(", "));
    }
    parts.extend(fields.iter().map(|w| format!("the {w}")));
    let one = (ix.len() == 1 && fields.is_empty()) || (ix.is_empty() && fields == ["time base"]);
    let what = match parts.split_last() {
        None => return "no track differs".to_string(),
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    };
    format!("{what} {}", if one { "differs" } else { "differ" })
}

// ---- STRIAGAPSNOTE (LEDGER SR9416): the gaps note (named tail block) ----
// `gaps` (VERBS, the transport's `Gaps ?` button) counts without changing anything: the note
// `gaps: <n> gap(s) on <V<n>|A<n>>, <t> tick(s)` (or `gaps: none on <label>`) for the gap words' track (timeline_core
// `EditorState::gap_words_track`, SR9289's rule) read off the ONE scan `Timeline::track_gaps`, then `; <m> common, <u>
// tick(s)` when `Timeline::common_gaps` holds a span. A view word: no commit, no undo step, not dirty, the playhead and the
// marks untouched. No track: `gaps: <EditError::NoTrack>` in `last_error`, as the gap words refuse. Owed:
// NLE-GAPS-NOTE-KEY, NLE-GAPS-NOTE-TC, NLE-GAPS-NOTE-ALL.


impl Face {
}
// ---- STRIASELECTIONNOTE (LEDGER SR9421): the selection word's note (named tail block) ----
// NLE-SELECTION-NOTE. `selection` is a view word: it writes the face note describing the set and changes nothing (no
// `commit`, no undo step, the document stays clean, playhead and marks untouched). Nothing selected: `selection: none`;
// one clip: `selection: 1 clip on <V1>, <a> .. <b>`; more: `selection: <n> clips on <k> track(s), <a> .. <b>`; either form
// gains `, <g> linked` when the parent's `EditorState::linked_count` is nonzero. The span is the first start .. the last
// end over the set. Owed NLE-SELECTION-NOTE-KERNEL (the Player has no note line).

impl Face {
}


// ---- STRIAMARKERSELECTION (LEDGER SR9418): the marker-selection word's note and refusals (named tail block) ----
// `marker-selection` (the Mark Selected button) is timeline_core's `EditorState::verb` word (ONE commit); the face words
// the result: a success is the face `note` (`marker-selection: 1 marker added` / `marker-selection: <n> markers added`), a
// refusal is `last_error` (`marker-selection: nothing selected`, `marker-selection: every selected clip start is marked`,
// `marker-selection: <e>`).

impl Face {
    /// The `marker-selection` word through the one dispatch, with its note or refusal; `None` for any other word.
    fn marker_selection_verb(&mut self, v: &str) -> Option<bool> {
        if !timeline_core::editor::marker_selection_word(v) {
            return None;
        }
        let before = self.state.timeline.markers.len();
        match self.state.verb(v).unwrap_or(Err(EditError::Marker)) {
            Ok(()) => {
                let n = self.state.timeline.markers.len().saturating_sub(before);
                self.notes.set(Some(if n == 1 { String::from("marker-selection: 1 marker added") } else { format!("marker-selection: {n} markers added") }));
            }
            Err(EditError::NoClip) => self.notes.error = Some(String::from("marker-selection: nothing selected")),
            Err(EditError::Marker) => self.notes.error = Some(String::from("marker-selection: every selected clip start is marked")),
            Err(e) => self.notes.error = Some(format!("marker-selection: {e}")),
        }
        Some(true)
    }
}
// ---- STRIAMOVEHOPNOTE (LEDGER SR9419): the move words' note (named tail block) ----
// NLE-MOVE-TRACKS-NOTE. `clips-up`, `clips-down` and `clips-to <label>` go through timeline_core's ONE verb dispatch (one
// commit; the editor rebuilds the set on the landing spots) and a success leaves the face note `<word>: 1 clip to <label>`
// / `<word>: <n> clips to <label>` when every selected clip landed on one track, else `<word>: <n> clips moved`. A refusal
// reads `<word as typed>: <EditError>` in `last_error`, byte-identical to `Face::verb`'s own refusal line.

impl Face {
    /// STRIAMOVEHOPNOTE: a move word through the one dispatch, its result on the note; `None` for any other word.
    fn move_note_word(&mut self, v: &str) -> Option<bool> {
        let word = v.split_ascii_whitespace().next()?;
        if !matches!(word, "clips-up" | "clips-down" | "clips-to") {
            return None;
        }
        match self.state.verb(v) {
            None => return Some(false),
            Some(Ok(())) => {
                self.notes.error = None;
                self.notes.set(Some(move_note(word, &self.state.timeline, &self.state.set)));
            }
            Some(Err(e)) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)),
        }
        Some(true)
    }
}


// ---- STRIAPLAYAROUNDFRAC (LEDGER SR9426): play-around in tenths of a second (named tail block) ----
// `play-around 0.5` / `play-around 1.5 0`: the parent `around_len` reads `<digits>` or `<digits>.<one digit>` as tenths
// (integer math, no float; 0.1 to 30 for one number, 0 to 30 each for the pair, not both 0) and `around_word`'s scale line
// converts tenths to ticks here: the nearest tick, a half tick rounding up (`(tenths * fps + 5) / 10`). A length that comes
// to no tick on both sides refuses as `play-around: <arg> rounds to no frame either side at <fps> fps` and starts nothing.
// Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS, NLE-PLAY-AROUND-FRAC-NTSC.

/// STRIAPLAYAROUNDFRAC (SR9426): tenths of a second to ticks at `fps`, to the nearest tick with a half up. STRIAPLAYAROUNDFRAMES (SR9445): frames pass through (a frame is a tick).
fn around_ticks((n, frames): (i64, bool), fps: u32) -> i64 {
    if frames { n } else { (n * fps as i64 + 5) / 10 }
}

/// STRIAPLAYAROUNDFRAC (SR9426): the refusal for a length under one frame on both sides.
fn around_short(v: &str, fps: u32) -> String {
    let arg = v.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
    format!("play-around: {arg} rounds to no frame either side at {fps} fps")
}
// ---- STRIAFILLGAPSALL (LEDGER SR9420): `fill-gaps` and its note (named tail block) ----
// `fill-gaps` calls `EditorState::fill_gaps` directly (its one commit, one undo step) because the note's counts do not
// come back through `verb`'s `Result<(), EditError>`; the core's `verb` arm stays for every other caller. A success is
// the face note `fill-gaps: 1 gap filled` / `<n> gaps filled`, with `, <k> skipped` when any; a refusal is the message
// row's `fill-gaps: <e>` (`NoGap`, `NoClip`, or the first skipped clip's refusal when every gap was skipped).
impl Face {
    /// STRIAFILLGAPSALL: the `fill-gaps` word, its counts on the note; `None` for any other word.
    fn fill_gaps_word(&mut self, v: &str) -> Option<bool> {
        let Some((w, edge, partial)) = timeline_core::editor::fill_gaps_args(v) else { // STRIAFILLGAPSPARTIAL (SR9470): the word and `partial` (timeline_core editor.rs tail); STRIAFILLGAPSBEFORE (SR9446): the in-edge twin rides this fn
            return timeline_core::editor::fill_gaps_bad_arg(v).map(|e| { self.notes.error = Some(e); true }); // STRIAFILLGAPSPARTIAL (SR9470): another argument is refused by name, nothing changed
        }; if !w.starts_with("fill-gaps") { return None; } // STRIAFILLGAPPARTIAL (SR9498): `fill-gap[-before] [partial]` rides THE verb dispatch (`state.verb`); STRIAFILLGAPSPARTIAL (SR9470): the let-else
        match self.state.fill_gaps_with(edge, partial) { // STRIAFILLGAPSPARTIAL (SR9470): the walk with its mode
            Ok((filled, parts, skipped)) => { // STRIAFILLGAPSPARTIAL (SR9470): part fills counted apart
                self.notes.error = None;
                self.notes.set(Some(timeline_core::editor::fill_gaps_note_parts(w, filled, parts, skipped))); // STRIAFILLGAPSPARTIAL (SR9470): `, <k> part(s) filled`
            }
            Err(e) => self.notes.error = Some(timeline_core::editor::refusal_note(v, &e)), // NOSEL-VERBS-ALL NV2 (SR1390): the one refusal text (was format!)
        }
        Some(true)
    }
}
// ---- STRIACLIPINFO (LEDGER SR9422): the clip-info word's note on the primary selected clip (named tail block) ----
// `clip-info` is a view word: it reads the primary selected clip through timeline_core's pub reads and leaves the face note
// `clip-info: <reel> on <V1|A1> at <start>, <length>, source <in> .. <out>` (`, linked` when its group is nonzero); times
// are timecode when the time base is 1/fps, bare ticks (a length in `1 tick` / `<n> ticks`) when not. Nothing selected
// refuses on `last_error`. No commit: undo, dirty, playhead, selection and marks untouched. Owed NLE-CLIP-INFO-KEY,
// NLE-CLIP-INFO-KERNEL.

impl Face {
}




// ---- STRIASCROLLFOLLOWHIT (LEDGER SR9429): a widget off the canvas is not picked (named tail block) ----
// NLE-TRACK-HEIGHT-SCROLL-FOLLOW-TRANSITION-HIT. timeline_core's `Layout::transition_at` now reads the clip hit's own
// on-canvas test, so a click past the band bottom no longer picks a hidden row's widget. Tests only here.

#[cfg(test)]
mod striascrollfollowhit_tests {
    use super::*;

    fn word(f: &mut Face, w: &str) -> bool {
        f.on(&SMessage::Input { target: SURFACE.into(), text: w.into() })
    }

    /// 320x100 at the taller row: a click at row 1's widget centre (past the canvas) picks nothing and moves no row.
    #[test]
    fn striascrollfollowhit_hidden_row_click_misses() {
        let (mut tl, src) = synth_fixture();
        tl.tracks[1].kind = Kind::Video;
        let tl = tl.add_transition(1, 10, TransitionKind::Dissolve, 4).unwrap();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(word(&mut f, "rows+"));
        let x = f.state.timeline.tracks[1].transitions[0];
        let (x0, y0, x1, y1) = f.layout().transition_rect(1, &x);
        let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
        assert!(cy >= 100.0);
        f.on(&SMessage::BrowserClick(cx, cy, 0));
        assert_eq!((f.state.transition, f.row0()), (None, 0));
        assert_eq!((f.state.undo_depth(), f.dirty()), (0, false));
        println!("striascrollfollowhit: a click past the band at row 1's widget picks nothing");
    }
}

// ---- STRIATRACKINFO (LEDGER SR9423): the track-info view word's track note (named tail block) ----
// `track-info` describes the primary selection's track (nothing selected: the row under the pointer, else the highest video track; the Track ? button's `track-info button`: no hover) on
// the face note (SR9394's slot): `track-info: <label>, <n> clip(s), <first start> .. <last end>[, <k> transition(s)]`, or
// `track-info: <label>, empty` for a track without clips; no track refuses `track-info: no such track` in `last_error`.
// A view word: read-only calls only, no undo step, the timeline, playhead, selection and marks untouched. Owed
// NLE-TRACK-INFO-KEY, NLE-TRACK-INFO-KERNEL, NLE-TRACK-INFO-XFADES (an audio track's crossfade count).

impl Face {
}




// ---- STRIAMARKSINFO (LEDGER SR9425): the export marks described on the note (named tail block) ----
// `marks-info` (VERBS, the `Marks ?` button) is a view word of the face: it never reaches `EditorState::verb`, commits
// nothing, pushes no undo step, leaves the document clean and the playhead, the selection and the marks untouched. The note
// names the marks by the parent's [`mark_text`] (timecode at `fps`, the bare tick when `None`).
impl Face {
}


// ---- STRIAMARKSINFOMORE (LEDGER SR9453): where the playhead stands against the marks (named tail block) ----
// The `marks-info` note ends with the playhead against the export marks, every distance by the parent's [`mark_text`] as a
// length. Both marks (out exclusive): `, playhead inside` / `, playhead <d> before the in mark` / `, playhead at the out mark`
// / `, playhead <d> after the out mark`; one mark: `, playhead <d> before it` / `, playhead on it` / `, playhead <d> after it`;
// no mark: nothing.


// ---- STRIAGAPSNOTEALL (LEDGER SR9437): gaps all and the lengths as timecode (named tail block) ----
// `gaps all` (the parent `gaps_word` takes the argument through one folded call) counts every track that holds a gap in
// one note, `gaps: V1 2 gaps, A1 1 gap; 1 common, <length>`, each count through the ONE scan `Timeline::track_gaps` (one
// call per track), the common part from `Timeline::common_gaps` when a span exists; tracks with no gap are left out; no
// gap anywhere (or no track): `gaps: none`. It does not consult the gap words' track. Any other argument is refused
// `gaps: '<arg>' is not all` in `last_error`. Both notes write their lengths through `gaps_len`: a timecode when the time
// base is `1/fps`, else `<n> tick(s)`. A view word: no commit, no undo step, not dirty. NLE-GAPS-NOTE-ALL-LEN: built by SR9454.


impl Face {
}
// ---- STRIAUNDOINFO (LEDGER SR9434): undo-info names both depths and where the save sits (named tail block) ----
// NLE-UNDO-INFO. A view word: the note reads `undo-info: <n> step(s) back, <m> forward`, then `, saved` when the document
// is clean, else where the saved timeline (`clean`) sits through the parent chain's ONE stack search (`undo_holds` first,
// then `redo_holds`): `, the save is <k> step(s) back` / `forward`, else `, the save is not in the history`. Nothing
// walks, nothing commits: no undo step, the playhead, the selection and the marks untouched.

impl Face {
}
// ---- STRIATRANSITIONINFO (LEDGER SR9439): the selected transition's note (named tail block) ----
// `transition-info` is a VIEW word: it writes the face note (SR955's slot) and nothing else, no undo step, not dirty, the
// playhead, the selection and the marks untouched. Selected: `transition-info: <kind> on <label> at <time>, <length>,
// <ease>` (kind `edl::kind_code`, ease `Ease::name`, the words the `kind` / `ease` parsers and the EDL spell); none
// selected: `transition-info: none selected, <n> transition(s)` (video tracks' transitions), or `transition-info: no
// transition`. Owed NLE-TRANSITION-INFO-KERNEL (the Player has no note line), NLE-TRANSITION-INFO-KEY (no key or chord).

impl Face {
}



// ---- STRIAMARKERINFO (LEDGER SR9440): the marker-info view word's note (named tail block) ----
// `marker-info` (the Marker ? button) is a face view word: no `EditorState::verb` call, no commit (no undo step, not
// dirty), the playhead, the selection and the marks untouched. It notes the marker under the playhead, else the nearest
// one, found by a binary search of SR894's ONE marker list `EditorState::jump_targets(Jump::Marker)` (ascending, the same
// order as `Timeline.markers`); a tie takes the earlier; markers past the end count. The note:
// `marker-info: <name> at <tc>, <k> of <n>[, <d> before|after the playhead]`, tc and d through `marker_tc` (THE
// `editor::jump_tc` rule; the tick form says `<d> tick(s)`), or `marker-info: no marker`.

impl Face {
}
// ---- STRIAPLAYHEADINFO (LEDGER SR9438): the playhead-info note (named tail block) ----
// NLE-PLAYHEAD-INFO. `playhead-info` (VERBS, the `Playhead ?` button) words what lies under the playhead on the face note:
// `playhead-info: <time>, <n> clip(s): <reel> on <label>, ..` (at most three, then `..`), each clip found through
// timeline_core's ONE clip-at-tick lookup `Timeline::clip_at`, one call per track through `Timeline::clips_at` (SR9481: video
// tracks from the top down, then audio from A1); `playhead-info: <time>, no clip` between clips; `, at the end` at the end of a
// timeline that holds clips; `, empty timeline` with no clip at all. A view word: no undo step, the document not
// dirtied, the playhead, the selection and the marks untouched.

impl Face {
}



// ---- STRIASOURCESINFO (LEDGER SR9441): `sources-info`, the source bin's count, unused count and length (named tail block) ----
// A view word (no undo step, not dirty, the playhead, the selection and the marks untouched): the face note
// `sources-info: <n> source(s), <u> unused, <len>` (`, <u> unused` left out when zero; the unused count is timeline_core's
// ONE scan `Timeline::unused_sources`, the length the sum of the sources' `duration`), or `sources-info: no source`; any
// `sources-info <x>` is the usage line.
impl Face {
}
// ---- STRIAMOVENOTEDRAG (LEDGER SR9443): a move drag's note (named tail block) ----
// NLE-MOVE-TRACKS-NOTE-DRAG. `Face::release` hands a committed drag here (a refusal never arrives: its `drag: <EditError>`
// line is unchanged). A move drag released on another row (one clip through `move_selected`, a set through
// `move_set_rows`; both rebuild the selection on the landing spots) leaves STRIAMOVEHOPNOTE's note under the word `move`:
// `move: 1 clip to V2` / `move: <n> clips to V2` / `move: <n> clips moved`, and clears a stale `last_error`. A drag that
// stays on its rows, a trim, slip, slide or marquee leaves no note.

// ---- STRIAPLAYAROUNDFRAMES (LEDGER SR9445): play-around in frames (named tail block) ----
// `play-around 12f` / `play-around 5f 1.5` / `play-around 0f 8f`: the parent `around_len`'s one closure reads `<digits>f` as
// frames and returns which unit it read (true: frames); the parent `around_ticks` passes frames through as ticks (a timeline
// built by `Timeline::new(fps)` has a 1/fps timebase: one tick is one frame). The limit is the same 30 seconds through the
// frame rate (1f to 750f at 25 fps; 0f to 750f each in the pair, not both 0). The refusal widens once to
// `play-around: <arg> is not 0.1 to 30 seconds (tenths at most) or 1f to <30*fps>f at <fps> fps, or a pre-roll and post-roll
// of 0 to 30 (not both 0)`. Owed: NLE-PLAY-AROUND-FRAC-HUNDREDTHS (hundredths / a timecode length), NLE-PLAY-AROUND-FRAC-NTSC.

// ---- STRIACLIPINFOHOVER (LEDGER SR9448): with nothing selected clip-info notes the clip under the pointer (named tail block) ----
// With nothing selected, `clip-info` names the clip under THE pointer (`Face::hovered_clip`: THE `Layout::hit` through
// `Face::layout` at the last reported position, nothing during a live drag) under the head `clip-info (hover)`, through the
// parent's one note fn `clip_info_note`; no clip under it: the parent's refusal stands. No dwell (an explicit word). Owed
// NLE-CLIP-INFO-HOVER-LEAVE built by SR9909 (`Face::pointer_leave`); owed NLE-CLIP-INFO-HOVER-LEAVE-BUS (a window leave has no bandy message).

// ---- STRIAKEYFOR (LEDGER SR9450): the key-for word names a word's keys (named tail block) ----
// `key-for <word>` (the Key ? button sends the bare word) is a view word: it touches no state, so no undo step and the
// document is not dirty. It reads the ONE key table by `help_rows`'s own rule (table order, per action, each key through
// `key_label`: " " reads `Space`, an AppKit private-use key is not shown): a success is the face `note` (`key-for
// marker-clips: Ctrl+Alt+Shift+I`, keys joined ", "; `key-for export: no key` for a word or action with no key), a
// refusal `last_error` (`key-for: name a word (key-for <word>)`, `key-for: '<arg>' is not a word`).
// Owed: NLE-KEY-FOR-KERNEL (the kernel Player names EDIT_KEYS for a word), NLE-KEY-FOR-HELP BUILT by SR9889 (STRIAKEYFORHELP tail block).

/// The built-in key table [`KEYS`]: the delegates [`keys_for`] / [`action_of`], `key_actions` and key-for's is-a-word test
/// read it; `key-for`, `key-of` and `words` read the face's own ([`Face::keys`], STRIAKEYFORHELP SR9889).
fn key_table() -> &'static [(&'static str, &'static str)] {
    KEYS
}

/// The keys bound to the action `act`, in table order, each as the help shows it ([`key_label`]; an unshown key is left
/// out). Empty when no key names the action.
pub fn keys_for(act: &str) -> Vec<&'static str> {
    keys_for_in(key_table(), act) // STRIAKEYFORHELP (SR9889): the one filter, over the built-in table
}

impl Face {
}
// ---- STRIAVIEWINFO (LEDGER SR9449): the shown span and rows note (named tail block) ----
// NLE-VIEW-INFO. `view-info` (VERBS, the `View ?` button before help) reads the face's one layout ([`Face::layout`]) once
// and leaves the note `view-info: <first> .. <last>, rows <a> to <b> of <n>`: the times are timeline_core view's ONE
// x-to-tick map `Layout::tick_at` at the band's left edge and its last pixel column, the rows are `Layout::row0` and the
// fit read off `Layout::row0_max` (the one fit formula, as `row0_showing` reads it). One shown row reads `row <a> of <n>`;
// every row fitting reads `, all rows` (`, the one row` for one track, `, no rows` for none). View state only: no
// `EditorState::verb`, no commit, not dirty; the playhead, the selection, the marks, the zoom and the scroll untouched.

impl Face {
}


#[cfg(test)]
mod striaviewinfo_tests {
    use super::*;

    /// The default 320x160 face shows ticks 0..39 (zoom 8) with both rows fitting; the word is view only: no undo step,
    /// not dirty, no error, the playhead, selection, zoom and first row unchanged, the paint byte-identical.
    #[test]
    fn striaviewinfo_note_is_view_only() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
        let before = f.paint();
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, all rows, 100% of the timeline, playhead in view"));
        assert_eq!((f.state.undo_depth(), f.dirty(), f.notes.error.take()), (0, false, None));
        assert_eq!((f.state.playhead, f.state.selection, f.state.zoom, f.row0()), (0, None, timeline_core::editor::ZOOM_DEFAULT, 0));
        assert_eq!(f.paint(), before, "the paint is unchanged");
        println!("striaviewinfo: {:?}", f.notes.note);
    }

    /// 320x100 at 64 px shows one of two rows: `row 1 of 2`, then `row 2 of 2` after `rows-down`; at zoom 16 with the
    /// playhead at 25 the page is ticks 20..39.
    #[test]
    fn striaviewinfo_rows_and_page() {
        let (tl, src) = synth_fixture();
        let mut f = Face::new(EditorState::new(tl), src, (320, 100), PixelOrder::Rgba, false);
        assert!(f.verb("rows+"));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, row 1 of 2, 100% of the timeline, playhead in view"));
        assert!(f.verb("rows-down"));
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:00 .. 00:00:01:14, row 2 of 2, 100% of the timeline, playhead in view"));
        assert!(f.verb("zoom+"));
        f.state.seek(25);
        assert!(f.verb("view-info"));
        assert_eq!(f.notes.note.as_deref(), Some("view-info: 00:00:00:20 .. 00:00:01:14, row 2 of 2, 42% of the timeline, playhead in view"));
        assert_eq!((f.state.playhead, f.row0(), f.notes.error.take()), (25, 1, None));
        println!("striaviewinfo: {:?}", f.notes.note);
    }

    /// `view-info` is a VERBS word before `help`, and `help` stays last.
    #[test]
    fn striaviewinfo_verb_before_help() {
        let pos = |w: &str| VERBS.iter().position(|v| *v == w);
        assert!(pos("view-info").is_some_and(|i| Some(i) < pos("help")));
        assert_eq!(VERBS.last(), Some(&"help"));
    }
}
// ---- STRIATRACKINFOMORE (LEDGER SR9452): the track note's crossfades, gaps and selected (named tail block) ----
// The `track-info` note's tail after the transitions, in order: `, <k> crossfade(s)` (an audio track's explicit
// `Timeline::audio_xfades` records, each naming its track by index; the paired crossfades a video transition implies are
// counted too by SR9474's `track_info_paired`, `, <p> paired` after), `, <g> gap(s)` (a later clip starting after the previous clip ends; the span before
// the first clip is no gap here), `, <s> selected` (the selected set's members on the track, the primary included); each
// part left out at zero. Read-only. NLE-TRACK-INFO-PAIRED (the implied crossfades) BUILT by SR9474.


// ---- STRIADOCINFO (LEDGER SR9455): doc-info names the document and its saved state (named tail block) ----
// NLE-DOC-INFO. A view word: the note reads `doc-info: <name>, <state>`, the name the document path's last component
// (`untitled` without a path). The state: `never saved` without a path; `saved` when the face is clean; else where the
// saved timeline (`clean`) sits through the parent chain's ONE stack search: `<k> step(s) since the save` (`undo_holds`),
// `<k> step(s) before the save` (`redo_holds`), else `changed`. Nothing walks, nothing commits: no undo step, the
// playhead, the selection and the marks untouched.

impl Face {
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
