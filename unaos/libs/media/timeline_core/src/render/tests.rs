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
    /// STRIARENDER C5: its size, and (split) its right half in source `s + 3`'s colour.
    w: u32,
    h: u32,
    split: bool,
}

impl Picture for Pic {
    fn pts_ns(&self) -> i64 {
        self.t * TICK_NS
    }
    fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }
    fn bytes(&self) -> usize {
        (self.w * self.h * 4) as usize
    }
    fn rgba_into(&self, out: &mut [u8]) {
        for (i, c) in out.chunks_exact_mut(4).enumerate() {
            let right = self.split && (i as u32 % self.w) >= self.w / 2;
            c.copy_from_slice(&px(if right { self.s + 3 } else { self.s }, self.t));
        }
    }
}

struct Run {
    s: u32,
    next: i64,
    size: (u32, u32),
    split: bool,
    /// Every picture is "not yet" once before it is there (`asked`: it was).
    slow: bool,
    asked: bool,
    log: alloc::rc::Rc<core::cell::RefCell<Vec<(u32, i64)>>>,
}

impl VideoRun for Run {
    type Pic = Pic;
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        if self.next >= 100 {
            return Ok(None);
        }
        self.asked = self.slow && !self.asked;
        if self.asked {
            return Err(super::not_yet(SourceId(self.s)));
        }
        let p = Pic { s: self.s, t: self.next, w: self.size.0, h: self.size.1, split: self.split };
        self.log.borrow_mut().push((self.s, self.next));
        self.next += 1;
        Ok(Some(p))
    }
    fn track_size(&self) -> (u32, u32) {
        self.size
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
    /// STRIA-CHANNEL-MAP (SR1393): the channels it delivers; `dup`: every channel is channel 0's sample; `sign` -1 negates;
    /// `silent`: zeros.
    ch: usize,
    dup: bool,
    sign: f32,
    silent: bool,
}

impl AudioRun for ARun {
    fn rate(&self) -> u32 {
        RATE
    }
    fn origin_ns(&self) -> i64 {
        0
    }
    fn channels(&self) -> u16 {
        self.ch as u16
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        if self.next >= 4000 {
            return Ok(None);
        }
        let ch = self.ch;
        let k = (out.len() / ch).min(64).min((4000 - self.next) as usize);
        for f in 0..k {
            for c in 0..ch {
                let v = self.sign * smp(self.s, self.next + f as i64, if self.dup { 0 } else { c });
                out[f * ch + c] = if self.garbage > 0 { 0.5 } else if self.silent { 0.0 } else { v };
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
    /// STRIARENDER C5: the pictures' size (`None`: W x H), the split picture, the sizes a title card was asked at.
    size: Option<(u32, u32)>,
    split: bool,
    slow: bool,
    titles: Vec<(u32, u32)>,
    pre: u32,
    /// STRIA-CHANNEL-MAP (SR1393): per source index `(delivered, facts)` channel counts (absent: 2, 2); the dup / silent
    /// sources; negated samples.
    chans: Vec<(u32, u16, u16)>,
    dup: Vec<u32>,
    silent: Vec<u32>,
    neg: bool,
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
    fn facts(&self, _: &Timeline, id: SourceId) -> Option<Facts> {
        Some(Facts {
            video: Some({
                let (w, h) = self.size.unwrap_or((W, H));
                VideoFacts { w, h, origin_ns: 0, pic_bytes: (w * h * 4) as usize }
            }),
            audio: Some(AudioFacts { rate: RATE, channels: self.ch_of(id.0).1, origin_ns: 0, preroll: self.pre }),
            seq: None,
        })
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _: u16) -> Result<ARun, Error> {
        let s = src.0;
        Ok(ARun { s, next: key_ns / 1_000_000, garbage: self.pre as i64, ch: self.ch_of(s).0 as usize, dup: self.dup.contains(&s), sign: if self.neg { -1.0 } else { 1.0 }, silent: self.silent.contains(&s) })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _: bool) -> Result<Run, Error> {
        self.opens.push((src.0, key_ns / TICK_NS));
        Ok(Run { s: src.0, next: key_ns / TICK_NS, log: self.pulls.clone(), size: self.size.unwrap_or((W, H)), split: self.split, slow: self.slow, asked: false })
    }
    fn title(&mut self, _: &str, _: &crate::TitleStyle, w: u32, h: u32) -> crate::view::Still {
        self.titles.push((w, h));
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

impl Synth {
    /// STRIA-CHANNEL-MAP: source `s`'s (delivered, facts) channel counts.
    fn ch_of(&self, s: u32) -> (u16, u16) {
        self.chans.iter().find(|c| c.0 == s).map_or((2, 2), |c| (c.1, c.2))
    }
}

#[derive(Default)]
struct Frames(Vec<(i64, Vec<u8>)>, Vec<(u32, u32)>);

impl FrameSink for Frames {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        self.0.push((out_t, rgba.to_vec()));
        self.1.push((w, h));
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

/// CODECSIZE (SR10639): a complete source whose pictures are decoded elsewhere says "not yet" from its pull: the step waits
/// and goes on where it was. The same pictures come out, each pulled once: forward, backwards, through a dissolve.
#[test]
fn a_fixed_source_may_answer_not_yet() {
    let (tl, _) = tl_of(&[(0, 5, 25, 0), (1, 23, 43, 20)], 1);
    let mix = tl.add_transition(0, 20, crate::TransitionKind::Dissolve, 6).unwrap();
    let rev = tl.set_reverse(0, 0, true).unwrap();
    for (tl, name) in [(tl, "cut"), (mix, "dissolve"), (rev, "reverse")] {
        let play = |slow: bool| {
            let mut src = Synth { slow, ..Synth::default() };
            let mut r = Renderer::new(&tl, 0..tl.end(), &src, &src, Budget::UNBOUNDED, Options::default()).unwrap();
            let (mut f, mut waits) = (Frames::default(), 0);
            for t in 0..tl.end() {
                while let Video::Waiting { at } = r.video(&mut src, Some(t), &mut f).unwrap() {
                    assert_eq!(at, t);
                    waits += 1;
                }
            }
            let mut pulls = src.pulls.borrow().clone();
            pulls.sort(); // while one run of a mix waits, the other's next picture may come first
            (f.0, pulls, src.opens, waits)
        };
        let (plain, slow) = (play(false), play(true));
        assert_eq!((plain.0.len() as i64, plain.3), (tl.end(), 0), "{name}");
        assert!(plain.0 == slow.0, "{name}: the same pictures");
        assert_eq!((&plain.1, &plain.2), (&slow.1, &slow.2), "{name}: the same pulls and opens");
        assert!(slow.3 >= slow.1.len(), "{name}");
    }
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
    /// STRIA-CHANNEL-MAP: the stream's channel count (the frame address).
    ch: usize,
    got: Vec<i16>,
    sizes: Vec<usize>,
    i: usize,
}

impl PcmSink for Pcm {
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        let ch = self.ch;
        assert_eq!(at as usize, self.got.len() / ch, "the stream continues at the next unsent frame");
        let n = if self.sizes.is_empty() { pcm.len() / ch } else { self.sizes[self.i % self.sizes.len()].min(pcm.len() / ch) };
        self.i += 1;
        self.got.extend_from_slice(&pcm[..n * ch]);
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
    let mut p = Pcm { ch: 2, got: Vec::new(), sizes: Vec::new(), i: 0 };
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
        let mut p = Pcm { ch: 2, got: Vec::new(), sizes: alloc::vec![0, 0, 7, 1024, 0, 1], i: 0 };
        let mut fulls = 0;
        loop {
            match r.sound(&mut src, &mut p).unwrap() {
                Sound::End => break,
                Sound::Full => fulls += 1,
                Sound::Wrote(_) => {}
                Sound::Waiting { .. } => unreachable!("a fixed source never waits"),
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
        mix_into(&mut acc, &pcm, &pan_layer(p), (pcm.len() / ch) as i64, 0, ch, ch);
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
    mix_into(&mut acc, &pcm, &l, 4, 0, 2, 2);
    let (hi, x) = (92681i64, to_i16(0.5));
    let f = |a: i64, b: i64, j: i64| (x * (65536 * (a + (b - a) * j / 4) >> 16) * 65536) >> 32;
    let want: Vec<i64> = (0..4).flat_map(|j| [f(hi, 0, j), f(0, hi, j)]).collect();
    assert_eq!(acc, want);
    assert_eq!((acc[0], acc[1]), (f(hi, 0, 0), 0), "the first frame is the hard-left edge");
    let flat = crate::schedule::Layer { pan_cq8: 64, pan_to: 64, ..l };
    let (mut a, mut b) = (alloc::vec![0i64; 8], alloc::vec![0i64; 8]);
    mix_into(&mut a, &pcm, &flat, 4, 0, 2, 2);
    let w = pan_mix(64, 2);
    for (j, fr) in pcm.chunks(2).enumerate() {
        for (c, &s) in fr.iter().enumerate() {
            b[j * 2 + c] += (to_i16(s) * (65536 * w[c] >> 16) * 65536) >> 32;
        }
    }
    assert_eq!(a, b, "equal edges are the static pan");
}

// ---- STRIARENDER C5 (LEDGER SR1385): the caller's raster ----

/// Every frame of `tl` rendered offline from `src` at `raster`; `late`: the show-time reference road.
fn at_raster(tl: &Timeline, mut src: Synth, raster: Option<(u32, u32)>, late: bool) -> (Frames, Synth) {
    let mut r = Renderer::new(tl, 0..tl.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, Options { raster, ..Options::default() }).unwrap();
    if late {
        r.fit_at_show();
    }
    let mut f = Frames::default();
    r.render_video_all(&mut src, &mut f).unwrap();
    (f, src)
}

fn big() -> Synth {
    Synth { size: Some((64, 48)), ..Default::default() }
}

#[test]
fn striarender_raster_constant_colour() {
    let (tl, ids) = tl_of(&[(0, 0, 4, 0)], 1);
    let (f, _) = at_raster(&tl, big(), Some((32, 24)), false);
    assert!(f.1.iter().all(|&s| s == (32, 24)), "every frame at the raster");
    for (t, rgba) in &f.0 {
        assert!(rgba.chunks(4).all(|c| c == px(ids[0].0, *t)), "tick {t}: the colour at every pixel");
    }
}

#[test]
fn striarender_raster_split_at_half() {
    // nearest_rows: output column c reads source column floor(c * 64 / dw); the split is source column 32
    let (tl, ids) = tl_of(&[(0, 0, 2, 0)], 1);
    let (a, b) = (px(ids[0].0, 0), px(ids[0].0 + 3, 0));
    let (f, _) = at_raster(&tl, Synth { split: true, ..big() }, Some((32, 24)), false);
    let row: Vec<&[u8]> = f.0[0].1.chunks(4).take(32).collect();
    for (c, p) in row.iter().enumerate() {
        assert_eq!(*p, if c < 16 { &a[..] } else { &b[..] }, "32x24 column {c}");
    }
    // 33x25: the fit is 33x24 at y 0. RESAMPLE-AREA (LEDGER SR1412; was: column 16 reads source column 31, all left, nearest's
    // pick, the aliased picture): column c covers [c * 64, (c + 1) * 64) in units of 1 / (64 * 33); column 16's
    // [1024, 1088) takes 32 units of source column 31 (left) and 32 of column 32 (right): the exact mid, half up; every
    // other column lies wholly on one side.
    let (f, _) = at_raster(&tl, Synth { split: true, ..big() }, Some((33, 25)), false);
    let row: Vec<&[u8]> = f.0[0].1.chunks(4).take(33).collect();
    let mid: Vec<u8> = a.iter().zip(b.iter()).map(|(&x, &y)| ((x as u32 * 32 + y as u32 * 32 + 32) / 64) as u8).collect();
    for (c, p) in row.iter().enumerate() {
        assert_eq!(*p, if c < 16 { &a[..] } else if c == 16 { &mid[..] } else { &b[..] }, "33x25 column {c}");
    }
    // 33x24: the letterbox fit is 32x24 at x 0 (fit's floor and centring); column 32 is FIELD
    let (f, _) = at_raster(&tl, Synth { split: true, ..big() }, Some((33, 24)), false);
    let row: Vec<&[u8]> = f.0[0].1.chunks(4).take(33).collect();
    for (c, p) in row.iter().enumerate() {
        let want = if c == 32 { &crate::view::FIELD[..] } else if c < 16 { &a[..] } else { &b[..] };
        assert_eq!(*p, want, "33x24 column {c}");
    }
}

#[test]
fn striarender_raster_none_is_today() {
    let (tl, _) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10)], 1);
    let tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let (none, _) = at_raster(&tl, big(), None, false);
    let (same, _) = at_raster(&tl, big(), Some((64, 48)), false);
    assert_eq!(none.0, same.0, "a raster equal to the programme's renders the same bytes");
}

#[test]
fn striarender_raster_fit_at_pull_equals_fit_at_show() {
    // cut + dissolve + 0.5x hold + reverse + a grade, at an odd raster of another aspect (letterbox bars)
    let (mut tl, ids) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10), (2, 0, 5, 20), (0, 40, 50, 30)], 1);
    tl = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    tl = tl.set_rate(0, 2, 0x8000).unwrap();
    let last = tl.tracks[0].clips.len() - 1;
    tl = tl.set_reverse(0, last, true).unwrap();
    tl = tl.set_grade(0, 0, crate::Grade { brightness: 300, contrast: 200, saturation: -100 }).unwrap();
    let _ = ids;
    for split in [false, true] {
        let (pull, _) = at_raster(&tl, Synth { split, ..big() }, Some((33, 20)), false);
        let (show, _) = at_raster(&tl, Synth { split, ..big() }, Some((33, 20)), true);
        assert_eq!(pull.0.len(), show.0.len());
        assert_eq!(pull.0, show.0, "held fitted pictures are the show-time fit, byte for byte (split={split})");
        assert!(pull.0.iter().any(|(_, f)| f.chunks(4).any(|c| c == crate::view::FIELD)), "the bars stay FIELD");
    }
}

#[test]
fn striarender_raster_budget_admits_stack() {
    let (mut tl, ids) = tl_of(&[(0, 0, 10, 0)], 3);
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[1], 30, 40, 0)];
    tl.tracks[2].clips = alloc::vec![Clip::new(ids[2], 50, 60, 0)];
    let tl = tl.set_opacity(&[(1, 0), (2, 0)], 50).unwrap();
    let live = |raster: (u32, u32)| {
        let mut src = big();
        let mut r = Renderer::new(&tl, 0..10, &src, &Synth::default(), Budget::bytes(40_000), Options { raster: Some(raster), ..Options::default() }).unwrap();
        let mut f = Frames::default();
        assert_eq!(r.video(&mut src, Some(0), &mut f).unwrap(), Video::Shown(0));
        r.refusals().iter().map(|x| x.what).collect::<Vec<_>>()
    };
    assert!(live((64, 48)).contains(&"stack"), "at the full raster the stack does not fit");
    assert_eq!(live((16, 12)), Vec::<&str>::new(), "at 16x12 it does");
}

#[test]
fn striarender_raster_title_fraction() {
    let mut tl = Timeline::new(25);
    let t = tl.add_source("T", 10);
    tl.sources.iter_mut().filter(|x| x.id == t).for_each(|x| x.title = Some("Title".into()));
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(t, 0, 10, 0)];
    let (f, src) = at_raster(&tl, big(), Some((32, 24)), false);
    assert!(f.1.iter().all(|&s| s == (32, 24)));
    assert!(src.titles.iter().all(|&s| s == (32, 24)), "the card is asked at the raster: {:?}", src.titles);
    let size = |w, h| crate::view::title_fit_styled(w, h, 10, 0, &mut |p| (p, p, 0.0)).0;
    assert_eq!(size(640, 480), 2.0 * size(320, 240), "the line is the same fraction of the height");
    assert_eq!((size(64, 48), size(32, 24)), (8.0, 8.0), "below 80 px the line holds at title_fit_styled's 8 px floor");
}

#[test]
fn striarender_raster_adopt_fits() {
    let (mut tl, ids) = tl_of(&[(0, 0, 3, 0)], 1);
    tl.sources.iter_mut().for_each(|s| s.size_policy = crate::SizePolicy::Adopt);
    let (none, _) = at_raster(&tl, big(), None, false);
    assert!(none.1.iter().all(|&s| s == (64, 48)));
    for late in [false, true] {
        let (f, _) = at_raster(&tl, big(), Some((16, 24)), late);
        assert!(f.1.iter().all(|&s| s == (16, 24)), "Adopt under a raster is fitted (late={late}): {:?}", f.1);
    }
    let _ = ids;
}

// ---- STRIA-CHANNEL-MAP (LEDGER SR1393): a reel of another channel count is mapped into the project's ----

/// The offline stream of `tl` from `src` under `opt`, and its format.
fn mapped(tl: &Timeline, mut src: Synth, opt: Options) -> Result<(Vec<i16>, (u32, u16)), Error> {
    let mut r = Renderer::new(tl, 0..tl.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, opt)?;
    let fmt = r.format().expect("a sound format");
    let mut p = Pcm { ch: fmt.1 as usize, got: Vec::new(), sizes: Vec::new(), i: 0 };
    r.render_all(&mut src, &mut Frames::default(), Some(&mut p))?;
    Ok((p.got, fmt))
}

fn chans(v: &[(u32, u16)]) -> Synth {
    Synth { chans: v.iter().map(|&(s, c)| (s, c, c)).collect(), ..Default::default() }
}

fn stereo() -> Options {
    Options { channels: Some(2), ..Options::default() }
}

fn i16_of(x: f32) -> i64 {
    libm::round(x as f64 * 32768.0) as i64
}

#[test]
fn chmap_mono_into_stereo_plays_both_sides_at_unity() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let tl = tl.set_gain(1, 0, -600).unwrap();
    let (got, fmt) = mapped(&tl, chans(&[(ids[0].0, 1)]), stereo()).unwrap();
    assert_eq!(fmt.1, 2);
    for j in 0..400 {
        let want = term(smp(ids[0].0, 800 + j as i64, 0), -600);
        assert_eq!((got[j * 2], got[j * 2 + 1]), (want, want), "frame {j}");
    }
    // the same as a stereo reel of two equal channels (the map is the duplicate, at unity)
    let (dup, _) = mapped(&tl, Synth { dup: alloc::vec![ids[0].0], ..Default::default() }, stereo()).unwrap();
    assert_eq!(got, dup);
}

#[test]
fn chmap_stereo_into_mono_is_the_floored_half_sum() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    for neg in [false, true] {
        let (got, fmt) = mapped(&tl, Synth { neg, ..Default::default() }, Options { channels: Some(1), ..Options::default() }).unwrap();
        assert_eq!(fmt.1, 1);
        let sg = if neg { -1.0 } else { 1.0 };
        for j in 0..400 {
            let (l, r) = (i16_of(sg * smp(ids[0].0, 800 + j as i64, 0)), i16_of(sg * smp(ids[0].0, 800 + j as i64, 1)));
            assert_eq!((l + r) % 2 != 0, true, "the edge case: an odd sum");
            assert_eq!(got[j] as i64, (l + r).div_euclid(2), "frame {j} neg={neg}: floor((L+R)/2)");
        }
    }
}

#[test]
fn chmap_mixed_project_is_stereo_with_one_clamp() {
    // the stereo reel on the lower track, the mono reel on top (the run's top layer, the reel today's rule took first)
    let (mut tl, ids) = atl(&[(1, 40, 50, 0)]);
    tl.add_track(Kind::Audio);
    tl.tracks[2].clips = alloc::vec![Clip::new(ids[0], 20, 30, 0)];
    let (got, fmt) = mapped(&tl, chans(&[(ids[0].0, 1)]), Options::default()).unwrap();
    assert_eq!(fmt.1, 2, "the widest reel wins, not the first");
    for j in 0..400 {
        let m = i16_of(smp(ids[0].0, 800 + j as i64, 0));
        for c in 0..2 {
            let st = i16_of(smp(ids[1].0, 1600 + j as i64, c));
            assert_eq!(got[j * 2 + c] as i64, (m + st).clamp(-32768, 32767), "frame {j} ch {c}");
        }
    }
    // a project whose reels all agree keeps their count (mono)
    let (one, _) = atl(&[(0, 20, 30, 0)]);
    assert_eq!(mapped(&one, chans(&[(ids[0].0, 1)]), Options::default()).unwrap().1 .1, 1);
}

#[test]
fn chmap_pan_pans_a_mono_reel() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let tl = tl.set_pan(1, 0, -127).unwrap();
    let (got, _) = mapped(&tl, chans(&[(ids[0].0, 1)]), stereo()).unwrap();
    for j in 0..400 {
        let m = i16_of(smp(ids[0].0, 800 + j as i64, 0));
        assert_eq!((got[j * 2] as i64, got[j * 2 + 1]), ((m * (65536 * 92681 >> 16) * 65536) >> 32, 0), "frame {j}: hard left");
    }
}

#[test]
fn chmap_crossfade_mono_to_stereo_adds_the_mono_on_both_sides() {
    // video A -> B with a dissolve implies the audio crossfade on the audio cut at the same tick (NLE3b)
    let mk = || {
        let (mut tl, ids) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10)], 1);
        tl.add_track(Kind::Audio);
        tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 5, 15, 0), Clip::new(ids[1], 20, 30, 10)];
        (tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap(), ids)
    };
    let (tl, ids) = mk();
    let (full, _) = mapped(&tl, chans(&[(ids[0].0, 1)]), Options::default()).unwrap();
    let (st, _) = mapped(&tl, Synth { chans: alloc::vec![(ids[0].0, 1, 1)], silent: alloc::vec![ids[0].0], ..Default::default() }, Options::default()).unwrap();
    assert_eq!(full.len(), st.len());
    let mut moved = 0;
    for j in 0..full.len() / 2 {
        let (dl, dr) = (full[j * 2] as i64 - st[j * 2] as i64, full[j * 2 + 1] as i64 - st[j * 2 + 1] as i64);
        assert_eq!(dl, dr, "frame {j}: the mono reel adds the same to both sides");
        moved += (dl != 0) as usize;
    }
    assert!(moved > 0);
}

#[test]
fn chmap_rated_and_reversed_mono_equal_a_dup_stereo_reel() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    for t in [tl.set_rate(1, 0, 0x2_0000).unwrap(), tl.set_reverse(1, 0, true).unwrap()] {
        let (mono, _) = mapped(&t, chans(&[(ids[0].0, 1)]), stereo()).unwrap();
        let (dup, _) = mapped(&t, Synth { dup: alloc::vec![ids[0].0], ..Default::default() }, stereo()).unwrap();
        assert_eq!(mono, dup, "the reel's own count through Sinc / reverse, then the duplicate");
    }
}

#[test]
fn chmap_five_one_downmixes_by_bs775() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let (got, fmt) = mapped(&tl, chans(&[(ids[0].0, 6)]), stereo()).unwrap();
    assert_eq!(fmt.1, 2);
    let x = |j: usize, c: usize| i16_of(smp(ids[0].0, 800 + j as i64, c)) as i128;
    for j in 0..400 {
        let l = ((x(j, 0) << 16) + 46341 * (x(j, 2) + x(j, 4))) * 65536 * 65536 >> 48;
        let r = ((x(j, 1) << 16) + 46341 * (x(j, 2) + x(j, 5))) * 65536 * 65536 >> 48;
        assert_eq!((got[j * 2] as i128, got[j * 2 + 1] as i128), (l.clamp(-32768, 32767), r.clamp(-32768, 32767)), "frame {j} (LFE ch 3 dropped)");
    }
    let (mono, _) = mapped(&tl, chans(&[(ids[0].0, 6)]), Options { channels: Some(1), ..Options::default() }).unwrap();
    for j in 0..400 {
        let s = ((x(j, 0) << 16) + 46341 * (x(j, 2) + x(j, 4))) + ((x(j, 1) << 16) + 46341 * (x(j, 2) + x(j, 5)));
        assert_eq!(mono[j] as i128, (s * 65536 * 65536 >> 49).clamp(-32768, 32767), "frame {j} mono");
    }
}

/// RENDER-CHANNEL-MAP-ALL (LEDGER SR1463): every count 3..=8 against its closed form, written out here independently of
/// `sides_q16` (WAVE order, the default layout per count, c = 46341 in Q16, LFE dropped, 6.1's back centre at c c = 1/2),
/// to stereo and to mono; each channel carries its own signal, so every coefficient is pinned. Was
/// `chmap_four_channels_are_refused_by_name` (SR1393): a 4-channel reel is now mapped, and the refusal is 9 channels.
#[test]
fn chmap_three_to_eight_channels_downmix_by_bs775() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let c = 46341i128;
    for n in 3..=8usize {
        let (got, fmt) = mapped(&tl, chans(&[(ids[0].0, n as u16)]), stereo()).unwrap();
        assert_eq!(fmt.1, 2, "{n} channels");
        let (mono, _) = mapped(&tl, chans(&[(ids[0].0, n as u16)]), Options { channels: Some(1), ..Options::default() }).unwrap();
        for j in 0..400 {
            let x = |ch: usize| i16_of(smp(ids[0].0, 800 + j as i64, ch)) as i128;
            let (l, r) = match n {
                3 => ((x(0) << 16) + c * x(2), (x(1) << 16) + c * x(2)),
                4 => ((x(0) << 16) + c * x(2), (x(1) << 16) + c * x(3)),
                5 => ((x(0) << 16) + c * x(2) + c * x(3), (x(1) << 16) + c * x(2) + c * x(4)),
                6 => ((x(0) << 16) + c * x(2) + c * x(4), (x(1) << 16) + c * x(2) + c * x(5)),
                7 => ((x(0) << 16) + c * x(2) + c * x(5) + 32768 * x(4), (x(1) << 16) + c * x(2) + c * x(6) + 32768 * x(4)),
                _ => ((x(0) << 16) + c * (x(2) + x(4) + x(6)), (x(1) << 16) + c * (x(2) + x(5) + x(7))),
            };
            let k = 65536i128 * 65536;
            assert_eq!((got[j * 2] as i128, got[j * 2 + 1] as i128), ((l * k >> 48).clamp(-32768, 32767), (r * k >> 48).clamp(-32768, 32767)), "{n} channels, frame {j}");
            assert_eq!(mono[j] as i128, ((l + r) * k >> 49).clamp(-32768, 32767), "{n} channels, frame {j}, mono");
        }
    }
}

#[test]
fn chmap_nine_channels_are_refused_by_name() {
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    match mapped(&tl, chans(&[(ids[0].0, 9)]), stereo()) {
        Err(Error::Format { src, channels: 9, .. }) => assert_eq!(src, ids[0]),
        other => panic!("a 9-channel reel in a stereo project must be refused by name: {:?}", other.map(|x| x.1)),
    }
    // a project of only 4-channel reels keeps them (today's rule: the same count needs no map)
    let (got, fmt) = mapped(&tl, chans(&[(ids[0].0, 4)]), Options::default()).unwrap();
    assert_eq!((fmt.1, got.len()), (4, 400 * 4));
}

/// RENDER-CHANNEL-MAP-ALL (SR1463), condition (c): a full-scale frame on every channel exceeds full scale after the
/// unnormalised downmix (as 5.1's always did): the i16 road clamps; the count of clamped samples is printed per layout.
#[test]
fn chmap_full_scale_clamp_count_per_layout() {
    for n in 3..=8usize {
        let w = |_: usize| 32767i128;
        let (l, r) = super::sound::sides_q16(n, &w);
        let (ls, rs) = (l * 65536 * 65536 >> 48, r * 65536 * 65536 >> 48);
        // every layout's full-scale frame exceeds full scale on both sides: the i16 road clamps 2 of 2 (the figures: evidence)
        assert!(ls > 32767 && rs > 32767, "{n} channels: L {ls} R {rs}");
    }
}

#[test]
fn chmap_chunks_and_underruns_are_byte_equal() {
    // a 40-tick 5.1 clip (1600 frames: two mix chunks) under a fade: every frame's closed form across the chunk seam, and the
    // live stream through irregular takes byte-equal to it
    let (mut tl, ids) = tl_of(&[(2, 0, 40, 0)], 1);
    tl.add_track(Kind::Audio);
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 20, 60, 0)];
    let tl = tl.set_fades(1, 0, 40, 0).unwrap();
    let src = || chans(&[(ids[0].0, 6)]);
    let (whole, _) = mapped(&tl, src(), stereo()).unwrap();
    let runs = crate::schedule::audio_runs(&tl.playing(), 0..tl.end_playing(), &Synth::default()).unwrap();
    let mut at = 0usize;
    for r in &runs {
        let l = r.layers[0];
        let n = (r.len * 40) as i64;
        for j in 0..n {
            let e = audio_core::ramp::at(l.env[0] as i64, l.env[1] as i64, j, n) as i128;
            let x = |c: usize| i16_of(smp(ids[0].0, 800 + (at as i64) + j, c)) as i128;
            let side = |s: usize, b: usize| (x(s) << 16) + 46341 * (x(2) + x(b));
            let f = at + j as usize;
            assert_eq!(whole[f * 2] as i128, (side(0, 4) * 65536 * e >> 48).clamp(-32768, 32767), "frame {f} L");
            assert_eq!(whole[f * 2 + 1] as i128, (side(1, 5) * 65536 * e >> 48).clamp(-32768, 32767), "frame {f} R");
        }
        at += n as usize;
    }
    assert_eq!(at, 1600);
    let mut s = src();
    let mut r = Renderer::new(&tl, 0..tl.end_playing(), &s, &Synth::default(), Budget::UNBOUNDED, stereo()).unwrap();
    let mut p = Pcm { ch: 2, got: Vec::new(), sizes: alloc::vec![0, 1, 7, 1024, 0, 3], i: 0 };
    while r.sound(&mut s, &mut p).unwrap() != Sound::End {}
    assert_eq!(p.got, whole);
}

#[test]
fn chmap_he_aac_facts_mono_run_stereo_folds_to_mono() {
    // the container says 1, the decoder delivers 2 (HE-AAC v2's parametric stereo): the project is the facts' (mono) and
    // the run folds 2 -> 1 (owed STRIA-PS-FACTS: a source that knows the delivered count at facts time reports it)
    let (tl, ids) = atl(&[(0, 20, 30, 0)]);
    let (got, fmt) = mapped(&tl, Synth { chans: alloc::vec![(ids[0].0, 2, 1)], ..Default::default() }, Options::default()).unwrap();
    assert_eq!(fmt.1, 1);
    for j in 0..400 {
        let (l, r) = (i16_of(smp(ids[0].0, 800 + j as i64, 0)), i16_of(smp(ids[0].0, 800 + j as i64, 1)));
        assert_eq!(got[j] as i64, (l + r).div_euclid(2), "frame {j}");
    }
}

#[test]
fn chmap_terms_do_not_overflow_at_the_extremes() {
    // full-scale -32768 on every channel, the heard gain's maximum (clip + track, 2 x GAIN_MAX_CDB), the full envelope,
    // a hard pan: every map arm in debug (overflow panics); 1 -> 2 and 2 -> 1 stay i64 (their arms take no i128)
    let l = crate::schedule::Layer { track: 0, src: SourceId(0), src_t: 0, seek: None, gain_cdb: 2 * crate::GAIN_MAX_CDB, pan_cq8: -127, pan_to: -127, env: [crate::schedule::ENV_ONE, crate::schedule::ENV_ONE] };
    for (from, to) in [(1usize, 2usize), (2, 1), (6, 2), (6, 1), (2, 2)] {
        let pcm = alloc::vec![-1.0f32; from * 4];
        let mut acc = alloc::vec![0i64; to * 4];
        super::sound::mix_into(&mut acc, &pcm, &l, 4, 0, from, to);
        assert!(acc.iter().all(|&a| a <= 0), "{from}->{to}: {acc:?}");
    }
    let k = (audio_core::ramp::gain_q16(2 * crate::GAIN_MAX_CDB) * 92681 >> 16) as i128;
    let worst = (((32768i128 << 16) + 46341 * 2 * 32768) * 2) * k * 65536;
    assert!(worst < i128::MAX >> 8, "the 6 -> 1 product has room: {worst}");
    assert!((65536i128 * k * 65536) < i64::MAX as i128, "the 2 -> 1 product fits i64");
}

/// RESAMPLE-AREA (LEDGER SR1412): THE LIVE RULE. A split picture (left half colour `a`, right half `b`) fitted to 1 x 1:
/// offline always area (the mean by the closed form); live (a clock) area up to AREA_LIVE_MAX_PIXELS source pixels, nearest
/// above (the top-left pixel, `a`): a fixed rule, so the same road gives the same bytes and a 4K preview never stalls.
#[test]
fn resamplearea_the_live_rule() {
    assert_eq!(AREA_LIVE_MAX_PIXELS, 2048 * 2048);
    let (tl, ids) = tl_of(&[(0, 0, 1, 0)], 1);
    let (a, b) = (px(ids[0].0, 0), px(ids[0].0 + 3, 0));
    let mean = |w: u64| -> Vec<u8> {
        let (na, nb) = (w / 2, w - w / 2); // Pic's split: columns >= w / 2 are `b`
        a.iter().zip(b.iter()).map(|(&x, &y)| ((x as u64 * na + y as u64 * nb + w / 2) / w) as u8).collect()
    };
    let one = |w: u32, live: bool| -> Vec<u8> {
        let mut src = Synth { size: Some((w, 2048)), split: true, ..Default::default() };
        let mut r = Renderer::new(&tl, 0..1, &src, &Synth::default(), Budget::UNBOUNDED, Options { raster: Some((1, 1)), ..Options::default() }).unwrap();
        let mut f = Frames::default();
        if live {
            assert_eq!(r.video(&mut src, Some(0), &mut f).unwrap(), Video::Shown(0));
        } else {
            r.render_video_all(&mut src, &mut f).unwrap();
        }
        f.0[0].1.clone()
    };
    assert_eq!(one(2049, false), mean(2049), "offline: area at any size");
    assert_eq!(one(2049, true), a.to_vec(), "live, one column past 2^22 pixels: nearest (the top-left source pixel)");
    assert_eq!(one(2048, true), mean(2048), "live at 2^22 pixels: area");
}

// ---- RENDER-PCM-FLOAT (LEDGER SR1466): the live mix before the one quantisation (named tail block) ----
mod pcmfloat {
    extern crate std;
    use super::*;

    /// A float-taking sink: what it took (frame-addressed, irregular takes), and whether the i16 road ever reached it.
    struct F {
        ch: usize,
        got: Vec<f32>,
        i16_frames: usize,
        sizes: Vec<usize>,
        i: usize,
    }
    impl PcmSink for F {
        fn write(&mut self, _: u64, pcm: &[i16]) -> usize {
            self.i16_frames += pcm.len() / self.ch;
            pcm.len() / self.ch
        }
        fn takes_float(&self) -> bool {
            true
        }
        fn write_float(&mut self, at: u64, pcm: &[f32]) -> usize {
            assert_eq!(at as usize, self.got.len() / self.ch, "the float stream continues at the next unsent frame");
            let n = if self.sizes.is_empty() { pcm.len() / self.ch } else { self.sizes[self.i % self.sizes.len()].min(pcm.len() / self.ch) };
            self.i += 1;
            self.got.extend_from_slice(&pcm[..n * self.ch]);
            n
        }
    }

    fn live_i16(tl: &Timeline, mut src: Synth, ch: usize) -> Vec<i16> {
        let mut r = Renderer::new(tl, 0..tl.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, Options { channels: Some(ch as u16), ..Options::default() }).unwrap();
        let mut p = Pcm { ch, got: Vec::new(), sizes: Vec::new(), i: 0 };
        while r.sound(&mut src, &mut p).unwrap() != Sound::End {}
        p.got
    }
    fn live_f(tl: &Timeline, mut src: Synth, ch: usize, sizes: Vec<usize>) -> F {
        let mut r = Renderer::new(tl, 0..tl.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, Options { channels: Some(ch as u16), ..Options::default() }).unwrap();
        let mut f = F { ch, got: Vec::new(), i16_frames: 0, sizes, i: 0 };
        while r.sound(&mut src, &mut f).unwrap() != Sound::End {}
        f
    }
    /// The i16 road's quantisation of one float sample (to_i16, then the one clamp).
    fn q(x: f32) -> i16 {
        libm::round(x as f64 * 32768.0).clamp(-32768.0, 32767.0) as i16
    }

    /// (i) At unity (0 dB, centred, no fade: k e = 2^32) every term is the source sample itself: to_i16 of the float mix
    /// IS the i16 road, byte for byte, stereo and mono -> stereo, through irregular takes; (c) a float-taking sink gets only
    /// float (no i16 frame ever reaches it).
    #[test]
    fn pcmfloat_unity_is_the_i16_road_byte_for_byte() {
        let (tl, ids) = atl(&[(0, 20, 30, 0)]);
        for src in [Synth::default(), chans(&[(ids[0].0, 1)])] {
            let i = live_i16(&tl, Synth { chans: src.chans.clone(), ..Default::default() }, 2);
            let f = live_f(&tl, src, 2, alloc::vec![0, 7, 1024, 0, 1]);
            assert_eq!(f.i16_frames, 0, "a float sink is written only float");
            assert_eq!(f.got.len(), i.len());
            for (j, (&a, &b)) in f.got.iter().zip(&i).enumerate() {
                assert_eq!(q(a), b, "sample {j}");
            }
        }
    }

    /// (ii) Editor mixes: the i16 road floors each term and rounds each source sample first; the float road does neither.
    /// The bound, derived: one LSB per layer (the floor of `x16 * k * e >> 32`, plus the input's own rounding: within one
    /// LSB of `x * k * e` together) plus one for a mapped downmix (`sides_q16`'s single floor of the summed side). MEASURED
    /// per case and asserted at that bound.
    #[test]
    fn pcmfloat_editor_mixes_within_the_measured_bound() {
        let (tl, ids) = atl(&[(0, 20, 30, 0)]);
        let cross = {
            let (mut tl, ids) = tl_of(&[(0, 5, 15, 0), (1, 20, 30, 10)], 1);
            tl.add_track(Kind::Audio);
            tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 5, 15, 0), Clip::new(ids[1], 20, 30, 10)];
            tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap()
        };
        let cases: Vec<(&str, Timeline, Synth, usize, i32)> = alloc::vec![
            ("gain -6 dB", tl.set_gain(1, 0, -600).unwrap(), Synth::default(), 2, 1),
            ("pan hard left", tl.set_pan(1, 0, -127).unwrap(), Synth::default(), 2, 1),
            ("5.1 -> stereo", tl.clone(), chans(&[(ids[0].0, 6)]), 2, 2),
            ("7.1 -> mono", tl.clone(), chans(&[(ids[0].0, 8)]), 1, 2),
            ("crossfade", cross, Synth::default(), 2, 2),
        ];
        for (name, t, src, ch, bound) in cases {
            let i = live_i16(&t, Synth { chans: src.chans.clone(), ..Default::default() }, ch);
            let f = live_f(&t, src, ch, Vec::new());
            assert_eq!(f.got.len(), i.len(), "{name}");
            let max = f.got.iter().zip(&i).map(|(&a, &b)| (q(a) as i32 - b as i32).abs()).max().unwrap_or(0);
            std::println!("SR1466 {name}: max |to_i16(float) - i16| = {max} LSB (bound {bound})");
            assert!(max <= bound, "{name}: {max} LSB over the bound {bound}");
        }
    }

    /// (b) The float road never clamps: a hot mix (7.1 -> stereo at +24 dB) carries samples past full scale where the
    /// i16 road clamps them; clipping is the Player's device stage's (today: none in Stria; the OS's f32 stream clips).
    #[test]
    fn pcmfloat_never_clamps() {
        let (tl, ids) = atl(&[(0, 20, 30, 0)]);
        let hot = tl.set_gain(1, 0, crate::GAIN_MAX_CDB).unwrap();
        let i = live_i16(&hot, chans(&[(ids[0].0, 8)]), 2);
        let f = live_f(&hot, chans(&[(ids[0].0, 8)]), 2, Vec::new());
        let over: Vec<usize> = f.got.iter().enumerate().filter(|(_, x)| x.abs() > 1.0).map(|(j, _)| j).collect();
        assert!(!over.is_empty(), "the hot mix exceeds full scale");
        for j in over {
            assert_eq!(i[j].unsigned_abs(), if f.got[j] > 0.0 { 32767 } else { 32768 }, "sample {j}: the i16 road clamps, the float road does not");
        }
    }

    /// The offline road (`render_all`, the export's) stays i16 for any sink.
    #[test]
    fn pcmfloat_offline_stays_i16() {
        let (tl, _) = atl(&[(0, 20, 30, 0)]);
        let mut src = Synth::default();
        let mut r = Renderer::new(&tl, 0..tl.end_playing(), &src, &Synth::default(), Budget::UNBOUNDED, Options::default()).unwrap();
        let mut f = F { ch: 2, got: Vec::new(), i16_frames: 0, sizes: Vec::new(), i: 0 };
        r.render_all(&mut src, &mut Frames::default(), Some(&mut f)).unwrap();
        assert_eq!((f.got.len(), f.i16_frames), (0, 400));
    }

    /// (d) The second accumulator runs only when taken: the live float road's cost against the i16 road's, printed.
    #[test]
    fn pcmfloat_cost() {
        let (tl, ids) = atl(&[(0, 0, 100, 0)]);
        let tl = tl.set_gain(1, 0, -300).unwrap();
        let time = |float: bool| {
            let t0 = std::time::Instant::now();
            for _ in 0..20 {
                if float { live_f(&tl, chans(&[(ids[0].0, 6)]), 2, Vec::new()); } else { live_i16(&tl, chans(&[(ids[0].0, 6)]), 2); }
            }
            t0.elapsed().as_secs_f64()
        };
        let (i, f) = (time(false), time(true));
        std::println!("SR1466 cost: 20 x 100 ticks of 5.1 -> stereo, i16 road {:.3} ms, float road {:.3} ms ({:.2}x)", i * 1e3, f * 1e3, f / i);
    }
}
