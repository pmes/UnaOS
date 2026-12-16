// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT-FIT (SR1459): tests/common's kit at a runtime picture size ([`SIZE`]) with a textured picture ([`rgba`], or
//! [`FLAT`]), for the fit measure. From STRIAEXPORT (SR1365): the export core's test kit: `MemFiles` (a `Files` over memory), a synthetic 64x48 source whose
//! pictures carry their own planes (BT.601 limited, the I420 of their RGBA) and whose sound is stereo 48 kHz.
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use demux_core::build::Sink;
use demux_core::colour::Colour;
use export_core::{Files, Planes};
use timeline_core::render::{AudioFacts, AudioRun, Error, Facts, Picture, Source, VideoFacts, VideoRun};
use timeline_core::{Clip, Kind, SourceId, SourceIndex, Timeline};

/// The picture size, set by the measuring test before a run.
pub static SIZE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new((320 << 32) | 240);
pub fn w() -> u32 {
    (SIZE.load(std::sync::atomic::Ordering::Relaxed) >> 32) as u32
}
pub fn h() -> u32 {
    SIZE.load(std::sync::atomic::Ordering::Relaxed) as u32
}
pub const TICK_NS: i64 = 40_000_000;
pub const RATE: u32 = 48_000;

/// Files kept in memory: name -> bytes, shared with the test after the export consumed its `MemFiles`.
#[derive(Clone, Default)]
pub struct MemFiles(pub Rc<RefCell<BTreeMap<String, Vec<u8>>>>, pub Rc<std::cell::Cell<Option<usize>>>);

pub struct MemFile {
    name: String,
    map: Rc<RefCell<BTreeMap<String, Vec<u8>>>>,
    /// A volume of this many bytes in all: a write past it fails (the full volume).
    cap: Rc<std::cell::Cell<Option<usize>>>,
}

impl Sink for MemFile {
    type Error = String;
    fn write_at(&mut self, off: u64, bytes: &[u8]) -> Result<(), String> {
        let mut m = self.map.borrow_mut();
        if !m.contains_key(&self.name) {
            return Err(format!("{}: removed", self.name));
        }
        let (o, e) = (off as usize, off as usize + bytes.len());
        if let Some(cap) = self.cap.get() {
            let others: usize = m.iter().filter(|(k, _)| **k != self.name).map(|(_, v)| v.len()).sum();
            if others + e.max(m[&self.name].len()) > cap {
                return Err(format!("{}: the volume is full", self.name));
            }
        }
        let v = m.get_mut(&self.name).expect("checked above");
        if o > v.len() {
            return Err(format!("{}: write at {o} past its end {}", self.name, v.len()));
        }
        if v.len() < e {
            v.resize(e, 0);
        }
        v[o..e].copy_from_slice(bytes);
        Ok(())
    }
}

impl Files for MemFiles {
    type Error = String;
    type File = MemFile;
    fn create(&mut self, name: &str) -> Result<MemFile, String> {
        self.0.borrow_mut().insert(name.to_string(), Vec::new());
        Ok(MemFile { name: name.to_string(), map: self.0.clone(), cap: self.1.clone() })
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.0.borrow_mut().remove(name).map(|_| ()).ok_or_else(|| format!("{name}: not there"))
    }
}

impl MemFiles {
    pub fn get(&self, name: &str) -> Vec<u8> {
        self.0.borrow().get(name).cloned().unwrap_or_else(|| panic!("{name} written: {:?}", self.names()))
    }
    pub fn names(&self) -> Vec<String> {
        self.0.borrow().keys().cloned().collect()
    }
}

/// The RGBA of source `s` at tick `t`: a flat colour per 16x16 block, so the encoder has edges to code.
pub static FLAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn rgba(s: u32, t: i64) -> Vec<u8> {
    let flat = FLAT.load(std::sync::atomic::Ordering::Relaxed);
    let mut v = Vec::with_capacity((w() * h() * 4) as usize);
    for y in 0..h() as i64 {
        for x in 0..w() as i64 {
            if flat {
                v.extend_from_slice(&[(s as i64 * 60 + t).rem_euclid(256) as u8, 120, 90, 255]);
                continue;
            }
            // texture moving with the frame (a pan) plus per-frame grain and a scene change every 100 ticks
            let (xx, yy) = (x + t * 3, y + t);
            let scene = t / 100;
            let mut h = (xx.wrapping_mul(73856093) ^ yy.wrapping_mul(19349663) ^ scene.wrapping_mul(83492791)) as u64;
            h ^= h >> 13; h = h.wrapping_mul(0x5bd1e995); h ^= h >> 15;
            let grain = ((t.wrapping_mul(2654435761) ^ (x * 31 + y * 17)) & 15) as i64;
            let base = ((xx / 8 + yy / 8 + scene * 5) * 23).rem_euclid(200);
            let tex = (h & 63) as i64;
            v.extend_from_slice(&[(base + tex / 2 + grain).clamp(0, 255) as u8, (base / 2 + tex + grain).clamp(0, 255) as u8, (255 - base - tex / 3).clamp(0, 255) as u8, 255]);
        }
    }
    v
}

pub const BT601_LIMITED: Colour = Colour { primaries: 2, transfer: 2, matrix: 6, full_range: Some(false), mastering: None, light: None };

#[derive(Clone)]
pub struct Pic {
    pub s: u32,
    pub t: i64,
    pub with_planes: bool,
    colour: Colour,
    small: bool,
    i420: Rc<h264enc_core::yuv::I420>,
}

impl Picture for Pic {
    fn pts_ns(&self) -> i64 {
        self.t * TICK_NS
    }
    fn size(&self) -> (u32, u32) {
        if self.small { (w() / 2, h() / 2) } else { (w(), h()) }
    }
    fn bytes(&self) -> usize {
        (w() * h() * 4) as usize
    }
    fn rgba_into(&self, out: &mut [u8]) {
        let n = out.len();
        out.copy_from_slice(&rgba(self.s, self.t)[..n]);
    }
    fn planes(&self) -> Option<Planes<'_>> {
        let f = &self.i420;
        self.with_planes.then(|| Planes { w: w(), h: h(), y: &f.y, u: &f.u, v: &f.v, y_stride: w() as usize, uv_stride: w().div_ceil(2) as usize, colour: Some(self.colour) })
    }
}

pub struct Run {
    s: u32,
    next: i64,
    planes: bool,
    colour: Colour,
    alt: bool,
}

impl VideoRun for Run {
    type Pic = Pic;
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        if self.next >= 100_000 {
            return Ok(None);
        }
        let t = self.next;
        self.next += 1;
        let i420 = Rc::new(h264enc_core::yuv::I420::from_rgba(w(), h(), &rgba(self.s, t)).unwrap());
        Ok(Some(Pic { s: self.s, t, with_planes: self.planes, colour: self.colour, small: self.alt && t % 10 == 5, i420 }))
    }
    fn track_size(&self) -> (u32, u32) {
        (w(), h())
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

/// Sample `i` of source `s`, channel `c`, exactly an i16 over 32768.
pub fn smp(s: u32, i: i64, c: usize) -> f32 {
    ((s as i64 * 3000 + i.rem_euclid(2999) - 1500 + c as i64 * 7) as f32) / 32768.0
}

pub struct ARun {
    s: u32,
    next: i64,
}

impl AudioRun for ARun {
    fn rate(&self) -> u32 {
        RATE
    }
    fn channels(&self) -> u16 {
        2 // STRIA-CHANNEL-MAP (SR1393): the harness's reels are stereo
    }
    fn origin_ns(&self) -> i64 {
        0
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        let end = 100_000 * RATE as i64 / 25;
        if self.next >= end {
            return Ok(None);
        }
        let k = (out.len() / 2).min(480).min((end - self.next) as usize);
        for f in 0..k {
            for c in 0..2 {
                out[f * 2 + c] = smp(self.s, self.next + f as i64, c);
            }
        }
        let pts = self.next * 1_000_000_000 / RATE as i64;
        self.next += k as i64;
        Ok(Some((Some(pts), k)))
    }
}

/// The synthetic source; `planes`: its pictures answer `planes()`.
#[derive(Default)]
pub struct Synth {
    pub planes: bool,
    /// Source A's (B's) planes state BT.709 limited (else BT.601 limited).
    pub a709: bool,
    pub b709: bool,
    /// Every picture at a tick ending in 5 is 32x24.
    pub alt: bool,
    /// The picture events, as `{:?}`.
    pub events: Rc<RefCell<Vec<String>>>,
}

pub const BT709_LIMITED: Colour = Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None };

impl SourceIndex for Synth {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(100_000)
    }
    fn keyframe_ns(&self, _: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        match kind {
            Kind::Video => Some(t_ns.div_euclid(TICK_NS * 10) * TICK_NS * 10),
            Kind::Audio => Some(t_ns.max(0) / 1_000_000_000 * 1_000_000_000),
        }
    }
}

impl Source for Synth {
    type V = Run;
    type A = ARun;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts {
            video: Some(VideoFacts { w: w(), h: h(), origin_ns: 0, pic_bytes: (w() * h() * 4) as usize }),
            audio: Some(AudioFacts { rate: RATE, channels: 2, origin_ns: 0, preroll: 0 }),
            seq: None,
        })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _: bool) -> Result<Run, Error> {
        let colour = if (src.0 == 0 && self.a709) || (src.0 == 1 && self.b709) { BT709_LIMITED } else { BT601_LIMITED };
        Ok(Run { s: src.0, next: key_ns / TICK_NS, planes: self.planes, colour, alt: self.alt })
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _: u16) -> Result<ARun, Error> {
        Ok(ARun { s: src.0, next: key_ns * RATE as i64 / 1_000_000_000 })
    }
    fn title(&mut self, _: &str, _: &timeline_core::TitleStyle, w: u32, h: u32) -> timeline_core::view::Still {
        timeline_core::view::Still { width: w, height: h, rgba: [0, 0, 0, 255].repeat((w * h) as usize) }
    }
    fn seq_usable(&self, _: SourceId, _: u64) -> bool {
        false
    }
    fn seq_exists(&self, _: SourceId, _: u64) -> bool {
        false
    }
    fn seq_skipped(&self, _: SourceId, _: u64) -> bool {
        false
    }
    fn seq_skip(&mut self, _: SourceId, _: u64, _: &Error) -> bool {
        false
    }
    fn seq_kept(&mut self, _: SourceId, _: u64, _: usize) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    fn seq_read(&mut self, id: SourceId, _: u64, _: usize) -> Result<(u32, u32, Vec<u8>), Error> {
        Err(Error::Short(id))
    }
    fn event(&mut self, e: timeline_core::render::Event) {
        self.events.borrow_mut().push(format!("{e:?}"));
    }
}

/// A two-clip cut on V1 and A1 (A 5..20 at 0, B 30..45 at 15): 30 ticks at 25 fps.
pub fn timeline() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for ti in 0..2 {
        tl.tracks[ti].clips = vec![Clip::new(a, 5, 20, 0), Clip::new(b, 30, 45, 15)];
    }
    tl
}

/// A collector of what the render hands a sink.
#[derive(Default)]
pub struct Collect {
    pub frames: Vec<(i64, Vec<u8>)>,
    pub pcm: Vec<i16>,
}

impl timeline_core::render::FrameSink for Collect {
    fn present(&mut self, out_t: i64, _w: u32, _h: u32, rgba: &[u8]) {
        self.frames.push((out_t, rgba.to_vec()));
    }
}

impl timeline_core::render::PcmSink for Collect {
    fn write(&mut self, _at: u64, pcm: &[i16]) -> usize {
        self.pcm.extend_from_slice(pcm);
        pcm.len() / 2
    }
}

pub fn renderer(tl: &Timeline, src: &Synth) -> timeline_core::render::Renderer<Synth> {
    let end = tl.end_playing();
    timeline_core::render::Renderer::new(tl, 0..end, src, src, timeline_core::render::Budget::UNBOUNDED, timeline_core::render::Options { rate: Some(RATE), proxy: false, raster: None, channels: None, ..Default::default() }).unwrap()
}

/// `tl` exported through [`export_core::drive`] into `MemFiles` with `o` (its fields), its tb `1/25`.
pub fn run(tl: &Timeline, src: &mut Synth, o: export_core::Options) -> (MemFiles, export_core::Report, u64) {
    let files = MemFiles::default();
    let mut r = renderer(tl, src);
    let mut x = export_core::Export::new(files.clone(), o, tl.tb);
    export_core::drive(&mut r, src, &mut x, &mut |_, _| true).unwrap();
    let planes = x.planes();
    let rep = x.finish().unwrap();
    (files, rep, planes)
}

/// Options for `video` / `audio` / `container`.
pub fn opts(video: Box<dyn export_core::Encoder>, audio: export_core::AudioOut, container: export_core::Container) -> export_core::Options {
    export_core::Options { container, ..export_core::Options::new(video, audio) }
}

/// An encoder that refuses at frame `at` (a codec's failure, not a write's), every other call `inner`'s.
pub struct FailAt(pub Box<dyn export_core::Encoder>, pub u64, pub u64);

impl export_core::Encoder for FailAt {
    fn encode(&mut self, w: u32, h: u32, rgba: &[u8]) -> Result<Vec<export_core::Access>, export_core::Codec> {
        self.2 += 1;
        if self.2 > self.1 {
            return Err(export_core::Codec::H264(h264enc_core::Error::FrameSize));
        }
        self.0.encode(w, h, rgba)
    }
    fn flush(&mut self) -> Result<Vec<export_core::Access>, export_core::Codec> {
        self.0.flush()
    }
    fn config(&self) -> export_core::VideoConfig {
        self.0.config()
    }
    fn layout(&self) -> export_core::Layout {
        self.0.layout()
    }
    fn colour(&mut self, reels: (u8, u8)) -> Option<Colour> {
        self.0.colour(reels)
    }
    fn coded_size(&self, w: u32, h: u32) -> (u32, u32) {
        self.0.coded_size(w, h)
    }
}

/// Every sample of track `i` of `file`: (data, pts, dts, duration, keyframe, offset).
pub fn samples(file: &[u8], i: usize) -> Vec<(Vec<u8>, i64, i64, u64, bool, u64)> {
    let d = demux_core::Demuxer::open(file.to_vec()).unwrap();
    d.track_samples(i).map(|s| (d.sample_data(s).to_vec(), s.pts, s.dts, s.duration, s.keyframe, s.offset)).collect()
}
