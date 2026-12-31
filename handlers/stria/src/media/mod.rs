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
use gneiss_pal::dsp::avsync::{DriftMeter, DriftReport, MasterClock, SchedStats, Scheduler, TimeSource};
use gneiss_pal::dsp::demux::{Demuxer, Packet, Track, TrackKind};
use gneiss_pal::dsp::video::VideoDecoder;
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
    /// SR10876: the film's pictures found lost so far, each held over by the one before it; grows as it plays ([`summary_line`] says it, SR10963).
    pub lost_pictures: u64,
    /// SR11083: those not shown because the film was entered inside an intra refresh; not lost, and no line says it yet.
    pub lead_in_pictures: u64,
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

/// Audio queued ahead in the player (beyond the device ring), in ns.
const AUDIO_AHEAD_NS: i64 = 500_000_000;
/// Frames per read from a bare audio file.
const FILE_CHUNK: usize = 4096;

/// Where the audio comes from.
enum AudioSrc {
    /// A container track: packets from the demuxer through the registry.
    Track { track: Track, dec: Box<dyn AudioTrackDecoder> },
    /// A bare audio file (MP3/Ogg/FLAC/WAV/AIFF/ADTS): `dsp::audio`'s file decoder, which applies
    /// that format's own gapless rules (LAME/Xing, Ogg granules). Forward-only: a seek reopens
    /// the file and decodes up to the target.
    File { dec: Box<ac::Decoder>, rate: u32, channels: u16 }, // PLAYERFACE (SR1457): the open's decoder, read for MediaInfo only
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
    /// The pts of the picture on glass (PLAYERFACE: the road's, [`RoadSink`]).
    on_glass: Option<i64>,
    start_ns: i64,
    info: MediaInfo,
    /// EDITMAP (SR223): the stream's whole edit list as clips at ns ticks ([`Player::edit_segments`]); playback still
    /// follows the first media edit.
    edit_map: Vec<timeline_core::Clip>,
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
    /// NOCUES-PLAYER (LEDGER SR1535): a cue-less open's walk ([`walkgate`]); `None` for every other open.
    walk: Option<WalkGate>,
    /// AUDIO-SWAP-NAME-ROAD (LEDGER SR1537): the audio decoder's own name at open (`MediaInfo.audio_decoder` names the
    /// stand-in while the road's audio run plays it, then this again).
    audio_real_name: String,
}

/// AETHERMEDIA2 (SR134) / PLAYERFACE (SR1457): a live session's state. Its runs continue in each refreshed demuxer on the
/// road (`nle::LiveSlot`): the old cursor bookkeeping (the delivered decode times, the seek target) is gone.
#[derive(Default)]
struct Live {
    /// endOfStream: running out of data is the end.
    ended: bool,
    /// The clock is held at the buffered end (HTML `waiting`).
    waiting: bool,
    /// SR1457: the road's sound reached the buffered end (until the next refresh).
    sound_at_end: bool,
    /// SR1457 (PLAYER-GAP-RULE): the picture due is not buffered yet (the road answered Waiting): a gap, or the end.
    video_waits: bool,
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
        Self::open_from(crate::media_open::Opened::from_bytes(bytes)?, time, aout, display_hz).and_then(Player::on_file_road)
    }

    /// DEMUX-READ-SPANS-PLAYER (LEDGER SR1435): open the stream [`crate::media_open::Opened`] opened once (a file through
    /// its source, never whole: [`crate::media_open::Opened::from_source`]), as [`Player::open`] does bytes in hand.
    pub fn open_opened(o: crate::media_open::Opened, time: Arc<dyn TimeSource>, aout: Option<Box<dyn AudioOut>>, display_hz: u32) -> Result<Player, OpenError> {
        Self::open_from(o, time, aout, display_hz).and_then(Player::on_file_road)
    }

    /// PLAYERFACE (SR1454): a FILE whose pictures come from the road holds no video decoder of its own (the road's runs
    /// decode; `MediaInfo` keeps the names the open read). A live session keeps it: its pump plays until stage 5.
    fn on_file_road(mut self) -> Result<Player, OpenError> {
        // PLAYERFACE (SR1457, the cut): ONE engine. A session whose road the editor's engine refuses is refused at open by
        // the engine's own words (no second decode path to fall back on): a layout no map covers, a picture no size states
        let road = match &self.road {
            Ok(r) => r,
            Err(e) => return Err(OpenError::NoMedia(format!("the player's engine refuses it: {e}"))),
        };
        // the sound from the road at the Player's own rate (stereo, the mix's float); the open's decoder is dropped
        let fmt = road.format();
        if self.audio.is_some() {
            if fmt != Some((self.audio_rate, 2)) {
                return Err(OpenError::NoMedia(format!("the player's engine plays its sound as {fmt:?}, not {} Hz stereo", self.audio_rate)));
            }
            self.audio = Some(AudioSrc::Road);
        }
        // SR1455: a session runs its clock on the programme from its start (an edit list's first picture and sound at once)
        let p0 = self.prog0_now();
        if p0 != self.start_ns {
            (self.start_ns, self.audio_base_ns) = (p0, p0);
            self.clock.seek(p0);
        }
        Ok(self)
    }

    /// PLAYERFACE (SR1455): the sound comes from the road.
    fn sound_on_road(&self) -> bool {
        matches!(self.audio, Some(AudioSrc::Road)) && self.road.is_ok()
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
        // PLAYERFACE (SR1457): the road over a LIVE source (growing until endOfStream), opened again over the same parts
        if let Ok(r) = std::mem::replace(&mut p.road, Err(crate::nle::RenderError::Demux(String::new()))) {
            p.road = crate::nle::Sources::into_live(r.into_parts()).and_then(|parts| crate::nle::PlayerRoad::open(parts, 0).map_err(|(_, e)| e));
        }
        let mut p = p.on_file_road()?;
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
        let host = crate::nle::Sources::from_opened("P", &mut opened).and_then(first_walk).and_then(|parts| crate::nle::PlayerRoad::open(parts, 0).map_err(|(_, e)| e));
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
                                let first = crate::nle::first_ns(&demux, idx).unwrap_or(0) - timing.shift_ns; // TABLE-CALLERS (SR1508): demux_core's first_pts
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
                    crate::nle::first_ns(&demux, vi) // TABLE-CALLERS (SR1508): demux_core's first_pts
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
                    let _ = src; // the road's runs read the file (`nle::BareRun`): the open states its facts only
                    let src = AudioSrc::File { dec, rate: info.rate, channels: info.channels };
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
        let (width, height) = if width == 0 || height == 0 { host.as_ref().ok().and_then(|r| r.parts().1.picture_size(timeline_core::SourceId(0))).unwrap_or((width, height)) } else { (width, height) }; // MEDIAINFO-SIZE-FROM-PICTURE (SR1547): a track stating 0 x 0 shows its first picture's size, as it plays (SR1538)
        // TABLE-CALLERS (SR1508): a fault reading the audio table's sizes refuses the open by name, as every read fault at open
        let audio_bitrate = audio_bitrate_of(audio.as_ref(), demux.as_ref(), file_bytes, duration_ns).map_err(OpenError::Container)?;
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
            lost_pictures: 0,
            lead_in_pictures: 0,
            bitrate: bitrate_of(vtrack.as_ref().and_then(|t| t.btrt), vtrack.as_ref().and_then(gneiss_pal::dsp::video::hrd_bit_rate), file_bytes, duration_ns),
            audio_bitrate, // STRIAINFOAUDIOBITRATE (SR742): the audio's own rate
        };
        log::info!("{}", open_line(&info)); // STRIAINFOBITRATE (SR728): the open wire
        let audio_real_name = info.audio_decoder.clone(); // SR1537
        let early = 500_000_000 / display_hz.max(1) as u64;
        let edit_map = edit_map_of(demux.as_ref(), vtrack.as_ref());
        let (vpts, walk) = match walked_vpts(&host) { Some((v, g)) => (v, Some(g)), None => (crate::nle::busy_again(|| video_pts(demux.as_ref(), vtrack.as_ref())).map_err(OpenError::Container)?, None) }; // NOCUES-PLAYER (SR1535): a cue-less open's pictures from its walk; TABLE-CALLERS (SR1508): a read fault refuses the open by name
        let decoder_names = match (&vtrack, &vdec) {
            (Some(t), Some(d)) => (if d.is_real() { d.name().to_string() } else { String::new() }, gneiss_pal::dsp::video::TestPattern::stand_in(t).name().to_string()),
            _ => (String::new(), String::new()),
        };
        Ok(Player {
            demux,
            vtrack,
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
            on_glass: None,
            start_ns,
            info,
            edit_map,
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
            walk,
            audio_real_name,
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
        self.vtrack.is_some() && self.road.is_ok()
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

    /// Seek: a new road from `ns` (LONGPLAY-SEEK, PLAYERFACE SR1456): the device ring is flushed, so no pre-seek audio plays
    /// after the jump; the first picture is the one covering `ns` (the last at or past the end).
    pub fn seek(&mut self, ns: i64) {
        if self.stopped.is_some() {
            return; // SR1435: a stopped session stays stopped (the file it read is not the file on disk)
        }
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
        self.on_glass = None;
        self.clock.seek(ns);
        self.video_end = false;
        self.road_dropped = 0;
        if self.walk_defer(ns) {
            return; // NOCUES-PLAYER (SR1535): the road is rebuilt once the target's stretch is walked
        }
        self.reroad(ns);
    }

    /// PLAYERFACE (SR1454; LONGPLAY-SEEK): a new road from the target over the same parts.
    fn reroad(&mut self, ns: i64) {
        let origin = self.vpts.first().copied().unwrap_or(0);
        let mut from = (ns - self.prog0_now()).max(0);
        // a seek at or past the LAST picture starts the road on that picture (the old Player showed it there; a run has no
        // picture after it to hold the last one against): exact for a one-segment 1x reel, the old Player's case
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
        match &self.road {
            Ok(r) => (self.road_tb, self.road_clips) = (r.programme().0, r.programme().1.to_vec()),
            Err(e) => {
                let why = e.to_string();
                self.stop(why);
            }
        }
    }

    fn audio_next_ns(&self) -> i64 {
        self.audio_base_ns + (self.audio_frames as i128 * 1_000_000_000 / self.audio_rate.max(1) as i128) as i64
    }

    /// Place a block of the road's stereo mix on the timeline: drop what lies before the next expected sample, fill a gap
    /// with silence, meter it, queue it (PLAYERFACE SR1457: the Player maps no channels of its own).
    fn queue_audio(&mut self, pts_ns: i64, rate: u32, stereo: &[f32]) {
        if rate != self.audio_rate || stereo.is_empty() {
            if rate != self.audio_rate && !stereo.is_empty() {
                log::warn!("[STRIA] :: audio rate changed mid-stream ({} → {rate}); block skipped", self.audio_rate);
            }
            return;
        }
        let frames = stereo.len() / 2;
        let next = self.audio_next_ns();
        let diff = ((pts_ns - next) as i128 * rate as i128 / 1_000_000_000) as i64;
        let mut stereo = stereo.to_vec();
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

    fn audio_ahead_ns(&self) -> i64 {
        if self.audio_rate == 0 {
            return i64::MAX;
        }
        let stretched = (self.stretched.len() / 2) as f64 * self.rate;
        ((self.pending.len() / 2) as f64 + stretched) as i64 * 1_000_000_000 / self.audio_rate as i64
    }

    /// PLAYERFACE (SR1454-SR1457): everything a session plays comes from the editor's renderer; the sound is fetched ahead
    /// here ([`Player::pump_road`]); the pictures are asked for at each refresh ([`Player::road_tick`]).
    fn pump(&mut self) {
        self.pump_road();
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

    /// AETHERMEDIA2 (SR134) / PLAYERFACE (SR1457): the live session is out of data at the clock: hold the clock and the
    /// device (`waiting`) once the last buffered picture is on glass, or the sound has played to the buffered end; release
    /// when a refresh brings more. A growing source has no end: the end comes only after endOfStream.
    fn live_stall(&mut self) {
        let Some(l) = self.live.as_ref() else { return };
        let (ended, waiting, sound_at_end, video_waits) = (l.ended, l.waiting, l.sound_at_end, l.video_waits);
        if ended {
            if waiting {
                self.live.as_mut().unwrap().waiting = false;
                if self.running && !self.rate_held {
                    self.play();
                }
            }
            return;
        }
        let now = self.clock.media_ns();
        // the last buffered picture is on glass (nothing left to show), or the picture due waits (PLAYER-GAP-RULE: a gap
        // between buffered ranges STALLS, as HTML does, never plays through)
        let video_starved = self.vtrack.is_some() && (video_waits || self.on_glass.is_some() && self.on_glass == self.vpts.last().copied());
        let audio_starved = self.audio.is_some() && sound_at_end && self.pending.is_empty() && self.stretched.is_empty() && self.audio_drained(now);
        let starved = video_starved || audio_starved;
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
        self.live.as_ref().is_some_and(|l| l.waiting) || self.walk_waiting() // NOCUES-PLAYER (SR1535): or the walk is behind
    }

    /// AETHERMEDIA2 (SR134) / PLAYERFACE (SR1457): the appended segments changed: `demux` holds every buffered frame,
    /// `ended` is endOfStream. The road's live source is refreshed (its runs continue after their last packet) and its clip
    /// grows to the new length.
    pub fn refresh_live(&mut self, demux: Demuxer, duration_ns: u64, ended: bool) {
        let Some(l) = self.live.as_mut() else { return };
        l.ended = ended;
        l.sound_at_end = false;
        l.video_waits = false;
        self.info.duration_ns = duration_ns;
        self.vpts = match crate::nle::busy_again(|| video_pts(Some(&demux), self.vtrack.as_ref())) {
            Ok(v) => v,
            Err(e) => return self.stop(e.to_string()), // TABLE-CALLERS (SR1508): a live demuxer is in memory; a fault would stop by name
        };
        let Ok(road) = self.road.as_mut() else { return };
        if let Err(e) = road.refresh_live(demux, ended) {
            self.stop(e.to_string());
            return;
        }
        (self.road_tb, self.road_clips) = (road.programme().0, road.programme().1.to_vec());
        self.audio_eof = false;
        self.video_end = false;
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
        self.pending.clear();
        self.stretched.clear();
        if let Some(w) = self.stretch.as_mut() {
            w.reset();
        }
        if let Some(o) = self.aout.as_mut() {
            o.flush();
            o.set_paused(true);
        }
        self.video_end = true;
        self.audio_eof = true;
    }

    /// SR1415: the meters that came due since the last call ([`Levels`]), in order; read after each [`Player::tick`].
    pub fn take_levels(&mut self) -> Vec<Levels> {
        std::mem::take(&mut self.due)
    }

    /// One display refresh.
    pub fn tick(&mut self, sink: &mut dyn FrameSink) -> Tick {
        if self.stopped.is_some() {
            return Tick::Stopped; // SR1435: nothing new after the stop; the sink keeps the frame it last took
        }
        if self.walk_gate() {
            return if self.stopped.is_some() { Tick::Stopped } else { Tick::Idle }; // NOCUES-PLAYER (SR1535): waiting for the walk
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
            if !presented && self.on_glass.is_some() {
                self.sched.stats.repeated += 1; // SR1454: the scheduler's own rule for a held refresh
            }
        }
        if presented {
            Tick::Presented
        } else if self.vtrack.is_some() && self.video_end && (self.audio.is_none() || (self.pending.is_empty() && self.stretched.is_empty() && self.audio_drained(now))) {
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
    let origin = crate::nle::first_ns(d, i).unwrap_or(0); // TABLE-CALLERS (SR1508): demux_core's first_pts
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

/// HEVCPAL-SWAP (SR304) / SWAPBACK (SR329) / SWAPBACKSEEK (SR353) on the road (PLAYERFACE SR1454): the swap and the seek's
/// reseed are the editor's runs' (`nle::Vid`, the one `DecodeSwap`); `MediaInfo` names the decoder whose picture is on glass
/// ([`Player::road_tick`]).

// STRIA-FILE-CAP (SR1530): the Player in files by what each part is; every item reachable as before.
mod info;
mod road;
mod walkgate; // NOCUES-PLAYER (LEDGER SR1535): the tick's gate on a cue-less open's walk
pub use info::*;
pub use walkgate::{walk_aim, walk_budget, walk_loads, WALK_AIM_PERCENT, FIRST_WALK_NS, WALK_AHEAD_NS, WALK_LOADS_FIRST, WALK_LOADS_MAX, WALK_MARGIN_NS, WALK_SHARE_PLAYING_NS, WALK_SHARE_WAITING_NS};
use walkgate::*;
use road::*; // no item of road.rs is pub: the Player's own
