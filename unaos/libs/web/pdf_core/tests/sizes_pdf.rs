// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2073): a PDF's small pieces against the work they may ask for. The runner is svg_core's
//! `sizes_kit`. DOCSIZE (SR10655-SR10661) cured them and added the cases of `hostile`, each in a child of its own, under
//! `ROOM`: AETHER.ELF's.

#[path = "../../../media/svg_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
mod hostile;
use hostile::open::open;
use hostile::common;
use pdf_core::render::TextLog;
use sizes_kit::within;

#[global_allocator]
static A: sizes_kit::Capped = sizes_kit::Capped;

/// A document of one page with no cross-reference table, whose page draws form `levels`; each form draws the one below ten times.
fn forms(levels: usize) -> Vec<u8> {
    let mut s = format!("%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 9 9]/Resources<</XObject<</a {} 0 R>>>>/Contents 4 0 R>>endobj\n4 0 obj<</Length 5>>stream\n/a Do\nendstream endobj\n", 10 + levels);
    s += "10 0 obj<</Type/XObject/Subtype/Form/BBox[0 0 9 9]/Length 12>>stream\n0 0 9 9 re f\nendstream endobj\n";
    for i in 1..=levels {
        let body = "/a Do ".repeat(10);
        s += &format!("{} 0 obj<</Type/XObject/Subtype/Form/BBox[0 0 9 9]/Resources<</XObject<</a {} 0 R>>>>/Length {}>>stream\n{body}\nendstream endobj\n", 10 + i, 9 + i, body.len());
    }
    s += "trailer<</Root 1 0 R/Size 40>>\n%%EOF\n";
    s.into_bytes()
}

fn draw(b: &[u8]) -> Vec<u8> {
    let d = open(b).unwrap();
    d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()).unwrap().pixmap.data
}

/// The control: two levels of the same document are drawn.
#[test]
fn a_hundred_forms_are_drawn() {
    within("a_hundred_forms_are_drawn", 20, 64, || forms(2), |b| assert_eq!(draw(b)[..4], [0, 0, 0, 255]));
}

#[test]
fn a_form_of_forms_is_bounded() {
    within("a_form_of_forms_is_bounded", 10, 64, || forms(12), |b| {
        draw(b);
    });
}

#[test]
fn a_trailer_each_eight_bytes_is_linear() {
    within("a_trailer_each_eight_bytes_is_linear", 10, 64, || [&b"%PDF-1.4\n"[..], &b"trailer(".repeat(1 << 18)].concat(), |b| {
        let _ = open(b);
    });
}

fn segment(num: u8, ty: u8, refs: &[u8], data: &[u8]) -> Vec<u8> {
    [&[0, 0, 0, num, ty, (refs.len() as u8) << 5][..], refs, &[1], &(data.len() as u32).to_be_bytes(), data].concat()
}

fn pack(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (i, b)| v | (b - b'0') << (7 - i))).collect()
}

/// A page of 1,024 a side, a dictionary of one white symbol as large, and a text region that says it places `n` of them.
fn symbols(n: u32) -> Vec<u8> {
    let page = [&1024u32.to_be_bytes()[..], &1024u32.to_be_bytes(), &[0; 8], &[0, 0, 0]].concat();
    // Huffman: the height 1024 by table B.4, the width by B.2, the end of the class, 128 bytes of one-bit rows (T.6), then exports
    let first = pack(&format!("11111{:032b}111110{:032b}11111110{:08b}", 1024 - 76, 1024 - 75, 128 - 16));
    let dict = [&[0, 1][..], &1u32.to_be_bytes(), &1u32.to_be_bytes(), &first, &[0xFF; 128], &pack("0000000001")].concat();
    let text = [&1024u32.to_be_bytes()[..], &1024u32.to_be_bytes(), &[0; 8], &[0], &[0, 0x10], &n.to_be_bytes()].concat();
    [segment(0, 48, &[], &page), segment(1, 0, &[], &dict), segment(2, 6, &[1], &text)].concat()
}

/// The control: ten placements are drawn.
#[test]
fn ten_symbols_are_placed() {
    within("ten_symbols_are_placed", 20, 64, || symbols(10), |b| assert_eq!(common::host::jbig2(b, None).unwrap().w, 1024));
}

#[test]
fn a_text_region_is_held_to_its_bytes() {
    within("a_text_region_is_held_to_its_bytes", 10, 64, || symbols(u32::MAX), |b| {
        let _ = common::host::jbig2(b, None);
    });
}

/// The heap a case may use: `ROOM`'s 26 MiB and its page list, the file held twice, and what the caller makes of it.
const MIB: usize = 48;

fn case(name: &'static str) {
    within(name, 60, MIB, || hostile::cases().into_iter().find(|c| c.0 == name).unwrap().1(), hostile::exercise);
}

macro_rules! cases {
    ($($n:ident)*) => {
        const NAMES: &[&str] = &[$(stringify!($n)),*];
        $(#[test] fn $n() { case(stringify!($n)); })*
    };
}
cases! {
    a_dictionary_of_many_keys
    pages_that_share_their_contents
    a_length_that_names_a_string
    an_inline_length_that_names_a_string
    blocks_of_nothing
    a_category_that_is_not_there
    procedures_past_counting
    a_bomb_in_a_bomb
    a_run_length_bomb
    an_lzw_bomb
    a_fax_of_endless_rows
    a_jbig2_region_of_every_size
    a_jpx_of_tiny_tiles
    forms_of_forms
    groups_of_groups
    soft_masks_of_soft_masks
    type_3_glyphs_of_glyphs
    functions_of_functions
    a_tint_paid_for_each_pixel
    appearances_that_are_one
    a_value_that_holds_itself
    widgets_of_one_field
    titles_that_are_one
    a_page_as_large_as_it_says
    clips_the_size_of_the_page
    a_layer_for_each_square
    dashes_past_counting
    a_polygon_of_long_edges
    an_image_of_few_bytes
    inline_images_of_few_bytes
    a_jpeg_of_few_bytes
    a_shift_past_all_bits
    widths_past_the_last_cid
    a_difference_past_all_codes
    a_code_looked_for_in_every_range
    a_book_for_each_code
    a_name_for_each_code
    a_string_of_many_codes
}

#[test]
fn every_case_has_its_test() {
    let have: Vec<_> = hostile::cases().iter().map(|c| c.0).collect();
    assert_eq!(have, NAMES);
}

/// A file may say an object has the last number there is: saving it is not a table of four thousand million rows.
#[test]
fn a_save_is_as_long_as_its_objects() {
    within("a_save_is_as_long_as_its_objects", 60, MIB, Vec::new, |_| {
        for (name, b) in hostile::save_cases() {
            let d = open(&b).unwrap();
            let mut e = pdf_core::write::Edit::new(&d);
            let (x, y) = (e.add(pdf_core::Object::Int(1)), e.add(pdf_core::Object::Int(2)));
            assert!(x != y && x.num != u32::MAX && y.num != u32::MAX, "{name}");
            for s in [d.save(), e.save(), d.save_encrypted(b"", b"o", -4, pdf_core::crypt::Cipher::Aes256, &[7; 32])] {
                assert!(s.len() < 4000, "{name}: {} bytes", s.len());
                let r = open(&s).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                let a = r.catalog().unwrap().get(b"A").map(|o| r.get(o));
                assert_eq!(a, Some(pdf_core::Object::String(b"(the last one)"[1..13].to_vec())), "{name}");
            }
        }
    });
}
