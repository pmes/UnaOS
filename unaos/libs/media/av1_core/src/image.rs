//! Frame orchestration (§7.4 decode_frame_wrapup for intra frames: deblock → CDEF → loop
//! restoration → output), the `av01` item decode `decode_item_planes` (the container read by demux_core's HEIF
//! reader), and `planes_to_rgba`, which converts the decoded Y'CbCr planes to 8-bit RGBA using the AVIF `colr`/nclx
//! (or sequence header) matrix.

use crate::budget::{Budget, Meter};
use crate::cdf::CdfContext;
use crate::limits;
use crate::decode::{tile_group_range, Dec, FrameState, Plane, ToolStats};
use crate::obu::*;
use crate::refs::{RefFrame, RefStore};
use crate::tables::*;
use crate::{Error, Result};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// Post-filter switches. A conformant decode uses `Filters::default()` (all on); the oracle
/// harness switches them off one by one to show each filter's effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Filters {
    pub deblock: bool,
    pub cdef: bool,
    pub restoration: bool,
    /// §7.18.3 film grain synthesis on the output frames (off = the intermediate frames of §7.18.2).
    pub film_grain: bool,
}
impl Default for Filters {
    fn default() -> Self {
        Filters { deblock: true, cdef: true, restoration: true, film_grain: true }
    }
}

/// Decoded planes of one frame (the spec's OutY / OutU / OutV, §7.18.2).
#[derive(Debug, Clone)]
pub struct Planes {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    pub mono: bool,
    pub ss_x: u32,
    pub ss_y: u32,
    /// Row-major, `width` samples per row (chroma: `(width + ss_x) >> ss_x`).
    pub y: Vec<u16>,
    pub u: Vec<u16>,
    pub v: Vec<u16>,
    pub color_primaries: u8,
    pub transfer_characteristics: u8,
    pub matrix_coefficients: u8,
    pub full_range: bool,
    pub seq: SequenceHeader,
    pub frame: FrameHeader,
    pub stats: ToolStats,
}

impl Planes {
    pub fn chroma_width(&self) -> u32 {
        (self.width + self.ss_x) >> self.ss_x
    }
    pub fn chroma_height(&self) -> u32 {
        (self.height + self.ss_y) >> self.ss_y
    }
}

/// An RGBA image (8 bits per channel, row-major, `w * h * 4` bytes) — the `pixel_core` shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// Decode the first shown frame of an AV1 OBU stream within `budget`. `config_obus` (from `av1C`) supply
/// the sequence header when the stream itself lacks one.
pub fn decode_obus_within(data: &[u8], config_obus: &[u8], filters: Filters, budget: Budget) -> Result<Planes> {
    let mut d = Decoder::with_budget(budget);
    d.filters = filters;
    d.configure(config_obus)?;
    d.first(data)
}

/// The general decoding process (§7.2) over a sequence of OBUs: the sequence header, the
/// reference frame store, and every frame type (key, intra-only, inter, switch,
/// show_existing_frame).
#[derive(Clone)]
pub struct Decoder {
    pub seq: Option<SequenceHeader>,
    pub refs: RefStore,
    pub filters: Filters,
    pub meta: (Option<(u16, u16)>, Option<([[u16; 2]; 3], [u16; 2], u32, u32)>), // AV1INBANDSWITCH (SR373): the last in-band HDR_CLL / HDR_MDCV
    meter: Meter,
}

impl Decoder {
    /// A decoder that never holds more than `budget` nor does more work a call; a frame past it is an [`Error::over_budget`].
    pub fn with_budget(budget: Budget) -> Decoder {
        Decoder { seq: None, refs: RefStore::default(), filters: Filters::default(), meta: Default::default(), meter: Meter::new(budget) }
    }

    pub fn budget(&self) -> Budget {
        self.meter.budget()
    }

    /// Another budget from the next call on. A decoder whose work had run out goes on only through this.
    pub fn set_budget(&mut self, budget: Budget) {
        self.meter.set(budget);
    }

    /// The work of the last [`Self::decode`], in [`Budget::max_work`]'s units.
    pub fn work_done(&self) -> u64 {
        self.meter.spent()
    }

    /// The most units of work between two asks so far ([`crate::budget::STEP`]).
    pub fn widest_step(&self) -> u64 {
        self.meter.widest()
    }

    /// The bytes the reference frames hold between two calls, as [`Budget::max_bytes`] counts them.
    pub fn held_bytes(&self) -> u64 {
        limits::references(&self.refs)
    }

    /// The sequence header of a container's configOBUs, if they hold one.
    fn configure(&mut self, config_obus: &[u8]) -> Result<()> {
        for o in obus(config_obus) {
            let o = o?;
            if o.obu_type == OBU_SEQUENCE_HEADER_T {
                self.seq = Some(SequenceHeader::parse(o.payload)?);
            }
        }
        Ok(())
    }

    /// Decode every OBU in `data`; returns the shown frames in output order. With
    /// `first_only` it stops after the first shown frame.
    pub fn decode(&mut self, data: &[u8], first_only: bool) -> Result<Vec<Planes>> {
        self.meter.begin(self.held_bytes())?;
        let r = self.more(data, first_only);
        self.meter.release_to(self.held_bytes());
        r
    }

    /// The first shown frame.
    fn first(&mut self, data: &[u8]) -> Result<Planes> {
        let mut frames = self.decode(data, true)?;
        if frames.is_empty() {
            return Err(Error::Invalid("no shown frame"));
        }
        Ok(frames.swap_remove(0))
    }

    /// [`Self::decode`], its work added to the call going on.
    fn more(&mut self, data: &[u8], first_only: bool) -> Result<Vec<Planes>> {
        self.meter.prepay(data.len(), limits::IN)?; // read all through the tiles, each superblock a step
        for o in obus(data) {
            o?; // a unit that does not split is refused whole
        }
        let mut obus = obus(data);
        let mut out = Vec::new();
        let mut held = 0; // the bytes of `out`
        while let Some(o) = obus.next() {
            let o = o?;
            match o.obu_type {
                OBU_SEQUENCE_HEADER_T => {
                    let s = SequenceHeader::parse(o.payload)?;
                    self.sequence(s); // AV1INBANDSIZE (SR379): a really-changed header starts a new coded video sequence (§7.5): the refs drop
                }
                OBU_FRAME_T | OBU_FRAME_HEADER_T => {
                    let s = self.seq.clone().ok_or(Error::Invalid("frame before sequence header"))?; // bounded: one sequence header: 32 operating points
                    if s.operating_point_idc != 0 && o.has_extension {
                        let in_t = (s.operating_point_idc >> o.temporal_id) & 1;
                        let in_s = (s.operating_point_idc >> (o.spatial_id + 8)) & 1;
                        if in_t == 0 || in_s == 0 {
                            continue;
                        }
                    }
                    self.meter.charge(1, limits::HEADER)?;
                    let hdr = parse_frame_header_with_refs(o.payload, &s, o.temporal_id, o.spatial_id, &mut self.refs)?;
                    if hdr.show_existing_frame {
                        let p = self.show_existing(&s, &hdr, held)?;
                        held += limits::picture(&p);
                        out.push(p); // bounded: an entry a frame header of the packet, each charged
                        if first_only {
                            return Ok(out);
                        }
                        continue;
                    }
                    // collect the tile groups of this frame
                    let mut groups: Vec<&[u8]> = Vec::new();
                    let mut done = false;
                    let mut next = 0;
                    if o.obu_type == OBU_FRAME_T {
                        let g = &o.payload[hdr.header_bytes..];
                        done = tile_group_ends_frame(g, &hdr, &mut next)?;
                        groups.push(g); // bounded: a tile group has a tile of its own: 4,096
                    }
                    while !done {
                        let t = obus.next().ok_or(Error::Truncated)??;
                        if t.obu_type == OBU_TILE_GROUP_T {
                            done = tile_group_ends_frame(t.payload, &hdr, &mut next)?;
                            groups.push(t.payload); // bounded: a tile group has a tile of its own: 4,096
                        } else if t.obu_type == OBU_REDUNDANT_FRAME_HEADER_T || t.obu_type == OBU_METADATA_T || t.obu_type == OBU_PADDING_T {
                            continue;
                        } else {
                            return Err(Error::Invalid("missing tile group"));
                        }
                    }
                    if let Some(p) = self.decode_frame(&s, &hdr, &groups, held)? {
                        held += limits::picture(&p);
                        out.push(p); // bounded: an entry a frame header of the packet, each charged
                        if first_only {
                            return Ok(out);
                        }
                    }
                }
                _ => self.note(&o), // AV1INBANDSWITCH (SR373): METADATA OBUs recorded for `current_codes`
            }
        }
        Ok(out)
    }

    /// show_existing_frame (§7.21 when it is a key frame, then §7.20 and the output process).
    fn show_existing(&mut self, seq: &SequenceHeader, hdr: &FrameHeader, shown: u64) -> Result<Planes> {
        let idx = hdr.frame_to_show_map_idx as usize;
        let f = self.refs.frames[idx].clone().ok_or(Error::Invalid("show_existing_frame of an empty slot"))?; // bounded: an `Arc`, no copy
        let mut fh = hdr.clone(); // bounded: one frame header: 64 tiles a side, and the end
        fh.upscaled_width = f.upscaled_width;
        fh.frame_width = f.frame_width;
        fh.frame_height = f.frame_height;
        fh.render_width = f.render_width;
        fh.render_height = f.render_height;
        fh.order_hint = f.order_hint;
        self.meter.release_to(self.held_bytes() + shown); // what the frame before this one gave back
        self.meter.hold_total(self.held_bytes() + shown + limits::output(seq, &fh, self.filters))?;
        if hdr.frame_type == KEY_FRAME as u8 {
            // reference frame loading process + update with refresh_frame_flags = allFrames
            let order_hint = self.refs.order_hint[idx];
            let frame_id = self.refs.frame_id[idx];
            for i in 0..NUM_REF_FRAMES {
                self.refs.valid[i] = true;
                self.refs.order_hint[i] = order_hint;
                self.refs.frame_id[i] = frame_id;
                self.refs.frames[i] = Some(f.clone()); // bounded: an `Arc`, no copy
            }
        }
        output_planes(&self.meter, seq, &fh, &f.planes, ToolStats::default(), self.filters)
    }

    /// Decode one frame (header already parsed) from its tile groups; returns the output if shown. `shown` is what the
    /// pictures already shown in this call hold.
    fn decode_frame(&mut self, seq: &SequenceHeader, hdr: &FrameHeader, groups: &[&[u8]], shown: u64) -> Result<Option<Planes>> {
        self.meter.output(hdr.upscaled_width as u64 * hdr.frame_height as u64)?;
        self.meter.release_to(self.held_bytes() + shown); // what the frame before this one gave back
        self.meter.hold_total(self.held_bytes() + shown + limits::frame(seq, hdr, self.filters))?;
        let meter = &self.meter;
        let mut fs = FrameState::new(meter, seq, hdr)?;
        // the frame CDFs: init_non_coeff_cdfs + init_coeff_cdfs, or load_cdfs(prev)
        let frame_cdf = match hdr.prev_frame {
            None => CdfContext::new(hdr.base_q_idx),
            Some(prev) => {
                let f = self.refs.frames[prev].as_ref().ok_or(Error::Invalid("primary_ref_frame slot empty"))?;
                let mut c = (*f.cdfs).clone(); // bounded: one set of the format's tables, of fixed size
                c.reset_counts();
                c
            }
        };
        // PrevSegmentIds: setup_past_independence / load_previous_segment_ids
        if let Some(prev) = hdr.prev_frame {
            let f = self.refs.frames[prev].as_ref().unwrap();
            if hdr.segmentation_enabled && f.mi_cols == hdr.mi_cols && f.mi_rows == hdr.mi_rows {
                fs.prev_segment_ids.copy_from_slice(&f.segment_ids);
            }
        }
        if hdr.use_ref_frame_mvs {
            crate::mvpred::motion_field_estimation(meter, seq, hdr, &self.refs, &mut fs)?;
        }
        let saved_cdf;
        {
            let refs = &self.refs;
            let mut dec = Dec::new(meter, seq, hdr, &mut fs, self.filters, refs, frame_cdf.clone())?; // bounded: one set of the format's tables, of fixed size
            dec.init_lr()?;
            for g in groups {
                dec.decode_tile_group(g)?;
            }
            saved_cdf = dec.saved_cdf.take();
        }
        // frame_end_update_cdf (§7.4)
        let final_cdf = if !hdr.disable_frame_end_update_cdf { saved_cdf.unwrap_or(frame_cdf) } else { frame_cdf };
        // decode_frame_wrapup (§7.4): post filters
        let lr = postfilter(meter, hdr, &mut fs, self.filters)?;
        // motion field motion vector storage (§7.19)
        let n = fs.mi_rows * fs.mi_cols;
        let mut mf_ref_frames = meter.filled(n, NONE as i8)?;
        let mut mf_mvs = meter.filled(n, [0i32; 2])?;
        for k in 0..n {
            if k % fs.mi_cols == 0 {
                meter.charge(fs.mi_cols, limits::MOTION)?;
            }
            for list in 0..2 {
                let r = fs.ref_frames[k][list] as i32;
                if r > INTRA_FRAME as i32 {
                    let ref_idx = hdr.ref_frame_idx[r as usize - LAST_FRAME];
                    let dist = get_relative_dist(seq, self.refs.order_hint[ref_idx], hdr.order_hint);
                    if dist < 0 {
                        let mv = fs.mvs[k][list];
                        if mv[0].abs() <= REFMVS_LIMIT as i32 && mv[1].abs() <= REFMVS_LIMIT as i32 {
                            mf_ref_frames[k] = r as i8;
                            mf_mvs[k] = mv;
                        }
                    }
                }
            }
        }
        if hdr.segmentation_enabled && !hdr.segmentation_update_map {
            fs.segment_ids.copy_from_slice(&fs.prev_segment_ids);
        }
        let cc = &seq.color_config;
        let stats = fs.stats.clone(); // bounded: counters, of fixed size
        let out = if hdr.show_frame { Some(output_planes(meter, seq, hdr, &lr, stats, self.filters)?) } else { None };
        // reference frame update process (§7.20)
        if hdr.refresh_frame_flags != 0 {
            let rf = Arc::new(RefFrame { // bounded: one frame's head; its planes were asked for
                frame_type: hdr.frame_type,
                upscaled_width: hdr.upscaled_width,
                frame_width: hdr.frame_width,
                frame_height: hdr.frame_height,
                render_width: hdr.render_width,
                render_height: hdr.render_height,
                mi_cols: hdr.mi_cols,
                mi_rows: hdr.mi_rows,
                subsampling_x: cc.subsampling_x,
                subsampling_y: cc.subsampling_y,
                bit_depth: cc.bit_depth,
                order_hint: hdr.order_hint,
                saved_order_hints: hdr.order_hints,
                planes: lr,
                mf_ref_frames,
                mf_mvs,
                gm_params: hdr.gm_params,
                segment_ids: core::mem::take(&mut fs.segment_ids),
                cdfs: Box::new(final_cdf), // bounded: one set of the format's tables, of fixed size
                film_grain: hdr.film_grain.clone(), // bounded: film grain's points, 14 at most, and 25 coefficients a plane
                loop_filter_ref_deltas: hdr.loop_filter_ref_deltas,
                loop_filter_mode_deltas: hdr.loop_filter_mode_deltas,
                feature_enabled: hdr.feature_enabled,
                feature_data: hdr.feature_data,
                showable_frame: hdr.showable_frame,
            });
            for i in 0..NUM_REF_FRAMES {
                if (hdr.refresh_frame_flags >> i) & 1 == 1 {
                    self.refs.valid[i] = true;
                    self.refs.frame_id[i] = hdr.current_frame_id;
                    self.refs.order_hint[i] = hdr.order_hint;
                    self.refs.frames[i] = Some(rf.clone()); // bounded: an `Arc`, no copy
                }
            }
        }
        Ok(out)
    }
}

/// Whether a tile group's tg_end is the last tile (it then ends the frame, §5.11.1). `next` is the tile it must start with.
fn tile_group_ends_frame(g: &[u8], hdr: &FrameHeader, next: &mut u32) -> Result<bool> {
    let ti = &hdr.tile_info;
    let (_, end) = tile_group_range(&mut crate::bits::BitReader::new(g), ti, *next)?;
    *next = end + 1;
    Ok(*next == ti.tile_cols * ti.tile_rows)
}

/// A decoder for a stream of temporal units (one per container packet), keeping the sequence
/// header and the reference frames across them — the shape a video player's decoder seam needs.
#[derive(Clone)]
pub struct StreamDecoder {
    pub dec: Decoder,
    pub filters: Filters,
    pub inband: InBand, // AV1INBANDSWITCH (SR373): the in-band colour switch state
}

impl StreamDecoder {
    /// `av1c` is the container's AV1CodecConfigurationRecord body (MP4 `av1C`, Matroska
    /// CodecPrivate) or empty. The decoder never holds more than `budget` nor does more work a unit.
    pub fn with_budget(av1c: &[u8], budget: Budget) -> Result<StreamDecoder> {
        let mut d = StreamDecoder { dec: Decoder::with_budget(budget), filters: Filters::default(), inband: InBand::default() };
        if !av1c.is_empty() {
            d.dec.configure(&crate::avif::Av1Config::parse(av1c)?.config_obus)?;
        }
        Ok(d)
    }
    /// Decode one temporal unit; `Ok(planes)` for its (last) shown frame.
    pub fn decode_temporal_unit(&mut self, tu: &[u8]) -> Result<Planes> {
        let mut v = self.decode_temporal_unit_all(tu)?;
        v.pop().ok_or(Error::Invalid("temporal unit without a shown frame"))
    }
    /// Decode one temporal unit; every shown frame in it (one per shown spatial layer).
    pub fn decode_temporal_unit_all(&mut self, tu: &[u8]) -> Result<Vec<Planes>> {
        self.dec.filters = self.filters;
        self.dec.decode(tu, false)
    }
    /// After a seek: drop every reference frame (decoding resumes at the next key frame); the
    /// sequence header stays valid.
    pub fn reset(&mut self) {
        self.dec.refs.clear();
        self.dec.meter.release_to(0);
    }
}

/// decode_frame_wrapup (§7.4) steps 1–5: deblock → CDEF → superres upscaling → loop restoration. Takes the frame's planes.
fn postfilter(m: &Meter, hdr: &FrameHeader, fs: &mut FrameState, filters: Filters) -> Result<[Plane; 3]> {
    if filters.deblock && (hdr.loop_filter_level[0] != 0 || hdr.loop_filter_level[1] != 0) {
        crate::loopfilter::loop_filter_frame(m, fs, hdr)?;
    }
    let cdef_planes = if filters.cdef { crate::cdef::cdef_frame(m, fs, hdr)? } else { Plane::copies(m, &fs.planes)? };
    let up_cdef = if hdr.use_superres {
        let up = crate::superres::upscale(m, fs, hdr, &cdef_planes)?;
        Plane::give_back(m, cdef_planes);
        up
    } else {
        cdef_planes
    };
    let lr = if !(filters.restoration && hdr.uses_lr) {
        up_cdef
    } else {
        let up = if hdr.use_superres { Some(crate::superres::upscale(m, fs, hdr, &fs.planes)?) } else { None };
        let lr = crate::restoration::lr_frame(m, fs, hdr, up.as_ref().unwrap_or(&fs.planes), &up_cdef)?;
        up.into_iter().chain([up_cdef]).for_each(|p| Plane::give_back(m, p));
        lr
    };
    for p in &mut fs.planes {
        m.give_back(core::mem::take(&mut p.data));
    }
    Ok(lr)
}

/// The output process (§7.18): crop the planes to UpscaledWidth x FrameHeight.
fn output_planes(m: &Meter, seq: &SequenceHeader, hdr: &FrameHeader, lr: &[Plane; 3], stats: ToolStats, filters: Filters) -> Result<Planes> {
    let cc = &seq.color_config;
    let w = hdr.upscaled_width;
    let h = hdr.frame_height;
    let (ssx, ssy) = (cc.subsampling_x, cc.subsampling_y);
    let crop = |p: &Plane, pw: u32, ph: u32| -> Result<Vec<u16>> {
        let mut v = m.room(pw as usize * ph as usize)?;
        for y in m.steps(ph as usize, pw as u64 * limits::SHOW) {
            let y = y?;
            v.extend_from_slice(&p.data[y * p.stride..y * p.stride + pw as usize]); // bounded: the picture held already; for hosts and tests
        }
        Ok(v)
    };
    let (cw, ch) = ((w + ssx) >> ssx, (h + ssy) >> ssy);
    let mut y = crop(&lr[0], w, h)?;
    let mut u = if cc.mono_chrome { Vec::new() } else { crop(&lr[1], cw, ch)? };
    let mut v = if cc.mono_chrome { Vec::new() } else { crop(&lr[2], cw, ch)? };
    let mut stats = stats;
    if seq.film_grain_params_present && hdr.film_grain.apply_grain && filters.film_grain {
        crate::filmgrain::apply(m, &hdr.film_grain, cc.bit_depth, cc.mono_chrome, ssx, ssy, cc.matrix_coefficients, w as usize, h as usize, &mut y, &mut u, &mut v)?;
        stats.film_grain = true;
    }
    Ok(Planes {
        width: w,
        height: h,
        bit_depth: cc.bit_depth,
        mono: cc.mono_chrome,
        ss_x: ssx,
        ss_y: ssy,
        y,
        u,
        v,
        color_primaries: cc.color_primaries,
        transfer_characteristics: cc.transfer_characteristics,
        matrix_coefficients: cc.matrix_coefficients,
        full_range: cc.color_range,
        seq: seq.clone(), // bounded: one sequence header: 32 operating points
        frame: hdr.clone(), // bounded: one frame header: 64 tiles a side, and the end
        stats,
    })
}

/// HEIFONE (LEDGER SR303): decode one `av01` image item's bytes (a low-overhead OBU stream) to planes, whatever read the
/// container (demux_core's HEIF reader: HEIFONE-RETIRE SR318 retired this crate's own walk). `av1c` is the item's raw
/// AV1CodecConfigurationRecord (parsed here for its configOBUs, [`crate::avif::Av1Config`]); `ispe` the item's spatial
/// extents (a width of 0 is no `ispe`) — when the first shown frame is not that size the item is a layered image and the
/// last shown frame of the `ispe` size is presented; `nclx` the container's `colr` (primaries, transfer, matrix, full
/// range), which is authoritative for presentation (AVIF §2.2.1). A container caller only forwards its item's fields, and states its `budget`.
pub fn decode_item_planes_within(
    data: &[u8],
    av1c: Option<&[u8]>,
    ispe: Option<(u32, u32)>,
    nclx: Option<(u16, u16, u16, bool)>,
    filters: Filters,
    budget: Budget,
) -> Result<Planes> {
    let config_obus = match av1c {
        Some(rec) => crate::avif::Av1Config::parse(rec)?.config_obus,
        None => Vec::new(),
    };
    let cfg = config_obus.as_slice();
    let ispe = ispe.filter(|&(w, _)| w != 0);
    let mut d = Decoder::with_budget(budget);
    d.filters = filters;
    d.configure(cfg)?;
    let mut p = d.first(data)?;
    if let Some((iw, ih)) = ispe.filter(|&(iw, ih)| iw != p.width || ih != p.height) {
        // A layered image (a1lx / a1op / lsel): the item holds several frames, the upper spatial
        // layers predicted from the lower ones. Decode them all (operating point 0) and present the
        // highest layer — the last shown frame at the image's own size (ispe).
        drop(p);
        // It is one item: the work goes on being counted.
        (d.seq, d.refs, d.meta) = (None, RefStore::default(), Default::default());
        d.configure(cfg)?;
        let frames = d.more(data, false)?;
        p = frames
            .into_iter()
            .filter(|f| f.width == iw && f.height == ih)
            .next_back()
            .ok_or(Error::Unsupported("no layer of the image's size (ispe)"))?;
    }
    if let Some((primaries, transfer, matrix, full_range)) = nclx {
        // The container's nclx box is authoritative for presentation (AVIF §2.2.1).
        p.color_primaries = primaries as u8;
        p.transfer_characteristics = transfer as u8;
        p.matrix_coefficients = matrix as u8;
        p.full_range = full_range;
    }
    p.stats.work = d.work_done();
    Ok(p)
}

/// How chroma is brought to luma resolution before the matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsampling {
    /// Each chroma sample covers its 2x2 (or 2x1) luma block.
    Nearest,
    /// Bilinear 9-3-3-1 interpolation assuming centre-sited (MPEG-1 style) 4:2:0 chroma — the
    /// "fancy" upsampling of libyuv / libavif's best quality mode.
    Bilinear,
}

/// How the Y'CbCr → R'G'B' matrix is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conversion {
    /// The H.273 equations through Stria's ONE integer kernel, `yuv_core::to_rgba` (AV1COLOURONE SR340; what the AVIF
    /// still path, gneiss_pal `decode_heif`, the host Player and the kernel Player use).
    Exact,
    /// ORACLE ONLY: the same equations with the chroma coefficients quantised the way libyuv
    /// (Chromium's converter) stores them — 6 fractional bits in an int8, so a coefficient above
    /// 2.0 in 8-bit sample units is clamped to 128/64. Fitting Chromium's screenshots of the
    /// BT.2020-matrix test files gives exactly these values (B = 1.7563·Cb vs H.273's 1.8814).
    /// Using it lets the oracle measure the decoder instead of Chromium's rounding.
    Libyuv,
}

/// Convert planes to 8-bit RGBA (H.273 equations, Stria's one integer kernel).
pub fn planes_to_rgba(p: &Planes, up: Upsampling, budget: &Budget) -> Result<Image> {
    planes_to_rgba_with(p, up, Conversion::Exact, budget)
}

/// Convert planes to 8-bit RGBA with an explicit [`Conversion`]. AV1COLOURONE (LEDGER SR340): the f64 converter retired
/// onto `yuv_core::to_rgba`, the kernel gneiss_pal's `Frame::to_rgba_colour` runs. The matrix pick is the stills
/// convention, unchanged: 0 identity (GBR), 8 YCgCo (MATRIX-MORE; before SR340 it fell to BT.601), 10 (BT.2020
/// constant-luminance) as BT.2020's Kr / Kb, 2 (unspecified) and every matrix without a stated Kr / Kb BT.601 (as libavif).
/// The RGBA and the planes beside it are held to `budget` (SR10636).
pub fn planes_to_rgba_with(p: &Planes, up: Upsampling, conv: Conversion, budget: &Budget) -> Result<Image> {
    use yuv_core::{Chroma, Matrix};
    let (w, h) = (p.width as usize, p.height as usize);
    let m = match p.matrix_coefficients {
        0 => Matrix::Identity,
        8 => Matrix::YCgCo,
        mc => {
            let kk = yuv_core::kr_kb(if mc == 10 { 9 } else { mc }).unwrap_or(yuv_core::KR_KB_601);
            match conv {
                Conversion::Exact => Matrix::Kr(kk),
                Conversion::Libyuv => Matrix::Table(libyuv_coeffs(kk, p.full_range, p.bit_depth)),
            }
        }
    };
    let pic = picture(p);
    let chroma = match up {
        Upsampling::Nearest => Chroma::Nearest,
        Upsampling::Bilinear => Chroma::Bilinear,
    };
    let meter = Meter::new(*budget);
    meter.output(w as u64 * h as u64)?;
    meter.hold_total(limits::picture(p) + w as u64 * h as u64 * 4)?;
    let mut rgba = meter.filled(w * h * 4, 0u8)?;
    for y in meter.steps(h, w as u64 * limits::PAINT) {
        let y = y?;
        yuv_core::to_rgba_rows(&pic, y, y + 1, m, chroma, false, &mut rgba[y * w * 4..(y + 1) * w * 4]);
    }
    Ok(Image { w: p.width, h: p.height, rgba })
}

/// AV1COLOURONE (LEDGER SR340): decoded planes as the one kernel's `yuv_core::Picture` (luma `width` per row, chroma
/// `chroma_width`, the stream's subsampling, mono, depth and range) — the picture `planes_to_rgba_with` converts and the
/// kernel Player hands `yuv_core::to_rgba` with its own pick.
pub fn picture(p: &Planes) -> yuv_core::Picture<'_, u16> {
    yuv_core::Picture {
        w: p.width as usize,
        h: p.height as usize,
        y: &p.y,
        u: &p.u,
        v: &p.v,
        y_stride: p.width as usize,
        uv_stride: p.chroma_width() as usize,
        ss: (p.ss_x, p.ss_y),
        mono: p.mono,
        bit_depth: p.bit_depth,
        full: p.full_range,
    }
}

/// ORACLE ONLY ([`Conversion::Libyuv`]): `yuv_core::coeffs` with the four chroma coefficients quantised as libyuv stores
/// them — q = round(x · unit · 64) capped at 128, unit 255 / 224 limited and 1 full, in 8-bit sample units — then
/// rescaled to the kernel's shift: limited q << (s - 6 - (n - 8)), full round(q · 255 · 2^s / (64 (2^n - 1))). Luma stays exact.
fn libyuv_coeffs((kr, kb): (i64, i64), full: bool, n: u32) -> yuv_core::Coeffs {
    let (s, [yc, _, _, _, _], yoff, coff) = yuv_core::coeffs((kr, kb), full, n);
    let rnd = |a: i64, b: i64| (2 * a + b) / (2 * b);
    let kg = 10000 - kr - kb;
    // Each coefficient as (numerator, denominator) of x, then q.
    let (num_den, unit) = ([(2 * (10000 - kr), 10000), (2 * kb * (10000 - kb), 10000 * kg), (2 * kr * (10000 - kr), 10000 * kg), (2 * (10000 - kb), 10000)], if full { (1, 1) } else { (255, 224) });
    let c = num_den.map(|(a, b)| {
        let q = rnd(a * unit.0 * 64, b * unit.1).min(128);
        (if full { rnd(q * (255 << s), 64 * ((1i64 << n) - 1)) } else { q << (s - 6 - (n - 8)) }) as i32
    });
    (s, [yc, c[0], c[1], c[2], c[3]], yoff, coff)
}

/// DEMUXSEEK (LEDGER SR200): the reorder depth of an AV1 track from its AV1CodecConfigurationRecord (`av1C`, Matroska
/// CodecPrivate) — the number `demux_core::Demuxer::derive_dts` takes. A container sample is one temporal unit, which holds
/// exactly one shown frame (AV1 §7.5; AV1-ISOBMFF §2.4), so decode order is presentation order: `Some(0)` when the record's
/// configOBUs carry a sequence header that parses, `None` otherwise.
pub fn av1c_reorder_depth(av1c: &[u8]) -> Option<u32> {
    av1c_colour(av1c).map(|_| 0)
}

/// NLEPROBEHDR (LEDGER SR226): the colour an AV1CodecConfigurationRecord states — the color_config of the sequence header in
/// its configOBUs (§5.5.2) and every METADATA OBU there that parses ([`parse_metadata`]: HDR_CLL, HDR_MDCV). The one walk of
/// the configOBUs [`av1c_reorder_depth`] also takes. `None` when the record holds no sequence header that parses.
pub fn av1c_colour(av1c: &[u8]) -> Option<(ColorConfig, Vec<Metadata>)> {
    obus_colour(&crate::avif::Av1Config::parse(av1c).ok()?.config_obus) // AV1INBANDCOLOUR (SR366): the one OBU walk, the in-band reading's too
}

/// KERNELCOLOUR (rmbp-ledger B952): [`av1c_codes`]' answer — `((primaries, transfer, matrix, color_range), the last HDR_CLL
/// (max_cll, max_fall), the last HDR_MDCV (primaries R G B, white, luminance_max, luminance_min))`, plain values a colour type
/// that cannot name av1_core's (demux_core links no decoder) maps.
pub type Av1Codes = ((u8, u8, u8, bool), Option<(u16, u16)>, Option<([[u16; 2]; 3], [u16; 2], u32, u32)>);

/// KERNELCOLOUR (rmbp-ledger B952): [`av1c_colour`] as plain code points — what `demux_core::colour::Colour::from_av1`
/// maps, for gneiss_pal's `colour_of` and the kernel Player alike (one walk, one mapping).
pub fn av1c_codes(av1c: &[u8]) -> Option<Av1Codes> {
    av1c_colour(av1c).map(codes_of) // AV1INBANDCOLOUR (SR366): the one fold, `sequence_codes`' too
}

// ── AV1INBANDCOLOUR (LEDGER SR366): the in-band sequence header as the AV1 colour fallback ───────────────────────────────
// An av1C without configOBUs (legal: AV1-ISOBMFF §2.3.3 makes them optional, and some muxers write none) states no colour in
// the record; the stream then carries its sequence header in-band, in the first temporal unit (§7.5). ONE walk (`obus_colour`)
// reads either OBU run and ONE fold (`codes_of`) makes the plain codes; `stream_codes` is THE AV1 reading gneiss_pal's
// `colour_of` and the kernel Player's `bitstream_colour` both call, so the two rings agree. The rule: the container's colour
// (applied by `demux_core::colour::Colour::or`) > the av1C configOBUs' header > the first temporal unit's header > the size
// default (`yuv_core::pick`).

/// AV1INBANDCOLOUR (SR366): the color_config of the first sequence header OBU in a low-overhead OBU run (§5.2: an av1C's
/// configOBUs or a temporal unit as MP4 / Matroska store it) and every METADATA OBU in the run that parses. `None` when the run
/// does not split or holds no sequence header that parses.
pub fn obus_colour(obus: &[u8]) -> Option<(ColorConfig, Vec<Metadata>)> {
    if crate::obu::obus(obus).any(|o| o.is_err()) {
        return None;
    }
    let of = |t: u8| crate::obu::obus(obus).flatten().filter(move |o| o.obu_type == t);
    let seq = SequenceHeader::parse(of(OBU_SEQUENCE_HEADER_T).next()?.payload).ok()?;
    let mut meta = Vec::new();
    for m in of(OBU_METADATA_T).filter_map(|o| parse_metadata(o.payload).ok()) {
        meta.try_reserve(1).ok()?; // bounded: one more; the packet's metadata
        meta.push(m); // bounded: room for one was asked for above; the packet's metadata
    }
    Some((seq.color_config, meta))
}

/// AV1INBANDCOLOUR (SR366): [`obus_colour`]'s answer as plain codes ([`Av1Codes`]): the code points and range, the last
/// HDR_CLL and the last HDR_MDCV.
fn codes_of((cc, meta): (ColorConfig, Vec<Metadata>)) -> Av1Codes {
    let (mut cll, mut mdcv) = (None, None);
    for m in meta {
        match m {
            Metadata::Cll { max_cll, max_fall } => cll = Some((max_cll, max_fall)),
            Metadata::Mdcv { primaries, white, luminance_max, luminance_min } => mdcv = Some((primaries, white, luminance_max, luminance_min)),
            Metadata::Other(_) => {}
        }
    }
    ((cc.color_primaries, cc.transfer_characteristics, cc.matrix_coefficients, cc.color_range), cll, mdcv)
}

/// AV1INBANDCOLOUR (SR366): [`Av1Codes`] of any low-overhead OBU run (the one walk, the one fold).
pub fn codes_from_obus(obus: &[u8]) -> Option<Av1Codes> {
    obus_colour(obus).map(codes_of)
}

/// AV1INBANDCOLOUR (SR366): the codes a temporal unit's in-band sequence header (and its METADATA OBUs) state; `None` when
/// the unit carries no sequence header.
pub fn sequence_codes(tu: &[u8]) -> Option<Av1Codes> {
    codes_from_obus(tu)
}

/// AV1INBANDCOLOUR (SR366): THE bitstream colour of an AV1 track — the av1C's configOBUs ([`av1c_codes`], byte-identical to
/// before), else the in-band sequence header of the track's first temporal unit ([`sequence_codes`]; `first_tu` empty when
/// the caller has none). `demux_core::colour::Colour::from_av1` maps it, for gneiss_pal and the kernel Player alike.
pub fn stream_codes(av1c: &[u8], first_tu: &[u8]) -> Option<Av1Codes> {
    av1c_codes(av1c).or_else(|| sequence_codes(first_tu))
}

// ── AV1INBANDSWITCH (LEDGER SR373): a new sequence header mid-stream re-picks the colour ─────────────────────────────────────
// The decoder already replaces its sequence header on every in-band OBU_SEQUENCE_HEADER and every `Planes` carries it; the
// Players converted by the open's colour regardless. ONE rule, on plain values (demux_core's `Colour` maps them on each face): a
// frame converts by the open's colour until the current header's code points differ from the first decoded one's (the open's
// bitstream reading); then every field the open took FROM the bitstream (open == base) follows the current header and a field the
// container stated differently keeps the container's. Back at the base codes = the open's colour again, byte-identical.

/// AV1INBANDSWITCH (SR373): a [`StreamDecoder`]'s switch state (`InBand`) and the container-wins merge (`switch_codes`) live in
/// yuv_core since VP9INBANDSWITCH (LEDGER SR400) lifted them byte for byte, so VP9 reports by the same rule; these paths stay.
pub use yuv_core::inband::{switch_codes, InBand};

impl Decoder {
    /// AV1INBANDSWITCH (SR373): the codes of the sequence header in effect (its color_config) and the last HDR_CLL / HDR_MDCV
    /// METADATA OBU the stream carried in-band (`None` before any sequence header).
    pub fn current_codes(&self) -> Option<Av1Codes> {
        let cc = &self.seq.as_ref()?.color_config;
        Some(((cc.color_primaries, cc.transfer_characteristics, cc.matrix_coefficients, cc.color_range), self.meta.0, self.meta.1))
    }

    /// AV1INBANDSWITCH (SR373): a top-level OBU the decode loop does not decode: a METADATA OBU that parses updates `meta`.
    fn note(&mut self, o: &Obu) {
        if o.obu_type != OBU_METADATA_T {
            return;
        }
        match parse_metadata(o.payload) {
            Ok(Metadata::Cll { max_cll, max_fall }) => self.meta.0 = Some((max_cll, max_fall)),
            Ok(Metadata::Mdcv { primaries, white, luminance_max, luminance_min }) => self.meta.1 = Some((primaries, white, luminance_max, luminance_min)),
            _ => {}
        }
    }
}

impl StreamDecoder {
    /// AV1INBANDSWITCH (SR373): after a decode — `open` the open's colour as `(primaries, transfer, matrix, full_range)`. `.0` is
    /// `None` while the current header's code points equal the first decoded header's (the open's colour applies), else the
    /// colour to convert by ([`switch_codes`]); `.1` is `Some((matrix before, matrix now))` once per change of `.0`.
    pub fn switch(&mut self, open: Option<(u8, u8, u8, Option<bool>)>) -> (Option<(u8, u8, u8, Option<bool>)>, Option<(u8, u8)>) {
        self.inband.switch(self.dec.current_codes().map(|c| c.0), open) // VP9INBANDSWITCH (SR400): the ONE rule, `yuv_core::inband`
    }
}

// ── AV1INBANDSIZE (LEDGER SR379): a new coded video sequence mid-stream (handlers.md §5 NLEPROBE-HDR's AV1-INBAND-SIZE) ──────────
// §7.5: a sequence header whose contents differ from the one in effect (operating_parameters_info aside, the fields it may change
// within a sequence; dav1d compares the same way) starts a NEW coded video sequence, whose first frame must be a shown key frame:
// every reference of the old one is invalid. `Decoder::decode` drops them through the existing `RefStore::clear`, so an inter frame
// across the boundary is refused by the existing "inter frame references an empty slot" (obu.rs) instead of predicting from the old
// sequence's pictures. No buffer re-sizes: `FrameState::new` and `output_planes` size every frame from its own header, so the
// `Planes` of the new sequence carry the new width / height. `meta` (the in-band CLL / MDCV) is kept (AV1-INBAND-HDR-WIRE's).
// `StreamDecoder::size_switch` is the ONE size-change rule both Players print by (`[STRIA] :: video size switch`, `[vplay] size
// switch`).

impl Decoder {
    /// AV1INBANDSIZE (SR379): take a parsed sequence header; one that differs from the current header ([`same_sequence`]) drops
    /// every reference frame (a new coded video sequence). The first header clears nothing.
    fn sequence(&mut self, s: SequenceHeader) {
        if self.seq.as_ref().is_some_and(|cur| !same_sequence(cur, &s)) {
            self.refs.clear();
        }
        self.seq = Some(s);
    }
}

/// AV1INBANDSIZE (SR379): whether two sequence headers belong to one coded video sequence (§7.5): equal in every field but each
/// operating point's operating_parameters_info (`decoder_buffer_delay`, `encoder_buffer_delay`, `low_delay_mode_flag`).
pub fn same_sequence(a: &SequenceHeader, b: &SequenceHeader) -> bool {
    let strip = |s: &SequenceHeader| {
        let mut s = s.clone(); // bounded: one sequence header: 32 operating points
        for op in &mut s.operating_points {
            op.decoder_buffer_delay = 0;
            op.encoder_buffer_delay = 0;
            op.low_delay_mode_flag = false;
        }
        s
    };
    strip(a) == strip(b)
}

impl StreamDecoder {
    /// AV1INBANDSIZE (SR379): after a decode — the shown picture's `w` x `h` against the last shown one: `Some((before, now))` once
    /// per change, `None` for the first picture and while the size holds. A seek (`reset`) keeps it.
    pub fn size_switch(&mut self, w: u32, h: u32) -> Option<((u32, u32), (u32, u32))> {
        self.inband.size_switch(w, h) // VP9INBANDSWITCH (SR400): the ONE size rule, `yuv_core::inband`
    }
}
