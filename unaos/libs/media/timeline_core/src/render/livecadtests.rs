// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LIVEGROW-CADENCE (LEDGER SR1480): a growing source under SOURCE cadence on an ns timeline (web video on the Player). The
//! source's data arrives as ranges per track (video, audio); `buffered` answers the SOURCE's stretch (their minimum);
//! the picture times are the pictures that have arrived. Fed in pieces (every picture boundary, mid-picture, around an
//! audio chunk), with windows and keep-backs, the render equals the whole render byte for byte (SPLIT EQUIVALENCE); a gap
//! waits (HTML's stall) and resumes; a source that ends at a gap plays it through; picture and sound park together; a
//! seek into an unbuffered stretch waits at once; a lying frontier stays bounded.

extern crate std;

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use super::*;
use crate::{Clip, Timebase};

const MS: i64 = 1_000_000;

fn px(i: i64) -> [u8; 4] {
    [7, (i & 255) as u8, (i >> 8) as u8, 255]
}

fn smp(i: i64, c: usize) -> f32 {
    ((i % 997 + 3 * c as i64) as f32 + 0.25) / 32768.0
}

/// Variable-rate pictures: steps of 40, 20, 60, 33 and 47 ms.
fn vfr(n: usize) -> Vec<i64> {
    let steps = [40, 20, 60, 33, 47];
    let mut t = 0;
    (0..n)
        .map(|k| {
            let p = t;
            t += steps[k % steps.len()] * MS;
            p
        })
        .collect()
}

type Ranges = Rc<RefCell<Vec<(i64, i64)>>>;

fn inside(r: &[(i64, i64)], t: i64) -> Option<(i64, i64)> {
    r.iter().copied().find(|&(a, b)| a <= t && t < b)
}

#[derive(Clone)]
struct LPic {
    i: i64,
    pts: i64,
}

impl Picture for LPic {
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
            c.copy_from_slice(&px(self.i));
        }
    }
}

/// The SOURCE's buffered stretch at `t`: where every track has arrived (the minimum, taken here once: the contract).
fn both(v: &Ranges, a: &Ranges, t: i64) -> Option<i64> {
    Some(inside(&v.borrow(), t)?.1.min(inside(&a.borrow(), t)?.1))
}

/// A video run: the arrived pictures in order; a growing source waits at its SOURCE's buffered end (Ok(None): not yet),
/// a finished one skips the pictures that never arrived (its hole).
struct LRun {
    next: usize,
    pics: Rc<Vec<i64>>,
    have: Ranges,
    other: Ranges,
    growth: Rc<Cell<Growth>>,
    log: Rc<RefCell<Vec<i64>>>,
}

impl VideoRun for LRun {
    type Pic = LPic;
    fn pull(&mut self) -> Result<Option<LPic>, Error> {
        loop {
            let Some(&p) = self.pics.get(self.next) else { return Ok(None) };
            let ok = if self.growth.get() == Growth::Growing { both(&self.have, &self.other, p).is_some() } else { inside(&self.have.borrow(), p).is_some() };
            if ok {
                self.log.borrow_mut().push(self.next as i64);
                self.next += 1;
                return Ok(Some(LPic { i: self.next as i64 - 1, pts: p }));
            }
            if self.growth.get() == Growth::Growing {
                return Ok(None);
            }
            self.next += 1; // never arrived: a hole
        }
    }
    fn track_size(&self) -> (u32, u32) {
        (4, 2)
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

/// An audio run at 1000 Hz: the arrived samples; a growing source waits at its buffered end; a finished one jumps over a
/// hole (a later pts: silence by the renderer's rule).
struct LAud {
    next: i64,
    end: i64,
    have: Ranges,
    other: Ranges,
    growth: Rc<Cell<Growth>>,
}

impl AudioRun for LAud {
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
        if self.next >= self.end {
            return Ok(None);
        }
        let growing = self.growth.get() == Growth::Growing;
        let at = if growing { both(&self.have, &self.other, self.next * MS) } else { inside(&self.have.borrow(), self.next * MS).map(|r| r.1) };
        let have = self.have.borrow();
        let lim = match at {
            Some(b) => (b / MS).min(self.end),
            None if self.growth.get() == Growth::Growing => return Ok(None),
            None => match have.iter().map(|r| r.0).filter(|&a| a > self.next * MS).min() {
                Some(a) => {
                    self.next = (a + MS - 1) / MS;
                    return Ok(Some((Some(self.next * MS), 0)));
                }
                None => return Ok(None),
            },
        };
        let k = ((out.len() / 2) as i64).min(64).min(lim - self.next).max(0) as usize;
        for f in 0..k {
            for c in 0..2 {
                out[f * 2 + c] = smp(self.next + f as i64, c);
            }
        }
        let pts = self.next * MS;
        self.next += k as i64;
        Ok(Some((Some(pts), k)))
    }
}

/// How `buffered` answers (the hostile frontiers).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Front {
    Honest,
    /// None every other ask.
    Flaps,
    /// A frontier just past `at` (it shrinks, never reaching what arrived).
    Shrinks,
    /// Everything (i64::MAX), whatever arrived.
    Max,
}

struct LSrc {
    pics: Rc<Vec<i64>>,
    total: i64,
    video: Ranges,
    audio: Ranges,
    growth: Rc<Cell<Growth>>,
    follows: bool,
    front: Front,
    asked: Cell<u64>,
    log: Rc<RefCell<Vec<i64>>>,
    opens: (usize, usize),
}

impl LSrc {
    fn new(n: usize) -> LSrc {
        let pics = vfr(n);
        let total = pics[n - 1] + 40 * MS;
        LSrc { pics: Rc::new(pics), total, video: Rc::new(RefCell::new(alloc::vec![(0, total)])), audio: Rc::new(RefCell::new(alloc::vec![(0, total)])), growth: Rc::new(Cell::new(Growth::Fixed)), follows: false, front: Front::Honest, asked: Cell::new(0), log: Rc::new(RefCell::new(Vec::new())), opens: (0, 0) }
    }
    /// Growing from nothing: both tracks have arrived up to `upto`.
    fn growing(n: usize, upto: i64) -> LSrc {
        let s = LSrc::new(n);
        *s.video.borrow_mut() = alloc::vec![(0, upto)];
        *s.audio.borrow_mut() = alloc::vec![(0, upto)];
        s.growth.set(Growth::Growing);
        LSrc { follows: true, ..s }
    }
    fn arrived(&self) -> i64 {
        let e = |r: &Ranges| r.borrow().iter().map(|x| x.1).max().unwrap_or(0);
        e(&self.video).min(e(&self.audio)).min(self.total)
    }
}

impl SourceIndex for LSrc {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(if self.follows { self.arrived() } else { self.total })
    }
    fn keyframe_ns(&self, _: SourceId, kind: Kind, t_ns: i64) -> Option<i64> {
        match kind {
            Kind::Video => {
                let have = self.video.borrow();
                let keys: Vec<i64> = self.pics.iter().copied().step_by(5).filter(|&p| inside(&have, p).is_some()).collect();
                keys.iter().copied().filter(|&p| p <= t_ns.max(0)).max().or(keys.first().copied())
            }
            Kind::Audio => Some(t_ns.max(0) / MS * MS),
        }
    }
    fn picture_times(&self, _: SourceId, from: i64, to: i64) -> Option<Vec<i64>> {
        let have = self.video.borrow();
        Some(self.pics.iter().copied().filter(|&p| p >= from && p < to && inside(&have, p).is_some()).collect())
    }
    fn buffered(&self, _: SourceId, at: i64) -> Option<i64> {
        let n = self.asked.get();
        self.asked.set(n + 1);
        let honest = || both(&self.video, &self.audio, at);
        match self.front {
            Front::Honest => honest(),
            Front::Flaps => if n % 2 == 0 { None } else { honest() },
            Front::Shrinks => honest().map(|e| e.min(at + 1)),
            Front::Max => Some(i64::MAX),
        }
    }
}

impl Source for LSrc {
    type V = LRun;
    type A = LAud;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts { video: Some(VideoFacts { w: 4, h: 2, origin_ns: 0, pic_bytes: 32 }), audio: Some(AudioFacts { rate: 1000, channels: 2, origin_ns: 0, preroll: 0 }), seq: None })
    }
    fn open_video(&mut self, _: SourceId, key_ns: i64, _: bool) -> Result<LRun, Error> {
        self.opens.0 += 1;
        let next = self.pics.partition_point(|&p| p < key_ns);
        Ok(LRun { next, pics: self.pics.clone(), have: self.video.clone(), other: self.audio.clone(), growth: self.growth.clone(), log: self.log.clone() })
    }
    fn open_audio(&mut self, _: SourceId, key_ns: i64, _: u16) -> Result<LAud, Error> {
        self.opens.1 += 1;
        Ok(LAud { next: key_ns / MS, end: self.total / MS, have: self.audio.clone(), other: self.video.clone(), growth: self.growth.clone() })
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
    fn growth(&self, _: SourceId) -> Growth {
        self.growth.get()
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

#[derive(Debug, PartialEq)]
struct Out {
    frames: Vec<(i64, Vec<u8>)>,
    pcm: Vec<i16>,
    video: Result<(), Error>,
    sound: Result<(), Error>,
}

/// One video clip and one audio clip of the source over `0..len` on an ns timeline.
fn timeline(len: i64) -> (Timeline, SourceId) {
    let mut tl = Timeline::new(25);
    tl.tb = Timebase::NANOS;
    let id = tl.add_source("live", len);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = alloc::vec![Clip::new(id, 0, len, 0)];
    tl.tracks[1].clips = alloc::vec![Clip::new(id, 0, len, 0)];
    (tl, id)
}

fn opts(window: Option<i64>, keep_back: Option<i64>) -> Options {
    Options { cadence: Cadence::Source, window, keep_back, ..Options::default() }
}

/// The whole render of the finished source (`Fixed`, every arrived range as it is now).
fn whole(src: &mut LSrc) -> Out {
    let len = src.duration(SourceId(0)).unwrap();
    let (tl, _) = timeline(len);
    let mut r = Renderer::new(&tl, 0..len, &*src, &*src, Budget::UNBOUNDED, opts(None, None)).unwrap();
    let (mut f, mut p) = (Frames::default(), Pcm::default());
    let v = loop {
        match r.video(src, None, &mut f) {
            Ok(Video::End) => break Ok(()),
            Ok(_) => {}
            Err(e) => break Err(e),
        }
    };
    let a = loop {
        match r.sound(src, &mut p) {
            Ok(Sound::End) => break Ok(()),
            Ok(_) => {}
            Err(e) => break Err(e),
        }
    };
    Out { frames: f.0, pcm: p.0, video: v, sound: a }
}

/// What a live drive saw at each wait: the park the video named, the frames and PCM frames delivered, the provisional step,
/// whether it was held; and the step list held at the end.
#[derive(Debug, Default)]
struct Waits(Vec<(i64, usize, usize, Option<i64>, bool)>, Vec<Step>);

/// Drive a live render from `upto` arrived: video and sound alternately; when neither moves and one waits, `feed` grows the
/// arrived ranges (or ends the source) and `grow` is called; the waits recorded.
fn live(src: &mut LSrc, upto: i64, o: Options, feed: &mut dyn FnMut(&mut LSrc) -> bool) -> (Out, Waits) {
    let (tl, id) = timeline(upto);
    let mut r = Renderer::new(&tl, 0..upto, &*src, &*src, Budget::UNBOUNDED, o).unwrap();
    let (mut f, mut p) = (Frames::default(), Pcm::default());
    let (mut vend, mut send): (Option<Result<(), Error>>, Option<Result<(), Error>>) = (None, None);
    let mut waits = Waits::default();
    let mut guard = 0;
    while vend.is_none() || send.is_none() {
        guard += 1;
        assert!(guard < 50_000, "no progress"); // a real session here takes a few thousand turns
        let (mut moved, mut waiting, mut park) = (false, false, None);
        if vend.is_none() {
            match r.video(src, None, &mut f) {
                Ok(Video::Shown(_)) | Ok(Video::Skipped(_)) => moved = true,
                Ok(Video::End) => vend = Some(Ok(())),
                Ok(Video::Waiting { at }) => {
                    waiting = true;
                    park = Some(at);
                }
                Ok(Video::NotDue) => unreachable!(),
                Err(e) => vend = Some(Err(e)),
            }
        }
        if send.is_none() {
            match r.sound(src, &mut p) {
                Ok(Sound::Wrote(_)) => moved = true,
                Ok(Sound::End) => send = Some(Ok(())),
                Ok(Sound::Waiting { .. }) => waiting = true,
                Ok(Sound::Full) => unreachable!(),
                Err(e) => send = Some(Err(e)),
            }
        }
        if !moved && waiting {
            let prov = r.provisional();
            let held = prov.is_none_or(|o| r.steps().iter().any(|s| s.kind == Kind::Video && s.out_t == o));
            waits.0.push((park.unwrap_or(-1), f.0.len(), p.0.len() / 2, prov, held));
            // the face's order: what arrived is grown in while the source grows; then the end of stream
            let more = feed(src);
            match r.grow(&*src, &*src, id, usize::MAX) {
                Ok(_) => {}
                Err(Error::Growing { what: "not growing", .. }) => {}
                Err(e) => panic!("grow: {e:?}"),
            }
            if !more {
                src.growth.set(Growth::Ended);
            }
        }
    }
    waits.1 = r.steps().to_vec();
    (Out { frames: f.0, pcm: p.0, video: vend.unwrap(), sound: send.unwrap() }, waits)
}

/// The whole render's step list (the finished source).
fn whole_steps(src: &LSrc) -> Vec<Step> {
    let len = src.duration(SourceId(0)).unwrap();
    let (tl, _) = timeline(len);
    Renderer::new(&tl, 0..len, src, src, Budget::UNBOUNDED, opts(None, None)).unwrap().steps().to_vec()
}

/// A feed that adds `step` ns to both tracks' arrived end, ending at the source's end.
fn by(step: i64) -> impl FnMut(&mut LSrc) -> bool {
    move |s: &mut LSrc| {
        let a = (s.arrived() + step).min(s.total);
        *s.video.borrow_mut() = alloc::vec![(0, a)];
        *s.audio.borrow_mut() = alloc::vec![(0, a)];
        a < s.total
    }
}

/// A feed that adds the next picture each time (every picture boundary).
fn by_picture() -> impl FnMut(&mut LSrc) -> bool {
    move |s: &mut LSrc| {
        let a = s.arrived();
        let next = s.pics.iter().copied().find(|&p| p > a).unwrap_or(s.total);
        *s.video.borrow_mut() = alloc::vec![(0, next)];
        *s.audio.borrow_mut() = alloc::vec![(0, next)];
        next < s.total
    }
}

const N: usize = 100;

/// Rule (SR1480, the proof): fed at every picture boundary, mid-picture (17 ms), around an audio chunk (CHUNK ms +- 1) and
/// in 1 ms pieces, under windows of 1 step / 7 steps / 1 s / whole and keep-backs of none / 0 / 1 s, a live session equals
/// the whole render of the finished source byte for byte: every picture shown once, in order, the sound sample for
/// sample; the provisional step is held at every wait (never trimmed, C1).
#[test]
fn livecadence_split_equivalence() {
    let want = whole(&mut LSrc::new(N));
    assert!(want.video.is_ok() && want.sound.is_ok());
    let chunk = CHUNK as i64 * MS;
    let feeds: [(&str, i64); 4] = [("picture", 0), ("17 ms", 17 * MS), ("chunk - 1", chunk - MS), ("chunk + 1", chunk + MS)];
    for (name, step) in feeds {
        for w in [Some(1), Some(280 * MS), Some(1_000 * MS), None] {
            for kb in [None, Some(0), Some(1_000 * MS)] {
                let mut src = LSrc::growing(N, 45 * MS);
                let (got, waits) = if step == 0 { live(&mut src, 45 * MS, opts(w, kb), &mut by_picture()) } else { live(&mut src, 45 * MS, opts(w, kb), &mut by(step)) };
                assert!(got == want, "{name} window {w:?} keep_back {kb:?}: {}", diff(&got, &want));
                assert!(waits.0.len() > 2, "{name}: it waited");
                assert!(waits.0.iter().all(|x| x.4), "{name} {w:?} {kb:?}: the provisional step held at every wait (C1)");
                if w.is_none() && kb.is_none() {
                    let ws = whole_steps(&LSrc::new(N));
                    let i = waits.1.iter().zip(&ws).position(|(x, y)| x != y);
                    let heads = |v: &[Step]| v.iter().filter(|x| x.kind == Kind::Audio).map(|x| (x.out_t, x.len, x.src_t, x.seek)).collect::<Vec<_>>();
                    assert!(waits.1 == ws, "{name}: the step list is the whole build's: {} vs {} steps, first differing {i:?}: {:?} vs {:?}; audio headers {:?} vs {:?}", waits.1.len(), ws.len(), i.map(|i| waits.1[i]), i.map(|i| ws[i]), heads(&waits.1), heads(&ws));
                }
            }
        }
    }
}

/// Rule (C3): picture and sound park TOGETHER, whichever track arrived further: at each wait no frame was shown and no
/// sample delivered past the park; the session ends equal to the whole render.
#[test]
fn livecadence_picture_and_sound_park_together() {
    let want = whole(&mut LSrc::new(N));
    for audio_ahead in [true, false] {
        let mut src = LSrc::growing(N, 45 * MS);
        let mut feed = move |s: &mut LSrc| {
            let a = s.arrived();
            let (lead, lag) = ((a + 300 * MS).min(s.total), (a + 60 * MS).min(s.total));
            let (v, au) = if audio_ahead { (lag, lead) } else { (lead, lag) };
            *s.video.borrow_mut() = alloc::vec![(0, v)];
            *s.audio.borrow_mut() = alloc::vec![(0, au)];
            v.min(au) < s.total
        };
        let (got, waits) = live(&mut src, 45 * MS, opts(Some(280 * MS), None), &mut feed);
        assert!(got == want, "audio ahead {audio_ahead}: {}", diff(&got, &want));
        for &(park, frames, samples, _, _) in &waits.0 {
            if park < 0 {
                continue;
            }
            let shown: Vec<i64> = want.frames.iter().take(frames).map(|f| f.0).collect();
            assert!(shown.iter().all(|&t| t < park), "audio ahead {audio_ahead}: a frame at or past the park {park}");
            assert!(samples as i64 <= park / MS + 1, "audio ahead {audio_ahead}: {samples} samples past the park {park}");
        }
    }
}

/// The source with a hole `a..b` (both tracks) that has arrived everywhere else.
fn holed(a: i64, b: i64) -> LSrc {
    let s = LSrc::new(N);
    *s.video.borrow_mut() = alloc::vec![(0, a), (b, s.total)];
    *s.audio.borrow_mut() = alloc::vec![(0, a), (b, s.total)];
    s
}

/// Rule (the gap, C4): a growing source with a gap shows the picture before it, then WAITS at the gap (the park, no
/// sound past it); when the gap arrives it resumes and equals the whole render; a source that turns Ended while parked AT
/// the gap plays it through (the picture held, silence) and equals the render of the finished source with that hole.
#[test]
fn livecadence_a_gap_waits_then_fills_or_ends() {
    let (a, b) = (500 * MS, 700 * MS);
    let want = whole(&mut LSrc::new(N));
    let with_hole = whole(&mut holed(a, b));
    for ends in [false, true] {
        let mut src = holed(a, b);
        src.growth.set(Growth::Growing);
        let total = src.total;
        let mut fed = false;
        let mut feed = move |s: &mut LSrc| {
            if ends || fed {
                return false; // Ended (at the gap)
            }
            fed = true;
            *s.video.borrow_mut() = alloc::vec![(0, total)];
            *s.audio.borrow_mut() = alloc::vec![(0, total)];
            true
        };
        let (got, waits) = live(&mut src, total, opts(Some(280 * MS), None), &mut feed);
        let first = waits.0.first().copied().expect("it waited at the gap");
        assert!(first.0 <= a && first.0 > a - 100 * MS, "parked at the gap's start: {}", first.0);
        assert!(first.2 as i64 <= a / MS, "no sound past the gap");
        assert_eq!(got, if ends { with_hole.clone_out() } else { want.clone_out() }, "ends at the gap {ends}");
    }
}

/// Where two outputs first differ (for a readable failure).
fn diff(a: &Out, b: &Out) -> std::string::String {
    let fr = a.frames.iter().zip(&b.frames).position(|(x, y)| x != y);
    let pc = a.pcm.iter().zip(&b.pcm).position(|(x, y)| x != y);
    std::format!(
        "frames {} vs {} (first differing {:?}: {:?} vs {:?}); pcm {} vs {} (first differing sample {:?}); video {:?} vs {:?}; sound {:?} vs {:?}",
        a.frames.len(), b.frames.len(), fr, fr.map(|i| (a.frames[i].0, a.frames[i].1[1])), fr.map(|i| (b.frames[i].0, b.frames[i].1[1])),
        a.pcm.len(), b.pcm.len(), pc, a.video, b.video, a.sound, b.sound
    )
}

impl Out {
    fn clone_out(&self) -> Out {
        Out { frames: self.frames.clone(), pcm: self.pcm.clone(), video: self.video.clone(), sound: self.sound.clone() }
    }
}

/// Rule (C6, a seek is a new renderer): opened at a time inside an unbuffered stretch of a growing source, it waits at
/// once; opened in a later buffered range, it plays (the earlier gap does not matter).
#[test]
fn livecadence_a_seek_into_an_unbuffered_stretch_waits_at_once() {
    let (a, b) = (500 * MS, 700 * MS);
    let mut src = holed(a, b);
    src.growth.set(Growth::Growing);
    let (tl, _) = timeline(src.total);
    let mut r = Renderer::new(&tl, 600 * MS..src.total, &src, &src, Budget::UNBOUNDED, opts(Some(280 * MS), None)).unwrap();
    let mut f = Frames::default();
    assert!(matches!(r.video(&mut src, None, &mut f).unwrap(), Video::Waiting { .. } | Video::Shown(_)));
    let first = r.video(&mut src, None, &mut f).unwrap();
    assert!(matches!(first, Video::Waiting { .. }), "inside the gap: waits ({first:?})");
    let mut r = Renderer::new(&tl, 800 * MS..src.total, &src, &src, Budget::UNBOUNDED, opts(Some(280 * MS), None)).unwrap();
    let mut f = Frames::default();
    assert!(matches!(r.video(&mut src, None, &mut f).unwrap(), Video::Shown(_)), "a later buffered range plays");
}

/// Rule (C5): under source cadence a refused or no-op grow leaves the renderer exactly as it was: the session after it
/// equals the session without it.
#[test]
fn livecadence_a_refused_or_noop_grow_changes_nothing() {
    let want = whole(&mut LSrc::new(N));
    for attempt in ["noop", "shrank"] {
        let mut src = LSrc::growing(N, 200 * MS);
        let (tl, id) = timeline(200 * MS);
        let mut r = Renderer::new(&tl, 0..200 * MS, &src, &src, Budget::UNBOUNDED, opts(Some(280 * MS), None)).unwrap();
        let before = r.steps().to_vec();
        match attempt {
            "noop" => assert_eq!(r.grow(&src, &src, id, usize::MAX), Ok(false)),
            _ => {
                *src.video.borrow_mut() = alloc::vec![(0, 100 * MS)];
                assert_eq!(r.grow(&src, &src, id, usize::MAX), Err(Error::Growing { src: id, what: "the duration shrank" }));
                *src.video.borrow_mut() = alloc::vec![(0, 200 * MS)];
            }
        }
        assert_eq!(r.steps(), &before[..], "{attempt}: the held steps");
        drop(r);
        let (got, _) = live(&mut src, 200 * MS, opts(Some(280 * MS), None), &mut by(100 * MS));
        assert!(got == want, "{attempt}: {}", diff(&got, &want));
    }
}

/// Rule (hostile frontiers): a frontier that flaps, shrinks below what arrived, or claims everything is bounded (no panic,
/// no loop) and, once the source ends, the session equals the whole render.
#[test]
fn livecadence_a_lying_frontier_is_bounded() {
    let want = whole(&mut LSrc::new(N));
    for front in [Front::Flaps, Front::Shrinks, Front::Max] {
        let mut src = LSrc::growing(N, 45 * MS);
        src.front = front;
        let (got, _) = live(&mut src, 45 * MS, opts(Some(280 * MS), None), &mut by(100 * MS));
        assert!(got == want, "{front:?}: {}", diff(&got, &want));
    }
}

#[allow(dead_code)]
fn unused(s: &LSrc) -> u64 {
    s.asked.get() + s.opens.0 as u64 + s.log.borrow().len() as u64
}

/// Rule (C3, a gap inside the range): one track has a gap while the other has arrived past it (the picture's gap with the
/// sound there, and the sound's gap with the picture there). The source's frontier is their minimum, so BOTH park at the
/// gap's start: no frame and no sample past it; when the gap arrives the session equals the whole render.
#[test]
fn livecadence_a_gap_in_one_track_parks_both() {
    let (a, b) = (500 * MS, 700 * MS);
    let want = whole(&mut LSrc::new(N));
    for picture_gap in [true, false] {
        let src = LSrc::new(N);
        let total = src.total;
        let (gappy, full) = if picture_gap { (&src.video, &src.audio) } else { (&src.audio, &src.video) };
        *gappy.borrow_mut() = alloc::vec![(0, a), (b, total)];
        *full.borrow_mut() = alloc::vec![(0, total)];
        src.growth.set(Growth::Growing);
        let mut src = src;
        let mut fed = false;
        let mut feed = move |s: &mut LSrc| {
            if fed {
                return false;
            }
            fed = true;
            *s.video.borrow_mut() = alloc::vec![(0, total)];
            *s.audio.borrow_mut() = alloc::vec![(0, total)];
            true
        };
        let (got, waits) = live(&mut src, total, opts(Some(280 * MS), None), &mut feed);
        let first = waits.0.first().copied().expect("it waited at the gap");
        assert!(first.0 <= a, "picture gap {picture_gap}: parked at the gap's start ({})", first.0);
        assert!(first.2 as i64 <= a / MS, "picture gap {picture_gap}: {} samples, past the gap at {}", first.2, a / MS);
        assert!(got == want, "picture gap {picture_gap}: {}", diff(&got, &want));
    }
}
