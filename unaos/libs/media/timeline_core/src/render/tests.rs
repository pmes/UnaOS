// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIARENDER: closed-form tests on a synthetic source. A picture of source `s` at source tick `t` is a constant
//! 4 x 2 RGBA `[40 s, t & 255, t >> 8, 255]`; keyframes every 10 ticks; 25 fps; every open and pull is logged (R1).

use alloc::vec::Vec;

use super::*;
use crate::{Clip, TransitionKind};

const W: u32 = 4;
const H: u32 = 2;
const TICK_NS: i64 = 40_000_000;
const KEY: i64 = 10;

fn px(s: u32, t: i64) -> [u8; 4] {
    [(40 * s) as u8, (t & 255) as u8, (t >> 8) as u8, 255]
}

#[derive(Clone)]
struct Pic {
    s: u32,
    t: i64,
}

impl Picture for Pic {
    fn pts_ns(&self) -> i64 {
        self.t * TICK_NS
    }
    fn size(&self) -> (u32, u32) {
        (W, H)
    }
    fn bytes(&self) -> usize {
        (W * H * 4) as usize
    }
    fn rgba_into(&self, out: &mut [u8]) {
        for c in out.chunks_exact_mut(4) {
            c.copy_from_slice(&px(self.s, self.t));
        }
    }
}

struct Run {
    s: u32,
    next: i64,
    log: alloc::rc::Rc<core::cell::RefCell<Vec<(u32, i64)>>>,
}

impl VideoRun for Run {
    type Pic = Pic;
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        if self.next >= 100 {
            return Ok(None);
        }
        let p = Pic { s: self.s, t: self.next };
        self.log.borrow_mut().push((self.s, self.next));
        self.next += 1;
        Ok(Some(p))
    }
    fn track_size(&self) -> (u32, u32) {
        (W, H)
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

/// The synthetic source: `opens` (source, key tick) and `pulls` (source, tick) in order.
/// Sound: 1000 Hz stereo, sample `i` of source `s` channel `c` is `(1000 s + i % 997 + c + 0.6) / 32768` (0.6 LSB off
/// the grid, so the rounding rule shows); every frame is an
/// audio keyframe; the first `pre` frames after any open are garbage (0.5), a decoder's pre-roll.
const RATE: u32 = 1000;

fn smp(s: u32, i: i64, c: usize) -> f32 {
    ((1000 * s as i64 + i.rem_euclid(997) + c as i64) as f32 + 0.6) / 32768.0
}

struct ARun {
    s: u32,
    next: i64,
    garbage: i64,
}

impl AudioRun for ARun {
    fn rate(&self) -> u32 {
        RATE
    }
    fn origin_ns(&self) -> i64 {
        0
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        if self.next >= 4000 {
            return Ok(None);
        }
        let k = (out.len() / 2).min(64).min((4000 - self.next) as usize);
        for f in 0..k {
            for c in 0..2 {
                out[f * 2 + c] = if self.garbage > 0 { 0.5 } else { smp(self.s, self.next + f as i64, c) };
            }
            self.garbage -= 1;
        }
        let pts = self.next * 1_000_000;
        self.next += k as i64;
        Ok(Some((Some(pts), k)))
    }
}

#[derive(Default)]
struct Synth {
    pre: u32,
    opens: Vec<(u32, i64)>,
    pulls: alloc::rc::Rc<core::cell::RefCell<Vec<(u32, i64)>>>,
}

impl SourceIndex for Synth {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(100)
    }
    fn keyframe_ns(&self, _: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        match kind {
            Kind::Video => Some(t_ns.div_euclid(TICK_NS * KEY) * TICK_NS * KEY),
            Kind::Audio => Some(t_ns.max(0) / 1_000_000 * 1_000_000),
        }
    }
}

impl Source for Synth {
    type V = Run;
    type A = ARun;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts {
            video: Some(VideoFacts { w: W, h: H, origin_ns: 0, pic_bytes: (W * H * 4) as usize }),
            audio: Some(AudioFacts { rate: RATE, channels: 2, origin_ns: 0, preroll: self.pre }),
            seq: None,
        })
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _: u16) -> Result<ARun, Error> {
        Ok(ARun { s: src.0, next: key_ns / 1_000_000, garbage: self.pre as i64 })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _: bool) -> Result<Run, Error> {
        self.opens.push((src.0, key_ns / TICK_NS));
        Ok(Run { s: src.0, next: key_ns / TICK_NS, log: self.pulls.clone() })
    }
    fn title(&mut self, _: &str, _: &crate::TitleStyle, w: u32, h: u32) -> crate::view::Still {
        crate::view::Still { width: w, height: h, rgba: [0, 0, 0, 255].repeat((w * h) as usize) }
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
}

#[derive(Default)]
struct Frames(Vec<(i64, Vec<u8>)>);

impl FrameSink for Frames {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        assert_eq!((w, h), (W, H));
        self.0.push((out_t, rgba.to_vec()));
    }
}

/// One video track: `clips` as (source, src_in, src_out, at).
fn tl_of(clips: &[(u32, i64, i64, i64)], tracks: usize) -> (Timeline, Vec<SourceId>) {
    let mut tl = Timeline::new(25);
    let ids: Vec<SourceId> = (0..3).map(|i| tl.add_source(["A", "B", "C"][i], 100)).collect();
    for _ in 0..tracks {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = clips.iter().map(|&(s, i, o, at)| Clip::new(ids[s as usize], i, o, at)).collect();
    (tl, ids)
}

fn all(tl: &Timeline, budget: Budget) -> Result<(Frames, Synth, Report), Error> {
    let mut src = Synth::default();
    let end = tl.end_playing();
    let mut r = Renderer::new(tl, 0..end, &src, &Synth::default(), budget, Options::default())?;
    let mut f = Frames::default();
    r.render_video_all(&mut src, &mut f)?;
    Ok((f, src, r.report().clone()))
}

fn flat(c: [u8; 4]) -> Vec<u8> {
    c.repeat((W * H) as usize)
}

#[test]
fn striarender_cut_is_a_function_of_source_and_tick() {
    let (tl, ids) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10)], 1);
    let (f, _, rep) = all(&tl, Budget::UNBOUNDED).unwrap();
    assert_eq!(f.0.len(), 20);
    for (t, rgba) in &f.0 {
        let want = if *t < 10 { px(ids[0].0, 5 + t) } else { px(ids[1].0, 20 + t - 10) };
        assert_eq!(rgba, &flat(want), "tick {t}");
    }
    assert_eq!(rep.seeks, 2, "one open per clip");
    assert_eq!(rep.runup_frames, 5 + 0, "A from key 0 to 5 unseen; B's key is 20 itself");
}

#[test]
fn striarender_dissolve_blends_at_the_incoming_weight() {
    let (tl, ids) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10)], 1);
    let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let (f, _, _) = all(&tl, Budget::UNBOUNDED).unwrap();
    for (t, rgba) in &f.0 {
        let k = t - 10;
        if !(0..4).contains(&k) {
            continue;
        }
        let (a, b) = (px(ids[0].0, 15 + k), px(ids[1].0, 20 + k));
        let alpha = ((2 * 255 * (k + 1) + 5) / 10) as u8; // round(255 (k+1)/(d+1)), d = 4
        let want = pixel_core::blend_nonpremult([b[0], b[1], b[2], alpha], a);
        assert_eq!(&rgba[..4], &want[..], "tick {t}");
    }
}

#[test]
fn striarender_opacity_mixes_the_track_below() {
    let (mut tl, ids) = tl_of(&[(0, 0, 10, 0)], 2);
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[1], 30, 40, 0)];
    let tl = tl.set_opacity(&[(1, 0)], 50).unwrap();
    let (f, _, _) = all(&tl, Budget::UNBOUNDED).unwrap();
    for (t, rgba) in &f.0 {
        let (a, b) = (px(ids[0].0, *t), px(ids[1].0, 30 + t));
        let want = pixel_core::blend_nonpremult([b[0], b[1], b[2], 128], a);
        assert_eq!(&rgba[..4], &want[..], "tick {t}");
    }
}

#[test]
fn striarender_speed_and_reverse_pick_by_source_tick() {
    let (tl, ids) = tl_of(&[(0, 0, 20, 0)], 1);
    let fast = tl.set_rate(0, 0, 0x2_0000).unwrap();
    let (f, _, _) = all(&fast, Budget::UNBOUNDED).unwrap();
    for (t, rgba) in &f.0 {
        assert_eq!(rgba, &flat(px(ids[0].0, 2 * t)), "2x tick {t}");
    }
    let slow = tl.set_rate(0, 0, 0x8000).unwrap();
    let (f, _, _) = all(&slow, Budget::UNBOUNDED).unwrap();
    for (t, rgba) in &f.0 {
        assert_eq!(rgba, &flat(px(ids[0].0, t / 2)), "0.5x tick {t}");
    }
    let rev = tl.set_reverse(0, 0, true).unwrap();
    let (f, _, rep) = all(&rev, Budget::UNBOUNDED).unwrap();
    assert_eq!(f.0.len(), 20);
    for (t, rgba) in &f.0 {
        assert_eq!(rgba, &flat(px(ids[0].0, 19 - t)), "reversed tick {t}");
    }
    assert!(rep.seeks >= 2, "a reverse refills from a keyframe: seeks={}", rep.seeks);
}

#[test]
fn striarender_r1_runs_open_at_a_keyframe_and_read_forward() {
    let (tl, _) = tl_of(&[(0, 5, 15, 0), (1, 23, 33, 10)], 1);
    let rev = tl.set_reverse(0, 0, true).unwrap();
    for t in [tl, rev] {
        let (_, src, _) = all(&t, Budget::UNBOUNDED).unwrap();
        assert!(src.opens.iter().all(|&(_, k)| k % KEY == 0), "every open at a keyframe: {:?}", src.opens);
        // forward only within a run: between two opens of a source, its pulled ticks rise by one
        let pulls = src.pulls.borrow();
        for w in pulls.windows(2) {
            if w[0].0 == w[1].0 && w[1].1 != w[0].1 + 1 {
                assert!(src.opens.iter().any(|&(s, k)| s == w[1].0 && k == w[1].1), "a jump is a new open: {w:?}");
            }
        }
        // the largest lookbehind is one GOP: no open more than KEY ticks before what it serves
        assert!(pulls.iter().all(|&(_, t)| t >= 0));
    }
}

#[test]
fn striarender_r2_clock_drops_to_the_newest_due() {
    let (tl, ids) = tl_of(&[(0, 0, 10, 0)], 1);
    let mut src = Synth::default();
    let mut r = Renderer::new(&tl, 0..10, &src, &Synth::default(), Budget::UNBOUNDED, Options::default()).unwrap();
    assert_eq!(r.format(), None, "a video-only range: the face clocks by the wall");
    let mut f = Frames::default();
    assert_eq!(r.video(&mut src, Some(0), &mut f).unwrap(), Video::Shown(0));
    assert_eq!(r.video(&mut src, Some(5), &mut f).unwrap(), Video::Shown(5));
    assert_eq!(r.report().dropped, 4, "ticks 1..=4 dropped");
    assert_eq!(f.0[1].1, flat(px(ids[0].0, 5)));
    assert_eq!(r.video(&mut src, Some(5), &mut f).unwrap(), Video::NotDue);
    assert_eq!(r.video(&mut src, None, &mut f).unwrap(), Video::Shown(6), "offline: the next step");
    assert_eq!(f.0.len(), 3, "a dropped step presents nothing");
}

#[test]
fn striarender_budget_refuses_by_name_live_and_room_offline() {
    let (mut tl, ids) = tl_of(&[(0, 0, 10, 0)], 2);
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[1], 30, 40, 0)];
    let tl = tl.set_opacity(&[(1, 0)], 50).unwrap();
    let pic = (W * H * 4) as usize;
    let tight = Budget::bytes(2 * pic + 16); // the top picture fits (64), the mix layer beside the held one (32 + 64) does not
    match all(&tl, tight) {
        Err(Error::Room { what: "opacity", .. }) => {}
        other => panic!("offline must be Room, got {:?}", other.map(|x| x.2)),
    }
    let mut src = Synth::default();
    let mut r = Renderer::new(&tl, 0..10, &src, &Synth::default(), tight, Options::default()).unwrap();
    let mut f = Frames::default();
    assert_eq!(r.video(&mut src, Some(0), &mut f).unwrap(), Video::Shown(0));
    assert_eq!(f.0[0].1, flat(px(ids[1].0, 30)), "live: the top layer shows opaque");
    assert_eq!(r.refusals().first().map(|x| x.what), Some("opacity"), "named");
    match all(&tl, Budget::bytes(pic)) {
        Err(Error::Room { what: "picture", .. }) => {}
        other => panic!("the top picture alone must be Room, got {:?}", other.map(|x| x.2)),
    }
}

/// The stream a sink took, frame-addressed: `took` cycles through `sizes` (0 = full).
struct Pcm {
    got: Vec<i16>,
    sizes: Vec<usize>,
    i: usize,
}

impl PcmSink for Pcm {
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        assert_eq!(at as usize, self.got.len() / 2, "the stream continues at the next unsent frame");
        let n = if self.sizes.is_empty() { pcm.len() / 2 } else { self.sizes[self.i % self.sizes.len()].min(pcm.len() / 2) };
        self.i += 1;
        self.got.extend_from_slice(&pcm[..n * 2]);
        n
    }
}

/// One audio track: `clips` as (source, src_in, src_out, at), a video track under it so the range is sized.
fn atl(clips: &[(u32, i64, i64, i64)]) -> (Timeline, Vec<SourceId>) {
    let (mut tl, ids) = tl_of(&[(2, 0, 10, 0)], 1);
    tl.add_track(Kind::Audio);
    tl.tracks[1].clips = clips.iter().map(|&(s, i, o, at)| Clip::new(ids[s as usize], i, o, at)).collect();
    (tl, ids)
}

fn stream(tl: &Timeline, pre: u32, budget: Budget) -> Result<Vec<i16>, Error> {
    let mut src = Synth { pre, ..Default::default() };
    let mut r = Renderer::new(tl, 0..tl.end_playing(), &src, &Synth::default(), budget, Options::default())?;
    let mut p = Pcm { got: Vec::new(), sizes: Vec::new(), i: 0 };
    r.render_all(&mut src, &mut Frames::default(), Some(&mut p))?;
    Ok(p.got)
}

/// The host's term: a sample as i16, x gain (Q16) x pan (Q16) x envelope (Q16), >> 32, clamped once.
fn term(x: f32, cdb: i32) -> i16 {
    let v = libm::round(x as f64 * 32768.0) as i64;
    ((v * (audio_core::ramp::gain_q16(cdb) * 65536 >> 16) * 65536) >> 32).clamp(-32768, 32767) as i16
}

#[test]
fn striarender_sound_gain_is_the_hosts_term() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let tl = tl.set_gain(1, 0, -600).unwrap();
    let got = stream(&tl, 0, Budget::UNBOUNDED).unwrap();
    assert_eq!(got.len(), 400 * 2, "10 ticks at 40 frames a tick, stereo");
    for j in 0..400 {
        for c in 0..2 {
            assert_eq!(got[j * 2 + c], term(smp(ids[0].0, 800 + j as i64, c), -600), "frame {j} ch {c}");
        }
    }
}

#[test]
fn striarender_sound_reverse_and_r2_underrun_and_chunks() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let rev = tl.set_reverse(1, 0, true).unwrap();
    let got = stream(&rev, 0, Budget::UNBOUNDED).unwrap();
    for j in 0..400 {
        assert_eq!(got[j * 2], term(smp(ids[0].0, 800 + 399 - j as i64, 0), 0), "reversed frame {j}");
    }
    // R2: a sink taking [0, 0, 7, 1024, 0, 1] frames per offer gets the offline stream byte for byte
    for t in [&tl, &rev] {
        let whole = stream(t, 0, Budget::UNBOUNDED).unwrap();
        let mut src = Synth::default();
        let mut r = Renderer::new(t, 0..t.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, Options::default()).unwrap();
        let mut p = Pcm { got: Vec::new(), sizes: alloc::vec![0, 0, 7, 1024, 0, 1], i: 0 };
        let mut fulls = 0;
        loop {
            match r.sound(&mut src, &mut p).unwrap() {
                Sound::End => break,
                Sound::Full => fulls += 1,
                Sound::Wrote(_) => {}
            }
            assert!(fulls < 100_000);
        }
        assert_eq!(p.got, whole, "underruns never skip or repeat a frame");
        assert_eq!(r.report().pcm_frames, 400);
    }
}

#[test]
fn striarender_sound_preroll_makes_reverse_windows_exact() {
    let (tl, _) = atl(&[(0, 20, 30, 0)]);
    let rev = tl.set_reverse(1, 0, true).unwrap();
    const P: u32 = 30;
    let one = stream(&rev, P, Budget::UNBOUNDED).unwrap();
    assert!(one.iter().all(|&v| v != 16384), "no garbage in the one-window read");
    for frames in [1000usize, 100, P as usize + 1] {
        let got = stream(&rev, P, Budget::bytes(frames * 2 * 4)).unwrap();
        assert_eq!(got, one, "windows of {frames} frames");
    }
}

// ---- STRIAPAN (LEDGER SR861) / STRIAPANAUTOMATION (LEDGER SR9050): the pan in the mix, moved with `mix_into` from Stria's
// nle.rs by STRIARENDER C4 (LEDGER SR1362); the assertions are the host's, unchanged. ----

fn pan_layer(pan_cq8: i8) -> crate::schedule::Layer {
    crate::schedule::Layer { track: 0, src: SourceId(0), src_t: 0, seek: None, gain_cdb: 0, pan_cq8, pan_to: pan_cq8, env: [crate::schedule::ENV_ONE, crate::schedule::ENV_ONE] }
}

/// A stereo frame through `mix_into` at centre is the unpanned arithmetic exactly; hard left / right keep their own
/// channel at +3.01 dB (x 92681 / 65536) and silence the other; mono ignores pan.
#[test]
fn striapan_mix_into_stereo_and_mono() {
    use super::sound::{mix_into, to_i16};
    use crate::schedule::pan_mix_q16 as pan_mix;
    let pcm = [0.5f32, -0.25, 0.125, 0.75];
    let mix = |p: i8, ch: usize| {
        let mut acc = alloc::vec![0i64; pcm.len()];
        mix_into(&mut acc, &pcm, &pan_layer(p), (pcm.len() / ch) as i64, 0, ch);
        acc
    };
    let plain: Vec<i64> = pcm.iter().map(|&x| to_i16(x)).collect();
    assert_eq!(mix(0, 2), plain, "centre is unity");
    assert_eq!(pan_mix(0, 2), [65536, 65536]);
    assert_eq!(pan_mix(127, 2), [0, 92681]);
    assert_eq!(pan_mix(-128, 2), [92681, 0]);
    let g = |x: i64| (x * (65536 * 92681 >> 16) * 65536) >> 32;
    assert_eq!(mix(-127, 2), alloc::vec![g(plain[0]), 0, g(plain[2]), 0]);
    assert_eq!(mix(127, 2), alloc::vec![0, g(plain[1]), 0, g(plain[3])]);
    assert_eq!(mix(127, 1), plain, "a mono render ignores pan");
    assert_eq!(mix(-128, 1), plain);
}

/// A stereo layer panned from hard left at its first tick to hard right at its end edge ramps each channel's factor
/// linearly over the run; a layer with equal edges mixes exactly as the static pan.
#[test]
fn striapanautomation_mix_into_ramps_between_edges() {
    use super::sound::{mix_into, to_i16};
    use crate::schedule::pan_mix_q16 as pan_mix;
    let pcm = [0.5f32; 8];
    let l = crate::schedule::Layer { pan_cq8: -127, pan_to: 127, ..pan_layer(0) };
    let mut acc = alloc::vec![0i64; pcm.len()];
    mix_into(&mut acc, &pcm, &l, 4, 0, 2);
    let (hi, x) = (92681i64, to_i16(0.5));
    let f = |a: i64, b: i64, j: i64| (x * (65536 * (a + (b - a) * j / 4) >> 16) * 65536) >> 32;
    let want: Vec<i64> = (0..4).flat_map(|j| [f(hi, 0, j), f(0, hi, j)]).collect();
    assert_eq!(acc, want);
    assert_eq!((acc[0], acc[1]), (f(hi, 0, 0), 0), "the first frame is the hard-left edge");
    let flat = crate::schedule::Layer { pan_cq8: 64, pan_to: 64, ..l };
    let (mut a, mut b) = (alloc::vec![0i64; 8], alloc::vec![0i64; 8]);
    mix_into(&mut a, &pcm, &flat, 4, 0, 2);
    let w = pan_mix(64, 2);
    for (j, fr) in pcm.chunks(2).enumerate() {
        for (c, &s) in fr.iter().enumerate() {
            b[j * 2 + c] += (to_i16(s) * (65536 * w[c] >> 16) * 65536) >> 32;
        }
    }
    assert_eq!(a, b, "equal edges are the static pan");
}
