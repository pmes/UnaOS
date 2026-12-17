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
}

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
            Reel::At(src) => Demuxer::open_indexed_at(src.clone(), o()),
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
        Ok(Media { demux, video, audio, v0, a0, sets: Default::default(), park: Default::default(), bare: None, live: None, table_fault: Default::default() })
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
}

impl Sources {
    pub fn new(tl: &Timeline) -> Sources {
        Sources { tb: tl.tb, media: Vec::new(), audio_rate: 0, applied: Vec::new(), stand_in: Default::default(), titles: Default::default(), seqs: Vec::new(), proxy: Default::default(), seq_doc: seq_doc_rates(tl), peak_paths: Vec::new(), bare_max_secs: BARE_MAX_SECS, peak_dir: None, seq_lost: Vec::new(), seq_base: Vec::new(), player_said: false } // STRIAIMPORTIMAGESEQUENCE (SR888): no sequence reel yet; STRIASEQRATEEDL (SR9053): the EDL's `* UNA SEQRATE` rates (file tail); STRIASEQPATH (SR9144): nothing lost yet; STRIASEQRELINKUNDO (SR9196): no relink yet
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
    pending: VecDeque<Frame>,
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
        Ok(Vid { origin, track_id: track.id, cursor, track: track.clone(), swap, stood_in: !dec.is_real(), park: m.park.clone(), dec, pending: VecDeque::new(), pending_real: VecDeque::new(), last_real: true, shown: None, busy_waits: false, busy: false, src, live: m.live.clone().map(|s| LiveRun::new(s, i, origin + key_ns)), done: false, proxied: false, planes: false })
    }
    fn pull(&mut self) -> Result<Option<Frame>, RenderError> {
        loop {
            if let Some(f) = self.pending.pop_front() {
                self.last_real = self.pending_real.pop_front().unwrap_or(true);
                return Ok(Some(f));
            }
            if self.done {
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
                    let d = self.swap.decode(&mut self.dec, &self.track, &p).map_err(|e| RenderError::Decode(e.to_string()))?;
                    self.stood_in |= d.swap == Some(Swap::ToStandIn);
                    let real = self.dec.is_real();
                    self.pending_real.extend(d.frames.iter().map(|_| real));
                    self.pending.extend(d.frames);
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
                None => {
                    self.done = true;
                    let (real, tail) = (self.dec.is_real(), self.dec.flush());
                    self.pending_real.extend(tail.iter().map(|_| real));
                    self.pending.extend(tail);
                }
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
                let (fw, fh, rgba) = rr.frame(&mut host, &s).map_err(from_core)?;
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
        let chapters = busy_again(|| gneiss_pal::dsp::demux::facts::chapters_at(&*src)).map_err(|e| RenderError::Demux(e.to_string()))?;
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
    let mut img = timeline_core::seq::decode(&bytes).map_err(|e| RenderError::Decode(format!("image sequence reel={} frame {n} ({path}): {e:?}", src.0)))?; // STRIAKSEQ (SR9065): timeline_core's upright decode, the Player's too; STRIASEQTHREE (SR9022): turned upright by its EXIF orientation (file tail); STRIASEQMORE (SR978): the sniffing decode, every format seq_format names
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

// ---- STRIAPOSITIONSCALE (LEDGER SR879): a placed clip's frame over the track below (named tail block) ----

// ---- STRIAPROXYOFF (LEDGER SR915): detach a source's proxy (named tail block) ----
impl Sources {
    /// Detach source `id`'s proxy (the preview reads the original again); false when none was attached. One retain under
    /// the slot's lock; a render already running keeps its own `Arc` of the proxy until its run ends.
    pub fn clear_proxy(&self, id: SourceId) -> bool {
        let Ok(mut v) = self.proxy.lock() else { return false };
        let before = v.len();
        v.retain(|(s, _)| *s != id);
        v.len() != before
    }
}

// ---- STRIABINSCROLL (LEDGER SR939): what a reel's media holds, for the bin's unused-reel lay (named tail block) ----
impl Sources {
    /// Whether source `id`'s opened media holds a stream of `kind` (its demux tracks at open); false for an id with no
    /// media. The bin (`nle_face`) reads it to lay a reel that sits on no track yet on a track of a kind it can feed.
    pub fn holds(&self, id: SourceId, kind: Kind) -> bool {
        self.get(id).is_ok_and(|m| m.stream(kind).is_some())
    }
}

// ---- STRIASEQREPORT (LEDGER SR943): a sequence reel's open line and its own rate (named tail block) ----
/// STRIASEQREPORT (LEDGER SR943): a sequence reel's own rate `(frames a second R, tick num, tick den)` (the timeline's tick is
/// `num / den` seconds, taken from `Sources.tb` at the add); `None` = one file per timeline tick (the default). Set once at the
/// add, immutable: no lock.
type SeqRate = timeline_core::seq::Rate; // STRIAKSEQRATE (SR9125): timeline_core's shape; STRIASEQMORE (SR978): (n, tick num, tick den * d, d) for a rate n/d

/// STRIASEQREPORT: split a trailing `@<rate>` off a sequence pattern's suffix (the part after its `%d` / `%0Nd`, so a `@` in a
/// directory name is untouched): `(suffix, Some(rate))`, `(suffix, None)` with no `@`. A rate that is not N, N/D or N.F frames
/// a second above 0 (`@0`, `@`, `@x`, `@-3`, `@1/0`; STRIASEQMORE SR978) is refused by name.
fn seq_rate(suffix: &str) -> Result<(&str, Option<(u64, u64)>), String> { // STRIASEQMORE (SR978): the rate as (n, d)
    let Some((head, r)) = suffix.rsplit_once('@') else { return Ok((suffix, None)) };
    match seq_rate_q(r) { // STRIASEQMORE (SR978): N, N/D or N.F (file tail)
        Some(q) => Ok((head, Some(q))),
        _ => Err(format!("rate \"{r}\" is not a frame rate above 0 (N, N/D or N.F)")),
    }
}

impl Seq {
    /// STRIASEQREPORT: the reel's [`OpenReport`] for [`Sources::open_report`]: `seq` set, so it prints `open=seq` alone (no
    /// demuxer: no index, no decode-time derivation, no edit list, no colour, no stand-in).
    fn report(&self) -> OpenReport {
        OpenReport { indexed: false, decode_time: DecodeTime::Presentation, edits: 0, applied: None, colour: None, stand_in: false, seq: true }
    }
    /// STRIASEQREPORT: the ticks `count` files last: `count` at one file per tick, else ceil(count * den / (R * num)), exact.
    fn ticks(&self, count: u64, rate: SeqRate) -> i64 { // STRIASEQFACE (SR9088): the rate a parameter (file tail)
        timeline_core::seq::ticks(count, rate) // STRIAKSEQRATE (SR9125): timeline_core's rule, the Player's too
    }
    /// STRIASEQREPORT: the file number shown at source tick `k`: `first + k` at one file per tick, else
    /// `first + floor(k * R * num / den)`, exact (`None` on overflow).
    fn file_at(&self, k: u64, rate: SeqRate) -> Option<u64> { // STRIASEQFACE (SR9088): the rate a parameter (file tail)
        timeline_core::seq::file_at(self.first, k, rate) // STRIAKSEQRATE (SR9125): timeline_core's rule, the Player's too
    }
}

// ---- STRIAGRADEMORE (LEDGER SR957): the grade on the source frame, before the fit (named tail block) ----
// NLE-GRADE-BARS: [`reel_rgba`] takes the step's clip grade and passes the source frame through SR869's [`graded`] BEFORE
// the size policy fits it, so a size switch's Letterbox bars (the FIELD fill painted after) are never graded; Fill / Stretch /
// Adopt get the graded source. Its two callers (the step's own frame and a transition's outgoing frame) pass
// `Timeline::grade_at`; an IDENTITY grade is no pass, so every ungraded render is byte-identical.

// ---- STRIALOUDNESSMORE (LEDGER SR961): the measure decodes no video (named tail block) ----
// STRIALOUDNESSMORE (SR961): `LoudnessSink` answers [`RenderSink::frame_wanted`] false for every video step (raising
// SR903's ticks-done count first), so [`render`] decodes, converts and letterboxes no frame for a loudness measure; its
// audio path (`mix_run` over its own `auds` slots) never reads the video state, so the PCM, and the LUFS, are unchanged.
// Every other sink keeps the default `true`. Owed: NLE-LOUDNESS-AUDIOONLY-NOSIZE (render's `NoSize` check, before the step
// loop, still refuses a measure whose video steps have no sized reel).
// ---- STRIAPROXYMORE (LEDGER SR979): an Adopt reel's proxy up-fits (named tail block) ----
// ---- STRIASEQMORE (LEDGER SR978): sequence formats, fractional rates, the title size (named tail block) ----
/// STRIASEQMORE (LEDGER SR978): the bytes [`Sources::add_sequence`] reads of a sequence's first file for its header: long enough
/// for a JPEG whose EXIF APP1 (up to 64 KiB) and ICC APP2 segments sit before the SOF that [`gneiss_pal::dsp::image::facts_of`]
/// walks to. One bounded read.
const SEQ_HEAD: u64 = 256 * 1024;

/// STRIASEQMORE: the ONE table of sequence frame formats: the pattern's suffix (case-insensitive) names the pixel_core format
/// its files must sniff as, and that format's name for the refusal (`<p>: not a <NAME> header`). `None`: not a sequence format
/// (TIFF / raw, SVG and everything else are refused at the suffix).
fn seq_format(suffix: &str) -> Option<(gneiss_pal::dsp::image::Format, &'static str)> {
    timeline_core::seq::format(suffix) // STRIAKSEQ (SR9065): the table is timeline_core's, the Player's too
}

/// STRIASEQMORE: a sequence rate's text as `(n, d)` frames a second, reduced: `N` (d 1), `N/D` (D above 0) or `N.F` (F one to
/// nine digits: N*10^k+F over 10^k). Digits only (no sign, no space); `None` for anything else or a rate of 0.
fn seq_rate_q(r: &str) -> Option<(u64, u64)> {
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let (n, d) = if let Some((a, b)) = r.split_once('/') {
        if !digits(a) || !digits(b) {
            return None;
        }
        (a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)
    } else if let Some((a, b)) = r.split_once('.') {
        if !digits(a) || !digits(b) || b.len() > 9 {
            return None;
        }
        let scale = 10u64.pow(b.len() as u32);
        (a.parse::<u64>().ok()?.checked_mul(scale)?.checked_add(b.parse::<u64>().ok()?)?, scale)
    } else {
        if !digits(r) {
            return None;
        }
        (r.parse::<u64>().ok()?, 1)
    };
    if n == 0 || d == 0 {
        return None;
    }
    let (mut x, mut y) = (n, d);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    Some((n / x, d / x))
}

/// STRIASEQMORE: the rate `(n, d)` against the timeline's tick `tb` as [`SeqRate`] `(n, num, den * d, d)`: the tick formulas of
/// `Seq::ticks` / `Seq::file_at` (R = n over a tick of num / (den * d)) stay SR943's. Refused by name when `den * d` overflows.
fn seq_rate_tick(rate: Option<(u64, u64)>, tb: Timebase) -> Result<SeqRate, String> {
    timeline_core::seq::rate_tick(rate, tb).map_err(|()| rate.map(|(n, d)| format!("rate {n}/{d} is too fine for the timeline's tick")).unwrap_or_default()) // STRIAKSEQRATE (SR9125): timeline_core's fold, the Player's too
}

/// STRIASEQMORE: the summary's rate text: ` @n` for a whole rate (SR943's text), ` @n/d` for a fractional one.
fn seq_rate_text(r: (u64, u64, u64, u64)) -> String {
    if r.3 == 1 { format!(" @{}", r.0) } else { format!(" @{}/{}", r.0, r.3) }

}
// ---- STRIALOUDNESSNEXT (LEDGER SR995): an audio-only measure under an empty video track; loudness range and true peak (named tail block) ----
// STRIALOUDNESSNEXT (SR995): `render`'s `NoSize` refusal (before the step loop) now asks the sink's `frame_wanted` for
// the first video step, so a sink that declines it (the loudness sink declines every frame, SR961) renders its audio
// under a video track holding only gaps; a sink that declined the first and wants a later frame with nothing sized is
// refused at that step (never a 0x0 frame). Every frame-taking sink (export, preview, the meters) is refused as before.
// The measure reads, off the one `Loudness` the sink fed, the integrated loudness, the EBU 3342 loudness range and the
// BS.1770 true peak (audio_core meter.rs); `loudness` / `loudness_watched` keep their LUFS-only answer.

/// STRIALOUDNESSNEXT (SR995): one measure's three readings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessReading {
    /// BS.1770 integrated loudness, LUFS.
    pub lufs: f64,
    /// EBU Tech 3342 loudness range, LU.
    pub range_lu: f64,
    /// BS.1770 true peak, dBTP.
    pub true_peak_db: f64,
}

/// STRIALOUDNESSNEXT (SR995): THE measure body: [`loudness_watched`]'s render through the PCM-only sink, read as all
/// three values; `None` when the range sent no PCM.
pub fn loudness_reading(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources, watch: Option<LoudnessWatch>) -> Result<Option<LoudnessReading>, RenderError> {
    let mut sink = LoudnessSink { l: None, watch };
    render(tl, range, sources, &mut sink)?;
    Ok(sink.l.map(|l| LoudnessReading { lufs: l.integrated(), range_lu: l.range_lu(), true_peak_db: l.true_peak_db() }))
}

// ---- STRIASEQTHREE (LEDGER SR9022): sequence cache span and staleness, upright frames (named tail block) ----
/// STRIASEQTHREE (LEDGER SR9022): a sequence file's stamp `(length, modified)` from one `std::fs::metadata` (no read); `None`
/// when the file is gone or its filesystem keeps no modified time (such a frame is never served from the cache).
type SeqStamp = Option<(u64, std::time::SystemTime)>;

/// STRIASEQTHREE: the stamp of the file at `path`, taken before its read and again before a kept frame is served.
fn seq_stamp(path: &str) -> SeqStamp {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// STRIASEQTHREE: at most this many kept frames per sequence reel (a short scrub back and forth reads no file).
#[cfg_attr(not(test), allow(dead_code))] const SEQ_KEPT: usize = timeline_core::seq::KEPT; // STRIAKSEQSOUND (SR9103): timeline_core's number
/// STRIASEQTHREE: at most this many bytes of kept RGBA per sequence reel (the newest frame is kept whatever its size).
#[cfg_attr(not(test), allow(dead_code))] const SEQ_KEPT_BYTES: usize = timeline_core::seq::KEPT_BYTES; // STRIAKSEQSOUND (SR9103): timeline_core's number, a `Kept`'s default cap

/// STRIASEQTHREE: a sequence reel's kept frames `(file number, w, h, RGBA, stamp)`, least recently used first; owned by its
/// [`Seq`] behind SR940's one Mutex (`SeqHeld`), locked for one `get` or one `put`, never across a stat, read or decode.
type SeqKept = timeline_core::seq::Kept<Vec<u8>, (u64, std::time::SystemTime)>; // STRIAKSEQSOUND (SR9103): the kept set and its count / byte / stamp rule are timeline_core's, the Player's too

impl Seq {
    /// STRIASEQTHREE: the reel with its size upright: a `.jpg` / `.jpeg` reel decodes its first file `p` whole (pixel_core's
    /// `decode` reads the EXIF orientation; its header reader does not) and an orientation 5..=8 swaps `w` and `h`. Any other
    /// format, or a first file that does not decode (its tick refuses it by name), keeps the header size.
    fn upright(self, p: &str) -> Seq {
        if seq_format(&self.suffix).map(|q| q.0) != Some(gneiss_pal::dsp::image::Format::Jpeg) {
            return self;
        }
        let o = std::fs::read(p).ok().and_then(|b| gneiss_pal::dsp::image::decode(&b).ok()).map_or(1, |i| i.orientation);
        if (5..=8).contains(&o) { Seq { w: self.h, h: self.w, orient: o, ..self } } else { Seq { orient: o, ..self } } // STRIASEQFACE (SR9088): the orientation kept for the summary
    }
}

#[cfg(test)]
mod striaseqthree_kept {
    use super::{Arc, SEQ_KEPT, SEQ_KEPT_BYTES, SeqKept, SeqStamp};

    fn st(len: u64) -> SeqStamp {
        Some((len, std::time::SystemTime::UNIX_EPOCH))
    }

    #[test]
    fn striaseqthree_kept_evicts_least_recent_by_count() {
        let mut k = SeqKept::default();
        for n in 0..SEQ_KEPT as u64 {
            k.put(n, 1, 1, Arc::new(vec![n as u8; 4]), st(n));
        }
        assert!(k.get(0, st(0)).is_some(), "file 0 is touched, so file 1 is now the least recent");
        k.put(99, 1, 1, Arc::new(vec![9; 4]), st(99));
        assert_eq!(k.0.len(), SEQ_KEPT);
        assert!(k.get(1, st(1)).is_none(), "the least recent went first");
        assert!(k.get(0, st(0)).is_some() && k.get(99, st(99)).is_some());
    }

    #[test]
    fn striaseqthree_kept_evicts_by_bytes_keeps_newest() {
        let mut k = SeqKept::default();
        let half = SEQ_KEPT_BYTES / 2 + 1;
        k.put(1, 1, 1, Arc::new(vec![0; half]), st(1));
        k.put(2, 1, 1, Arc::new(vec![0; half]), st(2));
        assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![2], "two halves overflow the budget: the older goes");
        k.put(3, 1, 1, Arc::new(vec![0; SEQ_KEPT_BYTES + 1]), st(3));
        assert_eq!(k.0.iter().map(|e| e.0).collect::<Vec<_>>(), vec![3], "the newest stays whatever its size");
    }

    #[test]
    fn striaseqthree_kept_stale_stamp_misses_and_drops() {
        let mut k = SeqKept::default();
        k.put(5, 2, 2, Arc::new(vec![7; 16]), st(10));
        assert!(k.get(5, st(11)).is_none(), "a rewritten file (other stamp) is not served");
        assert!(k.get(5, st(10)).is_none(), "and its stale frame was dropped");
        k.put(5, 2, 2, Arc::new(vec![7; 16]), st(10));
        assert!(k.get(5, None).is_none(), "a removed file (no stamp) is not served");
        k.put(6, 2, 2, Arc::new(vec![7; 16]), None);
        assert!(k.get(6, None).is_none(), "a frame kept without a stamp is never served");
    }
}

// ---- STRIANORMALIZETHREE (LEDGER SR9035): the peak at the rate the mix plays, through the one peak body (named tail block) ----

/// STRIANORMALIZETHREE (SR9035): SR963's [`peak_over`] body (moved here, not copied) with the converter's rate
/// `to * os`, `to` = `out_rate` (0: the source's own rate). The one `resample::Sinc` (the mix's own, as `Aud::take_at`
/// builds it) runs only when that rate differs from the source's, so `out_rate` 0 is SR963's `peak_over` exactly and
/// `out_rate` 0 with `os` 1 is SR878's sample peak exactly. The sample peak is always folded too and the larger kept, so
/// a normalize never lands above its target (a downsample can only lower the peak: conservative).
pub fn peak_at(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32, out_rate: u32, watch: Option<(&LoudnessWatch, u64)>) -> Result<Option<f32>, RenderError> { // STRIANORMALIZEPEAKCANCEL (SR9120): the optional watch and the ticks its range spans (file tail)
    let m = sources.get(id)?;
    let Some(i) = m.audio else { return Ok(None) };
    let ch = m.demux.tracks()[i].channels.max(1);
    let key = sources.keyframe_ns(id, Kind::Audio, ns.start.max(0)).ok_or(RenderError::NoStream(id, Kind::Audio))?;
    let mut a = Aud::open(m, id, key, ch)?;
    let rate = a.rate.max(1);
    let to = (if out_rate == 0 { rate } else { out_rate }).saturating_mul(os.max(1));
    let mut up = (to != rate).then(|| resample::Sinc::new(rate, to, ch as usize));
    let (s0, s1) = (samples(ns.start.max(0), rate), samples(ns.end.max(0), rate));
    let mut peak = 0.0f32;
    let mut at = s0;
    while at < s1 { if peak_watch(watch, at - s0, s1 - s0) { return Ok(Some(peak)); } // STRIANORMALIZEPEAKCANCEL (SR9120): the count, and a stop before the next chunk (file tail)
        let n = (rate as i64).min(s1 - at);
        a.fill(at + n, true)?;
        let pcm = a.drain(at, n);
        if pcm.is_empty() {
            break;
        }
        peak = pcm.iter().fold(peak, |m, &x| {
            let v = if x < 0.0 { -x } else { x };
            if v > m { v } else { m }
        });
        if let Some(s) = up.as_mut() {
            peak = peak.max(up_peak(s, ch as usize, &pcm, false));
        }
        at += n; peak_watch(watch, at - s0, s1 - s0); // STRIANORMALIZEPEAKCANCEL (SR9120): the count after the chunk (file tail)
    }
    if let Some(s) = up.as_mut() {
        peak = peak.max(up_peak(s, ch as usize, &[], true));
    }
    Ok(Some(peak))
}

/// STRIANORMALIZETHREE (SR9035): source `id`'s peak over `ns` at the rate the mix plays it ([`Sources::set_audio_rate`]'s
/// project rate, 0 = the source's own), `os` times oversampled: an overshoot the mix's resample builds is seen.
pub fn peak_mix(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32) -> Result<Option<f32>, RenderError> {
    peak_at(sources, id, ns, os, sources.audio_rate, None) // STRIANORMALIZEPEAKCANCEL (SR9120): no watch (file tail)
}
// ---- STRIAFREEZETHREE (LEDGER SR9029): the one title raster — lines and a style (named tail block) ----
// THE title raster (`title_still` and `title_still_cached` are its default-style calls). The text's LF-separated lines (a
// trailing CR dropped) are shaped at `h / 10 * (size / 10)` px (8 at least; the default size 10 is a factor of exactly 1.0,
// so the float is STRIATITLECLIP's), shrunk once so the widest line fits 90% of the width (STRIATITLECLIP's expression)
// and again so the block fits 90% of the height, stacked one line box apart around the frame's middle (one line: the
// baseline STRIATITLECLIP drew, by the same expression), each placed left (5% in), centred, or right (5% in), in the
// style's ink. So a one-line title at `TitleStyle::DEFAULT` is byte-identical to the still SR828 drew.

/// STRIAFREEZETHREE: `text` as a `w` x `h` RGBA still in `style` (see the block comment).
pub fn title_card(text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
    use text_host::line::{PixelOrder, TextStyle};
    let mut rgba = [0u8, 0, 0, 255].repeat(w as usize * h as usize);
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    let mut ts = TextStyle::new(&["sans"], (h as f32 / 10.0 * (style.size as f32 / 10.0)).max(8.0));
    let mut shaped: Vec<text_host::line::Line> = lines.iter().map(|l| ts.shape(l)).collect();
    let widest = |v: &[text_host::line::Line]| v.iter().map(|l| l.width).fold(0.0f32, f32::max);
    let room = w as f32 * 0.9;
    let wide = widest(&shaped);
    if wide > room {
        ts.size = (ts.size * room / wide).max(1.0);
        shaped = lines.iter().map(|l| ts.shape(l)).collect();
    }
    let block = |v: &[text_host::line::Line]| v.first().map_or(0.0, |l| l.height()) * v.len() as f32;
    let tall = block(&shaped);
    if tall > h as f32 * 0.9 {
        ts.size = (ts.size * h as f32 * 0.9 / tall).max(1.0);
        shaped = lines.iter().map(|l| ts.shape(l)).collect();
    }
    let Some(first) = shaped.first() else { return timeline_core::view::Still { width: w, height: h, rgba } };
    let (mid, step, n) = ((h as f32 + first.ascent - first.descent) / 2.0, first.height(), shaped.len());
    let ink = [style.ink[0], style.ink[1], style.ink[2], TITLE_INK[3]];
    for (i, line) in shaped.iter().enumerate() {
        let x = match style.align {
            timeline_core::TitleAlign::Left => (w as f32 * 0.05).round(),
            timeline_core::TitleAlign::Centre => ((w as f32 - line.width) / 2.0).round(),
            timeline_core::TitleAlign::Right => (w as f32 * 0.95 - line.width).round(),
        };
        let baseline = (mid - (n - 1) as f32 * step / 2.0 + i as f32 * step).round();
        line.paint(&mut rgba, w, h, w as usize * 4, PixelOrder::Rgba, x, baseline, ink, (0, w as i32));
    }
    timeline_core::view::Still { width: w, height: h, rgba }
}

impl Sources {
    /// STRIAFREEZETHREE: [`title_card`] once per `(text, w, h, style)`; a second ask returns the same `Arc`.
    pub fn title_card_cached(&self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> Arc<timeline_core::view::Still> {
        let hit = self.titles.lock().ok().and_then(|c| c.iter().find(|e| e.0 == text && e.1 == w && e.2 == h && e.4 == *style).map(|e| e.3.clone()));
        if let Some(s) = hit {
            return s;
        }
        let s = Arc::new(title_card(text, style, w, h));
        if let Ok(mut c) = self.titles.lock() {
            if c.len() >= TITLE_CACHE_MAX {
                c.remove(0);
            }
            c.push((String::from(text), w, h, s.clone(), *style));
        }
        s
    }
}
// ---- STRIAPANAUTOMATION (LEDGER SR9050): the pan factor ramped between a run's two edges (named tail block) ----



// ---- STRIANORMALIZELUFS (LEDGER SR9054): one clip's loudness through the one measure (named tail block) ----
// `normalize lufs` reads the selected clip ALONE at unity: a clone of the timeline with every other clip, every
// transition and every audio crossfade taken out, the export marks cleared, and the one clip put back on its own track
// at gain 0 (its fades kept: the clip as it plays at unity), measured over the clip's own ticks by SR995's
// `loudness_reading`, the one measure body. No timeline literal is built: the clone keeps every field.

/// STRIANORMALIZELUFS (SR9054): clip `idx` of track `track` alone at unity gain, and the ticks it covers; `None` when
/// there is no such clip.
pub fn clip_alone(tl: &Timeline, track: usize, idx: usize) -> Option<(Timeline, std::ops::Range<i64>)> {
    let c = *tl.tracks.get(track)?.clips.get(idx)?;
    let mut alone = tl.clone(); alone.tracks.clear(); for t in &tl.tracks { alone.add_track(t.kind); } // STRIANORMALIZELUFSMORE (SR9086): every track rebuilt through the one Track literal, so mute / solo / track gain are at their defaults (file tail)
    for t in alone.tracks.iter_mut() {
        t.clips.clear();
        t.transitions.clear();
    }
    alone.audio_xfades.clear();
    alone.marks = (None, None);
    alone.tracks[track].clips.push(timeline_core::Clip { gain_cdb: 0, ..c });
    Some((alone, c.at..c.end()))
}

/// STRIANORMALIZELUFS (SR9054): the integrated loudness, range and true peak of clip `idx` of track `track` alone at
/// unity ([`clip_alone`]) through [`loudness_reading`]; `Ok(None)` when there is no such clip or it sent no PCM.
pub fn loudness_clip(tl: &Timeline, track: usize, idx: usize, sources: &Sources, watch: Option<LoudnessWatch>) -> Result<Option<LoudnessReading>, RenderError> {
    let Some((alone, range)) = clip_alone(tl, track, idx) else { return Ok(None) };
    loudness_reading(&alone, range, sources, watch)
}
// ---- STRIASEQRATEEDL (LEDGER SR9053): the sequence rate in the document, animated files inside a sequence (named tail block) ----
/// STRIASEQRATEEDL (LEDGER SR9053): the document's sequence rates `(source, (n, d))`, from each source's `seq_rate`
/// (`* UNA SEQRATE`), recorded once by [`Sources::new`]; immutable after: no lock.
fn seq_doc_rates(tl: &Timeline) -> Vec<(SourceId, (u64, u64))> {
    tl.sources.iter().filter_map(|s| s.seq_rate.map(|r| (s.id, r))).collect()
}

impl Sources {
    /// STRIASEQRATEEDL: the rate the document gave source `id` (`None`: none), the one [`Sources::add_sequence`] takes when its
    /// pattern carries no `@R`.
    fn seq_doc_rate(&self, id: SourceId) -> Option<(u64, u64)> {
        self.seq_doc.iter().find(|q| q.0 == id).map(|q| q.1)
    }
    /// STRIASEQRATEEDL: `tl` with every SEQUENCE reel's `seq_rate` set to the rate it was opened at (`None` when it has none),
    /// other reels untouched: what a save writes, so a reopened EDL plays each sequence at its rate. A copy: the model the
    /// face's undo and dirty reading compare is left alone (a clean face opened with `@R` and no SEQRATE line still writes it).
    pub fn seq_rated(&self, tl: &Timeline) -> Timeline {
        let mut out = tl.clone();
        for s in out.sources.iter_mut() {
            if self.seq(s.id).is_some() && s.title.is_none() { // STRIASEQIMPORT (SR9122): never a title that took an undone import's id; STRIASEQFACE (SR9088): a sequence reel (its rate read below)
                s.seq_rate = self.seq_rate_in(tl, s.id).map(|r| (r.0, r.3)); s.seq_path = self.seq(s.id).map(Seq::pattern); s.seq_size = self.seq(s.id).map(|q| (q.w, q.h)); // STRIASEQRELINKUNDO (SR9196): the open frame size rides the SEQPATH line; STRIASEQPATH (SR9144): the opened pattern rides the save (file tail); STRIASEQFACE (SR9088): the effective rate (a face word's, else the open rate)
            }
        }
        out
    }
}


/// STRIASEQRATEEDL: a decoded file's canvases back to back: every composited frame of an animation (more than one), else
/// `first` (the still's own bytes, no copy).
fn seq_canvases(frames: Option<Vec<gneiss_pal::dsp::image::Frame>>, first: Vec<u8>) -> Vec<u8> {
    match frames {
        Some(v) if v.len() > 1 => v.into_iter().flat_map(|f| f.rgba).collect(),
        _ => first,
    }
}

/// STRIASEQRATEEDL: canvas `i` of `all` (`w` x `h` RGBA canvases back to back), the last one held past the end.
fn seq_pick(all: &[u8], w: u32, h: u32, i: usize) -> Vec<u8> {
    let size = w as usize * h as usize * 4;
    let count = if size == 0 { 1 } else { (all.len() / size).max(1) };
    if count == 1 {
        return all.to_vec();
    }
    let j = i.min(count - 1);
    all[j * size..(j + 1) * size].to_vec()
}

/// STRIASEQRATEEDL: [`seq_pick`] over an owned buffer: a single canvas is handed on as it is.
fn seq_pick_vec(all: Vec<u8>, w: u32, h: u32, i: usize) -> Vec<u8> {
    let size = w as usize * h as usize * 4;
    if size == 0 || all.len() <= size { all } else { seq_pick(&all, w, h, i) }
}
// ---- STRIASTACK (LEDGER SR9066): the stack under the mixed layer, composited through the one mix (named tail block) ----
// NLE-OPACITY-STACK. A step's `stack` (timeline_core `schedule::Step::stack`, bottom to top) lies under `vmix`'s source:
// the bottom layer's frame (or opaque black), each next layer put on at the `t` of the entry below it, then
// `vmix`'s own frame at the top stack entry's `t`; that composite is `vmix_frame`'s outgoing, which the step's own frame
// then goes over at `vmix.t`. Every layer decodes on its own run (`stack_runs[j]`) through `vid_frame` / `reel_rgba`, and
// every mix is timeline_core's ONE `vmix::mix_step`. An empty stack returns the frame untouched (byte-identical).

// ---- STRIASPEEDREVERSE (LEDGER SR9067): a reversed clip on the one render — the back cache and the reversed take (named tail block) ----
// The schedule names a reversed clip's source ticks DESCENDING and seeks only at its first step (timeline_core's `src_at`
// continuity). VIDEO: a continuing run (same source, no seek) whose target is behind the frame it last showed is served by
// `vid_back` from `Vid.back`, the last `BACK_CACHE` frames the run decoded up to its target; a miss re-opens the run at the
// keyframe at or before the target through THE `Vid::open` and decodes forward to it keeping the last `BACK_CACHE` (at worst
// one GOP decode per `BACK_CACHE` steps; the decoded frames count as `runup_frames`, the open as `seeks`). A forward run never
// fills the cache, so every forward render is unchanged; a forward step on a run with a cache drops the run and the normal
// road re-opens it. AUDIO: a reversed layer's run hears source ticks `lo = src_at(end - 1) ..= src_at(out_t)`; `take_reversed`
// re-opens the layer's slot at the keyframe at or before `lo`, reads the run's `n` samples FORWARD from `lo` through THE
// `take_rated` (the 1x copy or the rated Sinc: a clone of the run whose layer starts at `lo`) and reverses the frames.
// STRIAKREVERSE (SR9095): the back-cache rule, its size (`BACK_CACHE`) and the frame reversal are timeline_core's, the Player's too.
// ---- STRIANORMALIZELUFSMORE (LEDGER SR9086): clip_alone measures a clip on a fresh track (named tail block) ----
// `clip_alone` rebuilds every track through `Timeline::add_track` (the ONE `Track` literal) instead of clearing the clone's,
// so a per-track flag (SR837's mute / solo, SR864's track gain, SR9200's lock; all folded) is at its default: a clip on a muted
// track is measured as if unmuted (NLE-NORMALIZE-LUFS-MUTE), with no field named here. The old clear loop is a no-op.
// ---- STRIAWAVECACHEPREF (LEDGER SR9098): the per-user peak cache dir a read-only media dir falls back to (named tail block) ----
// SR9071 wrote `<media>.una-peaks` beside the media and dropped a failed write, so a read-only media dir cached nothing.
// A face that turns the cache on also names a per-user dir ([`Sources::note_peak_dir`], stria-view passes
// [`peak_user_dir`]): `peak_file_write` writes there when the beside write fails, and `peak_file_read` tries the beside
// file then the dir file (the first that parses wins, so a stale beside file does not shadow the dir copy). The dir file
// is `<dir>/<FNV-1a 64 of the media path bytes, 16 hex>.una-peaks`, stamped like the beside file (media size, mtime).
// No dir noted: exactly SR9071. The library reads no environment (the caller passes `$XDG_CACHE_HOME` / `$HOME`). No
// lock: filled before the face's `Arc` wraps `Sources`, read-only after (as `peak_paths`). Owed:
// NLE-WAVEFORM-CACHE-PRUNE (the dir is never pruned).

impl Sources {
    /// STRIAWAVECACHEPREF (SR9098): a beside-the-media write that fails falls back to `dir` from now on (`None`: no fallback).
    pub fn note_peak_dir(&mut self, dir: Option<std::path::PathBuf>) {
        self.peak_dir = dir;
    }
    /// STRIAWAVECACHEPREF (SR9098): the per-user cache file for the beside file `beside` (`<media>.una-peaks`): keyed by
    /// the hash of the media path (`beside` less its `.una-peaks` extension). `None`: no dir noted.
    fn peak_dir_file(&self, beside: &std::path::Path) -> Option<std::path::PathBuf> {
        let dir = self.peak_dir.as_ref()?;
        let media = beside.with_extension("");
        Some(dir.join(format!("{:016x}.una-peaks", peak_path_hash(media.as_os_str().as_encoded_bytes()))))
    }
}

/// STRIAWAVECACHEPREF (SR9098): the per-user peak cache dir: `<xdg_cache>/unaos/stria/peaks`, else
/// `<home>/.cache/unaos/stria/peaks` (aether `media::cache_dir`'s shape); an empty value counts as unset; neither: `None`.
pub fn peak_user_dir(xdg_cache: Option<std::ffi::OsString>, home: Option<std::ffi::OsString>) -> Option<std::path::PathBuf> {
    let base = match (xdg_cache.filter(|x| !x.is_empty()), home.filter(|h| !h.is_empty())) {
        (Some(x), _) => std::path::PathBuf::from(x),
        (None, Some(h)) => std::path::PathBuf::from(h).join(".cache"),
        (None, None) => return None,
    };
    Some(base.join("unaos").join("stria").join("peaks"))
}

/// STRIAWAVECACHEPREF (SR9098): FNV-1a 64 over `bytes` (the cache file's name for a media path).
pub fn peak_path_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

// ---- STRIASEQFACE (LEDGER SR9088): the face's rate word, the effective rate, the summary's orientation and holes (named tail block) ----
// A sequence reel's rate is fixed on its `Seq` at the add (the pattern's `@R`, else the document's `* UNA SEQRATE`), and
// `Sources` is shared with a running export, so a word cannot change it there: the face commits the MODEL's `seq_rate` (and
// the reel's `duration`) and every rule that maps ticks to files reads ONE effective rate, [`Sources::seq_rate_in`]: the open
// rate while the model still says what the document said at open, else the model's. Undo back to the document's rate shows
// the open rate again. The summary names the first JPEG's EXIF orientation and a hole count, only when off-default.

/// STRIASEQFACE (SR9088): the rates the bare `seqrate` word steps through (frames a second), the next above the reel's
/// effective rate (one file per tick counts as the timeline's rate), wrapping to the first.
pub const SEQ_FACE_RATES: [u64; 7] = timeline_core::seq::LADDER; // STRIAKSEQRATEFACE (SR9151): timeline_core's ladder, the Player's too

impl Sources {
    /// STRIASEQFACE: sequence source `id`'s effective rate against `tl`: the open rate (`Seq.rate`) while the model's
    /// `seq_rate` equals the document's at open ([`Sources::seq_doc_rate`]), else the model's folded on `tl`'s tick (the
    /// open rate when it cannot fold). `None` for a reel that is no sequence, or one file per tick.
    fn seq_rate_in(&self, tl: &Timeline, id: SourceId) -> SeqRate {
        let q = self.seq(id)?;
        let m = tl.source(id).and_then(|s| s.seq_rate);
        if m == self.seq_doc_rate(id) {
            return q.rate;
        }
        seq_rate_tick(m, tl.tb).unwrap_or(q.rate)
    }
    /// STRIASEQFACE: [`Sources::summary`] with a sequence reel's rate the effective one against `tl` (the face's message row).
    pub fn summary_in(&self, tl: &Timeline, id: SourceId) -> Option<String> {
        if tl.source(id).is_some_and(|s| s.title.is_some()) { return None; } match self.seq(id) { // STRIASEQIMPORT (SR9122): a title has no reel line, even on an undone import's id
            Some(q) => Some(format!("{}{}{}", q.summary(self.seq_rate_in(tl, id)), seq_holes_fact(tl, id), seq_skipped_fact(tl, id, q))), // STRIASEQHOLESMORE (SR9159): ` skipped <n>,...` under hold (file tail); STRIASEQHOLES (SR9137): ` holes hold` under hold (file tail)
            None => self.summary(id),
        }
    }
    /// STRIASEQFACE: the `seqrate [<rate>]` word on sequence source `id`: `Ok(Some((rate, duration)))` the reduced rate and
    /// the reel's length in ticks at it (what `EditorState::set_seq_rate` commits), `Ok(None)` when the reel already plays at
    /// that rate. `arg` is N, N/D or N.F (SR943's parser and refusal text); `None` steps to the next [`SEQ_FACE_RATES`] entry.
    /// Refused by name: `not an image sequence`; a rate the document gave but the open `@R` overrides (the effective-rate rule
    /// cannot tell it from the document's); a rate too fine for the tick.
    pub fn seq_rerate(&self, tl: &Timeline, id: SourceId, arg: Option<&str>) -> Result<Option<((u64, u64), i64)>, String> {
        let q = self.seq(id).ok_or_else(|| String::from("not an image sequence"))?;
        let now = self.seq_rate_in(tl, id).map(|r| (r.0, r.3));
        let want = match arg {
            Some(a) => {
                let s = format!("@{a}");
                let (_, r) = seq_rate(&s)?;
                Some(r.ok_or_else(|| format!("rate \"{a}\" is not a frame rate above 0 (N, N/D or N.F)"))?)
            }
            None => None, // STRIAKSEQRATEFACE (SR9151): the bare word: timeline_core `seq::rerate` steps the ladder
        };
        let Some((want, dur)) = timeline_core::seq::rerate(now, want, q.last - q.first + 1, tl.tb).map_err(|()| seq_rate_tick(want, tl.tb).err().unwrap_or_default())? else { return Ok(None) }; // STRIAKSEQRATEFACE (SR9151): the rate and the length at it, the rule the kernel Player's `@` calls too
        if self.seq_doc_rate(id) == Some(want) && q.rate.map(|r| (r.0, r.3)) != Some(want) {
            let txt = if want.1 == 1 { format!("{}", want.0) } else { format!("{}/{}", want.0, want.1) };
            return Err(format!("{txt} is the document's rate; the open{} holds", q.rate.map(seq_rate_text).unwrap_or_default()));
        }
        Ok(Some((want, dur)))
    }
}

/// STRIASEQFACE: the [`SourceIndex`] [`render`]'s schedule reads: a sequence reel lasts its files at the effective rate
/// against the timeline being rendered (a reel the face lengthened keeps its clips); every other answer is [`Sources`]'s.
struct SeqRated<'a>(&'a Sources, &'a Timeline);

impl SourceIndex for SeqRated<'_> {
    fn duration(&self, src: SourceId) -> Option<i64> {
        match self.0.seq(src) {
            Some(q) => Some(q.ticks(q.last - q.first + 1, self.0.seq_rate_in(self.1, src))),
            None => self.0.duration(src),
        }
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        self.0.keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        self.0.picture_times(src, from_ns, to_ns) // LONGPLAY (SR1451): a sequence states none (Sources' answer)
    }
}

/// STRIASEQFACE: the summary's facts past the size and rate: ` orient <o>` for a first JPEG whose EXIF orientation is not 1,
/// ` <found> of <range> files` when numbers between the first and the last have no file; empty by default.
fn seq_facts(q: &Seq) -> String {
    let mut s = String::new();
    if q.orient != 1 {
        s.push_str(&format!(" orient {}", q.orient));
    }
    let range = q.last - q.first + 1;
    if q.files < range {
        s.push_str(&format!(" {} of {range} files", q.files));
    }
    s
}
// ---- STRIAWAVECACHEPRUNE (LEDGER SR9123): the per-user peak dir pruned least-recently-used to a byte budget (named tail block) ----
// SR9098's per-user dir was written by `peak_file_write`'s fallback and never pruned. A face that turns the cache on calls
// [`prune_peak_dir`] ONCE at start (stria-view `load`, with [`peak_user_dir`] and [`PEAK_DIR_BUDGET`]): it lists ONLY the
// regular `*.una-peaks` files directly in that dir (no symlink followed, no recursion, nothing beside the media), and the
// pure [`peak_prune_pick`] chooses the least recently used to delete until the rest fit the budget. The LRU clock is the
// dir file's mtime: `peak_file_write` sets it, and a dir-file hit sets it to now ([`Sources::peak_dir_touch`]); the
// cache stamp is the MEDIA's size / mtime inside the file, so a touch never invalidates it. No lock: the prune runs before
// the face wraps `Sources`; a file pruned under a racing reader is a miss (rescan). gneiss_pal api/http.rs `DiskCache` is
// the shape (mtime = last use, touch on hit). Owed: NLE-WAVEFORM-CACHE-BUDGET-PREF (the budget is this constant).

/// STRIAWAVECACHEPRUNE (SR9123): the per-user peak dir's byte budget (64 MiB).
pub const PEAK_DIR_BUDGET: u64 = 64 << 20;

/// STRIAWAVECACHEPRUNE (SR9123): the files to delete from a listing `files[i] = (bytes, last_use)` so the kept total is
/// at most `budget`: least recently used first (ties: the lower index first). Within budget: none.
pub fn peak_prune_pick(files: &[(u64, u64)], budget: u64) -> Vec<usize> {
    let mut total: u64 = files.iter().map(|f| f.0).sum();
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|&i| (files[i].1, i));
    let mut out = Vec::new();
    for i in order {
        if total <= budget {
            break;
        }
        total -= files[i].0;
        out.push(i);
    }
    out
}

/// STRIAWAVECACHEPRUNE (SR9123): prune `dir` to `budget` bytes, least recently used first; returns the files removed. Only
/// regular files named `*.una-peaks` directly in `dir` are listed (a symlink, a subdirectory or any other name is left
/// alone; nothing is recursed into). A missing or unreadable dir: 0.
pub fn prune_peak_dir(dir: &std::path::Path, budget: u64) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut list: Vec<(std::path::PathBuf, u64, u64)> = Vec::new();
    for ent in rd.flatten() {
        // `DirEntry::file_type` does not follow a symlink: a link (to a file or not) is not a regular file here.
        if !ent.file_type().is_ok_and(|t| t.is_file()) || !ent.file_name().as_encoded_bytes().ends_with(b".una-peaks") {
            continue;
        }
        let Ok(md) = ent.metadata() else { continue };
        let used = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
        list.push((ent.path(), md.len(), used));
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let sizes: Vec<(u64, u64)> = list.iter().map(|f| (f.1, f.2)).collect();
    let (mut removed, mut kept) = (0, sizes.iter().map(|f| f.0).sum::<u64>());
    for i in peak_prune_pick(&sizes, budget) {
        match std::fs::remove_file(&list[i].0) {
            Ok(()) => {
                removed += 1;
                kept -= sizes[i].0;
            }
            Err(e) => log::debug!("[nle] peak dir prune {}: {e}", list[i].0.display()),
        }
    }
    log::debug!("[nle] peak dir pruned {removed} files {kept} bytes kept");
    removed
}

impl Sources {
    /// STRIAWAVECACHEPRUNE (SR9123): a hit on `file` in the per-user dir is a use: its mtime becomes now (errors ignored).
    /// A file anywhere else (the beside-the-media file) is never touched.
    fn peak_dir_touch(&self, file: &std::path::Path) {
        if self.peak_dir.is_none() || file.parent() != self.peak_dir.as_deref() {
            return;
        }
        if let Ok(f) = std::fs::File::options().write(true).open(file) {
            let _ = f.set_modified(std::time::SystemTime::now());
        }
    }
}


// ---- STRIANORMALIZEPEAKCANCEL (LEDGER SR9120): the peak scan's stop and progress through SR903's watch (named tail block) ----
// `peak_at` (the one peak body) takes ONE optional `(watch, span)`: before each one-second chunk it raises the watch's
// `done` to the share of `span` ticks measured so far (the same tick count SR903's loudness sink raises, so the face's
// SR9086 `LufsRun::done` reads it unchanged) and returns the partial peak once `cancel` is set (the face names that
// run cancelled by its own flag, the timeline unmoved). `None` is the unwatched peak exactly.

/// STRIANORMALIZEPEAKCANCEL (SR9120): raise `watch`'s ticks-done count to `done / total` of its span (monotonic, clamped
/// to the span) and answer true once its cancel flag is set; false (and nothing counted) with no watch.
pub fn peak_watch(watch: Option<(&LoudnessWatch, u64)>, done: i64, total: i64) -> bool {
    let Some((w, span)) = watch else { return false };
    let ticks = if total <= 0 { span } else { ((done.clamp(0, total) as u128 * span as u128) / total as u128) as u64 };
    w.done.fetch_max(ticks, std::sync::atomic::Ordering::Relaxed);
    w.cancel.load(std::sync::atomic::Ordering::Relaxed)
}

/// STRIANORMALIZEPEAKCANCEL (SR9120): SR9035's [`peak_mix`] with the optional watch over `span` ticks ([`peak_watch`]).
pub fn peak_mix_watched(sources: &Sources, id: SourceId, ns: std::ops::Range<i64>, os: u32, watch: Option<(&LoudnessWatch, u64)>) -> Result<Option<f32>, RenderError> {
    peak_at(sources, id, ns, os, sources.audio_rate, watch)
}
// ---- STRIASEQIMPORT (LEDGER SR9122): what the face's `seq` word commits for a reel it opened (named tail block) ----
impl Sources {
    /// STRIASEQIMPORT: sequence source `id`'s open rate reduced `(n, d)` frames a second (`None`: one file per tick) and its
    /// length in ticks at it ([`Seq::len`]): the `seq_rate` and `duration` the face's `seq` word commits through
    /// `EditorState::add_reel`, so the effective rate ([`Sources::seq_rate_in`]) is the open one and the save writes it.
    /// `None` for a reel that is no sequence.
    pub fn seq_added(&self, id: SourceId) -> Option<(Option<(u64, u64)>, i64)> {
        let q = self.seq(id)?;
        Some((q.rate.map(|r| (r.0, r.3)), q.len()))
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): a sequence reel plays through its holes under hold (named tail block) ----
// A sequence reel's hole policy is the MODEL's (`Source::seq_holes`, `* UNA SEQHOLES`), since `Sources` is shared and
// immutable. Under hold, [`seq_frame`]'s pick shows the nearest present file at or below a missing number (a stat walk at
// the pick: a file removed after open counts as missing); the kept-frame cache, `frame_in` and `seq_pick` serve it as they
// serve any file, so an animated file holds its last canvas. Refuse (the default) leaves the pick as it was: the read names
// the missing file.

impl Seq {
    /// STRIASEQHOLES (SR9137): file number `n` as the pick shows it: `n` itself under refuse; under hold the nearest number
    /// at or below `n` (down to `first`) whose file is usable, else the nearest above it (up to `last`; STRIASEQHOLESMORE SR9159), else `n` (its read then refuses it by name).
    fn present(&self, n: u64, hold: bool) -> u64 {
        if !hold {
            return n;
        }
        timeline_core::seq::hold_pick(n, self.first, self.last, true, |m| self.usable(m)) // STRIASEQHOLESLIFT (SR9875): THE walk is timeline_core's, the Player's too (file tail); STRIASEQHOLESMORE (SR9159): down, then up, over usable files (file tail)
    }
}

/// STRIASEQHOLES: the reel line's policy token: ` holes hold` when `tl` holds source `id`'s holes, else empty (the default).
fn seq_holes_fact(tl: &Timeline, id: SourceId) -> &'static str {
    if tl.source(id).is_some_and(|s| s.seq_holes) { " holes hold" } else { "" }
}

impl Sources {
    /// STRIASEQHOLES: `true` when source `id` is an image sequence (the face's `seq-holes` word refuses any other reel).
    pub(crate) fn is_seq(&self, id: SourceId) -> bool {
        self.seq(id).is_some()
    }
}
// ---- STRIAKOPACITYRUNLINE (LEDGER SR9155): a kept opaque tick shows the top reel alone (named tail block) ----
// NLE-OPACITY-RUN-FIT. SR9135 keeps the lower run open through a keyed clip's opaque stretch with a full-weight mix whose
// picture is the top clip's own; `reel_fit` read any mix as "not alone", so an Adopt reel letterboxed there. The step's
// mix is named by timeline_core's ONE `schedule::mix_for` (the kernel Player's `mix_what` reads it too).

// ---- STRIASEQPATH (LEDGER SR9144): the sequence pattern in the document, a reopen with no --src (named tail block) ----
// A sequence reel's pattern rides the EDL as `* UNA SEQPATH <reel> "<pattern>"` (timeline_core `Source::seq_path`): the
// save copy ([`Sources::seq_rated`]) writes the pattern the reel was opened at (a `--src` or the face's `seq` word alike),
// absolute and without its `@R` (SEQRATE carries the rate); a loader with no `--src` for the reel opens it from there
// through THE one open road ([`Sources::add_sequence`]). A pattern that fails to open is a named refusal kept in
// `seq_lost` (the face's message row at `Face::new`); the document still loads and the reel stays empty.

impl Seq {
    /// STRIASEQPATH: the pattern this reel was opened at (`%d` or `%0Nd`, no `@R`), absolute: a relative prefix is joined
    /// onto the current directory, the one the open read it against.
    fn pattern(&self) -> String {
        let spec = if self.width == 0 { String::from("%d") } else { format!("%0{}d", self.width) };
        let prefix = if self.prefix.starts_with('/') {
            self.prefix.clone()
        } else {
            std::env::current_dir().map(|d| format!("{}/{}", d.display(), self.prefix)).unwrap_or_else(|_| self.prefix.clone())
        };
        format!("{prefix}{spec}{}", self.suffix)
    }
}

impl Sources {
    /// STRIASEQPATH: open source `s` from the document's pattern (`* UNA SEQPATH`) through [`Sources::add_sequence`]:
    /// `None` when the document names none; `Some(true)` opened; `Some(false)` refused, the refusal `<reel>: <why>` kept for
    /// [`Sources::seq_lost`] and the reel left empty (the document still loads); files whose frame size is not the
    /// document's `seq_size` are refused too ([`Sources::seq_doc_size`], STRIASEQSIZELOAD SR9953).
    pub fn add_doc_sequence(&mut self, s: &timeline_core::Source) -> Option<bool> {
        let p = s.seq_path.clone()?;
        match self.add_sequence(s.id, &p).map_err(|e| e.to_string()).and_then(|()| self.seq_doc_size(s)) { // STRIASEQSIZELOAD (SR9953): the opened files against the document's size (file tail)
            Ok(()) => Some(true),
            Err(e) => {
                log::warn!("[STRIA] :: nle seq reel={} lost: {e}", s.reel);
                self.seq_lost.push(format!("{}: {e}", s.reel));
                Some(false)
            }
        }
    }
    /// STRIASEQPATH: the document's sequence patterns that failed to open, joined `; ` (`None`: none).
    pub fn seq_lost(&self) -> Option<String> {
        (!self.seq_lost.is_empty()).then(|| self.seq_lost.join("; "))
    }
}

// ---- STRIASEQHOLESMORE (LEDGER SR9159): a hold walks past a head hole and an unreadable file (named tail block) ----
// Under hold, [`Seq::present`] walks down from a missing number and then UP (a hole at the reel's head shows the next present
// file), over USABLE files only: a file that would not read or decode is recorded on its [`Seq`] (`skipped`, with its stamp)
// by [`seq_frame_hold`], which picks again, bounded by [`SEQ_HOLD_TRIES`]. The reel line names the skipped numbers once
// (` skipped <n>,...`); one log line per file. Refuse (the default) is [`seq_frame`] as it was: both refused by name. A
// skipped file whose stamp changes is tried again. Kernel: no line (the Player opens no sequence).

/// STRIASEQHOLESMORE (LEDGER SR9159): a sequence reel's files a hold found unreadable `(file number, stamp at the failure)`,
/// owned by its [`Seq`] (dropped with it on a re-add), at most [`SEQ_SKIPPED`], oldest dropped. Locked for one lookup or one
/// insert, never across a stat, read or decode.
type SeqSkipped = std::sync::Mutex<Vec<(u64, SeqStamp)>>;

/// STRIASEQHOLESMORE: at most this many skipped files recorded per sequence reel.
const SEQ_SKIPPED: usize = 16;
/// STRIASEQHOLESMORE: at most this many unreadable files one frame pick walks past before it refuses.
#[allow(dead_code)] const SEQ_HOLD_TRIES: usize = timeline_core::seq::HOLD_TRIES; // STRIASEQHOLESLIFT (SR9875): the bound is timeline_core's, the Player's too (`seq::hold_next` applies it; the name stays for the docs and the fold)



impl Seq {
    /// STRIASEQHOLESMORE: file number `m` exists and is not recorded skipped at its current stamp.
    fn usable(&self, m: u64) -> bool {
        let p = self.path(m);
        if std::fs::metadata(&p).is_err() {
            return false;
        }
        !self.skipped_at(m) // STRIASEQHOLESLIFT (SR9875): the one recorded test (file tail)
    }
    /// STRIASEQHOLESMORE: record file number `n` (reel `src`) as skipped at its current stamp after failure `e`; `true` when newly
    /// recorded (logged once), `false` when it already was (no progress).
    fn skip(&self, src: SourceId, n: u64, e: &RenderError) -> bool {
        let path = self.path(n);
        let st = seq_stamp(&path);
        let Ok(mut g) = self.skipped.lock() else { return false };
        if g.contains(&(n, st)) {
            return false;
        }
        g.retain(|x| x.0 != n);
        if g.len() >= SEQ_SKIPPED {
            g.remove(0);
        }
        g.push((n, st));
        drop(g);
        log::warn!("[STRIA] :: nle seq reel={} frame {n} skipped under hold ({path}): {e}", src.0);
        true
    }
}

/// STRIASEQHOLESMORE: the reel line's skipped token: ` skipped <n>[,<n>...]` (ascending, each once) when `tl` holds source `id`'s
/// holes and reel `q` has skipped a file, else empty (the default).
fn seq_skipped_fact(tl: &Timeline, id: SourceId, q: &Seq) -> String {
    if !tl.source(id).is_some_and(|s| s.seq_holes) {
        return String::new();
    }
    let mut v: Vec<u64> = q.skipped.lock().map(|g| g.iter().map(|x| x.0).collect()).unwrap_or_default();
    v.sort_unstable();
    v.dedup();
    if v.is_empty() {
        return String::new();
    }
    format!(" skipped {}", v.iter().map(u64::to_string).collect::<Vec<_>>().join(","))
}

// ---- STRIASEQSKIPFACE (LEDGER SR9178): seq-retry clears the skip record; the strip's hole ticks (named tail block) ----
// [`Sources::seq_retry`] clears a reel's SR9159 skip record so its files are tried again (the face's `seq-retry` word: a view
// word, no undo step, not dirty). [`Sources::seq_hole_ticks`] lists the visible ticks of every sequence clip under hold whose
// OWN file ([`Seq::own_file`], the same pick the render reads) is missing or skipped ([`Seq::usable`]); the face hands them to
// timeline_core's `view::paint_tick_marks`. A refuse reel or no sequence lists nothing (no stat): every golden unchanged.
// Fold line: the tick-to-source map `c.src_in + (t - c.at)` becomes `Clip::src_at` when SR829 lands. Kernel: no line.

impl Seq {
    /// STRIASEQSKIPFACE (LEDGER SR9178): the file number source tick `src_t` names at rate `r` before any hole policy
    /// (`None` before the reel or past its last file). THE own-file pick [`seq_file`] and [`Sources::seq_hole_ticks`] read.
    fn own_file(&self, src_t: i64, r: SeqRate) -> Option<u64> {
        u64::try_from(src_t).ok().and_then(|k| self.file_at(k, r)).filter(|&n| n <= self.last)
    }
}

impl Sources {
    /// STRIASEQSKIPFACE (LEDGER SR9178): clear sequence reel `id`'s skipped record (its files are tried again on the next
    /// pick); how many entries it held (0: none, or not a sequence). The record's own lock, held for the clear only.
    pub fn seq_retry(&self, id: SourceId) -> usize {
        let Some(q) = self.seq(id) else { return 0 };
        q.skipped.lock().map(|mut g| { let n = g.len(); g.clear(); n }).unwrap_or(0)
    }
    /// STRIASEQSKIPFACE (LEDGER SR9178): `(track row, timeline tick)` for each tick in `ticks` of a clip whose source is a
    /// sequence under hold and whose own file is missing or skipped; consecutive ticks of one file stat once. Empty when no
    /// sequence reel holds (no stat at all).
    pub fn seq_hole_ticks(&self, tl: &Timeline, ticks: std::ops::Range<i64>) -> Vec<(usize, i64, timeline_core::view::TickMark)> { // STRIASEQHOLESALL (SR9194): each tick with its kind (file tail)
        let mut out = Vec::new();
        for (row, tr) in tl.tracks.iter().enumerate() {
            for c in &tr.clips {
                let Some(q) = self.seq(c.src).filter(|_| tl.source(c.src).is_some_and(|s| s.seq_holes)) else { continue };
                let r = self.seq_rate_in(tl, c.src);
                let mut last: Option<(u64, Option<timeline_core::view::TickMark>)> = None; let mut serve: Option<Option<u64>> = None; // STRIASEQHOLESUPFAIL (SR9858): `Some(None)` once the walk found no usable file; STRIASEQHOLESALL (SR9194): the kind per file and the file the last hold pick showed (file tail)
                for t in c.at.max(ticks.start)..c.end().min(ticks.end) {
                    let Some(n) = q.own_file(c.src_in + (t - c.at), r) else { continue };
                    let hole = match last {
                        Some((m, h)) if m == n => h,
                        _ => q.tick_mark(n, &mut serve), // STRIASEQHOLESALL (SR9194): the kind from the one usable test and the one hold pick (file tail)
                    };
                    last = Some((n, hole));
                    if let Some(k) = hole { // STRIASEQHOLESALL (SR9194): a marked tick's kind (file tail)
                        out.push((row, t, k)); // STRIASEQHOLESALL (SR9194): the tick with its kind (file tail)
                    }
                }
            }
        }
        out
    }
}
// ---- STRIASEQRELINK (LEDGER SR9174): repoint a sequence reel, a pattern relative to the document (named tail block) ----
// `seq-relink` reopens a lost or moved sequence reel at a new pattern through THE one open road ([`Sources::add_sequence`])
// and keeps the old reel when the new files differ from the model ([`Sources::seq_relink`]). ONE path rule
// ([`seq_doc_rel_path`]) writes a pattern under the document's folder relative to it ([`seq_doc_rel`], the save) and the
// loaders read a relative one back against that folder ([`seq_doc_resolve`]), so a project folder can move. An absolute
// pattern outside the folder stays absolute; the model keeps the document's text.

/// STRIASEQRELINK: the absolute folder of the document `doc` (its parent joined onto the current directory when relative,
/// [`Seq::pattern`]'s rule; not canonicalized), without a trailing `/`.
fn seq_doc_dir(doc: &std::path::Path) -> String {
    let dir = doc.parent().unwrap_or(std::path::Path::new(""));
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let s = abs.display().to_string();
    s.strip_suffix('/').map(String::from).unwrap_or(s)
}

/// STRIASEQRELINK: pattern `p` as the document `doc` writes it: the remainder when `p` lies under the document's folder,
/// else `p` unchanged (a relative `p` is the document's text already).
pub fn seq_doc_rel_path(p: &str, doc: &std::path::Path) -> String {
    let dir = format!("{}/", seq_doc_dir(doc));
    match p.strip_prefix(dir.as_str()) {
        Some(rest) if !rest.is_empty() => String::from(rest),
        _ => String::from(p),
    }
}

/// STRIASEQRELINK: `tl` with every source's `seq_path` (and STRIAWATCHRELINKSAVE: `media_path`) through [`seq_doc_rel_path`] (what the face's save writes, after
/// [`Sources::seq_rated`]); lost reels too.
pub fn seq_doc_rel(mut tl: Timeline, doc: &std::path::Path) -> Timeline {
    for s in tl.sources.iter_mut() {
        s.media_path = s.media_path.take().map(|p| seq_doc_rel_path(&p, doc)); // STRIAWATCHRELINKSAVE (SR9931): a relinked movie reel's file by the same rule (file tail)
        if let Some(p) = s.seq_path.take() {
            s.seq_path = Some(seq_doc_rel_path(&p, doc));
        }
    }
    tl
}

/// STRIASEQRELINK: source `s` with a relative `seq_path` joined onto the document `doc`'s folder (an absolute one
/// untouched): what the loaders hand [`Sources::add_doc_sequence`].
pub fn seq_doc_resolve(s: &timeline_core::Source, doc: &std::path::Path) -> timeline_core::Source {
    let mut out = s.clone();
    if let Some(p) = out.seq_path.as_deref().filter(|p| !p.starts_with('/')) {
        out.seq_path = Some(seq_doc_join(p, doc)); // STRIASEQRELINKDOCREL (SR9942): the one join, shared with the face's `seq` / `seq-relink` words (file tail)
    }
    out
}

impl Sources {
    /// STRIASEQRELINK: reopen sequence source `id` (of `tl`) at `pattern` through [`Sources::add_sequence`]; the new
    /// absolute pattern ([`Seq::pattern`]) on success, the reel's `seq_lost` entry dropped. Refused by name, the old reel
    /// kept as it was: `no such reel`; `not an image sequence` (a title, or a reel neither opened nor named by the
    /// document's SEQPATH); `add_sequence`'s refusal; `<n> ticks of files, the reel is <d>` (the length at the effective
    /// rate against the model's `duration`); `<w>x<h> frames, the reel is <ow>x<oh>` (against the old open reel, else the
    /// model's `seq_size`, STRIASEQRELINKUNDO SR9196).
    pub fn seq_relink(&mut self, tl: &Timeline, id: SourceId, pattern: &str) -> Result<String, String> {
        let s = tl.source(id).ok_or_else(|| String::from("no such reel"))?;
        if s.title.is_some() || (self.seq(id).is_none() && s.seq_path.is_none()) {
            return Err(String::from("not an image sequence"));
        }
        let old = self.seqs.iter().position(|q| q.0 == id).map(|i| self.seqs.remove(i)); self.seq_base_keep(id, s.seq_path.is_none(), old.as_ref().map(|o| o.1.pattern())); // STRIASEQRELINKUNDO (SR9196): the pattern an undo returns a model-less reel to (file tail)
        let why = match self.add_sequence(id, pattern) {
            Err(e) => Some(format!("{e}")),
            Ok(()) => {
                let q = self.seq(id).expect("add_sequence pushed it");
                let len = q.ticks(q.last - q.first + 1, self.seq_rate_in(tl, id));
                if len != s.duration {
                    Some(format!("{len} ticks of files, the reel is {}", s.duration))
                } else {
                    old.as_ref().map(|o| (o.1.w, o.1.h)).or(s.seq_size).and_then(|o| seq_size_why((q.w, q.h), o)) // STRIASEQRELINKUNDO (SR9196): a lost reel against the document's size; STRIASEQSIZELOAD (SR9953): the one text (file tail)
                }
            }
        };
        if let Some(why) = why {
            self.seqs.retain(|q| q.0 != id);
            if let Some(o) = old {
                self.seqs.push(o);
            }
            return Err(why);
        }
        let tag = format!("{}: ", s.reel);
        self.seq_lost.retain(|l| !l.starts_with(&tag));
        Ok(self.seq(id).map(Seq::pattern).unwrap_or_default())
    }
}

// ---- STRIAWATCHRELINK (LEDGER SR9181): a relink's match against the open reel (named tail block) ----
// The face's `relink <reel> <path>` points a reel at a new file through the watch's ONE reload (`watch_sources`). Before
// that, the new bytes are opened once and compared with the reel's OPEN media (what the document plays): the video
// track's picture size, the track layout (has video / has audio) and `SourceIndex::duration` itself (a probe `Sources`
// holding only the new media; the one ticks rule, `set_proxy`'s one-tick tolerance). The probe is dropped; nothing here
// changes `self`.

/// STRIAWATCHRELINK (LEDGER SR9181): why [`Sources::relink_check`] refused a new file for a reel. Each by name; the face
/// prints it after `relink: <reel>: `.
#[derive(Debug)]
pub enum RelinkError {
    /// The new bytes did not open (or the reel has no open media: `RenderError::NoSource`).
    Open(RenderError),
    /// The video track's picture size differs.
    Size { now: (u32, u32), reel: (u32, u32) },
    /// The duration (whole ticks) differs by more than one tick.
    Duration { now: i64, reel: i64 },
    /// The track layout (video / audio present) differs.
    Layout { now: (bool, bool), reel: (bool, bool) },
}

/// STRIAWATCHRELINK (LEDGER SR9181): a layout as `video+audio`, `video`, `audio` or `none`.
fn relink_layout(l: (bool, bool)) -> &'static str {
    match l {
        (true, true) => "video+audio",
        (true, false) => "video",
        (false, true) => "audio",
        (false, false) => "none",
    }
}

impl std::fmt::Display for RelinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RelinkError::Open(e) => write!(f, "does not open: {e}"),
            RelinkError::Size { now, reel } => write!(f, "size {}x{}, the reel is {}x{}", now.0, now.1, reel.0, reel.1),
            RelinkError::Duration { now, reel } => write!(f, "duration {now} ticks, the reel is {reel}"),
            RelinkError::Layout { now, reel } => write!(f, "tracks {}, the reel is {}", relink_layout(*now), relink_layout(*reel)),
        }
    }
}
impl std::error::Error for RelinkError {}

impl Sources {
    /// STRIAWATCHRELINK (LEDGER SR9181): `bytes` may stand in for source `id`: they open, and their track layout, video
    /// picture size and duration (within one tick) match the reel's open media. Refused by name ([`RelinkError`]).
    pub fn relink_check(&self, id: SourceId, bytes: Vec<u8>) -> Result<(), RelinkError> {
        self.relink_check_media(id, || Media::open(bytes)) // DEMUX-READ-SPANS (SR1427): the one body `relink_check_file` shares
    }
    fn relink_check_media(&self, id: SourceId, open: impl FnOnce() -> Result<Media, RenderError>) -> Result<(), RelinkError> {
        let old = self.get(id).map_err(RelinkError::Open)?;
        let mut probe = Sources::new(&Timeline::new(1));
        probe.tb = self.tb;
        probe.media.push((id, open().map_err(RelinkError::Open)?));
        let new = probe.get(id).map_err(RelinkError::Open)?;
        let layout = |m: &Media| (m.video.is_some(), m.audio.is_some());
        if layout(new) != layout(old) {
            return Err(RelinkError::Layout { now: layout(new), reel: layout(old) });
        }
        let size = |m: &Media| m.video.map(|i| (m.demux.tracks()[i].width, m.demux.tracks()[i].height));
        if let (Some(now), Some(reel)) = (size(new), size(old)) {
            if now != reel {
                return Err(RelinkError::Size { now, reel });
            }
        }
        let (now, reel) = (probe.duration(id).unwrap_or(0), self.duration(id).unwrap_or(0));
        if (now - reel).abs() > 1 {
            return Err(RelinkError::Duration { now, reel });
        }
        Ok(())
    }
}
// ---- STRIASEQBIN (LEDGER SR9187): a bin row's reel facts — the sequence reel line and the lost text (named tail block) ----
// The bin (timeline_core view `paint_bin`) reads only the model; its `facts` lookup is fed from here. A sequence reel's facts
// are THE reel line (`Sources::summary_in`: range, size, rate, orientation and holes); a document sequence that failed to
// open (`Sources::add_doc_sequence`, kept in `seq_lost` as `<reel>: <why>`) is `lost: <why>`; any other reel has none, so
// its row is unchanged.

impl Sources {
    /// STRIASEQBIN: why the document's sequence reel `reel` failed to open (the text after `<reel>: ` in `seq_lost`).
    pub fn seq_lost_of(&self, reel: &str) -> Option<&str> {
        self.seq_lost.iter().find_map(|l| l.strip_prefix(reel).and_then(|r| r.strip_prefix(": ")))
    }
    /// STRIASEQBIN: source `id`'s bin facts: a title none; an open sequence reel its reel line; a document sequence that
    /// failed to open `lost: <why>`; any other reel none.
    pub fn bin_facts(&self, tl: &Timeline, id: SourceId) -> Option<String> {
        let s = tl.source(id).filter(|s| s.title.is_none())?;
        if self.seq(id).is_some() {
            return self.summary_in(tl, id);
        }
        s.seq_path.as_ref()?;
        self.seq_lost_of(&s.reel).map(|why| format!("lost: {why}"))
    }
}
// ---- STRIASEQHOLESALL (LEDGER SR9194): retry every reel; a hole's kind and held-forward (named tail block) ----
// [`Sources::seq_retry_all`] runs SR9178's one clear ([`Sources::seq_retry`]) over every sequence reel (the face's
// `seq-retry all`). A marked tick's kind: [`Seq::hole`] tells a MISSING own file from one SKIPPED as unreadable (SR9159's
// [`Seq::usable`] first, one more stat for a hole only); held-forward is THE hold pick ([`Seq::present`]) landing ABOVE the
// tick's own number, memoised per clip by [`Seq::tick_mark`] (own files rise with the tick: one walk per clip). Kernel: no line.

impl Seq {
    /// STRIASEQHOLESALL (LEDGER SR9194): file `m` as a hole: `None` when usable, `Some(true)` when it exists but is recorded
    /// skipped, `Some(false)` when it is missing.
    fn hole(&self, m: u64) -> Option<bool> {
        if self.usable(m) {
            return None;
        }
        Some(std::fs::metadata(self.path(m)).is_ok())
    }
    /// STRIASEQHOLESALL: own file `n`'s mark under hold (`None`: usable, and `serve` becomes `n`). `serve` is the file the clip's
    /// last pick showed, at a lower own file: above `n`, the tick is served forward; below, a usable file lies under `n`; none
    /// yet, [`Seq::present`] walks once and `serve` keeps its answer.
    fn tick_mark(&self, n: u64, serve: &mut Option<Option<u64>>) -> Option<timeline_core::view::TickMark> { // STRIASEQHOLESUPFAIL (SR9858): the memo tells a failed walk (file tail)
        let Some(skipped) = self.hole(n) else {
            *serve = Some(Some(n)); // STRIASEQHOLESUPFAIL (SR9858): a usable own file serves itself (file tail)
            return None;
        };
        let m = *serve.get_or_insert_with(|| self.served(n)); // STRIASEQHOLESUPFAIL (SR9858): THE walk's answer, `None` when no file serves (file tail)
        Some(timeline_core::view::TickMark { skipped, forward: m.is_some_and(|m| m > n), unserved: m.is_none() }) // STRIASEQHOLESUPFAIL (SR9858): an unserved tick named (file tail)
    }
}

impl Sources {
    /// STRIASEQHOLESALL (LEDGER SR9194): clear every sequence reel's skipped record through [`Sources::seq_retry`]; how many
    /// sequence reels it cleared (0: none is a sequence). Each reel's own lock, one at a time.
    pub fn seq_retry_all(&self) -> usize {
        for (id, _) in &self.seqs {
            self.seq_retry(*id);
        }
        self.seqs.len()
    }
}
// ---- STRIASEQRELINKUNDO (LEDGER SR9196): the open files follow an undone or redone pattern (named tail block) ----
// After an undo or redo that changes a sequence reel's `seq_path`, the face reopens the reel from the model's pattern
// ([`Sources::seq_reopen`]) through THE document open road ([`Sources::add_doc_sequence`]); a reel the model names no
// pattern for (opened by `--src` or the `seq` word) returns to the pattern it was open at before its first relink
// (`seq_base`, kept by [`Sources::seq_relink`]). A refused reopen leaves the reel lost, as at load, so the picture
// matches the document. The rate needs no reopen: [`Sources::seq_rate_in`] already follows the model's.

impl Sources {
    /// STRIASEQRELINKUNDO: keep `pattern` as source `id`'s base when the model names no pattern (`model_none`) and the reel
    /// has no base yet (the first relink's old pattern wins).
    fn seq_base_keep(&mut self, id: SourceId, model_none: bool, pattern: Option<String>) {
        if let Some(p) = pattern.filter(|_| model_none && !self.seq_base.iter().any(|b| b.0 == id)) {
            self.seq_base.push((id, p));
        }
    }
    /// STRIASEQRELINKUNDO: reopen source `s` (the model after an undo or redo) at its pattern: the model's `seq_path`, read
    /// against the document `doc`'s folder when there is one ([`seq_doc_resolve`]), else the reel's base; nothing to do
    /// without either. Through [`Sources::add_doc_sequence`]; the reel's old `seq_lost` entry dropped first. A refusal
    /// drops the open reel too (the reel reads lost) and is returned as its `seq_lost` entry `<reel>: <why>`.
    pub fn seq_reopen(&mut self, s: &timeline_core::Source, doc: Option<&std::path::Path>) -> Result<(), String> {
        let want = match (&s.seq_path, doc) {
            (Some(_), Some(d)) => seq_doc_resolve(s, d),
            (Some(_), None) => s.clone(),
            (None, _) => {
                let Some(b) = self.seq_base.iter().find(|b| b.0 == s.id).map(|b| b.1.clone()) else { return Ok(()) };
                let mut c = s.clone();
                c.seq_path = Some(b);
                c
            }
        };
        let tag = format!("{}: ", s.reel);
        self.seq_lost.retain(|l| !l.starts_with(&tag));
        match self.add_doc_sequence(&want) {
            Some(false) => {
                self.seqs.retain(|q| q.0 != s.id);
                Err(self.seq_lost.iter().find(|l| l.starts_with(&tag)).cloned().unwrap_or_else(|| format!("{}lost", tag)))
            }
            _ => Ok(()),
        }
    }
}
// ---- STRIAEXPORTPRESETDIR (LEDGER SR9218): a preset directory relative to the document (named tail block) ----
// `export-preset save` stores its directory made absolute and, when the face has a document, relative to the document's
// folder when under it ([`preset_store_dir`]); `export-preset run` reads a relative one back against that folder
// ([`preset_doc_resolve`]), so a project folder can move and its presets still export beside it. ONE path rule: these
// fns have the SAME behaviour (but the folder itself, stored `.`, which a sequence pattern never is: STRIAEXPORTPRESETDIRSELF SR9882) as STRIASEQRELINK's `seq_doc_dir` / `seq_doc_rel_path` / `seq_doc_resolve` (branch
// exec-rmbp-striaseqrelink); the fold keeps one.

/// STRIAEXPORTPRESETDIR: the absolute folder of the document `doc` (its parent joined onto the current directory when
/// relative; not canonicalized), without a trailing `/`.
fn preset_doc_dir(doc: &std::path::Path) -> String {
    let dir = doc.parent().unwrap_or(std::path::Path::new(""));
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let s = abs.display().to_string();
    s.strip_suffix('/').map(String::from).unwrap_or(s)
}

/// STRIAEXPORTPRESETDIR: directory `p` as the document `doc` writes it: the remainder when `p` lies under the document's
/// folder, the folder itself `.` (STRIAEXPORTPRESETDIRSELF SR9882), else `p` unchanged (a relative `p` is the document's text already).
pub fn preset_doc_rel_path(p: &str, doc: &std::path::Path) -> String {
    let dir = format!("{}/", preset_doc_dir(doc));
    match p.strip_prefix(dir.as_str()) {
        Some(rest) if !rest.is_empty() => String::from(rest),
        _ if p.trim_end_matches('/') == dir.trim_end_matches('/') => String::from("."), // STRIAEXPORTPRESETDIRSELF (SR9882): the document's own folder is `.`, so a moved project runs into its new folder
        _ => String::from(p),
    }
}

/// STRIAEXPORTPRESETDIR: the text a preset keeps for export directory `dir` (as the job took it, maybe relative to the
/// current directory): made absolute, then [`preset_doc_rel_path`] when the face has a document `doc`.
pub fn preset_store_dir(dir: &std::path::Path, doc: Option<&std::path::Path>) -> String {
    let abs = if dir.is_absolute() { dir.to_path_buf() } else { std::env::current_dir().map(|d| d.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) };
    let abs = abs.display().to_string();
    match doc {
        Some(doc) => preset_doc_rel_path(&abs, doc),
        None => abs,
    }
}

/// STRIAEXPORTPRESETDIR: a preset's stored directory `p` as the run takes it: a relative one joined onto the document
/// `doc`'s folder (`.` is the folder itself, STRIAEXPORTPRESETDIRSELF SR9882); an absolute one, or any with no document, as stored.
pub fn preset_doc_resolve(p: &str, doc: Option<&std::path::Path>) -> String {
    match doc {
        Some(doc) if p == "." => Some(preset_doc_dir(doc)).filter(|d| !d.is_empty()).unwrap_or_else(|| String::from("/")), // STRIAEXPORTPRESETDIRSELF (SR9882): `.` reads back as the document's folder (`/` for a document at the root)
        Some(doc) if !p.starts_with('/') => format!("{}/{p}", preset_doc_dir(doc)),
        _ => String::from(p),
    }
}
// ---- STRIABINMONITOR (LEDGER SR9919): what a bin row can feed the source monitor (named tail block) ----
// The bin's Shift-release load (`nle_face` `Face::bin_load`) gives the source monitor the kinds a reel can feed. A demuxed
// reel feeds what its media holds ([`Sources::holds`], unchanged: the bin's unused-reel click reads it); an open image
// sequence reel has no `Media` but feeds video. A lost sequence reel (no open sequence) feeds nothing.

impl Sources {
    /// STRIABINMONITOR (SR9919): whether source `id` can feed a track of `kind`: its opened media holds that stream, or it
    /// is an open image sequence reel and `kind` is video.
    pub fn feeds(&self, id: SourceId, kind: Kind) -> bool {
        self.holds(id, kind) || (kind == Kind::Video && self.seq(id).is_some())
    }
}

// ---- STRIATCNTSCNEW (LEDGER SR9992): a new timeline from NTSC media (named tail block) ----
// `from_media` builds its timeline at the caller's integer `fps`; a reel whose video runs at 23.976 / 29.97 / 47.952 / 59.94 / 119.88 (the cadence rule
// `timeline_core::edl::ntsc_media_tb`, SR9030's `ntsc_tb` beside it) gives the new timeline the NTSC base instead, whatever
// `fps` the caller passed. It runs before the source length and the edit lists are laid, so both are in NTSC ticks.

impl Sources {
    /// STRIATCNTSCNEW: when source `id`'s video track has an NTSC cadence, set the base of `tl` and of these sources to it
    /// together (the two copies never disagree); no video stream, another cadence or an unopened id changes nothing.
    fn ntsc_adopt(&mut self, id: SourceId, tl: &mut Timeline) {
        let Ok(m) = self.get(id) else { return };
        let Some((i, _)) = m.stream(Kind::Video) else { return };
        let Some(t) = m.demux.tracks().get(i) else { return };
        let Some(tb) = timeline_core::edl::ntsc_media_tb(t.duration_ns, t.sample_count) else { return };
        self.tb = tb;
        tl.tb = tb;
    }
}

// ---- STRIASPEEDPITCHPRESERVE (LEDGER SR9921): a kept-pitch clip read at 1x and time-stretched, beside take_reversed (named tail block) ----
// A layer whose covering clip (`AudioRun::layer_clip`) has `keep_pitch` at a speed other than 1x is read at 1x and the
// project rate through THE `Aud::take_at` and stretched by audio_core's ONE time stretch (`stretch::Wsola`, a time-domain
// WSOLA, through the import Stria already uses), so it covers the clip's source span at its speed with its pitch kept.
// THE MAP: output sample x of the clip is source sample s_in + round((x - oc) * q / 0x1_0000) (oc / s_in: the clip's `at` /
// `src_in` in project samples). A run that continues the slot's stream (same clip, same speed, starting where the last run
// ended) pulls on. Any other run starts a FRESH stream anchored on a 1 s output grid from the clip's start, primed 40 ms of
// output before the anchor (never before `src_in`), the output before the run's own first sample discarded: so the face's
// one-tick play renders recompute the same stream inside each second (one join a second, NLE-SPEED-PITCH-LIVE owed). The
// fresh stream needs source before the run's own tick, so the slot is RE-OPENED here at the keyframe at or before the
// primed start (+1 seek), which is why the kept read lives in `mix_run` beside `take_reversed`, not in `take_rated`.
// Seeks: a fresh stream adds one to the render's count (a one-tick play render of a kept clip: one more than at tape
// pitch; an export: one for the first run, none while it continues). The source is read in `KEPT_CHUNK` frames, real up to
// `src_out`, zeros past it. A slot that last served a kept stream holds a read-ahead position (up to a chunk past what was
// heard) that a plain run must not read from: the next non-kept layer on that slot re-opens it at its own keyframe (+1
// seek), exactly as `mix_run` opens one. An under layer or a handle past the clip's end has no covering clip (`layer_clip`
// is None) and is heard at tape pitch (NLE-SPEED-PITCH-HANDLE owed).

/// STRIASPEEDPITCHPRESERVE: the source frames a kept stream reads at a time.





// ---- STRIAWATCHRELINKSAVE (LEDGER SR9931): a relinked movie reel's file read back from the document (named tail block) ----
// The face's `relink` keeps a movie reel's new file on the document (timeline_core `Source::media_path`, `* UNA MEDIAPATH`);
// the save writes it through STRIASEQRELINK's ONE path rule ([`seq_doc_rel`]: relative when under the document's folder,
// else absolute) and the loaders read it back here against that folder ([`seq_doc_dir`]), stria-view's `load` as a
// `--src` it was not given and the face's watch as a reel path.

/// STRIAWATCHRELINKSAVE: each source of `tl` with a document file, as (reel, path): a relative path joined onto the
/// document `doc`'s folder, an absolute one as written.
pub fn media_doc_paths(tl: &Timeline, doc: &std::path::Path) -> Vec<(String, String)> {
    tl.sources.iter().filter_map(|s| {
        let p = s.media_path.as_deref()?;
        let abs = if p.starts_with('/') { String::from(p) } else { format!("{}/{p}", seq_doc_dir(doc)) };
        Some((s.reel.clone(), abs))
    }).collect()
}
// ---- STRIASEQHOLESUPFAIL (LEDGER SR9858): a hold no file serves (named tail block) ----
// NLE-SEQ-HOLES-UPFAIL. When THE hold walk ([`Seq::present`]) finds no usable file down AND up it hands the hole's own number
// back; [`Seq::served`] reads that answer as `None` (no second walk), so the strip's mark carries
// `timeline_core::view::TickMark::unserved` and the clip's memo keeps the failure (no later hole reads as served from below).
// The render's retry ([`seq_frame_hold`]) goes through [`Seq::hold_step`]: a MISSING pick is never recorded as skipped (the
// reel line no longer says ` skipped <n>` for a file that is not there), and when no file is left the refusal keeps its
// variant and own-file text and names the range: `...; hold: no usable file in <first>..=<last>`. Every case with a usable
// file is unchanged.
// Fold note (kernel): the Player's `seq_hold_pick` (vplay.rs) gives up with `None` through timeline_core `seq::hold_next`;
// once the model's hold field reaches it (NLE-SEQ-KERNEL-HOLDFIELD) its refusal should name the range the same way.
// Fold note (one walk): [`Seq::present`] is the host's own walk beside timeline_core's pure `seq::hold_pick`; folding the host
// onto the one rule keeps `served` as it is (it reads only the walk's answer).

impl Seq {
    /// STRIASEQHOLESUPFAIL (LEDGER SR9858): the file THE hold walk serves hole `n` from, `None` when no usable file lies anywhere
    /// in the reel (the walk hands `n` itself back). Called for a hole only (a usable `n` serves itself).
    fn served(&self, n: u64) -> Option<u64> {
        Some(self.present(n, true)).filter(|&m| m != n)
    }
}
// ---- STRIASEQHOLESLIFT (LEDGER SR9875): the hold walk and its bound are timeline_core's (named tail block) ----
// NLE-SEQ-HOLES-LIFT. [`Seq::present`] walks by timeline_core's `seq::hold_pick`, [`SEQ_HOLD_TRIES`] is `seq::HOLD_TRIES`,
// and [`seq_frame_hold`] retries a failed pick only while `seq::hold_next` names a next file ([`seq_hold_more`]): the same
// rule the kernel Player's `seq_hold_pick` loops on. The decision is the old guard's (`tries < SEQ_HOLD_TRIES`) plus the old
// no-progress refusal (`Seq::skip` false: the pick is the fallback own file, already recorded), taken one step earlier,
// before the record: the same refusal text, the same skipped record, the same log lines.
// Fold note (SR9858 striaseqholesupfail, owed NLE-SEQ-HOLES-LIFT-UPFAIL): once both fold, the all-UNDECODABLE reel is refused
// by this guard (the recorded fallback is the core's bad pick) before `Seq::hold_step`, so it loses SR9858's
// `; hold: no usable file in <first>..=<last>` tail; the one line that restores it is the fall-through arm of
// `seq_frame_hold`'s match: `r => return r.map_err(|e| if tries < SEQ_HOLD_TRIES { q.upfail(e) } else { e }),`.
// Kernel: no line (the Player already calls `seq::hold_next`).


impl Seq {
    /// STRIASEQHOLESLIFT (LEDGER SR9875): file number `m` is recorded skipped at its current stamp. The record's own lock, held
    /// for the lookup only.
    fn skipped_at(&self, m: u64) -> bool {
        let st = seq_stamp(&self.path(m));
        self.skipped.lock().is_ok_and(|g| g.contains(&(m, st)))
    }
}

// ---- STRIASEQRELINKDOCREL (LEDGER SR9942): the one join of a relative pattern onto the document's folder (named tail block) ----
// The loaders ([`seq_doc_resolve`]) and the face's `seq` / `seq-relink` words read a relative sequence pattern against the
// document's folder through this ONE join, so a word and a load cannot disagree about where a relative pattern lives. With
// no document the face hands the pattern on as typed (read against the working directory, as before).

/// STRIASEQRELINKDOCREL (SR9942): pattern `p` read against the document `doc`'s folder: an absolute `p` unchanged, a
/// relative one joined onto [`seq_doc_dir`] (a trailing `@R` rides along in the suffix).
pub fn seq_doc_join(p: &str, doc: &std::path::Path) -> String {
    if p.starts_with('/') {
        String::from(p)
    } else {
        format!("{}/{p}", seq_doc_dir(doc))
    }
}
// ---- STRIASEQSIZELOAD (LEDGER SR9953): the document's frame size is checked at load (named tail block) ----
// THE document open road ([`Sources::add_doc_sequence`]: the loaders and the undo / redo follow `seq_reopen`) compares the
// opened files' frame size with the size the document's `* UNA SEQPATH` line recorded (`Source.seq_size`), as the relink
// does; a mismatch drops the just-opened reel, so it reads lost (`seq_lost`, the message row) by the relink's own text
// ([`seq_size_why`]). A line with no size (an older document, `--src`, the `seq` word) opens as before. Kernel: no line.

/// STRIASEQSIZELOAD: files of frame size `open` against the reel's recorded size `reel`: `None` when equal, else
/// `<w>x<h> frames, the reel is <ow>x<oh>` (THE one text: [`Sources::seq_relink`] and [`Sources::seq_doc_size`]).
fn seq_size_why(open: (u32, u32), reel: (u32, u32)) -> Option<String> {
    (open != reel).then(|| format!("{}x{} frames, the reel is {}x{}", open.0, open.1, reel.0, reel.1))
}

impl Sources {
    /// STRIASEQSIZELOAD: source `s`'s opened sequence against the document's `seq_size`: `Ok` with no size on the line or
    /// no open reel; a mismatch drops the open reel and returns [`seq_size_why`]'s text.
    fn seq_doc_size(&mut self, s: &timeline_core::Source) -> Result<(), String> {
        let why = self.seq(s.id).zip(s.seq_size).and_then(|(q, o)| seq_size_why((q.w, q.h), o));
        match why {
            None => Ok(()),
            Some(why) => {
                self.seqs.retain(|q| q.0 != s.id);
                Err(why)
            }
        }
    }
}

// ---- STRIAAACRATECAPFACE (LEDGER SR9871): render's format walk, ONE fn the face asks too (named tail block) ----

/// The mix format [`render`] would give ticks `range` of `tl`: the same playing view and schedule, then [`format_walk`]
/// over a scratch report. The face's export verb asks it before any job (`nle_face` STRIAAACRATECAPFACE tail).
pub fn mix_format(tl: &Timeline, range: std::ops::Range<i64>, sources: &Sources) -> Result<Option<(u32, u16)>, RenderError> {
    let on = tl.playing();
    let tl: &Timeline = &on;
    let steps = schedule(tl, range.clone(), &SeqRated(sources, tl)).map_err(RenderError::Schedule)?;
    let runs = timeline_core::schedule::audio_runs(tl, range, &SeqRated(sources, tl)).map_err(RenderError::Schedule)?; // STRIA-CHANNEL-MAP (SR1393): the project count reads every layer's reel
    let rate = (sources.audio_rate > 0).then_some(sources.audio_rate);
    timeline_core::render::format_of(tl, &steps, &runs, &Host { s: sources, tl }, rate, None).map_err(from_core) // STRIARENDER (SR1361): the engine's ONE format walk
}

/// SR10230: `tl` with every clip on a video track whose reel has no video stream switched off (`Clip.off`: the playing
/// view drops it, as a gap), and the first such reel; `None` when no clip is picture-less (a title or an image sequence
/// draws its own frames). [`schedule`] refuses such a clip (`NoKeyframe`: no stream to seek) before any sound renders, so
/// the face renders this copy instead: the audio tracks play and it says the reel has no picture.
pub fn picture_off(tl: &Timeline, sources: &Sources) -> Option<(Timeline, SourceId)> {
    let blind = |src: SourceId| !titled(tl, src) && sources.seq(src).is_none() && sources.get(src).is_ok_and(|m| m.video.is_none());
    let mut out = tl.clone();
    let mut first = None;
    for tr in out.tracks.iter_mut().filter(|tr| tr.kind == Kind::Video) {
        for c in tr.clips.iter_mut().filter(|c| !c.off && blind(c.src)) {
            c.off = true;
            first = first.or(Some(c.src));
        }
    }
    first.map(|src| (out, src))
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the meters follow a track-list edit (named tail block) ----
// `MixMeters.tracks` is keyed by track index and reset only at a seek / restart (`feed`), so after a track-list edit while
// playing a meter stayed on its old index (painted in another track's row) and its track restarted from silence. The face
// hands the edit's SR955 `TrackMap` here (`Face::verb`, nle_face.rs tail): every key goes through it, the master and the
// feed's end stay, so the next tick continues each meter's window on its own track.
impl MixMeters {
    /// STRIATRACKDUPMETERS: every track meter's key through `f` (`None`: that meter goes), kept sorted by key.
    pub fn retrack(&mut self, f: impl Fn(usize) -> Option<usize>) {
        let moved: Vec<(usize, Meter)> = std::mem::take(&mut self.tracks).into_iter().filter_map(|(t, m)| f(t).map(|t| (t, m))).collect();
        self.tracks = moved;
        self.tracks.sort_by_key(|(t, _)| *t);
    }
}
// ---- STRIANORMALIZERATE (LEDGER SR10136): the source span a clip's audio plays (named tail block) ----
// `normalize` measured every clip over `src_in..src_out`; the mix plays a rated clip's runs for `Clip::len` ticks at
// `rated_hz`, so they cover len x rate source ticks from the run's start: forward from `src_in` (`take_rated`, past
// `src_out` when span / rate is not whole), reversed from `reverse_lo` = `src_at(end - 1)` (`take_reversed`); a kept-pitch
// clip is clamped to its window (`take_kept`). `played_src` states that span. `take_kept` reads its window from
// `played_ns` (STRIANORMALIZERATEONE SR10164): one rule. `take_rated` and `take_reversed` state no span: each run reads
// from its own start (the layer's `src_t`, or schedule.rs `AudioRun::reverse_lo`) for its own `n` samples at `rated_hz`,
// and `played_src` is their union at tick grain. Across split runs they differ by a sub-tick at forward 1.5x (round eight
// test `fold3r8_played_src_reversed_rated_split_runs`), and `rated_hz` rounds to 1 Hz; clamping those two roads to
// `played_src` would change bytes and waits with NLE-RATE-PLAYS-PAST-OUT.

/// STRIANORMALIZERATE (SR10136): the source ticks clip `c`'s audio plays in the mix: `src_in..src_out` at 1x, for an
/// empty clip and for a kept-pitch clip; else `lo .. lo + ceil(len x rate)` with `lo` = `src_in` forward, `src_at(end - 1)`
/// reversed (the ceil can only over-read a fraction of a tick: a normalize lands lower, never above its target).
pub fn played_src(c: &timeline_core::Clip) -> std::ops::Range<i64> {
    timeline_core::render::played_src(c) // STRIARENDER (SR1362): the ONE rule, moved into the render core (its kept-pitch window)
}

/// STRIANORMALIZERATE (SR10136): [`played_src`] as source time in nanoseconds on timebase `tb` (the range `peak_mix` reads).
pub fn played_ns(tb: Timebase, c: &timeline_core::Clip) -> std::ops::Range<i64> {
    let s = played_src(c);
    tb.to_ns(s.start)..tb.to_ns(s.end)
}
// ---- STRIASEQDIRNAMES (LEDGER SR10171): the ONE folder walk the sequence import and the Seq File offer share (named tail block) ----
// [`Sources::add_sequence`] and the face's Seq File offer (`nle_face` `seq_scan_offer`) list a folder through this ONE walk,
// so the offer cannot name a run the import will not read by a different name filter. An unreadable folder is the
// caller's: add_sequence refuses with the io text, the face offers nothing. Owed NLE-SEQ-DIR-NAMES-LIFT, BUILT here.

/// STRIASEQDIRNAMES (SR10171): the entry names directly in `dir`, in the order `read_dir` gives them; an entry that
/// cannot be read is skipped, a name that is not UTF-8 is skipped; `Err` when the folder cannot be read.
pub(crate) fn dir_names(dir: &std::path::Path) -> std::io::Result<impl Iterator<Item = String>> {
    let rd = std::fs::read_dir(dir)?;
    Ok(rd.flatten().filter_map(|e| e.file_name().into_string().ok()))
}

#[cfg(test)]
mod striaseqdirnames_tests {
    use super::*;

    /// The crate's own src folder (read, nothing written): the walk holds nle.rs and nle_face.rs and, as a sorted set,
    /// equals a direct `read_dir` walk of the same folder.
    #[test]
    fn striaseqdirnames_lists_the_folder() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut got: Vec<String> = dir_names(&src).unwrap().collect();
        got.sort();
        let mut want: Vec<String> = std::fs::read_dir(&src).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
        want.sort();
        assert_eq!(got, want);
        assert!(got.iter().any(|n| n == "nle.rs"), "{got:?}");
        assert!(got.iter().any(|n| n == "nle_face.rs"), "{got:?}");
    }

    /// A missing folder: the walk is `Err`, and add_sequence refuses with the io text of the same read_dir on the same
    /// path string, as before the lift (by reading; nothing is written).
    #[test]
    fn striaseqdirnames_unreadable_folder() {
        let dir = format!("{}/no-such-folder-striaseqdirnames/", env!("CARGO_MANIFEST_DIR"));
        assert!(dir_names(std::path::Path::new(&dir)).is_err());
        let io = std::fs::read_dir(&dir).unwrap_err().to_string();
        let mut tl = Timeline::new(25);
        let s = tl.add_source("SEQ", 4);
        let mut src = Sources::new(&tl);
        let p = format!("{dir}frame_%04d.png");
        let e = src.add_sequence(s, &p).unwrap_err().to_string();
        assert_eq!(e, format!("demux: image sequence {p}: {io}"));
    }
}

// ---- STRIARENDER (LEDGER SR1361): this crate's face of timeline_core::render (named tail block) ----
// The render engine is timeline_core's `render` (both faces). The host supplies its source: `Host` over `Sources` (the
// schedule's rated view, each reel's facts, a decode run per keyframe open on the reel or its proxy through `Vid`, the
// sequence files through `Seq`, the title cards through the cache) and prints the engine's picture events as its own
// log lines, byte for byte: `[STRIA] :: nle size <switch|fit> reel=<id> <W>x<H>-><w>x<h> scaled[ fit=<name>]` and
// `[STRIA] :: nle size <switch|fit> reel=<id> <W>x<H> adopted`; a stand-in run marks its reel ([`Sources::note_stand_in`]).

/// STRIARENDER: a decoded frame and the colour its run's track converts it by (`src_rgba`'s rule).
#[derive(Clone)]
pub(crate) struct HostPic {
    /// RENDER-PASSTHROUGH (SR1465, measured): shared, so the run's clones (`back`, `last`) never copy the decoded frame
    f: std::sync::Arc<Frame>,
    colour: Option<gneiss_pal::dsp::demux::colour::Colour>,
    chroma: gneiss_pal::dsp::video::Chroma,
    /// RENDER-PLANES-HOST (SR1454): its run is the Player's ([`Vid`]'s `planes`).
    planes: bool,
    /// PLAYERFACE (SR1454): the real decoder made it, and (the Player's runs) where its presentation says so.
    real: bool,
    shown: Option<Arc<std::sync::atomic::AtomicU8>>,
}

impl HostPic {
    /// PLAYERFACE (SR1454): its bytes are being taken for presentation: say which decoder made it.
    fn mark(&self) {
        if let Some(s) = &self.shown {
            s.store(if self.real { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl timeline_core::render::Picture for HostPic {
    fn pts_ns(&self) -> i64 {
        self.f.pts_ns
    }
    fn size(&self) -> (u32, u32) {
        (self.f.width, self.f.height)
    }
    fn bytes(&self) -> usize {
        self.f.width as usize * self.f.height as usize * 4
    }
    fn rgba_into(&self, out: &mut [u8]) {
        self.mark();
        out.copy_from_slice(&self.f.to_rgba_colour(self.colour.as_ref(), self.chroma));
    }
    /// RENDER-PASSTHROUGH (SR1465): the conversion's own buffer handed over (the same bytes `rgba_into` copies).
    fn rgba_owned(&self) -> Option<Vec<u8>> {
        self.mark();
        Some(self.f.to_rgba_colour(self.colour.as_ref(), self.chroma))
    }
    /// RENDER-PLANES-HOST (SR1454): an 8-bit 4:2:0 picture of the Player's run as its planes and its track's colour, as the
    /// old Player's `show` offered them; any other picture (RGBA, high depth), or a run not the Player's: RGBA only.
    fn planes(&self) -> Option<timeline_core::render::Planes<'_>> {
        if !self.planes {
            return None;
        }
        self.mark();
        match &self.f.pixels {
            gneiss_pal::dsp::video::Pixels::I420 { y, u, v, y_stride, uv_stride } => Some(timeline_core::render::Planes { w: self.f.width, h: self.f.height, y, u, v, y_stride: *y_stride, uv_stride: *uv_stride, colour: self.colour }),
            _ => None,
        }
    }
}

impl timeline_core::render::VideoRun for Vid {
    type Pic = HostPic;
    fn pull(&mut self) -> Result<Option<HostPic>, timeline_core::render::Error> {
        let f = Vid::pull(self).map_err(|e| if std::mem::take(&mut self.busy) { timeline_core::render::Error::Growing { src: self.src, what: timeline_core::render::NOT_YET } } else { to_core(e) })?;
        Ok(f.map(|f| HostPic { f: std::sync::Arc::new(f), colour: self.track.colour, chroma: gneiss_pal::dsp::video::chroma_of(&self.track), planes: self.planes, real: self.last_real, shown: self.shown.clone() }))
    }
    fn track_size(&self) -> (u32, u32) {
        (self.track.width, self.track.height)
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn proxied(&self) -> bool {
        self.proxied
    }
    fn stood_in(&self) -> bool {
        self.stood_in
    }
}

/// STRIARENDER: an audio decode run (`Aud::open`'s decoder or silent stand-in) as the engine reads it: each packet's
/// samples in order, a block cut to fit the engine's buffer continuing with no pts.
pub(crate) struct HostAud {
    origin: i64,
    rate: u32,
    ch: usize,
    feed: Feed,
    rest: Vec<f32>,
    /// PLAYERFACE (SR1455, C6): the Player's runs answer a transient `Busy` read as the renderer's "not yet".
    busy_waits: bool,
    src: SourceId,
    /// PLAYERFACE (SR1455): the Player's runs end SOFTLY: past their stream's last sample they hand silence until the
    /// core stops reading at the clip's stated end (the programme is the source laid at its stated length; a stream that
    /// decodes out a few ms before it, Opus's end trim, would else lose its last partial chunk to `Short`).
    soft_end: bool,
    /// PLAYERFACE (SR1455): the Player's runs: where the stream's real samples end (ns after its origin), told once it is
    /// known, and the next real sample's time so far.
    end_at: Option<Arc<std::sync::atomic::AtomicI64>>,
    next_ns: i64,
}

impl timeline_core::render::AudioRun for HostAud {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.ch as u16 // STRIA-CHANNEL-MAP (SR1394): the decoder's own count (Aud::open_own); the core maps it
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, timeline_core::render::Error> {
        let ch = self.ch;
        if !self.rest.is_empty() {
            let k = (out.len() / ch).min(self.rest.len() / ch);
            out[..k * ch].copy_from_slice(&self.rest[..k * ch]);
            self.rest.drain(..k * ch);
            return Ok(Some((None, k)));
        }
        loop {
            let busy_waits = self.busy_waits;
            let src = self.src;
            match self.feed.next_block().map_err(|e| match e {
                FeedError::Busy(_) if busy_waits => timeline_core::render::Error::Growing { src, what: timeline_core::render::NOT_YET }, // SR1455, C6
                FeedError::NotYet => timeline_core::render::Error::Growing { src, what: timeline_core::render::NOT_YET }, // SR1457
                e => timeline_core::render::Error::from(e),
            })? { // FILEFACTS (SR1416) / DEMUX-READ-SPANS (SR1427): Demux and Decode kept apart
                Some(b) => {
                    if b.samples.is_empty() {
                        continue;
                    }
                    let k = (out.len() / ch).min(b.samples.len() / ch);
                    out[..k * ch].copy_from_slice(&b.samples[..k * ch]);
                    self.rest = b.samples[k * ch..].to_vec();
                    self.next_ns = b.pts_ns + ((b.samples.len() / ch) as i128 * 1_000_000_000 / self.rate.max(1) as i128) as i64;
                    return Ok(Some((Some(b.pts_ns), k)));
                }
                None if self.soft_end => {
                    if let Some(e) = &self.end_at {
                        e.store(self.next_ns - self.origin, std::sync::atomic::Ordering::Relaxed);
                    }
                    out.fill(0.0);
                    return Ok(Some((None, out.len() / ch)));
                }
                None => return Ok(None),
            }
        }
    }
    fn stood_in(&self) -> bool {
        self.feed.stood_in()
    }
}

/// STRIARENDER: the host's source for one render: the media behind `tl`'s sources.
pub(crate) struct Host<'a> {
    s: &'a Sources,
    tl: &'a Timeline,
}

impl SourceIndex for Host<'_> {
    fn duration(&self, src: SourceId) -> Option<i64> {
        SeqRated(self.s, self.tl).duration(src)
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        SeqRated(self.s, self.tl).keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        SeqRated(self.s, self.tl).picture_times(src, from_ns, to_ns) // LONGPLAY (SR1451): the same view as the schedule's
    }
}

impl timeline_core::render::Source for Host<'_> {
    type V = Vid;
    type A = HostAud;
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<timeline_core::render::Facts> {
        use timeline_core::render::{AudioFacts, Facts, SeqFacts, VideoFacts};
        if let Some(q) = self.s.seq(src) {
            let hold = tl.source(src).is_some_and(|x| x.seq_holes);
            return Some(Facts { seq: Some(SeqFacts { first: q.first, last: q.last, w: q.w, h: q.h, rate: self.s.seq_rate_in(tl, src), hold }), ..Default::default() });
        }
        let m = self.s.get(src).ok()?;
        let video = m.video.map(|i| {
            let t = &m.demux.tracks()[i];
            VideoFacts { w: t.width, h: t.height, origin_ns: m.v0, pic_bytes: t.width as usize * t.height as usize * 4 }
        });
        let audio = m.audio.map(|i| {
            let t = &m.demux.tracks()[i];
            AudioFacts { rate: t.sample_rate, channels: t.channels, origin_ns: m.a0, preroll: 0 } // the host's opens as before: no pre-roll (STRIARENDER-PREROLL-HOST owed)
        });
        Some(Facts { video, audio, seq: None })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Vid, timeline_core::render::Error> {
        match self.s.proxied(src, proxy) {
            Some(p) => Vid::open(&p, src, key_ns).map(|mut v| { v.proxied = true; v }).map_err(to_core), // STRIAPROXYMEDIA (SR882): the attached proxy's run, its size seeded
            None => Vid::open(self.s.get(src).map_err(to_core)?, src, key_ns).map_err(to_core),
        }
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _channels: u16) -> Result<HostAud, timeline_core::render::Error> {
        let m = self.s.get(src).map_err(to_core)?;
        let a = Aud::open_own_said(m, src, key_ns, !self.s.player_said).map_err(to_core)?; // STRIA-CHANNEL-MAP (SR1394): the project's count is a hint; the run delivers its own
        Ok(HostAud { origin: a.origin, rate: a.rate, ch: a.ch, feed: a.feed, rest: Vec::new(), busy_waits: false, src, soft_end: false, end_at: None, next_ns: i64::MIN })
    }
    fn title(&mut self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        (*self.s.title_card_cached(text, style, w, h)).clone()
    }
    fn seq_usable(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| q.usable(n))
    }
    fn seq_exists(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| std::fs::metadata(q.path(n)).is_ok())
    }
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool {
        self.s.seq(src).is_some_and(|q| q.skipped_at(n))
    }
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &timeline_core::render::Error) -> bool {
        self.s.seq(src).is_some_and(|q| q.skip(src, n, &from_core(e.clone())))
    }
    fn seq_kept(&mut self, src: SourceId, n: u64, i: usize) -> Option<(u32, u32, Vec<u8>)> {
        let f = self.s.seq(src)?.held_frame(n, i, 0)?;
        rgba_of(f)
    }
    fn seq_read(&mut self, src: SourceId, n: u64, i: usize) -> Result<(u32, u32, Vec<u8>), timeline_core::render::Error> {
        let f = seq_read_n(self.s, src, n, i).map_err(to_core)?;
        rgba_of(f).ok_or_else(|| timeline_core::render::Error::Decode(format!("image sequence reel={} frame {n}: not RGBA", src.0)))
    }
    fn event(&mut self, e: timeline_core::render::Event) {
        match e {
            timeline_core::render::Event::StandIn(id) => self.s.note_stand_in(id),
            timeline_core::render::Event::Size { src, from, to, fit, adopted, switch } => {
                let kind = if switch { "switch" } else { "fit" };
                if adopted {
                    log::info!("[STRIA] :: nle size {} reel={} {}x{} adopted", kind, src.0, from.0, from.1);
                } else {
                    let tok = if fit == SizePolicy::Letterbox { String::new() } else { format!(" fit={}", fit.name()) };
                    log::info!("[STRIA] :: nle size {} reel={} {}x{}->{}x{} scaled{}", kind, src.0, from.0, from.1, to.0, to.1, tok);
                }
            }
        }
    }
}

/// STRIARENDER: a kept / read sequence frame's RGBA.
fn rgba_of(f: Frame) -> Option<(u32, u32, Vec<u8>)> {
    match f.pixels {
        gneiss_pal::dsp::video::Pixels::Rgba(v) => Some((f.width, f.height, v)),
        _ => None,
    }
}

/// STRIARENDER: the host's refusal as the engine's, one to one.
fn to_core(e: RenderError) -> timeline_core::render::Error {
    use timeline_core::render::Error as E;
    match e {
        RenderError::Schedule(x) => E::Schedule(x),
        RenderError::NoSource(s) => E::NoSource(s),
        RenderError::NoStream(s, k) => E::NoStream(s, k),
        RenderError::Demux(x) => E::Demux(x),
        RenderError::Decode(x) => E::Decode(x),
        RenderError::Format { src, rate, channels } => E::Format { src, rate, channels },
        RenderError::Short(s) => E::Short(s),
        RenderError::NoSize => E::NoSize,
        RenderError::Size { src, width, height } => E::Decode(format!("source {} frame {width}x{height}", src.0)),
        RenderError::Edit(x) => E::Decode(format!("{x:?}")),
    }
}

/// STRIARENDER: the engine's refusal as the host's, one to one (the host's budget is unbounded: no `Room`).
pub(crate) fn from_core(e: timeline_core::render::Error) -> RenderError { // STRIAEXPORT C3 (SR1377): crate-visible, the export's refusals map through it
    use timeline_core::render::Error as E;
    match e {
        E::Schedule(x) => RenderError::Schedule(x),
        E::NoSource(s) => RenderError::NoSource(s),
        E::NoStream(s, k) => RenderError::NoStream(s, k),
        E::Demux(x) => RenderError::Demux(x),
        E::Decode(x) => RenderError::Decode(x),
        E::Format { src, rate, channels } => RenderError::Format { src, rate, channels },
        E::Short(s) => RenderError::Short(s),
        E::NoSize => RenderError::NoSize,
        E::Room { what, need, free } => RenderError::Decode(format!("room: {what} need={need} free={free}")),
        // RENDERGUARD (LEDGER SR1400): the core's two refusals of a crafted file's numbers, worded for the person
        E::Size { src: Some(s), w, h, max } => RenderError::Demux(format!("source {} states a {w}x{h} picture; Stria opens a side of 1 to {max} pixels", s.0)),
        E::Size { src: None, w, h, max } => RenderError::Demux(format!("the render size {w}x{h} is refused; a side is 1 to {max} pixels")),
        E::Count { src, what, said, room } => RenderError::Decode(format!("source {}'s {what} claims {said} where {room} fit; refused", src.0)),
        E::Growing { src, what } => RenderError::Demux(format!("source {} is still growing: {what}", src.0)), // LIVEGROW (SR1431)
    }
}

/// RENDERGUARD (SR1400): the two refusals' sentences, pinned.
#[cfg(test)]
mod renderguard_words {
    use timeline_core::render::Error as E;
    use timeline_core::SourceId;

    #[test]
    fn renderguard_from_core_words_name_the_reel() {
        let w = |e| super::from_core(e).to_string();
        assert_eq!(w(E::Size { src: Some(SourceId(3)), w: 70000, h: 2, max: 65536 }), "demux: source 3 states a 70000x2 picture; Stria opens a side of 1 to 65536 pixels");
        assert_eq!(w(E::Size { src: None, w: 0, h: 2, max: 16384 }), "demux: the render size 0x2 is refused; a side is 1 to 16384 pixels");
        assert_eq!(w(E::Count { src: SourceId(1), what: "audio read", said: 1025, room: 1024 }), "decode: source 1's audio read claims 1025 where 1024 fit; refused");
    }
}

// ---- STRIAEXPORT C3 (LEDGER SR1377): the core render's ONE opening, `render`'s and the export's (named tail block) ----
/// The host's source over `sources` and `tl` (the PLAYING view the caller made) and the core renderer over `range` at the
/// project's audio rate (`proxy`: decode attached proxies; an export never does): `render`'s opening, moved here so the
/// export (`nle_export::export_as_with`, through `export_core::drive`) opens the same render.
pub(crate) fn core_render<'a>(tl: &'a Timeline, sources: &'a Sources, range: std::ops::Range<i64>, proxy: bool) -> Result<(Host<'a>, timeline_core::render::Renderer<Host<'a>>), RenderError> {
    use timeline_core::render::{Budget, Options, Renderer};
    let host = Host { s: sources, tl };
    let opt = Options { rate: (sources.audio_rate > 0).then_some(sources.audio_rate), proxy, raster: None, channels: None, ..Default::default() }; // SOURCECADENCE (SR1417): the grid cadence, as before // STRIARENDER C5 (SR1385): the host renders at the programme raster // STRIAPROXYMEDIA (SR882): the sink says whether an attached proxy decodes
    let rr = Renderer::new(tl, range, &host, &SeqRated(sources, tl), Budget::UNBOUNDED, opt).map_err(from_core)?; // STRIASEQFACE (SR9088): the schedule reads each sequence reel's effective rate
    Ok((host, rr))
}

// ---- DEMUX-READ-SPANS (LEDGER SR1427): a reel read through its open file (named tail block) ----

/// A reel's file: bytes in hand (tests, synth, `from_media`) or a source the demuxer reads through.
enum Reel {
    Mem(Vec<u8>),
    At(Arc<dyn gneiss_pal::dsp::demux::ReadAt>),
}

/// DEMUX-READ-SPANS (SR1427): why a reel opened from a path did not: the file (the face prefixes its path) or the
/// media's own refusal, its words exactly as the bytes form says them.
#[derive(Debug)]
pub enum FileError<E> {
    Io(std::io::Error),
    Media(E),
}

impl<E: std::fmt::Display> std::fmt::Display for FileError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileError::Io(e) => write!(f, "{e}"),
            FileError::Media(e) => write!(f, "{e}"),
        }
    }
}

impl Sources {
    /// DEMUX-READ-SPANS (SR1427): [`Sources::add`] from `path`, read through its open file ([`crate::file_at`]), never
    /// held whole. Answers the file's length as it was opened.
    pub fn add_file(&mut self, id: SourceId, path: &std::path::Path) -> Result<u64, FileError<RenderError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        let n = gneiss_pal::dsp::demux::ReadAt::len(&*f);
        self.add_media(id, Media::open_at(f, self.bare_max_secs).map_err(FileError::Media)?); // FILEFACTS (SR1416): `add`'s bare limit
        Ok(n)
    }
    /// LONGPLAY (LEDGER SR1451): [`Sources::add_file`] from a source the face already holds (its own reader: an open file,
    /// a network span, a test's counting reader). Answers its length.
    pub fn add_at(&mut self, id: SourceId, src: Arc<dyn gneiss_pal::dsp::demux::ReadAt>) -> Result<u64, RenderError> {
        let n = src.len();
        self.add_media(id, Media::open_at(src, self.bare_max_secs)?);
        Ok(n)
    }
    /// DEMUX-READ-SPANS (SR1427): [`Sources::set_proxy`] from `path`, read through its open file.
    pub fn set_proxy_file(&self, id: SourceId, path: &std::path::Path) -> Result<(), FileError<ProxyError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        self.set_proxy_media(id, || Media::open_at(f, BARE_MAX_SECS)).map_err(FileError::Media) // as `set_proxy`'s `Media::open`
    }
    /// DEMUX-READ-SPANS (SR1427): [`Sources::relink_check`] of `path`, read through its open file.
    pub fn relink_check_file(&self, id: SourceId, path: &std::path::Path) -> Result<(), FileError<RelinkError>> {
        let f = crate::file_at::open(path).map_err(FileError::Io)?;
        self.relink_check_media(id, || Media::open_at(f, BARE_MAX_SECS)).map_err(FileError::Media) // as `relink_check`'s `Media::open`
    }
}

// ---- FILEFACTS (LEDGER SR1416): a bare audio file through the Player's own decoder (named tail block) ----

/// FILEFACTS (SR1416): the longest bare audio file [`Sources::add`] opens unless the caller says ([`Sources::set_bare_max_secs`]):
/// a stated or counted length past it is refused by name, and a count stops there (its cost bounded).
pub const BARE_MAX_SECS: u64 = 24 * 3600;
/// FILEFACTS (SR1416): the rates a bare file may state (beyond: refused by name; the resampler's cost scales with it).
pub const BARE_RATES: std::ops::RangeInclusive<u32> = 1..=768_000;
/// FILEFACTS (SR1416): the channel counts a bare file may state, the WAV door's own (demux_core wav.rs: 1..=8).
pub const BARE_CHANNELS: std::ops::RangeInclusive<u16> = 1..=8;
/// Frames per block a bare run hands on (and the one scratch buffer a count or a pre-roll decodes into).
const BARE_BLOCK: usize = 4096;
/// DEMUX-READ-SPANS (SR1427) x FILEFACTS (SR1416): the head a reel opened from a path is asked `bare_of` with (its
/// predicates read at most 64 B: `demux::probe` 8, `wav::is_wav` 12, `audio_core::sniff` 64).
const BARE_HEAD: u64 = 4096;

/// FILEFACTS (SR1416): the one predicate (audio_core's `bare_format`, the five formats, no MP3 guess for unknown bytes),
/// asked only of bytes no container demuxer and no WAV door takes.
fn bare_of(bytes: &[u8]) -> Option<ac::Format> {
    if gneiss_pal::dsp::demux::probe(bytes).is_some() || gneiss_pal::dsp::demux::wav::is_wav(bytes) { return None; }
    ac::bare_format(bytes)
}

/// FILEFACTS (SR1416): a bare audio file's facts, read once at open from audio_core's decoder.
pub(crate) struct Bare {
    /// BARE-DOOR-READER (SR1453): the file's source, read through the ONE `file_at::Reader` (never held whole), and its length.
    src: crate::media_open::BareSrc,
    file_bytes: u64,
    codec: ac::Codec,
    rate: u32,
    ch: usize,
    /// Its length in frames: the container's statement, else learnt by the decoder's own index walk, else counted by a decode.
    frames: u64,
    /// The decoder's seek restarts sample-exactly for this codec (measured: suites.md), so a run opens through it; else a
    /// run decodes from the top and drops up to its start (exact, its cost the distance).
    seeks: bool,
    /// MP3-FAST (SR1440): the MP3's header walk, made once at open and adopted by every run (no second walk).
    walk: Option<ac::mp3::Walk>,
}

impl Bare {
    fn decoder(&self) -> Result<ac::Decoder, String> {
        self.src.decoder().map_err(|e| bare_fault(&self.src, e))
    }
    /// Its length in ns (floor).
    fn ns(&self) -> u64 {
        (self.frames as u128 * 1_000_000_000 / self.rate.max(1) as u128) as u64
    }
    fn codec_name(&self) -> &'static str {
        match self.codec {
            ac::Codec::Pcm => "pcm",
            ac::Codec::Flac => "flac",
            ac::Codec::Opus => "opus",
            ac::Codec::Vorbis => "vorbis",
            ac::Codec::Mp3 => "mp3",
            ac::Codec::Aac => "aac",
            #[allow(unreachable_patterns)]
            _ => "audio",
        }
    }
}

/// A decoder's refusal, or the file's read fault behind it, by name.
fn bare_fault(src: &crate::media_open::BareSrc, e: ac::Error) -> String {
    match src.take_fault() {
        Some(f) => gneiss_pal::dsp::demux::Error::Read(f).to_string(),
        None => e.to_string(),
    }
}

/// FILEFACTS (SR1416): a length the decoder's own index walk learns (ADTS's header walk, Ogg's last granule) by a seek past
/// the limit; the Player's decoder (`given`) is never moved: a fresh one walks instead.
fn bare_learnt(src: &crate::media_open::BareSrc, dec: &mut ac::Decoder, given: bool, max_secs: u64) -> Option<u64> {
    let ms = max_secs.saturating_add(1).saturating_mul(1000);
    if given {
        let mut p = src.decoder().ok()?;
        p.seek(ms).ok().flatten().and_then(|_| p.info().frames)
    } else {
        dec.seek(ms).ok().flatten().and_then(|_| dec.info().frames)
    }
}

/// FILEFACTS (SR1416): the codecs whose audio_core seek restarts sample-exactly (an independent frame, or a pre-roll that
/// rebuilds all of the decoder's state): PCM (AIFF), FLAC, Vorbis (one packet of overlap) and AAC-LC (one frame of
/// overlap; not HE-AAC, whose SBR state the pre-roll is not proven to rebuild). MP3 (a bit reservoir up to 511 bytes
/// back and seek points that are estimates without a VBRI table) and Opus (a pre-roll that converges, not exact) decode
/// from the top. `sbr`: the output rate is twice the ADTS header's (implicit SBR).
pub(crate) fn bare_seeks(codec: ac::Codec, sbr: bool) -> bool { // DEMUX-READ-SPANS-PLAYER (SR1437): the Player's bare seek asks this ONE predicate too
    matches!(codec, ac::Codec::Pcm | ac::Codec::Flac | ac::Codec::Vorbis | ac::Codec::Mp3) || (codec == ac::Codec::Aac && !sbr) // MP3-FAST (SR1440): MP3 restarts exactly from its walk's table
}

/// The sampling rate an ADTS header states (`None`: not ADTS at the top).
pub(crate) fn adts_rate(b: &[u8]) -> Option<u32> {
    const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
    (b.len() >= 3 && b[0] == 0xFF && b[1] & 0xF6 == 0xF0).then(|| RATES.get(((b[2] >> 2) & 15) as usize).copied()).flatten()
}

impl Media {
    /// FILEFACTS (SR1416): the third door. The rate and channels are refused outside [`BARE_RATES`] / [`BARE_CHANNELS`]
    /// by name; the length is the container's statement, else what the decoder's index walk learns (ADTS, Ogg), else a
    /// counting decode into one block buffer (never the whole PCM held) that stops past `max_secs` (refused by name).
    fn open_bare(bytes: Vec<u8>, format: ac::Format, max_secs: u64) -> Result<Media, RenderError> {
        let len = bytes.len() as u64;
        Media::open_bare_src(crate::media_open::BareSrc::new(Arc::new(bytes)), len, format, max_secs, None, None)
    }
    /// BARE-DOOR-READER (PLAYERFACE SR1453): the third door over a bare file's source (`file_at::Reader`, never whole).
    /// `opened`: the decoder the Player's one open made (its MP3 walk is then the one both share: a second `length` reads
    /// nothing); `None`: the door opens its own. `known`: the length the Player's open already learnt (its walk or its
    /// count), taken as stated (under the same limit): the file is not walked or counted twice.
    fn open_bare_src(src: crate::media_open::BareSrc, file_bytes: u64, format: ac::Format, max_secs: u64, opened: Option<&mut ac::Decoder>, known: Option<u64>) -> Result<Media, RenderError> {
        let refuse = |what: String| RenderError::Demux(format!("bare audio ({}): {what}", format.name()));
        let mut own;
        let given = opened.is_some();
        let dec: &mut ac::Decoder = match opened {
            Some(d) => d,
            None => {
                own = src.decoder().map_err(|e| refuse(bare_fault(&src, e)))?;
                &mut own
            }
        };
        let info = dec.info();
        if !BARE_RATES.contains(&info.rate) {
            return Err(refuse(format!("{} Hz, outside {}..={} Hz", info.rate, BARE_RATES.start(), BARE_RATES.end())));
        }
        if !BARE_CHANNELS.contains(&info.channels) {
            return Err(refuse(format!("{} channels, outside {}..={}", info.channels, BARE_CHANNELS.start(), BARE_CHANNELS.end())));
        }
        // RENDER-CHANNEL-MAP-ALL (SR1463), condition (a): the map reads WAVE order; AIFF 1.3 states 3 channels as L R C
        // (WAVE's) but 4 as quad OR L C R S and 6 as L Lc C R Rc S: an order that cannot be proven is refused by name,
        // never mapped wrongly (owed: CHANNEL-LAYOUT-MASK)
        if format == ac::Format::Aiff && info.channels >= 4 {
            return Err(refuse(format!("{} channels: an AIFF's order for that count is not WAVE's (AIFF 1.3), so it is not mapped", info.channels)));
        }
        let max_frames = max_secs.saturating_mul(info.rate as u64);
        let too_long = |frames: u64| refuse(format!("at least {frames} frames ({} s), more than the limit of {max_secs} s", frames / info.rate as u64));
        let mut walk = None;
        let frames = if let Some(f) = known {
            walk = dec.walked(); // MP3-FAST: the Player's walk, shared (None for other codecs)
            f
        } else if info.codec == ac::Codec::Mp3 {
            // MP3-FAST (LEDGER SR1439): what a full decode delivers, by audio_core's header walk under the caller's cap
            match dec.length(max_frames).map_err(|e| refuse(e.to_string()))? {
                Some(f) => { walk = dec.walked(); f }
                None => return Err(too_long(max_frames.saturating_add(1))),
            }
        } else { match info.frames {
            Some(f) => f,
            None => match bare_learnt(&src, dec, given, max_secs) { // past the limit: a walk that learns the length (ADTS, Ogg) says so
                Some(f) => f,
                None => {
                    let mut dec = src.decoder().map_err(|e| refuse(bare_fault(&src, e)))?;
                    let mut buf = vec![0f32; BARE_BLOCK * info.channels as usize];
                    let mut n = 0u64;
                    loop {
                        let k = dec.next(&mut buf).map_err(|e| refuse(e.to_string()))?;
                        if k == 0 { break; }
                        n += k as u64;
                        if n > max_frames { return Err(too_long(n)); }
                    }
                    n
                }
            },
        } };
        if frames > max_frames { return Err(too_long(frames)); }
        let sbr = format == ac::Format::Adts && adts_rate(&src.head(3)).is_some_and(|r| info.rate == 2 * r);
        let bare = Bare { src, file_bytes, codec: info.codec, rate: info.rate, ch: info.channels as usize, frames, seeks: bare_seeks(info.codec, sbr), walk };
        // the empty one-track table every track-fact reader (peaks, facts, the edit-list lay) reads the rate and channels from
        let demux = Demuxer::open_wav(bare_table(info.rate, info.channels)).map_err(|e| refuse(e.to_string()))?;
        let audio = demux.tracks().iter().position(|t| t.kind == TrackKind::Audio);
        Ok(Media { demux, video: None, audio, v0: 0, a0: 0, sets: Default::default(), park: Default::default(), bare: Some(Arc::new(bare)), live: None, table_fault: Default::default() })
    }
}

/// A RIFF/WAVE of ONE silent frame (the WAV door refuses none): 16-bit PCM at `rate` x `ch`. Only its track's facts are
/// read; the length, the runs and the bytes are the bare file's.
fn bare_table(rate: u32, ch: u16) -> Vec<u8> {
    let data = ch as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&ch.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate.saturating_mul(ch as u32 * 2)).to_le_bytes());
    w.extend_from_slice(&(ch * 2).to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    w.resize(44 + data as usize, 0);
    w
}

/// FILEFACTS (SR1416): where an audio run's blocks come from: a demuxer's packets through the track's decoder, or a bare
/// audio file through audio_core's own decoder (the Player's).
enum Feed {
    Packets { cursor: Demuxer, dec: Box<dyn AudioTrackDecoder>, track_id: u32, live: Option<LiveRun> },
    Bare(BareRun),
}

/// DEMUX-READ-SPANS (SR1427) x FILEFACTS (SR1416): why a feed gave no block, its kind kept: a read fault of the reel
/// (the demuxer's, named: "read failed: the file changed since it was opened ...") is never folded into a decode string.
#[derive(Debug)]
enum FeedError {
    Demux(String),
    Decode(String),
    /// PLAYERFACE (SR1455, C6): a transient `Busy` read (its words as `Demux` gave them; the cursor kept).
    Busy(String),
    /// PLAYERFACE (SR1457): a live source's buffered end: not yet.
    NotYet,
}

impl From<FeedError> for RenderError {
    fn from(e: FeedError) -> RenderError {
        match e {
            FeedError::Demux(w) | FeedError::Busy(w) => RenderError::Demux(w),
            FeedError::Decode(w) => RenderError::Decode(w),
            FeedError::NotYet => RenderError::Demux(String::from("live: not yet")),
        }
    }
}

impl From<FeedError> for timeline_core::render::Error {
    fn from(e: FeedError) -> timeline_core::render::Error {
        match e {
            FeedError::Demux(w) | FeedError::Busy(w) => timeline_core::render::Error::Demux(w),
            FeedError::Decode(w) => timeline_core::render::Error::Decode(w),
            FeedError::NotYet => timeline_core::render::Error::Demux(String::from("live: not yet")),
        }
    }
}

impl Feed {
    fn next_block(&mut self) -> Result<Option<gneiss_pal::dsp::audio_track::AudioBlock>, FeedError> {
        match self {
            Feed::Packets { cursor, dec, track_id, live } => loop {
                let next = cursor.try_next_packet().map_err(|e| match e {
                    gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(_)) => FeedError::Busy(e.to_string()),
                    e => FeedError::Demux(e.to_string()),
                });
                match next? { // DEMUX-READ-SPANS (SR1427): a read fault named, the cursor kept
                    Some(p) if p.track == *track_id => {
                        if let Some(l) = live.as_mut() {
                            l.last_dts = Some(p.dts); // SR1457
                        }
                        return dec.decode(&p).map(Some).map_err(|e| FeedError::Decode(e.to_string()));
                    }
                    Some(_) => {}
                    None if live.is_some() => match live.as_mut().expect("live").resume(cursor) {
                        LiveEnd::Continue => {}
                        LiveEnd::NotYet => return Err(FeedError::NotYet), // SR1457: a growing source's buffered end
                        LiveEnd::Ended => {
                            *live = None;
                            return Ok(None);
                        }
                    },
                    None => return Ok(None),
                }
            },
            Feed::Bare(r) => r.next_block(),
        }
    }
    fn stood_in(&self) -> bool {
        matches!(self, Feed::Packets { dec, .. } if dec.name() == "stand-in")
    }
}

/// FILEFACTS (SR1416): one run over a bare file, its next block starting at output sample `at`.
pub(crate) struct BareRun {
    /// SR1455: the file's source, asked for its read fault when the decoder stops.
    src: crate::media_open::BareSrc,
    dec: ac::Decoder,
    at: u64,
    rate: u32,
    ch: usize,
    buf: Vec<f32>,
}

impl BareRun {
    /// A run whose first block starts at sample `start`: through the decoder's seek where it restarts exactly
    /// ([`Bare::seeks`] and the point `exact`), else from the top; then the samples up to `start` decoded and dropped.
    fn open(b: &Bare, start: u64) -> Result<BareRun, String> {
        let mut dec = b.decoder()?;
        if let Some(w) = &b.walk { dec.adopt(w.clone()); }
        let mut at = 0u64;
        if b.seeks && start > 0 {
            match dec.seek_sample(start).map_err(|e| e.to_string())? { // MP3-FAST (SR1440): to the sample, no millisecond rounding
                Some(p) if p.exact => at = p.landed,
                Some(_) => dec = b.decoder()?,
                None => {}
            }
        }
        let mut r = BareRun { dec, at, rate: b.rate, ch: b.ch, buf: vec![0f32; BARE_BLOCK * b.ch], src: b.src.clone() };
        while r.at < start {
            let want = ((start - r.at) as usize).min(BARE_BLOCK);
            let n = r.dec.next(&mut r.buf[..want * r.ch]).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            r.at += n as u64;
        }
        Ok(r)
    }
    /// The next block; a decoder that stops on the file's read fault names the fault (the editor's "read failed: ..."
    /// words, `Demux`), never a decode string (PLAYERFACE SR1455: what the old Player's bare road said).
    fn next_block(&mut self) -> Result<Option<gneiss_pal::dsp::audio_track::AudioBlock>, FeedError> {
        let n = match self.dec.next(&mut self.buf) {
            Ok(n) => n,
            Err(e) => {
                return Err(match self.src.take_fault() {
                    Some(f) => FeedError::Demux(gneiss_pal::dsp::demux::Error::Read(f).to_string()),
                    None => FeedError::Decode(e.to_string()),
                })
            }
        };
        if n == 0 { return Ok(None); }
        let pts_ns = (self.at as i128 * 1_000_000_000 / self.rate as i128) as i64;
        self.at += n as u64;
        Ok(Some(gneiss_pal::dsp::audio_track::AudioBlock { pts_ns, sample_rate: self.rate, channels: self.ch as u16, samples: self.buf[..n * self.ch].to_vec() }))
    }
}

impl Sources {
    /// FILEFACTS (SR1416): the longest bare audio file [`Sources::add`] opens from now on (seconds).
    pub fn set_bare_max_secs(&mut self, secs: u64) {
        self.bare_max_secs = secs;
    }
}

// ---- PLAYERFACE (LEDGER SR1454's road; SR1465's profile): the Player's renderer (named tail block) ----

/// PLAYERFACE (SR1454): the Player's one-clip timeline and Sources, OWNED (the Player holds its road), lending the editor's
/// [`Host`] for each call; every answer is `Host`'s.
pub(crate) struct OwnedHost {
    parts: (Timeline, Sources),
    /// PLAYERFACE (SR1454): a reel whose track states no size and that the test-pattern stand-in draws: the stand-in's
    /// own size (`TestPattern`: the track's sides, at least 64 x 48), what its pictures are (the old Player showed them).
    stand_in_size: Vec<(SourceId, (u32, u32))>,
    /// PLAYERFACE (SR1454): which decoder made the picture last presented (0 none yet, 1 real, 2 stand-in).
    shown: Arc<std::sync::atomic::AtomicU8>,
    /// PLAYERFACE (SR1455): where the sound's real samples end (ns after the stream's origin; `i64::MAX`: not yet known).
    sound_end: Arc<std::sync::atomic::AtomicI64>,
}

impl OwnedHost {
    fn host(&self) -> Host<'_> {
        Host { s: &self.parts.1, tl: &self.parts.0 }
    }
}

impl SourceIndex for OwnedHost {
    fn duration(&self, src: SourceId) -> Option<i64> {
        self.host().duration(src)
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        self.host().keyframe_ns(src, kind, t_ns)
    }
    fn picture_times(&self, src: SourceId, from_ns: i64, to_ns: i64) -> Option<Vec<i64>> {
        self.host().picture_times(src, from_ns, to_ns)
    }    /// PLAYERFACE (SR1457): a live source's buffered end at `at_ns` (its clock: ns after each stream's origin), the
    /// MINIMUM over its tracks; `None` in a gap or past the end (LIVEPLAY's contract).
    fn buffered(&self, src: SourceId, at_ns: i64) -> Option<i64> {
        match self.parts.1.get(src).ok().and_then(|m| m.live.as_ref()) {
            Some(l) => l.buffered_end(at_ns),
            None => Some(i64::MAX),
        }
    }
}

impl timeline_core::render::Source for OwnedHost {
    type V = Vid;
    type A = HostAud;
    fn facts(&self, tl: &Timeline, src: SourceId) -> Option<timeline_core::render::Facts> {
        let mut f = self.host().facts(tl, src)?;
        if let (Some(v), Some(&(_, (w, h)))) = (f.video.as_mut(), self.stand_in_size.iter().find(|(id, _)| *id == src)) {
            (v.w, v.h, v.pic_bytes) = (w, h, w as usize * h as usize * 4);
        }
        // PLAYERFACE (SR1455; STRIARENDER-PREROLL-HOST for the Player): a container's audio track opens 100 ms before the
        // frame it needs and discards them, as the old Player's seek did (a reset Opus / AAC decoder re-converges); a bare
        // file restarts at the sample (its own exact seek, as before)
        if let (Some(a), Ok(m)) = (f.audio.as_mut(), self.parts.1.get(src)) {
            if m.bare.is_none() {
                a.preroll = (PLAYER_AUDIO_PREROLL_NS as u64 * a.rate as u64 / 1_000_000_000) as u32;
            }
        }
        Some(f)
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, proxy: bool) -> Result<Vid, timeline_core::render::Error> {
        let mut v = self.host().open_video(src, key_ns, proxy)?;
        v.planes = true; // RENDER-PLANES-HOST (SR1454): the Player's runs offer planes
        v.shown = Some(self.shown.clone()); // PLAYERFACE (SR1454): its presented pictures say which decoder made them
        v.busy_waits = true; // PLAYERFACE (SR1454, C6): a transient Busy is "not yet", never the stop
        Ok(v)
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, channels: u16) -> Result<HostAud, timeline_core::render::Error> {
        let mut a = self.host().open_audio(src, key_ns, channels)?;
        a.busy_waits = true; // PLAYERFACE (SR1455, C6): a transient Busy is "not yet", never the stop
        a.soft_end = true; // PLAYERFACE (SR1455): past its last sample, silence to the clip's stated end
        a.end_at = Some(self.sound_end.clone()); // ... and the Player told where the real samples ended
        Ok(a)
    }
    fn title(&mut self, text: &str, style: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        self.host().title(text, style, w, h)
    }
    fn seq_usable(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_usable(src, n)
    }
    fn seq_exists(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_exists(src, n)
    }
    fn seq_skipped(&self, src: SourceId, n: u64) -> bool {
        self.host().seq_skipped(src, n)
    }
    fn seq_skip(&mut self, src: SourceId, n: u64, e: &timeline_core::render::Error) -> bool {
        self.host().seq_skip(src, n, e)
    }
    fn seq_kept(&mut self, src: SourceId, n: u64, i: usize) -> Option<(u32, u32, Vec<u8>)> {
        self.host().seq_kept(src, n, i)
    }
    fn seq_read(&mut self, src: SourceId, n: u64, i: usize) -> Result<(u32, u32, Vec<u8>), timeline_core::render::Error> {
        self.host().seq_read(src, n, i)
    }
    fn event(&mut self, e: timeline_core::render::Event) {
        self.host().event(e)
    }
    /// PLAYERFACE (SR1457): a live source grows until endOfStream, then is Ended; a file is Fixed.
    fn growth(&self, src: SourceId) -> timeline_core::render::Growth {
        use timeline_core::render::Growth;
        match self.parts.1.get(src).ok().and_then(|m| m.live.as_ref()) {
            Some(l) if l.ended.load(std::sync::atomic::Ordering::Relaxed) => Growth::Ended,
            Some(_) => Growth::Growing,
            None => Growth::Fixed,
        }
    }
}

/// PLAYERFACE: the Player's renderer over its one-clip timeline ([`Sources::from_opened`]): source cadence (the source's
/// own picture times), windowed (LONGPLAY: a 2 s horizon, 1 s kept behind), from `from` (ns) to the end. A seek is a new
/// road from the target over the same parts (LONGPLAY-SEEK: no in-renderer seek; [`PlayerRoad::into_parts`]).
/// PLAYERFACE (SR1454, the coordinator's ruling): where source cadence refuses the file's edit list (a clip at another
/// speed or reversed: `CadenceRefusal::Speed` / `Reverse`), the road falls back to GRID cadence for that file, on the same
/// list re-laid at the stream's own frame rate ([`regrid`]), rather than refusing a playable file.
pub struct PlayerRoad {
    src: OwnedHost,
    r: timeline_core::render::Renderer<OwnedHost>,
    /// The video track's clips and the timeline's tick (a shown step's source time: `Clip::src_at`).
    clips: Vec<timeline_core::Clip>,
    tb: Timebase,
    cadence: timeline_core::render::Cadence,
}

/// PLAYERFACE (SR1455): a container audio track's pre-roll on the Player's road (the old Player's `AUDIO_PREROLL_NS`).
pub const PLAYER_AUDIO_PREROLL_NS: i64 = 100_000_000;

/// PLAYERFACE: the road's horizon and keep-back (ns).
pub const PLAYER_WINDOW_NS: i64 = 2_000_000_000;
pub const PLAYER_KEEP_BACK_NS: i64 = 1_000_000_000;

/// PLAYERFACE (SR1454): the Player's one-clip timeline re-laid at the video stream's own frame rate (its sample count over
/// its duration, rounded, 1..=240; an NTSC cadence adopted as `from_media` adopts it): GRID cadence's tick.
fn regrid(parts: (Timeline, Sources)) -> Result<(Timeline, Sources), RenderError> {
    let (_, mut s) = parts;
    let id = SourceId(0);
    let fps = {
        let m = s.get(id)?;
        let (i, _) = m.stream(Kind::Video).ok_or(RenderError::NoStream(id, Kind::Video))?;
        let t = &m.demux.tracks()[i];
        let (n, d) = (t.sample_count as u128, t.duration_ns as u128);
        if n > 0 && d > 0 { ((n * 1_000_000_000 + d / 2) / d).clamp(1, 240) as u32 } else { 25 }
    };
    let mut tl = Timeline::new(fps);
    s.tb = tl.tb;
    s.applied.clear();
    s.ntsc_adopt(id, &mut tl);
    let tl = s.lay_whole(tl, "P", id)?;
    Ok((tl.link_av(), s))
}

impl PlayerRoad {
    /// The road over `parts` from `from` (ns); refused by name, the parts handed back with the refusal.
    pub fn open(parts: (Timeline, Sources), from: i64) -> Result<PlayerRoad, ((Timeline, Sources), RenderError)> {
        use timeline_core::render::{Cadence, Error as E};
        use timeline_core::schedule::{CadenceRefusal as R, ScheduleError as S};
        match Self::open_at(parts, from, Cadence::Source) {
            Err((parts, E::Schedule(S::Cadence(R::Speed(_) | R::Reverse(_))))) => match regrid(parts) {
                Ok(grid) => Self::open_at(grid, from, Cadence::Grid).map_err(|(p, e)| (p, from_core(e))),
                Err(e) => Err(((Timeline::new(25), Sources::new(&Timeline::new(25))), e)),
            },
            r => r.map_err(|(p, e)| (p, from_core(e))),
        }
    }
    fn open_at(mut parts: (Timeline, Sources), from: i64, cadence: timeline_core::render::Cadence) -> Result<PlayerRoad, ((Timeline, Sources), timeline_core::render::Error)> {
        use timeline_core::render::{Budget, Options, Renderer};
        // RENDER-SIZE-FOLLOW (SR1464) for the Player: its one reel ADOPTS each picture's own size (a stream that changes
        // size mid-way is shown at the new size, as the old Player showed it), never fitted into the first
        for x in parts.0.sources.iter_mut() {
            x.size_policy = SizePolicy::Adopt;
        }
        parts.1.player_said = true; // SR1455: the Player's open said its audio stand-in line
        let tb = parts.0.tb;
        let clips = parts.0.tracks.iter().find(|t| t.kind == Kind::Video).map(|t| t.clips.clone()).unwrap_or_default();
        let stand_in_size = parts.0.sources.iter().filter_map(|x| {
            let m = parts.1.get(x.id).ok()?;
            let t = &m.demux.tracks()[m.video?];
            (t.width == 0 || t.height == 0).then_some(())?;
            decoder_for(t).is_err().then_some((x.id, (t.width.max(64), t.height.max(48))))
        }).collect();
        let src = OwnedHost { parts, stand_in_size, shown: Default::default(), sound_end: Arc::new(std::sync::atomic::AtomicI64::new(i64::MAX)) };
        // the Player hears stereo (SR1455: its device stage, meters and stretch are two-channel), at the source's own rate
        let opt = Options { cadence, channels: Some(2), window: Some(tb.from_ns(PLAYER_WINDOW_NS).max(1)), keep_back: Some(tb.from_ns(PLAYER_KEEP_BACK_NS)), ..Default::default() };
        let tl = &src.parts.0;
        // the tick at or before `from`; at or past the end, the last tick (a seek past the last picture shows it, as the old
        // Player did)
        let start = { let k = tb.from_ns(from); if tb.to_ns(k) > from { k - 1 } else { k } }.clamp(0, (tl.end_playing() - 1).max(0));
        match Renderer::new(tl, start..tl.end_playing(), &src, &SeqRated(&src.parts.1, tl), Budget::UNBOUNDED, opt) {
            Ok(r) => Ok(PlayerRoad { src, r, clips, tb, cadence }),
            Err(e) => Err((src.parts, e)),
        }
    }
    /// PLAYERFACE (SR1455): where the sound's real samples end, ns of programme (a one-segment reel: its stream's time),
    /// once a run has met it; the road hands silence past it to the clip's stated end.
    pub fn sound_end(&self) -> Option<i64> {
        Some(self.src.sound_end.load(std::sync::atomic::Ordering::Relaxed)).filter(|&e| e != i64::MAX)
    }
    /// The steps the road has dropped (a late refresh's earlier pictures, never presented).
    pub fn dropped(&self) -> u64 {
        self.r.report().dropped
    }
    /// The cadence the road steps at (Source, or Grid where the file's edit list refused it).
    pub fn cadence(&self) -> timeline_core::render::Cadence {
        self.cadence
    }
    /// The timeline's tick and the video track's clips (what a shown step's source time is read from).
    pub fn programme(&self) -> (Timebase, &[timeline_core::Clip]) {
        (self.tb, &self.clips)
    }
    /// The one-clip timeline and the Sources it plays.
    pub fn parts(&self) -> &(Timeline, Sources) {
        &self.src.parts
    }
    /// The parts back (a seek opens a new road over them).
    pub fn into_parts(self) -> (Timeline, Sources) {
        self.src.parts
    }
    /// The picture due at `now` (ns; `None`: the next, never dropped) to `sink` (its times in the timeline's ticks).
    pub fn video(&mut self, now: Option<i64>, sink: &mut dyn timeline_core::render::FrameSink) -> Result<timeline_core::render::Video, RenderError> {
        let tb = self.tb;
        let now = now.map(|t| { let k = tb.from_ns(t); if tb.to_ns(k) > t { k - 1 } else { k } }); // the tick at or before `now` (`from_ns` rounds)
        self.src.shown.store(0, std::sync::atomic::Ordering::Relaxed);
        self.r.video(&mut self.src, now, sink).map_err(from_core)
    }
    /// PLAYERFACE (SR1454): whether the real decoder (true) or the stand-in (false) made the picture the last `video` call
    /// presented (`None`: it presented none).
    pub fn shown_real(&self) -> Option<bool> {
        match self.src.shown.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
    /// The live sound from the next unsent frame, as far as `pcm` takes.
    pub fn sound(&mut self, pcm: &mut dyn timeline_core::render::PcmSink) -> Result<timeline_core::render::Sound, RenderError> {
        self.r.sound(&mut self.src, pcm).map_err(from_core)
    }
    /// The sound format (rate, channels), when the timeline has sound.
    pub fn format(&self) -> Option<(u32, u16)> {
        self.r.format()
    }
}

// ---- PLAYERFACE (LEDGER SR1457): the live (MSE) source on the Player's road (named tail block) ----

/// PLAYERFACE (SR1457): a live source: the current rebuilt demuxer (every buffered frame), its generation (each refresh
/// one more), each stream's buffered ranges (ns after the stream's origin) and endOfStream.
pub(crate) struct LiveSlot {
    demux: std::sync::Mutex<Demuxer>,
    generation: std::sync::atomic::AtomicU64,
    ended: std::sync::atomic::AtomicBool,
    ranges: std::sync::Mutex<Vec<Vec<(i64, i64)>>>,
}

impl LiveSlot {
    fn new(d: &Demuxer, ended: bool) -> LiveSlot {
        LiveSlot { ranges: std::sync::Mutex::new(live_ranges(d)), demux: std::sync::Mutex::new(d.share()), generation: Default::default(), ended: std::sync::atomic::AtomicBool::new(ended) }
    }
    fn set(&self, d: &Demuxer, ended: bool) {
        *self.ranges.lock().expect("ranges") = live_ranges(d);
        *self.demux.lock().expect("demux") = d.share();
        self.ended.store(ended, std::sync::atomic::Ordering::Relaxed);
        self.generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    /// The end of the buffered stretch holding `at_ns` (exclusive), the minimum over the streams; `None`: not buffered.
    fn buffered_end(&self, at_ns: i64) -> Option<i64> {
        let r = self.ranges.lock().expect("ranges");
        r.iter().map(|t| t.iter().find(|&&(a, b)| a <= at_ns && at_ns < b).map(|&(_, b)| b)).try_fold(i64::MAX, |m, e| e.map(|e| m.min(e)))
    }
}

/// Each stream's buffered ranges (video, then audio; ns after its own first pts): a sample's [pts, pts + duration),
/// joined to the next when the gap is no wider than the frame's own duration (1 ms at least), as the MSE track buffer
/// joins them.
fn live_ranges(d: &Demuxer) -> Vec<Vec<(i64, i64)>> {
    let mut out = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let Some(i) = d.tracks().iter().position(|t| t.kind == kind) else { continue };
        let t = &d.tracks()[i];
        let mut v: Vec<(i64, i64)> = held_track(d, i).map(|s| (t.to_ns(s.pts), t.to_ns(s.pts + s.duration as i64))).collect(); // TABLE-CALLERS (SR1508): a live source is in memory
        v.sort_unstable();
        let o = v.first().map_or(0, |x| x.0);
        let mut r: Vec<(i64, i64)> = Vec::new();
        for (a, b) in v {
            let tol = (b - a).max(1_000_000);
            match r.last_mut() {
                Some(l) if a - o <= l.1 + tol => l.1 = l.1.max(b - o),
                _ => r.push((a - o, b - o)),
            }
        }
        out.push(r);
    }
    out
}

/// PLAYERFACE (SR1457): a run of a live source: where it continues when its cursor runs out.
pub(crate) struct LiveRun {
    slot: Arc<LiveSlot>,
    generation: u64,
    track_index: usize,
    /// The run's open target (absolute ns) while nothing was delivered.
    key: i64,
    /// The last delivered packet's dts.
    last_dts: Option<i64>,
}

/// What a live run's cursor does at its end.
pub(crate) enum LiveEnd {
    /// A newer demuxer: the cursor now reads it, after the last delivered packet.
    Continue,
    /// Nothing newer and the stream grows: not yet.
    NotYet,
    /// endOfStream and nothing newer: the run's end.
    Ended,
}

impl LiveRun {
    fn new(slot: Arc<LiveSlot>, track_index: usize, key: i64) -> LiveRun {
        let generation = slot.generation.load(std::sync::atomic::Ordering::Relaxed);
        LiveRun { slot, generation, track_index, key, last_dts: None }
    }
    fn resume(&mut self, cursor: &mut Demuxer) -> LiveEnd {
        let g = self.slot.generation.load(std::sync::atomic::Ordering::Relaxed);
        if g == self.generation {
            return if self.slot.ended.load(std::sync::atomic::Ordering::Relaxed) { LiveEnd::Ended } else { LiveEnd::NotYet };
        }
        self.generation = g;
        let mut d = self.slot.demux.lock().expect("demux").share();
        match self.last_dts {
            Some(t) => {
                let ti = self.track_index;
                let pos = held(&d).iter().position(|s| s.track_index == ti && s.dts > t).unwrap_or(held(&d).len()); // TABLE-CALLERS (SR1508): a live source is in memory
                d.set_position(pos);
            }
            None => {
                d.seek_track(self.track_index, self.key);
            }
        }
        *cursor = d;
        LiveEnd::Continue
    }
}

impl Sources {
    /// PLAYERFACE (SR1457): source `id` is live: its runs continue in each refreshed demuxer.
    pub(crate) fn make_live(&mut self, id: SourceId, ended: bool) {
        if let Some((_, m)) = self.media.iter_mut().find(|(x, _)| *x == id) {
            m.live = Some(Arc::new(LiveSlot::new(&m.demux, ended)));
        }
    }
    /// PLAYERFACE (SR1457): the live source `id`'s refreshed demuxer (every buffered frame) and endOfStream: the media the
    /// schedule reads is rebuilt over it, the runs continue in it.
    pub(crate) fn refresh_live(&mut self, id: SourceId, demux: Demuxer, ended: bool) -> Result<(), RenderError> {
        let Some(i) = self.media.iter().position(|(x, _)| *x == id) else { return Err(RenderError::NoSource(id)) };
        let slot = self.media[i].1.live.clone();
        let mut m = Media::from_demux(demux)?;
        if let Some(l) = slot {
            l.set(&m.demux, ended);
            m.live = Some(l);
        }
        self.media[i].1 = m;
        Ok(())
    }
}

impl PlayerRoad {
    /// PLAYERFACE (SR1457): the live session's appended data (`demux`, every buffered frame) and endOfStream: the road's
    /// source refreshed and its clip extended to the source's new length (`Renderer::grow`, while it grew).
    pub fn refresh_live(&mut self, demux: Demuxer, ended: bool) -> Result<(), RenderError> {
        let id = SourceId(0);
        let was_growing = timeline_core::render::Source::growth(&self.src, id) == timeline_core::render::Growth::Growing;
        // grow while the source still says Growing (the last append and endOfStream may come together)
        self.src.parts.1.refresh_live(id, demux.share(), false)?;
        if was_growing {
            let idx = SeqRated(&self.src.parts.1, &self.src.parts.0);
            if self.r.grow(&self.src, &idx, id, timeline_core::schedule::MAX_SOURCE_STEPS).map_err(from_core)? {
                self.src.parts.0 = self.r.timeline().clone();
                self.clips = self.src.parts.0.tracks.iter().find(|t| t.kind == Kind::Video).map(|t| t.clips.clone()).unwrap_or_default();
            }
        }
        if ended {
            self.src.parts.1.refresh_live(id, demux, true)?;
        }
        Ok(())
    }
}

impl Sources {
    /// PLAYERFACE (SR1457): the Player's parts made LIVE: the source grows until endOfStream and its one-clip ns timeline is
    /// laid again at its exact buffered length (a live source carries no whole-tick slack: `SourceIndex::duration`).
    pub(crate) fn into_live(parts: (Timeline, Sources)) -> Result<(Timeline, Sources), RenderError> {
        let (_, mut s) = parts;
        let id = SourceId(0);
        s.make_live(id, false);
        let mut tl = Timeline::new(25);
        tl.tb = Timebase::NANOS;
        s.applied.clear();
        let tl = s.lay_whole(tl, "P", id)?;
        Ok((tl.link_av(), s))
    }
}

// ---- TABLE-CALLERS (LEDGER SR1508): the reads of a table in hand, and the editor's first-pts (named tail block) ----

/// TABLE-CALLERS (SR1508): track `ti`'s samples this open HOLDS: an index open's loaded window, or a memory open's whole
/// table. On any other open (a source's table, paged by default: demux_core `OpenOptions::paged_table`) it answers nothing;
/// its readers take demux_core's fallible twins (`try_track_samples`, `first_pts`, `track_bytes`, `sample`).
pub(crate) fn held_track(d: &Demuxer, ti: usize) -> impl Iterator<Item = &gneiss_pal::dsp::demux::Sample> + '_ {
    d.track_samples(ti).filter(move |_| d.indexed() || d.in_memory())
}

/// TABLE-CALLERS (SR1508): [`held_track`] over every track, in decode order (an index open's window, a memory open's table).
pub(crate) fn held(d: &Demuxer) -> &[gneiss_pal::dsp::demux::Sample] {
    if d.indexed() || d.in_memory() { d.samples() } else { &[] }
}

/// TABLE-CALLERS (SR1508): track `i`'s first presented time in ns: demux_core's `first_pts` (memory on a whole or paged
/// table; SR1486), an index open the min over its loaded window as before; `None` without a sample.
pub(crate) fn first_ns(d: &Demuxer, i: usize) -> Option<i64> {
    let tb = d.tracks().get(i)?.timebase;
    if d.indexed() {
        return held_track(d, i).map(|s| tb.to_ns(s.pts)).min();
    }
    d.first_pts(i).ok().flatten().map(|p| tb.to_ns(p))
}

/// TABLE-CALLERS (SR1508): the reel's set index, built once ([`crate::decode_swap::SetIndex::of`]); a read fault refuses
/// the run by its words and keeps nothing, so the next run asks again.
fn set_index(m: &Media, track: &Track) -> Result<Arc<crate::decode_swap::SetIndex>, RenderError> {
    if let Some(i) = m.sets.get() {
        return Ok(i.clone());
    }
    let i = Arc::new(busy_again(|| crate::decode_swap::SetIndex::of(track, &m.demux)).map_err(|e| RenderError::Demux(e.to_string()))?);
    Ok(m.sets.get_or_init(|| i).clone())
}

/// TABLE-CALLERS (SR1508): a table read asked again while its source answers Busy (DEMUX-READ-SPANS-PLAYER's rule,
/// SR1435: Busy is "ask again"), at most [`crate::file_at::BUSY_RETRIES`] more times; then, or on any other fault, the
/// refusal itself.
pub fn busy_again<T>(mut read: impl FnMut() -> Result<T, gneiss_pal::dsp::demux::Error>) -> Result<T, gneiss_pal::dsp::demux::Error> {
    let mut again = 0;
    loop {
        match read() {
            Err(gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(_))) if again < crate::file_at::BUSY_RETRIES => again += 1,
            r => return r,
        }
    }
}
