// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-PDF (LEDGER SR1642): the bounded road (`Document::parse_within`, `first_page`, `Page::render_within`): the same
//! page as the full render where nothing is over its bound, what is left out named, and every bound held.

mod common;

use common::PdfBuilder;
use pdf_core::render::{Bounds, Rendered, TextLog, Watch};
use pdf_core::{Document, Error};
use pixel_core::jpeg::ScaleLimits;

/// Counts the looks, ends the page at one of them, keeps what images said they hold.
#[derive(Default)]
struct Eye {
    looks: usize,
    end_at: usize,
    held: Vec<u64>,
}
impl Watch for Eye {
    fn stop(&mut self) -> bool {
        self.looks += 1;
        self.looks == self.end_at
    }
    fn hold(&mut self, bytes: u64) {
        self.held.push(bytes);
    }
}

const JPEG: ScaleLimits = ScaleLimits { max_coef_bytes: 96 << 20, max_out_pixels: 1 << 22 };

fn within(doc: &Document, dpi: f64, eye: &mut Eye, max_image: u64) -> Rendered {
    let bounds = Bounds { watch: eye, max_image, max_content: 1 << 20, jpeg: JPEG };
    doc.first_page(1 << 20).unwrap().render_within(doc, dpi, &mut TextLog::default(), bounds).unwrap()
}

/// One page, 40 x 40 pt: its resources, its content, more objects from 5.
fn pdf(resources: &str, content: &[u8], extra: &[(u32, &str, Option<&[u8]>)]) -> Vec<u8> {
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, &format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 40 40] /Resources << {resources} >> /Contents 4 0 R >>")).stream(4, "", content);
    for &(n, d, s) in extra {
        match s {
            Some(s) => b.stream(n, d, s),
            None => b.obj(n, d),
        };
    }
    b.classic()
}
const IMAGE: &[u8] = b"q 40 0 0 40 0 0 cm /I Do Q";

#[test]
fn thumbpdf_same_page_as_the_full_render() {
    let grey: Vec<u8> = (0..64).map(|i| i * 4).collect();
    let pages = [
        pdf("", b"1 0 0 rg 5 5 20 20 re f 0 0 1 RG 3 w [4 2] 0 d 2 30 m 38 35 l S 10 10 15 15 re W n 0 1 0 rg 0 0 40 40 re f", &[]),
        pdf("/XObject << /I 5 0 R >>", IMAGE, &[(5, "/Type /XObject /Subtype /Image /Width 8 /Height 8 /ColorSpace /DeviceGray /BitsPerComponent 8", Some(&grey))]),
        pdf("/XObject << /I 5 0 R >>", b"/I Do", &[(5, "/Type /XObject /Subtype /Form /BBox [0 0 40 40] /Matrix [.5 0 0 .5 3 3]", Some(b"0 1 1 rg 0 0 30 30 re f"))]),
    ];
    for (k, p) in pages.iter().enumerate() {
        let (doc, bounded) = (Document::parse(p).unwrap(), Document::parse_within(p, 4096).unwrap());
        let page = &doc.pages().unwrap()[0];
        assert_eq!(&bounded.first_page(4096).unwrap(), page);
        for dpi in [72.0, 200.0] {
            let full = page.render(&doc, dpi, &mut TextLog::default()).unwrap();
            let mut eye = Eye::default();
            let small = within(&bounded, dpi, &mut eye, 1 << 20);
            assert!(small.pixmap.data == full.pixmap.data && small.refused.is_empty() && full.refused.is_empty(), "page {k}: {:?}", small.refused);
            assert_eq!(eye.held.len(), (k == 1) as usize, "an image says what it holds, once");
        }
    }
}

/// The first page is read and no other: the other 199 would pass the bound.
#[test]
fn thumbpdf_first_page_alone() {
    let mut b = PdfBuilder::new(1);
    let kids: String = (0..200).map(|i| format!("{} 0 R ", 10 + i)).collect();
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [9 0 R 3 0 R] /Count 200 /MediaBox [0 0 40 40] >>");
    b.obj(9, "<< /Type /Pages /Kids [] /Count 0 >>").obj(3, &format!("<< /Type /Pages /Kids [{kids}] /Count 200 /Rotate 90 >>"));
    for i in 0..200u32 {
        b.obj(10 + i, &format!("<< /Type /Page /Parent 3 0 R /Contents {} 0 R >>", 300 + i)).stream(300 + i, "", &[b' '; 1000]);
    }
    let file = b.classic();
    let doc = Document::parse_within(&file, 1500).unwrap();
    let p = doc.first_page(1000).unwrap();
    assert_eq!((p.contents.len(), p.rotate, p.obj.unwrap().num), (1000, 90, 10));
    assert_eq!(Document::parse(&file).unwrap().pages().unwrap()[0], p);
    let twice = Document::parse_within(&file, 1500).unwrap();
    twice.first_page(1000).unwrap();
    assert_eq!(twice.first_page(1000).map(|p| p.contents.len()), Err(Error::TooLarge), "what the streams decode to is one sum");
    assert_eq!(Document::parse_within(&file, 1500).unwrap().first_page(999), Err(Error::TooLarge));
    let none = pdf("", b"", &[]);
    let none = common::replace_bytes(&none, b"/Kids [3 0 R]", b"/Kids [     ]");
    assert_eq!(Document::parse(&none).unwrap().first_page(1000), Err(Error::Missing));
}

/// A small file that unpacks to a large one is refused as soon as it passes its bound, whatever packed it.
#[test]
fn thumbpdf_streams_that_unpack_past_the_bound() {
    let zeros = vec![b' '; 60_000];
    let packed = common::zlib_stored(&zeros);
    let runs: Vec<u8> = [129u8, b' '].repeat(20_000);
    for (dict, data, whole) in [("/Filter /FlateDecode", packed, 60_000), ("/Filter /RunLengthDecode", runs, 2_560_000), ("/Filter /LZWDecode", common::lzw_encode(&zeros, true), 60_000)] {
        let mut b = PdfBuilder::new(1);
        b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 40 40] >>");
        b.obj(3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>").stream(4, dict, &data);
        let file = b.classic();
        assert_eq!(Document::parse_within(&file, whole).unwrap().first_page(whole).unwrap().contents.len(), whole, "{dict}");
        assert_eq!(Document::parse_within(&file, whole - 1).unwrap().first_page(whole), Err(Error::TooLarge), "{dict}");
    }
}

/// Everything a page asks for and does not get is named; the full render goes on leaving it out.
#[test]
fn thumbpdf_what_is_left_out_is_named() {
    let image = "/Type /XObject /Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8";
    let x = "/XObject << /I 5 0 R >>";
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("image", pdf(x, IMAGE, &[(5, &format!("{image} /Width 8 /Height 8 /Filter /DCTDecode"), Some(b"not a jpeg"))])),
        ("image", pdf(x, IMAGE, &[(5, &format!("{image} /Width 0 /Height 8"), Some(b"x"))])),
        ("image over its bound", pdf(x, IMAGE, &[(5, &format!("{image} /Width 4000 /Height 4000"), Some(b"x"))])),
        ("form", pdf(x, b"/I Do", &[(5, "/Type /XObject /Subtype /Form /BBox [0 0 40 40] /Filter /Nothing", Some(b"0 0 9 9 re f"))])),
        ("form", pdf(x, b"/I Do", &[(5, "/Type /XObject /Subtype /Form /BBox [0 0 40 40]", Some(&[b' '; (1 << 20) + 1]))])),
        ("pattern", pdf("", b"/Pattern cs /P scn 0 0 9 9 re f", &[])),
        ("tiling pattern", pdf("/Pattern << /P 5 0 R >>", b"/Pattern cs /P scn 0 0 9 9 re f", &[(5, "/PatternType 1 /BBox [0 0 1 1] /XStep 1 /YStep 1", Some(b""))])),
        ("colour space", pdf("", b"/NoSuch cs 1 scn 0 0 9 9 re f", &[])),
        ("shading", pdf("/Shading << /S << /ShadingType 2 >> >>", b"/S sh", &[])),
        ("dash", pdf("", b"[.0001] 0 d 0 0 m 40 40 l S", &[])),
    ];
    for (what, file) in cases {
        let doc = Document::parse(&file).unwrap();
        let r = within(&doc, 72.0, &mut Eye::default(), 32 << 20);
        assert_eq!(r.refused, [what]);
        if what != "dash" {
            let full = doc.pages().unwrap()[0].render(&doc, 72.0, &mut TextLog::default()).unwrap();
            assert!(full.refused.is_empty() || full.refused == [what], "{what}: {:?}", full.refused);
        }
    }
}

/// The page ends at the look that says so, forms within it included, and says it was ended.
#[test]
fn thumbpdf_ends_when_told() {
    let mut inner = b"0 0 9 9 re f ".repeat(200);
    inner.extend_from_slice(b"1 0 0 rg 0 0 40 40 re f");
    let file = pdf("/XObject << /I 5 0 R >>", b"q /I Do Q 0 0 40 40 re f", &[(5, "/Type /XObject /Subtype /Form /BBox [0 0 40 40]", Some(&inner))]);
    let doc = Document::parse(&file).unwrap();
    let mut eye = Eye { end_at: 100, ..Eye::default() };
    let r = within(&doc, 72.0, &mut eye, 0);
    assert_eq!((r.refused, eye.looks), (vec!["stopped"], 100));
    assert_eq!(&r.pixmap.data[..4], [255; 4], "nothing after it was drawn");
    let mut eye = Eye::default();
    assert!(within(&doc, 72.0, &mut eye, 0).refused.is_empty());
    assert_eq!(eye.looks, 5 + 403 + 1 - 1, "every operator is preceded by a look");
}

/// A photograph larger than it is drawn is made at the size it is drawn: less held, and the same picture closely.
#[test]
fn thumbpdf_a_photograph_at_the_size_it_is_drawn() {
    let (w, h) = (800usize, 600usize);
    let spec = jpeg_synth::Spec::new(w, h, jpeg_synth::S420, jpeg_synth::gradient);
    let jpeg = jpeg_synth::write(&jpeg_synth::Spec { dc_only: true, ..spec });
    let file = pdf("/XObject << /I 5 0 R >>", b"q 40 0 0 30 0 5 cm /I Do Q", &[(5, "/Type /XObject /Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8 /Width 800 /Height 600 /Filter /DCTDecode", Some(&jpeg))]);
    let doc = Document::parse(&file).unwrap();
    let mut eye = Eye::default();
    let small = within(&doc, 144.0, &mut eye, 8 << 20);
    assert!(small.refused.is_empty());
    let whole = (w * h * 4) as u64;
    assert!(eye.held.iter().all(|&n| n > jpeg.len() as u64 && n < 8 << 20) && !eye.held.is_empty(), "{:?} of {whole}", eye.held);
    let full = doc.pages().unwrap()[0].render(&doc, 144.0, &mut TextLog::default()).unwrap();
    let off = small.pixmap.data.iter().zip(&full.pixmap.data).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() / full.pixmap.data.len() as u64;
    assert!(off <= 6, "mean {off}");
    assert_eq!(within(&doc, 144.0, &mut Eye::default(), 100_000).refused, ["image over its bound"]);
}

#[path = "../../../media/pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;
