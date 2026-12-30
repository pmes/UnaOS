// SPDX-License-Identifier: LGPL-3.0-or-later
//! MATRIX-CARD-MEDIA (LEDGER SR1922): what a film and a sound say of themselves, from committed vectors; a tag with a cover in it, a title of a
//! megabyte, files cut short at every length; what is read, counted; the flag heard.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use common::*;
use thumb_core::about::{About, HEAD, TAIL, about};
use thumb_core::{Caps, Kind, ReadAt};

const V: &str = "unaos/libs/media/audio_core/tests/";

fn of(kind: Kind, b: Vec<u8>) -> (About, u64) {
    let f = Arc::new(AtomicBool::new(false));
    let src = Probe::new(Arc::new(b), u64::MAX, f.clone());
    let a = about(kind, src.clone(), &Caps::HOST, &f);
    (a, src.bytes.load(Relaxed))
}
fn says(picture: &str, sound: &str, rate: u32, channels: u16, title: &str) -> About {
    let s = |s: &str| (!s.is_empty()).then(|| s.to_string());
    About { picture: s(picture), sound: s(sound), rate, channels, title: s(title) }
}

/// An ID3v2.3 tag of `frames`, before an MP3's sound.
fn tagged(frames: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let body: Vec<u8> = frames.iter().flat_map(|(id, b)| [&id[..], &(b.len() as u32).to_be_bytes(), &[0, 0], b].concat()).collect();
    let n = body.len() as u32;
    let mut v = b"ID3\x03\0\0".to_vec();
    v.extend((0..4).map(|i| (n >> (7 * (3 - i))) as u8 & 0x7f));
    v.extend(body);
    let mp3 = read(MP3);
    let own = 10 + mp3[6..10].iter().fold(0usize, |a, &c| a << 7 | c as usize);
    assert!(mp3.starts_with(b"ID3"));
    v.extend(&mp3[own..]);
    v
}
fn latin(s: &str) -> Vec<u8> {
    [&[0], s.as_bytes()].concat()
}

#[test]
fn about_what_each_kind_says() {
    if !staged(&[MP3_VECTOR, "aac/chromium-bear-640x360-a_frag.mp4", "gen/f32-stereo-44100.wav", "flac/subset-38.flac", "gen/opus-t01.opus"]) {
        return;
    }
    let v = |rel: &str| read(&format!("{V}{rel}"));
    assert_eq!(of(Kind::Film, read(FILM)).0, says("vp9", "", 0, 0, ""));
    let (film, _) = of(Kind::Film, v("vectors/aac/chromium-bear-640x360-a_frag.mp4"));
    assert_eq!((film.sound.as_deref(), film.channels), (Some("aac"), 2));
    assert_eq!(of(Kind::Sound, tagged(&[(b"TIT2", latin("Blue in Green"))])).0, says("", "mp3", 44_100, 2, "Blue in Green"));
    assert_eq!(of(Kind::Sound, v("vectors/gen/f32-stereo-44100.wav")).0, says("", "pcm-float", 44_100, 2, ""));
    for (rel, codec) in [("vectors/flac/subset-38.flac", "flac"), ("data/vorbis/v01.ogg", "vorbis"), ("vectors/gen/opus-t01.opus", "opus"), ("data/aac/a01.aac", "aac"), ("data/aac/m01.m4a", "aac")] {
        let (a, _) = of(Kind::Sound, v(rel));
        assert!(a.sound.as_deref() == Some(codec) && a.rate > 0 && a.channels > 0, "{rel}: {a:?}");
    }
    // A name that lies, and what is neither.
    assert_eq!(of(Kind::Sound, b"not a sound".repeat(100)).0, About::default());
    assert_eq!(of(Kind::Film, read(MP3)).0, About::default());
    assert_eq!(of(Kind::Picture, read(FILM)), (About::default(), 0));
    assert_eq!(of(Kind::Sound, vec![]).0, About::default());
}

/// A cover of three megabytes before the sound: the title and the codec all the same, for the head, the sound's first bytes and the end.
#[test]
fn about_a_cover_in_the_tag() {
    if !staged(&[MP3_VECTOR]) {
        return;
    }
    let b = tagged(&[(b"TIT2", latin("Blue in Green")), (b"APIC", vec![0x41; 3 << 20])]);
    let (a, read) = of(Kind::Sound, b);
    assert_eq!(a, says("", "mp3", 44_100, 2, "Blue in Green"));
    assert!(read <= 8 + HEAD + 2 * TAIL, "{read}");
    // A title of a megabyte is not read to its end: the rest is said without it. One with a line's end in it is given as it is.
    assert_eq!(of(Kind::Sound, tagged(&[(b"TIT2", latin(&"A".repeat(1 << 20)))])).0, says("", "mp3", 44_100, 2, ""));
    assert_eq!(of(Kind::Sound, tagged(&[(b"TIT2", latin("Blue\nin Green"))])).0.title.as_deref(), Some("Blue\nin Green"));
    // One that begins inside the head and ends in the tag behind it takes nothing of the sound for its own.
    let b = tagged(&[(b"APIC", vec![0x41; HEAD as usize - 1000]), (b"TIT2", latin(&"B".repeat(20_000)))]);
    let t = of(Kind::Sound, b).0.title.unwrap_or_default();
    assert!(t.chars().all(|c| c == 'B') && t.len() < 1000, "{}", t.len());
}

#[test]
fn about_cut_short_and_let_go_of() {
    if !staged(&[MP3_VECTOR, "aac/chromium-bear-640x360-a_frag.mp4"]) {
        return;
    }
    let files = [(Kind::Film, read(FILM)), (Kind::Film, read(&format!("{V}vectors/aac/chromium-bear-640x360-a_frag.mp4"))), (Kind::Sound, tagged(&[(b"TIT2", latin("T"))])), (Kind::Sound, read(&format!("{V}data/vorbis/v02.ogg")))];
    for (kind, b) in &files {
        for k in (0..2000).chain((2000..b.len()).step_by(b.len() / 40)) {
            of(*kind, b[..k.min(b.len())].to_vec());
        }
        // The flag set at any read: nothing is read after it, and it says all there is or nothing.
        let whole = of(*kind, b.clone()).0;
        for trip in 1..4 {
            let f = Arc::new(AtomicBool::new(false));
            let src = Probe::new(Arc::new(b.clone()), trip, f.clone());
            let a = about(*kind, src.clone(), &Caps::HOST, &f);
            assert!(src.reads.load(Relaxed) <= trip, "{kind:?} {trip}");
            assert!(a == whole || (f.load(Relaxed) && a == About::default()), "{kind:?} {trip}: {a:?}");
        }
        // No byte more than the cap.
        for cap in [8, 4 << 10, 40 << 10] {
            let f = Arc::new(AtomicBool::new(false));
            let src = Probe::new(Arc::new(b.clone()), u64::MAX, f.clone());
            about(*kind, src.clone(), &Caps { about_bytes: cap, ..Caps::HOST }, &f);
            assert!(src.bytes.load(Relaxed) <= cap, "{kind:?} {cap}");
        }
    }
}

/// A film of 7 GB and a sound of two hours.
#[test]
fn about_costs_what_it_says() {
    if !staged(&[MP3_VECTOR]) {
        return;
    }
    for (what, kind, src) in [("a 7 GB film", Kind::Film, film_7gb() as Arc<dyn ReadAt>), ("a 2 hour MP3", Kind::Sound, sound_2h() as Arc<dyn ReadAt>)] {
        let f = Arc::new(AtomicBool::new(false));
        let src = Probe::new(src, u64::MAX, f.clone());
        let a = about(kind, src.clone(), &Caps::HOST, &f);
        let read = src.bytes.load(Relaxed);
        println!("MEASURE {what}: {read} B read, {a:?}");
        assert!(a.picture.is_some() || a.sound.is_some());
        assert!(read <= 512 << 10, "{read}");
    }
}
