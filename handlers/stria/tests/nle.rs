// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE1 (SR194) M3: the schedule and the render agree frame for frame and sample for sample, over two synthetic
//! sources through the real demuxer and decoders (utp1 test pattern + PCM16 in MP4).

use gneiss_pal::dsp::video::TestPattern;
use stria::nle::{RenderSink, SYNTH_RATE, Sources, render, synth_sample, synth_source};
use timeline_core::schedule::schedule;
use timeline_core::{Clip, Kind, SourceId, Timeline, edl};
mod common; use common::*; // NLE6-UTP1 (LEDGER SR729): tests/common, the ONE fixture / log / feed helper set the four binaries share

#[derive(Default)]
struct Collect {
    frames: Vec<(i64, Vec<u8>)>,
    pcm: Vec<f32>,
}
impl RenderSink for Collect {
    fn frame(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        assert_eq!((w, h), (64, 48));
        self.frames.push((out_t, rgba.to_vec()));
    }
    fn pcm(&mut self, _out_t: i64, rate: u32, ch: u16, s: &[f32]) {
        assert_eq!((rate, ch), (SYNTH_RATE, 1));
        self.pcm.extend_from_slice(s);
    }
}

fn agree(tl: &Timeline) {
    let src = sources(tl); // NLE6-UTP1 (SR729): tests/common's NLE1 reels
    let steps = schedule(tl, 0..35, &src).unwrap();
    let mut sink = Collect::default();
    let r = render(tl, 0..35, &src, &mut sink).unwrap();

    // Video: every output tick's frame is the frame its step names.
    let vs: Vec<_> = steps.iter().filter(|s| s.kind == Kind::Video).collect();
    assert_eq!((vs.len(), sink.frames.len()), (35, 35));
    let mut ok = 0;
    for (st, (out_t, rgba)) in vs.iter().zip(&sink.frames) {
        assert_eq!(st.out_t, *out_t);
        let got = TestPattern::read_counter(rgba, 64, 48);
        match st.src {
            Some(s) => assert_eq!(got, Some(BASE[s.0 as usize] + st.src_t as u32), "tick {out_t}"),
            None => assert!(rgba.chunks(4).all(|p| p == [0, 0, 0, 255]), "tick {out_t} not black"),
        }
        ok += 1;
    }
    // Anchors that do not lean on the schedule.
    let at = |t: usize| TestPattern::read_counter(&sink.frames[t].1, 64, 48);
    assert_eq!((at(0), at(9), at(10), at(15), at(19), at(20), at(25), at(34)), (Some(13), Some(22), Some(1000), Some(1005), Some(1009), None, Some(23), Some(32)));

    // Audio: every output sample is the source sample its step names.
    assert_eq!(sink.pcm.len(), 35 * PER);
    for st in steps.iter().filter(|s| s.kind == Kind::Audio) {
        for j in 0..st.len as usize * PER {
            let got = sink.pcm[st.out_t as usize * PER + j];
            let want = match st.src {
                Some(s) => synth_sample(BASE[s.0 as usize], st.src_t as u64 * PER as u64 + j as u64) as f32 / 32768.0,
                None => 0.0,
            };
            assert_eq!(got, want, "audio tick {} sample {j}", st.out_t);
        }
    }
    assert_eq!(sink.pcm[0], synth_sample(0, 13 * PER as u64) as f32 / 32768.0);
    assert_eq!(sink.pcm[10 * PER], synth_sample(1000, 0) as f32 / 32768.0);

    // Three cuts per kind seek (A at 13, B at 0, A at 23; the split continues); the run-up is 13-10 and 23-20.
    assert_eq!(r.frames, 35);
    assert_eq!(r.pcm_frames, 35 * PER as u64);
    assert_eq!(r.seeks, 6);
    assert_eq!(r.runup_frames, 6);
    assert_eq!((r.width, r.height, r.rate, r.channels), (64, 48, SYNTH_RATE, 1));
    println!("nle: frames={} seeks={} runup={} agree={ok}/{}", r.frames, r.seeks, r.runup_frames, vs.len());
}

#[test]
fn schedule_and_render_agree() {
    agree(&timeline());
}

#[test]
fn the_edl_text_renders_the_same() {
    let tl = timeline();
    let text = edl::write(&tl, "NLE1").unwrap();
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back, tl);
    agree(&back);
}

#[test]
fn a_clip_past_the_media_is_refused() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 80); // the timeline claims 80 ticks; the medium holds 50
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 40, 60, 0)];
    let mut src = Sources::new(&tl);
    src.add(a, synth_source(0, 50, 25)).unwrap();
    let mut sink = Collect::default();
    assert!(matches!(render(&tl, 0..20, &src, &mut sink), Err(stria::nle::RenderError::Schedule(_))));
}

/// NLE3 (SR202): V1 A[0,20)@0, B[0,20)@20 (9-tick dissolve), C[5,25)@40 (9-tick W001 wipe), over utp1 sources whose
/// counters start at 0 / 1000 / 2000. The mid-dissolve frame is pixel_core's model (`blend_nonpremult`) of the two
/// counters' frames, byte for byte, and within its floor bound of their lerp; the mid-wipe frame's left half is the
/// incoming's, its right half the outgoing's.
#[test]
fn transitions_blend() {
    use timeline_core::{TransitionKind, WipeDir};
    let mut tl = Timeline::new(25);
    let ids: Vec<SourceId> = ["A", "B", "C"].iter().map(|r| tl.add_source(r, 50)).collect();
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(ids[0], 0, 20, 0), Clip::new(ids[1], 0, 20, 20), Clip::new(ids[2], 5, 25, 40)];
    let tl = tl
        .add_transition(0, 20, TransitionKind::Dissolve, 9)
        .unwrap()
        .add_transition(0, 40, TransitionKind::Wipe(WipeDir::LeftToRight), 9)
        .unwrap();
    let mut src = Sources::new(&tl);
    for (i, id) in ids.iter().enumerate() {
        src.add(*id, synth_source(i as u32 * 1000, 50, 25)).unwrap();
    }
    let mut sink = Collect::default();
    let r = render(&tl, 0..60, &src, &mut sink).unwrap();
    assert_eq!(sink.frames.len(), 60);
    let at = |t: usize| TestPattern::read_counter(&sink.frames[t].1, 64, 48);
    assert_eq!((at(0), at(19), at(29), at(39), at(49), at(59)), (Some(0), Some(19), Some(1009), Some(1019), Some(2014), Some(2024)));
    // mid-dissolve (tick 24, t = 5/10 -> alpha round(255 t) = 128): outgoing A at 24, incoming B at 4.
    // The model: the incoming at alpha 128 over the opaque outgoing, byte for byte.
    let (a, b) = (TestPattern::render(64, 48, 24), TestPattern::render(64, 48, 1004));
    let got = &sink.frames[24].1;
    let model: Vec<u8> = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(o, p)| gneiss_pal::dsp::image::blend_nonpremult([p[0], p[1], p[2], 128], [o[0], o[1], o[2], o[3]]))
        .collect();
    assert_eq!(got, &model);
    // Its bound against the lerp: for an opaque dst, dfa = 255 * (256 - 128) >> 8 = 127 (not 127.5) and each channel
    // is floor((s * 128 + d * 127) * floor(2^24 / 255) >> 24), so the weights are 128/255 and 127/255 and both floors
    // round down: the worst case s = 0, d = 255 gives 126 against 127.5. Every byte is within 1.5 of (s + d) / 2.
    for i in 0..got.len() {
        let want = (a[i] as f64 + b[i] as f64) / 2.0;
        assert!((got[i] as f64 - want).abs() <= 1.5, "byte {i}: got {} want {want}", got[i]);
    }
    assert_ne!(got, &a);
    // mid-wipe (tick 44, t = 5/10): incoming C at 9 on the left 32 columns, outgoing B at 24 on the right
    let (inc, out) = (TestPattern::render(64, 48, 2009), TestPattern::render(64, 48, 1024));
    let got = &sink.frames[44].1;
    for y in 0..48 {
        let row = y * 64 * 4;
        assert_eq!(&got[row..row + 32 * 4], &inc[row..row + 32 * 4], "row {y} left");
        assert_eq!(&got[row + 32 * 4..row + 64 * 4], &out[row + 32 * 4..row + 64 * 4], "row {y} right");
    }
    // three opens (A, B, C at their keyframe 0); the outgoing runs continue; C's run-up is 5 frames
    assert_eq!((r.frames, r.seeks, r.runup_frames), (60, 3, 5));
    println!("nle3: frames={} seeks={} runup={}", r.frames, r.seeks, r.runup_frames);
}

// ---- NLE4 (SR203): the audio mix — every audio track summed with its gain and fade, resampled to the project rate.

#[derive(Default)]
struct Pcm {
    rate: u32,
    pcm: Vec<f32>,
}
impl RenderSink for Pcm {
    fn frame(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
    fn pcm(&mut self, _out_t: i64, rate: u32, ch: u16, s: &[f32]) {
        assert_eq!(ch, 1);
        self.rate = rate;
        self.pcm.extend_from_slice(s);
    }
}

/// Audio tracks only, one clip list per track, over synthetic sources of bases `bases` (50 ticks at 25 fps each).
fn mix(bases: &[u32], tracks: Vec<Vec<Clip>>, ticks: i64, rate: u32) -> (stria::nle::RenderReport, Pcm) {
    let mut tl = Timeline::new(25);
    for (i, _) in bases.iter().enumerate() {
        tl.add_source(&format!("S{i}"), 50);
    }
    for clips in tracks {
        let t = tl.add_track(Kind::Audio);
        tl.tracks[t].clips = clips;
    }
    let mut src = Sources::new(&tl);
    for (i, b) in bases.iter().enumerate() {
        src.add(SourceId(i as u32), synth_source(*b, 50, 25)).unwrap();
    }
    src.set_audio_rate(rate);
    let mut sink = Pcm::default();
    let r = render(&tl, 0..ticks, &src, &mut sink).unwrap();
    (r, sink)
}

fn q(v: i32) -> f32 {
    v as f32 / 32768.0
}

#[test]
fn two_tracks_sum_sample_for_sample() {
    let (a, b) = (SourceId(0), SourceId(1));
    let (r, s) = mix(&[0, 1000], vec![vec![Clip::new(a, 0, 20, 0)], vec![Clip::new(b, 0, 20, 0)]], 20, 0);
    assert_eq!(s.pcm.len(), 20 * PER);
    for (j, got) in s.pcm.iter().enumerate() {
        let want = synth_sample(0, j as u64) as i32 + synth_sample(1000, j as u64) as i32;
        assert_eq!(*got, q(want), "sample {j}");
    }
    assert_eq!((r.seeks, r.rate), (2, SYNTH_RATE));
}

#[test]
fn the_sum_clamps_to_sixteen_bits_once() {
    let (a, b) = (SourceId(0), SourceId(1));
    let (_, s) = mix(&[1000, 2000], vec![vec![Clip::new(a, 0, 10, 0)], vec![Clip::new(b, 0, 10, 0)]], 10, 0);
    for (j, got) in s.pcm.iter().enumerate() {
        let want = (synth_sample(1000, j as u64) as i32 + synth_sample(2000, j as u64) as i32).min(32767);
        assert_eq!(*got, q(want), "sample {j}");
    }
    assert_eq!(s.pcm[5000], q(32767));
}

#[test]
fn minus_six_db_halves() {
    let (_, s) = mix(&[0], vec![vec![Clip::new(SourceId(0), 0, 10, 0).gained(-602)]], 10, 0);
    for (j, got) in s.pcm.iter().enumerate() {
        let v = synth_sample(0, j as u64) as f32;
        let got = got * 32768.0;
        assert!((got - v / 2.0).abs() <= 1.0 + v / 1000.0, "sample {j}: {got} vs {}", v / 2.0);
    }
}

#[test]
fn a_fade_in_starts_silent_and_is_half_way_at_its_middle() {
    let (_, s) = mix(&[0], vec![vec![Clip::new(SourceId(0), 0, 20, 0).faded(10, 0)]], 20, 0);
    assert_eq!(s.pcm[0], 0.0);
    // tick 5 of a 10-tick fade: sample 9600 at half gain
    assert_eq!(s.pcm[5 * PER], q(synth_sample(0, 5 * PER as u64) as i32 / 2));
    // past the knee: full
    assert_eq!(s.pcm[12 * PER], q(synth_sample(0, 12 * PER as u64) as i32));
}

#[test]
fn a_48k_source_on_a_44k1_project_is_resampled() {
    let (r, s) = mix(&[0], vec![vec![Clip::new(SourceId(0), 0, 25, 0)]], 25, 44_100);
    assert_eq!((r.rate, s.rate), (44_100, 44_100));
    assert!((s.pcm.len() as i64 - 44_100).abs() <= 1, "{} samples", s.pcm.len());
    // NLE4B (SR222): the windowed sinc's tolerance. Output sample 441 sits exactly on source sample 480 (within one LSB),
    // and EVERY interior sample is the source ramp (`i mod 10000`) at `k * 48000 / 44100` within one LSB, skipping the
    // first 32 and the window's reach (24 source samples) around each wrap of the ramp, where any filter rings.
    assert!((s.pcm[441] * 32768.0 - synth_sample(0, 480) as f32).abs() <= 1.0, "{}", s.pcm[441] * 32768.0);
    let mut checked = 0;
    for (k, &v) in s.pcm.iter().enumerate().skip(32) {
        let x = k as f64 * 48_000.0 / 44_100.0;
        let ramp = x % 10_000.0;
        if !(24.0..10_000.0 - 24.0).contains(&ramp) {
            continue;
        }
        assert!((v as f64 * 32768.0 - ramp).abs() <= 1.0, "sample {k}: {} vs {ramp}", v as f64 * 32768.0);
        checked += 1;
    }
    assert!(checked > 43_000, "{checked}");
    assert_eq!(r.pcm_frames, s.pcm.len() as u64);
}

#[test]
fn only_a_channel_mismatch_is_refused() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let st = tl.add_source("ST", 50);
    let (t1, t2) = (tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
    tl.tracks[t1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[t2].clips = vec![Clip::new(st, 0, 10, 0)];
    let stereo: Vec<i16> = (0..2 * 2 * SYNTH_RATE as usize).map(|i| i as i16).collect();
    let track = gneiss_pal::dsp::demux::build::pcm16_track(2, SYNTH_RATE, 2, &stereo, 960);
    let mut src = Sources::new(&tl);
    src.add(a, synth_source(0, 50, 25)).unwrap();
    src.add(st, gneiss_pal::dsp::demux::build::mp4(&[track], &gneiss_pal::dsp::demux::build::Mp4Options::default())).unwrap();
    let mut sink = Collect::default();
    assert!(matches!(render(&tl, 0..10, &src, &mut sink), Err(stria::nle::RenderError::Format { .. })));
}

// ---- NLE3b / NLE3c (SR209): the audio crossfade under a dissolve; the W041 / W101 / W201 wipes; a fade from black.

/// NLE3b: V1 and A1 both A[0,20)@0, B[0,20)@20 with a 9-tick dissolve on V1. Inside 20..29 every output sample is the
/// Q16 model of `mix_into` (the outgoing A at its handle x the falling envelope plus the incoming B x the rising one,
/// each floored), and against the exact lerp within `(-2 - d, +d]`, `d = |xa - xb| / 65536`: the two floors give
/// `(-2, 0]` and the envelope's truncation (`eB = floor(ONE j / n)`, `eA = ONE - eB`) adds `(xa - xb) delta / 65536`,
/// `delta` in `[0, 1)`, whose sign follows `xa - xb`. Outside the span: the plain cut.
#[test]
fn nle3b_audio_crossfades_under_a_dissolve() {
    use timeline_core::TransitionKind;
    let mut tl = Timeline::new(25);
    let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    }
    let tl = tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    let mut src = Sources::new(&tl);
    for (i, base) in BASE.iter().enumerate() {
        src.add(SourceId(i as u32), synth_source(*base, 50, 25)).unwrap();
    }
    let mut sink = Collect::default();
    let r = render(&tl, 0..40, &src, &mut sink).unwrap();
    assert_eq!(sink.pcm.len(), 40 * PER);
    let one: i64 = 1 << 16;
    let n = (9 * PER) as i64;
    let mut maxdev = 0f64;
    for (i, got) in sink.pcm.iter().enumerate() {
        let got = (*got * 32768.0).round() as i64;
        let want = if i < 20 * PER {
            synth_sample(0, i as u64) as i64
        } else if i >= 29 * PER {
            synth_sample(1000, (i - 20 * PER) as u64) as i64
        } else {
            let j = (i - 20 * PER) as i64;
            let (xa, xb) = (synth_sample(0, (i) as u64) as i64, synth_sample(1000, j as u64) as i64);
            let (ea, eb) = (one + (0 - one) * j / n, one * j / n);
            let model = ((xa * one * ea) >> 32) + ((xb * one * eb) >> 32);
            let lerp = xa as f64 + (xb - xa) as f64 * j as f64 / n as f64;
            let dev = got as f64 - lerp;
            let d = (xa - xb).abs() as f64 / 65536.0;
            assert!(dev > -2.0 - d && dev <= d, "sample {i}: {got} vs lerp {lerp} (d {d})");
            maxdev = maxdev.max(dev.abs());
            model
        };
        assert_eq!(got, want, "sample {i}");
    }
    // video: A and B open; audio: A, A's handle (the under layer's own seek), B
    assert_eq!(r.seeks, 5);
    println!("nle3b: xfade samples={n} maxdev={maxdev:.3} seeks={}", r.seeks);
}

/// NLE3c: each new wipe at t = 1/2 (tick 4 of a 7-tick wipe: weight 4/8) shows the incoming inside its shape and
/// the outgoing outside; a 5-tick fade from black's mid tick (weight 3/6) is the incoming blended over black.
#[test]
fn nle3c_new_wipes_and_a_fade_from_black() {
    use timeline_core::{TransitionKind, WipeDir};
    let render_one = |tl: &Timeline, t: i64| {
        let mut src = Sources::new(tl);
        for (i, base) in BASE.iter().enumerate() {
            src.add(SourceId(i as u32), synth_source(*base, 50, 25)).unwrap();
        }
        let mut sink = Collect::default();
        render(tl, t..t + 1, &src, &mut sink).unwrap();
        sink.frames.remove(0).1
    };
    let mut cut = Timeline::new(25);
    let (a, b) = (cut.add_source("A", 50), cut.add_source("B", 50));
    cut.add_track(Kind::Video);
    cut.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    // tick 23: outgoing A at 23, incoming B at 3
    let (out, inc) = (TestPattern::render(64, 48, 23), TestPattern::render(64, 48, 1003));
    let px = |f: &[u8], x: usize, y: usize| f[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4].to_vec();
    // (wipe, points that are the incoming's, points that are the outgoing's)
    let cases = [
        (WipeDir::Diagonal, vec![(0, 0), (30, 20)], vec![(63, 47), (40, 30)]),
        (WipeDir::Box, vec![(32, 24), (17, 13)], vec![(0, 0), (15, 24), (32, 11)]),
        (WipeDir::Clock, vec![(40, 10), (40, 40)], vec![(20, 10), (20, 40)]),
    ];
    let mut wipes = 0;
    for (d, ins, outs) in cases {
        let tl = cut.add_transition(0, 20, TransitionKind::Wipe(d), 7).unwrap();
        let f = render_one(&tl, 23);
        for (x, y) in ins {
            assert_eq!(px(&f, x, y), px(&inc, x, y), "{d:?} ({x},{y}) incoming");
        }
        for (x, y) in outs {
            assert_eq!(px(&f, x, y), px(&out, x, y), "{d:?} ({x},{y}) outgoing");
        }
        // and every pixel is one source's or the other's
        assert!((0..64 * 48).all(|i| f[i * 4..i * 4 + 4] == inc[i * 4..i * 4 + 4] || f[i * 4..i * 4 + 4] == out[i * 4..i * 4 + 4]));
        wipes += 1;
    }
    // from black: a gap 0..10, B[0,20)@10, a 5-tick dissolve from black; tick 12 = weight 3/6 = alpha 128
    let mut fb = Timeline::new(25);
    fb.add_source("A", 50);
    let bb = fb.add_source("B", 50);
    fb.add_track(Kind::Video);
    fb.tracks[0].clips = vec![Clip::new(bb, 0, 20, 10)];
    let fb = fb.add_transition_from_black(0, 10, TransitionKind::Dissolve, 5).unwrap();
    let f = render_one(&fb, 12);
    let inc = TestPattern::render(64, 48, 1002);
    let mut black_dev = 0f64;
    for i in 0..f.len() {
        let want = if i % 4 == 3 { 255.0 } else { inc[i] as f64 / 2.0 };
        let dev = (f[i] as f64 - want).abs();
        assert!(dev <= 1.5, "byte {i}: got {} want {want}", f[i]);
        black_dev = black_dev.max(dev);
    }
    println!("nle3c: wipes={wipes} black_dev={black_dev:.2}");
}

/// NLE3cBLACK (SR323): a 5-tick dissolve TO black after A[0,20)@0: tick 22 (weight 3/6, alpha 128) is black blended
/// over A@22 by `blend_nonpremult` byte for byte, and the outgoing decodes on past its out point (one open in 0..25).
#[test]
fn nle3cblack_a_dissolve_to_black() {
    use timeline_core::TransitionKind;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let tl = tl.add_transition_to_black(0, 20, TransitionKind::Dissolve, 5).unwrap();
    let mut src = Sources::new(&tl);
    src.add(a, synth_source(BASE[0], 50, 25)).unwrap();
    let mut sink = Collect::default();
    render(&tl, 22..23, &src, &mut sink).unwrap();
    let f = sink.frames.remove(0).1;
    let out = TestPattern::render(64, 48, 22);
    for (i, (g, o)) in f.chunks_exact(4).zip(out.chunks_exact(4)).enumerate() {
        let want = gneiss_pal::dsp::image::blend_nonpremult([0, 0, 0, 128], [o[0], o[1], o[2], o[3]]);
        assert_eq!(g, &want[..], "pixel {i}");
    }
    let mut all = Collect::default();
    let r = render(&tl, 0..25, &src, &mut all).unwrap();
    assert_eq!((r.frames, r.seeks), (25, 1));
    println!("nle3cblack: to-black frames={} seeks={}", r.frames, r.seeks);
}

/// NLE3cBLACK: each new SMPTE wipe at t = 1/2 (tick 23 of a 7-tick wipe from A to B) shows the incoming inside its
/// shape and the outgoing outside, every pixel one source's or the other's.
#[test]
fn nle3cblack_new_wipe_codes() {
    use timeline_core::{TransitionKind, WipeDir};
    let mut cut = Timeline::new(25);
    let (a, b) = (cut.add_source("A", 50), cut.add_source("B", 50));
    cut.add_track(Kind::Video);
    cut.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    let (out, inc) = (TestPattern::render(64, 48, 23), TestPattern::render(64, 48, 1003));
    let px = |f: &[u8], x: usize, y: usize| f[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4].to_vec();
    let cases: [(WipeDir, Vec<(usize, usize)>, Vec<(usize, usize)>); 10] = [
        (WipeDir::CornerTopLeft, vec![(0, 0), (31, 23)], vec![(32, 0), (0, 24), (63, 47)]),
        (WipeDir::CornerTopRight, vec![(63, 0), (32, 23)], vec![(31, 0), (63, 24)]),
        (WipeDir::CornerBottomRight, vec![(63, 47), (32, 24)], vec![(31, 47), (63, 23)]),
        (WipeDir::CornerBottomLeft, vec![(0, 47), (31, 24)], vec![(32, 47), (0, 23)]),
        (WipeDir::BarnDoorVertical, vec![(16, 0), (47, 47), (32, 24)], vec![(15, 24), (48, 24)]),
        (WipeDir::BarnDoorHorizontal, vec![(0, 12), (63, 35)], vec![(32, 11), (32, 36)]),
        (WipeDir::DiagonalTopRight, vec![(63, 0), (40, 20)], vec![(0, 47), (20, 40)]),
        (WipeDir::ClockThree, vec![(10, 40), (50, 40)], vec![(10, 10), (50, 10)]),
        (WipeDir::ClockSix, vec![(10, 10), (10, 40)], vec![(50, 10), (50, 40)]),
        (WipeDir::ClockNine, vec![(10, 10), (50, 10)], vec![(10, 40), (50, 40)]),
    ];
    let mut src = Sources::new(&cut);
    for (i, base) in BASE.iter().enumerate() {
        src.add(SourceId(i as u32), synth_source(*base, 50, 25)).unwrap();
    }
    let mut wipes = 0;
    for (d, ins, outs) in cases {
        let tl = cut.add_transition(0, 20, TransitionKind::Wipe(d), 7).unwrap();
        let mut sink = Collect::default();
        render(&tl, 23..24, &src, &mut sink).unwrap();
        let f = sink.frames.remove(0).1;
        for (x, y) in ins {
            assert_eq!(px(&f, x, y), px(&inc, x, y), "{d:?} ({x},{y}) incoming");
        }
        for (x, y) in outs {
            assert_eq!(px(&f, x, y), px(&out, x, y), "{d:?} ({x},{y}) outgoing");
        }
        assert!((0..64 * 48).all(|i| f[i * 4..i * 4 + 4] == inc[i * 4..i * 4 + 4] || f[i * 4..i * 4 + 4] == out[i * 4..i * 4 + 4]));
        wipes += 1;
    }
    println!("nle3cblack: wipes={wipes}");
}

// ----- DEMUXWIRE (LEDGER SR213): the editor's and the Player's opens call DEMUXSEEK's reads -----

use std::sync::Arc;

use gneiss_pal::dsp::avsync::ManualTime;
use gneiss_pal::dsp::demux::build::{self, MediaTrack, MkvOptions, SampleSpec, TrackSpec};
use gneiss_pal::dsp::demux::{DecodeTime, TrackKind};
use gneiss_pal::dsp::video::reorder_depth;
use stria::media::Player;
use timeline_core::SourceIndex;

/// An AVCDecoderConfigurationRecord: a Main-profile SPS (4x3 macroblocks, level 3.0) whose VUI bitstream_restriction says
/// max_num_reorder_frames 2 / max_dec_frame_buffering 3 (demux_core's seek_index `sps_rbsp(Some((2, 3)), 0)`), and a
/// stand-in PPS.
const AVCC_REORDER2: [u8; 27] = [
    0x01, 0x4D, 0x00, 0x1E, 0xFF, 0xE1, 0x00, 0x0C, 0x67, 0x4D, 0x00, 0x1E, 0xED, 0x88, 0xF4, 0x03, 0xC2, 0x21, 0x16, 0x48,
    0x01, 0x00, 0x04, 0x68, 0xCE, 0x38, 0x80,
];

/// Decode order I P B B P B B I P B B; presentation order in frame units (NLEPROBE's / DEMUXSEEK's pattern).
const PRES: [i64; 11] = [0, 3, 1, 2, 6, 4, 5, 7, 10, 8, 9];
const MS: i64 = 1_000_000;

/// An AVC track at 25 fps, 1 ms ticks (pts = (pres + 1) x 40), keyframes at decode index 0 and 7.
fn avc_bframes() -> MediaTrack {
    let spec = TrackSpec {
        id: 1,
        kind: TrackKind::Video,
        fourcc: *b"avc1",
        config_box: Some(*b"avcC"),
        codec_id: "V_MPEG4/ISO/AVC",
        config: AVCC_REORDER2.to_vec(),
        timescale: 1000,
        width: 64,
        height: 48,
        sample_rate: 0,
        channels: 0,
        bit_depth: 0,
        default_duration_ns: 0,
    };
    let samples = PRES
        .iter()
        .enumerate()
        .map(|(i, &p)| SampleSpec { data: vec![i as u8; 5 + i], dts: i as i64 * 40, pts: (p + 1) * 40, duration: 40, keyframe: i == 0 || i == 7 })
        .collect();
    MediaTrack { spec, samples }
}

#[test]
fn demuxwire_editor_open_indexes_and_derives() {
    let tl = Timeline::new(25);
    let mkv = |cues: bool| {
        build::mkv(&[avc_bframes()], &MkvOptions { webm: false, cues, cluster_blocks: 7, duration: true, ..Default::default() })
    };
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), mkv(true)).unwrap();
    src.add(SourceId(1), mkv(false)).unwrap();
    src.add(SourceId(2), synth_source(0, 50, 25)).unwrap();
    let r = src.open_report(SourceId(0)).unwrap();
    assert_eq!(r.to_string(), "open=indexed dts=derived:2 edits=0 applied=first-only", "{r:?}");
    assert_eq!(src.open_report(SourceId(1)).unwrap().to_string(), "open=full dts=derived:2 edits=0 applied=first-only");
    let mp4 = src.open_report(SourceId(2)).unwrap();
    assert!(mp4.to_string().starts_with("open=full dts=stored edits="), "{mp4}");
    // keyframe-before: source time 0 is the first pts (40 ms); the second keyframe is presented at 320 ms. At 300 ms the
    // indexed reel reads the second Cluster's span (load_at) and answers what the whole-file reel answers.
    for id in [SourceId(0), SourceId(1)] {
        assert_eq!(src.keyframe_ns(id, Kind::Video, 300 * MS), Some(280 * MS), "{id:?}");
        assert_eq!(src.keyframe_ns(id, Kind::Video, 100 * MS), Some(0), "{id:?}");
    }
    println!("demuxwire: editor {r} key300={}ms", src.keyframe_ns(SourceId(0), Kind::Video, 300 * MS).unwrap() / MS);
}

#[test]
fn demuxwire_player_plays_a_bframe_mkv_in_decode_order() {
    let pcm = vec![0i16; 24_000];
    let file = build::mkv(&[avc_bframes(), build::pcm16_track(2, 48_000, 1, &pcm, 960)], &MkvOptions { webm: false, ..Default::default() });
    let p = Player::open(file, Arc::new(ManualTime::new()), None, 60).unwrap();
    assert_eq!(reorder_depth(p.video_track().unwrap()), Some(2), "the avcC's VUI reorder depth");
    let s = p.survey().unwrap();
    let v = s.streams.iter().find(|x| x.kind == TrackKind::Video).unwrap();
    let a = s.streams.iter().find(|x| x.kind == TrackKind::Audio).unwrap();
    assert_eq!(v.decode_time, DecodeTime::Derived(2));
    assert_eq!(a.decode_time, DecodeTime::Presentation, "audio is not reordered");
    // dts = the sorted pts two frames back: every frame decodes no later than it is presented.
    assert_eq!(v.composition_offsets, [80, 160, 40, 40, 160, 40, 40, 80, 160, 40, 40].map(|o| o * MS).to_vec());
    println!("demuxwire: player dts=derived:2");
}

// ---------------------------------------------------------------------------------------------------
// EDITMAP (LEDGER SR223): an edit-listed MP4 is its own timeline (`Sources::from_media`), and the Player maps the same list.
// ---------------------------------------------------------------------------------------------------

use stria::nle::synth_source_with;
use timeline_core::EditError;

/// A 50-frame 25 fps synth source (utp1 counters 0..49 + PCM16) whose video and audio edit lists both play 400 ms of the
/// media from 1.0 s, then 400 ms from 0.2 s (movie timescale 1000; video media 25000 ticks/s, audio 48000), at `rate`.
fn editmap_file(rate: i32) -> Vec<u8> {
    let x = build::Mp4Extras {
        edit_lists: vec![(1, vec![(400, 25_000, rate), (400, 5_000, rate)]), (2, vec![(400, 48_000, rate), (400, 9_600, rate)])],
        ..Default::default()
    };
    synth_source_with(0, 50, 25, &x)
}

#[test]
fn editmap_the_editor_plays_the_whole_edit_list() {
    let (tl, src) = Sources::from_media("AX", &editmap_file(0x1_0000), 25).unwrap().expect("an MP4 is media");
    let want = vec![Clip::new(SourceId(0), 25, 35, 0), Clip::new(SourceId(0), 5, 15, 10)];
    assert_eq!((tl.tracks[0].kind, &tl.tracks[0].clips), (Kind::Video, &want));
    assert_eq!((tl.tracks[1].kind, &tl.tracks[1].clips), (Kind::Audio, &want));
    assert_eq!((tl.sources[0].reel.as_str(), tl.sources[0].duration), ("AX", 50));
    let r = src.open_report(SourceId(0)).unwrap();
    assert_eq!(r.to_string(), "open=full dts=stored edits=2 applied=2");

    // The schedule seeks at each segment boundary only: 1.0 s from the 800 ms keyframe, 0.2 s from the 0 ms one.
    let steps = schedule(&tl, 0..20, &src).unwrap();
    let seeks: Vec<_> = steps.iter().filter(|s| s.kind == Kind::Video && s.seek.is_some()).map(|s| (s.out_t, s.src_t, s.seek.unwrap())).collect();
    assert_eq!(seeks, vec![(0, 25, 800 * MS), (10, 5, 0)]);

    // The render shows the segments' frames and plays their samples.
    let mut sink = Collect::default();
    let rr = render(&tl, 0..20, &src, &mut sink).unwrap();
    let at = |t: usize| TestPattern::read_counter(&sink.frames[t].1, 64, 48);
    assert_eq!((at(0), at(9), at(10), at(19)), (Some(25), Some(34), Some(5), Some(14)));
    assert_eq!(sink.pcm.len(), 20 * PER);
    assert_eq!(sink.pcm[0], synth_sample(0, 25 * PER as u64) as f32 / 32768.0);
    assert_eq!(sink.pcm[10 * PER], synth_sample(0, 5 * PER as u64) as f32 / 32768.0);
    assert_eq!(sink.pcm[20 * PER - 1], synth_sample(0, 15 * PER as u64 - 1) as f32 / 32768.0);
    println!("editmap: reel=AX {r} frames={} seeks={}", rr.frames, rr.seeks);
}

#[test]
fn editmap_a_rate_edit_is_refused_and_an_edl_is_not_media() {
    assert!(matches!(Sources::from_media("AX", &editmap_file(0x2_0000), 25), Err(stria::nle::RenderError::Edit(EditError::Rate))));
    let edl_text = edl::write(&timeline(), "EDITMAP").unwrap();
    assert!(Sources::from_media("AX", edl_text.as_bytes(), 25).unwrap().is_none());
    // A file without an edit list is the whole source.
    let (tl, src) = Sources::from_media("AX", &synth_source(0, 50, 25), 25).unwrap().unwrap();
    assert_eq!(tl.tracks[0].clips, vec![Clip::new(SourceId(0), 0, 50, 0)]);
    assert_eq!(src.open_report(SourceId(0)).unwrap().to_string(), "open=full dts=stored edits=0 applied=1");
}

#[test]
fn editmap_the_player_reports_the_same_segment_boundaries() {
    let file = editmap_file(0x1_0000);
    let p = Player::open(file.clone(), Arc::new(ManualTime::new()), None, 60).unwrap();
    let got: Vec<_> = p.edit_segments().iter().map(|c| (c.at, c.src_in, c.src_out)).collect();
    assert_eq!(got, vec![(0, 1000 * MS, 1400 * MS), (400 * MS, 200 * MS, 600 * MS)]);
    // The editor's clips at 40 ms ticks are the same boundaries.
    let (tl, _) = Sources::from_media("AX", &file, 25).unwrap().unwrap();
    let ed: Vec<_> = tl.tracks[0].clips.iter().map(|c| (c.at * 40 * MS, c.src_in * 40 * MS, c.src_out * 40 * MS)).collect();
    assert_eq!(got, ed);
    // A file without an edit list maps nothing.
    assert!(Player::open(synth_source(0, 50, 25), Arc::new(ManualTime::new()), None, 60).unwrap().edit_segments().is_empty());
    println!("editmap: player segments={}", got.len());
}

// ----- NLE3E (LEDGER SR225): a transition follows its cut through an insert and renders at the new tick -----

/// V1 A[0,20)@0, B[0,20)@20 with a 9-tick dissolve; a 10-tick C inserted at 0 moves the cut (and the dissolve) to
/// 30, and tick 34 is transitions_blend's mid-dissolve frame (B at 4 at alpha 128 over A at 24) byte for byte.
#[test]
fn nle3e_a_transition_follows_an_insert_and_renders_there() {
    use timeline_core::{Mode, TransitionKind};
    let mut tl = Timeline::new(25);
    let ids: Vec<SourceId> = ["A", "B", "C"].iter().map(|r| tl.add_source(r, 50)).collect();
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(ids[0], 0, 20, 0), Clip::new(ids[1], 0, 20, 20)];
    let tl = tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    let tl = tl.place(0, Clip::new(ids[2], 5, 15, 0), Mode::Insert).unwrap();
    assert_eq!(tl.tracks[0].transitions.iter().map(|x| x.at).collect::<Vec<_>>(), vec![30]);
    let mut src = Sources::new(&tl);
    for (i, id) in ids.iter().enumerate() {
        src.add(*id, synth_source(i as u32 * 1000, 50, 25)).unwrap();
    }
    let mut sink = Collect::default();
    render(&tl, 34..35, &src, &mut sink).unwrap();
    let (a, b) = (TestPattern::render(64, 48, 24), TestPattern::render(64, 48, 1004));
    let model: Vec<u8> = a
        .chunks_exact(4)
        .zip(b.chunks_exact(4))
        .flat_map(|(o, p)| gneiss_pal::dsp::image::blend_nonpremult([p[0], p[1], p[2], 128], [o[0], o[1], o[2], o[3]]))
        .collect();
    assert_eq!((sink.frames.len(), sink.frames[0].0), (1, 34));
    assert_eq!(sink.frames[0].1, model);
    println!("nle3e: moved_at=30 frame34=blend");
}

// ---------------------------------------------------------------------------------------------------
// NLEPROBEHDRWIRE (LEDGER SR305): the colour reaches the editor's open (`OpenReport`, what `nle schedule` prints) and the
// Player (`Player::colour`) through `dsp::video::colour_of` passed to `fill_colour` beside `reorder_depth`.
// ---------------------------------------------------------------------------------------------------

use gneiss_pal::dsp::demux::colour::{Colour, Light, Mastering};
use gneiss_pal::dsp::video::colour_of;

/// [`AVCC_REORDER2`]'s SPS with a VUI video_signal_type: video_format 5, limited range, colour_description 1/1/1 (BT.709),
/// then the same bitstream_restriction (reorder 2, dpb 3): demux_core's seek_index
/// `sps_rbsp_vui(Some((2, 3)), 0, Some((1, 1, 1, false)))` in `avcc(..)`'s record (no emulation-prevention byte needed).
const AVCC_VUI709_REORDER2: [u8; 31] = [
    0x01, 0x4D, 0x00, 0x1E, 0xFF, 0xE1, 0x00, 0x10, 0x67, 0x4D, 0x00, 0x1E, 0xED, 0x88, 0xF4, 0xD4, 0x04, 0x04, 0x04, 0x1E,
    0x11, 0x08, 0xB2, 0x40, 0x01, 0x00, 0x04, 0x68, 0xCE, 0x38, 0x80,
];

/// BT.2020 PQ, limited range, ST 2086 mastering (1000 / 0.005 cd/m²) and content light levels 1000 / 400 (NLEPROBEHDR's).
fn bt2020_pq() -> Colour {
    Colour {
        primaries: 9,
        transfer: 16,
        matrix: 9,
        full_range: Some(false),
        mastering: Some(Mastering { primaries: [[35400, 14600], [8500, 39850], [6550, 2300]], white: [15635, 16450], max_lum: 10_000_000, min_lum: 50 }),
        light: Some(Light { max_cll: 1000, max_fall: 400 }),
    }
}

fn avc_vui709() -> MediaTrack {
    let mut t = avc_bframes();
    t.spec.config = AVCC_VUI709_REORDER2.to_vec();
    t
}

#[test]
fn nleprobehdrwire_editor_and_player_report_a_bt2020_pq_mp4() {
    let x = build::Mp4Extras { colour: vec![(1, bt2020_pq())], ..Default::default() };
    let file = synth_source_with(0, 50, 25, &x);
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), file.clone()).unwrap();
    src.add(SourceId(1), synth_source(0, 50, 25)).unwrap();
    let r = src.open_report(SourceId(0)).unwrap();
    assert_eq!(r.colour, Some(bt2020_pq()));
    // What `nle schedule` prints after `reel=<r> ` (tools/nle: `println!("reel={} {r}", ..)`).
    assert_eq!(r.to_string(), "open=full dts=stored edits=0 applied=first-only colour=9/16/9/limited mdcv clli");
    // A reel that states no colour prints the open line it printed before the wire.
    let plain = src.open_report(SourceId(1)).unwrap();
    assert_eq!((plain.colour, plain.to_string().contains("colour=")), (None, false), "{plain}");

    let p = Player::open(file, Arc::new(ManualTime::new()), None, 60).unwrap();
    assert_eq!(p.colour(), Some(&bt2020_pq()));
    let q = Player::open(synth_source(0, 50, 25), Arc::new(ManualTime::new()), None, 60).unwrap();
    assert_eq!(q.colour(), None);
    println!("nleprobehdrwire: reel=AX {r}");
}

#[test]
fn nleprobehdrwire_a_no_colr_h264_reel_falls_back_to_the_vui() {
    let bt709 = Colour { primaries: 1, transfer: 1, matrix: 1, full_range: Some(false), mastering: None, light: None };
    let mkv = build::mkv(&[avc_vui709()], &MkvOptions { webm: false, ..Default::default() });
    let mp4 = build::mp4(&[avc_vui709()], &build::Mp4Options::default());
    // The container wins: an MP4 whose colr says BT.2020 PQ keeps it over the SPS's BT.709.
    let pq_only = Colour { mastering: None, light: None, ..bt2020_pq() };
    let x = build::Mp4Extras { colour: vec![(1, pq_only)], ..Default::default() };
    let tagged = build::mp4_with(&[avc_vui709()], &build::Mp4Options::default(), &x);

    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), mkv.clone()).unwrap();
    src.add(SourceId(1), mp4.clone()).unwrap();
    src.add(SourceId(2), tagged.clone()).unwrap();
    let r = src.open_report(SourceId(0)).unwrap();
    assert_eq!(r.to_string(), "open=full dts=derived:2 edits=0 applied=first-only colour=1/1/1/limited", "{r:?}");
    let m = src.open_report(SourceId(1)).unwrap();
    assert!(m.to_string().ends_with(" colour=1/1/1/limited"), "{m}");
    assert_eq!(src.open_report(SourceId(2)).unwrap().colour, Some(pq_only));

    for (file, want) in [(mkv, bt709), (mp4, bt709), (tagged, pq_only)] {
        let p = Player::open(file, Arc::new(ManualTime::new()), None, 60).unwrap();
        assert_eq!(p.colour(), Some(&want));
    }
    // The dispatch itself reads the SPS VUI; the reorder depth beside it is unchanged by the colour description.
    let t = avc_vui709();
    let track = gneiss_pal::dsp::demux::Demuxer::open(build::mkv(&[t], &MkvOptions { webm: false, ..Default::default() })).unwrap().tracks()[0].clone();
    assert_eq!(colour_of(&track, &[]), Some(bt709));
    assert_eq!(reorder_depth(&track), Some(2));
    println!("nleprobehdrwire: vui {r}");
}

// COLOURONE (LEDGER SR328): the editor's render converts a reel's frames by the reel's colour. NLEPROBEHDR's synth reel is
// a test-pattern (RGBA) stream no matrix can show in, so the same BT.2020 PQ `colr` goes on an hvc1 reel of the HEIC
// fixture's PCM picture (64x48, a non-neutral chroma gradient).

fn colourone_render(file: Vec<u8>) -> Vec<u8> {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("P", 2);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 2, 0)];
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), file).unwrap();
    let mut sink = Collect::default();
    render(&tl, 0..2, &src, &mut sink).unwrap();
    assert_eq!(sink.frames.len(), 2);
    sink.frames.swap_remove(0).1
}

#[test]
fn colourone_editor_renders_a_bt2020_reel_with_the_2020_matrix() {
    use gneiss_pal::dsp::image::heic_kat::{access_unit, hvc1_track, pcm_hvcc, pcm_slice};
    let track = || hvc1_track(pcm_hvcc(), &access_unit(&pcm_slice()), 64, 48, 2);
    let x = build::Mp4Extras { colour: vec![(1, bt2020_pq())], ..Default::default() };
    let tagged = colourone_render(build::mp4_with(&[track()], &build::Mp4Options::default(), &x));
    let plain = colourone_render(build::mp4(&[track()], &build::Mp4Options::default()));
    let at = |rgba: &[u8], x: usize, y: usize| rgba[(y * 64 + x) * 4..][..4].to_vec();
    // (10, 10): Y 100 Cb 60 Cr 185 — BT.2020 limited (298, 430, 48, 167, 548) at >> 8 gives (194, 73, 0); BT.601 (189, 78, 0).
    // (20, 6): Y 158 Cb 73 Cr 184 — BT.2020 (255, 139, 48); BT.601 (255, 141, 54).
    assert_eq!((at(&tagged, 10, 10), at(&plain, 10, 10)), (vec![194, 73, 0, 255], vec![189, 78, 0, 255]));
    assert_eq!((at(&tagged, 20, 6), at(&plain, 20, 6)), (vec![255, 139, 48, 255], vec![255, 141, 54, 255]));
    println!("colourone: editor bt2020 px=194,73,0 bt601=189,78,0");
}

// NLE-STANDIN-OPEN (LEDGER SR353): a reel no decoder fits opens in the editor as the Player plays it — the labelled stand-in
// through `stria::decode_swap::open` — instead of the render failing on `RenderError::Decode`, and the timeline stays editable.

/// Rule: a `V_MPEG4/ISO/ASP` reel (Codec::Other, no core decodes it) opens with ` decode=stand-in` in its open report BEFORE any render,
/// renders every tick as the stand-in's labelled counter of that source frame, and a trim renders the trimmed frame.
#[test]
fn nle_standin_open_a_reel_no_decoder_fits_is_edited_on_stand_in_frames() {
    // Matroska states the frame size for any video codec (MP4 reads it only for the sample entries it maps), and
    // `V_MPEG4/ISO/ASP` (MPEG-4 Part 2) is mapped by no demux_core arm (Codec::Other) and decoded by no core.
    let mut t = build::test_pattern_track(1, 64, 48, 25, 10, 5);
    t.spec.codec_id = "V_MPEG4/ISO/ASP";
    let file = build::mkv(&[t], &MkvOptions::default());
    let (tl, src) = Sources::from_media("S", &file, 25).unwrap().unwrap();
    let report = src.open_report(SourceId(0)).unwrap().to_string();
    assert!(report.ends_with(" decode=stand-in"), "{report}");
    let mut sink = Collect::default();
    let r = render(&tl, 0..10, &src, &mut sink).unwrap();
    assert_eq!(r.frames, 10);
    assert_eq!(sink.frames.iter().map(|f| f.0).collect::<Vec<_>>(), (0..10).collect::<Vec<i64>>());
    for (i, (_, rgba)) in sink.frames.iter().enumerate() {
        assert_eq!(rgba, &TestPattern::render(64, 48, i as u32), "tick {i} is not the stand-in's frame {i}");
    }
    let trimmed = tl.trim_in(0, 0, 3).unwrap();
    let mut sink = Collect::default();
    render(&trimmed, 3..5, &src, &mut sink).unwrap();
    assert_eq!(sink.frames[0], (3, TestPattern::render(64, 48, 3)));
    println!("nle-standin-open: {report} frames={}", r.frames);
}

/// SWAPBACKNLECACHE (LEDGER SR388): a reel's runs reuse ONE held decoder (each run's close parks it in the reel's `Media`, the
/// next open resets it, the Player's seek). Rule: ticks rendered one at a time out of order (a preview scrub: each a run opened
/// on the held, reset decoder) draw exactly the whole render's frames at those ticks.
#[test]
fn swapbacknlecache_scrubbed_runs_draw_the_whole_render() {
    let tl = timeline();
    let mut src = Sources::new(&tl);
    for (i, b) in BASE.iter().enumerate() {
        src.add(SourceId(i as u32), synth_source(*b, 50, 25)).unwrap();
    }
    let mut whole = Collect::default();
    render(&tl, 0..35, &src, &mut whole).unwrap();
    for t in [30i64, 5, 17, 12, 30, 5, 0, 34] {
        let mut one = Collect::default();
        render(&tl, t..t + 1, &src, &mut one).unwrap();
        assert_eq!(one.frames, [whole.frames[t as usize].clone()], "tick {t}");
    }
    println!("swapbacknlecache: scrub 8 ticks = whole");
}

// NLESIZESWITCH (LEDGER SR384): the editor's run across a mid-stream size switch. SR379's two-size AV1 reel (kodim23's item,
// 768x512, for samples 0-1, kids_720p's, 1280x720, a new coded video sequence, for 2-3; the track declares 768x512) was
// refused `source 0 frame 1280x720 is not the project size`; now the run letterboxes each switched frame into the reel's
// first size through the editor's ONE fit (`timeline_core::view::Canvas::blit_fit`), says so once, and the host export
// encodes every frame at that size. The pictures are av1_core's sha256-pinned public vectors (SKIP offline).
#[path = "../../../unaos/libs/media/av1_core/tests/common/mod.rs"]
mod av1_vectors;

/// The run's log lines, captured per thread: tests/common's `log_lines` (NLE6-UTP1 SR729; tests/media.rs's HEVCPAL-SWAP shape).
use common::log_lines as nlesizeswitch_lines;

/// SR379's fixture (tests/media.rs `av1inbandsize_reel`): one av01 track declared 768x512, 4 key samples of 40 ms.
fn nlesizeswitch_reel() -> Option<Vec<u8>> {
    use gneiss_pal::dsp::demux::build::{self, Mp4Options};
    let small = av1_vectors::avif_item(&av1_vectors::fetch("kodim23_yuv420_8bpc")?).unwrap();
    let big = av1_vectors::avif_item(&av1_vectors::fetch("kids_720p")?).unwrap();
    assert_eq!((small.ispe, big.ispe), (Some((768, 512)), Some((1280, 720))));
    let mut spec = build::TrackSpec::test_pattern(1, 768, 512, 25);
    spec.fourcc = *b"av01";
    spec.config_box = Some(*b"av1C");
    spec.codec_id = "V_AV1";
    spec.config = small.av1c.clone().unwrap()[..4].to_vec();
    spec.timescale = 1000;
    let samples = (0..4).map(|i| build::SampleSpec { data: if i < 2 { small.data.clone() } else { big.data.clone() }, dts: i * 40, pts: i * 40, duration: 40, keyframe: true }).collect();
    Some(build::mp4_with(&[build::MediaTrack { spec, samples }], &Mp4Options::default(), &build::Mp4Extras::default()))
}

#[derive(Default)]
struct NleSizeSwitchSink {
    frames: Vec<(u32, u32, Vec<u8>)>,
}
impl RenderSink for NleSizeSwitchSink {
    fn frame(&mut self, _out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.frames.push((w, h, rgba.to_vec()));
    }
    fn pcm(&mut self, _out_t: i64, _rate: u32, _ch: u16, _s: &[f32]) {}
}

#[test]
fn nlesizeswitch_two_size_reel_runs_and_exports_at_the_first_size() {
    use gneiss_pal::dsp::demux::Demuxer;
    use gneiss_pal::dsp::video::{chroma_of, decoder_for};
    use timeline_core::view::{Canvas, FIELD, Order, Still};
    let _ = nlesizeswitch_lines("");
    let Some(file) = nlesizeswitch_reel() else { return };
    let (tl, src) = Sources::from_media("two", &file, 25).unwrap().expect("an MP4");

    // The run: every frame at the reel's first size.
    let mut sink = NleSizeSwitchSink::default();
    let r = render(&tl, 0..4, &src, &mut sink).unwrap();
    assert_eq!((r.width, r.height, r.frames), (768, 512, 4));
    assert!(sink.frames.iter().all(|(w, h, px)| (*w, *h, px.len()) == (768, 512, 768 * 512 * 4)), "one size reaches the sink");

    // The expected pictures: the decoder's own frames converted by the reel's colour, the switched ones fitted by Canvas::blit_fit.
    let colour = src.open_report(SourceId(0)).and_then(|o| o.colour);
    let mut d = Demuxer::open(file.clone()).unwrap();
    let track = d.tracks()[0].clone();
    let mut dec = decoder_for(&track).unwrap();
    let mut decoded = Vec::new();
    while let Some(p) = d.next_packet() {
        decoded.extend(dec.decode(&p).unwrap());
    }
    decoded.extend(dec.flush());
    assert_eq!(decoded.iter().map(|f| (f.width, f.height)).collect::<Vec<_>>(), vec![(768, 512), (768, 512), (1280, 720), (1280, 720)]);
    for (i, f) in decoded.iter().enumerate() {
        let native = f.to_rgba_colour(colour.as_ref(), chroma_of(&track));
        let want = if i < 2 {
            native
        } else {
            let mut c = Canvas::new(768, 512, Order::Rgba);
            c.rect(0, 0, 768, 512, FIELD);
            c.blit_fit(&Still { width: 1280, height: 720, rgba: native }, 0, 0, 768, 512);
            c.px
        };
        assert!(sink.frames[i].2 == want, "frame {i}: the run's picture is the reel's conversion (fitted when switched)");
    }
    // 1280x720 into 768x512 keeps its aspect: 768x432 at y 40, black bars above and below.
    let px = |i: usize, x: usize, y: usize| sink.frames[i].2[(y * 768 + x) * 4..(y * 768 + x) * 4 + 4].to_vec();
    assert_eq!((px(2, 384, 0), px(2, 384, 39), px(2, 384, 472), px(2, 384, 511)), (FIELD.to_vec(), FIELD.to_vec(), FIELD.to_vec(), FIELD.to_vec()));
    let lines = nlesizeswitch_lines("nle size switch");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("reel=0 1280x720->768x512 scaled"), "{}", lines[0]);

    // The host export: the encoder sees the first size only.
    use stria::nle_export::{AudioOut, H264Encoder, export};
    let dir = common::fresh_dir("nle", "nlesizeswitch"); // STRIA-TEST-TMPDIR-REST (SR739): a per-process subdir, created empty
    let rep = export(&tl, 0..4, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::None).unwrap();
    assert_eq!(rep.frames, 4);
    let out = Demuxer::open(std::fs::read(dir.join("video.mp4")).unwrap()).unwrap();
    let vt = out.tracks()[0].clone();
    assert_eq!((vt.width, vt.height, vt.sample_count), (768, 512, 4));
    let mut dec = decoder_for(&vt).unwrap();
    let mut got = Vec::new();
    for s in out.track_samples(0).copied().collect::<Vec<_>>() {
        got.extend(dec.decode(&out.packet_at(&s)).unwrap());
    }
    got.extend(dec.flush());
    assert_eq!(got.iter().map(|f| (f.width, f.height)).collect::<Vec<_>>(), vec![(768, 512); 4]);
    let lines = nlesizeswitch_lines("nle size switch");
    assert_eq!(lines.len(), 2, "the export's own run says it once more: {lines:?}");
    println!("nlesizeswitch: {} ; run 768x512 x4, export avc1 768x512 x4", lines[0]);
}

// ── NLESIZEPOLICY (LEDGER SR394): SR384's two-size reel under each size policy (handlers.md §5 NLEPROBE-HDR's NLE-SIZE-POLICY) ──
// The reel's policy is an EDL property (`* UNA SIZE`); Letterbox is SR384's run above, unchanged. Fill and Stretch fit the
// 1280x720 frames into the reel's 768x512 through `Canvas::blit_policy`, pinned here against a hand nearest loop over the
// decoder's own conversion; Adopt hands them on at 1280x720 and the H.264 export refuses by the encoder's own name.

/// The decoder's own frames of the SR379 reel, converted by its colour (as `src_rgba` does).
fn nlesizepolicy_native(file: &[u8], src: &Sources) -> Vec<(u32, u32, Vec<u8>)> {
    use gneiss_pal::dsp::demux::Demuxer;
    use gneiss_pal::dsp::video::{chroma_of, decoder_for};
    let colour = src.open_report(SourceId(0)).and_then(|o| o.colour);
    let mut d = Demuxer::open(file.to_vec()).unwrap();
    let track = d.tracks()[0].clone();
    let mut dec = decoder_for(&track).unwrap();
    let mut out = Vec::new();
    while let Some(p) = d.next_packet() {
        out.extend(dec.decode(&p).unwrap());
    }
    out.extend(dec.flush());
    out.iter().map(|f| (f.width, f.height, f.to_rgba_colour(colour.as_ref(), chroma_of(&track)))).collect()
}

/// A hand nearest sample: the 768x512 picture whose pixel (x, y) is the 1280x720 `native`'s
/// (`sx0 + x * sw / 768`, `y * 720 / 512`) — the source rect `sw` wide from column `sx0`.
fn nlesizepolicy_hand(native: &[u8], sx0: usize, sw: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(768 * 512 * 4);
    for y in 0..512 {
        for x in 0..768 {
            let si = ((y * 720 / 512) * 1280 + sx0 + x * sw / 768) * 4;
            out.extend_from_slice(&native[si..si + 4]);
        }
    }
    out
}

#[test]
fn nlesizepolicy_two_size_reel_under_each_policy() {
    use timeline_core::SizePolicy;
    let _ = nlesizeswitch_lines("");
    let Some(file) = nlesizeswitch_reel() else { return };
    let (tl, src) = Sources::from_media("two", &file, 25).unwrap().expect("an MP4");
    let native = nlesizepolicy_native(&file, &src);
    assert_eq!(native.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(), vec![(768, 512), (768, 512), (1280, 720), (1280, 720)]);
    let px = |p: &[u8], w: usize, x: usize, y: usize| p[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec();

    for (fit, sx0, sw) in [(SizePolicy::Fill, 100, 1080), (SizePolicy::Stretch, 0, 1280)] {
        // The policy rides the EDL: written, read back, and the run takes the read-back timeline.
        let set = tl.set_size_policy(SourceId(0), fit).unwrap();
        let text = edl::write(&set, "TWO").unwrap();
        assert!(text.contains(&format!("* UNA SIZE {} {}\n", set.sources[0].reel, fit.name())), "{text}");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back.sources[0].size_policy, fit);
        let mut sink = NleSizeSwitchSink::default();
        let r = render(&back, 0..4, &src, &mut sink).unwrap();
        assert_eq!((r.width, r.height, r.frames), (768, 512, 4));
        assert!(sink.frames.iter().all(|(w, h, p)| (*w, *h, p.len()) == (768, 512, 768 * 512 * 4)), "{fit:?}: one size reaches the sink");
        assert!(sink.frames[0].2 == native[0].2 && sink.frames[1].2 == native[1].2, "{fit:?}: first-size frames pass as decoded");
        for i in 2..4 {
            assert!(sink.frames[i].2 == nlesizepolicy_hand(&native[i].2, sx0, sw), "{fit:?} frame {i}: the hand nearest sample of the placed rect");
        }
        // Named pins: the corners map to the placed source rect's corners (no bars: every pixel is the picture's).
        let (f, n) = (&sink.frames[2].2, &native[2].2);
        assert_eq!(px(f, 768, 0, 0), px(n, 1280, sx0, 0));
        assert_eq!(px(f, 768, 767, 511), px(n, 1280, sx0 + 767 * sw / 768, 718));
        assert_eq!(px(f, 768, 384, 256), px(n, 1280, sx0 + 384 * sw / 768, 360));
        let lines = nlesizeswitch_lines(&format!("fit={}", fit.name()));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains(&format!("nle size switch reel=0 1280x720->768x512 scaled fit={}", fit.name())), "{}", lines[0]);
    }
    let fill = tl.set_size_policy(SourceId(0), SizePolicy::Fill).unwrap();
    let mut a = NleSizeSwitchSink::default();
    render(&fill, 0..4, &src, &mut a).unwrap();
    let st = tl.set_size_policy(SourceId(0), SizePolicy::Stretch).unwrap();
    let mut b = NleSizeSwitchSink::default();
    render(&st, 0..4, &src, &mut b).unwrap();
    assert!(a.frames[2].2 != b.frames[2].2, "Fill crops, Stretch squeezes: two pictures");

    // Adopt: the run hands the switched frames on at their own size, said once; the H.264 export refuses by the encoder's name.
    let adopt = tl.set_size_policy(SourceId(0), SizePolicy::Adopt).unwrap();
    let mut sink = NleSizeSwitchSink::default();
    let r = render(&adopt, 0..4, &src, &mut sink).unwrap();
    assert_eq!((r.width, r.height, r.frames), (768, 512, 4), "the report keeps the project's size");
    assert_eq!(sink.frames.iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(), vec![(768, 512), (768, 512), (1280, 720), (1280, 720)]);
    for (i, f) in sink.frames.iter().enumerate() {
        assert!(f.2 == native[i].2, "adopt frame {i}: the decoder's own picture");
    }
    let lines = nlesizeswitch_lines("adopted");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("nle size switch reel=0 1280x720 adopted"), "{}", lines[0]);
    use stria::nle_export::{AudioOut, ExportError, H264Encoder, export};
    let dir = common::fresh_dir("nle", "nlesizepolicy"); // STRIA-TEST-TMPDIR-REST (SR739): a per-process subdir, created empty
    let e = export(&adopt, 0..4, &src, &dir, Box::new(H264Encoder::new(26, 10)), AudioOut::None).unwrap_err();
    assert!(matches!(e, ExportError::H264(h264enc_core::Error::FrameSize)), "{e}");
    println!("nlesizepolicy: fill/stretch 768x512 x4 pinned, adopt 1280x720 frames 2-3, export refused: {e}");
}

// ── NLESIZEPOLICYUI (LEDGER SR402): the reel's size policy chosen from the editor (handlers.md §5 NLEPROBE-HDR) ──────────
// The `size` words of timeline_core's ONE verb dispatch (`EditorState::verb`, both faces), the EDL's `* UNA SIZE` round
// trip through the ONE writer, the refusals by name, and the host face's Size button (a 4-way cycle) and label token.

use stria::nle_face::{EditorState, Face, PixelOrder, VERBS, synth_fixture};
use timeline_core::SizePolicy;

/// The labels the ONE painter draws (`timeline_core::view::Text`), recorded.
struct NlesizepolicyuiLabels(Vec<String>);
impl timeline_core::view::Text for NlesizepolicyuiLabels {
    fn text(&mut self, _: &mut timeline_core::view::Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
        self.0.push(s.to_string());
    }
}

fn nlesizepolicyui_labels(st: &EditorState) -> Vec<String> {
    let mut rec = NlesizepolicyuiLabels(Vec::new());
    timeline_core::view::paint(st, 320, 160, timeline_core::view::Order::Rgba, Some(&mut rec), None);
    rec.0
}

#[test]
fn nlesizepolicyui_size_verb_sets_the_reels_policy_and_the_edl_round_trips_it() {
    let (tl0, _) = synth_fixture();
    let b = tl0.source_by_reel("B").unwrap().id;
    let mut st = EditorState::new(tl0.clone());
    assert_eq!(st.verb("size B fill"), Some(Ok(())));
    assert_eq!(st.timeline, tl0.set_size_policy(b, SizePolicy::Fill).unwrap());
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.verb("size B fill"), Some(Ok(())), "the same policy again");
    assert_eq!(st.undo_depth(), 1, "commits nothing");
    let text = edl::write(&st.timeline, "SIZE").unwrap();
    assert!(text.contains("* UNA SIZE B fill\n"), "{text}");
    assert!(!text.contains("* UNA SIZE A"), "a Letterbox reel writes no line: {text}");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back.source_by_reel("B").unwrap().size_policy, SizePolicy::Fill);
    assert_eq!(back.source_by_reel("A").unwrap().size_policy, SizePolicy::Letterbox);
    assert_eq!(st.verb("size A ADOPT"), Some(Ok(())), "the policy word ignores ASCII case");
    assert_eq!(st.timeline.source_by_reel("A").unwrap().size_policy, SizePolicy::Adopt);
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl0, "undo restores Letterbox");
    assert_eq!(edl::write(&st.timeline, "SIZE").unwrap(), edl::write(&tl0, "SIZE").unwrap());
}

#[test]
fn nlesizepolicyui_refuses_an_unknown_reel_and_an_unknown_policy_by_name() {
    let (tl0, _) = synth_fixture();
    let mut st = EditorState::new(tl0.clone());
    assert_eq!(st.verb("size Q fill"), Some(Err(EditError::NoSource)));
    assert_eq!(st.verb("size Q huge"), Some(Err(EditError::NoSource)));
    assert_eq!(st.verb("size A huge"), Some(Err(EditError::Policy)));
    assert_eq!(st.verb("size A"), Some(Err(EditError::Policy)));
    assert_eq!(st.verb("size A fill extra"), Some(Err(EditError::Policy)));
    assert_eq!(st.verb("size"), Some(Err(EditError::NoClip)), "a bare size cycles the selected clip's reel");
    assert_eq!(st.verb("sizes"), None, "not a size verb");
    assert_eq!(st.timeline, tl0);
    assert_eq!(st.undo_depth(), 0);
    assert_eq!(EditError::Policy.to_string(), "no such size policy (letterbox, fill, stretch, adopt)");
    assert_eq!(EditError::NoSource.to_string(), "no such source");
    assert_eq!(SizePolicy::ALL.map(|p| p.next()), [SizePolicy::Fill, SizePolicy::Stretch, SizePolicy::Adopt, SizePolicy::Letterbox]);
}

#[test]
fn nlesizepolicyui_face_size_button_cycles_through_the_verb() {
    assert!(VERBS.contains(&"size"));
    let (tl0, src) = synth_fixture();
    let b = tl0.source_by_reel("B").unwrap().id;
    let mut face = Face::new(EditorState::new(tl0.clone()), src, (320, 160), PixelOrder::Rgba, false);
    assert!(face.verb("size"));
    assert_eq!(face.last_error.take().as_deref(), Some("size: no such clip"));
    assert_eq!(face.state.timeline, tl0);
    face.state.select(0, 1).unwrap();
    let labels = nlesizepolicyui_labels(&face.state);
    assert!(labels.iter().any(|s| s == "B") && !labels.iter().any(|s| s.starts_with("B ")), "{labels:?}");
    let mut want = tl0.clone();
    for p in [SizePolicy::Fill, SizePolicy::Stretch, SizePolicy::Adopt, SizePolicy::Letterbox] {
        assert!(face.verb("size"));
        assert_eq!(face.last_error.take(), None);
        want = want.set_size_policy(b, p).unwrap();
        assert_eq!(face.state.timeline, want, "{p:?}");
        let labels = nlesizepolicyui_labels(&face.state);
        let token = if p == SizePolicy::Letterbox { "B".to_string() } else { format!("B {}", p.name()) };
        assert!(labels.contains(&token), "{p:?}: {labels:?}");
        assert!(labels.iter().any(|s| s == "A"), "reel A's label untouched: {labels:?}");
    }
    assert_eq!(face.state.undo_depth(), 4);
    assert!(face.verb("size B huge"));
    assert_eq!(face.last_error.take().as_deref(), Some("size B huge: no such size policy (letterbox, fill, stretch, adopt)"));
}

// ── ADOPTPNG (LEDGER SR405): the PNG sequence honours Adopt (handlers.md §5 NLEPROBE-HDR's ADOPT-PNG) ─────────────────────
// SR394's two-size reel through `nle_export::export_png`: under Adopt the files are frames of two sizes, read back by
// pixel_core's header reader and, independently, by the PNG decoder (lossless: the decoder's own picture); under Letterbox,
// Fill and Stretch one size. A directory that cannot be made is refused naming it.

#[test]
fn adoptpng_two_size_reel_exports_png_frames_at_their_own_size() {
    use gneiss_pal::dsp::image::{decode_png, facts_of};
    use stria::nle_export::{AudioOut, Container, export_png};
    let _ = nlesizeswitch_lines("");
    let Some(file) = nlesizeswitch_reel() else { return };
    let (tl, src) = Sources::from_media("two", &file, 25).unwrap().expect("an MP4");
    let native = nlesizepolicy_native(&file, &src);
    let root = common::scratch_dir("nle", "adoptpng"); // STRIA-TEST-TMPDIR-REST (SR739): a per-process subdir, removed, not created

    let adopt = tl.set_size_policy(SourceId(0), SizePolicy::Adopt).unwrap();
    let dir = root.join("adopt");
    let (r, frames) = export_png(&adopt, 0..4, &src, &dir, AudioOut::None, Container::Mp4).unwrap();
    assert_eq!((r.frames, r.files), (4, 4));
    assert_eq!(frames.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>(), vec![(768, 512), (768, 512), (1280, 720), (1280, 720)]);
    for (i, (path, w, h)) in frames.iter().enumerate() {
        assert_eq!(*path, dir.join(format!("{i:06}.png")));
        let bytes = std::fs::read(path).unwrap();
        let f = facts_of(&bytes).expect("a PNG header");
        assert_eq!((f.width, f.height), (*w, *h), "frame {i}: the header");
        let img = decode_png(&bytes).unwrap();
        assert_eq!((img.width, img.height), (*w, *h), "frame {i}: the decoded picture");
        assert!(img.rgba == native[i].2, "adopt frame {i}: the decoder's own picture, lossless");
    }
    let mut sizes: Vec<(u32, u32)> = frames.iter().map(|f| (f.1, f.2)).collect();
    sizes.dedup();
    assert_eq!(sizes.len(), 2, "two sizes under Adopt");
    let lines = nlesizeswitch_lines("adopted");
    assert_eq!(lines.len(), 1, "{lines:?}");

    for p in [SizePolicy::Letterbox, SizePolicy::Fill, SizePolicy::Stretch] {
        let set = tl.set_size_policy(SourceId(0), p).unwrap();
        let dir = root.join(p.name());
        let (r, frames) = export_png(&set, 0..4, &src, &dir, AudioOut::None, Container::Mp4).unwrap();
        assert_eq!(r.frames, 4, "{p:?}");
        assert!(frames.iter().all(|f| (f.1, f.2) == (768, 512)), "{p:?}: one size");
        for (path, _, _) in &frames {
            let img = decode_png(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!((img.width, img.height), (768, 512), "{p:?}: {}", path.display());
        }
    }

    // Kept for the tool's run: the reel and its Adopt EDL (`nle export <edl> --src <reel>=two.mp4 --out <dir> --png`).
    std::fs::write(root.join("two.mp4"), &file).unwrap();
    std::fs::write(root.join("two.edl"), edl::write(&adopt, "TWO").unwrap()).unwrap();
    println!("adoptpng: adopt 768x512 x2 + 1280x720 x2 (sizes=2), letterbox/fill/stretch 768x512 x4; reel={} kept in {}", adopt.sources[0].reel, root.display());
}

#[test]
fn adoptpng_refused_dir_by_name() {
    use stria::nle_export::{AudioOut, Container, ExportError, export_png};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 4);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 4, 0)];
    let mut src = Sources::new(&tl);
    src.add(a, synth_source(0, 4, 25)).unwrap();
    // A path under a regular file: no directory can be made there, root or not (a mode bit would not stop root).
    let root = common::fresh_dir("nle", "adoptpng-refused"); // STRIA-TEST-TMPDIR-REST (SR739): a per-process subdir, created empty
    let file = root.join("plain");
    std::fs::write(&file, b"not a directory").unwrap();
    let dir = file.join("frames");
    let e = export_png(&tl, 0..4, &src, &dir, AudioOut::None, Container::Mp4).unwrap_err();
    assert!(matches!(e, ExportError::Io(_)), "{e}");
    let text = e.to_string();
    assert!(text.starts_with(&format!("io: {}: ", dir.display())), "the refusal names the directory: {text}");
    assert_eq!(std::fs::read(&file).unwrap(), b"not a directory", "nothing written");
    println!("adoptpng: refused {text}");
}

// ── NLEHOSTSAVE (LEDGER SR677): the host face saves through timeline_core's ONE writer (handlers.md §5 NLEPROBE-HDR) ──────
// `save` (verb, button, Ctrl+s / Meta+s) writes `edl::write(timeline, <file stem>)` to the path the face was opened from;
// `dirty()` is the timeline differing from the one opened / saved; no path is a refusal by name.

fn nlehostsave_dir(name: &str) -> std::path::PathBuf {
    common::fresh_dir("nlehostsave", name) // STRIA-TEST-TMPDIR (SR729): a per-process subdir
}

#[test]
fn nlehostsave_round_trip_through_the_one_writer() {
    let (tl0, src) = synth_fixture();
    let path = nlehostsave_dir("round").join("cut.edl");
    std::fs::write(&path, edl::write(&tl0, "cut").unwrap()).unwrap();
    let opened = edl::parse(&std::fs::read_to_string(&path).unwrap(), 25).unwrap();
    assert_eq!(opened, tl0, "the fixture round-trips before any edit");
    let mut face = Face::new(EditorState::new(opened), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    assert_eq!(face.doc_path(), Some(path.as_path()));
    assert!(!face.dirty(), "clean at open");
    face.state.select_at(0, 12).unwrap();
    face.state.seek(15);
    assert!(face.verb("split"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert_eq!(face.state.timeline, tl0.split(0, 15).unwrap());
    assert!(face.dirty(), "dirty after split");
    assert!(face.verb("save"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(!face.dirty(), "clean after save");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("TITLE: cut\n"), "titled by the file stem: {text}");
    assert_eq!(text, edl::write(&face.state.timeline, "cut").unwrap());
    assert_eq!(edl::parse(&text, 25).unwrap(), face.state.timeline);
    assert!(face.verb("undo"));
    assert!(face.dirty(), "an undo past the save is dirty");
    assert!(face.verb("redo"));
    assert!(!face.dirty(), "back at the saved timeline reads clean");
    println!("nlehostsave: saved {} bytes to {}", text.len(), path.display());
}

#[test]
fn nlehostsave_refuses_without_a_document_path() {
    let (tl0, src) = synth_fixture();
    let mut face = Face::new(EditorState::new(tl0.clone()), src, (320, 160), PixelOrder::Rgba, false);
    assert!(VERBS.contains(&"save"));
    assert!(face.doc_path().is_none());
    assert!(face.verb("save"), "a verb the face takes");
    assert_eq!(face.last_error.take().as_deref(), Some("save: no document path"));
    assert_eq!(face.state.timeline, tl0);
    assert_eq!(face.save(), Err("no document path".to_string()));
}

#[test]
fn nlehostsave_ctrl_s_and_meta_s_save() {
    let (tl0, src) = synth_fixture();
    let dir = nlehostsave_dir("keys");
    for chord in ["Ctrl+s", "Meta+s"] {
        let path = dir.join(format!("{}.edl", chord.replace('+', "-")));
        let (_, src2) = synth_fixture();
        let mut face = Face::new(EditorState::new(tl0.clone()), src2, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
        face.state.select_at(0, 12).unwrap();
        face.state.seek(15);
        assert!(face.verb("split"));
        assert!(face.dirty());
        assert!(face.on(&bandy::SMessage::BrowserKey(chord.to_string())), "{chord}");
        assert!(face.last_error.is_none(), "{chord}: {:?}", face.last_error);
        assert!(!face.dirty(), "{chord} saved");
        assert_eq!(edl::parse(&std::fs::read_to_string(&path).unwrap(), 25).unwrap(), face.state.timeline);
    }
    drop(src);
}

/// NLEXFADEPOWER (SR678): an audio-only crossfade (no video transition) A[0,20)@0 -> B[0,20)@20 over 8 ticks. Around its
/// midpoint (samples `24 PER +- 96`) the rendered power under EqualPower is twice the Linear one (the weights sin(pi/4)
/// against 1/2, both sources at their own level), within 1%; the per-tick equal-power runs CONTINUE their decoders (the
/// same seeks as the linear span); and the explicit linear crossfade renders sample for sample as the one a video
/// dissolve implies (NLE3b).
#[test]
fn nlexfadepower_equal_power_doubles_the_midpoint_power() {
    use timeline_core::{Curve, TransitionKind};
    let base = |video: bool| {
        let mut tl = Timeline::new(25);
        let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
        if video {
            tl.add_track(Kind::Video);
        }
        let ti = tl.add_track(Kind::Audio);
        tl.tracks[ti].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        if video {
            tl.tracks[0].clips = tl.tracks[ti].clips.clone();
        }
        tl
    };
    let run = |tl: &Timeline| {
        let mut src = Sources::new(tl);
        for (i, b) in BASE.iter().enumerate() {
            src.add(SourceId(i as u32), synth_source(*b, 50, 25)).unwrap();
        }
        let mut sink = Collect::default();
        let r = render(tl, 0..40, &src, &mut sink).unwrap();
        assert_eq!(sink.pcm.len(), 40 * PER);
        (r.seeks, sink.pcm.iter().map(|x| (*x * 32768.0).round() as i64).collect::<Vec<i64>>())
    };
    let (eq_seeks, eq) = run(&base(false).add_audio_xfade(0, 20, 8, Curve::EqualPower).unwrap());
    let (lin_seeks, lin) = run(&base(false).add_audio_xfade(0, 20, 8, Curve::Linear).unwrap());
    let mid = 24 * PER;
    let power = |s: &[i64]| s[mid - 96..mid + 96].iter().map(|&x| (x * x) as f64).sum::<f64>();
    let ratio = power(&eq) / power(&lin);
    assert!((ratio - 2.0).abs() <= 0.02, "equal-power / linear midpoint power {ratio}");
    // A, A's handle (the under layer's own seek), B: the per-tick runs reopen nothing
    assert_eq!((eq_seeks, lin_seeks), (3, 3));
    // outside the span the two curves are the same cut
    assert_eq!((&eq[..20 * PER], &eq[28 * PER..]), (&lin[..20 * PER], &lin[28 * PER..]));
    // the explicit linear crossfade is the derived one's sound
    let (_, derived) = run(&base(true).add_transition(0, 20, TransitionKind::Dissolve, 8).unwrap());
    assert_eq!(derived, lin);
    println!("nlexfadepower: midpoint power eq/lin={ratio:.4} seeks={eq_seeks}");
}

// ── NLERAWEXPORT (LEDGER SR689): the raw planar exports on SR394's two-size reel (handlers.md §5 NLEPROBE-HDR's RAW-EXPORT) ──
// `video.json` states ONE size, so under Adopt both raw planar forms refuse the second size by the converter crate's own
// name, as the H.264 export does; under Letterbox the y4m stream's header states the reel's first size at 25 fps.

#[test]
fn nlerawexport_adopt_reel_refused_raw_planar() {
    use stria::nle_export::{AudioOut, ExportError, I420Raw, VideoEncoder, Y4m, export};
    use timeline_core::SizePolicy;
    let _ = nlesizeswitch_lines("");
    let Some(file) = nlesizeswitch_reel() else { return };
    let (tl, src) = Sources::from_media("two", &file, 25).unwrap().expect("an MP4");
    let root = common::scratch_dir("nle", "nlerawexport"); // STRIA-TEST-TMPDIR-REST (SR739): a per-process subdir, removed, not created

    let adopt = tl.set_size_policy(SourceId(0), SizePolicy::Adopt).unwrap();
    let encs: [(&str, Box<dyn VideoEncoder>); 2] = [("i420", Box::new(I420Raw::default())), ("y4m", Box::new(Y4m::new(25, 1)))];
    for (name, enc) in encs {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let e = export(&adopt, 0..4, &src, &dir, enc, AudioOut::None).unwrap_err();
        assert!(matches!(e, ExportError::H264(h264enc_core::Error::FrameSize)), "{name}: {e}");
        assert!(e.to_string().contains("frame does not match"), "{name}: {e}");
    }

    let letterbox = tl.set_size_policy(SourceId(0), SizePolicy::Letterbox).unwrap();
    let dir = root.join("letterbox");
    std::fs::create_dir_all(&dir).unwrap();
    let enc = Y4m::new(letterbox.tb.den as u32, letterbox.tb.num as u32);
    let r = export(&letterbox, 0..4, &src, &dir, Box::new(enc), AudioOut::None).unwrap();
    assert_eq!(r.frames, 4);
    let y4m = std::fs::read(dir.join("video.y4m")).unwrap();
    let head: &[u8] = b"YUV4MPEG2 W768 H512 F25:1 Ip A1:1 C420jpeg\n";
    assert!(y4m.starts_with(head), "{:?}", String::from_utf8_lossy(&y4m[..y4m.len().min(64)]));
    let per = 768 * 512 * 3 / 2;
    assert_eq!(y4m.len(), head.len() + 4 * (6 + per));
    for i in 0..4 {
        let at = head.len() + i * (6 + per);
        assert_eq!(&y4m[at..at + 6], b"FRAME\n", "frame {i}: the FRAME marker");
    }
    println!("nlerawexport: adopt refused i420 + y4m (frame does not match); letterbox y4m 768x512 F25:1 x4 in {}", root.display());
}

// ---- NLE3ETRIMSTRETCH (LEDGER SR692): the face's drag-trim on a transitioned cut stretches the transition (named tail block) ----

#[test]
fn nle3etrimstretch_face_drag_trim_shrinks_the_dissolve() {
    use bandy::SMessage;
    use timeline_core::TransitionKind;
    let (tl, src) = synth_fixture();
    let tl0 = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let mut face = Face::new(EditorState::new(tl0.clone()), src, (320, 160), PixelOrder::Rgba, false);
    face.state.select(0, 1).unwrap();
    // B[0,10)@10 on V1: its out handle 156..160 on row 0 (y 80..120) at zoom 8; drag it 7 ticks back (x 158 -> 102)
    let btn = |down, x| SMessage::BrowserButton { down, x, y: 100.0, mods: 0, surface: 0 };
    face.on(&btn(true, 158.0));
    face.on(&SMessage::BrowserMouseMove(102.0, 100.0, 0));
    face.on(&btn(false, 102.0));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    // B is 3 ticks, shorter than the 4-tick dissolve: the dissolve shrinks to 3 (was refused, Handle), A1's crossfade with it
    let tl = &face.state.timeline;
    assert_eq!(*tl, tl0.trim_out(0, 1, 3).unwrap());
    assert_eq!((tl.tracks[0].clips[1].len(), tl.tracks[0].transitions[0].at, tl.tracks[0].transitions[0].dur), (3, 10, 3));
    assert_eq!(tl.audio_crossfade(1, 1).map(|x| (x.at, x.dur)), Some((10, 3)));
}

// ---- NLEFACEEXPORT (LEDGER SR694): the editor face's export verb, its progress seam, busy, Esc and the band (named tail block) ----

fn nlefaceexport_dir(name: &str) -> std::path::PathBuf {
    common::scratch_dir("nlefaceexport", name) // STRIA-TEST-TMPDIR (SR729): a per-process subdir, not created
}

fn nlefaceexport_face(tl: Timeline, src: Sources) -> Face {
    Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false)
}

/// Wait (bounded) until the paused job's reading is `want`.
fn nlefaceexport_until(face: &Face, want: (u64, u64)) {
    let t0 = std::time::Instant::now();
    while face.export_progress() != Some(want) {
        assert!(t0.elapsed() < std::time::Duration::from_secs(60), "reading {:?}, want {want:?}", face.export_progress());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn nlefaceexport_png_completes_with_its_message() {
    let dir = nlefaceexport_dir("png");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.exporting());
    assert!(face.wait_export());
    assert!(!face.exporting() && face.export_progress().is_none());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + wav -> {}", dir.display())), "{line}"); // NLE5DEXPORTMESSAGEAUDIO (SR756): the words moved the pin
    for n in 0..35 {
        assert!(dir.join(format!("{n:06}.png")).is_file(), "frame {n}");
    }
    assert!(!dir.join("000035.png").exists());
    println!("nlefaceexport: {line}");
}

#[test]
fn nlefaceexport_progress_is_monotone_and_the_seam_is_byte_identical() {
    use stria::nle_export::{AudioOut, Container, PngSequence, export_as, export_as_with};
    let (tl, src) = synth_fixture();
    let (a, b) = (nlefaceexport_dir("seam-plain"), nlefaceexport_dir("seam-ticked"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let plain = export_as(&tl, 0..tl.end(), &src, &a, Box::new(PngSequence), AudioOut::Wav, Container::Mp4).unwrap();
    let mut seen = Vec::new();
    let ticked = export_as_with(&tl, 0..tl.end(), &src, &b, Box::new(PngSequence), AudioOut::Wav, Container::Mp4, &mut |n, t| {
        seen.push((n, t));
        Ok(())
    })
    .unwrap();
    assert_eq!(plain, ticked, "the progress seam changes no byte");
    assert_eq!(seen, (1..=35).map(|n| (n, 35)).collect::<Vec<_>>(), "one reading per frame, total the range");

    let dir = nlefaceexport_dir("poll");
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", dir.display())));
    let (mut last, mut polls) = ((0u64, 0u64), 0u32);
    while face.exporting() {
        if let Some(p) = face.export_progress() {
            assert!(p.0 >= last.0 && p.1 >= last.1 && p.0 <= 35 && (p.1 == 0 || p.1 == 35), "{p:?} after {last:?}");
            last = p;
            polls += 1;
        }
        face.export_tick();
        std::thread::yield_now();
    }
    assert!(face.last_error.take().is_some_and(|l| l.starts_with("export: 35 frames, ")));
    println!("nlefaceexport: seam {} frames fnv {:016x} == export_as; {polls} polls monotone to {last:?}", ticked.frames, ticked.fnv);
}

#[test]
fn nlefaceexport_busy_then_esc_cancels_with_the_partial_files_named() {
    let (dir, other) = (nlefaceexport_dir("busy"), nlefaceexport_dir("busy-other"));
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    assert!(face.verb(&format!("export {} png", other.display())));
    assert_eq!(face.last_error.take().as_deref(), Some("export: busy (3/35)"));
    assert!(!other.exists(), "a busy refusal makes nothing");
    assert!(face.on(&bandy::SMessage::BrowserKey("Escape".into())), "Esc cancels the running export");
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the cancel line");
    assert_eq!(line, format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display()));
    for n in 0..3 {
        assert!(dir.join(format!("{n:06}.png")).is_file(), "partial frame {n}");
    }
    assert!(!dir.join("000003.png").exists(), "nothing encoded after the cancel");
    assert!(!face.on(&bandy::SMessage::BrowserKey("Escape".into())), "Esc with nothing running takes nothing");
    println!("nlefaceexport: {line}");
}

#[test]
fn nlefaceexport_refusals_are_named() {
    let root = nlefaceexport_dir("refused");
    std::fs::create_dir_all(&root).unwrap();
    let file = root.join("a-file");
    std::fs::write(&file, b"x").unwrap();
    let bad = file.join("sub");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", bad.display())));
    let line = face.last_error.take().unwrap();
    assert!(line.starts_with(&format!("export: {}: ", bad.display())), "{line}");
    assert!(!face.exporting());
    assert!(face.verb("export"));
    assert_eq!(face.last_error.take().as_deref(), Some("export: no directory (no document path)"));
    assert!(face.verb(&format!("export {} gif", root.display())));
    assert_eq!(face.last_error.take().as_deref(), Some("export: unknown format gif (h264|png|i420|y4m|raw)"));
    assert!(!face.exporting());
    println!("nlefaceexport: refused {line}");
}

#[test]
fn nlefaceexport_band_paints_only_while_running() {
    let dir = nlefaceexport_dir("band");
    let (mut tl, src) = synth_fixture();
    for t in &mut tl.tracks {
        t.clips.truncate(2); // A[13,23)@0, B[0,10)@10: 20 ticks, so frame 10 is half
    }
    let mut face = nlefaceexport_face(tl, src);
    let idle = face.paint();
    let l = face.layout();
    face.export_paused_at(&dir, "png", 10).unwrap();
    nlefaceexport_until(&face, (10, 20));
    let shown = face.paint();
    let band = (l.tracks_y - stria::nle_face::EXPORT_BAND_H)..l.tracks_y;
    let mut lit = 0;
    for y in 0..l.h {
        for x in 0..l.w {
            let i = ((y * l.w + x) * 4) as usize;
            if band.contains(&y) && x < l.w / 2 {
                assert_eq!(&shown[i..i + 4], &timeline_core::view::GUIDE, "band pixel ({x},{y})");
                lit += 1;
            } else {
                assert_eq!(&shown[i..i + 4], &idle[i..i + 4], "pixel ({x},{y}) outside the band");
            }
        }
    }
    assert_eq!(lit, l.w / 2 * stria::nle_face::EXPORT_BAND_H);
    assert!(face.cancel_export() && face.wait_export());
    assert!(face.last_error.take().is_some_and(|e| e.starts_with("export: cancelled at 10/20 frames")));
    assert_eq!(stria::nle_face::fnv1a(&face.paint()), stria::nle_face::fnv1a(&idle), "no band once the export is reported");
    println!("nlefaceexport: band {lit} px at 10/20 rows {band:?}");
}

// ---- NLE5DEXPORTSTOP (LEDGER SR705): a sink's stop query ends `render` at that step, so a cancel ends the decode (named tail block) ----

/// Counts what `render` hands it; `stop` turns true once `after` frames have arrived (`None` = never: the default).
struct Nle5dStopSink {
    after: Option<usize>,
    frames: Vec<i64>,
    pcm: Vec<i64>,
}
impl RenderSink for Nle5dStopSink {
    fn frame(&mut self, out_t: i64, _w: u32, _h: u32, _rgba: &[u8]) {
        self.frames.push(out_t);
    }
    fn pcm(&mut self, out_t: i64, _rate: u32, _ch: u16, _s: &[f32]) {
        self.pcm.push(out_t);
    }
    fn stop(&self) -> bool {
        self.after.is_some_and(|n| self.frames.len() >= n)
    }
}

#[test]
fn nle5dexportstop_render_ends_at_the_step_the_sink_stops() {
    let (tl, src) = synth_fixture();
    let steps = schedule(&tl, 0..tl.end(), &src).unwrap();
    let mut all = Nle5dStopSink { after: None, frames: Vec::new(), pcm: Vec::new() };
    let full = render(&tl, 0..tl.end(), &src, &mut all).unwrap();
    assert_eq!((all.frames.len(), full.frames, full.stopped), (35, 35, None), "the default sink renders the whole range");

    // The step after the 3rd video step is where the stop is read true (steps interleave video and audio).
    let third = steps.iter().enumerate().filter(|(_, s)| s.kind == Kind::Video).nth(2).map(|(i, _)| i).unwrap();
    let at = steps[third + 1].out_t;
    let audio_before = steps[..=third].iter().filter(|s| s.kind == Kind::Audio).count();
    let mut sink = Nle5dStopSink { after: Some(3), frames: Vec::new(), pcm: Vec::new() };
    let r = render(&tl, 0..tl.end(), &src, &mut sink).unwrap();
    assert_eq!(sink.frames, all.frames[..3].to_vec(), "exactly three frame calls, the first three");
    assert_eq!(r.frames, 3);
    assert_eq!(r.stopped, Some(at), "the report names the step it stopped at");
    assert_eq!(sink.pcm.len(), audio_before, "no audio step past the stop");
    assert!(r.frames < full.frames && r.pcm_frames <= full.pcm_frames);
    println!("nle5dexportstop: render stopped at out_t={at} after 3/35 frames ({} audio steps)", sink.pcm.len());
}

#[test]
fn nle5dexportstop_cancelled_export_stops_the_render() {
    use stria::nle_export::{AudioOut, Container, ExportError, PngSequence, export_as_with};
    // The door: progress refuses at frame 3 -> Ticked latches it -> render stops at the next step.
    // (The 35-tick synth fixture decodes in milliseconds, so the 2 s bound is a guard; the step count above is the pin.)
    let (tl, src) = synth_fixture();
    let dir = nlefaceexport_dir("stop-door");
    std::fs::create_dir_all(&dir).unwrap();
    let mut calls = 0u64;
    let t0 = std::time::Instant::now();
    let r = export_as_with(&tl, 0..tl.end(), &src, &dir, Box::new(PngSequence), AudioOut::Wav, Container::Mp4, &mut |n, _| {
        calls += 1;
        if n == 3 { Err(ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"))) } else { Ok(()) }
    });
    let ms = t0.elapsed().as_millis();
    assert!(matches!(&r, Err(ExportError::Io(e)) if e.kind() == std::io::ErrorKind::Interrupted), "{r:?}");
    assert_eq!(calls, 3);
    for n in 0..3 {
        assert!(dir.join(format!("{n:06}.png")).is_file(), "partial frame {n}");
    }
    assert!(!dir.join("000003.png").exists());
    assert!(ms < 2000, "the cancelled export returned in {ms} ms");

    // The face: Esc's cancel at 3/35, joined within the bound, SR694's line unchanged.
    let fdir = nlefaceexport_dir("stop-face");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&fdir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    let t1 = std::time::Instant::now();
    assert!(face.cancel_export() && face.wait_export());
    let joined = t1.elapsed().as_millis();
    assert!(joined < 2000, "joined in {joined} ms");
    assert_eq!(face.last_error.take(), Some(format!("export: cancelled at 3/35 frames; partial files left in {}", fdir.display())));
    println!("nle5dexportstop: export cancelled at 3 frames, joined in {joined} ms (door {ms} ms)");
}

// ---- STRIAINFOREELSTRIP (LEDGER SR747): the face's message in a row of its own (named tail block) ----

/// Rule: a labelled face paints its message inside the Layout's message row (`with_message`: 14 px cut from the preview band's
/// foot, the ruler and tracks unmoved), the row is the view's BG with no message, and the preview rows above it carry no label
/// ink (equal selected and deselected); the face's pointer geometry (`Face::layout`) carries no row.
#[test]
fn striainforeelstrip_face_message_has_a_row_of_its_own() {
    use stria::nle_face::{EditorState, Face, Layout, MESSAGE_H, PixelOrder};
    use timeline_core::view::BG;
    let (tl, src) = stria::nle_face::synth_fixture();
    let mut face = Face::new(EditorState::new(tl), src, (320, 144), PixelOrder::Rgba, true);
    let l: Layout = face.layout();
    assert_eq!((l.preview_h, l.message_h), (48, 0), "the pointer geometry has no row");
    let m = l.with_message(true);
    assert_eq!((m.preview_h, m.message_y, m.message_h, m.ruler_y, m.tracks_y), (34, 34, MESSAGE_H, l.ruler_y, l.tracks_y));
    let band = |px: &[u8], y0: u32, y1: u32| -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in 0..64u32 {
                let i = ((y * m.w + x) * 4) as usize;
                out.push([px[i], px[i + 1], px[i + 2], px[i + 3]]);
            }
        }
        out
    };
    let bare = face.paint();
    assert!(band(&bare, m.message_y, m.message_y + m.message_h).iter().all(|&p| p == BG), "no message: the row is BG");
    face.state.select(0, 0).unwrap();
    let sel = face.paint();
    assert!(band(&sel, m.message_y, m.message_y + m.message_h).iter().any(|&p| p != BG), "the reel's line inks the row");
    assert_eq!(band(&sel, 0, m.message_y), band(&bare, 0, m.message_y), "no label ink in the preview rows above the row");
    println!("striainforeelstrip: face row={}+{} ruler_y={} preview_h={}", m.message_y, m.message_h, m.ruler_y, m.preview_h);
}

// ---- NLE5DEXPORTRANGE (LEDGER SR717): the face's in / out marks, the range `export` takes, their ruler marks (named tail block) ----

/// The SR694 face over NLE1's fixture with the marks set at `a` and `b` through the verbs (the playhead back at 0).
fn nle5dexportrange_face(a: i64, b: i64) -> Face {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.state.seek(a);
    assert!(face.verb("in"));
    face.state.seek(b);
    assert!(face.verb("out"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    face.state.seek(0);
    face
}

#[test]
fn nle5dexportrange_marked_png_writes_the_range() {
    use stria::nle_export::{AudioOut, Container, PngSequence, export_as};
    let (dir, by_hand) = (nlefaceexport_dir("range"), nlefaceexport_dir("range-by-hand"));
    let mut face = nle5dexportrange_face(5, 15);
    assert_eq!((face.marks(), face.export_range()), ((Some(5), Some(15)), Some(5..15)));
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 10 frames ticks 5..15, ") && nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + wav -> {}", dir.display())), "{line}"); // NLE5DEXPORTMESSAGEAUDIO (SR756)
    for n in 0..10 {
        assert!(dir.join(format!("{n:06}.png")).is_file(), "frame {n}");
    }
    assert!(!dir.join("000010.png").exists());
    let (tl, src) = synth_fixture();
    std::fs::create_dir_all(&by_hand).unwrap();
    export_as(&tl, 5..15, &src, &by_hand, Box::new(PngSequence), AudioOut::Wav, Container::Mp4).unwrap();
    for n in [0, 9] {
        let f = format!("{n:06}.png");
        assert_eq!(std::fs::read(dir.join(&f)).unwrap(), std::fs::read(by_hand.join(&f)).unwrap(), "{f} is export_as(5..15)'s");
    }
    println!("nle5dexportrange: {line}");
}

#[test]
fn nle5dexportrange_marks_refuse_by_name_and_clear() {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.state.seek(15);
    assert!(face.verb("out"));
    face.state.seek(20);
    assert!(face.verb("in"));
    assert_eq!(face.last_error.take().as_deref(), Some("in: tick 20 is not before the out mark 15"));
    assert_eq!(face.marks(), (None, Some(15)), "a refused in leaves the marks");
    face.state.seek(5);
    assert!(face.verb("in"));
    assert_eq!((face.marks(), face.last_error.take()), ((Some(5), Some(15)), None));
    face.state.seek(3);
    assert!(face.verb("out"));
    assert_eq!(face.last_error.take().as_deref(), Some("out: tick 3 is not after the in mark 5"));
    assert_eq!(face.marks(), (Some(5), Some(15)));
    face.state.seek(5);
    assert!(face.verb("in"));
    assert_eq!((face.marks(), face.export_range()), ((None, Some(15)), None), "in again at its tick clears it");
    face.state.seek(15);
    assert!(face.verb("out"));
    assert_eq!(face.marks(), (None, None), "out again at its tick clears it");
    assert!(face.last_error.is_none());
    println!("nle5dexportrange: refused in 20 past out 15, out 3 before in 5; cleared both");
}

#[test]
fn nle5dexportrange_all_forces_the_whole_timeline() {
    let dir = nlefaceexport_dir("range-all");
    let mut face = nle5dexportrange_face(5, 15);
    assert!(face.verb(&format!("export --all {} png", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && !line.contains(" ticks "), "{line}");
    assert!(dir.join("000034.png").is_file() && !dir.join("000035.png").exists());
    assert_eq!(face.marks(), (Some(5), Some(15)), "--all leaves the marks");
    println!("nle5dexportrange: --all {line}");
}

#[test]
fn nle5dexportrange_marks_paint_two_ruler_columns() {
    let (tl, src) = synth_fixture();
    let mut idle = nlefaceexport_face(tl, src);
    let mut face = nle5dexportrange_face(5, 15);
    let (a, b) = (idle.paint(), face.paint());
    let l = face.layout();
    let cols = [l.x_of(5) as u32, l.x_of(15) as u32];
    let mut lit = 0;
    for y in 0..l.h {
        for x in 0..l.w {
            let i = ((y * l.w + x) * 4) as usize;
            if (l.ruler_y..l.tracks_y).contains(&y) && cols.contains(&x) {
                assert_eq!(&b[i..i + 4], &timeline_core::view::GUIDE, "mark pixel ({x},{y})");
                lit += 1;
            } else {
                assert_eq!(&b[i..i + 4], &a[i..i + 4], "pixel ({x},{y}) outside the marks");
            }
        }
    }
    assert_eq!(lit, 2 * stria::nle_face::RULER_H);
    println!("nle5dexportrange: marks {lit} px at columns {cols:?} rows {}..{}", l.ruler_y, l.tracks_y);
}

#[test]
fn nle5dexportrange_shortened_timeline_clamps_or_refuses() {
    let dir = nlefaceexport_dir("range-clamp");
    let mut face = nle5dexportrange_face(5, 15);
    for t in &mut face.state.timeline.tracks {
        t.clips.truncate(1); // A[13,23)@0: the timeline now ends at 10
    }
    assert_eq!(face.export_range(), Some(5..10));
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 5 frames ticks 5..10, "), "{line}");

    let past = nlefaceexport_dir("range-past");
    let mut face = nle5dexportrange_face(12, 15);
    for t in &mut face.state.timeline.tracks {
        t.clips.truncate(1);
    }
    assert!(face.verb(&format!("export {} png", past.display())));
    assert_eq!(face.last_error.take().as_deref(), Some("export: the marks 12..15 are past the timeline's end 10"));
    assert!(!face.exporting() && !past.exists(), "a refused range makes nothing");
    println!("nle5dexportrange: clamped {line}");
}

// ---- NLE5DEXPORTAUDIOOPTIONS (LEDGER SR722): the face's export takes an audio word through the one audio table (named tail block) ----

#[test]
fn nle5dexportaudiooptions_png_none_writes_no_audio() {
    let (wav, none) = (nlefaceexport_dir("audio-default"), nlefaceexport_dir("audio-none"));
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", wav.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    assert!(face.last_error.take().is_some_and(|l| l.starts_with("export: 35 frames, ")));
    assert!(wav.join("audio.wav").is_file(), "the default audio stays wav");
    assert!(face.verb(&format!("export {} png none", none.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png, no audio -> {}", none.display())), "{line}"); // NLE5DEXPORTMESSAGEAUDIO (SR756)
    for n in [0, 34] {
        let f = format!("{n:06}.png");
        assert_eq!(std::fs::read(none.join(&f)).unwrap(), std::fs::read(wav.join(&f)).unwrap(), "{f}: the frames do not move");
    }
    assert!(!none.join("000035.png").exists());
    assert!(!none.join("audio.wav").exists() && !none.join("audio.mp4").exists(), "none writes no audio file");
    println!("nle5dexportaudiooptions: none {line}");
}

#[test]
fn nle5dexportaudiooptions_png_aac_writes_audio_mp4() {
    use gneiss_pal::dsp::demux::{Codec, Demuxer, TrackKind};
    let dir = nlefaceexport_dir("audio-aac");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png aac", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 35 frames, "), "{line}");
    assert!(dir.join("000034.png").is_file() && !dir.join("audio.wav").exists(), "{line}");
    let d = Demuxer::open(std::fs::read(dir.join("audio.mp4")).unwrap()).unwrap();
    assert_eq!(d.tracks().len(), 1);
    let t = &d.tracks()[0];
    assert_eq!((t.kind, t.codec.clone()), (TrackKind::Audio, Codec::Aac), "one AAC-LC track");
    println!("nle5dexportaudiooptions: aac {line}");
}

#[test]
fn nle5dexportaudiooptions_unknown_audio_refused_by_name() {
    let root = nlefaceexport_dir("audio-refused");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png flac", root.display())));
    assert!(face.last_error.take().is_some_and(|e| e.starts_with("export: unknown audio flac; the words are export "))); // NLE5DEXPORTMESSAGEAUDIO (SR756)
    assert!(face.verb(&format!("export {} png aac:x", root.display())));
    assert!(face.last_error.take().is_some_and(|e| e.starts_with("export: unknown audio aac:x; the words are export "))); // NLE5DEXPORTMESSAGEAUDIO (SR756)
    assert!(!face.exporting() && !root.exists(), "a refused audio word makes nothing");
    println!("nle5dexportaudiooptions: refused flac and aac:x by name");
}

// ---- NLE5DRANGESAVE (LEDGER SR723): the marks live on the Timeline: saved with the document, reopened, undone (named tail block) ----

#[test]
fn nle5drangesave_marks_save_and_reopen_through_the_document() {
    let (tl0, src) = synth_fixture();
    let path = nlehostsave_dir("marks").join("cut.edl");
    std::fs::write(&path, edl::write(&tl0, "cut").unwrap()).unwrap();
    let opened = edl::parse(&std::fs::read_to_string(&path).unwrap(), 25).unwrap();
    assert_eq!(opened.marks, (None, None));
    let mut face = Face::new(EditorState::new(opened), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    face.state.seek(5);
    assert!(face.verb("in"));
    assert!(face.dirty(), "a mark dirties the document");
    face.state.seek(15);
    assert!(face.verb("out"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert_eq!(face.state.timeline.marks, (Some(5), Some(15)));
    assert!(face.verb("save"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(!face.dirty(), "clean after save");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\n* UNA MARK 5 15\n\n"), "the header's last line, before the first event: {text}");
    assert_eq!(text.matches("* UNA MARK").count(), 1);
    let (_, src2) = synth_fixture();
    let reopened = Face::new(EditorState::open(&text, 25).unwrap(), src2, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    assert_eq!((reopened.marks(), reopened.export_range()), ((Some(5), Some(15)), Some(5..15)));
    assert_eq!(reopened.state.timeline, face.state.timeline);
    assert!(!reopened.dirty());
    println!("nle5drangesave: saved {} bytes, reopened marks {:?}", text.len(), reopened.marks());
}

#[test]
fn nle5drangesave_a_mark_is_one_undoable_commit() {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl.clone(), src);
    face.state.seek(5);
    assert!(face.verb("in"));
    assert_eq!((face.marks(), face.state.undo_depth()), ((Some(5), None), 1));
    face.state.seek(15);
    assert!(face.verb("out"));
    assert_eq!((face.marks(), face.state.undo_depth()), ((Some(5), Some(15)), 2));
    assert!(face.verb("undo"));
    assert_eq!(face.marks(), (Some(5), None), "undo clears the out mark");
    assert!(face.verb("undo"));
    assert_eq!(face.marks(), (None, None), "undo clears the in mark");
    assert_eq!(face.state.timeline, tl);
    assert!(face.verb("redo"));
    assert_eq!(face.marks(), (Some(5), None));
    // the editor's words (THE dispatch the kernel face calls), through the face's fall-through
    face.state.seek(15);
    assert!(face.verb("mark out"));
    assert_eq!((face.marks(), face.last_error.take()), ((Some(5), Some(15)), None));
    face.state.seek(2);
    assert!(face.verb("mark out"));
    assert_eq!(face.last_error.take().as_deref(), Some("mark out: the in mark is not before the out mark"));
    assert_eq!(face.marks(), (Some(5), Some(15)), "a refused mark leaves the marks");
    assert!(face.verb("mark clear"));
    assert_eq!((face.marks(), face.export_range()), ((None, None), None));
    println!("nle5drangesave: in / out / undo / redo / mark out / refused / clear");
}

// ---- NLESTANDINAUDIOEDITOR (LEDGER SR713): the editor's audio reel opens through media.rs's AudioSwap (named tail block) ----
/// SR703's fixture (tests/media.rs `nlestandinaudio_unknown_audio_codec_opens_on_the_silent_stand_in`, tests/common's `Fixture`, NLE6-UTP1 SR729):
/// a 64x48 test-pattern video beside PCM16 (every sample 1000) re-labelled `ac-3` — its rate and channels read, no decoder.
fn nlestandinaudioeditor_ac3_reel() -> Vec<u8> {
    Fixture::pattern(64, 48, 25, 50, 10).pcm16(SYNTH_RATE, 1, &vec![1000i16; 2 * SYNTH_RATE as usize]).relabel_audio(*b"ac-3").mp4()
}

/// Rule: a timeline citing a reel whose audio no decoder takes renders (no `RenderError::Decode`): that reel's run is the
/// silent stand-in (zeros where the source holds 1000), the other reel's samples pass bit for bit, the report counts ONE
/// stand-in reel, and media.rs's one `swapped to stand-in` line is the only audio-decode line. A normal timeline counts 0.
#[test]
fn nlestandinaudioeditor_an_ac3_reel_renders_on_the_silent_stand_in() {
    let _ = nlesizeswitch_lines("");
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    }
    let mut src = Sources::new(&tl);
    src.add(a, synth_source(0, 50, 25)).unwrap();
    src.add(b, nlestandinaudioeditor_ac3_reel()).unwrap();
    let mut sink = Collect::default();
    let r = render(&tl, 0..20, &src, &mut sink).expect("an ac-3 reel renders on the silent stand-in");
    assert_eq!((r.frames, r.stand_in_audio), (20, 1), "{r:?}");
    assert_eq!(sink.pcm.len(), 20 * PER);
    for j in 0..10 * PER {
        assert_eq!(sink.pcm[j], q(synth_sample(0, j as u64) as i32), "reel A sample {j}");
    }
    assert!(sink.pcm[10 * PER..].iter().all(|&x| x == 0.0), "the ac-3 reel's run is silence");
    let lines = nlesizeswitch_lines("[STRIA] :: audio decode:");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("[STRIA] :: audio decode: swapped to stand-in: ") && lines[0].contains("ac-3"), "{}", lines[0]);
    let (normal, _) = mix(&[0], vec![vec![Clip::new(SourceId(0), 0, 10, 0)]], 10, 0);
    assert_eq!(normal.stand_in_audio, 0);
    println!("nlestandinaudioeditor: {} | stand_in_audio={} frames={} pcm={}", lines[0], r.stand_in_audio, r.frames, sink.pcm.len());
}

// ---- NLE6UTP1 (LEDGER SR729): tests/common's fixtures return the bytes the copies built (named tail block) ----
/// NLE6-UTP1 (SR729): FNV-1a of SR713's ac-3 reel (64x48 pattern + PCM16 of 1000s relabelled `ac-3`), pinned on its copy before
/// it moved onto tests/common's `Fixture` (the reel is now that one expression).
#[test]
fn nle6utp1_nle_fixtures_pin() {
    let got = stria::nle_face::fnv1a(&nlestandinaudioeditor_ac3_reel());
    assert_eq!(got, NLE6UTP1_NLE_PIN, "{got:#018x}");
}

/// The fnv [`nle6utp1_nle_fixtures_pin`] reads, measured on the copy before SR729.
const NLE6UTP1_NLE_PIN: u64 = 0xfe29_54c3_c765_08b4;

// ---- NLE5DRANGEKEYS (LEDGER SR735): Shift+I / O / X bind the editor's mark words through the face's KEYS (named tail block) ----

/// A key as GTK sends it and as stria-view's `--do key:<k>` token builds it (`BrowserKey` + `BrowserText` for one char).
fn nle5drangekeys_press(face: &mut Face, k: &str) -> bool {
    let a = face.on(&bandy::SMessage::BrowserKey(k.to_string()));
    let b = face.on(&bandy::SMessage::BrowserText(k.to_string()));
    a || b
}

/// Shift+I at 5 and Shift+O at 15 set the export marks through the editor's ONE `mark in` / `mark out` words (one
/// commit each); an out key before the in mark is refused by the editor's name and leaves the marks; Shift+X (AppKit:
/// the text alone) clears them in one commit, undone by Ctrl+z; a one-char key as `BrowserKey` alone is not taken.
#[test]
fn nle5drangekeys_shift_i_o_x_drive_the_editor_mark_words() {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.state.seek(5);
    assert!(nle5drangekeys_press(&mut face, "I"));
    assert_eq!((face.marks(), face.state.undo_depth()), ((Some(5), None), 1));
    face.state.seek(15);
    assert!(nle5drangekeys_press(&mut face, "O"));
    assert_eq!((face.marks(), face.state.undo_depth(), face.last_error.take()), ((Some(5), Some(15)), 2, None));
    face.state.seek(2);
    assert!(nle5drangekeys_press(&mut face, "O"));
    assert_eq!(face.last_error.take().as_deref(), Some("mark out: the in mark is not before the out mark"));
    assert_eq!((face.marks(), face.state.undo_depth()), ((Some(5), Some(15)), 2), "a refused mark leaves the marks");
    assert!(face.on(&bandy::SMessage::BrowserText("X".into())));
    assert_eq!((face.marks(), face.state.undo_depth(), face.export_range()), ((None, None), 3, None));
    assert!(face.on(&bandy::SMessage::BrowserKey("Ctrl+z".into())));
    assert_eq!(face.marks(), (Some(5), Some(15)), "undo restores the cleared marks");
    assert!(!face.on(&bandy::SMessage::BrowserKey("I".into())), "a one-char key is read from the text only");
    assert!(!face.on(&bandy::SMessage::BrowserKey("Shift+I".into())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle5drangekeys: I / O / refused / X / undo");
}

/// The lower-case `i` / `o` stay SR208's clip trims: the timeline is the one `EditorState::verb("mark-in" / "mark-out")`
/// makes at the same ticks, and the export marks are untouched.
#[test]
fn nle5drangekeys_lower_i_o_still_trim_the_clip() {
    let (tl, src) = synth_fixture();
    let mut want = EditorState::new(tl.clone());
    want.select_at(0, 12).unwrap();
    want.seek(13);
    assert_eq!(want.verb("mark-in"), Some(Ok(())));
    want.seek(18);
    assert_eq!(want.verb("mark-out"), Some(Ok(())));
    let mut face = nlefaceexport_face(tl.clone(), src);
    face.state.select_at(0, 12).unwrap();
    face.state.seek(13);
    assert!(nle5drangekeys_press(&mut face, "i"));
    face.state.seek(18);
    assert!(nle5drangekeys_press(&mut face, "o"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert_ne!(face.state.timeline, tl, "the trims moved the clip");
    assert_eq!((&face.state.timeline.tracks, face.marks()), (&want.timeline.tracks, (None, None)));
    println!("nle5drangekeys: i / o still trim");
}

// ---- STRIATESTTMPDIRREST (LEDGER SR739): nle.rs's scratch dirs are tests/common's per-pid dirs (named tail block) ----
/// STRIA-TEST-TMPDIR (SR729, SR739): `scratch_dir(g, n)` is `<target tmpdir>/<g>-<pid>/<n>`, removed and absent; `fresh_dir`
/// is the same dir created empty; and no test binary but tests/common reads the target tmpdir itself, so the next inline
/// fixed-path dir (the shared-target race SR729 fixed) reds here.
#[test]
fn nle_tests_scratch_under_the_pid_dir() {
    let d = common::scratch_dir("x", "y");
    let pid = format!("x-{}", std::process::id());
    assert!(d.ends_with(std::path::Path::new(&pid).join("y")), "{}", d.display());
    assert!(!d.exists(), "{}", d.display());
    assert!(d.parent().and_then(|p| p.parent()).is_some_and(|t| t.is_dir()), "{}", d.display());
    let f = common::fresh_dir("x", "z");
    assert_eq!(f.parent(), d.parent());
    assert!(f.is_dir() && std::fs::read_dir(&f).unwrap().next().is_none(), "{}", f.display());
    let token = concat!("CARGO_TARGET", "_TMPDIR");
    let bins = [("nle.rs", include_str!("nle.rs")), ("nle_export.rs", include_str!("nle_export.rs")), ("media.rs", include_str!("media.rs")), ("audio.rs", include_str!("audio.rs"))];
    let inline: usize = bins.iter().map(|(_, s)| s.matches(token).count()).sum();
    for (name, src) in bins {
        assert_eq!(src.matches(token).count(), 0, "{name} reads the target tmpdir inline: use common::scratch_dir / fresh_dir");
    }
    assert!(include_str!("common/mod.rs").contains(token), "tests/common is the one reader");
    println!("striatesttmpdirrest: scratch {} fresh {} inline reads {inline}", d.display(), f.display());
}

// ---- NLE3ESLIPFACE (LEDGER SR737): the face's one-frame slip / slide words, their keys (named tail block) ----

/// The SR694 face over NLE1's fixture (V1: A[13,23)@0 B[0,10)@10 A[23,33)@25) with B selected, and its twin editor.
fn nle3eslipface_pair() -> (Face, EditorState, Timeline) {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl.clone(), src);
    face.state.select_at(0, 12).unwrap();
    let mut twin = EditorState::new(tl.clone());
    twin.select_at(0, 12).unwrap();
    (face, twin, tl)
}

/// Rule: `slip+` / `slip-` / `slide-` are SR704's `slip 1` / `slip -1` / `slide -1` (one frame = one tick at the
/// timeline's `1/fps`) through THE dispatch: the face's timeline equals a twin editor's after the numbered word; a slide
/// carries the butted neighbour's out edge; undo restores the timeline.
#[test]
fn nle3eslipface_words_are_one_frame_of_the_editor_verbs() {
    let (mut face, mut twin, tl) = nle3eslipface_pair();
    let (a, b) = (SourceId(0), SourceId(1));
    assert!(face.verb("slip+"));
    assert_eq!(twin.verb("slip 1"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(face.state.timeline.tracks[0].clips[1], Clip::new(b, 1, 11, 10), "the source window moved one frame");
    assert!(face.verb("slip-"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.verb("slide-"));
    assert_eq!(twin.verb("slip -1"), Some(Ok(())));
    assert_eq!(twin.verb("slide -1"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(&face.state.timeline.tracks[0].clips[..2], &[Clip::new(a, 13, 22, 0), Clip::new(b, 0, 10, 9)], "the neighbour follows");
    assert!(face.verb("slide+"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, twin.timeline, "undo takes back the slide+");
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipface: slip+ = slip 1, slide- = slide -1, undo restores");
}

/// The four text keys `,` `.` `<` `>` send the words (the same timelines); a one-char key as `BrowserKey` alone is not taken.
#[test]
fn nle3eslipface_keys_send_the_words() {
    let (mut face, mut twin, tl) = nle3eslipface_pair();
    assert!(!nle3eslipface_press_text_only(&mut face, ","), "a one-char BrowserKey alone is not taken");
    assert!(nle5drangekeys_press(&mut face, "."));
    assert_eq!(twin.verb("slip 1"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert!(nle5drangekeys_press(&mut face, ","));
    assert_eq!(face.state.timeline, tl);
    assert!(nle5drangekeys_press(&mut face, "<"));
    assert_eq!(twin.verb("slip -1"), Some(Ok(())));
    assert_eq!(twin.verb("slide -1"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert!(nle5drangekeys_press(&mut face, ">"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipface: , . < > send slip- slip+ slide- slide+");
}

/// A one-char key as `BrowserKey` alone (the face reads one-char keys from `BrowserText` only).
fn nle3eslipface_press_text_only(face: &mut Face, k: &str) -> bool {
    face.on(&bandy::SMessage::BrowserKey(k.to_string()))
}

/// Rule: with nothing selected the words are taken and refused by the editor's name on the message line
/// (`EditError::NoClip`'s text through `Face::verb`'s `{v}: {e}` road); the timeline does not move.
#[test]
fn nle3eslipface_no_selection_names_the_refusal() {
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl.clone(), src);
    for v in ["slip-", "slip+", "slide-", "slide+"] {
        assert!(VERBS.contains(&v), "{v}");
        assert!(face.verb(v), "{v}");
        assert_eq!(face.last_error.take(), Some(format!("{v}: {}", EditError::NoClip)));
    }
    assert_eq!(face.state.timeline, tl);
    println!("nle3eslipface: no selection -> slip+: {}", EditError::NoClip);
}

// ---- STRIAINFOREEL (LEDGER SR743): an editor reel's person's line (named tail block) ----

/// The Player's own line for `bytes` (SR734's `summary_line` of the MediaInfo `Player::open` fills).
fn striainforeel_player_line(bytes: Vec<u8>) -> String {
    let p = stria::media::Player::open(bytes, std::sync::Arc::new(gneiss_pal::dsp::avsync::ManualTime::new()), None, 60).unwrap();
    stria::media::summary_line(p.info())
}

/// Rule: a synth reel's `Sources::summary` is the Player's `summary_line` of the same bytes (the two roads agree): the utp1
/// codec, its size, no profile (no configuration record), the measured `~` rate; an unknown id is `None`.
#[test]
fn striainforeel_synth_reel_summary_is_the_players_line() {
    let bytes = synth_source(0, 50, 25);
    let tl = Timeline::new(25);
    let mut src = Sources::new(&tl);
    src.add(SourceId(0), bytes.clone()).unwrap();
    let s = src.summary(SourceId(0)).expect("a synth reel has a line");
    assert!(s.starts_with("utp1 64x48 ~") && s.ends_with(" kb/s"), "{s}");
    assert_eq!(s, striainforeel_player_line(bytes));
    assert_eq!(src.summary(SourceId(7)), None);
    println!("striainforeel: synth reel summary=\"{s}\"");
}

/// Rule: an H.264 reel (SR728's CBR 400 + HRD export) says codec, size, the SPS's profile tokens and the btrt avg with the HRD
/// rate, exactly as the Player's line of the same bytes.
#[test]
fn striainforeel_h264_reel_summary_is_the_players_line() {
    use stria::nle_export::{AudioOut, H264Encoder, export};
    let (tl, src) = stria::nle_face::synth_fixture();
    let dir = common::fresh_dir("striainforeel", "h264"); // SR739: tests/common's per-pid scratch
    export(&tl, 0..35, &src, &dir, Box::new(H264Encoder::new(26, 10).with_bitrate(400, 25, 1).with_hrd(true)), AudioOut::None).unwrap();
    let mp4 = std::fs::read(dir.join("video.mp4")).unwrap();
    let avg = gneiss_pal::dsp::demux::Demuxer::open(mp4.clone()).unwrap().tracks()[0].btrt.expect("an H.264 export carries a btrt").2 as u64;
    let mut reels = Sources::new(&Timeline::new(25));
    reels.add(SourceId(0), mp4.clone()).unwrap();
    let s = reels.summary(SourceId(0)).unwrap();
    assert_eq!(s, format!("avc1 64x48 profile=Baseline level=1.2 {} kb/s (HRD 400)", (avg + 500) / 1000));
    assert_eq!(s, striainforeel_player_line(mp4));
    println!("striainforeel: h264 reel summary=\"{s}\"");
}

/// Rule: a labelled face's message line is the selected clip's `<reel>: <summary>`, painted at the preview band's foot (ink in
/// rows `preview_h - MESSAGE_H .. preview_h` left of the centred frame, where the deselected paint at the same playhead has
/// none of it); an error replaces it; nothing selected and no error: no message.
#[test]
fn striainforeel_face_message_is_the_selected_reel_and_an_error_wins() {
    use stria::nle_face::{EditorState, Face, Layout, MESSAGE_H, PixelOrder};
    let (tl, src) = stria::nle_face::synth_fixture();
    let line = src.summary(SourceId(0)).unwrap();
    let mut face = Face::new(EditorState::new(tl), src, (320, 144), PixelOrder::Rgba, true);
    let l: Layout = face.layout();
    let strip = |px: &[u8]| -> Vec<u8> {
        let mut out = Vec::new();
        for y in l.preview_h - MESSAGE_H..l.preview_h {
            let row = (y * l.w) as usize * 4;
            out.extend_from_slice(&px[row..row + 64 * 4]);
        }
        out
    };
    assert_eq!(face.message_text(), None);
    let bare = strip(&face.paint());
    face.state.select(0, 0).unwrap();
    assert_eq!(face.message_text(), Some(format!("A: {line}")));
    let summary = strip(&face.paint());
    assert_ne!(summary, bare, "the summary inks the message rows");
    face.last_error = Some("split: no such clip".into());
    assert_eq!(face.message_text().as_deref(), Some("split: no such clip"));
    let error = strip(&face.paint());
    assert_ne!(error, summary, "the error replaces the summary");
    face.last_error = None;
    face.state.deselect();
    assert_eq!(strip(&face.paint()), bare);
    println!("striainforeel: face message=\"A: {line}\" preview_h={} rows={}", l.preview_h, MESSAGE_H);
}

// ---- NLE5DKEYSHELP (LEDGER SR744): the keys help overlay — its rows, its toggle, the dismiss not applied, its paint (named tail block) ----
use stria::nle_face::{HELP, Hit, KEYS, help_phrase, help_rows};

fn nle5dkeyshelp_face(w: u32, h: u32, labels: bool) -> Face {
    let (tl, src) = synth_fixture();
    Face::new(EditorState::new(tl), src, (w, h), PixelOrder::Rgba, labels)
}

/// The rows: one per KEYS action in KEYS order, every action has a non-empty phrase in HELP, and every KEYS row's key is
/// in its action's row (`Space` for " "; an AppKit private-use alias only where the row names another key).
#[test]
fn nle5dkeyshelp_rows_cover_every_key() {
    let mut acts: Vec<&str> = Vec::new();
    for &(_, a) in KEYS {
        if !acts.contains(&a) {
            acts.push(a);
        }
    }
    let rows = help_rows();
    assert_eq!(rows.len(), acts.len());
    for (i, &a) in acts.iter().enumerate() {
        assert!(HELP.iter().any(|(x, _)| *x == a), "no phrase for {a}");
        assert_eq!(rows[i].1, help_phrase(a));
        assert!(!rows[i].1.is_empty(), "{a}");
    }
    for &(k, a) in KEYS {
        let i = acts.iter().position(|x| *x == a).unwrap();
        let first = k.chars().next().unwrap();
        if k.chars().count() == 1 && ('\u{f700}'..='\u{f8ff}').contains(&first) {
            assert!(!rows[i].0.is_empty(), "{a}: an alias with no named key");
            continue;
        }
        let lab = if k == " " { "Space" } else { k };
        assert!(rows[i].0.split(" / ").any(|x| x == lab), "{lab:?} not in {:?}", rows[i].0);
    }
    assert!(KEYS.contains(&("?", "help")));
    println!("nle5dkeyshelp: rows={} keys={}", rows.len(), KEYS.len());
}

/// `?` (text) shows the help; a following `j` only dismisses it (no shuttle, the playhead still); `?` while shown hides it;
/// a bare modifier and GTK's `Shift+question` are not taken and leave it shown; Escape dismisses; `help` is the one toggle.
#[test]
fn nle5dkeyshelp_keys_toggle_and_the_dismiss_is_not_applied() {
    let mut f = nle5dkeyshelp_face(640, 480, false);
    let ph = f.state.playhead;
    assert!(!f.help_shown());
    assert!(!f.on(&bandy::SMessage::BrowserKey("?".into())), "a one-char BrowserKey alone is not taken");
    assert!(f.on(&bandy::SMessage::BrowserText("?".into())));
    assert!(f.help_shown());
    assert!(f.on(&bandy::SMessage::BrowserText("j".into())));
    assert_eq!((f.help_shown(), f.playing, f.rate, f.state.playhead), (false, false, 1, ph));
    assert!(f.on(&bandy::SMessage::BrowserText("?".into())));
    assert!(!f.on(&bandy::SMessage::BrowserKey("Shift+Shift_L".into())));
    assert!(!f.on(&bandy::SMessage::BrowserKey("Shift+question".into())));
    assert!(f.help_shown(), "an unbound key leaves the help shown");
    assert!(f.on(&bandy::SMessage::BrowserText("?".into())));
    assert!(!f.help_shown(), "? while shown hides it");
    assert!(f.verb("help") && f.help_shown());
    assert!(f.on(&bandy::SMessage::BrowserKey("Escape".into())));
    assert!(!f.help_shown());
    assert!(f.last_error.is_none(), "{:?}", f.last_error);
    println!("nle5dkeyshelp: ? shows, j dismisses unapplied, Shift_L kept, Escape dismisses");
}

/// While shown, a press on a clip is taken and ignored (no drag), its release dismisses the help, the click after it is not
/// applied (no seek, no selection).
#[test]
fn nle5dkeyshelp_click_dismisses_unapplied() {
    let mut f = nle5dkeyshelp_face(640, 480, false);
    let (x, y) = f.layout().point(0, 30);
    assert!(matches!(f.layout().hit(&f.state.timeline, x, y), Hit::Clip(0, 2, _)));
    assert!(f.verb("help"));
    let (ph, sel) = (f.state.playhead, f.state.selection);
    assert!(!f.on(&bandy::SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 }));
    assert!(f.dragging().is_none());
    assert!(f.on(&bandy::SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 }));
    assert!(!f.help_shown());
    f.on(&bandy::SMessage::BrowserClick(x, y, 0));
    assert_eq!((f.state.playhead, f.state.selection), (ph, sel));
    println!("nle5dkeyshelp: a click dismisses, playhead {ph} selection {sel:?} kept");
}

/// A labelled face paints the help over the timeline band (`ruler_y..h`) and nowhere else; a labels-off face paints
/// byte-identical with the help on (no labels, no overlay).
#[test]
fn nle5dkeyshelp_paints_over_the_timeline_band_only_with_labels() {
    let mut f = nle5dkeyshelp_face(640, 480, true);
    let off = f.paint();
    assert!(f.verb("help"));
    let on = f.paint();
    let cut = f.layout().ruler_y as usize * 640 * 4;
    assert!(cut > 0 && cut < on.len());
    assert_eq!(on[..cut], off[..cut], "the preview band is untouched");
    assert_ne!(on[cut..], off[cut..], "the timeline band shows the help");
    let mut plain = nle5dkeyshelp_face(640, 480, false);
    let a = plain.paint();
    assert!(plain.verb("help"));
    assert_eq!(plain.paint(), a, "labels off: no overlay");
    println!("nle5dkeyshelp: band fnv {:016x} -> {:016x}", stria::nle_face::fnv1a(&off[cut..]), stria::nle_face::fnv1a(&on[cut..]));
// ---- NLE5DKEYSHELPBUTTON (LEDGER SR765): the keys help word on the transport — `help` the last VERBS word (named tail block) ----

/// The button's message: `Input { target: SURFACE, text: "help" }`, what stria-view's `?` transport button fires.
fn nle5dkeyshelpbutton_press(f: &mut Face) -> bool {
    f.on(&bandy::SMessage::Input { target: stria::nle_face::SURFACE.into(), text: "help".into() })
}

/// `help` is a transport word, the LAST in VERBS (the button row's order); the button's message toggles the help through
/// `Face::verb`'s one arm: shown, then hidden; the keys help's own row for it (`?`, its phrase) is the KEYS-driven one.
#[test]
fn nle5dkeyshelpbutton_help_is_the_last_verb_and_the_button_toggles() {
    assert_eq!(VERBS.last(), Some(&"help"));
    assert!(VERBS.contains(&"help"));
    let mut f = nle5dkeyshelp_face(640, 480, false);
    assert!(!f.help_shown());
    assert!(nle5dkeyshelpbutton_press(&mut f));
    assert!(f.help_shown());
    assert!(nle5dkeyshelpbutton_press(&mut f));
    assert!(!f.help_shown());
    assert!(f.last_error.is_none(), "{:?}", f.last_error);
    let rows = help_rows();
    let row = rows.iter().find(|(_, p)| *p == help_phrase("help")).expect("the help row");
    assert_eq!(row.1, "show / hide this help");
    assert!(row.0.split(" / ").any(|k| k == "?"), "{:?}", row.0);
    println!("nle5dkeyshelpbutton: VERBS[{}] = help; button shows then hides; row {:?}", VERBS.len() - 1, row);
}

/// A labelled face paints differently while the button shows the help and byte-identical after the second press; a
/// labels-off face is byte-identical across the toggle (the help paints through the Labels hook).
#[test]
fn nle5dkeyshelpbutton_paint_toggles_back_byte_identical() {
    let mut f = nle5dkeyshelp_face(640, 480, true);
    let before = f.paint();
    assert!(nle5dkeyshelpbutton_press(&mut f));
    let shown = f.paint();
    assert_ne!(shown, before, "the button shows the help");
    assert!(nle5dkeyshelpbutton_press(&mut f));
    assert_eq!(f.paint(), before, "the second press restores the frame");
    let mut plain = nle5dkeyshelp_face(640, 480, false);
    let a = plain.paint();
    assert!(nle5dkeyshelpbutton_press(&mut plain));
    assert_eq!(plain.paint(), a, "labels off: no overlay");
    assert!(nle5dkeyshelpbutton_press(&mut plain));
    assert_eq!(plain.paint(), a);
    println!("nle5dkeyshelpbutton: fnv {:016x} -> {:016x} -> back", stria::nle_face::fnv1a(&before), stria::nle_face::fnv1a(&shown));
}

}

// ---- STRIAINFOREELAUDIO (LEDGER SR761): an editor reel's line carries its audio part, equal to the Player's (named tail block) ----

/// Rule: the synth reel's `Sources::summary` is the Player's `summary_line` of the same bytes INCLUDING the audio part: SR743's
/// video half, ` | `, the mono PCM16 48 kHz track's exact `pcm 768 kb/s` (the decoder registry's name, `track_audio_bitrate`).
#[test]
fn striainforeelaudio_synth_reel_line_is_the_players_with_the_pcm_part() {
    let bytes = synth_source(0, 50, 25);
    let mut src = Sources::new(&Timeline::new(25));
    src.add(SourceId(0), bytes.clone()).unwrap();
    let s = src.summary(SourceId(0)).unwrap();
    assert!(s.starts_with("utp1 64x48 ~") && s.ends_with(" kb/s | pcm 768 kb/s"), "{s}");
    assert_eq!(s, striainforeel_player_line(bytes));
    println!("striainforeelaudio: synth reel summary=\"{s}\"");
}

/// Rule: a video-only reel (tests/common's utp1 pattern, no audio track) has no audio part and is still the Player's line.
#[test]
fn striainforeelaudio_video_only_reel_has_no_audio_part() {
    let bytes = pattern_mp4(64, 48, 25, 50, 10);
    let mut src = Sources::new(&Timeline::new(25));
    src.add(SourceId(0), bytes.clone()).unwrap();
    let s = src.summary(SourceId(0)).unwrap();
    assert!(s.starts_with("utp1 64x48 ") && !s.contains(" | "), "{s}");
    assert_eq!(s, striainforeel_player_line(bytes));
}

/// Rule: the face's reel line (the message line's idle text, stria-view's `"reel"`) carries the audio part.
#[test]
fn striainforeelaudio_face_reel_line_carries_the_audio_part() {
    use stria::nle_face::{EditorState, Face, PixelOrder};
    let (tl, src) = stria::nle_face::synth_fixture();
    let line = src.summary(SourceId(0)).unwrap();
    let mut face = Face::new(EditorState::new(tl), src, (320, 144), PixelOrder::Rgba, false);
    face.state.select(0, 0).unwrap();
    let r = face.reel_line().unwrap();
    assert_eq!(r, format!("A: {line}"));
    assert!(r.ends_with(" | pcm 768 kb/s"), "{r}");
    println!("striainforeelaudio: face reel_line=\"{r}\"");
}

// ---- NLE6UTP1SYNTH (LEDGER SR749): the host's synthetic reel is demux_core's (named tail block) ----
/// NLE6UTP1SYNTH (SR749): `synth_source` is demux_core's `build::synth_reel` (the reel both rings build): the same bytes
/// by both roads, pinned by FNV-1a 64 (read on the pre-move `synth_source`; demux_core's `synth_reel_kats` pins the same u64).
#[test]
fn nle6utp1synth_host_reel_is_demux_cores() {
    let host = stria::nle_face::fnv1a(&synth_source(1000, 30, 25));
    let core = stria::nle_face::fnv1a(&gneiss_pal::dsp::demux::build::synth_reel(1000, 30, 25, &Default::default()));
    assert_eq!(host, 0xbabb_167e_432a_5e6b, "the pre-move synth_source bytes");
    assert_eq!(host, core, "both roads build one reel");
    println!("nle6utp1synth: synth_source(1000,30,25) fnv {host:#018x} == demux_core build::synth_reel");
}

// ---- NLE3ESLIPSTEP (LEDGER SR752): Ctrl / Cmd chords step SLIP_STEP frames through SR737's words (named tail block) ----
use stria::nle_face::SLIP_STEP;

/// A chord as GTK sends it: `BrowserKey` alone (no `BrowserText` under Ctrl / Meta).
fn nle3eslipstep_chord(face: &mut Face, k: &str) -> bool {
    face.on(&bandy::SMessage::BrowserKey(k.to_string()))
}

/// Rule: `Ctrl+period` is SR704's `slip 10` through THE dispatch (the face's timeline equals a twin editor's), its Meta
/// twin the same, `Ctrl+comma` the step back, and the word `slip+10` the key's own road.
#[test]
fn nle3eslipstep_ctrl_period_slips_ten_frames() {
    let (mut face, mut twin, tl) = nle3eslipface_pair();
    let b = SourceId(1);
    assert!(nle3eslipstep_chord(&mut face, "Ctrl+period"));
    assert_eq!(twin.verb("slip 10"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(face.state.timeline.tracks[0].clips[1], Clip::new(b, SLIP_STEP, 10 + SLIP_STEP, 10), "the source window moved SLIP_STEP frames");
    assert!(nle3eslipstep_chord(&mut face, "Meta+period"));
    assert_eq!(twin.verb("slip 10"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert!(nle3eslipstep_chord(&mut face, "Ctrl+comma"));
    assert!(nle3eslipstep_chord(&mut face, "Meta+comma"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.verb("slip+10"));
    assert_eq!(face.state.timeline.tracks[0].clips[1], Clip::new(b, SLIP_STEP, 10 + SLIP_STEP, 10), "the word is the key's road");
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipstep: Ctrl+period = slip {SLIP_STEP}, Ctrl+comma = slip -{SLIP_STEP}");
}

/// Rule: `Ctrl+Shift+less` (GTK's name for Ctrl+<) is `slide -10` with both butted neighbours following; `Ctrl+Shift+greater`
/// takes it back; the Meta twin is the same. Fixture: V1 A[0,20)@0 B[0,10)@20 A[23,33)@30 (both of B's cuts butted).
#[test]
fn nle3eslipstep_ctrl_less_slides_ten_with_neighbours() {
    let (mut tl, src) = synth_fixture();
    let (a, b) = (SourceId(0), SourceId(1));
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 10, 20), Clip::new(a, 23, 33, 30)];
    let mut face = nlefaceexport_face(tl.clone(), src);
    face.state.select_at(0, 22).unwrap();
    let mut twin = EditorState::new(tl.clone());
    twin.select_at(0, 22).unwrap();
    assert!(nle3eslipstep_chord(&mut face, "Ctrl+Shift+less"));
    assert_eq!(twin.verb("slide -10"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(face.state.timeline.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 13, 33, 20)], "both neighbours follow");
    assert!(nle3eslipstep_chord(&mut face, "Ctrl+Shift+greater"));
    assert_eq!(face.state.timeline, tl);
    assert!(nle3eslipstep_chord(&mut face, "Meta+Shift+less"));
    assert_eq!(face.state.timeline, twin.timeline);
    assert!(nle3eslipstep_chord(&mut face, "Meta+Shift+greater"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipstep: Ctrl+Shift+less = slide -{SLIP_STEP}, the neighbours follow");
}

/// Rule: a coarse slip past the source's end is refused by the editor's name (`OutOfSource` through `Face::verb`'s
/// `{v}: {e}` road) and the timeline does not move. B[0,10) over a 50-tick source: four steps reach [40,50), the fifth is out.
#[test]
fn nle3eslipstep_slip_past_the_source_is_refused_by_name() {
    let (mut face, _twin, _tl) = nle3eslipface_pair();
    let b = SourceId(1);
    for _ in 0..4 {
        assert!(nle3eslipstep_chord(&mut face, "Ctrl+period"));
    }
    assert_eq!(face.state.timeline.tracks[0].clips[1], Clip::new(b, 40, 50, 10));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    let before = face.state.timeline.clone();
    assert!(nle3eslipstep_chord(&mut face, "Ctrl+period"), "the key is taken");
    assert_eq!(face.last_error.take(), Some(format!("slip+10: {}", EditError::OutOfSource)));
    assert_eq!(face.state.timeline, before);
    println!("nle3eslipstep: slip+10 at [40,50) -> {}", EditError::OutOfSource);
}

/// The eight chords are KEYS rows (no VERBS word, no button); the help names both chords of each word with a phrase; a
/// count other than SLIP_STEP is not a face word; SR737's one-frame `.` still slips exactly one frame.
#[test]
fn nle3eslipstep_help_and_the_one_frame_keys() {
    let chords = [
        ("Ctrl+comma", "Meta+comma", "slip-10"),
        ("Ctrl+period", "Meta+period", "slip+10"),
        ("Ctrl+Shift+less", "Meta+Shift+less", "slide-10"),
        ("Ctrl+Shift+greater", "Meta+Shift+greater", "slide+10"),
    ];
    let rows = help_rows();
    for (c, m, w) in chords {
        assert!(KEYS.contains(&(c, w)) && KEYS.contains(&(m, w)), "{w}");
        assert!(!VERBS.contains(&w), "{w}: a key's word, no button");
        let row = rows.iter().find(|r| r.0.split(" / ").any(|k| k == c)).expect("a help row");
        assert!(row.0.split(" / ").any(|k| k == m), "{:?}", row.0);
        assert_eq!(row.1, help_phrase(w));
        assert!(!row.1.is_empty() && row.1 != w, "{w}: a phrase, not the word");
    }
    let (mut face, _twin, tl) = nle3eslipface_pair();
    for v in ["slip+7", "slip+10x", "slide-010x", "slip10"] {
        assert!(!face.verb(v), "{v} is not a face word");
    }
    assert_eq!(face.state.timeline, tl);
    assert!(nle5drangekeys_press(&mut face, "."));
    assert_eq!(face.state.timeline.tracks[0].clips[1], Clip::new(SourceId(1), 1, 11, 10), "one frame, unchanged");
    println!("nle3eslipstep: help rows={} keys={}", rows.len(), KEYS.len());
}

// ---- NLE5DEXPORTMESSAGEAUDIO (LEDGER SR756): the result line and the refusal name the video and audio words (named tail block) ----

#[test]
fn nle5dexportmessageaudio_aac_rate_is_named_on_the_line() {
    let dir = nlefaceexport_dir("message-aac96");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png aac:96", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.take().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + aac:96 -> {}", dir.display())), "{line}");
    assert!(dir.join("audio.mp4").is_file() && !dir.join("audio.wav").exists(), "{line}");
    println!("nle5dexportmessageaudio: {line}");
}

#[test]
fn nle5dexportmessageaudio_unknown_audio_names_both_tables() {
    use stria::nle_export::{AUDIO_NAMES, VIDEO_NAMES};
    let root = nlefaceexport_dir("message-refused");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png flac", root.display())));
    let e = face.last_error.take().expect("the refusal");
    assert!(e.starts_with("export: unknown audio flac; the words are export [--all] [<dir>] ["), "{e}");
    for w in VIDEO_NAMES.iter().chain(AUDIO_NAMES.iter()) {
        assert!(e.contains(w), "{w} missing from {e}");
    }
    assert!(e.contains("aac[:KBPS]"), "{e}");
    assert!(!face.exporting() && !root.exists(), "a refused audio word makes nothing");
    assert!(face.verb(&format!("export {} png wav extra", root.display())));
    let u = face.last_error.take().expect("the usage refusal");
    assert_eq!(u, format!("export: usage: {}", &e["export: unknown audio flac; the words are ".len()..]), "one usage for both refusals");
    println!("nle5dexportmessageaudio: {e}");
}

#[test]
fn nle5dexportmessageaudio_running_job_names_its_audio() {
    let dir = nlefaceexport_dir("message-running");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert_eq!(face.export_audio(), None);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    assert_eq!(face.export_audio().as_deref(), Some("wav"));
    assert!(face.cancel_export());
    assert!(face.wait_export());
    assert_eq!(face.export_audio(), None);
    assert!(face.last_error.take().is_some_and(|l| l.starts_with("export: cancelled at 3/35 frames")));
    println!("nle5dexportmessageaudio: the paused job named wav, then none");
}

// ---- NLE3ESLIPDRAG (LEDGER SR760): a Ctrl / Cmd drag slips on the clip body, slides on its trim handle (named tail block) ----
use stria::nle_face::DragKind;

/// A press / release as the surface sends it, carrying modifier bits (bandy's `MOD_*`).
fn nle3eslipdrag_btn(down: bool, x: f64, y: f64, mods: u8) -> bandy::SMessage {
    bandy::SMessage::BrowserButton { down, x, y, mods, surface: 0 }
}

/// Ctrl-press `(x, y)`, move 40 px by `dx`, release (Ctrl or Meta by `mods`).
fn nle3eslipdrag_drag(face: &mut Face, x: f64, y: f64, dx: f64, mods: u8) {
    face.on(&nle3eslipdrag_btn(true, x, y, mods));
    face.on(&bandy::SMessage::BrowserMouseMove(x + dx, y, 0));
    face.on(&nle3eslipdrag_btn(false, x + dx, y, mods));
}

/// Rule: a Ctrl-press on B's body (SR737's pair: V1 A[13,23)@0 B[0,10)@10 A[23,33)@25, 8 px a tick) dragged 40 px is a
/// Slip of 5 ticks: during the drag the preview (`Drag::shown`) holds B's window at [5,15) while the committed timeline is
/// unchanged; the release equals a twin editor's `slip 5` (THE op, one commit); undo restores; the Meta (Cmd) press is the same.
#[test]
fn nle3eslipdrag_ctrl_drag_on_the_body_slips() {
    let (mut face, mut twin, tl) = nle3eslipface_pair();
    let b = SourceId(1);
    let l = face.layout();
    let (x, y) = l.point(0, 15);
    assert_eq!(l.tick_at(x + 40.0) - l.tick_at(x), 5, "40 px is 5 ticks at the face's zoom");
    face.on(&nle3eslipdrag_btn(true, x, y, bandy::MOD_CONTROL));
    assert_eq!(face.dragging().map(|d| (d.kind, d.idx)), Some((DragKind::Slip, 1)));
    face.on(&bandy::SMessage::BrowserMouseMove(x + 40.0, y, 0));
    let shown = face.dragging().and_then(|d| d.shown(&face.state)).map(|s| s.timeline.tracks[0].clips[1]);
    assert_eq!(shown, Some(Clip::new(b, 5, 15, 10)), "the preview shows the slipped source window");
    assert_eq!(face.state.timeline, tl, "nothing committed during the drag");
    face.on(&nle3eslipdrag_btn(false, x + 40.0, y, bandy::MOD_CONTROL));
    assert_eq!(twin.verb("slip 5"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(face.state.undo_depth(), 1);
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, tl);
    nle3eslipdrag_drag(&mut face, x, y, 40.0, bandy::MOD_SUPER);
    assert_eq!(face.state.timeline, twin.timeline, "Cmd is Ctrl's twin");
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipdrag: Ctrl-drag 40 px on B's body = slip 5");
}

/// Rule: a Ctrl-press on the selected B's in handle dragged 40 px is a Slide of 5 ticks (A's out edge follows), snapped
/// as Move snaps: B's out edge lands on A@25 (the guide) — a twin's `slide 5`.
#[test]
fn nle3eslipdrag_ctrl_drag_on_the_handle_slides() {
    let (mut face, mut twin, tl) = nle3eslipface_pair();
    let (a, b) = (SourceId(0), SourceId(1));
    let l = face.layout();
    let (x, y) = (l.x_of(10) as f64 + 1.0, l.point(0, 15).1);
    face.on(&nle3eslipdrag_btn(true, x, y, bandy::MOD_CONTROL));
    assert_eq!(face.dragging().map(|d| (d.kind, d.idx)), Some((DragKind::Slide, 1)));
    face.on(&bandy::SMessage::BrowserMouseMove(x + 40.0, y, 0));
    assert_eq!(face.dragging().map(|d| (d.delta, d.guide)), Some((5, Some(25))));
    face.on(&nle3eslipdrag_btn(false, x + 40.0, y, bandy::MOD_CONTROL));
    assert_eq!(twin.verb("slide 5"), Some(Ok(())));
    assert_eq!(face.state.timeline, twin.timeline);
    assert_eq!(&face.state.timeline.tracks[0].clips[..2], &[Clip::new(a, 13, 28, 0), Clip::new(b, 0, 10, 15)], "the neighbour follows");
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    println!("nle3eslipdrag: Ctrl-drag 40 px on B's in handle = slide 5");
}

/// Rule: a slip past the source (B[0,10) dragged 40 px left: src_in -5) is refused by name on the message line through
/// the drag's `{e}` road; the preview is None during it, and the timeline and undo depth do not move.
#[test]
fn nle3eslipdrag_slip_past_the_source_is_refused_by_name() {
    let (mut face, _twin, tl) = nle3eslipface_pair();
    let (x, y) = face.layout().point(0, 15);
    face.on(&nle3eslipdrag_btn(true, x, y, bandy::MOD_CONTROL));
    face.on(&bandy::SMessage::BrowserMouseMove(x - 40.0, y, 0));
    assert_eq!(face.dragging().map(|d| (d.kind, d.delta)), Some((DragKind::Slip, -5)));
    assert!(face.dragging().and_then(|d| d.shown(&face.state)).is_none(), "a refused slip previews nothing");
    face.on(&nle3eslipdrag_btn(false, x - 40.0, y, bandy::MOD_CONTROL));
    assert_eq!(face.last_error.take(), Some(format!("drag: {}", EditError::OutOfSource)));
    assert_eq!((&face.state.timeline, face.state.undo_depth()), (&tl, 0));
    println!("nle3eslipdrag: slip -5 at [0,10) -> {}", EditError::OutOfSource);
}

/// Rule: without Ctrl / Cmd the presses are today's: the body a Move (Alt alone the unsnapped Move, SR306), the handle a TrimIn.
#[test]
fn nle3eslipdrag_plain_presses_keep_move_and_trim() {
    let (mut face, _twin, _tl) = nle3eslipface_pair();
    let l = face.layout();
    let (x, y) = l.point(0, 15);
    face.on(&nle3eslipdrag_btn(true, x, y, 0));
    assert_eq!(face.dragging().map(|d| (d.kind, d.snap)), Some((DragKind::Move, true)));
    face.on(&bandy::SMessage::BrowserKey("Escape".into()));
    face.on(&nle3eslipdrag_btn(true, x, y, bandy::MOD_ALT));
    assert_eq!(face.dragging().map(|d| (d.kind, d.snap)), Some((DragKind::Move, false)));
    face.on(&bandy::SMessage::BrowserKey("Escape".into()));
    face.on(&nle3eslipdrag_btn(true, l.x_of(10) as f64 + 1.0, y, 0));
    assert_eq!(face.dragging().map(|d| d.kind), Some(DragKind::TrimIn));
    println!("nle3eslipdrag: plain body = Move, Alt body = unsnapped Move, plain handle = TrimIn");
}

// ---- STRIAINFOREELHOVER (LEDGER SR762): the message names the clip under the pointer (named tail block) ----

/// The labelled (or not) synth face with B (V1 clip 1) selected, and the face's pointer geometry.
fn striainforeelhover_face(labels: bool) -> (stria::nle_face::Face, stria::nle_face::Layout) {
    use stria::nle_face::{EditorState, Face, PixelOrder};
    let (tl, src) = stria::nle_face::synth_fixture();
    let mut face = Face::new(EditorState::new(tl), src, (320, 144), PixelOrder::Rgba, labels);
    face.state.select(0, 1).unwrap();
    let l = face.layout();
    (face, l)
}

/// A bare pointer move (no button), as the surface sends it and stria-view's `move:<x>:<y>` builds it.
fn striainforeelhover_move(face: &mut stria::nle_face::Face, x: f64, y: f64) -> bool {
    face.on(&bandy::SMessage::BrowserMouseMove(x, y, 0))
}

/// Rule: the pointer resting over an unselected clip makes the message (and the witness's reel line) that clip's
/// `<reel>: <summary>`; the ruler, an empty track spot and the selected clip itself give the selected clip's line back; an
/// error still wins; the message row's paint follows.
#[test]
fn striainforeelhover_message_names_the_clip_under_the_pointer() {
    use stria::nle_face::Hit;
    let (mut face, l) = striainforeelhover_face(true);
    let (a, b) = (format!("A: {}", striainforeelhover_summary(&face, 0)), format!("B: {}", striainforeelhover_summary(&face, 1)));
    let row_y = l.tracks_y as f64 + 10.0;
    let at = |t: i64| l.x_of(t) as f64 + 0.5;
    let tl = face.state.timeline.clone();
    assert!(matches!(l.hit(&tl, at(5), row_y), Hit::Clip(0, 0, _)));
    assert!(matches!(l.hit(&tl, at(5), l.ruler_y as f64 + 1.0), Hit::Ruler(_)));
    assert!(matches!(l.hit(&tl, at(15), row_y), Hit::Clip(0, 1, _)));
    assert!(matches!(l.hit(&tl, at(22), row_y), Hit::Track(0, _)));
    assert_eq!(face.message_text().as_deref(), Some(b.as_str()));
    let selected = face.paint();
    assert!(!striainforeelhover_move(&mut face, at(5), row_y), "entering A asks no repaint"); assert!(striainforeelhoverdelay_dwell(&mut face), "the crossing tick repaints"); // STRIAINFOREELHOVERDELAY (SR789): A's line after HOVER_DWELL ticks
    assert_eq!(face.hovered_clip(), Some((0, 0)));
    assert_eq!(face.message_text().as_deref(), Some(a.as_str()));
    assert_eq!(face.reel_line().as_deref(), Some(a.as_str()), "the witness's reel follows the hover");
    assert_ne!(face.paint(), selected, "the message row shows A's line");
    assert!(!striainforeelhover_move(&mut face, at(6), row_y), "still over A: no repaint");
    face.last_error = Some("split: no such clip".into());
    assert_eq!(face.message_text().as_deref(), Some("split: no such clip"), "an error wins over the hover");
    face.last_error = None;
    assert!(striainforeelhover_move(&mut face, at(5), l.ruler_y as f64 + 1.0));
    assert_eq!((face.hovered_clip(), face.message_text()), (None, Some(b.clone())), "the ruler");
    assert_eq!(face.paint(), selected, "back to the selected clip's paint");
    striainforeelhover_move(&mut face, at(5), row_y); striainforeelhoverdelay_dwell(&mut face); // STRIAINFOREELHOVERDELAY (SR789): dwell on A so leaving it repaints
    assert!(striainforeelhover_move(&mut face, at(15), row_y));
    assert_eq!((face.hovered_clip(), face.message_text()), (None, Some(b.clone())), "the selected clip itself");
    striainforeelhover_move(&mut face, at(5), row_y); striainforeelhoverdelay_dwell(&mut face); // STRIAINFOREELHOVERDELAY (SR789): dwell on A so leaving it repaints
    assert!(striainforeelhover_move(&mut face, at(22), row_y));
    assert_eq!((face.hovered_clip(), face.message_text()), (None, Some(b.clone())), "an empty track spot");
    println!("striainforeelhover: hover={a} selected={b}");
}

/// Rule: while a drag is live the message keeps the selected clip's line (no flicker as the drag crosses other clips).
#[test]
fn striainforeelhover_a_live_drag_keeps_the_selected_line() {
    let (mut face, l) = striainforeelhover_face(true);
    let b = format!("B: {}", striainforeelhover_summary(&face, 1));
    let (row_y, at) = (l.tracks_y as f64 + 10.0, |t: i64| l.x_of(t) as f64 + 0.5);
    face.on(&bandy::SMessage::BrowserButton { down: true, x: at(15), y: row_y, mods: 0, surface: 0 });
    assert!(face.dragging().is_some(), "a press on B's body begins a drag");
    striainforeelhover_move(&mut face, at(5), row_y);
    assert!(face.dragging().is_some());
    assert_eq!((face.hovered_clip(), face.message_text()), (None, Some(b)));
}

/// Rule: a labels-off face paints no message, so a move over another clip asks no repaint and the paint is byte-identical.
#[test]
fn striainforeelhover_labels_off_is_unchanged() {
    let (mut face, l) = striainforeelhover_face(false);
    let before = face.paint();
    assert!(!striainforeelhover_move(&mut face, l.x_of(5) as f64 + 0.5, l.tracks_y as f64 + 10.0));
    assert_eq!(face.hovered_clip(), Some((0, 0)));
    assert_eq!(face.paint(), before);
}

/// The reel summary of V1 clip `i`'s source, as `Sources::summary` gives it (the face's own sources are private: a fresh
/// synth fixture opens the same bytes).
fn striainforeelhover_summary(face: &stria::nle_face::Face, i: usize) -> String {
    let (_, src) = stria::nle_face::synth_fixture();
    src.summary(face.state.timeline.tracks[0].clips[i].src).unwrap()
}

// ---- NLE5DEXPORTMESSAGEDURATION (LEDGER SR775): the export's wall time on the result line (named tail block) ----

/// The wall-time grammar of `stria::nle_face::wall_words`: `D.D s` (under 10 s), `S s` (10..59), `M min SS s` (1..59
/// minutes), `H h MM min` (an hour or more).
fn nle5dexportmessageduration_grammar(t: &str) -> bool {
    let two = |x: &str| x.len() == 2 && x.parse::<u32>().is_ok_and(|n| n < 60);
    let num = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    match nle5dexportmessagerate_unrated(t).unwrap_or("?").split(' ').collect::<Vec<_>>().as_slice() { // NLE5DEXPORTMESSAGERATE (SR785): an optional ` (<r> fps)` tail
        [x, "s"] => match x.split_once('.') {
            Some((a, b)) => num(a) && a.parse::<u32>().is_ok_and(|n| n < 10) && b.len() == 1 && num(b),
            None => num(*x) && x.parse::<u32>().is_ok_and(|n| (10..60).contains(&n)),
        },
        [m, "min", ss, "s"] => num(*m) && m.parse::<u32>().is_ok_and(|n| (1..60).contains(&n)) && two(*ss),
        [h, "h", mm, "min"] => num(*h) && h.parse::<u32>().is_ok_and(|n| n >= 1) && two(*mm),
        _ => false,
    }
}

/// A finished export's result line without its ` in <t>` (the last ` in ` before ` -> <dir>`), the time checked against
/// the grammar; panics when the line carries none (every finished line does).
fn nle5dexportmessageduration_unwalled(line: &str) -> String {
    let arrow = line.rfind(" -> ").unwrap_or_else(|| panic!("no ` -> <dir>` in {line}"));
    let head = &line[..arrow];
    let i = head.rfind(" in ").unwrap_or_else(|| panic!("no ` in <t>` in {line}"));
    let t = &head[i + 4..];
    assert!(nle5dexportmessageduration_grammar(t), "{t:?} is not a wall time in {line}");
    format!("{}{}", &head[..i], &line[arrow..])
}

#[test]
fn nle5dexportmessageduration_wall_words_kat() {
    use stria::nle_face::wall_words;
    use std::time::Duration;
    let ms = Duration::from_millis;
    for (d, want) in [
        (ms(0), "0.0 s"),
        (ms(800), "0.8 s"),
        (ms(9_999), "9.9 s"),
        (ms(10_000), "10 s"),
        (ms(12_400), "12 s"),
        (ms(59_900), "59 s"),
        (ms(60_000), "1 min 00 s"),
        (ms(65_000), "1 min 05 s"),
        (ms(3_599_900), "59 min 59 s"),
        (ms(3_600_000), "1 h 00 min"),
        (ms(3_720_000), "1 h 02 min"),
        (ms(90_000_000), "25 h 00 min"),
    ] {
        assert_eq!(wall_words(d), want, "{d:?}");
        assert!(nle5dexportmessageduration_grammar(want), "{want}");
    }
    for bad in ["10.0 s", "60 s", "1 min 5 s", "0 min 05 s", "0 h 02 min", "12s", "1 h 2 min"] {
        assert!(!nle5dexportmessageduration_grammar(bad), "{bad}");
    }
    println!("nle5dexportmessageduration: wall_words 12 KAT rows, 7 refused shapes");
}

#[test]
fn nle5dexportmessageduration_finished_line_names_its_time() {
    let dir = nlefaceexport_dir("duration-png");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.clone().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && line.contains(" bytes, png + wav in "), "{line}");
    assert!(line.ends_with(&format!(" -> {}", dir.display())), "{line}");
    assert!(nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + wav -> {}", dir.display())), "{line}");
    let standing = face.paint();
    face.last_error = None;
    assert_eq!(face.paint(), standing, "labels off: the message paints nothing");
    println!("nle5dexportmessageduration: {line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nle5dexportmessageduration_refusals_carry_no_time() {
    let has_time = |l: &str| l.match_indices(" in ").any(|(i, _)| l[i + 4..].starts_with(|c: char| c.is_ascii_digit()));
    let dir = nlefaceexport_dir("duration-refused");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png wav extra", dir.display())));
    let usage = face.last_error.take().expect("the usage refusal");
    assert!(usage.starts_with("export: usage: ") && !has_time(&usage), "{usage}");
    assert!(face.verb(&format!("export {} gif", dir.display())));
    let fmt = face.last_error.take().expect("the format refusal");
    assert!(fmt.starts_with("export: unknown format gif") && !has_time(&fmt), "{fmt}");
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = face.last_error.take().expect("the cancel line");
    assert_eq!(cancel, format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display()));
    assert!(!has_time(&cancel), "{cancel}");
    println!("nle5dexportmessageduration: usage / unknown format / cancel carry no wall time");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- NLE5DEXPORTMESSAGERATE (LEDGER SR785): the export's frames per second on the result line (named tail block) ----

/// The rate grammar of `stria::nle_face::rate_words`: `N fps` (a whole number, 100 or more) or `A.D fps` (A under 100,
/// one decimal digit), no leading zeros.
fn nle5dexportmessagerate_grammar(r: &str) -> bool {
    let num = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()) && (x == "0" || !x.starts_with('0'));
    let Some(n) = nle5dexportmessageraterealtime_unmultiplied(r).strip_suffix(" fps") else { return false }; // NLE5DEXPORTMESSAGERATEREALTIME (SR794): an optional `, <m>x` tail
    match n.split_once('.') {
        Some((a, d)) => num(a) && a.parse::<u32>().is_ok_and(|v| v < 100) && d.len() == 1 && num(d),
        None => num(n) && n.parse::<u64>().is_ok_and(|v| v >= 100),
    }
}

/// A wall time with its optional ` (<rate>)` tail split off: no ` (` gives `t`; `<wall> (<rate>)` with a rate in the
/// grammar gives `<wall>`; anything else `None`.
fn nle5dexportmessagerate_unrated(t: &str) -> Option<&str> {
    match t.split_once(" (") {
        None => Some(t),
        Some((w, r)) => r.strip_suffix(')').filter(|r| nle5dexportmessagerate_grammar(r)).map(|_| w),
    }
}

#[test]
fn nle5dexportmessagerate_rate_words_kat() {
    use stria::nle_face::rate_words;
    use std::time::Duration;
    let (ms, us) = (Duration::from_millis, Duration::from_micros);
    let rows = [
        (35, ms(800), "43.8 fps"),
        (1000, ms(2_000), "500 fps"),
        (3, ms(1_000), "3.0 fps"),
        (120, ms(1_000), "120 fps"),
        (999, ms(10_000), "99.9 fps"),
        (1999, ms(20_000), "100 fps"),
        (1, ms(3_000), "0.3 fps"),
        (1, ms(1), "1000 fps"),
    ];
    for (f, d, want) in rows {
        assert_eq!(rate_words(f, d, (0, 1)).as_deref(), Some(want), "{f} frames in {d:?}"); // NLE5DEXPORTMESSAGERATEREALTIME (SR794): no rate, no multiple
        assert!(nle5dexportmessagerate_grammar(want), "{want}");
    }
    let nones = [(0, ms(800)), (10, ms(0)), (10, us(999))];
    for (f, d) in nones {
        assert_eq!(rate_words(f, d, (0, 1)), None, "{f} frames in {d:?}"); // NLE5DEXPORTMESSAGERATEREALTIME (SR794)
    }
    let bad = ["044 fps", "99 fps", "100.0 fps", "3 fps", "3.25 fps", "43.8fps"];
    for b in bad {
        assert!(!nle5dexportmessagerate_grammar(b), "{b}");
    }
    assert!(nle5dexportmessageduration_grammar("0.8 s (43.8 fps)") && !nle5dexportmessageduration_grammar("0.8 s (99 fps)"));
    println!("nle5dexportmessagerate: rate_words {} KAT rows, {} None, {} refused shapes", rows.len(), nones.len(), bad.len());
}

#[test]
fn nle5dexportmessagerate_finished_line_names_its_rate() {
    let dir = nlefaceexport_dir("rate-png");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.clone().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && line.contains(" bytes, png + wav in "), "{line}");
    let arrow = line.rfind(" -> ").expect("the dir");
    let head = &line[..arrow];
    let t = &head[head.rfind(" in ").expect("the time") + 4..];
    let (wall, rate) = t.split_once(" (").unwrap_or_else(|| panic!("no ` (<r> fps)` in {line}"));
    assert!(rate.strip_suffix(')').is_some_and(nle5dexportmessagerate_grammar), "{rate:?} is not a rate in {line}");
    assert!(nle5dexportmessageduration_grammar(wall), "{wall:?} in {line}");
    assert!(nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + wav -> {}", dir.display())), "{line}");
    let standing = face.paint();
    face.last_error = None;
    assert_eq!(face.paint(), standing, "labels off: the message paints nothing");
    println!("nle5dexportmessagerate: {line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nle5dexportmessagerate_refusals_carry_no_rate() {
    let dir = nlefaceexport_dir("rate-refused");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png wav extra", dir.display())));
    let usage = face.last_error.take().expect("the usage refusal");
    assert!(usage.starts_with("export: usage: ") && !usage.contains(" fps)"), "{usage}");
    assert!(face.verb(&format!("export {} gif", dir.display())));
    let fmt = face.last_error.take().expect("the format refusal");
    assert!(fmt.starts_with("export: unknown format gif") && !fmt.contains(" fps)"), "{fmt}");
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = face.last_error.take().expect("the cancel line");
    assert_eq!(cancel, format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display()));
    assert!(!cancel.contains(" fps)"), "{cancel}");
    println!("nle5dexportmessagerate: usage / unknown format / cancel carry no rate");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- STRIAINFOREELHOVERDELAY (LEDGER SR789): a dwell of HOVER_DWELL face ticks before the hover line replaces the selected one (named tail block) ----

/// `HOVER_DWELL` face ticks; true when every tick but the last asked no repaint and the last (the crossing) did.
fn striainforeelhoverdelay_dwell(face: &mut stria::nle_face::Face) -> bool {
    let ticks: Vec<bool> = (0..stria::nle_face::HOVER_DWELL).map(|_| face.tick()).collect();
    ticks.last() == Some(&true) && ticks[..ticks.len() - 1].iter().all(|t| !t)
}

/// Rule: the hover line shows only after the pointer has stood `HOVER_DWELL` face ticks on the same clip: until then the
/// selected clip's line stands and no tick repaints; the crossing tick repaints once; a move off a dwelt clip gives the
/// selected line back at once and repaints; an error still wins over a dwelt hover.
#[test]
fn striainforeelhoverdelay_the_hover_line_waits_for_the_dwell() {
    use stria::nle_face::HOVER_DWELL;
    let (mut face, l) = striainforeelhover_face(true);
    let (a, b) = (format!("A: {}", striainforeelhover_summary(&face, 0)), format!("B: {}", striainforeelhover_summary(&face, 1)));
    let (row_y, at) = (l.tracks_y as f64 + 10.0, |t: i64| l.x_of(t) as f64 + 0.5);
    assert!(!striainforeelhover_move(&mut face, at(5), row_y), "entering A asks no repaint");
    assert_eq!(face.hovered_clip(), Some((0, 0)));
    assert!(face.hover_pending(), "the clock runs while the dwell counts");
    for n in 1..HOVER_DWELL {
        assert!(!face.tick(), "tick {n}: no repaint");
        assert_eq!(face.message_text().as_deref(), Some(b.as_str()), "tick {n}: still the selected line");
    }
    assert!(face.tick(), "the crossing tick repaints");
    assert_eq!((face.hover_dwelt(), face.message_text()), (Some((0, 0)), Some(a.clone())));
    assert!(!face.hover_pending(), "dwelt: the clock may stop");
    assert!(!face.tick(), "a further tick asks nothing");
    assert_eq!(face.reel_line().as_deref(), Some(a.as_str()));
    face.last_error = Some("split: no such clip".into());
    assert_eq!(face.message_text().as_deref(), Some("split: no such clip"), "an error wins over a dwelt hover");
    face.last_error = None;
    assert!(striainforeelhover_move(&mut face, at(5), l.ruler_y as f64 + 1.0), "a dwelt hover ends: repaint");
    assert_eq!(face.message_text().as_deref(), Some(b.as_str()), "the ruler: the selected line at once");
    println!("striainforeelhoverdelay: dwell={HOVER_DWELL} ticks (320 ms at 25 fps) hover={a} selected={b}");
}

/// Rule: a change of the hovered clip resets the count: A -> B (the selected clip: no hover) -> A within the dwell never
/// shows A, and the count restarts at the second entry.
#[test]
fn striainforeelhoverdelay_a_change_resets_the_count() {
    use stria::nle_face::HOVER_DWELL;
    let (mut face, l) = striainforeelhover_face(true);
    let b = format!("B: {}", striainforeelhover_summary(&face, 1));
    let (row_y, at) = (l.tracks_y as f64 + 10.0, |t: i64| l.x_of(t) as f64 + 0.5);
    for x in [at(5), at(15), at(5)] {
        assert!(!striainforeelhover_move(&mut face, x, row_y), "no dwelt hover ends: no repaint");
        for _ in 1..HOVER_DWELL {
            assert!(!face.tick());
            assert_eq!(face.message_text().as_deref(), Some(b.as_str()));
        }
    }
    assert!(face.tick(), "HOVER_DWELL ticks after the second entry");
    assert_eq!(face.hover_dwelt(), Some((0, 0)));
}

/// Rule: a labels-off face asks no repaint on any tick and paints byte-identically, while the witness's reel line still
/// follows the dwell.
#[test]
fn striainforeelhoverdelay_labels_off_is_unchanged() {
    use stria::nle_face::HOVER_DWELL;
    let (mut face, l) = striainforeelhover_face(false);
    let before = face.paint();
    let b = format!("B: {}", striainforeelhover_summary(&face, 1));
    assert!(!striainforeelhover_move(&mut face, l.x_of(5) as f64 + 0.5, l.tracks_y as f64 + 10.0));
    assert!(!face.hover_pending(), "labels off: the clock stays off");
    for _ in 1..HOVER_DWELL {
        assert!(!face.tick());
    }
    assert_eq!(face.reel_line().as_deref(), Some(b.as_str()));
    assert!(!face.tick(), "labels off: the crossing asks no repaint");
    assert_eq!(face.hover_dwelt(), Some((0, 0)));
    assert_eq!(face.reel_line().map(|s| s.starts_with("A: ")), Some(true), "the witness follows the dwell");
    assert_eq!(face.paint(), before);
}

/// Rule: a change under a resting pointer with no move is seen at the next tick: selecting the dwelt clip A leaves no
/// hover (the line is A's as the selection), and selecting B again restarts the count rather than reusing a stale one.
#[test]
fn striainforeelhoverdelay_a_select_under_the_pointer_leaves_no_stale_count() {
    let (mut face, l) = striainforeelhover_face(true);
    let (a, b) = (format!("A: {}", striainforeelhover_summary(&face, 0)), format!("B: {}", striainforeelhover_summary(&face, 1)));
    striainforeelhover_move(&mut face, l.x_of(5) as f64 + 0.5, l.tracks_y as f64 + 10.0);
    assert!(striainforeelhoverdelay_dwell(&mut face));
    face.state.select(0, 0).unwrap();
    assert_eq!((face.hovered_clip(), face.message_text()), (None, Some(a)), "A selected: no hover, A's line");
    face.tick();
    face.state.select(0, 1).unwrap();
    assert_eq!(face.hover_dwelt(), None, "the count was cleared at the tick that saw no hover");
    assert_eq!(face.message_text().as_deref(), Some(b.as_str()));
    assert!(striainforeelhoverdelay_dwell(&mut face), "the dwell counts again from 1");
}

// ---- NLE5DEXPORTMESSAGERATEREALTIME (LEDGER SR794): the export's speed as a multiple of real time (named tail block) ----

/// The multiple grammar of `stria::nle_face::realtime_words`: `Nx` (a whole number, 10 or more), `A.Dx` (A 1..9, one
/// decimal digit) or `0.DDx` (two decimal digits), no leading zeros.
fn nle5dexportmessageraterealtime_grammar(m: &str) -> bool {
    let num = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()) && (x == "0" || !x.starts_with('0'));
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let Some(n) = m.strip_suffix('x') else { return false };
    match n.split_once('.') {
        None => num(n) && n.parse::<u64>().is_ok_and(|v| v >= 10),
        Some((a, d)) if d.len() == 1 => num(a) && a.parse::<u32>().is_ok_and(|v| (1..10).contains(&v)) && digits(d),
        Some((a, d)) => a == "0" && d.len() == 2 && digits(d),
    }
}

/// A rate with its optional `, <m>x` tail split off when the tail is in the grammar; else the rate as given.
fn nle5dexportmessageraterealtime_unmultiplied(r: &str) -> &str {
    match r.split_once(", ") {
        Some((h, m)) if nle5dexportmessageraterealtime_grammar(m) => h,
        _ => r,
    }
}

#[test]
fn nle5dexportmessageraterealtime_kat() {
    use stria::nle_face::{rate_words, realtime_words};
    use std::time::Duration;
    let (ms, us) = (Duration::from_millis, Duration::from_micros);
    let rows = [
        (35, ms(800), (25, 1), "1.8x"),
        (1000, ms(2_000), (25, 1), "20x"),
        (10, ms(1_000), (25, 1), "0.40x"),
        (30, ms(1_001), (30_000, 1_001), "1.0x"),
        (19, ms(2_000), (1, 1), "9.5x"),
        (999, ms(100_000), (1, 1), "10x"),
    ];
    for (f, d, fps, want) in rows {
        assert_eq!(realtime_words(f, d, fps).as_deref(), Some(want), "{f} frames in {d:?} at {fps:?}");
        assert!(nle5dexportmessageraterealtime_grammar(want), "{want}");
    }
    let nones = [(0, ms(800), (25, 1)), (35, ms(800), (25, 0)), (35, ms(800), (0, 1)), (35, us(999), (25, 1))];
    for (f, d, fps) in nones {
        assert_eq!(realtime_words(f, d, fps), None, "{f} frames in {d:?} at {fps:?}");
    }
    assert_eq!(rate_words(35, ms(800), (25, 1)).as_deref(), Some("43.8 fps, 1.8x"));
    assert_eq!(rate_words(35, ms(800), (25, 0)).as_deref(), Some("43.8 fps"), "no rate: the fps alone");
    let bad = ["01.8x", "1.80x", "10.0x", "9x", "0.4x", "1.8 x"];
    for b in bad {
        assert!(!nle5dexportmessageraterealtime_grammar(b), "{b}");
    }
    assert!(nle5dexportmessagerate_grammar("43.8 fps, 1.8x") && !nle5dexportmessagerate_grammar("43.8 fps, 1.80x"));
    assert!(nle5dexportmessageduration_grammar("0.8 s (43.8 fps, 1.8x)") && !nle5dexportmessageduration_grammar("0.8 s (43.8 fps, 9x)"));
    println!("nle5dexportmessageraterealtime: realtime_words {} KAT rows, {} None, {} refused shapes", rows.len(), nones.len(), bad.len());
}

#[test]
fn nle5dexportmessageraterealtime_finished_line_names_its_multiple() {
    let dir = nlefaceexport_dir("realtime-png");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png", dir.display())));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    assert!(face.wait_export());
    let line = face.last_error.clone().expect("the message line");
    assert!(line.starts_with("export: 35 frames, ") && line.contains(" bytes, png + wav in "), "{line}");
    let arrow = line.rfind(" -> ").expect("the dir");
    let head = &line[..arrow];
    let t = &head[head.rfind(" in ").expect("the time") + 4..];
    let (wall, paren) = t.split_once(" (").unwrap_or_else(|| panic!("no ` (<r> fps, <m>x)` in {line}"));
    let (rate, m) = paren.strip_suffix(')').and_then(|p| p.split_once(", ")).unwrap_or_else(|| panic!("no `, <m>x` in {line}"));
    assert!(nle5dexportmessagerate_grammar(rate) && rate.ends_with(" fps"), "{rate:?} is not a rate in {line}");
    assert!(nle5dexportmessageraterealtime_grammar(m), "{m:?} is not a multiple in {line}");
    assert!(nle5dexportmessageduration_grammar(wall), "{wall:?} in {line}");
    assert!(nle5dexportmessageduration_unwalled(&line).ends_with(&format!(" bytes, png + wav -> {}", dir.display())), "{line}");
    let standing = face.paint();
    face.last_error = None;
    assert_eq!(face.paint(), standing, "labels off: the message paints nothing");
    println!("nle5dexportmessageraterealtime: {line}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nle5dexportmessageraterealtime_refusals_carry_none() {
    let dir = nlefaceexport_dir("realtime-refused");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert!(face.verb(&format!("export {} png wav extra", dir.display())));
    let usage = face.last_error.take().expect("the usage refusal");
    assert!(usage.starts_with("export: usage: ") && !usage.contains("x)"), "{usage}");
    assert!(face.verb(&format!("export {} gif", dir.display())));
    let fmt = face.last_error.take().expect("the format refusal");
    assert!(fmt.starts_with("export: unknown format gif") && !fmt.contains("x)"), "{fmt}");
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = face.last_error.take().expect("the cancel line");
    assert_eq!(cancel, format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display()));
    println!("nle5dexportmessageraterealtime: usage / unknown format / cancel carry no multiple");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- NLE5DEXPORTMESSAGEETA (LEDGER SR796): a running export's remaining time from the rate so far (named tail block) ----

#[test]
fn nle5dexportmessageeta_eta_words_kat() {
    use stria::nle_face::{eta_secs, eta_words};
    use std::time::Duration;
    let (s, ms, us) = (Duration::from_secs, Duration::from_millis, Duration::from_micros);
    let rows = [
        (10, 35, s(2), "~5 s"),
        (1, 100, s(1), "~1:39"),
        (1, 10_000, s(1), "~2:46:39"),
        (35, 35, s(2), "~0 s"),
        (1, 2, ms(400), "~0 s"),
        (1, 2, ms(600), "~1 s"),
        (1, 2, ms(59_600), "~1:00"),
        (1, 2, ms(3_599_500), "~1:00:00"),
    ];
    for (d, t, e, want) in rows {
        assert_eq!(eta_words(d, t, e).as_deref(), Some(want), "eta_words({d}, {t}, {e:?})");
    }
    let nones = [(0, 35, s(2)), (10, 35, Duration::ZERO), (10, 35, us(999))];
    for (d, t, e) in nones {
        assert_eq!(eta_words(d, t, e), None, "eta_words({d}, {t}, {e:?}): no estimate yet");
    }
    assert_eq!(eta_secs(ms(1_500)), 2);
    assert_eq!(eta_secs(ms(1_499)), 1);
    println!("nle5dexportmessageeta: eta_words {} KAT rows, {} None, eta_secs half up", rows.len(), nones.len());
}

#[test]
fn nle5dexportmessageeta_export_eta_runs_only_while_exporting() {
    use stria::nle_face::eta_words;
    use std::time::Duration;
    let dir = nlefaceexport_dir("eta-running");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    assert_eq!(face.export_eta(), None, "no export: no eta");
    let t0 = std::time::Instant::now();
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    std::thread::sleep(Duration::from_millis(2));
    let e1 = face.export_eta().expect("an eta while the paused job runs");
    assert!(e1 >= Duration::from_millis(2) * 32 / 3, "{e1:?}: at least 32 frames x 2 ms / 3");
    assert!(e1 <= t0.elapsed() * 32 / 3, "{e1:?}: at most the rate since before the job started");
    assert!(eta_words(3, 35, t0.elapsed()).is_some_and(|w| w.starts_with('~')));
    std::thread::sleep(Duration::from_millis(2));
    let e2 = face.export_eta().expect("still running");
    assert!(e2 >= e1, "{e2:?} < {e1:?}: paused, done is fixed and the elapsed grows");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    assert_eq!(face.export_eta(), None, "finished: no eta");
    let cancel = face.last_error.take().expect("the cancel line");
    assert_eq!(cancel, format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display()));
    println!("nle5dexportmessageeta: paused at 3/35 the eta read {e1:?} then {e2:?}, none after");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nle5dexportmessageeta_labels_off_paint_is_unmoved() {
    use std::time::Duration;
    let dir = nlefaceexport_dir("eta-paint");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    std::thread::sleep(Duration::from_millis(2));
    let (e1, a) = (face.export_eta(), face.paint());
    std::thread::sleep(Duration::from_millis(5));
    let (e2, b) = (face.export_eta(), face.paint());
    assert!(e1.is_some() && e2 > e1, "{e1:?} -> {e2:?}: the eta moved");
    assert_eq!(a, b, "labels off: the eta paints nothing; the band is the fraction only");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    println!("nle5dexportmessageeta: labels-off paint byte-identical across eta {e1:?} -> {e2:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- NLE5DEXPORTMESSAGEETABAND (LEDGER SR803): the running export's line on the message line (named tail block) ----

#[test]
fn nle5dexportmessageetaband_export_line_kat() {
    use stria::nle_face::export_line;
    let rows = [
        (3, 35, Some("~12 s"), "export: 3 / 35 ~12 s"),
        (0, 35, None, "export: 0 / 35"),
        (35, 35, Some("~0 s"), "export: 35 / 35 ~0 s"),
        (0, 0, None, "export: starting"),
    ];
    for (d, t, e, want) in rows {
        assert_eq!(export_line(d, t, e.map(String::from)), want, "export_line({d}, {t}, {e:?})");
    }
    println!("nle5dexportmessageetaband: export_line {} KAT rows", rows.len());
}

/// The eta part of a running line: `<n> s`, `m:ss` or `h:mm:ss` (SR796's `eta_words` grades without the tilde).
fn nle5dexportmessageetaband_eta_shaped(tail: &str) -> bool {
    match tail.strip_suffix(" s") {
        Some(n) => !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()),
        None => !tail.is_empty() && tail.contains(':') && tail.bytes().all(|b| b.is_ascii_digit() || b == b':'),
    }
}

#[test]
fn nle5dexportmessageetaband_paused_face_reads_the_export_line() {
    use std::time::Duration;
    let dir = nlefaceexport_dir("etaband-line");
    let (tl, src) = synth_fixture();
    let reel = format!("A: {}", src.summary(SourceId(0)).unwrap());
    let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, true);
    let l = face.layout().with_message(true); // fold fix: the paint layout carries the message row (STRIAINFOREELSTRIP SR747)
    assert!(l.message_h > 0, "labels on: the message row exists");
    let strip = |px: &[u8]| -> Vec<u8> {
        let mut out = Vec::new();
        for y in l.message_y..l.message_y + l.message_h {
            let row = (y * l.w) as usize * 4;
            out.extend_from_slice(&px[row..row + 64 * 4]);
        }
        out
    };
    face.state.select(0, 0).unwrap();
    assert_eq!(face.message_text().as_deref(), Some(reel.as_str()));
    let before = strip(&face.paint());
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    std::thread::sleep(Duration::from_millis(2));
    let line = face.message_text().expect("the running export's line");
    let tail = line.strip_prefix("export: 3 / 35 ~").unwrap_or_else(|| panic!("{line}: the export wins over the selected reel"));
    assert!(nle5dexportmessageetaband_eta_shaped(tail), "{line}: the eta part");
    assert_ne!(strip(&face.paint()), before, "the export line inks the message row");
    face.last_error = Some("split: no such clip".into());
    assert_eq!(face.message_text().as_deref(), Some("split: no such clip"), "an error wins over the export");
    assert_eq!(face.last_error.take().as_deref(), Some("split: no such clip"));
    assert!(face.message_text().is_some_and(|m| m.starts_with("export: 3 / 35 ~")), "the export line again");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display());
    assert_eq!(face.message_text(), Some(cancel.clone()), "the finished line (SR694's cancel) wins after the job");
    assert_eq!(face.last_error.take(), Some(cancel));
    assert_eq!(face.message_text().as_deref(), Some(reel.as_str()), "after the cancel line: SR743's reel line");
    let _ = std::fs::remove_dir_all(&dir);

    // Labels off: the message row paints nothing, so the paused paint is the idle paint outside the band rows.
    let odir = nlefaceexport_dir("etaband-off");
    let (tl, src) = synth_fixture();
    let mut off = nlefaceexport_face(tl, src);
    let lo = off.layout();
    let idle = off.paint();
    off.export_paused_at(&odir, "png", 3).unwrap();
    nlefaceexport_until(&off, (3, 35));
    std::thread::sleep(Duration::from_millis(2));
    assert!(off.message_text().is_some_and(|m| m.starts_with("export: 3 / 35 ~")));
    let shown = off.paint();
    let band = (lo.tracks_y - stria::nle_face::EXPORT_BAND_H)..lo.tracks_y;
    for y in (0..lo.h).filter(|y| !band.contains(y)) {
        let r = (y * lo.w * 4) as usize..((y + 1) * lo.w * 4) as usize;
        assert_eq!(&shown[r.clone()], &idle[r], "labels off: row {y} unmoved by the export line");
    }
    assert!(off.cancel_export() && off.wait_export());
    let _ = std::fs::remove_dir_all(&odir);
    println!("nle5dexportmessageetaband: paused line \"{line}\"; error wins; cancel then the reel line; labels off unmoved");
}

#[test]
fn nle5dexportmessageetaband_tick_repaints_when_the_eta_word_moves() {
    use std::time::Duration;
    let dir = nlefaceexport_dir("etaband-tick");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    std::thread::sleep(Duration::from_millis(2));
    face.export_tick();
    let w = face.message_text().expect("the running line");
    let t0 = std::time::Instant::now();
    while face.message_text().as_ref() == Some(&w) {
        assert!(t0.elapsed() < Duration::from_secs(10), "the paused eta never moved past {w}");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(face.export_progress(), Some((3, 35)), "done never moved");
    assert!(face.export_tick(), "the eta word moved with done fixed: the tick repaints");
    let moved = face.message_text();
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let _ = face.last_error.take();
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetaband: tick repaints {w} -> {moved:?} at 3/35");
}

// ---- NLE5DEXPORTMESSAGEETASMOOTH (LEDGER SR808): a time-based EMA of the export rate for the eta (named tail block) ----

#[test]
fn nle5dexportmessageetasmooth_eta_of_rate_kat() {
    use stria::nle_face::eta_of_rate;
    use std::time::Duration;
    let e = eta_of_rate(32, 10.0, Duration::ZERO).expect("32 frames at 10 fps");
    assert_eq!(e.as_millis(), 3200, "{e:?}: 32 / 10 = 3.2 s");
    assert_eq!(eta_of_rate(0, 10.0, Duration::ZERO), Some(Duration::ZERO), "nothing left: no time left");
    for r in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(eta_of_rate(32, r, Duration::ZERO), None, "rate {r}: no estimate");
    }
    println!("nle5dexportmessageetasmooth: eta_of_rate 32 @ 10 fps = {e:?}; rate 0 / negative / NaN / inf -> None");
}

#[test]
fn nle5dexportmessageetasmooth_ema_step_kat() {
    use stria::nle_face::{ETA_TAU, ema_step};
    let one = ema_step(0.0, 1.0, ETA_TAU, ETA_TAU);
    assert!((one - (1.0 - (-1.0f64).exp())).abs() < 1e-12, "{one}: dt = tau moves 1 - 1/e of the step");
    assert_eq!(ema_step(4.0, 9.0, 0.0, ETA_TAU), 4.0, "dt 0 keeps prev");
    let step = ema_step(1.0, 10.0, 3.0 * ETA_TAU, ETA_TAU);
    assert!(step > 9.5, "{step}: 1 -> 10 fps after 3 x tau sits above 9.5");
    let thrice = ema_step(ema_step(ema_step(1.0, 10.0, ETA_TAU, ETA_TAU), 10.0, ETA_TAU, ETA_TAU), 10.0, ETA_TAU, ETA_TAU);
    assert!((thrice - step).abs() < 1e-12, "{thrice} vs {step}: three tau steps are one 3 x tau step (the time rule)");
    let mut sixty = 1.0;
    for _ in 0..60 {
        sixty = ema_step(sixty, 10.0, 1.0 / 60.0, ETA_TAU);
    }
    let mut twentyfive = 1.0;
    for _ in 0..25 {
        twentyfive = ema_step(twentyfive, 10.0, 1.0 / 25.0, ETA_TAU);
    }
    assert!((sixty - twentyfive).abs() < 1e-9, "{sixty} vs {twentyfive}: one second at 60 Hz or 25 Hz smooths the same");
    println!("nle5dexportmessageetasmooth: ema_step tau {one:.6}, 3 tau {step:.6}, 1 s at 60 / 25 Hz {sixty:.9}");
}

#[test]
fn nle5dexportmessageetasmooth_scripted_slow_start() {
    use stria::nle_face::{ema_sample, eta_of_rate, eta_words, eta_words_of};
    use std::time::{Duration, Instant};
    let ms = Duration::from_millis;
    let t0 = Instant::now() + Duration::from_secs(10);
    let started = t0 - Duration::from_secs(2);
    let total = 1000u64;
    let mut st = (0.0, (started, 0u64));
    st = ema_sample(st.0, st.1, 0, t0);
    assert_eq!(st, (0.0, (started, 0)), "no move: unchanged");
    st = ema_sample(st.0, st.1, 1, t0);
    assert_eq!(st, (0.0, (t0, 1)), "the first move (the 2 s warm-up) only records");
    st = ema_sample(st.0, st.1, 2, t0 + ms(1000));
    assert!((st.0 - 1.0).abs() < 1e-9, "{}: the second move seeds 1 fps", st.0);
    let mut now = t0 + ms(1000);
    let mut done = 2;
    for _ in 0..30 {
        now += ms(100);
        done += 10;
        st = ema_sample(st.0, st.1, done, now);
    }
    assert_eq!(st.1, (now, 302));
    let same = ema_sample(st.0, st.1, 302, now + ms(100));
    assert_eq!(same, st, "a tick with done fixed changes nothing: the paused job keeps its rate");
    let smooth = eta_of_rate(total - done, st.0, Duration::ZERO).expect("an EMA eta");
    let elapsed = now - started;
    let mean = elapsed * (total - done) as u32 / done as u32;
    assert!(smooth < mean, "{smooth:?} >= {mean:?}: after the fast run the EMA eta sits under the mean's");
    assert!(st.0 > 50.0 && st.0 < 100.0, "{}: between the mean and the true 100 fps", st.0);
    assert_eq!(eta_words(10, 35, Duration::from_secs(2)).as_deref(), Some(eta_words_of(Duration::from_secs(5)).as_str()), "one grammar");
    println!("nle5dexportmessageetasmooth: 302 / 1000 after a 2 s warm-up: EMA {:.2} fps eta {smooth:?} vs mean eta {mean:?}", st.0);
}

// ---- NLE5DEXPORTMESSAGEETASTALL (LEDGER SR811): a stalled export's eta grows by the overdue time (named tail block) ----

#[test]
fn nle5dexportmessageetastall_eta_of_rate_kat() {
    use stria::nle_face::eta_of_rate;
    use std::time::Duration;
    let ms = Duration::from_millis;
    let near = |d: Option<Duration>, want: Duration| d.is_some_and(|d| d.abs_diff(want) < ms(1));
    assert_eq!(eta_of_rate(32, 10.0, Duration::ZERO).map(|d| d.as_millis()), Some(3200), "no stall: 32 / 10 = 3.2 s");
    assert_eq!(eta_of_rate(32, 10.0, ms(50)).map(|d| d.as_millis()), Some(3200), "50 ms is under one 100 ms frame: no overdue");
    let late = eta_of_rate(32, 10.0, ms(2100));
    assert!(near(late, ms(5200)), "{late:?}: 3.2 s + (2.1 s - 0.1 s) overdue");
    let left0 = eta_of_rate(0, 10.0, ms(5000));
    assert!(near(left0, ms(4900)), "{left0:?}: nothing left but stalled 5 s: the overdue alone (the export is not done)");
    for r in [0.0, f64::NAN] {
        assert_eq!(eta_of_rate(32, r, ms(5000)), None, "rate {r}: no estimate, stalled or not");
    }
    let base = eta_of_rate(32, 10.0, Duration::ZERO).unwrap();
    let (a, b, c) = (eta_of_rate(32, 10.0, ms(3000)).unwrap(), eta_of_rate(32, 10.0, ms(4000)).unwrap(), eta_of_rate(32, 10.0, ms(5000)).unwrap());
    assert!(base <= a && a < b && b < c, "{base:?} {a:?} {b:?} {c:?}: the eta grows with the stall and never drops under the unstalled one");
    println!("nle5dexportmessageetastall: 32 @ 10 fps: 0 / 50 ms -> 3.2 s, 2.1 s -> {late:?}; 0 left stalled 5 s -> {left0:?}");
}

#[test]
fn nle5dexportmessageetastall_scripted_stall() {
    use stria::nle_face::{ema_sample, eta_of_rate, eta_words_of};
    use std::time::{Duration, Instant};
    let ms = Duration::from_millis;
    // SR808's slow-start script by hand: a 2 s warm-up, the second move seeds 1 fps, then 30 x (100 ms, +10 frames).
    let t0 = Instant::now() + Duration::from_secs(10);
    let started = t0 - Duration::from_secs(2);
    let total = 1000u64;
    let mut st = (0.0, (started, 0u64));
    st = ema_sample(st.0, st.1, 1, t0);
    st = ema_sample(st.0, st.1, 2, t0 + ms(1000));
    let mut now = t0 + ms(1000);
    let mut done = 2;
    for _ in 0..30 {
        now += ms(100);
        done += 10;
        st = ema_sample(st.0, st.1, done, now);
    }
    assert!(st.0 > 50.0 && st.0 < 100.0, "{}: SR808's EMA after the fast run", st.0);
    // The stall: 5 s with done fixed leaves the rate and the last move alone.
    let at = now + Duration::from_secs(5);
    let stalled = ema_sample(st.0, st.1, done, at);
    assert_eq!(stalled, st, "a stall changes neither the rate nor the last move");
    let since = at - stalled.1.0;
    assert_eq!(since, Duration::from_secs(5));
    let fresh = eta_of_rate(total - done, st.0, Duration::ZERO).expect("the EMA eta");
    let late = eta_of_rate(total - done, st.0, since).expect("the stalled eta");
    // The arc's "- 0.1 s" assumed 10 fps; the frame interval is 1 / rate at the script's EMA (50..100 fps).
    let want = fresh.as_secs_f64() + 5.0 - 1.0 / st.0;
    assert!((late.as_secs_f64() - want).abs() < 1e-3, "{late:?} vs {want}: the EMA eta + 5 s - 1 / rate ({:.4} s, one frame at the EMA rate)", 1.0 / st.0);
    assert_ne!(eta_words_of(late), eta_words_of(fresh), "the stalled word moved");
    assert!(late > fresh, "{late:?} <= {fresh:?}");
    println!("nle5dexportmessageetastall: EMA {:.2} fps: eta {fresh:?} -> {late:?} after a 5 s stall ({} -> {})", st.0, eta_words_of(fresh), eta_words_of(late));
}

// ---- NLE5DEXPORTMESSAGEETASTALLWORD (LEDGER SR817): a stalled export's line names the stall (named tail block) ----

#[test]
fn nle5dexportmessageetastallword_stall_words_kat() {
    use stria::nle_face::{eta_words_of, stall_words, STALL_AFTER};
    use std::time::Duration;
    let ms = Duration::from_millis;
    assert_eq!(STALL_AFTER, Duration::from_secs(5));
    let rows: [(Duration, f64, Option<&str>); 10] = [
        (ms(4000), 10.0, None),
        (ms(5000), 10.0, None),
        (ms(5500), 10.0, Some("stalled 6 s")),
        (ms(5400), 10.0, Some("stalled 5 s")),
        (ms(7000), 0.0, Some("stalled 7 s")),
        (ms(4900), 0.0, None),
        (ms(500), 0.05, None),
        (ms(100_000), 0.05, None),
        (ms(250_000), 0.05, Some("stalled 4:10")),
        (ms(3_725_000), f64::NAN, Some("stalled 1:02:05")),
    ];
    for (d, r, want) in rows {
        let got = stall_words(d, r);
        assert_eq!(got.as_deref(), want, "stall_words({d:?}, {r})");
        if let Some(w) = got {
            assert_eq!(&w["stalled ".len()..], &eta_words_of(d)[1..], "{w}: SR796's one grammar without the tilde");
        }
    }
    println!("nle5dexportmessageetastallword: stall_words {} KAT rows (strict over max(5 s, 10 / rate); flat 5 s without a rate)", rows.len());
}

#[test]
fn nle5dexportmessageetastallword_scripted_stall() {
    use stria::nle_face::{ema_sample, eta_of_rate, eta_words_of, export_line, stall_words};
    use std::time::{Duration, Instant};
    let ms = Duration::from_millis;
    // SR811's script: SR808's 2 s warm-up, the second move seeds 1 fps, then 30 x (100 ms, +10 frames) to 302 / 1000.
    let t0 = Instant::now() + Duration::from_secs(10);
    let started = t0 - Duration::from_secs(2);
    let total = 1000u64;
    let mut st = (0.0, (started, 0u64));
    st = ema_sample(st.0, st.1, 1, t0);
    st = ema_sample(st.0, st.1, 2, t0 + ms(1000));
    let mut now = t0 + ms(1000);
    let mut done = 2;
    for _ in 0..30 {
        now += ms(100);
        done += 10;
        st = ema_sample(st.0, st.1, done, now);
    }
    assert_eq!(done, 302);
    // The line as `job_line` composes it: the stall word wins over the eta word when Some.
    let line = |done: u64, ema: f64, since: Duration| export_line(done, total, stall_words(since, ema).or_else(|| eta_of_rate(total - done, ema, since).map(eta_words_of)));
    assert_eq!(line(done, st.0, Duration::from_secs(7)), "export: 302 / 1000 stalled 7 s", "a 7 s stall names itself");
    let four = line(done, st.0, Duration::from_secs(4));
    let tail = four.strip_prefix("export: 302 / 1000 ~").unwrap_or_else(|| panic!("{four}: a 4 s stall keeps the eta word"));
    assert!(nle5dexportmessageetaband_eta_shaped(tail), "{four}: the eta part");
    // The next move: the last move is now, so the eta word returns.
    let at = now + ms(7100);
    let moved = ema_sample(st.0, st.1, done + 10, at);
    assert_eq!(moved.1, (at, 312), "the move records its instant");
    assert_eq!(stall_words(at - moved.1.0, moved.0), None, "no time since the move: no stall");
    let back = line(312, moved.0, at - moved.1.0);
    assert!(back.strip_prefix("export: 312 / 1000 ~").is_some_and(nle5dexportmessageetaband_eta_shaped), "{back}: the eta word returns");
    println!("nle5dexportmessageetastallword: EMA {:.2} fps: 7 s -> \"export: 302 / 1000 stalled 7 s\", 4 s -> \"{four}\", next move -> \"{back}\"", st.0);
}

#[test]
fn nle5dexportmessageetastallword_paused_face_names_the_stall() {
    use std::time::Duration;
    let dir = nlefaceexport_dir("etastallword-face");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    // One tick records the first move (0 -> 3) as the serve clock would; the EMA still has no rate, so the mean road's flat
    // 5 s decides, counted from that move (~5 s of wall clock).
    face.export_tick();
    let t0 = std::time::Instant::now();
    let line = loop {
        let m = face.message_text().expect("the running export's line");
        if m.starts_with("export: 3 / 35 stalled ") {
            break m;
        }
        assert!(m.starts_with("export: 3 / 35 ~"), "{m}: before the stall the eta word");
        assert!(t0.elapsed() < Duration::from_secs(20), "the paused job never read stalled: {m}");
        std::thread::sleep(Duration::from_millis(10));
    };
    let n = line.strip_prefix("export: 3 / 35 stalled ").and_then(|t| t.strip_suffix(" s")).and_then(|n| n.parse::<u64>().ok());
    assert!(n.is_some_and(|n| n >= 5), "{line}: the stall in whole seconds, 5 or more");
    assert!(face.export_eta().is_some(), "the witness's eta keeps its number while stalled");
    face.export_tick();
    assert_eq!(face.export_progress(), Some((3, 35)), "done never moved");
    assert!(face.message_text().is_some_and(|m| m.starts_with("export: 3 / 35 stalled ")), "a tick with done fixed keeps the stall word");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display());
    assert_eq!(face.last_error.take(), Some(cancel), "the cancel line unchanged");
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetastallword: paused face reads \"{line}\"");
}

// ---- NLE5DEXPORTMESSAGEETATOTAL (LEDGER SR820): the total seeded before frame 1 (named tail block) ----
#[test]
fn nle5dexportmessageetatotal_face_reads_the_total_before_frame_one() {
    use stria::nle_face::export_line;
    assert_eq!(export_line(0, 35, None), "export: 0 / 35", "a seeded total before frame 1");
    assert_eq!(export_line(0, 0, None), "export: starting", "the zero-frame grammar kept");
    let dir = nlefaceexport_dir("etatotal-face");
    let (tl, src) = synth_fixture();
    let want = stria::nle_export::export_total(&tl, &(0..tl.end()));
    assert_eq!(want, 35, "the fixture's whole range");
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    // The seed is stored before `start_export` returns: the total is the rule's whatever `done` the thread has reached.
    let p0 = face.export_progress().expect("the running job");
    let line = face.message_text().expect("the running export's line");
    let eta = face.export_eta();
    let p1 = face.export_progress().expect("the running job");
    assert_eq!((p0.1, p1.1), (35, 35), "total seeded at the start");
    assert!(p0.0 <= p1.0 && p1.0 <= 3, "{p0:?} then {p1:?}");
    assert_ne!(line, "export: starting", "never the zero-frame word for a 35-frame export");
    let d: u64 = line.strip_prefix("export: ").and_then(|t| t.split(" / ").next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("{line}: the done count"));
    assert!(line.starts_with(&format!("export: {d} / 35")) && d <= 3, "{line}");
    if d == 0 {
        assert_eq!(line, "export: 0 / 35", "before frame 1: the real count, no eta");
    }
    if p1.0 == 0 {
        assert_eq!(eta, None, "SR796: no eta while done is 0");
    }
    nlefaceexport_until(&face, (3, 35));
    assert_eq!(face.export_progress(), Some((3, 35)), "the thread's readings confirm the seed: total never changed");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display());
    assert_eq!(face.last_error.take(), Some(cancel), "the cancel line unchanged");
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetatotal: right after the call {p0:?} \"{line}\"; at (3, 35) the same total");
}

// ---- NLE5DEXPORTMESSAGEETASTALLWITNESS (LEDGER SR825): the stall rule's predicate for the witness; the finalise named (named tail block) ----
#[test]
fn nle5dexportmessageetastallwitness_stall_since_kat() {
    use stria::nle_face::{eta_words_of, stall_since, stall_words};
    use std::time::Duration;
    let ms = Duration::from_millis;
    // SR817's ten rows, the stalled ones as the time itself.
    let rows: [(Duration, f64, Option<Duration>); 10] = [
        (ms(4000), 10.0, None),
        (ms(5000), 10.0, None),
        (ms(5500), 10.0, Some(ms(5500))),
        (ms(5400), 10.0, Some(ms(5400))),
        (ms(7000), 0.0, Some(ms(7000))),
        (ms(4900), 0.0, None),
        (ms(500), 0.05, None),
        (ms(100_000), 0.05, None),
        (ms(250_000), 0.05, Some(ms(250_000))),
        (ms(3_725_000), f64::NAN, Some(ms(3_725_000))),
    ];
    for (d, r, want) in rows {
        assert_eq!(stall_since(d, r), want, "stall_since({d:?}, {r})");
        let word = stall_since(d, r).map(|s| format!("stalled {}", eta_words_of(s).trim_start_matches('~')));
        assert_eq!(stall_words(d, r), word, "stall_words({d:?}, {r}) reads stall_since: ONE rule");
    }
    println!("nle5dexportmessageetastallwitness: stall_since {} KAT rows, stall_words over it", rows.len());
}

#[test]
fn nle5dexportmessageetastallwitness_finishing_words_kat() {
    use stria::nle_face::{export_line, finishing_words};
    let rows: [(u64, u64, Option<&str>); 4] = [(35, 35, Some("finishing")), (34, 35, None), (0, 35, None), (0, 0, None)];
    for (d, t, want) in rows {
        assert_eq!(finishing_words(d, t).as_deref(), want, "finishing_words({d}, {t})");
    }
    assert_eq!(export_line(35, 35, Some("finishing".to_string())), "export: 35 / 35 finishing");
    assert_eq!(export_line(0, 0, finishing_words(0, 0)), "export: starting", "an export of no frames keeps its word");
    println!("nle5dexportmessageetastallwitness: finishing_words {} KAT rows", rows.len());
}

#[test]
fn nle5dexportmessageetastallwitness_finalise_reads_finishing_never_stalled() {
    use std::time::{Duration, Instant};
    let dir = nlefaceexport_dir("etastallwitness-finishing");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    // The hold after the last frame: done == total and the thread not returned, the finalise window (sink.finish runs next).
    face.export_paused_at(&dir, "png", 35).unwrap();
    nlefaceexport_until(&face, (35, 35));
    face.export_tick();
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_millis(6000) {
        assert_eq!(face.message_text().as_deref(), Some("export: 35 / 35 finishing"), "the finalise is named, no eta, no stall");
        assert_eq!(face.export_stall(), None, "the witness reads no stall while finishing");
        face.export_tick();
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(face.exporting(), "the job held in its finalise window");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = format!("export: cancelled at 35/35 frames; partial files left in {}", dir.display());
    assert_eq!(face.last_error.take(), Some(cancel), "the cancel line unchanged");
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetastallwitness: done == total for 6 s reads \"export: 35 / 35 finishing\"");
}

#[test]
fn nle5dexportmessageetastallwitness_paused_face_export_stall() {
    use std::time::{Duration, Instant};
    let dir = nlefaceexport_dir("etastallwitness-stall");
    let (tl, src) = synth_fixture();
    let mut face = nlefaceexport_face(tl, src);
    face.export_paused_at(&dir, "png", 3).unwrap();
    nlefaceexport_until(&face, (3, 35));
    // One tick records the first move (0 -> 3); the EMA has no rate, so the flat 5 s counts from that move (SR817's shape).
    face.export_tick();
    assert_eq!(face.export_stall(), None, "fresh: no stall");
    let t0 = Instant::now();
    let stall = loop {
        if let Some(s) = face.export_stall() {
            break s;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "the paused job never read a stall");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(stall > Duration::from_secs(5), "{stall:?}: strictly over the flat 5 s");
    let line = face.message_text().expect("the running export's line");
    assert!(line.starts_with("export: 3 / 35 stalled "), "{line}: the word and the witness read ONE rule");
    assert!(face.export_stall().is_some_and(|s| s >= stall), "the stall only grows while done is fixed");
    assert!(face.cancel_export());
    assert!(face.wait_export());
    let cancel = format!("export: cancelled at 3/35 frames; partial files left in {}", dir.display());
    assert_eq!(face.last_error.take(), Some(cancel), "the cancel line unchanged");
    assert_eq!(face.export_stall(), None, "no job: no stall");
    let _ = std::fs::remove_dir_all(&dir);
    println!("nle5dexportmessageetastallwitness: paused face export_stall {stall:?}, line \"{line}\"");
}

// ---- STRIATITLECLIP (LEDGER SR828): a title card is a generated source — its still, its render, the face's word (named tail block) ----

/// The frames a render hands out, at their own size.
#[derive(Default)]
struct StriaTitleFrames(Vec<(i64, u32, u32, Vec<u8>)>);

impl RenderSink for StriaTitleFrames {
    fn frame(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push((out_t, w, h, rgba.to_vec()));
    }
    fn pcm(&mut self, _out_t: i64, _rate: u32, _ch: u16, _s: &[f32]) {}
}

/// No `sans` face on this machine: the glyph checks cannot run (said loudly, text_host's own skip rule).
fn striatitleclip_no_font() -> bool {
    let none = text_host::line::TextStyle::new(&["sans"], 16.0).primary().is_none();
    if none {
        println!("SKIP: striatitleclip: no `sans` face installed, the title's glyph checks did not run");
    }
    none
}

/// A 25 fps timeline: optional synth reel A (64x48, 50 ticks) at A[0,10)@0, then title T1 `text` (`dur` ticks) at 10 (or at
/// 0 without A), all on V1.
fn striatitleclip_timeline(with_a: bool, text: &str, dur: i64) -> (Timeline, Sources) {
    let mut tl = Timeline::new(25);
    let a = with_a.then(|| tl.add_source("A", 50));
    let t = tl.add_source("T1", dur);
    tl.sources[t.0 as usize].title = Some(text.to_string());
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = match a {
        Some(a) => vec![Clip::new(a, 0, 10, 0), Clip::new(t, 0, dur, 10)],
        None => vec![Clip::new(t, 0, dur, 0)],
    };
    tl.validate().unwrap();
    let mut src = Sources::new(&tl);
    if let Some(a) = a {
        src.add(a, synth_source(0, 50, 25)).unwrap();
    }
    (tl, src)
}

#[test]
fn striatitleclip_still_is_white_text_centred_on_black() {
    if striatitleclip_no_font() {
        return;
    }
    let s = stria::nle::title_still("Hello", 320, 160);
    assert_eq!((s.width, s.height, s.rgba.len()), (320, 160, 320 * 160 * 4));
    let px = |x: usize, y: usize| &s.rgba[(y * 320 + x) * 4..(y * 320 + x) * 4 + 4];
    assert_eq!(px(0, 0), &[0, 0, 0, 255], "corner black");
    assert_eq!(px(319, 159), &[0, 0, 0, 255], "corner black");
    let lit = (0..320).filter(|&x| px(x, 80)[0] > 128).count();
    assert!(lit > 0, "the centre row carries ink");
    assert!(s.rgba.chunks(4).all(|p| p[3] == 255), "opaque");
    assert!(s.rgba.chunks(4).all(|p| p[0] == p[1] && p[1] == p[2]), "white on black only");
    println!("striatitleclip: Hello at 320x160: {lit} lit px on the centre row");
}

#[test]
fn striatitleclip_title_only_renders_at_title_size_from_the_cache() {
    let (tl, src) = striatitleclip_timeline(false, "Hello", 2);
    let mut a = StriaTitleFrames::default();
    let r = render(&tl, 0..2, &src, &mut a).unwrap();
    assert_eq!(r.frames, 2);
    let (w, h) = stria::nle::TITLE_SIZE;
    assert_eq!((w, h), (1280, 720));
    let still = stria::nle::title_still("Hello", w, h);
    for (i, f) in a.0.iter().enumerate() {
        assert_eq!((f.0, f.1, f.2), (i as i64, w, h));
        assert!(f.3 == still.rgba, "frame {i} is the still");
    }
    let mut b = StriaTitleFrames::default();
    render(&tl, 0..2, &src, &mut b).unwrap();
    assert!(a.0 == b.0, "the same text renders the same bytes");
    let (x, y) = (src.title_still_cached("Hello", w, h), src.title_still_cached("Hello", w, h));
    assert!(std::sync::Arc::ptr_eq(&x, &y), "the second ask is the cached still");
    assert!(!std::sync::Arc::ptr_eq(&x, &src.title_still_cached("Hello", 64, 48)), "another size is another still");
    println!("striatitleclip: title-only render {} frames at {w}x{h}, cached", r.frames);
}

#[test]
fn striatitleclip_title_beside_a_reel_takes_its_size() {
    let (tl, src) = striatitleclip_timeline(true, "Hello", 20);
    let mut f = StriaTitleFrames::default();
    render(&tl, 8..14, &src, &mut f).unwrap();
    assert_eq!(f.0.len(), 6);
    assert!(f.0.iter().all(|x| (x.1, x.2) == (64, 48)), "every frame at reel A's 64x48");
    let still = stria::nle::title_still("Hello", 64, 48);
    assert!(f.0[2..].iter().all(|x| x.3 == still.rgba), "ticks 10.. show the title");
    let mut only = StriaTitleFrames::default();
    render(&tl, 12..13, &src, &mut only).unwrap();
    assert_eq!((only.0[0].1, only.0[0].2), (64, 48), "a range holding only the title still sizes by reel A");
    println!("striatitleclip: title beside reel A renders at 64x48");
}

#[test]
fn striatitleclip_dissolve_onto_a_title_mixes() {
    let (tl, src) = striatitleclip_timeline(true, "Hello", 20);
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    let mut f = StriaTitleFrames::default();
    render(&tl, 10..15, &src, &mut f).unwrap();
    assert_eq!(f.0.len(), 5);
    let mid = &f.0[2].3;
    let title = &f.0[4].3;
    let mut alone = tl.clone();
    alone.tracks[0].transitions.clear();
    alone.tracks[0].clips = vec![Clip::new(SourceId(0), 0, 20, 0)];
    let mut a = StriaTitleFrames::default();
    render(&alone, 12..13, &src, &mut a).unwrap();
    assert!(mid != title, "the mid frame is not the title alone");
    assert!(*mid != a.0[0].3, "the mid frame is not reel A alone");
    println!("striatitleclip: dissolve A -> T1 at 10 for 4: mid frame differs from both ends");
}

#[test]
fn striatitleclip_face_title_word_adds_a_title_at_the_playhead() {
    use stria::nle_face::{EditorState, Face, PixelOrder, VERBS, synth_fixture};
    assert!(VERBS.contains(&"title"));
    assert_eq!(VERBS.last(), Some(&"help"), "help stays last");
    let (tl, src) = synth_fixture();
    let mut face = Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false);
    face.state.seek(12);
    assert!(face.verb("title Hello"));
    assert!(face.last_error.is_none(), "{:?}", face.last_error);
    let t1 = face.state.timeline.source_by_reel("T1").expect("T1").clone();
    assert_eq!((t1.duration, t1.title.as_deref()), (125, Some("Hello")));
    let at = face.state.timeline.clip_at(0, 12).expect("a clip at the playhead");
    let c = face.state.timeline.tracks[0].clips[at];
    assert_eq!((c.src, c.at, c.src_in, c.src_out), (t1.id, 12, 0, 125));
    assert_eq!(face.state.selection, Some((0, at)));
    assert!(face.verb("title"));
    assert_eq!(face.state.timeline.source_by_reel("T2").and_then(|s| s.title.clone()).as_deref(), Some("Title"));
    assert!(face.state.undo());
    assert!(face.state.timeline.source_by_reel("T2").is_none(), "undo removes the source");
    assert!(face.state.timeline.source_by_reel("T1").is_some());
    let text = edl::write(&face.state.timeline, "T").unwrap();
    assert!(text.contains("* UNA SOURCE T1 00:00:05:00\n* UNA TITLE T1 \"Hello\"\n"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap(), face.state.timeline, "the document reopens with its title");
    println!("striatitleclip: `title Hello` -> T1 125 ticks at 12; bare `title` -> T2 \"Title\"; undo drops T2");
}

// ---- STRIAIMPORTIMAGESEQUENCE (LEDGER SR888): a PNG sequence as a video reel (named tail block) ----
// A `--src REEL=<dir>/frame_%04d.png` reel is one PNG file per timeline tick (file number `first + tick`), opened by
// `Sources::add_sequence`, read and decoded one file per render tick; a hole is refused by name at its tick. The frames
// sink is SR828's `StriaTitleFrames` (above).

/// A `w` x `h` opaque frame of one colour.
fn striaimportimagesequence_px(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
    [c[0], c[1], c[2], 255].repeat(w as usize * h as usize)
}

/// Writes `frame_<n:04>.png` for each `(n, colour)` into a fresh dir; returns the dir's `frame_%04d.png` pattern.
fn striaimportimagesequence_dir(name: &str, w: u32, h: u32, frames: &[(u64, [u8; 3])]) -> String {
    let d = common::fresh_dir("striaimportimagesequence", name);
    for (n, c) in frames {
        let png = gneiss_pal::dsp::image::encode_rgba(w, h, &striaimportimagesequence_px(w, h, *c)).unwrap();
        std::fs::write(d.join(format!("frame_{n:04}.png")), png).unwrap();
    }
    format!("{}/frame_%04d.png", d.display())
}

/// 25 fps, one video track cutting source `SEQ` ticks `0..len` at 0.
fn striaimportimagesequence_tl(len: i64) -> (Timeline, SourceId) {
    let mut tl = Timeline::new(25);
    let s = tl.add_source("SEQ", len);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(s, 0, len, 0)];
    (tl, s)
}

#[test]
fn striaimportimagesequence_pattern_parses() {
    use stria::nle::seq_pattern;
    assert_eq!(seq_pattern("shots/frame_%04d.png"), Some(("shots/frame_", 4, ".png")));
    assert_eq!(seq_pattern("f%d.PNG"), Some(("f", 0, ".PNG")));
    assert_eq!(seq_pattern("a_%06d.jpg"), Some(("a_", 6, ".jpg")), "a pattern: its format is add_sequence's refusal");
    for p in ["clip.mp4", "100%.mp4", "f_%s.png", "f_%4d.png", "f_%04d_%04d.png", "f_%04x.png"] {
        assert_eq!(seq_pattern(p), None, "{p}");
    }
}

#[test]
fn striaimportimagesequence_renders_each_file_per_tick() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("ticks", 16, 8, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(3), "one tick per file number 7..=9");
    let mut sink = StriaTitleFrames::default();
    let r = render(&tl, 0..3, &src, &mut sink).unwrap();
    assert_eq!((r.width, r.height), (16, 8), "the first file's header sizes the frame");
    assert_eq!(sink.0.len(), 3);
    for (i, f) in sink.0.iter().enumerate() {
        assert_eq!((f.0, f.1, f.2), (i as i64, 16, 8));
        assert!(f.3 == striaimportimagesequence_px(16, 8, cols[i]), "tick {i}: file {}", 7 + i);
    }
    println!("striaimportimagesequence: frame_0007..0009.png -> ticks 0..3 at 16x8");
}

#[test]
fn striaimportimagesequence_hole_refused_by_name() {
    let pat = striaimportimagesequence_dir("hole", 4, 4, &[(7, [1, 2, 3]), (9, [4, 5, 6])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut sink = StriaTitleFrames::default();
    let e = render(&tl, 0..3, &src, &mut sink).unwrap_err().to_string();
    assert!(e.contains("image sequence reel=0 frame 8 missing") && e.contains("frame_0008.png"), "{e}");
    assert_eq!(sink.0.len(), 1, "file 7 drawn before the hole");
    assert!(render(&tl, 2..3, &src, &mut StriaTitleFrames::default()).is_ok(), "a range past the hole renders");
    println!("striaimportimagesequence: hole -> {e}");
}

#[test]
fn striaimportimagesequence_refusals_by_name() {
    let pat = striaimportimagesequence_dir("refuse", 4, 4, &[(1, [9, 9, 9])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    let none = pat.replace("frame_%04d", "shot_%04d");
    let jpg = pat.replace("%04d.png", "%04d.tif"); // STRIASEQMORE (SR978): .jpg is a sequence format now; .tif is not
    for (p, why) in [(none.as_str(), "no file matches"), (jpg.as_str(), "only .png"), ("clip.mp4", "no %d or %0Nd")] {
        let e = src.add_sequence(s, p).unwrap_err().to_string();
        assert!(e.contains(&format!("image sequence {p}: ")) && e.contains(why), "{e}");
    }
    let dir = std::path::Path::new(&pat).parent().unwrap().to_path_buf();
    std::fs::write(dir.join("junk_0001.png"), b"not a png").unwrap();
    let junk = format!("{}/junk_%04d.png", dir.display());
    let e = src.add_sequence(s, &junk).unwrap_err().to_string();
    assert!(e.contains("junk_0001.png: not a PNG header"), "{e}");
    assert!(src.add_sequence(s, &pat).is_ok(), "the good pattern still opens");
}

#[test]
fn striaimportimagesequence_round_trip_from_png_export() {
    use stria::nle_export::{AudioOut, Container, export_png};
    let (tl, src) = stria::nle_face::synth_fixture();
    let dir = common::fresh_dir("striaimportimagesequence", "roundtrip").join("out");
    let (r, _) = export_png(&tl, 0..12, &src, &dir, AudioOut::None, Container::Mp4).unwrap();
    assert_eq!(r.frames, 12);
    let mut want = StriaTitleFrames::default();
    render(&tl, 0..12, &src, &mut want).unwrap();
    let (seq_tl, s) = striaimportimagesequence_tl(12);
    let mut seq = Sources::new(&seq_tl);
    seq.add_sequence(s, &format!("{}/%06d.png", dir.display())).unwrap();
    let mut got = StriaTitleFrames::default();
    render(&seq_tl, 0..12, &seq, &mut got).unwrap();
    assert_eq!(got.0.len(), 12);
    for (g, w) in got.0.iter().zip(&want.0) {
        assert!(g == w, "tick {}: the exported file reads back as it rendered", g.0);
    }
    println!("striaimportimagesequence: export 0..12 -> %06d.png -> 12 frames byte-equal");
}

#[test]
fn striaimportimagesequence_cuts_with_a_movie_reel() {
    let (tl0, src0) = stria::nle_face::synth_fixture();
    let mut a_alone = StriaTitleFrames::default();
    render(&tl0, 0..2, &src0, &mut a_alone).unwrap(); // the fixture's A[13,23)@0
    let (w, h) = (a_alone.0[0].1, a_alone.0[0].2);
    let (c0, c1) = ([250, 0, 250], [0, 250, 250]);
    let pat = striaimportimagesequence_dir("cut", w, h, &[(0, c0), (1, c1)]);
    let mut tl = Timeline::new(25);
    let sq = tl.add_source("SEQ", 2);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(sq, 0, 2, 0), Clip::new(a, 13, 15, 2), Clip::new(sq, 1, 2, 4)];
    let mut src = Sources::new(&tl);
    src.add_sequence(sq, &pat).unwrap();
    src.add(a, synth_source(0, 50, 25)).unwrap();
    let mut got = StriaTitleFrames::default();
    render(&tl, 0..5, &src, &mut got).unwrap();
    assert_eq!(got.0.len(), 5);
    assert!(got.0[0].3 == striaimportimagesequence_px(w, h, c0) && got.0[1].3 == striaimportimagesequence_px(w, h, c1), "the sequence's two files");
    assert!(got.0[2].3 == a_alone.0[0].3 && got.0[3].3 == a_alone.0[1].3, "the movie step reopens by its seek after the sequence");
    assert!(got.0[4].3 == striaimportimagesequence_px(w, h, c1), "back on the sequence: file 1");
}

#[test]
fn striaimportimagesequence_readd_forgets_sequence() {
    let pat = striaimportimagesequence_dir("readd", 4, 4, &[(0, [1, 1, 1])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(1));
    src.add(s, synth_source(0, 50, 25)).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(50), "the movie, not the sequence");
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(1), "the sequence again");
}

// ---- STRIASEQINFO (LEDGER SR940): a sequence reel's line and its kept frame (named tail block) ----
// `Sources::summary` names a sequence reel `seq <first>..=<last> <w>x<h>` (the face's reel line, stria-view's `"reel"`), and a
// sequence reel keeps its last decoded frame (one per reel, keyed by file number) so a repaint of the same tick reads no file.

#[test]
fn striaseqinfo_summary_names_the_sequence() {
    let pat = striaimportimagesequence_dir("seqinfo-summary", 16, 8, &[(7, [1, 2, 3]), (8, [4, 5, 6]), (9, [7, 8, 9])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=9 16x8"));
    assert_eq!(src.summary(SourceId(7)), None, "an unknown id says nothing");
    println!("striaseqinfo: summary=\"seq 7..=9 16x8\"");
}

#[test]
fn striaseqinfo_face_reel_line_names_it() {
    use stria::nle_face::{EditorState, Face, PixelOrder};
    let pat = striaimportimagesequence_dir("seqinfo-face", 16, 8, &[(7, [1, 2, 3]), (8, [4, 5, 6]), (9, [7, 8, 9])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut face = Face::new(EditorState::new(tl), src, (320, 144), PixelOrder::Rgba, false);
    assert_eq!(face.reel_line(), None, "nothing selected");
    face.state.select(0, 0).unwrap();
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 16x8"));
    println!("striaseqinfo: face reel_line=\"SEQ: seq 7..=9 16x8\"");
}

#[test]
fn striaseqinfo_repaint_reads_no_file() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqinfo-repaint", 4, 4, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut first = StriaTitleFrames::default();
    render(&tl, 1..2, &src, &mut first).unwrap();
    assert!(first.0[0].3 == striaimportimagesequence_px(4, 4, cols[1]), "tick 1 is file 8");
    use std::os::unix::fs::PermissionsExt; // STRIASEQTHREE (SR9022): a kept frame is served while its file's stamp holds,
    let f8 = pat.replace("%04d", "0008"); // so the no-read leg makes file 8 unreadable (stamp unchanged) rather than removing it
    std::fs::set_permissions(&f8, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&f8).is_err() {
        let mut again = StriaTitleFrames::default();
        render(&tl, 1..2, &src, &mut again).expect("the kept frame: file 8 is not read again");
        assert!(again.0 == first.0, "the repaint is the same frame");
    } else {
        println!("striaseqinfo: SKIP the no-read leg: a 0o000 file reads here (root); the striaseqthree_kept unit tests carry it");
    }
    std::fs::set_permissions(&f8, std::fs::Permissions::from_mode(0o644)).unwrap();
    render(&tl, 2..3, &src, &mut StriaTitleFrames::default()).unwrap();
    std::fs::remove_file(&f8).unwrap();
    let e = render(&tl, 1..2, &src, &mut StriaTitleFrames::default()).unwrap_err().to_string();
    assert!(e.contains("frame 8 missing"), "a kept frame of a file gone from disk is not served: {e}");
    println!("striaseqinfo: repaint of tick 1 with file 8 unreadable -> kept frame; after removing file 8 -> {e}");
}

#[test]
fn striaseqinfo_readd_forgets_kept_frame() {
    let pat = striaimportimagesequence_dir("seqinfo-readd", 4, 4, &[(7, [1, 1, 1])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    render(&tl, 0..1, &src, &mut StriaTitleFrames::default()).unwrap();
    let png = gneiss_pal::dsp::image::encode_rgba(4, 4, &striaimportimagesequence_px(4, 4, [90, 90, 90])).unwrap();
    std::fs::write(pat.replace("%04d", "0007"), png).unwrap();
    src.add_sequence(s, &pat).unwrap();
    let mut got = StriaTitleFrames::default();
    render(&tl, 0..1, &src, &mut got).unwrap();
    assert!(got.0[0].3 == striaimportimagesequence_px(4, 4, [90, 90, 90]), "the re-added reel reads the rewritten file");
}

// ---- STRIASEQREPORT (LEDGER SR943): a sequence reel's open line and its own rate (named tail block) ----
// `Sources::open_report` answers `open=seq` for a sequence reel (so tools/nle `schedule` prints its `reel=` line with the
// summary), and `--src REEL=<dir>/frame_%04d.png@<R>` reads the sequence at R frames a second by exact integer arithmetic on the
// timeline's tick (a file held for several ticks, or files skipped); no `@` stays one file per tick.

#[test]
fn striaseqreport_open_report_names_the_sequence() {
    let pat = striaimportimagesequence_dir("seqreport-open", 16, 8, &[(7, [1, 2, 3]), (8, [4, 5, 6]), (9, [7, 8, 9])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let r = src.open_report(s).expect("a sequence reel reports");
    assert_eq!(r.to_string(), "open=seq");
    assert_eq!((r.seq, r.colour), (true, None));
    assert!(src.open_report(SourceId(7)).is_none(), "an unknown id says nothing");
    println!("striaseqreport: reel=SEQ {r} summary=\"{}\"", src.summary(s).unwrap());
}

#[test]
fn striaseqreport_rate_holds_each_file() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqreport-hold", 4, 4, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s) = striaimportimagesequence_tl(7);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@12")).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(7), "3 files at 12/s on a 25/s timeline: ceil(75/12)");
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=9 4x4 @12"));
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..7, &src, &mut sink).unwrap();
    assert_eq!(sink.0.len(), 7);
    for (t, file) in [0usize, 0, 0, 1, 1, 2, 2].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "tick {t}: file {}", 7 + file);
    }
    let (long, s2) = striaimportimagesequence_tl(8);
    let mut past = Sources::new(&long);
    past.add_sequence(s2, &format!("{pat}@12")).unwrap();
    assert!(render(&long, 7..8, &past, &mut StriaTitleFrames::default()).is_err(), "tick 7 is file 10: past the last");
    println!("striaseqreport: frame_0007..0009.png@12 -> 7 ticks at 25/s, files 7,7,7,8,8,9,9");
}

#[test]
fn striaseqreport_rate_skips_at_a_slower_timeline() {
    let cols: Vec<[u8; 3]> = (0..6u8).map(|i| [i * 40, 10, 10]).collect();
    let frames: Vec<(u64, [u8; 3])> = cols.iter().enumerate().map(|(i, c)| (i as u64, *c)).collect();
    let pat = striaimportimagesequence_dir("seqreport-skip", 4, 4, &frames);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@50")).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(3), "6 files at 50/s on a 25/s timeline");
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..3, &src, &mut sink).unwrap();
    for (t, file) in [0usize, 2, 4].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "tick {t}: file {file}");
    }
}

#[test]
fn striaseqreport_rate_refused_by_name() {
    let pat = striaimportimagesequence_dir("seqreport-refuse", 4, 4, &[(1, [9, 9, 9])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    for r in ["0", "", "x", "-3", "12.5.1", "+3"] { // STRIASEQMORE (SR978): 12.5 is a rate now
        let p = format!("{pat}@{r}");
        let e = src.add_sequence(s, &p).unwrap_err().to_string();
        assert!(e.contains(&format!("image sequence {p}: rate \"{r}\"")), "{e}");
    }
    assert!(src.add_sequence(s, &pat).is_ok(), "the plain pattern still opens");
}

#[test]
fn striaseqreport_default_is_one_file_per_tick() {
    let pat = striaimportimagesequence_dir("seqreport-default", 16, 8, &[(7, [1, 2, 3]), (8, [4, 5, 6]), (9, [7, 8, 9])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(3));
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=9 16x8"));
}

// ---- STRIASEQMORE (LEDGER SR978): sequence formats, fractional rates, the title size (named tail block) ----
/// STRIASEQMORE: a `w` x `h` 24-bit bottom-up BMP (BITMAPINFOHEADER, BI_RGB) of one colour `c`.
fn striaseqmore_bmp(w: u32, h: u32, c: [u8; 3]) -> Vec<u8> {
    let stride = (w as usize * 3).div_ceil(4) * 4;
    let size = 54 + stride * h as usize;
    let mut b = Vec::with_capacity(size);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&(size as u32).to_le_bytes());
    b.extend_from_slice(&[0, 0, 0, 0]);
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&(w as i32).to_le_bytes());
    b.extend_from_slice(&(h as i32).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&((stride * h as usize) as u32).to_le_bytes());
    b.extend_from_slice(&2835u32.to_le_bytes());
    b.extend_from_slice(&2835u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..h {
        let mut row: Vec<u8> = (0..w).flat_map(|_| [c[2], c[1], c[0]]).collect();
        row.resize(stride, 0);
        b.extend_from_slice(&row);
    }
    b
}

#[test]
fn striaseqmore_bmp_sequence_renders_each_file() {
    let d = common::fresh_dir("striaseqmore", "bmp");
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    for (i, c) in cols.iter().enumerate() {
        std::fs::write(d.join(format!("shot_{:04}.bmp", i + 1)), striaseqmore_bmp(4, 4, *c)).unwrap();
    }
    let pat = format!("{}/shot_%04d.bmp", d.display());
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 1..=3 4x4"));
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(3));
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..3, &src, &mut sink).unwrap();
    assert_eq!(sink.0.len(), 3);
    for (t, c) in cols.iter().enumerate() {
        assert_eq!((sink.0[t].1, sink.0[t].2), (4, 4));
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, *c), "tick {t}: shot_{:04}.bmp", t + 1);
    }
    println!("striaseqmore: shot_0001..0003.bmp -> 3 ticks, each file's pixels");
}

#[test]
fn striaseqmore_format_mismatch_refused_by_name() {
    let pat = striaimportimagesequence_dir("seqmore-mismatch", 4, 4, &[(1, [9, 9, 9])]);
    let dir = std::path::Path::new(&pat).parent().unwrap().to_path_buf();
    std::fs::copy(dir.join("frame_0001.png"), dir.join("fake_0001.bmp")).unwrap();
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    let fake = format!("{}/fake_%04d.bmp", dir.display());
    let e = src.add_sequence(s, &fake).unwrap_err().to_string();
    assert!(e.contains("fake_0001.bmp: not a BMP header"), "{e}");
    let tif = format!("{}/frame_%04d.tif", dir.display());
    let e = src.add_sequence(s, &tif).unwrap_err().to_string();
    assert!(e.contains(&format!("image sequence {tif}: only .png")), "{e}");
    assert!(src.add_sequence(s, &pat).is_ok(), "the PNG pattern still opens");
}

#[test]
fn striaseqmore_fractional_rate_maps_ticks() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqmore-frac", 4, 4, &[(1, cols[0]), (2, cols[1]), (3, cols[2])]);
    for r in ["25/2", "12.5", "50/4"] {
        let (tl, s) = striaimportimagesequence_tl(6);
        let mut src = Sources::new(&tl);
        src.add_sequence(s, &format!("{pat}@{r}")).unwrap();
        assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(6), "@{r}: 3 files at 12.5/s on a 25/s timeline");
        assert_eq!(src.summary(s).as_deref(), Some("seq 1..=3 4x4 @25/2"), "@{r} reduces to 25/2");
        let mut sink = StriaTitleFrames::default();
        render(&tl, 0..6, &src, &mut sink).unwrap();
        for (t, file) in [0usize, 0, 1, 1, 2, 2].into_iter().enumerate() {
            assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "@{r} tick {t}: file {}", file + 1);
        }
    }
    let many: Vec<(u64, [u8; 3])> = (1..=8u64).map(|n| (n, [n as u8 * 20, 0, 0])).collect();
    let pat = striaimportimagesequence_dir("seqmore-ntsc", 4, 4, &many);
    let (tl, s) = striaimportimagesequence_tl(7);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@30000/1001")).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(7), "ceil(8 * 25 * 1001 / 30000)");
    assert_eq!(src.summary(s).as_deref(), Some("seq 1..=8 4x4 @30000/1001"));
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..7, &src, &mut sink).unwrap();
    for (t, file) in [0usize, 1, 2, 3, 4, 5, 7].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, many[file].1), "tick {t}: file {}", file + 1);
    }
    println!("striaseqmore: @25/2 holds each file 2 ticks; @30000/1001 skips file 7 at tick 6");
}

#[test]
fn striaseqmore_fractional_rate_refused_by_name() {
    let pat = striaimportimagesequence_dir("seqmore-refuse", 4, 4, &[(1, [9, 9, 9])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    for r in ["0/1", "1/0", "1/", "/2", ".5", "12.", "1.2.3", "x/2", "0.0", "1/2/3", "1.0000000001"] {
        let p = format!("{pat}@{r}");
        let e = src.add_sequence(s, &p).unwrap_err().to_string();
        assert!(e.contains(&format!("image sequence {p}: rate \"{r}\"")), "{e}");
    }
}

#[test]
fn striaseqmore_title_only_range_takes_sequence_size() {
    let pat = striaimportimagesequence_dir("seqmore-title", 16, 8, &[(1, [1, 2, 3]), (2, [4, 5, 6])]);
    let mut tl = Timeline::new(25);
    let q = tl.add_source("SEQ", 2);
    let t = tl.add_source("T1", 2);
    tl.sources[t.0 as usize].title = Some("Hello".to_string());
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(t, 0, 2, 0)];
    let mut src = Sources::new(&tl);
    src.add_sequence(q, &pat).unwrap();
    let mut sink = StriaTitleFrames::default();
    let r = render(&tl, 0..2, &src, &mut sink).unwrap();
    assert_eq!((r.width, r.height), (16, 8), "the sequence reel's size, not TITLE_SIZE");
    assert!(sink.0.iter().all(|f| (f.1, f.2) == (16, 8)));
    println!("striaseqmore: a title-only range beside a 16x8 sequence reel renders at 16x8");
}

// ---- STRIASEQTHREE (LEDGER SR9022): sequence cache span and staleness, upright frames (named tail block) ----
// A sequence reel keeps up to eight decoded frames (a scrub back and forth reads no file), each served only while its file's
// `(length, modified)` stamp holds: a rewritten file is read again, a removed one is refused by name. Every decoded frame is
// turned upright by its EXIF orientation, and a JPEG reel's size is taken upright at the add.

#[test]
fn striaseqthree_rewritten_file_is_read_again() {
    let pat = striaimportimagesequence_dir("seqthree-rewrite", 4, 4, &[(7, [10, 10, 10])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut a = StriaTitleFrames::default();
    render(&tl, 0..1, &src, &mut a).unwrap();
    assert!(a.0[0].3 == striaimportimagesequence_px(4, 4, [10, 10, 10]));
    let f = pat.replace("%04d", "0007");
    let png = gneiss_pal::dsp::image::encode_rgba(4, 4, &striaimportimagesequence_px(4, 4, [90, 90, 90])).unwrap();
    std::fs::write(&f, png).unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
    std::fs::File::options().write(true).open(&f).unwrap().set_modified(later).unwrap();
    let mut b = StriaTitleFrames::default();
    render(&tl, 0..1, &src, &mut b).unwrap();
    assert!(b.0[0].3 == striaimportimagesequence_px(4, 4, [90, 90, 90]), "the rewritten file is read, not the kept frame");
    println!("striaseqthree: file 7 rewritten -> the repaint reads the new pixels");
}

#[test]
fn striaseqthree_removed_file_is_missing() {
    let pat = striaimportimagesequence_dir("seqthree-removed", 4, 4, &[(7, [10, 10, 10])]);
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    render(&tl, 0..1, &src, &mut StriaTitleFrames::default()).unwrap();
    std::fs::remove_file(pat.replace("%04d", "0007")).unwrap();
    let e = render(&tl, 0..1, &src, &mut StriaTitleFrames::default()).unwrap_err().to_string();
    assert!(e.contains("frame 7 missing"), "the kept frame of a removed file is not served: {e}");
    println!("striaseqthree: file 7 removed -> {e}");
}

#[test]
fn striaseqthree_scrub_keeps_several_frames() {
    use std::os::unix::fs::PermissionsExt;
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqthree-scrub", 4, 4, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    render(&tl, 0..3, &src, &mut StriaTitleFrames::default()).unwrap();
    let files: Vec<String> = ["0007", "0008", "0009"].iter().map(|n| pat.replace("%04d", n)).collect();
    for f in &files {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    if std::fs::read(&files[0]).is_err() {
        for (t, c) in [2i64, 0, 1].into_iter().map(|t| (t, cols[t as usize])) {
            let mut got = StriaTitleFrames::default();
            render(&tl, t..t + 1, &src, &mut got).expect("every scrubbed tick is a kept frame: no file is read");
            assert!(got.0[0].3 == striaimportimagesequence_px(4, 4, c), "tick {t} is its own kept file");
        }
        println!("striaseqthree: ticks 2, 0, 1 repainted from the kept frames with every file unreadable");
    } else {
        println!("striaseqthree: SKIP the no-read leg: a 0o000 file reads here (root); the striaseqthree_kept unit tests carry it");
    }
    for f in &files {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
}

#[test]
fn striaseqthree_jpeg_exif6_is_upright() {
    let d = common::fresh_dir("striaseqthree", "exif6");
    std::fs::write(d.join("f_0001.jpg"), include_bytes!("../../../tools/eyes/suites/facet/fixtures/photo-o6.jpg")).unwrap();
    let pat = format!("{}/f_%04d.jpg", d.display());
    let (tl, s) = striaimportimagesequence_tl(1);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 1..=1 32x48 orient 6"), "a 48x32 stored card with EXIF 6 is 32x48 upright"); // STRIASEQFACE (SR9088): the summary names the EXIF orientation
    let mut sink = StriaTitleFrames::default();
    let r = render(&tl, 0..1, &src, &mut sink).unwrap();
    assert_eq!((r.width, r.height), (32, 48), "the reel's size is upright");
    assert_eq!((sink.0[0].1, sink.0[0].2), (32, 48));
    println!("striaseqthree: photo-o6.jpg (48x32, EXIF 6) -> reel 32x48, frame 32x48");
}

// ---- STRIASEQRATEEDL (LEDGER SR9053): the sequence rate in the document, animated files inside a sequence (named tail block) ----
// A sequence reel's rate rides the EDL as `* UNA SEQRATE <reel> <n>[/<d>]`: `Sources::new` reads it, `add_sequence` takes it
// when the pattern carries no `@R` (the pattern's own `@R` wins), and the face's save writes each sequence reel's open rate.
// An animated GIF / APNG / WebP inside a sequence shows its canvases in order across the ticks its file covers, the last held.

/// A 1x1 two-frame GIF89a: frame 0 palette index 0 (white), frame 1 index 1 (black); no transparency, no disposal.
fn striaseqrateedl_gif() -> Vec<u8> {
    vec![
        b'G', b'I', b'F', b'8', b'9', b'a', 1, 0, 1, 0, 0x80, 0, 0, // screen 1x1, 2-colour table
        0xFF, 0xFF, 0xFF, 0, 0, 0, // palette: white, black
        0x21, 0xF9, 4, 0, 10, 0, 0, 0, // GCE delay 10 cs
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0, // frame 0: clear, 0, end
        0x21, 0xF9, 4, 0, 10, 0, 0, 0, // GCE delay 10 cs
        0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x4C, 1, 0, // frame 1: clear, 1, end
        0x3B,
    ]
}

/// Files `a_0001.gif` and `a_0002.gif`, each [`striaseqrateedl_gif`]; returns the `a_%04d.gif` pattern.
fn striaseqrateedl_gif_dir(name: &str) -> String {
    let d = common::fresh_dir("striaseqrateedl", name);
    for n in [1, 2] {
        std::fs::write(d.join(format!("a_{n:04}.gif")), striaseqrateedl_gif()).unwrap();
    }
    format!("{}/a_%04d.gif", d.display())
}

/// The sequence timeline of [`striaimportimagesequence_tl`] through the EDL with `* UNA SEQRATE SEQ <rate>`.
fn striaseqrateedl_doc(len: i64, rate: (u64, u64)) -> (Timeline, SourceId, String) {
    let (mut tl, s) = striaimportimagesequence_tl(len);
    tl.sources[0].seq_rate = Some(rate);
    let text = edl::write(&tl, "SEQ").unwrap();
    (edl::parse(&text, 25).unwrap(), s, text)
}

#[test]
fn striaseqrateedl_edl_rate_opens_the_reel() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqrateedl-open", 4, 4, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s, text) = striaseqrateedl_doc(7, (12, 1));
    assert!(text.contains("* UNA SOURCE SEQ 00:00:00:07\n* UNA SEQRATE SEQ 12\n"), "{text}");
    assert_eq!(tl.sources[0].seq_rate, Some((12, 1)));
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=9 4x4 @12"), "the document's rate, no `@` in the pattern");
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(7));
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..7, &src, &mut sink).unwrap();
    for (t, file) in [0usize, 0, 0, 1, 1, 2, 2].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "tick {t}: file {}", 7 + file);
    }
    println!("striaseqrateedl: `* UNA SEQRATE SEQ 12` + frame_%04d.png -> seq 7..=9 4x4 @12, files 7,7,7,8,8,9,9");
}

#[test]
fn striaseqrateedl_src_rate_wins() {
    let pat = striaimportimagesequence_dir("seqrateedl-wins", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20])]);
    let (tl, s, _) = striaseqrateedl_doc(4, (12, 1));
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@25/2")).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=8 4x4 @25/2"), "the operator's `@R` at open wins over the document's");
    assert_eq!(src.seq_rated(&tl).sources[0].seq_rate, Some((25, 2)), "and the next save writes it");
    println!("striaseqrateedl: SEQRATE 12 + pattern @25/2 -> @25/2, saved as 25/2");
}

#[test]
fn striaseqrateedl_save_writes_the_rate() {
    let pat = striaimportimagesequence_dir("seqrateedl-save", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20]), (9, [30, 30, 30])]);
    let (tl, s) = striaimportimagesequence_tl(7);
    let path = common::fresh_dir("striaseqrateedl", "save").join("seq.edl");
    std::fs::write(&path, edl::write(&tl, "seq").unwrap()).unwrap();
    let opened = edl::parse(&std::fs::read_to_string(&path).unwrap(), 25).unwrap();
    assert_eq!(opened.sources[0].seq_rate, None, "no SEQRATE line yet");
    let mut src = Sources::new(&opened);
    src.add_sequence(s, &format!("{pat}@12")).unwrap();
    let mut face = Face::new(EditorState::new(opened), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    assert!(!face.dirty(), "clean at open");
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("* UNA SEQRATE SEQ 12\n"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().sources[0].seq_rate, Some((12, 1)), "the reopened document carries the rate");
    assert!(!face.dirty(), "the save leaves the model alone");
    assert!(face.state.timeline.sources[0].seq_rate.is_none(), "the face's model is not rewritten");
    println!("striaseqrateedl: opened with @12, save -> `* UNA SEQRATE SEQ 12`, face clean");
}

#[test]
fn striaseqrateedl_animated_frames_across_ticks() {
    let pat = striaseqrateedl_gif_dir("anim");
    let (tl, s) = striaimportimagesequence_tl(6);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@25/3")).unwrap();
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(6), "two files at 25/3 on a 25/s timeline: 3 ticks each");
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..6, &src, &mut sink).unwrap();
    let (w, b) = ([255u8, 255, 255, 255].to_vec(), [0u8, 0, 0, 255].to_vec());
    for (t, want) in [&w, &b, &b, &w, &b, &b].into_iter().enumerate() {
        assert!(&sink.0[t].3 == want, "tick {t}: {:?}", sink.0[t].3);
    }
    let mut again = StriaTitleFrames::default();
    render(&tl, 1..2, &src, &mut again).unwrap();
    assert!(again.0[0].3 == b, "a repaint of tick 1 (a kept entry) is still canvas 1");
    println!("striaseqrateedl: two-frame GIFs @25/3 -> ticks W B B W B B (frame order, the last held)");
}

#[test]
fn striaseqrateedl_animated_default_shows_first_frame() {
    let pat = striaseqrateedl_gif_dir("anim-default");
    let (tl, s) = striaimportimagesequence_tl(2);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut sink = StriaTitleFrames::default();
    render(&tl, 0..2, &src, &mut sink).unwrap();
    for t in 0..2 {
        assert!(sink.0[t].3 == [255u8, 255, 255, 255].to_vec(), "tick {t}: one tick per file shows its canvas 0");
    }
    println!("striaseqrateedl: no rate -> each tick its file's first canvas");
}

// ---- STRIASEQFACE (LEDGER SR9088): the face's `seqrate` word, the effective rate, the summary's facts (named tail block) ----
// `seqrate [<rate>]` on the selected clip's sequence reel commits the model's `seq_rate` and the reel's length at it in ONE step
// (`EditorState::set_seq_rate`); the render, the schedule's length check, the save and the message row's reel line read the
// effective rate (the open rate while the model says what the document said, else the model's). Written, not run here.

/// A face over the three-file SEQ reel 7..=9 (4x4) at 25/s, its one clip `0..len` selected.
fn striaseqface_face(name: &str, len: i64) -> (Face, Timeline) {
    let pat = striaimportimagesequence_dir(name, 4, 4, &[(7, [200, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])]);
    let (tl, s) = striaimportimagesequence_tl(len);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut face = Face::new(EditorState::new(tl.clone()), src, (320, 160), PixelOrder::Rgba, false);
    face.state.select(0, 0).unwrap();
    (face, tl)
}

#[test]
fn striaseqface_word_sets_the_rate() {
    let (mut face, tl) = striaseqface_face("seqface-word", 3);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"));
    assert!(VERBS.contains(&"seqrate") && VERBS.last() == Some(&"help"), "seqrate is a transport word, help stays last");
    assert!(face.verb("seqrate 12"));
    assert_eq!(face.last_error, None);
    assert_eq!((face.state.timeline.sources[0].seq_rate, face.state.timeline.sources[0].duration), (Some((12, 1)), 7), "3 files at 12/s: ceil(75/12) ticks");
    assert_eq!(face.state.undo_depth(), 1, "one commit");
    assert!(face.dirty());
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4 @12"), "the message row names the word's rate");
    assert!(face.verb("seqrate 12"));
    assert_eq!(face.state.undo_depth(), 1, "the same rate again commits nothing");
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, tl, "undo restores the rate and the length");
    assert!(!face.dirty());
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"));
    println!("striaseqface: seqrate 12 -> (12,1) 7 ticks, `SEQ: seq 7..=9 4x4 @12`; undo -> clean");
}

#[test]
fn striaseqface_bare_word_cycles() {
    let (mut face, _) = striaseqface_face("seqface-cycle", 1);
    for want in [30, 50, 60, 12, 15] {
        assert!(face.verb("seqrate"));
        assert_eq!(face.last_error.take(), None, "-> {want}");
        assert_eq!(face.state.timeline.sources[0].seq_rate, Some((want, 1)), "the next of SEQ_FACE_RATES above the reel's rate");
    }
    assert_eq!(stria::nle::SEQ_FACE_RATES, [12, 15, 24, 25, 30, 50, 60]);
    println!("striaseqface: bare seqrate at 25/s -> 30, 50, 60, 12, 15");
}

#[test]
fn striaseqface_refusals_by_name() {
    let (mut face, tl) = striaseqface_face("seqface-refuse", 3);
    for (word, why) in [
        ("seqrate x", String::from("seqrate: SEQ: rate \"x\" is not a frame rate above 0 (N, N/D or N.F)")),
        ("seqrate 12 13", String::from("seqrate: SEQ: one rate word")),
        ("seqrate 50", format!("seqrate: SEQ: {}", timeline_core::EditError::OutOfSource)),
    ] {
        assert!(face.verb(word), "{word}");
        assert_eq!(face.last_error.take(), Some(why), "{word}");
        assert_eq!(face.state.timeline, tl, "{word}: the timeline unchanged");
    }
    face.state.deselect();
    assert!(face.verb("seqrate 12"));
    assert_eq!(face.last_error.take(), Some(format!("seqrate: {}", timeline_core::EditError::NoClip)));
    let (stl, ssrc) = synth_fixture();
    let mut movie = Face::new(EditorState::new(stl.clone()), ssrc, (320, 160), PixelOrder::Rgba, false);
    movie.state.select(0, 0).unwrap();
    let c = movie.state.selected().unwrap();
    let reel = stl.source(c.src).unwrap().reel.clone();
    assert!(movie.verb("seqrate 12"));
    assert_eq!(movie.last_error.take(), Some(format!("seqrate: {reel}: not an image sequence")));
    assert_eq!(movie.state.timeline, stl);
    let pat = striaimportimagesequence_dir("seqface-doc", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20])]);
    let (dtl, s, _) = striaseqrateedl_doc(4, (12, 1));
    let mut src = Sources::new(&dtl);
    src.add_sequence(s, &format!("{pat}@25/2")).unwrap();
    let mut doc = Face::new(EditorState::new(dtl.clone()), src, (320, 160), PixelOrder::Rgba, false);
    doc.state.select(0, 0).unwrap();
    assert!(doc.verb("seqrate 12"));
    assert_eq!(doc.last_error.take().as_deref(), Some("seqrate: SEQ: 12 is the document's rate; the open @25/2 holds"));
    assert_eq!(doc.state.timeline, dtl);
    println!("striaseqface: refusals named: bad rate, two words, past the end, no clip, a movie reel, the document's rate");
}

#[test]
fn striaseqface_render_and_schedule_follow() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let pat = striaimportimagesequence_dir("seqface-render", 4, 4, &[(7, cols[0]), (8, cols[1]), (9, cols[2])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    let mut st = EditorState::new(tl);
    let (rate, dur) = src.seq_rerate(&st.timeline, s, Some("12")).unwrap().expect("a new rate");
    assert_eq!((rate, dur), ((12, 1), 7));
    st.set_seq_rate(s, rate, dur).unwrap();
    st.select(0, 0).unwrap();
    for _ in 0..4 {
        st.verb("}").unwrap().unwrap();
    }
    assert_eq!(st.timeline.tracks[0].clips[0].src_out, 7, "the clip reaches the reel's new length");
    assert_eq!(timeline_core::SourceIndex::duration(&src, s), Some(3), "the open length is unchanged");
    let mut sink = StriaTitleFrames::default();
    render(&st.timeline, 0..7, &src, &mut sink).unwrap();
    for (t, file) in [0usize, 0, 0, 1, 1, 2, 2].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "tick {t}: file {}", 7 + file);
    }
    assert_eq!(src.summary_in(&st.timeline, s).as_deref(), Some("seq 7..=9 4x4 @12"));
    println!("striaseqface: seqrate 12 + }} x4 -> render 0..7 files 7,7,7,8,8,9,9 (schedule reads the effective length)");
}

#[test]
fn striaseqface_save_writes_the_word_rate() {
    let (face, tl) = striaseqface_face("seqface-save", 3);
    let path = common::fresh_dir("striaseqface", "save").join("seq.edl");
    std::fs::write(&path, edl::write(&tl, "seq").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb("seqrate 25/2"));
    assert!(face.dirty());
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("* UNA SEQRATE SEQ 25/2\n"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().sources[0].seq_rate, Some((25, 2)));
    assert!(!face.dirty(), "clean after the save");
    println!("striaseqface: seqrate 25/2 + save -> `* UNA SEQRATE SEQ 25/2`");
}

#[test]
fn striaseqface_summary_names_holes() {
    let pat = striaimportimagesequence_dir("seqface-holes", 4, 4, &[(7, [1, 2, 3]), (9, [4, 5, 6])]);
    let (tl, s) = striaimportimagesequence_tl(3);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &pat).unwrap();
    assert_eq!(src.summary(s).as_deref(), Some("seq 7..=9 4x4 2 of 3 files"), "a hole names the files found");
    println!("striaseqface: files 7, 9 -> seq 7..=9 4x4 2 of 3 files (orientation: striaseqthree_jpeg_exif6_is_upright)");
}

// ---- STRIASEQIMPORT (LEDGER SR9122): the face's `seq` word opens an image sequence as a new reel (named tail block) ----
// `seq <reel> <pattern>[@rate]` opens the pattern through `Sources::add_sequence` and lays the reel's whole length at the
// playhead in ONE commit (`EditorState::add_reel`); the new clip is selected, so the reel line names it. Written, not run here.

/// A face over an empty 25 fps timeline with one video track, no sources; and the three-file 4x4 pattern 7..=9.
fn striaseqimport_face(name: &str) -> (Face, Timeline, String) {
    let pat = striaimportimagesequence_dir(name, 4, 4, &[(7, [200, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])]);
    let mut tl = Timeline::new(25);
    tl.add_track(Kind::Video);
    let face = Face::new(EditorState::new(tl.clone()), Sources::new(&tl), (320, 160), PixelOrder::Rgba, false);
    (face, tl, pat)
}

#[test]
fn striaseqimport_word_adds_the_reel() {
    let (mut face, tl, pat) = striaseqimport_face("seqimport-add");
    assert!(VERBS.contains(&"seq") && VERBS.last() == Some(&"help"), "seq is a transport word, help stays last");
    assert!(face.verb(&format!("seq SHOT {pat}")));
    assert_eq!(face.last_error, None);
    let s = face.state.timeline.source_by_reel("SHOT").expect("the new reel");
    assert_eq!((s.id, s.duration, s.seq_rate), (SourceId(0), 3, None), "3 files, one per tick");
    assert_eq!(face.state.timeline.tracks[0].clips, vec![Clip::new(SourceId(0), 0, 3, 0)], "the whole reel at the playhead");
    assert_eq!(face.state.selection, Some((0, 0)));
    assert_eq!(face.state.undo_depth(), 1, "one commit");
    assert!(face.dirty());
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 7..=9 4x4"), "the message row names the new reel");
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline, tl, "undo removes the reel and its clip");
    assert!(!face.dirty());
    println!("striaseqimport: seq SHOT <pat> -> reel SHOT 3 ticks at 0, `SHOT: seq 7..=9 4x4`; undo -> clean");
}

#[test]
fn striaseqimport_rate_rides_the_pattern() {
    let (face, tl, pat) = striaseqimport_face("seqimport-rate");
    let path = common::fresh_dir("striaseqimport", "save").join("seq.edl");
    std::fs::write(&path, edl::write(&tl, "seq").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {pat}@12")));
    assert_eq!(face.last_error, None);
    let s = face.state.timeline.source_by_reel("SHOT").expect("the new reel");
    assert_eq!((s.duration, s.seq_rate), (7, Some((12, 1))), "3 files at 12/s: ceil(75/12) ticks");
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 7..=9 4x4 @12"));
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("* UNA SEQRATE SHOT 12\n"), "{text}");
    println!("striaseqimport: seq SHOT <pat>@12 -> (12,1) 7 ticks; save -> `* UNA SEQRATE SHOT 12`");
}

#[test]
fn striaseqimport_refusals_by_name() {
    let (mut face, tl, pat) = striaseqimport_face("seqimport-refuse");
    let dir = pat.strip_suffix("/frame_%04d.png").unwrap().to_string();
    for (word, why) in [
        (String::from("seq"), format!("seq: {}", stria::nle_face::SEQ_USAGE)),
        (String::from("seq SHOT"), format!("seq: {}", stria::nle_face::SEQ_USAGE)),
        (format!("seq ABCDEFGHI {pat}"), format!("seq: ABCDEFGHI: {}", edl::EdlError::Reel)),
        (format!("seq NOPE {dir}/plain.png"), format!("seq: NOPE: demux: image sequence {dir}/plain.png: no %d or %0Nd in the path")),
        (format!("seq NONE {dir}/zz_%04d.png"), format!("seq: NONE: demux: image sequence {dir}/zz_%04d.png: no file matches")),
    ] {
        assert!(face.verb(&word), "{word}");
        assert_eq!(face.last_error.take(), Some(why), "{word}");
        assert_eq!((&face.state.timeline, face.state.undo_depth()), (&tl, 0), "{word}: nothing committed");
    }
    assert!(face.verb(&format!("seq SHOT {pat}")));
    assert_eq!(face.last_error.take(), None);
    let once = face.state.timeline.clone();
    assert!(face.verb(&format!("seq SHOT {pat}")));
    assert_eq!(face.last_error.take().as_deref(), Some("seq: SHOT: reel taken"));
    assert_eq!(face.state.timeline, once);
    let mut atl = Timeline::new(25);
    atl.add_track(Kind::Audio);
    let mut audio = Face::new(EditorState::new(atl.clone()), Sources::new(&atl), (320, 160), PixelOrder::Rgba, false);
    assert!(audio.verb(&format!("seq SHOT {pat}")));
    assert_eq!(audio.last_error.take(), Some(format!("seq: {}", timeline_core::EditError::NoTrack)));
    assert_eq!(audio.state.timeline, atl);
    println!("striaseqimport: refusals named: usage, reel not CMX, no %d, no file matches, reel taken, no video track");
}

#[test]
fn striaseqimport_undone_id_is_no_title_reel() {
    let (face, tl, pat) = striaseqimport_face("seqimport-stale");
    let path = common::fresh_dir("striaseqimport", "stale").join("stale.edl");
    std::fs::write(&path, edl::write(&tl, "stale").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {pat}@12")));
    assert!(face.verb("undo"));
    assert!(face.verb("title Hello"));
    assert_eq!(face.last_error.take(), None);
    let t = face.state.timeline.source_by_reel("T1").expect("the title");
    assert_eq!(t.id, SourceId(0), "the title took the undone import's id");
    assert_eq!(face.state.selection, Some((0, 0)), "the title clip selected");
    assert_eq!(face.reel_line(), None, "a title has no reel line (no stale sequence summary)");
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("SEQRATE"), "the save writes no SEQRATE for the title: {text}");
    println!("striaseqimport: seq + undo + title -> T1 on id 0 reads no stale sequence");
}

// ---- STRIASEQPATH (LEDGER SR9144): the sequence pattern in the document, a reopen with no --src (named tail block) ----
// The save copy (`Sources::seq_rated`) writes `* UNA SEQPATH <reel> "<pattern>"` for every opened sequence reel; a loader
// with no `--src` opens it through `Sources::add_doc_sequence` (THE open road `add_sequence`); a pattern that fails to open
// is a named refusal (`Sources::seq_lost`, the face's message row at `Face::new`) and the document still loads. Written,
// not run here.

#[test]
fn striaseqpath_save_reopens_without_src() {
    let cols = [[200, 10, 10], [10, 200, 10], [10, 10, 200]];
    let (face, tl, pat) = striaseqimport_face("seqpath-reopen");
    let path = common::fresh_dir("striaseqpath", "reopen").join("seq.edl");
    std::fs::write(&path, edl::write(&tl, "seq").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {pat}@12")));
    assert_eq!(face.last_error, None);
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("* UNA SEQRATE SHOT 12\n* UNA SEQPATH SHOT \"{pat}\" 4x4\n")), "the pattern without its @12: {text}");
    let opened = edl::parse(&text, 25).unwrap();
    let s = opened.source_by_reel("SHOT").expect("the reel").clone();
    assert_eq!(s.seq_path.as_deref(), Some(pat.as_str()));
    let mut src = Sources::new(&opened);
    assert_eq!(src.add_doc_sequence(&s), Some(true), "opened with no --src");
    assert_eq!(src.seq_lost(), None);
    assert_eq!(src.summary(s.id).as_deref(), Some("seq 7..=9 4x4 @12"), "the document's rate");
    let mut sink = StriaTitleFrames::default();
    render(&opened, 0..7, &src, &mut sink).unwrap();
    for (t, file) in [0usize, 0, 0, 1, 1, 2, 2].into_iter().enumerate() {
        assert!(sink.0[t].3 == striaimportimagesequence_px(4, 4, cols[file]), "tick {t}: file {}", 7 + file);
    }
    println!("striaseqpath: seq SHOT <pat>@12 + save -> SEQPATH; reparse + add_doc_sequence -> seq 7..=9 4x4 @12, frames 7,7,7,8,8,9,9");
}

#[test]
fn striaseqpath_src_reel_saves_its_pattern() {
    let pat = striaimportimagesequence_dir("seqpath-src", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20])]);
    let (tl, s) = striaimportimagesequence_tl(2);
    let mut src = Sources::new(&tl);
    src.add_sequence(s, &format!("{pat}@25/2")).unwrap();
    let saved = src.seq_rated(&tl);
    assert_eq!(saved.sources[0].seq_path.as_deref(), Some(pat.as_str()), "the --src pattern, no @R");
    assert_eq!(saved.sources[0].seq_rate, Some((25, 2)), "the rate rides SEQRATE");
    assert!(tl.sources[0].seq_path.is_none(), "the model is not rewritten");
    let text = edl::write(&saved, "SEQ").unwrap();
    assert!(text.contains(&format!("* UNA SEQRATE SEQ 25/2\n* UNA SEQPATH SEQ \"{pat}\" 4x4\n")), "{text}");
}

#[test]
fn striaseqpath_missing_dir_keeps_the_doc() {
    let d = common::fresh_dir("striaseqpath", "lost");
    let gone = format!("{}/gone/frame_%04d.png", d.display());
    let (mut tl, _) = striaimportimagesequence_tl(3);
    tl.sources[0].seq_path = Some(gone.clone());
    let path = d.join("lost.edl");
    let text = edl::write(&tl, "lost").unwrap();
    std::fs::write(&path, &text).unwrap();
    let opened = edl::parse(&text, 25).unwrap();
    let s = opened.sources[0].clone();
    let mut src = Sources::new(&opened);
    assert_eq!(src.add_doc_sequence(&s), Some(false), "refused, not a panic or a die");
    let lost = src.seq_lost().expect("the refusal");
    assert!(lost.starts_with("SEQ: ") && lost.contains(&gone), "names the reel and the pattern: {lost}");
    assert_eq!(src.summary(s.id), None, "the reel stays empty");
    let mut face = Face::new(EditorState::new(opened.clone()), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    assert_eq!(face.last_error.take().as_deref(), Some(lost.as_str()), "the message row names it");
    assert_eq!(face.state.timeline, opened, "the document loaded whole");
    assert!(!face.dirty());
    face.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text.replace(&format!("\"{}/", d.display()), "\""), "the save writes the lost pattern back, relative to the document's folder (STRIASEQRELINK SR9174)");
    println!("striaseqpath: SEQPATH to a missing dir -> `{lost}` on the message row, the document loads and saves unchanged");
}

#[test]
fn striaseqpath_title_has_no_path() {
    let (face, tl, pat) = striaseqimport_face("seqpath-title");
    let path = common::fresh_dir("striaseqpath", "title").join("title.edl");
    std::fs::write(&path, edl::write(&tl, "title").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {pat}")));
    assert!(face.verb("undo"));
    assert!(face.verb("title Hello"));
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("SEQPATH"), "a title on an undone import's id writes no pattern: {text}");
}

// ---- STRIASEQRELINK (LEDGER SR9174): `seq-relink` repoints a sequence reel; a pattern relative to the document (named tail block) ----
// `seq-relink <reel> <pattern>` reopens the reel through `Sources::seq_relink` (THE open road `add_sequence`), refused by
// name with the old reel kept when the length or size differs, and commits the model's pattern once (`set_seq_path`); the
// save writes a pattern under the document's folder relative to it (`seq_doc_rel`) and the loaders read it back against
// that folder (`seq_doc_resolve`). Written, not run here.

/// A face over a document whose sequence reel `SEQ` (3 ticks) points at a missing folder: (face, doc path, lost pattern).
fn striaseqrelink_lost_face(name: &str) -> (Face, std::path::PathBuf, String) {
    let d = common::fresh_dir("striaseqrelink", name);
    let gone = format!("{}/gone/frame_%04d.png", d.display());
    let (mut tl, _) = striaimportimagesequence_tl(3);
    tl.sources[0].seq_path = Some(gone.clone());
    let path = d.join("lost.edl");
    let text = edl::write(&tl, "lost").unwrap();
    std::fs::write(&path, &text).unwrap();
    let opened = edl::parse(&text, 25).unwrap();
    let mut src = Sources::new(&opened);
    assert_eq!(src.add_doc_sequence(&opened.sources[0]), Some(false));
    let mut face = Face::new(EditorState::new(opened), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    face.last_error = None;
    face.state.select(0, 0).unwrap();
    (face, path, gone)
}

#[test]
fn striaseqrelink_lost_reel_relinks_in_one_commit() {
    let (mut face, path, gone) = striaseqrelink_lost_face("lost");
    assert!(VERBS.contains(&"seq-relink") && VERBS.last() == Some(&"help"), "seq-relink is a transport word, help stays last");
    assert_eq!(face.reel_line(), None, "the lost reel has nothing to say");
    let pat = striaimportimagesequence_dir("relink-new", 4, 4, &[(7, [200, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])]);
    assert!(face.verb(&format!("seq-relink SEQ {pat}")));
    assert_eq!(face.last_error, None);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"), "the reel opened at the new pattern");
    assert_eq!(face.state.timeline.sources[0].seq_path.as_deref(), Some(pat.as_str()), "outside the doc's folder: absolute");
    assert_eq!(face.state.undo_depth(), 1, "one commit");
    assert!(face.dirty());
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("* UNA SEQPATH SEQ \"{pat}\" 4x4\n")), "{text}");
    assert!(face.verb("undo"));
    assert_eq!(face.state.timeline.sources[0].seq_path.as_deref(), Some(gone.as_str()), "undo restores the model's pattern");
    println!("striaseqrelink: lost SEQ -> seq-relink SEQ <pat> -> `SEQ: seq 7..=9 4x4`, one commit, saved SEQPATH; undo -> the lost pattern");
}

#[test]
fn striaseqrelink_same_place_commits_nothing() {
    let (mut face, _, _) = striaseqrelink_lost_face("same");
    let pat = striaimportimagesequence_dir("relink-same", 4, 4, &[(1, [10, 10, 10]), (2, [20, 20, 20]), (3, [30, 30, 30])]);
    assert!(face.verb(&format!("seq-relink SEQ {pat}")));
    assert_eq!(face.state.undo_depth(), 1);
    assert!(face.verb(&format!("seq-relink SEQ {pat}")));
    assert_eq!(face.last_error, None);
    assert_eq!(face.state.undo_depth(), 1, "the reel already points there: no second commit");
}

#[test]
fn striaseqrelink_refuses_count_and_size() {
    let (mut face, _, gone) = striaseqrelink_lost_face("count");
    let short = striaimportimagesequence_dir("relink-short", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20])]);
    assert!(face.verb(&format!("seq-relink SEQ {short}")));
    assert_eq!(face.last_error.take().as_deref(), Some("seq-relink: SEQ: 2 ticks of files, the reel is 3"));
    assert_eq!(face.state.timeline.sources[0].seq_path.as_deref(), Some(gone.as_str()), "the model unchanged");
    assert_eq!(face.state.undo_depth(), 0);
    assert!(!face.dirty());
    assert_eq!(face.reel_line(), None, "still lost");

    let (mut face, _, pat) = striaseqimport_face("relink-size");
    assert!(face.verb(&format!("seq SHOT {pat}")));
    let big = striaimportimagesequence_dir("relink-big", 8, 8, &[(7, [10, 10, 10]), (8, [20, 20, 20]), (9, [30, 30, 30])]);
    assert!(face.verb(&format!("seq-relink SHOT {big}")));
    assert_eq!(face.last_error.take().as_deref(), Some("seq-relink: SHOT: 8x8 frames, the reel is 4x4"));
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 7..=9 4x4"), "the old reel kept");
    assert_eq!(face.state.undo_depth(), 1, "the import only");
    println!("striaseqrelink: 2 files for 3 ticks and 8x8 for 4x4 refused by name, the reel kept");
}

#[test]
fn striaseqrelink_refusals_by_name() {
    let (mut face, _, pat) = striaseqimport_face("relink-refuse");
    let tl = face.state.timeline.clone();
    assert!(face.verb("seq-relink"));
    assert_eq!(face.last_error.take(), Some(format!("seq-relink: {}", stria::nle_face::SEQ_RELINK_USAGE)));
    assert!(face.verb(&format!("seq-relink NOPE {pat}")));
    assert_eq!(face.last_error.take().as_deref(), Some("seq-relink: NOPE: no such reel"));
    assert_eq!(face.state.timeline, tl);
    assert!(face.verb("title Hello"));
    let reel = face.state.timeline.sources.last().unwrap().reel.clone();
    assert!(face.verb(&format!("seq-relink {reel} {pat}")));
    assert_eq!(face.last_error.take(), Some(format!("seq-relink: {reel}: not an image sequence")));
}

#[test]
fn striaseqrelink_docrel_folder_moves() {
    let d = common::fresh_dir("striaseqrelink", "proj");
    std::fs::create_dir_all(d.join("frames")).unwrap();
    for (n, c) in [(7u64, [200u8, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])] {
        let png = gneiss_pal::dsp::image::encode_rgba(4, 4, &striaimportimagesequence_px(4, 4, c)).unwrap();
        std::fs::write(d.join(format!("frames/frame_{n:04}.png")), png).unwrap();
    }
    let path = d.join("seq.edl");
    let mut tl = Timeline::new(25);
    tl.add_track(Kind::Video);
    std::fs::write(&path, edl::write(&tl, "seq").unwrap()).unwrap();
    let mut face = Face::new(EditorState::new(tl.clone()), Sources::new(&tl), (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {}/frames/frame_%04d.png", d.display())));
    assert_eq!(face.last_error, None);
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("* UNA SEQPATH SHOT \"frames/frame_%04d.png\" 4x4\n"), "under the doc's folder: relative: {text}");
    assert_eq!(stria::nle::seq_doc_rel_path("/elsewhere/f_%04d.png", &path), "/elsewhere/f_%04d.png", "outside: absolute");
    let sibling = format!("{}x/f_%04d.png", d.display());
    assert_eq!(stria::nle::seq_doc_rel_path(&sibling, &path), sibling, "a sibling folder sharing the name's start: absolute");

    let moved = d.with_file_name(format!("{}-moved", d.file_name().unwrap().to_str().unwrap()));
    let _ = std::fs::remove_dir_all(&moved);
    std::fs::rename(&d, &moved).unwrap();
    let doc = moved.join("seq.edl");
    let opened = edl::parse(&std::fs::read_to_string(&doc).unwrap(), 25).unwrap();
    let s = opened.source_by_reel("SHOT").expect("the reel").clone();
    assert_eq!(s.seq_path.as_deref(), Some("frames/frame_%04d.png"), "the model keeps the document's text");
    let mut src = Sources::new(&opened);
    assert_eq!(src.add_doc_sequence(&stria::nle::seq_doc_resolve(&s, &doc)), Some(true), "read against the moved folder");
    assert_eq!(src.summary(s.id).as_deref(), Some("seq 7..=9 4x4"));
    let mut sink = StriaTitleFrames::default();
    render(&opened, 0..3, &src, &mut sink).unwrap();
    assert!(sink.0[2].3 == striaimportimagesequence_px(4, 4, [10, 10, 200]), "tick 2: file 9");
    let _ = std::fs::remove_dir_all(&moved);
    println!("striaseqrelink: SEQPATH \"frames/frame_%04d.png\" under the doc; folder moved -> reopens 7..=9 4x4");
}

// ---- STRIASEQRELINKUNDO (LEDGER SR9196): undo / redo reopen the reel; the frame size on the SEQPATH line (named tail block) ----
// An undo or redo that changes a sequence reel's pattern reopens the reel from the model (`Sources::seq_reopen`, THE
// document open road `add_doc_sequence`); a refusal leaves the reel lost and names it on the message row; a reel the
// model names no pattern for returns to the pattern it had before its first relink. The save writes the open frame
// size on the SEQPATH line and a relink of a lost reel is checked against it. Written, not run here.

/// A face over a document whose sequence reel `SEQ` (3 ticks) opened from SEQPATH `pat` (`size` on the line): (face, doc).
fn striaseqrelinkundo_doc_face(name: &str, pat: &str, size: Option<(u32, u32)>) -> (Face, std::path::PathBuf) {
    let d = common::fresh_dir("striaseqrelinkundo", name);
    let (mut tl, _) = striaimportimagesequence_tl(3);
    tl.sources[0].seq_path = Some(String::from(pat));
    tl.sources[0].seq_size = size;
    let path = d.join("doc.edl");
    let text = edl::write(&tl, "doc").unwrap();
    std::fs::write(&path, &text).unwrap();
    let opened = edl::parse(&text, 25).unwrap();
    assert_eq!(opened.sources[0].seq_size, size, "the SEQPATH line carries the size");
    let mut src = Sources::new(&opened);
    let _ = src.add_doc_sequence(&stria::nle::seq_doc_resolve(&opened.sources[0], &path));
    let mut face = Face::new(EditorState::new(opened), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(path.as_path()));
    face.last_error = None;
    face.state.select(0, 0).unwrap();
    (face, path)
}

#[test]
fn striaseqrelinkundo_undo_reopens_the_old_files() {
    let a = striaimportimagesequence_dir("undo-a", 4, 4, &[(7, [200, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])]);
    let b = striaimportimagesequence_dir("undo-b", 4, 4, &[(1, [10, 10, 10]), (2, [20, 20, 20]), (3, [30, 30, 30])]);
    let (mut face, _) = striaseqrelinkundo_doc_face("reopen", &a, None);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"));
    assert!(face.verb(&format!("seq-relink SEQ {b}")));
    assert_eq!(face.last_error, None);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 1..=3 4x4"));
    assert!(face.dirty());
    assert!(face.verb("undo"));
    assert_eq!(face.last_error, None, "the old files open");
    assert_eq!(face.state.timeline.sources[0].seq_path.as_deref(), Some(a.as_str()));
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"), "the picture follows the undone pattern");
    assert!(!face.dirty());
    assert!(face.verb("redo"));
    assert_eq!(face.last_error, None);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 1..=3 4x4"), "and the redone one");
    assert!(face.dirty());
    assert!(face.verb("undo") && face.verb("undo"), "an undo with nothing to undo is still taken");
    assert_eq!((face.last_error.as_deref(), face.reel_line().as_deref()), (None, Some("SEQ: seq 7..=9 4x4")));
    println!("striaseqrelinkundo: A 7..=9 -> relink B 1..=3; undo -> 7..=9 clean; redo -> 1..=3 dirty");
}

#[test]
fn striaseqrelinkundo_undo_to_lost_names_it() {
    let (mut face, _, gone) = striaseqrelink_lost_face("undo-lost");
    let pat = striaimportimagesequence_dir("undo-lost-new", 4, 4, &[(7, [200, 10, 10]), (8, [10, 200, 10]), (9, [10, 10, 200])]);
    assert!(face.verb(&format!("seq-relink SEQ {pat}")));
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"));
    assert!(face.verb("undo"));
    let e = face.last_error.take().expect("the refused reopen is named");
    assert!(e.starts_with("undo: SEQ: image sequence ") && e.contains(&gone), "{e}");
    assert_eq!(face.reel_line(), None, "the reel reads lost, as at load");
    assert!(!face.dirty(), "the undo stands");
    assert!(face.verb("redo"));
    assert_eq!(face.last_error, None);
    assert_eq!(face.reel_line().as_deref(), Some("SEQ: seq 7..=9 4x4"), "redo reopens the relinked files");
    println!("striaseqrelinkundo: lost SEQ relinked, undo -> `{e}`, reel lost; redo -> reopened");
}

#[test]
fn striaseqrelinkundo_word_reel_undo_returns_to_base() {
    let (mut face, _, pat) = striaseqimport_face("undo-base");
    assert!(face.verb(&format!("seq SHOT {pat}")));
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 7..=9 4x4"));
    assert!(face.state.timeline.source_by_reel("SHOT").unwrap().seq_path.is_none(), "the word's reel has no model pattern");
    let b = striaimportimagesequence_dir("undo-base-b", 4, 4, &[(1, [10, 10, 10]), (2, [20, 20, 20]), (3, [30, 30, 30])]);
    assert!(face.verb(&format!("seq-relink SHOT {b}")));
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 1..=3 4x4"));
    assert!(face.verb("undo"));
    assert_eq!(face.last_error, None);
    assert!(face.state.timeline.source_by_reel("SHOT").unwrap().seq_path.is_none());
    assert_eq!(face.reel_line().as_deref(), Some("SHOT: seq 7..=9 4x4"), "back to the pattern before the first relink");
    println!("striaseqrelinkundo: seq SHOT (no model pattern) -> relink -> undo -> the base files 7..=9");
}

#[test]
fn striaseqrelinkundo_size_rides_seqpath() {
    let (face, tl, pat) = striaseqimport_face("size-save");
    let path = common::fresh_dir("striaseqrelinkundo", "size").join("size.edl");
    std::fs::write(&path, edl::write(&tl, "size").unwrap()).unwrap();
    let mut face = face.with_doc(Some(path.as_path()));
    assert!(face.verb(&format!("seq SHOT {pat}")));
    face.save().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("* UNA SEQPATH SHOT \"{pat}\" 4x4\n")), "{text}");
    let s = edl::parse(&text, 25).unwrap().source_by_reel("SHOT").unwrap().clone();
    assert_eq!(s.seq_size, Some((4, 4)));
    let older = edl::parse(&text.replace("\" 4x4\n", "\"\n"), 25).unwrap();
    assert_eq!(older.source_by_reel("SHOT").unwrap().seq_size, None, "an older line still reads");
    println!("striaseqrelinkundo: save -> `* UNA SEQPATH SHOT \"<pat>\" 4x4`; reparse -> (4, 4)");
}

#[test]
fn striaseqrelinkundo_lost_relink_checks_size() {
    let d = common::fresh_dir("striaseqrelinkundo", "lost-size");
    let gone = format!("{}/gone/frame_%04d.png", d.display());
    let (mut face, _) = striaseqrelinkundo_doc_face("lost-size-doc", &gone, Some((4, 4)));
    assert_eq!(face.reel_line(), None, "lost");
    let big = striaimportimagesequence_dir("lost-size-big", 8, 8, &[(7, [10, 10, 10]), (8, [20, 20, 20]), (9, [30, 30, 30])]);
    assert!(face.verb(&format!("seq-relink SEQ {big}")));
    assert_eq!(face.last_error.take().as_deref(), Some("seq-relink: SEQ: 8x8 frames, the reel is 4x4"));
    assert_eq!((face.state.undo_depth(), face.reel_line()), (0, None), "refused: still lost, nothing committed");
    let fit = striaimportimagesequence_dir("lost-size-fit", 4, 4, &[(7, [10, 10, 10]), (8, [20, 20, 20]), (9, [30, 30, 30])]);
    assert!(face.verb(&format!("seq-relink SEQ {fit}")));
    assert_eq!(face.last_error, None);
    assert_eq!((face.state.undo_depth(), face.reel_line().as_deref()), (1, Some("SEQ: seq 7..=9 4x4")));
    println!("striaseqrelinkundo: lost SEQ (4x4 in the document) -> 8x8 refused by name, 4x4 relinks");
}
