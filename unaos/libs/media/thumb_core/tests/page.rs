// SPDX-License-Identifier: LGPL-3.0-or-later
//! THUMB-PDF (LEDGER SR1642): a PDF's first page as its thumbnail: the page as it is or nothing, within the face's caps.
//! Every PDF is written here (pdf_core's own test writer, by path); the faces are the repository's Inter and JetBrains
//! Mono. Its own test binary: a counting allocator measures what a page holds.

mod common;
#[path = "../../../web/pdf_core/tests/common/mod.rs"]
#[allow(dead_code)]
mod pdfkit;
#[path = "../../pixel_core/tests/common/jpeg_synth.rs"]
#[allow(dead_code)]
mod jpeg_synth;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use common::{TestHost, read};
use pdfkit::PdfBuilder;
use thumb_core::{AudioRead, Caps, Faces, FirstPicture, Host, Kind, ReadAt, ReadFault, Rgba, Thumb, Track, Why, make, page};

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let n = NOW.fetch_add(l.size(), Relaxed) + l.size();
        PEAK.fetch_max(n, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        NOW.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}
#[global_allocator]
static A: Counting = Counting;
/// One test at a time: they share the counters.
static ONE: Mutex<()> = Mutex::new(());

/// A face with or without fonts, that keeps what it was told would be held.
struct Face {
    fonts: bool,
    held: Vec<u64>,
}
impl Host for Face {
    fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
        None
    }
    fn hold(&mut self, n: u64) {
        self.held.push(n);
    }
    fn faces(&mut self) -> Faces {
        let f = |p: &str| self.fonts.then(|| Arc::from(read(p)));
        Faces { sans: f("fonts/inter/InterVariable.ttf"), mono: f("fonts/jetbrains-mono/JetBrainsMono-Variable.ttf"), serif: None }
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn AudioRead> {
        TestHost::new().bare_audio(src)
    }
}

fn thumb_of(file: Vec<u8>, caps: &Caps, face: &mut Face) -> Thumb {
    make(Kind::Page, Arc::new(file), caps, &Arc::new(AtomicBool::new(false)), face)
}
fn shows(file: Vec<u8>) -> Thumb {
    thumb_of(file, &Caps::HOST, &mut Face { fonts: true, held: Vec::new() })
}
fn pic(t: Thumb) -> Rgba {
    match t {
        Thumb::Still { pic, length_ns: None, .. } => pic,
        t => panic!("{t:?}"),
    }
}
const HELVETICA: &str = "/Font << /F1 5 0 R >>";
fn pdf(media: &str, resources: &str, content: &[u8], extra: &[(u32, &str, Option<&[u8]>)]) -> Vec<u8> {
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    b.obj(3, &format!("<< /Type /Page /Parent 2 0 R {media} /Resources << {resources} >> /Contents 4 0 R >>")).stream(4, "", content);
    b.obj(5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding << /Differences [200 /nosuchletter] >> >>");
    for &(n, d, s) in extra {
        match s {
            Some(s) => b.stream(n, d, s),
            None => b.obj(n, d),
        };
    }
    b.classic()
}
const LETTER: &str = "/MediaBox [0 0 612 792]";
fn letter() -> Vec<u8> {
    let mut t = b"BT /F1 10 Tf 12 TL 50 740 Td\n".to_vec();
    for i in 0..56 {
        t.extend_from_slice(format!("(Line {i} of an ordinary letter, about as long as a printed line of text usually is.) Tj T*\n").as_bytes());
    }
    t.extend_from_slice(b"ET");
    t
}
/// The mean of the picture's red over rows `y0..y1`, columns `x0..x1`.
fn mean(p: &Rgba, (x0, x1): (u32, u32), (y0, y1): (u32, u32)) -> u32 {
    (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y * p.w + x) as usize * 4)).map(|i| p.rgba[i] as u32).sum::<u32>() / ((x1 - x0) * (y1 - y0))
}

#[test]
fn thumbpdf_a_page_of_text_and_the_same_without_fonts() {
    let _g = ONE.lock().unwrap();
    let p = pic(shows(pdf(LETTER, HELVETICA, &letter(), &[])));
    assert_eq!((p.w, p.h), (93, 120));
    assert!(p.rgba.chunks(4).all(|c| c[3] == 255));
    // The margins are paper; the lines are an even grey, never the box's black and white of a sampled one.
    assert_eq!(mean(&p, (0, 6), (0, 120)), 255);
    let ink = mean(&p, (10, 50), (12, 100));
    assert!((150..235).contains(&ink), "{ink}");
    // The same page where the face has no fonts: every letter would be missing. Never a blank sheet.
    let mut bare = Face { fonts: false, held: Vec::new() };
    assert_eq!(thumb_of(pdf(LETTER, HELVETICA, &letter(), &[]), &Caps::HOST, &mut bare), Thumb::Nothing(Why::NoPicture));
    // A page that needs none of them is drawn all the same.
    assert!(matches!(thumb_of(pdf(LETTER, "", b"0 0 300 300 re f", &[]), &Caps::HOST, &mut bare), Thumb::Still { .. }));
}

/// The chosen line: one glyph in fifty. Text a page hides on purpose (a scan's searchable layer) is not missed.
#[test]
fn thumbpdf_missing_letters() {
    let _g = ONE.lock().unwrap();
    let text = |good: usize, bad: usize, mode: u8| {
        let mut t = format!("BT /F1 10 Tf {mode} Tr 50 400 Td (").into_bytes();
        t.extend(vec![b'a'; good]);
        t.extend(vec![200u8; bad]);
        t.extend_from_slice(b") Tj ET");
        shows(pdf(LETTER, HELVETICA, &t, &[]))
    };
    assert!(matches!(text(98, 2, 0), Thumb::Still { .. }), "2 of 100");
    assert_eq!(text(97, 3, 0), Thumb::Nothing(Why::NoPicture), "3 of 100");
    assert!(matches!(text(0, 100, 3), Thumb::Still { .. }), "text drawn invisible");
    assert_eq!(text(70_000, 0, 0), Thumb::Nothing(Why::NoPicture), "a string no page has");
}

/// Never part of a page: whatever pdf_core names as not drawn makes it the icon.
#[test]
fn thumbpdf_a_page_that_cannot_be_drawn_whole() {
    let _g = ONE.lock().unwrap();
    let x = "/XObject << /I 6 0 R >>";
    let good = b"0 0 300 300 re f ";
    let with = |res: &str, c: &[u8], extra: &[(u32, &str, Option<&[u8]>)]| shows(pdf(LETTER, res, &[good, c].concat(), extra));
    assert!(matches!(with("", b"", &[]), Thumb::Still { .. }));
    assert_eq!(with(x, b"q 99 0 0 99 0 0 cm /I Do Q", &[(6, "/Subtype /Image /Width 9 /Height 9 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode", Some(b"broken"))]), Thumb::Nothing(Why::NoPicture));
    assert_eq!(with("/Pattern << /P 6 0 R >>", b"/Pattern cs /P scn 0 0 99 99 re f", &[(6, "/PatternType 1 /BBox [0 0 1 1] /XStep 1 /YStep 1", Some(b""))]), Thumb::Nothing(Why::NoPicture));
    assert_eq!(with("/ExtGState << /G 6 0 R >>", b"/G gs", &[(6, "<< /BM /NoSuchMode >>", None)]), Thumb::Nothing(Why::NoPicture));
    let unreadable = PdfBuilder::new(1)
        .obj(1, "<< /Type /Catalog /Pages 2 0 R >>")
        .obj(2, "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 99 99] >>")
        .obj(3, "<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>")
        .stream(4, "/Filter /NoSuchFilter", b"0 0 9 9 re f")
        .classic();
    assert_eq!(shows(unreadable), Thumb::Nothing(Why::Unreadable), "content that does not decode is not a blank page");
}

/// The size as the page is shown: turned, tiny, a ribbon; and files that are no PDF, or stop short, never panic.
#[test]
fn thumbpdf_shapes_and_broken_files() {
    let _g = ONE.lock().unwrap();
    let size = |m: &str| { let p = pic(shows(pdf(m, "", b"0 0 9 9 re f", &[]))); (p.w, p.h) };
    assert_eq!(size("/MediaBox [0 0 612 792] /Rotate 90"), (155, 120));
    assert_eq!(size("/MediaBox [100 100 116 112]"), (160, 120), "a small page is drawn as large as any");
    assert_eq!(size("/MediaBox [0 0 5000 10]"), (160, 1));
    assert_eq!(size("/MediaBox [0 0 612 792] /CropBox [0 0 400 100]"), (160, 40));
    let file = pdf(LETTER, HELVETICA, &letter(), &[]);
    for n in (0..file.len()).step_by(211) {
        let _ = shows(file[..n].to_vec());
    }
    assert_eq!(shows(b"not a pdf at all".to_vec()), Thumb::Nothing(Why::Unreadable));
    let caps = Caps { max_file: 1000, ..Caps::HOST };
    let mut face = Face { fonts: true, held: Vec::new() };
    assert_eq!(thumb_of(file, &caps, &mut face), Thumb::Nothing(Why::TooLarge));
    // SR1683: its parts are asked for first, so room for what may be read is said (nothing was, when the size alone refused it).
    assert_eq!(face.held, [caps.page_beside(1000)]);
}

/// A 12 MP scan: what it holds stays under what the face was told, within the picture bound; under a smaller bound it is
/// the icon, refused before the photograph is decoded.
#[test]
fn thumbpdf_a_scan_holds_what_it_says() {
    let _g = ONE.lock().unwrap();
    let (w, h) = (4032usize, 3024usize);
    for progressive in [false, true] {
        let spec = jpeg_synth::Spec { dc_only: true, progressive, ..jpeg_synth::Spec::new(w, h, jpeg_synth::S420, jpeg_synth::gradient) };
        let jpeg = jpeg_synth::write(&spec);
        let dict = format!("/Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode");
        let file = pdf("/MediaBox [0 0 792 594]", "/XObject << /I 6 0 R >>", b"q 792 0 0 594 0 0 cm /I Do Q", &[(6, &dict, Some(&jpeg))]);
        drop(jpeg);
        let src: Arc<dyn ReadAt> = Arc::new(file);
        let flag = Arc::new(AtomicBool::new(false));
        let mut face = Face { fonts: false, held: Vec::new() };
        let base = NOW.load(Relaxed);
        PEAK.store(base, Relaxed);
        let t = make(Kind::Page, src.clone(), &Caps::HOST, &flag, &mut face);
        let peak = (PEAK.load(Relaxed) - base) as u64;
        let said = *face.held.iter().max().unwrap();
        println!("MEASURE a 12 MP scan (progressive {progressive}): {peak} B held, {said} B said, bound {}", Caps::HOST.picture_peak());
        let p = pic(t);
        assert_eq!((p.w, p.h), (160, 120));
        assert!(peak <= said && said <= Caps::HOST.picture_peak());
        // The picture itself, not a sample of it: a smooth one stays smooth.
        let row: Vec<i32> = (0..80).map(|x| p.rgba[(60 * 160 + x) * 4] as i32).collect();
        assert!(row.windows(2).all(|w| (w[1] - w[0]).abs() < 24), "{row:?}");
        // Room for the file and its page, not for the photograph.
        let small = Caps { max_pixels: 1 << 18, max_file: src.len(), page_streams: 1 << 20, ..Caps::HOST };
        let base = NOW.load(Relaxed);
        PEAK.store(base, Relaxed);
        assert_eq!(make(Kind::Page, src, &small, &flag, &mut face), Thumb::Nothing(Why::NoPicture));
        assert!(((PEAK.load(Relaxed) - base) as u64) <= small.page_peak());
    }
}

/// A source that counts its empty reads (the core's looks at the face's clock) and sets the flag at one of them.
struct Clocked {
    file: Vec<u8>,
    looks: AtomicU64,
    at: u64,
    flag: Arc<AtomicBool>,
}
impl ReadAt for Clocked {
    fn len(&self) -> u64 {
        self.file.len() as u64
    }
    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, ReadFault> {
        if buf.is_empty() && self.looks.fetch_add(1, Relaxed) + 1 == self.at {
            self.flag.store(true, Relaxed);
        }
        self.file.read_at(off, buf)
    }
}

/// A page with a quarter of a million lines ends within one look of the face's flag, though it reads nothing.
#[test]
fn thumbpdf_a_page_without_end_is_ended() {
    let _g = ONE.lock().unwrap();
    let file = pdf(LETTER, "", &b"0 0 9 9 re f ".repeat(125_000), &[]);
    let flag = Arc::new(AtomicBool::new(false));
    let src = Arc::new(Clocked { file, looks: 0.into(), at: 20, flag: flag.clone() });
    let t = make(Kind::Page, src.clone(), &Caps::HOST, &flag, &mut Face { fonts: false, held: Vec::new() });
    assert_eq!(t, Thumb::Nothing(Why::Cancelled));
    assert_eq!(src.looks.load(Relaxed), 20);
    // Content past its cap is refused before a line of it is drawn.
    let long = pdf(LETTER, "", &b"0 0 9 9 re f ".repeat(400_000), &[]);
    assert_eq!(shows(long), Thumb::Nothing(Why::TooLarge));
    assert_eq!((page::OVER, page::LOST, page::LOOK), (3, 50, 64));
}

/// THUMB-PDF-SPANS (LEDGER SR1683): a file's size does not matter, only what its first page needs; a broken table is searched
/// for whole where the file is within the cap, and keeps its icon over it.
#[test]
fn thumbpdf_spans_a_file_over_the_cap_and_a_broken_one() {
    let _g = ONE.lock().unwrap();
    let scan = |i: usize| vec![i as u8 * 60; 1 << 20];
    let mut b = PdfBuilder::new(1);
    b.obj(1, "<< /Type /Catalog /Pages 2 0 R >>").obj(2, "<< /Type /Pages /Kids [3 0 R 6 0 R 9 0 R] /Count 3 /MediaBox [0 0 100 100] >>");
    for i in 0..3u32 {
        let n = 3 + 3 * i;
        b.obj(n, &format!("<< /Type /Page /Parent 2 0 R /Resources << /XObject << /I {} 0 R >> >> /Contents {} 0 R >>", n + 2, n + 1));
        b.stream(n + 1, "", b"q 100 0 0 100 0 0 cm /I Do Q");
        b.stream(n + 2, "/Subtype /Image /Width 1024 /Height 1024 /ColorSpace /DeviceGray /BitsPerComponent 8", &scan(1 + i as usize));
    }
    let file = b.classic();
    let caps = Caps { max_file: 1200 << 10, ..Caps::HOST };
    let of = |f: Vec<u8>, caps: &Caps| {
        let src = common::Probe::new(Arc::new(f), u64::MAX, Arc::new(AtomicBool::new(false)));
        let t = make(Kind::Page, src.clone(), caps, &Arc::new(AtomicBool::new(false)), &mut Face { fonts: false, held: Vec::new() });
        (t, src.bytes.load(Relaxed))
    };
    let (t, read) = of(file.clone(), &caps);
    assert!(pic(t).rgba.chunks(4).all(|p| p == [60, 60, 60, 255]), "the first scan");
    assert!(read < 1200 << 10 && file.len() > 3 << 20, "{read}");
    // Its table broken: searched for whole within the cap, else refused, having read no more than the cap.
    let at = file.windows(9).rposition(|w| w == b"startxref").unwrap();
    let broken = file[..at].to_vec();
    let (t, read) = of(broken.clone(), &Caps::HOST);
    assert!(pic(t).rgba.chunks(4).all(|p| p == [60, 60, 60, 255]) && read < broken.len() as u64 + (70 << 10), "{read}");
    let (t, read) = of(broken, &caps);
    assert!(t == Thumb::Nothing(Why::TooLarge) && read <= caps.max_file, "{read}");
    // An offset that lies inside the page's dictionary: the parts are not believed, the whole file is.
    let (six, dict) = (file.windows(8).position(|w| w == b"\n8 0 obj").unwrap() + 1, file.windows(9).position(|w| w == b"/Resource").unwrap());
    let lie = pdfkit::replace_bytes(&file, format!("{six:010} 00000 n").as_bytes(), format!("{dict:010} 00000 n").as_bytes());
    assert!(lie != file);
    assert!(pic(of(lie.clone(), &Caps::HOST).0).rgba.chunks(4).all(|p| p == [60, 60, 60, 255]));
    assert_eq!(of(lie, &caps).0, Thumb::Nothing(Why::TooLarge));
}
