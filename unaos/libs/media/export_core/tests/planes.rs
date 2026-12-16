// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIAEXPORT (SR1365): the planes road (C, E) and timeline_core's `plain_step` (the seat's condition 2).

mod common;
use common::*;

use export_core::{AudioOut, Container, H264Encoder, Options};
use timeline_core::render::{FrameSink, PcmSink, Planes};

/// C: pictures whose planes are exactly their RGBA's conversion give the same file through the planes road as through
/// the RGBA road, and every frame entered as planes.
#[test]
fn striaexport_planes_road_equals_rgba_road() {
    let tl = timeline();
    let o = || opts(Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4);
    let (fp, _, np) = run(&tl, &mut Synth { planes: true, ..Synth::default() }, o());
    let (fr, _, nr) = run(&tl, &mut Synth::default(), o());
    assert_eq!((np, nr), (30, 0), "planes taken / none offered");
    assert_eq!(fp.get("movie.mp4"), fr.get("movie.mp4"), "the same bytes");
}

/// E: a first frame as BT.709 planes fixes the file at 709 limited (the reels' primaries / transfer); a BT.601 source's
/// planes then enter by RGBA; a first frame as RGBA fixes BT.601 limited.
#[test]
fn striaexport_file_colour_rule() {
    let tl = timeline();
    let o = || Options { reels: (1, 1), ..opts(Box::new(H264Encoder::new(26, 10)), AudioOut::None, Container::Mp4) };
    let (f, _, n) = run(&tl, &mut Synth { planes: true, b709: true, ..Synth::default() }, o());
    assert_eq!(n, 15, "A's 601 planes fix the file; B's 709 planes enter by RGBA");
    let d = demux_core::Demuxer::open(f.get("video.mp4")).unwrap();
    assert_eq!(d.tracks()[0].colour, Some(demux_core::colour::Colour { primaries: 1, transfer: 1, ..BT601_LIMITED }));
    let (f, _, n) = run(&tl, &mut Synth { planes: true, a709: true, ..Synth::default() }, o());
    assert_eq!(n, 15, "A's 709 planes fix the file; B's 601 planes enter by RGBA");
    let d = demux_core::Demuxer::open(f.get("video.mp4")).unwrap();
    assert_eq!(d.tracks()[0].colour, Some(demux_core::colour::Colour { primaries: 1, transfer: 1, matrix: 1, ..BT601_LIMITED }));
}

/// A sink that offers to take planes and takes (`take`) or refuses them, collecting what it is handed.
#[derive(Default)]
struct Planar {
    take: bool,
    c: Collect,
    planes: Vec<(i64, Vec<u8>)>,
}

impl FrameSink for Planar {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.c.present(out_t, w, h, rgba)
    }
    fn takes_planes(&self) -> bool {
        true
    }
    fn present_planes(&mut self, out_t: i64, p: &Planes) -> bool {
        if self.take {
            self.planes.push((out_t, p.y.to_vec()));
        }
        self.take
    }
}

impl PcmSink for Planar {
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        self.c.write(at, pcm)
    }
}

/// Condition 2: a step the planes road takes, on a sink that REFUSES planes, is exactly the ordinary road's RGBA, and the
/// report and the source's size events are the same on both roads (taken or refused); a picture of another size (every
/// tenth, 32x24) takes the RGBA road.
#[test]
fn striaexport_plain_step_is_the_ordinary_road() {
    let tl = timeline();
    let go = |sink: &mut dyn FnMut(&mut timeline_core::render::Renderer<Synth>, &mut Synth)| {
        let mut src = Synth { planes: true, alt: true, ..Synth::default() };
        let mut r = renderer(&tl, &src);
        sink(&mut r, &mut src);
        (r.report().clone(), src.events.borrow().clone())
    };
    let mut plain = Collect::default();
    let (rep0, ev0) = go(&mut |r, s| r.render_all(s, &mut plain, None).unwrap());
    let mut refused = Planar::default();
    let (rep1, ev1) = go(&mut |r, s| r.render_all(s, &mut refused, None).unwrap());
    let mut taken = Planar { take: true, ..Planar::default() };
    let (rep2, ev2) = go(&mut |r, s| r.render_all(s, &mut taken, None).unwrap());
    assert_eq!(refused.c.frames, plain.frames, "refused: the ordinary RGBA, byte for byte");
    assert_eq!((&rep1, &ev1), (&rep0, &ev0), "refused: the same report and events");
    assert_eq!((&rep2, &ev2), (&rep0, &ev0), "taken: the same report and size events");
    assert!(!ev0.is_empty(), "the 32x24 pictures name their size");
    let small: Vec<i64> = plain.frames.iter().map(|f| f.0).filter(|t| !taken.planes.iter().any(|p| p.0 == *t)).collect();
    assert_eq!(taken.planes.len() + small.len(), 30);
    assert!(!small.is_empty() && taken.c.frames.iter().map(|f| f.0).eq(small.iter().copied()), "the other size by RGBA");
    let mut live = Planar { take: true, ..Planar::default() };
    let (rep3, _) = go(&mut |r, s| while r.video(s, None, &mut live).unwrap() != timeline_core::render::Video::End {});
    assert_eq!(rep3.frames, rep0.frames, "video(): the same count");
}

/// STRIARENDER C5 (SR1385) meets the planes road: under a caller's raster a run holds fitted RGBA, never the source
/// picture, so no planes are offered — a raster smaller than the source (32x24) and one of the source's own size
/// (64x48, still fitted at pull) both give the RGBA road's frames, byte for byte, and no `present_planes` call.
#[test]
fn striaexport_raster_takes_no_planes() {
    let tl = timeline();
    for raster in [(32u32, 24u32), (W, H)] {
        let go = |sink: &mut dyn FnMut(&mut timeline_core::render::Renderer<Synth>, &mut Synth)| {
            let mut src = Synth { planes: true, ..Synth::default() };
            let end = tl.end_playing();
            let o = timeline_core::render::Options { rate: Some(RATE), proxy: false, raster: Some(raster), channels: None, ..Default::default() };
            let mut r = timeline_core::render::Renderer::new(&tl, 0..end, &src, &src, timeline_core::render::Budget::UNBOUNDED, o).unwrap();
            sink(&mut r, &mut src);
            r.report().clone()
        };
        let mut plain = Collect::default();
        let rep0 = go(&mut |r, s| r.render_all(s, &mut plain, None).unwrap());
        let mut taken = Planar { take: true, ..Planar::default() };
        let rep1 = go(&mut |r, s| r.render_all(s, &mut taken, None).unwrap());
        assert!(taken.planes.is_empty(), "{raster:?}: no present_planes call");
        assert_eq!(taken.c.frames, plain.frames, "{raster:?}: the RGBA road's frames");
        assert_eq!(rep1, rep0, "{raster:?}: the same report");
        assert_eq!(plain.frames.len(), 30);
        assert!(plain.frames.iter().all(|f| f.1.len() == (raster.0 * raster.1 * 4) as usize), "{raster:?}: every frame at the raster");
    }
}
