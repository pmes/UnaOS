// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2073), the cloud seat's tests, and DOCSIZE's (SR10650) for every further road: an SVG picture against
//! the work it may ask for. Each picture is drawn in a child under a ceiling of memory and a clock, through the calls that
//! were there before it had a budget, so the tests are the same before the cure and after it.

mod hostile;
mod sizes_kit;
use hostile::cases;
use sizes_kit::within;
use svg_core::{Options, Svg};

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

fn draw(b: &[u8]) {
    let _ = Svg::parse(b).map(|s| s.render_rgba(16, 16, &Options::default()));
}

/// Drawn at its own size, with a decoder.
fn draw_whole(b: &[u8]) {
    let dec = |b: &[u8]| pixel_core::decode_first_frame_within(b, &pixel_core::Budget::for_host()).ok().map(|i| svg_core::DecodedImage { width: i.width as usize, height: i.height as usize, rgba: i.rgba });
    let opts = Options { image_decoder: Some(dec), ..Options::default() };
    let _ = Svg::parse(b).map(|s| s.render_rgba(s.size().0, s.size().1, &opts));
}

/// `levels` groups, each naming the one before it ten times.
fn uses(levels: usize) -> Vec<u8> {
    let mut s = String::from("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><defs><rect id='a0' width='9' height='9'/>");
    for i in 1..=levels {
        s += &format!("<g id='a{i}'>{}</g>", format!("<use href='#a{}'/>", i - 1).repeat(10));
    }
    s += &format!("</defs><use href='#a{levels}'/></svg>");
    s.into_bytes()
}

/// The control: two levels of the same picture are drawn.
#[test]
fn a_hundred_uses_are_drawn() {
    within("a_hundred_uses_are_drawn", 10, 32, || uses(2), |b| {
        let p = Svg::parse(b).unwrap().render_rgba(16, 16, &Options::default()).unwrap();
        assert_eq!(p[3], 255, "the square is drawn");
    });
}

#[test]
fn a_use_of_uses_is_bounded() {
    within("a_use_of_uses_is_bounded", 10, 64, || uses(12), draw);
}

#[test]
fn a_long_line_of_short_dashes_is_bounded() {
    let make = || b"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><path d='M0 5H9e6' stroke='red' stroke-dasharray='1e-6'/></svg>".to_vec();
    within("a_long_line_of_short_dashes_is_bounded", 10, 256, make, draw);
}

/// READFIX (SR10756; the cloud seat's SR2111): each attribute was looked for among all before it.
#[test]
fn a_tag_of_many_names_is_bounded() {
    let make = || format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9' {}><rect width='9' height='9'/></svg>", (0..200_000).map(|k| format!("a{k}='' ")).collect::<String>()).into_bytes();
    within("a_tag_of_many_names_is_bounded", 5, 512, make, |b| {
        // XML that is no picture, and a picture
        assert_eq!(svg_core::xml::Document::parse(b).map(|d| d.nodes.len()), Ok(3));
        let p = Svg::parse(b).unwrap().render_rgba(16, 16, &Options::default()).unwrap();
        assert_eq!(p[3], 255);
    });
}

/// A name written twice is an error however many others stand between.
#[test]
fn a_double_among_many_names_is_found() {
    let tag = |last: usize| format!("<a {}/>", (0..40).chain([last]).map(|k| format!("a{k}='' ")).collect::<String>()).into_bytes();
    assert!(svg_core::xml::Document::parse(&tag(40)).is_ok());
    for k in [0, 7, 39] {
        assert_eq!(svg_core::xml::Document::parse(&tag(k)).err(), Some(svg_core::xml::Error::Malformed("duplicate attribute")));
    }
}

macro_rules! bounded {
    ($($name:ident)*) => {
        $(#[test]
        fn $name() {
            let make = || cases().into_iter().find(|c| c.0 == stringify!($name)).unwrap().1;
            within(stringify!($name), 150, 560, make, draw_whole);
        })*

        /// No case is without its test.
        #[test]
        fn every_case_has_a_test() {
            let tests = [$(stringify!($name)),*];
            assert_eq!(cases().iter().map(|c| c.0).collect::<Vec<_>>(), tests);
        }
    };
}

bounded! {
    clip_of_clips mask_of_masks pattern_of_patterns marker_of_markers image_of_images svg_as_png_in_filter feimage_of_feimages
    dashes_that_never_end dash_list_times_subpaths curves_at_full_size round_joins zigzag path_of_letters markers_on_each_vertex
    layers_in_layers many_layers canvas_of_a_gigabyte pattern_tiles
    skewed_filter filter_results morphology turbulence kernel stitch offset_past_the_integers css_functions
    selectors a_value_for_every_node a_block_for_every_selector rules_times_nodes attributes bindings entities_declared one_long_entity entities_of_entities undrawn_children undrawn_children_of_a_clip
    languages a_path_for_every_node references_without_end
    paint_fallbacks gradient_stops transform_digits
    data_url_cut_in_a_letter brackets_the_wrong_way kernel_order_wraps image_point_past_the_integers
}
