// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The decoder: NAL units in decoding order, frames out in output order.
//!
//! - Access units and primary coded pictures (7.4.1.2.3 / 7.4.1.2.4): a picture ends when the
//!   first slice of the next one arrives (the frame_num / PPS / nal_ref_idc / POC / IDR tests of
//!   7.4.1.2.4), when a non-VCL NAL unit that can only start an access unit arrives (SEI, SPS,
//!   PPS, access unit delimiter, end of sequence / stream, types 15..18), at the end of a
//!   length-prefixed sample, or on [`Decoder::flush`].
//! - Picture start: parameter set activation, the frame_num gap process (8.2.5.2), POC (8.2.1).
//! - Slices: reference lists (8.2.4), slice_data (7.3.4) for CAVLC (mb_skip_run) and CABAC
//!   (cabac_alignment_one_bit, context initialisation, mb_skip_flag, end_of_slice_flag), and the
//!   reconstruction of each macroblock (8.3 intra, 8.4 inter, 8.5 residual).
//! - Picture end: deblocking (8.7), marking (8.2.5), DPB storage and output (C.4).

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use crate::bits::BitReader;
use crate::budget::{Budget, Meter, Refused};
use crate::cabac::Cabac;
use crate::deblock::{deblock_row, SliceDeblock};
use crate::dpb::{ABSENT, Counts, Dpb, Outbox, PocResult, PocState};
use crate::limits;
use crate::intra::{filter_8x8_edges, pred_16x16, pred_chroma, pred_nxn, Edges};
use crate::mb::{Entropy, Mb, Over, SliceCtx};
use crate::nal::{self, NAL_IDR, NAL_SLICE};
use crate::picture::{blk_at, MbKind, PicState, Picture, BLK_X, BLK_Y};
use crate::ps::{self, Pps, SliceHeader, SliceType, Sps};
use crate::tables::QPC;
use crate::transform::{chroma_dc, idct4_add, idct8_add, luma_dc, scale4, scale8, LevelScale};
use crate::{Error, Frame, Result};
use alloc::sync::Arc;

/// The picture under decoding.
struct CurPic {
    pic: Picture,
    st: PicState,
    /// The first slice header (the picture's identity for 7.4.1.2.4 and its marking).
    sh: SliceHeader,
    sps: Sps,
    pps: Pps,
    poc: PocResult,
    slices: Vec<SliceDeblock>,
    scale: LevelScale,
    /// Why it is lost, though it began (SR10966).
    torn: Option<Error>,
    /// It may predict from lost pictures, and whether it did ([`Point`]); and whether it is behind the picture a point named ([`Whole`]).
    over: Option<Over>,
    settled: bool,
    /// Its frame_num, counted on over MaxFrameNum and memory_management_control_operation 5.
    number: i64,
}

/// A recovery point with recovery_frame_cnt above 0 (D.2.8) that is under way: the pictures behind it are made anew a stretch at a time, so each still
/// predicts from ones before it. Up to the reference picture it names they are decoded over what is lost and not shown if they took any of it.
struct Point {
    /// The picture it names is the first reference one that is so far on ([`CurPic::number`]).
    names: i64,
    /// The id of the first picture behind it: a frame of a gap made before that is a loss the point is there for (D.2.8: from the point on there may be
    /// references to what is not available). One made behind it, if a block takes it, is a picture lost inside the refresh (8.2.5.2, NOTE 4), and ends it.
    since: i32,
    /// The film was entered here: what is not shown up to the picture it names is lost to nobody (SR11083).
    entry: bool,
}

/// The picture a point named came: from its order count on the stream says that pictures are right, whatever they take.
struct Whole {
    from: i32,
    entry: bool,
}

/// What the units of the access unit going on were so far; of two the later named counts (hevc_core's rule, SR10967).
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Holds {
    /// No unit at all, or well-formed ones that are no picture's: those of types 6 on (parameter sets, supplements, delimiters, filler, ends, slices of
    /// another layer or view, and what is reserved or unspecified there, which a decoder passes over).
    #[default]
    NoPicture,
    /// Bytes that are neither those nor a slice; a unit of type 0 is one, for that is what zeros read as.
    Junk,
    /// A slice, read or not.
    Slice,
}

/// What the container's mark of an entry picture says of an access unit without one ([`Decoder::set_key`]); hevc_core's rule (SR10967).
#[derive(Clone, Copy, Default)]
struct Key {
    /// The access unit going on is marked.
    marked: bool,
    /// It has a parameter set that was read, and its picture is one a film can be entered at.
    sets: bool,
    entry: bool,
    /// What the marks of the file were so far, kept over a [`Decoder::reset`]: any picture was marked; one that is not such a one was marked; one was not.
    keys: bool,
    every: bool,
    mixed: bool,
    /// A marked one had no picture, and the next one tells what that says ([`Key::gone`]).
    owed: Option<Owed>,
    /// So many were not there, and are counted with the next that is lost, or at the end.
    missing: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Owed {
    /// A sample of parameter sets alone: the picture may have a sample of its own behind it.
    Sets,
    /// One with nothing, in a file that may mark every sample: it may as well be a dropped one.
    Nothing,
}

impl Key {
    /// A marked sample without a picture: whether an entry picture was there and is lost, as far as it can be told now; else the next picture may tell. A
    /// file that marks a picture that is not such a one marks them all, if none was without a mark, and there it says nothing (SR10967).
    fn empty(&mut self) -> bool {
        if self.every && !self.mixed {
            return false;
        }
        self.owed = if self.sets { Some(Owed::Sets) } else { (self.keys && (self.every || !self.mixed)).then_some(Owed::Nothing) };
        self.owed.is_none()
    }

    /// The next picture is here: whether the one that was owed is missing. `alone`: it is an IDR one, behind which nothing older is held; `new`:
    /// nothing was decoded before it. One that leaves older pictures in place is no sign that nothing is missing: they would answer for the missing one.
    /// `begins`: its references are those of a picture right behind an IDR one. In a file that marks some of the others the mark says little: with any other
    /// next picture the stream tells of a lost one itself ([`Counts`]), and nothing older is let go of for it.
    fn gone(&mut self, alone: bool, new: bool, begins: bool) -> bool {
        match self.owed.take() {
            None => false,
            Some(_) if (self.every || self.marked && !self.entry) && !(self.mixed && begins) => false,
            Some(Owed::Sets) => !(self.entry && (self.marked || alone || new)), // else it is the sets' own
            Some(Owed::Nothing) => !(self.marked && alone), // it cannot be told, and no older picture can answer
        }
    }

    /// The access unit had a picture.
    fn seen(&mut self, marked: bool, entry: bool) {
        if marked {
            self.keys = true;
            self.every |= !entry;
        } else {
            self.mixed = true;
        }
    }
}

/// An H.264 decoder for one stream.
pub struct Decoder {
    sps: Vec<Option<Sps>>,
    pps: Vec<Option<Pps>>,
    dpb: Dpb,
    poc: PocState,
    cur: Option<CurPic>,
    out: Outbox,
    tag: i64,
    next_id: i32,
    nal_length_size: usize,
    prev_ref_frame_num: u32,
    /// [`CurPic::number`] of the last reference picture.
    number: i64,
    /// (width_mbs, height_mbs) of the frames in the DPB.
    dims: Option<(u32, u32)>,
    rbsp: Vec<u8>, hrd: HrdNotes,
    /// Pictures lost, all of them.
    lost_all: u64,
    holds: Holds,
    key: Key,
    /// A lost picture of the access unit going on is counted.
    counted: bool,
    /// No picture was good or lost since the start or the last [`Self::reset`]; and the order count of the first, if it was good and not an IDR one:
    /// pictures shown before it may need some from before the start, and are passed over in silence.
    fresh: bool,
    counts: Counts,
    entry: Option<i32>,
    /// The sequence parameter set the latest picture begun names.
    shown_sps: usize,
    /// recovery_frame_cnt of the recovery point the next picture is.
    recovery: Option<u32>,
    /// The refreshes under way, the earliest first. Each names a later picture than the one before it, for one that is there no later makes the older
    /// one needless: so they are fewer than MaxFrameNum.
    points: VecDeque<Point>,
    whole: Option<Whole>,
    /// The film was entered inside a refresh, and the pictures that were not shown for it, all of them.
    led: bool,
    lead_in: u64,
}

impl Decoder {
    /// CODECSIZE (SR10631): a decoder that never holds more than `budget` nor does more work a call: a picture past it is an
    /// [`Error::over_budget`], before anything is taken or done for it.
    pub fn with_budget(budget: Budget) -> Decoder {
        Decoder {
            sps: vec![None; 32], // bounded: its size stands here
            pps: vec![None; 256], // bounded: its size stands here
            dpb: Dpb::new(),
            poc: PocState::default(),
            cur: None,
            out: Outbox::new(Meter::new(budget)),
            tag: 0,
            next_id: 0,
            nal_length_size: 4,
            prev_ref_frame_num: 0,
            number: 0,
            dims: None,
            rbsp: Vec::new(), hrd: HrdNotes::default(),
            lost_all: 0,
            holds: Holds::NoPicture,
            key: Key::default(),
            counted: false,
            fresh: true,
            counts: Counts::default(),
            entry: None,
            shown_sps: 0,
            recovery: None,
            points: VecDeque::new(),
            whole: None,
            led: false,
            lead_in: 0,
        }
    }

    pub fn budget(&self) -> Budget {
        self.out.meter.budget()
    }

    /// Another budget from the next call on. A decoder whose work had run out goes on only through this.
    pub fn set_budget(&mut self, budget: Budget) {
        self.out.meter.set(budget);
        self.out.lost = None; // it was the other budget's
    }

    /// The work of the last [`Self::decode_annexb`], [`Self::decode_sample`] or [`Self::decode_nal`], with what
    /// [`Self::end_access_unit`] and [`Self::flush`] added to it, in [`Budget::max_work`]'s units.
    pub fn work_done(&self) -> u64 {
        self.out.meter.spent()
    }

    /// Forget every picture (after a seek); parameter sets, the avcC configuration and the budget (with its having run out
    /// of work) stay.
    pub fn reset(&mut self) {
        self.dpb = Dpb::new();
        self.poc.reset();
        self.cur = None;
        self.out.clear();
        self.out.meter.release_to(self.held_bytes());
        self.prev_ref_frame_num = 0;
        self.dims = None;
        (self.holds, self.counted, self.fresh, self.entry) = (Holds::NoPicture, false, true, None);
        self.counts.clear();
        self.recovery = None;
        self.no_points();
        self.led = false;
        let k = self.key;
        self.lost_all += u64::from(k.missing);
        self.key = Key { keys: k.keys, every: k.every, mixed: k.mixed, ..Key::default() };
    }

    /// How many pictures were lost so far: refused, torn, or in need of a lost one. [`Self::reset`] does not set it back.
    ///
    /// SR10966, hevc_core's rule (SR10875) for H.264: a film with a lost picture goes on. The lost one is not shown. H.264 names no set of pictures a
    /// picture needs, so the blocks say it: one that predicts from a lost picture, or from one that was never there, loses its own picture, and that
    /// call answers so; a picture none of whose blocks does is right to the bit, and shown. A lost picture whose header was read keeps its place among
    /// the references. One whose header was not, or a gap in frame_num that the stream does not allow, may stand for any number of them: then all that
    /// is held is lost as references, up to an IDR picture or another that predicts from none. So an error of the kinds [`Error::Invalid`] and
    /// [`Error::Truncated`] costs pictures and never the film, however many they are: a player holds the last picture and feeds the next. What is held
    /// meanwhile is the picture buffer, whose size the level sets (A.3.1, [`Sps::dpb_frames`]), and each call has its own [`Budget::max_work`].
    pub fn lost_pictures(&self) -> u64 {
        self.lost_all
    }

    /// How many pictures could not be shown because the film was entered (at its start, or by a seek) in the middle of an intra refresh: those before the
    /// one its recovery point names (SR11083). Nothing in the film is damaged, so none of them is lost. [`Self::reset`] does not set it back.
    pub fn lead_in_pictures(&self) -> u64 {
        self.lead_in
    }

    fn count_lost(&mut self) {
        if !core::mem::replace(&mut self.counted, true) {
            let n = 1 + u64::from(core::mem::take(&mut self.key.missing));
            self.lost_all += n;
        }
        self.fresh = false;
    }

    /// A picture was lost before it began; `needed`: others may refer to it.
    fn lose(&mut self, needed: bool) {
        self.count_lost();
        self.recovery = None; // that was its picture's
        if needed {
            self.key.owed = None; // this one may be the one that is owed, and nothing is left to let go of
            self.forget();
        }
    }

    /// Pictures are missing, and nobody knows what they said of the references. Nor do the order counts behind them go on from those before: what waits
    /// is shown first.
    fn forget(&mut self) {
        self.dpb.flush(&mut self.out);
        self.dpb.forget();
        self.entry = None;
        self.counts.clear();
        self.no_points();
    }

    /// No refresh is under way or over.
    fn no_points(&mut self) {
        (self.points, self.whole) = (VecDeque::new(), None);
    }

    /// The size a picture is shown at, by the SPS of the latest one begun, else the first there is: known before any picture is.
    pub fn shown_size(&self) -> Option<(u32, u32)> {
        let s = self.cur.as_ref().map(|c| &c.sps).or_else(|| self.sps.get(self.shown_sps)?.as_ref()).or_else(|| self.sps.iter().flatten().next())?;
        let (_, _, w, h) = s.crop_rect();
        Some((w, h)).filter(|&(w, h)| w > 0 && h > 0)
    }

    /// Read an AVCDecoderConfigurationRecord (MP4 `avcC`, Matroska CodecPrivate): its parameter
    /// sets and the NAL length size of the samples that follow.
    pub fn configure_avcc(&mut self, avcc: &[u8]) -> Result<()> {
        let c = nal::parse_avcc(avcc)?;
        self.nal_length_size = c.nal_length_size;
        self.out.meter.begin(self.held_bytes())?;
        for s in c.sps.iter().chain(c.pps.iter()) {
            self.unit(s)?;
        }
        Ok(())
    }

    /// The tag frames decoded from the next access unit carry (a presentation time).
    pub fn set_tag(&mut self, tag: i64) {
        self.tag = tag;
    }

    /// Whether the container marks the next access unit as one a film can be entered at (a sync sample, a key frame), on either road into the decoder.
    /// A marked one that has no slice had such a picture, and it is gone. Its numbers begin again behind it, so where the group before kept only its own
    /// IDR picture, the next picture's frame_num fits, and no other field of it tells that the picture there is the old one.
    ///
    /// Without a mark the next picture's number or order count tells, if the older group had it ([`Counts`]; 7.4.3, 8.2.1). The limit: where it had neither,
    /// what is left is a whole stream of its own, so an older picture is shown in that place, uncounted. A film has this where an IDR picture alone in its
    /// group, not in the file, stands before an I picture whose leading ones take it; and where the stream allows gaps in frame_num (7.4.3) and a gap
    /// stands before a B picture: a layer taken out leaves the same bytes. To tell, a decoder would need the samples' times: a hole where one is missing.
    /// And while a file has marked every picture so far, an empty marked sample behind an entry one may be a dropped one: with an IDR picture
    /// that is marked next, or with nothing, it is not counted, though no older picture can answer there; with a marked picture that is no entry one the
    /// file is one that marks all. Any other picture behind such a sample has the older ones let go of, and the missing one counted: so also a marked
    /// I picture or recovery point, though the sample may be a dropped one and nothing missing, up to the first marked picture that is no entry one.
    /// Where a file marks pictures that are no entry ones and leaves others without a mark, an empty marked sample is a missing one only if the next picture
    /// has the references of one right behind an IDR picture; with any other the stream itself tells. Up to the first such mark it is a missing one.
    /// A marked sample of parameter sets alone before a marked picture is taken for that one's own. If its own picture is missing just there, and the next
    /// leaves older ones in place, an older picture may be shown there, uncounted: a sound file has the same bytes, so the stream cannot tell.
    pub fn set_key(&mut self, on: bool) {
        self.key.marked = on;
    }

    /// Decode an Annex B byte stream chunk (whole NAL units with start codes). A picture whose
    /// last slice is in this chunk finishes when the next access unit begins or on [`flush`]. A unit that fails costs its own picture: the ones after
    /// it are read, and the first error is the answer.
    ///
    /// [`flush`]: Decoder::flush
    pub fn decode_annexb(&mut self, data: &[u8]) -> Result<()> {
        let begun = self.out.meter.begin(self.held_bytes());
        if begun.is_err() || nal::annexb_stray(data) {
            self.holds = self.holds.max(Holds::Junk);
        }
        begun?;
        let mut first_err = None;
        nal::annexb_iter(data).for_each(|u| self.next_unit(u, &mut first_err));
        self.settle();
        first_err.map_or(Ok(()), Err)
    }

    /// Decode one length-prefixed sample (one access unit, ISO/IEC 14496-15) and finish its
    /// picture.
    pub fn decode_sample(&mut self, data: &[u8]) -> Result<()> {
        // Every length is read before the first unit is decoded: a sample cut short decodes nothing.
        let begun = self.out.meter.begin(self.held_bytes()).map_err(Error::from);
        let mut told = 0;
        (self.key.sets, self.key.entry) = (false, false); // those of a configuration record are no sample's
        if let Err(e) = begun.and_then(|()| nal::each_length_prefixed(data, self.nal_length_size, |u| told += self.nal_length_size + u.len())) {
            self.lose(true);
            self.counted = false;
            self.key.marked = false;
            return Err(e);
        }
        // a length of 0 is no unit: a sample of zeros is made of them, and so is what a damaged file has where the slices were
        self.holds = if told == data.len() { Holds::NoPicture } else { Holds::Junk };
        let mut first_err = None;
        nal::each_length_prefixed(data, self.nal_length_size, |u| self.next_unit(u, &mut first_err))?;
        self.end_access_unit();
        let lost = self.take_lost(); // told now or not at all: it is not the next sample's (SR10761)
        match (first_err, lost) {
            // work that ran out at the end before all: that is no broken stream
            (Some(e), Some(l)) => Err(if matches!(l.refusal(), Some(Refused::Work | Refused::Stopped)) { l } else { e }),
            (e, l) => e.or(l).map_or(Ok(()), Err),
        }
    }

    /// One unit of several, whose first error is `first_err`; after one past the work, or that the caller stopped, none is looked at.
    fn next_unit(&mut self, u: &[u8], first_err: &mut Option<Error>) {
        let last = |e: &Error| matches!(e.refusal(), Some(Refused::Work | Refused::Stopped));
        if first_err.as_ref().is_some_and(last) {
            return;
        }
        if let Err(e) = self.unit(u) {
            if last(&e) {
                *first_err = None;
            }
            first_err.get_or_insert(e);
        }
    }

    /// The current access unit is complete: finish its picture. One that has bytes but no slice is a lost picture, for the film has a time for it,
    /// unless it is made of nothing but well-formed units of the other kinds: such a one, and one of no bytes at all, shows nothing, loses nothing, and
    /// leaves the references as they are (SR10966). Where the container marks an entry picture ([`Self::set_key`]) and there is none, it is lost; but
    /// parameter sets alone may stand before it in a sample of their own, so there the next picture tells. Without a mark nothing does.
    pub fn end_access_unit(&mut self) {
        self.finish_picture();
        let k = self.key;
        let holds = core::mem::take(&mut self.holds);
        let gone = holds == Holds::NoPicture && k.marked && self.key.empty();
        (self.key.marked, self.key.sets, self.key.entry) = (false, false, false);
        match holds {
            Holds::Slice => self.key.seen(k.marked, k.entry),
            Holds::NoPicture if !gone => {}
            _ => {
                self.lose(true);
                self.out.lost.get_or_insert(Error::Invalid("an access unit without a picture"));
            }
        }
        self.counted = false;
        self.settle();
    }

    /// End of stream: finish the current picture and output every frame still held.
    pub fn flush(&mut self) {
        self.finish_picture();
        self.lost_all += u64::from(core::mem::take(&mut self.key.missing));
        (self.holds, self.counted) = (Holds::NoPicture, false);
        self.dpb.flush(&mut self.out);
        self.settle();
    }

    /// What is not held any more goes back to the account.
    fn settle(&self) {
        self.out.meter.release_to(self.held_bytes());
    }

    /// Why an output frame was dropped (past the budget, or no memory), once. [`Self::decode_nal`] and
    /// [`Self::decode_sample`] answer it themselves; after [`Self::end_access_unit`] or [`Self::flush`] ask here.
    pub fn take_lost(&mut self) -> Option<Error> {
        self.out.lost.take()
    }

    /// Bytes of pictures, macroblock records, output frames and the unit read last held now.
    pub fn held_bytes(&self) -> u64 {
        let cur = self.cur.as_ref().map_or(0, |c| (c.pic.mb_w * c.pic.mb_h * (Picture::MB + PicState::MB)) as u64);
        self.dpb.bytes() + self.out.bytes() + cur + self.out.beside + self.counts.bytes() + (self.points.capacity() * core::mem::size_of::<Point>()) as u64
    }

    /// Whether [`Self::next_frame`] has one.
    pub fn frame_ready(&self) -> bool {
        self.out.bytes() > 0
    }

    /// The tag of the frame [`Self::next_frame`] gives next.
    pub fn next_tag(&self) -> Option<i64> {
        self.out.next().map(|f| f.tag)
    }

    /// The most units of work between two asks so far ([`crate::budget::STEP`]).
    pub fn widest_step(&self) -> u64 {
        self.out.meter.widest()
    }

    /// The next frame in output order, if one is ready.
    pub fn next_frame(&mut self) -> Option<Frame> {
        let f = self.out.pop();
        self.settle();
        f
    }

    /// Every frame ready for output, in output order.
    pub fn take_frames(&mut self) -> Vec<Frame> {
        core::iter::from_fn(|| self.next_frame()).collect() // bounded: the frames held already
    }

    /// Decode one NAL unit (header byte first, no start code or length prefix).
    pub fn decode_nal(&mut self, data: &[u8]) -> Result<()> {
        self.out.meter.begin(self.held_bytes())?;
        let r = self.unit(data);
        self.settle();
        r
    }

    /// One unit of the call going on.
    fn unit(&mut self, data: &[u8]) -> Result<()> {
        let r = self.nal(data);
        match data.first() {
            Some(&b) if r.is_ok() && b & 0x80 == 0 && b & 31 >= nal::NAL_SEI => self.key.sets |= matches!(b & 31, nal::NAL_SPS | nal::NAL_PPS),
            _ => self.holds = self.holds.max(Holds::Junk),
        }
        match self.take_lost() {
            Some(e) => r.and(Err(e)),
            None => r,
        }
    }

    /// The unit's RBSP buffer, with room for `n` bytes: [`nal::unescape`] then takes none.
    fn rbsp_room(&mut self, n: usize) -> Result<()> {
        self.rbsp.clear();
        if self.rbsp.capacity() < n {
            let old = core::mem::take(&mut self.rbsp);
            let room = n.max(old.capacity() * 2);
            self.out.meter.give_back(old);
            self.out.beside = 0;
            self.rbsp = self.out.meter.room(room)?;
            self.out.beside = self.rbsp.capacity() as u64;
        }
        Ok(())
    }

    fn nal(&mut self, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        self.out.meter.prepay(data.len(), limits::IN)?; // read all through the slices, each macroblock a step
        let h = nal::parse_header(data[0])?;
        self.rbsp_room(data.len())?;
        match h.nal_type {
            NAL_SLICE | NAL_IDR => self.decode_slice_nal(h.nal_type, h.ref_idc, &data[1..]),
            nal::NAL_SLICE_DPA..=nal::NAL_SLICE_DPC => Err(Error::Unsupported("data partitioning (Extended profile)")),
            nal::NAL_SPS => {
                self.end_picture();
                nal::unescape(&data[1..], &mut self.rbsp);
                let s = ps::parse_sps(&self.rbsp)?;
                let id = s.id as usize;
                self.sps[id] = Some(s);
                Ok(())
            }
            nal::NAL_PPS => {
                self.end_picture();
                nal::unescape(&data[1..], &mut self.rbsp);
                let sps = &self.sps;
                let p = ps::parse_pps(&self.rbsp, |id| sps.get(id as usize).and_then(|s| s.as_ref()).map_or(1, |s| s.chroma_format_idc))?;
                let id = p.id as usize;
                self.pps[id] = Some(p);
                Ok(())
            }
            nal::NAL_SEI => { self.end_picture(); self.sei(&data[1..]); Ok(()) }
            nal::NAL_AUD | nal::NAL_END_SEQ | nal::NAL_END_STREAM | 15..=18 => {
                self.end_picture();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// A unit that stands behind no slice of an access unit but in front of the next one's (7.4.1.2.3).
    fn end_picture(&mut self) {
        self.finish_picture();
        self.counted = false;
    }

    fn decode_slice_nal(&mut self, nal_type: u8, ref_idc: u8, payload: &[u8]) -> Result<()> {
        let mut rbsp = core::mem::take(&mut self.rbsp);
        nal::unescape(payload, &mut rbsp);
        let r = self.decode_slice(nal_type, ref_idc, &rbsp);
        self.rbsp = rbsp;
        r
    }

    fn decode_slice(&mut self, nal_type: u8, ref_idc: u8, rbsp: &[u8]) -> Result<()> {
        let mut r = BitReader::new(rbsp);
        let read = {
            let (pps, sps) = (&self.pps, &self.sps);
            ps::parse_slice_header(
                &mut r,
                nal_type,
                ref_idc,
                |id| pps.get(id as usize).and_then(|p| p.as_ref()),
                |id| sps.get(id as usize).and_then(|s| s.as_ref()),
            )
        };
        let (idr, needed) = (nal_type == NAL_IDR, ref_idc != 0);
        let sh = match read {
            Ok(sh) => sh,
            Err(e) => {
                self.holds = Holds::Slice;
                self.key.entry |= idr;
                if idr {
                    self.key.owed = None;
                }
                match &mut self.cur {
                    // a slice of the picture under decoding, or of another behind it
                    Some(c) if !c.is_whole() && (c.sh.idr, c.sh.nal_ref_idc != 0) == (idr, needed) => c.torn = c.torn.take().or(Some(e.clone())), // bounded: an error, no buffer
                    _ => {
                        self.finish_picture();
                        self.lose(needed);
                    }
                }
                return Err(e);
            }
        };
        if sh.redundant_pic_cnt > 0 {
            // A redundant coded picture: the primary one is decoded (it is never needed here).
            return Ok(());
        }
        if let Some(cur) = &self.cur {
            if new_picture(&cur.sh, &sh, &cur.sps) || cur.st.info.get(sh.first_mb as usize).is_none_or(|i| i.slice != u32::MAX) {
                self.finish_picture();
                self.counted = false;
            }
        }
        self.holds = Holds::Slice;
        if self.cur.is_none() {
            self.key.entry = sh.idr || sh.slice_type == SliceType::I || self.recovery.is_some();
            let begins = !sh.idr && sh.frame_num == 1 && (self.prev_ref_frame_num != 0 || self.dpb.pics.iter().any(|p| p.is_ref() && p.idr));
            if self.key.gone(sh.idr, self.fresh, begins) {
                self.key.missing += 1;
                self.forget();
            }
            if let Err(e) = self.start_picture(&sh) {
                self.lose(needed);
                return Err(e);
            }
        }
        let r = self.slice_data(&sh, rbsp);
        let (Err(e), Some(cur)) = (&r, &mut self.cur) else { return r };
        cur.torn.get_or_insert(e.clone()); // bounded: an error, no buffer
        if passed_over(cur, self.entry) { Ok(()) } else { r }
    }

    /// 7.4.1.2.4 is not repeated for the slices of the picture; the parameter sets are those the
    /// first slice activated.
    fn start_picture(&mut self, sh: &SliceHeader) -> Result<()> {
        let recovery = self.recovery.take();
        let pps = self.pps[sh.pps_id as usize].clone().ok_or(Error::Invalid("missing PPS"))?; // bounded: one parameter set, of fixed size
        let sps = self.sps[pps.sps_id as usize].clone().ok_or(Error::Invalid("missing SPS"))?; // bounded: one parameter set: 255 offsets at most
        self.shown_sps = sps.id as usize;
        let dims = (sps.width_mbs, sps.height_mbs());
        if self.dims != Some(dims) {
            // A new frame size: everything held is output first (C.4.4, inferred
            // no_output_of_prior_pics_flag taken as 0).
            self.dpb.flush(&mut self.out);
            self.dpb.pics.clear();
            self.dims = Some(dims);
        }
        self.out.meter.output(dims.0 as u64 * dims.1 as u64 * 256)?;
        let max_frame_num = 1u32 << sps.log2_max_frame_num;
        let point = recovery.filter(|&n| !sh.idr && (1..max_frame_num).contains(&n));
        let entry = point.is_some() && self.fresh && self.points.is_empty() && self.whole.is_none();
        let number = self.number + if sh.idr { 0 } else { ((sh.frame_num + max_frame_num - self.prev_ref_frame_num % max_frame_num) % max_frame_num) as i64 };
        self.dpb.size = sps.dpb_frames();
        self.dpb.max_reorder = sps.max_num_reorder.map(|v| v as usize);
        let (mb_w, mb_h) = (dims.0 as usize, dims.1 as usize);
        // Behind a reference picture a number is not that one's (7.4.3), and no order count is there twice (8.2.1): else an IDR picture between is lost
        let count = self.poc.compute(&sps, sh)?;
        if sh.idr {
            self.counts.clear();
        } else if self.dpb.pics.iter().any(|p| p.is_ref()) && sh.frame_num == self.prev_ref_frame_num % max_frame_num || self.counts.had(count.top.min(count.bottom)) {
            self.forget();
        }
        if sh.idr {
            self.no_points();
            self.prev_ref_frame_num = 0;
        } else if self.dpb.pics.iter().all(|p| !p.is_ref()) {
            // Behind an IDR picture some reference is always held: this is no whole stream's place, and what came before is not there, whatever the
            // number says (0 and 1 are no gap). As many blank frames stand for it as it may have held, else a picture from behind has its place in the lists
            let before = sps.max_num_ref_frames.clamp(1, max_frame_num - 1);
            self.prev_ref_frame_num = (sh.frame_num + max_frame_num - 1 - before) % max_frame_num;
            self.fill_frame_num_gap(&sps, sh, mb_w, mb_h, !entry)?;
            self.number = number - 1; // of its last frame
        } else if sh.frame_num != self.prev_ref_frame_num && sh.frame_num != (self.prev_ref_frame_num + 1) % max_frame_num {
            if !sps.gaps_allowed {
                self.forget();
            }
            self.fill_frame_num_gap(&sps, sh, mb_w, mb_h, !sps.gaps_allowed)?;
            self.number = number - 1;
        }
        if let Some(count) = point {
            let mut p = Point { names: number + count as i64, since: self.next_id, entry };
            while let Some(old) = self.points.pop_back_if(|old| old.names >= p.names) {
                p.entry |= old.entry;
            }
            // of those that name a picture before this one the last is enough too
            while self.points.get(1).is_some_and(|next| next.names <= number) {
                let old = self.points.pop_front().is_some_and(|old| old.entry);
                self.points[0].entry |= old;
            }
            self.points.push_back(p); // bounded: `names` grows from one to the next, and less than MaxFrameNum (7.4.3: 65536) past this picture
        }
        let poc = self.poc.compute(&sps, sh)?;
        let mut pic = self.picture(mb_w, mb_h)?;
        let st = PicState::new(&self.out.meter, mb_w, mb_h)?;
        self.next_id = self.next_id.wrapping_add(1);
        pic.top_poc = poc.top;
        pic.bottom_poc = poc.bottom;
        pic.poc = poc.top.min(poc.bottom);
        pic.frame_num = sh.frame_num;
        pic.idr = sh.idr;
        pic.tag = self.tag;
        pic.crop = sps.crop_rect();
        pic.full_range = sps.full_range;
        let scale = LevelScale::new(&pps.scaling(&sps));
        let settled = self.whole.as_ref().is_some_and(|w| pic.poc >= w.from);
        let over = (settled || self.whole.is_none() && !self.points.is_empty()).then(Over::default);
        self.cur = Some(CurPic { pic, st, sh: sh.clone(), sps, pps, poc, slices: Vec::new(), scale, torn: None, over, settled, number }); // bounded: one slice header: 67 operations a list
        Ok(())
    }

    /// An empty picture with the next id, when it is within the budget beside all that is held, with room for its records and,
    /// when those are gone, its output frame.
    fn picture(&self, mb_w: usize, mb_h: usize) -> Result<Picture> {
        self.settle(); // what the pictures before this one gave back
        self.out.meter.hold_total(self.held_bytes() + (mb_w * mb_h * (Picture::MB + PicState::MB.max(384))) as u64)?;
        Picture::new(&self.out.meter, mb_w, mb_h, self.next_id)
    }

    /// 8.2.5.2: frames for the skipped frame_num values, short-term references by the sliding
    /// window, never output. Only the last max_num_ref_frames of a long gap can survive the
    /// window, so only those are made, and they share one picture's samples.
    /// `missing`: they stand for pictures that were there.
    fn fill_frame_num_gap(&mut self, sps: &Sps, sh: &SliceHeader, mb_w: usize, mb_h: usize, missing: bool) -> Result<()> {
        let max = 1u32 << sps.log2_max_frame_num;
        // The previous reference frame may have been numbered under another parameter set.
        self.prev_ref_frame_num %= max;
        let gap = (sh.frame_num + max - self.prev_ref_frame_num - 1) % max;
        let keep = (sps.max_num_ref_frames.max(1)).min(gap);
        if gap > keep {
            self.prev_ref_frame_num = (self.prev_ref_frame_num + gap - keep) % max;
            if sps.poc_type != 0 {
                self.poc.skip_to(self.prev_ref_frame_num, max);
            }
        }
        let mut fake = SliceHeader { nal_ref_idc: 1, idr: false, delta_poc: [0, 0], delta_poc_bottom: 0, ..sh.clone() }; // bounded: one slice header: 67 operations a list
        for _ in 0..keep {
            let n = (self.prev_ref_frame_num + 1) % max;
            fake.frame_num = n;
            let mut poc = 0;
            if sps.poc_type != 0 {
                let r = self.poc.compute(sps, &fake)?;
                poc = r.top.min(r.bottom);
                self.poc.finish(sps, &fake, &r, false, 0);
            }
            self.dpb.sliding_window(sps, n);
            self.dpb.prune();
            self.out.meter.charge(1, limits::GAP)?;
            let blank = match self.dpb.blank().filter(|b| (b.mb_w, b.mb_h) == (mb_w, mb_h)) {
                Some(b) => b.clone(), // bounded: an `Arc`, no copy
                None => {
                    let mut b = self.picture(mb_w, mb_h)?;
                    b.planes[0].data.fill(128); // mid-level grey, what D.2.8 (NOTE 3) has a film entered at a refresh begin over; 8.2.5.2 leaves it free
                    Arc::new(b) // bounded: one blank picture's head; `picture` asked for its planes
                }
            };
            let mut p = Picture::inferred(blank, self.next_id);
            self.next_id = self.next_id.wrapping_add(1);
            p.missing = missing;
            p.frame_num = n;
            p.poc = poc;
            p.top_poc = poc;
            p.bottom_poc = poc;
            p.reference = crate::picture::RefState::Short;
            self.dpb.store(p, &mut self.out);
            self.prev_ref_frame_num = n;
        }
        Ok(())
    }

    /// Deblock, mark and store the picture under decoding. One that is torn, or has not all its macroblocks, is lost: it is marked and stored as its
    /// header says, so that the references stand as the stream means them, but it is not shown, and what predicts from it is lost too (SR10966).
    fn finish_picture(&mut self) {
        let Some(mut cur) = self.cur.take() else { return };
        let (mb_w, mb_h) = (cur.pic.mb_w, cur.pic.mb_h);
        if !cur.is_whole() {
            cur.torn.get_or_insert(Error::Invalid("a picture without all its macroblocks"));
        }
        for row in self.out.meter.steps(mb_h, mb_w as u64 * limits::END) {
            match row {
                Ok(_) if cur.torn.is_some() => {}
                Ok(y) => deblock_row(&mut cur.pic.planes, &cur.pic.motion, &cur.st.info, &cur.slices, mb_w, y, cur.pps.chroma_qp_offset),
                Err(e) => {
                    cur.torn = Some(e.into()); // bounded: an error, no buffer
                    break;
                }
            }
        }
        let silent = if cur.torn.is_none() {
            self.mend(&mut cur)
        } else {
            if cur.sh.nal_ref_idc != 0 {
                self.no_points(); // it holds none of what was to be made anew
            }
            false
        };
        cur.pic.lost = cur.torn.is_some();
        if cur.torn != Some(ABSENT) {
            self.counts.add(cur.pic.poc, if cur.sps.poc_type == 0 { cur.sps.log2_max_poc_lsb } else { 16 });
        }
        if silent || passed_over(&cur, self.entry) {
            self.lead_in += u64::from(silent || self.led);
        } else if let Some(e) = cur.torn.take() {
            self.count_lost();
            self.out.lost = Some(e);
        } else {
            self.counted = false;
            if core::mem::take(&mut self.fresh) || cur.sh.idr {
                self.entry = (!cur.sh.idr).then_some(cur.pic.poc);
                self.led = self.whole.as_ref().is_some_and(|w| w.entry);
            }
        }
        drop(cur.st);
        self.dpb.mark(&mut cur.pic, &cur.sh, &cur.sps);
        let mmco5 = cur.pic.mmco5;
        let mut top_after = cur.pic.top_poc;
        if mmco5 {
            // 8.2.1: tempPicOrderCnt = PicOrderCnt(CurrPic) is subtracted after decoding.
            let t = cur.pic.poc;
            cur.pic.top_poc = cur.pic.top_poc.saturating_sub(t);
            cur.pic.bottom_poc = cur.pic.bottom_poc.saturating_sub(t);
            cur.pic.poc = 0;
            top_after = cur.pic.top_poc;
            // 7.4.3: it had frame_num 0, for all that comes; and all that comes is shown behind it
            self.counts.clear();
            cur.pic.frame_num = 0;
            self.entry = None;
            if let Some(w) = &mut self.whole {
                w.from = i32::MIN;
            }
        }
        self.poc.finish(&cur.sps, &cur.sh, &cur.poc, mmco5, top_after);
        if cur.sh.nal_ref_idc != 0 {
            self.prev_ref_frame_num = if mmco5 { 0 } else { cur.sh.frame_num };
            self.number = cur.number;
        }
        if cur.sh.idr || mmco5 {
            if cur.sh.idr && cur.sh.no_output_of_prior_pics {
                self.dpb.pics.clear();
            } else {
                let own = (mb_w * mb_h * Picture::MB) as u64;
                self.out.beside += own;
                self.dpb.flush(&mut self.out);
                self.out.beside -= own;
            }
        }
        cur.pic.output_needed = !cur.pic.lost;
        self.dpb.store(cur.pic, &mut self.out);
    }

    /// What the refreshes say of the picture `cur`, whose own blocks are all there: whether one that took what is lost is right all the same. If not it is
    /// torn, and the answer is whether that is lost to nobody.
    fn mend(&mut self, cur: &mut CurPic) -> bool {
        let named = cur.sh.nal_ref_idc != 0;
        let reached = |p: &mut Point| named && p.names <= cur.number;
        let (took, gap) = cur.over.as_ref().map_or((false, None), |o| (o.took.get(), o.gap.get()));
        let mut right = !took;
        if took {
            // what was never there is lost in a refresh that began before it, and behind any that is over
            if let Some(id) = gap {
                while self.points.pop_front_if(|p| p.since < id).is_some() {}
                self.whole = None;
                while self.points.pop_front_if(reached).is_some() {}
            }
            right = gap.is_none() && (cur.settled || self.points.front_mut().is_some_and(reached));
        }
        if !right {
            cur.torn = Some(ABSENT);
            return self.points.front().is_some_and(|p| p.entry);
        }
        while let Some(p) = self.points.pop_front_if(reached) {
            self.fresh |= p.entry; // the film begins at this one
            self.whole.get_or_insert(Whole { from: cur.pic.poc, entry: p.entry });
        }
        false
    }

    /// slice_data() (7.3.4) of one slice.
    fn slice_data(&mut self, sh: &SliceHeader, rbsp: &[u8]) -> Result<()> {
        let cur = self.cur.as_mut().ok_or(Error::Invalid("slice without a picture"))?;
        let lists = if sh.slice_type == SliceType::I { [Vec::new(), Vec::new()] } else { self.dpb.ref_lists(sh, cur.pic.poc, &cur.sps)? };
        // Every slice begins at a macroblock no other has (decode_slice), so there are never more than macroblocks.
        if cur.slices.len() >= cur.st.info.len() {
            return Err(Error::Invalid("more slices than macroblocks"));
        }
        let slice = cur.slices.len() as u32;
        cur.slices.push(SliceDeblock { disable: sh.disable_deblocking, alpha_offset: sh.alpha_offset, beta_offset: sh.beta_offset }); // bounded: a slice a macroblock at most, asked above
        let (mb_w, mb_h) = (cur.pic.mb_w, cur.pic.mb_h);
        let total = mb_w * mb_h;
        let scale = &cur.scale;
        let meter = &self.out.meter;
        meter.charge(1, limits::SLICE)?;
        let mut ctx = SliceCtx {
            sps: &cur.sps,
            pps: &cur.pps,
            sh,
            slice,
            mb_w,
            mb_h,
            st: &mut cur.st,
            pic: &mut cur.pic,
            dpb: &self.dpb.pics,
            lists: [&lists[0], &lists[1]],
            over: cur.over.as_ref(),
            qp: sh.qp,
            prev_qp_nz: false,
        };
        let mut addr = sh.first_mb as usize;
        let is_i = sh.slice_type == SliceType::I;
        if ctx.pps.cabac {
            let mut c = Cabac::new(rbsp, sh.data_bit.div_ceil(8) * 8);
            c.init_contexts(if is_i { 0 } else { 1 + sh.cabac_init_idc as usize }, sh.qp);
            let mut e = Entropy::Cabac(c);
            loop {
                if addr >= total {
                    return Err(Error::Invalid("slice data runs past the picture"));
                }
                undecoded(&ctx, meter, addr)?;
                let skip = match &mut e {
                    Entropy::Cabac(c) => !is_i && ctx.cabac_skip(c, addr),
                    _ => false,
                };
                let mb = if skip { ctx.skip_mb(addr) } else { ctx.parse_mb(&mut e, addr)? };
                reconstruct(&mut ctx, scale, addr, &mb)?;
                addr += 1;
                let Entropy::Cabac(c) = &mut e else { unreachable!() };
                let end = c.terminate() == 1;
                if c.overran() {
                    return Err(Error::Truncated);
                }
                if end {
                    break;
                }
            }
        } else {
            let mut br = BitReader::new(rbsp);
            br.set_pos(sh.data_bit);
            let mut e = Entropy::Cavlc(br);
            loop {
                let Entropy::Cavlc(r) = &mut e else { unreachable!() };
                if !is_i {
                    let run = r.ue() as usize;
                    if r.overran() || addr + run > total {
                        return Err(Error::Invalid("mb_skip_run past the picture"));
                    }
                    for _ in 0..run {
                        undecoded(&ctx, meter, addr)?;
                        let mb = ctx.skip_mb(addr);
                        reconstruct(&mut ctx, scale, addr, &mb)?;
                        addr += 1;
                    }
                    let Entropy::Cavlc(r) = &mut e else { unreachable!() };
                    if run > 0 && !r.more_rbsp_data() {
                        break;
                    }
                }
                if addr >= total {
                    return Err(Error::Invalid("slice data runs past the picture"));
                }
                undecoded(&ctx, meter, addr)?;
                let mb = ctx.parse_mb(&mut e, addr)?;
                reconstruct(&mut ctx, scale, addr, &mb)?;
                addr += 1;
                let Entropy::Cavlc(r) = &mut e else { unreachable!() };
                if !r.more_rbsp_data() {
                    break;
                }
            }
        }
        Ok(())
    }
}

impl CurPic {
    fn is_whole(&self) -> bool {
        self.st.begun == self.st.info.len()
    }
}

/// SR10966: whether `cur` is lost to nobody: it is shown before the picture the film was entered at, `entry`, and needs one from before that.
fn passed_over(cur: &CurPic, entry: Option<i32>) -> bool {
    cur.torn == Some(ABSENT) && entry.is_some_and(|e| cur.pic.poc < e)
}

/// CODECSIZE (SR10631): a macroblock is in one slice of a primary coded picture (7.4.1.2.4). Without this a picture's slices,
/// each begun one macroblock before the last and run to the end, decode it over and over: the area squared from ten bytes each.
/// And here each one, whatever road leads to it, is counted.
fn undecoded(ctx: &SliceCtx, meter: &Meter, addr: usize) -> Result<()> {
    meter.charge(1, limits::MB)?;
    if ctx.st.info[addr].slice == u32::MAX { Ok(()) } else { Err(Error::Invalid("slice data runs into another slice")) }
}

/// 7.4.1.2.4: does slice header `b` begin a new primary coded picture after `a`?
fn new_picture(a: &SliceHeader, b: &SliceHeader, sps: &Sps) -> bool {
    a.frame_num != b.frame_num
        || a.pps_id != b.pps_id
        || (a.nal_ref_idc == 0) != (b.nal_ref_idc == 0)
        || (sps.poc_type == 0 && (a.poc_lsb != b.poc_lsb || a.delta_poc_bottom != b.delta_poc_bottom))
        || (sps.poc_type == 1 && a.delta_poc != b.delta_poc)
        || a.idr != b.idr
        || (a.idr && b.idr && a.idr_pic_id != b.idr_pic_id)
}

/// Is the luma sample at (x, y) relative to macroblock `addr` available for intra prediction
/// of a block whose top-left luma4x4BlkIdx is `limit` (8.3.1.2 and its 8x8 / 16x16 / chroma
/// counterparts)?
fn sample_available(ctx: &SliceCtx, addr: usize, x: isize, y: isize, limit: usize) -> bool {
    match ctx.nb(addr, x.div_euclid(4), y.div_euclid(4), 4) {
        None => false,
        Some((m, nx, ny)) => {
            if m == addr {
                return blk_at(nx, ny) < limit;
            }
            !(ctx.pps.constrained_intra_pred && !ctx.st.info[m].kind.is_intra())
        }
    }
}

/// Gather the edges of a luma block at (bx, by) (samples, relative to the macroblock) of size n,
/// with `tr` top-right samples (n for 4x4 / 8x8, 0 for 16x16).
fn luma_edges(ctx: &SliceCtx, addr: usize, bx: usize, by: usize, n: usize, tr: usize, limit: usize) -> Edges {
    let pl = &ctx.pic.planes[0];
    let (px, py) = ((addr % ctx.mb_w) * 16 + bx, (addr / ctx.mb_w) * 16 + by);
    let (bxi, byi) = (bx as isize, by as isize);
    let mut e = Edges::new();
    e.has_top = sample_available(ctx, addr, bxi, byi - 1, limit);
    e.has_left = sample_available(ctx, addr, bxi - 1, byi, limit);
    e.has_tl = sample_available(ctx, addr, bxi - 1, byi - 1, limit);
    if e.has_top {
        for x in 0..n {
            e.top[x] = pl.data[(py - 1) * pl.w + px + x] as i32;
        }
        if tr > 0 {
            if sample_available(ctx, addr, bxi + n as isize, byi - 1, limit) {
                for x in 0..tr {
                    e.top[n + x] = pl.data[(py - 1) * pl.w + px + n + x] as i32;
                }
            } else {
                for x in 0..tr {
                    e.top[n + x] = e.top[n - 1];
                }
            }
        }
    }
    if e.has_left {
        for y in 0..n {
            e.left[y] = pl.data[(py + y) * pl.w + px - 1] as i32;
        }
    }
    if e.has_tl {
        e.tl = pl.data[(py - 1) * pl.w + px - 1] as i32;
    }
    e
}

fn chroma_edges(ctx: &SliceCtx, addr: usize, c: usize) -> Edges {
    let pl = &ctx.pic.planes[c];
    let (px, py) = ((addr % ctx.mb_w) * 8, (addr / ctx.mb_w) * 8);
    let mut e = Edges::new();
    e.has_top = sample_available(ctx, addr, 0, -1, 16);
    e.has_left = sample_available(ctx, addr, -1, 0, 16);
    e.has_tl = sample_available(ctx, addr, -1, -1, 16);
    if e.has_top {
        for x in 0..8 {
            e.top[x] = pl.data[(py - 1) * pl.w + px + x] as i32;
        }
    }
    if e.has_left {
        for y in 0..8 {
            e.left[y] = pl.data[(py + y) * pl.w + px - 1] as i32;
        }
    }
    if e.has_tl {
        e.tl = pl.data[(py - 1) * pl.w + px - 1] as i32;
    }
    e
}

fn write_block(ctx: &mut SliceCtx, c: usize, x0: usize, y0: usize, n: usize, src: &[i32]) {
    let pl = &mut ctx.pic.planes[c];
    for y in 0..n {
        for x in 0..n {
            pl.data[(y0 + y) * pl.w + x0 + x] = src[y * n + x].clamp(0, 255) as u8;
        }
    }
}

/// Reconstruct macroblock `addr` from its parsed syntax: prediction (8.3 / 8.4) plus residual
/// (8.5), into the current picture.
fn reconstruct(ctx: &mut SliceCtx, ls: &LevelScale, addr: usize, mb: &Mb) -> Result<()> {
    let (mx, my) = ((addr % ctx.mb_w) * 16, (addr / ctx.mb_w) * 16);
    let intra = mb.kind.is_intra();
    ctx.pic.motion.mb_intra[addr] = intra;
    if mb.kind == MbKind::IPcm {
        for c in 0..3 {
            let (n, x0, y0, off) = if c == 0 { (16, mx, my, 0) } else { (8, mx / 2, my / 2, 256 + (c - 1) * 64) };
            let src: Vec<i32> = mb.pcm[off..off + n * n].iter().map(|&v| v as i32).collect(); // bounded: one block, 16x16
            write_block(ctx, c, x0, y0, n, &src);
        }
        return Ok(());
    }
    let qp = mb.qp;
    let qpc = [QPC[(qp + ctx.pps.chroma_qp_offset[0]).clamp(0, 51) as usize] as i32, QPC[(qp + ctx.pps.chroma_qp_offset[1]).clamp(0, 51) as usize] as i32];
    let (l4y, l8) = if intra { (0, 0) } else { (3, 1) };
    let stride = ctx.pic.planes[0].w;

    // Luma.
    match mb.kind {
        MbKind::I4x4 => {
            let mut pred = [0i32; 64];
            for blk in 0..16 {
                let (bx, by) = (BLK_X[blk] * 4, BLK_Y[blk] * 4);
                let e = luma_edges(ctx, addr, bx, by, 4, 4, blk);
                pred_nxn(4, mb.modes[blk], &e, &mut pred);
                write_block(ctx, 0, mx + bx, my + by, 4, &pred[..16]);
                if (ctx.st.info[addr].nz >> blk) & 1 == 1 {
                    let mut c = mb.luma[blk];
                    scale4(&mut c, &ls.l4[l4y][(qp % 6) as usize], qp, false);
                    idct4_add(&c, &mut ctx.pic.planes[0].data, (my + by) * stride + mx + bx, stride);
                }
            }
        }
        MbKind::I8x8 => {
            let mut pred = [0i32; 64];
            for b8 in 0..4 {
                let (bx, by) = ((b8 % 2) * 8, (b8 / 2) * 8);
                let e = luma_edges(ctx, addr, bx, by, 8, 8, b8 * 4);
                let f = filter_8x8_edges(&e);
                pred_nxn(8, mb.modes[b8], &f, &mut pred);
                write_block(ctx, 0, mx + bx, my + by, 8, &pred);
                if (ctx.st.info[addr].nz >> (b8 * 4)) & 1 == 1 {
                    let mut c = mb.luma8[b8];
                    scale8(&mut c, &ls.l8[l8][(qp % 6) as usize], qp);
                    idct8_add(&c, &mut ctx.pic.planes[0].data, (my + by) * stride + mx + bx, stride);
                }
            }
        }
        MbKind::I16x16 => {
            let e = luma_edges(ctx, addr, 0, 0, 16, 0, 16);
            let mut pred = [0i32; 256];
            pred_16x16(mb.i16_mode, &e, &mut pred);
            write_block(ctx, 0, mx, my, 16, &pred);
            let q6 = (qp % 6) as usize;
            let dc = if mb.dc.iter().any(|&v| v != 0) { luma_dc(&mb.dc, ls.l4[0][q6][0], qp) } else { [0; 16] };
            for blk in 0..16 {
                let (bx, by) = (BLK_X[blk], BLK_Y[blk]);
                let mut c = mb.luma[blk];
                c[0] = dc[by * 4 + bx];
                if c.iter().all(|&v| v == 0) {
                    continue;
                }
                scale4(&mut c, &ls.l4[0][q6], qp, true);
                idct4_add(&c, &mut ctx.pic.planes[0].data, (my + by * 4) * stride + mx + bx * 4, stride);
            }
        }
        _ => {
            ctx.inter_mb(addr, mb)?;
            let nz = ctx.st.info[addr].nz;
            if mb.t8x8 {
                for b8 in 0..4 {
                    if (nz >> (b8 * 4)) & 1 == 1 {
                        let (bx, by) = ((b8 % 2) * 8, (b8 / 2) * 8);
                        let mut c = mb.luma8[b8];
                        scale8(&mut c, &ls.l8[l8][(qp % 6) as usize], qp);
                        idct8_add(&c, &mut ctx.pic.planes[0].data, (my + by) * stride + mx + bx, stride);
                    }
                }
            } else {
                for blk in 0..16 {
                    if (nz >> blk) & 1 == 1 {
                        let (bx, by) = (BLK_X[blk] * 4, BLK_Y[blk] * 4);
                        let mut c = mb.luma[blk];
                        scale4(&mut c, &ls.l4[l4y][(qp % 6) as usize], qp, false);
                        idct4_add(&c, &mut ctx.pic.planes[0].data, (my + by) * stride + mx + bx, stride);
                    }
                }
            }
        }
    }

    // Chroma.
    let cstride = ctx.pic.planes[1].w;
    for c in 0..2 {
        if intra {
            let e = chroma_edges(ctx, addr, 1 + c);
            let mut pred = [0i32; 64];
            pred_chroma(mb.chroma_mode, &e, &mut pred);
            write_block(ctx, 1 + c, mx / 2, my / 2, 8, &pred);
        }
        if mb.cbp >> 4 == 0 {
            continue;
        }
        let list = if intra { 1 + c } else { 4 + c };
        let q = qpc[c];
        let q6 = (q % 6) as usize;
        let dc = chroma_dc(&mb.cdc[c], ls.l4[list][q6][0], q);
        for blk in 0..4 {
            let mut co = mb.cac[c][blk];
            co[0] = dc[blk];
            if co.iter().all(|&v| v == 0) {
                continue;
            }
            scale4(&mut co, &ls.l4[list][q6], q, true);
            let (bx, by) = ((blk % 2) * 4, (blk / 2) * 4);
            idct4_add(&co, &mut ctx.pic.planes[1 + c].data, (my / 2 + by) * cstride + mx / 2 + bx, cstride);
        }
    }
    Ok(())
}

// ---- H264COREHRD (LEDGER SR708): buffering_period / pic_timing SEI notes (named tail block) ----

/// The most HRD notes kept until they are taken: a note is at most 600 bytes, so 2.4 MB at the most.
const MAX_NOTES: usize = 1 << 12;

/// The HRD SEI messages read so far (drained by [`Decoder::take_hrd_notes`]) and the SPS the last buffering_period named.
#[derive(Default)]
struct HrdNotes {
    notes: Vec<HrdNote>,
    sps_id: Option<u32>,
}

/// One HRD SEI message (Annex D): which picture it precedes and what it carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HrdNote {
    /// The decode-order id the picture after the SEI takes (the decoder's picture counter; frames filling a frame_num gap
    /// also take ids).
    pub pic: i32,
    /// The caller's tag at the SEI ([`Decoder::set_tag`]).
    pub tag: i64,
    pub kind: HrdKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HrdKind {
    /// buffering_period (D.1.2): seq_parameter_set_id and, per SchedSelIdx, (initial_cpb_removal_delay,
    /// initial_cpb_removal_delay_offset) of the NAL and the VCL HRD (empty when that HRD is absent).
    BufferingPeriod { sps_id: u32, nal: Vec<(u32, u32)>, vcl: Vec<(u32, u32)> },
    /// pic_timing (D.1.3): cpb_removal_delay and dpb_output_delay (present only under CpbDpbDelaysPresentFlag).
    PicTiming { cpb_removal_delay: u32, dpb_output_delay: u32 },
}

impl Decoder {
    /// sei_rbsp (7.3.2.3): every sei_message; buffering_period and pic_timing are noted, every other payload is skipped by
    /// its size. A truncated or unreadable message ends the walk and notes nothing; a SEI is never an error.
    fn sei(&mut self, payload: &[u8]) {
        let mut rbsp = core::mem::take(&mut self.rbsp);
        nal::unescape(payload, &mut rbsp);
        let mut i = 0usize;
        // more_rbsp_data: anything before the final rbsp_trailing_bits byte (0x80) starts another sei_message.
        while i < rbsp.len() && !(i + 1 == rbsp.len() && rbsp[i] == 0x80) {
            let mut field = || {
                let mut v = 0usize;
                while *rbsp.get(i)? == 0xFF {
                    v += 255;
                    i += 1;
                }
                v += *rbsp.get(i)? as usize;
                i += 1;
                Some(v)
            };
            let (Some(ty), Some(size)) = (field(), field()) else { break };
            let Some(body) = rbsp.get(i..i + size) else { break };
            i += size;
            let kind = match ty {
                0 => self.buffering_period(body),
                1 => self.pic_timing(body),
                6 => {
                    self.recovery = Some(BitReader::new(body).ue());
                    None
                }
                _ => None,
            };
            if let Some(kind) = kind {
                // CODECSIZE (SR10631): a caller that never takes the notes holds at most MAX_NOTES of them, the oldest.
                if self.hrd.notes.len() < MAX_NOTES {
                    self.hrd.notes.push(HrdNote { pic: self.next_id, tag: self.tag, kind }); // bounded: MAX_NOTES, asked above
                }
            }
        }
        self.rbsp = rbsp;
    }

    /// buffering_period (D.1.2), read against the SPS it names.
    fn buffering_period(&mut self, body: &[u8]) -> Option<HrdKind> {
        let mut r = BitReader::new(body);
        let sps_id = r.ue();
        let sps = self.sps.get(sps_id as usize)?.as_ref()?;
        let mut read = |h: Option<ps::Hrd>| {
            let mut v = Vec::new();
            if let Some(h) = h {
                for _ in 0..h.cpb_cnt.min(32) {
                    v.push((r.u(h.initial_cpb_removal_delay_len), r.u(h.initial_cpb_removal_delay_len))); // bounded: 32
                }
            }
            v
        };
        let nal = read(sps.nal_hrd);
        let vcl = read(sps.vcl_hrd);
        if r.overran() {
            return None;
        }
        self.hrd.sps_id = Some(sps_id);
        Some(HrdKind::BufferingPeriod { sps_id, nal, vcl })
    }

    /// pic_timing (D.1.3): the two delays, when the SPS's HRD makes them present (lengths from the NAL HRD, else the VCL's).
    fn pic_timing(&self, body: &[u8]) -> Option<HrdKind> {
        let h = self.hrd_sps().and_then(|s| s.nal_hrd.or(s.vcl_hrd))?;
        let mut r = BitReader::new(body);
        let cpb_removal_delay = r.u(h.cpb_removal_delay_len);
        let dpb_output_delay = r.u(h.dpb_output_delay_len);
        if r.overran() {
            return None;
        }
        Some(HrdKind::PicTiming { cpb_removal_delay, dpb_output_delay })
    }

    /// The SPS a pic_timing is read against: the one the last buffering_period named (the active SPS of an HRD-conforming
    /// stream, D.2.2), else the lowest-id SPS held.
    fn hrd_sps(&self) -> Option<&Sps> {
        let named = self.hrd.sps_id.and_then(|id| self.sps.get(id as usize)?.as_ref());
        named.or_else(|| self.sps.iter().flatten().next())
    }

    /// The buffering_period / pic_timing messages read since the last call, in decoding order.
    pub fn take_hrd_notes(&mut self) -> Vec<HrdNote> {
        core::mem::take(&mut self.hrd.notes)
    }
}
