// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The Player: the audio track's decoder-or-stand-in, and MediaInfo's lines (bit rates, the summary, a reel's audio) (STRIA-FILE-CAP SR1530: moved whole from media.rs).

use super::*;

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
    lost_fact(&summary_parts(&i.video, i.width, i.height, &i.video_profile, &i.bitrate, &i.audio_decoder, &i.audio_bitrate), i.lost_pictures) // STRIAINFOREEL (SR743) / STRIAINFOREELAUDIO (SR761): the ONE formatter (file tail)
}

/// SR10963: a media line with one more fact, ` | <n> pictures lost`; the line itself at none.
pub fn lost_fact(line: &str, lost: u64) -> String {
    match lost {
        0 => line.to_string(),
        1 => format!("{line} | 1 picture lost"),
        n => format!("{line} | {n} pictures lost"),
    }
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
pub(super) fn audio_bitrate_of(audio: Option<&AudioSrc>, demux: Option<&Demuxer>, file_bytes: u64, duration_ns: u64) -> Result<String, gneiss_pal::dsp::demux::Error> {
    let exact = |bps: Option<u64>| bps.map(|b| (0u32, 0u32, b.min(u32::MAX as u64) as u32));
    match audio {
        Some(AudioSrc::Track { track, .. }) => track_audio_bitrate_read(track, demux), // STRIAINFOREELAUDIO (SR761): the lifted Track arm (file tail); TABLE-CALLERS (SR1508): a fault is the open's
        Some(AudioSrc::File { dec, .. }) => {
            let i = dec.info();
            let pcm = if i.codec == ac::Codec::Pcm { pcm_bitrate(i.channels, i.rate, i.bits) } else { None };
            Ok(bitrate_of(exact(pcm), None, file_bytes, duration_ns))
        }
        Some(AudioSrc::Road) | None => Ok(String::new()),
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
///
/// TABLE-CALLERS (LEDGER SR1508): a fault reading the track's sizes (a paged table reads them through its pages) shows
/// [`UNREAD_RATE`], never a number; its words are logged here, once ([`track_audio_bitrate_read`] hands them to a caller
/// that refuses by them: the Player's open).
pub fn track_audio_bitrate(track: &Track, demux: Option<&Demuxer>) -> String {
    track_audio_bitrate_read(track, demux).unwrap_or_else(|e| {
        log::warn!("[STRIA] :: audio bitrate: {e}");
        UNREAD_RATE.to_string()
    })
}

/// TABLE-CALLERS (SR1508): what a person reads for a rate a read fault kept from being measured.
pub const UNREAD_RATE: &str = "?";

/// TABLE-CALLERS (SR1508): [`track_audio_bitrate`] with a read fault as its refusal. The sizes are read only when the rule
/// needs them (no exact PCM rate, no btrt / esds average): demux_core's `track_bytes` (a paged table's sizes read once and
/// kept), an index open its loaded window's as before.
pub fn track_audio_bitrate_read(track: &Track, demux: Option<&Demuxer>) -> Result<String, gneiss_pal::dsp::demux::Error> {
    let pcm = match &track.codec {
        gneiss_pal::dsp::demux::Codec::Pcm { bits, .. } => pcm_bitrate(track.channels, track.sample_rate, *bits),
        _ => None,
    };
    let exact = pcm.map(|b| (0u32, 0u32, b.min(u32::MAX as u64) as u32));
    let stated = exact.or(track.btrt);
    let mut bytes = 0;
    if let (true, Some(d)) = (stated.is_none_or(|(_, _, avg)| avg == 0), demux) {
        if let Some(i) = d.track_index(track.id) {
            if d.cueless() {
                return Ok(UNREAD_RATE.to_string()); // NOCUES-PLAYER (SR1535): a cue-less open's sizes are not read until walked: `?`, never the first Cluster's
            }
            bytes = if d.indexed() { crate::nle::held_track(d, i).map(|s| s.size as u64).sum::<u64>() } else { crate::nle::busy_again(|| d.track_bytes(i))? };
        }
    }
    Ok(bitrate_of(stated, None, bytes, track.duration_ns))
}

/// The decoder token a person reads for a container audio track: the registry's own decoder name (`audio_decoder_for`, the decoder
/// `AudioSwap::open` wraps: "pcm", "aac-lc", "opus", ...), else AudioSwap's "stand-in" when no decoder fits. Builds and drops the
/// decoder; logs nothing.
pub fn track_audio_decoder(track: &Track, demux: &Demuxer) -> &'static str {
    audio_decoder_for(track, Timing::of(demux, track)).map_or("stand-in", |d| d.name())
}

