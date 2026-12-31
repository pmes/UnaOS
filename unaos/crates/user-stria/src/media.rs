// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIAMETAL (SR139): the pictures and the sound — the shared cores behind two small adapters, gneiss_pal's
// dsp/video.rs `decoder_for` (the host Stria's registry: VP8, VP9, H.264, AV1) in one enum, and audio_core's `Decoder` behind the PCM shaping hda_play.rs `dec_task` does (downmix to <= 2
// channels with Q15 weights, integer decimation to <= 48 kHz, 16-bit).
//
// PICTURES. Every packet of the video track is decoded, in decode order (all four codecs keep references, so none is
// skipped); a shown picture is CONVERTED only when the caller wants it (`want(pts_ms)` — a frame already superseded
// by the clock is decoded and dropped unconverted), straight from the decoder's planes into the window's video rect:
// letterboxed, sampled, never a full-size RGBA copy. H.264 reorders: its pictures carry their own presentation time
// (`set_tag`). The converter is yuv_core's, by `yuv_core::pick` of the track's colour (`open_colour`: the container's
// statement, else the bitstream's, else the size default). STRIACUT (SR10301): the scaler and its one conversion pass
// (`sampled`), AV1's bilinear chroma, its mid-stream colour switch and the stand-in for a picture no decoder here can
// decode came from the kernel Player (video/vplay.rs, deleted).

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use audio_core::AudioDecoder;
use budget_core::{Allowance, Budget, Refused as Limit};
use demux_core::{colour::Colour, Codec, Track};

/// The container's codec token (vplay.rs `tok`, the kernel Player's words).
pub fn tok(c: &Codec) -> &'static str {
    match c {
        Codec::Vp8 => "vp8",
        Codec::Av1 => "av1",
        Codec::Vp9 => "vp9",
        Codec::Avc => "avc",
        Codec::Hevc => "hevc",
        Codec::Vorbis => "vorbis",
        Codec::Opus => "opus",
        Codec::Aac => "aac",
        Codec::Mp3 => "mp3",
        Codec::Flac => "flac",
        Codec::Pcm { .. } => "pcm",
        Codec::TestPattern => "utp1",
        Codec::Other(_) => "other",
    }
}

/// Bytes of decoder state per picture pixel (the heap budget, design §4): VP8 four I420 references, VP9 nine 16-bit
/// frames and their motion records (an estimate; a film uses [`state`]), AV1 nine 16-bit frames, H.264 a 16-frame DPB plus the current one.
pub fn bytes_per_px(c: &Codec) -> usize {
    match c {
        Codec::Vp8 => 6,
        Codec::Vp9 => 30,
        Codec::Av1 => 28,
        Codec::Avc => 26,
        _ => 8,
    }
}

/// What a film's decoder may hold, for the film's admission. VP9's is counted as its core makes it: eight references and the
/// picture being decoded, each three 16-bit planes in whole 64-pixel blocks and one motion record a block of 8, each
/// allocation its heap class. At 1920x1080 that is 58.5 MiB; the flat 30 bytes a pixel said 59.3 and refused by 570 KiB. (A
/// stream whose last picture is none of its eight references holds a tenth: not counted; without the room it is refused.)
pub fn state(c: &Codec, w: u32, h: u32) -> Option<usize> {
    use crate::budget::{add, class_checked, mul};
    if *c != Codec::Vp9 {
        return mul(mul(w as usize, h as usize)?, bytes_per_px(c));
    }
    let (aw, ah) = (w.checked_next_multiple_of(64)? as usize, h.checked_next_multiple_of(64)? as usize);
    let luma = class_checked(mul(mul(aw, ah)?, 2)?)?;
    let chroma = class_checked(mul(aw / 2, ah)?)?; // (aw / 2) x (ah / 2) samples of two bytes
    let moves = class_checked(mul(w.div_ceil(8) as usize * h.div_ceil(8) as usize, core::mem::size_of::<vp9_core::frame::MvRef>())?)?;
    mul(add(add(luma, mul(chroma, 2)?)?, moves)?, 9)
}

/// One picture's planes as yuv_core's `Picture` — THE literal of VP8, VP9 and H.264 (AV1's is av1_core's own
/// `image::picture`). `full` is the pick's, set per conversion in [`scale_then_convert`].
#[allow(clippy::too_many_arguments)]
fn planes<'a, T>(y: &'a [T], u: &'a [T], v: &'a [T], y_stride: usize, uv_stride: usize, w: usize, h: usize, ss: (u32, u32), mono: bool, bit_depth: u32) -> yuv_core::Picture<'a, T> {
    yuv_core::Picture { w, h, y, u, v, y_stride, uv_stride, ss, mono, bit_depth, full: false }
}

use crate::ui::OPAQUE;

/// STRIACUT (SR10301): where a picture is drawn: `w x h` pixels at the top left of the window's surface, rows of `stride`.
pub struct Dst<'a> {
    pub px: &'a mut [u32],
    pub stride: usize,
    pub w: usize,
    pub h: usize,
}

impl Dst<'_> {
    /// The labelled stand-in: colour bars over the upper two thirds, the frame's number `n` under them. Drawn in place, so it
    /// stands where there is no memory at all.
    fn bars(&mut self, n: u32) {
        const BARS: [u32; 7] = [0xBFBFBF, 0xBFBF00, 0x00BFBF, 0x00BF00, 0xBF00BF, 0xBF0000, 0x0000BF];
        for y in 0..self.h {
            let Some(row) = self.px.get_mut(y * self.stride..y * self.stride + self.w) else { return };
            row.fill(OPAQUE);
            if y < self.h * 2 / 3 {
                for (i, c) in BARS.iter().enumerate() {
                    row[i * self.w / 7..(i + 1) * self.w / 7].fill(OPAQUE | c);
                }
            }
        }
        let digits: [u8; 6] = core::array::from_fn(|i| b'0' + (n / 10u32.pow(5 - i as u32) % 10) as u8);
        let k = (self.h / 6 / 8).min(self.w / 48).max(1) as i32;
        let mut fb = crate::ui::Surf { px: &mut *self.px, stride: self.stride, w: self.w as i32, h: self.h as i32, s100: k * 100 };
        let (x, y) = ((self.w as i32 - 48 * k) / 2, self.h as i32 * 5 / 6 - 4 * k);
        crate::ui::text(&mut fb, x, y, core::str::from_utf8(&digits).unwrap_or(""), 0xFF_FFFF);
    }

    /// The letterbox of a `w x h` picture, its bars painted black: the picture's own rect is left to the picture, so a
    /// composite in between never shows it black. `None`: nothing to draw.
    fn boxed(&mut self, w: usize, h: usize) -> Option<yuv_core::scale::Rect> {
        if w == 0 || h == 0 || self.w == 0 || self.h == 0 || self.px.len() < (self.h - 1) * self.stride + self.w {
            return None;
        }
        let fr = yuv_core::scale::fit(w, h, self.w, self.h);
        for y in 0..self.h {
            let row = &mut self.px[y * self.stride..y * self.stride + self.w];
            if y < fr.y || y >= fr.y + fr.h {
                row.fill(OPAQUE);
            } else {
                row[..fr.x].fill(OPAQUE);
                row[fr.x + fr.w..].fill(OPAQUE);
            }
        }
        Some(fr)
    }

    /// Straight RGBA (`w x h`) at its own size, centred over black, a side larger than the rect cropped centred (moved from the
    /// kernel's vplay.rs `adopt_rows`). What was drawn of it; `None`: nothing to draw.
    pub fn adopt_rgba(&mut self, rgba: &[u8], w: usize, h: usize) -> Option<(usize, usize)> {
        let px = rgba.as_chunks::<4>().0;
        if w == 0 || h == 0 || self.w == 0 || self.h == 0 || px.len() != w * h || self.px.len() < (self.h - 1) * self.stride + self.w {
            return None;
        }
        let (dw, dh) = (w.min(self.w), h.min(self.h));
        let (ox, oy, sx, sy) = ((self.w - dw) / 2, (self.h - dh) / 2, (w - dw) / 2, (h - dh) / 2);
        for y in 0..self.h {
            let row = &mut self.px[y * self.stride..y * self.stride + self.w];
            if y < oy || y >= oy + dh {
                row.fill(OPAQUE);
                continue;
            }
            row[..ox].fill(OPAQUE);
            row[ox + dw..].fill(OPAQUE);
            let from = (sy + y - oy) * w + sx;
            for (d, c) in row[ox..ox + dw].iter_mut().zip(&px[from..from + dw]) {
                *d = OPAQUE | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
            }
        }
        Some((dw, dh))
    }

    /// Straight RGBA (`w x h`) letterboxed in, nearest-sampled by the ONE scaler.
    pub fn place_rgba(&mut self, rgba: &[u8], w: usize, h: usize) {
        let src = rgba.as_chunks::<4>().0;
        let p = mono(w, h, src);
        let Some(fr) = self.boxed(w, h).filter(|_| yuv_core::scale::fits(&p)) else { return };
        let mut ry = alloc::vec![[0u8; 4]; fr.w];
        yuv_core::scale::nearest_rows(&p, fr.w, fr.h, &mut ry, &mut [], &mut [], |r, s| {
            let o = (fr.y + r) * self.stride + fr.x;
            for (d, c) in self.px[o..o + fr.w].iter_mut().zip(s.y) {
                *d = OPAQUE | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
            }
        });
    }
}

/// `px` as a one-plane picture: the scaler run over an index row, or over whole pixels.
fn mono<T>(w: usize, h: usize, px: &[T]) -> yuv_core::Picture<'_, T> {
    yuv_core::Picture { w, h, y: px, u: &[], v: &[], y_stride: w, uv_stride: 0, ss: (0, 0), mono: true, bit_depth: 8, full: true }
}

/// The scaler's column map `sxs` (monotone) as its distinct source columns, ascending, and each output column's index into
/// them (moved from the kernel's vplay.rs, KERNELSCALECOLS B978).
fn distinct(sxs: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let (mut cols, mut at): (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::with_capacity(sxs.len()));
    for &x in sxs {
        if cols.last() != Some(&x) {
            cols.push(x);
        }
        at.push(cols.len() as u32 - 1);
    }
    (cols, at)
}

fn pack(rgba: &[u8]) -> Vec<u32> {
    rgba.chunks_exact(4).map(|p| OPAQUE | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32).collect()
}

/// A picture's planes sampled to `dw x dh` with `up` chroma, each output row handed to `row(r, pixels)` (moved from the
/// kernel's vplay.rs `sampled`, KERNELSCALEONEARM B980): the area filter on a downscale of 2x or more (there a debugging
/// verb, `vid filter area`; here the rule), else the scaler's own index, one `yuv_core::to_rgba_cols` per distinct sampled
/// source row over the distinct sampled columns, the output gathered.
fn sampled<T: Copy + Into<i32> + Into<u64> + TryFrom<u64>>(p: &yuv_core::Picture<'_, T>, m: yuv_core::Matrix, up: yuv_core::Chroma, dw: usize, dh: usize, row: &mut impl FnMut(usize, &[u32])) {
    if p.w >= 2 * dw || p.h >= 2 * dh {
        let s0 = p.y[0];
        let (mut ry, mut ru, mut rv, mut rgba) = (alloc::vec![s0; dw], alloc::vec![s0; dw], alloc::vec![s0; dw], alloc::vec![0u8; dw * 4]);
        yuv_core::scale::area_rows(p, dw, dh, &mut ry, &mut ru, &mut rv, |r, s| {
            yuv_core::to_rgba(s, m, up, false, &mut rgba);
            row(r, &pack(&rgba));
        });
        return;
    }
    let idx: Vec<u32> = (0..p.h.max(p.w) as u32).collect(); // the source row / column each output row / column samples
    let mut sxs = alloc::vec![0u32; dw];
    yuv_core::scale::nearest_rows(&mono(p.w, 1, &idx), dw, 1, &mut sxs, &mut [], &mut [], |_, _| {});
    let (cols, at) = distinct(&sxs);
    let (mut one, mut rgba, mut out) = ([0u32; 1], alloc::vec![0u8; cols.len() * 4], alloc::vec![0u32; dw]);
    let mut line: (usize, Vec<u32>) = (usize::MAX, Vec::new());
    yuv_core::scale::nearest_rows(&mono(1, p.h, &idx), 1, dh, &mut one, &mut [], &mut [], |r, s| {
        let sy = s.y[0] as usize;
        if line.0 != sy {
            yuv_core::to_rgba_cols(p, sy, sy + 1, cols.iter().map(|&x| x as usize), m, up, false, &mut rgba);
            line = (sy, pack(&rgba));
        }
        out.iter_mut().zip(&at).for_each(|(o, &i)| *o = line.1[i as usize]);
        row(r, &out);
    });
}

/// `p` letterboxed into `out`: scaled and converted in one pass ([`sampled`]) with the pick of `colour` at the picture's
/// size (the kernel Player's pick), straight into the window's surface.
fn scale_then_convert<T: Copy + Into<i32> + Into<u64> + TryFrom<u64>>(p: &yuv_core::Picture<'_, T>, colour: Option<Colour>, up: yuv_core::Chroma, out: &mut Dst) {
    let Some(fr) = out.boxed(p.w, p.h).filter(|_| yuv_core::scale::fits(p)) else { return };
    let (m, full) = yuv_core::pick(colour.map(|c| c.matrix), colour.and_then(|c| c.full_range), p.w as u32, p.h as u32);
    sampled(&yuv_core::Picture { full, ..*p }, m, up, fr.w, fr.h, &mut |r, line| {
        let o = (fr.y + r) * out.stride + fr.x;
        out.px[o..o + fr.w].copy_from_slice(line);
    });
}

/// STRIAHOME C2: a decoded picture borrowed from its decoder: 8-bit planes (VP8, 8-bit H.264) or 16-bit (VP9, AV1,
/// high-bit-depth H.264). [`VDec::each`] hands it to the scaled caller ([`VDec::decode`]) and the owned one
/// ([`VDec::decode_pic`]).
enum PicRef<'a> {
    U8(yuv_core::Picture<'a, u8>),
    U16(yuv_core::Picture<'a, u16>),
}

/// STRIAHOME C2: owned plane samples, copied TIGHT (each row `w` samples, chroma rows `cw`; DESIGN-CUT0-CUT1.md R3.4).
enum PlaneData {
    U8([Vec<u8>; 3]),
    U16([Vec<u16>; 3]),
}

/// STRIAHOME C2: one decoded picture the EDL source holds (`edl::source::Pic = Arc<Planes>`, the render core's
/// `Picture`): its planes at its own size, its presentation time and the track's colour it converts by.
pub struct Planes {
    pub pts_ns: i64,
    pub w: u32,
    pub h: u32,
    cw: usize,
    ss: (u32, u32),
    mono: bool,
    bit_depth: u32,
    colour: Option<Colour>,
    up: yuv_core::Chroma,
    data: PlaneData,
    /// Its samples on the program's account: the picture is the stream's size, which no admission saw.
    _held: Option<Held>,
}

// STRIAHOME review condition 6(c): the heap's class rounding is budget.rs's ONE `class` (this file kept a copy).
use crate::budget::{class, filled, held, words};
use budget_core::Held;

/// `p`'s visible samples, `w x h` (luma) and `cw x ch` (chroma), copied tight.
/// `None` when the heap has not the room.
fn tight<T: Copy>(p: &yuv_core::Picture<'_, T>, cw: usize, ch: usize) -> Option<[Vec<T>; 3]> {
    let rows = |src: &[T], stride: usize, w: usize, h: usize| -> Option<Vec<T>> {
        let mut v = Vec::new();
        v.try_reserve_exact(w * h).ok()?;
        for r in 0..h {
            match src.get(r * stride..r * stride + w) {
                Some(row) => v.extend_from_slice(row),
                None => break,
            }
        }
        Some(v)
    };
    let y = rows(p.y, p.y_stride, p.w, p.h)?;
    Some(if p.mono { [y, Vec::new(), Vec::new()] } else { [y, rows(p.u, p.uv_stride, cw, ch)?, rows(p.v, p.uv_stride, cw, ch)?] })
}

/// STRIAHOME: what one held picture of a `w x h` track of `codec` costs in this heap (the render core's
/// `VideoFacts::pic_bytes`, DESIGN R2.2): its three plane classes plus the `Arc` box — `u8` planes for VP8 and 8-bit
/// H.264, `u16` for VP9, AV1 and H.264 whose avcC `profile_idc >= 110`. A 4:4:4 stream is learnt only at its first
/// picture; `Planes::bytes` then reports the real cost.
pub fn pic_cost(codec: &Codec, config: &[u8], w: u32, h: u32) -> usize {
    let wide = match codec {
        Codec::Vp9 | Codec::Av1 => true,
        Codec::Avc => config.get(1).is_some_and(|&p| p >= 110),
        _ => false,
    };
    // STRIAHOME review B1: checked throughout; an overflow is `usize::MAX`, which no admission sum admits
    let (w, h) = (w as usize, h as usize);
    let (cw, ch) = ((w + 1) >> 1, (h + 1) >> 1);
    let sz = if wide { 2 } else { 1 };
    let luma = w.checked_mul(h).and_then(|n| n.checked_mul(sz)).and_then(crate::budget::class_checked);
    let chroma = cw.checked_mul(ch).and_then(|n| n.checked_mul(sz)).and_then(crate::budget::class_checked).and_then(|c| c.checked_mul(2));
    luma.zip(chroma)
        .and_then(|(l, c)| l.checked_add(c))
        .and_then(|n| n.checked_add(class(core::mem::size_of::<Planes>() + 2 * core::mem::size_of::<usize>())))
        .unwrap_or(usize::MAX)
}

impl Planes {
    /// STRIAHOME: the stand-in picture (a decoder refusal): flat mid-grey 8-bit at the track's size, or where there is no
    /// room for that at a fraction of it, down to one sample; the renderer fits it as it does any picture.
    pub fn grey(w: u32, h: u32, pts_ns: i64) -> Planes {
        let made = |s: u32| {
            let (w, h) = ((w >> s).max(1), (h >> s).max(1));
            let n = (w as usize).checked_mul(h as usize)?;
            Some((w, h, held(n)?, filled(n, 128u8)?))
        };
        let (w, h, held, y) = (0..32).find_map(made).map_or((1, 1, None, alloc::vec![128]), |(w, h, held, y)| (w, h, Some(held), y));
        Planes { pts_ns, w, h, cw: 0, ss: (0, 0), mono: true, bit_depth: 8, colour: None, up: yuv_core::Chroma::Nearest, data: PlaneData::U8([y, Vec::new(), Vec::new()]), _held: held }
    }

    fn from_ref(p: &PicRef<'_>, pts_ns: i64, how: How) -> Option<Planes> {
        let (w, h, ss, mono, bit_depth) = match p {
            PicRef::U8(q) => (q.w, q.h, q.ss, q.mono, q.bit_depth),
            PicRef::U16(q) => (q.w, q.h, q.ss, q.mono, q.bit_depth),
        };
        let (cw, ch) = ((w + ss.0 as usize) >> ss.0, (h + ss.1 as usize) >> ss.1);
        let samples = w * h + if mono { 0 } else { 2 * cw * ch };
        let held = held(samples * if matches!(p, PicRef::U8(_)) { 1 } else { 2 })?;
        let data = match p {
            PicRef::U8(q) => PlaneData::U8(tight(q, cw, ch)?),
            PicRef::U16(q) => PlaneData::U16(tight(q, cw, ch)?),
        };
        Some(Planes { pts_ns, w: w as u32, h: h as u32, cw, ss, mono, bit_depth, colour: how.0, up: how.1, data, _held: Some(held) })
    }

    /// What holding it costs in this heap: the class of each plane allocation plus the `Arc` box (DESIGN R2.2).
    pub fn bytes(&self) -> usize {
        let planes = match &self.data {
            PlaneData::U8(d) => d.iter().map(|v| if v.is_empty() { 0 } else { class(v.len()) }).sum::<usize>(),
            PlaneData::U16(d) => d.iter().map(|v| if v.is_empty() { 0 } else { class(v.len() * 2) }).sum::<usize>(),
        };
        planes + class(core::mem::size_of::<Planes>() + 2 * core::mem::size_of::<usize>())
    }

    /// Straight RGBA at its own size into `out` (`w * h * 4`): yuv_core's ONE converter with the `pick` of the picture's
    /// colour at its size and its codec's chroma.
    pub fn rgba_into(&self, out: &mut [u8]) {
        let (m, full) = yuv_core::pick(self.colour.map(|c| c.matrix), self.colour.and_then(|c| c.full_range), self.w, self.h);
        let (w, h) = (self.w as usize, self.h as usize);
        let n = (w * h * 4).min(out.len());
        match &self.data {
            PlaneData::U8([y, u, v]) => {
                let p = planes(&y[..], &u[..], &v[..], w, self.cw, w, h, self.ss, self.mono, self.bit_depth);
                yuv_core::to_rgba(&yuv_core::Picture { full, ..p }, m, self.up, false, &mut out[..n]);
            }
            PlaneData::U16([y, u, v]) => {
                let p = planes(&y[..], &u[..], &v[..], w, self.cw, w, h, self.ss, self.mono, self.bit_depth);
                yuv_core::to_rgba(&yuv_core::Picture { full, ..p }, m, self.up, false, &mut out[..n]);
            }
        }
    }
}

/// STRIAHOME C2: THE Q8 gain stage (`x * gain >> 8`, clamped to PCM16): `Sound::block` and the EDL's `AudioOut` both
/// call it, so a volume step sounds the same on a film and on an edit.
pub fn gained(x: i64, gain: i32) -> i16 {
    ((x * gain as i64) >> 8).clamp(-32_768, 32_767) as i16
}

/// The picture decoders (the shared cores, one enum — vplay.rs `Pic` with the host registry's VP9 and H.264).
enum Pic {
    Vp8(Box<vp8_core::Decoder>),
    Vp9(Box<vp9_core::Decoder>),
    #[cfg(feature = "av1")]
    Av1(Box<av1_core::image::StreamDecoder>),
    #[cfg(feature = "h264")]
    Avc(crate::avc::Avc),
    /// No decoder here fits the track: the labelled stand-in draws every picture ([`VDec::open`]).
    None,
}

/// How a picture converts: its colour and its codec's chroma upsampling (AV1 bilinear, the others nearest).
type How = (Option<Colour>, yuv_core::Chroma);

/// An open's colour: the bitstream's fills what the container did not say, and one line says what a picture converts by:
/// `[stria] colour matrix=<n> range=<limited|full> src=<container|bitstream|default>` (`<n>` the track's stated code, 2 when
/// none: then the size default converts). Moved from the kernel's vplay.rs `open_colour` (KERNELCOLOUR B952).
pub fn open_colour(d: &mut demux_core::Demuxer) -> Result<(), demux_core::Error> {
    let said = d.video_track().and_then(|t| t.colour).is_some_and(|c| c.matrix != 2);
    // SR1583: this closure (the kernel's `bitstream_colour`) is swapped for the one core fn `colour_of(&Track, first)` when
    // the cloud's tree brings it.
    d.try_fill_colour(|t: &Track, first: &[u8]| match t.codec {
        #[cfg(feature = "av1")]
        Codec::Av1 => av1_core::image::stream_codes(&t.config, first).map(|(c, l, m)| Colour::from_av1(c, l, m)),
        _ => {
            let _ = first;
            None
        }
    })?;
    let Some(t) = d.video_track() else { return Ok(()) };
    let stated = t.colour.map(|c| c.matrix).filter(|m| *m != 2);
    let (_, full) = yuv_core::pick(stated, t.colour.and_then(|c| c.full_range), t.width, t.height);
    let src = if said { "container" } else if stated.is_some() { "bitstream" } else { "default" };
    crate::sys::write(format!("[stria] colour matrix={} range={} src={}\n", stated.unwrap_or(2), if full { "full" } else { "limited" }, src).as_bytes());
    Ok(())
}

/// AV1INBANDSWITCH (SR373; moved from the kernel's vplay.rs): the colour an AV1 picture converts by, `c` the open's, after
/// a sequence header mid-stream that states another; the switch is said once per change.
#[cfg(feature = "av1")]
fn inband_colour(d: &mut av1_core::image::StreamDecoder, c: Option<Colour>, pts_ns: i64) -> Option<Colour> {
    let (now, changed) = d.switch(c.map(|c| (c.primaries, c.transfer, c.matrix, c.full_range)));
    let full = now.map_or(c.and_then(|c| c.full_range), |n| n.3);
    if let Some((a, b)) = changed {
        crate::sys::write(format!("[stria] colour switch at {} matrix={}->{} range={}\n", pts_ns, a, b, if full == Some(true) { "full" } else { "limited" }).as_bytes());
    }
    match now {
        Some((primaries, transfer, matrix, full_range)) => Some(Colour { primaries, transfer, matrix, full_range, mastering: c.and_then(|c| c.mastering), light: c.and_then(|c| c.light) }),
        None => c,
    }
}

/// A video track's decoder and the track's colour (`Track::colour`), which every shown picture converts by.
pub struct VDec {
    pic: Pic,
    colour: Option<Colour>,
    /// SWAPBACKVPLAY (B956; moved from the kernel's vplay.rs `StandIn`): the core said `Unsupported` mid-stream. The
    /// decoder is parked, reset; colour bars stand in its place; each later keyframe is offered to the
    /// decoder once, and a decode brings it back. The film road's only ([`VDec::decode`]).
    stand_in: bool,
    frame_ns: i64,
    size: (usize, usize),
    /// Wall ms spent scaling and converting pictures (of what [`VDec::decode`] took).
    pub draw_ms: u64,
    /// SR10636: its room, the work left to it by the film time gone by, and one picture's work.
    room: Budget,
    allow: Allowance,
    picture: u64,
    /// What a person is to be told of it as it stands (budget.rs `words`); gone when the film is whole again.
    pub say: Option<&'static str>,
}

/// Where a picture is shown: called with its time and what draws it; `false`: nobody took it.
pub type Show<'a> = dyn FnMut(u64, &mut dyn FnMut(&mut Dst)) -> bool + 'a;

/// What one packet gave: nothing shown, a picture shown at `pts_ms` and converted, or shown and passed over.
pub enum Out {
    None,
    Shown(u64),
    Dropped(u64),
}

/// Why a packet did not decode, for whoever tells a person. `large`: the core refused it for what it would take (its pixels,
/// its work, or no room left), and the stream may well be good. `unsupported`: the core cannot decode it, for that or because
/// it has no such decoder (the stand-in's trigger).
pub struct Refused {
    pub unsupported: bool,
    pub large: bool,
    /// Nobody waited for it any more: a stop, no fault of the stream's.
    pub stopped: bool,
    /// The limit it met.
    limit: Option<Limit>,
    pub why: String,
}

fn no_room() -> Refused {
    Refused { unsupported: false, large: true, stopped: false, limit: Some(Limit::Memory), why: String::from("out of memory for the picture") }
}

/// What [`VDec::waiting`] has: a picture, or the time of a lost one, where the last is shown again.
pub enum Waiting {
    Picture(Planes),
    Held(i64),
}

#[cfg(feature = "h264")]
fn avc_picture<R>(fr: &h264_core::Frame, how: How, f: &mut dyn FnMut(PicRef<'_>, i64, How) -> R) -> R {
    let (w, h) = (fr.width as usize, fr.height as usize);
    let (sw, sh) = fr.chroma.sub();
    let (ss, mono) = (((sw >> 1) as u32, (sh >> 1) as u32), fr.chroma == h264_core::ChromaFormat::Mono);
    match &fr.planes16 {
        Some(p16) => f(PicRef::U16(planes(&p16[0][..], &p16[1][..], &p16[2][..], w, w / sw, w, h, ss, mono, fr.bit_depth as u32)), fr.tag, how),
        None => f(PicRef::U8(planes(&fr.planes[0][..], &fr.planes[1][..], &fr.planes[2][..], w, w / sw, w, h, ss, mono, 8)), fr.tag, how),
    }
}

/// A core's own words (each but av1_core's begins with its codec), the limit it was refused by, and whether it is a stream of a
/// kind the core does not decode (its `Error::Unsupported`).
fn refused(why: impl core::fmt::Display, limit: Option<Limit>, kind: bool) -> Refused {
    Refused { unsupported: kind || limit.is_some(), large: limit.is_some_and(|l| l != Limit::Stopped), stopped: limit == Some(Limit::Stopped), limit, why: format!("{}", why) }
}

/// SR10636: the work of one picture of the track, a small track counted as 1280 by 720 (a stream may be larger than its
/// container says). Each packet may take `Allowance::SHARE` of them.
fn one_picture(t: &Track) -> u64 {
    let (w, h) = (t.width.clamp(1280, 16_384), t.height.clamp(720, 16_384));
    match t.codec {
        Codec::Vp8 => vp8_core::picture_work(w, h),
        Codec::Vp9 => vp9_core::picture_work(w, h),
        #[cfg(feature = "av1")]
        Codec::Av1 => av1_core::picture_work(w, h),
        #[cfg(feature = "h264")]
        Codec::Avc => h264_core::picture_work(w, h),
        _ => 0,
    }
}

impl VDec {
    /// The track's decoder.
    pub fn new(t: &Track) -> Result<VDec, String> {
        let picture = one_picture(t);
        let allow = Allowance::new(picture);
        let room = crate::budget::decoder().with_work(Allowance::new(picture).packet(0));
        let pic = match t.codec {
            Codec::Vp8 => Pic::Vp8(Box::new(vp8_core::Decoder::with_budget(room))),
            Codec::Vp9 => Pic::Vp9(Box::new(vp9_core::Decoder::with_budget(room))),
            #[cfg(feature = "av1")]
            Codec::Av1 => av1_core::image::StreamDecoder::with_budget(&t.config, room).map(|d| Pic::Av1(Box::new(d))).map_err(|e| format!("av1: {}", e))?,
            #[cfg(feature = "h264")]
            Codec::Avc => Pic::Avc(crate::avc::Avc::new(&t.config, room).map_err(|e| format!("{}", e))?),
            ref c => return Err(format!("no-decoder codec={}", tok(c))),
        };
        Ok(VDec { pic, colour: t.colour, stand_in: false, frame_ns: demux_core::build::stand_in_frame_ns(t), size: (t.width as usize, t.height as usize), draw_ms: 0, room, allow, picture, say: None })
    }

    /// The track's decoder, else the stand-in and why (moved from the kernel's vplay.rs `Pic::open`, SWAPBACKVPLAY B956).
    pub fn open(t: &Track) -> Result<VDec, (VDec, String)> {
        VDec::new(t).map_err(|why| {
            crate::Line::new(b":: STRIA: swap stand-in at=0 why=").put(crate::ui::fit(&why, 120).as_bytes()).put(b" ::").wire();
            (VDec { pic: Pic::None, colour: None, stand_in: true, frame_ns: demux_core::build::stand_in_frame_ns(t), size: (t.width as usize, t.height as usize), draw_ms: 0, room: Budget::new(0, 0, 0), allow: Allowance::new(0), picture: 0, say: None }, why)
        })
    }

    /// The picture size the track states.
    pub fn track_size(&self) -> (usize, usize) {
        self.size
    }
    /// The last picture shown was the labelled stand-in, not the film's.
    pub fn stood_in(&self) -> bool {
        self.stand_in
    }

    /// After a seek a person asked for: [`Self::reset`], and the film's work begins anew.
    pub fn sought(&mut self) {
        self.allow = Allowance::new(self.picture);
        self.reset();
    }

    /// Drop every reference (decoding resumes at the keyframe the demuxer went to).
    pub fn reset(&mut self) {
        match &mut self.pic {
            Pic::Vp8(d) => d.reset(),
            Pic::Vp9(d) => d.reset(),
            #[cfg(feature = "av1")]
            Pic::Av1(d) => d.reset(),
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.reset(),
            Pic::None => {}
        }
    }

    /// What is decoded next is a packet of the file, and not its end, though it may be empty; `key`: the demuxer calls it a keyframe (SR10967).
    pub fn packet(&mut self, key: bool) {
        match &mut self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.packet(key),
            _ => {
                let _ = key;
            }
        }
    }

    /// Decode one packet (`data` empty = the end, but behind [`Self::packet`]: H.264 drains its reorder buffer; `key`: the demuxer calls it a
    /// keyframe). `pts_ns` is the packet's time; `to_ms` maps it, and an H.264 picture's own, to the media timeline. A shown
    /// picture is converted only when `want(ms)`: `show(ms, draw)` calls `draw` with where it goes, and answers whether it did.
    /// STRIAHOME C2: the codec match is [`VDec::each`]'s.
    pub fn decode(&mut self, data: &[u8], key: bool, pts_ns: i64, to_ms: &dyn Fn(i64) -> u64, want: &dyn Fn(u64) -> bool, show: &mut Show) -> Result<Out, String> {
        if !self.stand_in || (key && !data.is_empty()) {
            let mut drew = 0;
            let r = self.each(data, pts_ns, &mut |p, t, how| {
                let at = to_ms(t);
                if !want(at) {
                    return Out::Dropped(at);
                }
                let done = show(at, &mut |out| {
                    let t0 = crate::sys::now_ms();
                    match &p {
                        PicRef::U8(pl) => scale_then_convert(pl, how.0, how.1, out),
                        PicRef::U16(pl) => scale_then_convert(pl, how.0, how.1, out),
                    }
                    drew = crate::sys::now_ms().saturating_sub(t0);
                });
                if done { Out::Shown(at) } else { Out::None }
            });
            self.draw_ms += drew;
            match r {
                Ok(r) => {
                    if core::mem::take(&mut self.stand_in) {
                        crate::Line::new(b":: STRIA: swap back at=").dec(pts_ns).put(b" ::").wire();
                        self.say = None;
                    } else if key {
                        self.say = None; // whole again
                    }
                    return Ok(r.unwrap_or(Out::None));
                }
                // nobody waits for it: a seek follows, or the film's end
                Err(e) if e.limit == Some(Limit::Stopped) => return Ok(Out::None),
                // C15: this packet took more than its share, and the next one has its own. The last picture stands; what
                // follows is decoded over the pictures the decoder has, and is right again from the next keyframe
                Err(e) if e.limit == Some(Limit::Work) && !self.stand_in => {
                    self.say = Some(words::FILM_WORK);
                    return Err(e.why);
                }
                Err(e) if self.stand_in || e.unsupported => {
                    self.reset();
                    if !core::mem::replace(&mut self.stand_in, true) {
                        self.say = Some(match e.limit {
                            None => words::FILM_KIND,
                            Some(Limit::Output) => words::FILM_LARGE,
                            Some(_) => words::FILM_ROOM,
                        });
                        crate::Line::new(b":: STRIA: swap stand-in at=").dec(pts_ns).put(b" why=").put(crate::ui::fit(&e.why, 120).as_bytes()).put(b" ::").wire();
                    }
                }
                Err(e) => return Err(e.why),
            }
        }
        if data.is_empty() {
            return Ok(Out::None);
        }
        // the labelled stand-in: bars and the frame's number, drawn at the size it is shown at
        let at = to_ms(pts_ns);
        if !want(at) {
            return Ok(Out::Dropped(at));
        }
        let n = demux_core::build::stand_in_counter(pts_ns, self.frame_ns);
        Ok(if show(at, &mut |out| out.bars(n)) { Out::Shown(at) } else { Out::None })
    }

    /// STRIAHOME C2: one packet decoded into OWNED planes at the picture's own size (the render core's `Picture`,
    /// edl/source.rs), `pts_ns` the picture's presentation time (H.264: its own tag). `Ok(None)`: no picture came out.
    pub fn decode_pic(&mut self, data: &[u8], pts_ns: i64) -> Result<Option<Planes>, Refused> {
        match self.each(data, pts_ns, &mut |p, t, how| Planes::from_ref(&p, t, how))? {
            Some(None) => Err(no_room()),
            r => Ok(r.flatten()),
        }
    }

    /// [`Self::each_in`] within the packet's share of the film's work.
    fn each<R>(&mut self, data: &[u8], pts_ns: i64, f: &mut dyn FnMut(PicRef<'_>, i64, How) -> R) -> Result<Option<R>, Refused> {
        let room = self.room.with_work(self.allow.packet(crate::sys::now_ms()));
        match &mut self.pic {
            Pic::Vp8(d) => d.set_budget(room),
            Pic::Vp9(d) => d.set_budget(room),
            #[cfg(feature = "av1")]
            Pic::Av1(d) => d.dec.set_budget(room),
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.dec.set_budget(room),
            Pic::None => {}
        }
        let r = self.each_in(data, pts_ns, f);
        self.allow.spent(match &self.pic {
            Pic::Vp8(d) => d.work_done(),
            Pic::Vp9(d) => d.work_done(),
            #[cfg(feature = "av1")]
            Pic::Av1(d) => d.dec.work_done(),
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.dec.work_done(),
            Pic::None => 0,
        });
        r
    }

    /// STRIAHOME C2: THE codec match — one packet through the track's decoder; a picture that comes out is handed to
    /// `f` borrowed from the decoder (`PicRef`) with its presentation time (ns: `pts_ns`, or H.264's own tag).
    /// `Ok(None)`: no picture (an empty `data` is the end; only H.264 drains a held picture then).
    fn each_in<R>(&mut self, data: &[u8], pts_ns: i64, f: &mut dyn FnMut(PicRef<'_>, i64, How) -> R) -> Result<Option<R>, Refused> {
        let how = (self.colour, yuv_core::Chroma::Nearest);
        match &mut self.pic {
            Pic::None => Err(Refused { unsupported: true, large: false, stopped: false, limit: None, why: String::from("no decoder") }),
            Pic::Vp8(d) => {
                if data.is_empty() {
                    return Ok(None);
                }
                let pic = match d.decode(data) {
                    Ok(Some(p)) => p,
                    Ok(None) => return Ok(None),
                    Err(e) => return Err(refused(&e, e.refusal(), false)), // every VP8 stream is of one kind
                };
                let pl = planes(pic.y, pic.u, pic.v, pic.y_stride, pic.uv_stride, pic.width as usize, pic.height as usize, (1, 1), false, 8);
                Ok(Some(f(PicRef::U8(pl), pts_ns, how)))
            }
            Pic::Vp9(d) => {
                if data.is_empty() {
                    return Ok(None);
                }
                // the frame as the decoder holds it (`Decoder::decode` would copy it out)
                let Some(fr) = d.decode_shared(data).map_err(|e| refused(&e, e.refusal(), matches!(e, vp9_core::Error::Unsupported(_))))? else { return Ok(None) };
                let (w, h) = (fr.width as usize, fr.height as usize);
                let [y, u, v] = &fr.planes;
                let pl = planes(&y.data[..], &u.data[..], &v.data[..], y.stride, u.stride, w, h, (fr.ss_x as u32, fr.ss_y as u32), false, fr.bit_depth as u32);
                Ok(Some(f(PicRef::U16(pl), pts_ns, how)))
            }
            #[cfg(feature = "av1")]
            Pic::Av1(d) => {
                if data.is_empty() {
                    return Ok(None);
                }
                let p = d.decode_temporal_unit(data).map_err(|e| refused(format_args!("av1: {}", e), e.refusal(), matches!(e, av1_core::Error::Unsupported(_))))?;
                let how = (inband_colour(d, self.colour, pts_ns), yuv_core::Chroma::Bilinear);
                Ok(Some(f(PicRef::U16(av1_core::image::picture(&p)), pts_ns, how)))
            }
            #[cfg(feature = "h264")]
            Pic::Avc(a) => {
                a.feed(data, pts_ns).map_err(|e| refused(&e, e.refusal(), matches!(e, h264_core::Error::Unsupported(_))))?;
                if a.holds() {
                    return Ok(None); // `waiting` has it, in its turn
                }
                Ok(a.dec.next_frame().map(|fr| avc_picture(&fr, how, f)))
            }
        }
    }

    /// Why the last packet's picture is lost, once, where the film goes on over that (SR10966: H.264).
    pub fn take_loss(&mut self) -> Option<String> {
        match &mut self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.take_loss().map(|e| format!("{}", e)),
            _ => None,
        }
    }

    /// How many pictures could not be shown so far because decoding began inside an intra refresh (SR11083: H.264); none of them is lost.
    pub fn lead_in_pictures(&self) -> u64 {
        match &self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.dec.lead_in_pictures(),
            _ => 0,
        }
    }

    /// The caller shows the last picture at a lost one's time: what is to be shown, and when, is then [`Self::waiting`]'s to say, where it can.
    pub fn hold(&mut self) {
        #[cfg(feature = "h264")]
        if let Pic::Avc(a) = &mut self.pic {
            a.hold();
        }
    }

    /// No picture will come for `at`: `true` where [`Self::waiting`] says when its turn is, `false` where it is now.
    pub fn owe(&mut self, at: i64) -> bool {
        match &mut self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => {
                a.owe(at);
                true
            }
            _ => {
                let _ = at;
                false
            }
        }
    }

    /// Behind [`Self::hold`], what a decoder that gives pictures later than their packets has ready; `end`: no packet follows.
    pub fn waiting(&mut self, end: bool) -> Result<Option<Waiting>, Refused> {
        let _ = end;
        match &mut self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => match a.waiting(end) {
                None => Ok(None),
                Some(crate::avc::AvcOut::Held(at)) => Ok(Some(Waiting::Held(at))),
                Some(crate::avc::AvcOut::Picture(fr)) => avc_picture(&fr, (self.colour, yuv_core::Chroma::Nearest), &mut |p, t, how| Planes::from_ref(&p, t, how)).map(|p| Some(Waiting::Picture(p))).ok_or_else(no_room),
            },
            _ => Ok(None),
        }
    }

    /// Pictures still held (H.264's reorder buffer) after the last packet.
    pub fn pending(&self) -> bool {
        match &self.pic {
            #[cfg(feature = "h264")]
            Pic::Avc(a) => a.dec.frame_ready(),
            _ => false,
        }
    }
}

// ---- the sound ------------------------------------------------------------------------------------------------

/// The sound track: audio_core's decoder and the 16-bit PCM it becomes (hda_play.rs `dec_task`'s shaping).
pub struct Sound {
    pub dec: audio_core::Decoder,
    pub codec: &'static str,
    /// The source rate and channels, the integer decimation step, and what the stream is opened with.
    pub rate: u32,
    ch: usize,
    step: usize,
    pub out_rate: u32,
    pub out_ch: usize,
    buf: Vec<i32>,
    phase: usize,
    /// Source frames still to drop (a seek with no table decodes from the top).
    skip: u64,
    /// DEMUXSIZE (SR10603): by how much (ms) the sound begins after the pictures, and the source frames of silence still to give for it.
    lead: i64,
    quiet: u64,
    pub eos: bool,
    /// The film it plays alone: whether that ends before its file does. (Beside pictures, they say so.)
    alone: Option<demux_core::Damage>,
    /// Why it ended before its end, in words for the person.
    pub said: Option<&'static str>,
}

fn codec_name(c: audio_core::Codec) -> &'static str {
    match c {
        audio_core::Codec::Pcm => "pcm",
        audio_core::Codec::Flac => "flac",
        audio_core::Codec::Opus => "opus",
        audio_core::Codec::Vorbis => "vorbis",
        audio_core::Codec::Mp3 => "mp3",
        audio_core::Codec::Aac => "aac",
    }
}

impl Sound {
    pub fn new(dec: audio_core::Decoder) -> Result<Sound, String> {
        let info = dec.info();
        if info.rate == 0 || info.channels == 0 {
            return Err(String::from("no rate or no channels"));
        }
        let step = (info.rate as usize).div_ceil(una_abi::AUDIO_RATE_MAX as usize).max(1);
        let out_rate = info.rate / step as u32;
        if out_rate < una_abi::AUDIO_RATE_MIN {
            return Err(format!("rate {} under {}", info.rate, una_abi::AUDIO_RATE_MIN));
        }
        let ch = info.channels as usize;
        Ok(Sound {
            dec,
            codec: codec_name(info.codec),
            rate: info.rate,
            ch,
            step,
            out_rate,
            out_ch: if ch >= 2 { 2 } else { 1 },
            buf: alloc::vec![0; 2048 * step * ch],
            phase: 0,
            skip: 0,
            lead: 0,
            quiet: 0,
            eos: false,
            alone: None,
            said: None,
        })
    }

    /// The sound of a Matroska film whose first picture is at `pictures` (ns), at its top: both are counted from there. (audio_core counts
    /// a sound from its own first packet.)
    pub fn beside(mut self, d: &demux_core::Demuxer, pictures: Option<i64>) -> Sound {
        self.alone = d.damage().filter(|_| pictures.is_none());
        let begins = d.audio_track().and_then(|t| Some(t.to_ns(d.first_pts(d.track_index(t.id)?).ok()??)));
        let (Some(p), Some(s), true) = (pictures, begins, d.format() != demux_core::Format::Mp4) else { return self };
        self.lead = s.saturating_sub(p) / 1_000_000;
        let frames = self.lead.unsigned_abs().saturating_mul(self.rate as u64) / 1000;
        match self.lead {
            0.. => self.quiet = frames,
            -2_000..=-1 => self.skip = frames,
            _ => self.seek(0, &|| None),
        }
        self
    }

    /// What it is, for the window: `44100 Hz, stereo`.
    pub fn words(&self) -> String {
        match self.ch {
            1 => format!("{} Hz, mono", self.rate),
            2 => format!("{} Hz, stereo", self.rate),
            n => format!("{} Hz, {} ch", self.rate, n),
        }
    }

    /// Seek to `ms`: the decoder's own table when the format has one, else decode from the top and drop up to `ms`.
    /// `rebuild` reopens a decoder at the top (the caller's container share).
    pub fn seek(&mut self, ms: u64, rebuild: &dyn Fn() -> Option<audio_core::Decoder>) {
        self.eos = false;
        self.said = None;
        self.phase = 0;
        self.skip = 0;
        self.quiet = (self.lead.saturating_sub(ms as i64).max(0) as u64).saturating_mul(self.rate as u64) / 1000;
        let ms = (ms as i64).saturating_sub(self.lead).max(0) as u64;
        match self.dec.seek(ms) {
            Ok(Some(_)) => {}
            _ => {
                if let Some(d) = rebuild() {
                    self.dec = d;
                }
                self.skip = ms.saturating_mul(self.rate as u64) / 1000;
            }
        }
    }

    /// Decode the next block into `pend` as interleaved 16-bit LE PCM at `out_rate` x `out_ch`, scaled by `gain`
    /// (Q8, 256 = unity; 0 = silence, which keeps the stream and its clock running). Frames appended, or 0 at the
    /// end (`eos` set).
    pub fn block(&mut self, pend: &mut Vec<u8>, gain: i32) -> usize {
        if self.eos {
            return 0;
        }
        let still = self.quiet.min((self.buf.len() / self.ch) as u64);
        self.quiet -= still;
        let n = match if still > 0 { Ok(still as usize) } else { self.dec.next_i32(&mut self.buf) } {
            Ok(n) => {
                self.buf[..still as usize * self.ch].fill(0);
                n
            }
            Err(e) => {
                self.said = Some(crate::reader::say_sound_stop(&e));
                0
            }
        };
        if n == 0 {
            if self.said.is_none() && self.alone.as_ref().is_some_and(|d| d.other_kind()) {
                self.said = Some(words::FILM_OTHER_KIND);
            }
            self.eos = true;
            return 0;
        }
        let ch = self.ch;
        let w0: i64 = if ch <= 2 { 32_768 } else { 65_536 / ch as i64 };
        let s0 = (self.skip.min(n as u64)) as usize;
        self.skip -= s0 as u64;
        let mut made = 0usize;
        for i in s0..n {
            let ph = self.phase;
            self.phase = (self.phase + 1) % self.step;
            if ph != 0 {
                continue;
            }
            let f = &self.buf[i * ch..i * ch + ch];
            let v = |k: usize| (f[k] >> 16) as i64;
            let (l, r) = if ch == 1 {
                (v(0), v(0))
            } else if ch == 2 {
                (v(0), v(1))
            } else {
                let rest: i64 = (2..ch).map(v).sum();
                ((v(0) * w0 + rest * w0 / 2) >> 15, (v(1) * w0 + rest * w0 / 2) >> 15)
            };
            let (l, r) = (gained(l, gain), gained(r, gain));
            pend.extend_from_slice(&l.to_le_bytes());
            if self.out_ch == 2 {
                pend.extend_from_slice(&r.to_le_bytes());
            }
            made += 1;
        }
        made
    }
}
