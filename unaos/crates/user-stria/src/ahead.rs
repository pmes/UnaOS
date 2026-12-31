// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (LEDGER SR10301): a film's pictures, decoded ahead on another core. The kernel Player's shape, moved from its
// vplay.rs (`job_task`, `room`, `present`; KERNELSCALECOLS B978's QUEUE = 3): a worker reads, decodes and scales up to DEPTH
// pictures ahead of the clock into buffers of the window's picture size, and the program's own thread shows the newest one
// due; the older due ones are drops.
//
// The buffers come out of what the film's own admission left (budget.rs): 3 down to 0. With room for none (a 1080p film on a
// small heap) the worker decodes one picture ahead and keeps it in its decoder; when it is due the program's thread LENDS it
// the window's surface and waits while it is drawn. CODECSIZE (SR10637): no picture is ever decoded on the program's thread, so
// no packet can keep the window from a key, a seek, a resize or its close; a film the kernel gives no thread for is refused.
//
// A SEEK is posted, not waited for: the packet in work is stopped, and what comes of it is thrown away.
//
// TIMES THAT RESTART (SR10637): a packet more than a second before the last one begins a new count (two recordings in one file).
// What the decoder holds is shown, the decoder starts anew at the next keyframe, and the film goes on from where it was.
//
// THE LATE JUMP (STRIALATEJUMP): when the pictures are more than JUMP_MS behind the clock and the film has a later keyframe
// at or before the clock, decoding goes on from there. The pictures passed over are counted dropped.
//
// Wire: `:: STRIA: ahead pictures=<n> of=<w>x<h> ::` once per window size, `… jump from_ms=<n> to_ms=<n> ::` per jump.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use budget_core::Held;
use demux_core::{Demuxer, Packet, Track};

use crate::lock::Lock;
use crate::media::{Dst, Out, Show, VDec};
use crate::sys::{self, now_ms, sleep_ms};
use crate::{budget, reader, ui, Line, STALE_MS};

/// How many pictures ahead (`vid queue`'s number in the kernel).
const DEPTH: usize = 3;
const JUMP_MS: u64 = 1_000;
/// Room the buffers leave alone.
const SPARE: usize = 2 << 20;

/// What decoding has come to. `eos`: no picture is left in the file or the decoder.
#[derive(Clone, Copy, Default)]
pub struct Counts {
    pub decoded: u64,
    pub dropped: u64,
    /// Packets the decoder refused, and those of them from the last seek on: pictures the film owed.
    pub errs: u64,
    pub lost: u64,
    /// Pictures not shown because the film begins inside an intra refresh (SR11083); not lost. Those behind a seek or a jump into one are not in it.
    pub lead_in: u64,
    pub seen_ms: u64,
    pub eos: bool,
    /// The pictures stopped on a read error, not at the end.
    pub cut: bool,
    /// SR10636: what comes and goes while it plays: what the decoder has to say (budget.rs `words`), while it is so.
    pub say: Option<&'static str>,
    /// SR10603: why the pictures ended before the file did ([`reader::say_stop`], or a recording of another kind behind the film).
    pub said: Option<&'static str>,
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
    /// The track's own times moved by this (ns): not 0 after its count began anew.
    shift: i64,
    /// The latest packet time since the last seek (ns, moved).
    top: Option<i64>,
    /// The packet read ahead.
    ahead: Option<Packet>,
    /// The packets passed over while a new count waits for its keyframe.
    anew: Option<u32>,
    /// It was sought, or jumped: what is decoded is not the film's beginning any more.
    moved: bool,
    n: Counts,
}

/// A step ahead in time this large is looked at twice.
const FAR_NS: i64 = 10_000_000_000;
/// A new count without a keyframe for so many packets is decoded all the same.
const KEYLESS: u32 = 250;

impl Pics {
    pub fn new(d: Demuxer, dec: VDec, vt: Track, vpts0: i64, frame_ms: u64) -> Pics {
        Pics { d, dec, vt, vpts0, frame_ms, skip: 0, last: None, look_at: 0, shift: 0, top: None, ahead: None, anew: None, moved: false, n: Counts::default() }
    }

    /// The film's time of a track time (ns).
    fn ms(&self, ns: i64) -> u64 {
        ns.saturating_sub(self.vt.to_ns(self.vpts0)).max(0) as u64 / 1_000_000
    }

    /// The next packet of the track; `None`: there is none, or it could not be read.
    fn packet(&mut self) -> Option<Packet> {
        if self.ahead.is_some() {
            return self.ahead.take();
        }
        loop {
            match self.d.try_next_packet() {
                Ok(Some(p)) if p.track == self.vt.id => return Some(p),
                Ok(Some(_)) => {}
                Ok(None) => {
                    if self.d.damage().is_some_and(|d| d.other_kind()) {
                        self.n.said = Some(budget::words::FILM_OTHER_KIND);
                    }
                    return None;
                }
                Err(e) => {
                    // the pictures stop here and the end line says so: never a shorter film that passes
                    if !self.n.cut {
                        Line::new(b":: STRIA: packet error ").put(ui::fit(&alloc::format!("{}", e), 120).as_bytes()).put(b" ::").wire();
                    }
                    self.n.cut = true;
                    self.n.said = Some(reader::say_stop(&e));
                    return None;
                }
            }
        }
    }

    /// A step back larger than any reordering of pictures (ns).
    fn back(&self) -> i64 {
        (32 * self.frame_ms.min(1_000)).max(1_000) as i64 * 1_000_000
    }

    /// The next packet and its time on the film's own count. `Ok(None)`: the end. `Err`: the decoder's held pictures first.
    fn timed(&mut self) -> Result<Option<(Packet, i64)>, ()> {
        let frame = self.frame_ms as i64 * 1_000_000;
        loop {
            let Some(p) = self.packet() else { return Ok(None) };
            let raw = self.vt.to_ns(p.pts);
            let Some(top) = self.top else {
                self.top = Some(raw.saturating_add(self.shift));
                return Ok(Some((p, raw.saturating_add(self.shift))));
            };
            if let Some(n) = self.anew {
                if !p.keyframe && n < KEYLESS {
                    self.anew = Some(n + 1);
                    self.n.dropped += 1;
                    continue;
                }
                let at = top.saturating_add(frame * (n as i64 + 1));
                (self.shift, self.anew, self.top) = (at.saturating_sub(raw), None, Some(at));
                Line::new(b":: STRIA: times anew at_ms=").dec(self.ms(at) as i64).put(b" passed=").dec(n as i64).put(b" ::").wire();
                return Ok(Some((p, at)));
            }
            let mut at = raw.saturating_add(self.shift);
            if at < top.saturating_sub(self.back()) {
                self.ahead = Some(p);
                return Err(());
            }
            if at > top.saturating_add(FAR_NS) {
                // one packet's time alone is wrong when the next one is back where the film was
                self.ahead = self.packet();
                let next = self.ahead.as_ref().map(|p| self.vt.to_ns(p.pts).saturating_add(self.shift));
                if next.is_some_and(|n| n < at.saturating_sub(self.back()) && n >= top.saturating_sub(self.back())) {
                    at = top.saturating_add(frame);
                }
            }
            self.top = Some(top.max(at));
            return Ok(Some((p, at)));
        }
    }

    /// One packet decoded, a picture wanted at the clock `media` given to `show`.
    fn step(&mut self, media: &AtomicU64, show: &mut Show) -> Turn {
        if self.n.eos {
            return Turn::End;
        }
        self.jump(media.load(Ordering::Relaxed));
        let t0 = now_ms();
        let (pkt, ended) = match self.timed() {
            Ok(Some(p)) => (Some(p), false),
            Ok(None) => (None, true),
            Err(()) => (None, false),
        };
        let (data, pts_ns, key): (&[u8], i64, bool) = match &pkt {
            // the payload whole: demux_core has put a header-stripped track's `frame_prefix` in front (tests/stripped.rs)
            Some((p, at)) => (p.data.as_slice(), *at, p.keyframe),
            None => (&[], 0, false),
        };
        let t1 = now_ms();
        let (skip, fms, z) = (self.skip, self.frame_ms, self.vt.to_ns(self.vpts0));
        let to_ms = move |ns: i64| ns.saturating_sub(z).max(0) as u64 / 1_000_000;
        let stale = self.last.map_or(0, |t| t + STALE_MS); // none yet: the first is drawn, however late
        // from a seek on: the picture that covers `skip`, then every later one; judged by the clock when it is decoded
        let want = |pts: u64| pts + fms > skip && (pts + fms > media.load(Ordering::Relaxed) || pts >= stale);
        let pts_ms = to_ms(pts_ns);
        let drew = self.dec.draw_ms;
        if pkt.is_some() {
            self.dec.packet(key);
        }
        let r = self.dec.decode(data, key, pts_ns, &to_ms, &want, show);
        let drew = self.dec.draw_ms - drew;
        self.n.read_ms += t1.saturating_sub(t0);
        self.n.dec_ms += now_ms().saturating_sub(t1).saturating_sub(drew);
        self.n.draw_ms += drew;
        if pkt.is_none() && !self.dec.pending() {
            if ended {
                self.n.eos = true;
            } else {
                // the old count is all shown
                self.dec.reset();
                self.anew = Some(0);
            }
        }
        self.n.say = self.dec.say;
        if !self.moved {
            self.n.lead_in = self.dec.lead_in_pictures();
        }
        // SR10966: a lost H.264 picture is no error of the film's, and another may have come out with it
        if let Some(why) = self.dec.take_loss() {
            self.lose(&why, pts_ms);
        }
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
                self.lose(&e, pts_ms);
                Turn::Passed
            }
        }
    }

    /// The packet at `pts_ms` gave no picture, for this reason: the last one stands.
    fn lose(&mut self, why: &str, pts_ms: u64) {
        self.n.errs += 1;
        if pts_ms >= self.skip {
            self.n.seen_ms = self.n.seen_ms.max(pts_ms); // its film time went by with no picture
            self.n.lost += 1;
        }
        if self.n.errs <= 3 {
            Line::new(b":: STRIA: decode error pts_ms=").dec(pts_ms as i64).put(b" ").put(ui::fit(why, 80).as_bytes()).put(b" ::").wire();
        }
    }

    /// The late jump: to the last keyframe at or before the clock, when the cursor is still before it.
    fn jump(&mut self, media: u64) {
        let at = self.n.seen_ms;
        if media < at + JUMP_MS || media < self.look_at || self.last.is_none() || self.shift != 0 || self.anew.is_some() {
            // (after a new count a time names two places in the file)
            return;
        }
        self.look_at = media + JUMP_MS;
        let Some(i) = self.d.track_index(self.vt.id) else { return };
        let clock = self.vt.to_ns(self.vpts0) + media as i64 * 1_000_000;
        let Ok(Some(key)) = self.d.key_time(i, clock) else { return };
        let to = self.ms(key);
        if to <= at + self.frame_ms || !matches!(reader::seek(&mut self.d, i, clock), Ok(Some(_))) {
            return;
        }
        self.dec.reset();
        self.moved = true;
        (self.top, self.ahead) = (None, None);
        // what the look-ahead met lies behind now: the pictures did not stop there
        (self.n.said, self.n.cut) = (None, false);
        self.n.dropped += (to - at) / self.frame_ms.max(1);
        self.n.seen_ms = to;
        Line::new(b":: STRIA: jump from_ms=").dec(at as i64).put(b" to_ms=").dec(to as i64).put(b" ::").wire();
    }

    /// To `ms` (the film's time): the cursor at the keyframe at or before it. The wire has the keyframe's film time, -1 without one.
    fn seek(&mut self, ms: u64) {
        let target = self.vt.to_ns(self.vpts0) + ms as i64 * 1_000_000;
        let key = self.d.track_index(self.vt.id).map_or(Ok(None), |i| reader::seek(&mut self.d, i, target));
        self.dec.sought();
        self.moved = true;
        // a seek whose table would not read leaves the cursor where it was: no picture from there is shown as `ms`
        self.n.eos = key.is_err();
        self.n.said = None;
        self.n.cut |= key.is_err();
        if let Err(e) = &key {
            self.n.said = Some(reader::say_stop(e));
        }
        self.n.seen_ms = ms;
        self.n.say = self.dec.say;
        (self.skip, self.last, self.look_at) = (ms, None, 0);
        (self.shift, self.top, self.ahead, self.anew) = (0, None, None, None);
        let key = key.ok().flatten().map_or(-1, |k| (k - target) / 1_000_000 + ms as i64);
        Line::new(b":: STRIA: seek to_ms=").dec(ms as i64).put(b" key_ms=").dec(key).put(b" ::").wire();
    }
}

/// A picture's buffer, its size, and its bytes on the account the decoder draws from too.
struct Buf {
    px: Vec<u32>,
    w: usize,
    h: usize,
    _held: Held,
}

impl Buf {
    fn new(w: usize, h: usize) -> Option<Buf> {
        let held = budget::held(w * h * 4)?;
        Some(Buf { px: budget::filled(w * h, ui::OPAQUE)?, w, h, _held: held })
    }
}

/// A picture converted and waiting.
struct Shot {
    t: u64,
    b: Buf,
}

/// The window's surface, lent to the worker for one picture.
struct Lent {
    px: *mut u32,
    len: usize,
    stride: usize,
    w: usize,
    h: usize,
}
// SAFETY: made by `Pictures::take`, which holds the surface's borrow and waits until the worker has let go of it.
unsafe impl Send for Lent {}

/// What the worker says of the picture it holds in its decoder, with no buffer to put it into.
enum Offer {
    None,
    At(u64),
    /// The window's surface is there for it.
    Lent(Lent),
    /// The worker draws there. Then it is `None`, or already the next picture's time.
    Drawing,
}

/// The pictures waiting, the empty buffers, the size they have to be, and the counts as of the last step.
struct Queue {
    ready: VecDeque<Shot>,
    free: Vec<Buf>,
    w: usize,
    h: usize,
    /// No room for a buffer of that size: the worker draws into the window's surface.
    direct: bool,
    offer: Offer,
    /// A seek the worker has not taken up yet: what it is at is for nobody.
    seek: Option<u64>,
    n: Counts,
}

impl Queue {
    /// `b` empty again, unless the window has another size by now.
    fn back(&mut self, b: Buf) {
        if (b.w, b.h) == (self.w, self.h) {
            self.free.push(b);
        }
    }
}

/// What the two threads share. `q` is held for a moment only; `pics` is the worker's for its life.
struct Shared {
    pics: Lock<Pics>,
    q: Lock<Queue>,
    stop: AtomicBool,
    media: AtomicU64,
}

impl Shared {
    fn gone(&self) -> bool {
        self.stop.load(Ordering::Acquire) || sys::ended()
    }

    /// One picture's worth of work, and how long to sleep after it (0: there is more).
    fn turn(&self, p: &mut Pics) -> u64 {
        let seek = self.q.with(|q| {
            let ms = q.seek.take();
            if ms.is_some() {
                budget::cancel(false); // under the lock: a later seek sets it again
            }
            ms
        });
        if let Some(ms) = seek {
            p.seek(ms);
            self.q.with(|q| {
                if q.seek.is_none() {
                    q.n = p.n;
                }
            });
        }
        let Some(buf) = self.q.with(|q| q.free.pop().map(Some).or(q.direct.then_some(None))) else { return 3 };
        let Some(mut b) = buf else {
            let mut waited = 0;
            let r = p.step(&self.media, &mut |t, draw| self.lend(t, draw, &mut waited));
            p.n.dec_ms = p.n.dec_ms.saturating_sub(waited);
            self.q.with(|q| {
                if q.seek.is_none() {
                    q.n = p.n;
                }
            });
            return if matches!(r, Turn::End) { 10 } else { 0 };
        };
        let r = p.step(&self.media, &mut |_, draw| {
            draw(&mut Dst { px: &mut b.px, stride: b.w, w: b.w, h: b.h });
            true
        });
        self.q.with(|q| {
            if q.seek.is_some() {
                return q.back(b);
            }
            q.n = p.n;
            match r {
                Turn::Shown(t) if (b.w, b.h) == (q.w, q.h) => q.ready.push_back(Shot { t, b }),
                Turn::Shown(_) => q.n.dropped += 1, // a picture for the window as it was
                _ => q.back(b),
            }
            p.n = q.n;
        });
        if matches!(r, Turn::End) { 10 } else { 0 }
    }

    /// The picture of time `t` offered to the window until it is due, then drawn there. `false`: nobody wants it any more.
    fn lend(&self, t: u64, draw: &mut dyn FnMut(&mut Dst), waited: &mut u64) -> bool {
        let t0 = now_ms();
        self.q.with(|q| {
            if q.seek.is_none() {
                q.offer = Offer::At(t);
            }
        });
        let lent = loop {
            let r = self.q.with(|q| match core::mem::replace(&mut q.offer, Offer::Drawing) {
                Offer::Lent(l) => Some(Some(l)), // it waits for this: whatever else is asked comes after
                Offer::At(t) if q.seek.is_none() && !self.gone() => {
                    q.offer = Offer::At(t);
                    None
                }
                _ => {
                    q.offer = Offer::None;
                    Some(None)
                }
            });
            match r {
                Some(l) => break l,
                None => sleep_ms(1),
            }
        };
        *waited = now_ms().saturating_sub(t0);
        let Some(l) = lent else { return false };
        // SAFETY: `take` made it from the borrow it holds, and waits until the offer is neither `Lent` nor `Drawing`.
        let px = unsafe { core::slice::from_raw_parts_mut(l.px, l.len) };
        draw(&mut Dst { px, stride: l.stride, w: l.w, h: l.h });
        self.q.with(|q| q.offer = Offer::None);
        true
    }
}

/// The worker: until it is told to stop, or the program ends.
extern "C" fn work(arg: usize) -> ! {
    // SAFETY: `Pictures` keeps the box until it has joined this thread.
    let s = unsafe { &*(arg as *const Shared) };
    s.pics.with(|p| {
        while !s.gone() {
            let idle = s.turn(p);
            if idle > 0 {
                sleep_ms(idle);
            }
        }
    });
    sys::thread_exit()
}

/// A film's pictures: what [`crate::Session`] plays.
pub struct Pictures {
    s: Box<Shared>,
    worker: Option<sys::Thread>,
    /// The heap the film's admission left.
    left: usize,
}

impl Pictures {
    /// `size`: the window's picture rect. `left`: the room the film's own parts leave. `None`: no thread to decode on.
    pub fn new(p: Pics, size: (usize, usize), left: usize) -> Option<Pictures> {
        let q = Queue { ready: VecDeque::with_capacity(DEPTH), free: Vec::with_capacity(DEPTH), w: 0, h: 0, direct: false, offer: Offer::None, seek: None, n: Counts::default() };
        let s = Box::new(Shared { pics: Lock::new(p), q: Lock::new(q), stop: AtomicBool::new(false), media: AtomicU64::new(0) });
        let mut me = Pictures { s, worker: None, left };
        // the thread before the buffers: its stack is what a film cannot do without
        me.worker = Some(sys::Thread::spawn(work, &*me.s as *const Shared as usize)?);
        me.fit(size);
        Some(me)
    }

    /// Buffers for a picture rect of `size`. How many waiting pictures went with the old ones.
    fn fit(&mut self, (w, h): (usize, usize)) -> u64 {
        let one = budget::mul(w * h, 4).and_then(budget::class_checked).unwrap_or(usize::MAX);
        let n = (self.left.saturating_sub(SPARE + sys::THREAD_STACK) / one.max(1)).min(DEPTH);
        // the old ones first: the new ones are their room
        let gone = self.s.q.with(|q| {
            (q.w, q.h, q.direct) = (w, h, false);
            q.free.clear();
            let gone = q.ready.len() as u64;
            q.ready.clear();
            gone
        });
        let mut made = 0;
        while made < n {
            let Some(b) = Buf::new(w, h) else { break };
            self.s.q.with(|q| q.free.push(b));
            made += 1;
        }
        self.s.q.with(|q| q.direct = made == 0);
        Line::new(b":: STRIA: ahead pictures=").dec(made as i64).put(b" of=").dec(w as i64).put(b"x").dec(h as i64).put(b" ::").wire();
        gone
    }

    pub fn counts(&self) -> Counts {
        self.s.q.with(|q| q.n)
    }

    /// The time of the next picture waiting.
    pub fn next(&self) -> Option<u64> {
        self.s.q.with(|q| match q.offer {
            Offer::At(t) => Some(t),
            _ => q.ready.front().map(|s| s.t),
        })
    }

    /// The pictures are out: none left to decode and none waiting.
    pub fn done(&self) -> bool {
        self.s.q.with(|q| q.seek.is_none() && q.n.eos && q.ready.is_empty() && !matches!(q.offer, Offer::At(_)))
    }

    /// The clock, once a pass: the worker judges by it.
    pub fn tell(&self, media: u64) {
        self.s.media.store(media, Ordering::Relaxed);
    }

    /// The newest picture due at `media` (`still`: the next one, whatever its time), put into `out`; and how many older ones
    /// were due and passed over.
    pub fn take(&mut self, media: u64, still: bool, out: Dst) -> Option<(u64, u64)> {
        let len = out.px.len();
        let px = out.px.as_mut_ptr();
        let lent = self.s.q.with(|q| match q.offer {
            Offer::At(t) if still || t <= media => {
                q.offer = Offer::Lent(Lent { px, len, stride: out.stride, w: out.w, h: out.h });
                Some(t)
            }
            _ => None,
        });
        if let Some(t) = lent {
            // for as long as one picture is drawn, not decoded; the surface is the worker's until then
            while self.s.q.with(|q| matches!(q.offer, Offer::Lent(_) | Offer::Drawing)) {
                sys::leave_if_ended(); // the worker died with it
                sleep_ms(1);
            }
            return Some((t, 0));
        }
        let (shot, passed) = self.s.q.with(|q| {
            let (mut take, mut passed): (Option<Shot>, u64) = (None, 0);
            while q.ready.front().is_some_and(|s| s.t <= media || (still && take.is_none())) {
                if let Some(old) = take.take() {
                    passed += 1;
                    q.back(old.b);
                }
                take = q.ready.pop_front();
            }
            (take, passed)
        });
        let Shot { t, b } = shot?;
        let (cw, ch) = (b.w.min(out.w), b.h.min(out.h));
        for y in 0..ch {
            out.px[y * out.stride..y * out.stride + cw].copy_from_slice(&b.px[y * b.w..y * b.w + cw]);
        }
        self.s.q.with(|q| q.back(b));
        Some((t, passed))
    }

    /// To `ms` (the film's time), by the worker as soon as it has let go of the packet it is at: not waited for.
    pub fn seek(&mut self, ms: u64) {
        self.tell(ms);
        self.s.q.with(|q| {
            while let Some(s) = q.ready.pop_front() {
                q.back(s.b);
            }
            if matches!(q.offer, Offer::At(_)) {
                q.offer = Offer::None;
            }
            q.seek = Some(ms);
            (q.n.eos, q.n.seen_ms) = (false, ms);
            budget::cancel(true);
        });
    }

    /// The window's picture rect is another: new buffers. The film goes on; the picture in work, made for the old rect, is
    /// passed over. How many waiting pictures went with the old buffers.
    pub fn resized(&mut self, size: (usize, usize)) -> u64 {
        self.fit(size)
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.s.stop.store(true, Ordering::Release);
        budget::leave(true);
        self.worker = None; // joined
        budget::leave(false);
        budget::cancel(false); // a seek it never took up
    }
}
