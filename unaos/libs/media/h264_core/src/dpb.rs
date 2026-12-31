// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The decoded picture buffer: picture order counts (8.2.1, types 0 / 1 / 2), reference picture
//! list initialisation (8.2.4.2.1 P, 8.2.4.2.3 B) and modification (8.2.4.3), reference picture
//! marking (8.2.5: sliding window 8.2.5.3, MMCO 1..6 8.2.5.4, IDR 8.2.5.1), frame_num gaps
//! (8.2.5.2), and picture output by the bumping process of C.4.5.3.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use alloc::vec::Vec;

use crate::budget::Meter;
use crate::picture::{Picture, RefState};
use crate::ps::{Mmco, SliceHeader, SliceType, Sps};
use crate::{Error, Frame, Refused, Result};

/// "no reference picture" in a reference list.
pub const NO_REF: usize = usize::MAX;

/// The word of a picture that needs one that is lost or was never there (SR10966).
pub const ABSENT: Error = Error::Invalid("a picture it needs is lost");

/// The state 8.2.1 carries from picture to picture.
#[derive(Clone, Debug, Default)]
pub struct PocState {
    prev_poc_msb: i32,
    prev_poc_lsb: i32,
    prev_frame_num_offset: i32,
    prev_frame_num: u32,
    /// The previous picture in decoding order had memory_management_control_operation 5.
    prev_mmco5: bool,
}

/// The values 8.2.1 derives for one picture, kept until the picture is finished.
#[derive(Clone, Copy, Debug, Default)]
pub struct PocResult {
    pub top: i32,
    pub bottom: i32,
    msb: i32,
    lsb: i32,
    frame_num_offset: i32,
}

impl PocState {
    /// 8.2.1.1 .. 8.2.1.3 for a frame.
    ///
    /// CODECSIZE (SR10631): the sums are taken in i64 (each term is a stream's 32-bit number); 8.2.1 holds a conforming
    /// stream's counts to 32 bits, so one past them is refused.
    pub fn compute(&self, sps: &Sps, sh: &SliceHeader) -> Result<PocResult> {
        let max_frame_num = 1i64 << sps.log2_max_frame_num;
        let fnum = sh.frame_num as i64;
        let mut res = PocResult::default();
        let fit = |v: i64| i32::try_from(v).map_err(|_| Error::Invalid("picture order count past 32 bits"));
        match sps.poc_type {
            0 => {
                let (prev_msb, prev_lsb) = if sh.idr { (0, 0) } else { (self.prev_poc_msb as i64, self.prev_poc_lsb as i64) };
                let max_lsb = 1i64 << sps.log2_max_poc_lsb;
                let lsb = sh.poc_lsb as i64;
                let msb = if lsb < prev_lsb && prev_lsb - lsb >= max_lsb / 2 {
                    prev_msb + max_lsb
                } else if lsb > prev_lsb && lsb - prev_lsb > max_lsb / 2 {
                    prev_msb - max_lsb
                } else {
                    prev_msb
                };
                res.msb = fit(msb)?;
                res.lsb = sh.poc_lsb as i32;
                res.top = fit(msb + lsb)?;
                res.bottom = fit(msb + lsb + sh.delta_poc_bottom as i64)?;
            }
            _ => {
                let prev_off = if self.prev_mmco5 { 0 } else { self.prev_frame_num_offset as i64 };
                let off = if sh.idr {
                    0
                } else if self.prev_frame_num as i64 > fnum {
                    prev_off + max_frame_num
                } else {
                    prev_off
                };
                res.frame_num_offset = fit(off)?;
                if sps.poc_type == 1 {
                    let n = sps.offset_for_ref_frame.len() as i64;
                    let mut abs = if n != 0 { off + fnum } else { 0 };
                    if sh.nal_ref_idc == 0 && abs > 0 {
                        abs -= 1;
                    }
                    let mut expected = 0i64;
                    if abs > 0 {
                        let delta_cycle: i64 = sps.offset_for_ref_frame.iter().map(|&v| v as i64).sum();
                        let cycle = (abs - 1) / n;
                        let in_cycle = (abs - 1) % n;
                        // under 2^31 cycles of 255 offsets of 32 bits: under 2^63 only when saturated
                        expected = cycle.saturating_mul(delta_cycle);
                        for i in 0..=in_cycle as usize {
                            expected = expected.saturating_add(sps.offset_for_ref_frame[i] as i64);
                        }
                    }
                    if sh.nal_ref_idc == 0 {
                        expected = expected.saturating_add(sps.offset_for_non_ref_pic as i64);
                    }
                    res.top = fit(expected.saturating_add(sh.delta_poc[0] as i64))?;
                    res.bottom = fit(res.top as i64 + sps.offset_for_top_to_bottom_field as i64 + sh.delta_poc[1] as i64)?;
                } else {
                    let t = if sh.idr {
                        0
                    } else if sh.nal_ref_idc == 0 {
                        2 * (off + fnum) - 1
                    } else {
                        2 * (off + fnum)
                    };
                    res.top = fit(t)?;
                    res.bottom = res.top;
                }
            }
        }
        Ok(res)
    }

    /// The state after the frames of a frame_num gap up to `frame_num` (8.2.5.2, POC types 1 and 2), whose counts nobody
    /// reads: what [`Self::compute`] and [`Self::finish`] leave when run for each. A gap is under one cycle, so frame_num
    /// wraps at most once in it.
    pub fn skip_to(&mut self, frame_num: u32, max_frame_num: u32) {
        let off = if self.prev_mmco5 { 0 } else { self.prev_frame_num_offset };
        let wraps = self.prev_frame_num > frame_num;
        *self = PocState { prev_frame_num_offset: if wraps { off.saturating_add(max_frame_num as i32) } else { off }, prev_frame_num: frame_num, ..PocState::default() };
    }

    /// Carry a finished picture's values forward (8.2.1: prevPicOrderCntMsb / Lsb come from the
    /// previous reference picture, prevFrameNumOffset / prevFrameNum from the previous picture;
    /// after an MMCO 5 the reference picture counts as POC msb 0, lsb = its TopFieldOrderCnt after
    /// the reset, and frame_num 0).
    pub fn finish(&mut self, sps: &Sps, sh: &SliceHeader, r: &PocResult, mmco5: bool, top_after_reset: i32) {
        if sh.nal_ref_idc != 0 {
            if mmco5 {
                self.prev_poc_msb = 0;
                self.prev_poc_lsb = top_after_reset;
            } else {
                self.prev_poc_msb = r.msb;
                self.prev_poc_lsb = r.lsb;
            }
        }
        let _ = sps;
        self.prev_frame_num_offset = r.frame_num_offset;
        self.prev_frame_num = if mmco5 { 0 } else { sh.frame_num };
        self.prev_mmco5 = mmco5;
    }

    pub fn reset(&mut self) {
        *self = PocState::default();
    }
}

/// CODECSIZE (SR10631): the output frames not yet taken, counted with the pictures against the budget.
pub struct Outbox {
    frames: VecDeque<Frame>,
    bytes: u64,
    /// The decoder's one count: pictures ask it too.
    pub meter: Meter,
    /// Bytes held beside the pictures stored and the queue: the unit read, the picture being finished.
    pub beside: u64,
    /// Why a frame was dropped instead of queued: the decoder's next answer.
    pub lost: Option<Error>,
}

impl Outbox {
    pub fn new(meter: Meter) -> Outbox {
        Outbox { frames: VecDeque::new(), bytes: 0, meter, beside: 0, lost: None }
    }

    fn size(f: &Frame) -> u64 {
        f.planes.iter().map(|p| p.capacity() as u64).sum()
    }

    /// The cropped copy of `p`, `held` bytes of pictures being kept beside the queue.
    fn push(&mut self, p: &Picture, held: u64) {
        let need = p.crop.2 as u64 * p.crop.3 as u64 * 3 / 2;
        let held = held + self.bytes + self.beside;
        self.meter.release_to(held); // whatever has gone since the picture began
        let room = self.meter.hold_total(held + need).and_then(|()| self.frames.try_reserve(1).map_err(|_| Refused::Memory)); // bounded: one more, its bytes held first
        match room.map_err(Error::from).and_then(|()| Frame::from_picture(p, &self.meter)) {
            Ok(f) => {
                self.bytes += Self::size(&f);
                self.frames.push_back(f); // bounded: room for one was asked for above
            }
            Err(e) => self.lost = Some(e),
        }
    }

    pub fn pop(&mut self) -> Option<Frame> {
        let f = self.frames.pop_front()?;
        self.bytes -= Self::size(&f);
        Some(f)
    }

    pub fn next(&self) -> Option<&Frame> {
        self.frames.front()
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    pub fn clear(&mut self) {
        (self.frames, self.bytes, self.lost) = (VecDeque::new(), 0, None);
    }
}

pub struct Dpb {
    pub pics: Vec<Picture>,
    pub size: usize,
    pub max_reorder: Option<usize>,
    /// MaxLongTermFrameIdx; None = "no long-term frame indices".
    pub max_long_term_frame_idx: Option<u32>,
}

impl Default for Dpb {
    fn default() -> Self {
        Dpb::new()
    }
}

impl Dpb {
    pub fn new() -> Dpb {
        Dpb { pics: Vec::new(), size: 16, max_reorder: None, max_long_term_frame_idx: None }
    }

    /// FrameNumWrap (8.2.4.1) of short-term frame `p` relative to the current frame_num.
    fn wrap(p: &Picture, cur_frame_num: u32, max_frame_num: u32) -> i32 {
        if p.frame_num > cur_frame_num { p.frame_num as i32 - max_frame_num as i32 } else { p.frame_num as i32 }
    }

    /// Reference picture list initialisation (8.2.4.2) followed by modification (8.2.4.3), for a
    /// P or B frame; entries are indices into `pics`, `NO_REF` past the initial list's end.
    pub fn ref_lists(&mut self, sh: &SliceHeader, cur_poc: i32, sps: &Sps) -> Result<[Vec<usize>; 2]> {
        let (cur, max_frame_num) = (sh.frame_num, 1u32 << sps.log2_max_frame_num);
        for p in self.pics.iter_mut() {
            if p.reference == RefState::Short {
                p.frame_num_wrap = Self::wrap(p, cur, max_frame_num);
            }
        }
        let short: Vec<usize> = (0..self.pics.len()).filter(|&i| self.pics[i].reference == RefState::Short).collect(); // bounded: the pictures held, 17
        let mut long: Vec<usize> = (0..self.pics.len()).filter(|&i| self.pics[i].reference == RefState::Long).collect(); // bounded: the pictures held, 17
        long.sort_by_key(|&i| self.pics[i].long_term_frame_idx);
        let mut lists = [Vec::new(), Vec::new()];
        match sh.slice_type {
            SliceType::P => {
                let mut s = short.clone(); // bounded: the pictures held, 17
                s.sort_by_key(|&i| -self.pics[i].frame_num_wrap);
                lists[0] = s;
                lists[0].extend_from_slice(&long); // bounded: the pictures held, 17
            }
            SliceType::B => {
                // a frame of a gap has no order count of type 0, and is in no list then (SR11082); one that was there is taken to be the earliest
                let unknown = |p: &Picture| sps.poc_type == 0 && p.non_existing;
                let mut short = short;
                short.retain(|&i| !unknown(&self.pics[i]) || self.pics[i].missing);
                let order = |i: usize| if unknown(&self.pics[i]) { i64::MIN } else { self.pics[i].poc as i64 };
                let cur_poc = cur_poc as i64;
                let mut before: Vec<usize> = short.iter().copied().filter(|&i| order(i) < cur_poc).collect(); // bounded: the pictures held, 17
                let mut after: Vec<usize> = short.iter().copied().filter(|&i| order(i) > cur_poc).collect(); // bounded: the pictures held, 17
                before.sort_by_key(|&i| core::cmp::Reverse(order(i)));
                after.sort_by_key(|&i| order(i));
                lists[0] = before.clone(); // bounded: the pictures held, 17
                lists[0].extend_from_slice(&after); // bounded: the pictures held, 17
                lists[0].extend_from_slice(&long); // bounded: the pictures held, 17
                lists[1] = after;
                lists[1].extend_from_slice(&before); // bounded: the pictures held, 17
                lists[1].extend_from_slice(&long); // bounded: the pictures held, 17
                if lists[1].len() > 1 && lists[0] == lists[1] {
                    lists[1].swap(0, 1);
                }
            }
            SliceType::I => {}
        }
        for l in 0..2 {
            let n = sh.num_ref_idx_active[l] as usize;
            lists[l].resize(n, NO_REF); // bounded: num_ref_idx_active, 32
            if !sh.rplm[l].is_empty() {
                self.modify(&mut lists[l], &sh.rplm[l], n, cur, max_frame_num)?;
            }
        }
        Ok(lists)
    }

    /// 8.2.4.3: modification_of_pic_nums_idc 0 / 1 (short-term by abs_diff_pic_num) and 2
    /// (long-term by long_term_pic_num), for a frame (MaxPicNum = MaxFrameNum, CurrPicNum =
    /// frame_num).
    fn modify(&self, list: &mut Vec<usize>, mods: &[(u32, u32)], n: usize, cur: u32, max_frame_num: u32) -> Result<()> {
        let max = max_frame_num as i64;
        let curn = cur as i64;
        let mut pred = curn;
        let mut ref_idx = 0usize;
        list.resize(n + 1, NO_REF); // bounded: num_ref_idx_active and one, 33
        for &(idc, v) in mods {
            if ref_idx > n {
                return Err(Error::Invalid("too many ref_pic_list_modification operations"));
            }
            let (pic, is_long, num) = match idc {
                0 | 1 => {
                    let abs = v as i64 + 1;
                    let nowrap = if idc == 0 {
                        if pred - abs < 0 { pred - abs + max } else { pred - abs }
                    } else if pred + abs >= max {
                        pred + abs - max
                    } else {
                        pred + abs
                    };
                    pred = nowrap;
                    let num = if nowrap > curn { nowrap - max } else { nowrap };
                    let pic = (0..self.pics.len())
                        .find(|&i| self.pics[i].reference == RefState::Short && self.pics[i].frame_num_wrap as i64 == num)
                        .unwrap_or(NO_REF); // missing: it matters if a block takes it (SR10966)
                    (pic, false, num)
                }
                2 => {
                    let pic = (0..self.pics.len())
                        .find(|&i| self.pics[i].reference == RefState::Long && self.pics[i].long_term_frame_idx == v)
                        .unwrap_or(NO_REF);
                    (pic, true, v as i64)
                }
                _ => return Err(Error::Invalid("modification_of_pic_nums_idc")),
            };
            for c in (ref_idx + 1..=n).rev() {
                list[c] = list[c - 1];
            }
            list[ref_idx] = pic;
            ref_idx += 1;
            let mut k = ref_idx;
            for c in ref_idx..=n {
                let e = list[c];
                let same = e != NO_REF && {
                    let p = &self.pics[e];
                    if is_long { p.reference == RefState::Long && p.long_term_frame_idx as i64 == num } else { p.reference == RefState::Short && p.frame_num_wrap as i64 == num }
                };
                if !same {
                    list[k] = e;
                    k += 1;
                }
            }
        }
        list.truncate(n);
        Ok(())
    }

    /// Bytes of the pictures held; the one the inferred frames share is counted once.
    pub fn bytes(&self) -> u64 {
        let own = self.pics.iter().filter(|p| p.blank.is_none()).chain(self.blank().map(|b| &**b)).map(|p| (p.mb_w * p.mb_h * Picture::MB) as u64);
        own.sum()
    }

    /// The picture every inferred frame held shares ([`Picture::inferred`]).
    pub fn blank(&self) -> Option<&Arc<Picture>> {
        self.pics.iter().find_map(|p| p.blank.as_ref())
    }

    /// None of the references held is one any more for what comes (SR10966); each keeps its place in the lists.
    pub fn forget(&mut self) {
        self.pics.iter_mut().for_each(|p| p.lost = true);
    }

    fn count_refs(&self) -> usize {
        self.pics.iter().filter(|p| p.is_ref()).count()
    }

    /// 8.2.5.3: when the reference frames fill max_num_ref_frames, the short-term frame with the
    /// smallest FrameNumWrap is marked unused.
    ///
    /// CODECSIZE (SR10631): a non-conforming stream may leave no short-term frame to drop (8.2.5.3 requires one); the first
    /// long-term one goes then, so the reference frames are never more than max_num_ref_frames, at most 16.
    pub fn sliding_window(&mut self, sps: &Sps, cur_frame_num: u32) {
        let max = 1u32 << sps.log2_max_frame_num;
        while self.count_refs() >= (sps.max_num_ref_frames as usize).max(1) {
            let short = (0..self.pics.len()).filter(|&i| self.pics[i].reference == RefState::Short).min_by_key(|&i| Self::wrap(&self.pics[i], cur_frame_num, max));
            match short.or_else(|| self.pics.iter().position(|p| p.is_ref())) {
                Some(i) => self.pics[i].reference = RefState::Unused,
                None => break,
            }
        }
    }

    /// Reference picture marking (8.2.5) of the finished picture `cur`.
    pub fn mark(&mut self, cur: &mut Picture, sh: &SliceHeader, sps: &Sps) {
        let max = 1u32 << sps.log2_max_frame_num;
        if sh.nal_ref_idc == 0 {
            cur.reference = RefState::Unused;
            return;
        }
        if sh.idr {
            for p in self.pics.iter_mut() {
                p.reference = RefState::Unused;
            }
            if sh.long_term_reference {
                cur.reference = RefState::Long;
                cur.long_term_frame_idx = 0;
                self.max_long_term_frame_idx = Some(0);
            } else {
                cur.reference = RefState::Short;
                self.max_long_term_frame_idx = None;
            }
            return;
        }
        let mut cur_long = false;
        if sh.adaptive_marking {
            for m in &sh.mmcos {
                match *m {
                    Mmco::ForgetShort(d) => {
                        let num = sh.frame_num as i64 - (d as i64 + 1);
                        if let Some(p) = self.pics.iter_mut().find(|p| p.reference == RefState::Short && Self::wrap(p, sh.frame_num, max) as i64 == num) {
                            p.reference = RefState::Unused;
                        }
                    }
                    Mmco::ForgetLong(n) => {
                        if let Some(p) = self.pics.iter_mut().find(|p| p.reference == RefState::Long && p.long_term_frame_idx == n) {
                            p.reference = RefState::Unused;
                        }
                    }
                    Mmco::ShortToLong(d, idx) => {
                        let num = sh.frame_num as i64 - (d as i64 + 1);
                        let target = self.pics.iter().position(|p| p.reference == RefState::Short && Self::wrap(p, sh.frame_num, max) as i64 == num);
                        if let Some(t) = target {
                            for (i, p) in self.pics.iter_mut().enumerate() {
                                if i != t && p.reference == RefState::Long && p.long_term_frame_idx == idx {
                                    p.reference = RefState::Unused;
                                }
                            }
                            self.pics[t].reference = RefState::Long;
                            self.pics[t].long_term_frame_idx = idx;
                        }
                    }
                    Mmco::MaxLongIdx(v) => {
                        self.max_long_term_frame_idx = if v == 0 { None } else { Some(v - 1) };
                        for p in self.pics.iter_mut() {
                            if p.reference == RefState::Long && self.max_long_term_frame_idx.is_none_or(|m| p.long_term_frame_idx > m) {
                                p.reference = RefState::Unused;
                            }
                        }
                    }
                    Mmco::Reset => {
                        for p in self.pics.iter_mut() {
                            p.reference = RefState::Unused;
                        }
                        self.max_long_term_frame_idx = None;
                        cur.mmco5 = true;
                    }
                    Mmco::CurrentToLong(idx) => {
                        for p in self.pics.iter_mut() {
                            if p.reference == RefState::Long && p.long_term_frame_idx == idx {
                                p.reference = RefState::Unused;
                            }
                        }
                        cur.reference = RefState::Long;
                        cur.long_term_frame_idx = idx;
                        cur_long = true;
                    }
                }
            }
        } else {
            self.sliding_window(sps, sh.frame_num);
        }
        if !cur_long {
            cur.reference = RefState::Short;
        }
        // A non-conforming stream may exceed max_num_ref_frames: drop the oldest.
        self.sliding_window(sps, sh.frame_num);
    }

    /// Drop frames neither waiting for output nor used for reference.
    pub fn prune(&mut self) {
        self.pics.retain(|p| p.output_needed || p.is_ref());
    }

    /// C.4.5.3 "bumping": output the frame with the smallest PicOrderCnt that waits for output.
    /// Returns false when nothing waits.
    pub fn bump(&mut self, out: &mut Outbox) -> bool {
        let held = self.bytes();
        let Some(i) = (0..self.pics.len()).filter(|&i| self.pics[i].output_needed).min_by_key(|&i| self.pics[i].poc) else { return false };
        out.push(&self.pics[i], held); // bounded: asks for itself (`Outbox::push`)
        self.pics[i].output_needed = false;
        if !self.pics[i].is_ref() {
            self.pics.remove(i);
        }
        true
    }

    /// Output everything (end of stream, or before an IDR / MMCO 5 picture, C.4.4).
    pub fn flush(&mut self, out: &mut Outbox) {
        while self.bump(out) {}
        self.prune();
    }

    /// Store a finished, marked picture (C.4.5.1 / C.4.5.2), bumping as the buffer requires.
    pub fn store(&mut self, cur: Picture, out: &mut Outbox) {
        let own = if cur.blank.is_none() { (cur.mb_w * cur.mb_h * Picture::MB) as u64 } else { 0 };
        out.beside += own;
        self.place(cur, own, out);
        out.beside -= own;
    }

    /// `own`: what `cur` holds, counted in [`Outbox::beside`] until it is in the list.
    fn place(&mut self, cur: Picture, own: u64, out: &mut Outbox) {
        self.prune();
        if !cur.is_ref() && !cur.output_needed {
            return; // a lost one that no other needs: it moves none out (SR10966)
        }
        while self.pics.len() >= self.size {
            // one that no other needs, and is the next to be shown, needs no place
            if !cur.is_ref() && self.pics.iter().filter(|p| p.output_needed).all(|p| cur.poc < p.poc) {
                out.push(&cur, self.bytes()); // bounded: asks for itself (`Outbox::push`)
                return;
            }
            if !self.bump(out) {
                // Every frame is a reference frame already output: the stream overfills its DPB.
                break;
            }
            self.prune();
        }
        self.pics.push(cur); // bounded: 16 references and the one being placed
        out.beside -= own;
        if let Some(r) = self.max_reorder {
            while self.pics.iter().filter(|p| p.output_needed).count() > r {
                if !self.bump(out) {
                    break;
                }
            }
        }
        out.beside += own;
    }
}

/// The order counts a coded video sequence has had, of the latest `1 << log2` there are: no two of its pictures have the same (H.264 8.2.1, H.265 8.3.1). So
/// one that comes again is of another sequence, whose first picture is lost, and nothing before it is what it refers to.
#[derive(Default)]
pub struct Counts {
    top: i32,
    log2: u32,
    had: Vec<u64>,
}

impl Counts {
    pub fn clear(&mut self) {
        self.had.clear();
    }

    pub fn bytes(&self) -> u64 {
        self.had.capacity() as u64 * 8
    }

    fn bit(p: i64, log2: u32) -> (usize, u64) {
        let p = p.rem_euclid(1 << log2);
        ((p / 64) as usize, 1 << (p % 64))
    }

    /// Whether `poc` was there. 0 is the first picture's own, so it says nothing of a lost one.
    pub fn had(&self, poc: i32) -> bool {
        let (at, b) = Self::bit(poc as i64, self.log2);
        poc != 0 && poc <= self.top && (self.top as i64 - poc as i64) < 1 << self.log2 && self.had.get(at).is_some_and(|h| h & b != 0)
    }

    /// A picture with the count `poc`; not one that took what is lost, for where pictures are missing the count of the next may be read a period off.
    pub fn add(&mut self, poc: i32, log2: u32) {
        let n = 1i64 << log2;
        let (p, top) = (poc as i64, self.top as i64);
        if self.had.is_empty() || self.log2 != log2 || p - top >= n {
            self.had.clear();
            self.had.resize((n as usize).div_ceil(64), 0); // bounded: 8 KiB, for `log2` is 16 at most
            (self.top, self.log2) = (poc, log2);
        } else if top - p >= n {
            return;
        }
        for p in self.top as i64 + 1..=p {
            let (at, b) = Self::bit(p, log2);
            self.had[at] &= !b;
        }
        self.top = self.top.max(poc);
        let (at, b) = Self::bit(p, log2);
        self.had[at] |= b;
    }
}

#[cfg(test)]
mod counts {
    use super::*;

    /// Against a list of all of them.
    #[test]
    fn a_count_is_known_again() {
        for log2 in [4u32, 8, 16] {
            let (mut c, mut had, mut r, mut at) = (Counts::default(), Vec::new(), 7u32, 0i32);
            for k in 0..4000 {
                r = r.wrapping_mul(1_103_515_245).wrapping_add(12345);
                at += ((r >> 16) % 7) as i32 - 2 + if k % 500 == 499 { 40 } else { 0 };
                let top = had.iter().copied().max().unwrap_or(at);
                assert_eq!(c.had(at), at != 0 && (top as i64 - at as i64) < 1 << log2 && had.contains(&at), "{at} of {log2} bits, the {k}th");
                c.add(at, log2);
                had.push(at);
            }
            assert!(c.bytes() <= 8192);
            assert!(c.had(at) && !c.had(i32::MAX) && !c.had(i32::MIN));
            c.add(i32::MIN, log2);
            c.add(i32::MAX, log2);
            assert!(c.had(i32::MAX) && !c.had(at));
            c.clear();
            assert!(!c.had(i32::MAX));
        }
    }
}
