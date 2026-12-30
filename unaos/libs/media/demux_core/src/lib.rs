// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `demux_core` — the container half of UnaOS video playback (PLAYBACK, LEDGER SR26).
//!
//! CHARTER: Stria — shared-core. Stria (`handlers/stria`, CODEX A/V handler, the A/V owner by
//! Amendment II) owns playback; this crate is the part of it both rings link: it turns a container
//! file into tracks and timestamped compressed packets. It decodes nothing — a packet's payload goes
//! to a codec (AV1 from `unaos/libs/media/av1_core`, LEDGER SR24) — and it does no I/O: the caller
//! hands it the file's bytes.
//!
//! # Formats, from the specifications
//!
//! * **ISOBMFF / MP4** (ISO/IEC 14496-12): `ftyp`; `moov` → `mvhd`, `trak` → `tkhd`, `edts/elst`,
//!   `mdia` → `mdhd`, `hdlr`, `minf/stbl` → `stsd` (`av01`, `avc1`/`avc3`, `hvc1`/`hev1`, `vp08`,
//!   `vp09`, `mp4a`, `Opus`, `fLaC`, and UnaOS's `utp1` test pattern), `stts`, `ctts` (v0 and v1),
//!   `stsc`, `stsz`/`stz2`, `stco`/`co64`, `stss`; `mvex` → `mehd`, `trex`; fragmented `moof` →
//!   `traf` → `tfhd`, `tfdt`, `trun` (all optional fields, both base-offset rules). See [`mp4`].
//! * **Matroska / WebM** (RFC 9559): EBML header and DocType; `Segment` (known or unknown size) →
//!   `Info` (TimestampScale, Duration), `Tracks/TrackEntry` (number, type, CodecID, CodecPrivate,
//!   DefaultDuration, CodecDelay, Video pixel size, Audio rate/channels, header-stripping
//!   ContentCompression), `Cluster` (known or unknown size) → `Timestamp`, `SimpleBlock`,
//!   `BlockGroup` (`Block`, `BlockDuration`, `ReferenceBlock`); Xiph, fixed and EBML lacing. See
//!   [`mkv`].
//! * **RIFF/WAVE** (STRIAIMPORTWAV, SR889): integer PCM 8/16/24/32, float 32/64, a streamed data, EXTENSIBLE valid bits below the container and RF64 / BW64 ds64 (STRIAWAVVALIDBITS, SR937), as one PCM track, ONLY through [`Demuxer::open_wav`]. See [`wav`].
//!
//! # One API
//!
//! [`Demuxer::open`] probes the bytes, builds every track's sample table, and merges the tables in
//! decode-time order. [`Demuxer::next_packet`] then yields [`Packet`]s; [`Demuxer::seek`] lands on
//! the last keyframe of the reference track at or before a time. Times are in each track's
//! [`Timebase`]; [`Track::to_ns`] converts.
//!
//! [`survey`] is the editor's probe (NLEPROBE, SR195): one [`survey::Survey`] per file, read from the same
//! tables; [`Demuxer::keyframe_before`] and [`Demuxer::samples_from`] are the editor's two seek reads, which
//! never move the playback cursor.
//!
//! DEMUXSEEK (SR200): [`Demuxer::derive_dts`] gives a Matroska video track decode times from the codec core's reorder
//! depth ([`DecodeTime`]); [`Demuxer::open_indexed`] opens a file by its own index (Matroska Cues, MP4 `sidx` / `mfra`)
//! without walking its Clusters or fragments, and [`Demuxer::load_at`] reads the span that holds a time;
//! [`Demuxer::edit_list`] keeps every `elst` entry; [`Sample::depends`] carries `sdtp` / the trun dependency bits, and
//! [`SampleRead::skip`] marks the leading pictures an open-GOP start cannot decode (the LEADSKIP rule).
//!
//! [`build`] holds minimal *writers* for both containers — the test media the KATs and Stria's
//! test-pattern pipeline are made from, and the remux path that lets Chromium act as an oracle for
//! fragmented MP4 and WebM built around a real AV1 stream.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI64, Ordering::Relaxed};

pub mod at; // DEMUX-READ-SPANS (LEDGER SR1423): the source a face supplies (`ReadAt`), the bounded window, the store
pub use at::{past_limit, OpenOptions, ReadAt, ReadFault, ReadLimit};
pub mod build;
/// AETHERMEDIA2 (SR134): the MSE byte-stream segment parser, coded frame processing and journal.
pub mod fragment;
pub mod key; // SOURCEINDEX-ONE (LEDGER SR1401): the one SourceIndex answer over a Demuxer (length, keyframe at or before)
pub mod mkv;
pub mod mime;
pub mod facts;
/// HEVCHEIC (SR220): the HEIF image-item reader (ISO/IEC 23008-12) — items, properties, grids; codec-blind.
pub mod heif;
pub mod mp4;
mod read;
/// NLEPROBE (SR195): the editor's probe of a file — streams, time bases, keyframe index, composition offsets.
pub mod survey;
/// AETHERMEDIA2 (SR134): WebVTT for `<track>`.
pub mod vtt;
pub mod colour;
#[cfg(feature = "testkit")]
pub mod testkit; // DEMUX-TEST-KIT (LEDGER SR1488): the test kit, ONLY behind a dev-dependency
mod frags; // DEMUXSIZE (LEDGER SR10602): a long fragmented track, a fragment at a time
mod runs; // DEMUXSIZE (LEDGER SR10602): a fragmented track's samples as runs
mod moof_at; // DEMUXSIZE (LEDGER SR10602): one moof read where it lies, a row at a time
pub mod table_at; // DEMUX-READ-TABLE (LEDGER SR1476): a progressive MP4's sample table read where it lies (OpenOptions::paged_table)
pub mod walk; // NOCUES-VISITED (LEDGER SR1534): a cue-less open's walked prefix, exact or "not yet"
pub mod wav; // STRIAIMPORTWAV (SR889): RIFF/WAVE as a one-track PCM table (Demuxer::open_wav only)

/// Why a file could not be demuxed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A field ran past the end of its box/element or of the file.
    Truncated,
    /// Neither an ISOBMFF nor an EBML file.
    UnknownFormat,
    /// Structurally wrong (the static text names the rule broken).
    Invalid(&'static str),
    /// Valid, but outside what this core implements (encryption, zlib-compressed tracks, ...).
    Unsupported(&'static str),
    /// DEMUX-READ-SPANS (SR1423): the face's source did not read ([`ReadFault::Busy`]: ask again; [`ReadFault::Gone`]:
    /// it will not). Nothing of the operation was kept.
    Read(ReadFault),
    /// DEMUX-READ-SPANS (SR1423): an element above the open's cap ([`OpenOptions::head_max`]): its kind, the size it
    /// asked, the cap.
    TooBig { what: &'static str, asked: u64, cap: u64 },
}

/// DEMUXSIZE (SR10603): what an [`Error`] comes to, for what a person is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The source did not read.
    Unread,
    /// The memory there is does not hold it.
    Memory,
    /// Over a limit of this crate, whatever memory there is.
    TooLarge,
    /// The bytes are not what they should be.
    Damaged,
    /// Whole, and nothing this crate reads.
    Kind,
    /// Over a limit on how many parts a file may have (samples, tracks, Clusters), however small the file.
    TooMany,
    /// A track that is declared, and no packet of it was met.
    Missing,
}

impl Error {
    pub fn why(&self) -> Why {
        match self {
            Error::Read(_) => Why::Unread,
            Error::Truncated | Error::Invalid(_) => Why::Damaged,
            Error::UnknownFormat => Why::Kind,
            // a header over the open's own `head_max` (a face sets it by its memory) and not over the default one
            Error::TooBig { what, asked, cap } if ["moov", "moof", "Cues", "Info", "Tracks", "SeekHead", "EBML header", "lace table"].contains(what) && *asked <= at::HEAD_MAX && *cap < at::HEAD_MAX => Why::Memory,
            Error::TooBig { what, .. } if what.starts_with("count of ") => Why::TooMany,
            Error::TooBig { .. } => Why::TooLarge,
            e if *e == NO_ROOM => Why::Memory,
            Error::Unsupported("too many false Clusters" | "the index's spans lie inside each other") => Why::Damaged,
            Error::Unsupported("a sample table larger than 1 GiB" | "more than 512 tracks") => Why::TooMany,
            Error::Unsupported("Matroska lace table longer than 256 KiB") => Why::TooLarge,
            e if *e == SPILL => Why::TooMany,
            Error::Unsupported(_) => Why::Kind,
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::Truncated => f.write_str("truncated container"),
            Error::UnknownFormat => f.write_str("not an MP4 or Matroska/WebM file"),
            Error::Invalid(s) => write!(f, "invalid container: {s}"),
            Error::Unsupported(s) => write!(f, "unsupported container feature: {s}"),
            Error::Read(r) => write!(f, "{r}"),
            Error::TooBig { what, asked, cap } => write!(f, "a {what} of {asked} B is above the cap of {cap} B"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Mp4,
    Matroska,
    WebM,
    /// STRIAIMPORTWAV (SR889): RIFF/WAVE, reached only through [`Demuxer::open_wav`]; [`probe`] never answers it.
    Wav,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Other,
}

/// The codec a track's packets are for. `Other` keeps the container's own name (the fourcc or
/// CodecID) so nothing is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Codec {
    Av1,
    Avc,
    Hevc,
    Vp8,
    Vp9,
    Aac,
    Opus,
    Vorbis,
    Flac,
    /// MPEG-1/2 Audio Layer III (MP4 ObjectTypeIndication 0x69/0x6B or `.mp3`; Matroska
    /// `A_MPEG/L3`) — AUDIOTRACK (SR45): one packet is one frame.
    Mp3,
    /// Uncompressed integer or IEEE-float PCM, interleaved (MP4 `sowt`/`twos`/`ipcm`/`fpcm`,
    /// Matroska `A_PCM/INT/LIT`, `A_PCM/INT/BIG`, `A_PCM/FLOAT/IEEE`).
    Pcm { bits: u16, float: bool, big_endian: bool },
    /// UnaOS's deterministic test-pattern stream (`utp1` / `V_UNAOS/TESTPATTERN`): each packet is
    /// a [`build::TestPatternPacket`]. Lets playback be proven before a real decoder exists.
    TestPattern,
    Other(String),
}

/// Seconds per tick = `num / den`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timebase {
    pub num: u64,
    pub den: u64,
}

impl Timebase {
    pub const NANOS: Timebase = Timebase { num: 1, den: 1_000_000_000 };
    /// Ticks → nanoseconds, rounded to nearest, without overflow for any i64 tick count.
    pub fn to_ns(&self, ticks: i64) -> i64 {
        let n = ticks as i128 * self.num as i128 * 1_000_000_000;
        let d = self.den.max(1) as i128;
        let q = if n >= 0 { (n + d / 2) / d } else { (n - d / 2) / d };
        q as i64
    }
    pub fn from_ns(&self, ns: i64) -> i64 {
        let n = ns as i128 * self.den as i128;
        let d = (self.num.max(1) as i128) * 1_000_000_000;
        let q = if n >= 0 { (n + d / 2) / d } else { (n - d / 2) / d };
        q as i64
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// The container's own id (MP4 `track_ID`, Matroska `TrackNumber`); [`Packet::track`] carries it.
    pub id: u32,
    pub kind: TrackKind,
    pub codec: Codec,
    /// The raw codec name: an MP4 sample-entry fourcc or a Matroska CodecID.
    pub codec_name: String,
    /// The decoder configuration record: `av1C`/`avcC`/`hvcC`/`vpcC`/`dOps` body, the ES
    /// descriptor's DecoderSpecificInfo for `mp4a`, or Matroska CodecPrivate.
    pub config: Vec<u8>,
    pub timebase: Timebase,
    /// Coded size for video (sample entry / PixelWidth×PixelHeight).
    pub width: u32,
    pub height: u32,
    pub sample_rate: u32,
    pub channels: u16,
    /// Matroska CodecDelay / MP4 Opus pre-skip, in ns (audio priming the decoder discards).
    pub codec_delay_ns: u64,
    /// Number of packets the file holds for this track.
    pub sample_count: u64,
    /// Presentation span of the track in ns: max(pts + duration) − min(pts) over its packets.
    pub duration_ns: u64,
    /// Matroska header stripping: bytes prepended to every frame of this track.
    pub frame_prefix: Vec<u8>,
    /// AUDIOTRACK (SR45) gapless facts the edit list alone does not carry, in ns of presentation:
    /// leading priming to discard when no edit list already shifted it (Apple `iTunSMPB`), and
    /// the presented length (the media edit's segment duration, or `iTunSMPB`'s total) — the
    /// decoder discards what lies past it. Zero / `None` when the file says nothing.
    pub trim_start_ns: u64,
    pub play_ns: Option<u64>,
    /// MP4ONE (rmbp B464): the media edit as the file states it (MP4 `elst`), the raw numbers the ns fields
    /// above are derived from — an audio decoder trims in its own sample units from these, with no ns round
    /// trip (`audio_core`'s MP4 path). `None` without an edit list (and for Matroska).
    pub edit: Option<Edit>,
    /// MP4ONE (rmbp B464): Apple's `iTunSMPB` (priming, total samples) as the file states it, on every
    /// audio track of an MP4 that carries one; `None` elsewhere.
    pub smpb: Option<(u64, u64)>,
    /// NLEPROBEHDR (SR226): the colour description and HDR metadata the container states ([`colour`]); `None` when it says nothing.
    pub colour: Option<colour::Colour>,
    /// H264ENCHRDMP4 (SR720): the MP4 sample entry's `btrt` (bufferSizeDB, maxBitrate, avgBitrate); `None` when it carries none (and for Matroska).
    pub btrt: Option<(u32, u32, u32)>,
}

/// MP4ONE (rmbp B464): the first media edit of an MP4 `elst` (ISO/IEC 14496-12 §8.6.6) — the edit the
/// presentation shift and [`Track::play_ns`] come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edit {
    /// `media_time` in media (mdhd) ticks.
    pub media_time: i64,
    /// `segment_duration` in movie (mvhd) ticks.
    pub segment: u64,
    pub movie_timescale: u32,
}

impl Track {
    /// DEMUXSIZE (SR10603): the track without its byte strings, for a span reader's states (one copy per span loaded).
    pub(crate) fn bare(&self) -> Track {
        Track {
            id: self.id,
            kind: self.kind,
            codec: Codec::Other(String::new()),
            codec_name: String::new(),
            config: Vec::new(),
            frame_prefix: Vec::new(),
            ..*self
        }
    }
    pub fn to_ns(&self, ticks: i64) -> i64 {
        self.timebase.to_ns(ticks)
    }
}

/// One compressed access unit. `pts`/`dts`/`duration` are in the track's [`Timebase`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub track: u32,
    pub pts: i64,
    pub dts: i64,
    pub duration: u64,
    pub keyframe: bool,
    pub data: Vec<u8>,
    /// Matroska `DiscardPadding` in ns (audio to drop at the end of this packet's output); 0
    /// elsewhere.
    pub discard_ns: u64,
}

/// A sample-table entry: where a packet lives, without its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// Index into [`Demuxer::tracks`].
    pub track_index: usize,
    pub offset: u64,
    pub size: u32,
    pub pts: i64,
    pub dts: i64,
    pub duration: u64,
    pub keyframe: bool,
    /// Matroska BlockGroup `DiscardPadding` (ns of decoded audio to drop at this frame's end;
    /// RFC 9559 §5.1.3.5.6); 0 elsewhere.
    pub discard_ns: u64,
    /// DEMUXSEEK (SR200): the sample's dependency word in the ISO/IEC 14496-12 §8.6.4 `sdtp` byte layout —
    /// `is_leading << 6 | sample_depends_on << 4 | sample_is_depended_on << 2 | sample_has_redundancy` — from `sdtp`
    /// (progressive) or the `trun` / `tfhd` / `trex` sample_flags bits 27..20 (§8.8.3.1, the same four fields). 0 = unknown
    /// (Matroska, and a file that states nothing).
    pub depends: u8,
}

/// What a format parser hands back: tracks plus each track's samples in decode order.
pub(crate) struct Parsed {
    pub format: Format,
    pub tracks: Vec<Track>,
    pub samples: Vec<Vec<Sample>>,
    /// The container's declared duration (mvhd/mehd, Info/Duration), if any.
    pub declared_duration_ns: Option<u64>,
    /// DEMUXSEEK (SR200): every track's edit list (MP4 `elst`, every entry); empty for Matroska.
    pub edits: Vec<Vec<EditSegment>>,
}

pub struct Demuxer {
    /// VPLAYAUDIO (rmbp B475): the file, shared — [`Demuxer::share`] hands a second cursor over the same bytes and
    /// tables (the picture job and the sound job of one video: one read, one parse, no byte copy). DEMUX-READ-SPANS
    /// (SR1423): the bytes in memory (a `Vec` open) or the face's [`ReadAt`] (an `_at` open), never the file whole.
    store: at::Store,
    /// DEMUX-READ-SPANS (SR1423): the open's options (a span load reads its moofs under the same cap).
    opts: OpenOptions,
    /// DEMUX-READ-SPANS (SR1423): false once a span load found an index position that is not where the index says
    /// (the lazy index rule of an `_at` open); [`Demuxer::index_trusted`].
    index_ok: bool,
    /// DEMUX-READ-SPANS (SR1425): this cursor's read-ahead over an `_at` open, ONE PER TRACK ([`at::READ_AHEAD`] each at
    /// most; empty until the track's first packet read; every [`Demuxer::share`] starts its own): (file offset, bytes). A
    /// fragment keeps each track's samples in one run, so one window per track reads each run once.
    win: Vec<(u64, Vec<u8>)>,
    format: Format,
    tracks: Vec<Track>,
    /// All tracks' samples merged in decode-time order (ties: track order).
    order: Vec<Sample>,
    pos: usize,
    declared_duration_ns: Option<u64>,
    /// DEMUXSEEK (SR200): where each track's decode times come from.
    decode_time: Vec<DecodeTime>,
    /// DEMUXSEEK (SR200): each track's edit list.
    edits: Vec<Vec<EditSegment>>,
    /// DEMUXSEEK (SR200): the file's seek index (Matroska Cues, MP4 `sidx` / `mfra`) when opened by it.
    index: Vec<IndexPoint>,
    /// DEMUXSEEK (SR200): the spans not yet read, on an [`Demuxer::open_indexed`] open; `None` on a full open.
    lazy: Option<Lazy>,
    /// DEMUX-READ-TABLE (SR1476): a paged open's tables (shared) and this cursor's merge state; `order` stays empty.
    paged: Option<table_at::Paged>,
}

/// Which container the bytes are, by signature: ISOBMFF puts a box type at offset 4, EBML starts
/// with its 4-byte magic.
pub fn probe(data: &[u8]) -> Option<Format> {
    if data.len() >= 4 && data[..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return Some(Format::Matroska);
    }
    if data.len() >= 8 {
        let t = &data[4..8];
        if matches!(t, b"ftyp" | b"moov" | b"styp" | b"mdat" | b"free" | b"skip" | b"wide" | b"moof") {
            return Some(Format::Mp4);
        }
    }
    None
}

impl Demuxer {
    pub fn open(data: Vec<u8>) -> Result<Demuxer, Error> {
        Demuxer::open_with(data, false, false)
    }

    /// MP4ONE (rmbp B464): a file cut short (a partial copy, an interrupted download) opens up to its cut —
    /// an MP4 top-level box that runs past the end is clamped to it and the samples past the end are dropped,
    /// where [`Demuxer::open`] refuses the file. A whole file opens exactly as with [`Demuxer::open`].
    pub fn open_partial(data: Vec<u8>) -> Result<Demuxer, Error> {
        Demuxer::open_with(data, true, false)
    }

    fn open_with(data: Vec<u8>, partial: bool, wav: bool) -> Result<Demuxer, Error> {
        Demuxer::open_store(at::Store::Mem(Arc::new(data)), at::mem_opts(), partial, wav) // DEMUX-READ-SPANS (SR1423): the Vec opens are adapters
    }

    /// DEMUX-READ-SPANS (SR1423): THE open, over either store, through one [`at::Fetch`].
    pub(crate) fn open_store(store: at::Store, opts: OpenOptions, partial: bool, wav: bool) -> Result<Demuxer, Error> {
        let mut f = at::Fetch::source(store.src(), &opts)?;
        let kind = probe(f.get(0, f.len().min(8))?);
        let paged = (opts.paged_table && !partial).then(|| store.src()); // DEMUX-READ-TABLE (SR1476): opt-in
        let (parsed, tables) = match kind {
            // DEMUXSIZE (SR10602): bytes in hand whose table is too big to expand are read where the table lies, as a source is
            // (a file opened to its cut, when it turns out to be whole)
            Some(Format::Mp4) => match mp4::parse(&mut f, partial, paged) {
                Err(e) if (partial || store.mem().is_some()) && spills(&e) => mp4::parse(&mut f, false, Some(store.src())).map_err(|_| e)?,
                r => r?,
            },
            Some(_) => (mkv::parse(&mut f)?, None),
            None if wav => (wav::parse(&mut f, partial)?, None), // STRIAIMPORTWAV (SR889): open_wav's door; STRIAWAVPARTIAL (SR9951): a partial open clamps the data chunk
            None => return Err(Error::UnknownFormat),
        };
        let file_len = f.len() as u64;
        drop(f);
        if let Some(tables) = tables {
            return Ok(Demuxer::open_paged(store, opts, parsed, tables)); // DEMUX-READ-TABLE (SR1476)
        }
        let Parsed { format, mut tracks, mut samples, declared_duration_ns, edits } = parsed;
        if partial {
            let len = file_len;
            for s in samples.iter_mut() {
                s.retain(|x| x.offset.checked_add(x.size as u64).is_some_and(|e| e <= len));
            }
        }
        for (i, t) in tracks.iter_mut().enumerate() {
            let s = &samples[i];
            t.sample_count = s.len() as u64;
            if let (Some(lo), Some(hi)) = (
                s.iter().map(|x| x.pts).min(),
                s.iter().map(|x| x.pts.saturating_add(x.duration as i64)).max(),
            ) {
                t.duration_ns = t.timebase.to_ns(hi.saturating_sub(lo)).max(0) as u64; // DEMUX-LYING (SR1422)
            }
        }
        let order = merge(&tracks, samples)?;
        for s in &order {
            let end = s.offset.checked_add(s.size as u64).ok_or(Error::Invalid("sample offset overflow"))?;
            if end > file_len {
                return Err(Error::Truncated);
            }
        }
        let decode_time = alloc::vec![if format == Format::Mp4 { DecodeTime::Stored } else { DecodeTime::Presentation }; tracks.len()];
        Ok(Demuxer { store, opts, index_ok: true, win: Vec::new(), format, tracks, order, pos: 0, declared_duration_ns, decode_time, edits, index: Vec::new(), lazy: None, paged: None })
    }

    pub fn format(&self) -> Format {
        self.format
    }
    /// MP4ONE (rmbp B464): the file's bytes back, for a caller that keeps the sample table's offsets and reads
    /// the payloads itself (`audio_core`'s MP4 path) — no second copy of the file.
    /// A shared file's bytes are copied once here (prefer [`Demuxer::bytes`]).
    /// DEMUX-READ-SPANS (SR1423): a memory open's only; an `_at` open holds no file and answers an empty `Vec`.
    pub fn into_data(self) -> Vec<u8> {
        match self.store {
            at::Store::Mem(d) => Arc::try_unwrap(d).unwrap_or_else(|a| (*a).clone()),
            at::Store::At(_) => Vec::new(),
        }
    }
    /// VPLAYAUDIO (rmbp B475): the file's bytes, shared (no copy) — the sample table's offsets index them.
    /// DEMUX-READ-SPANS (SR1423): a memory open's only; an `_at` open holds no file and answers an empty `Vec` (its
    /// callers read through [`Demuxer::read_sample`] / [`Demuxer::file_len`]).
    pub fn bytes(&self) -> Arc<Vec<u8>> {
        match &self.store {
            at::Store::Mem(d) => d.clone(),
            at::Store::At(_) => Arc::new(Vec::new()),
        }
    }
    /// VPLAYAUDIO (rmbp B475): a second cursor over the same bytes and tables (from the first packet). The picture
    /// job keeps the file; the sound job reads its own track through the share — one parse, no byte copy.
    pub fn share(&self) -> Demuxer {
        Demuxer {
            store: self.store.clone(),
            opts: self.opts,
            index_ok: self.index_ok,
            win: Vec::new(),
            format: self.format,
            tracks: self.tracks.clone(),
            order: self.order.clone(),
            pos: 0,
            declared_duration_ns: self.declared_duration_ns,
            decode_time: self.decode_time.clone(),
            edits: self.edits.clone(),
            index: self.index.clone(),
            lazy: self.lazy.clone().map(Lazy::shared),
            paged: self.paged.as_ref().map(|p| p.share()), // DEMUX-READ-TABLE (SR1476): the tables through an Arc, never a copy
        }
    }
    /// VPLAYAUDIO (rmbp B475): a sample's payload as a slice of the file (no copy; no `frame_prefix`).
    /// DEMUX-READ-SPANS (SR1423): a memory open's only; on an `_at` open it is empty: read through
    /// [`Demuxer::read_sample`].
    pub fn sample_data(&self, s: &Sample) -> &[u8] {
        let (o, n) = (s.offset as usize, s.size as usize);
        self.store.mem().and_then(|d| d.get(o..o.saturating_add(n))).unwrap_or(&[])
    }
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
    pub fn track_index(&self, id: u32) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }
    /// The first video track, the clock reference for seeking.
    pub fn video_track(&self) -> Option<&Track> {
        self.tracks.iter().find(|t| t.kind == TrackKind::Video)
    }
    pub fn audio_track(&self) -> Option<&Track> {
        self.tracks.iter().find(|t| t.kind == TrackKind::Audio)
    }
    /// The container's declared duration if it has one, else the longest track span.
    pub fn duration_ns(&self) -> u64 {
        match self.declared_duration_ns {
            Some(d) if d > 0 => d,
            _ => self.tracks.iter().map(|t| t.duration_ns).max().unwrap_or(0),
        }
    }
    pub fn declared_duration_ns(&self) -> Option<u64> {
        self.declared_duration_ns
    }
    /// EMPTY on a paged open ([`Demuxer::paged`]): read [`Demuxer::try_track_samples`] (DEMUX-READ-TABLE SR1477).
    /// Every sample, merged in decode order (metadata only).
    pub fn samples(&self) -> &[Sample] {
        &self.order
    }
    /// EMPTY on a paged open ([`Demuxer::paged`]): read [`Demuxer::try_track_samples`] (DEMUX-READ-TABLE SR1477).
    /// One track's samples in decode order.
    pub fn track_samples(&self, track_index: usize) -> impl Iterator<Item = &Sample> {
        self.order.iter().filter(move |s| s.track_index == track_index)
    }
    pub fn packet_at(&self, s: &Sample) -> Packet {
        let t = &self.tracks[s.track_index];
        let body = self.sample_data(s);
        let mut data = Vec::with_capacity(t.frame_prefix.len() + body.len());
        data.extend_from_slice(&t.frame_prefix);
        data.extend_from_slice(body);
        Packet { track: t.id, pts: s.pts, dts: s.dts, duration: s.duration, keyframe: s.keyframe, data, discard_ns: s.discard_ns }
    }
    /// DEMUX-READ-SPANS (SR1425): over a face's source a fault answers `None` WITHOUT moving the cursor (ask again, or
    /// read through [`Demuxer::try_next_packet`], which names the fault).
    pub fn next_packet(&mut self) -> Option<Packet> {
        self.try_next_packet().ok().flatten()
    }
    /// DEMUXSIZE (SR10608): an index open whose window no longer begins at the first span reads that span again at the next packet.
    pub fn rewind(&mut self) {
        self.sought();
        self.pos = 0;
        if let Some(lz) = self.lazy.as_mut().filter(|lz| lz.cut || lz.loaded.start > 0) {
            self.order.clear();
            (lz.loaded, lz.cut, lz.room, lz.rest, lz.refused) = (0..0, false, None, None, None);
        }
        self.paged_rewind(); // DEMUX-READ-TABLE (SR1476)
    }

    /// AETHERMEDIA2 (SR134): the cursor — the index into [`Demuxer::samples`] of the next packet.
    pub fn position(&self) -> usize {
        self.paged_position().unwrap_or(self.pos) // DEMUX-READ-TABLE (SR1476): a paged open's merged index
    }

    /// AETHERMEDIA2 (SR134): move the cursor (a player resuming in a rebuilt demuxer after an append).
    pub fn set_position(&mut self, pos: usize) {
        self.pos = pos.min(self.order.len());
        self.paged_set_position(pos); // DEMUX-READ-TABLE (SR1476)
    }

    /// AETHERMEDIA2 (SR134): a demuxer over coded frames already in hand (an MSE track buffer):
    /// `frames` pairs a track index with its frame; each track's frames are kept in decode order,
    /// times are nanoseconds (every track gets [`Timebase::NANOS`]), the payloads already carry any
    /// header-stripping prefix, and edit facts are dropped (the fragment parse applied them).
    pub fn from_frames<'a>(
        format: Format,
        mut tracks: Vec<Track>,
        frames: impl IntoIterator<Item = (usize, &'a fragment::CodedFrame)>,
        declared_duration_ns: Option<u64>,
    ) -> Demuxer {
        let mut data: Vec<u8> = Vec::new();
        let mut per: Vec<Vec<Sample>> = (0..tracks.len()).map(|_| Vec::new()).collect();
        for (ti, f) in frames {
            if ti >= tracks.len() {
                continue;
            }
            let offset = data.len() as u64;
            data.extend_from_slice(&f.data);
            per[ti].push(Sample {
                track_index: ti,
                offset,
                size: f.data.len() as u32,
                pts: f.pts_ns,
                dts: f.dts_ns,
                duration: f.duration_ns.max(0) as u64,
                keyframe: f.keyframe,
                discard_ns: f.discard_ns,
                depends: 0,
            });
        }
        for (i, t) in tracks.iter_mut().enumerate() {
            per[i].sort_by_key(|s| s.dts);
            t.timebase = Timebase::NANOS;
            t.frame_prefix.clear();
            t.edit = None;
            t.smpb = None;
            t.play_ns = None;
            t.trim_start_ns = 0;
            t.sample_count = per[i].len() as u64;
            let lo = per[i].iter().map(|x| x.pts).min();
            let hi = per[i].iter().map(|x| x.pts.saturating_add(x.duration as i64)).max();
            t.duration_ns = match (lo, hi) {
                (Some(lo), Some(hi)) => hi.saturating_sub(lo).max(0) as u64, // DEMUX-LYING (SR1422)
                _ => 0,
            };
        }
        let order = merge(&tracks, per).unwrap_or_default(); // DEMUXSIZE (SR10602): no memory for the order: a demuxer of no packets, never an abort
        let decode_time = alloc::vec![if format == Format::Mp4 { DecodeTime::Stored } else { DecodeTime::Presentation }; tracks.len()];
        let edits = alloc::vec![Vec::new(); tracks.len()];
        Demuxer { store: at::Store::Mem(Arc::new(data)), opts: at::mem_opts(), index_ok: true, win: Vec::new(), format, tracks, order, pos: 0, declared_duration_ns, decode_time, edits, index: Vec::new(), lazy: None, paged: None }
    }
    /// Seek to the last keyframe of the reference track (first video track, else track 0) whose
    /// presentation time is ≤ `target_ns` (the first keyframe if none is). Packets of every track
    /// are then yielded from that keyframe's decode time on. Returns the keyframe's pts in ns.
    pub fn seek(&mut self, target_ns: i64) -> Option<i64> {
        let ref_idx = self
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Video)
            .or(if self.tracks.is_empty() { None } else { Some(0) })?;
        self.seek_track(ref_idx, target_ns)
    }

    /// SEEKTABLE (rmbp-ledger B433): the same seek with any track as the reference — an audio track's samples
    /// are all sync samples (no `stss`), so this lands on the access unit whose presentation time is the last at
    /// or before `target_ns` (`stts` times, `stsc`+`stco`+`stsz` offsets). Returns that sample's pts in ns.
    pub fn seek_track(&mut self, ref_idx: usize, target_ns: i64) -> Option<i64> {
        if ref_idx >= self.tracks.len() {
            return None;
        }
        if self.paged.is_some() {
            return self.paged_seek(ref_idx, target_ns); // DEMUX-READ-TABLE (SR1476): the keyframe from memory, the merge state set
        }
        if self.lazy.is_some() {
            self.load_at(ref_idx, target_ns).ok()?; // DEMUXSEEK (SR200): the index jumps to the span
        }
        self.seek_in_hand(ref_idx, target_ns)
    }

    /// [`Demuxer::seek_track`] among the samples in hand.
    fn seek_in_hand(&mut self, ref_idx: usize, target_ns: i64) -> Option<i64> {
        let tb = self.tracks[ref_idx].timebase;
        let (i, p) = self.key_at_or_before(ref_idx, target_ns)?;
        let d = tb.to_ns(self.order[i].dts);
        // First index (any track) whose decode time reaches the keyframe's; the keyframe itself
        // is at or after it, so the reference track restarts exactly on its keyframe.
        let mut start = i;
        while start > 0 {
            let prev = &self.order[start - 1];
            if self.tracks[prev.track_index].timebase.to_ns(prev.dts) >= d && prev.track_index != ref_idx {
                start -= 1;
            } else {
                break;
            }
        }
        self.pos = start;
        Some(p)
    }

    /// NLEPROBE (SR195): THE keyframe search [`Demuxer::seek_track`] and the editor's reads share — the index into
    /// [`Demuxer::samples`] of the last keyframe of track `ref_idx` whose presentation time is <= `target_ns`
    /// (the first keyframe when none is), and that keyframe's pts in ns.
    fn key_at_or_before(&self, ref_idx: usize, target_ns: i64) -> Option<(usize, i64)> {
        let tb = self.tracks.get(ref_idx)?.timebase;
        let mut best: Option<(usize, i64)> = None;
        let mut first: Option<(usize, i64)> = None;
        for (i, s) in self.order.iter().enumerate() {
            if s.track_index != ref_idx || !s.keyframe {
                continue;
            }
            let p = tb.to_ns(s.pts);
            if first.is_none() {
                first = Some((i, p));
            }
            if p <= target_ns && best.is_none_or(|(_, bp)| p >= bp) {
                best = Some((i, p));
            }
        }
        best.or(first)
    }

    /// EMPTY on a paged open ([`Demuxer::paged`]): read [`Demuxer::keyframe_at_or_before`] (DEMUX-READ-TABLE SR1477).
    /// NLEPROBE (SR195), the editor's first read: SEEK-TO-KEYFRAME-BEFORE(t). The index into [`Demuxer::samples`]
    /// of the last keyframe of track `track_index` presented at or before `target_ns` (the first keyframe when t
    /// precedes them all), and its pts in ns. Does not move the playback cursor.
    pub fn keyframe_before(&self, track_index: usize, target_ns: i64) -> Option<(usize, i64)> {
        self.key_at_or_before(track_index, target_ns)
    }

    /// EMPTY on a paged open ([`Demuxer::paged`]): read [`Demuxer::try_samples_from`] (DEMUX-READ-TABLE SR1477).
    /// NLEPROBE (SR195), the editor's second read: READ-SAMPLES-FROM(t). Track `track_index`'s samples in decode
    /// order from [`Demuxer::keyframe_before`]'s keyframe to the end of the track; `preroll` marks a sample
    /// presented before `target_ns` (decode it, do not show it). Payloads through [`Demuxer::packet_at`] or
    /// [`Demuxer::sample_data`]. Empty when the track has no keyframe. Does not move the playback cursor.
    pub fn samples_from(&self, track_index: usize, target_ns: i64) -> impl Iterator<Item = SampleRead> + '_ {
        let start = self.key_at_or_before(track_index, target_ns).map_or(self.order.len(), |(i, _)| i);
        let tb = self.tracks.get(track_index).map_or(Timebase::NANOS, |t| t.timebase);
        let key = self.order.get(start).copied();
        let mut past_gop = false;
        self.order[start..].iter().enumerate().filter(move |(_, s)| s.track_index == track_index).map(move |(k, s)| {
            // DEMUXSEEK (SR200): LEADSKIP — leading pictures of the start key's GOP that cannot be decoded from it.
            if k > 0 && s.keyframe {
                past_gop = true;
            }
            let skip = match key {
                Some(key) if k > 0 && !past_gop => self.leading_skip(&key, s),
                _ => false,
            };
            SampleRead { sample: *s, preroll: tb.to_ns(s.pts) < target_ns, skip }
        })
    }
}

/// NLEPROBE (SR195): one sample of [`Demuxer::samples_from`] — `preroll` is true when it is presented before the
/// read's target (a reference the decoder needs, not a frame the editor shows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SampleRead {
    pub sample: Sample,
    pub preroll: bool,
    /// DEMUXSEEK (SR200): a leading picture of an open-GOP start key that cannot be decoded from this start (the
    /// LEADSKIP rule, [`Demuxer::samples_from`]): do not decode it.
    pub skip: bool,
}

/// k-way merge of per-track decode-order tables by decode time in ns. Each track's own order is
/// preserved exactly (a merge never reorders within a track).
/// DEMUXSIZE (SR10602): the next sample of each track in a heap (a tie takes the lower track, as before): samples times the
/// log of the tracks, not samples times tracks; the order's memory asked for fallibly.
fn merge(tracks: &[Track], per: Vec<Vec<Sample>>) -> Result<Vec<Sample>, Error> {
    use core::cmp::Reverse;
    let mut out = Vec::new();
    out.try_reserve_exact(per.iter().map(|v| v.len()).sum()).map_err(|_| NO_ROOM)?;
    let mut idx = alloc::vec![0usize; per.len()];
    let key = |t: usize, i: usize| per[t].get(i).map(|s| Reverse((tracks[t].timebase.to_ns(s.dts), t)));
    let mut heap: alloc::collections::BinaryHeap<_> = (0..per.len()).filter_map(|t| key(t, 0)).collect();
    while let Some(Reverse((_, t))) = heap.pop() {
        out.push(per[t][idx[t]]);
        idx[t] += 1;
        heap.extend(key(t, idx[t]));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------
// DEMUXSEEK (LEDGER SR200): decode times derived from the codec's reorder depth, the open by the file's own index,
// the edit list, and the leading pictures an open-GOP start cannot decode.
// ---------------------------------------------------------------------------------------------------

/// DEMUXSEEK (SR200): where a track's decode times come from.
///
/// MP4 stores them (`stts` / `trun`): `Stored`. Matroska stores none — blocks are in decode order and carry their
/// presentation time — so a Matroska track starts as `Presentation` (dts = pts, its composition offsets are 0 and carry no
/// reorder fact) until the caller hands [`Demuxer::derive_dts`] the codec's reorder depth: `Derived(depth)`. The depth is the
/// codec core's number, injected by the caller (this crate links no decoder): `h264_core::ps::avcc_reorder_depth` (the SPS
/// VUI `max_num_reorder_frames`, else the H.264 E.2.1 inference) and `av1_core::image::av1c_reorder_depth` (0: one temporal
/// unit is one shown frame). A VP9 track has no accessor and stays `Presentation` — exact for VP9, whose superframe packs a
/// hidden frame with its shown one so every packet is presented in decode order — and an HEVC track stays `Presentation`
/// until an HEVC core reads `sps_max_num_reorder_pics` (the gap DEMUXSEEK-WIRE / DEMUXSEEK-HEVCDTS name in handlers.md §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeTime {
    Stored,
    Derived(u32),
    Presentation,
}

/// DEMUXSEEK (SR200): one entry of a file's seek index — a sync sample's presentation time and the file offset of the
/// Matroska Cluster (a Cues CuePoint) or the MP4 `moof` (a `sidx` reference, a `tfra` entry) that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexPoint {
    pub track_index: usize,
    pub pts_ns: i64,
    pub pos: u64,
}

/// DEMUXSEEK (SR200): one entry of an MP4 edit list (ISO/IEC 14496-12 §8.6.6), every entry kept — the segment list an editor
/// cuts by. Playback's pts still follow the first media edit alone ([`Track::edit`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditSegment {
    /// Where the segment starts on the movie timeline, ns (the sum of the segments before it).
    pub start_ns: i64,
    pub duration_ns: u64,
    /// The first presented media time in the track's ticks on the same axis as [`Sample::pts`] (the file's `media_time` less
    /// the shift the first media edit applied); `None` for an empty edit (`media_time == -1`).
    pub media_pts: Option<i64>,
    /// `media_rate` as 16.16: 0x10000 = normal speed, 0 = a dwell (the frame at `media_pts` held for the duration).
    pub rate: i32,
}

/// What a format's index open hands back: the headers' tracks (no samples), the index and the spans to read.
pub(crate) struct IndexedOpen {
    pub parsed: Parsed,
    pub index: Vec<IndexPoint>,
    /// `[start, end)` file ranges in file order, each a run of Clusters / moofs beginning at an index position.
    pub spans: Vec<(u64, u64)>,
    pub reader: SpanReader,
    /// DEMUX-MKV-NOCUES (SR1474): a cue-less open's validated Clusters (by position; `spans` mirrors them); empty else.
    pub visits: Vec<mkv::Visit>,
    /// SR1474: the end of the last Cluster when Info states no Duration (a cue-less open's scan).
    pub scanned_ns: Option<u64>,
}

#[derive(Clone)]
pub(crate) enum SpanReader {
    Mkv(mkv::Spans),
    Mp4(mp4::Spans),
}

/// An [`Demuxer::open_indexed`] open's spans and which of them `order` holds.
#[derive(Clone)]
struct Lazy {
    spans: Vec<(u64, u64)>,
    loaded: core::ops::Range<usize>,
    reader: SpanReader,
    /// DEMUX-MKV-NOCUES (SR1474): a cue-less open's Clusters visited so far, by position (`spans[k]` is `visits[k]`'s
    /// `(pos, end)`; an unknown end is `u64::MAX` until parsed); empty for an open by Cues / sidx / mfra.
    visits: Vec<mkv::Visit>,
    /// NOCUES-VISITED (LEDGER SR1534): a cue-less open's walked prefix ([`walk`]); empty until walked.
    walk: walk::Record,
    /// DEMUXSIZE (SR10608): what the loaded window may still take: one room from its first span to its last, whatever the spans
    /// overlap; a window that replaces it starts a new one.
    room: Option<Room>,
    /// DEMUXSIZE (SR10602): what the last loaded span still holds as runs: `order` takes it [`REFILL`] samples at a time.
    rest: Option<table_at::Paged>,
    /// DEMUXSIZE (SR10608): the limit that ended this window: said at every ask, its work not done again.
    refused: Option<Error>,
    /// DEMUXSIZE (SR10608): the window begins past its first span's first sample.
    cut: bool,
    /// DEMUXSIZE (SR10603): the Cluster read last, and when the film ends there (ns).
    ended: Option<(u64, i64)>,
    /// DEMUXSIZE (SR10603): where each track begins, once it was asked; one record for every share of the open.
    firsts: Arc<Vec<AtomicI64>>,
}

impl Lazy {
    /// For another reader: the damage it goes past is its own ([`mkv::Damage::here`]).
    fn shared(mut self) -> Lazy {
        if let SpanReader::Mkv(mkv::Spans { probe: Some(p), .. }) = &mut self.reader {
            p.hurt = p.hurt.share();
        }
        self
    }
    /// The damage record of a by-Cluster open.
    fn hurt(&self) -> Option<&mkv::Damage> {
        match &self.reader {
            SpanReader::Mkv(sp) => sp.probe.as_ref().filter(|p| p.trust).map(|p| &p.hurt),
            _ => None,
        }
    }
}

/// DEMUXSIZE (SR10602): one span read: its samples per track, or (more than [`EXPAND_MAX`] of a stated size) their runs.
pub(crate) enum Loaded {
    Samples(Vec<Vec<Sample>>),
    Runs(Vec<table_at::TableAt>),
}

/// The samples taken out of a span's runs at a time.
const REFILL: usize = 1 << 16;

/// A limit of this crate, not damage: the stream does not end there without a word.
fn limit(e: &Error) -> bool {
    matches!(e, Error::TooBig { .. } | Error::Unsupported(_))
}

impl Demuxer {
    /// DEMUXSEEK (SR200): derive each Matroska/WebM video track's decode times from the codec's reorder depth, which
    /// `depth_of` returns (see [`DecodeTime`]). With depth d the presentation times sorted ascending give
    /// `dts[i] = sorted[i - d]` (the first d extrapolated back by the smallest frame step): at least i-d+1 of the first i+1
    /// decoded frames are presented no later than frame i, so dts <= pts and dts strictly increases. A depth the samples
    /// contradict (some dts would pass its pts) is refused and the track stays `Presentation`. Call it right after open: the
    /// table is re-merged and the cursor goes to the start. Returns how many tracks were derived. MP4 is left untouched.
    pub fn derive_dts(&mut self, depth_of: impl Fn(&Track) -> Option<u32>) -> usize {
        if self.format == Format::Mp4 {
            return 0;
        }
        let mut per: Vec<Vec<Sample>> = alloc::vec![Vec::new(); self.tracks.len()];
        for s in &self.order {
            if put(&mut per[s.track_index], *s).is_err() {
                return 0; // DEMUXSIZE (SR10602): one pass over the order (it was one per track), and no memory changes nothing
            }
        }
        let mut derived = Vec::new();
        for (ti, t) in self.tracks.iter().enumerate() {
            if t.kind != TrackKind::Video || self.decode_time[ti] != DecodeTime::Presentation {
                continue;
            }
            let Some(d) = depth_of(t) else { continue };
            if mkv::derive_dts(&mut per[ti], d) {
                derived.push((ti, d));
            }
        }
        if !derived.is_empty() {
            let Ok(order) = merge(&self.tracks, per) else { return 0 };
            self.order = order;
            self.pos = 0;
        }
        for &(ti, d) in &derived {
            self.decode_time[ti] = DecodeTime::Derived(d);
        }
        derived.len()
    }

    /// DEMUXSEEK (SR200): open a file by its own seek index — Matroska Cues (found before the first Cluster or through the
    /// SeekHead), MP4 `sidx` or `mfra` — reading the headers and the index only: no Cluster or fragment is walked, and the
    /// sample table starts empty. [`Demuxer::load_at`] reads the span that holds a time ([`Demuxer::seek_track`] calls it),
    /// and [`Demuxer::next_packet`] reads the next span at the end of the loaded window. Track `sample_count` is 0 (unknown)
    /// and `duration_ns` the declared duration. [`Demuxer::samples`], the editor's reads and [`Demuxer::survey`] see the
    /// loaded window; an editor holds its own [`Demuxer::share`]. A file with no usable index (none, a position that is not a
    /// Cluster / moof, a hierarchical `sidx`, a progressive MP4) opens exactly as [`Demuxer::open`].
    pub fn open_indexed(data: Vec<u8>) -> Result<Demuxer, Error> {
        Demuxer::open_indexed_store(at::Store::Mem(Arc::new(data)), at::mem_opts()) // DEMUX-READ-SPANS (SR1423)
    }

    /// DEMUX-READ-SPANS (SR1423): THE index open, over either store. A read fault refuses the open (it is never "no
    /// index"); any other refusal of the index opens the file whole, as before.
    fn open_indexed_store(store: at::Store, opts: OpenOptions) -> Result<Demuxer, Error> {
        let meter = match &store {
            at::Store::At(s) if opts.by_cluster => Some(Arc::new(at::Meter::new(s.clone(), opts.open_read))),
            _ => None,
        };
        let mut f = match &meter {
            Some(m) => at::Fetch::metered(m, &opts)?,
            None => at::Fetch::source(store.src(), &opts)?,
        };
        let kind = probe(f.get(0, f.len().min(8))?);
        let io = match kind {
            Some(Format::Mp4) => mp4::parse_index(&mut f),
            Some(_) => mkv::parse_index(&mut f, &opts),
            None => return Err(Error::UnknownFormat),
        };
        drop(f);
        let io = match io {
            Err(e) if at::past_limit(&e) => return Err(Error::TooBig { what: "tables before the first Cluster", asked: store.src().len() as u64, cap: opts.open_read }),
            Err(e @ Error::Read(_)) => return Err(e),
            Err(e) if opts.by_cluster && kind != Some(Format::Mp4) && store.src().len() > opts.whole_max => return Err(e),
            r => r.ok().flatten(),
        };
        let Some(IndexedOpen { parsed, index, spans, reader, visits, scanned_ns }) = io else {
            if opts.by_cluster && kind != Some(Format::Mp4) && store.src().len() > opts.whole_max {
                return Err(Error::Invalid("no Cluster can be read"));
            }
            return Demuxer::open_store(store, opts, false, false);
        };
        let Parsed { format, mut tracks, declared_duration_ns, edits, .. } = parsed;
        for t in tracks.iter_mut() {
            t.sample_count = 0;
            t.duration_ns = declared_duration_ns.or(scanned_ns).unwrap_or(0); // SR1474: a cue-less open's scanned end
        }
        let decode_time = alloc::vec![if format == Format::Mp4 { DecodeTime::Stored } else { DecodeTime::Presentation }; tracks.len()];
        let firsts = Arc::new(tracks.iter().map(|_| AtomicI64::new(NOT_ASKED)).collect());
        let mut d = Demuxer {
            store,
            opts,
            index_ok: true, win: Vec::new(),
            format,
            tracks,
            order: Vec::new(),
            pos: 0,
            declared_duration_ns,
            decode_time,
            edits,
            index,
            lazy: Some(Lazy { spans, loaded: 0..0, reader, visits, walk: Default::default(), room: None, rest: None, refused: None, cut: false, ended: None, firsts }),
            paged: None,
        };
        if let (true, Some(m)) = (d.by_cluster(), &meter) {
            let whole = core::mem::replace(&mut d.store, at::Store::At(m.clone()));
            let r = d.begin();
            d.store = whole;
            r?;
        }
        Ok(d)
    }

    /// DEMUXSEEK (SR200): true when this Demuxer was opened by its index ([`Demuxer::open_indexed`] found one).
    pub fn indexed(&self) -> bool {
        self.lazy.is_some()
    }

    /// DEMUXSEEK (SR200): the seek index read at an [`Demuxer::open_indexed`] open (empty on a full open).
    pub fn index(&self) -> &[IndexPoint] {
        &self.index
    }

    /// DEMUXSEEK (SR200): each track's edit list ([`EditSegment`]); empty for Matroska and for a file without `elst`.
    pub fn edit_list(&self, track_index: usize) -> &[EditSegment] {
        self.edits.get(track_index).map_or(&[], |e| e.as_slice())
    }

    /// DEMUXSEEK (SR200): on an indexed open, read the span holding the reference track's last index point at or before
    /// `target_ns` (any track's points when `track_index` has none; the first span when no point is that early) into the
    /// sample table, replacing the loaded window, and put the cursor at its start. A full open is left as it is.
    pub fn load_at(&mut self, track_index: usize, target_ns: i64) -> Result<(), Error> {
        let Some(lz) = self.lazy.as_ref() else { return Ok(()) };
        if !lz.visits.is_empty() {
            return self.load_at_probed(track_index, target_ns, u64::MAX).map(drop).inspect_err(|e| self.note_span_error(e)); // SR1475
        }
        let own = self.index.iter().any(|x| x.track_index == track_index);
        let best = self
            .index
            .iter()
            .filter(|x| (!own || x.track_index == track_index) && x.pts_ns <= target_ns)
            .max_by_key(|x| (x.pts_ns, core::cmp::Reverse(x.pos)));
        let k = best.map_or(0, |x| lz.spans.partition_point(|s| s.0 <= x.pos).saturating_sub(1));
        if k >= lz.spans.len() {
            return Ok(());
        }
        let mut room = self.fresh_room();
        let read = self.read_span(k, &mut room).inspect_err(|e| self.note_span_error(e))?;
        let (order, rest) = match read {
            Loaded::Samples(per) => (merge(&self.tracks, per)?, None),
            Loaded::Runs(t) => {
                // DEMUXSIZE (SR10602): the window begins at the keyframe a seek to `target_ns` asks for
                let mut pg = table_at::Paged::new(t, self.opts.page_cache);
                pg.seek(&self.tracks, self.store.src(), track_index, target_ns);
                (Vec::new(), Some(pg))
            }
        };
        self.order = order;
        self.pos = 0;
        if let Some(lz) = self.lazy.as_mut() {
            lz.loaded = k..k + 1;
            lz.cut = rest.is_some();
            lz.room = Some(room);
            lz.rest = rest;
            lz.refused = None;
        }
        self.refill()
    }

    /// DEMUXSIZE (SR10602): the next samples of the span held as runs, onto the window's end.
    fn refill(&mut self) -> Result<(), Error> {
        let Some(pg) = self.lazy.as_mut().and_then(|lz| lz.rest.as_mut()) else { return Ok(()) };
        grow(&mut self.order, REFILL)?;
        for _ in 0..REFILL {
            let Some(s) = pg.pick(&self.tracks, self.store.src())? else {
                if let Some(lz) = self.lazy.as_mut() {
                    lz.rest = None;
                }
                break;
            };
            self.order.push(s);
            pg.step(s.track_index, self.store.src());
        }
        Ok(())
    }

    /// DEMUXSIZE (SR10608): before `more` samples join a window that is played out: past [`OpenOptions::window_max`] it starts again at span `k`.
    fn let_go(&mut self, more: usize, k: usize) {
        if self.pos >= self.order.len() && self.order.len().saturating_add(more) > self.opts.window_max as usize {
            self.order.clear();
            self.pos = 0;
            if let Some(lz) = self.lazy.as_mut() {
                (lz.loaded, lz.cut) = (k..k, true);
            }
        }
    }

    /// The span after the window will not read: damage ends the stream; a limit is said, now and at every later ask.
    fn end_window(&mut self, e: Error) -> Result<bool, Error> {
        self.note_span_error(&e);
        let Some(lz) = self.lazy.as_mut() else { return Ok(false) };
        if limit(&e) {
            lz.refused = Some(e.clone());
            return Err(e);
        }
        if lz.visits.is_empty() {
            lz.loaded.end = lz.spans.len();
        }
        Ok(false)
    }

    /// The next span after the loaded window, appended (an indexed open's `next_packet`).
    /// DEMUX-READ-SPANS (SR1425): `Err` only for a read fault (the stream does not end: the next ask reads again).
    /// Whether one was: a span of no sample is one too.
    fn load_next(&mut self) -> Result<bool, Error> {
        let Some(lz) = self.lazy.as_ref() else { return Ok(false) };
        if let Some(e) = &lz.refused {
            return Err(e.clone());
        }
        if !lz.visits.is_empty() {
            self.thin();
            return self.load_next_probed(); // SR1474
        }
        let (k, spans, held_as_runs) = (lz.loaded.end, lz.spans.len(), lz.rest.is_some());
        if held_as_runs {
            let held = self.order.len();
            self.let_go(REFILL, k - 1);
            if let Some(lz) = self.lazy.as_mut() {
                lz.loaded.end = k;
            }
            let from = self.order.len().min(held);
            self.refill()?;
            if self.order.len() > from {
                return Ok(true);
            }
        }
        if k >= spans {
            return Ok(false);
        }
        let mut room = self.window_room();
        let read = self.read_span(k, &mut room);
        self.keep_room(room);
        let read = match read {
            Ok(r) => r,
            Err(e @ Error::Read(_)) => return Err(e), // DEMUX-READ-SPANS (SR1423): a fault never ends the stream
            Err(e) => return self.end_window(e),
        };
        let (more, rest) = match read {
            Loaded::Samples(per) => (merge(&self.tracks, per)?, None),
            Loaded::Runs(t) => (Vec::new(), Some(table_at::Paged::new(t, self.opts.page_cache))),
        };
        self.let_go(if rest.is_some() { REFILL } else { more.len() }, k);
        grow(&mut self.order, more.len())?;
        self.order.extend(more);
        if let Some(lz) = self.lazy.as_mut() {
            lz.loaded = if lz.loaded.is_empty() { k..k + 1 } else { lz.loaded.start..k + 1 };
            lz.rest = rest;
        }
        self.refill().map(|()| true)
    }

    /// One span's samples per track, through the format's own Cluster / moof reader; a `Derived` track's dts derived over
    /// the span (a span begins at an index position, a sync sample).
    fn read_span(&self, k: usize, room: &mut Room) -> Result<Loaded, Error> {
        let lz = self.lazy.as_ref().ok_or(Error::Invalid("not an indexed open"))?;
        let (from, to) = lz.spans[k];
        let last = k + 1 == lz.spans.len();
        let mut per = match &lz.reader {
            SpanReader::Mkv(sp) => mkv::load_span(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, from as usize, to as usize, last, room)?,
            SpanReader::Mp4(sp) => match mp4::load_span(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, from as usize, to as usize, room)? {
                Loaded::Samples(per) => per,
                r => return Ok(r),
            },
        };
        self.finish_span(&mut per)?;
        Ok(Loaded::Samples(per))
    }

    /// Track `ti`'s first sample in the first span; the window does not move.
    fn first_of_span(&self, ti: usize) -> Result<Option<Sample>, Error> {
        if let Some((SpanReader::Mkv(sp), v)) = self.lazy.as_ref().and_then(|lz| Some((&lz.reader, lz.visits.first()?))) {
            // DEMUXSIZE (SR10603): one Cluster: its end may not be known, and the span then has none
            let mut room = self.fresh_room();
            let per = match &self.store {
                // as much as a first search reads
                at::Store::At(s) if self.opts.by_cluster => {
                    let m = at::Meter::new(s.clone(), FIRST_READ / 2);
                    at::Fetch::metered(&m, &self.opts)?.within(|f| mkv::load_cluster(f, sp, v.pos as usize, &mut room, None))?.unwrap_or_default().0
                }
                _ => mkv::load_cluster(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, v.pos as usize, &mut room, None)?.0,
            };
            return Ok(per.get(ti).and_then(|v| v.first()).map(|s| Sample { track_index: ti, ..*s }));
        }
        Ok(match self.read_span(0, &mut self.fresh_room())? {
            Loaded::Samples(per) => per.get(ti).and_then(|v| v.first()).copied(),
            Loaded::Runs(t) => t.get(ti).and_then(|t| t.first()),
        }.map(|s| Sample { track_index: ti, ..s }))
    }

    /// DEMUXSIZE (SR10608): a new window's room; the loaded window's own (a new one before the first span); and that one put back.
    fn fresh_room(&self) -> Room {
        Room::over(usize::try_from(self.store.src().len()).unwrap_or(usize::MAX), self.opts.run_max, false)
    }
    fn window_room(&mut self) -> Room {
        let kept = self.lazy.as_mut().and_then(|lz| if lz.loaded.is_empty() { None } else { lz.room.take() });
        kept.unwrap_or_else(|| self.fresh_room())
    }
    fn keep_room(&mut self, room: Room) {
        if let Some(lz) = self.lazy.as_mut() {
            lz.room = Some(room);
        }
    }

    /// A loaded span's decode times derived (Matroska) and every sample inside the file.
    fn finish_span(&self, per: &mut [Vec<Sample>]) -> Result<(), Error> {
        for (ti, v) in per.iter_mut().enumerate() {
            if let Some(DecodeTime::Derived(d)) = self.decode_time.get(ti) {
                mkv::derive_dts(v, *d);
            }
            for s in v.iter() {
                let end = s.offset.checked_add(s.size as u64).ok_or(Error::Invalid("sample offset overflow"))?;
                if end > self.store.src().len() {
                    return Err(Error::Truncated);
                }
            }
        }
        Ok(())
    }

    /// DEMUXSEEK (SR200), the LEADSKIP rule for [`Demuxer::samples_from`]: `s` follows the start `key` in decode order inside
    /// its GOP. It is a leading picture when presented before the key; a leading picture is skipped when
    /// (1) its sample flags say `is_leading` 1 (a dependency before the key: undecodable from here; 3 = decodable, 2 = not
    /// leading: kept), else (2) for HEVC its first NAL's `nal_unit_type` is RASL_N / RASL_R (8 / 9; RADL_N / RADL_R 6 / 7 are
    /// kept), else (3) always — an IDR has no leading pictures (H.264 8.2.1, HEVC IDR_N_LP), so a picture decoded after the
    /// key and presented before it follows an open-GOP I and references the GOP before it.
    fn leading_skip(&self, key: &Sample, s: &Sample) -> bool {
        if s.pts >= key.pts {
            return false;
        }
        match s.depends >> 6 {
            1 => return true,
            2 | 3 => return false,
            _ => {}
        }
        if let Some(t) = self.tracks.get(s.track_index) {
            if t.codec == Codec::Hevc {
                if let Some(ty) = self.hevc_nal_type(t, s) {
                    match ty {
                        8 | 9 => return true,
                        6 | 7 => return false,
                        _ => {}
                    }
                }
            }
        }
        true
    }

    /// The first NAL's `nal_unit_type` of an HEVC sample (length size from `hvcC` byte 21, ISO/IEC 14496-15 §8.3.3.1).
    fn hevc_nal_type(&self, t: &Track, s: &Sample) -> Option<u8> {
        let len = (*t.config.get(21)? & 3) as usize + 1;
        if let Some(d) = self.store.mem() {
            let b = *d.get(s.offset as usize..)?.get(..s.size as usize)?.get(len)?;
            return Some((b >> 1) & 0x3F);
        }
        // DEMUX-READ-SPANS (SR1425): the NAL header byte read through the source; a fault answers None (LEADSKIP's rule 3)
        let mut b = [0u8; 1];
        (len < s.size as usize).then_some(())?;
        at::read_exact(self.store.src(), s.offset.checked_add(len as u64)?, &mut b).ok()?;
        Some((b[0] >> 1) & 0x3F)
    }
}

// AV1INBANDCOLOUR (LEDGER SR366): a track's first sample, read at open by `Demuxer::fill_colour` (an AV1 track whose av1C has
// no configOBUs states its colour in the first temporal unit's sequence header).
impl Demuxer {
    /// EMPTY on a paged open ([`Demuxer::paged`]): read [`Demuxer::sample`] and [`Demuxer::read_sample`] (DEMUX-READ-TABLE SR1477).
    /// AV1INBANDCOLOUR (SR366): the track's first sample in decode order as a slice of the file (no copy, no `frame_prefix`,
    /// as [`Demuxer::sample_data`]): from the loaded table, else, on an indexed open whose window holds none of it, from the
    /// first span read through `read_span` — the window and the cursor do not move. `None` when the track has no sample there.
    /// DEMUX-READ-SPANS (SR1425): a memory open's only (a borrow of the file); an `_at` open answers `None`: read through
    /// [`Demuxer::read_sample`] ([`Demuxer::try_fill_colour`] does).
    /// DEMUXSIZE (SR10602): bytes in hand whose table is too big to expand are paged: read there too.
    pub fn first_sample(&self, track_index: usize) -> Option<&[u8]> {
        if self.paged() && self.in_memory() {
            let s = self.sample(track_index, 0).ok()??;
            return Some(self.sample_data(&s)).filter(|b| !b.is_empty());
        }
        let s = match self.order.iter().find(|s| s.track_index == track_index) {
            Some(s) => *s,
            None if self.lazy.is_some() => self.first_of_span(track_index).ok()??,
            None => return None,
        };
        Some(self.sample_data(&s)).filter(|b| !b.is_empty())
    }
}

// ---- DEMUX-LYING (LEDGER SR1422): the sample table's ceiling (named tail block) ----

/// DEMUX-LYING (SR1422): the most samples one table may hold, so that a count the file states (an `stsz` with one size
/// for every sample, a `trun` with no per-sample field, a fixed-laced block of empty frames) cannot ask for gigabytes
/// that no byte of the file backs: 1 GiB of [`Sample`]s (19,173,961 at 56 B; a 2-hour film holds 517,500).
pub const TABLE_MAX: usize = (1 << 30) / core::mem::size_of::<Sample>();

/// DEMUX-LYING (SR1422): room for `more` samples in a table that holds `have`, else the refusal by name.
pub(crate) fn table_room(have: usize, more: usize) -> Result<(), Error> {
    match have.checked_add(more) {
        Some(n) if n <= TABLE_MAX => Ok(()),
        _ => Err(Error::Unsupported("a sample table larger than 1 GiB")),
    }
}

// ---- DEMUX-READ-SPANS (LEDGER SR1423): the opens over a face's source (named tail block) ----

impl Demuxer {
    /// DEMUX-READ-SPANS (SR1423): [`Demuxer::open`] over a face's source: the file is read through a bounded window and
    /// never held whole. `opts` bounds an element read whole ([`OpenOptions::head_max`]).
    pub fn open_at(src: Arc<dyn ReadAt>, opts: OpenOptions) -> Result<Demuxer, Error> {
        Demuxer::open_store(at::Store::At(src), opts, false, false)
    }
    /// DEMUX-READ-SPANS (SR1423): [`Demuxer::open_partial`] over a face's source.
    pub fn open_partial_at(src: Arc<dyn ReadAt>, opts: OpenOptions) -> Result<Demuxer, Error> {
        Demuxer::open_store(at::Store::At(src), opts, true, false)
    }
    /// DEMUX-READ-SPANS (SR1423): [`Demuxer::open_indexed`] over a face's source, by the LAZY index rule: the open reads
    /// the headers, the index, and the first and last positions' moofs (Cues: Clusters), never one header per
    /// fragment; every other position is checked when its span loads, and a position that is not where the index says
    /// refuses that load by name (then [`Demuxer::index_trusted`] is false: the caller may reopen whole with
    /// [`Demuxer::open_at`], which walks every top-level box of the file).
    pub fn open_indexed_at(src: Arc<dyn ReadAt>, opts: OpenOptions) -> Result<Demuxer, Error> {
        Demuxer::open_indexed_store(at::Store::At(src), opts)
    }
    /// DEMUX-READ-SPANS (SR1423): the file's length in bytes (the store's; an `_at` open's is fixed at open).
    pub fn file_len(&self) -> u64 {
        self.store.src().len()
    }
    /// DEMUX-READ-SPANS (SR1423): which open file this demuxer reads (every [`Demuxer::share`] answers the same).
    pub fn source_key(&self) -> usize {
        self.store.key()
    }
    /// DEMUX-READ-SPANS (SR1423): false once a span load found an index position that does not hold what the index says
    /// (an `_at` open checks positions lazily). The index is then not to be trusted: reopen whole.
    pub fn index_trusted(&self) -> bool {
        self.index_ok
    }
    fn note_span_error(&mut self, e: &Error) {
        if matches!(e, Error::Invalid(m) if *m == mp4::NOT_A_MOOF || *m == table_at::PAST || *m == mkv::NOT_A_CLUSTER || *m == mkv::CLUSTERS_OUT_OF_ORDER) {
            self.index_ok = false;
        }
    }
}

// ---- DEMUX-MKV-NOCUES (LEDGER SR1474 / SR1475): a cue-less open's window (named tail block) ----

impl Demuxer {
    /// SR1474: the visit list gains `v` (kept by position, `spans` mirrored, the loaded window's indices kept); its index.
    fn add_visit(&mut self, v: mkv::Visit) -> usize {
        let Some(lz) = self.lazy.as_mut() else { return 0 };
        match lz.visits.binary_search_by_key(&v.pos, |x| x.pos) {
            Ok(i) => {
                if let (None, Some(e)) = (lz.visits[i].end, v.end) {
                    lz.visits[i].end = Some(e);
                    lz.spans[i].1 = e;
                }
                i
            }
            Err(i) => {
                lz.visits.insert(i, v);
                lz.spans.insert(i, (v.pos, v.end.unwrap_or(u64::MAX)));
                if !lz.loaded.is_empty() && i <= lz.loaded.start {
                    lz.loaded = lz.loaded.start + 1..lz.loaded.end + 1;
                } else if i < lz.loaded.end {
                    lz.loaded.end += 1;
                }
                i
            }
        }
    }

    /// DEMUXSIZE (SR10603): the visit list gains all of `found` in one merge ([`Demuxer::add_visit`] moves the lists once per
    /// Cluster). At most [`mkv::VISITS_MAX`] are kept.
    fn add_visits(&mut self, mut found: Vec<mkv::Visit>) -> Result<(), Error> {
        found.sort_by_key(|v| v.pos);
        let Some(lz) = self.lazy.as_mut() else { return Ok(()) };
        if found.len() <= 4 {
            for v in found {
                self.add_visit(v);
            }
            return Ok(());
        }
        let n = lz.visits.len().saturating_add(found.len());
        if n > mkv::VISITS_MAX {
            return Err(Error::TooBig { what: "count of Clusters", asked: n as u64, cap: mkv::VISITS_MAX as u64 });
        }
        let (mut visits, mut spans) = (Vec::new(), Vec::new());
        grow(&mut visits, n)?;
        grow(&mut spans, n)?;
        let (mut old, mut new) = (lz.visits.iter().copied().peekable(), found.into_iter().peekable());
        let (at, len) = (lz.visits.get(lz.loaded.start).map(|v| v.pos), lz.loaded.len());
        loop {
            let mut v = match (old.peek(), new.peek()) {
                (Some(a), Some(b)) if b.pos < a.pos => new.next(),
                (None, _) => new.next(),
                _ => old.next(),
            };
            let Some(x) = v.as_mut() else { break };
            while let Some(y) = new.next_if(|y| y.pos == x.pos) {
                x.end = x.end.or(y.end);
            }
            spans.push((x.pos, x.end.unwrap_or(u64::MAX)));
            visits.push(*x);
        }
        if let (Some(at), true) = (at, len > 0) {
            let i = visits.partition_point(|v: &mkv::Visit| v.pos < at);
            lz.loaded = i..i + len;
        }
        (lz.visits, lz.spans) = (visits, spans);
        Ok(())
    }

    /// DEMUXSIZE (SR10603): a by-Cluster open remembers at most [`VISITS_KEPT`] Clusters: past it every second one is forgotten (the
    /// first, the last and the window's stay), so what is known stays spread over the film.
    fn thin(&mut self) {
        let Some(lz) = self.lazy.as_mut().filter(|lz| self.opts.by_cluster && lz.visits.len() > VISITS_KEPT) else { return };
        let (last, w) = (lz.visits.len() - 1, lz.loaded.clone());
        let stays = |i: usize| i.is_multiple_of(2) || i == last || i + 1 >= w.start && i <= w.end;
        let before = |to: usize| (0..to).filter(|&i| stays(i)).count();
        lz.loaded = before(w.start)..before(w.end);
        let mut i = 0..;
        lz.visits.retain(|_| i.next().is_some_and(stays));
        let mut i = 0..;
        lz.spans.retain(|_| i.next().is_some_and(stays));
    }

    /// DEMUXSIZE (SR10603): the damage passed over (by Cluster it does not end the film) by this demuxer or any [`Demuxer::share`]
    /// of it, at the open too. `None`: another kind of open, where damage is an error or ends the stream.
    pub fn damage(&self) -> Option<mkv::Damage> {
        self.lazy.as_ref()?.hurt().cloned()
    }
    /// The cursor hands out the bytes at `pos` (`None`: the end), or (`sought`) was moved.
    pub(crate) fn went(&self, pos: Option<u64>) {
        self.lazy.iter().filter_map(Lazy::hurt).for_each(|h| h.goes_by(pos));
    }
    fn sought(&self) {
        self.lazy.iter().filter_map(Lazy::hurt).for_each(mkv::Damage::sought);
    }

    /// SR1474: visited Cluster `k` read into samples (its end recorded), checked as any span is.
    /// `before`: when the film before it ended (ns), if that is known.
    fn read_cluster(&mut self, k: usize, room: &mut Room, before: Option<i64>) -> Result<Vec<Vec<Sample>>, Error> {
        let lz = self.lazy.as_ref().ok_or(Error::Invalid("not an indexed open"))?;
        let SpanReader::Mkv(sp) = &lz.reader else { return Err(Error::Invalid("not a cue-less open")) };
        let pos = lz.spans.get(k).ok_or(Error::Invalid(mkv::NOT_A_CLUSTER))?.0;
        let (mut per, end, ts) = mkv::load_cluster(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, pos as usize, room, before)?;
        self.finish_span(&mut per)?;
        if let Some(lz) = self.lazy.as_mut() {
            if self.opts.by_cluster {
                lz.ended = mkv::ended(&per).or(before).map(|t| (pos, t));
                lz.visits[k].ts = ts.unwrap_or(lz.visits[k].ts);
            }
            lz.spans[k].1 = end;
            lz.visits[k].end = Some(end);
            if self.opts.by_cluster {
                // DEMUXSIZE (SR10603): what looked like a Cluster inside this one (a Cue named it, or a probe met it) is none
                let to = lz.spans.partition_point(|s| s.0 < end).max(k + 1);
                lz.spans.drain(k + 1..to);
                lz.visits.drain(k + 1..to);
                let left = |i: usize| if i <= k + 1 { i } else { i.saturating_sub(to - k - 1).max(k + 1) };
                lz.loaded = left(lz.loaded.start)..left(lz.loaded.end);
            }
        }
        Ok(per)
    }

    /// SR1474: the Cluster after the loaded window (found by the Segment's sizes, one header read), appended.
    fn load_next_probed(&mut self) -> Result<bool, Error> {
        if self.beyond_cut() {
            return Ok(false);
        }
        let Some(lz) = self.lazy.as_ref() else { return Ok(false) };
        let mut k = lz.loaded.end;
        let before = match lz.ended {
            _ if !self.opts.by_cluster || k == 0 => None,
            Some((pos, t)) if pos == lz.spans[k - 1].0 => Some(t),
            _ => self.order.iter().map(|s| s.pts.saturating_add(s.duration.min(i64::MAX as u64) as i64)).max(),
        };
        if k > 0 {
            let prev_end = lz.spans[k - 1].1;
            if lz.spans.get(k).is_none_or(|s| s.0 != prev_end) {
                let SpanReader::Mkv(sp) = &lz.reader else { return Ok(false) };
                let next = mkv::next_visit(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, prev_end as usize, before);
                match next {
                    Ok(Some(v)) if self.opts.by_cluster && v.pos > prev_end => k = self.joined(prev_end, v, before)?,
                    Ok(Some(v)) => k = self.add_visit(v), // DEMUXSIZE (SR10603): this one is read, whatever else the list has here
                    Ok(None) => {
                        // the damage behind the last Cluster is not searched again
                        if let (true, Some(lz)) = (self.opts.by_cluster, self.lazy.as_mut()) {
                            lz.spans[k - 1].1 = lz.spans[k - 1].1.max(self.store.src().len());
                            lz.visits[k - 1].end = Some(lz.spans[k - 1].1);
                        }
                        return Ok(false);
                    }
                    Err(e @ Error::Read(_)) => return Err(e),
                    Err(e) if limit(&e) => return self.end_window(e),
                    Err(e) => {
                        self.note_span_error(&e);
                        return Ok(false); // a Cluster that will not validate ends the stream, as a span that will not read
                    }
                }
            }
        }
        if k >= self.lazy.as_ref().map_or(0, |lz| lz.spans.len()) {
            return Ok(false);
        }
        let mut room = self.window_room();
        let read = self.read_cluster(k, &mut room, before);
        self.keep_room(room);
        let per = match read {
            Ok(per) => per,
            Err(e @ Error::Read(_)) => return Err(e),
            Err(e) => return self.end_window(e),
        };
        let more = merge(&self.tracks, per)?;
        self.let_go(more.len(), k);
        grow(&mut self.order, more.len())?;
        self.order.extend(more);
        if let Some(lz) = self.lazy.as_mut() {
            lz.loaded = if lz.loaded.is_empty() { k..k + 1 } else { lz.loaded.start..k + 1 };
        }
        Ok(true)
    }

    /// DEMUXSIZE (SR10603): the Cluster `v`, met behind the bytes from `at` on: when another recording's head is among them its times go on
    /// from where the film was (`before`), and what was known of the Clusters after that head is asked again. `v`'s index.
    fn joined(&mut self, at: u64, v: mkv::Visit, before: Option<i64>) -> Result<usize, Error> {
        let head = mkv::head_in(&mut at::Fetch::source(self.store.src(), &self.opts)?, at as usize, v.pos as usize)?;
        let Some(lz) = self.lazy.as_mut() else { return Ok(0) };
        let SpanReader::Mkv(sp) = &mut lz.reader else { return Ok(0) };
        let (Some(head), Some(before)) = (head.map(|h| h as u64).filter(|&h| !sp.joined_at(h)), before) else { return Ok(self.add_visit(v)) };
        let v = sp.join(head, v, before);
        let n = lz.visits.partition_point(|x| x.pos < head).max(lz.loaded.end);
        lz.visits.truncate(n);
        lz.spans.truncate(n);
        Ok(self.add_visit(v))
    }

    /// DEMUXSIZE (SR10603): the Clusters the Cues name on either side of `target_ns` (`track_index`'s own points when it has any),
    /// validated and remembered; the one before. A Cue that names no Cluster is passed over.
    fn cued(&mut self, track_index: usize, target_ns: i64) -> Result<Option<mkv::Visit>, Error> {
        let own = self.index.iter().any(|x| x.track_index == track_index);
        let (mut before, mut after): (Option<&IndexPoint>, Option<&IndexPoint>) = (None, None);
        for x in self.index.iter().filter(|x| !own || x.track_index == track_index) {
            if x.pts_ns <= target_ns {
                if before.is_none_or(|b| x.pts_ns >= b.pts_ns) {
                    before = Some(x);
                }
            } else if after.is_none_or(|a| x.pts_ns < a.pts_ns) {
                after = Some(x);
            }
        }
        let (mut found, mut at) = (Vec::new(), None);
        {
            let lz = self.lazy.as_ref().ok_or(Error::Invalid("not an indexed open"))?;
            let SpanReader::Mkv(sp) = &lz.reader else { return Ok(None) };
            let mut f = at::Fetch::source(self.store.src(), &self.opts)?;
            for (x, is_before) in [(after, false), (before, true)] {
                let Some(x) = x else { continue };
                let v = mkv::cluster_at(&mut f, x.pos as usize, sp)?;
                found.extend(v);
                if is_before {
                    at = v;
                }
            }
        }
        self.add_visits(found)?;
        Ok(at)
    }

    /// SR1475: the window of a cue-less seek: the last Cluster at or before `target_ns` ([`mkv::probe_find`]), widened back
    /// Cluster by Cluster until it holds the reference track's keyframe at or before the target (the one the full walk's
    /// seek lands on). DEMUX-NOCUES-LOADMIN (SR1532): a target before the first Cluster's Timestamp loads the head's first
    /// Cluster with no probe (no Cluster can start earlier: every resync starts at or after it).
    /// DEMUXSIZE (SR10603): `false`: no such keyframe within `within` bytes back; the window is then the target's own Cluster.
    fn load_at_probed(&mut self, track_index: usize, target_ns: i64, within: u64) -> Result<bool, Error> {
        self.sought();
        self.heed_cut();
        self.thin();
        let cued = if self.index.is_empty() { None } else { self.cued(track_index, target_ns)? };
        let (v, found) = {
            let lz = self.lazy.as_ref().ok_or(Error::Invalid("not an indexed open"))?;
            let SpanReader::Mkv(sp) = &lz.reader else { return Err(Error::Invalid("not a cue-less open")) };
            let first = lz.visits[0];
            if i128::from(target_ns) < i128::from(first.ts) * i128::from(sp_scale(sp)) {
                return self.load_first_visit().map(|()| true);
            }
            let target = (target_ns.max(0) as u64) / sp_scale(sp);
            let mut found = Vec::new();
            let v = match mkv::probe_find(&mut at::Fetch::source(self.store.src(), &self.opts)?, sp, &lz.visits, cued, target, &mut found) {
                // DEMUXSIZE (SR10603): Clusters that cannot be searched by their times: the one the Cues name stands
                Err(Error::Invalid(_)) if cued.is_some_and(|c| c.ts <= target) => cued.unwrap_or(first),
                r => r?,
            };
            (v, found)
        };
        self.add_visits(found)?;
        self.heed_cut();
        // the search itself met the film's end
        let v = match self.lazy.as_ref().and_then(|lz| lz.visits.last()) {
            Some(l) if l.pos < v.pos => *l,
            _ => v,
        };
        let mut room = self.fresh_room();
        if let Some(lz) = self.lazy.as_mut() {
            lz.refused = None;
        }
        let mut k = self.add_visit(v);
        let per = self.read_cluster(k, &mut room, None)?;
        self.order = merge(&self.tracks, per)?;
        self.pos = 0;
        if let Some(lz) = self.lazy.as_mut() {
            (lz.loaded, lz.rest) = (k..k + 1, None);
        }
        let tb = self.tracks.get(track_index).map(|t| t.timebase);
        // DEMUXSIZE (SR10603): only the samples a Cluster added are asked for the key, and the Clusters found going back are
        // joined in front once at the end: the walk back is linear in what it reads.
        let is_key = |s: &Sample| tb.is_none_or(|tb| s.track_index == track_index && s.keyframe && tb.to_ns(s.pts) <= target_ns);
        let mut front: Vec<Vec<Sample>> = Vec::new();
        let mut held = self.order.len();
        // The bytes from `known` up to the Cluster in hand were scanned: every Cluster there is a visit. Each scan back is twice
        // the last, so all of them together read what the walk covers a bounded number of times.
        let (mut known, mut step) = (u64::MAX, 0usize);
        let (landed, mut far) = (v.pos, false);
        let mut has_key = tb.is_none() || self.order.iter().any(is_key);
        let end = loop {
            if has_key || k == 0 {
                break Ok(());
            }
            let (pos, first, size) = {
                let Some(lz) = self.lazy.as_ref() else { break Err(Error::Invalid("not an indexed open")) };
                let (pos, end) = lz.spans[k];
                (pos, lz.visits[0].pos, if end == u64::MAX { 0 } else { (end - pos) as usize })
            };
            if landed.saturating_sub(pos) > within {
                far = true;
                break Ok(());
            }
            let near = self.lazy.as_ref().is_some_and(|lz| lz.spans[k - 1].1 == pos || lz.spans[k - 1].0 >= known);
            if !near {
                step = step.saturating_mul(2).max(size).max(64 * 1024);
                let back = {
                    let Some(SpanReader::Mkv(sp)) = self.lazy.as_ref().map(|lz| &lz.reader) else { break Ok(()) };
                    at::Fetch::source(self.store.src(), &self.opts).and_then(|mut f| mkv::visits_before(&mut f, sp, first as usize, pos as usize, &mut step, &mut room))
                };
                match back.and_then(|(from, found)| self.add_visits(found).map(|()| from)) {
                    Ok(from) => known = from as u64,
                    Err(e) => break Err(e),
                }
            }
            let Some(lz) = self.lazy.as_ref() else { break Ok(()) };
            let i = lz.visits.partition_point(|v| v.pos < pos);
            let Some(pv) = i.checked_sub(1).map(|i| lz.visits[i]) else { break Ok(()) };
            k = self.add_visit(pv);
            let o = match self.read_cluster(k, &mut room, None).and_then(|per| merge(&self.tracks, per)) {
                Ok(o) => o,
                Err(e) => break Err(e),
            };
            has_key = o.iter().any(is_key);
            held = held.saturating_add(o.len());
            // DEMUXSIZE (SR10603): what was read so far lay inside this one: it was no Cluster
            let inside = self.opts.by_cluster && self.lazy.as_ref().is_some_and(|lz| lz.spans[k].1 > pos);
            let long = held > self.opts.window_max as usize || inside;
            if long {
                // DEMUXSIZE (SR10608): a long way back to the key: the Clusters after this one are read again when they are played
                front.clear();
                self.order.clear();
                held = o.len();
            }
            front.push(o);
            if let Some(lz) = self.lazy.as_mut() {
                lz.loaded = k..if long { k + 1 } else { lz.loaded.end };
            }
        };
        if !front.is_empty() {
            let mut o: Vec<Sample> = Vec::new();
            grow(&mut o, front.iter().map(|v| v.len()).sum::<usize>().saturating_add(self.order.len()))?;
            for v in front.iter().rev() {
                o.extend_from_slice(v);
            }
            o.append(&mut self.order);
            self.order = o;
        }
        if far && end.is_ok() {
            let k = self.lazy.as_ref().map_or(0, |lz| lz.visits.partition_point(|v| v.pos < landed));
            let per = self.read_cluster(k, &mut room, None)?;
            self.order = merge(&self.tracks, per)?;
            if let Some(lz) = self.lazy.as_mut() {
                lz.loaded = k..k + 1;
            }
        }
        self.keep_room(room);
        end.map(|()| !far)
    }
}

fn sp_scale(sp: &mkv::Spans) -> u64 {
    sp.scale().max(1)
}

impl Demuxer {
    /// DEMUX-NOCUES-LOADMIN (SR1532): the head's first Cluster (`visits[0]`, validated at open) as the window, the cursor
    /// at its start: one Cluster read and its duration peek, no probe.
    fn load_first_visit(&mut self) -> Result<(), Error> {
        let mut room = self.fresh_room();
        let per = self.read_cluster(0, &mut room, None)?;
        self.keep_room(room);
        self.order = merge(&self.tracks, per)?;
        self.pos = 0;
        if let Some(lz) = self.lazy.as_mut() {
            lz.loaded = 0..1;
            lz.refused = None;
        }
        Ok(())
    }
}


// ---- DEMUX-READ-TABLE (LEDGER SR1476): the open over paged tables (named tail block) ----

impl Demuxer {
    /// A paged open: each track's count and span from its table (found at open, no sample held), the cursor at the start.
    fn open_paged(store: at::Store, opts: OpenOptions, parsed: Parsed, tables: Vec<table_at::TableAt>) -> Demuxer {
        let Parsed { format, mut tracks, declared_duration_ns, edits, .. } = parsed;
        for (t, tab) in tracks.iter_mut().zip(&tables) {
            t.sample_count = tab.n;
            if tab.n > 0 {
                t.duration_ns = t.timebase.to_ns(tab.max_end.saturating_sub(tab.min_pts)).max(0) as u64; // as open_store's
            }
        }
        let decode_time = alloc::vec![DecodeTime::Stored; tracks.len()];
        let paged = Some(table_at::Paged::new(tables, opts.page_cache));
        Demuxer { store, opts, index_ok: true, win: Vec::new(), format, tracks, order: Vec::new(), pos: 0, declared_duration_ns, decode_time, edits, index: Vec::new(), lazy: None, paged }
    }
}

// ---- DEMUXSIZE (LEDGER SR10600-SR10606): a number the file states is backed by the file (named tail block) ----
// No number read from a file sizes an allocation, a loop, an index or a slice before it is checked against what the file can
// hold. The sites and their bounds: docs/dev/evidence/demuxsize/sites.txt.

/// DEMUXSIZE (SR10602): the most tracks one file may declare (`trak`, `trex`, `TrackEntry`): what is looked up by track id is
/// then a constant, not a second factor of the file's size.
pub const TRACKS_MAX: usize = 512;

/// DEMUXSIZE (SR10602): the allocator refused a table the file does back.
pub(crate) const NO_ROOM: Error = Error::Unsupported("no memory for the file's tables");

/// Room for `more` in `v`, or [`NO_ROOM`]: never an abort.
pub(crate) fn grow<T>(v: &mut Vec<T>, more: usize) -> Result<(), Error> {
    v.try_reserve(more).map_err(|_| NO_ROOM)
}

/// `v.push(x)`, or [`NO_ROOM`].
pub(crate) fn put<T>(v: &mut Vec<T>, x: T) -> Result<(), Error> {
    grow(v, 1)?;
    v.push(x);
    Ok(())
}

/// Room for one more track beside `have`.
pub(crate) fn track_room(have: usize) -> Result<(), Error> {
    if have < TRACKS_MAX { Ok(()) } else { Err(Error::Unsupported("more than 512 tracks")) }
}

/// DEMUXSIZE (SR10602): what one parse may still make of samples, over every track, fragment and span it holds. Each kind of
/// count has the bound its bytes give it:
/// - a TABLE states each sample in bytes of its own box: the count is held against the box's payload where it is read
///   ([`mp4::entries`], a lace's sizes);
/// - a CONSTANT size above 0 costs no table: such samples are payload, so together they are no more than the file has bytes;
/// - a constant size of 0 (empty timed text, skipped pictures) costs the file nothing and is held as a run: at most
///   [`OpenOptions::run_max`] of them.
///
/// What is EXPANDED into [`Sample`]s is capped apart, by [`table_room`] and [`EXPAND_MAX`]; past them a file is opened over runs
/// or a paged table, which expand nothing.
#[derive(Clone)]
pub(crate) struct Room {
    pub(crate) len: usize,
    payload: usize,
    runs: usize,
    run_max: usize,
    /// Samples of a size above 0 that the payload does not back (samples that share their bytes), and empty frames of fixed laces.
    bare: usize,
    laced: usize,
    /// The samples of a stated size that may still be expanded.
    expand: usize,
    /// Every sample of a fragment counts there, whatever states its size.
    pub(crate) every: bool,
    /// The bytes of `moof`s, Clusters and scans one window may still read ([`READ_MAX`]).
    read: u64,
    /// The samples of progressive tables expanded so far.
    held: usize,
    /// The file may be cut short: a table of one size for every sample keeps those that lie in the file.
    pub(crate) cut: bool,
    /// Only this track's samples are made (a chapter track beside the film's own).
    pub(crate) only: Option<u32>,
}

/// DEMUXSIZE (SR10602): the most samples of fragments that are made into [`Sample`]s (65,536: 3.5 MiB). An open over a source that has
/// more reads them a fragment at a time (`frags.rs`); bytes in hand, or a span of an index open, with more stated by one size are
/// held as runs.
pub const EXPAND_MAX: usize = 1 << 16;

/// DEMUXSIZE (SR10602): samples of a size above 0 beyond the payload, and empty frames in fixed laces (which no codec writes).
const BARE_MAX: usize = 1 << 20;

/// The refusal that sends an open over to runs.
pub(crate) const SPILL: Error = Error::Unsupported("more samples of one size than are expanded");

/// The table is too big to expand (not: the file is bad).
pub(crate) fn spills(e: &Error) -> bool {
    *e == SPILL || *e == NO_ROOM || table_room(0, usize::MAX).as_ref() == Err(e)
}

/// DEMUXSIZE (SR10608): the bytes one window of an indexed open may read, in lengths of the file: once as the span asked, once
/// as the next one's peek, and what a walk back scans again. Spans that lie inside each other pass it.
const READ_MAX: u64 = 8;

impl Room {
    pub(crate) fn new(f: &at::Fetch, cut: bool) -> Room {
        Room::over(f.len(), f.run_max(), cut)
    }
    pub(crate) fn over(len: usize, run_max: u32, cut: bool) -> Room {
        let read = (len as u64).saturating_mul(READ_MAX).saturating_add(1 << 20);
        Room { len, payload: len, runs: run_max as usize, run_max: run_max as usize, bare: BARE_MAX, laced: BARE_MAX.min(run_max as usize), expand: EXPAND_MAX, every: false, read, held: 0, cut, only: None }
    }
    /// Room for `more` samples of one `size` that no table states, asked before anything is allocated or walked for them.
    pub(crate) fn constant(&mut self, more: usize, size: u32) -> Result<(), Error> {
        let paid = if size > 0 { more.min(self.payload) } else { 0 };
        let (pot, cap) = if size > 0 { (&mut self.bare, BARE_MAX) } else { (&mut self.runs, self.run_max) };
        take(pot, cap, more, more - paid)?;
        self.payload -= paid;
        Ok(())
    }
    /// Room for a fixed lace of `n` empty frames.
    pub(crate) fn lace(&mut self, n: usize) -> Result<(), Error> {
        take(&mut self.laced, BARE_MAX.min(self.run_max), n, n)
    }
    /// Room to expand `n` samples a `trun` states by one size; [`SPILL`] past [`EXPAND_MAX`].
    pub(crate) fn expand(&mut self, n: usize) -> Result<(), Error> {
        self.expand = self.expand.checked_sub(n).ok_or(SPILL)?;
        Ok(())
    }
    /// A new span: what the last one expanded does not count.
    pub(crate) fn expand_afresh(&mut self) {
        self.expand = EXPAND_MAX;
    }
    /// Room for a progressive table of `more` samples expanded. A whole open that asks too much is opened paged instead
    /// ([`Demuxer::open_store`]), so there every table counts; a cut one has only this road: each track by itself.
    pub(crate) fn expanded(&mut self, more: usize) -> Result<(), Error> {
        table_room(if self.cut { 0 } else { self.held }, more)?;
        self.held = self.held.saturating_add(more);
        Ok(())
    }
    /// `n` bytes of the file read for this window.
    pub(crate) fn read(&mut self, n: usize) -> Result<(), Error> {
        self.read = self.read.checked_sub(n as u64).ok_or(Error::Unsupported("the index's spans lie inside each other"))?;
        Ok(())
    }
}

/// `bare` of a count of `more` samples out of `pot`, which held `cap`.
fn take(pot: &mut usize, cap: usize, more: usize, bare: usize) -> Result<(), Error> {
    if bare > *pot {
        table_room(0, more)?;
        return Err(Error::TooBig { what: "count of samples without bytes", asked: (cap - *pot).saturating_add(bare) as u64, cap: cap as u64 });
    }
    *pot -= bare;
    Ok(())
}

// ---- DEMUXSIZE (LEDGER SR10603): a Matroska held a Cluster at a time (named tail block) ----

pub use mkv::Damage;

/// What [`Demuxer::try_seek_near`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Near {
    /// The keyframe at or before the target: its time, the cursor on it.
    Key(i64),
    /// None before the target at all: the cursor is at the start.
    Nowhere,
    /// None as near as was asked: the cursor is at the start of the target's Cluster.
    Far,
}

/// What [`Demuxer::try_next_until`] met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Sample(Sample),
    /// No sample of the track up to a Cluster that begins at this time, past the one asked.
    Later(i64),
    End,
}

/// Where a track of a by-Cluster open begins ([`Demuxer::first_met`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum First {
    /// Its earliest time, in its ticks.
    At(i64),
    /// Not in what was read for it, though it is declared: it is silent from the film's beginning, this time, until it is met.
    Late(i64),
    /// The film was read to its end, and has none of it.
    Never,
}

/// The bytes from the start on that are read for a track's first sample.
const FIRST_READ: u64 = 4 << 20;
/// `Lazy::firsts` that are no time.
const NOT_ASKED: i64 = i64::MIN;
const NEVER: i64 = i64::MIN + 1;
const LATE: i64 = i64::MIN + 2;

/// The most Clusters a by-Cluster open remembers (1.8 MiB): 4 hours of one a second.
pub(crate) const VISITS_KEPT: usize = 1 << 14;

impl Demuxer {
    /// DEMUXSIZE (SR10603): this open holds a Matroska a Cluster at a time ([`OpenOptions::by_cluster`]): [`Demuxer::first_pts`],
    /// [`Demuxer::try_seek_track`], [`Demuxer::key_time`] and [`Demuxer::try_next_of`] answer it whatever its length.
    pub fn by_cluster(&self) -> bool {
        self.opts.by_cluster && self.lazy.as_ref().is_some_and(|lz| !lz.visits.is_empty())
    }

    /// When the last Cluster of the window begins (ns); `None`: none is loaded, or it is another kind of open.
    pub(crate) fn window_time(&self) -> Option<i64> {
        let lz = self.lazy.as_ref().filter(|lz| !lz.visits.is_empty() && !lz.loaded.is_empty())?;
        let SpanReader::Mkv(sp) = &lz.reader else { return None };
        Some(lz.visits.get(lz.loaded.end - 1)?.ts.saturating_mul(sp.scale()).min(i64::MAX as u64) as i64)
    }

    /// DEMUXSIZE (SR10603): [`Demuxer::seek_track`] that names what failed (then the cursor stays or the window is another: seek again).
    /// `Ok(None)`: the track has no keyframe, and the cursor is at the start.
    /// By Cluster the cursor's packets begin in the Cluster the keyframe is in: another track's of the same time may lie before it.
    pub fn try_seek_track(&mut self, ti: usize, target_ns: i64) -> Result<Option<i64>, Error> {
        if ti >= self.tracks.len() {
            return Ok(None);
        }
        let found = if self.lazy.is_some() {
            self.load_at(ti, target_ns)?;
            self.seek_in_hand(ti, target_ns)
        } else {
            match self.seek_track(ti, target_ns) {
                None if self.keyframe_at_or_before(ti, target_ns)?.is_some() => {
                    return Err(Error::Read(ReadFault::Gone(String::from("the seek's table read failed"))));
                }
                r => r,
            }
        };
        if found.is_none() {
            self.rewind();
        }
        Ok(found)
    }

    /// DEMUXSIZE (SR10603): [`Demuxer::try_seek_track`] that gives up `within` bytes before the target: a track that ended long ago is not
    /// looked for through the whole film. A [`Demuxer::by_cluster`] open only; another one's tables answer at once.
    pub fn try_seek_near(&mut self, ti: usize, target_ns: i64, within: u64) -> Result<Near, Error> {
        if ti < self.tracks.len() && self.by_cluster() {
            if !self.load_at_probed(ti, target_ns, within).inspect_err(|e| self.note_span_error(e))? {
                return Ok(Near::Far);
            }
            if let Some(at) = self.seek_in_hand(ti, target_ns) {
                return Ok(Near::Key(at));
            }
            self.rewind();
            return Ok(Near::Nowhere);
        }
        Ok(self.try_seek_track(ti, target_ns)?.map_or(Near::Nowhere, Near::Key))
    }

    /// DEMUXSIZE (SR10603): the time of track `ti`'s keyframe at or before `target_ns` (else its first), in ns, on every open; the cursor
    /// does not move.
    pub fn key_time(&mut self, ti: usize, target_ns: i64) -> Result<Option<i64>, Error> {
        if self.lazy.is_none() {
            return Ok(self.keyframe_at_or_before(ti, target_ns)?.map(|k| k.1));
        }
        let mut d = self.share();
        let at = d.try_seek_track(ti, target_ns)?;
        if let Some(lz) = d.lazy.filter(|lz| !lz.visits.is_empty()) {
            self.add_visits(lz.visits)?; // the Clusters met are known from now on
        }
        Ok(at)
    }

    /// Where track `ti` begins, by its first Cluster: asked once for an open and every [`Demuxer::share`] of it. The search ends after
    /// [`FIRST_READ`] bytes: a track that begins later is [`First::Late`].
    pub fn first_met(&self, ti: usize) -> Result<First, Error> {
        let Some(lz) = self.lazy.as_ref().filter(|_| self.by_cluster()) else {
            return Ok(self.pts_range(ti)?.map_or(First::Never, |r| First::At(r.0)));
        };
        if ti >= lz.firsts.len() {
            return Ok(First::Never); // no such track
        }
        let begins = lz.visits.first().map_or(0, |v| v.ts.saturating_mul(match &lz.reader { SpanReader::Mkv(sp) => sp.scale(), _ => 1 }).min(i64::MAX as u64) as i64);
        Ok(match lz.firsts[ti].load(Relaxed) {
            NOT_ASKED => {
                let f = match self.search_first(ti) {
                    Err(e) if at::past_limit(&e) => First::Late(begins),
                    r => r?.map_or(First::Never, First::At),
                };
                lz.firsts[ti].store(match f { First::At(p) => p.max(LATE + 1), First::Late(_) => LATE, First::Never => NEVER }, Relaxed);
                f
            }
            NEVER => First::Never,
            LATE => First::Late(begins),
            p => First::At(p),
        })
    }

    pub(crate) fn first_by_cluster(&self, ti: usize) -> Result<Option<i64>, Error> {
        Ok(match self.first_met(ti)? {
            First::At(p) | First::Late(p) => Some(p),
            First::Never => None,
        })
    }

    /// The least pts of track `ti` in the first Cluster that has any of it.
    fn search_first(&self, ti: usize) -> Result<Option<i64>, Error> {
        let mut d = self.share();
        let _limit = d.limit_reads(FIRST_READ);
        d.rewind();
        loop {
            if let Some(p) = d.track_samples(ti).map(|s| s.pts).min() {
                return Ok(Some(p));
            }
            d.pos = d.order.len();
            if !d.load_next()? {
                return Ok(None);
            }
        }
    }

    /// The open's first Cluster is loaded, for it and for every share of it: what an open asks next is in it. With no length known, that
    /// Cluster's bytes a second tell one.
    fn begin(&mut self) -> Result<(), Error> {
        match self.load_first_visit() {
            Err(e @ Error::Read(_)) if !at::past_limit(&e) => return Err(e),
            Err(e) if at::past_limit(&e) => {
                // longer than an open reads: nothing else is looked for in it either
                for f in self.lazy.iter().flat_map(|lz| lz.firsts.iter()) {
                    f.store(LATE, Relaxed);
                }
            }
            _ => {}
        }
        if self.duration_ns() == 0 {
            let span = |lz: &Lazy| Some((lz.visits.first()?.pos, lz.visits.first()?.end?));
            let ends = self.order.iter().map(|s| s.pts.saturating_add(s.duration.min(i64::MAX as u64) as i64)).max();
            let begins = self.order.iter().map(|s| s.pts).min();
            if let (Some((from, to)), Some(a), Some(b)) = (self.lazy.as_ref().and_then(span), begins, ends) {
                let ns = b.saturating_sub(a).max(0) as u128 * self.file_len().saturating_sub(from) as u128 / to.saturating_sub(from).max(1) as u128;
                let ns = ns.saturating_add(a.max(0) as u128).min(i64::MAX as u128) as u64;
                self.tracks.iter_mut().for_each(|t| t.duration_ns = ns);
            }
        }
        Ok(())
    }

    /// The film ends behind the loaded window, or before it.
    fn beyond_cut(&self) -> bool {
        let Some(lz) = self.lazy.as_ref().filter(|lz| !lz.loaded.is_empty()) else { return false };
        let SpanReader::Mkv(sp) = &lz.reader else { return false };
        sp.cut().is_some_and(|c| lz.spans[lz.loaded.end - 1].0 >= c as u64 || lz.spans[lz.loaded.end - 1].1 == c as u64)
    }

    /// Another reader of this open met the recording of another kind the film ends before: what was remembered after it is forgotten.
    fn heed_cut(&mut self) {
        let Some(lz) = self.lazy.as_mut() else { return };
        let SpanReader::Mkv(sp) = &mut lz.reader else { return };
        let Some(cut) = sp.cut() else { return };
        sp.heed_cut();
        let n = lz.visits.partition_point(|v| v.pos < cut as u64).max(1);
        if n < lz.visits.len() {
            lz.visits.truncate(n);
            lz.spans.truncate(n);
            if lz.loaded.end > n {
                lz.loaded = 0..0;
                self.order.clear();
                self.pos = 0;
            }
        }
    }
}
