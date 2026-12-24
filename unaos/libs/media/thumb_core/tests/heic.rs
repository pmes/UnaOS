// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-HEIC (LEDGER SR1680): a phone's photo as a thumbnail. The small picture stored in it is the final one when it
//! covers the box and has the photo's shape, turned as the photo is; else the photo is made tile by tile and must be what
//! the whole decode, made small, is. Every file is written here around gneiss_pal's hand-assembled pictures: no phone's
//! file is in the tree.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use common::{Probe, TestHost};
use demux_core::heif::build::{self, ItemSpec};
use gneiss_pal::dsp::image::{avif_kat, decode_heif, heic_kat};
use thumb_core::{Caps, Kind, Rgba, Thumb, Why, make, quick, scale};

const SMALL_BOX: Caps = Caps { box_w: 40, box_h: 40, ..Caps::HOST };

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
fn probe(b: Vec<u8>) -> Arc<Probe> {
    Probe::new(Arc::new(b), u64::MAX, flag())
}
/// What it shows and how many pictures were decoded for it.
fn shown(b: &[u8], caps: &Caps) -> (Thumb, u64) {
    let mut h = TestHost::new();
    let t = make(Kind::Picture, probe(b.to_vec()), caps, &flag(), &mut h);
    (t, h.decodes.load(Relaxed))
}
/// The whole photo decoded as Facet does, made small: what the tile by tile road must give.
fn whole(b: &[u8], caps: &Caps) -> Rgba {
    let i = decode_heif(b).unwrap();
    scale::into_box(i.width, i.height, &i.rgba, caps.box_w, caps.box_h).unwrap()
}
fn still(t: Thumb) -> Rgba {
    match t {
        Thumb::Still { pic, length_ns: None, .. } => pic,
        o => panic!("{o:?}"),
    }
}
/// A photo of `cols x rows` tiles of 64 x 48, flat and patterned ones in turn, cut to `w x h`; `props` are its own.
fn photo(cols: u8, rows: u8, w: u32, h: u32, props: Vec<Vec<u8>>, more: Vec<ItemSpec>, small: &[(u32, u32)]) -> Vec<u8> {
    let n = cols as u32 * rows as u32;
    let mut own = vec![build::ispe(w, h)];
    own.extend(props);
    let mut v = vec![ItemSpec { kind: *b"grid", data: build::grid_data(rows, cols, w, h), props: own, dimg: (2..n + 2).collect(), construction: 1 }];
    v.extend((0..n).map(|i| heic_kat::tile(i % 3 != 0, vec![])));
    v.extend(more);
    build::still_with_small(1, &v, small)
}
/// A small picture unlike the photo: the pattern alone, 64 x 48.
fn small() -> ItemSpec {
    heic_kat::tile(true, vec![])
}

#[test]
fn thumbheic_the_stored_picture_is_the_final_one() {
    let alone = decode_heif(&heic_kat::pcm_heic()).unwrap();
    for (angle, orientation) in [(0u8, 1u8), (1, 8), (2, 3), (3, 6)] {
        let f = photo(4, 4, 250, 190, vec![build::irot(angle)], vec![small()], &[(18, 1)]);
        let (t, decodes) = shown(&f, &SMALL_BOX);
        let Thumb::Stored { pic: p, .. } = t else { panic!("{t:?}") };
        // The photo's size decides the picture's; the small one is made that size, then turned.
        let (w, h) = if angle & 1 == 1 { scale::fitted(190, 250, 40, 40) } else { scale::fitted(250, 190, 40, 40) };
        assert_eq!((p.w, p.h), (w, h));
        let (sw, sh) = if angle & 1 == 1 { (h, w) } else { (w, h) };
        let s = scale::into_size(alone.width, alone.height, &alone.rgba, sw, sh).unwrap();
        assert_eq!(p.rgba, pixel_core::orient_rgba(s.w, s.h, &s.rgba, orientation).2, "turned {angle}");
        assert_eq!(decodes, 1, "the photo itself is left alone");
    }
    // A mirrored photo's small picture is mirrored with it (HEIF-IMIR SR1698).
    let f = photo(4, 4, 250, 190, vec![build::imir(1)], vec![small()], &[(18, 1)]);
    let Thumb::Stored { pic: p, .. } = shown(&f, &SMALL_BOX).0 else { panic!() };
    let s = scale::into_size(alone.width, alone.height, &alone.rgba, p.w, p.h).unwrap();
    assert_eq!(p.rgba, pixel_core::orient_rgba(s.w, s.h, &s.rgba, 2).2);
}

#[test]
fn thumbheic_only_a_stored_picture_that_will_do() {
    let square = build::clap((190, 1), (190, 1), (0, 1), (0, 1));
    let mut broken = small();
    broken.data.truncate(40);
    for (why, f, caps) in [
        ("there is none", photo(4, 4, 250, 190, vec![], vec![], &[]), SMALL_BOX),
        ("it is another picture's", photo(4, 4, 250, 190, vec![], vec![small()], &[(18, 2)]), SMALL_BOX),
        ("it does not cover the box", photo(4, 4, 250, 190, vec![], vec![small()], &[(18, 1)]), Caps::HOST),
        ("the photo was cut to another shape", photo(4, 4, 250, 190, vec![square], vec![small()], &[(18, 1)]), SMALL_BOX),
        ("it does not decode", photo(4, 4, 250, 190, vec![], vec![broken], &[(18, 1)]), SMALL_BOX),
    ] {
        assert!(still(shown(&f, &caps).0) == whole(&f, &caps), "{why}");
    }
}

#[test]
fn thumbheic_tile_by_tile_is_the_whole_made_small() {
    for (cols, rows, w, h, props) in [
        (2, 2, 120, 90, vec![]),
        (8, 6, 500, 280, vec![build::irot(3)]),
        (8, 6, 500, 280, vec![build::clap((301, 1), (201, 1), (-7, 1), (3, 1)), build::irot(1)]),
        (1, 9, 64, 432, vec![]),
        // HEIF-IMIR (SR1698): mirrored either way, before and after a turn and a cut.
        (4, 4, 250, 190, vec![build::imir(0)]),
        (4, 4, 250, 190, vec![build::irot(1), build::imir(1)]),
        (8, 6, 500, 280, vec![build::imir(1), build::clap((301, 1), (201, 1), (-7, 1), (3, 1)), build::irot(3)]),
    ] {
        let f = photo(cols, rows, w, h, props, vec![], &[]);
        for caps in [Caps::HOST, SMALL_BOX] {
            assert!(still(shown(&f, &caps).0) == whole(&f, &caps), "{w}x{h}: byte for byte");
        }
    }
    // One coded picture, no grid; and AVIF's codec, one picture and a grid.
    for f in [heic_kat::pcm_heic(), heic_kat::main10_heic(), avif_kat::pixi_avif(), avif_kat::white_avif(), avif_kat::grid_2x2_avif()] {
        assert_eq!(still(shown(&f, &Caps::HOST).0), whole(&f, &Caps::HOST));
    }
}

#[test]
fn thumbheic_reads_and_holds_only_what_it_shows() {
    // A phone's photo is megabytes: here 70 MB of padding, over every file cap.
    let mut f = photo(4, 4, 250, 190, vec![], vec![small()], &[(18, 1)]);
    let boxes = f.len() as u64;
    f.extend(build::bx(b"free", &vec![0; 70 << 20]));
    let src = probe(f);
    let t = make(Kind::Picture, src.clone(), &SMALL_BOX, &flag(), &mut TestHost::new());
    assert!(matches!(t, Thumb::Stored { .. }), "{t:?}");
    let read = src.bytes.load(Relaxed);
    println!("MEASURE {read} B in {} reads of a file whose boxes and pictures are {boxes} B", src.reads.load(Relaxed));
    assert!(read < 100 << 10, "{read}");
    assert_eq!(quick(Kind::Picture, src.clone(), &Caps::HOST, (40, 40), &flag()), None);
    assert_eq!(src.bytes.load(Relaxed) - read, 64, "nothing to show at once: known from its first bytes");

    // What a crop leaves out is not decoded, and one tile is held at a time.
    let f = photo(8, 6, 512, 288, vec![build::clap((64, 1), (48, 1), (0, 1), (0, 1))], vec![], &[]);
    let mut h = TestHost::new();
    still(make(Kind::Picture, probe(f), &Caps::HOST, &flag(), &mut h));
    assert_eq!(h.decodes.load(Relaxed), 4, "the four in the middle");
    assert!(h.held < 700 << 10, "{}", h.held);
}

#[test]
fn thumbheic_stops_within_a_tile() {
    let f = photo(8, 6, 512, 288, vec![], vec![], &[]);
    let fl = flag();
    let src = Probe::new(Arc::new(f), 12, fl.clone());
    let mut h = TestHost::new();
    assert_eq!(make(Kind::Picture, src.clone(), &Caps::HOST, &fl, &mut h), Thumb::Nothing(Why::Cancelled));
    assert_eq!(src.after.load(Relaxed), 0);
    assert!((1..12).contains(&h.decodes.load(Relaxed)));
}

#[test]
fn thumbheic_what_lies_shows_nothing() {
    let nothing = |f: &[u8], caps: &Caps, w: Why| assert_eq!(shown(f, caps).0, Thumb::Nothing(w));
    let grid = |cols: u8, rows: u8, w, h, dimg: Vec<u32>| {
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(rows, cols, w, h), props: vec![build::ispe(w, h)], dimg, construction: 1 };
        build::still(1, &[g, heic_kat::tile(false, vec![])])
    };
    nothing(&grid(2, 2, 120, 90, vec![2, 2, 2]), &Caps::HOST, Why::Unreadable); // a tile short
    nothing(&grid(2, 1, 120, 90, vec![2, 2]), &Caps::HOST, Why::Unreadable); // they do not cover it
    nothing(&grid(2, 1, 120, 40, vec![2, 9]), &Caps::HOST, Why::Unreadable); // one is not there
    nothing(&grid(1, 1, u32::MAX, u32::MAX, vec![2]), &Caps::HOST, Why::Unreadable);
    nothing(&grid(1, 1, 60, 40, vec![1]), &Caps::HOST, Why::NoPicture); // itself
    // A side past the scaler's, a picture past what any may hold, a coded item larger than a file may be.
    let long = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 70_000, 40), props: vec![], dimg: vec![2, 2], construction: 1 };
    let mut wide = heic_kat::tile(false, vec![]);
    wide.props[1] = build::ispe(40_000, 48);
    nothing(&build::still(1, &[long, wide]), &Caps::HOST, Why::TooLarge);
    nothing(&heic_kat::pcm_heic(), &Caps { max_pixels: 1 << 10, max_file: 4 << 10, ..Caps::HOST }, Why::TooLarge);
    nothing(&heic_kat::pcm_heic(), &Caps { max_file: 1 << 10, ..Caps::HOST }, Why::TooLarge);
    let jpeg = ItemSpec { kind: *b"jpeg", data: b"x".to_vec(), props: vec![build::ispe(1, 1)], ..Default::default() };
    nothing(&build::still(1, &[jpeg]), &Caps::HOST, Why::NoPicture);
    // Cut anywhere: a picture or none, never a panic.
    let f = photo(2, 2, 120, 90, vec![], vec![small()], &[(6, 1)]);
    for n in (0..f.len()).step_by(37) {
        assert!(matches!(shown(&f[..n], &SMALL_BOX).0, Thumb::Nothing(_)), "{n}");
    }
}

/// CARD-SIZE (LEDGER SR1785): the photo's size as shown, cut and turned, whichever picture stands for it.
#[test]
fn cardsize_a_photo_cut_and_turned() {
    let of = |b: Vec<u8>, caps: &Caps| match shown(&b, caps).0 {
        Thumb::Still { of, .. } => (false, of.unwrap()),
        Thumb::Stored { of, .. } => (true, of.unwrap()),
        o => panic!("{o:?}"),
    };
    assert_eq!(of(photo(4, 4, 250, 190, vec![build::irot(1)], vec![small()], &[(18, 1)]), &SMALL_BOX), (true, (190, 250)));
    let cut = build::clap((301, 1), (201, 1), (-7, 1), (3, 1));
    assert_eq!(of(photo(8, 6, 500, 280, vec![cut, build::irot(3)], vec![], &[]), &Caps::HOST), (false, (201, 301)));
    assert_eq!(of(heic_kat::pcm_heic(), &SMALL_BOX), (false, (64, 48)));
}

/// A phone's colours: Display P3's three, as its profile states them, and sRGB's curve.
fn p3() -> Vec<u8> {
    let curve = icc_core::kat::para(3, &[2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045]);
    icc_core::kat::matrix_trc_v2([[0.51512, 0.2412, -0.00105], [0.29198, 0.69225, 0.04189], [0.1571, 0.06657, 0.78407]], curve)
}

/// HEIF-ICC (SR1699): a tagged picture's thumbnail is its small picture in sRGB, whichever road made it.
#[test]
fn heificc_the_small_picture_is_converted() {
    let srgb = |mut p: Rgba, icc: &[u8]| {
        assert_eq!(icc_core::apply_icc_to_srgb(icc, &mut p.rgba), Ok(icc_core::Applied::Converted));
        p
    };
    let small_of = |b: &[u8]| match shown(b, &SMALL_BOX).0 {
        Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => pic,
        o => panic!("{o:?}"),
    };
    let of = |props: Vec<Vec<u8>>, stored: bool| {
        let (more, small): (_, &[(u32, u32)]) = if stored { (vec![small()], &[(18, 1)]) } else { (vec![], &[]) };
        photo(4, 4, 250, 190, props, more, small)
    };
    for stored in [false, true] {
        let (plain, tagged) = (small_of(&of(vec![build::irot(1)], stored)), small_of(&of(vec![build::irot(1), build::prof(&p3())], stored)));
        assert!(plain != tagged, "it shows");
        assert!(tagged == srgb(plain.clone(), &p3()), "stored: {stored}");
        // sRGB's own profile, and one that is not a profile, leave it alone.
        for icc in [icc_core::kat::srgb_v2(), b"not a profile".to_vec()] {
            assert!(small_of(&of(vec![build::irot(1), build::prof(&icc)], stored)) == plain);
        }
    }
    // Only the tiles say it; and one coded picture, no grid.
    let mut tiles = vec![ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 120, 48), props: vec![build::ispe(120, 48)], dimg: vec![2, 3], construction: 1 }];
    let without = [tiles.clone(), vec![heic_kat::tile(true, vec![]), heic_kat::tile(false, vec![])]].concat();
    tiles.extend([heic_kat::tile(true, vec![build::prof(&p3())]), heic_kat::tile(false, vec![build::prof(&p3())])]);
    assert!(small_of(&build::still(1, &tiles)) == srgb(small_of(&build::still(1, &without)), &p3()));
    let one = build::still(1, &[heic_kat::tile(true, vec![build::prof(&p3())])]);
    assert!(small_of(&one) == srgb(small_of(&heic_kat::pcm_heic()), &p3()));
    // Facet's decode names the profile and leaves the converting to its caller.
    assert_eq!((decode_heif(&one).unwrap().icc, decode_heif(&heic_kat::pcm_heic()).unwrap().icc), (Some(p3()), None));
    // Made small and then converted, against converted and then made small: what the cheap order costs.
    let mut full = decode_heif(&one).unwrap();
    icc_core::apply_icc_to_srgb(&p3(), &mut full.rgba).unwrap();
    let full = scale::into_box(full.width, full.height, &full.rgba, 40, 40).unwrap();
    let most = full.rgba.iter().zip(&small_of(&one).rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(most <= 8, "{most} of 255, on hard edges");
}

/// HEIF-NCLX-WIDE (SR1788): a photo that states its wide colours by code points and holds no profile, by every road, and
/// Facet's whole decode the same.
#[test]
fn heifnclx_wide_colours_without_a_profile() {
    let small_of = |b: &[u8]| match shown(b, &SMALL_BOX).0 {
        Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => pic,
        o => panic!("{o:?}"),
    };
    let to = |mut px: Vec<u8>| { icc_core::code_points_to_srgb(12, 13).unwrap().apply_rgba(&mut px); px };
    // The matrix is the same in both, so only the primaries differ.
    let (wide, plain) = (build::nclx(12, 13, 6, false), build::nclx(1, 13, 6, false));
    let grid = |own: &[&Vec<u8>], tile: &[&Vec<u8>]| {
        let own = [vec![build::ispe(120, 48)], own.iter().map(|&p| p.clone()).collect()].concat();
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 120, 48), props: own, dimg: vec![2, 3], construction: 1 };
        let t = |pattern| heic_kat::tile(pattern, tile.iter().map(|&p| p.clone()).collect());
        build::still(1, &[g, t(true), t(false)])
    };
    let one = |p: &Vec<u8>| build::still(1, &[heic_kat::tile(true, vec![p.clone()])]);
    let kept = |p: &Vec<u8>| photo(4, 4, 250, 190, vec![p.clone(), build::irot(1)], vec![small()], &[(18, 1)]);
    for (road, a, b) in [
        ("one picture", one(&plain), one(&wide)),
        ("a grid that says it", grid(&[&plain], &[]), grid(&[&wide], &[])),
        ("its tiles say it", grid(&[], &[&plain]), grid(&[], &[&wide])),
        ("the stored small picture", kept(&plain), kept(&wide)),
    ] {
        let (p, w) = (small_of(&a), small_of(&b));
        assert!(p.rgba != w.rgba && w.rgba == to(p.rgba), "{road}");
        let (p, w) = (decode_heif(&a).unwrap(), decode_heif(&b).unwrap());
        assert!(p.rgba != w.rgba && w.rgba == to(p.rgba), "{road}: Facet's");
    }
    // A profile beside them is what counts, once.
    let both = build::still(1, &[heic_kat::tile(true, vec![wide.clone(), build::prof(&p3())])]);
    let mut want = small_of(&one(&plain));
    icc_core::apply_icc_to_srgb(&p3(), &mut want.rgba).unwrap();
    assert!(small_of(&both) == want);
    assert!(decode_heif(&both).unwrap().rgba == decode_heif(&one(&plain)).unwrap().rgba, "Facet's caller runs the profile");
}

/// HEIF-HDR-TONE (LEDGER SR1830): a PQ or HLG photo by every road, by the peak it states wherever it states it, and Facet's
/// whole decode the same.
#[test]
fn heifhdr_by_every_road() {
    let small_of = |b: &[u8]| match shown(b, &SMALL_BOX).0 {
        Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => pic,
        o => panic!("{o:?}"),
    };
    let plain = build::nclx(1, 13, 6, false);
    let grid = |own: &[&Vec<u8>], tile: &[&Vec<u8>]| {
        let own = [vec![build::ispe(120, 48)], own.iter().map(|&p| p.clone()).collect()].concat();
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 120, 48), props: own, dimg: vec![2, 3], construction: 1 };
        let t = |pattern| heic_kat::tile(pattern, tile.iter().map(|&p| p.clone()).collect());
        build::still(1, &[g, t(true), t(false)])
    };
    let one = |p: &[&Vec<u8>]| build::still(1, &[heic_kat::tile(true, p.iter().map(|&p| p.clone()).collect())]);
    let kept = |p: &[&Vec<u8>]| {
        let props = p.iter().map(|&p| p.clone()).chain([build::irot(1)]).collect();
        photo(4, 4, 250, 190, props, vec![small()], &[(18, 1)])
    };
    let peak = build::clli(400, 90);
    for t in [16u16, 18] {
        let hdr = build::nclx(9, t, 6, false);
        let to = |mut px: Vec<u8>, c: Option<u16>| { assert!(icc_core::hdr_to_srgb(9, t, c, &mut px)); px };
        for (road, a, b, c) in [
            ("one picture", one(&[&plain]), one(&[&hdr]), None),
            ("and its peak", one(&[&plain]), one(&[&hdr, &peak]), Some(400)),
            ("a grid", grid(&[&plain], &[]), grid(&[&hdr, &peak], &[]), Some(400)),
            ("its tiles", grid(&[], &[&plain]), grid(&[], &[&hdr, &peak]), Some(400)),
            ("the grid says the one, its tiles the other", grid(&[&plain], &[]), grid(&[&hdr], &[&peak]), Some(400)),
            ("the stored small picture", kept(&[&plain]), kept(&[&hdr, &peak]), Some(400)),
        ] {
            let (p, h) = (small_of(&a), small_of(&b));
            assert!(p.rgba != h.rgba && h.rgba == to(p.rgba, c), "{road}, {t}");
            let (p, h) = (decode_heif(&a).unwrap(), decode_heif(&b).unwrap());
            assert!(p.rgba != h.rgba && h.rgba == to(p.rgba, c), "{road}, {t}: Facet's");
        }
        // A peak cut short says nothing, and the photo is shown; beside a profile the code points do not count.
        let cut = build::clli(400, 90)[..9].to_vec();
        let cut = [&9u32.to_be_bytes()[..], &cut[4..]].concat();
        assert!(small_of(&one(&[&hdr, &cut])) == small_of(&one(&[&hdr])));
        let mut want = small_of(&one(&[&plain]));
        icc_core::apply_icc_to_srgb(&p3(), &mut want.rgba).unwrap();
        assert!(small_of(&one(&[&hdr, &build::prof(&p3())])) == want);
    }
}

/// A photo in neither is the same to the bit as before HEIF-HDR-TONE: the digest is that of 722d082af's sources.
#[test]
fn heifhdr_leaves_every_other_photo_alone() {
    let mut all = 0xcbf2_9ce4_8422_2325u64;
    let mut take = |b: &[u8]| b.iter().for_each(|&x| all = (all ^ x as u64).wrapping_mul(0x0100_0000_01b3));
    let pairs = [None, Some((1, 13)), Some((1, 1)), Some((2, 2)), Some((9, 1)), Some((9, 14)), Some((12, 13)), Some((1, 4)), Some((1, 8)), Some((9, 7)), Some((10, 13)), Some((9, 17))];
    for p in pairs {
        let says: Vec<Vec<u8>> = p.map(|(p, t)| build::nclx(p, t, 6, false)).into_iter().collect();
        let own = [vec![build::ispe(120, 48)], says.clone()].concat();
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 120, 48), props: own, dimg: vec![2, 3], construction: 1 };
        for f in [
            build::still(1, &[heic_kat::tile(true, says.clone())]),
            build::still(1, &[g, heic_kat::tile(true, vec![]), heic_kat::tile(false, says.clone())]),
            photo(4, 4, 250, 190, [says.clone(), vec![build::irot(1)]].concat(), vec![small()], &[(18, 1)]),
        ] {
            match shown(&f, &SMALL_BOX).0 {
                Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => take(&pic.rgba),
                o => panic!("{o:?}"),
            }
            take(&decode_heif(&f).unwrap().rgba);
        }
    }
    assert_eq!(all, 0x3238_b7b5_e829_ac0c, "{all:#x}");
}

/// What eight bits cost a ten-bit photo: `HDR_TEN` holds the files and what Chromium showed of each patch.
#[test]
#[ignore = "a measurement over HDR_TEN's files"]
fn heifhdr_ten_bits_measure() {
    let d = std::path::PathBuf::from(std::env::var("HDR_TEN").expect("HDR_TEN: a folder"));
    for n in ["ten_1_13", "ten_9_16", "ten_9_18"] {
        let i = decode_heif(&std::fs::read(d.join(format!("{n}.avif"))).unwrap()).unwrap();
        let want = std::fs::read_to_string(d.join(format!("{n}.txt"))).unwrap();
        let mut off: Vec<(u8, usize, [u8; 3], Vec<u8>)> = want
            .split(' ')
            .enumerate()
            .map(|(k, v)| {
                let v: Vec<u8> = v.split(',').map(|c| c.parse().unwrap()).collect();
                let o = ((k / 32 * 8 + 4) * i.width as usize + k % 32 * 8 + 4) * 4;
                let got = [i.rgba[o], i.rgba[o + 1], i.rgba[o + 2]];
                ((0..3).map(|c| got[c].abs_diff(v[c])).max().unwrap(), k, got, v)
            })
            .collect();
        off.sort_by(|a, b| b.0.cmp(&a.0));
        let mean = off.iter().map(|o| o.0 as f64).sum::<f64>() / off.len() as f64;
        println!("MEASURE {n}: at most {} of 255, mean {mean:.2}, over 3: {}; worst patch {}: {:?} for {:?}", off[0].0, off.iter().filter(|o| o.0 > 3).count(), off[0].1, off[0].2, off[0].3);
    }
}

/// For Peter: an HDR photo as it was shown until now, and as it is: `HDR_PHOTO` into `HDR_FRAME`.
#[test]
#[ignore = "writes a frame for Peter"]
fn heifhdr_frame() {
    let b = std::fs::read(std::env::var("HDR_PHOTO").expect("HDR_PHOTO: an AVIF or HEIC in PQ or HLG")).unwrap();
    let h = demux_core::heif::parse_heif(&b).unwrap();
    let of = h.item(h.primary).unwrap();
    let (w, ht, was) = gneiss_pal::dsp::image::decode_heif_item(of, &h.data(&b, of).unwrap(), None).unwrap();
    let is = decode_heif(&b).unwrap().rgba;
    let line = |px: &[u8], y: u32| px[(y * w * 4) as usize..((y + 1) * w * 4) as usize].to_vec();
    let both: Vec<u8> = (0..ht).flat_map(|y| [line(&was, y), [255; 32].to_vec(), line(&is, y)].concat()).collect();
    let png = pixel_core::png::encode::encode_rgba(w * 2 + 8, ht, &both).unwrap();
    std::fs::write(std::env::var("HDR_FRAME").expect("HDR_FRAME: a PNG to write"), png).unwrap();
}

/// The same for a PNG with a profile: every picture's small one leaves by the one door.
#[test]
fn heificc_a_tagged_png() {
    let px: Vec<u8> = (0..64 * 48u32).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 5) as u8, 90, 255]).collect();
    let png = pixel_core::png::encode::encode_rgba(64, 48, &px).unwrap();
    let mut body = b"iCCPp\0\0".to_vec();
    body.extend(pixel_core::deflate::compress(&p3()).unwrap());
    let mut tagged = png[..33].to_vec();
    tagged.extend((body.len() as u32 - 4).to_be_bytes());
    let crc = pixel_core::png::encode::crc32(&body);
    tagged.extend(body);
    tagged.extend(crc.to_be_bytes());
    tagged.extend(&png[33..]);
    let (plain, got) = (still(shown(&png, &SMALL_BOX).0), still(shown(&tagged, &SMALL_BOX).0));
    let mut want = plain.rgba.clone();
    icc_core::apply_icc_to_srgb(&p3(), &mut want).unwrap();
    assert!(got.rgba == want && want != plain.rgba);
}

#[test]
#[ignore = "a measurement: what converting a small picture costs"]
fn heificc_cost() {
    let mut px = vec![90u8; 160 * 120 * 4];
    let mut t: Vec<u128> = (0..50).map(|_| { let t = std::time::Instant::now(); icc_core::apply_icc_to_srgb(&p3(), &mut px).unwrap(); t.elapsed().as_micros() }).collect();
    t.sort();
    println!("HEIFICC 160 x 120: {} us (median of 50; {} to {})", t[25], t[0], t[49]);
}

/// THUMB-GLANCE (LEDGER SR1831): a phone's photo says its size as shown, cut and turned, from its boxes; no picture decoded.
#[test]
fn thumbglance_a_photos_boxes_say_its_size() {
    let crop = build::clap((301, 1), (201, 1), (-7, 1), (3, 1));
    for f in [
        photo(4, 4, 250, 190, vec![], vec![small()], &[(18, 1)]),
        photo(4, 4, 250, 190, vec![build::irot(1)], vec![small()], &[(18, 1)]),
        photo(8, 6, 500, 280, vec![crop, build::irot(3)], vec![], &[]),
        heic_kat::pcm_heic(),
        avif_kat::grid_2x2_avif(),
    ] {
        let src = probe(f.clone());
        let g = thumb_core::glance(Kind::Picture, src.clone(), &SMALL_BOX, (40, 40), &flag());
        let (Thumb::Still { pic, of, .. } | Thumb::Stored { pic, of }) = shown(&f, &SMALL_BOX).0 else { panic!() };
        assert_eq!((g.size, g.first), (of, None));
        let (w, h) = of.unwrap();
        assert_eq!(scale::fitted(w, h, 40, 40), (pic.w, pic.h));
    }
}

/// HEIF-STREAM-COLOUR (LEDGER SR1834): a photo with no `colr` whose coded picture states wide or HDR colours is the picture it is
/// with a `colr` that says the same (Chromium's, measured: stream-colour.txt); any `colr`, even one that says "not said",
/// comes before it. By every road, and Facet's whole decode the same.
#[test]
fn heifstream_the_coded_pictures_own_colours() {
    let file = |n: &str| std::fs::read(format!("{}/tests/data/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let small_of = |b: &[u8]| match shown(b, &Caps::HOST).0 {
        Thumb::Still { pic, .. } | Thumb::Stored { pic, .. } => pic,
        o => panic!("{o:?}"),
    };
    let both = |b: &[u8]| {
        let (t, f) = (small_of(b), decode_heif(b).unwrap());
        assert_eq!((t.w, t.h), (f.width, f.height), "smaller than the box");
        assert!(t.rgba == f.rgba, "the thumbnail's road and Facet's");
        f.rgba
    };
    // AV1, its sequence header.
    for n in ["stream-9-16.avif", "stream-12-13.avif"] {
        let said = file(n);
        let i = said.windows(8).position(|w| w == b"colrnclx").unwrap();
        let with = |f: &dyn Fn(&mut [u8])| { let mut b = said.clone(); f(&mut b[i..]); b };
        let (alone, unsaid) = (with(&|b| b[..4].copy_from_slice(b"free")), with(&|b| b[8..12].copy_from_slice(&[0, 2, 0, 2])));
        let srgb = with(&|b| b[8..12].copy_from_slice(&[0, 1, 0, 13]));
        assert!(both(&alone) == both(&said) && both(&said) != both(&srgb), "{n}");
        assert!(both(&unsaid) == both(&srgb), "{n}: a box that says nothing is still what counts");
    }
    // HEVC, its VUI: the same pictures' bytes, one picture and a grid of them, and a stored small one.
    let tile = |n: &str, more: Vec<Vec<u8>>| {
        let b = file(n);
        let mut at: Vec<usize> = b.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
        at.push(b.len());
        let nals: Vec<&[u8]> = at.windows(2).map(|w| { let n = &b[w[0] + 3..w[1]]; &n[..n.len() - n.iter().rev().take_while(|&&x| x == 0).count()] }).collect();
        let kind = |n: &[u8]| n[0] >> 1 & 63;
        let sets: Vec<&[u8]> = nals.iter().copied().filter(|n| (32..=34).contains(&kind(n))).collect();
        let data = nals.iter().filter(|n| kind(n) < 32).flat_map(|n| [&(n.len() as u32).to_be_bytes()[..], *n].concat()).collect();
        ItemSpec { kind: *b"hvc1", data, props: [vec![build::hvcc(&build::hvcc_record(&sets)), build::ispe(64, 64)], more].concat(), ..Default::default() }
    };
    let one = |n: &str, more| build::still(1, &[tile(n, more)]);
    let grid = |n: &str, more: Vec<Vec<u8>>| {
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 120, 64), props: [vec![build::ispe(120, 64)], more].concat(), dimg: vec![2, 3], construction: 1 };
        build::still(1, &[g, tile(n, vec![]), tile(n, vec![])])
    };
    for (n, p, t, m) in [("vui-12-13-6.hevc", 12, 13, 6), ("vui-12-13-1.hevc", 12, 13, 1), ("vui-9-16-9.hevc", 9, 16, 9)] {
        let nclx = || vec![build::nclx(p, t, m, false)];
        assert!(both(&one(n, vec![])) == both(&one(n, nclx())), "{n}");
        assert!(both(&grid(n, vec![])) == both(&grid(n, nclx())), "{n}: a grid");
        assert!(both(&one(n, vec![])) != both(&one(n, vec![build::nclx(1, 13, m, false)])), "{n}: and it is another picture");
        assert!(both(&one(n, vec![build::nclx(2, 2, m, false)])) == both(&one(n, vec![build::nclx(1, 13, m, false)])), "{n}: the box comes first");
        // A profile comes before both.
        let tagged = one(n, vec![build::prof(&p3())]);
        let mut want = decode_heif(&one(n, vec![build::nclx(1, 13, m, false)])).unwrap().rgba;
        assert!(decode_heif(&tagged).unwrap().rgba == want, "{n}: Facet's caller runs the profile");
        icc_core::apply_icc_to_srgb(&p3(), &mut want).unwrap();
        assert!(small_of(&tagged).rgba == want, "{n}");
    }
    // HEVC's half is by likeness (Chromium shows no HEIC). Before SR1834 a photo with no `colr` had BT.601's matrix whatever its
    // VUI said, and sRGB's colours; one whose VUI says nothing still has.
    let silent = both(&one("vui-silent.hevc", vec![]));
    assert!(silent == both(&one("vui-silent.hevc", vec![build::nclx(2, 2, 2, false)])) && silent == both(&one("vui-silent.hevc", vec![build::nclx(1, 13, 6, false)])));
    assert!(both(&one("vui-12-13-1.hevc", vec![build::nclx(2, 2, 2, false)])) == silent, "the same samples: what this one was before");
    assert!(both(&one("vui-12-13-1.hevc", vec![])) != silent, "and is not now");
    // One that states sRGB, and the stored small picture of a photo that says nothing.
    assert!(both(&one("vui-1-13-6.hevc", vec![])) == both(&one("vui-1-13-6.hevc", vec![build::nclx(1, 13, 6, false)])));
    let kept = |n: &str| {
        let g = ItemSpec { kind: *b"grid", data: build::grid_data(1, 2, 128, 128), props: vec![build::ispe(128, 128)], dimg: vec![2, 3], construction: 1 };
        build::still_with_small(1, &[g, tile(n, vec![]), tile(n, vec![]), tile(n, vec![])], &[(4, 1)])
    };
    let stored = |n: &str| match shown(&kept(n), &SMALL_BOX).0 { Thumb::Stored { pic, .. } => pic.rgba, o => panic!("{o:?}") };
    let mut want = stored("vui-1-13-6.hevc");
    let plain = want.clone();
    icc_core::code_points_to_srgb(12, 13).unwrap().apply_rgba(&mut want);
    assert!(stored("vui-12-13-6.hevc") == want && want != plain, "the stored small picture");
}

/// HEIF-STREAM-PEAK (LEDGER SR1861): a photo's brightest light stated only in its coded picture (AV1's HDR_CLL metadata) changes nothing,
/// as in Chromium (measured: docs/dev/evidence/wave36-seat/matrixtrash/peak-rig/peak.txt); a `clli` box is what counts, and alone. By the
/// thumbnail's road and by Facet's.
#[test]
fn heifpeak_only_the_box_counts() {
    let b = std::fs::read(format!("{}/tests/data/stream-9-16.avif", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let h = demux_core::heif::parse_heif(&b).unwrap();
    let of = h.item(h.primary).unwrap();
    let (av1c, data, (w, ht)) = (of.av1c.clone().unwrap(), h.data(&b, of).unwrap(), of.ispe.unwrap());
    // Behind the sequence header (OBU type 1), before the picture.
    let coded = |cll: u16| {
        let obu = |at: usize| {
            assert_eq!(data[at] & 6, 2, "it says its size and has no extension");
            let n = data[at + 1..].iter().position(|b| b & 128 == 0).unwrap() + 1;
            let len = data[at + 1..at + 1 + n].iter().rev().fold(0usize, |v, b| v << 7 | (b & 127) as usize);
            (data[at] >> 3 & 15, at + 1 + n + len)
        };
        let (mut t, mut end) = obu(0);
        while t != 1 {
            (t, end) = obu(end);
        }
        let [a, b] = cll.to_be_bytes();
        [&data[..end], &[0x2a, 6, 1, a, b, a, b, 0x80], &data[end..]].concat()
    };
    let file = |data: &[u8], more: Vec<Vec<u8>>| {
        let props = [vec![build::av1c(&av1c), build::ispe(w, ht)], more].concat();
        build::avif(1, &[ItemSpec { kind: *b"av01", data: data.to_vec(), props, ..Default::default() }])
    };
    let both = |b: Vec<u8>| {
        let Thumb::Still { pic, .. } = shown(&b, &Caps::HOST).0 else { panic!() };
        assert!(pic.rgba == decode_heif(&b).unwrap().rgba, "the thumbnail's road and Facet's");
        pic.rgba
    };
    for colr in [vec![], vec![build::nclx(9, 16, 0, true)]] {
        let with = |data: &[u8], cll: Option<u16>| both(file(data, [colr.clone(), cll.map(|c| build::clli(c, 90)).into_iter().collect()].concat()));
        let none = with(&data, None);
        for c in [250, 400, 1000] {
            assert!(with(&coded(c), None) == none, "{c} nits in the picture alone");
        }
        for (boxed, other) in [(250, 1000), (400, 250)] {
            assert!(with(&data, Some(boxed)) != none, "a box counts");
            assert!(with(&coded(other), Some(boxed)) == with(&data, Some(boxed)), "and alone: {boxed} beside {other} in the picture");
        }
    }
}
