// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2066; its still_core part cured by SR2084): a TIFF's strips and tiles against the bytes they name. The runner is demux_core's `sizes_kit`.
#![cfg(feature = "tiff")]

#[path = "../../demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use sizes_kit::within;
use still_core::tiff;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A zlib stream of `258 * k + 1` zero bytes: one literal, then `k` matches of 13 bits each (fixed Huffman), its Adler-32 right.
fn zeros(k: usize) -> Vec<u8> {
    let (mut out, mut acc, mut n) = (vec![0x78, 0x01], 0u8, 0u32);
    let mut put = |out: &mut Vec<u8>, bits: &[u8]| {
        for &b in bits {
            acc |= b << n;
            n += 1;
            if n == 8 {
                out.push(acc);
                (acc, n) = (0, 0);
            }
        }
        n
    };
    put(&mut out, &[1, 1, 0, 0, 0, 1, 1, 0, 0, 0, 0]);
    for _ in 0..k {
        put(&mut out, &[1, 1, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0]);
    }
    let mut n = put(&mut out, &[0; 7]);
    while n != 0 {
        n = put(&mut out, &[0]);
    }
    let sum = ((258 * k + 1) % 65_521) as u32;
    out.extend((sum << 16 | 1).to_be_bytes());
    out
}

/// A grey 8-bit TIFF of `w` by `h` in `n` pieces (strips of one row, or tiles) that all name the same deflated bytes.
fn shared(w: u32, h: u32, tile: Option<(u32, u32)>, z: &[u8]) -> Vec<u8> {
    let n = match tile {
        Some((tw, th)) => w.div_ceil(tw) * h.div_ceil(th),
        None => h,
    };
    let mut e = vec![(256u16, w), (257, h), (258, 8), (259, 8), (262, 1)];
    let (at, len) = if tile.is_some() { (324u16, 325u16) } else { (273, 279) };
    match tile {
        Some((tw, th)) => e.extend([(322, tw), (323, th)]),
        None => e.push((278, 1)),
    }
    let entries = e.len() as u32 + 2;
    let lists = 8 + 2 + entries * 12 + 4;
    let data = lists + n * 8;
    let mut b = [&b"II\x2a\0"[..], &8u32.to_le_bytes(), &(entries as u16).to_le_bytes()].concat();
    let mut put = |t: u16, count: u32, v: u32| b.extend([&t.to_le_bytes()[..], &4u16.to_le_bytes(), &count.to_le_bytes(), &v.to_le_bytes()].concat());
    e.iter().for_each(|&(t, v)| put(t, 1, v));
    put(at, n, if n == 1 { data } else { lists });
    put(len, n, if n == 1 { z.len() as u32 } else { lists + n * 4 });
    b.extend([0; 4]);
    b.extend(data.to_le_bytes().repeat(n as usize));
    b.extend((z.len() as u32).to_le_bytes().repeat(n as usize));
    b.extend(z);
    b
}

/// The control: strips that share an honest row are read.
#[test]
fn a_small_shared_strip_is_read() {
    within("a_small_shared_strip_is_read", 10, 16, || shared(259, 4, None, &zeros(1)), |b| {
        assert_eq!(tiff::decode(b, &still_core::Budget::for_host()).unwrap().height, 4);
    });
}

#[test]
fn a_strip_of_one_byte_does_not_inflate_half_a_gigabyte() {
    within("a_strip_of_one_byte_does_not_inflate_half_a_gigabyte", 10, 64, || shared(1, 2000, None, &zeros(2_000_000)), |b| {
        assert_eq!(tiff::decode(b, &still_core::Budget::for_host()), Err(still_core::Error::Malformed("tiff strips over one another")));
    });
}

#[test]
fn a_tile_is_not_sixty_million_times_the_picture() {
    within("a_tile_is_not_sixty_million_times_the_picture", 10, 64, || shared(1, 1, Some((8192, 8192)), &zeros(270_000)), |b| {
        assert_eq!(tiff::decode(b, &still_core::Budget::for_host()).map(|i| (i.width, i.height)), Ok((1, 1)), "the padding is not undone");
    });
}

/// SR2084: each limit is asked, before anything is taken; a blank strip a thousand rows share is no fault.
#[test]
fn a_picture_is_held_to_each_limit() {
    let (b, host) = (shared(259, 1000, None, &zeros(1)), still_core::Budget::for_host());
    assert_eq!(tiff::decode(&b, &host).unwrap().height, 1000);
    for room in [still_core::Budget { max_pixels: 258_999, ..host }, still_core::Budget { max_bytes: 1_000_000, ..host }, still_core::Budget { max_work: 1 << 18, ..host }] {
        assert_eq!(tiff::decode(&b, &room), Err(still_core::Error::TooLarge), "{room:?}");
    }
}

// ---- SIZEREAD-2: the cure read again by another hand ----

/// A little-endian TIFF of the entries `e` (tag, type, count, value or offset) and then `rest`, which begins at `8 + 2 + 12 e + 4`.
fn tiff_of(e: &[(u16, u16, u32, u32)], rest: &[u8]) -> Vec<u8> {
    let mut b = [&b"II\x2a\0"[..], &8u32.to_le_bytes(), &(e.len() as u16).to_le_bytes()].concat();
    e.iter().for_each(|&(t, ty, n, v)| b.extend([&t.to_le_bytes()[..], &ty.to_le_bytes(), &n.to_le_bytes(), &v.to_le_bytes()].concat()));
    b.extend([0; 4]);
    b.extend(rest);
    b
}

/// A grey JPEG of 8 by 8, whole and small: one table of ones, one code for each of DC 0 and end of block.
const DOT: &[u8] = b"\xFF\xD8\xFF\xC0\0\x0B\x08\0\x08\0\x08\x01\x01\x11\0\xFF\xC4\0\x14\0\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xFF\xC4\0\x14\x10\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xFF\xDA\0\x08\x01\x01\0\0\x3F\0\x3F\xFF\xD9";

/// `side` by `side` pixels in tiles of 8 by 8 that all name [`DOT`], and JPEG tables (tag 347) of `pad` bytes that say nothing.
fn jpeg_tiles(side: u32, pad: usize) -> Vec<u8> {
    let n = side.div_ceil(8).pow(2);
    let mut tables = b"\xFF\xD8\xFF\xDB\0\x43\0".to_vec();
    tables.extend([1; 64]);
    for _ in 0..pad.div_ceil(65_537) {
        tables.extend(b"\xFF\xFE\xFF\xFF");
        tables.extend(vec![0; 65_533]);
    }
    tables.extend(b"\xFF\xD9");
    let at = 8 + 2 + 12 * 12 + 4;
    let (lens, tab) = (at + 4 * n, at + 8 * n);
    let dot = tab + tables.len() as u32;
    let rest = [dot.to_le_bytes().repeat(n as usize), (DOT.len() as u32).to_le_bytes().repeat(n as usize), tables.clone(), DOT.to_vec()].concat();
    let one = |t, v| (t, 4, 1, v);
    tiff_of(&[one(256, side), one(257, side), one(258, 8), one(259, 7), one(262, 1), one(277, 1), one(322, 8), one(323, 8), (324, 4, n, at), (325, 4, n, lens), (347, 7, tables.len() as u32, tab), one(284, 1)], &rest)
}

/// The control: tiles that share honest tables are read.
#[test]
fn tiles_that_share_their_tables_are_read() {
    within("tiles_that_share_their_tables_are_read", 30, 64, || jpeg_tiles(256, 0), |b| {
        assert_eq!(tiff::decode(b, &still_core::Budget::for_host()).map(|i| (i.width, i.rgba[0])), Ok((256, 128)));
    });
}

/// SR2107: 16 MiB of JPEG tables are copied and read again for each of 65,536 tiles of 8 by 8: a terabyte, of a file of 17 MB. The
/// budget's work counts what the tiles name and make, not the tables.
#[test]
#[ignore = "red: LEDGER SR2107"]
fn a_tables_bytes_are_counted_for_every_tile() {
    within("a_tables_bytes_are_counted_for_every_tile", 20, 128, || jpeg_tiles(2048, 16 << 20), |b| {
        let _ = tiff::decode(b, &still_core::Budget::for_host());
    });
}

/// SR2107: four million tiles of one pixel, and a directory of 60,000 entries gone over for each of them (the predictor's tag is looked
/// for at every tile, and is not there).
#[test]
#[ignore = "red: LEDGER SR2107"]
fn a_directory_is_not_gone_over_for_every_tile() {
    let make = || {
        let (side, extra) = (2000u32, 60_000);
        let n = side * side;
        let at = 8 + 2 + 12 * (extra + 11) + 4;
        let one = |t, v| (t, 4, 1, v);
        let mut e = vec![one(256, side), one(257, side), one(258, 8), one(259, 1), one(262, 1), one(277, 1), one(322, 1), one(323, 1), (324, 3, n, at), (325, 3, n, at), one(284, 1)];
        e.extend((0..extra).map(|_| one(65_000, 0)));
        tiff_of(&e, &1u16.to_le_bytes().repeat(n as usize)) // every tile: one byte, at 1
    };
    within("a_directory_is_not_gone_over_for_every_tile", 20, 128, make, |b| {
        let _ = tiff::decode(b, &still_core::Budget::for_host());
    });
}

/// SR2084, held: a picture whose last tiles hang over both edges, in planes and together, is read to the pixel, and a strip longer than the picture.
#[test]
fn tiles_over_the_edge_are_read() {
    let (w, h, tw, th) = (5u32, 7u32, 4u32, 4u32);
    let n = 4;
    // Tile k is all k + 1.
    let at = 8 + 2 + 12 * 11 + 4;
    let data = at + 8 * n;
    let rest: Vec<u8> = (0..n).flat_map(|k| (data + k * tw * th).to_le_bytes()).chain((0..n).flat_map(|_| (tw * th).to_le_bytes())).chain((0..n).flat_map(|k| vec![k as u8 + 1; (tw * th) as usize])).collect();
    let one = |t, v| (t, 4, 1, v);
    let b = tiff_of(&[one(256, w), one(257, h), one(258, 8), one(259, 1), one(262, 1), one(277, 1), one(284, 1), one(322, tw), one(323, th), (324, 4, n, at), (325, 4, n, at + 4 * n)], &rest);
    let i = tiff::decode(&b, &still_core::Budget::for_host()).unwrap();
    for y in 0..h {
        for x in 0..w {
            assert_eq!(i.rgba[((y * w + x) * 4) as usize] as u32, y / th * 2 + x / tw + 1, "{x} {y}");
        }
    }
    let strip = tiff_of(&[one(256, 3), one(257, 2), one(258, 8), one(259, 1), one(262, 1), one(277, 1), one(278, u32::MAX), one(273, 8 + 2 + 108 + 4), one(279, 6)], &[9; 6]);
    assert!(tiff::decode(&strip, &still_core::Budget::for_host()).unwrap().rgba.chunks(4).all(|p| p == [9, 9, 9, 255]));
    // BigTIFF (version 43) is no TIFF here: refused, never read as one.
    assert!(!tiff::is_tiff(b"II\x2b\0\x08\0\0\0\x10\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"));
    assert!(tiff::decode(b"II\x2b\0\x08\0\0\0\x10\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", &still_core::Budget::for_host()).is_err());
}
