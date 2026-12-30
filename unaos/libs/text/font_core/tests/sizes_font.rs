// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2068, SR2069): a font's counts and offsets that point many readers at the same few bytes, or at each other.
//! Each font is built from bytes here; the runner is `sizes_kit` (a child, a memory ceiling, a clock), a copy of demux_core's.

mod sizes_kit;
use font_core::hint::autofit::AutoHinter;
use font_core::{Font, ShapeOptions};
use sizes_kit::make::{cff, cmap12, fvar, glyf, l, sfnt, sfnt_em, stems, triangle, w, Table};
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A cmap of one format 12 subtable: `n` times the group (from, to, first glyph).
fn cmap(n: usize, g: [u32; 3]) -> Table {
    cmap12(&vec![g; n])
}
/// A GSUB whose DFLT language names `langs` features, all the one `ccmp`, which names `lookups`; every lookup is `lookup`.
fn gsub(langs: u16, lookups: &[u16], count: u16, lookup: &[u8]) -> Table {
    gsub_of(b"DFLT", b"ccmp", langs, lookups, count, lookup, &[])
}
/// The same for any script and feature, with a FeatureVariations table when `vary` is not empty.
fn gsub_of(script: &[u8; 4], feature: &[u8; 4], langs: u16, lookups: &[u16], count: u16, lookup: &[u8], vary: &[u8]) -> Table {
    let head = if vary.is_empty() { 10 } else { 14 };
    let list = [w(&[count]), w(&vec![2 + 2 * count; count as usize]), lookup.to_vec()].concat();
    let scripts = head + list.len() as u16;
    let lang = [w(&[0, 0xFFFF, langs]), if langs == 1 { w(&[0]) } else { Vec::new() }].concat();
    let script = [w(&[1]), script.to_vec(), w(&[8, 4, 0]), lang].concat();
    let features = [w(&[1]), feature.to_vec(), w(&[8, 0, lookups.len() as u16]), w(lookups)].concat();
    let at = scripts as usize + script.len();
    let vary_at = if vary.is_empty() { Vec::new() } else { l(&[(at + features.len()) as u32]) };
    (b"GSUB", [w(&[1, !vary.is_empty() as u16, scripts, at as u16, head]), vary_at, list, script, features, vary.to_vec()].concat())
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
    within("a_small_substitution_is_shaped", 2, 16, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0], 1, &multiple(2))]), |b| {
        assert_eq!(shaped(b), 2);
    });
}

// ---- SR2068: work or glyphs that grow as a power of the font's size ----

#[test]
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
    within("a_compound_of_compounds_is_bounded", 2, 64, make, |b| {
        let _ = Font::parse(b).unwrap().glyph_path(1);
    });
}

#[test]
fn one_letter_does_not_become_a_billion_glyphs() {
    within("one_letter_does_not_become_a_billion_glyphs", 2, 256, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0, 1, 2], 3, &multiple(1000))]), |b| {
        shaped(b);
    });
}

#[test]
fn a_lookup_that_calls_itself_is_bounded() {
    let make = || {
        const R: usize = 200;
        let st = [w(&[3, 1, R as u16, 8 + 4 * R as u16]), w(&[0, 0]).repeat(R), w(&[1, 1, 1])].concat();
        sfnt(2, &[cmap(1, [65, 65, 1]), gsub(1, &[0], 1, &[w(&[5, 0, 1, 8]), st].concat())])
    };
    within("a_lookup_that_calls_itself_is_bounded", 2, 64, make, |b| {
        shaped(b);
    });
}

#[test]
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
    within("a_zigzag_of_small_units_is_bounded", 2, 64, make, |b| {
        let _ = font_core::rasterize_glyph(&Font::parse(b).unwrap(), 1, 64.0, 0.0, 0.0);
    });
}

// ---- SR2069: many entries that name the same bytes ----

#[test]
fn a_feature_named_twice_is_listed_once() {
    within("a_feature_named_twice_is_listed_once", 2, 256, || sfnt(2, &[cmap(1, [65, 65, 1]), gsub(65_535, &vec![0; 65_535], 1, &multiple(1))]), |b| {
        shaped(b);
    });
}

#[test]
fn overlapping_cmap_groups_are_listed_once() {
    within("overlapping_cmap_groups_are_listed_once", 2, 256, || sfnt(2, &[cmap(5000, [0, 0xFFFE, 1])]), |b| {
        let _ = Font::parse(b).unwrap().unicode_map();
    });
}

#[test]
fn names_over_the_same_bytes_are_bounded() {
    let make = || {
        let n = 8000u16;
        sfnt(2, &[(b"name", [w(&[0, n, 6]), w(&[3, 1, 0x409, 1, 65_534, 0]).repeat(n as usize)].concat())])
    };
    within("names_over_the_same_bytes_are_bounded", 2, 256, make, |b| {
        let _ = font_core::name::records(&Font::parse(b).unwrap());
    });
}

#[test]
fn a_path_past_the_integers_has_no_bitmap() {
    use font_core::OutlineSink;
    within("a_path_past_the_integers_has_no_bitmap", 5, 16, || 1e20f32.to_be_bytes().to_vec(), |b| {
        let far = f32::from_be_bytes(b.try_into().unwrap());
        let mut p = font_core::Path::new();
        p.move_to(0.0, 0.0);
        p.line_to(far, far);
        p.line_to(0.0, far);
        p.close();
        let _ = font_core::raster::rasterize_path_px(&p, 16.0, 0.0, 0.0, Default::default());
    });
}

// ---- SR10610-SR10617: the same class, found by reading the rest of the crate ----

/// SR10611: a glyph past its budget is drawn as the missing glyph, not left out.
#[test]
fn a_glyph_past_its_budget_is_the_missing_glyph() {
    let make = || {
        let of = |g: u16, more: bool| w(&[if more { 0x22 } else { 2 }, g, 0]);
        let deep: Vec<Vec<u8>> = (1..=8u16).map(|g| [w(&[0xFFFF, 0, 0, 0, 0]), (0..40).flat_map(|k| of(g + 1, k < 39)).collect()].concat()).collect();
        let glyphs = [vec![triangle()], deep].concat();
        let mut loca = vec![0u32];
        glyphs.iter().for_each(|g| loca.push(loca.last().unwrap() + g.len() as u32));
        loca.push(*loca.last().unwrap());
        sfnt(10, &[(b"glyf", glyphs.concat()), (b"loca", l(&loca))])
    };
    within("a_glyph_past_its_budget_is_the_missing_glyph", 2, 64, make, |b| {
        let f = Font::parse(b).unwrap();
        let missing = font_core::rasterize_glyph(&f, 0, 32.0, 0.0, 0.0);
        assert!(missing.is_some());
        assert_eq!(font_core::rasterize_glyph(&f, 1, 32.0, 0.0, 0.0), missing);
    });
}

/// SR10613: 4,095 `gvar` tuples of no size, each reading the same bytes past it, over 65,535 points.
#[test]
fn tuples_over_the_same_bytes_are_bounded() {
    let make = || {
        const N: usize = 65_535;
        let flags = [0x01 | 0x08 | 0x10 | 0x20, 254].repeat(N / 255);
        let mut g = [w(&[1, 0, 0, 1, 1, N as u16 - 1, 0]), flags].concat();
        g.resize(g.len().next_multiple_of(4), 0);
        let heads = w(&[0, 0xA000, 0x4000]).repeat(4095);
        let v = [w(&[4095, 4 + heads.len() as u16]), heads, vec![0], vec![0xBF; 2 * 1025]].concat();
        let gvar = [w(&[1, 0, 1, 0]), l(&[32]), w(&[2, 1]), l(&[32, 0, 0, v.len() as u32]), v].concat();
        let [a, b] = glyf(&[], &g);
        sfnt(2, &[fvar(), a, b, (b"gvar", gvar)])
    };
    within("tuples_over_the_same_bytes_are_bounded", 2, 64, make, |b| {
        let f = Font::parse(b).unwrap();
        for wght in [600.0, 700.0, 800.0, 900.0] {
            let _ = f.with_variations(&[(*b"wght", wght)]).glyph_path(1);
        }
    });
}

/// SR10613: a row of 65,535 deltas, all of one region of 30,000 axes, for one advance.
#[test]
fn a_variation_region_of_many_axes_is_bounded() {
    let make = || {
        const AXES: usize = 30_000;
        let regions = [w(&[AXES as u16, 1]), vec![0; 6 * AXES]].concat();
        let data = [w(&[2, 0, 65_535]), vec![0; 2 * 65_535], vec![1; 2 * 65_535]].concat();
        let store = [w(&[1]), l(&[12]), w(&[1]), l(&[12 + regions.len() as u32]), regions, data].concat();
        sfnt(2, &[fvar(), (b"HVAR", [l(&[0x1_0000, 20, 0, 0, 0]), store].concat())])
    };
    within("a_variation_region_of_many_axes_is_bounded", 2, 64, make, |b| {
        let _ = Font::parse(b).unwrap().with_variations(&[(*b"wght", 900.0)]).advance(1);
    });
}

/// SR10614: 5,000 feature variation records over one set of 65,535 conditions, the last of which does not hold.
#[test]
fn feature_variations_over_one_set_are_bounded() {
    let make = || {
        const SETS: usize = 5000;
        const N: usize = 65_535;
        let set = 8 + 8 * SETS as u32;
        let (yes, no) = (2 + 4 * N as u32, 10 + 4 * N as u32);
        let at = [vec![yes; N - 1], vec![no]].concat();
        let conditions = [w(&[N as u16]), l(&at), w(&[1, 0, 0xC000, 0x4000]), w(&[1, 0, 0x4000, 0x4000])].concat();
        let vary = [w(&[1, 0]), l(&[SETS as u32]), l(&[set, 0]).repeat(SETS), conditions].concat();
        sfnt(2, &[cmap(1, [65, 65, 1]), gsub_of(b"DFLT", b"ccmp", 1, &[0], 1, &multiple(2), &vary)])
    };
    within("feature_variations_over_one_set_are_bounded", 2, 64, make, |b| {
        shaped(b);
    });
}

/// A contextual lookup of 30,000 subtables, all the same bytes: 8,000 rules, all one that does not match.
fn many_rules() -> Vec<u8> {
    const SUBS: u16 = 30_000;
    const RULES: u16 = 8000;
    let set = [w(&[RULES]), w(&[2 + 2 * RULES]).repeat(RULES as usize), w(&[2, 0, 999])].concat();
    let st = [w(&[1, 262, 128]), w(&[272]).repeat(128), w(&[2, 1, 1, 128, 0]), set].concat();
    [w(&[5, 0, SUBS]), w(&[6 + 2 * SUBS]).repeat(SUBS as usize), st].concat()
}

/// SR10614: the rules of a contextual lookup, in the shaper.
#[test]
fn rules_named_many_times_are_bounded() {
    // The script and feature lists of this font stand past 16 bits after the lookups, so the table is laid out by hand.
    let make = || sfnt(200, &[cmap(1, [65, 65, 1]), tail_lookup(b"DFLT", b"ccmp")]);
    within("rules_named_many_times_are_bounded", 2, 64, make, |b| {
        shaped(b);
    });
}

/// SR10614: the same rules, asked by the Indic shaper whether a consonant would change.
#[test]
fn rules_asked_of_a_consonant_are_bounded() {
    let make = || sfnt(200, &[cmap(1, [0x900, 0x97F, 1]), tail_lookup(b"dev2", b"blwf")]);
    within("rules_asked_of_a_consonant_are_bounded", 2, 64, make, |b| {
        let _ = font_core::shape(&Font::parse(b).unwrap(), "\u{915}\u{94D}\u{937}", &ShapeOptions::default());
    });
}

/// A GSUB of the one lookup [`many_rules`], the lookup list last.
fn tail_lookup(script: &[u8; 4], feature: &[u8; 4]) -> Table {
    let scripts = [w(&[1]), script.to_vec(), w(&[8, 4, 0, 0, 0xFFFF, 1, 0])].concat();
    let features = [w(&[1]), feature.to_vec(), w(&[8, 0, 1, 0])].concat();
    let at = 10 + scripts.len() as u16;
    (b"GSUB", [w(&[1, 0, 10, at, at + features.len() as u16]), scripts, features, w(&[1, 4]), many_rules()].concat())
}

/// SR10615: format 4 segments that all cover the same codes.
#[test]
fn overlapping_cmap_segments_are_listed_once() {
    let make = || {
        const N: usize = 8000;
        let sub = [w(&[4, 16 + 8 * N as u16, 0, 2 * N as u16, 0, 0, 0]), w(&vec![0xFFFE; N]), w(&[0]), w(&vec![0; N]), w(&vec![1; N]), w(&vec![0; N])].concat();
        sfnt(2, &[(b"cmap", [w(&[0, 1, 3, 1]), l(&[12]), sub].concat())])
    };
    within("overlapping_cmap_segments_are_listed_once", 2, 256, make, |b| {
        let m = Font::parse(b).unwrap().unicode_map();
        assert!(m.len() <= 0xFFFF && m.windows(2).all(|p| p[0].0 < p[1].0));
    });
}

/// SR10615: 60,000 names, no two alike, are told apart without comparing each with each.
#[test]
fn many_family_names_are_told_apart_in_time() {
    let make = || {
        // The strings are the records themselves: twelve bytes from any place hold a record's number.
        const N: u16 = 60_000;
        let rec = |i: u16| w(&[3, 1, i.wrapping_mul(40_503), 1, 12, i]);
        sfnt(2, &[(b"name", [w(&[0, N, 6]), (0..N).flat_map(rec).collect()].concat())])
    };
    within("many_family_names_are_told_apart_in_time", 2, 128, make, |b| {
        assert!(font_core::name::family_names(&Font::parse(b).unwrap()).len() > 40_000);
    });
}

/// SR10615: a collection says 4,294,967,295 faces in 16 bytes.
#[test]
fn a_collection_has_no_more_faces_than_offsets() {
    assert!(Font::face_count(&[&b"ttcf"[..], &l(&[0x1_0000, u32::MAX, 12])].concat()) <= 1);
}

/// SR10616: 8,000 coverage ranges over the same 32,767 glyphs, listed by the auto-hinter.
#[test]
fn coverage_ranges_over_the_same_glyphs_are_bounded() {
    let make = || {
        const N: u16 = 8000;
        let st = [w(&[1, 6, 1]), w(&[2, N]), w(&[0, 0x7FFE, 0]).repeat(N as usize)].concat();
        sfnt(2, &[cmap(1, [65, 122, 1]), gsub_of(b"latn", b"liga", 1, &[0], 1, &[w(&[1, 0, 1, 8]), st].concat(), &[])])
    };
    within("coverage_ranges_over_the_same_glyphs_are_bounded", 2, 256, make, |b| {
        let _ = AutoHinter::new(&Font::parse(b).unwrap());
    });
}

/// SR10836: the styles' closure over a lookup that calls itself 200 times, 8 deep.
#[test]
fn a_closure_over_a_lookup_that_calls_itself_is_bounded() {
    let make = || {
        const R: usize = 200;
        let st = [w(&[3, 1, R as u16, 8 + 4 * R as u16]), w(&[0, 0]).repeat(R), w(&[1, 1, 1])].concat();
        sfnt(2, &[cmap(1, [65, 122, 1]), gsub_of(b"latn", b"liga", 1, &[0], 1, &[w(&[5, 0, 1, 8]), st].concat(), &[])])
    };
    within("a_closure_over_a_lookup_that_calls_itself_is_bounded", 2, 64, make, |b| {
        let _ = AutoHinter::new(&Font::parse(b).unwrap());
    });
}

/// SR10836: an accented letter's substitutes: 8,000 ranges over the same 32,767 glyphs.
#[test]
fn substitutes_of_accented_letters_are_bounded() {
    let make = || {
        const N: u16 = 8000;
        let letters: Vec<[u32; 3]> = (65..=122).map(|c| [c, c, 1]).collect();
        let [a, b] = glyf(&[], &triangle());
        let st = [w(&[1, 6, 1]), w(&[2, N]), w(&[0, 0x7FFE, 0]).repeat(N as usize)].concat();
        sfnt(2, &[cmap12(&letters), a, b, gsub_of(b"latn", b"liga", 1, &[0], 1, &[w(&[1, 0, 1, 8]), st].concat(), &[])])
    };
    within("substitutes_of_accented_letters_are_bounded", 2, 256, make, |b| {
        let f = Font::parse(b).unwrap();
        let mut h = AutoHinter::new(&f);
        assert_eq!(h.style_name(&f, 1), "latn_dflt");
        let _ = h.hint(&f, 1, 16.0);
    });
}

/// SR10616: a reference letter of the small capitals style becomes a thousand glyphs, three times over.
#[test]
fn a_reference_letter_does_not_become_a_billion_glyphs() {
    let make = || {
        let letters: Vec<[u32; 3]> = (65..=122).map(|c| [c, c, 1]).collect();
        let [a, b] = glyf(&[], &triangle());
        sfnt(2, &[cmap12(&letters), a, b, gsub_of(b"latn", b"smcp", 1, &[0, 1, 2], 3, &multiple(1000), &[])])
    };
    within("a_reference_letter_does_not_become_a_billion_glyphs", 2, 256, make, |b| {
        let f = Font::parse(b).unwrap();
        let mut h = AutoHinter::new(&f);
        assert_eq!(h.style_name(&f, 1), "latn_smcp");
        let _ = h.hint(&f, 1, 16.0);
    });
}

/// SR10616: a CFF glyph of 99,000 counter masks, each a hint map of 96 stems.
#[test]
fn hint_maps_are_bounded() {
    let make = || {
        let masks = [[&[20u8][..], &[0xFF; 12]].concat().repeat(1000), vec![11]].concat();
        let g = [stems(), [32, 29].repeat(98), vec![149, 149, 21, 149, 149, 5, 14]].concat();
        // Blue zones enough for an initial map with edges in it.
        let blues = [[144; 14].to_vec(), vec![6], [144; 10].to_vec(), vec![7]].concat();
        sfnt_em(2, 1000, &[cff(&[vec![14], g], &[masks], &blues)])
    };
    within("hint_maps_are_bounded", 2, 64, make, |b| {
        let f = Font::parse(b).unwrap();
        for px in [12.0, 14.0, 16.0, 18.0] {
            let _ = font_core::hint::cff_hint::hint_cff(&f, 1, px);
        }
    });
}
