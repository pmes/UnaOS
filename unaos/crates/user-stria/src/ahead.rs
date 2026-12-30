// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): a film's pictures, decoded ahead on another core. The kernel Player's shape, moved from its
// vplay.rs (`job_task`, `room`, `present`; KERNELSCALECOLS B978's QUEUE = 3): a worker reads, decodes and scales up to DEPTH
// pictures ahead of the clock into buffers of the window's picture size, and the program's own thread shows the newest one
// due; the older due ones are drops.
//
// The buffers come out of what the film's own admission left (budget.rs): 3 down to 1. With room for none (a 1080p VP9 film),
// or no thread from the kernel, there is no worker: the program's thread decodes one picture at a time straight into the
// window, as before this file.
//
// THE LATE JUMP (STRIALATEJUMP): when the pictures are more than JUMP_MS behind the clock and the film has a later keyframe
// at or before the clock, decoding goes on from there. The pictures passed over are counted dropped.
//
// Wire: `:: STRIA: ahead pictures=<n> of=<w>x<h> ::` once per window size, `… jump from_ms=<n> to_ms=<n> ::` per jump.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use demux_core::{Demuxer, Track};

use crate::media::{Dst, Out, VDec};
use crate::sys::{self, now_ms, sleep_ms};
use crate::{budget, reader, ui, Line, STALE_MS};

/// How many pictures ahead (`vid queue`'s number in the kernel).
const DEPTH: usize = 3;
const JUMP_MS: u64 = 1_000;
/// Room the buffers leave alone.
const SPARE: usize = 2 << 20;

/// A value one thread at a time holds. The holder may sleep in a read, so a waiter does not spin for long.
struct Lock<T> {
    held: AtomicBool,
    v: UnsafeCell<T>,
}
// SAFETY: `v` is reached only through `with`, by the thread that set `held`.
unsafe impl<T> Sync for Lock<T> {}

impl<T> Lock<T> {
    fn new(v: T) -> Lock<T> {
        Lock { held: AtomicBool::new(false), v: UnsafeCell::new(v) }
    }
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut n = 0u32;
        while self.held.swap(true, Ordering::Acquire) {
            n += 1;
            if n < 64 {
                core::hint::spin_loop();
            } else {
                sys::leave_if_ended(); // the holder died with it
                sleep_ms(1);
            }
        }
        let r = f(unsafe { &mut *self.v.get() });
        self.held.store(false, Ordering::Release);
        r
    }
}

/// What decoding has come to. `eos`: no picture is left in the file or the decoder.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub decoded: u64,
    pub dropped: u64,
    /// Packets the decoder refused, and those of them from the last seek on: pictures the film owed.
    pub errs: u64,
    pub lost: u64,
    pub seen_ms: u64,
    pub eos: bool,
    /// The pictures stopped on a read error, not at the end.
    pub cut: bool,
    /// SR10636: what a person is to be told of the film (budget.rs `words`), once there is something.
    pub say: Option<&'static str>,
    /// Wall ms spent reading, decoding, and scaling and converting.
    pub read_ms: u64,
    pub dec_ms: u64,
    pub draw_ms: u64,
}

enum Turn {
    Shown(u64),
    Passed,
    End,
}

/// The picture half of a film: its cursor and its decoder.
pub struct Pics {
    d: Demuxer,
    dec: VDec,
    vt: Track,
    vpts0: i64,
    pub frame_ms: u64,
    skip: u64,
    /// The last picture converted since the last seek.
    last: Option<u64>,
    /// Behind the clock with no keyframe to jump to: not looked for again before the clock reads this.
    look_at: u64,
    n: Counts,
}

impl Pics {
    pub fn new(d: Demuxer, dec: VDec, vt: Track, vpts0: i64, frame_ms: u64) -> Pics {
        Pics { d, dec, vt, vpts0, frame_ms, skip: 0, last: None, look_at: 0, n: Counts::default() }
    }

    /// The film's time of a track time (ns).
    fn ms(&self, ns: i64) -> u64 {
        (ns - self.vt.to_ns(self.vpts0)).max(0) as u64 / 1_000_000
    }

    /// One packet decoded, a picture wanted at the clock `media` converted into `out`.
    fn step(&mut self, media: u64, out: &mut Dst) -> Turn {
        if self.n.eos {
            return Turn::End;
        }
        self.jump(media);
        let t0 = now_ms();
        let mut ended = false;
        let pkt = loop {
            match self.d.try_next_packet() {
                Ok(Some(p)) if p.track == self.vt.id => break Some(p),
                Ok(Some(_)) => continue,
                Ok(None) => {
                    ended = true;
                    break None;
                }
                Err(e) => {
                    // the pictures stop here and the end line says so: never a shorter film that passes
                    if !self.n.cut {
                        Line::new(b":: STRIA: packet error ").put(ui::fit(&alloc::format!("{}", e), 120).as_bytes()).put(b" ::").wire();
                    }
                    self.n.cut = true;
                    ended = true;
                    break None;
                }
            }
        };
        let (data, pts_ns, key): (&[u8], i64, bool) = match &pkt {
            // the payload whole: demux_core has put a header-stripped track's `frame_prefix` in front (tests/stripped.rs)
            Some(p) => (p.data.as_slice(), self.vt.to_ns(p.pts), p.keyframe),
            None => (&[], 0, false),
        };
        let t1 = now_ms();
        let (skip, fms, z) = (self.skip, self.frame_ms, self.vt.to_ns(self.vpts0));
        let to_ms = move |ns: i64| (ns - z).max(0) as u64 / 1_000_000;
        let stale = self.last.map_or(0, |t| t + STALE_MS); // none yet: the first is drawn, however late
        // from a seek on: the picture that covers `skip`, then every later one
        let want = move |pts: u64| pts + fms > skip && (pts + fms > media || pts >= stale);
        let pts_ms = to_ms(pts_ns);
        let drew = self.dec.draw_ms;
        let r = self.dec.decode(data, key, pts_ns, &to_ms, &want, out);
        let drew = self.dec.draw_ms - drew;
        self.n.read_ms += t1.saturating_sub(t0);
        self.n.dec_ms += now_ms().saturating_sub(t1).saturating_sub(drew);
        self.n.draw_ms += drew;
        self.n.eos = ended && !self.dec.pending();
        self.n.say = self.dec.say;
        match r {
            Ok(Out::Shown(t)) => {
                self.n.decoded += 1;
                self.n.seen_ms = self.n.seen_ms.max(t);
                self.last = Some(t);
                Turn::Shown(t)
            }
            Ok(Out::Dropped(t)) => {
                self.n.decoded += 1;
                if t >= skip {
                    self.n.seen_ms = self.n.seen_ms.max(t);
                    self.n.dropped += 1;
                }
                Turn::Passed
            }
            Ok(Out::None) => Turn::Passed,
            Err(e) => {
                self.n.errs += 1;
                if pts_ms >= skip {
                    self.n.seen_ms = self.n.seen_ms.max(pts_ms); // its film time went by with no picture
                    self.n.lost += 1;
                }
                if self.n.errs <= 3 {
                    Line::new(b":: STRIA: decode error pts_ms=").dec(pts_ms as i64).put(b" ").put(ui::fit(&e, 80).as_bytes()).put(b" ::").wire();
                }
                Turn::Passed
            }
        }
    }

    /// The late jump: to the last keyframe at or before the clock, when the cursor is still before it.
    fn jump(&mut self, media: u64) {
        let at = self.n.seen_ms;
        if media < at + JUMP_MS || media < self.look_at || self.last.is_none() {
            return;
        }
        self.look_at = media + JUMP_MS;
        let Some(i) = self.d.track_index(self.vt.id) else { return };
        let clock = self.vt.to_ns(self.vpts0) + media as i64 * 1_000_000;
        let Ok(Some((_, key))) = self.d.keyframe_at_or_before(i, clock) else { return };
        let to = self.ms(key);
        if to <= at + self.frame_ms || !matches!(reader::seek(&mut self.d, i, clock), Ok(Some(_))) {
            return;
        }
        self.dec.reset();
        self.n.dropped += (to - at) / self.frame_ms.max(1);
        self.n.seen_ms = to;
        Line::new(b":: STRIA: jump from_ms=").dec(at as i64).put(b" to_ms=").dec(to as i64).put(b" ::").wire();
    }

    /// To `ms` (the film's time): the cursor at the keyframe at or before it. The keyframe's film time, `None` without one.
    fn seek(&mut self, ms: u64) -> Option<i64> {
        let target = self.vt.to_ns(self.vpts0) + ms as i64 * 1_000_000;
        let key = self.d.track_index(self.vt.id).map_or(Ok(None), |i| reader::seek(&mut self.d, i, target));
        self.dec.sought();
        // a seek whose table would not read leaves the cursor where it was: no picture from there is shown as `ms`
        self.n.eos = key.is_err();
        self.n.cut |= key.is_err();
        self.n.seen_ms = ms;
        (self.skip, self.last, self.look_at) = (ms, None, 0);
        key.ok().flatten().map(|k| (k - target) / 1_000_000 + ms as i64)
    }
}

/// A picture converted and waiting.
struct Shot {
    t: u64,
    px: Vec<u32>,
}

/// The pictures waiting, the empty buffers, their size, and the counts as of the last step.
struct Queue {
    ready: VecDeque<Shot>,
    free: Vec<Vec<u32>>,
    w: usize,
    h: usize,
    n: Counts,
}

/// What the two threads share. Lock order: `pics`, then `q`.
struct Shared {
    pics: Lock<Pics>,
    q: Lock<Queue>,
    /// The program's thread wants `pics`: the worker stays out until it has had it.
    asked: AtomicBool,
    stop: AtomicBool,
    media: AtomicU64,
}

impl Shared {
    /// One picture's worth of work, and how long to sleep after it (0: there is more).
    fn turn(&self) -> u64 {
        self.pics.with(|p| {
            let Some((mut px, w, h)) = self.q.with(|q| q.free.pop().map(|b| (b, q.w, q.h))) else { return 3 };
            let r = p.step(self.media.load(Ordering::Relaxed), &mut Dst { px: &mut px, stride: w, w, h });
            self.q.with(|q| {
                q.n = p.n;
                match r {
                    Turn::Shown(t) => q.ready.push_back(Shot { t, px }),
                    _ => q.free.push(px),
                }
            });
            if matches!(r, Turn::End) { 10 } else { 0 }
        })
    }
}

/// The worker: until it is told to stop, or the program ends.
extern "C" fn work(arg: usize) -> ! {
    // SAFETY: `Pictures` keeps the box until it has joined this thread.
    let s = unsafe { &*(arg as *const Shared) };
    while !s.stop.load(Ordering::Acquire) && !sys::ended() {
        let idle = if s.asked.load(Ordering::Acquire) { 1 } else { s.turn() };
        if idle > 0 {
            sleep_ms(idle);
        }
    }
    sys::thread_exit()
}

/// A film's pictures: what [`crate::Session`] plays.
pub struct Pictures {
    s: Box<Shared>,
    /// `None`: the program's thread decodes, straight into the window.
    worker: Option<sys::Thread>,
    /// The heap the film's admission left.
    left: usize,
    /// The buffers' bytes, on the account the decoder draws from too.
    held: Vec<budget::Held>,
    /// No worker: the picture drawn in the window and not yet due.
    here: Option<u64>,
}

impl Pictures {
    /// `size`: the window's picture rect. `left`: the room the film's own parts leave.
    pub fn new(p: Pics, size: (usize, usize), left: usize) -> Pictures {
        let q = Queue { ready: VecDeque::with_capacity(DEPTH), free: Vec::with_capacity(DEPTH), w: 0, h: 0, n: Counts::default() };
        let s = Box::new(Shared { pics: Lock::new(p), q: Lock::new(q), asked: AtomicBool::new(false), stop: AtomicBool::new(false), media: AtomicU64::new(0) });
        let mut me = Pictures { s, worker: None, left, held: Vec::new(), here: None };
        me.fit(size);
        me
    }

    /// Buffers for a picture rect of `size`, and the worker when there is one to fill.
    fn fit(&mut self, (w, h): (usize, usize)) {
        let one = budget::mul(w * h, 4).and_then(budget::class_checked).unwrap_or(usize::MAX);
        let n = (self.left.saturating_sub(SPARE + sys::THREAD_STACK) / one.max(1)).min(DEPTH);
        let held = &mut self.held;
        self.s.q.with(|q| {
            q.ready.clear();
            q.free.clear();
            held.clear();
            (q.w, q.h) = (w, h);
            for _ in 0..n {
                let Some(room) = budget::Held::new(w * h * 4) else { break };
                let mut b: Vec<u32> = Vec::new();
                if b.try_reserve_exact(w * h).is_err() {
                    break;
                }
                b.resize(w * h, ui::OPAQUE);
                q.free.push(b);
                held.push(room);
            }
        });
        let mut n = self.s.q.with(|q| q.free.len());
        if n > 0 && self.worker.is_none() {
            self.s.stop.store(false, Ordering::Release);
            self.worker = sys::Thread::spawn(work, &*self.s as *const Shared as usize);
        }
        if n == 0 || self.worker.is_none() {
            self.quit();
            self.s.q.with(|q| q.free.clear());
            self.held.clear();
            n = 0;
        }
        Line::new(b":: STRIA: ahead pictures=").dec(n as i64).put(b" of=").dec(w as i64).put(b"x").dec(h as i64).put(b" ::").wire();
    }

    /// The worker told to stop, and gone.
    fn quit(&mut self) {
        self.s.stop.store(true, Ordering::Release);
        self.worker = None; // joined
    }

    /// `f` over the cursor and the decoder, the worker kept out; what was waiting is gone. How many that was.
    fn hold<R>(&mut self, f: impl FnOnce(&mut Pics) -> R) -> (R, u64) {
        self.s.asked.store(true, Ordering::Release);
        let r = self.s.pics.with(|p| {
            let r = f(p);
            let gone = self.s.q.with(|q| {
                q.n = p.n;
                let n = q.ready.len() as u64;
                while let Some(s) = q.ready.pop_front() {
                    q.free.push(s.px);
                }
                n
            });
            (r, gone)
        });
        self.s.asked.store(false, Ordering::Release);
        (r.0, r.1 + self.here.take().is_some() as u64)
    }

    pub fn counts(&self) -> Counts {
        self.s.q.with(|q| q.n)
    }

    /// The time of the next picture waiting.
    pub fn next(&self) -> Option<u64> {
        self.here.or_else(|| self.s.q.with(|q| q.ready.front().map(|s| s.t)))
    }

    /// The pictures are out: none left to decode and none waiting.
    pub fn done(&self) -> bool {
        self.here.is_none() && self.s.q.with(|q| q.n.eos && q.ready.is_empty())
    }

    /// The clock, once a pass; with no worker, one packet decoded into `out` when none waits. `false`: nothing was decoded.
    pub fn pass(&mut self, media: u64, out: Dst) -> bool {
        self.s.media.store(media, Ordering::Relaxed);
        if self.worker.is_some() || self.here.is_some() {
            return false;
        }
        let mut out = out;
        let (r, n) = self.s.pics.with(|p| (p.step(media, &mut out), p.n));
        self.s.q.with(|q| q.n = n);
        if let Turn::Shown(t) = r {
            self.here = Some(t);
        }
        !matches!(r, Turn::End)
    }

    /// The newest picture due at `media` (`still`: the next one, whatever its time), put into `out`; and how many older ones
    /// were due and passed over.
    pub fn take(&mut self, media: u64, still: bool, out: Dst) -> Option<(u64, u64)> {
        if self.worker.is_none() {
            return self.here.take_if(|t| still || *t <= media).map(|t| (t, 0));
        }
        let (shot, passed, w, h) = self.s.q.with(|q| {
            let (mut take, mut passed): (Option<Shot>, u64) = (None, 0);
            while q.ready.front().is_some_and(|s| s.t <= media || (still && take.is_none())) {
                if let Some(old) = take.take() {
                    passed += 1;
                    q.free.push(old.px);
                }
                take = q.ready.pop_front();
            }
            (take, passed, q.w, q.h)
        });
        let s = shot?;
        let (cw, ch) = (w.min(out.w), h.min(out.h));
        for y in 0..ch {
            out.px[y * out.stride..y * out.stride + cw].copy_from_slice(&s.px[y * w..y * w + cw]);
        }
        self.s.q.with(|q| q.free.push(s.px));
        Some((s.t, passed))
    }

    /// See [`Pics::seek`]. It does not wait for the packet being decoded: that one is stopped.
    pub fn seek(&mut self, ms: u64) -> Option<i64> {
        self.s.media.store(ms, Ordering::Relaxed); // the worker judges by the clock it is given
        budget::cancel(true);
        self.hold(|p| {
            budget::cancel(false); // the worker is out
            p.seek(ms)
        })
        .0
    }

    /// The window's picture rect is another: new buffers. How many waiting pictures went with the old ones. `sought`: a seek
    /// follows, so the packet being decoded is stopped; else it is waited for (its share of work at most), as the film goes on
    /// from it.
    pub fn resized(&mut self, size: (usize, usize), sought: bool) -> u64 {
        budget::cancel(sought);
        self.quit(); // no buffer of the old size is in work
        budget::cancel(false);
        let ((), gone) = self.hold(|_| ());
        self.fit(size);
        gone
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        budget::cancel(true);
        self.quit();
        budget::cancel(false);
    }
}
