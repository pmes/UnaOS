// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2067): a camera raw's stated size, slices and repeated entries against the bytes it holds. The first five are
//! the cloud seat's (b48f67835), un-ignored where the cures landed. The runner is pixel_core's `sizes_kit`.

#[path = "../../pixel_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use raw_core::cr2::Plan;
use raw_core::{Error, SliceSource, Source};
use sizes_kit::{taken_by, within};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A lossless JPEG head of one component whose one-bit code says `cat`, then `pad` bytes of zero.
fn ljpeg(wide: u16, high: u16, cat: u8, pad: usize) -> Vec<u8> {
    let dht = [&[0xFF, 0xC4, 0, 20, 0, 1][..], &[0; 15], &[cat]].concat();
    let sof = [&[0xFF, 0xC3, 0, 11, 14][..], &high.to_be_bytes(), &wide.to_be_bytes(), &[1, 1, 0x11, 0]].concat();
    [&[0xFF, 0xD8][..], &dht, &sof, &[0xFF, 0xDA, 0, 8, 1, 1, 0, 1, 0, 0], &vec![0; pad]].concat()
}

/// The control: a small frame with its bytes is read whole.
#[test]
fn a_small_frame_is_read() {
    within("a_small_frame_is_read", 10, 16, || ljpeg(16, 16, 0, 64), |b| {
        let mut rows = 0;
        Plan::new(b, b.len() as u64, None).unwrap().stream(&mut SliceSource(b), usize::MAX, |_, _| rows += 1).unwrap();
        assert_eq!(rows, 16);
    });
}

#[test]
fn a_frame_without_bytes_is_truncated() {
    within("a_frame_without_bytes_is_truncated", 5, 16, || ljpeg(65_535, 8191, 0, 0), |b| {
        let r = Plan::new(b, b.len() as u64, None).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| ()));
        assert_eq!(r, Err(Error::Truncated));
    });
}

#[test]
fn a_slice_does_not_hold_a_window_each() {
    within("a_slice_does_not_hold_a_window_each", 30, 64, || ljpeg(65_535, 1, 0, 128 << 10), |b| {
        let r = Plan::new(b, b.len() as u64, Some([65_534, 1, 1])).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| ()));
        assert_ne!(r, Err(Error::OutOfMemory), "the memory ran out before a cap spoke");
    });
}

#[test]
fn a_prediction_stays_in_its_type() {
    // The cloud's file has no data and is refused for that now: the same frame with the bits it states.
    within("a_prediction_stays_in_its_type", 60, 16, || ljpeg(8, 65_535, 16, 66_000), |b| {
        let mut rows = 0;
        Plan::new(b, b.len() as u64, None).and_then(|p| p.stream(&mut SliceSource(b), usize::MAX, |_, _| rows += 1)).unwrap();
        assert_eq!(rows, 65_535);
    });
}

fn ifd(ents: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    let mut o = (ents.len() as u16).to_le_bytes().to_vec();
    for &(tag, typ, n, v) in ents {
        o.extend([&tag.to_le_bytes()[..], &typ.to_le_bytes(), &n.to_le_bytes(), &v.to_le_bytes()].concat());
    }
    [o, vec![0; 4]].concat()
}
fn tiff(parts: &[Vec<u8>]) -> Vec<u8> {
    [b"II\x2a\0\x08\0\0\0".to_vec(), parts.concat()].concat()
}

#[test]
fn four_large_black_levels_have_a_mean() {
    within("four_large_black_levels_have_a_mean", 5, 16, || tiff(&[ifd(&[(0x7310, 4, 4, 26)]), vec![0xFF; 16]]), |b| {
        let _ = raw_core::parse(b);
    });
}

/// `n` EXIF pointers in IFD0, all to one IFD of `n` lens names, all of them one string of `len` bytes.
fn repeated(n: u32, len: u32) -> Vec<u8> {
    let exif = 8 + 6 + 12 * n;
    let text = exif + 6 + 12 * n;
    tiff(&[ifd(&vec![(34665, 4, 1, exif); n as usize]), ifd(&vec![(42036, 2, len, text); n as usize]), vec![b'x'; len as usize]])
}

/// 5,000 by 5,000 by 130 KB is an hour; 30 by 30 by 100 KB is 90 MB of strings, counted by the allocator and by no clock.
#[test]
fn a_repeated_exif_entry_is_read_once() {
    within("a_repeated_exif_entry_is_read_once", 60, 16, || repeated(30, 100_000), |b| {
        let (i, taken) = taken_by(|| raw_core::parse(b).unwrap());
        assert!(i.facts.lens.is_some());
        assert!(taken < 100_000, "{taken} bytes of allocation");
    });
}

#[test]
fn an_ifd_of_thousands_is_refused() {
    within("an_ifd_of_thousands_is_refused", 60, 16, || repeated(raw_core::MAX_ENTRIES as u32 + 1, 100), |b| {
        assert_eq!(raw_core::parse(b).unwrap_err(), Error::Malformed("IFD entries"));
    });
}

/// Every entry of IFD0 the private block of a Sony, each a decryption of a megabyte.
#[test]
fn a_private_block_is_decrypted_once() {
    let make = || {
        let n = 30;
        let private = 8 + 6 + 12 * n;
        let block = private + 6 + 36;
        tiff(&[ifd(&vec![(50740, 4, 1, private); n as usize]), ifd(&[(0x7200, 4, 1, block), (0x7201, 4, 1, 1 << 20), (0x7221, 4, 1, 7)]), vec![0; 1 << 20]])
    };
    within("a_private_block_is_decrypted_once", 60, 16, make, |b| {
        let (_, taken) = taken_by(|| raw_core::parse(b).unwrap());
        assert!(taken < 2 << 20, "{taken} bytes of allocation");
    });
}

/// How many bytes a strip is asked for: a sliced one is walked twice, never once a slice.
#[test]
fn a_sliced_strip_is_read_twice_at_most() {
    struct Counted<'a>(SliceSource<'a>, usize);
    impl Source for Counted<'_> {
        fn fetch(&mut self, off: u64, len: usize) -> Result<Vec<u8>, Error> {
            self.1 += len;
            self.0.fetch(off, len)
        }
    }
    within("a_sliced_strip_is_read_twice_at_most", 60, 64, || ljpeg(3100, 1000, 0, 400_000), |b| {
        let mut s = Counted(SliceSource(b), 0);
        Plan::new(b, b.len() as u64, Some([30, 100, 100])).unwrap().stream(&mut s, usize::MAX, |_, _| ()).unwrap();
        let windows = 31 * raw_core::decode::WIN;
        assert!(s.1 <= 2 * b.len() + windows, "{} bytes fetched of {}", s.1, b.len());
    });
}

/// A neutral of four numbers near 2^32: the products are wider than 64 bits.
#[test]
fn a_neutral_of_large_ratios_has_a_gain() {
    let m = u32::MAX;
    assert_eq!(raw_core::Wb::from_neutral([(m, m), (m, m), (m, m)]).unwrap().mul, [1024; 3]);
}

/// Found by the mutations below: a cRAW block whose largest and smallest are the same sample codes fifteen deltas, one more
/// than its sixteen bytes hold.
#[test]
fn a_craw_block_of_fifteen_deltas_is_read() {
    use raw_core::synth;
    let mut b = synth::arw(64, 32, &synth::ramp(64, 32), synth::Coding::Craw);
    let s = raw_core::parse(&b).unwrap().strip.unwrap();
    b[s.offset as usize..(s.offset + 16) as usize].fill(0);
    let strip = &b[s.offset as usize..(s.offset + s.len) as usize];
    assert_eq!(raw_core::RowDecoder::new(&s).unwrap().all(strip).unwrap()[0], 0);
}

/// Mutations of a file of each kind, parsed, decoded and developed: an answer each, no panic, and never more held than the
/// mosaic and its picture.
#[test]
fn mutated_raws() {
    use raw_core::synth::{self, Coding, Cr2Opts, NefCoding, Opts};
    within("mutated_raws", 120, 64, Vec::new, |_| {
        let m = synth::ramp_even(64, 32);
        let lv = [2048u16, 1024, 1024, 1536];
        let seeds = [
            synth::arw(64, 32, &synth::ramp(64, 32), Coding::Plain14),
            synth::arw(64, 32, &synth::ramp(64, 32), Coding::Craw),
            synth::arw_with(64, 32, &synth::grey(64, 32, lv), Coding::Plain14, Opts { preview: false, wb_rggb: Some(lv), ..Opts::default() }),
            synth::cr2(64, 32, &m, Cr2Opts { preview: true, slices: Some([1, 40, 24]) }),
            synth::nef(64, 32, &m, NefCoding::Lossless14),
            synth::nef(64, 32, &m, NefCoding::Curve12),
        ];
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut below = |n: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as usize % n.max(1)
        };
        let mut read = 0;
        for i in 0..6000 {
            let mut b = seeds[i % seeds.len()].clone();
            for _ in 0..1 + below(4) {
                let span = if below(2) == 0 { 400 } else { b.len() - 12 };
                let at = (8 + below(span)).min(b.len() - 5);
                match below(4) {
                    0 => b[at] ^= 1 << below(8),
                    1 => b[at] = [0, 1, 0x7F, 0x80, 0xFF][below(5)],
                    2 => b[at..at + 4].copy_from_slice(&[0u32, 1, 0xFFFF, 0x7FFF_FFFF, u32::MAX, 0x4000][below(6)].to_le_bytes()),
                    _ => b.truncate(at.max(12) + 4),
                }
                if b.len() < 40 {
                    break;
                }
            }
            let Ok(info) = raw_core::parse(&b) else { continue };
            let _ = (info.facts.exposure_text(), info.facts.taken(), info.facts.focal_mm(), info.facts.count());
            let Some(s) = info.strip else { continue };
            let Some(strip) = b.get(s.offset as usize..(s.offset + s.len) as usize) else { continue };
            let Ok(d) = raw_core::RowDecoder::open(&s, &mut SliceSource(strip)) else { continue };
            let Ok(mosaic) = d.all(strip) else { continue };
            let _ = raw_core::Tone::new(s.black, s.white, d.max_code).and_then(|t| raw_core::bilinear_rgba(&mosaic, d.width, d.height, &s.cfa, &t));
            let _ = raw_core::WbTone::with_matrix(s.black, s.white, d.max_code, info.wb.as_ref(), info.matrix.as_ref())
                .and_then(|t| raw_core::half_rgba(&mosaic, d.width, d.height, &s.cfa, &t));
            read += 1;
        }
        eprintln!("6000 files, {read} developed");
        assert!(read > 1000);
    });
}
