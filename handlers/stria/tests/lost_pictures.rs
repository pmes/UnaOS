// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SR10876: an H.265 film with a torn picture goes on, in the Player, the render and the export: the last good picture is held, the sound and the
//! clock run, and who asked is told how many were lost.

mod common;
#[path = "common/hevc_film.rs"]
mod hevc_film;
#[path = "common/h264_film.rs"]
mod h264_film;

use std::sync::{Arc, Mutex};

use common::SharedFeed;
use gneiss_pal::dsp::avsync::ManualTime;
use hevc_film::{film, film_full_range, film_of, film_with, film_zeroed, pcm, reordered};
use stria::media::{Player, Tick};
use stria::nle::{RenderError, RenderReport, RenderSink, Sources, render};
use timeline_core::render::FrameSink;

#[derive(Default)]
struct Got(Vec<Vec<u8>>, usize);
impl RenderSink for Got {
    fn frame(&mut self, _: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0.push(rgba.to_vec());
    }
    fn pcm(&mut self, _: i64, _: u32, _: u16, s: &[f32]) {
        self.1 += s.len();
    }
}

fn rendered(n: usize, torn: &dyn Fn(usize) -> bool) -> (Got, Result<RenderReport, RenderError>) {
    render_of(n, &film(n, torn))
}

fn render_of(n: usize, film: &[u8]) -> (Got, Result<RenderReport, RenderError>) {
    let (tl, src) = Sources::from_media("A", film, 25).unwrap().unwrap();
    let mut got = Got::default();
    let r = render(&tl, 0..n as i64, &src, &mut got);
    (got, r)
}

/// What stands at place `k` of a film that lost `lost`: the picture's own number, that of the last good one, or none (black).
fn stands(k: usize, lost: &std::ops::Range<usize>) -> Option<usize> {
    if lost.contains(&k) { lost.start.checked_sub(1) } else { Some(k) }
}

const CASES: [(&str, usize, std::ops::Range<usize>); 4] = [("mid-group", 13, 13..20), ("an IDR", 10, 10..20), ("the first", 0, 0..10), ("the last group", 25, 25..30)];

#[test]
fn a_render_holds_the_last_good_picture() {
    let clean = rendered(30, &|_| false);
    clean.1.unwrap();
    let black = [0u8, 0, 0, 255].repeat(32 * 32);
    for (what, at, lost) in CASES {
        let (got, r) = rendered(30, &|k| k == at);
        let r = r.unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!((got.0.len(), got.1), (30, clean.0.1), "{what}: every frame, and all the sound");
        for (k, f) in got.0.iter().enumerate() {
            assert!(*f == *stands(k, &lost).map_or(&black, |g| &clean.0.0[g]), "{what}: frame {k} is {:?}", &f[..4]);
        }
        assert_eq!(r.lost_pictures, lost.len() as u64, "{what}");
        let _ = r;
    }
}

/// SR10961: black before the first good picture has the stream's own size, though the file states another: a sink that follows the size and one
/// that keeps the first are given one size all through.
#[test]
fn black_has_the_streams_own_size() {
    #[derive(Default)]
    struct Sizes(Vec<(u32, u32, [u8; 4])>);
    impl RenderSink for Sizes {
        fn frame(&mut self, _: i64, w: u32, h: u32, rgba: &[u8]) {
            self.0.push((w, h, rgba[..4].try_into().unwrap()));
        }
        fn pcm(&mut self, _: i64, _: u32, _: u16, _: &[f32]) {}
    }
    impl FrameSink for Sizes {
        fn present(&mut self, _: i64, w: u32, h: u32, rgba: &[u8]) {
            self.0.push((w, h, rgba[..4].try_into().unwrap()));
        }
    }
    for stated in [(640, 352), (64, 48)] {
        let bytes = film_of((40, 22), stated, 20, &|k| k == 0);
        let (mut tl, src) = Sources::from_media("A", &bytes, 25).unwrap().unwrap();
        tl.sources.iter_mut().for_each(|s| s.size_policy = timeline_core::SizePolicy::Adopt);
        let mut got = Sizes::default();
        render(&tl, 0..20, &src, &mut got).unwrap();
        let time = ManualTime::new();
        let mut p = Player::open(bytes, Arc::new(time.clone()), None, 60).unwrap();
        p.play();
        let mut shown = Sizes::default();
        for _ in 0..100 {
            if p.tick(&mut shown) == Tick::Ended {
                break;
            }
            time.advance(16_666_667);
        }
        for (what, got) in [("render", got.0), ("player", shown.0)] {
            assert_eq!(got.len(), 20, "{what}");
            for (k, f) in got.iter().enumerate() {
                assert_eq!((f.0, f.1), (640, 352), "{what}, stated {stated:?}: frame {k}");
                assert_eq!(f.2 == [0, 0, 0, 255], k < 10, "{what}: frame {k}");
            }
        }
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-size-{}-{}", std::process::id(), stated.0));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = stria::nle_export::I420Raw::default();
        let size = raw.size();
        stria::nle_export::export(&tl, 0..20, &src, &dir, Box::new(raw), stria::nle_export::AudioOut::Wav).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(size.get(), Some((640, 352)), "the size an export keeps");
    }
}

/// SR10961: on a full-range track black is luma 0.
#[test]
fn black_is_black_on_a_full_range_track() {
    let (got, r) = render_of(10, &film_full_range());
    r.unwrap();
    assert_eq!(got.0.len(), 10);
    assert!(got.0.iter().all(|f| *f == [0u8, 0, 0, 255].repeat(32 * 32)), "{:?}", &got.0[0][..4]);
}

/// SR10879: a sample that is all zeros is a lost picture, as a torn one is.
#[test]
fn a_zeroed_sample_is_held_over() {
    let clean = rendered(30, &|_| false).0;
    let black = [0u8, 0, 0, 255].repeat(32 * 32);
    for (at, lost) in [(0, 0..10), (10, 10..20), (13, 13..20), (29, 29..30)] {
        let (got, r) = render_of(30, &film_zeroed(30, &|k| k == at));
        let r = r.unwrap();
        for (k, f) in got.0.iter().enumerate() {
            assert!(*f == *stands(k, &lost).map_or(&black, |g| &clean.0[g]), "zeroed {at}: frame {k}");
        }
        assert_eq!((got.0.len(), r.lost_pictures), (30, lost.len() as u64), "zeroed {at}");
    }
}

/// SR10967: a sample with no picture in it. In a group it is a hole in the film's time and no loss: the picture before it stands on, nothing says that
/// it is held, and every later one keeps its time. In an entry picture's place the picture is lost, with those that need it. In the Player, the render,
/// the export and the still alike.
#[test]
fn a_sample_with_no_picture_shifts_nothing() {
    use stria::nle_export::{AudioOut, I420Raw, export};
    type Film = fn(usize, &dyn Fn(usize) -> Option<Vec<u8>>) -> Vec<u8>;
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-no-picture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let black = [0u8, 0, 0, 255].repeat(32 * 32);
    for (codec, make, sei) in [("h265", film_with as Film, vec![0, 0, 0, 3, 0x4e, 1, 0x80]), ("h264", h264_film::film as Film, vec![0, 0, 0, 4, 6, 5, 0, 0x80])] {
        let clean = render_of(30, &make(30, &|_| None)).0;
        for bytes in [vec![], sei] {
            for (at, lost) in [(19, 0..0), (29, 0..0), (10, 10..20), (0, 0..10)] {
                let what = format!("{codec}, {} bytes at {at}", bytes.len());
                let film = make(30, &|k| (k == at).then(|| bytes.clone()));
                let stands = |k: usize| if lost.is_empty() && k == at { Some(at - 1) } else { stands(k, &lost) };
                let (got, r) = render_of(30, &film);
                assert_eq!((got.0.len(), got.1, r.unwrap().lost_pictures), (30, clean.1, lost.len() as u64), "{what}");
                for k in 0..30 {
                    assert!(got.0[k] == *stands(k).map_or(&black, |g| &clean.0[g]), "{what}: frame {k}");
                }
                let time = ManualTime::new();
                let mut p = Player::open(film.clone(), Arc::new(time.clone()), None, 60).unwrap();
                p.play();
                let (mut sink, mut ended) = (Shown(Vec::new(), 0), false);
                for _ in 0..150 {
                    ended = p.tick(&mut sink) == Tick::Ended;
                    if ended {
                        break;
                    }
                    time.advance(16_666_667);
                }
                assert_eq!((ended, p.stopped(), p.info().lost_pictures), (true, None, lost.len() as u64), "{what}");
                assert_eq!(sink.0.iter().map(|s| s.0).collect::<Vec<_>>(), (0..30).map(|k| k as i64 * 40_000_000).collect::<Vec<_>>(), "{what}: the Player's times");
                let (tl, src) = Sources::from_media("A", &film, 25).unwrap().unwrap();
                let to = dir.join(format!("{codec}-{at}-{}", bytes.len()));
                std::fs::create_dir_all(&to).unwrap();
                let r = export(&tl, 0..30, &src, &to, Box::new(I420Raw::default()), AudioOut::Wav).unwrap();
                assert_eq!((r.frames, r.lost_words().is_empty()), (30, lost.is_empty()), "{what}: the export");
                let mut f = face_over(&dir, &film);
                f.state.seek(at as i64);
                assert!(f.verb(&format!("frame {}", dir.join("still.png").display())));
                assert_eq!(f.frame_message().is_some_and(|m| m.ends_with("(stands for a lost picture)")), !lost.is_empty(), "{what}: the still");
            }
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// SR10966: the same rule in H.264: a picture torn, all zeros, or not whole in its lengths is held over by the render and the Player, an empty sample
/// costs nothing but the pictures that miss the one it should have held, and who asked is told; an export says how many of its frames are held ones.
#[test]
fn an_h264_film_goes_on_over_a_loss() {
    let clean = render_of(30, &h264_film::film(30, &|_| None));
    assert_eq!((clean.0.0.len(), clean.1.unwrap().lost_pictures), (30, 0));
    assert!((1..30).all(|k| clean.0.0[k] != clean.0.0[k - 1]));
    let black = [0u8, 0, 0, 255].repeat(32 * 32);
    for (at, lost) in [(13, 13..20), (10, 10..20), (0, 0..10), (29, 29..30)] {
        for bad in [h264_film::coded(at, true), vec![0; 512], vec![0x55; 64]] {
            let film = h264_film::film(30, &|k| (k == at).then(|| bad.clone()));
            let (got, r) = render_of(30, &film);
            let r = r.unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!((got.0.len(), got.1, r.lost_pictures), (30, clean.0.1, lost.len() as u64), "{at}");
            let time = ManualTime::new();
            let mut p = Player::open(film, Arc::new(time.clone()), None, 60).unwrap();
            p.play();
            let mut sink = Shown(Vec::new(), 0);
            for _ in 0..150 {
                if p.tick(&mut sink) == Tick::Ended {
                    break;
                }
                time.advance(16_666_667);
            }
            assert_eq!((sink.0.len(), p.stopped(), p.info().lost_pictures), (30, None, lost.len() as u64), "{at}");
            for k in 0..30 {
                let want = stands(k, &lost).map_or(&black, |g| &clean.0.0[g]);
                assert!(got.0[k] == *want, "lost {at}: frame {k} of the render is {:?}", &got.0[k][..4]);
                assert!(sink.0[k].2 == *want, "lost {at}: frame {k} of the Player is {:?}", &sink.0[k].2[..4]);
            }
        }
    }
    let (got, r) = render_of(30, &h264_film::film(30, &|k| (k == 19).then(Vec::new)));
    assert_eq!((got.0.len(), r.unwrap().lost_pictures), (30, 0));
    assert!(got.0[19] == clean.0.0[18] && got.0[20] == clean.0.0[20]);

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-h264-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (torn, words) in [(99, ""), (29, "; 1 frame stands for a lost picture of the film"), (13, "; 7 frames stand for lost pictures of the film"), (0, "; 10 frames stand for lost pictures of the film")] {
        use stria::nle_export::{AudioOut, I420Raw, export};
        let (tl, src) = Sources::from_media("A", &h264_film::film(30, &|k| (k == torn).then(|| h264_film::coded(k, true))), 25).unwrap().unwrap();
        let to = dir.join(torn.to_string());
        std::fs::create_dir_all(&to).unwrap();
        let r = export(&tl, 0..30, &src, &to, Box::new(I420Raw::default()), AudioOut::Wav).unwrap();
        assert_eq!((r.frames, r.lost_words()), (30, words.to_string()), "the export, lost {torn}");
    }
    let mut f = face_over(&dir, &h264_film::film(30, &|k| (k == 13).then(|| h264_film::coded(13, true))));
    for (t, lost) in [(12, false), (15, true), (20, false)] {
        f.state.seek(t);
        let _ = f.frames();
        assert_eq!(f.frame_lost(), lost, "the preview at {t}"); // the row may still hold the line of the still before
        assert!(!lost || f.message_text().is_some_and(|m| m.starts_with("frame (stands for a lost picture)")), "{:?}", f.message_text());
        assert!(f.verb(&format!("frame {}", dir.join("still.png").display())));
        assert_eq!(f.frame_message().is_some_and(|m| m.ends_with("(stands for a lost picture)")), lost, "the still at {t}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// SR11083: a clip that begins inside an intra refresh shows its first good picture at its head, at the times of those before it; nothing is lost, and
/// who asked is told how many. So for a film that begins there, and for a range that is entered at a later refresh.
#[test]
fn a_clip_that_begins_inside_a_refresh_says_so() {
    use stria::nle_export::{AudioOut, I420Raw, export};
    let film = h264_film::film_keyed(24, 8, &|k| Some(h264_film::refreshed(k)));
    let (got, r) = render_of(24, &film);
    let r = r.unwrap();
    assert_eq!((got.0.len(), r.lost_pictures, r.lead_in_pictures), (24, 0, 3));
    assert!(got.0[0] == got.0[3] && got.0[1] == got.0[3] && got.0[2] == got.0[3] && got.0[7] != got.0[8] && got.0[11] != got.0[10]);

    // samples 8 to 10 cannot be shown for a start at 9: two of the range's frames stand for them
    let (tl, src) = Sources::from_media("A", &film, 25).unwrap().unwrap();
    let mut late = Got::default();
    let r = render(&tl, 9..24, &src, &mut late).unwrap();
    assert_eq!((late.0.len(), r.lost_pictures, r.lead_in_pictures), (15, 0, 2));
    assert!(late.0[..2].iter().all(|f| *f == got.0[11]) && late.0[2..] == got.0[11..]);
    assert_eq!((src.lost_pictures(timeline_core::SourceId(0)), src.lead_in_pictures(timeline_core::SourceId(0))), (0, 3));

    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lead-in-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let r = export(&tl, 0..24, &src, &dir, Box::new(I420Raw::default()), AudioOut::Wav).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!((r.frames, r.lost_pictures, r.lead_in_pictures, r.lost_words()), (24, 0, 3, "; 3 frames at the start show a later picture: the clip begins mid-refresh".to_string()));
    let words = |lost_pictures, lead_in_pictures| stria::nle_export::ExportReport { lost_pictures, lead_in_pictures, ..Default::default() }.lost_words();
    assert_eq!(words(0, 1), "; 1 frame at the start shows a later picture: the clip begins mid-refresh");
    assert_eq!(words(2, 0) + &words(0, 3), words(2, 3));

    let time = ManualTime::new();
    let mut p = Player::open(film, Arc::new(time.clone()), None, 60).unwrap();
    p.play();
    let mut sink = Shown(Vec::new(), 0);
    for _ in 0..150 {
        if p.tick(&mut sink) == Tick::Ended {
            break;
        }
        time.advance(16_666_667);
    }
    assert_eq!((p.stopped(), p.info().lost_pictures, p.info().lead_in_pictures), (None, 0, 3));
    assert!(sink.0[0].2 == got.0[3] && sink.0.last().unwrap().2 == got.0[23]);

    // a film without that says nothing of it, and a torn one has only losses
    let (_, r) = render_of(30, &h264_film::film(30, &|k| (k == 0).then(|| vec![0; 512])));
    assert_eq!(r.map(|r| (r.lost_pictures, r.lead_in_pictures)).unwrap(), (10, 0));
}

/// Pictures coded out of order: the lost ones take their places in the film's order, and none that is good is hidden by them.
#[test]
fn a_loss_among_reordered_pictures_keeps_the_order() {
    let clean = render_of(30, &reordered(30, &|_| false)).0;
    assert_eq!(clean.0.len(), 30);
    // One that others need (and the one coded after it is shown before it); one nobody needs; one of the last group; the group's first.
    for (at, lost) in [(14, 13..20), (13, 13..14), (28, 27..30), (29, 29..30), (20, 20..30), (0, 0..10)] {
        let (got, r) = render_of(30, &reordered(30, &|k| k == at));
        let r = r.unwrap_or_else(|e| panic!("{at}: {e}"));
        assert_eq!(got.0.len(), 30, "{at}");
        for (k, f) in got.0.iter().enumerate() {
            match stands(k, &lost) {
                Some(g) => assert!(*f == clean.0[g], "torn {at}: frame {k} is {:?}, not {g}", &f[..4]),
                None => assert_eq!(f[..4], [0, 0, 0, 255], "torn {at}: frame {k}"),
            }
        }
        assert_eq!(r.lost_pictures, lost.len() as u64, "{at}");
        let _ = r;
    }
}

struct Shown(Vec<(i64, i64, Vec<u8>)>, i64);
impl FrameSink for Shown {
    fn present(&mut self, pts_ns: i64, _: u32, _: u32, rgba: &[u8]) {
        self.0.push((pts_ns, self.1, rgba.to_vec()));
    }
}

/// The Player on the sound's clock: every picture's time is met, the sound is whole, and the count is told.
#[test]
fn the_player_goes_on_over_a_loss() {
    let clean = rendered(30, &|_| false).0;
    let black = [0u8, 0, 0, 255].repeat(32 * 32);
    for (what, at, lost) in CASES {
        let time = ManualTime::new();
        let (node, feed) = resonance::stream_pair_channels(48_000, 2, 24_000);
        let mut graph = resonance::AudioGraph::new(48_000.0);
        graph.add_node(Box::new(node));
        let mut p = Player::open(film(30, &|k| k == at), Arc::new(time.clone()), Some(Box::new(SharedFeed(Arc::new(Mutex::new(feed))))), 60).unwrap();
        p.play();
        let (mut sink, mut played, mut owed, mut ended) = (Shown(Vec::new(), 0), Vec::new(), 0, false);
        for _ in 0..150 {
            sink.1 = p.clock_ns();
            ended = p.tick(&mut sink) == Tick::Ended;
            if ended {
                break;
            }
            time.advance(16_666_667);
            owed += 800;
            while owed >= resonance::BLOCK_SIZE {
                played.extend(graph.process_stereo().0.iter().map(|&x| (x * 32768.0).round() as i16));
                owed -= resonance::BLOCK_SIZE;
            }
        }
        assert_eq!((ended, p.stopped()), (true, None), "{what}");
        assert_eq!(sink.0.len(), 30, "{what}");
        for (k, (pts, clock, rgba)) in sink.0.iter().enumerate() {
            assert_eq!(*pts, k as i64 * 40_000_000, "{what}");
            assert!((pts - clock).abs() <= 8_333_334, "{what}: picture {k} at {clock}");
            assert!(*rgba == *stands(k, &lost).map_or(&black, |g| &clean.0[g]), "{what}: picture {k}");
        }
        let first = played.iter().position(|&x| x != 0).unwrap();
        let want = pcm(30);
        assert!(played[first..first + 50_000] == want[1..50_001], "{what}: the sound");
        assert_eq!(p.info().lost_pictures, lost.len() as u64, "{what}");
    }
}

/// PLAYER-LOST-LIVE: each frame on the bus says how many pictures were lost so far.
#[test]
fn a_frame_on_the_bus_counts_the_lost_pictures() {
    use bandy::{SMessage, Synapse};
    let dir = common::fresh_dir("lost_pictures", "bus");
    for (torn, most) in [(None, 0), (Some(13), 7)] {
        let path = dir.join(format!("{most}.mp4"));
        std::fs::write(&path, film(30, &|k| Some(k) == torn)).unwrap();
        let url = format!("file://{}", path.display());
        let synapse = Synapse::new();
        let mut rx = synapse.subscribe();
        let _svc = stria::media_bus::MediaService::spawn(synapse.clone(), 120, false);
        synapse.fire(SMessage::PlayMedia { url: url.clone(), title: String::new(), mime: String::new() });
        let (mut counts, t0) = (Vec::new(), std::time::Instant::now());
        loop {
            assert!(t0.elapsed().as_secs() < 30, "no end in {counts:?}");
            match rx.try_recv() {
                Ok(SMessage::MediaFrame { lost_pictures, .. }) => counts.push(lost_pictures),
                Ok(SMessage::MediaEnded { .. }) => break,
                Ok(SMessage::MediaError { error, .. }) => panic!("{error}"),
                Ok(_) => {}
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(1)),
            }
        }
        assert_eq!((counts.first(), counts.last()), (Some(&0), Some(&most)), "{counts:?}");
        assert!(counts.is_sorted(), "{counts:?}");
    }
}

/// An export that met a loss says so in its result; one that met none says nothing.
#[test]
fn an_export_tells_of_a_loss() {
    use stria::nle_export::{AudioOut, I420Raw, export};
    for (torn, words) in [(99, ""), (29, "; 1 frame stands for a lost picture of the film"), (13, "; 7 frames stand for lost pictures of the film")] {
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-{}-{torn}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tl, src) = Sources::from_media("A", &film(30, &|k| k == torn), 25).unwrap().unwrap();
        let r = export(&tl, 0..30, &src, &dir, Box::new(I420Raw::default()), AudioOut::Wav).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(r.frames, 30);
        assert_eq!(r.lost_words(), words);
        let _ = words;
    }
}

/// One lost picture costs what needs it, however many that are: the film goes on to the next picture it is whole again at, 700 or 5,000 later, and to its
/// end. So where an H.264 film has recovery points, and the loss comes before the first of them.
#[test]
fn a_film_goes_on_however_far_the_next_entry_is() {
    const NONE: usize = usize::MAX;
    // (pictures, an IDR every, a recovery point every, the first whole one behind the loss)
    for (n, every, point, back) in [(1400, 700, NONE, 700), (5010, 5000, NONE, 5000), (1400, 9000, 650, 665)] {
        for hevc in [false, true] {
            if hevc && point != NONE {
                continue;
            }
            let own = |k| h264_film::far(k, every, point);
            let of = |bad: Option<&[u8]>| {
                let of = |k: usize| bad.filter(|_| k == 6).map(<[u8]>::to_vec);
                if hevc { hevc_film::film_far(n, every, &of) } else { h264_film::film_keyed(n, every, &|k| Some(of(k).unwrap_or_else(|| own(k)))) }
            };
            let what = format!("hevc {hevc}, an entry at {back}");
            let clean = render_of(n, &of(None));
            assert_eq!((clean.0.0.len(), clean.1.unwrap().lost_pictures), (n, 0), "{what}");
            assert!((1..n).all(|k| clean.0.0[k] != clean.0.0[k - 1]), "{what}");
            // not there: that one is not counted, and those that miss it are
            for (bad, lost) in [(&[][..], back - 7), (&[0; 512], back - 6)] {
                let (got, r) = render_of(n, &of(Some(bad)));
                let r = r.unwrap_or_else(|e| panic!("{what}, {} bytes: {e}, {} pictures", bad.len(), got.0.len()));
                assert_eq!((got.0.len(), got.1, r.lost_pictures), (n, clean.0.1, lost as u64), "{what}, {} bytes", bad.len());
                for k in 0..n {
                    assert!(got.0[k] == clean.0.0[if (6..back).contains(&k) { 5 } else { k }], "{what}, {} bytes: picture {k}", bad.len());
                }
            }
        }
    }
}

/// Every picture torn: a short film is black to its end, with its sound; so is a long one.
#[test]
fn a_film_torn_all_through_is_black_to_its_end() {
    for n in [30, 700] {
        let (got, r) = rendered(n, &|_| true);
        assert_eq!((got.0.len(), r.map(|r| r.lost_pictures)), (n, Ok(n as u64)));
        assert!(got.0.iter().all(|f| f[..4] == [0, 0, 0, 255]));
    }
}

/// The editor's face over a film whose 14th picture is torn.
fn face(dir: &std::path::Path) -> stria::nle_face::Face {
    face_over(dir, &film(30, &|k| k == 13))
}

fn face_over(dir: &std::path::Path, film: &[u8]) -> stria::nle_face::Face {
    use stria::nle_face::{EditorState, PixelOrder};
    let (tl, src) = Sources::from_media("A", film, 25).unwrap().unwrap();
    stria::nle_face::Face::new(EditorState::new(tl), src, (320, 160), PixelOrder::Rgba, false).with_doc(Some(&dir.join("reel.edl")))
}

/// SR10962: a still saved where the film's picture is lost says that it stands for one.
#[test]
fn a_saved_still_says_that_it_stands_for_a_lost_picture() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-still-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = face(&dir);
    for (t, line) in [(12, "frame: still.png"), (15, "frame: still.png (stands for a lost picture)"), (20, "frame: still.png")] {
        f.state.seek(t);
        assert!(f.verb(&format!("frame {}", dir.join("still.png").display())));
        assert_eq!(f.frame_message(), Some(line), "at {t}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// SR10969: the preview says so too, on its message row and in the same words: at a seek, at a paint of the frame it holds, while it plays at any rate
/// and backward, in the source monitor, and in a slip's view.
#[test]
fn the_preview_says_that_it_stands_for_a_lost_picture() {
    use stria::nle_face::Face;
    let words = "frame (stands for a lost picture)";
    /// A device that has played whatever it is given.
    struct Out(u64);
    impl stria::media::AudioOut for Out {
        fn push(&mut self, s: &[f32]) -> usize {
            self.0 += s.len() as u64 / 2;
            s.len()
        }
        fn consumed(&self) -> u64 {
            self.0
        }
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-preview-{}", std::process::id()));
    let says = |f: &Face| f.message_text().is_some_and(|m| m.contains(words));
    let grey = |f: &Face| f.still().map(|s| s.rgba[0]);
    let mut f = face(&dir);
    let _ = f.frames();
    let plain = f.message_text();
    f.state.seek(12);
    let _ = f.frames();
    let held = grey(&f); // the picture that stands for 13 to 19
    for t in [12, 13, 19, 20, 15, 15, 5] {
        f.state.seek(t);
        let _ = f.frames();
        assert_eq!(says(&f), (13..20).contains(&t), "at {t}: {:?}", f.message_text());
        if !says(&f) {
            assert_eq!(f.message_text(), plain, "at {t}");
        }
    }
    f.state.seek(15);
    f.state.select(0, 0).unwrap();
    let _ = f.frames();
    let line = f.reel_line().unwrap();
    assert_eq!(f.message_text(), Some(format!("{words} | {line}")));
    f.notes.error = Some("an error".into());
    assert_eq!(f.message_text().as_deref(), Some("an error"));

    // played: what is said goes by the picture that is shown
    for (rate, from) in [(1, 0), (2, 0), (4, 0), (-1, 25), (-4, 27)] {
        let mut f = face(&dir).with_audio(Box::new(Out(0)), 48_000);
        f.state.seek(from);
        assert!(f.verb("play"));
        f.rate = rate;
        let mut said = 0;
        for _ in 0..24 {
            f.tick();
            let _ = f.frames();
            if !f.playing {
                break;
            }
            let t = f.state.playhead;
            let shown = if rate > 0 { t + rate - 1 } else { t }; // forward a tick shows the last frame of its stretch
            assert_eq!(says(&f), (13..20).contains(&shown), "rate {rate} at {t}: {:?}", f.message_text());
            assert_eq!(grey(&f) == held, (12..20).contains(&shown), "rate {rate} at {t}");
            said += says(&f) as u32;
        }
        assert!(said > 0, "rate {rate}");
    }

    let mut f = face(&dir);
    assert!(f.verb("source A"));
    for (t, lost) in [(12, false), (14, true), (20, false)] {
        f.state.source_seek(t).unwrap();
        let _ = f.frames();
        assert_eq!(says(&f), lost, "the source at {t}");
    }

    let mut f = face(&dir);
    for t in [15, 25] {
        f.state.seek(t);
        assert!(f.verb("split"));
    }
    f.state.select(0, 1).unwrap();
    f.state.seek(2);
    let _ = f.frames();
    assert!(!says(&f));
    assert!(f.verb("slip-"));
    let _ = f.frames();
    assert!(f.slip_view().is_some() && says(&f), "its first frame is picture 14: {:?}", f.message_text());
}

/// SR10963: the lines that say what a film is say how many of its pictures were found lost, each counted once however often it is played.
#[test]
fn the_media_line_counts_the_lost_pictures_once() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("stria-lost-line-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = face(&dir);
    f.state.select(0, 0).unwrap();
    let line = |f: &stria::nle_face::Face| f.reel_line().expect("a reel's line");
    let plain = line(&f);
    assert!(!plain.contains("lost"), "{plain}");
    for (t, more) in [(12, ""), (13, " | 1 picture lost"), (15, " | 3 pictures lost"), (14, " | 3 pictures lost"), (25, " | 3 pictures lost"), (19, " | 7 pictures lost")] {
        f.state.seek(t);
        assert!(f.verb(&format!("frame {}", dir.join("still.png").display())));
        assert_eq!(line(&f), format!("{plain}{more}"), "at {t}");
    }
    std::fs::remove_dir_all(&dir).unwrap();

    let time = ManualTime::new();
    let mut p = Player::open(film(30, &|k| k == 13), Arc::new(time.clone()), None, 60).unwrap();
    let plain = stria::media::summary_line(p.info());
    for _ in 0..2 {
        p.seek(0);
        p.play();
        for _ in 0..200 {
            if p.tick(&mut Nothing) == Tick::Ended {
                break;
            }
            time.advance(16_666_667);
        }
        assert_eq!(stria::media::summary_line(p.info()), format!("{plain} | 7 pictures lost"));
    }
}

struct Nothing;
impl FrameSink for Nothing {
    fn present(&mut self, _: i64, _: u32, _: u32, _: &[u8]) {}
}
