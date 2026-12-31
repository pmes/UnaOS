// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! HEVCJOIN (LEDGER SR10783): the frames that went out of the decoded picture buffer and were not taken yet, with the count of their bytes. The
//! decoder asks for that count several times a unit. It was a walk over every frame, so a sample of 80,000 pictures of 8 by 8, 720 KB, took over a minute.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::budget::{Meter, Refused};
use crate::{Frame, limits};

/// The list and its count are private: a frame is counted once as it enters and once as it leaves, and there is no other way in or out.
#[derive(Default)]
pub struct Out {
    frames: VecDeque<Frame>,
    bytes: u64,
    /// Why a frame was dropped instead of kept here: the decoder's next answer (SR10788).
    lost: Option<Refused>,
}

impl Out {
    fn enters(&mut self, f: &Frame) {
        // past every number is past every budget
        self.bytes = self.bytes.checked_add(limits::frame(f)).unwrap_or(u64::MAX);
    }

    fn leaves(&mut self, f: &Frame) {
        let left = self.bytes.checked_sub(limits::frame(f));
        debug_assert!(left.is_some(), "a frame leaves that was not counted");
        self.bytes = left.unwrap_or(0);
    }

    /// The frame `make` gives, if the list has room for it or gets it. `beside` is what the decoder holds beside this list.
    pub(crate) fn push(&mut self, m: &Meter, beside: impl Fn() -> u64, make: impl FnOnce() -> Frame) {
        if let Err(e) = self.room(m, beside) {
            self.lost = Some(e);
            return;
        }
        let f = make();
        self.enters(&f);
        self.frames.push_back(f); // bounded: `start_picture` asks the meter for a frame's samples and slot, and `room` made the slot
    }

    /// Room for one more: `start_picture` asked the meter for the growth, and a list that was taken since asks again.
    fn room(&mut self, m: &Meter, beside: impl Fn() -> u64) -> Result<(), Refused> {
        let grown = self.growth(1);
        if grown == 0 {
            return Ok(());
        }
        m.hold_total((beside() + self.bytes()).max(m.held()) + grown)?;
        limits::live(m, grown)?;
        let more = (grown / limits::SLOT) as usize - self.frames.len();
        self.frames.try_reserve_exact(more).map_err(|_| Refused::Memory) // bounded: by the two asks above
    }

    pub(crate) fn take_lost(&mut self) -> Option<Refused> {
        self.lost.take()
    }

    pub fn pop(&mut self) -> Option<Frame> {
        let f = self.frames.pop_front()?;
        self.leaves(&f);
        Some(f)
    }

    /// Every frame, in output order; none is left.
    pub fn take(&mut self) -> Vec<Frame> {
        self.bytes = 0;
        Vec::from(core::mem::take(&mut self.frames)) // bounded: the list itself, there is no second one
    }

    /// Nothing waits, and nothing is lost.
    pub fn clear(&mut self) {
        *self = Self::default(); // the list's room too
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The bytes of the frames that wait here, and of the slots that are free: the list grows by doubling, and stays as it is when frames are taken one by one.
    pub fn bytes(&self) -> u64 {
        self.bytes + self.free()
    }

    fn free(&self) -> u64 {
        (self.frames.capacity() - self.frames.len()) as u64 * limits::SLOT
    }

    /// The bytes the list's next growth takes, if `more` frames need one: the old list is there until the new one is made.
    pub(crate) fn growth(&self, more: usize) -> u64 {
        let (n, cap) = (self.frames.len() + more, self.frames.capacity());
        if n <= cap { 0 } else { n.max(2 * cap).max(4) as u64 * limits::SLOT }
    }

    /// The same by going through them all: for tests, which compare.
    #[cfg(test)]
    pub(crate) fn walked(&self) -> u64 {
        self.frames.iter().map(limits::frame).sum::<u64>() + self.free()
    }
}

#[cfg(test)]
mod tests {
    use crate::kit::{CabacEnc, InterSps, PpsCfg, SliceCfg, SpsCfg, idr_slice_header, nal, pps, slice_header, sps, sps_rbsp_ext, vps};
    use crate::{Budget, Decoder, Error, Refused, limits, nal::annexb_units};
    use alloc::vec::Vec;

    /// `n` IDR pictures of 8 by 8, one intra block each, in one length-prefixed sample (the cloud seat's probe, its evidence hevcaccept/probe/many.rs).
    fn many(n: usize) -> Vec<u8> {
        let cfg = SpsCfg { width: 8, height: 8, log2_ctb: 4, log2_max_tb: 3, chroma_format_idc: 0, ..Default::default() };
        let mut e = CabacEnc::new(idr_slice_header(false, false, false, true), 0, 26);
        e.part_mode_2nx2n();
        e.prev_intra(true);
        e.mpm_idx(1);
        e.cbf_luma(0, false);
        let pic = nal(19, &e.finish().out);
        let mut s = Vec::new();
        let mut put = |u: &[u8]| {
            let u = annexb_units(u)[0];
            s.extend((u.len() as u32).to_be_bytes());
            s.extend(u);
        };
        put(&vps(false));
        put(&sps(&cfg));
        put(&pps(&PpsCfg { init_qp: 26, deblocking_disabled: true, ..Default::default() }));
        (0..n).for_each(|_| put(&pic));
        s
    }

    /// Frames gone over, not seconds: each is measured as it enters. It was 80,000 times 80,000, some five times.
    #[test]
    fn a_sample_of_eighty_thousand_pictures_measures_each_once() {
        let n = 80_000;
        let s = many(n);
        assert_eq!(s.len(), 720_067);
        // the share Stria gives one packet of a 1080p film
        let mut d = Decoder::new(Budget::for_host_of(1 << 30).with_work(16 * crate::picture_work(1920, 1088)));
        limits::MEASURED.with(|m| m.set(0));
        d.decode_sample(&s).unwrap();
        d.flush();
        let measured = limits::MEASURED.with(|m| m.get());
        assert_eq!(measured, n as u64);
        assert_eq!(d.out.bytes(), d.out.walked());
        assert_eq!(d.take_frames().len(), n);
        assert_eq!(d.out.bytes(), 0);
    }

    /// The count is the walk's after every way in and out: a unit, one frame taken, all taken, a loss, a new size, an end of sequence, a flush, a reset.
    #[test]
    fn the_count_is_what_a_walk_finds() {
        let sets = |side: u32, bit_depth: u32| {
            let cfg = SpsCfg { width: side, height: side, log2_ctb: 5, bit_depth, ..Default::default() };
            [vps(false), nal(33, &sps_rbsp_ext(&cfg, &InterSps { max_dec_pic_buffering_minus1: 3, max_num_reorder_pics: 1, ..Default::default() })), pps(&PpsCfg { init_qp: 26, ..Default::default() })].concat()
        };
        let slice = |poc_lsb: u32, blocks: u32| {
            let mut e = CabacEnc::new(slice_header(&SliceCfg { nal_type: 1, slice_type: 2, poc_lsb, ..Default::default() }), 0, 26);
            for k in 0..blocks {
                if k > 0 {
                    e.terminate(0);
                }
                e.split_cu(0, false);
                e.dc_cu(1);
            }
            nal(1, &e.finish().out)
        };
        let host = Budget::for_host_of(64 << 20);
        let mut d = Decoder::new(host);
        let mut most = 0;
        let mut same = |d: &Decoder| {
            assert_eq!(d.out.bytes(), d.out.walked());
            most = most.max(d.out.bytes());
        };
        let long = [&slice(20, 1)[..], &[0x55; 1 << 20]].concat();
        let steps = [sets(32, 8), slice(0, 1), slice(4, 1), slice(2, 1), slice(6, 1), slice(8, 1), sets(64, 10), slice(10, 4), slice(12, 4), slice(14, 4), nal(36, &[]), slice(1, 4)].concat();
        for u in annexb_units(&steps) {
            d.decode_nal(u).unwrap();
            same(&d);
        }
        assert!(d.next_frame().is_some());
        same(&d);
        // a picture lost at its end
        d.set_budget(host.with_work(200_000));
        assert_eq!(d.decode_annexb(&long), Err(Error::Refused(Refused::Work)));
        same(&d);
        d.flush();
        assert!(d.take_lost().is_some());
        same(&d);
        assert!(!d.take_frames().is_empty());
        same(&d);
        assert_eq!(d.out.bytes(), 0);
        d.set_budget(host);
        d.decode_annexb(&[sets(32, 8), slice(0, 1), slice(4, 1), slice(8, 1)].concat()).unwrap();
        d.end_access_unit();
        same(&d);
        assert!(d.out.bytes() > 0);
        d.reset();
        same(&d);
        assert_eq!(d.out.bytes(), 0);
        assert!(most > 64 * 64 * 3, "{most}: frames of both sizes waited");
    }
}
