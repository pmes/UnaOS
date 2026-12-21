// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! RENDERGUARD (LEDGER SR1400): a source that lies. Each test drives the ONE renderer over one reel whose facts,
//! pictures, title card, sequence file, planes or audio read states a size or a count it does not hold. Written FIRST,
//! against c14639468: 8 of them panicked inside the core and 9 were admitted silently (evidence renderguard/).
//! Debug build: overflow checks are on; "no panic" is each test ending in `Ok` or the named `Err` it pins.

use alloc::vec::Vec;

use super::guard::{self, Dims, ALLOC_CAP};
use super::*;
use crate::{Clip, SizePolicy};

const TICK_NS: i64 = 40_000_000;
const ID: SourceId = SourceId(0);

#[derive(Clone)]
struct LPic {
    t: i64,
    /// RENDERGUARD-PTS (SR1402): its pts (ns, the run's own clock: `t` ticks after the run's origin, unless a lie).
    pts: i64,
    w: u32,
    h: u32,
    bytes: usize,
    /// Bytes `rgba_into` writes (`usize::MAX`: all of `out`).
    wrote: usize,
    /// Planes offered: the Y plane's length (the chroma planes whole).
    planes: Option<usize>,
    buf: alloc::rc::Rc<Vec<u8>>,
    /// RENDER-PASSTHROUGH (SR1465): `rgba_owned` hands a buffer of this length, each byte its own (`None`: `rgba_into`).
    owned: Option<usize>,
}

impl Picture for LPic {
    fn pts_ns(&self) -> i64 {
        self.pts
    }
    fn size(&self) -> (u32, u32) {
        (self.w, self.h)
    }
    fn bytes(&self) -> usize {
        self.bytes
    }
    fn rgba_into(&self, out: &mut [u8]) {
        let n = self.wrote.min(out.len());
        out[..n].fill(0x70 | (self.t & 0xf) as u8); // which picture: 0x70 + its tick
    }
    fn rgba_owned(&self) -> Option<Vec<u8>> {
        self.owned.map(|n| alloc::vec![0x70 | (self.t & 0xf) as u8; n])
    }
    fn planes(&self) -> Option<Planes<'_>> {
        let y = self.planes?;
        let c = (self.w as usize).div_ceil(2) * (self.h as usize).div_ceil(2);
        Some(Planes { w: self.w, h: self.h, y: &self.buf[..y], u: &self.buf[..c], v: &self.buf[..c], y_stride: self.w as usize, uv_stride: (self.w as usize).div_ceil(2), colour: None })
    }
}

struct LRun {
    next: i64,
    pic: LPic,
    origin: i64,
    /// RENDERGUARD-PTS (SR1402): picture `.0` (its tick) states pts `.1`.
    lie: Option<(i64, i64)>,
    /// RENDER-SIZE-FOLLOW (SR1464): from tick `.0` the pictures are `.1` (their planes covering it).
    switch: Option<(i64, (u32, u32))>,
}

impl VideoRun for LRun {
    type Pic = LPic;
    fn pull(&mut self) -> Result<Option<LPic>, Error> {
        if self.next >= 100 {
            return Ok(None);
        }
        self.next += 1;
        let t = self.next - 1;
        let pts = match self.lie {
            Some((at, p)) if at == t => p,
            _ => self.origin + t * TICK_NS,
        };
        if let Some((at, (w, h))) = self.switch.filter(|s| t >= s.0) {
            let _ = at;
            return Ok(Some(LPic { t, pts, w, h, planes: self.pic.planes.map(|_| (w * h) as usize), ..self.pic.clone() }));
        }
        Ok(Some(LPic { t, pts, ..self.pic.clone() }))
    }
    fn track_size(&self) -> (u32, u32) {
        (self.pic.w, self.pic.h)
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
}

struct LAud {
    next: i64,
    /// Frames a read claims beyond what `out` holds.
    over: usize,
    origin: i64,
    /// RENDERGUARD-PTS (SR1402): block `.0` (counted from 0) states pts `.1`.
    lie: Option<(usize, i64)>,
    block: usize,
}

impl AudioRun for LAud {
    fn rate(&self) -> u32 {
        1000
    }
    fn origin_ns(&self) -> i64 {
        self.origin
    }
    fn channels(&self) -> u16 {
        2
    }
    fn read(&mut self, out: &mut [f32]) -> Result<Option<(Option<i64>, usize)>, Error> {
        let k = (out.len() / 2).min(64);
        out[..k * 2].fill(0.25);
        let pts = match self.lie {
            Some((b, p)) if b == self.block => p,
            _ => self.origin + self.next * 1_000_000,
        };
        self.block += 1;
        self.next += k as i64;
        Ok(Some((Some(pts), if self.over > 0 { out.len() / 2 + self.over } else { k })))
    }
}

/// The liar: its facts, its pictures, its title card and sequence file as set.
struct Liar {
    facts: (u32, u32),
    pic_bytes: usize,
    pic: (u32, u32),
    bytes: usize,
    wrote: usize,
    planes: Option<usize>,
    owned: Option<usize>,
    over: usize,
    title: Option<(u32, u32, usize)>,
    /// A sequence reel: its facts' first-file size and what `seq_read` hands `(w, h, bytes)`.
    seq: Option<((u32, u32), (u32, u32, usize))>,
    reverse: bool,
    adopt: bool,
    /// RENDER-SIZE-FOLLOW (SR1464): the size switch its runs make, and the adopted sizes its Size events named.
    switch: Option<(i64, (u32, u32))>,
    adopted: Vec<(u32, u32)>,
    /// RENDERGUARD-PTS (SR1402): the runs' origin (ns), a picture's and an audio block's lying pts, the clip's ticks.
    origin: i64,
    vlie: Option<(i64, i64)>,
    alie: Option<(usize, i64)>,
    len: i64,
}

impl Default for Liar {
    fn default() -> Liar {
        Liar { facts: (4, 2), pic_bytes: 32, pic: (4, 2), bytes: 32, wrote: usize::MAX, planes: None, owned: None, over: 0, title: None, seq: None, reverse: false, adopt: false, switch: None, adopted: Vec::new(), origin: 0, vlie: None, alie: None, len: 3 }
    }
}

impl SourceIndex for Liar {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(100)
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns.max(0))
    }
}

impl Source for Liar {
    type V = LRun;
    type A = LAud;
    fn facts(&self, _: &Timeline, _: SourceId) -> Option<Facts> {
        let (w, h) = self.facts;
        Some(Facts {
            video: Some(VideoFacts { w, h, origin_ns: 0, pic_bytes: self.pic_bytes }),
            audio: Some(AudioFacts { rate: 1000, channels: 2, origin_ns: 0, preroll: 0 }),
            seq: self.seq.map(|((w, h), _)| SeqFacts { first: 0, last: 99, w, h, rate: None, hold: false }),
        })
    }
    fn open_video(&mut self, _: SourceId, key_ns: i64, _: bool) -> Result<LRun, Error> {
        let buf = alloc::rc::Rc::new(alloc::vec![0u8; self.planes.map_or(0, |_| 64)]);
        let pic = LPic { t: 0, pts: 0, w: self.pic.0, h: self.pic.1, bytes: self.bytes, wrote: self.wrote, planes: self.planes, buf, owned: self.owned };
        Ok(LRun { next: key_ns / TICK_NS, pic, origin: self.origin, lie: self.vlie, switch: self.switch })
    }
    fn open_audio(&mut self, _: SourceId, key_ns: i64, _: u16) -> Result<LAud, Error> {
        Ok(LAud { next: key_ns / 1_000_000, over: self.over, origin: self.origin, lie: self.alie, block: 0 })
    }
    fn title(&mut self, _: &str, _: &crate::TitleStyle, w: u32, h: u32) -> crate::view::Still {
        let (tw, th, len) = self.title.unwrap_or((w, h, w as usize * h as usize * 4));
        crate::view::Still { width: tw, height: th, rgba: alloc::vec![9u8; len] }
    }
    fn seq_usable(&self, _: SourceId, _: u64) -> bool {
        true
    }
    fn seq_exists(&self, _: SourceId, _: u64) -> bool {
        true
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
    fn seq_read(&mut self, _: SourceId, _: u64, _: usize) -> Result<(u32, u32, Vec<u8>), Error> {
        let (_, (w, h, len)) = self.seq.expect("a sequence reel");
        Ok((w, h, alloc::vec![5u8; len]))
    }
    fn event(&mut self, e: super::Event) {
        if let super::Event::Size { to, adopted: true, .. } = e {
            self.adopted.push(to);
        }
    }
}

/// The frames presented: their sizes and the first one's RGBA; `planes`: the sink takes planes (and counts them).
#[derive(Default)]
struct Sink {
    sizes: Vec<(u32, u32)>,
    first: Option<Vec<u8>>,
    planes: bool,
    took: usize,
    /// RENDERGUARD-PTS (SR1402): each frame's first byte (which picture), and the stream's PCM.
    shown: Vec<u8>,
    pcm: Vec<i16>,
    /// RENDER-SIZE-FOLLOW (SR1464): the sizes planes arrived at.
    psizes: Vec<(u32, u32)>,
    /// RENDER-PASSTHROUGH (SR1465): every frame's RGBA.
    all: Vec<Vec<u8>>,
}

impl FrameSink for Sink {
    fn present(&mut self, _: i64, w: u32, h: u32, rgba: &[u8]) {
        assert_eq!(rgba.len() as u64, w as u64 * h as u64 * 4, "the renderer hands on exactly its size");
        self.sizes.push((w, h));
        self.shown.push(rgba[0]);
        self.first.get_or_insert_with(|| rgba.to_vec());
        self.all.push(rgba.to_vec());
    }
    fn takes_planes(&self) -> bool {
        self.planes
    }
    fn present_planes(&mut self, _: i64, p: &Planes) -> bool {
        self.took += 1;
        self.psizes.push((p.w, p.h));
        true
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

/// One video clip of 3 ticks of source 0 (`title`: a title source), plus (`audio`) an audio track playing it.
fn one(liar: &Liar, title: bool, audio: bool) -> Timeline {
    let mut tl = Timeline::new(25);
    let id = tl.add_source("A", 100);
    assert_eq!(id, ID);
    for x in tl.sources.iter_mut() {
        if title {
            x.title = Some("T".into());
        }
        if liar.adopt {
            x.size_policy = SizePolicy::Adopt;
        }
    }
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = alloc::vec![Clip::new(id, 0, liar.len, 0)];
    if audio {
        tl.add_track(Kind::Audio);
        tl.tracks[1].clips = alloc::vec![Clip::new(id, 0, liar.len, 0)];
    }
    if liar.reverse { tl.set_reverse(0, 0, true).expect("reversible") } else { tl }
}

/// The whole render (video, and sound when `audio`) under `budget` and `opt`: the sink and the programme raster.
fn run_in(liar: Liar, title: bool, audio: bool, budget: Budget, opt: Options, planes: bool) -> Result<(Sink, (u32, u32)), Error> {
    let tl = one(&liar, title, audio);
    let mut src = liar;
    let mut r = Renderer::new(&tl, 0..tl.end_playing(), &src, &Liar::default(), budget, opt)?;
    let mut f = Sink { planes, ..Default::default() };
    let mut p = Pcm::default();
    r.render_all(&mut src, &mut f, if audio { Some(&mut p) } else { None })?;
    f.pcm = p.0;
    Ok((f, r.size()))
}

fn run(liar: Liar, title: bool, audio: bool, opt: Options) -> Result<(Sink, (u32, u32)), Error> {
    run_in(liar, title, audio, Budget::UNBOUNDED, opt, false)
}

fn plain(liar: Liar) -> Result<(Sink, (u32, u32)), Error> {
    run(liar, false, false, Options::default())
}

fn err<T>(r: Result<T, Error>) -> Error {
    match r {
        Ok(_) => panic!("admitted"),
        Err(e) => e,
    }
}

const SRC: u32 = MAX_SOURCE_SIDE;
const RAS: u32 = MAX_RASTER_SIDE;

#[test]
fn renderguard_the_bound_and_the_limits() {
    assert_eq!((SRC, RAS), (65536, 16384));
    assert_eq!(Dims::raster(None, RAS, RAS).map(|d| d.len()), Ok(1 << 30), "a raster's RGBA: 2^30, fits a u32");
    assert_eq!(Dims::source(None, SRC, SRC).map(|d| d.len()), Ok(1 << 34), "a source picture's: 2^34, held in u64");
    assert_eq!(Dims::raster(None, RAS + 1, 1), Err(Error::Size { src: None, w: RAS + 1, h: 1, max: RAS }));
    assert_eq!(Dims::source(Some(ID), 1, SRC + 1), Err(Error::Size { src: Some(ID), w: 1, h: SRC + 1, max: SRC }));
    assert_eq!(Dims::source(Some(ID), 0, 1), Err(Error::Size { src: Some(ID), w: 0, h: 1, max: SRC }));
    assert_eq!(guard::raster_of_reel(20000, 10000), (16384, 8192), "a panorama's raster keeps its aspect");
    assert_eq!(guard::raster_of_reel(3, 65536), (1, 16384));
    assert_eq!(guard::raster_of_reel(1920, 1080), (1920, 1080), "under the limit: unchanged");
}

#[test]
fn renderguard_facts_one_zero_side_is_refused_by_name() {
    assert_eq!(err(plain(Liar { facts: (4, 0), ..Default::default() })), Error::Size { src: Some(ID), w: 4, h: 0, max: SRC });
}

#[test]
fn renderguard_facts_none_stated_stays_admitted() {
    // (0, 0) is the facts' "the container states none": not a refusal; nothing sizes the frame (today's NoSize)
    assert_eq!(err(plain(Liar { facts: (0, 0), ..Default::default() })), Error::NoSize);
}

#[test]
fn renderguard_facts_16384_is_admitted_either_way() {
    for (w, h) in [(RAS, 2), (2, RAS)] {
        let (f, size) = plain(Liar { facts: (w, h), pic_bytes: 0, pic: (w, h), bytes: 0, ..Default::default() }).unwrap();
        assert_eq!((f.sizes.len(), size), (3, (w, h)));
    }
}

#[test]
fn renderguard_a_source_past_the_raster_opens_fitted() {
    // a 16385-wide reel (an HEVC 6.2 picture, a panorama) is admitted; the raster it gives is fitted under 16384
    let (f, size) = plain(Liar { facts: (RAS + 1, 2), pic: (RAS + 1, 2), ..Default::default() }).unwrap();
    assert_eq!(size, (RAS, 1));
    assert!(f.sizes.iter().all(|&s| s == (RAS, 1)), "{:?}", f.sizes);
}

#[test]
fn renderguard_adopt_never_hands_on_past_the_raster() {
    let (f, size) = plain(Liar { facts: (RAS + 1, 2), pic: (RAS + 1, 2), adopt: true, ..Default::default() }).unwrap();
    assert_eq!(size, (RAS, 1));
    assert!(f.sizes.iter().all(|&s| s == (RAS, 1)), "Adopt above the limit fits as Letterbox: {:?}", f.sizes);
}

#[test]
fn renderguard_facts_past_the_source_limit_are_refused_by_name() {
    assert_eq!(err(plain(Liar { facts: (SRC + 1, 2), ..Default::default() })), Error::Size { src: Some(ID), w: SRC + 1, h: 2, max: SRC });
    let m = u32::MAX;
    assert_eq!(err(plain(Liar { facts: (m, m), ..Default::default() })), Error::Size { src: Some(ID), w: m, h: m, max: SRC });
}

#[test]
fn renderguard_facts_pic_bytes_lie_saturates() {
    assert_eq!(plain(Liar { pic_bytes: usize::MAX, ..Default::default() }).unwrap().0.sizes.len(), 3, "unbounded: never refused");
    let e = err(run_in(Liar { pic_bytes: usize::MAX, ..Default::default() }, false, false, Budget::bytes(1 << 20), Options::default(), false));
    assert_eq!(e, Error::Room { what: "picture", need: usize::MAX, free: 1 << 20 });
}

#[test]
fn renderguard_a_picture_past_the_source_limit_is_refused_by_name() {
    assert_eq!(err(plain(Liar { pic: (SRC + 1, 2), ..Default::default() })), Error::Size { src: Some(ID), w: SRC + 1, h: 2, max: SRC });
    let m = u32::MAX;
    assert_eq!(err(plain(Liar { pic: (m, m), ..Default::default() })), Error::Size { src: Some(ID), w: m, h: m, max: SRC });
    assert_eq!(err(plain(Liar { pic: (4, 0), ..Default::default() })), Error::Size { src: Some(ID), w: 4, h: 0, max: SRC });
}

#[test]
fn renderguard_a_picture_other_than_its_facts_is_a_size_switch() {
    let (f, size) = plain(Liar { pic: (8, 4), ..Default::default() }).unwrap();
    assert_eq!(size, (4, 2));
    assert!(f.sizes.iter().all(|&s| s == (4, 2)), "fitted into the reel's box: {:?}", f.sizes);
}

#[test]
fn renderguard_picture_bytes_lie_saturates() {
    for reverse in [false, true] {
        assert_eq!(plain(Liar { bytes: usize::MAX, reverse, ..Default::default() }).unwrap().0.sizes.len(), 3, "reverse={reverse}");
        let e = err(run_in(Liar { bytes: usize::MAX, reverse, ..Default::default() }, false, false, Budget::bytes(1 << 20), Options::default(), false));
        assert!(matches!(e, Error::Room { .. }), "reverse={reverse}: {e:?}");
    }
}

#[test]
fn renderguard_a_short_rgba_into_leaves_zeros() {
    let (f, _) = plain(Liar { wrote: 8, ..Default::default() }).unwrap();
    let first = f.first.unwrap();
    assert_eq!((&first[..8], &first[8..]), (&[0x70u8; 8][..], &[0u8; 24][..]), "zero-filled before the source writes");
}

#[test]
fn renderguard_a_huge_picture_is_a_named_room_not_an_abort() {
    // a 65536 x 65536 picture (2^34 bytes of RGBA) under a 4 x 2 caller's raster: the conversion is asked of the budget,
    // then of the allocator (here a test cap answering as an allocator that refused: nothing is allocated)
    let liar = || Liar { facts: (SRC, SRC), pic: (SRC, SRC), ..Default::default() };
    let opt = Options { raster: Some((4, 2)), ..Default::default() };
    let capped = |f: &dyn Fn() -> Error| {
        ALLOC_CAP.with(|c| c.set(1 << 20));
        let e = f();
        ALLOC_CAP.with(|c| c.set(usize::MAX));
        e
    };
    let e = capped(&|| err(run(liar(), false, false, opt)));
    assert_eq!(e, Error::Room { what: "picture", need: 1 << 34, free: 0 }, "unbounded: the allocator's refusal, named");
    let e = capped(&|| err(run_in(liar(), false, false, Budget::bytes(1 << 30), opt, false)));
    assert_eq!(e, Error::Room { what: "picture", need: 1 << 34, free: 1 << 30 }, "bounded: the budget names what it needs");
}

#[test]
fn renderguard_an_audio_read_past_its_buffer_is_refused_by_name() {
    let e = err(run(Liar { over: 1, ..Default::default() }, false, true, Options::default()));
    assert_eq!(e, Error::Count { src: ID, what: "audio read", said: CHUNK + 1, room: CHUNK });
}

#[test]
fn renderguard_the_callers_raster_is_checked() {
    let at = |r| run(Liar::default(), false, false, Options { raster: Some(r), ..Default::default() });
    assert_eq!(at((RAS, 2)).unwrap().1, (RAS, 2));
    assert_eq!(err(at((RAS + 1, 2))), Error::Size { src: None, w: RAS + 1, h: 2, max: RAS });
    assert_eq!(err(at((u32::MAX, u32::MAX))), Error::Size { src: None, w: u32::MAX, h: u32::MAX, max: RAS });
    assert_eq!(err(at((0, 2))), Error::Size { src: None, w: 0, h: 2, max: RAS }, "None is the only none");
    assert_eq!(err(at((0, 0))), Error::Size { src: None, w: 0, h: 0, max: RAS });
}

#[test]
fn renderguard_a_title_card_is_checked() {
    let t = |c| run(Liar { title: Some(c), ..Default::default() }, true, false, Options::default());
    assert_eq!(err(t((4, 2, 7))), Error::Count { src: ID, what: "title card", said: 7, room: 32 });
    let m = u32::MAX;
    assert_eq!(err(t((m, m, 32))), Error::Size { src: Some(ID), w: m, h: m, max: RAS });
    assert_eq!(err(t((RAS + 1, 1, 32))), Error::Size { src: Some(ID), w: RAS + 1, h: 1, max: RAS });
}

#[test]
fn renderguard_a_sequence_file_is_checked() {
    let s = |q| plain(Liar { seq: Some(q), ..Default::default() });
    assert_eq!(err(s(((4, 2), (4, 2, 7)))), Error::Count { src: ID, what: "sequence file", said: 7, room: 32 });
    let m = u32::MAX;
    assert_eq!(err(s(((4, 2), (m, m, 32)))), Error::Size { src: Some(ID), w: m, h: m, max: SRC });
    assert_eq!(err(s(((m, 2), (4, 2, 32)))), Error::Size { src: Some(ID), w: m, h: 2, max: SRC }, "its facts at new");
    assert_eq!(s(((4, 2), (4, 2, 32))).unwrap().0.sizes.len(), 3);
}

#[test]
fn renderguard_planes_are_checked_before_the_sink() {
    let p = |y| run_in(Liar { planes: Some(y), ..Default::default() }, false, false, Budget::UNBOUNDED, Options::default(), true);
    assert_eq!(p(8).unwrap().0.took, 3, "4 x 2 Y in 8 bytes: covered, taken");
    assert_eq!(err(p(7)), Error::Count { src: ID, what: "planes", said: 7, room: 8 });
}

/// RENDERGUARD (SR1400), condition (e): what zero-filling a conversion's buffer costs per 1080p frame against the
/// cheapest conversion it precedes (8-bit 4:2:0 BT.709, nearest chroma: the smallest denominator, so the ratio is an upper
/// bound). Run once, in release: `cargo test --release -p timeline_core --lib renderguard_zero_fill_cost -- --ignored
/// --nocapture`. Prints the three costs and the ratio; asserts nothing about time.
#[test]
#[ignore = "a timing: run once, in release"]
fn renderguard_zero_fill_cost_at_1080p() {
    extern crate std;
    use std::time::Instant;
    let (w, h, n) = (1920usize, 1080usize, 300u32);
    let y = alloc::vec![100u8; w * h];
    let c = alloc::vec![128u8; (w / 2) * (h / 2)];
    let p = yuv_core::Picture { w, h, y: &y, u: &c, v: &c, y_stride: w, uv_stride: w / 2, ss: (1, 1), mono: false, bit_depth: 8, full: false };
    let d = Dims::raster(None, w as u32, h as u32).unwrap();
    let mut keep = 0u64;
    let t = Instant::now();
    for _ in 0..n {
        let b = guard::rgba_buf(d, "picture", &Budget::UNBOUNDED, 0).unwrap();
        keep += core::hint::black_box(&b)[w * h * 4 - 1] as u64;
    }
    let ours = t.elapsed() / n;
    let t = Instant::now();
    for _ in 0..n {
        let b = alloc::vec![0u8; w * h * 4];
        keep += core::hint::black_box(&b)[w * h * 4 - 1] as u64;
    }
    let before = t.elapsed() / n;
    let mut out = alloc::vec![0u8; w * h * 4];
    let t = Instant::now();
    for _ in 0..n {
        yuv_core::to_rgba(&p, yuv_core::Matrix::Kr(yuv_core::KR_KB_709), yuv_core::Chroma::Nearest, false, core::hint::black_box(&mut out));
    }
    let conv = t.elapsed() / n;
    std::println!("1080p per frame: rgba_buf (reserve + zero) {ours:?}; c14639468's vec![0; n] {before:?}; to_rgba {conv:?}; rgba_buf / to_rgba = {:.2} %; (rgba_buf - vec) / to_rgba = {:.2} % [{keep}]", 100.0 * ours.as_secs_f64() / conv.as_secs_f64(), 100.0 * (ours.as_secs_f64() - before.as_secs_f64()) / conv.as_secs_f64());
}

// ---- RENDERGUARD-PTS (LEDGER SR1402): a lying pts (named tail block) ----
// Written FIRST against SR1400's tree (evidence renderguard/gored-pts.txt): the picture and audio pts of i64::MIN under an
// origin overflowed `pts - origin`; an audio pts of i64::MAX grew a silence hole to 9.2e15 frames (an allocation abort).

/// The audio stream a 3-tick clip (120 frames at 1000 Hz) plays: `.0` frames of the first block's 0.25 then silence?
fn heard(liar: Liar) -> Vec<i16> {
    run(liar, false, true, Options::default()).unwrap().0.pcm
}

/// 64 frames of the first block (0.25 on both sides, 8192) then `rest` silent frames.
fn block_then_silence(rest: usize) -> Vec<i16> {
    let mut v = alloc::vec![8192i16; 64 * 2];
    v.extend(core::iter::repeat_n(0i16, rest * 2));
    v
}

#[test]
fn renderguard_pts_audio_block_at_i64_max_is_the_runs_end() {
    let pcm = heard(Liar { alie: Some((1, i64::MAX)), ..Default::default() });
    assert_eq!(pcm, block_then_silence(56), "the second block past the run: silence to the run's end, no hole grown to it");
}

#[test]
fn renderguard_pts_audio_block_at_i64_min_is_dropped() {
    let pcm = heard(Liar { alie: Some((1, i64::MIN)), origin: 1_000_000, ..Default::default() });
    assert_eq!(pcm, block_then_silence(56), "a block before the buffered end: its frames dropped (the third, at 128, is past the run)");
}

#[test]
fn renderguard_pts_audio_first_block_at_i64_max_is_silence() {
    let pcm = heard(Liar { alie: Some((0, i64::MAX)), ..Default::default() });
    assert_eq!(pcm, alloc::vec![0i16; 120 * 2], "the first block past the run: the whole run silent, the buffer seated at what is asked");
}

#[test]
fn renderguard_pts_audio_an_honest_gap_is_today_silence() {
    // the second block 10 frames late (a real gap): silence for the gap, then the block (byte for byte today's)
    let pcm = heard(Liar { alie: Some((1, 74 * 1_000_000)), ..Default::default() });
    let mut want = alloc::vec![8192i16; 64 * 2];
    want.extend(core::iter::repeat_n(0i16, 10 * 2));
    want.extend(core::iter::repeat_n(8192i16, 46 * 2));
    assert_eq!(pcm, want);
}

#[test]
fn renderguard_pts_video_jump_to_i64_max_holds_the_last() {
    let (f, _) = plain(Liar { vlie: Some((2, i64::MAX)), len: 5, ..Default::default() }).unwrap();
    assert_eq!(f.shown, [0x70, 0x71, 0x71, 0x71, 0x71], "a jump forward holds the last picture shown to the run's end");
}

#[test]
fn renderguard_pts_video_backwards_is_run_up_then_held() {
    let (f, _) = plain(Liar { vlie: Some((3, 0)), len: 5, ..Default::default() }).unwrap();
    assert_eq!(f.shown, [0x70, 0x71, 0x72, 0x73, 0x74], "picture 3 stating tick 0 is decoded unseen at tick 3 and held there");
}

#[test]
fn renderguard_pts_video_i64_min_under_an_origin() {
    let (f, _) = plain(Liar { vlie: Some((2, i64::MIN)), origin: 1, len: 5, ..Default::default() }).unwrap();
    assert_eq!(f.shown, [0x70, 0x71, 0x72, 0x73, 0x74], "pts - origin saturates: picture 2 is run-up, then held at tick 2");
    let (f, _) = plain(Liar { vlie: Some((2, i64::MIN)), origin: 1, len: 5, reverse: true, ..Default::default() }).unwrap();
    assert_eq!(f.shown.len(), 5, "reversed: the backward cache's times saturate too");
}

#[test]
fn renderguard_pts_samples_saturate() {
    assert_eq!(samples(i64::MAX, u32::MAX), i64::MAX, "the i128 product's index saturates, never wraps");
    assert_eq!(samples(i64::MIN, u32::MAX), i64::MIN);
    assert_eq!((samples(1_500_000, 1000), samples(-1_500_000, 1000)), (2, -2), "half away from zero, as before");
}

// ---- RENDER-SIZE-FOLLOW (LEDGER SR1464): planes at the adopted size (named tail block) ----

/// A lone Adopt clip whose pictures switch size at tick 2: the planes road carries BOTH sizes (no RGBA at all), and the
/// switch is named by ONE adopted Size event; under Letterbox (not Adopt) the same switch still goes the RGBA road at the
/// programme's size, byte-identical to before.
#[test]
fn render_size_follow_planes_at_the_adopted_size() {
    let run = |adopt: bool| {
        let liar = Liar { adopt, planes: Some(8), switch: Some((2, (6, 4))), len: 4, ..Default::default() };
        let tl = one(&liar, false, false);
        let mut src = liar;
        let mut r = Renderer::new(&tl, 0..tl.end_playing(), &src, &Liar::default(), Budget::UNBOUNDED, Options::default()).unwrap();
        let mut f = Sink { planes: true, ..Default::default() };
        r.render_video_all(&mut src, &mut f).unwrap();
        (f, src.adopted)
    };
    let (f, adopted) = run(true);
    assert_eq!(f.psizes, alloc::vec![(4, 2), (4, 2), (6, 4), (6, 4)], "planes at the picture's own size after the switch");
    assert!(f.sizes.is_empty(), "no RGBA conversion: {:?}", f.sizes);
    assert_eq!(adopted, alloc::vec![(6, 4)], "one adopted Size event, at the switch");
    let (f, adopted) = run(false);
    assert_eq!(f.psizes, alloc::vec![(4, 2), (4, 2)], "Letterbox: planes only at the programme's size");
    assert_eq!(f.sizes, alloc::vec![(4, 2), (4, 2)], "the switched pictures letterboxed into the programme's size, by RGBA");
    assert!(adopted.is_empty());
}

// ---- RENDER-PASSTHROUGH (LEDGER SR1465): a picture's own conversion handed over (named tail block) ----

#[test]
fn render_passthrough_owned_frames_are_each_their_own_and_equal_the_zeroed_road() {
    // three pictures, each a different byte: every frame the owned road shows is its own picture's bytes whole (never a
    // previous frame's), and the same bytes as the zeroed-buffer road (`rgba_into`) frame for frame
    let (owned, _) = plain(Liar { owned: Some(32), ..Default::default() }).unwrap();
    let (zeroed, _) = plain(Liar::default()).unwrap();
    assert_eq!(owned.all.len(), 3);
    for (k, f) in owned.all.iter().enumerate() {
        assert_eq!(f, &alloc::vec![0x70u8 | k as u8; 32], "frame {k}: its own picture's bytes only");
    }
    assert_eq!(owned.all, zeroed.all, "both roads byte-identical");
}

#[test]
fn render_passthrough_a_short_or_long_owned_conversion_is_refused_by_name() {
    for n in [8, 40] {
        assert_eq!(err(plain(Liar { owned: Some(n), ..Default::default() })), Error::Count { src: ID, what: "picture", said: n, room: 32 }, "{n} bytes");
    }
}

#[test]
fn render_passthrough_the_room_is_asked_before_the_host_converts() {
    // a reel whose facts say 4 x 2 hands a 65536 x 65536 picture, held as the source's own (no caller raster: converted
    // in `Shot::rgba`): the same named Room as the zeroed road, unbounded (the allocator's refusal) and bounded (the
    // budget's), asked before `rgba_owned` would make 2^34 bytes
    let liar = || Liar { pic: (SRC, SRC), owned: Some(usize::MAX), ..Default::default() };
    let opt = Options::default();
    ALLOC_CAP.with(|c| c.set(1 << 20));
    let unbounded = err(run(liar(), false, false, opt));
    let bounded = err(run_in(liar(), false, false, Budget::bytes(1 << 30), opt, false));
    ALLOC_CAP.with(|c| c.set(usize::MAX));
    assert_eq!(unbounded, Error::Room { what: "picture", need: 1 << 34, free: 0 });
    assert_eq!(bounded, Error::Room { what: "picture", need: 1 << 34, free: 1 << 30 });
}
