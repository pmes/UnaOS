// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! STRIARENDER: the video road, moved from Stria's render (`handlers/stria/src/nle.rs` `vid_frame`, `Vid::show`,
//! `vid_back`, `reel_rgba`, `cropped`, `vmix_frame`, `stack_rgba`, `shows_alone`, `xformed`) and generic over the face's
//! [`Source`]: the step's own run (`live`), the transition / opacity layer's (`mix`) and one run per stack layer, moved
//! between slots by timeline_core's handoff (`vmix::hand_on`, `take_outgoing`, `take_stack`). A run opens at the
//! keyframe at or before its target and only reads forward; the picture shown is the first within half a tick of the
//! target, earlier ones decoded unseen, a later one holding the last (a slower source repeats); a run stepping
//! backwards is served from its cache of the last pictures it decoded (`schedule::back_step`).

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use super::guard::{self, Dims, MAX_RASTER_SIDE};
use super::{not_yet, Budget, Error, Event, Picture, Refusal, Report, Source, VideoRun};
use crate::schedule::{self, back_keep, back_pick, back_step, BackStep, Step, BACK_CACHE, STACK_UNDER};
use crate::view::{Canvas, Order, Still, FIELD};
use crate::{vmix, Grade, Kind, SizePolicy, SourceId, Timeline};

/// One decode run from a keyframe.
pub(crate) struct Run<V: VideoRun> {
    src: SourceId,
    origin: i64,
    v: V,
    peeked: Option<Held<V::Pic>>,
    last: Option<Held<V::Pic>>,
    back: VecDeque<Held<V::Pic>>,
    /// STRIARENDER C5 (SR1385): under a caller's raster, each picture is fitted into the `w x h` box by this policy as it
    /// is pulled (the source picture dropped at once); `None`: the run holds source pictures (today's road).
    fit: Option<(SizePolicy, u32, u32)>,
    /// The size of the last frame this run showed (the size event's one line per change).
    size: Option<(u32, u32)>,
    /// RESAMPLE-AREA (SR1412): a clock drives the render that opened this run (the fit's live rule, [`AREA_LIVE_MAX_PIXELS`]).
    live: bool,
    /// LIVEGROW (SR1431): its source grows this call (`Ok(None)` is "not yet"); the step that opened it (a retried step does
    /// not reopen it; a retried step's picture is the one `show` holds, never another pull).
    growing: bool,
    opened_at: Option<i64>,
    /// CODECSIZE (SR10639): `back` is being refilled, and the source answered "not yet" on the way: the same step goes on with it.
    refill: bool,
    track: (u32, u32),
    done: bool,
}

impl<V: VideoRun> Run<V> {
    fn held(&self) -> usize {
        // RENDERGUARD (SR1400): `Picture::bytes` is the source's estimate: summed saturating (a liar meets the budget)
        self.peeked.iter().chain(self.last.iter()).chain(self.back.iter()).fold(0usize, |a, p| a.saturating_add(p.bytes()))
    }
}

/// STRIARENDER C5 (SR1385): a picture a run holds: the source's own, or (under a caller's raster) already fitted into
/// the raster box at pull time.
#[derive(Clone)]
pub(crate) enum Held<P> {
    /// RENDERGUARD (SR1400): with its size as checked at pull (never asked of the source again).
    Src(P, Dims),
    Fit(Fitted),
}

/// A picture fitted into the raster box at pull: its time, its own size (the size events read it), the box's RGBA (bars
/// `FIELD`) and the rect the picture covers in the box (the grade is applied there only, so the bars stay `FIELD`).
#[derive(Clone)]
pub(crate) struct Fitted {
    pts: i64,
    now: (u32, u32),
    rgba: Vec<u8>,
    dst: yuv_core::scale::Rect,
    lost: bool,
}

impl<P: Picture> Held<P> {
    fn lost(&self) -> bool {
        match self {
            Held::Src(p, _) => p.lost(),
            Held::Fit(f) => f.lost,
        }
    }
    fn pts_ns(&self) -> i64 {
        match self {
            Held::Src(p, _) => p.pts_ns(),
            Held::Fit(f) => f.pts,
        }
    }
    fn bytes(&self) -> usize {
        match self {
            Held::Src(p, _) => p.bytes(),
            Held::Fit(f) => f.rgba.len(),
        }
    }
}

/// RESAMPLE-AREA (LEDGER SR1412): the live rule's bound, view's (SR1413: the host face's preview band reads it too).
pub use crate::view::AREA_LIVE_MAX_PIXELS;

/// RESAMPLE-AREA (SR1412): `s` into the `bw x bh` box by `fit`: an exact area average where it shrinks
/// ([`Canvas::blit_policy_area`]) offline, or live up to [`AREA_LIVE_MAX_PIXELS`]; else nearest ([`Canvas::blit_policy`]).
fn fit_blit(c: &mut Canvas, s: &Still, bw: u32, bh: u32, fit: SizePolicy, live: bool) {
    if !live || s.width as u64 * s.height as u64 <= AREA_LIVE_MAX_PIXELS {
        c.blit_policy_area(s, 0, 0, bw, bh, fit);
    } else {
        c.blit_policy(s, 0, 0, bw, bh, fit);
    }
}

/// STRIARENDER C5: source picture `p` fitted into a `w x h` box by `fit` NOW, through the same road `reel_rgba` fits a
/// frame by at show time (`Canvas::blit_policy`: `SizePolicy::place` + yuv_core::scale's ONE `nearest_rows`, bars
/// `FIELD`); one transient full-size conversion, dropped on return. A picture of the box's size is converted only.
/// RENDERGUARD (SR1400): `d` is the picture's checked size; its conversion through `guard::rgba_buf` (`budget`).
fn fit_pic<P: Picture>(p: &P, d: Dims, fit: SizePolicy, w: u32, h: u32, budget: &Budget, live: bool) -> Result<Fitted, Error> {
    let (sw, sh) = (d.w, d.h);
    let mut full = guard::rgba_buf(d, "picture", budget, 0)?;
    p.rgba_into(&mut full);
    let whole = yuv_core::scale::Rect { w: w as usize, h: h as usize, x: 0, y: 0 };
    if (sw, sh) == (w, h) {
        return Ok(Fitted { pts: p.pts_ns(), now: (sw, sh), rgba: full, dst: whole, lost: p.lost() });
    }
    let dst = fit.place(sw as usize, sh as usize, w as usize, h as usize).dst;
    let mut c = Canvas::new(w, h, Order::Rgba);
    c.rect(0, 0, w as i64, h as i64, FIELD);
    fit_blit(&mut c, &Still { width: sw, height: sh, rgba: full }, w, h, fit, live); // RESAMPLE-AREA (SR1412)
    Ok(Fitted { pts: p.pts_ns(), now: (sw, sh), rgba: c.px, dst, lost: p.lost() })
}

/// The runs a step decodes on.
pub(crate) struct Runs<V: VideoRun> {
    live: Option<Run<V>>,
    mix: Option<Run<V>>,
    stack: [Option<Run<V>>; STACK_UNDER],
}

impl<V: VideoRun> Default for Runs<V> {
    fn default() -> Self {
        Runs { live: None, mix: None, stack: Default::default() }
    }
}

impl<V: VideoRun> Runs<V> {
    /// The runs moved for step `s`: timeline_core's handoff, the outgoing rule, then the unused stack runs dropped (the
    /// host's order).
    pub(crate) fn hand(&mut self, s: &Step) {
        vmix::hand_on(s, &mut self.live, &mut self.mix, &mut self.stack, |r| r.src);
        vmix::take_outgoing(s, &mut self.live, &mut self.mix, |r| r.src);
        vmix::take_stack(s, &mut self.stack);
    }
    /// Bytes every run holds.
    pub(crate) fn held(&self) -> usize {
        self.live.iter().chain(self.mix.iter()).chain(self.stack.iter().flatten()).fold(0usize, |a, r| a.saturating_add(r.held()))
    }
}

/// A picture the road hands on: a source picture, or RGBA the core made (a title card, a sequence file).
pub(crate) enum Shot<P> {
    Pic(Held<P>),
    /// RENDERGUARD (SR1400): built only through [`Shot::rgba_of`] (its size checked, `px` exactly its RGBA).
    Rgba { w: u32, h: u32, px: Vec<u8> },
}

impl<P: Picture> Shot<P> {
    fn size(&self) -> (u32, u32) {
        match self {
            Shot::Pic(Held::Src(_, d)) => (d.w, d.h),
            Shot::Pic(Held::Fit(f)) => f.now,
            Shot::Rgba { w, h, .. } => (*w, *h),
        }
    }
    /// RENDERGUARD (SR1400): a source picture's conversion through `guard::rgba_buf` (`budget`), never an abort.
    fn rgba(&self, budget: &Budget, id: SourceId) -> Result<Vec<u8>, Error> {
        Ok(match self {
            Shot::Pic(Held::Fit(f)) => f.rgba.clone(),
            Shot::Pic(Held::Src(p, d)) => {
                // RENDER-PASSTHROUGH (LEDGER SR1465, measured: the zeroed buffer plus the copy into it were a term of the
                // road's extra cost): the picture's own conversion, its room asked first (`rgba_room`) and its length
                // checked exactly (the host's own initialised buffer: no uninitialised byte, never a previous frame's);
                // else the zeroed buffer as before
                let need = guard::rgba_room(*d, "picture", budget, 0)?; // the budget, then the allocator, as `rgba_buf` asks
                if let Some(px) = p.rgba_owned() {
                    if px.len() != need {
                        return Err(Error::Count { src: id, what: "picture", said: px.len(), room: need });
                    }
                    return Ok(px);
                }
                let mut out = guard::rgba_buf(*d, "picture", budget, 0)?;
                p.rgba_into(&mut out);
                out
            }
            Shot::Rgba { px, .. } => px.clone(),
        })
    }
}

impl<P> Shot<P> {
    /// RENDERGUARD (SR1400): RGBA a face handed (`what`: `title card`, `sequence file`), its size checked under `max_side`
    /// (`Dims::source` or `Dims::raster`) and `px` exactly `w * h * 4`, else refused by name.
    pub(crate) fn rgba_of(src: SourceId, what: &'static str, d: Result<Dims, Error>, px: Vec<u8>) -> Result<Shot<P>, Error> {
        let d = d?;
        if px.len() as u64 != d.len() {
            return Err(Error::Count { src, what, said: px.len(), room: d.len_usize() });
        }
        Ok(Shot::Rgba { w: d.w, h: d.h, px })
    }
}

/// The step's context.
pub(crate) struct Cx<'a> {
    pub tl: &'a Timeline,
    pub w: u32,
    pub h: u32,
    pub tol: i64,
    pub proxy: bool,
    pub report: &'a mut Report,
    pub budget: &'a mut Budget,
    pub refusals: &'a mut Vec<Refusal>,
    /// A clock drives this render: a layer that does not fit is a named refusal (else `Error::Room`).
    pub live: bool,
    pub out_t: i64,
    /// STRIARENDER C5 (SR1385): the raster is the caller's: Adopt fits as Letterbox (a frame never leaves the raster).
    pub fixed: bool,
    /// Under `fixed`, runs fit each picture at pull (the default; false only for the test's show-time reference road).
    pub fit_pull: bool,
    /// LIVEGROW (SR1431): the sources growing this call.
    pub growing: &'a [SourceId],
}

impl Cx<'_> {
    /// The programme raster's RGBA bytes: its sides were checked at `Renderer::new` (guard.rs: at most 2^30, no overflow).
    fn raster(&self) -> usize {
        self.w as usize * self.h as usize * 4
    }
    /// `what` (a layer of `need` bytes) beside `held`: Ok(true) fits; Ok(false) refused by name (live); Err offline.
    fn layer(&mut self, held: usize, need: usize, what: &'static str) -> Result<bool, Error> {
        match self.budget.fits(held, need) {
            Ok(()) => Ok(true),
            Err((need, free)) if self.live => {
                self.refusals.push(Refusal { out_t: self.out_t, what, need, free });
                Ok(false)
            }
            Err((need, free)) => Err(Error::Room { what, need, free }),
        }
    }
}

fn pic_bytes<S: Source>(cx: &Cx, src: &S, id: SourceId) -> usize {
    if cx.fixed && cx.fit_pull {
        return cx.raster(); // STRIARENDER C5: a run holds raster-box pictures
    }
    // the programme raster is checked (guard.rs: w * h * 4 <= 2^30); `pic_bytes` is the source's estimate
    src.facts(cx.tl, id).and_then(|f| f.video).map_or(cx.w as usize * cx.h as usize * 4, |v| v.pic_bytes)
}

/// A step that shows its own frame alone: no mix, or a kept opaque tick (`MixFor::OpacityRun`).
fn shows_alone(tl: &Timeline, s: &Step) -> bool {
    s.vmix.is_none() || schedule::mix_for(tl, s) == Some(schedule::MixFor::OpacityRun)
}

/// The step's own frame `(w, h, RGBA)`, graded, fitted and cropped (`show` false: its run pulled, nothing converted).
pub(crate) fn own<S: Source>(cx: &mut Cx, runs: &mut Runs<S::V>, src: &mut S, s: &Step, id: SourceId, show: bool) -> Result<(u32, u32, Vec<u8>), Error> {
    let held = runs.held();
    if let Err((need, free)) = cx.budget.fits(held, cx.raster().saturating_add(pic_bytes(cx, src, id))) {
        return Err(Error::Room { what: "picture", need, free });
    }
    let f = frame(cx, &mut runs.live, src, id, s.src_t, s.seek, cx.proxy)?;
    if !show {
        return Ok((0, 0, Vec::new()));
    }
    let tl = cx.tl;
    let (rgba, fw, fh) = reel_rgba(cx, src, id, &f, &mut runs.live, tl.reel_fit(id, shows_alone(tl, s)), tl.grade_at(s.track, s.out_t, false))?;
    Ok((fw, fh, cropped(tl, s.track, s.out_t, false, rgba, fw, fh, tl.reel_fit(id, s.vmix.is_none()))))
}

/// The RGBA a video step shows: its own `b`, or inside a mix `b` over the outgoing / lower layer (composited over the
/// stack under it). `show` false pulls the layers' runs only.
pub(crate) fn mixed<S: Source>(cx: &mut Cx, runs: &mut Runs<S::V>, src: &mut S, s: &Step, b: &[u8], show: bool) -> Result<Vec<u8>, Error> {
    let Some(m) = s.vmix else { return Ok(b.to_vec()) };
    let (w, h) = (cx.w, cx.h);
    let tl = cx.tl;
    let a = match m.src {
        Some(o) => {
            let what = if schedule::mix_for(tl, s).is_some_and(|f| f.is_opacity()) { "opacity" } else { "transition" };
            let need = cx.raster().saturating_add(pic_bytes(cx, src, o));
            if !cx.layer(runs.held(), need, what)? {
                runs.mix = None;
                runs.stack = Default::default();
                return Ok(b.to_vec());
            }
            let f = frame(cx, &mut runs.mix, src, o, m.src_t, m.seek, cx.proxy)?;
            if !show {
                stack(cx, runs, src, s, Vec::new(), false)?;
                return Ok(Vec::new());
            }
            let fit = tl.reel_fit(o, false);
            let (ra, _, _) = reel_rgba(cx, src, o, &f, &mut runs.mix, fit, tl.grade_at(s.track, s.out_t, true))?;
            stack(cx, runs, src, s, cropped(tl, s.track, s.out_t, true, ra, w, h, fit), true)?
        }
        None => [0u8, 0, 0, 255].repeat(w as usize * h as usize),
    };
    if !show {
        return Ok(Vec::new());
    }
    let placed = tl.place_step(s, a.as_chunks::<4>().0, b.as_chunks::<4>().0, w as usize, h as usize).map(|p| p.into_flattened());
    Ok(placed.unwrap_or_else(|| {
        if shows_alone(tl, s) {
            b.to_vec()
        } else {
            let mut out = a;
            vmix::mix_step(m.kind, m.t, &mut out, b, w, h);
            out
        }
    }))
}

/// `top` composited over `s.stack` (timeline_core's ONE order); each layer on its own run, fitted, ungraded.
fn stack<S: Source>(cx: &mut Cx, runs: &mut Runs<S::V>, src: &mut S, s: &Step, mut top: Vec<u8>, show: bool) -> Result<Vec<u8>, Error> {
    if s.stack == schedule::NO_STACK {
        return Ok(top);
    }
    let layers = s.stack.iter().take_while(|m| m.is_some()).flatten().filter_map(|m| m.src).collect::<Vec<_>>();
    let need: usize = layers.iter().fold(0usize, |a, &o| a.saturating_add(cx.raster().saturating_add(pic_bytes(cx, src, o))));
    if !cx.layer(runs.held(), need, "stack")? {
        runs.stack = Default::default();
        return Ok(top);
    }
    if !show {
        for (j, m) in s.stack.iter().enumerate() {
            let Some(m) = m else { break };
            if let Some(o) = m.src {
                frame(cx, &mut runs.stack[j], src, o, m.src_t, m.seek, false)?;
            }
        }
        return Ok(top);
    }
    let (w, h) = (cx.w, cx.h);
    vmix::stack_composite(s, &mut top, w, h, |j, m| -> Result<Vec<u8>, Error> {
        let o = m.src.expect("stack_composite asks only for a layer with a source");
        let f = frame(cx, &mut runs.stack[j], src, o, m.src_t, m.seek, false)?;
        Ok(reel_rgba(cx, src, o, &f, &mut runs.stack[j], cx.tl.reel_fit(o, false), Grade::IDENTITY)?.0)
    })?;
    Ok(top)
}

/// The picture of `id` at source tick `src_t` on `slot`: a title's card, a sequence's file, a backward step's cached
/// picture, else the run (opened at `seek`, or at the keyframe before the target when the run is on another source).
fn frame<S: Source>(cx: &mut Cx, slot: &mut Option<Run<S::V>>, src: &mut S, id: SourceId, src_t: i64, seek: Option<i64>, proxy: bool) -> Result<Shot<<S::V as VideoRun>::Pic>, Error> {
    let tl = cx.tl;
    if let Some(text) = tl.source(id).and_then(|x| x.title.as_deref()) {
        *slot = None;
        let style = tl.source(id).map(|x| x.title_style).unwrap_or(crate::TitleStyle::DEFAULT);
        let st: Still = src.title(text, &style, cx.w, cx.h);
        // RENDERGUARD (SR1400): the card is made at the raster: its size under MAX_RASTER_SIDE, its bytes exactly it
        return Shot::rgba_of(id, "title card", Dims::raster(Some(id), st.width, st.height), st.rgba);
    }
    if let Some(q) = src.facts(tl, id).and_then(|f| f.seq) {
        *slot = None;
        return super::seq::frame(tl, src, id, q, src_t);
    }
    let growing = cx.growing.contains(&id);
    if let Some(r) = slot.as_mut().filter(|r| r.src == id) {
        r.growing = growing; // LIVEGROW (SR1431): this call's answer
    }
    if let Some(p) = back(cx, slot, src, id, src_t, seek)? {
        cx.report.lost_pictures += p.lost() as u64;
        cx.report.lead_in_pictures += slot.as_ref().is_some_and(|r| early(r, &p, tl.tb.to_ns(src_t), cx.tol)) as u64;
        return Ok(Shot::Pic(p));
    }
    let target = tl.tb.to_ns(src_t);
    let retried = slot.as_ref().is_some_and(|r| r.src == id && r.opened_at == Some(cx.out_t)); // LIVEGROW: opened for this step
    if !retried && (seek.is_some() || slot.as_ref().map(|r| r.src) != Some(id)) {
        let key = match seek.filter(|&k| k != super::PENDING_KEY) {
            Some(k) => k,
            None => match src.keyframe_ns(id, Kind::Video, target) {
                Some(k) => k,
                None if growing => return Err(not_yet(id)), // LIVEGROW: the keyframe is not buffered yet
                None => return Err(Error::NoStream(id, Kind::Video)),
            },
        };
        *slot = None;
        let v = src.open_video(id, key, proxy)?;
        let track = v.track_size();
        let size = v.proxied().then_some(track);
        let fit = run_fit(cx, id);
        *slot = Some(Run { src: id, origin: v.origin_ns(), v, peeked: None, last: None, back: VecDeque::new(), fit, size, track, done: false, live: cx.live, growing, opened_at: Some(cx.out_t), refill: false });
        cx.report.seeks += 1;
    }
    let r = slot.as_mut().expect("opened above");
    let f = show(r, target, cx.tol, &mut cx.report.runup_frames, cx.budget);
    if r.v.stood_in() {
        src.event(Event::StandIn(id));
    }
    cx.report.lost_pictures += f.as_ref().is_ok_and(|p| p.lost()) as u64;
    cx.report.lead_in_pictures += f.as_ref().is_ok_and(|p| early(r, p, target, cx.tol)) as u64;
    f.map(Shot::Pic)
}

/// SR11083: `p` is shown at `target`, before its own time, because `r` was opened inside a refresh and has nothing earlier.
fn early<V: VideoRun>(r: &Run<V>, p: &Held<V::Pic>, target: i64, tol: i64) -> bool {
    r.v.led_in() && rel(p.pts_ns(), r.origin) > target + tol
}

/// STRIARENDER C5: the fit a run of `id` applies at pull: under a caller's raster the reel's policy as a mix places it
/// (`reel_fit(.., false)`: Adopt is Letterbox), into the raster; else none.
fn run_fit(cx: &Cx, id: SourceId) -> Option<(SizePolicy, u32, u32)> {
    (cx.fixed && cx.fit_pull).then(|| (cx.tl.reel_fit(id, false), cx.w, cx.h))
}

/// The next picture of run `r`: the source's own, or under a caller's raster fitted at once (the source picture dropped).
/// RENDERGUARD (SR1400): its size is asked ONCE here and checked (`Dims::source`: a side 0 or above MAX_SOURCE_SIDE is
/// `Error::Size` naming the reel, before any buffer); a size other than its facts' is a size switch, admitted.
fn pull<V: VideoRun>(r: &mut Run<V>, budget: &Budget) -> Result<Option<Held<V::Pic>>, Error> {
    if r.done {
        return Ok(None);
    }
    let p = r.v.pull()?;
    if p.is_none() && r.growing {
        return Err(not_yet(r.src)); // LIVEGROW (SR1431): not the end: nothing consumed, the next pull continues
    }
    r.done = p.is_none();
    let Some(p) = p else { return Ok(None) };
    let (w, h) = p.size();
    let d = Dims::source(Some(r.src), w, h)?;
    Ok(Some(match r.fit {
        Some((fit, w, h)) => Held::Fit(fit_pic(&p, d, fit, w, h, budget, r.live)?),
        None => Held::Src(p, d),
    }))
}

/// RENDERGUARD-PTS (LEDGER SR1402): a picture's time on its run's clock (`pts - origin`), saturating and clamped to
/// +-2^62 ns (146 years), so the pick's and the schedule's `+- tol` (half a tick) never overflow.
pub(crate) fn rel(pts: i64, origin: i64) -> i64 {
    pts.saturating_sub(origin).clamp(-(1 << 62), 1 << 62)
}

/// The picture on screen at source time `target` (ns): the first within `tol`; earlier ones decoded unseen; a later
/// one (a source slower than the timeline) holds the last. RENDERGUARD-PTS (SR1402), the rule for a lying pts: a picture
/// whose time goes BACKWARDS (before the target) is decoded unseen and becomes the held one; a jump forward (to i64::MAX)
/// holds the last picture shown to the run's end (the jumped picture is never pulled past).
fn show<V: VideoRun>(r: &mut Run<V>, target: i64, tol: i64, runup: &mut u64, budget: &Budget) -> Result<Held<V::Pic>, Error> {
    loop {
        if r.peeked.is_none() {
            r.peeked = pull(r, budget)?;
        }
        let Some(f) = r.peeked.as_ref() else { return Err(Error::Short(r.src)) };
        let rel = rel(f.pts_ns(), r.origin);
        if rel < target - tol {
            *runup += 1;
            r.last = r.peeked.take();
            continue;
        }
        if rel <= target + tol {
            r.last = r.peeked.take();
            return Ok(r.last.clone().expect("just set"));
        }
        return Ok(r.last.clone().unwrap_or_else(|| f.clone()));
    }
}

/// The picture at `src_t` when `slot`'s run of `id` (no `seek`) steps backwards; `None`: the forward road.
fn back<S: Source>(cx: &mut Cx, slot: &mut Option<Run<S::V>>, src: &mut S, id: SourceId, src_t: i64, seek: Option<i64>) -> Result<Option<Held<<S::V as VideoRun>::Pic>>, Error> {
    let target = cx.tl.tb.to_ns(src_t);
    let tol = cx.tol;
    let Some(r) = slot.as_mut().filter(|r| r.src == id && seek.is_none()) else { return Ok(None) };
    if r.refill && r.opened_at == Some(cx.out_t) {
        return refill(cx, slot, src, id, target);
    }
    let Some(shown) = r.last.as_ref().map(|f| rel(f.pts_ns(), r.origin)) else { return Ok(None) };
    let origin = r.origin;
    match back_step(target, shown, tol, r.back.front().map(|f| rel(f.pts_ns(), origin))) {
        BackStep::Forward => return Ok(None),
        BackStep::Hold => return Ok(r.last.clone()),
        BackStep::Drop => {
            *slot = None;
            return Ok(None);
        }
        BackStep::Cached => {
            let f = back_pick(&r.back, target, tol, |f| rel(f.pts_ns(), origin)).cloned().expect("the front qualifies");
            r.last = Some(f.clone());
            if r.v.stood_in() {
                src.event(Event::StandIn(id));
            }
            return Ok(Some(f));
        }
        BackStep::Refill => {}
    }
    // LIVEGROW (SR1431): a backward refill reads from a keyframe up to the target: on a growing source refused by name
    if cx.growing.contains(&id) {
        return Err(Error::Growing { src: id, what: "reverse" });
    }
    if depth(cx, src, id) == 0 {
        return Err(Error::Room { what: "reverse", need: pic_bytes(cx, src, id).max(1), free: cx.budget.free(0) });
    }
    let key = src.keyframe_ns(id, Kind::Video, target).ok_or(Error::NoStream(id, Kind::Video))?;
    *slot = None;
    let v = src.open_video(id, key, false)?;
    let track = v.track_size();
    let fit = run_fit(cx, id);
    *slot = Some(Run { src: id, origin: v.origin_ns(), v, peeked: None, last: None, back: VecDeque::new(), fit, size: None, track, done: false, live: cx.live, growing: false, opened_at: Some(cx.out_t), refill: true });
    cx.report.seeks += 1;
    refill(cx, slot, src, id, target)
}

/// The pictures of `id` a backward cache holds: what the budget holds beside the other runs (never a pixel changed: a
/// shallower cache refills more often); not one is `Error::Room`.
fn depth<S: Source>(cx: &Cx, src: &S, id: SourceId) -> usize {
    let per = pic_bytes(cx, src, id).max(1);
    BACK_CACHE.min(cx.budget.free(0).saturating_sub(cx.raster()) / per)
}

/// The backward cache filled up to `target`, from where the run stands (its keyframe, or where the source said "not yet").
fn refill<S: Source>(cx: &mut Cx, slot: &mut Option<Run<S::V>>, src: &mut S, id: SourceId, target: i64) -> Result<Option<Held<<S::V as VideoRun>::Pic>>, Error> {
    let tol = cx.tol;
    let depth = depth(cx, src, id).max(1);
    let r = slot.as_mut().expect("the run being refilled");
    loop {
        if r.peeked.is_none() {
            r.peeked = pull(r, cx.budget)?;
        }
        let rel = match r.peeked.as_ref() {
            Some(f) => rel(f.pts_ns(), r.origin),
            None => break,
        };
        if rel > target + tol {
            break;
        }
        let f = r.peeked.take().expect("just seen");
        back_keep(&mut r.back, f);
        while r.back.len() > depth {
            r.back.pop_front();
        }
        cx.report.runup_frames += 1;
    }
    let f = match r.back.back() {
        Some(f) => {
            cx.report.runup_frames = cx.report.runup_frames.saturating_sub(1);
            f.clone()
        }
        None => r.peeked.clone().ok_or(Error::Short(id))?,
    };
    (r.last, r.refill) = (Some(f.clone()), false);
    if r.v.stood_in() {
        src.event(Event::StandIn(id));
    }
    Ok(Some(f))
}

/// A frame of `id` as RGBA at the programme size: graded on its own size, then a frame whose size is not the
/// programme's fitted into its reel's box by the reel's policy over `FIELD` (Adopt: handed on at its own size), the size
/// event named once per change of the run's frame size. Returns the RGBA and its size.
/// RENDERGUARD (SR1400): an Adopt frame above MAX_RASTER_SIDE fits as Letterbox (no frame the renderer hands on is larger
/// than it); the source picture's conversion is `Shot::rgba`'s (budget, then `try_reserve`).
fn reel_rgba<S: Source>(cx: &mut Cx, src: &mut S, id: SourceId, f: &Shot<<S::V as VideoRun>::Pic>, slot: &mut Option<Run<S::V>>, fit: SizePolicy, g: Grade) -> Result<(Vec<u8>, u32, u32), Error> {
    let (w, h) = (cx.w, cx.h);
    let now = f.size();
    let reel = src.facts(cx.tl, id).and_then(|x| x.video).map(|v| (v.w, v.h)).filter(|&(rw, rh)| rw > 0 && rh > 0).unwrap_or(now);
    let last = slot.as_mut().and_then(|r| r.size.replace(now));
    let rt = slot.as_ref().map(|r| r.track);
    if let Shot::Pic(Held::Fit(fz)) = f {
        // STRIARENDER C5 (SR1385): fitted at pull into the raster box; the same events at show, the grade on the picture's
        // rect only (the bars stay FIELD, as a grade before the fit leaves them); `dst` lies inside the checked raster
        let mut rgba = fz.rgba.clone();
        if g != Grade::IDENTITY {
            let (bw, d) = (w as usize, fz.dst);
            for y in d.y..d.y + d.h {
                g.apply(&mut rgba[(y * bw + d.x) * 4..(y * bw + d.x + d.w) * 4]);
            }
        }
        if now != (w, h) && last != Some(now) {
            let bx = crate::reel_box(reel, (w, h));
            src.event(Event::Size { src: id, from: now, to: bx, fit: cx.tl.reel_fit(id, false), adopted: false, switch: reel == bx });
        }
        return Ok((rgba, w, h));
    }
    let mut rgba = f.rgba(cx.budget, id)?;
    if g != Grade::IDENTITY {
        g.apply(&mut rgba);
    }
    if now == (w, h) {
        return Ok((rgba, w, h));
    }
    let bx = crate::reel_box(reel, (w, h));
    let over = now.0 > MAX_RASTER_SIDE || now.1 > MAX_RASTER_SIDE; // RENDERGUARD (SR1400): never handed on above the raster limit
    let fit = if fit == SizePolicy::Adopt && (cx.fixed || over || rt.is_some_and(|t| t != reel)) { SizePolicy::Letterbox } else { fit }; // STRIARENDER C5: under a caller's raster Adopt fits
    if fit == SizePolicy::Adopt {
        if last != Some(now) {
            src.event(Event::Size { src: id, from: now, to: now, fit, adopted: true, switch: reel == bx });
        }
        return Ok((rgba, now.0, now.1));
    }
    if last != Some(now) {
        src.event(Event::Size { src: id, from: now, to: bx, fit, adopted: false, switch: reel == bx });
    }
    let mut c = Canvas::new(bx.0, bx.1, Order::Rgba);
    c.rect(0, 0, bx.0 as i64, bx.1 as i64, FIELD);
    fit_blit(&mut c, &Still { width: now.0, height: now.1, rgba }, bx.0, bx.1, fit, cx.live); // RESAMPLE-AREA (SR1412)
    Ok((c.px, bx.0, bx.1))
}

/// `rgba` (`w x h`) through the clip's crop by timeline_core's ONE crop pass, bars `FIELD`; a placed clip's own crop is
/// applied inside its rect (`place_step`), so its own frame is not cropped here.
#[allow(clippy::too_many_arguments)]
fn cropped(tl: &Timeline, track: Option<usize>, out_t: i64, outgoing: bool, rgba: Vec<u8>, w: u32, h: u32, fit: SizePolicy) -> Vec<u8> {
    let crop = track.map_or(crate::Crop::NONE, |ti| tl.crop_at(ti, out_t, outgoing));
    if crop == crate::Crop::NONE || (!outgoing && track.is_some_and(|ti| tl.xform_at(ti, out_t) != crate::Xform::NONE)) {
        return rgba;
    }
    let (px, _) = rgba.as_chunks::<4>();
    crate::crop_frame(px, w as usize, h as usize, crop, fit, FIELD).into_flattened()
}

// ---- STRIAEXPORT (LEDGER SR1365): `own` with the planes hook (named tail block) ----
/// [`own`] for a step with no mix, presented through `sink`: the SOURCE picture the run holds (`Held::Src`; never a
/// picture fitted under a caller's raster) untouched at the raster (identity grade, no crop, the programme's size) goes to `present_planes` when it has planes and the sink takes them (the run's size
/// recorded as `reel_rgba` records it); else `own`'s own RGBA to `present`.
pub(crate) fn own_planes<S: Source>(cx: &mut Cx, runs: &mut Runs<S::V>, src: &mut S, s: &Step, id: SourceId, sink: &mut dyn super::FrameSink) -> Result<(), Error> {
    let held = runs.held();
    if let Err((need, free)) = cx.budget.fits(held, cx.raster().saturating_add(pic_bytes(cx, src, id))) {
        return Err(Error::Room { what: "picture", need, free });
    }
    let f = frame(cx, &mut runs.live, src, id, s.src_t, s.seek, cx.proxy)?;
    let tl = cx.tl;
    let g = tl.grade_at(s.track, s.out_t, false);
    let crop = s.track.map_or(crate::Crop::NONE, |ti| tl.crop_at(ti, s.out_t, false));
    let uncropped = crop == crate::Crop::NONE || s.track.is_some_and(|ti| tl.xform_at(ti, s.out_t) != crate::Xform::NONE);
    // STRIARENDER C5 (SR1385): under a caller's raster a run holds fitted RGBA (`Held::Fit`), never the source picture:
    // planes are offered only for a source picture the run really holds (`Held::Src`), at the raster's size.
    if let Shot::Pic(Held::Src(p, d)) = &f {
        // RENDER-SIZE-FOLLOW (LEDGER SR1464): a picture at another size than the programme's is offered as planes AT ITS OWN
        // size exactly where `reel_rgba` would adopt it (the reel's fit Adopt for a lone clip, no caller raster, under
        // MAX_RASTER_SIDE, the run's track the reel's), with the same Size event once per change; every other road unchanged
        let now = (d.w, d.h);
        let reel = src.facts(tl, id).and_then(|x| x.video).map(|v| (v.w, v.h)).filter(|&(rw, rh)| rw > 0 && rh > 0).unwrap_or(now);
        let rt = runs.live.as_ref().map(|r| r.track);
        let over = now.0 > MAX_RASTER_SIDE || now.1 > MAX_RASTER_SIDE;
        let follows = now != (cx.w, cx.h) && tl.reel_fit(id, shows_alone(tl, s)) == SizePolicy::Adopt && !(cx.fixed || over || rt.is_some_and(|t| t != reel));
        if g == Grade::IDENTITY && uncropped && (now == (cx.w, cx.h) || follows) {
            if let Some(pl) = p.planes() {
                guard::planes_cover(id, *d, &pl)?; // RENDERGUARD (SR1400): planes that do not cover their size are refused
                if sink.present_planes(cx.out_t, &pl) {
                    let last = runs.live.as_mut().and_then(|r| r.size.replace(now));
                    if follows && last != Some(now) {
                        let bx = crate::reel_box(reel, (cx.w, cx.h));
                        src.event(Event::Size { src: id, from: now, to: now, fit: SizePolicy::Adopt, adopted: true, switch: reel == bx });
                    }
                    return Ok(());
                }
            }
        }
    }
    let (rgba, fw, fh) = reel_rgba(cx, src, id, &f, &mut runs.live, tl.reel_fit(id, shows_alone(tl, s)), g)?;
    let px = cropped(tl, s.track, s.out_t, false, rgba, fw, fh, tl.reel_fit(id, s.vmix.is_none()));
    sink.present(cx.out_t, fw, fh, &px);
    Ok(())
}
