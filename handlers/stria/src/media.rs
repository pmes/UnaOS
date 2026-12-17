// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Stria's media player (PLAYBACK M3, LEDGER SR26; AUDIOTRACK, SR45; CODEX Amendment II:
//! Stria owns A/V).
//!
//! [`Player`] is the whole pipeline for one stream:
//!
//! ```text
//!  bytes ─▶ dsp::demux::Demuxer ─▶ packets (decode order, tracks merged)
//!            ├─ video ─▶ dsp::video::VideoDecoder ─▶ frame queue (pts order)
//!            │                                      └▶ dsp::avsync::Scheduler ─▶ render::FrameSink (planes or RGBA)
//!            └─ audio ─▶ dsp::audio_track (Opus/Vorbis/AAC/MP3/FLAC/PCM, gapless) ─┐
//!  bytes ─▶ dsp::audio::Decoder (bare MP3/Ogg/FLAC/WAV/AIFF/ADTS file) ─────────────┤
//!                       stereo f32 ─▶ AudioOut (resonance stereo StreamSource) ◀───┘
//!                                     └▶ consumed frames ─▶ AudioClock
//!                       peak L/R per 50 ms ─▶ Player::take_levels (the meters)
//!                       RMS L/R per 50 ms (audio_core::meter) ─▶ Player::take_levels
//!  master clock = audio (when an audio track decodes and an output exists) else wall
//! ```
//!
//! A file with no video track is an **audio-only session**: no frames, the meters instead, and
//! the end comes when the clock passes the last sample. Every audio block is placed on the
//! media timeline sample-accurately — leading samples before the next expected time are dropped
//! (a seek decodes from the keyframe before the target), a gap is filled with silence — so the
//! audio clock and the presentation timeline never disagree. A seek also FLUSHES the device
//! ring (`StreamFeed::flush`), and a pause pauses it, so stale or paused audio is never heard.
//!
//! The player is driven by [`Player::tick`], one call per display refresh; it owns no thread,
//! no window and no device, so the same code runs under a tokio interval (the bus service in
//! `media_bus`), under a headless manual clock (`tools/play-check`), and in tests.

use std::collections::VecDeque;
use std::sync::Arc;

use gneiss_pal::dsp::audio::stretch::Wsola;
use gneiss_pal::dsp::audio::{self as ac, AudioDecoder};
use gneiss_pal::dsp::audio_track::{AudioTrackDecoder, Timing, audio_decoder_for};
use gneiss_pal::dsp::avsync::{Decision, DriftMeter, DriftReport, MasterClock, SchedStats, Scheduler, TimeSource};
use gneiss_pal::dsp::demux::{Demuxer, Packet, Track, TrackKind};
use gneiss_pal::dsp::video::{Frame, Pixels, VideoDecoder, reorder_depth, colour_of};
/// ONEFACE-FRAMESINK step 1 (SR1415): THE picture sink the Player presents through, re-exported for its callers (the same item).
pub use timeline_core::render::{FrameSink, Planes};

/// Audio meters that came due ([`Player::take_levels`]): per [`LEVEL_WINDOW_NS`] window from the first's `pts_ns` on, the
/// peak absolute sample of the left and right channel as played, and (METERPLAYER SR319) the same windows' RMS in dBFS read
/// from `audio_core::meter` at each window's close (floor -96).
pub type Levels = (i64, Vec<[f32; 2]>, Vec<[f64; 2]>);

/// The meter window: 50 ms.
pub const LEVEL_WINDOW_NS: i64 = 50_000_000;

/// The audio device side the player feeds: interleaved STEREO `f32` at the stream's rate.
pub trait AudioOut: Send {
    /// Queue whole L/R frames; returns how many SAMPLES were taken.
    fn push(&mut self, stereo: &[f32]) -> usize;
    /// Source FRAMES the device has consumed since creation (monotonic).
    fn consumed(&self) -> u64;
    /// Drop everything queued and not yet played (a seek).
    fn flush(&mut self) {}
    /// Pause / resume the device side (silence, nothing consumed while paused).
    fn set_paused(&mut self, _paused: bool) {}
}

impl AudioOut for resonance::StreamFeed {
    fn push(&mut self, stereo: &[f32]) -> usize {
        resonance::StreamFeed::push(self, stereo)
    }
    fn consumed(&self) -> u64 {
        resonance::StreamFeed::consumed(self)
    }
    fn flush(&mut self) {
        resonance::StreamFeed::flush(self)
    }
    fn set_paused(&mut self, paused: bool) {
        resonance::StreamFeed::set_paused(self, paused)
    }
}

/// Open a resonance output that plays this stream's audio: a one-node graph (a stereo
/// StreamSource) on the default device. `None` when there is no device (headless hosts): the
/// caller then runs on the wall clock. The engine must be kept alive as long as the feed is used.
pub fn resonance_out(sample_rate: u32) -> Option<(resonance::AudioEngine, resonance::StreamFeed)> {
    let (src, feed) = resonance::stream_pair_channels(sample_rate, 2, sample_rate as usize / 2);
    let mut g = resonance::AudioGraph::new(sample_rate as f64);
    g.add_node(Box::new(src));
    match resonance::AudioEngine::new(g) {
        Ok((engine, _handle)) => Some((engine, feed)),
        Err(e) => {
            log::warn!("[STRIA] :: no audio device for media ({e}); wall clock");
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub duration_ns: u64,
    pub width: u32,
    pub height: u32,
    /// Codec names as the container spells them ("" when absent).
    pub video: String,
    pub audio: String,
    /// False when frames are the labelled test-pattern stand-in.
    pub real_video: bool,
    /// The video decoder's name ("test-pattern", "test-pattern (stand-in)", ...; "" audio-only).
    pub video_decoder: String,
    /// HEVCLEVELLINE (SR368): the video's `profile=<name> tier=<main|high> level=<n>` tokens (H.264: no tier), from its
    /// configuration record through `gneiss_pal::dsp::video::profile_level`; "" when the codec / record says none.
    pub video_profile: String,
    /// The audio decoder's name ("opus", "vorbis", "aac-lc", "mp3", "flac", "pcm"; "" none).
    pub audio_decoder: String,
    /// Why audio is silent, when it is (no track / no decoder / no device).
    pub audio_note: String,
    pub audio_clock: bool,
    pub has_video: bool,
    /// The audio stream's rate and channel count as decoded (0 without decodable audio).
    pub sample_rate: u32,
    pub channels: u16,
    /// Where the audio's first presented sample lies after the stream's start (the clock's
    /// origin), in ns: > 0 when the audio track starts later than the video (the player fills
    /// that lead with silence so the device clock stays the media clock).
    pub audio_start_ns: i64,
    /// STRIAINFOBITRATE (SR728): the stream's bit rate as a person reads it ([`bitrate_of`]: the MP4 btrt's avg, the H.264
    /// SPS HRD rate in parentheses, else `~` the file's bytes over its duration; "" when none is known).
    pub bitrate: String,
    /// STRIAINFOAUDIOBITRATE (SR742): the audio's own bit rate ([`bitrate_of`] given the audio's facts: PCM's exact channels x rate x
    /// bits, the track's btrt / esds DecoderConfigDescriptor avg, else `~` the track's bytes over its span; "" without decodable audio).
    pub audio_bitrate: String,
}

#[derive(Debug)]
pub enum OpenError {
    Container(gneiss_pal::dsp::demux::Error),
    /// Neither a container with a video or decodable audio track, nor an audio file.
    NoMedia(String),
}
impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Container(e) => write!(f, "{e}"),
            OpenError::NoMedia(why) => write!(f, "no playable track: {why}"),
        }
    }
}
impl std::error::Error for OpenError {}

/// What one tick did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Paused or waiting; nothing new on glass.
    Idle,
    /// A new frame went on glass (audio-only: new meter windows came due).
    Presented,
    /// The stream is over: no frames left and the clock is past the last one.
    Ended,
    /// DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): the file failed under the session (it shrank, grew, was rewritten or
    /// vanished): playback stopped by name ([`Player::stopped`], the editor's sentence). Nothing new is presented after
    /// it and the frame already on glass stays there; every later tick answers `Stopped`.
    Stopped,
}

/// Frames decoded ahead of the clock.
const VIDEO_AHEAD: usize = 4;
/// Audio queued ahead in the player (beyond the device ring), in ns.
const AUDIO_AHEAD_NS: i64 = 500_000_000;
/// Audio decoded before a seek target in an audio-only stream (decoder pre-roll: Opus asks
/// 80 ms, a Vorbis/AAC/MP3 overlap is one block).
const AUDIO_PREROLL_NS: i64 = 100_000_000;
/// Frames per read from a bare audio file.
const FILE_CHUNK: usize = 4096;

/// Where the audio comes from.
enum AudioSrc {
    /// A container track: packets from the demuxer through the registry.
    Track { track: Track, dec: Box<dyn AudioTrackDecoder> },
    /// A bare audio file (MP3/Ogg/FLAC/WAV/AIFF/ADTS): `dsp::audio`'s file decoder, which applies
    /// that format's own gapless rules (LAME/Xing, Ogg granules). Forward-only: a seek reopens
    /// the file and decodes up to the target.
    File { src: crate::media_open::BareSrc, dec: Box<ac::Decoder>, rate: u32, channels: u16, frames: u64, buf: Vec<f32> }, // SR1435: the file read through its source, never held
    /// PLAYERFACE (SR1455): the sound comes from the road (the editor's renderer, its float mix before the one
    /// quantisation): the file's own decoder is gone.
    Road,
}

/// Interleaved `ch`-channel samples (WAVE order) → interleaved stereo. Mono is duplicated;
/// 3–8 channels take ITU-R BS.775's downmix (L = FL + ½√2·FC + ½√2·(BL|SL), likewise R; LFE
/// dropped), unnormalised as Chromium's downmix is.
pub fn to_stereo(x: &[f32], ch: usize) -> Vec<f32> {
    let ch = ch.max(1);
    let n = x.len() / ch;
    let mut o = Vec::with_capacity(n * 2);
    const K: f32 = std::f32::consts::FRAC_1_SQRT_2;
    for f in x.chunks_exact(ch) {
        let (l, r) = match ch {
            1 => (f[0], f[0]),
            2 => (f[0], f[1]),
            3 => (f[0] + K * f[2], f[1] + K * f[2]),
            4 => (f[0] + K * f[2], f[1] + K * f[3]),
            5 => (f[0] + K * f[2] + K * f[3], f[1] + K * f[2] + K * f[4]),
            _ => (f[0] + K * f[2] + K * f[4], f[1] + K * f[2] + K * f[5]),
        };
        o.push(l);
        o.push(r);
    }
    o
}

/// THE RULE OF A PRESENTED FRAME (ONEFACE-FRAMESINK step 1, LEDGER SR1415): the Player hands its frames to THE picture sink,
/// `timeline_core::render::FrameSink`, exactly as the renderer does: an 8-bit 4:2:0 frame (`Pixels::I420`) is offered
/// through the planes road when the sink takes planes (`present_planes` at its pts, with the Player's colour; false: its
/// RGBA follows), and every other frame, or a sink that does not take planes, gets `present(pts_ns, w, h, rgba)` with the
/// RGBA made by `Frame::to_rgba_colour` under the Player's colour and the video track's chroma (the call the bus sink made
/// before, so every pixel is the one the bus has always sent). A frame's presentation index is [`Player::ordinal`]; the
/// meters are [`Player::take_levels`].
pub struct Player {
    demux: Option<Demuxer>,
    vtrack: Option<Track>,
    vdec: Option<Box<dyn VideoDecoder>>,
    audio: Option<AudioSrc>,
    aout: Option<Box<dyn AudioOut>>,
    /// Interleaved stereo waiting for the device, ending at `audio_next_ns`.
    pending: VecDeque<f32>,
    audio_rate: u32,
    /// The presentation time of the next queued sample = `audio_base_ns` + `audio_frames`/rate.
    audio_base_ns: i64,
    audio_frames: u64,
    /// The meter window being accumulated: (index, peak L, peak R), and the finished ones (start, peaks, RMS L/R dBFS).
    level_acc: Option<(i64, f32, f32)>,
    levels: VecDeque<(i64, [f32; 2], [f64; 2])>,
    /// METERPLAYER (SR319): one `audio_core::meter::Meter` per channel (L, R), the windows' RMS; tick thread only, no lock.
    level_meters: [ac::meter::Meter; 2],
    audio_eof: bool,
    /// Muted: zeros go to the device in place of the samples (the clock keeps running).
    muted: bool,
    /// AETHERMEDIA (SR107): linear output gain 0..=1 (`MediaVolume`); mute wins over it.
    volume: f32,
    /// The requester asked to run (play) / to hold (pause).
    running: bool,
    /// `MediaRate` 0: the clock and the device are held while the session stays running.
    rate_held: bool,
    /// AETHERMEDIA2 (SR134): the playback rate (0.25..=4) the master clock runs at; audio reaches
    /// the device through WSOLA (`audio_core::stretch`, pitch kept) when it is not 1.
    rate: f64,
    stretch: Option<Wsola>,
    /// Stretched stereo waiting for the device (device-rate frames).
    stretched: VecDeque<f32>,
    /// AETHERMEDIA2 (SR134): a session fed by appended segments (`open_live`).
    live: Option<Live>,
    consumed_seen: u64,
    /// Device consumption at the last open/seek, and frames pushed to the device since: the
    /// audio-only end is when the device has played every pushed frame.
    consumed_base: u64,
    pushed_frames: u64,
    clock: MasterClock,
    sched: Scheduler,
    meter: DriftMeter,
    time: Arc<dyn TimeSource>,
    /// Decoded frames in pts order; a frame's ordinal is the count of frames popped before it.
    queue: VecDeque<Frame>,
    next_ordinal: u64,
    /// Frames with pts below this are decoded but not shown (after a seek).
    discard_before: i64,
    /// After a seek to a time inside a frame's interval: the latest frame decoded with pts
    /// below the target — the frame that COVERS the target (HTML seeks show the frame whose
    /// interval holds the new position; AETHERVIDEO found the gap). Shown first when the next
    /// decoded frame starts after the target, or at end of stream.
    held: Option<Frame>,
    on_glass: Option<i64>,
    eof: bool,
    start_ns: i64,
    info: MediaInfo,
    /// EDITMAP (SR223): the stream's whole edit list as clips at ns ticks ([`Player::edit_segments`]); playback still
    /// follows the first media edit.
    edit_map: Vec<timeline_core::Clip>,
    /// SWAPBACK (SR329): the video stream's swap state (the parked real decoder while the stand-in plays); tick thread only.
    vswap: crate::decode_swap::DecodeSwap,
    /// SR1415: the last presented frame's ordinal, and the meters due since the last [`Player::take_levels`].
    ordinal: Option<u64>,
    due: Vec<Levels>,
    /// SR1435: why playback stopped (`demux: read failed: ...`, the editor's sentence); `None` while it plays.
    stopped: Option<String>,
    /// PLAYERFACE (LEDGER SR1453 / SR1454): the editor's renderer over this Player's ONE open (its Sources and one-clip
    /// timeline): the pictures of a file come from it ([`Player::tick`]); its refusal kept by name.
    road: Result<crate::nle::PlayerRoad, crate::nle::RenderError>,
    /// PLAYERFACE (SR1454): the video samples' pts (ns), sorted: a shown step's source pts and ordinal ([`RoadSink`]).
    vpts: Vec<i64>,
    /// PLAYERFACE (SR1454): the road has shown its last picture.
    video_end: bool,
    /// PLAYERFACE (SR1454): the road's tick and video clips, copied when a road opens ([`RoadSink`]).
    road_tb: timeline_core::Timebase,
    road_clips: Vec<timeline_core::Clip>,
    /// PLAYERFACE (SR1454): the road's drops already counted into the scheduler's stats (a new road starts at 0).
    road_dropped: u64,
    /// PLAYERFACE (SR1454): `MediaInfo`'s decoder names, real and stand-in (the picture presented says which plays).
    decoder_names: (String, String),
    /// PLAYERFACE (SR1454, D6): EARLY, the ONE time bend: a picture is due at `now + early_ns` (half a display period, the
    /// scheduler's own window).
    early_ns: i64,
}

/// AETHERMEDIA2 (SR134): a live session's resume state.
#[derive(Default)]
struct Live {
    /// endOfStream: running out of packets is the end.
    ended: bool,
    /// The last decode time handed to a decoder, per track id, since the last seek.
    delivered: Vec<(u32, i64)>,
    /// The last seek target (0 at open): where a rebuilt demuxer resumes when nothing was delivered.
    target_ns: i64,
    /// The clock is held at the buffered end (HTML `waiting`).
    waiting: bool,
}

/// The bare-audio-file probe: a format `dsp::audio` decodes and a demuxer does not.
fn open_audio_file(bytes: &[u8]) -> Result<(ac::Decoder, ac::Info), String> {
    let dec = ac::Decoder::open_bytes(bytes.to_vec()).map_err(|e| e.to_string())?;
    let info = dec.info();
    Ok((dec, info))
}

impl Player {
    /// The audio sample rate a stream will play at (0 when it has no decodable audio): what
    /// the bus opens the resonance output with.
    pub fn probe_audio_rate(bytes: &[u8]) -> u32 {
        match Demuxer::open(bytes.to_vec()) {
            Ok(d) => d.audio_track().map(|t| if t.codec == gneiss_pal::dsp::demux::Codec::Opus { 48_000 } else { t.sample_rate }).unwrap_or(0),
            Err(_) => open_audio_file(bytes).map(|(_, i)| i.rate).unwrap_or(0),
        }
    }

    /// Open a stream. `aout` is the audio device side (or `None` for silent / headless); it is
    /// used only when the stream has decodable audio. `display_hz` sets the scheduler's early
    /// window (half a display period).
    pub fn open(bytes: Vec<u8>, time: Arc<dyn TimeSource>, aout: Option<Box<dyn AudioOut>>, display_hz: u32) -> Result<Player, OpenError> {
        Self::open_from(crate::media_open::Opened::from_bytes(bytes)?, time, aout, display_hz).map(Player::on_file_road)
    }

    /// DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): open the stream [`crate::media_open::Opened`] opened once (a file through
    /// its source, never whole: [`crate::media_open::Opened::from_source`]), as [`Player::open`] does bytes in hand.
    pub fn open_opened(o: crate::media_open::Opened, time: Arc<dyn TimeSource>, aout: Option<Box<dyn AudioOut>>, display_hz: u32) -> Result<Player, OpenError> {
        Self::open_from(o, time, aout, display_hz).map(Player::on_file_road)
    }

    /// PLAYERFACE (SR1454): a FILE whose pictures come from the road holds no video decoder of its own (the road's runs
    /// decode; `MediaInfo` keeps the names the open read). A live session keeps it: its pump plays until stage 5.
    fn on_file_road(mut self) -> Player {
        if self.on_road() {
            self.vdec = None;
        }
        // PLAYERFACE (SR1455): the sound from the road when it plays at the Player's own rate (stereo, the mix's float):
        // the file's audio decoder is dropped (`AudioSrc::Road`)
        let fmt = self.road.as_ref().ok().and_then(crate::nle::PlayerRoad::format);
        if self.live.is_none() && self.audio.is_some() && fmt == Some((self.audio_rate, 2)) {
            self.audio = Some(AudioSrc::Road);
        }
        // SR1455: a file played wholly from the road runs its clock on the programme from its start (an edit list's first
        // picture and sound at once, no lead-in of the samples before its first edit)
        if self.road_file() {
            let p0 = self.prog0_now();
            if p0 != self.start_ns {
                (self.start_ns, self.audio_base_ns) = (p0, p0);
                self.clock.seek(p0);
            }
        }
        self
    }

    /// PLAYERFACE (SR1455): the sound comes from the road.
    fn sound_on_road(&self) -> bool {
        matches!(self.audio, Some(AudioSrc::Road)) && self.road.is_ok()
    }

    /// PLAYERFACE (SR1455): everything this file plays comes from the road (its pictures, or none; its sound, or none):
    /// the Player's own demuxer is read no more.
    fn road_file(&self) -> bool {
        self.live.is_none() && self.road.is_ok() && (self.vtrack.is_none() || self.on_road()) && (self.audio.is_none() || self.sound_on_road())
    }

    /// PLAYERFACE (SR1454/SR1455): where the programme starts on the Player's clock (a file without a picture: its
    /// start).
    fn prog0_now(&self) -> i64 {
        if self.vpts.is_empty() { self.start_ns } else { prog0(&self.vpts, self.road_tb, &self.road_clips) }
    }

    /// AETHERMEDIA2 (SR134): open a LIVE session over a demuxer of appended segments (an MSE
    /// MediaSource through [`crate::media_source::MediaSourceFeed`]). The media timeline starts at 0
    /// (MSE: the element's position starts at 0 and stalls until data covers it); running out of
    /// packets is not the end — the clock holds ([`Player::waiting`]) until [`Player::refresh_live`]
    /// brings more, and the end comes only after `ended` (endOfStream) and the last frame.
    pub fn open_live(demux: Demuxer, time: Arc<dyn TimeSource>, aout: Option<Box<dyn AudioOut>>, display_hz: u32) -> Result<Player, OpenError> {
        let mut p = Self::open_from(crate::media_open::Opened::Demux { demux, file_bytes: 0 }, time, aout, display_hz)?;
        p.live = Some(Live::default());
        p.start_ns = 0;
        p.audio_base_ns = 0;
        p.clock.seek(0);
        Ok(p)
    }

    fn open_from(mut opened: crate::media_open::Opened, time: Arc<dyn TimeSource>, aout: Option<Box<dyn AudioOut>>, display_hz: u32) -> Result<Player, OpenError> {
        use crate::media_open::Opened;
        // PLAYERFACE (LEDGER SR1453): a bare file's length learnt ONCE, here (MP3-FAST's walk, else the stated length,
        // else counted as before), written into the open so the editor's Sources take it rather than walking again
        if let Opened::Bare { src, dec, info, .. } = &mut opened {
            // MP3-FAST (LEDGER SR1439): the length a full decode delivers, learnt by audio_core's header walk (MP3:
            // the tag a cap, never a promise); other formats: the stated length. Unknown: counted as before.
            let frames = match dec.length(u64::MAX).ok().flatten() {
                Some(f) => f,
                None => {
                    // no stated length (an MP3 without a Xing header): count it once
                    let mut d = src.decoder().map_err(|e| OpenError::NoMedia(e.to_string()))?; // SR1435: through the one Reader
                    let mut b = vec![0f32; FILE_CHUNK * info.channels.max(1) as usize];
                    let mut n = 0u64;
                    while let Ok(k) = d.next(&mut b) {
                        if k == 0 {
                            break;
                        }
                        n += k as u64;
                    }
                    n
                }
            };
            if let Some(f) = src.take_fault() {
                return Err(OpenError::Container(gneiss_pal::dsp::demux::Error::Read(f))); // SR1435: a length cut short by the file is the file's fault, by name
            }
            info.frames = Some(frames);
        }
        // PLAYERFACE (SR1453): the ONE open handed to the editor's Sources (a container's demuxer shared, a bare file's
        // source and walk): no second parse. The old pump below still plays; a refusal there is kept, never the Player's.
        let host = crate::nle::Sources::from_opened("P", &mut opened).and_then(|parts| crate::nle::PlayerRoad::open(parts, 0).map_err(|(_, e)| e));
        let mut audio_note = String::new(); let file_bytes = match &opened { Opened::Demux { file_bytes, .. } | Opened::Bare { file_bytes, .. } => *file_bytes }; // STRIAINFOBITRATE (SR728): the measured rate's size; SR1435: the file's length, never its bytes
        let mut audio_start_ns = 0i64;
        let (demux, vtrack, vdec, audio, duration_ns, start_ns) = match opened { // SR1435: opened once (DEMUXWIRE SR213 / NLEPROBEHDRWIRE SR305: decode times and colour filled there)
            Opened::Demux { demux, .. } => {
                let vtrack = demux.tracks().iter().find(|t| t.kind == TrackKind::Video).cloned();
                let vdec: Option<Box<dyn VideoDecoder>> = vtrack.as_ref().map(crate::decode_swap::open); // SWAPBACKSEEK (SR353): the ONE decoder-or-stand-in, shared with the editor's run open
                let atrack = demux.tracks().iter().find(|t| t.kind == TrackKind::Audio).cloned();
                let mut audio = None;
                let mut astart: Option<i64> = None;
                match &atrack {
                    None => audio_note = "no audio track".into(),
                    Some(t) => {
                        let timing = Timing::of(&demux, t);
                        match AudioSwap::open(t, timing, vtrack.is_some()) {
                            Ok(d) => {
                                let idx = demux.track_index(t.id).unwrap_or(0);
                                let first = demux.track_samples(idx).map(|s| t.to_ns(s.pts)).min().unwrap_or(0) - timing.shift_ns;
                                astart = Some(if timing.floor_ns == i64::MIN { first } else { first.max(timing.floor_ns) });
                                audio = Some(AudioSrc::Track { track: t.clone(), dec: d });
                            }
                            Err(e) => audio_note = e.to_string(),
                        }
                    }
                }
                if vtrack.is_none() && audio.is_none() {
                    return Err(OpenError::NoMedia(if audio_note.is_empty() { "no video or audio track".into() } else { audio_note }));
                }
                // Media time starts at the first presented sample of either track (fragmented
                // MP4 and Matroska streams often start later than zero).
                let vstart = vtrack.as_ref().and_then(|vt| {
                    let vi = demux.track_index(vt.id)?;
                    demux.track_samples(vi).map(|s| vt.to_ns(s.pts)).min()
                });
                let start = match (vstart, astart) {
                    (Some(v), Some(a)) => v.min(a),
                    (Some(v), None) => v,
                    (None, Some(a)) => a,
                    (None, None) => 0,
                };
                let dur = demux.duration_ns();
                audio_start_ns = astart.map(|a| a - start).unwrap_or(0);
                (Some(demux), vtrack, vdec, audio, dur, start)
            }
            Opened::Bare { src, dec, info, .. } => {
                {
                    let frames = info.frames.unwrap_or(0); // PLAYERFACE (SR1453): learnt once above
                    let dur = (frames as u128 * 1_000_000_000 / info.rate.max(1) as u128) as u64;
                    let src = AudioSrc::File { src, dec, rate: info.rate, channels: info.channels, frames: 0, buf: Vec::new() };
                    (None, None, None, Some(src), dur, 0)
                }
            }
        };
        let (audio_rate, channels, audio_decoder, audio_name) = match &audio {
            Some(AudioSrc::Track { track, dec }) => (dec.sample_rate(), dec.channels(), dec.name().to_string(), track.codec_name.clone()),
            Some(AudioSrc::File { rate, channels, dec, .. }) => (*rate, *channels, format!("{:?}", dec.info().codec).to_lowercase(), dec.info().format.name().to_string()),
            Some(AudioSrc::Road) | None => (0, 0, String::new(), String::new()), // SR1455: Road is made after the open
        };
        let mut aout = match (&audio, aout) {
            (Some(_), Some(o)) => Some(o),
            (Some(_), None) => {
                audio_note = "no audio output".into();
                None
            }
            (None, _) => None,
        };
        if let Some(o) = aout.as_mut() {
            o.set_paused(true); // a player opens paused (the poster); play() releases the device
        }
        let mut clock = MasterClock::select(time.clone(), aout.as_ref().map(|_| (audio_rate, 0, 20_000_000)));
        clock.seek(start_ns);
        let (width, height, video, real_video, video_decoder) = match (&vtrack, &vdec) {
            (Some(t), Some(d)) => (t.width, t.height, t.codec_name.clone(), d.is_real(), d.name().to_string()),
            _ => (0, 0, String::new(), false, String::new()),
        };
        let info = MediaInfo {
            duration_ns,
            width,
            height,
            video,
            audio: audio_name,
            real_video,
            video_decoder,
            video_profile: vtrack.as_ref().and_then(gneiss_pal::dsp::video::profile_level).unwrap_or_default(),
            audio_decoder,
            audio_note,
            audio_clock: clock.is_audio(),
            has_video: vtrack.is_some(),
            sample_rate: if audio.is_some() { audio_rate } else { 0 },
            channels: if audio.is_some() { channels } else { 0 },
            audio_start_ns,
            bitrate: bitrate_of(vtrack.as_ref().and_then(|t| t.btrt), vtrack.as_ref().and_then(gneiss_pal::dsp::video::hrd_bit_rate), file_bytes, duration_ns),
            audio_bitrate: audio_bitrate_of(audio.as_ref(), demux.as_ref(), file_bytes, duration_ns), // STRIAINFOAUDIOBITRATE (SR742): the audio's own rate
        };
        log::info!("{}", open_line(&info)); // STRIAINFOBITRATE (SR728): the open wire
        let early = 500_000_000 / display_hz.max(1) as u64;
        let edit_map = edit_map_of(demux.as_ref(), vtrack.as_ref());
        let vpts = video_pts(demux.as_ref(), vtrack.as_ref());
        let decoder_names = match (&vtrack, &vdec) {
            (Some(t), Some(d)) => (if d.is_real() { d.name().to_string() } else { String::new() }, gneiss_pal::dsp::video::TestPattern::stand_in(t).name().to_string()),
            _ => (String::new(), String::new()),
        };
        Ok(Player {
            demux,
            vtrack,
            vdec,
            audio,
            aout,
            pending: VecDeque::new(),
            audio_rate,
            audio_base_ns: start_ns,
            audio_frames: 0,
            level_acc: None,
            levels: VecDeque::new(),
            level_meters: [ac::meter::Meter::new(audio_rate), ac::meter::Meter::new(audio_rate)],
            audio_eof: false,
            muted: false,
            volume: 1.0,
            running: false,
            rate_held: false,
            rate: 1.0,
            stretch: None,
            stretched: VecDeque::new(),
            live: None,
            consumed_seen: 0,
            consumed_base: 0,
            pushed_frames: 0,
            clock,
            sched: Scheduler::new(early),
            meter: DriftMeter::default(),
            time,
            queue: VecDeque::new(),
            next_ordinal: 0,
            discard_before: i64::MIN,
            held: None,
            on_glass: None,
            eof: false,
            start_ns,
            info,
            edit_map,
            vswap: Default::default(),
            ordinal: None,
            due: Vec::new(),
            stopped: None,
            road_tb: host.as_ref().map_or(timeline_core::Timebase::NANOS, |r| r.programme().0),
            road_clips: host.as_ref().map(|r| r.programme().1.to_vec()).unwrap_or_default(),
            road: host,
            road_dropped: 0,
            decoder_names,
            vpts,
            video_end: false,
            early_ns: early as i64,
        })
    }

    /// PLAYERFACE (LEDGER SR1453): the editor's Sources and one-clip timeline over this Player's one open, or why not.
    pub fn host(&self) -> Result<&(timeline_core::Timeline, crate::nle::Sources), &crate::nle::RenderError> {
        self.road.as_ref().map(crate::nle::PlayerRoad::parts)
    }

    /// PLAYERFACE (SR1454): the cadence the Player's pictures step at (Source; Grid where the file's edit list refused
    /// source cadence); `None`: no road (no picture, or its refusal).
    pub fn cadence(&self) -> Option<timeline_core::render::Cadence> {
        self.road.as_ref().ok().filter(|_| self.vtrack.is_some()).map(crate::nle::PlayerRoad::cadence)
    }

    /// PLAYERFACE (SR1454): the pictures come from the road (a file with a picture; a live session keeps its own pump
    /// until stage 5).
    fn on_road(&self) -> bool {
        self.vtrack.is_some() && self.live.is_none() && self.road.is_ok()
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }
    /// EDITMAP (SR223): the file's edit list mapped through `Timeline::lay_edit_list` at ns ticks: each media segment a
    /// clip (`at` = its movie time, `src_in..src_out` = its media time from the stream's first pts); empty without an edit
    /// list or when the list was refused. The Player plays the first media edit only (segment playback is owed).
    pub fn edit_segments(&self) -> &[timeline_core::Clip] {
        &self.edit_map
    }
    pub fn stats(&self) -> SchedStats {
        self.sched.stats
    }
    pub fn drift(&self) -> DriftReport {
        self.meter.report()
    }
    pub fn clock_ns(&self) -> i64 {
        self.clock.media_ns()
    }
    /// The video track (None for an audio-only session).
    pub fn video_track(&self) -> Option<&Track> {
        self.vtrack.as_ref()
    }
    /// DEMUXWIRE (SR213): the survey of the stream being played (None for a bare audio file) — where each track's decode
    /// times come from (`decode_time`) and the composition offsets the Player decodes by. Read-only.
    pub fn survey(&self) -> Option<gneiss_pal::dsp::demux::survey::Survey> {
        self.demux.as_ref().map(|d| d.survey())
    }
    /// NLEPROBEHDRWIRE (SR305): the video track's colour (container, else the bitstream's through `fill_colour(colour_of)`);
    /// `None` without a video track or a stated colour. COLOURONE (SR328): the bus sink (`media_bus`'s `BusSink`) converts every frame by it.
    pub fn colour(&self) -> Option<&gneiss_pal::dsp::demux::colour::Colour> {
        self.vtrack.as_ref()?.colour.as_ref()
    }
    pub fn play(&mut self) {
        self.running = true;
        if self.rate_held {
            return;
        }
        if let Some(o) = self.aout.as_mut() {
            o.set_paused(false);
        }
        self.clock.play();
    }
    pub fn pause(&mut self) {
        self.running = false;
        self.hold();
    }
    fn hold(&mut self) {
        self.clock.pause();
        if let Some(o) = self.aout.as_mut() {
            o.set_paused(true);
        }
    }

    /// AETHERMEDIA (SR107): the output gain, linear 0..=1, applied to the samples on their way to
    /// the device (the meters keep measuring the stream). Mute wins.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume.is_finite() { volume.clamp(0.0, 1.0) } else { 1.0 };
    }

    /// The playback rate. 0 holds the clock and the device while the session stays running (HTML:
    /// playing, not advancing); a non-zero rate releases the hold. AETHERMEDIA2 (SR134): a rate in
    /// 0.25..=4 runs the master clock at that rate (`MasterClock::set_rate_ppm`), so the video's
    /// frame selection follows the rated clock, and the audio is time-stretched by WSOLA with its
    /// pitch kept; on the audio clock the change re-seeks to the reached time (the device ring holds
    /// audio stretched at the old rate). Returns false for a rate outside 0 and 0.25..=4, which plays
    /// clamped into that range.
    pub fn set_rate(&mut self, rate: f64) -> bool {
        let held = rate == 0.0;
        if held && !self.rate_held {
            self.rate_held = true;
            self.hold();
        } else if !held {
            let r = if rate.is_finite() { rate.clamp(gneiss_pal::dsp::audio::stretch::MIN_RATE, gneiss_pal::dsp::audio::stretch::MAX_RATE) } else { 1.0 };
            if r != self.rate {
                self.rate = r;
                self.clock.set_rate_ppm((r * 1_000_000.0).round() as i64);
                if let Some(w) = self.stretch.as_mut() {
                    w.set_rate(r);
                }
                if self.aout.is_some() {
                    let now = self.clock.media_ns();
                    self.seek(now);
                }
            }
            if self.rate_held {
                self.rate_held = false;
                if self.running {
                    self.play();
                }
            }
        }
        held || (gneiss_pal::dsp::audio::stretch::MIN_RATE..=gneiss_pal::dsp::audio::stretch::MAX_RATE).contains(&rate)
    }

    /// AETHERMEDIA2 (SR134): the rate the clock runs at (1 unless set; 0 is a hold, not a rate).
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Mute / unmute: the device plays zeros in place of the stream (already-queued samples
    /// in the device ring, ≤ ½ s, play out first). Meters keep measuring the stream.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Seek: land on the keyframe at or before `ns`, decode forward silently to `ns`. The
    /// device ring is flushed, so no pre-seek audio plays after the jump.
    pub fn seek(&mut self, ns: i64) {
        if self.stopped.is_some() {
            return; // SR1435: a stopped session stays stopped (the file it read is not the file on disk)
        }
        let mut fault = None; // SR1437: a bare seek's read fault, the stop applied once the seek's state is reset
        if let Some(l) = self.live.as_mut() {
            l.delivered.clear();
            l.target_ns = ns;
        }
        if let Some(d) = self.demux.as_mut() {
            let target = if self.vtrack.is_none() { (ns - AUDIO_PREROLL_NS).max(self.start_ns) } else { ns };
            let _ = d.seek(target);
        }
        if !self.on_road() {
            if let Some(v) = self.vdec.as_mut() {
                v.reset();
            }
            self.reseed_video(ns); // SWAPBACKSEEK (SR353): the target's in-band parameter sets, the stand-in re-evaluated there
        } // SR1454: on the road the new run reseeds at its keyframe (the editor's `Vid::open`, the same DecodeSwap)
        match self.audio.as_mut() {
            Some(AudioSrc::Track { dec, .. }) => dec.reset(),
            Some(AudioSrc::File { src, dec, frames, rate, .. }) => {
                // SR1437: to the target sample through audio_core's exact seek where the codec restarts exactly, else
                // from the top (decoded and dropped up to `ns` by `discard_before`, as before); a fault stops by name
                let target = (ns.max(0) as i128 * *rate as i128 / 1_000_000_000) as u64;
                match src.open_at_sample(target) {
                    Ok((d, at)) => {
                        **dec = d;
                        *frames = at;
                    }
                    Err(_) => {
                        if let Some(f) = src.take_fault() {
                            fault = Some(format!("demux: {}", gneiss_pal::dsp::demux::Error::Read(f)));
                        }
                        *frames = 0;
                    }
                }
            }
            Some(AudioSrc::Road) | None => {} // SR1455: the road's new run seeks
        }
        self.queue.clear();
        self.pending.clear();
        self.stretched.clear();
        if let Some(w) = self.stretch.as_mut() {
            w.reset();
        }
        if let Some(o) = self.aout.as_mut() {
            o.flush();
            self.consumed_seen = o.consumed();
        }
        self.consumed_base = self.consumed_seen;
        self.pushed_frames = 0;
        self.audio_base_ns = ns;
        self.audio_frames = 0;
        self.level_acc = None;
        self.levels.clear();
        self.level_meters.iter_mut().for_each(ac::meter::Meter::reset);
        self.audio_eof = false;
        self.eof = false;
        self.discard_before = ns;
        self.held = None;
        // Ordinals stay presentation indices: the first frame shown after the seek is preceded
        // by every video sample whose pts is earlier.
        self.next_ordinal = match (&self.vtrack, &self.demux) {
            (Some(vt), Some(d)) => {
                let vi = d.track_index(vt.id).unwrap_or(0);
                d.track_samples(vi).filter(|s| vt.to_ns(s.pts) < ns).count() as u64
            }
            _ => 0,
        };
        self.on_glass = None;
        self.clock.seek(ns);
        if self.on_road() || self.sound_on_road() {
            // PLAYERFACE (SR1454; LONGPLAY-SEEK): a new road from the target over the same parts
            let origin = self.vpts.first().copied().unwrap_or(0);
            let mut from = (ns - self.prog0_now()).max(0);
            // a seek at or past the LAST picture starts the road on that picture (the old Player showed it there; a run has
            // no picture after it to hold the last one against): exact for a one-segment 1x reel, the old Player's case
            if let ([c], Some(&last)) = (&self.road_clips[..], self.vpts.last()) {
                if c.rate_q16 == 0x1_0000 && !c.reverse {
                    let at = self.road_tb.to_ns(c.at) + (last - origin) - self.road_tb.to_ns(c.src_in);
                    from = from.min(at.max(0));
                }
            }
            let old = std::mem::replace(&mut self.road, Err(crate::nle::RenderError::Demux(String::new())));
            if let Ok(r) = old {
                self.road = crate::nle::PlayerRoad::open(r.into_parts(), from).map_err(|(_, e)| e);
            }
            if let Ok(r) = &self.road {
                (self.road_tb, self.road_clips) = (r.programme().0, r.programme().1.to_vec());
            }
            self.video_end = false;
            self.road_dropped = 0;
        }
        if let Some(why) = fault {
            self.stop(why); // SR1437: the file failed under the seek: stopped by name, as in play
        }
    }

    fn insert_frame(&mut self, f: Frame) {
        if f.pts_ns < self.discard_before {
            if self.held.as_ref().is_none_or(|h| h.pts_ns < f.pts_ns) {
                self.held = Some(f);
            }
            return;
        }
        if f.pts_ns > self.discard_before {
            self.release_held();
        } else {
            self.held = None;
        }
        // Presentation order: insert by pts (a reordering decoder already emits in order; the
        // stand-in decodes B-frame streams in decode order).
        let pos = self.queue.iter().position(|q| q.pts_ns > f.pts_ns).unwrap_or(self.queue.len());
        self.queue.insert(pos, f);
    }

    /// Queue the held pre-target frame (see `held`): it precedes every queued frame, and its
    /// ordinal is one below the first frame at or after the target.
    fn release_held(&mut self) {
        if let Some(h) = self.held.take() {
            self.next_ordinal = self.next_ordinal.saturating_sub(1);
            self.queue.push_front(h);
        }
    }

    fn audio_next_ns(&self) -> i64 {
        self.audio_base_ns + (self.audio_frames as i128 * 1_000_000_000 / self.audio_rate.max(1) as i128) as i64
    }

    /// Place a decoded block on the timeline: drop what lies before the next expected sample,
    /// fill a gap with silence, convert to stereo, meter it, queue it.
    fn queue_audio(&mut self, pts_ns: i64, rate: u32, channels: u16, samples: &[f32]) {
        if rate != self.audio_rate || samples.is_empty() {
            if rate != self.audio_rate && !samples.is_empty() {
                log::warn!("[STRIA] :: audio rate changed mid-stream ({} → {rate}); block skipped", self.audio_rate);
            }
            return;
        }
        let ch = channels.max(1) as usize;
        let frames = samples.len() / ch;
        let next = self.audio_next_ns();
        let diff = ((pts_ns - next) as i128 * rate as i128 / 1_000_000_000) as i64;
        let mut stereo = to_stereo(samples, ch);
        if diff < 0 {
            let drop = ((-diff) as usize).min(frames);
            stereo.drain(..drop * 2);
        } else if diff > 0 {
            // a gap (a track starting later, a lost stretch): silence keeps the clock true
            let gap = (diff as usize).min(rate as usize * 10);
            let mut g = vec![0f32; gap * 2];
            g.extend_from_slice(&stereo);
            stereo = g;
        }
        // METER-FRAME-TIME (LEDGER SR1497): each frame's time from its ABSOLUTE frame count, `base + floor((F + i) * 1e9 /
        // rate)`; the old `t0 + floor(i * 1e9 / rate)` floored the chunk's start too, so a frame on a 50 ms boundary fell
        // 1 ns early or not depending on where the decode blocks fell, and the meter windows with it
        let f0 = self.audio_frames as i128;
        for (i, fr) in stereo.chunks_exact(2).enumerate() {
            let t = self.audio_base_ns + ((f0 + i as i128) * 1_000_000_000 / rate as i128) as i64;
            let w = t.div_euclid(LEVEL_WINDOW_NS);
            match self.level_acc.as_mut() {
                Some((idx, l, r)) if *idx == w => {
                    *l = l.max(fr[0].abs());
                    *r = r.max(fr[1].abs());
                }
                _ => {
                    if let Some((idx, l, r)) = self.level_acc.take() {
                        let rms = self.window_rms();
                        self.levels.push_back((idx * LEVEL_WINDOW_NS, [l, r], rms));
                    }
                    self.level_acc = Some((w, fr[0].abs(), fr[1].abs()));
                }
            }
            self.level_meters[0].push(&[fr[0]], 1);
            self.level_meters[1].push(&[fr[1]], 1);
        }
        self.audio_frames += (stereo.len() / 2) as u64;
        self.pending.extend(stereo);
    }

    fn route(&mut self, p: Packet) {
        if let Some(l) = self.live.as_mut() {
            match l.delivered.iter_mut().find(|(t, _)| *t == p.track) {
                Some(d) => d.1 = d.1.max(p.dts),
                None => l.delivered.push((p.track, p.dts)),
            }
        }
        if Some(p.track) == self.vtrack.as_ref().map(|t| t.id) {
            if self.on_road() {
                return; // SR1454: the road decodes the pictures from its own cursor
            }
            if let (Some(v), Some(vt)) = (self.vdec.as_mut(), self.vtrack.as_ref()) {
                match self.vswap.decode(v, vt, &p) {
                    Ok(d) => self.video_decoded(d),
                    Err(e) => log::warn!("[STRIA] :: video decode: {e}"),
                }
            }
        } else if let Some(AudioSrc::Track { track, dec }) = self.audio.as_mut() {
            if p.track == track.id {
                match dec.decode(&p) {
                    Ok(b) => { self.queue_audio(b.pts_ns, b.sample_rate, b.channels, &b.samples); self.audio_swap_info() }
                    Err(e) => log::warn!("[STRIA] :: audio decode: {e}"),
                }
            }
        }
    }

    fn audio_ahead_ns(&self) -> i64 {
        if self.audio_rate == 0 {
            return i64::MAX;
        }
        let stretched = (self.stretched.len() / 2) as f64 * self.rate;
        ((self.pending.len() / 2) as f64 + stretched) as i64 * 1_000_000_000 / self.audio_rate as i64
    }

    /// Decode until the video queue holds enough frames (or audio enough samples), or EOF.
    fn pump(&mut self) {
        if self.road_file() {
            self.pump_road(); // SR1455: a file on the road reads no packet of its own
            return;
        }
        loop {
            let want_video = self.vtrack.is_some() && !self.on_road() && !self.eof && self.queue.len() < VIDEO_AHEAD; // SR1454: the road decodes its own
            let want_audio = self.audio.is_some() && !self.audio_eof && self.audio_ahead_ns() < AUDIO_AHEAD_NS && (self.vtrack.is_none() || self.queue.len() < VIDEO_AHEAD * 4);
            if !want_video && !want_audio {
                break;
            }
            if let Some(d) = self.demux.as_mut() {
                // SR1435: the fallible read, never `next_packet` (which reads a fault as the end): a Busy asks again next
                // tick (the cursor kept), a Gone stops by name; any other refusal ends the stream as it always did.
                let next = match d.try_next_packet() {
                    Ok(p) => p,
                    Err(gneiss_pal::dsp::demux::Error::Read(gneiss_pal::dsp::demux::ReadFault::Busy(_))) => break,
                    Err(e @ gneiss_pal::dsp::demux::Error::Read(_)) => {
                        self.stop(format!("demux: {e}"));
                        return;
                    }
                    Err(_) => None,
                };
                match next {
                    Some(p) => self.route(p),
                    // AETHERMEDIA2 (SR134): a live session out of packets waits for the next append
                    None if self.live.as_ref().is_some_and(|l| !l.ended) => break,
                    None => {
                        self.eof = true;
                        self.audio_eof = true;
                        if let Some(v) = self.vdec.as_mut() {
                            for f in v.flush() {
                                self.insert_frame(f);
                            }
                        }
                        // A seek past the last frame's start still shows the last frame.
                        if self.queue.is_empty() {
                            self.release_held();
                        }
                    }
                }
            } else if let Some(AudioSrc::File { src, dec, rate, channels, frames, buf }) = self.audio.as_mut() {
                let ch = (*channels).max(1) as usize;
                buf.resize(FILE_CHUNK * ch, 0.0);
                let n = match dec.next(buf) {
                    Ok(n) => n,
                    Err(_) => match src.take_fault() {
                        Some(f) => {
                            self.stop(format!("demux: {}", gneiss_pal::dsp::demux::Error::Read(f))); // SR1435: the file's fault, the editor's sentence
                            return;
                        }
                        None => 0, // the decoder's own refusal ends the stream, as it always did
                    },
                };
                if n == 0 {
                    self.audio_eof = true;
                    self.eof = true;
                    continue;
                }
                let pts = (*frames as i128 * 1_000_000_000 / (*rate).max(1) as i128) as i64;
                *frames += n as u64;
                let (r, c) = (*rate, *channels);
                let block: Vec<f32> = buf[..n * ch].to_vec();
                self.queue_audio(pts, r, c, &block);
            } else {
                break;
            }
        }
    }

    fn feed_audio(&mut self) {
        let Some(out) = self.aout.as_mut() else {
            // no device: the samples behind the clock are gone (wall-clock playback, silent)
            let now = self.clock.media_ns();
            // i128 throughout: a fresh player's next/ahead can sit at the type's edge, and i64 would overflow here.
            let behind = ((now as i128 - (self.audio_next_ns() as i128 - self.audio_ahead_ns() as i128)) * self.audio_rate as i128 / 1_000_000_000).max(0) as usize;
            let k = (behind * 2).min(self.pending.len());
            self.pending.drain(..k);
            return;
        };
        let c = out.consumed();
        let delta = c.saturating_sub(self.consumed_seen);
        self.consumed_seen = c;
        self.clock.on_audio_played(delta);
        if self.rate != 1.0 {
            // AETHERMEDIA2 (SR134): media-rate samples → WSOLA → device-rate samples
            let rate = self.rate;
            let ar = self.audio_rate;
            let w = self.stretch.get_or_insert_with(|| {
                let mut w = Wsola::new(ar, 2);
                w.set_rate(rate);
                w
            });
            let (a, b) = self.pending.as_slices();
            w.push(a);
            w.push(b);
            self.pending.clear();
            let mut o = Vec::new();
            w.pull(&mut o);
            self.stretched.extend(o);
            while !self.stretched.is_empty() {
                self.stretched.make_contiguous();
                let (chunk, _) = self.stretched.as_slices();
                let took = if self.muted {
                    out.push(&vec![0.0; chunk.len()])
                } else if self.volume != 1.0 {
                    let g = self.volume;
                    out.push(&chunk.iter().map(|x| x * g).collect::<Vec<f32>>())
                } else {
                    out.push(chunk)
                };
                if took == 0 {
                    break;
                }
                self.pushed_frames += (took / 2) as u64;
                self.stretched.drain(..took);
            }
            return;
        }
        while !self.pending.is_empty() {
            let (a, b) = self.pending.as_slices();
            let chunk = if a.len() >= 2 { a } else { b };
            if chunk.len() < 2 {
                // a frame split across the ring's seam: make it contiguous
                self.pending.make_contiguous();
                continue;
            }
            let took = if self.muted {
                out.push(&vec![0.0; chunk.len()])
            } else if self.volume != 1.0 {
                let g = self.volume;
                out.push(&chunk.iter().map(|x| x * g).collect::<Vec<f32>>())
            } else {
                out.push(chunk)
            };
            if took == 0 {
                break;
            }
            self.pushed_frames += (took / 2) as u64;
            self.pending.drain(..took);
        }
    }

    /// The meter windows that are due at `now`.
    fn due_levels(&mut self, now: i64, eof: bool) -> Option<(i64, Vec<[f32; 2]>, Vec<[f64; 2]>)> {
        if eof && self.pending.is_empty() {
            if let Some((idx, l, r)) = self.level_acc.take() {
                let rms = self.window_rms();
                self.levels.push_back((idx * LEVEL_WINDOW_NS, [l, r], rms));
            }
        }
        let mut first = None;
        let mut out = Vec::new();
        let mut rms = Vec::new();
        while let Some(&(t, p, q)) = self.levels.front() {
            if t > now {
                break;
            }
            self.levels.pop_front();
            first.get_or_insert(t);
            out.push(p);
            rms.push(q);
        }
        first.map(|t| (t, out, rms))
    }

    /// METERPLAYER (SR319): the closing window's RMS, L and R in dBFS: each channel's meter's 50 ms sliding RMS ending at
    /// the window's last sample (the window's own RMS when it is full; a partial window counts its missing head as silence).
    fn window_rms(&self) -> [f64; 2] {
        [self.level_meters[0].rms_db(), self.level_meters[1].rms_db()]
    }

    /// Every queued sample has been played: by the device (all pushed frames consumed), or,
    /// with no device, by the wall clock.
    fn audio_drained(&self, now: i64) -> bool {
        match self.aout.as_ref() {
            Some(o) => o.consumed().saturating_sub(self.consumed_base) >= self.pushed_frames,
            None => now >= self.audio_next_ns(),
        }
    }

    /// AETHERMEDIA2 (SR134): the live session is out of data at the clock — hold the clock and the
    /// device (`waiting`) until an append brings packets; release when the decoders have data again.
    fn live_stall(&mut self) {
        let Some(l) = self.live.as_ref() else { return };
        if l.ended {
            if l.waiting {
                self.live.as_mut().unwrap().waiting = false;
                if self.running && !self.rate_held {
                    self.play();
                }
            }
            return;
        }
        let exhausted = self.demux.as_ref().is_none_or(|d| d.position() >= d.samples().len());
        let now = self.clock.media_ns();
        let video_starved = self.vtrack.is_some() && self.queue.is_empty();
        let audio_starved = self.audio.is_some() && self.pending.is_empty() && self.stretched.is_empty() && self.audio_drained(now);
        let starved = exhausted && (video_starved || audio_starved);
        let waiting = l.waiting;
        if starved && !waiting {
            self.live.as_mut().unwrap().waiting = true;
            self.clock.pause();
            if let Some(o) = self.aout.as_mut() {
                o.set_paused(true);
            }
        } else if !starved && waiting {
            self.live.as_mut().unwrap().waiting = false;
            if self.running && !self.rate_held {
                self.play();
            }
        }
    }

    /// AETHERMEDIA2 (SR134): a live session holds at the end of its buffered data.
    pub fn waiting(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.waiting)
    }

    /// AETHERMEDIA2 (SR134): the appended segments changed — continue in `demux` (every buffered
    /// frame, rebuilt) after the last packet handed to a decoder, or, when none was since the last
    /// seek, from the keyframe at or before that seek's target. `ended` is endOfStream.
    pub fn refresh_live(&mut self, mut demux: Demuxer, duration_ns: u64, ended: bool) {
        let Some(l) = self.live.as_mut() else { return };
        l.ended = ended;
        self.info.duration_ns = duration_ns;
        if l.delivered.is_empty() {
            let target = l.target_ns;
            if demux.seek(target).is_none() {
                demux.set_position(0);
            }
        } else {
            let floor = l.delivered.iter().map(|d| d.1).min().unwrap_or(i64::MIN);
            let pos = demux
                .samples()
                .iter()
                .position(|s| {
                    let id = demux.tracks()[s.track_index].id;
                    match l.delivered.iter().find(|d| d.0 == id) {
                        Some(d) => s.dts > d.1,
                        None => s.dts >= floor,
                    }
                })
                .unwrap_or(demux.samples().len());
            demux.set_position(pos);
        }
        if demux.position() < demux.samples().len() || ended {
            self.eof = false;
            self.audio_eof = false;
        }
        self.demux = Some(demux);
    }

    /// SR1415: the ordinal of the frame the last [`Player::tick`] presented (its index in presentation order since open,
    /// 0-based, counted over every decoded frame, so drops leave gaps); `None` before the first.
    pub fn ordinal(&self) -> Option<u64> {
        self.ordinal
    }

    /// DEMUX-READ-SPANS-PLAYER (SR1435): why playback stopped by name (`demux: read failed: the file changed since it was
    /// opened (length a B, now b B)`, the editor's own sentence), or `None` while it plays.
    pub fn stopped(&self) -> Option<&str> {
        self.stopped.as_deref()
    }

    /// SR1435: stop by name. Every frame decoded but not yet shown and every sample not yet played is dropped (none of
    /// it may reach glass or a speaker after the stop); the device is flushed and paused; the frame on glass is left
    /// where it is (the face keeps showing it beside the sentence).
    fn stop(&mut self, why: String) {
        log::warn!("[STRIA] :: playback stopped: {why}");
        self.stopped = Some(why);
        self.queue.clear();
        self.held = None;
        self.pending.clear();
        self.stretched.clear();
        if let Some(w) = self.stretch.as_mut() {
            w.reset();
        }
        if let Some(o) = self.aout.as_mut() {
            o.flush();
            o.set_paused(true);
        }
        self.eof = true;
        self.audio_eof = true;
    }

    /// SR1415: the meters that came due since the last call ([`Levels`]), in order; read after each [`Player::tick`].
    pub fn take_levels(&mut self) -> Vec<Levels> {
        std::mem::take(&mut self.due)
    }

    /// SR1415: one frame to the sink by THE RULE (see [`Player`]).
    fn show(&self, f: &Frame, sink: &mut dyn FrameSink) {
        if sink.takes_planes() {
            if let Pixels::I420 { y, u, v, y_stride, uv_stride } = &f.pixels {
                let p = Planes { w: f.width, h: f.height, y, u, v, y_stride: *y_stride, uv_stride: *uv_stride, colour: self.colour().copied() };
                if sink.present_planes(f.pts_ns, &p) {
                    return;
                }
            }
        }
        let chroma = self.video_track().map_or(gneiss_pal::dsp::video::Chroma::Nearest, gneiss_pal::dsp::video::chroma_of);
        sink.present(f.pts_ns, f.width, f.height, &f.to_rgba_colour(self.colour(), chroma));
    }

    /// One display refresh.
    pub fn tick(&mut self, sink: &mut dyn FrameSink) -> Tick {
        if self.stopped.is_some() {
            return Tick::Stopped; // SR1435: nothing new after the stop; the sink keeps the frame it last took
        }
        self.feed_audio();
        self.pump();
        if self.stopped.is_some() {
            return Tick::Stopped;
        }
        self.feed_audio();
        self.live_stall();
        let now = self.clock.media_ns();
        self.meter.record(self.time.now_ns() as i64, now);
        let mut presented = false;
        if let Some(l) = self.due_levels(now, self.audio_eof) {
            self.due.push(l); // SR1415: pulled by `take_levels`, in the order they came due
            if self.vtrack.is_none() {
                presented = true;
            }
        }
        if self.on_road() {
            // PLAYERFACE (SR1454): the newest picture due by `now + EARLY` (the scheduler's early window, the ONE time bend),
            // the ones before it dropped, from the editor's renderer
            presented |= self.road_tick(now, sink);
        }
        while let Some(head) = self.queue.front() {
            let next = self.queue.get(1).map(|f| f.pts_ns);
            match self.sched.decide(head.pts_ns, next, now) {
                Decision::Wait(_) => break,
                Decision::Drop => {
                    self.queue.pop_front();
                    self.next_ordinal += 1;
                }
                Decision::Present => {
                    let f = self.queue.pop_front().unwrap();
                    self.meter.av_offset(f.pts_ns, now);
                    self.show(&f, sink);
                    self.ordinal = Some(self.next_ordinal);
                    self.next_ordinal += 1;
                    self.on_glass = Some(f.pts_ns);
                    presented = true;
                    break;
                }
            }
        }
        if self.on_road() {
            if !presented && self.on_glass.is_some() {
                self.sched.stats.repeated += 1; // SR1454: the scheduler's own rule for a held refresh
            }
        } else {
            self.sched.on_display_tick(self.on_glass.is_some());
        }
        if presented {
            Tick::Presented
        } else if self.vtrack.is_some() && (if self.on_road() { self.video_end } else { self.eof && self.queue.is_empty() }) && (self.audio.is_none() || (self.pending.is_empty() && self.stretched.is_empty() && self.audio_drained(now))) {
            // a video ends with its last frame AND its audio (a soundtrack may outlast the picture)
            Tick::Ended
        } else if self.vtrack.is_none() && self.audio_eof && self.pending.is_empty() && self.stretched.is_empty() && self.levels.is_empty() && self.audio_drained(now) {
            Tick::Ended
        } else {
            Tick::Idle
        }
    }
}

/// EDITMAP (LEDGER SR223): the picture's stream (the video, else the first audio stream) and its edit list laid by the
/// editor's ONE mapping, `Timeline::lay_edit_list`, on a timeline of ns ticks (source time 0 = the stream's first pts).
fn edit_map_of(demux: Option<&Demuxer>, vtrack: Option<&Track>) -> Vec<timeline_core::Clip> {
    let Some(d) = demux else { return Vec::new() };
    let i = match vtrack {
        Some(vt) => d.track_index(vt.id),
        None => d.tracks().iter().position(|t| t.kind == TrackKind::Audio),
    };
    let Some(i) = i else { return Vec::new() };
    let edits = d.edit_list(i);
    if edits.is_empty() {
        return Vec::new();
    }
    let t = &d.tracks()[i];
    let origin = d.track_samples(i).map(|s| t.to_ns(s.pts)).min().unwrap_or(0);
    let mut tl = timeline_core::Timeline::new(1_000_000_000);
    let src = tl.add_source("PLAY", t.duration_ns as i64);
    let kind = if t.kind == TrackKind::Video { timeline_core::Kind::Video } else { timeline_core::Kind::Audio };
    let track = tl.add_track(kind);
    match tl.lay_edit_list(track, src, edits, t.timebase, origin) {
        Ok(tl) => {
            let clips = tl.tracks[track].clips.clone();
            if clips.len() > 1 {
                log::info!("[STRIA] :: edit list: {} segments mapped; playback follows the first media edit", clips.len());
            }
            clips
        }
        Err(e) => {
            log::info!("[STRIA] :: edit list not mapped: {e}");
            Vec::new()
        }
    }
}

/// HEVCPAL-SWAP (LEDGER SR304) / SWAPBACK (LEDGER SR329): a decoder that refuses the stream MID-STREAM hands the picture to
/// the labelled stand-in ONCE and takes it back at a later keyframe it decodes — the swap is [`crate::decode_swap`]'s, shared
/// with the editor; the Player presents the frames it gave in order and, on a swap, `MediaInfo` says which decoder plays
/// (`real_video`, `video_decoder`). A corrupt packet, or any error once the stand-in plays, keeps the per-packet warning.
impl Player {
    fn video_decoded(&mut self, d: crate::decode_swap::Decoded) {
        for f in d.frames {
            self.insert_frame(f);
        }
        if d.swap.is_some() {
            if let Some(v) = self.vdec.as_ref() {
                self.info.real_video = v.is_real();
                self.info.video_decoder = v.name().to_string();
            }
        }
    }
}

/// SWAPBACKSEEK (LEDGER SR353): a seek restarts the video decode at the keyframe at or before the target with the in-band
/// parameter sets in effect there ([`crate::decode_swap::DecodeSwap::reseed`], the one the editor's run open uses), and
/// `MediaInfo` names the decoder that now plays (a seek out of a refused span plays the real decoder again at once).
impl Player {
    fn reseed_video(&mut self, ns: i64) {
        let (Some(v), Some(vt), Some(d)) = (self.vdec.as_mut(), self.vtrack.as_ref(), self.demux.as_ref()) else { return };
        self.vswap.reseed(v, vt, d, ns);
        self.info.real_video = v.is_real();
        self.info.video_decoder = v.name().to_string();
    }
}

// ---- NLESTANDINAUDIO (LEDGER SR703): the audio track's decoder-or-stand-in and its mid-stream swap (named tail block) ----
/// NLESTANDINAUDIO (LEDGER SR703): the audio side of SWAPBACK ([`crate::decode_swap`]'s shape, not its code): a container
/// audio track whose decoder is missing or refuses plays a SILENT stand-in — zeros at the decoder's rate and channels, each
/// refused packet's own interval (`Packet::duration`), placed by [`Player`]'s one `queue_audio`, so the device keeps
/// consuming and the audio clock stays the media clock while the video keeps its pace. One `audio decode: swapped to
/// stand-in: <why>` line per swap. A refusing real decoder is RESET and parked (an erring packet adds nothing to the
/// gapless trimmer's count, so without the reset every later block would be stamped one packet early; the reset re-anchors
/// at the next packet's own pts); every later KEYFRAME packet is offered to it once, and when it decodes it plays again
/// (one `audio decode: swapped back at <pts ns>` line). Every real-decoder error swaps (AAC conceals a damaged unit itself
/// and never errs). No decoder at open = an open-time stand-in, never probed, and only beside a video track: a pure-audio
/// stream with no decoder still fails its open (nothing would play), as does the bare-audio-file path. A seek un-parks
/// (the real decoder is retried at the target, as SWAPBACKSEEK's reseed does). Tick thread only: no lock.
pub struct AudioSwap {
    /// The registry's decoder (playing, or parked while `on_stand_in`); None = the open-time stand-in.
    real: Option<Box<dyn AudioTrackDecoder>>,
    on_stand_in: bool,
    rate: u32,
    channels: u16,
    timebase: gneiss_pal::dsp::demux::Timebase,
    timing: Timing,
}

impl AudioSwap {
    /// The ONE audio-track open: `audio_decoder_for` wrapped in the swap; with no decoder, the silent stand-in when
    /// `has_video` and the track states its rate and channels (Opus plays at 48 kHz, as [`Player::probe_audio_rate`]), else
    /// the registry's error.
    pub fn open(track: &Track, timing: Timing, has_video: bool) -> Result<Box<dyn AudioTrackDecoder>, gneiss_pal::dsp::video::DecodeError> {
        Self::open_said(track, timing, has_video, true)
    }

    /// PLAYERFACE (SR1455): [`AudioSwap::open`], its open-time stand-in line said only when `say` (the Player's road
    /// runs: the Player's own open said it once).
    pub fn open_said(track: &Track, timing: Timing, has_video: bool, say: bool) -> Result<Box<dyn AudioTrackDecoder>, gneiss_pal::dsp::video::DecodeError> {
        match audio_decoder_for(track, timing) {
            Ok(d) => Ok(Box::new(AudioSwap { rate: d.sample_rate(), channels: d.channels(), real: Some(d), on_stand_in: false, timebase: track.timebase, timing })),
            Err(e) => {
                let rate = if track.codec == gneiss_pal::dsp::demux::Codec::Opus { 48_000 } else { track.sample_rate };
                if !has_video || rate == 0 || track.channels == 0 {
                    return Err(e);
                }
                if say {
                    log::warn!("[STRIA] :: audio decode: swapped to stand-in: {e}");
                }
                Ok(Box::new(AudioSwap { real: None, on_stand_in: true, rate, channels: track.channels, timebase: track.timebase, timing }))
            }
        }
    }

    /// True while the silent stand-in plays (parked real decoder, or none at open).
    pub fn on_stand_in(&self) -> bool {
        self.on_stand_in
    }

    /// The stand-in's block for `p`: zeros over the packet's interval on the presented timeline, cut at the track's end.
    fn silence(&self, p: &Packet) -> gneiss_pal::dsp::audio_track::AudioBlock {
        let pts_ns = self.timebase.to_ns(p.pts) - self.timing.shift_ns;
        let mut dur_ns = self.timebase.to_ns(p.duration as i64);
        if let Some(end) = self.timing.end_ns {
            dur_ns = dur_ns.min(end - pts_ns);
        }
        let frames = ((dur_ns.max(0) as i128 * self.rate as i128 + 500_000_000) / 1_000_000_000) as usize;
        gneiss_pal::dsp::audio_track::AudioBlock { pts_ns, sample_rate: self.rate, channels: self.channels, samples: vec![0.0; frames * self.channels.max(1) as usize] }
    }
}

impl AudioTrackDecoder for AudioSwap {
    fn name(&self) -> &'static str {
        match &self.real {
            Some(d) if !self.on_stand_in => d.name(),
            _ => "stand-in",
        }
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn decode(&mut self, p: &Packet) -> Result<gneiss_pal::dsp::audio_track::AudioBlock, gneiss_pal::dsp::video::DecodeError> {
        if self.real.is_none() || (self.on_stand_in && !p.keyframe) {
            return Ok(self.silence(p));
        }
        let Some(real) = self.real.as_mut() else { return Ok(self.silence(p)) };
        match real.decode(p) {
            Ok(b) => {
                if self.on_stand_in {
                    self.on_stand_in = false;
                    log::info!("[STRIA] :: audio decode: swapped back at {}", self.timebase.to_ns(p.pts));
                }
                Ok(b)
            }
            Err(e) => {
                real.reset();
                if !self.on_stand_in {
                    self.on_stand_in = true;
                    log::warn!("[STRIA] :: audio decode: swapped to stand-in: {e}");
                }
                Ok(self.silence(p))
            }
        }
    }
    fn reset(&mut self) {
        if let Some(r) = self.real.as_mut() {
            r.reset();
            self.on_stand_in = false;
        }
    }
}

/// NLESTANDINAUDIO (LEDGER SR703): `MediaInfo::audio_decoder` names the decoder that plays ("stand-in" while parked).
impl Player {
    fn audio_swap_info(&mut self) {
        if let Some(AudioSrc::Track { dec, .. }) = self.audio.as_ref() {
            if self.info.audio_decoder != dec.name() {
                self.info.audio_decoder = dec.name().to_string();
            }
        }
    }
}

// ---- STRIAINFOBITRATE (LEDGER SR728): MediaInfo's bit rate (named tail block) ----
// The forms, the file's truth first and the declared rate in parentheses (kb/s = nearest thousand bits per second):
// btrt avg + SPS HRD "<avg> kb/s (HRD <rate>)", btrt avg "<avg> kb/s", HRD alone "<rate> kb/s (HRD)", else the measured
// "~<file bits / duration> kb/s", else "". Owed: STRIA-INFO-BITRATE-WIRE (the kernel player), STRIA-INFO-BITRATE-LIVE (a live
// stream: the last second), STRIA-INFO-AUDIO-BITRATE (the audio track's esds / btrt), STRIA-INFO-BITRATE-FACE (MediaOpened).

/// bits per second as whole kb/s, rounded to nearest.
fn kbps(bps: u64) -> u64 {
    bps.saturating_add(500) / 1000
}

/// [`MediaInfo::bitrate`] from the video track's MP4 `btrt` (bufferSizeDB, maxBitrate, avgBitrate; SR720), its SPS's NAL HRD
/// BitRate (SR708, through `gneiss_pal::dsp::video::hrd_bit_rate`), and the file's byte count over its duration.
pub fn bitrate_of(btrt: Option<(u32, u32, u32)>, hrd_bps: Option<u64>, file_bytes: u64, duration_ns: u64) -> String {
    let avg = btrt.map(|(_, _, avg)| avg as u64).filter(|&a| a > 0);
    let hrd = hrd_bps.filter(|&r| r > 0);
    match (avg, hrd) {
        (Some(a), Some(r)) => format!("{} kb/s (HRD {})", kbps(a), kbps(r)),
        (Some(a), None) => format!("{} kb/s", kbps(a)),
        (None, Some(r)) => format!("{} kb/s (HRD)", kbps(r)),
        (None, None) if file_bytes > 0 && duration_ns > 0 => {
            let bps = (file_bytes as u128 * 8 * 1_000_000_000 / duration_ns as u128).min(u64::MAX as u128) as u64;
            format!("~{} kb/s", kbps(bps))
        }
        (None, None) => String::new(),
    }
}

/// The open wire: `[STRIA] :: open: video=<codec|-> audio=<codec|-> size=<w>x<h> duration_ns=<d> bitrate="<s>" audio_bitrate="<s>"` (SR742's token last).
pub fn open_line(i: &MediaInfo) -> String {
    let or_dash = |s: &str| if s.is_empty() { "-".to_string() } else { s.to_string() };
    format!("[STRIA] :: open: video={} audio={} size={}x{} duration_ns={} bitrate=\"{}\" audio_bitrate=\"{}\"", or_dash(&i.video), or_dash(&i.audio), i.width, i.height, i.duration_ns, i.bitrate, i.audio_bitrate)
}

// ---- STRIAINFOBITRATEFACE (LEDGER SR734): MediaOpened's one-line summary for a person (named tail block) ----
// The open wire's twin for people: bandy `SMessage::MediaOpened.info`, filled by media_bus's two open sites. Built only from
// MediaInfo's own strings (`video_profile` as gneiss_pal's profile_tokens wrote it, `bitrate` as `bitrate_of` filled it). Owed:
// STRIA-INFO-FACE-HOST (no host player face reads MediaOpened; stria-view is the editor), STRIA-INFO-FACE-KERNEL, STRIA-INFO-REEL.

/// `<video codec> <W>x<H> <profile tokens> <bit rate>`, empty parts dropped (an audio-only file: its `~` rate alone; none: "").
pub fn summary_line(i: &MediaInfo) -> String {
    summary_parts(&i.video, i.width, i.height, &i.video_profile, &i.bitrate, &i.audio_decoder, &i.audio_bitrate) // STRIAINFOREEL (SR743) / STRIAINFOREELAUDIO (SR761): the ONE formatter (file tail)
}

// ---- STRIAINFOAUDIOBITRATE (LEDGER SR742): MediaInfo's audio bit rate (named tail block) ----
// The audio's own rate through THE rule (`bitrate_of`): PCM's exact channels x rate x bits enters as the btrt avg (no `~`), else the
// track's btrt or, for an mp4a without one, its esds DecoderConfigDescriptor (demux_core `parse_esds` into `Track::btrt`), else `~` the
// track's own sample bytes over its span (an audio file: the file's bytes, the file being the audio). `summary_line` gains
// ` | <audio decoder> <rate>` after the video part (the audio part alone without video). Owed: STRIA-INFO-AUDIO-BITRATE-MKVTAGS
// (mkvmerge's BPS statistics tag), STRIA-INFO-AUDIO-BITRATE-INDEXED (a lazily indexed / live demuxer sums only its window).

/// PCM's exact bit rate in bits per second: channels x sample rate x bits per sample; `None` when any is unknown (0).
pub fn pcm_bitrate(channels: u16, rate: u32, bits: u16) -> Option<u64> {
    Some(channels as u64 * rate as u64 * bits as u64).filter(|&b| b > 0)
}

/// [`MediaInfo::audio_bitrate`] from the audio source the open holds (a container track, or an audio file's decoder).
fn audio_bitrate_of(audio: Option<&AudioSrc>, demux: Option<&Demuxer>, file_bytes: u64, duration_ns: u64) -> String {
    let exact = |bps: Option<u64>| bps.map(|b| (0u32, 0u32, b.min(u32::MAX as u64) as u32));
    match audio {
        Some(AudioSrc::Track { track, .. }) => track_audio_bitrate(track, demux), // STRIAINFOREELAUDIO (SR761): the lifted Track arm (file tail)
        Some(AudioSrc::File { dec, .. }) => {
            let i = dec.info();
            let pcm = if i.codec == ac::Codec::Pcm { pcm_bitrate(i.channels, i.rate, i.bits) } else { None };
            bitrate_of(exact(pcm), None, file_bytes, duration_ns)
        }
        Some(AudioSrc::Road) | None => String::new(),
    }
}

// ---- STRIAINFOREEL (LEDGER SR743): the person's media line from its parts (named tail block) ----
// THE one formatter of the person's line: `summary_line` (the Player's MediaInfo, SR734) and `nle::Sources::summary` (an editor
// reel, from the same `Track` facts the Player reads) both call it. STRIA-INFO-REEL-AUDIO BUILT by SR761 (the audio pair and SR742's ` | ` join, below).

/// `<video codec> <W>x<H> <profile tokens> <bit rate>`, empty parts dropped (the size only when both sides are > 0); then
/// STRIAINFOREELAUDIO (SR761, SR742's rule): ` | <audio decoder> <audio bit rate>` when the audio's rate is known, the audio part
/// alone with no video codec (it says the audio's rate better than the file's `~`); no audio rate: the video part unchanged.
pub fn summary_parts(video: &str, width: u32, height: u32, profile: &str, bitrate: &str, audio: &str, audio_bitrate: &str) -> String {
    let size = if width > 0 && height > 0 { format!("{width}x{height}") } else { String::new() };
    let video_part = [video, size.as_str(), profile, bitrate].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<&str>>().join(" ");
    if audio_bitrate.is_empty() {
        return video_part;
    }
    let audio_part = [audio, audio_bitrate].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<&str>>().join(" ");
    if video.is_empty() || video_part.is_empty() { audio_part } else { format!("{video_part} | {audio_part}") }
}

// ---- STRIAINFOREELAUDIO (LEDGER SR761): a reel's audio decoder token and rate from its Track (named tail block) ----
// Both roads' audio part from the same facts: the Player (`audio_bitrate_of`'s Track arm, `MediaInfo::audio_decoder` from the decoder
// it opened) and the editor (`nle::Sources::summary` over the reel's audio Track). Owed: STRIA-INFO-REEL-AUDIO-KERNEL (the kernel
// NLE's reel line), STRIA-INFO-REEL-AUDIO-CACHE (name the decoder once per reel at `Sources::add`, not per summary).

/// A container audio track's rate through THE rule (`bitrate_of`): PCM exact (channels x rate x bits), else the track's btrt / esds
/// avg, else `~` the track's own sample bytes (from `demux`) over its span.
pub fn track_audio_bitrate(track: &Track, demux: Option<&Demuxer>) -> String {
    let pcm = match &track.codec {
        gneiss_pal::dsp::demux::Codec::Pcm { bits, .. } => pcm_bitrate(track.channels, track.sample_rate, *bits),
        _ => None,
    };
    let exact = pcm.map(|b| (0u32, 0u32, b.min(u32::MAX as u64) as u32));
    let bytes = demux.and_then(|d| Some(d.track_samples(d.track_index(track.id)?).map(|s| s.size as u64).sum::<u64>())).unwrap_or(0);
    bitrate_of(exact.or(track.btrt), None, bytes, track.duration_ns)
}

/// The decoder token a person reads for a container audio track: the registry's own decoder name (`audio_decoder_for`, the decoder
/// `AudioSwap::open` wraps: "pcm", "aac-lc", "opus", ...), else AudioSwap's "stand-in" when no decoder fits. Builds and drops the
/// decoder; logs nothing.
pub fn track_audio_decoder(track: &Track, demux: &Demuxer) -> &'static str {
    audio_decoder_for(track, Timing::of(demux, track)).map_or("stand-in", |d| d.name())
}

// ---- PLAYERFACE (LEDGER SR1454): the Player's pictures from the editor's renderer (named tail block) ----

/// PLAYERFACE (SR1454): the video track's sample pts (ns), sorted (empty without a picture).
fn video_pts(demux: Option<&Demuxer>, vtrack: Option<&Track>) -> Vec<i64> {
    let (Some(d), Some(vt)) = (demux, vtrack) else { return Vec::new() };
    let Some(i) = d.track_index(vt.id) else { return Vec::new() };
    let mut v: Vec<i64> = d.track_samples(i).map(|s| vt.to_ns(s.pts)).collect();
    v.sort_unstable();
    v
}

/// PLAYERFACE (SR1454): the Player's sink as the road sees it: a step's time (timeline ticks, ns from the stream's first
/// picture) handed on as the source pts of the picture it shows (the newest sample at or before it: after a seek, the
/// picture that COVERS the target, as the old Player showed it), its ordinal the count of samples before that one.
struct RoadSink<'a> {
    inner: &'a mut dyn FrameSink,
    vpts: &'a [i64],
    /// The timeline's tick and its video clips: a step's source time is its clip's `src_at` (EDITLISTPLAY: any segment,
    /// speed or direction).
    tb: timeline_core::Timebase,
    clips: &'a [timeline_core::Clip],
    shown: Option<(u64, i64)>,
}

impl RoadSink<'_> {
    /// Step `out_t`'s picture: its ordinal (the samples before it) and its pts on the Player's clock ([`prog0`] plus its
    /// programme start: a 1x clip's picture starts where its own sample falls in the clip, so a seek's covering picture
    /// keeps its own time; on the grid, the step's time).
    fn at(&self, out_t: i64) -> (u64, i64) {
        let v0 = self.vpts.first().copied().unwrap_or(0);
        let c = self.clips.iter().rev().find(|c| c.at <= out_t).or(self.clips.first());
        let src_t = c.map_or(out_t, |c| c.src_at(out_t));
        let t = self.tb.to_ns(src_t).saturating_add(v0);
        let k = self.vpts.partition_point(|&p| p <= t).saturating_sub(1);
        let prog = match c {
            Some(c) if c.rate_q16 == 0x1_0000 && !c.reverse => self.tb.to_ns(c.at) + (self.vpts.get(k).copied().unwrap_or(t) - v0) - self.tb.to_ns(c.src_in),
            _ => self.tb.to_ns(out_t),
        };
        (k as u64, prog0(self.vpts, self.tb, self.clips).saturating_add(prog))
    }
}

/// PLAYERFACE (SR1454): where the programme starts on the Player's clock (presentation time, the demuxer's edit shift
/// applied): the stream's first sample plus the first clip's source in, less its place (no edit list: the first pts).
fn prog0(vpts: &[i64], tb: timeline_core::Timebase, clips: &[timeline_core::Clip]) -> i64 {
    let v0 = vpts.first().copied().unwrap_or(0);
    clips.first().map_or(v0, |c| v0 + tb.to_ns(c.src_in) - tb.to_ns(c.at))
}

impl FrameSink for RoadSink<'_> {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        let (k, pts) = self.at(out_t);
        self.shown = Some((k, pts));
        self.inner.present(pts, w, h, rgba);
    }
    fn takes_planes(&self) -> bool {
        self.inner.takes_planes()
    }
    fn present_planes(&mut self, out_t: i64, p: &Planes) -> bool {
        let (k, pts) = self.at(out_t);
        let took = self.inner.present_planes(pts, p);
        if took {
            self.shown = Some((k, pts));
        }
        took
    }
}

impl Player {
    /// SR1454: the road's new drops into the scheduler's stats (`MediaEnded`'s presented + dropped).
    fn count_drops(&mut self) {
        if let Ok(r) = &self.road {
            let d = r.dropped();
            self.sched.stats.dropped += d.saturating_sub(self.road_dropped);
            self.road_dropped = d;
        }
    }

    /// One refresh's picture from the road (see [`RoadSink`]); true: one was presented. The road's end is the picture's
    /// end; a refusal stops playback by name, as a read fault does.
    fn road_tick(&mut self, now: i64, sink: &mut dyn FrameSink) -> bool {
        use timeline_core::render::Video;
        let due = now.saturating_add(self.early_ns).saturating_sub(self.prog0_now());
        let Ok(road) = self.road.as_mut() else { return false };
        let mut rs = RoadSink { inner: sink, vpts: &self.vpts, tb: self.road_tb, clips: &self.road_clips, shown: None };
        let got = road.video(Some(due), &mut rs);
        let shown = rs.shown;
        match got {
            Ok(Video::Shown(_)) => {
                self.count_drops();
                let Some((k, pts)) = shown else { return false };
                self.sched.stats.presented += 1;
                if let Some(real) = self.road.as_ref().ok().and_then(crate::nle::PlayerRoad::shown_real) {
                    // SWAPBACK on the road: MediaInfo names the decoder whose picture is on the glass
                    self.info.real_video = real;
                    let name = if real { &self.decoder_names.0 } else { &self.decoder_names.1 };
                    if !name.is_empty() {
                        self.info.video_decoder = name.clone();
                    }
                }
                self.meter.av_offset(pts, now);
                self.ordinal = Some(k);
                self.on_glass = Some(pts);
                true
            }
            Ok(Video::End) => {
                self.count_drops();
                self.video_end = true;
                false
            }
            Ok(_) => false,
            Err(e) => {
                self.stop(e.to_string());
                false
            }
        }
    }
}

// ---- PLAYERFACE (LEDGER SR1455): the Player's sound from the editor's renderer (named tail block) ----

/// PLAYERFACE (SR1455): the road's float mix as the Player takes it: stereo frames up to `room`, each chunk at its frame.
struct FloatFeed {
    room: usize,
    got: Vec<(u64, Vec<f32>)>,
}

impl timeline_core::render::PcmSink for FloatFeed {
    fn write(&mut self, _at: u64, _pcm: &[i16]) -> usize {
        0 // never offered: this sink takes float (RENDER-PCM-FLOAT C: a float sink gets only float)
    }
    fn takes_float(&self) -> bool {
        true
    }
    fn write_float(&mut self, at: u64, pcm: &[f32]) -> usize {
        let n = (pcm.len() / 2).min(self.room);
        if n > 0 {
            self.got.push((at, pcm[..n * 2].to_vec()));
            self.room -= n;
        }
        n
    }
}

impl Player {
    /// SR1455: the road's sound up to `AUDIO_AHEAD_NS` ahead, placed by the ONE `queue_audio` (its meters, its gap and
    /// drop rules) at the programme's start plus its frame. The road's end is the sound's end; "not yet" waits; a
    /// refusal stops by name.
    fn pump_road(&mut self) {
        use timeline_core::render::Sound;
        if !self.sound_on_road() || self.audio_eof {
            return;
        }
        let (rate, p0) = (self.audio_rate.max(1), self.prog0_now());
        loop {
            let ahead = self.audio_ahead_ns();
            if ahead >= AUDIO_AHEAD_NS {
                break;
            }
            let room = (((AUDIO_AHEAD_NS - ahead) as i128 * rate as i128 + 999_999_999) / 1_000_000_000) as usize; // frames, rounded up
            let room = room.max(1);
            let mut feed = FloatFeed { room, got: Vec::new() };
            let Ok(road) = self.road.as_mut() else { return };
            let got = road.sound(&mut feed);
            // where the real samples end (frames of programme): nothing past it is queued (the road's silence to the clip's
            // stated end is not the file's sound)
            let end = road.sound_end().map(|e| ((e as i128 * rate as i128 + 500_000_000) / 1_000_000_000) as u64);
            for (at, pcm) in std::mem::take(&mut feed.got) {
                let n = end.map_or(pcm.len() / 2, |e| (e.saturating_sub(at) as usize).min(pcm.len() / 2));
                if n > 0 {
                    let pts = p0 + (at as i128 * 1_000_000_000 / rate as i128) as i64;
                    self.queue_audio(pts, rate, 2, &pcm[..n * 2]);
                }
                if end.is_some_and(|e| at + (pcm.len() / 2) as u64 >= e) {
                    self.audio_eof = true;
                }
            }
            if self.audio_eof {
                break;
            }
            match got {
                Ok(Sound::End) => {
                    self.audio_eof = true;
                    break;
                }
                Ok(Sound::Wrote(n)) if n > 0 => {}
                Ok(_) => break,
                // the programme is the source itself, laid at its STATED length: a stream that decodes out a little before
                // it (Opus's end trim) has ended, as the old pump's EOF said; a truncated file is a read fault, by name
                Err(crate::nle::RenderError::Short(_)) => {
                    self.audio_eof = true;
                    break;
                }
                Err(e) => {
                    self.stop(e.to_string());
                    return;
                }
            }
        }
    }
}
