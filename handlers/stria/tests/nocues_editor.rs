// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NOCUES-EDITOR (LEDGER SR1536): the editor adds a cue-less Matroska reel by its head (`Media::open_reel` with
//! `cueless_lazy`) and walks it on lay (nle/walk.rs). The oracle is the same reel read whole (bytes in hand,
//! `Sources::from_media`: every Cluster read at add): the schedule's picture times, the rendered frames and sound, and the
//! exported file's bytes must be its own.

use std::sync::Arc;

use gneiss_pal::dsp::audio::md5::md5;
use stria::nle::{RenderSink, Sources, Walking, FACE_WALK_LOADS};
use stria::nle_export::{export_as, export_as_with, AudioOut, Container, ExportError, H264Encoder};
use stria::nle_face::{EditorState, Face, PixelOrder};
use timeline_core::{SourceId, SourceIndex, Timeline};
mod common;
use common::*;

/// 10 s of test pattern and a tone at 25 fps; no Cues (the fixture's Matroska writes none).
fn film() -> Vec<u8> {
    let tone: Vec<i16> = (0..480_000).map(|i| ((i as f32 * 0.0577).sin() * 9_000.0) as i16).collect();
    Fixture::pattern(160, 120, 25, 250, 25).pcm16(48_000, 1, &tone).mkv()
}

fn lazy(file: &[u8]) -> (Timeline, Sources) {
    let src: Arc<dyn gneiss_pal::dsp::demux::ReadAt> = Arc::new(file.to_vec());
    Sources::from_media_at("A", src, 25).unwrap().expect("a reel")
}
fn whole(file: &[u8]) -> (Timeline, Sources) {
    Sources::from_media("A", file, 25).unwrap().expect("a reel")
}
fn walk_by_ticks(tl: &Timeline, s: &Sources) -> usize {
    let mut ticks = 0;
    while s.walk_tick(tl, FACE_WALK_LOADS) != Walking::Done {
        ticks += 1;
        assert!(ticks < 1_000);
    }
    ticks
}

#[derive(Default)]
struct RunPrints(Vec<String>);
impl RenderSink for RunPrints {
    fn frame(&mut self, out_t: i64, w: u32, h: u32, rgba: &[u8]) {
        self.0.push(format!("v {out_t} {w}x{h} {:02x?}", md5(rgba)));
    }
    fn pcm(&mut self, out_t: i64, rate: u32, ch: u16, x: &[f32]) {
        let b: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.0.push(format!("a {out_t} {rate} {ch} {:02x?}", md5(&b)));
    }
}

fn movie(dir: &std::path::Path) -> Vec<u8> {
    std::fs::read(dir.join("movie.mp4")).expect("the movie")
}

/// A lazy reel laid and walked by the face's ticks: the schedule, the render and the exported bytes are the whole reel's.
#[test]
fn a_lazy_reel_walked_by_ticks_schedules_renders_and_exports_as_the_whole_reel() {
    let file = film();
    let (tl, s) = lazy(&file);
    let (tw, sw) = whole(&file);
    let id = tl.sources[0].id;
    assert!(s.walks(id), "a cue-less reel added through its file walks");
    assert!(!sw.walks(id), "bytes in hand read it whole");
    let end = tl.end_playing();
    let dur = tl.tb.to_ns(tl.sources[0].duration);
    assert_eq!(s.picture_times(id, 0, dur), None, "not walked: not yet");
    let ticks = walk_by_ticks(&tl, &s);
    println!("EDITOR walked by {ticks} ticks of {FACE_WALK_LOADS} Clusters");
    assert_eq!(s.picture_times(id, 0, dur), sw.picture_times(id, 0, dur), "the schedule's picture times");
    let (mut a, mut b) = (RunPrints::default(), RunPrints::default());
    stria::nle::render(&tl, 0..end, &s, &mut a).unwrap();
    stria::nle::render(&tw, 0..end, &sw, &mut b).unwrap();
    assert!(a.0.len() > 250);
    assert_eq!(a.0, b.0, "the render, frame by frame and run by run");
    let (da, db) = (fresh_dir("nocues-editor", "lazy"), fresh_dir("nocues-editor", "whole"));
    export_as(&tl, 0..end, &s, &da, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    export_as(&tw, 0..end, &sw, &db, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    assert_eq!(md5(&movie(&da)), md5(&movie(&db)), "the exported bytes");
}

/// Condition 6: an export from a reel nobody walked walks FIRST (the same bytes); Esc during that walk leaves no file.
#[test]
fn an_export_walks_first_and_esc_during_the_walk_leaves_no_file() {
    let file = film();
    let (tw, sw) = whole(&file);
    let db = fresh_dir("nocues-editor", "first-whole");
    export_as(&tw, 0..tw.end_playing(), &sw, &db, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    let (tl, s) = lazy(&file);
    let da = fresh_dir("nocues-editor", "first-lazy");
    export_as(&tl, 0..tl.end_playing(), &s, &da, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).unwrap();
    assert_eq!(md5(&movie(&da)), md5(&movie(&db)), "walked first: the whole reel's bytes");
    // Esc: a 60 s reel (more Clusters than one batch step walks), stopped at the walk's first ask
    let (tl, s) = lazy(&Fixture::pattern(160, 120, 25, 1_500, 25).mkv());
    let dc = fresh_dir("nocues-editor", "first-esc");
    let mut asks = 0;
    let r = export_as_with(&tl, 0..tl.end_playing(), &s, &dc, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4, &mut |n, _| {
        asks += 1;
        assert_eq!(n, 0, "no frame before the walk is done");
        Err(ExportError::Io(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled")))
    });
    assert!(r.is_err(), "Esc stops it");
    assert_eq!(asks, 1, "stopped at the first step of the walk");
    let left: Vec<_> = std::fs::read_dir(&dc).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    assert!(left.is_empty(), "no partial file: {left:?}");
}

/// The face: while the reel under the playhead is not walked, a playing tick holds the playhead and the message row reads
/// `waiting: walking A ...`; once walked the line goes and the playhead moves.
#[test]
fn the_face_waits_with_the_word_while_the_reel_under_the_playhead_walks() {
    let file = film();
    let (tl, s) = lazy(&file);
    let mut face = Face::new(EditorState::new(tl), s, (320, 160), PixelOrder::Rgba, false);
    face.state.playhead = 200; // 8 s in: past the reach of the first ticks
    face.playing = true;
    let mut held = 0;
    while face.notes.note.as_deref().is_none_or(|n| n.starts_with("waiting: walking A")) && held < 200 {
        assert!(face.tick());
        if face.notes.note.is_none() {
            break;
        }
        assert_eq!(face.state.playhead, 200, "the playhead holds while waiting");
        held += 1;
    }
    println!("FACE waited {held} ticks");
    assert!(held >= 1, "it waited");
    assert_eq!(face.notes.note, None, "the waiting line goes once walked");
    face.tick();
    assert!(face.state.playhead > 200, "then it plays");
}

/// Condition 4: a Cluster that will not validate is named: the export refuses by name, the face's message row says it.
#[test]
fn an_invalid_cluster_is_named_by_the_export_and_the_face() {
    let mut file = film();
    let ids: Vec<usize> = file.windows(4).enumerate().filter(|(_, w)| *w == [0x1F, 0x43, 0xB6, 0x75]).map(|(i, _)| i).collect();
    let c = ids[ids.len() / 2];
    let ts = (c + 4..c + 16).find(|&i| file[i] == 0xE7).expect("the Cluster's Timestamp");
    file[ts] = 0x00;
    let (tl, s) = lazy(&file);
    let d = fresh_dir("nocues-editor", "invalid");
    let e = export_as(&tl, 0..tl.end_playing(), &s, &d, Box::new(H264Encoder::new(26, 10)), AudioOut::Mp4, Container::Mp4).expect_err("refused");
    assert!(e.to_string().contains("walking reel"), "{e}");
    let (tl, s) = lazy(&file);
    let mut face = Face::new(EditorState::new(tl), s, (320, 160), PixelOrder::Rgba, false);
    face.state.playhead = 200;
    face.playing = true;
    for _ in 0..200 {
        face.tick();
        if face.notes.error.is_some() {
            break;
        }
    }
    let why = face.notes.error.clone().expect("named on the message row");
    assert!(why.contains("invalid container"), "the fault's own words: {why}");
    let _ = SourceId(0);
}


/// The add: the testkit's 2-hour 8 Mb/s WebM (no Cues) added through the editor's door (`Sources::add_at`, tools/nle's and
/// the face's) reads its head and the first Cluster (DEMUX-NOCUES-LOADMIN), never the walk the whole-table add paid
/// (180,001 calls, 5.9 GB): pinned. 59 calls and 1,810,092 B until SR1681: inside a Cluster a read is small after a jump and grows, more
/// calls and a quarter of the bytes.
#[test]
fn a_two_hour_cueless_reel_adds_by_its_head() {
    use std::sync::atomic::Ordering::Relaxed;
    let film = demux_core::testkit::Webm::new(8);
    let mut tl = Timeline::new(25);
    let id = tl.add_source("A", 0);
    let mut s = Sources::new(&tl);
    s.add_at(id, film.clone()).unwrap();
    let (calls, bytes) = (film.calls.load(Relaxed), film.read.load(Relaxed));
    println!("ADD 2 h 8 Mb/s: {calls} calls, {bytes} B");
    assert!(s.walks(id));
    assert_eq!((calls, bytes), (108, 444_076), "the add's reads (pinned)");
}


// ---- SCHEDULE-NOT-YET (LEDGER SR1548): the readers of the schedule outside render answer the same walked and not ----

/// SR1548: what the three readers outside `render` read, over a cue-less reel nobody walked and then walked whole: the mix
/// format (`stria::nle::mix_format`, the export's pre-ask), each video step's reels (`range_sources` in nle_face: the step's
/// source and its transition's) and each audio run's layers (`audio_sources` in nle_face). Equal: none of them walks.
#[test]
fn the_schedule_readers_outside_render_answer_the_same_walked_and_not() {
    // 10 s at 24 fps on the 25 fps timeline: the reel's pictures are off the timeline's grid
    let tone: Vec<i16> = (0..480_000).map(|i| ((i as f32 * 0.0577).sin() * 9_000.0) as i16).collect();
    let (tl, s) = lazy(&Fixture::pattern(160, 120, 24, 240, 24).pcm16(48_000, 1, &tone).mkv());
    let range = 0..tl.end_playing();
    let read = |s: &Sources| {
        let steps = timeline_core::schedule::schedule(&tl, range.clone(), s).unwrap();
        let ids: Vec<_> = steps.iter().map(|st| (st.out_t, st.kind, st.src, st.vmix.and_then(|m| m.src))).collect();
        let runs: Vec<Vec<SourceId>> = timeline_core::schedule::audio_runs(&tl, range.clone(), s).unwrap().iter().map(|r| r.layers.iter().map(|l| l.src).collect()).collect();
        (stria::nle::mix_format(&tl, range.clone(), s).unwrap(), ids, runs)
    };
    assert!(s.picture_times(SourceId(0), 0, 10_000_000_000).is_none(), "not walked: the reel states no picture times yet");
    let unwalked = read(&s);
    walk_by_ticks(&tl, &s);
    assert!(s.picture_times(SourceId(0), 0, 10_000_000_000).is_some(), "walked");
    let walked = read(&s);
    assert_eq!(unwalked, walked, "mix format, step reels and audio layers: the same walked and not");
    assert_eq!(walked.0, Some((48_000, 1)), "the mix format read");
    println!("SCHEDULE-READERS: mix {:?}, {} video/audio steps, {} audio runs: equal walked and not", walked.0, walked.1.len(), walked.2.len());
}
