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

use demux_core::{Codec as DCodec, Demuxer, First, Format as DFormat, Near, Next, Sample, TrackKind};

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
        e if demux_core::past_limit(&e) => MORE,
        demux_core::Error::Read(_) => Error::Io, // DEMUX-READ-SPANS (SR1423): the byte source failed
        demux_core::Error::TooBig { .. } => Error::Unsupported(if e.why() == demux_core::Why::Memory { NO_LIST } else { TOO_BIG }),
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
        if d.indexed() && d.format() != DFormat::Mp4 {
            return Ok(Box::new(MkvPcm::new(d, i)?)); // DEMUXSIZE (SR10603): by Cluster (file tail)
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
struct MkvList {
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

impl MkvList {
    fn new(d: Demuxer, idx: usize, rate: u32, len_of: &LenOf) -> Result<MkvList> {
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
        Ok(MkvList { d, buf: Vec::new(), failed: false, samples, starts, next: 0, rate: rate as u64, last_discard: 0 })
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
    /// The cursor one packet before the last one `k ≥ 1` whose start is ≤ `t` (its overlap): where `k` starts, the cursor's byte.
    fn seek_overlap(&mut self, t: u64) -> Option<(u64, u64)> {
        let n = self.samples.len();
        if n < 2 { return None; }
        let k = self.starts[1..n].partition_point(|&s| s <= t).max(1); // index into starts[1..]: packet k ≥ 1
        self.next = k - 1;
        self.last_discard = 0;
        Some((self.starts[k], self.samples[k - 1].offset))
    }
}

/// How many samples a packet decodes to, after the one before it.
type LenOf = Box<dyn Fn(&[u8], Option<&[u8]>) -> u64 + Send>;

/// The packets of a Matroska sound: listed, or (DEMUXSIZE SR10603: an index open) read by Cluster.
enum MkvTrack {
    List(MkvList),
    Clusters(Box<ByCluster>),
}

impl MkvTrack {
    /// `step`: every packet starts on a multiple of it.
    fn new(d: Demuxer, idx: usize, rate: u32, step: u64, len_of: LenOf) -> Result<MkvTrack> {
        if d.indexed() {
            return Ok(MkvTrack::Clusters(Box::new(ByCluster::new(d, idx, rate, step, len_of)?)));
        }
        MkvList::new(d, idx, rate, &len_of).map(MkvTrack::List)
    }
    fn packet(&mut self) -> Option<&[u8]> {
        match self {
            MkvTrack::List(l) => l.packet(),
            MkvTrack::Clusters(c) => c.packet(),
        }
    }
    /// DEMUXSIZE (SR10603): the frames of silence before the next packet; asked before each one.
    fn silence(&mut self) -> usize {
        match self {
            MkvTrack::List(_) => 0,
            MkvTrack::Clusters(c) => c.silence(),
        }
    }
    /// Why the last packet, or the silence before it, was not to be had; `None`: it was, or the track ended.
    fn failed(&self) -> Option<Error> {
        match self {
            MkvTrack::List(l) => l.failed.then_some(Error::Io),
            MkvTrack::Clusters(c) => c.failed.clone(),
        }
    }
    fn last_discard(&self) -> u64 {
        match self {
            MkvTrack::List(l) => l.last_discard,
            MkvTrack::Clusters(c) => c.last_discard,
        }
    }
    fn total(&self) -> u64 {
        match self {
            MkvTrack::List(l) => l.total(),
            MkvTrack::Clusters(c) => c.total,
        }
    }
    /// Whether the last seek's place is the packet's own, to the sample.
    fn exact(&self) -> bool {
        match self {
            MkvTrack::List(_) => true,
            MkvTrack::Clusters(c) => c.exact,
        }
    }
    fn seek_to(&mut self, at: u64) -> Result<Option<(u64, u64)>> {
        match self {
            MkvTrack::List(l) => Ok(l.seek_to(at, 0)),
            MkvTrack::Clusters(c) => c.seek(at, false),
        }
    }
    fn seek_overlap(&mut self, t: u64) -> Result<Option<(u64, u64)>> {
        match self {
            MkvTrack::List(l) => Ok(l.seek_overlap(t)),
            MkvTrack::Clusters(c) => c.seek(t, true),
        }
    }
}

fn ns_to(ns: u64, rate: u64) -> u64 { ((ns as u128 * rate as u128 + 500_000_000) / 1_000_000_000) as u64 }

impl crate::opus::Packets for MkvTrack {
    fn next_packet(&mut self) -> Option<Vec<u8>> {
        if let MkvTrack::Clusters(c) = self {
            c.packet()?;
            return Some(core::mem::take(&mut c.buf)); // DEMUXSIZE (SR10603): the packet itself, no copy of it
        }
        self.packet().map(|p| p.to_vec())
    }
    fn silence(&mut self) -> usize { MkvTrack::silence(self) }
    fn fault(&self) -> Option<Error> { self.failed() } // DEMUX-READ-SPANS (SR1426)
    fn discard(&self) -> u64 { self.last_discard() }
    /// `None` with `fault` set: the search did not read (DEMUXSIZE SR10603).
    fn seek_packet(&mut self, at: u64) -> Option<(u64, u64)> {
        let r = self.seek_to(at);
        match self {
            MkvTrack::List(l) => l.failed = r.is_err(),
            MkvTrack::Clusters(c) => c.failed = r.as_ref().err().cloned(),
        }
        r.ok().flatten()
    }
    fn exact(&self) -> bool { MkvTrack::exact(self) }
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
    if t.sample_count == 0 && !d.indexed() { return Err(Error::Invalid("matroska: no audio packets")); }
    if t.codec == DCodec::Opus {
        let len: LenOf = Box::new(|p: &[u8], _: Option<&[u8]>| match crate::opus::decoder::parse_packet(p) {
            Ok((toc, _, sizes)) => sizes.len() as u64 * crate::opus::decoder::packet_samples_per_frame(toc, 48_000) as u64,
            Err(_) => 960, // a corrupt packet is concealed as one 20 ms frame (OpusPackets' rule)
        });
        let tr = MkvTrack::new(d, idx, 48_000, 120, len)?; // the shortest Opus frame, 2.5 ms
        return Ok(Box::new(crate::opus::OpusPackets::new(&t.config, t.codec_delay_ns, Box::new(tr))?));
    }
    let h = xiph_split(&t.config).filter(|h| h.len() == 3).ok_or(Error::Invalid("matroska: Vorbis CodecPrivate (Xiph lacing)"))?;
    let setup = crate::vorbis::Setup::parse(h[0], h[2])?;
    // a second setup for the block sizes alone: the lengths are asked while the decoder decodes
    let sizes = crate::vorbis::Setup::parse(h[0], h[2])?;
    let [short, long] = setup.blocksize.map(|b| b as u64);
    let step = if short == long { short / 2 } else { short / 4 }; // (a / 4 + b / 4) of any two blocks is a multiple of it
    let len: LenOf = Box::new(move |p: &[u8], prev: Option<&[u8]>| match (prev.and_then(|q| sizes.packet_blocksize(q)), sizes.packet_blocksize(p)) {
        (Some(a), Some(b)) => (a / 4 + b / 4) as u64,
        _ => 0, // the first packet primes the overlap (Vorbis I §4.3.8); a non-audio packet decodes to nothing
    });
    let tr = MkvTrack::new(d, idx, setup.rate, step, len)?;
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
            let quiet = self.tr.silence();
            if quiet > 0 {
                pcm.set_float(self.dec.setup.channels as usize, quiet);
                return Ok(true);
            }
            let failed = self.tr.failed();
            let Some(p) = self.tr.packet() else { return self.tr.failed().or(failed).map_or(Ok(false), Err) }; // DEMUX-READ-SPANS (SR1426)
            let n = self.dec.decode(p, &mut self.out).unwrap_or(0); // a corrupt packet decodes to nothing (OggVorbis's rule)
            let n = n.saturating_sub(self.tr.last_discard() as usize); // DiscardPadding: the tail is padding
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
        let Some((sample, byte)) = self.tr.seek_overlap(t)? else { return Ok(None) };
        self.dec.reset();
        Ok(Some(SeekPoint { byte, sample, exact: self.tr.exact(), table: "matroska", landed: sample }))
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
        return Err(Error::Unsupported(TOO_MANY));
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
const TOO_MANY: &str = "container: more samples than one table may hold";
const TOO_BIG: &str = "container: an element above the open's cap";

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
        if total == 0 {
            return Err(Error::Unsupported("pcm: samples smaller than a frame")); // some old QuickTime files state 1 for every size
        }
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
                    if self.v.len() >= demux_core::TABLE_MAX {
                        return Err(Error::Unsupported(TOO_MANY));
                    }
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

// ---- DEMUXSIZE (LEDGER SR10603): a Matroska sound read by Cluster (named tail block) ----

/// A Matroska track's packets over an index open: read as they are played, none listed. A packet's place in the sound is counted from
/// the first one while it plays; after a seek it is found from the packets' times: they are rounded to the file's tick (1 ms), so the
/// times of a few in a row are taken together and the place is put on the codec's own grid (`step`), where it is exact.
struct ByCluster {
    d: Demuxer,
    ti: usize,
    rate: u64,
    step: u64,
    len_of: LenOf,
    /// A packet's time (in samples) less its place in the sound: where it begins, and where it ends.
    skew: [i64; 2],
    /// Which of the two the times are of.
    ends: bool,
    total: u64,
    /// The first packet's byte, and the last one's once it is known.
    first: u64,
    last: Option<u64>,
    /// DiscardPadding is cut from the end (PCM plays whole).
    trims: bool,
    /// Packets already met, to be played next.
    queue: alloc::collections::VecDeque<Sample>,
    buf: Vec<u8>,
    failed: Option<Error>,
    last_discard: u64,
    /// The next packet, read ahead: its padding, its place in the sound's own count once it is played.
    ready: Option<(Vec<u8>, u64, u64)>,
    /// Where the next packet starts, or the silence before it.
    place: u64,
    /// The last packet, and by how much its time was past its place.
    before: Option<Before>,
    /// Frames of silence still to give, and the most this open may yet.
    quiet: u64,
    quiet_max: u64,
    /// The silence holes were given since the last seek: as much sound may be passed over when the times fall back again.
    given: u64,
    /// Sound is being passed over so, up to its own time.
    over: bool,
    /// Where the sound begins is not known: nothing is counted from its first packet.
    late: bool,
    /// A seek ended where there is no sound: the packets before `place` are passed over.
    amid: bool,
    /// The last seek's place is exact: counted from the first packet, or on a grid wider than the times' tick.
    exact: bool,
}

/// A packet met on a search: its place after the first one met, and its length.
struct Met {
    s: Sample,
    at: u64,
    len: u64,
    /// [`Before::late`] of it.
    late: Option<i64>,
}

/// The packet before the one in hand: what [`ByCluster::hole`] holds the next one's time against. `end`: the file's byte after it. `late`:
/// by how much the time of its Block's first packet was past that one's place; `None`: that packet was not met. (The times of the
/// others are a DefaultDuration apart, or none, and may be far off.)
struct Before {
    /// Its first bytes: a Vorbis packet's length hangs on them.
    data: Head,
    len: u64,
    end: u64,
    late: Option<i64>,
}

/// The first bytes of a packet, and how many.
type Head = ([u8; 8], usize);

fn head(p: &[u8]) -> Head {
    let (mut b, n) = ([0; 8], p.len().min(8));
    b[..n].copy_from_slice(&p[..n]);
    (b, n)
}

impl Before {
    fn data(&self) -> &[u8] {
        &self.data.0[..self.data.1]
    }
    /// `s` lies in the same Block.
    fn block_of(&self, s: &Sample) -> bool {
        self.end == s.offset
    }
}

/// A track with no packet for this long is silent meanwhile: what comes next is looked for as the film goes on, not at once.
const WAIT_NS: i64 = 5_000_000_000;
/// The bytes of the film a search for the sound goes back over: a sound that ended long before is not looked for through all of it.
const AFAR: u64 = 16 << 20;
/// The most silence between two seeks (s): times that lie do not make a small file play for ever.
const QUIET_MAX_S: u64 = 86_400;
/// A longer hole (ns) is believed when the sound goes on behind it; else this much silence is given, and it is said that a part is missing.
const HOLE_NS: i64 = 5_000_000_000;
/// The packets of one Block that are passed over to see so.
const LACE: usize = 256;
/// The silence of one block.
const QUIET: u64 = 4096;

/// How far before its target a search lands, and the packets it takes at least (the last one met ends it too).
const BEFORE_NS: i64 = 150_000_000;
const TAKEN: usize = 8;
/// More of the film was to be read than [`OPEN_READ`].
const MORE: Error = Error::Unsupported("matroska: a sound far into the film");
/// The bytes of the film an open of its sound reads.
const OPEN_READ: u64 = 8 << 20;
/// The packets the open takes the skew from.
const FIRST: usize = 64;

/// Declared, and no packet of it met where one was looked for.
const NONE_MET: &str = "matroska: no audio packets were found";

/// The times of a sound whose packets cannot be found by them.
const LOST: Error = Error::Invalid("matroska: a sound's times cannot be searched");

/// The places a search starts at, each four times as far before `to` as the last. It ends ([`LOST`]) when a start would not lie before
/// the last one, and after a number of turns the file's length gives: a file that says its packets' times truly has met its first
/// packet by then (14 turns of 100 bytes reach back 466 days).
struct Back {
    to: i64,
    back: i64,
    last: Option<i64>,
    turns: u32,
}

impl Back {
    fn new(to: i64, file: u64) -> Back {
        Back { to, back: BEFORE_NS, last: None, turns: 8 + u64::BITS - file.leading_zeros() }
    }
    fn from(&mut self) -> Result<i64> {
        let from = self.to.saturating_sub(self.back);
        if self.turns == 0 || self.last.is_some_and(|l| from >= l) {
            return Err(LOST);
        }
        (self.turns, self.last, self.back) = (self.turns - 1, Some(from), self.back.saturating_mul(4));
        Ok(from)
    }
}

/// DEMUXSIZE (SR10603): what an error of [`open_demuxed`], or of the sound it opened, comes to ([`demux_core::Error::why`]'s words).
pub fn why(e: &Error) -> demux_core::Why {
    use demux_core::Why;
    match e {
        Error::Io => Why::Unread,
        Error::Eof | Error::Invalid(_) | Error::Checksum(_) => Why::Damaged,
        Error::Unsupported(m) if *m == NO_LIST => Why::Memory,
        Error::Unsupported(m) if *m == TOO_BIG => Why::TooLarge,
        Error::Unsupported(m) if *m == TOO_MANY => Why::TooMany,
        Error::Unsupported(m) if *m == NONE_MET => Why::Missing,
        Error::Unsupported(m) => demux_core::Error::Unsupported(m).why(),
    }
}

impl ByCluster {
    fn new(d: Demuxer, ti: usize, rate: u32, step: u64, len_of: LenOf) -> Result<ByCluster> {
        if rate == 0 {
            return Err(Error::Unsupported("matroska: a sound of no rate"));
        }
        let mut t = ByCluster { d, ti, rate: rate as u64, step: step.max(1), len_of, skew: [0; 2], ends: false, total: 0, first: u64::MAX, last: None, trims: step > 0, queue: Default::default(), buf: Vec::new(), failed: None, last_discard: 0, ready: None, place: 0, before: None, given: 0, over: false, quiet: 0, quiet_max: QUIET_MAX_S * rate as u64, amid: false, exact: true, late: false };
        if !t.d.by_cluster() {
            t.place(i64::MIN)?;
            return Ok(t);
        }
        let limit = t.d.limit_reads(OPEN_READ);
        let placed = t.d.first_met(ti).map_err(err).and_then(|f| match f {
            First::At(p) => t.place(t.d.tracks()[ti].to_ns(p)).map(|()| true),
            First::Late(_) => Ok(false),
            First::Never => Err(Error::Unsupported(NONE_MET)),
        });
        t.d.end_limit(limit);
        match placed {
            Ok(true) => {}
            // more was to be read for it than an open may: it is met as the film is played
            Ok(false) | Err(MORE) => t.later()?,
            Err(e) => return Err(e),
        }
        Ok(t)
    }
    /// The sound is silent from the film's beginning until its first packet is met.
    fn later(&mut self) -> Result<()> {
        let at = match self.d.first_met(self.ti).map_err(err)? {
            First::At(p) | First::Late(p) => self.samples_of(self.d.tracks()[self.ti].to_ns(p)),
            First::Never => 0,
        };
        // no packet is the first one, by its byte
        (self.skew, self.first, self.last, self.late) = ([at; 2], u64::MAX - 1, None, true);
        self.total = self.samples_of(self.d.duration_ns().min(i64::MAX as u64) as i64).saturating_sub(at).max(0) as u64;
        self.queue.clear();
        self.stand(0);
        (self.amid, self.exact) = (true, false);
        self.top(i64::MIN)
    }
    /// The first packets, which begin at `begin` (ns), say how the sound is timed; its end, how long it is.
    fn place(&mut self, begin: i64) -> Result<()> {
        let t = self;
        t.top(begin)?;
        let met = t.meet(i64::MIN, FIRST)?;
        let Some(m) = met.first() else { return Err(Error::Unsupported(NONE_MET)) };
        t.first = m.s.offset;
        if !t.trims {
            // PCM: the packets are of one length, or on no grid
            t.step = if m.len > 0 && met[..met.len() - 1].iter().all(|x| x.len == m.len) { m.len } else { 1 };
        }
        t.settle(&met);
        t.skew = [t.apart(&met, false, true).0, t.apart(&met, true, true).0];
        t.total = match t.length() {
            Ok(Some(n)) => n,
            Err(e @ (Error::Io | LOST)) => return Err(e),
            // it ends long before the film does, or its end does not read: silence up to the film's
            Ok(None) | Err(_) => t.samples_of(t.d.duration_ns().min(i64::MAX as u64) as i64).saturating_sub(t.skew[t.ends as usize]).max(0) as u64,
        };
        t.queue.clear();
        t.top(begin)
    }
    /// The cursor before the first packet, which begins at `begin` (ns): by its Cluster when that is far into the film.
    fn top(&mut self, begin: i64) -> Result<()> {
        if self.d.by_cluster() && begin > 60_000_000_000 {
            return self.d.load_at(self.d.tracks().len(), begin).map_err(err); // of no track: the Cluster of that time
        }
        self.d.rewind();
        Ok(())
    }
    fn samples_of(&self, ns: i64) -> i64 {
        ((ns as i128 * self.rate as i128 + 500_000_000).div_euclid(1_000_000_000)).clamp(i64::MIN as i128, i64::MAX as i128) as i64
    }
    fn ns(&self, s: &Sample) -> i64 {
        self.d.tracks()[self.ti].to_ns(s.pts)
    }
    /// Where the time of a packet of `len` frames says it starts.
    fn start(&self, s: &Sample, len: u64) -> i64 {
        self.samples_of(self.ns(s)).saturating_sub(if self.ends { len as i64 } else { 0 })
    }
    /// The hole in the sound before a packet of `len` frames whose time is `late` frames past its place, or 0: what the times jump by
    /// from the Block before (its own lateness is the file's clock, or its rounding), past a tenth of a second. Two packets of unlike
    /// lengths are timed by their starts or their ends.
    fn hole(&self, before: Option<&Before>, s: &Sample, len: u64, late: i64) -> u64 {
        let Some((b, was)) = before.filter(|b| !b.block_of(s)).and_then(|b| Some((b, b.late?))) else { return 0 };
        let jump = late.saturating_sub(was);
        if jump > (self.rate / 10 + len.abs_diff(b.len)) as i64 { self.grid(jump) } else { 0 }
    }
    fn grid(&self, n: i64) -> u64 {
        (n.max(0) as u64).saturating_add(self.step / 2) / self.step * self.step
    }
    /// The packets from the cursor to the first at or after `to`, at least `least` of them; a hole that reaches past `to` ends them too.
    fn meet(&mut self, to: i64, least: usize) -> Result<Vec<Met>> {
        self.queue.clear();
        let (mut met, mut at): (Vec<Met>, u64) = (Vec::new(), 0);
        let mut before: Option<Before> = None;
        loop {
            let until = met.last().map_or(i64::MAX, |m: &Met| self.ns(&m.s).max(to).saturating_add(WAIT_NS));
            let s = match self.d.try_next_until(self.ti, until).map_err(err)? {
                Next::Sample(s) => s,
                Next::Later(_) | Next::End => break,
            };
            let p = self.d.try_packet_at(&s).map_err(err)?.data;
            let len = (self.len_of)(&p, before.as_ref().map(Before::data));
            let mut late = self.start(&s, len).saturating_sub(at as i64);
            let hole = self.hole(before.as_ref(), &s, len, late);
            (at, late) = (at.saturating_add(hole), late.saturating_sub(hole as i64));
            let late = match &before {
                Some(b) if b.block_of(&s) => b.late,
                None if s.offset != self.first && self.first != u64::MAX => None, // it may lie inside its Block
                _ => Some(late),
            };
            before = Some(Before { data: head(&p), len, end: s.offset + s.size as u64, late });
            met.try_reserve(1).map_err(|_| Error::Unsupported(NO_LIST))?;
            met.push(Met { s, at, len, late });
            at = at.saturating_add(len);
            if self.last == Some(s.offset) || met.len() >= least && self.ns(&s) >= to {
                break;
            }
        }
        Ok(met)
    }
    /// The packets' times less their places, as one number: the middle of what rounding spreads them over; and that spread.
    /// `ends`: the times are of where a packet's sound ends.
    /// `top`: the sound's first packets, whose places are counted from the first one.
    fn apart(&self, met: &[Met], ends: bool, top: bool) -> (i64, i64) {
        // the first one met has no packet before it: what it decodes to is not known, and muxers differ on a sound's very first
        let from = usize::from(met.len() > 1);
        let mut v: Vec<i64> = Vec::new();
        for (i, m) in met.iter().enumerate().skip(from) {
            if i == 0 || met[i - 1].s.pts != m.s.pts {
                let at = m.at.saturating_add(if ends { m.len } else { 0 });
                v.push(self.samples_of(self.ns(&m.s)).saturating_sub(at as i64));
            }
        }
        let late = if top { v.first() } else { v.last() }.copied().unwrap_or(0);
        v.sort_unstable();
        match (v.first(), v.last()) {
            (Some(a), Some(b)) if b.saturating_sub(*a) <= self.rounding() => (a + (b - a) / 2, b - a),
            _ => (late, i64::MAX), // a hole in the sound: the packets nearest the target, or the top, are right
        }
    }
    /// The most rounding to a 1 ms tick spreads the times over, and some.
    fn rounding(&self) -> i64 {
        self.rate as i64 / 400
    }
    /// Vorbis packets of two lengths tell whether a file's times are of where a packet's sound begins or ends: both are written.
    fn settle(&mut self, met: &[Met]) {
        let [begins, ends] = [false, true].map(|e| self.apart(met, e, false).1 <= self.rounding());
        if begins != ends {
            self.ends = ends;
        }
    }
    /// Where the first packet met starts in the sound.
    fn base(&mut self, met: &[Met]) -> u64 {
        if met.first().is_none_or(|m| m.s.offset == self.first) {
            return 0;
        }
        self.settle(met);
        let (at, step) = (self.apart(met, self.ends, false).0.saturating_sub(self.skew[self.ends as usize]).max(0) as u64, self.step);
        at.saturating_add(step / 2) / step * step
    }
    /// The decoded length: where the last packet ends, its padding cut. `None`: that is not near the film's end.
    fn length(&mut self) -> Result<Option<u64>> {
        let end = match self.d.try_seek_near(self.ti, i64::MAX, AFAR).map_err(err)? {
            Near::Key(at) => at,
            Near::Far => return Ok(None),
            Near::Nowhere => return Err(Error::Unsupported(NONE_MET)),
        };
        let mut back = Back::new(end, self.d.file_len());
        let met = loop {
            if self.d.try_seek_near(self.ti, back.from()?, AFAR).map_err(err)? == Near::Far {
                return Ok(None);
            }
            let met = self.meet(i64::MAX, 1)?; // to its last: frames of one block have one time
            // the first one met is a start, not a length: one more before it when it is alone
            if met.len() > 1 || met.first().is_none_or(|m| m.s.offset == self.first) {
                break met;
            }
        };
        let Some(l) = met.last() else { return Err(Error::Unsupported(NONE_MET)) };
        self.last = Some(l.s.offset);
        let cut = if self.trims { ns_to(l.s.discard_ns, self.rate) } else { 0 };
        Ok(Some(self.base(&met).saturating_add(l.at.saturating_add(l.len)).saturating_sub(cut)))
    }
    /// The next packet starts at `place`.
    fn stand(&mut self, place: u64) {
        (self.place, self.quiet, self.quiet_max, self.given, self.over, self.amid) = (place, 0, QUIET_MAX_S * self.rate, 0, false, false);
        (self.ready, self.before, self.failed, self.last_discard) = (None, None, None, 0);
    }
    /// The frames of silence before the next packet, a block of them at most: DEMUXSIZE (SR10603): a sound that goes on after a hole
    /// (a damaged part passed over, a stretch with no packet) begins again when its times say, beside its pictures.
    fn silence(&mut self) -> usize {
        self.failed = None;
        if self.quiet == 0 && self.ready.is_none() {
            self.failed = self.look().err();
        }
        let n = self.quiet.min(QUIET);
        (self.quiet, self.place) = (self.quiet - n, self.place.saturating_add(n));
        n as usize
    }
    /// The next packet into `ready`, or the silence before it into `quiet`; neither at the end. On a fault what was met is kept.
    fn look(&mut self) -> Result<()> {
        let skew = self.skew[self.ends as usize];
        let mut wait = WAIT_NS + 1_000_000_000; // each stretch of silence is a second at least
        loop {
            let s = match self.queue.pop_front() {
                Some(s) => s,
                None => {
                    let now = (self.place as i128 + skew as i128) * 1_000_000_000 / self.rate as i128;
                    let until = (now + wait as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
                    match self.d.try_next_until(self.ti, if self.quiet_max == 0 || wait == i64::MAX { i64::MAX } else { until }).map_err(err)? {
                        Next::Sample(s) => s,
                        Next::End => return Ok(()),
                        Next::Later(t) => {
                            // a packet is written near its time: silence up to a while before that Cluster
                            let to = self.samples_of(t.saturating_sub(WAIT_NS)).saturating_sub(skew);
                            if self.owe(to.saturating_sub(self.place.min(i64::MAX as u64) as i64)) {
                                return Ok(());
                            }
                            wait = i64::MAX; // no way on but to the next packet
                            continue;
                        }
                    }
                }
            };
            let data = match self.d.try_packet_at(&s) {
                Ok(p) => p.data,
                Err(e) => {
                    self.queue.push_front(s);
                    return Err(err(e));
                }
            };
            let len = (self.len_of)(&data, self.before.as_ref().map(Before::data));
            let mut late = self.start(&s, len).saturating_sub(skew).saturating_sub(self.place.min(i64::MAX as u64) as i64);
            if core::mem::take(&mut self.amid) {
                if late < 0 {
                    self.amid = true;
                    continue; // it was over, or half so, where the seek ended
                }
                self.before = Some(Before { data: head(&[]), len, end: u64::MAX, late: Some(0) });
            }
            self.over = self.given > 0 && (self.over && late < 0 || self.early(&s, len, late));
            if self.over {
                self.given = self.given.saturating_sub(len); // the silence before it was too long, by the times since
                continue;
            }
            let mut owed = 0;
            if self.hole(self.before.as_ref(), &s, len, late) > 0 {
                owed = match self.goes_on(&s, late) {
                    Ok(o) => o.unwrap_or(0),
                    Err(e) => {
                        self.queue.push_front(s);
                        return Err(e);
                    }
                };
            }
            if owed > 0 && self.owe(owed) {
                self.given = self.given.saturating_add(self.quiet);
                late = late.saturating_sub(self.quiet as i64);
                if let Some(b) = self.before.as_mut() {
                    b.late = Some(late); // the silence is before this packet: when it is met again there is no hole
                }
                self.queue.push_front(s);
                return Ok(());
            }
            // the lateness the sound goes on with: small holes add up against it until they are a tenth of a second
            let late = match &self.before {
                Some(b) if b.block_of(&s) || b.late.is_some() => b.late,
                _ => Some(late),
            };
            // `packet` hands it out; what is after it starts where it ends
            self.before = Some(Before { data: head(&data), len, end: s.offset + s.size as u64, late });
            self.ready = Some((data, ns_to(s.discard_ns, self.rate), len));
            return Ok(());
        }
    }
    /// The sound is ahead of this packet's time, past a tenth of a second.
    fn early(&self, s: &Sample, len: u64, late: i64) -> bool {
        let Some((b, was)) = self.before.as_ref().filter(|b| !b.block_of(s)).and_then(|b| Some((b, b.late?))) else { return false };
        was.saturating_sub(late) > (self.rate / 10 + len.abs_diff(b.len)) as i64
    }
    /// How much of the `late` frames before `s` is silence. A long hole is one when the next Block's time is past it too, and the sound's
    /// end is not long before it; `None`: that Block's time falls back, so this one's is a false one.
    fn goes_on(&mut self, s: &Sample, late: i64) -> Result<Option<i64>> {
        let most = self.samples_of(HOLE_NS);
        if late <= most {
            return Ok(Some(late));
        }
        let (at, mut end, mut i) = (self.ns(s), s.offset + s.size as u64, 0);
        let mut sure = false;
        while i < LACE {
            let n = match self.queue.get(i) {
                Some(n) => *n,
                None => match self.d.try_next_until(self.ti, at.saturating_add(WAIT_NS)).map_err(err)? {
                    Next::Sample(n) => {
                        self.queue.try_reserve(1).map_err(|_| Error::Unsupported(NO_LIST))?;
                        self.queue.push_back(n);
                        n
                    }
                    _ => break,
                },
            };
            i += 1;
            if n.offset != end {
                if self.ns(&n) < at.saturating_sub(1_000_000_000) {
                    return Ok(None);
                }
                sure = true;
                break;
            }
            end = n.offset + n.size as u64;
        }
        if sure && self.place.saturating_add(late as u64) <= self.total.saturating_add(most as u64) {
            return Ok(Some(late));
        }
        if let Some(d) = self.d.damage() {
            d.note();
        }
        Ok(Some(most))
    }
    /// `late` frames of silence are owed; `false`: none, or no more may be.
    fn owe(&mut self, late: i64) -> bool {
        self.quiet = self.grid(late).min(self.quiet_max);
        self.quiet_max -= self.quiet;
        self.quiet > 0
    }
    /// The packet [`ByCluster::silence`] met; `None`: the end, or `failed` says.
    fn packet(&mut self) -> Option<&[u8]> {
        let (data, discard, len) = self.ready.take()?;
        (self.buf, self.last_discard, self.place) = (data, discard, self.place.saturating_add(len));
        Some(&self.buf)
    }
    /// The last packet that starts at or before `at` is the next one, or (`overlap`) the one before it is: where the packet starts, and
    /// the next one's byte.
    fn seek(&mut self, at: u64, overlap: bool) -> Result<Option<(u64, u64)>> {
        let at = at.min(self.total);
        let ns = ((at as i128 + self.skew[0] as i128) * 1_000_000_000 / self.rate as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
        // past the target by more than the rounding: the packet after it is met too
        let least = overlap as usize;
        let mut back = Back::new(ns, self.d.file_len());
        let (met, base) = loop {
            let near = self.d.try_seek_near(self.ti, back.from()?, AFAR).map_err(err)?;
            if near == Near::Far || self.late && near == Near::Nowhere {
                // no sound here, nor for long before: silence from `at` to the next packet there is
                self.queue.clear();
                self.stand(at);
                (self.amid, self.exact) = (true, false);
                return Ok(Some((at, 0)));
            }
            let met = self.meet(ns.saturating_add(3_000_000), TAKEN)?;
            let base = self.base(&met);
            // long packets: the search began inside the one asked for
            if met.first().is_none_or(|m| m.s.offset == self.first) || met.get(least).is_some_and(|m| base.saturating_add(m.at) <= at) {
                break (met, base);
            }
        };
        if met.len() <= least {
            return Ok(None);
        }
        let k = met.iter().rposition(|m| base.saturating_add(m.at) <= at).unwrap_or(0).max(least);
        let from = k - overlap as usize;
        let place = base.saturating_add(met[k].at);
        self.stand(place);
        let skew = self.skew[self.ends as usize].saturating_add(base.min(i64::MAX as u64) as i64);
        self.before = Some(Before { data: head(&[]), len: met[from].len, end: met[from].s.offset, late: met[from].late.map(|l| l.saturating_sub(skew)) });
        self.exact = met[0].s.offset == self.first || self.step.saturating_mul(1000) > self.rate; // a tick is 1 ms, but where a file says
        self.queue = met[from..].iter().map(|m| m.s).collect();
        Ok(Some((place, met[from].s.offset)))
    }
}

/// An uncompressed Matroska track over an index open: a block a packet.
struct MkvPcm {
    t: ByCluster,
    bits: u16,
    float: bool,
    big_endian: bool,
    ch: u16,
}

impl MkvPcm {
    fn new(d: Demuxer, ti: usize) -> Result<MkvPcm> {
        let t = &d.tracks()[ti];
        let (rate, ch) = (t.sample_rate, t.channels);
        let DCodec::Pcm { bits, float, big_endian } = t.codec else { return Err(Error::Invalid("pcm: not a PCM track")) };
        if !pcm_ok(bits, float) || ch == 0 || rate == 0 {
            return Err(Error::Unsupported("pcm: sample layout (8/16/24/32-bit integer or 32/64-bit float)"));
        }
        let frame = bits as usize / 8 * ch as usize;
        let t = ByCluster::new(d, ti, rate, 0, Box::new(move |p, _| (p.len() / frame) as u64))?;
        Ok(MkvPcm { t, bits, float, big_endian, ch })
    }
}

impl Source for MkvPcm {
    fn info(&self) -> Info {
        Info { rate: self.t.rate as u32, channels: self.ch, bits: self.bits, frames: Some(self.t.total), format: Format::Unknown, codec: Codec::Pcm, float: self.float }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        let (bits, float, be, ch) = (self.bits, self.float, self.big_endian, self.ch as usize);
        let quiet = self.t.silence();
        if quiet > 0 {
            pcm.set_float(ch, quiet);
            return Ok(true);
        }
        let failed = self.t.failed.clone();
        let Some(p) = self.t.packet() else { return failed.map_or(Ok(false), Err) };
        let bps = bits as usize / 8;
        pcm.set_float(ch, p.len() / (bps * ch));
        for (i, f) in p.chunks_exact(bps * ch).enumerate() {
            for (c, s) in f.chunks_exact(bps).enumerate() {
                pcm.flt[c][i] = pcm_sample(s, bits, float, be);
            }
        }
        Ok(true)
    }
    fn seek(&mut self, target: u64) -> Result<Option<SeekPoint>> {
        let to = self.t.seek(target, false)?;
        Ok(to.map(|(sample, byte)| SeekPoint { byte, sample, exact: self.t.exact, table: "pcm", landed: 0 }))
    }
}
