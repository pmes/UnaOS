// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2068, SR2069): a font's counts and offsets that point many readers at the same few bytes, or at each other.
//! Each font is built from bytes here; the runner is demux_core's (`sizes_kit`: a child, a memory ceiling, a clock).

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use font_core::{Font, ShapeOptions};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn w(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn l(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
/// A font of `n` glyphs, 16 units to the em, over the tables given.
fn sfnt(n: u16, more: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let head = [l(&[0x1_0000, 0, 0, 0x5F0F_3CF5]), w(&[0, 16]), vec![0; 30], w(&[1, 0])].concat();
    let hhea = [vec![0; 34], w(&[1])].concat();
    let mut t: Vec<(&[u8; 4], Vec<u8>)> = vec![(b"head", head), (b"maxp", [l(&[0x1_0000]), w(&[n])].concat()), (b"hhea", hhea), (b"hmtx", vec![0; 4 + 2 * n as usize])];
    t.extend(more.iter().cloned());
    let mut dir = [l(&[0x1_0000]), w(&[t.len() as u16, 0, 0, 0])].concat();
    let mut at = 12 + 16 * t.len();
    let mut body = Vec::new();
    for (k, d) in &t {
        dir.extend([&k[..], &l(&[0, at as u32, d.len() as u32])].concat());
        at += d.len();
        body.extend(d);
    }
    [dir, body].concat()
}
/// A cmap of one format 12 subtable: `n` times the group (from, to, first glyph).
fn cmap(n: usize, g: [u32; 3]) -> (&'static [u8; 4], Vec<u8>) {
    let sub = [w(&[12, 0]), l(&[16 + 12 * n as u32, 0, n as u32]), l(&g).repeat(n)].concat();
    (b"cmap", [w(&[0, 1, 3, 10]), l(&[12]), sub].concat())
}
/// A GSUB whose DFLT language names `langs` features, all the one `ccmp`, which names `lookups`; every lookup is `lookup`.
fn gsub(langs: u16, lookups: &[u16], count: u16, lookup: &[u8]) -> (&'static [u8; 4], Vec<u8>) {
    let list = [w(&[count]), w(&vec![2 + 2 * count; count as usize]), lookup.to_vec()].concat();
    let scripts = 10 + list.len() as u16;
    let lang = [w(&[0, 0xFFFF, langs]), if langs == 1 { w(&[0]) } else { Vec::new() }].concat();
    let script = [w(&[1]), b"DFLT".to_vec(), w(&[8, 4, 0]), lang].concat();
    let features = [w(&[1]), b"ccmp".to_vec(), w(&[8, 0, lookups.len() as u16]), w(lookups)].concat();
    (b"GSUB", [w(&[1, 0, scripts, scripts + script.len() as u16, 10]), list, script, features].concat())
}
/// A Multiple substitution of glyph 1 by `n` of itself.
fn multiple(n: u16) -> Vec<u8> {
    [w(&[2, 0, 1, 8]), w(&[1, 8, 1, 14]), w(&[1, 1, 1]), w(&[n]), w(&vec![1; n as usize])].concat()
}
fn shaped(b: &[u8]) -> usize {
    font_core::shape(&Font::parse(b).unwrap(), "A", &ShapeOptions::default()).len()
}

/// The control: one glyph made two, through the same runner.
#[test]
fn a_small_substitution_is_shaped() {
    within("a_small_substitution_is_shaped", 10, 16, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0], 1, &multiple(2))]), |b| {
        assert_eq!(shaped(b), 2);
    });
}

// ---- SR2068: work or glyphs that grow as a power of the font's size ----

#[test]
#[ignore = "SR2068 open: a compound glyph's components are walked with no count across the levels"]
fn a_compound_of_compounds_is_bounded() {
    let make = || {
        let of = |g: u16| (0..40).map(|k| w(&[if k < 39 { 0x22 } else { 2 }, g, 0])).collect::<Vec<_>>().concat();
        let (mut glyf, mut loca) = (Vec::new(), vec![0u32, 0]);
        for g in 1..=8u16 {
            glyf.extend([w(&[0xFFFF, 0, 0, 0, 0]), of(g + 1)].concat());
            loca.push(glyf.len() as u32);
        }
        loca.push(glyf.len() as u32);
        sfnt(10, &[(b"glyf", glyf), (b"loca", l(&loca))])
    };
    within("a_compound_of_compounds_is_bounded", 10, 64, make, |b| {
        let _ = Font::parse(b).unwrap().glyph_path(1);
    });
}

#[test]
#[ignore = "SR2068 open: a Multiple substitution's output has no cap, lookup after lookup"]
fn one_letter_does_not_become_a_billion_glyphs() {
    within("one_letter_does_not_become_a_billion_glyphs", 10, 256, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0, 1, 2], 3, &multiple(1000))]), |b| {
        shaped(b);
    });
}

#[test]
#[ignore = "SR2068 open: nested contextual lookups have a depth but no count of the work"]
fn a_lookup_that_calls_itself_is_bounded() {
    let make = || {
        const R: usize = 200;
        let st = [w(&[3, 1, R as u16, 8 + 4 * R as u16]), w(&[0, 0]).repeat(R), w(&[1, 1, 1])].concat();
        sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0], 1, &[w(&[5, 0, 1, 8]), st].concat())])
    };
    within("a_lookup_that_calls_itself_is_bounded", 10, 64, make, |b| {
        shaped(b);
    });
}

#[test]
#[ignore = "SR2068 open: a glyph's points and its height in pixels multiply; only width by height is held"]
fn a_zigzag_of_small_units_is_bounded() {
    let make = || {
        const N: usize = 65_000;
        // Every point on the curve, x the same, y up and down by 32,767.
        let flags = [vec![0x01 | 0x10; 1], vec![0x01 | 0x10; N - 1]].concat();
        let ys: Vec<u8> = (0..N).flat_map(|k| (if k % 2 == 0 { 32_767i16 } else { -32_767 }).to_be_bytes()).collect();
        let mut g = [w(&[1, 0, 0, 1, 32_767, N as u16 - 1, 0]), flags, ys].concat();
        g.resize(g.len().next_multiple_of(2), 0);
        let len = g.len() as u32;
        sfnt(2, &[(b"glyf", g), (b"loca", l(&[0, 0, len]))])
    };
    within("a_zigzag_of_small_units_is_bounded", 10, 64, make, |b| {
        let _ = font_core::rasterize_glyph(&Font::parse(b).unwrap(), 1, 64.0, 0.0, 0.0);
    });
}

// ---- SR2069: many entries that name the same bytes ----

#[test]
#[ignore = "SR2069 open: a language may name one feature 65,535 times, and its lookups are listed each time"]
fn a_feature_named_twice_is_listed_once() {
    within("a_feature_named_twice_is_listed_once", 10, 256, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(65_535, &vec![0; 65_535], 1, &multiple(1))]), |b| {
        shaped(b);
    });
}

#[test]
#[ignore = "SR2069 open: overlapping cmap groups each list their whole range"]
fn overlapping_cmap_groups_are_listed_once() {
    within("overlapping_cmap_groups_are_listed_once", 10, 256, || sfnt(2, &[cmap(5000, [0, 0xFFFE, 1])]), |b| {
        let _ = Font::parse(b).unwrap().unicode_map();
    });
}

#[test]
#[ignore = "SR2069 open: 65,535 name records may each name the same 64 KiB"]
fn names_over_the_same_bytes_are_bounded() {
    let make = || {
        let n = 8000u16;
        sfnt(2, &[(b"name", [w(&[0, n, 6]), w(&[3, 1, 0x409, 1, 65_534, 0]).repeat(n as usize)].concat())])
    };
    within("names_over_the_same_bytes_are_bounded", 10, 256, make, |b| {
        let _ = font_core::name::records(&Font::parse(b).unwrap());
    });
}

#[test]
#[ignore = "SR2069 open: a glyph's box in pixels is widened by one without a check"]
fn a_path_past_the_integers_has_no_bitmap() {
    use font_core::OutlineSink;
    within("a_path_past_the_integers_has_no_bitmap", 5, 16, || 1e20f32.to_be_bytes().to_vec(), |b| {
        let far = f32::from_be_bytes(b.try_into().unwrap());
        let mut p = font_core::Path::new();
        p.move_to(0.0, 0.0);
        p.line_to(far, far);
        p.line_to(0.0, far);
        p.close();
        let _ = font_core::raster::rasterize_path_px(&p, 0.0, 0.0, Default::default());
    });
}
