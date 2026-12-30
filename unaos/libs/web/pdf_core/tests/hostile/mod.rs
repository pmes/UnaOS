// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! DOCSIZE (LEDGER SR10655-SR10661): the smallest documents that ask for the most, one for each road the reading of the
//! crate found, and [`exercise`], which does to a document everything a program does. Built here; no file is fetched.

#![allow(dead_code)]

#[path = "../common/mod.rs"]
pub mod common;
pub mod open;

use pdf_core::font::{Fallback, GlyphSink};
use pdf_core::{Document, Page};

/// A document with no cross-reference table: `objs` as they are, the catalog 1, its pages 2, the one page 3.
pub fn pdf(objs: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut b = b"%PDF-1.7\n".to_vec();
    for (n, o) in objs {
        b.extend(format!("{n} 0 obj").bytes());
        b.extend(o);
        b.extend(b"endobj\n");
    }
    b.extend(b"trailer<</Root 1 0 R/Size 99>>\n%%EOF\n");
    b
}

pub fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    [format!("<<{dict}/Length {}>>stream\n", data.len()).as_bytes(), data, b"\nendstream "].concat()
}

/// One page of `media` with `page` in its dictionary, `content`, and more objects.
pub fn one(media: &str, page: &str, content: &str, more: Vec<(u32, Vec<u8>)>) -> Vec<u8> {
    let mut v = vec![
        (1, b"<</Type/Catalog/Pages 2 0 R/AcroForm 90 0 R/Outlines 91 0 R/Dests 92 0 R>>".to_vec()),
        (2, b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec()),
        (3, format!("<</Type/Page/Parent 2 0 R/MediaBox[{media}]/Contents 4 0 R{page}>>").into_bytes()),
        (4, stream("", content.as_bytes())),
    ];
    v.extend(more);
    pdf(&v)
}

/// Objects 11..=10+levels, each `with(the one below)`.
fn tower(levels: u32, leaf: Vec<u8>, with: impl Fn(u32) -> Vec<u8>) -> Vec<(u32, Vec<u8>)> {
    let mut v = vec![(10, leaf)];
    v.extend((1..=levels).map(|i| (10 + i, with(9 + i))));
    v
}

/// zlib by the fixed code: what repeats after `period` bytes is copied, the rest is literal.
fn deflate(b: &[u8], period: usize) -> Vec<u8> {
    let (mut out, mut acc, mut n) = (vec![0x78, 1], 0u64, 0);
    let mut put = |out: &mut Vec<u8>, v: u32, bits: u32, huff: bool| {
        let v = if huff { v.reverse_bits() >> (32 - bits) } else { v };
        acc |= (v as u64) << n;
        n += bits;
        while n >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            n -= 8;
        }
    };
    put(&mut out, 3, 3, false);
    let mut i = 0;
    while i < b.len() {
        if i >= period && i + 258 <= b.len() && b[i..i + 258] == b[i - period..i - period + 258] {
            put(&mut out, 0b1100_0101, 8, true);
            // Distances 1 and 13: codes 0 and 7 (two bits more).
            match period {
                1 => put(&mut out, 0, 5, true),
                13 => {
                    put(&mut out, 7, 5, true);
                    put(&mut out, 0, 2, false);
                }
                _ => unreachable!(),
            }
            i += 258;
        } else {
            match b[i] as u32 {
                v @ 0..=143 => put(&mut out, 0x30 + v, 8, true),
                v => put(&mut out, 0x190 + v - 144, 9, true),
            }
            i += 1;
        }
    }
    put(&mut out, 0, 7, true);
    put(&mut out, 0, 7, false);
    let (mut a, mut c) = (1u32, 0u32);
    for &x in b {
        a = (a + x as u32) % 65521;
        c = (c + a) % 65521;
    }
    out.extend((c << 16 | a).to_be_bytes());
    out
}

/// [`deflate`] of what repeats after `period` bytes, by the distance code of 5 or 6 (one bit more: 0 for 5, 1 for 6).
fn deflate_dull(b: &[u8], period: usize) -> Vec<u8> {
    let (mut out, mut acc, mut n) = (vec![0x78, 1], 0u64, 0);
    let mut put = |out: &mut Vec<u8>, v: u32, bits: u32| {
        acc |= (v as u64) << n;
        n += bits;
        while n >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            n -= 8;
        }
    };
    let huff = |v: u32, bits: u32| v.reverse_bits() >> (32 - bits);
    put(&mut out, 3, 3);
    let mut i = 0;
    while i < b.len() {
        if i >= period && i + 258 <= b.len() {
            debug_assert_eq!(b[i], b[i - period]);
            put(&mut out, huff(0b1100_0101, 8), 8);
            put(&mut out, huff(4, 5), 5);
            put(&mut out, period as u32 - 5, 1);
            i += 258;
        } else {
            match b[i] as u32 {
                v @ 0..=143 => put(&mut out, huff(0x30 + v, 8), 8),
                v => put(&mut out, huff(0x190 + v - 144, 9), 9),
            }
            i += 1;
        }
    }
    put(&mut out, 0, 14);
    out
}

/// Everything a program does with a document: opens it, draws and reads its first pages, lists what it lists, saves it.
pub fn exercise(b: &[u8]) {
    let Ok(d) = open::open(b) else { return };
    look(&d, b);
}

pub fn look(d: &Document, b: &[u8]) {
    if let Ok(pages) = d.pages() {
        for p in pages.iter().take(3) {
            page(d, p);
        }
    }
    let _ = d.outlines();
    let _ = d.form();
    let _ = d.info();
    let _ = d.dest(b"a");
    for s in d.signatures(b).iter().take(3) {
        let _ = s.verify(d, b, None);
    }
}

pub fn page(d: &Document, p: &Page) {
    let _ = p.render(d, 72.0, &mut GlyphSink::new(d, Fallback::default()));
    let _ = p.text(d, &Fallback::default());
    let _ = p.annots(d);
}

/// (name, the document). Every one is wrong at 48f9cd707 (a hang, an abort, a panic, or gigabytes).
pub fn cases() -> Vec<(&'static str, Box<dyn Fn() -> Vec<u8>>)> {
    let mut v: Vec<(&'static str, Box<dyn Fn() -> Vec<u8>>)> = Vec::new();
    let sq = "0 0 99 99";
    // ---- the syntax
    v.push(("a_dictionary_of_many_keys", Box::new(move || {
        let mut s = String::from("<<");
        (0..120_000).for_each(|i| s += &format!("/{i:x} 0"));
        one(sq, "/Resources 10 0 R", "/a gs", vec![(10, (s + ">>").into_bytes())])
    })));
    v.push(("pages_that_share_their_contents", Box::new(move || {
        let pages: String = (0..3000).map(|i| format!("{} 0 R ", 100 + i)).collect();
        let mut o = vec![
            (1, b"<</Type/Catalog/Pages 2 0 R>>".to_vec()),
            (2, format!("<</Type/Pages/Kids[3 0 R {pages}]/Count 3001>>").into_bytes()),
            (3, b"<</Type/Page/MediaBox[0 0 9 9]/Contents 4 0 R>>".to_vec()),
            (4, stream("/Filter/FlateDecode", &deflate(&vec![b' '; 4 << 20], 1))),
        ];
        o.extend((0..3000).map(|i| (100 + i, b"<</Type/Page/MediaBox[0 0 9 9]/Contents 4 0 R>>".to_vec())));
        pdf(&o)
    })));
    v.push(("a_length_that_names_a_string", Box::new(move || {
        // Every stream says it ends where a string of two megabytes begins.
        let mut b = b"%PDF-1.4\n".to_vec();
        let to = 9 + 38_000 * 52;
        for i in 0..38_000 {
            let start = b.len() + format!("{:06} 0 obj<</Length {:08}>>stream\n", i + 5, 0).len();
            b.extend(format!("{:06} 0 obj<</Length {:08}>>stream\n\nendstream ", i + 5, to - start).bytes());
            assert!(b.len() < to);
        }
        b.resize(to, b' ');
        b.push(b'(');
        b.resize(b.len() + (2 << 20), b'a');
        b.extend(b")trailer<</Root 1 0 R>>");
        b
    })));
    v.push(("an_inline_length_that_names_a_string", Box::new(move || {
        let (one_, n) = (|l: usize| format!("BI /W 1 /H 1 /BPC 8 /CS /G /L {l:08} ID a EI "), 20_000);
        let len = one_(0).len();
        let mut s: String = (0..n).map(|i| one_((n - i) * len - (len - 5))).collect();
        s.push('(');
        s.push_str(&"a".repeat(2 << 20));
        one(sq, "", &s, vec![])
    })));
    v.push(("blocks_of_nothing", Box::new(move || {
        // Four empty blocks of the fixed code are five bytes: bits 0, 1 0, 0000000, over and over.
        let b = deflate_dull(&[0x02, 0x08, 0x20, 0x80, 0x00].repeat(800_000), 5);
        let s = stream("/Filter[/FlateDecode/FlateDecode]", &b);
        one(sq, "", "", vec![(11, s.clone()), (12, s.clone()), (13, s)]).replace_contents(b"[11 0 R 12 0 R 13 0 R]")
    })));
    v.push(("a_category_that_is_not_there", Box::new(move || {
        let keys: String = (0..20_000).map(|i| format!("/k{i} 0")).collect();
        let b = deflate_dull(&b"/a gs ".repeat(700_000), 6);
        one(sq, &format!("/Resources<<{keys}>>"), "", vec![]).replace_contents(&stream("/Filter/FlateDecode", &b))
    })));
    v.push(("procedures_past_counting", Box::new(move || {
        let keys: String = (0..60_000).map(|i| format!("/k{i} 0")).collect();
        let f = format!("<</Type/Font/Subtype/Type3/FontBBox[0 0 9 9]/FontMatrix[1 0 0 1 0 0]/FirstChar 97/LastChar 97/Widths[1]/Encoding<</Differences[97/a]>>/CharProcs<<{keys}>>>>");
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", &format!("BT /f 1 Tf ({}) Tj ET", "a".repeat(1 << 20)), vec![(10, f.into_bytes())])
    })));
    v.push(("a_bomb_in_a_bomb", Box::new(move || {
        let b = deflate(&deflate(&vec![0; 200 << 20], 1), 13);
        one(sq, "", "", vec![]).replace_contents(&stream("/Filter[/FlateDecode/FlateDecode]", &b))
    })));
    v.push(("a_run_length_bomb", Box::new(move || {
        let b = [129u8, 0].repeat(1_000_000);
        one(sq, "", "", vec![]).replace_contents(&stream("/Filter/RunLengthDecode", &b))
    })));
    v.push(("an_lzw_bomb", Box::new(move || {
        // Each code one byte longer than the one before, then the longest again and again.
        let (mut b, mut acc, mut n) = (Vec::new(), 0u32, 0);
        let codes = [256, 0].into_iter().chain(258..4096).chain(std::iter::repeat_n(4095, 27_000));
        for (i, c) in codes.enumerate() {
            let next = 257 + i.max(2) as u32;
            let w = (32 - next.min(4095).leading_zeros()).max(9);
            acc = acc << w | c;
            n += w;
            while n >= 8 {
                b.push((acc >> (n - 8)) as u8);
                n -= 8;
            }
            acc &= (1 << n) - 1;
        }
        one(sq, "", "", vec![]).replace_contents(&stream("/Filter/LZWDecode", &b))
    })));
    v.push(("a_fax_of_endless_rows", Box::new(move || {
        let b = [0u8; 64];
        one(sq, "/Resources<</XObject<</a 10 0 R>>>>", &"9 0 0 9 0 0 cm /a Do ".repeat(200), vec![(10, stream("/Subtype/Image/Width 8000/Height 8000/ImageMask true/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 8000/Rows 2000000000>>", &b))])
    })));
    v.push(("a_jbig2_region_of_every_size", Box::new(move || {
        let page = [&16000u32.to_be_bytes()[..], &16000u32.to_be_bytes(), &[0; 8], &[0, 0, 0]].concat();
        let b = [&[0, 0, 0, 0, 48, 0, 1][..], &(page.len() as u32).to_be_bytes(), &page].concat();
        one(sq, "/Resources<</XObject<</a 10 0 R>>>>", &"/a Do ".repeat(40), vec![(10, stream("/Subtype/Image/Width 9/Height 9/ImageMask true/Filter/JBIG2Decode", &b))])
    })));
    v.push(("a_jpx_of_tiny_tiles", Box::new(move || {
        let n = |v: u32| v.to_be_bytes();
        let siz = [&[0xFF, 0x4F, 0xFF, 0x51, 0, 41, 0, 0][..], &n(8000), &n(8000), &n(0), &n(0), &n(8000), &n(8000), &n(0), &n(0), &[0, 1, 7, 1, 1]].concat();
        let cod = [0xFF, 0x52, 0, 12, 0, 0, 0, 1, 0, 5, 0, 0, 0, 1];
        let qcd = [&[0xFF, 0x5C, 0, 19, 0x40][..], &[0x40; 16]].concat();
        let sot = [0xFF, 0x90, 0, 10, 0, 0, 0, 0, 0, 0, 0, 1, 0xFF, 0x93, 0, 0, 0xFF, 0xD9];
        let b = [&siz[..], &cod, &qcd, &sot].concat();
        one(sq, "/Resources<</XObject<</a 10 0 R>>>>", &"/a Do ".repeat(9), vec![(10, stream("/Subtype/Image/Width 9/Height 9/Filter/JPXDecode", &b))])
    })));
    // ---- what refers to something else
    let form = |body: &str, res: &str| stream(&format!("/Type/XObject/Subtype/Form/BBox[0 0 99 99]{res}"), body.as_bytes());
    v.push(("forms_of_forms", Box::new(move || {
        let t = tower(12, form("0 0 9 9 re f", ""), |i| form(&"/a Do ".repeat(10), &format!("/Resources<</XObject<</a {i} 0 R>>>>")));
        one(sq, "/Resources<</XObject<</a 22 0 R>>>>", "/a Do", t)
    })));
    v.push(("groups_of_groups", Box::new(move || {
        let g = "/Group<</S/Transparency>>";
        let t = tower(9, form("0 0 9 9 re f", g), |i| form(&"/a Do ".repeat(10), &format!("{g}/Resources<</XObject<</a {i} 0 R>>>>")));
        one("0 0 900 900", "/Resources<</XObject<</a 19 0 R>>>>", "/a Do", t)
    })));
    v.push(("soft_masks_of_soft_masks", Box::new(move || {
        let g = "/Group<</S/Transparency/CS/DeviceGray>>";
        let t = tower(9, form("0 0 9 9 re f", g), |i| form(&"/a gs 0 0 9 9 re f ".repeat(10), &format!("{g}/Resources<</ExtGState<</a<</SMask<</S/Luminosity/G {i} 0 R>>>>>>>>")));
        one("0 0 500 500", "/Resources<</ExtGState<</a<</SMask<</S/Luminosity/G 19 0 R>>>>>>>>", "/a gs 0 0 9 9 re f", t)
    })));
    v.push(("type_3_glyphs_of_glyphs", Box::new(move || {
        let font = |i: u32| format!("<</Type/Font/Subtype/Type3/FontBBox[0 0 9 9]/FontMatrix[1 0 0 1 0 0]/FirstChar 97/LastChar 97/Widths[1]/Encoding<</Differences[97/a]>>/CharProcs<</a {i} 0 R>>/Resources<</Font<</f {} 0 R>>>>>>", i.saturating_sub(1).max(20) + 30).into_bytes();
        let glyph = |i: u32| stream("", if i == 20 { String::from("0 0 1 1 re f") } else { "BT /f 1 Tf (aaaaaaaaaa) Tj ET ".into() }.as_bytes());
        let mut o: Vec<(u32, Vec<u8>)> = (20..=32).map(|i| (i, glyph(i))).collect();
        o.extend((20..=32).map(|i| (30 + i, font(i))));
        one(sq, "/Resources<</Font<</f 62 0 R>>>>", "BT /f 1 Tf (a) Tj ET", o)
    })));
    v.push(("functions_of_functions", Box::new(move || {
        let t = tower(8, b"<</FunctionType 2/N 1/Domain[0 1]>>".to_vec(), |i| {
            let fs = format!("{i} 0 R ").repeat(10);
            format!("<</FunctionType 3/Domain[0 1]/Functions[{fs}]/Bounds[.1 .2 .3 .4 .5 .6 .7 .8 .9]/Encode[{}]>>", "0 1 ".repeat(10)).into_bytes()
        });
        one(sq, "/Resources<</Shading<</a<</ShadingType 2/ColorSpace/DeviceGray/Coords[0 0 9 9]/Function 18 0 R>>>>>>", "/a sh", t)
    })));
    v.push(("a_tint_paid_for_each_pixel", Box::new(move || {
        let f = stream("/FunctionType 4/Domain[0 1 0 1]/Range[0 1]", format!("{{{} pop}}", "dup sin cos pop ".repeat(2000)).as_bytes());
        let img = stream("/Subtype/Image/Width 1500/Height 1500/BitsPerComponent 8/ColorSpace[/DeviceN[/a/b]/DeviceGray 11 0 R]", b"");
        one(sq, "/Resources<</XObject<</a 10 0 R>>>>", "/a Do", vec![(10, img), (11, f)])
    })));
    v.push(("appearances_that_are_one", Box::new(move || {
        let list = "11 0 R ".repeat(4000);
        let annot = b"<</Subtype/Stamp/Rect[0 0 9 9]/AP<</N 10 0 R>>>>".to_vec();
        one(sq, &format!("/Annots[{list}]"), "", vec![(10, form(&" ".repeat(500_000), "")), (11, annot)])
    })));
    v.push(("a_value_that_holds_itself", Box::new(move || one(sq, "/Annots[10 0 R]", "", vec![
        (10, b"<</Subtype/Widget/T(a)/FT/Tx/Rect[0 0 9 9]/V 11 0 R>>".to_vec()),
        (11, b"[11 0 R]".to_vec()),
    ]))));
    v.push(("widgets_of_one_field", Box::new(move || {
        let w: String = (0..6000).map(|i| format!("{} 0 R ", 100 + i)).collect();
        let mut o = vec![(90, format!("<</Fields[{w}]>>").into_bytes()), (10, format!("<</T({})>>", "a".repeat(400_000)).into_bytes())];
        o.extend((0..6000).map(|i| (100 + i, b"<</T(b)/FT/Tx/Parent 10 0 R>>".to_vec())));
        one(sq, "", "", o)
    })));
    v.push(("titles_that_are_one", Box::new(move || {
        let mut o = vec![(91, b"<</First 100 0 R>>".to_vec()), (10, format!("({})", "a".repeat(400_000)).into_bytes())];
        o.extend((0..6000).map(|i| (100 + i, format!("<</Title 10 0 R/Next {} 0 R>>", 101 + i).into_bytes())));
        one(sq, "", "", o)
    })));
    // ---- drawing
    v.push(("a_page_as_large_as_it_says", Box::new(move || one("0 0 14400 14400", "", "0 0 9 9 re f", vec![]))));
    v.push(("clips_the_size_of_the_page", Box::new(move || one("0 0 3000 3000", "", &"0 0 1 1 re W n ".repeat(20_000), vec![]))));
    v.push(("a_layer_for_each_square", Box::new(move || one("0 0 1500 1500", "/Resources<</ExtGState<</a<</BM/Multiply>>>>>>", &format!("/a gs {}", "0 0 1 1 re f ".repeat(90_000)), vec![]))));
    v.push(("dashes_past_counting", Box::new(move || one("0 0 900 900", "", "[.00001] 0 d 0 0 m 900 900 l S", vec![]))));
    v.push(("a_polygon_of_long_edges", Box::new(move || {
        let mut s = String::from("0 0 m ");
        (0..400_000).for_each(|i| s += if i % 2 == 0 { "1 1999 l " } else { "3 0 l " });
        one("0 0 2000 2000", "", &format!("{s}B*"), vec![])
    })));
    v.push(("an_image_of_few_bytes", Box::new(move || one(sq, "/Resources<</XObject<</a 10 0 R>>>>", &"/a Do ".repeat(50), vec![(10, stream("/Subtype/Image/Width 8000/Height 8000/BitsPerComponent 1/ColorSpace/DeviceGray", b"a"))]))));
    v.push(("inline_images_of_few_bytes", Box::new(move || one(sq, "", &"BI /W 4000 /H 4000 /BPC 8 /CS /RGB ID a EI ".repeat(1000), vec![]))));
    v.push(("a_jpeg_of_few_bytes", Box::new(move || {
        let sof = [&[0xFF, 0xD8, 0xFF, 0xDB, 0, 67, 0][..], &[1; 64], &[0xFF, 0xC2, 0, 17, 8, 0x04, 0xB0, 0x04, 0xB0, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 0, 0, 0, 0, 0xFF, 0xD9]].concat();
        one(sq, "/Resources<</XObject<</a 10 0 R>>>>", &"/a Do ".repeat(6000), vec![(10, stream("/Subtype/Image/Width 1200/Height 1200/Filter/DCTDecode", &sof))])
    })));
    // ---- numbers
    v.push(("a_shift_past_all_bits", Box::new(move || one(sq, "/Resources<</Shading<</a<</ShadingType 2/ColorSpace/DeviceGray/Coords[0 0 9 9]/Function 10 0 R>>>>>>", "/a sh", vec![
        (10, stream("/FunctionType 4/Domain[0 1]/Range[0 1]", b"{pop 1 -9223372036854775807 1 sub bitshift}")),
    ]))));
    v.push(("widths_past_the_last_cid", Box::new(move || {
        let f = "<</Type/Font/Subtype/Type0/Encoding/Identity-H/DescendantFonts[11 0 R]>>";
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", "BT /f 9 Tf (ab) Tj ET", vec![(10, f.into()), (11, b"<</Subtype/CIDFontType2/W[4294967295[1 2]]>>".to_vec())])
    })));
    v.push(("a_difference_past_all_codes", Box::new(move || {
        let f = "<</Type/Font/Subtype/Type1/BaseFont/A/Encoding<</Differences[99999999999999999999999.0/a/b]>>>>";
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", "BT /f 9 Tf (ab) Tj ET", vec![(10, f.into())])
    })));
    // ---- text
    v.push(("a_code_looked_for_in_every_range", Box::new(move || {
        let mut c = String::from("1 begincodespacerange <0000><ffff> endcodespacerange 9 beginbfrange ");
        (0..60_000).for_each(|i| c += &format!("<{i:04x}><{i:04x}><0041>"));
        let f = "<</Type/Font/Subtype/Type0/Encoding/Identity-H/ToUnicode 11 0 R/DescendantFonts[12 0 R]>>";
        let text = "BT /f 9 Tf <0000> Tj ET ".replace("0000", &"0000".repeat(500_000));
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", &text, vec![(10, f.into()), (11, stream("", c.as_bytes())), (12, b"<</Subtype/CIDFontType2>>".to_vec())])
    })));
    v.push(("a_book_for_each_code", Box::new(move || {
        let c = format!("9 beginbfchar <61> <{}> endbfchar", "0041".repeat(200_000));
        let f = "<</Type/Font/Subtype/Type1/BaseFont/A/ToUnicode 11 0 R>>";
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", &format!("BT /f 9 Tf ({}) Tj ET", "a".repeat(20_000)), vec![(10, f.into()), (11, stream("", c.as_bytes()))])
    })));
    v.push(("a_name_for_each_code", Box::new(move || {
        let d = "11 0 R ".repeat(256);
        let f = format!("<</Type/Font/Subtype/Type1/BaseFont/A/Encoding<</Differences[0 {d}]>>>>");
        one(sq, "/Resources<</Font<</f 10 0 R>>>>", "BT /f 9 Tf (a) Tj ET", vec![(10, f.into_bytes()), (11, format!("/{}", "a".repeat(2 << 20)).into_bytes())])
    })));
    v.push(("a_string_of_many_codes", Box::new(move || one(sq, "/Resources<</Font<</f<</Type/Font/Subtype/Type1/BaseFont/A>>>>>>", &format!("BT /f 9 Tf ({}) Tj ET", "a".repeat(3 << 20)), vec![]))));
    v
}

/// The cases about what is written, not drawn.
pub fn save_cases() -> Vec<(&'static str, Vec<u8>)> {
    let last = |n: u32| {
        pdf(&[
            (1, format!("<</Type/Catalog/Pages 2 0 R/A {n} 0 R>>").into_bytes()),
            (2, b"<</Type/Pages/Kids[3 0 R]/Count 1>>".to_vec()),
            (3, b"<</Type/Page/MediaBox[0 0 9 9]>>".to_vec()),
            (n, b"(the last one)".to_vec()),
        ])
    };
    vec![("the_last_object_number", last(u32::MAX)), ("a_high_object_number", last(2_000_000_000))]
}

/// Documents whose memory fits [`pdf_core::ROOM`], so that only the work can stop them: what `examples/pdfcost.rs`
/// times, and what the counts of `cost` were set by.
/// The contents a document of [`heavy`] is drawn with; `None`: it has nothing to show.
pub fn draws(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "rgb" | "cmyk_16" | "lab" | "a_program_a_pixel" | "flate_rgb" | "predicted" | "masked" | "jpeg_scans" | "jpeg_noise" | "jbig2_generic" | "jbig2_refined"
        | "fax_noise" | "fax_white" | "jpx_one_tile" | "jpx_many_tiles" => b"400 90 -90 400 95 5 cm /a Do",
        "shadings" => b"/a sh",
        "glyphs" | "type_3_glyphs" => b"BT /f 40 Tf 1 0 0 1 9 300 Tm (Hamburgefonstiv aa@) Tj 1 Tr 90 9 -9 90 9 90 Tm (agQ) Tj ET",
        _ => return None,
    })
}

pub fn heavy() -> Vec<(&'static str, Box<dyn Fn() -> Vec<u8>>)> {
    let mut v: Vec<(&'static str, Box<dyn Fn() -> Vec<u8>>)> = Vec::new();
    let mut page = |name, media: &'static str, page: &'static str, op: &'static str, n: usize| v.push((name, Box::new(move || one(media, page, &op.repeat(n), vec![])) as Box<dyn Fn() -> Vec<u8>>));
    let big = "0 0 1000 1000";
    page("tokens", big, "", "0 0 m ", 250_000);
    page("odd_tokens", big, "", "[<</a(b)>>]", 130_000);
    page("saves", big, "", "q Q ", 350_000);
    page("squares", big, "", "0 0 1000 1000 re f ", 70_000);
    page("specks", big, "", "0 0 1 1 re f ", 100_000);
    page("clips", big, "", "0 0 1 1 re W n ", 90_000);
    page("specks_through_a_clip", big, "", "0 0 1000 1000 re W n 0 0 1000 1000 re f ", 30_000);
    page("blended_specks", big, "/Resources<</ExtGState<</a<</BM/Multiply>>>>>>", "/a gs 0 0 1 1 re f ", 70_000);
    page("blended_squares", big, "/Resources<</ExtGState<</a<</BM/Luminosity>>>>>>", "/a gs 0 0 1000 1000 re f ", 50_000);
    page("zigzag", big, "", "0 0 m 1 999 l 2 0 l 3 999 l 4 0 l 5 999 l 6 0 l 7 999 l 8 0 l 9 999 l 10 0 l f ", 14_000);
    page("curves", big, "", "0 0 m 0 999 999 0 999 999 c 0 999 999 0 0 0 c B ", 24_000);
    page("round_strokes", big, "", "1 J 1 j 40 w 0 0 m 9 9 l 0 9 l 9 0 l 500 500 l S ", 24_000);
    page("dashes", big, "", "[.1 .1] 0 d 0 0 m 999 999 l S ", 40_000);
    page("inline_pixels", big, "", "BI /W 1 /H 1 /BPC 8 /CS /G ID a EI ", 40_000);
    page("inline_images", big, "", "1000 0 0 1000 0 0 cm BI /W 1200 /H 1200 /BPC 8 /CS /RGB ID a EI ", 20_000);
    page("smooth_stencils", big, "", "q 1000 0 0 1000 0 0 cm BI /W 9 /H 9 /IM true /I true ID a EI Q ", 20_000);
    page("shadings", big, "/Resources<</Shading<</a<</ShadingType 3/ColorSpace/DeviceCMYK/Coords[0 0 9 500 500 900]/Extend[true true]/Function<</FunctionType 2/N 1.3/Domain[0 1]/C0[0 0 0 0]/C1[1 1 1 1]>>>>>>>>", "/a sh ", 100_000);
    let mut image = |name, dict: &'static str, w: u32, h: u32, n: usize, data: Vec<u8>, more: Vec<(u32, Vec<u8>)>| {
        v.push((name, Box::new(move || {
            let mut m = more.clone();
            m.push((10, stream(&format!("/Subtype/Image/Width {w}/Height {h}{dict}"), &data)));
            one("0 0 500 500", "/Resources<</XObject<</a 10 0 R>>>>", &format!("500 0 0 500 0 0 cm {}", "/a Do ".repeat(n)), m)
        }) as Box<dyn Fn() -> Vec<u8>>))
    };
    let noise = |n: usize| {
        let mut x = 0x2545_F491u32;
        (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; x as u8 }).collect::<Vec<u8>>()
    };
    image("rgb", "/BitsPerComponent 8/ColorSpace/DeviceRGB", 1000, 1000, 900, noise(3_000_000), vec![]);
    image("cmyk_16", "/BitsPerComponent 16/ColorSpace/DeviceCMYK", 1000, 1000, 900, noise(9), vec![]);
    image("lab", "/BitsPerComponent 8/ColorSpace[/Lab<<>>]", 1000, 1000, 900, noise(3_000_000), vec![]);
    image("ink_by_ink", "/BitsPerComponent 8/ColorSpace[/DeviceN[/a/b/c/d/e/f/g/h]/DeviceCMYK 11 0 R]", 1000, 1000, 900, noise(3_000_000),
        vec![(11, stream("/FunctionType 0/Domain[0 1 0 1 0 1 0 1 0 1 0 1 0 1 0 1]/Range[0 1 0 1 0 1 0 1]/Size[2 2 2 2 2 2 2 2]/BitsPerSample 8", &noise(1024)))]);
    image("a_program_a_pixel", "/BitsPerComponent 8/ColorSpace[/DeviceN[/a/b]/DeviceGray 11 0 R]", 1000, 1000, 900, noise(2_000_000),
        vec![(11, stream("/FunctionType 4/Domain[0 1 0 1]/Range[0 1]", format!("{{{} pop}}", "dup sin 1.3 exp 3 1 roll exch 2 copy pop pop ".repeat(9)).as_bytes()))]);
    image("flate_rgb", "/BitsPerComponent 8/ColorSpace/DeviceRGB/Filter/FlateDecode", 1500, 1500, 900, deflate(&vec![7; 6_750_000], 1), vec![]);
    image("predicted", "/BitsPerComponent 8/ColorSpace/DeviceRGB/Filter/FlateDecode/DecodeParms<</Predictor 15/Colors 3/Columns 1500>>", 1500, 1500, 900, deflate(&vec![4; 6_750_000], 1), vec![]);
    image("masked", "/BitsPerComponent 8/ColorSpace/DeviceGray/SMask 11 0 R", 1200, 1200, 900, noise(9), vec![(11, stream("/Subtype/Image/Width 1200/Height 1200/BitsPerComponent 8/ColorSpace/DeviceGray", &noise(9)))]);
    image("fax_noise", "/ImageMask true/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 3000>>", 3000, 1000, 900, noise(1_000_000), vec![]);
    image("fax_white", "/ImageMask true/Filter/CCITTFaxDecode/DecodeParms<</K -1/Columns 1700>>", 1700, 1700, 900, vec![0xFF; 1700 / 8], vec![]);
    let seg = |ty: u8, d: &[u8]| [&[0, 0, 0, 0, ty, 0, 1][..], &(d.len() as u32).to_be_bytes(), d].concat();
    let side = 1700u32.to_be_bytes();
    let pg = seg(48, &[&side[..], &side, &[0; 8], &[0, 0, 0]].concat());
    let region = |ty: u8, flags: &[u8], data: &[u8]| seg(ty, &[&side[..], &side, &[0; 8], &[0], flags, data].concat());
    image("jbig2_generic", "/ImageMask true/Filter/JBIG2Decode", 1700, 1700, 900, [&pg[..], &region(38, &[0, 3, 0xFF, 0xFD, 0xFF, 2, 0xFE, 0xFE, 0xFE], &noise(400_000))].concat(), vec![]);
    image("jbig2_refined", "/ImageMask true/Filter/JBIG2Decode", 1700, 1700, 900, [&pg[..], &region(42, &[1], &noise(400_000))].concat(), vec![]);
    let jpx = |w: u32, tile: u32, levels: u8| {
        let n = |v: u32| v.to_be_bytes();
        let siz = [&[0xFF, 0x4F, 0xFF, 0x51, 0, 41, 0, 0][..], &n(w), &n(w), &n(0), &n(0), &n(tile), &n(tile), &n(0), &n(0), &[0, 1, 7, 1, 1]].concat();
        let cod = [0xFF, 0x52, 0, 12, 0, 0, 0, 1, 0, levels, 0, 0, 0, 1];
        let mut qcd = vec![0xFF, 0x5C, 0, 4 + 3 * levels, 0x40];
        qcd.extend(vec![0x40; 1 + 3 * levels as usize]);
        let mut b = [&siz[..], &cod, &qcd].concat();
        let tiles = w.div_ceil(tile).pow(2).min(60_000);
        for t in 0..tiles {
            let data = noise((200_000 / tiles) as usize);
            b.extend([0xFF, 0x90, 0, 10]);
            b.extend((t as u16).to_be_bytes());
            b.extend((14 + data.len() as u32).to_be_bytes());
            b.extend([0, 1, 0xFF, 0x93]);
            b.extend(data);
        }
        b.extend([0xFF, 0xD9]);
        b
    };
    image("jpx_one_tile", "/Filter/JPXDecode", 700, 700, 900, jpx(700, 700, 5), vec![]);
    image("jpx_many_tiles", "/Filter/JPXDecode", 700, 700, 900, jpx(700, 9, 3), vec![]);
    // Baseline, one component, every table the standard's own, the scan noise.
    let jpeg = |nc: u8, sof: u8, scans: usize, data: Vec<u8>| {
        let mut b = [&[0xFF, 0xD8, 0xFF, 0xDB, 0, 67, 0][..], &[1; 64], &[0xFF, sof, 0, 8 + 3 * nc, 8, 3, 0xE8, 3, 0xE8, nc]].concat();
        (1..=nc).for_each(|c| b.extend([c, 0x11, 0]));
        for _ in 0..scans {
            b.extend([0xFF, 0xDA, 0, 6 + 2 * nc, nc]);
            (1..=nc).for_each(|c| b.extend([c, 0]));
            b.extend(if sof == 0xC0 { [0, 63, 0] } else { [0, 0, 0] });
            b.extend(&data);
        }
        b.extend([0xFF, 0xD9]);
        b
    };
    let scan: Vec<u8> = noise(1_500_000).into_iter().map(|b| b & 0x7F).collect();
    image("jpeg_noise", "/Filter/DCTDecode", 1000, 1000, 900, jpeg(3, 0xC0, 1, scan), vec![]);
    image("jpeg_scans", "/Filter/DCTDecode", 1000, 1000, 900, jpeg(1, 0xC2, 3000, vec![0; 9]), vec![]);
    let mut text = |name, font: &'static str, s: &'static str, n: usize, more: Vec<(u32, Vec<u8>)>| {
        v.push((name, Box::new(move || one("0 0 500 500", "/Resources<</Font<</f 10 0 R>>>>", &format!("BT /f 9 Tf {}ET", s.repeat(n)), [vec![(10, font.into())], more.clone()].concat())) as Box<dyn Fn() -> Vec<u8>>))
    };
    let face = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../fonts/inter/InterVariable.ttf")).unwrap_or_default();
    let file = vec![(11, b"<</Flags 32/FontFile2 12 0 R>>".to_vec()), (12, stream("", &face))];
    let simple = "<</Type/Font/Subtype/TrueType/BaseFont/A/FontDescriptor 11 0 R/Encoding/WinAnsiEncoding>>";
    text("glyphs", simple, "(Hamburgefonstiv and more of it) Tj ", 28_000, file.clone());
    text("one_glyph_strings", simple, "(@) Tj ", 180_000, file.clone());
    text("one_long_string", simple, "(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) Tj ", 12_000, file.clone());
    text("stroked_glyphs", simple, "1 Tr 90 0 0 90 0 0 Tm (Hamburgefonstiv) Tj ", 28_000, file);
    text("type_3_glyphs", "<</Type/Font/Subtype/Type3/FontBBox[0 0 9 9]/FontMatrix[1 0 0 1 0 0]/FirstChar 97/LastChar 97/Widths[1]/Encoding<</Differences[97/a]>>/CharProcs<</a 11 0 R>>>>", "(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa) Tj ", 28_000, vec![(11, stream("", b"0 0 1 1 re f"))]);
    v.push(("objects_without_a_table", Box::new(|| {
        let mut b = b"%PDF-1.4\n".to_vec();
        (0..200_000).for_each(|i| b.extend(format!("{i} 0 obj 0 endobj ").bytes()));
        b.extend(b"trailer<</Root 1 0 R>>");
        b
    })));
    v.push(("words_of_a_broken_file", Box::new(|| [&b"%PDF-1.4\n"[..], &b"1 0 obj<</a[".repeat(330_000)].concat())));
    v.push(("a_table_of_free_rows", Box::new(|| {
        let mut b = b"%PDF-1.4\nxref\n0 190000\n".to_vec();
        (0..190_000).for_each(|_| b.extend(b"0000000000 00000 n\r\n"));
        b.extend(b"trailer<</Root 1 0 R>>\nstartxref\n9\n%%EOF");
        b
    })));
    v.push(("pages_of_a_book", Box::new(|| {
        let mut o = vec![(1, b"<</Type/Catalog/Pages 2 0 R>>".to_vec())];
        o.push((2, format!("<</Type/Pages/Resources<</Font<</f 4 0 R>>>>/MediaBox[0 0 9 9]/Kids[{}]>>", (0..40_000).map(|i| format!("{} 0 R ", 100 + i)).collect::<String>()).into_bytes()));
        o.extend((0..40_000).map(|i| (100 + i, b"<</Type/Page/Parent 2 0 R/Contents 5 0 R>>".to_vec())));
        pdf(&o)
    })));
    v
}

pub trait Contents {
    fn replace_contents(self, with: &[u8]) -> Vec<u8>;
}

impl Contents for Vec<u8> {
    /// Object 4 again, later in the file, so it is the one that counts.
    fn replace_contents(self, with: &[u8]) -> Vec<u8> {
        let at = self.windows(9).rposition(|w| w == b"trailer<<").unwrap();
        [&self[..at], b"4 0 obj", with, b"endobj\n", &self[at..]].concat()
    }
}
