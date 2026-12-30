// SPDX-License-Identifier: LGPL-3.0-or-later
//! AMBERTHUMBS (LEDGER SR1483): what a picture, a film and a sound show, within the face's caps; the budget measured
//! through a counting source on the 7 GB film and the 2-hour sound; cancellation within one read of the flag (C2: the
//! core has no clock); the hostile set; the scale. Committed vectors only, stretched in memory.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use common::*;
use thumb_core::{Caps, Counted, FirstPicture, Host, Kind, Packet, ReadAt, Rgba, Thumb, Track, Why, make, poster, scale, strip};

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
fn bytes_of(v: Vec<u8>) -> Arc<dyn ReadAt> {
    Arc::new(v)
}

// ---- pictures ----

#[test]
fn amberthumbs_picture_fits_the_box_never_stretched() {
    let t = make(Kind::Picture, bytes_of(png(640, 480)), &Caps::HOST, &flag(), &mut TestHost::new());
    let Thumb::Still { pic, length_ns, .. } = t else { panic!("{t:?}") };
    assert_eq!((pic.w, pic.h, length_ns), (160, 120, None));
    assert_eq!(pic.rgba.len(), 160 * 120 * 4);
    // A tall one is fitted by its height; a small one keeps its size (the card centres it, never enlarges it).
    let Thumb::Still { pic, .. } = make(Kind::Picture, bytes_of(png(300, 900)), &Caps::HOST, &flag(), &mut TestHost::new()) else { panic!() };
    assert_eq!((pic.w, pic.h), (40, 120));
    let Thumb::Still { pic, .. } = make(Kind::Picture, bytes_of(png(100, 50)), &Caps::HOST, &flag(), &mut TestHost::new()) else { panic!() };
    assert_eq!((pic.w, pic.h), (100, 50));
}

#[test]
fn amberthumbs_jpeg_decodes_and_a_truncated_one_is_words_only() {
    let j = read(JPEG);
    let Thumb::Still { pic, .. } = make(Kind::Picture, bytes_of(j.clone()), &Caps::HOST, &flag(), &mut TestHost::new()) else { panic!() };
    // photo-o6.jpg is stored 48 x 32 with EXIF orientation 6: shown upright, 32 x 48 (THUMB-ORIENTATION SR1496).
    assert_eq!(pixel_core::decode(&j).unwrap().orientation, 6);
    assert_eq!((pic.w, pic.h), (32, 48));
    let cut = j[..j.len() * 2 / 5].to_vec();
    assert_eq!(make(Kind::Picture, bytes_of(cut), &Caps::HOST, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::Unreadable));
    assert_eq!(make(Kind::Picture, bytes_of(b"not a picture at all".to_vec()), &Caps::HOST, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::Unreadable));
}

#[test]
fn amberthumbs_huge_header_reads_only_its_head() {
    // A 60000 x 60000 PNG header with 8 MiB behind it: refused from the head, the body never read.
    let f = flag();
    let src = Probe::new(bytes_of(png_header(60_000, 60_000, 8 << 20)), u64::MAX, f.clone());
    assert_eq!(make(Kind::Picture, src.clone(), &Caps::HOST, &f, &mut TestHost::new()), Thumb::Nothing(Why::TooLarge));
    let read = src.bytes.load(Relaxed);
    println!("MEASURE huge header: {read} B read of {} B", src.len());
    assert!(read <= Caps::HOST.head, "{read}");
    // The cap is the face's: a small machine's lower cap refuses a picture the host takes.
    let small = Caps { max_pixels: 100 * 100, ..Caps::HOST };
    assert_eq!(make(Kind::Picture, bytes_of(png(640, 480)), &small, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::TooLarge));
}

#[test]
fn amberthumbs_file_over_its_cap_is_never_read() {
    let f = flag();
    let src = Probe::new(bytes_of(png(64, 64)), u64::MAX, f.clone());
    // Over every file cap: its first 8 bytes only, to know it is not a RAW (whose preview is a small part of it:
    // THUMB-RAW-PREVIEW SR1610; until then nothing was read, and an uncompressed RAW over 64 MB showed nothing).
    let tiny = Caps { max_file: 16, jpeg_file: 16, ..Caps::HOST };
    assert_eq!(make(Kind::Picture, src.clone(), &tiny, &f, &mut TestHost::new()), Thumb::Nothing(Why::TooLarge));
    assert_eq!((src.reads.load(Relaxed), src.bytes.load(Relaxed)), (1, 8));
    // JPEG-DCT-SCALE (SR1490): over the picture cap but under the JPEG one, only its head is read (to know it is not a
    // JPEG), never its body.
    let src = Probe::new(bytes_of(png(512, 512)), u64::MAX, f.clone());
    let total = src.len();
    let small = Caps { max_file: 16, head: 64, ..Caps::HOST };
    assert_eq!(make(Kind::Picture, src.clone(), &small, &f, &mut TestHost::new()), Thumb::Nothing(Why::TooLarge));
    assert!(src.bytes.load(Relaxed) <= 64 && total > 64, "{} of {total}", src.bytes.load(Relaxed));
}

// ---- films ----

#[test]
fn amberthumbs_film_7gb_poster_reads_its_index_and_a_few_samples() {
    let f = flag();
    let film = film_7gb();
    let total = film.len();
    let src = Probe::new(film, u64::MAX, f.clone());
    let t = make(Kind::Film, src.clone(), &Caps::HOST, &f, &mut TestHost::new());
    let Thumb::Still { pic, length_ns, .. } = t else { panic!("{t:?}") };
    let (read, reads) = (src.bytes.load(Relaxed), src.reads.load(Relaxed));
    println!("MEASURE film {total} B: poster {}x{} after {read} B in {reads} reads, length {length_ns:?}", pic.w, pic.h);
    assert!(total > 7_000_000_000);
    assert!(read < Caps::HOST.film_bytes, "{read}");
    assert!(read < 64 << 10, "the index and a few samples: {read}");
    assert!(pic.w <= 160 && pic.h <= 120 && pic.rgba.len() == (pic.w * pic.h * 4) as usize);
    assert!(length_ns.is_some());
}

#[test]
fn amberthumbs_poster_rule_tries_eight_samples_then_words() {
    // No picture in reach (a film whose first keyframe is at minute 50): the rule tries its 8 samples and stops.
    let mut h = TestHost::new();
    h.refuse_all = true;
    let f = flag();
    let src = Probe::new(film_7gb(), u64::MAX, f.clone());
    assert_eq!(make(Kind::Film, src.clone(), &Caps::HOST, &f, &mut h), Thumb::Nothing(Why::NoPicture));
    assert_eq!(poster::SAMPLES, 8, "the kernel Player's number (vplay.rs poster_task: `.take(8)`)");
    assert_eq!(h.decodes.load(Relaxed), 8);
    println!("MEASURE no picture in reach: {} B in {} reads", src.bytes.load(Relaxed), src.reads.load(Relaxed));
    // A decode error ends the search at once (the kernel's rule: no second try).
    let mut h = TestHost::new();
    h.error_first = true;
    assert_eq!(make(Kind::Film, film_7gb(), &Caps::HOST, &flag(), &mut h), Thumb::Nothing(Why::NoPicture));
    assert_eq!(h.decodes.load(Relaxed), 1);
}

/// THUMB-HEVC-SPEED (LEDGER SR1684): a decoder that holds its first picture back (it may be shown after later ones) is asked
/// for it after the first sample, a keyframe: one sample decoded, on a table open and on a Matroska. Holding none, it is
/// given the next ones as before, and never asked again.
#[test]
fn hevcspeed_the_picture_held_back_is_the_poster() {
    struct Late(Arc<[std::sync::atomic::AtomicU64; 2]>, bool);
    impl FirstPicture for Late {
        fn decode(&mut self, _: &Packet) -> Result<Option<Rgba>, ()> {
            let n = self.0[0].fetch_add(1, Relaxed) + 1;
            Ok((n == 3).then(|| Rgba { w: 4, h: 4, rgba: vec![207; 64] }))
        }
        fn held(&mut self) -> Option<Rgba> {
            self.0[1].fetch_add(1, Relaxed);
            self.1.then(|| Rgba { w: 4, h: 4, rgba: vec![209; 64] })
        }
    }
    struct LateHost(Arc<[std::sync::atomic::AtomicU64; 2]>, bool);
    impl Host for LateHost {
        fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
            Some(Box::new(Late(self.0.clone(), self.1)))
        }
        fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
            TestHost::new().bare_audio(src)
        }
    }
    let films: [Arc<dyn ReadAt>; 2] = [film_7gb(), demux_core::testkit::Webm::new(8)];
    for film in films {
        for (holds, want) in [(true, (209, 1, 1)), (false, (207, 3, 1))] {
            let mut h = LateHost(Default::default(), holds);
            let Thumb::Still { pic, .. } = make(Kind::Film, film.clone(), &Caps::HOST, &flag(), &mut h) else { panic!() };
            assert_eq!((pic.rgba[0], h.0[0].load(Relaxed), h.0[1].load(Relaxed)), want);
        }
    }
}

#[test]
fn amberthumbs_film_over_its_budget_stops() {
    let small = Caps { film_bytes: 2048, ..Caps::HOST };
    assert_eq!(make(Kind::Film, film_7gb(), &small, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::OverBudget));
    let big = Caps { max_pixels: 16, ..Caps::HOST };
    assert_eq!(make(Kind::Film, film_7gb(), &big, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::TooLarge));
    assert_eq!(make(Kind::Film, bytes_of(png(8, 8)), &Caps::HOST, &flag(), &mut TestHost::new()), Thumb::Nothing(Why::Unreadable));
}

// ---- a film without Cues (NOCUES-CALLERS SR1527) ----

/// A face whose decoder answers a picture for the first packet it is given (the generated film's payload is no codec's).
struct FirstOne {
    decodes: Arc<std::sync::atomic::AtomicU64>,
    track: Arc<std::sync::atomic::AtomicU64>,
}
impl FirstPicture for FirstOne {
    fn decode(&mut self, pkt: &Packet) -> Result<Option<Rgba>, ()> {
        self.decodes.fetch_add(1, Relaxed);
        self.track.store(pkt.track as u64, Relaxed);
        Ok(Some(Rgba { w: 4, h: 4, rgba: vec![209; 64] }))
    }
}
struct OneHost(FirstOne);
impl Host for OneHost {
    fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
        Some(Box::new(FirstOne { decodes: self.0.decodes.clone(), track: self.0.track.clone() }))
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
        TestHost::new().bare_audio(src)
    }
}

/// A 2-hour WebM without Cues (demux_core's testkit, generated, never held) gets its poster from its head and its first
/// Cluster (one second of film, whatever the length): at every bitrate the bytes to the first picture are within the
/// open's two reads, that Cluster and two 32 KiB read-aheads; at 8 Mb/s the calls and bytes are pinned: since THUMB-MKV-READ
/// (SR1644) that Cluster's first block alone, 6 calls and 102,056 B, where it was 32 and 954,024. Before SR1527 the poster
/// opened it by the whole walk (every Cluster's block headers: 5.9 GB of 7.2 GB at 8 Mb/s), over the film's 16 MiB budget.
#[test]
fn amberthumbs_cueless_webm_poster_reads_its_head_and_first_cluster() {
    use demux_core::testkit::{SECONDS, Webm};
    for mbps in [1u64, 8, 32] {
        let src = Webm::new(mbps);
        let len = src.len();
        let mut h = OneHost(FirstOne { decodes: Default::default(), track: Default::default() });
        let t = make(Kind::Film, src.clone(), &Caps::HOST, &flag(), &mut h);
        let Thumb::Still { pic, length_ns, .. } = t else { panic!("{mbps} Mb/s: {t:?}") };
        let (calls, bytes) = (src.calls.load(Relaxed), src.read.load(Relaxed));
        println!("MEASURE cue-less WebM {mbps} Mb/s, {len} B, 2 h: poster {}x{} after {calls} calls {bytes} B, length {length_ns:?}", pic.w, pic.h);
        assert_eq!(h.0.decodes.load(Relaxed), 1, "{mbps} Mb/s: the first sample decoded");
        assert_eq!(h.0.track.load(Relaxed), 1, "{mbps} Mb/s: the video track's sample");
        assert_eq!(length_ns, Some(SECONDS * 1_000_000_000), "{mbps} Mb/s: the stated length");
        // the open's two reads (the head, the end's scan: NOCUES' 2 calls / 33,280 B), the first Cluster, two read-aheads
        let first = src.cluster + 4 * 32 * 1024;
        assert!(bytes <= first, "{mbps} Mb/s: {bytes} B to the first picture, past the open and first Cluster ({first} B)");
        if mbps == 8 {
            assert_eq!((calls, bytes), (6, 102_056), "8 Mb/s: the calls and bytes to the first picture");
        }
    }
}

// ---- sounds ----

#[test]
fn amberthumbs_sound_2h_strip_reads_its_windows_only() {
    if !staged(&[MP3_VECTOR]) {
        return;
    }
    let f = flag();
    let snd = sound_2h();
    let total = snd.len();
    let src = Probe::new(snd, u64::MAX, f.clone());
    let t = make(Kind::Sound, src.clone(), &Caps::HOST, &f, &mut TestHost::new());
    let (read, reads) = (src.bytes.load(Relaxed), src.reads.load(Relaxed));
    let Thumb::Strip { peaks, length_ns, window_us: 250_000 } = t else { panic!("{t:?}") };
    println!("MEASURE sound {total} B: {} windows after {read} B in {reads} reads, length {length_ns:?}", peaks.len());
    assert_eq!(peaks.len(), Caps::HOST.windows as usize);
    let secs = length_ns.unwrap() / 1_000_000_000;
    assert!((7190..=7210).contains(&secs), "{secs}");
    assert!(read < Caps::HOST.sound_bytes, "{read}");
    assert!(peaks.iter().any(|&p| p > 0), "the bear is not silent");
}

#[test]
fn amberthumbs_sound_in_a_container_and_its_budget() {
    if !staged(&[MP3_VECTOR, "aac/chromium-sfx.m4a"]) {
        return;
    }
    let t = make(Kind::Sound, bytes_of(read(M4A)), &Caps::HOST, &flag(), &mut TestHost::new());
    assert!(matches!(t, Thumb::Strip { .. } | Thumb::Length(_)), "{t:?}");
    let small = Caps { sound_bytes: 4096, ..Caps::HOST };
    let t = make(Kind::Sound, sound_2h(), &small, &flag(), &mut TestHost::new());
    assert_eq!(t, Thumb::Nothing(Why::OverBudget));
}

/// THUMB-SOUND-CAPS (LEDGER SR1614): Opus and Vorbis learn their length only by seeking, and a FLAC's window costs 0.4 MB
/// to find: both showed nothing. An Ogg that fits the budget is read once; a FLAC over it has the windows it can buy.
#[test]
fn thumbsound_opus_vorbis_and_flac_show_something() {
    if !staged(&["lossy/chromium-bear-opus.ogg", "lossy/chromium-sfx.ogg", "flac/subset-35.flac"]) {
        return;
    }
    let dir = "unaos/libs/media/audio_core/tests/vectors/";
    let run = |rel: &str, caps: &Caps| {
        let src = Probe::new(bytes_of(read(&format!("{dir}{rel}"))), u64::MAX, flag());
        let t = make(Kind::Sound, src.clone(), caps, &flag(), &mut TestHost::new());
        println!("MEASURE {rel} of {} B: {} B read in {} reads: {}", src.len(), src.bytes.load(Relaxed), src.reads.load(Relaxed), match &t { Thumb::Strip { peaks, length_ns, .. } => format!("{} windows, {length_ns:?}", peaks.len()), o => format!("{o:?}") });
        (t, src.bytes.load(Relaxed), src.len())
    };
    for rel in ["lossy/chromium-bear-opus.ogg", "lossy/chromium-sfx.ogg"] {
        let (t, read, len) = run(rel, &Caps::HOST);
        let Thumb::Strip { peaks, length_ns: Some(ns), .. } = t else { panic!("{rel}: {t:?}") };
        assert_eq!(peaks.len(), Caps::HOST.windows as usize);
        assert!(ns > 100_000_000 && peaks.iter().any(|&p| p > 0), "{rel}: {ns}");
        assert!(read <= len + 5 * 32 * 1024, "{rel}: the file once and its opening, {read} of {len}");
    }
    // Under the budget at 8 MB, over it at the host's: all its windows, then as many as 4 MB buys, spread the same way.
    let (all, _, _) = run("flac/subset-35.flac", &Caps { sound_bytes: 64 << 20, ..Caps::HOST });
    let Thumb::Strip { peaks, length_ns, .. } = all else { panic!() };
    assert_eq!(peaks.len(), 40);
    let (few, read, len) = run("flac/subset-35.flac", &Caps::HOST);
    let Thumb::Strip { peaks: some, length_ns: same, .. } = few else { panic!("{few:?}") };
    assert!(len > Caps::HOST.sound_bytes && read <= Caps::HOST.sound_bytes, "{read} of {len}");
    assert!((strip::FEWEST as usize..40).contains(&some.len()) && same == length_ns, "{}", some.len());
    // Too little even for the fewest: its length, never nothing.
    let (t, _, _) = run("flac/subset-35.flac", &Caps { sound_bytes: 1 << 20, ..Caps::HOST });
    assert_eq!(t, Thumb::Length(length_ns.unwrap()));
}

// ---- cancellation (C2: the flag, not a clock) ----

#[test]
fn amberthumbs_cancel_stops_within_one_read() {
    if !staged(&[MP3_VECTOR]) {
        return;
    }
    // The flag set after EVERY read of a whole run in turn (the face's worker setting it at any moment): each run ends
    // as Cancelled, and the face's source is never asked again once it is set (the counted door refuses first).
    for (kind, src) in [
        (Kind::Film, film_7gb() as Arc<dyn ReadAt>),
        (Kind::Sound, sound_2h() as Arc<dyn ReadAt>),
        (Kind::Picture, bytes_of(png(2000, 1500))),
    ] {
        let whole = Probe::new(src.clone(), u64::MAX, flag());
        assert!(!matches!(make(kind, whole.clone(), &Caps::HOST, &flag(), &mut TestHost::new()), Thumb::Nothing(_)));
        let n = whole.reads.load(Relaxed);
        for trip in 1..=n {
            let f = flag();
            let p = Probe::new(src.clone(), trip, f.clone());
            let t = make(kind, p.clone(), &Caps::HOST, &f, &mut TestHost::new());
            // The last read completing a run may leave nothing more to stop: the picture is then whole.
            if trip == n && !matches!(t, Thumb::Nothing(_)) {
                continue;
            }
            assert_eq!(t, Thumb::Nothing(Why::Cancelled), "{kind:?} flag after read {trip} of {n}");
            assert_eq!(p.after.load(Relaxed), 0, "{kind:?} flag after read {trip}");
        }
        println!("MEASURE cancel {kind:?}: the flag set after each of {n} reads, every run Cancelled within one read");
    }
    // A flag already set reads nothing.
    let f = Arc::new(AtomicBool::new(true));
    let p = Probe::new(film_7gb(), u64::MAX, f.clone());
    assert_eq!(make(Kind::Film, p.clone(), &Caps::HOST, &f, &mut TestHost::new()), Thumb::Nothing(Why::Cancelled));
    assert_eq!(p.reads.load(Relaxed), 0);
}

#[test]
fn amberthumbs_counted_door_counts_and_refuses() {
    let f = flag();
    let c = Counted::new(bytes_of(vec![7u8; 100]), 60, f.clone());
    let mut b = [0u8; 50];
    assert_eq!(c.read_at(0, &mut b), Ok(50));
    assert!(c.read_at(50, &mut b).is_err());
    assert_eq!((c.bytes(), c.stopped()), (50, Some(Why::OverBudget)));
    let c = Counted::new(bytes_of(vec![7u8; 100]), 1000, f.clone());
    f.store(true, Relaxed);
    assert!(c.read_at(0, &mut b).is_err());
    assert_eq!((c.bytes(), c.stopped()), (0, Some(Why::Cancelled)));
}

// ---- the scale ----

#[test]
fn amberthumbs_fitted_is_the_one_fit() {
    assert_eq!(scale::fitted(6000, 4000, 160, 120), (160, 106));
    assert_eq!(scale::fitted(3000, 2300, 160, 120), (156, 120));
    assert_eq!(scale::fitted(80, 60, 160, 120), (80, 60));
    assert_eq!(scale::fitted(0, 60, 160, 120), (0, 0));
    // A flat picture stays flat: the box average of one colour is that colour.
    let flat = vec![[10u8, 200, 30, 255]; 640 * 480].concat();
    let p = scale::into_box(640, 480, &flat, 160, 120).unwrap();
    assert!(p.rgba.chunks(4).all(|c| c == [10, 200, 30, 255]));
    assert!(scale::into_box(640, 480, &flat[..100], 160, 120).is_none());
}

#[test]
fn amberthumbs_peak_bound_is_stated_by_the_caps() {
    // C4: the worst single thumbnail's memory, from the face's caps (the host's: 2 x 32 MiB file + 2 x 128 MiB RGBA,
    // the head, the box).
    let host = Caps::HOST.peak_bytes();
    println!("MEASURE peak bound at the host caps: {host} B");
    assert_eq!(host, 2 * (32 << 20) + 2 * 4 * (1 << 25) + (256 << 10) + 160 * 120 * 4);
    let small = Caps { max_pixels: 1 << 22, max_file: 8 << 20, film_bytes: 4 << 20, jpeg_file: 8 << 20, coef_bytes: 8 << 20, jpeg_out_pixels: 1 << 20, ..Caps::HOST };
    assert!(small.peak_bytes() < host / 4);
}
