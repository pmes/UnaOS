// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2066): a TIFF's strips and tiles against the bytes they name. The runner is demux_core's `sizes_kit`.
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
        assert_eq!(tiff::decode(b).unwrap().height, 4);
    });
}

#[test]
#[ignore = "SR2066 open: zlib_decompress inflates to 512 MiB past its cap, once per strip"]
fn a_strip_of_one_byte_does_not_inflate_half_a_gigabyte() {
    within("a_strip_of_one_byte_does_not_inflate_half_a_gigabyte", 10, 64, || shared(1, 2000, None, &zeros(2_000_000)), |b| {
        let _ = tiff::decode(b);
    });
}

#[test]
#[ignore = "SR2066 open: a tile's size is not held to the picture's"]
fn a_tile_is_not_sixty_million_times_the_picture() {
    within("a_tile_is_not_sixty_million_times_the_picture", 10, 64, || shared(1, 1, Some((8192, 8192)), &zeros(270_000)), |b| {
        let r = tiff::decode(b).map(|i| i.width);
        assert_ne!(r, Err(still_core::Error::OutOfMemory), "the memory ran out before a cap spoke");
    });
}
