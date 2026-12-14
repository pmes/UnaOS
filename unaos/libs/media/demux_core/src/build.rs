// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Minimal container *writers*: the test media the KATs are built from, the test-pattern streams
//! Stria plays before a real decoder exists, and the remux path (MP4 → WebM, MP4 → fragmented
//! MP4) that lets Chromium judge this crate's fragmented-MP4 and Matroska paths on a real AV1
//! stream. They write exactly the boxes/elements [`crate::mp4`] and [`crate::mkv`] read, in
//! the shapes browsers accept; they are not a general muxer.

use alloc::vec::Vec;

use crate::TrackKind;

// ---------------------------------------------------------------------------------------------
// The UnaOS test-pattern "codec"
// ---------------------------------------------------------------------------------------------

/// The payload of one `utp1` / `V_UNAOS/TESTPATTERN` packet: the frame's ordinal and size. A
/// decoder renders it as colour bars plus the ordinal in digits, so a frame on glass says which
/// packet produced it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestPatternPacket {
    pub frame: u32,
    pub width: u16,
    pub height: u16,
}

impl TestPatternPacket {
    pub const MAGIC: [u8; 4] = *b"UTP1";
    pub const LEN: usize = 12;
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(Self::LEN);
        v.extend_from_slice(&Self::MAGIC);
        v.extend_from_slice(&self.frame.to_be_bytes());
        v.extend_from_slice(&self.width.to_be_bytes());
        v.extend_from_slice(&self.height.to_be_bytes());
        v
    }
    pub fn decode(b: &[u8]) -> Option<TestPatternPacket> {
        if b.len() < Self::LEN || b[..4] != Self::MAGIC {
            return None;
        }
        Some(TestPatternPacket {
            frame: u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
            width: u16::from_be_bytes([b[8], b[9]]),
            height: u16::from_be_bytes([b[10], b[11]]),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// The test pattern's pixels: THE one painter (SWAPBACKVPLAY, rmbp-ledger B956)
// ---------------------------------------------------------------------------------------------
// Moved here from gneiss_pal's `TestPattern` (which now delegates) so the kernel Player's stand-in (`video/vplay.rs`
// `Pic::StandIn`) and Stria's (`TestPattern::stand_in`, used by `handlers/stria/src/decode_swap.rs`) paint the SAME bytes.
// Layout (any size >= 64x48): seven 75 % bars (white, yellow, cyan, green, magenta, red, blue) over the top 2/3; the
// bottom 1/3 black with the counter as white 5x7 digits in a [`COUNTER_DIGITS`]-wide field, scale chosen to fit.

/// Digits in the test pattern's counter field.
pub const COUNTER_DIGITS: usize = 6;

const BARS: [[u8; 3]; 7] = [
    [191, 191, 191],
    [191, 191, 0],
    [0, 191, 191],
    [0, 191, 0],
    [191, 0, 191],
    [191, 0, 0],
    [0, 0, 191],
];

/// 5x7 digit glyphs, one row per byte, bit 4 = leftmost column.
const GLYPHS: [[u8; 7]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
];

/// Where the counter field sits: (x0, y0, scale) — glyph cells are 6x8 scaled units (5x7 plus a one-unit gap).
fn counter_geometry(w: u32, h: u32) -> (u32, u32, u32) {
    let band_top = h * 2 / 3;
    let band_h = h - band_top;
    let scale = ((w * 9 / 10) / (COUNTER_DIGITS as u32 * 6)).min(band_h * 8 / 10 / 8).max(1);
    let field_w = COUNTER_DIGITS as u32 * 6 * scale;
    let x0 = (w.saturating_sub(field_w)) / 2;
    let y0 = band_top + (band_h.saturating_sub(8 * scale)) / 2;
    (x0, y0, scale)
}

/// Render test-pattern frame `n` at `w x h` as packed straight RGBA (alpha 255).
pub fn test_pattern_rgba(w: u32, h: u32, n: u32) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut px = alloc::vec![0u8; wu * hu * 4];
    let band_top = hu * 2 / 3;
    for y in 0..hu {
        for x in 0..wu {
            let c = if y < band_top { BARS[x * 7 / wu] } else { [0, 0, 0] };
            let o = (y * wu + x) * 4;
            px[o..o + 3].copy_from_slice(&c);
            px[o + 3] = 255;
        }
    }
    let (x0, y0, s) = counter_geometry(w, h);
    let mut v = n % 10u32.pow(COUNTER_DIGITS as u32);
    let mut digits = [0u8; COUNTER_DIGITS];
    for d in digits.iter_mut().rev() {
        *d = (v % 10) as u8;
        v /= 10;
    }
    for (i, &dg) in digits.iter().enumerate() {
        let g = &GLYPHS[dg as usize];
        for (gy, row) in g.iter().enumerate() {
            for gx in 0..5 {
                if row & (0x10 >> gx) == 0 {
                    continue;
                }
                for dy in 0..s {
                    for dx in 0..s {
                        let x = (x0 + (i as u32 * 6 + gx) * s + dx) as usize;
                        let y = (y0 + gy as u32 * s + dy) as usize;
                        if x < wu && y < hu {
                            let o = (y * wu + x) * 4;
                            px[o..o + 3].copy_from_slice(&[255, 255, 255]);
                        }
                    }
                }
            }
        }
    }
    px
}

/// Read the counter back out of a rendered frame (the play-check oracle). Samples the centre of every glyph cell unit
/// and matches each digit's 5x7 bitmap exactly; `None` if any digit does not match a glyph.
pub fn test_pattern_counter(rgba: &[u8], w: u32, h: u32) -> Option<u32> {
    let (x0, y0, s) = counter_geometry(w, h);
    let mut n = 0u32;
    for i in 0..COUNTER_DIGITS as u32 {
        let mut bits = [0u8; 7];
        for (gy, b) in bits.iter_mut().enumerate() {
            for gx in 0..5u32 {
                let x = x0 + (i * 6 + gx) * s + s / 2;
                let y = y0 + gy as u32 * s + s / 2;
                let o = ((y * w + x) * 4) as usize;
                let p = rgba.get(o..o + 3)?;
                if p.iter().all(|&c| c > 127) {
                    *b |= 0x10 >> gx;
                }
            }
        }
        let d = GLYPHS.iter().position(|g| *g == bits)? as u32;
        n = n * 10 + d;
    }
    Some(n)
}

/// A stand-in's frame duration for `t` (the track's span / its sample count; 33.3 ms when unknown), at least 1 ns.
pub fn stand_in_frame_ns(t: &crate::Track) -> i64 {
    let ns = if t.sample_count > 0 && t.duration_ns > 0 { (t.duration_ns / t.sample_count) as i64 } else { 33_333_333 };
    ns.max(1)
}

/// A stand-in's counter for a packet at `pts_ns`: `round(pts_ns / frame_ns)`, so frame N of a real file still shows N.
pub fn stand_in_counter(pts_ns: i64, frame_ns: i64) -> u32 {
    ((pts_ns + frame_ns / 2) / frame_ns.max(1)).max(0) as u32
}

// ---------------------------------------------------------------------------------------------
// Input model
// ---------------------------------------------------------------------------------------------

/// One track to write. Sample times are in `timescale` ticks per second.
#[derive(Debug, Clone)]
pub struct TrackSpec {
    pub id: u32,
    pub kind: TrackKind,
    /// MP4 sample-entry type (`av01`, `utp1`, `Opus`, ...).
    pub fourcc: [u8; 4],
    /// MP4 configuration box type written inside the sample entry (`av1C`, ...), if any.
    pub config_box: Option<[u8; 4]>,
    /// Matroska CodecID.
    pub codec_id: &'static str,
    pub config: Vec<u8>,
    pub timescale: u32,
    pub width: u16,
    pub height: u16,
    pub sample_rate: u32,
    pub channels: u16,
    /// Audio bits per sample (MP4 AudioSampleEntry samplesize; Matroska BitDepth when non-zero).
    pub bit_depth: u16,
    /// Matroska DefaultDuration in ns (0 = omit).
    pub default_duration_ns: u64,
}

#[derive(Debug, Clone)]
pub struct SampleSpec {
    pub data: Vec<u8>,
    pub dts: i64,
    pub pts: i64,
    pub duration: u32,
    pub keyframe: bool,
}

#[derive(Debug, Clone)]
pub struct MediaTrack {
    pub spec: TrackSpec,
    pub samples: Vec<SampleSpec>,
}

impl TrackSpec {
    /// A test-pattern video track at `fps` (integer), timescale `fps × 1000`.
    pub fn test_pattern(id: u32, width: u16, height: u16, fps: u32) -> TrackSpec {
        TrackSpec {
            id,
            kind: TrackKind::Video,
            fourcc: *b"utp1",
            config_box: None,
            codec_id: "V_UNAOS/TESTPATTERN",
            config: Vec::new(),
            timescale: fps * 1000,
            width,
            height,
            sample_rate: 0,
            channels: 0,
            bit_depth: 0,
            default_duration_ns: 1_000_000_000 / fps as u64,
        }
    }
}

/// 16-bit little-endian interleaved PCM (`sowt` in MP4, `A_PCM/INT/LIT` in Matroska), cut into
/// packets of `frames_per_packet` sample frames; timescale = the sample rate.
pub fn pcm16_track(id: u32, sample_rate: u32, channels: u16, pcm: &[i16], frames_per_packet: usize) -> MediaTrack {
    let ch = channels.max(1) as usize;
    let fpp = frames_per_packet.max(1);
    let spec = pcm16_spec(id, sample_rate, channels);
    let samples = pcm.chunks(fpp * ch).enumerate().map(|(i, c)| pcm16_sample((i * fpp) as u64, c, channels)).collect();
    MediaTrack { spec, samples }
}

/// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): [`pcm16_track`]'s sample entry alone (a streamed export declares it before its
/// packets exist).
pub fn pcm16_spec(id: u32, sample_rate: u32, channels: u16) -> TrackSpec {
    TrackSpec {
        id,
        kind: TrackKind::Audio,
        fourcc: *b"sowt",
        config_box: None,
        codec_id: "A_PCM/INT/LIT",
        config: Vec::new(),
        timescale: sample_rate,
        width: 0,
        height: 0,
        sample_rate,
        channels,
        bit_depth: 16,
        default_duration_ns: 0,
    }
}

/// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): one [`pcm16_track`] packet: the interleaved frames `chunk` starting at sample
/// frame `first_frame` (its dts = pts, in the sample rate's ticks).
pub fn pcm16_sample(first_frame: u64, chunk: &[i16], channels: u16) -> SampleSpec {
    let ch = channels.max(1) as usize;
    SampleSpec {
        data: chunk.iter().flat_map(|x| x.to_le_bytes()).collect(),
        dts: first_frame as i64,
        pts: first_frame as i64,
        duration: (chunk.len() / ch) as u32,
        keyframe: true,
    }
}

/// `n` test-pattern frames at `fps`, a keyframe every `gop` frames, pts == dts.
pub fn test_pattern_track(id: u32, width: u16, height: u16, fps: u32, n: u32, gop: u32) -> MediaTrack {
    let spec = TrackSpec::test_pattern(id, width, height, fps);
    let samples = (0..n)
        .map(|i| SampleSpec {
            data: TestPatternPacket { frame: i, width, height }.encode(),
            dts: i as i64 * 1000,
            pts: i as i64 * 1000,
            duration: 1000,
            keyframe: i % gop.max(1) == 0,
        })
        .collect();
    MediaTrack { spec, samples }
}

// ---------------------------------------------------------------------------------------------
// ISOBMFF
// ---------------------------------------------------------------------------------------------

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}

fn fbx(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = Vec::with_capacity(body.len() + 4);
    b.push(version);
    b.extend_from_slice(&flags.to_be_bytes()[1..]);
    b.extend_from_slice(body);
    bx(kind, &b)
}

fn cat(parts: &[&[u8]]) -> Vec<u8> {
    let mut v = Vec::new();
    for p in parts {
        v.extend_from_slice(p);
    }
    v
}

trait Put {
    fn u16b(&mut self, x: u16);
    fn u32b(&mut self, x: u32);
    fn u64b(&mut self, x: u64);
}
impl Put for Vec<u8> {
    fn u16b(&mut self, x: u16) {
        self.extend_from_slice(&x.to_be_bytes());
    }
    fn u32b(&mut self, x: u32) {
        self.extend_from_slice(&x.to_be_bytes());
    }
    fn u64b(&mut self, x: u64) {
        self.extend_from_slice(&x.to_be_bytes());
    }
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// Options for [`mp4`].
#[derive(Debug, Clone, Default)]
pub struct Mp4Options {
    /// Movie timescale (mvhd); 0 → 1000.
    pub movie_timescale: u32,
    /// Samples per chunk (progressive); 0 → 1.
    pub chunk: usize,
    /// Edit list per track id: (empty edit duration in movie ticks, media_time in media ticks).
    pub edits: Vec<(u32, u32, i64)>,
    /// Use `co64` instead of `stco`.
    pub co64: bool,
    /// Write fragmented: an empty-table moov with mvex, then one moof+mdat per `fragment`
    /// samples of each track (0 → progressive).
    pub fragment: usize,
}

/// DEMUXSEEK (SR200): what [`mp4_with`] writes beyond [`Mp4Options`] (which keeps its fields: callers spell it whole).
#[derive(Debug, Clone, Default)]
pub struct Mp4Extras {
    /// Fragmented: a `sidx` after the `moov` indexing every fragment (the first track as the reference stream).
    pub sidx: bool,
    /// Fragmented: an `mfra` (a `tfra` per track, one entry per fragment that holds a sync sample) and its `mfro` at the end.
    pub mfra: bool,
    /// A whole edit list per track id: (segment_duration in movie ticks, media_time in media ticks or -1, media_rate 16.16).
    /// Replaces [`Mp4Options::edits`] for that track.
    pub edit_lists: Vec<(u32, Vec<(u32, i64, i32)>)>,
    /// Per track id, one §8.6.4 `sdtp` byte per sample: an `sdtp` box (progressive) or the sample_flags bits 27..20 of the
    /// `trun` (fragmented).
    pub sdtp: Vec<(u32, Vec<u8>)>,
    /// NLEPROBEHDR (SR226): per track id, the colour its visual sample entry states: `colr` (`nclx` when `full_range` is
    /// `Some`, else QuickTime `nclc`), then `mdcv` (G, B, R order) and `clli` when present, after the config box.
    pub colour: Vec<(u32, crate::colour::Colour)>,
    /// H264ENCHRDMP4 (SR720): per track id, the `btrt` (bufferSizeDB, maxBitrate, avgBitrate) its sample entry carries, the last child.
    pub btrt: Vec<(u32, (u32, u32, u32))>,
    /// STRIACHAPTERSMP4 (SR9076): chapters as (start in ns from the movie's start, title): a Nero `moov/udta/chpl`; STRIACHAPTERSMKV (SR9096): the Matroska one-shot writes them as Chapters.
    pub chapters: Vec<(i64, alloc::string::String, Option<i64>)>, // STRIACHAPTERSMKV (SR9096): a ranged marker's end (ns) too, Matroska's ChapterTimeEnd (chpl has none); the Matroska one-shot writes them as Chapters (file tail)
}

fn track_duration(t: &MediaTrack) -> u64 {
    t.samples.iter().map(|s| (s.pts + s.duration as i64).max(0) as u64).max().unwrap_or(0)
}

fn sample_entry(t: &TrackSpec, extra: &[u8]) -> Vec<u8> {
    let mut e = alloc::vec![0u8; 6];
    e.u16b(1);
    match t.kind {
        TrackKind::Audio => {
            e.extend_from_slice(&[0u8; 8]);
            e.u16b(t.channels);
            e.u16b(if t.bit_depth == 0 { 16 } else { t.bit_depth });
            e.u32b(0);
            e.u32b(t.sample_rate << 16);
        }
        _ => {
            e.extend_from_slice(&[0u8; 16]);
            e.u16b(t.width);
            e.u16b(t.height);
            e.u32b(0x0048_0000);
            e.u32b(0x0048_0000);
            e.u32b(0);
            e.u16b(1);
            e.extend_from_slice(&[0u8; 32]);
            e.u16b(0x0018);
            e.u16b(0xFFFF);
        }
    }
    if let Some(k) = t.config_box {
        e.extend_from_slice(&bx(&k, &t.config));
    }
    e.extend_from_slice(extra);
    bx(&t.fourcc, &e)
}

fn rle<T: PartialEq + Copy>(xs: impl Iterator<Item = T>) -> Vec<(u32, T)> {
    let mut out: Vec<(u32, T)> = Vec::new();
    for x in xs {
        match out.last_mut() {
            Some((n, v)) if *v == x => *n += 1,
            _ => out.push((1, x)),
        }
    }
    out
}

fn trak(t: &MediaTrack, opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, chunk_offsets: &[u64], progressive: bool, sizes: Option<&[u32]>) -> Vec<u8> {
    let s = &t.spec;
    let media_dur = if progressive { track_duration(t) } else { 0 };
    let movie_dur = media_dur * movie_ts as u64 / s.timescale.max(1) as u64;

    let mut tkhd = Vec::new();
    tkhd.u32b(0);
    tkhd.u32b(0);
    tkhd.u32b(s.id);
    tkhd.u32b(0);
    tkhd.u32b(movie_dur as u32);
    tkhd.extend_from_slice(&[0u8; 8]);
    tkhd.u16b(0);
    tkhd.u16b(0);
    tkhd.u16b(if s.kind == TrackKind::Audio { 0x0100 } else { 0 });
    tkhd.u16b(0);
    for m in MATRIX {
        tkhd.u32b(m);
    }
    tkhd.u32b((s.width as u32) << 16);
    tkhd.u32b((s.height as u32) << 16);
    let tkhd = fbx(b"tkhd", 0, 3, &tkhd);

    let mut mdhd = Vec::new();
    mdhd.u32b(0);
    mdhd.u32b(0);
    mdhd.u32b(s.timescale);
    mdhd.u32b(media_dur as u32);
    mdhd.u16b(0x55C4);
    mdhd.u16b(0);
    let mdhd = fbx(b"mdhd", 0, 0, &mdhd);

    let mut hdlr = Vec::new();
    hdlr.u32b(0);
    hdlr.extend_from_slice(match s.kind {
        TrackKind::Video => b"vide",
        TrackKind::Audio => b"soun",
        TrackKind::Other => b"meta",
    });
    hdlr.extend_from_slice(&[0u8; 12]);
    hdlr.extend_from_slice(b"UnaOS\0");
    let hdlr = fbx(b"hdlr", 0, 0, &hdlr);

    let xmhd = match s.kind {
        TrackKind::Audio => fbx(b"smhd", 0, 0, &[0u8; 4]),
        _ => fbx(b"vmhd", 0, 1, &[0u8; 8]),
    };
    let mut dref = Vec::new();
    dref.u32b(1);
    dref.extend_from_slice(&fbx(b"url ", 0, 1, &[]));
    let dinf = bx(b"dinf", &fbx(b"dref", 0, 0, &dref));

    let mut stsd = Vec::new();
    stsd.u32b(1);
    stsd.extend_from_slice(&sample_entry(s, &[entry_colour(x, s.id), entry_btrt(x, s.id)].concat()));
    let stsd = fbx(b"stsd", 0, 0, &stsd);

    let samples: &[SampleSpec] = if progressive { &t.samples } else { &[] };
    let mut stts = Vec::new();
    let runs = rle(samples.iter().map(|x| x.duration));
    stts.u32b(runs.len() as u32);
    for (n, d) in runs {
        stts.u32b(n);
        stts.u32b(d);
    }
    let stts = fbx(b"stts", 0, 0, &stts);

    let mut ctts_box = Vec::new();
    if samples.iter().any(|x| x.pts != x.dts) {
        let runs = rle(samples.iter().map(|x| (x.pts - x.dts) as i32));
        let mut c = Vec::new();
        c.u32b(runs.len() as u32);
        for (n, o) in runs {
            c.u32b(n);
            c.u32b(o as u32);
        }
        ctts_box = fbx(b"ctts", 1, 0, &c);
    }

    let chunk = opts.chunk.max(1);
    let mut stsc = Vec::new();
    let full = samples.len() / chunk;
    let rem = samples.len() % chunk;
    let mut entries: Vec<(u32, u32)> = Vec::new();
    if full > 0 {
        entries.push((1, chunk as u32));
    }
    if rem > 0 {
        entries.push((full as u32 + 1, rem as u32));
    }
    stsc.u32b(entries.len() as u32);
    for (first, per) in entries {
        stsc.u32b(first);
        stsc.u32b(per);
        stsc.u32b(1);
    }
    let stsc = fbx(b"stsc", 0, 0, &stsc);

    let mut stsz = Vec::new();
    stsz.u32b(0);
    stsz.u32b(samples.len() as u32);
    for (j, x) in samples.iter().enumerate() {
        stsz.u32b(sizes.map_or(x.data.len() as u32, |z| z[j]));
    }
    let stsz = fbx(b"stsz", 0, 0, &stsz);

    let mut co = Vec::new();
    co.u32b(chunk_offsets.len() as u32);
    for &o in chunk_offsets {
        if opts.co64 { co.u64b(o) } else { co.u32b(o as u32) }
    }
    let co = if opts.co64 { fbx(b"co64", 0, 0, &co) } else { fbx(b"stco", 0, 0, &co) };

    let mut stss_box = Vec::new();
    if samples.iter().any(|x| !x.keyframe) {
        let keys: Vec<u32> =
            samples.iter().enumerate().filter(|(_, x)| x.keyframe).map(|(i, _)| i as u32 + 1).collect();
        let mut b = Vec::new();
        b.u32b(keys.len() as u32);
        for k in keys {
            b.u32b(k);
        }
        stss_box = fbx(b"stss", 0, 0, &b);
    }

    let mut sdtp_box = Vec::new();
    if let Some((_, b)) = x.sdtp.iter().find(|e| e.0 == s.id).filter(|_| progressive) {
        sdtp_box = fbx(b"sdtp", 0, 0, b);
    }
    let stbl = bx(b"stbl", &cat(&[&stsd, &stts, &ctts_box, &stsc, &stsz, &co, &stss_box, &sdtp_box]));
    let minf = bx(b"minf", &cat(&[&xmhd, &dinf, &stbl]));
    let mdia = bx(b"mdia", &cat(&[&mdhd, &hdlr, &minf]));

    let mut edts = Vec::new();
    if let Some((_, list)) = x.edit_lists.iter().find(|e| e.0 == s.id) {
        let mut el = Vec::new();
        el.u32b(list.len() as u32);
        for &(seg, media_time, rate) in list {
            el.u32b(seg);
            el.u32b(media_time as i32 as u32);
            el.u32b(rate as u32);
        }
        edts = bx(b"edts", &fbx(b"elst", 0, 0, &el));
    } else if let Some(&(_, empty, media_time)) = opts.edits.iter().find(|e| e.0 == s.id) {
        let mut el = Vec::new();
        let n = if empty > 0 { 2 } else { 1 };
        el.u32b(n);
        if empty > 0 {
            el.u32b(empty);
            el.u32b(u32::MAX); // media_time −1
            el.u32b(0x0001_0000);
        }
        el.u32b(movie_dur as u32);
        el.u32b(media_time as i32 as u32);
        el.u32b(0x0001_0000);
        edts = bx(b"edts", &fbx(b"elst", 0, 0, &el));
    }
    bx(b"trak", &cat(&[&tkhd, &edts, &mdia]))
}

fn mvhd(movie_ts: u32, dur: u64, next_id: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.u32b(0);
    b.u32b(0);
    b.u32b(movie_ts);
    b.u32b(dur as u32);
    b.u32b(0x0001_0000);
    b.u16b(0x0100);
    b.extend_from_slice(&[0u8; 10]);
    for m in MATRIX {
        b.u32b(m);
    }
    b.extend_from_slice(&[0u8; 24]);
    b.u32b(next_id);
    fbx(b"mvhd", 0, 0, &b)
}

/// Write an MP4 (progressive, or fragmented when `opts.fragment > 0`).
pub fn mp4(tracks: &[MediaTrack], opts: &Mp4Options) -> Vec<u8> {
    mp4_with(tracks, opts, &Mp4Extras::default())
}

/// DEMUXSEEK (SR200): [`mp4`] with [`Mp4Extras`] — the index boxes, whole edit lists and `sdtp`. Default extras write
/// exactly what [`mp4`] writes.
pub fn mp4_with(tracks: &[MediaTrack], opts: &Mp4Options, x: &Mp4Extras) -> Vec<u8> {
    let movie_ts = if opts.movie_timescale == 0 { 1000 } else { opts.movie_timescale };
    let next_id = tracks.iter().map(|t| t.spec.id).max().unwrap_or(0) + 1;
    let ftyp = {
        let mut b = Vec::new();
        b.extend_from_slice(b"isom");
        b.u32b(0x200);
        for brand in [b"isom", b"iso6", b"av01", b"mp41"] {
            b.extend_from_slice(brand);
        }
        bx(b"ftyp", &b)
    };
    if opts.fragment > 0 {
        return mp4_fragmented(tracks, opts, x, movie_ts, next_id, ftyp);
    }
    let movie_dur = tracks
        .iter()
        .map(|t| track_duration(t) * movie_ts as u64 / t.spec.timescale.max(1) as u64)
        .max()
        .unwrap_or(0);
    let chunk = opts.chunk.max(1);
    // Layout: chunks interleaved track by track in decode order.
    let build_moov = |offsets: &[Vec<u64>]| -> Vec<u8> {
        let mut m = mvhd(movie_ts, movie_dur, next_id);
        for (i, t) in tracks.iter().enumerate() {
            m.extend_from_slice(&trak(t, opts, x, movie_ts, &offsets[i], true, None));
        }
        m.extend_from_slice(&udta_chpl(&x.chapters)); bx(b"moov", &m) // STRIACHAPTERSMP4 (SR9076): the chapters, none when empty (file tail)
    };
    let nchunks: Vec<usize> = tracks.iter().map(|t| t.samples.len().div_ceil(chunk)).collect();
    let placeholder: Vec<Vec<u64>> = nchunks.iter().map(|&n| alloc::vec![0u64; n]).collect();
    let moov_len = build_moov(&placeholder).len();
    let mdat_body_start = (ftyp.len() + moov_len + 8) as u64;
    let mut offsets: Vec<Vec<u64>> = nchunks.iter().map(|&n| Vec::with_capacity(n)).collect();
    let mut mdat = Vec::new();
    let maxc = nchunks.iter().copied().max().unwrap_or(0);
    for c in 0..maxc {
        for (i, t) in tracks.iter().enumerate() {
            if c >= nchunks[i] {
                continue;
            }
            offsets[i].push(mdat_body_start + mdat.len() as u64);
            for s in t.samples.iter().skip(c * chunk).take(chunk) {
                mdat.extend_from_slice(&s.data);
            }
        }
    }
    let moov = build_moov(&offsets);
    cat(&[&ftyp, &moov, &bx(b"mdat", &mdat)])
}

fn mp4_fragmented(tracks: &[MediaTrack], opts: &Mp4Options, x: &Mp4Extras, movie_ts: u32, next_id: u32, ftyp: Vec<u8>) -> Vec<u8> {
    let movie_dur = tracks
        .iter()
        .map(|t| track_duration(t) * movie_ts as u64 / t.spec.timescale.max(1) as u64)
        .max()
        .unwrap_or(0);
    let mut moov = mvhd(movie_ts, 0, next_id);
    for t in tracks {
        moov.extend_from_slice(&trak(t, opts, x, movie_ts, &[], false, None));
    }
    let mut mvex = Vec::new();
    let mut mehd = Vec::new();
    mehd.u32b(movie_dur as u32);
    mvex.extend_from_slice(&fbx(b"mehd", 0, 0, &mehd));
    for t in tracks {
        let mut b = Vec::new();
        b.u32b(t.spec.id);
        b.u32b(1);
        b.u32b(0);
        b.u32b(0);
        b.u32b(0x0101_0000); // default: depends on others, non-sync
        mvex.extend_from_slice(&fbx(b"trex", 0, 0, &b));
    }
    moov.extend_from_slice(&bx(b"mvex", &mvex)); moov.extend_from_slice(&udta_chpl(&x.chapters)); // STRIACHAPTERSMP4 (SR9076): the chapters, none when empty (file tail)
    let head = cat(&[&ftyp, &bx(b"moov", &moov)]);
    let mut out: Vec<u8> = Vec::new(); // the fragments, offsets relative to their first byte
    let mut frag_at: Vec<usize> = Vec::new();
    let dep = |t: &MediaTrack, i: usize| -> u32 {
        x.sdtp.iter().find(|e| e.0 == t.spec.id).and_then(|(_, b)| b.get(i)).map_or(0, |&d| (d as u32) << 20)
    };

    let per = opts.fragment;
    let nfrag = tracks.iter().map(|t| t.samples.len().div_ceil(per)).max().unwrap_or(0);
    for f in 0..nfrag {
        // Build trafs with data offsets relative to moof start (default-base-is-moof); the moof
        // size is needed first, so build once with zero offsets to measure.
        let build = |moof_len: usize| -> (Vec<u8>, Vec<u8>) {
            let mut trafs = Vec::new();
            let mut data = Vec::new();
            for t in tracks {
                let chunk: Vec<&SampleSpec> = t.samples.iter().skip(f * per).take(per).collect();
                if chunk.is_empty() {
                    continue;
                }
                let mut tfhd = Vec::new();
                tfhd.u32b(t.spec.id);
                let tfhd = fbx(b"tfhd", 0, 0x2_0000, &tfhd);
                let mut tfdt = Vec::new();
                tfdt.u64b(chunk[0].dts as u64);
                let tfdt = fbx(b"tfdt", 1, 0, &tfdt);
                let mut trun = Vec::new();
                trun.u32b(chunk.len() as u32);
                trun.u32b((moof_len + 8 + data.len()) as u32);
                for (k, s) in chunk.iter().enumerate() {
                    trun.u32b(s.duration);
                    trun.u32b(s.data.len() as u32);
                    let sync = if s.keyframe { 0x0200_0000 } else { 0x0101_0000 };
                    trun.u32b(if x.sdtp.is_empty() { sync } else { (sync & !0x0FF0_0000) | dep(t, f * per + k) });
                    trun.u32b((s.pts - s.dts) as i32 as u32);
                    data.extend_from_slice(&s.data);
                }
                let trun = fbx(b"trun", 1, 0x1 | 0x100 | 0x200 | 0x400 | 0x800, &trun);
                trafs.extend_from_slice(&bx(b"traf", &cat(&[&tfhd, &tfdt, &trun])));
            }
            let mut mfhd = Vec::new();
            mfhd.u32b(f as u32 + 1);
            let moof = bx(b"moof", &cat(&[&fbx(b"mfhd", 0, 0, &mfhd), &trafs]));
            (moof, data)
        };
        let (probe, _) = build(0);
        let (moof, data) = build(probe.len());
        frag_at.push(out.len());
        out.extend_from_slice(&moof);
        out.extend_from_slice(&bx(b"mdat", &data));
    }
    let sidx = if x.sidx && !tracks.is_empty() { sidx_box(&tracks[0], per, &frag_at, out.len()) } else { Vec::new() };
    let base = head.len() + sidx.len();
    let mut file = cat(&[&head, &sidx, &out]);
    if x.mfra {
        let mfra = mfra_box(tracks, per, &frag_at, base);
        file.extend_from_slice(&mfra);
    }
    file
}

/// DEMUXSEEK (SR200): a `sidx` (§8.16.3, version 1) over every fragment, the first track as the reference stream: one
/// type-0 reference per moof+mdat, its duration the track's durations in that fragment, starts_with_SAP when its first
/// sample is a sync sample, `first_offset` 0 (the fragments follow the box).
fn sidx_box(t: &MediaTrack, per: usize, frag_at: &[usize], frags_len: usize) -> Vec<u8> {
    let mut b = Vec::new();
    b.u32b(t.spec.id);
    b.u32b(t.spec.timescale);
    b.u64b(t.samples.iter().map(|s| s.pts).min().unwrap_or(0).max(0) as u64);
    b.u64b(0);
    b.u16b(0);
    b.u16b(frag_at.len() as u16);
    for (f, &at) in frag_at.iter().enumerate() {
        let end = frag_at.get(f + 1).copied().unwrap_or(frags_len);
        let dur: u64 = t.samples.iter().skip(f * per).take(per).map(|s| s.duration as u64).sum();
        b.u32b((end - at) as u32 & 0x7FFF_FFFF);
        b.u32b(dur as u32);
        let sap = t.samples.get(f * per).is_some_and(|s| s.keyframe);
        b.u32b(if sap { 0x9000_0000 } else { 0 }); // starts_with_SAP + SAP_type 1 when the fragment opens on a sync sample
    }
    fbx(b"sidx", 1, 0, &b)
}

/// DEMUXSEEK (SR200): `mfra` (§8.8.9): a `tfra` per track (version 1, one-byte traf/trun/sample numbers) with an entry for
/// the first sync sample of each fragment that holds one, then the `mfro` giving the `mfra`'s size.
fn mfra_box(tracks: &[MediaTrack], per: usize, frag_at: &[usize], base: usize) -> Vec<u8> {
    let mut body = Vec::new();
    for t in tracks {
        let mut entries: Vec<(u64, u64, u8)> = Vec::new();
        for (f, &at) in frag_at.iter().enumerate() {
            if let Some((k, s)) = t.samples.iter().skip(f * per).take(per).enumerate().find(|(_, s)| s.keyframe) {
                entries.push((s.pts.max(0) as u64, (base + at) as u64, k as u8 + 1));
            }
        }
        let mut b = Vec::new();
        b.u32b(t.spec.id);
        b.u32b(0); // length_size_of_traf_num / trun_num / sample_num all 0: one byte each
        b.u32b(entries.len() as u32);
        for (time, off, sample) in entries {
            b.u64b(time);
            b.u64b(off);
            b.push(1);
            b.push(1);
            b.push(sample);
        }
        body.extend_from_slice(&fbx(b"tfra", 1, 0, &b));
    }
    let mut mfro = Vec::new();
    mfro.u32b((8 + body.len() + 16) as u32);
    body.extend_from_slice(&fbx(b"mfro", 0, 0, &mfro));
    bx(b"mfra", &body)
}

// ---------------------------------------------------------------------------------------------
// Matroska / WebM
// ---------------------------------------------------------------------------------------------

/// Lacing used for audio blocks by [`mkv`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lacing {
    Xiph,
    Fixed,
    Ebml,
}

#[derive(Debug, Clone)]
pub struct MkvOptions {
    pub webm: bool,
    /// ns per tick; 0 → 1_000_000.
    pub timestamp_scale: u64,
    /// Start a new Cluster every this many blocks (0 → 30).
    pub cluster_blocks: usize,
    pub unknown_size_segment: bool,
    pub unknown_size_cluster: bool,
    /// Write video frames as BlockGroup (with ReferenceBlock on non-keyframes, BlockDuration on
    /// every block) instead of SimpleBlock.
    pub block_groups: bool,
    /// Lace this many consecutive frames of non-video tracks into one block (≤ 1 = no lacing).
    pub lace: usize,
    pub lacing: Lacing,
    /// Write Info/Duration.
    pub duration: bool,
    /// VPLAYAUDIO (rmbp B475): > 0 writes the LAST audio block as a BlockGroup carrying this `DiscardPadding` (ns;
    /// RFC 9559 §5.1.3.5.6) — the Opus/Vorbis end trim inside Matroska.
    pub discard_last_ns: u64,
    /// DEMUXSEEK (SR200): write a SeekHead first in the Segment pointing at Cues written after the Clusters — one CuePoint
    /// per video keyframe block (CueTime, CueTrack, CueClusterPosition relative to the Segment's body).
    pub cues: bool,
    /// NLEPROBEHDR (SR226): per track id, a Colour master written inside the track's Video master.
    pub colour: Vec<(u32, crate::colour::Colour)>,
}

impl Default for MkvOptions {
    fn default() -> Self {
        MkvOptions {
            webm: true,
            timestamp_scale: 0,
            cluster_blocks: 0,
            unknown_size_segment: false,
            unknown_size_cluster: false,
            block_groups: false,
            lace: 0,
            lacing: Lacing::Xiph,
            duration: true,
            discard_last_ns: 0,
            cues: false,
            colour: Vec::new(),
        }
    }
}

fn vint_len(v: u64) -> usize {
    let mut len = 1;
    while len < 8 && v >= (1u64 << (7 * len)) - 1 {
        len += 1;
    }
    len
}

fn put_vint(out: &mut Vec<u8>, v: u64, len: usize) {
    let marked = v | (1u64 << (7 * len));
    out.extend_from_slice(&marked.to_be_bytes()[8 - len..]);
}

fn put_id(out: &mut Vec<u8>, id: u32) {
    let b = id.to_be_bytes();
    let skip = b.iter().position(|&x| x != 0).unwrap_or(3);
    out.extend_from_slice(&b[skip..]);
}

fn el(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 12);
    put_id(&mut v, id);
    put_vint(&mut v, body.len() as u64, vint_len(body.len() as u64));
    v.extend_from_slice(body);
    v
}

fn el_unknown(id: u32, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 12);
    put_id(&mut v, id);
    v.extend_from_slice(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    v.extend_from_slice(body);
    v
}

fn el_uint(id: u32, x: u64) -> Vec<u8> {
    let b = x.to_be_bytes();
    let skip = b.iter().position(|&c| c != 0).unwrap_or(7);
    el(id, &b[skip..])
}

fn el_f64(id: u32, x: f64) -> Vec<u8> {
    el(id, &x.to_bits().to_be_bytes())
}

struct Frame<'a> {
    track: usize,
    ns: i64,
    s: &'a SampleSpec,
}

fn to_ns(ticks: i64, ts: u32) -> i64 {
    (ticks as i128 * 1_000_000_000 / ts.max(1) as i128) as i64
}

/// The EBML header (`webm` or `matroska` DocType) [`mkv`] and [`MkvStream`] write.
fn mkv_header(webm: bool) -> Vec<u8> {
    let mut ebml = Vec::new();
    ebml.extend_from_slice(&el_uint(0x4286, 1));
    ebml.extend_from_slice(&el_uint(0x42F7, 1));
    ebml.extend_from_slice(&el_uint(0x42F2, 4));
    ebml.extend_from_slice(&el_uint(0x42F3, 8));
    ebml.extend_from_slice(&el(0x4282, if webm { b"webm" } else { b"matroska" }));
    ebml.extend_from_slice(&el_uint(0x4287, 4));
    ebml.extend_from_slice(&el_uint(0x4285, 2));
    el(0x1A45_DFA3, &ebml)
}

/// One TrackEntry of `s` with CodecID `codec_id`, CodecPrivate `private` (omitted when empty) and the Video master's
/// `colour` ([`mkv_colour`]'s bytes, empty for none) — the ONE TrackEntry [`mkv`] and [`MkvStream`] write.
fn mkv_track_entry(s: &TrackSpec, codec_id: &str, private: &[u8], colour: &[u8]) -> Vec<u8> {
    let mut e = el_uint(0xD7, s.id as u64);
    e.extend_from_slice(&el_uint(0x73C5, s.id as u64));
    e.extend_from_slice(&el_uint(0x83, if s.kind == TrackKind::Video { 1 } else { 2 }));
    e.extend_from_slice(&el(0x86, codec_id.as_bytes()));
    if !private.is_empty() {
        e.extend_from_slice(&el(0x63A2, private));
    }
    if s.default_duration_ns > 0 {
        e.extend_from_slice(&el_uint(0x23_E383, s.default_duration_ns));
    }
    if s.kind == TrackKind::Video {
        let v = cat(&[&el_uint(0xB0, s.width as u64), &el_uint(0xBA, s.height as u64), colour]);
        e.extend_from_slice(&el(0xE0, &v));
    } else {
        let mut a = cat(&[&el_f64(0xB5, s.sample_rate as f64), &el_uint(0x9F, s.channels as u64)]);
        if s.bit_depth != 0 {
            a.extend_from_slice(&el_uint(0x6264, s.bit_depth as u64));
        }
        e.extend_from_slice(&el(0xE1, &a));
    }
    el(0xAE, &e)
}

/// Every sample as (track index, sample index), merged across tracks in decode order (the earliest dts first; a tie keeps
/// the lower track) — the ONE merge [`mkv`] and [`mux`] write by.
fn decode_order(tracks: &[MediaTrack]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut idx = alloc::vec![0usize; tracks.len()];
    loop {
        let mut pick: Option<(usize, i64)> = None;
        for (i, t) in tracks.iter().enumerate() {
            if let Some(s) = t.samples.get(idx[i]) {
                let d = to_ns(s.dts, t.spec.timescale);
                if pick.is_none_or(|(_, pd)| d < pd) {
                    pick = Some((i, d));
                }
            }
        }
        let Some((i, _)) = pick else { break };
        out.push((i, idx[i]));
        idx[i] += 1;
    }
    out
}

/// Write a Matroska/WebM file. Frames are written in decode order merged across tracks;
/// Matroska block times are the presentation times (`pts`).
pub fn mkv(tracks: &[MediaTrack], opts: &MkvOptions) -> Vec<u8> {
    let scale = if opts.timestamp_scale == 0 { 1_000_000 } else { opts.timestamp_scale };
    let header = mkv_header(opts.webm);

    let end_ns = tracks
        .iter()
        .flat_map(|t| t.samples.iter().map(move |s| to_ns(s.pts + s.duration as i64, t.spec.timescale)))
        .max()
        .unwrap_or(0);
    let mut info = el_uint(0x2A_D7B1, scale);
    if opts.duration {
        info.extend_from_slice(&el_f64(0x4489, end_ns as f64 / scale as f64));
    }
    info.extend_from_slice(&el(0x4D80, b"UnaOS demux_core"));
    info.extend_from_slice(&el(0x5741, b"UnaOS demux_core"));
    let info = el(0x1549_A966, &info);

    let mut tr = Vec::new();
    for t in tracks {
        let s = &t.spec;
        tr.extend_from_slice(&mkv_track_entry(s, s.codec_id, &s.config, &mkv_colour(opts, s.id)));
    }
    let tracks_el = el(0x1654_AE6B, &tr);

    // Merge frames in decode order.
    let mut frames: Vec<Frame> = Vec::new();
    for (i, k) in decode_order(tracks) {
        let s = &tracks[i].samples[k];
        frames.push(Frame { track: i, ns: to_ns(s.pts, tracks[i].spec.timescale), s });
    }

    // Group into blocks (lacing consecutive non-video frames of one track).
    let mut blocks: Vec<Vec<&Frame>> = Vec::new();
    for f in &frames {
        let lace_ok = opts.lace > 1 && tracks[f.track].spec.kind != TrackKind::Video;
        if let Some(last) = blocks.last_mut().filter(|l| lace_ok && l[0].track == f.track && l.len() < opts.lace) {
            last.push(f);
            continue;
        }
        blocks.push(alloc::vec![f]);
    }

    let last_audio = blocks.iter().rposition(|b| tracks[b[0].track].spec.kind != TrackKind::Video);
    let per_cluster = if opts.cluster_blocks == 0 { 30 } else { opts.cluster_blocks };
    let mut clusters = Vec::new();
    let mut cue_at: Vec<(u64, u32, usize)> = Vec::new(); // DEMUXSEEK (SR200): (block ticks, track id, cluster offset)
    for (gi, group) in blocks.chunks(per_cluster).enumerate() {
        let cluster_at = clusters.len();
        let cluster_ticks = group.iter().map(|b| b[0].ns / scale as i64).min().unwrap_or(0).max(0);
        let mut body = el_uint(0xE7, cluster_ticks as u64);
        for (bi, b) in group.iter().enumerate() {
            let pad = if opts.discard_last_ns > 0 && last_audio == Some(gi * per_cluster + bi) { opts.discard_last_ns } else { 0 };
            let f0 = b[0];
            let t = &tracks[f0.track];
            let rel = (f0.ns / scale as i64 - cluster_ticks) as i16;
            let mut blk = Vec::new();
            put_vint(&mut blk, t.spec.id as u64, vint_len(t.spec.id as u64));
            blk.extend_from_slice(&rel.to_be_bytes());
            let laced = b.len() > 1;
            let lacing_bits = if laced {
                match opts.lacing {
                    Lacing::Xiph => 0x02,
                    Lacing::Fixed => 0x04,
                    Lacing::Ebml => 0x06,
                }
            } else {
                0
            };
            let video = t.spec.kind == TrackKind::Video;
            let use_group = opts.block_groups && video;
            let key = b.iter().all(|f| f.s.keyframe);
            if opts.cues && video && key {
                cue_at.push(((f0.ns / scale as i64).max(0) as u64, t.spec.id, cluster_at));
            }
            let flags = lacing_bits | if key && !use_group && pad == 0 { 0x80 } else { 0 };
            blk.push(flags);
            if laced {
                blk.push((b.len() - 1) as u8);
                match opts.lacing {
                    Lacing::Xiph => {
                        for f in &b[..b.len() - 1] {
                            let mut n = f.s.data.len();
                            while n >= 255 {
                                blk.push(255);
                                n -= 255;
                            }
                            blk.push(n as u8);
                        }
                    }
                    Lacing::Ebml => {
                        let first = b[0].s.data.len() as u64;
                        put_vint(&mut blk, first, vint_len(first));
                        let mut prev = first as i64;
                        for f in &b[1..b.len() - 1] {
                            let cur = f.s.data.len() as i64;
                            let diff = cur - prev;
                            // Smallest length whose signed range holds diff.
                            let mut len = 1;
                            while len < 8 && !(diff.abs() < (1i64 << (7 * len - 1)) - 1) {
                                len += 1;
                            }
                            let bias = (1i64 << (7 * len - 1)) - 1;
                            put_vint(&mut blk, (diff + bias) as u64, len);
                            prev = cur;
                        }
                    }
                    Lacing::Fixed => {}
                }
            }
            for f in b {
                blk.extend_from_slice(&f.s.data);
            }
            if use_group {
                let mut g = el(0xA1, &blk);
                let dur_ns = to_ns(f0.s.duration as i64, t.spec.timescale);
                g.extend_from_slice(&el_uint(0x9B, (dur_ns / scale as i64) as u64));
                if !key {
                    g.extend_from_slice(&el(0xFB, &[0xFF])); // −1: the previous frame
                }
                body.extend_from_slice(&el(0xA0, &g));
            } else if pad > 0 {
                let mut g = el(0xA1, &blk);
                g.extend_from_slice(&el(0x75A2, &(pad as i64).to_be_bytes())); // DiscardPadding, a signed integer
                body.extend_from_slice(&el(0xA0, &g));
            } else {
                body.extend_from_slice(&el(0xA3, &blk));
            }
        }
        if opts.unknown_size_cluster {
            clusters.extend_from_slice(&el_unknown(0x1F43_B675, &body));
        } else {
            clusters.extend_from_slice(&el(0x1F43_B675, &body));
        }
    }
    let seg_body = if opts.cues {
        // SeekHead with an 8-byte SeekPosition: its size does not depend on where the Cues land.
        let seek_head = |cues_pos: u64| -> Vec<u8> {
            let seek = cat(&[&el(0x53AB, &[0x1C, 0x53, 0xBB, 0x6B]), &el(0x53AC, &cues_pos.to_be_bytes())]);
            el(0x114D_9B74, &el(0x4DBB, &seek))
        };
        let lead = seek_head(0).len() + info.len() + tracks_el.len();
        let mut cues = Vec::new();
        for &(ticks, id, at) in &cue_at {
            let pos = cat(&[&el_uint(0xF7, id as u64), &el_uint(0xF1, (lead + at) as u64)]);
            cues.extend_from_slice(&el(0xBB, &cat(&[&el_uint(0xB3, ticks), &el(0xB7, &pos)])));
        }
        let cues = el(0x1C53_BB6B, &cues);
        cat(&[&seek_head((lead + clusters.len()) as u64), &info, &tracks_el, &clusters, &cues])
    } else {
        cat(&[&info, &tracks_el, &clusters])
    };
    let seg = if opts.unknown_size_segment { el_unknown(0x1853_8067, &seg_body) } else { el(0x1853_8067, &seg_body) };
    cat(&[&header, &seg])
}

// ---------------------------------------------------------------------------------------------
// Remux
// ---------------------------------------------------------------------------------------------

/// Lift a demuxed file back into writer input, keeping every packet byte-exact: the remux path
/// (e.g. progressive MP4 → WebM or fragmented MP4) used to put a real AV1 stream into container
/// shapes Chromium can then judge. Returns `None` for a track whose codec has no mapping in both
/// containers here (AV1, VP8, VP9, Opus, test pattern).
///
/// The source must be MP4 (or carry only test-pattern tracks): an MP4 configuration record
/// (`av1C`, `vpcC`, `dOps`) is what both writers emit, and Matroska's CodecPrivate for VP9
/// (absent) and Opus (`OpusHead`, little-endian) is not convertible here — that is the ceiling.
pub fn remux_tracks(d: &crate::Demuxer) -> Option<Vec<MediaTrack>> {
    use crate::Codec;
    let mut out = Vec::new();
    if d.format() != crate::Format::Mp4 && d.tracks().iter().any(|t| t.codec != Codec::TestPattern) {
        return None;
    }
    for (i, t) in d.tracks().iter().enumerate() {
        let (fourcc, config_box, codec_id): ([u8; 4], Option<[u8; 4]>, &'static str) = match t.codec {
            Codec::Av1 => (*b"av01", Some(*b"av1C"), "V_AV1"),
            Codec::Vp9 => (*b"vp09", Some(*b"vpcC"), "V_VP9"),
            Codec::Vp8 => (*b"vp08", Some(*b"vpcC"), "V_VP8"),
            Codec::Opus => (*b"Opus", Some(*b"dOps"), "A_OPUS"),
            Codec::TestPattern => (*b"utp1", None, "V_UNAOS/TESTPATTERN"),
            Codec::Pcm { bits: 16, float: false, big_endian: false } => (*b"sowt", None, "A_PCM/INT/LIT"),
            _ => return None,
        };
        // Writer timescale: the MP4 media timescale, or 1 GHz-ns for Matroska input (reduced to
        // 1 MHz so 32-bit MP4 fields hold it).
        let (ts, div) = if t.timebase.num == 1 && t.timebase.den <= u32::MAX as u64 {
            (t.timebase.den as u32, 1i64)
        } else {
            (1_000_000u32, 1000i64)
        };
        let conv = |ticks: i64| if div == 1 { ticks } else { t.to_ns(ticks) / div };
        let samples = d
            .track_samples(i)
            .map(|s| SampleSpec {
                data: d.packet_at(s).data,
                dts: conv(s.dts),
                pts: conv(s.pts),
                duration: conv(s.duration as i64) as u32,
                keyframe: s.keyframe,
            })
            .collect();
        out.push(MediaTrack {
            spec: TrackSpec {
                id: t.id,
                kind: t.kind,
                fourcc,
                config_box,
                codec_id,
                config: t.config.clone(),
                timescale: ts,
                width: t.width as u16,
                height: t.height as u16,
                sample_rate: t.sample_rate,
                channels: t.channels,
                bit_depth: match t.codec { Codec::Pcm { bits, .. } => bits, _ => 0 },
                default_duration_ns: 0,
            },
            samples,
        });
    }
    Some(out)
}

/// NLEPROBEHDR (SR226): the `colr` / `mdcv` / `clli` boxes [`Mp4Extras::colour`] gives track `id` (empty when none).
fn entry_colour(x: &Mp4Extras, id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let Some((_, c)) = x.colour.iter().find(|(t, _)| *t == id) else { return out };
    let mut colr = Vec::new();
    colr.extend_from_slice(if c.full_range.is_some() { b"nclx" } else { b"nclc" });
    colr.u16b(c.primaries as u16);
    colr.u16b(c.transfer as u16);
    colr.u16b(c.matrix as u16);
    if let Some(full) = c.full_range {
        colr.push(if full { 0x80 } else { 0 });
    }
    out.extend_from_slice(&bx(b"colr", &colr));
    if let Some(m) = c.mastering {
        let mut b = Vec::new();
        for p in [m.primaries[1], m.primaries[2], m.primaries[0]] {
            b.u16b(p[0]);
            b.u16b(p[1]);
        }
        b.u16b(m.white[0]);
        b.u16b(m.white[1]);
        b.u32b(m.max_lum);
        b.u32b(m.min_lum);
        out.extend_from_slice(&bx(b"mdcv", &b));
    }
    if let Some(l) = c.light {
        let mut b = Vec::new();
        b.u16b(l.max_cll);
        b.u16b(l.max_fall);
        out.extend_from_slice(&bx(b"clli", &b));
    }
    out
}

/// NLEPROBEHDR (SR226): the Matroska Colour master [`MkvOptions::colour`] gives track `id` (empty when none): the code
/// points, Range (1 limited, 2 full; omitted when `None`), MaxCLL / MaxFALL and MasteringMetadata as floats.
fn mkv_colour(opts: &MkvOptions, id: u32) -> Vec<u8> {
    let Some((_, c)) = opts.colour.iter().find(|(t, _)| *t == id) else { return Vec::new() };
    let mut b = cat(&[&el_uint(0x55B1, c.matrix as u64), &el_uint(0x55BA, c.transfer as u64), &el_uint(0x55BB, c.primaries as u64)]);
    if let Some(full) = c.full_range {
        b.extend_from_slice(&el_uint(0x55B9, if full { 2 } else { 1 }));
    }
    if let Some(l) = c.light {
        b.extend_from_slice(&el_uint(0x55BC, l.max_cll as u64));
        b.extend_from_slice(&el_uint(0x55BD, l.max_fall as u64));
    }
    if let Some(m) = c.mastering {
        let mut mm = Vec::new();
        for (i, v) in m.primaries.iter().flatten().chain(m.white.iter()).enumerate() {
            mm.extend_from_slice(&el_f64(0x55D1 + i as u32, *v as f64 / 50_000.0));
        }
        mm.extend_from_slice(&el_f64(0x55D9, m.max_lum as f64 / 10_000.0));
        mm.extend_from_slice(&el_f64(0x55DA, m.min_lum as f64 / 10_000.0));
        b.extend_from_slice(&el(0x55D0, &mm));
    }
    el(0x55B0, &b)
}

/// NLE6EXPORTAAC (rmbp-ledger B960): an AAC track (`mp4a` + `esds`), one raw_data_block per sample of 1024 frames,
/// timescale = the sample rate. `asc` is the AudioSpecificConfig (audio_core `aac::enc::Encoder::asc`); `config` holds the
/// whole `esds` body (the full-box word, ES_Descriptor -> DecoderConfigDescriptor (objectTypeIndication 0x40, audio
/// stream) -> DecoderSpecificInfo = `asc`, SLConfigDescriptor 2), which the reader's `parse_esds` takes back to the ASC.
/// [`mkv`] does not take this track (it writes `config` verbatim); [`MkvStream`] does (NLE6EXPORTMKV B966, AACENC-MKV:
/// `A_AAC` with the ASC out of the `esds` as CodecPrivate; the edit list refused under Matroska). The encoder's priming is trimmed by [`mp4a_edit_list`] through [`Mp4Extras::edit_lists`].
pub fn mp4a_track(id: u32, sample_rate: u32, channels: u16, asc: &[u8], units: Vec<Vec<u8>>, avg_bitrate: u32) -> MediaTrack {
    let biggest = units.iter().map(|u| u.len()).max().unwrap_or(0) as u32;
    let spec = mp4a_spec(id, sample_rate, channels, asc, biggest, avg_bitrate);
    let samples = units.into_iter().enumerate().map(|(i, data)| mp4a_sample(i as u64, data)).collect();
    MediaTrack { spec, samples }
}

/// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): [`mp4a_track`]'s sample entry alone, from its biggest unit's size (the esds's
/// buffer size and max bitrate), so a streamed export states it at the end ([`Mp4Stream::respec`]).
pub fn mp4a_spec(id: u32, sample_rate: u32, channels: u16, asc: &[u8], biggest: u32, avg_bitrate: u32) -> TrackSpec {
    let desc = |tag: u8, body: &[u8]| -> Vec<u8> {
        let mut d = alloc::vec![tag];
        let n = body.len();
        d.extend_from_slice(&[0x80 | ((n >> 21) & 0x7F) as u8, 0x80 | ((n >> 14) & 0x7F) as u8, 0x80 | ((n >> 7) & 0x7F) as u8, (n & 0x7F) as u8]);
        d.extend_from_slice(body);
        d
    };
    let max_bitrate = (biggest as u64 * 8 * sample_rate as u64 / 1024).max(avg_bitrate as u64) as u32;
    let mut dcd = alloc::vec![0x40u8, 0x15];
    dcd.extend_from_slice(&biggest.to_be_bytes()[1..]);
    dcd.u32b(max_bitrate);
    dcd.u32b(avg_bitrate);
    dcd.extend_from_slice(&desc(0x05, asc));
    let mut es = alloc::vec![0u8, 0, 0]; // ES_ID 0, no dependence / URL / OCR
    es.extend_from_slice(&desc(0x04, &dcd));
    es.extend_from_slice(&desc(0x06, &[0x02]));
    let mut config = alloc::vec![0u8; 4]; // the full-box version and flags
    config.extend_from_slice(&desc(0x03, &es));
    TrackSpec {
        id,
        kind: TrackKind::Audio,
        fourcc: *b"mp4a",
        config_box: Some(*b"esds"),
        codec_id: "A_AAC",
        config,
        timescale: sample_rate,
        width: 0,
        height: 0,
        sample_rate,
        channels,
        bit_depth: 16,
        default_duration_ns: 0,
    }
}

/// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): [`mp4a_track`]'s unit `index` (1024 samples each).
pub fn mp4a_sample(index: u64, data: Vec<u8>) -> SampleSpec {
    SampleSpec { data, dts: index as i64 * 1024, pts: index as i64 * 1024, duration: 1024, keyframe: true }
}

/// The [`Mp4Extras::edit_lists`] entry of an [`mp4a_track`]: skip `priming` media samples, present `frames` (in the
/// default movie timescale, 1000).
pub fn mp4a_edit_list(id: u32, sample_rate: u32, priming: u32, frames: u64) -> (u32, Vec<(u32, i64, i32)>) {
    let seg = (frames as u128 * 1000 / sample_rate.max(1) as u128) as u32;
    (id, alloc::vec![(seg, priming as i64, 0x0001_0000)])
}

#[cfg(test)]
mod tests {
    /// SWAPBACKVPLAY (rmbp-ledger B956): the stand-in's pixels, pinned. FNV-1a 64 of `test_pattern_rgba(64, 48, n)`,
    /// derived off-tree by a line-for-line port of the painter; the kernel's `tests nle` pins frame 1 (`STANDIN_KAT`,
    /// `unaos/crates/kernel/src/video/player.rs`) and gneiss_pal's stand-in decode is pinned to it too.
    #[test]
    fn stand_in_kat() {
        let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        assert_eq!(fnv(&super::test_pattern_rgba(64, 48, 0)), 0x9b3e_eb3c_004c_17a5);
        assert_eq!(fnv(&super::test_pattern_rgba(64, 48, 1)), 0xdb29_ef26_80d9_5484);
        for n in [0u32, 1, 42, 999_999] {
            assert_eq!(super::test_pattern_counter(&super::test_pattern_rgba(64, 48, n), 64, 48), Some(n));
        }
    }

    /// NLE6EXPORTAAC (rmbp-ledger B960): the `mp4a` / `esds` track and its priming edit read back through the demuxer.
    #[test]
    fn mp4a_track_round_trip() {
        use alloc::vec;
        let asc = [0x11u8, 0x90];
        let units: alloc::vec::Vec<alloc::vec::Vec<u8>> = (0..5u8).map(|i| vec![0x21, i, 0x40]).collect();
        let t = super::mp4a_track(1, 48000, 2, &asc, units.clone(), 128000);
        let x = super::Mp4Extras { edit_lists: vec![super::mp4a_edit_list(1, 48000, 1024, 3000)], ..Default::default() };
        let mp4 = super::mp4_with(&[t], &super::Mp4Options::default(), &x);
        let d = crate::Demuxer::open(mp4).unwrap();
        let tr = &d.tracks()[0];
        assert_eq!(tr.codec, crate::Codec::Aac);
        assert_eq!(tr.config, asc.to_vec());
        assert_eq!((tr.sample_rate, tr.channels), (48000, 2));
        assert_eq!(tr.edit.map(|e| e.media_time), Some(1024));
        let got: alloc::vec::Vec<_> = d.track_samples(0).map(|s| (s.dts, s.duration, d.packet_at(s).data)).collect();
        assert_eq!(got.len(), 5);
        for (i, (dts, dur, data)) in got.into_iter().enumerate() {
            assert_eq!((dts, dur, data), (i as i64 * 1024, 1024, units[i].clone()));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// NLE6EXPORTONE (rmbp-ledger B963; handlers.md §5 NLE6's NLE6EXPORT-TRACK / -STREAM, BP-handlers-14): the ONE coded video
// track both export faces mux, and the streamed MP4 (the classic non-faststart layout: ftyp, a 64-bit mdat written sample
// by sample, the moov at the end through the same `mvhd` / `trak` [`mp4_with`] writes; the reader finds a moov anywhere).
// ---------------------------------------------------------------------------------------------

/// NLE6EXPORT-TRACK (B963): the ONE coded-video sample entry both export faces write (Stria's `nle_export` `video_track`
/// and the kernel's `nle export`): `fourcc` / `config_box` / `config` (e.g. `avc1` / `avcC` / the encoder's avcC),
/// `width x height`, timescale = `tb.den` (the project's fps), one sample lasting `tb.num` ticks.
pub fn coded_video_spec(id: u32, fourcc: [u8; 4], config_box: Option<[u8; 4]>, config: Vec<u8>, width: u16, height: u16, tb: crate::Timebase) -> TrackSpec {
    let num = tb.num.max(1) as u32;
    TrackSpec {
        id,
        kind: TrackKind::Video,
        fourcc,
        config_box,
        codec_id: "",
        config,
        timescale: tb.den as u32,
        width,
        height,
        sample_rate: 0,
        channels: 0,
        bit_depth: 0,
        default_duration_ns: num as u64 * 1_000_000_000 / tb.den.max(1),
    }
}

/// One coded unit at its (dts, pts) in `tb` ticks (pts != dts writes `ctts`), lasting one tick.
pub fn coded_video_sample(tb: crate::Timebase, keyframe: bool, data: Vec<u8>, dts: i64, pts: i64) -> SampleSpec {
    let num = tb.num.max(1) as u32;
    SampleSpec { data, dts: dts * num as i64, pts: pts * num as i64, duration: num, keyframe }
}

/// [`coded_video_spec`]'s track with its units `(keyframe, data, dts, pts)` (ticks of `tb`), each a [`coded_video_sample`].
pub fn coded_video_track(spec: TrackSpec, tb: crate::Timebase, units: impl IntoIterator<Item = (bool, Vec<u8>, i64, i64)>) -> MediaTrack {
    let samples = units.into_iter().map(|(k, data, dts, pts)| coded_video_sample(tb, k, data, dts, pts)).collect();
    MediaTrack { spec, samples }
}

/// Where [`Mp4Stream`] writes: bytes at an absolute file offset (appends at the end, one patch of the mdat size).
pub trait Sink {
    type Error;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error>;
}

impl Sink for Vec<u8> {
    type Error = core::convert::Infallible;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), Self::Error> {
        let (o, e) = (off as usize, off as usize + bytes.len());
        if self.len() < e {
            self.resize(e, 0);
        }
        self[o..e].copy_from_slice(bytes);
        Ok(())
    }
}

/// One streamed track: its spec, the samples' tables (data emptied once written), sizes and file offsets.
struct Streamed {
    spec: TrackSpec,
    samples: Vec<SampleSpec>,
    sizes: Vec<u32>,
    offsets: Vec<u64>,
}

/// NLE6EXPORT-STREAM (B963): an MP4 written as it is made. [`Mp4Stream::begin`] writes the ftyp and a 64-bit `mdat` header,
/// [`Mp4Stream::push`] writes each sample's bytes at the end and keeps only its table entry, [`Mp4Stream::finish`] writes
/// the `moov` (one sample per chunk, `stco` = the recorded offsets, `co64` past 4 GiB) and patches the mdat's size. The
/// sample tables are the ones [`mp4`] writes for the same tracks (only the chunk offsets differ). Progressive only:
/// `Mp4Options::fragment` is ignored.
pub struct Mp4Stream<S: Sink> {
    sink: S,
    end: u64,
    mdat_at: u64,
    video_bytes: u64,
    tracks: Vec<Streamed>,
}

impl<S: Sink> Mp4Stream<S> {
    /// Start the file at offset 0 of `sink`: [`mp4`]'s ftyp, then `mdat` with a 0 largesize (patched by `finish`).
    pub fn begin(mut sink: S) -> Result<Self, S::Error> {
        let one = mp4(&[], &Mp4Options::default());
        let n = u32::from_be_bytes([one[0], one[1], one[2], one[3]]) as usize;
        let mut head = Vec::with_capacity(n + 16);
        head.extend_from_slice(&one[..n]);
        head.u32b(1);
        head.extend_from_slice(b"mdat");
        head.u64b(0);
        sink.write_at(0, &head)?;
        Ok(Mp4Stream { sink, end: head.len() as u64, mdat_at: n as u64, video_bytes: 0, tracks: Vec::new() })
    }

    /// Add a track (any time before `finish`; the moov lists tracks in this order); its index for [`Mp4Stream::push`].
    pub fn track(&mut self, spec: TrackSpec) -> usize {
        self.tracks.push(Streamed { spec, samples: Vec::new(), sizes: Vec::new(), offsets: Vec::new() });
        self.tracks.len() - 1
    }

    /// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): restate track `track`'s sample entry before `finish` (one known only at the
    /// end: an `mp4a_spec`'s biggest unit).
    pub fn respec(&mut self, track: usize, spec: TrackSpec) {
        self.tracks[track].spec = spec;
    }

    /// Write sample `s` of track `track` (an index from [`Mp4Stream::track`]) at the end of the file.
    pub fn push(&mut self, track: usize, mut s: SampleSpec) -> Result<(), S::Error> {
        self.sink.write_at(self.end, &s.data)?;
        let n = s.data.len();
        let t = &mut self.tracks[track];
        t.offsets.push(self.end);
        t.sizes.push(n as u32);
        if t.spec.kind == TrackKind::Video {
            self.video_bytes += n as u64;
        }
        self.end += n as u64;
        s.data = Vec::new();
        t.samples.push(s);
        Ok(())
    }

    /// The bytes written so far.
    pub fn len(&self) -> u64 {
        self.end
    }

    /// The video tracks' sample bytes written so far.
    pub fn video_bytes(&self) -> u64 {
        self.video_bytes
    }

    /// Write the `moov` at the end and patch the mdat's size; the sink and the file's length. `x` is what [`mp4_with`] takes
    /// (NLE6EXPORTAAC rmbp-ledger B960: the AAC track's priming edit list), so the one-shot and the stream write one moov.
    pub fn finish(mut self, opts: &Mp4Options, x: &Mp4Extras) -> Result<(S, u64), S::Error> {
        let movie_ts = if opts.movie_timescale == 0 { 1000 } else { opts.movie_timescale };
        let mut o = opts.clone();
        o.chunk = 1;
        o.co64 = opts.co64 || self.end > u32::MAX as u64;
        let built: Vec<(MediaTrack, Vec<u32>, Vec<u64>)> =
            core::mem::take(&mut self.tracks).into_iter().map(|t| (MediaTrack { spec: t.spec, samples: t.samples }, t.sizes, t.offsets)).collect();
        let next_id = built.iter().map(|(t, _, _)| t.spec.id).max().unwrap_or(0) + 1;
        let movie_dur = built.iter().map(|(t, _, _)| track_duration(t) * movie_ts as u64 / t.spec.timescale.max(1) as u64).max().unwrap_or(0);
        let mut m = mvhd(movie_ts, movie_dur, next_id);
        for (t, sizes, offsets) in &built {
            m.extend_from_slice(&trak(t, &o, x, movie_ts, &offsets[..], true, Some(&sizes[..])));
        }
        m.extend_from_slice(&udta_chpl(&x.chapters)); let moov = bx(b"moov", &m); // STRIAEXPORT (SR1365): the chapters, as mp4_with writes them (none when empty)
        self.sink.write_at(self.end, &moov)?;
        let mdat_len = self.end - self.mdat_at;
        self.sink.write_at(self.mdat_at + 8, &mdat_len.to_be_bytes())?;
        let total = self.end + moov.len() as u64;
        Ok((self.sink, total))
    }
}

#[cfg(test)]
mod stream_kats {
    use super::*;
    use alloc::vec;

    fn units(n: i64) -> Vec<(bool, Vec<u8>, i64, i64)> {
        // decode order with B pictures: pts = dts + 1 on anchors after the first, dts - 1 on the B between them
        (0..n).map(|i| (i % 10 == 0, vec![(i * 7) as u8; 40 + (i as usize * 13) % 50], i, if i == 0 { 0 } else if i % 2 == 1 { i + 1 } else { i - 1 })).collect()
    }

    /// NLE6EXPORT-TRACK (B963): the constructor writes the bytes the retired literal (Stria's `video_track`, the kernel's
    /// `Exp::write`) wrote, at an integer fps and at 30000/1001.
    #[test]
    fn coded_video_track_is_the_retired_literal() {
        for tb in [crate::Timebase { num: 1, den: 25 }, crate::Timebase { num: 1001, den: 30000 }] {
            let cfg = vec![1u8, 0x42, 0xc0, 0x1e, 0xff, 0xe1];
            let u = units(24);
            let num = tb.num.max(1) as u32;
            let literal = MediaTrack {
                spec: TrackSpec {
                    id: 1,
                    kind: TrackKind::Video,
                    fourcc: *b"avc1",
                    config_box: Some(*b"avcC"),
                    codec_id: "",
                    config: cfg.clone(),
                    timescale: tb.den as u32,
                    width: 64,
                    height: 48,
                    sample_rate: 0,
                    channels: 0,
                    bit_depth: 0,
                    default_duration_ns: num as u64 * 1_000_000_000 / tb.den.max(1),
                },
                samples: u.iter().map(|(k, d, dts, pts)| SampleSpec { data: d.clone(), dts: dts * num as i64, pts: pts * num as i64, duration: num, keyframe: *k }).collect(),
            };
            let one = coded_video_track(coded_video_spec(1, *b"avc1", Some(*b"avcC"), cfg, 64, 48, tb), tb, u);
            assert_eq!(mp4(&[one], &Mp4Options::default()), mp4(&[literal], &Mp4Options::default()));
        }
    }

    /// The top-level box `kind` of an MP4 (32- or 64-bit sizes).
    fn top<'a>(b: &'a [u8], kind: &[u8; 4]) -> &'a [u8] {
        let mut p = 0usize;
        while p + 8 <= b.len() {
            let mut n = u32::from_be_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]) as usize;
            if n == 1 {
                n = u64::from_be_bytes(b[p + 8..p + 16].try_into().unwrap()) as usize;
            }
            if &b[p + 4..p + 8] == kind {
                return &b[p..p + n];
            }
            p += n.max(8);
        }
        panic!("no top-level box");
    }

    /// NLE6EXPORT-STREAM (B963): the streamed file of {B-ordered video, PCM16} holds the one-shot file's samples, and its
    /// moov is the one-shot moov byte for byte outside the `stco` entries (the sample tables identical).
    #[test]
    fn streamed_moov_is_the_one_shot_moov() {
        let tb = crate::Timebase { num: 1, den: 25 };
        let video = coded_video_track(coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 2, 3], 64, 48, tb), tb, units(30));
        let pcm: Vec<i16> = (0..48_000 * 2 * 30 / 25).map(|i| (i % 2000) as i16 - 1000).collect();
        let audio = pcm16_track(2, 48_000, 2, &pcm, 1024);
        let one = mp4(&[video.clone(), audio.clone()], &Mp4Options::default());
        let mut st = Mp4Stream::begin(Vec::new()).unwrap();
        for t in [video, audio] {
            let i = st.track(t.spec);
            for s in t.samples {
                st.push(i, s).unwrap();
            }
        }
        let (file, n) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
        assert_eq!(n as usize, file.len());
        let (da, db) = (crate::Demuxer::open(one.clone()).unwrap(), crate::Demuxer::open(file.clone()).unwrap());
        assert_eq!(da.tracks().len(), 2);
        assert_eq!(db.tracks().len(), 2);
        for i in 0..2 {
            let (a, b): (Vec<_>, Vec<_>) = (da.track_samples(i).collect(), db.track_samples(i).collect());
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(b.iter()) {
                assert_eq!((x.size, x.dts, x.pts, x.duration, x.keyframe), (y.size, y.dts, y.pts, y.duration, y.keyframe));
                assert_eq!(da.sample_data(x), db.sample_data(y));
            }
        }
        let (ma, mb) = (top(&one, b"moov"), top(&file, b"moov"));
        assert_eq!(ma.len(), mb.len());
        let mut skip = vec![false; ma.len()];
        for p in 4..ma.len().saturating_sub(4) {
            if &ma[p..p + 4] == b"stco" {
                let size = u32::from_be_bytes([ma[p - 4], ma[p - 3], ma[p - 2], ma[p - 1]]) as usize;
                for k in p + 12..p - 4 + size {
                    skip[k] = true;
                }
            }
        }
        assert!(skip.iter().any(|&s| s));
        for k in 0..ma.len() {
            assert!(skip[k] || ma[k] == mb[k], "moov differs at byte {}", k);
        }
    }

    /// NLE6EXPORT-STREAMPCM (rmbp-ledger B976): {B-ordered video, PCM16} pushed by the export's ONE interleave rule (a
    /// 1024-frame packet once it ends by the end of the last video frame pushed; the rest after) demuxes to the one-shot
    /// file's samples with the one-shot moov outside `stco`, and its mdat interleaves; the split constructors are the old
    /// builders' bytes.
    #[test]
    fn streamed_interleave_is_the_one_shot() {
        let tb = crate::Timebase { num: 1, den: 25 };
        let video = coded_video_track(coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 2, 3], 64, 48, tb), tb, units(30));
        let pcm: Vec<i16> = (0..48_000 * 2 * 30 / 25 + 2 * 300).map(|i| (i % 1777) as i16 - 888).collect();
        let audio = pcm16_track(2, 48_000, 2, &pcm, 1024);
        let one = mp4(&[video.clone(), audio.clone()], &Mp4Options::default());
        let split = MediaTrack { spec: pcm16_spec(2, 48_000, 2), samples: pcm.chunks(2048).enumerate().map(|(i, c)| pcm16_sample(i as u64 * 1024, c, 2)).collect() };
        assert_eq!(mp4(&[split], &Mp4Options::default()), mp4(&[audio.clone()], &Mp4Options::default()));
        let aus: Vec<Vec<u8>> = (0..9u8).map(|i| vec![i; 10 + i as usize * 7]).collect();
        let a1 = mp4a_track(2, 48_000, 2, &[0x11, 0x90], aus.clone(), 128_000);
        let a2 = MediaTrack { spec: mp4a_spec(2, 48_000, 2, &[0x11, 0x90], 66, 128_000), samples: aus.into_iter().enumerate().map(|(i, d)| mp4a_sample(i as u64, d)).collect() };
        assert_eq!(mp4(&[a1], &Mp4Options::default()), mp4(&[a2], &Mp4Options::default()));
        let mut st = Mp4Stream::begin(Vec::new()).unwrap();
        let vi = st.track(video.spec.clone());
        let mut ai = None;
        let mut next = 0usize;
        for (k, s) in video.samples.iter().enumerate() {
            st.push(vi, s.clone()).unwrap();
            let due = (k as u64 + 1) * 48_000 / 25;
            while next < audio.samples.len() && (audio.samples[next].dts as u64) + 1024 <= due {
                let i = *ai.get_or_insert_with(|| st.track(audio.spec.clone()));
                st.push(i, audio.samples[next].clone()).unwrap();
                next += 1;
            }
        }
        let i = *ai.get_or_insert_with(|| st.track(audio.spec.clone()));
        for s in &audio.samples[next..] {
            st.push(i, s.clone()).unwrap();
        }
        let (file, n) = st.finish(&Mp4Options::default(), &Mp4Extras::default()).unwrap();
        assert_eq!(n as usize, file.len());
        let (da, db) = (crate::Demuxer::open(one.clone()).unwrap(), crate::Demuxer::open(file.clone()).unwrap());
        assert_eq!(db.tracks().len(), 2);
        for t in 0..2 {
            let (a, b): (Vec<_>, Vec<_>) = (da.track_samples(t).collect(), db.track_samples(t).collect());
            assert_eq!(a.len(), b.len());
            for (x, y) in a.iter().zip(b.iter()) {
                assert_eq!((x.size, x.dts, x.pts, x.duration, x.keyframe), (y.size, y.dts, y.pts, y.duration, y.keyframe));
                assert_eq!(da.sample_data(x), db.sample_data(y));
            }
        }
        let first_audio = db.track_samples(1).map(|s| s.offset).min().unwrap();
        let last_video = db.track_samples(0).map(|s| s.offset).max().unwrap();
        assert!(first_audio < last_video, "the streamed mdat interleaves");
        let (ma, mb) = (top(&one, b"moov"), top(&file, b"moov"));
        assert_eq!(ma.len(), mb.len());
        let mut skip = vec![false; ma.len()];
        for p in 4..ma.len().saturating_sub(4) {
            if &ma[p..p + 4] == b"stco" {
                let size = u32::from_be_bytes([ma[p - 4], ma[p - 3], ma[p - 2], ma[p - 1]]) as usize;
                for k in p + 12..p - 4 + size {
                    skip[k] = true;
                }
            }
        }
        for k in 0..ma.len() {
            assert!(skip[k] || ma[k] == mb[k], "moov differs at byte {}", k);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// NLE6EXPORTMKV (rmbp-ledger B966; handlers.md §5 NLE6's NLE6EXPORT-MKV, BP-handlers-14): the export's Matroska. ONE
// container rule (the output file's extension, [`Container::of`]), the streamed Matroska beside B963's [`Mp4Stream`] on the
// same [`Sink`], the ONE stream type the kernel holds ([`MuxStream`]) and the one-shot over it ([`mux`]). [`mkv`] stays the
// remux / KAT writer; both write their EBML header, TrackEntry and decode order through the same `mkv_header` /
// `mkv_track_entry` / `decode_order`.
// ---------------------------------------------------------------------------------------------

/// NLE6EXPORTMKV (B966): the export's container. THE RULE (both faces): the output file's extension names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    Mkv,
}

impl Container {
    /// `<stem>.mp4` -> MP4, `<stem>.mkv` -> Matroska (ASCII case-insensitive); anything else None (refused).
    pub fn of(name: &str) -> Option<Container> {
        let n = name.len();
        if n <= 4 || !name.is_char_boundary(n - 4) {
            return None;
        }
        let e = &name[n - 4..];
        if e.eq_ignore_ascii_case(".mp4") {
            Some(Container::Mp4)
        } else if e.eq_ignore_ascii_case(".mkv") {
            Some(Container::Mkv)
        } else {
            None
        }
    }

    /// The extension a face names its file with (`movie.<ext>`).
    pub fn ext(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
        }
    }
}

/// [`MkvStream`]'s TimestampScale (1 ms ticks: a SimpleBlock's i16 relative time spans 32 s).
const MKV_SCALE: u64 = 1_000_000;
/// The bytes reserved after Info for the Tracks (written at `finish`: a track may be declared after the first block).
const MKV_TRACKS_ROOM: usize = 1024;
/// A Cluster spans at most this many ticks (5 s).
const MKV_CLUSTER_TICKS: i64 = 5000;
/// An 8-byte EBML size of "unknown" (RFC 8794 §6.2): the Segment's and each Cluster's until patched.
const MKV_UNKNOWN: [u8; 8] = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

/// A Void element (0xEC) exactly `n` bytes long (`n` >= 2).
fn mkv_void(n: usize) -> Vec<u8> {
    let mut v = alloc::vec![0xEC];
    if n >= 9 {
        put_vint(&mut v, (n - 9) as u64, 8);
        v.resize(n, 0);
    } else {
        v.push(0x80 | (n.max(2) - 2) as u8);
        v.resize(n.max(2), 0);
    }
    v
}

/// One Seek (SeekID `id`, an 8-byte SeekPosition `pos`): its size does not depend on `pos`.
fn mkv_seek(id: [u8; 4], pos: u64) -> Vec<u8> {
    el(0x4DBB, &cat(&[&el(0x53AB, &id), &el(0x53AC, &pos.to_be_bytes())]))
}

/// NLE6EXPORTMKV (B966): a Matroska file written as it is made, on the same [`Sink`] as [`Mp4Stream`]. [`MkvStream::begin`]
/// writes the EBML header (DocType `matroska`), a Segment of unknown size, a SeekHead (Tracks, Cues), Info (TimestampScale
/// 1 ms, a Duration placeholder) and a Void reserving the Tracks' room; [`MkvStream::push`] writes each sample as a
/// SimpleBlock (no lacing) at the end, opening a Cluster (unknown size, patched when it closes) on a video keyframe, every
/// 5 s, or when the block's relative time would leave 0..32767; [`MkvStream::finish`] writes the Cues (one CuePoint per
/// video keyframe), the Tracks into their room, and patches the Cues' SeekPosition, the Duration and the Segment's size.
/// Block times are the presentation times; Matroska stores no dts (the reader's dts = pts).
pub struct MkvStream<S: Sink> {
    sink: S,
    end: u64,
    seg_body: u64,
    dur_at: u64,
    cues_seek_at: u64,
    cues_pos_at: u64,
    room_at: u64,
    tracks: Vec<(TrackSpec, Vec<u8>)>,
    cluster: Option<(u64, i64)>,
    cluster_blocks: usize,
    cues: Vec<(u64, u32, u64)>,
    end_ns: i64,
    video_bytes: u64,
}

impl<S: Sink> MkvStream<S> {
    /// Start the file at offset 0 of `sink`: header, Segment (unknown size), SeekHead, Info, the Tracks' room.
    pub fn begin(mut sink: S) -> Result<Self, S::Error> {
        const TRACKS_ID: [u8; 4] = [0x16, 0x54, 0xAE, 0x6B];
        const CUES_ID: [u8; 4] = [0x1C, 0x53, 0xBB, 0x6B];
        let mut head = mkv_header(false);
        put_id(&mut head, 0x1853_8067);
        head.extend_from_slice(&MKV_UNKNOWN);
        let seg_body = head.len();
        let seek_len = mkv_seek(CUES_ID, 0).len();
        let sh_len = el(0x114D_9B74, &cat(&[&mkv_seek(TRACKS_ID, 0), &mkv_seek(CUES_ID, 0)])).len();
        let scale = el_uint(0x2A_D7B1, MKV_SCALE);
        let body = cat(&[&scale, &el_f64(0x4489, 0.0), &el(0x4D80, b"UnaOS demux_core"), &el(0x5741, b"UnaOS demux_core")]);
        let info = el(0x1549_A966, &body);
        let room_rel = sh_len + info.len();
        head.extend_from_slice(&el(0x114D_9B74, &cat(&[&mkv_seek(TRACKS_ID, room_rel as u64), &mkv_seek(CUES_ID, 0)])));
        head.extend_from_slice(&info);
        head.extend_from_slice(&mkv_void(MKV_TRACKS_ROOM));
        sink.write_at(0, &head)?;
        let cues_seek_at = (seg_body + sh_len - seek_len) as u64;
        Ok(MkvStream {
            sink,
            end: head.len() as u64,
            seg_body: seg_body as u64,
            // Info's id + size, the TimestampScale, then Duration's 2-byte id and 1-byte size
            dur_at: (seg_body + sh_len + (info.len() - body.len()) + scale.len() + 3) as u64,
            cues_seek_at,
            cues_pos_at: cues_seek_at + seek_len as u64 - 8,
            room_at: (seg_body + room_rel) as u64,
            tracks: Vec::new(),
            cluster: None,
            cluster_blocks: 0,
            cues: Vec::new(),
            end_ns: 0,
            video_bytes: 0,
        })
    }

    /// Add a track (any time before `finish`; the Tracks list them in this order; TrackNumber = `spec.id`); its index for
    /// [`MkvStream::push`]. The CodecID comes from the fourcc: `avc1` -> `V_MPEG4/ISO/AVC` (CodecPrivate = the avcC record),
    /// `sowt` -> `A_PCM/INT/LIT` (BitDepth), `mp4a` -> `A_AAC` (CodecPrivate = the AudioSpecificConfig: `config`, or the
    /// DecoderSpecificInfo of an `esds` config). Any other codec is refused by name, as are Tracks past the reserved room.
    pub fn track(&mut self, spec: TrackSpec) -> Result<usize, alloc::string::String> {
        let entry = self.entry_of(&spec, None)?;
        self.tracks.push((spec, entry));
        Ok(self.tracks.len() - 1)
    }

    /// Restate track `track`'s spec before `finish` (as [`Mp4Stream::respec`]: an `mp4a_spec`'s biggest unit known at the
    /// end); its TrackEntry is rebuilt (the Tracks are written at `finish`), refused as [`MkvStream::track`] refuses.
    pub fn respec(&mut self, track: usize, spec: TrackSpec) -> Result<(), alloc::string::String> {
        let entry = self.entry_of(&spec, Some(track))?;
        self.tracks[track] = (spec, entry);
        Ok(())
    }

    /// `spec`'s TrackEntry (the CodecID from the fourcc), refused by codec name or when the Tracks (with `replacing` left
    /// out) would pass the reserved room.
    fn entry_of(&self, spec: &TrackSpec, replacing: Option<usize>) -> Result<Vec<u8>, alloc::string::String> {
        let (codec, private): (&str, Vec<u8>) = match &spec.fourcc {
            b"avc1" => ("V_MPEG4/ISO/AVC", spec.config.clone()),
            b"sowt" => ("A_PCM/INT/LIT", Vec::new()),
            b"mp4a" if spec.config_box == Some(*b"esds") => {
                ("A_AAC", crate::mp4::parse_esds(&spec.config).map(|(_, asc, _)| asc).map_err(|e| alloc::format!("mp4a: esds: {}", e))?)
            }
            b"mp4a" => ("A_AAC", spec.config.clone()),
            f => {
                return Err(alloc::format!(
                    "{}: the Matroska export writes avc1, sowt and mp4a only (the WebM profile is owed)",
                    alloc::string::String::from_utf8_lossy(f)
                ));
            }
        };
        let entry = mkv_track_entry(spec, codec, &private, &[]);
        let total = self.tracks.iter().enumerate().filter(|(k, _)| Some(*k) != replacing).map(|(_, (_, e))| e.len()).sum::<usize>() + entry.len();
        if 4 + vint_len(total as u64) + total + 9 > MKV_TRACKS_ROOM {
            return Err(alloc::format!("track {}: the Matroska Tracks pass their {} reserved bytes", spec.id, MKV_TRACKS_ROOM));
        }
        Ok(entry)
    }

    /// Close the open Cluster: patch its 8-byte size.
    fn close_cluster(&mut self) -> Result<(), S::Error> {
        if let Some((at, _)) = self.cluster.take() {
            let mut v = Vec::with_capacity(8);
            put_vint(&mut v, self.end - at - 12, 8);
            self.sink.write_at(at + 4, &v)?;
        }
        Ok(())
    }

    /// Write sample `s` of track `track` (an index from [`MkvStream::track`]) as a SimpleBlock at the end of the file.
    pub fn push(&mut self, track: usize, s: SampleSpec) -> Result<(), S::Error> {
        let (id, ts, video) = {
            let t = &self.tracks[track].0;
            (t.id, t.timescale, t.kind == TrackKind::Video)
        };
        let ns = to_ns(s.pts, ts);
        let ticks = (ns / MKV_SCALE as i64).max(0);
        let open = match self.cluster {
            None => true,
            Some((_, c)) => (video && s.keyframe && self.cluster_blocks > 0) || !(0..MKV_CLUSTER_TICKS).contains(&(ticks - c)),
        };
        if open {
            self.close_cluster()?;
            let mut h = Vec::with_capacity(20);
            put_id(&mut h, 0x1F43_B675);
            h.extend_from_slice(&MKV_UNKNOWN);
            h.extend_from_slice(&el_uint(0xE7, ticks as u64));
            self.sink.write_at(self.end, &h)?;
            self.cluster = Some((self.end, ticks));
            self.cluster_blocks = 0;
            self.end += h.len() as u64;
        }
        let (at, c) = self.cluster.unwrap_or((self.end, ticks));
        if video && s.keyframe {
            self.cues.push((ticks as u64, id, at - self.seg_body));
        }
        let idl = vint_len(id as u64);
        let body = (idl + 3 + s.data.len()) as u64;
        let mut h = Vec::with_capacity(16);
        h.push(0xA3);
        put_vint(&mut h, body, vint_len(body));
        put_vint(&mut h, id as u64, idl);
        h.extend_from_slice(&((ticks - c) as i16).to_be_bytes());
        h.push(if s.keyframe { 0x80 } else { 0 });
        self.sink.write_at(self.end, &h)?;
        self.end += h.len() as u64;
        self.sink.write_at(self.end, &s.data)?;
        self.end += s.data.len() as u64;
        if video {
            self.video_bytes += s.data.len() as u64;
        }
        self.cluster_blocks += 1;
        self.end_ns = self.end_ns.max(ns + to_ns(s.duration as i64, ts));
        Ok(())
    }

    /// The bytes written so far.
    pub fn len(&self) -> u64 {
        self.end
    }

    /// The video tracks' sample bytes written so far.
    pub fn video_bytes(&self) -> u64 {
        self.video_bytes
    }

    /// Close the Cluster, write the Cues and the Tracks, patch the Cues' SeekPosition, the Duration and the Segment's
    /// size; the sink and the file's length. With no video keyframe the Cues' Seek becomes a Void.
    pub fn finish(mut self) -> Result<(S, u64), S::Error> {
        self.close_cluster()?;
        if self.cues.is_empty() {
            let n = (self.cues_pos_at + 8 - self.cues_seek_at) as usize;
            self.sink.write_at(self.cues_seek_at, &mkv_void(n))?;
        } else {
            let mut c = Vec::new();
            for &(t, id, pos) in &self.cues {
                let p = cat(&[&el_uint(0xF7, id as u64), &el_uint(0xF1, pos)]);
                c.extend_from_slice(&el(0xBB, &cat(&[&el_uint(0xB3, t), &el(0xB7, &p)])));
            }
            let cues = el(0x1C53_BB6B, &c);
            self.sink.write_at(self.cues_pos_at, &(self.end - self.seg_body).to_be_bytes())?;
            self.sink.write_at(self.end, &cues)?;
            self.end += cues.len() as u64;
        }
        let mut tr = Vec::new();
        for (_, e) in &self.tracks {
            tr.extend_from_slice(e);
        }
        let mut room = el(0x1654_AE6B, &tr);
        let fill = MKV_TRACKS_ROOM - room.len();
        room.extend_from_slice(&mkv_void(fill));
        self.sink.write_at(self.room_at, &room)?;
        self.sink.write_at(self.dur_at, &(self.end_ns as f64 / MKV_SCALE as f64).to_bits().to_be_bytes())?;
        let mut v = Vec::with_capacity(8);
        put_vint(&mut v, self.end - self.seg_body, 8);
        self.sink.write_at(self.seg_body - 8, &v)?;
        Ok((self.sink, self.end))
    }
}

/// NLE6EXPORTMKV (B966): the ONE stream type an exporter holds, the container chosen at `begin` ([`Container::of`]).
pub enum MuxStream<S: Sink> {
    Mp4(Mp4Stream<S>),
    Mkv(MkvStream<S>),
}

impl<S: Sink> MuxStream<S> {
    pub fn begin(c: Container, sink: S) -> Result<Self, S::Error> {
        Ok(match c {
            Container::Mp4 => MuxStream::Mp4(Mp4Stream::begin(sink)?),
            Container::Mkv => MuxStream::Mkv(MkvStream::begin(sink)?),
        })
    }

    /// [`Mp4Stream::track`] (never refused) or [`MkvStream::track`] (refuses a codec it does not write, by name).
    pub fn track(&mut self, spec: TrackSpec) -> Result<usize, alloc::string::String> {
        match self {
            MuxStream::Mp4(m) => Ok(m.track(spec)),
            MuxStream::Mkv(m) => m.track(spec),
        }
    }

    /// [`Mp4Stream::respec`] or [`MkvStream::respec`] (which may refuse the restated codec by name).
    pub fn respec(&mut self, track: usize, spec: TrackSpec) -> Result<(), alloc::string::String> {
        match self {
            MuxStream::Mp4(m) => {
                m.respec(track, spec);
                Ok(())
            }
            MuxStream::Mkv(m) => m.respec(track, spec),
        }
    }

    pub fn push(&mut self, track: usize, s: SampleSpec) -> Result<(), S::Error> {
        match self {
            MuxStream::Mp4(m) => m.push(track, s),
            MuxStream::Mkv(m) => m.push(track, s),
        }
    }

    pub fn len(&self) -> u64 {
        match self {
            MuxStream::Mp4(m) => m.len(),
            MuxStream::Mkv(m) => m.len(),
        }
    }

    pub fn video_bytes(&self) -> u64 {
        match self {
            MuxStream::Mp4(m) => m.video_bytes(),
            MuxStream::Mkv(m) => m.video_bytes(),
        }
    }

    /// [`Mp4Stream::finish`] with `opts` and `x`, or [`MkvStream::finish`] (which takes neither: [`mkv_refuses_extras`]
    /// refuses a non-empty edit list by name — the AAC priming has no Matroska form here — and the other extras are MP4's).
    pub fn finish(self, opts: &Mp4Options, x: &Mp4Extras) -> Result<(S, u64), S::Error>
    where
        S::Error: From<alloc::string::String>,
    {
        match self {
            MuxStream::Mp4(m) => m.finish(opts, x),
            MuxStream::Mkv(m) => {
                mkv_refuses_extras(x)?;
                m.finish()
            }
        }
    }
}

/// A `Vec<u8>` sink's error (none) as the one-shot's refusal type.
fn never(e: core::convert::Infallible) -> alloc::string::String {
    match e {}
}

/// NLE6EXPORTMKV (B966): an [`Mp4Extras`] edit list under Matroska, refused by name (the AAC priming's Matroska form is
/// CodecDelay: NLE6EXPORTMKV-AACDELAY owed). The other extras (sidx, mfra, sdtp, colour) are MP4 boxes and are not read.
fn mkv_refuses_extras(x: &Mp4Extras) -> Result<(), alloc::string::String> {
    match x.edit_lists.iter().find(|(_, l)| !l.is_empty()) {
        Some((id, _)) => Err(alloc::format!("track {}: an edit list (the AAC priming) has no Matroska form here (CodecDelay owed)", id)),
        None => Ok(()),
    }
}

/// NLE6EXPORTMKV (B966): the one-shot file of `tracks` in container `c`: MP4 = [`mp4_with`] with the default options and
/// `x` (the bytes Stria's export wrote before), Matroska = an [`MkvStream`] fed in decode order. Refused: a codec Matroska
/// does not write, or an edit list in `x` under Matroska ([`mkv_refuses_extras`]).
pub fn mux(tracks: &[MediaTrack], c: Container, x: &Mp4Extras) -> Result<Vec<u8>, alloc::string::String> {
    if c == Container::Mp4 {
        return Ok(mp4_with(tracks, &Mp4Options::default(), x));
    }
    mkv_refuses_extras(x)?;
    let mut st = MkvStream::begin(Vec::new()).map_err(never)?; st.chapters(&x.chapters).map_err(never)?; // STRIACHAPTERSMKV (SR9096): the Chapters before the first Cluster (file tail)
    let ids = tracks.iter().map(|t| st.track(t.spec.clone())).collect::<Result<Vec<usize>, _>>()?;
    for (i, k) in decode_order(tracks) {
        st.push(ids[i], tracks[i].samples[k].clone()).map_err(never)?;
    }
    Ok(st.finish().map_err(never)?.0)
}

#[cfg(test)]
mod mkv_stream_kats {
    use super::*;
    use alloc::vec;

    /// {avc1 at 1/25, 30 units in decode order with B pictures (a keyframe every 10), PCM16 48 kHz stereo}.
    fn tracks() -> Vec<MediaTrack> {
        let tb = crate::Timebase { num: 1, den: 25 };
        let units = (0..30i64).map(|i| (i % 10 == 0, vec![(i * 5) as u8; 30 + (i as usize * 11) % 40], i, if i == 0 { 0 } else if i % 2 == 1 { i + 1 } else { i - 1 }));
        let video = coded_video_track(coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 0x42, 0xc0, 0x1e, 0xff, 0xe1], 64, 48, tb), tb, units);
        let pcm: Vec<i16> = (0..48_000 * 2 * 30 / 25).map(|i| (i % 3000) as i16 - 1500).collect();
        vec![video, pcm16_track(2, 48_000, 2, &pcm, 1024)]
    }

    /// Track `i` of `d` as (size, keyframe, pts ns, data), in file order.
    fn rows(d: &crate::Demuxer, i: usize) -> Vec<(u32, bool, i64, Vec<u8>)> {
        let t = &d.tracks()[i];
        d.track_samples(i).map(|s| (s.size, s.keyframe, t.to_ns(s.pts), d.sample_data(s).to_vec())).collect()
    }

    fn same(a: &[(u32, bool, i64, Vec<u8>)], b: &[(u32, bool, i64, Vec<u8>)]) {
        assert_eq!(a.len(), b.len());
        for (k, (x, y)) in a.iter().zip(b.iter()).enumerate() {
            assert_eq!((x.0, x.1, &x.3), (y.0, y.1, &y.3), "sample {}", k);
            assert!((x.2 - y.2).abs() <= MKV_SCALE as i64, "sample {} pts {} vs {}", k, x.2, y.2);
        }
    }

    /// NLE6EXPORTMKV (B966): the Matroska round trip carries the MP4 round trip's samples (size, keyframe, data; pts within
    /// the 1 ms TimestampScale — Matroska stores no dts), its Cues index the three keyframes, the streamed file pushed in
    /// decode order is the one-shot's bytes, and pushed in the kernel's order (the video, then the PCM at finish) it holds
    /// the same samples.
    #[test]
    fn mkv_round_trip() {
        let t = tracks();
        let none = Mp4Extras::default();
        let (m4, mk) = (mux(&t, Container::Mp4, &none).unwrap(), mux(&t, Container::Mkv, &none).unwrap());
        assert_eq!(m4, mp4(&t, &Mp4Options::default()));
        let (da, db) = (crate::Demuxer::open(m4).unwrap(), crate::Demuxer::open(mk.clone()).unwrap());
        assert_eq!(db.format(), crate::Format::Matroska);
        assert_eq!(db.tracks().len(), 2);
        assert_eq!((db.tracks()[0].codec.clone(), db.tracks()[0].width, db.tracks()[0].height), (crate::Codec::Avc, 64, 48));
        assert_eq!(db.tracks()[0].config, t[0].spec.config, "CodecPrivate is the avcC record");
        assert_eq!(db.tracks()[1].codec, crate::Codec::Pcm { bits: 16, float: false, big_endian: false });
        assert_eq!((db.tracks()[1].sample_rate, db.tracks()[1].channels), (48_000, 2));
        for i in 0..2 {
            same(&rows(&da, i), &rows(&db, i));
        }
        let ix = crate::Demuxer::open_indexed(mk.clone()).unwrap();
        assert!(ix.indexed(), "the Cues are found through the SeekHead");
        assert_eq!(ix.index().len(), 3);

        let mut st = MkvStream::begin(Vec::new()).unwrap();
        let ids: Vec<usize> = t.iter().map(|x| st.track(x.spec.clone()).unwrap()).collect();
        for (i, k) in decode_order(&t) {
            st.push(ids[i], t[i].samples[k].clone()).unwrap();
        }
        let (file, n) = st.finish().unwrap();
        assert_eq!(n as usize, file.len());
        assert_eq!(file, mk, "the streamed file is the one-shot's bytes");

        let mut st = MkvStream::begin(Vec::new()).unwrap();
        for x in &t {
            let i = st.track(x.spec.clone()).unwrap();
            for s in &x.samples {
                st.push(i, s.clone()).unwrap();
            }
        }
        let (late, _) = st.finish().unwrap();
        let dc = crate::Demuxer::open(late).unwrap();
        for i in 0..2 {
            same(&rows(&db, i), &rows(&dc, i));
        }
    }

    /// NLE6EXPORTMKV (B966): a codec the Matroska export does not write is refused by name; the rule is the extension.
    #[test]
    fn mkv_refuses_by_name_and_the_rule() {
        let mut st = MkvStream::begin(Vec::new()).unwrap();
        let mut spec = TrackSpec::test_pattern(1, 64, 48, 25);
        spec.fourcc = *b"av01";
        let e = st.track(spec).unwrap_err();
        assert!(e.starts_with("av01:"), "{}", e);
        assert_eq!(Container::of("OUT/NLEFXK.MKV"), Some(Container::Mkv));
        assert_eq!(Container::of("movie.mp4"), Some(Container::Mp4));
        assert_eq!(Container::of("movie.mov"), None);
        assert_eq!(Container::of(".mkv"), None);
    }

    /// NLE6EXPORTMKV (B966): an `mp4a` track ([`mp4a_track`], its config the whole `esds` body) is `A_AAC` with the bare
    /// AudioSpecificConfig as CodecPrivate; its priming edit list is refused under Matroska by name and kept under MP4.
    #[test]
    fn mkv_aac_track_and_its_edit_list() {
        let asc = [0x11u8, 0x90];
        let aac = mp4a_track(2, 48_000, 2, &asc, vec![vec![0x21, 0x10, 0x04]; 4], 128_000);
        let mk = mux(&[aac.clone()], Container::Mkv, &Mp4Extras::default()).unwrap();
        let d = crate::Demuxer::open(mk).unwrap();
        assert_eq!(d.tracks()[0].codec, crate::Codec::Aac);
        assert_eq!(d.tracks()[0].config, asc.to_vec(), "CodecPrivate is the ASC");
        assert_eq!(d.track_samples(0).count(), 4);
        let x = Mp4Extras { edit_lists: vec![mp4a_edit_list(2, 48_000, 1024, 3 * 1024)], ..Mp4Extras::default() };
        let e = mux(&[aac.clone()], Container::Mkv, &x).unwrap_err();
        assert!(e.starts_with("track 2:"), "{}", e);
        assert_eq!(mux(&[aac.clone()], Container::Mp4, &x).unwrap(), mp4_with(&[aac], &Mp4Options::default(), &x));
    }
}

// ---- H264ENCHRDMP4 (LEDGER SR720): the sample entry's btrt (named tail block) ----
/// H264ENCHRDMP4 (SR720): the MPEG4BitRateBox [`Mp4Extras::btrt`] gives track `id` (ISO/IEC 14496-12 §8.5.2.2 / 14496-15: bufferSizeDB,
/// maxBitrate, avgBitrate as u32), written after the colour boxes as ffmpeg's movenc writes it (the last child); empty when none.
fn entry_btrt(x: &Mp4Extras, id: u32) -> Vec<u8> {
    let Some((_, (buffer, max, avg))) = x.btrt.iter().find(|(t, _)| *t == id) else { return Vec::new() };
    let mut b = Vec::new();
    b.u32b(*buffer);
    b.u32b(*max);
    b.u32b(*avg);
    bx(b"btrt", &b)
}

#[cfg(test)]
mod btrt_kats {
    use super::*;
    use alloc::vec;

    fn video() -> MediaTrack {
        let tb = crate::Timebase { num: 1, den: 25 };
        let units = (0..10i64).map(|i| (i == 0, vec![i as u8; 30 + i as usize], i, i));
        coded_video_track(coded_video_spec(1, *b"avc1", Some(*b"avcC"), vec![1, 2, 3], 64, 48, tb), tb, units)
    }

    /// The child boxes of the first sample entry (the avc1's, after its 78-byte VisualSampleEntry body).
    fn entry_kids(file: &[u8]) -> Vec<[u8; 4]> {
        let at = file.windows(4).position(|w| w == b"avc1").expect("an avc1 entry") - 4;
        let end = at + u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]]) as usize;
        let mut o = at + 8 + 78;
        let mut out = Vec::new();
        while o + 8 <= end {
            let n = u32::from_be_bytes([file[o], file[o + 1], file[o + 2], file[o + 3]]) as usize;
            out.push([file[o + 4], file[o + 5], file[o + 6], file[o + 7]]);
            o += n.max(8);
        }
        out
    }

    /// H264ENCHRDMP4 (SR720): no btrt in the extras = the file without one, byte for byte (every pin keeps its bytes) and
    /// `Track::btrt` None; with one, the 20-byte box after avcC, read back exactly.
    #[test]
    fn btrt_is_written_only_when_given_and_reads_back() {
        let plain = mp4_with(&[video()], &Mp4Options::default(), &Mp4Extras::default());
        assert_eq!(plain, mp4(&[video()], &Mp4Options::default()), "default extras write no btrt");
        assert_eq!(entry_kids(&plain), vec![*b"avcC"]);
        assert_eq!(crate::Demuxer::open(plain.clone()).unwrap().tracks()[0].btrt, None);
        let x = Mp4Extras { btrt: vec![(1, (50_000, 400_000, 398_765))], ..Default::default() };
        let with = mp4_with(&[video()], &Mp4Options::default(), &x);
        assert_eq!(with.len(), plain.len() + 20, "one 20-byte box");
        assert_eq!(entry_kids(&with), vec![*b"avcC", *b"btrt"]);
        assert_eq!(crate::Demuxer::open(with).unwrap().tracks()[0].btrt, Some((50_000, 400_000, 398_765)));
    }

    /// H264ENCHRDMP4 (SR720): with a colour the btrt follows `colr` (ffmpeg's order: the last child); the stream writer writes
    /// the same entry, and a btrt for another track id is not this track's.
    #[test]
    fn btrt_is_the_last_child_in_both_writers() {
        let c = crate::colour::Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None };
        let x = Mp4Extras { colour: vec![(1, c)], btrt: vec![(1, (0, 12_345, 12_345)), (7, (1, 2, 3))], ..Default::default() };
        let one = mp4_with(&[video()], &Mp4Options::default(), &x);
        assert_eq!(entry_kids(&one), vec![*b"avcC", *b"colr", *b"btrt"]);
        let mut st = Mp4Stream::begin(Vec::new()).unwrap();
        let t = video();
        let i = st.track(t.spec);
        for s in t.samples {
            st.push(i, s).unwrap();
        }
        let (file, _) = st.finish(&Mp4Options::default(), &x).unwrap();
        assert_eq!(entry_kids(&file), vec![*b"avcC", *b"colr", *b"btrt"]);
        let d = crate::Demuxer::open(file).unwrap();
        assert_eq!(d.tracks()[0].btrt, Some((0, 12_345, 12_345)));
        assert_eq!(d.tracks()[0].colour.as_ref().map(|c| c.primaries), Some(1));
    }
}

// ---- NLE6UTP1SYNTH (LEDGER SR749): the synthetic reel both rings build (named tail block) ----
/// NLE6UTP1SYNTH (SR749): the synthetic reel's audio rate (Stria's `nle::SYNTH_RATE` re-exports it).
pub const SYNTH_RATE: u32 = 48_000;

/// NLE6UTP1SYNTH (SR749): sample `i` of the synthetic reel whose frame ordinals start at `base`:
/// `(base / 1000 mod 3) * 10000 + i mod 10000` (so a sample names its reel and its index).
pub fn synth_sample(base: u32, i: u64) -> i16 {
    ((base / 1000 % 3) as i32 * 10_000 + (i % 10_000) as i32) as i16
}

/// NLE6UTP1SYNTH (SR749): the codec-free synthetic reel (MP4) both rings build — `frames` `utp1` test-pattern frames, 64x48
/// at `fps`, ordinals `base..`, a keyframe every 10 frames (track 1); mono 16-bit PCM at [`SYNTH_RATE`] of [`synth_sample`]s
/// as long as the video (track 2); written with `x` (whole edit lists, colour). Stria's `nle::synth_source_with` calls it.
pub fn synth_reel(base: u32, frames: u32, fps: u32, x: &Mp4Extras) -> Vec<u8> {
    let fps = fps.max(1);
    let mut video = test_pattern_track(1, 64, 48, fps, frames, 10);
    for (i, s) in video.samples.iter_mut().enumerate() {
        s.data = TestPatternPacket { frame: base + i as u32, width: 64, height: 48 }.encode();
    }
    let n = frames as u64 * SYNTH_RATE as u64 / fps as u64;
    let pcm: Vec<i16> = (0..n).map(|i| synth_sample(base, i)).collect();
    let audio = pcm16_track(2, SYNTH_RATE, 1, &pcm, (SYNTH_RATE / fps / 2).max(1) as usize);
    mp4_with(&[video, audio], &Mp4Options::default(), x)
}

#[cfg(test)]
mod synth_reel_kats {
    use super::*;

    /// NLE6UTP1SYNTH (SR749): FNV-1a 64 of `synth_reel(1000, 30, 25)`, read on Stria's pre-move `synth_source` (the host
    /// test `nle6utp1synth_host_reel_is_demux_cores` pins the same u64): the kernel's build is the host's bytes.
    #[test]
    fn synth_reel_pin() {
        let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0000_0100_0000_01b3));
        assert_eq!(fnv(&synth_reel(1000, 30, 25, &Mp4Extras::default())), 0xbabb_167e_432a_5e6b);
    }

    /// NLE6UTP1SYNTH (SR749): the reel reads back — 30 `utp1` packets with ordinals 1000.., a keyframe every 10, and
    /// 30 x 1920 mono 48 kHz samples, each [`synth_sample`]`(1000, i)`.
    #[test]
    fn synth_reel_decodes() {
        let d = crate::Demuxer::open(synth_reel(1000, 30, 25, &Mp4Extras::default())).unwrap();
        assert_eq!(d.tracks().len(), 2);
        assert_eq!((d.tracks()[0].kind, d.tracks()[0].width, d.tracks()[0].height), (TrackKind::Video, 64, 48));
        let vid: Vec<_> = d.track_samples(0).map(|s| (s.keyframe, d.packet_at(s).data)).collect();
        assert_eq!(vid.len(), 30);
        for (i, (key, data)) in vid.into_iter().enumerate() {
            let t = TestPatternPacket::decode(&data).expect("a utp1 packet");
            assert_eq!((t.frame, t.width, t.height, key), (1000 + i as u32, 64, 48, i % 10 == 0), "frame {i}");
        }
        let a = &d.tracks()[1];
        assert_eq!((a.kind, a.sample_rate, a.channels), (TrackKind::Audio, SYNTH_RATE, 1));
        let pcm: Vec<i16> = d.track_samples(1).flat_map(|s| d.packet_at(s).data).collect::<Vec<u8>>().chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(pcm.len(), 30 * 1920);
        for (i, &v) in pcm.iter().enumerate() {
            assert_eq!(v, synth_sample(1000, i as u64), "sample {i}");
        }
    }
}

// ---- STRIACHAPTERSMP4 (LEDGER SR9076): Nero chapters as moov/udta/chpl (named tail block) ----
// The `chpl` ffmpeg's movenc writes and mov_read_chpl reads (VLC and mp4v2 too): a FullBox version 1 flags 0, a u32 0, a
// u8 count, then per chapter a u64 start in 100 ns units, a u8 title length and the title's UTF-8 bytes (cut to 255 bytes
// at a char boundary). At most 255 chapters (the first 255). No chapter: no `udta` at all (every pinned file keeps its bytes).

/// STRIACHAPTERSMP4 (SR9076): `udta` holding one `chpl` of `ch` ((start ns, title)), or nothing when `ch` is empty.
fn udta_chpl(ch: &[(i64, alloc::string::String, Option<i64>)]) -> Vec<u8> {
    if ch.is_empty() {
        return Vec::new();
    }
    let take = &ch[..ch.len().min(255)];
    let mut b = Vec::new();
    b.u32b(0);
    b.push(take.len() as u8);
    for (ns, title, _) in take {
        b.u64b((*ns).max(0) as u64 / 100);
        let mut n = title.len().min(255);
        while !title.is_char_boundary(n) {
            n -= 1;
        }
        b.push(n as u8);
        b.extend_from_slice(&title.as_bytes()[..n]);
    }
    bx(b"udta", &fbx(b"chpl", 1, 0, &b))
}

#[cfg(test)]
mod chpl_kats {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    /// STRIACHAPTERSMP4 M3: default extras = the file without a `udta`, byte for byte; two chapters = the exact `chpl`
    /// inside the `moov` (a 300-byte title cut to 255), and the file still opens with the same samples.
    #[test]
    fn striachaptersmp4_chpl_bytes() {
        let plain = synth_reel(1000, 30, 25, &Mp4Extras::default());
        assert!(!plain.windows(4).any(|w| w == b"udta"));
        let long: String = core::iter::repeat('x').take(300).collect();
        let x = Mp4Extras { chapters: vec![(80_000_000, String::from("Act 1"), None), (400_000_000, long, Some(500_000_000))], ..Default::default() };
        let file = synth_reel(1000, 30, 25, &x);
        let mut want = vec![0u8, 0, 0, 0, 2];
        want.extend_from_slice(&800_000u64.to_be_bytes());
        want.push(5);
        want.extend_from_slice(b"Act 1");
        want.extend_from_slice(&4_000_000u64.to_be_bytes());
        want.push(255);
        want.extend_from_slice(&[b'x'; 255]);
        let chpl = fbx(b"chpl", 1, 0, &want);
        let udta = bx(b"udta", &chpl);
        let at = file.windows(udta.len()).position(|w| w == udta.as_slice()).expect("udta/chpl written");
        let moov = file.windows(4).position(|w| w == b"moov").unwrap() - 4;
        let moov_end = moov + u32::from_be_bytes([file[moov], file[moov + 1], file[moov + 2], file[moov + 3]]) as usize;
        assert!(at > moov && at + udta.len() <= moov_end, "chpl inside the moov");
        assert_eq!(udta_chpl(&[]), Vec::<u8>::new());
        let (a, b) = (crate::Demuxer::open(plain).unwrap(), crate::Demuxer::open(file).unwrap());
        assert_eq!(a.tracks().len(), b.tracks().len());
        for i in 0..a.tracks().len() {
            let rows = |d: &crate::Demuxer| d.track_samples(i).map(|s| d.sample_data(s).to_vec()).collect::<Vec<_>>();
            assert_eq!(rows(&a), rows(&b), "track {i} samples unchanged");
        }
    }
}

// ---- STRIACHAPTERSMKV (LEDGER SR9096): Matroska Chapters from the export's chapter list (named tail block) ----
// The one-shot Matroska ([`mux`]) writes the same list the MP4's `chpl` carries as ONE Chapters (0x1043A770) / EditionEntry
// (0x45B9), after the Tracks' room and before the first Cluster (a reader walking the Segment's head finds it without a
// Seek; the SeekHead keeps its two entries, so every pinned file keeps its bytes). Per chapter a ChapterAtom (0xB6):
// ChapterUID (0x73C4) = its index + 1, ChapterTimeStart (0x91) in ns (unscaled), ChapterTimeEnd (0x92) for a ranged
// marker, ChapterDisplay (0x80) { ChapString (0x85) the whole title, ChapLanguage (0x437C) "eng" }. No chapter: nothing.
// The streamed export ([`MuxStream`], the kernel's) writes none (NLE-CHAPTERS-STREAM owed).

impl<S: Sink> MkvStream<S> {
    /// STRIACHAPTERSMKV (SR9096): write `ch` ((start ns, title, end ns)) as the file's Chapters at the end of what is
    /// written. Call it BEFORE the first [`MkvStream::push`]: with a Cluster open, or no chapter, it writes nothing.
    pub fn chapters(&mut self, ch: &[(i64, alloc::string::String, Option<i64>)]) -> Result<(), S::Error> {
        if ch.is_empty() || self.cluster.is_some() {
            return Ok(());
        }
        let c = mkv_chapters(ch);
        self.sink.write_at(self.end, &c)?;
        self.end += c.len() as u64;
        Ok(())
    }
}

/// STRIACHAPTERSMKV (SR9096): the Chapters element of `ch` (see the block comment).
fn mkv_chapters(ch: &[(i64, alloc::string::String, Option<i64>)]) -> Vec<u8> {
    let mut ed = Vec::new();
    for (i, (ns, title, end)) in ch.iter().enumerate() {
        let mut a = cat(&[&el_uint(0x73C4, i as u64 + 1), &el_uint(0x91, (*ns).max(0) as u64)]);
        if let Some(e) = end {
            a.extend_from_slice(&el_uint(0x92, (*e).max(0) as u64));
        }
        a.extend_from_slice(&el(0x80, &cat(&[&el(0x85, title.as_bytes()), &el(0x437C, b"eng")])));
        ed.extend_from_slice(&el(0xB6, &a));
    }
    el(0x1043_A770, &el(0x45B9, &ed))
}

#[cfg(test)]
mod chapters_mkv_kats {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    fn pcm() -> MediaTrack {
        let pcm: Vec<i16> = (0..48_000 * 2 / 5).map(|i| (i % 3000) as i16 - 1500).collect();
        pcm16_track(1, 48_000, 2, &pcm, 1024)
    }

    /// STRIACHAPTERSMKV M3: two chapters (the second ranged) = the exact Chapters element, after the Tracks and before
    /// the first Cluster; no chapter = the bytes of the default extras; the samples are unchanged; `mkv::chapters` and
    /// `facts::chapters_of` read the starts and titles back.
    #[test]
    fn striachaptersmkv_mkv_chapters_bytes() {
        let t = [pcm()];
        let plain = mux(&t, Container::Mkv, &Mp4Extras::default()).unwrap();
        assert!(!plain.windows(4).any(|w| w == [0x10, 0x43, 0xA7, 0x70]), "no Chapters without chapters");
        let ch = vec![(80_000_000i64, String::from("Act 1"), None), (400_000_000, String::from("End"), Some(800_000_000))];
        let file = mux(&t, Container::Mkv, &Mp4Extras { chapters: ch.clone(), ..Default::default() }).unwrap();
        let atom = |uid: u8, start: &[u8], end: &[u8], title: &[u8]| {
            let mut a = vec![0x73, 0xC4, 0x81, uid, 0x91, 0x80 | start.len() as u8];
            a.extend_from_slice(start);
            a.extend_from_slice(end);
            let disp = [&[0x85, 0x80 | title.len() as u8][..], title, &[0x43, 0x7C, 0x83][..], &b"eng"[..]].concat();
            a.extend_from_slice(&[0x80, 0x80 | disp.len() as u8]);
            a.extend_from_slice(&disp);
            [&[0xB6, 0x80 | a.len() as u8][..], &a[..]].concat()
        };
        let ed = [atom(1, &[0x04, 0xC4, 0xB4, 0x00], &[], b"Act 1"), atom(2, &[0x17, 0xD7, 0x84, 0x00], &[0x92, 0x84, 0x2F, 0xAF, 0x08, 0x00], b"End")].concat();
        let edition = [&[0x45, 0xB9, 0x80 | ed.len() as u8][..], &ed[..]].concat();
        let want = [&[0x10, 0x43, 0xA7, 0x70, 0x80 | edition.len() as u8][..], &edition[..]].concat();
        assert_eq!(mkv_chapters(&ch), want);
        let at = file.windows(want.len()).position(|w| w == want.as_slice()).expect("Chapters written");
        let cluster = file.windows(4).position(|w| w == [0x1F, 0x43, 0xB6, 0x75]).unwrap();
        let tracks = file.windows(4).position(|w| w == [0x16, 0x54, 0xAE, 0x6B]).unwrap();
        assert!(tracks < at && at + want.len() <= cluster, "after the Tracks, before the first Cluster");
        assert_eq!(file.len(), plain.len() + want.len());
        assert_eq!(mux(&t, Container::Mkv, &Mp4Extras { chapters: Vec::new(), ..Default::default() }).unwrap(), plain);
        let (a, b) = (crate::Demuxer::open(plain).unwrap(), crate::Demuxer::open(file.clone()).unwrap());
        let rows = |d: &crate::Demuxer| d.track_samples(0).map(|s| d.sample_data(s).to_vec()).collect::<Vec<_>>();
        assert_eq!(rows(&a), rows(&b), "samples unchanged");
        let back = vec![(80_000_000i64, String::from("Act 1"), None), (400_000_000, String::from("End"), Some(800_000_000i64))]; // STRIACHAPTERSRANGE (SR9121): the ChapterTimeEnd read back
        assert_eq!(crate::mkv::chapters(&file), back);
        assert_eq!(crate::facts::chapters_of(&file), back);
    }

    /// STRIACHAPTERSMKV M3: SR9076's `chpl` reads back (100 ns starts, the 255-byte cut title); a file without one, and
    /// bytes that are no container, give none.
    #[test]
    fn striachaptersmkv_chapters_read_back() {
        let long: String = core::iter::repeat('x').take(300).collect();
        let x = Mp4Extras { chapters: vec![(80_000_050, String::from("Act 1"), None), (400_000_000, long, None)], ..Default::default() };
        let file = synth_reel(1000, 30, 25, &x);
        let cut: String = core::iter::repeat('x').take(255).collect();
        let back = vec![(80_000_000i64, String::from("Act 1"), None::<i64>), (400_000_000, cut, None)]; // STRIACHAPTERSRANGE (SR9121): chpl has no end
        assert_eq!(crate::mp4::chapters(&file), back);
        assert_eq!(crate::facts::chapters_of(&file), back);
        assert!(crate::mp4::chapters(&synth_reel(1000, 30, 25, &Mp4Extras::default())).is_empty());
        assert!(crate::facts::chapters_of(b"not a container at all").is_empty());
        assert!(crate::mkv::chapters(&mux(&[pcm()], Container::Mkv, &Mp4Extras::default()).unwrap()).is_empty());
    }
}

// ---- STRIACHAPTERSRANGE (LEDGER SR9121): a Matroska chapter's end read back (named tail block) ----

#[cfg(test)]
mod striachaptersrange_kats {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    /// STRIACHAPTERSRANGE M3: a ranged chapter's ChapterTimeEnd comes back from the Matroska one-shot (`mkv::chapters`
    /// and `facts::chapters_of`), a point chapter's as None; an MP4's `chpl` gives None for every chapter.
    #[test]
    fn striachaptersrange_mkv_end_read_back() {
        let pcm: Vec<i16> = (0..48_000 * 2 / 5).map(|i| (i % 3000) as i16 - 1500).collect();
        let t = [pcm16_track(1, 48_000, 2, &pcm, 1024)];
        let ch = vec![(80_000_000i64, String::from("Act 1"), None), (400_000_000, String::from("End"), Some(800_000_000i64))];
        let file = mux(&t, Container::Mkv, &Mp4Extras { chapters: ch.clone(), ..Default::default() }).unwrap();
        assert_eq!(crate::mkv::chapters(&file), ch);
        assert_eq!(crate::facts::chapters_of(&file), ch);
        let mp4 = synth_reel(1000, 30, 25, &Mp4Extras { chapters: ch, ..Default::default() });
        assert!(crate::facts::chapters_of(&mp4).iter().all(|c| c.2.is_none()), "chpl carries no end");
        assert_eq!(crate::mp4::chapters(&mp4).len(), 2);
    }
}

// ---- STRIACHAPTERSQTPROBE (LEDGER SR10149): a QuickTime chapter track read back (named tail block) ----

#[cfg(test)]
mod striachaptersqtprobe_kats {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    /// A hand-built movie (no writer in the tree makes a chapter track): ftyp, mdat holding two QuickTime text samples,
    /// moov with trak 1 (soun, no samples, `tref/chap` -> `chap_id`) and trak 2 (text, timescale 1000, durations 3000
    /// and 5000, its one chunk at `chunk` or at the mdat). `udta` is appended to the moov as given.
    fn qt_movie(chap_id: u32, chunk: Option<u32>, udta: &[u8]) -> Vec<u8> {
        let ftyp = bx(b"ftyp", b"isom\0\0\x02\0isom");
        let samples = cat(&[&[0, 5], b"Intro", &[0, 4], b"Main"]);
        let mdat = bx(b"mdat", &samples);
        let off = chunk.unwrap_or((ftyp.len() + 8) as u32);
        let mvhd = fbx(b"mvhd", 0, 0, &cat(&[&[0u8; 8], &1000u32.to_be_bytes(), &8000u32.to_be_bytes(), &[0u8; 80]]));
        let tkhd = |id: u32| fbx(b"tkhd", 0, 0, &cat(&[&[0u8; 8], &id.to_be_bytes(), &[0u8; 72]]));
        let mdhd = fbx(b"mdhd", 0, 0, &cat(&[&[0u8; 8], &1000u32.to_be_bytes(), &8000u32.to_be_bytes(), &[0u8; 4]]));
        let hdlr = |h: &[u8; 4]| fbx(b"hdlr", 0, 0, &cat(&[&[0u8; 4], h, &[0u8; 13]]));
        let empty = bx(b"stbl", &fbx(b"stsz", 0, 0, &[0u8; 8]));
        let stbl = bx(
            b"stbl",
            &cat(&[
                &fbx(b"stts", 0, 0, &cat(&[&2u32.to_be_bytes(), &1u32.to_be_bytes(), &3000u32.to_be_bytes(), &1u32.to_be_bytes(), &5000u32.to_be_bytes()])),
                &fbx(b"stsz", 0, 0, &cat(&[&0u32.to_be_bytes(), &2u32.to_be_bytes(), &7u32.to_be_bytes(), &6u32.to_be_bytes()])),
                &fbx(b"stsc", 0, 0, &cat(&[&1u32.to_be_bytes(), &1u32.to_be_bytes(), &2u32.to_be_bytes(), &1u32.to_be_bytes()])),
                &fbx(b"stco", 0, 0, &cat(&[&1u32.to_be_bytes(), &off.to_be_bytes()])),
            ]),
        );
        let tref = bx(b"tref", &bx(b"chap", &chap_id.to_be_bytes()));
        let trak1 = bx(b"trak", &cat(&[&tkhd(1), &tref, &bx(b"mdia", &cat(&[&mdhd, &hdlr(b"soun"), &bx(b"minf", &empty)]))]));
        let trak2 = bx(b"trak", &cat(&[&tkhd(2), &bx(b"mdia", &cat(&[&mdhd, &hdlr(b"text"), &bx(b"minf", &stbl)]))]));
        let moov = bx(b"moov", &cat(&[&mvhd, &trak1, &trak2, udta]));
        cat(&[&ftyp, &mdat, &moov])
    }

    /// STRIACHAPTERSQTPROBE M3 (hand-worked): sample 1 pts 0 lasting 3000/1000 s, sample 2 pts 3000 lasting 5000:
    /// (0, Intro, 3 s) and (3 s, Main, 8 s), through `mp4::chapters` and `facts::chapters_of` alike.
    #[test]
    fn striachaptersqtprobe_chap_track_read_back() {
        let file = qt_movie(2, None, &[]);
        let want = vec![(0i64, String::from("Intro"), Some(3_000_000_000i64)), (3_000_000_000, String::from("Main"), Some(8_000_000_000))];
        assert_eq!(crate::mp4::chapters(&file), want);
        assert_eq!(crate::facts::chapters_of(&file), want);
    }

    /// STRIACHAPTERSQTPROBE M3: a `chpl` wins over the chapter track (files read before read the same); a tref naming a
    /// track the movie lacks, and a chunk past the file's end, give none.
    #[test]
    fn striachaptersqtprobe_chpl_first_and_misses() {
        let nero = udta_chpl(&[(0, String::from("Nero"), None)]);
        assert_eq!(crate::mp4::chapters(&qt_movie(2, None, &nero)), vec![(0i64, String::from("Nero"), None::<i64>)]);
        assert!(crate::mp4::chapters(&qt_movie(9, None, &[])).is_empty(), "no track 9");
        assert!(crate::mp4::chapters(&qt_movie(2, Some(1_000_000), &[])).is_empty(), "the chunk lies past the file");
    }
}

// ---- STRIACHAPTERSQTMORE (LEDGER SR10184): chapter samples in moof, UTF-16 and encd titles (named tail block) ----

#[cfg(test)]
mod striachaptersqtmore_kats {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    /// A hand-built movie as SR10149's `qt_movie`: trak 1 (soun, no samples, `tref/chap` -> 2) and trak 2 (text, timescale
    /// 1000) whose two samples `s1` / `s2` last 3000 and 5000. Progressive: trak 2's stbl holds them, in the mdat after ftyp.
    /// `frag`: trak 2's stbl is empty and one moof (mfhd; traf: tfhd default-base-is-moof id 2, tfdt 0, trun data offset +
    /// duration + size) carries them, in the mdat after it.
    fn qt_text(s1: &[u8], s2: &[u8], frag: bool) -> Vec<u8> {
        let ftyp = bx(b"ftyp", b"isom\0\0\x02\0isom");
        let samples = cat(&[s1, s2]);
        let mdat = bx(b"mdat", &samples);
        let (n1, n2) = (s1.len() as u32, s2.len() as u32);
        let mvhd = fbx(b"mvhd", 0, 0, &cat(&[&[0u8; 8], &1000u32.to_be_bytes(), &8000u32.to_be_bytes(), &[0u8; 80]]));
        let tkhd = |id: u32| fbx(b"tkhd", 0, 0, &cat(&[&[0u8; 8], &id.to_be_bytes(), &[0u8; 72]]));
        let mdhd = fbx(b"mdhd", 0, 0, &cat(&[&[0u8; 8], &1000u32.to_be_bytes(), &8000u32.to_be_bytes(), &[0u8; 4]]));
        let hdlr = |h: &[u8; 4]| fbx(b"hdlr", 0, 0, &cat(&[&[0u8; 4], h, &[0u8; 13]]));
        let empty = bx(b"stbl", &fbx(b"stsz", 0, 0, &[0u8; 8]));
        let off = (ftyp.len() + 8) as u32;
        let full = bx(
            b"stbl",
            &cat(&[
                &fbx(b"stts", 0, 0, &cat(&[&2u32.to_be_bytes(), &1u32.to_be_bytes(), &3000u32.to_be_bytes(), &1u32.to_be_bytes(), &5000u32.to_be_bytes()])),
                &fbx(b"stsz", 0, 0, &cat(&[&0u32.to_be_bytes(), &2u32.to_be_bytes(), &n1.to_be_bytes(), &n2.to_be_bytes()])),
                &fbx(b"stsc", 0, 0, &cat(&[&1u32.to_be_bytes(), &1u32.to_be_bytes(), &2u32.to_be_bytes(), &1u32.to_be_bytes()])),
                &fbx(b"stco", 0, 0, &cat(&[&1u32.to_be_bytes(), &off.to_be_bytes()])),
            ]),
        );
        let stbl2 = if frag { &empty } else { &full };
        let tref = bx(b"tref", &bx(b"chap", &2u32.to_be_bytes()));
        let trak1 = bx(b"trak", &cat(&[&tkhd(1), &tref, &bx(b"mdia", &cat(&[&mdhd, &hdlr(b"soun"), &bx(b"minf", &empty)]))]));
        let trak2 = bx(b"trak", &cat(&[&tkhd(2), &bx(b"mdia", &cat(&[&mdhd, &hdlr(b"text"), &bx(b"minf", stbl2)]))]));
        let moov = bx(b"moov", &cat(&[&mvhd, &trak1, &trak2]));
        if !frag {
            return cat(&[&ftyp, &mdat, &moov]);
        }
        // Hand-worked: mfhd 16, tfhd 16, tfdt 16, trun 8 + 4 + 4 + 4 + 2 x 8 = 36, traf 8 + 68 = 76, moof 8 + 16 + 76 = 100;
        // the samples begin 100 + 8 bytes past the moof's start.
        let mfhd = fbx(b"mfhd", 0, 0, &1u32.to_be_bytes());
        let tfhd = fbx(b"tfhd", 0, 0x02_0000, &2u32.to_be_bytes());
        let tfdt = fbx(b"tfdt", 0, 0, &0u32.to_be_bytes());
        let trun = fbx(b"trun", 0, 0x301, &cat(&[&2u32.to_be_bytes(), &108u32.to_be_bytes(), &3000u32.to_be_bytes(), &n1.to_be_bytes(), &5000u32.to_be_bytes(), &n2.to_be_bytes()]));
        let moof = bx(b"moof", &cat(&[&mfhd, &bx(b"traf", &cat(&[&tfhd, &tfdt, &trun]))]));
        assert_eq!(moof.len(), 100, "hand-worked moof length");
        cat(&[&ftyp, &moov, &moof, &mdat])
    }

    /// (0, a, 3 s) and (3 s, b, 8 s): the two samples' starts and ends at timescale 1000 (hand-worked).
    fn two(a: &str, b: &str) -> Vec<(i64, String, Option<i64>)> {
        vec![(0i64, String::from(a), Some(3_000_000_000i64)), (3_000_000_000, String::from(b), Some(8_000_000_000))]
    }

    /// STRIACHAPTERSQTMORE (written, not run): a big-endian BOM title and a little-endian BOM title read as UTF-16
    /// (they read as replacement marks and NULs before).
    #[test]
    fn striachaptersqtmore_utf16_bom_titles() {
        let intro = [0, 12, 0xFE, 0xFF, 0, b'I', 0, b'n', 0, b't', 0, b'r', 0, b'o'];
        let main = [0, 10, 0xFF, 0xFE, b'M', 0, b'a', 0, b'i', 0, b'n', 0];
        let file = qt_text(&intro, &main, false);
        assert_eq!(crate::mp4::chapters(&file), two("Intro", "Main"));
        assert_eq!(crate::facts::chapters_of(&file), two("Intro", "Main"));
    }

    /// STRIACHAPTERSQTMORE (written, not run): an `encd` naming CFString UTF-16BE (0x10000100) reads a BOM-less title as
    /// UTF-16; ffmpeg's `encd` 0x100 keeps the UTF-8 reading; a BOM with an odd byte after it reads U+FFFD.
    #[test]
    fn striachaptersqtmore_encd_titles() {
        let ete = cat(&[&[0, 6, 0, 0xC9, 0, b't', 0, 0xE9], &bx(b"encd", &0x1000_0100u32.to_be_bytes())]);
        let main = cat(&[&[0, 4], b"Main", &bx(b"encd", &0x0000_0100u32.to_be_bytes())]);
        assert_eq!(crate::mp4::chapters(&qt_text(&ete, &main, false)), two("\u{C9}t\u{E9}", "Main"));
        let odd = [0, 3, 0xFE, 0xFF, 0x41];
        assert_eq!(crate::mp4::chapters(&qt_text(&odd, &main, false)), two("\u{FFFD}", "Main"));
    }

    /// STRIACHAPTERSQTMORE (written, not run): the chapter samples a moof carries are read through `parse_moof` (none
    /// before: the moov's table is empty).
    #[test]
    fn striachaptersqtmore_moof_samples() {
        let intro = cat(&[&[0, 5], b"Intro"]);
        let main = cat(&[&[0, 4], b"Main"]);
        assert_eq!(crate::mp4::chapters(&qt_text(&intro, &main, true)), two("Intro", "Main"));
    }
}
