// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SIZEREAD (LEDGER SR2073): a PDF's small pieces against the work they may ask for. The runner is demux_core's
//! `sizes_kit`.

#[path = "../../../media/demux_core/tests/sizes_kit/mod.rs"]
mod sizes_kit;
use pdf_core::filters::jbig2;
use pdf_core::render::TextLog;
use pdf_core::Document;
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
    let d = Document::parse(b).unwrap();
    d.pages().unwrap()[0].render(&d, 72.0, &mut TextLog::default()).unwrap().pixmap.data
}

/// The control: two levels of the same document are drawn.
#[test]
fn a_hundred_forms_are_drawn() {
    within("a_hundred_forms_are_drawn", 20, 64, || forms(2), |b| assert_eq!(draw(b)[..4], [0, 0, 0, 255]));
}

#[test]
#[ignore = "SR2073 open: a form of forms is held to a depth of 16 and to no count, except for a thumbnail"]
fn a_form_of_forms_is_bounded() {
    within("a_form_of_forms_is_bounded", 10, 64, || forms(12), |b| {
        draw(b);
    });
}

#[test]
#[ignore = "SR2073 open: every trailer word of a broken file is read on to the file's end"]
fn a_trailer_each_eight_bytes_is_linear() {
    within("a_trailer_each_eight_bytes_is_linear", 10, 256, || [&b"%PDF-1.4\n"[..], &b"trailer(".repeat(1 << 18)].concat(), |b| {
        let _ = Document::parse(b);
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
    within("ten_symbols_are_placed", 20, 64, || symbols(10), |b| assert_eq!(jbig2::decode(b, None).unwrap().w, 1024));
}

#[test]
#[ignore = "SR2073 open: a text region places as many symbols as it says, on past the end of its bytes"]
fn a_text_region_is_held_to_its_bytes() {
    within("a_text_region_is_held_to_its_bytes", 10, 64, || symbols(u32::MAX), |b| {
        let _ = jbig2::decode(b, None);
    });
}
