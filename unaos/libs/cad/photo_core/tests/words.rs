//! FILE-NOTE-NAMES (LEDGER SR1812): every refusal of the photo core, and of the picture files it is given, with the sentence a person sees. `words.txt` is
//! the whole list, one line each, `<the code's name>\t<the sentence>`.

use photo_core::{Refusal as R, words};
use pixel_core::Error as E;
use pixel_core::png::encode::PngError as P;

fn plain(s: &str) {
    let b: Vec<char> = s.chars().collect();
    assert!(!b.windows(2).any(|w| w[0].is_lowercase() && w[1].is_uppercase()), "a code name: {s}");
    assert!(!s.contains("::") && !s.contains(['{', '}', '_', '\n']) && !s.contains("NaN"), "{s}");
    assert!(s.contains("; ") && !s.ends_with('.'), "what is wrong; what to change: {s}");
}

#[test]
fn every_refusal_is_said_in_words() {
    let mut all: Vec<(String, String)> = Vec::new();
    macro_rules! say { ($f:expr; $($e:expr),* $(,)?) => { $( let e = $e; all.push((format!("{e:?}"), $f(&e))); )* } }
    say!(words::image; E::Truncated, E::UnknownFormat, E::Unsupported("x"), E::Malformed("x"), E::Inflate(pixel_core::inflate::InflateError::TruncatedInput), E::Checksum("x"), E::TooLarge, E::OutOfMemory);
    say!(words::png; P::EmptyImage, P::TooLarge, P::OutOfMemory, P::BadRowLength, P::RowCountMismatch, P::BadText);
    say!(R::words; R::BadImage { width: 4, height: 4, len: 3 }, R::BadPitch, R::NoGrid { a: 0, b: 2 }, R::TooFewIntersections { have: 5, need: 12 }, R::GridUnsquare { deg: 31.4 },
        R::Degenerate(geom_core::Degenerate::Singular), R::NoPart, R::PartClipped, R::Uncertain, R::Sketch(sketch_core::Refusal::Diverged),
        R::NoSideMatch { length_mm: 81.257, nearest_mm: 60.0, band_mm: 0.4 }, R::NoCamera { tilt_deg: 1.0 }, R::Parallax { height_mm: 40.0, standing_mm: 60.0 });
    let text: String = all.iter().map(|(k, s)| format!("{k}\t{s}\n")).collect();
    all.iter().for_each(|(_, s)| plain(s));
    if let Ok(to) = std::env::var("WORDS_TO") { std::fs::write(to, &text).unwrap(); }
    assert_eq!(text, include_str!("words.txt"));
}
