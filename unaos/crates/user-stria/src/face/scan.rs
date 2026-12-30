// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// STRIACUT (SR10301): the clips' first pictures and the waveforms, moved from the kernel's vplay.rs (STRIAKTHUMBS SR9019,
// STRIAKWAVEFORM SR9059, STRIAKWAVEPARTIAL SR9102). The kernel made them on its decode task while its queue was full; here a
// pass makes one slice (one decoded picture, or a tenth of a second of sound) and never while a picture is due. The keep is a
// share of bytes (budget.rs `FACE`), not a count of 64.
//
// WHAT IS ASKED is timeline_core's (`thumb_want`, `peaks_seen`, then `peaks_want`): what the band shows first. A waveform is
// painted as it grows. A sound the band shows may take the bytes of the ones it does not, least recently seen first; one it
// does not show opens only in free bytes, else it waits until it is shown.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use audio_core::AudioDecoder as _;
use timeline_core::render::{Error, Picture, VideoRun, NOT_YET};
use timeline_core::view::{self, Canvas, Layout, Order, PeakSource, Peaks, Still, PEAKS_PER_SEC};
use timeline_core::{Kind, SizePolicy, SourceId, SourceIndex, Timeline};

use crate::edl::play::Player;
use crate::desk::{Got, Seat};
use crate::edl::source::{Made, Reels, Task, VRun};
use crate::sys::now_ms;
use crate::{budget, media};

/// The most the kept pictures take (a head is at most 128 x 36 x 4 bytes), and the waveforms.
const THUMB_BYTES: usize = 512 << 10;
const PEAK_BYTES: u64 = 1 << 20;
/// One waveform's most buckets (an hour at `PEAKS_PER_SEC`).
const PEAK_MAX: u64 = 360_000;
/// The band is repainted for a growing waveform at most this often (ms).
const PAINT_MS: u64 = 100;

type Pic = <VRun as VideoRun>::Pic;

/// The worker has not got to it: the next pass asks again.
fn later(e: &Error) -> bool {
    matches!(e, Error::Growing { what: NOT_YET, .. })
}

/// A clip's first picture being made: decoded from its keyframe, one picture a slice.
struct PicRun {
    key: (SourceId, i64),
    run: VRun,
    /// Its time on the reel's clock (ns).
    goal: i64,
    last: Option<Pic>,
}

/// A sound being read for its waveform.
struct PeakRun {
    src: SourceId,
    dec: audio_core::Decoder,
    rate: u32,
    ch: u16,
    /// The buckets it may reach, and has.
    cap: u64,
    n: u64,
    buf: Vec<f32>,
}

#[derive(Default)]
pub struct Scan {
    /// By source and source tick (`None`: asked, no picture), each with when it was made.
    thumbs: BTreeMap<(SourceId, i64), (u64, Option<Still>)>,
    bytes: usize,
    seq: u64,
    pic: Option<PicRun>,
    /// A sequence's file being read for one.
    file: Option<((SourceId, i64), Seat<Task>)>,
    /// What the live picture's decoder may hold (bytes), and the longest slice of one (ms).
    pic_need: usize,
    pic_ms: u64,
    peaks: BTreeMap<SourceId, Option<Peaks>>,
    /// Changes whenever a waveform does.
    gen: u64,
    sound: Option<PeakRun>,
    stamp: u64,
    seen: BTreeMap<SourceId, u64>,
    deferred: BTreeSet<SourceId>,
    painted: u64,
}

impl PeakSource for Scan {
    fn peaks(&self, src: SourceId) -> Option<&Peaks> {
        self.peaks.get(&src).and_then(|p| p.as_ref())
    }
    fn gain_q16(&self, cdb: i32) -> i64 {
        audio_core::ramp::gain_q16(cdb)
    }
    fn thumb(&self, src: SourceId, tick: i64) -> Option<&Still> {
        self.thumbs.get(&(src, tick)).and_then(|e| e.1.as_ref())
    }
    fn generation(&self) -> Option<u64> {
        Some(self.gen)
    }
}

impl Scan {
    /// The picture being made may be kept while the player works: all it was admitted at is still free beside it.
    pub fn may_stay(&self, p: &Player) -> bool {
        (self.pic.is_none() && self.file.is_none()) || budget::room() >= p.adm.need
    }
    pub fn drop_picture(&mut self) {
        (self.pic, self.file) = (None, None);
    }

    /// One slice. `shown`: this pass showed a picture, so the next is a frame away. `true`: the band has something new.
    pub fn slice(&mut self, p: &mut Player, l: &Layout, shown: bool) -> bool {
        let idle = !p.busy();
        if !idle && !shown {
            return false;
        }
        let tb = p.st.timeline.tb;
        // a frame's time leaves a picture's slice room while playing only when it is half of it at most
        if idle || 2 * self.pic_ms * 1_000_000 <= tb.to_ns(1).max(0) as u64 {
            let t = now_ms();
            if let Some(new) = self.picture(p, l, idle) {
                self.pic_ms = self.pic_ms.max(now_ms().saturating_sub(t));
                return new;
            }
        }
        self.waveform(&p.reels, &p.st.timeline, l)
    }

    fn keep(&mut self, key: (SourceId, i64), still: Option<Still>) {
        let size = |s: &Option<Still>| s.as_ref().map_or(0, |s| s.rgba.len());
        let need = size(&still);
        while self.bytes + need > THUMB_BYTES {
            let Some(old) = self.thumbs.iter().filter(|e| (e.1).1.is_some()).min_by_key(|e| (e.1).0).map(|e| *e.0) else { break };
            self.bytes -= self.thumbs.remove(&old).map_or(0, |e| size(&e.1));
        }
        self.seq += 1;
        self.bytes += need;
        if let Some(was) = self.thumbs.insert(key, (self.seq, still)) {
            self.bytes -= size(&was.1);
        }
    }

    /// A step of the picture being made, or the next one asked for. `None`: none is wanted.
    fn picture(&mut self, p: &mut Player, l: &Layout, idle: bool) -> Option<bool> {
        if let Some((key, seat)) = self.file.take() {
            let made = match seat.next() {
                Got::Wait => {
                    self.file = Some((key, seat));
                    return Some(false);
                }
                Got::Ready(Made::File(r)) => r.ok(),
                _ => None,
            };
            let fit = p.st.timeline.source(key.0).map_or(SizePolicy::Letterbox, |s| s.size_policy);
            let still = made.and_then(|d| head(&Still { width: d.w, height: d.h, rgba: d.rgba }, p.prog(), fit));
            self.keep(key, still);
            return Some(true);
        }
        let Some(mut r) = self.pic.take() else {
            let key = view::thumb_want(&p.st.timeline, l, &|s, k| self.thumbs.get(&(s, k)).map(|e| e.1.as_ref().map(|s| s.width as i64)))?;
            let goal = p.st.timeline.tb.to_ns(key.1);
            if let Some((n, w, h)) = p.reels.seq(key.0).and_then(|q| Some((timeline_core::seq::file_at(q.facts().first, u64::try_from(key.1).ok()?, q.facts().rate)?, q.w, q.h))) {
                if budget::room() < (w as usize * h as usize).saturating_mul(12).saturating_add(p.adm.need) {
                    if idle {
                        self.keep(key, None);
                    }
                    return idle.then_some(false);
                }
                match p.reels.file(key.0, n, true) {
                    Ok(seat) => self.file = Some((key, seat)),
                    Err(_) => self.keep(key, None),
                }
                return Some(false);
            }
            let v = p.reels.get(key.0).and_then(|r| r.video.as_ref()).map(|v| (v.track.width as usize, v.track.height as usize, media::bytes_per_px(&v.track.codec), v.pic_bytes));
            let Some((w, h, per, pic)) = v else {
                self.keep(key, None); // a title, or a reel with sound alone
                return Some(false);
            };
            // its decoder, two pictures and one whole picture of colour; beside a playing edit, all that edit was admitted at
            let need = (w * h).saturating_mul(per + 8).saturating_add(2 * pic).saturating_add(budget::CURSOR);
            if budget::room() < need.saturating_add(p.adm.need) {
                if idle && budget::room() < need {
                    self.keep(key, None);
                    return Some(false);
                }
                if !idle {
                    return None;
                }
            }
            let from = p.reels.keyframe_ns(key.0, Kind::Video, goal).unwrap_or(0);
            match p.reels.clip(key.0, from, true) {
                Ok(run) => self.pic = Some(PicRun { key, run, goal, last: None }),
                Err(_) => self.keep(key, None),
            }
            self.pic_need = need;
            return Some(false);
        };
        let done = match r.run.pull() {
            Ok(Some(pic)) => {
                let t = pic.pts_ns() - r.run.origin_ns();
                if t <= r.goal || r.last.is_none() {
                    r.last = Some(pic);
                }
                t >= r.goal
            }
            Err(e) if later(&e) => false,
            Ok(None) | Err(_) => true,
        };
        if !done {
            self.pic = Some(r);
            return Some(false);
        }
        let fit = p.st.timeline.source(r.key.0).map_or(SizePolicy::Letterbox, |s| s.size_policy);
        let still = r.last.and_then(|pic| head(&whole(&pic)?, p.prog(), fit));
        self.keep(r.key, still);
        Some(true)
    }

    /// One step of the sound being read, or the next one asked for. `true`: the band has something new.
    fn waveform(&mut self, reels: &Reels, tl: &Timeline, l: &Layout) -> bool {
        if let Some(mut r) = self.sound.take() {
            let step = (if r.rate % PEAKS_PER_SEC == 0 { r.rate / 10 } else { r.rate }) as usize;
            let ch = r.ch.max(1) as usize;
            r.buf.resize(step * ch, 0.0);
            let got = r.dec.next(&mut r.buf).unwrap_or(0);
            let more = (got > 0).then(|| view::peaks_of(r.rate, r.ch, &r.buf[..got * ch], PEAKS_PER_SEC));
            r.n += more.as_ref().map_or(0, |m| m.buckets.len() as u64);
            let over = r.n > r.cap;
            let done = got != step || over;
            self.gen += 1;
            let Some(e) = self.peaks.get_mut(&r.src) else { return true }; // its bytes went to another
            if over {
                *e = None;
            } else if let (Some(p), Some(m)) = (e.as_mut(), more) {
                p.buckets.extend(m.buckets);
            }
            if !done {
                self.sound = Some(r);
            }
            let now = now_ms();
            if done || now.saturating_sub(self.painted) >= PAINT_MS {
                self.painted = now;
                return true;
            }
            return false;
        }
        self.stamp += 1;
        for s in view::peaks_seen(tl, l) {
            self.seen.insert(s, self.stamp);
        }
        let visible = view::peaks_seen(tl, l).find(|s| !self.peaks.contains_key(s));
        let rest = || view::peaks_want(tl, &|s| self.peaks.contains_key(&s) || self.deferred.contains(&s));
        let Some(src) = visible.or_else(rest) else { return false };
        self.deferred.remove(&src);
        let seen = visible.is_some();
        let held = self.held(|_| true);
        let unseen = if seen { self.held(|s| self.seen.get(&s) != Some(&self.stamp)) } else { 0 };
        self.gen += 1;
        match open(reels, src, PEAK_BYTES.saturating_sub(held - unseen)) {
            Ok(Some((run, want))) => {
                if seen {
                    self.evict(want);
                }
                self.peaks.insert(src, Some(Peaks { per_sec: PEAKS_PER_SEC, buckets: Vec::new(), chans: Vec::new(), lod: Vec::new() }));
                self.sound = Some(run);
            }
            Err(true) if !seen => {
                self.deferred.insert(src);
            }
            Ok(None) | Err(_) => {
                self.peaks.insert(src, None);
            }
        }
        false
    }

    /// The bytes of the waveforms `of` picks.
    fn held(&self, of: impl Fn(SourceId) -> bool) -> u64 {
        self.peaks.iter().filter(|(s, _)| of(**s)).filter_map(|(_, p)| p.as_ref()).map(|p| p.buckets.len() as u64).sum()
    }

    /// Waveforms the band does not show go, least recently seen first, until `need` more bytes fit.
    fn evict(&mut self, need: u64) {
        while self.held(|_| true).saturating_add(need) > PEAK_BYTES {
            let last = |s: &SourceId| self.seen.get(s).copied().unwrap_or(0);
            let Some(s) = self.peaks.iter().filter(|(s, p)| p.is_some() && last(s) != self.stamp).min_by_key(|(s, _)| last(s)).map(|(s, _)| *s) else { return };
            self.peaks.remove(&s);
        }
    }
}

/// `pic` as a clip's head (`view::head_size` of the programme) by the reel's size policy.
fn head(pic: &Still, prog: (u32, u32), fit: SizePolicy) -> Option<Still> {
    let (tw, th) = view::head_size(prog.0, prog.1)?;
    let mut c = Canvas::new(tw, th, Order::Rgba);
    c.blit_policy(pic, 0, 0, tw, th, fit);
    Some(Still { width: tw, height: th, rgba: c.px })
}

/// A decoded picture's colours.
fn whole(pic: &Pic) -> Option<Still> {
    let (width, height) = pic.size();
    let n = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    let mut rgba = Vec::new();
    rgba.try_reserve_exact(n).ok()?;
    rgba.resize(n, 0);
    pic.rgba_into(&mut rgba);
    Some(Still { width, height, rgba })
}

/// Source `src`'s sound opened for its waveform within `room` bytes, and the buckets its stated length asks. `Ok(None)`: no
/// sound; `Err(true)`: too long for the room; `Err(false)`: no decoder for it.
fn open(reels: &Reels, src: SourceId, room: u64) -> Result<Option<(PeakRun, u64)>, bool> {
    let Some(r) = reels.get(src) else { return Ok(None) };
    let Some(a) = r.audio.as_ref() else { return Ok(None) };
    if !a.plays {
        return Err(false);
    }
    let cap = PEAK_MAX.min(room);
    let stated = (r.demux.tracks()[a.i].duration_ns as u128 * PEAKS_PER_SEC as u128).div_ceil(1_000_000_000) as u64;
    if stated > cap {
        return Err(true);
    }
    let dec = audio_core::Decoder::from_source(audio_core::container::open_demuxed(r.demux.share()).map_err(|_| false)?);
    let info = dec.info();
    if info.rate == 0 {
        return Err(false);
    }
    Ok(Some((PeakRun { src, dec, rate: info.rate, ch: info.channels.max(1), cap, n: 0, buf: Vec::new() }, stated)))
}
