// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `timeline_core` — the non-linear editor's timeline model (NLE1, LEDGER SR194).
//!
//! CHARTER: Stria — shared-core. Stria (`handlers/stria`, CODEX §2 A/V, "Premiere, VLC") owns editing as it owns
//! playback; this crate is the part of the editor both rings link (BP-handlers-4): the EDL, its edit operations, its
//! text form and the render schedule. It decodes nothing and does no I/O — `stria::nle` renders a schedule through the
//! dsp decoder registry; the on-UnaOS face (NLE6) will link this same crate.
//!
//! * The model: a [`Timeline`] holds a time base (one tick = one frame, `1/fps`), the [`Source`]s it cuts from, and
//!   [`Track`]s of [`Clip`]s. A clip shows source ticks `src_in..src_out` from timeline tick `at`.
//! * The operations are pure: each takes `&self` and returns a new, validated `Timeline` or an [`EditError`]
//!   ([`Timeline::place`], [`Timeline::split`], [`Timeline::trim_in`], [`Timeline::trim_out`],
//!   [`Timeline::ripple_delete`], [`Timeline::lift`], [`Timeline::move_clip`]; NLE2c LEDGER SR217: over a set of clips
//!   as ONE edit, [`Timeline::ripple_delete_many`], [`Timeline::lift_many`], [`Timeline::move_many`]).
//! * The invariants ([`Timeline::validate`]): on every track clips are ordered by `at` and never overlap; `at >= 0`;
//!   `0 <= src_in < src_out <= source.duration`; every clip names a source that exists.
//! * [`edl`]: the CMX 3600 text EDL (non-drop frame) — reader and writer.
//! * [`schedule`]: the render schedule — what source tick each output tick shows, and where a decoder must seek.
//! * Transitions (NLE3, LEDGER SR202): a [`Transition`] (a dissolve or an edge wipe, `dur` ticks) sits on a cut of a
//!   video track and STARTS at it (CMX 3600's alignment): ticks `at..at+dur` show the incoming clip's own first `dur`
//!   ticks mixed with the outgoing source's handle (`src_out..src_out+dur`). [`Timeline::add_transition`] /
//!   [`Timeline::remove_transition`]; [`Timeline::validate`] refuses a transition off a cut ([`EditError::Transition`];
//!   NLE3E SR225: an op first moves each transition to its surviving cut, refusing one whose cut is gone) or longer than the
//!   outgoing's handle or the incoming clip ([`EditError::Handle`]).
//! * NLE3b/NLE3c (LEDGER SR209): a video transition implies the audio crossfade on every audio track whose clips butt
//!   at the same cut with the same sources ([`Timeline::audio_crossfade`]; `validate` refuses [`EditError::Handle`]
//!   when the audio clips' handle is short); wipes gain SMPTE W041 / W101 / W201; a transition may come FROM black
//!   ([`Transition::from_black`], [`Timeline::add_transition_from_black`], CMX's `BL` outgoing line); NLE3cBLACK (LEDGER SR323): or go TO black ([`Transition::to_black`], [`Timeline::add_transition_to_black`], CMX's `BL` incoming line: the outgoing's handle over black in the gap `at..at + dur`), and wipes gain W003-W006 / W021 / W022 / W042 / W202-W204.
//! * Audio (NLE4, LEDGER SR203): a clip carries a gain in centi-dB ([`Clip::gain_cdb`], 0 = unity) and linear fades in
//!   ticks ([`Clip::fade_in`], [`Clip::fade_out`], 0 = none; `fade_in + fade_out <= len`); [`Timeline::set_gain`] and
//!   [`Timeline::set_fades`] edit them; [`schedule::audio_runs`] mixes every audio track.
//! * [`editor`] (NLE6, LEDGER SR207): the editor's state (`EditorState`: selection, playhead, zoom, undo / redo over the ops), one
//!   model for the host face (`stria::nle_face`) and the on-UnaOS face (the kernel Player's EDL mode).
//! * Edit lists (EDITMAP, LEDGER SR223): an MP4 `elst` IS a timeline over one source; [`Timeline::lay_edit_list`] lays
//!   a stream's segments on a track (each media segment a clip, an empty edit a gap, a repeat two clips over one source
//!   range) and refuses a rate 0 by name ([`EditError::Rate`]); a positive rate lays the clip at that `rate_q16` (STRIACLIPSPEED SR829); a negative rate lays the same window reversed (STRIAREVERSEHANDLE SR9130).
//! * [`vmix`] (NLE6MIX, rmbp-ledger B899): the ONE video transition mix ([`vmix::mix_step`]) and outgoing-run rule
//!   ([`vmix::take_outgoing`]) Stria's render and the kernel Player's EDL mode both call.
//! * [`view`] (NLE6KEYS, rmbp-ledger B961): the editor's ONE track view — the geometry ([`view::Layout`]) and the painter
//!   ([`view::paint_in`]) the host face (`stria::nle_face`) and the kernel Player's EDL view band both draw.
//! * EXPORTCOLOURPRIM (rmbp-ledger B979): [`Timeline::reels_colour`] — the ONE file-colour rule both exports call (Stria's `nle_export::export`, the kernel's EDL export).
//! * NLESIZEPOLICY (LEDGER SR394): each [`Source`] carries a [`SizePolicy`] (`* UNA SIZE` in the [`edl`]) — how a frame of
//!   another size than its reel's first fills the reel's box; [`SizePolicy::place`] is the ONE geometry both faces read.
//! * NLEXFADEPOWER (LEDGER SR678): a crossfade has a [`Curve`] (linear, or equal-power through [`schedule::xfade_weight`]);
//!   an audio-only crossfade with no video transition is an explicit [`AudioXfade`] record ([`Timeline::audio_xfades`],
//!   CMX's A-only `D` event); a BL transition's paired audio fades from / to silence; [`Timeline::crossfade_at`] is the
//!   ONE reader of an audio cut's fade (explicit, derived, from black) and [`Timeline::fade_to_silence`] its to-black twin.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

pub mod edl;
pub mod editor;
pub mod schedule;
pub mod vmix;
#[cfg(feature = "render")] pub mod render; // STRIARENDER (LEDGER SR1359): THE EDL render engine both faces drive (feature `render`, default on; the kernel links timeline_core with default-features = false)
pub mod view;
pub mod keys; pub mod face; // ONEKEYS (LEDGER SR1301): the editor's ONE key table, its help rows and the ring-key-name map; STRIAFACECORE (LEDGER SR1304): `face`, the face core's key road (Input -> word -> Route, Effect)

/// The ONE time-base type (demux_core's): seconds per tick = `num / den`. A timeline's is `1/fps`.
pub use demux_core::Timebase;

/// A source's identity inside one timeline (its index in [`Timeline::sources`] when built by [`Timeline::add_source`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SourceId(pub u32);

/// What a track carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Video,
    Audio,
}

/// A source medium: a reel name (CMX 3600: at most 8 characters, no whitespace) and its length in timeline ticks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    pub reel: String,
    pub duration: i64,
    /// NLESIZEPOLICY (SR394): how a frame of another size than the reel's first fills it ([`SizePolicy::Letterbox`] by default).
    pub size_policy: SizePolicy,
    /// STRIATITLECLIP (SR828): a generated title card's text (`None`: a media reel; an LF is a line break, STRIAFREEZETHREE SR9029); `edl` keeps it as `* UNA TITLE`.
    pub title: Option<String>, pub title_style: TitleStyle, pub seq_rate: Option<(u64, u64)>, pub seq_holes: bool, pub seq_path: Option<String>, pub seq_size: Option<(u32, u32)>, // STRIAFREEZETHREE (SR9029): the title's size / alignment / ink (DEFAULT: today's look; `* UNA TITLESTYLE`); STRIASEQRATEEDL (SR9053): an image-sequence reel's own frames a second as reduced (n, d) (`None`: unset); `edl` keeps it as `* UNA SEQRATE`; STRIASEQHOLES (SR9137): a sequence reel plays through a missing file by holding the last present one (`false`: refused by name, the default); `edl` keeps it as `* UNA SEQHOLES`; STRIASEQPATH (SR9144): an image-sequence reel's pattern, `edl` keeps it as `* UNA SEQPATH`; STRIASEQRELINKUNDO (SR9196): a sequence reel's frame size, `edl` keeps it on `* UNA SEQPATH` as `WxH` (`None`: unknown)
    pub media_path: Option<String>, // STRIAWATCHRELINKSAVE (SR9931): a movie reel's file after a `relink` (`None`: the loader's `--src`); `edl` keeps it as `* UNA MEDIAPATH`
    pub marks: (Option<i64>, Option<i64>), // STRIASOURCEMARKSDOC (SR9180): the reel's own source in / out, the document's (`* UNA SRCMARK`; file tail)
}

/// One event: source ticks `src_in..src_out` (exclusive end) shown from timeline tick `at`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clip {
    pub src: SourceId,
    pub src_in: i64,
    pub src_out: i64,
    pub at: i64,
    /// NLE4: the clip's audio gain in centi-dB (0 = unity; [`GAIN_MIN_CDB`]..=[`GAIN_MAX_CDB`]).
    pub gain_cdb: i32,
    /// NLE4: a linear fade from silence over the clip's first `fade_in` ticks (0 = none).
    pub fade_in: i64,
    /// NLE4: a linear fade to silence over the clip's last `fade_out` ticks (0 = none).
    pub fade_out: i64,
    /// STRIACLIPSPEED (SR829): the clip's speed, Q16.16 (`0x1_0000` = 1x, the MP4 `elst` media_rate encoding); [`Clip::len`] / [`Clip::src_at`].
    pub rate_q16: u32,
    pub crop: Crop, // STRIACROP (SR867): the per-clip crop, 1/1000 of the frame per side (Crop::NONE = none; file tail)
    /// STRIAOPACITY (SR868): the video clip's opacity, percent 0..=[`OPAQUE`] (opaque, the default); below it the track underneath shows through.
    pub opacity: u8,
    pub group: u32, // STRIACLIPLINK (SR863): the link group (0 = none): clips sharing a nonzero id select, move, delete and split together
    pub grade: Grade, // STRIACOLORLIFT (SR869): the clip's colour grade, IDENTITY = none (file tail)
    pub pan_cq8: i8, // STRIAPAN (LEDGER SR861): the clip's pan, -128..=127 (0 = centre; -127 / -128 hard left, 127 hard right; schedule::pan_q16 is the law)
    pub xform: Xform, // STRIAPOSITIONSCALE (SR879): the per-clip position / scale (picture-in-picture; Xform::NONE = the whole frame; file tail)
    pub xkeys: XKeys, // STRIAXFORMKEYS (SR9049): the per-clip placement keyframes on source ticks (XKeys::NONE = none: the static `xform`; file tail)
    /// STRIAOPACITYKEYS (SR9048): the opacity points on the clip's source ticks (none, the default: `opacity` holds).
    pub opacity_keys: OpacityKeys,
    pub pan_keys: PanKeys, // STRIAPANAUTOMATION (LEDGER SR9050): pan points on source ticks (empty = the static pan_cq8; Clip::pan_at reads them)
    /// STRIAGAINENVELOPE (SR9047): the clip's gain keyframes on its SOURCE ticks, centi-dB offsets over `gain_cdb` (empty = the flat gain).
    pub gain_env: GainEnv,
    /// STRIASPEEDREVERSE (SR9067): the clip plays its source window backwards ([`Clip::src_at`] descends); `false` = forward.
    pub reverse: bool,
    /// STRIACLIPDISABLE (SR9199): the clip is switched off (false, the default): kept on the track, absent from the schedule.
    pub off: bool,
    pub label: u8, // STRIACLIPLABEL (SR9203): the colour label, 0 = none, n = `CLIP_LABELS[n - 1]` (file tail)
    /// STRIACLIPNAME (SR9221): the clip's own short name, apart from its reel (none, the default: the label shows the reel).
    pub name: ClipName,
    /// STRIASPEEDPITCHPRESERVE (SR9921): a rated clip's audio keeps its pitch (one WSOLA time stretch) instead of following its speed; `false` = tape pitch.
    pub keep_pitch: bool,
}

/// NLE4: the gain range a clip may carry, centi-dB (-144 dB .. +24 dB).
pub const GAIN_MIN_CDB: i32 = -14_400;
pub const GAIN_MAX_CDB: i32 = 2_400;

impl Clip {
    pub fn new(src: SourceId, src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip { src, src_in, src_out, at, gain_cdb: 0, fade_in: 0, fade_out: 0, rate_q16: 0x1_0000, crop: Crop::NONE, opacity: OPAQUE, group: 0, grade: Grade::IDENTITY, pan_cq8: 0, xform: Xform::NONE, xkeys: XKeys::NONE, opacity_keys: OpacityKeys::NONE, pan_keys: PanKeys::EMPTY, gain_env: GainEnv::EMPTY, reverse: false, off: false, label: 0, name: ClipName::NONE, keep_pitch: false }
    }
    /// The same clip at gain `cdb` (centi-dB).
    pub fn gained(self, cdb: i32) -> Clip {
        Clip { gain_cdb: cdb, ..self }
    }
    /// The same clip with fades of `fade_in` / `fade_out` ticks.
    pub fn faded(self, fade_in: i64, fade_out: i64) -> Clip {
        Clip { fade_in, fade_out, ..self }
    }
    /// Ticks on the timeline.
    pub fn len(&self) -> i64 {
        rated_len(self.src_out - self.src_in, self.rate_q16) // STRIACLIPSPEED (SR829): ceil(source span / rate) (file tail)
    }
    pub fn is_empty(&self) -> bool {
        self.len() <= 0
    }
    /// The first timeline tick after the clip.
    pub fn end(&self) -> i64 {
        self.at + self.len()
    }
    /// True when timeline tick `t` shows this clip.
    pub fn covers(&self, t: i64) -> bool {
        self.at <= t && t < self.end()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub kind: Kind,
    pub clips: Vec<Clip>,
    /// NLE3: the transitions on this track's cuts, ordered by `at` (video tracks only).
    pub transitions: Vec<Transition>,
    /// STRIATRACKMUTESOLO (SR837): the track is muted (out of [`Timeline::active_tracks`] unless some track is solo).
    pub muted: bool,
    /// STRIATRACKMUTESOLO (SR837): the track is soloed (when any track is, only the solo tracks are active).
    pub solo: bool,
    /// STRIATRACKGAIN (SR864): the track's audio gain in centi-dB (0 = unity; the clip range), added to each clip's in the mix.
    pub gain_cdb: i32,
    /// STRIATRACKLOCK (SR9200): the track is locked against edits ([`Timeline::lock_guard`], read by the editor's one commit).
    pub locked: bool,
}

/// An edge wipe's SMPTE pattern (CMX 3600 `W<nnn>`): the incoming source enters behind a moving edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WipeDir {
    /// `W001`: a vertical edge moving left to right (the incoming on the left).
    LeftToRight,
    /// `W002`: a horizontal edge moving top to bottom (the incoming on top).
    TopToBottom,
    /// NLE3c `W041` (SMPTE 258M diagonalWipe topLeft): a diagonal edge from the top-left corner (`x + y < t (w + h)`).
    Diagonal,
    /// NLE3c `W101` (SMPTE 258M irisWipe rectangle): a centred box growing to the frame (the incoming inside).
    Box,
    /// NLE3c `W201` (SMPTE 258M clockWipe clockwiseTwelve): a hand sweeping clockwise from twelve o'clock.
    Clock,
    /// NLE3cBLACK `W003` (SMPTE 258M boxWipe topLeft): a box growing from the top-left corner (the incoming inside).
    CornerTopLeft,
    /// NLE3cBLACK `W004` (boxWipe topRight): a box growing from the top-right corner.
    CornerTopRight,
    /// NLE3cBLACK `W005` (boxWipe bottomRight): a box growing from the bottom-right corner.
    CornerBottomRight,
    /// NLE3cBLACK `W006` (boxWipe bottomLeft): a box growing from the bottom-left corner.
    CornerBottomLeft,
    /// NLE3cBLACK `W021` (barnDoorWipe vertical): two vertical edges opening from the centre column (the incoming between).
    BarnDoorVertical,
    /// NLE3cBLACK `W022` (barnDoorWipe horizontal): two horizontal edges opening from the centre row.
    BarnDoorHorizontal,
    /// NLE3cBLACK `W042` (diagonalWipe topRight): a diagonal edge from the top-right corner.
    DiagonalTopRight,
    /// NLE3cBLACK `W202` (clockWipe clockwiseThree): a hand sweeping clockwise from three o'clock.
    ClockThree,
    /// NLE3cBLACK `W203` (clockWipe clockwiseSix): from six o'clock.
    ClockSix,
    /// NLE3cBLACK `W204` (clockWipe clockwiseNine): from nine o'clock.
    ClockNine,
    /// NLEWIPES (LEDGER SR679) `W007` (fourBoxWipe cornersIn): four boxes growing from the four corners, each to its quadrant.
    FourBoxCornersIn,
    /// NLEWIPES `W023` (boxWipe topCenter): a box growing from the top edge's midpoint.
    EdgeBoxTop,
    /// NLEWIPES `W024` (boxWipe rightCenter): from the right edge's midpoint.
    EdgeBoxRight,
    /// NLEWIPES `W025` (boxWipe bottomCenter): from the bottom edge's midpoint.
    EdgeBoxBottom,
    /// NLEWIPES `W026` (boxWipe leftCenter): from the left edge's midpoint.
    EdgeBoxLeft,
    /// NLEWIPES `W043` (bowTieWipe vertical): triangles on the top and bottom edges closing to the hourglass at t = 1/2.
    BowTieVertical,
    /// NLEWIPES `W044` (bowTieWipe horizontal): triangles on the left and right edges.
    BowTieHorizontal,
    /// NLEWIPES `W045` (barnDoorWipe diagonalBottomLeft): a band opening about the bottom-left to top-right diagonal.
    BarnDoorDiagonalBottomLeft,
    /// NLEWIPES `W046` (barnDoorWipe diagonalTopLeft): a band opening about the top-left to bottom-right diagonal.
    BarnDoorDiagonalTopLeft,
    /// NLEWIPES `W047` (miscDiagonalWipe doubleBarnDoor): both diagonal bands at once.
    DoubleBarnDoor,
    /// NLEWIPES `W102` (irisWipe diamond): a centred diamond growing to the corners.
    Diamond,
    /// NLEWIPES `W119` (ellipseWipe circle): a centred circle growing to the corners.
    Circle,
    /// NLEWIPES `W205` (pinWheelWipe twoBladeVertical): two hands from twelve and six, clockwise.
    PinWheelTwoVertical,
    /// NLEWIPES `W206` (pinWheelWipe twoBladeHorizontal): two hands from three and nine, clockwise.
    PinWheelTwoHorizontal,
    /// NLEWIPES `W207` (pinWheelWipe fourBlade): four hands from twelve, three, six and nine, clockwise.
    PinWheelFour,
    /// NLEWIPES `W211` (fanWipe centerTop): a fan about the centre opening both ways from twelve o'clock.
    FanCenterTop,
    /// NLEWIPES `W212` (fanWipe centerRight): from three o'clock.
    FanCenterRight,
    /// NLEWIPES `W213` (doubleFanWipe fanOutVertical): two fans about the centre opening from twelve and six.
    DoubleFanVertical,
    /// NLEWIPES `W214` (doubleFanWipe fanOutHorizontal): from three and nine.
    DoubleFanHorizontal,
}

impl WipeDir {
    /// The SMPTE wipe code.
    pub fn code(self) -> u16 {
        match self {
            WipeDir::LeftToRight => 1,
            WipeDir::TopToBottom => 2,
            WipeDir::Diagonal => 41,
            WipeDir::Box => 101,
            WipeDir::Clock => 201,
            WipeDir::CornerTopLeft => 3,
            WipeDir::CornerTopRight => 4,
            WipeDir::CornerBottomRight => 5,
            WipeDir::CornerBottomLeft => 6,
            WipeDir::BarnDoorVertical => 21,
            WipeDir::BarnDoorHorizontal => 22,
            WipeDir::DiagonalTopRight => 42,
            WipeDir::ClockThree => 202,
            WipeDir::ClockSix => 203,
            WipeDir::ClockNine => 204,
            WipeDir::FourBoxCornersIn => 7,
            WipeDir::EdgeBoxTop => 23,
            WipeDir::EdgeBoxRight => 24,
            WipeDir::EdgeBoxBottom => 25,
            WipeDir::EdgeBoxLeft => 26,
            WipeDir::BowTieVertical => 43,
            WipeDir::BowTieHorizontal => 44,
            WipeDir::BarnDoorDiagonalBottomLeft => 45,
            WipeDir::BarnDoorDiagonalTopLeft => 46,
            WipeDir::DoubleBarnDoor => 47,
            WipeDir::Diamond => 102,
            WipeDir::Circle => 119,
            WipeDir::PinWheelTwoVertical => 205,
            WipeDir::PinWheelTwoHorizontal => 206,
            WipeDir::PinWheelFour => 207,
            WipeDir::FanCenterTop => 211,
            WipeDir::FanCenterRight => 212,
            WipeDir::DoubleFanVertical => 213,
            WipeDir::DoubleFanHorizontal => 214,
        }
    }
    pub fn from_code(code: u16) -> Option<WipeDir> {
        match code {
            1 => Some(WipeDir::LeftToRight),
            2 => Some(WipeDir::TopToBottom),
            41 => Some(WipeDir::Diagonal),
            101 => Some(WipeDir::Box),
            201 => Some(WipeDir::Clock),
            3 => Some(WipeDir::CornerTopLeft),
            4 => Some(WipeDir::CornerTopRight),
            5 => Some(WipeDir::CornerBottomRight),
            6 => Some(WipeDir::CornerBottomLeft),
            21 => Some(WipeDir::BarnDoorVertical),
            22 => Some(WipeDir::BarnDoorHorizontal),
            42 => Some(WipeDir::DiagonalTopRight),
            202 => Some(WipeDir::ClockThree),
            203 => Some(WipeDir::ClockSix),
            204 => Some(WipeDir::ClockNine),
            7 => Some(WipeDir::FourBoxCornersIn),
            23 => Some(WipeDir::EdgeBoxTop),
            24 => Some(WipeDir::EdgeBoxRight),
            25 => Some(WipeDir::EdgeBoxBottom),
            26 => Some(WipeDir::EdgeBoxLeft),
            43 => Some(WipeDir::BowTieVertical),
            44 => Some(WipeDir::BowTieHorizontal),
            45 => Some(WipeDir::BarnDoorDiagonalBottomLeft),
            46 => Some(WipeDir::BarnDoorDiagonalTopLeft),
            47 => Some(WipeDir::DoubleBarnDoor),
            102 => Some(WipeDir::Diamond),
            119 => Some(WipeDir::Circle),
            205 => Some(WipeDir::PinWheelTwoVertical),
            206 => Some(WipeDir::PinWheelTwoHorizontal),
            207 => Some(WipeDir::PinWheelFour),
            211 => Some(WipeDir::FanCenterTop),
            212 => Some(WipeDir::FanCenterRight),
            213 => Some(WipeDir::DoubleFanVertical),
            214 => Some(WipeDir::DoubleFanHorizontal),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionKind {
    /// CMX `D`: the incoming fades in over the outgoing.
    Dissolve,
    /// CMX `W<nnn>`.
    Wipe(WipeDir),
}

/// A transition on the cut at timeline tick `at` (the outgoing clip's end = the incoming clip's `at`), lasting `dur`
/// ticks from the cut: the incoming shows its own first `dur` ticks, the outgoing its `dur` ticks past `src_out`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transition {
    pub at: i64,
    pub kind: TransitionKind,
    pub dur: i64,
    /// NLE3c: the outgoing is BLACK (CMX `BL`): no clip ends at `at`, and the incoming fades / wipes in from black.
    pub from_black: bool,
    /// NLE3cBLACK (SR323): the incoming is BLACK (CMX `BL` incoming line): no clip starts at `at`; the outgoing's handle
    /// fades / wipes out to black over `at..at + dur`, the black filling that gap of the track. Never with `from_black`.
    pub to_black: bool,
    /// NLEWIPES (SR679): the easing curve the schedule applies ONCE to the incoming's weight `t` (Linear: unchanged).
    pub ease: Ease,
    /// NLE3ETRIMGROW (SR712): the length asked for while `dur` is a trim's FIT below it (`None`: `dur` is the ask).
    pub want: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timeline {
    pub tb: Timebase,
    pub sources: Vec<Source>,
    pub tracks: Vec<Track>,
    /// NLEXFADEPOWER (SR678): the explicit audio crossfades (CMX's A-only `D` event), ordered by `(track, at)`.
    pub audio_xfades: Vec<AudioXfade>,
    /// NLE5DRANGESAVE (SR723): the export range's in / out marks (ticks; either may be unset), kept in the EDL as `* UNA MARK`.
    pub marks: (Option<i64>, Option<i64>),
    pub markers: Vec<Marker>, pub export_presets: Vec<ExportPreset>, // STRIAEXPORTPRESET (SR9198): named export requests in save order, names unique; edl keeps them as `* UNA EXPORT` (file tail); STRIAMARKERS (SR835): the named markers, sorted by `at`, one per tick; edl keeps them as `* UNA MARKER` (file tail)
    pub source_mon: Option<(String, i64)>, // STRIASOURCEKEPT (SR9206): the saved source monitor (reel verbatim, source tick), `* UNA SOURCEMON` (edl.rs / editor.rs tails)
    pub through_marks: bool, // STRIACLIPTHROUGHMARKSAVE (SR9913): the host face's `through-marks` flag as last saved, `* UNA THROUGHMARKS` (edl.rs / stria nle_face.rs tails)
}

/// How [`Timeline::place`] makes room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Split whatever spans `at` and push everything from `at` on later by the clip's length (ripple).
    Insert,
    /// Cut `at..at+len` out of whatever is there (trimming or splitting it) and lay the clip in the hole.
    Overwrite,
    InsertAll, // STRIAINSERTMARKSKEYSNEXT (SR985): Insert on the target track and the same room (split, ripple) on every other track (file tail)
}

/// SR10230: which export mark a mark word found unset ([`EditError::NoMarks`]): only the in mark, only the out mark, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unmarked {
    In,
    Out,
    Both,
}

impl EditError {
    /// SR10230: the `NoMarks` refusal for a timeline's `marks`, naming the unset one; both unset (or, never asked, both set)
    /// is [`Unmarked::Both`].
    pub fn no_marks(marks: (Option<i64>, Option<i64>)) -> EditError {
        EditError::NoMarks(match marks {
            (None, Some(_)) => Unmarked::In,
            (Some(_), None) => Unmarked::Out,
            _ => Unmarked::Both,
        })
    }
}

/// Why an edit (or a timeline) was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditError {
    /// No such track index.
    NoTrack,
    /// No such clip index, or no clip strictly spans the split point.
    NoClip,
    /// A clip names a source the timeline does not hold.
    NoSource,
    /// Two clips on one track overlap (or are out of order).
    Overlap,
    /// `src_out` runs past the source's duration.
    OutOfSource,
    /// `src_in >= src_out`.
    Empty,
    /// A negative `at` or `src_in`.
    Negative,
    /// A move between a video and an audio track.
    Kind,
    /// A transition not on a cut between two butted clips of a video track (or none there to remove, or `dur < 1`).
    Transition,
    /// A transition longer than the outgoing source's handle past its out point, or than the incoming clip.
    Handle,
    /// NLE4: a negative fade, or `fade_in + fade_out` longer than the clip.
    Fade,
    /// NLE4: a gain outside `GAIN_MIN_CDB..=GAIN_MAX_CDB`.
    Gain,
    /// EDITMAP (SR223): an edit-list segment at a rate <= 0 (a rate-0 dwell hold, or reverse); STRIACLIPSPEED (SR829): a clip
    /// at rate 0, or an M2 speed <= 0 (an op that would cut a rated clip off its frame grid is `OffGrid` since STRIARATEOFFGRIDTEXT SR9848); STRIASPEEDREVERSE (SR9067): an op a reversed clip does not support (an outgoing handle; STRIAREVERSEEDIT (SR9094) lifted the cut, the trim and the slide's follow;its is carried since STRIAREVERSERATE SR9152).
    Rate,
    /// NLESIZEPOLICYUI (SR402): the editor's `size` verb named no [`SizePolicy`] word (or the wrong number of words).
    Policy,
    /// NLE5DRANGESAVE (SR723): both export marks set with the in mark not before the out mark.
    Marks, /** STRIAFREEZELEN (SR916): a `freeze` hold the one-tick hold rate cannot lay at exactly the asked length, or a hold length the `freeze` words cannot read. */ Hold, /** STRIAFREEZETHREE (SR9029): a `title-style` word naming no title style. */ Style,
    /// STRIAMARKERS (SR835): a marker already at that tick (or none there to remove; or markers out of tick order).
    Marker,
    /// STRIATRACKADDREMOVE (SR856): a tenth track of one kind (CMX channels run V..V9 and A..A9).
    Tracks,
    /// STRIACROP (SR867): a crop side past the frame, `l + r` or `t + b` not under 1000, or a malformed `crop` word.
    Crop,
    /// STRIAOPACITY (SR868): an opacity above [`OPAQUE`] percent, or a non-opaque clip on an audio track.
    Opacity,
    Grade, // STRIACOLORLIFT (SR869): a grade value outside -1000..=1000, or the `color` word misshapen
    /// STRIAPOSITIONSCALE (SR879): a placement off the frame (`x + s` or `y + s` past 1000, `s` 0) or a malformed `pip` / `scale` word.
    Xform,
    NoMarks(Unmarked), // STRIAINSERTMARKS (SR905): `insert-marked` / `overwrite-marked` with an export mark unset; SR10230: which one ([`EditError::no_marks`])
    InsertForm, // STRIAINSERTMARKS (SR905): an `insert` / `overwrite` word in a shape other than bare or `<reel> <in> <out>`
    Crossfade, // STRIATRACKORDERKEYS (SR922): a track reorder that would change an audio fade a video transition implies /** STRIAFREEZELEN (SR916): a `freeze` hold the one-tick hold rate cannot lay at exactly the asked length, or a hold length the `freeze` words cannot read. */ Hold,
    /// STRIAXFORMKEYS (SR9049): a placement key word with the playhead off the selected clip, a ninth point, or no point to remove.
    XKey,
    /// STRIAOPACITYKEYS (SR9048): no selected video clip under the playhead, a clip already at the most opacity points, or no point to clear there.
    /// STRIAPANAUTOMATION (SR9050): a clip's pan points are full ([`PAN_KEYS_MAX`]), or there is no point to clear.
    PanKey,
    NoPoint, // STRIAPOINTNAVALL (SR9150): no point of any kind that way (point_nav; `pip prev|next` since SR10152)
    /// STRIACLIPSWAP (SR9204): no clip beside the selected run on its track, a transition or audio fade on its edges, or a selection that is not one run on one track.
    Swap,
    /// STRIATRACKLOCK (SR9200): the edit would change a clip, transition or audio crossfade on a locked track.
    Locked,
    /// SR10225: a range edit on the unlocked tracks would leave a locked video track's transition paired with an audio
    /// cut too short for its crossfade; keeping the locked track as it is and making the edit cannot both hold.
    LockedJoin,
    Label, // STRIACLIPLABEL (SR9203): a label word that names no `CLIP_LABELS` colour (or a label past them) (file tail)
    Select, // STRIASELECTFWD (SR9216): no clip matches a select-fwd / select-back / select-track word
    NoLabel, // STRIACLIPLABELMORE (SR9227): a bare `select-label` with an unlabelled primary clip (file tail)
    /// STRIACLIPNAME (SR9221): a clip name longer than [`CLIP_NAME_MAX`] bytes or holding a control character.
    Name,
    /// STRIASNAPSHOT (SR9239): `snapshot-restore` named no kept snapshot (or `snapshot` / `snapshot-restore` named none).
    Snapshot,
    /// STRIASNAPSHOTFACE (SR9258): a snapshot name holding ':' or ',' (the stria-view witness splits its tokens on them).
    SnapshotName,
    SplitEvery, // STRIASPLITEVERY (SR9259): `split-every` with a length under 1 tick, a bad argument, or past SPLIT_EVERY_MAX pieces
    /// STRIAEXTRACTMARKS (SR9263): a range edit with nothing between its ticks (or `in >= out`).
    Range,
    /// STRIACLIPHEAL (SR9261): a heal whose pair is not a through edit (butted, one source continuing, every other field equal) or whose cut carries a transition.
    Heal,
    /// STRIACLIPDURATION (SR9286): a clip length under 1 tick, or a `duration` argument that is no tick count / timecode.
    Duration,
    /// STRIAGAPWORDS (SR9289): no gap on the track there (a tick a clip covers, or past the track's last clip).
    Gap,
    NoTransition, // STRIASELECTTRANSITIONS (SR9291): no transition on the timeline to step to
    /// STRIASELECTSHORT (SR9296): a `select-short` / `select-gaps-short` length that is not ticks or `HH:MM:SS:FF` of at least 1; nothing shorter than it found.
    ShortLength, NoShort,
    Match, // STRIAMATCHATTRS (SR9295): `match-attrs` with fewer than two selected clips, an unknown family word, or `opacity` named with only audio targets
    /// STRIAALIGNCLIPS (SR9306): an align with no primary clip, fewer than two selected, or every other pick on the primary's own track.
    Align,
    /// STRIAGOTOEDIT (SR9305): `goto-edit` with an empty undo stack.
    NoUndo,
    /// STRIAGOTOEDIT (SR9305): `goto-edit` when the last edit left the timeline equal to the undo top.
    Unchanged,
    Reset, // STRIAMATCHATTRSNOTE (SR9314): `reset-attrs` with nothing selected, an unknown family word, or `opacity` named with only audio clips
    MarkUnset, MarkEnd, // STRIAMARKSNUDGE (SR9312): a stepped mark that is not set; `marks-here` past the timeline's end
    /// STRIAGOTOREDO (SR9326): `goto-redo` with an empty redo stack.
    NoRedo,
    /// STRIACLIPCENTER (SR9323): `clip-center` with no selected clip.
    Center,
    /// STRIAALIGNMORE (SR9325): `align-here` with nothing selected, or with an extra word.
    AlignNone,
    /// STRIATRACKDUP (SR9320): no selected clip to name the track to duplicate, an extra word, or its kind already at [`TRACKS_PER_KIND`] tracks.
    TrackDup,
    /// STRIATRACKCLEAR (SR9321): `track-clear` with no selected clip and no row index, a row word that is not a number, or an extra word.
    TrackClear,
    /// STRIAGOTOSAVED (SR9344): `goto-saved` when the timeline equals the saved one.
    UnchangedSinceSave,
    EmptyProgramme, // STRIAMARKSALL (SR9352): `marks-all` on a programme with no clips (its end is 0)
    NoLink, // STRIALINKSELECT (SR9355): select-linked added no clip to the set
    /// STRIASOURCEPURGE (SR9350): `purge-unused` with every source played by some clip (nothing to remove).
    NothingUnused,
    /// STRIAGAPCLOSETRACKS (SR9351): closing every track's gaps would move an audio fade apart from the video transition it pairs with (or pair a new one).
    Pairing,
    LinkSplit, // STRIAGAPTRACKSLINK (SR9813): closing every track's gaps would move a linked clip by a different amount than its group's other members
    /// STRIACLIPFILLGAP (SR9361): no next clip on the selected clip's track, or it butts the selected clip (no gap to fill).
    NoGap,
    Attrs, // STRIAATTRSCLIP (SR9358): `attrs-copy` with nothing selected or an extra word; `attrs-paste` with an empty slot, nothing selected, an unknown family word, or `opacity` named with only audio targets
    OpacityKey, SameTrack, // STRIACLIPSTOTRACK (SR9381): `clips-to <label>` named the primary's own track (editor.rs tail)
    /// STRIACLIPCENTERMARKS (SR9390): `clip-center-marks` with the in or out mark unset.
    CenterMarks,
    /// STRIATRACKCUTMARKS (SR9407): `track-cut-marks` with a clip of the track straddling the in or the out mark.
    Straddle,
    SameAttrs, // STRIASELECTSAMEATTRS (SR9480): `select-same-attrs` found no other clip whose values equal the primary selected clip's
    NotKind, // STRIASELECTHEREKIND (SR9496): select-here's argument is not video or audio
    SameGain, // STRIASELECTSAMEFAMILY (SR9503): `select-same-attrs gain` found no other clip with the primary selected clip's gain
    SameFades, // STRIASELECTSAMEFAMILY (SR9503): `select-same-attrs fades` found no other clip with the primary selected clip's fades
    SameOpacity, // STRIASELECTSAMEFAMILY (SR9503): `select-same-attrs opacity` found no other video clip with the primary's opacity and points (an audio primary has none)
    OneTrack, // STRIADESELECTTRACK (SR9506): deselect-track found every selected clip on the primary's track
    LinkRate, // STRIALINKRATE (SR9866): a link mate of another speed cannot move its edge by those ticks
    SpeedLink, // STRIASPEEDRIPPLELINKED (SR9975): rspeed / speed (STRIASPEEDLINKED SR9997) on a link mate whose length change at that speed differs from the primary clip's
    Pitch, // STRIASPEEDPITCHPRESERVE (SR9921): a kept pitch on a reversed clip or one outside 0.25x..4x
    OffGrid, // STRIARATEOFFGRIDTEXT (SR9848): a cut, follow or fill that would split a source frame of a speed-changed clip
    FreezeBase, // STRIAFREEZETBTEXT (SR9864): a freeze / freeze-all on a timeline whose time base is not 1/fps (no whole-frame hold)
    DurationStep, // STRIACLIPDURSTEPRIPPLE (SR9878): a word after `duration-` / `duration+` that is not `ripple`
    HoldMix, // STRIAFREEZEMIX (SR9852): a freeze with the playhead inside a transition's mix (or under a transition to black), which a one-clip hold cannot show
    SwapFade, // STRIACLIPSWAPAUDIOPAIR (SR9873): a swap or reverse-order word (STRIACLIPREVERSEAUDIOPAIR SR9885) would change an implied audio fade on a track it does not move
    SplitCount, // STRIASPLITERRORWORD (SR9932): split-count with n under 2, a missing / bad / extra argument, a clip shorter than n ticks, or past SPLIT_EVERY_MAX pieces
    /// NOSEL-VERBS-ALL NV2 (LEDGER SR1390, the seat's Q3): a kind-3 / track word with nothing selected found no clip under the
    /// playhead on its target tracks ([`crate::editor::EditorState::acting_clip`]); its note says what to select.
    NothingUnder,
}

impl core::fmt::Display for EditError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            EditError::NoTrack => "no such track",
            EditError::NoClip => "no such clip",
            EditError::NothingUnder => "no such clip; nothing under the playhead (select the clip it acts on)", // NOSEL-VERBS-ALL NV2 (SR1390, Q3)
            EditError::NoSource => "no such source",
            EditError::Overlap => "clips overlap",
            EditError::OutOfSource => "past the source's end",
            EditError::Empty => "empty clip",
            EditError::Negative => "negative time",
            EditError::Kind => "video and audio tracks do not mix",
            EditError::Transition => "transition is not on a cut of a video track",
            EditError::Handle => "transition is longer than a clip's handle",
            EditError::Fade => "fades longer than the clip",
            EditError::Gain => "gain out of range",
            EditError::Rate => "rate is not a positive speed (a dwell or reverse)",
            EditError::Policy => "no such size policy (letterbox, fill, stretch, adopt)",
            EditError::Marks => "the in mark is not before the out mark", EditError::Hold => "no exact one-frame hold of that length", EditError::Style => "no such title style (size 1-50, align left / centre / right, ink RRGGBB)", // STRIAFREEZELEN (SR916), STRIAFREEZETHREE (SR9029)
            EditError::Marker => "one marker per tick (one is already there, or none is there to remove)",
            EditError::Tracks => "nine tracks of a kind at most (V1..V9, A1..A9)",
            EditError::Crop => "crop is l t r b in 1/1000 with l + r and t + b under 1000",
            EditError::Opacity => "opacity is a percent 0..=100, and video only",
            EditError::Grade => "color is b c s, each in -1000..=1000",
            EditError::Xform => "pip is x y and scale s in 1/1000 with x + s and y + s at most 1000",
            EditError::NoMarks(Unmarked::Both) => "no in or out mark is set", // STRIAINSERTMARKS (SR905); SR10225: the one text the mark words share
            EditError::NoMarks(Unmarked::In) => "no in mark is set", // SR10230: the refusal names the mark that is missing
            EditError::NoMarks(Unmarked::Out) => "no out mark is set", // SR10230
            EditError::InsertForm => "insert / overwrite take nothing or <reel> <in> <out>", // STRIAINSERTMARKS (SR905)
            EditError::Crossfade => "the reorder changes an audio crossfade a video transition implies", EditError::Hold => "no exact one-frame hold of that length", // STRIAFREEZELEN (SR916)
            EditError::XKey => "a placement key needs the playhead on the selected clip, at most 8 points, and a point there to remove, and a keyed clip for an ease (linear|in|out|inout)",
            EditError::OpacityKey => "no opacity key here: a selected video clip under the playhead, at most 8 keys, an ease linear|hold|in|out|inout", EditError::SameTrack => "the selection is already on that track", // STRIACLIPSTOTRACK (SR9381)
            EditError::PanKey => "pan points full, or no pan point there",
            EditError::NoPoint => "no point that way",
            EditError::Swap => "no clip beside it to swap with, a transition or fade on its edges or an implied audio fade inside it, or a selection that is not one run on one track",
            EditError::Locked => "the track is locked",
            EditError::LockedJoin => "a locked track's transition needs more of an audio clip than the edit leaves; unlock that track", // SR10225
            EditError::Label => "no such label (none, orange, red, yellow, green, cyan, blue, purple, pink, or 0..=8)", // STRIACLIPLABEL (SR9203)
            EditError::Select => "no clip to select there (from the playhead on the track, or every track)",
            EditError::NoLabel => "the selected clip has no label", // STRIACLIPLABELMORE (SR9227)
            EditError::Name => "a clip name is at most 32 bytes of text, no control characters",
            EditError::Snapshot => "no such snapshot (snapshot <name> keeps one)",
            EditError::SnapshotName => "a snapshot name holds no ':' or ',' (the witness splits on them)",
            EditError::SplitEvery => "split-every: a length of 1 tick or more, at most 256 pieces",
            EditError::Range => "lift / extract needs the in and out marks around some material",
            EditError::Heal => "not a through edit: one source continuing on the next tick, every other field equal, no transition on the cut",
            EditError::Duration => "a clip length is 1 or more ticks (or HH:MM:SS:FF)",
            EditError::Gap => "no gap on the track here",
            EditError::NoTransition => "no transition on the timeline", // STRIASELECTTRANSITIONS (SR9291)
            EditError::ShortLength => "a length is ticks or HH:MM:SS:FF, at least 1", EditError::NoShort => "nothing shorter than that length", // STRIASELECTSHORT (SR9296)
            EditError::Match => "match-attrs: select the clip to match and at least one more (gain, fades, opacity)",
            EditError::Align => "align needs the primary clip and a selected clip on another track",
            EditError::NoUndo => "no edit to go to: the undo stack is empty",
            EditError::Unchanged => "the last edit changed nothing on the timeline",
            EditError::Reset => "reset-attrs: select at least one clip (gain, fades, opacity)",
            EditError::MarkUnset => "that mark is not set", EditError::MarkEnd => "the marks would pass the timeline's end", // STRIAMARKSNUDGE (SR9312)
            EditError::NoRedo => "no edit to go to: the redo stack is empty",
            EditError::Center => "clip-center needs a selected clip",
            EditError::AlignNone => "align-end-here or align-here needs a selected clip, butt two on one track", // STRIACLIPSBUTT (SR9386): names butt; STRIAALIGNENDHERE (SR9348): names both playhead words
            EditError::TrackDup => "no track to duplicate: select a clip on it, at most 9 tracks of a kind",
            EditError::TrackClear => "no track to clear: select a clip on it, or name its row",
            EditError::UnchangedSinceSave => "nothing changed since the save",
            EditError::EmptyProgramme => "the programme is empty", // STRIAMARKSALL (SR9352)
            EditError::NoLink => "nothing linked to the selection to add",
            EditError::NothingUnused => "every reel is used",
            EditError::Pairing => "a paired audio fade would come apart: the tracks close by different amounts",
            EditError::LinkSplit => "a linked clip would come apart: the tracks close by different amounts", // STRIAGAPTRACKSLINK (SR9813)
            EditError::NoGap => "no gap beside the selected clip to fill",
            EditError::Attrs => "attrs: attrs-copy one selected clip, then attrs-paste onto selected clips (gain, fades, opacity)", // STRIAATTRSCLIP (SR9358)
            EditError::CenterMarks => "clip-center-marks needs the in and out marks",
            EditError::Straddle => "a clip straddles a mark: closing the span would cut it",
            EditError::SameAttrs => "no other clip matches the primary clip's values", // STRIASELECTSAMEATTRS (SR9480)
            EditError::NotKind => "not video or audio", // STRIASELECTHEREKIND (SR9496)
            EditError::SameGain => "no other clip matches the primary clip's gain", // STRIASELECTSAMEFAMILY (SR9503)
            EditError::SameFades => "no other clip matches the primary clip's fades", // STRIASELECTSAMEFAMILY (SR9503)
            EditError::SameOpacity => "no other clip matches the primary clip's opacity", // STRIASELECTSAMEFAMILY (SR9503)
            EditError::OneTrack => "every selected clip is on one track",
            EditError::LinkRate => "a linked clip at another speed cannot move its edge by that many ticks (trim or slip by a step it can land)", // STRIALINKRATE (SR9866); STRIALINKRATESLIP (SR10016): the slip door too
            EditError::SpeedLink => "a link mate would change length by another amount at that speed", // STRIASPEEDRIPPLELINKED (SR9975)
            EditError::Pitch => "pitch is kept only on a forward clip at 0.25x..4x (the stretch's range)", // STRIASPEEDPITCHPRESERVE (SR9921)
            EditError::OffGrid => "the cut would split a source frame of a speed-changed clip; move it by a frame or change the speed", // STRIARATEOFFGRIDTEXT (SR9848)
            EditError::FreezeBase => "a freeze needs a whole-frame time base (1/fps), and this timeline's is not one", // STRIAFREEZETBTEXT (SR9864)
            EditError::DurationStep => "a duration step is duration- or duration+, alone or with ripple", // STRIACLIPDURSTEPRIPPLE (SR9878)
            EditError::HoldMix => "the picture at the playhead is a transition's mix, which a freeze cannot hold (freeze on the transition's cut or past its end)", // STRIAFREEZEMIX (SR9852)
            EditError::SwapFade => "the edit would change an audio fade a video transition implies on a track it does not move (swap-next sync / swap-prev sync / reverse-order sync carry a mirroring audio track)", // STRIACLIPREVERSEAUDIOPAIR (SR9885); STRIACLIPREVERSESYNC (SR9898): one text names the three sync forms
            EditError::SplitCount => "split-count: one whole number n of 2 or more, each clip at least n ticks long, at most 256 pieces in all",
        })
    }
}

/// What the schedule needs to know about the media behind each source. `stria::nle::Sources` implements it over the
/// demuxer's own keyframe search; a KAT implements it over a fixed GOP.
pub trait SourceIndex {
    /// The source's length in timeline ticks, if known (clips past it are refused by [`schedule::schedule`]).
    fn duration(&self, src: SourceId) -> Option<i64>;
    /// The presentation time (ns from the source's start) of the last keyframe of the source's `kind` stream at or
    /// before `t_ns` — where a decoder must seek to show `t_ns`. `None` if the source has no such stream.
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64>;
    /// SOURCECADENCE (LEDGER SR1417): the presentation times of the source's video pictures inside `from_ns..to_ns`, on the
    /// SAME clock as [`SourceIndex::keyframe_ns`] (ns from the source's start: source tick 0 is 0), ascending. `None`: the
    /// source states none (a still, a title, an index that cannot say), so the schedule steps it on the grid. Asked per clip
    /// and per render range, so an indexed source answers for that stretch only (SOURCECADENCE-WINDOWED will ask by window
    /// with the same signature). The schedule sorts, dedupes and drops what lies outside the range (RENDERGUARD's rule).
    fn picture_times(&self, _src: SourceId, _from_ns: i64, _to_ns: i64) -> Option<alloc::vec::Vec<i64>> {
        None
    }
    /// LIVEGROW-CADENCE (LEDGER SR1480): the end (ns from the source's start, exclusive) of the stretch of the SOURCE that
    /// is buffered from `at_ns` on; `None`: `at_ns` is not buffered (a gap, or past what has arrived). It answers for the
    /// source, every track at once: the stretch where ALL of its tracks are buffered (their minimum). THE MINIMUM IS TAKEN
    /// BY THE SOURCE, once, for both answers: this one, and its runs' "not yet" (a growing source's video and audio runs
    /// answer `Ok(None)` at this same end, not at their own track's), so the picture and the sound park together whichever
    /// track arrived further. Read only while the source answers `Growing` (render::Source::growth): a growing source
    /// not buffered at a time WAITS there (HTML's stall at a gap; a growing source has no end, its end is `Ended`); a
    /// Fixed or Ended source is never asked (its hole plays through by today's rule). Default: everything is buffered.
    fn buffered(&self, _src: SourceId, _at_ns: i64) -> Option<i64> {
        Some(i64::MAX)
    }
}

impl Timeline {
    /// An empty timeline at an integer frame rate (one tick = one frame).
    pub fn new(fps: u32) -> Timeline {
        Timeline { tb: Timebase { num: 1, den: fps.max(1) as u64 }, sources: Vec::new(), tracks: Vec::new(), audio_xfades: Vec::new(), marks: (None, None), markers: Vec::new(), export_presets: Vec::new(), source_mon: None, through_marks: false }
    }
    /// The frame rate when the time base is `1/n`.
    pub fn fps(&self) -> Option<u32> {
        if self.tb.num == 1 && self.tb.den > 0 && self.tb.den <= u32::MAX as u64 { Some(self.tb.den as u32) } else { None }
    }
    /// Add a source (builder); its id is its index.
    pub fn add_source(&mut self, reel: &str, duration: i64) -> SourceId {
        let id = SourceId(self.sources.iter().map(|s| s.id.0 + 1).max().unwrap_or(0)); // STRIASOURCEPURGE (SR9350): the highest id plus one (== len on a dense timeline), so a purged timeline never mints a used id
        self.sources.push(Source { id, reel: String::from(reel), duration, size_policy: SizePolicy::Letterbox, title: None, title_style: TitleStyle::DEFAULT, seq_rate: None, seq_holes: false, seq_path: None, marks: (None, None), seq_size: None, media_path: None }); // STRIASEQRATEEDL (SR9053): no sequence rate; STRIASEQHOLES (SR9137): holes refused; STRIASEQPATH (SR9144): no pattern; STRIASEQRELINKUNDO (SR9196): no size
        id
    }
    /// Add an empty track (builder); returns its index.
    pub fn add_track(&mut self, kind: Kind) -> usize {
        self.tracks.push(Track { kind, clips: Vec::new(), transitions: Vec::new(), muted: false, solo: false, gain_cdb: 0, locked: false });
        self.tracks.len() - 1
    }
    pub fn source(&self, id: SourceId) -> Option<&Source> {
        self.sources.iter().find(|s| s.id == id)
    }
    pub fn source_by_reel(&self, reel: &str) -> Option<&Source> {
        self.sources.iter().find(|s| s.reel == reel)
    }
    /// A track's number within its kind, 1-based (V1, V2, A1 ...).
    pub fn track_number(&self, track: usize) -> Option<usize> {
        let k = self.tracks.get(track)?.kind;
        Some(self.tracks[..=track].iter().filter(|t| t.kind == k).count())
    }
    /// The index of the clip on `track` showing tick `t`.
    pub fn clip_at(&self, track: usize, t: i64) -> Option<usize> {
        self.tracks.get(track)?.clips.iter().position(|c| c.covers(t))
    }
    /// The first tick after the last clip on any track (0 when empty).
    pub fn end(&self) -> i64 {
        self.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.end()).max().unwrap_or(0)
    }

    /// Check every invariant (see the crate docs).
    pub fn validate(&self) -> Result<(), EditError> {
        for t in &self.tracks { if !(GAIN_MIN_CDB..=GAIN_MAX_CDB).contains(&t.gain_cdb) { return Err(EditError::Gain); } // STRIATRACKGAIN (SR864): a track's gain in the clip range
            let mut prev: Option<&Clip> = None;
            for c in &t.clips {
                let s = self.source(c.src).ok_or(EditError::NoSource)?;
                label_ok(c)?; opacity_ok(t.kind, c)?; if c.at < 0 || c.src_in < 0 { // STRIACLIPLABEL (SR9203): a label past `CLIP_LABELS` (file tail)
                    return Err(EditError::Negative);
                }
                if c.keep_pitch && c.rate_q16 != 0 && !c.pitch_kept_ok() { return Err(EditError::Pitch); } // STRIASPEEDPITCHPRESERVE (SR9921): a kept pitch only forward inside the stretch's range (file tail)
                if c.rate_q16 == 0 { return Err(EditError::Rate); } if c.src_in >= c.src_out { // STRIACLIPSPEED (SR829): rate 0 refused by name
                    return Err(EditError::Empty);
                }
                if c.src_out > s.duration {
                    return Err(EditError::OutOfSource);
                }
                if c.fade_in < 0 || c.fade_out < 0 || c.fade_in + c.fade_out > c.len() {
                    return Err(EditError::Fade);
                }
                grade_ok(t.kind, c)?; if !(GAIN_MIN_CDB..=GAIN_MAX_CDB).contains(&c.gain_cdb) { // STRIACOLORLIFT (SR869): the grade's range and kind rule (file tail)
                    return Err(EditError::Gain);
                }
                // An out-of-order pair always fails this too (prev.at > c.at implies prev.end > c.at).
                if prev.is_some_and(|p| p.end() > c.at) {
                    return Err(EditError::Overlap);
                }
                prev = Some(c);
            }
            self.validate_transitions(t)?;
        }
        self.validate_audio_xfades()?; self.validate_markers()?; // STRIAREVERSERATE (SR9152): a reversed clip carries its outgoing handle at any rate (Clip::handle_at, file tail)
        self.validate_audio_xfades()?; // STRIAREVERSERATE (SR9152): a reversed clip carries its outgoing handle at any rate (Clip::handle_at, file tail)
        Ok(())
    }

    /// NLE3: every transition sits on a cut between two butted clips of a video track, in `at` order, and fits the
    /// outgoing source's handle (`src_out + dur <= duration`) and the incoming clip (`dur <= len`).
    fn validate_transitions(&self, t: &Track) -> Result<(), EditError> {
        // NLE3b: an audio cut paired with a video transition crossfades, so its clips need the transition's handle too.
        if t.kind == Kind::Audio {
            for ci in 1..t.clips.len() {
                if let Some(x) = self.crossfade_of(&t.clips, ci) {
                    let (o, i) = (t.clips[ci - 1], t.clips[ci]);
                    let handle = o.handle_room(self.source(o.src).ok_or(EditError::NoSource)?.duration); // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (1x: duration - src_out) (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
                    if x.dur > i.len() || x.dur > handle {
                        return Err(EditError::Handle);
                    }
                }
            }
        }
        let mut last: Option<i64> = None;
        for x in &t.transitions {
            if t.kind != Kind::Video || x.dur < 1 || last.is_some_and(|l| x.at <= l) {
                return Err(EditError::Transition);
            }
            last = Some(x.at);
            let out = t.clips.iter().find(|c| c.end() == x.at);
            let inc = t.clips.iter().find(|c| c.at == x.at);
            if x.to_black {
                // NLE3cBLACK: to black: an outgoing clip, NO incoming one, its handle, and nothing starting inside the black.
                let (Some(o), None, false) = (out, inc, x.from_black) else { return Err(EditError::Transition) };
                let handle = o.handle_room(self.source(o.src).ok_or(EditError::NoSource)?.duration); // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (1x: duration - src_out) (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
                if x.dur > handle || t.clips.iter().any(|c| c.at > x.at && c.at < x.at + x.dur) {
                    return Err(EditError::Handle);
                }
                continue;
            }
            if x.from_black {
                // NLE3c: from black: an incoming clip and NO outgoing one (a cut with an outgoing is a plain transition).
                let (None, Some(i)) = (out, inc) else { return Err(EditError::Transition) };
                if x.dur > i.len() {
                    return Err(EditError::Handle);
                }
                continue;
            }
            let (Some(o), Some(i)) = (out, inc) else { return Err(EditError::Transition) };
            let handle = o.handle_room(self.source(o.src).ok_or(EditError::NoSource)?.duration); // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (1x: duration - src_out) (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
            if x.dur > i.len() || x.dur > handle {
                return Err(EditError::Handle);
            }
        }
        Ok(())
    }

    /// NLE3: put a transition on the cut at tick `at` of `track` (replacing one already there).
    pub fn add_transition(&self, track: usize, at: i64, kind: TransitionKind, dur: i64) -> Result<Timeline, EditError> {
        self.put_transition(track, Transition { at, kind, dur, from_black: false, to_black: false, ease: Ease::Linear, want: None })
    }

    /// NLE3c: put a transition FROM BLACK on the clip starting at tick `at` of `track` (no clip may end there).
    pub fn add_transition_from_black(&self, track: usize, at: i64, kind: TransitionKind, dur: i64) -> Result<Timeline, EditError> {
        self.put_transition(track, Transition { at, kind, dur, from_black: true, to_black: false, ease: Ease::Linear, want: None })
    }

    /// The one body of the two `add_transition` ops: replace whatever sits at `x.at`, keep `at` order, validate.
    fn put_transition(&self, track: usize, x: Transition) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        let x = tr.transitions.iter().find(|y| y.at == x.at).map_or(x, |y| Transition { ease: y.ease, ..x }); // NLEWIPES (SR679): a re-put keeps its ease
        tr.transitions.retain(|y| y.at != x.at);
        tr.transitions.push(x);
        tr.transitions.sort_by_key(|y| y.at);
        tl.validate()?;
        Ok(tl)
    }

    /// NLE3b: the video transition whose audio crossfade sits on the cut before clip `ci` of audio track `track`.
    /// THE PAIRING RULE: the audio clip `ci` and the one before it butt at a cut `at` where a video track (the topmost such, SR9977) carries a
    /// (not from-black) transition whose incoming clip has the same source and starts at `at`, and whose outgoing clip
    /// has the same source as the audio's outgoing and ends at `at`. `None`: a plain audio cut.
    pub fn audio_crossfade(&self, track: usize, ci: usize) -> Option<Transition> {
        let t = self.tracks.get(track)?;
        if t.kind != Kind::Audio {
            return None;
        }
        self.crossfade_of(&t.clips, ci)
    }

    fn crossfade_of(&self, clips: &[Clip], ci: usize) -> Option<Transition> {
        let (o, i) = (clips.get(ci.checked_sub(1)?)?, clips.get(ci)?);
        if o.end() != i.at {
            return None;
        }
        self.tracks.iter().rev().filter(|v| v.kind == Kind::Video).find_map(|v| { // STRIAXFADEPAIRTOP (SR9977): the topmost video track pairs, the one schedule::top shows
            let x = v.transitions.iter().find(|x| x.at == i.at && !x.from_black)?;
            let inc = v.clips.iter().any(|c| c.at == i.at && c.src == i.src);
            let out = v.clips.iter().any(|c| c.end() == i.at && c.src == o.src);
            (inc && out).then_some(*x)
        })
    }

    /// NLE3: take the transition off the cut at tick `at` of `track` (the cut is a plain cut again).
    pub fn remove_transition(&self, track: usize, at: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        let n = tr.transitions.len();
        tr.transitions.retain(|x| x.at != at);
        if tr.transitions.len() == n {
            return Err(EditError::Transition);
        }
        tl.validate()?;
        Ok(tl)
    }

    /// Lay `clip` on `track` in `mode` (see [`Mode`]).
    pub fn place(&self, track: usize, clip: Clip, mode: Mode) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        if clip.is_empty() {
            return Err(EditError::Empty);
        }
        let t = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        match mode {
            Mode::Insert | Mode::InsertAll => {
                if !cut_clean(t, clip.at) { return Err(EditError::OffGrid); } split_at(t, clip.at); // STRIACLIPSPEED (SR829): a rated clip cuts on its frame grid (file tail)
                for c in t.clips.iter_mut().filter(|c| c.at >= clip.at) {
                    c.at += clip.len();
                }
            }
            Mode::Overwrite => { if !cut_clean(t, clip.at) || !cut_clean(t, clip.end()) { return Err(EditError::OffGrid); } carve(t, clip.at, clip.end()) } // STRIACLIPSPEED (SR829)
        }
        t.clips.push(clip);
        sort(t);
        if mode == Mode::InsertAll { tl.ripple_others(track, clip.at, clip.len())?; } tl.retarget_transitions(self)?; tl.validate()?; // STRIAINSERTALLRATEDROOM (SR9841): the walk refuses an off-grid cut (file tail)
        if mode == Mode::InsertAll { tl = tl.ripple_markers(clip.at, clip.len()); } // STRIAINSERTALLMARKERS (SR9822): the markers ride the all-track insert (file tail)
        Ok(tl)
    }

    /// Cut the clip strictly spanning tick `t` into two at `t` (the halves show the same frames as before).
    pub fn split(&self, track: usize, t: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        if !tr.clips.iter().any(|c| c.at < t && t < c.end()) {
            return Err(EditError::NoClip);
        }
        if !cut_clean(tr, t) { return Err(EditError::OffGrid); } split_at(tr, t); // STRIACLIPSPEED (SR829): off the frame grid refused by name
        tl.validate()?;
        Ok(tl)
    }

    /// Move a clip's in point to source tick `src_in`; its timeline start moves with it, its out edge stays.
    pub fn trim_in(&self, track: usize, idx: usize, src_in: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?;
        c.at = trimmed_at(c, &Clip { src_in, ..*c }); // STRIACLIPSPEED (SR829): the out edge stays at any rate (1x: at += src_in - old src_in); STRIAREVERSEEDIT (SR9094): a reversed clip shows src_in at its END, so its start stays (file tail)
        c.src_in = src_in;
        tl.retarget_transitions(self)?; tl.fit_trimmed(track, idx); tl.validate()?;
        Ok(tl)
    }

    /// Move a clip's out point to source tick `src_out`; its timeline start stays.
    pub fn trim_out(&self, track: usize, idx: usize, src_out: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?; c.at = trimmed_at(c, &Clip { src_out, ..*c }); c.src_out = src_out; // STRIAREVERSEEDIT (SR9094): a reversed clip shows src_out at its START, so its end stays (file tail)
        tl.retarget_transitions(self)?; tl.fit_trimmed(track, idx); tl.validate()?;
        Ok(tl)
    }

    /// Remove a clip and close the hole: every later clip on the track moves earlier by its length.
    pub fn ripple_delete(&self, track: usize, idx: usize) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        if idx >= tr.clips.len() {
            return Err(EditError::NoClip);
        }
        let gone = tr.clips.remove(idx);
        for c in tr.clips.iter_mut().filter(|c| c.at >= gone.end()) {
            c.at -= gone.len();
        }
        tl.retarget_transitions(self)?; tl.validate()?;
        Ok(tl)
    }

    /// Remove a clip and leave the hole (no ripple).
    pub fn lift(&self, track: usize, idx: usize) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        if idx >= tr.clips.len() {
            return Err(EditError::NoClip);
        }
        tr.clips.remove(idx);
        tl.retarget_transitions(self)?; tl.validate()?;
        Ok(tl)
    }

    /// Move a clip to tick `to_at` on track `to_track` (the same track or another of its kind); refused if it would
    /// overlap a clip there.
    pub fn move_clip(&self, track: usize, idx: usize, to_track: usize, to_at: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let (from_kind, to_kind) = match (tl.tracks.get(track), tl.tracks.get(to_track)) {
            (Some(a), Some(b)) => (a.kind, b.kind),
            _ => return Err(EditError::NoTrack),
        };
        if from_kind != to_kind {
            return Err(EditError::Kind);
        }
        if idx >= tl.tracks[track].clips.len() {
            return Err(EditError::NoClip);
        }
        let mut c = tl.tracks[track].clips.remove(idx);
        c.at = to_at;
        tl.tracks[to_track].clips.push(c);
        sort(&mut tl.tracks[to_track]);
        tl.retarget_transitions(self)?; tl.validate()?;
        Ok(tl)
    }

    /// NLE4: set a clip's audio gain (centi-dB).
    pub fn set_gain(&self, track: usize, idx: usize, gain_cdb: i32) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.gain_cdb = gain_cdb;
        tl.validate()?;
        Ok(tl)
    }

    /// NLE4: set a clip's fades (ticks); refused when they are negative or together longer than the clip.
    pub fn set_fades(&self, track: usize, idx: usize, fade_in: i64, fade_out: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?;
        (c.fade_in, c.fade_out) = (fade_in, fade_out);
        tl.validate()?;
        Ok(tl)
    }

    /// EDITMAP (LEDGER SR223): lay one stream's edit list (demux_core's [`demux_core::EditSegment`]s, every `elst` entry)
    /// on `track` as clips of `src`. `media` is the stream's time base and `origin_ns` its first presentation time (source
    /// tick 0, vplay's rule), so a segment's `media_pts` maps to source tick `from_ns(media.to_ns(media_pts) - origin_ns)`.
    /// An empty edit is a gap (the later segments' `start_ns` already count it); a media segment is a clip at
    /// `from_ns(start_ns)` lasting to `from_ns(start_ns + duration_ns)` (duration 0 = the rest of the source; a segment
    /// rounding to no tick is skipped; a `src_out` one tick past the source, rounding, is clamped to it); a rate <= 0 is
    /// [`EditError::Rate`] at rate 0, a negative rate the same window as its magnitude played backwards (STRIAREVERSEHANDLE SR9130), a positive rate a clip at that `rate_q16` covering `(end - at) * rate` source ticks (STRIACLIPSPEED SR829). An empty list is the identity: the whole source at tick 0.
    pub fn lay_edit_list(&self, track: usize, src: SourceId, edits: &[demux_core::EditSegment], media: Timebase, origin_ns: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let dur = tl.source(src).ok_or(EditError::NoSource)?.duration;
        let tb = tl.tb;
        let t = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        if edits.is_empty() {
            t.clips.push(Clip::new(src, 0, dur, 0));
        }
        for e in edits {
            let Some(pts) = e.media_pts else { continue };
            if e.rate == 0 { // STRIACLIPSPEED (SR829): a positive rate lays a rated clip; a dwell stays refused; STRIAREVERSEHANDLE (SR9130): a negative rate lays a reversed one
                return Err(EditError::Rate);
            }
            let at = tb.from_ns(e.start_ns);
            let src_in = tb.from_ns(media.to_ns(pts).saturating_sub(origin_ns));
            let mut src_out = if e.duration_ns == 0 {
                dur
            } else {
                let end = tb.from_ns(e.start_ns.saturating_add(i64::try_from(e.duration_ns).unwrap_or(i64::MAX)));
                src_in + scale_q16(end - at, e.rate.unsigned_abs()) // STRIACLIPSPEED (SR829): the timeline span at the segment's rate (1x: end - at)
            };
            if src_out == dur + 1 {
                src_out = dur;
            }
            if src_out > src_in {
                t.clips.push(Clip::new(src, src_in, src_out, at).at_rate(e.rate.unsigned_abs()).reversed(e.rate < 0)); // STRIACLIPSPEED (SR829); STRIAREVERSEHANDLE (SR9130): the sign is reverse
            }
        }
        sort(t);
        tl.validate()?;
        Ok(tl)
}

    /// NLE3E (LEDGER SR225): after an op moved clips, move every transition of `before` to where its cut now is. A cut
    /// is known by its clips' SOURCE edges (clips have no ids): the incoming's `(src, src_in)` and the outgoing's
    /// `(src, src_out)` (from black: no clip ends at the cut). The match nearest the old tick wins (ties: the earlier).
    /// A cut that no longer exists (a clip deleted, moved or trimmed at the cut, a clip inserted into it) is REFUSED by
    /// name, `EditError::Transition`, never dropped: the op did not name the transition. `validate` stays the one gate.
    fn retarget_transitions(&mut self, before: &Timeline) -> Result<(), EditError> {
        for (k, bt) in before.tracks.iter().enumerate() {
            if bt.transitions.is_empty() {
                // SR9837 round eight: the reference has none here, so neither has the result (SR998's `carry_cuts` takes a carried cut's transition off its old track)
                if let Some(t) = self.tracks.get_mut(k) {
                    t.transitions.clear();
                }
                continue;
            }
            let clips = &self.tracks.get(k).ok_or(EditError::NoTrack)?.clips;
            let mut moved = Vec::with_capacity(bt.transitions.len());
            for x in &bt.transitions {
                if x.to_black { moved.push(Transition { at: black_cut(bt, clips, x)?, ..*x }); continue; } // NLE3cBLACK
                let at = moved_cut(bt, clips, x.at)?; // NLEXFADEPOWER (SR678): the matcher moved to the file tail, shared
                moved.push(Transition { at, ..*x });
            }
            moved.sort_by_key(|y| y.at);
            self.tracks[k].transitions = moved;
        }
        self.retarget_audio_xfades(before)?;
        Ok(())
    }

    /// NLE2c: ripple-delete every clip in `picks` (`(track, idx)`, indices into `self`) as ONE edit: [`Timeline::ripple_delete`]
    /// applied per pick in descending `(track, idx)` order on the running value. Any refusal refuses the whole set.
    pub fn ripple_delete_many(&self, picks: &[(usize, usize)]) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for (t, i) in picks_desc(self, picks)? {
            tl = tl.ripple_delete(t, i)?;
        }
        Ok(tl)
    }

    /// NLE2c: lift every clip in `picks` as ONE edit ([`Timeline::lift`] per pick, descending; the holes stay).
    pub fn lift_many(&self, picks: &[(usize, usize)]) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for (t, i) in picks_desc(self, picks)? {
            tl = tl.lift(t, i)?;
        }
        Ok(tl)
    }

    /// NLE2c: move every clip in `picks` by `delta` ticks on its own track as ONE transaction: all leave, all land, ONE
    /// `validate` (an overlap, a negative `at` or a pinned transition refuses the whole set). Butted clips move together,
    /// where a sequence of [`Timeline::move_clip`]s would trip on an intermediate overlap.
    pub fn move_many(&self, picks: &[(usize, usize)], delta: i64) -> Result<Timeline, EditError> {
        let order = picks_desc(self, picks)?;
        let mut tl = self.clone();
        let mut moved: Vec<(usize, Clip)> = Vec::new();
        for (t, i) in order {
            let mut c = tl.tracks[t].clips.remove(i);
            c.at = c.at.saturating_add(delta);
            moved.push((t, c));
        }
        for (t, c) in moved {
            tl.tracks[t].clips.push(c);
        }
        for t in &mut tl.tracks {
            sort(t);
        }
        tl.validate()?;
        Ok(tl)
    }

    /// NLE3cBLACK (LEDGER SR323): put a transition TO BLACK on the clip ending at tick `at_end` of `track` (no clip may
    /// start there): ticks `at_end..at_end + dur` show the outgoing's handle mixed with black, in the track's gap.
    pub fn add_transition_to_black(&self, track: usize, at_end: i64, kind: TransitionKind, dur: i64) -> Result<Timeline, EditError> {
        self.put_transition(track, Transition { at: at_end, kind, dur, from_black: false, to_black: true, ease: Ease::Linear, want: None })
    }
}

fn clip_mut(tl: &mut Timeline, track: usize, idx: usize) -> Result<&mut Clip, EditError> {
    tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?.clips.get_mut(idx).ok_or(EditError::NoClip)
}

fn sort(t: &mut Track) {
    t.clips.sort_by_key(|c| c.at);
}

/// Split the clip strictly spanning `t` (if any) into `..t` and `t..`. Both halves keep the gain; the head keeps the
/// fade-in and the tail the fade-out, each clamped to its half (a split inside a fade shortens it, never invalidly).
fn split_at(t: &mut Track, at: i64) {
    if let Some(i) = t.clips.iter().position(|c| c.at < at && at < c.end()) {
        let c = t.clips[i];
        let (h, w) = cut_halves(&c, at); // STRIACLIPSPEED (SR829): the source tick tick `at` shows (1x: src_in + (at - c.at)); STRIAREVERSEEDIT (SR9094): THE cut, either direction (file tail)
        let head = &mut t.clips[i];
        head.src_in = h.src_in; head.src_out = h.src_out; // STRIAREVERSEEDIT (SR9094)
        head.fade_in = c.fade_in.min(head.len());
        head.fade_out = 0;
        let tail = Clip { fade_in: 0, ..w }; // STRIAREVERSEEDIT (SR9094): the tail half from `at` (forward: src_in = the cut)
        let tail = Clip { fade_out: c.fade_out.min(tail.len()), ..tail };
        t.clips.insert(i + 1, tail);
    }
}

/// Remove timeline ticks `a..b` from a track's clips (trimming or splitting what spans the edges).
fn carve(t: &mut Track, a: i64, b: i64) {
    split_at(t, a);
    split_at(t, b);
    t.clips.retain(|c| !(c.at >= a && c.end() <= b));
}

/// NLE2c: a set of `(track, idx)` picks checked against `tl` (none -> `NoClip`, a bad track -> `NoTrack`, a bad index ->
/// `NoClip`), deduped and sorted descending so removing them one by one never shifts a later pick.
fn picks_desc(tl: &Timeline, picks: &[(usize, usize)]) -> Result<Vec<(usize, usize)>, EditError> {
    if picks.is_empty() {
        return Err(EditError::NoClip);
    }
    for &(t, i) in picks {
        if i >= tl.tracks.get(t).ok_or(EditError::NoTrack)?.clips.len() {
            return Err(EditError::NoClip);
        }
    }
    let mut v = picks.to_vec();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v.dedup();
    Ok(v)
}

/// NLE3cBLACK (LEDGER SR323): where a transition TO black on track `bt` (before an op) sits after it, among the op's
/// `clips`: its cut is known by the outgoing's `(src, src_out)` and by nothing starting at that clip's end. The match
/// nearest the old tick wins (ties: the earlier); none is the cut gone, refused by name like `retarget_transitions`.
fn black_cut(bt: &Track, clips: &[Clip], x: &Transition) -> Result<i64, EditError> {
    let out = bt.clips.iter().find(|c| c.end() == x.at).ok_or(EditError::Transition)?;
    clips
        .iter()
        .filter(|o| o.src == out.src && o.src_out == out.src_out)
        .map(|o| o.end())
        .filter(|&at| !clips.iter().any(|c| c.at == at))
        .min_by_key(|&at| ((at - x.at).abs(), at))
        .ok_or(EditError::Transition)
}

// ── EXPORTCOLOURPRIM (rmbp-ledger B979): the export's file primaries / transfer (handlers.md §5 NLEPROBE-HDR's EXPORT-COLOUR-PRIM) ──
// The mix converts each reel to R'G'B' by its own matrix and no primaries conversion exists (MIX-PRIMARIES owed), so an
// export can state ONE primaries / transfer pair only when every reel it cuts states the same one.
impl Timeline {
    /// The H.273 (primaries, transfer) every source a video-track clip cuts states, when all of them state one and the same
    /// pair; (2, 2) unspecified when one differs, one states no colour, or no video clip exists. `colour` is the face's reel
    /// colour: Stria's `Sources::open_report(id).colour`, the kernel's EDL reel's opened `Track::colour`.
    pub fn reels_colour(&self, colour: impl Fn(SourceId) -> Option<demux_core::colour::Colour>) -> (u8, u8) {
        let mut pair = None;
        for c in self.tracks.iter().filter(|t| t.kind == Kind::Video).flat_map(|t| t.clips.iter()).filter(|c| self.source(c.src).map_or(true, |s| s.title.is_none())) { // STRIAKTITLESTYLE (LEDGER SR9100): a generated title states no colour and contributes none
            let Some(p) = colour(c.src).map(|k| (k.primaries, k.transfer)) else { return (2, 2) };
            if *pair.get_or_insert(p) != p {
                return (2, 2);
            }
        }
        pair.unwrap_or((2, 2))
    }
}

// ── NLESIZEPOLICY (LEDGER SR394): a reel's size policy (handlers.md §5 NLEPROBE-HDR's NLE-SIZE-POLICY) ──────────────────────
// A reel whose frames change size mid-stream (AV1INBANDSIZE SR379) shows each frame in the reel's FIRST size; how is the
// reel's property, ONE per source, stored by the one EDL codec as `* UNA SIZE <reel> <policy>` (absent = Letterbox, so every
// EDL written before it is byte-identical). [`SizePolicy::place`] is the ONE geometry over yuv_core::scale's ONE `fit`; the
// editor's `view::Canvas::blit_policy` samples through yuv_core::scale's `nearest_rows`, Stria's render (`stria::nle`
// `reel_rgba`) and the kernel's EDL export (`video/export.rs` `Exp::sized`) both read the reel's policy from here.

/// How a frame of another size than its reel's first size is shown in the reel's box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizePolicy {
    /// Aspect kept, centred, bars (SR384's rule): the default.
    #[default]
    Letterbox,
    /// Aspect kept, the box covered, the source's overflow cropped centred.
    Fill,
    /// The whole frame scaled to the whole box (aspect not kept).
    Stretch,
    /// The frame keeps its own size: honoured by a run whose sink takes any size, refused by name by an export (an mp4
    /// track holds one size). Placed into a box (a transition's mix), it places as [`SizePolicy::Letterbox`].
    Adopt,
}

/// Where a `sw x sh` frame goes in a `dw x dh` box: the source rect sampled and the box rect it fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub src: yuv_core::scale::Rect,
    pub dst: yuv_core::scale::Rect,
}

impl SizePolicy {
    /// NLESIZEPOLICYUI (SR402): every policy, in the face's cycle order (the ONE list `from_name` and `next` read).
    pub const ALL: [SizePolicy; 4] = [SizePolicy::Letterbox, SizePolicy::Fill, SizePolicy::Stretch, SizePolicy::Adopt];
    /// NLESIZEPOLICYUI (SR402): the policy after this one in [`SizePolicy::ALL`] (Adopt wraps to Letterbox): the face's cycle.
    pub fn next(self) -> SizePolicy {
        let i = SizePolicy::ALL.iter().position(|&p| p == self).unwrap_or(0);
        SizePolicy::ALL[(i + 1) % SizePolicy::ALL.len()]
    }
    /// The policy's word: the EDL's `* UNA SIZE` token and the wire's `fit=`.
    pub fn name(self) -> &'static str {
        match self {
            SizePolicy::Letterbox => "letterbox",
            SizePolicy::Fill => "fill",
            SizePolicy::Stretch => "stretch",
            SizePolicy::Adopt => "adopt",
        }
    }
    /// The policy a word names (ASCII case ignored).
    pub fn from_name(s: &str) -> Option<SizePolicy> {
        SizePolicy::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(s))
    }
    /// THE GEOMETRY: a `sw x sh` frame in a `dw x dh` box (all four > 0). Letterbox: the whole frame into
    /// `yuv_core::scale::fit(sw, sh, dw, dh)`; Fill: the box's aspect centred inside the frame (`fit(dw, dh, sw, sh)`) into
    /// the whole box; Stretch: the whole frame into the whole box; Adopt: as Letterbox (see [`SizePolicy::Adopt`]).
    pub fn place(self, sw: usize, sh: usize, dw: usize, dh: usize) -> Place {
        let whole = |w, h| yuv_core::scale::Rect { w, h, x: 0, y: 0 };
        match self {
            SizePolicy::Letterbox | SizePolicy::Adopt => Place { src: whole(sw, sh), dst: yuv_core::scale::fit(sw, sh, dw, dh) },
            SizePolicy::Fill => Place { src: yuv_core::scale::fit(dw, dh, sw, sh), dst: whole(dw, dh) },
            SizePolicy::Stretch => Place { src: whole(sw, sh), dst: whole(dw, dh) },
        }
    }
}

impl Timeline {
    /// NLESIZEPOLICY (SR394): the same timeline with source `src`'s size policy `p` (the property's edit; the editor's `size`
    /// verb drives it, NLESIZEPOLICYUI SR402: `editor::EditorState::set_size_policy`). [`EditError::NoSource`] when the timeline holds no such source.
    pub fn set_size_policy(&self, src: SourceId, p: SizePolicy) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?.size_policy = p;
        Ok(tl)
    }
}

// ---- NLEWIPES (LEDGER SR679): the transition's easing curve and the SMPTE codes refused by name (named tail block) ----

/// NLEWIPES (LEDGER SR679): a transition's easing curve over the incoming's weight `t` (the schedule's [`schedule::Frac`]),
/// applied ONCE where the schedule makes `t` (`vmix_for`, `black_step`), so the dissolve weight and every wipe mask in
/// both callers of [`vmix::mix_step`] read the eased value. Exact rationals, no float. The EDL's `* UNA EASE` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ease {
    /// `t` itself (the default; no EDL line).
    #[default]
    Linear,
    /// `t^2` (`* UNA EASE in`).
    In,
    /// `1 - (1 - t)^2` (`* UNA EASE out`).
    Out,
    /// smoothstep `3 t^2 - 2 t^3` (`* UNA EASE inout`).
    InOut,
}

impl Ease {
    /// Every curve, in the EDL's word order.
    pub const ALL: [Ease; 4] = [Ease::Linear, Ease::In, Ease::Out, Ease::InOut];
    /// The eased weight of `t = num / den` as an exact fraction (Linear returns `t` unchanged, the same `Frac`).
    pub fn apply(self, t: schedule::Frac) -> schedule::Frac {
        let (n, d) = (t.num, t.den);
        match self {
            Ease::Linear => t,
            Ease::In => schedule::Frac { num: n * n, den: d * d },
            Ease::Out => schedule::Frac { num: 2 * n * d - n * n, den: d * d },
            Ease::InOut => schedule::Frac { num: 3 * n * n * d - 2 * n * n * n, den: d * d * d },
        }
    }
    /// The EDL word (`linear` is never written).
    pub fn name(self) -> &'static str {
        match self {
            Ease::Linear => "linear",
            Ease::In => "in",
            Ease::Out => "out",
            Ease::InOut => "inout",
        }
    }
    /// The curve a word names (ASCII case ignored).
    pub fn from_name(s: &str) -> Option<Ease> {
        Ease::ALL.into_iter().find(|e| e.name().eq_ignore_ascii_case(s))
    }
}

impl WipeDir {
    /// NLEWIPES (LEDGER SR679): the published SMPTE 258M codes (W3C SMIL 3.0 Transition Effects, Table 1) that
    /// [`WipeDir::from_code`] REFUSES, each by its SMIL type / subtype: the illustration fixes a parameter the name does not
    /// (where the boxes start, a vee's depth, a zig-zag's teeth, a polygon's proportions, a sweep's pivot, a matrix grid).
    pub const REFUSED: &'static [(u16, &'static str)] = &[
        (8, "fourBoxWipe cornersOut"),
        (48, "miscDiagonalWipe doubleDiamond"),
        (61, "veeWipe down"),
        (62, "veeWipe left"),
        (63, "veeWipe up"),
        (64, "veeWipe right"),
        (65, "barnVeeWipe down"),
        (66, "barnVeeWipe left"),
        (67, "barnVeeWipe up"),
        (68, "barnVeeWipe right"),
        (71, "zigZagWipe leftToRight"),
        (72, "zigZagWipe topToBottom"),
        (73, "barnZigZagWipe vertical"),
        (74, "barnZigZagWipe horizontal"),
        (103, "triangleWipe up"),
        (104, "triangleWipe right"),
        (105, "triangleWipe down"),
        (106, "triangleWipe left"),
        (107, "arrowHeadWipe up"),
        (108, "arrowHeadWipe right"),
        (109, "arrowHeadWipe down"),
        (110, "arrowHeadWipe left"),
        (111, "pentagonWipe up"),
        (112, "pentagonWipe down"),
        (113, "hexagonWipe horizontal"),
        (114, "hexagonWipe vertical"),
        (120, "ellipseWipe horizontal"),
        (121, "ellipseWipe vertical"),
        (122, "eyeWipe horizontal"),
        (123, "eyeWipe vertical"),
        (124, "roundRectWipe horizontal"),
        (125, "roundRectWipe vertical"),
        (127, "starWipe fourPoint"),
        (128, "starWipe fivePoint"),
        (129, "starWipe sixPoint"),
        (130, "miscShapeWipe heart"),
        (131, "miscShapeWipe keyhole"),
        (221, "singleSweepWipe clockwiseTop"),
        (222, "singleSweepWipe clockwiseRight"),
        (223, "singleSweepWipe clockwiseBottom"),
        (224, "singleSweepWipe clockwiseLeft"),
        (225, "doubleSweepWipe parallelVertical"),
        (226, "doubleSweepWipe parallelDiagonal"),
        (227, "doubleSweepWipe oppositeVertical"),
        (228, "doubleSweepWipe oppositeHorizontal"),
        (231, "fanWipe top"),
        (232, "fanWipe right"),
        (233, "fanWipe bottom"),
        (234, "fanWipe left"),
        (235, "doubleFanWipe fanInVertical"),
        (236, "doubleFanWipe fanInHorizontal"),
        (241, "singleSweepWipe clockwiseTopLeft"),
        (242, "singleSweepWipe counterClockwiseBottomLeft"),
        (243, "singleSweepWipe clockwiseBottomRight"),
        (244, "singleSweepWipe counterClockwiseTopRight"),
        (245, "doubleSweepWipe parallelDiagonalTopLeft"),
        (246, "doubleSweepWipe parallelDiagonalBottomLeft"),
        (251, "saloonDoorWipe top"),
        (252, "saloonDoorWipe left"),
        (253, "saloonDoorWipe bottom"),
        (254, "saloonDoorWipe right"),
        (261, "windshieldWipe right"),
        (262, "windshieldWipe up"),
        (263, "windshieldWipe vertical"),
        (264, "windshieldWipe horizontal"),
        (301, "snakeWipe topLeftHorizontal"),
        (302, "snakeWipe topLeftVertical"),
        (303, "snakeWipe topLeftDiagonal"),
        (304, "snakeWipe topRightDiagonal"),
        (305, "snakeWipe bottomRightDiagonal"),
        (306, "snakeWipe bottomLeftDiagonal"),
        (310, "spiralWipe topLeftClockwise"),
        (311, "spiralWipe topRightClockwise"),
        (312, "spiralWipe bottomRightClockwise"),
        (313, "spiralWipe bottomLeftClockwise"),
        (314, "spiralWipe topLeftCounterClockwise"),
        (315, "spiralWipe topRightCounterClockwise"),
        (316, "spiralWipe bottomRightCounterClockwise"),
        (317, "spiralWipe bottomLeftCounterClockwise"),
        (320, "parallelSnakesWipe verticalTopSame"),
        (321, "parallelSnakesWipe verticalBottomSame"),
        (322, "parallelSnakesWipe verticalTopLeftOpposite"),
        (323, "parallelSnakesWipe verticalBottomLeftOpposite"),
        (324, "parallelSnakesWipe horizontalLeftSame"),
        (325, "parallelSnakesWipe horizontalRightSame"),
        (326, "parallelSnakesWipe horizontalTopLeftOpposite"),
        (327, "parallelSnakesWipe horizontalTopRightOpposite"),
        (328, "parallelSnakesWipe diagonalBottomLeftOpposite"),
        (329, "parallelSnakesWipe diagonalTopLeftOpposite"),
        (340, "boxSnakesWipe twoBoxTop"),
        (341, "boxSnakesWipe twoBoxBottom"),
        (342, "boxSnakesWipe twoBoxLeft"),
        (343, "boxSnakesWipe twoBoxRight"),
        (344, "boxSnakesWipe fourBoxVertical"),
        (345, "boxSnakesWipe fourBoxHorizontal"),
        (350, "waterfallWipe verticalLeft"),
        (351, "waterfallWipe verticalRight"),
        (352, "waterfallWipe horizontalLeft"),
        (353, "waterfallWipe horizontalRight"),
    ];
    /// NLEWIPES: the SMIL type / subtype of a published code [`WipeDir::from_code`] refuses (`None`: built, or not in the table).
    pub fn refused(code: u16) -> Option<&'static str> {
        WipeDir::REFUSED.iter().find(|r| r.0 == code).map(|r| r.1)
    }
}

// ---- NLEXFADEPOWER (LEDGER SR678): the crossfade curve, the explicit audio-only crossfade and the BL audio fades (named tail block) ----
// A crossfade's weights come from ONE fn, `schedule::xfade_weight(curve, p)` over the linear phase. An audio cut's fade
// is read through ONE accessor, `Timeline::crossfade_at`: an explicit record (CMX's A-only `D` event) first, else the
// crossfade a video transition implies (NLE3b's pairing, linear), else a fade FROM silence under a video transition from
// black. `Timeline::fade_to_silence` is its to-black twin: the outgoing's handle fades out in the gap after the clip.

/// NLEXFADEPOWER: a crossfade's weight curve. `Linear` (the default, NLE3b's ramp: the weights sum to `ENV_ONE`) or
/// `EqualPower` (`w_in = sin(pi t / 2)`, `w_out = cos(pi t / 2)`: the squares sum to `ENV_ONE^2`); `* UNA XFADE EQUAL` in
/// the [`edl`], absent = linear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    #[default]
    Linear,
    EqualPower,
}

/// NLEXFADEPOWER: an explicit audio crossfade on the cut at tick `at` of audio track `track` (the outgoing clip ends
/// there, the incoming starts there), lasting `dur` ticks from the cut like a [`Transition`]: the outgoing's handle
/// `src_out..src_out + dur` under the falling weight, the incoming's first `dur` ticks under the rising one. Where a video
/// transition already implies a crossfade on that cut, the record overrides it (its `dur` and `curve`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioXfade {
    pub track: usize,
    pub at: i64,
    pub dur: i64,
    pub curve: Curve,
}

/// NLEXFADEPOWER: what the other side of an audio fade is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Partner {
    /// The outgoing clip's handle (a crossfade: two layers).
    Clip,
    /// Silence (a BL transition's audio: one layer, no partner to decode).
    Silence,
}

/// NLEXFADEPOWER: the fade on an audio cut, derived or explicit: over ticks `at..at + dur`, weighted by `curve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Crossfade {
    pub at: i64,
    pub dur: i64,
    pub curve: Curve,
    pub partner: Partner,
}

impl Timeline {
    /// NLEXFADEPOWER: THE fade on the HEAD of clip `ci` of audio track `track`: an explicit [`AudioXfade`] on its cut,
    /// else the crossfade a video transition implies ([`Timeline::audio_crossfade`]'s pairing, linear), else, when no
    /// clip ends at its start, a fade FROM silence under a video transition from black whose incoming clip has the same
    /// source and starts there (linear). `None`: a plain start.
    pub fn crossfade_at(&self, track: usize, ci: usize) -> Option<Crossfade> {
        let t = self.tracks.get(track)?;
        if t.kind != Kind::Audio {
            return None;
        }
        let i = t.clips.get(ci)?;
        if ci > 0 && t.clips[ci - 1].end() == i.at {
            if let Some(x) = self.audio_xfades.iter().find(|x| x.track == track && x.at == i.at) {
                return Some(Crossfade { at: x.at, dur: x.dur, curve: x.curve, partner: Partner::Clip });
            }
            return self.crossfade_of(&t.clips, ci).map(|x| Crossfade { at: x.at, dur: x.dur, curve: Curve::Linear, partner: Partner::Clip });
        }
        self.black_pair(i.at, i.src, true).map(|dur| Crossfade { at: i.at, dur, curve: Curve::Linear, partner: Partner::Silence })
    }

    /// NLEXFADEPOWER: the fade TO silence after clip `ci` of audio track `track`: no clip starts at its end, and a video
    /// transition to black sits there whose outgoing clip has the same source and ends there. The clip's handle plays on
    /// in the gap `at..at + dur` under the falling weight (linear).
    pub fn fade_to_silence(&self, track: usize, ci: usize) -> Option<Crossfade> {
        let t = self.tracks.get(track)?;
        if t.kind != Kind::Audio {
            return None;
        }
        let o = t.clips.get(ci)?;
        if t.clips.iter().any(|c| c.at == o.end()) {
            return None;
        }
        self.black_pair(o.end(), o.src, false).map(|dur| Crossfade { at: o.end(), dur, curve: Curve::Linear, partner: Partner::Silence })
    }

    /// The duration of the video transition from black (`from`) whose incoming clip of source `src` starts at `at`, or to
    /// black whose outgoing clip of source `src` ends at `at`.
    fn black_pair(&self, at: i64, src: SourceId, from: bool) -> Option<i64> {
        self.tracks.iter().rev().filter(|v| v.kind == Kind::Video).find_map(|v| { // STRIAXFADEPAIRTOP (SR9977): the topmost video track pairs, the one schedule::top shows
            let x = v.transitions.iter().find(|x| x.at == at && if from { x.from_black } else { x.to_black })?;
            let clip = v.clips.iter().any(|c| c.src == src && if from { c.at == at } else { c.end() == at });
            clip.then_some(x.dur)
        })
    }

    /// NLEXFADEPOWER: put an explicit audio crossfade on the cut at tick `at` of audio track `track` (replacing one there).
    pub fn add_audio_xfade(&self, track: usize, at: i64, dur: i64, curve: Curve) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.tracks.get(track).ok_or(EditError::NoTrack)?;
        tl.audio_xfades.retain(|x| !(x.track == track && x.at == at));
        tl.audio_xfades.push(AudioXfade { track, at, dur, curve });
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        tl.validate()?;
        Ok(tl)
    }

    /// NLEXFADEPOWER: take the explicit audio crossfade off the cut at tick `at` of `track` (none there: `Transition`).
    pub fn remove_audio_xfade(&self, track: usize, at: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let n = tl.audio_xfades.len();
        tl.audio_xfades.retain(|x| !(x.track == track && x.at == at));
        if tl.audio_xfades.len() == n {
            return Err(EditError::Transition);
        }
        tl.validate()?;
        Ok(tl)
    }

    /// NLEXFADEPOWER: every explicit record is in `(track, at)` order on a cut of an audio track (`Transition`) and fits the
    /// incoming clip and the outgoing source's handle (`Handle`); a BL fade's audio fits its clip (from black) or its
    /// handle (to black) (`Handle`, NLE3b's rule for the paired crossfade).
    fn validate_audio_xfades(&self) -> Result<(), EditError> {
        let mut last: Option<(usize, i64)> = None;
        for x in &self.audio_xfades {
            let t = self.tracks.get(x.track).ok_or(EditError::NoTrack)?;
            if t.kind != Kind::Audio || x.dur < 1 || last.is_some_and(|l| (x.track, x.at) <= l) {
                return Err(EditError::Transition);
            }
            last = Some((x.track, x.at));
            let (Some(o), Some(i)) = (t.clips.iter().find(|c| c.end() == x.at), t.clips.iter().find(|c| c.at == x.at)) else {
                return Err(EditError::Transition);
            };
            let handle = o.handle_room(self.source(o.src).ok_or(EditError::NoSource)?.duration); // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (1x: duration - src_out) (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
            if x.dur > i.len() || x.dur > handle {
                return Err(EditError::Handle);
            }
        }
        for (ti, t) in self.tracks.iter().enumerate().filter(|(_, t)| t.kind == Kind::Audio) {
            for (ci, c) in t.clips.iter().enumerate() {
                if self.crossfade_at(ti, ci).is_some_and(|x| x.partner == Partner::Silence && x.dur > c.len()) {
                    return Err(EditError::Handle);
                }
                if let Some(x) = self.fade_to_silence(ti, ci) {
                    let handle = c.handle_room(self.source(c.src).ok_or(EditError::NoSource)?.duration); // STRIACLIPSPEEDTHREE (SR9031): the room at the clip's rate (1x: duration - src_out) (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
                    if x.dur > handle {
                        return Err(EditError::Handle);
                    }
                }
            }
        }
        Ok(())
    }

    /// NLEXFADEPOWER: after an op moved clips, move every explicit record of `before` to where its cut now is, by the same
    /// matcher as the video transitions ([`moved_cut`]); a cut that is gone is refused by name (`Transition`), never dropped.
    fn retarget_audio_xfades(&mut self, before: &Timeline) -> Result<(), EditError> {
        let mut moved = Vec::with_capacity(before.audio_xfades.len());
        for x in &before.audio_xfades {
            let bt = before.tracks.get(x.track).ok_or(EditError::NoTrack)?;
            let clips = &self.tracks.get(x.track).ok_or(EditError::NoTrack)?.clips;
            moved.push(AudioXfade { at: moved_cut(bt, clips, x.at)?, ..*x });
        }
        moved.sort_by_key(|x| (x.track, x.at));
        self.audio_xfades = moved;
        Ok(())
    }
}

/// NLE3E (LEDGER SR225), lifted here by NLEXFADEPOWER: where the cut at tick `at` of track `bt` (before an op) sits among
/// the op's `clips`. A cut is known by its clips' SOURCE edges: the incoming's `(src, src_in)` and the outgoing's
/// `(src, src_out)` (from black: no clip ends at the cut). The match nearest the old tick wins (ties: the earlier); none is
/// the cut gone, `EditError::Transition`.
fn moved_cut(bt: &Track, clips: &[Clip], at: i64) -> Result<i64, EditError> {
    let inc = bt.clips.iter().find(|c| c.at == at).ok_or(EditError::Transition)?;
    let out = bt.clips.iter().find(|c| c.end() == at);
    clips
        .iter()
        .filter(|i| i.src == inc.src && head_edge(i) == head_edge(inc)) // STRIAREVERSEEDIT (SR9094): the source tick the cut sees (a reversed incoming's src_out) (file tail)
        .map(|i| i.at)
        .filter(|&a| match (out, clips.iter().find(|c| c.end() == a)) {
            (Some(p), Some(q)) => p.src == q.src && tail_edge(p) == tail_edge(q), // STRIAREVERSEEDIT (SR9094)
            (None, None) => true,
            _ => false,
        })
        .min_by_key(|&a| ((a - at).abs(), a))
        .ok_or(EditError::Transition)
}

// ---- NLE3ETRIMSTRETCH (LEDGER SR692): the stretching trim, the ripple trims and the transitioned pair's move (named tail block) ----
// A trim that keeps a transitioned cut but eats its room (the incoming's length, the outgoing source's handle) shrinks the
// transition to fit (`fit_trimmed`, never below 1, never growing back on its own) instead of refusing; the explicit audio
// crossfade on the trimmed audio clip's edges fits the same way, and the derived one reads the video transition's `dur`.
// A RIPPLE trim keeps the clip's start (so the cut at its head is kept) and shifts every later clip of its track, with that
// track's transitions and audio crossfades, by the length change (`ripple_delete`'s shape: no cut is made or lost and no
// clip changes order, so nothing needs the source-edge matcher). `move_pair` moves a clip and the clip across its
// transition as ONE `move_many` transaction and carries the transition through `retarget_transitions`. `validate` stays
// the one gate.
impl Timeline {
    /// NLE3ETRIMSTRETCH: shrink every transition (and explicit audio crossfade) of `track` on clip `idx`'s two edges whose
    /// `dur` no longer fits its room (the incoming clip's length, the outgoing source's handle past `src_out`) to that
    /// room. A transition grows back toward its asked length (`fit_want`, NLE3ETRIMGROW SR712); an explicit audio crossfade
    /// shrinks only; a room under 1 is left for `validate` to refuse (`Handle`, as before).
    fn fit_trimmed(&mut self, track: usize, idx: usize) {
        let Some(c) = self.tracks.get(track).and_then(|t| t.clips.get(idx)).copied() else { return };
        let room = |tl: &Timeline, at: i64| -> Option<i64> {
            let t = tl.tracks.get(track)?;
            let inc = t.clips.iter().find(|i| i.at == at).map(|i| i.len());
            let out = t.clips.iter().find(|o| o.end() == at).and_then(|o| tl.source(o.src).map(|s| o.handle_room(s.duration))); // STRIACLIPSPEEDTHREE (SR9031): the room at the outgoing's rate (file tail); STRIAREVERSEHANDLE (SR9130): the one room, both directions (file tail)
            match (inc, out) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        };
        let rooms = [(c.at, room(self, c.at)), (c.end(), room(self, c.end()))];
        let fit = |dur: &mut i64, at: i64| {
            if let Some(&(_, Some(r))) = rooms.iter().find(|e| e.0 == at) {
                if *dur > r && r >= 1 {
                    *dur = r;
                }
            }
        };
        for x in self.tracks[track].transitions.iter_mut() {
            fit_want(x, &rooms); // NLE3ETRIMGROW (SR712): grow back toward the ask
        }
        for x in self.audio_xfades.iter_mut().filter(|x| x.track == track) {
            fit(&mut x.dur, x.at);
        }
    }

    /// NLE3ETRIMSTRETCH: move clip `idx`'s in point to source tick `src_in` keeping its timeline start (the cut at its head
    /// is kept); every later clip of the track moves by the length change.
    pub fn ripple_trim_in(&self, track: usize, idx: usize, src_in: i64) -> Result<Timeline, EditError> {
        let c = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        self.ripple_trim(track, idx, Clip { src_in, ..c })
    }

    /// NLE3ETRIMSTRETCH: move clip `idx`'s out point to source tick `src_out`; every later clip of the track moves by the
    /// length change, so the cut at its end is kept.
    pub fn ripple_trim_out(&self, track: usize, idx: usize, src_out: i64) -> Result<Timeline, EditError> {
        let c = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        self.ripple_trim(track, idx, Clip { src_out, ..c })
    }

    /// The one body of the two ripple trims: clip `idx` becomes `now` (same `at`), and every other clip, transition and
    /// explicit audio crossfade of `track` at or past its old end shifts by the length change; then the fit and `validate`.
    fn ripple_trim(&self, track: usize, idx: usize, now: Clip) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = &mut tl.tracks[track];
        let was = tr.clips[idx];
        let (edge, delta) = (was.end(), now.len() - was.len());
        tr.clips[idx] = now;
        tl.shift_from(track, edge, delta, Some(idx)); // STRIAGAPCLOSE (SR857): the shift body moved to the file tail, shared with the gap ops
        tl.fit_trimmed(track, idx);
        tl.validate()?;
        Ok(tl)
    }

    /// NLE3ETRIMSTRETCH: move clip `idx` of `track` and its partner (the clip across the two-clip transition at its out
    /// edge, else at its in edge; none: `Transition`) by `delta` ticks as ONE [`Timeline::move_many`] transaction (an
    /// occupied span or a negative `at` refuses it by name); the transition goes with them (`retarget_transitions`), and a
    /// third clip's transitioned cut left behind is refused by name.
    pub fn move_pair(&self, track: usize, idx: usize, delta: i64) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let c = t.clips.get(idx).ok_or(EditError::NoClip)?;
        let pair = |at: i64| t.transitions.iter().any(|x| x.at == at && !x.from_black && !x.to_black);
        let partner = if pair(c.end()) {
            t.clips.iter().position(|p| p.at == c.end())
        } else if pair(c.at) {
            t.clips.iter().position(|p| p.end() == c.at)
        } else {
            None
        };
        let partner = partner.ok_or(EditError::Transition)?;
        let mut bare = self.clone();
        for tr in &mut bare.tracks {
            tr.transitions.clear();
        }
        bare.audio_xfades.clear();
        let mut tl = bare.move_many(&[(track, idx), (track, partner)], delta)?;
        tl.retarget_transitions(self)?;
        tl.validate()?;
        Ok(tl)
    }
}

// ---- NLE3ESLIP (LEDGER SR704): slip and slide (named tail block) ----
// A SLIP slides the clip's source window under a fixed timeline position and length: no timeline tick moves, so its
// transitions and audio crossfades stay where they are (the source-edge matcher `moved_cut` is not run: the slip changes
// the very edges it keys on); a slip that eats the outgoing handle under its out-edge transition is refused `Handle` by
// `validate` (no fit on a slip). A SLIDE moves the clip along its track while the previous clip's out edge and the next
// clip's in edge follow (trim_out's and trim_in's rules), so the track's length and the clip's content stay; the two
// touched cuts' transitions and explicit audio crossfades shift by the same delta (`ripple_trim`'s direct shift: the
// matcher would refuse them, both cuts' source edges change), then `fit_trimmed` fits them to their room and ONE
// `validate` judges. A neighbour whose source cannot follow is `OutOfSource` (`in_source`, the window rule at both ends);
// `Handle` stays the transition's room. `validate` stays the one gate.
impl Timeline {
    /// NLE3ESLIP: slip clip `idx` of `track` by `delta` source ticks: `src_in` and `src_out` both move, `at` and the
    /// length stay. Refused `OutOfSource` when the window leaves the source at either end.
    pub fn slip(&self, track: usize, idx: usize, delta: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?;
        c.src_in = c.src_in.saturating_add(delta);
        c.src_out = c.src_out.saturating_add(delta);
        let now = *c;
        tl.in_source(now)?;
        tl.validate()?;
        Ok(tl)
    }

    /// NLE3ESLIP: slide clip `idx` of `track` by `delta` timeline ticks: the butted previous clip's out point and the
    /// butted next clip's in point follow (a side with no butted neighbour is a plain move there, judged `Overlap` /
    /// `Negative` as `move_clip` is); the transitions and explicit audio crossfades on the two cuts move with them and fit.
    pub fn slide(&self, track: usize, idx: usize, delta: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = *clip_mut(&mut tl, track, idx)?;
        if slide_follows_rated(&tl.tracks[track], idx, delta) { return Err(EditError::OffGrid); } let (cut_in, cut_out) = (c.at, c.end()); // STRIACLIPSPEED (SR829): a rated butted neighbour cannot follow tick for tick (file tail); STRIACLIPSPEEDMORE (SR951): only one that cannot land exactly
        let tr = &mut tl.tracks[track];
        if let Some(p) = idx.checked_sub(1).and_then(|i| tr.clips.get_mut(i)).filter(|p| p.end() == cut_in) {
            if p.reverse { p.src_in = cut_halves(p, cut_in.saturating_add(delta)).0.src_in; } else { p.src_out = follow_src(*p, cut_in, p.src_out, delta); } // STRIAREVERSEEDIT (SR9094): a reversed p's end shows src_in (file tail); STRIACLIPSPEEDMORE (SR951): through src_at at a rate (1x: src_out + delta) (file tail)
        }
        if let Some(n) = tr.clips.get_mut(idx + 1).filter(|n| n.at == cut_out) {
            n.at = n.at.saturating_add(delta);
            if n.reverse { n.src_out = cut_halves(&Clip { at: cut_out, ..*n }, cut_out.saturating_add(delta)).1.src_out; } else { n.src_in = follow_src(Clip { at: cut_out, ..*n }, cut_out, n.src_in, delta); } // STRIAREVERSEEDIT (SR9094): a reversed n's start shows src_out (file tail); STRIACLIPSPEEDMORE (SR951): the pre-move clip through src_at (1x: src_in + delta) (file tail)
        }
        tr.clips[idx].at = cut_in.saturating_add(delta);
        for x in tr.transitions.iter_mut().filter(|x| x.at == cut_in || x.at == cut_out) {
            x.at = x.at.saturating_add(delta);
        }
        for x in tl.audio_xfades.iter_mut().filter(|x| x.track == track && (x.at == cut_in || x.at == cut_out)) {
            x.at = x.at.saturating_add(delta);
        }
        for i in [idx.checked_sub(1), Some(idx + 1)].into_iter().flatten() {
            if let Some(&n) = tl.tracks[track].clips.get(i) {
                tl.in_source(n)?;
            }
        }
        tl.fit_trimmed(track, idx);
        tl.validate()?;
        Ok(tl)
    }

    /// NLE3ESLIP: the one window judge of slip and slide: `OutOfSource` when `c`'s source window leaves its source at
    /// either end (`src_in < 0` or `src_out` past the duration).
    fn in_source(&self, c: Clip) -> Result<(), EditError> {
        let s = self.source(c.src).ok_or(EditError::NoSource)?;
        if c.src_in < 0 || c.src_out > s.duration {
            return Err(EditError::OutOfSource);
        }
        Ok(())
    }
}

// ---- NLE3ETRIMGROW (LEDGER SR712): a fitted transition grows back to its asked length (named tail block) ----
// `fit_trimmed` fits each transition on the trimmed clip's edges to that edge's room through ONE rule: the ask is `want`
// when the transition is a fit, else its `dur`; `dur` becomes min(ask, room) and `want` is kept only while `dur` is below
// the ask. A shrink records the ask, a freed room grows the transition back and never past it, and at the ask `want`
// clears, so a trim and its trim-back give the original Timeline. An explicit ask (`add_transition*`, so the editor's
// `set_transition_dur`) carries `want: None`; a room under 1 is left for `validate` (`Handle`).

/// NLE3ETRIMGROW: fit `x` to the room recorded for its cut in `rooms` (none, or under 1: unchanged).
fn fit_want(x: &mut Transition, rooms: &[(i64, Option<i64>)]) {
    let Some(&(_, Some(r))) = rooms.iter().find(|e| e.0 == x.at) else { return };
    if r < 1 {
        return;
    }
    let ask = x.want.unwrap_or(x.dur);
    x.dur = ask.min(r);
    x.want = (x.dur < ask).then_some(ask);
}

// ---- NLE5DRANGESAVE (LEDGER SR723): the export range's marks on the Timeline, the one in < out rule (named tail block) ----

impl Timeline {
    /// The timeline with its export marks `(in, out)` set (either may be `None`). Refused: a negative mark
    /// (`EditError::Negative`); both set with `in >= out` (`EditError::Marks`). The EDL reader and the editor both call it.
    pub fn set_marks(&self, m: (Option<i64>, Option<i64>)) -> Result<Timeline, EditError> {
        if m.0.is_some_and(|t| t < 0) || m.1.is_some_and(|t| t < 0) {
            return Err(EditError::Negative);
        }
        if let (Some(a), Some(b)) = m {
            if a >= b {
                return Err(EditError::Marks);
            }
        }
        let mut tl = self.clone();
        tl.marks = m;
        Ok(tl)
    }
}

// ---- STRIATRACKMUTESOLO (LEDGER SR837): per-track mute and solo, the ONE active-track rule (named tail block) ----
// `Track::muted` / `Track::solo` are plain fields of the Timeline value (undo, `dirty`, save follow). The audible / visible
// set is ONE fn, [`Timeline::active_tracks`]: if any track is solo, the solo tracks; else every track not muted (solo beats
// mute; all muted: none). `schedule::schedule` (the video winner, a to-black above it) and `schedule::audio_runs` (the
// mixed tracks) read it, so Stria's render, preview, play path and export, and the kernel Player's EDL mode, follow it;
// `view::paint_in` dims every inactive row and badges the flags; the EDL carries `* UNA MUTE` / `* UNA SOLO`.
impl Timeline {
    /// The active tracks' indices, ascending (see the block comment). No allocation: callers may ask per tick.
    pub fn active_tracks(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let any_solo = self.tracks.iter().any(|t| t.solo);
        (0..self.tracks.len()).filter(move |&i| if any_solo { self.tracks[i].solo } else { !self.tracks[i].muted })
    }
    /// The timeline with track `track`'s mute and solo flags set (`EditError::NoTrack` for no such track).
    pub fn set_track_flags(&self, track: usize, muted: bool, solo: bool) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let t = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        (t.muted, t.solo) = (muted, solo);
        Ok(tl)
    }
}

#[cfg(test)]
mod striatrackmutesolo_tests {
    use super::*;

    fn four() -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        tl
    }
    fn act(tl: &Timeline) -> Vec<usize> {
        tl.active_tracks().collect()
    }

    /// M3: none flagged -> all; one muted -> the rest; one solo -> only it; solo beats mute; all muted -> none; the
    /// iterator runs backwards too (the schedule's top-down search).
    #[test]
    fn striatrackmutesolo_active_tracks_kats() {
        let tl = four();
        assert_eq!(act(&tl), alloc::vec![0, 1, 2, 3]);
        let m = tl.set_track_flags(2, true, false).unwrap();
        assert_eq!(act(&m), alloc::vec![0, 1, 3]);
        let s = tl.set_track_flags(1, false, true).unwrap();
        assert_eq!(act(&s), alloc::vec![1]);
        let both = m.set_track_flags(2, true, true).unwrap();
        assert_eq!(act(&both), alloc::vec![2], "solo beats mute");
        let mut all = tl.clone();
        for i in 0..4 {
            all = all.set_track_flags(i, true, false).unwrap();
        }
        assert!(act(&all).is_empty());
        assert_eq!(m.active_tracks().rev().collect::<Vec<_>>(), alloc::vec![3, 1, 0]);
        assert_eq!(tl.set_track_flags(4, true, false), Err(EditError::NoTrack));
    }

    /// Every frame a keyframe, lengths unknown.
    struct AllKeys;
    impl SourceIndex for AllKeys {
        fn duration(&self, _: SourceId) -> Option<i64> {
            None
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
            Some(t_ns)
        }
    }

    /// M3 (the seat's pin): the SHARED schedule follows the rule, so the kernel Player's EDL mode does too: V2 muted over
    /// V1 -> every video step names V1's source; V1 alone muted -> gaps; every audio track muted -> `audio_runs` still
    /// covers the range with runs that have no layers (silence), and the schedule keeps one audio header per run.
    #[test]
    fn striatrackmutesolo_schedule_follows_the_rule() {
        let mut tl = Timeline::new(25);
        let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
        let (v1, v2) = (tl.add_track(Kind::Video), tl.add_track(Kind::Video));
        let (a1, a2) = (tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
        tl.tracks[v1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[v2].clips = alloc::vec![Clip::new(b, 0, 10, 0)];
        tl.tracks[a1].clips = alloc::vec![Clip::new(a, 0, 10, 0)];
        tl.tracks[a2].clips = alloc::vec![Clip::new(b, 0, 10, 0)];
        let video = |tl: &Timeline| -> Vec<(Option<usize>, Option<SourceId>)> {
            schedule::schedule(tl, 0..10, &AllKeys).unwrap().iter().filter(|s| s.kind == Kind::Video).map(|s| (s.track, s.src)).collect()
        };
        assert!(video(&tl).iter().all(|&v| v == (Some(v2), Some(b))), "unflagged: the top track wins");
        let m = tl.set_track_flags(v2, true, false).unwrap();
        assert!(video(&m).iter().all(|&v| v == (Some(v1), Some(a))), "V2 muted: the lower track shows");
        let low = tl.set_track_flags(v2, false, false).unwrap().set_track_flags(v1, false, true).unwrap();
        assert!(video(&low).iter().all(|&v| v == (Some(v1), Some(a))), "V1 solo: it shows");
        let runs = schedule::audio_runs(&tl.set_track_flags(a1, true, false).unwrap(), 0..10, &AllKeys).unwrap();
        assert!(runs.iter().all(|r| r.layers.len() == 1 && r.layers[0].track == a2), "A1 muted: A2's layer alone");
        let mut mute = tl.set_track_flags(a1, true, false).unwrap().set_track_flags(a2, true, false).unwrap();
        let runs = schedule::audio_runs(&mute, 0..10, &AllKeys).unwrap();
        assert_eq!(runs.iter().map(|r| r.len).sum::<i64>(), 10);
        assert!(runs.iter().all(|r| r.layers.is_empty()), "every audio track muted: silence");
        let audio = schedule::schedule(&mute, 0..10, &AllKeys).unwrap().iter().filter(|s| s.kind == Kind::Audio).count();
        assert_eq!(audio, runs.len());
        mute = mute.set_track_flags(v1, true, false).unwrap().set_track_flags(v2, true, false).unwrap();
        assert!(video(&mute).iter().all(|&v| v == (None, None)), "every video track muted: black steps, one per tick");
        assert_eq!(video(&mute).len(), 10);
    }
}

// ---- STRIACLIPSPEED (LEDGER SR829): per-clip speed — rate_q16, the one length road, src_at, set_rate (named tail block) ----
// A clip at `rate_q16` (Q16.16, `0x1_0000` = 1x: the MP4 `elst` media_rate encoding, so `lay_edit_list` lays a rated segment
// as one) shows source ticks `src_in..src_out` over `len() = ceil((src_out - src_in) * 0x1_0000 / rate)` timeline ticks. The
// rounding is CEILING, so every covered tick's source tick is below `src_out` and the last source frame is always shown.
// Timeline tick `t` shows source tick `src_at(t) = src_in + floor((t - at) * rate / 0x1_0000)`. At 1x both are the old
// identity, so a 1x timeline is unchanged everywhere. A rate-0 clip (refused `Rate` by `validate`) measures as 1x. A
// transition's outgoing handle iscontinues `src_at` `src_at`the clip's rateend() (STRIACLIPSPEEDTHREE`Clip::handle_at`, SR9031STRIAREVERSERATE SR9152). The ops that cut a rated clip (`split`,
// `place` Insert / Overwrite) cut it only ON ITS FRAME GRID (both halves keep every tick and frame: `cut_clean`), else
// `OffGrid` by name (SR9848). `slide` refuses a rated butted neighbour (`OffGrid`: it cannot follow tick for tick). `set_rate` is
// `trim_out`'s shape: `at` and the source window stay, the out edge moves, nothing ripples. `validate` stays the one gate.

/// STRIACLIPSPEED: the rate a length is measured at (0, refused by `validate`, measures as 1x).
fn eff_rate(rate_q16: u32) -> u32 {
    if rate_q16 == 0 { 0x1_0000 } else { rate_q16 }
}

/// STRIACLIPSPEED: `n` scaled by a Q16.16 rate, floored (i128: no overflow at any tick count).
fn scale_q16(n: i64, rate_q16: u32) -> i64 {
    ((n as i128 * rate_q16 as i128) >> 16) as i64
}

/// STRIACLIPSPEED: the timeline length of a source span `n` at `rate_q16`: `ceil(n * 0x1_0000 / rate)` (exactly `n` at 1x; a
/// non-positive span is returned as it is, so `is_empty` reads it as before).
fn rated_len(n: i64, rate_q16: u32) -> i64 {
    let r = eff_rate(rate_q16);
    if r == 0x1_0000 || n <= 0 {
        return n;
    }
    (((n as u128) << 16).div_ceil(r as u128)) as i64
}

impl Clip {
    /// STRIACLIPSPEED: the source tick timeline tick `t` shows: `src_in + floor((t - at) * rate / 0x1_0000)` (1x:
    /// `src_in + (t - at)`). The schedule's video and audio steps, `split` and the editor's mark-in / mark-out read it.
    pub fn src_at(&self, t: i64) -> i64 {
        if self.reverse { return reverse_src_at(self, t); } self.src_in + scale_q16(t - self.at, eff_rate(self.rate_q16)) // STRIASPEEDREVERSE (SR9067): the descending arm (file tail)
    }
    /// STRIACLIPSPEED: the same clip at speed `rate_q16` (Q16.16).
    pub fn at_rate(self, rate_q16: u32) -> Clip {
        Clip { rate_q16, ..self }
    }
}

/// STRIACLIPSPEED: whether cutting track `t` at tick `at` keeps a rated clip spanning it whole: the head `src_in..src_at(at)`
/// ends at `at` and the tail from `at` ends where the clip ended (always true at 1x and for any integer rate >= 1).
fn cut_clean(t: &Track, at: i64) -> bool {
    t.clips.iter().filter(|c| c.at < at && at < c.end() && (c.rate_q16 != 0x1_0000 || c.reverse)).all(|c| { // STRIAREVERSEEDIT (SR9094): a reversed clip cuts through cut_halves (SR9067's refusal lifted)
        let (h, w) = cut_halves(c, at); // STRIAREVERSEEDIT (SR9094)
        h.end() == at && w.end() == c.end() // STRIAREVERSEEDIT (SR9094)
    })
}

/// STRIACLIPSPEED: clip `idx` of `t` has a butted neighbour that `slide` would make follow and that neighbour is rated;
/// STRIACLIPSPEEDMORE (SR951): and, followed by `delta` through `follow_src`, that neighbour does not land exactly.
fn slide_follows_rated(t: &Track, idx: usize, delta: i64) -> bool {
    let Some(c) = t.clips.get(idx) else { return false }; if reverse_butted(t, idx, delta) { return true; } // STRIASPEEDREVERSE (SR9067): a reversed butted neighbour cannot follow (file tail); STRIAREVERSEEDIT (SR9094): only one that cannot land exactly
    let rated = |o: &Clip| o.rate_q16 != 0x1_0000 && !o.reverse; // STRIAREVERSEEDIT (SR9094): a reversed neighbour is judged by reverse_butted
    idx.checked_sub(1).and_then(|i| t.clips.get(i)).is_some_and(|p| p.end() == c.at && rated(p) && Clip { src_out: follow_src(*p, c.at, p.src_out, delta), ..*p }.end() != c.at.saturating_add(delta))
        || t.clips.get(idx + 1).is_some_and(|n| n.at == c.end() && rated(n) && Clip { src_in: follow_src(*n, n.at, n.src_in, delta), at: n.at.saturating_add(delta), ..*n }.end() != n.end())
}

impl Timeline {
    /// STRIACLIPSPEED: set clip `idx`'s speed to `rate_q16` (Q16.16): its `at` and source window stay, its out edge moves
    /// (`trim_out`'s shape: a transition on the moving cut is refused `Transition`, never dropped; one on its head cut is
    /// fitted); no ripple, so a slower clip running into the next is `Overlap`; rate 0 is `Rate`.
    pub fn set_rate(&self, track: usize, idx: usize, rate_q16: u32) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.rate_q16 = rate_q16;
        tl.retarget_transitions(self)?; tl.fit_trimmed(track, idx); tl.validate()?;
        Ok(tl)
    }
}

/// STRIACLIPSPEED: THE decimal speed reader (the EDL's M2 field with `per` = its fps, the face's `speed <q>` with `per` = 1):
/// `<digits>[.<digits>]` read exactly and rounded once to Q16.16 (`round(value * 0x1_0000 / per)`); `None` for any other text
/// (a sign, an exponent, more than 9 integer or 18 decimal digits) or a value past `u32`. A zero comes back as `Some(0)`.
pub fn speed_q16(s: &str, per: u32) -> Option<u32> {
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    if (int.is_empty() && frac.is_empty()) || per == 0 || int.len() > 9 || frac.len() > 18 {
        return None;
    }
    if !int.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let num = int.bytes().chain(frac.bytes()).fold(0u128, |n, b| n * 10 + (b - b'0') as u128);
    let den = 10u128.pow(frac.len() as u32) * per as u128;
    u32::try_from((num * 0x1_0000 + den / 2) / den).ok()
}

#[cfg(test)]
mod striaclipspeed_tests {
    extern crate std;
    use super::*;

    fn src_ats(c: &Clip) -> Vec<i64> {
        (c.at..c.end()).map(|t| c.src_at(t)).collect()
    }

    /// V1: A[0,10)@0 at `rate`, then A[20,30)@10.
    fn tl2(rate: u32) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0).at_rate(rate), Clip::new(a, 20, 30, 10)];
        tl
    }

    #[test]
    fn striaclipspeed_len_and_src_at_kats() {
        let c = Clip::new(SourceId(0), 0, 10, 0);
        assert_eq!((c.rate_q16, c.len(), src_ats(&c)), (0x1_0000, 10, (0..10).collect::<Vec<_>>()));
        let d = c.at_rate(0x2_0000);
        assert_eq!((d.len(), src_ats(&d)), (5, alloc::vec![0, 2, 4, 6, 8]));
        let h = c.at_rate(0x8000);
        assert_eq!((h.len(), src_ats(&h)), (20, (0..20).map(|k| k / 2).collect::<Vec<_>>()));
        let f = c.at_rate(0x1_8000);
        assert_eq!((f.len(), src_ats(&f)), (7, alloc::vec![0, 1, 3, 4, 6, 7, 9]));
        let m = Clip::new(SourceId(0), 13, 23, 5).at_rate(0x2_0000);
        assert_eq!((m.end(), m.src_at(5), m.src_at(9)), (10, 13, 21));
        assert_eq!(c.at_rate(0).len(), 10, "rate 0 measures as 1x");
        std::println!("striaclipspeed: over 10 source ticks: 1x len 10, 2x len 5 (0,2,4,6,8), 0.5x len 20, 1.5x len 7 (0,1,3,4,6,7,9)");
    }

    #[test]
    fn striaclipspeed_validate_and_the_following_clip() {
        let tl = tl2(0x2_0000);
        assert_eq!(tl.validate(), Ok(()));
        assert_eq!((tl.tracks[0].clips[0].end(), tl.tracks[0].clips[1].at, tl.end()), (5, 10, 20));
        assert_eq!(tl2(0).validate(), Err(EditError::Rate));
        assert_eq!(tl2(0x8000).validate(), Err(EditError::Overlap), "0.5x over 10 is 20 ticks: into the clip at 10");
        assert_eq!(alloc::format!("{}", EditError::Rate), "rate is not a positive speed (a dwell or reverse)");
        std::println!("striaclipspeed: 2x over 10 occupies 0..5, next clip stays at 10; rate 0 -> {}", EditError::Rate);
    }

    #[test]
    fn striaclipspeed_split_and_insert_cut_on_the_frame_grid() {
        let tl = tl2(0x2_0000);
        let s = tl.split(0, 2).unwrap();
        let a = SourceId(0);
        assert_eq!(&s.tracks[0].clips[..2], &[Clip::new(a, 0, 4, 0).at_rate(0x2_0000), Clip::new(a, 4, 10, 2).at_rate(0x2_0000)]);
        for t in 0..5 {
            let i = s.clip_at(0, t).unwrap();
            assert_eq!(s.tracks[0].clips[i].src_at(t), tl.tracks[0].clips[0].src_at(t), "tick {t}");
        }
        let mut slow = Timeline::new(25);
        let a = slow.add_source("A", 50);
        slow.add_track(Kind::Video);
        slow.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0).at_rate(0x8000)];
        assert!(slow.split(0, 4).is_ok(), "a 0.5x clip cuts on a frame boundary");
        assert_eq!(slow.split(0, 3), Err(EditError::OffGrid), "mid-hold"); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        assert_eq!(slow.place(0, Clip::new(a, 0, 2, 3), Mode::Insert), Err(EditError::OffGrid)); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        assert_eq!(slow.place(0, Clip::new(a, 0, 2, 3), Mode::Overwrite), Err(EditError::OffGrid)); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        std::println!("striaclipspeed: 2x split at 2 keeps frames 0,2 | 4,6,8; 0.5x split at 3 -> {}", EditError::OffGrid);
    }

    #[test]
    fn striaclipspeed_trim_in_slide_and_set_rate() {
        let tl = tl2(0x2_0000);
        let c = tl.trim_in(0, 0, 4).unwrap().tracks[0].clips[0];
        assert_eq!((c.src_in, c.at, c.end()), (4, 2, 5), "trim_in keeps the out edge at 2x");
        assert_eq!(tl2(0x1_0000).set_rate(0, 0, 0x2_0000), Ok(tl2(0x2_0000)));
        assert_eq!(tl2(0x1_0000).set_rate(0, 0, 0x8000), Err(EditError::Overlap));
        assert_eq!(tl2(0x1_0000).set_rate(0, 0, 0), Err(EditError::Rate));
        let mut b = tl2(0x2_0000);
        b.tracks[0].clips[1].at = 5;
        assert_eq!(b.slide(0, 1, 1).map(|s| s.tracks[0].clips.clone()), Ok(alloc::vec![Clip::new(SourceId(0), 0, 12, 0).at_rate(0x2_0000), Clip::new(SourceId(0), 20, 30, 6)]), "a 2x butted neighbour follows through src_at"); // STRIACLIPSPEEDMORE (SR951): was Err(EditError::Rate)
        assert!(tl2(0x1_0000).slide(0, 1, -1).is_ok());
        std::println!("striaclipspeed: trim_in at 2x keeps end 5; set_rate 2x == built 2x; 0.5x into a neighbour -> {}", EditError::Overlap);
    }

    #[test]
    fn striaclipspeed_speed_q16_reads_decimals_exactly() {
        assert_eq!(speed_q16("2", 1), Some(0x2_0000));
        assert_eq!(speed_q16("0.5", 1), Some(0x8000));
        assert_eq!(speed_q16("1.5", 1), Some(0x1_8000));
        assert_eq!(speed_q16("037.5", 25), Some(0x1_8000));
        assert_eq!(speed_q16("050.0", 25), Some(0x2_0000));
        assert_eq!(speed_q16("0", 1), Some(0));
        for bad in ["", ".", "x", "-2", "1.2.3", "1e3", "+1"] {
            assert_eq!(speed_q16(bad, 1), None, "{bad}");
        }
    }
}

// ---- STRIAMARKERS (LEDGER SR835): named markers on the Timeline — the editor's notebook (named tail block) ----
// A marker is a named tick of the document (`Timeline::markers`, sorted by `at`, at most one per tick, `at >= 0`), edited
// only by the pure ops below (BP-handlers-14) through the editor's ONE commit (so undo / redo / dirty hold for free) and
// kept in the EDL as `* UNA MARKER <tc> "<name>"` (edl.rs tail). Refused by name: a negative tick `EditError::Negative`,
// a taken tick (or, to `validate`, markers out of tick order) `EditError::Marker`.

/// STRIAMARKERS (SR835): one named marker at timeline tick `at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    pub at: i64,
    pub name: String,
    pub colour: u8, // STRIAMARKERJUMPKEYSNEXT (SR984): an index into `MARKER_COLOURS` (0 = SR835's orange) (file tail)
    pub len: i64, // STRIAMARKERJUMPKEYSNEXT (SR984): a range marker's length in ticks (0 = a point marker) (file tail)
}

impl Timeline {
    /// The timeline with a marker `name` at tick `at` (inserted in tick order). Refused: `at < 0` (`Negative`), a
    /// marker already at `at` (`Marker`).
    pub fn mark(&self, at: i64, name: &str) -> Result<Timeline, EditError> {
        if at < 0 {
            return Err(EditError::Negative);
        }
        let i = match self.markers.binary_search_by_key(&at, |m| m.at) {
            Ok(_) => return Err(EditError::Marker),
            Err(i) => i,
        };
        let mut tl = self.clone();
        tl.markers.insert(i, Marker { at, name: String::from(name), colour: 0, len: 0 });
        Ok(tl)
    }
    /// The timeline without the marker at tick `at`; `None` when no marker stands there.
    pub fn unmark(&self, at: i64) -> Option<Timeline> {
        let i = self.markers.binary_search_by_key(&at, |m| m.at).ok()?;
        let mut tl = self.clone();
        tl.markers.remove(i);
        Some(tl)
    }
    /// The marker at tick `at`.
    pub fn marker_at(&self, at: i64) -> Option<&Marker> {
        self.markers.binary_search_by_key(&at, |m| m.at).ok().map(|i| &self.markers[i])
    }
    /// The default name of a new marker: the first `M<n>` (n from 1) no marker carries.
    pub fn marker_name(&self) -> String {
        (1u32..).map(|n| alloc::format!("M{n}")).find(|n| !self.markers.iter().any(|m| &m.name == n)).expect("a free M<n> name")
    }
    /// Every marker at a tick `>= 0` and the ticks strictly ascending.
    fn validate_markers(&self) -> Result<(), EditError> {
        if self.markers.iter().any(|m| m.at < 0 || m.len < 0) { // STRIAMARKERJUMPKEYSNEXT (SR984): a negative length
            return Err(EditError::Negative);
        }
        if self.markers.windows(2).any(|w| w[0].at >= w[1].at) || self.markers.iter().any(|m| usize::from(m.colour) >= MARKER_COLOURS.len()) { // STRIAMARKERJUMPKEYSNEXT (SR984): a colour outside the table
            return Err(EditError::Marker);
        }
        Ok(())
    }
}

#[cfg(test)]
mod striamarkers_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    /// STRIAMARKERS M3: `mark` inserts in tick order and validates; a taken tick and a negative tick are refused by name.
    #[test]
    fn striamarkers_mark_sorted_insert_and_refusals() {
        let t = tl().mark(5, "B").unwrap().mark(2, "A").unwrap();
        assert_eq!(t.markers, alloc::vec![Marker { at: 2, name: "A".into(), colour: 0, len: 0 }, Marker { at: 5, name: "B".into(), colour: 0, len: 0 }]);
        assert_eq!(t.validate(), Ok(()));
        assert_eq!(t.mark(5, "C"), Err(EditError::Marker));
        assert_eq!(t.mark(-1, "C"), Err(EditError::Negative));
        assert_eq!(t.marker_at(5).map(|m| m.name.as_str()), Some("B"));
        assert_eq!(t.marker_at(4), None);
        assert_eq!(tl().markers, alloc::vec![], "a fresh timeline has none");
    }

    /// STRIAMARKERS M3: `unmark` of nothing is `None`; of a marker removes only it.
    #[test]
    fn striamarkers_unmark_and_default_names() {
        let t = tl().mark(5, "M1").unwrap();
        assert!(t.unmark(4).is_none());
        let u = t.unmark(5).expect("the marker at 5");
        assert!(u.markers.is_empty());
        assert_eq!(u, tl());
        assert_eq!(tl().marker_name(), "M1");
        assert_eq!(t.marker_name(), "M2");
        let only2 = tl().mark(1, "M2").unwrap();
        assert_eq!(only2.marker_name(), "M1", "the first free name");
    }

    /// STRIAMARKERS M3: `validate` refuses markers out of tick order, two at one tick, and a negative one.
    #[test]
    fn striamarkers_validate_refuses_disorder() {
        let mut t = tl();
        t.markers = alloc::vec![Marker { at: 5, name: "a".into(), colour: 0, len: 0 }, Marker { at: 2, name: "b".into(), colour: 0, len: 0 }];
        assert_eq!(t.validate(), Err(EditError::Marker));
        t.markers = alloc::vec![Marker { at: 2, name: "a".into(), colour: 0, len: 0 }, Marker { at: 2, name: "b".into(), colour: 0, len: 0 }];
        assert_eq!(t.validate(), Err(EditError::Marker));
        t.markers = alloc::vec![Marker { at: -2, name: "a".into(), colour: 0, len: 0 }];
        assert_eq!(t.validate(), Err(EditError::Negative));
    }
}

// ---- STRIAROLLEDIT (LEDGER SR851): the roll edit on one cut (named tail block) ----
// A ROLL moves ONE cut: the out of clip A and the in of the butted next clip B move together by `d` ticks, so A grows as
// B shrinks (or the reverse) and the track's length and every other clip stay. It is the two ripple trims composed, with
// no arithmetic of its own: `ripple_trim_out(A, src_out + d)` grows A and carries B, the cut's transition and everything
// later on the track by +d; `ripple_trim_in(B, src_in + d)` shrinks B at its kept (moved) start and carries everything
// past B's end back by -d (1x; at any rate or reversed, A's head and B's tail through `cut_halves`, STRIAROLLRATE SR10131). Each op fits the cut's transition to its room (`fit_trimmed`, NLE3ETRIMGROW's `fit_want`), as
// `slide` does on its two cuts, so a roll and its roll-back give the original Timeline. The plain trims cannot compose
// it (an `Overlap` or a gap between them, and `retarget_transitions` refuses a cut whose source edges moved). Refused by
// the two ops' names (`OutOfSource`, `Empty`, `Negative`, `Handle`), and `NoClip` when no clip is butted at A's end; `OffGrid` when a rated side cannot land exactly (STRIAROLLRATE SR10131).
impl Timeline {
    /// STRIAROLLEDIT: roll the cut at the out edge of clip `idx` of `track` by `d` ticks: A's `src_out` and the butted
    /// next clip's `at` and `src_in` all move by `d` at 1x (STRIAROLLRATE SR10131: the cut moves `d` timeline ticks, each side's source edge through `cut_halves`); nothing else on the timeline moves.
    pub fn roll(&self, track: usize, idx: usize, d: i64) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let a = *t.clips.get(idx).ok_or(EditError::NoClip)?;
        let b = *t.clips.get(idx + 1).filter(|b| b.at == a.end()).ok_or(EditError::NoClip)?;
        if d == 0 { // STRIAROLLRATE (SR10131): today's identity (a head re-cut at d 0 would round an inexactly laid rated A's src_out)
            return self.ripple_trim(track, idx, a);
        }
        let cut = a.end().saturating_add(d); // STRIAROLLRATE (SR10131): the moved cut, in timeline ticks
        let now_a = cut_halves(&a, cut).0; // STRIAROLLRATE (SR10131): A's head at the moved cut, any rate, either direction
        let now_b = cut_halves(&b, cut).1; // STRIAROLLRATE (SR10131): B's tail from the moved cut (its `at` is the cut)
        if (!now_a.is_empty() && now_a.end() != cut) || (!now_b.is_empty() && now_b.end() != b.end()) { // STRIAROLLRATE (SR10131): a rated side that cannot land exactly (slide's word); an empty side is `validate`'s `Empty`
            return Err(EditError::OffGrid);
        }
        self.ripple_trim(track, idx, now_a)?.ripple_trim(track, idx + 1, now_b) // STRIAROLLRATE (SR10131): SR851's two ripple steps through the one body (1x: the same two clips as `src_out + d` / `src_in + d`)
    }
}

// ---- STRIACOPYPASTE (LEDGER SR854): paste through place (named tail block) ----
// The editor's `paste` lays its clipboard through THE placement road, `Timeline::place` in `Mode::Overwrite`, item by item
// on the running value. A paste never overwrites: an item whose `[at, end)` meets a clip already on its track is refused
// `EditError::Overlap` BEFORE `place` (whose carve of the empty hole is then a no-op), so the hole is always empty.

impl Timeline {
    /// Lay `items` (`(track, the kind it was copied from, clip at its landing tick)`) as ONE edit. Refused by name, the
    /// whole paste together: none `EditError::NoClip`; a missing track `NoTrack`; a track of the other kind `Kind`; an
    /// item meeting a clip already on its track `Overlap`; anything `place` itself refuses. STRIAPASTEINSERT (SR896): `mode` None = that never-overwrite paste; `Some(Mode::Insert)` ripples each target track, `Some(Mode::Overwrite)` carves (no `Overlap`); the items walk ascending by `(track, at)`.
    pub fn paste_as(&self, items: &[(usize, Kind, Clip)], mode: Option<Mode>) -> Result<Timeline, EditError> {
        if items.is_empty() {
            return Err(EditError::NoClip);
        }
        let mut tl = self.clone(); let mut v = items.to_vec(); v.sort_unstable_by_key(|e| (e.0, e.2.at)); let items = &v[..]; // STRIAPASTEINSERT (SR896): ascending per track, so an insert never moves an earlier pasted item
        for &(track, kind, clip) in items {
            let t = tl.tracks.get(track).ok_or(EditError::NoTrack)?;
            if t.kind != kind {
                return Err(EditError::Kind);
            }
            if mode.is_none() && t.clips.iter().any(|c| c.at < clip.end() && clip.at < c.end()) {
                return Err(EditError::Overlap);
            }
            tl = tl.place(track, clip, mode.unwrap_or(Mode::Overwrite))?;
        }
        Ok(tl)
    }
}

// ---- STRIAGAPCLOSE (LEDGER SR857): close every gap of a track, insert a gap at a tick (named tail block) ----
// A gap is the space between two clips' `at`s (or before the first clip). `close_gaps` closes every one on ONE track, the
// leading gap (tick 0 to the first clip) included; `insert_gap` opens `n` ticks at a tick (a clip strictly spanning it splits,
// `place` Insert's rule) by pushing the next clip start and everything after it. Both move clips through ONE shift body,
// `shift_from` (`ripple_trim`'s three loops moved here verbatim): every clip, transition and explicit audio crossfade of the
// track at or past an edge moves by the delta, so a transition or crossfade on a clip that moves goes with it. Other tracks
// never move. A black transition that would gain a neighbour (a from-black whose gap closes, a to-black whose gap closes) and
// a gap opened on a transitioned cut are refused by `validate` by name (`Transition`), never dropped.
impl Timeline {
    /// The one direct shift (NLE3ETRIMSTRETCH's body): every clip of `track` but `keep` at or past `edge`, the track's
    /// transitions and its explicit audio crossfades at or past `edge`, move by `delta` ticks. No matcher, no validate.
    fn shift_from(&mut self, track: usize, edge: i64, delta: i64, keep: Option<usize>) {
        let tr = &mut self.tracks[track];
        for (i, c) in tr.clips.iter_mut().enumerate() {
            if Some(i) != keep && c.at >= edge {
                c.at += delta;
            }
        }
        for x in tr.transitions.iter_mut().filter(|x| x.at >= edge) {
            x.at += delta;
        }
        for x in self.audio_xfades.iter_mut().filter(|x| x.track == track && x.at >= edge) {
            x.at += delta;
        }
    }

    /// STRIAGAPCLOSE: close every gap on `track` (the leading one included): each clip starting after the previous clip's
    /// end (0 for the first) moves back to it with everything after it. No gap: an equal value.
    pub fn close_gaps(&self, track: usize) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.close_gaps_on(track, false)?; // STRIAGAPSTHREE (SR9028): SR857's loop (with SR909's black rule) is the one body `close_gaps_on` (file tail)
        tl.validate()?;
        Ok(tl)
    }

    /// STRIAGAPCLOSE: open `n` ticks of gap at tick `at` of `track`: a clip strictly spanning `at` splits there, then the
    /// first clip starting at or after `at` and everything after it move `n` later. Refused: `n < 1` (`Empty`), `at < 0`
    /// (`Negative`), no clip at or after `at` (`NoClip`: nothing to push), a bad track (`NoTrack`).
    pub fn insert_gap(&self, track: usize, at: i64, n: i64) -> Result<Timeline, EditError> {
        if n < 1 {
            return Err(EditError::Empty);
        }
        if at < 0 {
            return Err(EditError::Negative);
        }
        let mut tl = self.clone();
        let t = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        split_at(t, at);
        let edge = t.clips.iter().map(|c| c.at).find(|&a| a >= at).ok_or(EditError::NoClip)?;
        tl.shift_from(track, edge, n, None);
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIATRACKADDREMOVE (LEDGER SR856): add / remove a track at its canonical slot, the xfade indices shifted (named tail block) ----
// A new track goes to its CANONICAL slot (after the last track of its kind; with none, video first and audio last), so a
// timeline built V1..Vn, A1..An stays so and an EDL save / reopen keeps every track index. The one carrier of a track index
// inside the Timeline is `audio_xfades[].track`: both ops shift it (a removed track's own records go with it) and validate.
// The editor's selection, set and selected transition are remapped by `EditorState::add_track` / `remove_track`.

/// STRIATRACKADDREMOVE: the most tracks of one kind (CMX 3600 channels `V`..`V9`, `A`..`A9`).
pub const TRACKS_MAX: usize = 9;

impl Timeline {
    /// The index of the `num`th (1-based) track of `kind`: the inverse of [`Timeline::track_number`].
    pub fn track_of(&self, kind: Kind, num: usize) -> Option<usize> {
        (0..self.tracks.len()).filter(|&i| self.tracks[i].kind == kind).nth(num.checked_sub(1)?)
    }
    /// A track's channel word as the EDL writes it: `V`, `V2`.., `A`, `A2`.. (`None`: no such track).
    pub fn track_word(&self, track: usize) -> Option<String> {
        let num = self.track_number(track)?;
        let k = if self.tracks[track].kind == Kind::Video { "V" } else { "A" };
        Some(if num == 1 { String::from(k) } else { alloc::format!("{k}{num}") })
    }
    /// Where a new track of `kind` goes: after the last track of its kind; with none, video at 0 and audio at the end.
    pub fn track_slot(&self, kind: Kind) -> usize {
        match self.tracks.iter().rposition(|t| t.kind == kind) {
            Some(i) => i + 1,
            None if kind == Kind::Video => 0,
            None => self.tracks.len(),
        }
    }
    /// The timeline with an empty track of `kind` at [`Timeline::track_slot`]; every explicit audio crossfade at or after
    /// the slot moves up one track. Refused: a tenth track of `kind` (`EditError::Tracks`).
    pub fn insert_track(&self, kind: Kind) -> Result<Timeline, EditError> {
        if self.tracks.iter().filter(|t| t.kind == kind).count() >= TRACKS_MAX {
            return Err(EditError::Tracks);
        }
        let slot = self.track_slot(kind);
        let mut tl = self.clone();
        let i = tl.add_track(kind);
        let t = tl.tracks.remove(i);
        tl.tracks.insert(slot, t);
        for x in tl.audio_xfades.iter_mut().filter(|x| x.track >= slot) {
            x.track += 1;
        }
        tl.validate()?;
        Ok(tl)
    }
    /// The timeline without track `track`: its clips and transitions go with it, its explicit audio crossfades are dropped
    /// and every later one moves down one track. Refused: no such track (`EditError::NoTrack`).
    pub fn remove_track(&self, track: usize) -> Result<Timeline, EditError> {
        if track >= self.tracks.len() {
            return Err(EditError::NoTrack);
        }
        let mut tl = self.clone();
        tl.tracks.remove(track);
        tl.audio_xfades.retain(|x| x.track != track);
        for x in tl.audio_xfades.iter_mut().filter(|x| x.track > track) {
            x.track -= 1;
        }
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIATRACKGAIN (LEDGER SR864): the per-track gain and the one heard-gain sum (named tail block) ----
// `Track::gain_cdb` is a plain field of the Timeline value (undo, `dirty`, save follow), in the clip range
// (`GAIN_MIN_CDB..=GAIN_MAX_CDB`, `validate`'s `EditError::Gain`). THE RULE: a layer is heard at its clip's gain PLUS its
// track's ([`Timeline::heard_cdb`]: centi-dB add = linear gains multiply; no clamp, the sum is the true product).
// `schedule::audio_runs` builds every `Layer.gain_cdb` through it (both of its Layer sites), so Stria's render, preview,
// meters and export (`mix_run` / `mix_into`) AND the kernel Player's EDL mode (`vplay.rs` `layer_q8`) follow with no mix
// edit; a track at 0 dB gives the runs it gave before.
impl Timeline {
    /// The timeline with track `track`'s gain set to `cdb` centi-dB (`EditError::NoTrack` for no such track,
    /// `EditError::Gain` outside the clip range).
    pub fn set_track_gain(&self, track: usize, cdb: i32) -> Result<Timeline, EditError> {
        if !(GAIN_MIN_CDB..=GAIN_MAX_CDB).contains(&cdb) {
            return Err(EditError::Gain);
        }
        let mut tl = self.clone();
        tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?.gain_cdb = cdb;
        Ok(tl)
    }
    /// The gain a clip of gain `clip_cdb` on track `track` is heard at: the clip's plus the track's (0 for no such track).
    pub fn heard_cdb(&self, track: usize, clip_cdb: i32) -> i32 {
        clip_cdb + self.tracks.get(track).map_or(0, |t| t.gain_cdb)
    }
}

#[cfg(test)]
mod striatrackgain_tests {
    use super::*;

    /// M3: set_track_gain sets one track; refused NoTrack / Gain by name (the state untouched); validate refuses a raw
    /// out-of-range field; heard_cdb is the sum.
    #[test]
    fn striatrackgain_set_and_refusals() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = alloc::vec![Clip::new(a, 0, 10, 0).gained(-300)];
        assert_eq!(tl.tracks[t].gain_cdb, 0);
        let g = tl.set_track_gain(t, -602).unwrap();
        assert_eq!((g.tracks[t].gain_cdb, g.tracks[t].clips.clone(), g.heard_cdb(t, -300)), (-602, tl.tracks[t].clips.clone(), -902));
        assert_eq!(tl.set_track_gain(1, -602), Err(EditError::NoTrack));
        assert_eq!(tl.set_track_gain(t, GAIN_MAX_CDB + 1), Err(EditError::Gain));
        assert_eq!(tl.set_track_gain(t, GAIN_MIN_CDB - 1), Err(EditError::Gain));
        assert!(tl.set_track_gain(t, GAIN_MIN_CDB).is_ok() && tl.set_track_gain(t, GAIN_MAX_CDB).is_ok());
        let mut raw = tl.clone();
        raw.tracks[t].gain_cdb = GAIN_MAX_CDB + 1;
        assert_eq!(raw.validate(), Err(EditError::Gain));
        assert_eq!(tl.heard_cdb(7, -300), -300, "no such track: the clip's own");
    }
}

// ---- STRIACROP (LEDGER SR867): the per-clip crop, its geometry and THE crop pass (named tail block) ----
// A video clip's crop keeps a rect of the frame its render step holds (each side in 1/1000 of the frame) and places that
// rect back into the frame by the clip reel's size policy (`SizePolicy::place`, THE geometry), sampled by yuv_core::scale's
// ONE `nearest_rows` (generic over the sample: RGBA quads on the host, packed pixels elsewhere): the crop comes BEFORE the
// size policy. `Crop::NONE` is no crop (the render skips the pass: byte-identical frames). Stored in the EDL as
// `* UNA CROP <l> <t> <r> <b>` under its event (edl.rs). The kernel Player crops in its frame road
// (vplay.rs, NLE-CROP-KERNEL SR9010).

/// A clip's crop: the left / top / right / bottom bands cut away, each in 1/1000 of the frame's width or height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Crop {
    pub l: u16,
    pub t: u16,
    pub r: u16,
    pub b: u16,
}

impl Crop {
    /// No crop.
    pub const NONE: Crop = Crop { l: 0, t: 0, r: 0, b: 0 };
    /// Some picture is kept: `l + r < 1000` and `t + b < 1000`.
    pub fn ok(self) -> bool {
        (self.l as u32 + self.r as u32) < 1000 && (self.t as u32 + self.b as u32) < 1000
    }
    /// The rect a `w x h` frame keeps (at least 1 x 1, inside the frame; `w`, `h` > 0).
    pub fn rect(self, w: usize, h: usize) -> yuv_core::scale::Rect {
        let side = |n: usize, a: u16, b: u16| {
            let x = (n * a as usize / 1000).min(n - 1);
            let k = n.saturating_sub(x + n * b as usize / 1000).max(1).min(n - x);
            (x, k)
        };
        let ((x, w), (y, h)) = (side(w, self.l, self.r), side(h, self.t, self.b));
        yuv_core::scale::Rect { w, h, x, y }
    }
}

/// THE crop pass: the `w x h` frame `px` (row-major samples) with `crop`'s rect placed back into `w x h` by `fit`
/// ([`SizePolicy::place`]; Adopt places as Letterbox), the rest `bar`. A frame shorter than `w * h`, or an empty one, comes
/// back as it was.
pub fn crop_frame<T: Copy>(px: &[T], w: usize, h: usize, crop: Crop, fit: SizePolicy, bar: T) -> Vec<T> {
    if w == 0 || h == 0 || px.len() < w * h {
        return px.to_vec();
    }
    let mut out = alloc::vec![bar; w * h];
    place_frame(px, w, h, crop, fit, &mut out, w, yuv_core::scale::Rect { w, h, x: 0, y: 0 }); // STRIAPOSITIONSCALE (SR879): the one placement fn (file tail)
    out
}

impl Timeline {
    /// The same timeline with clip `idx` of `track` cropped by `crop` ([`Crop::NONE`] clears). Refused: no such track
    /// (`NoTrack`) or clip (`NoClip`), an audio track (`Kind`), a crop keeping no picture (`Crop`).
    pub fn set_crop(&self, track: usize, idx: usize, crop: Crop) -> Result<Timeline, EditError> {
        if self.tracks.get(track).ok_or(EditError::NoTrack)?.kind != Kind::Video {
            return Err(EditError::Kind);
        }
        if !crop.ok() {
            return Err(EditError::Crop);
        }
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.crop = crop;
        Ok(tl)
    }
    /// The crop of the frame a video step on `track` at tick `t` holds: the clip covering `t` (`outgoing` false), or, inside
    /// a transition on that track (`outgoing` true), the clip that ends at the transition's cut. None found: [`Crop::NONE`].
    pub fn crop_at(&self, track: usize, t: i64, outgoing: bool) -> Crop {
        let Some(tr) = self.tracks.get(track) else { return Crop::NONE };
        let c = if outgoing {
            tr.transitions.iter().find(|x| x.at <= t && t < x.at + x.dur).and_then(|x| tr.clips.iter().find(|c| c.end() == x.at))
        } else {
            tr.clips.iter().find(|c| c.covers(t))
        };
        c.map_or(Crop::NONE, |c| c.crop)
    }
}

// ---- STRIAOPACITY (LEDGER SR868): per-clip opacity, the model and its one op (named tail block) ----
// A video clip's `opacity` (percent) below [`OPAQUE`] lets the highest video track under it show through: the schedule
// gives that step a Dissolve `VideoMix` of the track below at `opacity / 100` (`schedule::opacity_mix`), the one mix both
// renderers already run. `* UNA ALPHA <pct>` in the EDL; the editor's `opacity <pct>` word.

/// STRIAOPACITY: full opacity (percent), every clip's default.
pub const OPAQUE: u8 = 100;

/// STRIAOPACITY: `validate`'s rule: an opacity is at most [`OPAQUE`], and only a video clip is ever below it.
fn opacity_ok(kind: Kind, c: &Clip) -> Result<(), EditError> {
    if c.opacity > OPAQUE || (c.opacity != OPAQUE && kind == Kind::Audio) || !c.opacity_keys.valid(kind) {
        return Err(EditError::Opacity);
    }
    Ok(())
}

impl Clip {
    /// STRIAOPACITY: the same clip at opacity `pct` (percent).
    pub fn with_opacity(self, pct: u8) -> Clip {
        Clip { opacity: pct, ..self }
    }
}

impl Timeline {
    /// STRIAOPACITY: every clip in `picks` (`(track, index)`) set to opacity `pct` (percent) as ONE edit; refused by name
    /// (`EditError::Opacity`) above [`OPAQUE`] or on an audio clip.
    pub fn set_opacity(&self, picks: &[(usize, usize)], pct: u8) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for &(track, idx) in picks {
            clip_mut(&mut tl, track, idx)?.opacity = pct;
        }
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIACLIPLINK (LEDGER SR863): the clip link group, its mates and the linked split (named tail block) ----
// `Clip::group` links clips (0 = unlinked): the editor's selection takes a clip's whole group (`EditorState::select`), so
// the set ops (`move_many`, `ripple_delete_many`, `lift_many`) carry it. `split_linked` cuts every member spanning the
// tick: the heads keep the id, the new tails share ONE fresh id (two linked pairs, not one group of four). Every other op
// carries the id through unchanged (`split` / `place` keep it on both halves).
impl Timeline {
    /// STRIACLIPLINK: a group id no clip carries (the largest + 1).
    pub fn next_group(&self) -> u32 {
        self.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.group).max().unwrap_or(0).saturating_add(1)
    }
    /// STRIACLIPLINK: every `(track, idx)` sharing clip `idx` of `track`'s nonzero group, itself included, in order (the
    /// clip alone for group 0; none for a bad pick).
    pub fn mates(&self, track: usize, idx: usize) -> Vec<(usize, usize)> {
        let Some(c) = self.tracks.get(track).and_then(|t| t.clips.get(idx)) else { return Vec::new() };
        if c.group == 0 {
            return alloc::vec![(track, idx)];
        }
        let mut v = Vec::new();
        for (t, tr) in self.tracks.iter().enumerate() {
            for (i, o) in tr.clips.iter().enumerate() {
                if o.group == c.group {
                    v.push((t, i));
                }
            }
        }
        v
    }
    /// STRIACLIPLINK: every clip in `picks` given group `g` (0 unlinks); refused `NoClip` / `NoTrack` like the set ops.
    pub fn set_group(&self, picks: &[(usize, usize)], g: u32) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for (t, i) in picks_desc(self, picks)? {
            tl.tracks[t].clips[i].group = g;
        }
        tl.validate()?;
        Ok(tl)
    }
    /// STRIACLIPLINK: [`Timeline::split`] at `t` on `track`; when the clip spanning `t` there is linked, every track
    /// holding a member of its group strictly spanning `t` is split too, and the new tails share one fresh group.
    pub fn split_linked(&self, track: usize, t: i64) -> Result<Timeline, EditError> {
        let g = self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.iter().find(|c| c.at < t && t < c.end()).map_or(0, |c| c.group);
        if g == 0 {
            return self.split(track, t);
        }
        let mut tl = self.split(track, t)?;
        let mut cut = alloc::vec![track];
        for (k, tr) in self.tracks.iter().enumerate() {
            if k != track && tr.clips.iter().any(|c| c.group == g && c.at < t && t < c.end()) {
                tl = tl.split(k, t)?;
                cut.push(k);
            }
        }
        let fresh = tl.next_group();
        for k in cut {
            if let Some(c) = tl.tracks[k].clips.iter_mut().find(|c| c.at == t && c.group == g) {
                c.group = fresh;
            }
        }
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIACOLORLIFT (LEDGER SR869): the per-clip grade, its op and THE per-pixel pass (named tail block) ----
// A clip's colour grade: brightness / contrast / saturation, each in 1/1000 in `GRADE_MIN..=GRADE_MAX` (0 = unchanged).
// [`Grade::apply`] is THE per-pixel pass (integer, straight RGBA, alpha untouched): saturation about the pixel's luma Y' by
// yuv_core's ONE RGB -> Y' weights (`rgb_coeffs(KR_KB_601, true)`, the export converter's derivation; no second table), then
// contrast about 128, then brightness as an offset of `255 b / 1000`, one clamp at the end. Stria's render calls it on the
// RGBA a video step holds (`handlers/stria/src/nle.rs`, its own clip's and a transition's outgoing clip's); an IDENTITY
// grade is no pass at all. Video clips only (`validate`: a graded audio clip is `EditError::Kind`). The kernel Player
// grades it too (vplay.rs `edl_grade` / `edl_graded`, NLE-GRADE-KERNEL BUILT by STRIAGRADENEXT SR992).

/// A clip's colour grade, each field in 1/1000 (`GRADE_MIN..=GRADE_MAX`; 0 = unchanged).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Grade {
    pub brightness: i16,
    pub contrast: i16,
    pub saturation: i16,
}

/// The range each [`Grade`] field may carry.
pub const GRADE_MIN: i16 = -1000;
pub const GRADE_MAX: i16 = 1000;

impl Grade {
    /// No change: the render runs no pass.
    pub const IDENTITY: Grade = Grade { brightness: 0, contrast: 0, saturation: 0 };

    /// Every field inside `GRADE_MIN..=GRADE_MAX`.
    pub fn in_range(self) -> bool {
        [self.brightness, self.contrast, self.saturation].iter().all(|v| (GRADE_MIN..=GRADE_MAX).contains(v))
    }

    /// THE per-pixel pass over straight RGBA `rgba` (alpha untouched). Exact at [`Grade::IDENTITY`].
    pub fn apply(self, rgba: &mut [u8]) {
        let (ky, _, _, _) = yuv_core::rgb_coeffs(yuv_core::KR_KB_601, true);
        let (b, c, s) = (self.brightness as i64, self.contrast as i64, self.saturation as i64);
        let off = grade_rdiv(255 * b, 1000);
        for px in rgba.chunks_exact_mut(4) {
            let (r, g, bl) = (px[0] as i64, px[1] as i64, px[2] as i64);
            let y = (ky[0] * r + ky[1] * g + ky[2] * bl + 32768) >> 16;
            for ch in px.iter_mut().take(3) {
                let v = *ch as i64;
                let v = y + grade_rdiv((v - y) * (1000 + s), 1000);
                let v = 128 + grade_rdiv((v - 128) * (1000 + c), 1000);
                *ch = (v + off).clamp(0, 255) as u8;
            }
        }
    }
}

/// `n / d` (`d > 0`) rounded half away from zero.
fn grade_rdiv(n: i64, d: i64) -> i64 {
    if n >= 0 { (2 * n + d) / (2 * d) } else { -((-2 * n + d) / (2 * d)) }
}

/// `validate`'s grade rule: every field in range (`EditError::Grade`), and only a video clip graded (`EditError::Kind`).
fn grade_ok(kind: Kind, c: &Clip) -> Result<(), EditError> {
    if !c.grade.in_range() {
        return Err(EditError::Grade);
    }
    if kind != Kind::Video && c.grade != Grade::IDENTITY {
        return Err(EditError::Kind);
    }
    Ok(())
}

impl Timeline {
    /// The timeline with clip `idx` of `track` graded `g` (refused by `validate`: `EditError::Grade`, `EditError::Kind`).
    pub fn set_grade(&self, track: usize, idx: usize, g: Grade) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.grade = g;
        tl.validate()?;
        Ok(tl)
    }

    /// The grade of the clip a video step on `track` shows at tick `t`: its own clip (`outgoing` false: the clip covering
    /// `t`), or a transition's outgoing clip (`outgoing` true: the last clip on the track ending at or before `t`, the cut's
    /// outgoing for a plain transition and for one to black). No track or no such clip: [`Grade::IDENTITY`].
    pub fn grade_at(&self, track: Option<usize>, t: i64, outgoing: bool) -> Grade {
        let Some(tr) = track.and_then(|i| self.tracks.get(i)) else { return Grade::IDENTITY };
        let c = if outgoing { tr.clips.iter().filter(|c| c.end() <= t).max_by_key(|c| c.end()) } else { tr.clips.iter().find(|c| c.covers(t)) };
        c.map_or(Grade::IDENTITY, |c| c.grade)
    }
}

// ---- STRIAPAN (LEDGER SR861): per-clip pan (named tail block) ----
// A clip carries [`Clip::pan_cq8`] (0 = centre, the default every constructor gives); `set_pan` is `set_gain`'s shape, the
// editor's `pan <x>` word commits it, the EDL writes it as `* UNA PAN <cq8>`, and `schedule::audio_runs` copies it onto
// each [`schedule::Layer`]. The ONE law is [`schedule::pan_q16`]; Stria's render and the kernel Player apply it through
// [`schedule::pan_mix_q16`] (STRIAKPAN SR9015).
impl Timeline {
    /// STRIAPAN: set a clip's pan (`pan_cq8`, -128..=127; every i8 is a pan, so only the clip's address is refused).
    pub fn set_pan(&self, track: usize, idx: usize, pan_cq8: i8) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.pan_cq8 = pan_cq8;
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIATRACKREORDER (LEDGER SR877): swap a track with its same-kind neighbour (named tail block) ----
// `track-up` / `track-down` reorder tracks WITHIN a kind: the track swaps with the NEAREST track of the same kind at a lower
// (up: toward row 0 on screen, which is DOWN in the video composite, `schedule::top` taking the highest index) or higher
// index, other-kind tracks skipped. The kind in every index slot stays fixed, so `edl::write`'s per-kind channel numbers
// and `edl::parse`'s canonical rebuild (all video, then audio) give the same order back. A track carries its clips and its
// transitions; the one other model field naming a track index, `audio_xfades[].track`, is remapped by `track_swapped` and
// re-sorted. `validate` stays the one gate. Refused: no such track, or no same-kind track that way (`EditError::NoTrack`).

/// STRIATRACKREORDER: where index `i` lands when tracks `a` and `b` swap.
pub fn track_swapped(i: usize, a: usize, b: usize) -> usize {
    if i == a {
        b
    } else if i == b {
        a
    } else {
        i
    }
}

impl Timeline {
    /// STRIATRACKREORDER: the nearest track of `track`'s kind at a lower (`up`) or higher index (`EditError::NoTrack`: none,
    /// or no such track).
    pub fn track_neighbour(&self, track: usize, up: bool) -> Result<usize, EditError> {
        let k = self.tracks.get(track).ok_or(EditError::NoTrack)?.kind;
        let same = |&j: &usize| self.tracks[j].kind == k;
        let j = if up { (0..track).rev().find(same) } else { (track + 1..self.tracks.len()).find(same) };
        j.ok_or(EditError::NoTrack)
    }
    /// STRIATRACKREORDER: the timeline with `track` swapped with its same-kind neighbour ([`Timeline::track_neighbour`]).
    pub fn swap_track(&self, track: usize, up: bool) -> Result<Timeline, EditError> {
        let j = self.track_neighbour(track, up)?;
        let mut tl = self.clone();
        tl.tracks.swap(track, j);
        for x in tl.audio_xfades.iter_mut() {
            x.track = track_swapped(x.track, track, j);
        }
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        tl.validate()?; self.same_implied_fades(&tl, track, j)?; // STRIATRACKORDERKEYS (SR922): a reorder that re-times an implied audio fade is refused (file tail)
        Ok(tl)
    }
}

// ---- STRIAMARKERRENAME (LEDGER SR895): rename one marker / remove them all (named tail block) ----
// Two more pure ops on `Timeline::markers` (BP-handlers-14), reached from the editor's `mark <name>` / `unmark all` words
// through its ONE commit. `Timeline::mark` keeps refusing a taken tick: the EDL reader relies on it (a duplicate tick in a
// file is a syntax error), so the rename is its own op.

impl Timeline {
    /// The timeline with the marker at tick `at` renamed `name` (its tick and order kept); `None` when no marker stands
    /// there or it already carries `name`.
    pub fn rename_marker(&self, at: i64, name: &str) -> Option<Timeline> {
        let i = self.markers.binary_search_by_key(&at, |m| m.at).ok()?;
        if self.markers[i].name == name {
            return None;
        }
        let mut tl = self.clone();
        tl.markers[i].name = String::from(name);
        Some(tl)
    }
    /// The timeline with no marker; `None` when it has none.
    pub fn unmark_all(&self) -> Option<Timeline> {
        if self.markers.is_empty() {
            return None;
        }
        let mut tl = self.clone();
        tl.markers.clear();
        Some(tl)
    }
}

#[cfg(test)]
mod striamarkerrename_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    /// STRIAMARKERRENAME M3: `rename_marker` renames only the marker at that tick (ticks and order kept, `validate` Ok);
    /// an empty tick and the same name are `None`.
    #[test]
    fn striamarkerrename_rename_marker_keeps_the_tick() {
        let t = tl().mark(2, "A").unwrap().mark(5, "B").unwrap();
        let r = t.rename_marker(5, "Intro").expect("the marker at 5");
        assert_eq!(r.markers, alloc::vec![Marker { at: 2, name: "A".into(), colour: 0, len: 0 }, Marker { at: 5, name: "Intro".into(), colour: 0, len: 0 }]);
        assert_eq!(r.validate(), Ok(()));
        assert!(t.rename_marker(4, "X").is_none(), "no marker at 4");
        assert!(t.rename_marker(5, "B").is_none(), "already named B");
        assert_eq!(t.mark(5, "C"), Err(EditError::Marker), "the pure mark still refuses a taken tick");
    }

    /// STRIAMARKERRENAME M3: `unmark_all` clears every marker; `None` with none.
    #[test]
    fn striamarkerrename_unmark_all() {
        let t = tl().mark(2, "A").unwrap().mark(5, "B").unwrap();
        let u = t.unmark_all().expect("two markers");
        assert!(u.markers.is_empty());
        assert_eq!(u, tl());
        assert!(tl().unmark_all().is_none());
    }
}

// ---- STRIAPASTEINSERT (LEDGER SR896): paste through place in a mode (named tail block) ----
// SR854's walk took a mode (`Timeline::paste_as`); the plain paste stays THE never-overwrite paste, one walk for all three.

impl Timeline {
    /// SR854's paste: `paste_as` with no mode (an item meeting a clip is refused `EditError::Overlap`).
    pub fn paste(&self, items: &[(usize, Kind, Clip)]) -> Result<Timeline, EditError> {
        self.paste_as(items, None)
    }
}

// ---- STRIAFREEZEFRAME (LEDGER SR880): a one-frame hold as a rated one-tick clip — hold_rate, Timeline::freeze (named tail block) ----
// A freeze is NOT a new clip kind: it is SR829's rated clip over a ONE-tick source span `f..f+1` at `hold_rate(n)` =
// `ceil(0x1_0000 / n)`. Its `len()` (`rated_len`) is `ceil(0x1_0000 / r)`, exactly `n` whenever `n * (n - 1) <= 0x1_0000`
// (n <= 256: a 2 s hold at any fps <= 128), and for EVERY rate >= 1 `(len - 1) * r < 0x1_0000`, so `src_at` is `f` on every
// covered tick: the schedule names one source tick, `seek_for` sees the run continue, `Vid::show` holds the decoded frame.
// The longest hold is 65536 ticks (rate 1). `freeze` lays it by `place` (`Mode::Insert`), which already splits the clip
// under the playhead (`split_at`, `cut_clean`) and ripples the rest of that track; the EDL keeps it as the hold's `M2` line.
// The kernel Player plays a video hold (STRIAKFREEZE SR9008: `Timeline::rated_unheld`, `held_ticks`) and refuses every other rated clip by name (`rate-unsupported`, SR829).

/// STRIAFREEZEFRAME: the length of the `freeze` word's hold, seconds.
pub const FREEZE_SECS: i64 = 2;

/// STRIAFREEZEFRAME: the Q16.16 rate at which a one-tick source span covers `ticks` timeline ticks: `ceil(0x1_0000 / ticks)`,
/// at least 1 (so a hold is never longer than 65536 ticks); `ticks < 1` gives 1x (callers refuse it first).
pub fn hold_rate(ticks: i64) -> u32 {
    if ticks < 1 {
        return 0x1_0000;
    }
    if ticks >= 0x1_0000 {
        return 1;
    }
    ((0x1_0000 + ticks - 1) / ticks) as u32
}

impl Timeline {
    /// STRIAFREEZEFRAME: hold the frame shown at tick `t` for `ticks` ticks: on the topmost video track with a clip covering
    /// `t` (`schedule::top`, what the preview shows), that clip's source tick `f = src_at(t)` laid as `f..f+1` at
    /// [`hold_rate`] by `place` (`Mode::Insert`) at `t`. Returns the new timeline and the track. Refused by name: `ticks < 1`
    /// `Empty`; no video clip covers `t` `NoClip`; a rated clip under `t` off its frame grid `OffGrid` (`place`'s own; SR9848); any
    /// transition / `validate` refusal is `place`'s. Only that track ripples (other tracks stay: NLE-FREEZE-SYNC owed).
    pub fn freeze(&self, t: i64, ticks: i64) -> Result<(Timeline, usize), EditError> {
        if ticks < 1 {
            return Err(EditError::Empty);
        }
        if self.freeze_mix(t).is_some() { return Err(EditError::HoldMix); } // STRIAFREEZEMIX (SR9852): inside a transition's mix, or under a transition to black, refused by name (file tail)
        let (track, ci) = crate::schedule::top(self, Kind::Video, t).ok_or(EditError::NoClip)?;
        let c = self.tracks[track].clips[ci];
        let f = c.src_at(t);
        let hold = c.held(f, t).at_rate(hold_rate(ticks)); if hold.len() != ticks { return Err(EditError::Hold); } // STRIAFREEZELEN (SR916): an inexact hold refused by name; STRIAFREEZELOOK (SR9862): the frozen clip's value, timing replaced (file tail)
        Ok((self.place(track, hold, Mode::Insert)?, track))
    }
}

#[cfg(test)]
mod striafreezeframe_tests {
    extern crate std;
    use super::*;

    /// V1: A[0,20)@0 and B[0,10)@30; A1: A[0,20)@0.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    #[test]
    fn striafreezeframe_hold_rate_exact() {
        for fps in [24i64, 25, 30, 50, 60, 120] {
            let n = FREEZE_SECS * fps;
            let h = Clip::new(SourceId(0), 7, 8, 0).at_rate(hold_rate(n));
            assert_eq!(h.len(), n, "fps {fps}");
            assert!((h.at..h.end()).all(|t| h.src_at(t) == 7), "fps {fps}: a pure hold");
        }
        let h = Clip::new(SourceId(0), 7, 8, 0).at_rate(hold_rate(1000));
        assert_eq!((hold_rate(1000), h.len()), (66, 993), "past n = 256 the hold rounds, still a hold");
        assert!((h.at..h.end()).all(|t| h.src_at(t) == 7));
        assert_eq!((hold_rate(50), hold_rate(1 << 20), hold_rate(0)), (1311, 1, 0x1_0000));
        std::println!("striafreezeframe: hold_rate(50) = 1311 -> len 50; hold_rate(1000) = 66 -> len 993");
    }

    #[test]
    fn striafreezeframe_inserts_and_ripples() {
        let tl = fixture();
        let (a, b) = (SourceId(0), SourceId(1));
        let (fr, track) = tl.freeze(7, 50).unwrap();
        assert_eq!(track, 0);
        let v = &fr.tracks[0].clips;
        assert_eq!(v.len(), 4);
        assert_eq!((v[0].src, v[0].src_in, v[0].src_out, v[0].at), (a, 0, 7, 0));
        assert_eq!((v[1].src, v[1].src_in, v[1].src_out, v[1].at, v[1].rate_q16, v[1].len()), (a, 7, 8, 7, 1311, 50));
        assert!((7..57).all(|t| v[1].src_at(t) == 7), "every hold tick shows source tick 7");
        assert_eq!((v[2].src, v[2].src_in, v[2].src_out, v[2].at), (a, 7, 20, 57));
        assert_eq!((v[3].src, v[3].at), (b, 80), "a later clip moves by the hold");
        assert_eq!(fr.tracks[1], tl.tracks[1], "the audio track does not ripple (NLE-FREEZE-SYNC owed)");
        let (on_cut, _) = tl.freeze(30, 50).unwrap();
        assert_eq!((on_cut.tracks[0].clips[1].src, on_cut.tracks[0].clips[1].src_in, on_cut.tracks[0].clips[1].at), (b, 0, 30), "on a cut: the incoming first frame");
        let mut two = tl.clone();
        two.add_track(Kind::Video);
        two.tracks[2].clips = alloc::vec![Clip::new(b, 20, 30, 5)];
        let (top, track) = two.freeze(7, 50).unwrap();
        assert_eq!((track, top.tracks[2].clips[1].src_in), (2, 22), "the topmost video track wins, as in the preview");
        assert_eq!(top.tracks[0], two.tracks[0]);
        std::println!("striafreezeframe: freeze at 7 -> A 0..7 | A 7..8 @7 len 50 | A 7..20 @57 | B @80");
    }

    #[test]
    fn striafreezeframe_refusals() {
        let tl = fixture();
        assert_eq!(tl.freeze(tl.end(), 50), Err(EditError::NoClip), "at the end");
        assert_eq!(tl.freeze(25, 50), Err(EditError::NoClip), "in a video gap");
        assert_eq!(tl.freeze(7, 0), Err(EditError::Empty));
        let mut audio = tl.clone();
        audio.tracks.remove(0);
        assert_eq!(audio.freeze(7, 50), Err(EditError::NoClip), "an audio clip is not a picture");
        let mut slow = tl.clone();
        slow.tracks[0].clips[0] = Clip::new(SourceId(0), 0, 10, 0).at_rate(0x8000);
        assert_eq!(slow.freeze(3, 50), Err(EditError::OffGrid), "mid-hold of a 0.5x clip"); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        assert!(slow.freeze(2, 50).is_ok(), "on the 0.5x clip's frame grid");
    }

    #[test]
    fn striafreezeframe_one_undo_step() {
        let tl = fixture();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(7);
        assert_eq!(st.verb("freeze"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selection, st.timeline.end()), (1, Some((0, 1)), tl.end() + 50));
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores the whole timeline");
        st.seek(st.timeline.end());
        assert_eq!(st.verb("freeze"), Some(Err(EditError::NoClip)));
        assert_eq!(st.undo_depth(), 0, "a refusal pushes no undo step");
    }

    #[test]
    fn striafreezeframe_edl_round_trip() {
        let mut tl = fixture();
        tl.tracks.remove(1);
        let (fr, _) = tl.freeze(7, 50).unwrap();
        let s = crate::edl::write(&fr, "FREEZE").unwrap();
        assert_eq!(s.matches("M2 ").count(), 1, "{s}");
        assert!(s.contains("M2   A        000.5001068115234375 00:00:00:07\n"), "{s}");
        let back = crate::edl::parse(&s, 25).unwrap();
        assert_eq!(back, fr);
        assert_eq!(crate::edl::write(&back, "FREEZE").unwrap(), s, "write(parse(write)) byte-identical");
    }
}


// ---- STRIAPOSITIONSCALE (LEDGER SR879): the per-clip position / scale, THE placement fn and the picture-in-picture composite (named tail block) ----
// A video clip's `xform` places its frame into a rect of the output frame: top-left (`x`, `y`) and side scale `s`, each in
// 1/1000 of the frame (uniform: the rect keeps the frame's aspect), inside the frame. [`Xform::NONE`] is the whole frame (no
// placement: byte-identical frames). A transformed clip rides STRIAOPACITY's two-layer schedule (the track below is the
// step's outgoing `VideoMix`); the render's [`xform_frame`] places the top into the rect over the lower frame through ONE
// [`place_frame`] (the crop pass's own placement, a destination rect instead of the whole frame) and mixes only the rect
// with `vmix::mix_step` when not opaque. Stored in the EDL as `* UNA XFORM <x> <y> <s>` under its event (edl.rs). The
// kernel Player composes a placed step through the same [`xform_frame`], by [`Timeline::place_step`] (STRIAKXFORM SR9011).

/// A clip's placement: top-left `x`, `y` and side scale `s`, each in 1/1000 of the frame's width / height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Xform {
    pub x: u16,
    pub y: u16,
    pub s: u16,
}

impl Default for Xform {
    fn default() -> Xform {
        Xform::NONE
    }
}

impl Xform {
    /// The whole frame (no placement).
    pub const NONE: Xform = Xform { x: 0, y: 0, s: 1000 };
    /// The `pip` word's preset: the bottom-right quarter, 1/40 of the frame in from the edges.
    pub const PIP: Xform = Xform { x: 725, y: 725, s: 250 };
    /// The rect stays inside the frame: `1 <= s`, `x + s <= 1000`, `y + s <= 1000`.
    pub fn ok(self) -> bool {
        self.s >= 1 && self.x as u32 + self.s as u32 <= 1000 && self.y as u32 + self.s as u32 <= 1000
    }
    /// The rect of a `w x h` frame (at least 1 x 1, inside the frame; `w`, `h` > 0).
    pub fn rect(self, w: usize, h: usize) -> yuv_core::scale::Rect {
        let side = |n: usize, o: u16| {
            let x = (n * o as usize / 1000).min(n - 1);
            (x, (n * self.s as usize / 1000).max(1).min(n - x))
        };
        let ((x, w), (y, h)) = (side(w, self.x), side(h, self.y));
        yuv_core::scale::Rect { w, h, x, y }
    }
}

/// THE placement: `crop`'s rect of the `w x h` frame `px` placed by `fit` ([`SizePolicy::place`]; Adopt places as
/// Letterbox) into the rect `dst` of `out` (rows `ow` samples wide), sampled by yuv_core's ONE `nearest_rows`; the rest of
/// `out` is left as it was. A frame shorter than `w * h`, an empty one, an empty `dst`, or a `dst` past `out` places nothing.
#[allow(clippy::too_many_arguments)]
pub fn place_frame<T: Copy>(px: &[T], w: usize, h: usize, crop: Crop, fit: SizePolicy, out: &mut [T], ow: usize, dst: yuv_core::scale::Rect) {
    if w == 0 || h == 0 || px.len() < w * h || dst.w == 0 || dst.h == 0 || dst.x + dst.w > ow || (dst.y + dst.h) * ow > out.len() {
        return;
    }
    let k = crop.rect(w, h);
    let p = fit.place(k.w, k.h, dst.w, dst.h);
    let (sx, sy) = (k.x + p.src.x, k.y + p.src.y);
    let pic = yuv_core::Picture { w: p.src.w, h: p.src.h, y: &px[sy * w + sx..], u: &[], v: &[], y_stride: w, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true };
    if p.dst.w == 0 || p.dst.h == 0 || !yuv_core::scale::fits(&pic) {
        return;
    }
    let mut ry = alloc::vec![px[0]; p.dst.w];
    yuv_core::scale::nearest_rows(&pic, p.dst.w, p.dst.h, &mut ry, &mut [], &mut [], |r, row| {
        let o = (dst.y + p.dst.y + r) * ow + dst.x + p.dst.x;
        out[o..o + p.dst.w].copy_from_slice(&row.y[..p.dst.w]);
    });
}

/// THE picture-in-picture composite: the step's `top` frame (`w x h` RGBA, its `crop` placed by `fit`) in `xf`'s rect over
/// the `under` frame (the track below, or black), at the top's weight `t` (the schedule's `VideoMix::t`, opacity / 100).
/// Opaque (`t >= 1`): the top placed straight into the rect. Otherwise only the rect passes through `vmix::mix_step`'s
/// Dissolve (the top placed into a copy of the rect's lower pixels, mixed over them). Outside the rect: `under`, byte for
/// byte. Frames shorter than `w * h` come back as `under`.
#[allow(clippy::too_many_arguments)]
pub fn xform_frame(top: &[[u8; 4]], under: &[[u8; 4]], w: usize, h: usize, crop: Crop, fit: SizePolicy, xf: Xform, t: schedule::Frac) -> Vec<[u8; 4]> {
    let mut out = under.to_vec();
    if w == 0 || h == 0 || top.len() < w * h || under.len() < w * h {
        return out;
    }
    let r = xf.rect(w, h);
    if t.num >= t.den {
        place_frame(top, w, h, crop, fit, &mut out, w, r);
        return out;
    }
    let mut low: Vec<[u8; 4]> = (0..r.h).flat_map(|y| under[(r.y + y) * w + r.x..(r.y + y) * w + r.x + r.w].iter().copied()).collect();
    let mut placed = low.clone();
    place_frame(top, w, h, crop, fit, &mut placed, r.w, yuv_core::scale::Rect { w: r.w, h: r.h, x: 0, y: 0 });
    vmix::mix_step(TransitionKind::Dissolve, t, low.as_flattened_mut(), placed.as_flattened(), r.w as u32, r.h as u32);
    for y in 0..r.h {
        let o = (r.y + y) * w + r.x;
        out[o..o + r.w].copy_from_slice(&low[y * r.w..(y + 1) * r.w]);
    }
    out
}

impl Timeline {
    /// The same timeline with clip `idx` of `track` placed by `xf` ([`Xform::NONE`] clears). Refused: no such track
    /// (`NoTrack`) or clip (`NoClip`), an audio track (`Kind`), a rect off the frame (`Xform`).
    pub fn set_xform(&self, track: usize, idx: usize, xf: Xform) -> Result<Timeline, EditError> {
        if self.tracks.get(track).ok_or(EditError::NoTrack)?.kind != Kind::Video {
            return Err(EditError::Kind);
        }
        if !xf.ok() {
            return Err(EditError::Xform);
        }
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.xform = xf;
        Ok(tl)
    }
    /// The placement of the clip covering tick `t` on `track` ([`Xform::NONE`] when none).
    pub fn xform_at(&self, track: usize, t: i64) -> Xform {
        self.tracks.get(track).and_then(|tr| tr.clips.iter().find(|c| c.covers(t))).map_or(Xform::NONE, |c| c.xform_at(t)) // STRIAXFORMKEYS (SR9049): a keyed clip's placement at the tick (file tail)
    }
}

// ---- STRIALINKAUTO (LEDGER SR911): the opened media file's V1 / A1 pairs linked (named tail block) ----
// `stria::nle::Sources::from_media` lays one file's picture and sound on their own tracks; `link_av` gives each video
// clip and the audio clip laid at the same tick for the same length ONE fresh group (SR863's `Clip::group`), one id per
// pair, so selecting a segment takes its sound. Only `group` changes; an unpaired or already linked clip is left alone.
impl Timeline {
    /// STRIALINKAUTO: the first video and first audio track's equal clips (same `at`, same `len`) linked pair by pair.
    pub fn link_av(&self) -> Timeline {
        let mut tl = self.clone();
        let (Some(v), Some(a)) = (tl.tracks.iter().position(|t| t.kind == Kind::Video), tl.tracks.iter().position(|t| t.kind == Kind::Audio)) else { return tl };
        for i in 0..tl.tracks[v].clips.len() {
            let c = tl.tracks[v].clips[i];
            if c.group != 0 {
                continue;
            }
            let Some(j) = tl.tracks[a].clips.iter().position(|o| o.group == 0 && o.at == c.at && o.len() == c.len()) else { continue };
            let g = tl.next_group();
            tl.tracks[v].clips[i].group = g;
            tl.tracks[a].clips[j].group = g;
        }
        tl.link_av_near(v, a) // STRIALINKAUTOFUZZ (SR928): then the pairs one tick apart by rounding, mutually unique only (file tail)
    }
}

// ---- STRIALINKAUTOFUZZ (LEDGER SR928): link_av's near pass, the V1 / A1 pairs one tick apart by rounding (named tail block) ----
// `lay_edit_list` rounds each stream's edits in its own media timescale, so a picture and its sound can land one tick
// apart in `at` and / or `len()`. After `link_av`'s exact pass, a still-unlinked V clip and A clip of the same source
// within one tick in both are NEAR; a near pair links (one fresh group) only when each is the other's ONLY near
// candidate. Two audio clips near one video clip, or two video clips near one audio clip, are all left unlinked.
impl Timeline {
    /// STRIALINKAUTOFUZZ: the near pass of [`Timeline::link_av`] on video track `v` and audio track `a`.
    fn link_av_near(mut self, v: usize, a: usize) -> Timeline {
        let near = |c: &Clip, o: &Clip| c.group == 0 && o.group == 0 && c.src == o.src && (o.at - c.at).abs() <= 1 && (o.len() - c.len()).abs() <= 1 && (o.src_in - c.src_in).abs() <= 1; // STRIALINKAUTOMORE (SR968): src_in within one tick too
        let mut pairs: Vec<(usize, usize)> = Vec::new();
        for (i, c) in self.tracks[v].clips.iter().enumerate() {
            let mut cand = self.tracks[a].clips.iter().enumerate().filter(|(_, o)| near(c, *o)).map(|(j, _)| j);
            let (Some(j), None) = (cand.next(), cand.next()) else { continue };
            let o = &self.tracks[a].clips[j];
            if self.tracks[v].clips.iter().filter(|w| near(*w, o)).count() == 1 {
                pairs.push((i, j));
            }
        }
        for (i, j) in pairs {
            let g = self.next_group();
            self.tracks[v].clips[i].group = g;
            self.tracks[a].clips[j].group = g;
        }
        self
    }
}

// ---- STRIAGAPSBLACK (LEDGER SR909): close-gaps removes the black fades of a closed gap (named tail block) ----
// A gap between two clips that `close_gaps` closes leaves no black to fade to or from: a to-black at the gap's start (the
// outgoing's end) would gain an incoming clip, a from-black at its end (the incoming's start) an outgoing one. Both are
// REMOVED in the same value, before the shift, so the cut becomes a plain cut (their audio fades are derived from them by
// tick and go with them). The leading gap is not touched here: a from-black there stays valid at tick 0.
impl Timeline {
    /// STRIAGAPSBLACK: drop `track`'s to-black at `start` and from-black at `end` (the gap `start..end` is closing).
    fn drop_gap_blacks(&mut self, track: usize, start: i64, end: i64) {
        if let Some(t) = self.tracks.get_mut(track) {
            t.transitions.retain(|x| !gap_black(x, start, end)); // STRIAGAPSTHREE (SR9028): the one black predicate (file tail)
        }
    }

    /// STRIAGAPSBLACK: how many gaps [`Timeline::close_gaps`] would close on `track`: the clips starting after the previous
    /// clip's end (0 for the first, so the leading gap counts). A bad track: 0.
    pub fn gap_count(&self, track: usize) -> usize {
        let Some(t) = self.tracks.get(track) else { return 0 };
        let mut end = 0;
        let mut n = 0;
        for c in &t.clips {
            if c.at > end {
                n += 1;
            }
            end = end.max(c.end());
        }
        n
    }
}

// ---- STRIALINKTRIM (LEDGER SR910): a trim, ripple trim or slip carried to every link mate (named tail block) ----
// The editor's trim doors (`EditorState::trim`, `ripple_trim`, `slip_selected`) run their op on the primary clip, then
// `linked` runs the same op, by the same source delta (a mate of another rate or direction: the same timeline span, editor.rs SR9866 / SR10016 tails), on every other member of its group (`Timeline::mates`), chained
// on the edited timeline: one refusal refuses the whole edit, success is ONE commit. Group 0 is the primary alone, so
// `linked` returns the timeline unchanged. None of these ops reorders a track or touches a group, so the picks hold.
impl Timeline {
    /// STRIALINKTRIM: `self` (the timeline after the primary clip `idx` of `track` was edited) with `op(tl, track, idx,
    /// clip)` applied to each of that clip's link mates in turn; the first refusal is the result.
    pub fn linked(self, track: usize, idx: usize, op: impl Fn(&Timeline, usize, usize, Clip) -> Result<Timeline, EditError>) -> Result<Timeline, EditError> {
        let mut tl = self;
        for (k, i) in tl.mates(track, idx) {
            if (k, i) == (track, idx) {
                continue;
            }
            let m = *tl.tracks.get(k).and_then(|t| t.clips.get(i)).ok_or(EditError::NoClip)?;
            tl = op(&tl, k, i, m)?;
        }
        Ok(tl)
    }
}

// ---- STRIATRACKORDERKEYS (LEDGER SR922): the track's name and the implied-fade guard of a reorder (named tail block) ----
// `crossfade_of` and `black_pair` take the TOPMOST video track (highest index, STRIAXFADEPAIRTOP SR9977) carrying a matching transition, so swapping two
// video tracks that both carry one at a cut, with different values, would change the audio fade that cut implies (and the
// schedule both faces call would re-time the sound). `swap_track` refuses that by name (`EditError::Crossfade`): a track
// ORDER edit never changes what is heard. An audio swap cannot trip it (the clips and their explicit xfade travel with the
// track). `track_name` is the message row's `V2` / `A1` (kind letter + `track_number`).
impl Timeline {
    /// STRIATRACKORDERKEYS: a track's name, its kind letter and its number within the kind (`V2`, `A1`).
    pub fn track_name(&self, track: usize) -> Option<String> {
        let k = if self.tracks.get(track)?.kind == Kind::Video { "V" } else { "A" };
        Some(alloc::format!("{k}{}", self.track_number(track)?))
    }
    /// STRIATRACKORDERKEYS: every audio clip's implied fades (`audio_crossfade`, `crossfade_at`, `fade_to_silence`) in
    /// `self` equal those of the same clip in `after`, where tracks `a` and `b` swapped (`EditError::Crossfade`: one differs).
    fn same_implied_fades(&self, after: &Timeline, a: usize, b: usize) -> Result<(), EditError> {
        for (t, tr) in self.tracks.iter().enumerate() {
            if tr.kind != Kind::Audio {
                continue;
            }
            let u = track_swapped(t, a, b);
            for ci in 0..tr.clips.len() {
                let before = (self.audio_crossfade(t, ci), self.crossfade_at(t, ci), self.fade_to_silence(t, ci));
                let now = (after.audio_crossfade(u, ci), after.crossfade_at(u, ci), after.fade_to_silence(u, ci));
                if before != now {
                    return Err(EditError::Crossfade);
                }
            }
        }
        Ok(())
    }
}
// ---- STRIAFREEZELEN (LEDGER SR916): the hold's length and its sync choice — Timeline::freeze_all, ripple_gap (named tail block) ----
// `Timeline::freeze` stays THE one hold road; it now refuses by name (`EditError::Hold`) a length the one-tick hold rate cannot
// lay exactly: `len(hold) == ticks` holds for 511 counts in 1..=65536 (every n <= 256, n(n-1) <= 0x1_0000 being sufficient, not
// necessary: 258, 512, 65536 are exact, 257 and 500 are not). `freeze_all` is `freeze` and then, on EVERY other track, the same
// gap opened at the playhead (`ripple_gap`: `place` Insert's room-making without the clip), in ONE value: a refusal on any track
// (`OffGrid` off a rated clip's grid (SR9848), `Transition` for a transition or audio crossfade on a cut at the playhead) refuses the whole
// op. The export marks at or after the playhead move with `freeze_all` (STRIAFREEZEMARKS SR931); plain `freeze` leaves them.
impl Timeline {
    /// STRIAFREEZELEN: [`Timeline::freeze`] at tick `t` for `ticks` ticks, and every other track rippled by `ticks` at `t` (the
    /// clip spanning `t` split, every clip from `t` on moved later), so picture and sound stay in sync after the hold. Returns
    /// the new timeline and the hold's track. Refused by name: `freeze`'s own refusals, and any track's `ripple_gap` refusal.
    pub fn freeze_all(&self, t: i64, ticks: i64) -> Result<(Timeline, usize), EditError> {
        let (mut tl, track) = self.freeze(t, ticks)?;
        for k in (0..tl.tracks.len()).filter(|&k| k != track) {
            tl = tl.ripple_gap(k, t, ticks)?;
        }
        Ok((tl.ripple_marks(t, ticks)?.ripple_markers(t, ticks), track)) // STRIAFREEZEMARKS (SR931): the export marks at or after the hold ride the ripple; STRIAFREEZEMARKERS (SR9808): the markers ride too (file tail)
    }

    /// STRIAFREEZELEN: open a gap of `len` ticks at tick `at` on `track`: the clip strictly spanning `at` is split there (a
    /// rated clip off its frame grid `OffGrid`, SR9848), every clip from `at` on moves later by `len`, the track's transitions and audio
    /// crossfades follow (`retarget_transitions`; one on a cut at `at` is gone: `Transition`); `validate` is the gate.
    fn ripple_gap(&self, track: usize, at: i64, len: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let t = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        if !cut_clean(t, at) {
            return Err(EditError::OffGrid);
        }
        split_at(t, at);
        for c in t.clips.iter_mut().filter(|c| c.at >= at) {
            c.at += len;
        }
        tl.retarget_transitions(self)?;
        tl.validate()?;
        Ok(tl)
    }
}

#[cfg(test)]
mod striafreezelen_tests {
    extern crate std;
    use super::*;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl
    }

    #[test]
    fn striafreezelen_exact_or_refused() {
        let tl = fixture();
        assert_eq!(tl.freeze(7, 257), Err(EditError::Hold), "257 would lay 256");
        assert_eq!(tl.freeze(7, 500), Err(EditError::Hold), "500 would lay 497");
        assert_eq!(tl.freeze_all(7, 257), Err(EditError::Hold));
        let (big, _) = tl.freeze(7, 512).unwrap();
        assert_eq!((big.tracks[0].clips[1].rate_q16, big.tracks[0].clips[1].len()), (128, 512), "past 256, an exact count is laid");
        let (two, _) = tl.freeze(7, 50).unwrap();
        assert_eq!(two.tracks[0].clips[1].len(), 50, "SR880's 2 s hold unchanged");
        std::println!("striafreezelen: 257 / 500 refused Hold; 512 laid at rate 128; 50 as before");
    }

    #[test]
    fn striafreezelen_all_ripples_every_track() {
        let mut tl = fixture();
        let b = SourceId(1);
        tl.add_track(Kind::Video);
        tl.tracks[2].clips = alloc::vec![Clip::new(b, 20, 30, 5)];
        let (fr, track) = tl.freeze_all(7, 50).unwrap();
        assert_eq!(track, 2, "the hold sits on the topmost video track, as in the preview");
        let v2 = &fr.tracks[2].clips;
        assert_eq!((v2[1].src_in, v2[1].src_out, v2[1].at, v2[1].len()), (22, 23, 7, 50));
        assert_eq!((v2[2].src_in, v2[2].at), (22, 57));
        let v1: Vec<(i64, i64, i64)> = fr.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
        assert_eq!(v1, alloc::vec![(0, 7, 0), (7, 20, 57), (0, 10, 80)], "V1 split at 7 and rippled by 50");
        assert_eq!(fr.tracks[1].clips, fr.tracks[0].clips, "A1 takes the same gap: picture and sound stay in sync");
        assert_eq!(fr.end(), tl.end() + 50);
        let (one, _) = tl.freeze(7, 50).unwrap();
        assert_eq!(&one.tracks[..2], &tl.tracks[..2], "plain freeze ripples the hold's track only");
        std::println!("striafreezelen: freeze-all at 7 -> hold on V2, V1 and A1 split at 7 and moved by 50");
    }

    #[test]
    fn striafreezelen_all_or_nothing() {
        let mut slow = fixture();
        slow.tracks[1].clips[0] = Clip::new(SourceId(0), 0, 10, 0).at_rate(0x8000);
        assert_eq!(slow.freeze_all(3, 50), Err(EditError::OffGrid), "A1's 0.5x clip is off its grid at 3"); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        assert!(slow.freeze(3, 50).is_ok(), "the hold's own track alone is fine");
        let mut xf = Timeline::new(25);
        let a = xf.add_source("A", 50);
        let b = xf.add_source("B", 50);
        xf.add_track(Kind::Video);
        xf.add_track(Kind::Audio);
        xf.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        xf.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 20)];
        let xf = xf.add_audio_xfade(1, 20, 4, Curve::Linear).unwrap();
        assert_eq!(xf.freeze_all(20, 50), Err(EditError::Transition), "a gap on the crossfaded cut is refused, never dropped");
        assert!(xf.freeze(20, 50).is_ok());
        assert_eq!(xf.freeze_all(10, 50).map(|(t, _)| t.audio_xfades[0].at), Ok(70), "a crossfade past the playhead moves");
    }

    #[test]
    fn striafreezelen_words() {
        use crate::editor::freeze_words;
        assert_eq!(freeze_words("freeze", Some(25)), Some(Ok((50, false))));
        assert_eq!(freeze_words("freeze-all", Some(25)), Some(Ok((50, true))));
        assert_eq!(freeze_words("freeze 1.5", Some(25)), Some(Ok((38, false))), "37.5 ticks rounds half up");
        assert_eq!(freeze_words("freeze 0.5", Some(25)), Some(Ok((13, false))));
        assert_eq!(freeze_words("freeze-all 00:00:01:05", Some(25)), Some(Ok((30, true))));
        assert_eq!(freeze_words("freeze 00:00:01:30", Some(25)), Some(Err(EditError::Hold)), "frames past the rate");
        assert_eq!(freeze_words("freeze x", Some(25)), Some(Err(EditError::Hold)));
        assert_eq!(freeze_words("freeze 1 2", Some(25)), Some(Err(EditError::Hold)));
        assert_eq!(freeze_words("freeze", None), Some(Err(EditError::FreezeBase))); // STRIAFREEZETBTEXT (SR9864): was Rate
        assert_eq!(freeze_words("freezer", Some(25)), None);
        assert_eq!(freeze_words("split", Some(25)), None);
    }

    #[test]
    fn striafreezelen_one_undo_step() {
        let tl = fixture();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(7);
        assert_eq!(st.verb("freeze-all 1"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selection, st.timeline.end()), (1, Some((0, 1)), tl.end() + 25));
        assert_eq!(st.timeline.tracks[1].clips[1].at, 32, "A1 rippled in the same commit");
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores every track");
        assert_eq!(st.verb("freeze 20"), Some(Err(EditError::Hold)), "500 ticks is not an exact hold");
        assert_eq!(st.verb("freeze 0"), Some(Err(EditError::Empty)));
        assert_eq!(st.undo_depth(), 0, "a refusal pushes no undo step");
    }
}

// ---- STRIAGAPSALLTRACKS (LEDGER SR929): close-gaps on every track, all-or-nothing (named tail block) ----
// `close_gaps_all` chains SR857's ONE `close_gaps` (with SR909's black rule) over every track in a value built aside: the
// first track that refuses refuses the whole word, named by its index. A derived audio crossfade pairs by tick and source
// with a video transition on ANOTHER track, so tracks closed independently can lose a pairing that `validate` does not
// see (a wrong sound): an audio track ending with fewer derived crossfades than it had is refused by name (`Transition`).
// Each step validates its half-closed value (a coincidental mid-chain pairing can refuse: owed NLE-GAPS-ALL-ORDER).
impl Timeline {
    /// STRIAGAPSALLTRACKS: close every gap on every track (each the leading one included). Refused: `(track, why)` for the
    /// first track `close_gaps` refuses, or an audio track that would lose a crossfade paired with a video transition.
    pub fn close_gaps_all(&self) -> Result<Timeline, (usize, EditError)> {
        self.close_gaps_all_on(false) // STRIAGAPSKEEPALL (SR9829): SR929's body (with SR9028's fast path) moved verbatim to `close_gaps_all_on` (file tail)
    }

    /// STRIAGAPSALLTRACKS: how many gaps [`Timeline::close_gaps_all`] would close (every track's [`Timeline::gap_count`]).
    pub fn gap_count_all(&self) -> usize {
        (0..self.tracks.len()).map(|t| self.gap_count(t)).sum()
    }

    /// The derived (video-paired) audio crossfades on `track`'s cuts ([`Timeline::audio_crossfade`]); 0 on a video track.
    fn paired_xfades(&self, track: usize) -> usize {
        let n = self.tracks.get(track).map_or(0, |t| t.clips.len());
        (0..n).filter(|&ci| self.audio_crossfade(track, ci).is_some()).count()
    }
}

// ---- STRIAFREEZEMARKS (LEDGER SR931): the export marks ride freeze_all's ripple (named tail block) ----
// `freeze_all` moves EVERY track by the hold's length at the playhead, so each set export mark at or after the playhead
// (`m >= t`, `place` Insert's own `c.at >= at`) moves by the same length in the same value: the marked range keeps its
// meaning. A mark before the playhead stays. Plain `freeze` (one track moved) leaves the marks. `set_marks` stays the one
// gate (the shift keeps in < out and every mark >= 0). `title`'s Insert leaves the marks (NLE-INSERT-MARKS owed).
impl Timeline {
    /// STRIAFREEZEMARKS: the timeline with each set mark `m >= at` moved to `m + by` (marks before `at` stay), through
    /// [`Timeline::set_marks`].
    fn ripple_marks(&self, at: i64, by: i64) -> Result<Timeline, EditError> {
        let mv = |m: Option<i64>| m.map(|x| if by < 0 { left_tick(x, at, by) } else if x >= at { x + by } else { x }); // STRIARIPPLEALLMARKS (SR9838): a left shift maps through the markers' `left_tick` (file tail)
        self.set_marks(collapse_out((mv(self.marks.0), mv(self.marks.1)))) // STRIARIPPLEALLMARKS (SR9838): a range collapsed by a left shift keeps its in mark and clears its out mark (file tail)
    }
}

#[cfg(test)]
mod striafreezemarks_tests {
    extern crate std;
    use super::*;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30 (end 40), marks `m`.
    fn fixture(m: (Option<i64>, Option<i64>)) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl.set_marks(m).unwrap()
    }

    #[test]
    fn striafreezemarks_all_moves_marks_at_or_after() {
        let cases = [
            ((Some(2), Some(35)), (Some(2), Some(85)), "in before stays, out after moves"),
            ((Some(10), Some(35)), (Some(60), Some(85)), "both after move"),
            ((Some(7), Some(35)), (Some(57), Some(85)), "a mark exactly at the playhead moves"),
            ((Some(2), Some(7)), (Some(2), Some(57)), "an out mark at the playhead moves past the hold"),
            ((None, Some(12)), (None, Some(62)), "one mark set"),
            ((Some(3), None), (Some(3), None), "one mark before the playhead"),
            ((None, None), (None, None), "no marks"),
        ];
        for (m, want, why) in cases {
            let (fr, _) = fixture(m).freeze_all(7, 50).unwrap();
            assert_eq!(fr.marks, want, "{why}");
        }
        std::println!("striafreezemarks: freeze-all at 7 by 50 moves every mark >= 7 by 50");
    }

    #[test]
    fn striafreezemarks_plain_freeze_leaves_marks() {
        let tl = fixture((Some(10), Some(35)));
        let (fr, _) = tl.freeze(7, 50).unwrap();
        assert_eq!(fr.marks, (Some(10), Some(35)), "one track moved: the marks stay");
        assert_eq!(fr.end(), tl.end() + 50);
    }

    #[test]
    fn striafreezemarks_one_undo_step() {
        let tl = fixture((Some(2), Some(35)));
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(7);
        assert_eq!(st.verb("freeze-all 1"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.timeline.marks), (1, (Some(2), Some(60))), "the marks move in the hold's commit");
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores the marks with every track");
        assert_eq!(st.verb("freeze 1"), Some(Ok(())));
        assert_eq!(st.timeline.marks, (Some(2), Some(35)), "plain freeze leaves the marks");
    }
}

// ---- STRIAXFORMPRESETS (LEDGER SR938): the placement's corner presets and its centre-kept scale step (named tail block) ----
// `pip tl|tr|bl|br` put the quarter-size picture ([`Xform::PIP`]'s scale, 1/40 of the frame in from the edges) in that
// corner (`br` is [`Xform::PIP`] itself); `scale-` / `scale+` step the scale by [`Xform::SCALE_STEP`] about the rect's
// centre. Pure geometry: the words are editor.rs's (one `commit` through `EditorState::set_xform`).
impl Xform {
    /// The `scale-` / `scale+` step, 1/1000 of the frame (even, so the centre moves by none).
    pub const SCALE_STEP: u16 = 50;
    /// The quarter-size picture in corner `c` (`tl`, `tr`, `bl`, `br`); `None` for any other word.
    pub fn corner(c: &str) -> Option<Xform> {
        let (x, y) = match c {
            "tl" => (25, 25),
            "tr" => (725, 25),
            "bl" => (25, 725),
            "br" => (725, 725),
            _ => return None,
        };
        Some(Xform { x, y, s: Xform::PIP.s })
    }
    /// The same rect with its scale moved by `d` (1/1000) about its centre (`x`, `y` move by `-d / 2`); `None` when the
    /// rect would leave the frame (or vanish).
    pub fn stepped(self, d: i32) -> Option<Xform> {
        let (s, x, y) = (self.s as i32 + d, self.x as i32 - d / 2, self.y as i32 - d / 2);
        if s < 1 || x < 0 || y < 0 || s > 1000 || x > 1000 || y > 1000 {
            return None;
        }
        let xf = Xform { x: x as u16, y: y as u16, s: s as u16 };
        xf.ok().then_some(xf)
    }
}
// ---- STRIAMULTISELECTMORE (LEDGER SR950): a set moved to another track (named tail block) ----
// `move_many`'s all-leave / all-land with every clip landing `dtrack` tracks away: `move_clip`'s rules per clip (a track
// that does not exist is `NoTrack`, one of the other kind is `Kind`), then `move_clip`'s road (`retarget_transitions`,
// `validate`): a transitioned cut whose clips ALL move is carried to their new track (STRIAMULTISELECTNEXT `carry_cuts`), one with a side left behind is refused `Transition` by name.

impl Timeline {
    /// Move every clip in `picks` by `delta` ticks AND by `dtrack` tracks as ONE transaction (refused whole). `dtrack == 0`
    /// is [`Timeline::move_many`].
    pub fn move_many_track(&self, picks: &[(usize, usize)], dtrack: isize, delta: i64) -> Result<Timeline, EditError> {
        if dtrack == 0 {
            return self.move_many(picks, delta);
        }
        let order = picks_desc(self, picks)?;
        let mut tl = self.clone();
        let mut moved: Vec<(usize, Clip)> = Vec::new();
        for (t, i) in order {
            let to = t.checked_add_signed(dtrack).filter(|&u| u < tl.tracks.len()).ok_or(EditError::NoTrack)?;
            if tl.tracks[to].kind != tl.tracks[t].kind {
                return Err(EditError::Kind);
            }
            let mut c = tl.tracks[t].clips.remove(i);
            c.at = c.at.saturating_add(delta);
            moved.push((to, c));
        }
        for (u, c) in moved {
            tl.tracks[u].clips.push(c);
        }
        for t in &mut tl.tracks {
            sort(t);
        }
        tl.landing_clear()?; // STRIAMULTISELECTTRACKMOVEXFADEDEST (SR9996): an overlapping landing is Overlap before the matcher (file tail)
        tl.retarget_transitions(&self.carry_cuts(picks, dtrack, delta))?; // STRIAMULTISELECTNEXT (SR998): a fully picked cut is carried (file tail); SR9996: at its landed ticks
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIACLIPSPEEDMORE (LEDGER SR951): a rated clip edits like a 1x clip — slide follows through src_at, the rippling speed change (named tail block) ----
// `slide` makes its butted neighbours follow through ONE `follow_src`: at 1x the old `saturating_add` (so every 1x slide is
// unchanged), at a rate the source point THE `Clip::src_at` of the PRE-move clip gives at the moved edge; the parent's
// `slide_follows_rated` now refuses (`OffGrid` since SR9848) only a rated neighbour that cannot land exactly there (a 0.5x hold's half
// frame). `ripple_set_rate` is the existing ripple body (`ripple_trim`) on the re-rated clip: later clips, transitions and
// explicit audio crossfades of its track at or past its old end shift by the length change (NLE-SPEED-RIPPLE), where
// `set_rate` refuses `Overlap`. The drag's timeline delta is converted in `EditorState::trim_by_ticks` (editor.rs tail).

/// STRIACLIPSPEEDMORE: the source edge `old` of `c` (the PRE-move clip) when its timeline edge at `edge` moves by `delta`:
/// 1x `old + delta` (saturating, the old slide), any other rate `c.src_at(edge + delta)`.
fn follow_src(c: Clip, edge: i64, old: i64, delta: i64) -> i64 {
    if c.rate_q16 == 0x1_0000 { old.saturating_add(delta) } else { c.src_at(edge.saturating_add(delta)) }
}

impl Timeline {
    /// STRIACLIPSPEEDMORE: set clip `idx`'s speed to `rate_q16` (Q16.16) keeping its `at`; every other clip, transition and
    /// explicit audio crossfade of `track` at or past its old end shifts by the length change (`ripple_trim`, the one ripple
    /// body). Refused by name: `NoTrack` / `NoClip`; rate 0 `Rate` (`validate`).
    pub fn ripple_set_rate(&self, track: usize, idx: usize, rate_q16: u32) -> Result<Timeline, EditError> {
        let c = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        self.ripple_trim(track, idx, c.at_rate(rate_q16))
    }
}

#[cfg(test)]
mod striaclipspeedmore_tests {
    extern crate std;
    use super::*;
    use crate::editor::{Edge, EditorState};
    use crate::view::{Drag, DragKind, Layout};

    /// V1 on source A (50): `clips` laid as given.
    fn tl(clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = clips;
        tl
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    #[test]
    fn striaclipspeedmore_slide_rated_neighbours_follow_through_src_at() {
        // P 2x 0..10 @0 (end 5) | M 1x 20..30 @5 (end 15) | N 2x 30..40 @15 (end 20).
        let base = tl(alloc::vec![a(0, 10, 0).at_rate(0x2_0000), a(20, 30, 5), a(30, 40, 15).at_rate(0x2_0000)]);
        let r = base.slide(0, 1, 1).unwrap();
        assert_eq!(r.tracks[0].clips, alloc::vec![a(0, 12, 0).at_rate(0x2_0000), a(20, 30, 6), a(32, 40, 16).at_rate(0x2_0000)]);
        let l = base.slide(0, 1, -1).unwrap();
        assert_eq!(l.tracks[0].clips, alloc::vec![a(0, 8, 0).at_rate(0x2_0000), a(20, 30, 4), a(28, 40, 14).at_rate(0x2_0000)]);
        let (p, n) = (base.tracks[0].clips[0], base.tracks[0].clips[2]);
        for t in 0..4 {
            assert_eq!(r.tracks[0].clips[0].src_at(t), p.src_at(t), "P tick {t}");
        }
        for t in 16..20 {
            assert_eq!(r.tracks[0].clips[2].src_at(t), n.src_at(t), "N tick {t}");
        }
        let slow = tl(alloc::vec![a(0, 10, 0).at_rate(0x8000), a(20, 30, 20)]);
        assert_eq!(slow.slide(0, 1, 1), Err(EditError::OffGrid), "a 0.5x neighbour cannot end on a held half frame"); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        assert_eq!(slow.slide(0, 1, 2).map(|s| s.tracks[0].clips.clone()), Ok(alloc::vec![a(0, 11, 0).at_rate(0x8000), a(20, 30, 22)]));
        let one = tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]);
        assert_eq!(one.slide(0, 1, -1).map(|s| s.tracks[0].clips.clone()), Ok(alloc::vec![a(0, 9, 0), a(20, 30, 9)]), "1x unchanged");
        std::println!("striaclipspeedmore: slide +1 over 2x neighbours lands at 6 / 16; a 0.5x neighbour +1 -> {}", EditError::OffGrid);
    }

    #[test]
    fn striaclipspeedmore_ripple_set_rate_shifts_the_rest_of_the_track() {
        let base = tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        assert!(base.set_rate(0, 0, 0x8000).is_err(), "set_rate does not ripple: refused");
        let r = base.ripple_set_rate(0, 0, 0x8000).unwrap();
        assert_eq!(r.tracks[0].clips, alloc::vec![a(0, 10, 0).at_rate(0x8000), a(20, 30, 20)]);
        assert_eq!(r.tracks[0].transitions[0].at, 20, "the cut's transition moves with it");
        let f = base.ripple_set_rate(0, 0, 0x2_0000).unwrap();
        assert_eq!((f.tracks[0].clips[1].at, f.tracks[0].transitions[0].at), (5, 5));
        assert_eq!(base.ripple_set_rate(0, 0, 0), Err(EditError::Rate));
        assert_eq!(base.ripple_set_rate(5, 0, 0x2_0000), Err(EditError::NoTrack));
        assert_eq!(base.ripple_set_rate(0, 9, 0x2_0000), Err(EditError::NoClip));
        std::println!("striaclipspeedmore: ripple 0.5x moves the next clip and its dissolve 10 -> 20; plain set_rate refuses");
    }

    #[test]
    fn striaclipspeedmore_drag_trim_lands_under_the_pointer_and_rspeed_is_one_step() {
        let two = tl(alloc::vec![a(0, 10, 0).at_rate(0x2_0000), a(20, 30, 10)]);
        let mut st = EditorState::new(two.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.trim_by_ticks(Edge::Out, -2), Ok(()));
        let c = st.selected().unwrap();
        assert_eq!((c.src_out, c.end()), (6, 3), "the out edge lands 2 ticks earlier at 2x");
        let mut s1 = EditorState::new(tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]));
        let mut s2 = s1.clone();
        s1.select(0, 0).unwrap();
        s2.select(0, 0).unwrap();
        assert_eq!((s1.trim_by_ticks(Edge::In, 3), s2.trim(Edge::In, 3)), (Ok(()), Ok(())));
        assert_eq!(s1.timeline, s2.timeline, "1x: ticks are source ticks");
        let mut st = EditorState::new(two.clone());
        st.select(0, 0).unwrap();
        let d = Drag {
            kind: DragKind::TrimOut,
            track: 0,
            idx: 0,
            origin_tick: 5,
            layout: Layout::of(320, 56, &st),
            delta: -2,
            to_track: 0,
            origin: (0.0, 0.0),
            at: (0.0, 0.0),
            snap: false,
            additive: false,
            guide: None,
            toggle: false,
            ripple: false,
            ripple_all: false,
            roll: false,
            pct_guide: None, // fold: fields siblings added
        };
        assert_eq!(d.finish(&mut st), Ok(()));
        assert_eq!(st.selected().unwrap().end(), 3, "the drag's edge is where the pointer left it");
        let mut st = EditorState::new(tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]));
        st.select(0, 0).unwrap();
        let want = st.timeline.ripple_set_rate(0, 0, 0x8000).unwrap();
        assert_eq!(st.verb("rspeed 0.5"), Some(Ok(())));
        assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
        assert_eq!(st.verb("rspeed 0"), Some(Err(EditError::Rate)));
        assert_eq!(st.undo_depth(), 1, "a refusal pushes nothing");
        assert_eq!(st.verb("rspeed x"), None);
        std::println!("striaclipspeedmore: 2x drag -2 ticks ends at 3; rspeed 0.5 one undo step; rspeed 0 -> {}", EditError::Rate);
    }
}
// ---- STRIARIPPLEMORE (LEDGER SR953): the ripple across every track (named tail block) ----
// SR692's `ripple_trim` ripples ONE track, so a derived audio crossfade (the audio cut and the video transition at one
// tick, `crossfade_of`) un-pairs. The all-tracks ripple runs that one `ripple_trim` on the primary's track and on every
// other track's TWIN (the clip with the primary's exact span `at..end`: the linked A/V case; no source match, a linked
// audio clip may carry its own SourceId), which takes the same edge change, and splices each result's track and its
// explicit audio crossfades into one timeline. A track with no twin shifts every clip, transition and explicit audio
// crossfade at or past the old end by the length change (`ripple_shift_from`); a clip straddling the old end cannot stay
// in sync and is refused `Overlap`. ONE final `validate` judges the whole (a non-twin cut at the old end shortened is
// `Overlap`). `ripple_shift_from` and SR857's `shift_from` become one at the fold.
impl Timeline {
    /// STRIARIPPLEMORE: [`Timeline::ripple_trim_in`] across every track: clip `idx`'s in point to source tick `src_in`
    /// keeping its start; every other track's twin trims the same, every other track's later material follows.
    pub fn ripple_all_in(&self, track: usize, idx: usize, src_in: i64) -> Result<Timeline, EditError> {
        let c = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        self.ripple_all(track, idx, Clip { src_in, ..c })
    }

    /// STRIARIPPLEMORE: [`Timeline::ripple_trim_out`] across every track: clip `idx`'s out point to source tick
    /// `src_out`; every other track's twin trims the same, every other track's later material follows.
    pub fn ripple_all_out(&self, track: usize, idx: usize, src_out: i64) -> Result<Timeline, EditError> {
        let c = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        self.ripple_all(track, idx, Clip { src_out, ..c })
    }

    /// The one body of the two all-tracks ripples: clip `idx` of `track` becomes `now` (same `at`).
    fn ripple_all(&self, track: usize, idx: usize, now: Clip) -> Result<Timeline, EditError> {
        let was = *self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
        let (edge, d) = (was.end(), now.len() - was.len());
        let (din, dout) = (now.src_in - was.src_in, now.src_out - was.src_out);
        let mut tl = self.clone();
        for k in 0..self.tracks.len() {
            let twin = if k == track {
                Some((idx, now))
            } else {
                let clips = &self.tracks[k].clips;
                clips.iter().position(|c| c.at == was.at && c.end() == edge).map(|i| {
                    let c = clips[i];
                    (i, Clip { src_in: c.src_in + din, src_out: c.src_out + dout, ..c })
                })
            };
            match twin {
                Some((i, c)) => {
                    let r = self.ripple_trim(k, i, c)?;
                    tl.tracks[k] = r.tracks[k].clone();
                    tl.audio_xfades.retain(|x| x.track != k);
                    tl.audio_xfades.extend(r.audio_xfades.iter().filter(|x| x.track == k).copied());
                }
                None => tl.ripple_shift_from(k, edge, d)?,
            }
        }
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        tl = tl.ripple_markers(edge, d).ripple_marks(edge, d)?; // STRIARIPPLEALLMARKERS (SR9823): the markers ride the signed shift; two on one tick refused by the validate below (file tail); STRIARIPPLEALLMARKS (SR9838): the export marks ride the same map (file tail)
        tl.validate()?;
        Ok(tl)
    }

    /// STRIARIPPLEMORE: every clip, transition and explicit audio crossfade of track `k` at or past tick `edge` moves by
    /// `d` ticks; a clip straddling `edge` (`at < edge < end`) is refused `Overlap`. No validate (the caller's one gate).
    fn ripple_shift_from(&mut self, k: usize, edge: i64, d: i64) -> Result<(), EditError> {
        let tr = self.tracks.get_mut(k).ok_or(EditError::NoTrack)?;
        if tr.clips.iter().any(|c| c.at < edge && edge < c.end()) {
            return Err(EditError::Overlap);
        }
        for c in tr.clips.iter_mut().filter(|c| c.at >= edge) {
            c.at += d;
        }
        for x in tr.transitions.iter_mut().filter(|x| x.at >= edge) {
            x.at += d;
        }
        for x in self.audio_xfades.iter_mut().filter(|x| x.track == k && x.at >= edge) {
            x.at += d;
        }
        Ok(())
    }
}
// ---- STRIAFREEZEMORE (LEDGER SR970): retype a title source (named tail block) ----
// A title's text lives on its ONE `Source` (`Source::title`, STRIATITLECLIP SR828); the render keys its still by text, so a
// new text needs no cache work. `EditorState::retitle` commits this op's value as one undo step.
impl Timeline {
    /// STRIAFREEZEMORE: the timeline with title source `src`'s text set to `text`. Refused by name: no such source, or a
    /// media reel (`title == None`), `EditError::NoSource`.
    pub fn set_title(&self, src: SourceId, text: &str) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let s = tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?;
        let t = s.title.as_mut().ok_or(EditError::NoSource)?;
        *t = String::from(text);
        Ok(tl)
    }
}

#[cfg(test)]
mod striafreezemore_tests {
    use super::*;

    /// A titled source retypes and nothing else changes; a media reel and a missing source are `NoSource`.
    #[test]
    fn striafreezemore_set_title_retypes_only_a_title() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_source("T1", 125);
        tl.sources[1].title = Some(String::from("Hello"));
        let out = tl.set_title(t, "Bye").unwrap();
        assert_eq!(out.source(t).and_then(|s| s.title.as_deref()), Some("Bye"));
        let mut back = out.clone();
        back.sources[1].title = Some(String::from("Hello"));
        assert_eq!(back, tl, "only the text moved");
        assert_eq!(tl.set_title(a, "X"), Err(EditError::NoSource), "a media reel");
        assert_eq!(tl.set_title(SourceId(99), "X"), Err(EditError::NoSource), "no such source");
    }
}
// ---- STRIAGAPSMORE (LEDGER SR969): close-gaps sync, the spans empty on every track (named tail block) ----
// A sync gap is a span no clip of ANY track covers (the leading one, tick 0 to the first clip anywhere, included).
// `close_gaps_sync` closes only those, shifting EVERY track by the same delta at the same edge through SR857's one
// `shift_from`, so a derived audio crossfade (paired by tick with a video transition on another track) keeps its pairing
// and A / V stay locked. A track whose own gap closes fully there (a clip ends at the span's start and one starts at its
// end) loses that gap's black fades through SR909's one `drop_gap_blacks`; a track whose own gap stays open keeps them.
// One `validate` at the end (no half-closed value is checked).
impl Timeline {
    /// STRIAGAPSMORE: the spans `(start, end)` no clip of any track covers, in order, the leading one included.
    pub fn sync_gaps(&self) -> Vec<(i64, i64)> {
        let mut spans: Vec<(i64, i64)> = self.tracks.iter().flat_map(|t| t.clips.iter().map(|c| (c.at, c.end()))).collect();
        spans.sort_unstable();
        let mut end = 0;
        let mut gaps = Vec::new();
        for (at, e) in spans {
            if at > end {
                gaps.push((end, at));
            }
            end = end.max(e);
        }
        gaps
    }

    /// STRIAGAPSMORE: close every span empty on every track ([`Timeline::sync_gaps`]): every track moves alike. No such
    /// span: an equal value.
    pub fn close_gaps_sync(&self) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.sync_close_on(false); // STRIAGAPSKEEPALL (SR9829): SR969's loop moved verbatim to `sync_close_on` (file tail)
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIAXFORMMORE (LEDGER SR975): the placement's clamp, clamped step and nudge (named tail block) ----
// ONE clamp pulls a rect into the frame ([`Xform::clamped`]); a `scale-` / `scale+` step that SR938's [`Xform::stepped`]
// refuses at an edge is clamped instead ([`Xform::fit_step`], the centre kept as far as the frame lets), and `pip left` /
// `right` / `up` / `down` move the rect by [`Xform::NUDGE_STEP`] ([`Xform::nudged`]). Both return `None` only when nothing
// moves (the rect already at that limit), which editor.rs refuses as `EditError::Xform`. Pure geometry: the words are
// editor.rs's (one `commit` through `EditorState::set_xform`).
impl Xform {
    /// The `pip left` / `right` / `up` / `down` step, 1/1000 of the frame (the corner presets' inset, 1/40).
    pub const NUDGE_STEP: u16 = 25;
    /// The rect of scale `s` at top-left (`x`, `y`) pulled inside the frame: `s` into 1..=1000, then `x`, `y` into
    /// 0..=1000 - `s`.
    pub fn clamped(s: i32, x: i32, y: i32) -> Xform {
        let s = s.clamp(1, 1000);
        let m = 1000 - s;
        Xform { x: x.clamp(0, m) as u16, y: y.clamp(0, m) as u16, s: s as u16 }
    }
    /// The scale moved by `d` about the centre: [`Xform::stepped`] when it fits, else the clamped rect (the centre kept
    /// as far as the frame lets); `None` when the result is this rect (nothing moves).
    pub fn fit_step(self, d: i32) -> Option<Xform> {
        if let Some(xf) = self.stepped(d) {
            return Some(xf);
        }
        let (s, x, y) = (self.s as i32, self.x as i32, self.y as i32);
        let t = (s + d).clamp(1, 1000);
        let xf = Xform::clamped(t, (2 * x + s - t) / 2, (2 * y + s - t) / 2);
        (xf != self).then_some(xf)
    }
    /// The rect moved by (`dx`, `dy`) (1/1000), stopped at the frame's edges; `None` when it does not move.
    pub fn nudged(self, dx: i32, dy: i32) -> Option<Xform> {
        let xf = Xform::clamped(self.s as i32, self.x as i32 + dx, self.y as i32 + dy);
        (xf != self).then_some(xf)
    }
}
// ---- STRIATRACKGAINKEYSNEXT (LEDGER SR983): the track's channel word both ways, ONE name rule (named tail block) ----
// A track as a person names it is its kind's letter and its 1-based number within the kind (`V1`, `A2`):
// [`Timeline::track_name`] is THE spelling (the face's message lines read it). [`Timeline::track_named`] is its inverse
// over the EDL's channel parser (`V` / `V1`..`V9`, `A` / `A1`..`A9`, uppercase only): the nth track of that kind.
impl Timeline {
    /// The index of the track a channel word names; `None` for a word that is not a channel or names no track.
    pub fn track_named(&self, word: &str) -> Option<usize> {
        let (kind, num) = edl::channel(word)?;
        (0..self.tracks.len()).filter(|&t| self.tracks[t].kind == kind).nth(num - 1)
    }
}

#[cfg(test)]
mod striatrackgainkeysnext_tests {
    use super::*;

    /// M3: interleaved tracks name and parse back; `V` is `V1`; a bad word or a missing track is `None`.
    #[test]
    fn striatrackgainkeysnext_track_name_round_trip() {
        let mut tl = Timeline::new(25);
        for k in [Kind::Video, Kind::Audio, Kind::Video, Kind::Audio] {
            tl.add_track(k);
        }
        let names: Vec<String> = (0..4).map(|t| tl.track_name(t).unwrap()).collect();
        assert_eq!(names, ["V1", "A1", "V2", "A2"]);
        for t in 0..4 {
            assert_eq!(tl.track_named(&names[t]), Some(t));
        }
        assert_eq!((tl.track_named("V"), tl.track_named("A")), (Some(0), Some(1)));
        for bad in ["V3", "A9", "a2", "X1", "", "V10", "A 2"] {
            assert_eq!(tl.track_named(bad), None, "{bad}");
        }
        assert_eq!(tl.track_name(4), None);
    }
}
// ---- STRIAINSERTMARKSKEYSNEXT (LEDGER SR985): the all-tracks insert's room on the other tracks (named tail block) ----
// `Mode::InsertAll` rides THE one `Timeline::place`: its Insert arm makes room on the target track, then `ripple_others`
// makes the same room on every other track (the clip spanning `at` split there, every clip from `at` on later by `len`),
// before place's ONE `retarget_transitions` against the original and ONE `validate`. A transition or audio crossfade whose
// cut the ripple opens is refused there by name (`EditError::Transition`), never dropped. The export marks are not moved.
// Owed: NLE-INSERT-ROOM-ONE (the Insert arm's body onto this per-track room), NLE-INSERT-SYNC-MARKS.

impl Timeline {
    /// Split at `at` and move every clip from `at` on later by `len`, on every track but `track`.
    fn ripple_others(&mut self, track: usize, at: i64, len: i64) -> Result<(), EditError> { // STRIAINSERTALLRATEDROOM (SR9841): refused off a rated clip's frame grid (file tail)
        for (k, t) in self.tracks.iter_mut().enumerate() {
            if k == track {
                continue;
            }
            if !cut_clean(t, at) { return Err(EditError::OffGrid); } // STRIAINSERTALLRATEDROOM (SR9841): the Insert arm's own check, THE one cut_clean; `OffGrid` since SR9848's fold note
            split_at(t, at);
            for c in t.clips.iter_mut().filter(|c| c.at >= at) {
                c.at += len;
            }
        } Ok(()) // STRIAINSERTALLRATEDROOM (SR9841)
    }
}

// ---- STRIAMULTISELECTNEXT (LEDGER SR998): a set's transitioned cuts carried across tracks (named tail block) ----
// `move_many_track` hands the ONE matcher (`retarget_transitions`) this `before` instead of `self`: the picked clips laid on
// the track `dtrack` away at their NEW ticks (SR9996), and every transition / explicit audio crossfade whose cut's clips (those
// starting or ending at it) are ALL picked moved to that track with them. The matcher then finds the cut where the clips
// went; a cut with an unpicked side stays behind and is refused `Transition`, as before. `validate` stays the one gate.
impl Timeline {
    /// The reference state a cross-track set move retargets against (see the block comment). Picks are already checked by
    /// the caller; a pick whose track has no destination is left where it is.
    fn carry_cuts(&self, picks: &[(usize, usize)], dtrack: isize, delta: i64) -> Timeline {
        let to = |t: usize| t.checked_add_signed(dtrack).filter(|&u| u < self.tracks.len());
        let whole = |t: usize, at: i64| {
            let mut touch = self.tracks[t].clips.iter().enumerate().filter(|(_, c)| c.at == at || c.end() == at).map(|(i, _)| i).peekable();
            touch.peek().is_some() && touch.all(|i| picks.contains(&(t, i)))
        };
        let mut pre = self.clone();
        let mut order: Vec<(usize, usize)> = picks.to_vec();
        order.sort_unstable_by(|a, b| b.cmp(a));
        order.dedup();
        for (t, i) in order {
            let Some(u) = to(t) else { continue };
            if i < pre.tracks[t].clips.len() {
                let mut c = pre.tracks[t].clips.remove(i);
                c.at = c.at.saturating_add(delta);
                pre.tracks[u].clips.push(c);
            }
        }
        let mut carried: Vec<(usize, Transition)> = Vec::new();
        for (t, tr) in self.tracks.iter().enumerate() {
            let Some(u) = to(t) else { continue };
            pre.tracks[t].transitions = tr.transitions.iter().filter(|x| !whole(t, x.at)).copied().collect();
            carried.extend(tr.transitions.iter().filter(|x| whole(t, x.at)).map(|x| (u, Transition { at: x.at.saturating_add(delta), ..*x })));
        }
        for (u, x) in carried {
            pre.tracks[u].transitions.push(x);
        }
        for tr in &mut pre.tracks {
            sort(tr);
            tr.transitions.sort_by_key(|x| x.at);
        }
        for x in &mut pre.audio_xfades {
            let (t, at) = (x.track, x.at);
            if let Some(u) = to(t).filter(|_| t < self.tracks.len() && whole(t, at)) {
                x.track = u;
                x.at = x.at.saturating_add(delta);
            }
        }
        pre.audio_xfades.sort_by_key(|x| (x.track, x.at));
        pre
    }
}
// ---- STRIAMARKERJUMPKEYSNEXT (LEDGER SR984): a marker's colour and range length (named tail block) ----
// SR835's `Marker` carries a colour (`colour`, an index into [`MARKER_COLOURS`], 0 = the orange every marker had) and a
// range length (`len` ticks from `at`, 0 = a point marker). Both are set only through the pure ops below and the editor's
// ONE commit; the defaults paint (view.rs) and write (edl.rs) byte-identical to a marker without them. `validate` refuses a
// negative length (`Negative`) and a colour outside the table (`Marker`).

/// STRIAMARKERJUMPKEYSNEXT (SR984): the marker colours by name; a marker's `colour` indexes this table (view.rs
/// `MARKER_RGBA` holds the pixels, same order).
pub const MARKER_COLOURS: [&str; 8] = ["orange", "red", "yellow", "green", "cyan", "blue", "purple", "pink"];

/// STRIAMARKERJUMPKEYSNEXT (SR984): the index of the colour named `name` (trimmed, ASCII case ignored).
pub fn marker_colour(name: &str) -> Option<u8> {
    let name = name.trim();
    MARKER_COLOURS.iter().position(|c| c.eq_ignore_ascii_case(name)).map(|i| i as u8)
}

impl Timeline {
    /// The last marker at or before tick `t`.
    pub fn marker_before(&self, t: i64) -> Option<&Marker> {
        self.markers.iter().rev().find(|m| m.at <= t)
    }
    /// The timeline with the marker at tick `at` coloured `colour`; `None` when no marker stands there, the colour is
    /// outside [`MARKER_COLOURS`], or the marker already has it.
    pub fn colour_marker(&self, at: i64, colour: u8) -> Option<Timeline> {
        let i = self.markers.binary_search_by_key(&at, |m| m.at).ok()?;
        if usize::from(colour) >= MARKER_COLOURS.len() || self.markers[i].colour == colour {
            return None;
        }
        let mut tl = self.clone();
        tl.markers[i].colour = colour;
        Some(tl)
    }
    /// The timeline with the marker at tick `at` spanning `len` ticks (0: a point marker again); `None` when no marker
    /// stands there, `len < 0`, or the marker already spans `len`.
    pub fn range_marker(&self, at: i64, len: i64) -> Option<Timeline> {
        let i = self.markers.binary_search_by_key(&at, |m| m.at).ok()?;
        if len < 0 || self.markers[i].len == len {
            return None;
        }
        let mut tl = self.clone();
        tl.markers[i].len = len;
        Some(tl)
    }
}

#[cfg(test)]
mod striamarkerjumpkeysnext_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.mark(5, "A").unwrap().mark(12, "B").unwrap()
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: colour names resolve in table order; `colour_marker` sets only the marker at the tick
    /// and refuses no marker, a colour off the table and the same colour.
    #[test]
    fn striamarkerjumpkeysnext_colour_marker() {
        assert_eq!((marker_colour("orange"), marker_colour(" Red "), marker_colour("pink"), marker_colour("mauve")), (Some(0), Some(1), Some(7), None));
        let t = tl().colour_marker(12, 1).expect("B turns red");
        assert_eq!((t.markers[0].colour, t.markers[1].colour), (0, 1));
        assert_eq!(t.validate(), Ok(()));
        assert!(t.colour_marker(12, 1).is_none(), "already red");
        assert!(tl().colour_marker(6, 1).is_none(), "no marker at 6");
        assert!(tl().colour_marker(5, 8).is_none(), "off the table");
        let mut bad = tl();
        bad.markers[0].colour = 8;
        assert_eq!(bad.validate(), Err(EditError::Marker));
    }

    /// STRIAMARKERJUMPKEYSNEXT M3: `range_marker` sets the length, 0 clears it; no marker, a negative length and the same
    /// length are refused; `marker_before` is the last marker at or before a tick.
    #[test]
    fn striamarkerjumpkeysnext_range_marker() {
        let t = tl().range_marker(5, 4).expect("A spans 4");
        assert_eq!((t.markers[0].len, t.markers[1].len), (4, 0));
        assert_eq!(t.validate(), Ok(()));
        assert!(t.range_marker(5, 4).is_none(), "unchanged");
        assert_eq!(t.range_marker(5, 0).expect("cleared"), tl());
        assert!(tl().range_marker(6, 3).is_none(), "no marker at 6");
        assert!(tl().range_marker(5, -1).is_none(), "negative");
        assert_eq!(tl().marker_before(11).map(|m| m.at), Some(5));
        assert_eq!(tl().marker_before(12).map(|m| m.at), Some(12));
        assert!(tl().marker_before(4).is_none());
        let mut bad = tl();
        bad.markers[1].len = -1;
        assert_eq!(bad.validate(), Err(EditError::Negative));
    }
}

// ---- STRIAKXFORM (LEDGER SR9011): a schedule step's placement, the one rule both faces call (named tail block) ----
// A placed clip's step carries the track below as its outgoing `VideoMix` (STRIAOPACITY's two-layer schedule);
// [`Timeline::place_step`] is THE rule that turns that step's two frames into what it shows: the clip's placement, its
// crop and its source's size policy into [`xform_frame`]. Stria's render (nle.rs `xformed`) and the kernel Player's
// transition mix (vplay.rs `edl_mix`) both call it, so neither face holds a copy of the step -> clip lookup or the fit.
impl Timeline {
    /// The frame video step `s` shows when its clip is placed: the step's own frame `top` and the lower frame `under` (the
    /// step's outgoing: the track below, or black), both `w x h` RGBA, through [`xform_frame`] with the clip's
    /// [`Timeline::xform_at`], its [`Timeline::crop_at`] and its source's [`SizePolicy`] (Letterbox when the source is
    /// absent; Adopt places as Letterbox) at the mix weight `s.vmix.t`. `None` when the step has no track, no source, no
    /// mix, or its clip is not placed (the caller mixes as before).
    pub fn place_step(&self, s: &schedule::Step, under: &[[u8; 4]], top: &[[u8; 4]], w: usize, h: usize) -> Option<Vec<[u8; 4]>> {
        let (ti, src, m) = (s.track?, s.src?, s.vmix?);
        let xf = self.xform_at(ti, s.out_t);
        if xf == Xform::NONE {
            return None;
        }
        let fit = self.source(src).map_or(SizePolicy::Letterbox, |r| r.size_policy);
        Some(xform_frame(top, under, w, h, self.crop_at(ti, s.out_t, false), fit, xf, m.t))
    }
}
// ---- STRIAKCROP (LEDGER SR9010): a step's reel fit, lifted from stria nle.rs (named tail block) ----
// The size policy a video step places (and crops) its frame by: both faces call it (stria nle.rs `reel_fit`, the kernel
// Player's crop in vplay.rs), so the Adopt-in-a-mix rule lives once.

impl Timeline {
    /// Source `src`'s size policy as a step places its frame (absent: Letterbox). `alone` is false inside a transition:
    /// the mix is one size, so Adopt mixes as Letterbox there.
    pub fn reel_fit(&self, src: SourceId, alone: bool) -> SizePolicy {
        match self.source(src).map_or(SizePolicy::Letterbox, |s| s.size_policy) {
            SizePolicy::Adopt if !alone => SizePolicy::Letterbox,
            p => p,
        }
    }
}
// ---- STRIAKTRACKADD (LEDGER SR9007): the note a `track-` removal leaves, one text for both faces (named tail block) ----
// A removal takes the track's clips with it, so each face names what went: the host face's `note` (nle_face.rs
// `track_remove_verb`) and the kernel Player's `[nle] edit track-` line (vplay.rs `edit_track_note`) both print this text,
// read BEFORE the one commit (the track's channel word and clip count as they stood).
impl Timeline {
    /// `track-: removed <ch> (<n> clip|clips)` for track `track` (`None`: no such track).
    pub fn track_removed_note(&self, track: usize) -> Option<String> {
        let (word, n) = (self.track_word(track)?, self.tracks.get(track)?.clips.len());
        Some(alloc::format!("track-: removed {word} ({n} clip{})", if n == 1 { "" } else { "s" }))
    }
}

// ---- STRIAKFREEZE (LEDGER SR9008): the Player's hold — Clip::is_hold, Timeline::rated_unheld, held_ticks (named tail block) ----
// The kernel Player decodes ONE sample per video step (no target pts), so a hold plays only when the steps that repeat a picture
// are named: `held_ticks` reads them off the schedule's own steps (no seek, the same source, the same source tick; never at 1x).
// `rated_unheld` is the Player's refusal: every rated clip but a hold (`is_hold`: a one-tick source span, a constant `src_at`
// at any rate >= 1) on a Video track. The host face holds by pts in `Vid::show` and calls neither.
impl Clip {
    /// STRIAKFREEZE: a hold: a one-tick source span, so every covered tick shows the same source tick (`src_at` constant).
    pub fn is_hold(&self) -> bool {
        self.src_out - self.src_in == 1
    }
}

impl Timeline {
    /// STRIAKFREEZE: the first clip whose speed is not 1x and that is not a hold on a Video track (the kernel Player's
    /// `rate-unsupported` refusal); `None`: every clip plays there.
    pub fn rated_unheld(&self) -> Option<&Clip> {
        self.tracks.iter().flat_map(|t| t.clips.iter().map(move |c| (t.kind, c))).find(|(k, c)| c.rate_q16 != 0x1_0000 && !(*k == Kind::Video && c.is_hold())).map(|(_, c)| c)
    }
}

/// STRIAKFREEZE: the ascending `out_t` of each video step whose NEXT video step shows the same picture (no seek, the same
/// `Some(src)`, the same `src_t`): the ticks whose decoded picture a one-sample-per-step player keeps for the repeat. Empty
/// for every 1x timeline (consecutive 1x steps never repeat a source tick).
pub fn held_ticks(steps: &[schedule::Step]) -> Vec<i64> {
    let v: Vec<&schedule::Step> = steps.iter().filter(|s| s.kind == Kind::Video).collect();
    v.windows(2).filter(|w| w[1].seek.is_none() && w[0].src.is_some() && w[1].src == w[0].src && w[1].src_t == w[0].src_t).map(|w| w[0].out_t).collect()
}

#[cfg(test)]
mod striakfreeze_tests {
    extern crate std;
    use super::*;

    /// Every source 1000 ticks long, a keyframe at 0.
    struct All;
    impl SourceIndex for All {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(1000)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, _: i64) -> Option<i64> {
            Some(0)
        }
    }

    /// V1: A[0,20)@0 and B[0,10)@30; A1: A[0,20)@0.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    #[test]
    fn striakfreeze_rated_unheld() {
        let tl = fixture();
        assert_eq!(tl.rated_unheld(), None, "a 1x timeline plays");
        let (fr, _) = tl.freeze(7, 50).unwrap();
        assert!(fr.tracks[0].clips[1].is_hold());
        assert_eq!(fr.rated_unheld(), None, "a video hold plays");
        let mut slow = tl.clone();
        slow.tracks[0].clips[0] = Clip::new(SourceId(0), 0, 10, 0).at_rate(0x8000);
        assert_eq!(slow.rated_unheld().map(|c| c.rate_q16), Some(0x8000), "a 0.5x clip is refused");
        let mut aud = tl.clone();
        aud.tracks[1].clips = alloc::vec![Clip::new(SourceId(0), 7, 8, 0).at_rate(hold_rate(20))];
        assert!(aud.tracks[1].clips[0].is_hold());
        assert!(aud.rated_unheld().is_some(), "a rated audio clip is refused, even a one-tick span");
    }

    #[test]
    fn striakfreeze_held_ticks() {
        let tl = fixture();
        let plain = crate::schedule::schedule(&tl, 0..tl.end(), &All).unwrap();
        assert!(held_ticks(&plain).is_empty(), "no 1x step repeats a source tick");
        let (fr, _) = tl.freeze(7, 50).unwrap();
        let steps = crate::schedule::schedule(&fr, 0..fr.end(), &All).unwrap();
        let held = held_ticks(&steps);
        assert_eq!(held, (7..57).collect::<Vec<i64>>(), "the hold's 50 ticks: each next step (the tail's first included) shows source tick 7");
        assert!(steps.iter().filter(|s| s.kind == Kind::Video && (7..=57).contains(&s.out_t)).all(|s| s.src_t == 7 && s.seek.is_none()));
        std::println!("striakfreeze: freeze at 7 for 50 -> held ticks 7..57 ({})", held.len());
    }
}
// ---- STRIAGAPSTHREE (LEDGER SR9028): one close-gaps body, keep a faded gap open, the all-tracks close validated once (named tail block) ----
// SR857's per-track loop (with SR909's black rule folded on its `if at > end` line) is the ONE body `close_gaps_on`: the plain
// close, the keep close and the all-tracks fast path call it; it neither clones nor validates. `keep` leaves open an inner gap
// carrying a to-black at its start or a from-black at its end (`gap_black`, the one predicate `drop_gap_blacks` reads too), so
// the fade stays with its gap. `close_gaps_all_once` closes every track raw and validates the finished value ONCE (a
// coincidental half-closed pairing no longer refuses); `None` when that refuses, and SR929's chain then names the track.
impl Timeline {
    /// STRIAGAPSTHREE: close the gaps of `track` in place (the leading one included); with `keep`, an inner gap carrying a
    /// black fade stays open with it. No validate: the caller validates. Refused: a bad track (`NoTrack`).
    fn close_gaps_on(&mut self, track: usize, keep: bool) -> Result<(), EditError> {
        let n = self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.len();
        let mut end = 0;
        for i in 0..n {
            let at = self.tracks[track].clips[i].at;
            if at > end && !(keep && i > 0 && self.tracks[track].transitions.iter().any(|x| gap_black(x, end, at))) {
                if i > 0 {
                    self.drop_gap_blacks(track, end, at);
                }
                self.shift_from(track, at, end - at, None);
            }
            end = self.tracks[track].clips[i].end();
        }
        Ok(())
    }

    /// STRIAGAPSTHREE: close every gap on `track` but an inner gap carrying a black fade (to-black at its start, from-black
    /// at its end), which stays open with its fade. Nothing to close: an equal value.
    pub fn close_gaps_keep(&self, track: usize) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.close_gaps_on(track, true)?;
        tl.validate()?;
        Ok(tl)
    }

    /// STRIAGAPSTHREE: every track closed raw ([`Timeline::close_gaps_on`]), the finished value validated ONCE; `None`
    /// when that validate refuses.
    fn close_gaps_all_once(&self, keep: bool) -> Option<Timeline> { // STRIAGAPSKEEPALL (SR9829): `keep` threaded (file tail)
        let mut tl = self.clone();
        for t in 0..tl.tracks.len() {
            tl.close_gaps_on(t, keep).ok()?; // STRIAGAPSKEEPALL (SR9829): `keep` threaded (file tail)
        }
        tl.validate().ok()?;
        Some(tl)
    }
}

/// STRIAGAPSTHREE: `x` is a black fade of the gap `start..end`: a to-black at its start or a from-black at its end.
fn gap_black(x: &Transition, start: i64, end: i64) -> bool {
    (x.to_black && x.at == start) || (x.from_black && x.at == end)
}
// ---- STRIAMARKERCHAPTERS (LEDGER SR9046): the markers as an ffmetadata chapters text (named tail block) ----
// An export's chapters sidecar: every marker with `span.start <= at < span.end`, in tick order, one `[CHAPTER]` in
// nanoseconds from the range's start through the one tick-to-ns rule (`Timebase::to_ns`). A ranged marker ends at
// `min(at + len, span.end)`; a point marker at the next in-range marker, else at `span.end`. The title escapes `=` `;`
// `#` `\` and newline with a backslash (ffmetadata's rule). No marker in the range: the empty string (no file).

impl Timeline {
    /// The markers inside `span` as an ffmetadata chapters text (`;FFMETADATA1` then one `[CHAPTER]` each); "" when none.
    pub fn chapters(&self, span: core::ops::Range<i64>) -> String {
        let inside: Vec<&Marker> = self.markers_in(&span); // STRIACHAPTERSMP4 (SR9076): the one in-range rule (file tail)
        if inside.is_empty() {
            return String::new();
        }
        let mut out = String::from(";FFMETADATA1\n");
        for (i, m) in inside.iter().enumerate() {
            let end = if m.len > 0 { m.at.saturating_add(m.len).min(span.end) } else { inside.get(i + 1).map_or(span.end, |n| n.at) };
            out.push_str(&alloc::format!(
                "[CHAPTER]\nTIMEBASE=1/1000000000\nSTART={}\nEND={}\ntitle={}\n",
                self.tb.to_ns(m.at - span.start),
                self.tb.to_ns(end - span.start),
                ffmeta_escape(&m.name)
            ));
        }
        out
    }
}

/// STRIAMARKERCHAPTERS (SR9046): `s` with ffmetadata's special characters (`=` `;` `#` `\` newline) backslash-escaped.
fn ffmeta_escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '=' | ';' | '#' | '\\' | '\n') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod striamarkerchapters_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        tl.mark(5, "Intro").unwrap().mark(12, "Act=1; #2").unwrap().mark(20, "End").unwrap().range_marker(20, 30).unwrap()
    }

    /// STRIAMARKERCHAPTERS M3: only in-range markers; a point marker ends at the next one, a ranged one at its end
    /// clipped to the range; times relative to the range start at 25 fps (40 ms a tick); the title escaped; none: "".
    #[test]
    fn striamarkerchapters_ffmetadata() {
        let t = tl();
        assert_eq!(
            t.chapters(10..30),
            ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000000000\nSTART=80000000\nEND=400000000\ntitle=Act\\=1\\; \\#2\n[CHAPTER]\nTIMEBASE=1/1000000000\nSTART=400000000\nEND=800000000\ntitle=End\n"
        );
        let all = t.chapters(0..t.end());
        assert_eq!(all.lines().filter(|l| *l == "[CHAPTER]").count(), 3);
        assert!(all.contains("START=200000000\nEND=480000000\ntitle=Intro\n"), "{all}");
        assert!(all.contains("START=800000000\nEND=1600000000\ntitle=End\n"), "{all}");
        assert_eq!(t.chapters(21..30), "");
        assert_eq!(Timeline::new(25).chapters(0..10), "");
        assert_eq!(ffmeta_escape("a\\b\nc"), "a\\\\b\\\nc");
    }
}

// ---- STRIACLIPSPEEDTHREE (LEDGER SR9031): a rated outgoing's handle room, measured at its rate (named tail block) ----
// A transition's (or audio crossfade's, or fade-to-silence's) outgoing handle is THE `Clip::src_at` continued past the
// clip's `end()` (the schedule reads `o.src_at(t)`), so the timeline ticks of handle a source of `duration` holds are the
// largest `k` with `src_at(end + k - 1) < duration`: `rated_len(duration - src_in) - len()` (1x: `duration - src_out`).
// `validate` (the transitions, the audio crossfades, the fades to silence), `fit_trimmed`'s room and the schedule's
// `handles_fit` read this one fn.
impl Clip {
    /// STRIACLIPSPEEDTHREE: the timeline ticks of handle past `end()` that a source of `duration` ticks holds at this
    /// clip's rate (1x: `duration - src_out`; negative when the clip already runs past it).
    pub fn handle_room(&self, duration: i64) -> i64 {
        rated_len(if self.reverse { self.src_out } else { duration - self.src_in }, self.rate_q16) - self.len() // STRIAREVERSEHANDLE (SR9130): a reversed clip's room is below src_in (file tail); STRIAREVERSERATE (SR9152): len + k < ceil(span / rate)
    }
}

#[cfg(test)]
mod striaclipspeedthree_tests {
    extern crate std;
    use super::*;
    use crate::editor::{Edge, EditorState};

    /// V1 on source A (`d` ticks): `clips` laid as given.
    fn tl(d: i64, clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", d);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = clips;
        tl
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    /// Every source is `50` ticks with a keyframe at 0.
    struct Idx;
    impl SourceIndex for Idx {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(50)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, _: i64) -> Option<i64> {
            Some(0)
        }
    }

    #[test]
    fn striaclipspeedthree_handle_room_kats() {
        let c = a(0, 10, 0);
        assert_eq!(c.handle_room(50), 40, "1x: duration - src_out");
        assert_eq!(c.at_rate(0x2_0000).handle_room(50), 20, "2x: 25 - 5");
        assert_eq!(c.at_rate(0x8000).handle_room(50), 80, "0.5x: 100 - 20");
        let f = c.at_rate(0x1_8000);
        assert_eq!(f.handle_room(50), 27, "1.5x: 34 - 7");
        assert!(f.src_at(f.end() + 26) < 50 && f.src_at(f.end() + 27) >= 50, "the room's last tick reads inside the source");
        std::println!("striaclipspeedthree: handle room over 50: 1x 40, 2x 20, 0.5x 80, 1.5x 27");
    }

    #[test]
    fn striaclipspeedthree_validate_measures_the_handle_at_the_outgoing_rate() {
        // Source 14: the outgoing 0..10 leaves a 1x handle of 4 source ticks; at 2x that is 2 timeline ticks.
        let one = tl(14, alloc::vec![a(0, 10, 0), a(0, 10, 10)]);
        assert!(one.add_transition(0, 10, TransitionKind::Dissolve, 3).is_ok(), "1x: room 4");
        let two = tl(14, alloc::vec![a(0, 10, 0).at_rate(0x2_0000), a(0, 10, 5)]);
        assert_eq!(two.add_transition(0, 5, TransitionKind::Dissolve, 3), Err(EditError::Handle), "2x: room 2");
        assert!(two.add_transition(0, 5, TransitionKind::Dissolve, 2).is_ok());
        std::println!("striaclipspeedthree: a 3-tick dissolve on a 2x outgoing with 4 source ticks of handle -> {}", EditError::Handle);
    }

    #[test]
    fn striaclipspeedthree_the_mix_reads_the_outgoing_at_its_rate() {
        let base = tl(50, alloc::vec![a(0, 10, 0).at_rate(0x2_0000), a(20, 30, 5)]).add_transition(0, 5, TransitionKind::Dissolve, 3).unwrap();
        let steps = crate::schedule::schedule(&base, 5..8, &Idx).unwrap();
        let mix: Vec<(i64, bool)> = steps.iter().filter_map(|s| s.vmix).map(|m| (m.src_t, m.seek.is_some())).collect();
        assert_eq!(mix, alloc::vec![(10, true), (12, false), (14, false)], "src_out, +2, +4: one run");
        let one = tl(50, alloc::vec![a(0, 10, 0), a(20, 30, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        let m1: Vec<i64> = crate::schedule::schedule(&one, 10..13, &Idx).unwrap().iter().filter_map(|s| s.vmix).map(|m| m.src_t).collect();
        assert_eq!(m1, alloc::vec![10, 11, 12], "1x: src_out + k as before");
        assert_eq!(crate::schedule::handle_rate(&base, 0, SourceId(0), 6), 0x2_0000);
        assert_eq!(crate::schedule::handle_rate(&base, 0, SourceId(0), 4), 0x1_0000, "no clip of A ends by tick 4");
        std::println!("striaclipspeedthree: a 2x outgoing's dissolve mixes source 10, 12, 14 (1x: 10, 11, 12)");
    }

    #[test]
    fn striaclipspeedthree_trim_keys_step_one_timeline_tick_on_a_fast_clip() {
        let mut st = EditorState::new(tl(50, alloc::vec![a(0, 10, 0).at_rate(0x2_0000), a(20, 30, 10)]));
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("}"), Some(Ok(())));
        assert_eq!(st.selected().map(|c| (c.src_out, c.end())), Some((12, 6)), "2x: out one tick later");
        assert_eq!(st.verb("{"), Some(Ok(())));
        assert_eq!(st.verb("{"), Some(Ok(())));
        assert_eq!(st.selected().map(|c| (c.src_out, c.end())), Some((8, 4)), "2x: out one tick earlier each press");
        for rate in [0x1_0000, 0x8000] {
            let base = tl(50, alloc::vec![a(4, 10, 5).at_rate(rate), a(20, 30, 30)]);
            let (mut k, mut s) = (EditorState::new(base.clone()), EditorState::new(base));
            k.select(0, 0).unwrap();
            s.select(0, 0).unwrap();
            for (key, edge, d) in [("[", Edge::In, -1), ("}", Edge::Out, 1)] {
                assert_eq!(k.verb(key), Some(Ok(())), "{key}");
                assert_eq!(s.trim(edge, d), Ok(()));
            }
            assert_eq!(k.timeline, s.timeline, "rate {rate:#x}: the keys step one source tick");
        }
        let mut none = EditorState::new(tl(50, alloc::vec![a(0, 10, 0)]));
        assert_eq!(none.verb("]"), Some(Err(EditError::NoClip)));
        std::println!("striaclipspeedthree: on a 2x clip }} ends at 6, {{ {{ at 4; 1x and 0.5x keys == trim by one source tick");
    }
}

// ---- STRIAFREEZETHREE (LEDGER SR9029): a title's style — size, alignment, ink (named tail block) ----
// A title source's look is ONE small value on its `Source` beside its text: `size` (the text height in percent of the frame
// height, 1..=50), `align` (left / centre / right) and `ink` (RGB). `TitleStyle::DEFAULT` (10, centre, white) is the look
// STRIATITLECLIP drew before, so a default-style title renders the same still and its EDL writes no `* UNA TITLESTYLE` line.
// The text may carry LF line breaks (the EDL's quoting already keeps them as `\n`); stria's one raster stacks the lines.

/// STRIAFREEZETHREE: where a title's lines sit across the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleAlign {
    Left,
    Centre,
    Right,
}

impl TitleAlign {
    /// STRIAFREEZETHREE: the EDL's and the word's name.
    pub fn name(self) -> &'static str {
        match self {
            TitleAlign::Left => "left",
            TitleAlign::Centre => "centre",
            TitleAlign::Right => "right",
        }
    }
    /// STRIAFREEZETHREE: the alignment a name says (`center` read as `centre`).
    pub fn from_name(s: &str) -> Option<TitleAlign> {
        match s {
            "left" => Some(TitleAlign::Left),
            "centre" | "center" => Some(TitleAlign::Centre),
            "right" => Some(TitleAlign::Right),
            _ => None,
        }
    }
}

/// STRIAFREEZETHREE: a title source's look (see the block comment).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TitleStyle {
    /// The text height, percent of the frame height (1..=50; 10 is a tenth, the look before SR9029).
    pub size: u8,
    pub align: TitleAlign,
    /// Straight RGB ink.
    pub ink: [u8; 3],
}

impl Default for TitleStyle {
    fn default() -> TitleStyle {
        TitleStyle::DEFAULT
    }
}

/// STRIAFREEZETHREE: the largest title size, percent of the frame height.
pub const TITLE_SIZE_MAX: u8 = 50;

impl TitleStyle {
    /// STRIAFREEZETHREE: a tenth of the frame height, centred, white.
    pub const DEFAULT: TitleStyle = TitleStyle { size: 10, align: TitleAlign::Centre, ink: [255, 255, 255] };

    /// STRIAFREEZETHREE: the EDL's three words, `<size> <align> <RRGGBB>` (e.g. `15 left FFCC00`).
    pub fn words(&self) -> String {
        alloc::format!("{} {} {:02X}{:02X}{:02X}", self.size, self.align.name(), self.ink[0], self.ink[1], self.ink[2])
    }
    /// STRIAFREEZETHREE: the style [`TitleStyle::words`] wrote: exactly three words; `None` for anything else.
    pub fn from_words(s: &str) -> Option<TitleStyle> {
        let mut w = s.split_whitespace();
        let (size, align, ink) = (title_size(w.next()?)?, TitleAlign::from_name(w.next()?)?, title_ink(w.next()?)?);
        w.next().is_none().then_some(TitleStyle { size, align, ink })
    }
    /// STRIAFREEZETHREE: this style with the `title-style` word's `size=N` / `align=A` / `ink=RRGGBB` pairs applied (any subset,
    /// any order); `None` for an unknown key, a bad value or a word with no `=`.
    pub fn with_words(self, s: &str) -> Option<TitleStyle> {
        let mut out = self;
        for kv in s.split_whitespace() {
            match kv.split_once('=')? {
                ("size", v) => out.size = title_size(v)?,
                ("align", v) => out.align = TitleAlign::from_name(v)?,
                ("ink", v) => out.ink = title_ink(v)?,
                _ => return None,
            }
        }
        Some(out)
    }
}

/// STRIAFREEZETHREE: a title size word, 1..=[`TITLE_SIZE_MAX`] in plain digits.
fn title_size(s: &str) -> Option<u8> {
    if s.is_empty() || s.len() > 2 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u8>().ok().filter(|n| (1..=TITLE_SIZE_MAX).contains(n))
}

/// STRIAFREEZETHREE: an ink word, exactly six hex digits `RRGGBB` (either case).
fn title_ink(s: &str) -> Option<[u8; 3]> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let h = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([h(0)?, h(2)?, h(4)?])
}

impl Timeline {
    /// STRIAFREEZETHREE: the timeline with title source `src`'s style set to `style`. Refused by name: no such source, or a
    /// media reel (`title == None`), `EditError::NoSource`.
    pub fn set_title_style(&self, src: SourceId, style: TitleStyle) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let s = tl.sources.iter_mut().find(|s| s.id == src).filter(|s| s.title.is_some()).ok_or(EditError::NoSource)?;
        s.title_style = style;
        Ok(tl)
    }
}

#[cfg(test)]
mod striafreezethree_tests {
    use super::*;

    /// The three EDL words round-trip; the word pairs apply over a style; bad words are `None`.
    #[test]
    fn striafreezethree_title_style_words() {
        assert_eq!(TitleStyle::DEFAULT.words(), "10 centre FFFFFF");
        assert_eq!(TitleStyle::default(), TitleStyle::DEFAULT);
        let s = TitleStyle { size: 15, align: TitleAlign::Left, ink: [0xFF, 0xCC, 0x00] };
        assert_eq!(s.words(), "15 left FFCC00");
        assert_eq!(TitleStyle::from_words("15 left FFCC00"), Some(s));
        assert_eq!(TitleStyle::from_words("15 center ffcc00"), Some(TitleStyle { align: TitleAlign::Centre, ..s }));
        for bad in ["", "15 left", "15 left FFCC00 x", "0 left FFCC00", "51 left FFCC00", "15 up FFCC00", "15 left FFCC0", "+5 left FFCC00", "15 left GGCC00"] {
            assert_eq!(TitleStyle::from_words(bad), None, "{bad:?}");
        }
        assert_eq!(TitleStyle::DEFAULT.with_words("ink=FFCC00 size=15 align=left"), Some(s));
        assert_eq!(s.with_words("align=right"), Some(TitleStyle { align: TitleAlign::Right, ..s }), "a subset keeps the rest");
        assert_eq!(s.with_words(""), Some(s));
        for bad in ["size", "size=0", "size=51", "font=sans", "align=up", "ink=red", "size=15 x"] {
            assert_eq!(TitleStyle::DEFAULT.with_words(bad), None, "{bad:?}");
        }
    }

    /// A titled source's style changes and nothing else; a media reel and a missing source are `NoSource`.
    #[test]
    fn striafreezethree_set_title_style_only_titles() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let t = tl.add_source("T1", 125);
        tl.sources[1].title = Some(String::from("Hello"));
        assert_eq!(tl.sources[1].title_style, TitleStyle::DEFAULT, "a new source has the default style");
        let s = TitleStyle { size: 20, ..TitleStyle::DEFAULT };
        let out = tl.set_title_style(t, s).unwrap();
        assert_eq!(out.source(t).map(|x| x.title_style), Some(s));
        let mut back = out.clone();
        back.sources[1].title_style = TitleStyle::DEFAULT;
        assert_eq!(back, tl, "only the style moved");
        assert_eq!(tl.set_title_style(a, s), Err(EditError::NoSource), "a media reel");
        assert_eq!(tl.set_title_style(SourceId(99), s), Err(EditError::NoSource), "no such source");
    }
}
// ---- STRIAEXPORTPRESETSTHREE (LEDGER SR9021): THE export preset table, shared by both rings (named tail block) ----
/// THE export preset table (SR871's rows, SR989's scale), moved here unchanged so the host export (`stria::nle_export`
/// re-exports every name) and the kernel's `nle export --preset` (`video/export.rs`) read the same rows.
pub mod export_presets {
    use alloc::string::String;

    /// One export preset: a video word (the host's `VIDEO_NAMES`), an audio word (the host's `audio_named`), the H.264
    /// knobs it sets and the frame's divisor.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ExportPreset {
        /// The word after `--preset`.
        pub name: &'static str,
        /// A video word (`h264`, `png`, ...).
        pub video: &'static str,
        /// An audio word (`aac`, `aac:K`, `wav`, ...).
        pub audio: &'static str,
        /// The rate controller's starting QP under a CRF.
        pub qp: u8,
        /// Constant quality 0..=51.
        pub crf: Option<u8>,
        /// Scene-cut IDR threshold in percent.
        pub scenecut: Option<u8>,
        /// Adaptive quantisation strength in tenths.
        pub aq: Option<u8>,
        /// The frame's width / height divisor (1 = the timeline's size), applied through [`scaled_size`].
        pub scale: u8,
    }

    /// The AAC-LC rate of the bare `aac` word, kb/s (the host's `DEFAULT_AAC_KBPS`).
    pub const AAC_KBPS: u32 = 128;

    /// THE preset table: `web` (H.264 at CRF 23 with AQ and scene cuts, AAC-LC 128), `archive` (the lossless PNG sequence and
    /// PCM16 WAV), `proxy` (H.264 at CRF 32, AAC-LC 64, half size).
    pub const PRESETS: [ExportPreset; 3] = [
        ExportPreset { name: "web", video: "h264", audio: "aac", qp: 26, crf: Some(23), scenecut: Some(40), aq: Some(10), scale: 1 },
        ExportPreset { name: "archive", video: "png", audio: "wav", qp: 26, crf: None, scenecut: None, aq: None, scale: 1 },
        ExportPreset { name: "proxy", video: "h264", audio: "aac:64", qp: 26, crf: Some(32), scenecut: None, aq: None, scale: 2 },
    ];

    /// The preset named `word`; None for any other word.
    pub fn preset_named(word: &str) -> Option<&'static ExportPreset> {
        preset_in(&PRESETS, word) // STRIAEXPORTPRESETUSER (SR9891): THE lookup over the built-in table (file tail)
    }

    /// The preset names as the usages and refusals spell them: `web|archive|proxy`.
    pub fn preset_words() -> String {
        preset_words_in(&PRESETS) // STRIAEXPORTPRESETUSER (SR9891): the names of the built-in table (file tail)
    }

    /// The coded size of a `w x h` frame divided by `div`: each side divided, rounded down to even (4:2:0), at least 2.
    pub fn scaled_size(w: u32, h: u32, div: u32) -> (u32, u32) {
        let d = div.max(1);
        (((w / d) & !1).max(2), ((h / d) & !1).max(2))
    }

    impl ExportPreset {
        /// The preset's one listing line: `<name>: <video> + <audio>` then ` crf=N` / ` aq=N` / ` scenecut=N` for each set knob,
        /// and ` scale=1/N` when the frame is divided.
        pub fn words(&self) -> String {
            let knobs: String = [("crf", self.crf), ("aq", self.aq), ("scenecut", self.scenecut)].iter().filter_map(|(k, v)| v.map(|v| alloc::format!(" {k}={v}"))).collect();
            alloc::format!("{}: {} + {}{knobs}{}", self.name, self.video, self.audio, if self.scale > 1 { alloc::format!(" scale=1/{}", self.scale) } else { String::new() })
        }
        /// The AAC-LC rate the audio word names: `aac` = [`AAC_KBPS`], `aac:K` = K (K in digits, > 0); None for any other word (the kernel's
        /// export, which has no other audio word a preset can name, refuses it).
        pub fn aac_kbps(&self) -> Option<u32> {
            match self.audio.split_once(':') {
                None => (self.audio == "aac").then_some(AAC_KBPS),
                Some(("aac", k)) => crate::aac_kbps_word(k), // STRIAAACRATEPLUS (SR9876): THE digits-only rate rule, the host's audio_named reads it too
                Some(_) => None,
            }
        }
    }
    pub use super::export_presets_user::*; // STRIAEXPORTPRESETUSER (SR9891): the table-taking lookup and the operator rows' parser (file tail)
}

// ---- STRIAXFORMKEYS (LEDGER SR9049): per-clip placement keyframes, linear between points through the one clamp (named tail block) ----
// A video clip may carry up to [`XKeys::MAX`] placement points ([`Clip::xkeys`]), each a SOURCE tick and an [`Xform`], so
// split / trim / move / slip keep every point on the frame it was set on. [`XKeys::at`] holds the first point before it and
// the last after it, and between two points moves x, y and s linearly, through SR975's ONE clamp [`Xform::clamped`].
// [`Clip::xform_at`] is the placement shown at a timeline tick (the static `xform` when unkeyed: byte-identical), read by
// [`Timeline::xform_at`], the one lookup the render's composite reads; [`Clip::placed`] is what the schedule (two-layer
// step) asks; the kernel Player places it per tick by [`Timeline::place_step`] (STRIAKXFORMKEYS SR9073). Stored in the EDL as `* UNA XKEY <src_tick> <x> <y> <s>` lines (edl.rs).

/// A clip's placement points: `n` of them, sorted by source tick, unique ticks, each rect inside the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XKeys {
    n: u8,
    k: [(i64, Xform); XKEYS_MAX],
    ease: Ease, // STRIAXFORMKEYSEASE (SR9070): the curve between every two points (Linear: none; read through `ease()`; file tail)
}

/// The most points one clip carries (the array length; [`XKeys::MAX`]).
const XKEYS_MAX: usize = 8;

impl Default for XKeys {
    fn default() -> XKeys {
        XKeys::NONE
    }
}

impl XKeys {
    /// The most points one clip carries.
    pub const MAX: usize = XKEYS_MAX;
    /// No points (the clip's static `xform` is shown).
    pub const NONE: XKeys = XKeys { n: 0, k: [(0, Xform::NONE); XKEYS_MAX], ease: Ease::Linear };
    pub fn len(&self) -> usize {
        self.n as usize
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// The points, by source tick.
    pub fn iter(&self) -> impl Iterator<Item = (i64, Xform)> + '_ {
        self.k[..self.len()].iter().copied()
    }
    /// The point at source tick `t`, if one is there.
    pub fn get(&self, t: i64) -> Option<Xform> {
        self.iter().find(|p| p.0 == t).map(|p| p.1)
    }
    /// The same points with `xf` at source tick `t` (replacing the one there); `None` when a new tick finds them full.
    pub fn with(self, t: i64, xf: Xform) -> Option<XKeys> {
        let mut out = self;
        if let Some(i) = self.iter().position(|p| p.0 == t) {
            out.k[i].1 = xf;
            return Some(out);
        }
        if self.len() >= XKeys::MAX {
            return None;
        }
        let i = self.iter().position(|p| p.0 > t).unwrap_or(self.len());
        out.k.copy_within(i..self.len(), i + 1);
        out.k[i] = (t, xf);
        out.n += 1;
        Some(out)
    }
    /// The same points without the one at source tick `t`; `None` when none is there.
    pub fn without(self, t: i64) -> Option<XKeys> {
        let i = self.iter().position(|p| p.0 == t)?;
        let mut out = self;
        out.k.copy_within(i + 1..self.len(), i);
        out.n -= 1;
        out.k[out.len()] = (0, Xform::NONE);
        if out.n == 0 { out.ease = Ease::Linear; } // STRIAXFORMKEYSEASE (SR9070): no points carry no ease
        Some(out)
    }
    /// Sorted, unique ticks, at most [`XKeys::MAX`], every rect inside the frame.
    pub fn ok(&self) -> bool {
        self.len() <= XKeys::MAX && self.iter().all(|p| p.1.ok()) && self.k[..self.len()].windows(2).all(|w| w[0].0 < w[1].0) && (self.n > 0 || self.ease == Ease::Linear) // STRIAXFORMKEYSEASE (SR9070): an ease needs points
    }
    /// The placement at source tick `t`: `None` with no points; the first point's before it, the last point's after it,
    /// else x, y and s linear between the two points around `t`, through [`Xform::clamped`].
    pub fn at(&self, t: i64) -> Option<Xform> {
        let k = &self.k[..self.len()];
        let (first, last) = (*k.first()?, k[k.len() - 1]);
        if t <= first.0 {
            return Some(first.1);
        }
        if t >= last.0 {
            return Some(last.1);
        }
        let i = k.iter().position(|p| p.0 > t)?;
        let ((t0, a), (t1, b)) = (k[i - 1], k[i]);
        let f = self.seg_frac(t - t0, t1 - t0); let lerp = |p: u16, q: u16| (p as i64 + (q as i64 - p as i64) * f.num / f.den) as i32; // STRIAXFORMKEYSEASE (SR9070): the clip's ease on the segment (file tail)
        Some(Xform::clamped(lerp(a.s, b.s), lerp(a.x, b.x), lerp(a.y, b.y)))
    }
}

impl Clip {
    /// The source tick timeline tick `t` maps to on this clip (rate 1).
    pub fn src_tick(&self, t: i64) -> i64 {
        self.src_in + (t - self.at)
    }
    /// The placement shown at timeline tick `t`: the points' ([`XKeys::at`]) when keyed, else the static `xform`.
    pub fn xform_at(&self, t: i64) -> Xform {
        self.xkeys.at(self.key_tick(t)).unwrap_or(self.xform) // STRIAXKEYSRATE (SR10018): the clip's own clock, its rate and direction (tests/ops.rs tail)
    }
    /// True when the clip is placed anywhere: a static placement other than the whole frame, or any point.
    pub fn placed(&self) -> bool {
        self.xform != Xform::NONE || !self.xkeys.is_empty()
    }
}

impl Timeline {
    /// The same timeline with clip `idx` of `track` carrying the points `keys` ([`XKeys::NONE`] clears). Refused: no such
    /// track (`NoTrack`) or clip (`NoClip`), an audio track (`Kind`), points out of order or off the frame (`Xform`).
    pub fn set_xkeys(&self, track: usize, idx: usize, keys: XKeys) -> Result<Timeline, EditError> {
        if self.tracks.get(track).ok_or(EditError::NoTrack)?.kind != Kind::Video {
            return Err(EditError::Kind);
        }
        if !keys.ok() {
            return Err(EditError::Xform);
        }
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.xkeys = keys;
        Ok(tl)
    }
}
// ---- STRIAOPACITYKEYS (LEDGER SR9048): animated opacity, the points and their one reader (named tail block) ----
// A clip may carry up to [`OPACITY_KEYS_MAX`] opacity points (source tick, percent) on its SOURCE ticks, so split, trims,
// moves and rolls keep the curve with the picture and no op edits them. [`Clip::opacity_at`] is the ONE reader: no
// points, the static `opacity`; one point, its percent; before the first / after the last, held; between, linear
// (rounded half up). `schedule::opacity_mix` reads it per tick; `* UNA ALPHAKEYS` in the EDL; the editor's
// `opacity-key [<pct>]` / `opacity-unkey` words.

/// STRIAOPACITYKEYS: the most opacity points one clip carries.
pub const OPACITY_KEYS_MAX: usize = 8;

/// STRIAOPACITYKEYS: a clip's opacity points, ascending source ticks (a fixed array: `Clip` stays `Copy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpacityKeys {
    n: u8,
    tick: [i64; OPACITY_KEYS_MAX],
    pct: [u8; OPACITY_KEYS_MAX],
    leave: [Option<Ease>; OPACITY_KEYS_MAX], // STRIAOPACITYEASE (SR9192): how the curve leaves each point (`None`: hold; file tail)
}

impl OpacityKeys {
    /// STRIAOPACITYKEYS: no points (every clip's default).
    pub const NONE: OpacityKeys = OpacityKeys { n: 0, tick: [0; OPACITY_KEYS_MAX], pct: [0; OPACITY_KEYS_MAX], leave: [Some(Ease::Linear); OPACITY_KEYS_MAX] };
    /// STRIAOPACITYKEYS: the number of points.
    pub fn len(&self) -> usize {
        self.n as usize
    }
    /// STRIAOPACITYKEYS: no points.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// STRIAOPACITYKEYS: the points, (source tick, percent), ascending.
    pub fn iter(&self) -> impl Iterator<Item = (i64, u8)> + '_ {
        (0..self.len()).map(move |i| (self.tick[i], self.pct[i]))
    }
    /// STRIAOPACITYKEYS: these points with `pct` at source tick `tick` (replacing a point there); `None` when full.
    pub fn with(self, tick: i64, pct: u8) -> Option<OpacityKeys> {
        let n = self.len();
        let i = self.tick[..n].iter().position(|&k| k >= tick).unwrap_or(n);
        let mut k = self;
        if i < n && k.tick[i] == tick {
            k.pct[i] = pct;
            return Some(k);
        }
        if n == OPACITY_KEYS_MAX {
            return None;
        }
        for j in (i..n).rev() {
            k.tick[j + 1] = k.tick[j];
            k.pct[j + 1] = k.pct[j]; k.leave[j + 1] = k.leave[j]; // STRIAOPACITYEASE (SR9192): the leave moves with its point
        }
        k.tick[i] = tick;
        k.pct[i] = pct; k.leave[i] = Some(Ease::Linear); // STRIAOPACITYEASE (SR9192): a new point leaves linear
        k.n += 1;
        Some(k)
    }
    /// STRIAOPACITYKEYS: these points without the one at source tick `tick`; `None` when there is none.
    pub fn without(self, tick: i64) -> Option<OpacityKeys> {
        let n = self.len();
        let i = self.tick[..n].iter().position(|&k| k == tick)?;
        let mut k = self;
        for j in i..n - 1 {
            k.tick[j] = k.tick[j + 1];
            k.pct[j] = k.pct[j + 1]; k.leave[j] = k.leave[j + 1]; // STRIAOPACITYEASE (SR9192): the leave moves with its point
        }
        k.tick[n - 1] = 0;
        k.pct[n - 1] = 0; k.leave[n - 1] = Some(Ease::Linear); // STRIAOPACITYEASE (SR9192): a free slot is linear (Eq stays canonical)
        k.n -= 1;
        Some(k)
    }
    /// STRIAOPACITYKEYS: the percent at source tick `s` (held outside, linear between, rounded half up); `None` with no points.
    pub fn at(&self, s: i64) -> Option<u8> {
        let n = self.len();
        if n == 0 {
            return None;
        }
        if s <= self.tick[0] {
            return Some(self.pct[0]);
        }
        if s >= self.tick[n - 1] {
            return Some(self.pct[n - 1]);
        }
        let j = self.tick[..n].iter().position(|&k| k > s)?;
        let (k0, k1, p0, p1) = (self.tick[j - 1], self.tick[j], self.pct[j - 1] as i64, self.pct[j] as i64);
        let span = k1 - k0;
        if self.leave[j - 1] != Some(Ease::Linear) { return Some(self.eased_pct(j - 1, s)); } Some((p0 + ((p1 - p0) * (s - k0) * 2 + span).div_euclid(2 * span)) as u8) // STRIAOPACITYEASE (SR9192): a hold or eased segment (file tail)
    }
    /// STRIAOPACITYKEYS: `validate`'s rule: ticks >= 0 strictly ascending, each percent at most [`OPAQUE`], points on video only.
    fn valid(&self, kind: Kind) -> bool {
        let n = self.len();
        if n == 0 {
            return true;
        }
        kind == Kind::Video
            && n <= OPACITY_KEYS_MAX
            && self.tick[0] >= 0
            && self.pct[..n].iter().all(|&p| p <= OPAQUE)
            && self.tick[..n].windows(2).all(|w| w[0] < w[1])
    }
}

impl Clip {
    /// STRIAOPACITYKEYS: the source tick timeline tick `t` shows (the clock the opacity points live on).
    pub fn key_tick(&self, t: i64) -> i64 {
        self.src_at(t) // STRIAOPACITYRATEFOLD (SR9972): the clip's own clock, its rate and direction (file tail)
    }
    /// STRIAOPACITYKEYS: THE opacity at timeline tick `t`: the points' value, else the static `opacity`.
    pub fn opacity_at(&self, t: i64) -> u8 {
        self.opacity_keys.at(self.key_tick(t)).unwrap_or(self.opacity)
    }
    /// STRIAOPACITYKEYS: the same clip with opacity points `keys`.
    pub fn with_opacity_keys(self, keys: OpacityKeys) -> Clip {
        Clip { opacity_keys: keys, ..self }
    }
}

impl Timeline {
    /// STRIAOPACITYKEYS: a point at timeline tick `t` on every clip in `picks` that covers `t`, at `pct` (or the clip's
    /// own `opacity_at(t)`), as ONE edit. Refused by name: no pick covers `t`, or a clip is full
    /// (`EditError::OpacityKey`); a percent above [`OPAQUE`] or an audio clip (`EditError::Opacity`).
    pub fn set_opacity_key(&self, picks: &[(usize, usize)], t: i64, pct: Option<u8>) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut any = false;
        for &(track, idx) in picks {
            let c = clip_mut(&mut tl, track, idx)?;
            if !c.covers(t) {
                continue;
            }
            let p = pct.unwrap_or(c.opacity_at(t));
            if p > OPAQUE {
                return Err(EditError::Opacity);
            }
            let kt = c.key_tick(t);
            c.opacity_keys = c.opacity_keys.with(kt, p).ok_or(EditError::OpacityKey)?;
            any = true;
        }
        if !any {
            return Err(EditError::OpacityKey);
        }
        tl.validate()?;
        Ok(tl)
    }
    /// STRIAOPACITYKEYS: the point at timeline tick `t` removed from every clip in `picks` that covers `t` and has one
    /// there, as ONE edit; refused by name (`EditError::OpacityKey`) when no such point exists.
    pub fn clear_opacity_key(&self, picks: &[(usize, usize)], t: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut any = false;
        for &(track, idx) in picks {
            let c = clip_mut(&mut tl, track, idx)?;
            if !c.covers(t) {
                continue;
            }
            let kt = c.key_tick(t);
            if let Some(k) = c.opacity_keys.without(kt) {
                c.opacity_keys = k;
                any = true;
            }
        }
        if !any {
            return Err(EditError::OpacityKey);
        }
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAPANAUTOMATION (LEDGER SR9050): per-clip pan points, linear between (named tail block) ----
// A clip's [`Clip::pan_keys`] are up to [`PAN_KEYS_MAX`] points `(source tick, pan_cq8)` sorted by tick. On SOURCE ticks so a
// trim, slip or split (`..c` gives both halves every point) keeps the curve on the material. [`Clip::pan_at`] is THE pan
// reading: with points it is the curve (held flat before the first and after the last, linear between, rounded) and it
// overrides the static [`Clip::pan_cq8`]; without points it IS `pan_cq8`. `schedule::audio_runs` reads it at each run's two
// edges ([`schedule::Layer::pan_cq8`] / `pan_to`) and breaks a run wherever an automated clip's pan changes.

/// STRIAPANAUTOMATION: the most pan points one clip carries.
pub const PAN_KEYS_MAX: usize = 8;

/// STRIAPANAUTOMATION: a clip's pan points (a fixed-capacity Copy value: `Clip` is Copy). Slots past `n` stay zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanKeys {
    pub n: u8,
    pub pts: [(i64, i8); PAN_KEYS_MAX],
}

impl PanKeys {
    /// No points.
    pub const EMPTY: PanKeys = PanKeys { n: 0, pts: [(0, 0); PAN_KEYS_MAX] };

    /// The points, sorted by source tick.
    pub fn points(&self) -> &[(i64, i8)] {
        &self.pts[..self.n as usize]
    }

    /// The pan at source tick `s` (`None` with no points): held before the first / after the last, linear between, rounded
    /// half away from zero.
    pub fn at(&self, s: i64) -> Option<i8> {
        let p = self.points();
        let (first, last) = (p.first()?, p.last()?);
        if s <= first.0 {
            return Some(first.1);
        }
        if s >= last.0 {
            return Some(last.1);
        }
        let i = p.iter().position(|q| q.0 > s)?;
        let ((s0, p0), (s1, p1)) = (p[i - 1], p[i]);
        let (num, den) = ((p1 as i64 - p0 as i64) * (s - s0), s1 - s0);
        let r = (2 * num + num.signum() * den) / (2 * den);
        Some((p0 as i64 + r).clamp(-128, 127) as i8)
    }

    /// The points with `(s, pan)` set (replacing a point at `s`, else inserted in order); `None` when full.
    pub fn with(&self, s: i64, pan: i8) -> Option<PanKeys> {
        let mut k = *self;
        let n = k.n as usize;
        let same = k.points().iter().position(|q| q.0 == s);
        if let Some(i) = same {
            k.pts[i].1 = pan;
            return Some(k);
        }
        if n >= PAN_KEYS_MAX {
            return None;
        }
        let i = k.points().iter().position(|q| q.0 > s).unwrap_or(n);
        k.pts.copy_within(i..n, i + 1);
        k.pts[i] = (s, pan);
        k.n += 1;
        Some(k)
    }

    /// The points without the one at `s`; `None` when there is no point at `s`.
    pub fn without(&self, s: i64) -> Option<PanKeys> {
        let mut k = *self;
        let n = k.n as usize;
        let i = k.points().iter().position(|q| q.0 == s)?;
        k.pts.copy_within(i + 1..n, i);
        k.pts[n - 1] = (0, 0);
        k.n -= 1;
        Some(k)
    }
}

impl Clip {
    /// STRIAPANAUTOMATION: THE pan reading at timeline tick `t` (an edge may lie past the clip: the curve holds there).
    pub fn pan_at(&self, t: i64) -> i8 {
        self.pan_keys.at(self.key_tick(t)).unwrap_or(self.pan_cq8) // STRIAPANRATE (SR10008): the clip's own clock, its rate and direction (tests/mix.rs tail)
    }
}

impl Timeline {
    /// STRIAPANAUTOMATION: set the pan point at source tick `s` of a clip (`EditError::PanKey` when its points are full).
    pub fn set_pan_key(&self, track: usize, idx: usize, s: i64, pan: i8) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?;
        c.pan_keys = c.pan_keys.with(s, pan).ok_or(EditError::PanKey)?;
        tl.validate()?;
        Ok(tl)
    }
    /// STRIAPANAUTOMATION: clear the pan point at source tick `s` of a clip (`EditError::PanKey` when there is none).
    pub fn clear_pan_key(&self, track: usize, idx: usize, s: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let c = clip_mut(&mut tl, track, idx)?;
        c.pan_keys = c.pan_keys.without(s).ok_or(EditError::PanKey)?;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAGAINENVELOPE (LEDGER SR9047): a clip's gain keyframes on its source ticks (named tail block) ----
// A clip carries up to [`GAIN_ENV_MAX`] points `(source tick, centi-dB offset)`, ticks strictly increasing, each offset in
// `GAIN_MIN_CDB..=GAIN_MAX_CDB`. The heard gain at source tick `s` is `gain_cdb + gain_env.at(s)` (plus the track's):
// linear in centi-dB between two points, held before the first and after the last, 0 when empty. The points sit on
// SOURCE ticks so a split, trim or move (update syntax copies the field) keeps them on the same audio. A fixed array keeps
// `Clip` `Copy`; the fields are private so the invariant lives in [`GainEnv::with`] / [`GainEnv::without`].

/// STRIAGAINENVELOPE (SR9047): the most points one clip's envelope holds.
pub const GAIN_ENV_MAX: usize = 8;

/// STRIAGAINENVELOPE (SR9047): a clip's gain envelope (see the block comment).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GainEnv {
    n: u8,
    pts: [(i64, i32); GAIN_ENV_MAX],
    curve: Curve, // STRIAGAINENVCURVE (SR9083): the segments' shape (Linear when empty; `curve()` / `curved()`)
}

impl GainEnv {
    /// No point: the flat gain.
    pub const EMPTY: GainEnv = GainEnv { n: 0, pts: [(0, 0); GAIN_ENV_MAX], curve: Curve::Linear };
    /// The points, in tick order.
    pub fn points(&self) -> &[(i64, i32)] {
        &self.pts[..self.n as usize]
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    /// The same envelope with a point at source tick `src_t` of `cdb` (the point already there takes the value). Refused:
    /// `Negative` for a negative tick, `Gain` for an offset out of range or a full envelope.
    pub fn with(self, src_t: i64, cdb: i32) -> Result<GainEnv, EditError> {
        if src_t < 0 {
            return Err(EditError::Negative);
        }
        if !(GAIN_MIN_CDB..=GAIN_MAX_CDB).contains(&cdb) {
            return Err(EditError::Gain);
        }
        let mut e = self;
        let n = e.n as usize;
        let i = e.pts[..n].iter().position(|p| p.0 >= src_t).unwrap_or(n);
        if i < n && e.pts[i].0 == src_t {
            e.pts[i].1 = cdb;
            return Ok(e);
        }
        if n == GAIN_ENV_MAX {
            return Err(EditError::Gain);
        }
        let mut j = n;
        while j > i {
            e.pts[j] = e.pts[j - 1];
            j -= 1;
        }
        e.pts[i] = (src_t, cdb);
        e.n += 1;
        Ok(e)
    }
    /// The same envelope without its point at source tick `src_t`; `Gain` when no point sits there.
    pub fn without(self, src_t: i64) -> Result<GainEnv, EditError> {
        let n = self.n as usize;
        let i = self.pts[..n].iter().position(|p| p.0 == src_t).ok_or(EditError::Gain)?;
        let mut e = self;
        for j in i..n - 1 {
            e.pts[j] = e.pts[j + 1];
        }
        e.pts[n - 1] = (0, 0);
        e.n -= 1; if e.n == 0 { e.curve = Curve::Linear; } // STRIAGAINENVCURVE (SR9083): no point is always linear
        Ok(e)
    }
    /// The offset (centi-dB) at source tick `src_t`: linear between points (truncating toward zero), held at both ends,
    /// 0 when empty.
    pub fn at(&self, src_t: i64) -> i32 {
        let p = self.points();
        let (Some(first), Some(last)) = (p.first(), p.last()) else { return 0 };
        if src_t <= first.0 {
            return first.1;
        }
        if src_t >= last.0 {
            return last.1;
        }
        let i = p.iter().rposition(|q| q.0 <= src_t).unwrap_or(0);
        let ((s0, v0), (s1, v1)) = (p[i], p[i + 1]);
        self.seg_at(v0, v1, src_t - s0, s1 - s0) // STRIAGAINENVCURVE (SR9083): the segment through the envelope's curve (file tail)
    }
    /// The largest offset (0 when empty).
    pub fn peak(&self) -> i32 {
        self.points().iter().map(|p| p.1).max().unwrap_or(0)
    }
    /// True when source tick `src_t` lies in a RAMPING segment: between two neighbouring points of different value
    /// (from the first's tick, up to but not including the second's).
    pub fn ramps(&self, src_t: i64) -> bool {
        self.points().windows(2).any(|w| w[0].0 <= src_t && src_t < w[1].0 && w[0].1 != w[1].1)
    }
}

impl Clip {
}

impl Timeline {
    /// STRIAGAINENVELOPE (SR9047): set a clip's gain envelope.
    pub fn set_gain_env(&self, track: usize, idx: usize, env: GainEnv) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.gain_env = env;
        tl.validate()?;
        Ok(tl)
    }
}

#[cfg(test)]
mod striagainenvelope_tests {
    use super::*;

    /// M3: points insert sorted, a point at the same tick takes the new value, removal and refusals by name; `at` is
    /// linear in cdB between points and held at both ends; `peak` / `ramps`; a new clip's envelope is empty.
    #[test]
    fn striagainenvelope_points_and_value() {
        assert!(Clip::new(SourceId(0), 0, 10, 0).gain_env.is_empty());
        assert_eq!(GainEnv::default(), GainEnv::EMPTY);
        let e = GainEnv::EMPTY.with(20, 0).unwrap().with(10, -600).unwrap();
        assert_eq!(e.points(), &[(10, -600), (20, 0)]);
        assert_eq!((e.at(0), e.at(10), e.at(15), e.at(20), e.at(99)), (-600, -600, -300, 0, 0));
        assert_eq!(e.peak(), 0);
        assert!(!e.ramps(9) && e.ramps(10) && e.ramps(19) && !e.ramps(20));
        let e2 = e.with(20, -600).unwrap();
        assert_eq!((e2.points(), e2.peak(), e2.ramps(15)), (&[(10, -600), (20, -600)][..], -600, false));
        assert_eq!(e.without(10).unwrap().points(), &[(20, 0)]);
        assert_eq!(e.without(11), Err(EditError::Gain));
        assert_eq!(e.with(-1, 0), Err(EditError::Negative));
        assert_eq!(e.with(5, GAIN_MAX_CDB + 1), Err(EditError::Gain));
        let mut full = GainEnv::EMPTY;
        for k in 0..GAIN_ENV_MAX as i64 {
            full = full.with(k, 0).unwrap();
        }
        assert_eq!(full.with(99, 0), Err(EditError::Gain));
        assert!(full.with(3, -100).is_ok(), "a full envelope still moves a point it has");
        assert_eq!(GainEnv::EMPTY.at(5), 0);
    }

    /// M3: set_gain_env sets one clip and a split keeps the points on both halves (source ticks).
    #[test]
    fn striagainenvelope_set_and_split() {
        let mut tl = Timeline::new(25);
        let s = tl.add_source("A", 50);
        let a = tl.add_track(Kind::Audio);
        tl.tracks[a].clips.push(Clip::new(s, 0, 20, 0));
        let e = GainEnv::EMPTY.with(5, -600).unwrap();
        let tl = tl.set_gain_env(a, 0, e).unwrap();
        assert_eq!(tl.tracks[a].clips[0].gain_env, e);
        assert_eq!(tl.set_gain_env(a, 3, e), Err(EditError::NoClip));
        let sp = tl.split(a, 10).unwrap();
        assert!(sp.tracks[a].clips.iter().all(|c| c.gain_env == e));
    }
}
// ---- STRIAXFORMKEYSNAV (LEDGER SR9069): the timeline ticks a keyed clip shows its points at (named tail block) ----
// A clip's placement points sit on SOURCE ticks ([`XKeys`]); [`Clip::point_tick`] maps one back to the timeline (the
// inverse of [`Clip::key_tick`]: [`Clip::key_at`], rated and reversed since SR10018) and [`Clip::point_ticks`] yields only the points the clip SHOWS (a trim can leave
// a point outside the span). Read by the editor's `pip prev` / `pip next`, `point prev` / `point next` (SR10094) and the painter's key marks.
impl Clip {
    /// The timeline tick source tick `src_t` shows at on this clip (the first tick that shows it, [`Clip::key_at`]).
    pub fn point_tick(&self, src_t: i64) -> i64 {
        self.key_at(src_t) // STRIAXKEYSRATE (SR10018): the one inverse, rated and reversed (tests/ops.rs tail)
    }
    /// The timeline ticks of the points this clip shows, in the points' order (descending on a reversed clip).
    pub fn point_ticks(&self) -> impl Iterator<Item = i64> + '_ {
        self.xkeys.iter().map(move |p| self.point_tick(p.0)).filter(move |&t| self.covers(t))
    }
}
// ---- STRIAKSEQ (LEDGER SR9065): the image-sequence reel's shared rules (named tail block) ----
/// STRIAKSEQ (LEDGER SR9065): the sequence reel's formats, file names, the Player's reel directory and the upright decode.
pub mod seq;
// ---- STRIAXFORMKEYSEASE (LEDGER SR9070): the placement points' per-clip ease (named tail block) ----
// A keyed clip carries ONE [`Ease`] (SR679's curve, exact integer rationals) applied by [`XKeys::at`] between every two
// points; Linear (the default, no EDL line) keeps SR9049's exact arithmetic. A non-linear curve reads the segment's
// position quantized to 1/`XEASE_Q` before [`Ease::apply`], so no i64 overflows however far apart the points are; the
// result still goes through the one clamp [`Xform::clamped`]. No points carry no ease ([`XKeys::ok`]). The EDL's
// `* UNA XEASE` line (edl.rs), the editor's `pip ease` words (editor.rs).

/// The steps a non-linear ease reads a segment's position in (den^3 = 2^36 inside `Ease::apply`).
const XEASE_Q: i64 = 4096;

impl XKeys {
    /// The curve between the points ([`Ease::Linear`] when none).
    pub fn ease(&self) -> Ease {
        self.ease
    }
    /// The same points with the curve `e`; `None` when there are no points to ease.
    pub fn eased(self, e: Ease) -> Option<XKeys> {
        (self.n > 0).then_some(XKeys { ease: e, ..self })
    }
    /// The eased weight of `num / den` along one segment (`0 <= num < den`): exact when Linear.
    fn seg_frac(&self, num: i64, den: i64) -> schedule::Frac {
        match self.ease {
            Ease::Linear => schedule::Frac { num, den },
            e => e.apply(schedule::Frac { num: num * XEASE_Q / den, den: XEASE_Q }),
        }

    }
}
// ---- STRIACHAPTERSMP4 (LEDGER SR9076): the in-range markers and their chapter starts (named tail block) ----
// THE in-range rule of an export's chapters (`span.start <= at < span.end`, tick order), read by SR9046's ffmetadata
// `chapters` and by `chapter_starts`, the (start ns from the range start, title) list the MP4's `chpl` carries.

impl Timeline {
    /// The markers with `span.start <= at < span.end`, in tick order.
    pub fn markers_in(&self, span: &core::ops::Range<i64>) -> Vec<&Marker> {
        self.markers.iter().filter(|m| m.at >= span.start && m.at < span.end).collect()
    }

    /// The markers inside `span` as (start in ns from `span.start` by `Timebase::to_ns`, name, a ranged marker's end ns): an export's chapters.
    pub fn chapter_starts(&self, span: core::ops::Range<i64>) -> Vec<(i64, String, Option<i64>)> {
        self.markers_in(&span).into_iter().map(|m| (self.tb.to_ns(m.at - span.start), m.name.clone(), self.chapter_end(m, &span))).collect() // STRIACHAPTERSMKV (SR9096): the ranged marker's end, Matroska's ChapterTimeEnd (file tail)
    }
}

#[cfg(test)]
mod striachaptersmp4_tests {
    use super::*;

    /// STRIACHAPTERSMP4 M3: SR9046's fixture; only in-range markers, ns from the range start at 25 fps; none: empty.
    #[test]
    fn striachaptersmp4_chapter_starts() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        let t = tl.mark(5, "Intro").unwrap().mark(12, "Act=1; #2").unwrap().mark(20, "End").unwrap().range_marker(20, 30).unwrap();
        assert_eq!(t.chapter_starts(10..30), alloc::vec![(80_000_000, String::from("Act=1; #2"), None), (400_000_000, String::from("End"), Some(800_000_000))]); // STRIACHAPTERSMKV (SR9096): the ranged End ends at the range end
        assert_eq!(t.markers_in(&(0..t.end())).len(), 3);
        assert!(t.chapter_starts(21..30).is_empty());
        assert!(Timeline::new(25).chapter_starts(0..10).is_empty());
    }
}

// ---- STRIASPEEDREVERSE (LEDGER SR9067): a clip plays backwards — the descending src_at, the refusals by name, set_reverse (named tail block) ----
// A reversed clip (`reverse`, default false: every forward timeline is unchanged) shows its source window `src_in..src_out`
// backwards at its `rate_q16`: timeline tick `t` shows `src_out - 1 - floor((t - at) * rate / 0x1_0000)`, so tick `at` shows
// the LAST source tick and `end() - 1` a tick >= `src_in` (`len` is the ceiling). `len` is unchanged. The schedule needs no
// arm: its continuity (`src_at(t + 1)`) holds on a descending clip, so a reversed clip seeks once and its run continues
// backwards (the host's `vid_back` / `take_reversed` serve that). What a reversed clip does not support yet is refused
// `Rate` by name (since SR9094 / SR9152 lifted; an off-grid cut or follow is `OffGrid` since SR9848) (NLE-REVERSE-EDIT BUILT by SR9094, NLE-REVERSE-HANDLE BUILT by SR9130): a cut through it (`cut_clean`: `split`, `place`), a
// slide's butted follow (`slide_follows_rated`), and the editor's trims (`EditorState::trim` / `ripple_trim`). Its outgoing
// handle runs below `src_in` at its rate (`Clip::handle_at`: STRIAREVERSEHANDLE SR9130 at 1x, STRIAREVERSERATE SR9152 at
// any rate), so no handle is refused for being reversed.

/// STRIASPEEDREVERSE: the source tick a reversed clip `c` shows at timeline tick `t`.
fn reverse_src_at(c: &Clip, t: i64) -> i64 {
    c.src_out - 1 - scale_q16(t - c.at, eff_rate(c.rate_q16))
}

/// STRIASPEEDREVERSE: clip `idx` of `t` has a butted neighbour (previous ending at its start, next starting at its end) that
/// is reversed; STRIAREVERSEEDIT (SR9094): and, followed by `delta` through `cut_halves` (the previous one's END shows its
/// `src_in`, the next one's START its `src_out`), that neighbour does not land exactly (never at 1x).
fn reverse_butted(t: &Track, idx: usize, delta: i64) -> bool {
    let Some(c) = t.clips.get(idx) else { return false };
    let (cin, cout) = (c.at.saturating_add(delta), c.end().saturating_add(delta));
    idx.checked_sub(1).and_then(|i| t.clips.get(i)).is_some_and(|p| p.end() == c.at && p.reverse && cut_halves(p, cin).0.end() != cin)
        || t.clips.get(idx + 1).is_some_and(|n| n.at == c.end() && n.reverse && cut_halves(n, cout).1.end() != n.end())
}

impl Clip {
    /// STRIASPEEDREVERSE: the same clip played backwards (`true`) or forwards (`false`).
    pub fn reversed(self, reverse: bool) -> Clip {
        Clip { reverse, ..self }
    }
}

impl Timeline {
    /// STRIASPEEDREVERSE: clip `idx` of `track` played backwards (`true`) or forwards; its `at`, window, rate and length stay.
    /// Refused by name: `NoTrack` / `NoClip`; `Handle` when its outgoing handle would leave the source (`validate`).
    pub fn set_reverse(&self, track: usize, idx: usize, reverse: bool) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.reverse = reverse;
        tl.validate()?;
        Ok(tl)
    }
}

#[cfg(test)]
mod striaspeedreverse_tests {
    extern crate std;
    use super::*;
    use crate::editor::{Edge, EditorState};

    /// V1 on source A (50): `clips` laid as given.
    fn tl(clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = clips;
        tl
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    fn src_ats(c: &Clip) -> Vec<i64> {
        (c.at..c.end()).map(|t| c.src_at(t)).collect()
    }

    #[test]
    fn striaspeedreverse_src_at_descends_at_every_rate_and_len_stays() {
        assert!(!a(10, 15, 0).reverse, "a new clip plays forward");
        let one = a(10, 15, 3).reversed(true);
        assert_eq!((one.len(), src_ats(&one)), (5, alloc::vec![14, 13, 12, 11, 10]));
        let two = a(10, 20, 0).at_rate(0x2_0000).reversed(true);
        assert_eq!((two.len(), src_ats(&two)), (5, alloc::vec![19, 17, 15, 13, 11]));
        let half = a(10, 13, 0).at_rate(0x8000).reversed(true);
        assert_eq!((half.len(), src_ats(&half)), (6, alloc::vec![12, 12, 11, 11, 10, 10]));
        let odd = a(0, 10, 0).at_rate(0x3_0000).reversed(true);
        assert!(src_ats(&odd).iter().all(|&s| (0..10).contains(&s)), "{:?}", src_ats(&odd));
        assert_eq!(a(10, 15, 3).reversed(true).reversed(false), a(10, 15, 3));
        std::println!("striaspeedreverse: 1x 10..15 -> {:?}; 2x 10..20 -> {:?}; 0.5x 10..13 -> {:?}", src_ats(&one), src_ats(&two), src_ats(&half));
    }

    #[test]
    fn striaspeedreverse_handles_cuts_and_slides_refused_by_name() {
        let base = tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]);
        let rev = base.set_reverse(0, 0, true).unwrap();
        assert!(rev.tracks[0].clips[0].reverse);
        assert_eq!(rev.validate(), Ok(()));
        let x = base.add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        assert_eq!(x.set_reverse(0, 0, true), Err(EditError::Handle), "a reversed outgoing of a dissolve: no room below src_in 0 (STRIAREVERSEHANDLE SR9130: was Rate)");
        assert!(x.set_reverse(0, 1, true).is_ok(), "a reversed INCOMING has no handle");
        let blk = tl(alloc::vec![a(0, 10, 0)]).add_transition_to_black(0, 10, TransitionKind::Dissolve, 2).unwrap();
        assert_eq!(blk.set_reverse(0, 0, true), Err(EditError::Handle), "a reversed outgoing to black: no room below src_in 0 (STRIAREVERSEHANDLE SR9130: was Rate)");
        assert_eq!(rev.split(0, 5).map(|s| s.tracks[0].clips.len()), Ok(3), "a reversed clip cuts (STRIAREVERSEEDIT SR9094; was Err(Rate))");
        assert!(rev.place(0, a(40, 42, 4), Mode::Overwrite).is_ok(), "STRIAREVERSEEDIT (SR9094): was Err(Rate)");
        assert_eq!(rev.slide(0, 1, 1), Err(EditError::OutOfSource), "the reversed p would need src_in -1 (STRIAREVERSEEDIT SR9094; was Err(Rate))");
        assert_eq!(base.split(0, 5).map(|s| s.tracks[0].clips.len()), Ok(3), "a forward clip still cuts");
        assert_eq!(base.set_reverse(3, 0, true), Err(EditError::NoTrack));
        assert_eq!(base.set_reverse(0, 9, true), Err(EditError::NoClip));
        std::println!("striaspeedreverse: dissolve / to-black outgoing, split, overwrite, slide -> {}", EditError::Rate);
    }

    #[test]
    fn striaspeedreverse_audio_crossfade_outgoing_refused() {
        let mut t = Timeline::new(25);
        t.add_source("A", 50);
        let at = t.add_track(Kind::Audio);
        t.tracks[at].clips = alloc::vec![a(0, 10, 0), a(20, 30, 10)];
        let x = t.add_audio_xfade(at, 10, 2, Curve::Linear).unwrap();
        assert_eq!(x.set_reverse(at, 0, true), Err(EditError::Handle), "the crossfade's under layer would run below src_in 0 (STRIAREVERSEHANDLE SR9130: was Rate)");
        assert!(t.set_reverse(at, 0, true).is_ok(), "a plain audio cut");
    }

    #[test]
    fn striaspeedreverse_editor_word_is_one_undo_step_and_trims_refuse() {
        let base = tl(alloc::vec![a(0, 10, 0), a(20, 30, 10)]);
        let mut st = EditorState::new(base.clone());
        assert_eq!(st.verb("reverse"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); assert!(st.undo());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("reverse"), Some(Ok(())));
        assert_eq!((st.selected().map(|c| c.reverse), st.undo_depth()), (Some(true), 1));
        assert_eq!(st.verb("["), Some(Err(EditError::Negative)), "STRIAREVERSEEDIT (SR9094): `[` grows the head to -1 (was Err(Rate))");
        assert_eq!(st.undo_depth(), 1, "refusals push nothing");
        assert_eq!(st.trim(Edge::Out, -1), Ok(()), "STRIAREVERSEEDIT (SR9094): was Err(Rate)");
        assert_eq!(st.ripple_trim(Edge::In, 1), Ok(()), "STRIAREVERSEEDIT (SR9094): was Err(Rate)");
        assert_eq!(st.undo_depth(), 3);
        assert!(st.undo() && st.undo(), "STRIAREVERSEEDIT (SR9094): back to the reversed timeline");
        assert_eq!(st.verb("reverse"), Some(Ok(())));
        assert_eq!((st.timeline.clone(), st.undo_depth()), (base.clone(), 2), "toggled back");
        assert!(st.undo());
        assert!(st.selected().unwrap().reverse, "undo restores the reversed timeline");
        std::println!("striaspeedreverse: `reverse` toggles in one commit each; `[` on a reversed clip -> {}", EditError::Rate);
    }
}

// ---- STRIAGAINENVCURVE (LEDGER SR9083): the gain envelope's segment curve (named tail block) ----
// A clip's envelope carries ONE [`Curve`] for all its segments. `Linear` (the default, written as nothing) is linear in
// centi-dB between two points, today's exact integer formula. `EqualPower` takes the segment's phase through THE crossfade
// ramp curve ([`crate::schedule::xfade_weight`], the quarter-wave table), in either direction: `v0 + (v1 - v0) * w(p)`.
// An envelope with no point is always `Linear` (`without` of the last point resets it; `curved` leaves an empty one as
// it is), so `is_empty` still means the default. `curve()` / `curved()` are the only way to the field.

impl GainEnv {
    /// STRIAGAINENVCURVE (SR9083): the segments' curve.
    pub fn curve(&self) -> Curve {
        self.curve
    }
    /// STRIAGAINENVCURVE (SR9083): the same envelope with curve `c` (an empty envelope comes back unchanged: linear).
    pub fn curved(self, c: Curve) -> GainEnv {
        if self.is_empty() {
            return self;
        }
        GainEnv { curve: c, ..self }
    }
    /// The value `k` ticks into a segment of `len` ticks (`len > 0`) from `v0` to `v1`, through the curve.
    fn seg_at(&self, v0: i32, v1: i32, k: i64, len: i64) -> i32 {
        match self.curve {
            Curve::Linear => (v0 as i64 + (v1 - v0) as i64 * k / len) as i32,
            Curve::EqualPower => {
                let one = crate::schedule::ENV_ONE as i64;
                let w = crate::schedule::xfade_weight(Curve::EqualPower, (k.clamp(0, len) * one / len) as u32) as i64;
                (v0 as i64 + (v1 - v0) as i64 * w / one) as i32
            }
        }
    }
}

#[cfg(test)]
mod striagainenvcurve_tests {
    use super::*;

    /// M3: linear is unchanged; equal-power is the quarter sine of the phase (mid of -600..0 = -600 + 600 * 46341 / 65536
    /// = -176), the ends are the points; an empty envelope stays linear; removing the last point resets the curve.
    #[test]
    fn striagainenvcurve_value() {
        let e = GainEnv::EMPTY.with(10, -600).unwrap().with(20, 0).unwrap();
        assert_eq!((e.curve(), e.at(15)), (Curve::Linear, -300));
        let q = e.curved(Curve::EqualPower);
        assert_eq!((q.curve(), q.at(10), q.at(15), q.at(20), q.at(5), q.at(25)), (Curve::EqualPower, -600, -176, 0, -600, 0));
        let d = GainEnv::EMPTY.with(10, 0).unwrap().with(20, -600).unwrap().curved(Curve::EqualPower);
        assert_eq!(d.at(15), -424, "falling: the same phase weight");
        assert!(q.at(12) > e.at(12), "faster start than linear");
        assert_eq!(GainEnv::EMPTY.curved(Curve::EqualPower), GainEnv::EMPTY);
        assert_eq!(GainEnv::default(), GainEnv::EMPTY);
        let one = q.without(10).unwrap();
        assert_eq!(one.curve(), Curve::EqualPower, "one point left keeps the curve");
        assert_eq!(one.without(20).unwrap(), GainEnv::EMPTY);
        assert_ne!(q, e);
    }
}
// ---- STRIACHAPTERSMKV (LEDGER SR9096): a chapter's end and chapters laid back as markers (named tail block) ----
// A ranged marker's chapter ends where SR9046's ffmetadata ends it (`min(at + len, span.end)`, ns from the range start);
// a point marker carries no end (the next chapter's start is the reader's). A media file's chapters ((start ns, title),
// demux_core `facts::chapters_of`) come back as point markers through `mark`, ticks by `Timebase::from_ns`.

impl Timeline {
    /// The end in ns from `span.start` of marker `m`'s chapter when it is a ranged marker (`len > 0`), else None.
    pub fn chapter_end(&self, m: &Marker, span: &core::ops::Range<i64>) -> Option<i64> {
        (m.len > 0).then(|| self.tb.to_ns(m.at.saturating_add(m.len).min(span.end) - span.start))
    }

    /// The timeline with a point marker per chapter of `ch` ((start ns, title)) at tick `tb.from_ns(start)`; a chapter
    /// `mark` refuses (a negative tick, a tick already marked) is skipped, so the first at a tick wins. STRIACHAPTERSRANGE (SR9121): a chapter with an end after its start becomes a ranged marker.
    pub fn with_chapters(&self, ch: &[(i64, String, Option<i64>)]) -> Timeline {
        let mut tl = self.clone();
        for (ns, name, end) in ch {
            if let Ok(t) = tl.mark(self.tb.from_ns(*ns), name) {
                tl = t.with_chapter_len(self.tb.from_ns(*ns), self.tb.from_ns(end.unwrap_or(*ns))); // STRIACHAPTERSRANGE (SR9121): the read-back end as `Marker.len` (file tail)
            }
        }
        tl
    }
}

#[cfg(test)]
mod striachaptersmkv_tests {
    use super::*;

    /// STRIACHAPTERSMKV M3: chapters at 25 fps land on ticks (80 ms -> 2, 400 ms -> 10); a second chapter at a taken
    /// tick and a negative one are skipped; no chapters = the same timeline; a ranged marker's end is clamped to the span.
    #[test]
    fn striachaptersmkv_with_chapters() {
        let tl = Timeline::new(25);
        let ch = alloc::vec![(80_000_000, String::from("Act 1"), None), (400_000_000, String::from("End"), None), (401_000_000, String::from("Dup"), None), (-40_000_000, String::from("Neg"), None)]; // STRIACHAPTERSRANGE (SR9121): the triple
        let t = tl.with_chapters(&ch);
        assert_eq!(t.markers.iter().map(|m| (m.at, m.name.as_str(), m.len)).collect::<Vec<_>>(), alloc::vec![(2, "Act 1", 0), (10, "End", 0)]);
        assert_eq!(tl.with_chapters(&[]), tl);
        let r = tl.mark(20, "R").unwrap().range_marker(20, 30).unwrap();
        assert_eq!(r.chapter_end(&r.markers[0], &(10..30)), Some(800_000_000));
        assert_eq!(r.chapter_end(&r.markers[0], &(10..100)), Some(1_600_000_000));
        let p = tl.mark(20, "P").unwrap();
        assert_eq!(p.chapter_end(&p.markers[0], &(10..30)), None);
    }
}
// ---- STRIAREVERSEEDIT (LEDGER SR9094): cut, trim and slide-follow work on a reversed clip (named tail block) ----
// A reversed clip shows its `src_out` side at its timeline START and its `src_in` side at its END (SR9067's descending
// `src_at`). THE cut `cut_halves` cuts either direction: the head keeps the high source ticks on a reversed clip (forward:
// exactly the old `src_at(at)` halves), so `split_at`, `cut_clean` (`split`, `place`) and `slide`'s reversed follow all read
// it. A trim moves one source edge and the timeline edge that SHOWS it (`trimmed_at`): forward `trim_in` keeps the end and
// `trim_out` the start, as before; reversed, the anchors flip, so every untouched tick keeps its frame. `moved_cut` keys a
// cut on the source tick it sees (`head_edge` / `tail_edge`). The editor names the TIMELINE edge on a reversed selection
// (editor.rs tail `timeline_edge`). Still refused by name: a cut or follow off a rated clip's frame grid (`OffGrid` since SR9848); a reversed
// outgoing of a handle is not refused (NLE-REVERSE-HANDLE BUILT by SR9130; `validate_reverse` gone since SR9152).

/// STRIAREVERSEEDIT: clip `c` cut at timeline tick `at` (head keeps `at`, the tail starts at `at`), either direction; `at`
/// may lie past an edge (a slide's follow). `k = floor((at - c.at) * rate)` source ticks go to the head: forward the head
/// is `src_in..src_in + k`, reversed `src_out - k..src_out`.
fn cut_halves(c: &Clip, at: i64) -> (Clip, Clip) {
    let k = scale_q16(at - c.at, eff_rate(c.rate_q16));
    if c.reverse {
        (Clip { src_in: c.src_out - k, ..*c }, Clip { src_out: c.src_out - k, at, ..*c })
    } else {
        (Clip { src_out: c.src_in + k, ..*c }, Clip { src_in: c.src_in + k, at, ..*c })
    }
}

/// STRIAREVERSEEDIT: the start `c` has once trimmed to `now`'s window: when the source edge SHOWN at the clip's start moved
/// (forward `src_in`, reversed `src_out`) the end stays, else the start stays.
fn trimmed_at(c: &Clip, now: &Clip) -> i64 {
    let head_moved = if c.reverse { now.src_out != c.src_out } else { now.src_in != c.src_in };
    if head_moved { c.end() - now.len() } else { c.at }
}

/// STRIAREVERSEEDIT: the source edge a cut at `c`'s start sees (forward `src_in`, reversed `src_out`), with its direction.
fn head_edge(c: &Clip) -> (bool, i64) {
    (c.reverse, if c.reverse { c.src_out } else { c.src_in })
}

/// STRIAREVERSEEDIT: the source edge a cut at `c`'s end sees (forward `src_out`, reversed `src_in`), with its direction.
fn tail_edge(c: &Clip) -> (bool, i64) {
    (c.reverse, if c.reverse { c.src_in } else { c.src_out })
}

#[cfg(test)]
mod striareverseedit_tests {
    extern crate std;
    use super::*;
    use crate::editor::{Edge, EditorState};

    /// V1 on source A (60): `clips` laid as given.
    fn tl(clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 60);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = clips;
        tl
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    fn r(src_in: i64, src_out: i64, at: i64) -> Clip {
        a(src_in, src_out, at).reversed(true)
    }

    /// The source tick each timeline tick of `t0..t1` on track 0 shows (None: no clip).
    fn shown(tl: &Timeline, t0: i64, t1: i64) -> Vec<Option<i64>> {
        (t0..t1).map(|t| tl.tracks[0].clips.iter().find(|c| c.covers(t)).map(|c| c.src_at(t))).collect()
    }

    #[test]
    fn striareverseedit_split_and_overwrite_cut_a_reversed_clip() {
        let one = tl(alloc::vec![r(10, 20, 0)]);
        let s = one.split(0, 4).unwrap();
        assert_eq!(s.tracks[0].clips, alloc::vec![r(16, 20, 0), r(10, 16, 4)], "the head keeps the high ticks");
        assert_eq!(shown(&s, 0, 10), shown(&one, 0, 10));
        let two = tl(alloc::vec![r(10, 30, 0).at_rate(0x2_0000)]);
        let s2 = two.split(0, 4).unwrap();
        assert_eq!(s2.tracks[0].clips, alloc::vec![r(22, 30, 0).at_rate(0x2_0000), r(10, 22, 4).at_rate(0x2_0000)]);
        assert_eq!(shown(&s2, 0, 10), shown(&two, 0, 10));
        let odd = tl(alloc::vec![r(0, 9, 0).at_rate(0x1_8000)]);
        assert_eq!(odd.split(0, 1), Err(EditError::OffGrid), "off a 1.5x frame grid stays refused by name"); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
        let ow = tl(alloc::vec![r(10, 20, 0), a(30, 40, 10)]).place(0, a(40, 42, 4), Mode::Overwrite).unwrap();
        assert_eq!(ow.tracks[0].clips, alloc::vec![r(16, 20, 0), a(40, 42, 4), r(10, 14, 6), a(30, 40, 10)]);
        assert_eq!(shown(&ow, 6, 10), shown(&tl(alloc::vec![r(10, 20, 0)]), 6, 10), "the carved tail keeps its frames");
        std::println!("striareverseedit: split R[10,20)@0 at 4 -> {:?}", s.tracks[0].clips);
    }

    #[test]
    fn striareverseedit_trims_anchor_the_edge_showing_the_moved_source_edge() {
        let one = tl(alloc::vec![r(10, 20, 0)]);
        let out = one.trim_out(0, 0, 18).unwrap();
        assert_eq!(out.tracks[0].clips[0], r(10, 18, 2), "src_out shows at the start: the end stays");
        assert_eq!(shown(&out, 2, 10), shown(&one, 2, 10));
        let inn = one.trim_in(0, 0, 12).unwrap();
        assert_eq!(inn.tracks[0].clips[0], r(12, 20, 0), "src_in shows at the end: the start stays");
        assert_eq!(shown(&inn, 0, 8), shown(&one, 0, 8));
        let fwd = tl(alloc::vec![a(10, 20, 0)]);
        assert_eq!(fwd.trim_in(0, 0, 12).unwrap().tracks[0].clips[0], a(12, 20, 2), "forward unchanged");
        assert_eq!(fwd.trim_out(0, 0, 18).unwrap().tracks[0].clips[0], a(10, 18, 0), "forward unchanged");
    }

    #[test]
    fn striareverseedit_slide_follows_a_reversed_neighbour() {
        let base = tl(alloc::vec![r(10, 20, 0), a(30, 35, 10), r(40, 50, 15)]);
        let s = base.slide(0, 1, 2).unwrap();
        assert_eq!(s.tracks[0].clips, alloc::vec![r(8, 20, 0), a(30, 35, 12), r(40, 48, 17)]);
        assert_eq!(shown(&s, 0, 10), shown(&base, 0, 10), "the reversed p keeps its frames");
        assert_eq!(shown(&s, 17, 25), shown(&base, 17, 25), "the reversed n keeps its frames");
        assert_eq!(base.slide(0, 1, 11), Err(EditError::OutOfSource), "p would need src_in -1");
    }

    #[test]
    fn striareverseedit_transition_onto_a_reversed_incoming_survives_its_tail_trim() {
        let x = tl(alloc::vec![a(0, 10, 0), a(30, 40, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 2).unwrap();
        let x = x.set_reverse(0, 1, true).unwrap();
        let t = x.trim_in(0, 1, 32).unwrap();
        assert_eq!((t.tracks[0].clips[1], t.tracks[0].transitions[0].at), (r(32, 40, 10), 10), "the cut at its head is kept");
    }

    #[test]
    fn striareverseedit_editor_edges_name_the_timeline_edge() {
        let mut st = EditorState::new(tl(alloc::vec![r(10, 20, 0)]));
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("]"), Some(Ok(())));
        assert_eq!(st.selected(), Some(r(10, 19, 1)), "`]` moves the start right");
        assert_eq!(st.verb("}"), Some(Ok(())));
        assert_eq!(st.selected(), Some(r(9, 19, 1)), "`}}` moves the end right");
        st.seek(3);
        assert_eq!(st.verb("mark-in"), Some(Ok(())));
        assert_eq!(st.selected(), Some(r(9, 17, 3)), "mark-in: the start at the playhead, its frame kept");
        st.seek(9);
        assert_eq!(st.verb("mark-out"), Some(Ok(())));
        assert_eq!(st.selected(), Some(r(11, 17, 3)), "mark-out: the end at the playhead");
        assert_eq!(st.trim_by_ticks(Edge::In, -1), Ok(()));
        assert_eq!(st.selected(), Some(r(11, 18, 2)), "the drag's in edge lands under the pointer");
        assert_eq!(st.trim_by_ticks(Edge::Out, 1), Ok(()));
        assert_eq!(st.selected(), Some(r(10, 18, 2)), "the drag's out edge lands under the pointer");
        assert_eq!(st.verb("rtrim in 1"), Some(Ok(())));
        assert_eq!(st.selected(), Some(r(10, 17, 2)), "rtrim in: the head shortens, the start stays");
        assert_eq!(st.undo_depth(), 7, "one undo step each");
        std::println!("striareverseedit: ] }} mark-in mark-out drag drag rtrim on R[10,20)@0 -> {:?}", st.selected());
    }
}
// ---- STRIAHANDLEFIT (LEDGER SR9117): a step's reel fit, lifted from stria nle.rs (named tail block) ----
// The size policy a video step places its frame by: both faces call it (stria nle.rs `reel_fit`, the kernel Player's
// mix fit in vplay.rs `edl_mix`), so the Adopt-in-a-mix rule lives once. Sibling SR9010 lifts the same fn under the
// same name and body: the fold keeps one.

impl Timeline {
}
// ---- STRIACHAPTERSRANGE (LEDGER SR9121): a read-back chapter end as a ranged marker (named tail block) ----
// NLE-CHAPTERS-RANGE-PROBE: a chapter read back with an end (Matroska ChapterTimeEnd, demux_core `facts::chapters_of`)
// becomes a ranged marker through the one `range_marker` (`Marker.len` = end tick - start tick); an end at or before its
// start, or none (an MP4 `chpl`), leaves the point marker. A QuickTime text chapter track is owed (NLE-CHAPTERS-QT).

impl Timeline {
    /// The timeline with the marker at tick `at` spanning to tick `end` when `end > at`; otherwise (or when
    /// `range_marker` refuses) the timeline unchanged.
    fn with_chapter_len(self, at: i64, end: i64) -> Timeline {
        if end > at {
            if let Some(t) = self.range_marker(at, end - at) {
                return t;
            }
        }
        self
    }
}

#[cfg(test)]
mod striachaptersrange_tests {
    use super::*;

    /// STRIACHAPTERSRANGE M3: at 25 fps a chapter 80 ms .. 400 ms lands at tick 2 with len 8; an end equal to or before
    /// its start, and no end, give point markers; a chapter at a taken tick is skipped and the first keeps its len.
    #[test]
    fn striachaptersrange_with_chapters_ranged() {
        let tl = Timeline::new(25);
        let ch = alloc::vec![
            (80_000_000, String::from("A"), Some(400_000_000)),
            (81_000_000, String::from("Dup"), Some(1_000_000_000)),
            (600_000_000, String::from("Same"), Some(600_000_000)),
            (800_000_000, String::from("Back"), Some(400_000_000)),
            (1_000_000_000, String::from("Point"), None),
        ];
        let t = tl.with_chapters(&ch);
        assert_eq!(
            t.markers.iter().map(|m| (m.at, m.name.as_str(), m.len)).collect::<Vec<_>>(),
            alloc::vec![(2, "A", 8), (15, "Same", 0), (20, "Back", 0), (25, "Point", 0)]
        );
    }
}
// ---- STRIAPANSEEKPT (LEDGER SR9131): the nearest point tick, and the ticks a clip shows its pan points at (named tail block) ----
// [`key_nav`] is THE nearest-point search every point kind calls (pan points here; SR9069's placement points, an opacity or
// gain envelope at the fold): over any list of TIMELINE ticks, the nearest one strictly after (`fwd`) / before the playhead.
// [`Clip::pan_point_ticks`] maps the clip's pan points (SOURCE ticks) back to the timeline (`Clip::key_at` since SR10008, the inverse
// of the playhead's source tick in `EditorState::pan_key_at_playhead`) and keeps only the ones the clip shows (`Clip::shown_at`, SR10024: inside the source window, kept inside the clip; NLE-POINT-NAV-RATE, SR10096).

/// STRIAPANSEEKPT: the nearest of `points` strictly after `playhead` (`fwd`) or strictly before it; `None` when there is none
/// that way. The points may come in any order and repeat.
pub fn key_nav(points: impl IntoIterator<Item = i64>, playhead: i64, fwd: bool) -> Option<i64> {
    let it = points.into_iter();
    if fwd { it.filter(|&t| t > playhead).min() } else { it.filter(|&t| t < playhead).max() }
}

impl Clip {
    /// STRIAPANSEEKPT: the timeline ticks of the pan points this clip shows, in the points' order (descending on a reversed clip; `key_nav` takes any order).
    pub fn pan_point_ticks(&self) -> impl Iterator<Item = i64> + '_ {
        self.shown_ticks(self.pan_keys.points().iter().map(|p| p.0))
    }
}

// ---- STRIAPOINTNAVALL (LEDGER SR9150): source ticks to the ticks a clip shows, for every point kind (named tail block) ----
// [`Clip::shown_ticks`] is THE source-to-timeline map every point kind's ticks go through (`Clip::key_at`, the clip's rate and direction since SR10008, kept only
// inside the clip's source window, a last-step skip on the clip's last tick: `Clip::shown_at`, SR10024) before [`key_nav`] searches them: pan points through [`Clip::pan_point_ticks`]; opacity points through `Clip::key_at` instead ([`Clip::opacity_point_ticks`], SR9949).
// Owed chains on `EditorState::point_nav`'s one ticks line, each gated by `all`, at the fold:
// gain env (NLE-POINT-NAV-GAINENV) BUILT by SR9956 as `.chain(c.gain_env_point_ticks().filter(move |_| all))` (on `shown_ticks`);
// opacity (NLE-POINT-NAV-OPACITY) BUILT by SR9949 as `.chain(c.opacity_point_ticks().filter(move |_| all))` (on `key_at`, not `shown_ticks`);
// placement (NLE-POINT-NAV-XKEYS) BUILT by SR10094 as `.chain(c.point_ticks().filter(move |_| all))` (SR9069's `Clip::point_ticks`, on `key_at` + `covers`, the ticks `pip prev|next` and the key marks read). "No point that way" is `EditError::NoPoint`.
impl Clip {
    /// STRIAPOINTNAVALL: the timeline ticks this clip shows of the SOURCE ticks `src`, in their order.
    pub fn shown_ticks<'a, I>(&'a self, src: I) -> impl Iterator<Item = i64> + 'a
    where
        I: IntoIterator<Item = i64>,
        I::IntoIter: 'a,
    {
        src.into_iter().filter_map(move |s| self.shown_at(s)) // STRIAPANRATEEDGE (SR10024): the one shown rule (file tail)
    }
}
// ---- STRIAREVERSEHANDLE (LEDGER SR9130): the one handle room and handle tick, both directions (named tail block) ----
// An outgoing clip's HANDLE is the source past the edge it leaves at: a forward clip plays on past `src_out` (`src_out + k`,
// room `duration - src_out`), a reversed clip plays on BELOW `src_in` (`src_in - 1 - k`, room `src_in`). Every handle room
// (`validate_transitions`, `validate_audio_xfades`, `fit_trimmed`, schedule's `handles_fit`) and every handle tick
// (schedule's `vmix_for`, `under_layer`, `black_step` and their continuity) reads these two fns; forward they are exactly the
// expressions they replace. The handle continues the clip's own `src_at` (`handle_at(k) == src_at(end + k)`, at any rate
// since STRIAREVERSERATE SR9152), so the outgoing run needs no seek at the cut and the audio fade to silence (which hears
// `src_at` past `end()`) agrees tick for tick; the room counts the handle ticks inside the source, in timeline ticks. An MP4 edit
// list segment at a negative `media_rate` lays the window its magnitude would, played backwards (`lay_edit_list`).

impl Clip {
    // STRIAREVERSEHANDLE: how many handle (timeline) ticks `k` keep `handle_at(k)` inside `0..duration` is `Clip::handle_room`: at 1x
    // `duration - src_out` forward, `src_in` reversed.
    /// STRIAREVERSEHANDLE: the source tick of handle tick `k` (0 = the first tick past the clip's end): at 1x `src_out + k`
    /// forward, `src_in - 1 - k` reversed; STRIAREVERSERATE (SR9152): the clip's own `src_at` continued, at its rate.
    pub fn handle_at(&self, k: i64) -> i64 {
        self.src_at(self.end() + k) // STRIAREVERSERATE (SR9152): one rule, both directions, any rate
    }
}

#[cfg(test)]
mod striareversehandle_tests {
    extern crate std;
    use super::*;
    use crate::schedule::{audio_runs, schedule};

    /// Every source 50 ticks; every frame a keyframe at its own time.
    struct Every;
    impl SourceIndex for Every {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(50)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
            Some(t_ns)
        }
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    /// One `kind` track on source A (50) holding `clips`.
    fn tl(kind: Kind, clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = clips;
        tl
    }

    #[test]
    fn striareversehandle_room_and_tick_both_directions() {
        let f = a(20, 30, 0);
        assert_eq!((f.handle_room(50), f.handle_at(0), f.handle_at(2)), (20, 30, 32), "forward: past src_out, as before");
        let r = f.reversed(true);
        assert_eq!((r.handle_room(50), r.handle_at(0), r.handle_at(2)), (20, 19, 17), "reversed: below src_in");
        assert_eq!((r.src_at(r.end()), r.src_at(r.end() + 2)), (r.handle_at(0), r.handle_at(2)), "at 1x the handle continues src_at");
        std::println!("striareversehandle: forward 20..30 handle 30,31,32; reversed handle 19,18,17");
    }

    #[test]
    fn striareversehandle_reversed_outgoing_validates_at_1x() {
        let base = tl(Kind::Video, alloc::vec![a(20, 30, 0), a(40, 50, 10)]);
        let x = base.add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(x.set_reverse(0, 0, true).is_ok(), "a reversed 1x outgoing of a dissolve, room 20");
        let short = tl(Kind::Video, alloc::vec![a(2, 12, 0), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert_eq!(short.set_reverse(0, 0, true), Err(EditError::Handle), "room 2 below src_in");
        let fast = tl(Kind::Video, alloc::vec![a(20, 40, 0).at_rate(0x2_0000), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(fast.set_reverse(0, 0, true).is_ok(), "a reversed 2x outgoing, room 10 (STRIAREVERSERATE SR9152: was Rate)");
        let blk = tl(Kind::Video, alloc::vec![a(20, 30, 0)]).add_transition_to_black(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(blk.set_reverse(0, 0, true).is_ok(), "a reversed outgoing to black");
        let aud = tl(Kind::Audio, alloc::vec![a(20, 30, 0), a(40, 50, 10)]).add_audio_xfade(0, 10, 3, Curve::Linear).unwrap();
        assert!(aud.set_reverse(0, 0, true).is_ok(), "a reversed outgoing of an audio crossfade");
        std::println!("striareversehandle: reversed 1x outgoing ok; room 2 -> {}; 2x -> {}", EditError::Handle, EditError::Rate);
    }

    #[test]
    fn striareversehandle_schedule_handle_counts_down_without_a_seek() {
        let t = tl(Kind::Video, alloc::vec![a(20, 30, 0).reversed(true), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        let steps = schedule(&t, 0..13, &Every).unwrap();
        let mix: Vec<(i64, Option<i64>)> = steps[10..13].iter().map(|s| s.vmix.map(|m| (m.src_t, m.seek)).unwrap()).collect();
        assert_eq!(mix, alloc::vec![(19, None), (18, None), (17, None)], "the outgoing continues its run below src_in");
        let fwd = tl(Kind::Video, alloc::vec![a(20, 30, 0), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        let fm: Vec<i64> = schedule(&fwd, 0..13, &Every).unwrap()[10..13].iter().map(|s| s.vmix.unwrap().src_t).collect();
        assert_eq!(fm, alloc::vec![30, 31, 32], "forward unchanged");
        std::println!("striareversehandle: dissolve outgoing {:?}", mix);
    }

    #[test]
    fn striareversehandle_audio_handles_run_backwards() {
        let x = tl(Kind::Audio, alloc::vec![a(20, 30, 0).reversed(true), a(40, 50, 10)]).add_audio_xfade(0, 10, 3, Curve::Linear).unwrap();
        let runs = audio_runs(&x, 0..13, &Every).unwrap();
        assert_eq!((runs[0].reverse_lo(&x, 0), runs[1].out_t, runs[1].layers[0].src_t), (Some(20), 10, 19));
        assert_eq!((runs[1].reverse_lo(&x, 0), runs[1].reverse_lo(&x, 1)), (Some(17), None), "the under layer runs backwards, the incoming forwards");
        let mut b = Timeline::new(25);
        b.add_source("A", 50);
        let (v, au) = (b.add_track(Kind::Video), b.add_track(Kind::Audio));
        b.tracks[v].clips = alloc::vec![a(20, 30, 0).reversed(true)];
        b.tracks[au].clips = alloc::vec![a(20, 30, 0).reversed(true)];
        let b = b.add_transition_to_black(v, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(b.fade_to_silence(au, 0).is_some());
        let gap = audio_runs(&b, 0..13, &Every).unwrap().into_iter().find(|r| r.out_t == 10).unwrap();
        assert_eq!((gap.layers[0].src_t, gap.reverse_lo(&b, 0)), (19, Some(17)), "the fade to silence hears 19..17");
        std::println!("striareversehandle: under layer 19..17, fade to silence 19..17");
    }

    #[test]
    fn striareversehandle_negative_elst_rate_lays_a_reversed_clip() {
        let seg = |rate: i32| demux_core::EditSegment { start_ns: 0, duration_ns: 400_000_000, media_pts: Some(200), rate };
        let media = Timebase { num: 1, den: 1000 };
        let lay = |rate: i32| tl(Kind::Video, alloc::vec![]).lay_edit_list(0, SourceId(0), &[seg(rate)], media, 0).map(|t| t.tracks[0].clips.clone());
        assert_eq!(lay(-0x1_0000), Ok(alloc::vec![a(5, 15, 0).reversed(true)]));
        assert_eq!(lay(-0x2_0000), Ok(alloc::vec![a(5, 25, 0).at_rate(0x2_0000).reversed(true)]));
        assert_eq!(lay(0x1_0000), Ok(alloc::vec![a(5, 15, 0)]), "forward unchanged");
        assert_eq!(lay(0), Err(EditError::Rate), "a dwell stays refused");
        std::println!("striareversehandle: elst rate -1 -> reversed 5..15; rate 0 -> {}", EditError::Rate);
    }
}
// ---- STRIACHAPTERSCLIRANGE (LEDGER SR9154): the export range of the marks, lifted from the face (named tail block) ----
// THE export-range rule of the document's `* UNA MARK` marks, read by the host face (`nle_face::Face::export_range` /
// `range_check` delegate here) and by `nle export` (tools/nle `export_span`): both marks set -> `in..min(out, end)`
// (never below `in`); otherwise `None`, the whole timeline. A marked range holding no tick is refused by name.

impl Timeline {
    /// The range an export takes: `in..min(out, end)` when both marks are set; `None` (the whole timeline) otherwise.
    /// The range is empty when an edit shortened the timeline to the in mark or before it ([`Timeline::range_check`] refuses).
    pub fn export_range(&self) -> Option<core::ops::Range<i64>> {
        match self.marks {
            (Some(a), Some(b)) => Some(a..b.min(self.end_playing()).max(a)), // STRIACLIPOFFMORE (SR9219): clamped to the programme's end
            _ => None,
        }
    }

    /// A marked `range` holding no tick of the timeline is refused by name: `the marks <in>..<out> are past the
    /// timeline's end <end>`; the whole timeline (`None`) or a non-empty range passes.
    pub fn range_check(&self, range: &Option<core::ops::Range<i64>>) -> Result<(), String> {
        match (range, self.marks.0, self.marks.1) {
            (Some(r), Some(a), Some(b)) if r.is_empty() => Err(alloc::format!("the marks {a}..{b} are past the timeline's end {}", self.end_playing())), // STRIACLIPOFFMORE (SR9219): the programme's end
            (None, _, _) if self.end() > 0 && self.end_playing() == 0 => Err(alloc::string::String::from("nothing plays: every clip is off")), _ => Ok(()), // STRIACLIPOFFMORE (SR9219): an empty programme refused by name
        }
    }
}

#[cfg(test)]
mod striachaptersclirange_tests {
    use super::*;

    /// STRIACHAPTERSCLIRANGE M3: both marks give `in..min(out, end)`; one mark or none is the whole timeline; an out past
    /// the end is clipped; a range past the end is empty and refused by name.
    #[test]
    fn striachaptersclirange_export_range() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        assert_eq!(tl.export_range(), None);
        assert_eq!(tl.range_check(&None), Ok(()));
        let m = tl.set_marks((Some(5), Some(15))).unwrap();
        assert_eq!(m.export_range(), Some(5..15));
        assert_eq!(m.range_check(&m.export_range()), Ok(()));
        assert_eq!(tl.set_marks((None, Some(15))).unwrap().export_range(), None);
        assert_eq!(tl.set_marks((Some(5), None)).unwrap().export_range(), None);
        assert_eq!(tl.set_marks((Some(10), Some(90))).unwrap().export_range(), Some(10..40));
        let past = tl.set_marks((Some(50), Some(60))).unwrap();
        assert_eq!(past.export_range(), Some(50..50));
        assert_eq!(past.range_check(&past.export_range()), Err(String::from("the marks 50..60 are past the timeline's end 40")));
    }
}
// ---- STRIAREVERSERATE (LEDGER SR9152): the handle at the clip's rate, both directions (named tail block) ----
// The body lives in STRIAREVERSEHANDLE's `Clip::handle_room` / `handle_at` (one pair, rewritten in place): the handle is the
// clip's own `src_at` continued past `end()` (`handle_at(k) == src_at(end + k)`), forward or reversed, at any rate (1x: the
// old `src_out + k` / `src_in - 1 - k`), and the room is the count of those ticks inside the source, in timeline ticks
// (`rated_len(span, rate) - len()`; 1x: `duration - src_out` / `src_in`). So the picture's handle, the under layer and the
// fade to silence all agree tick for tick at any rate, and a reversed rated outgoing validates (`validate_reverse` is gone).

#[cfg(test)]
mod striareverserate_tests {
    extern crate std;
    use super::*;
    use crate::schedule::{audio_runs, schedule};

    /// Every source 50 ticks; every frame a keyframe at its own time.
    struct Every;
    impl SourceIndex for Every {
        fn duration(&self, _: SourceId) -> Option<i64> {
            Some(50)
        }
        fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
            Some(t_ns)
        }
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    /// One `kind` track on source A (50) holding `clips`.
    fn tl(kind: Kind, clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 50);
        tl.add_track(kind);
        tl.tracks[0].clips = clips;
        tl
    }

    #[test]
    fn striareverserate_room_counts_the_handle_ticks_inside_the_source_at_every_rate() {
        for rate in [0x1_0000u32, 0x2_0000, 0x8000, 0x1_8000, 0x3_0000] {
            for rev in [false, true] {
                let c = a(10, 30, 3).at_rate(rate).reversed(rev);
                let inside = (0..400).take_while(|&k| (0..50).contains(&c.handle_at(k))).count() as i64;
                assert_eq!(c.handle_room(50), inside, "rate {rate:#x} reversed {rev}");
                assert_eq!(c.handle_at(0), c.src_at(c.end()), "rate {rate:#x} reversed {rev}: the handle continues src_at");
            }
        }
        let (f, r) = (a(10, 30, 3), a(10, 30, 3).reversed(true));
        assert_eq!((f.handle_room(50), f.handle_at(0), f.handle_at(3)), (20, 30, 33), "1x forward: the old expressions");
        assert_eq!((r.handle_room(50), r.handle_at(0), r.handle_at(3)), (10, 9, 6), "1x reversed: the old expressions");
        let two = a(0, 20, 0).at_rate(0x2_0000);
        assert_eq!((two.handle_room(50), two.handle_at(0), two.handle_at(1), two.handle_at(2)), (15, 20, 22, 24));
        let back = a(20, 40, 0).at_rate(0x2_0000).reversed(true);
        assert_eq!((back.handle_room(50), back.handle_at(0), back.handle_at(1), back.handle_at(2)), (10, 19, 17, 15));
        std::println!("striareverserate: 2x forward room 15 handle 20,22,24; 2x reversed room 10 handle 19,17,15");
    }

    #[test]
    fn striareverserate_rated_outgoings_validate_by_the_rated_room() {
        let fwd = tl(Kind::Video, alloc::vec![a(0, 20, 0).at_rate(0x2_0000), a(20, 50, 10)]);
        assert!(fwd.add_transition(0, 10, TransitionKind::Dissolve, 15).is_ok(), "2x room 15");
        assert_eq!(fwd.add_transition(0, 10, TransitionKind::Dissolve, 16), Err(EditError::Handle), "was room 30 at 1x");
        let x = tl(Kind::Video, alloc::vec![a(20, 40, 0).at_rate(0x2_0000), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(x.set_reverse(0, 0, true).is_ok(), "a reversed 2x outgoing of a dissolve, room 10");
        let short = tl(Kind::Video, alloc::vec![a(4, 24, 0).at_rate(0x2_0000), a(40, 50, 10)]).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert_eq!(short.set_reverse(0, 0, true), Err(EditError::Handle), "reversed 2x room 2 below src_in 4");
        let blk = tl(Kind::Video, alloc::vec![a(20, 40, 0).at_rate(0x2_0000)]).add_transition_to_black(0, 10, TransitionKind::Dissolve, 3).unwrap();
        assert!(blk.set_reverse(0, 0, true).is_ok(), "a reversed 2x outgoing to black");
        let aud = tl(Kind::Audio, alloc::vec![a(20, 40, 0).at_rate(0x2_0000), a(40, 50, 10)]).add_audio_xfade(0, 10, 3, Curve::Linear).unwrap();
        assert!(aud.set_reverse(0, 0, true).is_ok(), "a reversed 2x outgoing of an audio crossfade");
        std::println!("striareverserate: 2x dissolve 16 -> {}; reversed 2x outgoings validate", EditError::Handle);
    }

    #[test]
    fn striareverserate_schedule_handle_runs_at_the_rate_without_a_seek() {
        let mix = |clips: Vec<Clip>| -> Vec<(i64, Option<i64>)> {
            let t = tl(Kind::Video, clips).add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
            schedule(&t, 0..13, &Every).unwrap()[10..13].iter().map(|s| s.vmix.map(|m| (m.src_t, m.seek)).unwrap()).collect()
        };
        let fwd = mix(alloc::vec![a(0, 20, 0).at_rate(0x2_0000), a(40, 50, 10)]);
        assert_eq!(fwd, alloc::vec![(20, None), (22, None), (24, None)], "2x forward: the outgoing continues at its rate");
        let back = mix(alloc::vec![a(20, 40, 0).at_rate(0x2_0000).reversed(true), a(40, 50, 10)]);
        assert_eq!(back, alloc::vec![(19, None), (17, None), (15, None)], "2x reversed: below src_in at its rate");
        let one: Vec<i64> = mix(alloc::vec![a(20, 30, 0), a(40, 50, 10)]).iter().map(|m| m.0).collect();
        assert_eq!(one, alloc::vec![30, 31, 32], "1x unchanged");
        std::println!("striareverserate: dissolve outgoing 2x {:?}, 2x reversed {:?}", fwd, back);
    }

    #[test]
    fn striareverserate_handle_layers_name_their_outgoing() {
        let out = a(0, 20, 0).at_rate(0x2_0000);
        let x = tl(Kind::Audio, alloc::vec![out, a(40, 50, 10)]).add_audio_xfade(0, 10, 3, Curve::Linear).unwrap();
        let runs = audio_runs(&x, 0..13, &Every).unwrap();
        assert_eq!((runs[1].out_t, runs[1].layers[0].src_t, runs[1].layers[1].src_t), (10, 20, 40), "the under layer at handle_at(0)");
        assert_eq!(runs[0].handle_clip(&x, 0), None, "a clip's own layer");
        assert_eq!((runs[1].handle_clip(&x, 0), runs[1].handle_clip(&x, 1)), (Some(out), None), "the under layer, the incoming");
        let mut b = Timeline::new(25);
        b.add_source("A", 50);
        let (v, au) = (b.add_track(Kind::Video), b.add_track(Kind::Audio));
        b.tracks[v].clips = alloc::vec![out];
        b.tracks[au].clips = alloc::vec![out];
        let b = b.add_transition_to_black(v, 10, TransitionKind::Dissolve, 3).unwrap();
        let gap = audio_runs(&b, 0..13, &Every).unwrap().into_iter().find(|r| r.out_t == 10).unwrap();
        assert_eq!((gap.layers[0].src_t, gap.handle_clip(&b, 0)), (out.handle_at(0), Some(out)), "the fade to silence");
        std::println!("striareverserate: under layer and fade to silence both name the 2x outgoing");
    }
}
// ---- STRIAOPACITYRATE (LEDGER SR9175): the inverse of key_tick, the one source-tick pair (named tail block) ----
// An opacity point lives on a SOURCE tick. [`Clip::key_tick`] (SR9048) is the one road from a timeline tick to the source
// tick it shows; [`Clip::key_at`] is the one road back: the FIRST timeline tick that shows source tick `k`. Every reader
// of a point's timeline tick calls it (`schedule::dips`, `view::paint_opacity_keys`), so the two bodies are the only
// place the clock is written. NLE-OPACITY-RATE-FOLD BUILT by STRIAOPACITYRATEFOLD (SR9972): the two bodies are rated and
// reversed: `key_tick` is the clip's own `src_at` (STRIACLIPSPEED SR829, STRIASPEEDREVERSE SR9067), and `key_at` is
// `at + ceil(n * 0x1_0000 / rate)` with `n` = `k - src_in` forward, `src_out - 1 - k` reversed (div_euclid / rem_euclid on
// i128): the first tick whose `src_at` reaches `k`, `>= k` forward, `<= k` reversed. At 1x forward both are the old
// identity shift. The opacity point drag (view.rs `key_grab`, `opacity_key_landing`, `snap_opacity_key`,
// `opacity_key_note`) reads the same pair since SR9972.

impl Clip {
    /// STRIAOPACITYRATE: THE first timeline tick that shows source tick `k` (the inverse of [`Clip::key_tick`]).
    pub fn key_at(&self, k: i64) -> i64 {
        let n = (if self.reverse { self.src_out - 1 - k } else { k - self.src_in }) as i128; let r = eff_rate(self.rate_q16) as i128; self.at + (n << 16).div_euclid(r) as i64 + i64::from((n << 16).rem_euclid(r) != 0) // STRIAOPACITYRATEFOLD (SR9972): rated and reversed (the block comment)
    }
}
// ---- STRIASOURCEMARKSDOC (LEDGER SR9180): a reel's own source in / out on the document (named tail block) ----
// Each [`Source`] keeps its own source in / out marks (`Source::marks`, out exclusive like the timeline's): the editor's
// loaded monitor mirrors its reel's, and the EDL keeps them on a `* UNA SRCMARK` line. Setting one makes no undo step.

impl Timeline {
    /// The timeline with source `src`'s own marks `(in, out)` set (either may be `None`). Refused: an unknown source
    /// (`EditError::NoSource`); a negative mark (`EditError::Negative`); in at or past the reel's end, out past it, or both
    /// set with `in >= out` (`EditError::Marks`). The EDL reader and the editor both call it.
    pub fn set_source_marks(&self, src: SourceId, m: (Option<i64>, Option<i64>)) -> Result<Timeline, EditError> {
        let dur = self.source(src).ok_or(EditError::NoSource)?.duration;
        if m.0.is_some_and(|t| t < 0) || m.1.is_some_and(|t| t < 0) {
            return Err(EditError::Negative);
        }
        if m.0.is_some_and(|t| t >= dur) || m.1.is_some_and(|t| t > dur) {
            return Err(EditError::Marks);
        }
        if let (Some(a), Some(b)) = m {
            if a >= b {
                return Err(EditError::Marks);
            }
        }
        let mut tl = self.clone();
        tl.sources.iter_mut().find(|s| s.id == src).ok_or(EditError::NoSource)?.marks = m;
        Ok(tl)
    }
}

// ---- STRIAOPACITYEASE (LEDGER SR9192): how the opacity curve leaves each point (named tail block) ----
// Each opacity point carries its LEAVE, the curve over the segment it starts: `Some(Ease::Linear)` (every point's default,
// SR9048's exact arithmetic in [`OpacityKeys::at`], so every existing document reads as before), `None` = hold (the value
// stays until the next point), or another SR679 [`Ease`] through the ONE [`Ease::apply`] (the segment's position
// quantized to 1/[`OPACITY_EASE_Q`] first, rounded half up as the linear segment is). The last point's leave is kept for a
// point added after it. The editor's `opacity-ease <linear|hold|in|out|inout>` word; the third field of a `* UNA ALPHAKEYS`
// token (edl.rs); a hold / eased point paints a distinct shape (view.rs `paint_leave`).
// NLE-OPACITY-EASE-Q-FOLD: STRIAXFORMKEYSEASE (SR9070) quantizes its segments by the same 4096 (`XEASE_Q`); the fold
// keeps ONE constant for both.

/// STRIAOPACITYEASE: the steps an eased segment's position is read in (den^3 = 2^36 inside `Ease::apply`).
pub const OPACITY_EASE_Q: i64 = 4096;

impl OpacityKeys {
    /// STRIAOPACITYEASE: the curve leaving the point at source tick `tick` (`None`: hold); `Some(Ease::Linear)` when no point is there.
    pub fn leave_of(&self, tick: i64) -> Option<Ease> {
        let n = self.len();
        self.tick[..n].iter().position(|&k| k == tick).map_or(Some(Ease::Linear), |i| self.leave[i])
    }
    /// STRIAOPACITYEASE: these points with the point at source tick `tick` leaving by `leave`; `None` when no point is there.
    pub fn with_leave(self, tick: i64, leave: Option<Ease>) -> Option<OpacityKeys> {
        let n = self.len();
        let i = self.tick[..n].iter().position(|&k| k == tick)?;
        let mut k = self;
        k.leave[i] = leave;
        Some(k)
    }
    /// STRIAOPACITYEASE: the percent at source tick `s` inside the segment from point `i` to point `i + 1` by point `i`'s leave.
    fn eased_pct(&self, i: usize, s: i64) -> u8 {
        let (k0, k1, p0, p1) = (self.tick[i], self.tick[i + 1], self.pct[i] as i64, self.pct[i + 1] as i64);
        let Some(e) = self.leave[i] else { return self.pct[i] };
        let f = e.apply(schedule::Frac { num: (s - k0) * OPACITY_EASE_Q / (k1 - k0), den: OPACITY_EASE_Q });
        (p0 + ((p1 - p0) * f.num * 2 + f.den).div_euclid(2 * f.den)) as u8
    }
}

/// STRIAOPACITYEASE: the word of a leave (`hold`, else [`Ease::name`]).
pub fn leave_name(leave: Option<Ease>) -> &'static str {
    leave.map_or("hold", Ease::name)
}

/// STRIAOPACITYEASE: the leave a word names (`hold`, or an [`Ease::from_name`] word; ASCII case ignored); `None` for any other word.
pub fn leave_from_name(s: &str) -> Option<Option<Ease>> {
    if s.eq_ignore_ascii_case("hold") { Some(None) } else { Ease::from_name(s).map(Some) }
}

impl Timeline {
    /// STRIAOPACITYEASE: the point at timeline tick `t` leaving by `leave` on every clip in `picks` that covers `t` and has
    /// a point there, as ONE edit; refused by name (`EditError::OpacityKey`) when no such point exists.
    pub fn set_opacity_ease(&self, picks: &[(usize, usize)], t: i64, leave: Option<Ease>) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut any = false;
        for &(track, idx) in picks {
            let c = clip_mut(&mut tl, track, idx)?;
            if !c.covers(t) {
                continue;
            }
            let kt = c.key_tick(t);
            if let Some(k) = c.opacity_keys.with_leave(kt, leave) {
                c.opacity_keys = k;
                any = true;
            }
        }
        if !any {
            return Err(EditError::OpacityKey);
        }
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAEXPORTPRESET (LEDGER SR9198): named export requests kept in the document (named tail block) ----
// A preset is one export request under a name (`Timeline::export_presets`, in save order, names unique): the directory,
// the video and audio words (kept as words: the face's tables judge them when the preset runs) and where its range came
// from. Edited only by the pure ops below through the editor's ONE commit (undo / redo / dirty for free) and kept in the
// EDL as `* UNA EXPORT` (edl.rs tail), the knob preset's word as `* UNA EXPORTKNOB` (STRIAEXPORTPRESETOPTS SR9917). The Player reads none of it.

/// STRIAEXPORTPRESET (SR9198): where a preset's range comes from when it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetRange {
    /// The whole timeline.
    Whole,
    /// The export marks as they stand at the run (the ticks the saved export took, named when the marks are gone).
    Marks(i64, i64),
    /// A ranged marker, looked up by its name at the run.
    Marker(String),
}

/// STRIAEXPORTPRESET (SR9198): one named export request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportPreset {
    pub name: String,
    pub dir: String,
    pub fmt: String,
    pub audio: String,
    pub range: PresetRange,
    pub knob: Option<String>, // STRIAEXPORTPRESETOPTS (SR9917): the knob preset's word (`export_presets::PRESETS`) the saved export ran with; edl keeps it as `* UNA EXPORTKNOB` (edl.rs tail)
}

impl Timeline {
    /// The timeline with `p` stored: a preset of the same name is replaced in place, else `p` is appended. `None` when an
    /// identical preset is already stored.
    pub fn put_export_preset(&self, p: ExportPreset) -> Option<Timeline> {
        let mut tl = self.clone();
        match tl.export_presets.iter().position(|q| q.name == p.name) {
            Some(i) if tl.export_presets[i] == p => return None,
            Some(i) => tl.export_presets[i] = p,
            None => tl.export_presets.push(p),
        }
        Some(tl)
    }
    /// The timeline without the preset named `name`; `None` when none has that name.
    pub fn drop_export_preset(&self, name: &str) -> Option<Timeline> {
        let i = self.export_presets.iter().position(|q| q.name == name)?;
        let mut tl = self.clone();
        tl.export_presets.remove(i);
        Some(tl)
    }
    /// The preset named `name`.
    pub fn export_preset(&self, name: &str) -> Option<&ExportPreset> {
        self.export_presets.iter().find(|q| q.name == name)
    }
}

#[cfg(test)]
mod striaexportpreset_tests {
    use super::*;

    fn p(name: &str, fmt: &str) -> ExportPreset {
        ExportPreset { name: String::from(name), dir: String::from("/out"), fmt: String::from(fmt), audio: String::from("wav"), range: PresetRange::Whole, knob: None }
    }

    /// STRIAEXPORTPRESET M3: put appends in save order, replaces a same-named preset in place, refuses an identical one.
    #[test]
    fn striaexportpreset_put_replaces_in_place() {
        let t = Timeline::new(25).put_export_preset(p("A", "png")).unwrap().put_export_preset(p("B", "h264")).unwrap();
        assert_eq!(t.export_presets.iter().map(|q| q.name.as_str()).collect::<Vec<_>>(), alloc::vec!["A", "B"]);
        assert!(t.put_export_preset(p("A", "png")).is_none(), "identical");
        let r = t.put_export_preset(p("A", "y4m")).expect("replaced");
        assert_eq!((r.export_presets[0].fmt.as_str(), r.export_presets[1].name.as_str()), ("y4m", "B"));
        assert_eq!(r.export_preset("A").map(|q| q.fmt.as_str()), Some("y4m"));
        assert!(Timeline::new(25).export_presets.is_empty(), "a fresh timeline has none");
    }

    /// STRIAEXPORTPRESET M3: drop removes only the named preset; an unknown name is `None`.
    #[test]
    fn striaexportpreset_drop_by_name() {
        let t = Timeline::new(25).put_export_preset(p("A", "png")).unwrap();
        assert!(t.drop_export_preset("B").is_none());
        assert_eq!(t.drop_export_preset("A").expect("dropped"), Timeline::new(25));
    }
}

// ---- STRIACLIPDISABLE (LEDGER SR9199): the clip switch, its one op and the schedule's view without off clips (named tail block) ----
// A clip with `off` set stays on its track (selectable, editable, saved as `* UNA OFF`) but is not there for the schedule:
// `schedule::schedule` and `schedule::audio_runs` begin on [`Timeline::playing`], the timeline with every off clip removed
// and every transition / explicit audio crossfade on a cut an off clip starts or ends dropped (the derived audio
// crossfades follow the dropped video transition through the pairing rule). With no clip off it is the timeline itself.

impl Timeline {
    /// STRIACLIPDISABLE: every clip in `picks` (`(track, index)`) switched off (`off`) or on as ONE edit.
    pub fn set_off(&self, picks: &[(usize, usize)], off: bool) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for &(track, idx) in picks {
            clip_mut(&mut tl, track, idx)?.off = off;
        }
        tl.validate()?;
        Ok(tl)
    }

    /// STRIACLIPDISABLE: the timeline the schedule plays: itself when no clip is off, else a copy without the off clips
    /// and without the transitions and explicit audio crossfades on the cuts they start or end (track indices kept).
    pub fn playing(&self) -> alloc::borrow::Cow<'_, Timeline> {
        if !self.tracks.iter().any(|t| t.clips.iter().any(|c| c.off)) {
            return alloc::borrow::Cow::Borrowed(self);
        }
        let on_cut = |track: usize, at: i64| self.tracks.get(track).is_some_and(|t| t.clips.iter().any(|c| c.off && (c.at == at || c.end() == at)));
        let mut tl = self.clone();
        for (k, tr) in tl.tracks.iter_mut().enumerate() {
            tr.transitions.retain(|x| !on_cut(k, x.at));
            tr.clips.retain(|c| !c.off);
        }
        tl.audio_xfades.retain(|x| !on_cut(x.track, x.at));
        alloc::borrow::Cow::Owned(tl)
    }
}

// ---- STRIACLIPSWAP (LEDGER SR9204): the neighbour swap (named tail block) ----
// Clip `idx` of a track and the clip after it trade order and the pair still fills the same span `a.at .. b.end()`:
// the later clip starts where the earlier one did, the gap between them stays between them, and every per-clip field
// rides with its clip (`Clip { at, ..c }`). The op is a composition of the model's own ops, no second overlap check:
// `lift_many` takes both out (the holes stay), two `place` Overwrites lay them back in the emptied span (nothing left
// to carve), and `place`'s `validate` is the one gate. A pair touched by a transition or an audio fade is refused by
// name (`EditError::Swap`; carrying it is owed NLE-CLIP-SWAP-TRANSITION), as is a missing neighbour.

impl Timeline {
    /// STRIACLIPSWAP: clip `idx` of `track` and clip `idx + 1` trade order inside the span they fill (see the block).
    pub fn swap_clips(&self, track: usize, idx: usize) -> Result<Timeline, EditError> {
        self.swap_runs(track, idx, idx + 1, idx + 2) // STRIACLIPSWAPMORE (SR9220): the pair is the run-past-run op's case (file tail)
    }

    /// STRIACLIPSWAP: true when a transition (video track) or an audio fade (audio track) pins runs `lo..mid` / `mid..hi`.
    /// STRIACLIPSWAPMORE (SR9220): run edges only: a video transition AT a run's start or end, not a from-black on the span head / to-black on its tail (SR9983), a plain one on an outer edge (SR10162) or a black fade of the gap between the runs (SR10104) (inner cuts ride through
    /// `retarget_transitions`); on audio a fade on the edge heads `lo` / `mid` / `hi`, any fade to silence, or a DERIVED
    /// crossfade on an inner head (its video partner does not move; an explicit `audio_xfades` one rides).
    fn swap_pinned(&self, track: usize, lo: usize, mid: usize, hi: usize) -> bool {
        let Some(t) = self.tracks.get(track) else { return false };
        let (Some(e0), Some(e1), Some(l0), Some(l1)) = (t.clips.get(lo), t.clips.get(mid - 1), t.clips.get(mid), t.clips.get(hi - 1)) else { return false };
        let edges = [e0.at, e1.end(), l0.at, l1.end()];
        match t.kind {
            Kind::Video => t.transitions.iter().any(|x| edges.contains(&x.at) && Some(x.at) != self.swap_mid_cut(track, mid) && !self.swap_outer_carried(track, lo, mid, hi, x)), // STRIACLIPSWAPKEYS (SR9246): the butted run-neighbour cut is carried, not a pin (file tail); STRIACLIPSWAPEDGEOUTER (SR9983): a from / to-black on the outer run edges is carried, not a pin (file tail); STRIACLIPSWAPEDGEGAP (SR10104): and a black fade of the gap between the runs (file tail)
            Kind::Audio => {
                [lo, mid, hi].iter().any(|&ci| self.crossfade_at(track, ci).is_some() && !(ci == mid && self.swap_mid_xfade(track, mid).is_some())) // STRIACLIPSWAPAUDIO (SR9265): an explicit record on the butted run-neighbour cut is carried, not a pin (file tail)
                    || (lo..hi).any(|ci| self.fade_to_silence(track, ci).is_some())
                    || (lo + 1..hi).filter(|&ci| ci != mid).any(|ci| {
                        self.crossfade_at(track, ci).is_some() && !self.audio_xfades.iter().any(|x| x.track == track && x.at == t.clips[ci].at)
                    })
            }
        }
    }
}

// ---- STRIARAZORALL (LEDGER SR9205): one cut across several tracks (named tail block) ----
impl Timeline {
    /// STRIARAZORALL: [`Timeline::split_linked`] at `t` on each of `tracks` (sorted, deduped; one a linked split already cut skipped) as ONE edit, on the running value.
    /// None named -> `NoClip`; any refusal (a named track with no clip strictly spanning `t`, or a cut `validate`
    /// refuses, e.g. inside a transition's span) refuses the whole set.
    pub fn split_many(&self, tracks: &[usize], t: i64) -> Result<Timeline, EditError> {
        if tracks.is_empty() {
            return Err(EditError::NoClip);
        }
        let mut ks = tracks.to_vec();
        ks.sort_unstable();
        ks.dedup();
        let mut tl = self.clone();
        for k in ks {
            if tl.spanning(k, t).is_some() || self.spanning(k, t).is_none() { tl = tl.split_linked(k, t)?; } // STRIASPLITALLLINK (SR9879): the linked split (tails share a fresh group); a track an earlier linked split already cut is skipped, a track with no clip spanning `t` in `self` still refuses as before
        }
        Ok(tl)
    }
}

// ---- STRIACLIPFIND (LEDGER SR9211): the clips whose reel names a text (named tail block) ----
// `find-clip <text>` (the host face) asks the model which clips show a reel whose name contains `text`, ASCII
// case-insensitive (CMX reels are ASCII). The answer is ordered `(at, track, idx)`: the order the face steps through.
// An empty text matches nothing. A pure query: the timeline is not touched.

impl Timeline {
    /// STRIACLIPFIND: every `(track, clip index)` whose source's reel contains `text` (ASCII case-insensitive), ordered
    /// by `(at, track, idx)`; empty for an empty `text`.
    pub fn find_reel(&self, text: &str) -> Vec<(usize, usize)> {
        let want = text.to_ascii_lowercase();
        if want.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(i64, usize, usize)> = Vec::new();
        for (t, tr) in self.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if self.find_hit(c, want.as_str()) { // STRIACLIPFINDMARKER (SR9805): the reel test, or an `@<text>` the markers (file tail)
                    hits.push((c.at, t, i));
                }
            }
        }
        hits.sort_unstable();
        hits.into_iter().map(|(_, t, i)| (t, i)).collect()
    }
}

// ---- STRIATRACKLOCK (LEDGER SR9200): a track locked against edits, the ONE guard the editor's commit reads (named tail block) ----
// `Track::locked` is a plain field of the Timeline value (undo, `dirty`, save follow; the EDL keeps it as `* UNA LOCK`).
// No op checks it: the editor's ONE `commit` (editor.rs) calls [`Timeline::lock_guard`] with the value before and after
// every edit, so an op of either face, a drag or the kernel Player's keys that would change a locked track's clips,
// transitions or audio crossfades is refused WHOLE by `EditError::Locked` (a multi-track op skips nothing; the razor words skip a locked track, SR9820). The toggle
// changes only the flag and passes. Playback, the schedule, the render and export never read it.
impl Timeline {
    /// The timeline with track `track`'s lock set to `on` (`EditError::NoTrack` for no such track).
    pub fn set_track_lock(&self, track: usize, on: bool) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?.locked = on;
        Ok(tl)
    }
    /// `Ok` when every track locked in `self` keeps its kind, clips, transitions and audio crossfades in `after`.
    pub fn lock_guard(&self, after: &Timeline) -> Result<(), EditError> {
        self.lock_guard_by(after, &|t| Some(t)) // STRIALOCKGUARDINDEX (SR9835): the one walk, pairing tracks by the identity map (file tail)
    }
}

#[cfg(test)]
mod striatracklock_tests {
    use super::*;

    /// V1 + A1, A[13,23)@0, B[0,10)@10, A[23,33)@25 on both (stria's synth fixture).
    fn two() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        tl
    }

    /// M3: an edit of a locked track is refused, an edit of the other passes, a multi-track op touching it is refused
    /// whole, the toggle itself passes, no such track is `NoTrack`.
    #[test]
    fn striatracklock_guard_kats() {
        let tl = two();
        assert!(tl.tracks.iter().all(|t| !t.locked));
        let l = tl.set_track_lock(1, true).unwrap();
        assert!(l.tracks[1].locked && !l.tracks[0].locked);
        assert_eq!(tl.set_track_lock(9, true), Err(EditError::NoTrack));
        assert_eq!(tl.lock_guard(&l), Ok(()), "the toggle passes");
        assert_eq!(l.lock_guard(&l.trim_in(1, 1, 2).unwrap()), Err(EditError::Locked));
        assert_eq!(l.lock_guard(&l.trim_in(0, 1, 2).unwrap()), Ok(()));
        assert_eq!(l.lock_guard(&l.ripple_delete_many(&[(0, 1), (1, 1)]).unwrap()), Err(EditError::Locked));
        assert_eq!(l.lock_guard(&l.move_many(&[(0, 2)], 5).unwrap()), Ok(()));
        assert_eq!(l.lock_guard(&l.move_many(&[(0, 2), (1, 2)], 5).unwrap()), Err(EditError::Locked));
        assert_eq!(l.lock_guard(&l.set_track_lock(1, false).unwrap()), Ok(()), "unlocking passes");
    }
}

// ---- STRIACLIPLABEL (LEDGER SR9203): the clip's colour label, the palette and its one op (named tail block) ----
// A clip carries `label` (0 = none; n = `CLIP_LABELS[n - 1]`). The names, their order and their pixels
// (`view::CLIP_LABEL_RGBA`) ARE SR984's marker palette: `CLIP_LABELS` is `MARKER_COLOURS` and `view::CLIP_LABEL_RGBA`
// is `view::MARKER_RGBA` by another name, ONE table (NLE-CLIP-LABEL-PALETTE, SR9890). `* UNA LABEL <name>` in the
// EDL; the editor's `label` / `select-label` words; the painter's stripe on a labelled body.

/// STRIACLIPLABEL: the label colours' names; label n (1..=8) is `CLIP_LABELS[n - 1]`, the [`MARKER_COLOURS`] table.
pub const CLIP_LABELS: [&str; 8] = MARKER_COLOURS;

/// STRIACLIPLABEL: the label a word names: a [`CLIP_LABELS`] name (any case) is its index + 1, `none` is 0, digits
/// `0..=8` are themselves; `None` for every other word.
pub fn clip_label(word: &str) -> Option<u8> {
    if word.eq_ignore_ascii_case("none") {
        return Some(0);
    }
    if let Some(i) = CLIP_LABELS.iter().position(|c| c.eq_ignore_ascii_case(word)) {
        return Some(i as u8 + 1);
    }
    word.parse::<u8>().ok().filter(|&n| usize::from(n) <= CLIP_LABELS.len())
}

/// STRIACLIPLABEL: `validate`'s rule: a label is 0 or names a [`CLIP_LABELS`] colour.
fn label_ok(c: &Clip) -> Result<(), EditError> {
    if usize::from(c.label) > CLIP_LABELS.len() {
        return Err(EditError::Label);
    }
    Ok(())
}

impl Clip {
    /// STRIACLIPLABEL: the same clip with label `label` (0 = none).
    pub fn with_label(self, label: u8) -> Clip {
        Clip { label, ..self }
    }
}

impl Timeline {
    /// STRIACLIPLABEL: every clip in `picks` (`(track, index)`) given label `label` as ONE edit; refused by name
    /// (`EditError::Label`) past [`CLIP_LABELS`].
    pub fn set_label(&self, picks: &[(usize, usize)], label: u8) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        for &(track, idx) in picks {
            clip_mut(&mut tl, track, idx)?.label = label;
        }
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIAOPACITYEASEFACE (LEDGER SR9212): the leave cycle and the leave under the playhead (named tail block) ----
// The face's bare `opacity-ease` walks a point's leave through [`next_leave`] (linear, hold, in, out, inout, linear);
// the clip label reads [`OpacityKeys::leave_at`], the leave of the segment the playhead is in.

/// STRIAOPACITYEASEFACE: the leave after `leave` in the cycle linear, hold, in, out, inout (then linear again).
pub fn next_leave(leave: Option<Ease>) -> Option<Ease> {
    match leave {
        Some(Ease::Linear) => None,
        None => Some(Ease::In),
        Some(Ease::In) => Some(Ease::Out),
        Some(Ease::Out) => Some(Ease::InOut),
        Some(Ease::InOut) => Some(Ease::Linear),
    }
}

impl OpacityKeys {
    /// STRIAOPACITYEASEFACE: the leave of the point starting the segment that holds source tick `s` (`tick[i] <= s <
    /// tick[i + 1]`); `Some(Ease::Linear)` outside every segment, where the curve is flat.
    pub fn leave_at(&self, s: i64) -> Option<Ease> {
        let n = self.len();
        (1..n).find(|&j| self.tick[j - 1] <= s && s < self.tick[j]).map_or(Some(Ease::Linear), |j| self.leave[j - 1])
    }
}
// ---- STRIARAZORKEYS (LEDGER SR9223): the strict span test and the cut at the marks (named tail block) ----
impl Timeline {
    /// STRIARAZORKEYS: the clip on `track` that `t` falls strictly inside (`at < t < end`): the one test a razor cut
    /// needs (a tick on a cut or in a gap has none).
    pub fn spanning(&self, track: usize, t: i64) -> Option<usize> {
        let i = self.clip_at(track, t)?;
        (self.tracks[track].clips[i].at < t).then_some(i)
    }
    /// STRIARAZORKEYS: every track cut at the in mark and at the out mark (each set one), as ONE edit through
    /// [`Timeline::split_many`] on the running value; a mark on an existing cut or in a gap on a track skips that track.
    /// Refused: neither mark set (`NoMarks`); nothing to cut (`NoClip`); any `split_many` refusal refuses the whole.
    pub fn split_marks(&self) -> Result<Timeline, EditError> {
        let (a, b) = self.marks;
        if a.is_none() && b.is_none() {
            return Err(EditError::NoMarks(Unmarked::Both));
        }
        let (mut tl, mut cut) = (self.clone(), false);
        for t in [a, b].into_iter().flatten() {
            let ks: Vec<usize> = (0..tl.tracks.len()).filter(|&k| !tl.tracks[k].locked && tl.spanning(k, t).is_some()).collect(); // STRIARAZORALLLOCK (SR9820): a locked track is skipped (editor.rs tail)
            if !ks.is_empty() {
                tl = tl.split_many(&ks, t)?;
                cut = true;
            }
        }
        if !cut {
            return Err(EditError::NoClip);
        }
        Ok(tl)
    }
}
// ---- STRIACLIPOFFMORE (LEDGER SR9219): where the programme ends (named tail block) ----
// [`Timeline::end`] is the editing reach (the seek clamp, the `end` word: an off clip stays reachable); the readers that
// mean where the programme ends (the play stop, the export span and its marks clamp, the kernel Player's range) read
// [`Timeline::end_playing`], the end of [`Timeline::playing`] without its copy.

impl Timeline {
    /// STRIACLIPOFFMORE: the first tick after the last clip that is on (0 when none); [`Timeline::end`] when no clip is off.
    pub fn end_playing(&self) -> i64 {
        self.tracks.iter().flat_map(|t| t.clips.iter()).filter(|c| !c.off).map(|c| c.end()).max().unwrap_or(0)
    }
}
// ---- STRIACLIPSWAPMORE (LEDGER SR9220): a run of clips swaps past a run (named tail block) ----
// Runs `lo..mid` (E) and `mid..hi` (L) of one track trade order inside the span they fill: L starts where E did, E ends
// where L did, each run keeps its inner order, gaps and fields (`Clip { at, ..c }`), and the gap between them stays
// between them. The pair swap is the case `(idx, idx + 1, idx + 2)`. Built on `move_pair`'s shape: the parent's
// `lift_many` + Overwrite `place`s run on a BARE copy (no transitions, no explicit audio crossfades), then
// `retarget_transitions` moves every transition of the original to where its cut now is by source edges, so a cut INSIDE
// a run rides with it; `place`'s `validate` and the final `validate` are the one gate. A transition or fade on a run's
// edges is refused by name (`swap_pinned`, `EditError::Swap`) unless a carry below takes it (SR9246, SR9265, SR9983, SR10104, SR10162). A derived audio
// crossfade on another track paired to a moved inner video transition is not followed (as `move_pair`): owed
// NLE-CLIP-SWAP-AUDIOPAIR: the swap words refuse it, `EditError::SwapFade` (STRIACLIPSWAPAUDIOPAIR SR9873, file tail).
impl Timeline {
    /// STRIACLIPSWAPMORE: clips `lo..mid` and `mid..hi` of `track` trade order inside the span they fill (see the block).
    pub fn swap_runs(&self, track: usize, lo: usize, mid: usize, hi: usize) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        t.clips.get(lo).ok_or(EditError::NoClip)?;
        if !(lo < mid && mid < hi) || hi > t.clips.len() || self.swap_pinned(track, lo, mid, hi) {
            return Err(EditError::Swap);
        }
        let de = t.clips[hi - 1].end() - t.clips[mid - 1].end();
        let dl = t.clips[lo].at - t.clips[mid].at;
        let mut bare = self.clone();
        for tr in &mut bare.tracks {
            tr.transitions.clear();
        }
        bare.audio_xfades.clear();
        let picks: Vec<(usize, usize)> = (lo..hi).map(|i| (track, i)).collect();
        let mut tl = bare.lift_many(&picks)?;
        for (i, c) in t.clips[lo..hi].iter().enumerate() {
            let d = if lo + i < mid { de } else { dl };
            tl = tl.place(track, Clip { at: c.at + d, ..*c }, Mode::Overwrite)?;
        }
        self.swap_retarget_outer(&mut tl, track, lo, mid, hi)?; // STRIACLIPSWAPKEYS (SR9246): the retarget, carrying the run-neighbour cut's transition (file tail); STRIACLIPSWAPEDGEOUTER (SR9983): the outer transitions (black or plain) kept on the span's edges (file tail)
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the name a label index reads as (named tail block) ----
// The inverse of [`clip_label`]: the editor's note, the host face's reel line and the stria-view witness name a label
// through this one fn.

/// STRIACLIPLABELMORE: label `label`'s [`CLIP_LABELS`] name; `"none"` for 0 (or a label past the palette).
pub fn clip_label_name(label: u8) -> &'static str {
    usize::from(label).checked_sub(1).and_then(|i| CLIP_LABELS.get(i)).copied().unwrap_or("none")
}
// ---- STRIACLIPNAME (LEDGER SR9221): a clip's own name, the model and its one op (named tail block) ----
// A clip may carry a short name of its own ([`Clip::name`], a fixed byte array like [`OpacityKeys`]: `Clip` stays `Copy`),
// so place, lift, split (both halves), ripple, moves and trims carry it by update syntax and no op edits it. The label
// shows it in place of the reel ([`Clip::shown`]); `* UNA NAME "<text>"` in the EDL; the editor's `clip-name [<text>]` word.

/// STRIACLIPNAME: the most bytes (UTF-8) a clip name holds.
pub const CLIP_NAME_MAX: usize = 32;

/// STRIACLIPNAME: a clip's name, UTF-8 in a fixed array (empty: unnamed, every clip's default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipName {
    n: u8,
    b: [u8; CLIP_NAME_MAX],
}

impl ClipName {
    /// STRIACLIPNAME: no name.
    pub const NONE: ClipName = ClipName { n: 0, b: [0; CLIP_NAME_MAX] };
    /// STRIACLIPNAME: `text` as a name (`""` is [`ClipName::NONE`]); `None` past [`CLIP_NAME_MAX`] bytes or with a control character.
    pub fn new(text: &str) -> Option<ClipName> {
        if text.len() > CLIP_NAME_MAX || text.chars().any(char::is_control) {
            return None;
        }
        let mut name = ClipName::NONE;
        name.b[..text.len()].copy_from_slice(text.as_bytes());
        name.n = text.len() as u8;
        Some(name)
    }
    /// STRIACLIPNAME: the name's text (`""` when unnamed).
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.n as usize]).unwrap_or("")
    }
    /// STRIACLIPNAME: unnamed.
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
}

impl Clip {
    /// STRIACLIPNAME: the same clip named `name`.
    pub fn with_name(self, name: ClipName) -> Clip {
        Clip { name, ..self }
    }
    /// STRIACLIPNAME: what the clip's label shows: its name, else `reel`.
    pub fn shown<'a>(&'a self, reel: &'a str) -> &'a str {
        if self.name.is_empty() { reel } else { self.name.as_str() }
    }
}

impl Timeline {
    /// STRIACLIPNAME: clip `idx` on `track` named `name` (unnamed with [`ClipName::NONE`]) as ONE edit.
    pub fn set_name(&self, track: usize, idx: usize, name: ClipName) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.name = name;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIATIMELINEINFO (LEDGER SR9228): the document's facts, one pure fn pair (named tail block) ----
// NLE-TIMELINE-INFO. [`Timeline::info`] counts the document (tracks by kind, clips, the programme length = [`Timeline::end`],
// the video transitions, the audio crossfades, and per source how many clips use it); [`Timeline::reel_places`] lists where
// one source is used. Both read only: the faces word them (stria's `stats` word, `nle stats`), timecodes through
// `edl::timecode`; no undo step, nothing written.

/// STRIATIMELINEINFO: the facts of one timeline ([`Timeline::info`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineInfo {
    /// Video tracks.
    pub video: usize,
    /// Audio tracks.
    pub audio: usize,
    /// Clips on every track.
    pub clips: usize,
    /// The first tick after the last clip ([`Timeline::end`]).
    pub end: i64,
    /// Transitions on every track's cuts.
    pub transitions: usize,
    /// Explicit audio crossfades ([`Timeline::audio_xfades`]).
    pub xfades: usize,
    /// `uses[i]`: the clips on any track whose source is `sources[i]`.
    pub uses: Vec<usize>,
}

impl Timeline {
    /// STRIATIMELINEINFO: THE count of the document (see the block comment).
    pub fn info(&self) -> TimelineInfo {
        let clips = || self.tracks.iter().flat_map(|t| t.clips.iter());
        TimelineInfo {
            video: self.tracks.iter().filter(|t| t.kind == Kind::Video).count(),
            audio: self.tracks.iter().filter(|t| t.kind == Kind::Audio).count(),
            clips: clips().count(),
            end: self.end(),
            transitions: self.tracks.iter().map(|t| t.transitions.len()).sum(),
            xfades: self.audio_xfades.len(),
            uses: self.sources.iter().map(|s| clips().filter(|c| c.src == s.id).count()).collect(),
        }
    }
    /// STRIATIMELINEINFO: every clip of source `src` as `(track index, at)`, in track order then `at` order.
    pub fn reel_places(&self, src: SourceId) -> Vec<(usize, i64)> {
        let mut v: Vec<(usize, i64)> = Vec::new();
        for (ti, t) in self.tracks.iter().enumerate() {
            let mut ats: Vec<i64> = t.clips.iter().filter(|c| c.src == src).map(|c| c.at).collect();
            ats.sort_unstable();
            v.extend(ats.into_iter().map(|a| (ti, a)));
        }
        v
    }
}
// ---- STRIATRANSITIONALLMORE (LEDGER SR9236): a track's label by kind and number (named tail block) ----
// `V<n>` / `A<n>`: the kind letter plus [`Timeline::track_number`] (the number within the kind), what a person reads on
// a message row. A sibling arc builds the same fn with this name and signature: the fold keeps ONE.

// fold: the fn is striatracklabel's (SR9240, `-` out of range), kept ONCE (NOTES).
// ---- STRIATRACKLOCKKERNEL (LEDGER SR9241): the locked-tracks line both faces print (named tail block) ----
// The ONE wording of the locked tracks (moved from stria's nle_face, SR9226): the host face's note after a `track-lock`
// word and the kernel Player's `[nle] edit` line after its lock key. Each locked track by its kind (`V` / `A`) and number
// ([`Timeline::track_number`]), in track order: `track-lock: V1 A1 locked`; none locked: `track-lock: no track locked`.
impl Timeline {
    /// STRIATRACKLOCKKERNEL: the locked tracks as one line (`track-lock: V1 A1 locked`, `track-lock: no track locked`).
    pub fn locked_line(&self) -> String {
        let names: Vec<String> = (0..self.tracks.len())
            .filter(|&t| self.tracks[t].locked)
            .map(|t| self.track_tag(t)) // STRIAEXTRACTMARKSLOCKS (SR9827): the tag format moved into `track_tag` (file tail)
            .collect();
        if names.is_empty() { String::from("track-lock: no track locked") } else { alloc::format!("track-lock: {} locked", names.join(" ")) }
    }
}
// ---- STRIATRACKLABEL (LEDGER SR9248): the one track label (named tail block) ----
// NLE-TRACK-LABEL. THE text a person reads for a track: its kind letter and its number within its kind
// ([`Timeline::track_number`]): `V1`, `V2`, `A1` ... Every site that names a track calls it (editor.rs `select_note`, edl.rs
// `write`'s numbered channel, tools/nle's `schedule` lines); the EDL keeps CMX's bare `V` / `A` for track one itself.
impl Timeline {
    /// STRIATRACKLABEL: `V<n>` / `A<n>` for `track`; `"-"` for no such track.
    pub fn track_label(&self, track: usize) -> String {
        match (self.tracks.get(track), self.track_number(track)) {
            (Some(t), Some(n)) => alloc::format!("{}{n}", if t.kind == Kind::Video { "V" } else { "A" }),
            _ => String::from("-"),
        }
    }
}
// ---- STRIACLIPSWAPKEYS (LEDGER SR9246): the run-neighbour cut's transition is carried (named tail block) ----
// A transition on the BUTTED cut between runs `lo..mid` and `mid..hi` of a video track (the swap words' run and the
// neighbour it passes) is carried instead of refused: `retarget_transitions` cannot match it by source edges after the
// swap (its two clips no longer butt), so it is taken out of the retarget's `before` and set on the NEW cut between the
// two runs (the gap there is 0 and stays 0) with its kind, length, ease and ask kept. The model's handle check
// (`validate_transitions`) runs against the new outgoing / incoming clips; a refusal is named `EditError::Swap`.
// A transition on the outer run edges, plain or from / to-black, is carried by STRIACLIPSWAPEDGEOUTER (SR9983; plain STRIACLIPSWAPEDGEPLAIN SR10162). The cut's derived audio crossfade on another track
// is not followed (the swap words refuse it, STRIACLIPSWAPAUDIOPAIR SR9873); an explicit audio crossfade there is carried by STRIACLIPSWAPAUDIO (SR9265).
impl Timeline {
    /// STRIACLIPSWAPKEYS: the tick of the cut between clips `mid - 1` and `mid` of a VIDEO `track` when they butt.
    fn swap_mid_cut(&self, track: usize, mid: usize) -> Option<i64> {
        let t = self.tracks.get(track)?;
        let (o, i) = (t.clips.get(mid.checked_sub(1)?)?, t.clips.get(mid)?);
        (t.kind == Kind::Video && o.end() == i.at).then_some(i.at)
    }

    /// STRIACLIPSWAPKEYS: `swap_runs`' retarget of `tl` from `self`, carrying the run-neighbour cut's transition (see the block).
    fn swap_retarget(&self, tl: &mut Timeline, track: usize, lo: usize, mid: usize, hi: usize) -> Result<(), EditError> {
        let cut = self.swap_mid_cut(track, mid);
        let Some(x) = self.tracks[track].transitions.iter().find(|x| Some(x.at) == cut).copied() else {
            return self.swap_retarget_audio(tl, track, lo, mid, hi); // STRIACLIPSWAPAUDIO (SR9265): the audio twin, carrying the run-neighbour cut's explicit crossfade (file tail)
        };
        let mut before = self.clone();
        before.tracks[track].transitions.retain(|y| y.at != x.at);
        tl.retarget_transitions(&before)?;
        let at = tl.tracks[track].clips.get(lo + (hi - mid)).ok_or(EditError::Swap)?.at;
        let tr = &mut tl.tracks[track].transitions;
        tr.push(Transition { at, ..x });
        tr.sort_by_key(|y| y.at);
        tl.validate_transitions(&tl.tracks[track]).map_err(|_| EditError::Swap)
    }
}
// ---- STRIASTATSMORE (LEDGER SR9252): the facts as one JSON object (named tail block) ----
// NLE-TIMELINE-INFO-JSON. [`Timeline::info_json`] is THE writer of [`Timeline::info`] as JSON: `nle stats <edl>` prints it
// as its one line and stria-view's witness carries it as `"stats"`. Reads only.

impl Timeline {
    /// STRIASTATSMORE: [`Timeline::info`] as one JSON object:
    /// `{"tracks":2,"video":1,"audio":1,"clips":6,"end":35,"timecode":"00:00:01:10","transitions":0,"xfades":0,
    /// "reels":[{"reel":"A","clips":4},...],"unused":[]}`; the timecode at the timeline's frame rate, `fps` when its
    /// time base is no `1/n`; a reel JSON-escaped through the one escape fn [`json_str`] (STRIAWITNESSJSONESCFACE SR10088).
    pub fn info_json(&self, fps: u32) -> String {
        let i = self.info();
        let q = |s: &str| json_str(s); // STRIAWITNESSJSONESCFACE (SR10088): JSON-escaped through the one escape fn (file tail)
        let reels: Vec<String> = self.sources.iter().zip(&i.uses).map(|(s, n)| alloc::format!("{{\"reel\":\"{}\",\"clips\":{n}}}", q(&s.reel))).collect();
        let unused: Vec<String> = self.sources.iter().zip(&i.uses).filter(|(_, n)| **n == 0).map(|(s, _)| alloc::format!("\"{}\"", q(&s.reel))).collect();
        alloc::format!(
            "{{\"tracks\":{},\"video\":{},\"audio\":{},\"clips\":{},\"end\":{},\"timecode\":\"{}\",\"transitions\":{},\"xfades\":{},\"reels\":[{}],\"unused\":[{}]}}",
            i.video + i.audio,
            i.video,
            i.audio,
            i.clips,
            i.end,
            crate::edl::timecode(i.end, self.fps().unwrap_or(fps)),
            i.transitions,
            i.xfades,
            reels.join(","),
            unused.join(",")
        )
    }
}
// ---- STRIATRIMMARKS (LEDGER SR9256): every picked clip trimmed to the export marks (named tail block) ----
// NLE-TRIM-MARKS. A picked clip strictly spanning the in mark gets its in edge moved to it (`Timeline::trim_in`), one
// strictly spanning the out mark its out edge (`Timeline::trim_out`); a clip wholly inside or wholly outside the marks is
// untouched. The trims run on ONE working value, so any op's refusal refuses the whole edit by its own name. STRIATRIMMARKSRATE
// (SR10082): each mark cuts through `cut_halves` (any rate, either direction; a reversed clip trims the other source edge), and a
// mark off a rated clip's frame grid is refused `OffGrid` through `cut_clean` (a holding choice, NLE-TRIM-MARKS-OFFGRID owed).

impl Timeline {
    /// The timeline with every clip of `picks` (none: every clip of every track) trimmed to the export marks.
    /// Refused: neither mark set (`EditError::NoMarks`); no edge moved (`EditError::NoClip`); a mark off a rated clip's
    /// frame grid (`EditError::OffGrid`, SR10082); a bad pick or any trim op's own error.
    pub fn trim_to_marks(&self, picks: &[(usize, usize)]) -> Result<Timeline, EditError> {
        let (a, b) = self.marks;
        if a.is_none() && b.is_none() {
            return Err(EditError::NoMarks(Unmarked::Both));
        }
        let all: Vec<(usize, usize)> = self.tracks.iter().enumerate().flat_map(|(t, tr)| (0..tr.clips.len()).map(move |i| (t, i))).collect();
        let picks = if picks.is_empty() { &all[..] } else { picks };
        let mut tl = self.clone();
        let mut moved = false;
        for &(t, i) in picks {
            let c = *tl.tracks.get(t).ok_or(EditError::NoTrack)?.clips.get(i).ok_or(EditError::NoClip)?;
            if let Some(a) = a.filter(|&a| c.at < a && a < c.end()) {
                if !cut_clean(&tl.tracks[t], a) { return Err(EditError::OffGrid); } // STRIATRIMMARKSRATE (SR10082): off grid refused, a holding choice (NLE-TRIM-MARKS-OFFGRID owed)
                let w = cut_halves(&c, a).1; // STRIATRIMMARKSRATE (SR10082): THE cut's tail from the in mark, either direction, any rate
                tl = if c.reverse { tl.trim_out(t, i, w.src_out)? } else { tl.trim_in(t, i, w.src_in)? }; // STRIATRIMMARKSRATE (SR10082): the source edge the clip's START shows
                moved = true;
            }
            let c = tl.tracks[t].clips[i];
            if let Some(b) = b.filter(|&b| c.at < b && b < c.end()) {
                if !cut_clean(&tl.tracks[t], b) { return Err(EditError::OffGrid); } // STRIATRIMMARKSRATE (SR10082): off grid refused, a holding choice
                let h = cut_halves(&c, b).0; // STRIATRIMMARKSRATE (SR10082): THE cut's head to the out mark
                tl = if c.reverse { tl.trim_in(t, i, h.src_in)? } else { tl.trim_out(t, i, h.src_out)? }; // STRIATRIMMARKSRATE (SR10082): the source edge the clip's END shows
                moved = true;
            }
        }
        if !moved {
            return Err(EditError::NoClip);
        }
        Ok(tl)
    }
}
// ---- STRIAREVERSEORDER (LEDGER SR9260): a run of clips reverses its order inside its span (named tail block) ----
// Clips `lo..hi` of one track (at least two) reverse their order inside the span `S..E` they fill: each clip lands at
// `S + E - end` (a mirror of the run), so the first clip ends last, each gap keeps its place in the mirrored order and
// the span is kept; fields ride (`Clip { at, ..c }`). Built on `swap_runs`'s shape: `lift_many` + Overwrite `place`s on
// a BARE copy (no transitions, no explicit audio crossfades), then `retarget_transitions` for every record OUTSIDE the
// run (the source-edge matcher cannot find an inner cut: its two clips trade sides), and the records strictly INSIDE the
// run mirror by tick (`S + E - at`, fields kept). A butted pair mirrors to a butted pair, so `validate` (the mirrored
// cut's handle) is the one gate and any refusal there refuses the word whole as `EditError::Swap`. STRIACLIPREVERSEEDGE
// (SR9844): records ON the run edges stay on their tick and an inner black one flips (see that block). Refused by name
// (`reverse_pinned`, `Swap`): an audio DERIVED fade on an edge head, any fade to silence in the run, an inner DERIVED
// audio crossfade (`reverse_run_sync` lifts the derived one, STRIACLIPREVERSESYNC SR9898). A derived audio fade on another track paired to a mirrored or kept
// video record is not followed (as `swap_runs`); the word refuses it `SwapFade` (STRIACLIPREVERSEAUDIOPAIR SR9885); `reverse-order sync` carries a mirroring audio track (SR9898).
impl Timeline {
    /// STRIAREVERSEORDER: clips `lo..hi` of `track` reverse their order inside the span they fill (see the block).
    pub fn reverse_run(&self, track: usize, lo: usize, hi: usize) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        t.clips.get(lo).ok_or(EditError::NoClip)?;
        if hi < lo + 2 || hi > t.clips.len() || self.reverse_pinned(track, lo, hi) {
            return Err(EditError::Swap);
        }
        let (s, e) = (t.clips[lo].at, t.clips[hi - 1].end());
        let inner = |at: i64| s <= at && at <= e; // STRIACLIPREVERSEEDGE (SR9844): the closed span, so the edge records leave `before` too (file tail)
        let mut before = self.clone();
        before.tracks[track].transitions.retain(|x| !inner(x.at));
        before.audio_xfades.retain(|x| !(x.track == track && inner(x.at)));
        let mut bare = self.clone();
        for tr in &mut bare.tracks {
            tr.transitions.clear();
        }
        bare.audio_xfades.clear();
        let picks: Vec<(usize, usize)> = (lo..hi).map(|i| (track, i)).collect();
        let mut tl = bare.lift_many(&picks)?;
        for c in &t.clips[lo..hi] {
            tl = tl.place(track, Clip { at: s + e - c.end(), ..*c }, Mode::Overwrite)?;
        }
        tl.retarget_transitions(&before)?;
        tl.tracks[track].transitions.extend(t.transitions.iter().filter(|x| inner(x.at)).map(|x| x.reversed_in(s, e))); // STRIACLIPREVERSEEDGE (SR9844): an edge record kept, an inner black one flipped (file tail)
        tl.tracks[track].transitions.sort_by_key(|x| x.at);
        tl.audio_xfades.extend(self.audio_xfades.iter().filter(|x| x.track == track && inner(x.at)).map(|x| AudioXfade { at: reverse_tick(s, e, x.at), ..*x })); // STRIACLIPREVERSEEDGE (SR9844): an explicit edge xfade kept on its tick (file tail)
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        tl.validate().map_err(|_| EditError::Swap)?;
        Ok(tl)
    }

    /// STRIAREVERSEORDER: true when run `lo..hi` of `track` cannot mirror: video, never (STRIACLIPREVERSEEDGE SR9844: an
    /// edge record stays on its tick, an inner black one flips, `validate` the gate); audio, a DERIVED fade on the edge
    /// heads `lo` / `hi`, any fade to silence in the run, or a DERIVED crossfade on an inner head (its video partner does
    /// not move; an explicit one mirrors, an explicit edge one stays).
    fn reverse_pinned(&self, track: usize, lo: usize, hi: usize) -> bool {
        let Some(t) = self.tracks.get(track) else { return false };
        let (Some(_), Some(_)) = (t.clips.get(lo), t.clips.get(hi - 1)) else { return false };
        match t.kind {
            Kind::Video => false, // STRIACLIPREVERSEEDGE (SR9844): no video record pins the run (file tail)
            Kind::Audio => {
                [lo, hi].iter().any(|&ci| self.reverse_derived(track, ci)) // STRIACLIPREVERSEEDGE (SR9844): an explicit edge xfade no longer pins (file tail)
                    || (lo..hi).any(|ci| self.fade_to_silence(track, ci).is_some())
                    || (lo + 1..hi).any(|ci| {
                        self.crossfade_at(track, ci).is_some() && !self.audio_xfades.iter().any(|x| x.track == track && x.at == t.clips[ci].at)
                    })
            }
        }
    }
}
// ---- STRIASPLITEVERY (LEDGER SR9259): every selected clip cut into pieces of one length (named tail block) ----
// `split-every <len>` cuts every picked clip into pieces of `len` ticks measured from its in edge (the last piece keeps
// the remainder; a clip no longer than `len` is untouched) through THE model cut, [`Timeline::split`], on ONE working
// value: the picks in descending order ([`picks_desc`]) and each clip's cuts from the last to the first, so every index
// stays valid. A cut inside a transition is refused by `split`'s own `validate` (`EditError::Handle`) and refuses the
// whole word; a length under 1 or more than [`SPLIT_EVERY_MAX`] pieces in all is `EditError::SplitEvery`.

/// STRIASPLITEVERY: the most pieces one `split-every` word may leave over the whole selection.
pub const SPLIT_EVERY_MAX: usize = 256;

impl Timeline {
    /// STRIASPLITEVERY: every clip of `picks` cut into `len`-tick pieces from its in edge (see the block comment).
    pub fn split_every(&self, picks: &[(usize, usize)], len: i64) -> Result<Timeline, EditError> {
        if len < 1 {
            return Err(EditError::SplitEvery);
        }
        self.split_pieces(picks, |l| Some((((l + len - 1) / len).max(1), len, 0)))
    }
}

// ---- STRIASPLITCOUNT (LEDGER SR9277): every selected clip cut into n equal pieces (named tail block) ----
// `split-count <n>` cuts every picked clip into n pieces of equal length; the remainder ticks go one each to the first
// pieces, so lengths differ by at most one tick. Both piece rules are ONE formula: piece k of n starts at
// `c.at + k*q + min(k, r)` (split-every: q = len, r = 0; split-count: q = L/n, r = L%n), so THE cut loop lives once in
// [`Timeline::split_pieces`], through THE model cut [`Timeline::split`], under the one bound [`SPLIT_EVERY_MAX`].
// n under 2, or a picked clip shorter than n ticks, refuses the whole word with `EditError::SplitCount`.

impl Timeline {
    /// STRIASPLITCOUNT: THE cut loop of both split words. `shape(clip len)` gives `(n, q, r)` (`None` refuses the
    /// word); the picks descending and each clip's cuts from the last to the first on ONE working value through `split`.
    fn split_pieces(&self, picks: &[(usize, usize)], shape: impl Fn(i64) -> Option<(i64, i64, i64)>) -> Result<Timeline, EditError> {
        let picks = picks_desc(self, picks)?;
        let mut shapes: Vec<(usize, usize, i64, i64, i64)> = Vec::with_capacity(picks.len());
        let mut pieces: usize = 0;
        for &(t, i) in &picks {
            let (n, q, r) = shape(self.tracks[t].clips[i].len()).ok_or(EditError::SplitEvery)?;
            pieces = pieces.saturating_add(n.max(1) as usize);
            shapes.push((t, i, n, q, r));
        }
        if pieces > SPLIT_EVERY_MAX {
            return Err(EditError::SplitEvery);
        }
        let mut tl = self.clone();
        for &(t, i, n, q, r) in &shapes {
            let at = self.tracks[t].clips[i].at;
            for k in (1..n).rev() {
                tl = tl.split(t, at + k * q + k.min(r))?;
            }
        }
        Ok(tl)
    }
    /// STRIASPLITCOUNT: every clip of `picks` cut into `n` pieces of equal length (see the block comment).
    pub fn split_count(&self, picks: &[(usize, usize)], n: i64) -> Result<Timeline, EditError> {
        if n < 2 {
            return Err(EditError::SplitCount);
        }
        self.split_pieces(picks, |l| (l >= n).then(|| (n, l / n, l % n))).map_err(EditError::for_split_count)
    }
}

// ---- STRIACLIPSWAPAUDIO (LEDGER SR9265): the run-neighbour cut's explicit audio crossfade is carried (named tail block) ----
// An explicit audio crossfade (`audio_xfades` record) on the BUTTED cut between runs `lo..mid` and `mid..hi` of an audio
// track is carried instead of refused: `retarget_audio_xfades` cannot match it by source edges after the swap (its two
// clips no longer butt), so it is taken out of the retarget's `before` and set on the NEW cut between the two runs (the
// gap there is 0 and stays 0) with its length and curve kept; the model's crossfade check (`validate_audio_xfades`) runs
// against the new outgoing / incoming clips, a refusal named `EditError::Swap`. A DERIVED crossfade on that cut stays a
// pin (its video partner does not move). Where a record and a derived pairing share the cut, the record (what played)
// is carried and the video transition stays behind with no audio partner. Another track's derived crossfade follows a
// carried video transition by derivation only when its runs are swapped after the video (owed one-op: NLE-CLIP-SWAP-LINK).
impl Timeline {
    /// STRIACLIPSWAPAUDIO: the explicit crossfade on the cut between clips `mid - 1` and `mid` of an AUDIO `track` when they butt.
    fn swap_mid_xfade(&self, track: usize, mid: usize) -> Option<AudioXfade> {
        let t = self.tracks.get(track)?;
        let (o, i) = (t.clips.get(mid.checked_sub(1)?)?, t.clips.get(mid)?);
        if t.kind != Kind::Audio || o.end() != i.at {
            return None;
        }
        self.audio_xfades.iter().find(|x| x.track == track && x.at == i.at).copied()
    }

    /// STRIACLIPSWAPAUDIO: `swap_runs`' retarget of `tl` from `self`, carrying the run-neighbour cut's explicit crossfade (see the block).
    fn swap_retarget_audio(&self, tl: &mut Timeline, track: usize, lo: usize, mid: usize, hi: usize) -> Result<(), EditError> {
        let Some(x) = self.swap_mid_xfade(track, mid) else {
            return tl.retarget_transitions(self);
        };
        let mut before = self.clone();
        before.audio_xfades.retain(|y| *y != x);
        tl.retarget_transitions(&before)?;
        let at = tl.tracks[track].clips.get(lo + (hi - mid)).ok_or(EditError::Swap)?.at;
        tl.audio_xfades.push(AudioXfade { at, ..x });
        tl.audio_xfades.sort_by_key(|y| (y.track, y.at));
        tl.validate_audio_xfades().map_err(|_| EditError::Swap)
    }
}
// ---- STRIAEXTRACTMARKS (LEDGER SR9263): lift / extract a tick range on every track (named tail block) ----
// `lift_range(a, b)` cuts every clip strictly spanning `a` or `b` (`split`, so a cut that eats a transition's room is
// refused `Handle` by `validate`) and lifts every clip inside `a..b` on every track as ONE `lift_many` (a transition or an
// explicit audio crossfade on a lifted edge is refused `Transition` by name). `extract_range` then closes the hole on
// EVERY track by `b - a` (sync kept): `move_pair`'s road, the later clips moved by `move_many` on a bare copy and the
// transitions / audio crossfades carried by ONE `retarget_transitions`, then `validate`. Every refusal leaves `self` as
// it was (the ops are pure). Nothing inside `a..b` (or `a >= b`, or a negative `a`) is `EditError::Range`.
impl Timeline {
    /// STRIAEXTRACTMARKS: remove ticks `a..b` from every track, leaving the gap (clips spanning `a` or `b` cut there first).
    pub fn lift_range(&self, a: i64, b: i64) -> Result<Timeline, EditError> {
        let lifted = self.lift_range_in(a, b);
        if matches!(lifted, Err(EditError::Handle)) && self.locked_join_blocks(a, b) {
            return Err(EditError::LockedJoin); // SR10225: the refusal names the locked track's join, not a handle
        }
        lifted
    }

    /// SR10225: whether the lift of `a..b` would pass with the locked video tracks' transitions set aside: then its
    /// `Handle` comes from a locked transition's paired audio crossfade (NLE3b), which the lift may not trim.
    fn locked_join_blocks(&self, a: i64, b: i64) -> bool {
        let mut free = self.clone();
        for tr in free.tracks.iter_mut().filter(|tr| tr.locked && tr.kind == Kind::Video) {
            tr.transitions.clear();
        }
        free.lift_range_in(a, b).is_ok()
    }

    /// STRIAEXTRACTMARKS: the body of [`Timeline::lift_range`].
    fn lift_range_in(&self, a: i64, b: i64) -> Result<Timeline, EditError> {
        if a < 0 || a >= b {
            return Err(EditError::Range);
        }
        let mut tl = self.drop_inner_decor(a, b)?.fit_edge_decor(a, b)?; // STRIAEXTRACTKEYS (SR9280): the transitions and audio crossfades wholly inside a..b go with the material (file tail); STRIAEXTRACTXFADETRIM (SR9869): a join on a mark or reaching across one dropped / trimmed to fit (file tail)
        for k in (0..tl.tracks.len()).filter(|&k| !self.tracks[k].locked) { // STRIAEXTRACTMARKSLOCKS (SR9827): a locked track is skipped (file tail)
            for t in [a, b] {
                if tl.tracks[k].clips.iter().any(|c| c.at < t && t < c.end()) {
                    tl = tl.split(k, t)?;
                }
            }
        }
        let picks: Vec<(usize, usize)> = tl
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, tr)| !tr.locked).flat_map(|(k, tr)| tr.clips.iter().enumerate().filter(|(_, c)| c.at >= a && c.end() <= b).map(move |(i, _)| (k, i))) // STRIAEXTRACTMARKSLOCKS (SR9827): nothing on a locked track is lifted (file tail)
            .collect();
        if picks.is_empty() {
            return Err(EditError::Range);
        }
        tl.lift_many(&picks)
    }

    /// STRIAEXTRACTMARKS: [`Timeline::lift_range`], then every clip at or after `b` on every track moves earlier by `b - a`
    /// (the gap closed on all tracks at once, so they stay in sync), its transitions and audio crossfades with it.
    pub fn extract_range(&self, a: i64, b: i64) -> Result<Timeline, EditError> {
        let lifted = self.lift_range(a, b)?.ride_markers(a, b)?; // STRIAEXTRACTMARKERS (SR9824): the markers ride the extracted range through SR9812's one map (file tail)
        let later: Vec<(usize, usize)> = lifted
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(k, tr)| tr.clips.iter().enumerate().filter(|(_, c)| c.at >= b).map(move |(i, _)| (k, i)))
            .collect();
        if later.is_empty() {
            return Ok(lifted);
        }
        let mut bare = lifted.clone();
        for tr in &mut bare.tracks {
            tr.transitions.clear();
        }
        bare.audio_xfades.clear();
        let mut tl = bare.move_many(&later, a - b)?;
        tl.retarget_transitions(&lifted)?;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIACLIPHEAL (LEDGER SR9261): the inverse of split, one through edit healed (named tail block) ----
// `Timeline::heal(track, idx)` joins clip `idx` and clip `idx + 1` of one track back into one clip when the cut between them
// is a THROUGH EDIT, what `split` leaves: they butt (`b.at == a.end()`), the second continues the first in the source
// (`healed`: THE cut of the joined clip at the join gives both back, either direction, any rate; STRIACLIPHEALRATE SR9851), no fade sits at the join (`a.fade_out == 0`, `b.fade_in == 0`), and every other field is equal
// (ONE expression: `b` with `a`'s five positional fields IS `a`, so a field a sibling adds must match too). A cut carrying
// a video transition (any kind) or an audio crossfade (`Timeline::crossfade_at`, explicit or implied) is refused. Refused by
// name: `EditError::NoTrack`, `EditError::NoClip` (no clip `idx + 1`), `EditError::Heal`. No other edge moves: `validate`
// is the gate.
impl Timeline {
    /// STRIACLIPHEAL: clips `idx` and `idx + 1` of `track` healed into one (the inverse of [`Timeline::split`]).
    pub fn heal(&self, track: usize, idx: usize) -> Result<Timeline, EditError> {
        let tr = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let (a, b) = match (tr.clips.get(idx), tr.clips.get(idx + 1)) {
            (Some(a), Some(b)) => (*a, *b),
            _ => return Err(EditError::NoClip),
        };
        if !self.through(track, idx) { return Err(EditError::Heal); } // STRIACLIPHEALMORE (SR9281): the one through-edit test (file tail)
        let mut tl = self.clone();
        let t = &mut tl.tracks[track];
        t.clips[idx] = Clip { fade_out: b.fade_out, ..healed(&a, &b).ok_or(EditError::Heal)? }; // STRIACLIPHEALRATE (SR9851): either direction, any rate (file tail)
        t.clips.remove(idx + 1);
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIACROPMARKS (LEDGER SR9275): every clip cropped to the export marks (named tail block) ----
// NLE-TRIM-MARKS-LIFT. The parent's `Timeline::trim_to_marks` over every clip (its `NoClip`, "no edge moved", is the
// unchanged value), then on THAT working value every clip lying wholly outside the marks (ending at or before the in
// mark, or starting at or after the out mark) is lifted by `Timeline::lift_many`: a decorated edge refuses the whole
// edit by the lift's own error. One mark set: only that side is cropped. Trims keep clip order and count, so the
// indices read off the trimmed value are the ones `lift_many` takes.

impl Timeline {
    /// The timeline cropped to the export marks: every clip trimmed to them, every clip wholly outside lifted.
    /// Refused: neither mark set (`EditError::NoMarks`); nothing trimmed and nothing lifted (`EditError::NoClip`); any
    /// trim or lift op's own error.
    pub fn crop_to_marks(&self) -> Result<Timeline, EditError> {
        let (a, b) = self.marks;
        let (tl, trimmed) = match self.trim_to_marks(&[]) {
            Ok(tl) => (tl, true),
            Err(EditError::NoClip) => (self.clone(), false),
            Err(e) => return Err(e),
        };
        let mut picks: Vec<(usize, usize)> = Vec::new();
        for (t, tr) in tl.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if a.is_some_and(|a| c.end() <= a) || b.is_some_and(|b| c.at >= b) {
                    picks.push((t, i));
                }
            }
        }
        if picks.is_empty() {
            return if trimmed { Ok(tl) } else { Err(EditError::NoClip) };
        }
        tl.lift_many(&picks)
    }
}
// ---- STRIAEXTRACTKEYS (LEDGER SR9280): the transitions and audio crossfades wholly inside a lifted range dropped (named tail block) ----
// A join whose cut lies strictly inside `a..b` and whose whole span `at..at + dur` stays inside joins two clips the range
// lift removes, so it has nothing left to join: `lift_range` drops it (and every explicit audio crossfade of the same
// shape) through the model's own `remove_transition` / `remove_audio_xfade` before its splits, instead of refusing the
// word at the retarget. A join ON a mark tick, or reaching across one, is kept and still refused by name (the lift's
// retarget `Transition`, or the split's `Handle`). A paired audio crossfade has no record: it goes with its transition.
impl Timeline {
    /// STRIAEXTRACTKEYS: `self` without the video transitions and explicit audio crossfades wholly inside `a..b`.
    fn drop_inner_decor(&self, a: i64, b: i64) -> Result<Timeline, EditError> {
        let inner = |at: i64, dur: i64| a < at && at.saturating_add(dur) <= b;
        let video: Vec<(usize, i64)> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, tr)| !tr.locked).flat_map(|(k, tr)| tr.transitions.iter().filter(|x| inner(x.at, x.dur)).map(move |x| (k, x.at))) // STRIAEXTRACTMARKSLOCKS (SR9827): a locked track keeps its joins (file tail)
            .collect();
        let audio: Vec<(usize, i64)> = self.audio_xfades.iter().filter(|x| inner(x.at, x.dur) && !self.xfade_locked(x)).map(|x| (x.track, x.at)).collect(); // STRIAEXTRACTMARKSLOCKS (SR9827): and its crossfades (file tail); STRIAEXTRACTXFADELOCKS (SR10151): the predicate read from `xfade_locked` (file tail)
        let mut tl = self.clone();
        for (k, at) in video {
            tl = tl.remove_transition(k, at)?;
        }
        for (k, at) in audio {
            tl = tl.remove_audio_xfade(k, at)?;
        }
        Ok(tl)
    }
}
// ---- STRIACLIPSWAPSYNC (LEDGER SR9279): the swap carries the mirroring clips of every other track (named tail block) ----
// `swap_runs_sync` swaps runs `lo..mid` / `mid..hi` of `track` AND, on every other track, the clips that MIRROR them (the
// same `at` and `end()` for the run and the neighbour it passes, consecutive indices); a track that mirrors only part
// (or none) is left alone. It is the parent's `swap_runs` called once per participating track on ONE working value:
// every VIDEO track first, then every AUDIO track (a derived audio crossfade pins its audio swap until its video partner
// has moved, then pairs again on the new cut), so the derived crossfade follows its carried transition in one op. Any
// refusal refuses the whole op: the selected track's error as the bare op names it, a mirror's as `EditError::Swap`.
// Clip links (SR863) picking the partners instead of tick mirroring: `swap_runs_linked`, STRIACLIPSWAPLINKS (SR9833, re-cut SR10076, file tail).
impl Timeline {
    /// STRIACLIPSWAPSYNC: `(track, klo)` of every OTHER track whose clips `klo..klo + (hi - lo)` mirror `lo..hi` of `track`.
    fn swap_mirrors(&self, track: usize, lo: usize, hi: usize) -> Vec<(usize, usize)> {
        let Some(run) = self.tracks.get(track).and_then(|t| t.clips.get(lo..hi)) else { return Vec::new() };
        let same = |c: &Clip, d: &Clip| c.at == d.at && c.end() == d.end();
        self.tracks
            .iter()
            .enumerate()
            .filter(|&(k, _)| k != track)
            .filter_map(|(k, t)| {
                let klo = t.clips.iter().position(|c| same(c, &run[0]))?;
                run.iter().enumerate().all(|(j, c)| t.clips.get(klo + j).is_some_and(|d| same(c, d))).then_some((k, klo))
            })
            .collect()
    }

    /// STRIACLIPSWAPSYNC: [`Timeline::swap_runs`] on `track` and on every track that mirrors it, video first (see the block).
    pub fn swap_runs_sync(&self, track: usize, lo: usize, mid: usize, hi: usize) -> Result<Timeline, EditError> {
        self.swap_runs_sync_by(track, lo, mid, hi, false)
    }

    /// STRIACLIPSWAPLINKS (SR9833, re-cut SR10076): the sync swap; `linked` picks the partners by clip link ([`Timeline::swap_runs_linked`]).
    fn swap_runs_sync_by(&self, track: usize, lo: usize, mid: usize, hi: usize, linked: bool) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        if !(lo < mid && mid < hi) || hi > t.clips.len() {
            return self.swap_runs(track, lo, mid, hi);
        }
        let partners = if linked { self.swap_links(track, lo, mid, hi)? } else { self.swap_mirrors(track, lo, hi) }; // STRIACLIPSWAPLINKS (SR9833, re-cut SR10076): the partners by clip link (file tail)
        self.sync_compose_by(partners, track, lo, hi, |p, k, klo| p.swap_runs(k, klo, klo + (mid - lo), klo + (hi - lo))) // STRIACLIPREVERSESYNC (SR9898): the order and the loop moved to `sync_compose`, which reverse-order sync shares; STRIACLIPSWAPLINKS (SR10076): now `sync_compose_by`, given the partner list (file tail)
    }
}

// ---- STRIACLIPHEALMORE (LEDGER SR9281): the one through-edit test (named tail block) ----
// `Timeline::through(track, idx)` is THE fn that decides whether the cut between clip `idx` and clip `idx + 1` of `track` is a
// through edit a heal joins (lifted from SR9261's `heal`, which now calls it): they butt (`b.at == a.end()`), the second
// continues the first in the source (`healed`: THE cut of the joined clip at the join gives both back, either direction, any rate; STRIACLIPHEALRATE SR9851), no fade sits at the join, every other field is equal (`b`
// with `a`'s five positional fields IS `a`), and the cut carries no video transition and no audio crossfade
// (`Timeline::crossfade_at`). False for no such track or no clip `idx + 1`. Pure: the editor's bare `heal` and its
// `through` view word walk it.
impl Timeline {
    /// STRIACLIPHEALMORE: the cut after clip `idx` of `track` is a through edit [`Timeline::heal`] joins.
    pub fn through(&self, track: usize, idx: usize) -> bool {
        let Some(tr) = self.tracks.get(track) else { return false };
        let (Some(&a), Some(&b)) = (tr.clips.get(idx), tr.clips.get(idx.saturating_add(1))) else { return false };
        let cut = a.end();
        let rest = Clip { src_in: a.src_in, src_out: a.src_out, at: a.at, fade_in: a.fade_in, fade_out: a.fade_out, ..b } == a;
        let through = b.at == cut && healed(&a, &b).is_some() && a.fade_out == 0 && b.fade_in == 0 && rest; // STRIACLIPHEALRATE (SR9851): either direction, any rate (file tail)
        let carried = tr.transitions.iter().any(|x| x.at == cut) || self.crossfade_at(track, idx + 1).is_some();
        through && !carried
    }
}
// ---- STRIACLIPDURATION (LEDGER SR9286): every picked clip's length set exactly by its out edge (named tail block) ----
// `set_duration` moves each picked clip's OUT edge to `src_in + len` through THE trim-out op (`trim_out`, or with
// `ripple` `ripple_trim_out`, so what follows on its track moves) on ONE running value. Neither op reorders clips, so the
// picks stay valid across the fold. A neighbour in the way (`Overlap`), a source with no more (`OutOfSource`), fades
// longer than the new length (`Fade`) or a transition the trim breaks (`Transition` / `Handle`) refuses the whole set by
// the op's own named error; a length under 1 is `EditError::Duration`. A rated or reversed clip: STRIACLIPDURATIONRATE (SR9850).
impl Timeline {
    /// STRIACLIPDURATION: every clip in `picks` (`(track, index)`) `len` ticks long by its out edge, as ONE edit.
    pub fn set_duration(&self, picks: &[(usize, usize)], len: i64, ripple: bool) -> Result<Timeline, EditError> {
        if len < 1 {
            return Err(EditError::Duration);
        }
        let mut sorted = picks.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut tl = self.clone();
        for (track, idx) in sorted {
            let c = *tl.tracks.get(track).ok_or(EditError::NoTrack)?.clips.get(idx).ok_or(EditError::NoClip)?;
            if c.rate_q16 != 0x1_0000 || c.reverse { tl = rated_duration(&tl, track, idx, c, len, ripple)?; continue; } // STRIACLIPDURATIONRATE (SR9850): a rated or reversed clip by its timeline out edge (file tail)
            let out = c.src_in + len;
            tl = if ripple { tl.ripple_trim_out(track, idx, out)? } else { tl.trim_out(track, idx, out)? };
        }
        Ok(tl)
    }
}
// ---- STRIAGAPWORDS (LEDGER SR9289): the gaps of a track and the one-gap close (named tail block) ----
// A GAP of a track is a span `(a, b)` no clip covers, `b` a clip's start and `a` the end of the clip before it (0 for the
// leading gap), `a < b`; the ticks past the track's last clip are no gap. `track_gaps` is the one scan, `gap_at` reads it.
// `close_gap` closes the ONE gap holding a tick: every clip of the track from the gap's end moves earlier by its length
// through `move_riding`, `move_pair`'s recipe (the value with every transition and explicit audio crossfade set aside, ONE
// `move_many`, then `retarget_transitions` against the original): a transition or crossfade on a later butted cut rides,
// a from-black at the gap's end and a to-black at its start cannot (the gap is gone) and refuse the whole op by name
// (`EditError::Transition`), never dropped. Other tracks never move. Owed at the gap chain's fold (SR857's `shift_from`):
// NLE-GAP-CLOSE-FOLD; `move_pair`'s own copy of the recipe: NLE-GAP-RIDE-ONE.
impl Timeline {
    /// STRIAGAPWORDS: the gaps `(start, end)` of `track` in order, the leading one included. A bad track: none.
    pub fn track_gaps(&self, track: usize) -> Vec<(i64, i64)> {
        let mut gaps = Vec::new();
        let Some(t) = self.tracks.get(track) else { return gaps };
        let mut end = 0;
        for c in &t.clips {
            if c.at > end {
                gaps.push((end, c.at));
            }
            end = end.max(c.end());
        }
        gaps
    }

    /// STRIAGAPWORDS: the gap of `track` holding tick `t` ([`Timeline::track_gaps`]); `None` when a clip covers `t` or no
    /// clip starts after it.
    pub fn gap_at(&self, track: usize, t: i64) -> Option<(i64, i64)> {
        self.track_gaps(track).into_iter().find(|&(a, b)| a <= t && t < b)
    }

    /// STRIAGAPWORDS: the gap of `track` holding tick `t` closed: every clip of the track at or past its end moves earlier
    /// by its length, the transitions and audio crossfades riding (see the block comment). Refused: a bad track
    /// (`NoTrack`), no gap at `t` (`Gap`), a black edge of the gap or a cut that cannot ride (`Transition`), and whatever
    /// `validate` refuses.
    pub fn close_gap(&self, track: usize, t: i64) -> Result<Timeline, EditError> {
        let tr = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let (a, b) = self.gap_at(track, t).ok_or(EditError::Gap)?;
        let picks: Vec<(usize, usize)> = tr.clips.iter().enumerate().filter(|(_, c)| c.at >= b).map(|(i, _)| (track, i)).collect();
        self.move_riding(&picks, a - b)
    }

}
// ---- STRIASELECTSHORT (LEDGER SR9296): the short clips, the short gaps and the track label (named tail block) ----
// The flash-frame finders the editor's `select-short` / `select-gaps-short` view words read. A clip is short when its
// `len()` is under `n`; a gap is the span `clips[i].end()..clips[i + 1].at` between two clips of ONE track (not before the
// first clip, not after the last), of length 1 or more. [`Timeline::track_label`] is the track's channel name; two sibling
// arcs add the same fn by name and the fold keeps one.

impl Timeline {
    /// STRIASELECTSHORT: every clip on every track shorter than `n` ticks, `(track, clip index)` in track then index order.
    pub fn clips_shorter(&self, n: i64) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for (t, tr) in self.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if c.len() < n {
                    out.push((t, i));
                }
            }
        }
        out
    }
    /// STRIASELECTSHORT: the first gap shorter than `n` starting strictly after tick `t` (least start, ties to the lower
    /// track), else wrapping to the least start overall: `(track, start, len)`; `None` when no gap is that short.
    pub fn gap_shorter_from(&self, t: i64, n: i64) -> Option<(usize, i64, i64)> {
        let mut gaps = Vec::new();
        for (ti, tr) in self.tracks.iter().enumerate() {
            for w in tr.clips.windows(2) {
                let (start, len) = (w[0].end(), w[1].at - w[0].end());
                if len >= 1 && len < n {
                    gaps.push((start, ti, len));
                }
            }
        }
        let after = gaps.iter().copied().filter(|g| g.0 > t).min_by_key(|g| (g.0, g.1));
        let g = after.or_else(|| gaps.iter().copied().min_by_key(|g| (g.0, g.1)))?;
        Some((g.1, g.0, g.2))
    }
}
// ---- STRIASWAPSYNCKEYS (LEDGER SR9297): the sync swap judges pins without the transitions that ride (named tail block) ----
// Inside `swap_runs_sync` a carried video transition can land on a tick where a not-yet-swapped audio mirror has a cut of
// the same sources (equal runs of one source): `crossfade_of` pairs by tick and source, so the audio swap would be pinned
// by the very transition that rides with it (and swapping audio first is pinned by the ORIGINAL pairing in every case).
// So an AUDIO participant's run op (`swap_runs`, or `reverse_run` for STRIACLIPREVERSESYNC SR9898) runs on a probe of the working value with the participating video tracks'
// transitions that ride hidden (`sync_rides`: a plain one strictly inside the span, a black one on the span, STRIACLIPSYNCEDGESAMEREEL SR10163); they are put back after (the audio swap moves no video clip) and
// `validate` is the gate on the restored value, where the derived crossfade and fade from / to silence pair again on the new clips. A derived pairing
// with a NON-participating video track (a fade to / from silence under its black too), an explicit record and every outer-edge pin still pin.
impl Timeline {
    /// STRIASWAPSYNCKEYS: `op` (participant `k`'s run op; STRIACLIPREVERSESYNC SR9898) on the sync op's working value `self`; `orig` is the op's input,
    /// `track` / `lo..hi` its selected run, `partners` the op's other participating tracks (STRIACLIPSWAPLINKS SR10076: the mirrors or the link partners) (see the block);
    /// the participating video's riding records ([`sync_rides`], STRIACLIPSYNCEDGESAMEREEL SR10163) are hidden while `op` runs.
    #[allow(clippy::too_many_arguments)]
    fn run_carried(&self, orig: &Timeline, partners: &[(usize, usize)], track: usize, lo: usize, hi: usize, k: usize, op: impl FnOnce(&Timeline) -> Result<Timeline, EditError>) -> Result<Timeline, EditError> {
        if self.tracks.get(k).is_none_or(|t| t.kind != Kind::Audio) {
            return op(self);
        }
        let Some(run) = orig.tracks.get(track).and_then(|t| t.clips.get(lo..hi)).filter(|r| !r.is_empty()) else {
            return op(self);
        };
        let (s, e) = (run[0].at, run[run.len() - 1].end());
        let vids: Vec<usize> = partners
            .to_vec()
            .into_iter()
            .map(|(v, _)| v)
            .chain([track])
            .filter(|&v| orig.tracks[v].kind == Kind::Video)
            .collect();
        let mut probe = self.clone();
        for &v in &vids {
            probe.tracks[v].transitions.retain(|x| !sync_rides(x, s, e)); // STRIACLIPSYNCEDGESAMEREEL (SR10163): the rule moved to `sync_rides`, a black record on the span hidden too (file tail)
        }
        let mut tl = op(&probe)?;
        for &v in &vids {
            tl.tracks[v].transitions = self.tracks[v].transitions.clone();
        }
        tl.validate().map_err(|_| EditError::Swap)?;
        Ok(tl)
    }
}
// ---- STRIAMATCHATTRS (LEDGER SR9295): the primary clip's look and level onto the other selected clips (named tail block) ----
// `match-attrs [gain|fades|opacity]` (editor.rs) copies the attribute families of one clip onto others, each target
// through the family's own op on ONE working value: `set_gain` (gain_cdb), `set_fades` (fade_in, fade_out),
// `set_opacity` + the points moved head-relative ([`Clip::keys_from`]) and `validate`. The identity fields (src,
// src_in, src_out, at) are never touched. The opacity family does not apply to an audio target and is skipped there;
// `opacity` alone with only audio targets is refused `EditError::Match`. The first refusal refuses the whole word.

/// STRIAMATCHATTRS: which attribute families `Timeline::match_attrs` copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchAttrs {
    /// `gain_cdb`.
    pub gain: bool,
    /// `fade_in` and `fade_out`.
    pub fades: bool,
    /// `opacity` and `opacity_keys` (video targets only).
    pub opacity: bool,
}

impl MatchAttrs {
    /// STRIAMATCHATTRS: every family (the bare `match-attrs`).
    pub const ALL: MatchAttrs = MatchAttrs { gain: true, fades: true, opacity: true };
}

impl Clip {
    /// STRIAMATCHATTRS: `p`'s opacity points moved onto this clip head-relative: the source tick `p` shows `d` ticks after
    /// its head becomes the source tick this clip shows `d` ticks after its own (through [`Clip::key_at`] / [`Clip::key_tick`]).
    pub fn keys_from(&self, p: &Clip) -> OpacityKeys {
        self.keys_rel(p.attrs().keys) // STRIAATTRSCLIP (SR9358): the head-relative math in `Clip::attrs` / `Clip::keys_rel` (file tail)
    }
}

impl Timeline {
    /// STRIAMATCHATTRS: the families `f` of clip `from` (`(track, index)`) copied onto every clip of `to` but `from`, as
    /// ONE edit; refused whole by the first op's named error (`Fade`, `Gain`, `Opacity`, `NoTrack`, `NoClip`), and
    /// `EditError::Match` when `opacity` alone finds no video target.
    pub fn match_attrs(&self, from: (usize, usize), to: &[(usize, usize)], f: MatchAttrs) -> Result<Timeline, EditError> {
        let p = *self.tracks.get(from.0).ok_or(EditError::NoTrack)?.clips.get(from.1).ok_or(EditError::NoClip)?; let v = p.attrs(); // STRIAATTRSCLIP (SR9358): the primary's values (file tail)
        let mut tl = self.clone();
        let mut video = false;
        for &q in to.iter().filter(|&&q| q != from) {
            tl = Timeline::attrs_onto(tl, q, &v, f, &mut video)?; // STRIAATTRSCLIP (SR9358): the per-target body lifted into `attrs_onto`
        }
        if f.opacity && !f.gain && !f.fades && !video {
            return Err(EditError::Match);
        }
        Ok(tl)
    }

    /// STRIAATTRSCLIP (SR9358): THE per-target body of the attrs words (`match-attrs`, `attrs-paste`): the families `f` of
    /// the values `v` onto clip `(track, idx)` of `tl` through the family ops on ONE working value; the opacity family
    /// (with the points, head-relative) only on a video track, where it sets `video`.
    fn attrs_onto(tl: Timeline, (track, idx): (usize, usize), v: &ClipAttrs, f: MatchAttrs, video: &mut bool) -> Result<Timeline, EditError> {
        let mut tl = tl;
        if f.gain {
            tl = tl.set_gain(track, idx, v.gain_cdb)?;
        }
        if f.fades {
            tl = tl.set_fades(track, idx, v.fade_in, v.fade_out)?;
        }
        if f.opacity && tl.tracks.get(track).ok_or(EditError::NoTrack)?.kind == Kind::Video {
            *video = true;
            tl = tl.set_opacity(&[(track, idx)], v.opacity)?;
            let c = clip_mut(&mut tl, track, idx)?;
            c.opacity_keys = c.keys_rel(v.keys);
            tl.validate()?;
        }
        Ok(tl)
    }
}
// ---- STRIAMOVESETCARRY (LEDGER SR9301): a moved set rides the joins between its own clips (named tail block) ----
// `move_pair`'s recipe over any pick list: a bare copy (every transition and explicit audio crossfade cleared), ONE
// `move_many` transaction, ONE `retarget_transitions` against the original (source edges), then `validate`. A join whose
// two clips both moved (two-clip, from / to black, explicit audio crossfade) rides to its new tick; a join with one clip
// moved and one left matches nowhere and is refused by name (`Transition`); `Overlap` / `Negative` / `NoClip` stay
// `move_many`'s. `EditorState::move_set` calls it for every set. A sibling arc (the gap words) writes the same fn with this
// name and body: the fold keeps ONE. Owed NLE-GAP-RIDE-ONE: `move_pair`'s own copy of the recipe collapses to a call here.
impl Timeline {
    /// Move every clip in `picks` by `delta` ticks on its own track as ONE transaction, carrying the joins between moved
    /// clips; see the block comment.
    fn move_riding(&self, picks: &[(usize, usize)], delta: i64) -> Result<Timeline, EditError> {
        let mut bare = self.clone();
        for tr in &mut bare.tracks {
            tr.transitions.clear();
        }
        bare.audio_xfades.clear();
        let mut tl = bare.move_many(picks, delta)?;
        tl.retarget_transitions(self)?;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAALIGNCLIPS (LEDGER SR9306): align the selection to the primary clip (named tail block) ----
// `align-start` / `align-end` (editor.rs tail): every other pick moves so its start equals the primary's start (or its
// end the primary's end), each by its OWN delta, as [`Timeline::move_clip`] folded on ONE working value, so the drag's
// one-clip move with its transitions is the only mover and the whole align is refused by its named error (`Overlap`,
// `Negative` below 0, `Transition` a clip on a transition cut). A pick on the primary's own track is left out (it cannot
// share the primary's tick); two remaining picks on one track would always overlap after the align, so they are refused
// up front as `Overlap` (and each track is moved at most once, so every original index stays valid). No pick left:
// `EditError::Align`.
impl Timeline {
    /// STRIAALIGNCLIPS: `picks` (minus `primary` and its track) moved to the primary's start (`end`: its end) as one value;
    /// returns it and each moved pick's landing `(track, at)` (a pick already in place lands where it is).
    pub fn align_to(&self, primary: (usize, usize), picks: &[(usize, usize)], end: bool) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        let p = *self.tracks.get(primary.0).ok_or(EditError::NoTrack)?.clips.get(primary.1).ok_or(EditError::NoClip)?;
        let others: Vec<(usize, usize)> = picks.iter().copied().filter(|&(t, _)| t != primary.0).collect();
        self.align_each(others, |c| if end { p.end() - c.len() } else { p.at })
    }
    /// STRIAALIGNCLIPS: THE per-pick align (`align_to` and STRIAALIGNMORE's `align_here` call it): each pick moved to
    /// `to(&clip)` by [`Timeline::move_clip`] on one working value; nothing picked `Align`, two picks on one track
    /// `Overlap`; returns the value and each pick's landing `(track, at)`.
    fn align_each(&self, mut picks: Vec<(usize, usize)>, to: impl Fn(&Clip) -> i64) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        picks.sort_unstable();
        picks.dedup();
        if picks.is_empty() {
            return Err(EditError::Align);
        }
        if picks.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(EditError::Overlap);
        }
        let mut tl = self.clone();
        let mut landed = Vec::with_capacity(picks.len());
        for (t, i) in picks {
            let c = *self.tracks.get(t).ok_or(EditError::NoTrack)?.clips.get(i).ok_or(EditError::NoClip)?;
            let at = to(&c);
            if at != c.at {
                tl = tl.move_clip(t, i, t, at)?;
            }
            landed.push((t, at));
        }
        Ok((tl, landed))
    }
}
// ---- STRIAGOTOEDIT (LEDGER SR9305): the first tick two timelines differ (named tail block) ----
// [`Timeline::first_difference`] is `None` exactly when the two timelines are equal, else the earliest tick at which they
// differ: a time base or source list that differs, a track on one side only, or a track kind that differs, counts from 0;
// per track the clips are paired by index in tick order and the FIRST unequal pair decides (a track's clips are sorted
// and do not overlap, so every later tick is at or after it): a clip on one side only gives its `at`, two `at`s that
// differ the smaller, two clips that differ only in `src_out` the smaller `end()`, any other field the shared `at`; the
// transitions and the audio crossfades the same by their `at`; the export marks by the smaller differing mark. Unequal
// with no candidate (a field this fn does not name) counts from 0. The editor's `goto-edit` seeks there.

impl Timeline {
    /// STRIAGOTOEDIT: the earliest tick at which `self` and `other` differ; `None` when they are equal.
    pub fn first_difference(&self, other: &Timeline) -> Option<i64> {
        if self == other {
            return None;
        }
        if self.tb != other.tb || self.sources != other.sources || self.tracks.len() != other.tracks.len() {
            return Some(0);
        }
        let mut best: Option<i64> = None;
        let mut take = |t: i64| best = Some(best.map_or(t, |b: i64| b.min(t)));
        for (x, y) in self.tracks.iter().zip(other.tracks.iter()) {
            if let Some(t) = track_first_difference(x, y) {
                take(t);
            }
        }
        if let Some(t) = first_at_difference(&self.audio_xfades, &other.audio_xfades, |x| x.at) {
            take(t);
        }
        if self.marks != other.marks {
            let pick = |a: Option<i64>, b: Option<i64>| if a == b { None } else { [a, b].into_iter().flatten().min() };
            let m = [pick(self.marks.0, other.marks.0), pick(self.marks.1, other.marks.1)].into_iter().flatten().min();
            take(m.unwrap_or(0));
        }
        Some(best.unwrap_or(0))
    }
}

/// STRIAGOTOEDIT / STRIACHANGEDNOTE (SR9360 lift): THE per-track comparison: a kind that differs is 0, else the first tick
/// the clips or the transitions differ (`None` when the two tracks are equal on all three).
fn track_first_difference(x: &Track, y: &Track) -> Option<i64> {
    if x.kind != y.kind {
        return Some(0);
    }
    let c = first_clip_difference(&x.clips, &y.clips);
    let r = first_at_difference(&x.transitions, &y.transitions, |r| r.at);
    [c, r].into_iter().flatten().min()
}

/// STRIAGOTOEDIT: the first tick two sorted clip lists differ, paired by index (`None` when equal).
fn first_clip_difference(x: &[Clip], y: &[Clip]) -> Option<i64> {
    for k in 0..x.len().max(y.len()) {
        match (x.get(k), y.get(k)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(a), Some(b)) if a.at != b.at => return Some(a.at.min(b.at)),
            (Some(a), Some(b)) if (Clip { src_out: b.src_out, ..*a }) == *b => return Some(a.end().min(b.end())),
            (Some(a), Some(_)) => return Some(a.at),
            (Some(c), None) | (None, Some(c)) => return Some(c.at),
            (None, None) => return None,
        }
    }
    None
}

/// STRIAGOTOEDIT: the first tick two ordered lists differ by their items' `at`, paired by index (`None` when equal).
fn first_at_difference<T: PartialEq>(x: &[T], y: &[T], at: impl Fn(&T) -> i64) -> Option<i64> {
    for k in 0..x.len().max(y.len()) {
        match (x.get(k), y.get(k)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(a), Some(b)) => return Some(at(a).min(at(b))),
            (Some(c), None) | (None, Some(c)) => return Some(at(c)),
            (None, None) => return None,
        }
    }
    None
}
// ---- STRIAMATCHATTRSNOTE (LEDGER SR9314): the match note, the one family-word parse and reset-attrs (named tail block) ----
// [`MatchAttrs::word`] is THE parse of the family word both `match-attrs` and `reset-attrs` take. [`Timeline::match_attrs_note`]
// is THE ONE writer of the face's success note after `match-attrs` (`match-attrs: gain, fades, opacity onto 3 clips`; the
// opacity family, skipped on an audio target, is left out when every target is audio). [`Timeline::reset_attrs`] puts
// clips back to [`Clip::new`]'s defaults (unity gain, no fades, opaque, no points) through the same family ops on ONE
// working value; the opacity family is skipped on an audio clip, and `opacity` alone with only audio clips is refused
// `EditError::Reset`. The first refusal refuses the whole word.

impl MatchAttrs {
    /// STRIAMATCHATTRSNOTE: the family word after `match-attrs` / `reset-attrs`: none is [`MatchAttrs::ALL`], `gain` /
    /// `fades` / `opacity` one family; anything else, or a second word, `None`.
    pub fn word(rest: Option<&str>, extra: Option<&str>) -> Option<MatchAttrs> {
        let none = MatchAttrs { gain: false, fades: false, opacity: false };
        match (rest, extra) {
            (None, _) => Some(MatchAttrs::ALL),
            (Some("gain"), None) => Some(MatchAttrs { gain: true, ..none }),
            (Some("fades"), None) => Some(MatchAttrs { fades: true, ..none }),
            (Some("opacity"), None) => Some(MatchAttrs { opacity: true, ..none }),
            _ => None,
        }
    }
}

impl Timeline {
    /// STRIAMATCHATTRSNOTE: the success note of `match-attrs` copying families `f` of `from` onto `to` (but `from`):
    /// `match-attrs: <families> onto <n> clip(s)`, families in the order gain, fades, opacity; opacity left out when no
    /// target sits on a video track.
    pub fn match_attrs_note(&self, from: (usize, usize), to: &[(usize, usize)], f: MatchAttrs) -> String {
        let targets: Vec<(usize, usize)> = to.iter().copied().filter(|&q| q != from).collect();
        self.attrs_note("match-attrs", "onto", &targets, f) // STRIARESETATTRSNOTE (SR9331): the wording lifted into `attrs_note`
    }

    /// STRIARESETATTRSNOTE (SR9331): THE wording of the attrs notes, `<word>: <families> <prep> <n> clip(s)`, families in
    /// the order gain, fades, opacity; opacity left out when none of `clips` sits on a video track.
    fn attrs_note(&self, word: &str, prep: &str, clips: &[(usize, usize)], f: MatchAttrs) -> String {
        let video = clips.iter().any(|&(t, _)| self.tracks.get(t).is_some_and(|tr| tr.kind == Kind::Video));
        let fams: Vec<&str> = [(f.gain, "gain"), (f.fades, "fades"), (f.opacity && video, "opacity")].iter().filter(|(on, _)| *on).map(|(_, w)| *w).collect();
        let n = clips.len();
        alloc::format!("{word}: {} {prep} {} clip{}", fams.join(", "), n, if n == 1 { "" } else { "s" })
    }

    /// STRIAMATCHATTRSNOTE: the families `f` of every clip of `to` put back to [`Clip::new`]'s defaults as ONE edit (the
    /// family ops chained on one working value); refused whole by the first op's named error, and `EditError::Reset`
    /// when `opacity` alone finds no video clip.
    pub fn reset_attrs(&self, to: &[(usize, usize)], f: MatchAttrs) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut video = false;
        for &(track, idx) in to {
            if f.gain {
                tl = tl.set_gain(track, idx, 0)?;
            }
            if f.fades {
                tl = tl.set_fades(track, idx, 0, 0)?;
            }
            if f.opacity && tl.tracks.get(track).ok_or(EditError::NoTrack)?.kind == Kind::Video {
                video = true;
                tl = tl.set_opacity(&[(track, idx)], OPAQUE)?;
                clip_mut(&mut tl, track, idx)?.opacity_keys = OpacityKeys::NONE;
                tl.validate()?;
            }
        }
        if f.opacity && !f.gain && !f.fades && !video {
            return Err(EditError::Reset);
        }
        Ok(tl)
    }
}
// ---- STRIASOURCEUSED (LEDGER SR9316): the clips that play a clip's source range, or every clip of its source (named tail block) ----
// A pure query for the face's `used` word: every `(track, index)` (sorted, the given clip included) whose clip plays the
// SAME source as clip `idx` of `track` and, unless `all`, a source range that overlaps its `src_in..src_out` (half-open:
// clips that only touch end to end do not overlap). An out-of-range `(track, idx)` gives none.
impl Timeline {
    /// STRIASOURCEUSED: the clips using the source range clip `(track, idx)` plays (every clip of its source when `all`).
    pub fn uses_of(&self, track: usize, idx: usize, all: bool) -> Vec<(usize, usize)> {
        let Some(p) = self.tracks.get(track).and_then(|tr| tr.clips.get(idx)).copied() else { return Vec::new() };
        let mut out = Vec::new();
        for (t, tr) in self.tracks.iter().enumerate() {
            for (i, c) in tr.clips.iter().enumerate() {
                if c.src == p.src && (all || (c.src_in < p.src_out && p.src_in < c.src_out)) {
                    out.push((t, i));
                }
            }
        }
        out
    }
}
// ---- STRIAMOVETRACKS (LEDGER SR9317): the selection one track of its kind up / down (named tail block) ----
// `move_many`'s transaction shape with a TRACK MAP in place of a tick delta: every picked clip leaves for the next track of
// its own kind (`up`: the next higher index, V1 -> V2, A1 -> A2, the schedule's upper layer; else the next lower), keeping
// its ticks; all leave, all land, ONE `validate` (a taken landing spot `Overlap`, a destination join broken `Transition` /
// `Handle`). No such track: `NoTrack`. Ticks never change, so no source-edge retarget: a join of a source track (a
// transition: two-clip = outgoing + incoming, from black = incoming, to black = outgoing; an explicit audio crossfade =
// outgoing + incoming) whose clips ALL moved goes with them to the destination track at the same `at`; NONE moved stays;
// SOME moved is refused by name, `Transition`. `retarget_transitions` matches a track only against itself, which is why
// `move_clip` / `move_riding` cannot carry a join across tracks.
impl Timeline {
    /// The next track of `track`'s kind: the next higher index when `up`, else the next lower.
    fn next_track(&self, track: usize, up: bool) -> Option<usize> {
        let k = self.tracks.get(track)?.kind;
        if up {
            (track + 1..self.tracks.len()).find(|&i| self.tracks[i].kind == k)
        } else {
            (0..track).rev().find(|&i| self.tracks[i].kind == k)
        }
    }

    /// Move every clip in `picks` `steps` tracks of its own kind up (`up`) or down and by `delta` ticks, as ONE transaction;
    /// the joins whose clips all moved go with them (STRIAMOVETRACKSHOP SR9400: steps and delta); see the block comment.
    fn move_hop(&self, picks: &[(usize, usize)], steps: usize, up: bool, delta: i64) -> Result<Timeline, EditError> {
        let order = picks_desc(self, picks)?;
        let mut dest = Vec::with_capacity(self.tracks.len());
        for k in 0..self.tracks.len() {
            dest.push(if order.iter().any(|p| p.0 == k) { Some(self.nth_track(k, steps, up).ok_or(EditError::NoTrack)?) } else { None });
        }
        // How many of a join's clips (the incoming at `at`, the outgoing ending at `at`, each when `want`) moved, of how many.
        let moved = |k: usize, at: i64, inc: bool, out: bool| -> (usize, usize) {
            let t = &self.tracks[k];
            let mut n = (0, 0);
            for (i, c) in t.clips.iter().enumerate() {
                if (inc && c.at == at) || (out && c.end() == at) {
                    n.1 += 1;
                    if order.contains(&(k, i)) {
                        n.0 += 1;
                    }
                }
            }
            n
        };
        let mut tl = self.clone();
        let mut carried: Vec<(usize, Transition)> = Vec::new();
        for (k, t) in self.tracks.iter().enumerate() {
            let Some(d) = dest[k] else { continue };
            let mut kept = Vec::with_capacity(t.transitions.len());
            for x in &t.transitions {
                match moved(k, x.at, !x.to_black, !x.from_black) {
                    (0, _) => kept.push(*x),
                    (m, n) if m == n => carried.push((d, Transition { at: x.at.saturating_add(delta), ..*x })),
                    _ => return Err(EditError::Transition),
                }
            }
            tl.tracks[k].transitions = kept;
        }
        for x in &mut tl.audio_xfades {
            let Some(d) = dest.get(x.track).copied().flatten() else { continue };
            match moved(x.track, x.at, true, true) {
                (0, _) => {}
                (m, n) if m == n => { x.track = d; x.at = x.at.saturating_add(delta); }
                _ => return Err(EditError::Transition),
            }
        }
        let mut landed: Vec<(usize, Clip)> = Vec::new();
        for (t, i) in order {
            let mut c = tl.tracks[t].clips.remove(i); c.at = c.at.saturating_add(delta);
            landed.push((dest[t].ok_or(EditError::NoTrack)?, c));
        }
        for (d, c) in landed {
            tl.tracks[d].clips.push(c);
        }
        for (d, x) in carried {
            tl.tracks[d].transitions.push(x);
        }
        for t in &mut tl.tracks {
            sort(t);
            t.transitions.sort_by_key(|x| x.at);
        }
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIARESETATTRSNOTE (LEDGER SR9331): the reset-attrs note (named tail block) ----
// NLE-RESET-ATTRS-NOTE. [`Timeline::reset_attrs_note`] is THE ONE writer of the face's success note after `reset-attrs`
// (`reset-attrs: gain, fades, opacity on 3 clips`), through the parent's private `attrs_note` (the one family list and
// clip count both notes share); the opacity family is left out when every clip is audio.

impl Timeline {
    /// STRIARESETATTRSNOTE: the success note of `reset-attrs` putting families `f` of `to` back to the defaults.
    pub fn reset_attrs_note(&self, to: &[(usize, usize)], f: MatchAttrs) -> String {
        self.attrs_note("reset-attrs", "on", to, f)
    }
}
// ---- STRIAALIGNMORE (LEDGER SR9325): align the selection to the playhead (named tail block) ----
// `align-here` (editor.rs tail): every pick, the primary's track included, moves so its start sits at tick `at`
// through the parent's ONE per-pick align (`align_each`), so the whole word is refused by the op's named error
// (`Overlap` two picks on one track or a collision, `Transition` a clip on a transition cut).
impl Timeline {
    /// STRIAALIGNMORE: `picks` moved so each starts at `at`, as one value; returns it and each pick's landing.
    pub fn align_here(&self, picks: &[(usize, usize)], at: i64) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        self.align_each(picks.to_vec(), |_| at)
    }
}

// ---- STRIASOURCEUNUSED (LEDGER SR9334): the sources no clip plays (named tail block) ----
// A pure query for the face's `unused` word: every source id (in `sources` order) that no clip on any track plays.
impl Timeline {
    /// STRIASOURCEUNUSED: the sources no clip on any track plays, in source order.
    pub fn unused_sources(&self) -> Vec<SourceId> {
        self.sources.iter().map(|s| s.id).filter(|id| !self.tracks.iter().any(|tr| tr.clips.iter().any(|c| c.src == *id))).collect()
    }
}
// ---- STRIAGAPCLOSEALL (LEDGER SR9329): every gap of a track closed (named tail block) ----
// `close_gaps` folds STRIAGAPWORDS' `close_gap` over `track_gaps`, LAST gap first, on one working value: a close moves only
// the clips at or after its gap's end, so every earlier gap stays where the one scan put it, and each close goes through
// the one riding recipe (`move_riding`). The first refusal refuses the whole op (nothing changes); no gap is `Gap`.
impl Timeline {
    /// STRIAGAPCLOSEALL: every gap of `track` closed (the leading one included). Refused: a bad track (`NoTrack`), no gap
    /// on the track (`Gap`), and whatever one [`Timeline::close_gap`] refuses.
    pub fn close_all_gaps(&self, track: usize) -> Result<Timeline, EditError> { // fold: STRIAGAPCLOSEALL's close_gaps renamed (STRIAGAPCLOSE SR857's close_gaps holds the name: no gap is an equal value there)
        self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let gaps = self.track_gaps(track);
        if gaps.is_empty() {
            return Err(EditError::Gap);
        }
        let mut tl = self.clone();
        for &(a, _) in gaps.iter().rev() {
            tl = tl.close_gap(track, a)?;
        }
        Ok(tl)
    }
}
// ---- STRIATRACKDUP (LEDGER SR9320): the track copy (named tail block) ----
// `Timeline::dup_track(i)` is ONE pure op like every edit: a clone of track `i` (its kind, clips and transitions: the
// whole `Track` the model holds: mute, solo, gain and lock carried; its clips' link groups cleared by the STRIATRACKDUPSTATE2 tail, SR10079, re-cut of SR9896) inserted at `i + 1`. The explicit audio
// crossfades are keyed by track index: every record past `i` moves up one and each record of `i` is copied to `i + 1`.
// Refused by name: past the last track `EditError::NoTrack`; a kind already at [`TRACKS_PER_KIND`] (the EDL writer's
// V9 / A9 limit) `EditError::TrackDup`.

/// STRIATRACKDUP: the most tracks of one kind (CMX 3600 channels V1..V9 / A1..A9; `edl::write` refuses a tenth).
pub const TRACKS_PER_KIND: usize = 9;

impl Timeline {
    /// STRIATRACKDUP: a copy of track `track` placed right after it (same kind), its audio crossfades copied with it.
    pub fn dup_track(&self, track: usize) -> Result<Timeline, EditError> {
        let src = self.tracks.get(track).ok_or(EditError::NoTrack)?.clone();
        if self.tracks.iter().filter(|t| t.kind == src.kind).count() >= TRACKS_PER_KIND {
            return Err(EditError::TrackDup);
        }
        let mut tl = self.clone();
        tl.tracks.insert(track + 1, src);
        let copies: Vec<AudioXfade> = tl.audio_xfades.iter().filter(|x| x.track == track).map(|x| AudioXfade { track: track + 1, ..*x }).collect();
        for x in tl.audio_xfades.iter_mut().filter(|x| x.track > track) {
            x.track += 1;
        }
        tl.audio_xfades.extend(copies);
        tl.audio_xfades.sort_by_key(|x| (x.track, x.at));
        let tl = tl.unlink_track(track + 1)?;
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIATRACKCLEAR (LEDGER SR9321): one track emptied, the rest untouched (named tail block) ----
// `clear_track` removes every clip and transition of one track and every explicit audio crossfade record on it, as ONE
// value (no ripple: every other track's clips, transitions and records stay byte-identical; the track and its kind stay).
// It does not go through `lift_many`: `retarget_transitions` refuses there when a transition's cut disappears, which on a
// cleared track is every cut. A derived audio crossfade a cleared video transition implied ends with it, as
// `remove_transition` already does. `validate` stays the one gate. Owed: NLE-TRACK-CLEAR-LOCK (no track lock on this
// cut), NLE-TRACK-CLEAR-LINK (BUILT by SR10138: a removed clip's partner left alone is unlinked, file tail `unlink_lone`).
impl Timeline {
    /// STRIATRACKCLEAR: `track` with no clips, no transitions and no audio crossfade records; `EditError::NoTrack` past the end.
    pub fn clear_track(&self, track: usize) -> Result<Timeline, EditError> {
        self.clear_track_span(track, i64::MIN, i64::MAX) // STRIATRACKCLEARSIDE (SR9359): the whole tick range of the one span op (file tail)
    }
}

// ---- STRIATRACKCLEARSIDE (LEDGER SR9359): the clips of one track wholly inside a tick range removed (named tail block) ----
// `clear_track_span(track, lo, hi)` removes, on `track`, every clip with `lo <= at` and `end() <= hi` (no ripple: every other
// track's clips, transitions and records stay byte-identical; a clip that crosses `lo` or `hi` stays whole). A transition or
// explicit audio crossfade record on that track is keyed on its cut tick (`validate` guarantees its clips: the outgoing ends
// there, the incoming starts there; BL has one of them), so it is dropped exactly when a removed clip starts or ends at its
// cut: one of ITS clips goes. Over `i64::MIN..i64::MAX` that is every clip, transition and record of the track: the parent
// `clear_track`. A derived crossfade on another track ends with its video transition, as in the parent. `validate` stays
// the one gate. `track-clear-after` is `(playhead, i64::MAX)`, `track-clear-before` `(i64::MIN, playhead)`.
impl Timeline {
    /// STRIATRACKCLEARSIDE: `track` without the clips wholly inside `lo..=hi` (start `>= lo`, end `<= hi`) and the joins on
    /// their cuts; `EditError::NoTrack` past the end.
    pub fn clear_track_span(&self, track: usize, lo: i64, hi: i64) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let tr = tl.tracks.get_mut(track).ok_or(EditError::NoTrack)?;
        let goes = |c: &Clip| lo <= c.at && c.end() <= hi;
        let gone: Vec<Clip> = tr.clips.iter().copied().filter(|c| goes(c)).collect();
        let groups: Vec<u32> = gone.iter().map(|c| c.group).collect(); // STRIATRACKCLEARLINK (SR10138): the link groups the removed clips held (file tail)
        let hit = |at: i64| gone.iter().any(|c| c.at == at || c.end() == at);
        tr.transitions.retain(|x| !hit(x.at));
        tr.clips.retain(|c| !goes(c));
        tl.audio_xfades.retain(|x| x.track != track || !hit(x.at));
        tl.validate()?;
        let tl = tl.unlink_lone(&groups)?; // STRIATRACKCLEARLINK (SR10138): a partner left alone in its group unlinked (file tail)
        Ok(tl)
    }
}
// ---- STRIAMOVETRACKSDRAG (LEDGER SR9339): a set drag across tracks (named tail block) ----
// The parent's `move_tracks` once per row step on ONE working value (the picks re-found by `clip_at` on their landing
// track at their own `at` between steps), then the tick delta through `move_riding` (SR9301): what
// `EditorState::move_set_rows` commits once. One transaction since STRIAMOVETRACKSHOP (SR9400): `move_hop`, one validate.
impl Timeline {
    /// The track `steps` tracks of `track`'s kind away (higher numbers when `up`); `None` when there is none.
    fn nth_track(&self, track: usize, steps: usize, up: bool) -> Option<usize> {
        let mut t = track;
        for _ in 0..steps {
            t = self.next_track(t, up)?;
        }
        Some(t)
    }

    /// Move every clip in `picks` `steps` tracks of its own kind up (`up`) or down, then by `delta` ticks; see the block
    /// comment.
    fn move_rows(&self, picks: &[(usize, usize)], steps: usize, up: bool, delta: i64) -> Result<Timeline, EditError> {
        self.move_hop(picks, steps, up, delta)
    }
}

// ---- STRIAMOVETRACKSHOP (LEDGER SR9400): a move N tracks away is ONE transaction (named tail block) ----
// STRIAMOVETRACKS' op, generalised in place to `move_hop(picks, steps, up, delta)`: every pick maps to its final track
// (`nth_track`) and its final tick (`at + delta`) at once, the joins whose clips all moved go with it under the ONE
// relocation rule, ONE `validate`; a taken spot on an in-between row, or a landing spot freed only by the delta, no longer
// refuses. `move_rows` (the drag, `clips-to`) is one call of it; the one-step words keep this name, `steps` 1, `delta` 0.
impl Timeline {
    /// Move every clip in `picks` one track of its own kind up (`up`) or down, keeping its ticks; see the block comment.
    fn move_tracks(&self, picks: &[(usize, usize)], up: bool) -> Result<Timeline, EditError> {
        self.move_hop(picks, 1, up, 0)
    }
}
// ---- STRIAALIGNENDHERE (LEDGER SR9348): align the selection's ends to the playhead (named tail block) ----
// `align-end-here` (editor.rs tail): every pick, the primary's track included, moves so its END sits at tick `at`
// (its start at `at - len`) through the parent's ONE per-pick align (`align_each`), so the whole word is refused by the
// op's named error (`Negative` a start below 0, `Overlap` two picks on one track or a collision, `Transition` a cut).
impl Timeline {
    /// STRIAALIGNENDHERE: `picks` moved so each ends at `at`, as one value; returns it and each pick's landing.
    pub fn align_end_here(&self, picks: &[(usize, usize)], at: i64) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        self.align_each(picks.to_vec(), |c| at - c.len())
    }
}
// ---- STRIAMARKERSTEP (LEDGER SR9343): move a marker to another tick (named tail block) ----
// The marker at tick `at` moved to tick `to`, every other field (name, colour, range length) kept and the markers' tick
// order kept (removed, then re-inserted by tick). Refused by name: no marker at `at`, or `to == at` (`Marker`, nothing to
// move); `to < 0` (`Negative`); a marker already at `to` (`Marker`). The editor's `marker-left` / `marker-right` words
// (editor.rs tail) call it through the ONE commit.

impl Timeline {
    /// STRIAMARKERSTEP (SR9343): the timeline with the marker at tick `at` moved to tick `to`. Refused: no marker at `at`
    /// or `to == at` (`Marker`), `to < 0` (`Negative`), a marker already at `to` (`Marker`).
    pub fn move_marker(&self, at: i64, to: i64) -> Result<Timeline, EditError> {
        let i = self.markers.binary_search_by_key(&at, |m| m.at).map_err(|_| EditError::Marker)?;
        if to == at {
            return Err(EditError::Marker);
        }
        if to < 0 {
            return Err(EditError::Negative);
        }
        let mut tl = self.clone();
        let mut m = tl.markers.remove(i);
        m.at = to;
        match tl.markers.binary_search_by_key(&to, |m| m.at) {
            Ok(_) => Err(EditError::Marker),
            Err(j) => {
                tl.markers.insert(j, m);
                Ok(tl)
            }
        }
    }
}

#[cfg(test)]
mod striamarkerstep_tests {
    use super::*;

    fn tl() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl.mark(5, "A").unwrap().mark(6, "B").unwrap().mark(12, "C").unwrap()
    }

    /// STRIAMARKERSTEP M3: `move_marker` moves only the marker at the tick, keeps its name / colour / length and the
    /// tick order (also across another marker).
    #[test]
    fn striamarkerstep_move_keeps_fields_and_order() {
        let styled = tl().colour_marker(12, 3).unwrap().range_marker(12, 4).unwrap();
        let t = styled.move_marker(12, 13).expect("C to 13");
        assert_eq!(t.markers[2], Marker { at: 13, name: "C".into(), colour: 3, len: 4 });
        assert_eq!((t.markers[0].at, t.markers[1].at), (5, 6));
        assert_eq!(t.validate(), Ok(()));
        let far = tl().move_marker(5, 9).expect("A past B");
        assert_eq!(far.markers.iter().map(|m| (m.at, m.name.as_str())).collect::<Vec<_>>(), alloc::vec![(6, "B"), (9, "A"), (12, "C")]);
        assert_eq!(far.validate(), Ok(()));
    }

    /// STRIAMARKERSTEP M3: no marker, the same tick, a taken tick and a negative tick are refused by name.
    #[test]
    fn striamarkerstep_move_refusals() {
        assert_eq!(tl().move_marker(7, 8), Err(EditError::Marker), "no marker at 7");
        assert_eq!(tl().move_marker(5, 5), Err(EditError::Marker), "nothing to move");
        assert_eq!(tl().move_marker(5, 6), Err(EditError::Marker), "B is at 6");
        let z = tl().mark(0, "Z").unwrap();
        assert_eq!(z.move_marker(0, -1), Err(EditError::Negative));
    }
}
// ---- STRIASOURCEPURGE (LEDGER SR9350): drop the sources no clip plays, every id kept (named tail block) ----
// ONE op for the editor's `purge-unused`: the sources [`Timeline::unused_sources`] lists are removed and NO id is
// renumbered (a face's media table and the kernel's reels are keyed by `SourceId`, so a clip keeps naming its own reel).
// Nothing unused is refused by name (`EditError::NothingUnused`). The EDL writer names reels, so the text round-trips.
impl Timeline {
    /// STRIASOURCEPURGE: the timeline without the sources no clip plays (ids kept); `EditError::NothingUnused` when none.
    pub fn purge_unused(&self) -> Result<Timeline, EditError> {
        let gone = self.unused_sources();
        if gone.is_empty() {
            return Err(EditError::NothingUnused);
        }
        let mut tl = self.clone();
        tl.sources.retain(|s| !gone.contains(&s.id));
        tl.validate()?;
        Ok(tl)
    }
}
// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): every gap on every track closed (named tail block) ----
// `close_gaps_tracks` folds STRIAGAPCLOSEALL's `close_gaps` over the tracks on one working value (a track with no gap is
// skipped; the first refusal refuses the whole op; no gap on any track is `Gap`). Tracks closing by different amounts can
// move an audio cut away from the video transition it pairs with (NLE3b's `crossfade_of`, NLEXFADEPOWER's `black_pair`),
// so `pairs_kept` reads every audio clip's fades through `crossfade_at` / `fade_to_silence` before and after: any fade that
// vanishes, appears or changes refuses the op by name (`EditError::Pairing`), never a silently broken pairing.
impl Timeline {
    /// STRIAGAPCLOSETRACKS: every gap of every track closed (the leading ones included). Refused: no gap on any track
    /// (`Gap`), whatever one [`Timeline::close_gaps`] refuses, and a paired audio fade that would come apart (`Pairing`).
    pub fn close_gaps_tracks(&self) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut closed = false;
        for t in 0..self.tracks.len() {
            if tl.track_gaps(t).is_empty() {
                continue;
            }
            tl = tl.close_all_gaps(t)?; // SR9837 (a): STRIAGAPCLOSEALL's close_gaps, renamed close_all_gaps by the fold (SR857 keeps close_gaps)
            closed = true;
        }
        if !closed {
            return Err(EditError::Gap);
        }
        self.pairs_kept(&tl)?; if self.link_split(&tl).is_some() { return Err(EditError::LinkSplit); } // STRIAGAPTRACKSLINK (SR9813): a linked clip moving apart from its group refuses the whole act (file tail)
        Ok(tl)
    }

    /// STRIAGAPCLOSETRACKS: every audio clip's head fade and fade to silence read the same (`dur`, `curve`, `partner`) on
    /// `after` as on `self`, else `Pairing`. Clip indices are stable: a close only moves clips, their order kept.
    fn pairs_kept(&self, after: &Timeline) -> Result<(), EditError> {
        let key = |x: Crossfade| (x.dur, x.curve, x.partner);
        for (ti, t) in self.tracks.iter().enumerate().filter(|(_, t)| t.kind == Kind::Audio) {
            for ci in 0..t.clips.len() {
                let fades = |tl: &Timeline| (tl.crossfade_at(ti, ci).map(key), tl.fade_to_silence(ti, ci).map(key));
                if fades(self) != fades(after) {
                    return Err(EditError::Pairing);
                }
            }
        }
        Ok(())
    }
}
// ---- STRIACHANGEDNOTE (LEDGER SR9360): how many tracks differ between two timelines (named tail block) ----
// [`Timeline::tracks_differing`] counts the tracks the parent's per-track comparison (`track_first_difference`) finds
// unequal, plus every track on one side only; differences that are not per track (sources, time base, marks, audio
// crossfades) count none. The face word `changed` words it beside [`Timeline::first_difference`].

impl Timeline {
    /// STRIACHANGEDNOTE: how many tracks differ between `self` and `other` (0 when every track is equal).
    pub fn tracks_differing(&self, other: &Timeline) -> usize {
        self.differing_tracks(other).len()
    }
}

// ---- STRIACHANGEDDETAIL (LEDGER SR9402): which tracks differ, and what differs off the tracks (named tail block) ----
// [`Timeline::differing_tracks`] lists the track indices the parent's per-track comparison (`track_first_difference`)
// finds unequal, then every track on one side only ([`Timeline::tracks_differing`] is its length).
// [`Timeline::off_track_difference`] names the first field off the tracks that differs, in `first_difference`'s order and
// through its comparisons: the time base, the sources, the audio crossfades (`first_at_difference`), the export marks.

impl Timeline {
    /// STRIACHANGEDDETAIL: the indices of the tracks that differ between `self` and `other`, ascending (empty when every
    /// track is equal); a track on one side only is listed by its index on that side.
    pub fn differing_tracks(&self, other: &Timeline) -> Vec<usize> {
        let mut v: Vec<usize> = self.tracks.iter().zip(other.tracks.iter()).enumerate().filter(|(_, (x, y))| track_first_difference(x, y).is_some()).map(|(i, _)| i).collect();
        v.extend(self.tracks.len().min(other.tracks.len())..self.tracks.len().max(other.tracks.len()));
        v
    }
    /// STRIACHANGEDDETAIL: the first field off the tracks that differs (`"time base"`, `"sources"`, `"crossfades"`,
    /// `"marks"`); `None` when all four are equal.
    pub fn off_track_difference(&self, other: &Timeline) -> Option<&'static str> {
        self.off_track_differences(other).first().copied()
    }
}

// ---- STRIACHANGEDALL (LEDGER SR9432): every field off the tracks that differs (named tail block) ----
// [`Timeline::off_track_differences`] lists EVERY field off the tracks that differs, through the comparisons
// `first_difference` uses and in its order: the time base, the sources, the audio crossfades (`first_at_difference`),
// the export marks. [`Timeline::off_track_difference`] is its first element.

impl Timeline {
    /// STRIACHANGEDALL: every field off the tracks that differs (`"time base"`, `"sources"`, `"crossfades"`, `"marks"`,
    /// in that order); empty when all four are equal.
    pub fn off_track_differences(&self, other: &Timeline) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.tb != other.tb {
            v.push("time base");
        }
        if self.sources != other.sources {
            v.push("sources");
        }
        if first_at_difference(&self.audio_xfades, &other.audio_xfades, |x| x.at).is_some() {
            v.push("crossfades");
        }
        if self.marks != other.marks {
            v.push("marks");
        }
        v
    }
}
// ---- STRIAATTRSCLIP (LEDGER SR9358): the attrs clipboard values and paste (named tail block) ----
// NLE-ATTRS-CLIPBOARD. [`ClipAttrs`] is one clip's attribute values (the families [`MatchAttrs`] names; never a whole
// `Clip`), the opacity points held head-relative ([`Clip::attrs`] to, [`Clip::keys_rel`] from). `attrs-copy` (editor.rs)
// keeps them in ONE editor slot outside the document; [`Timeline::paste_attrs`] writes them onto every clip of a set
// through the SAME per-target body `match_attrs` uses (`attrs_onto`). The notes go through the parent's `attrs_note`.

/// STRIAATTRSCLIP: one clip's attribute values, the opacity points on ticks relative to the clip's head.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipAttrs {
    /// `gain_cdb`.
    pub gain_cdb: i32,
    /// `fade_in`.
    pub fade_in: i64,
    /// `fade_out`.
    pub fade_out: i64,
    /// `opacity`.
    pub opacity: u8,
    /// `opacity_keys`, each tick the distance from the clip's head (may be negative before `src_in`).
    pub keys: OpacityKeys,
}

impl Clip {
    /// STRIAATTRSCLIP: this clip's attribute values, the points head-relative (through [`Clip::key_at`]).
    pub fn attrs(&self) -> ClipAttrs {
        let keys = self.opacity_keys.iter().fold(OpacityKeys::NONE, |ks, (k, pct)| ks.with(self.key_at(k) - self.at, pct).unwrap_or(ks));
        ClipAttrs { gain_cdb: self.gain_cdb, fade_in: self.fade_in, fade_out: self.fade_out, opacity: self.opacity, keys }
    }
    /// STRIAATTRSCLIP: head-relative points `rel` placed on this clip's source ticks (through [`Clip::key_tick`]).
    pub fn keys_rel(&self, rel: OpacityKeys) -> OpacityKeys {
        rel.iter().fold(OpacityKeys::NONE, |ks, (d, pct)| ks.with(self.key_tick(self.at + d), pct).unwrap_or(ks))
    }
}

impl Timeline {
    /// STRIAATTRSCLIP: the families `f` of the values `v` onto EVERY clip of `to` as ONE edit; refused whole by the first
    /// op's named error, and `EditError::Attrs` when `opacity` alone finds no video target.
    pub fn paste_attrs(&self, to: &[(usize, usize)], v: &ClipAttrs, f: MatchAttrs) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        let mut video = false;
        for &q in to {
            tl = Timeline::attrs_onto(tl, q, v, f, &mut video)?;
        }
        if f.opacity && !f.gain && !f.fades && !video {
            return Err(EditError::Attrs);
        }
        Ok(tl)
    }
    /// STRIAATTRSCLIP: the success note of `attrs-paste`: `attrs-paste: <families> onto <n> clip(s)`.
    pub fn attrs_paste_note(&self, to: &[(usize, usize)], f: MatchAttrs) -> String {
        self.attrs_note("attrs-paste", "onto", to, f)
    }
    /// STRIAATTRSCLIP: the success note of `attrs-copy`: `attrs-copy: <families> from 1 clip` (opacity left out for audio).
    pub fn attrs_copy_note(&self, from: (usize, usize)) -> String {
        self.attrs_note("attrs-copy", "from", &[from], MatchAttrs::ALL)
    }
}

// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): the spans empty on every track closed (named tail block) ----
// `common_gaps` intersects every track's empty spans, read off STRIAGAPWORDS' one scan `track_gaps` plus the track's open
// tail past its last clip (a shorter track is empty there too); a track with no clip constrains nothing, and the span past
// every track's last clip is no gap. `close_common_gaps` closes each common span LAST first on one working value: every
// clip on every track at or after the span's end moves earlier by the span's length in ONE `move_riding` (the one riding
// recipe, picks across tracks), so sync holds; STRIAGAPCLOSETRACKS' `pairs_kept` guards the result. No common span is
// `Gap`; the first refusal refuses the whole op (nothing changes).
impl Timeline {
    /// STRIAGAPCLOSESYNC: the spans `(start, end)` no clip covers on ANY track (each ends where some track's clip starts),
    /// ascending; none when no track holds a clip.
    pub fn common_gaps(&self) -> Vec<(i64, i64)> {
        let mut common: Option<Vec<(i64, i64)>> = None;
        for t in 0..self.tracks.len() {
            let Some(end) = self.tracks[t].clips.iter().map(|c| c.end()).max() else { continue };
            let mut empty = self.track_gaps(t);
            empty.push((end, i64::MAX));
            common = Some(match common {
                None => empty,
                Some(run) => {
                    let mut out = Vec::new();
                    for &(a, b) in &run {
                        for &(c, d) in &empty {
                            let (lo, hi) = (a.max(c), b.min(d));
                            if lo < hi {
                                out.push((lo, hi));
                            }
                        }
                    }
                    out
                }
            });
        }
        common.unwrap_or_default().into_iter().filter(|&(_, b)| b != i64::MAX).collect()
    }

    /// STRIAGAPCLOSESYNC: every span empty on every track ([`Timeline::common_gaps`]) closed, every later clip on every
    /// track moving earlier by the same amount. Refused: no common span (`Gap`), a black edge or a cut that cannot ride
    /// (`Transition`), a paired audio fade that would come apart (`Pairing`), and whatever `validate` refuses.
    pub fn close_common_gaps(&self) -> Result<Timeline, EditError> {
        let spans = self.common_gaps();
        if spans.is_empty() {
            return Err(EditError::Gap);
        }
        let mut tl = self.clone();
        for &(a, b) in spans.iter().rev() {
            let picks: Vec<(usize, usize)> = tl.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().enumerate().filter(|(_, c)| c.at >= b).map(move |(i, _)| (t, i))).collect();
            tl = tl.move_riding(&picks, a - b)?.ride_markers(a, b)?; // STRIAGAPSYNCMARKERS (SR9812): the markers ride the same span (file tail)
        }
        self.pairs_kept(&tl)?;
        Ok(tl)
    }
}
// ---- STRIACLIPSBUTT (LEDGER SR9386): butt the selected clips on each track (named tail block) ----
// `butt` (editor.rs tail): on every track holding two or more picks, the first pick stays and each later pick moves so
// its start meets the end of the pick before it (the anchor computed per clip in track order from the running end),
// through the parent's ONE per-pick align (`align_each`, one pick per call so its one-per-track guard never fires) on
// ONE working value; every move is leftward, so it reorders only indices at or below the moved pick and the later
// picks' indices stay valid. An unselected clip between two consecutive picks refuses the whole word as `Overlap`
// before any move (clip order on a track never changes); a pick on a track alone is left out; none left `AlignNone`.
impl Timeline {
    /// STRIACLIPSBUTT: each track's picks butted against the pick before, as one value; returns it and each landing
    /// `(track, at)` (the primary's first, so the editor's landing keeps the primary on its own clip).
    pub fn butt(&self, picks: &[(usize, usize)], primary: Option<(usize, usize)>) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        let mut picks = picks.to_vec();
        picks.sort_unstable();
        picks.dedup();
        let busy: Vec<(usize, usize)> = picks.iter().copied().filter(|&(t, _)| picks.iter().filter(|p| p.0 == t).count() > 1).collect();
        if busy.is_empty() {
            return Err(EditError::AlignNone);
        }
        if busy.windows(2).any(|w| w[0].0 == w[1].0 && w[1].1 != w[0].1 + 1) {
            return Err(EditError::Overlap);
        }
        let mut tl = self.clone();
        let mut landed = Vec::with_capacity(busy.len());
        let mut cursor: Option<(usize, i64)> = None;
        for (t, i) in busy {
            let c = *self.tracks.get(t).ok_or(EditError::NoTrack)?.clips.get(i).ok_or(EditError::NoClip)?;
            let at = match cursor {
                Some((u, end)) if u == t => end,
                _ => c.at,
            };
            cursor = Some((t, at + c.len()));
            let (next, one) = tl.align_each(alloc::vec![(t, i)], |_| at)?;
            tl = next;
            for l in one {
                if primary == Some((t, i)) { landed.insert(0, l) } else { landed.push(l) }
            }
        }
        Ok((tl, landed))
    }
}
// ---- STRIAATTRSSHOW (LEDGER SR9403): the values text of the `attrs` word (named tail block) ----
// NLE-ATTRS-SHOW. [`ClipAttrs::text`] is THE ONE writer of a clip's attribute values as the face's note shows them
// (`gain -6.0 dB, fades 2/3, opacity 50%, 2 points`): the gain in dB with one decimal (centi-dB rounded half away from
// zero, `+` on a positive gain), the fades in ticks, the opacity parts only when `video` (the opacity family does not
// apply to an audio clip), the points part only when there are points. Callers read the values through [`Clip::attrs`].

impl ClipAttrs {
    /// STRIAATTRSSHOW: these values as the `attrs` note's text; the opacity parts left out unless `video`.
    pub fn text(&self, video: bool) -> String {
        let t = (self.gain_cdb.unsigned_abs() + 5) / 10;
        let sign = if t == 0 { "" } else if self.gain_cdb < 0 { "-" } else { "+" };
        let mut s = alloc::format!("gain {sign}{}.{} dB, fades {}/{}", t / 10, t % 10, self.fade_in, self.fade_out);
        if video {
            s.push_str(&alloc::format!(", opacity {}%", self.opacity));
            let k = self.keys.len();
            if k > 0 {
                s.push_str(&alloc::format!(", {k} point{}", if k == 1 { "" } else { "s" }));
            }
        }
        s
    }
}
// ---- STRIATRACKCUTMARKS (LEDGER SR9407): one track's marked span removed and closed (named tail block) ----
// `cut_track_span(track, lo, hi)` removes, on `track`, the clips wholly inside `lo..=hi` through SR9359's
// `clear_track_span` (THE removal rule: the joins on their cuts go with them), then moves every later clip of that track
// (`at >= hi`) earlier by `hi - lo` on `move_pair`'s road: a bare copy, ONE `move_many`, the transitions and explicit audio
// crossfades carried by ONE `retarget_transitions`, then `validate`. A clip straddling `lo` or `hi` refuses the whole op
// (`EditError::Straddle`): closing the span would cut it. After that refusal every remaining clip ends at or before `lo`
// or starts at or after `hi`, so the shift cannot overlap. Every other track stays byte-identical (its clips do not move;
// the matcher finds each cut at distance 0). A to-black at `lo` / from-black at `hi` the close would butt is refused
// `Transition` by the matcher. Owed: NLE-TRACK-CUT-MARKS-SPLIT, NLE-TRACK-CUT-MARKS-SYNC.
impl Timeline {
    /// STRIATRACKCUTMARKS: `track` without the clips wholly inside `lo..=hi` and the span closed (the later clips moved
    /// earlier by `hi - lo`); `EditError::NoTrack` past the end, `EditError::Straddle` when a clip crosses `lo` or `hi`.
    pub fn cut_track_span(&self, track: usize, lo: i64, hi: i64) -> Result<Timeline, EditError> {
        let tr = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        if tr.clips.iter().any(|c| [lo, hi].iter().any(|&t| c.at < t && t < c.end())) {
            return Err(EditError::Straddle);
        }
        let cleared = self.clear_track_span(track, lo, hi)?;
        let later: Vec<(usize, usize)> =
            cleared.tracks[track].clips.iter().enumerate().filter(|(_, c)| c.at >= hi).map(|(i, _)| (track, i)).collect();
        if later.is_empty() {
            return Ok(cleared);
        }
        let mut bare = cleared.clone();
        for t in &mut bare.tracks {
            t.transitions.clear();
        }
        bare.audio_xfades.clear();
        let mut tl = bare.move_many(&later, lo.saturating_sub(hi))?;
        tl.retarget_transitions(&cleared)?;
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIATRACKCUTSPLIT (LEDGER SR9435): one track's marked span cut at the marks and closed (named tail block) ----
// `cut_track_span_split(track, lo, hi)` splits, on `track`, the clip strictly spanning `lo` and then the one strictly spanning
// `hi` through THE split op `Timeline::split` (its own `validate` is the refusal: a split leaving a transition or crossfade
// without its handle fails as a split does), then runs SR9407's `cut_track_span` on the result, unchanged. A clip spanning
// both marks is split twice and its middle goes. With no straddler the result is `cut_track_span`'s exactly.
impl Timeline {
    /// STRIATRACKCUTSPLIT: `track` cut at `lo` and `hi`, the clips wholly inside removed and the span closed;
    /// `EditError::NoTrack` past the end, the split's own refusal when a cut would break a join.
    pub fn cut_track_span_split(&self, track: usize, lo: i64, hi: i64) -> Result<Timeline, EditError> {
        self.tracks.get(track).ok_or(EditError::NoTrack)?;
        let mut tl = self.clone();
        for t in [lo, hi] {
            if tl.tracks[track].clips.iter().any(|c| c.at < t && t < c.end()) {
                tl = tl.split(track, t)?;
            }
        }
        tl.cut_track_span(track, lo, hi)
    }
}
// ---- STRIATRANSITIONINFOMORE (LEDGER SR9460): a transition's two clips (named tail block) ----
// The predicate pair the transition ops inline (`validate_transitions`: the clip ENDING at the cut is the outgoing, the clip
// STARTING at it the incoming), lifted by name; the face's `transition-info` note reads it. Owed NLE-TRANSITION-CLIPS-LIFT:
// the inlined copies (lib.rs `validate_transitions` / `validate_audio_xfades` / `black_cut` / `moved_cut`, schedule.rs,
// edl.rs) onto this fn.
impl Track {
    /// STRIATRANSITIONINFOMORE: the cut at tick `at`'s (outgoing, incoming) clips: the clip ending at `at`, the clip starting
    /// there (`None`: black, a transition from / to black).
    pub fn transition_clips(&self, at: i64) -> (Option<&Clip>, Option<&Clip>) {
        (self.clips.iter().find(|c| c.end() == at), self.clips.iter().find(|c| c.at == at))
    }
}
// ---- STRIACLIPSATWALK (LEDGER SR9481): the clips under one tick, in the walk order (named tail block) ----
// NLE-SELECT-HERE-ONE-WALK. THE track walk the words that ask "what is under the playhead" share: video tracks from the
// top down, then audio from A1, ONE `Timeline::clip_at` per track; the picks `(track, clip)` in that order. Its callers:
// editor.rs `EditorState::select_here` (SR9461) and the host face's `playhead_info_line` (SR9438). The schedule's own
// `top` (and the kernel Player's `shown_clip`) pick only the top video clip and walk audio from the top: owed
// NLE-CLIPS-AT-TOP, built by SR9830: schedule.rs `top` skips off clips; this listing keeps its order.
impl Timeline {
    /// STRIACLIPSATWALK: every clip showing tick `t`, video tracks from the top down then audio from A1.
    pub fn clips_at(&self, t: i64) -> Vec<(usize, usize)> {
        let video = (0..self.tracks.len()).rev().filter(|&i| self.tracks[i].kind == Kind::Video);
        let audio = (0..self.tracks.len()).filter(|&i| self.tracks[i].kind == Kind::Audio);
        video.chain(audio).filter_map(|i| Some((i, self.clip_at(i, t)?))).collect()
    }
}
// ---- STRIAPANRATEEDGE (LEDGER SR10024): the one rule for where a point is shown (named tail block) ----
// A point on source tick `k` is SHOWN only when `k` is inside the clip's source window `src_in..src_out`, at the first tick
// that plays it kept inside the clip ([`Clip::key_shown`]: `key_at(k)` clamped to `end() - 1`), so a source tick a fast clip
// skips at its last step shows on the clip's last tick. Every point mark reads [`Clip::shown_at`] (paint, grab, navigation);
// a VALUE reading does not (`schedule::dips` keeps `key_at`: a point no tick plays is no dip).
impl Clip {
    /// STRIAPANRATEEDGE: the first timeline tick that plays source tick `k`, kept inside the clip (the one clamp).
    pub fn key_shown(&self, k: i64) -> i64 {
        self.key_at(k).min((self.end() - 1).max(self.at))
    }
    /// STRIAPANRATEEDGE: THE timeline tick a point on source tick `k` is shown at; `None` outside the clip's source window.
    pub fn shown_at(&self, k: i64) -> Option<i64> {
        (self.src_in..self.src_out).contains(&k).then(|| self.key_shown(k))
    }
}
// ---- STRIARATELANDINGZERO (LEDGER SR10037): a point dragged with no travel stays put (named tail block) ----
// `key_tick(key_at(k))` is `k` only when a tick plays `k`: at 2x a point on skipped source tick 5 (first played at 13, which
// plays 6) landed on 6 with no travel. A point drag's landing reads [`Clip::key_moved`]: no travel keeps the point, any other
// travel is the old `key_tick(key_at(k) + dt)` (2x, 5 dragged +1 still lands on 8). The pan and opacity point landings
// (view.rs `pan_point_target`, `opacity_key_landing`) read it; the gain envelope landing (SR10009) is the fold's one line.
impl Clip {
    /// STRIARATELANDINGZERO: THE source tick a point on source tick `k` lands on when dragged `dt` timeline ticks: `k`
    /// itself with no travel (a skipped point stays put), else the tick `dt` past the first tick that plays it.
    pub fn key_moved(&self, k: i64, dt: i64) -> i64 {
        if dt == 0 { k } else { self.key_tick(self.key_at(k) + dt) }
    }
}
// ---- STRIAGAINENVRATE (LEDGER SR10009): the envelope's run break over a source span (named tail block) ----
// A gain point lives on a SOURCE tick and is read through the parent's one clock pair (`Clip::key_tick`, `Clip::key_at`,
// SR9972): the heard envelope (schedule.rs `genv_scale`), the paint, the press, the landing, the snap, the `env` words and
// the face notes. A run's two edges are the envelope at `key_tick(t)` and `key_tick(t + 1)`, so tick `t` changes the gain
// when ANY ramping segment meets the source span between them: [`GainEnv::ramps_over`] is that test (schedule.rs
// `env_piece` and `under_piece`). A reversed tick plays its span downward; a tick above 1x spans more than one source
// tick (a short ramp inside it still breaks the run); below 1x the span can be one tick. At 1x forward
// `ramps_over(a, a + 1)` is `ramps(a)`, so every 1x forward run is the same as before.

impl GainEnv {
    /// STRIAGAINENVRATE: true when a RAMPING segment `[p0, p1)` (two neighbouring points of different value) meets the
    /// source span between `a` and `b`: `[lo, max(hi, lo + 1))` with `lo` / `hi` the smaller / larger of the two.
    pub fn ramps_over(&self, a: i64, b: i64) -> bool {
        let (lo, hi) = (a.min(b), a.max(b));
        let hi = hi.max(lo + 1);
        self.points().windows(2).any(|w| w[0].0 < hi && lo < w[1].0 && w[0].1 != w[1].1)
    }
}

#[cfg(test)]
mod striagainenvrate_tests {
    use super::*;

    /// `ramps_over(a, a + 1)` is `ramps(a)` (1x forward); a reversed span (14 down to 13) and a 2x span (10 to 12) meet
    /// the ramps a single-tick test misses; a span past the last point meets none (written, not run).
    #[test]
    fn striagainenvrate_ramps_over() {
        let e = GainEnv::EMPTY.with(10, -600).unwrap().with(14, 0).unwrap();
        for a in 0..30 {
            assert_eq!(e.ramps_over(a, a + 1), e.ramps(a), "1x forward at {a}");
            assert_eq!(e.ramps_over(a, a), e.ramps(a), "a one-tick span at {a}");
        }
        assert!(!e.ramps(14) && e.ramps_over(14, 13), "reversed: 14 down to 13 meets the ramp");
        assert!(!e.ramps_over(15, 16) && !e.ramps_over(16, 15));
        let s = GainEnv::EMPTY.with(11, -600).unwrap().with(12, 0).unwrap();
        assert!(!s.ramps(10) && !s.ramps(12) && s.ramps_over(10, 12), "2x: the short ramp inside the span");
        let flat = GainEnv::EMPTY.with(2, -600).unwrap().with(8, -600).unwrap();
        assert!(!flat.ramps_over(0, 20), "a flat pair never ramps");
    }
}
// ---- STRIACLIPSWAPEDGEOUTER (LEDGER SR9983): a from / to-black on the outer run edges is carried (named tail block) ----
// NLE-CLIP-SWAP-EDGE-OUTER. `swap_runs` keeps the span (the later run starts where the earlier did, the earlier ends where
// the later did), so neither OUTER edge tick moves. A transition FROM black on the span's head (clip `lo`) or TO black on
// its tail (clip `hi - 1`) of a video track stays on that tick with its kind, length, ease and ask kept: after the swap
// the fade from / to black is on a different clip than before (the clip now at that edge). `retarget_transitions` would
// follow the old clip by its source edge, so the transition is taken out of the retarget's `before` (SR9246's
// `swap_retarget` runs on that copy) and set back on its tick; the model's handle check (`validate_transitions`: the new
// incoming's length, the new outgoing's handle) runs on the track, a refusal named `EditError::Swap`. A plain transition on
// an outer edge, butted to a clip outside the runs, is carried the same way (STRIACLIPSWAPEDGEPLAIN SR10162); a black one of the gap between the runs moves with its gap (STRIACLIPSWAPEDGEGAP SR10104).
impl Timeline {
    /// STRIACLIPSWAPEDGEOUTER: true when `x` on VIDEO `track` is a from-black on clip `lo`'s head or a to-black on clip `hi - 1`'s tail,
    /// or a black fade of the gap between runs `lo..mid` / `mid..hi` (STRIACLIPSWAPEDGEGAP SR10104), or a plain one on clip `lo`'s head or clip `hi - 1`'s tail (STRIACLIPSWAPEDGEPLAIN SR10162); named for what it does, an outer record the swap carries (STRIASWAPOUTERNAME SR10167; the old name said black only).
    fn swap_outer_carried(&self, track: usize, lo: usize, mid: usize, hi: usize, x: &Transition) -> bool {
        let Some(t) = self.tracks.get(track) else { return false };
        let (Some(h), Some(e)) = (t.clips.get(lo), hi.checked_sub(1).and_then(|i| t.clips.get(i))) else { return false };
        let plain = !x.from_black && !x.to_black && (x.at == h.at || x.at == e.end()); // STRIACLIPSWAPEDGEPLAIN (SR10162): a plain transition on an outer edge, butted to a clip outside the runs
        t.kind == Kind::Video && (plain || (x.from_black && x.at == h.at) || (x.to_black && x.at == e.end()) || self.swap_gap(track, mid).is_some_and(|(s, g)| gap_black(x, s, g)))
    }

    /// STRIACLIPSWAPEDGEOUTER: `swap_runs`' retarget of `tl` from `self`, keeping the outer transitions on their ticks (see the block);
    /// a gap's black fade on the new gap's edge (STRIACLIPSWAPEDGEGAP SR10104).
    fn swap_retarget_outer(&self, tl: &mut Timeline, track: usize, lo: usize, mid: usize, hi: usize) -> Result<(), EditError> {
        let outer: Vec<Transition> = self.tracks[track].transitions.iter().filter(|x| self.swap_outer_carried(track, lo, mid, hi, x)).copied().collect();
        if outer.is_empty() {
            return self.swap_retarget(tl, track, lo, mid, hi);
        }
        let mut before = self.clone();
        before.tracks[track].transitions.retain(|y| !outer.contains(y));
        before.swap_retarget(tl, track, lo, mid, hi)?;
        let outer: Vec<Transition> = outer.iter().map(|x| Transition { at: self.swap_black_tick(tl, track, lo, mid, hi, x), ..*x }).collect(); // STRIACLIPSWAPEDGEGAP (SR10104): a gap's black fade onto the new gap's edge (file tail)
        let tr = &mut tl.tracks[track].transitions;
        tr.extend(outer);
        tr.sort_by_key(|y| y.at);
        tl.validate_transitions(&tl.tracks[track]).map_err(|_| EditError::Swap)
    }
}
// ---- STRIAMULTISELECTTRACKMOVEXFADEDEST (LEDGER SR9996): a carried cut against a busy destination (named tail block) ----
// SR998's `carry_cuts` now lays the picked clips, their carried transitions and carried audio crossfades at their LANDED
// ticks, so the one matcher (`moved_cut`) reads the carried clip, never a destination clip that started or ended at the
// cut's OLD tick (which refused `Transition` a legal landing). A clip still sharing a tick with the landed set overlaps it
// in the result too: `landing_clear` refuses that landing by its true name, `Overlap`, before the matcher runs (a landing
// both negative and overlapping therefore reads `Overlap`, which is true). `validate` stays the one gate.
impl Timeline {
    /// `Err(Overlap)` when any track's (sorted) clips overlap; the caller has just sorted every track.
    fn landing_clear(&self) -> Result<(), EditError> {
        for t in &self.tracks {
            if t.clips.windows(2).any(|w| w[0].end() > w[1].at) {
                return Err(EditError::Overlap);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod striamultiselecttrackmovexfadedest_tests {
    use super::*;

    /// V1 (track 0): A 0..10 at 0, B 0..10 at 10, a 4-tick dissolve on the cut at 10; A1 (track 1) empty; V2 (track 2)
    /// holds `dest` (source C).
    fn video(dest: Option<(i64, i64)>) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        let c = tl.add_source("C", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        if let Some((len, at)) = dest {
            tl.tracks[2].clips = alloc::vec![Clip::new(c, 0, len, at)];
        }
        tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap()
    }

    fn ats(tl: &Timeline, k: usize) -> Vec<i64> {
        tl.tracks[k].clips.iter().map(|c| c.at).collect()
    }

    #[test]
    fn striamultiselecttrackmovexfadedest_dest_clip_at_old_cut_tick_carried() {
        let moved = video(Some((20, 10))).move_many_track(&[(0, 0), (0, 1)], 2, 30).expect("D 10..30 starts at the old cut tick");
        assert!(moved.tracks[0].clips.is_empty() && moved.tracks[0].transitions.is_empty());
        assert_eq!(ats(&moved, 2), alloc::vec![10, 30, 40]);
        let xs: Vec<(i64, i64)> = moved.tracks[2].transitions.iter().map(|x| (x.at, x.dur)).collect();
        assert_eq!(xs, alloc::vec![(40, 4)], "the dissolve rides to the landed cut");
    }

    #[test]
    fn striamultiselecttrackmovexfadedest_dest_clip_ending_at_old_cut_tick_carried() {
        let moved = video(Some((10, 0))).move_many_track(&[(0, 0), (0, 1)], 2, 30).expect("D 0..10 ends at the old cut tick");
        assert_eq!(ats(&moved, 2), alloc::vec![0, 30, 40]);
        let xs: Vec<(i64, i64)> = moved.tracks[2].transitions.iter().map(|x| (x.at, x.dur)).collect();
        assert_eq!(xs, alloc::vec![(40, 4)]);
    }

    #[test]
    fn striamultiselecttrackmovexfadedest_audio_xfade_carried_past_dest_clip() {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        let c = tl.add_source("C", 50);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
        tl.tracks[2].clips = alloc::vec![Clip::new(c, 0, 20, 10)];
        let tl = tl.add_audio_xfade(0, 10, 4, Curve::EqualPower).unwrap();
        let moved = tl.move_many_track(&[(0, 0), (0, 1)], 2, 30).expect("A2's clip at the old cut tick");
        let xs: Vec<(usize, i64, i64)> = moved.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect();
        assert_eq!(xs, alloc::vec![(2, 40, 4)]);
        assert_eq!(ats(&moved, 2), alloc::vec![10, 30, 40]);
    }

    #[test]
    fn striamultiselecttrackmovexfadedest_landing_on_dest_clip_is_overlap() {
        assert_eq!(video(Some((10, 40))).move_many_track(&[(0, 0), (0, 1)], 2, 30), Err(EditError::Overlap), "B lands on D at 40");
        assert_eq!(video(None).move_many_track(&[(0, 1)], 2, 5), Err(EditError::Transition), "half picked, no overlap: SR998 kept");
    }
}

// ---- STRIAEXPORTPRESETEDLCOLON (LEDGER SR9970): the one preset name rule (named tail block) ----
// SR9234 owed NLE-EXPORT-PRESET-EDLCOLON: the save word refused a `:` / `,` preset name but an EDL could still carry one.
// This is THE rule both readers call: the host face's save check (`stria::nle_face` `preset_name_refusal`) and the face's
// open note (`Face::with_doc`). The EDL read (`edl::export_comment`) still takes such a name, so a document holding one
// opens on the host and in the kernel Player alike; the face names it at open.

/// STRIAEXPORTPRESETEDLCOLON (SR9970): true when stria-view's `--do` cannot carry `name` (it splits its script on `,`
/// and each token on `:`).
pub fn preset_name_unreachable(name: &str) -> bool {
    name.contains([':', ','])
}

#[cfg(test)]
mod striaexportpresetedlcolon_tests {
    use super::preset_name_unreachable;

    /// STRIAEXPORTPRESETEDLCOLON M3: a `:` or `,` anywhere flags the name; any other name (quotes, spaces, empty) is carried.
    #[test]
    fn striaexportpresetedlcolon_name_rule() {
        for name in ["a:b", "a,b", ":", ",", "Daily cut:"] {
            assert!(preset_name_unreachable(name), "{name}");
        }
        for name in ["Daily cut", "Take \"1\"", "", "a;b"] {
            assert!(!preset_name_unreachable(name), "{name}");
        }
    }
}

// ---- STRIASPEEDPITCHPRESERVE (LEDGER SR9921): a rated clip that keeps its pitch — the flag, its range and its one op (named tail block) ----
// `Clip.keep_pitch` asks the render to hear a rated clip at its own pitch: Stria's one mix reads it at 1x through THE
// `Aud::take_at` and stretches it with audio_core's ONE time stretch (`stretch::Wsola`, a time-domain WSOLA, not a phase
// vocoder: it exists, and a second stretch would be a second mechanism). Wsola serves 0.25x..4x forward only, so `validate`
// refuses a kept pitch on a reversed clip or one outside that range (`EditError::Pitch`); a 1x kept clip is heard as before.

/// STRIASPEEDPITCHPRESERVE: the slowest speed a kept pitch is heard at (Q16.16; audio_core `stretch::MIN_RATE` 0.25).
pub const PITCH_MIN_Q16: u32 = 0x4000;
/// STRIASPEEDPITCHPRESERVE: the fastest speed a kept pitch is heard at (Q16.16; audio_core `stretch::MAX_RATE` 4.0).
pub const PITCH_MAX_Q16: u32 = 0x4_0000;

impl Clip {
    /// STRIASPEEDPITCHPRESERVE: the clip may keep its pitch: forward, at a speed inside [`PITCH_MIN_Q16`]..=[`PITCH_MAX_Q16`].
    pub fn pitch_kept_ok(&self) -> bool {
        !self.reverse && (PITCH_MIN_Q16..=PITCH_MAX_Q16).contains(&self.rate_q16)
    }
}

impl Timeline {
    /// STRIASPEEDPITCHPRESERVE: clip `idx` of `track` keeping its pitch (`true`) or at tape pitch; its `at`, window, rate
    /// and length stay. Refused by name: `NoTrack` / `NoClip`; `Pitch` (reversed, or outside 0.25x..4x) through `validate`.
    pub fn set_keep_pitch(&self, track: usize, idx: usize, keep: bool) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        clip_mut(&mut tl, track, idx)?.keep_pitch = keep;
        tl.validate()?;
        Ok(tl)
    }
}

#[cfg(test)]
mod striaspeedpitchpreserve_tests {
    extern crate std;
    use super::*;
    use crate::editor::EditorState;

    /// A1 on source A (200): `clips` laid as given.
    fn tl(clips: Vec<Clip>) -> Timeline {
        let mut tl = Timeline::new(25);
        tl.add_source("A", 200);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = clips;
        tl
    }

    fn a(src_in: i64, src_out: i64, at: i64) -> Clip {
        Clip::new(SourceId(0), src_in, src_out, at)
    }

    #[test]
    fn striaspeedpitchpreserve_flag_toggles_and_refuses_reverse_and_range() {
        assert!(!a(0, 10, 0).keep_pitch, "a new clip is at tape pitch");
        let base = tl(alloc::vec![a(0, 20, 0).at_rate(0x2_0000)]);
        let kept = base.set_keep_pitch(0, 0, true).unwrap();
        assert!(kept.tracks[0].clips[0].keep_pitch);
        assert_eq!(kept.tracks[0].clips[0].len(), base.tracks[0].clips[0].len(), "the length stays");
        assert!(!kept.set_keep_pitch(0, 0, false).unwrap().tracks[0].clips[0].keep_pitch);
        assert_eq!(kept.set_reverse(0, 0, true), Err(EditError::Pitch), "a reversed clip cannot keep its pitch");
        assert_eq!(kept.set_rate(0, 0, 0x8_0000), Err(EditError::Pitch), "8x is past the stretch's range");
        assert_eq!(kept.set_rate(0, 0, 0x2000), Err(EditError::Pitch), "1/8x is below it");
        assert!(kept.set_rate(0, 0, 0x4_0000).is_ok(), "4x is inside");
        let rev = tl(alloc::vec![a(0, 20, 0).reversed(true)]);
        assert_eq!(rev.set_keep_pitch(0, 0, true), Err(EditError::Pitch));
        assert_eq!(base.set_keep_pitch(3, 0, true), Err(EditError::NoTrack));
        assert_eq!(base.set_keep_pitch(0, 9, true), Err(EditError::NoClip));
        assert!(tl(alloc::vec![a(0, 10, 0)]).set_keep_pitch(0, 0, true).is_ok(), "a 1x clip may carry the flag");
        std::println!("striaspeedpitchpreserve: kept 2x ok; reverse / 8x / 1/8x -> {}", EditError::Pitch);
    }

    #[test]
    fn striaspeedpitchpreserve_word_is_one_commit_and_undoes() {
        let mut ed = EditorState::new(tl(alloc::vec![a(0, 20, 0).at_rate(0x2_0000)]));
        let ph = ed.playhead; ed.playhead = ed.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(ed.verb("pitch"), Some(Err(EditError::NothingUnder)), "nothing selected");
        ed.playhead = ph;
        ed.select(0, 0).unwrap();
        assert_eq!(ed.verb("pitch"), Some(Ok(())));
        assert!(ed.timeline.tracks[0].clips[0].keep_pitch);
        assert!(ed.undo());
        assert!(!ed.timeline.tracks[0].clips[0].keep_pitch, "one undo step restores tape pitch");
        assert_eq!(ed.verb("pitch"), Some(Ok(())));
        assert_eq!(ed.verb("pitch"), Some(Ok(())));
        assert!(!ed.timeline.tracks[0].clips[0].keep_pitch, "again: tape pitch");
        std::println!("striaspeedpitchpreserve: pitch word toggles through one commit each");
    }

    #[test]
    fn striaspeedpitchpreserve_edl_line_round_trips() {
        let kept = tl(alloc::vec![a(0, 20, 0).at_rate(0x2_0000)]).set_keep_pitch(0, 0, true).unwrap();
        let text = crate::edl::write(&kept, "PITCH").unwrap();
        assert_eq!(text.matches("* UNA PITCH\n").count(), 1, "{text}");
        let back = crate::edl::parse(&text, 25).unwrap();
        assert!(back.tracks[0].clips[0].keep_pitch);
        assert_eq!(crate::edl::write(&back, "PITCH").unwrap(), text, "byte-identical round trip");
        let plain = crate::edl::write(&tl(alloc::vec![a(0, 20, 0).at_rate(0x2_0000)]), "PITCH").unwrap();
        assert!(!plain.contains("UNA PITCH"), "a tape-pitch clip writes no line");
        let twice = text.replace("* UNA PITCH\n", "* UNA PITCH\n* UNA PITCH\n");
        assert!(matches!(crate::edl::parse(&twice, 25), Err(crate::edl::EdlError::Syntax { .. })), "a second line");
        let word = text.replace("* UNA PITCH\n", "* UNA PITCH x\n");
        assert!(matches!(crate::edl::parse(&word, 25), Err(crate::edl::EdlError::Syntax { .. })), "a word after it");
        std::println!("striaspeedpitchpreserve: * UNA PITCH round trip, double / word refused");
    }
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): `keep` on the all-tracks close and the sync close (named tail block) ----
// SR9028's keep rule (a gap stays open when closing it would remove its black fade) threaded through the two multi-track
// closes. `close_gaps_all_on` is SR929's body moved verbatim (`close_gaps_all` its one-line delegate, keep = false): with
// `keep` its fast path closes each track through `close_gaps_on(t, true)` and its naming chain through `close_gaps_keep`,
// and the paired-crossfade check runs either way. `sync_close_on` is SR969's loop moved verbatim (`close_gaps_sync` calls it
// with keep = false, so `get(0)` is the old `first()`): with `keep` a sync gap `s..e` stays open when some track abuts it on
// both sides (`sync_abuts`, the old drop test) and carries a black fade of it (`gap_black`), exactly the fade the close
// would drop; the leading sync gap (s = 0) always closes, as `close_gaps_on`'s keep spares only inner gaps.
impl Timeline {
    /// STRIAGAPSKEEPALL: SR929's all-tracks close (SR9028's fast path first), every track closed with `keep`.
    fn close_gaps_all_on(&self, keep: bool) -> Result<Timeline, (usize, EditError)> {
        let mut tl = self.close_gaps_all_once(keep).unwrap_or_else(|| self.clone());
        for t in 0..tl.tracks.len() {
            tl = (if keep { tl.close_gaps_keep(t) } else { tl.close_gaps(t) }).map_err(|e| (t, e))?;
        }
        for t in 0..tl.tracks.len() {
            if tl.paired_xfades(t) < self.paired_xfades(t) {
                return Err((t, EditError::Transition));
            }
        }
        Ok(tl)
    }

    /// STRIAGAPSKEEPALL: close every gap on every track but an inner gap carrying a black fade, which stays open with it.
    /// Refused as [`Timeline::close_gaps_all`]: `(track, why)`.
    pub fn close_gaps_keep_all(&self) -> Result<Timeline, (usize, EditError)> {
        self.close_gaps_all_on(true)
    }

    /// STRIAGAPSKEEPALL: SR969's sync loop in place; with `keep`, a sync gap whose close would drop a black fade stays open.
    /// No validate: the caller validates.
    fn sync_close_on(&mut self, keep: bool) {
        let mut k = 0;
        for _ in 0..self.sync_gaps().len() {
            let Some(&(s, e)) = self.sync_gaps().get(k) else { break };
            if keep && s > 0 && (0..self.tracks.len()).any(|t| self.sync_abuts(t, s, e) && self.tracks[t].transitions.iter().any(|x| gap_black(x, s, e))) {
                k += 1;
                continue;
            }
            for t in 0..self.tracks.len() {
                if s > 0 && self.sync_abuts(t, s, e) {
                    self.drop_gap_blacks(t, s, e);
                }
                self.shift_from(t, e, s - e, None);
            }
        }
    }

    /// STRIAGAPSKEEPALL: `track` has a clip ending at `s` and one starting at `e` (its own gap `s..e` closes fully).
    fn sync_abuts(&self, track: usize, s: i64, e: i64) -> bool {
        let k = &self.tracks[track];
        k.clips.iter().any(|c| c.end() == s) && k.clips.iter().any(|c| c.at == e)
    }

    /// STRIAGAPSKEEPALL: close every span empty on every track but one whose close would drop a black fade (the leading
    /// span always closes). Nothing to close: an equal value.
    pub fn close_gaps_keep_sync(&self) -> Result<Timeline, EditError> {
        let mut tl = self.clone();
        tl.sync_close_on(true);
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIAGAPTRACKSLINK (LEDGER SR9813): the first linked clip a per-track close would part (named tail block) ----
// NLE-GAP-CLOSE-TRACKS-LINK. `close_gaps_tracks` closes each track on its own, so a linked group (SR863 `Clip::group`)
// whose clips sit on tracks closing by different amounts would come apart. [`Timeline::link_split`] is the ONE walk: each
// nonzero group's first-seen move (`after.at - self.at`, indices stable: a close only moves clips) against every later
// member's; the first that differs is returned, and `close_gaps_tracks` refuses the whole act (`EditError::LinkSplit`).
// Two mates on ONE track with a gap between them move by different amounts too, and refuse the same way. Group 0 never
// trips, so an unlinked timeline closes exactly as before. [`Timeline::close_gaps_tracks_split`] names the clip for the
// face: the existing guard-free fold `close_gaps_all_once` (no copy) read through the same walk.
impl Timeline {
    /// STRIAGAPTRACKSLINK: the first `(track, idx)` (track then clip order) of a linked clip whose move from `self` to
    /// `after` differs from its group's first-seen move; `None` when every group moves as one (always for group 0).
    pub fn link_split(&self, after: &Timeline) -> Option<(usize, usize)> {
        let mut seen: Vec<(u32, i64)> = Vec::new();
        for (ti, t) in self.tracks.iter().enumerate() {
            for (ci, c) in t.clips.iter().enumerate() {
                if c.group == 0 {
                    continue;
                }
                let Some(d) = after.tracks.get(ti).and_then(|a| a.clips.get(ci)).map(|a| a.at - c.at) else { continue };
                match seen.iter().find(|(g, _)| *g == c.group) {
                    Some(&(_, first)) if first != d => return Some((ti, ci)),
                    Some(_) => {}
                    None => seen.push((c.group, d)),
                }
            }
        }
        None
    }

    /// STRIAGAPTRACKSLINK: the linked clip `close_gaps_tracks` would part (see [`Timeline::link_split`]); `None` when no
    /// group would part or the guard-free fold itself refuses.
    pub fn close_gaps_tracks_split(&self) -> Option<(usize, usize)> {
        self.close_gaps_all_once(false).and_then(|after| self.link_split(&after)) // fold3 round three: SR9829 threaded `keep`; the plain all-tracks close is keep = false
    }
}

// ---- STRIAFITHOSTREEL (LEDGER SR9926): the box a reel's frame is placed in (named tail block) ----
// NLE-FIT-HOST-REEL (SR9117's owed rule): a reel whose first size is not the project's is fitted, not refused. The host's
// one frame door (stria nle.rs `reel_rgba`) places a frame of another size into this box by the reel's `reel_fit`; the
// kernel Player's call is owed (NLE-FIT-HOST-REEL-KERNEL: vplay.rs `crop_own` placing at `reel_box(reel, first size)`).

/// The box a frame of a reel whose first size is `reel` is placed in on a project of size `project`: the project's size
/// when both its sides are positive (a reel of the project's size gives the same box, so a mid-stream switch is unchanged),
/// else the reel's own.
pub fn reel_box(reel: (u32, u32), project: (u32, u32)) -> (u32, u32) {
    if project.0 > 0 && project.1 > 0 { project } else { reel }
}

// ---- STRIAEXPORTPRESETUSER (LEDGER SR9891): the operator's preset rows through THE lookup (named tail block) ----
// NLE-EXPORT-PRESET-USER (owed by SR871 .. SR9021: the operator's own presets, not document state). THE lookup takes its
// table ([`preset_in`], [`preset_words_in`]; `export_presets::preset_named` / `preset_words` read the built-in
// `export_presets::PRESETS` through them, byte-identical), and ONE parser ([`parse_user_presets`]) reads the operator's
// rows back in the form `ExportPreset::words` prints ([`USER_PRESET_FORM`]), so a listed line pastes back as a row. The
// video and audio words are kept as words: the host's tables judge them. qp is not a knob of the form (`words` prints
// none): a row takes the built-in table's. No store row exists yet (owed NLE-EXPORT-PRESET-USER-STORE): the host face takes
// the text at open (`stria::nle_face::Face::with_export_presets`). Re-exported by `export_presets` (one `pub use` line).
pub mod export_presets_user {
    use super::export_presets::{ExportPreset, PRESETS};
    use alloc::string::String;
    use alloc::vec::Vec;

    /// The one row form, the inverse of `ExportPreset::words`.
    pub const USER_PRESET_FORM: &str = "<name>: <video> + <audio>[ crf=N][ aq=N][ scenecut=N][ scale=1/N]";
    /// A row with no `<name>: ` before its words.
    pub const USER_PRESET_NO_NAME: &str = "has no `<name>: ` before its words";
    /// A name holding whitespace or a separator.
    pub const USER_PRESET_BAD_NAME: &str = "names a preset with whitespace, `:`, `,` or `;` in it";
    /// The `preset` word's own `none`.
    pub const USER_PRESET_NONE: &str = "names `none`, the preset word's no-preset";
    /// A built-in name (`web`, `archive`, `proxy`).
    pub const USER_PRESET_BUILTIN: &str = "names a built-in preset";
    /// A name an earlier row took.
    pub const USER_PRESET_TWICE: &str = "names a preset an earlier row named";
    /// No `<video> + <audio>` after the name.
    pub const USER_PRESET_NO_PLUS: &str = "has no `<video> + <audio>` after its name";
    /// A knob word outside the form.
    pub const USER_PRESET_KNOB: &str = "has a knob other than crf=N, aq=N, scenecut=N, scale=1/N";
    /// The same knob given twice in one row.
    pub const USER_PRESET_KNOB_TWICE: &str = "names one knob twice";
    /// A knob value that is not a number 0..=255.
    pub const USER_PRESET_VALUE: &str = "has a knob value that is not a number 0..=255";
    /// A crf above the encoder's 51.
    pub const USER_PRESET_CRF: &str = "has a crf above 51";
    /// A scale that is not `1/N`, N 1..=255.
    pub const USER_PRESET_SCALE: &str = "has a scale that is not 1/N with N 1..=255";

    /// The preset named `word` in `table`; None for any other word. THE lookup (`preset_named` is it over the built-ins).
    pub fn preset_in(table: &'static [ExportPreset], word: &str) -> Option<&'static ExportPreset> {
        table.iter().find(|p| p.name == word)
    }

    /// The names of `table` as the usages and refusals spell them, `|`-joined.
    pub fn preset_words_in(table: &[ExportPreset]) -> String {
        table.iter().map(|p| p.name).collect::<Vec<_>>().join("|")
    }

    /// The rows of an operator's text: split on a newline or `;`, each trimmed, blank rows skipped (the parser's and the
    /// host's one split).
    pub fn user_preset_rows(text: &str) -> impl Iterator<Item = &str> {
        text.split(['\n', ';']).map(str::trim).filter(|r| !r.is_empty())
    }

    /// The one refusal line: `export presets: row `<row>` <why> (form <USER_PRESET_FORM>)`.
    pub fn user_preset_refusal(row: &str, why: &str) -> String {
        alloc::format!("export presets: row `{row}` {why} (form {USER_PRESET_FORM})")
    }

    /// One knob value 0..=255.
    fn knob_value(v: &str) -> Option<u8> {
        if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        v.parse::<u8>().ok()
    }

    /// The operator's rows of `text` as table rows, in order (qp the built-in table's, scale 1 unless given), each name
    /// not in `builtin` and not `none`. The first refused row refuses the whole text through [`user_preset_refusal`],
    /// naming the row and why. An empty text is no rows.
    pub fn parse_user_presets(text: &'static str, builtin: &[ExportPreset]) -> Result<Vec<ExportPreset>, String> {
        let mut out: Vec<ExportPreset> = Vec::new();
        for row in user_preset_rows(text) {
            let refuse = |why: &str| Err(user_preset_refusal(row, why));
            let Some((name, rest)) = row.split_once(": ") else { return refuse(USER_PRESET_NO_NAME) };
            if name.is_empty() {
                return refuse(USER_PRESET_NO_NAME);
            }
            if name.chars().any(|c| c.is_whitespace() || c == ':' || c == ',' || c == ';') {
                return refuse(USER_PRESET_BAD_NAME);
            }
            if name == "none" {
                return refuse(USER_PRESET_NONE);
            }
            if builtin.iter().any(|p| p.name == name) {
                return refuse(USER_PRESET_BUILTIN);
            }
            if out.iter().any(|p| p.name == name) {
                return refuse(USER_PRESET_TWICE);
            }
            let mut words = rest.split_whitespace();
            let (Some(video), Some("+"), Some(audio)) = (words.next(), words.next(), words.next()) else { return refuse(USER_PRESET_NO_PLUS) };
            let mut p = ExportPreset { name, video, audio, qp: PRESETS[0].qp, crf: None, scenecut: None, aq: None, scale: 1 };
            let mut seen: Vec<&str> = Vec::new();
            for knob in words {
                let Some((k, v)) = knob.split_once('=') else { return refuse(USER_PRESET_KNOB) };
                if !["crf", "aq", "scenecut", "scale"].contains(&k) {
                    return refuse(USER_PRESET_KNOB);
                }
                if seen.contains(&k) {
                    return refuse(USER_PRESET_KNOB_TWICE);
                }
                seen.push(k);
                if k == "scale" {
                    match v.strip_prefix("1/").and_then(knob_value) {
                        Some(n) if n >= 1 => p.scale = n,
                        _ => return refuse(USER_PRESET_SCALE),
                    }
                    continue;
                }
                let Some(n) = knob_value(v) else { return refuse(USER_PRESET_VALUE) };
                match k {
                    "crf" if n > 51 => return refuse(USER_PRESET_CRF),
                    "crf" => p.crf = Some(n),
                    "aq" => p.aq = Some(n),
                    _ => p.scenecut = Some(n),
                }
            }
            out.push(p);
        }
        Ok(out)
    }
}

// ---- STRIAAACRATEPLUS (LEDGER SR9876): the AAC rate text, digits only (named tail block) ----
/// THE AAC-LC rate text of an `aac:K` word, kb/s: `Some(K)` only when `k` is 1 to 10 ASCII digits whose value fits a u32
/// and is above 0 (`96` and `096` are 96). A sign (`+96`, `-96`), an empty text, any other byte, `0` and an overflow are
/// `None` (`u32::from_str` alone takes a leading `+`). Read by [`export_presets::ExportPreset::aac_kbps`] and the host's
/// `nle_export::audio_named`, so the preset reader and the export word share one parse.
pub fn aac_kbps_word(k: &str) -> Option<u32> {
    if k.is_empty() || k.len() > 10 || !k.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    k.parse::<u32>().ok().filter(|&n| n > 0)
}

// ---- STRIALOCKGUARDINDEX (LEDGER SR9835): the lock guard pairs tracks through the edit's track map (named tail block) ----
// A track's only identity is its index (`Track` carries no id), and the explicit audio crossfades are keyed by it too. An
// edit that inserts, removes or swaps a track moves every later index, so the guard pairs each locked track of `self`
// with track `to(i)` of `after` (the editor's SR955 `TrackMap::fwd`; the identity for every other edit). `None`: the
// edit removed a locked track, refused `EditError::Locked`. Else the paired track keeps its kind, clips and transitions,
// and its crossfades equal the locked track's with the track key set aside. Before this, the guard read index `i` on both
// sides: an untouched locked track was refused after an insert or removal above it, and removing a locked track passed
// when an identical neighbour slid into its index.
impl Timeline {
    /// `Ok` when every track locked in `self` keeps its kind, clips, transitions and audio crossfades as track `to(i)` of
    /// `after`; a locked track `to` maps to `None` (removed) is `EditError::Locked`.
    pub fn lock_guard_by(&self, after: &Timeline, to: &dyn Fn(usize) -> Option<usize>) -> Result<(), EditError> {
        let xf = |tl: &Timeline, k: usize| tl.audio_xfades.iter().filter(|x| x.track == k).map(|x| AudioXfade { track: 0, ..*x }).collect::<Vec<AudioXfade>>();
        for (i, t) in self.tracks.iter().enumerate().filter(|(_, t)| t.locked) {
            let j = to(i).ok_or(EditError::Locked)?;
            let same = after.tracks.get(j).is_some_and(|u| u.kind == t.kind && u.clips == t.clips && u.transitions == t.transitions);
            if !same || xf(self, i) != xf(after, j) {
                return Err(EditError::Locked);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod strialockguardindex_tests {
    use super::*;
    use crate::editor::TrackMap;

    /// V1 + A1, A[13,23)@0, B[0,10)@10, A[23,33)@25 on both (SR9200's fixture), A1 locked.
    fn two_locked_a1() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
        }
        tl.set_track_lock(1, true).unwrap()
    }

    /// M3: an untouched locked A1 passes every track-list op above or beside it with that op's map (the old index walk
    /// refused each); the identity map gives the old verdicts.
    #[test]
    fn strialockguardindex_moved_locked_track_passes() {
        let l = two_locked_a1();
        let dup = l.dup_track(0).unwrap();
        assert_eq!(l.lock_guard(&dup), Err(EditError::Locked), "by index: A1 reads V1's copy");
        assert_eq!(l.lock_guard_by(&dup, &|t| TrackMap::Insert(1).fwd(t)), Ok(()));
        let ins = l.insert_track(Kind::Video).unwrap();
        assert_eq!(l.lock_guard_by(&ins, &|t| TrackMap::Insert(1).fwd(t)), Ok(()));
        let rem = l.remove_track(0).unwrap();
        assert_eq!(l.lock_guard(&rem), Err(EditError::Locked), "by index: no track 1 after");
        assert_eq!(l.lock_guard_by(&rem, &|t| TrackMap::Remove(0).fwd(t)), Ok(()));
        let three = l.insert_track(Kind::Audio).unwrap();
        assert_eq!(three.tracks.len(), 3);
        let sw = three.swap_track(1, false).unwrap();
        assert_eq!(three.lock_guard_by(&sw, &|t| TrackMap::Swap(1, 2).fwd(t)), Ok(()), "a locked track swapped intact");
        assert_eq!(l.lock_guard_by(&l.trim_in(1, 1, 2).unwrap(), &|t| Some(t)), l.lock_guard(&l.trim_in(1, 1, 2).unwrap()));
        assert_eq!(l.lock_guard_by(&l.trim_in(0, 1, 2).unwrap(), &|t| Some(t)), Ok(()));
    }

    /// M3: a real change of the locked track after an insert above it still refuses; removing a locked track refuses,
    /// also when an identical unlocked neighbour slides into its index (the old walk passed that).
    #[test]
    fn strialockguardindex_change_or_removal_refuses() {
        let l = two_locked_a1();
        let ins = l.insert_track(Kind::Video).unwrap().trim_in(2, 1, 2).unwrap();
        assert_eq!(l.lock_guard_by(&ins, &|t| TrackMap::Insert(1).fwd(t)), Err(EditError::Locked));
        assert_eq!(l.lock_guard_by(&l.remove_track(1).unwrap(), &|t| TrackMap::Remove(1).fwd(t)), Err(EditError::Locked));
        let twins = l.set_track_lock(1, false).unwrap().dup_track(1).unwrap().set_track_lock(1, true).unwrap();
        assert!(twins.tracks[1].locked && !twins.tracks[2].locked && twins.tracks[1].clips == twins.tracks[2].clips);
        let gone = twins.remove_track(1).unwrap();
        assert_eq!(twins.lock_guard(&gone), Ok(()), "by index: the identical A2 slid into A1's index");
        assert_eq!(twins.lock_guard_by(&gone, &|t| TrackMap::Remove(1).fwd(t)), Err(EditError::Locked));
    }
}
// ---- STRIALOCKGUARDREPLACE (LEDGER SR9855): the lock guard pairs tracks by channel when the edit carries no track map (named tail block) ----
// NLE-LOCK-GUARD-REPLACE. A whole-timeline replace (`snapshot-restore`, the host face's `recover`) commits a value whose
// track list may differ from the current one, with no `TrackMap`: its tracks are not derived from the current ones by a
// known op. The one identity the document gives a track is its channel, kind and ordinal among the tracks of its kind
// (`V1`, `A2`; edl.rs `track_of`, `* UNA LOCK <ch>`), so a commit with no map pairs each locked track with the track of
// the same channel in the value (`channel_to`); the content rule of `lock_guard_by` is unchanged. Before this the guard
// paired by index: with A1 locked after `track+ video` (A1 at index 2), restoring a two-track snapshot was refused though
// A1 was unchanged, and a snapshot whose A2 held A1's clips passed while A1's own clips were replaced. When the kind
// sequence is unchanged (every commit but a whole replace) the channel pairing IS the identity, so every other verdict
// stays. `lock_guard` (the identity) is unchanged. FOLD NOTE: SR9836's `recover_refusal` probe calls `lock_guard`; at
// the fold it calls `lock_guard_replace`, one line, so the tracks it names are the commit's verdict (its text unchanged).
impl Timeline {
    /// STRIALOCKGUARDREPLACE: the index in `after` of the track with track `t`'s channel (its kind, and its number among
    /// the tracks of that kind); `None` for no track `t`, or no such channel in `after`.
    pub fn channel_to(&self, after: &Timeline, t: usize) -> Option<usize> {
        let kind = self.tracks.get(t)?.kind;
        let n = self.track_number(t)?;
        (0..after.tracks.len()).filter(|&j| after.tracks[j].kind == kind).nth(n - 1)
    }
    /// STRIALOCKGUARDREPLACE: [`Timeline::lock_guard_by`] pairing each locked track by its channel (the guard of a
    /// commit with no track map).
    pub fn lock_guard_replace(&self, after: &Timeline) -> Result<(), EditError> {
        self.lock_guard_by(after, &|t| self.channel_to(after, t))
    }
}

#[cfg(test)]
mod strialockguardreplace_tests {
    use super::*;

    /// V1 + A1 + A2: X = A[13,23)@0, B[0,10)@10 on V1 and A1, Z = B[5,15)@0 on A2.
    fn three() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.add_track(Kind::Audio);
        for t in 0..2 {
            tl.tracks[t].clips = alloc::vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
        }
        tl.tracks[2].clips = alloc::vec![Clip::new(b, 5, 15, 0)];
        tl
    }

    /// M3: a track pairs with the track of its kind at its number, wherever its index; no such channel is `None`.
    #[test]
    fn strialockguardreplace_channel_pairs_by_kind_ordinal() {
        let l = three();
        let ins = l.insert_track(Kind::Video).unwrap();
        assert_eq!((0..3).map(|t| l.channel_to(&ins, t)).collect::<Vec<_>>(), alloc::vec![Some(0), Some(2), Some(3)], "V1 V2 A1 A2");
        assert_eq!(l.channel_to(&ins, 3), None, "no track 3 in self");
        let short = l.remove_track(2).unwrap();
        assert_eq!((l.channel_to(&short, 1), l.channel_to(&short, 2)), (Some(1), None), "V1 A1: no A2 in the value");
    }

    /// M3 (the seat's pin): a plain commit with an unchanged kind sequence pairs every track with itself, so each verdict
    /// equals the index guard's, on the three-track fixture with A1 locked.
    #[test]
    fn strialockguardreplace_unchanged_kinds_pair_by_identity() {
        let l = three().set_track_lock(1, true).unwrap();
        let edits = [l.trim_in(0, 1, 2).unwrap(), l.trim_in(1, 1, 2).unwrap(), l.trim_in(2, 0, 7).unwrap()];
        for after in &edits {
            assert_eq!((0..3).map(|t| l.channel_to(after, t)).collect::<Vec<_>>(), (0..3).map(Some).collect::<Vec<_>>());
            assert_eq!(l.lock_guard_replace(after), l.lock_guard(after));
        }
        assert_eq!(l.lock_guard_replace(&edits[1]), Err(EditError::Locked), "A1 trimmed");
        assert_eq!((l.lock_guard_replace(&edits[0]), l.lock_guard_replace(&edits[2])), (Ok(()), Ok(())));
    }

    /// M3: the two faults. A1 locked, then a video track inserted (A1 at index 2): the value before the insert passes by
    /// channel (refused by index); a value whose A2 holds A1's clips and whose A1 holds others is refused by channel
    /// (passed by index); a locked A2 the value lacks is refused.
    #[test]
    fn strialockguardreplace_replace_kats() {
        let two = three().remove_track(2).unwrap().set_track_lock(1, true).unwrap();
        let cur = two.insert_track(Kind::Video).unwrap();
        assert!(cur.tracks[2].locked && cur.tracks[2].clips == two.tracks[1].clips);
        assert_eq!(cur.lock_guard(&two), Err(EditError::Locked), "by index: no track 2 in the value");
        assert_eq!(cur.lock_guard_replace(&two), Ok(()), "by channel: A1 unchanged");
        let mut swapped = three();
        swapped.tracks.swap(1, 2);
        assert_eq!(swapped.tracks[2].clips, cur.tracks[2].clips, "the value's A2 holds A1's clips");
        assert_eq!(cur.lock_guard(&swapped), Ok(()), "by index: track 2 reads the value's A2");
        assert_eq!(cur.lock_guard_replace(&swapped), Err(EditError::Locked), "by channel: A1's clips replaced");
        let a2 = three().set_track_lock(2, true).unwrap();
        assert_eq!(a2.lock_guard_replace(&three().remove_track(2).unwrap()), Err(EditError::Locked), "A2 gone");
    }
}

// ---- STRIAFREEZEMARKERS (LEDGER SR9808): the markers ride freeze_all's ripple (named tail block) ----
// `freeze_all` moves EVERY track by the hold's length at the playhead, so the timeline's markers ride with the export
// marks (SR931 `ripple_marks`) in the same value, hence the hold's one commit and one undo step. For a hold of `by`
// ticks at tick `at`: a marker (point or range) at or after `at` moves whole by `by`; a range marker spanning `at`
// (`m.at < at < m.at + m.len`) keeps its start and grows by `by` (the hold lies inside it); every other marker stays,
// including a range ending exactly at `at`. A range covers the half-open ticks `[at, at + len)`, so one ending at the
// playhead holds none of the moved picture and stays. SR931's export OUT mark at the playhead differs (it moves): SR931
// pinned ONE rule `m >= at` for both edges of the export range, so a mark is a tick, not a span; a range marker is a
// span of its own whose ticks all lie before the hold. Order and one
// marker per tick hold by construction (every moved marker lands at or after `at + by`, past every unmoved start), so
// the shift cannot fail. Plain `freeze` and `title`'s Insert leave the markers.
// Owed: NLE-INSERT-ALL-MARKERS (`ripple_others`, `Mode::InsertAll`), NLE-EXTRACT-MARKERS (`extract_range`),
// NLE-RIPPLE-ALL-MARKERS (`ripple_all_in` / `ripple_all_out`).
impl Timeline {
    /// STRIAFREEZEMARKERS (SR9808): the timeline with each marker at or after `at` moved by `by`, and each range marker
    /// spanning `at` grown by `by` (`by >= 1`; a `by < 0` maps the removed span [at + by, at) by STRIARIPPLEALLMARKERS, file tail).
    fn ripple_markers(&self, at: i64, by: i64) -> Timeline {
        let mut tl = self.clone();
        for m in tl.markers.iter_mut() {
            if by < 0 { // STRIARIPPLEALLMARKERS (SR9823): a left shift maps start and end through `left_tick` (file tail)
                let e = left_tick(m.at + m.len, at, by);
                m.at = left_tick(m.at, at, by);
                m.len = e - m.at;
            } else if m.at >= at {
                m.at += by;
            } else if at < m.at + m.len {
                m.len += by;
            }
        }
        tl
    }
}

#[cfg(test)]
mod striafreezemarkers_tests {
    extern crate std;
    use super::*;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30 (end 40), with the markers `ms` as (at, len, colour).
    fn fixture(ms: &[(i64, i64, u8)]) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        for (i, &(at, len, colour)) in ms.iter().enumerate() {
            tl = tl.mark(at, &alloc::format!("M{}", i + 1)).unwrap();
            let j = tl.markers.iter().position(|m| m.at == at).unwrap();
            tl.markers[j].len = len;
            tl.markers[j].colour = colour;
        }
        tl
    }

    fn ticks(tl: &Timeline) -> Vec<(i64, i64, &str, u8)> {
        tl.markers.iter().map(|m| (m.at, m.len, m.name.as_str(), m.colour)).collect()
    }

    #[test]
    fn striafreezemarkers_all_moves_markers_at_or_after() {
        let tl = fixture(&[(2, 0, 0), (3, 4, 1), (5, 10, 2), (7, 0, 3), (12, 3, 1), (30, 0, 0)]);
        let (fr, _) = tl.freeze_all(7, 50).unwrap();
        assert_eq!(
            ticks(&fr),
            alloc::vec![
                (2, 0, "M1", 0),   // a point before the playhead stays
                (3, 4, "M2", 1),   // a range ending exactly at the playhead stays
                (5, 60, "M3", 2),  // a range spanning the playhead grows by the hold
                (57, 0, "M4", 3),  // a point exactly at the playhead moves
                (62, 3, "M5", 1),  // a range after the playhead moves whole
                (80, 0, "M6", 0),  // a point after moves
            ]
        );
        assert_eq!(fr.validate(), Ok(()));
        let starts = fixture(&[(7, 6, 2)]).freeze_all(7, 50).unwrap().0;
        assert_eq!(ticks(&starts), alloc::vec![(57, 6, "M1", 2)], "a range starting at the playhead moves whole");
        let none = fixture(&[]).freeze_all(7, 50).unwrap().0;
        assert!(none.markers.is_empty(), "no markers: nothing to ride");
        std::println!("striafreezemarkers: freeze-all at 7 by 50 moves every marker >= 7, grows the range spanning 7");
    }

    #[test]
    fn striafreezemarkers_plain_freeze_leaves_markers() {
        let tl = fixture(&[(2, 0, 0), (5, 10, 0), (12, 0, 0)]);
        let (fr, _) = tl.freeze(7, 50).unwrap();
        assert_eq!(fr.markers, tl.markers, "one track moved: the markers stay");
        assert_eq!(fr.end(), tl.end() + 50);
    }

    #[test]
    fn striafreezemarkers_one_undo_step() {
        let tl = fixture(&[(2, 0, 0), (12, 0, 0)]).set_marks((Some(2), Some(35))).unwrap();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(7);
        assert_eq!(st.verb("freeze-all 1"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the hold, the marks and the markers: one step");
        assert_eq!(st.timeline.marks, (Some(2), Some(60)));
        assert_eq!(st.timeline.markers.iter().map(|m| m.at).collect::<Vec<_>>(), alloc::vec![2, 37]);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores clips, marks and markers together");
    }
}

// ---- STRIARIPPLEALLMARKERS (LEDGER SR9823): the markers ride the all-track ripple trims (named tail block) ----
// NLE-RIPPLE-ALL-MARKERS. `ripple_all` (the one body of `ripple_all_in` / `ripple_all_out`, the `rtrim-all` words and the
// ripple-all Shift-drag) moves every track's material at or after the twin's old end `edge` by the signed length change
// `d`, so SR9808's `ripple_markers(edge, d)` now runs on the same working value (the trim's ONE commit: one undo step
// restores clips and markers together). A lengthen (`d >= 1`) is SR9808's rule unchanged: a marker at or after `edge`
// moves whole, a range spanning `edge` grows, a range ending at `edge` stays. A shorten (`d < 0`) removes the span
// [edge + d, edge) and maps each marker's start and its end (`at + len`) through `left_tick`: a tick at or after `edge`
// moves earlier by `-d`, a tick inside (edge + d, edge) lands on the span's start `edge + d`, a tick at or before
// `edge + d` stays. The map is monotone, so a range keeps a length >= 0 and a range wholly inside the span becomes a point
// at the span's start. Two markers landing on one tick refuse the WHOLE trim by `ripple_all`'s one final `validate`
// (`validate_markers`, `EditError::Marker`), never a silent drop. This is the same map as sibling SR9812's `ride_tick`
// (`left_tick(t, at, by) == ride_tick(t, at + by, at)`). Every freeze passes `by >= 1`, so freeze results do not change.
// The ripple-all drag's preview (view.rs) calls the same op, so its markers ride in the preview too and a colliding drag
// previews as a refusal like any other `Err`. The one-track `ripple_trim` (`rtrim`) leaves the markers: a marker is
// timeline-wide, and one track moving does not move the whole picture at that tick (as plain `freeze` leaves them).
// Fold note: sibling SR9822 (NLE-INSERT-ALL-MARKERS, cut from the same parent) may edit the same `ripple_markers`.
// Owed: NLE-RIPPLE-ALL-MARKS (the export marks do not ride `ripple_all`).

/// STRIARIPPLEALLMARKERS: tick `t` after a left shift by `by` (< 0) at `at`, which removes the span [at + by, at).
fn left_tick(t: i64, at: i64, by: i64) -> i64 {
    if t >= at {
        t + by
    } else if t > at + by {
        at + by
    } else {
        t
    }
}

#[cfg(test)]
mod striarippleallmarkers_tests {
    extern crate std;
    use super::*;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30 (end 40), with the markers `ms` as (at, len); clip 0 on each track is
    /// the other's twin, so `ripple_all_*(0, 0, ..)` has edge 20.
    fn fixture(ms: &[(i64, i64)]) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        for (i, &(at, len)) in ms.iter().enumerate() {
            tl = tl.mark(at, &alloc::format!("M{}", i + 1)).unwrap();
            let j = tl.markers.iter().position(|m| m.at == at).unwrap();
            tl.markers[j].len = len;
        }
        tl
    }

    fn spans(tl: &Timeline) -> Vec<(i64, i64)> {
        tl.markers.iter().map(|m| (m.at, m.len)).collect()
    }

    #[test]
    fn striarippleallmarkers_lengthen_moves_and_grows() {
        let tl = fixture(&[(2, 0), (15, 10), (16, 4), (20, 0), (31, 0)]);
        let r = tl.ripple_all_out(0, 0, 25).unwrap();
        assert_eq!(
            spans(&r),
            alloc::vec![
                (2, 0),  // before the edge: stays
                (15, 15), // a range spanning the edge grows by 5
                (16, 4), // a range ending at the edge stays
                (25, 0), // a point at the edge moves
                (36, 0), // a point after moves
            ]
        );
        assert_eq!(r.tracks[1].clips[1].at, 35, "A1's later clip moves with the markers");
        assert_eq!(r.validate(), Ok(()));
        std::println!("striarippleallmarkers: rtrim-all out +5 at edge 20 moves markers >= 20, grows the range spanning 20");
    }

    #[test]
    fn striarippleallmarkers_shorten_maps_into_the_span_start() {
        let tl = fixture(&[(2, 0), (10, 8), (16, 0), (25, 3)]);
        let want = alloc::vec![(2, 0), (10, 4), (14, 0), (19, 3)];
        let out = tl.ripple_all_out(0, 0, 14).unwrap();
        assert_eq!(spans(&out), want, "span [14, 20) removed: inside lands on 14, after moves -6, ends mapped too");
        assert_eq!(out.validate(), Ok(()));
        let inn = tl.ripple_all_in(0, 0, 6).unwrap();
        assert_eq!(spans(&inn), want, "the in trim shortens by the same 6 at the same edge");
        let inside = fixture(&[(15, 3)]).ripple_all_out(0, 0, 14).unwrap();
        assert_eq!(spans(&inside), alloc::vec![(14, 0)], "a range wholly inside becomes a point at the span's start");
        std::println!("striarippleallmarkers: rtrim-all out -6 maps 2,10+8,16,25+3 -> 2,10+4,14,19+3");
    }

    #[test]
    fn striarippleallmarkers_collision_refuses_the_whole_trim() {
        let tl = fixture(&[(14, 0), (16, 0)]);
        assert_eq!(tl.ripple_all_out(0, 0, 14), Err(EditError::Marker), "16 would land on 14: the whole trim refuses");
        assert_eq!(tl.ripple_all_in(0, 0, 6), Err(EditError::Marker));
        let bare = fixture(&[]).ripple_all_out(0, 0, 14).unwrap();
        assert!(bare.markers.is_empty(), "no markers: nothing rides");
        assert_eq!(bare.tracks[0].clips[1].at, 24);
        std::println!("striarippleallmarkers: markers 14 and 16, rtrim-all out -6 -> {}", EditError::Marker);
    }

    #[test]
    fn striarippleallmarkers_one_undo_step() {
        let tl = fixture(&[(2, 0), (25, 0)]);
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("rtrim-all out -6"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the clips and the markers: one step");
        assert_eq!(spans(&st.timeline), alloc::vec![(2, 0), (19, 0)]);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores clips and markers together");
        let clash = fixture(&[(14, 0), (16, 0)]);
        let mut st = crate::editor::EditorState::new(clash.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("rtrim-all out -6"), Some(Err(EditError::Marker)));
        assert_eq!((&st.timeline, st.undo_depth()), (&clash, 0), "a refusal pushes nothing");
    }
}

// ---- STRIARIPPLEALLMARKS (LEDGER SR9838): the export marks ride the all-track ripple trims (named tail block) ----
// NLE-RIPPLE-ALL-MARKS. `ripple_all` (the one body of `ripple_all_in` / `ripple_all_out`, the `rtrim-all` words and the
// ripple-all Shift-drag) now runs SR931's `ripple_marks(edge, d)` on the same working value as SR9823's markers, inside
// the trim's ONE commit: one undo step restores clips, markers and export marks together. `ripple_marks` is signed now.
// A lengthen (`d >= 1`, and every freeze) keeps SR931's rule unchanged: a set mark at or after `edge` moves by `d`, so an
// out mark AT the old end moves with the lengthen. That differs from a range MARKER, whose range ending at `edge` stays
// (SR9808's rule); the export marks keep their own one map rather than gain a second. A shorten (`d < 0`) removes the span
// [edge + d, edge) and maps each set mark through SR9823's `left_tick`, the markers' own map: at or after `edge` moves
// earlier by `-d`, inside the span lands on its start, at or before the start stays. The map is monotone, so in <= out
// holds; when both land on one tick the range no longer bounds anything, and `collapse_out` keeps the in mark and clears
// the out mark: editor.rs `marks_edit`'s rule for `extract-marks`. `set_marks` stays the one gate; it never sees a
// negative mark (`edge + d` is the trimmed clip's new end, >= 0). Freeze passes `by >= 1`: its marks do not change.
// The ripple-all drag's preview (view.rs) calls the same op, so the export marks ride in the preview too.
// The one-track `ripple_trim` (`rtrim`) leaves the export marks, as it leaves the markers: the marks are timeline-wide,
// and one track moving does not move the whole picture at that tick; nothing is owed for it.

/// STRIARIPPLEALLMARKS: marks `m` with a collapsed range (in == out) turned into the in mark alone; any other `m` as is.
fn collapse_out(m: (Option<i64>, Option<i64>)) -> (Option<i64>, Option<i64>) {
    match m {
        (Some(a), Some(b)) if a == b => (Some(a), None),
        _ => m,
    }
}

#[cfg(test)]
mod striarippleallmarks_tests {
    extern crate std;
    use super::*;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30 (end 40), export marks `m`; clip 0 on each track is the other's twin,
    /// so `ripple_all_*(0, 0, ..)` has edge 20.
    fn fixture(m: (Option<i64>, Option<i64>)) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        tl.set_marks(m).unwrap()
    }

    #[test]
    fn striarippleallmarks_shorten_maps_marks() {
        let cases = [
            ((Some(2), Some(35)), (Some(2), Some(29)), "in before stays, out after moves -6"),
            ((Some(10), Some(18)), (Some(10), Some(14)), "an out mark inside the span lands on its start"),
            ((Some(16), Some(25)), (Some(14), Some(19)), "an in mark inside lands on the start, out after moves"),
            ((Some(20), Some(35)), (Some(14), Some(29)), "a mark at the old end moves"),
            ((Some(2), Some(14)), (Some(2), Some(14)), "a mark at the span's start stays"),
            ((None, Some(16)), (None, Some(14)), "one mark set, inside"),
            ((Some(25), None), (Some(19), None), "one mark set, after"),
            ((None, None), (None, None), "no marks"),
        ];
        for (m, want, why) in cases {
            let tl = fixture(m);
            assert_eq!(tl.ripple_all_out(0, 0, 14).unwrap().marks, want, "out: {why}");
            assert_eq!(tl.ripple_all_in(0, 0, 6).unwrap().marks, want, "in: {why}");
        }
        std::println!("striarippleallmarks: rtrim-all -6 at edge 20 maps the export marks through left_tick");
    }

    #[test]
    fn striarippleallmarks_collapse_clears_out() {
        for m in [(Some(15), Some(18)), (Some(14), Some(17))] {
            let r = fixture(m).ripple_all_out(0, 0, 14).unwrap();
            assert_eq!(r.marks, (Some(14), None), "{m:?}: both land on 14, the in mark stays, the out mark clears");
            assert_eq!(r.validate(), Ok(()));
        }
        std::println!("striarippleallmarks: marks 15..18 and 14..17, rtrim-all -6 at edge 20 -> in 14, out cleared");
    }

    #[test]
    fn striarippleallmarks_lengthen_is_sr931s_rule() {
        let cases = [
            ((Some(2), Some(20)), (Some(2), Some(25)), "an out mark at the old end moves with the lengthen"),
            ((Some(2), Some(19)), (Some(2), Some(19)), "both before stay"),
            ((Some(20), Some(35)), (Some(25), Some(40)), "both at or after move"),
        ];
        for (m, want, why) in cases {
            assert_eq!(fixture(m).ripple_all_out(0, 0, 25).unwrap().marks, want, "{why}");
        }
    }

    #[test]
    fn striarippleallmarks_freeze_unchanged() {
        assert_eq!(fixture((Some(2), Some(35))).freeze_all(7, 50).unwrap().0.marks, (Some(2), Some(85)));
        assert_eq!(fixture((Some(2), Some(7))).freeze_all(7, 50).unwrap().0.marks, (Some(2), Some(57)));
    }

    #[test]
    fn striarippleallmarks_one_undo_step() {
        let tl = fixture((Some(2), Some(35))).mark(25, "M1").unwrap();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("rtrim-all out -6"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the clips, the markers and the marks: one step");
        assert_eq!(st.timeline.marks, (Some(2), Some(29)));
        assert_eq!(st.timeline.markers[0].at, 19);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores clips, markers and marks together");
        let clash = fixture((Some(2), Some(35))).mark(14, "M1").unwrap().mark(16, "M2").unwrap();
        let mut st = crate::editor::EditorState::new(clash.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("rtrim-all out -6"), Some(Err(EditError::Marker)));
        assert_eq!((&st.timeline, st.undo_depth()), (&clash, 0), "a refusal moves neither the marks nor the undo depth");
    }
}

// ---- STRIAGAPSYNCMARKERS (LEDGER SR9812): the markers ride the closed common spans (named tail block) ----
// NLE-GAP-CLOSE-SYNC-MARKERS. When `close_common_gaps` closes a span [a, b) on every track, the markers ride it on the
// same working value (so the close's ONE commit carries them: one undo restores clips and markers together). THE tick map
// `ride_tick`: a tick at or after `b` moves earlier by `b - a`, a tick inside (a, b) lands on `a`, a tick at or before `a`
// stays. A marker maps its start and its end (`at + len`) through it, so a range marker whose end is inside the span ends
// at `a`, and a range marker wholly inside the span lands on `a` with length 0: a point marker from then on. The map is
// monotone, so tick order holds; two markers landing on one tick refuse the WHOLE close by `validate_markers`
// (`EditError::Marker`), never a silent drop or merge. [`Timeline::common_gaps_markers`] replays the same map before the
// close for the face: how many markers it moves (moved = the tick or the length changed), or the first two that would
// share a tick. Fold note: sibling SR9808's `ripple_markers(at, by)` (an insert) may share this one tick map at the fold.

/// STRIAGAPSYNCMARKERS: tick `t` after the span [a, b) closes.
fn ride_tick(t: i64, a: i64, b: i64) -> i64 {
    if t >= b {
        t - (b - a)
    } else if t > a {
        a
    } else {
        t
    }
}

/// STRIAGAPSYNCMARKERS: every marker of `ms` after the span [a, b) closes (start and end through [`ride_tick`]).
fn ride_marks(ms: &[Marker], a: i64, b: i64) -> Vec<Marker> {
    ms.iter()
        .map(|m| {
            let at = ride_tick(m.at, a, b);
            Marker { at, len: ride_tick(m.at + m.len, a, b) - at, ..m.clone() }
        })
        .collect()
}

impl Timeline {
    /// STRIAGAPSYNCMARKERS: this timeline with its markers ridden over the closed span [a, b); two markers on one tick
    /// `Marker`.
    fn ride_markers(mut self, a: i64, b: i64) -> Result<Timeline, EditError> {
        self.markers = ride_marks(&self.markers, a, b);
        self.validate_markers()?;
        Ok(self)
    }

    /// STRIAGAPSYNCMARKERS: what [`Timeline::close_common_gaps`] does to the markers, read before the close: `Ok(k)` the
    /// count of markers whose tick or length changes, or `Err((first, second, tick))` the first two markers (as they stand
    /// now) that would share `tick`, which refuses the close.
    pub fn common_gaps_markers(&self) -> Result<usize, (Marker, Marker, i64)> {
        self.spans_markers(&self.common_gaps()) // STRIAEXTRACTMARKERS (SR9824): the walk lifted into `spans_markers` (file tail)
    }
}
// ---- STRIAEXTRACTMARKERS (LEDGER SR9824): extract-marks rides the markers over the extracted range (named tail block) ----
// NLE-EXTRACT-MARKERS. `extract_range(a, b)` closes `a..b` on every track; its first line now rides the markers through
// SR9812's `ride_markers(a, b)` on the lifted value (so the early return with no clip after `b` carries them too, and the
// editor's ONE `marks_edit` commit restores clips, export marks and markers together on one undo). A marker at or after
// `b` moves earlier by `b - a`, one inside lands on `a`, a range wholly inside becomes a point; two on one tick refuse
// the whole extract as `EditError::Marker`. The export marks stay as the editor sets them, `(Some(a), None)`.
// `lift_range` (no close) leaves the markers where they are: they still point at the same picture. The parent's
// replay walk lives here as `spans_markers` over any span list (`common_gaps_markers` is its one-line delegate), so the
// face reads extract's count and clash by `spans_markers(&[(a, b)])`. Open question (not built, no row asks it): a
// one-track close such as `track-cut-marks` moves one track only; should timeline-wide markers ride, refuse or stay?
impl Timeline {
    /// STRIAEXTRACTMARKERS: what closing `spans` (ascending, disjoint) does to the markers, read before the close: `Ok(k)`
    /// the count whose tick or length changes, or `Err((first, second, tick))` the first two markers (as they stand now)
    /// that would share `tick`.
    pub fn spans_markers(&self, spans: &[(i64, i64)]) -> Result<usize, (Marker, Marker, i64)> {
        let mut ms = self.markers.clone();
        for &(a, b) in spans.iter().rev() {
            ms = ride_marks(&ms, a, b);
            if let Some(i) = ms.windows(2).position(|w| w[0].at == w[1].at) {
                return Err((self.markers[i].clone(), self.markers[i + 1].clone(), ms[i].at));
            }
        }
        Ok(self.markers.iter().zip(&ms).filter(|(m, n)| (m.at, m.len) != (n.at, n.len)).count())
    }
}

// ---- STRIAINSERTALLRATEDROOM (LEDGER SR9841): an all-track insert refused off a rated clip's frame grid (named tail block) ----
// `ripple_others` (SR985's walk) split the clip spanning `at` on every OTHER track with no `cut_clean`, so a rated clip there
// could be cut off its frame grid: a 0.5x A[0,10)@0 cut at 3 gave a head A[0,1) ending at 2 (a one-tick hole before the room)
// and a tail one tick long, every later frame of that track one tick late. The single-track Insert arm refuses that cut
// `EditError::OffGrid` by name (SR9848; `Rate` when this arc was written); the walk now makes THE same check (`cut_clean`) on its own line above its split and returns
// the refusal, so `place` (on its clone) refuses the WHOLE insert before anything changes. A 1x / reversed-1x track always
// cuts clean, so every unrated result is unchanged. The off-grid text is SR9848's `OffGrid` (NLE-RATE-OFFGRID-TEXT, applied
// here by SR9848's fold note); the face names the refusing track
// (editor.rs `insert_all_refusal_note`).

#[cfg(test)]
mod striainsertallratedroom_tests {
    extern crate std;
    use super::*;

    /// Fixture R: V1 = B[0,10)@20; A1 = A[0,10)@0 at `rate` (0.5x: 20 ticks, covering 0..20); A and B are 50 long.
    fn fixture(rate: u32) -> (Timeline, SourceId, SourceId) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(b, 0, 10, 20)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 10, 0).at_rate(rate)];
        (tl, a, b)
    }

    /// B[0,5) at 3 on V1 in InsertAll: A1's 0.5x clip would cut off its grid at 3, so the whole insert is `OffGrid` (SR9848), the same
    /// error the single-track Insert on A1 gives.
    #[test]
    fn striainsertallratedroom_place_refuses_off_grid() {
        let (tl, _, b) = fixture(0x8000);
        assert_eq!(tl.place(0, Clip::new(b, 0, 5, 3), Mode::InsertAll), Err(EditError::OffGrid));
        assert_eq!(tl.place(1, Clip::new(b, 0, 5, 3), Mode::Insert), Err(EditError::OffGrid), "the Insert arm's own refusal");
        std::println!("striainsertallratedroom: InsertAll at 3 over a 0.5x A1 clip -> {}", EditError::OffGrid);
    }

    /// At 4 the 0.5x clip cuts on its grid (head A[0,2) ends at 4, tail ends at 20): laid, A1 split and moved by 5.
    #[test]
    fn striainsertallratedroom_on_grid_lays() {
        let (tl, a, b) = fixture(0x8000);
        let got = tl.place(0, Clip::new(b, 0, 5, 4), Mode::InsertAll).unwrap();
        assert_eq!(got.tracks[0].clips, alloc::vec![Clip::new(b, 0, 5, 4), Clip::new(b, 0, 10, 25)]);
        assert_eq!(got.tracks[1].clips, alloc::vec![Clip::new(a, 0, 2, 0).at_rate(0x8000), Clip::new(a, 2, 10, 9).at_rate(0x8000)]);
    }

    /// The unrated pin: A1 at 1x is split at 3 and moved by 5, exactly as before.
    #[test]
    fn striainsertallratedroom_unrated_pin() {
        let (tl, a, b) = fixture(0x1_0000);
        let got = tl.place(0, Clip::new(b, 0, 5, 3), Mode::InsertAll).unwrap();
        assert_eq!(got.tracks[0].clips, alloc::vec![Clip::new(b, 0, 5, 3), Clip::new(b, 0, 10, 25)]);
        assert_eq!(got.tracks[1].clips, alloc::vec![Clip::new(a, 0, 3, 0), Clip::new(a, 3, 10, 8)]);
    }
}

// ---- STRIAINSERTALLMARKERS (LEDGER SR9822): the markers ride the all-track insert (named tail block) ----
// `Mode::InsertAll` makes the same room on EVERY track (`place`'s Insert arm on the target track, SR985's `ripple_others`
// on the rest), so the timeline's markers ride SR9808's `ripple_markers(clip.at, clip.len())` on the one line below
// place's InsertAll line, in place's value, hence the insert's one commit and one undo step: a marker at or after the
// insert point moves whole, a range marker spanning it grows, a range ending at it stays. The ride is infallible, so it
// follows place's `retarget_transitions` / `validate` (neither reads a marker). Every road reaching InsertAll lands on
// `place`: `insert-all` (selected clip, reel range, loaded source) and `insert-marked-all`. The kernel Player sends no
// InsertAll word. A single-track Insert leaves the markers (they are timeline-wide; the other tracks did not move).
// The export marks are NOT ridden: SR905 keeps `insert-marked-all`'s marks on the laid record range (editor.rs
// `striainsertmarkskeysnext_marked_and_reel_shapes` "marks kept"), and a ride would move them past it: a ruling for Peter.
// Owed: NLE-INSERT-SYNC-MARKS (that ruling), NLE-PASTE-INSERT-SYNC-MARKERS (SR9610's `paste_insert_sync`, unfolded),
// NLE-INSERT-ALL-AV (`insert-all` of a loaded AV source calls `place(.., InsertAll)` once per track, so every track
// ripples twice; the markers ride twice with it, pinned below).
// Fold note: sibling SR9823 gives `ripple_markers` a signed `by` on another branch; this call passes `clip.len() >= 1`.

#[cfg(test)]
mod striainsertallmarkers_tests {
    extern crate std;
    use super::*;
    use crate::editor::EditorState;

    /// V1 and A1 alike: A[0,20)@0 and B[0,10)@30 (end 40), with the markers `ms` as (at, len, colour).
    fn fixture(ms: &[(i64, i64, u8)]) -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        for k in 0..2 {
            tl.tracks[k].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 30)];
        }
        for (i, &(at, len, colour)) in ms.iter().enumerate() {
            tl = tl.mark(at, &alloc::format!("M{}", i + 1)).unwrap();
            let j = tl.markers.iter().position(|m| m.at == at).unwrap();
            tl.markers[j].len = len;
            tl.markers[j].colour = colour;
        }
        tl
    }

    fn ticks(tl: &Timeline) -> Vec<(i64, i64, &str, u8)> {
        tl.markers.iter().map(|m| (m.at, m.len, m.name.as_str(), m.colour)).collect()
    }

    fn ats(tl: &Timeline) -> Vec<i64> {
        tl.markers.iter().map(|m| m.at).collect()
    }

    #[test]
    fn striainsertallmarkers_place_moves_markers_at_or_after() {
        let tl = fixture(&[(2, 0, 0), (3, 4, 1), (5, 10, 2), (7, 0, 3), (12, 3, 1), (30, 0, 0)]).set_marks((Some(2), Some(35))).unwrap();
        let ins = tl.place(0, Clip::new(SourceId(1), 0, 10, 7), Mode::InsertAll).unwrap();
        assert_eq!(
            ticks(&ins),
            alloc::vec![
                (2, 0, "M1", 0),   // a point before the insert point stays
                (3, 4, "M2", 1),   // a range ending exactly at the insert point stays
                (5, 20, "M3", 2),  // a range spanning the insert point grows by the clip's length
                (17, 0, "M4", 3),  // a point exactly at the insert point moves
                (22, 3, "M5", 1),  // a range after moves whole
                (40, 0, "M6", 0),  // a point after moves
            ]
        );
        assert_eq!(ins.marks, (Some(2), Some(35)), "the export marks are not ridden (NLE-INSERT-SYNC-MARKS owed)");
        assert_eq!(ins.validate(), Ok(()));
        std::println!("striainsertallmarkers: insert-all of 10 at 7 moves every marker >= 7, grows the range spanning 7");
    }

    #[test]
    fn striainsertallmarkers_single_track_insert_leaves_markers() {
        let tl = fixture(&[(2, 0, 0), (5, 10, 0), (12, 0, 0)]);
        let ins = tl.place(0, Clip::new(SourceId(1), 0, 10, 7), Mode::Insert).unwrap();
        assert_eq!(ins.markers, tl.markers, "one track moved: the markers stay");
        assert_eq!(ins.end(), tl.end() + 10);
    }

    #[test]
    fn striainsertallmarkers_one_undo_step() {
        let tl = fixture(&[(2, 0, 0), (12, 0, 0)]);
        let mut st = EditorState::new(tl.clone());
        st.select(0, 1).unwrap();
        st.seek(7);
        assert_eq!(st.verb("insert-all"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the insert and the markers: one step");
        assert_eq!(ats(&st.timeline), alloc::vec![2, 22]);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores clips and markers together");
        let tm = fixture(&[(2, 0, 0), (12, 0, 0)]).set_marks((Some(5), Some(9))).unwrap();
        let mut sm = EditorState::new(tm);
        sm.select(0, 1).unwrap();
        assert_eq!(sm.verb("insert-marked-all"), Some(Ok(())));
        assert_eq!(ats(&sm.timeline), alloc::vec![2, 16], "B 0..4 into 5..9: the marker at 12 rides by 4");
        assert_eq!(sm.timeline.marks, (Some(5), Some(9)), "marks kept (SR905)");
    }

    /// NLE-INSERT-ALL-AV (owed): `insert-all` of a loaded AV source (B, whole reel 0..50, on V1 and A1) at 7 calls
    /// `place(.., InsertAll)` once per track, so every track ripples TWICE (by 100, not 50). The markers ride twice WITH
    /// that double ripple, so they still sit on their frames. This assert follows the double ripple and must change with
    /// it: the NLE-INSERT-ALL-AV fix flips it to 62 / 80.
    #[test]
    fn striainsertallmarkers_av_source_double_ride_follows_the_double_ripple() {
        let tl = fixture(&[(2, 0, 0), (12, 0, 0), (30, 0, 0)]);
        let mut st = EditorState::new(tl);
        assert_eq!(st.load_source(SourceId(1), &[Kind::Video, Kind::Audio]), Ok(()));
        st.seek(7);
        assert_eq!(st.verb("insert-all"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1);
        let b_on_a1 = st.timeline.tracks[1].clips.iter().find(|c| c.src == SourceId(1) && c.src_in == 0 && c.src_out == 10).map(|c| c.at);
        assert_eq!(b_on_a1, Some(80), "A1's B@30 moved once by 50 (SR9826: the room made once)");
        assert_eq!(ats(&st.timeline), alloc::vec![2, 62, 80], "the markers ride once with it (NLE-INSERT-ALL-AV BUILT by SR9826)");
    }
}

// ---- STRIAEXTRACTMARKSLOCKS (LEDGER SR9827): a locked track skipped by the range lift, one track tag (named tail block) ----
// NLE-EXTRACT-MARKS-LOCKS. `lift_range` leaves a locked track out of its inner-join drop, its splits and its picks, so a
// lift over the marks removes the material of every unlocked track and the locked ones keep theirs (a lift moves nothing
// outside the range, so sync holds). `extract_range` is unchanged: the editor refuses an extract that would change a
// locked track before it runs (editor.rs tail), since a skipped track would fall out of sync by the range length.
// [`Timeline::track_tag`] is the ONE `V1` / `A2` spelling (moved out of [`Timeline::locked_line`]).
// Fold note: sibling SR9824 (exec-rmbp-striaextractmarkers) edits `extract_range`'s `let lifted` line in place; this
// block leaves that line alone.
impl Timeline {
    /// STRIAEXTRACTMARKSLOCKS: track `t` by its kind and number, `V1` / `A2`.
    pub fn track_tag(&self, t: usize) -> String {
        alloc::format!("{}{}", if self.tracks.get(t).is_some_and(|x| x.kind == Kind::Video) { "V" } else { "A" }, self.track_number(t).unwrap_or(1))
    }
}

// ---- STRIAEXTRACTXFADETRIM (LEDGER SR9869): a join on or across a range mark dropped or trimmed to fit (named tail block) ----
// NLE-EXTRACT-MARKS-XFADE-TRIM. After `drop_inner_decor`, `lift_range` hands every join touching a mark tick to
// `fit_edge_decor` before its splits. A video transition whose window starts inside the range (`a <= at < b`) or whose
// outgoing clip is lifted (`at == b`, not from black) has one side of its cut lifted, so nothing is left to join: it is
// dropped through the model's `remove_transition`; an explicit audio crossfade with `a <= at <= b` the same way through
// `remove_audio_xfade`. A join whose cut lies before the in mark and whose window reaches across it keeps both clips (the
// incoming keeps its head `at..a`): it is trimmed to end at the in mark, the video transition through `fit_want` (the ask
// kept in `want`), the explicit audio crossfade shrunk to `a - at`. A from-black ON the out mark is kept (its incoming
// stays); `extract_range` still refuses it `Transition` when a kept clip ends at the in mark (owed
// NLE-EXTRACT-MARKS-XFADE-BLACK). `validate` stays the one gate.
// SR9827 skips locked tracks in `drop_inner_decor` and in the split loop; this fn's two collects and its two trims take
// the same filter (STRIAEXTRACTXFADELOCKS SR10151): a locked track's joins are neither dropped nor trimmed.
impl Timeline {
    /// STRIAEXTRACTXFADETRIM: `self` without the joins on a mark of `a..b`, the joins reaching across `a` trimmed to end there.
    fn fit_edge_decor(&self, a: i64, b: i64) -> Result<Timeline, EditError> {
        let gone = |at: i64, from_black: bool| (a <= at && at < b) || (at == b && !from_black);
        let across = |at: i64, dur: i64| at < a && a < at.saturating_add(dur);
        let mut video: Vec<(usize, i64)> = Vec::new();
        for (k, tr) in self.tracks.iter().enumerate().filter(|(_, tr)| !tr.locked) { // STRIAEXTRACTXFADELOCKS (SR10151): a locked track keeps its joins (file tail)
            for x in tr.transitions.iter().filter(|x| gone(x.at, x.from_black)) {
                video.push((k, x.at));
            }
        }
        let audio: Vec<(usize, i64)> = self.audio_xfades.iter().filter(|x| a <= x.at && x.at <= b && !self.xfade_locked(x)).map(|x| (x.track, x.at)).collect(); // STRIAEXTRACTXFADELOCKS (SR10151): and its crossfades (file tail)
        let mut tl = self.clone();
        for (k, at) in video {
            tl = tl.remove_transition(k, at)?;
        }
        for (k, at) in audio {
            tl = tl.remove_audio_xfade(k, at)?;
        }
        for tr in tl.tracks.iter_mut().filter(|tr| !tr.locked) { // STRIAEXTRACTXFADELOCKS (SR10151): a locked track's join is not trimmed (file tail)
            for x in tr.transitions.iter_mut().filter(|x| across(x.at, x.dur)) {
                let rooms = [(x.at, Some(a - x.at))];
                fit_want(x, &rooms);
            }
        }
        for x in tl.audio_xfades.iter_mut().filter(|x| across(x.at, x.dur) && !self.xfade_locked(x)) { // STRIAEXTRACTXFADELOCKS (SR10151): nor its crossfade (file tail)
            x.dur = a - x.at;
        }
        tl.validate()?;
        Ok(tl)
    }
}

// ---- STRIAEXTRACTXFADENOTE (LEDGER SR10092): how many joins a range lift drops and trims (named tail block) ----
// NLE-EXTRACT-MARKS-XFADE-NOTE. `range_decor_counts(a, b)` runs the range lift's own two decor steps (`drop_inner_decor`,
// then the parent's `fit_edge_decor`) on `self` and compares by (track, cut tick): a video transition or explicit audio
// crossfade of `self` with no join at the same place in the result was dropped; one still there with another `dur` was
// trimmed. No rule is copied: the count is what those fns do (both leave a locked track's joins as they are, the edge
// ones since STRIAEXTRACTXFADELOCKS SR10151, so those are never counted). A paired (derived) audio crossfade has no
// record and is not counted. `extract_range` runs the same steps through `lift_range`, so the count is the extract's too.
// `range_decor_line` is the ONE text both counts make (`None` when both are 0); the host face puts it on its note.
impl Timeline {
    /// STRIAEXTRACTXFADENOTE: how many joins a lift or extract of `a..b` drops and how many it trims; `self` unchanged.
    pub fn range_decor_counts(&self, a: i64, b: i64) -> Result<(usize, usize), EditError> {
        let fit = self.drop_inner_decor(a, b)?.fit_edge_decor(a, b)?;
        let (mut dropped, mut trimmed) = (0, 0);
        for (k, tr) in self.tracks.iter().enumerate() {
            for x in &tr.transitions {
                match fit.tracks[k].transitions.iter().find(|y| y.at == x.at) {
                    None => dropped += 1,
                    Some(y) if y.dur != x.dur => trimmed += 1,
                    Some(_) => {}
                }
            }
        }
        for x in &self.audio_xfades {
            match fit.audio_xfades.iter().find(|y| y.track == x.track && y.at == x.at) {
                None => dropped += 1,
                Some(y) if y.dur != x.dur => trimmed += 1,
                Some(_) => {}
            }
        }
        Ok((dropped, trimmed))
    }

    /// STRIAEXTRACTXFADENOTE: `<n> join(s) dropped, <m> join(s) trimmed to the in mark` (either part alone); `None` for 0, 0.
    pub fn range_decor_line(dropped: usize, trimmed: usize) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if dropped > 0 {
            parts.push(alloc::format!("{dropped} join{} dropped", if dropped == 1 { "" } else { "s" }));
        }
        if trimmed > 0 {
            parts.push(alloc::format!("{trimmed} join{} trimmed to the in mark", if trimmed == 1 { "" } else { "s" }));
        }
        if parts.is_empty() {
            return None;
        }
        Some(parts.join(", "))
    }
}

// ---- STRIAEXTRACTXFADELOCKS (LEDGER SR10151): a locked track's joins left whole by the range lift (named tail block) ----
// NLE-EXTRACT-MARKS-XFADE-LOCKS. SR9827's rule (a locked track keeps its joins) now holds at the edges too: SR9869's
// `fit_edge_decor` skips a locked track in its two collects and its two trims, as `drop_inner_decor` does, so a lift over
// a locked track's edge join keeps it whole and the other tracks' lift commits (before, the join was dropped or trimmed
// and the commit's lock guard refused the whole word `Locked`). [`Timeline::xfade_locked`] is the ONE spelling of "this
// explicit audio crossfade sits on a locked track", read by both decor fns. SR10092's `range_decor_counts` runs the two
// fns and needs no edit. A paired (derived) audio crossfade has no record and still follows its unlocked video
// transition onto a locked audio track (owed NLE-EXTRACT-MARKS-LOCK-DERIVED).
impl Timeline {
    /// STRIAEXTRACTXFADELOCKS: the explicit audio crossfade `x` sits on a locked track (a missing track is not locked).
    fn xfade_locked(&self, x: &AudioXfade) -> bool {
        self.tracks.get(x.track).is_some_and(|t| t.locked)
    }
}

// ---- STRIALINKAUTOINSERT (LEDGER SR9811): the pair one lay laid, linked (named tail block) ----
// `EditorState::place_tracks_at_playhead` (SR976) is THE road that lays one source range on several tracks in one act
// (`insert` / `overwrite` of a loaded source, the source drop, the bin's unused AV reel). `link_laid` gives the copy it
// laid on the first video track and the copy on the first audio track of that act ONE fresh group (SR911's rule: same
// tick, same length; here the same clip) through SR863's `set_group` + `next_group`, inside the lay's own commit. It
// touches no other clip: a pair the user parted with `unlink` stays parted, and an EDL-loaded pair is not linked here
// (that is `link_av`). The copy is found by `*c == clip`: after `place` no OTHER clip on that track starts at `clip.at`
// (Insert shifts every clip at or after it, the split tail included, by `clip.len()`; Overwrite carves `at..end`), so
// the match is the laid copy. `set_group` cannot fail here: both picks are indices just found, and `validate` (which
// reads no group) passed in `place`; the unlinked fallback is unreachable and kept only to stay total.
impl Timeline {
    /// STRIALINKAUTOINSERT: the clip `clip` just laid on the first video and the first audio track of `tracks` given ONE
    /// fresh group; unchanged when `tracks` lacks either kind or either copy is not found.
    pub fn link_laid(&self, tracks: &[usize], clip: Clip) -> Timeline {
        let first = |k: Kind| tracks.iter().copied().find(|&t| self.tracks.get(t).is_some_and(|tr| tr.kind == k));
        let at = |t: usize| self.tracks[t].clips.iter().position(|c| *c == clip);
        let (Some(v), Some(a)) = (first(Kind::Video), first(Kind::Audio)) else { return self.clone() };
        let (Some(i), Some(j)) = (at(v), at(a)) else { return self.clone() };
        self.set_group(&[(v, i), (a, j)], self.next_group()).unwrap_or_else(|_| self.clone())
    }
}

// ---- STRIARATEOFFGRIDTEXT (LEDGER SR9848): an off-grid cut is refused OffGrid, a bad rate Rate (named tail block) ----
// `EditError::Rate` reads "rate is not a positive speed (a dwell or reverse)", true for a rate-0 clip (`validate`), a
// dwell edit (`from_edits`) and an EDL `M2` speed of 0 or two signs, false for a cut, follow or fill that would split a
// source frame of a speed-changed clip: `place` Insert / Overwrite (and `freeze`), `split`, `slide`'s follow,
// `ripple_gap` (`freeze_all`) and editor.rs `fill_src_delta`. Those six sites keep their exact checks (`cut_clean`,
// `slide_follows_rated`, `rated_len`) and name `OffGrid`, whose ONE Display line both faces show through `refusal_note`.

#[cfg(test)]
mod striarateoffgridtext_tests {
    extern crate std;
    use super::*;

    const OFF: &str = "the cut would split a source frame of a speed-changed clip; move it by a frame or change the speed";

    /// The new text, the old one unchanged, and the row both faces show (`<word>: <text>`).
    #[test]
    fn striarateoffgridtext_texts() {
        assert_eq!(alloc::format!("{}", EditError::OffGrid), OFF);
        assert_eq!(alloc::format!("{}", EditError::Rate), "rate is not a positive speed (a dwell or reverse)");
        assert_eq!(crate::editor::refusal_note("split", &EditError::OffGrid), alloc::format!("split: {OFF}"));
        std::println!("striarateoffgridtext: {}", crate::editor::refusal_note("split", &EditError::OffGrid));
    }

    /// V1 = A[0,10)@0 at 0.5x (len 20, frames on even ticks) butted to A[20,30)@20: every off-grid site refuses
    /// `OffGrid`, the same op on the grid is laid, and a rate-0 clip stays `Rate`.
    #[test]
    fn striarateoffgridtext_sites_sort() {
        let mut slow = Timeline::new(25);
        let a = slow.add_source("A", 50);
        slow.add_track(Kind::Video);
        slow.tracks[0].clips = alloc::vec![Clip::new(a, 0, 10, 0).at_rate(0x8000), Clip::new(a, 20, 30, 20)];
        assert_eq!(slow.validate(), Ok(()));
        assert_eq!(slow.split(0, 3), Err(EditError::OffGrid), "split mid-hold");
        assert!(slow.split(0, 4).is_ok(), "split on the grid");
        assert_eq!(slow.place(0, Clip::new(a, 0, 2, 3), Mode::Insert), Err(EditError::OffGrid), "insert mid-hold");
        assert!(slow.place(0, Clip::new(a, 0, 2, 4), Mode::Insert).is_ok(), "insert on the grid");
        assert_eq!(slow.place(0, Clip::new(a, 0, 2, 3), Mode::Overwrite), Err(EditError::OffGrid), "overwrite mid-hold");
        assert!(slow.place(0, Clip::new(a, 0, 2, 4), Mode::Overwrite).is_ok(), "overwrite on the grid");
        assert_eq!(slow.slide(0, 1, 1), Err(EditError::OffGrid), "the 0.5x neighbour cannot end on a held half frame");
        assert!(slow.slide(0, 1, 2).is_ok(), "a whole source frame");
        assert_eq!(slow.freeze(3, 50).map(|r| r.1), Err(EditError::OffGrid), "freeze mid-hold");
        assert_eq!(slow.freeze_all(3, 50).map(|r| r.1), Err(EditError::OffGrid), "freeze-all mid-hold");
        assert_eq!(slow.set_rate(0, 0, 0), Err(EditError::Rate), "rate 0 is a bad rate");
        let mut dwell = slow.clone();
        dwell.tracks[0].clips[1].rate_q16 = 0;
        assert_eq!(dwell.validate(), Err(EditError::Rate), "a rate-0 clip is a bad rate");
        std::println!("striarateoffgridtext: 0.5x split / insert / overwrite / slide / freeze / freeze-all off grid -> {}; rate 0 -> {}", EditError::OffGrid, EditError::Rate);
    }
}

// ---- STRIAFREEZETBTEXT (LEDGER SR9864): a freeze on a non-1/fps time base reads its own text (named tail block) ----
// editor.rs `freeze_words` refuses `freeze` / `freeze-all` [<len>] when `Timeline::fps` is `None` (a time base that is
// not `1/n`, e.g. 1001/30000): no whole-frame hold length exists there. It returned `Rate`, whose text names a clip
// speed; it now names `FreezeBase`, whose ONE Display line both faces show through editor.rs `refusal_note`.
// FOLD NOTE: STRIAFREEZEMIX (SR9852, exec-rmbp-striafreezemix) adds `HoldMix` at the same enum tail and Display tail,
// after `OffGrid`: keep both lines (union), `FreezeBase` and `HoldMix` in fold order.

#[cfg(test)]
mod striafreezetbtext_tests {
    extern crate std;
    use super::*;

    const BASE: &str = "a freeze needs a whole-frame time base (1/fps), and this timeline's is not one";

    /// The new text, Rate's unchanged, and the row both faces show (`freeze: <text>`).
    #[test]
    fn striafreezetbtext_text() {
        assert_eq!(alloc::format!("{}", EditError::FreezeBase), BASE);
        assert_eq!(alloc::format!("{}", EditError::Rate), "rate is not a positive speed (a dwell or reverse)");
        assert_eq!(crate::editor::refusal_note("freeze", &EditError::FreezeBase), alloc::format!("freeze: {BASE}"));
        std::println!("striafreezetbtext: freeze on 1001/30000 -> {}", EditError::FreezeBase);
    }

    /// Every freeze form on a 1001/30000 timeline is refused `FreezeBase` and leaves the timeline as it was; 1/25 reads on.
    #[test]
    fn striafreezetbtext_words() {
        let mut st = crate::editor::EditorState::new(Timeline::new(25));
        st.timeline.tb = Timebase { num: 1001, den: 30000 };
        assert_eq!(st.timeline.fps(), None);
        let before = st.timeline.clone();
        for w in ["freeze", "freeze-all", "freeze 1.5", "freeze-all 00:00:01:05"] {
            assert_eq!(st.verb(w), Some(Err(EditError::FreezeBase)), "{w}");
            assert_eq!(st.timeline, before, "{w}: the timeline is unchanged");
        }
        assert_eq!(crate::editor::freeze_words("freeze", None), Some(Err(EditError::FreezeBase)));
        assert_eq!(crate::editor::freeze_words("freeze", Some(25)), Some(Ok((50, false))));
        assert_eq!(crate::editor::freeze_words("freezer", None), None, "not the word");
    }
}

// ---- STRIACLIPDURATIONRATE (LEDGER SR9850): a rated or reversed clip set by its timeline out edge (named tail block) ----
// SR9286's `set_duration` took the asked length as SOURCE ticks (`src_in + len`): a fast clip came out short, a slow one
// long, and on a reversed clip (SR9067) `trim_out` moves the START (`trimmed_at` anchors on the source edge the start
// shows), so the clip grew the wrong side even at 1x. A rated or reversed pick now takes `rated_span`: the source span
// whose timeline length (THE `Clip::len` road, `rated_len`) is the asked one, the largest such, `scale_q16(len)`. A slow
// clip has no span for some lengths (0.5x: an odd one), off its frame grid, refused `EditError::OffGrid` (SR9848) as
// `cut_clean` refuses an off-grid cut. The span is laid on the source edge
// the timeline END shows: forward `src_out` through `trim_out` / `ripple_trim_out`, reversed `src_in` through `trim_in` /
// `ripple_trim_in` (both keep `at` on a reversed clip). The 1x forward path is SR9286's, unchanged.
// NLE-RATED-SPAN-ONE (SR10170): SR9845's `fill_src_delta` (editor.rs) takes this same `rated_span`
// (`let n = crate::rated_span(&c, want)?;`): one conversion for fill and duration, its own copy gone.

/// STRIACLIPDURATIONRATE: the source span whose timeline length at `c`'s rate is exactly `want`; `OffGrid` when none (SR9848).
pub(crate) fn rated_span(c: &Clip, want: i64) -> Result<i64, EditError> {
    let n = scale_q16(want, eff_rate(c.rate_q16));
    if rated_len(n, c.rate_q16) != want {
        return Err(EditError::OffGrid);
    }
    Ok(n)
}

/// STRIACLIPDURATIONRATE: clip `idx` of `track` (its value `c`, rated or reversed) `len` timeline ticks long by its
/// timeline out edge (`ripple`: the rest of its track follows), through the trim op of the source edge that edge shows.
fn rated_duration(tl: &Timeline, track: usize, idx: usize, c: Clip, len: i64, ripple: bool) -> Result<Timeline, EditError> {
    let n = rated_span(&c, len)?;
    match (c.reverse, ripple) {
        (false, false) => tl.trim_out(track, idx, c.src_in + n),
        (false, true) => tl.ripple_trim_out(track, idx, c.src_in + n),
        (true, false) => tl.trim_in(track, idx, c.src_out - n),
        (true, true) => tl.ripple_trim_in(track, idx, c.src_out - n),
    }
}
// ---- STRIACLIPDURATIONSTEPRATE (LEDGER SR9854): the next reachable length of a duration step (named tail block) ----
// SR9302's `duration-` / `duration+` asked `len() + d`, one timeline tick, but a slow clip reaches only the lengths on its
// frame grid (0.5x: even ones), so the parent's `rated_span` refused the step `Rate` every time. The derivation (nothing
// was run): write L(n) = `rated_len(n, r)`. At r >= 1x, L(n+1) - L(n) is 0 or 1, so every length is reachable and
// `rated_span(len + d)` is exact: the step stays `len() + d`, one tick, as SR9302 had it (1x, fast, reversed 1x). At r < 1x,
// 0x10000 / r > 1, so L is STRICTLY increasing in n: every reachable length is L(m) for exactly one m, the smallest above
// L(n0) is L(n0 + 1) and the largest below is L(n0 - 1) (n0 the clip's source span). And `rated_span(L(m))` is m: from
// want = ceil(m * 0x10000 / r), m <= want * r / 0x10000 < m + r / 0x10000 < m + 1, so the floor is m and the step is never
// refused `Rate`. So the slow step is `rated_len(n0 + d, r)`: a closed form, no search (one evaluation). Read with
// |d| > 1 it steps |d| source frames, not |d| ticks (the words send only -1 / +1). Below one source frame (n0 + d <= 0)
// `rated_len` returns the span as it is, and `set_duration`'s own `len < 1` refuses it `EditError::Duration`. A reversed
// clip's length goes through the same `set_duration` -> `rated_duration`, so it steps on the side the parent picks.

/// STRIACLIPDURATIONSTEPRATE: the length a duration step of `d` asks of `c`: `len() + d` at 1x and faster, else the
/// length of its source span plus `d` frames (the next reachable length in that direction).
pub(crate) fn step_len(c: &Clip, d: i64) -> i64 {
    let r = eff_rate(c.rate_q16);
    if r >= 0x1_0000 {
        return c.len() + d;
    }
    rated_len(c.src_out - c.src_in + d, r)
}

#[cfg(test)]
mod striaclipdurationsteprate_tests {
    use super::*;

    /// The derivation, numerically: over spans 1..200 at 0.25x..2x, a step up (and a step down that leaves 1 or more)
    /// has a source span (`rated_span` Ok); at 1x and faster it moves exactly one tick; at a slow rate it moves and no
    /// reachable length lies strictly between the old and the new.
    #[test]
    fn striaclipdurationsteprate_step_len_derivation() {
        for rate in [0x4000u32, 0x6666, 0x8000, 0xC000, 0x1_0000, 0x1_8000, 0x2_0000] {
            for span in 1..=200i64 {
                let c = Clip::new(SourceId(0), 0, span, 0).at_rate(rate);
                let old = c.len();
                let (up, down) = (step_len(&c, 1), step_len(&c, -1));
                assert!(rated_span(&c, up).is_ok(), "rate {rate:#x} span {span}: up {up}");
                if down >= 1 {
                    assert!(rated_span(&c, down).is_ok(), "rate {rate:#x} span {span}: down {down}");
                }
                if rate >= 0x1_0000 {
                    assert_eq!((up, down), (old + 1, old - 1), "rate {rate:#x} span {span}: one tick");
                    continue;
                }
                assert!(down < old && old < up, "rate {rate:#x} span {span}: {down} < {old} < {up}");
                for m in 1..=span + 2 {
                    let l = rated_len(m, rate);
                    assert!(!(old < l && l < up), "rate {rate:#x} span {span}: {l} between {old} and {up}");
                    assert!(!(down < l && l < old), "rate {rate:#x} span {span}: {l} between {down} and {old}");
                }
            }
        }
    }
}

// ---- STRIAFREEZEMIX (LEDGER SR9852): a freeze inside a transition's mix refused by name (named tail block) ----
// A transition on cut `at` mixes ticks `at..at + dur` (the incoming over the outgoing's handle, the weight moving with the
// tick). A hold is ONE clip's frame, and the model holds no constant-weight mix (NLE-FREEZE-MIX-HOLD owed), so
// `Timeline::freeze` refuses by name (`EditError::HoldMix`) where the picture at the playhead is a mix that the hold would
// replace: strictly inside a plain or from-black transition on the winning clip's head (there `place` used to refuse with
// the false `Handle` text), and under a transition to black above the clip winner (the schedule's own `black_over`: there
// `top` skipped the black and the hold took a lower track's picture, or said `NoClip`). On the cut tick itself the hold
// becomes the transition's incoming and that tick's picture is kept, so it is not refused; neither is any tick past the mix.
impl Timeline {
    /// STRIAFREEZEMIX: the transition whose mix the picture shows at tick `t` and a hold could not keep: a transition to
    /// black over the video winner (`schedule::black_over`), else a plain / from-black transition on the winning clip's
    /// head with `at < t < at + dur`. `None`: a freeze at `t` holds what the preview shows (or refuses for another reason).
    pub fn freeze_mix(&self, t: i64) -> Option<Transition> {
        let win = crate::schedule::top(self, Kind::Video, t);
        if let Some((_, x)) = crate::schedule::black_over(self, t, win.map(|(k, _)| k)) {
            return Some(x);
        }
        let (k, ci) = win?;
        let c = self.tracks[k].clips[ci];
        self.tracks[k].transitions.iter().copied().find(|x| !x.to_black && x.at == c.at && x.at < t && t < x.at + x.dur)
    }
}

#[cfg(test)]
mod striafreezemix_tests {
    extern crate std;
    use super::*;

    /// V1: A[0,20)@0 | B[0,20)@20, a 6-tick dissolve on the cut at 20 (mix ticks 20..26).
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        tl.add_transition(0, 20, TransitionKind::Dissolve, 6).unwrap()
    }

    #[test]
    fn striafreezemix_inside_the_mix_refused() {
        let tl = fixture();
        for t in 21..=25 {
            assert_eq!(tl.freeze(t, 50), Err(EditError::HoldMix), "tick {t} shows the mix");
            assert_eq!(tl.freeze_mix(t), Some(tl.tracks[0].transitions[0]), "tick {t}");
        }
        assert_eq!(tl.freeze_all(23, 50), Err(EditError::HoldMix), "freeze-all rides freeze's refusal");
        assert_eq!((tl.freeze_mix(20), tl.freeze_mix(26), tl.freeze_mix(10)), (None, None, None));
        assert!(std::format!("{}", EditError::HoldMix).contains("transition's mix"));
        std::println!("striafreezemix: freeze at 21..=25 inside a 6-tick dissolve at 20 -> HoldMix");
    }

    #[test]
    fn striafreezemix_cut_tick_and_past_the_mix() {
        let tl = fixture();
        let (on_cut, track) = tl.freeze(20, 50).unwrap();
        let h = on_cut.tracks[0].clips[1];
        assert_eq!((track, h.src, h.src_in, h.at, h.len()), (0, SourceId(1), 0, 20, 50), "the hold is the incoming at the cut");
        assert_eq!(on_cut.tracks[0].transitions[0].at, 20, "the transition stays on the cut: it dissolves into the hold");
        let (past, _) = tl.freeze(26, 50).unwrap();
        assert_eq!((past.tracks[0].clips[1].at, past.tracks[0].clips[1].len(), past.tracks[0].clips[2].at), (20, 6, 26), "the head keeps the whole transition");
    }

    #[test]
    fn striafreezemix_from_black_and_to_black() {
        let mut fb = Timeline::new(25);
        let b = fb.add_source("B", 50);
        fb.add_track(Kind::Video);
        fb.tracks[0].clips = alloc::vec![Clip::new(b, 0, 20, 20)];
        let fb = fb.add_transition_from_black(0, 20, TransitionKind::Dissolve, 6).unwrap();
        assert_eq!(fb.freeze(22, 50), Err(EditError::HoldMix), "inside a fade from black");

        let mut tb = Timeline::new(25);
        let a = tb.add_source("A", 50);
        tb.add_track(Kind::Video);
        tb.add_track(Kind::Video);
        tb.tracks[0].clips = alloc::vec![Clip::new(a, 0, 40, 0)];
        tb.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        let tb = tb.add_transition_to_black(1, 20, TransitionKind::Dissolve, 6).unwrap();
        assert_eq!(tb.freeze_mix(22).map(|x| (x.at, x.to_black)), Some((20, true)), "V2's fade to black wins over V1's clip");
        assert_eq!(tb.freeze(22, 50), Err(EditError::HoldMix), "once V1's frame, a picture the preview does not show");
        assert!(tb.freeze(26, 50).is_ok(), "past the fade V1 shows, and holds");
        let mut alone = tb.clone();
        alone.tracks.remove(0);
        assert_eq!(alone.freeze(22, 50), Err(EditError::HoldMix), "once NoClip: the black is the transition's");
    }

    #[test]
    fn striafreezemix_refusal_pushes_no_undo_step() {
        let tl = fixture();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(23);
        assert_eq!(st.verb("freeze"), Some(Err(EditError::HoldMix)));
        assert_eq!(st.verb("freeze-all"), Some(Err(EditError::HoldMix)));
        assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "a refusal leaves the state");
        st.seek(20);
        assert_eq!(st.verb("freeze"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the cut tick holds in one commit");
    }
}
// ---- STRIAFREEZELOOK (LEDGER SR9862): the hold is the frozen clip's value, timing replaced (named tail block) ----
// NLE-FREEZE-LOOK. `Timeline::freeze` once built its hold with `Clip::new`, which carries only the source and the frame, so
// a freeze on a cropped, graded, placed or half-opaque clip held the uncropped, ungraded, whole-frame, opaque picture: not
// what the preview showed. The hold is now [`Clip::held`]: the frozen clip's VALUE by struct update, its timing replaced
// (source window = the one frame `f..f+1`, `at` = the playhead; the caller's `at_rate(hold_rate(n))` sets the rate). The
// key clock (`key_tick` / `src_tick` / `pan_at`: `src_in + (t - at)`) is relative to the clip's own start, so copied keys
// would ANIMATE across a hold: keyed opacity and placement collapse to their value at the frozen tick through THE one
// evaluators (`Clip::opacity_at`, `Clip::xform_at`) and their keys are cleared. Reset: the fades (they belong to the clip's
// head / tail, which `split_at`'s two halves keep), the sound keys `gain_env` / `pan_keys` (clock-bound; never heard on a
// video track), `reverse` (a one-tick span shows `f` either way), `off` (a hold is shown) and `group` (a hold is a new clip
// the person made, never a third link member on one track; the split halves keep their group as before). Kept: `src`,
// `crop`, `grade`, `gain_cdb`, `pan_cq8`, `label`, `name`. A default-look clip gives the hold `Clip::new` gave, field by field.
// The kernel Player reads a hold's look only through timeline_core (`grade_at`, `schedule::step_opacity`, `place_step`, its
// crop road): no vplay.rs edit.

impl Clip {
    // A NEW `Clip` FIELD MUST BE SORTED HERE (kept by `..*self`, collapsed, or reset) and in `striafreezelook_every_field_sorted`.
    /// STRIAFREEZELOOK: this clip held on source tick `f` from timeline tick `t` (the caller sets the hold rate): its picture
    /// state kept, keyed opacity / placement collapsed to their value at `t`, the head / tail and clock-bound fields reset.
    pub fn held(&self, f: i64, t: i64) -> Clip {
        Clip { src_in: f, src_out: f + 1, at: t, opacity: self.opacity_at(t), opacity_keys: OpacityKeys::NONE, xform: self.xform_at(t), xkeys: XKeys::NONE, fade_in: 0, fade_out: 0, gain_env: GainEnv::EMPTY, pan_keys: PanKeys::EMPTY, reverse: false, off: false, group: 0, ..*self }
    }
}

#[cfg(test)]
mod striafreezelook_tests {
    extern crate std;
    use super::*;

    const HALF_LEFT: Crop = Crop { l: 0, t: 0, r: 500, b: 0 };
    const WARM: Grade = Grade { brightness: 100, contrast: -50, saturation: 200 };
    const CORNER: Xform = Xform { x: 100, y: 100, s: 500 };

    /// V1: A[0,20)@0 (cropped to its left half, opacity 50, graded, placed, labelled, named, grouped) and B[0,10)@30; A1: A[0,20)@0.
    fn fixture() -> Timeline {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 50);
        let b = tl.add_source("B", 50);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        let looked = Clip { crop: HALF_LEFT, opacity: 50, grade: WARM, xform: CORNER, label: 3, name: ClipName::new("take").unwrap(), group: 7, ..Clip::new(a, 0, 20, 0) };
        tl.tracks[0].clips = alloc::vec![looked, Clip::new(b, 0, 10, 30)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, 20, 0)];
        tl
    }

    #[test]
    fn striafreezelook_hold_keeps_the_look() {
        let tl = fixture();
        let (fr, track) = tl.freeze(7, 50).unwrap();
        assert_eq!(track, 0);
        let h = fr.tracks[0].clips[1];
        assert_eq!((h.src_in, h.src_out, h.at, h.rate_q16, h.len()), (7, 8, 7, 1311, 50), "the timing is the hold's");
        assert_eq!(h.crop, HALF_LEFT, "the crop is kept: the left half, as the preview showed");
        assert_eq!(h.opacity, 50, "the opacity is kept");
        assert_eq!(h.grade, WARM, "the grade is kept");
        assert_eq!(h.xform, CORNER, "the placement is kept");
        assert_eq!(h.label, 3, "the label is kept");
        assert_eq!(h.name.as_str(), "take", "the name is kept");
        assert_eq!(h.group, 0, "a hold is a new clip: no link group");
        assert_eq!((fr.tracks[0].clips[0].group, fr.tracks[0].clips[2].group), (7, 7), "the split halves keep their group");
        assert!((7..57).all(|t| h.src_at(t) == 7 && h.opacity_at(t) == 50 && h.xform_at(t) == CORNER), "a still picture");
        std::println!("striafreezelook: freeze at 7 on a cropped / 50 % / graded / placed clip -> the hold keeps all four");
    }

    #[test]
    fn striafreezelook_keys_collapse_to_the_frozen_tick() {
        let mut tl = fixture();
        let c = &mut tl.tracks[0].clips[0];
        c.opacity_keys = OpacityKeys::NONE.with(0, 0).unwrap().with(20, 100).unwrap();
        c.xkeys = XKeys::NONE.with(0, Xform::NONE).unwrap().with(20, CORNER).unwrap();
        let frozen = tl.tracks[0].clips[0];
        let (fr, _) = tl.freeze(7, 50).unwrap();
        let h = fr.tracks[0].clips[1];
        assert_eq!(h.opacity, frozen.opacity_at(7), "the keyed opacity at the frozen tick");
        assert_ne!(h.opacity, OPAQUE, "the keys moved the opacity at 7");
        assert_eq!(h.xform, frozen.xform_at(7), "the keyed placement at the frozen tick");
        assert_ne!(h.xform, Xform::NONE, "the keys moved the placement at 7");
        assert_eq!((h.opacity_keys, h.xkeys), (OpacityKeys::NONE, XKeys::NONE), "the keys are cleared");
        assert!((7..57).all(|t| h.opacity_at(t) == h.opacity && h.xform_at(t) == h.xform), "the hold does not animate");
        std::println!("striafreezelook: keyed opacity {} and placement {:?} at 7 held constant", h.opacity, h.xform);
    }

    #[test]
    fn striafreezelook_every_field_sorted() {
        // A full literal: a new `Clip` field fails to compile here until it is sorted below and in `Clip::held`.
        let c = Clip {
            src: SourceId(1),
            src_in: 4,
            src_out: 24,
            at: 10,
            gain_cdb: -300,
            fade_in: 2,
            fade_out: 3,
            rate_q16: 0x2_0000,
            crop: HALF_LEFT,
            opacity: 50,
            group: 7,
            grade: WARM,
            pan_cq8: -40,
            xform: CORNER,
            xkeys: XKeys::NONE.with(4, Xform::PIP).unwrap(),
            opacity_keys: OpacityKeys::NONE.with(4, 30).unwrap(),
            pan_keys: PanKeys::EMPTY.with(4, 60).unwrap(),
            gain_env: GainEnv::EMPTY.with(4, -600).unwrap(),
            reverse: true,
            off: true,
            label: 3,
            name: ClipName::new("take").unwrap(),
            keep_pitch: false, // fold3 round three: SR9921's field, its default; its sort (kept or reset by `Clip::held`) is tabled SR9862 x SR9921, no assert added
        };
        let t = 12;
        let f = c.src_at(t);
        let h = c.held(f, t).at_rate(hold_rate(50));
        // identity: kept.
        assert_eq!(h.src, c.src);
        assert_eq!(h.label, c.label);
        assert_eq!(h.name, c.name);
        // timing: replaced.
        assert_eq!((h.src_in, h.src_out, h.at, h.rate_q16), (f, f + 1, t, hold_rate(50)));
        assert!(!h.reverse, "reset: a one-tick span shows f either way");
        // picture: kept, or collapsed to the value at `t` with the keys cleared.
        assert_eq!(h.crop, c.crop);
        assert_eq!(h.grade, c.grade);
        assert_eq!((h.opacity, h.opacity_keys), (c.opacity_at(t), OpacityKeys::NONE));
        assert_eq!(h.opacity, 30, "the one point's percent");
        assert_eq!((h.xform, h.xkeys), (c.xform_at(t), XKeys::NONE));
        assert_eq!(h.xform, Xform::PIP, "the one point's placement");
        // sound: the statics kept, the head / tail and the clock-bound keys reset.
        assert_eq!((h.gain_cdb, h.pan_cq8), (c.gain_cdb, c.pan_cq8));
        assert_eq!((h.fade_in, h.fade_out), (0, 0));
        assert_eq!(h.gain_env, GainEnv::EMPTY);
        assert_eq!(h.pan_keys, PanKeys::EMPTY);
        // switches: reset.
        assert!(!h.off, "a hold is shown");
        assert_eq!(h.group, 0, "a hold is a new clip: no link group");
        std::println!("striafreezelook: every Clip field sorted (kept / replaced / collapsed / reset)");
    }

    #[test]
    fn striafreezelook_default_look_unchanged() {
        let mut tl = fixture();
        let a = tl.tracks[0].clips[0].src;
        tl.tracks[0].clips[0] = Clip::new(a, 0, 20, 0);
        let (fr, _) = tl.freeze(7, 50).unwrap();
        assert_eq!(fr.tracks[0].clips[1], Clip::new(a, 7, 8, 7).at_rate(hold_rate(50)), "a default-look clip holds as before");
    }

    #[test]
    fn striafreezelook_freeze_all_keeps_the_look() {
        let tl = fixture();
        let (fr, track) = tl.freeze_all(7, 50).unwrap();
        let h = fr.tracks[track].clips[1];
        assert_eq!((h.crop, h.opacity, h.grade, h.xform, h.group), (HALF_LEFT, 50, WARM, CORNER, 0));
        assert_eq!(fr.tracks[1].clips[1].at, 57, "A1 takes the gap");
    }

    #[test]
    fn striafreezelook_edl_round_trip() {
        let mut tl = fixture();
        tl.tracks.remove(1);
        let (fr, _) = tl.freeze(7, 50).unwrap();
        let s = crate::edl::write(&fr, "LOOK").unwrap();
        assert_eq!(s.matches("M2 ").count(), 1, "{s}");
        let back = crate::edl::parse(&s, 25).unwrap();
        assert_eq!(back, fr, "{s}");
        assert_eq!(crate::edl::write(&back, "LOOK").unwrap(), s, "write(parse(write)) byte-identical");
    }

    #[test]
    fn striafreezelook_one_undo_step() {
        let tl = fixture();
        let mut st = crate::editor::EditorState::new(tl.clone());
        st.seek(7);
        assert_eq!(st.verb("freeze"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1);
        assert_eq!(st.timeline.tracks[0].clips[1].crop, HALF_LEFT);
        assert!(st.undo());
        assert_eq!(st.timeline, tl, "one undo restores the whole timeline");
    }
}

// ---- STRIACLIPHEALRATE (LEDGER SR9851): the joined clip at any rate and direction, the exact inverse of the cut (named tail block) ----
// NLE-CLIP-HEAL-RATE. `split` admits a cut of a rated or reversed clip only where THE cut `cut_halves` gives clean halves
// (`cut_clean`), so a heal joins two clips only where that same cut of the joined clip at the join gives both back: a
// reversed pair continues at `b.src_out == a.src_in` (its head holds the high source ticks), a forward one at
// `b.src_in == a.src_out`, and the joined clip ends where `b` ends with `b`'s source ticks unshifted. A rated pair whose
// joined `len()` misses the halves' sum under the rate rounding, or whose tail's ticks would shift, is refused `Heal`; so is
// a reversed pair laid forward-continuing (it healed into wrong frames before). At 1x forward this is the old test.

/// STRIACLIPHEALRATE: `a` and `b` joined into one clip when `b` continues `a` in `a`'s direction (forward
/// `b.src_in == a.src_out`, reversed `b.src_out == a.src_in`) and THE cut `cut_halves` of the joined clip at `a.end()`
/// gives back exactly `a`'s window ending at `a.end()` and `b`'s window from `b.at` to `b.end()`; else None.
fn healed(a: &Clip, b: &Clip) -> Option<Clip> {
    let j = if a.reverse { Clip { src_in: b.src_in, ..*a } } else { Clip { src_out: b.src_out, ..*a } };
    let on = if a.reverse { b.src_out == a.src_in } else { b.src_in == a.src_out };
    let (h, w) = cut_halves(&j, a.end());
    (on && h.end() == a.end()
        && j.end() == b.end()
        && (h.src_in, h.src_out) == (a.src_in, a.src_out)
        && (w.src_in, w.src_out, w.at) == (b.src_in, b.src_out, b.at))
        .then_some(j)
}

// ---- STRIAALIGNLINKED (LEDGER SR9832): linked mates ride their leader's align delta (named tail block) ----
// NLE-ALIGN-LINKED. The align words and `butt` (editor.rs `align`, `align_here`, `align_end_here`, `butt`) gave every
// set member its OWN anchor, so a linked pair (`Clip::group`, `Timeline::mates`) of unequal lengths came apart. Every other
// move on this line carries mates by ONE shared delta (`move_many`, the linked slide; the linked trim by one source delta),
// so here each link group IN THE SET has one LEADER: the primary for its own group, else the group's first pick in
// `(track, idx)` order. Leaders and every group-0 pick go to the op unchanged; each other set member of a group is a RIDER
// moved by its leader's delta (landing minus original `at`) through THE per-pick walk `align_each`, one rider per call.
// Only set members ride: a mate narrowed out of the set (`alone`, `select-video`) stays where it is, as for every set op.
// `stay` (align-start / align-end): a group with a pick on the primary's track stays whole (delta 0), as that pick is
// left out of the align. A leader with no landing (butt's pick alone on its track) gives its riders delta 0.
// THE ZIP: a leader's landing is found by pairing each track's leaders in idx order with that track's landings in `at`
// order. The orders agree for each op: `align_to`, `align_here` and `align_end_here` go through `align_each`, which
// refuses two picks on one track, so a track holds at most one leader and one landing (`align_to` lands nothing on the
// primary's track: those leaders get no delta, and their groups stay anyway); `butt` lands every pick of a busy track
// and never reorders a track (an unselected clip between two picks is refused, each later pick meets the running end of
// the one before), so its landings on a track sorted by `at` are its leaders in idx order (the primary's landing comes
// first in its list, which the sort undoes). Riders move leftward ones in ascending `at`, then rightward ones in
// descending `at`, each found by `clip_at` on its unmoved tick (unique: the value has no overlap), so no rider meets
// another's old place unless two riders cross (owed NLE-ALIGN-LINKED-CROSS). A rider that does not move is landed only
// when its track has other landings, so `align_land` keeps it in the set. Every pick riding with no leader to move is
// the unchanged value (no step). Group 0 everywhere: every pick leads and the op sees the same picks.
impl Timeline {
    /// STRIAALIGNLINKED: `op` (an align op) run on the leaders of `picks`, then each rider moved by its leader's delta;
    /// returns the value and the op's landings followed by the riders'.
    pub fn align_ride(&self, picks: &[(usize, usize)], primary: Option<(usize, usize)>, stay: bool, op: impl Fn(&Timeline, &[(usize, usize)]) -> Result<(Timeline, Vec<(usize, i64)>), EditError>) -> Result<(Timeline, Vec<(usize, i64)>), EditError> {
        let mut picks = picks.to_vec();
        picks.sort_unstable();
        picks.dedup();
        let group = |p: (usize, usize)| self.tracks.get(p.0).and_then(|t| t.clips.get(p.1)).map_or(0, |c| c.group);
        let on_stay = |p: (usize, usize)| stay && primary.is_some_and(|pr| pr.0 == p.0);
        let held: Vec<u32> = picks.iter().copied().filter(|&p| on_stay(p)).map(|p| group(p)).filter(|&g| g != 0).collect();
        let mut lead_of: Vec<(u32, (usize, usize))> = Vec::new();
        if let Some(pr) = primary.filter(|&p| picks.contains(&p) && group(p) != 0) {
            lead_of.push((group(pr), pr));
        }
        let mut leaders: Vec<(usize, usize)> = Vec::new();
        let mut riders: Vec<((usize, usize), Option<(usize, usize)>)> = Vec::new();
        for &p in &picks {
            let g = group(p);
            if g == 0 || on_stay(p) {
                leaders.push(p);
            } else if held.contains(&g) {
                riders.push((p, None));
            } else {
                match lead_of.iter().find(|l| l.0 == g) {
                    Some(&(_, l)) if l == p => leaders.push(p),
                    Some(&(_, l)) => riders.push((p, Some(l))),
                    None => {
                        lead_of.push((g, p));
                        leaders.push(p);
                    }
                }
            }
        }
        if !riders.is_empty() && leaders.iter().all(|&p| on_stay(p)) {
            return Ok((self.clone(), Vec::new()));
        }
        let (mut tl, mut landed, pre) = self.align_lead(&leaders, &riders, &op)?; // STRIAALIGNLEADCROSS (SR9872): on the op's Overlap, retried once with every rider parked (lib.rs tail)
        let mut delta: Vec<((usize, usize), i64)> = Vec::new();
        for t in 0..self.tracks.len() {
            let mut ats: Vec<i64> = landed.iter().filter(|l| l.0 == t).map(|l| l.1).collect();
            ats.sort_unstable();
            for (&l, at) in leaders.iter().filter(|l| l.0 == t).zip(ats) {
                if let Some(c) = self.tracks[t].clips.get(l.1) {
                    delta.push((l, at - c.at));
                }
            }
        }
        let mut moves: Vec<(usize, i64, i64)> = Vec::new();
        for &(r, l) in &riders {
            let c = *self.tracks.get(r.0).ok_or(EditError::NoTrack)?.clips.get(r.1).ok_or(EditError::NoClip)?;
            let d = l.and_then(|l| delta.iter().find(|x| x.0 == l)).map_or(0, |x| x.1);
            moves.push((r.0, c.at, d));
        }
        moves.sort_by_key(|&(t, at, d)| if d < 0 { (0u8, at, t) } else { (1u8, -at, t) });
        tl.align_unpark(&mut moves, pre)?; // STRIAALIGNLEADCROSS (SR9872): a retried word's riders back from the retry's park (lib.rs tail)
        let mut still: Vec<(usize, i64)> = Vec::new();
        let park = tl.align_park(&moves)?; // STRIAALIGNLINKEDCROSS (SR9863): the moving riders parked past the value first (lib.rs tail)
        for (t, at, d) in moves {
            if d == 0 {
                still.push((t, at));
                continue;
            }
            let i = tl.clip_at(t, at + park).ok_or(EditError::NoClip)?; // STRIAALIGNLINKEDCROSS (SR9863): found at its park (lib.rs tail)
            tl = tl.align_each(alloc::vec![(t, i)], |_| at + d)?.0;
            landed.push((t, at + d));
        }
        for (t, at) in still {
            if landed.iter().any(|l| l.0 == t) {
                landed.push((t, at));
            }
        }
        Ok((tl, landed))
    }
}
// ---- STRIAALIGNLINKEDCROSS (LEDGER SR9863): moving riders parked past the value, then landed (named tail block) ----
// NLE-ALIGN-LINKED-CROSS. `align_ride` laid its riders one at a time, so each landing was validated against the OTHER
// riders' old places: two riders on one track that must pass each other (A1 [0, 10) +20 and [20, 30) -20) were refused
// `Overlap` although the end state is legal. No op moves several clips to their OWN targets under one validate
// (`move_many` / `move_riding` take one delta; `place` carves), so every moving rider (delta != 0) first leaves for a PARK
// in ONE `move_riding` transaction by one delta `P`, then the parent's walk lands each at `at + delta` (`align_each`).
// THE BOUND: `P` is the largest of the value's `end()` and every mover's landing end `at + delta + len`, so each parked
// clip starts at `at + P >= P` (`at >= 0`), past every clip of the value and every landing; the parked clips are one
// track's disjoint clips shifted by one delta, so they stay disjoint. Every value on the way is the fixed clips, a subset
// of the landings and parked clips that touch nothing, so a landing is refused (`Overlap`, `Negative`) exactly when the
// END state is. Overflow: every sum is `checked_add`, and a parked end `end() + P <= 2 * max end` fits i64 for any value
// whose clips end below `i64::MAX / 2` ticks; past that the park is skipped (`P = 0`) and the parent's walk runs as before.
// A join on a rider's cut is refused `Transition` by the park's `retarget_transitions`, as the walk's `move_clip` refused
// it, so whenever the walk succeeded the value is the same; a word with two faults may now name the other one. `self` is
// replaced only on success: a refusal leaves the caller's timeline (the editor commits nothing). No mover: `P = 0`, no edit.
impl Timeline {
    /// STRIAALIGNLINKEDCROSS: park every mover of `moves` (`(track, at, delta)`, delta != 0, found by `clip_at(track, at)`)
    /// by one delta past the value and every landing; returns that delta (0: nothing parked).
    fn align_park(&mut self, moves: &[(usize, i64, i64)]) -> Result<i64, EditError> {
        let mut picks: Vec<(usize, usize)> = Vec::new();
        let mut bound = Some(self.end());
        for &(t, at, d) in moves.iter().filter(|m| m.2 != 0) {
            let i = self.clip_at(t, at).ok_or(EditError::NoClip)?;
            let len = self.tracks[t].clips[i].len();
            bound = bound.zip(at.checked_add(d).and_then(|x| x.checked_add(len))).map(|(b, x)| b.max(x));
            picks.push((t, i));
        }
        let Some(p) = bound.filter(|_| !picks.is_empty()) else { return Ok(0) };
        if picks.iter().any(|&(t, i)| self.tracks[t].clips[i].end().checked_add(p).is_none()) {
            return Ok(0);
        }
        *self = self.move_riding(&picks, p)?;
        Ok(p)
    }
}

// ---- STRIAALIGNLEADCROSS (LEDGER SR9872): a leader into a rider's old spot, the op retried with the riders parked (named tail block) ----
// NLE-ALIGN-LINKED-LEADCROSS. `align_ride` runs the leaders' op FIRST with every rider in its old place, so a LEADER that
// must land where a rider of another group still sits on its track was refused `Overlap` although the end state is legal
// (align-start to V2 [20, 30) with V1 [0, 10) linked to A1 [20, 30) and an A1 pick at [50, 60)). The op still runs first,
// as before; ONLY on its `Overlap` is it retried once on a value in which every rider (moving or not) is parked past the
// value in ONE `move_riding` by `align_lead_park` (twice the value's end, the ONE park distance and its overflow check:
// a parked end is at most three times the end), the leaders found there by position (`clip_at` on each one's original
// `at`: leaders never park). The ops read the riders only through indices: a leader behind a rider on its track (found by
// position), a rider BETWEEN two leaders on its track (`butt`'s between-picks rule) and a rider AHEAD of the primary on
// its track (`butt` finds its captured `sel` by position, SR9886; `align_to`'s primary track holds no rider under `stay`);
// for a rider between the retry is not tried and the op's `Overlap` stands (owed NLE-ALIGN-LINKED-LEADCROSS-BETWEEN). Every retry
// failure returns that first `Overlap`, so a word that succeeded or was refused before this block is byte-identical
// (no retry, distance 0). After a retry the parent's zip runs on the original value as before; `align_unpark` then sends
// every rider that does not move back by the distance in ONE `move_riding` (a leader on its spot: a true end-state
// collision, `Overlap`) and rewrites every mover's `(track, at, delta)` to `(track, at + pre, delta - pre)`, so the
// parent's `align_park` finds it at its park and the parent's walk lands it at its original `at + delta`.
impl Timeline {
    /// STRIAALIGNLEADCROSS: the retry's park distance, twice the value's end; `None` when nothing parks or a parked end
    /// (at most three times the end) would not fit i64.
    fn align_lead_park(&self) -> Option<i64> {
        let e = self.end();
        e.checked_mul(3).and(e.checked_mul(2)).filter(|&p| p > 0)
    }
    /// STRIAALIGNLEADCROSS: `op` on the leaders; on its `Overlap` retried once with every rider parked by
    /// [`Timeline::align_lead_park`]; returns the op's value and landings and the park distance (0: no retry).
    fn align_lead(&self, leaders: &[(usize, usize)], riders: &[((usize, usize), Option<(usize, usize)>)], op: &impl Fn(&Timeline, &[(usize, usize)]) -> Result<(Timeline, Vec<(usize, i64)>), EditError>) -> Result<(Timeline, Vec<(usize, i64)>, i64), EditError> {
        match op(self, leaders) {
            Ok((tl, landed)) => return Ok((tl, landed, 0)),
            Err(EditError::Overlap) => {}
            Err(e) => return Err(e),
        }
        let parked: Vec<(usize, usize)> = riders.iter().map(|r| r.0).collect();
        let between = |&(t, i): &(usize, usize)| leaders.iter().any(|l| l.0 == t && l.1 < i) && leaders.iter().any(|l| l.0 == t && l.1 > i);
        if parked.is_empty() || parked.iter().any(|r| between(r)) { // STRIAALIGNLEADAHEAD (SR9886): a rider ahead of the primary no longer blocks the retry (lib.rs tail)
            return Err(EditError::Overlap);
        }
        let Some(p) = self.align_lead_park() else { return Err(EditError::Overlap) };
        let Ok(tl) = self.move_riding(&parked, p) else { return Err(EditError::Overlap) };
        let mut found: Vec<(usize, usize)> = Vec::with_capacity(leaders.len());
        for &(t, i) in leaders {
            let at = self.tracks.get(t).and_then(|tr| tr.clips.get(i)).ok_or(EditError::Overlap)?.at;
            found.push((t, tl.clip_at(t, at).ok_or(EditError::Overlap)?));
        }
        let (tl, landed) = op(&tl, &found).map_err(|_| EditError::Overlap)?;
        Ok((tl, landed, p))
    }
    /// STRIAALIGNLEADCROSS: after a retry parked by `pre`, every rider of `moves` that does not move goes back by `pre`
    /// in one `move_riding`, every mover's tuple is rewritten to its park; `pre` 0: nothing.
    fn align_unpark(&mut self, moves: &mut [(usize, i64, i64)], pre: i64) -> Result<(), EditError> {
        if pre == 0 {
            return Ok(());
        }
        let mut back: Vec<(usize, usize)> = Vec::new();
        for m in moves.iter_mut() {
            if m.2 == 0 {
                back.push((m.0, self.clip_at(m.0, m.1 + pre).ok_or(EditError::NoClip)?));
            } else {
                m.1 += pre;
                m.2 -= pre;
            }
        }
        if !back.is_empty() {
            *self = self.move_riding(&back, -pre)?;
        }
        Ok(())
    }
}
// ---- STRIAALIGNLEADAHEAD (LEDGER SR9886): a rider ahead of the primary, the retry taken (named tail block) ----
// NLE-ALIGN-LINKED-LEADCROSS-AHEAD. SR9872's retry was refused when a rider sat ahead of the primary on its track, since a
// park renumbers that track. Of the four ops only `butt` reads a captured index on a track that can hold a parked rider
// (`align_here` / `align_end_here` read none; `align_to`'s primary track holds no rider under `stay`); `butt`'s closure
// (editor.rs `EditorState::butt`) now finds `sel` by position on the value it is handed, so that guard is gone and
// align-here / align-end-here retry. No code in this block. A word the guard refused `Overlap` may now land (a legal end
// state) or name the walk's fault (e.g. `Negative`). The argument that a retried landing never meets a parked rider:
// a retry helps only when the op's first `Overlap` met a rider R (`R.end <= end`); `align_to` and `butt` land below the
// end; align-here lands every leader at `ph < R.end`, align-end-here ends every leader at `ph < R.end + len`, each length
// at most the end, so every landing ends below twice the end, where a parked rider starts. Owed
// NLE-ALIGN-LINKED-LEADCROSS-BETWEEN: a rider between two leaders cannot be landed without reordering `butt`'s track.
// ---- STRIACLIPSWAPAUDIOPAIR (LEDGER SR9873): a swap keeps the implied fades of the audio tracks it does not move (named tail block) ----
// NLE-CLIP-SWAP-AUDIOPAIR. A run op (the swap words and reverse-order, STRIACLIPREVERSEAUDIOPAIR SR9885) never changes an
// implied audio fade (`audio_crossfade`, `crossfade_at`, `fade_to_silence`) on an audio track whose clips it does not move:
// SR922's `same_implied_fades` is the one walk, refused by name `EditError::SwapFade`. An audio track the op moved is
// judged by the op's own pin (`swap_pinned`, `Swap`) and its carry, so its clips are cleared in both values before the
// walk (derivation reads only video tracks and the asked audio track's own clips). The editor's swap and reverse-order word roads ask it
// once before `commit`; the model op `swap_runs` does not (the sync form composes it video first, so a direct caller
// still parts the fade, SR9265 test (d)). The follow is `swap-next sync` / `swap-prev sync` / `reverse-order sync` (STRIACLIPREVERSESYNC SR9898).
impl Timeline {
    /// STRIACLIPSWAPAUDIOPAIR: `Ok` when every audio track whose clips `after` leaves as they are keeps every implied
    /// fade it has in `self`; `EditError::SwapFade` when one is lost, changed or gained (see the block).
    pub fn swap_keeps_fades(&self, after: &Timeline) -> Result<(), EditError> {
        let (mut a, mut b) = (self.clone(), after.clone());
        for k in 0..a.tracks.len().min(b.tracks.len()) {
            if a.tracks[k].kind == Kind::Audio && a.tracks[k].clips != b.tracks[k].clips {
                a.tracks[k].clips.clear();
                b.tracks[k].clips.clear();
            }
        }
        a.same_implied_fades(&b, 0, 0).map_err(|_| EditError::SwapFade)
    }
}
// ---- STRIACLIPREVERSESYNC (LEDGER SR9898): the sync compose both run ops share, and the sync reverse (named tail block) ----
// NLE-CLIP-REVERSE-SYNC. `sync_compose` is the swap sync form's compose MOVED out of `swap_runs_sync` (SR9279) to take the
// participant's run op: every track whose clips mirror `lo..hi` of `track` (`swap_mirrors`, a run test) plus the track,
// VIDEO first, on ONE working value, each through `run_carried` (SR9297's probe: an audio participant's op runs with the
// participating video's riding transitions hidden, `sync_rides` SR10163); the selected track's refusal as its bare op names it, a
// mirror's as `EditError::Swap`. `reverse_run_sync` is `reverse_run` composed that way: the mirroring audio run reverses
// with its picture, its derived crossfades pair again on the mirrored cuts, and `reverse_pinned`'s inner DERIVED pin does
// not fire inside the probe (the same mechanism that lifts the swap's). A track that does not mirror is left alone; the
// editor's word then asks `swap_keeps_fades` (`SwapFade`) as the bare form does.
impl Timeline {
    /// STRIACLIPREVERSESYNC: `op(probe, k, klo)` on `track` and on every track that mirrors run `lo..hi`, video first.
    fn sync_compose(&self, track: usize, lo: usize, hi: usize, op: impl Fn(&Timeline, usize, usize) -> Result<Timeline, EditError>) -> Result<Timeline, EditError> {
        self.sync_compose_by(self.swap_mirrors(track, lo, hi), track, lo, hi, op) // STRIACLIPSWAPLINKS (SR10076, re-cut of SR9833): the partners are the mirrors; the loop moved to `sync_compose_by`
    }

    /// STRIACLIPSWAPLINKS (SR10076): [`Timeline::sync_compose`]'s loop over the given partner tracks `(k, klo)` plus `track`, video first;
    /// `partners` is the mirrors, or the link partners of [`Timeline::swap_runs_linked`].
    fn sync_compose_by(&self, partners: Vec<(usize, usize)>, track: usize, lo: usize, hi: usize, op: impl Fn(&Timeline, usize, usize) -> Result<Timeline, EditError>) -> Result<Timeline, EditError> {
        let mut order = partners.clone();
        order.push((track, lo));
        order.sort_by_key(|&(k, _)| (self.tracks[k].kind == Kind::Audio, k));
        let mut tl = self.clone();
        for (k, klo) in order {
            let r = tl.run_carried(self, &partners, track, lo, hi, k, |p| op(p, k, klo)); // STRIASWAPSYNCKEYS (SR9297): an audio participant judged without the transitions riding in this op
            tl = if k == track { r? } else { r.map_err(|_| EditError::Swap)? };
        }
        Ok(tl)
    }

    /// STRIACLIPREVERSESYNC: [`Timeline::reverse_run`] on `track` and on every track that mirrors run `lo..hi`, video first
    /// (see the block); bad indices are the bare op's refusal.
    pub fn reverse_run_sync(&self, track: usize, lo: usize, hi: usize) -> Result<Timeline, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        if hi < lo + 2 || hi > t.clips.len() {
            return self.reverse_run(track, lo, hi);
        }
        self.sync_compose(track, lo, hi, |p, k, klo| p.reverse_run(k, klo, klo + (hi - lo)))
    }
}

// ---- STRIACLIPREVERSEEDGE (LEDGER SR9844): edge and black records through the run mirror (named tail block) ----
// NLE-CLIP-REVERSE-EDGE. `Timeline::reverse_run` mirrors clips `lo..hi` inside the span `s..e`; the edit points AT `s`
// and `e` do not move (the span is kept: the old last clip now starts at `s`, the old first clip now ends at `e`), so a
// record ON an edge (a transition, a from-black at `s`, a to-black at `e`, an explicit audio xfade) stays on its tick
// over the new clip. A record strictly inside mirrors by tick (`s + e - at`); an inner black one travels with its gap,
// which the mirror puts on the clip's other side, so a from-black turns to-black and a to-black from-black (kind, dur,
// ease, want ride; a wipe keeps its direction). `validate` stays the one gate (the new incoming's length, the new
// outgoing's handle, nothing starting inside a to-black), any refusal `EditError::Swap`. NOT built: the other reading,
// where an edge record travels with its clip (a from-black head becoming a to-black tail). Still refused by name
// (`reverse_pinned`): an audio DERIVED fade on an edge head (`reverse_derived`), a fade to silence, an inner derived
// crossfade (owed NLE-CLIP-REVERSE-AUDIOPAIR). Not followed, a silent loss (owed NLE-CLIP-REVERSE-AUDIOPAIR): on a V1
// run A,B with a from-black on A at `s` over an A1 clip of A's reel at `s`, the A1 fade from silence vanishes after
// `reverse-order` on V1 (the from-black now heads B, and `black_pair` pairs by the reel).

/// STRIACLIPREVERSEEDGE: where a record at tick `at` lands under the mirror of span `s..e`: strictly inside, `s + e - at`;
/// on an edge (or outside), `at`.
fn reverse_tick(s: i64, e: i64, at: i64) -> i64 {
    if s < at && at < e { s + e - at } else { at }
}

impl Transition {
    /// STRIACLIPREVERSEEDGE: this record under the mirror of span `s..e`: an edge one kept, an inner one mirrored by
    /// tick with `from_black` / `to_black` swapped (a plain one has neither, so only its tick moves).
    fn reversed_in(self, s: i64, e: i64) -> Transition {
        if s < self.at && self.at < e {
            Transition { at: s + e - self.at, from_black: self.to_black, to_black: self.from_black, ..self }
        } else {
            self
        }
    }
}

impl Timeline {
    /// STRIACLIPREVERSEEDGE: true when the head of clip `ci` of `track` carries a DERIVED fade (a crossfade paired to a
    /// video transition, a fade from silence under a from-black), not an explicit [`AudioXfade`] on its tick.
    fn reverse_derived(&self, track: usize, ci: usize) -> bool {
        self.crossfade_at(track, ci).is_some_and(|x| !self.audio_xfades.iter().any(|a| a.track == track && a.at == x.at))
    }
}
// ---- STRIACLIPSWAPLINKS (LEDGER SR9833, re-cut SR10076): the swap partners picked by clip links (named tail block) ----
// `swap_runs_linked` is `swap_runs_sync`'s compose (`swap_runs_sync_by` into `sync_compose_by`, SR9898's one loop: video
// first, one working value, each participant through `run_carried`, the audio probe of SR9297) with the partner list
// picked by `Clip::group` (SR863) instead of tick mirroring: a track holding a link mate of E = `lo..mid`
// or L = `mid..hi` swaps its mates of E (Ek) past its mates of L (Lk); a track holding none is left alone, a tick mirror
// with no link included. The rule is STRICT, so every mate keeps its tick offset to its partner and no mate is left
// behind; anything else refuses the whole op `EditError::Swap`: one group in both E and L, a member of their groups on
// `track` outside `lo..hi`, and on another track Ek or Lk not consecutive, one of them empty while the other is not, Lk
// not starting right after Ek, a clip count other than E's / L's, or a move other than the selected track's (`de` / `dl`
// of `swap_runs`). With no linked clip in `lo..hi` it is the bare `swap_runs`. The list `swap_links` returns is also the
// probe's participant list (`run_carried`'s `partners`), so no second partner walk is needed.
impl Timeline {
    /// STRIACLIPSWAPLINKS: [`Timeline::swap_runs`] on `track` and on every track holding a link mate of the runs, video
    /// first, as ONE op (see the block).
    pub fn swap_runs_linked(&self, track: usize, lo: usize, mid: usize, hi: usize) -> Result<Timeline, EditError> {
        self.swap_runs_sync_by(track, lo, mid, hi, true)
    }

    /// STRIACLIPSWAPLINKS: `(k, klo)` of every OTHER track whose link mates of `lo..mid` / `mid..hi` of `track` swap with
    /// them, `klo` the first mate of E there; refused `EditError::Swap` by the block's strict rule.
    fn swap_links(&self, track: usize, lo: usize, mid: usize, hi: usize) -> Result<Vec<(usize, usize)>, EditError> {
        let t = self.tracks.get(track).ok_or(EditError::NoTrack)?;
        if !(lo < mid && mid < hi) || hi > t.clips.len() {
            return Err(EditError::Swap);
        }
        let groups = |r: &[Clip]| -> Vec<u32> {
            let mut g: Vec<u32> = r.iter().map(|c| c.group).filter(|&g| g != 0).collect();
            g.sort_unstable();
            g.dedup();
            g
        };
        let (ge, gl) = (groups(&t.clips[lo..mid]), groups(&t.clips[mid..hi]));
        if ge.iter().any(|g| gl.contains(g)) {
            return Err(EditError::Swap);
        }
        let member = |c: &Clip| c.group != 0 && (ge.contains(&c.group) || gl.contains(&c.group));
        if t.clips.iter().enumerate().any(|(i, c)| !(lo..hi).contains(&i) && member(c)) {
            return Err(EditError::Swap);
        }
        let de = t.clips[hi - 1].end() - t.clips[mid - 1].end();
        let dl = t.clips[lo].at - t.clips[mid].at;
        let run = |v: &[usize]| v.windows(2).all(|w| w[1] == w[0] + 1);
        let mut out = Vec::new();
        for (k, tr) in self.tracks.iter().enumerate().filter(|&(k, _)| k != track) {
            let ek: Vec<usize> = (0..tr.clips.len()).filter(|&i| ge.contains(&tr.clips[i].group)).collect();
            let lk: Vec<usize> = (0..tr.clips.len()).filter(|&i| gl.contains(&tr.clips[i].group)).collect();
            if ek.is_empty() && lk.is_empty() {
                continue;
            }
            let (Some(&klo), Some(&kmid)) = (ek.first(), lk.first()) else { return Err(EditError::Swap) };
            if !run(&ek[..]) || !run(&lk[..]) || ek.len() != mid - lo || lk.len() != hi - mid || kmid != klo + ek.len() {
                return Err(EditError::Swap);
            }
            let (c, khi) = (&tr.clips, kmid + lk.len());
            if c[khi - 1].end() - c[kmid - 1].end() != de || c[klo].at - c[kmid].at != dl {
                return Err(EditError::Swap);
            }
            out.push((k, klo));
        }
        Ok(out)
    }
}

// ---- STRIAPOINTNAVGAINENV (LEDGER SR9956): the ticks a clip shows its gain-envelope points at (named tail block) ----
// `point prev` / `point next` (`EditorState::point_nav` with `all`) also stop at the selected clip's gain-envelope points.
// Their timeline ticks go through [`Clip::shown_ticks`], SR9150's one map, on [`Clip::shown_at`] (SR10024) over the rated and
// reversed `key_at` (SR9972): the first tick that plays the point, where the schedule hears it (`gain_env.at(key_tick(t))`)
// and the envelope's painter and grab (view.rs, `key_at`, SR10009) place its dot. NLE-POINT-NAV-GAINENV-RATE BUILT by SR10024,
// pinned by SR10095 (tests/ops.rs tail). The nav clamp at a skipped last tick is SR10024's owed NLE-POINT-SHOWN-FOLD.
impl Clip {
    /// STRIAPOINTNAVGAINENV: the timeline ticks of the gain-envelope points this clip shows, ascending.
    pub fn gain_env_point_ticks(&self) -> impl Iterator<Item = i64> + '_ {
        self.shown_ticks(self.gain_env.points().iter().map(|p| p.0))
    }
}
// ---- STRIAPOINTNAVOPACITY (LEDGER SR9949): the ticks a clip shows its opacity points at (named tail block) ----
// `point prev` / `point next` (`EditorState::point_nav` with `all`) also stop at the selected clip's opacity points. Their
// timeline ticks go through [`Clip::key_at`], SR9175's one road every opacity-point reader takes (so the speed fold's body
// swap NLE-OPACITY-RATE-FOLD reaches this walk too), kept only where the clip `covers` the tick. `key_at` is rated and reversed since SR9972 (SR10096 fixed the 1x claim), so these
// ticks equal `shown_ticks` over the same points except where SR10024's `shown_at` differs (a last-step skip, a handle point): its fold line.
impl Clip {
    /// STRIAPOINTNAVOPACITY: the timeline ticks of the opacity points this clip shows, ascending.
    pub fn opacity_point_ticks(&self) -> impl Iterator<Item = i64> + '_ {
        self.opacity_keys.iter().map(move |(k, _)| self.key_at(k)).filter(move |&t| self.covers(t))
    }
}
// ---- STRIACLIPFINDMARKER (LEDGER SR9805): find-clip @<text>, the clips at the markers a text names (named tail block) ----
// NLE-CLIP-FIND-MARKER. [`Timeline::find_reel`]'s ONE walk asks [`Timeline::find_hit`] per clip: a text led by `@` finds
// the clips at every marker whose name holds the rest (ASCII case-insensitive, [`Timeline::find_markers`]); any other
// text is the parent's reel test, byte for byte. So `find_reel` answers both ways, and a reel holding a literal `@` can no
// longer be found by an `@`-led text (CMX reels are alphanumeric). A clip is AT a marker when it overlaps
// `[at, at + max(len, 1))`: a point marker's tick, a range marker's range. Fold note: the marker-find family on other
// branches (SR9557 ..) tests marker names by the same rule; one fn at the fold.
impl Timeline {
    /// STRIACLIPFINDMARKER: the indices of the markers whose name contains `text` (trimmed, ASCII case-insensitive), in
    /// time order; empty for an empty `text`.
    pub fn find_markers(&self, text: &str) -> Vec<usize> {
        let want = text.trim().to_ascii_lowercase();
        if want.is_empty() {
            return Vec::new();
        }
        (0..self.markers.len()).filter(|&k| self.markers[k].name.to_ascii_lowercase().contains(want.as_str())).collect()
    }
    /// STRIACLIPFINDMARKER: true when clip `c` answers the lowercased find text `want`: led by `@`, the clip overlaps a
    /// marker [`Timeline::find_markers`] finds for the rest; else its source's reel contains `want`.
    fn find_hit(&self, c: &Clip, want: &str) -> bool {
        match want.strip_prefix('@') {
            Some(m) => self.find_markers(m).into_iter().any(|k| {
                let mk = &self.markers[k];
                c.at < mk.at + mk.len.max(1) && mk.at < c.end()
            }),
            None => self.source(c.src).is_some_and(|s| s.reel.to_ascii_lowercase().contains(want)),
        }
    }
}

// ---- STRIASPLITERRORWORD (LEDGER SR9932): split-count words its own refusal (named tail block) ----
// Both split words share THE cut loop [`Timeline::split_pieces`], whose own refusal is `EditError::SplitEvery` (its text
// names split-every). [`Timeline::split_count`] maps that refusal to `EditError::SplitCount` on its one return line, so a
// refused `split-count` words split-count; `split_every` and its text are unchanged; `Handle` / `NoClip` pass through.

impl EditError {
    /// STRIASPLITERRORWORD: the cut loop's `SplitEvery` as split-count's `SplitCount`; any other error as is.
    fn for_split_count(self) -> EditError {
        match self {
            EditError::SplitEvery => EditError::SplitCount,
            e => e,
        }
    }
}
// ---- STRIATRACKDUPSTATE2 (LEDGER SR10079, re-cut of SR9896): the copied track unlinked (named tail block) ----
// NLE-TRACK-DUP-STATE. `dup_track`'s clone carries the whole `Track` (mute, solo, gain, lock), and its clips their
// `Clip::group`: left so, each copy would JOIN the original's link group (`mates` walks every track). `unlink_track` clears
// every clip of one track to group 0 through THE group setter, [`Timeline::set_group`]; a track with no clips is returned
// as it is (`set_group` refuses empty picks). No stored track name exists on this cut (the label is positional).
impl Timeline {
    /// STRIATRACKDUPSTATE: every clip of `track` unlinked (group 0); `EditError::NoTrack` past the end.
    pub fn unlink_track(&self, track: usize) -> Result<Timeline, EditError> {
        let n = self.tracks.get(track).ok_or(EditError::NoTrack)?.clips.len();
        if n == 0 {
            return Ok(self.clone());
        }
        let picks: Vec<(usize, usize)> = (0..n).map(|i| (track, i)).collect();
        self.set_group(&picks, 0)
    }
}
// ---- STRIACLIPSWAPEDGEGAP (LEDGER SR10104): a black fade of the gap between the runs moves with its gap (named tail block) ----
// NLE-CLIP-SWAP-EDGE-GAP. `swap_runs` keeps the gap between runs `lo..mid` (E) and `mid..hi` (L) between them, length
// kept; after the swap it sits between clips `lo + (hi - mid) - 1` and `lo + (hi - mid)`. A to-black at the gap's start or
// a from-black at its end (SR9028's one predicate `gap_black`) stays with its gap, as SR9028's keep close and SR9844's
// reverse keep it: the to-black lands on the new gap's start (the tail of L, now the earlier run), the from-black on its
// end (the head of E); kind, length, ease and ask kept, so the fade now sits on a different clip. SR9983's carry
// (`swap_outer_carried` / `swap_retarget_outer`) takes it; the model's handle check is the one gate, a refusal `Swap`.
impl Timeline {
    /// STRIACLIPSWAPEDGEGAP: the gap `start..end` between clips `mid - 1` and `mid` of `track`; `None` when they butt.
    fn swap_gap(&self, track: usize, mid: usize) -> Option<(i64, i64)> {
        let t = self.tracks.get(track)?;
        let (o, i) = (t.clips.get(mid.checked_sub(1)?)?, t.clips.get(mid)?);
        (o.end() < i.at).then_some((o.end(), i.at))
    }

    /// STRIACLIPSWAPEDGEGAP: the tick carried record `x` of `self` lands on in the swapped `tl`: a black fade of the gap
    /// between the runs on the new gap's matching edge; any other (an outer edge one) on its own tick.
    fn swap_black_tick(&self, tl: &Timeline, track: usize, lo: usize, mid: usize, hi: usize, x: &Transition) -> i64 {
        match (self.swap_gap(track, mid), tl.swap_gap(track, lo + (hi - mid))) {
            (Some((s, g)), Some((s2, g2))) if gap_black(x, s, g) => {
                if x.to_black { s2 } else { g2 }
            }
            _ => x.at,
        }
    }
}

// ---- STRIAWITNESSJSONESCFACE (LEDGER SR10088): the one JSON string escape (named tail block) ----
// NLE-WITNESS-JSONESC-FACE. SR9234's `json_str` lived in the stria-view binary, which `Timeline::info_json` (`nle stats`
// and the witness's `"stats"`) and `nle marks` cannot call: info_json escaped only `\` and `"` (a reel holding U+0001 went
// out raw) and `nle marks` swapped `"` for `'` with `\` and LF raw. The rule moved down here; stria-view's fn delegates.

/// A string's body for a JSON string literal: `\` as `\\`, `"` as `\"`, newline / return / tab as `\n` `\r` `\t`, any
/// other control character as `\u00XX`, everything else as is. THE one escape: stria-view's witness, `Timeline::info_json`
/// and `nle marks` all call it.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&alloc::format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod striawitnessjsonescface_tests {
    use super::*;

    /// `\`, `"`, LF, tab and U+0001 escaped (hand-worked: `a\\b\"c\n\t\u0001`); `'` and plain text as they are.
    #[test]
    fn striawitnessjsonescface_json_str() {
        assert_eq!(json_str("a\\b\"c\n\t\u{1}"), "a\\\\b\\\"c\\n\\t\\u0001");
        assert_eq!(json_str("it's A1"), "it's A1");
        assert_eq!(json_str("x\ry"), "x\\ry");
    }

    /// A reel holding U+0001 (accepted by `edl::reel_ok`: not whitespace) is `A\u0001` in both of info_json's lists and
    /// no byte below 0x20 is left in the object (hand-worked).
    #[test]
    fn striawitnessjsonescface_info_json_control() {
        let mut tl = Timeline::new(25);
        tl.add_source("A\u{1}", 10);
        let j = tl.info_json(25);
        assert!(j.contains(r#""reels":[{"reel":"A\u0001","clips":0}]"#), "{j}");
        assert!(j.contains(r#""unused":["A\u0001"]"#), "{j}");
        assert!(!j.bytes().any(|b| b < 0x20), "{j}");
    }
}
// ---- STRIATRACKCLEARLINK (LEDGER SR10138): a removed clip's partner left alone unlinked (named tail block) ----
// NLE-TRACK-CLEAR-LINK. `clear_track_span` (and so every track-clear and track-cut word) removes clips from one track; a
// link group (SR863 `Clip::group`) one of them held may then have ONE member left, on another track or outside the span:
// a group nobody else holds (its chain mark, ", linked" and `* UNA GROUP` line stayed, and `link_av` skipped it).
// `unlink_lone` gives that lone member group 0 through THE group setter [`Timeline::set_group`], in the same value, so the
// same commit and one undo step. Two or more survivors stay linked to each other (seat's reading of the rows). A lone
// member on a locked track keeps its group (the lock guard compares `group`; multi-track ops skip a locked track, SR9820,
// SR9827): owed NLE-TRACK-CLEAR-LINK-LOCKED. Groups no removed clip held are not touched.
// STRIALINKLONEMATE (SR10179): the editor's `delete` and `lift` words call it too, with the groups their set held.
impl Timeline {
    /// STRIATRACKCLEARLINK: each clip that is now the ONLY member of a nonzero group in `groups`, on an unlocked track,
    /// unlinked (group 0); the timeline as it is when there is none.
    fn unlink_lone(&self, groups: &[u32]) -> Result<Timeline, EditError> {
        let mut lone: Vec<(usize, usize)> = Vec::new();
        for &g in groups.iter().filter(|&&g| g != 0) {
            let held: Vec<(usize, usize)> = self.tracks.iter().enumerate().flat_map(|(k, tr)| tr.clips.iter().enumerate().filter(move |(_, c)| c.group == g).map(move |(i, _)| (k, i))).collect();
            if held.len() == 1 && !self.tracks[held[0].0].locked {
                lone.push(held[0]);
            }
        }
        if lone.is_empty() {
            return Ok(self.clone());
        }
        self.set_group(&lone, 0)
    }
}

// ---- STRIACLIPSYNCEDGESAMEREEL (LEDGER SR10163): a black record on the span rides in the sync probe (named tail block) ----
// NLE-CLIP-RUN-SYNC-EDGE-SAMEREEL. The sync words (`swap_runs_sync`, `reverse_run_sync`, `swap_runs_linked`) move the
// video first, and every record on the span rides with that op: a plain one inside it, a from-black on a span clip's head
// or a to-black on a span clip's tail (the outer edges SR9983 / SR9844, the swap's gap SR10104, the inner ones retargeted
// or flipped). SR9297's probe (`run_carried`) kept every black record, so an audio participant's fade from / to silence
// still paired by reel (`black_pair`) with the black over the video clip now there; when the span's two edge clips share a
// reel the audio run was pinned (`Swap`), while two reels let it carry. The probe now hides the riding black records too;
// `validate` on the restored value stays the gate, where the derived fade pairs again on the audio clip now at that edge.
// A to-black at the span start or a from-black at its end belongs to a clip outside the run: it does not ride, it stays.

/// STRIACLIPSYNCEDGESAMEREEL: true when video record `x` rides with a run op on span `s..e`, so SR9297's audio probe hides
/// it: a from-black on `s..e` (its incoming a span clip), a to-black on `s + 1..=e` (its outgoing a span clip), a plain
/// one strictly inside.
fn sync_rides(x: &Transition, s: i64, e: i64) -> bool {
    if x.from_black {
        return s <= x.at && x.at < e;
    }
    if x.to_black {
        return s < x.at && x.at <= e;
    }
    s < x.at && x.at < e
}
