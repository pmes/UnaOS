// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FILMS (LEDGER SR1860): the picture a film shows when it begins dark. The films are written here, each picture's light in its bytes, and a
//! stand-in decoder paints it, so what is looked at, how often, and what was read is exact. Real codecs: handlers/matrix/tests/film_cost.rs.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use common::{Probe, TestHost};
use demux_core::TrackKind;
use demux_core::build::{MediaTrack, MkvOptions, Mp4Options, SampleSpec, TrackSpec, mkv, mp4};
use thumb_core::{Caps, FirstPicture, Host, Kind, Packet, ReadAt, Rgba, Thumb, Track, Why, make};

/// Paints a packet's first byte as light. A `held` one gives its picture only when asked for it.
struct Paint {
    decodes: Arc<AtomicU64>,
    lag: bool,
    has: Option<u8>,
}
fn flat(light: u8) -> Rgba {
    Rgba { w: 16, h: 9, rgba: [light, light, light, 255].repeat(144) }
}
impl FirstPicture for Paint {
    fn decode(&mut self, p: &Packet) -> Result<Option<Rgba>, ()> {
        self.decodes.fetch_add(1, Relaxed);
        self.has = Some(p.data[0]);
        Ok(if self.lag { None } else { Some(flat(p.data[0])) })
    }
    fn held(&mut self) -> Option<Rgba> {
        self.has.take().map(flat)
    }
}
struct Painter {
    decodes: Arc<AtomicU64>,
    lag: bool,
}
impl Host for Painter {
    fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
        Some(Box::new(Paint { decodes: self.decodes.clone(), lag: self.lag, has: None }))
    }
    fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
        TestHost::new().bare_audio(src)
    }
}

/// 60 seconds of one picture a second, `key`: every how many-th is a keyframe, `light` at each second.
fn film(key: usize, light: impl Fn(usize) -> u8) -> MediaTrack {
    let spec = TrackSpec { id: 1, kind: TrackKind::Video, fourcc: *b"vp09", config_box: Some(*b"vpcC"), codec_id: "V_VP9", config: vec![1, 0, 0, 0, 0, 10, 0x82, 1, 1, 1, 0, 0], timescale: 1000, width: 16, height: 9, sample_rate: 0, channels: 0, bit_depth: 0, default_duration_ns: 0 };
    let samples = (0..60).map(|i| SampleSpec { data: vec![light(i); 5_000], dts: i as i64 * 1000, pts: i as i64 * 1000, duration: 1000, keyframe: i % key == 0 }).collect();
    MediaTrack { spec, samples }
}
fn mp4_of(t: &MediaTrack) -> Vec<u8> {
    mp4(std::slice::from_ref(t), &Mp4Options::default())
}
fn webm(t: &MediaTrack, cues: bool) -> Vec<u8> {
    mkv(std::slice::from_ref(t), &MkvOptions { webm: true, cues, duration: true, cluster_blocks: 5, ..Default::default() })
}
/// The light shown, how many pictures were decoded, and what was read: (reads, bytes).
fn shown(b: Vec<u8>, lag: bool) -> (u8, u64, (u64, u64)) {
    let decodes: Arc<AtomicU64> = Default::default();
    let flag = Arc::new(AtomicBool::new(false));
    let src = Probe::new(Arc::new(b), u64::MAX, flag.clone());
    match make(Kind::Film, src.clone(), &Caps::HOST, &flag, &mut Painter { decodes: decodes.clone(), lag }) {
        Thumb::Still { pic, length_ns, of } => {
            assert_eq!((length_ns, of), (Some(60_000_000_000), Some((16, 9))));
            (pic.rgba[0], decodes.load(Relaxed), (src.reads.load(Relaxed), src.bytes.load(Relaxed)))
        }
        t => panic!("{t:?}"),
    }
}

/// Every case by a table, by an index and with no index of the keyframes, the decoder giving its picture at once or only when asked.
#[test]
fn films_what_is_shown() {
    let roads: [(&str, fn(&MediaTrack) -> Vec<u8>); 3] = [("MP4", mp4_of), ("WebM", |t| webm(t, true)), ("WebM without Cues", |t| webm(t, false))];
    for (road, file) in roads {
        for lag in [false, true] {
            let is = |what: &str, t: &MediaTrack, light: u8, decodes: u64| {
                let (l, n, _) = shown(file(t), lag);
                assert_eq!((l, n), (light, decodes), "{road}, {what}, lag {lag}");
            };
            // A keyframe every 5 s: those at or before 6, 15 and 30 s are at 5, 15 and 30.
            is("light from the start", &film(5, |i| 200 - i as u8), 200, 1);
            is("a fade from white: white can be seen", &film(5, |i| if i < 3 { 255 } else { 90 }), 255, 1);
            is("a fade from black of 3 s", &film(5, |i| if i < 3 { 0 } else { 100 + i as u8 }), 105, 2);
            is("dark for 12 s", &film(5, |i| if i < 12 { 4 } else { 100 + i as u8 }), 115, 3);
            is("dark almost to its half", &film(5, |i| if i < 29 { 4 } else { 100 + i as u8 }), 130, 4);
            is("dark past its half", &film(5, |i| if i < 31 { 4 } else { 255 }), 4, 4);
            is("dark throughout", &film(5, |i| i as u8 / 2), 0, 4);
            is("dusk is no dark", &film(5, |i| 33 + i as u8), 33, 1);
            is("the darkest that cannot be seen", &film(5, |i| if i == 0 { 32 } else { 150 }), 150, 2);
            // One keyframe: there is nothing to look at but it. (FILM-DARK-ONE-KEY is owed.)
            is("one keyframe, fading in", &film(99, |i| if i < 2 { 0 } else { 200 }), 0, 1);
            // One at 0 and one at 20 s: the first two places are the first keyframe, which is not looked at twice.
            is("keyframes far apart", &film(20, |i| if i < 10 { 0 } else { 100 + i as u8 }), 120, 2);
        }
    }
}

/// A few pixels of light in the dark are not a picture; one in a hundred is.
#[test]
fn films_a_speck_is_not_a_picture() {
    struct Specks(u32, Arc<AtomicU64>);
    impl FirstPicture for Specks {
        fn decode(&mut self, _: &Packet) -> Result<Option<Rgba>, ()> {
            self.1.fetch_add(1, Relaxed);
            let mut p = Rgba { w: 100, h: 50, rgba: [0, 0, 0, 255].repeat(5000) };
            p.rgba[..self.0 as usize * 4].fill(255);
            Ok(Some(p))
        }
    }
    struct H(u32, Arc<AtomicU64>);
    impl Host for H {
        fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
            Some(Box::new(Specks(self.0, self.1.clone())))
        }
        fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
            TestHost::new().bare_audio(src)
        }
    }
    for (specks, decodes) in [(49, 4), (50, 1)] {
        let mut h = H(specks, Default::default());
        make(Kind::Film, Arc::new(mp4_of(&film(5, |_| 0))), &Caps::HOST, &Default::default(), &mut h);
        assert_eq!(h.1.load(Relaxed), decodes, "{specks} of 5000");
    }
}

/// Whatever ends the search, the first picture is there: the file stops short, a read fails, the bytes are spent, a picture does not decode.
#[test]
fn films_what_fails_leaves_the_first_picture() {
    let t = film(5, |i| if i < 29 { 7 } else { 200 });
    // Cut off, as a broken download or a recording that was broken off is: a dark one shows its first picture wherever a light one shows
    // anything at all (most containers cut short do not open, as before there was this rule).
    let live = |t: &MediaTrack| mkv(std::slice::from_ref(t), &MkvOptions { webm: true, cluster_blocks: 5, unknown_size_segment: true, ..Default::default() });
    let roads: [&dyn Fn(&MediaTrack) -> Vec<u8>; 4] = [&mp4_of, &|t| webm(t, true), &|t| webm(t, false), &live];
    let mut opened = 0;
    for (n, road) in roads.iter().enumerate() {
        for part in [10, 25, 60, 90] {
            let show = |t: &MediaTrack| {
                let b = road(t);
                let mut h = Painter { decodes: Default::default(), lag: false };
                match make(Kind::Film, Arc::new(b[..b.len() * part / 100].to_vec()), &Caps::HOST, &Default::default(), &mut h) {
                    Thumb::Still { pic, .. } => Some(pic.rgba[0]),
                    _ => None,
                }
            };
            let (light, dark) = (show(&film(5, |_| 200)), show(&film(5, |_| 7)));
            assert_eq!(light.map(|_| 7), dark, "road {n}, {part} %");
            opened += dark.is_some() as u32;
        }
    }
    assert!(opened >= 3, "{opened}");
    // The bytes of the whole thumbnail are one cap: enough for the first picture and the next, not for all.
    let b = mp4_of(&t);
    let (_, all, (_, whole)) = shown(b.clone(), false);
    let light = shown(mp4_of(&film(5, |_| 200)), false).2.1;
    assert_eq!(all, 4);
    for cap in [light, light + (whole - light) / 2] {
        let mut h = Painter { decodes: Default::default(), lag: false };
        let t = make(Kind::Film, Arc::new(b.clone()), &Caps { film_bytes: cap, ..Caps::HOST }, &Default::default(), &mut h);
        let Thumb::Still { pic, .. } = t else { panic!("{cap}: {t:?}") };
        assert_eq!(pic.rgba[0], 7, "{cap}");
        assert!(h.decodes.load(Relaxed) < 4);
    }
    // Told to stop between two pictures: no more is read or decoded.
    let all = shown(b.clone(), false).2.0;
    for trip in 1..=all {
        let flag = Arc::new(AtomicBool::new(false));
        let src = Probe::new(Arc::new(b.clone()), trip, flag.clone());
        let mut h = Painter { decodes: Default::default(), lag: false };
        let t = make(Kind::Film, src.clone(), &Caps::HOST, &flag, &mut h);
        assert!(src.after.load(Relaxed) == 0 && !matches!(t, Thumb::Still { ref pic, .. } if pic.rgba[0] == 200 && trip < all), "{trip} of {all}: {t:?}");
        assert!(matches!(t, Thumb::Still { .. } | Thumb::Nothing(Why::Cancelled)), "{trip}: {t:?}");
    }
}

/// A film that does not begin dark is read as it was before there was this rule: the reads and bytes of each of these at 44651ab56.
#[test]
fn films_a_light_one_reads_what_it_did() {
    let t = film(5, |_| 200);
    let read = [mp4_of(&t), webm(&t, true), webm(&t, false)].map(|b| shown(b, false).2);
    assert_eq!(read, [(6, 38_496), (7, 71_761), (4, 70_544)]);
}

/// demux_core's two-hour WebM without Cues, 8 Mb/s, by a decoder that finds every picture dark: what that costs. The light one's pin is
/// thumbs.rs's (6 calls, 102,056 B, one picture).
#[test]
fn films_a_dark_one_without_cues_costs() {
    let src = demux_core::testkit::Webm::new(8);
    struct Dark(Arc<AtomicU64>);
    impl FirstPicture for Dark {
        fn decode(&mut self, _: &Packet) -> Result<Option<Rgba>, ()> {
            self.0.fetch_add(1, Relaxed);
            Ok(Some(flat(9)))
        }
    }
    struct H(Arc<AtomicU64>);
    impl Host for H {
        fn video(&mut self, _: &Track) -> Option<Box<dyn FirstPicture>> {
            Some(Box::new(Dark(self.0.clone())))
        }
        fn bare_audio(&mut self, src: Arc<dyn ReadAt>) -> Box<dyn audio_core::io::Read> {
            TestHost::new().bare_audio(src)
        }
    }
    let mut h = H(Default::default());
    let t = make(Kind::Film, src.clone(), &Caps::HOST, &Default::default(), &mut h);
    assert!(matches!(t, Thumb::Still { ref pic, .. } if pic.rgba[0] == 9), "{t:?}");
    assert_eq!((h.0.load(Relaxed), src.calls.load(Relaxed), src.read.load(Relaxed)), (4, 558, 11_475_212));
}
