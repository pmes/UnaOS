// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CODECSIZE (LEDGER SR10637): STRIA.ELF's picture worker, `user-stria/src/ahead.rs` itself, over real threads, a real Matroska
//! and a stand-in for the decoder that takes as long as a packet says and ends only when it is told to stop. What the
//! program's thread is kept waiting for is measured here; the kernel's threads and the window are not.

extern crate alloc;

#[path = "../../../unaos/crates/user-stria/src/ahead.rs"]
#[allow(dead_code)]
mod ahead;
#[path = "../../../unaos/crates/user-stria/src/lock.rs"]
mod lock;
#[path = "../../../unaos/crates/user-stria/src/budget/words.rs"]
#[allow(dead_code)]
mod words;

const STALE_MS: u64 = 250;

struct Wire;
use Wire as Line;
impl Wire {
    fn new(_: &[u8]) -> Wire {
        Wire
    }
    fn put(&mut self, _: &[u8]) -> &mut Wire {
        self
    }
    fn dec(&mut self, _: i64) -> &mut Wire {
        self
    }
    fn wire(&mut self) {}
}

mod ui {
    pub const OPAQUE: u32 = 0xFF00_0000;
    pub fn fit(s: &str, _: usize) -> String {
        s.into()
    }
}

mod reader {
    pub fn seek(d: &mut demux_core::Demuxer, i: usize, ns: i64) -> Result<Option<i64>, demux_core::Error> {
        d.try_seek_track(i, ns)
    }
    pub fn say_stop(_: &demux_core::Error) -> &'static str {
        super::words::PICTURES_DAMAGED
    }
}

mod budget {
    pub(crate) use super::words;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static ROOM: budget_core::Account = budget_core::Account::new();
    static CANCEL: AtomicBool = AtomicBool::new(false);
    static LEAVE: AtomicBool = AtomicBool::new(false);
    pub fn cancel(on: bool) {
        CANCEL.store(on, SeqCst)
    }
    pub fn leave(on: bool) {
        LEAVE.store(on, SeqCst)
    }
    pub fn stop() -> bool {
        CANCEL.load(SeqCst) || LEAVE.load(SeqCst)
    }
    pub fn mul(a: usize, b: usize) -> Option<usize> {
        a.checked_mul(b)
    }
    pub fn class_checked(n: usize) -> Option<usize> {
        n.max(16).checked_next_power_of_two()
    }
    pub fn held(n: usize) -> Option<budget_core::Held> {
        ROOM.refill_idle(1 << 30);
        ROOM.hold(n as u64)
    }
    pub fn filled<T: Clone>(n: usize, v: T) -> Option<Vec<T>> {
        Some(vec![v; n])
    }
}

mod sys {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    use std::sync::{Arc, LazyLock};
    use std::time::{Duration, Instant};
    static T0: LazyLock<Instant> = LazyLock::new(Instant::now);
    pub static REFUSE: AtomicBool = AtomicBool::new(false);
    pub const THREAD_STACK: usize = 256 << 10;
    thread_local!(static DONE: std::cell::RefCell<Option<Arc<AtomicBool>>> = const { std::cell::RefCell::new(None) });
    pub struct Thread(Arc<AtomicBool>);
    impl Thread {
        pub fn spawn(body: extern "C" fn(usize) -> !, arg: usize) -> Option<Thread> {
            if REFUSE.load(SeqCst) {
                return None;
            }
            let done = Arc::new(AtomicBool::new(false));
            let d = done.clone();
            std::thread::spawn(move || {
                DONE.with(|s| *s.borrow_mut() = Some(d));
                body(arg)
            });
            Some(Thread(done))
        }
    }
    impl Drop for Thread {
        fn drop(&mut self) {
            while !self.0.load(SeqCst) {
                sleep_ms(1);
            }
        }
    }
    pub fn thread_exit() -> ! {
        DONE.with(|s| s.borrow().as_ref().unwrap().store(true, SeqCst));
        loop {
            std::thread::park();
        }
    }
    pub fn now_ms() -> u64 {
        T0.elapsed().as_millis() as u64
    }
    pub fn sleep_ms(n: u64) {
        std::thread::sleep(Duration::from_millis(n));
    }
    pub fn ended() -> bool {
        false
    }
    pub fn leave_if_ended() {}
}

mod media {
    pub struct Dst<'a> {
        pub px: &'a mut [u32],
        pub stride: usize,
        pub w: usize,
        pub h: usize,
    }
    pub type Show<'a> = dyn FnMut(u64, &mut dyn FnMut(&mut Dst)) -> bool + 'a;
    pub enum Out {
        None,
        Shown(u64),
        Dropped(u64),
    }
    /// A packet's bytes are its picture's number and how it behaves: 1 = it goes on until it is stopped, 2 = its picture is lost, 3 = it is a lead-in.
    #[derive(Default)]
    pub struct VDec {
        pub draw_ms: u64,
        pub say: Option<&'static str>,
        pub primed: bool,
        /// Pictures held back, as H.264 may.
        pub keep: usize,
        pub held: std::collections::VecDeque<(i64, u32)>,
        pub ending: bool,
        pub loss: Option<String>,
        pub led: u64,
        /// What is decoded next is a packet, and its mark.
        pub named: Option<bool>,
    }
    impl VDec {
        pub fn reset(&mut self) {
            (self.primed, self.ending) = (false, false);
            self.held.clear();
        }
        pub fn sought(&mut self) {
            self.reset();
        }
        pub fn packet(&mut self, key: bool) {
            self.named = Some(key);
        }
        pub fn lead_in_pictures(&self) -> u64 {
            self.led
        }
        pub fn take_loss(&mut self) -> Option<String> {
            self.loss.take()
        }
        pub fn pending(&self) -> bool {
            self.ending && !self.held.is_empty()
        }
        pub fn decode(&mut self, data: &[u8], key: bool, pts: i64, to_ms: &dyn Fn(i64) -> u64, want: &dyn Fn(u64) -> bool, show: &mut Show) -> Result<Out, String> {
            let named = self.named.take();
            assert_eq!(named, (!data.is_empty()).then_some(key), "a packet is named with its mark, and the end is not");
            self.ending = data.is_empty();
            if let [n, how, ..] = data {
                self.primed |= key;
                if !self.primed {
                    return Err("no reference".into());
                }
                while *how == 1 {
                    if super::budget::stop() {
                        return Ok(Out::None);
                    }
                    super::sys::sleep_ms(1);
                }
                if *how == 2 {
                    self.loss = Some("torn".into()); // its picture is lost, and one that waited may come out all the same
                } else if *how == 3 {
                    self.led += 1;
                } else {
                    self.held.push_back((pts, *n as u32));
                }
            }
            if self.held.len() <= if self.ending { 0 } else { self.keep } {
                return Ok(Out::None);
            }
            let (pts, n) = self.held.pop_front().unwrap();
            let at = to_ms(pts);
            if !want(at) {
                return Ok(Out::Dropped(at));
            }
            let done = show(at, &mut |out| {
                for y in 0..out.h {
                    out.px[y * out.stride..y * out.stride + out.w].fill(n);
                }
            });
            Ok(if done { Out::Shown(at) } else { Out::None })
        }
    }
}

use ahead::{Pics, Pictures};
use demux_core::build::{mkv, MediaTrack, MkvOptions, SampleSpec, TrackSpec};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The program has one film: its stop flags are statics.
static ONE: Mutex<()> = Mutex::new(());

const W: usize = 64;
const H: usize = 48;

/// Packets of 25 a second at these picture numbers (a time that may repeat), every tenth a keyframe; `heavy` never ends.
fn film(times: &[i64], heavy: Option<usize>, keep: usize) -> Pics {
    let samples = times.iter().enumerate().map(|(i, t)| SampleSpec { data: vec![i as u8, (heavy == Some(i)) as u8], dts: i as i64 * 1000, pts: t * 1000, duration: 1000, keyframe: i % 10 == 0 }).collect();
    let spec = TrackSpec::test_pattern(1, W as u16, H as u16, 25);
    let d = demux_core::Demuxer::open(mkv(&[MediaTrack { spec, samples }], &MkvOptions::default())).unwrap();
    let vt = d.video_track().unwrap().clone();
    Pics::new(d, media::VDec { keep, ..Default::default() }, vt, 0, 40)
}

struct Win {
    px: Vec<u32>,
    longest: Duration,
}

impl Win {
    fn new() -> Win {
        Win { px: vec![0; (W + 8) * H], longest: Duration::ZERO }
    }
    fn timed<R>(&mut self, f: impl FnOnce(&mut Win) -> R) -> R {
        let t = Instant::now();
        let r = f(self);
        self.longest = self.longest.max(t.elapsed());
        r
    }
    /// The film on a clock of `speed` until it is done or `secs` have gone: each picture's time and number.
    fn play(&mut self, p: &mut Pictures, from: u64, speed: u64, secs: u64) -> Vec<(u64, u32)> {
        let (t0, mut out) = (Instant::now(), Vec::new());
        while !p.done() && t0.elapsed() < Duration::from_secs(secs) {
            let media = from + t0.elapsed().as_millis() as u64 * speed;
            if let Some((t, _)) = self.timed(|s| {
                p.tell(media);
                p.take(media, false, media::Dst { px: &mut s.px, stride: W + 8, w: W, h: H })
            }) {
                out.push((t, self.px[0]));
            }
            sys::sleep_ms(1);
        }
        out
    }
}

fn numbers(n: std::ops::Range<u32>) -> Vec<(u64, u32)> {
    n.map(|i| (i as u64 * 40, i)).collect()
}

/// With buffers, and with room for none: every picture, in order, at its time.
#[test]
fn a_film_is_shown_whole_with_buffers_and_without() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let times: Vec<i64> = (0..60).collect();
    for (left, keep) in [(1 << 30, 0), (0, 0), (1 << 30, 3), (0, 3)] {
        let mut p = Pictures::new(film(&times, None, keep), (W, H), left).unwrap();
        assert_eq!(Win::new().play(&mut p, 0, 1, 20), numbers(0..60), "left {left} keep {keep}");
        assert!(p.done());
    }
}

/// SR10966 (review H2): a lost picture is counted, whether or not another comes out of the decoder with it, and the film goes on.
#[test]
fn a_lost_picture_is_counted() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for (keep, lost) in [(0, vec![0, 13]), (3, vec![13, 14, 29])] {
        let samples = (0..30usize).map(|i| SampleSpec { data: vec![i as u8, 2 * lost.contains(&i) as u8], dts: i as i64 * 1000, pts: i as i64 * 1000, duration: 1000, keyframe: i % 10 == 0 }).collect();
        let d = demux_core::Demuxer::open(mkv(&[MediaTrack { spec: TrackSpec::test_pattern(1, W as u16, H as u16, 25), samples }], &MkvOptions::default())).unwrap();
        let vt = d.video_track().unwrap().clone();
        let mut p = Pictures::new(Pics::new(d, media::VDec { keep, ..Default::default() }, vt, 0, 40), (W, H), 1 << 30).unwrap();
        let got = Win::new().play(&mut p, 0, 1, 20);
        assert_eq!(got, numbers(0..30).into_iter().filter(|(_, n)| !lost.contains(&(*n as usize))).collect::<Vec<_>>());
        let n = p.counts();
        assert_eq!((p.done(), n.lost, n.errs, n.decoded), (true, lost.len() as u64, lost.len() as u64, 30 - lost.len() as u64), "keep {keep}");
    }
}

/// SR11083: a film that begins inside a refresh says how many pictures it could not show, once, however often it is played again from there.
#[test]
fn a_lead_in_is_the_films_and_not_a_seeks() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for led in [0, 3] {
        let samples = (0..30u8).map(|i| SampleSpec { data: vec![i, 3 * (i < led) as u8], dts: i as i64 * 1000, pts: i as i64 * 1000, duration: 1000, keyframe: i % 10 == 0 }).collect();
        let d = demux_core::Demuxer::open(mkv(&[MediaTrack { spec: TrackSpec::test_pattern(1, W as u16, H as u16, 25), samples }], &MkvOptions::default())).unwrap();
        let vt = d.video_track().unwrap().clone();
        let mut p = Pictures::new(Pics::new(d, media::VDec::default(), vt, 0, 40), (W, H), 1 << 30).unwrap();
        for again in [false, true, true] {
            if again {
                p.seek(0);
            }
            assert_eq!(Win::new().play(&mut p, 0, 1, 20), numbers(led as u32..30), "again {again}");
            let n = p.counts();
            assert_eq!((n.lead_in, n.lost, n.errs), (led as u64, 0, 0), "again {again}");
        }
    }
}

/// C22: a packet that would never end keeps the window from nothing: the clock, a resize, a seek, the close.
#[test]
fn a_packet_without_end_never_holds_the_window() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let times: Vec<i64> = (0..60).collect();
    for left in [1 << 30, 0] {
        let mut p = Pictures::new(film(&times, Some(5), 0), (W, H), left).unwrap();
        let mut w = Win::new();
        assert_eq!(w.play(&mut p, 0, 1, 1), numbers(0..5));
        w.timed(|_| p.resized((W / 2, H / 2)));
        w.timed(|_| p.resized((W, H)));
        w.timed(|_| p.seek(1_000));
        w.timed(|_| p.seek(800));
        assert!(!p.done());
        assert_eq!(w.play(&mut p, 800, 1, 20), numbers(20..60), "left {left}");
        w.timed(|_| p.seek(0));
        assert_eq!(w.play(&mut p, 0, 1, 1), numbers(0..5));
        w.timed(|_| drop(p));
        assert!(w.longest < Duration::from_millis(100), "{:?}", w.longest);
    }
}

/// Seeks one upon another: only the last one's pictures come.
#[test]
fn the_last_seek_is_the_one_shown() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let times: Vec<i64> = (0..60).collect();
    for left in [1 << 30, 0] {
        let mut p = Pictures::new(film(&times, None, 0), (W, H), left).unwrap();
        for i in 0..200u64 {
            p.seek(i * 7 % 60 * 40);
            if i % 3 == 0 {
                sys::sleep_ms(1);
            }
        }
        p.seek(1_600);
        assert_eq!(Win::new().play(&mut p, 1_600, 1, 20), numbers(40..60), "left {left}");
    }
}

/// C23: the times begin anew inside a group of pictures: the film goes on at the next keyframe, no picture before its time.
#[test]
fn times_that_begin_anew_go_on() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // 75 pictures of one recording, then 65 of another; the keyframe after the seam is the 80th
    let times: Vec<i64> = (0..75).chain(0..65).collect();
    for keep in [0, 3] {
        let mut p = Pictures::new(film(&times, None, keep), (W, H), 1 << 30).unwrap();
        let want: Vec<_> = numbers(0..140).into_iter().filter(|(_, n)| !(75..80).contains(n)).collect();
        assert_eq!(Win::new().play(&mut p, 0, 1, 20), want, "keep {keep}");
        assert!(p.done());
        // a seek puts the file's own times back
        p.seek(0);
        assert_eq!(Win::new().play(&mut p, 0, 1, 1).first(), Some(&(0, 0)));
    }
}

/// One wrong time among good ones moves nothing.
#[test]
fn one_wrong_time_is_passed() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut times: Vec<i64> = (0..60).collect();
    times[33] = 33 + 20 * 25;
    let mut p = Pictures::new(film(&times, None, 0), (W, H), 1 << 30).unwrap();
    assert_eq!(Win::new().play(&mut p, 0, 1, 20), numbers(0..60));
}

/// The merge of exec-demuxsize: two recordings in one file, read by Cluster as the program does. The demuxer puts the second one's times
/// behind the first's, so nothing here begins anew and no picture is passed; one of another kind ends the film, which says so until a seek.
#[test]
fn a_recording_behind_another_goes_on_or_ends_the_film() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let part = |w: usize| {
        let samples = (0..60i64).map(|i| SampleSpec { data: vec![i as u8, 0], dts: i * 1000, pts: i * 1000, duration: 1000, keyframe: i % 10 == 0 }).collect();
        mkv(&[MediaTrack { spec: TrackSpec::test_pattern(1, w as u16, H as u16, 25), samples }], &MkvOptions::default())
    };
    for (second, same) in [(W, true), (2 * W, false)] {
        let file: Vec<u8> = [part(W), part(second)].concat();
        let d = demux_core::Demuxer::open_indexed_at(std::sync::Arc::new(file), demux_core::OpenOptions { by_cluster: true, ..Default::default() }).unwrap();
        let vt = d.video_track().unwrap().clone();
        let mut p = Pictures::new(Pics::new(d, media::VDec::default(), vt, 0, 40), (W, H), 1 << 30).unwrap();
        let mut want = numbers(0..60);
        if same {
            want.extend(numbers(0..60).into_iter().map(|(t, n)| (t + 2_400, n)));
        }
        let said = (!same).then_some(words::FILM_OTHER_KIND);
        for _ in 0..2 {
            assert_eq!(Win::new().play(&mut p, 0, 1, 20), want, "same {same}");
            let n = p.counts();
            assert_eq!((p.done(), n.said, n.dropped, n.cut), (true, said, 0, false), "same {same}");
            p.seek(0);
        }
    }
}

/// A file one byte of which does not read, once it is told where.
struct Bad(Vec<u8>, std::sync::atomic::AtomicU64);

impl demux_core::ReadAt for Bad {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, at: u64, b: &mut [u8]) -> Result<usize, demux_core::ReadFault> {
        if (at..at + b.len() as u64).contains(&self.1.load(std::sync::atomic::Ordering::SeqCst)) {
            return Err(demux_core::ReadFault::Gone("bad".into()));
        }
        let n = b.len().min(self.0.len() - at as usize);
        b[..n].copy_from_slice(&self.0[at as usize..][..n]);
        Ok(n)
    }
}

/// R4 of the review of 5ee63d501: the packet after a leap of 20 s is looked at ahead of its time and does not read; then the clock is
/// far on, and a jump goes past it. The pictures did not stop, and nothing says so any more.
#[test]
fn a_jump_past_a_fault_takes_the_stop_back() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // two pictures, a leap, then 18 more; larger than a read-ahead, so each is read by itself
    let samples = (0..21i64).map(|i| SampleSpec { data: [vec![i as u8, 0], vec![0x55; 40 << 10]].concat(), dts: i * 1000, pts: if i < 2 { i } else { i + 500 } * 1000, duration: 1000, keyframe: i % 10 == 0 }).collect();
    let spec = TrackSpec::test_pattern(1, W as u16, H as u16, 25);
    let file = mkv(&[MediaTrack { spec, samples }], &MkvOptions::default());
    let whole = demux_core::Demuxer::open(file.clone()).unwrap();
    let file = std::sync::Arc::new(Bad(file, u64::MAX.into()));
    let d = demux_core::Demuxer::open_at(file.clone(), Default::default()).unwrap();
    file.1.store(whole.samples()[3].offset + 1_000, std::sync::atomic::Ordering::SeqCst);
    let vt = d.video_track().unwrap().clone();
    let mut p = Pictures::new(Pics::new(d, media::VDec::default(), vt, 0, 40), (W, H), 1 << 30).unwrap();
    // the three buffers are full, and the third is the picture after the leap
    let t = Instant::now();
    while p.counts().decoded < 3 && t.elapsed() < Duration::from_secs(10) {
        sys::sleep_ms(1);
    }
    let n = p.counts();
    assert_eq!((n.decoded, n.said, n.cut), (3, Some(words::PICTURES_DAMAGED), true));
    let got = Win::new().play(&mut p, 21_500, 1, 20);
    let n = p.counts();
    assert_eq!((p.done(), n.said, n.cut), (true, None, false));
    assert_eq!(got.last(), Some(&(520 * 40, 20)), "{got:?}");
}

#[test]
fn no_thread_is_no_film() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    sys::REFUSE.store(true, std::sync::atomic::Ordering::SeqCst);
    let none = Pictures::new(film(&[0, 1], None, 0), (W, H), 1 << 30).is_none();
    sys::REFUSE.store(false, std::sync::atomic::Ordering::SeqCst);
    assert!(none);
}
