// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Matroska / WebM demuxing (RFC 9559, Matroska Media Container; EBML per RFC 8794).
//!
//! Section map: EBML variable-size integers RFC 8794 §4 (element ID keeps its marker bit, data
//! size strips it, all-ones = unknown size §6.2); EBML header §11.2 with DocType; Segment §5.1;
//! Info §5.1.2 (TimestampScale 0x2AD7B1, Duration 0x4489); Tracks §5.1.4 (TrackEntry 0xAE:
//! TrackNumber 0xD7, TrackType 0x83, CodecID 0x86, CodecPrivate 0x63A2, DefaultDuration
//! 0x23E383, CodecDelay 0x56AA, Video 0xE0 → PixelWidth 0xB0 / PixelHeight 0xBA / Colour 0x55B0, Audio 0xE1 →
//! SamplingFrequency 0xB5 / Channels 0x9F, ContentEncodings 0x6D80); Cluster §5.1.3 (Timestamp
//! 0xE7, SimpleBlock 0xA3, BlockGroup 0xA0 → Block 0xA1, BlockDuration 0x9B, ReferenceBlock
//! 0xFB); Block structure §10 and lacing §10.3 (Xiph, fixed-size, EBML); unknown-size Cluster
//! termination by the next top-level element §6.2.
//!
//! Timing: every Matroska track here uses a nanosecond timebase. A block's time is
//! `(Cluster.Timestamp + Block.relative) × TimestampScale`; frame k of a laced block adds
//! `k × DefaultDuration`. Matroska stores no decode timestamps — blocks are in decode order — so
//! `dts = pts` (exact for AV1/VP8/VP9/Opus/Vorbis) until the caller hands
//! [`crate::Demuxer::derive_dts`] the codec's reorder depth (DEMUXSEEK SR200: [`derive_dts`] below). A
//! frame's duration is BlockDuration, else DefaultDuration, else the gap to the track's next frame in
//! PRESENTATION order ([`fill_durations`]), else (last frame) the remainder of the declared segment
//! duration.
//!
//! DEMUXSEEK (SR200): SeekHead 0x114D9B74 (Seek 0x4DBB → SeekID 0x53AB, SeekPosition 0x53AC) and Cues
//! 0x1C53BB6B (CuePoint 0xBB → CueTime 0xB3, CueTrackPositions 0xB7 → CueTrack 0xF7,
//! CueClusterPosition 0xF1; RFC 9559 §5.1.5) are read by [`parse_index`], the open by the file's index.

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::at::Fetch;
use crate::read::Reader;
use crate::{Codec, Error, Format, IndexPoint, IndexedOpen, Parsed, Room, Sample, SpanReader, Timebase, Track, TrackKind};

const ID_EBML: u32 = 0x1A45_DFA3;
const ID_DOCTYPE: u32 = 0x4282;
const ID_SEGMENT: u32 = 0x1853_8067;
const ID_INFO: u32 = 0x1549_A966;
const ID_TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const ID_DURATION: u32 = 0x4489;
const ID_TRACKS: u32 = 0x1654_AE6B;
const ID_TRACK_ENTRY: u32 = 0xAE;
const ID_TRACK_NUMBER: u32 = 0xD7;
const ID_TRACK_TYPE: u32 = 0x83;
const ID_CODEC_ID: u32 = 0x86;
const ID_CODEC_PRIVATE: u32 = 0x63A2;
const ID_DEFAULT_DURATION: u32 = 0x23_E383;
const ID_CODEC_DELAY: u32 = 0x56AA;
const ID_VIDEO: u32 = 0xE0;
const ID_PIXEL_WIDTH: u32 = 0xB0;
const ID_PIXEL_HEIGHT: u32 = 0xBA; const ID_COLOUR: u32 = 0x55B0;
const ID_AUDIO: u32 = 0xE1;
const ID_SAMPLING_FREQ: u32 = 0xB5;
const ID_CHANNELS: u32 = 0x9F;
const ID_BIT_DEPTH: u32 = 0x6264;
const ID_CONTENT_ENCODINGS: u32 = 0x6D80;
const ID_CONTENT_ENCODING: u32 = 0x6240;
const ID_CONTENT_COMPRESSION: u32 = 0x5034;
const ID_CONTENT_COMP_ALGO: u32 = 0x4254;
const ID_CONTENT_COMP_SETTINGS: u32 = 0x4255;
const ID_CONTENT_ENCRYPTION: u32 = 0x5035;
const ID_CLUSTER: u32 = 0x1F43_B675;
const ID_CLUSTER_TIMESTAMP: u32 = 0xE7;
const ID_SIMPLE_BLOCK: u32 = 0xA3;
const ID_BLOCK_GROUP: u32 = 0xA0;
const ID_BLOCK: u32 = 0xA1;
const ID_BLOCK_DURATION: u32 = 0x9B;
const ID_REFERENCE_BLOCK: u32 = 0xFB;
/// BlockGroup DiscardPadding (signed ns; RFC 9559 §5.1.3.5.6) — AUDIOTRACK (SR45).
const ID_DISCARD_PADDING: u32 = 0x75A2;
// DEMUXSEEK (SR200): the index elements (RFC 9559 §5.1.1 SeekHead, §5.1.5 Cues).
const ID_SEEK_HEAD: u32 = 0x114D_9B74;
const ID_SEEK: u32 = 0x4DBB;
const ID_SEEK_ID: u32 = 0x53AB;
const ID_SEEK_POSITION: u32 = 0x53AC;
const ID_CUES: u32 = 0x1C53_BB6B;
const ID_CUE_POINT: u32 = 0xBB;
const ID_CUE_TIME: u32 = 0xB3;
const ID_CUE_TRACK_POSITIONS: u32 = 0xB7;
const ID_CUE_TRACK: u32 = 0xF7;
const ID_CUE_CLUSTER_POSITION: u32 = 0xF1;

/// Top-level Segment children: an unknown-size Cluster ends where one of these begins.
const SEGMENT_CHILDREN: [u32; 8] = [
    ID_CLUSTER, 0x114D_9B74, ID_INFO, ID_TRACKS, 0x1C53_BB6B, 0x1941_A469, 0x1043_A770, 0x1254_C367,
];

const UNKNOWN: u64 = u64::MAX;
/// DEMUXSIZE (SR10602): the longest stripped header (ContentCompSettings) a track may put in front of each of its frames.
const PREFIX_MAX: usize = 64 * 1024;

/// Element ID (marker bit kept), 1..=4 bytes.
pub fn read_id(r: &mut Reader) -> Result<u32, Error> {
    let first = r.u8()?;
    let len = first.leading_zeros() as usize + 1;
    if len > 4 {
        return Err(Error::Invalid("EBML ID longer than 4 bytes"));
    }
    let mut v = first as u32;
    for _ in 1..len {
        v = (v << 8) | r.u8()? as u32;
    }
    Ok(v)
}

/// Data size / vint value (marker stripped), 1..=8 bytes; all value bits set → [`UNKNOWN`].
pub fn read_vint(r: &mut Reader) -> Result<(u64, usize), Error> {
    let first = r.u8()?;
    if first == 0 {
        return Err(Error::Invalid("EBML vint longer than 8 bytes"));
    }
    let len = first.leading_zeros() as usize + 1;
    let mut v = (first as u64) & (0xFF >> len);
    let mut all_ones = v == (0xFF >> len) as u64;
    for _ in 1..len {
        let b = r.u8()?;
        all_ones &= b == 0xFF;
        v = (v << 8) | b as u64;
    }
    Ok((if all_ones { UNKNOWN } else { v }, len))
}

#[derive(Debug, Clone, Copy)]
struct El {
    id: u32,
    body: usize,
    /// `UNKNOWN`-sized elements get `end = parent end` and `unknown = true`.
    end: usize,
    unknown: bool,
}

fn read_el(data: &[u8], p: usize, limit: usize) -> Result<El, Error> {
    el_head(&data[p..limit.min(p.saturating_add(12))], p, limit)
}

/// DEMUX-READ-SPANS (SR1424): THE element-header decoder, for a region walk ([`read_el`]) and a file walk ([`el_at`]):
/// `b` holds the bytes from `p` (an ID of at most 4 and a size of at most 8), `limit` the parent's end.
fn el_head(b: &[u8], p: usize, limit: usize) -> Result<El, Error> {
    let mut r = Reader::new(b);
    let id = read_id(&mut r)?;
    let (size, _) = read_vint(&mut r)?;
    let body = p + r.pos();
    if size == UNKNOWN {
        return Ok(El { id, body, end: limit, unknown: true });
    }
    let end = body.checked_add(size as usize).ok_or(Error::Truncated)?;
    if end > limit {
        return Err(Error::Truncated);
    }
    Ok(El { id, body, end, unknown: false })
}

fn kids(data: &[u8], from: usize, to: usize) -> Result<Vec<El>, Error> {
    let mut out = Vec::new();
    let mut p = from;
    while p < to {
        let e = read_el(data, p, to)?;
        p = e.end;
        crate::put(&mut out, e)?;
    }
    Ok(out)
}

fn uint(data: &[u8], e: &El) -> Result<u64, Error> {
    Reader::new(&data[e.body..e.end]).uint_n(e.end - e.body)
}

fn float(data: &[u8], e: &El) -> Result<f64, Error> {
    let b = &data[e.body..e.end];
    match b.len() {
        0 => Ok(0.0),
        4 => Ok(f32::from_bits(u32::from_be_bytes([b[0], b[1], b[2], b[3]])) as f64),
        8 => Ok(f64::from_bits(u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))),
        _ => Err(Error::Invalid("float element must be 0, 4 or 8 bytes")),
    }
}

fn string(data: &[u8], e: &El) -> String {
    let b = &data[e.body..e.end];
    let b = match b.iter().position(|&c| c == 0) {
        Some(z) => &b[..z],
        None => b,
    };
    String::from_utf8_lossy(b).into_owned()
}

fn round_f64(x: f64) -> u64 {
    if x <= 0.0 { 0 } else { (x + 0.5) as u64 }
}

struct TrackState {
    track: Track,
    default_duration: u64,
    samples: Vec<Sample>,
    /// Which samples had an explicit duration (BlockDuration or DefaultDuration).
    has_duration: Vec<bool>,
}

/// The EBML header's DocType and the Segment element (any Void/CRC between skipped) — the start both opens share.
fn segment(f: &mut Fetch) -> Result<(Format, El), Error> {
    let len = f.len();
    let header = el_at(f, 0, len)?;
    if header.id != ID_EBML {
        return Err(Error::UnknownFormat);
    }
    let mut format = Format::Matroska;
    let data = f.region(0, header.end, "EBML header")?; // DEMUX-READ-SPANS (SR1424): from the file's first byte, so positions hold
    for e in kids(&data, header.body, header.end)? {
        if e.id == ID_DOCTYPE {
            match string(&data, &e).as_str() {
                "webm" => format = Format::WebM,
                "matroska" => format = Format::Matroska,
                _ => return Err(Error::Unsupported("EBML DocType is neither matroska nor webm")),
            }
        }
    }
    // Find the Segment (skipping any Void/CRC elements between).
    let mut p = header.end;
    let seg = loop {
        if p >= len {
            return Err(Error::Invalid("no Segment element"));
        }
        let e = el_at(f, p, len)?;
        if e.id == ID_SEGMENT {
            break e;
        }
        p = e.end;
    };
    Ok((format, seg))
}

/// Info: TimestampScale and Duration.
fn info(data: &[u8], e: &El, scale: &mut u64, duration_ticks: &mut Option<f64>) -> Result<(), Error> {
    for c in kids(data, e.body, e.end)? {
        match c.id {
            ID_TIMESTAMP_SCALE => *scale = uint(data, &c)?.max(1),
            ID_DURATION => *duration_ticks = Some(float(data, &c)?),
            _ => {}
        }
    }
    Ok(())
}

/// Tracks: every TrackEntry.
fn track_entries(data: &[u8], e: &El, tracks: &mut Vec<TrackState>) -> Result<(), Error> {
    for te in kids(data, e.body, e.end)? {
        if te.id == ID_TRACK_ENTRY {
            crate::track_room(tracks.len())?; // DEMUXSIZE (SR10603)
            tracks.push(parse_track(data, &te)?);
        }
    }
    Ok(())
}

pub(crate) fn parse(f: &mut Fetch) -> Result<Parsed, Error> {
    let (format, seg) = segment(f)?;
    let mut scale: u64 = 1_000_000;
    let mut duration_ticks: Option<f64> = None;
    let mut tracks: Vec<TrackState> = Vec::new();
    let mut room = Room::new(f, false); // DEMUXSIZE (SR10602): one room over every track and Cluster
    let mut p = seg.body;
    while p < seg.end {
        let e = el_at(f, p, seg.end)?;
        match e.id {
            ID_INFO => {
                let r = f.region(p, e.end - p, "Info")?; // DEMUX-READ-SPANS (SR1424): a header element, one region
                info(&r, &rel(&e, p), &mut scale, &mut duration_ticks)?;
                p = e.end;
            }
            ID_TRACKS => {
                let r = f.region(p, e.end - p, "Tracks")?;
                track_entries(&r, &rel(&e, p), &mut tracks)?;
                p = e.end;
            }
            ID_CLUSTER => {
                p = parse_cluster(f, &e, seg.end, scale, &mut tracks, None, &mut room, &mut 0, false)?;
            }
            _ => {
                if e.unknown {
                    return Err(Error::Unsupported("unknown-size element other than Segment/Cluster"));
                }
                p = e.end;
            }
        }
    }

    let declared = duration_ticks.map(|d| round_f64(d * scale as f64));

    // Fill durations a block did not carry: gap to the track's next frame in presentation order.
    let mut out_tracks = Vec::new();
    let mut out_samples = Vec::new();
    for (i, mut t) in tracks.into_iter().enumerate() {
        for s in t.samples.iter_mut() {
            s.track_index = i;
        }
        fill_durations(&mut t.samples, &t.has_duration, declared)?;
        out_tracks.push(t.track);
        out_samples.push(t.samples);
    }
    let edits = alloc::vec![Vec::new(); out_tracks.len()];
    Ok(Parsed { format, tracks: out_tracks, samples: out_samples, declared_duration_ns: declared, edits })
}

fn parse_track(data: &[u8], te: &El) -> Result<TrackState, Error> {
    let mut t = Track {
        id: 0,
        kind: TrackKind::Other,
        codec: Codec::Other(String::new()),
        codec_name: String::new(),
        config: Vec::new(),
        timebase: Timebase::NANOS,
        width: 0,
        height: 0,
        sample_rate: 0,
        channels: 1,
        codec_delay_ns: 0,
        sample_count: 0,
        duration_ns: 0,
        frame_prefix: Vec::new(),
        trim_start_ns: 0,
        play_ns: None,
        edit: None,
        smpb: None, colour: None, btrt: None,
    };
    let mut default_duration = 0u64;
    let mut sample_rate = 8000.0f64;
    let mut bit_depth = 0u16;
    for c in kids(data, te.body, te.end)? {
        match c.id {
            ID_TRACK_NUMBER => t.id = uint(data, &c)? as u32,
            ID_TRACK_TYPE => {
                t.kind = match uint(data, &c)? {
                    1 => TrackKind::Video,
                    2 => TrackKind::Audio,
                    _ => TrackKind::Other,
                }
            }
            ID_CODEC_ID => t.codec_name = string(data, &c),
            ID_CODEC_PRIVATE => t.config = data[c.body..c.end].to_vec(),
            ID_DEFAULT_DURATION => default_duration = uint(data, &c)?,
            ID_CODEC_DELAY => t.codec_delay_ns = uint(data, &c)?,
            ID_VIDEO => {
                for v in kids(data, c.body, c.end)? {
                    match v.id {
                        ID_PIXEL_WIDTH => t.width = uint(data, &v)? as u32,
                        ID_PIXEL_HEIGHT => t.height = uint(data, &v)? as u32, ID_COLOUR => t.colour = colour_master(data, &v),
                        _ => {}
                    }
                }
            }
            ID_AUDIO => {
                for a in kids(data, c.body, c.end)? {
                    match a.id {
                        ID_SAMPLING_FREQ => sample_rate = float(data, &a)?,
                        ID_CHANNELS => t.channels = uint(data, &a)? as u16,
                        ID_BIT_DEPTH => bit_depth = uint(data, &a)? as u16,
                        _ => {}
                    }
                }
            }
            ID_CONTENT_ENCODINGS => {
                for enc in kids(data, c.body, c.end)? {
                    if enc.id != ID_CONTENT_ENCODING {
                        continue;
                    }
                    for x in kids(data, enc.body, enc.end)? {
                        match x.id {
                            ID_CONTENT_ENCRYPTION => {
                                return Err(Error::Unsupported("encrypted Matroska track"));
                            }
                            ID_CONTENT_COMPRESSION => {
                                let mut algo = 0u64; // default: zlib
                                let mut settings = Vec::new();
                                for y in kids(data, x.body, x.end)? {
                                    match y.id {
                                        ID_CONTENT_COMP_ALGO => algo = uint(data, &y)?,
                                        ID_CONTENT_COMP_SETTINGS => settings = data[y.body..y.end].to_vec(),
                                        _ => {}
                                    }
                                }
                                if algo != 3 {
                                    return Err(Error::Unsupported("compressed Matroska track (only header stripping)"));
                                }
                                if settings.len() > PREFIX_MAX {
                                    return Err(Error::Unsupported("a stripped header longer than 64 KiB")); // DEMUXSIZE (SR10602): it is copied in front of every frame
                                }
                                t.frame_prefix = settings;
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if t.kind == TrackKind::Audio {
        t.sample_rate = round_f64(sample_rate) as u32;
    }
    t.codec = match t.codec_name.as_str() {
        "V_AV1" => Codec::Av1,
        "V_VP8" => Codec::Vp8,
        "V_VP9" => Codec::Vp9,
        "V_MPEG4/ISO/AVC" => Codec::Avc,
        "V_MPEGH/ISO/HEVC" => Codec::Hevc,
        "V_UNAOS/TESTPATTERN" => Codec::TestPattern,
        "A_OPUS" => Codec::Opus,
        "A_VORBIS" => Codec::Vorbis,
        "A_FLAC" => Codec::Flac,
        "A_MPEG/L3" => Codec::Mp3,
        // RFC 9559 §5.1.4.1.28 codec mappings: PCM bit depth from Audio/BitDepth (16 if absent).
        "A_PCM/INT/LIT" => Codec::Pcm { bits: if bit_depth == 0 { 16 } else { bit_depth }, float: false, big_endian: false },
        "A_PCM/INT/BIG" => Codec::Pcm { bits: if bit_depth == 0 { 16 } else { bit_depth }, float: false, big_endian: true },
        "A_PCM/FLOAT/IEEE" => Codec::Pcm { bits: if bit_depth == 0 { 32 } else { bit_depth }, float: true, big_endian: false },
        s if s.starts_with("A_AAC") => Codec::Aac,
        s => Codec::Other(String::from(s)),
    };
    if t.id == 0 {
        return Err(Error::Invalid("TrackEntry without TrackNumber"));
    }
    Ok(TrackState { track: t, default_duration, samples: Vec::new(), has_duration: Vec::new() })
}

/// Parse one Cluster; returns where the next Segment child starts.
/// DEMUX-MKV-NOCUES (SR1474): `peek` = each track's sample count before this Cluster: the parse stops once every track
/// has one more (or after [`PEEK_BLOCKS`] blocks): the next Cluster's first block per track, for the durations.
/// `at`: the element in hand, or the one before it when what begins here is none; on an error, where the next Cluster may be looked
/// for from: the samples before it stand (DEMUXSIZE SR10603).
/// `strict` (by Cluster): only the Segment and a Cluster may be of unknown size (RFC 9559 §4.5), and an element that is none of a
/// Cluster's is one only when another begins where it ends; else the bytes are damaged. A new file's head ends a Cluster of
/// unknown size.
#[allow(clippy::too_many_arguments)]
fn parse_cluster(f: &mut Fetch, cl: &El, seg_end: usize, scale: u64, tracks: &mut [TrackState], peek: Option<&[usize]>, room: &mut Room, at: &mut usize, strict: bool) -> Result<usize, Error> {
    let mut cluster_ts: u64 = 0;
    let mut blocks = 0usize;
    let mut p = cl.body;
    let end = cl.end;
    let mut before = p;
    while p < end {
        *at = before;
        if cl.unknown {
            // An unknown-size Cluster ends at the next Segment-level element.
            let mut r = Reader::new(f.get(p, (seg_end - p).min(4))?);
            let id = read_id(&mut r)?;
            if SEGMENT_CHILDREN.contains(&id) || strict && (id == ID_EBML || id == ID_SEGMENT) {
                return Ok(p);
            }
        }
        let e = el_at(f, p, end)?;
        if strict && (e.unknown || !CLUSTER_CHILDREN.contains(&e.id) && !begins(f, e.end, end, true)?) {
            return Err(Error::Invalid("damage in a Cluster"));
        }
        (*at, before) = (p, p);
        match e.id {
            ID_CLUSTER_TIMESTAMP => cluster_ts = uint_at(f, &e)?,
            ID_SIMPLE_BLOCK => {
                block_at(f, e.body, e.end, cluster_ts, scale, None, None, tracks, room)?;
            }
            ID_BLOCK_GROUP => {
                let mut blk: Option<El> = None;
                let mut dur: Option<u64> = None;
                let mut referenced = false;
                let mut discard = 0u64;
                let mut q = e.body;
                while q < e.end {
                    let c = el_at(f, q, e.end)?; // DEMUXSIZE (SR10603): walked with no list held
                    q = c.end;
                    if strict && c.unknown {
                        return Err(Error::Invalid("damage in a Cluster"));
                    }
                    match c.id {
                        ID_BLOCK => blk = Some(c),
                        ID_BLOCK_DURATION => dur = Some(uint_at(f, &c)?),
                        ID_REFERENCE_BLOCK => referenced = true,
                        ID_DISCARD_PADDING => {
                            // a signed integer, big-endian, 1-8 bytes; negative values are not
                            // meaningful for audio padding and are ignored
                            let n = c.end - c.body;
                            let b = if (1..=8).contains(&n) { f.get(c.body, n)? } else { &[] };
                            if !b.is_empty() && b.len() <= 8 {
                                let mut v: i64 = if b[0] & 0x80 != 0 { -1 } else { 0 };
                                for &x in b {
                                    v = (v << 8) | x as i64;
                                }
                                discard = v.max(0) as u64;
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(b) = blk {
                    let ti = block_at(f, b.body, b.end, cluster_ts, scale, Some(!referenced), dur, tracks, room)?;
                    // the padding belongs to the block's last frame (DEMUXSIZE SR10603: the block says which track it filled)
                    if let Some(s) = ti.filter(|_| discard > 0).and_then(|ti| tracks[ti].samples.last_mut()) {
                        s.discard_ns = discard;
                    }
                }
            }
            _ => {}
        }
        p = e.end;
        if let Some(base) = peek {
            if e.id == ID_SIMPLE_BLOCK || e.id == ID_BLOCK_GROUP {
                blocks += 1;
                if blocks >= PEEK_BLOCKS || tracks.iter().zip(base).all(|(t, &n)| t.samples.len() > n) {
                    return Ok(p);
                }
            }
        }
    }
    Ok(end)
}

/// What a Cluster holds (RFC 9559 §5.1.3), with CRC-32 and Void.
const CLUSTER_CHILDREN: [u32; 9] =
    [ID_CLUSTER_TIMESTAMP, ID_SIMPLE_BLOCK, ID_BLOCK_GROUP, ID_POSITION, ID_PREV_SIZE, ID_CRC32, ID_VOID, 0x5854, 0xAF]; // SilentTracks, EncryptedBlock

/// DEMUXSIZE (SR10603): an element of the Segment (`inside`: or of a Cluster) or a new file's head begins at `at`, or the parent ends
/// there (`end`).
fn begins(f: &mut Fetch, at: usize, end: usize, inside: bool) -> Result<bool, Error> {
    let n = end.saturating_sub(at).min(4);
    if n == 0 {
        return Ok(true);
    }
    let id = soft(f.get(at, n).and_then(|b| read_id(&mut Reader::new(b))))?;
    Ok(id.is_some_and(|id| SEGMENT_CHILDREN.contains(&id) || matches!(id, ID_EBML | ID_SEGMENT | ID_VOID) || inside && CLUSTER_CHILDREN.contains(&id)))
}

/// One (Simple)Block: header, lacing, frames → samples. `key` is `None` for a SimpleBlock (its
/// flag byte says), `Some(..)` for a Block inside a BlockGroup. The index of the track it filled, `None` for a skipped block.
#[allow(clippy::too_many_arguments)]
fn block(
    head: &[u8],
    from: usize,
    total: usize,
    cluster_ts: u64,
    scale: u64,
    key: Option<bool>,
    block_duration: Option<u64>,
    tracks: &mut [TrackState],
    room: &mut Room,
) -> Result<Option<usize>, Error> {
    // DEMUX-READ-SPANS (SR1424): `head` is the block's first bytes (all of it in memory), `total` its true length: frame
    // sizes come from `total`, never from the head's length.
    let mut r = Reader::new(head);
    let rem = |r: &Reader| total - r.pos();
    let (track_no, _) = read_vint(&mut r)?;
    let rel = r.i16()? as i64;
    let flags = r.u8()?;
    let Some(ti) = tracks.iter().position(|t| t.track.id as u64 == track_no) else {
        return Ok(None); // a block for an undeclared track is skipped
    };
    let ts = &mut tracks[ti];
    let keyframe = key.unwrap_or(flags & 0x80 != 0);
    let pts_ticks = (cluster_ts as i64).checked_add(rel).ok_or(Error::Invalid(OVER_BLOCK))?; // DEMUX-LYING (SR1422)
    let pts = pts_ticks.saturating_mul(scale as i64);

    // Frame sizes per lacing mode.
    let lacing = (flags >> 1) & 3;
    let mut sizes: Vec<usize> = Vec::new();
    if lacing == 0 {
        sizes.push(rem(&r));
    } else {
        let n = r.u8()? as usize + 1;
        match lacing {
            1 => {
                // Xiph: each of the first n−1 sizes is a run of 255s plus a final byte.
                for _ in 0..n - 1 {
                    let mut s = 0usize;
                    loop {
                        let b = r.u8()?;
                        s += b as usize;
                        if b != 255 {
                            break;
                        }
                    }
                    sizes.push(s);
                }
            }
            3 => {
                // EBML: first size a vint, then signed differences (vint − bias).
                let (first, _) = read_vint(&mut r)?;
                if first == UNKNOWN {
                    return Err(Error::Invalid("EBML lace size is unknown"));
                }
                let mut s = first as i64;
                sizes.push(s as usize);
                for _ in 1..n - 1 {
                    let (raw, len) = read_vint(&mut r)?;
                    let bias = (1i64 << (7 * len - 1)) - 1;
                    s = s.checked_add(raw as i64 - bias).ok_or(Error::Invalid(OVER_LACE))?; // DEMUX-LYING (SR1422)
                    if s < 0 {
                        return Err(Error::Invalid("negative EBML lace size"));
                    }
                    sizes.push(s as usize);
                }
            }
            _ => {
                // Fixed-size lacing: the rest splits evenly.
                if !rem(&r).is_multiple_of(n) {
                    return Err(Error::Invalid("fixed lacing does not divide the block"));
                }
                let each = rem(&r) / n;
                for _ in 0..n - 1 {
                    sizes.push(each);
                }
            }
        }
        let used = sizes.iter().try_fold(0usize, |a, &b| a.checked_add(b)).ok_or(Error::Invalid(OVER_LACE))?; // DEMUX-LYING (SR1422)
        if used > rem(&r) {
            return Err(Error::Truncated);
        }
        sizes.push(rem(&r) - used);
    }

    let n = sizes.len() as u64;
    // DEMUXSIZE (SR10602): a frame has bytes, or a size of its own in the lace; fixed lacing states empty frames for nothing
    if lacing == 2 && sizes[0] == 0 { room.lace(sizes.len())? }
    if let Some(&big) = sizes.iter().find(|&&s| s as u64 > u32::MAX as u64) {
        return Err(Error::TooBig { what: "Block", asked: big as u64, cap: u32::MAX as u64 }); // DEMUXSIZE (SR10602): it was cut to its low 32 bits
    }
    crate::table_room(ts.samples.len(), sizes.len())?;
    crate::grow(&mut ts.samples, sizes.len())?;
    crate::grow(&mut ts.has_duration, sizes.len())?; // DEMUX-LYING (SR1422): empty laced frames are backed by no bytes
    let mut off = from + r.pos();
    let dd = ts.default_duration;
    // BlockDuration covers the whole block; split it across laced frames.
    let explicit: Option<u64> = match block_duration {
        Some(bd) => Some(bd.saturating_mul(scale) / n),
        None if dd > 0 => Some(dd),
        None => None,
    };
    for (k, &sz) in sizes.iter().enumerate() {
        let at = (explicit.unwrap_or(0) as i64).checked_mul(k as i64).and_then(|step| pts.checked_add(step)).ok_or(Error::Invalid(OVER_BLOCK))?; // DEMUX-LYING (SR1422)
        ts.samples.push(Sample {
            track_index: 0,
            offset: off as u64,
            size: sz as u32,
            pts: at,
            dts: at,
            duration: explicit.unwrap_or(0),
            keyframe: keyframe && k == 0 || (keyframe && ts.track.kind != TrackKind::Video),
            discard_ns: 0,
            depends: 0,
        });
        ts.has_duration.push(explicit.is_some());
        off += sz;
    }
    Ok(Some(ti))
}

// ---------------------------------------------------------------------------------------------------
// DEMUXSEEK (LEDGER SR200): presentation-order durations, decode times from the reorder depth, the open by Cues.
// ---------------------------------------------------------------------------------------------------

/// Fill the durations a block did not carry: the gap to the frame that follows in PRESENTATION order (indices stably
/// sorted by pts — identical to the decode-order gap on a track whose pts never fall), the last such frame the remainder of
/// the declared duration, else the previous frame's duration.
fn fill_durations(samples: &mut [Sample], has_duration: &[bool], declared: Option<u64>) -> Result<(), Error> {
    let n = samples.len();
    let mut idx: Vec<usize> = Vec::new();
    crate::grow(&mut idx, n)?;
    idx.extend(0..n);
    idx.sort_unstable_by_key(|&k| (samples[k].pts, k)); // DEMUXSIZE (SR10602): the stable order, sorted in place
    for j in 0..n {
        let k = idx[j];
        if has_duration.get(k).copied().unwrap_or(false) {
            continue;
        }
        let pts = samples[k].pts;
        let d = if j + 1 < n {
            gap(pts, samples[idx[j + 1]].pts) // DEMUX-LYING (SR1422)
        } else {
            match declared {
                Some(end) if end as i64 > pts => (end as i128 - pts as i128).clamp(0, u64::MAX as i128) as u64, // DEMUX-LYING (SR1422)
                _ if j > 0 => samples[idx[j - 1]].duration,
                _ => 0,
            }
        };
        samples[k].duration = d;
    }
    Ok(())
}

/// DEMUXSEEK (SR200): one track's decode times from the codec's reorder depth `depth` (see [`crate::DecodeTime`]): the pts
/// sorted ascending give `dts[i] = sorted[i - depth]`, the first `depth` extrapolated back by the smallest positive pts step.
/// With reorder depth d at least i-d+1 of the first i+1 decoded frames are presented no later than frame i (H.264 E.2.1
/// `max_num_reorder_frames`), so `sorted[i-d] <= pts[i]`. A depth the samples contradict (a dts past its pts, or a dts that
/// does not increase) changes nothing and returns false.
pub(crate) fn derive_dts(samples: &mut [Sample], depth: u32) -> bool {
    let n = samples.len();
    if n == 0 {
        return true;
    }
    let d = depth as usize;
    let mut sorted: Vec<i64> = Vec::new();
    if crate::grow(&mut sorted, n).is_err() {
        return false; // DEMUXSIZE (SR10602)
    }
    sorted.extend(samples.iter().map(|s| s.pts));
    sorted.sort_unstable();
    let step = sorted
        .windows(2)
        .map(|w| w[1].saturating_sub(w[0])) // DEMUX-LYING (SR1422)
        .filter(|&g| g > 0)
        .min()
        .unwrap_or_else(|| (samples[0].duration as i64).max(1));
    let dts = |i: usize| if i >= d { sorted[i - d] } else { sorted[0].saturating_sub(((d - i) as i64).saturating_mul(step)) };
    if samples.iter().enumerate().any(|(i, s)| dts(i) > s.pts) || (1..n).any(|i| dts(i) <= dts(i - 1)) {
        return false;
    }
    for (i, s) in samples.iter_mut().enumerate() {
        s.dts = dts(i);
    }
    true
}

/// DEMUXSEEK (SR200): what a span load needs of the headers.
#[derive(Clone)]
pub(crate) struct Spans {
    seg_end: usize,
    scale: u64,
    tracks: Vec<Track>,
    default_durations: Vec<u64>,
    declared: Option<u64>,
    /// DEMUX-MKV-NOCUES (SR1474): a cue-less open's probe settings; `None` for an open by Cues.
    pub(crate) probe: Option<Probe>,
}

impl Spans {
    /// The Segment's TimestampScale (ns per tick).
    pub(crate) fn scale(&self) -> u64 {
        self.scale
    }
}

/// DEMUXSEEK (SR200): the open by the file's Cues. The Segment's children up to the first Cluster are read (Info, Tracks,
/// SeekHead, Cues); Cues the head does not hold are read where the SeekHead points. Every CueClusterPosition (relative to
/// the Segment's body) must begin a Cluster. `None` when the file has no usable Cues (the caller opens it whole).
pub(crate) fn parse_index(f: &mut Fetch, opts: &crate::OpenOptions) -> Result<Option<IndexedOpen>, Error> {
    let (format, seg) = segment(f)?;
    // DEMUX-READ-SPANS (SR1424): over a face's source (`lazy`) the open reads no header per Cluster: every position is
    // bounded now, the first and the last read as Clusters, the rest checked by their span's load; over bytes, eager.
    let lazy = !f.is_mem();
    let mut scale: u64 = 1_000_000;
    let mut duration_ticks: Option<f64> = None;
    let mut tracks: Vec<TrackState> = Vec::new();
    let mut cues: Option<El> = None;
    let mut cues_start: Option<usize> = None;
    let mut cues_at: Option<usize> = None;
    let mut first_cluster: Option<usize> = None;
    let mut p = seg.body;
    while p < seg.end {
        let e = el_at(f, p, seg.end)?;
        match e.id {
            ID_INFO => {
                let r = f.region(p, e.end - p, "Info")?;
                info(&r, &rel(&e, p), &mut scale, &mut duration_ticks)?
            }
            ID_TRACKS => {
                let r = f.region(p, e.end - p, "Tracks")?;
                track_entries(&r, &rel(&e, p), &mut tracks)?
            }
            ID_SEEK_HEAD => {
                let data = f.region(p, e.end - p, "SeekHead")?;
                // DEMUXSIZE (SR10603): a hint: one that cannot be read, or points at something else, is passed over
                for (id, pos) in seek_entries(&data, &rel(&e, p)).unwrap_or_default() {
                    if id == ID_CUES as u64 {
                        cues_at = pos.and_then(|x| seg.body.checked_add(x as usize));
                    }
                }
            }
            ID_CUES => {
                cues = Some(e);
                cues_start = Some(p);
            }
            ID_CLUSTER => {
                first_cluster = Some(p);
                break;
            }
            _ => {}
        }
        if e.unknown {
            return Ok(None);
        }
        p = e.end;
    }
    let Some(first_cluster) = first_cluster else { return Ok(None) };
    if cues.is_none() {
        if let Some(at) = cues_at.filter(|&at| at < seg.end) {
            if let Some(e) = soft(el_at(f, at, seg.end))?.filter(|e| e.id == ID_CUES && !e.unknown) {
                cues = Some(e);
                cues_start = Some(at);
            }
        }
    }
    let (Some(cues), Some(cs)) = (cues, cues_start) else {
        // DEMUX-MKV-NOCUES (SR1474): no Cues: open by the head when the caller opted in, else the whole walk (today's)
        return if opts.cueless_lazy || opts.by_cluster { probed_open(f, opts, format, seg.end, seg.unknown, first_cluster, scale, duration_ticks, tracks, Vec::new()) } else { Ok(None) };
    };
    if opts.by_cluster {
        // DEMUXSIZE (SR10603): the Cues are hints there: what cannot be read of them is not used
        let index = match cue_hints(f, &cues, cs, &seg, first_cluster, scale, &tracks) {
            Err(e @ Error::Read(_)) => return Err(e),
            r => r.unwrap_or_default(),
        };
        return probed_open(f, opts, format, seg.end, seg.unknown, first_cluster, scale, duration_ticks, tracks, index);
    }
    let data = f.region(cs, cues.end - cs, "Cues")?;
    let cues = rel(&cues, cs);

    let mut index: Vec<IndexPoint> = Vec::new();
    for cp in kids(&data, cues.body, cues.end)?.iter().filter(|x| x.id == ID_CUE_POINT) {
        let (time, at) = cue_point(&data, cp)?;
        let Some(time) = time else { continue };
        for (trk, rel) in at {
            let Some(ti) = tracks.iter().position(|t| t.track.id as u64 == trk) else { continue };
            let pos = seg.body.checked_add(rel as usize).ok_or(Error::Invalid("CueClusterPosition overflow"))?;
            if pos >= seg.end || pos < first_cluster {
                return Ok(None);
            }
            if !lazy && !is_cluster(f, pos, seg.end)? {
                return Ok(None);
            }
            crate::put(&mut index, IndexPoint { track_index: ti, pts_ns: (time as i64).saturating_mul(scale as i64), pos: pos as u64 })?;
        }
    }
    if index.is_empty() {
        return Ok(None);
    }
    if lazy {
        let (lo, hi) = index.iter().fold((u64::MAX, 0u64), |(lo, hi), x| (lo.min(x.pos), hi.max(x.pos)));
        for at in [lo, hi] {
            if !is_cluster(f, at as usize, seg.end)? {
                return Ok(None);
            }
        }
    }
    let mut starts: Vec<u64> = index.iter().map(|x| x.pos).collect();
    starts.sort_unstable();
    starts.dedup();
    if starts[0] > first_cluster as u64 {
        starts.insert(0, first_cluster as u64);
    }
    let spans: Vec<(u64, u64)> =
        starts.iter().enumerate().map(|(i, &a)| (a, starts.get(i + 1).copied().unwrap_or(seg.end as u64))).collect();

    let declared = duration_ticks.map(|d| round_f64(d * scale as f64));
    let sp = Spans {
        seg_end: seg.end,
        scale,
        tracks: tracks.iter().map(|t| t.track.bare()).collect(),
        default_durations: tracks.iter().map(|t| t.default_duration).collect(),
        declared,
        probe: None,
    };
    let n = tracks.len();
    let parsed = Parsed {
        format,
        tracks: tracks.into_iter().map(|t| t.track).collect(),
        samples: alloc::vec![Vec::new(); n],
        declared_duration_ns: declared,
        edits: alloc::vec![Vec::new(); n],
    };
    Ok(Some(IndexedOpen { parsed, index, spans, reader: SpanReader::Mkv(sp), visits: Vec::new(), scanned_ns: None }))
}

/// DEMUXSIZE (SR10603): the Cues of a by-Cluster open: every point of a declared track that names a place among the Clusters. Whether
/// one is there is asked when a seek goes by it.
fn cue_hints(f: &mut Fetch, cues: &El, at: usize, seg: &El, first_cluster: usize, scale: u64, tracks: &[TrackState]) -> Result<Vec<IndexPoint>, Error> {
    let data = f.region(at, cues.end - at, "Cues")?;
    let cues = rel(cues, at);
    let mut index = Vec::new();
    let mut p = cues.body;
    while p < cues.end {
        let cp = read_el(&data, p, cues.end)?;
        p = cp.end;
        if cp.id != ID_CUE_POINT {
            continue;
        }
        let (time, at) = cue_point(&data, &cp)?;
        let Some(time) = time else { continue };
        for (trk, rel) in at {
            let Some(ti) = tracks.iter().position(|t| t.track.id as u64 == trk) else { continue };
            let pos = (seg.body as u64).saturating_add(rel);
            if pos >= first_cluster as u64 && pos < seg.end as u64 {
                crate::put(&mut index, IndexPoint { track_index: ti, pts_ns: (time.min(i64::MAX as u64) as i64).saturating_mul(scale as i64), pos })?;
            }
        }
    }
    Ok(index)
}

/// DEMUXSEEK (SR200): one span `[from, to)` of an indexed open — its Clusters through [`parse_cluster`] (a Cues, Tags or
/// Void child skipped), durations by [`fill_durations`] (the declared remainder only in the `last` span).
/// DEMUX-READ-SPANS (SR1424): the span must begin a Cluster (the lazy index rule's check), else [`NOT_A_CLUSTER`].
pub(crate) fn load_span(f: &mut Fetch, sp: &Spans, from: usize, to: usize, last: bool, room: &mut Room) -> Result<Vec<Vec<Sample>>, Error> {
    let mut ts: Vec<TrackState> = sp
        .tracks
        .iter()
        .zip(&sp.default_durations)
        .map(|(t, &dd)| TrackState { track: t.clone(), default_duration: dd, samples: Vec::new(), has_duration: Vec::new() })
        .collect();
    if from >= sp.seg_end || !is_cluster(f, from, sp.seg_end)? {
        return Err(Error::Invalid(NOT_A_CLUSTER));
    }
    let mut p = from;
    while p < to.min(sp.seg_end) {
        let e = el_at(f, p, sp.seg_end)?;
        if e.id == ID_CLUSTER {
            let at = p;
            p = parse_cluster(f, &e, sp.seg_end, sp.scale, &mut ts, None, room, &mut 0, false)?;
            room.read(p - at)?; // DEMUXSIZE (SR10608)
        } else if e.unknown {
            return Err(Error::Unsupported("unknown-size element other than Segment/Cluster"));
        } else {
            p = e.end;
        }
    }
    let mut out = Vec::with_capacity(ts.len());
    for (i, mut t) in ts.into_iter().enumerate() {
        for s in t.samples.iter_mut() {
            s.track_index = i;
        }
        fill_durations(&mut t.samples, &t.has_duration, if last { sp.declared } else { None })?;
        out.push(t.samples);
    }
    Ok(out)
}

/// NLEPROBEHDR (SR226): a video track's Colour master (RFC 9559 §5.1.4.1.28.18): MatrixCoefficients 0x55B1,
/// Range 0x55B9 (1 broadcast = limited, 2 full; 0 unspecified and 3 "defined by matrix/transfer" say nothing),
/// TransferCharacteristics 0x55BA, Primaries 0x55BB (H.273 code points, 2 when absent), MaxCLL 0x55BC, MaxFALL 0x55BD, and
/// MasteringMetadata 0x55D0 (PrimaryR/G/B ChromaticityX/Y 0x55D1-0x55D6, WhitePointChromaticityX/Y 0x55D7/0x55D8,
/// LuminanceMax 0x55D9, LuminanceMin 0x55DA: floats, chromaticity 0..1 and cd/m², rounded to ST 2086 units). `None` when the
/// master does not parse.
fn colour_master(data: &[u8], e: &El) -> Option<crate::colour::Colour> {
    use crate::colour::{Colour, Light, Mastering};
    let code = |v: u64| u8::try_from(v).unwrap_or(2);
    let mut c = Colour { primaries: 2, transfer: 2, matrix: 2, full_range: None, mastering: None, light: None };
    let (mut cll, mut fall) = (None, None);
    for x in kids(data, e.body, e.end).ok()? {
        match x.id {
            0x55B1 => c.matrix = code(uint(data, &x).ok()?),
            0x55B9 => {
                c.full_range = match uint(data, &x).ok()? {
                    1 => Some(false),
                    2 => Some(true),
                    _ => None,
                }
            }
            0x55BA => c.transfer = code(uint(data, &x).ok()?),
            0x55BB => c.primaries = code(uint(data, &x).ok()?),
            0x55BC => cll = Some(uint(data, &x).ok()?.min(u16::MAX as u64) as u16),
            0x55BD => fall = Some(uint(data, &x).ok()?.min(u16::MAX as u64) as u16),
            0x55D0 => {
                let mut m = Mastering { primaries: [[0; 2]; 3], white: [0; 2], max_lum: 0, min_lum: 0 };
                for y in kids(data, x.body, x.end).ok()? {
                    let v = float(data, &y).ok()?;
                    let xy = round_f64(v * 50_000.0).min(u16::MAX as u64) as u16;
                    let lum = round_f64(v * 10_000.0).min(u32::MAX as u64) as u32;
                    match y.id {
                        0x55D1..=0x55D6 => {
                            let i = (y.id - 0x55D1) as usize;
                            m.primaries[i / 2][i % 2] = xy;
                        }
                        0x55D7 => m.white[0] = xy,
                        0x55D8 => m.white[1] = xy,
                        0x55D9 => m.max_lum = lum,
                        0x55DA => m.min_lum = lum,
                        _ => {}
                    }
                }
                c.mastering = Some(m);
            }
            _ => {}
        }
    }
    if cll.is_some() || fall.is_some() {
        c.light = Some(Light { max_cll: cll.unwrap_or(0), max_fall: fall.unwrap_or(0) });
    }
    Some(c)
}

// STRIACHAPTERSMKV (LEDGER SR9096) / CHAPTERS-AT-SCAN (LEDGER SR1546): the Matroska chapters read back: `chapters.rs`.
mod chapters;
pub use chapters::chapters;
pub(crate) use chapters::chapters_in;

// ---- DEMUX-LYING (LEDGER SR1422): the times a lying file can overflow (named tail block) ----
// A block's time (Cluster Timestamp + the block's offset, then each laced frame's step) and a lace's sizes are
// checked: a file whose numbers do not fit is refused by name. A presentation gap is computed wide and clamped to u64
// (`gap`), exactly the old value wherever the old arithmetic did not overflow.

const OVER_BLOCK: &str = "block times overflow";
const OVER_LACE: &str = "EBML lace sizes overflow";

/// The non-negative gap from `a` to `b` in ns, computed in i128 and clamped to u64 (0 when `b` is earlier).
fn gap(a: i64, b: i64) -> u64 {
    (b as i128 - a as i128).clamp(0, u64::MAX as i128) as u64
}

// ---- DEMUX-READ-SPANS (LEDGER SR1424): the file walk through the window (named tail block) ----

/// The element whose header starts at `p` of the file (inside `[.., limit)`), read through the window.
fn el_at(f: &mut Fetch, p: usize, limit: usize) -> Result<El, Error> {
    el_head(f.get(p, (limit - p).min(12))?, p, limit)
}

/// An unsigned-integer element's value, its body read through the window (as [`uint`] in a region).
fn uint_at(f: &mut Fetch, e: &El) -> Result<u64, Error> {
    let n = e.end - e.body;
    if n > 8 {
        return Err(Error::Invalid("integer wider than 8 bytes"));
    }
    Reader::new(f.get(e.body, n)?).uint_n(n)
}

/// `e` (whose header starts at `p`) as the element of its own region.
fn rel(e: &El, p: usize) -> El {
    El { id: e.id, body: e.body - p, end: e.end - p, unknown: e.unknown }
}

/// True when `p` begins a Cluster (its ID read through the window).
fn is_cluster(f: &mut Fetch, p: usize, end: usize) -> Result<bool, Error> {
    match read_id(&mut Reader::new(f.get(p, (end - p).min(4))?)) {
        Ok(id) => Ok(id == ID_CLUSTER),
        Err(_) => Ok(false),
    }
}

/// One (Simple)Block of the file through [`block`]: in memory the whole block; over a source its first [`crate::at::PEEK`]
/// bytes, then (a lace table longer than that) up to [`LACE_MAX`] as a region (capped by the open's `head_max` too).
#[allow(clippy::too_many_arguments)]
fn block_at(f: &mut Fetch, from: usize, to: usize, cluster_ts: u64, scale: u64, key: Option<bool>, dur: Option<u64>, tracks: &mut [TrackState], room: &mut Room) -> Result<Option<usize>, Error> {
    let total = to - from;
    if f.is_mem() {
        let b = f.region(from, total, "block")?;
        return block(&b, from, total, cluster_ts, scale, key, dur, tracks, room);
    }
    let first = {
        let h = f.get(from, total.min(crate::at::PEEK))?;
        block(h, from, total, cluster_ts, scale, key, dur, tracks, room)
    };
    match first {
        Err(Error::Truncated) if total > crate::at::PEEK => {
            let n = total.min(LACE_MAX);
            let h = f.region(from, n, "lace table")?;
            match block(&h, from, total, cluster_ts, scale, key, dur, tracks, room) {
                Err(Error::Truncated) if total > n => Err(Error::Unsupported("Matroska lace table longer than 256 KiB")),
                r => r,
            }
        }
        r => r,
    }
}

/// The most of a block read to find its lace table over a source.
const LACE_MAX: usize = 256 * 1024;

/// The lazy index rule's refusal: a span the Cues name does not begin a Cluster.
pub(crate) const NOT_A_CLUSTER: &str = "the index names a position that holds no Cluster";

// ---- DEMUX-MKV-NOCUES (LEDGER SR1474 / SR1475): a Matroska without Cues opens by its head (named tail block) ----

/// SR1474: blocks a duration peek reads of the next Cluster at most.
const PEEK_BLOCKS: usize = 64;
/// SR1475: a cue-less open found Clusters whose Timestamps go back: its probe index is not to be trusted.
pub(crate) const CLUSTERS_OUT_OF_ORDER: &str = "a Cluster's Timestamp goes back: the cue-less probe cannot place it";
const ID_CRC32: u32 = 0xBF;
const ID_VOID: u32 = 0xEC;
const ID_POSITION: u32 = 0xA7;
const ID_PREV_SIZE: u32 = 0xAB;

/// SR1474: one Cluster a cue-less open has validated: where it starts, its Timestamp (ticks), where it ends (`None`: an
/// unknown-size Cluster whose end is found by parsing it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Visit {
    pub pos: u64,
    pub ts: u64,
    pub end: Option<u64>,
}

/// SR1474: a cue-less open's caps (from [`crate::OpenOptions`]) and the track numbers a Block may name.
#[derive(Clone)]
pub(crate) struct Probe {
    pub window: usize,
    pub max: u64,
    pub numbers: Vec<u64>,
    /// DEMUXSIZE (SR10603): a by-Cluster open ([`crate::OpenOptions::by_cluster`]): a Cluster where the one before it ends is one whatever
    /// its first block is, as the whole walk takes it; and damage is passed over, not the end.
    pub trust: bool,
    /// Damage was passed over ([`crate::Demuxer::damage`]): one record for every reader of the open.
    pub hurt: Damage,
    /// DEMUXSIZE (SR10603): recordings put end to end: where each after the first begins, by position, and what its times are moved by.
    pub parts: Vec<Part>,
    /// The first recording's tracks: one behind it is played on when its own are the same ([`other_kind`]).
    pub kinds: Arc<Vec<Track>>,
}

/// One of several recordings in a file: its head's byte, and the ticks that put its times behind those of the one before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Part {
    pub pos: u64,
    pub shift: i64,
}

/// The most joins an open keeps; and those it looks for before the film is played.
const PARTS_MAX: usize = 1 << 14;
const PARTS_OPEN: usize = 64;
/// Clusters' times do not go back by more than this, nor does a recording that keeps its times begin later than this after the one before (ns).
const APART_NS: u64 = 5_000_000_000;
/// How many Clusters after one whose time leaps are asked whether it is so.
const AHEAD: usize = 4;

impl Spans {
    fn trust(&self) -> bool {
        self.probe.as_ref().is_some_and(|p| p.trust)
    }
    /// The ticks the times at byte `pos` are moved by.
    fn shift(&self, pos: u64) -> i64 {
        let Some(p) = self.probe.as_ref() else { return 0 };
        p.parts.partition_point(|x| x.pos <= pos).checked_sub(1).map_or(0, |i| p.parts[i].shift)
    }
    /// The film's time of the time `ts` stated at `pos`.
    fn film(&self, pos: u64, ts: u64) -> u64 {
        (ts as i128 + self.shift(pos) as i128).clamp(0, u64::MAX as i128) as u64
    }
    /// More than one recording is known.
    fn parted(&self) -> bool {
        self.probe.as_ref().is_some_and(|p| !p.parts.is_empty())
    }
    fn apart(&self) -> u64 {
        (APART_NS / self.scale.max(1)).max(1)
    }
    /// A recording's head was met at `head`, before the Cluster `v`; the film's time was `ended` (ns) there. What was known of the bytes
    /// after it is not any more. `v` with its time in the film.
    pub(crate) fn join(&mut self, head: u64, v: Visit, ended: i64) -> Visit {
        let own = (v.ts as i128 - self.shift(v.pos) as i128).max(0);
        let (end, apart) = ((ended.max(0) as u64).div_ceil(self.scale.max(1)) as i128, self.apart() as i128);
        let shift = if (end..=end + apart).contains(&own) { 0 } else { (end - own).clamp(i64::MIN as i128, i64::MAX as i128) as i64 };
        if let Some(p) = self.probe.as_mut() {
            p.parts.truncate(p.parts.partition_point(|x| x.pos < head));
            if p.parts.len() < PARTS_MAX && crate::put(&mut p.parts, Part { pos: head, shift }).is_ok() {
                return Visit { ts: self.film(v.pos, own as u64), ..v };
            }
        }
        v
    }
    /// Where the film ends before the file does: a recording of another kind begins there ([`other_kind`]), whichever reader of the open met it.
    pub(crate) fn cut(&self) -> Option<usize> {
        self.probe.as_ref()?.hurt.cut()
    }
    /// The Segment ends at the cut.
    pub(crate) fn heed_cut(&mut self) {
        self.seg_end = self.cut().map_or(self.seg_end, |c| c.min(self.seg_end));
    }
    /// A recording known to begin at `head`.
    pub(crate) fn joined_at(&self, head: u64) -> bool {
        self.probe.as_ref().is_some_and(|p| p.parts.binary_search_by_key(&head, |x| x.pos).is_ok())
    }
    /// The bytes `from..to` were passed over.
    fn hurt(&self, from: usize, to: usize) {
        if let Some(p) = &self.probe {
            p.hurt.add(from as u64, to as u64, self.seg_end as u64);
        }
    }
}

/// DEMUXSIZE (SR10603): the damage a by-Cluster open and every [`crate::Demuxer::share`] of it passed over. Reading it twice adds nothing.
/// And what of it ONE reader went past ([`Damage::here`]).
#[derive(Clone, Default, Debug)]
pub struct Damage(Arc<(AtomicBool, AtomicU64, AtomicU64)>, Arc<Here>);

/// One reader's way: where the damage it met begins (the last [`HERE`] places, each as its byte + 1), its first packet since it was
/// sought (the same; 0: none yet), and whether a packet after such a place, or the end, was handed out since.
#[derive(Default, Debug)]
struct Here {
    met: [AtomicU64; HERE],
    n: AtomicUsize,
    first: AtomicU64,
    past: AtomicBool,
}
/// More than the places one Cluster, or the way to the next, can have between two packets of a file that is still played.
const HERE: usize = 16;

impl Damage {
    /// The same record for a reader of its own: what is known of the file, and nothing gone past.
    pub(crate) fn share(&self) -> Damage {
        let new = Here { n: AtomicUsize::new(self.1.n.load(Relaxed)), ..Here::default() };
        new.met.iter().zip(&self.1.met).for_each(|(a, b)| a.store(b.load(Relaxed), Relaxed));
        Damage(self.0.clone(), Arc::new(new))
    }
    /// The reader goes to another place.
    pub(crate) fn sought(&self) {
        self.1.first.store(0, Relaxed);
        self.1.past.store(false, Relaxed);
    }
    /// The reader hands out the bytes at `pos`; `None`: it is at the end.
    pub(crate) fn goes_by(&self, pos: Option<u64>) {
        let (h, at) = (&*self.1, pos.map_or(u64::MAX, |p| p + 1));
        let _ = h.first.compare_exchange(0, at, Relaxed, Relaxed);
        if h.n.load(Relaxed) > 0 {
            let first = h.first.load(Relaxed);
            if h.met.iter().map(|m| m.load(Relaxed)).any(|m| m > first && m <= at) {
                h.past.store(true, Relaxed);
            }
        }
    }
    /// This reader itself went past damage since it was last sought: not what lies before the place it was sought to, nor what it
    /// has read ahead of its packets, nor what another reader met.
    pub fn here(&self) -> bool {
        self.1.past.load(Relaxed)
    }
    fn add(&self, from: u64, to: u64, file: u64) {
        if self.1.met.iter().all(|m| m.load(Relaxed) != from + 1) {
            self.1.met[self.1.n.fetch_add(1, Relaxed) % HERE].store(from + 1, Relaxed);
        }
        // the 64ths of the file whose middle was passed over
        let part = |i: u64| (file as u128 * (2 * i as u128 + 1) / 128) as u64;
        let bits = (0..64).filter(|&i| (from..to).contains(&part(i))).fold(0u64, |b, i| b | 1 << i);
        self.0.1.fetch_or(bits, Relaxed);
        self.0.0.store(true, Relaxed);
    }
    /// Damage was met.
    pub fn any(&self) -> bool {
        self.0.0.load(Relaxed)
    }
    /// A part of the film is missing, whatever its bytes were.
    pub fn note(&self) {
        self.0.0.store(true, Relaxed);
        self.1.past.store(true, Relaxed);
    }
    /// The film ends before the file does: what follows is another recording, whose tracks are not this one's.
    pub fn other_kind(&self) -> bool {
        self.cut().is_some()
    }
    /// (Kept as its distance from the top, so that 0 is none.)
    fn cut(&self) -> Option<usize> {
        Some(self.0.2.load(Relaxed)).filter(|&c| c > 0).map(|c| (u64::MAX - c) as usize)
    }
    fn cut_at(&self, pos: usize) {
        self.0.2.fetch_max(u64::MAX - pos as u64, Relaxed);
    }
    /// More than a tenth of the file was passed over.
    pub fn much(&self) -> bool {
        self.0.1.load(Relaxed).count_ones() > 6
    }
}

/// Bytes that are not what they should be: not a fault of the source, nor a limit of this crate.
fn damage(e: &Error) -> bool {
    matches!(e, Error::Invalid(_) | Error::Truncated)
}

/// Read errors pass; every other refusal of a candidate is "not a Cluster here".
fn soft<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(e @ Error::Read(_)) => Err(e),
        Err(_) => Ok(None),
    }
}

/// SR1474 / SR1475 (C4): does `p` begin a Cluster? All of: the Cluster ID; a well-formed size inside the Segment (or
/// unknown); a Timestamp (1-8 bytes) as the first child after any CRC-32 / Void / Position / PrevSize; the first
/// SimpleBlock or BlockGroup's Block after it parses and names a track the file declares; and, for a known size ending
/// before the Segment's end, a Segment-level element right after it. A candidate failing any is not a Cluster.
pub(crate) fn cluster_at(f: &mut Fetch, p: usize, sp: &Spans) -> Result<Option<Visit>, Error> {
    cluster_in(f, p, sp, false)
}

/// [`cluster_at`] for a candidate a `scan` met: what follows it is peeked at, the window left on the bytes being scanned.
fn cluster_in(f: &mut Fetch, p: usize, sp: &Spans, scan: bool) -> Result<Option<Visit>, Error> {
    let Some(pr) = sp.probe.as_ref() else { return Ok(None) };
    let seg_end = sp.seg_end;
    if p.saturating_add(4) > seg_end {
        return Ok(None);
    }
    let Some(cl) = soft(el_at(f, p, seg_end))? else { return Ok(None) };
    if cl.id != ID_CLUSTER {
        return Ok(None);
    }
    let lim = cl.end;
    let (mut q, mut ts, mut block) = (cl.body, None, false);
    for _ in 0..8 {
        if q >= lim {
            break;
        }
        f.spend()?;
        let Some(c) = soft(el_at(f, q, lim))? else { return Ok(None) };
        if c.unknown {
            return Ok(None);
        }
        match c.id {
            ID_CLUSTER_TIMESTAMP if ts.is_none() => {
                if !(1..=8).contains(&(c.end - c.body)) {
                    return Ok(None);
                }
                let Some(v) = soft(uint_at(f, &c))? else { return Ok(None) };
                ts = Some(v);
            }
            ID_CRC32 | ID_VOID | ID_POSITION | ID_PREV_SIZE => {}
            ID_SIMPLE_BLOCK | ID_BLOCK_GROUP if ts.is_some() => {
                let body = if c.id == ID_SIMPLE_BLOCK {
                    c.body
                } else {
                    let Some(b) = soft(el_at(f, c.body, c.end))? else { return Ok(None) };
                    if b.id != ID_BLOCK {
                        return Ok(None);
                    }
                    b.body
                };
                let n = (c.end - body).min(8);
                let Some(h) = soft(f.get(body, n).map(|b| b.to_vec()))? else { return Ok(None) };
                let Ok((trk, _)) = read_vint(&mut Reader::new(&h)) else { return Ok(None) };
                if !pr.numbers.contains(&trk) {
                    return Ok(None);
                }
                block = true;
                break;
            }
            _ => return Ok(None),
        }
        q = c.end;
    }
    let (Some(ts), true) = (ts, block) else { return Ok(None) };
    let end = if cl.unknown {
        None
    } else {
        if cl.end < seg_end {
            let n = (seg_end - cl.end).min(4);
            let b = if scan && pr.trust {
                f.peek::<HEAD>(cl.end).map(|(b, _)| [b[0], b[1], b[2], b[3]])
            } else if scan {
                f.peek::<4>(cl.end).map(|(b, _)| b)
            } else { f.get(cl.end, n).map(|g| { let mut b = [0; 4]; b[..n].copy_from_slice(g); b }) };
            let Some(b) = soft(b)? else { return Ok(None) };
            if !read_id(&mut Reader::new(&b[..n])).is_ok_and(|id| SEGMENT_CHILDREN.contains(&id) || pr.trust && (id == ID_EBML || id == ID_SEGMENT)) {
                return Ok(None);
            }
        }
        Some(cl.end as u64)
    };
    let ts = match end.filter(|_| pr.trust) {
        Some(e) => false_time(f, sp, ts, e as usize, None)?.unwrap_or(ts),
        None => ts,
    };
    Ok(Some(Visit { pos: p as u64, ts: sp.film(p as u64, ts), end }))
}

/// The bytes of a Cluster's head up to its time.
const HEAD: usize = 40;

/// The time the Cluster at `p` states (its first child but for a CRC-32 or a small Void), and where it ends; `None`: no such one is there.
fn head_time(f: &mut Fetch, sp: &Spans, p: usize) -> Result<Option<(u64, Option<usize>)>, Error> {
    if p.saturating_add(4) > sp.seg_end {
        return Ok(None);
    }
    let (b, n) = f.peek::<HEAD>(p)?;
    let b = &b[..n];
    let head = |q: usize| -> Option<(u32, u64, usize)> {
        let mut r = Reader::new(b.get(q..)?);
        let id = read_id(&mut r).ok()?;
        let (size, _) = read_vint(&mut r).ok()?;
        Some((id, size, q + r.pos()))
    };
    let Some((ID_CLUSTER, size, mut q)) = head(0) else { return Ok(None) };
    let end = if size == UNKNOWN { None } else { usize::try_from(size).ok().and_then(|s| (p + q).checked_add(s)) };
    while let Some((id, size, body)) = head(q) {
        match id {
            ID_CLUSTER_TIMESTAMP if (1..=8).contains(&size) => {
                return Ok(b.get(body..body + size as usize).map(|v| (v.iter().fold(0, |a, &x| a << 8 | x as u64), end)));
            }
            ID_CRC32 | ID_VOID | ID_POSITION | ID_PREV_SIZE if size < HEAD as u64 => q = body + size as usize,
            _ => break,
        }
    }
    Ok(None)
}

/// DEMUXSIZE (SR10603): is the time `ts` of a Cluster that ends at `end` a false one, held against the Clusters around it? Then the time of
/// the next one that is not. `before`: when the film before it ended, if that is known. (All in the ticks of its own recording.) A time
/// that leaps ahead is believed when the Clusters after it go on from there; one that falls back, when they do.
fn false_time(f: &mut Fetch, sp: &Spans, ts: u64, end: usize, before: Option<u64>) -> Result<Option<u64>, Error> {
    let far = sp.apart();
    let past = |a: u64, b: u64| a > b.saturating_add(far); // a is far later than b
    let Some((n, mut at)) = head_time(f, sp, end)? else { return Ok(None) };
    match before {
        Some(b) if past(b, ts) => Ok((!past(b, n) && !past(n, b.saturating_add(SPAN))).then_some(n)),
        Some(b) if past(ts, b) => {
            let mut n = Some(n);
            for _ in 0..AHEAD {
                let Some(t) = n else { break };
                if past(ts, t) && !past(b, t) {
                    return Ok(Some(t));
                }
                n = match at {
                    Some(e) => head_time(f, sp, e)?.map(|(t, e)| {
                        at = e;
                        t
                    }),
                    None => None,
                };
            }
            Ok(None)
        }
        Some(_) => Ok(None),
        None if past(ts, n) && n > far => {
            // this one or the next: the one after says; a time near 0 is another recording's beginning
            let after = match at {
                Some(e) => head_time(f, sp, e)?,
                None => None,
            };
            Ok(after.is_some_and(|(t, _)| past(ts, t)).then_some(n))
        }
        None => Ok(None),
    }
}

/// The ticks a Cluster's Blocks can lie apart: their times are 16 bits.
const SPAN: u64 = 1 << 16;

/// DEMUXSIZE (SR10603): is the recording whose head begins at `head`, its Segment `seg`, of another kind than the first one: other tracks, or
/// other settings of theirs? No packet of it may reach the first one's decoders then, and the film ends at `head`. One whose tracks
/// cannot be read is.
fn other_kind(f: &mut Fetch, sp: &Spans, head: usize, seg: &El) -> Result<bool, Error> {
    let Some(pr) = sp.probe.as_ref().filter(|p| p.trust) else { return Ok(false) };
    let (mut scale, mut tracks, mut p) = (1_000_000, Vec::new(), seg.body);
    for _ in 0..64 {
        let Some(e) = soft(el_at(f, p, seg.end))?.filter(|e| !e.unknown && e.id != ID_CLUSTER) else { break };
        if e.id == ID_INFO || e.id == ID_TRACKS {
            let Some(r) = soft(f.region(p, e.end - p, "Tracks"))? else { break };
            let read = if e.id == ID_INFO { info(&r, &rel(&e, p), &mut scale, &mut None) } else { track_entries(&r, &rel(&e, p), &mut tracks) };
            if read.is_err() {
                break;
            }
        }
        p = e.end;
    }
    let played = |t: &Track| matches!(t.kind, TrackKind::Video | TrackKind::Audio);
    let same = scale == sp.scale
        && pr.kinds.iter().all(|a| !played(a) || tracks.iter().any(|b| b.track.id == a.id))
        && tracks.iter().all(|b| pr.kinds.iter().filter(|a| a.id == b.track.id).all(|a| same_kind(a, &b.track)));
    if !same {
        pr.hurt.cut_at(head);
    }
    Ok(!same)
}

/// One decoder, as it was opened for `a`, takes the packets of both.
fn same_kind(a: &Track, b: &Track) -> bool {
    let form = |t: &Track| (t.kind, t.width, t.height, t.sample_rate, t.channels);
    form(a) == form(b) && a.codec == b.codec && a.codec_name == b.codec_name && a.frame_prefix == b.frame_prefix && settings(a) == settings(b)
}

/// A track's private settings: a FLAC's without its frames' sizes, its length and its sum, which are each recording's own.
fn settings(t: &Track) -> (&[u8], &[u8], u8) {
    match t.config.get(..42) {
        Some(c) if t.codec_name == "A_FLAC" && c.starts_with(b"fLaC") => (&c[8..12], &c[18..21], c[21] >> 4),
        _ => (&t.config, &[], 0),
    }
}

/// DEMUXSIZE (SR10603): where in `[from, to)` another recording's head begins: an EBML element, and a Segment after it. Whole elements are
/// passed over by their sizes; only what is none is looked through.
pub(crate) fn head_in(f: &mut Fetch, from: usize, to: usize) -> Result<Option<usize>, Error> {
    let to = to.min(f.len());
    let mut p = from.min(to);
    while let Some(e) = soft(el_at(f, p, to))?.filter(|e| !e.unknown || e.id == ID_SEGMENT) {
        p = match e.id {
            ID_EBML if recording(f, p)?.is_some() => return Ok(Some(p)),
            ID_SEGMENT => e.body,
            id if SEGMENT_CHILDREN.contains(&id) || matches!(id, ID_EBML | ID_VOID | ID_CRC32) => e.end,
            _ => break,
        };
    }
    while p.saturating_add(4) <= to {
        let n = (to - p).min(crate::at::READ_AHEAD);
        let hits: Vec<usize> = {
            let b = f.region(p, n, "a recording's head")?;
            let mut v = Vec::new();
            for i in (0..=n - 4).filter(|&i| b[i..i + 4] == ID_EBML.to_be_bytes()) {
                crate::put(&mut v, p + i)?;
            }
            v
        };
        for h in hits {
            if recording(f, h)?.is_some() {
                return Ok(Some(h));
            }
        }
        p += n - 3;
    }
    Ok(None)
}

/// The Segment of the recording whose EBML header is at `p`.
fn recording(f: &mut Fetch, p: usize) -> Result<Option<El>, Error> {
    let len = f.len();
    let Some(mut e) = soft(el_at(f, p, len))?.filter(|e| e.id == ID_EBML && !e.unknown && e.end - e.body < 4096) else { return Ok(None) };
    for _ in 0..4 {
        let Some(n) = soft(el_at(f, e.end, len))? else { return Ok(None) };
        match n.id {
            ID_SEGMENT => return Ok(Some(n)),
            ID_VOID | ID_CRC32 if !n.unknown => e = n,
            _ => return Ok(None),
        }
    }
    Ok(None)
}

/// DEMUXSIZE (SR10603): the most Clusters a cue-less open remembers (4,194,304 of 56 bytes, asked fallibly).
pub(crate) const VISITS_MAX: usize = 1 << 22;

/// SR1475: the first validated Cluster starting in `[from, to)`, scanned in `window`-byte reads (each candidate ID
/// validated by [`cluster_at`]); past `max` bytes scanned the load is refused by name.
/// DEMUXSIZE (SR10603): `near`: another Cluster was just found, so the first read is a [`crate::at::PEEK`] and each one after
/// it four times the last, up to the window: a run of small Clusters costs what it is long, not a window each.
pub(crate) fn resync(f: &mut Fetch, from: usize, to: usize, sp: &Spans, near: bool) -> Result<Option<Visit>, Error> {
    let mut found = Vec::new();
    scan(f, from, to, sp, near, true, &mut found)?;
    Ok(found.pop())
}

/// The validated Clusters starting in `[from, to)`, into `found`: the `first` one, or each after the last one's end.
fn scan(f: &mut Fetch, from: usize, to: usize, sp: &Spans, near: bool, first: bool, found: &mut Vec<Visit>) -> Result<(), Error> {
    let Some(pr) = sp.probe.as_ref() else { return Ok(()) };
    // DEMUXSIZE (SR10603): by Cluster no size of Cluster is too long: the search goes on to `to`
    let (window, max) = (pr.window.max(64), if pr.trust { u64::MAX } else { pr.max });
    let mut ask = if near { crate::at::PEEK.min(window) } else { window };
    let to = to.min(sp.seg_end);
    let (mut p, mut since) = (from, from);
    while p.saturating_add(4) <= to {
        if p.saturating_sub(since) as u64 > max {
            return Err(Error::Invalid(NOT_A_CLUSTER));
        }
        let n = (to - p + 3).min(ask).min(sp.seg_end - p);
        ask = ask.saturating_mul(4).min(window);
        if n < 4 {
            break;
        }
        let buf = f.region(p, n, "resync window")?;
        let (mut i, mut next) = (0usize, p + n - 3);
        while i <= n - 4 {
            let Some(k) = buf[i..=n - 4].iter().position(|&b| b == 0x1F) else { break };
            i += k;
            if buf[i..i + 4] == [0x1F, 0x43, 0xB6, 0x75] && p + i < to {
                if let Some(v) = cluster_in(f, p + i, sp, true)? {
                    found_one(found, v)?;
                    if first {
                        return Ok(());
                    }
                    since = match v.end {
                        Some(e) if (e as usize) < to => e as usize,
                        _ => p + i + 4,
                    };
                    if since > p + n - 4 {
                        next = since;
                        break;
                    }
                    i = since - p;
                    continue;
                }
            }
            i += 1;
        }
        p = next;
    }
    Ok(())
}

/// SR1474: the next Cluster at or after `pos` by the Segment's own sizes (the full walk's rule: a Cluster where an element
/// ends; Cues, Tags, Void skipped); `None` at the Segment's end or an unknown-size non-Cluster.
/// By Cluster ([`Probe::trust`]) damage in the way is passed over, up to the next Cluster there is.
/// `ended`: the film's time (ns) at `pos`, when it is known: whether what lies behind the last Cluster is missed.
pub(crate) fn next_visit(f: &mut Fetch, sp: &Spans, pos: usize, ended: Option<i64>) -> Result<Option<Visit>, Error> {
    let mut at = pos;
    let met = step(f, sp, &mut at);
    if sp.cut().is_some_and(|c| at >= c) {
        return Ok(None); // the film ends there
    }
    match met {
        Err(e) if !sp.trust() || !damage(&e) => Err(e),
        Ok(None) if sp.trust() && at.saturating_add(4) <= sp.seg_end => over_damage(f, sp, at, ended),
        Err(_) => over_damage(f, sp, at, ended),
        r => r,
    }
}

/// The next Cluster after the damaged bytes at `at`.
fn over_damage(f: &mut Fetch, sp: &Spans, at: usize, ended: Option<i64>) -> Result<Option<Visit>, Error> {
    let v = resync(f, at, sp.seg_end, sp, true)?;
    let to = match v {
        Some(v) => head_in(f, at, v.pos as usize)?.unwrap_or(v.pos as usize),
        None if missed(f, sp, at, ended)? => sp.seg_end,
        None => at,
    };
    if to > at {
        sp.hurt(at, to);
    }
    let other = match recording(f, to)? {
        Some(seg) if v.is_some() => other_kind(f, sp, to, &seg)?,
        _ => false,
    };
    Ok(v.filter(|_| !other))
}

/// No Cluster begins in the bytes from `at` to the end: is a part of the film missing there? What some tool put behind a whole film is no
/// damage. The film's stated length tells; where it states none, more bytes than a tag has. Zeros are never.
fn missed(f: &mut Fetch, sp: &Spans, at: usize, ended: Option<i64>) -> Result<bool, Error> {
    let Some(ended) = ended else { return Ok(false) };
    let short = match sp.declared {
        Some(d) if sp.shift(at as u64) == 0 && !sp.parted() => (ended.max(0) as u64).saturating_add(APART_NS / 5) < d,
        _ => sp.seg_end - at > (sp.seg_end / 16).clamp(TAIL, 16 * TAIL),
    };
    Ok(short && !f.all_zero(at)?)
}
const TAIL: usize = 64 * 1024;

/// [`next_visit`] to the first element that is not well formed: `pos` is where it is.
fn step(f: &mut Fetch, sp: &Spans, pos: &mut usize) -> Result<Option<Visit>, Error> {
    while pos.saturating_add(4) <= sp.seg_end { // DEMUXSIZE (SR10606): a span not yet read may have no end (u64::MAX)
        let Some(e) = soft(el_at(f, *pos, sp.seg_end))? else { return Ok(None) };
        if e.id == ID_CLUSTER {
            if let Some(v) = cluster_at(f, *pos, sp)? {
                return Ok(Some(v));
            }
            if !sp.trust() {
                return Err(Error::Invalid(NOT_A_CLUSTER));
            }
            if let Some(ts) = cluster_ts(f, &e)? {
                let ts = if e.unknown { ts } else { false_time(f, sp, ts, e.end, None)?.unwrap_or(ts) };
                return Ok(Some(Visit { pos: *pos as u64, ts: sp.film(*pos as u64, ts), end: (!e.unknown).then_some(e.end as u64) }));
            }
            if e.unknown {
                return Err(Error::Invalid(NOT_A_CLUSTER));
            }
            if e.end > e.body {
                sp.hurt(*pos, e.end); // a Cluster that states no time cannot be played
            }
        }
        if sp.trust() {
            // DEMUXSIZE (SR10603): recordings put end to end: the next one's head is passed over and its Segment gone into
            if e.id == ID_SEGMENT {
                if other_kind(f, sp, *pos, &e)? {
                    return Ok(None);
                }
                *pos = e.body;
                continue;
            }
            let known = SEGMENT_CHILDREN.contains(&e.id) || matches!(e.id, ID_EBML | ID_VOID | ID_CRC32);
            if !known && (e.unknown || !begins(f, e.end, sp.seg_end, false)?) {
                return Ok(None); // damage that looks like an element
            }
        }
        if e.unknown {
            return Ok(None);
        }
        *pos = e.end;
    }
    Ok(None)
}

/// The Timestamp of the Cluster `e`, among its first children.
fn cluster_ts(f: &mut Fetch, e: &El) -> Result<Option<u64>, Error> {
    let mut q = e.body;
    for _ in 0..16 {
        if q >= e.end {
            break;
        }
        let Some(c) = soft(el_at(f, q, e.end))? else { break };
        if c.id == ID_CLUSTER_TIMESTAMP {
            return soft(uint_at(f, &c));
        }
        if c.unknown {
            break;
        }
        q = c.end;
    }
    Ok(None)
}

/// SR1475: the validated Clusters starting before `before` and at or after `first`, scanned forward from `step` bytes back,
/// then from ever further until one is found: where that scan began, and all of them (DEMUXSIZE SR10603: it kept the last one
/// and scanned the rest again for the next step back).
pub(crate) fn visits_before(f: &mut Fetch, sp: &Spans, first: usize, before: usize, step: &mut usize, room: &mut Room) -> Result<(usize, Vec<Visit>), Error> {
    loop {
        let start = before.saturating_sub(*step).max(first);
        room.read(before - start)?;
        let mut found = Vec::new();
        scan(f, start, before, sp, false, false, &mut found)?;
        if !found.is_empty() || start == first {
            return Ok((start, found));
        }
        *step = step.saturating_mul(2);
    }
}

/// SR1475: THE cue-less seek: the last Cluster whose Timestamp is at or before `target` (ticks). From the validated
/// `known` (by position, the first Cluster first): a neighbour is reached by its size (one header read); a far one by an
/// interpolated probe (the bytes per tick seen so far), then bisection, each probe resynced on a validated Cluster.
/// Every Cluster validated on the way is pushed to `found`.
/// DEMUXSIZE (SR10603), by Cluster ([`Probe::trust`]): Clusters of unknown size are bisected too; `start`, the Cluster the Cues name,
/// is where the search begins; a Timestamp that goes back is another recording's beginning, and the search stays in the one the
/// target was found in; a target past every time is the last Cluster of the file.
/// PROGRESS: a turn returns, or moves `lo` forward by a Cluster, or `hi` back by a byte or more. At most [`PROBES`] turns bisect.
pub(crate) fn probe_find(f: &mut Fetch, sp: &Spans, known: &[Visit], start: Option<Visit>, target: u64, found: &mut Vec<Visit>) -> Result<Visit, Error> {
    let trust = sp.trust();
    let to_end = trust && target >= i64::MAX as u64 / sp.scale.max(1);
    let first = known[0];
    // does `v`, after `lo`, end the stretch the target is in?
    let over = |v: &Visit, lo: &Visit| !to_end && (v.ts > target || trust && v.ts < lo.ts);
    let mut lo = first;
    let mut hi = None;
    if !trust {
        lo = known.iter().copied().filter(|v| v.ts <= target).next_back().unwrap_or(first);
        hi = known.iter().copied().find(|v| v.pos > lo.pos && v.ts > target);
    } else {
        if let Some(s) = start.filter(|s| s.ts <= target) {
            lo = s;
        } else if !to_end {
            for v in known.iter().take_while(|v| v.ts <= target) {
                if v.ts >= lo.ts {
                    lo = *v;
                }
            }
        }
        for v in &known[known.partition_point(|v| v.pos <= lo.pos)..] {
            if over(v, &lo) {
                hi = Some(*v);
                break;
            }
            lo = *v;
        }
    }
    // the nearest real Cluster past the target: `hi` may be a place no Cluster was found after
    let mut wall = hi;
    let mut probes = 0u32;
    loop {
        if trust && hi.is_some_and(|h| h.pos <= lo.pos) {
            hi = wall;
        }
        let hi_pos = hi.map_or(sp.seg_end as u64, |v| v.pos);
        let next_pos = lo.end.unwrap_or(lo.pos + 4);
        if next_pos >= hi_pos {
            break;
        }
        let (size, left) = (next_pos - lo.pos, hi_pos - next_pos);
        let near = match lo.end {
            Some(_) => left <= size.saturating_mul(4) || probes >= PROBES || trust && probes > 0 && by_steps(size, left),
            None => !trust || left <= NEAR || probes >= PROBES,
        };
        if near {
            let v = if lo.end.is_some() { next_visit(f, sp, next_pos as usize, None)? } else { resync(f, next_pos as usize, hi_pos as usize, sp, true)? };
            let Some(v) = v else { break };
            found_one(found, v)?;
            if over(&v, &lo) {
                return Ok(lo);
            }
            if v.ts < lo.ts && !trust {
                return Err(Error::Invalid(CLUSTERS_OUT_OF_ORDER));
            }
            lo = v;
            continue;
        }
        // far: the first probe interpolates by the bytes per tick seen so far, later ones bisect
        let rate = match hi {
            Some(h) if h.ts > lo.ts => Some((h.pos - lo.pos) as f64 / (h.ts - lo.ts) as f64),
            _ if lo.ts > first.ts => Some((lo.pos - first.pos) as f64 / (lo.ts - first.ts) as f64),
            _ => None,
        };
        let mid = next_pos + left / 2;
        let guess = match rate {
            Some(r) if probes == 0 => next_pos.saturating_add((target.saturating_sub(lo.ts) as f64 * r) as u64).saturating_sub(size / 2),
            _ => mid,
        }
        .clamp(next_pos, hi_pos - 1);
        probes += 1;
        // a long stretch with no Cluster in it (a Void, an attachment) is not read through where the sizes lead past it
        let to = if trust && lo.end.is_some() { hi_pos.min(guess.saturating_add(EMPTY)) } else { hi_pos };
        match resync(f, guess as usize, to as usize, sp, false)? {
            None if to < hi_pos => probes = PROBES,
            None => hi = Some(Visit { pos: guess, ts: u64::MAX, end: None }),
            Some(v) => {
                found_one(found, v)?;
                if over(&v, &lo) {
                    (hi, wall) = (Some(v), Some(v));
                } else if v.ts < lo.ts && !trust {
                    return Err(Error::Invalid(CLUSTERS_OUT_OF_ORDER));
                } else {
                    lo = v;
                }
            }
        }
    }
    // The file's last Cluster, long before the target, which the film's length holds: another recording may have it. Every Cluster
    // is asked, by the sizes.
    let far = |ts: u64| target.saturating_sub(ts).saturating_mul(sp.scale) > FAR_NS;
    if trust && !to_end && start.is_none() && wall.is_none() && far(lo.ts) && sp.declared.is_some_and(|d| target.saturating_mul(sp.scale) <= d) {
        let (mut v, mut best) = (first, first);
        while let Some(end) = v.end.filter(|&e| e < lo.pos) {
            v = match known.binary_search_by_key(&end, |x| x.pos) {
                Ok(i) => known[i],
                Err(_) => {
                    let Some(n) = next_visit(f, sp, end as usize, None)? else { break };
                    found_one(found, n)?;
                    n
                }
            };
            if v.ts > target {
                return Ok(best);
            }
            if v.ts >= best.ts {
                best = v;
            }
        }
    }
    Ok(lo)
}

/// The most probes of one search: a bisection of 2^64 bytes, twice. Past it the Clusters are walked one by one.
const PROBES: u32 = 128;
/// The bytes one probe looks through for a Cluster; past them the search goes on by the Clusters' sizes.
const EMPTY: u64 = 64 << 20;
/// Clusters of unknown size this close are looked for one after the other.
const NEAR: u64 = 1 << 20;
/// A step from Cluster to Cluster is one header read, of a reader's whole block.
const STEP: u64 = 64 * 1024;
/// A film's last Cluster begins later than this before any time inside the film.
const FAR_NS: u64 = 60_000_000_000;

/// `left` bytes of Clusters of about `size`: their headers are fewer bytes than the halves of Clusters a bisection reads through.
fn by_steps(size: u64, left: u64) -> bool {
    let n = left / size.max(1);
    n.saturating_mul(STEP) <= (size / 2).saturating_mul(n.checked_ilog2().unwrap_or(0) as u64 + 1)
}

fn found_one(found: &mut Vec<Visit>, v: Visit) -> Result<(), Error> {
    if found.len() >= VISITS_MAX {
        return Err(Error::TooBig { what: "count of Clusters", asked: found.len() as u64 + 1, cap: VISITS_MAX as u64 });
    }
    crate::put(found, v)
}

/// SR1474: one Cluster at `pos` read into its tracks' samples, and where it ends. Each track's last sample takes the
/// full walk's duration: the next Cluster's first block per track is peeked ([`PEEK_BLOCKS`] at most); the last Cluster's
/// take the declared Duration's rule, as the full walk's do.
/// DEMUXSIZE (SR10603): `before`: when the film before it ended (ns), if that is known. A false time ([`false_time`]) is put right: the Cluster
/// then ends where the next one begins, and the time (ticks) it begins at is the third answer; and the times are the film's ([`Part`]).
pub(crate) fn load_cluster(f: &mut Fetch, sp: &Spans, pos: usize, room: &mut Room, before: Option<i64>) -> Result<(Vec<Vec<Sample>>, u64, Option<u64>), Error> {
    let mut ts: Vec<TrackState> = sp
        .tracks
        .iter()
        .zip(&sp.default_durations)
        .map(|(t, &dd)| TrackState { track: t.clone(), default_duration: dd, samples: Vec::new(), has_duration: Vec::new() })
        .collect();
    let e = el_at(f, pos, sp.seg_end)?;
    if e.id != ID_CLUSTER {
        return Err(Error::Invalid(NOT_A_CLUSTER));
    }
    let mut at = e.body;
    let strict = sp.trust();
    let (end, mut last) = match parse_cluster(f, &e, sp.seg_end, sp.scale, &mut ts, None, room, &mut at, strict) {
        Err(x) if sp.trust() && damage(&x) => {
            // DEMUXSIZE (SR10603): what is before the damage is played, and the film goes on at the Cluster's own end when an element of
            // the Segment begins there, else at the next Cluster there is
            let good = !e.unknown && begins(f, e.end, sp.seg_end, false)?;
            let next = if good { None } else { resync(f, at, sp.seg_end, sp, true)? };
            let end = match next {
                _ if good => e.end,
                Some(v) => head_in(f, at, v.pos as usize)?.unwrap_or(v.pos as usize),
                None => sp.seg_end,
            };
            let shift = sp.shift(pos as u64).saturating_mul(sp.scale as i64);
            let ended = ts.iter().flat_map(|t| &t.samples).map(|s| s.pts.saturating_add(s.duration as i64)).max().map(|t| t.saturating_add(shift));
            if good || next.is_some() || missed(f, sp, at, ended.or(before))? {
                sp.hurt(at, end);
            }
            // a Block that reached over the next Cluster was damage too
            for t in &mut ts {
                let n = t.samples.partition_point(|s| s.offset + s.size as u64 <= end as u64);
                t.samples.truncate(n);
                t.has_duration.truncate(n);
            }
            (end, false)
        }
        r => (r?, true),
    };
    room.read(end - pos)?; // DEMUXSIZE (SR10608)
    let counts: Vec<usize> = ts.iter().map(|t| t.samples.len()).collect();
    let mut q = end;
    while q + 4 <= sp.seg_end {
        let Some(n) = soft(el_at(f, q, sp.seg_end))? else { break };
        if n.id == ID_CLUSTER {
            last = false;
            match parse_cluster(f, &n, sp.seg_end, sp.scale, &mut ts, Some(&counts), room, &mut at, strict) {
                Err(x) if sp.trust() && damage(&x) => {} // its own load says so
                r => {
                    r?;
                }
            }
            break;
        }
        if n.unknown {
            break;
        }
        q = n.end;
    }
    let shift = sp.shift(pos as u64).saturating_mul(sp.scale as i64);
    let mut right = None;
    if strict {
        right = put_right(f, sp, &e, end, &mut ts, &counts, before.map(|b| b.saturating_sub(shift)))?;
    }
    let mut out = Vec::with_capacity(ts.len());
    for (i, (mut t, n)) in ts.into_iter().zip(counts).enumerate() {
        fill_durations(&mut t.samples, &t.has_duration, if last && sp.shift(pos as u64) == 0 { sp.declared } else { None })?;
        t.samples.truncate(n);
        if shift != 0 {
            t.samples.iter_mut().for_each(|s| (s.pts, s.dts) = (s.pts.saturating_add(shift), s.dts.saturating_add(shift)));
        }
        for s in t.samples.iter_mut() {
            s.track_index = i;
        }
        out.push(t.samples);
    }
    Ok((out, end as u64, right.map(|t| sp.film(pos as u64, t))))
}

/// The samples of the Cluster `e` (`counts` of each track's; the next Cluster's first ones are behind them) at the time its neighbours give
/// it, when its own is a false one. Nothing is read when the times go on from Cluster to Cluster.
fn put_right(f: &mut Fetch, sp: &Spans, e: &El, end: usize, ts: &mut [TrackState], counts: &[usize], before: Option<i64>) -> Result<Option<u64>, Error> {
    let own = || ts.iter().zip(counts).map(|(t, &n)| &t.samples[..n]);
    let (Some(from), Some(to)) = (own().flatten().map(|s| s.pts).min(), own().flatten().map(|s| s.pts).max()) else { return Ok(None) };
    let next = ts.iter().zip(counts).flat_map(|(t, &n)| &t.samples[n..]).map(|s| s.pts).min();
    let near = |a: i64, b: i64| a.abs_diff(b) <= APART_NS;
    if next.is_some_and(|n| near(n, to)) && before.is_none_or(|b| near(b, from)) || next.is_none() && before.is_none() {
        return Ok(None);
    }
    let ends = ends(own()).unwrap_or(to);
    let ticks = |ns: i64| ns.max(0) as u64 / sp.scale.max(1);
    let by = match cluster_ts(f, e)? {
        Some(t) if next.is_some() => match false_time(f, sp, t, end, before.map(ticks))? {
            Some(n) => (n.saturating_mul(sp.scale).min(i64::MAX as u64) as i64).saturating_sub(ends),
            None => return Ok(None),
        },
        // the last one, later than the film is long
        _ => match (before, sp.declared) {
            (Some(b), Some(d)) if !sp.parted() && !near(b, from) && from as i128 > d as i128 + APART_NS as i128 => b.saturating_sub(from),
            _ => return Ok(None),
        },
    };
    for (t, &n) in ts.iter_mut().zip(counts) {
        t.samples[..n].iter_mut().for_each(|s| (s.pts, s.dts) = (s.pts.saturating_add(by), s.dts.saturating_add(by)));
    }
    Ok(Some(ticks(from.saturating_add(by))))
}

/// DEMUXSIZE (SR10603): the recordings put end to end behind the first one, as far as an open can tell ([`PARTS_OPEN`] at most; the others are
/// met as they are played): after a Segment that states its size, by the heads themselves; else (`probe`) where the Clusters' times go
/// back. Each one's times are put behind the last Cluster of the one before.
fn joins(f: &mut Fetch, sp: &mut Spans, first: Visit, sized: Option<usize>, probe: Option<&Visit>, last_scan: u64) -> Result<(), Error> {
    let mut heads: Vec<usize> = Vec::new();
    if let Some(mut at) = sized {
        while let Some(seg) = recording(f, at)?.filter(|_| heads.len() < PARTS_OPEN) {
            if other_kind(f, sp, at, &seg)? {
                break;
            }
            crate::put(&mut heads, at)?;
            if seg.unknown {
                break;
            }
            at = seg.end;
        }
    }
    if let Some(last) = probe.filter(|l| l.pos > first.pos) {
        let mut met = Vec::new();
        crate::put(&mut met, first)?;
        for i in 1..8u64 {
            let at = first.pos + ((last.pos - first.pos) as u128 * i as u128 / 8) as u64;
            if at > met[met.len() - 1].pos {
                met.extend(resync(f, at as usize, last.pos as usize, sp, false)?);
            }
        }
        met.push(*last);
        for w in met.windows(2).filter(|w| w[1].ts.saturating_add(sp.apart()) < w[0].ts) {
            // the Cluster the times go back at: `a` is before it, `b` is it or after it
            let (mut a, mut b, mut to) = (w[0], w[1], w[1].pos);
            for _ in 0..PROBES {
                let mid = a.pos + (to - a.pos) / 2;
                if mid <= a.pos {
                    break;
                }
                match resync(f, mid as usize, to as usize, sp, false)? {
                    None => to = mid,
                    Some(v) if v.ts >= w[0].ts => a = v,
                    Some(v) => (b, to) = (v, mid),
                }
            }
            if let Some(h) = head_in(f, a.end.unwrap_or(a.pos) as usize, b.pos as usize)? {
                if let Some(seg) = recording(f, h)? {
                    if other_kind(f, sp, h, &seg)? {
                        break;
                    }
                }
                crate::put(&mut heads, h)?;
            }
        }
    }
    let mut from = first;
    for h in heads {
        let part = Spans { seg_end: h, ..sp.clone() };
        let last = match last_visit(f, &part, from.pos as usize, last_scan)? {
            Some(v) => v,
            None => probe_find(f, &part, &[from], None, u64::MAX, &mut Vec::new())?,
        };
        let per = load_cluster(f, sp, last.pos as usize, &mut Room::new(f, false), None)?.0;
        let (Some(ended), Some(v)) = (ended(&per), next_visit(f, sp, h, None)?) else { return Ok(()) };
        from = sp.join(h as u64, v, ended);
    }
    Ok(())
}

/// When the last of these samples ends (ns).
pub(crate) fn ended(per: &[Vec<Sample>]) -> Option<i64> {
    ends(per.iter().map(|v| &v[..]))
}

/// [`ended`] of each track's samples. The last one of a track is as long as the others are apart when it has no length, or a much longer one:
/// where the file states none it is the way to the next Cluster's time, or to the end, over whatever is missing between.
fn ends<'a>(per: impl Iterator<Item = &'a [Sample]>) -> Option<i64> {
    per.filter_map(|s| {
        let (first, last) = (s.iter().map(|s| s.pts).min()?, s.iter().max_by_key(|s| s.pts)?);
        let apart = last.pts.saturating_sub(first).max(0) as u64 / (s.len() as u64 - 1).max(1);
        let most = if apart == 0 { APART_NS } else { apart.saturating_mul(4) };
        let long = if (1..=most).contains(&last.duration) { last.duration } else { apart };
        Some(last.pts.saturating_add(long.min(i64::MAX as u64) as i64))
    })
    .max()
}

/// SR1474: the last validated Cluster within `scan` bytes of the Segment's end (scanned backwards in windows).
fn last_visit(f: &mut Fetch, sp: &Spans, first: usize, scan: u64) -> Result<Option<Visit>, Error> {
    let window = sp.probe.as_ref().map_or(32 * 1024, |p| p.window.max(64));
    let stop = sp.seg_end.saturating_sub(usize::try_from(scan).unwrap_or(usize::MAX)).max(first);
    let mut hi = sp.seg_end;
    while hi > stop {
        let lo = hi.saturating_sub(window).max(stop);
        let n = (hi - lo + 3).min(sp.seg_end - lo);
        let buf = f.region(lo, n, "last Cluster scan")?.into_owned();
        for i in (0..n.saturating_sub(3)).rev() {
            if buf[i..i + 4] == [0x1F, 0x43, 0xB6, 0x75] {
                if let Some(v) = cluster_in(f, lo + i, sp, true)? {
                    return Ok(Some(v));
                }
            }
        }
        hi = lo;
    }
    Ok(None)
}

/// DEMUXSIZE (SR10603): what an open keeps of [`crate::OpenOptions::open_read`] for the first Cluster.
const FIRST_ROOM: u64 = 5 << 20;

/// SR1474: a cue-less Matroska opened by its head: the headers, the first Cluster validated, nothing else read. The
/// Duration Info states, else the end of the last Cluster: found by a backward scan of `last_scan` bytes, else by the
/// seek's own search toward the end ([`probe_find`] to the last Timestamp).
#[allow(clippy::too_many_arguments)]
fn probed_open(
    f: &mut Fetch,
    opts: &crate::OpenOptions,
    format: Format,
    seg_end: usize,
    unsized_segment: bool,
    first_cluster: usize,
    scale: u64,
    duration_ticks: Option<f64>,
    tracks: Vec<TrackState>,
    index: Vec<IndexPoint>,
) -> Result<Option<IndexedOpen>, Error> {
    let declared = duration_ticks.map(|d| round_f64(d * scale as f64));
    // DEMUXSIZE (SR10603): another recording may lie behind a Segment that states its size
    let sized = (opts.by_cluster && seg_end < f.len()).then_some(seg_end);
    let sized = match sized {
        Some(p) if recording(f, p)?.is_some() => Some(p),
        _ => None,
    };
    let mut declared = declared;
    let mut kinds = Vec::new();
    if opts.by_cluster {
        for t in &tracks {
            crate::put(&mut kinds, t.track.clone())?;
        }
    }
    let kinds = Arc::new(kinds);
    let mut sp = Spans {
        seg_end: if sized.is_some() { f.len() } else { seg_end },
        scale,
        tracks: tracks.iter().map(|t| t.track.bare()).collect(),
        default_durations: tracks.iter().map(|t| t.default_duration).collect(),
        declared,
        probe: Some(Probe { window: opts.resync_window as usize, max: opts.resync_max, numbers: tracks.iter().map(|t| t.track.id as u64).collect(), trust: opts.by_cluster, hurt: Damage::default(), parts: Vec::new(), kinds }),
    };
    let first = match cluster_at(f, first_cluster, &sp)? {
        Some(v) => v,
        None if !opts.by_cluster => return Ok(None),
        None => {
            // DEMUXSIZE (SR10603): the first Cluster there is, by the Segment's sizes, else by its bytes
            let by_size = soft(next_visit(f, &sp, first_cluster, None))?.flatten();
            let v = match by_size {
                Some(v) => Some(v),
                None => soft(resync(f, first_cluster.saturating_add(4), sp.seg_end, &sp, false))?.flatten(),
            };
            let Some(v) = v else { return Ok(None) };
            v
        }
    };
    let kept = f.hold(FIRST_ROOM);
    if opts.by_cluster && (sized.is_some() || unsized_segment) {
        let last = if sized.is_none() { f.within(|f| last_visit(f, &sp, first_cluster, opts.last_scan))?.flatten() } else { None };
        // what is not found now is met as the film is played
        let left = f.hold(f.left() / 2);
        f.within(|f| soft(joins(f, &mut sp, first, sized, last.as_ref(), opts.last_scan)))?;
        f.free(left);
        // the film ends where a recording of another kind begins, or with its own Segment
        sp.heed_cut();
        if sp.parted() {
            declared = None; // that of the first one
        }
    }
    let mut visits = alloc::vec![first];
    let mut scanned_ns = None;
    if declared.is_none() {
        let last = match f.within(|f| last_visit(f, &sp, first_cluster, opts.last_scan))?.flatten() {
            Some(v) => Some(v),
            None => {
                let mut found = Vec::new();
                let v = f.within(|f| probe_find(f, &sp, &visits, None, u64::MAX, &mut found))?;
                if opts.by_cluster {
                    // DEMUXSIZE (SR10603): the Clusters met on the way are known from now on
                    visits.append(&mut found);
                }
                v
            }
        };
        if let Some(v) = last {
            let mut room = Room::new(f, false);
            let per = match f.within(|f| load_cluster(f, &sp, v.pos as usize, &mut room, None)).map(|r| r.unwrap_or_default()) {
                Err(e) if !opts.by_cluster || matches!(e, Error::Read(_)) => return Err(e),
                r => r.map(|r| r.0).unwrap_or_default(), // by Cluster: the length is not known, the film plays
            };
            scanned_ns = per
                .iter()
                .zip(&sp.tracks)
                .flat_map(|(ss, t)| ss.iter().map(move |s| t.timebase.to_ns(s.pts.saturating_add(s.duration as i64))))
                .max()
                .map(|x| x.max(0) as u64);
            crate::put(&mut visits, v)?;
        }
        visits.sort_by_key(|v| v.pos);
        visits.dedup_by_key(|v| v.pos);
        if scanned_ns.is_none() {
            // DEMUXSIZE (SR10603): more was to be read than an open may: by the bytes a tick took up to the last Cluster met
            scanned_ns = visits.iter().filter(|v| v.ts > first.ts && v.pos > first.pos).next_back().map(|v| {
                let ticks = (v.ts - first.ts) as u128 * (sp.seg_end as u64 - first.pos) as u128 / (v.pos - first.pos) as u128;
                (first.ts as u128 + ticks).saturating_mul(scale as u128).min(i64::MAX as u128) as u64
            });
        }
    }
    f.free(kept);
    let spans = visits.iter().map(|v| (v.pos, v.end.unwrap_or(u64::MAX))).collect();
    let n = tracks.len();
    let parsed = Parsed {
        format,
        tracks: tracks.into_iter().map(|t| t.track).collect(),
        samples: alloc::vec![Vec::new(); n],
        declared_duration_ns: declared,
        edits: alloc::vec![Vec::new(); n],
    };
    Ok(Some(IndexedOpen { parsed, index, spans, reader: SpanReader::Mkv(sp), visits, scanned_ns }))
}

// ---- CHAPTERS-AT-SCAN (LEDGER SR1546): the SeekHead and CuePoint parses (named tail block) ----
// `parse_index`'s own two parses, moved here unchanged so the chapters walk (`chapters.rs`, this module's child) reads by them too.

/// DEMUXSEEK (SR200) / SR1546: a SeekHead's entries (SeekID, SeekPosition relative to the Segment's body), `e` its element
/// in `data`.
fn seek_entries(data: &[u8], e: &El) -> Result<Vec<(u64, Option<u64>)>, Error> {
    let mut out = Vec::new();
    for sk in kids(data, e.body, e.end)?.iter().filter(|x| x.id == ID_SEEK) {
        let (mut id, mut pos) = (0u64, None);
        for c in kids(data, sk.body, sk.end)? {
            match c.id {
                ID_SEEK_ID => id = uint(data, &c)?,
                ID_SEEK_POSITION => pos = Some(uint(data, &c)?),
                _ => {}
            }
        }
        crate::put(&mut out, (id, pos))?;
    }
    Ok(out)
}

/// DEMUXSEEK (SR200) / SR1546: one CuePoint's CueTime and its (CueTrack, CueClusterPosition) pairs.
fn cue_point(data: &[u8], cp: &El) -> Result<(Option<u64>, Vec<(u64, u64)>), Error> {
    let mut time: Option<u64> = None;
    let mut at: Vec<(u64, u64)> = Vec::new();
    for c in kids(data, cp.body, cp.end)? {
        match c.id {
            ID_CUE_TIME => time = Some(uint(data, &c)?),
            ID_CUE_TRACK_POSITIONS => {
                let (mut trk, mut pos) = (None, None);
                for x in kids(data, c.body, c.end)? {
                    match x.id {
                        ID_CUE_TRACK => trk = Some(uint(data, &x)?),
                        ID_CUE_CLUSTER_POSITION => pos = Some(uint(data, &x)?),
                        _ => {}
                    }
                }
                if let (Some(t), Some(q)) = (trk, pos) {
                    crate::put(&mut at, (t, q))?;
                }
            }
            _ => {}
        }
    }
    Ok((time, at))
}
