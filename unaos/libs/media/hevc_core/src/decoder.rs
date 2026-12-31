// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The decoder: NAL units in decoding order, frames out in output order (the API of h264_core's `Decoder`).
//!
//! - A picture begins at a slice segment with first_slice_segment_in_pic_flag and ends at the next one, at an access
//!   unit delimiter, a VPS / SPS, end of sequence / bitstream, the end of a length-prefixed sample, or
//!   [`Decoder::flush`].
//! - Picture start: parameter set activation (the refusals by name), PicOrderCntVal (8.3.1, prevTid0Pic),
//!   NoRaslOutputFlag (IDR, BLA, the first CRA and the CRA after an end of sequence; the RASL pictures of such an IRAP
//!   are dropped, as C.5.2.2 never outputs them) and the output of prior pictures (C.5.2.2).
//! - Picture end: deblocking (8.7.2), SAO (8.7.3), the conformance-window crop, and the "bumping" of C.5.2.3 on
//!   sps_max_num_reorder_pics / SpsMaxLatencyPictures / sps_max_dec_pic_buffering.
//! - HEVCINTER (SR216): every decoded picture is stored in ONE [`Dpb`] (reference marking and output order); at a
//!   picture start the reference picture set is applied (8.3.2) before the C.5.2.2 removal, and every independent P
//!   / B slice gets its reference picture lists (8.3.4, [`Decoder::slice_ref_lists`]) and the collocated picture.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use crate::budget::{Budget, Refused};
use crate::ctu::{SliceDecoder, Storage};
use crate::deblock::deblock_within;
use crate::dpb::{ABSENT, Dpb, RefList, Rps, MAX_POC};
use crate::inter::{InterCtx, Over};
use h264_core::dpb::Counts;
use crate::limits;
use crate::nal::{self, NalHeader, AUD_NUT, CRA_NUT, EOB_NUT, EOS_NUT, PPS_NUT, SPS_NUT, PREFIX_SEI_NUT, SUFFIX_SEI_NUT, VPS_NUT};
use crate::out::Out;
use crate::picture::{Picture, SliceInfo, NO_SLICE};
use crate::ps::{parse_pps, parse_sps, parse_vps, Geometry, Pps, Sps, Vps, MAX_DPB};
use crate::sao::sao_within;
use crate::sei::{self, HashCheck, PictureHash};
use crate::slice::{parse_slice_header, peek_pps_id, SliceHeader, SliceType};
use crate::{Error, Frame, Result};

/// A recovery point that is under way (D.3.8): the pictures behind it are made anew a stretch at a time, so each still predicts from ones before it. Up to
/// the PicOrderCntVal it names they are decoded over what is lost, and not shown if they took any of it. h264_core's rule (SR11080).
struct Point {
    names: i32,
    /// Its own PicOrderCntVal: what is not there from before it is a loss the point is there for; one behind it, if a block takes it, is a picture lost
    /// inside the refresh, and ends it.
    since: i32,
    /// The film was entered here: what is not shown up to the one it names is lost to nobody.
    entry: bool,
}

/// What became of a picture whose blocks are all there.
enum End {
    /// Right to the bit, or right because a point says so.
    Shown,
    /// Not to be shown, and lost to nobody; `led`: for the film was entered inside a refresh.
    Passed { led: bool },
    Lost,
}

struct CurPic {
    pic: Picture,
    sps: Sps,
    pps: Pps,
    geo: Geometry,
    store: Storage,
    /// The NAL unit header of its first slice, and where its latest slice segment began, in tile scan ([`CurPic::takes`]).
    nal: NalHeader,
    last_ts: u32,
    /// The header of the current slice's independent segment (for dependent segments).
    indep: Option<SliceHeader>,
    /// The picture's reference picture set (8.3.2) and the current slice's lists (8.3.4).
    rps: Rps,
    lists: [RefList; 2],
    /// What it took of what is lost; and whether it is behind the picture a point named.
    over: Over,
    settled: bool,
    /// HEVCCONF (SR321): the picture's decoded picture hash (a suffix SEI of its access unit), checked at its end.
    hash: Option<PictureHash>,
    /// The first unit that failed since the picture began, other than one of its slices (such a one drops it at once): what is said of the picture if it
    /// is not whole at its end (SR10871).
    torn: Option<Error>,
}

/// Said of a picture that ended without all its blocks and without a unit that failed.
const HOLE: &str = "a picture without all its slices";

/// What the units of the access unit going on were so far; of two the later named counts (SR10967).
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Holds {
    /// No unit at all, or well-formed ones that are no picture's: those of types 32 on (parameter sets, supplements, delimiters, filler, ends, and what
    /// is reserved or unspecified there, which 7.4.2.2 has a decoder pass over), and any unit of a layer above the base.
    #[default]
    NoPicture,
    /// Bytes that are neither those nor a slice; a reserved type of the base layer among those of slices (10 to 15, 22 to 31) is one.
    Junk,
    /// A slice of the base layer, read or not, or its picture is counted lost.
    Slice,
}

/// SR10967: what the container's mark of an entry picture says of an access unit without one ([`Decoder::set_key`]).
#[derive(Clone, Copy, Default)]
struct Key {
    /// The access unit going on is marked.
    marked: bool,
    /// It has a parameter set that was read, and the type of its picture is an entry one.
    sets: bool,
    entry: bool,
    /// What the marks of the file were so far, kept over a [`Decoder::reset`]: any picture was marked; one that is not an entry one was; one was not.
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
    /// file that marks a picture that is not an entry one marks them all, if none was without a mark, and there it says nothing (SR10967).
    fn empty(&mut self) -> bool {
        if self.every && !self.mixed {
            return false;
        }
        self.owed = if self.sets { Some(Owed::Sets) } else { (self.keys && (self.every || !self.mixed)).then_some(Owed::Nothing) };
        self.owed.is_none()
    }

    /// The next picture is here: whether the one that was owed is missing. `alone`: it is an IDR or BLA one, behind which nothing older is held; `new`:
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

impl CurPic {
    /// Every coding tree block was decoded.
    fn is_whole(&self) -> bool {
        self.pic.ctb_slice.iter().all(|&s| s != NO_SLICE)
    }

    /// A slice segment that is not the first of its picture is this picture's (SR10874). Compared is all that the Recommendation wants equal in
    /// every slice segment of a picture: the NAL unit type and TemporalId (7.4.2.2), and the header's picture-wide fields (7.4.7.1, 7.4.8; the
    /// PPS id is compared before the header is read). The POC is its lsb here: the rest of it derives from the first slice alone. Segments
    /// come in growing tile scan, and one that begins behind the latest on a block not yet written writes over none.
    ///
    /// A picture that is not whole ends, lost, where the next one's first segment comes (`decode_slice`) and at the end of its sample
    /// ([`Decoder::decode_sample`]; after [`Decoder::decode_annexb`] the caller's [`Decoder::end_access_unit`]). In the files our demuxers read, MP4,
    /// Matroska and HEIF, no picture goes on in the next sample: an MP4 sample is an access unit (ISO/IEC 14496-15), a Matroska block or each frame of
    /// its lace is one too (RFC 9559), a HEIF item is one picture (SR10878).
    ///
    /// What stays possible: ONE sample that holds, against those rules, the beginning of one picture and the end of another whose first segment is
    /// not there. An IDR picture's slices carry no POC and no reference picture set, so two IDR pictures of one type, PPS, pic_output_flag and
    /// no_output_of_prior_pics_flag are joined if the addresses grow; so is a dependent slice segment, which carries only its type, PPS,
    /// no_output_of_prior_pics_flag and address. No other field tells pictures apart; a delimiter does, and a decoded picture hash shows it.
    fn takes(&self, nal: &NalHeader, sh: &SliceHeader) -> Result<()> {
        if *nal != self.nal {
            return Err(Error::Invalid("slice segments of one picture differ in NAL unit type or TemporalId"));
        }
        let wide = |h: &SliceHeader| {
            (h.pic_output_flag, h.no_output_of_prior_pics_flag, h.pic_order_cnt_lsb, h.short_term_ref_pic_set_sps_flag, h.short_term_ref_pic_set_idx, h.num_long_term_sps, h.temporal_mvp_enabled_flag)
        };
        if !self.indep.as_ref().is_some_and(|p| wide(p) == wide(sh) && p.st_rps == sh.st_rps && p.long_term == sh.long_term) {
            return Err(Error::Invalid("a slice segment of another picture"));
        }
        let rs = sh.segment_address as usize;
        if self.geo.rs_to_ts[rs] <= self.last_ts || self.pic.ctb_slice[rs] != NO_SLICE {
            return Err(Error::Invalid("slice segment address does not grow"));
        }
        Ok(())
    }
}

/// An H.265 decoder for one stream.
pub struct Decoder {
    vps: Vec<Option<Vps>>,
    sps: Vec<Option<Sps>>,
    pps: Vec<Option<Pps>>,
    cur: Option<CurPic>,
    /// The reference picture lists of each independent P / B slice of the latest picture started.
    lists_log: Vec<[RefList; 2]>,
    /// HEVCCONF (SR321): (PicOrderCntVal, verdict) of every picture that carried a decoded picture hash.
    hashes: Vec<(i32, HashCheck)>,
    /// HEVCSCCTAIL (SR365): refuse an SPS / PPS above its level by name ([`Decoder::set_strict_levels`]).
    strict_levels: bool,
    pub(crate) out: Out,
    tag: i64,
    nal_length_size: usize,
    rbsp: Vec<u8>,
    /// No picture since the start, a reset or an end of sequence: a CRA gets NoRaslOutputFlag 1.
    first_picture: bool,
    /// The associated IRAP had NoRaslOutputFlag 1: its RASL pictures are dropped.
    skip_rasl: bool,
    /// PicOrderCntVal of prevTid0Pic.
    prev_tid0_poc: i32,
    /// (sps_max_num_reorder_pics, SpsMaxLatencyPictures or 0, sps_max_dec_pic_buffering) of the active SPS.
    bump: (u32, u32, u32),
    /// HEVCREXT (SR334): a consumer that shows 4:2:0 at one bit depth only refuses 4:2:2 / 4:4:4 and unequal luma / chroma
    /// depths by name ([`Decoder::set_chroma_420_only`]); no in-tree consumer sets it since COLOURONE422 (SR359).
    chroma_420_only: bool,
    /// Why a picture was dropped at its end: the decoder's next answer.
    lost: Option<Error>,
    /// The pictures lost since the decoder was made (SR10875).
    lost_all: u64,
    /// recovery_poc_cnt of the recovery point the next picture is.
    recovery: Option<i32>,
    /// The refreshes under way, the earliest first. Each names a later picture than the one before it, for one that is there no later makes the older
    /// one needless: so they are fewer than MaxPicOrderCntLsb.
    points: VecDeque<Point>,
    /// One is over: from the PicOrderCntVal it names on the stream says that pictures are right.
    over: Option<Point>,
    /// No picture was good or lost since the start or the last [`Self::reset`]; the PicOrderCntVal the film begins at, if that is no IRAP picture's, for
    /// what is shown before it may need some from before the start; and whether it was entered inside a refresh.
    fresh: bool,
    counts: Counts,
    entry: Option<(i32, bool)>,
    lead_in: u64,
    /// The picture begun and not yet stored: its PicOrderCntVal, and whether it was to be shown.
    begun: Option<(i32, bool)>,
    /// The picture whose slices come now is counted lost already.
    dropped: bool,
    /// A picture was lost before its header was read. It may have been an IDR one, and the PicOrderCntVal of the next may be read a cycle off, so a
    /// picture held from before it could answer to another's: none is a reference any more (SR10960).
    cut: bool,
    holds: Holds,
    key: Key,
    /// The sequence parameter set the latest picture begun names (SR10968).
    shown_sps: usize,
    /// The unit under decoding was not looked into yet.
    unread: bool,
    /// The picture under decoding has all its slices, and waits for the work its end costs (SR10777).
    whole: bool,
    /// The bytes of `rbsp`, which a slice under decoding has out of here.
    rbsp_bytes: u64,
    /// The decoded picture buffer: references and pictures waiting for output (HEVCINTER); in it the caller's budget and the count against
    /// it (SR10637). Last: fields drop in order, and the room goes back after what it was for.
    dpb: Dpb,
}

/// The refusals by name (the crate doc): what an activated SPS / PPS may not use. HEVCREXT (SR334): 4:2:2, 4:4:4, 12
/// bits and unequal luma / chroma depths decode. HEVCREXTTOOLS (SR345): every range extension tool, monochrome and the
/// 16-bit profiles decode; separate colour planes are refused by name. HEVCREXTSCC (SR357): the screen content coding
/// tools decode (palette, intra block copy, the adaptive colour transform); refused by name: an SCC body behind the
/// multilayer / 3D bodies, and the colour transform at unequal luma / chroma depths.
fn check_supported(sps: &Sps, pps: &Pps) -> Result<()> {
    if sps.separate_colour_plane_flag {
        return Err(Error::Unsupported("separate colour planes (HEVCREXT)"));
    }
    if sps.bit_depth_luma > 16 || sps.bit_depth_chroma > 16 {
        return Err(Error::Unsupported("bit depth above 16 (HEVCREXT-TOOLS)"));
    }
    if sps.scc_unparsed || pps.scc_unparsed {
        return Err(Error::Unsupported("screen content coding beside the multilayer / 3D extensions (HEVCREXT-SCC)"));
    }
    if pps.scc.curr_pic_ref_enabled_flag && !sps.scc.curr_pic_ref_enabled_flag {
        return Err(Error::Invalid("pps_curr_pic_ref_enabled_flag without sps_curr_pic_ref_enabled_flag"));
    }
    if pps.scc.residual_adaptive_colour_transform_enabled_flag {
        if sps.chroma_array_type() != 3 {
            return Err(Error::Invalid("residual_adaptive_colour_transform_enabled_flag off 4:4:4"));
        }
        if sps.bit_depth_luma != sps.bit_depth_chroma {
            return Err(Error::Unsupported("adaptive colour transform with unequal luma and chroma depths (HEVCREXT-SCC)"));
        }
    }
    if pps.scc.palette_predictor_initializers.as_ref().is_some_and(|r| !r[0].is_empty()) {
        let (y, c) = pps.scc.entry_bit_depth;
        if y != sps.bit_depth_luma || (!pps.scc.monochrome_palette_flag && c != sps.bit_depth_chroma) {
            return Err(Error::Invalid("palette predictor initializer bit depths differ from the SPS"));
        }
    }
    Ok(())
}

impl Decoder {
    /// CODECSIZE (SR10637): a decoder that never holds more than `budget` nor does more work a call: a picture past it is an
    /// [`Error::Refused`], before anything is taken or done for it. It is for one film or picture file: all its calls together go over
    /// so many samples and what its bytes allow, [`Decoder::reset`] and [`Decoder::set_budget`] included (SR2080).
    pub fn new(budget: Budget) -> Decoder {
        Decoder {
            vps: vec![None; 16],
            sps: vec![None; 16],
            pps: vec![None; 64],
            cur: None,
            lists_log: Vec::new(),
            hashes: Vec::new(),
            strict_levels: false,
            out: Out::default(),
            tag: 0,
            nal_length_size: 4,
            rbsp: Vec::new(),
            first_picture: true,
            skip_rasl: false,
            prev_tid0_poc: 0,
            bump: (0, 0, 1),
            chroma_420_only: false,
            lost: None,
            lost_all: 0,
            recovery: None,
            points: VecDeque::new(),
            over: None,
            fresh: true,
            counts: Counts::default(),
            entry: None,
            lead_in: 0,
            begun: None,
            dropped: false,
            cut: false,
            holds: Holds::NoPicture,
            key: Key::default(),
            shown_sps: 0,
            unread: false,
            whole: false,
            rbsp_bytes: 0,
            dpb: Dpb::new(budget),
        }
    }

    /// Another budget from the next call on. A decoder whose work had run out goes on only through this, and one
    /// whose film's work had run out not at all.
    pub fn set_budget(&mut self, budget: Budget) {
        self.dpb.meter.set(budget);
        self.take_lost(); // it was the other budget's
    }

    pub fn budget(&self) -> Budget {
        self.dpb.meter.budget()
    }

    /// The work of the last call that decoded, with what [`Self::end_access_unit`] and [`Self::flush`] added to it.
    pub fn work_done(&self) -> u64 {
        self.dpb.meter.spent()
    }

    /// The most units of work between two asks so far ([`crate::budget::STEP`]).
    pub fn widest_step(&self) -> u64 {
        self.dpb.meter.widest()
    }

    /// Bytes of pictures, output frames and the unit read last held now, and of the frames the waiting pictures will go out as: an end of
    /// sequence or a flush makes them all at once, and has nobody to refuse to (SR10761).
    pub fn held_bytes(&self) -> u64 {
        self.dpb.bytes() + self.cur.as_ref().map_or(0, |c| limits::picture(&c.pic)) + self.out.bytes() + self.rbsp_bytes + self.counts.bytes() + (self.points.capacity() * core::mem::size_of::<Point>()) as u64
    }

    /// Why a picture was dropped at its end (past the budget), or a frame for want of a place in the list, once. [`Self::decode_nal`] and [`Self::decode_sample`] answer it
    /// themselves; after [`Self::end_access_unit`] or [`Self::flush`] ask here.
    pub fn take_lost(&mut self) -> Option<Error> {
        let out = self.out.take_lost().map(Error::Refused);
        self.lost.take().or(out)
    }

    /// How many pictures were lost so far: refused, torn, or in need of a lost one, but for those whose header says they are not to be shown (SR10968).
    /// [`Self::reset`] does not set it back.
    ///
    /// SR10875, the one rule for a film with a lost picture: it goes on. The lost one is neither shown nor referred to; every later picture whose
    /// reference picture set needs one that is not there is lost with it, and its call answers so, also where nobody saw the first one go (a sample
    /// that is not in the file, SR10879); one lost before its header was read takes all that was held as references with it; the first that needs none of them is decoded
    /// and shown, an IDR or BLA one at the latest, or a CRA one with those of its leading pictures that need none. So an error of the kinds
    /// [`Error::Invalid`] and [`Error::Truncated`] costs pictures and never the film, however many they are: a player holds the last picture and feeds
    /// the next. What is held meanwhile is the picture buffer, 16 pictures at most (A.4.2), and each call has its own [`Budget::max_work`].
    pub fn lost_pictures(&self) -> u64 {
        self.lost_all
    }

    /// How many pictures could not be shown because the film was entered in the middle of a refresh (D.3.8): those before the one its recovery point names.
    /// Nothing in the film is damaged, so none of them is lost. [`Self::reset`] does not set it back.
    pub fn lead_in_pictures(&self) -> u64 {
        self.lead_in
    }

    /// No refresh is under way or over, and nothing is shown before what comes.
    fn no_points(&mut self) {
        (self.points, self.over, self.entry) = (VecDeque::new(), None, None);
    }

    /// A picture is lost: the one under decoding if none is left there, or one of NAL unit type `ty` (`None`: not known) that did not begin.
    fn lose(&mut self, ty: Option<u8>) {
        self.recovery = None;
        let begun = if self.cur.is_none() { self.begun.take() } else { None };
        self.dropped = true;
        if begun.is_none() && self.skip_rasl && matches!(ty, Some(8 | 9)) {
            return; // whole or not, it was not to be shown
        }
        self.fresh = false;
        let n = 1 + u64::from(core::mem::take(&mut self.key.missing));
        self.lost_all += n - u64::from(matches!(begun, Some((_, false))));
        match begun {
            Some((poc, true)) => self.dpb.store_lost(poc, self.bump.0, self.bump.1, &mut self.out),
            Some(_) => {}
            None => {
                // the order count of none goes by one of these types, and none is an entry (8.3.1; SR10968)
                if !matches!(ty, Some(0 | 2 | 4 | 6..=9)) {
                    (self.cut, self.key.owed) = (true, None); // this one may be the one that is owed, and nothing is left to let go of
                }
                self.skip_rasl &= ty.is_some_and(|t| t != CRA_NUT); // a lost CRA's leading pictures are not the last one's: they are lost, and counted
            }
        }
    }

    /// A unit of the call that is not looked into any more: the picture it begins is lost.
    fn pass_over(&mut self, u: &[u8]) {
        if let Some((ty, first)) = slice_of(u) {
            self.holds = Holds::Slice;
            if first {
                self.lose(Some(ty));
            }
        }
    }

    fn settle(&self) {
        self.dpb.meter.release_to(self.held_bytes());
    }

    /// HEVCREXT (SR334): a consumer that can only display 4:2:0 at one bit depth asks for 4:2:2 / 4:4:4 streams and unequal
    /// luma / chroma depths to be refused by name at SPS activation, so its player keeps the labelled stand-in. COLOURONE422
    /// (SR359): gneiss_pal's `to_frame` carries every format and both depths, so no in-tree consumer sets it (tests/rext.rs pins it).
    /// Kept across [`Decoder::reset`].
    pub fn set_chroma_420_only(&mut self, on: bool) {
        self.chroma_420_only = on;
    }

    /// Whether a reference that is not there is made up from the nearest picture held (8.3.3.2, SR700), and what needs it shown over it. Off, the
    /// default: what needs it is lost (SR10879), at an entry picture too (SR10968). No product road turns it on, so none reaches the concealment: the
    /// rule of the held picture took its place. It is kept for its tests. Kept across [`Decoder::reset`].
    pub fn set_conceal(&mut self, on: bool) {
        self.dpb.conceal = on;
    }

    /// Forget every picture (after a seek); parameter sets and the hvcC configuration stay.
    pub fn reset(&mut self) {
        self.cur = None;
        self.whole = false;
        self.dpb.clear();
        self.lists_log.clear();
        self.hashes.clear();
        self.out.clear();
        self.first_picture = true;
        self.skip_rasl = false;
        self.prev_tid0_poc = 0;
        self.lost = None;
        (self.begun, self.dropped, self.cut, self.holds) = (None, false, false, Holds::NoPicture);
        self.no_points();
        (self.recovery, self.fresh) = (None, true);
        self.counts.clear();
        let k = self.key;
        self.lost_all += u64::from(k.missing);
        self.key = Key { keys: k.keys, every: k.every, mixed: k.mixed, ..Key::default() };
        self.settle();
    }

    /// Read an HEVCDecoderConfigurationRecord (MP4 `hvcC`, Matroska CodecPrivate): its parameter sets (and SEI) and
    /// the NAL length size of the samples that follow.
    pub fn configure_hvcc(&mut self, hvcc: &[u8]) -> Result<()> {
        let c = nal::parse_hvcc(hvcc)?;
        if c.nal_length_size == 3 {
            return Err(Error::Invalid("hvcC lengthSizeMinusOne is 2"));
        }
        self.nal_length_size = c.nal_length_size;
        self.dpb.meter.begin(self.held_bytes())?;
        for u in c.units() {
            self.unit(u)?;
        }
        Ok(())
    }

    /// The tag frames decoded from the next access unit carry (a presentation time).
    pub fn set_tag(&mut self, tag: i64) {
        self.tag = tag;
    }

    /// Whether the container marks the next access unit as an entry one (a sync sample, a key frame), on either road into the decoder. A marked one
    /// that has no slice had an entry picture that is gone: no picture behind it may find an old one under its reference's order count (SR10967).
    ///
    /// Without a mark the next picture's order count tells, if the older group had it ([`Counts`]; 8.3.1). The limit: where it had not, what is left is a
    /// whole stream of its own, so an older picture is shown in that place, uncounted. A film has this where an IDR picture alone in its group, not in the
    /// file, stands before a CRA picture whose leading ones take it. To tell, a decoder would need the samples' times: a hole where one is missing.
    /// And while a file has marked every picture so far, an empty marked sample behind an entry one may be a dropped one: with an IDR or BLA picture
    /// that is marked next, or with nothing, it is not counted, though no older picture can answer there; with a marked picture that is no entry one the
    /// file is one that marks all. Any other picture behind such a sample has the older ones let go of, and the missing one counted: so also a marked
    /// CRA picture, though the sample may be a dropped one and nothing missing, up to the first marked picture that is no entry one.
    /// Where a file marks pictures that are no entry ones and leaves others without a mark, an empty marked sample is a missing one only if the next picture
    /// has the references of one right behind an IDR picture; with any other the stream itself tells. Up to the first such mark it is a missing one.
    /// A marked sample of parameter sets alone before a marked picture is taken for that one's own. If its own picture is missing just there, and the next
    /// leaves older ones in place, an older picture may be shown there, uncounted: a sound file has the same bytes, so the stream cannot tell.
    pub fn set_key(&mut self, on: bool) {
        self.key.marked = on;
    }

    /// Decode an Annex B byte stream chunk (whole NAL units with start codes). It ends at the first unit that fails, and the units after that are not
    /// read: a picture they may have had slices of is dropped if it is not whole, and the error is the word of it (SR10871). A picture lost at its end
    /// is an earlier one's matter: it is told when the chunk is read.
    pub fn decode_annexb(&mut self, data: &[u8]) -> Result<()> {
        let begun = self.dpb.meter.begin(self.held_bytes());
        let units = if begun.is_ok() { nal::annexb_units(data) } else { Vec::new() };
        let stray = nal::annexb_stray(data) || (begun.is_err() && !data.is_empty());
        let before = core::mem::replace(&mut self.holds, if stray { Holds::Junk } else { Holds::NoPicture });
        begun?;
        let mut lost = None;
        for (i, u) in units.iter().enumerate() {
            let r = self.nal(u);
            if r.is_err() {
                if i + 1 < units.len() && !self.whole && self.cur.as_ref().is_some_and(|c| !c.is_whole()) {
                    self.cur = None;
                    self.lose(None);
                }
                units[i + 1..].iter().for_each(|u| self.pass_over(u));
                if self.holds != Holds::Slice {
                    self.lose(None); // whatever these units were, none can be read as a picture's
                    self.holds = Holds::Slice;
                }
            }
            self.settle();
            let l = self.take_lost();
            if let Err(e) = r {
                return first(lost, Some(e));
            }
            // A picture lost for want of work, or because the caller stopped, does not end the chunk here: the meter does. It refuses whatever is asked
            // after that until the next call, so the next unit is refused before it is read, and that ends it.
            lost = first(lost, l).err();
        }
        self.holds = self.holds.max(before);
        first(lost, None)
    }

    /// Decode one length-prefixed sample (one access unit, ISO/IEC 14496-15) and finish its picture.
    pub fn decode_sample(&mut self, data: &[u8]) -> Result<()> {
        self.dpb.meter.begin(self.held_bytes())?;
        // every length is right before the first unit is decoded
        let asked = self.dpb.meter.prepay(data.len(), limits::PREFIX).map_err(Error::from);
        (self.key.sets, self.key.entry) = (false, false); // those of a configuration record are no sample's
        let (mut told, mut ty) = (0, None);
        let each = |u: &[u8]| {
            told += self.nal_length_size + u.len();
            ty = ty.or(slice_of(u));
        };
        if let Err(e) = asked.and_then(|()| Ok(nal::each_length_prefixed(data, self.nal_length_size, each)?)) {
            (self.key.marked, self.key.sets, self.key.entry) = (false, false, false);
            let ty = ty.or_else(|| slice_of(data.get(told + self.nal_length_size..)?)).filter(|t| matches!(t.0, 8 | 9));
            if ty.is_some() && self.skip_rasl {
                return Ok(()); // cut short, but it was not to be shown
            }
            self.lose(None);
            self.dropped = false;
            return Err(e);
        }
        // a length of 0 is no unit: a sample of zeros is made of them, and so is what a damaged file has where the slices were
        self.holds = if told == data.len() { Holds::NoPicture } else { Holds::Junk };
        let (mut first_err, mut over) = (None, false);
        nal::each_length_prefixed(data, self.nal_length_size, |u| {
            if over {
                return self.pass_over(u);
            }
            if let Err(e) = self.unit(u) {
                // a unit past the work, or that the caller stopped, is the last one looked at
                if matches!(e.refusal(), Some(Refused::Work | Refused::Stopped)) {
                    first_err = Some(e);
                    over = true;
                } else {
                    first_err.get_or_insert(e);
                }
            }
        })?;
        self.end_access_unit();
        let lost = self.take_lost(); // told now or not at all: it is not the next sample's (SR10761)
        first(first_err, lost)
    }

    /// The current access unit is complete: finish its picture. One that has bytes but no slice is a lost picture (SR10879), for the film has a time for
    /// it, unless it is made of nothing but well-formed units of the other kinds: such a one, and one of no bytes at all, which MP4 allows, shows
    /// nothing, loses nothing, and leaves the references as they are (SR10967). Was a picture meant to be there, what needs it says so. Only an entry
    /// picture takes the references with it: where the container marks one ([`Self::set_key`]) and there is none, it is lost; but parameter sets alone may
    /// stand before it in a sample of their own, so there the next picture tells. Without a mark nothing does.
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
                self.lose(None);
                self.lost.get_or_insert(Error::Invalid("an access unit without a picture"));
            }
        }
        self.dropped = false;
        self.settle();
    }

    /// End of stream: finish the current picture and output every frame still held, in output order. A whole picture that waits for work
    /// ([`Self::decode_nal`] answered `Refused::Work`) is finished if the caller gave a new budget first ([`Self::set_budget`]); if not it is lost,
    /// and [`Self::take_lost`] says so: after this it could only come out late (SR10781).
    pub fn flush(&mut self) {
        self.finish_picture();
        if core::mem::take(&mut self.whole) {
            self.cur = None;
            self.lost = Some(Error::Refused(Refused::Work));
            self.lose(None);
        }
        self.lost_all += u64::from(core::mem::take(&mut self.key.missing));
        self.bump_all();
        self.settle();
    }

    /// The next frame in output order, if one is ready.
    pub fn next_frame(&mut self) -> Option<Frame> {
        let f = self.out.pop();
        self.settle();
        f
    }

    /// Every frame ready for output, in output order.
    pub fn take_frames(&mut self) -> Vec<Frame> {
        let v = self.out.take();
        self.settle();
        v
    }

    /// The active SPS of the picture under decoding, or the stored SPS `id`.
    pub fn sps(&self, id: usize) -> Option<&Sps> {
        self.sps.get(id).and_then(|s| s.as_ref())
    }

    pub fn pps(&self, id: usize) -> Option<&Pps> {
        self.pps.get(id).and_then(|s| s.as_ref())
    }

    pub fn vps(&self, id: usize) -> Option<&Vps> {
        self.vps.get(id).and_then(|s| s.as_ref())
    }

    /// RefPicList0 / RefPicList1 (8.3.4) of every independent P / B slice of the latest picture started, in decoding
    /// order (empty for an I picture): the debug view of the reference lists.
    pub fn slice_ref_lists(&self) -> &[[RefList; 2]] {
        &self.lists_log
    }

    /// HEVCCONF (SR321): the decoded picture hash verdicts (D.3.19) of the pictures finished since the last call, in
    /// decoding order, as (PicOrderCntVal, verdict); a picture without a hash SEI has no entry.
    pub fn take_hash_checks(&mut self) -> Vec<(i32, HashCheck)> {
        core::mem::take(&mut self.hashes)
    }

    /// HEVCSCCTAIL (SR365, HEVCREXT-SCC-LEVELS): when on, every picture's SPS / PPS is checked against the level its
    /// profile_tier_level signals ([`crate::level::check_level`], A.4) and a picture above it is refused by name. Off by
    /// default (streams in the wild violate their levels); the conformance walker turns it on. Kept across
    /// [`Decoder::reset`].
    pub fn set_strict_levels(&mut self, on: bool) {
        self.strict_levels = on;
    }

    /// Decode one NAL unit (two header bytes first, no start code or length prefix).
    pub fn decode_nal(&mut self, data: &[u8]) -> Result<()> {
        self.dpb.meter.begin(self.held_bytes())?;
        self.unit(data)
    }

    /// One unit of the call going on.
    fn unit(&mut self, data: &[u8]) -> Result<()> {
        let r = self.nal(data);
        self.settle();
        match self.take_lost() {
            Some(e) => r.and(Err(e)),
            None => r,
        }
    }

    fn nal(&mut self, data: &[u8]) -> Result<()> {
        if self.whole {
            self.finish_picture();
        }
        let r = self.nal_within(data);
        // A picture one of whose slices was refused is dropped: what follows would be decoded over a hole (SR10775). One that was refused before
        // it began ends the picture before it, which is whole; where the call's work is out there is none left for its filters, and it is kept
        // until there is (SR10777).
        if let (Err(Error::Refused(_)), Ok(NalHeader { nal_type: 0..=9 | 16..=21, layer_id: 0, .. })) = (&r, nal::parse_header(data)) {
            if self.unread && data.get(2).is_some_and(|b| b & 0x80 != 0) {
                self.whole = true;
                self.finish_picture();
            } else {
                self.cur = None;
            }
        }
        if !self.whole {
            self.tear(&r);
        }
        if let Some((ty, first)) = slice_of(data) {
            self.holds = Holds::Slice;
            self.key.entry |= ty >= 16;
            if r.is_err() && (first || (self.cur.is_none() && !self.dropped)) {
                self.lose(Some(ty));
            } else if first {
                self.dropped = false;
            }
        } else {
            if data.first().is_some_and(|b| b >> 1 & 63 == AUD_NUT) {
                self.dropped = false;
            }
            match nal::parse_header(data) {
                Ok(h) if r.is_ok() && (h.nal_type >= VPS_NUT || h.layer_id > 0) => self.key.sets |= h.layer_id == 0 && h.nal_type <= PPS_NUT,
                _ => self.holds = self.holds.max(Holds::Junk),
            }
        }
        r
    }

    fn nal_within(&mut self, data: &[u8]) -> Result<()> {
        self.unread = true;
        self.dpb.film.fed(data.len());
        self.dpb.film.spend(limits::UNIT_SAMPLES)?;
        if data.is_empty() {
            return Ok(());
        }
        self.dpb.meter.prepay(data.len(), limits::IN)?; // read all through the slices, each coding tree block a step
        let h = nal::parse_header(data)?;
        if h.layer_id > 0 {
            return Ok(());
        }
        let mut rbsp = core::mem::take(&mut self.rbsp);
        if (rbsp.capacity() as u64) < data.len() as u64 {
            let room = data.len().max(2 * rbsp.capacity());
            self.dpb.meter.give_back(core::mem::take(&mut rbsp));
            self.rbsp_bytes = 0;
            rbsp = self.dpb.meter.room(room)?;
            self.rbsp_bytes = rbsp.capacity() as u64;
        }
        nal::unescape(&data[2..], &mut rbsp);
        self.unread = false;
        let r = self.decode_rbsp(&h, &rbsp);
        self.rbsp = rbsp;
        r
    }

    fn decode_rbsp(&mut self, h: &NalHeader, rbsp: &[u8]) -> Result<()> {
        if matches!(h.nal_type, VPS_NUT | SPS_NUT | PPS_NUT) {
            self.dpb.meter.charge(1, limits::SET)?;
        }
        match h.nal_type {
            0..=9 | 16..=21 => self.decode_slice(h, rbsp),
            VPS_NUT => {
                let v = self.ends_before(parse_vps(rbsp))?;
                let id = v.id as usize;
                self.vps[id] = Some(v);
                Ok(())
            }
            SPS_NUT => {
                let s = self.ends_before(parse_sps(rbsp))?;
                let id = s.id as usize;
                self.sps[id] = Some(s);
                Ok(())
            }
            PPS_NUT => {
                let p = parse_pps(rbsp)?;
                let id = p.id as usize;
                self.pps[id] = Some(p);
                Ok(())
            }
            AUD_NUT => {
                self.finish_picture();
                Ok(())
            }
            EOS_NUT | EOB_NUT => {
                self.finish_picture();
                self.bump_all();
                self.first_picture = true;
                Ok(())
            }
            // HEVCCONF (SR321): the decoded picture hash of the picture under decoding; SEI is non-normative, so a
            // malformed message is dropped, never an error. HEVCSCCTAIL (SR365, HEVCREXT-MONOHASH): D.2.19 carries one
            // component at chroma_format_idc 0, three otherwise.
            SUFFIX_SEI_NUT => {
                if let Some(cur) = self.cur.as_mut() {
                    if let Ok(Some(h)) = sei::picture_hash_n(rbsp, if cur.sps.chroma_format_idc == 0 { 1 } else { 3 }) {
                        cur.hash = Some(h);
                    }
                }
                Ok(())
            }
            // D.3.8; a message that cannot be read says nothing
            PREFIX_SEI_NUT => {
                if let Ok(Some(n)) = sei::recovery_point(rbsp) {
                    self.finish_picture();
                    self.recovery = Some(n);
                }
                Ok(())
            }
            // Filler data, reserved and unspecified types.
            _ => Ok(()),
        }
    }

    /// `r` is a unit's answer while a picture is under decoding: the first that failed is kept.
    fn tear<T>(&mut self, r: &Result<T>) {
        if let (Err(e), Some(cur)) = (r, self.cur.as_mut()) {
            cur.torn.get_or_insert_with(|| e.clone()); // bounded: an `Error` holds no buffer
        }
    }

    /// A parameter set that ends the picture before it (7.4.2.4.4), read or not: a broken one may stand among the picture's slices.
    fn ends_before<T>(&mut self, set: Result<T>) -> Result<T> {
        self.tear(&set);
        self.finish_picture();
        set
    }

    fn decode_slice(&mut self, nal: &NalHeader, rbsp: &[u8]) -> Result<()> {
        let first = rbsp.first().is_some_and(|b| b & 0x80 != 0);
        if first {
            self.finish_picture();
            self.key.entry |= nal.is_irap() || self.recovery.is_some();
            // whether it `begins` is known where its header is read
            if !(self.key.every && self.key.mixed) && self.key.gone(nal.is_idr() || nal.is_bla(), self.first_picture, false) {
                (self.cut, self.skip_rasl) = (true, false);
                self.key.missing += 1;
            }
        }
        if nal.is_rasl() && self.skip_rasl {
            return Ok(());
        }
        if rbsp.is_empty() {
            return Err(Error::Truncated);
        }
        self.dpb.meter.charge(1, limits::SLICE)?;
        let pps_id = peek_pps_id(rbsp, nal)? as usize;
        if first {
            let pps = self.pps.get(pps_id).cloned().flatten().ok_or(Error::Invalid("slice references a missing PPS"))?;
            let sps = self.sps.get(pps.sps_id as usize).cloned().flatten().ok_or(Error::Invalid("PPS references a missing SPS"))?;
            let sh = parse_slice_header(rbsp, nal, &sps, &pps, None)?;
            let poc = self.picture_order(nal, &sh, &sps)?;
            if self.strict_levels {
                crate::level::check_level(&sps, &pps)?;
            }
            check_supported(&sps, &pps)?;
            self.shown_sps = sps.id as usize;
            if self.chroma_420_only && sps.chroma_format_idc > 1 {
                return Err(Error::Unsupported("chroma 4:2:2 / 4:4:4 not displayable yet (COLOURONE-422)"));
            }
            // HEVCREXTTOOLS (SR345): monochrome passes (gneiss_pal's to_frame fills its grey chroma); BitDepthC is unused.
            if self.chroma_420_only && sps.chroma_format_idc == 1 && sps.bit_depth_luma != sps.bit_depth_chroma {
                return Err(Error::Unsupported("luma and chroma bit depths differ (COLOURONE-422)"));
            }
            self.start_picture(nal, &sh, sps, pps, poc)?;
            return self.decode_segment(sh, rbsp);
        }
        let Some(cur) = self.cur.as_ref() else {
            return Err(Error::Invalid("slice segment without its picture's first segment"));
        };
        if pps_id != cur.pps.id as usize {
            self.cur = None;
            return Err(Error::Invalid("slice segments of one picture name different PPSs"));
        }
        let sh = match parse_slice_header(rbsp, nal, &cur.sps, &cur.pps, cur.indep.as_ref()).and_then(|sh| cur.takes(nal, &sh).map(|()| sh)) {
            Ok(s) => s,
            Err(e) => {
                self.cur = None;
                return Err(e);
            }
        };
        self.decode_segment(sh, rbsp)
    }

    /// 8.3.1 PicOrderCntVal, NoRaslOutputFlag and the prevTid0Pic bookkeeping of the picture starting with `sh`.
    fn picture_order(&mut self, nal: &NalHeader, sh: &SliceHeader, sps: &Sps) -> Result<i32> {
        let irap = nal.is_irap();
        let no_rasl = irap && (nal.is_idr() || nal.is_bla() || self.first_picture || nal.nal_type != CRA_NUT);
        if irap {
            self.skip_rasl = no_rasl;
        }
        let max = 1i32 << sps.log2_max_poc_lsb;
        let lsb = sh.pic_order_cnt_lsb as i32;
        let msb = if irap && no_rasl {
            0
        } else {
            let prev_lsb = self.prev_tid0_poc & (max - 1);
            let prev_msb = self.prev_tid0_poc - prev_lsb;
            if lsb < prev_lsb && prev_lsb - lsb >= max / 2 {
                prev_msb + max
            } else if lsb > prev_lsb && lsb - prev_lsb > max / 2 {
                prev_msb - max
            } else {
                prev_msb
            }
        };
        let poc = msb + lsb;
        if (poc as i64).abs() > MAX_POC {
            return Err(Error::Invalid("PicOrderCntVal past 2^29")); // prevTid0Pic stays, so the sums above never pass 2^31
        }
        if nal.temporal_id == 0 && !nal.is_rasl() && !nal.is_radl() && !nal.is_slnr() {
            self.prev_tid0_poc = poc;
        }
        if irap && no_rasl && !self.first_picture {
            // C.5.2.2: an IRAP with NoRaslOutputFlag 1 that is not the first picture empties the DPB — by output when
            // NoOutputOfPriorPicsFlag is 0, by discarding otherwise (a CRA infers 1).
            if nal.nal_type != CRA_NUT && !sh.no_output_of_prior_pics_flag {
                self.bump_all();
            }
            self.dpb.clear();
        }
        self.first_picture = false;
        Ok(poc)
    }

    fn start_picture(&mut self, nal: &NalHeader, sh: &SliceHeader, sps: Sps, pps: Pps, poc: i32) -> Result<()> {
        let recovery = self.recovery.take();
        let chroma = sps.chroma_format().ok_or(Error::Unsupported("separate colour planes (HEVCREXT)"))?;
        let size = sps.width as u64 * sps.height as u64;
        if size > limits::MAX_PICTURE {
            return Err(Error::Refused(Refused::Output));
        }
        self.dpb.meter.output(size)?;
        let n = limits::samples(size, chroma);
        self.settle();
        // This picture with its scans, and beside it the copy SAO reads and the frame going out: before the first is made.
        let need = limits::made(&sps, chroma) + limits::beside(n, sps.bit_depth_luma.max(sps.bit_depth_chroma) > 8) + self.out.growth(self.dpb.waiting() + 1);
        self.dpb.meter.hold_total(self.held_bytes() + need)?;
        limits::live(&self.dpb.meter, need)?;
        self.dpb.film.spend(size * (limits::PASSES + self.dpb.forward.len() as u64))?;
        self.dpb.meter.prepay(n as usize, limits::MADE)?;
        let geo = Geometry::new(&sps, &pps)?;
        let mut pic = Picture::with_chroma(sps.width as usize, sps.height as usize, &geo, chroma);
        pic.poc = poc;
        pic.tag = self.tag;
        pic.full_range = sps.vui.as_ref().is_some_and(|v| v.video_full_range_flag);
        pic.bit_depth = sps.bit_depth_luma;
        pic.bit_depth_c = sps.bit_depth_chroma;
        pic.output = sh.pic_output_flag && !(nal.is_rasl() && self.skip_rasl);
        // 7.4.3.2.1: the offsets are in chroma samples (SubWidthC, SubHeightC).
        let [l, r, t, b] = sps.conf_win;
        let (sub_w, sub_h) = chroma.sub();
        let (x0, y0) = (sub_w * l as usize, sub_h * t as usize);
        let cw = sub_w * (l as usize + r as usize);
        let chh = sub_h * (t as usize + b as usize);
        if cw >= pic.width || chh >= pic.height {
            return Err(Error::Invalid("conformance window empty"));
        }
        pic.crop = (x0, y0, pic.width - cw, pic.height - chh);
        let o = sps.highest_ordering();
        let latency = if o.max_latency_increase_plus1 != 0 { o.max_num_reorder_pics.saturating_add(o.max_latency_increase_plus1 - 1) } else { 0 };
        self.bump = (o.max_num_reorder_pics.min(MAX_DPB), latency, o.max_dec_pic_buffering_minus1.min(MAX_DPB) + 1);
        self.begun = Some((poc, pic.output));
        let anew = nal.is_irap() && self.skip_rasl;
        // 8.3.1: no two pictures of a sequence have one order count, so an IRAP picture between is lost
        let mut cut = core::mem::take(&mut self.cut);
        let mut named = sh.rps(&sps).into_iter().flat_map(|r| r.delta_poc_s0.iter().chain(&r.delta_poc_s1)).peekable();
        let begins = !anew && named.peek().is_some() && named.all(|d| poc + d == 0);
        if self.key.gone(anew, false, begins) {
            cut = true;
            self.key.missing += 1;
        }
        if anew || cut {
            self.counts.clear();
        }
        if (self.counts.had(poc) || cut) && !anew {
            self.bump_all();
            self.dpb.clear();
            self.no_points();
            self.counts.clear();
        }
        if anew {
            self.no_points();
        } else if let Some(n) = recovery.filter(|n| (1..1 << (sps.log2_max_poc_lsb - 1)).contains(n)) {
            let mut p = Point { names: poc + n, since: poc, entry: self.fresh && self.points.is_empty() };
            while let Some(old) = self.points.pop_back_if(|old| old.names >= p.names) {
                p.entry |= old.entry;
            }
            // of those that name a picture before this one the last is enough too
            while self.points.get(1).is_some_and(|next| next.names <= poc) {
                let old = self.points.pop_front().is_some_and(|old| old.entry);
                self.points[0].entry |= old;
            }
            self.points.push_back(p); // bounded: `names` grows from one to the next, and less than half of MaxPicOrderCntLsb (65536) past this picture
        }
        // 7.4.2.4.2: another SPS may be activated only where the DPB is emptied. A stream that changes its size, format or depth
        // elsewhere refers to pictures that cannot stand for its own: they are shown, and none is kept (SR2080).
        if self.dpb.pics.iter().any(|d| !d.pic.same_shape(&pic)) {
            self.bump_all();
            self.dpb.clear();
        }
        // 8.3.2 (an IRAP with NoRaslOutputFlag 1 marks every picture unused), then C.5.2.2: make room in the DPB.
        // Each picture that stands in for a lost reference is asked for where it is made (SR10757).
        self.dpb.beside = self.held_bytes() - self.dpb.bytes() + need;
        let settled = self.over.as_ref().is_some_and(|p| poc >= p.names);
        let going = settled || !self.points.is_empty() || self.entry.is_some_and(|(from, _)| poc < from);
        let over = Over { going, ..Over::default() };
        let rps = self.dpb.apply_rps(sh, &sps, &geo, poc, nal.is_irap() && self.skip_rasl, going)?.with_curr(pps.scc.curr_pic_ref_enabled_flag, poc);
        let (reorder, latency, max_dec) = self.bump;
        // HEVCSCCTAIL (SR365, HEVCREXT-SCC-DPB; SPEC-CHECK): C.5.2.2 with a slot more for the current picture where it is held in two
        // versions; where no loop filter may be on the one it has is both (SR10780).
        self.dpb.make_room(reorder, latency, max_dec.saturating_sub(pps.two_versions(&sps) as u32), &mut self.out);
        self.lists_log.clear();
        self.cur = Some(CurPic { pic, sps, pps, geo, store: Storage::default(), nal: *nal, last_ts: 0, indep: None, rps, lists: Default::default(), over, settled, hash: None, torn: None });
        Ok(())
    }

    fn decode_segment(&mut self, sh: SliceHeader, rbsp: &[u8]) -> Result<()> {
        let held = self.held_bytes();
        let Some(cur) = self.cur.as_mut() else {
            return Err(Error::Invalid("no picture"));
        };
        let n = limits::samples((cur.pic.width * cur.pic.height) as u64, cur.pic.chroma);
        if let Err(e) = self.dpb.meter.hold_total(held + limits::beside(n, cur.pic.deep()) + limits::SLICE_BYTES) {
            self.cur = None; // its later slices are the picture's no more (SR2080)
            return Err(Error::Refused(e));
        }
        cur.last_ts = cur.geo.rs_to_ts[sh.segment_address as usize];
        let (slice_idx, addr_rs) = if sh.dependent_slice_segment_flag {
            if cur.pic.slices.is_empty() {
                self.cur = None;
                return Err(Error::Invalid("dependent slice segment first"));
            }
            let i = cur.pic.slices.len() - 1;
            (i as u32, cur.pic.slices[i].addr_rs)
        } else {
            crate::dpb::keep_weights(&mut cur.pic, &sh, &cur.sps); cur.pic.slices.push(SliceInfo {
                addr_rs: sh.segment_address,
                deblocking_disabled: sh.deblocking_filter_disabled_flag,
                beta_offset_div2: sh.beta_offset_div2,
                tc_offset_div2: sh.tc_offset_div2,
                loop_filter_across_slices: sh.loop_filter_across_slices_enabled_flag,
                sao_luma: sh.sao_luma_flag,
                sao_chroma: sh.sao_chroma_flag,
            });
            ((cur.pic.slices.len() - 1) as u32, sh.segment_address)
        };
        if !sh.dependent_slice_segment_flag && sh.slice_type != SliceType::I {
            match self.dpb.ref_lists(&cur.rps, &sh) {
                Ok(l) => {
                    self.lists_log.push(l.clone());
                    cur.lists = l;
                }
                Err(e) => {
                    self.cur = None;
                    return Err(e);
                }
            }
        }
        let ctb = 1u64 << (2 * cur.sps.log2_ctb);
        let (r, ctbs) = {
            let poc = cur.pic.poc;
            let inter = if sh.slice_type != SliceType::I { Some(InterCtx::new(&cur.lists, &self.dpb, poc, &sh, &cur.over)) } else { None };
            let mut d = SliceDecoder::new(&self.dpb.meter, &cur.sps, &cur.pps, &cur.geo, &sh, &mut cur.pic, &mut cur.store, rbsp, slice_idx, addr_rs, inter);
            d.ctbs_left = self.dpb.film.left() / ctb;
            (d.decode(), d.ctbs_done)
        };
        let r = r.and(self.dpb.film.spend(ctbs * ctb).map_err(Error::from));
        if let Err(e) = r {
            self.cur = None;
            return Err(e);
        }
        if !sh.dependent_slice_segment_flag {
            cur.indep = Some(sh);
        }
        Ok(())
    }

    /// The picture's own filters, and what its end costs: the frame going out, its hash, the lost pictures it stands in for.
    fn filter(&self, cur: &mut CurPic) -> Result<()> {
        let n = limits::samples((cur.pic.width * cur.pic.height) as u64, cur.pic.chroma) as usize;
        self.dpb.meter.prepay(n, limits::SHOW + if cur.hash.is_some() { limits::HASH } else { 0 } + self.dpb.forward.len() as u64 * limits::SAMPLE)?;
        deblock_within(&self.dpb.meter, &mut cur.pic, &cur.geo, &cur.sps, &cur.pps)?;
        sao_within(&self.dpb.meter, &mut cur.pic, &cur.geo, &cur.sps, &cur.pps)
    }

    /// The picture under decoding has its last slice: it is filtered and stored. One rule for every road here: a picture that has not all its blocks is
    /// dropped and counted lost, whatever the cause (a slice that never came, an address that skips some, a parameter set among its slices): it would be
    /// shown, and referred to, with a hole. What needs it is lost too (SR10875). One that has them all is kept, whatever came between
    /// its slices (SR10871, SR10872).
    fn finish_picture(&mut self) {
        if let Some(c) = self.cur.take_if(|c| !c.is_whole()) {
            self.whole = false;
            if c.torn != Some(ABSENT) {
                self.counts.add(c.pic.poc, c.sps.log2_max_poc_lsb);
            }
            self.lost = Some(c.torn.unwrap_or(Error::Invalid(HOLE)));
            self.lose(None);
            return;
        }
        if self.whole && self.cur.is_some() && self.dpb.meter.prepay(0, 0) == Err(Refused::Work) {
            return;
        }
        self.whole = false;
        let Some(mut cur) = self.cur.take() else { return };
        if let Err(e) = self.filter(&mut cur) {
            self.counts.add(cur.pic.poc, cur.sps.log2_max_poc_lsb);
            self.lost = Some(e);
            self.lose(None);
            return;
        }
        match self.judge(&cur) {
            End::Shown => {}
            end => {
                // it keeps its place among the references, for a refresh is made over it
                match end {
                    End::Passed { led } => {
                        self.lead_in += u64::from(led);
                        self.begun = None;
                    }
                    _ => {
                        self.lost = Some(ABSENT);
                        self.lose(None);
                    }
                }
                (cur.pic.lost, cur.pic.output) = (true, false);
                self.dpb.store(cur.pic, self.bump.0, self.bump.1, &mut self.out);
                return;
            }
        }
        self.counts.add(cur.pic.poc, cur.sps.log2_max_poc_lsb);
        // HEVCCONF (SR321): D.3.19 over the filtered, uncropped sample arrays.
        if let Some(h) = &cur.hash {
            self.hashes.push((cur.pic.poc, sei::check(&cur.pic.planes, cur.pic.bit_depth, cur.pic.bit_depth_c, h)));
        }
        // C.5.2.3: every picture is stored (a reference even when not output), then bumped as the DPB requires.
        let (reorder, latency, _) = self.bump;
        self.begun = None;
        self.dpb.store(cur.pic, reorder, latency, &mut self.out); self.dpb.conceal_forward();
    }

    /// What the refreshes say of the picture `cur`, whose own blocks are all there.
    fn judge(&mut self, cur: &CurPic) -> End {
        let poc = cur.pic.poc;
        let reached = |p: &mut Point| p.names <= poc;
        if cur.over.took.get() {
            if let Some((_, led)) = self.entry.filter(|&(from, _)| poc < from) {
                return End::Passed { led };
            }
            let gone = cur.over.gone.get();
            // what was never there is lost in a refresh that began before it, and behind any that is over
            if let Some(g) = gone {
                while self.points.pop_front_if(|p| p.since <= g).is_some() {}
                self.over.take_if(|p| cur.settled || p.since <= g);
                while self.points.pop_front_if(reached).is_some() {}
            }
            if gone.is_some() || !(cur.settled || self.points.front_mut().is_some_and(reached)) {
                return if self.points.front().is_some_and(|p| p.entry) { End::Passed { led: true } } else { End::Lost };
            }
        }
        if core::mem::take(&mut self.fresh) && !cur.nal.is_irap() {
            self.entry = Some((poc, false));
        }
        while let Some(p) = self.points.pop_front_if(reached) {
            if p.entry {
                self.entry = Some((p.names, true));
            }
            self.over.get_or_insert(p);
        }
        End::Shown
    }

    /// C.5.2.4 "bumping" until nothing waits for output.
    fn bump_all(&mut self) {
        self.dpb.bump_all(&mut self.out);
    }
}

/// The type of a slice of the base layer, and whether it is the first of its picture.
fn slice_of(data: &[u8]) -> Option<(u8, bool)> {
    match nal::parse_header(data) {
        Ok(NalHeader { nal_type: t @ (0..=9 | 16..=21), layer_id: 0, .. }) => Some((t, data.get(2).is_some_and(|b| b & 0x80 != 0))),
        _ => None,
    }
}

/// What a call answers of two things that went wrong in it, `a` before `b`: the first, but a refusal for work or a caller who stopped before all, for
/// what follows was not read (SR10872).
fn first(a: Option<Error>, b: Option<Error>) -> Result<()> {
    let ends = |e: &Error| matches!(e.refusal(), Some(Refused::Work | Refused::Stopped));
    match (a, b) {
        (Some(a), Some(b)) => Err(if ends(&b) && !ends(&a) { b } else { a }),
        (a, b) => a.or(b).map_or(Ok(()), Err),
    }
}

impl Decoder {
    /// SR10961: the size a picture is shown at, by the SPS of the latest one begun, else the first there is: known before any picture is.
    pub fn shown_size(&self) -> Option<(u32, u32)> {
        let s = self.cur.as_ref().map(|c| &c.sps).or_else(|| self.sps(self.shown_sps)).or_else(|| self.sps.iter().flatten().next())?;
        let (sub_w, sub_h) = s.chroma_format()?.sub();
        let [l, r, t, b] = s.conf_win.map(u64::from);
        let size = |of: u32, cut: u64| u32::try_from((of as u64).checked_sub(cut)?).ok().filter(|&n| n > 0);
        Some((size(s.width, sub_w as u64 * (l + r))?, size(s.height, sub_h as u64 * (t + b))?)).filter(|&(w, h)| w as u64 * h as u64 <= limits::MAX_PICTURE)
    }

    /// HEVCLEVELLINE (LEDGER SR368, HEVC-LEVEL-LINE): the profile, tier and level ([`crate::ps::Ptl`], A.3) of the SPS of
    /// the picture under decoding, else of the lowest-id stored SPS (an hvcC's, known from [`Decoder::configure_hvcc`]
    /// before any picture); `None` before any SPS.
    pub fn profile_tier_level(&self) -> Option<crate::ps::Ptl> {
        let sps = self.cur.as_ref().map(|c| &c.sps).or_else(|| self.sps.iter().flatten().next())?;
        Some(sps.ptl.names())
    }

    // ---- HEVCINTERCIP (LEDGER SR688): the generated-reference note (named tail block) ----
    /// HEVCINTERCIP (SR688): the PicOrderCntVal of every reference picture generated (8.3.3.2) because the reference
    /// picture set named a picture the DPB did not hold, since the last call, in generation order.
    pub fn take_generated_refs(&mut self) -> Vec<i32> {
        core::mem::take(&mut self.dpb.generated)
    }

    // ---- HEVCERRORCONCEAL (LEDGER SR700): the concealment note (named tail block) ----
    /// HEVCERRORCONCEAL (SR700): the [`crate::dpb::Concealed`] note (generated / source PicOrderCntVal, projected: SR710) of every generated reference picture
    /// concealed from the DPB's nearest held picture since the last call, in generation order (a generated picture
    /// absent here stayed grey: the DPB was empty or the nearest picture did not fit).
    pub fn take_concealed(&mut self) -> Vec<crate::dpb::Concealed> {
        core::mem::take(&mut self.dpb.concealed)
    }
}

#[cfg(test)]
mod hevcbudget_tests {
    use super::*;

    /// SR2080: PicOrderCntVal stops at 2^29, and the sum that reaches it does not wrap.
    #[test]
    fn a_picture_order_past_every_stream_is_refused() {
        let nal = NalHeader { nal_type: 1, layer_id: 0, temporal_id: 0 };
        let sps = Sps { log2_max_poc_lsb: 16, ..Default::default() };
        let mut d = Decoder::new(Budget::for_host_of(16 << 30));
        d.first_picture = false;
        d.prev_tid0_poc = (1 << 29) - 65_536;
        let sh = |lsb| SliceHeader { pic_order_cnt_lsb: lsb, ..Default::default() };
        assert_eq!(d.picture_order(&nal, &sh(32_768), &sps), Ok((1 << 29) - 32_768));
        assert_eq!(d.picture_order(&nal, &sh(0), &sps), Ok(1 << 29));
        assert!(d.picture_order(&nal, &sh(1), &sps).is_err());
        assert!(d.picture_order(&nal, &sh(1), &sps).is_err(), "a refused picture moves nothing");
    }
}
