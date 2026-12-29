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
    let units: Vec<(usize, usize)> = units_of(&d, idx)?.iter().map(|s| (s.offset as usize, s.size as usize)).collect(); // TABLE-CALLERS (SR1487)
    if units.is_empty() {
        return Err(Error::Invalid("mp4: no samples"));
    }
    let data = Bytes::of(d); // DEMUX-READ-SPANS (SR1426): the shared bytes of a memory open, else the demuxer's source
    if t.codec == DCodec::Mp3 {
        // the access units, end to end, read in place (the MP3 frame walk sees one elementary stream)
        let bs = ByteStream::new(Box::new(UnitReader::new(data, units)));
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
        // the edit list's numbers are the file's, 64 bits wide: scaled in 128 and capped, never a panic
        let scaled = |n: u64, of: u64| ((n as u128 * rate as u128 + of as u128 / 2) / of as u128).min(u64::MAX as u128) as u64;
        let (dur, mt) = (e.segment, e.media_time as u64);
        if mt > 0 || dur > 0 {
            skip = scaled(mt, ts);
            let mts = e.movie_timescale as u64;
            if dur > 0 && mts != 0 { total = Some(scaled(dur, mts)); }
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

/// The most a track's stripped prefix may be (a whole Opus packet is under 62 KB). It is written once in the file and is
/// part of every packet, so its size is the file's to choose and the work is that times the packets (SR1582).
const PREFIX_MAX: usize = 64 << 10;

/// The `discard_ns` of a packet whose padding says more than the packet holds (a real one is an `i64`).
const LYING: u64 = u64::MAX;

/// One Matroska audio track read in place: its samples, each packet's decoded-sample start (from the packets
/// themselves, each less its `DiscardPadding`), and the cursor.
struct MkvTrack {
    d: Demuxer,
    /// The packet being read: the stripped prefix, copied here once, then the packet's own bytes (SR1582). Unused while
    /// packets are borrowed.
    buf: Vec<u8>,
    prefix: usize,
    /// DEMUX-READ-SPANS (SR1426): whether the last read failed.
    failed: bool,
    /// MATROSKA-SOUND-PREFIX (SR1582): packets are borrowed from the file's bytes: a memory open of an unstripped track.
    borrow: bool,
    /// `discard_ns` as [`MkvTrack::new`] left it: at most the packet's own time, or [`LYING`].
    samples: Vec<Sample>,
    /// `starts[i]`: samples before packet `i` (codec units, pre-skip included, paddings not); `starts[len]` = the total.
    /// It never goes down.
    starts: Vec<u64>,
    next: usize,
    rate: u64,
    last_discard: u64,
}

impl MkvTrack {
    /// `len_of`: the samples a packet's own bytes say it decodes to (at most a codec's largest packet).
    fn new(d: Demuxer, idx: usize, rate: u32, len_of: impl Fn(&[u8]) -> u64) -> Result<MkvTrack> {
        let prefix = d.tracks()[idx].frame_prefix.len();
        if prefix > PREFIX_MAX {
            return Err(Error::Unsupported("matroska: a stripped prefix above 64 KiB"));
        }
        let buf = d.tracks()[idx].frame_prefix.clone();
        let samples: Vec<Sample> = units_of(&d, idx)?; // TABLE-CALLERS (SR1487)
        let starts = Vec::with_capacity(samples.len() + 1);
        let borrow = d.in_memory() && prefix == 0;
        let mut t = MkvTrack { d, buf, prefix, failed: false, borrow, samples, starts, next: 0, rate: rate as u64, last_discard: 0 };
        let mut at = 0u64;
        for k in 0..t.samples.len() {
            t.starts.push(at);
            t.load(k)?;
            let own = len_of(t.bytes(k));
            // DISCARD-PADDING-BOUND (SR1581): the file writes any number here. More than the packet holds is a damaged packet.
            let pad = ns_to(t.samples[k].discard_ns, t.rate);
            if pad > own {
                t.samples[k].discard_ns = LYING;
            }
            at += own - if pad > own { 0 } else { pad };
        }
        t.starts.push(at);
        Ok(t)
    }
    /// Packet `k`'s bytes behind the prefix in `buf`; nothing to do while packets are borrowed.
    fn load(&mut self, k: usize) -> Result<()> {
        if self.borrow { return Ok(()); }
        let s = self.samples[k];
        self.buf.truncate(self.prefix);
        if self.d.in_memory() {
            self.buf.extend_from_slice(self.d.sample_data(&s));
            return Ok(());
        }
        self.buf.resize(self.prefix + s.size as usize, 0); // the open checked the size against the file's length
        self.d.read_range(s.offset, &mut self.buf[self.prefix..]).map_err(err)
    }
    fn bytes(&self, k: usize) -> &[u8] { if self.borrow { self.d.sample_data(&self.samples[k]) } else { &self.buf } }
    /// The next packet; over a face's source a read fault answers `None` with `failed` set and the cursor kept. A packet with
    /// a lying padding is given as an empty one, which every codec refuses: it goes the way of a damaged packet (SR1581).
    fn packet(&mut self) -> Option<&[u8]> {
        let k = self.next;
        let ns = self.samples.get(k)?.discard_ns;
        self.failed = self.load(k).is_err();
        if self.failed { return None; }
        self.next += 1;
        self.last_discard = if ns == LYING { 0 } else { ns_to(ns, self.rate) };
        Some(if ns == LYING { &[] } else { self.bytes(k) })
    }
    /// The samples the index gives the last packet, its padding included: never more than its own bytes said.
    fn due(&self) -> u64 {
        match self.next.checked_sub(1) {
            Some(k) => self.starts[k + 1] - self.starts[k] + self.last_discard,
            None => 0,
        }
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

fn ns_to(ns: u64, rate: u64) -> u64 { ((ns as u128 * rate as u128 + 500_000_000) / 1_000_000_000).min(u64::MAX as u128) as u64 }

impl crate::opus::Packets for MkvTrack {
    fn next_packet(&mut self) -> Option<Vec<u8>> { self.packet().map(|p| p.to_vec()) }
    fn fault(&self) -> bool { self.failed } // DEMUX-READ-SPANS (SR1426)
    fn discard(&self) -> u64 { self.last_discard }
    fn due(&self) -> Option<u64> { Some(MkvTrack::due(self)) }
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
        let len = |p: &[u8]| match crate::opus::decoder::parse_packet(p) {
            Ok((toc, _, sizes)) => sizes.len() as u64 * crate::opus::decoder::packet_samples_per_frame(toc, 48_000) as u64, // 5760 at most
            Err(_) => 960, // a corrupt packet is concealed as one 20 ms frame (OpusPackets' rule)
        };
        let tr = MkvTrack::new(d, idx, 48_000, len)?;
        return Ok(Box::new(crate::opus::OpusPackets::new(&t.config, t.codec_delay_ns, Box::new(tr))?));
    }
    let h = xiph_split(&t.config).filter(|h| h.len() == 3).ok_or(Error::Invalid("matroska: Vorbis CodecPrivate (Xiph lacing)"))?;
    let setup = crate::vorbis::Setup::parse(h[0], h[2])?;
    let len = {
        let s = &setup;
        let last = core::cell::Cell::new(None);
        move |p: &[u8]| {
            // VORBIS-BAD-PACKET-TIME (SR1581): a packet that states no block size is timed as the block before it
            let (a, b) = (last.get(), s.packet_blocksize(p).or(last.get()));
            last.set(b);
            match (a, b) {
                (Some(a), Some(b)) => (a / 4 + b / 4) as u64,
                _ => 0, // the first packet primes the overlap (Vorbis I §4.3.8)
            }
        }
    };
    let tr = MkvTrack::new(d, idx, setup.rate, len)?;
    Ok(Box::new(MkvVorbis { tr, dec: crate::vorbis::VorbisDecoder::new(setup), out: Vec::new(), primed: false }))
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
    /// The overlap's first packet after an open or a seek is behind: every later one owes its time (SR1581).
    primed: bool,
}

impl Source for MkvVorbis {
    fn info(&self) -> Info {
        let s = &self.dec.setup;
        Info { rate: s.rate, channels: s.channels as u16, bits: 0, frames: Some(self.tr.total()), format: Format::Unknown, codec: Codec::Vorbis, float: true }
    }
    fn block(&mut self, pcm: &mut Pcm) -> Result<bool> {
        loop {
            let Some(p) = self.tr.packet() else { return if self.tr.failed { Err(Error::Io) } else { Ok(false) } }; // DEMUX-READ-SPANS (SR1426)
            // VORBIS-BAD-PACKET-TIME (SR1581): a corrupt packet is silence for its own time, and so is the overlap the next
            // one loses with it: what follows stays where the index (and a seek) has it.
            let mut n = self.dec.decode(p, &mut self.out).unwrap_or_else(|_| {
                self.dec.reset();
                0
            });
            let due = self.tr.due() as usize; // half the larger block at most
            if core::mem::replace(&mut self.primed, true) && n < due {
                self.out.resize_with(self.dec.setup.channels, Vec::new);
                self.out.iter_mut().for_each(|c| {
                    c.clear();
                    c.resize(due, 0.0);
                });
                n = due;
            }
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
        self.primed = false;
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
            at += (u.size as u64 + t.frame_prefix.len() as u64) / frame; // SR1582: the stripped prefix is sound too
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
    d.try_track_samples(idx).collect::<core::result::Result<Vec<Sample>, demux_core::Error>>().map_err(err)
}
