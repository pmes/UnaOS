// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's editor render (NLE1 M3, LEDGER SR194; CODEX Amendment II: Stria owns A/V).
//!
//! CHARTER: Stria — the render half of the non-linear editor, over `timeline_core` (shared-core, BP-handlers-4).
//!
//! [`render`] turns a [`Timeline`] range into raw output — RGBA frames and interleaved `f32` PCM — handed to a
//! [`RenderSink`] in output order. It is an offline pull with no clock: it walks `timeline_core::schedule::schedule`
//! and drives the SAME dsp registry the realtime [`crate::media::Player`] plays through (`dsp::video::decoder_for`,
//! `dsp::audio_track::audio_decoder_for` + `Timing::of`); it holds no decoder, demuxer or sample conversion of its own.
//!
//! * A step with `seek` opens a fresh cursor on the source ([`Demuxer::share`], no byte copy), lands it on the keyframe
//!   ([`Demuxer::seek_track`]) and decodes forward, discarding frames before the step's source time unseen — the run-up,
//!   the shape vplay and the Player seek with. A continuing step decodes on.
//! * [`Sources`] is the schedule's [`SourceIndex`]: its keyframe answer is NLEPROBE's pure [`Demuxer::keyframe_before`]
//!   (the search `seek_track` shares; DEMUXWIRE, LEDGER SR213). A source opens by its own index when it has one
//!   ([`Demuxer::open_indexed`]) and a Matroska video track gets decode times from its codec's reorder depth
//!   ([`Demuxer::derive_dts`] through `dsp::video::reorder_depth`); [`Sources::open_report`] says how each reel opened.
//! * Source time 0 is a stream's first presentation time (vplay's rule).
//! * A media file is its own timeline (EDITMAP, LEDGER SR223): [`Sources::from_media`] lays each stream's whole edit
//!   list on its track through `timeline_core`'s `Timeline::lay_edit_list` (each segment a clip, an empty edit a gap),
//!   so an edit-listed MP4 renders as its author cut it; [`OpenReport`] says `applied=<n>` (else `first-only`).
//! * Transitions (NLE3, LEDGER SR202): a step carrying `vmix` decodes a second run (the outgoing source, which takes
//!   over the live run it continues) through the same open-or-continue path ([`vid_frame`]) and mixes the two: a
//!   dissolve is pixel_core's `blend_nonpremult` of the incoming at alpha `round(255 t)` over the outgoing, a wipe a
//!   column (`W001`) or row (`W002`) split at `round(w t)` / `round(h t)` with the incoming before the edge. NLE3c
//!   (SR209): `W041` a diagonal from the top-left (`x + y < t (w + h)`), `W101` a centred box growing with `t`, `W201`
//!   a clock hand from twelve sweeping `2 pi t` (exact fractions, the clock by the pixel centre's angle); a transition
//!   from black mixes the incoming over opaque black (the gap's black) the same way.
//! * Video is cut-only and one size: a frame whose size differs from the project's (the first scheduled video source's
//!   track) is refused (scaling is owed). A gap is black (opaque) or silence.
//! * Audio is a MIX (NLE4, LEDGER SR203): each audio step renders its `timeline_core::schedule::audio_runs` run: every
//!   layer decoded on its own track's decoder, resampled to the project rate when its rate differs
//!   (`audio_core::resample::Sinc`, NLE4B's windowed sinc; the project rate is [`Sources::set_audio_rate`]'s, else
//!   the first scheduled audio source's), scaled by its gain and its linear fade envelope, summed in integers and
//!   clamped to 16 bits once. Only a CHANNEL-count mismatch is refused. One layer at 0 dB with no fade passes through
//!   bit for bit. NLE3b (SR209): a
//!   crossfade's UNDER layer (the outgoing's handle, before the incoming layer of the same track) decodes on its own
//!   slot (`tracks + track`), so the track's own decoder carries the incoming on; the sum is the same `mix_into`.
//!
//! [`synth_source`] writes the codec-free test medium the KATs and `tools/nle --make-src` use: demux_core's `utp1`
//! test-pattern video (frame ordinals from `base`) plus 16-bit PCM whose every sample names its source and index.

use std::collections::VecDeque;
use std::sync::Arc;

use gneiss_pal::dsp::audio::meter::Meter;
use gneiss_pal::dsp::audio::{self as ac, AudioDecoder}; // FILEFACTS (SR1416): the bare door's decoder, the Player's
use gneiss_pal::dsp::audio::resample;
use gneiss_pal::dsp::audio_track::{AudioTrackDecoder, Timing};
use gneiss_pal::dsp::demux::{DecodeTime, Demuxer, TrackKind, build};
use gneiss_pal::dsp::video::{Frame, VideoDecoder, decoder_for, reorder_depth, colour_of};
use timeline_core::schedule::{ScheduleError, schedule};
use timeline_core::{Kind, SizePolicy, SourceId, SourceIndex, Timebase, Timeline};
use crate::decode_swap::{DecodeSwap, Swap};
use gneiss_pal::dsp::demux::Track;

/// Where rendered output goes, in output order.
pub trait RenderSink {
    /// One output frame at output tick `out_t`: `width * height * 4` RGBA bytes.
    fn frame(&mut self, out_t: i64, width: u32, height: u32, rgba: &[u8]);
    /// Before each [`RenderSink::frame`]: whether it stands for a lost picture of a film (SR10969).
    fn stands_in(&mut self, _lost: bool) {}
    /// The PCM of output ticks `out_t..` (one audio step): interleaved `f32`.
    fn pcm(&mut self, out_t: i64, rate: u32, channels: u16, interleaved: &[f32]);
    /// NLE4C (SR301): true when the sink also wants each audio track's own sum ([`RenderSink::track_pcm`]).
    fn taps_tracks(&self) -> bool {
        false
    }
    /// NLE5DEXPORTSTOP (SR705): true when the sink wants no more output: [`render`] reads it once per step, before the
    /// step's decode, and ends there ([`RenderReport::stopped`]). A cancelled export ends its decode, not only its encode.
    fn stop(&self) -> bool {
        false
    }
    /// STRIALOUDNESSMORE (SR961): false when the sink does not want the video frame at output tick `out_t`: [`render`] asks it once per video step, after [`RenderSink::stop`], and then skips that step's decode (no `frame` call, nothing added to [`RenderReport::frames`]). STRIALOUDNESSNEXT (SR995): [`render`] also asks it for the FIRST video step when no reel sizes the frame, and refuses [`RenderError::NoSize`] only on a true (a sink declining every frame renders its audio under an empty video track).
    fn frame_wanted(&mut self, _out_t: i64) -> bool { true }
    /// NLE4C (SR301): audio track `track`'s share of the [`RenderSink::pcm`] just sent (its layers summed, clamped alone).
    fn track_pcm(&mut self, _out_t: i64, _track: usize, _rate: u32, _channels: u16, _interleaved: &[f32]) {}
    fn proxy(&self) -> bool { false } // STRIAPROXYMEDIA (SR882): true = a source's attached proxy decodes its video (the preview's sinks); an export's sink never (file tail)
}

/// What a render did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderReport {
    pub frames: u64,
    pub pcm_frames: u64,
    /// Decoder (re)starts at a keyframe, video and audio.
    pub seeks: u64,
    /// Video frames decoded and not shown (the run-up from a keyframe, or frames a faster source skips).
    pub runup_frames: u64,
    pub width: u32,
    pub height: u32,
    pub rate: u32,
    pub channels: u16,
    /// NLE5DEXPORTSTOP (SR705): the output tick of the step at which the sink's [`RenderSink::stop`] ended the render
    /// (that step not rendered); `None` when the range ran to its end.
    pub stopped: Option<i64>,
    /// NLESTANDINAUDIOEDITOR (SR713): the reels whose audio played media.rs's silent stand-in (`AudioSwap`: no decoder, or parked after a refused packet), each counted once.
    pub stand_in_audio: u32,
    /// SR10876: pictures shown that stand for lost ones ([`timeline_core::render::Report::lost_pictures`]).
    pub lost_pictures: u64,
    /// SR11083: pictures shown before their time because a clip starts inside an intra refresh ([`timeline_core::render::Report::lead_in_pictures`]).
    pub lead_in_pictures: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderError {
    Schedule(ScheduleError),
    /// The timeline cites a source no media was added for.
    NoSource(SourceId),
    /// The source has no stream of the kind its track needs.
    NoStream(SourceId, Kind),
    Demux(String),
    Decode(String),
    /// A frame's size differs from the project's (no longer raised by the render: SR9926 fits such a reel).
    Size { src: SourceId, width: u32, height: u32 },
    /// An audio stream's channel count differs from the project's (NLE4: a rate is resampled).
    Format { src: SourceId, rate: u32, channels: u16 },
    /// The media ran out before the clip did.
    Short(SourceId),
    /// Video steps exist but no scheduled source has a video stream to size the frame.
    NoSize,
    /// EDITMAP (SR223): a media file's edit list could not be laid as a timeline (a rate edit, or a segment past the media).
    Edit(timeline_core::EditError),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Schedule(e) => write!(f, "schedule: {e}"),
            RenderError::NoSource(s) => write!(f, "no media for source {}", s.0),
            RenderError::NoStream(s, k) => write!(f, "source {} has no {k:?} stream", s.0),
            RenderError::Demux(e) => write!(f, "demux: {e}"),
            RenderError::Decode(e) => write!(f, "decode: {e}"),
            RenderError::Size { src, width, height } => write!(f, "source {} frame {width}x{height} is not the project size", src.0),
            RenderError::Format { src, rate, channels } => write!(f, "source {} audio {rate} Hz x{channels}: no downmix for {channels} channels (1 to 8 play in any project)", src.0), // STRIA-CHANNEL-MAP (SR1394); RENDER-CHANNEL-MAP-ALL (SR1463): 3-8 now map
            RenderError::Short(s) => write!(f, "source {} ran out before its clip", s.0),
            RenderError::NoSize => f.write_str("no video source to size the frame"),
            RenderError::Edit(e) => write!(f, "edit list: {e}"),
        }
    }
}
impl std::error::Error for RenderError {}

/// One source's media: the demuxer (its bytes shared by every cursor) and each stream's origin.
struct Media {
    demux: Demuxer,
    video: Option<usize>,
    audio: Option<usize>,
    v0: i64,
    a0: i64,
    /// SWAPBACKSPANCACHE (SR370): the reel's in-band parameter sets, walked once at the first run open and shared by every run.
    sets: std::sync::OnceLock<Arc<crate::decode_swap::SetIndex>>,
    /// SWAPBACK-NLECACHE (SR388): the decoder and swap state the reel's last closed run left ([`Vid`]'s drop), taken by the next run open.
    park: ReelPark,
    /// FILEFACTS (LEDGER SR1416): a bare audio file (`audio_core::bare_format`): its audio runs come from audio_core's own
    /// decoder (the Player's), `demux` is an empty one-track table stating its rate and channels.
    bare: Option<Arc<Bare>>,
    /// PLAYERFACE (SR1457): a live (MSE) source's slot: its runs continue in each refreshed demuxer ([`LiveSlot`]).
    live: Option<Arc<LiveSlot>>,
    /// TABLE-CALLERS (LEDGER SR1508): a read fault (or a table's lie) met where the answer cannot carry it
    /// ([`SourceIndex::picture_times`] answers `Option`): kept, by its words, and every later run of the reel is refused by
    /// them ([`Vid::open`]), so the fault is never read as "this reel states no pictures".
    table_fault: std::sync::OnceLock<String>,
    /// NOCUES-PLAYER (LEDGER SR1535): a cue-less reel's walker (`walk::walker`: a share of `demux`, locked for one call).
    walk: Option<walk::Walker>,
    /// RENDER-SIZE-FROM-PICTURE (LEDGER SR1538): a track that states no size: its first decoded picture's (engine.rs).
    pic_size: std::sync::OnceLock<(u32, u32)>,
    lost: LostAt,
    /// SR11083: and those its runs could not show, because they began inside a refresh.
    lead_in: LostAt,
}

/// SR10963: the times of a reel's pictures its runs found lost, each once however often it is played: at most one a sample.
type LostAt = Arc<std::sync::Mutex<std::collections::BTreeSet<i64>>>;

impl Media {
    /// DEMUXWIRE (SR213): the editor's open — by the file's own index when it has one (an index open that declares no
    /// duration opens whole: the schedule bounds clips by it), then decode times from the codec's reorder depth; an
    /// indexed reel loads its first span so the origin (and the audio `Timing`) read real samples.
    fn open(bytes: Vec<u8>) -> Result<Media, RenderError> {
        Media::open_limited(bytes, BARE_MAX_SECS)
    }
    /// [`Media::open`] with the caller's limit on a bare audio file's length (seconds).
    fn open_limited(bytes: Vec<u8>, bare_max_secs: u64) -> Result<Media, RenderError> {
        if let Some(f) = bare_of(&bytes) { return Media::open_bare(bytes, f, bare_max_secs); } // FILEFACTS (SR1416): the third door
        Media::open_reel(Reel::Mem(bytes)) // DEMUX-READ-SPANS (SR1427): bytes in hand (tests, synth) through the same open
    }
    /// DEMUX-READ-SPANS (SR1427): a reel read through a source (its open file), never held whole. A bare audio file
    /// (FILEFACTS SR1416) is known from a bounded head read ([`BARE_HEAD`]: every predicate `bare_of` asks reads at most
    /// the first 64 B) and then decoded through the ONE `file_at::Reader` over the same source (BARE-DOOR-READER, SR1453).
    fn open_at(src: Arc<dyn gneiss_pal::dsp::demux::ReadAt>, bare_max_secs: u64) -> Result<Media, RenderError> {
        let err = |e: gneiss_pal::dsp::demux::ReadFault| RenderError::Demux(gneiss_pal::dsp::demux::Error::Read(e).to_string());
        let mut head = vec![0u8; src.len().min(BARE_HEAD) as usize];
        crate::file_at::read_exact(&*src, 0, &mut head).map_err(err)?;
        if let Some(f) = bare_of(&head) {
            // BARE-DOOR-READER (PLAYERFACE SR1453): the bare door reads through the ONE Reader over this source, never whole
            let len = src.len();
            return Media::open_bare_src(crate::media_open::BareSrc::new(src), len, f, bare_max_secs, None, None);
        }
        Media::open_reel(Reel::At(src))
    }
    fn open_reel(reel: Reel) -> Result<Media, RenderError> {
        let err = |e: gneiss_pal::dsp::demux::Error| RenderError::Demux(e.to_string());
        let o = gneiss_pal::dsp::demux::OpenOptions::default;
        let mut demux = match &reel {
            Reel::Mem(bytes) if gneiss_pal::dsp::demux::wav::is_wav(bytes) => Demuxer::open_wav(bytes.clone()), // STRIAIMPORTWAV (SR889): a RIFF/WAVE reel is demux_core's one-track PCM table (its own door: Demuxer::open stays WAV-blind for the Player)
            Reel::Mem(bytes) => Demuxer::open_indexed(bytes.clone()),
            Reel::At(src) if gneiss_pal::dsp::demux::wav::is_wav_at(&**src).map_err(err)? => Demuxer::open_wav_at(src.clone(), o()),
            Reel::At(src) => Demuxer::open_indexed_at(src.clone(), gneiss_pal::dsp::demux::OpenOptions { cueless_lazy: true, ..o() }), // NOCUES-EDITOR (SR1536): a cue-less reel adds by its head and walks on lay (walk.rs)
        }
        .map_err(err)?;
        if demux.indexed() && demux.duration_ns() == 0 {
            drop(demux);
            demux = match reel {
                Reel::Mem(bytes) => Demuxer::open(bytes),
                Reel::At(src) => Demuxer::open_at(src, o()), // the index declares no duration: the whole walk, over the same source
            }
            .map_err(err)?;
        }
        demux.derive_dts(reorder_depth); demux.try_fill_colour(colour_of).map_err(err)?;
        Media::from_demux(demux)
    }
    /// PLAYERFACE (LEDGER SR1453): a Media over a demuxer already opened (its decode times derived and its colour filled by
    /// the open): the tracks found, an indexed reel's first span loaded, the origins read. No parse, no read beyond an
    /// indexed reel's first span: the Player's one open handed over ([`Sources::add_opened`]) and `open_reel`'s own tail.
    fn from_demux(mut demux: Demuxer) -> Result<Media, RenderError> {
        let err = |e: gneiss_pal::dsp::demux::Error| RenderError::Demux(e.to_string());
        let find = |k: TrackKind| demux.tracks().iter().position(|t| t.kind == k);
        let (video, audio) = (find(TrackKind::Video), find(TrackKind::Audio));
        if demux.indexed() {
            if let Some(i) = video.or(audio) {
                demux.load_at(i, i64::MIN).map_err(err)?;
            }
        }
        let origin = |i: Option<usize>| i.and_then(|i| first_ns(&demux, i)).unwrap_or(0); // TABLE-CALLERS (SR1508): demux_core's first_pts, an index open its window
        let (v0, a0) = (origin(video), origin(audio));
        let walk = walk::walker(&demux); // NOCUES-PLAYER (SR1535): a cue-less reel walks through a share of its demuxer
        Ok(Media { demux, video, audio, v0, a0, sets: Default::default(), park: Default::default(), bare: None, live: None, table_fault: Default::default(), walk, pic_size: Default::default(), lost: Default::default(), lead_in: Default::default() })
    }
    fn stream(&self, kind: Kind) -> Option<(usize, i64)> {
        match kind {
            Kind::Video => self.video.map(|i| (i, self.v0)),
            Kind::Audio => self.audio.map(|i| (i, self.a0)),
        }
    }
}

/// The media behind a timeline's sources; the schedule's [`SourceIndex`].
pub struct Sources {
    tb: Timebase,
    media: Vec<(SourceId, Media)>,
    /// NLE4: the project's audio rate (0 = the first scheduled audio source's).
    audio_rate: u32,
    /// EDITMAP (SR223): the sources laid from their own edit list ([`Sources::from_media`]) and how many clips it gave.
    applied: Vec<(SourceId, usize)>,
    /// SWAPBACK (SR329): the sources a render drew stand-in frames for (a mid-reel decoder refusal); locked only for one
    /// push ([`Sources::note_stand_in`]) or one read ([`Sources::open_report`]), never across a decode.
    stand_in: std::sync::Mutex<Vec<SourceId>>, titles: TitleCache, seqs: Vec<(SourceId, Seq)>, seq_doc: Vec<(SourceId, (u64, u64))>, seq_lost: Vec<String>, seq_base: Vec<(SourceId, String)>, // STRIASEQRELINKUNDO (SR9196): a reel's pattern before its first relink while the model named none (file tail); STRIASEQPATH (SR9144): the document's sequence patterns that failed to open (file tail); STRIASEQRATEEDL (SR9053): the document's sequence rates, read at `new` (file tail); STRIATITLECLIP (SR828): the title stills, keyed (text, w, h) (file tail); STRIAIMPORTIMAGESEQUENCE (SR888): the PNG sequence reels (file tail)
    proxy: std::sync::Mutex<Vec<(SourceId, Arc<Media>)>>, // STRIAPROXYMEDIA (SR882): each source's attached preview proxy, locked for one find or one push (file tail)
    peak_paths: Vec<(SourceId, std::path::PathBuf)>, // STRIAWAVEMULTI (SR9071): the media file of each source opened from a path with the peak cache on (file tail)
    bare_max_secs: u64, // FILEFACTS (SR1416): the longest bare audio file `add` opens (seconds; `BARE_MAX_SECS` unless the caller says)
    /// PLAYERFACE (SR1455): the Player's own open said the open-time audio stand-in line; its road's runs do not again.
    pub(crate) player_said: bool,
    peak_dir: Option<std::path::PathBuf>, // STRIAWAVECACHEPREF (SR9098): the per-user peak cache dir a read-only media dir falls back to (file tail)
    late: walk::LateChapters, // CHAPTERS-AFTER-WALK (SR1556): the reels whose chapters wait for their walk's end (nle/walk.rs tail)
}

impl Sources {
    pub fn new(tl: &Timeline) -> Sources {
        Sources { tb: tl.tb, media: Vec::new(), audio_rate: 0, applied: Vec::new(), stand_in: Default::default(), titles: Default::default(), seqs: Vec::new(), proxy: Default::default(), seq_doc: seq_doc_rates(tl), peak_paths: Vec::new(), bare_max_secs: BARE_MAX_SECS, peak_dir: None, seq_lost: Vec::new(), seq_base: Vec::new(), player_said: false, late: Default::default() } // STRIAIMPORTIMAGESEQUENCE (SR888): no sequence reel yet; STRIASEQRATEEDL (SR9053): the EDL's `* UNA SEQRATE` rates (file tail); STRIASEQPATH (SR9144): nothing lost yet; STRIASEQRELINKUNDO (SR9196): no relink yet
    }
    /// NLE4: render audio at `hz` (sources at other rates are resampled); 0 = the first scheduled audio source's rate.
    pub fn set_audio_rate(&mut self, hz: u32) {
        self.audio_rate = hz;
    }
    /// Open `bytes` (MP4 / Matroska / WebM / WAV) as source `id`.
    pub fn add(&mut self, id: SourceId, bytes: Vec<u8>) -> Result<(), RenderError> {
        self.add_media(id, Media::open_limited(bytes, self.bare_max_secs)?); // DEMUX-READ-SPANS (SR1427): the one body `add_file` shares; FILEFACTS (SR1416): the caller's bare limit
        Ok(())
    }
    fn add_media(&mut self, id: SourceId, m: Media) {
        self.note_open(id, &m); // NLE-STANDIN-OPEN (SR353): a reel no decoder fits opens as a stand-in reel
        self.media.retain(|(s, _)| *s != id); self.seqs.retain(|q| q.0 != id); // STRIAIMPORTIMAGESEQUENCE (SR888): a re-added id forgets its sequence
        self.media.push((id, m));
    }
    /// SR10963: how many of source `id`'s pictures were found lost so far.
    pub fn lost_pictures(&self, id: SourceId) -> u64 {
        self.get(id).ok().and_then(|m| Some(m.lost.lock().ok()?.len() as u64)).unwrap_or(0)
    }
    /// SR11083: how many of source `id`'s pictures a run could not show so far because it began inside an intra refresh; none of them is lost.
    pub fn lead_in_pictures(&self, id: SourceId) -> u64 {
        self.get(id).ok().and_then(|m| Some(m.lead_in.lock().ok()?.len() as u64)).unwrap_or(0)
    }
    fn get(&self, id: SourceId) -> Result<&Media, RenderError> {
        self.media.iter().find(|(s, _)| *s == id).map(|(_, m)| m).ok_or(RenderError::NoSource(id))
    }
    /// DEMUXWIRE (SR213): how source `id` opened — its video stream's (else its audio stream's) survey facts.
    pub fn open_report(&self, id: SourceId) -> Option<OpenReport> {
        if let Some(q) = self.seq(id) { return Some(q.report()); } let m = self.get(id).ok()?; // STRIASEQREPORT (SR943): a sequence reel reports `open=seq` (file tail)
        let i = m.video.or(m.audio)?;
        let s = m.demux.survey().streams.into_iter().nth(i)?;
        let applied = self.applied.iter().find(|a| a.0 == id).map(|a| a.1);
        let stand_in = self.stand_in.lock().map(|v| v.contains(&id)).unwrap_or(false);
        Some(OpenReport { indexed: s.indexed, decode_time: s.decode_time, edits: s.edits.len(), applied, colour: s.colour, stand_in, seq: false }) // STRIASEQREPORT (SR943): a demuxed reel
    }
}

/// DEMUXWIRE (SR213): one reel's open, as `nle schedule` prints it:
/// `open=<full|indexed> dts=<stored|derived:n|presentation> edits=<n> applied=<n|first-only>`. `edits` counts every `elst`
/// entry; EDITMAP (SR223): `applied` is the clips a reel opened by [`Sources::from_media`] laid from its whole edit list,
/// `first-only` a reel an EDL cuts (only the first media edit applies, as playback does). NLEPROBEHDRWIRE (SR305): then
/// ` colour=<token>` (demux_core's `Colour` Display) only when the video track states a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenReport {
    pub indexed: bool,
    pub decode_time: DecodeTime,
    pub edits: usize,
    /// EDITMAP (SR223): `Some(clips)` when the reel's whole edit list was laid; `None` = the first media edit only.
    pub applied: Option<usize>,
    /// NLEPROBEHDRWIRE (SR305): the reel's colour (container, else the bitstream's through `fill_colour(colour_of)`).
    pub colour: Option<gneiss_pal::dsp::demux::colour::Colour>,
    /// SWAPBACK (SR329): a render drew stand-in frames for this reel (its decoder refused a span mid-reel); NLE-STANDIN-OPEN (SR353): or no decoder fits it (set at open).
    pub stand_in: bool, pub seq: bool, // STRIASEQREPORT (SR943): a PNG sequence reel (SR888): Display writes `open=seq` alone
}

impl std::fmt::Display for OpenReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.seq { return write!(f, "open=seq"); } let open = if self.indexed { "indexed" } else { "full" }; // STRIASEQREPORT (SR943): no dts / edits / applied tokens for a file sequence
        write!(f, "open={open} dts=")?;
        match self.decode_time {
            DecodeTime::Stored => write!(f, "stored")?,
            DecodeTime::Derived(d) => write!(f, "derived:{d}")?,
            DecodeTime::Presentation => write!(f, "presentation")?,
        }
        write!(f, " edits={}", self.edits)?;
        match self.applied {
            Some(n) => write!(f, " applied={n}")?,
            None => write!(f, " applied=first-only")?,
        }
        if let Some(c) = self.colour {
            write!(f, " {c}")?;
        }
        if self.stand_in {
            write!(f, " decode=stand-in")?;
        }
        Ok(())
    }
}

impl SourceIndex for Sources {
    fn duration(&self, src: SourceId) -> Option<i64> {
        if let Some(q) = self.seq(src) { return Some(q.len()); } let m = self.get(src).ok()?; // STRIAIMPORTIMAGESEQUENCE (SR888): a sequence lasts one tick per file number (file tail)
        if let Some(b) = &m.bare { return Some(gneiss_pal::dsp::demux::key::whole_ticks(self.tb, b.ns())); } // FILEFACTS (SR1416): the decoder's own length
        // SOURCEINDEX-ONE (SR1401): the reel's longest stream in whole ticks, demux_core's one answer
        let tracks: Vec<usize> = [m.video, m.audio].into_iter().flatten().collect();
        let ns = gneiss_pal::dsp::demux::key::duration_ns(&m.demux, &tracks)?;
        if m.live.is_some() && self.tb == Timebase::NANOS {
            // PLAYERFACE (SR1457): a live source on the Player's ns timeline lasts exactly its buffered length: whole_ticks'
            // 1 us of slack would put its clip end past the data, and the next append's first picture inside the stretch
            // the walk has passed
            return Some(ns.min(i64::MAX as u64) as i64);
        }
        Some(gneiss_pal::dsp::demux::key::whole_ticks(self.tb, ns))
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        if self.seq(src).is_some() { return (kind == Kind::Video).then_some(t_ns); } let m = self.get(src).ok()?; // STRIAIMPORTIMAGESEQUENCE (SR888): every file of a sequence is its own key (file tail)
        if m.bare.is_some() { return (kind == Kind::Audio).then_some(t_ns.max(0)); } // FILEFACTS (SR1416): every sample is a start (the door pre-rolls itself, BareRun::open)
        let (i, origin) = m.stream(kind)?;
        // SOURCEINDEX-ONE (SR1401): demux_core's one keyframe-at-or-before (an indexed reel's span holding t read first)
        gneiss_pal::dsp::demux::key::keyframe_ns(&m.demux, i, origin + t_ns).map(|p| p - origin)
    }
    /// LONGPLAY (LEDGER SR1451): the video pictures presented in `from_ns..to_ns` (origin subtracted), read BY WINDOW: an
    /// indexed reel loads only the spans the window touches (SOURCEINDEX-ONE's pattern: a share, `load_at`, the window
    /// read, the caller's cursor untouched); a reel whose table is in memory filters it. A sequence or bare audio states
    /// none (the grid).
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        if self.seq(src).is_some() {
            return None;
        }
        let m = self.get(src).ok()?;
        if m.bare.is_some() {
            return None;
        }
        let (i, origin) = m.stream(Kind::Video)?;
        if let Some(t) = walk::picture_times(m, i, origin.saturating_add(from_ns), origin.saturating_add(to_ns)) { return t.map(|v| v.into_iter().map(|p| p - origin).collect()); } // NOCUES-PLAYER (SR1535): a cue-less reel answers from its walk, or "not yet"
        let times = match busy_again(|| picture_times_in(&m.demux, i, origin.saturating_add(from_ns), origin.saturating_add(to_ns))) {
            Ok(t) => t?,
            Err(e) => {
                // TABLE-CALLERS (SR1508): the trait answers Option (the kernel implements it too): the grid here, the fault
                // kept on the reel and every run of it refused by its words (Vid::open), never "no pictures"
                let words = e.to_string();
                log::warn!("[STRIA] :: reel={} picture times: {words}", src.0);
                let _ = m.table_fault.set(words);
                return None;
            }
        };
        Some(times.into_iter().map(|p| p - origin).collect())
    }
}

/// LONGPLAY (SR1451): track `track`'s pictures presented in `from..to` (ns, the stream's clock), sorted. Indexed: the span
/// holding `from`, then the span of each index point inside the window (the track's own points, else every point, as
/// `load_at` chooses), one at a time through a share; else the table in memory, filtered.
fn picture_times_in(d: &Demuxer, track: usize, from: i64, to: i64) -> Result<Option<Vec<i64>>, gneiss_pal::dsp::demux::Error> {
    let mut out = Vec::new();
    let Some(t) = d.tracks().get(track) else { return Ok(None) };
    let keep = |p: i64| p >= from && p < to;
    if d.indexed() {
        let own = d.index().iter().any(|p| p.track_index == track);
        let inside: Vec<i64> = d.index().iter().filter(|p| !own || p.track_index == track).map(|p| p.pts_ns).filter(|&p| p > from && p < to).collect();
        let mut c = d.share();
        for at in core::iter::once(from).chain(inside) {
            if c.load_at(track, at).is_err() {
                return Ok(None); // as before this arc: a span that does not load states no times (the grid)
            }
            out.extend(held_track(&c, track).map(|s| t.to_ns(s.pts)).filter(|&p| keep(p)));
        }
    } else {
        // TABLE-CALLERS (SR1508): the whole table through demux_core's fallible twin (a paged table read through its
        // pages; a read fault or a lie is the caller's to carry)
        for s in d.try_track_samples(track) {
            let p = t.to_ns(s?.pts);
            if keep(p) {
                out.push(p);
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    Ok(Some(out))
}

/// Nanoseconds to a sample index at `rate`, rounded.
fn samples(ns: i64, rate: u32) -> i64 {
    let n = ns as i128 * rate as i128;
    (if n >= 0 { (n + 500_000_000) / 1_000_000_000 } else { (n - 500_000_000) / 1_000_000_000 }) as i64
}

/// What stands where a run's very first pictures are lost (SR10876, and CODECSIZE SR10640): nothing, which is black, at `size`: the stream's own, for
/// a player follows a picture's size and an encoder keeps the first one (SR10961). `None`: no size is known, it is past hevc_core's `MAX_PICTURE`, or
/// the decoders' one room has no place for it and the RGBA it is shown as (SR10961); nothing stands then.
fn black(size: (u32, u32), full_range: bool, pts_ns: i64) -> Option<Frame> {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let n = w as u64 * h as u64;
    if n == 0 || n > 142_606_336 || !gneiss_pal::dsp::room::has(n * 11 / 2) {
        return None;
    }
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let of = |n: usize| vec![128u8; n];
    let y = vec![if full_range { 0u8 } else { 16 }; w * h];
    Some(Frame { width: size.0, height: size.1, pts_ns, pixels: gneiss_pal::dsp::video::Pixels::I420 { y, u: of(cw * ch), v: of(cw * ch), y_stride: w, uv_stride: cw } })
}

/// A video decode run from one keyframe.
pub(crate) struct Vid {
    origin: i64,
    track_id: u32,
    cursor: Demuxer,
    dec: Box<dyn VideoDecoder>,
    /// SWAPBACK (SR329): the track (the stand-in's size and clock), the run's swap state, and whether it drew the stand-in.
    track: Track,
    swap: DecodeSwap,
    stood_in: bool,
    /// SWAPBACK-NLECACHE (SR388): the reel's slot this run's decoder and swap go back to when it closes.
    park: ReelPark,
    pending: VecDeque<Result<Frame, i64>>,
    /// SR10967: the greatest time a packet had, and the last one handed out: a film may end in a sample with no picture.
    told_to: i64,
    shown_to: Option<i64>,
    /// CODECSIZE (SR10640): the last picture handed out: what an `Err(time)` in `pending` shows again.
    held: Option<Arc<Frame>>,
    /// SR10876: the lost pictures' times that are not in `pending` yet, each with the packets read since ([`Vid::stand`]); whether the last picture
    /// handed out stands for a lost one.
    lost: Vec<(i64, usize)>,
    lost_at: LostAt,
    lead_in_at: LostAt,
    /// SR11083: the run began inside a refresh.
    pub(crate) led_in: bool,
    pub(crate) last_lost: bool,
    /// PLAYERFACE (SR1454): per pending frame, whether the real decoder made it (not the stand-in); the last popped one's.
    pending_real: VecDeque<bool>,
    last_real: bool,
    /// PLAYERFACE (SR1454): the Player's runs: where a presented picture says which decoder made it (1 real, 2 stand-in).
    shown: Option<Arc<std::sync::atomic::AtomicU8>>,
    /// PLAYERFACE (SR1454, C6): the Player's runs answer a transient `Busy` read as the renderer's "not yet" (the cursor
    /// kept, asked again next refresh, as the old pump did); `busy` marks the refusal `pull` is returning.
    busy_waits: bool,
    busy: bool,
    src: SourceId,
    /// PLAYERFACE (SR1457): a live source's run: its slot and the generation its cursor reads ([`LiveRun`]).
    live: Option<LiveRun>,
    done: bool,
    /// SR10876: the film ends in an error, said when what the decoder held before it is handed out.
    fault: Option<String>,
    /// STRIARENDER (SR1361): the run decodes the source's attached proxy (its size seeded, no size line per paint).
    proxied: bool,
    /// RENDER-PLANES-HOST (SR1454): the run's pictures offer their 8-bit 4:2:0 planes (the Player's road only: the
    /// export's sink takes planes too, and its bytes stay the RGBA road's).
    planes: bool,
}

impl Vid {
    fn open(m: &Media, src: SourceId, key_ns: i64) -> Result<Vid, RenderError> {
        if let Some(words) = m.table_fault.get() {
            return Err(RenderError::Demux(words.clone())); // TABLE-CALLERS (SR1508): a fault the reel's index met, by its words
        }
        let (i, origin) = m.stream(Kind::Video).ok_or(RenderError::NoStream(src, Kind::Video))?;
        walk::refuse_unwalked(m, origin + key_ns)?; // NOCUES-PLAYER (SR1535): a run only where the walk has covered its key
        let track = &m.demux.tracks()[i];
        let held = m.park.lock().ok().and_then(|mut p| p.take()); // SWAPBACK-NLECACHE (SR388): the reel's held swap and decoder, reset as a Player seek resets
        let (mut swap, mut dec) = match held {
            Some((swap, mut dec)) => {
                dec.reset();
                (swap, dec)
            }
            None => (DecodeSwap::with_index(set_index(m, track)?), crate::decode_swap::open(track)), // NLE-STANDIN-OPEN (SR353): the Player's decoder-or-stand-in, never a refused render; SWAPBACKSPANCACHE (SR370): the reel's index walked once
        };
        let mut cursor = m.demux.share();
        cursor.seek_track(i, origin + key_ns);
        if let Some(hit) = swap.reseed(&mut dec, track, &cursor, origin + key_ns) { // SWAPBACKSEEK (SR353): the run's keyframe with every set in effect there
            log::info!("[STRIA] :: nle reseed reel={} cache={}", src.0, if hit { "hit" } else { "miss" });
        }
        Ok(Vid { origin, track_id: track.id, cursor, track: track.clone(), swap, stood_in: !dec.is_real(), park: m.park.clone(), dec, pending: VecDeque::new(), told_to: i64::MIN, shown_to: None, held: None, lost: Vec::new(), lost_at: m.lost.clone(), lead_in_at: m.lead_in.clone(), led_in: false, last_lost: false, pending_real: VecDeque::new(), last_real: true, shown: None, busy_waits: false, busy: false, src, live: m.live.clone().map(|s| LiveRun::new(s, i, origin + key_ns)), done: false, fault: None, proxied: false, planes: false })
    }
    /// SR10876: the lost pictures due before the picture at `until` (`None`: before any that can still come) take their place in `pending`, in order: a
    /// time that goes backwards would hide good pictures. No H.26x stream holds more than 16 back (A.4.2), so one 16 packets old is due.
    fn stand(&mut self, until: Option<i64>, real: bool) {
        self.lost.sort_unstable();
        while let Some(&(at, age)) = self.lost.first() {
            if !(age >= 16 || until.is_some_and(|t| at < t)) {
                break;
            }
            self.lost.remove(0);
            self.pending.push_back(Err(at));
            self.pending_real.push_back(real);
        }
    }

    /// No packet follows: what the decoder holds, and the lost pictures' times, in order.
    fn drain(&mut self) {
        self.done = true;
        let (real, tail) = (self.dec.is_real(), self.dec.flush());
        if let Some(e) = self.dec.take_lost() {
            log::warn!("[STRIA] :: video decode: a picture lost at the stream's end: {e}");
        }
        for f in tail {
            self.stand(Some(f.pts_ns), real);
            self.pending.push_back(Ok(f));
            self.pending_real.push_back(real);
        }
        self.stand(Some(i64::MAX), real);
    }

    /// The next picture and its time.
    fn pull(&mut self) -> Result<Option<(Arc<Frame>, i64)>, RenderError> {
        loop {
            if let Some(f) = self.pending.pop_front() {
                self.last_real = self.pending_real.pop_front().unwrap_or(true);
                self.last_lost = f.is_err();
                if let (Err(at), Ok(mut all)) = (&f, self.lost_at.lock()) {
                    all.insert(*at);
                }
                let (f, at) = match (f, &self.held) {
                    (Ok(f), _) => {
                        let at = f.pts_ns;
                        (Arc::new(f), at)
                    }
                    (Err(at), Some(last)) => (last.clone(), at),
                    (Err(at), None) => {
                        let size = self.dec.picture_size().unwrap_or((self.track.width, self.track.height));
                        let full = self.track.colour.as_ref().is_some_and(|c| c.full_range == Some(true));
                        let Some(f) = black(size, full, at) else { continue };
                        (Arc::new(f), at)
                    }
                };
                self.held = Some(f.clone());
                self.shown_to = self.shown_to.max(Some(at));
                return Ok(Some((f, at)));
            }
            if self.done {
                if let Some(e) = &self.fault {
                    return Err(RenderError::Decode(e.clone()));
                }
                // its last sample has no picture: the last one stands to the film's end, and for no lost one
                if let (Some(f), true) = (&self.held, self.shown_to.is_some_and(|t| t < self.told_to)) {
                    self.shown_to = Some(self.told_to);
                    self.last_lost = false;
                    return Ok(Some((f.clone(), self.told_to)));
                }
                return Ok(None);
            }
            let next = match self.cursor.try_next_packet() {
                Err(gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(why))) if self.busy_waits => {
                    self.busy = true; // PLAYERFACE (SR1454, C6): transient: "not yet" ([`Vid`]'s VideoRun pull)
                    return Err(RenderError::Demux(format!("read busy: {why}")));
                }
                r => r,
            };
            match next.map_err(|e| RenderError::Demux(e.to_string()))? { // DEMUX-READ-SPANS (SR1427): a read fault named, the cursor kept
                Some(p) if p.track == self.track_id => {
                    if let Some(l) = self.live.as_mut() {
                        l.last_dts = Some(p.dts); // SR1457: where a refreshed demuxer continues this run
                    }
                    self.told_to = self.told_to.max(self.track.to_ns(p.pts));
                    let d = match self.swap.decode(&mut self.dec, &self.track, &p) {
                        Ok(d) => d,
                        Err(e) => {
                            self.fault = Some(e.to_string());
                            self.drain();
                            continue;
                        }
                    };
                    if let Some(at) = d.led {
                        self.led_in = true;
                        self.lead_in_at.lock().map(|mut all| all.insert(at)).ok();
                    }
                    self.stood_in |= d.swap == Some(Swap::ToStandIn);
                    let real = self.dec.is_real();
                    self.lost.iter_mut().for_each(|l| l.1 += 1);
                    self.lost.extend(d.again.map(|at| (at, 0)));
                    for f in d.frames {
                        self.stand(Some(f.pts_ns), real);
                        self.pending.push_back(Ok(f));
                        self.pending_real.push_back(real);
                    }
                    self.stand(None, real);
                }
                Some(_) => {}
                None if self.live.is_some() => match self.live.as_mut().expect("live").resume(&mut self.cursor) {
                    LiveEnd::Continue => {}
                    LiveEnd::NotYet => {
                        self.busy = true; // SR1457: "not yet" at the buffered end of a growing source ([`Vid`]'s VideoRun pull)
                        return Err(RenderError::Demux(String::from("live: not yet")));
                    }
                    LiveEnd::Ended => {
                        self.live = None; // endOfStream: the run's end is the stream's
                    }
                },
                None => self.drain(),
            }
        }
    }
}

/// An audio decode run from one sync point; `buf[0]` is source sample `buf_at`.
struct Aud {
    src: SourceId,
    origin: i64,
    rate: u32,
    ch: usize,
    /// The decoder's own channel count (0 when it states none; `ch` is at least 1).
    own_ch: u16,
    feed: Feed,
    buf: Vec<f32>,
    buf_at: i64,
    started: bool,
    done: bool,
}

impl Aud {
    /// NLE4: refuses only a channel-count mismatch; the run keeps the decoder's own rate (`rate`). Its callers ask
    /// their own track's count (`peak_at`, the scrub); the render opens through [`Aud::open_own`].
    fn open(m: &Media, src: SourceId, key_ns: i64, channels: u16) -> Result<Aud, RenderError> {
        let a = Aud::open_own(m, src, key_ns)?;
        if a.own_ch != channels {
            return Err(RenderError::Format { src, rate: a.rate, channels: a.own_ch });
        }
        Ok(a)
    }
    /// STRIA-CHANNEL-MAP (LEDGER SR1394): the run at the decoder's OWN channel count and rate; the render core maps it into
    /// the project's (mono on both sides, stereo folded, 5.1 downmixed) or refuses a layout it has no map for by name.
    fn open_own(m: &Media, src: SourceId, key_ns: i64) -> Result<Aud, RenderError> {
        Self::open_own_said(m, src, key_ns, true)
    }
    /// PLAYERFACE (SR1455): [`Aud::open_own`], the open-time stand-in line said only when `say`.
    fn open_own_said(m: &Media, src: SourceId, key_ns: i64, say: bool) -> Result<Aud, RenderError> {
        if let Some(b) = &m.bare {
            // FILEFACTS (SR1416): the run starts at the sample at or before `key_ns`, from audio_core's own decoder
            let start = (key_ns.max(0) as i128 * b.rate as i128 / 1_000_000_000) as u64;
            let run = BareRun::open(b, start).map_err(RenderError::Decode)?;
            return Ok(Aud { src, origin: 0, rate: b.rate, ch: b.ch, own_ch: b.ch as u16, feed: Feed::Bare(run), buf: Vec::new(), buf_at: 0, started: false, done: false });
        }
        let (i, origin) = m.stream(Kind::Audio).ok_or(RenderError::NoStream(src, Kind::Audio))?;
        let track = &m.demux.tracks()[i];
        let dec = crate::media::AudioSwap::open_said(track, Timing::of(&m.demux, track), true, say).map_err(|e| RenderError::Decode(e.to_string()))?; // NLESTANDINAUDIOEDITOR (SR713): the one decoder-or-silent-stand-in (media.rs AudioSwap)
        let rate = dec.sample_rate();
        let mut cursor = m.demux.share();
        cursor.seek_track(i, origin + key_ns);
        let (own_ch, ch) = (dec.channels(), dec.channels().max(1) as usize);
        let live = m.live.clone().map(|s| LiveRun::new(s, i, origin + key_ns));
        Ok(Aud { src, origin, rate, ch, own_ch, feed: Feed::Packets { cursor, dec, track_id: track.id, live }, buf: Vec::new(), buf_at: 0, started: false, done: false })
    }
    /// Decode until source sample `want` is buffered; at the stream's end `Short`, or (`soft`) whatever there is.
    fn fill(&mut self, want: i64, soft: bool) -> Result<(), RenderError> {
        let ch = self.ch;
        loop {
            let have_end = self.buf_at + (self.buf.len() / ch) as i64;
            if self.started && have_end >= want {
                break;
            }
            if self.done {
                return if soft { Ok(()) } else { Err(RenderError::Short(self.src)) };
            }
            match self.feed.next_block().map_err(RenderError::from)? { // FILEFACTS (SR1416): the one audio pull; DEMUX-READ-SPANS (SR1427): a read fault stays Demux, by name
                Some(b) => {
                    if b.samples.is_empty() {
                        continue;
                    }
                    let at = samples(b.pts_ns - self.origin, self.rate);
                    if !self.started {
                        self.started = true;
                        self.buf.clear();
                        self.buf_at = at;
                    }
                    let end = self.buf_at + (self.buf.len() / ch) as i64;
                    if at > end {
                        self.buf.resize(self.buf.len() + (at - end) as usize * ch, 0.0);
                    }
                    let skip = if at < end { (end - at) as usize * ch } else { 0 };
                    if skip < b.samples.len() {
                        self.buf.extend_from_slice(&b.samples[skip..]);
                    }
                }
                None => self.done = true,
            }
        }
        Ok(())
    }
    /// Move the buffer's head to source sample `start` (a hole before the buffer is silence).
    fn seat(&mut self, start: i64) {
        let ch = self.ch;
        if start >= self.buf_at {
            let drop = ((start - self.buf_at) as usize * ch).min(self.buf.len());
            self.buf.drain(..drop);
        } else {
            let pad = (self.buf_at - start) as usize * ch;
            self.buf.splice(0..0, std::iter::repeat_n(0.0, pad));
        }
        self.buf_at = start;
    }
    /// The buffered source samples `start..start + n`, drained.
    fn drain(&mut self, start: i64, n: i64) -> Vec<f32> {
        let ch = self.ch;
        self.seat(start);
        let take = (n.max(0) as usize * ch).min(self.buf.len());
        let out: Vec<f32> = self.buf.drain(..take).collect();
        self.buf_at += n.max(0);
        out
    }
}

/// Render output ticks `range` of `tl` (see the module docs). STRIARENDER (LEDGER SR1361): the video road is
/// timeline_core's `render` (the ONE engine both faces drive), over this crate's [`Host`] source; this fn drives its steps
/// in the schedule's order with the sink's stop and frame-wanted per step, one PCM call per audio run (STRIARENDER C4,
/// LEDGER SR1362: the sound is the engine's too, one stream).
pub fn render(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, sink: &mut dyn RenderSink) -> Result<RenderReport, RenderError> {
    use timeline_core::render::Next;
    let on = tl.playing(); let tl: &Timeline = &on; // STRIACLIPOFFMORE (SR9219): ONE playing view per render
    if !sink.proxy() && !sources.walk_range(tl, &range, &mut |_| sink.stop())? { return Ok(RenderReport { stopped: Some(range.start), ..Default::default() }); } // NOCUES-EDITOR (SR1536): a batch walks its range first; the preview never walks (it waits, walk.rs)
    let (mut host, mut rr) = core_render(tl, sources, range, sink.proxy())?; // STRIAEXPORT C3 (SR1377): the ONE opening, the export's door too (file tail)
    let mut r = RenderReport::default();
    (r.width, r.height) = rr.size();
    if r.width == 0 && rr.steps().iter().find(|s| s.kind == Kind::Video).is_some_and(|s| sink.frame_wanted(s.out_t)) { // STRIALOUDNESSNEXT (SR995): only a sink that wants the first video frame is refused
        return Err(RenderError::NoSize);
    }
    let afmt = rr.format();
    if let Some((rate, ch)) = afmt {
        (r.rate, r.channels) = (rate, ch);
    }
    while let Some(n) = rr.next_step() {
        let s = match n {
            Next::Video(s) | Next::Audio(s, _) => s,
        };
        if sink.stop() { r.stopped = Some(s.out_t); break; } // NLE5DEXPORTSTOP (SR705): the sink said stop: no decode past this step
        match n {
            Next::Video(s) => {
                if !sink.frame_wanted(s.out_t) { continue; } // STRIALOUDNESSMORE (SR961): a sink that declines the frame costs no decode
                if r.width == 0 { return Err(RenderError::NoSize); }
                let lost = rr.report().lost_pictures;
                let (fw, fh, rgba) = rr.frame(&mut host, &s).map_err(from_core)?;
                sink.stands_in(rr.report().lost_pictures > lost);
                sink.frame(s.out_t, fw, fh, &rgba);
                r.frames += 1;
            }
            Next::Audio(..) if afmt.is_none() => {} // no audio format: the run renders no sound (the host's rule)
            Next::Audio(s, ri) => {
                let (rate, ch) = afmt.expect("checked above");
                let taps = sink.taps_tracks(); // NLE4C: the per-track sums, when the sink meters them
                let Some((n, pcm, sums)) = rr.run_pcm(&mut host, ri, taps).map_err(from_core)? else { continue };
                sink.pcm(s.out_t, rate, ch, &pcm.iter().map(|&v| v as f32 / 32768.0).collect::<Vec<f32>>()); // the one PCM16 stream as the host's f32 (out_f32: i16 / 32768)
                if let Some(t) = sums {
                    for (ti, acc) in t.iter().enumerate() {
                        if tl.tracks.get(ti).is_some_and(|tr| tr.kind == Kind::Audio) {
                            sink.track_pcm(s.out_t, ti, rate, ch, &acc.iter().map(|&v| v as f32 / 32768.0).collect::<Vec<f32>>());
                        }
                    }
                }
                r.pcm_frames += n as u64;
            }
        }
    }
    r.seeks = rr.report().seeks;
    r.stand_in_audio = rr.report().stand_in_audio; // NLESTANDINAUDIOEDITOR (SR713): the reels whose audio played the silent stand-in, each once (the engine counts them)
    r.runup_frames = rr.report().runup_frames;
    r.lost_pictures = rr.report().lost_pictures;
    r.lead_in_pictures = rr.report().lead_in_pictures;
    Ok(r)
}





/// The synthetic sources' audio rate, and sample `i` of the synthetic source whose frame ordinals start at `base`:
/// `(base / 1000 mod 3) * 10000 + i mod 10000` (so a sample names its source and its index). NLE6UTP1SYNTH (SR749): both
/// live in demux_core's `build` beside `synth_reel`, the reel both rings build.
pub use gneiss_pal::dsp::demux::build::{SYNTH_RATE, synth_sample};

/// A codec-free test source (MP4): `frames` `utp1` test-pattern frames, 64x48 at `fps`, ordinals `base..`, a keyframe
/// every 10 frames; plus mono 16-bit PCM at [`SYNTH_RATE`] of [`synth_sample`]s, as long as the video.
pub fn synth_source(base: u32, frames: u32, fps: u32) -> Vec<u8> {
    synth_source_with(base, frames, fps, &build::Mp4Extras::default())
}

/// EDITMAP (SR223): [`synth_source`] written with DEMUXSEEK's [`build::Mp4Extras`] (whole edit lists: track 1 is the video,
/// track 2 the audio).
pub fn synth_source_with(base: u32, frames: u32, fps: u32, x: &build::Mp4Extras) -> Vec<u8> {
    build::synth_reel(base, frames, fps, x) // NLE6UTP1SYNTH (SR749): the body moved to demux_core's build (ONE source)
}





/// EDITMAP (LEDGER SR223): a media file as its own timeline.
impl Sources {
    /// Open `bytes` as the one source of a new timeline at `fps` (23.976 / 29.97 / 47.952 / 59.94 / 119.88 video: the NTSC base, STRIATCNTSCNEW) (reel `reel`) and lay each stream's whole edit list on
    /// its own track (video V1, audio A1) through `Timeline::lay_edit_list` (source time 0 = the stream's first pts, the
    /// origin [`Media::open`] keeps; no edit list = the whole source). `Ok(None)` when the bytes are no container
    /// demux_core knows (`probe`): the caller reads them as an EDL.
    pub fn from_media(reel: &str, bytes: &[u8], fps: u32) -> Result<Option<(Timeline, Sources)>, RenderError> {
        if gneiss_pal::dsp::demux::probe(bytes).is_none() && !gneiss_pal::dsp::demux::wav::is_wav(bytes) && bare_of(bytes).is_none() { // STRIAIMPORTWAV (SR889): a WAV is its own one-track timeline; FILEFACTS (SR1416): so is a bare audio file
            return Ok(None);
        }
        let mut tl = Timeline::new(fps);
        let mut sources = Sources::new(&tl);
        let id = SourceId(0);
        sources.add(id, bytes.to_vec())?;
        sources.ntsc_adopt(id, &mut tl); // STRIATCNTSCNEW (SR9992): 23.976 / 29.97 / 47.952 / 59.94 / 119.88 video makes the new timeline NTSC (file tail)
        let tl = sources.lay_whole(tl, reel, id)?; let tl = tl.with_chapters(&gneiss_pal::dsp::demux::facts::chapters_of(bytes)); // STRIACHAPTERSMKV (SR9096): the file's chapters (chpl / Matroska Chapters) as point markers (timeline_core tail)
        Ok(Some((tl.link_av(), sources))) // STRIALINKAUTO (SR911): each V1 clip and its equal A1 clip linked, one group per pair (timeline_core lib.rs tail)
    }

    /// NLE-FROM-MEDIA-AT (LEDGER SR1529): [`Sources::from_media`] over a source, never the file whole: its first 64 KiB
    /// (the probe reads 8 B, the WAV door 12 B, the bare sniff 64 B) decide media, then the reel opens through the reels'
    /// own door ([`Sources::add_at`]) and its chapters through demux_core's `chapters_at` (a read fault refuses by name,
    /// a Busy asked again: [`busy_again`]). Not media: `Ok(None)`, nothing more read.
    pub fn from_media_at(reel: &str, src: Arc<dyn gneiss_pal::dsp::demux::ReadAt>, fps: u32) -> Result<Option<(Timeline, Sources)>, RenderError> {
        let mut head = vec![0u8; src.len().min(64 << 10) as usize];
        busy_again(|| crate::file_at::read_exact(&*src, 0, &mut head).map_err(gneiss_pal::dsp::demux::Error::Read)).map_err(|e| RenderError::Demux(e.to_string()))?;
        let head = &head[..];
        if gneiss_pal::dsp::demux::probe(head).is_none() && !gneiss_pal::dsp::demux::wav::is_wav(head) && bare_of(head).is_none() {
            return Ok(None);
        }
        let mut tl = Timeline::new(fps);
        let mut sources = Sources::new(&tl);
        let id = SourceId(0);
        sources.add_at(id, src.clone())?;
        sources.ntsc_adopt(id, &mut tl);
        // CHAPTERS-AT-SCAN (SR1546): read where chapters can lie; "not yet" (a cue-less reel's Clusters unwalked) lays none now, SR1556 lays them once walked
        let chapters = match busy_again(|| gneiss_pal::dsp::demux::facts::chapters_at(&*src, None)).map_err(|e| RenderError::Demux(e.to_string()))? {
            gneiss_pal::dsp::demux::facts::Chapters::Read(v) => v,
            gneiss_pal::dsp::demux::facts::Chapters::NotYet { .. } => { sources.late.wait(id, src.clone()); Vec::new() } // CHAPTERS-AFTER-WALK (SR1556): asked again once the walk reaches the end (nle/walk.rs tail)
        };
        let tl = sources.lay_whole(tl, reel, id)?.with_chapters(&chapters);
        Ok(Some((tl.link_av(), sources)))
    }
}

impl Sources {
    /// EDITMAP (SR223): source `id`'s streams laid on `tl` from their whole edit list (video V1, audio A1), the source
    /// added as `reel` at its duration; what `from_media` and [`Sources::from_opened`] share.
    fn lay_whole(&mut self, mut tl: Timeline, reel: &str, id: SourceId) -> Result<Timeline, RenderError> {
        let src = tl.add_source(reel, self.duration(id).unwrap_or(0));
        let m = self.get(id)?;
        let mut applied = None;
        for kind in [Kind::Video, Kind::Audio] {
            let Some((i, origin)) = m.stream(kind) else { continue };
            let track = tl.add_track(kind);
            let tb = m.demux.tracks()[i].timebase;
            tl = tl.lay_edit_list(track, src, m.demux.edit_list(i), tb, origin).map_err(RenderError::Edit)?;
            applied.get_or_insert(tl.tracks[track].clips.len());
        }
        self.applied.push((src, applied.unwrap_or(0)));
        Ok(tl)
    }

    /// PLAYERFACE (LEDGER SR1453): the Player's ONE open handed to the editor's Sources as source `id`: a container's demuxer
    /// shared (`Demuxer::share`: the same store and tables, no parse, no read), a bare file's source and the decoder its open
    /// made (the MP3 walk shared, BARE-DOOR-READER). Refused like `add` (the bare door's limits by name).
    pub fn add_opened(&mut self, id: SourceId, o: &mut crate::media_open::Opened) -> Result<(), RenderError> {
        let m = match o {
            crate::media_open::Opened::Demux { demux, .. } => Media::from_demux(demux.share())?,
            crate::media_open::Opened::Bare { src, dec, info, file_bytes } => Media::open_bare_src(src.clone(), *file_bytes, info.format, self.bare_max_secs, Some(dec), info.frames)?,
        };
        self.add_media(id, m);
        Ok(())
    }

    /// PLAYERFACE (LEDGER SR1453): the Player's one-clip timeline over its one open: ns ticks (the source's own clock, no
    /// grid), its whole edit list laid as `from_media` lays it (EDITLISTPLAY, D5). Chapters are not read here (they come
    /// from the file's bytes: owed to the stage that shows them).
    pub fn from_opened(reel: &str, o: &mut crate::media_open::Opened) -> Result<(Timeline, Sources), RenderError> {
        let mut tl = Timeline::new(25);
        tl.tb = Timebase::NANOS;
        let mut sources = Sources::new(&tl);
        let id = SourceId(0);
        sources.add_opened(id, o)?;
        let tl = sources.lay_whole(tl, reel, id)?;
        Ok((tl.link_av(), sources))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// THE METERS (NLE4C, LEDGER SR301)
// ---------------------------------------------------------------------------------------------------------------------



/// NLE4C: one meter's reading. `track` is the audio track's index in [`Timeline::tracks`], `None` the master.
pub use timeline_core::view::MeterLevel; // STRIAKMETER (SR9058): the reading type lives in timeline_core::view, both faces paint it

/// NLE4C (SR301): the editor's meters, per audio track and the master, fed by [`render`] itself: the master reads the
/// PCM [`RenderSink::pcm`] is handed (what is sent), each track its own sum from `mix_run` ([`RenderSink::track_pcm`]).
/// One `audio_core::meter::Meter` each; no lock (the owner feeds and reads it on one thread).
#[derive(Debug, Clone, Default)]
pub struct MixMeters {
    tracks: Vec<(usize, Meter)>,
    master: Option<Meter>,
    /// The output tick the last feed ended at.
    next: Option<i64>,
}

impl MixMeters {
    /// Render `range` of `tl` into the meters. A range that does not continue the last feed (a seek, a restart) starts
    /// them from silence: the window follows contiguous playback.
    pub fn feed(&mut self, tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources) -> Result<RenderReport, RenderError> {
        if self.next != Some(range.start) {
            self.reset();
        }
        let end = range.end;
        let r = render(tl, range, sources, self)?;
        self.next = Some(end);
        Ok(r)
    }
    /// Back to silence (no meters until the next feed).
    pub fn reset(&mut self) {
        self.tracks.clear();
        self.master = None;
        self.next = None;
    }
    /// The readings: the audio tracks in order, then the master. Empty before the first feed.
    pub fn levels(&self) -> Vec<MeterLevel> {
        let lv = |track: Option<usize>, m: &Meter| MeterLevel { track, peak_db: m.peak_db(), rms_db: m.rms_db() };
        self.tracks.iter().map(|(t, m)| lv(Some(*t), m)).chain(self.master.iter().map(|m| lv(None, m))).collect()
    }
}

/// A meter at `rate`, rebuilt from silence when the rate changes.
fn meter_at(m: &mut Option<Meter>, rate: u32) -> &mut Meter {
    if m.as_ref().map(Meter::rate) != Some(rate.max(1)) {
        *m = Some(Meter::new(rate));
    }
    m.as_mut().expect("set above")
}

impl RenderSink for MixMeters {
    fn frame(&mut self, _out_t: i64, _width: u32, _height: u32, _rgba: &[u8]) {}
    fn pcm(&mut self, _out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        meter_at(&mut self.master, rate).push(interleaved, channels as usize);
    }
    fn taps_tracks(&self) -> bool {
        true
    }
    fn track_pcm(&mut self, _out_t: i64, track: usize, rate: u32, channels: u16, interleaved: &[f32]) {
        let i = match self.tracks.binary_search_by_key(&track, |(t, _)| *t) {
            Ok(i) => i,
            Err(i) => {
                self.tracks.insert(i, (track, Meter::new(rate)));
                i
            }
        };
        let m = &mut self.tracks[i].1;
        if m.rate() != rate.max(1) {
            *m = Meter::new(rate);
        }
        m.push(interleaved, channels as usize);
    }
}

/// SWAPBACK (LEDGER SR329): the editor's half of [`crate::decode_swap`] — a reel a render drew stand-in frames for says
/// so in its [`OpenReport`] (` decode=stand-in`).
impl Sources {
    fn note_stand_in(&self, id: SourceId) {
        if let Ok(mut v) = self.stand_in.lock() {
            if !v.contains(&id) {
                v.push(id);
            }
        }
    }
    /// NLE-STANDIN-OPEN (LEDGER SR353): a reel opened as source `id` whose video track no decoder fits is a STAND-IN reel
    /// from its open (its runs draw the labelled stand-in, [`crate::decode_swap::open`], as the Player plays it); a
    /// re-added `id` forgets its old mark first.
    fn note_open(&self, id: SourceId, m: &Media) {
        if let Ok(mut v) = self.stand_in.lock() {
            v.retain(|s| *s != id);
        }
        if m.video.is_some_and(|i| decoder_for(&m.demux.tracks()[i]).is_err()) {
            self.note_stand_in(id);
        }
    }
}


// ── NLESIZESWITCH (LEDGER SR384): the editor's run across a mid-stream size switch (handlers.md §5 NLEPROBE-HDR's NLE-SIZE-SWITCH) ──
/// A frame of source `src` as RGBA at the project size `w x h`, for both of the render's frame -> RGBA sites. The frame is
/// converted at its own size by [`src_rgba`]; a frame whose size differs from its reel's (the reel track's `width x height`,
/// the reel's first size, the size the project takes) is LETTERBOXED into the reel's size by the editor's ONE fit,
/// `timeline_core::view::Canvas::blit_fit` (aspect kept, centred, over the preview band's black `FIELD`), with one
/// `[STRIA] :: nle size switch reel=<id> <W>x<H>-><w>x<h> scaled` line each time the run `run` sees its frame size change to
/// a size other than the reel's. A reel whose own size is not the project's is fitted into the project's size by the same fit (STRIAFITHOSTREEL SR9926, `timeline_core::reel_box`; line `nle size fit`).
/// NLESIZEPOLICY (LEDGER SR394): `fit` is the reel's [`SizePolicy`] ([`reel_fit`]): Letterbox as above, Fill / Stretch
/// through the same painter's `Canvas::blit_policy` (` fit=<name>` appended to the line), Adopt hands the frame on at its own
/// size (`[STRIA] :: nle size switch reel=<id> <W>x<H> adopted`); returns the RGBA and its size.
#[allow(clippy::too_many_arguments)] // STRIAGRADEMORE (SR957): the grade made it eight


/// SWAPBACK-NLECACHE (LEDGER SR388): the editor's runs park their decoder across runs. A run's close (a cut, a seek step, the
/// end of a render: every preview tick is one render) hands its decoder and [`DecodeSwap`] (its parked spans, LRU, keyed by set
/// state) back to its reel's `Media`, and the reel's next run open takes them, resets the decoder and reseeds it — the
/// Player's seek, so a scrub back into a span reuses its decoder (`[STRIA] :: nle reseed reel=<id> cache=hit|miss`). The slot
/// is locked only for that take and this put, never across a decode. A second live run of one reel (a transition between two
/// of its clips) opens fresh, and its close leaves an occupied slot as it is (SWAPBACK-NLECACHE-SHARED owed).
type ReelPark = Arc<std::sync::Mutex<Option<(DecodeSwap, Box<dyn VideoDecoder>)>>>;

impl Drop for Vid {
    fn drop(&mut self) {
        let Ok(mut slot) = self.park.lock() else { return };
        if slot.is_none() {
            let dec = std::mem::replace(&mut self.dec, Box::new(gneiss_pal::dsp::video::TestPattern::stand_in(&self.track)));
            *slot = Some((std::mem::take(&mut self.swap), dec));
        }
    }
}

// ---- NLESTANDINAUDIOEDITOR (LEDGER SR713): the editor's audio reels on media.rs's silent stand-in (named tail block) ----

// ---- STRIAINFOREEL (LEDGER SR743): a reel's one-line summary for a person (named tail block) ----
/// STRIAINFOREEL (LEDGER SR743): the editor's reels say what they are, as the Player's open does (SR734's `summary_line`).
impl Sources {
    /// Source `id`'s person's line: its video track's codec, size, profile tokens (`dsp::video::profile_level`) and bit rate
    /// (`media::bitrate_of` over the track's btrt, its SPS HRD rate and the file's bytes over its duration), through
    /// `media::summary_parts` — the SAME `Track` facts and fns `Player::open_from` fills `MediaInfo` from. `None` for an
    /// unknown id or a reel with nothing to say. Reads the open demuxer only (no survey walk, no lock). STRIAINFOREELAUDIO (SR761):
    /// then ` | <audio decoder> <rate>` from the reel's audio Track (`media::track_audio_decoder` / `media::track_audio_bitrate`).
    pub fn summary(&self, id: SourceId) -> Option<String> {
        if let Some(q) = self.seq(id) { return Some(q.summary(q.rate)); } let m = self.get(id).ok()?; // STRIASEQINFO (SR940): a sequence reel's line (file tail)
        let v = m.video.map(|i| &m.demux.tracks()[i]);
        let (codec, w, h) = v.map_or(("", 0, 0), |t| (t.codec_name.as_str(), t.width, t.height));
        let profile = v.and_then(gneiss_pal::dsp::video::profile_level).unwrap_or_default();
        let (len, ns) = match &m.bare { Some(b) => (b.file_bytes, b.ns()), None => (m.demux.file_len(), m.demux.duration_ns()) }; // FILEFACTS (SR1416): a bare file's own bytes over its own length; DEMUX-READ-SPANS (SR1427): a container's file length, never its bytes
        let rate = crate::media::bitrate_of(v.and_then(|t| t.btrt), v.and_then(gneiss_pal::dsp::video::hrd_bit_rate), len, ns);
        let a = m.audio.map(|i| &m.demux.tracks()[i]); // STRIAINFOREELAUDIO (SR761): the reel's audio track, as the Player's first audio track
        let (adec, arate) = match &m.bare { Some(b) => (b.codec_name(), String::new()), None => a.map_or(("", String::new()), |t| (crate::media::track_audio_decoder(t, &m.demux), crate::media::track_audio_bitrate(t, Some(&m.demux)))) }; // FILEFACTS (SR1416): a bare file names its decoder's codec
        Some(crate::media::summary_parts(codec, w, h, &profile, &rate, adec, &arate)).filter(|s| !s.is_empty())
    }
}

// ---- STRIAWAVEFORM (LEDGER SR827): one source's peak table through the audio road (named tail block) ----

/// STRIAWAVEFORM (SR827): source `id`'s peak table at `per_sec` buckets per second (timeline_core's ONE `view::peaks_of`),
/// its audio pulled through the render's own road: ONE [`Aud`] (`Aud::open` at source time 0, the decoder's own rate, the
/// channel count `render` reads, `track.channels`), one second at a time (`fill` soft to the stream's end, `drain`: a hole
/// is silence), so a source is never held whole in memory. `Ok(None)`: the source has no audio stream. The face calls it
/// once per source (nle_face.rs `Face::wave_fill`), on its own thread (owed NLE-WAVEFORM-SCAN-THREAD).
pub fn scan_peaks(sources: &Sources, id: SourceId, per_sec: u32) -> Result<Option<timeline_core::view::Peaks>, RenderError> {
    let m = sources.get(id)?; if let Some(p) = sources.peak_file_read(id, per_sec) { return Ok(Some(p)); } // STRIAWAVEMULTI (SR9071): a cache file beside the media whose stamp matches answers without a decode (file tail)
    let Some(i) = m.audio else { return Ok(None) };
    let ch = m.demux.tracks()[i].channels.max(1);
    let mut a = Aud::open(m, id, 0, ch)?;
    let rate = a.rate.max(1);
    let step = rate as i64;
    let mut p = timeline_core::view::Peaks { per_sec, buckets: Vec::new(), chans: Vec::new(), lod: Vec::new() };
    for k in 0i64.. {
        a.fill((k + 1) * step, true)?;
        let pcm = a.drain(k * step, step);
        if pcm.is_empty() {
            break;
        }
        p.append(timeline_core::view::peaks_of(rate, ch, &pcm, per_sec)); // STRIAWAVEFORMSTEREO (SR9051): a stereo source keeps its L / R tables (file tail)
    }
    p.finish(); sources.peak_file_write(id, &p); Ok(Some(p)) // STRIAWAVEFORMSTEREO (SR9051): the max pyramid of the whole table (file tail); STRIAWAVEMULTI (SR9071): the table written beside the media (file tail)
}

// ---- STRIAWAVEMULTI (LEDGER SR9071): the peak table cached beside the media (named tail block) ----
// Stria keeps no on-disk cache anywhere else: the face's tables live in memory (nle_face.rs `WavePeaks.map`), filled by
// `wave_fill` and the SR997 worker, BOTH through [`scan_peaks`]; so the cache file sits inside that one road. OPT-IN: a
// source is cached only after [`Sources::note_path`] names its media file (stria-view's `--peak-cache`); `from_media`,
// the synth fixture, the export thread and every test open bytes without a path and never read or write a file. The file
// is `<media>.una-peaks` beside the media, stamped with the media's byte length and mtime (ns since the epoch): a stamp
// or `per_sec` that does not match, or a length that is not exact, is a miss (rescan, overwrite). The pyramid is never
// stored (`Peaks::finish` rebuilds it on read). A write that fails (a read-only dir) is logged at debug and ignored. No
// lock: `peak_paths` is filled before the face wraps `Sources` in its `Arc` and only read after; a proxy attached in place
// (`set_proxy`) keeps it. Owed: NLE-WAVEFORM-CACHE-DIR (a per-user cache dir for a read-only media dir),
// NLE-WAVEFORM-CACHE-PATHS (tools/nle and `from_media` name no path), NLE-WAVEFORM-CACHE-PREF (a saved preference instead
// of stria-view's flag).

/// STRIAWAVEMULTI (SR9071): the peak cache file's magic and format version.
pub const PEAK_FILE_MAGIC: &[u8; 8] = b"UNAPEAKS";
pub const PEAK_FILE_VERSION: u32 = 2; // STRIAWAVEFORMLANEROOM (SR9993): 2 since a table keeps up to ten lanes (a v1 file of a source of more than six channels holds six folded): every existing peak cache file rescans once

impl Sources {
    /// STRIAWAVEMULTI (SR9071): source `id`'s media file is `path`: its peak table is read from and written to
    /// `<path>.una-peaks` from now on (a re-noted `id` forgets its old path, as [`Sources::add`] does).
    pub fn note_path(&mut self, id: SourceId, path: &std::path::Path) {
        self.peak_paths.retain(|(s, _)| *s != id);
        self.peak_paths.push((id, path.to_path_buf()));
    }
    /// STRIAWAVEMULTI (SR9071): source `id`'s cache file and its media's stamp (`None`: no path noted, or the media's
    /// length / mtime unreadable).
    fn peak_stamp(&self, id: SourceId) -> Option<(std::path::PathBuf, u64, u64)> {
        let media = &self.peak_paths.iter().find(|(s, _)| *s == id)?.1;
        let md = std::fs::metadata(media).ok()?;
        let mtime = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as u64;
        let mut file = media.clone().into_os_string();
        file.push(".una-peaks");
        Some((std::path::PathBuf::from(file), md.len(), mtime))
    }
    /// STRIAWAVEMULTI (SR9071): source `id`'s cached table when the file's stamp and `per_sec` match (its pyramid rebuilt).
    fn peak_file_read(&self, id: SourceId, per_sec: u32) -> Option<timeline_core::view::Peaks> {
        let (file, size, mtime) = self.peak_stamp(id)?;
        let dir_file = self.peak_dir_file(&file); // STRIAWAVECACHEPREF (SR9098): beside the media first, then the per-user dir; the first that PARSES wins
        let (file, p) = core::iter::once(file).chain(dir_file).find_map(|f| std::fs::read(&f).ok().and_then(|b| peak_file_parse(&b, size, mtime, per_sec)).map(|p| (f, p)))?;
        self.peak_dir_touch(&file); log::debug!("[nle] peak cache hit {}", file.display()); // STRIAWAVECACHEPRUNE (SR9123): a dir-file hit is a use (LRU clock = mtime) (file tail)
        Some(p)
    }
    /// STRIAWAVEMULTI (SR9071): write source `id`'s table beside its media (no path noted: nothing).
    fn peak_file_write(&self, id: SourceId, p: &timeline_core::view::Peaks) {
        let Some((file, size, mtime)) = self.peak_stamp(id) else { return };
        let bytes = peak_file_bytes(p, size, mtime);
        let Err(e) = std::fs::write(&file, &bytes) else { return };
        log::debug!("[nle] peak cache {}: {e}", file.display());
        let Some(alt) = self.peak_dir_file(&file) else { return }; // STRIAWAVECACHEPREF (SR9098): a read-only media dir falls back to the per-user dir
        if let Err(e) = alt.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&alt, &bytes)) {
            log::debug!("[nle] peak cache {}: {e}", alt.display());
        }
    }
}

/// STRIAWAVEMULTI (SR9071): `p` as a cache file stamped `size` / `mtime_ns` (little-endian): magic, version, size,
/// mtime, `per_sec`, the lane count, the folded table (u32 length + bytes), then each lane (u32 length + bytes).
pub fn peak_file_bytes(p: &timeline_core::view::Peaks, size: u64, mtime_ns: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(34 + p.buckets.len() * (1 + p.chans.len()) + 4 * p.chans.len());
    out.extend_from_slice(PEAK_FILE_MAGIC);
    out.extend_from_slice(&PEAK_FILE_VERSION.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&mtime_ns.to_le_bytes());
    out.extend_from_slice(&p.per_sec.to_le_bytes());
    out.extend_from_slice(&(p.chans.len() as u16).to_le_bytes());
    for t in core::iter::once(&p.buckets).chain(p.chans.iter().map(|c| &c.buckets)) {
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        out.extend_from_slice(t);
    }
    out
}

/// STRIAWAVEMULTI (SR9071): the table a cache file holds, when its magic, version, stamp and `per_sec` match and its
/// length is exact; the pyramid of it and of each lane rebuilt (`Peaks::finish`). Anything else: `None`.
pub fn peak_file_parse(bytes: &[u8], size: u64, mtime_ns: u64, per_sec: u32) -> Option<timeline_core::view::Peaks> {
    let mut at = 0usize;
    if peak_take(bytes, &mut at, 8)? != PEAK_FILE_MAGIC {
        return None;
    }
    let u32_of = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let u64_of = |b: &[u8]| u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    if u32_of(peak_take(bytes, &mut at, 4)?) != PEAK_FILE_VERSION || u64_of(peak_take(bytes, &mut at, 8)?) != size || u64_of(peak_take(bytes, &mut at, 8)?) != mtime_ns || u32_of(peak_take(bytes, &mut at, 4)?) != per_sec {
        return None;
    }
    let l = peak_take(bytes, &mut at, 2)?;
    let lanes = u16::from_le_bytes([l[0], l[1]]) as usize;
    let mut tables: Vec<Vec<u8>> = Vec::with_capacity(lanes + 1);
    for _ in 0..=lanes {
        let n = u32_of(peak_take(bytes, &mut at, 4)?) as usize;
        tables.push(peak_take(bytes, &mut at, n)?.to_vec());
    }
    if at != bytes.len() {
        return None;
    }
    let mut it = tables.into_iter();
    let buckets = it.next()?;
    let chans = it.map(|b| timeline_core::view::Peaks { per_sec, buckets: b, chans: Vec::new(), lod: Vec::new() }).collect();
    let mut p = timeline_core::view::Peaks { per_sec, buckets, chans, lod: Vec::new() };
    p.finish();
    Some(p)
}

/// STRIAWAVEMULTI (SR9071): the next `n` bytes of `b` from `*at` (advanced past them); `None` past the end.
fn peak_take<'a>(b: &'a [u8], at: &mut usize, n: usize) -> Option<&'a [u8]> {
    let s = b.get(*at..at.checked_add(n)?)?;
    *at += n;
    Some(s)
}

// ---- STRIATITLECLIP (LEDGER SR828): the title card's frames (named tail block) ----
/// STRIATITLECLIP (LEDGER SR828): a generated title source (`timeline_core::Source::title`) has no bytes: its frame is ONE
/// still, white text on opaque black, one line, centred, drawn by text_host's `Line::paint` (the face's label road) at the
/// render's frame size and cached on [`Sources`]. The frame size stays render's rule (the first scheduled media video step's
/// reel; a titled step sizes nothing); a range whose video steps size nothing but hold a title takes the first untitled
/// source in `tl.sources` with a video stream, else [`TITLE_SIZE`]. The schedule keys a title itself (every frame is a key).
pub const TITLE_SIZE: (u32, u32) = timeline_core::view::TITLE_SIZE; // STRIAKTITLE (SR9009): lifted into timeline_core, the kernel Player's too
/// STRIATITLECLIP: the stills a [`Sources`] keeps, oldest dropped past this many.
const TITLE_CACHE_MAX: usize = 8;
/// STRIATITLECLIP: the title ink (straight alpha).
const TITLE_INK: [u8; 4] = timeline_core::view::TITLE_INK; // STRIAKTITLE (SR9009): lifted into timeline_core

/// STRIATITLECLIP: the still cache, `(text, w, h, still)`; locked for one find or one push, never across a raster.
type TitleCache = std::sync::Mutex<Vec<(String, u32, u32, Arc<timeline_core::view::Still>, timeline_core::TitleStyle)>>; // STRIAFREEZETHREE (SR9029): keyed by the style too

/// STRIATITLECLIP: source `src` of `tl` is a title.
fn titled(tl: &Timeline, src: SourceId) -> bool {
    tl.source(src).is_some_and(|s| s.title.is_some())
}



/// STRIATITLECLIP: `text` as a `w` x `h` RGBA still: opaque black, white ink, one line through text_host at `h / 10` px (8 at
/// least), shrunk once to 90% of the width when wider, centred on its line box (STRIAFREEZETHREE SR9029: [`title_card`] at the default style).
pub fn title_still(text: &str, w: u32, h: u32) -> timeline_core::view::Still {
    title_card(text, &timeline_core::TitleStyle::DEFAULT, w, h) // STRIAFREEZETHREE (SR9029): the one raster at the default style
}

impl Sources {
    /// STRIATITLECLIP: [`title_still`] once per `(text, w, h)`; a second ask returns the same `Arc`.
    pub fn title_still_cached(&self, text: &str, w: u32, h: u32) -> Arc<timeline_core::view::Still> {
        self.title_card_cached(text, &timeline_core::TitleStyle::DEFAULT, w, h) // STRIAFREEZETHREE (SR9029): the one cache at the default style
    }
}

// ---- STRIACLIPSPEED (LEDGER SR829): audio at a clip's speed — the same resampler at the effective rate (named tail block) ----
// THE rule: a layer of a clip at `rate_q16` is resampled by that rate through NLE4B's ONE converter (`Aud::take_at`,
// audio_core's `resample::Sinc`): the run's `n` output samples are asked at the EFFECTIVE output rate
// `eff = round(out_rate * 0x1_0000 / rate_q16)` Hz, so they cover `rate` times the 1x source span (pitch follows speed, as a
// tape does; going faster is anti-aliased by the sinc's cutoff; `eff` equal to the source's rate is the plain sample copy).
// The run's start is the layer's exact `src_t` at `eff`, so the < 1 Hz rounding of `eff` never accumulates past a run. A
// crossfade's UNDER layer and a fade-to-silence tail play the outgoing's rate at its rate (STRIACLIPSPEEDTHREESTRIAREVERSERATE SR9031:SR9152src_atpast its end). The video needs no
// arm: the schedule names `src_at(t)` and `Vid::show` decodes and drops forward (rate > 1) or holds the last frame (rate < 1).
// A clip with `keep_pitch` is read at 1x and time-stretched instead (STRIASPEEDPITCHPRESERVE SR9921, file tail).
// ---- STRIACROP (LEDGER SR867): a step's frame through the clip's crop (named tail block) ----

// ---- STRIALOUDNESSREADOUT (LEDGER SR866): a range's integrated loudness through render (named tail block) ----

/// STRIALOUDNESSREADOUT (SR866): the PCM-only sink (MixMeters' shape) feeding ONE `audio_core::meter::Loudness` built
/// at the first PCM's rate and channel count (`render` fixes both for the whole range).
#[derive(Debug, Default)]
struct LoudnessSink {
    l: Option<gneiss_pal::dsp::audio::meter::Loudness>, watch: Option<LoudnessWatch>, // STRIALOUDNESSCANCEL (SR903): the stop flag and the ticks-done count (file tail)
}

impl RenderSink for LoudnessSink {
    fn frame(&mut self, out_t: i64, _width: u32, _height: u32, _rgba: &[u8]) { self.seen(out_t); } fn stop(&self) -> bool { self.cancelled() } fn frame_wanted(&mut self, out_t: i64) -> bool { self.seen(out_t); false } // STRIALOUDNESSMORE (SR961): the tick counted, the frame declined (no video decode); STRIALOUDNESSCANCEL (SR903): progress and the stop hook (file tail)
    fn pcm(&mut self, out_t: i64, rate: u32, channels: u16, interleaved: &[f32]) {
        self.seen(out_t); self.l.get_or_insert_with(|| gneiss_pal::dsp::audio::meter::Loudness::new(rate, channels as usize)).push(interleaved);
    }
}

/// STRIALOUDNESSREADOUT (SR866): the BS.1770 integrated loudness (LUFS) of `range` of `tl` as [`render`] mixes it (the
/// PCM an export of that range sends); `None` when the range sent no PCM (no audio track, or no audio in its sources).
pub fn loudness(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources) -> Result<Option<f64>, RenderError> {
    loudness_watched(tl, range, sources, None) // STRIALOUDNESSCANCEL (SR903): the one measure body (file tail)
}

// ---- STRIALOUDNESSCANCEL (LEDGER SR903): the measure's stop and progress through RenderSink (named tail block) ----

/// STRIALOUDNESSCANCEL (SR903): what a running measure shares with its face: `cancel` read by [`RenderSink::stop`] once
/// per step (the export's road: no decode past it), `done` the ticks of the range rendered so far (raised by the sink's
/// own callbacks). Relaxed atomics: a display count and a stop flag, as the export job's.
#[derive(Debug, Clone)]
pub struct LoudnessWatch {
    pub start: i64,
    pub done: Arc<std::sync::atomic::AtomicU64>,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
}

impl LoudnessWatch {
    /// A fresh watch over `range`: nothing done, not cancelled.
    pub fn new(range: &std::ops::Range<i64>) -> LoudnessWatch {
        LoudnessWatch { start: range.start, done: Arc::new(std::sync::atomic::AtomicU64::new(0)), cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)) }
    }
}

impl LoudnessSink {
    /// The step at `out_t` was sent: raise the ticks-done count (monotonic).
    fn seen(&self, out_t: i64) {
        if let Some(w) = &self.watch {
            w.done.fetch_max((out_t - w.start).max(0) as u64, std::sync::atomic::Ordering::Relaxed);
        }
    }
    /// True once the watch's cancel flag is set.
    fn cancelled(&self) -> bool {
        self.watch.as_ref().is_some_and(|w| w.cancel.load(std::sync::atomic::Ordering::Relaxed))
    }
}

/// STRIALOUDNESSCANCEL (SR903): [`loudness`] with an optional watch: progress through `done`, a stop at the next step
/// once `cancel` is set (the partial range's measure is returned; the face names it cancelled by its own flag).
pub fn loudness_watched(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, watch: Option<LoudnessWatch>) -> Result<Option<f64>, RenderError> {
    Ok(loudness_reading(tl, range, sources, watch)?.map(|r| r.lufs)) // STRIALOUDNESSNEXT (SR995): the one measure body (file tail)
}

// ---- STRIACOLORLIFT (LEDGER SR869): the step's clip grade on the RGBA the render holds (named tail block) ----

// ---- STRIAPAN (LEDGER SR861): the clip's pan in the mix (named tail block) ----



// ---- STRIANORMALIZE (LEDGER SR878): one source range's exact peak through the audio road (named tail block) ----

/// STRIANORMALIZE (SR878): the exact peak (max |sample| over every channel, NaN ignored, NOT clamped at full scale) of
/// source `id` over source time `ns` (nanoseconds from the source's origin), at the decoder's own rate: samples
/// `samples(ns.start, rate) .. samples(ns.end, rate)`. The same road as [`scan_peaks`]: ONE [`Aud`] (opened at the audio
/// keyframe before `ns.start`, as `mix_run` opens one), `fill` soft to the stream's end and `drain` one second at a time (a
/// hole is silence). `Ok(None)`: the source has no audio stream. The face's `normalize` word reads it (SR827's u8 table
/// clamps at 1.0, rounds to nearest and straddles the clip's edges, so it cannot set a peak target).
pub fn peak_of(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>) -> Result<Option<f32>, RenderError> {
    peak_over(sources, id, ns, 1) // STRIANORMALIZEMORE (SR963): the body moved to `peak_over` (file tail); os 1 is the sample peak
}

// ---- STRIANORMALIZEMORE (LEDGER SR963): the true (inter-sample) peak through the mix's one resampler (named tail block) ----
/// STRIANORMALIZEMORE (SR963): the oversampling factor of `normalize ... tp` (ITU-R BS.1770 Annex 2's 4x at 48 kHz).
pub const TRUE_PEAK_OS: u32 = 4;
/// STRIANORMALIZEMORE (SR963): SR878's [`peak_of`] loop (moved here, not copied), with `os` > 1 also streaming the same
/// chunks through ONE `resample::Sinc` (NLE4B's windowed sinc, the mix's own resampler) at `rate * os` and taking the
/// larger of the sample peak and the oversampled peak, so the true peak is never below the sample peak. `os` 1 is
/// exactly SR878's sample peak. The converter's history pre-rolls silence at the range start, so an edge can only
/// over-read (a normalize lands lower, never above its target).
pub fn peak_over(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32) -> Result<Option<f32>, RenderError> {
    peak_at(sources, id, ns, os, 0, None) // STRIANORMALIZEPEAKCANCEL (SR9120): no watch (file tail); STRIANORMALIZETHREE (SR9035): the body moved to `peak_at` (file tail); out rate 0 is the source's own
}
/// STRIANORMALIZEMORE (SR963): the largest |sample| `s` yields for `pcm` (whole interleaved frames of `ch` channels, the
/// converter's own count), every output that did not fit one buffer drained by calling again; `end` flushes the stream
/// instead (`pcm` unused; the window's lookahead is silence). NaN ignored.
pub fn up_peak(s: &mut resample::Sinc, ch: usize, pcm: &[f32], end: bool) -> f32 {
    let ch = ch.max(1);
    let (from, to) = s.rates();
    let room = (pcm.len() / ch) * (to as usize).div_ceil(from.max(1) as usize) + 64;
    let mut buf = vec![0.0f32; room * ch];
    let mut peak = 0.0f32;
    let mut input = pcm;
    loop {
        let made = if end { s.flush(&mut buf) } else { s.process(input, &mut buf).1 };
        input = &[];
        peak = buf[..made * ch].iter().fold(peak, |m, &x| {
            let v = if x < 0.0 { -x } else { x };
            if v > m { v } else { m }
        });
        if made < room {
            break;
        }
    }
    peak
}
// ---- STRIAIMPORTIMAGESEQUENCE (LEDGER SR888): a PNG sequence as a video reel (named tail block) ----
/// STRIAIMPORTIMAGESEQUENCE (LEDGER SR888): a reel whose `--src` path is a printf pattern (`<dir>/frame_%04d.png`: one `%d`
/// or `%0Nd`, an image suffix) is a sequence of image files, one per timeline tick: source tick k is file number `first + k`
/// (the timeline's rate). [`Sources::add_sequence`] reads the directory's names once and the first file's header
/// (pixel_core's ONE header reader `facts_of`) for the reel size; the render reads and decodes ONE file per tick through
/// pixel_core's `decode_png`, never the whole sequence. A number between the first and the last with no file is refused,
/// by name, when its tick is reached. The EDL names the reel only; the pattern lives in the loader's `--src`. Immutable
/// after the add: no lock.
struct Seq {
    prefix: String,
    width: usize,
    suffix: String,
    first: u64,
    last: u64,
    w: u32,
    h: u32, held: SeqHeld, rate: SeqRate, files: u64, orient: u8, skipped: SeqSkipped, // STRIASEQHOLESMORE (SR9159): the files a hold found unreadable (file tail); STRIASEQFACE (SR9088): the files found and the first JPEG's EXIF orientation (file tail); STRIASEQREPORT (SR943): its own frames a second (file tail); STRIASEQINFO (SR940): the last decoded frame (file tail)
}

impl Seq {
    /// STRIAIMPORTIMAGESEQUENCE: the path of file number `n`.
    fn path(&self, n: u64) -> String {
        format!("{}{:0w$}{}", self.prefix, n, self.suffix, w = self.width)
    }
    /// STRIAIMPORTIMAGESEQUENCE: the reel's length in ticks, one per file number `first..=last`.
    fn len(&self) -> i64 {
        self.ticks(self.last - self.first + 1, self.rate) // STRIASEQFACE (SR9088): the open rate (file tail); STRIASEQREPORT (SR943): at its own rate when set (file tail)
    }
}

/// STRIAIMPORTIMAGESEQUENCE: `path` as an image-sequence pattern: `(prefix, width, suffix)` around its one `%d` / `%0Nd`
/// (width 0 for `%d`), no other `%` after it; `None` when it is no such pattern (a plain media path). The suffix's
/// format is [`Sources::add_sequence`]'s rule (STRIASEQMORE `seq_format`), so a `.tif` pattern is refused by name there, not read as a file.
pub fn seq_pattern(path: &str) -> Option<(&str, usize, &str)> {
    let i = path.find('%')?;
    let rest = &path[i + 1..];
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let spec = &rest[..digits];
    if rest.as_bytes().get(digits) != Some(&b'd') || (!spec.is_empty() && !spec.starts_with('0')) {
        return None;
    }
    let width = if spec.is_empty() { 0 } else { spec.parse().ok()? };
    let suffix = &rest[digits + 1..];
    if suffix.contains('%') {
        return None;
    }
    Some((&path[..i], width, suffix))
}

impl Sources {
    /// STRIAIMPORTIMAGESEQUENCE: open the image sequence `pattern` ([`seq_pattern`]) as source `id` (whatever `id` held is
    /// forgotten). Refused by name (`RenderError::Demux`, `image sequence <pattern>: <why>`): no `%d` / `%0Nd`, a suffix other
    /// than `.png`, an unreadable directory, no file matching, a first file with no PNG header. Logs
    /// `[STRIA] :: nle seq reel=<id> frames=<first>..=<last> <w>x<h>`.
    pub fn add_sequence(&mut self, id: SourceId, pattern: &str) -> Result<(), RenderError> {
        use std::io::Read;
        let refuse = |why: String| RenderError::Demux(format!("image sequence {pattern}: {why}"));
        let (prefix, width, suffix) = seq_pattern(pattern).ok_or_else(|| refuse(String::from("no %d or %0Nd in the path")))?; let (suffix, rate) = seq_rate(suffix).map_err(refuse)?; let rate = rate.or_else(|| self.seq_doc_rate(id)); // STRIASEQRATEEDL (SR9053): the pattern's `@R` wins, else the document's rate (file tail); STRIASEQREPORT (SR943): a trailing `@<rate>` (file tail)
        if seq_format(suffix).is_none() { // STRIASEQMORE (SR978): the suffix names one of pixel_core's formats (file tail)
            return Err(refuse(String::from("only .png, .jpg, .jpeg, .gif, .bmp, .qoi or .webp frames (pixel_core's decoders)")));
        }
        let (dir, stem) = match prefix.rfind('/') {
            Some(k) => (&prefix[..=k], &prefix[k + 1..]),
            None => ("", prefix),
        };
        let names = dir_names(std::path::Path::new(if dir.is_empty() { "." } else { dir })).map_err(|e| refuse(format!("{e}")))?; // STRIASEQDIRNAMES (SR10171): the one folder walk, the face's too (file tail)
        let (mut first, mut last) = (u64::MAX, 0u64); let mut found = 0u64; // STRIASEQFACE (SR9088): the files that match (file tail)
        for name in names {
            let Some(n) = timeline_core::seq::number(stem, width, suffix, &name) else { continue }; (first, last) = (first.min(n), last.max(n)); found += 1; // STRIAKSEQ (SR9065): the name rule is timeline_core's, the Player's too; STRIASEQFACE (SR9088)
        }
        if first == u64::MAX {
            return Err(refuse(String::from("no file matches")));
        }
        let seq = Seq { prefix: String::from(prefix), width, suffix: String::from(suffix), first, last, w: 0, h: 0, files: 0, orient: 1, held: Default::default(), skipped: Default::default(), rate: seq_rate_tick(rate, self.tb).map_err(refuse)? }; // STRIASEQHOLESMORE (SR9159): nothing skipped yet; STRIASEQINFO (SR940): nothing kept yet; STRIASEQREPORT (SR943): the rate against the timeline's tick; STRIASEQMORE (SR978): a fractional rate folds into it (file tail)
        let p = seq.path(first);
        let mut head = Vec::new();
        std::fs::File::open(&p).and_then(|f| f.take(SEQ_HEAD).read_to_end(&mut head)).map_err(|e| refuse(format!("{p}: {e}")))?; // STRIASEQMORE (SR978): a head long enough for a JPEG's APP segments (file tail)
        let png = seq_format(suffix).is_some_and(|q| gneiss_pal::dsp::image::sniff(&head) == Some(q.0)); // STRIASEQMORE (SR978): the head is the suffix's format (file tail)
        let f = gneiss_pal::dsp::image::facts_of(&head).filter(|f| png && f.width > 0 && f.height > 0).ok_or_else(|| refuse(format!("{p}: not a {} header", seq_format(suffix).map_or("PNG", |q| q.1))))?; // STRIASEQMORE (SR978): named by the suffix's format
        log::info!("[STRIA] :: nle seq reel={} frames={}..={} {}x{}", id.0, first, last, f.width, f.height);
        self.media.retain(|(s, _)| *s != id);
        self.seqs.retain(|q| q.0 != id);
        if let Ok(mut v) = self.stand_in.lock() {
            v.retain(|s| *s != id);
        }
        self.seqs.push((id, Seq { w: f.width, h: f.height, files: found, ..seq }.upright(&p))); // STRIASEQFACE (SR9088): the count found (file tail); STRIASEQTHREE (SR9022): a JPEG reel's size taken upright (file tail)
        Ok(())
    }
    /// STRIAIMPORTIMAGESEQUENCE: source `id`'s sequence, when it is one.
    fn seq(&self, id: SourceId) -> Option<&Seq> {
        self.seqs.iter().find(|q| q.0 == id).map(|q| &q.1)
    }
}


/// STRIAIMPORTIMAGESEQUENCE: the frame of sequence source `src` at source tick `src_t` (`Ok(None)`: not a sequence): file
/// `first + src_t` read and decoded by `decode_png` as an RGBA `Frame`. The live decode run is dropped (parked), as the
/// title arm does, so the next media step opens by its seek. A tick past the last file is [`RenderError::Short`]; a hole
/// `image sequence reel=<id> frame <n> missing (<path>)`; a bad file [`RenderError::Decode`].
/// STRIARENDER (LEDGER SR1361): sequence `src`'s file number `n` read, decoded upright and kept, canvas `i` handed on (the
/// render core's pick chose `n` and `i`: `timeline_core::render` seq road). A missing file and a bad one by name.
fn seq_read_n(sources: &Sources, src: SourceId, n: u64, i: usize) -> Result<Frame, RenderError> {
    let q = sources.seq(src).ok_or(RenderError::NoSource(src))?;
    let path = q.path(n); let stamp = seq_stamp(&path); // STRIASEQTHREE (SR9022): the file's stamp before its read (file tail)
    let bytes = std::fs::read(&path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => RenderError::Demux(format!("image sequence reel={} frame {n} missing ({path})", src.0)),
        _ => RenderError::Demux(format!("image sequence reel={} frame {n} ({path}): {e}", src.0)),
    })?;
    let mut img = timeline_core::seq::decode_frames(&bytes, &timeline_core::seq::Budget::for_host()).map_err(|e| RenderError::Decode(format!("image sequence reel={} frame {n} ({path}): {e:?}", src.0)))?; // STRIAKSEQ (SR9065): timeline_core's upright decode, the Player's too; STRIASEQTHREE (SR9022): turned upright by its EXIF orientation (file tail); STRIASEQMORE (SR978): the sniffing decode, every format seq_format names
    Ok(q.keep(n, img.width, img.height, seq_canvases(img.frames.take(), img.rgba), i, 0, stamp)) // STRIASEQRATEEDL (SR9053): every canvas of an animated file kept, this tick's handed on (file tail); STRIASEQTHREE (SR9022): kept with its stamp (file tail)
}

// ---- STRIASEQINFO (LEDGER SR940): a sequence reel's line and its kept frame (named tail block) ----
/// STRIASEQINFO (LEDGER SR940): a sequence reel's ONE kept frame `(file number, w, h, RGBA)`, owned by its [`Seq`] (so keyed by
/// reel, then by number; a re-add drops it with the `Seq`). Locked for one take or one put, never across a read, a decode or
/// the RGBA copy.
type SeqHeld = std::sync::Mutex<SeqKept>; // STRIASEQTHREE (SR9022): a bounded set of kept frames, each with its file stamp (file tail)

impl Seq {
    /// STRIASEQINFO: the reel's person's line for [`Sources::summary`]: `seq <first>..=<last> <w>x<h>`.
    fn summary(&self, rate: SeqRate) -> String { // STRIASEQFACE (SR9088): the rate it names is the caller's (file tail)
        format!("seq {}..={} {}x{}{}{}", self.first, self.last, self.w, self.h, rate.map(seq_rate_text).unwrap_or_default(), seq_facts(self)) // STRIASEQFACE (SR9088): orientation and holes, off-default only (file tail); STRIASEQREPORT (SR943): ` @<rate>` only when set; STRIASEQMORE (SR978): ` @n/d` for a fractional one
    }
    /// STRIASEQINFO: the kept frame when it is file number `n` (a repaint of the same tick reads no file).
    fn held_frame(&self, n: u64, i: usize, pts_ns: i64) -> Option<Frame> { // STRIASEQRATEEDL (SR9053): `i` the canvas of an animated file (file tail)
        let st = seq_stamp(&self.path(n)); let (w, h, rgba) = self.held.lock().ok().and_then(|mut g| g.get(n, st))?; // STRIASEQTHREE (SR9022): the stat before the lock; a kept frame of a changed or removed file is not served (file tail)
        Some(Frame { width: w, height: h, pts_ns, pixels: gneiss_pal::dsp::video::Pixels::Rgba(seq_pick(&rgba, w, h, i)) }) // STRIASEQRATEEDL (SR9053): canvas `i`, the last held (file tail)
    }
    /// STRIASEQINFO: keep file number `n`'s decoded RGBA as the reel's one frame (the old one dropped) and hand it on as a `Frame`.
    fn keep(&self, n: u64, w: u32, h: u32, rgba: Vec<u8>, i: usize, pts_ns: i64, stamp: SeqStamp) -> Frame { // STRIASEQRATEEDL (SR9053): `rgba` every canvas back to back, `i` the one handed on (file tail); STRIASEQTHREE (SR9022): the stamp taken before the read (file tail)
        let kept = Arc::new(rgba.clone());
        if let Ok(mut g) = self.held.lock() {
            g.put(n, w, h, kept, stamp); // STRIASEQTHREE (SR9022): one of several kept frames (file tail)
        }
        Frame { width: w, height: h, pts_ns, pixels: gneiss_pal::dsp::video::Pixels::Rgba(seq_pick_vec(rgba, w, h, i)) } // STRIASEQRATEEDL (SR9053): canvas `i` (a still: its own bytes, no copy) (file tail)
    }
}

// ---- STRIAPROXYMEDIA (LEDGER SR882): a source's preview proxy (named tail block) ----
/// STRIAPROXYMEDIA (LEDGER SR882): why [`Sources::set_proxy`] refused a proxy. Each refusal by name; the face prints it
/// after `proxy: <reel>: `.
#[derive(Debug)]
pub enum ProxyError {
    /// The proxy's bytes did not open (or the original `id` is not a source: `RenderError::NoSource`).
    Open(RenderError),
    /// The proxy has no video stream.
    NoVideo,
    /// The proxy's video length (whole ticks) differs from the original's by more than one tick.
    Stale { proxy: i64, source: i64 },
}

impl std::fmt::Display for ProxyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProxyError::Open(e) => write!(f, "proxy open: {e}"),
            ProxyError::NoVideo => write!(f, "no video stream"),
            ProxyError::Stale { proxy, source } => write!(f, "stale (proxy {proxy} ticks, source {source})"),
        }
    }
}
impl std::error::Error for ProxyError {}

/// STRIAPROXYMEDIA (LEDGER SR882): a source may carry ONE attached proxy (a smaller encode of the same frames at the same
/// source times). [`render`] opens a video run on it only when its sink says [`RenderSink::proxy`] (the face's preview and
/// played still); an export's sink never does, so an export reads the original. The slot is `&self` behind a Mutex (the
/// face's `Arc<Sources>` is shared with a running export), locked for one find + clone or one push, never across a decode.
impl Sources {
    /// Attach `bytes` as source `id`'s proxy (replacing any earlier one). Refused by name: an unknown `id` or bytes that do not
    /// open ([`ProxyError::Open`]), no video stream ([`ProxyError::NoVideo`]), a video length off the original's by more
    /// than one tick ([`ProxyError::Stale`]).
    pub fn set_proxy(&self, id: SourceId, bytes: Vec<u8>) -> Result<(), ProxyError> {
        self.set_proxy_media(id, || Media::open(bytes)) // DEMUX-READ-SPANS (SR1427): the one body `set_proxy_file` shares
    }
    fn set_proxy_media(&self, id: SourceId, open: impl FnOnce() -> Result<Media, RenderError>) -> Result<(), ProxyError> {
        let source = self.video_ticks(id).ok_or(ProxyError::Open(RenderError::NoSource(id)))?;
        let m = open().map_err(ProxyError::Open)?;
        let proxy = self.media_video_ticks(&m).ok_or(ProxyError::NoVideo)?;
        if (proxy - source).abs() > 1 {
            return Err(ProxyError::Stale { proxy, source });
        }
        if let Ok(mut v) = self.proxy.lock() {
            v.retain(|(s, _)| *s != id);
            v.push((id, Arc::new(m)));
        }
        Ok(())
    }
    /// Source `id` has an attached proxy.
    pub fn has_proxy(&self, id: SourceId) -> bool {
        self.proxy.lock().map(|v| v.iter().any(|(s, _)| *s == id)).unwrap_or(false)
    }
    /// Source `id`'s video stream length in whole ticks (the span a proxy of it renders); `None` without a video stream.
    pub fn video_ticks(&self, id: SourceId) -> Option<i64> {
        self.media_video_ticks(self.get(id).ok()?)
    }
    /// The byte length of source `id`'s file as it was opened.
    pub fn byte_len(&self, id: SourceId) -> Option<u64> {
        let m = self.get(id).ok()?; if let Some(b) = &m.bare { return Some(b.file_bytes); } // FILEFACTS (SR1416): the bare file's own bytes
        Some(m.demux.file_len()) // DEMUX-READ-SPANS (SR1427)
    }
    /// `m`'s video track duration in whole ticks ([`SourceIndex::duration`]'s rounding, the video stream alone).
    fn media_video_ticks(&self, m: &Media) -> Option<i64> {
        let ns = gneiss_pal::dsp::demux::key::duration_ns(&m.demux, &[m.video?])?; // SOURCEINDEX-ONE (SR1401)
        Some(gneiss_pal::dsp::demux::key::whole_ticks(self.tb, ns))
    }
    /// The run [`vid_frame`] opens for `id`: its attached proxy when `want` (the sink's [`RenderSink::proxy`]) and one is
    /// attached, else `None` (the original through `get`).
    fn proxied(&self, id: SourceId, want: bool) -> Option<Arc<Media>> {
        if !want {
            return None;
        }
        self.proxy.lock().ok()?.iter().find(|(s, _)| *s == id).map(|(_, m)| Arc::clone(m))
    }
}

// STRIA-FILE-CAP (SR1530): the editor render in files by what each part is; every item reachable as before.
mod blocks;
mod engine;
mod road;
mod walk; // NOCUES-PLAYER (SR1535) / NOCUES-EDITOR (SR1536): the calls into demux_core::walk
pub use walk::{face_walk_tick, Walking, BATCH_WALK_LOADS, FACE_WALK_LOADS, WALK_REACH_NS};
pub use blocks::*;
pub use engine::*;
pub use road::*;

#[cfg(test)]
mod black_tests {
    /// SR10961: nothing stands where no size is known, or one that no picture of ours has.
    #[test]
    fn black_has_a_size_a_picture_may_have_or_is_not() {
        for size in [(0, 0), (0, 9), (9, 0), (u32::MAX, u32::MAX), (16_384, 16_384)] {
            assert!(super::black(size, false, 0).is_none(), "{size:?}");
        }
        assert!(super::black((33, 17), false, 7).is_some_and(|f| (f.width, f.height, f.pts_ns) == (33, 17, 7)));
    }
}
