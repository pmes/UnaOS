// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620, SR10621, SR10622): one hostile file a site of docs/dev/evidence/pixelsize/sites.txt, through the
//! entries every caller had before the budget, so the same file can be put beside an older decoder. Each is read in a child
//! under a memory ceiling (`sizes_kit`). What a file costs is counted: by the allocator here, by the steps of the decoders'
//! loops in `src/steps.rs`; the runner's clock is a minute and only stops a hang.

#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use pixel_core::{Animation, Error, Limit, decode_within, decode_first_frame_within, zlib_decompress};
use sizes_kit::{taken_by, within};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// Bits, least significant first.
#[derive(Default)]
struct Lsb(Vec<u8>, u32);
impl Lsb {
    fn put(&mut self, v: u32, n: u32) {
        for i in 0..n {
            if self.1 % 8 == 0 {
                self.0.push(0);
            }
            *self.0.last_mut().unwrap() |= ((v >> i & 1) as u8) << (self.1 % 8);
            self.1 += 1;
        }
    }
}

/// A zlib stream of `258 * k + 1` zero bytes: a literal, `k` matches of 13 bits (fixed Huffman), the end, its Adler-32 right.
fn zeros(k: usize) -> Vec<u8> {
    let mut o = Lsb::default();
    o.put(0b011, 3);
    o.put(0b0000_1100, 8); // literal 0: 00110000, first bit first
    for _ in 0..k {
        o.put(0b1010_0011, 8); // length 258: 11000101
        o.put(0, 5);
    }
    o.put(0, 7);
    let sum = ((258 * k + 1) % 65_521) as u32;
    [vec![0x78, 0x01], o.0, (sum << 16 | 1).to_be_bytes().to_vec()].concat()
}

#[test]
fn the_zero_stream_is_a_stream() {
    assert_eq!(zlib_decompress(&zeros(3), 1000).unwrap(), vec![0; 775]);
    assert_eq!(zlib_decompress(&zeros(3), 10).unwrap(), vec![0; 10]);
}

/// The TIFF strip's case (SR2066; still_core is not in this tree): 2,000 callers that each want one byte.
#[test]
fn a_strip_of_one_byte_does_not_inflate_half_a_gigabyte() {
    within("a_strip_of_one_byte_does_not_inflate_half_a_gigabyte", 60, 64, || zeros(2_000_000), |z| {
        for _ in 0..2000 {
            assert_eq!(zlib_decompress(z, 1).unwrap(), [0]);
        }
    });
}

#[test]
fn a_short_stream_is_not_given_a_gigabyte() {
    within("a_short_stream_is_not_given_a_gigabyte", 60, 16, || zeros(0), |z| {
        assert_eq!(zlib_decompress(z, 1 << 28).unwrap(), [0]);
    });
}

fn chunk(kind: &[u8; 4], d: &[u8]) -> Vec<u8> {
    let body = [&kind[..], d].concat();
    [&(d.len() as u32).to_be_bytes()[..], &body, &pixel_core::crc::crc32(&body).to_be_bytes()].concat()
}
fn png(w: u32, h: u32, middle: &[u8], idat: &[u8]) -> Vec<u8> {
    let ihdr = [&w.to_be_bytes()[..], &h.to_be_bytes(), &[8, 6, 0, 0, 0]].concat();
    [&[0x89, b'P', b'N', b'G', 13, 10, 26, 10][..], &chunk(b"IHDR", &ihdr), middle, &chunk(b"IDAT", idat), &chunk(b"IEND", &[])].concat()
}
/// One RGBA row of one pixel, deflated.
fn dot() -> Vec<u8> {
    pixel_core::deflate::compress(&[0, 1, 2, 3, 255]).unwrap()
}

#[test]
fn text_chunks_do_not_each_inflate_ten_megabytes() {
    let make = || png(1, 1, &chunk(b"zTXt", &[&b"k\0\0"[..], &zeros(40_000)].concat()).repeat(100), &dot());
    within("text_chunks_do_not_each_inflate_ten_megabytes", 60, 64, make, |b| {
        let (i, taken) = taken_by(|| decode_within(b, &pixel_core::Budget::for_host()).unwrap());
        assert_eq!(i.rgba, [1, 2, 3, 255]);
        assert!(taken < 40 << 20, "{taken} bytes of allocation");
    });
}

#[test]
fn profile_chunks_do_not_each_inflate_a_megabyte() {
    let make = || {
        let mut z = zeros(4_000);
        z.pop(); // no whole Adler-32: every one fails at its end
        png(1, 1, &chunk(b"iCCP", &[&b"k\0\0"[..], &z].concat()).repeat(1_000), &dot())
    };
    within("profile_chunks_do_not_each_inflate_a_megabyte", 60, 64, make, |b| {
        let (i, taken) = taken_by(|| decode_within(b, &pixel_core::Budget::for_host()).unwrap());
        assert_eq!(i.rgba, [1, 2, 3, 255]);
        assert!(taken < 40 << 20, "{taken} bytes of allocation");
    });
}

#[test]
fn a_png_that_cannot_hold_its_picture_is_not_given_its_buffer() {
    within("a_png_that_cannot_hold_its_picture_is_not_given_its_buffer", 60, 64, || png(8192, 8192, &[], &dot()), |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::Truncated));
    });
}

fn apng(side: u32, n: u32) -> Vec<u8> {
    let fctl = |seq: u32, side: u32| chunk(b"fcTL", &[&seq.to_be_bytes()[..], &side.to_be_bytes(), &side.to_be_bytes(), &[0; 8], &[0, 1, 0, 100, 0, 0]].concat());
    let head = [chunk(b"acTL", &[n.to_be_bytes(), [0; 4]].concat()), fctl(0, side)].concat();
    let mut b = png(side, side, &head, &pixel_core::deflate::compress(&vec![0; (side * (side * 4 + 1)) as usize]).unwrap());
    b.truncate(b.len() - 12); // IEND
    for i in 0..n - 1 {
        b.extend(fctl(i * 2 + 1, 1));
        b.extend(chunk(b"fdAT", &[&(i * 2 + 2).to_be_bytes()[..], &dot()].concat()));
    }
    b.extend(chunk(b"IEND", &[]));
    b
}

#[test]
fn png_frames_times_the_canvas_is_refused_by_name() {
    within("png_frames_times_the_canvas_is_refused_by_name", 60, 256, || apng(1024, 200), |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::OverBudget(Limit::Pixels)));
        assert_eq!(decode_first_frame_within(b, &pixel_core::Budget::for_host()).unwrap().width, 1024);
    });
}

/// `n` images of one stored index that each claim `w x h` over a canvas of 1 x 1.
fn gif_claims(w: u16, h: u16, n: usize) -> Vec<u8> {
    let one = [&[0x2C, 0, 0, 0, 0][..], &w.to_le_bytes(), &h.to_le_bytes(), &[0, 2, 2, 0x44, 1, 0]].concat();
    [&b"GIF89a\x01\0\x01\0\x80\0\0"[..], &[0, 0, 0, 255, 255, 255], &one.repeat(n), &[0x3B]].concat()
}

#[test]
fn a_gif_frame_costs_its_data_and_not_its_claim() {
    within("a_gif_frame_costs_its_data_and_not_its_claim", 60, 16, || gif_claims(1000, 65535, 2_000), |b| {
        let mut a = Animation::new_within(b, pixel_core::Budget::for_host()).unwrap();
        let mut n = 0;
        while let Some(f) = a.next_frame() {
            f.unwrap();
            n += 1;
        }
        assert_eq!(n, 2_000);
    });
}

fn seg(m: u8, b: &[u8]) -> Vec<u8> {
    [&[0xFF, m][..], &(b.len() as u16 + 2).to_be_bytes(), b].concat()
}
/// A one-component progressive frame whose one AC code is `0` = `symbol`.
fn progressive(side: u16, symbol: u8) -> Vec<u8> {
    let sof = [&[8][..], &side.to_be_bytes(), &side.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
    let dht = [&[0x10, 1][..], &[0; 15], &[symbol]].concat();
    [vec![0xFF, 0xD8], seg(0xDB, &[&[0][..], &[1; 64]].concat()), seg(0xC4, &dht), seg(0xC2, &sof)].concat()
}
/// `scans` AC scans of a `side`-square picture, each three end-of-band runs of 27,306 blocks in six bytes.
fn runs(side: u16, ah_al: u8, scans: usize) -> Vec<u8> {
    // 0 10101010101010, three times.
    let bits = "010101010101010".repeat(3) + "111";
    let data: Vec<u8> = bits.as_bytes().chunks(8).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 2).unwrap()).collect();
    let scan = [seg(0xDA, &[1, 1, 0, 1, 63, ah_al]), data].concat();
    [progressive(side, 0xE0), scan.repeat(scans), vec![0xFF, 0xD9]].concat()
}

#[test]
fn runs_of_empty_blocks_are_stepped_over() {
    within("runs_of_empty_blocks_are_stepped_over", 60, 128, || runs(2048, 0x00, 20_000), |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).unwrap().width, 2048);
    });
}

#[test]
fn refinements_that_say_nothing_are_counted() {
    within("refinements_that_say_nothing_are_counted", 60, 128, || runs(1024, 0x10, 20_000), |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::OverBudget(Limit::Work)));
    });
}

/// Found by the mutations: a baseline scan that names DC table 2, which no DHT made, and says Ah = 1.
#[test]
fn a_baseline_scan_without_its_table_is_refused() {
    let make = || {
        let sof = seg(0xC0, &[8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
        [vec![0xFF, 0xD8], seg(0xDB, &[&[0][..], &[1; 64]].concat()), sof, seg(0xDA, &[1, 1, 0x20, 0, 63, 0x10]), vec![0; 8], vec![0xFF, 0xD9]].concat()
    };
    within("a_baseline_scan_without_its_table_is_refused", 60, 16, make, |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::Malformed("missing huffman table")));
    });
}

#[test]
fn a_restart_interval_that_never_comes_ends_the_scan() {
    let make = || [progressive(4096, 0xE0), seg(0xDD, &[0, 1]), [seg(0xDA, &[1, 1, 0, 1, 63, 0]), vec![0x2A, 0xAA]].concat().repeat(2_000), vec![0xFF, 0xD9]].concat();
    within("a_restart_interval_that_never_comes_ends_the_scan", 60, 256, make, |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).unwrap().width, 4096);
    });
}

#[test]
fn a_profile_in_half_a_million_pieces() {
    let make = || [progressive(8, 0), seg(0xE2, b"ICC_PROFILE\0\x01\x01x").repeat(400_000), seg(0xDA, &[1, 1, 0, 1, 63, 0]), vec![0xFF, 0xD9]].concat();
    within("a_profile_in_half_a_million_pieces", 60, 64, make, |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).unwrap().width, 8);
    });
}

#[test]
fn a_qoi_that_cannot_hold_its_picture_is_not_given_its_buffer() {
    let make = || [&b"qoif"[..], &8192u32.to_be_bytes(), &8192u32.to_be_bytes(), &[4, 0], &[0xFD; 9], &[0, 0, 0, 0, 0, 0, 0, 1]].concat();
    within("a_qoi_that_cannot_hold_its_picture_is_not_given_its_buffer", 60, 64, make, |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::Truncated));
    });
}

fn riff(chunks: &[u8]) -> Vec<u8> {
    [&b"RIFF"[..], &(chunks.len() as u32 + 4).to_le_bytes(), b"WEBP", chunks].concat()
}
fn webp_chunk(kind: &[u8; 4], d: &[u8]) -> Vec<u8> {
    [&kind[..], &(d.len() as u32).to_le_bytes(), d, &[0][..d.len() % 2]].concat()
}
fn one_symbol(o: &mut Lsb, s: u32) {
    o.put(0b101, 3); // simple, one symbol, of 8 bits
    o.put(s, 8);
}
/// A VP8L head of `w x h`, no transform, no colour cache.
fn vp8l(w: u32, h: u32) -> Lsb {
    let mut o = Lsb::default();
    o.put(0x2F, 8);
    o.put(w - 1, 14);
    o.put(h - 1, 14);
    o.put(0b0000, 4);
    o.put(0b00, 2);
    o
}
/// A picture of one colour in no bits a pixel.
fn flat(w: u32, h: u32) -> Vec<u8> {
    let mut o = vp8l(w, h);
    o.put(0, 1); // one prefix group
    for s in [7, 7, 7, 255, 0] {
        one_symbol(&mut o, s);
    }
    o.0
}

#[test]
fn prefix_groups_are_counted_before_they_are_made() {
    let make = || {
        let mut o = vp8l(4, 4);
        o.put(1, 1); // prefix groups by a 1 x 1 entropy image, whose one pixel names group 4,095 (the decoder's most)
        o.put(0, 3);
        o.put(0, 1);
        for s in [255, 15, 0, 0, 0] {
            one_symbol(&mut o, s);
        }
        for _ in 0..4_096 * 5 {
            o.put(0b111, 3); // simple, two symbols
            o.put(0, 8);
            o.put(1, 8);
        }
        o.0.extend([0; 64]);
        riff(&webp_chunk(b"VP8L", &o.0))
    };
    // Any answer, but an answer: the tables are 20 MB.
    within("prefix_groups_are_counted_before_they_are_made", 60, 16, make, |b| {
        let _ = decode_within(b, &pixel_core::Budget::for_host());
    });
}

/// `n` frames whose headers say `hdr` and whose bitstreams say `real`, squared, after one honest frame of a pixel.
fn webp_frames(canvas: u32, hdr: u32, real: u32, n: usize) -> Vec<u8> {
    let u24 = |v: u32| v.to_le_bytes()[..3].to_vec();
    let vp8x = [&[2, 0, 0, 0][..], &u24(canvas - 1), &u24(canvas - 1)].concat();
    let anmf = |hdr: u32, real: u32| {
        let head = [u24(0), u24(0), u24(hdr - 1), u24(hdr - 1), u24(10), vec![0]].concat();
        webp_chunk(b"ANMF", &[head, webp_chunk(b"VP8L", &flat(real, real))].concat())
    };
    riff(&[webp_chunk(b"VP8X", &vp8x), webp_chunk(b"ANIM", &[0; 6]), anmf(1, 1), anmf(hdr, real).repeat(n)].concat())
}

#[test]
fn a_webp_frame_is_its_headers_size_before_it_is_decoded() {
    within("a_webp_frame_is_its_headers_size_before_it_is_decoded", 60, 800, || webp_frames(1, 1, 8192, 100), |b| {
        let (_, taken) = taken_by(|| {
            let mut a = Animation::new_within(b, pixel_core::Budget::for_host()).unwrap();
            while let Some(f) = a.next_frame() {
                assert_ne!(f.map(|_| ()), Err(Error::OutOfMemory));
            }
        });
        assert!(taken < 1 << 20, "{taken} bytes of allocation");
    });
}

#[test]
fn webp_frames_times_the_canvas_is_refused_by_name() {
    within("webp_frames_times_the_canvas_is_refused_by_name", 60, 256, || webp_frames(1024, 1, 1, 200), |b| {
        assert_eq!(decode_within(b, &pixel_core::Budget::for_host()).map(|i| i.width), Err(Error::OverBudget(Limit::Pixels)));
        assert_eq!(decode_first_frame_within(b, &pixel_core::Budget::for_host()).unwrap().width, 1024);
    });
}
