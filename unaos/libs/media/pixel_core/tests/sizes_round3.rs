// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! PIXELSIZE (LEDGER SR10620, SR10623, SR2067): what the second review left (P13, P15, P16).

#[path = "sizes_kit/mod.rs"]
mod sizes_kit;
use pixel_core::{Animation, Budget, decode_within, facts_of};
use sizes_kit::{taken_by, within};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

const MIB: usize = 1 << 20;

/// A CR2 of `n` directories in a chain, each naming the one strip at the file's end, `size` large if they say.
fn cr2(n: u32, size: Option<(u32, u32)>, strip: &[u8]) -> Vec<u8> {
    let ents = |at: u32| {
        let mut e = vec![(0x103u16, 3u16, 1u32, 6u32), (0x111, 4, 1, at), (0x117, 4, 1, strip.len() as u32), (0xC640, 3, 3, 12)];
        if let Some((w, h)) = size {
            e.splice(0..0, [(0x100, 4, 1, w), (0x101, 4, 1, h)]);
        }
        e
    };
    let one = 6 + 12 * ents(0).len() as u32;
    let at = 16 + n * one;
    let mut b = b"II*\0\x10\0\0\0CR\x02\0\0\0\xFF\xFF".to_vec();
    for i in 0..n {
        let e = ents(at);
        b.extend((e.len() as u16).to_le_bytes());
        for (tag, typ, count, v) in e {
            b.extend([&tag.to_le_bytes()[..], &typ.to_le_bytes(), &count.to_le_bytes(), &v.to_le_bytes()].concat());
        }
        b.extend(if i + 1 < n { 16 + (i + 1) * one } else { 0 }.to_le_bytes());
    }
    [b, strip.to_vec()].concat()
}

/// P13: 4 MiB of Huffman tables of one symbol, named by sixteen directories: the facts of it cost the first few of them.
#[test]
fn a_cr2_of_tables_costs_a_few_of_them() {
    let table = [&[0u8, 1][..], &[0; 15], &[0]].concat();
    let dht = [&[0xFF, 0xC4, 0xFF, 0xF2][..], &table.repeat(3640)].concat();
    let strip = [&[0xFF, 0xD8][..], &dht.repeat(63)].concat();
    within("a_cr2_of_tables_costs_a_few_of_them", 60, 64, || cr2(16, None, &strip), |b| {
        let (_, taken) = taken_by(|| facts_of(b));
        assert!(taken < MIB, "{taken} bytes of allocation");
    });
}

/// P16: the directory says 8 x 8 and the JPEG 65,535 x 8,191: the budget is the JPEG's.
#[test]
fn a_cr2_is_its_jpegs_size() {
    let table = [&[0u8, 1][..], &[0; 15], &[0]].concat();
    let seg = |m: u8, d: &[u8]| [&[0xFF, m][..], &(d.len() as u16 + 2).to_be_bytes(), d].concat();
    let strip = [vec![0xFF, 0xD8], seg(0xC4, &table), seg(0xC3, &[14, 0x1F, 0xFF, 0xFF, 0xFF, 1, 1, 0x11, 0]), seg(0xDA, &[1, 1, 0, 1, 0, 0]), vec![0; 64]].concat();
    within("a_cr2_is_its_jpegs_size", 60, 2048, || cr2(4, Some((8, 8)), &strip), |b| {
        let (r, taken) = taken_by(|| decode_within(b, &Budget::for_host()).map(|i| i.width));
        assert_eq!(r, Err(pixel_core::Error::TooLarge));
        assert!(taken < 4 * MIB, "{taken} bytes of allocation");
    });
}

/// P15: a screen of 8,192 x 8,192, and dots on it that each restore what was there: a dot costs a dot, and the whole play is held
/// to one limit of work.
#[test]
fn a_gif_of_dots_costs_its_dots() {
    let head = [&b"GIF89a"[..], &8192u16.to_le_bytes(), &8192u16.to_le_bytes(), &[0x80, 0, 0], &[0, 0, 0, 255, 255, 255]].concat();
    let dot = [&[0x21, 0xF9, 4, 3 << 2, 2, 0, 0, 0][..], &[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0]].concat();
    let make = |n| move || [&head[..], &dot.repeat(n), &[0x3B]].concat();
    within("a_gif_of_dots_costs_its_dots", 60, 600, make(500_000), |b| {
        let mut a = Animation::new_within(b, pixel_core::Budget::for_host()).unwrap();
        let ((n, end), taken) = taken_by(|| {
            let mut n = 0;
            loop {
                match a.next_frame() {
                    Some(Ok(_)) => n += 1,
                    end => return (n, end.map(|r| r.map(|_| ()))),
                }
            }
        });
        assert_eq!((n, end), (500_000, None));
        assert!(taken < 64 * MIB, "{taken} bytes copied");
    });
}
