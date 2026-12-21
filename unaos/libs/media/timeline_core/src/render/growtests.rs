// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LIVEGROW (LEDGER SR1431-SR1432): a source that grows. Each source's data arrives by an `avail` counter in samples (1000 Hz,
//! 40 samples a tick at 25 fps); picture `t` exists once samples `(t + 1) * 40` have arrived; the sound is stereo with a
//! closed form. The renderer is driven through every `Waiting` by growing the counter in pieces (every step boundary, mid
//! step, mid chunk), and its frames and PCM are held to the whole source's, byte for byte.

extern crate std;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::*;
use crate::{Clip, Curve, TransitionKind};

const TICK_NS: i64 = 40_000_000;
const SPT: i64 = 40; // samples a tick
const KEY: i64 = 10;
const TOTAL: i64 = 60; // ticks of every source

fn px(s: u32, t: i64) -> [u8; 4] {
    [(40 * s + 7) as u8, (t & 255) as u8, (t >> 8) as u8, 255]
}

fn smp(s: u32, i: i64, c: usize) -> f32 {
    ((1000 * s as i64 + i % 997 + 3 * c as i64) as f32 + 0.25) / 32768.0
}

#[derive(Clone)]
struct GPic {
    s: u32,
    t: i64,
}

impl Picture for GPic {
    fn pts_ns(&self) -> i64 {
        self.t * TICK_NS
    }
    fn size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn bytes(&self) -> usize {
        32
    }
    fn rgba_into(&self, out: &mut [u8]) {
        for c in out.chunks_exact_mut(4) {
            c.copy_from_slice(&px(self.s, self.t));
        }
    }
}

type Log = Rc<RefCell<Vec<(u32, i64)>>>;

struct GRun {
    s: u32,
    next: i64,
    avail: Rc<Cell<i64>>,
    log: Log,
}

impl VideoRun for GRun {
    type Pic = GPic;
    fn pull(&mut self) -> Result<Option<GPic>, Error> {
        if self.next >= TOTAL || (self.next + 1) * SPT > self.avail.get() {
            return Ok(None); // the end, or (the source says which) not yet
        }
        self.log.borrow_mut().push((self.s, self.next));
        self.next += 1;
        Ok(Some(GPic { s: self.s, t: self.next - 1 }))
    }
    fn track_size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

struct GAud {
    s: u32,
    next: i64,
    avail: Rc<Cell<i64>>,
    end: i64,
}

impl AudioRun for GAud {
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
        let lim = self.avail.get().min(self.end);
        if self.next >= lim {
            return Ok(None);
        }
        let k = ((out.len() / 2) as i64).min(64).min(lim - self.next) as usize;
        for f in 0..k {
            for c in 0..2 {
                out[f * 2 + c] = smp(self.s, self.next + f as i64, c);
            }
        }
        let pts = self.next * 1_000_000;
        self.next += k as i64;
        Ok(Some((Some(pts), k)))
    }
}

/// The growing source: per source index its arrived samples, its growth answer, its sound's length (samples) and whether
/// its duration follows what arrived (a live session) or is the whole length.
struct GSrc {
    avail: Vec<Rc<Cell<i64>>>,
    growth: Vec<Cell<Growth>>,
    sound_end: Vec<i64>,
    follows: bool,
    log: Log,
    asked: Cell<usize>,
    /// Runs opened: (video, audio).
    opens: (usize, usize),
}

impl GSrc {
    fn new(n: usize, avail: i64, g: Growth) -> GSrc {
        GSrc { avail: (0..n).map(|_| Rc::new(Cell::new(avail))).collect(), growth: (0..n).map(|_| Cell::new(g)).collect(), sound_end: alloc::vec![TOTAL * SPT; n], follows: false, log: Rc::new(RefCell::new(Vec::new())), asked: Cell::new(0), opens: (0, 0) }
    }
    fn full(n: usize) -> GSrc {
        GSrc::new(n, TOTAL * SPT, Growth::Fixed)
    }
    fn have(&self, s: u32) -> i64 {
        self.avail[s as usize].get()
    }
}

impl SourceIndex for GSrc {
    fn duration(&self, src: SourceId) -> Option<i64> {
        Some(if self.follows { (self.have(src.0) / SPT).min(TOTAL) } else { TOTAL })
    }
    fn keyframe_ns(&self, src: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        let (key, need) = match kind {
            Kind::Video => {
                let k = t_ns.max(0).div_euclid(TICK_NS * KEY) * KEY;
                (k * TICK_NS, (k + 1) * SPT)
            }
            Kind::Audio => {
                let k = t_ns.max(0) / 1_000_000;
                (k * 1_000_000, k + 1)
            }
        };
        (need <= self.have(src.0)).then_some(key)
    }
}

impl Source for GSrc {
    type V = GRun;
    type A = GAud;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts { video: Some(VideoFacts { w: 4, h: 2, origin_ns: 0, pic_bytes: 32 }), audio: Some(AudioFacts { rate: 1000, channels: 2, origin_ns: 0, preroll: 0 }), seq: None })
    }
    fn open_video(&mut self, src: SourceId, key_ns: i64, _: bool) -> Result<GRun, Error> {
        self.opens.0 += 1;
        Ok(GRun { s: src.0, next: key_ns / TICK_NS, avail: self.avail[src.0 as usize].clone(), log: self.log.clone() })
    }
    fn open_audio(&mut self, src: SourceId, key_ns: i64, _: u16) -> Result<GAud, Error> {
        self.opens.1 += 1;
        Ok(GAud { s: src.0, next: key_ns / 1_000_000, avail: self.avail[src.0 as usize].clone(), end: self.sound_end[src.0 as usize] })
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
        self.asked.set(self.asked.get() + 1);
        self.growth.get(src.0 as usize).map_or(Growth::Growing, |g| g.get()) // an id it does not hold: growing, no clip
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

/// What a drive produced: the frames, the PCM, and each stream's own outcome (an error ends that stream only).
#[derive(Debug, PartialEq)]
struct Out {
    frames: Vec<(i64, Vec<u8>)>,
    pcm: Vec<i16>,
    end: Result<(), Error>,
    vend: Result<(), Error>,
    send: Result<(), Error>,
}

/// Drive `r` to the end: video and sound alternately; when neither moves and one waits, the source grows by the next
/// increment of `inc` (samples, cycling) on every source that grows; once a source holds its whole length it answers
/// `Ended`. `live`: `grow` is called for every growing source after each increment. Returns the output and the waits.
fn drive(tl: &Timeline, src: &mut GSrc, mut r: Renderer<GSrc>, inc: &[i64], live: bool) -> (Out, usize) {
    let (mut f, mut p) = (Frames::default(), Pcm::default());
    let (mut vend, mut send): (Option<Result<(), Error>>, Option<Result<(), Error>>) = (None, r.format().is_none().then_some(Ok(())));
    let (mut waits, mut i) = (0usize, 0usize);
    let end = loop {
        if vend.is_some() && send.is_some() {
            break Ok(());
        }
        let mut moved = false;
        let mut waiting = false;
        if vend.is_none() {
            match r.video(src, None, &mut f) {
                Ok(Video::Shown(_)) | Ok(Video::Skipped(_)) => moved = true,
                Ok(Video::End) => vend = Some(Ok(())),
                Ok(Video::Waiting { .. }) => waiting = true,
                Ok(Video::NotDue) => unreachable!(),
                Err(e) => vend = Some(Err(e)),
            }
        }
        if send.is_none() {
            match r.sound(src, &mut p) {
                Ok(Sound::Wrote(_)) => moved = true,
                Ok(Sound::End) => send = Some(Ok(())),
                Ok(Sound::Waiting { .. }) => waiting = true,
                Ok(Sound::Full) => unreachable!("the sink takes all"),
                Err(e) => send = Some(Err(e)),
            }
        }
        if !moved && waiting {
            waits += 1;
            assert!(waits < 100_000, "no progress");
            let step = inc[i % inc.len()];
            i += 1;
            for (k, a) in src.avail.iter().enumerate() {
                if src.growth[k].get() == Growth::Growing {
                    a.set((a.get() + step).min(TOTAL * SPT));
                    if live {
                        if let Err(e) = r.grow(src, &*src_idx(src), SourceId(k as u32), usize::MAX) {
                            if !matches!(e, Error::Growing { what: "no live clip", .. }) {
                                return (Out { frames: f.0, pcm: p.0, end: Err(e), vend: Ok(()), send: Ok(()) }, waits);
                            }
                        }
                    }
                    if a.get() >= TOTAL * SPT {
                        src.growth[k].set(Growth::Ended);
                    }
                }
            }
        }
    };
    let _ = tl;
    (Out { frames: f.0, pcm: p.0, end, vend: vend.unwrap_or(Ok(())), send: send.unwrap_or(Ok(())) }, waits)
}

/// The index `grow` reads (the source itself).
fn src_idx(s: &GSrc) -> &GSrc {
    s
}

fn render(tl: &Timeline, src: &GSrc, range: Range<i64>) -> Result<Renderer<GSrc>, Error> {
    Renderer::new(tl, range, src, src, Budget::UNBOUNDED, Options::default())
}

/// The whole source's output: every sample arrived, `Fixed`.
fn whole(tl: &Timeline, n: usize) -> Out {
    let mut src = GSrc::full(n);
    let r = render(tl, &src, 0..tl.end_playing()).unwrap();
    drive(tl, &mut src, r, &[1], false).0
}

/// Timelines: `ids` 0, 1 (two sources), 25 fps.
fn base(n: usize) -> (Timeline, Vec<SourceId>) {
    let mut tl = Timeline::new(25);
    let ids = (0..n).map(|i| tl.add_source(["A", "B", "C"][i], TOTAL)).collect();
    (tl, ids)
}

fn cut() -> Timeline {
    let (mut tl, ids) = base(2);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 3, 23, 0), Clip::new(ids[1], 5, 25, 20)];
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 3, 23, 0), Clip::new(ids[1], 5, 25, 20)];
    tl
}

fn dissolve() -> Timeline {
    cut().add_transition(0, 20, TransitionKind::Dissolve, 6).unwrap()
}

fn crossfade() -> Timeline {
    cut().add_audio_xfade(1, 20, 6, Curve::EqualPower).unwrap()
}

fn stack() -> Timeline {
    let (mut tl, ids) = base(2);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 0, 30, 0)];
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[1], 2, 32, 0)];
    tl.set_opacity(&[(1, 0)], 50).unwrap()
}

fn rated() -> Timeline {
    cut().set_rate(1, 0, 0x2_0000).unwrap().set_rate(0, 0, 0x2_0000).unwrap()
}

const INCS: [&[i64]; 4] = [&[SPT], &[1, 7, 1023, 1025], &[13, 40, 39, 41], &[CHUNK as i64 - 1, CHUNK as i64 + 1]];

#[test]
fn livegrow_split_equivalence_at_a_fixed_range() {
    for (name, tl) in [("cut", cut()), ("dissolve", dissolve()), ("crossfade", crossfade()), ("stack", stack()), ("rated", rated())] {
        let want = whole(&tl, 2);
        assert!(want.vend.is_ok() && want.send.is_ok() && !want.frames.is_empty(), "{name}: the whole render");
        for inc in INCS {
            let mut src = GSrc::new(2, SPT, Growth::Growing);
            let r = render(&tl, &src, 0..tl.end_playing()).unwrap();
            let (got, waits) = drive(&tl, &mut src, r, inc, false);
            assert!(waits > 0, "{name} {inc:?}: it waited");
            assert_eq!(got, want, "{name} {inc:?}: fed in pieces = the whole source");
        }
    }
}

#[test]
fn livegrow_a_retried_step_pulls_nothing_twice() {
    // C1: a dissolve, a stack and a crossfade with ONE run short at every step (B grows a tick at a time, A is whole): the
    // pulls of each run equal the whole render's, the same pictures in the same order; the crossfade's PCM (A's samples
    // taken before B waits) equals the whole render's
    for (name, tl) in [("dissolve", dissolve()), ("stack", stack()), ("crossfade", crossfade())] {
        let mut full = GSrc::full(2);
        let r = render(&tl, &full, 0..tl.end_playing()).unwrap();
        let want = drive(&tl, &mut full, r, &[1], false).0;
        let want_log = full.log.borrow().clone();
        let mut src = GSrc::new(2, TOTAL * SPT, Growth::Fixed);
        src.avail[1].set(SPT);
        src.growth[1].set(Growth::Growing);
        let r = render(&tl, &src, 0..tl.end_playing()).unwrap();
        let (got, waits) = drive(&tl, &mut src, r, &[SPT], false);
        assert!(waits > 5, "{name}: B is short at many steps");
        assert_eq!(got, want, "{name}");
        let per = |log: &[(u32, i64)], s: u32| log.iter().filter(|p| p.0 == s).map(|p| p.1).collect::<Vec<_>>();
        let log = src.log.borrow();
        for s in [0, 1] {
            assert_eq!(per(&log, s), per(&want_log, s), "{name}: source {s}'s pulls");
        }
    }
}

#[test]
fn livegrow_growth_is_read_once_a_call_and_only_moves_forward() {
    // C2: one growth() a source per call; Growing -> Ended between calls is honoured; Ended -> Growing and Fixed -> Growing
    // are refused by name
    let tl = cut();
    let src = GSrc::new(2, TOTAL * SPT, Growth::Growing);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    let mut s = src;
    let before = s.asked.get();
    r.video(&mut s, None, &mut Frames::default()).unwrap();
    assert_eq!(s.asked.get() - before, 2, "one answer a source per video()");
    let before = s.asked.get();
    r.sound(&mut s, &mut Pcm::default()).unwrap();
    assert_eq!(s.asked.get() - before, 2, "one answer a source per sound() (its fill and take phases share it)");
    s.growth[0].set(Growth::Ended);
    r.video(&mut s, None, &mut Frames::default()).unwrap();
    s.growth[0].set(Growth::Growing);
    assert_eq!(r.video(&mut s, None, &mut Frames::default()), Err(Error::Growing { src: SourceId(0), what: "growth went back" }));
    let fixed = GSrc::full(2);
    let mut r = render(&tl, &fixed, 0..tl.end_playing()).unwrap();
    let mut f = fixed;
    f.growth[1].set(Growth::Growing);
    assert_eq!(r.sound(&mut f, &mut Pcm::default()), Err(Error::Growing { src: SourceId(1), what: "growth went back" }));
}

#[test]
fn livegrow_an_export_needs_the_end() {
    let tl = cut();
    let mut src = GSrc::new(2, TOTAL * SPT, Growth::Growing);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    assert_eq!(r.render_all(&mut src, &mut Frames::default(), None), Err(Error::Growing { src: SourceId(0), what: "an export needs the source's end" }));
    src.growth[0].set(Growth::Ended);
    src.growth[1].set(Growth::Ended);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    assert!(r.render_all(&mut src, &mut Frames::default(), None).is_ok(), "ended: an export runs");
}

#[test]
fn livegrow_reverse_and_kept_pitch_are_refused_on_a_growing_source() {
    let v = cut().set_reverse(0, 0, true).unwrap();
    let mut src = GSrc::new(2, TOTAL * SPT, Growth::Growing);
    let mut r = render(&v, &src, 0..v.end_playing()).unwrap();
    let mut f = Frames::default();
    let got = (0..40).map(|_| r.video(&mut src, None, &mut f)).find(|x| x.is_err());
    assert_eq!(got, Some(Err(Error::Growing { src: SourceId(0), what: "reverse" })));
    let a = cut().set_reverse(1, 0, true).unwrap();
    let mut r = render(&a, &src, 0..a.end_playing()).unwrap();
    assert_eq!(r.sound(&mut src, &mut Pcm::default()), Err(Error::Growing { src: SourceId(0), what: "reverse" }));
    let mut k = rated();
    k.tracks[1].clips[0].keep_pitch = true;
    let mut r = render(&k, &src, 0..k.end_playing()).unwrap();
    assert_eq!(r.sound(&mut src, &mut Pcm::default()), Err(Error::Growing { src: SourceId(0), what: "kept pitch" }));
}

#[test]
fn livegrow_a_track_that_ends_early_resolves_as_the_fixed_render() {
    // C5: the sound of source 0 is 300 samples (7.5 ticks) shorter than its picture; growing, it waits there until Ended,
    // then resolves by the fixed render's rule (here: the same outcome, frames and PCM)
    let tl = cut();
    let mut full = GSrc::full(2);
    full.sound_end[0] = 20 * SPT - 300;
    let r = render(&tl, &full, 0..tl.end_playing()).unwrap();
    let want = drive(&tl, &mut full, r, &[1], false).0;
    let mut src = GSrc::new(2, SPT, Growth::Growing);
    src.sound_end[0] = 20 * SPT - 300;
    let r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    let (got, _) = drive(&tl, &mut src, r, &[SPT], false);
    assert_eq!(got, want, "growing then ended = fixed");
}

#[test]
fn livegrow_the_stop_seam_during_a_wait() {
    // a render dropped while it waits, and a fresh one from the waiting tick: the frames of the uninterrupted render
    let tl = cut();
    let want = whole(&tl, 2);
    let mut src = GSrc::new(2, 12 * SPT, Growth::Growing);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    let mut f = Frames::default();
    let at = loop {
        match r.video(&mut src, None, &mut f).unwrap() {
            Video::Waiting { at } => break at,
            Video::Shown(_) => {}
            v => panic!("{v:?}"),
        }
    };
    drop(r);
    for a in &src.avail {
        a.set(TOTAL * SPT);
    }
    for g in &src.growth {
        g.set(Growth::Ended);
    }
    let mut r2 = render(&tl, &src, at..tl.end_playing()).unwrap();
    r2.render_video_all(&mut src, &mut f).unwrap();
    assert_eq!(f.0, want.frames, "the seam at tick {at} is invisible");
}

#[test]
fn livegrow_a_seek_into_the_tail_waits_or_is_refused() {
    let tl = cut();
    let mut src = GSrc::new(2, 5 * SPT, Growth::Growing);
    let mut r = render(&tl, &src, 30..tl.end_playing()).unwrap();
    assert!(matches!(r.video(&mut src, None, &mut Frames::default()), Ok(Video::Waiting { at: 30 })), "the keyframe is not buffered yet");
    src.growth[1].set(Growth::Ended);
    assert_eq!(r.video(&mut src, None, &mut Frames::default()), Err(Error::NoStream(SourceId(1), Kind::Video)), "ended: it never will be");
}

// ---- SR1432: the duration grows (`grow`) ----

/// One live clip of source 0 on a video and an audio track, its length the source's duration now.
fn live(d: i64) -> Timeline {
    let (mut tl, ids) = base(1);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(ids[0], 0, d, 0)];
    tl.tracks[1].clips = alloc::vec![Clip::new(ids[0], 0, d, 0)];
    tl
}

fn growing(d: i64) -> GSrc {
    let mut s = GSrc::new(1, d * SPT, Growth::Growing);
    s.follows = true;
    s
}

#[test]
fn livegrow_split_equivalence_while_the_duration_grows() {
    let mut full = GSrc::full(1);
    let tl = live(TOTAL);
    let r = render(&tl, &full, 0..tl.end_playing()).unwrap();
    let want = drive(&tl, &mut full, r, &[1], false).0;
    for inc in INCS {
        let tl = live(4);
        let mut src = growing(4);
        let r = render(&tl, &src, 0..tl.end_playing()).unwrap();
        let (got, waits) = drive(&tl, &mut src, r, inc, true);
        assert!(waits > 2, "{inc:?}: it grew in pieces");
        assert_eq!(got, want, "{inc:?}: a live clip fed in pieces = the whole file");
        // the seam: the tail continues the runs (no seek, merged audio), so no run opens that the whole render does not
        assert_eq!(src.opens, full.opens, "{inc:?}: runs opened (video, audio)");
    }
}

/// SR1433's find: a session's timeline declares the source at its BUFFERED length (not the whole); `grow` lengthens the
/// source with the clip, and the render still equals the whole file's.
#[test]
fn livegrow_the_source_length_grows_with_it() {
    let want = whole(&live(TOTAL), 1);
    let mut tl = live(4);
    tl.sources[0].duration = 4;
    let mut src = growing(4);
    let r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    let (got, waits) = drive(&tl, &mut src, r, &[40], true);
    assert!(waits > 2);
    assert_eq!(got, want, "a source declared at its buffered length grows with its clip");
}

#[test]
fn livegrow_the_live_clip_is_declared_not_inferred() {
    // C4: the same geometry on a Fixed source is no live clip: `grow` refuses and the render ends at its range
    let tl = live(4);
    let mut fixed = GSrc::new(1, 4 * SPT, Growth::Fixed);
    fixed.follows = true;
    let mut r = render(&tl, &fixed, 0..tl.end_playing()).unwrap();
    assert!(r.live.is_empty());
    assert_eq!(r.grow(&fixed, &fixed, SourceId(0), usize::MAX), Err(Error::Growing { src: SourceId(0), what: "not growing" }));
    let mut f = Frames::default();
    r.render_video_all(&mut fixed, &mut f).unwrap();
    assert_eq!(f.0.len(), 4);
}

/// The output of a live render after an optional `grow` attempt at its start (to prove a refused one changes nothing).
fn after(attempt: impl FnOnce(&mut Renderer<GSrc>, &mut GSrc) -> Result<bool, Error>) -> (Result<bool, Error>, Out) {
    let tl = live(4);
    let mut src = growing(4);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    let res = attempt(&mut r, &mut src);
    src.avail[0].set(4 * SPT); // the source as it was: only the renderer is under test
    for g in &src.growth {
        g.set(Growth::Ended);
    }
    let (out, _) = drive(&tl, &mut src, r, &[1], false);
    (res, out)
}

#[test]
fn livegrow_a_refused_grow_changes_nothing() {
    // C3: every refusal leaves the renderer exactly as it was: its render afterwards is byte-identical to no attempt
    let (_, want) = after(|_, _| Ok(false));
    let cases: [(&str, fn(&mut Renderer<GSrc>, &mut GSrc) -> Result<bool, Error>); 4] = [
        ("the duration shrank", |r, s| {
            s.avail[0].set(3 * SPT);
            r.grow(s, &*s, SourceId(0), usize::MAX)
        }),
        ("the steps cap", |r, s| {
            s.avail[0].set(20 * SPT);
            let n = r.steps().len();
            r.grow(s, &*s, SourceId(0), n + 1)
        }),
        ("not growing", |r, s| {
            s.growth[0].set(Growth::Ended);
            s.avail[0].set(8 * SPT);
            r.grow(s, &*s, SourceId(0), usize::MAX)
        }),
        ("no live clip", |r, s| r.grow(s, &*s, SourceId(7), usize::MAX)),
    ];
    for (what, f) in cases {
        let (res, out) = after(f);
        assert_eq!(res.map_err(|e| match e {
            Error::Growing { what, .. } => what,
            e => panic!("{e:?}"),
        }), Err(what));
        assert_eq!(out.frames, want.frames, "{what}: the render after the refusal");
        assert_eq!(out.pcm, want.pcm, "{what}: and its sound");
    }
    assert_eq!(after(|r, s| r.grow(s, &*s, SourceId(0), usize::MAX)).0, Ok(false), "nothing more arrived: a no-op");
}

#[test]
fn livegrow_a_changed_format_is_refused() {
    // C3: the source's facts against the ones the live clip was declared with (here the declared raster is made to differ)
    let tl = live(4);
    let src = growing(4);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    r.live[0].video = Some((8, 2));
    src.avail[0].set(8 * SPT);
    assert_eq!(r.grow(&src, &src, SourceId(0), usize::MAX), Err(Error::Growing { src: SourceId(0), what: "the format changed" }));
}

#[test]
fn livegrow_memory_of_a_long_session() {
    // C6: what an hour costs: one Step a video tick (25 fps) and, flat, ONE merged audio run
    let tl = live(4);
    let mut src = growing(4);
    let mut r = render(&tl, &src, 0..tl.end_playing()).unwrap();
    for d in 5..=TOTAL {
        src.avail[0].set(d * SPT);
        assert_eq!(r.grow(&src, &src, SourceId(0), usize::MAX), Ok(true));
    }
    let _ = &mut src;
    assert_eq!(r.sound.runs.len(), 1, "flat sound merges into one run");
    assert_eq!(r.steps().iter().filter(|s| s.kind == Kind::Audio).count(), 1);
    let step = core::mem::size_of::<schedule::Step>();
    std::println!("[livegrow] size_of::<Step>() = {step} bytes; an hour at 25 fps = {} steps = {} bytes; audio runs: 1 ({} bytes + its layers)", 25 * 3600, 25 * 3600 * step, core::mem::size_of::<schedule::AudioRun>());
}
