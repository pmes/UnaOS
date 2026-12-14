// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the export's encoders, moved from Stria's host export (`handlers/stria/src/nle_export.rs` at
//! 848a7708c, byte for byte): [`PngSequence`] (pixel_core's `encode_rgba`), [`RawSequence`] (the RGBA bytes),
//! [`H264Encoder`] (h264enc_core's `rgba::RgbaEncoder`; NLE5B SR206 and its options), [`I420Raw`] / [`Y4m`] (the ONE
//! RGBA -> I420), [`Scaled`] / [`HalfSize`] (timeline_core's ONE painter). New here: the H.264 encoder's planes road and
//! the file colour it fixes ([`crate::colour`]).

use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use h264enc_core::rc::{Pass2Opts, PicStat};
use h264enc_core::rgba::{RgbaEncoder, Unit};
use h264enc_core::{Config, RateControl, Yuv420};

use crate::{Access, Codec, Colour, Encoder, Layout, Planes, VideoConfig};

/// The RGBA path's file colour (H264ENCCOLOURHOST SR377): BT.601 limited, primaries / transfer unspecified.
pub const RGBA_COLOUR: Colour = crate::colour::RGBA.0;

/// A PNG per frame through pixel_core's writer (lossless RGBA, colour type 6).
#[derive(Debug, Default, Clone, Copy)]
pub struct PngSequence;

impl Encoder for PngSequence {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        let data = pixel_core::png::encode::encode_rgba(width, height, rgba).map_err(Codec::Png)?;
        Ok(vec![Access { keyframe: true, data, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"png ", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::FilePerFrame("png")
    }
}

/// The render's RGBA bytes unchanged, every frame appended to one `video.rgba` (`w * h * 4` bytes each).
#[derive(Debug, Default, Clone, Copy)]
pub struct RawSequence;

impl Encoder for RawSequence {
    fn encode(&mut self, _width: u32, _height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        Ok(vec![Access { keyframe: true, data: rgba.to_vec(), time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"raw ", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("rgba")
    }
}

/// H.264 through h264enc_core's `RgbaEncoder` (constant QP, CBR, constant quality or two-pass; an IDR every `gop`
/// frames). An RGBA frame is converted at the file's matrix (BT.601 limited unless the first frame came as planes); a
/// planes frame in the file's colour enters with no conversion. The encoder is built at the first frame (its size).
pub struct H264Encoder {
    rgba: RgbaEncoder,
    stats: Rc<RefCell<Vec<PicStat>>>,
    /// The file's (Kr / Kb, full range), fixed at the first frame.
    file: ((i64, i64), bool),
    kbps: Option<u32>,
}

impl H264Encoder {
    /// `qp` 16..=40 and `gop` >= 1 (checked by `Encoder::new` at the first frame).
    pub fn new(qp: u8, gop: u32) -> H264Encoder {
        H264Encoder { rgba: RgbaEncoder::new(Config { qp, gop, ..Default::default() }), stats: Default::default(), file: (yuv_core::KR_KB_601, false), kbps: None }
    }
    /// A constant bit rate of `kbps` kbit/s at `fps_num / fps_den` frames per second.
    pub fn with_bitrate(mut self, kbps: u32, fps_num: u32, fps_den: u32) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::cbr(kbps, (fps_num, fps_den)));
        self.kbps = Some(kbps);
        self
    }
    /// Constant quality `crf` (0..=51): the one `Config.rate` [`H264Encoder::with_bitrate`] sets, the last of the two wins.
    pub fn with_quality(mut self, crf: u8, fps_num: u32, fps_den: u32) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::crf(crf, (fps_num, fps_den)));
        self.kbps = None;
        self
    }
    /// `n` B pictures between anchors (0 = the pinned stream).
    pub fn with_bframes(mut self, n: u8) -> H264Encoder {
        self.rgba.cfg.bframes = n;
        self
    }
    /// Scene-cut IDRs at threshold `k` percent (None = the pinned stream).
    pub fn with_scenecut(mut self, k: Option<u8>) -> H264Encoder {
        self.rgba.cfg.scenecut = k;
        self
    }
    /// Adaptive quantisation, strength `k` tenths (None = the pinned stream).
    pub fn with_aq(mut self, k: Option<u8>) -> H264Encoder {
        self.rgba.cfg.aq = k;
        self
    }
    /// The scene cut's min keyint (None = gop / 4).
    pub fn with_min_keyint(mut self, n: Option<u32>) -> H264Encoder {
        self.rgba.cfg.min_keyint = n;
        self
    }
    /// Signal the rate controller's bucket as the NAL HRD.
    pub fn with_hrd(mut self, on: bool) -> H264Encoder {
        self.rgba.cfg.hrd = on;
        self
    }
    /// The second pass of a two-pass export: a mean of `kbps` kbit/s planned from the first pass's `stats`.
    pub fn with_two_pass(mut self, kbps: u32, fps_num: u32, fps_den: u32, stats: Vec<PicStat>) -> H264Encoder {
        self.rgba.cfg.rate = Some(RateControl::two_pass(kbps, (fps_num, fps_den)));
        self.rgba = self.rgba.with_two_pass(stats);
        self.kbps = Some(kbps);
        self
    }
    /// The options the second pass is planned with (x264's defaults without this call).
    pub fn with_pass2_opts(mut self, opts: Pass2Opts) -> H264Encoder {
        self.rgba = self.rgba.with_pass2_opts(opts);
        self
    }
    /// The per-picture records of this encoder's stream, filled when it is flushed (the handle outlives the encoder).
    pub fn stats(&self) -> Rc<RefCell<Vec<PicStat>>> {
        self.stats.clone()
    }
    /// The file colour stated in the SPS VUI.
    fn state(&mut self, (c, k, full): (Colour, (i64, i64), bool)) -> Colour {
        self.rgba.cfg.colour = Some((c.primaries, c.transfer, c.matrix, full));
        self.file = (k, full);
        c
    }
}

/// h264enc_core's units as the seam's [`Access`].
fn h264_units(units: Vec<Unit>) -> Vec<Access> {
    units.into_iter().map(|u| Access { keyframe: u.keyframe, data: u.sample, time: Some((u.dts, u.pts)) }).collect()
}

impl Encoder for H264Encoder {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        Ok(h264_units(self.rgba.push_rgba_in(width, height, rgba, self.file.0, self.file.1).map_err(Codec::H264)?))
    }
    fn flush(&mut self) -> Result<Vec<Access>, Codec> {
        let u = self.rgba.flush().map_err(Codec::H264)?;
        *self.stats.borrow_mut() = self.rgba.stats().to_vec();
        Ok(h264_units(u))
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"avc1", config_box: Some(*b"avcC"), config: self.rgba.avcc() }
    }
    fn layout(&self) -> Layout {
        Layout::Mp4
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        Some(self.state(crate::colour::with_pair(reels, crate::colour::RGBA)))
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        Some(self.rgba.hrd().map_or((0, 0), |h| (h.cpb_size / 8, h.bit_rate)))
    }
    fn takes_planes(&self) -> bool {
        true
    }
    fn colour_planes(&mut self, reels: (u8, u8), first: &Planes) -> Option<Colour> {
        let fc = crate::colour::of_planes(first.colour, first.w, first.h).unwrap_or(crate::colour::RGBA);
        Some(self.state(crate::colour::with_pair(reels, fc)))
    }
    fn encode_planes(&mut self, p: &Planes) -> Option<Result<Vec<Access>, Codec>> {
        let (_, k, full) = crate::colour::of_planes(p.colour, p.w, p.h)?;
        if (k, full) != self.file {
            return None;
        }
        let f = Yuv420 { width: p.w, height: p.h, y: p.y, u: p.u, v: p.v, y_stride: p.y_stride, uv_stride: p.uv_stride };
        Some(self.rgba.push_planes(&f).map(h264_units).map_err(Codec::H264))
    }
    fn bitrate_kbps(&self) -> Option<u32> {
        self.kbps
    }
}

/// Raw planar 4:2:0 through the ONE RGBA -> I420 converter (BT.601 limited), its Y, Cb, Cr planes appended to one
/// `video.i420`; the size latched at the first frame, a later frame of another size letterboxed into it ([`fit_into`]).
#[derive(Debug, Default, Clone)]
pub struct I420Raw {
    size: Rc<Cell<Option<(u32, u32)>>>,
}

impl I420Raw {
    /// The latched size (None before the first frame), readable after the encoder moved into an export.
    pub fn size(&self) -> Rc<Cell<Option<(u32, u32)>>> {
        Rc::clone(&self.size)
    }
    fn planes(&self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, Codec> {
        match self.size.get() {
            Some(s) if s != (width, height) => return self.planes(s.0, s.1, &fit_into(s, width, height, rgba)),
            Some(_) => {}
            None => self.size.set(Some((width, height))),
        }
        let f = h264enc_core::yuv::I420::from_rgba(width, height, rgba).map_err(Codec::H264)?;
        let mut out = Vec::with_capacity(f.y.len() + f.u.len() + f.v.len());
        out.extend_from_slice(&f.y);
        out.extend_from_slice(&f.u);
        out.extend_from_slice(&f.v);
        Ok(out)
    }
}

impl Encoder for I420Raw {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        Ok(vec![Access { keyframe: true, data: self.planes(width, height, rgba)?, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"I420", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("i420")
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        self.size.get().unwrap_or((width, height))
    }
}

/// A frame of `width x height` placed in the latched size `s` by the export's ONE fit (`Canvas::blit_policy` over
/// `FIELD`, the frame's own policy Adopt, which timeline_core places in a one-size box as Letterbox).
fn fit_into(s: (u32, u32), width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    use timeline_core::view::{Canvas, FIELD, Order, Still};
    let mut c = Canvas::new(s.0, s.1, Order::Rgba);
    c.rect(0, 0, s.0 as i64, s.1 as i64, FIELD);
    c.blit_policy(&Still { width, height, rgba: rgba.to_vec() }, 0, 0, s.0, s.1, timeline_core::SizePolicy::Adopt);
    c.px
}

/// YUV4MPEG2: [`I420Raw`]'s planes in one `video.y4m`, the header once (the first frame's size, the reduced rate).
#[derive(Debug, Clone)]
pub struct Y4m {
    raw: I420Raw,
    fps: (u32, u32),
    header: bool,
}

impl Y4m {
    /// `fps_num / fps_den` frames per second, reduced by their gcd.
    pub fn new(fps_num: u32, fps_den: u32) -> Y4m {
        let (mut a, mut b) = (fps_num, fps_den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        let g = a.max(1);
        Y4m { raw: I420Raw::default(), fps: (fps_num / g, fps_den / g), header: false }
    }
    /// The latched size ([`I420Raw::size`]).
    pub fn size(&self) -> Rc<Cell<Option<(u32, u32)>>> {
        self.raw.size()
    }
}

impl Encoder for Y4m {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        let planes = self.raw.planes(width, height, rgba)?;
        let mut data = Vec::with_capacity(planes.len() + 64);
        if !self.header {
            data.extend_from_slice(alloc::format!("YUV4MPEG2 W{width} H{height} F{}:{} Ip A1:1 C420jpeg\n", self.fps.0, self.fps.1).as_bytes());
            self.header = true;
        }
        data.extend_from_slice(b"FRAME\n");
        data.extend_from_slice(&planes);
        Ok(vec![Access { keyframe: true, data, time: None }])
    }
    fn config(&self) -> VideoConfig {
        VideoConfig { fourcc: *b"I420", config_box: None, config: Vec::new() }
    }
    fn layout(&self) -> Layout {
        Layout::OneFile("y4m")
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        self.raw.coded_size(width, height)
    }
}

/// The coded size of a `w x h` frame divided by `div` (timeline_core's).
pub use timeline_core::export_presets::scaled_size;

/// An encoder over frames divided by `div` through THE one scaler (`Canvas::blit_policy`, `SizePolicy::Stretch`).
pub struct Scaled {
    inner: Box<dyn Encoder>,
    div: u32,
}

/// `inner` over frames divided by `div`; `div` 0 or 1 hands `inner` back itself.
pub fn scaled(inner: Box<dyn Encoder>, div: u8) -> Box<dyn Encoder> {
    if div <= 1 {
        return inner;
    }
    Box::new(Scaled { inner, div: div as u32 })
}

impl Encoder for Scaled {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        let (dw, dh) = scaled_size(width, height, self.div);
        let still = timeline_core::view::Still { width, height, rgba: rgba.to_vec() };
        let mut c = timeline_core::view::Canvas::new(dw, dh, timeline_core::view::Order::Rgba);
        c.blit_policy(&still, 0, 0, dw, dh, timeline_core::SizePolicy::Stretch);
        self.inner.encode(dw, dh, &c.px)
    }
    fn flush(&mut self) -> Result<Vec<Access>, Codec> {
        self.inner.flush()
    }
    fn config(&self) -> VideoConfig {
        self.inner.config()
    }
    fn layout(&self) -> Layout {
        self.inner.layout()
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        self.inner.colour(reels)
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        self.inner.bitrate_hint()
    }
    fn coded_size(&self, width: u32, height: u32) -> (u32, u32) {
        let (dw, dh) = scaled_size(width, height, self.div);
        self.inner.coded_size(dw, dh)
    }
    fn bitrate_kbps(&self) -> Option<u32> {
        self.inner.bitrate_kbps()
    }
}

/// A preview proxy's size for a `w x h` frame: half each side, even, at least 2.
pub fn half_size(w: u32, h: u32) -> (u32, u32) {
    ((w / 2).max(2) & !1, (h / 2).max(2) & !1)
}

/// Any encoder fed each frame at [`half_size`] through the editor's ONE fit (`Canvas::blit_fit` over `FIELD`).
pub struct HalfSize(pub Box<dyn Encoder>);

impl Encoder for HalfSize {
    fn encode(&mut self, width: u32, height: u32, rgba: &[u8]) -> Result<Vec<Access>, Codec> {
        use timeline_core::view::{Canvas, FIELD, Order, Still};
        let (dw, dh) = half_size(width, height);
        let mut c = Canvas::new(dw, dh, Order::Rgba);
        c.rect(0, 0, dw as i64, dh as i64, FIELD);
        c.blit_fit(&Still { width, height, rgba: rgba.to_vec() }, 0, 0, dw, dh);
        self.0.encode(dw, dh, &c.px)
    }
    fn flush(&mut self) -> Result<Vec<Access>, Codec> {
        self.0.flush()
    }
    fn config(&self) -> VideoConfig {
        self.0.config()
    }
    fn layout(&self) -> Layout {
        self.0.layout()
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        self.0.colour(reels)
    }
    fn bitrate_hint(&self) -> Option<(u32, u32)> {
        self.0.bitrate_hint()
    }
    fn out_size(&self, w: u32, h: u32) -> (u32, u32) {
        half_size(w, h)
    }
    fn bitrate_kbps(&self) -> Option<u32> {
        self.0.bitrate_kbps()
    }
}
