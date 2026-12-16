// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! SOURCECADENCE (LEDGER SR1417): a one-clip render whose video steps are the source's own picture times, the rule in
//! `schedule::schedule_cadence` (written once there). Grid stays the default and byte-identical; a source that states no
//! times is stepped on the grid; what the rule does not cover is refused by name.

use timeline_core::schedule::{schedule, schedule_cadence, Cadence, CadenceRefusal, ScheduleError, Step, MAX_SOURCE_STEPS};
use timeline_core::{Clip, Kind, SourceId, SourceIndex, Timebase, Timeline, TransitionKind};

/// A source index whose sources state the given picture times (ns from the source's start; `None`: none stated).
struct Times(Vec<Option<Vec<i64>>>);
impl SourceIndex for Times {
    fn duration(&self, _: SourceId) -> Option<i64> {
        None
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns)
    }
    fn picture_times(&self, src: SourceId, _from: i64, _to: i64) -> Option<Vec<i64>> {
        self.0.get(src.0 as usize).cloned().flatten()
    }
}

const MS: i64 = 1_000_000;

/// One video track on an ns timeline: clip `src_in..src_out` at `at` of one source.
fn ns_one(clips: &[(i64, i64, i64)]) -> (Timeline, SourceId) {
    let mut tl = Timeline::new(25);
    tl.tb = Timebase::NANOS;
    let s = tl.add_source("A", 10_000 * MS);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = clips.iter().map(|&(i, o, at)| Clip::new(s, i, o, at)).collect();
    (tl, s)
}

fn video(steps: &[Step]) -> Vec<(i64, i64, i64)> {
    steps.iter().filter(|s| s.kind == Kind::Video).map(|s| (s.out_t, s.len, s.src_t)).collect()
}

/// A variable-rate source: one step per picture at its own time, each reaching the next, the clip's end closing the last.
#[test]
fn sourcecadence_steps_are_the_pictures() {
    let (tl, _) = ns_one(&[(0, 250 * MS, 0)]);
    let idx = Times(vec![Some(vec![0, 33 * MS, 50 * MS, 100 * MS, 133 * MS, 200 * MS])]);
    let steps = schedule_cadence(&tl, 0..250 * MS, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    assert_eq!(video(&steps), vec![(0, 33 * MS, 0), (33 * MS, 17 * MS, 33 * MS), (50 * MS, 50 * MS, 50 * MS), (100 * MS, 33 * MS, 100 * MS), (133 * MS, 67 * MS, 133 * MS), (200 * MS, 50 * MS, 200 * MS)]);
    assert_eq!(steps[0].seek, Some(0), "the first step seeks to its keyframe");
    assert!(steps[1..].iter().all(|s| s.seek.is_none()), "every later picture continues the run");
}

/// The renderer's live rule over these steps (`Renderer::video(now)`: the newest step with `out_t <= now`): between two
/// picture times the earlier picture shows; at a picture's time, that picture.
#[test]
fn sourcecadence_video_now_shows_each_picture_at_its_time() {
    let (tl, _) = ns_one(&[(0, 250 * MS, 0)]);
    let idx = Times(vec![Some(vec![0, 33 * MS, 50 * MS, 100 * MS])]);
    let steps = schedule_cadence(&tl, 0..250 * MS, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    let due = |now: i64| steps.iter().filter(|s| s.kind == Kind::Video && s.out_t <= now).last().map(|s| s.src_t);
    assert_eq!([due(0), due(32 * MS), due(33 * MS), due(49 * MS), due(50 * MS), due(249 * MS)], [Some(0), Some(0), Some(33 * MS), Some(33 * MS), Some(50 * MS), Some(100 * MS)]);
}

/// No stated times: the grid's steps, byte for byte; a constant-rate source stating every frame gives the grid's steps too.
/// (Clips edge to edge: a gap under Source is one step of its length where the grid steps it per tick; see the gap test.)
#[test]
fn sourcecadence_falls_back_to_the_grid() {
    let mut tl = Timeline::new(25);
    let s = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(s, 0, 20, 0), Clip::new(s, 30, 40, 20)];
    tl.tracks[1].clips = vec![Clip::new(s, 0, 20, 0)];
    let none = Times(vec![None]);
    let grid = schedule(&tl, 0..30, &none).unwrap();
    assert_eq!(schedule_cadence(&tl, 0..30, &none, Cadence::Source, MAX_SOURCE_STEPS).unwrap(), grid, "no stated times: the grid");
    assert_eq!(schedule_cadence(&tl, 0..30, &none, Cadence::Grid, 0).unwrap(), grid, "Grid is `schedule`, the cap unread");
    let every = Times(vec![Some((0..100).map(|t| tl.tb.to_ns(t)).collect())]);
    assert_eq!(schedule_cadence(&tl, 0..30, &every, Cadence::Source, MAX_SOURCE_STEPS).unwrap(), grid, "constant rate: the grid's steps");
}

/// What the rule does not cover is refused by name, never gridded; the cap names both figures.
#[test]
fn sourcecadence_refuses_by_name() {
    let idx = Times(vec![Some(vec![0, 40 * MS])]);
    let run = |tl: &Timeline, max: usize| schedule_cadence(tl, 0..100 * MS, &idx, Cadence::Source, max);
    let (mut two, _) = ns_one(&[(0, 100 * MS, 0)]);
    two.add_track(Kind::Video);
    assert_eq!(run(&two, MAX_SOURCE_STEPS), Err(ScheduleError::Cadence(CadenceRefusal::Tracks(2))));
    let mut tl = Timeline::new(25);
    let s = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(s, 0, 10, 0), Clip::new(s, 20, 30, 10)];
    let x = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let grid_idx = Times(vec![None]);
    assert_eq!(schedule_cadence(&x, 0..20, &grid_idx, Cadence::Source, MAX_SOURCE_STEPS), Err(ScheduleError::Cadence(CadenceRefusal::Transition { track: 0, at: 10 })));
    for (f, want) in [
        (Box::new(|c: &mut Clip| c.rate_q16 = 0x2_0000) as Box<dyn Fn(&mut Clip)>, CadenceRefusal::Speed(SourceId(0))),
        (Box::new(|c: &mut Clip| c.reverse = true), CadenceRefusal::Reverse(SourceId(0))),
        (Box::new(|c: &mut Clip| c.opacity = 50), CadenceRefusal::Opacity(SourceId(0))),
        (Box::new(|c: &mut Clip| c.xform = timeline_core::Xform { x: 0, y: 0, s: 500 }), CadenceRefusal::Placed(SourceId(0))),
    ] {
        let (mut tl, _) = ns_one(&[(0, 100 * MS, 0)]);
        f(&mut tl.tracks[0].clips[0]);
        assert_eq!(run(&tl, MAX_SOURCE_STEPS), Err(ScheduleError::Cadence(want)), "{want}");
    }
    let (tl, _) = ns_one(&[(0, 100 * MS, 0)]);
    let r = run(&tl, 1);
    assert_eq!(r, Err(ScheduleError::Cadence(CadenceRefusal::Steps { steps: 2, max: 1 })));
    assert_eq!(format!("{}", r.unwrap_err()), "source cadence: at least 2 steps, more than the cap of 1");
}

/// An edit list laid as two 1x clips of one source: each clip's pictures mapped through its own `src_in` / `at`; the second
/// clip, not continuing the first's source tick, seeks.
#[test]
fn sourcecadence_maps_an_edit_list() {
    let (tl, _) = ns_one(&[(0, 100 * MS, 0), (500 * MS, 600 * MS, 100 * MS)]);
    let idx = Times(vec![Some(vec![0, 40 * MS, 80 * MS, 500 * MS, 540 * MS, 590 * MS])]);
    let steps = schedule_cadence(&tl, 0..200 * MS, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    assert_eq!(video(&steps), vec![(0, 40 * MS, 0), (40 * MS, 40 * MS, 40 * MS), (80 * MS, 20 * MS, 80 * MS), (100 * MS, 40 * MS, 500 * MS), (140 * MS, 50 * MS, 540 * MS), (190 * MS, 10 * MS, 590 * MS)]);
    assert_eq!(steps.iter().filter(|s| s.seek.is_some()).map(|s| s.out_t).collect::<Vec<_>>(), vec![0, 100 * MS], "each clip's first step seeks");
}

/// A lying source: unsorted, duplicated, outside the range and at i64's extremes: sorted, deduped, dropped, no panic.
#[test]
fn sourcecadence_lying_source_is_sorted_deduped_and_bounded() {
    let (tl, _) = ns_one(&[(0, 100 * MS, 0)]);
    let idx = Times(vec![Some(vec![60 * MS, 20 * MS, 60 * MS, -5 * MS, 100 * MS, 400 * MS, i64::MIN, i64::MAX, 20 * MS])]);
    let steps = schedule_cadence(&tl, 0..100 * MS, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    assert_eq!(video(&steps), vec![(0, 20 * MS, 0), (20 * MS, 40 * MS, 20 * MS), (60 * MS, 40 * MS, 60 * MS)]);
}

/// A range opening mid-clip opens a step at its first tick (the picture covering it), then the pictures after it; a gap is
/// one step of its length.
#[test]
fn sourcecadence_range_mid_clip_and_gap() {
    let (tl, _) = ns_one(&[(0, 100 * MS, 0), (0, 50 * MS, 150 * MS)]);
    let idx = Times(vec![Some(vec![0, 40 * MS, 80 * MS])]);
    let steps = schedule_cadence(&tl, 50 * MS..200 * MS, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    let v: Vec<(i64, i64, Option<SourceId>)> = steps.iter().filter(|s| s.kind == Kind::Video).map(|s| (s.out_t, s.len, s.src)).collect();
    assert_eq!(v, vec![(50 * MS, 30 * MS, Some(SourceId(0))), (80 * MS, 20 * MS, Some(SourceId(0))), (100 * MS, 50 * MS, None), (150 * MS, 40 * MS, Some(SourceId(0))), (190 * MS, 10 * MS, Some(SourceId(0)))]);
}

/// The audio run headers keep the grid's order: each after the video step that covers its first tick.
#[test]
fn sourcecadence_audio_headers_follow_their_covering_step() {
    let mut tl = Timeline::new(1000);
    let s = tl.add_source("A", 1000);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(s, 0, 100, 0)];
    tl.tracks[1].clips = vec![Clip::new(s, 0, 30, 0), Clip::new(s, 50, 80, 50)];
    let idx = Times(vec![Some(vec![0, 40 * MS, 70 * MS])]);
    let steps = schedule_cadence(&tl, 0..100, &idx, Cadence::Source, MAX_SOURCE_STEPS).unwrap();
    let order: Vec<(Kind, i64)> = steps.iter().map(|s| (s.kind, s.out_t)).collect();
    assert_eq!(order, vec![(Kind::Video, 0), (Kind::Audio, 0), (Kind::Audio, 30), (Kind::Video, 40), (Kind::Audio, 50), (Kind::Video, 70), (Kind::Audio, 80)]);
}

/// The memory figure the evidence states: one step's size (a 2-hour 25 fps file is 180,000 steps under either cadence).
#[test]
fn sourcecadence_step_size() {
    let n = core::mem::size_of::<Step>();
    println!("SOURCECADENCE size_of::<Step>() = {n}; 180000 steps = {} bytes", n * 180_000);
    assert_eq!(n, 240, "the evidence states 240 bytes a step; restate it if this moves");
}
