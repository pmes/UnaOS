// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FACETANIM (rmbp-ledger B358) — animations one frame at a time.
//!
//! [`crate::decode`] keeps every composited canvas of a GIF, animated WebP or APNG in
//! [`crate::Image::frames`]: right for a host oracle, wrong for Ring 0, which paid for 74 canvases of
//! 297 KB to show one. This module is the streaming face of the SAME compositors (`gif::Stepper`,
//! `webp::Stepper`, `png::ApngStepper` — `decode` itself is built on them, so there is one composite
//! per format and the two faces cannot drift):
//!
//! * [`Animation`] holds ONE canvas, plus what is under the frame (at most ONE more canvas) while a frame that
//!   disposes to "previous" is up (GIF disposal 3, APNG `APNG_DISPOSE_OP_PREVIOUS`). A player that
//!   copies each frame out holds two frames, never N.
//! * [`decode_first_frame`] = `decode(..).rgba` without compositing (or keeping) any frame after 0.
//!
//! A still (every other format, or an animation with one frame) is an [`Animation`] of one frame.

use alloc::vec::Vec;

use crate::{Budget, Error, Format, Image};

enum Kind {
    Still,
    Gif(crate::gif::Stepper),
    WebP(crate::webp::Stepper),
    Apng(crate::png::Parsed, crate::png::ApngStepper),
}

/// One frame [`Animation::next_frame`] put on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// 0-based index in the animation.
    pub index: usize,
    /// How long it stays up, ms, as stored (0 is left to the player to clamp).
    pub delay_ms: u32,
}

/// A streaming decoder over a file's bytes — borrowed (`&[u8]`) or owned (`Vec<u8>`: the kernel keeps
/// the file and its decoder in one value). See the module doc.
pub struct Animation<B: AsRef<[u8]>> {
    bytes: B,
    kind: Kind,
    width: u32,
    height: u32,
    loop_count: Option<u16>,
    count: usize,
    /// The still's pixels (for [`Kind::Still`]).
    still: Vec<u8>,
    /// Frame 0 was composited by `new` and not yet handed out: its delay.
    primed: Option<u32>,
    next: usize,
    ended: bool,
    /// KERNEL-ANIM-ICC (rmbp-ledger B974): the file's embedded ICC profile, as [`Image::icc`] reports it for the same
    /// file (APNG iCCP, animated WebP ICCP after a VP8X with the ICC flag, a still's own; GIF none).
    icc: Option<Vec<u8>>,
    /// PIXELSIZE (SR10620): the play's budget, and the work of one step of it.
    budget: Budget,
    step: u64,
}

/// What a file opens to, its first frame composited.
struct Opened {
    kind: Kind,
    width: u32,
    height: u32,
    loop_count: Option<u16>,
    count: usize,
    delay: u32,
    still: Vec<u8>,
    icc: Option<Vec<u8>>,
}

/// Each of its steps does `step` units of work at most.
fn open(bytes: &[u8], budget: &Budget, step: u64) -> Result<Opened, Error> {
    let begin = || budget.lap(step);
    begin();
    let (kind, width, height, loop_count, count, delay, icc) = match crate::sniff(bytes).ok_or(Error::UnknownFormat)? {
        Format::Gif => {
            let (n, lp) = crate::gif::scan(bytes);
            let mut s = crate::gif::Stepper::new(bytes, budget)?;
            let d = match s.step(bytes, budget) {
                Some(r) => r?,
                None => return Err(Error::Malformed("gif without an image")),
            };
            (Kind::Gif(s), 0, 0, lp, n, d, None)
        }
        Format::WebP => match crate::webp::animation_start(bytes) {
            Some((p, end, w, h)) => {
                // KERNEL-ANIM-ICC (B974): `decode`'s rule — ICCP directly after a first-chunk VP8X carrying the ICC flag.
                let icc = if bytes.get(12..16) == Some(&b"VP8X"[..]) && bytes.get(20).is_some_and(|f| f & 0x20 != 0) { crate::webp::iccp_after(bytes, p, end, budget)? } else { None };
                let mut s = crate::webp::Stepper::new(bytes, p, end, w, h, budget)?;
                begin();
                let d = s.step(bytes, budget).ok_or(Error::Malformed("webp animation without an ANMF frame"))??;
                let (n, lp) = (s.listed(), s.loop_count());
                (Kind::WebP(s), w, h, lp, n, d, icc)
            }
            None => return Ok(still(crate::webp::decode(bytes, budget)?)),
        },
        Format::Png => {
            let mut p = crate::png::parse(bytes, budget)?;
            begin();
            let mut first = None;
            if let Some(mut s) = crate::png::ApngStepper::new(&p, budget)? {
                match s.step(&p, bytes, budget) {
                    Some(d) => first = Some((d?, s)),
                    None => budget.free(s.canvas),
                }
            }
            let Some((d, s)) = first else { return Ok(still(p.still(bytes, budget)?)) };
            let (w, h, n, lp) = (p.width(), p.height(), crate::png::ApngStepper::listed(&p), s.loop_count());
            let icc = p.take_icc(); // KERNEL-ANIM-ICC (B974)
            (Kind::Apng(p, s), w, h, lp, n, d, icc)
        }
        _ => return Ok(still(crate::decode_within(bytes, budget)?)),
    };
    let (width, height) = if let Kind::Gif(s) = &kind { (s.cw, s.ch) } else { (width, height) };
    Ok(Opened { kind, width, height, loop_count, count: count.max(1), delay, still: Vec::new(), icc })
}

fn still(img: Image) -> Opened {
    Opened { kind: Kind::Still, width: img.width, height: img.height, loop_count: None, count: 1, delay: 0, still: img.rgba, icc: img.icc }
}

impl<B: AsRef<[u8]>> Animation<B> {
    /// Parse `bytes` and composite frame 0 (so a file whose first frame fails is refused here, the way
    /// [`crate::decode_within`] refuses it, and an APNG whose animation is unusable becomes its still). PIXELSIZE (SR10620):
    /// one canvas (never the frame count's worth) and what each frame's decode holds are within `budget`, which the player
    /// keeps and every play from the start begins again. A later frame past it ends the animation with [`Error::OverBudget`].
    pub fn new_within(owner: B, budget: Budget) -> Result<Self, Error> {
        Self::new_stepped(owner, budget, u64::MAX)
    }

    /// [`Animation::new_within`] for a player that must not be held up: no step does more than `step` units of work.
    pub fn new_stepped(owner: B, budget: Budget, step: u64) -> Result<Self, Error> {
        let o = open(owner.as_ref(), &budget, step)?;
        let mut a = Animation {
            bytes: owner,
            kind: o.kind,
            width: o.width,
            height: o.height,
            loop_count: o.loop_count,
            count: o.count,
            still: o.still,
            primed: Some(o.delay),
            next: 0,
            ended: false,
            icc: o.icc,
            budget,
            step,
        };
        if a.count <= 1 {
            // One frame is a still: `decode` reports no frames and no loop count for it.
            a.count = 1;
            a.loop_count = None;
        }
        Ok(a)
    }

    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    /// [`Image::loop_count`]'s meaning: `Some(0)` forever, `Some(n)` n extra plays, `None` play once.
    pub fn loop_count(&self) -> Option<u16> {
        self.loop_count
    }
    /// Frames in the animation: the container's count until a frame fails, then the frames that
    /// played (a frame whose data is broken ends the animation, as [`crate::decode`] ends it).
    pub fn frame_count(&self) -> usize {
        self.count
    }
    /// More than one frame.
    pub fn is_animated(&self) -> bool {
        self.count > 1
    }
    /// KERNEL-ANIM-ICC (B974): the embedded ICC profile (reported, never applied: the player builds one
    /// `icc_core::Transform` from it and runs every frame through it), or None.
    pub fn icc(&self) -> Option<&[u8]> {
        self.icc.as_deref()
    }

    /// The canvas: `width * height * 4` straight RGBA, the frame [`Animation::next_frame`] last put up.
    pub fn canvas(&self) -> &[u8] {
        match &self.kind {
            Kind::Still => &self.still,
            Kind::Gif(s) => &s.canvas,
            Kind::WebP(s) => &s.canvas,
            Kind::Apng(_, s) => &s.canvas,
        }
    }

    /// Canvases this decoder holds right now, whole or in part (1, or 2 while a dispose-previous frame is
    /// up) — the FACETANIM witness's `frames_held` counts this plus the player's own frame.
    pub fn buffers_held(&self) -> usize {
        1 + match &self.kind {
            Kind::Gif(s) => s.holds_saved() as usize,
            Kind::Apng(_, s) => s.holds_saved() as usize,
            _ => 0,
        }
    }

    /// Composite the next frame onto the canvas. `None` at the end of the animation (call
    /// [`Animation::rewind`] to loop); `Some(Err)` = the file broke there (GIF: a structural error
    /// [`crate::decode`] refuses the whole file for).
    pub fn next_frame(&mut self) -> Option<Result<FrameInfo, Error>> {
        if self.ended {
            return None;
        }
        let index = self.next;
        self.budget.lap(self.step);
        let r = match self.primed.take() {
            Some(d) => Some(Ok(d)),
            None => match &mut self.kind {
                Kind::Still => None,
                Kind::Gif(s) => s.step(self.bytes.as_ref(), &self.budget),
                Kind::WebP(s) => s.step(self.bytes.as_ref(), &self.budget),
                Kind::Apng(p, s) => s.step(p, self.bytes.as_ref(), &self.budget),
            },
        };
        match r {
            Some(Ok(delay_ms)) => {
                self.next += 1;
                if self.next > self.count {
                    self.count = self.next;
                }
                Some(Ok(FrameInfo { index, delay_ms }))
            }
            Some(Err(e)) => {
                self.ended = true;
                Some(Err(e))
            }
            None => {
                self.ended = true;
                // Fewer frames than the container listed: the count is what played.
                self.count = self.next.max(1);
                None
            }
        }
    }

    /// Back to before frame 0; the next [`Animation::next_frame`] composites frame 0 again.
    pub fn rewind(&mut self) {
        self.next = 0;
        self.ended = false;
        self.budget.restart();
        match &mut self.kind {
            Kind::Still => self.primed = Some(0),
            Kind::Gif(s) => s.reset(&self.budget),
            Kind::WebP(s) => s.reset(),
            Kind::Apng(_, s) => s.reset(&self.budget),
        }
    }
}

/// The file's bytes.
impl<B: AsRef<[u8]>> Animation<B> {
    pub fn bytes(&self) -> &[u8] {
        self.bytes.as_ref()
    }
}

/// [`crate::decode_within`] with only frame 0 composited: its `rgba`, `frames: None`, `loop_count: None`. For the paths that
/// show one picture of a file (wallpaper, Quarry thumbnails) — they never pay for frames 1..N, and one is counted.
pub fn decode_first_frame_within(bytes: &[u8], budget: &Budget) -> Result<Image, Error> {
    match crate::sniff(bytes) {
        Some(Format::Gif | Format::WebP | Format::Png) => {
            let a = open(bytes, budget, u64::MAX)?;
            let (w, h, icc) = (a.width, a.height, a.icc); // KERNEL-ANIM-ICC (B974): the profile kept (a still WebP's ICCP was dropped here)
            let rgba = match a.kind {
                Kind::Still => a.still,
                Kind::Gif(s) => s.canvas,
                Kind::WebP(s) => s.canvas,
                Kind::Apng(_, s) => s.canvas,
            };
            Ok(Image::still(w, h, rgba).with_icc(icc))
        }
        _ => {
            let mut img = crate::decode_within(bytes, budget)?;
            img.frames = None;
            img.loop_count = None;
            Ok(img)
        }
    }
}
