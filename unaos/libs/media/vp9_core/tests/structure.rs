// SPDX-License-Identifier: LGPL-3.0-or-later
//! VP9CORE decode-structure KATs over hand-built streams (no reference encoder exists on the build
//! host, so these are built here bit by bit with a boolean ENCODER written from §9.2's inverse):
//! an 8x8 key frame whose one block is DC_PRED + skip must reconstruct to mid-grey (128 at 8 bit,
//! 512 at 10 bit, the "no edges" DC of §8.5.1); show_existing_frame re-presents a slot; a superframe
//! presents only its last frame; profiles 1 and 3 are refused by name; the uncompressed header's
//! fields land where §6.2 puts them.

use vp9_core::Budget;
use vp9_core::header::{parse_uncompressed, HeaderState};
use vp9_core::{superframe_frames, Decoder, Error};

struct BitWriter {
    out: Vec<u8>,
    n: usize,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter { out: Vec::new(), n: 0 }
    }
    fn bit(&mut self, b: u32) {
        if self.n % 8 == 0 {
            self.out.push(0);
        }
        if b != 0 {
            *self.out.last_mut().unwrap() |= 0x80 >> (self.n % 8);
        }
        self.n += 1;
    }
    fn f(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.bit((v >> i) & 1);
        }
    }
}

/// The boolean encoder (the inverse of §9.2's read_bool, as libvpx's vpx_writer).
struct BoolEncoder {
    low: u32,
    range: u32,
    count: i32,
    buf: Vec<u8>,
}

impl BoolEncoder {
    fn new() -> Self {
        let mut e = BoolEncoder { low: 0, range: 255, count: -24, buf: Vec::new() };
        e.write(false, 128); // marker bit
        e
    }
    fn write(&mut self, bit: bool, prob: u8) {
        let split = 1 + (((self.range - 1) * prob as u32) >> 8);
        let mut range = split;
        let mut low = self.low;
        if bit {
            low += split;
            range = self.range - split;
        }
        let mut shift = (range as u8).leading_zeros() as i32;
        range <<= shift;
        let mut count = self.count + shift;
        if count >= 0 {
            let offset = shift - count;
            if (low << (offset - 1)) & 0x8000_0000 != 0 {
                let mut x = self.buf.len() as isize - 1;
                while x >= 0 && self.buf[x as usize] == 0xff {
                    self.buf[x as usize] = 0;
                    x -= 1;
                }
                self.buf[x as usize] += 1;
            }
            self.buf.push((low >> (24 - offset)) as u8);
            low <<= offset;
            shift = count;
            low &= 0xff_ffff;
            count -= 8;
        }
        low <<= shift;
        self.count = count;
        self.low = low;
        self.range = range;
    }
    fn literal(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.write((v >> i) & 1 != 0, 128);
        }
    }
    fn finish(mut self) -> Vec<u8> {
        for _ in 0..32 {
            self.write(false, 128);
        }
        if self.buf.last().is_some_and(|b| b & 0xe0 == 0xc0) {
            self.buf.push(0);
        }
        self.buf
    }
}

/// An 8x8 key frame (profile 0 at 8 bit, or profile 2 at 10 bit): one 8x8 block, PARTITION_NONE,
/// skip, DC_PRED luma and chroma, ONLY_4X4, no probability updates, loop filter level 0.
fn key_frame_8x8(profile2: bool) -> Vec<u8> {
    // Compressed header: tx_mode = ONLY_4X4 (two literal bits), no coefficient update (one bit),
    // three skip-probability "no update" flags.
    let mut c = BoolEncoder::new();
    c.literal(0, 2);
    c.write(false, 128);
    for _ in 0..3 {
        c.write(false, 252);
    }
    let comp = c.finish();
    // Tile: partition at the 8x8 level (ctx 0) = NONE, skip (ctx 0, p 192) = 1, y mode DC
    // (kf probs [DC][DC], first node 137) and uv mode DC (kf_uv[DC], first node 144).
    let mut t = BoolEncoder::new();
    t.write(false, 158);
    t.write(true, 192);
    t.write(false, 137);
    t.write(false, 144);
    let tile = t.finish();

    let mut w = BitWriter::new();
    w.f(2, 2); // frame_marker
    if profile2 {
        w.bit(0); // profile low bit
        w.bit(1); // profile high bit
    } else {
        w.bit(0);
        w.bit(0);
    }
    w.bit(0); // show_existing_frame
    w.bit(0); // frame_type = KEY_FRAME
    w.bit(1); // show_frame
    w.bit(0); // error_resilient_mode
    w.f(0x49, 8);
    w.f(0x83, 8);
    w.f(0x42, 8);
    if profile2 {
        w.bit(0); // ten_or_twelve_bit = 10
    }
    w.f(1, 3); // color_space BT.601
    w.bit(0); // color_range studio
    w.f(7, 16); // width - 1
    w.f(7, 16); // height - 1
    w.bit(0); // render_and_frame_size_different
    w.bit(1); // refresh_frame_context
    w.bit(0); // frame_parallel_decoding_mode
    w.f(0, 2); // frame_context_idx
    w.f(0, 6); // loop_filter_level
    w.f(0, 3); // sharpness
    w.bit(0); // mode_ref_delta_enabled
    w.f(60, 8); // base_q_idx
    w.bit(0);
    w.bit(0);
    w.bit(0); // no delta_q
    w.bit(0); // segmentation_enabled
    // tile_info: one 64x64 column -> no tile-column bits; tile_rows_log2 = 0.
    w.bit(0);
    w.f(comp.len() as u32, 16);
    let mut out = w.out;
    out.extend_from_slice(&comp);
    out.extend_from_slice(&tile);
    out
}

#[test]
fn uncompressed_header_fields() {
    let f = key_frame_8x8(false);
    let mut st = HeaderState::default();
    let h = parse_uncompressed(&f, &mut st).unwrap();
    assert!(h.key_frame && h.show_frame && !h.error_resilient);
    assert_eq!((h.width, h.height, h.render_width, h.render_height), (8, 8, 8, 8));
    assert_eq!(h.refresh_frame_flags, 0xff);
    assert_eq!(h.base_q_idx, 60);
    assert!(!h.lossless);
    assert_eq!((h.tile_cols_log2, h.tile_rows_log2), (0, 0));
    assert_eq!((st.bit_depth, st.ss_x, st.ss_y, st.color_space), (8, 1, 1, 1));
    assert!(h.past_independence);
    assert_eq!(st.lf.ref_deltas, [1, 0, -1, -1]);
    let h2 = parse_uncompressed(&key_frame_8x8(true), &mut st).unwrap();
    assert_eq!(h2.profile, 2);
    assert_eq!(st.bit_depth, 10);
}

#[test]
fn dc_key_frame_is_mid_grey() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let f = d.decode(&key_frame_8x8(false)).unwrap().expect("shown");
    assert_eq!((f.width, f.height, f.bit_depth), (8, 8, 8));
    assert_eq!(f.plane_size(1), (4, 4));
    assert!(f.planes[0].iter().all(|&v| v == 128), "{:?}", &f.planes[0][..8]);
    assert!(f.planes[1].iter().chain(&f.planes[2]).all(|&v| v == 128));
    assert_eq!(f.md5_layout().len(), 64 + 16 + 16);
}

#[test]
fn dc_key_frame_10bit_is_mid_grey() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let f = d.decode(&key_frame_8x8(true)).unwrap().expect("shown");
    assert_eq!(f.bit_depth, 10);
    assert!(f.planes.iter().flatten().all(|&v| v == 512));
    assert_eq!(f.md5_layout().len(), 2 * (64 + 16 + 16));
    assert!(f.to_8bit()[0].iter().all(|&v| v == 128));
}

/// show_existing_frame: one byte — marker 10, profile 00, show_existing 1, slot 000.
#[test]
fn show_existing_frame_represents_a_slot() {
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let a = d.decode(&key_frame_8x8(false)).unwrap().unwrap();
    let b = d.decode(&[0b1000_1000]).unwrap().expect("re-presented");
    assert_eq!(a, b);
    // An empty slot cannot be shown.
    assert!(matches!(Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(&[0b1000_1000]), Err(Error::Invalid(_))));
}

/// Annex B: [key frame][show_existing] + index presents only the last frame.
#[test]
fn superframe_index_splits_and_presents_the_last() {
    let k = key_frame_8x8(false);
    let s = [0b1000_1000u8];
    let mut chunk = k.clone();
    chunk.extend_from_slice(&s);
    // marker: 0b110 mm fff with mag = 2 bytes (mm = 1), frames = 2 (fff = 1).
    let marker = 0xc0 | (1 << 3) | 1;
    chunk.push(marker);
    chunk.extend_from_slice(&(k.len() as u16).to_le_bytes());
    chunk.extend_from_slice(&(s.len() as u16).to_le_bytes());
    chunk.push(marker);
    let frames = superframe_frames(&chunk);
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0], &k[..]);
    assert_eq!(frames[1], &s[..]);
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let f = d.decode(&chunk).unwrap().expect("the last frame is shown");
    assert!(f.planes[0].iter().all(|&v| v == 128));
    // Without an index the chunk is one frame.
    assert_eq!(superframe_frames(&k).len(), 1);
}

#[test]
fn profiles_1_and_3_are_refused_by_name() {
    // marker 10, profile low 1, high 0 -> profile 1.
    for byte in [0b1010_0000u8, 0b1011_0000] {
        match parse_uncompressed(&[byte, 0, 0, 0], &mut HeaderState::default()) {
            Err(Error::Unsupported(m)) => assert!(m.contains("profile 1/3")),
            other => panic!("{byte:08b}: {other:?}"),
        }
    }
}

#[test]
fn inter_frame_first_is_refused() {
    // marker 10, profile 0, show_existing 0, frame_type 1 (inter), show 1, error_res 0, ...
    let r = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(&[0b1000_0110, 0, 0, 0, 0, 0, 0, 0]);
    assert!(r.is_err());
}

// VP9INBANDCOLOUR (LEDGER SR379, AV1INBANDSIZE): the first key frame's color_space / color_range as H.273 code points
// (`vp9_core::header::header_codes`, what gneiss_pal's `colour_of` hands `Demuxer::fill_colour`). In `key_frame_8x8` the 3-bit
// color_space sits at bits 32-34 and color_range at bit 35 (profile 0); profile 2's ten_or_twelve_bit moves them one bit on.
fn vp9inbandcolour_patch(mut f: Vec<u8>, cs: u8, full: bool) -> Vec<u8> {
    f[4] = (f[4] & 0x0f) | (cs << 5) | ((full as u8) << 4);
    f
}

#[test]
fn vp9inbandcolour_header_codes_map_color_space() {
    use vp9_core::header::{colour_codes, header_codes};
    let base = key_frame_8x8(false);
    assert_eq!(header_codes(&base), Some((2, 2, 6, false)), "the builder's BT.601 studio");
    let bt709 = vp9inbandcolour_patch(base.clone(), 2, false);
    assert_eq!(header_codes(&bt709), Some((2, 2, 1, false)), "BT.709 -> matrix 1");
    assert_eq!(header_codes(&vp9inbandcolour_patch(base.clone(), 2, true)), Some((2, 2, 1, true)), "full range");
    assert_eq!(header_codes(&vp9inbandcolour_patch(base.clone(), 5, false)), Some((2, 2, 9, false)), "BT.2020 -> 9");
    assert_eq!(header_codes(&vp9inbandcolour_patch(base.clone(), 4, false)), Some((2, 2, 7, false)), "SMPTE 240 -> 7");
    assert_eq!(header_codes(&vp9inbandcolour_patch(base.clone(), 0, false)), None, "CS_UNKNOWN states nothing");
    assert_eq!((colour_codes(3, 0), colour_codes(6, 0), colour_codes(7, 1)), (Some((2, 2, 6, false)), None, Some((2, 2, 0, true))));
    // profile 2: color_space at bits 33-35 (the builder's 1 = BT.601)
    assert_eq!(header_codes(&key_frame_8x8(true)), Some((2, 2, 6, false)));
    // the patched frame still decodes, and the decoder's frame carries the same color_space
    let f = Decoder::with_budget(Budget::for_host_of(16 << 30)).decode(&bt709).unwrap().expect("shown");
    assert_eq!((f.color_space, f.color_range), (2, 0));
    assert!(f.planes[0].iter().all(|&v| v == 128));
    // a superframe: the first key frame of it states the colour
    let mut sf = bt709.clone();
    let n = bt709.len();
    assert!(n < 256);
    sf.extend_from_slice(&bt709);
    sf.extend_from_slice(&[0xc1, n as u8, n as u8, 0xc1]);
    assert_eq!(superframe_frames(&sf).len(), 2);
    assert_eq!(header_codes(&sf), Some((2, 2, 1, false)));
    assert_eq!(header_codes(&[0x00, 0x01]), None, "not a frame");
    println!("vp9inbandcolour: header_codes BT.709 -> 2/2/1, 2020 -> 9, unknown -> None; frame decodes");
}

// ── VP9INBANDSWITCH (LEDGER SR400; handlers.md §5 NLEPROBE-HDR's VP9-INBAND-SWITCH) ─────────────────────────────────────────────
// A two-key-frame splice: the decoder already re-reads color_config and the frame size at every key frame (`parse_uncompressed`
// -> `HeaderState`, `decode_frame` stamps each `FrameBuf`), so every presented `Frame` carries its own colour and size; this pins
// it. `key_frame_8x8`'s single 8x8 block codes identically for any size 1..=8 (mi_cols = mi_rows = 1), so the size bits
// (frame_width_minus_1 at bits 36-51, frame_height_minus_1 at 52-67, profile 0) are patched in place.
fn vp9inbandswitch_key(cs: u8, w: u32, h: u32) -> Vec<u8> {
    let mut f = vp9inbandcolour_patch(key_frame_8x8(false), cs, false);
    let mut put = |at: usize, v: u32, n: usize| {
        for i in 0..n {
            let (byte, bit) = ((at + i) / 8, 7 - (at + i) % 8);
            let b = (v >> (n - 1 - i)) & 1;
            f[byte] = (f[byte] & !(1 << bit)) | ((b as u8) << bit);
        }
    };
    put(36, w - 1, 16);
    put(52, h - 1, 16);
    f
}

/// The bool-coded bytes after the 14-byte uncompressed header (the compressed header, then the one tile) every
/// `vp9inbandswitch_key` carries; stria's `vp9inbandswitch_` KAT appends the same bytes to its own header.
const VP9INBANDSWITCH_TAIL: &[u8] = &[0, 0, 59, 0];

#[test]
fn vp9inbandswitch_second_key_frame_restates_colour_and_size() {
    use vp9_core::header::{colour_codes, header_codes};
    let (k709, k601) = (vp9inbandswitch_key(2, 8, 8), vp9inbandswitch_key(1, 6, 4));
    assert_eq!(&k709[12..14], &[0, 2], "header_size_in_bytes: the compressed header is the tail's first 2 bytes");
    assert_eq!(&k709[14..], VP9INBANDSWITCH_TAIL, "the bool-coded tail stria pins");
    assert_eq!(&k601[14..], VP9INBANDSWITCH_TAIL);
    assert_eq!((header_codes(&k709), header_codes(&k601)), (Some((2, 2, 1, false)), Some((2, 2, 6, false))));
    let mut d = Decoder::with_budget(Budget::for_host_of(16 << 30));
    let shown: Vec<_> = [k709.clone(), k601.clone(), vec![0b1000_1000], k709.clone()]
        .iter()
        .map(|c| d.decode(c).unwrap().expect("shown"))
        .collect();
    let got: Vec<_> = shown.iter().map(|f| (f.width, f.height, f.color_space, f.color_range)).collect();
    assert_eq!(got, vec![(8, 8, 2, 0), (6, 4, 1, 0), (6, 4, 1, 0), (8, 8, 2, 0)], "each key frame restates colour and size; show_existing re-presents its slot");
    assert_eq!((shown[1].plane_size(0), shown[1].plane_size(1)), ((6, 4), (3, 2)));
    assert!(shown[1].planes.iter().flatten().all(|&v| v == 128), "the 6x4 crop decodes mid-grey");
    let codes: Vec<_> = shown.iter().map(|f| colour_codes(f.color_space, f.color_range)).collect();
    assert_eq!(codes, vec![Some((2, 2, 1, false)), Some((2, 2, 6, false)), Some((2, 2, 6, false)), Some((2, 2, 1, false))]);
    println!("vp9inbandswitch: key 8x8 bt709 -> key 6x4 bt601 -> show_existing 6x4 bt601 -> key 8x8 bt709");
}
