// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! LIVEGROW (LEDGER SR1433): the renderer over a MediaSource session as it grows. A test-only `render::Source` reads the
//! feed's buffered frames (one fragmented MP4, appended a fragment at a time through the journal records): the source
//! answers `Growing` until endOfStream, the renderer waits at the buffered end, `grow` extends the live clip after each
//! append, and every frame plays once, in order, across the stall. No change to the Player, `media_source.rs` or
//! `fragment.rs`: the Player's own path (MediaWaiting on the bus, the gap rule) is PLAYERFACE's, owed.

use std::cell::RefCell;
use std::rc::Rc;

use gneiss_pal::dsp::demux::build::{self, Mp4Options};
use gneiss_pal::dsp::demux::fragment::Op;
use gneiss_pal::dsp::video::{decoder_for, Frame, TestPattern, VideoDecoder};
use stria::media_source::MediaSourceFeed;
use timeline_core::render::{
    AudioRun, Budget, Error, Facts, FrameSink, Growth, Options, Picture, Renderer, Source, Video, VideoFacts, VideoRun,
};
use timeline_core::{Clip, Kind, SourceId, SourceIndex, Timeline};

const TICK_NS: i64 = 40_000_000; // 25 fps

fn fmp4_segments(file: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut p = 0;
    let mut init = Vec::new();
    let mut media: Vec<Vec<u8>> = Vec::new();
    while p + 8 <= file.len() {
        let size = u32::from_be_bytes([file[p], file[p + 1], file[p + 2], file[p + 3]]) as usize;
        let bx = &file[p..p + size];
        match &file[p + 4..p + 8] {
            b"ftyp" | b"moov" => init.extend_from_slice(bx),
            b"moof" => media.push(bx.to_vec()),
            b"mdat" => media.last_mut().expect("moof before mdat").extend_from_slice(bx),
            _ => {}
        }
        p += size;
    }
    (init, media)
}

fn record(op: Op) -> Vec<u8> {
    let mut b = Vec::new();
    op.encode(&mut b);
    b
}

type Feed = Rc<RefCell<MediaSourceFeed>>;

/// The buffered end of the feed in ns (0 before any media segment).
fn buffered_end(f: &MediaSourceFeed) -> i64 {
    f.model.buffered().last().map_or(0, |r| r.1)
}

#[derive(Clone)]
struct Pic(Rc<Frame>);

impl Picture for Pic {
    fn pts_ns(&self) -> i64 {
        self.0.pts_ns
    }
    fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }
    fn bytes(&self) -> usize {
        self.0.width as usize * self.0.height as usize * 4
    }
    fn rgba_into(&self, out: &mut [u8]) {
        out.copy_from_slice(&self.0.to_rgba());
    }
}

/// One run: the video track's samples from index `next` (decode order), read from the feed's CURRENT buffer on every
/// pull, so a run that ran dry continues once the feed grew. `Ok(None)` at the buffered end (the renderer reads it as
/// "not yet" while the source grows, the end once it ended).
struct Run {
    feed: Feed,
    next: usize,
    dec: Box<dyn VideoDecoder>,
    pulls: Rc<RefCell<Vec<i64>>>,
}

impl VideoRun for Run {
    type Pic = Pic;
    fn pull(&mut self) -> Result<Option<Pic>, Error> {
        loop {
            let d = self.feed.borrow().demuxer().expect("ready");
            let ti = d.track_index(d.video_track().expect("video").id).unwrap();
            let Some(s) = d.track_samples(ti).nth(self.next).copied() else { return Ok(None) };
            self.next += 1;
            if let Some(f) = self.dec.decode(&d.packet_at(&s)).map_err(|e| Error::Decode(e.to_string()))? {
                self.pulls.borrow_mut().push(f.pts_ns);
                return Ok(Some(Pic(Rc::new(f))));
            }
        }
    }
    fn track_size(&self) -> (u32, u32) {
        (160, 120)
    }
    fn origin_ns(&self) -> i64 {
        0
    }
}

struct NoAudio;

impl AudioRun for NoAudio {
    fn rate(&self) -> u32 {
        48_000
    }
    fn origin_ns(&self) -> i64 {
        0
    }
    fn channels(&self) -> u16 {
        2
    }
    fn read(&mut self, _: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        Ok(None)
    }
}

/// The session as a render source: one source (id 0), its length the buffered end, `Growing` until endOfStream.
struct Session {
    feed: Feed,
    pulls: Rc<RefCell<Vec<i64>>>,
}

impl SourceIndex for Session {
    fn duration(&self, _: SourceId) -> Option<i64> {
        let f = self.feed.borrow();
        let end = if f.ended() { f.duration_ns() as i64 } else { buffered_end(&f) };
        Some(end / TICK_NS)
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        let f = self.feed.borrow();
        if !f.ended() && t_ns >= buffered_end(&f) {
            return None; // not buffered yet: the renderer holds it pending
        }
        let d = f.demuxer()?;
        let ti = d.track_index(d.video_track()?.id)?;
        d.keyframe_before(ti, t_ns).map(|k| k.1)
    }
}

impl Source for Session {
    type V = Run;
    type A = NoAudio;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        Some(Facts { video: Some(VideoFacts { w: 160, h: 120, origin_ns: 0, pic_bytes: 160 * 120 * 4 }), audio: None, seq: None })
    }
    fn open_video(&mut self, _: SourceId, key_ns: i64, _: bool) -> Result<Run, Error> {
        let d = self.feed.borrow().demuxer().expect("ready");
        let t = d.video_track().expect("video").clone();
        let ti = d.track_index(t.id).unwrap();
        let next = d.track_samples(ti).position(|s| s.keyframe && t.to_ns(s.pts) == key_ns).expect("the keyframe the index named");
        let dec = decoder_for(&t).map_err(|e| Error::Decode(e.to_string()))?;
        Ok(Run { feed: self.feed.clone(), next, dec, pulls: self.pulls.clone() })
    }
    fn open_audio(&mut self, id: SourceId, _: i64, _: u16) -> Result<NoAudio, Error> {
        Err(Error::NoStream(id, Kind::Audio))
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
    fn growth(&self, _: SourceId) -> Growth {
        if self.feed.borrow().ended() { Growth::Ended } else { Growth::Growing }
    }
}

#[derive(Default)]
struct Shown(Vec<(i64, u32)>);

impl FrameSink for Shown {
    fn present(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push((out_t, TestPattern::read_counter(rgba, w, h).expect("counter legible")));
    }
}

/// Rule (LIVEGROW, MSE): a render of a MediaSource session that is still being appended holds at the buffered end
/// (`Waiting` at the first step not yet buffered, nothing shown twice, nothing pulled twice), resumes after the next
/// append and `grow`, and ends after endOfStream: the 2 s stream's 50 frames, each once, in order, across the stall.
#[test]
fn livegrow_a_media_source_session_renders_while_it_grows() {
    let file = build::mp4(&[build::test_pattern_track(1, 160, 120, 25, 50, 25)], &Mp4Options { fragment: 25, ..Default::default() });
    let (init, media) = fmp4_segments(&file);
    assert_eq!(media.len(), 2);
    let feed: Feed = Rc::new(RefCell::new(MediaSourceFeed::new()));
    {
        let mut f = feed.borrow_mut();
        f.push_records(&record(Op::AddSourceBuffer { mime: "video/mp4; codecs=\"utp1\"".into() }));
        f.push_records(&record(Op::Append { sb: 0, bytes: init }));
        f.push_records(&record(Op::Append { sb: 0, bytes: media[0].clone() }));
        assert!(f.ready());
    }
    let mut src = Session { feed: feed.clone(), pulls: Rc::new(RefCell::new(Vec::new())) };
    let mut tl = Timeline::new(25);
    let id = tl.add_source("live", src.duration(SourceId(0)).unwrap());
    assert_eq!(src.duration(id), Some(25), "one fragment buffered");
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(id, 0, 25, 0)];
    let mut r = Renderer::new(&tl, 0..tl.end_playing(), &src, &src, Budget::UNBOUNDED, Options::default()).unwrap();

    let mut shown = Shown::default();
    let mut waits = Vec::new();
    let mut appended = 1;
    loop {
        match r.video(&mut src, None, &mut shown).unwrap() {
            Video::Shown(_) | Video::Skipped(_) => {}
            Video::End => break,
            Video::Waiting { at } => {
                waits.push(at);
                assert!(waits.len() < 10, "no progress: {waits:?}");
                // a retry with nothing new waits again at the same step, shows nothing and pulls nothing
                let (n, p) = (shown.0.len(), src.pulls.borrow().len());
                assert_eq!(r.video(&mut src, None, &mut shown).unwrap(), Video::Waiting { at });
                assert_eq!((shown.0.len(), src.pulls.borrow().len()), (n, p));
                let mut f = feed.borrow_mut();
                if appended < media.len() {
                    f.push_records(&record(Op::Append { sb: 0, bytes: media[appended].clone() }));
                    appended += 1;
                    drop(f);
                    assert!(r.grow(&src, &src, id, usize::MAX).unwrap(), "the live clip grew");
                } else {
                    f.push_records(&record(Op::EndOfStream { error: 0 }));
                }
            }
            Video::NotDue => unreachable!("no clock"),
        }
    }
    assert_eq!(waits, vec![25, 50], "held at each buffered end");
    let counters: Vec<u32> = shown.0.iter().map(|s| s.1).collect();
    assert_eq!(counters, (0..50).collect::<Vec<u32>>(), "every frame once, in order, across the stall");
    assert_eq!(shown.0.iter().map(|s| s.0).collect::<Vec<i64>>(), (0..50).collect::<Vec<i64>>());
    let pulls = src.pulls.borrow();
    assert_eq!(*pulls, (0..50).map(|t| t * TICK_NS).collect::<Vec<i64>>(), "each frame decoded once");
}
