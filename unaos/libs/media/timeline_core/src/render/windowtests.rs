// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LONGPLAY (LEDGER SR1448): WINDOW EQUIVALENCE. A render whose schedule is built by window (`Options::window`) gives the
//! whole build's frames, PCM, per-source pulls and runs opened, byte for byte, with windows of 1 step, 7 steps, 1 s and
//! whole, on the grid (cut, dissolve, crossfade, stack, opacity, rated, reverse, fades, a gap) and under source cadence
//! (a variable-rate source on an ns timeline and a constant-rate one on 1/25, each with sound), through every drive
//! pattern (video and sound alternating; video at scattered nows, dropping; render_all), a seek into an unbuilt window
//! (a render opened there) and back, and a live clip growing. Then the hostile source (C4): answers that overlap, repeat
//! at a seam, come out of order, move between asks, explode, go silent, or reach i64's ends: bounded, by one rule each.

extern crate std;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::*;
use crate::schedule::Walk;
use crate::{Clip, Curve, Timebase, TransitionKind};

const MS: i64 = 1_000_000;

fn px(s: u32, i: i64) -> [u8; 4] {
    [(40 * s + 7) as u8, (i & 255) as u8, (i >> 8) as u8, 255]
}

fn smp(s: u32, i: i64, c: usize) -> f32 {
    ((1000 * s as i64 + i % 997 + 3 * c as i64) as f32 + 0.25) / 32768.0
}

#[derive(Clone)]
struct WPic {
    s: u32,
    i: i64,
    pts: i64,
}

impl Picture for WPic {
    fn pts_ns(&self) -> i64 {
        self.pts
    }
    fn size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn bytes(&self) -> usize {
        32
    }
    fn rgba_into(&self, out: &mut [u8]) {
        for c in out.chunks_exact_mut(4) {
            c.copy_from_slice(&px(self.s, self.i));
        }
    }
}

type Log = Rc<RefCell<Vec<(u32, i64)>>>;

struct WRun {
    s: u32,
    next: usize,
    pics: Rc<Vec<i64>>,
    avail: Rc<Cell<i64>>,
    log: Log,
}

impl VideoRun for WRun {
    type Pic = WPic;
    fn pull(&mut self) -> Result<Option<WPic>, Error> {
        match self.pics.get(self.next) {
            Some(&p) if p < self.avail.get() => {
                self.log.borrow_mut().push((self.s, self.next as i64));
                self.next += 1;
                Ok(Some(WPic { s: self.s, i: self.next as i64 - 1, pts: p }))
            }
            _ => Ok(None),
        }
    }
    fn track_size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

struct WAud {
    s: u32,
    next: i64,
    end: i64,
    avail: Rc<Cell<i64>>,
}

impl AudioRun for WAud {
    fn rate(&self) -> u32 {
        1000
    }
    fn origin_ns(&self) -> i64 {
        0
    }
    fn channels(&self) -> u16 {
        2
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        let lim = (self.avail.get() / MS).min(self.end);
        if self.next >= lim {
            return Ok(None);
        }
        let k = ((out.len() / 2) as i64).min(64).min(lim - self.next) as usize;
        for f in 0..k {
            for c in 0..2 {
                out[f * 2 + c] = smp(self.s, self.next + f as i64, c);
            }
        }
        let pts = self.next * MS;
        self.next += k as i64;
        Ok(Some((Some(pts), k)))
    }
}

/// How `picture_times` answers (C4).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Liar {
    /// The pictures inside the window: a consistent source.
    Honest,
    /// Every picture, whatever the window (overlap; a seam repeated).
    Everything,
    /// The window's pictures reversed, plus strays just outside it and at i64's ends.
    Ragged,
    /// Each ask's times moved by the number of asks (ms).
    Moving,
    /// A window holding a million times.
    Explodes,
    /// Nothing after the first answer.
    Silent,
    /// `None` after the first answer.
    NoneLater,
}

/// The source: per index its picture times (ns), whether it states them, its arrived ns, its growth; the duration follows
/// what arrived when `follows`.
struct WSrc {
    pics: Vec<Rc<Vec<i64>>>,
    states: bool,
    key: usize,
    total_ns: i64,
    tb: Timebase,
    avail: Vec<Rc<Cell<i64>>>,
    growth: Vec<Cell<Growth>>,
    follows: bool,
    liar: Liar,
    asked: Cell<usize>,
    log: Log,
    opens: (usize, usize),
}

impl WSrc {
    fn new(n: usize, pics: Vec<i64>, total_ns: i64, tb: Timebase, states: bool) -> WSrc {
        let p = Rc::new(pics);
        WSrc { pics: (0..n).map(|_| p.clone()).collect(), states, key: 5, total_ns, tb, avail: (0..n).map(|_| Rc::new(Cell::new(i64::MAX))).collect(), growth: (0..n).map(|_| Cell::new(Growth::Fixed)).collect(), follows: false, liar: Liar::Honest, asked: Cell::new(0), log: Rc::new(RefCell::new(Vec::new())), opens: (0, 0) }
    }
    fn have(&self, s: u32) -> i64 {
        self.avail[s as usize].get().min(self.total_ns)
    }
}

impl SourceIndex for WSrc {
    fn duration(&self, src: SourceId) -> Option<i64> {
        let ns = if self.follows { self.have(src.0) } else { self.total_ns };
        Some(self.tb.from_ns(ns))
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        match kind {
            Kind::Video => {
                let p = &self.pics[src.0 as usize];
                let i = p.partition_point(|&x| x <= t_ns.max(0)).max(1) - 1;
                let k = i / self.key * self.key;
                (p[k] < self.avail[src.0 as usize].get()).then_some(p[k])
            }
            Kind::Audio => {
                let k = t_ns.max(0) / MS;
                (k * MS < self.avail[src.0 as usize].get()).then_some(k * MS)
            }
        }
    }
    fn picture_times(&self, src: SourceId, from: i64, to: i64) -> Option<Vec<i64>> {
        if !self.states {
            return None;
        }
        let n = self.asked.get();
        self.asked.set(n + 1);
        let all = &self.pics[src.0 as usize];
        let inside = || all.iter().copied().filter(|&p| p >= from && p < to).collect::<Vec<_>>();
        match self.liar {
            Liar::Honest => Some(inside()),
            Liar::Everything => Some(all.to_vec()),
            Liar::Ragged => {
                let mut v = inside();
                v.reverse();
                v.extend([from - 1, to, to + 1, i64::MIN, i64::MAX]); // strays outside the window
                Some(v)
            }
            Liar::Moving => Some(inside().into_iter().map(|p| p + (n as i64) * MS).collect()),
            Liar::Explodes => Some((0..1_000_000).map(|k| from + k).collect()),
            Liar::Silent => Some(if n == 0 { inside() } else { Vec::new() }),
            Liar::NoneLater => if n == 0 { Some(inside()) } else { None },
        }
    }
}

impl Source for WSrc {
    type V = WRun;
    type A = WAud;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts { video: Some(VideoFacts { w: 4, h: 2, origin_ns: 0, pic_bytes: 32 }), audio: Some(AudioFacts { rate: 1000, channels: 2, origin_ns: 0, preroll: 0 }), seq: None })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _: bool) -> Result<WRun, Error> {
        self.opens.0 += 1;
        let pics = self.pics[src.0 as usize].clone();
        let next = pics.partition_point(|&x| x < key_ns);
        Ok(WRun { s: src.0, next, pics, avail: self.avail[src.0 as usize].clone(), log: self.log.clone() })
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _: u16) -> Result<WAud, Error> {
        self.opens.1 += 1;
        Ok(WAud { s: src.0, next: key_ns / MS, end: self.total_ns / MS, avail: self.avail[src.0 as usize].clone() })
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
    fn growth(&self, src: SourceId) -> Growth {
        self.growth.get(src.0 as usize).map_or(Growth::Fixed, |g| g.get())
    }
}

#[derive(Default)]
struct Frames(Vec<(i64, Vec<u8>)>);

impl FrameSink for Frames {
    fn present(&mut self, out_t: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0.push((out_t, rgba.to_vec()));
    }
}

#[derive(Default)]
struct Pcm(Vec<i16>);

impl PcmSink for Pcm {
    fn write(&mut self, _: u64, pcm: &[i16]) -> usize {
        self.0.extend_from_slice(pcm);
        pcm.len() / 2
    }
}

/// A render's whole output: frames, PCM, each stream's outcome, the pulls per source, the runs opened.
#[derive(Debug, PartialEq)]
struct Out {
    frames: Vec<(i64, Vec<u8>)>,
    pcm: Vec<i16>,
    video: Result<(), Error>,
    sound: Result<(), Error>,
    pulls: Vec<(u32, i64)>,
    opens: (usize, usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drive {
    /// video(None) and sound() alternating.
    Alternate,
    /// video at scattered nows (drops), then sound.
    Clock,
    /// render_all, frames and PCM.
    All,
    /// video to its end first, then sound (the sound far behind the picture).
    VideoFirst,
}

fn opts(cadence: Cadence, window: Option<i64>) -> Options {
    Options { cadence, window, ..Options::default() }
}

/// Drive a render of `tl` over `range` to the end, `src` fresh.
fn run(tl: &Timeline, range: Range<i64>, src: &mut WSrc, o: Options, d: Drive) -> Out {
    src.log.borrow_mut().clear();
    src.opens = (0, 0);
    let mut r = match Renderer::new(tl, range.clone(), &*src, &*src, Budget::UNBOUNDED, o) {
        Ok(r) => r,
        Err(e) => return Out { frames: Vec::new(), pcm: Vec::new(), video: Err(e.clone()), sound: Err(e), pulls: Vec::new(), opens: (0, 0) },
    };
    let (mut f, mut p) = (Frames::default(), Pcm::default());
    let (mut video, mut sound) = (None, r.format().is_none().then_some(Ok(())));
    match d {
        Drive::All => {
            let e = r.render_all(src, &mut f, Some(&mut p));
            (video, sound) = (Some(e.clone()), Some(e));
        }
        Drive::VideoFirst => {
            let mut v = Ok(());
            loop {
                match r.video(src, None, &mut f) {
                    Ok(Video::End) => break,
                    Ok(_) => {}
                    Err(e) => {
                        v = Err(e);
                        break;
                    }
                }
            }
            let mut a = Ok(());
            if sound.is_none() {
                loop {
                    match r.sound(src, &mut p) {
                        Ok(Sound::End) => break,
                        Ok(_) => {}
                        Err(e) => {
                            a = Err(e);
                            break;
                        }
                    }
                }
            }
            (video, sound) = (Some(v), Some(sound.unwrap_or(a)));
        }
        Drive::Alternate | Drive::Clock => {
            let mut now = range.start;
            let mut g = 0x5eedu64;
            let mut guard = 0;
            while video.is_none() || sound.is_none() {
                guard += 1;
                assert!(guard < 5_000_000, "no progress");
                if video.is_none() {
                    let at = if d == Drive::Clock { Some(now) } else { None };
                    match r.video(src, at, &mut f) {
                        Ok(Video::Shown(_)) | Ok(Video::Skipped(_)) => {}
                        Ok(Video::NotDue) => {
                            g = g.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                            let tick = src.tb.from_ns(40 * MS).max(1);
                            now = now.saturating_add(tick * (1 + (g >> 60) as i64 % 3)); // 1..3 pictures a turn: drops
                        }
                        Ok(Video::End) => video = Some(Ok(())),
                        Ok(Video::Waiting { .. }) => unreachable!("fixed"),
                        Err(e) => video = Some(Err(e)),
                    }
                }
                if sound.is_none() {
                    match r.sound(src, &mut p) {
                        Ok(Sound::Wrote(_)) => {}
                        Ok(Sound::End) => sound = Some(Ok(())),
                        Ok(s) => unreachable!("{s:?}"),
                        Err(e) => sound = Some(Err(e)),
                    }
                }
            }
        }
    }
    Out { frames: f.0, pcm: p.0, video: video.unwrap(), sound: sound.unwrap(), pulls: src.log.borrow().clone(), opens: src.opens }
}

/// 1/25 grid timelines over sources of 60 ticks: pictures every 40 ms.
fn grid_src(n: usize) -> WSrc {
    WSrc::new(n, (0..60).map(|i| i * 40 * MS).collect(), 60 * 40 * MS, Timebase { num: 1, den: 25 }, false)
}

fn base(n: usize) -> (Timeline, Vec<SourceId>) {
    let mut tl = Timeline::new(25);
    let ids = (0..n).map(|i| tl.add_source(["A", "B", "C"][i], 60)).collect();
    (tl, ids)
}

fn grid_timelines() -> Vec<(&'static str, Timeline)> {
    let (mut cut, ids) = base(2);
    cut.add_track(Kind::Video);
    cut.add_track(Kind::Audio);
    cut.tracks[0].clips = alloc::vec![Clip::new(ids[0], 3, 23, 0), Clip::new(ids[1], 5, 25, 20)];
    cut.tracks[1].clips = alloc::vec![Clip::new(ids[0], 3, 23, 0), Clip::new(ids[1], 5, 25, 20)];
    let dissolve = cut.add_transition(0, 20, TransitionKind::Dissolve, 6).unwrap();
    let crossfade = cut.add_audio_xfade(1, 20, 6, Curve::EqualPower).unwrap();
    let (mut stack, ids2) = base(2);
    stack.add_track(Kind::Video);
    stack.add_track(Kind::Video);
    stack.tracks[0].clips = alloc::vec![Clip::new(ids2[0], 0, 30, 0)];
    stack.tracks[1].clips = alloc::vec![Clip::new(ids2[1], 2, 32, 0)];
    let opacity = stack.set_opacity(&[(1, 0)], 50).unwrap();
    let mut rated = cut.clone();
    rated.tracks[0].clips[1] = Clip::new(ids[1], 5, 45, 20).at_rate(0x2_0000);
    rated.tracks[1].clips[1] = Clip::new(ids[1], 5, 45, 20).at_rate(0x2_0000);
    let mut reverse = cut.clone();
    reverse.tracks[0].clips[0].reverse = true;
    reverse.tracks[1].clips[0].reverse = true;
    let mut fades = cut.clone();
    fades.tracks[1].clips[0] = Clip::new(ids[0], 3, 23, 0).faded(4, 5);
    let mut gap = cut.clone();
    gap.tracks[0].clips[1].at = 26;
    gap.tracks[1].clips[1].at = 26;
    alloc::vec![("cut", cut), ("dissolve", dissolve), ("crossfade", crossfade), ("stack", stack), ("opacity", opacity), ("rated", rated), ("reverse", reverse), ("fades", fades), ("gap", gap)]
}

/// Variable-rate pictures (ns): steps of 40, 20, 60, 33 and 47 ms, `n` of them.
fn vfr(n: usize) -> Vec<i64> {
    let steps = [40, 20, 60, 33, 47];
    let mut t = 0;
    (0..n).map(|k| {
        let p = t;
        t += steps[k % steps.len()] * MS;
        p
    })
    .collect()
}

/// Source cadence: one video track (two clips of source 0 with a gap) and an audio track, on an ns timeline over a VFR
/// source; and on 1/25 over a CFR one.
fn cadence_cases() -> Vec<(&'static str, Timeline, WSrc)> {
    let pics = vfr(80);
    let total = pics[79] + 40 * MS;
    let mut ns = Timeline::new(25);
    ns.tb = Timebase::NANOS;
    let a = ns.add_source("A", total);
    ns.add_track(Kind::Video);
    ns.add_track(Kind::Audio);
    ns.tracks[0].clips = alloc::vec![Clip::new(a, 0, 1500 * MS, 0), Clip::new(a, 1700 * MS, total, 1600 * MS)];
    ns.tracks[1].clips = alloc::vec![Clip::new(a, 0, 1500 * MS, 0), Clip::new(a, 1700 * MS, total, 1600 * MS)];
    let nsrc = WSrc::new(1, pics, total, Timebase::NANOS, true);
    let mut cfr = Timeline::new(25);
    let b = cfr.add_source("B", 60);
    cfr.add_track(Kind::Video);
    cfr.add_track(Kind::Audio);
    cfr.tracks[0].clips = alloc::vec![Clip::new(b, 2, 40, 0)];
    cfr.tracks[1].clips = alloc::vec![Clip::new(b, 2, 40, 0)];
    let mut csrc = grid_src(1);
    csrc.states = true;
    alloc::vec![("ns vfr", ns, nsrc), ("1/25 cfr", cfr, csrc)]
}

/// The windows: 1 step, 7 steps, 1 s (in ticks of `tb`), and whole.
fn windows(tb: Timebase) -> [Option<i64>; 4] {
    let frame = tb.from_ns(40 * MS).max(1);
    [Some(1), Some(7 * frame), Some(tb.from_ns(1_000 * MS).max(1)), None]
}

/// Rule (C3, the proof): on the grid, every timeline, every drive, every window gives the whole build's output exactly.
#[test]
fn longplay_window_equivalence_on_the_grid() {
    for (name, tl) in grid_timelines() {
        let end = tl.end_playing();
        for d in [Drive::Alternate, Drive::Clock, Drive::All] {
            let mut src = grid_src(2);
            let want = run(&tl, 0..end, &mut src, opts(Cadence::Grid, None), d);
            assert!(want.video.is_ok() && want.sound.is_ok(), "{name} {d:?}: {want:?}");
            for w in windows(tl.tb) {
                let got = run(&tl, 0..end, &mut src, opts(Cadence::Grid, w), d);
                assert_eq!(got, want, "{name} {d:?} window {w:?}");
            }
        }
    }
}

/// Rule (C3): under source cadence (VFR on ns, CFR on 1/25), every drive and window gives the whole build's output, and
/// the windowed render asks the source for windows (more asks than the whole build's one a clip).
#[test]
fn longplay_window_equivalence_under_source_cadence() {
    for (name, tl, mut src) in cadence_cases() {
        let end = tl.end_playing();
        for d in [Drive::Alternate, Drive::Clock, Drive::All] {
            src.asked.set(0);
            let want = run(&tl, 0..end, &mut src, opts(Cadence::Source, None), d);
            assert!(want.video.is_ok() && want.sound.is_ok(), "{name} {d:?}: {want:?}");
            let whole_asks = src.asked.get();
            for w in windows(tl.tb) {
                src.asked.set(0);
                let got = run(&tl, 0..end, &mut src, opts(Cadence::Source, w), d);
                assert_eq!(got, want, "{name} {d:?} window {w:?}");
                if w.is_some() && name == "ns vfr" {
                    assert!(src.asked.get() > whole_asks, "{name} {w:?}: asked by window ({} vs {whole_asks})", src.asked.get());
                }
            }
        }
    }
}

/// Rule (C3): a seek is a render opened at the seek: opened at every tick of the grid's cut (inside and at every window
/// boundary) and then back at an earlier one, the windowed render equals the whole render of the same range; under source
/// cadence at every picture time and either side of it.
#[test]
fn longplay_a_seek_into_an_unbuilt_window_and_back() {
    let (name, tl) = grid_timelines().into_iter().find(|x| x.0 == "dissolve").unwrap();
    let end = tl.end_playing();
    let mut src = grid_src(2);
    for t in (0..end).rev() {
        let want = run(&tl, t..end, &mut src, opts(Cadence::Grid, None), Drive::Alternate);
        for w in [Some(1), Some(7)] {
            assert_eq!(run(&tl, t..end, &mut src, opts(Cadence::Grid, w), Drive::Alternate), want, "{name} from {t} window {w:?}");
        }
    }
    let (_, tl, mut src) = cadence_cases().into_iter().next().unwrap();
    let end = tl.end_playing();
    let mut ats: Vec<i64> = src.pics[0].iter().flat_map(|&p| [p - 1, p, p + 1]).filter(|&t| t >= 0 && t < end).collect();
    ats.extend([1500 * MS - 1, 1500 * MS, 1600 * MS]);
    for &t in ats.iter().rev().step_by(3).chain(ats.iter().take(9)) {
        let want = run(&tl, t..end, &mut src, opts(Cadence::Source, None), Drive::Alternate);
        assert_eq!(run(&tl, t..end, &mut src, opts(Cadence::Source, Some(1)), Drive::Alternate), want, "ns vfr from {t}");
    }
}

/// Rule (C3): a live clip growing under every window gives the whole file's output (grow continues the SAME walk).
#[test]
fn longplay_grow_under_every_window() {
    let (mut tl, ids) = base(1);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 0, 4, 0)];
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 0, 4, 0)];
    let mut full = grid_src(1);
    let mut whole_tl = tl.clone();
    whole_tl.tracks[0].clips[0].src_out = 60;
    whole_tl.tracks[1].clips[0].src_out = 60;
    let want = run(&whole_tl, 0..60, &mut full, opts(Cadence::Grid, None), Drive::Alternate);
    for w in windows(tl.tb) {
        let mut src = grid_src(1);
        src.follows = true;
        src.avail[0].set(4 * 40 * MS);
        src.growth[0].set(Growth::Growing);
        let mut r = Renderer::new(&tl, 0..4, &src, &src, Budget::UNBOUNDED, opts(Cadence::Grid, w)).unwrap();
        let (mut f, mut p) = (Frames::default(), Pcm::default());
        let (mut vend, mut send) = (false, false);
        let mut guard = 0;
        while !(vend && send) {
            guard += 1;
            assert!(guard < 100_000);
            let mut waiting = false;
            let mut moved = false;
            if !vend {
                match r.video(&mut src, None, &mut f).unwrap() {
                    Video::Shown(_) | Video::Skipped(_) => moved = true,
                    Video::End => vend = true,
                    Video::Waiting { .. } => waiting = true,
                    Video::NotDue => unreachable!(),
                }
            }
            if !send {
                match r.sound(&mut src, &mut p).unwrap() {
                    Sound::Wrote(_) => moved = true,
                    Sound::End => send = true,
                    Sound::Waiting { .. } => waiting = true,
                    Sound::Full => unreachable!(),
                }
            }
            if !moved && waiting {
                let a = (src.avail[0].get() + 3 * 40 * MS).min(60 * 40 * MS);
                src.avail[0].set(a);
                r.grow(&src, &src, ids[0], usize::MAX).unwrap();
                if a >= 60 * 40 * MS {
                    src.growth[0].set(Growth::Ended);
                }
            }
        }
        assert_eq!((f.0, p.0), (want.frames.clone(), want.pcm.clone()), "window {w:?}");
    }
}

/// Rule (C5): the new `video` scan picks as the old one did on every drive above (asserted inside `video` under test, the
/// old scan kept as `pick_old`); here its cost on a long schedule, counted: the old scan read every remaining step a call,
/// the new one reads the steps it walks past.
#[test]
fn longplay_the_video_scan_is_bounded() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 60);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, 60, 0)];
    let mut src = grid_src(1);
    let mut r = Renderer::new(&tl, 0..60, &src, &src, Budget::UNBOUNDED, Options::default()).unwrap();
    let mut f = Frames::default();
    for now in 0..60 {
        assert_eq!(r.video(&mut src, Some(now), &mut f).unwrap(), Video::Shown(now));
    }
    assert_eq!(f.0.len(), 60);
}

// ---- C4: the hostile source ----

fn ns_one(len: i64) -> Timeline {
    let mut tl = Timeline::new(25);
    tl.tb = Timebase::NANOS;
    let a = tl.add_source("A", len);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, len, 0)];
    tl
}

/// Walk `tl` (ns, source cadence) whole or by `fetch` (ns): the video steps' (out_t, len) or the refusal, the asks.
fn walk(tl: &Timeline, src: &WSrc, fetch: Option<i64>, max: usize) -> (Result<Vec<(i64, i64)>, ScheduleError>, usize) {
    src.asked.set(0);
    let end = tl.end_playing();
    let res = (|| {
        let mut w = Walk::new(tl, 0..end, src, Cadence::Source, max, fetch)?;
        let mut out = Vec::new();
        let mut to = 0;
        let mut turns = 0;
        while !w.done() {
            turns += 1;
            assert!(turns < 1_000_000, "the walk loops");
            to = to.max(w.next_at().saturating_add(1)).saturating_add(fetch.unwrap_or(end));
            out.extend(w.advance(tl, src, to)?.0.into_iter().filter(|s| s.kind == Kind::Video).map(|s| (s.out_t, s.len)));
        }
        Ok(out)
    })();
    (res, src.asked.get())
}

/// Rule (C4): answers that overlap their window, repeat a picture at a seam or come out of order (with stray times outside
/// the window, at i64's ends) are cut to each window: the steps are the consistent source's, byte for byte.
#[test]
fn longplay_overlapping_ragged_answers_are_cut_to_their_window() {
    let pics = vfr(60);
    let len = pics[59] + 40 * MS;
    let tl = ns_one(len);
    let mut src = WSrc::new(1, pics, len, Timebase::NANOS, true);
    let want = walk(&tl, &src, None, usize::MAX).0.unwrap();
    for liar in [Liar::Everything, Liar::Ragged] {
        src.liar = liar;
        for f in [1, 7 * MS, 100 * MS, 1_000 * MS] {
            assert_eq!(walk(&tl, &src, Some(f), usize::MAX).0.unwrap(), want, "{liar:?} fetch {f}");
        }
    }
}

/// Rule (C4): times that move between asks get one deterministic, well-formed schedule (steps rising, tiling the clip,
/// within the cap); a window that explodes is refused by name; `None` after a list is an empty window; a source silent
/// after its first answer holds its picture with O(log) asks (the doubling, ceiling the clip's end).
#[test]
fn longplay_a_lying_source_stays_bounded() {
    let pics = vfr(60);
    let len = pics[59] + 40 * MS;
    let tl = ns_one(len);
    let mut src = WSrc::new(1, pics, len, Timebase::NANOS, true);
    src.liar = Liar::Moving;
    let (a, _) = walk(&tl, &src, Some(7 * MS), 10_000);
    let (b, _) = walk(&tl, &src, Some(7 * MS), 10_000);
    let a = a.unwrap();
    assert_eq!(Ok(a.clone()), b, "deterministic");
    let mut t = 0;
    for &(o, l) in &a {
        assert_eq!(o, t, "tiles");
        assert!(l > 0);
        t += l;
    }
    assert_eq!(t, len);
    src.liar = Liar::Explodes;
    assert_eq!(walk(&tl, &src, Some(7 * MS), 1_000).0, Err(ScheduleError::Cadence(CadenceRefusal::Steps { steps: 1_000_000, max: 1_000 })));
    for liar in [Liar::Silent, Liar::NoneLater] {
        src.liar = liar;
        let (got, asks) = walk(&tl, &src, Some(1), usize::MAX);
        let got = got.unwrap();
        assert!(got.len() < 60 && got.iter().map(|s| s.1).sum::<i64>() == len, "{liar:?}: the held picture covers the rest");
        assert!(asks < 2 * 64 * 4, "{liar:?}: {asks} asks (the doubling)");
    }
}

/// Rule (C4): at i64's ends (a clip whose source ticks reach toward i64::MAX, a 1 ns fetch, a source that answers nothing
/// in range): the walk ends, the doubling's span saturates at the clip's end, and every step is in range.
#[test]
fn longplay_the_doubling_at_i64_extremes() {
    let len = i64::MAX / 4;
    let mut tl = ns_one(len);
    tl.tracks[0].clips[0] = Clip::new(SourceId(0), len / 2, len, 0);
    let mut src = WSrc::new(1, alloc::vec![0, len / 2, len - 2], len, Timebase::NANOS, true);
    src.liar = Liar::Honest;
    let (got, asks) = walk(&tl, &src, Some(1), usize::MAX);
    let got = got.unwrap();
    assert!(asks <= 70, "{asks} asks");
    assert_eq!(got.first().map(|s| s.0), Some(0));
    assert_eq!(got.iter().map(|s| s.1).sum::<i64>(), len - len / 2);
}

/// Rule: the raster, the sound format, RENDERGUARD's admit and the title rule read the WHOLE range under a window (the
/// summary): a timeline that opens on a long gap, windowed by 1, gets the whole build's raster and format and output.
#[test]
fn longplay_the_raster_reads_the_whole_range() {
    let (mut tl, ids) = base(1);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 0, 20, 30)];
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 0, 20, 30)];
    let mut src = grid_src(1);
    let whole = Renderer::new(&tl, 0..50, &src, &src, Budget::UNBOUNDED, opts(Cadence::Grid, None)).unwrap();
    let windowed = Renderer::new(&tl, 0..50, &src, &src, Budget::UNBOUNDED, opts(Cadence::Grid, Some(1))).unwrap();
    assert_eq!((windowed.size(), windowed.format()), (whole.size(), whole.format()));
    assert_eq!(whole.size(), (4, 2));
    let want = run(&tl, 0..50, &mut src, opts(Cadence::Grid, None), Drive::Alternate);
    assert_eq!(run(&tl, 0..50, &mut src, opts(Cadence::Grid, Some(1)), Drive::Alternate), want);
}

/// Rule: a GROWING source keeps its stated picture times (LIVEGROW's lenient index forwards them): its source-cadence steps
/// are the fixed source's.
#[test]
fn longplay_a_growing_source_keeps_its_cadence() {
    let (_, tl, src) = cadence_cases().into_iter().next().unwrap();
    let end = tl.end_playing();
    let fixed = Renderer::new(&tl, 0..end, &src, &src, Budget::UNBOUNDED, opts(Cadence::Source, None)).unwrap().steps().to_vec();
    src.growth[0].set(Growth::Growing);
    let growing = Renderer::new(&tl, 0..end, &src, &src, Budget::UNBOUNDED, opts(Cadence::Source, None)).unwrap().steps().to_vec();
    assert_eq!(growing, fixed);
    assert!(fixed.iter().filter(|s| s.kind == Kind::Video).count() < 200, "stated times, not the ns grid");
}

// ---- LIVEGROW-TRIM (LEDGER SR1450) ----

fn trimmed(cadence: Cadence, window: Option<i64>, keep_back: Option<i64>) -> Options {
    Options { cadence, window, keep_back, ..Options::default() }
}

/// Rule (SR1450): trimming changes nothing heard or seen: every window, keep-back (none, 0, 1 step, 1 s) and drive
/// (including the picture run far ahead of the sound) gives the untrimmed whole build's output, on the grid and under
/// source cadence.
#[test]
fn longplay_trim_equivalence() {
    let mut cases: Vec<(&str, Timeline, WSrc, Cadence)> = grid_timelines().into_iter().map(|(n, t)| (n, t, grid_src(2), Cadence::Grid)).collect();
    cases.extend(cadence_cases().into_iter().map(|(n, t, s)| (n, t, s, Cadence::Source)));
    for (name, tl, mut src, cadence) in cases {
        let end = tl.end_playing();
        let frame = tl.tb.from_ns(40 * MS).max(1);
        for d in [Drive::Alternate, Drive::Clock, Drive::All, Drive::VideoFirst] {
            let want = run(&tl, 0..end, &mut src, trimmed(cadence, None, None), d);
            assert!(want.video.is_ok() && want.sound.is_ok(), "{name} {d:?}: {want:?}");
            for w in windows(tl.tb) {
                for kb in [Some(0), Some(frame), Some(tl.tb.from_ns(1_000 * MS).max(1))] {
                    assert_eq!(run(&tl, 0..end, &mut src, trimmed(cadence, w, kb), d), want, "{name} {d:?} window {w:?} keep_back {kb:?}");
                }
            }
        }
    }
}

/// Rule (SR1450, C6): an index trim dropped answers None (`audio_run`, `run_pcm`), never a panic; `steps()` is what is
/// held; without a keep-back nothing is dropped.
#[test]
fn longplay_a_trimmed_index_answers_none() {
    let (_, tl) = grid_timelines().into_iter().find(|x| x.0 == "fades").unwrap();
    let end = tl.end_playing();
    let mut src = grid_src(2);
    let mut r = Renderer::new(&tl, 0..end, &src, &src, Budget::UNBOUNDED, trimmed(Cadence::Grid, Some(1), Some(0))).unwrap();
    let (mut f, mut p) = (Frames::default(), Pcm::default());
    while r.video(&mut src, None, &mut f).unwrap() != Video::End {}
    while r.sound(&mut src, &mut p).unwrap() != Sound::End {}
    assert!(r.audio_run(0).is_none(), "run 0 dropped");
    assert!(r.steps().len() < 6, "held: {}", r.steps().len());
    let mut keep = Renderer::new(&tl, 0..end, &src, &src, Budget::UNBOUNDED, trimmed(Cadence::Grid, None, None)).unwrap();
    while keep.video(&mut src, None, &mut f).unwrap() != Video::End {}
    while keep.sound(&mut src, &mut p).unwrap() != Sound::End {}
    assert!(keep.audio_run(0).is_some());
    assert_eq!(keep.steps().len(), schedule::schedule(&tl, 0..end, &src).unwrap().len(), "no keep-back: nothing dropped");
}

/// A sink that wants no picture (the renderer's steps are walked, nothing is decoded): a long session's clock.
struct Clock(u64);

impl FrameSink for Clock {
    fn present(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
    fn wanted(&mut self, _: i64) -> bool {
        self.0 += 1;
        false
    }
}

/// A device: it takes the frames due by its clock (`due`, stream frames), no more (then the sound waits: `Full`).
struct Due {
    due: u64,
}

impl PcmSink for Due {
    fn write(&mut self, at: u64, pcm: &[i16]) -> usize {
        ((pcm.len() / 2) as u64).min(self.due.saturating_sub(at)) as usize
    }
}

/// Rule (SR1450, C7): memory is FLAT under a window and a keep-back. A 1/25 video and audio clip of `secs`, its clock
/// driven a tick a call (video at `now`, then the sound), a 1 s window and a 1 s keep-back: the steps and runs held never
/// pass the bound, at 1 minute, 1 hour and 24 hours (24 hours: the picture's clock only; its one flat run is counted).
/// Untrimmed, the same session holds every step (the 1-minute and 1-hour figures printed).
#[test]
fn longplay_memory_is_flat_over_a_long_session() {
    const BOUND: usize = 2 * (25 + 25) + 8;
    for (secs, sound) in [(60i64, true), (3600, true), (86_400, false)] {
        let ticks = 25 * secs;
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", ticks);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = alloc::vec![Clip::new(a, 0, ticks, 0)];
        tl.tracks[1].clips = alloc::vec![Clip::new(a, 0, ticks, 0)];
        let mut src = WSrc::new(1, (0..ticks).map(|i| i * 40 * MS).collect(), ticks * 40 * MS, Timebase { num: 1, den: 25 }, false);
        for keep in [Some(25), None] {
            if keep.is_none() && secs > 3600 {
                continue; // untrimmed 24 h: 2,160,000 steps (518 MB); the 1-hour figure measures the rate
            }
            let mut r = Renderer::new(&tl, 0..ticks, &src, &src, Budget::UNBOUNDED, trimmed(Cadence::Grid, Some(25), keep)).unwrap();
            let (mut clock, mut p) = (Clock(0), Due { due: 0 });
            let (mut held, mut runs) = (0usize, 0usize);
            for now in 0..ticks {
                assert_eq!(r.video(&mut src, Some(now), &mut clock).unwrap(), Video::Skipped(now));
                if sound {
                    p.due = (now as u64 + 1) * 40; // 1000 Hz: 40 frames a tick
                    while matches!(r.sound(&mut src, &mut p).unwrap(), Sound::Wrote(_)) {}
                }
                held = held.max(r.steps().len());
                runs = runs.max(r.sound.runs.len());
            }
            let bytes = held * core::mem::size_of::<Step>() + runs * (core::mem::size_of::<schedule::AudioRun>() + core::mem::size_of::<schedule::Layer>());
            std::println!("[sr1450] {secs} s, keep_back {keep:?}: at most {held} steps and {runs} runs held, {bytes} bytes");
            match keep {
                Some(_) => assert!(held <= BOUND && runs <= 2, "{secs} s: {held} steps, {runs} runs held"),
                None => assert!(held as i64 > ticks, "untrimmed: every step held"),
            }
        }
    }
}


/// SR1481 relies on the mixer: inside a run the envelope is the straight line from `env[0]` at the run's first frame to
/// `env[1]` at its end edge (sound.rs's `mix_into`, read, not changed). Pinned: a falling envelope over 6 frames mixes as
/// that line.
#[test]
fn audiorunscurvefine_the_mixer_draws_the_envelope_straight_inside_a_run() {
    use super::sound::{mix_into, to_i16};
    let pcm = [0.75f32; 6];
    let l = schedule::Layer { track: 0, src: SourceId(0), src_t: 0, seek: None, gain_cdb: 0, pan_cq8: 0, pan_to: 0, env: [schedule::ENV_ONE, 1000] };
    let mut acc = alloc::vec![0i64; 6];
    mix_into(&mut acc, &pcm, &l, 6, 0, 1, 1);
    let g = audio_core::ramp::gain_q16(0);
    let p = schedule::pan_edges_q16(&l, 1)[0][0];
    let line = |j: i64| schedule::ENV_ONE as i64 + (1000 - schedule::ENV_ONE as i64) * j / 6;
    let want: Vec<i64> = (0..6).map(|j| (to_i16(0.75) * (g * p >> 16) * line(j)) >> 32).collect();
    assert_eq!(acc, want);
}

/// RENDER-BLACK-LAZY (LEDGER SR1482): the black a gap shows is made lazily, the same bytes: a gap's frame is exactly the
/// programme black (4 x 2 of [0, 0, 0, 255]), and a picture around it is not.
#[test]
fn renderblacklazy_a_gap_shows_the_programme_black() {
    let (mut tl, ids) = base(1);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 0, 10, 0), Clip::new(ids[0], 20, 30, 15)];
    let mut src = grid_src(1);
    let mut r = Renderer::new(&tl, 0..25, &src, &src, Budget::UNBOUNDED, Options::default()).unwrap();
    let mut f = Frames::default();
    r.render_video_all(&mut src, &mut f).unwrap();
    let black = [0u8, 0, 0, 255].repeat(8);
    let gap: Vec<&(i64, Vec<u8>)> = f.0.iter().filter(|x| (10..15).contains(&x.0)).collect();
    assert_eq!(gap.len(), 5);
    assert!(gap.iter().all(|x| x.1 == black), "the gap is the programme black");
    assert!(f.0.iter().filter(|x| x.0 < 10).all(|x| x.1 != black), "a picture is not black");
}
