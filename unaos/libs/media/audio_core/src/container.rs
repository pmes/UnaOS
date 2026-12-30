// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MP4/M4A (ISO/IEC 14496-12, -14) through `demux_core`, the one ISOBMFF parser both rings link — MP4ONE
//! (rmbp-ledger B464, R79: a core depending on a core is the seam). `demux_core` builds the sample tables
//! (`stsc`/`stco`/`co64`/`stsz`/`stz2`, fragmented `moof/traf/trun`), reads the `esds`, the edit list and Apple's
//! `iTunSMPB`; this file picks the first AAC or MP3 audio track — a video track beside it is ignored — and hands
//! its access units to [`crate::aac::AacSource`] or [`crate::mp3::Mp3Stream`]. The gapless trim is computed here
//! in the codec's sample units from the file's raw numbers (`Track::edit`, `Track::smpb`), as the retired
//! `audio_core::mp4` reader did, so the decode is byte-identical to it (`tests/mp4one_kat.rs`).
//!
//! A file cut short plays to its cut (`Demuxer::open_partial`). The file is read whole (the `moov` may follow
//! the `mdat`).
//!
//! VPLAYAUDIO (rmbp-ledger B475): [`open_demuxed`] is the ONE door for a sound inside a demuxed file — the kernel's
//! video player hands it the picture job's `Demuxer::share` (one parse, no byte copy) — for MP4 (AAC, MP3) and
//! Matroska/WebM (Opus, Vorbis) alike. The Matroska sound is indexed from its own packets (Opus TOC sample counts,
//! Vorbis block sizes — no decode), so a seek is exact (`table=matroska`), and `DiscardPadding` trims the tail.
//! [`plays`] is the predicate a player's facts ask (`audio_ok`). NLE6MIXAUDIO (rmbp-ledger B953): THE PCM DOOR — an
//! uncompressed track (MP4 `sowt`/`twos`/`ipcm`/`fpcm`, Matroska `A_PCM/*`) that no codec arm claims plays through
//! [`PcmSource`] (file tail), its bytes read by [`pcm_sample`], the ONE byte layout (gneiss_pal's `PcmDecoder` calls it).
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

use demux_core::{Codec as DCodec, Demuxer, Format as DFormat, Sample, TrackKind};

use crate::io::Read;
use crate::{Codec, Format, Info, Pcm, SeekPoint};

use crate::io::ByteStream;
use crate::{Error, Result, Source};

fn err(e: demux_core::Error) -> Error {
    match e {
        demux_core::Error::Invalid(m) => Error::Invalid(m),
        demux_core::Error::Unsupported(m) => Error::Unsupported(m),
        demux_core::Error::Truncated => Error::Invalid("mp4: truncated container"),
        demux_core::Error::UnknownFormat => Error::Invalid("mp4: not an ISOBMFF file"),
        demux_core::Error::Read(_) => Error::Io, // DEMUX-READ-SPANS (SR1423): the byte source failed
        demux_core::Error::TooBig { .. } => Error::Unsupported("container: an element above the open's cap"),
    }
}

pub fn open(mut s: ByteStream) -> Result<Box<dyn Source>> {
    open_demuxed(Demuxer::open_partial(s.rest()?).map_err(err)?)
}

/// VPLAYAUDIO (rmbp B475): the sound [`open_demuxed`] plays for this container and codec.
pub fn plays(format: DFormat, codec: &DCodec) -> bool {
    match format {
        DFormat::Mp4 | DFormat::Wav => matches!(codec, DCodec::Aac | DCodec::Mp3 | DCodec::Pcm { .. }),
        DFormat::Matroska | DFormat::WebM => matches!(codec, DCodec::Opus | DCodec::Vorbis | DCodec::Pcm { .. }),
    }
}

/// The sound of an opened container as a [`Source`]: the first AAC or MP3 track of an MP4, the first Opus or Vorbis
/// track of a Matroska/WebM file. A player that already demuxed the file hands its `Demuxer` (or a
/// [`Demuxer::share`] of it) over; the file's bytes are shared, never copied.
pub fn open_demuxed(d: Demuxer) -> Result<Box<dyn Source>> {
    if let Some(i) = pcm_track(&d) {
        if !d.indexed() && d.tracks()[i].frame_prefix.is_empty() {
            return Ok(Box::new(PcmRuns::new(d, i)?)); // DEMUXSIZE (SR10602): by the stretch, never an entry a sample (file tail)
        }
        return Ok(Box::new(PcmSource::new(d, i)?)); // NLE6MIXAUDIO (B953): the PCM door (file tail)
    }
    match d.format() {
        DFormat::Mp4 | DFormat::Wav => open_mp4(d),
        DFormat::Matroska | DFormat::WebM => open_mkv(d),
    }
}

fn open_mp4(d: Demuxer) -> Result<Box<dyn Source>> {
    let audio = |c: &DCodec| matches!(c, DCodec::Aac | DCodec::Mp3);
    let idx = d
        .tracks()
        .iter()
        .position(|t| t.kind == TrackKind::Audio && audio(&t.codec))
        .ok_or_else(|| match d.audio_track() {
            Some(_) => Error::Unsupported("mp4: audio codec (owed: only AAC and MP3 in MP4)"),
            None => Error::Unsupported("mp4: no audio track"),
        })?;
    let t = d.tracks()[idx].clone();
    let units = Units::of(&d, idx, t.codec == DCodec::Mp3)?; // TABLE-CALLERS (SR1487)
    if units.len() == 0 {
        return Err(Error::Invalid("mp4: no samples"));
    }
    let data = Bytes::of(d); // DEMUX-READ-SPANS (SR1426): the shared bytes of a memory open, else the demuxer's source
    if t.codec == DCodec::Mp3 {
        // the access units, end to end, read in place (the MP3 frame walk sees one elementary stream)
        let bs = ByteStream::new(Box::new(UnitReader::new(data, units.listed())));
        return Ok(Box::new(crate::mp3::Mp3Stream::new(bs)?));
    }
    let asc = if t.config.is_empty() {
        // MPEG-2 AAC without a DecoderSpecificInfo: synthesise LC at the sample entry's rate
        let sfi = crate::aac::RATES.iter().position(|&r| r == t.sample_rate).unwrap_or(4) as u16;
        let v: u16 = (2 << 11) | (sfi << 7) | ((t.channels & 15) << 3);
        v.to_be_bytes().to_vec()
    } else {
        t.config.clone()
    };
    let a = crate::aac::Asc::parse(&asc)?;
    let rate = crate::aac::RATES[a.sf_index] as u64;
    let ts = t.timebase.den.max(1);
    let (mut skip, mut total) = (0u64, None);
    if let Some(e) = t.edit.filter(|e| e.media_time >= 0) {
        let (dur, mt) = (e.segment, e.media_time as u64);
        if mt > 0 || dur > 0 {
            skip = (mt * rate + ts / 2) / ts;
            let mts = e.movie_timescale as u64;
            if dur > 0 && mts != 0 { total = Some((dur * rate + mts / 2) / mts); }
        }
    }
    if skip == 0 {
        if let Some((pri, tot)) = t.smpb {
            skip = pri;
            if tot > 0 { total = Some(tot); }
        }
    }
    Ok(crate::aac::AacSource::with_bytes(data, units, &asc, skip, total)?.boxed())
}

// ---------------------------------------------------------------- VPLAYAUDIO (rmbp B475): MP3 units in place

/// An MP4's MP3 access units as one byte stream, read from the shared file bytes (no concatenated copy). A seek is
/// in the stream's own offsets (the units end to end), as the MP3 frame walk asks.
struct UnitReader {
    data: Bytes,
    units: Vec<(usize, usize)>,
    /// `ends[i]`: the stream offset after unit `i`.
    ends: Vec<u64>,
    pos: u64,
}

impl UnitReader {
    fn new(data: Bytes, units: Vec<(usize, usize)>) -> UnitReader {
        let len = data.len() as usize;
        let units: Vec<(usize, usize)> = units.into_iter().map(|(o, n)| (o, n.min(len.saturating_sub(o)))).collect();
        let mut e = 0u64;
        let ends = units.iter().map(|&(_, n)| { e += n as u64; e }).collect();
        UnitReader { data, units, ends, pos: 0 }
    }
}

impl Read for UnitReader {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let i = self.ends.partition_point(|&e| e <= self.pos);
        let Some(&(o, n)) = self.units.get(i) else { return Ok(0) };
        let begin = self.ends[i] - n as u64;
        let at = (self.pos - begin) as usize;
        let k = (n - at).min(buf.len());
        self.data.read((o + at) as u64, &mut buf[..k])?; // DEMUX-READ-SPANS (SR1426): a fault keeps the position
        self.pos += k as u64;
        Ok(k)
    }
    fn seek(&mut self, off: u64) -> Result<bool> {
        self.pos = off.min(self.ends.last().copied().unwrap_or(0));
        Ok(true)
    }
    fn len(&self) -> Option<u64> { Some(self.ends.last().copied().unwrap_or(0)) }
}

// ---------------------------------------------------------------- VPLAYAUDIO (rmbp B475): the Matroska sound

/// One Matroska audio track read in place: its samples, each packet's decoded-sample start (from the packets
/// themselves), the cursor, and each packet's `DiscardPadding` in samples.
struct MkvTrack {
    d: Demuxer,
    /// DEMUX-READ-SPANS (SR1426): the packet read over a face's source, and whether the last read failed.
    buf: Vec<u8>,
    failed: bool,
    samples: Vec<Sample>,
    /// `starts[i]`: decoded samples before packet `i` (codec units, pre-skip included); `starts[len]` = the total.
    starts: Vec<u64>,
    next: usize,
    rate: u64,
    last_discard: u64,
}

impl MkvTrack {
    fn new(d: Demuxer, idx: usize, rate: u32, len_of: impl Fn(&[u8], Option<&[u8]>) -> u64) -> Result<MkvTrack> {
        let samples: Vec<Sample> = units_of(&d, idx)?; // TABLE-CALLERS (SR1487)
        let mut starts = Vec::with_capacity(samples.len() + 1);
        let mut acc = 0u64;
        if d.in_memory() {
            let mut prev: Option<&[u8]> = None;
            for s in &samples {
                starts.push(acc);
                let p = d.sample_data(s);
                acc += len_of(p, prev);
                prev = Some(p);
            }
        } else {
            // DEMUX-READ-SPANS (SR1426): over a face's source every packet read once, the previous one kept
            let (mut cur, mut prev): (Vec<u8>, Option<Vec<u8>>) = (Vec::new(), None);
            for s in &samples {
                starts.push(acc);
                d.read_sample(s, &mut cur).map_err(err)?;
                acc += len_of(&cur, prev.as_deref());
                prev = Some(core::mem::take(&mut cur));
            }
        }
        // the end padding (the last packet's DiscardPadding) is not part of the stream's length
        let pad = samples.last().map(|s| ns_to(s.discard_ns, rate as u64)).unwrap_or(0);
        starts.push(acc.saturating_sub(pad));
        Ok(MkvTrack { d, buf: Vec::new(), failed: false, samples, starts, next: 0, rate: rate as u64, last_discard: 0 })
    }
    /// The next packet; over a face's source a read fault answers `None` with `failed` set and the cursor kept.
    fn packet(&mut self) -> Option<&[u8]> {
        let s = *self.samples.get(self.next)?;
        self.failed = false;
        if !self.d.in_memory() && self.d.read_sample(&s, &mut self.buf).is_err() {
            self.failed = true;
            return None;
        }
        self.next += 1;
        self.last_discard = ns_to(s.discard_ns, self.rate);
        Some(if self.d.in_memory() { self.d.sample_data(&s) } else { &self.buf })
    }
    /// The last packet `k ≥ min` whose start is ≤ `at`; the cursor moves there.
    fn seek_to(&mut self, at: u64, min: usize) -> Option<(u64, u64)> {
        let n = self.samples.len();
        if n <= min { return None; }
        let k = self.starts[..n].partition_point(|&s| s <= at).saturating_sub(1).max(min);
        self.next = k;
        self.last_discard = 0;
        Some((self.starts[k], self.samples[k].offset))
    }
    fn total(&self) -> u64 { *self.starts.last().unwrap_or(&0) }
}

fn ns_to(ns: u64, rate: u64) -> u64 { ((ns as u128 * rate as u128 + 500_000_000) / 1_000_000_000) as u64 }

impl crate::opus::Packets for MkvTrack {
    fn next_packet(&mut self) -> Option<Vec<u8>> { self.packet().map(|p| p.to_vec()) }
    fn fault(&self) -> bool { self.failed } // DEMUX-READ-SPANS (SR1426)
    fn discard(&self) -> u64 { self.last_discard }
    fn seek_packet(&mut self, at: u64) -> Option<(u64, u64)> { self.seek_to(at, 0) }
    fn total(&self) -> Option<u64> { Some(MkvTrack::total(self)) }
    fn table(&self) -> &'static str { "matroska" }
}

fn open_mkv(d: Demuxer) -> Result<Box<dyn Source>> {
    let idx = d
        .tracks()
        .iter()
        .position(|t| t.kind == TrackKind::Audio && matches!(t.codec, DCodec::Opus | DCodec::Vorbis))
        .ok_or_else(|| match d.audio_track() {
            Some(_) => Error::Unsupported("matroska: audio codec (owed: only Opus and Vorbis in Matroska/WebM)"),
            None => Error::Unsupported("matroska: no audio track"),
        })?;
    let t = d.tracks()[idx].clone();
    if t.sample_count == 0 { return Err(Error::Invalid("matroska: no audio packets")); }
    if t.codec == DCodec::Opus {
        let len = |p: &[u8], _: Option<&[u8]>| match crate::opus::decoder::parse_packet(p) {
            Ok((toc, _, sizes)) => sizes.len() as u64 * crate::opus::decoder::packet_samples_per_frame(toc, 48_000) as u64,
            Err(_) => 960, // a corrupt packet is concealed as one 20 ms frame (OpusPackets' rule)
        };
        let tr = MkvTrack::new(d, idx, 48_000, len)?;
        return Ok(Box::new(crate::opus::OpusPackets::new(&t.config, t.codec_delay_ns, Box::new(tr))?));
    }
    let h = xiph_split(&t.config).filter(|h| h.len() == 3).ok_or(Error::Invalid("matroska: Vorbis CodecPrivate (Xiph lacing)"))?;
    let setup = crate::vorbis::Setup::parse(h[0], h[2])?;
    let len = {
        let s = &setup;
        move |p: &[u8], prev: Option<&[u8]>| match (prev.and_then(|q| s.packet_blocksize(q)), s.packet_blocksize(p)) {
            (Some(a), Some(b)) => (a / 4 + b / 4) as u64,
            _ => 0, // the first packet primes the overlap (Vorbis I §4.3.8); a non-audio packet decodes to nothing
        }
    };
    let tr = MkvTrack::new(d, idx, setup.rate, len)?;
    Ok(Box::new(MkvVorbis { tr, dec: crate::vorbis::VorbisDecoder::new(setup), out: Vec::new() }))
}

/// The Matroska codec mapping's Xiph lacing (CodecPrivate of `A_VORBIS`): count-1, then the sizes of all but the
/// last in 255-runs, then the packets.
pub fn xiph_split(c: &[u8]) -> Option<Vec<&[u8]>> {
    let n = *c.first()? as usize + 1;
    let mut i = 1;
    let mut sizes = Vec::new();
    for _ in 0..n - 1 {
        let mut s = 0usize;
        loop {
            let b = *c.get(i)?;
            i += 1;
            s += b as usize;
            if b != 255 { break; }
        }
        sizes.push(s);
    }
    let mut out = Vec::new();
    for s in sizes {
        out.push(c.get(i..i + s)?);
        i += s;
    }
    out.push(c.get(i..)?);
    Some(out)
}

/// Vorbis inside Matroska/WebM: the track's packets into the one [`crate::vorbis::VorbisDecoder`].
struct MkvVorbis {
    tr: MkvTrack,
    dec: crate::vorbis::VorbisDecoder,
    out: Vec<Vec<f32>>,
}

impl Source for MkvVorbis {
    fn info(&self) -> Info {
        let s = &self.dec.setup;
        Info { rate: s.rate, channels: s.channels as u16, bits: 0, frames: Some(self.tr.total()), format: Format::Unknown, codec: Codec::Vorbis, float: true }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        loop {
            let Some(p) = self.tr.packet() else { return if self.tr.failed { Err(Error::Io) } else { Ok(false) } }; // DEMUX-READ-SPANS (SR1426)
            let n = self.dec.decode(p, &mut self.out).unwrap_or(0); // a corrupt packet decodes to nothing (OggVorbis's rule)
            let n = n.saturating_sub(self.tr.last_discard as usize); // DiscardPadding: the tail is padding
            if n == 0 { continue; }
            let planes: Vec<Vec<f32>> = self.out.iter().map(|c| c[..n.min(c.len())].to_vec()).collect();
            let planes = crate::vorbis::wave_order(planes);
            pcm.set_float(planes.len(), n);
            for (c, p) in planes.into_iter().enumerate() {
                pcm.flt[c] = p;
                pcm.flt[c].resize(n, 0.0);
            }
            return Ok(true);
        }
    }
    /// The packet index: packet `k`'s output starts at `starts[k]` (the block-size walk); a fresh decoder decodes
    /// packet `k − 1` as the overlap pre-roll (its output is none) — bit-exact with the full decode.
    fn seek(&mut self, t: u64) -> Result<Option<SeekPoint>> {
        let n = self.tr.samples.len();
        if n < 2 { return Ok(None); }
        let k = self.tr.starts[1..n].partition_point(|&s| s <= t).max(1); // index into starts[1..]: packet k ≥ 1
        let (sample, byte) = (self.tr.starts[k], self.tr.samples[k - 1].offset);
        self.tr.next = k - 1;
        self.tr.last_discard = 0;
        self.dec.reset();
        Ok(Some(SeekPoint { byte, sample, exact: true, table: "matroska", landed: sample }))
    }
}

// ---------------------------------------------------------------- NLE6MIXAUDIO (rmbp-ledger B953): THE PCM DOOR

/// One uncompressed sample (`c` holds at least `bits / 8` bytes) as `f32` full scale +-1: integer 8 (signed when
/// big-endian, QuickTime `twos`; unsigned otherwise, the Matroska/WAV convention), 16, 24, 32; float 32, 64. The ONE
/// byte layout: [`PcmSource`] here and gneiss_pal's `PcmDecoder` (moved from it, the arithmetic unchanged).
pub fn pcm_sample(c: &[u8], bits: u16, float: bool, big_endian: bool) -> f32 {
    let bps = (bits / 8) as usize;
    let mut b = [0u8; 8];
    // Normalise to little-endian in b[..bps].
    for i in 0..bps {
        b[i] = if big_endian { c[bps - 1 - i] } else { c[i] };
    }
    match (float, bits) {
        (true, 32) => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        (true, _) => f64::from_le_bytes(b) as f32,
        (false, 8) => {
            if big_endian { (b[0] as i8) as f32 / 128.0 } else { (b[0] as f32 - 128.0) / 128.0 }
        }
        (false, 16) => i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0,
        (false, 24) => (((b[0] as i32) | (b[1] as i32) << 8 | (b[2] as i32) << 16) << 8 >> 8) as f32 / 8_388_608.0,
        (false, _) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
    }
}

/// The PCM layouts [`pcm_sample`] reads.
fn pcm_ok(bits: u16, float: bool) -> bool {
    if float { matches!(bits, 32 | 64) } else { matches!(bits, 8 | 16 | 24 | 32) }
}

/// The first PCM audio track, when no codec arm of this container claims a track (an AAC or MP3 track in an MP4, an
/// Opus or Vorbis one in Matroska/WebM keeps the door it had).
fn pcm_track(d: &Demuxer) -> Option<usize> {
    let coded = |c: &DCodec| match d.format() {
        DFormat::Mp4 | DFormat::Wav => matches!(c, DCodec::Aac | DCodec::Mp3),
        DFormat::Matroska | DFormat::WebM => matches!(c, DCodec::Opus | DCodec::Vorbis),
    };
    let ts = d.tracks();
    if ts.iter().any(|t| t.kind == TrackKind::Audio && coded(&t.codec)) {
        return None;
    }
    ts.iter().position(|t| t.kind == TrackKind::Audio && matches!(t.codec, DCodec::Pcm { .. }))
}

/// An uncompressed track as a [`Source`]: one block per container sample (the bytes read in place through the shared
/// `Demuxer`), float planes; the seek is exact (`table=pcm`: every sample's first frame is counted).
pub struct PcmSource {
    d: Demuxer,
    units: Vec<Sample>,
    /// `starts[k]`: the frame unit `k` begins at; `starts[units.len()]` the total.
    starts: Vec<u64>,
    next: usize,
    bits: u16,
    float: bool,
    big_endian: bool,
    rate: u32,
    ch: u16,
}

impl PcmSource {
    pub fn new(d: Demuxer, idx: usize) -> Result<PcmSource> {
        let t = d.tracks()[idx].clone();
        let DCodec::Pcm { bits, float, big_endian } = t.codec else { return Err(Error::Invalid("pcm: not a PCM track")) };
        if !pcm_ok(bits, float) || t.channels == 0 || t.sample_rate == 0 {
            return Err(Error::Unsupported("pcm: sample layout (8/16/24/32-bit integer or 32/64-bit float)"));
        }
        let units: Vec<Sample> = units_of(&d, idx)?; // TABLE-CALLERS (SR1487)
        if units.is_empty() {
            return Err(Error::Invalid("pcm: no samples"));
        }
        let frame = (bits / 8) as u64 * t.channels as u64;
        let mut starts = Vec::with_capacity(units.len() + 1);
        let mut at = 0u64;
        for u in &units {
            starts.push(at);
            at += u.size as u64 / frame;
        }
        starts.push(at);
        Ok(PcmSource { d, units, starts, next: 0, bits, float, big_endian, rate: t.sample_rate, ch: t.channels })
    }
}

impl Source for PcmSource {
    fn info(&self) -> Info {
        let total = self.starts.last().copied().unwrap_or(0);
        Info { rate: self.rate, channels: self.ch, bits: self.bits, frames: Some(total), format: Format::Unknown, codec: Codec::Pcm, float: self.float }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        let Some(u) = self.units.get(self.next) else { return Ok(false) };
        let data = self.d.try_packet_at(u).map_err(err)?.data; // DEMUX-READ-SPANS (SR1426): a fault keeps the cursor
        self.next += 1;
        let (bps, ch) = ((self.bits / 8) as usize, self.ch as usize);
        let n = data.len() / (bps * ch);
        pcm.set_float(ch, n);
        for i in 0..n {
            for c in 0..ch {
                let o = (i * ch + c) * bps;
                pcm.flt[c][i] = pcm_sample(&data[o..o + bps], self.bits, self.float, self.big_endian);
            }
        }
        Ok(true)
    }
    fn seek(&mut self, target: u64) -> Result<Option<SeekPoint>> {
        let k = self.starts[..self.units.len()].partition_point(|&s| s <= target).saturating_sub(1);
        self.next = k;
        Ok(Some(SeekPoint { byte: self.units[k].offset, sample: self.starts[k], exact: true, table: "pcm", landed: 0 }))
    }
}

// ---- DEMUX-READ-SPANS (LEDGER SR1426): the door's bytes without the whole file (named tail block) ----

/// The bytes the MP4 doors read their access units from: a memory open's shared file (no copy, as before), or the
/// demuxer itself over a face's source (each unit read when it is decoded).
pub(crate) enum Bytes {
    Mem(Arc<Vec<u8>>),
    At(Demuxer),
}

impl Bytes {
    pub(crate) fn of(d: Demuxer) -> Bytes {
        if d.in_memory() { Bytes::Mem(d.bytes()) } else { Bytes::At(d) }
    }
    pub(crate) fn len(&self) -> u64 {
        match self {
            Bytes::Mem(v) => v.len() as u64,
            Bytes::At(d) => d.file_len(),
        }
    }
    /// `buf.len()` bytes at `off` (the caller clamped them to the length); a fault is `Error::Io`.
    pub(crate) fn read(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        match self {
            Bytes::Mem(v) => {
                let o = off as usize;
                buf.copy_from_slice(&v[o..o + buf.len()]);
                Ok(())
            }
            Bytes::At(d) => d.read_range(off, buf).map_err(err),
        }
    }
}

// ---- TABLE-CALLERS (LEDGER SR1487): the door's units on either kind of table (named tail block) ----

/// Track `idx`'s samples in decode order for the door: on a paged open (demux_core's `OpenOptions::paged_table`, whose
/// `track_samples` is EMPTY) read whole through `try_track_samples` (a read fault is [`Error::Io`], the face keeping its
/// words, as SR1426 left it; a table that lies is its named refusal); on any other open the table in hand exactly as
/// before (an index open: its loaded window). 16 B a unit are then held by the MP4 door, as over a whole table.
///
/// TABLE-DEFAULT (LEDGER SR1509): every whole table (paged, a source's, a memory open's) through the fallible twin; an
/// index open's loaded window as before.
fn units_of(d: &Demuxer, idx: usize) -> Result<Vec<Sample>> {
    if d.indexed() { return Ok(d.track_samples(idx).copied().collect()); } // an index open: its loaded window
    // DEMUXSIZE (SR10602): a run states any count; a list is made of as many as one table may hold (113 hours of AAC), asked fallibly
    if d.tracks()[idx].sample_count > demux_core::TABLE_MAX as u64 {
        return Err(Error::Unsupported("container: more samples than one table may hold"));
    }
    let mut v = Vec::new();
    for s in d.try_track_samples(idx) {
        v.try_reserve(1).map_err(|_| Error::Unsupported(NO_LIST))?;
        v.push(s.map_err(err)?);
    }
    Ok(v)
}

// ---- DEMUXSIZE (LEDGER SR10602): PCM read by the stretch (named tail block) ----

const NO_LIST: &str = "container: no memory for the track's samples";

/// The most bytes one block reads (a frame of more channels than that holds is read alone).
const BLOCK_BYTES: u64 = 16 << 10;

/// Where an uncompressed track's frames lie.
enum Frames {
    /// Every container sample is this many frames, and the table answers for any of them ([`Demuxer::run_at`]): nothing is held.
    Even(u64),
    /// The stretches of frames that lie end to end: (file offset, first frame).
    Listed(Vec<(u64, u64)>),
}

/// An uncompressed track of a whole open as a [`Source`]. A container sample is often one frame, so an hour has 172.8 million: they
/// are never listed one by one. A block is up to [`BLOCK_BYTES`] of sound whatever the samples are; the seek is exact.
struct PcmRuns {
    d: Demuxer,
    ti: usize,
    frames: Frames,
    /// Bytes a frame, and the frames of the track.
    frame: u64,
    total: u64,
    /// The next frame.
    at: u64,
    buf: Vec<u8>,
    bits: u16,
    float: bool,
    big_endian: bool,
    rate: u32,
    ch: u16,
}

impl PcmRuns {
    fn new(mut d: Demuxer, ti: usize) -> Result<PcmRuns> {
        let t = &d.tracks()[ti];
        let (rate, ch, n) = (t.sample_rate, t.channels, t.sample_count);
        let DCodec::Pcm { bits, float, big_endian } = t.codec else { return Err(Error::Invalid("pcm: not a PCM track")) };
        if !pcm_ok(bits, float) || ch == 0 || rate == 0 {
            return Err(Error::Unsupported("pcm: sample layout (8/16/24/32-bit integer or 32/64-bit float)"));
        }
        if n == 0 {
            return Err(Error::Invalid("pcm: no samples"));
        }
        let frame = (bits / 8) as u64 * ch as u64;
        let (frames, total) = match d.one_size(ti) {
            Some(size) => (Frames::Even(size as u64 / frame), n.saturating_mul(size as u64 / frame)),
            None => {
                let mut l = Listed { v: Vec::new(), end: 0, total: 0, frame };
                if d.paged() {
                    let mut k = 0;
                    while let Some((s, m)) = d.run_at(ti, k, u64::MAX).map_err(err)? {
                        l.push(&s, m)?;
                        k += m;
                    }
                } else {
                    for s in d.try_track_samples(ti) {
                        l.push(&s.map_err(err)?, 1)?;
                    }
                }
                (Frames::Listed(l.v), l.total)
            }
        };
        Ok(PcmRuns { d, ti, frames, frame, total, at: 0, buf: Vec::new(), bits, float, big_endian, rate, ch })
    }
    /// Where frame `at` (inside the track) lies, and how many frames from it on lie end to end.
    fn find(&mut self, at: u64) -> Result<(u64, u64)> {
        match &self.frames {
            Frames::Even(per) => {
                let (per, in_it) = (*per, at % per);
                let (s, n) = self.d.run_at(self.ti, at / per, BLOCK_BYTES).map_err(err)?.ok_or(Error::Invalid("pcm: no samples"))?;
                let n = if s.size as u64 == per * self.frame { n } else { 1 }; // a sample's last bytes may be no whole frame
                Ok((s.offset + in_it * self.frame, n * per - in_it))
            }
            Frames::Listed(v) => {
                let i = v.partition_point(|x| x.1 <= at).saturating_sub(1);
                let (off, first) = v[i];
                Ok((off + (at - first) * self.frame, v.get(i + 1).map_or(self.total, |x| x.1) - at))
            }
        }
    }
}

/// [`Frames::Listed`] being made.
struct Listed {
    v: Vec<(u64, u64)>,
    end: u64,
    total: u64,
    frame: u64,
}

impl Listed {
    /// `n` samples from `s` on, end to end.
    fn push(&mut self, s: &Sample, n: u64) -> Result<()> {
        let per = s.size as u64 / self.frame;
        let whole = per * self.frame == s.size as u64;
        for i in 0..if whole { 1 } else { n } {
            let (off, frames) = (s.offset + i * s.size as u64, if whole { n * per } else { per });
            if frames > 0 {
                if self.v.is_empty() || off != self.end {
                    self.v.try_reserve(1).map_err(|_| Error::Unsupported(NO_LIST))?;
                    self.v.push((off, self.total));
                }
                self.end = off + frames * self.frame;
                self.total += frames;
            }
        }
        Ok(())
    }
}

impl Source for PcmRuns {
    fn info(&self) -> Info {
        Info { rate: self.rate, channels: self.ch, bits: self.bits, frames: Some(self.total), format: Format::Unknown, codec: Codec::Pcm, float: self.float }
    }
    /// The frames up to the next multiple of a block, so that the blocks are the same however the file lays its samples out.
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        if self.at >= self.total {
            return Ok(false);
        }
        let most = (BLOCK_BYTES / self.frame).max(1);
        let n = (most - self.at % most).min(self.total - self.at);
        let mut buf = core::mem::take(&mut self.buf);
        buf.clear();
        buf.resize((n * self.frame) as usize, 0);
        let mut done = 0;
        while done < n {
            let (off, run) = self.find(self.at + done)?; // a fault keeps the cursor
            let k = run.min(n - done);
            self.d.read_range(off, &mut buf[(done * self.frame) as usize..((done + k) * self.frame) as usize]).map_err(err)?;
            done += k;
        }
        self.at += n;
        let (bps, ch, n) = ((self.bits / 8) as usize, self.ch as usize, n as usize);
        pcm.set_float(ch, n);
        for (i, f) in buf.chunks_exact(bps * ch).enumerate() {
            for (c, s) in f.chunks_exact(bps).enumerate() {
                pcm.flt[c][i] = pcm_sample(s, self.bits, self.float, self.big_endian);
            }
        }
        self.buf = buf;
        Ok(true)
    }
    fn seek(&mut self, target: u64) -> Result<Option<SeekPoint>> {
        let to = target.min(self.total.saturating_sub(1));
        let byte = if self.total == 0 { 0 } else { self.find(to)?.0 };
        self.at = to;
        Ok(Some(SeekPoint { byte, sample: to, exact: true, table: "pcm", landed: 0 }))
    }
}

// ---- DEMUXSIZE (LEDGER SR10602): a long film's access units, asked of its table (named tail block) ----

/// An MP4 track's access units, (offset, size) each.
pub(crate) enum Units {
    List(Vec<(usize, usize)>),
    /// A paged table's: a reader of its own that answers for any unit, and how many there are. Nothing is listed.
    Table(Box<Demuxer>, usize, u64),
}

impl Units {
    /// `list`: the reader needs them all in hand.
    fn of(d: &Demuxer, idx: usize, list: bool) -> Result<Units> {
        if d.paged() && !list {
            return Ok(Units::Table(Box::new(d.share()), idx, d.tracks()[idx].sample_count));
        }
        Ok(Units::List(units_of(d, idx)?.iter().map(|s| (s.offset as usize, s.size as usize)).collect()))
    }
    pub(crate) fn len(&self) -> usize {
        match self {
            Units::List(v) => v.len(),
            Units::Table(_, _, n) => *n as usize,
        }
    }
    /// Unit `i`; `None` past the last. A read fault is `Error::Io`, and the unit may be asked again.
    pub(crate) fn get(&mut self, i: usize) -> Result<Option<(usize, usize)>> {
        match self {
            Units::List(v) => Ok(v.get(i).copied()),
            Units::Table(d, ti, _) => Ok(d.run_at(*ti, i as u64, 1).map_err(err)?.map(|(s, _)| (s.offset as usize, s.size as usize))),
        }
    }
    fn listed(self) -> Vec<(usize, usize)> {
        match self {
            Units::List(v) => v,
            Units::Table(..) => Vec::new(),
        }
    }
}
