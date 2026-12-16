// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE1 (SR194) M1: the edit operations and their invariants.

use timeline_core::{Clip, EditError, Kind, Mode, SourceId, Timeline};

/// A (100 ticks), B (60 ticks); V1, A1; V1 holds A[0,10)@0 and B[20,30)@10.
fn base() -> (Timeline, SourceId, SourceId) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    tl.validate().unwrap();
    (tl, a, b)
}

#[test]
fn insert_splits_and_ripples() {
    let (tl, a, b) = base();
    let t2 = tl.place(0, Clip::new(a, 50, 55, 5), Mode::Insert).unwrap();
    assert_eq!(
        t2.tracks[0].clips,
        vec![Clip::new(a, 0, 5, 0), Clip::new(a, 50, 55, 5), Clip::new(a, 5, 10, 10), Clip::new(b, 20, 30, 15)]
    );
    assert_eq!(t2.end(), 25);
    // The source is untouched: pure.
    assert_eq!(tl.end(), 20);
}

#[test]
fn overwrite_carves_without_ripple() {
    let (tl, a, b) = base();
    let t2 = tl.place(0, Clip::new(a, 70, 76, 7), Mode::Overwrite).unwrap();
    assert_eq!(
        t2.tracks[0].clips,
        vec![Clip::new(a, 0, 7, 0), Clip::new(a, 70, 76, 7), Clip::new(b, 23, 30, 13)]
    );
    assert_eq!(t2.end(), 20);
    // Covering a clip whole removes it.
    let t3 = tl.place(0, Clip::new(a, 0, 30, 0), Mode::Overwrite).unwrap();
    assert_eq!(t3.tracks[0].clips, vec![Clip::new(a, 0, 30, 0)]);
}

#[test]
fn split_keeps_the_frames() {
    let (tl, a, b) = base();
    let t2 = tl.split(0, 14).unwrap();
    assert_eq!(t2.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 24, 10), Clip::new(b, 24, 30, 14)]);
    // At a clip boundary or in a gap there is nothing to split.
    assert_eq!(tl.split(0, 10), Err(EditError::NoClip));
    assert_eq!(tl.split(0, 40), Err(EditError::NoClip));
    assert_eq!(tl.split(9, 4), Err(EditError::NoTrack));
}

#[test]
fn trims_hold_the_invariants() {
    let (tl, a, b) = base();
    // trim in: the start moves with the in point, the out edge stays.
    let t2 = tl.trim_in(0, 1, 25).unwrap();
    assert_eq!(t2.tracks[0].clips[1], Clip::new(b, 25, 30, 15));
    // extending the in point back into A's clip overlaps it.
    assert_eq!(tl.trim_in(0, 1, 15), Err(EditError::Overlap));
    assert_eq!(tl.trim_in(0, 0, 10), Err(EditError::Empty));
    assert_eq!(tl.trim_in(0, 1, -1), Err(EditError::Negative));
    // trim out
    assert_eq!(tl.trim_out(0, 1, 60).unwrap().tracks[0].clips[1], Clip::new(b, 20, 60, 10));
    assert_eq!(tl.trim_out(0, 1, 61), Err(EditError::OutOfSource));
    assert_eq!(tl.trim_out(0, 0, 11), Err(EditError::Overlap));
    assert_eq!(tl.trim_out(0, 5, 11), Err(EditError::NoClip));
    let _ = a;
}

#[test]
fn ripple_delete_closes_the_hole_and_lift_leaves_it() {
    let (tl, a, b) = base();
    let t2 = tl.place(0, Clip::new(a, 40, 45, 25), Mode::Overwrite).unwrap();
    let r = t2.ripple_delete(0, 1).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 45, 15)]);
    let l = t2.lift(0, 1).unwrap();
    assert_eq!(l.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 45, 25)]);
    assert_eq!(t2.ripple_delete(0, 3), Err(EditError::NoClip));
    let _ = b;
}

#[test]
fn move_refuses_overlap_and_kind() {
    let (mut tl, a, b) = base();
    tl.add_track(Kind::Video); // V2 = track 2
    let m = tl.move_clip(0, 1, 0, 40).unwrap();
    assert_eq!(m.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 40)]);
    assert_eq!(tl.move_clip(0, 1, 0, 5), Err(EditError::Overlap));
    let up = tl.move_clip(0, 1, 2, 5).unwrap();
    assert_eq!(up.tracks[2].clips, vec![Clip::new(b, 20, 30, 5)]);
    assert_eq!(tl.move_clip(0, 1, 1, 0), Err(EditError::Kind));
    assert_eq!(tl.move_clip(0, 1, 0, -1), Err(EditError::Negative));
}

#[test]
fn validate_refuses_a_hand_built_overlap() {
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.push(Clip::new(a, 0, 5, 18));
    assert_eq!(tl.validate(), Err(EditError::Overlap));
    // out of order is refused the same way
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.insert(0, Clip::new(a, 0, 2, 30));
    assert_eq!(tl.validate(), Err(EditError::Overlap));
    // a source that does not exist
    let (mut tl, _, _) = base();
    tl.tracks[0].clips.push(Clip::new(SourceId(9), 0, 2, 40));
    assert_eq!(tl.validate(), Err(EditError::NoSource));
    // an overlapping insert can never be built through place
    let (tl, a, _) = base();
    assert_eq!(tl.place(0, Clip::new(a, 5, 5, 0), Mode::Insert), Err(EditError::Empty));
    assert_eq!(tl.place(0, Clip::new(a, 0, 101, 0), Mode::Insert), Err(EditError::OutOfSource));
}

/// NLE2c (SR217): the set ops are ONE transaction each: ripple / lift over a set equal the single ops applied by hand
/// (descending), a set move lands butted clips together, and a refused set move or an empty set leaves the input as is.
#[test]
fn many_ops_are_one_transaction() {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 55, 25)); // V1: A[0,10)@0 B[20,30)@10 A[50,55)@25
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let picks = [(0, 0), (0, 2), (1, 0), (0, 0)];

    let want = tl.ripple_delete(1, 0).unwrap().ripple_delete(0, 2).unwrap().ripple_delete(0, 0).unwrap();
    assert_eq!(tl.ripple_delete_many(&picks).unwrap(), want);
    assert_eq!(want.tracks[0].clips, vec![Clip::new(b, 20, 30, 0)]);

    let lifted = tl.lift_many(&picks).unwrap();
    assert_eq!(lifted.tracks[0].clips, vec![Clip::new(b, 20, 30, 10)], "the holes stay");
    assert!(lifted.tracks[1].clips.is_empty());

    // A[0,10)@0 and B@10 are butted: moving both right by 5 is one value; the first single move_clip already overlaps.
    let moved = tl.move_many(&[(0, 0), (0, 1)], 5).unwrap();
    assert_eq!(moved.tracks[0].clips, vec![Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 15), Clip::new(a, 50, 55, 25)]);
    assert_eq!(tl.move_clip(0, 0, 0, 5), Err(EditError::Overlap));

    // Into a neighbour, before zero, an empty set, a bad pick: refused, and the input is untouched (pure).
    let before = tl.clone();
    assert_eq!(tl.move_many(&[(0, 0), (0, 1)], 6), Err(EditError::Overlap));
    assert_eq!(tl.move_many(&[(0, 1), (0, 2)], -6), Err(EditError::Overlap));
    assert_eq!(tl.move_many(&[(0, 0)], -1), Err(EditError::Negative));
    assert_eq!(tl.move_many(&[], 1), Err(EditError::NoClip));
    assert_eq!(tl.lift_many(&[(0, 9)]), Err(EditError::NoClip));
    assert_eq!(tl.ripple_delete_many(&[(7, 0)]), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

// ── EXPORTCOLOURPRIM (rmbp-ledger B979): the export's ONE primaries / transfer rule ──
#[test]
fn exportcolourprim_reels_colour_is_the_one_pair() {
    use demux_core::colour::Colour;
    let col = |p: u8, t: u8, m: u8| Colour { primaries: p, transfer: t, matrix: m, full_range: Some(false), mastering: None, light: None };
    let (tl, a, b) = base(); // V1: A then B; A1 empty
    let by = move |ca: Option<Colour>, cb: Option<Colour>| move |id: SourceId| if id == a { ca } else if id == b { cb } else { None };
    assert_eq!(tl.reels_colour(by(Some(col(1, 1, 1)), Some(col(1, 1, 6)))), (1, 1), "all equal: the pair (the matrix is not part of it)");
    assert_eq!(tl.reels_colour(by(Some(col(1, 1, 1)), Some(col(9, 14, 9)))), (2, 2), "one differs");
    assert_eq!(tl.reels_colour(by(Some(col(1, 1, 1)), None)), (2, 2), "one states none");
    assert_eq!(tl.reels_colour(by(None, None)), (2, 2), "none stated");
    let mut audio = tl.clone();
    audio.tracks[1].clips = vec![Clip::new(b, 0, 10, 0)];
    assert_eq!(audio.reels_colour(by(Some(col(1, 1, 1)), Some(col(1, 1, 1)))), (1, 1), "same reels");
    audio.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
    assert_eq!(audio.reels_colour(by(Some(col(9, 16, 9)), None)), (9, 16), "an audio-track clip's reel is not a picture");
    audio.tracks[0].clips.clear();
    assert_eq!(audio.reels_colour(by(Some(col(1, 1, 1)), Some(col(1, 1, 1)))), (2, 2), "no video clip");
}

// ---- NLE3ETRIMSTRETCH (LEDGER SR692): the ripple trims on plain clips (named tail block) ----
#[test]
fn nle3etrimstretch_ripple_trims_shift_the_rest_of_the_track() {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 55, 25)); // V1: A[0,10)@0 B[20,30)@10 A[50,55)@25
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let before = tl.clone();
    // out 5 earlier: the clip keeps its start, the later clip of its track moves 5 earlier, the other track stays
    let r = tl.ripple_trim_out(0, 1, 25).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10), Clip::new(a, 50, 55, 20)]);
    assert_eq!(r.tracks[1], tl.tracks[1]);
    // in 2 earlier: the clip is 2 longer from the same start, the later clip moves 2 later
    let r = tl.ripple_trim_in(0, 1, 18).unwrap();
    assert_eq!((r.tracks[0].clips[1], r.tracks[0].clips[2].at), (Clip::new(b, 18, 30, 10), 27));
    // refused by name, the input untouched
    assert_eq!(tl.ripple_trim_in(0, 1, 30), Err(EditError::Empty));
    assert_eq!(tl.ripple_trim_in(0, 1, -1), Err(EditError::Negative));
    assert_eq!(tl.ripple_trim_out(0, 1, 61), Err(EditError::OutOfSource));
    assert_eq!(tl.ripple_trim_out(0, 5, 1), Err(EditError::NoClip));
    assert_eq!(tl.ripple_trim_out(9, 0, 1), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

// ---- NLE3ESLIP (LEDGER SR704): slip and slide on plain clips (named tail block) ----
#[test]
fn nle3eslip_slip_slides_the_source_window() {
    let (tl, a, b) = base(); // V1: A[0,10)@0 B[20,30)@10 (B is 60 ticks)
    let before = tl.clone();
    // +3: the source window moves, the timeline start and length stay
    let s = tl.slip(0, 1, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 23, 33, 10)]);
    assert_eq!((s.tracks[0].clips[1].at, s.tracks[0].clips[1].len(), s.end()), (10, 10, tl.end()));
    // up to the source's end exactly
    assert_eq!(tl.slip(0, 1, 30).unwrap().tracks[0].clips[1], Clip::new(b, 50, 60, 10));
    // past the source's start or end: refused by name, the input untouched
    assert_eq!(tl.slip(0, 1, -21), Err(EditError::OutOfSource));
    assert_eq!(tl.slip(0, 1, 31), Err(EditError::OutOfSource));
    assert_eq!(tl.slip(0, 2, 1), Err(EditError::NoClip));
    assert_eq!(tl.slip(5, 0, 1), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

#[test]
fn nle3eslip_slide_moves_the_clip_and_its_neighbours() {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 60, 20)); // V1: A[0,10)@0 B[20,30)@10 A[50,60)@20
    tl.validate().unwrap();
    let before = tl.clone();
    // +5: B moves 5 later with its content, A ends 5 later, the next A starts 5 later, the track's length stays
    let s = tl.slide(0, 1, 5).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 15, 0), Clip::new(b, 20, 30, 15), Clip::new(a, 55, 60, 25)]);
    assert_eq!(s.end(), tl.end());
    let text = timeline_core::edl::write(&s, "SLIDE").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    let video = |t: &Timeline| t.tracks.iter().find(|k| k.kind == Kind::Video).map(|k| k.clips.clone());
    assert_eq!((video(&back), timeline_core::edl::write(&back, "SLIDE").unwrap()), (video(&s), text));
    // a neighbour slid to nothing, a neighbour past its source, the neighbour-less side before zero: refused by name
    assert_eq!(tl.slide(0, 1, -10), Err(EditError::Empty));
    assert_eq!(tl.slide(0, 1, 10), Err(EditError::Empty));
    assert_eq!(tl.slide(0, 1, 91), Err(EditError::OutOfSource));
    assert_eq!(tl.slide(0, 0, -1), Err(EditError::Negative));
    assert_eq!(tl.slide(0, 3, 1), Err(EditError::NoClip));
    assert_eq!(tl.slide(4, 0, 1), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

// ---- STRIAROLLEDIT (LEDGER SR851): the roll edit on one cut (named tail block) ----

/// base() with a third clip butted: V1 A[0,10)@0 | B[20,30)@10 | A[50,60)@20, a 4-tick dissolve on the B|A cut at 20.
fn striarolledit_three() -> Timeline {
    let (mut tl, a, _b) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 60, 20));
    tl.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 4).unwrap()
}

#[test]
fn striarolledit_roll_moves_one_cut() {
    let tl = striarolledit_three();
    let (a, b) = (SourceId(0), SourceId(1));
    // +3: A's out and B's in move together, the third clip and the later dissolve stay, the track's length stays
    let s = tl.roll(0, 0, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 13, 0), Clip::new(b, 23, 30, 13), Clip::new(a, 50, 60, 20)]);
    assert_eq!(s.end(), tl.end());
    assert_eq!(s.tracks[0].transitions, tl.tracks[0].transitions, "the dissolve past B is at its original tick");
    assert_eq!(s.tracks[1], tl.tracks[1], "A1 does not move");
    // -3: the mirror; a roll and its roll-back give the original
    let m = tl.roll(0, 0, -3).unwrap();
    assert_eq!(m.tracks[0].clips, vec![Clip::new(a, 0, 7, 0), Clip::new(b, 17, 30, 7), Clip::new(a, 50, 60, 20)]);
    assert_eq!(m.tracks[0].transitions, tl.tracks[0].transitions);
    assert_eq!(s.roll(0, 0, -3), Ok(tl.clone()));
    // the EDL round-trips the rolled timeline
    let text = timeline_core::edl::write(&s, "ROLL").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    let video = |t: &Timeline| t.tracks.iter().find(|k| k.kind == Kind::Video).map(|k| (k.clips.clone(), k.transitions.clone()));
    assert_eq!((video(&back), timeline_core::edl::write(&back, "ROLL").unwrap()), (video(&s), text));
}

#[test]
fn striarolledit_refusals_by_name() {
    let tl = striarolledit_three();
    let before = tl.clone();
    // B to nothing, A to nothing, A past its source (100 ticks), no track
    assert_eq!(tl.roll(0, 0, 10), Err(EditError::Empty));
    assert_eq!(tl.roll(0, 0, -10), Err(EditError::Empty));
    assert_eq!(tl.roll(0, 0, 91), Err(EditError::OutOfSource));
    assert_eq!(tl.roll(4, 0, 1), Err(EditError::NoTrack));
    // the track's last clip has no next clip, no such clip at all
    assert_eq!(tl.roll(0, 2, 1), Err(EditError::NoClip));
    assert_eq!(tl.roll(0, 3, 1), Err(EditError::NoClip));
    assert_eq!(tl, before);
    // not butted: B two ticks after A's end
    let (mut gap, a, b) = base();
    gap.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 12)];
    assert_eq!(gap.roll(0, 0, 1), Err(EditError::NoClip));
    // B's in before its source's start
    let (mut near, a, b) = base();
    near.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 2, 12, 10)];
    assert_eq!(near.roll(0, 0, -3), Err(EditError::Negative));
    assert!(near.roll(0, 0, -2).is_ok());
}

#[test]
fn striarolledit_dissolve_moves_with_the_cut_and_fits() {
    use timeline_core::TransitionKind;
    // V1: A[0,20)@0 of a 30-tick source (a 10-tick handle) -> B[10,30)@20 under a 9-tick dissolve
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 30);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 10, 30, 20)];
    let tl = tl.add_transition(0, 20, TransitionKind::Dissolve, 9).unwrap();
    let x = |t: &Timeline| (t.tracks[0].transitions[0].at, t.tracks[0].transitions[0].dur, t.tracks[0].transitions[0].want);
    // +5: the dissolve moves with the cut and fits A's 5-tick handle (slide's rule), asking 9
    let s = tl.roll(0, 0, 5).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 25, 0), Clip::new(b, 15, 30, 25)]);
    assert_eq!((x(&s), s.end()), ((25, 5, Some(9)), tl.end()));
    // rolled back it grows to its ask: the original
    assert_eq!(s.roll(0, 0, -5), Ok(tl.clone()));
    // no handle left, past the source
    assert_eq!(tl.roll(0, 0, 10), Err(EditError::Handle));
    assert_eq!(tl.roll(0, 0, 11), Err(EditError::OutOfSource));
    // -5: the dissolve at 15, whole
    assert_eq!(x(&tl.roll(0, 0, -5).unwrap()), (15, 9, None));
}

#[test]
fn striarolledit_the_editor_rolls_once_per_word() {
    use timeline_core::editor::EditorState;
    let tl = striarolledit_three();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    for _ in 0..3 {
        assert_eq!(st.verb("roll+"), Some(Ok(())));
    }
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.roll(0, 0, 3).unwrap(), 3));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl.roll(0, 0, 2).unwrap());
    assert_eq!(st.verb("roll -2"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("roll-"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.selection), (tl.roll(0, 0, -1).unwrap(), Some((0, 0))));
    // refused: the state and the undo stack unchanged
    let depth = st.undo_depth();
    assert_eq!(st.verb("roll 20"), Some(Err(EditError::Empty)));
    assert_eq!(st.undo_depth(), depth);
    assert_eq!(st.verb("roll sideways"), None);
    assert_eq!(st.verb("roll"), None);
    st.deselect();
    assert_eq!(st.verb("roll+"), Some(Err(EditError::NoClip)));
}

// ---- STRIAZOOMTOFIT (LEDGER SR859): the fit zoom over the whole timeline or the selection set (named tail block) ----

/// The rule: the largest integer zoom that puts the range in `w` px (ZOOM_MIN when it cannot fit, ZOOM_MAX at most), the
/// origin the range's start; nothing to fit is NoClip with the zoom unchanged; never an undo step, the timeline untouched.
#[test]
fn striazoomtofit_fit_rule() {
    use timeline_core::editor::{EditorState, ZOOM_MAX, ZOOM_MIN};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.fit(320, false), Ok(0));
    assert_eq!(st.zoom, 9); // 320 / 35
    assert_eq!(st.fit(320, true), Err(EditError::NoClip), "an empty set");
    assert_eq!(st.zoom, 9, "a refusal leaves the zoom");
    st.select(0, 1).unwrap();
    assert_eq!(st.fit(320, true), Ok(10));
    assert_eq!(st.zoom, 32); // 320 / 10
    st.select_add(0, 0).unwrap();
    assert_eq!(st.fit(320, true), Ok(0));
    assert_eq!(st.zoom, 16); // 320 / 20
    assert_eq!(st.fit(20, false), Ok(0));
    assert_eq!(st.zoom, ZOOM_MIN, "35 ticks in 20 px: the smallest zoom, the origin at the start");
    assert_eq!(st.fit(10_000, false), Ok(0));
    assert_eq!(st.zoom, ZOOM_MAX);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "a view change, not an edit");
    let mut empty = EditorState::new(Timeline::new(25));
    assert_eq!(empty.fit(320, false), Err(EditError::NoClip), "an empty timeline");
    assert_eq!(empty.zoom, timeline_core::editor::ZOOM_DEFAULT);
}

// ---- STRIAAUDIOCROSSFADE (LEDGER SR860): the audio crossfade word, its curve's runs and its bracket (named tail block) ----

use timeline_core::editor::EditorState;

/// V1: A[0,20)@0. A1: A[10,30)@0 (handle 20), B[0,20)@20 (the cut at 20), A[40,45)@50 (after a gap).
fn striaaudiocrossfade_state() -> EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.tracks[1].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 20, 20), Clip::new(a, 40, 45, 50)];
    EditorState::new(tl)
}

struct StriaAudioCrossfadeGop;
impl timeline_core::SourceIndex for StriaAudioCrossfadeGop {
    fn duration(&self, _: SourceId) -> Option<i64> {
        Some(50)
    }
    fn keyframe_ns(&self, _: SourceId, _: Kind, t_ns: i64) -> Option<i64> {
        Some(t_ns / 40_000_000 * 40_000_000)
    }
}

/// Bare `xfade` on the incoming clip puts ONE equal-power record (half a second, 12 ticks, inside both handles), a second
/// bare `xfade` takes it off; `xfade 4` puts, `xfade 6` replaces; each change is one undo step; the EDL carries it.
#[test]
fn striaaudiocrossfade_word_puts_and_takes_one_record() {
    use timeline_core::{AudioXfade, Curve, edl};
    let mut st = striaaudiocrossfade_state();
    let tl0 = st.timeline.clone();
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::EqualPower }]);
    assert_eq!(st.timeline, tl0.add_audio_xfade(1, 20, 12, Curve::EqualPower).unwrap());
    assert_eq!(st.undo_depth(), 1);
    let text = edl::write(&st.timeline, "XF").unwrap();
    assert!(text.contains("* UNA XFADE EQUAL"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().audio_xfades, st.timeline.audio_xfades);
    assert_eq!(st.verb("xfade"), Some(Ok(())));
    assert_eq!((st.timeline.audio_xfades.len(), st.undo_depth()), (0, 2));
    assert!(st.undo());
    assert_eq!(st.timeline.audio_xfades[0].dur, 12);
    assert!(st.redo());
    assert!(st.timeline.audio_xfades.is_empty());
    assert_eq!(st.verb("xfade 4"), Some(Ok(())));
    assert_eq!(st.verb("xfade 6"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 6, curve: Curve::EqualPower }]);
    assert_eq!(st.undo_depth(), 4);
    assert!(st.undo());
    assert_eq!(st.timeline.audio_xfades[0].dur, 4);
    println!("striaaudiocrossfade: xfade -> 12 ticks EqualPower; xfade -> off; xfade 4 / 6 -> 6; undo -> 4");
}

/// Each refusal by name; a refused word changes neither the timeline nor the undo stack.
#[test]
fn striaaudiocrossfade_refusals_by_name() {
    let mut st = striaaudiocrossfade_state();
    let tl0 = st.timeline.clone();
    let check = |st: &mut EditorState, sel: Option<(usize, usize)>, v: &str, want: EditError| {
        match sel {
            Some((t, i)) => st.select(t, i).unwrap(),
            None => st.deselect(),
        }
        assert_eq!(st.verb(v), Some(Err(want)), "{v} on {sel:?}");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "{v} on {sel:?}");
    };
    // NOSEL-TRANSITION (SR1356): with nothing selected `xfade` acts on the audio cut in reach (at 0 that is the cut at 20,
    // tests/nosel.rs); the refusal is measured in the gap (45: the edits 40 and 50 bound it, neither is a cut).
    st.playhead = 45;
    check(&mut st, None, "xfade", EditError::NoClip);
    st.playhead = 0;
    check(&mut st, Some((0, 0)), "xfade", EditError::Transition);
    check(&mut st, Some((1, 0)), "xfade", EditError::Transition);
    check(&mut st, Some((1, 2)), "xfade", EditError::Transition);
    check(&mut st, Some((1, 1)), "xfade 0", EditError::Transition);
    check(&mut st, Some((1, 1)), "xfade 99", EditError::Handle);
    check(&mut st, Some((1, 1)), "xfade x", EditError::Transition);
    check(&mut st, Some((1, 1)), "xfade 3 4", EditError::Transition);
    println!("striaaudiocrossfade: refused NoClip / Transition / Handle by name, nothing committed");
}

/// After the word, the schedule's runs over the cut are one per tick with the equal-power weights at each edge: the runs
/// the host mix and the kernel Player both play (the curve is the schedule's, not a mixer's).
#[test]
fn striaaudiocrossfade_runs_follow_the_curve() {
    use timeline_core::Curve;
    use timeline_core::schedule::{ENV_ONE, audio_runs, xfade_weight};
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade 8"), Some(Ok(())));
    let runs = audio_runs(&st.timeline, 0..60, &StriaAudioCrossfadeGop).unwrap();
    assert_eq!((runs[0].out_t, runs[0].len, runs[0].layers.len()), (0, 20, 1));
    for k in 0..8i64 {
        let r = &runs[1 + k as usize];
        assert_eq!((r.out_t, r.len, r.layers.len()), (20 + k, 1, 2), "tick {k}");
        let p = |k: i64| (k * ENV_ONE as i64 / 8) as u32;
        assert_eq!(r.layers[1].env, [xfade_weight(Curve::EqualPower, p(k)), xfade_weight(Curve::EqualPower, p(k + 1))]);
        assert_eq!(r.layers[0].env, [xfade_weight(Curve::EqualPower, ENV_ONE - p(k)), xfade_weight(Curve::EqualPower, ENV_ONE - p(k + 1))]);
    }
    println!("striaaudiocrossfade: 8 one-tick runs, sin / cos edges");
}

/// The explicit record paints its bracket on the audio row's foot band (THE transition widget's rect) and nothing else
/// moves; without a record the paint is what it was.
#[test]
fn striaaudiocrossfade_paint_shows_the_bracket() {
    use timeline_core::view::{Layout, Order, TRANS, paint_in};
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    let l = Layout::of(320, 160, &st);
    let before = paint_in(&st, l, Order::Rgba, None, None, None);
    assert_eq!(st.verb("xfade 8"), Some(Ok(())));
    let after = paint_in(&st, l, Order::Rgba, None, None, None);
    let (x0, x1, y1) = (l.x_of(20), l.x_of(28), l.row_y(1) + 40 - 2);
    let y0 = y1 - 10;
    let mut moved = 0;
    for (i, (a, b)) in before.chunks(4).zip(after.chunks(4)).enumerate() {
        if a != b {
            let (x, y) = ((i % 320) as i64, (i / 320) as i64);
            assert!(x >= x0 && x < x1 && y >= y0 && y < y1, "pixel ({x},{y}) moved outside the bracket");
            moved += 1;
        }
    }
    assert!(moved > 0);
    let at = |x: i64, y: i64| { let i = ((y * 320 + x) * 4) as usize; [after[i], after[i + 1], after[i + 2], after[i + 3]] };
    assert_eq!(at(x0, y0), TRANS);
    assert!(st.undo());
    assert_eq!(paint_in(&st, l, Order::Rgba, None, None, None), before);
    println!("striaaudiocrossfade: bracket {x0}..{x1} x {y0}..{y1}, {moved} px moved");
}

// ---- STRIACOPYPASTE (LEDGER SR854): paste through place, refused by name, never overwriting (named tail block) ----
#[test]
fn striacopypaste_paste_lays_through_place_and_round_trips() {
    let (tl, a, b) = base(); // V1: A[0,10)@0 B[20,30)@10
    let items = [(0, Kind::Video, Clip::new(b, 20, 30, 30)), (1, Kind::Audio, Clip::new(a, 0, 10, 5).gained(-600))];
    let p = tl.paste(&items).unwrap();
    assert_eq!(p, tl.place(0, items[0].2, Mode::Overwrite).unwrap().place(1, items[1].2, Mode::Overwrite).unwrap());
    assert_eq!(p.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(b, 20, 30, 30)]);
    assert_eq!(p.tracks[1].clips, vec![Clip::new(a, 0, 10, 5).gained(-600)], "gain rides the clip");
    let text = timeline_core::edl::write(&p, "PASTE").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    let video = |t: &Timeline| t.tracks.iter().find(|k| k.kind == Kind::Video).map(|k| k.clips.clone());
    assert_eq!((video(&back), timeline_core::edl::write(&back, "PASTE").unwrap()), (video(&p), text));
}

#[test]
fn striacopypaste_paste_refusals_by_name() {
    let (tl, a, b) = base();
    let before = tl.clone();
    assert_eq!(tl.paste(&[]), Err(EditError::NoClip));
    assert_eq!(tl.paste(&[(2, Kind::Video, Clip::new(a, 0, 10, 40))]), Err(EditError::NoTrack));
    assert_eq!(tl.paste(&[(1, Kind::Video, Clip::new(a, 0, 10, 40))]), Err(EditError::Kind));
    // meeting a clip by one tick is an overlap; butting is not; the whole paste is refused together
    assert_eq!(tl.paste(&[(0, Kind::Video, Clip::new(a, 0, 10, 19))]), Err(EditError::Overlap));
    assert!(tl.paste(&[(0, Kind::Video, Clip::new(a, 0, 10, 20))]).is_ok());
    assert_eq!(tl.paste(&[(0, Kind::Video, Clip::new(a, 0, 10, 40)), (0, Kind::Video, Clip::new(b, 0, 10, 45))]), Err(EditError::Overlap));
    assert_eq!(tl.paste(&[(0, Kind::Video, Clip::new(b, 50, 70, 40))]), Err(EditError::OutOfSource), "place's own validate");
    assert_eq!(tl, before);
}

// ---- STRIAGAPCLOSE (LEDGER SR857): close every gap of a track, insert a gap at a tick (named tail block) ----

/// A (100 ticks), B (60 ticks). V1: gap 0..5, A[0,10)@5, B[20,30)@15 under a 3-tick dissolve at 15, gap 25..30,
/// A[40,50)@30. A1: A[0,10)@0, gap 10..20, B[20,30)@20, A[50,60)@30 under a 4-tick explicit audio crossfade at 30.
fn striagapclose_base() -> (Timeline, SourceId, SourceId) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 15), Clip::new(a, 40, 50, 30)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 20), Clip::new(a, 50, 60, 30)];
    let tl = tl.add_transition(0, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let tl = tl.add_audio_xfade(1, 30, 4, timeline_core::Curve::Linear).unwrap();
    (tl, a, b)
}

/// Every gap of the one track closes, the leading one included; the other track never moves; a track with no gap is an
/// equal value.
#[test]
fn striagapclose_close_gaps_closes_every_gap_on_one_track() {
    let (tl, a, b) = striagapclose_base();
    let c = tl.close_gaps(0).unwrap();
    assert_eq!(c.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 50, 20)]);
    assert_eq!(c.tracks[1], tl.tracks[1]);
    assert_eq!(c.audio_xfades, tl.audio_xfades);
    assert_eq!(c.close_gaps(0).unwrap(), c);
    let d = tl.close_gaps(1).unwrap();
    assert_eq!(d.tracks[1].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 50, 60, 20)]);
    assert_eq!(d.tracks[0], tl.tracks[0]);
    println!("striagapclose: V1 {:?}", c.tracks[0].clips);
}

/// A gap inside a clip splits it and pushes the tail and the rest; inside a gap it pushes the next clip; at a clip start
/// it pushes that clip.
#[test]
fn striagapclose_insert_gap_splits_and_pushes() {
    let (tl, a, b) = striagapclose_base();
    let g = tl.insert_gap(0, 7, 4).unwrap();
    assert_eq!(g.tracks[0].clips, vec![Clip::new(a, 0, 2, 5), Clip::new(a, 2, 10, 11), Clip::new(b, 20, 30, 19), Clip::new(a, 40, 50, 34)]);
    assert_eq!(g.tracks[1], tl.tracks[1]);
    let g = tl.insert_gap(0, 27, 2).unwrap();
    assert_eq!(g.tracks[0].clips[2], Clip::new(a, 40, 50, 32));
    assert_eq!(g.tracks[0].clips[..2], tl.tracks[0].clips[..2]);
    let g = tl.insert_gap(0, 5, 3).unwrap();
    assert_eq!(g.tracks[0].clips[0], Clip::new(a, 0, 10, 8));
}

/// Each refusal by name; the input is untouched.
#[test]
fn striagapclose_refusals_by_name() {
    let (tl, _, _) = striagapclose_base();
    let before = tl.clone();
    assert_eq!(tl.close_gaps(9), Err(EditError::NoTrack));
    assert_eq!(tl.insert_gap(9, 0, 1), Err(EditError::NoTrack));
    assert_eq!(tl.insert_gap(0, 0, 0), Err(EditError::Empty));
    assert_eq!(tl.insert_gap(0, 0, -2), Err(EditError::Empty));
    assert_eq!(tl.insert_gap(0, -1, 1), Err(EditError::Negative));
    assert_eq!(tl.insert_gap(0, 40, 1), Err(EditError::NoClip));
    assert_eq!(tl.insert_gap(0, 45, 1), Err(EditError::NoClip));
    assert_eq!(tl, before);
}

/// A transition or explicit audio crossfade on a clip that moves goes with it (the shared direct shift); a black
/// transition that would gain a neighbour, and a gap opened on a transitioned cut, are refused by name (`Transition`).
#[test]
fn striagapclose_transitions_and_crossfades_move_with_their_clips() {
    let (tl, a, b) = striagapclose_base();
    assert_eq!(tl.close_gaps(0).unwrap().tracks[0].transitions[0].at, 10);
    assert_eq!(tl.insert_gap(0, 7, 4).unwrap().tracks[0].transitions[0].at, 19);
    assert_eq!(tl.close_gaps(1).unwrap().audio_xfades[0].at, 20);
    assert_eq!(tl.insert_gap(1, 25, 3).unwrap().audio_xfades[0].at, 33);
    assert_eq!(tl.insert_gap(0, 15, 1), Err(EditError::Transition));
    assert_eq!(tl.insert_gap(1, 30, 1), Err(EditError::Transition));
    // black: A[0,10)@0, B[0,10)@20 on V1
    let mut k = Timeline::new(25);
    let (ka, kb) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.tracks[0].clips = vec![Clip::new(ka, 0, 10, 0), Clip::new(kb, 0, 10, 20)];
    let to = k.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(to.close_gaps(0).map(|c| (c.tracks[0].clips[1].at, c.tracks[0].transitions.len())), Ok((10, 0))); // STRIAGAPSBLACK (SR909): the closed gap's to-black is removed, no longer refused
    let pushed = to.insert_gap(0, 12, 5).unwrap();
    assert_eq!((pushed.tracks[0].transitions[0].at, pushed.tracks[0].clips[1].at), (10, 25));
    let from = k.add_transition_from_black(0, 20, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(from.close_gaps(0).map(|c| (c.tracks[0].clips[1].at, c.tracks[0].transitions.len())), Ok((10, 0))); // STRIAGAPSBLACK (SR909): the closed gap's from-black is removed, no longer refused
    // a from-black on the LEADING gap stays valid when it closes: nothing ends at 0
    let mut l = Timeline::new(25);
    let lb = l.add_source("B", 60);
    l.add_track(Kind::Video);
    l.tracks[0].clips = vec![Clip::new(lb, 0, 10, 20)];
    let l = l.add_transition_from_black(0, 20, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let lc = l.close_gaps(0).unwrap();
    assert_eq!((lc.tracks[0].clips[0].at, lc.tracks[0].transitions[0].at), (0, 0));
    let _ = (a, b);
}

/// The document after each op round-trips through the EDL byte-exact.
#[test]
fn striagapclose_edl_round_trip() {
    let (tl, _, _) = striagapclose_base();
    for t in [tl.close_gaps(0).unwrap(), tl.close_gaps(1).unwrap(), tl.insert_gap(0, 7, 4).unwrap()] {
        let text = timeline_core::edl::write(&t, "GAPS").unwrap();
        let back = timeline_core::edl::parse(&text, 25).unwrap();
        let video = |t: &Timeline| t.tracks.iter().find(|k| k.kind == Kind::Video).map(|k| (k.clips.clone(), k.transitions.clone()));
        assert_eq!((video(&back), timeline_core::edl::write(&back, "GAPS").unwrap()), (video(&t), text));
    }
}

/// `close-gaps` / `gap <n>` through THE verb dispatch: one commit each, undo restores, an equal value commits nothing,
/// nothing selected is `NoClip`, the selection follows its clip across a split, malformed words are not this verb.
#[test]
fn striagapclose_editor_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, b) = striagapclose_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("close-gaps"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.close_gaps(0).unwrap(), 1));
    assert_eq!(st.verb("close-gaps"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    st.seek(7);
    assert_eq!(st.verb("gap 4"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.insert_gap(0, 7, 4).unwrap(), 1));
    assert_eq!(st.selection, Some((0, 2)));
    assert_eq!(st.selected(), Some(Clip::new(b, 20, 30, 19)));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("gap 0"), Some(Err(EditError::Empty)));
    assert_eq!(st.verb("gap x"), None);
    assert_eq!(st.verb("gap -1"), None);
    assert_eq!(st.verb("gap 1 2"), None);
    st.deselect();
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.verb("close-gaps"), Some(Err(EditError::NothingUnder)));
    st.playhead = ph;
    assert_eq!(st.verb("gap 3"), Some(Err(EditError::NoClip)));
    assert_eq!(st.timeline, tl);
}

// ---- STRIANUDGE (LEDGER SR855): `nudge <d>` on THE dispatch, over move_set (named tail block) ----

/// `nudge <d>` is `move_many` of the set by `d` ticks as ONE undo step; a refusal (negative, overlap, nothing selected)
/// leaves the state; `nudge-` / `nudge+` are unchanged; any other shape is not an editor verb.
#[test]
fn strianudge_verb_moves_the_set_by_a_count() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("nudge 10"), Some(Ok(())));
    assert_eq!(st.timeline, tl.move_many(&[(0, 1)], 10).unwrap());
    assert_eq!((st.undo_depth(), st.selection, st.set.clone()), (1, Some((0, 1)), vec![(0, 1)]));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("nudge 5"), Some(Ok(())));
    let five = tl.move_many(&[(0, 0), (0, 1)], 5).unwrap();
    assert_eq!((&st.timeline, st.set.clone()), (&five, vec![(0, 0), (0, 1)]));
    let depth = st.undo_depth();
    assert_eq!(st.verb("nudge -50"), Some(Err(EditError::Negative)));
    assert_eq!((&st.timeline, st.undo_depth()), (&five, depth));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("nudge 3"), Some(Err(EditError::Overlap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    for v in ["nudge 0", "nudge x", "nudge 1 2", "nudge", "nudge+7"] {
        assert_eq!(st.verb(v), None, "{v}");
    }
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.timeline, tl.move_many(&[(0, 1)], 1).unwrap());
    st.deselect();
    assert_eq!(st.verb("nudge 1"), Some(Err(EditError::NoClip)));
    println!("strianudge: nudge 10 / nudge 5 over a set of two, one commit each; -50 Negative, +3 Overlap, deselected NoClip");
}

// ---- STRIATRACKADDREMOVE (LEDGER SR856): add / remove a track, the canonical slot, the carried indices, the EDL (named tail block) ----

mod striatrackaddremove {
    use timeline_core::editor::EditorState;
    use timeline_core::{Clip, Curve, EditError, Kind, Timeline, edl};

    /// V1 A[0,20)@0 B[0,20)@20; A1 the same with an equal-power crossfade on its cut; A2 A[0,10)@0.
    fn three() -> Timeline {
        let mut tl = Timeline::new(25);
        let (a, b) = (tl.add_source("A", 100), tl.add_source("B", 100));
        let (v1, a1, a2) = (tl.add_track(Kind::Video), tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
        tl.tracks[v1].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        tl.tracks[a1].clips = tl.tracks[v1].clips.clone();
        tl.tracks[a2].clips = vec![Clip::new(a, 0, 10, 0)];
        tl.add_audio_xfade(a1, 20, 4, Curve::EqualPower).unwrap()
    }

    /// A video track goes after the last video track (before the audio), an audio one after the last audio; the xfade's
    /// track index follows its track; a tenth of a kind is `Tracks`; with no track of a kind, video first, audio last.
    #[test]
    fn striatrackaddremove_insert_slots_and_cap() {
        let tl = three();
        let v = tl.insert_track(Kind::Video).unwrap();
        assert_eq!(v.tracks.iter().map(|t| t.kind).collect::<Vec<_>>(), vec![Kind::Video, Kind::Video, Kind::Audio, Kind::Audio]);
        assert!(v.tracks[1].clips.is_empty());
        assert_eq!((v.audio_xfades[0].track, v.tracks[2].clips.clone()), (2, tl.tracks[1].clips.clone()));
        let a = tl.insert_track(Kind::Audio).unwrap();
        assert_eq!((a.tracks.len(), a.tracks[3].kind, a.audio_xfades[0].track), (4, Kind::Audio, 1));
        assert_eq!((a.track_of(Kind::Audio, 3), a.track_word(3).as_deref(), a.track_word(0).as_deref()), (Some(3), Some("A3"), Some("V")));
        let mut full = tl.clone();
        for _ in 0..8 {
            full = full.insert_track(Kind::Video).unwrap();
        }
        assert_eq!(full.insert_track(Kind::Video), Err(EditError::Tracks));
        assert_eq!(full.insert_track(Kind::Audio).map(|t| t.tracks.len()), Ok(12));
        let empty = Timeline::new(25);
        assert_eq!((empty.track_slot(Kind::Video), empty.track_slot(Kind::Audio)), (0, 0));
        let only_a = empty.insert_track(Kind::Audio).unwrap();
        assert_eq!((only_a.track_slot(Kind::Video), only_a.track_slot(Kind::Audio)), (0, 1));
    }

    /// Removing a track takes its clips, transitions and explicit crossfades; a later crossfade moves down one track;
    /// no such track is `NoTrack`; the source timeline is untouched.
    #[test]
    fn striatrackaddremove_remove_shifts_xfades_and_drops_its_own() {
        let tl = three();
        let before = tl.clone();
        let r = tl.remove_track(0).unwrap();
        assert_eq!((r.tracks.len(), r.audio_xfades[0].track), (2, 0));
        assert_eq!(r.tracks[0], tl.tracks[1]);
        let own = tl.remove_track(1).unwrap();
        assert!(own.audio_xfades.is_empty());
        assert_eq!(own.tracks[1], tl.tracks[2]);
        let last = tl.remove_track(2).unwrap();
        assert_eq!(last.audio_xfades, tl.audio_xfades);
        assert_eq!(tl.remove_track(3), Err(EditError::NoTrack));
        assert_eq!(tl, before);
    }

    /// The words through THE dispatch: one undo step each; the selection and set follow their clips; a removed track's
    /// selection goes; each refusal by name; other `track+` shapes are not editor verbs.
    #[test]
    fn striatrackaddremove_verb_one_undo_step_and_selection_follows() {
        let tl = three();
        let mut st = EditorState::new(tl.clone());
        st.select(1, 1).unwrap();
        st.select_add(2, 0).unwrap();
        let sel = st.selected();
        assert_eq!(st.verb("track+ video"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.timeline.tracks.len()), (1, 4));
        assert_eq!((st.selected(), st.set.clone()), (sel, vec![(2, 1), (3, 0)]));
        assert_eq!(st.verb("track- V2"), Some(Ok(())));
        assert_eq!((st.timeline.clone(), st.selected(), st.undo_depth()), (tl.clone(), sel, 2));
        assert_eq!(st.verb("track-"), Some(Ok(())), "bare: the primary's track (A2) with its clip");
        assert_eq!((st.timeline.tracks.len(), st.selection, st.set.clone()), (2, Some((1, 1)), vec![(1, 1)]), "A2's entry dropped");
        assert_eq!(st.timeline, tl.remove_track(2).unwrap());
        assert!(st.undo());
        assert_eq!(st.timeline, tl);
        st.deselect();
        assert_eq!(st.verb("track-"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.verb("track- A3"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.verb("track- X"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.verb("track- V V"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.track_minus_target("track- A1"), Some(Ok(1)));
        assert_eq!(st.verb("track+"), None);
        assert_eq!(st.verb("track+ title"), None);
        for _ in 0..7 {
            assert_eq!(st.verb("track+ audio"), Some(Ok(())));
        }
        let depth = st.undo_depth();
        assert_eq!(st.verb("track+ audio"), Some(Err(EditError::Tracks)));
        assert_eq!(st.undo_depth(), depth, "a refusal commits nothing");
    }

    /// An empty trailing track survives a save: `* UNA TRACKS` is written last in the header only then, parse restores
    /// the track, write(parse(write)) is byte-identical; a timeline without one writes exactly as before; refusals.
    #[test]
    fn striatrackaddremove_edl_empty_trailing_track_round_trips() {
        let tl = three();
        let plain = edl::write(&tl, "T").unwrap();
        assert!(!plain.contains("* UNA TRACKS"));
        let mid = tl.insert_track(Kind::Video).unwrap().remove_track(0).unwrap().insert_track(Kind::Video).unwrap();
        let both = tl.insert_track(Kind::Video).unwrap().insert_track(Kind::Audio).unwrap();
        let text = edl::write(&both, "T").unwrap();
        assert!(text.contains("* UNA TRACKS 2 3\n\n001"), "{text}");
        assert_eq!(text.replace("* UNA TRACKS 2 3\n", ""), plain, "only the one line differs");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back, both);
        assert_eq!(edl::write(&back, "T").unwrap(), text);
        assert_eq!(edl::parse(&edl::write(&mid, "T").unwrap(), 25).unwrap(), mid);
        let mut empty = Timeline::new(25);
        empty = empty.insert_track(Kind::Video).unwrap();
        let e = edl::write(&empty, "E").unwrap();
        assert!(e.contains("* UNA TRACKS 1 0\n"), "{e}");
        assert_eq!(edl::parse(&e, 25).unwrap(), empty);
        let at = text.lines().position(|l| l.starts_with("* UNA TRACKS")).unwrap() + 1;
        for bad in ["* UNA TRACKS 2", "* UNA TRACKS 2 3 4", "* UNA TRACKS x 3", "* UNA TRACKS 10 3", "* UNA TRACKS 2 3\n* UNA TRACKS 2 3"] {
            let t = text.replace("* UNA TRACKS 2 3", bad);
            let line = if bad.contains('\n') { at + 1 } else { at };
            assert_eq!(edl::parse(&t, 25), Err(edl::EdlError::Syntax { line }), "{bad}");
        }
        assert_eq!(edl::parse(&text.replace("* UNA TRACKS 2 3", "* UNA TRACKS 0 0"), 25).unwrap(), tl, "a floor below the events: theirs");
    }
}

// ---- STRIACROP (LEDGER SR867): the per-clip crop: geometry, the crop pass, the op, the word and the EDL line (named tail block) ----
mod striacrop {
    use super::base;
    use timeline_core::edl::{self, EdlError};
    use timeline_core::editor::EditorState;
    use timeline_core::{Clip, Crop, EditError, SizePolicy, TransitionKind, crop_frame};

    const C: Crop = Crop { l: 250, t: 0, r: 250, b: 0 };

    #[test]
    fn striacrop_rect_and_validity() {
        let r = Crop { l: 100, t: 200, r: 300, b: 400 }.rect(1000, 500);
        assert_eq!((r.x, r.y, r.w, r.h), (100, 100, 600, 200));
        let r = Crop::NONE.rect(7, 3);
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 7, 3));
        let r = Crop { l: 999, t: 0, r: 0, b: 999 }.rect(4, 2);
        assert_eq!((r.x, r.y, r.w, r.h), (3, 0, 1, 1), "at least one sample, inside the frame");
        assert!(Crop { l: 499, t: 0, r: 500, b: 999 }.ok());
        assert!(!Crop { l: 500, t: 0, r: 500, b: 0 }.ok());
        assert!(!Crop { l: 0, t: 1000, r: 0, b: 0 }.ok());
        assert_eq!(Crop::default(), Crop::NONE);
        assert_eq!(Clip::new(timeline_core::SourceId(0), 0, 1, 0).crop, Crop::NONE);
    }

    #[test]
    fn striacrop_crop_frame_by_policy() {
        let px: Vec<u32> = (0..8).collect(); // 4 x 2: 0 1 2 3 / 4 5 6 7
        let l = Crop { l: 500, t: 0, r: 0, b: 0 };
        assert_eq!(crop_frame(&px, 4, 2, l, SizePolicy::Stretch, 99), vec![2, 2, 3, 3, 6, 6, 7, 7]);
        assert_eq!(crop_frame(&px, 4, 2, l, SizePolicy::Letterbox, 99), vec![99, 2, 3, 99, 99, 6, 7, 99]);
        assert_eq!(crop_frame(&px, 4, 2, l, SizePolicy::Adopt, 99), vec![99, 2, 3, 99, 99, 6, 7, 99], "Adopt places as Letterbox");
        assert_eq!(crop_frame(&px, 4, 2, l, SizePolicy::Fill, 99), vec![2, 2, 3, 3, 2, 2, 3, 3]);
        assert_eq!(crop_frame(&px, 4, 2, Crop::NONE, SizePolicy::Letterbox, 99), px, "no crop: the frame");
        assert_eq!(crop_frame(&px, 4, 2, Crop { l: 0, t: 500, r: 0, b: 0 }, SizePolicy::Stretch, 99), vec![4, 5, 6, 7, 4, 5, 6, 7]);
        assert_eq!(crop_frame(&px[..5], 4, 2, l, SizePolicy::Stretch, 99), px[..5].to_vec(), "a short frame comes back as it was");
    }

    #[test]
    fn striacrop_set_crop_and_refusals() {
        let (tl, _, _) = base();
        let t2 = tl.set_crop(0, 1, C).unwrap();
        assert_eq!(t2.tracks[0].clips[1].crop, C);
        assert_eq!(t2.tracks[0].clips[0].crop, Crop::NONE);
        assert_eq!(tl.tracks[0].clips[1].crop, Crop::NONE, "pure");
        assert_eq!(tl.set_crop(0, 1, Crop { l: 500, t: 0, r: 500, b: 0 }), Err(EditError::Crop));
        assert_eq!(tl.set_crop(0, 9, C), Err(EditError::NoClip));
        assert_eq!(tl.set_crop(9, 0, C), Err(EditError::NoTrack));
        assert_eq!(tl.set_crop(1, 0, C), Err(EditError::Kind));
        assert_eq!(EditError::Crop.to_string(), "crop is l t r b in 1/1000 with l + r and t + b under 1000");
        let s = t2.split(0, 15).unwrap();
        assert_eq!((s.tracks[0].clips[1].crop, s.tracks[0].clips[2].crop), (C, C), "both halves keep the crop");
        let m = t2.move_clip(0, 1, 0, 40).unwrap();
        assert_eq!(m.tracks[0].clips[1].crop, C);
    }

    #[test]
    fn striacrop_crop_at_incoming_and_outgoing() {
        let (tl, _, _) = base();
        let tl = tl.set_crop(0, 0, C).unwrap().add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
        assert_eq!(tl.crop_at(0, 5, false), C);
        assert_eq!(tl.crop_at(0, 11, false), Crop::NONE, "the incoming B");
        assert_eq!(tl.crop_at(0, 11, true), C, "the transition's outgoing A");
        assert_eq!(tl.crop_at(0, 14, true), Crop::NONE, "past the transition");
        assert_eq!(tl.crop_at(7, 5, false), Crop::NONE);
    }

    #[test]
    fn striacrop_verb_one_undo_step() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("crop 250 0 250 0"), Some(Err(EditError::NoClip)));
        st.playhead = ph;
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("crop 250 0 250 0"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.crop)), (1, Some(C)));
        assert_eq!(st.verb("crop 250 0 250 0"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same crop commits nothing");
        for bad in ["crop 1 2 3", "crop 1 2 3 4 5", "crop a 0 0 0", "crop -1 0 0 0", "crop 600 0 400 0"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::Crop)), "{bad}");
        }
        assert_eq!(st.undo_depth(), 1);
        assert!(st.undo());
        assert_eq!(st.timeline, tl);
        assert!(st.redo());
        assert_eq!(st.selected().map(|c| c.crop), Some(C));
        assert_eq!(st.verb("crop 0 0 0 0"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.crop)), (2, Some(Crop::NONE)));
        assert_eq!(st.verb("cropx"), None, "not a crop word");
    }

    #[test]
    fn striacrop_edl_round_trip() {
        let (tl, _, _) = base();
        let plain = edl::write(&tl, "T").unwrap();
        assert!(!plain.contains("UNA CROP"));
        let t2 = tl.set_crop(0, 1, Crop { l: 1, t: 2, r: 3, b: 4 }).unwrap();
        let text = edl::write(&t2, "T").unwrap();
        assert!(text.contains("\n* UNA CROP 1 2 3 4\n"), "{text}");
        assert_eq!(text.replace("* UNA CROP 1 2 3 4\n", ""), plain, "the one added line");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back.tracks[0].clips[1].crop, Crop { l: 1, t: 2, r: 3, b: 4 });
        assert_eq!(edl::write(&back, "T").unwrap(), text);
        assert_eq!(edl::parse(&plain, 25).unwrap().tracks[0].clips[1].crop, Crop::NONE);
    }

    #[test]
    fn striacrop_edl_refusals() {
        const V: &str = "001  A        V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        const A: &str = "002  A        A     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        const BL: &str = "001  BL       V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        let h = "FCM: NON-DROP FRAME\n";
        let ok = format!("{h}{V}* UNA CROP 10 20 30 40\n");
        assert_eq!(edl::parse(&ok, 25).unwrap().tracks[0].clips[0].crop, Crop { l: 10, t: 20, r: 30, b: 40 });
        for (text, line) in [
            (format!("{h}* UNA CROP 1 2 3 4\n{V}"), 2),
            (format!("{h}{V}{A}* UNA CROP 1 2 3 4\n"), 4),
            (format!("{h}{BL}* UNA CROP 1 2 3 4\n"), 3),
            (format!("{h}{V}* UNA CROP 1 2 3\n"), 3),
            (format!("{h}{V}* UNA CROP 1 2 3 x\n"), 3),
            (format!("{h}{V}* UNA CROP 600 0 400 0\n"), 3),
            (format!("{h}{V}* UNA CROP 0 0 0 0\n"), 3),
            (format!("{h}{V}* UNA CROP 1 2 3 4\n* UNA CROP 1 2 3 4\n"), 4),
        ] {
            assert_eq!(edl::parse(&text, 25).map(|_| ()), Err(EdlError::Syntax { line }), "{text}");
        }
    }
}

// ---- STRIAOPACITY (LEDGER SR868): the `opacity <pct>` word through the one commit (named tail block) ----

/// `opacity 50` sets every selected clip as ONE undo step; the same value again commits nothing; each refusal is named.
#[test]
fn striaopacity_opacity_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut st = EditorState::new(tl.clone());
    { let d = st.undo_depth(); assert_eq!(st.verb("opacity 50"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("opacity 50"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline, tl.set_opacity(&[(0, 0), (0, 1)], 50).unwrap());
    assert!(st.timeline.tracks[0].clips.iter().all(|c| c.opacity == 50));
    assert_eq!(st.verb("opacity 50"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same value commits nothing");
    for bad in ["opacity", "opacity 101", "opacity half", "opacity 50 60"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::Opacity)), "{bad}");
    }
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("opacity 50"), Some(Err(EditError::Opacity)), "an audio clip");
    assert_eq!(st.timeline, tl);
}

// ---- STRIACLIPLINK (LEDGER SR863): the clip link group through the selection set (named tail block) ----
use timeline_core::editor::Edge;

/// V1 + A1 from one source each: A[0,10)@0 and B[20,30)@10 on both tracks (the picture and its sound).
fn striacliplink_base() -> Timeline {
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    tl.validate().unwrap();
    tl
}

/// The same with V1's and A1's first clips linked as group 1.
fn striacliplink_linked() -> Timeline {
    striacliplink_base().set_group(&[(0, 0), (1, 0)], 1).unwrap()
}

#[test]
fn striacliplink_mates_and_set_group() {
    let tl = striacliplink_base();
    assert_eq!(tl.next_group(), 1);
    assert_eq!(tl.mates(0, 0), vec![(0, 0)], "an unlinked clip is its own set");
    let ln = striacliplink_linked();
    assert_eq!((ln.tracks[0].clips[0].group, ln.tracks[1].clips[0].group, ln.tracks[0].clips[1].group), (1, 1, 0));
    assert_eq!(ln.mates(1, 0), vec![(0, 0), (1, 0)]);
    assert_eq!(ln.mates(0, 9), Vec::<(usize, usize)>::new());
    assert_eq!(ln.next_group(), 2);
    assert_eq!(tl.set_group(&[], 1), Err(EditError::NoClip));
    assert_eq!(tl.set_group(&[(0, 9)], 1), Err(EditError::NoClip));
    assert_eq!(tl.set_group(&[(7, 0)], 1), Err(EditError::NoTrack));
    assert_eq!(tl, striacliplink_base(), "a refusal leaves the timeline");
    assert_eq!(ln.set_group(&[(0, 0), (1, 0)], 0).unwrap(), tl, "group 0 unlinks");
}

#[test]
fn striacliplink_split_linked_pairs_halves() {
    let tl = striacliplink_base();
    assert_eq!(tl.split_linked(0, 4), tl.split(0, 4), "unlinked: exactly split");
    assert_eq!(tl.split_linked(0, 10), tl.split(0, 10), "no clip spans a cut: the same refusal");
    assert_eq!(tl.split_linked(9, 4), Err(EditError::NoTrack));
    let ln = striacliplink_linked();
    let s = ln.split_linked(0, 4).unwrap();
    for k in 0..2 {
        let c = &s.tracks[k].clips;
        assert_eq!(c.len(), 3, "track {k} split");
        assert_eq!((c[0].src_in, c[0].src_out, c[0].at, c[0].group), (0, 4, 0, 1), "the head keeps the id");
        assert_eq!((c[1].src_in, c[1].src_out, c[1].at, c[1].group), (4, 10, 4, 2), "the tails share a fresh id");
        assert_eq!(c[2].group, 0);
    }
    assert_eq!(s.mates(0, 1), vec![(0, 1), (1, 1)]);
    assert_eq!(ln.split(0, 4).unwrap().tracks[0].clips[1].group, 1, "the bare op keeps the id on both halves");
}

#[test]
fn striacliplink_split_at_playhead_is_split_for_group_zero() {
    let mut st = EditorState::new(striacliplink_base());
    st.select(0, 0).unwrap();
    st.seek(4);
    st.split_at_playhead().unwrap();
    assert_eq!(st.timeline, striacliplink_base().split(0, 4).unwrap(), "unlinked: the trunk's split, byte for byte");
    let mut st = EditorState::new(striacliplink_linked());
    st.select(0, 0).unwrap();
    st.seek(4);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.timeline, striacliplink_linked().split_linked(0, 4).unwrap());
    assert_eq!(st.set, vec![(0, 1), (1, 1)], "the right halves selected, as a pair");
    assert_eq!(st.undo_depth(), 1);
}

#[test]
fn striacliplink_select_takes_the_group() {
    let mut st = EditorState::new(striacliplink_linked());
    st.select(0, 0).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
    st.deselect();
    st.select_add(1, 0).unwrap();
    assert_eq!(st.set, vec![(0, 0), (1, 0)], "shift-click on one member");
    st.select_many(&[(1, 0)], false);
    assert_eq!(st.set, vec![(0, 0), (1, 0)], "a marquee crossing one member");
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1)], "an unlinked clip alone");
}

#[test]
fn striacliplink_unlink_lets_one_member_be_selected_alone() {
    let mut st = EditorState::new(striacliplink_linked());
    st.select_many(&[(0, 0)], false);
    assert_eq!(st.verb("unlink"), Some(Ok(())));
    assert_eq!(st.timeline, striacliplink_base());
    st.select_many(&[(0, 0)], false);
    assert_eq!(st.set, vec![(0, 0)], "marquee: alone after unlink");
    st.deselect();
    st.select_add(1, 0).unwrap();
    assert_eq!(st.set, vec![(1, 0)], "shift-click: alone after unlink");
}

#[test]
fn striacliplink_move_set_moves_the_group() {
    let mut tl = striacliplink_linked();
    tl.tracks[0].clips[1].at = 20; // room after both first clips
    tl.tracks[1].clips[1].at = 20;
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[1].clips[0].at), (1, 1), "both moved");
    assert_eq!(st.timeline, tl.move_many(&[(0, 0), (1, 0)], 1).unwrap());
    assert_eq!(st.set, vec![(0, 0), (1, 0)], "the set follows");
    assert_eq!(st.undo_depth(), 1, "one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
}

#[test]
fn striacliplink_delete_and_lift_take_the_group() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.timeline, tl.ripple_delete_many(&[(0, 0), (1, 0)]).unwrap());
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len()), (1, 1));
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("lift"), Some(Ok(())));
    assert_eq!(st.timeline, tl.lift_many(&[(0, 0), (1, 0)]).unwrap());
    assert_eq!(st.undo_depth(), 1);
}

#[test]
fn striacliplink_trim_carries_the_group() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.trim(Edge::Out, -2).unwrap();
    assert_eq!(st.timeline, tl.trim_out(0, 0, 8).unwrap().trim_out(1, 0, 8).unwrap());
    assert_eq!((st.timeline.tracks[1].clips[0].src_out, st.timeline.tracks[0].clips[0].group), (8, 1), "the mate follows (STRIALINKTRIM SR910); the id stays");
}

#[test]
fn striacliplink_link_unlink_words() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("link"), Some(Err(EditError::NoClip)), "nothing selected");
    assert_eq!(st.verb("unlink"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("link"), Some(Err(EditError::NoClip)), "a set of one");
    assert_eq!(st.verb("unlink"), Some(Ok(())), "nothing linked: no commit");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.select_add(1, 0).unwrap();
    assert_eq!(st.verb("link"), Some(Ok(())));
    assert_eq!(st.timeline, striacliplink_linked());
    assert_eq!(st.undo_depth(), 1);
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("link"), Some(Ok(())), "a relink merges the old group into a fresh one");
    assert_eq!(st.timeline.tracks[0].clips.iter().chain(&st.timeline.tracks[1].clips).map(|c| c.group).collect::<Vec<_>>(), vec![2, 2, 2, 0]);
    assert_eq!(st.verb("unlink"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 3));
    assert_eq!(st.verb("links"), None, "not a word");
}

// ---- STRIACOLORLIFT (LEDGER SR869): the per-clip grade, its op, its word and THE per-pixel pass (named tail block) ----

fn striacolorlift_px(g: timeline_core::Grade, p: [u8; 4]) -> [u8; 4] {
    let mut v = p;
    g.apply(&mut v);
    v
}

/// KAT: identity at 0/0/0 is byte-identical over a grid of r / g / b (every step of 5, 0 and 255 in) with alpha varied.
#[test]
fn striacolorlift_identity_is_byte_identical() {
    let mut rgba = Vec::new();
    for r in (0..=255u8).step_by(5) {
        for g in (0..=255u8).step_by(5) {
            for b in (0..=255u8).step_by(5) {
                rgba.extend_from_slice(&[r, g, b, r ^ b]);
            }
        }
    }
    let before = rgba.clone();
    timeline_core::Grade::IDENTITY.apply(&mut rgba);
    assert_eq!(rgba, before);
}

/// KAT: brightness +100/1000 lifts mid grey by round(25.5) = 26; the ends clamp; alpha is untouched.
#[test]
fn striacolorlift_brightness_on_mid_grey() {
    let g = |b| timeline_core::Grade { brightness: b, ..timeline_core::Grade::IDENTITY };
    assert_eq!(striacolorlift_px(g(100), [128, 128, 128, 255]), [154, 154, 154, 255]);
    assert_eq!(striacolorlift_px(g(-100), [128, 128, 128, 7]), [102, 102, 102, 7]);
    assert_eq!(striacolorlift_px(g(1000), [128, 128, 128, 255]), [255, 255, 255, 255]);
    assert_eq!(striacolorlift_px(g(-1000), [128, 128, 128, 255]), [0, 0, 0, 255]);
}

/// KAT: saturation -1000 gives luma grey by yuv_core's ONE RGB -> Y' weights (the export converter's), and grey stays grey.
#[test]
fn striacolorlift_saturation_off_is_the_trees_luma() {
    let (ky, _, _, _) = yuv_core::rgb_coeffs(yuv_core::KR_KB_601, true);
    assert_eq!(ky, [19595, 38470, 7471]);
    let g = timeline_core::Grade { saturation: -1000, ..timeline_core::Grade::IDENTITY };
    for p in [[200u8, 100, 50, 255], [255, 0, 0, 9], [0, 255, 0, 255], [0, 0, 255, 255], [128, 128, 128, 255], [13, 200, 77, 1]] {
        let y = ((ky[0] * p[0] as i64 + ky[1] * p[1] as i64 + ky[2] * p[2] as i64 + 32768) >> 16) as u8;
        assert_eq!(striacolorlift_px(g, p), [y, y, y, p[3]], "{p:?}");
    }
    assert_eq!(striacolorlift_px(g, [200, 100, 50, 255]), [124, 124, 124, 255]);
}

/// KAT: contrast -1000 flattens to 128, +1000 doubles the distance from 128 (clamped).
#[test]
fn striacolorlift_contrast_about_mid_grey() {
    let g = |c| timeline_core::Grade { contrast: c, ..timeline_core::Grade::IDENTITY };
    assert_eq!(striacolorlift_px(g(-1000), [0, 77, 255, 255]), [128, 128, 128, 255]);
    assert_eq!(striacolorlift_px(g(1000), [64, 100, 192, 255]), [0, 72, 255, 255]);
}

/// The op: set_grade refuses by name (and leaves the timeline), a split keeps the grade on both halves, `grade_at` reads the
/// covering clip and a transition's outgoing one.
#[test]
fn striacolorlift_set_grade_refusals_and_lookup() {
    let (tl, _, _) = base();
    let g = timeline_core::Grade { brightness: 100, contrast: -200, saturation: 300 };
    assert_eq!(tl.set_grade(0, 1, timeline_core::Grade { saturation: 1001, ..g }), Err(EditError::Grade));
    assert_eq!(tl.set_grade(0, 1, timeline_core::Grade { brightness: -1001, ..g }), Err(EditError::Grade));
    assert_eq!(tl.set_grade(0, 9, g), Err(EditError::NoClip));
    assert_eq!(tl.set_grade(7, 0, g), Err(EditError::NoTrack));
    let mut au = tl.clone();
    au.tracks[1].clips = vec![Clip::new(au.tracks[0].clips[0].src, 0, 10, 0)];
    assert_eq!(au.set_grade(1, 0, g), Err(EditError::Kind));
    assert_eq!(EditError::Grade.to_string(), "color is b c s, each in -1000..=1000");
    let t2 = tl.set_grade(0, 1, g).unwrap();
    assert_eq!(t2.tracks[0].clips[1].grade, g);
    assert_eq!(t2.tracks[0].clips[0].grade, timeline_core::Grade::IDENTITY);
    let t3 = t2.split(0, 15).unwrap();
    assert_eq!((t3.tracks[0].clips[1].grade, t3.tracks[0].clips[2].grade), (g, g));
    assert_eq!(t2.grade_at(Some(0), 12, false), g);
    assert_eq!(t2.grade_at(Some(0), 5, false), timeline_core::Grade::IDENTITY);
    assert_eq!(t2.grade_at(Some(0), 25, true), g, "the last clip ending at or before 25 is B");
    assert_eq!(t2.grade_at(Some(0), 12, true), timeline_core::Grade::IDENTITY, "A is the outgoing at 12");
    assert_eq!(t2.grade_at(None, 12, false), timeline_core::Grade::IDENTITY);
}

/// The word: `color b c s` grades the selection in ONE undo step, the same grade again pushes none, bare `color` clears,
/// each refusal by name leaves the state.
#[test]
fn striacolorlift_color_word_is_one_commit() {
    let (tl, _, _) = base();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st.verb("color 100 0 0"), Some(Err(EditError::NoClip)));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("color 100 -200 300"), Some(Ok(())));
    let g = timeline_core::Grade { brightness: 100, contrast: -200, saturation: 300 };
    assert_eq!((st.timeline.tracks[0].clips[1].grade, st.undo_depth()), (g, 1));
    assert_eq!(st.verb("color 100 -200 300"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "the same grade commits nothing");
    for bad in ["color 1 2", "color 1 2 3 4", "color a 0 0", "color 40000 0 0", "color 1001 0 0"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::Grade)), "{bad}");
    }
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.verb("color"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 2));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[1].grade, g);
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("colour 1 2 3"), None, "not the word");
}

// ---- STRIATRACKREORDER (LEDGER SR877): swap a track with its same-kind neighbour (named tail block) ----

/// Tracks of `kinds`, track k holding A[k, k + 10)@0 and B[20, 30)@10 (each track's clips its own); every video track a
/// dissolve on its cut at 10, the LAST audio track an explicit audio crossfade there.
fn striatrackreorder_tl(kinds: &[Kind]) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    for (k, &kind) in kinds.iter().enumerate() {
        let t = tl.add_track(kind);
        tl.tracks[t].clips = vec![Clip::new(a, k as i64, k as i64 + 10, 0), Clip::new(b, 20, 30, 10)];
    }
    for k in 0..kinds.len() {
        if kinds[k] == Kind::Video {
            tl = tl.add_transition(k, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
        }
    }
    if let Some(k) = kinds.iter().rposition(|&x| x == Kind::Audio) {
        tl = tl.add_audio_xfade(k, 10, 2, timeline_core::Curve::Linear).unwrap();
    }
    tl.validate().unwrap();
    tl
}

/// Rule: the track swaps with the NEAREST track of its kind (other-kind tracks skipped); its clips and transitions travel
/// with it; every other track stays where it was.
#[test]
fn striatrackreorder_swaps_with_the_nearest_same_kind_track() {
    let tl = striatrackreorder_tl(&[Kind::Video, Kind::Audio, Kind::Video, Kind::Audio]);
    assert_eq!(tl.track_neighbour(2, true), Ok(0));
    assert_eq!(tl.track_neighbour(0, false), Ok(2));
    let up = tl.swap_track(2, true).unwrap();
    assert_eq!((&up.tracks[0], &up.tracks[2]), (&tl.tracks[2], &tl.tracks[0]), "V2 and V1 swapped, transitions with them");
    assert_eq!((&up.tracks[1], &up.tracks[3]), (&tl.tracks[1], &tl.tracks[3]), "the audio tracks unmoved");
    assert_eq!(up.audio_xfades, tl.audio_xfades);
    assert_eq!(tl.swap_track(0, false).unwrap(), up, "down from V1 is the same swap");
    assert_eq!(up.swap_track(0, false).unwrap(), tl, "swapping back is the identity");
}

/// Rule: `audio_xfades[].track` follows its track and the list stays in `(track, at)` order.
#[test]
fn striatrackreorder_remaps_the_audio_crossfade_track() {
    let tl = striatrackreorder_tl(&[Kind::Video, Kind::Audio, Kind::Video, Kind::Audio]);
    assert_eq!(tl.audio_xfades.len(), 1);
    assert_eq!(tl.audio_xfades[0].track, 3);
    let up = tl.swap_track(3, true).unwrap();
    assert_eq!(up.audio_xfades[0].track, 1, "the crossfade moved with A2");
    assert_eq!((&up.tracks[1], &up.tracks[3]), (&tl.tracks[3], &tl.tracks[1]));
    let mut two = tl.add_audio_xfade(1, 10, 3, timeline_core::Curve::EqualPower).unwrap();
    two = two.swap_track(1, false).unwrap();
    let order: Vec<(usize, i64)> = two.audio_xfades.iter().map(|x| (x.track, x.dur)).collect();
    assert_eq!(order, vec![(1, 2), (3, 3)], "re-sorted by track after the swap");
}

/// Refusals by name: no same-kind track that way, no such track; the timeline is unchanged.
#[test]
fn striatrackreorder_refusals() {
    let tl = striatrackreorder_tl(&[Kind::Video, Kind::Audio, Kind::Video, Kind::Audio]);
    let before = tl.clone();
    assert_eq!(tl.swap_track(0, true), Err(EditError::NoTrack), "V1 has no video track above");
    assert_eq!(tl.swap_track(2, false), Err(EditError::NoTrack), "V2 has no video track below (A2 is skipped)");
    assert_eq!(tl.swap_track(1, true), Err(EditError::NoTrack), "A1 has no audio track above (V1 is skipped)");
    assert_eq!(tl.swap_track(3, false), Err(EditError::NoTrack));
    assert_eq!(tl.swap_track(9, true), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

/// Rule: a within-kind reorder survives the EDL (channels renumber by rank within a kind; the reader is canonical).
#[test]
fn striatrackreorder_edl_round_trip_keeps_the_order() {
    use timeline_core::edl;
    let tl = striatrackreorder_tl(&[Kind::Video, Kind::Video, Kind::Audio, Kind::Audio]);
    for (track, up) in [(1, true), (3, true)] {
        let moved = tl.swap_track(track, up).unwrap();
        assert_ne!(moved, tl);
        let text = edl::write(&moved, "REORDER").unwrap();
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back, moved, "track {track}");
        assert_eq!(edl::write(&back, "REORDER").unwrap(), text);
    }
    // Interleaved in memory, the reader brings the tracks back canonical, each kind in its swapped order.
    let mixed = striatrackreorder_tl(&[Kind::Video, Kind::Audio, Kind::Video, Kind::Audio]).swap_track(2, true).unwrap();
    let back = edl::parse(&edl::write(&mixed, "MIXED").unwrap(), 25).unwrap();
    let clips = |t: &Timeline, k: Kind| t.tracks.iter().filter(|x| x.kind == k).map(|x| x.clips.clone()).collect::<Vec<_>>();
    assert_eq!(clips(&back, Kind::Video), clips(&mixed, Kind::Video));
    assert_eq!(clips(&back, Kind::Audio), clips(&mixed, Kind::Audio));
}

// ---- STRIAOPACITYFACE (LEDGER SR898): the opacity step words and the body painted at its opacity (named tail block) ----

/// `opacity-` steps the primary's opacity 10 % down as ONE undo step each, clamped at 0 (the eleventh step commits
/// nothing); `opacity+` steps back up; no selection is `NoClip`, an audio clip `Opacity`.
#[test]
fn striaopacityface_step_words_clamp_and_commit_once() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut st = EditorState::new(tl.clone());
    { let d = st.undo_depth(); assert_eq!(st.verb("opacity-"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| c.opacity), st.undo_depth()), (Some(90), 1));
    for _ in 0..9 {
        assert_eq!(st.verb("opacity-"), Some(Ok(())));
    }
    assert_eq!((st.selected().map(|c| c.opacity), st.undo_depth()), (Some(0), 10));
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| c.opacity), st.undo_depth()), (Some(0), 10), "at 0 nothing commits");
    assert_eq!(st.verb("opacity+"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| c.opacity), st.undo_depth()), (Some(10), 11));
    assert_eq!(st.timeline, tl.set_opacity(&[(0, 0)], 10).unwrap());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("opacity-"), Some(Err(EditError::Opacity)), "an audio clip");
    assert_eq!(st.undo_depth(), 11);
}

/// A clip at 50 % paints its body as `view::opacity_colour` of its reel colour over the row colour, at 0 % the row colour
/// itself; an opaque clip (also one set back to 100 %) paints byte for byte as before.
#[test]
fn striaopacityface_body_paints_at_its_opacity() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Layout, Order, ROW, clip_colour, opacity_colour};
    let (tl, a, _) = base();
    let (w, h) = (320u32, 160u32);
    let paint = |tl: &Timeline| view::paint(&EditorState::new(tl.clone()), w, h, Order::Rgba, None, None);
    let st = EditorState::new(tl.clone());
    let l = Layout::of(w, h, &st);
    let (x, y) = l.point(0, 5);
    let at = |px: &[u8]| {
        let i = ((y as usize) * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let before = paint(&tl);
    let reel = clip_colour(a.0, Kind::Video);
    assert_eq!(at(&before), reel, "opaque: the reel colour");
    let half = tl.set_opacity(&[(0, 0)], 50).unwrap();
    let want = opacity_colour(reel, ROW[0], 50);
    assert_ne!(want, reel);
    assert_eq!(at(&paint(&half)), want, "50 %: the blend");
    for ch in 0..3 {
        let (c, r) = (reel[ch] as i32, ROW[0][ch] as i32);
        assert!((want[ch] as i32 - (r + (c - r) / 2)).abs() <= 1, "channel {ch}: half way");
    }
    assert_eq!(at(&paint(&tl.set_opacity(&[(0, 0)], 0).unwrap())), ROW[0], "0 %: the row colour");
    assert_eq!(paint(&half.set_opacity(&[(0, 0)], timeline_core::OPAQUE).unwrap()), before, "back to opaque: byte-identical");
    assert_eq!(opacity_colour(reel, ROW[0], timeline_core::OPAQUE), reel);
}

// ---- STRIAPASTEINSERT (LEDGER SR896): paste_as — SR854's one walk in a mode (named tail block) ----
#[test]
fn striapasteinsert_paste_as_insert_and_overwrite_through_place() {
    let (tl, a, b) = base(); // V1: A[0,10)@0 B[20,30)@10
    let one = Clip::new(b, 40, 45, 5);
    assert_eq!(tl.paste_as(&[(0, Kind::Video, one)], Some(Mode::Insert)).unwrap(), tl.place(0, one, Mode::Insert).unwrap());
    assert_eq!(tl.paste_as(&[(0, Kind::Video, one)], Some(Mode::Overwrite)).unwrap(), tl.place(0, one, Mode::Overwrite).unwrap(), "it carves");
    assert_eq!(tl.paste_as(&[(0, Kind::Video, one)], None), Err(EditError::Overlap), "None is SR854's never-overwrite paste");
    assert_eq!(tl.paste(&[(0, Kind::Video, one)]), Err(EditError::Overlap));
    // two items given out of order walk ascending: the later one never pushes the earlier
    let (x, y) = (Clip::new(a, 50, 55, 5), Clip::new(b, 0, 5, 12));
    let p = tl.paste_as(&[(0, Kind::Video, y), (0, Kind::Video, x)], Some(Mode::Insert)).unwrap();
    assert_eq!(p, tl.place(0, x, Mode::Insert).unwrap().place(0, y, Mode::Insert).unwrap());
    assert_eq!(p, tl.paste_as(&[(0, Kind::Video, x), (0, Kind::Video, y)], Some(Mode::Insert)).unwrap());
    assert_eq!((p.tracks[0].clips.iter().any(|c| *c == x), p.tracks[0].clips.iter().any(|c| *c == y)), (true, true), "each lands on its own tick");
}

#[test]
fn striapasteinsert_paste_as_refusals_by_name() {
    let (tl, a, _) = base();
    let before = tl.clone();
    for m in [Some(Mode::Insert), Some(Mode::Overwrite)] {
        assert_eq!(tl.paste_as(&[], m), Err(EditError::NoClip));
        assert_eq!(tl.paste_as(&[(2, Kind::Video, Clip::new(a, 0, 10, 40))], m), Err(EditError::NoTrack));
        assert_eq!(tl.paste_as(&[(1, Kind::Video, Clip::new(a, 0, 10, 40))], m), Err(EditError::Kind));
        assert_eq!(tl.paste_as(&[(0, Kind::Video, Clip::new(a, 90, 110, 40))], m), Err(EditError::OutOfSource), "place's own validate");
    }
    assert_eq!(tl, before);
}

// ---- STRIAGRADEFACE (LEDGER SR899): the grade step words (named tail block) ----

/// Each step word moves one field of the selected clip's grade by GRADE_STEP in ONE undo step; past the range it is
/// refused (EditError::Grade, not clamped) and the state stays; nothing selected is NoClip, an audio clip Kind.
#[test]
fn striagradeface_step_words_one_commit_each() {
    use timeline_core::editor::{EditorState, GRADE_STEP};
    let (tl, a, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(GRADE_STEP, 50);
    { let d = st.undo_depth(); assert_eq!(st.verb("bright+"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("bright+"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[1].grade.brightness, st.undo_depth()), (50, 1));
    assert_eq!(st.verb("bright-"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[1].grade, st.undo_depth()), (timeline_core::Grade::IDENTITY, 2));
    assert_eq!(st.verb("contrast-"), Some(Ok(())));
    assert_eq!(st.verb("sat+"), Some(Ok(())));
    let g = timeline_core::Grade { brightness: 0, contrast: -50, saturation: 50 };
    assert_eq!((st.timeline.tracks[0].clips[1].grade, st.undo_depth()), (g, 4));
    for _ in 0..19 {
        assert_eq!(st.verb("sat+"), Some(Ok(())));
    }
    assert_eq!(st.timeline.tracks[0].clips[1].grade.saturation, 1000);
    let (held, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("sat+"), Some(Err(EditError::Grade)));
    assert_eq!((&st.timeline, st.undo_depth()), (&held, depth));
    for _ in 0..depth {
        assert_eq!(st.verb("undo"), Some(Ok(())));
    }
    assert_eq!(st.timeline, tl);
    for w in ["bright", "bright++", "sat", "contrast"] {
        assert_eq!(st.verb(w), None, "{w}: not a step word");
    }
    let mut tl2 = tl.clone();
    tl2.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut st = EditorState::new(tl2.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("bright+"), Some(Err(EditError::Kind)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl2, 0));
}


// ---- STRIAUNDOHISTORY (LEDGER SR876): op names on the undo entries (named tail block) ----

/// Each verb names the undo step it commits; undo / redo move the name with the snapshot (`redo` is not a step); a refused
/// or foreign word adds nothing; a commit outside any verb (a drag's `Drag::finish` road, `move_selected`) is unnamed; a
/// commit after an undo drops the redo names with the redo stack; an outer armed word wins over the verb it calls.
#[test]
fn striaundohistory_verbs_name_their_steps() {
    use timeline_core::editor::{EditorState, HISTORY_N};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert_eq!(st.history_line(HISTORY_N), "history: nothing to undo");
    st.select(0, 1).unwrap();
    st.seek(15);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.verb("]"), Some(Ok(())));
    assert_eq!(st.verb("mark in"), Some(Ok(())));
    assert_eq!(st.history(HISTORY_N), vec![(3, Some("mark in")), (2, Some("trim in +1")), (1, Some("split"))]);
    assert_eq!(st.history_line(HISTORY_N), "history: 3 mark in | 2 trim in +1 | 1 split");
    let sel = st.selection;
    st.deselect();
    assert_eq!(st.verb("split"), Some(Err(EditError::NoClip)));
    assert_eq!(st.verb("play"), None);
    assert_eq!(st.history(HISTORY_N).len(), 3);
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.history(HISTORY_N), vec![(2, Some("trim in +1")), (1, Some("split"))]);
    assert_eq!(st.verb("redo"), Some(Ok(())));
    assert_eq!(st.history(HISTORY_N), vec![(3, Some("mark in")), (2, Some("trim in +1")), (1, Some("split"))]);
    st.select(0, 0).unwrap();
    st.move_selected(0, 100).unwrap();
    assert_eq!(st.history(2), vec![(4, None), (3, Some("mark in"))]);
    assert_eq!(st.history_line(2), "history: 4 (unnamed) | 3 mark in");
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.redo_depth(), 2);
    assert_eq!(st.verb("mark out"), Some(Ok(())));
    assert_eq!(st.redo_depth(), 0);
    assert_eq!(st.history(HISTORY_N), vec![(3, Some("mark out")), (2, Some("trim in +1")), (1, Some("split"))]);
    let armed = st.arm_word("outer");
    assert!(armed);
    assert!(!st.arm_word("inner"), "a word is armed: the outer one wins");
    assert_eq!(st.verb("mark clear"), Some(Ok(())));
    st.disarm_word(armed);
    assert_eq!(st.history(1), vec![(4, Some("outer"))]);
    println!("striaundohistory: {} (selection before the refusal {sel:?})", st.history_line(HISTORY_N));
}

/// Bounded: 300 verb commits keep UNDO_MAX snapshots and their names in lockstep (the cap drops the oldest name with the
/// oldest snapshot); a full undo and redo round brings every name back; the line lists `HISTORY_N`; a long word is clipped
/// to `WORD_MAX` bytes on a char boundary.
#[test]
fn striaundohistory_bounded() {
    use timeline_core::editor::{EditorState, HISTORY_N, UNDO_MAX, WORD_MAX};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    for i in 0..12 {
        assert_eq!(st.verb(if i % 2 == 0 { "nudge+" } else { "nudge-" }), Some(Ok(())));
    }
    assert_eq!(st.history(HISTORY_N).len(), 10);
    assert_eq!(st.history(99).len(), 12);
    assert_eq!(st.history_line(HISTORY_N).matches(" | ").count(), 9);
    for i in 12..300 {
        assert_eq!(st.verb(if i % 2 == 0 { "nudge+" } else { "nudge-" }), Some(Ok(())));
    }
    assert_eq!(st.undo_depth(), UNDO_MAX);
    let want: Vec<(usize, Option<&str>)> = (0..HISTORY_N).map(|k| (UNDO_MAX - k, Some(if k % 2 == 0 { "nudge -1" } else { "nudge +1" }))).collect();
    assert_eq!(st.history(HISTORY_N), want);
    let all: Vec<(usize, Option<String>)> = st.history(UNDO_MAX).into_iter().map(|(i, w)| (i, w.map(String::from))).collect();
    assert_eq!(all.len(), UNDO_MAX);
    assert!(all.iter().all(|(_, w)| w.is_some()), "every kept snapshot is named");
    while st.undo() {}
    assert_eq!((st.undo_depth(), st.redo_depth()), (0, UNDO_MAX));
    while st.redo() {}
    let back: Vec<(usize, Option<String>)> = st.history(UNDO_MAX).into_iter().map(|(i, w)| (i, w.map(String::from))).collect();
    assert_eq!(back, all);
    let long = format!("a{}", "\u{e9}".repeat(20));
    let armed = st.arm_word(&long);
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    st.disarm_word(armed);
    let top = st.history(1)[0].1.unwrap().to_string();
    assert!(top.len() <= WORD_MAX && long.starts_with(&top));
    assert_eq!(top.len(), 31, "32 falls inside a two-byte char: clipped to 31"); // STRIAHISTORYNAMES (SR9106): WORD_MAX 32
    assert_eq!(st.undo_depth(), UNDO_MAX);
}

// ---- STRIACROPFACE (LEDGER SR900): the crop words over the selection set and the crop badge (named tail block) ----
mod striacropface {
    use super::base;
    use timeline_core::editor::{CROP_STEP, EditorState};
    use timeline_core::view::{self, Order};
    use timeline_core::{Crop, EditError};

    /// STRIACROPFACE (SR900): on a one-clip set the words step / clear the selected clip, one undo step each; bare `crop`
    /// now clears (SR867 refused it); a step keeping no picture is refused by name and leaves the state.
    #[test]
    fn striacropface_words_on_one_clip() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        st.select(0, 1).unwrap();
        for w in ["crop-l+", "crop-t+", "crop-r+", "crop-b+"] {
            assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        }
        let s = CROP_STEP;
        assert_eq!((st.selected().map(|c| c.crop), st.undo_depth()), (Some(Crop { l: s, t: s, r: s, b: s }), 4));
        assert_eq!(st.verb("crop-t-"), Some(Ok(())));
        assert_eq!(st.selected().map(|c| c.crop), Some(Crop { l: s, t: 0, r: s, b: s }));
        assert_eq!(st.verb("crop"), Some(Ok(())));
        assert_eq!((st.selected().map(|c| c.crop), st.undo_depth()), (Some(Crop::NONE), 6));
        assert_eq!(st.timeline, tl, "cleared: the timeline as before");
        assert_eq!(st.verb("crop 500 0 490 0"), Some(Ok(())));
        assert_eq!(st.verb("crop-l+"), Some(Err(EditError::Crop)));
        assert_eq!((st.selected().map(|c| c.crop), st.undo_depth()), (Some(Crop { l: 500, t: 0, r: 490, b: 0 }), 7));
    }

    /// STRIACROPFACE (SR900): `crop l t r b` and the words act on every video clip of a multiselection as ONE commit.
    #[test]
    fn striacropface_set_wide_one_commit() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        let c = Crop { l: 100, t: 0, r: 100, b: 0 };
        assert_eq!(st.verb("crop 100 0 100 0"), Some(Ok(())));
        assert_eq!((st.timeline.tracks[0].clips[0].crop, st.timeline.tracks[0].clips[1].crop, st.undo_depth()), (c, c, 1));
        assert_eq!(st.verb("crop-l-"), Some(Ok(())));
        assert_eq!(st.timeline.tracks[0].clips[1].crop.l, 100 - CROP_STEP);
        assert_eq!(st.undo_depth(), 2);
        assert!(st.undo() && st.undo());
        assert_eq!(st.timeline, tl);
    }

    /// STRIACROPFACE (SR900): a cropped clip's body carries the badge (CROP_BADGE glyph in a FIELD box at its top right)
    /// and the canvas differs from the uncropped one only inside that box; a body under 16 px gets none.
    #[test]
    fn striacropface_badge_only_when_cropped() {
        let (tl, _, _) = base();
        let mut plain = EditorState::new(tl.clone());
        plain.zoom = 8;
        let mut cut = plain.clone();
        cut.timeline = tl.set_crop(0, 1, Crop { l: 100, t: 0, r: 0, b: 0 }).unwrap();
        let (w, h) = (320u32, 200u32);
        let a = view::paint(&plain, w, h, Order::Rgba, None, None);
        let b = view::paint(&cut, w, h, Order::Rgba, None, None);
        let l = view::Layout::of(w, h, &cut);
        let (x1, y0) = (l.x_of(20), l.row_y(0));
        let (bx, by) = (x1 - 11, y0 + 3);
        let px = |buf: &[u8], x: i64, y: i64| -> [u8; 4] {
            let o = (y as usize * w as usize + x as usize) * 4;
            buf[o..o + 4].try_into().unwrap()
        };
        assert_eq!(px(&b, bx + 2, by + 1), view::CROP_BADGE, "the glyph's first row");
        assert_eq!(px(&b, bx, by), view::FIELD, "the box");
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let inside = x >= bx && x < bx + 9 && y >= by && y < by + 9;
                if !inside {
                    assert_eq!(px(&a, x, y), px(&b, x, y), "({x}, {y}) outside the badge");
                }
            }
        }
        let mut narrow = cut.clone();
        narrow.zoom = 1;
        let mut narrow_plain = plain.clone();
        narrow_plain.zoom = 1;
        assert_eq!(view::paint(&narrow, w, h, Order::Rgba, None, None), view::paint(&narrow_plain, w, h, Order::Rgba, None, None), "10 px: no badge");
    }
}


// ---- STRIAPOSITIONSCALE (LEDGER SR879): the per-clip position / scale: geometry, the placement, the composite, the op, the words and the EDL line (named tail block) ----
mod striapositionscale {
    use super::base;
    use timeline_core::edl::{self, EdlError};
    use timeline_core::editor::EditorState;
    use timeline_core::schedule::Frac;
    use timeline_core::{Clip, Crop, EditError, SizePolicy, TransitionKind, Xform, crop_frame, place_frame, xform_frame};

    const Q: Xform = Xform { x: 500, y: 500, s: 500 };

    #[test]
    fn striapositionscale_rect_and_validity() {
        let r = Q.rect(8, 4);
        assert_eq!((r.x, r.y, r.w, r.h), (4, 2, 4, 2));
        let r = Xform::NONE.rect(7, 3);
        assert_eq!((r.x, r.y, r.w, r.h), (0, 0, 7, 3));
        let r = Xform { x: 999, y: 0, s: 1 }.rect(4, 2);
        assert_eq!((r.x, r.y, r.w, r.h), (3, 0, 1, 1), "at least one sample, inside the frame");
        assert!(Xform::PIP.ok() && Xform::NONE.ok() && Q.ok());
        assert!(!Xform { x: 600, y: 0, s: 500 }.ok());
        assert!(!Xform { x: 0, y: 501, s: 500 }.ok());
        assert!(!Xform { x: 0, y: 0, s: 0 }.ok());
        assert_eq!(Xform::default(), Xform::NONE);
        assert_eq!(Clip::new(timeline_core::SourceId(0), 0, 1, 0).xform, Xform::NONE);
    }

    #[test]
    fn striapositionscale_place_frame_into_a_rect() {
        let px: Vec<u32> = (0..8).collect(); // 4 x 2: 0 1 2 3 / 4 5 6 7
        let mut out = vec![99u32; 16]; // 4 x 4
        place_frame(&px, 4, 2, Crop::NONE, SizePolicy::Stretch, &mut out, 4, Xform { x: 500, y: 500, s: 500 }.rect(4, 4));
        assert_eq!(out, vec![99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 0, 2, 99, 99, 4, 6], "the frame scaled into the rect, the rest untouched");
        let mut whole = vec![7u32; 8];
        place_frame(&px, 4, 2, Crop { l: 500, t: 0, r: 0, b: 0 }, SizePolicy::Letterbox, &mut whole, 4, Xform::NONE.rect(4, 2));
        assert_eq!(whole, vec![7, 2, 3, 7, 7, 6, 7, 7], "the crop pass's placement: the rest left as it was");
        assert_eq!(crop_frame(&px, 4, 2, Crop { l: 500, t: 0, r: 0, b: 0 }, SizePolicy::Letterbox, 99), vec![99, 2, 3, 99, 99, 6, 7, 99], "crop_frame unchanged");
        let mut short = vec![1u32; 4];
        place_frame(&px, 4, 2, Crop::NONE, SizePolicy::Stretch, &mut short, 4, Xform::NONE.rect(4, 2));
        assert_eq!(short, vec![1; 4], "a destination past out places nothing");
    }

    #[test]
    fn striapositionscale_xform_frame_outside_is_the_lower_frame() {
        let (w, h) = (8usize, 4usize);
        let top: Vec<[u8; 4]> = (0..w * h).map(|i| [i as u8, 100, 200, 255]).collect();
        let under: Vec<[u8; 4]> = (0..w * h).map(|i| [10, i as u8, 20, 255]).collect();
        let r = Q.rect(w, h);
        let inside = |i: usize| (r.x..r.x + r.w).contains(&(i % w)) && (r.y..r.y + r.h).contains(&(i / w));
        let opaque = xform_frame(&top, &under, w, h, Crop::NONE, SizePolicy::Letterbox, Q, Frac { num: 100, den: 100 });
        let mut want = under.clone();
        place_frame(&top, w, h, Crop::NONE, SizePolicy::Letterbox, &mut want, w, r);
        assert_eq!(opaque, want, "opaque: the top placed straight into the rect");
        assert_eq!(opaque[2 * w + 4], top[0], "the rect's corner is the top's corner");
        let half = xform_frame(&top, &under, w, h, Crop::NONE, SizePolicy::Letterbox, Q, Frac { num: 50, den: 100 });
        for i in 0..w * h {
            if inside(i) {
                let mut px = under[i];
                timeline_core::vmix::mix_step(TransitionKind::Dissolve, Frac { num: 50, den: 100 }, &mut px, &opaque[i], 1, 1);
                assert_eq!(half[i], px, "inside {i}: THE mix over the lower pixel");
            } else {
                assert_eq!(half[i], under[i], "outside {i}: the lower frame byte for byte");
                assert_eq!(opaque[i], under[i]);
            }
        }
        assert_eq!(xform_frame(&top[..3], &under, w, h, Crop::NONE, SizePolicy::Letterbox, Q, Frac { num: 1, den: 1 }), under, "a short frame: the lower");
    }

    #[test]
    fn striapositionscale_set_xform_and_refusals() {
        let (tl, _, _) = base();
        let t2 = tl.set_xform(0, 1, Q).unwrap();
        assert_eq!((t2.tracks[0].clips[1].xform, t2.tracks[0].clips[0].xform), (Q, Xform::NONE));
        assert_eq!(tl.tracks[0].clips[1].xform, Xform::NONE, "pure");
        assert_eq!(tl.set_xform(0, 1, Xform { x: 600, y: 0, s: 500 }), Err(EditError::Xform));
        assert_eq!(tl.set_xform(0, 9, Q), Err(EditError::NoClip));
        assert_eq!(tl.set_xform(9, 0, Q), Err(EditError::NoTrack));
        assert_eq!(tl.set_xform(1, 0, Q), Err(EditError::Kind));
        assert_eq!(EditError::Xform.to_string(), "pip is x y and scale s in 1/1000 with x + s and y + s at most 1000");
        let s = t2.split(0, 15).unwrap();
        assert_eq!((s.tracks[0].clips[1].xform, s.tracks[0].clips[2].xform), (Q, Q), "both halves keep the placement");
        assert_eq!((t2.xform_at(0, 12), t2.xform_at(0, 3), t2.xform_at(7, 3)), (Q, Xform::NONE, Xform::NONE));
    }

    #[test]
    fn striapositionscale_words_one_undo_step_each() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("pip"), Some(Err(EditError::NothingUnder)));
        st.playhead = ph;
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("pip"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (1, Some(Xform::PIP)));
        assert_eq!(st.verb("pip"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same placement commits nothing");
        assert_eq!(st.verb("scale 100"), Some(Ok(())));
        assert_eq!(st.selected().map(|c| c.xform), Some(Xform { x: 725, y: 725, s: 100 }));
        assert_eq!(st.verb("pip 0 0"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (3, Some(Xform { x: 0, y: 0, s: 100 })));
        for bad in ["pip 1", "pip 1 2 3", "pip a 0", "pip -1 0", "pip 950 0", "scale", "scale 0", "scale 1001", "scale x", "pip on"] {
            assert_eq!(st.verb(bad), Some(Err(EditError::Xform)), "{bad}");
        }
        assert_eq!(st.undo_depth(), 3);
        assert_eq!(st.verb("pip off"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (4, Some(Xform::NONE)));
        for _ in 0..4 {
            assert!(st.undo());
        }
        assert_eq!(st.timeline, tl);
        st.select(1, 0).ok();
        assert_eq!(st.verb("pipx"), None, "not a pip word");
        assert_eq!(st.verb("scales 1"), None);
    }

    #[test]
    fn striapositionscale_edl_round_trip() {
        let (tl, _, _) = base();
        let plain = edl::write(&tl, "T").unwrap();
        assert!(!plain.contains("UNA XFORM"));
        let t2 = tl.set_crop(0, 1, Crop { l: 1, t: 2, r: 3, b: 4 }).unwrap().set_xform(0, 1, Xform { x: 10, y: 20, s: 300 }).unwrap();
        let text = edl::write(&t2, "T").unwrap();
        assert!(text.contains("\n* UNA CROP 1 2 3 4\n* UNA XFORM 10 20 300\n"), "{text}");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back.tracks[0].clips[1].xform, Xform { x: 10, y: 20, s: 300 });
        assert_eq!(edl::write(&back, "T").unwrap(), text);
        assert_eq!(edl::parse(&plain, 25).unwrap().tracks[0].clips[1].xform, Xform::NONE);
    }

    #[test]
    fn striapositionscale_edl_refusals() {
        const V: &str = "001  A        V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        const A: &str = "002  A        A     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        const BL: &str = "001  BL       V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
        let h = "FCM: NON-DROP FRAME\n";
        let ok = format!("{h}{V}* UNA XFORM 10 20 300\n");
        assert_eq!(edl::parse(&ok, 25).unwrap().tracks[0].clips[0].xform, Xform { x: 10, y: 20, s: 300 });
        for (text, line) in [
            (format!("{h}* UNA XFORM 1 2 3\n{V}"), 2),
            (format!("{h}{V}{A}* UNA XFORM 1 2 3\n"), 4),
            (format!("{h}{BL}* UNA XFORM 1 2 3\n"), 3),
            (format!("{h}{V}* UNA XFORM 1 2\n"), 3),
            (format!("{h}{V}* UNA XFORM 1 2 x\n"), 3),
            (format!("{h}{V}* UNA XFORM 600 0 500\n"), 3),
            (format!("{h}{V}* UNA XFORM 0 0 1000\n"), 3),
            (format!("{h}{V}* UNA XFORM 1 2 3\n* UNA XFORM 1 2 3\n"), 4),
        ] {
            assert_eq!(edl::parse(&text, 25).map(|_| ()), Err(EdlError::Syntax { line }), "{text}");
        }
    }
}

// ---- STRIAXFADECURVE (LEDGER SR904): the crossfade curve words and the audio refusal text (named tail block) ----

/// `xfade linear` puts a LINEAR record of the default length (12 ticks), the EDL carries no `* UNA XFADE EQUAL` and parses
/// back linear; `xfade equal` keeps the length and swaps the curve; `xfade 6 linear` replaces; bare `xfade` still takes it
/// off; each change one undo step.
#[test]
fn striaxfadecurve_curve_words_one_undo_step_each() {
    use timeline_core::{AudioXfade, Curve, edl};
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade linear"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::Linear }]);
    let text = edl::write(&st.timeline, "XC").unwrap();
    assert!(!text.contains("* UNA XFADE EQUAL"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().audio_xfades, st.timeline.audio_xfades);
    assert_eq!(st.verb("xfade equal"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::EqualPower }]);
    assert_eq!(st.verb("xfade 6 linear"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 6, curve: Curve::Linear }]);
    assert_eq!(st.verb("xfade linear"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades[0].dur, 6);
    assert_eq!(st.undo_depth(), 4);
    assert_eq!(st.verb("xfade"), Some(Ok(())));
    assert!(st.timeline.audio_xfades.is_empty());
    assert!(st.undo());
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 6, curve: Curve::Linear }]);
    println!("striaxfadecurve: linear 12 -> equal 12 -> linear 6 -> linear keeps 6 -> bare off; undo -> linear 6");
}

/// Each curve-word refusal by name; nothing committed.
#[test]
fn striaxfadecurve_curve_refusals_by_name() {
    let mut st = striaaudiocrossfade_state();
    let tl0 = st.timeline.clone();
    st.select(1, 1).unwrap();
    for (v, want) in [
        ("xfade sine", EditError::Transition),
        ("xfade 6 linear x", EditError::Transition),
        ("xfade x linear", EditError::Transition),
        ("xfade 0 linear", EditError::Transition),
        ("xfade 99 equal", EditError::Handle),
    ] {
        assert_eq!(st.verb(v), Some(Err(want)), "{v}");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "{v}");
    }
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("xfade linear"), Some(Err(EditError::Transition)));
    println!("striaxfadecurve: sine / third word / bad count / 0 -> Transition; 99 -> Handle; video clip -> Transition");
}

/// `xfade_refusal` words each audio refusal from the unchanged state; a non-xfade word or an unworded error is `None`.
#[test]
fn striaxfadecurve_refusal_text() {
    let mut st = striaaudiocrossfade_state();
    assert_eq!(st.xfade_refusal("xfade", EditError::NoClip), Some("no clip selected (select the incoming audio clip)"));
    st.select(0, 0).unwrap();
    assert_eq!(st.xfade_refusal("xfade", EditError::Transition), Some("the selected clip is not on an audio track"));
    st.select(1, 2).unwrap();
    assert_eq!(st.xfade_refusal("xfade linear", EditError::Transition), Some("no clip ends where the selected clip starts"));
    st.select(1, 1).unwrap();
    assert_eq!(st.xfade_refusal("xfade sine", EditError::Transition), Some("usage: xfade [<ticks>] [linear|equal], ticks at least 1"));
    assert_eq!(st.xfade_refusal("xfade 99", EditError::Handle), Some("the crossfade is longer than the incoming clip or the outgoing clip's handle"));
    assert_eq!(st.xfade_refusal("kind", EditError::Transition), None);
    assert_eq!(st.xfade_refusal("xfade", EditError::NoSource), None);
    println!("striaxfadecurve: five audio wordings; kind / NoSource -> None");
}

// ---- STRIALINKAUTO (LEDGER SR911): the V1 / A1 pairs of an opened file linked, and `unlink-all` (named tail block) ----

#[test]
fn strialinkauto_link_av_pairs_equal_clips() {
    let tl = striacliplink_base();
    let ln = tl.link_av();
    let groups = |t: &Timeline| t.tracks[0].clips.iter().chain(&t.tracks[1].clips).map(|c| c.group).collect::<Vec<_>>();
    assert_eq!(groups(&ln), vec![1, 2, 1, 2], "one fresh id per pair");
    assert_eq!(ln.mates(0, 0), vec![(0, 0), (1, 0)]);
    assert_eq!(ln.mates(1, 1), vec![(0, 1), (1, 1)]);
    assert_eq!(ln.set_group(&[(0, 0), (1, 0), (0, 1), (1, 1)], 0).unwrap(), tl, "only the group changed");
    // An audio clip of another length stays unlinked; so does its video clip.
    let mut odd = striacliplink_base();
    odd.tracks[1].clips[1].src_out = 28;
    assert_eq!(groups(&odd.link_av()), vec![1, 0, 1, 0]);
    // An already linked clip is left alone; the free pair takes the next id.
    let pre = striacliplink_linked().link_av();
    assert_eq!(groups(&pre), vec![1, 2, 1, 2]);
    assert_eq!(striacliplink_linked().set_group(&[(0, 1), (1, 1)], 2).unwrap(), pre);
    // A video-only timeline is unchanged.
    let (v, _, _) = base();
    let mut v = v;
    v.tracks.truncate(1);
    assert_eq!(v.link_av(), v);
}

#[test]
fn strialinkauto_unlink_all_word() {
    let tl = striacliplink_base();
    let ln = tl.link_av();
    let mut st = EditorState::new(ln.clone());
    assert_eq!(st.verb("unlink-all"), Some(Ok(())), "no selection needed");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 1), "every link parted, one commit");
    assert_eq!(st.verb("unlink-all"), Some(Ok(())), "nothing linked");
    assert_eq!(st.undo_depth(), 1, "nothing linked: no commit");
    assert!(st.undo());
    assert_eq!(st.timeline, ln, "one undo step restores both pairs");
}

#[test]
fn strialinkauto_unlink_all_keeps_selection() {
    let mut st = EditorState::new(striacliplink_base().link_av());
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1), (1, 1)], "the pair selects together");
    assert_eq!(st.verb("unlink-all"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1), (1, 1)]), "no clip moved: the selection stands");
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1)], "unlinked: the clip alone");
}

// ---- STRIAGAPSBLACK (LEDGER SR909): close-gaps removes a closed gap's black fades; a bare `gap` opens one second (named tail block) ----

/// V1: A[0,10)@0 to black (3) at 10, gap 10..20, from black (3) at 20 on B[0,10)@20, a 2-tick dissolve on the cut at 30 into
/// A[20,30)@30, gap 40..45, B[20,30)@45 to black (2) at 55 (trailing space). A1 untouched.
fn striagapsblack_base() -> Timeline {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 20), Clip::new(a, 20, 30, 30), Clip::new(b, 20, 30, 45)];
    k.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let k = k.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let k = k.add_transition_from_black(0, 20, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let k = k.add_transition(0, 30, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    k.add_transition_to_black(0, 55, timeline_core::TransitionKind::Dissolve, 2).unwrap()
}

/// Both black fades of the closed gap go (one value); the dissolve after it moves with its cut; the to-black on the last
/// clip's trailing space stays (trailing space is no gap); the document round-trips through the EDL.
#[test]
fn striagapsblack_close_gaps_removes_the_closed_gaps_black_fades() {
    let k = striagapsblack_base();
    let c = k.close_gaps(0).unwrap();
    let ats: Vec<i64> = c.tracks[0].clips.iter().map(|x| x.at).collect();
    assert_eq!(ats, vec![0, 10, 20, 30]);
    let xs: Vec<(i64, bool, bool)> = c.tracks[0].transitions.iter().map(|x| (x.at, x.from_black, x.to_black)).collect();
    assert_eq!(xs, vec![(20, false, false), (40, false, true)]);
    assert_eq!(c.tracks[1], k.tracks[1]);
    assert_eq!(c.validate(), Ok(()));
    let text = timeline_core::edl::write(&c, "GAPSBLACK").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    assert_eq!(timeline_core::edl::write(&back, "GAPSBLACK").unwrap(), text);
    println!("striagapsblack: V1 {:?} transitions {:?}", ats, xs);
}

/// `gap_count` counts what `close_gaps` closes (the leading gap included); none after the close; a bad track is 0.
#[test]
fn striagapsblack_gap_count() {
    let k = striagapsblack_base();
    assert_eq!(k.gap_count(0), 2);
    assert_eq!(k.close_gaps(0).unwrap().gap_count(0), 0);
    assert_eq!(k.gap_count(1), 0);
    assert_eq!(k.gap_count(9), 0);
    let (tl, _, _) = striagapclose_base();
    assert_eq!(tl.gap_count(0), 2);
}

/// A bare `gap` through THE verb dispatch opens one second (25 ticks at 25 fps) at the playhead: one commit, undo restores;
/// nothing selected is `NoClip`; `close-gaps` that drops black fades is one undo step and undo brings them back.
#[test]
fn striagapsblack_editor_bare_gap_is_one_second() {
    use timeline_core::editor::EditorState;
    let k = striagapsblack_base();
    let mut st = EditorState::new(k.clone());
    st.select(0, 1).unwrap();
    st.seek(20);
    assert_eq!(st.verb("gap"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.insert_gap(0, 20, 25).unwrap(), 1));
    assert!(st.undo());
    assert_eq!(st.verb("close-gaps"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.close_gaps(0).unwrap(), 1));
    assert!(st.undo());
    assert_eq!(st.timeline, k);
    st.deselect();
    assert_eq!(st.verb("gap"), Some(Err(EditError::NoClip)));
    assert_eq!(st.timeline, k);
}

// ---- STRIALINKTRIM (LEDGER SR910): linked trims, ripple trims and slips, all-or-nothing, and the chain mark (named tail block) ----
use timeline_core::view::{self, Drag, DragKind, Layout, Order, ROW_H};

/// `trim` (and the `]` word) on one member trims every mate by the same source delta; ONE undo step each.
#[test]
fn strialinktrim_trim_carries_the_mates() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.trim(Edge::Out, -2).unwrap();
    let one = tl.trim_out(0, 0, 8).unwrap().trim_out(1, 0, 8).unwrap();
    assert_eq!(st.timeline, one);
    assert_eq!(st.verb("]"), Some(Ok(())));
    let two = one.trim_in(0, 0, 1).unwrap().trim_in(1, 0, 1).unwrap();
    assert_eq!(st.timeline, two);
    assert_eq!((st.timeline.tracks[1].clips[0].src_in, st.timeline.tracks[1].clips[0].at), (1, 1), "the mate's in moved with its start");
    assert_eq!(st.undo_depth(), 2, "one step per trim");
    assert!(st.undo());
    assert_eq!(st.timeline, one);
    assert!(st.undo());
    assert_eq!(st.timeline, tl, "one undo restores both members");
}

/// `rtrim out -2` on one member ripple-trims every mate: each track's later clip follows.
#[test]
fn strialinktrim_ripple_trim_carries_the_mates() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("rtrim out -2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.ripple_trim_out(1, 0, 8).unwrap().ripple_trim_out(0, 0, 8).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[1].clips[1].at), (8, 8), "both tracks rippled");
    assert_eq!(st.undo_depth(), 1);
}

/// `slip 3` on one member slips every mate's source window by the same delta.
#[test]
fn strialinktrim_slip_carries_the_mates() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slip 3"), Some(Ok(())));
    assert_eq!(st.timeline, tl.slip(0, 0, 3).unwrap().slip(1, 0, 3).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].src_in, st.timeline.tracks[1].clips[0].src_in), (3, 3));
    assert_eq!(st.undo_depth(), 1);
}

/// A mate that cannot follow refuses the whole edit (nothing committed); an unlinked clip trims exactly as the trunk did.
#[test]
fn strialinktrim_refusal_is_all_or_nothing() {
    let mut tl = striacliplink_base();
    tl.tracks[1].clips[0] = Clip { src_in: 90, src_out: 100, ..tl.tracks[1].clips[0] };
    let tl = tl.set_group(&[(0, 0), (1, 0)], 1).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slip 5"), Some(Err(EditError::OutOfSource)), "the mate would leave its source");
    assert_eq!(st.verb("rtrim out 1"), Some(Err(EditError::OutOfSource)), "the mate's out would pass its source");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "nothing committed");
    let base = striacliplink_base();
    let mut st = EditorState::new(base.clone());
    st.select(0, 0).unwrap();
    st.trim(Edge::Out, -2).unwrap();
    assert_eq!(st.timeline, base.trim_out(0, 0, 8).unwrap(), "group 0: the trunk's single-clip trim");
    assert_eq!(st.timeline.tracks[1].clips[0].src_out, 10);
}

/// A drag on a member's out handle (no snap) previews and commits the linked trim: `Drag::finish` rides `trim`.
#[test]
fn strialinktrim_drag_trim_carries_the_mates() {
    let tl = striacliplink_linked();
    let want = tl.trim_out(0, 0, 8).unwrap().trim_out(1, 0, 8).unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    let l = Layout::of(400, 240, &st);
    let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
    let x = l.x_of(10) as f64 - 2.0;
    let mut d = Drag::begin_with(&mut st, l, x, y, false, true, false).unwrap();
    assert_eq!(d.kind, DragKind::TrimOut);
    d.update(&st, x - 2.0 * z, y);
    assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview shows both members trimmed");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
}

/// The chain mark: an unlinked timeline paints exactly as before (no mark); linked, the picture differs only inside
/// each linked body's mark box, whose top-left pixel is `LINK`.
#[test]
fn strialinktrim_chain_mark_paints_only_when_linked() {
    let (w, h) = (400u32, 240u32);
    let base = EditorState::new(striacliplink_base());
    let linked = EditorState::new(striacliplink_linked());
    let l = Layout::of(w, h, &base);
    let a = view::paint(&base, w, h, Order::Rgba, None, None);
    let b = view::paint(&linked, w, h, Order::Rgba, None, None);
    let boxes: Vec<(i64, i64)> = (0..2).map(|row| (l.x_of(10) - 12, l.row_y(row) + 4)).collect();
    let in_box = |x: i64, y: i64| boxes.iter().any(|&(bx, by)| x >= bx && x < bx + 8 && y >= by && y < by + 4);
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let i = ((y * w as i64 + x) * 4) as usize;
            if a[i..i + 4] != b[i..i + 4] {
                assert!(in_box(x, y), "a pixel outside the mark boxes changed at ({x}, {y})");
            }
        }
    }
    for &(bx, by) in &boxes {
        let i = ((by * w as i64 + bx) * 4) as usize;
        assert_eq!(b[i..i + 4], view::LINK, "the mark on each linked body");
        assert_ne!(a[i..i + 4], view::LINK, "no mark unlinked");
    }
}

// ---- STRIAUNDOHISTORYDRAG (LEDGER SR912): a drag's undo entry named by its kind (named tail block) ----

/// Every drag kind that commits names its undo entry with a `drag ` word within `WORD_MAX`; a marquee and a scrub commit
/// nothing and have no word.
#[test]
fn striaundohistorydrag_drag_kind_words() {
    use timeline_core::editor::WORD_MAX;
    use timeline_core::view::DragKind;
    let named = [
        (DragKind::TrimIn, "drag trim in"),
        (DragKind::TrimOut, "drag trim out"),
        (DragKind::TransitionIn, "drag transition in"),
        (DragKind::TransitionOut, "drag transition out"),
        (DragKind::Move, "drag move"),
        (DragKind::Slip, "drag slip"),
        (DragKind::Slide, "drag slide"),
    ];
    for (k, w) in named {
        assert_eq!(k.word(), Some(w), "{k:?}");
        assert!(w.len() <= WORD_MAX, "{w}");
    }
    assert_eq!(DragKind::Marquee.word(), None);
    assert_eq!(DragKind::Scrub.word(), None);
}

// ---- STRIATRACKORDERKEYS (LEDGER SR922): a reorder never re-times an implied audio fade; the track's name (named tail block) ----

/// V1, V2, A1, each A[0, 10)@0 + B[20, 30)@10 (the audio cut pairs with every video cut); V1's dissolve `d1`, V2's `d2`.
fn striatrackorderkeys_tl(d1: i64, d2: i64) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    for kind in [Kind::Video, Kind::Video, Kind::Audio] {
        let t = tl.add_track(kind);
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    }
    tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, d1).unwrap();
    tl = tl.add_transition(1, 10, timeline_core::TransitionKind::Dissolve, d2).unwrap();
    tl.validate().unwrap();
    tl
}

/// Rule: the implied crossfade takes the TOPMOST video track's transition, so swapping two video tracks whose transitions on
/// the paired cut differ is refused by name (`EditError::Crossfade`), both ways; equal transitions swap.
#[test]
fn striatrackorderkeys_swap_that_retimes_a_crossfade_is_refused() {
    let tl = striatrackorderkeys_tl(2, 4);
    assert_eq!(tl.audio_crossfade(2, 1).map(|x| x.dur), Some(4)); // STRIAXFADEPAIRTOP (SR9977): V2 (the top) pairs, not V1
    let before = tl.clone();
    assert_eq!(tl.swap_track(1, true), Err(EditError::Crossfade));
    assert_eq!(tl.swap_track(0, false), Err(EditError::Crossfade));
    assert_eq!(tl, before);
    let same = striatrackorderkeys_tl(3, 3);
    let up = same.swap_track(1, true).unwrap();
    assert_eq!(up.audio_crossfade(2, 1), same.audio_crossfade(2, 1));
}

/// Rule: an audio swap never trips the guard (the clips and their explicit crossfade travel with the track).
#[test]
fn striatrackorderkeys_audio_swap_is_allowed() {
    let mut tl = striatrackorderkeys_tl(2, 4);
    let a2 = tl.add_track(Kind::Audio);
    tl.tracks[a2].clips = tl.tracks[2].clips.clone();
    tl = tl.add_audio_xfade(a2, 10, 5, timeline_core::Curve::EqualPower).unwrap();
    let up = tl.swap_track(a2, true).unwrap();
    assert_eq!(up.crossfade_at(2, 1), tl.crossfade_at(a2, 1));
    assert_eq!(up.crossfade_at(a2, 1), tl.crossfade_at(2, 1));
}

/// `track_name`: the kind letter and the number within the kind; `None` past the last track.
#[test]
fn striatrackorderkeys_track_name() {
    let tl = striatrackreorder_tl(&[Kind::Video, Kind::Audio, Kind::Video, Kind::Audio]);
    let names: Vec<Option<String>> = (0..5).map(|t| tl.track_name(t)).collect();
    assert_eq!(names, vec![Some("V1".into()), Some("A1".into()), Some("V2".into()), Some("A2".into()), None]);
}


// ---- STRIAXFADECURVEBUTTON (LEDGER SR925): the crossfade curve cycle word and the xfade reading (named tail block) ----

/// `xfade-curve` swaps the head cut's crossfade curve at the same length: equal 12 -> linear 12 -> equal 12, one undo step
/// each; undo takes the swap back.
#[test]
fn striaxfadecurvebutton_cycle_one_undo_step_each() {
    use timeline_core::{AudioXfade, Curve};
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::EqualPower }]);
    assert_eq!(st.verb("xfade-curve"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::Linear }]);
    assert_eq!(st.verb("xfade-curve"), Some(Ok(())));
    assert_eq!(st.timeline.audio_xfades, vec![AudioXfade { track: 1, at: 20, dur: 12, curve: Curve::EqualPower }]);
    assert_eq!(st.undo_depth(), 3);
    assert!(st.undo());
    assert_eq!(st.timeline.audio_xfades[0].curve, Curve::Linear);
    println!("striaxfadecurvebutton: equal 12 -> linear 12 -> equal 12 (3 undo steps); undo -> linear");
}

/// Refusals commit nothing: no selection `NoClip`, a plain cut with no crossfade / a video clip / no butting clip
/// `Transition`; each worded (the new no-crossfade text, else SR904's).
#[test]
fn striaxfadecurvebutton_cycle_refusals_and_text() {
    let mut st = striaaudiocrossfade_state();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("xfade-curve"), Some(Err(EditError::NoClip)));
    assert_eq!(st.xfade_curve_refusal("xfade-curve", EditError::NoClip), Some("no clip selected (select the incoming audio clip)"));
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade-curve"), Some(Err(EditError::Transition)));
    assert_eq!(st.xfade_curve_refusal("xfade-curve", EditError::Transition), Some("no crossfade on the selected clip's head cut (xfade puts one)"));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("xfade-curve"), Some(Err(EditError::Transition)));
    assert_eq!(st.xfade_curve_refusal("xfade-curve", EditError::Transition), Some("the selected clip is not on an audio track"));
    st.select(1, 2).unwrap();
    assert_eq!(st.verb("xfade-curve"), Some(Err(EditError::Transition)));
    assert_eq!(st.xfade_curve_refusal("xfade-curve", EditError::Transition), Some("no clip ends where the selected clip starts"));
    assert_eq!(st.xfade_curve_refusal("xfade", EditError::Transition), None);
    assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0));
    println!("striaxfadecurvebutton: no selection / no crossfade / video clip / no butting clip refused in words");
}

/// `xfade_reading`: the head cut's explicit record as `<ticks> <curve>`, `off` without one; any other word `None`.
#[test]
fn striaxfadecurvebutton_reading() {
    let mut st = striaaudiocrossfade_state();
    assert_eq!(st.xfade_reading("xfade"), None);
    st.select(1, 1).unwrap();
    assert_eq!(st.xfade_reading("xfade").as_deref(), Some("off"));
    assert_eq!(st.verb("xfade 10"), Some(Ok(())));
    assert_eq!(st.xfade_reading("xfade 10").as_deref(), Some("10 equal"));
    assert_eq!(st.verb("xfade-curve"), Some(Ok(())));
    assert_eq!(st.xfade_reading("xfade-curve").as_deref(), Some("10 linear"));
    assert_eq!(st.xfade_reading("kind"), None);
    println!("striaxfadecurvebutton: off -> 10 equal -> 10 linear; kind -> None");
}

// ---- STRIALINKSLIDE (LEDGER SR927): a linked slide, all-or-nothing, and the linked drags' snap (named tail block) ----

/// `slide 2` on one member slides every mate by the same timeline delta (each track's butted next clip follows); ONE
/// undo step restores both tracks.
#[test]
fn strialinkslide_slide_carries_the_mates() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slide 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.slide(0, 0, 2).unwrap().slide(1, 0, 2).unwrap());
    for k in 0..2 {
        let (c, n) = (st.timeline.tracks[k].clips[0], st.timeline.tracks[k].clips[1]);
        assert_eq!((c.at, n.at, n.src_in), (2, 12, 22), "track {k} slid");
    }
    assert_eq!(st.undo_depth(), 1, "one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, tl, "one undo restores both members");
}

/// A mate whose neighbour cannot follow refuses the whole slide (nothing committed); an unlinked clip slides exactly as
/// the trunk did.
#[test]
fn strialinkslide_refusal_is_all_or_nothing() {
    let mut tl = striacliplink_base();
    tl.tracks[1].clips[0] = Clip { src_in: 90, src_out: 100, ..tl.tracks[1].clips[0] };
    let base = tl.clone();
    let tl = tl.set_group(&[(0, 1), (1, 1)], 1).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("slide 1"), Some(Err(EditError::OutOfSource)), "A1's butted first clip would pass its source");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "nothing committed");
    let mut st = EditorState::new(base.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("slide 2"), Some(Ok(())));
    assert_eq!(st.timeline, base.slide(0, 1, 2).unwrap(), "group 0: the trunk's single-clip slide");
    assert_eq!(st.timeline.tracks[1].clips, base.tracks[1].clips, "A1 untouched");
}

/// A slide drag (the slip modifier on the out handle) previews and commits the linked slide through `slide_selected`.
#[test]
fn strialinkslide_drag_slide_carries_the_mates() {
    let tl = striacliplink_linked();
    let want = tl.slide(0, 0, 2).unwrap().slide(1, 0, 2).unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    let l = Layout::of(400, 240, &st);
    let (z, y) = (l.zoom as f64, l.row_y(0) as f64 + ROW_H as f64 / 2.0);
    let x = l.x_of(10) as f64 - 2.0;
    let mut d = Drag::begin_with(&mut st, l, x, y, false, true, true).unwrap();
    assert_eq!(d.kind, DragKind::Slide);
    d.update(&st, x + 2.0 * z, y);
    assert_eq!(d.shown(&st).map(|s| s.timeline), Some(want.clone()), "the preview shows both members slid");
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((&st.timeline, st.undo_depth()), (&want, 1));
}

/// NLE-LINK-SNAP: a linked pair's slide and trim-in drags of 5 px (one tick, inside `SNAP_PX`) keep their delta: the
/// mate's still edges are no snap target. The same drags on the unlinked base snap back to A1's edge (delta 0).
#[test]
fn strialinkslide_linked_drag_does_not_snap_to_its_mates() {
    // STRIAREPAIRTIMELINE (seat ruling): the fixture shifted K ticks right so no moving edge sits on SR836's fixed tick-0
    // target (a45b7c364); every tick below is the original one + K, every assertion as written.
    const K: i64 = 20;
    let shifted = |mut tl: Timeline, k: i64| {
        for tr in &mut tl.tracks {
            for c in &mut tr.clips {
                c.at += k;
            }
        }
        tl.validate().unwrap();
        tl
    };
    let drag = |tl: Timeline, slip: bool, edge: i64, off: f64, k: i64| {
        let mut st = EditorState::new(shifted(tl, k));
        st.select(0, 0).unwrap();
        st.seek(20 + k);
        let l = Layout::of(400, 240, &st);
        let y = l.row_y(0) as f64 + ROW_H as f64 / 2.0;
        let x = l.x_of(edge + k) as f64 + off;
        let mut d = Drag::begin_with(&mut st, l, x, y, false, false, slip).unwrap();
        d.update(&st, x + 5.0, y);
        (d.kind, d.delta, d.guide, d, st)
    };
    let (k, delta, guide, d, mut st) = drag(striacliplink_linked(), true, 10, -1.0, K);
    assert_eq!((k, delta, guide), (DragKind::Slide, 1, None), "the linked slide keeps its tick");
    assert_eq!(d.finish(&mut st), Ok(()));
    let tl = shifted(striacliplink_linked(), K);
    assert_eq!(st.timeline, tl.slide(0, 0, 1).unwrap().slide(1, 0, 1).unwrap());
    let (k, delta, guide, ..) = drag(striacliplink_base(), true, 10, -1.0, K);
    assert_eq!((k, delta, guide), (DragKind::Slide, 0, Some(K)), "unlinked: A1's in edge is a target (the first moving edge wins the tie)");
    let (k, delta, guide, ..) = drag(striacliplink_linked(), false, 0, 3.0, K);
    assert_eq!((k, delta, guide), (DragKind::TrimIn, 1, None), "the linked trim keeps its tick");
    let (k, delta, guide, ..) = drag(striacliplink_base(), false, 0, 3.0, K);
    assert_eq!((k, delta, guide), (DragKind::TrimIn, 0, Some(K)), "unlinked: A1's in edge is a target");
    // SR836 holds for linked drags: unshifted, the linked clip's in edge sits on tick 0 and the drag snaps there.
    let (k, delta, guide, ..) = drag(striacliplink_linked(), true, 10, -1.0, 0);
    assert_eq!((k, delta, guide), (DragKind::Slide, 0, Some(0)), "a linked drag still snaps to tick 0");
}

// ---- STRIALINKAUTOFUZZ (LEDGER SR928): link_av's near pass and the `link-av` word (named tail block) ----

/// V1 / A1 of one source `S` (100 ticks) holding the given clips (src_in, src_out, at).
fn strialinkautofuzz_tl(v: &[(i64, i64, i64)], a: &[(i64, i64, i64)]) -> Timeline {
    let mut tl = Timeline::new(25);
    let s = tl.add_source("S", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = v.iter().map(|&(i, o, at)| Clip::new(s, i, o, at)).collect();
    tl.tracks[1].clips = a.iter().map(|&(i, o, at)| Clip::new(s, i, o, at)).collect();
    tl.validate().unwrap();
    tl
}

fn strialinkautofuzz_groups(t: &Timeline) -> Vec<Vec<u32>> {
    t.tracks.iter().map(|tr| tr.clips.iter().map(|c| c.group).collect()).collect()
}

#[test]
fn strialinkautofuzz_near_pairs_link() {
    let (_, a, b) = base();
    // A1's second clip one tick later and one tick shorter than V1's: a rounding twin, linked with its own id.
    let mut tl = striacliplink_base();
    tl.tracks[1].clips[1] = Clip::new(b, 20, 29, 11);
    tl.validate().unwrap();
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1, 2], vec![1, 2]], "exact pair 1, near pair 2");
    assert_eq!(tl.link_av().mates(0, 1), vec![(0, 1), (1, 1)]);
    // Two ticks shorter: not a twin.
    tl.tracks[1].clips[1] = Clip::new(b, 20, 28, 11);
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1, 0], vec![1, 0]]);
    // Another source within one tick: not a twin either.
    tl.tracks[1].clips[1] = Clip::new(a, 20, 29, 11);
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1, 0], vec![1, 0]]);
}

#[test]
fn strialinkautofuzz_ambiguous_left_unlinked() {
    // A length-2 video clip over two length-1 audio clips at its tick and the next: both near, neither exact.
    let tl = strialinkautofuzz_tl(&[(0, 2, 0)], &[(0, 1, 0), (1, 2, 1)]);
    assert_eq!(tl.link_av(), tl, "two audio candidates: nothing linked");
    // Two video clips near one audio clip.
    let tl = strialinkautofuzz_tl(&[(0, 1, 0), (1, 2, 1)], &[(0, 2, 0)]);
    assert_eq!(tl.link_av(), tl, "two video candidates: nothing linked");
}

#[test]
fn strialinkautofuzz_exact_wins_over_near() {
    let tl = strialinkautofuzz_tl(&[(0, 1, 0)], &[(0, 1, 0), (1, 2, 1)]);
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1], vec![1, 0]], "the exact pair links; the near one stays free");
}

#[test]
fn strialinkautofuzz_link_av_word() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1)], "unlinked: the clip alone");
    assert_eq!(st.verb("link-av"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.link_av(), 1), "both pairs linked, one commit");
    assert_eq!(st.set, vec![(0, 1), (1, 1)], "the selected clip brings its new mate");
    assert_eq!(st.verb("link-av"), Some(Ok(())), "nothing new to link");
    assert_eq!(st.undo_depth(), 1, "nothing new linked: no commit");
    assert!(st.undo());
    assert_eq!(st.timeline, tl, "one undo step parts both pairs");
}

// ---- STRIAGAPSALLTRACKS (LEDGER SR929): close-gaps on every track, all-or-nothing (named tail block) ----

/// SR857's base: V1 A@5|B@15|A@30 with a dissolve at 15, A1 A@0|B@20|A@30 with an explicit xfade at 30. Closing every track is
/// the per-track close chained; every gap goes; A1's cut at 10 now pairs with V1's moved dissolve (a GAINED derived crossfade,
/// its handle fits) and the explicit xfade moves with its own track to 20.
#[test]
fn striagapsalltracks_closes_every_track() {
    let (tl, _, _) = striagapclose_base();
    let c = tl.close_gaps_all().unwrap();
    assert_eq!(c, tl.close_gaps(0).unwrap().close_gaps(1).unwrap());
    assert_eq!((c.gap_count(0), c.gap_count(1), c.gap_count_all(), tl.gap_count_all()), (0, 0, 0, tl.gap_count(0) + tl.gap_count(1)));
    assert_eq!(c.audio_crossfade(1, 1).map(|x| (x.at, x.dur)), Some((10, 3)));
    assert_eq!(c.audio_xfades[0].at, 20);
    assert_eq!(c.validate(), Ok(()));
    assert_eq!(c.close_gaps_all().unwrap(), c);
}

/// A track that refuses refuses the whole word, named by its index: A1's B closing onto A[90,100) pairs with V1's dissolve at
/// 10, and A's handle is 0 (`Handle`).
#[test]
fn striagapsalltracks_refuses_the_whole_word_by_track() {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    k.tracks[1].clips = vec![Clip::new(a, 90, 100, 0), Clip::new(b, 0, 10, 15)];
    let k = k.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(k.close_gaps_all(), Err((1, EditError::Handle)));
}

/// A derived crossfade LOST by closing tracks differently is refused by name: V1 A@5|B@15 dissolve at 15 pairs with A1's cut
/// at 15 (A[0,15)@0|B@15, no gap); V1's close moves the dissolve to 10 and A1's cut stays at 15 (`Transition`, track 1).
#[test]
fn striagapsalltracks_refuses_a_lost_pairing() {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 0, 10, 15)];
    k.tracks[1].clips = vec![Clip::new(a, 0, 15, 0), Clip::new(b, 0, 10, 15)];
    let k = k.add_transition(0, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert!(k.audio_crossfade(1, 1).is_some());
    assert!(k.close_gaps(0).is_ok());
    assert_eq!(k.close_gaps_all(), Err((1, EditError::Transition)));
}

/// `close-gaps all` through THE verb dispatch: no selection needed, one commit, a second is an equal value (nothing), undo
/// restores; a refusal commits nothing; a third word is not this verb.
#[test]
fn striagapsalltracks_editor_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = striagapclose_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("close-gaps all"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.close_gaps_all().unwrap(), 1));
    assert_eq!(st.verb("close-gaps all"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("close-gaps all x"), None);
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    k.tracks[1].clips = vec![Clip::new(a, 90, 100, 0), Clip::new(b, 0, 10, 15)];
    let k = k.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let mut st = EditorState::new(k.clone());
    assert_eq!(st.verb("close-gaps all"), Some(Err(EditError::Handle)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k, 0));
}

// ---- STRIAXFORMPRESETS (LEDGER SR938): the placement's corner presets and centre-kept scale steps (named tail block) ----
mod striaxformpresets {
    use super::base;
    use timeline_core::editor::EditorState;
    use timeline_core::{EditError, Xform};

    #[test]
    fn striaxformpresets_corners_and_steps() {
        assert_eq!(Xform::corner("tl"), Some(Xform { x: 25, y: 25, s: 250 }));
        assert_eq!(Xform::corner("tr"), Some(Xform { x: 725, y: 25, s: 250 }));
        assert_eq!(Xform::corner("bl"), Some(Xform { x: 25, y: 725, s: 250 }));
        assert_eq!(Xform::corner("br"), Some(Xform::PIP));
        assert_eq!(Xform::corner("off"), None);
        assert!(["tl", "tr", "bl", "br"].iter().all(|c| Xform::corner(c).is_some_and(Xform::ok)));
        let d = Xform::SCALE_STEP as i32;
        assert_eq!(Xform::PIP.stepped(d), Some(Xform { x: 700, y: 700, s: 300 }));
        assert_eq!(Xform::PIP.stepped(-d), Some(Xform { x: 750, y: 750, s: 200 }));
        assert_eq!(Xform::NONE.stepped(-d), Some(Xform { x: 25, y: 25, s: 950 }));
        assert_eq!(Xform::NONE.stepped(d), None, "past the whole frame");
        assert_eq!(Xform { x: 0, y: 0, s: 500 }.stepped(d), None, "off the left / top edge");
        assert_eq!(Xform { x: 500, y: 500, s: 500 }.stepped(d), None, "off the right / bottom edge");
        assert_eq!(Xform { x: 10, y: 10, s: 50 }.stepped(-d), None, "the rect would vanish");
        assert_eq!(Xform { x: 10, y: 10, s: 51 }.stepped(-d), Some(Xform { x: 35, y: 35, s: 1 }));
    }

    #[test]
    fn striaxformpresets_words_one_undo_step_each() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("pip tl"), Some(Err(EditError::NoClip)));
        assert_eq!(st.verb("scale+"), Some(Err(EditError::NothingUnder))); // NOSEL-VERBS-ALL NV3 (SR1391): was Some(Err(EditError::NoClip))
        st.playhead = ph;
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("pip tr"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (1, Some(Xform { x: 725, y: 25, s: 250 })));
        assert_eq!(st.verb("pip tr"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 1, "the same placement commits nothing");
        assert_eq!(st.verb("scale+"), Some(Ok(())));
        assert_eq!(st.verb("scale-"), Some(Ok(())));
        assert_eq!(st.verb("scale-"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (4, Some(Xform { x: 750, y: 50, s: 200 })));
        assert_eq!(st.verb("pip off"), Some(Ok(())));
        assert_eq!(st.verb("scale+"), Some(Err(EditError::Xform)));
        assert_eq!(st.undo_depth(), 5, "a refused step commits nothing");
        assert_eq!(st.verb("pip on"), Some(Err(EditError::Xform)), "SR879's arms still refuse an unknown word");
        assert_eq!(st.verb("scale+ 1"), None, "not a step word");
        for _ in 0..5 {
            assert!(st.undo());
        }
        assert_eq!(st.timeline, tl);
        st.timeline.tracks[1].clips = tl.tracks[0].clips.clone();
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("pip bl"), Some(Err(EditError::Kind)));
        assert_eq!(st.verb("scale-"), Some(Err(EditError::Kind)));
    }
}

// ---- STRIANUDGEMORE (LEDGER SR944): `nudge_words` is the one parser of the free count (named tail block) ----

/// The faces and the witness call `editor::nudge_words` for `nudge <d>` instead of re-parsing it: a signed nonzero count
/// is taken, any other shape is not the verb.
#[test]
fn strianudgemore_nudge_words_is_the_one_parser() {
    use timeline_core::editor::nudge_words;
    assert_eq!(nudge_words("nudge -5"), Some(-5));
    assert_eq!(nudge_words("nudge 10"), Some(10));
    for v in ["nudge 0", "nudge+", "nudge-10", "nudge 1 2", "nudge x", "nudge", "slip 3"] {
        assert_eq!(nudge_words(v), None, "{v}");
    }
    println!("strianudgemore: nudge_words takes `nudge <d>` only");
}

// ---- STRIAOPACITYMORE (LEDGER SR958): each clip of a set from its own opacity; the label names its percent (named tail block) ----

/// A set at 50 % / 100 %: `opacity-` steps each from its own value (40 / 90) as ONE undo step; `opacity+` twice reads
/// 60 / 100 then 70 / 100 (the opaque one clamps); undo restores; a set all opaque commits nothing on `opacity+`.
#[test]
fn striaopacitymore_mixed_set_steps_each_from_its_own() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_opacity(&[(0, 0)], 50).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select_all();
    let both = |st: &EditorState| (st.timeline.tracks[0].clips[0].opacity, st.timeline.tracks[0].clips[1].opacity);
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!((both(&st), st.undo_depth()), ((40, 90), 1));
    assert_eq!(st.verb("opacity+"), Some(Ok(())));
    assert_eq!((both(&st), st.undo_depth()), ((50, 100), 2));
    assert_eq!(st.verb("opacity+"), Some(Ok(())));
    assert_eq!((both(&st), st.undo_depth()), ((60, 100), 3));
    assert_eq!(st.verb("opacity+"), Some(Ok(())));
    assert_eq!(both(&st), (70, 100));
    assert!(st.undo());
    assert_eq!(both(&st), (60, 100));
    let mut op = EditorState::new(tl.set_opacity(&[(0, 0)], timeline_core::OPAQUE).unwrap());
    op.select_all();
    assert_eq!(op.verb("opacity+"), Some(Ok(())));
    assert_eq!((both(&op), op.undo_depth()), ((100, 100), 0), "all opaque: nothing commits");
    let mut none = EditorState::new(tl);
    assert_eq!(none.step_opacity_each(-10), Err(EditError::NoClip));
    println!("striaopacitymore: mixed set 50/100 -> 40/90 (1 undo), +3 -> 70/100");
}

/// The clip label: an opaque clip reads its reel (`A`), at 50 % `A 50%`, set back to opaque `A` again.
#[test]
fn striaopacitymore_label_names_the_percent() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Canvas, Order, Text, opacity_label};
    struct Rec(Vec<String>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(String::from(s));
        }
    }
    let (tl, _, _) = base();
    let first = |tl: &Timeline| {
        let mut rec = Rec(Vec::new());
        view::paint(&EditorState::new(tl.clone()), 320, 160, Order::Rgba, Some(&mut rec as &mut dyn Text), None);
        rec.0.into_iter().find(|s| s.starts_with('A')).expect("the A clip's label")
    };
    let half = tl.set_opacity(&[(0, 0)], 50).unwrap();
    let got = [first(&tl), first(&half), first(&half.set_opacity(&[(0, 0)], timeline_core::OPAQUE).unwrap())];
    assert_eq!(got, ["A", "A 50%", "A"]);
    assert_eq!(opacity_label(String::from("A"), 0), "A 0%");
    assert_eq!(opacity_label(String::from("A"), timeline_core::OPAQUE), "A");
    println!("striaopacitymore: labels {got:?}");
}
// ---- STRIATRACKSMORE (LEDGER SR955): undo / redo of a track add or remove remap the selection (named tail block) ----
mod striatracksmore {
    use timeline_core::editor::{EditorState, TrackMap, UNDO_MAX};
    use timeline_core::{Clip, Kind, Timeline};

    /// V1 A[0,20)@0 B[0,20)@20; A1 the same; A2 A[0,10)@0 (A2's clip differs from A1's first).
    fn three() -> Timeline {
        let mut tl = Timeline::new(25);
        let (a, b) = (tl.add_source("A", 100), tl.add_source("B", 100));
        let (v1, a1, a2) = (tl.add_track(Kind::Video), tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
        tl.tracks[v1].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        tl.tracks[a1].clips = tl.tracks[v1].clips.clone();
        tl.tracks[a2].clips = vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    /// The map's forward and inverse take each other back; a removed track has no forward, an inserted one no inverse.
    #[test]
    fn striatracksmore_track_map_fwd_inv() {
        for m in [TrackMap::Insert(1), TrackMap::Remove(1), TrackMap::Swap(0, 2)] {
            for t in 0..4 {
                if let Some(f) = m.fwd(t) {
                    assert_eq!(m.inv(f), Some(t), "{m:?} {t}");
                }
            }
        }
        assert_eq!((TrackMap::Remove(1).fwd(1), TrackMap::Insert(1).inv(1)), (None, None));
        assert_eq!((TrackMap::Insert(1).fwd(0), TrackMap::Insert(1).fwd(1), TrackMap::Remove(1).inv(1)), (Some(0), Some(2), Some(2)));
        assert_eq!((TrackMap::Swap(0, 2).fwd(0), TrackMap::Swap(0, 2).inv(1)), (Some(2), Some(1)));
    }

    /// `track- V` then undo: the A2 selection is back on A2's own clip (it read A1's before: `settle` only bounds-checks);
    /// redo moves it down again; `track+ video` then undo / redo the same; a plain edit after an undo clears the redo side.
    #[test]
    fn striatracksmore_undo_redo_remap_selection() {
        let tl = three();
        let a2 = tl.tracks[2].clips[0];
        let mut st = EditorState::new(tl.clone());
        st.select(2, 0).unwrap();
        assert_eq!(st.verb("track- V"), Some(Ok(())));
        assert_eq!((st.selection, st.selected()), (Some((1, 0)), Some(a2)));
        assert!(st.undo());
        assert_eq!((st.timeline.clone(), st.selection, st.set.clone(), st.selected()), (tl.clone(), Some((2, 0)), vec![(2, 0)], Some(a2)));
        assert!(st.redo());
        assert_eq!((st.timeline.clone(), st.selection, st.selected()), (tl.remove_track(0).unwrap(), Some((1, 0)), Some(a2)));
        assert!(st.undo());
        assert_eq!(st.verb("track+ video"), Some(Ok(())));
        assert_eq!((st.selection, st.selected()), (Some((3, 0)), Some(a2)));
        assert!(st.undo());
        assert_eq!((st.timeline.clone(), st.selection, st.selected()), (tl.clone(), Some((2, 0)), Some(a2)));
        assert!(st.redo());
        assert_eq!((st.selection, st.selected()), (Some((3, 0)), Some(a2)));
        assert!(st.undo());
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("delete"), Some(Ok(())));
        assert!(!st.redo(), "a commit clears the redo side");
        assert!(st.undo());
        assert_eq!(st.timeline, tl);
    }

    /// Past UNDO_MAX the maps trim with the timelines: 300 alternating `track+ video` / `track- V2`, then every kept undo
    /// leaves the selection on A2's clip (a map off by one entry would land it elsewhere).
    #[test]
    fn striatracksmore_maps_stay_in_lock_step_past_undo_max() {
        let tl = three();
        let a2 = tl.tracks[2].clips[0];
        let mut st = EditorState::new(tl.clone());
        for i in 0..300 {
            assert_eq!(st.verb(if i % 2 == 0 { "track+ video" } else { "track- V2" }), Some(Ok(())), "{i}");
        }
        assert_eq!((st.undo_depth(), st.timeline.clone()), (UNDO_MAX, tl.clone()));
        st.select(2, 0).unwrap();
        let mut n = 0;
        while st.undo() {
            n += 1;
            assert_eq!(st.selected(), Some(a2), "undo {n}");
        }
        assert_eq!((n, st.selection), (UNDO_MAX, Some((2, 0))));
        while st.redo() {
            assert_eq!(st.selected(), Some(a2));
        }
        assert_eq!(st.timeline, tl);
    }
}
// ---- STRIARIPPLEMORE (LEDGER SR953): the ripple across every track (named tail block) ----

/// `base()` with A1 holding V1's twins (A[0,10)@0 B[20,30)@10) and a 4-tick dissolve on V1's cut at 10, so A1's cut at
/// 10 carries the derived crossfade.
fn striaripplemore_linked() -> Timeline {
    let (mut tl, _, _) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    assert!(tl.audio_crossfade(1, 1).is_some_and(|x| x.at == 10));
    tl
}

#[test]
fn striaripplemore_the_twin_follows_and_the_derived_crossfade_stays_paired() {
    let (_, a, b) = base();
    let tl = striaripplemore_linked();
    let r = tl.ripple_all_out(0, 0, 7).unwrap();
    let want = vec![Clip::new(a, 0, 7, 0), Clip::new(b, 20, 30, 7)];
    assert_eq!((&r.tracks[0].clips, &r.tracks[1].clips), (&want, &want), "V1 and its A1 twin ripple together");
    assert_eq!(r.tracks[0].transitions.iter().map(|x| (x.at, x.dur)).collect::<Vec<_>>(), vec![(7, 4)]);
    assert_eq!(r.audio_crossfade(1, 1).map(|x| x.at), Some(7), "the derived crossfade is still paired");
    let one = tl.ripple_trim_out(0, 0, 7).unwrap();
    assert_eq!(one.audio_crossfade(1, 1), None, "the one-track ripple un-pairs it");
    let back = r.ripple_all_out(0, 0, 10).unwrap();
    assert_eq!(back, tl, "the ripple back is the original timeline");
}

#[test]
fn striaripplemore_a_twin_less_track_shifts_its_later_clips() {
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(b, 0, 5, 0), Clip::new(a, 50, 55, 22)];
    tl.validate().unwrap();
    let r = tl.ripple_all_out(0, 0, 7).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 0, 7, 0), Clip::new(b, 20, 30, 7)]);
    assert_eq!(r.tracks[1].clips, vec![Clip::new(b, 0, 5, 0), Clip::new(a, 50, 55, 19)], "the clip before the edge stays");
    let g = tl.ripple_all_in(0, 1, 18).unwrap();
    assert_eq!(g.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 18, 30, 10)]);
    assert_eq!(g.tracks[1].clips, vec![Clip::new(b, 0, 5, 0), Clip::new(a, 50, 55, 24)], "a lengthening ripple pushes later");
}

#[test]
fn striaripplemore_a_straddler_is_refused_by_name() {
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 50, 60, 5)];
    tl.validate().unwrap();
    let before = tl.clone();
    assert_eq!(tl.ripple_all_out(0, 0, 7), Err(EditError::Overlap));
    assert_eq!(tl.ripple_all_out(0, 0, 12), Err(EditError::Overlap));
    assert_eq!(tl.ripple_all_out(0, 2, 7), Err(EditError::NoClip));
    assert_eq!(tl.ripple_all_out(9, 0, 7), Err(EditError::NoTrack));
    assert_eq!(tl, before);
}

#[test]
fn striaripplemore_the_editor_word_is_one_undo_step() {
    let (_, a, b) = base();
    let tl = striaripplemore_linked();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("rtrim-all in 3"), Some(Ok(())));
    let want = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 23, 30, 10)];
    assert_eq!((&st.timeline.tracks[0].clips, &st.timeline.tracks[1].clips), (&want, &want));
    assert_eq!(st.timeline, tl.ripple_all_in(0, 1, 23).unwrap());
    assert_eq!(st.undo_depth(), 1);
    for bad in ["rtrim-all up 3", "rtrim-all in", "rtrim-allin 3", "rtrim-all in 3 x"] {
        assert_eq!(st.verb(bad), None, "{bad}");
    }
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
}
// ---- STRIALINKAUTOMORE (LEDGER SR968): the near pass also needs src_in within one tick (named tail block) ----

#[test]
fn strialinkautomore_near_needs_src_in() {
    let (_, _, b) = base();
    // A1's second clip one tick later and one tick longer than V1's B[20,30)@10, but from src_in 25: another piece of B.
    let mut tl = striacliplink_base();
    tl.tracks[1].clips[1] = Clip::new(b, 25, 34, 11);
    tl.validate().unwrap();
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1, 0], vec![1, 0]], "src_in five ticks apart: not a twin");
    // src_in one tick apart: a rounding twin, linked with its own id.
    tl.tracks[1].clips[1] = Clip::new(b, 21, 30, 11);
    tl.validate().unwrap();
    assert_eq!(strialinkautofuzz_groups(&tl.link_av()), vec![vec![1, 2], vec![1, 2]], "src_in within one tick: linked");
}
// ---- STRIAZOOMFITMORE (LEDGER SR965): the view anchor rule both faces apply (named tail block) ----

/// `Layout::anchor`: a stored origin `(t0, at)` holds while the playhead is `at` or inside the anchored view, else the
/// page holding the playhead; `None` leaves `Layout::of`'s page; a fit's origin anchored puts the range's start at x 0.
#[test]
fn striazoomfitmore_anchor_rule() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::Layout;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    let t0 = st.fit(320, true).unwrap();
    assert_eq!((t0, st.zoom), (10, 32)); // 10 ticks per 320 px page
    let view = Some((t0, st.playhead));
    let l = Layout::of(320, 160, &st);
    assert_eq!(l.t0, 0, "the page holding the playhead");
    assert_eq!(l.anchor(None, st.playhead), l, "no view: unchanged");
    let anchored = l.anchor(view, st.playhead);
    assert_eq!((anchored.t0, anchored.x_of(10)), (10, 0), "at the anchor: the fit's range starts at x 0");
    assert_eq!(anchored.x_of(20), 320, "and ends at the window's right edge");
    st.seek(19);
    assert_eq!(Layout::of(320, 160, &st).anchor(view, st.playhead).t0, 10, "inside the view: kept");
    st.seek(5);
    assert_eq!(Layout::of(320, 160, &st).anchor(view, st.playhead).t0, 0, "outside, away from the anchor: the page");
    st.seek(25);
    assert_eq!(Layout::of(320, 160, &st).anchor(view, st.playhead).t0, 20, "outside: the page holding the playhead");
}
// ---- STRIALINKMORE (LEDGER SR967): `alone` narrows the selection set to the primary, no edit (named tail block) ----

/// V1's and A1's SECOND clips (B[20,30)@10, nothing after them) linked as group 1.
fn strialinkmore_linked() -> Timeline {
    striacliplink_base().set_group(&[(0, 1), (1, 1)], 1).unwrap()
}

#[test]
fn strialinkmore_alone_narrows_the_set() {
    let tl = strialinkmore_linked();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("alone"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1), (1, 1)]);
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1)]));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "a selection word: no edit, no undo step");
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.timeline, tl.move_many(&[(0, 1)], 1).unwrap(), "the set op moves the primary alone");
    assert_eq!(st.timeline.tracks[1].clips[1].at, 10, "its mate stays");
    assert_eq!(st.undo_depth(), 1);
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1), (1, 1)], "a fresh select brings the mate back");
}

#[test]
fn strialinkmore_alone_on_an_unlinked_clip_keeps_it() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]), "the primary is the last added");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}
// ---- STRIAGAPSMORE (LEDGER SR969): close-gaps sync, the spans empty on every track (named tail block) ----

/// SR909's black base: V1 A@0|B@20|A@30|B@45, A1 A@0. The spans no track covers are 10..20 and 40..45; A1 has no clip
/// there, so the sync close is V1's own close (both black fades of 10..20 go, V1 abutting on both sides).
#[test]
fn striagapsmore_sync_close_on_one_covered_track_is_its_own_close() {
    let k = striagapsblack_base();
    assert_eq!(k.sync_gaps(), vec![(10, 20), (40, 45)]);
    let c = k.close_gaps_sync().unwrap();
    assert_eq!(c, k.close_gaps(0).unwrap());
    assert_eq!(c.sync_gaps(), Vec::<(i64, i64)>::new());
    assert_eq!(c.close_gaps_sync().unwrap(), c);
    println!("striagapsmore: V1 {:?}", c.tracks[0].clips);
}

/// SR857's base: every tick 0..40 is covered by one track or the other: no sync gap, an equal value, although each track
/// has gaps of its own (the per-track and all-tracks closes would move them).
#[test]
fn striagapsmore_no_span_empty_everywhere_is_an_equal_value() {
    let (tl, _, _) = striagapclose_base();
    assert_eq!(tl.sync_gaps(), Vec::<(i64, i64)>::new());
    assert_eq!(tl.close_gaps_sync().unwrap(), tl);
    assert!(tl.gap_count_all() > 0);
}

/// Differing layouts: V1 A[0,10)@5 | B[20,30)@25 with a from-black at 25, A1 A[0,10)@8 | B[20,30)@30. The spans empty on
/// both are 0..5 (leading) and 18..25; every track moves alike: V1 A@0 B@13 (its own gap 10..13 stays open, so its
/// from-black stays, now at 13), A1 A@3 B@18. The value validates and round-trips through the EDL.
#[test]
fn striagapsmore_every_track_moves_alike() {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 25)];
    k.tracks[1].clips = vec![Clip::new(a, 0, 10, 8), Clip::new(b, 20, 30, 30)];
    let k = k.add_transition_from_black(0, 25, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(k.sync_gaps(), vec![(0, 5), (18, 25)]);
    let c = k.close_gaps_sync().unwrap();
    assert_eq!(c.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 13)]);
    assert_eq!(c.tracks[1].clips, vec![Clip::new(a, 0, 10, 3), Clip::new(b, 20, 30, 18)]);
    let xs: Vec<(i64, bool, bool)> = c.tracks[0].transitions.iter().map(|x| (x.at, x.from_black, x.to_black)).collect();
    assert_eq!(xs, vec![(13, true, false)]);
    assert_eq!(c.sync_gaps(), Vec::<(i64, i64)>::new());
    assert_eq!(c.validate(), Ok(()));
    let text = timeline_core::edl::write(&c, "GAPSMORE").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    assert_eq!(timeline_core::edl::write(&back, "GAPSMORE").unwrap(), text);
    println!("striagapsmore: V1 {:?} A1 {:?}", c.tracks[0].clips, c.tracks[1].clips);
}

/// `close-gaps sync` through THE verb dispatch: no selection needed, one commit, a second is an equal value (nothing), undo
/// restores; a third word is not this verb.
#[test]
fn striagapsmore_editor_one_undo_step() {
    use timeline_core::editor::EditorState;
    let k = striagapsblack_base();
    let mut st = EditorState::new(k.clone());
    assert_eq!(st.verb("close-gaps sync"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.close_gaps_sync().unwrap(), 1));
    assert_eq!(st.verb("close-gaps sync"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, k);
    assert_eq!(st.verb("close-gaps sync x"), None);
}
// ---- STRIAXFORMMORE (LEDGER SR975): the placement's clamped step and nudge (named tail block) ----
mod striaxformmore {
    use super::base;
    use timeline_core::editor::EditorState;
    use timeline_core::{EditError, Xform};

    #[test]
    fn striaxformmore_clamp_step_and_nudge() {
        let d = Xform::SCALE_STEP as i32;
        let n = Xform::NUDGE_STEP as i32;
        assert_eq!(Xform::clamped(2000, -5, 7), Xform::NONE);
        assert_eq!(Xform::clamped(0, 2000, -1), Xform { x: 999, y: 0, s: 1 });
        assert_eq!(Xform::PIP.fit_step(d), Xform::PIP.stepped(d), "a step that fits is SR938's");
        assert_eq!(Xform { x: 0, y: 0, s: 500 }.fit_step(d), Some(Xform { x: 0, y: 0, s: 550 }));
        assert_eq!(Xform { x: 500, y: 500, s: 500 }.fit_step(d), Some(Xform { x: 450, y: 450, s: 550 }));
        assert_eq!(Xform { x: 10, y: 10, s: 50 }.fit_step(-d), Some(Xform { x: 34, y: 34, s: 1 }));
        assert_eq!(Xform { x: 0, y: 0, s: 980 }.fit_step(d), Some(Xform::NONE));
        assert_eq!(Xform::NONE.fit_step(d), None, "the whole frame cannot grow");
        assert_eq!(Xform { x: 3, y: 4, s: 1 }.fit_step(-d), None, "the smallest rect cannot shrink");
        assert_eq!(Xform::PIP.nudged(n, 0), Some(Xform { x: 750, y: 725, s: 250 }));
        assert_eq!(Xform { x: 750, y: 725, s: 250 }.nudged(n, 0), None, "at the right edge");
        assert_eq!(Xform { x: 10, y: 725, s: 250 }.nudged(-n, -n), Some(Xform { x: 0, y: 700, s: 250 }));
        assert_eq!(Xform::NONE.nudged(0, n), None, "the whole frame cannot move");
    }

    #[test]
    fn striaxformmore_nudge_words_one_undo_step_each() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("pip left"), Some(Err(EditError::NothingUnder)));
        st.playhead = ph;
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("pip left"), Some(Err(EditError::Xform)), "the whole frame cannot move");
        assert_eq!(st.undo_depth(), 0);
        assert_eq!(st.verb("pip tl"), Some(Ok(())));
        assert_eq!(st.verb("pip left"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (2, Some(Xform { x: 0, y: 25, s: 250 })));
        assert_eq!(st.verb("pip left"), Some(Err(EditError::Xform)));
        assert_eq!(st.undo_depth(), 2, "a refused nudge commits nothing");
        assert_eq!(st.verb("pip down"), Some(Ok(())));
        assert_eq!(st.verb("pip right"), Some(Ok(())));
        assert_eq!(st.verb("pip up"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (5, Some(Xform { x: 25, y: 25, s: 250 })));
        assert_eq!(st.verb("pip 0 0"), Some(Ok(())));
        assert_eq!(st.verb("scale+"), Some(Ok(())), "a step at the top-left edge clamps");
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xform)), (7, Some(Xform { x: 0, y: 0, s: 300 })));
        assert_eq!(st.verb("pip sideways"), Some(Err(EditError::Xform)), "SR879's arms still refuse an unknown word");
        for _ in 0..7 {
            assert!(st.undo());
        }
        assert_eq!(st.timeline, tl);
        st.timeline.tracks[1].clips = tl.tracks[0].clips.clone();
        st.select(1, 0).unwrap();
        assert_eq!(st.verb("pip left"), Some(Err(EditError::Kind)));
    }
}
// ---- STRIAXFADEMORE (LEDGER SR980): the bracket names its curve, and the curve's one word (named tail block) ----

/// Every label the painter asks for: (text, clip span).
struct StriaXfadeMoreLabels(Vec<(String, (i32, i32))>);
impl timeline_core::view::Text for StriaXfadeMoreLabels {
    fn text(&mut self, _: &mut timeline_core::view::Canvas, s: &str, _: f32, _: f32, clip: (i32, i32)) {
        self.0.push((s.to_string(), clip));
    }
}

/// The curve labels of a labels-on paint of `st`.
fn striaxfademore_names(st: &EditorState, l: timeline_core::view::Layout) -> Vec<(String, (i32, i32))> {
    use timeline_core::view::{Order, Text, paint_in};
    let mut rec = StriaXfadeMoreLabels(Vec::new());
    let _ = paint_in(st, l, Order::Rgba, Some(&mut rec as &mut dyn Text), None, None);
    rec.0.into_iter().filter(|(s, _)| s == "equal" || s == "linear").collect()
}

/// With labels on, the explicit crossfade's bracket names its curve once, clipped to the bracket; the curve word follows
/// `xfade-curve`; without a record (undo) nothing is named.
#[test]
fn striaxfademore_bracket_names_its_curve() {
    use timeline_core::view::{Layout, TRANS_MIN_W};
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    let l = Layout::of(320, 160, &st);
    assert_eq!(striaxfademore_names(&st, l), Vec::new());
    assert_eq!(st.verb("xfade 8"), Some(Ok(())));
    let (x0, x1) = (l.x_of(20), l.x_of(28).max(l.x_of(20) + TRANS_MIN_W));
    assert_eq!(striaxfademore_names(&st, l), vec![("equal".to_string(), (x0 as i32, x1 as i32))]);
    assert_eq!(st.verb("xfade-curve"), Some(Ok(())));
    assert_eq!(striaxfademore_names(&st, l), vec![("linear".to_string(), (x0 as i32, x1 as i32))]);
    assert!(st.undo() && st.undo());
    assert_eq!(striaxfademore_names(&st, l), Vec::new());
    println!("striaxfademore: bracket {x0}..{x1} named equal -> linear; none after undo");
}

/// `Curve::word` is the `xfade` words' spelling, and the reading uses it.
#[test]
fn striaxfademore_curve_word() {
    use timeline_core::Curve;
    assert_eq!((Curve::Linear.word(), Curve::EqualPower.word()), ("linear", "equal"));
    let mut st = striaaudiocrossfade_state();
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade 8 linear"), Some(Ok(())));
    assert_eq!(st.xfade_reading("xfade").as_deref(), Some("8 linear"));
    println!("striaxfademore: Linear -> linear, EqualPower -> equal");
}

// ---- STRIAGRADENEXT (LEDGER SR992): the grade over the selection set (named tail block) ----

/// With more than one clip selected, `color b c s` grades every video member in ONE undo step (the same grade again
/// pushes none), audio members are skipped, and a set with no video member is refused `Kind`.
#[test]
fn striagradenext_color_grades_the_set() {
    use timeline_core::{Grade, editor::EditorState};
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 60, 30));
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, 20)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.set.len(), 2);
    assert_eq!(st.verb("color 100 0 0"), Some(Ok(())));
    let g = Grade { brightness: 100, ..Grade::IDENTITY };
    let v = |st: &EditorState, i: usize| st.timeline.tracks[0].clips[i].grade;
    assert_eq!((v(&st, 0), v(&st, 1), v(&st, 2), st.undo_depth()), (g, g, Grade::IDENTITY, 1));
    assert_eq!(st.verb("color 100 0 0"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "the same grade commits nothing");
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    st.select_many(&[(0, 0), (1, 0)], false);
    assert_eq!(st.verb("color 0 200 0"), Some(Ok(())));
    assert_eq!(v(&st, 0), Grade { contrast: 200, ..Grade::IDENTITY });
    assert_eq!(st.timeline.tracks[1].clips[0].grade, Grade::IDENTITY, "the audio member is skipped");
    assert_eq!(st.undo_depth(), 1);
    st.select_many(&[(1, 0), (1, 1)], false);
    let (held, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("color 1 0 0"), Some(Err(EditError::Kind)));
    assert_eq!(st.verb("bright+"), Some(Err(EditError::Kind)));
    assert_eq!((&st.timeline, st.undo_depth()), (&held, depth));
}

/// A step word over a set moves every video member by the primary's step (relative, ONE commit); a member pushed past
/// the range refuses the whole edit and the state stays.
#[test]
fn striagradenext_step_moves_each_by_the_delta() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("color 300 0 0"), Some(Ok(())));
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!(st.verb("bright+"), Some(Ok(())));
    let b = |st: &EditorState, i: usize| st.timeline.tracks[0].clips[i].grade.brightness;
    assert_eq!((b(&st, 0), b(&st, 1), st.undo_depth()), (50, 350, 2));
    assert_eq!(st.verb("sat-"), Some(Ok(())));
    let s = |st: &EditorState, i: usize| st.timeline.tracks[0].clips[i].grade.saturation;
    assert_eq!((s(&st, 0), s(&st, 1), st.undo_depth()), (-50, -50, 3));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("color 1000 0 0"), Some(Ok(())));
    st.select_many(&[(0, 0), (0, 1)], false);
    let (held, depth) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("bright+"), Some(Err(EditError::Grade)), "B would pass 1000: refused whole");
    assert_eq!((&st.timeline, st.undo_depth()), (&held, depth));
    assert_eq!(b(&st, 0), 50, "A did not move either");
}

// ---- STRIAKGAPS (LEDGER SR9005): the Player's g / G keys over the one verb dispatch (named tail block) ----

/// The kernel Player's key road in host terms (vplay.rs `edit_key`): seek to the playhead, select the top video track's
/// clip there (`shown_clip`) or deselect, then the key's word. `g` -> `gap` opens one second on the shown clip's track;
/// `G` -> `close-gaps sync` closes the spans empty on every track; one undo step each; in a gap `gap` is `NoClip` while
/// `close-gaps sync` needs no selection.
#[test]
fn striakgaps_player_keys_route() {
    use timeline_core::editor::EditorState;
    fn key(st: &mut EditorState, at: i64, word: &str) -> Option<Result<(), EditError>> {
        st.seek(at);
        let ph = st.playhead;
        match st.timeline.clip_at(0, ph) {
            Some(i) => st.select(0, i).unwrap(),
            None => st.deselect(),
        }
        st.verb(word)
    }
    let (tl, _, _) = striagapclose_base();
    let mut st = EditorState::new(tl.clone());
    let sec = tl.tb.from_ns(1_000_000_000).max(1);
    assert_eq!(key(&mut st, 7, "gap"), Some(Ok(())));
    let gapped = tl.insert_gap(0, 7, sec).unwrap();
    assert_eq!((st.timeline.clone(), st.undo_depth()), (gapped.clone(), 1));
    assert_eq!(key(&mut st, 7, "close-gaps sync"), Some(Ok(())));
    let synced = gapped.close_gaps_sync().unwrap();
    assert_ne!(synced, gapped);
    assert_eq!((st.timeline.clone(), st.undo_depth()), (synced, 2));
    assert!(st.undo());
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(key(&mut st, 2, "gap"), Some(Err(EditError::NoClip)));
    assert_eq!(st.timeline, tl);
    assert_eq!(key(&mut st, 2, "close-gaps sync"), Some(Ok(())));
    assert_eq!(st.timeline, tl.close_gaps_sync().unwrap());
}
// ---- STRIAKUNDOHIST (LEDGER SR9004): the count jump lifted into the editor state (named tail block) ----

/// Three named steps; `undo 2` names the oldest it undid and lands two back; `redo 2` returns exactly and names the newest
/// it redid; `undo 3` lands on the opened timeline. Each step stays its own entry.
#[test]
fn striakundohist_jump_lands_and_returns() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.seek(15);
    assert_eq!(st.verb("split"), Some(Ok(())));
    let after_split = st.timeline.clone();
    assert_eq!(st.verb("]"), Some(Ok(())));
    assert_eq!(st.verb("mark in"), Some(Ok(())));
    let top = st.timeline.clone();
    assert_eq!(st.undo_jump_word("undo 2").as_deref(), Some("undo 2: back to before \"trim in +1\"")); // SR9837 (b): STRIAHISTORYNAMES (SR9106): `]` -> `trim in +1`, its siblings flipped in place
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&after_split, 1, 2));
    assert_eq!(st.undo_jump_word("redo 2").as_deref(), Some("redo 2: forward to after \"mark in\""));
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&top, 3, 0));
    assert_eq!(st.undo_jump_word("undo 3").as_deref(), Some("undo 3: back to before \"split\""));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

/// A count outside 1..=depth, a non-number, or an empty stack is refused by name and nothing moves.
#[test]
fn striakundohist_jump_refuses_by_name() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert_eq!(st.undo_jump_word("undo 1").as_deref(), Some("undo: nothing to undo"));
    assert_eq!(st.undo_jump_word("redo 1").as_deref(), Some("redo: nothing to redo"));
    st.select(0, 1).unwrap();
    st.seek(15);
    assert_eq!(st.verb("split"), Some(Ok(())));
    let before = st.timeline.clone();
    for (w, line) in [("undo 0", "undo: \"0\" is not a count 1..=1"), ("undo 2", "undo: \"2\" is not a count 1..=1"), ("undo x", "undo: \"x\" is not a count 1..=1")] {
        assert_eq!(st.undo_jump_word(w).as_deref(), Some(line), "{w}");
        assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&before, 1, 0), "{w}");
    }
}

/// Plain `undo` / `redo` and every other word are not the jump's (`None`) and change nothing.
#[test]
fn striakundohist_jump_ignores_other_words() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    for w in ["undo", "redo", "history", "split", "undo3", ""] {
        assert_eq!(st.undo_jump_word(w), None, "{w}");
    }
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}
// ---- STRIAKXFORM (LEDGER SR9011): a schedule step's placement, the one rule both faces call (named tail block) ----
mod striakxform {
    use timeline_core::schedule::{Frac, Step, VideoMix};
    use timeline_core::{Clip, Crop, Kind, SizePolicy, SourceId, Timeline, TransitionKind, Xform, xform_frame};

    const W: usize = 8;
    const H: usize = 4;

    /// V1 holds source A, V2 holds source B placed by `xf`; the step is V2's at tick 5 over A (the schedule's shape for a
    /// placed clip: STRIAOPACITY's Dissolve `VideoMix` of the track below at the clip's weight `t`).
    fn two(xf: Xform, t: Frac) -> (Timeline, Step, SourceId) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        let b = tl.add_source("B", 100);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = vec![Clip { xform: xf, ..Clip::new(b, 0, 20, 0) }];
        tl.validate().unwrap();
        let s = Step { kind: Kind::Video, track: Some(1), src: Some(b), src_t: 5, out_t: 5, len: 1, seek: None, vmix: Some(VideoMix { kind: TransitionKind::Dissolve, src: Some(a), src_t: 5, seek: None, t }), stack: timeline_core::schedule::NO_STACK };
        (tl, s, b)
    }

    fn frames() -> (Vec<[u8; 4]>, Vec<[u8; 4]>) {
        let under: Vec<[u8; 4]> = (0..W * H).map(|i| [i as u8, 10, 20, 255]).collect();
        let top: Vec<[u8; 4]> = (0..W * H).map(|i| [200, i as u8, 100, 255]).collect();
        (under, top)
    }

    #[test]
    fn striakxform_place_step_is_xform_frame() {
        let (under, top) = frames();
        for t in [Frac { num: 100, den: 100 }, Frac { num: 50, den: 100 }] {
            let (tl, s, _) = two(Xform::PIP, t);
            let want = xform_frame(&top, &under, W, H, Crop::NONE, SizePolicy::Letterbox, Xform::PIP, t);
            assert_eq!(tl.place_step(&s, &under, &top, W, H), Some(want), "the step's frame is the one composite at t {:?}", t);
        }
        let (mut tl, s, _) = two(Xform::PIP, Frac { num: 1, den: 1 });
        let crop = Crop { l: 250, t: 0, r: 0, b: 0 };
        tl.tracks[1].clips[0].crop = crop;
        let want = xform_frame(&top, &under, W, H, crop, SizePolicy::Letterbox, Xform::PIP, Frac { num: 1, den: 1 });
        assert_eq!(tl.place_step(&s, &under, &top, W, H), Some(want), "the clip's crop goes inside the rect");
    }

    #[test]
    fn striakxform_place_step_none_unplaced() {
        let (under, top) = frames();
        let (tl, s, _) = two(Xform::NONE, Frac { num: 1, den: 1 });
        assert_eq!(tl.place_step(&s, &under, &top, W, H), None, "an unplaced clip mixes as before");
        let (tl, s, _) = two(Xform::PIP, Frac { num: 1, den: 1 });
        assert_eq!(tl.place_step(&Step { vmix: None, ..s }, &under, &top, W, H), None, "no mix: no placement");
        assert_eq!(tl.place_step(&Step { track: None, ..s }, &under, &top, W, H), None, "a gap: no placement");
        assert_eq!(tl.place_step(&Step { src: None, ..s }, &under, &top, W, H), None, "no source: no placement");
        assert_eq!(tl.place_step(&Step { out_t: 30, ..s }, &under, &top, W, H), None, "past the clip: no placement");
    }

    #[test]
    fn striakxform_place_step_adopt_is_letterbox() {
        let (under, top) = frames();
        let (tl, s, b) = two(Xform::PIP, Frac { num: 1, den: 1 });
        let letterbox = tl.place_step(&s, &under, &top, W, H);
        let adopt = tl.set_size_policy(b, SizePolicy::Adopt).unwrap();
        assert_eq!(adopt.place_step(&s, &under, &top, W, H), letterbox, "Adopt places as Letterbox (the host's reel_fit(false))");
        let stretch = tl.set_size_policy(b, SizePolicy::Stretch).unwrap();
        let want = xform_frame(&top, &under, W, H, Crop::NONE, SizePolicy::Stretch, Xform::PIP, Frac { num: 1, den: 1 });
        assert_eq!(stretch.place_step(&s, &under, &top, W, H), Some(want), "the source's own policy");
    }
}
// ---- STRIAKCROP (LEDGER SR9010): the lifted reel fit and the crop pass on packed pixels (named tail block) ----
mod striakcrop {
    use super::base;
    use timeline_core::{Crop, SizePolicy, SourceId, crop_frame};

    #[test]
    fn striakcrop_reel_fit_alone_and_in_mix() {
        let (tl, a, b) = base();
        assert_eq!(tl.reel_fit(SourceId(999), true), SizePolicy::Letterbox, "an absent source places as Letterbox");
        assert_eq!(tl.reel_fit(a, true), SizePolicy::Letterbox);
        let tl = tl.set_size_policy(a, SizePolicy::Fill).unwrap().set_size_policy(b, SizePolicy::Adopt).unwrap();
        assert_eq!((tl.reel_fit(a, true), tl.reel_fit(a, false)), (SizePolicy::Fill, SizePolicy::Fill));
        assert_eq!(tl.reel_fit(b, true), SizePolicy::Adopt, "Adopt alone keeps its own size");
        assert_eq!(tl.reel_fit(b, false), SizePolicy::Letterbox, "Adopt mixes as Letterbox");
    }

    #[test]
    fn striakcrop_crop_frame_packed_equals_rgba() {
        // the kernel Player crops 0RGB u32, the host RGBA quads: one pass, the same pixels
        let (w, h) = (6usize, 4usize);
        let rgba: Vec<[u8; 4]> = (0..w * h).map(|i| [i as u8, (i * 3) as u8, (i * 7) as u8, 255]).collect();
        let packed: Vec<u32> = rgba.iter().map(|p| ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32).collect();
        let crop = Crop { l: 200, t: 250, r: 100, b: 0 };
        for fit in [SizePolicy::Letterbox, SizePolicy::Fill, SizePolicy::Stretch, SizePolicy::Adopt] {
            let a = crop_frame(&rgba, w, h, crop, fit, [0, 0, 0, 255]);
            let b = crop_frame(&packed, w, h, crop, fit, 0u32);
            let a: Vec<u32> = a.iter().map(|p| ((p[0] as u32) << 16) | ((p[1] as u32) << 8) | p[2] as u32).collect();
            assert_eq!(a, b, "{fit:?}");
        }
    }
}

// ---- STRIAKTRACKADD (LEDGER SR9007): the removal note's one text, and the kernel Player's two key words (named tail block) ----
mod striaktrackadd {
    use timeline_core::editor::EditorState;
    use timeline_core::{Clip, EditError, Kind, Timeline};

    /// V1 A[0,20)@0 B[0,20)@20; A1 the same; A2 A[0,10)@0; V2 (added last, empty) is made by the tests.
    fn three() -> Timeline {
        let mut tl = Timeline::new(25);
        let (a, b) = (tl.add_source("A", 100), tl.add_source("B", 100));
        let (v1, a1, a2) = (tl.add_track(Kind::Video), tl.add_track(Kind::Audio), tl.add_track(Kind::Audio));
        tl.tracks[v1].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
        tl.tracks[a1].clips = tl.tracks[v1].clips.clone();
        tl.tracks[a2].clips = vec![Clip::new(a, 0, 10, 0)];
        tl
    }

    /// The host face's exact text (SR856's pins): the channel word, the count, `clip` / `clips`; `None` past the end.
    #[test]
    fn striaktrackadd_track_removed_note() {
        let tl = three();
        assert_eq!(tl.track_removed_note(0).as_deref(), Some("track-: removed V (2 clips)"));
        assert_eq!(tl.track_removed_note(1).as_deref(), Some("track-: removed A (2 clips)"));
        assert_eq!(tl.track_removed_note(2).as_deref(), Some("track-: removed A2 (1 clip)"));
        assert_eq!(tl.track_removed_note(3), None);
        let tl = tl.insert_track(Kind::Video).unwrap();
        assert_eq!(tl.track_removed_note(1).as_deref(), Some("track-: removed V2 (0 clips)"));
    }

    /// The Player's words as its keys send them (`T` -> `track+ video`, `R` -> bare `track-` after the shown clip is
    /// selected): one undo step each; the note read BEFORE the verb names what went; nothing shown -> `NoTrack`, no step.
    #[test]
    fn striaktrackadd_player_words_through_verb() {
        let tl = three();
        let mut st = EditorState::new(tl.clone());
        assert_eq!(st.verb("track+ video"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.timeline.tracks.len(), st.timeline.tracks[1].kind), (1, 4, Kind::Video), "V2 after V1");
        assert!(st.timeline.tracks[1].clips.is_empty());
        st.select(0, 1).unwrap();
        let gone = st.track_minus_target("track-").and_then(|r| r.ok()).and_then(|t| st.timeline.track_removed_note(t));
        assert_eq!(gone.as_deref(), Some("track-: removed V (2 clips)"));
        assert_eq!(st.verb("track-"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.timeline.tracks.len(), st.selection), (2, 3, None));
        assert!(st.undo());
        assert_eq!((st.timeline.tracks.len(), st.timeline.tracks[0].clips.len()), (4, 2));
        assert!(st.undo());
        assert_eq!(st.timeline, tl);
        st.deselect();
        let depth = st.undo_depth();
        assert_eq!(st.track_minus_target("track-"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.verb("track-"), Some(Err(EditError::NoTrack)));
        assert_eq!(st.undo_depth(), depth, "a refusal commits nothing");
    }
}
// ---- STRIAKTC (LEDGER SR9018): the playhead readout text, lifted from nle_face (named tail block) ----

/// `view::tc_readout` reads the timeline's rate: a 1/n base at n (SR872's values), an NTSC base at its real rate (SR964's
/// drop-frame), any other base at the fallback 25; a negative tick reads 0; the unit words are the witness's.
#[test]
fn striaktc_tc_readout_reads_the_timeline() {
    use timeline_core::Timebase;
    use timeline_core::view::{TcUnit, tc_readout, tc_text};
    let mut tl = Timeline::new(25);
    assert_eq!(tc_readout(&tl, 312, TcUnit::Timecode), "00:00:12:12");
    assert_eq!(tc_readout(&tl, 312, TcUnit::Frames), "312");
    assert_eq!(tc_readout(&tl, 312, TcUnit::Seconds), "12.48 s");
    assert_eq!(tc_readout(&tl, -3, TcUnit::Timecode), "00:00:00:00");
    assert_eq!(tc_readout(&tl, -3, TcUnit::Frames), "0");
    assert_eq!(tc_readout(&Timeline::new(30), 45, TcUnit::Timecode), "00:00:01:15");
    assert_eq!(tc_readout(&Timeline::new(30), 45, TcUnit::Seconds), "1.50 s");
    tl.tb = Timebase { num: 1001, den: 30000 };
    assert_eq!(tc_readout(&tl, 1800, TcUnit::Timecode), "00:01:00;02");
    assert_eq!(tc_readout(&tl, 1800, TcUnit::Frames), "1800");
    assert_eq!(tc_readout(&tl, 1800, TcUnit::Seconds), "60.06 s");
    tl.tb = Timebase { num: 2, den: 50 };
    for u in [TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds] {
        assert_eq!(tc_readout(&tl, 312, u), tc_text(312, 25, u), "a non-1/n base reads at 25");
    }
    assert_eq!([TcUnit::Timecode, TcUnit::Frames, TcUnit::Seconds].map(TcUnit::word), ["timecode", "frames", "seconds"]);
}
// ---- STRIAUNDOTHREE (LEDGER SR9027): the redo entries' words (named tail block) ----

/// `redo_history` lists the redo entries next first with the count that reaches each; an unnamed step is None; a redo
/// moves the entry back to the undo side; a commit drops them with the redo stack.
#[test]
fn striaundothree_redo_history() {
    use timeline_core::editor::{EditorState, HISTORY_N};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert!(st.redo_history(HISTORY_N).is_empty());
    st.select(0, 1).unwrap();
    st.seek(15);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.verb("]"), Some(Ok(())));
    assert_eq!(st.verb("mark in"), Some(Ok(())));
    assert!(st.undo() && st.undo());
    assert_eq!(st.redo_history(HISTORY_N), vec![(1, Some("trim in +1")), (2, Some("mark in"))]);
    assert_eq!(st.redo_history(1), vec![(1, Some("trim in +1"))]);
    assert!(st.redo());
    assert_eq!(st.redo_history(HISTORY_N), vec![(1, Some("mark in"))]);
    assert_eq!(st.history(1), vec![(2, Some("trim in +1"))]);
    assert!(st.undo());
    assert_eq!(st.verb("mark out"), Some(Ok(())));
    assert!(st.redo_history(HISTORY_N).is_empty(), "a commit drops the redo words");

}
// ---- STRIAXFADETHREE (LEDGER SR9023): the audio crossfade bracket's edge drag (named tail block) ----

/// SR860's fixture at zoom 8 with an 8-tick equal-power crossfade on A1's cut at 20 (its bracket x 160..224); the layout.
fn striaxfadethree_state() -> (EditorState, timeline_core::view::Layout) {
    let mut st = striaaudiocrossfade_state();
    st.zoom = 8;
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("xfade 8"), Some(Ok(())));
    st.deselect();
    let l = timeline_core::view::Layout::of(320, 160, &st);
    (st, l)
}

/// The bracket's one geometry is THE transition widget's rect over the record; a press on its right / left edge zone drags
/// the length (`dur + delta` / `dur - delta`) in ONE commit with the curve kept and the incoming clip selected; the middle
/// is no edge drag; past the outgoing's handle the model refuses and nothing changes; the moving edge snaps to a clip edge.
#[test]
fn striaxfadethree_xfade_edge_drag() {
    use timeline_core::view::{Drag, DragKind, ROW_H, TRANS_H};
    use timeline_core::{Curve, EditError};
    let (st0, l) = striaxfadethree_state();
    let y1 = l.row_y(1) + ROW_H as i64 - 2;
    assert_eq!(l.xfade_rect(&st0.timeline.audio_xfades[0]), (160, y1 - TRANS_H, 224, y1));
    let y = (y1 - TRANS_H / 2) as f64;
    assert_eq!(l.xfade_at(&st0.timeline, 200.0, y), Some(0));
    assert_eq!(l.xfade_at(&st0.timeline, 200.0, (y1 - TRANS_H - 1) as f64), None, "above the bracket");
    // The right edge, +2 ticks, no snap.
    let mut st = st0.clone();
    let mut d = Drag::begin_xfade_edge(&mut st, l, 222.0, y, true).expect("the right edge zone");
    assert_eq!((d.kind, d.track, d.idx, st.selection), (DragKind::XfadeOut, 1, 1, Some((1, 1))));
    d.update(&st, 238.0, y);
    assert_eq!(d.delta, 2);
    assert_eq!(d.shown(&st).map(|s| s.timeline.audio_xfades[0].dur), Some(10), "the preview");
    assert_eq!(d.finish(&mut st), Ok(()));
    let x = st.timeline.audio_xfades[0];
    assert_eq!((x.track, x.at, x.dur, x.curve), (1, 20, 10, Curve::EqualPower));
    assert_eq!(st.undo_depth(), st0.undo_depth() + 1, "one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, st0.timeline);
    // The left edge, -2 ticks: the crossfade lengthens, anchored at the cut.
    let mut st = st0.clone();
    let mut d = Drag::begin_xfade_edge(&mut st, l, 161.0, y, true).expect("the left edge zone");
    assert_eq!(d.kind, DragKind::XfadeIn);
    d.update(&st, 145.0, y);
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!((st.timeline.audio_xfades[0].at, st.timeline.audio_xfades[0].dur), (20, 10));
    // The middle is a clip press, not an edge drag.
    let mut st = st0.clone();
    assert!(Drag::begin_xfade_edge(&mut st, l, 192.0, y, true).is_none());
    assert_eq!(st.selection, None);
    // Past the outgoing's handle (20 ticks): refused by name, nothing changes.
    let mut st = st0.clone();
    let mut d = Drag::begin_xfade_edge(&mut st, l, 222.0, y, true).unwrap();
    d.update(&st, 222.0 + 13.0 * 8.0, y);
    assert!(d.shown(&st).is_none());
    assert_eq!(d.finish(&mut st), Err(EditError::Handle));
    assert_eq!((&st.timeline, st.undo_depth()), (&st0.timeline, st0.undo_depth()));
    // Snap on: the right edge (28) carried 94 px lands 2 px short of the incoming clip's end (40) and snaps there.
    let mut st = st0.clone();
    let mut d = Drag::begin_xfade_edge(&mut st, l, 222.0, y, false).unwrap();
    d.update(&st, 222.0 + 94.0, y);
    assert_eq!((d.delta, d.guide), (12, Some(40)));
    assert_eq!(d.finish(&mut st), Ok(()));
    assert_eq!(st.timeline.audio_xfades[0].dur, 20);
    println!("striaxfadethree: right +2 -> 10, left -2 -> 10, middle none, +13 refused (Handle), snap -> 40 (dur 20)");
}

// ---- STRIAGAPSTHREE (LEDGER SR9028): the all-tracks close validated once, keep a faded gap open (named tail block) ----

/// V1 A[0,10)@5 | B[0,10)@15 under a 3-tick dissolve at 15; A1 C[0,2)@0 | A[94,100)@4 | B[0,10)@10. Closing V1 alone moves
/// the dissolve to 10, where A1's A|B cut coincidentally pairs onto A's zero handle (`Handle`): the half-closed value refuses.
/// Closing A1 too moves that cut to 8 and the pairing is gone: the finished value is valid, so `close-gaps all` stands.
#[test]
fn striagapsthree_all_order_final_value_validates_once() {
    let mut k = Timeline::new(25);
    let (a, b, c) = (k.add_source("A", 100), k.add_source("B", 60), k.add_source("C", 50));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 0, 10, 15)];
    k.tracks[1].clips = vec![Clip::new(c, 0, 2, 0), Clip::new(a, 94, 100, 4), Clip::new(b, 0, 10, 10)];
    let k = k.add_transition(0, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(k.validate(), Ok(()));
    assert_eq!(k.close_gaps(0), Err(EditError::Handle));
    let all = k.close_gaps_all().unwrap();
    let ats: Vec<i64> = all.tracks[1].clips.iter().map(|x| x.at).collect();
    assert_eq!(ats, vec![0, 2, 8]);
    assert_eq!(all.tracks[0].transitions[0].at, 10);
    assert_eq!((all.audio_crossfade(1, 1), all.audio_crossfade(1, 2)), (None, None));
    assert_eq!((all.gap_count_all(), all.validate()), (0, Ok(())));
    println!("striagapsthree: A1 after close-gaps all {ats:?}");
}

/// A finished value that refuses falls back to SR929's chain, which names the refusing track as before; a plain timeline's
/// all-tracks close is still the per-track close chained.
#[test]
fn striagapsthree_all_order_keeps_naming() {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10)];
    k.tracks[1].clips = vec![Clip::new(a, 90, 100, 0), Clip::new(b, 0, 10, 15)];
    let h = k.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(h.close_gaps_all(), Err((1, EditError::Handle)));
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 0, 10, 15)];
    k.tracks[1].clips = vec![Clip::new(a, 0, 15, 0), Clip::new(b, 0, 10, 15)];
    let p = k.add_transition(0, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(p.close_gaps_all(), Err((1, EditError::Transition)));
    let (tl, _, _) = striagapclose_base();
    assert_eq!(tl.close_gaps_all().unwrap(), tl.close_gaps(0).unwrap().close_gaps(1).unwrap());
}

/// SR909's base: `close_gaps_keep` leaves the 10..20 gap open with its to-black and from-black and closes the plain 40..45
/// gap (the trailing to-black moves with its clip); one gap is left. With no black fade it is the plain close.
#[test]
fn striagapsthree_keep_leaves_a_faded_gap_open() {
    let k = striagapsblack_base();
    let c = k.close_gaps_keep(0).unwrap();
    let ats: Vec<i64> = c.tracks[0].clips.iter().map(|x| x.at).collect();
    assert_eq!(ats, vec![0, 20, 30, 40]);
    let xs: Vec<(i64, bool, bool)> = c.tracks[0].transitions.iter().map(|x| (x.at, x.from_black, x.to_black)).collect();
    assert_eq!(xs, vec![(10, false, true), (20, true, false), (30, false, false), (50, false, true)]);
    assert_eq!((c.gap_count(0), c.validate()), (1, Ok(())));
    assert_eq!(c.close_gaps_keep(0).unwrap(), c);
    let (tl, _, _) = striagapclose_base();
    assert_eq!(tl.close_gaps_keep(0).unwrap(), tl.close_gaps(0).unwrap());
    assert_eq!(tl.close_gaps_keep(9), Err(EditError::NoTrack));
    println!("striagapsthree: keep V1 {ats:?} transitions {xs:?}");
}

/// `close-gaps keep` through THE verb dispatch: nothing selected is `NoClip`; one commit; a second is an equal value
/// (nothing); undo restores; a third word is not this verb.
#[test]
fn striagapsthree_editor_keep_one_undo_step() {
    use timeline_core::editor::EditorState;
    let k = striagapsblack_base();
    let mut st = EditorState::new(k.clone());
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.verb("close-gaps keep"), Some(Err(EditError::NothingUnder)));
    st.playhead = ph;
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("close-gaps keep"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.close_gaps_keep(0).unwrap(), 1));
    assert_eq!(st.verb("close-gaps keep"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, k);
    assert_eq!(st.verb("close-gaps keep x"), None);
}

// ---- STRIAZOOMFITTHREE (LEDGER SR9040): the squeeze, a fit below one px per tick (named tail block) ----

/// 35 ticks fit in 20 px at zoom 1 squeeze 2 (the end inside the window); `zoom+` halves the squeeze, `zoom-` at the
/// floor doubles it, `zoom0` resets it; the ruler visits every tick at squeeze 1 and whole-second strides squeezed; never
/// an undo step.
#[test]
fn striazoomfitthree_fractional_fit() {
    use timeline_core::editor::{EditorState, ZOOM_DEFAULT, ZOOM_MIN};
    use timeline_core::view::Layout;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    let mut st = EditorState::new(tl.clone());
    let l = Layout::of(320, 160, &st);
    assert_eq!(l.squeeze, 1);
    assert_eq!(l.ruler_ticks(10, 25).collect::<Vec<_>>(), (l.t0..=10).collect::<Vec<_>>(), "squeeze 1: every tick");
    assert_eq!(st.fit(20, false), Ok(0));
    assert_eq!(st.scale(), (ZOOM_MIN, 2), "35 ticks in 20 px: 2 ticks per px");
    let l = Layout::of(20, 160, &st).anchor(Some((0, st.playhead)), st.playhead);
    assert_eq!((l.squeeze, l.t0, l.page()), (2, 0, 40));
    assert!(l.x_of(tl.end()) <= l.w as i64, "the end inside the window");
    assert_eq!((l.x_of(34), l.tick_at(17.0)), (17, 34));
    assert_eq!(st.verb("zoom+"), Some(Ok(())));
    assert_eq!(st.scale(), (1, 1), "zoom+ halves the squeeze first");
    assert_eq!(st.verb("zoom-"), Some(Ok(())));
    assert_eq!(st.verb("zoom-"), Some(Ok(())));
    assert_eq!(st.scale(), (1, 4), "zoom- at the floor doubles the squeeze");
    let l = Layout::of(20, 160, &st);
    assert_eq!(l.ruler_ticks(200, 25).collect::<Vec<_>>(), vec![0, 50, 100, 150, 200], "squeezed: seconds, 8 px apart");
    assert_eq!(st.verb("zoom0"), Some(Ok(())));
    assert_eq!(st.scale(), (ZOOM_DEFAULT, 1));
    assert_eq!(st.fit(320, false), Ok(0));
    assert_eq!(st.scale(), (9, 1), "a fit that fits has no squeeze");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "a view change, not an edit");
}

// ---- STRIATRACKSTHREE (LEDGER SR9038): the opt-in track header column through THE layout (named tail block) ----
mod striatracksthree {
    use super::base;
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Canvas, HEADER_W, Hit, Layout, Order};

    /// Off is the layout and the pixels as before: `with_headers(false)` changes nothing, and `Layout::of` sets no column.
    #[test]
    fn striatracksthree_headers_off_is_identity() {
        let (tl, _, _) = base();
        let st = EditorState::new(tl);
        let l = Layout::of(320, 160, &st);
        assert_eq!((l.with_headers(false, &st), l.left), (l, 0));
        let px = view::paint_in(&st, l, Order::Rgba, None, None, None);
        assert_eq!(view::paint_in(&st, l.with_headers(false, &st), Order::Rgba, None, None, None), px);
        assert_ne!(view::paint_in(&st, l.with_headers(true, &st), Order::Rgba, None, None, None), px, "on paints the column");
        let narrow = Layout::of(2 * HEADER_W, 160, &st);
        assert_eq!(narrow.with_headers(true, &st), narrow, "too narrow for a column: unchanged");
    }

    /// On: tick t0 sits at the column's right edge, the two maps stay inverse, a press in the column is a header (the
    /// row) and no hit, and the clip right of it is the clip it was.
    #[test]
    fn striatracksthree_header_inset_geometry() {
        let (tl, _, _) = base();
        let st = EditorState::new(tl);
        let l = Layout::of(320, 160, &st).with_headers(true, &st);
        assert_eq!((l.left, l.x_of(l.t0)), (HEADER_W, HEADER_W as i64));
        for t in l.t0..l.t0 + 20 {
            assert_eq!(l.tick_at(l.x_of(t) as f64), t, "tick {t}");
        }
        let y1 = l.row_y(1) as f64 + 1.0;
        assert_eq!((l.header_at(5.0, y1), l.hit(&st.timeline, 5.0, y1)), (Some(1), Hit::None));
        assert_eq!(l.header_at(5.0, l.ruler_y as f64 + 1.0), None, "the ruler's corner is no header");
        assert_eq!(l.header_at(HEADER_W as f64, y1), None, "right of the column");
        let (x, y) = (l.x_of(2) as f64 + 0.5, l.row_y(0) as f64 + 1.0);
        assert_eq!(l.hit(&st.timeline, x, y), Hit::Clip(0, 0, 2));
        assert_eq!(Layout::of(320, 160, &st).header_at(5.0, y1), None, "no column, no header");
    }

    /// The label hook as a recorder: every `(text, x, clip)` call.
    struct Rec(Vec<(String, f32, (i32, i32))>);
    impl view::Text for Rec {
        fn text(&mut self, _c: &mut Canvas, s: &str, x: f32, _baseline: f32, clip: (i32, i32)) {
            self.0.push((s.to_string(), x, clip));
        }
    }

    /// Each row's channel word goes through the Text hook at x 4, clipped to the column; off, no call has that clip.
    #[test]
    fn striatracksthree_header_labels() {
        let (tl, _, _) = base();
        let st = EditorState::new(tl);
        let col = (0, HEADER_W as i32 - 1);
        let words = |l: Layout| {
            let mut rec = Rec(Vec::new());
            view::paint_in(&st, l, Order::Rgba, Some(&mut rec as &mut dyn view::Text), None, None);
            rec.0.into_iter().filter(|r| r.2 == col).map(|r| (r.0, r.1)).collect::<Vec<_>>()
        };
        let l = Layout::of(320, 160, &st);
        assert_eq!(words(l.with_headers(true, &st)), vec![("V".to_string(), 4.0), ("A".to_string(), 4.0)]);
        assert_eq!(words(l), vec![]);
    }
}
// ---- STRIAEXPORTPRESETSTHREE (LEDGER SR9021): THE export preset table lives in the shared core (named tail block) ----
#[test]
fn striaexportpresetsthree_table_lives_in_the_core() {
    use timeline_core::export_presets::{AAC_KBPS, PRESETS, preset_named, preset_words, scaled_size};
    assert_eq!(preset_words(), "web|archive|proxy");
    assert_eq!(PRESETS.iter().map(|p| p.words()).collect::<Vec<_>>(), ["web: h264 + aac crf=23 aq=10 scenecut=40", "archive: png + wav", "proxy: h264 + aac:64 crf=32 scale=1/2"]);
    assert_eq!(preset_named("gif"), None);
    assert_eq!(AAC_KBPS, 128);
    let kbps = |n: &str| preset_named(n).unwrap().aac_kbps();
    assert_eq!((kbps("web"), kbps("proxy"), kbps("archive")), (Some(128), Some(64), None));
    assert_eq!(scaled_size(1280, 720, 2), (640, 360));
    assert_eq!(scaled_size(5, 5, 2), (2, 2));
    assert_eq!(scaled_size(1280, 720, 1), (1280, 720));

}
// ---- STRIAXFORMKEYS (LEDGER SR9049): per-clip placement keyframes, their words and their EDL lines (named tail block) ----
mod striaxformkeys {
    use super::base;
    use timeline_core::edl::{self, EdlError};
    use timeline_core::editor::EditorState;
    use timeline_core::{Clip, EditError, XKeys, Xform};

    #[test]
    fn striaxformkeys_keys_interpolate_through_the_clamp() {
        let half = Xform { x: 500, y: 500, s: 500 };
        assert_eq!(XKeys::NONE.at(0), None, "no points: the static placement");
        let k = XKeys::NONE.with(10, half).unwrap().with(0, Xform::NONE).unwrap();
        assert_eq!(k.iter().map(|p| p.0).collect::<Vec<_>>(), vec![0, 10], "points sorted by tick");
        assert_eq!(k.at(-3), Some(Xform::NONE), "before the first point: held");
        assert_eq!(k.at(5), Some(Xform { x: 250, y: 250, s: 750 }), "linear between points");
        assert_eq!(k.at(99), Some(half), "after the last point: held");
        let mut full = XKeys::NONE;
        for t in 0..XKeys::MAX as i64 {
            full = full.with(t * 10, Xform::PIP).unwrap();
        }
        assert_eq!(full.len(), XKeys::MAX);
        assert_eq!(full.with(5, Xform::PIP), None, "a ninth point is refused");
        assert_eq!(full.with(10, Xform::NONE).map(|f| (f.len(), f.get(10))), Some((XKeys::MAX, Some(Xform::NONE))), "a point at a held tick is replaced");
        assert_eq!(full.without(5), None, "no point there");
        assert_eq!(full.without(10).map(|f| (f.len(), f.get(10), f.get(20))), Some((XKeys::MAX - 1, None, Some(Xform::PIP))));
        let (tl, a, _) = base();
        let k2 = XKeys::NONE.with(20, Xform::NONE).unwrap().with(30, half).unwrap();
        let mut c = Clip::new(a, 20, 40, 100);
        assert!(!c.placed(), "a new clip is not placed");
        c.xkeys = k2;
        assert!(c.placed());
        assert_eq!((c.src_tick(105), c.xform_at(105)), (25, Xform { x: 250, y: 250, s: 750 }), "points on source ticks");
        let t2 = tl.set_xkeys(0, 1, k2).unwrap();
        assert_eq!((t2.xform_at(0, 15), t2.xform_at(0, 10)), (Xform { x: 250, y: 250, s: 750 }, Xform::NONE), "the one lookup follows the points");
        assert_eq!(tl.set_xkeys(1, 0, k2), Err(EditError::Kind));
        assert_eq!(tl.set_xkeys(0, 9, k2), Err(EditError::NoClip));
    }

    #[test]
    fn striaxformkeys_key_words_one_undo_step_each() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        { let d = st.undo_depth(); assert_eq!(st.verb("pip key"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
        st.select(0, 1).unwrap();
        st.playhead = 10;
        assert_eq!(st.verb("pip key"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xkeys.get(20))), (1, Some(Some(Xform::NONE))));
        assert_eq!(st.verb("pip tl"), Some(Ok(())), "a keyed clip's placement word edits the point at the playhead");
        assert_eq!((st.undo_depth(), st.selected().map(|c| (c.xform, c.xkeys.get(20)))), (2, Some((Xform::NONE, Xform::corner("tl")))));
        st.playhead = 19;
        assert_eq!(st.verb("pip br"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xkeys.len())), (3, Some(2)));
        st.playhead = 14;
        assert_eq!(st.selected().map(|c| c.xform_at(14)), Some(Xform { x: 336, y: 336, s: 250 }), "linear between the points");
        assert_eq!(st.timeline.xform_at(0, 14), Xform { x: 336, y: 336, s: 250 });
        assert_eq!(st.verb("pip unkey"), Some(Err(EditError::XKey)), "no point at the playhead");
        assert_eq!(st.undo_depth(), 3, "a refused word commits nothing");
        st.playhead = 19;
        assert_eq!(st.verb("pip br"), Some(Ok(())), "the placement shown there again");
        assert_eq!(st.undo_depth(), 3, "the shown placement unchanged commits nothing");
        assert_eq!(st.verb("pip unkey"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xkeys.len())), (4, Some(1)));
        st.playhead = 30;
        assert_eq!(st.verb("pip key"), Some(Err(EditError::XKey)), "the playhead off the clip");
        assert_eq!(st.verb("pip tl"), Some(Err(EditError::XKey)));
        assert_eq!(st.verb("pip unkey all"), Some(Ok(())));
        assert_eq!((st.undo_depth(), st.selected().map(|c| c.xkeys.is_empty())), (5, Some(true)));
        assert_eq!(st.verb("pip unkey all"), Some(Err(EditError::XKey)), "no points to clear");
        assert_eq!(st.undo_depth(), 5);
        for _ in 0..5 {
            assert!(st.undo());
        }
        assert_eq!(st.timeline, tl);
        st.timeline.tracks[1].clips = tl.tracks[0].clips.clone();
        st.select(1, 0).unwrap();
        st.playhead = 0;
        assert_eq!(st.verb("pip key"), Some(Err(EditError::Kind)));
    }

    #[test]
    fn striaxformkeys_edl_xkey_round_trip_and_refusals() {
        let (tl, _, _) = base();
        let plain = edl::write(&tl, "T").unwrap();
        assert!(!plain.contains("XKEY"), "no points: the EDL as before");
        let k = XKeys::NONE.with(20, Xform::PIP).unwrap().with(29, Xform { x: 0, y: 0, s: 500 }).unwrap();
        let t2 = tl.set_xkeys(0, 1, k).unwrap();
        let text = edl::write(&t2, "T").unwrap();
        assert!(text.contains("* UNA XKEY 20 725 725 250\n* UNA XKEY 29 0 0 500\n"), "{text}");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back.tracks[0].clips[1].xkeys, k);
        assert_eq!(edl::write(&back, "T").unwrap(), text);
        for bad in ["* UNA XKEY 20 0 0 500", "* UNA XKEY 29 600 0 500", "* UNA XKEY 29 0 0", "* UNA XKEY -1 0 0 500"] {
            let t = text.replace("* UNA XKEY 29 0 0 500", bad);
            assert!(matches!(edl::parse(&t, 25), Err(EdlError::Syntax { .. })), "{bad}");
        }
        let lead = plain.replacen("\n001 ", "\n* UNA XKEY 0 0 0 500\n001 ", 1);
        assert!(lead != plain && matches!(edl::parse(&lead, 25), Err(EdlError::Syntax { .. })), "a point with no event above");
    }
}

// ---- STRIAOPACITYKEYS (LEDGER SR9048): the opacity point words through the one commit (named tail block) ----

/// `opacity-key <pct>` sets a point at the playhead on the selected clip under it as ONE undo step; the same point again
/// commits nothing; a bare word pins the clip's own value; `opacity-unkey` removes it; each refusal is named.
#[test]
fn striaopacitykeys_words_are_one_undo_step() {
    use timeline_core::OpacityKeys;
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    { let d = st.undo_depth(); assert_eq!(st.verb("opacity-key 50"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(0, 0).unwrap();
    st.seek(5);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("opacity-key 50"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys, OpacityKeys::NONE.with(5, 50).unwrap());
    assert_eq!(st.verb("opacity-key"), Some(Ok(())), "bare: the clip's own value at the playhead");
    assert_eq!(st.undo_depth(), d0 + 1, "the same point commits nothing");
    st.seek(0);
    assert_eq!(st.verb("opacity-key 0"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_at(2), 20, "linear between the points");
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_at(9), 50, "held after the last");
    for bad in ["opacity-key 101", "opacity-key half", "opacity-key 5 6", "opacity-unkey now"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::Opacity)), "{bad}");
    }
    st.seek(15);
    assert_eq!(st.verb("opacity-key 10"), Some(Err(EditError::OpacityKey)), "the selected clip is not under the playhead");
    st.seek(3);
    assert_eq!(st.verb("opacity-unkey"), Some(Err(EditError::OpacityKey)), "no point at the playhead");
    st.seek(0);
    let d1 = st.undo_depth();
    assert_eq!(st.verb("opacity-unkey"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d1 + 1);
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys, OpacityKeys::NONE.with(5, 50).unwrap());
    for t in 0..10 {
        st.seek(t);
        assert_eq!(st.verb("opacity-key 30").map(|r| r.is_ok()), Some(t < timeline_core::OPACITY_KEYS_MAX as i64 || t == 5), "tick {t}");
    }
    while st.undo_depth() > 0 {
        assert!(st.undo());
    }
    assert_eq!(st.timeline, tl);
}
// ---- STRIAXFORMKEYSNAV (LEDGER SR9069): the playhead to a clip's placement points and their marks (named tail block) ----
mod striaxformkeysnav {
    use super::base;
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Layout, Order, ROW_H, XKEY};
    use timeline_core::{EditError, Timeline, XKeys, Xform};

    /// Clip 1 of track 0 (B 20..30 at 10) with points on source ticks 22, 27 and 35 (35 lies past the clip's span).
    fn keyed() -> Timeline {
        let (tl, _, _) = base();
        let k = XKeys::NONE.with(22, Xform::PIP).unwrap().with(27, Xform::NONE).unwrap().with(35, Xform::PIP).unwrap();
        tl.set_xkeys(0, 1, k).unwrap()
    }

    #[test]
    fn striaxformkeysnav_point_ticks_shown_only() {
        let tl = keyed();
        let c = tl.tracks[0].clips[1];
        assert_eq!((c.point_tick(22), c.point_tick(35)), (12, 25), "the inverse of src_tick");
        assert_eq!(c.src_tick(c.point_tick(27)), 27);
        assert_eq!(c.point_ticks().collect::<Vec<_>>(), vec![12, 17], "a point outside the span is not shown");
        assert_eq!(tl.tracks[0].clips[0].point_ticks().count(), 0, "an unkeyed clip shows none");
    }

    #[test]
    fn striaxformkeysnav_nav_seeks_without_an_undo_step() {
        let tl = keyed();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("pip next"), Some(Err(EditError::NoClip)));
        st.playhead = ph;
        st.select(0, 1).unwrap();
        st.seek(10);
        assert_eq!(st.verb("pip prev"), Some(Err(EditError::NoPoint)), "no point before"); // SR10152: was XKey
        assert_eq!(st.playhead, 10);
        assert_eq!(st.verb("pip next"), Some(Ok(())));
        assert_eq!(st.playhead, 12);
        assert_eq!(st.verb("pip next"), Some(Ok(())));
        assert_eq!(st.playhead, 17);
        assert_eq!(st.verb("pip next"), Some(Err(EditError::NoPoint)), "the point past the span is not a stop"); // SR10152: was XKey
        assert_eq!(st.playhead, 17);
        assert_eq!(st.verb("pip prev"), Some(Ok(())));
        assert_eq!(st.playhead, 12);
        assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "view-only: no commit");
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("pip prev"), Some(Err(EditError::NoPoint)), "an unkeyed clip has no stops"); // SR10152: was XKey
    }

    #[test]
    fn striaxformkeysnav_paint_marks_only_keyed_clips() {
        let (tl0, _, _) = base();
        let plain = EditorState::new(tl0);
        let st = EditorState::new(keyed());
        let (w, h) = (400u32, 200u32);
        let a = view::paint(&plain, w, h, Order::Rgba, None, None);
        let b = view::paint(&st, w, h, Order::Rgba, None, None);
        let l = Layout::of(w, h, &st);
        let ym = l.row_y(0) + ROW_H as i64 / 2;
        let mut marked = Vec::new();
        for t in [12i64, 17] {
            let x = l.x_of(t);
            for y in ym - 3..ym + 4 {
                for xx in x - 1..x + 2 {
                    marked.push((y * w as i64 + xx) as usize * 4);
                }
            }
        }
        for &i in &marked {
            assert_eq!(&b[i..i + 4], &XKEY, "the mark's pixel at {i}");
        }
        for i in (0..a.len()).step_by(4) {
            if !marked.contains(&i) {
                assert_eq!(&a[i..i + 4], &b[i..i + 4], "outside the marks the paint is the unkeyed one at {i}");
            }
        }
        assert_ne!(a, b);
    }
}

// ---- STRIAHISTORYRIPPLE (LEDGER SR9072): a set edit's undo entry names its clip count (named tail block) ----

/// A set word over a set of more than one clip names its entry `<word> (<n> clips)` (`nudge+`, `lift`); a word that acts
/// on the primary only (`split`) and a set of one (`delete`) keep the bare word; undo / redo carry the counted names.
#[test]
fn striahistoryripple_set_words_carry_count() {
    use timeline_core::editor::{EditorState, HISTORY_N, SET_WORDS};
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.push(Clip::new(a, 40, 50, 30));
    tl.validate().unwrap();

    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.counted_word("nudge+"), "nudge+ (2 clips)");
    assert_eq!(st.counted_word("split"), "split");
    assert!(SET_WORDS.contains(&"drag move"));
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.set.len(), 2, "the set follows its clips");
    st.seek(15);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 split | 1 nudge +1 (2 clips)");
    assert!(st.undo());
    assert!(st.undo());
    assert_eq!(st.redo_history(HISTORY_N), vec![(1, Some("nudge +1 (2 clips)")), (2, Some("split"))]);
    assert!(st.redo());
    assert!(st.redo());
    assert_eq!(st.history_line(HISTORY_N), "history: 2 split | 1 nudge +1 (2 clips)");

    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.verb("lift"), Some(Ok(())));
    st.select(0, 0).unwrap();
    assert_eq!(st.counted_word("delete"), "delete");
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 delete | 1 lift (2 clips)");
}
// ---- STRIAXFORMKEYSEASE (LEDGER SR9070): the placement points' per-clip ease (named tail block) ----
mod striaxformkeysease {
    use super::base;
    use timeline_core::edl::{self, EdlError};
    use timeline_core::editor::EditorState;
    use timeline_core::{Ease, EditError, XKeys, Xform};

    #[test]
    fn striaxformkeysease_ease_curves_through_at() {
        let (a, b) = (Xform { x: 0, y: 0, s: 500 }, Xform { x: 500, y: 500, s: 500 });
        let k = XKeys::NONE.with(0, a).unwrap().with(10, b).unwrap();
        assert_eq!(k.ease(), Ease::Linear, "points start linear");
        let x_at = |k: XKeys, t: i64| k.at(t).map(|xf| xf.x);
        assert_eq!(x_at(k, 5), Some(250));
        for (e, mid, two) in [(Ease::In, 125, 19), (Ease::Out, 375, 179), (Ease::InOut, 250, 51)] {
            let ke = k.eased(e).unwrap();
            assert_eq!((ke.ease(), x_at(ke, 5), x_at(ke, 2)), (e, Some(mid), Some(two)), "{e:?}");
            assert_eq!((ke.at(-1), ke.at(20)), (Some(a), Some(b)), "held outside the points");
            assert_eq!(ke.at(5).map(|xf| (xf.y, xf.s)), Some((mid, 500)));
            assert!(ke.ok());
        }
        assert_eq!(XKeys::NONE.eased(Ease::In), None, "no points to ease");
        let one = XKeys::NONE.with(5, Xform::PIP).unwrap().eased(Ease::Out).unwrap();
        assert_eq!(one.without(5), Some(XKeys::NONE), "the last point gone takes its ease");
        assert_eq!(k.eased(Ease::Linear), Some(k));
        let far = XKeys::NONE.with(0, a).unwrap().with(4_000_000_000, b).unwrap().eased(Ease::InOut).unwrap();
        assert_eq!(x_at(far, 2_000_000_000), Some(250), "points far apart: no overflow");
    }

    #[test]
    fn striaxformkeysease_ease_word_one_undo_step() {
        let (tl, _, _) = base();
        let mut st = EditorState::new(tl.clone());
        let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
        assert_eq!(st.verb("pip ease"), Some(Err(EditError::NoClip)));
        st.playhead = ph;
        st.select(0, 1).unwrap();
        assert_eq!(st.verb("pip ease"), Some(Err(EditError::XKey)), "no points to ease");
        assert_eq!(st.undo_depth(), 0);
        st.playhead = 10;
        assert_eq!(st.verb("pip key"), Some(Ok(())));
        assert_eq!(st.verb("pip tl"), Some(Ok(())));
        st.playhead = 19;
        assert_eq!(st.verb("pip br"), Some(Ok(())));
        assert_eq!(st.undo_depth(), 3);
        let ease = |st: &EditorState| st.selected().map(|c| c.xkeys.ease());
        assert_eq!(st.verb("pip ease"), Some(Ok(())));
        assert_eq!((st.undo_depth(), ease(&st)), (4, Some(Ease::In)));
        assert_eq!(st.timeline.xform_at(0, 14), Xform { x: 163, y: 163, s: 250 }, "the one lookup reads the ease");
        for (d, e) in [(5, Ease::Out), (6, Ease::InOut), (7, Ease::Linear)] {
            assert_eq!(st.verb("pip ease"), Some(Ok(())));
            assert_eq!((st.undo_depth(), ease(&st)), (d, Some(e)));
        }
        assert_eq!(st.timeline.xform_at(0, 14), Xform { x: 336, y: 336, s: 250 }, "linear again: SR9049's value");
        assert_eq!(st.verb("pip ease inout"), Some(Ok(())));
        assert_eq!((st.undo_depth(), ease(&st)), (8, Some(Ease::InOut)));
        assert_eq!(st.verb("pip ease InOut"), Some(Ok(())), "the same curve again");
        assert_eq!(st.undo_depth(), 8, "the same curve commits nothing");
        assert_eq!(st.verb("pip ease sideways"), Some(Err(EditError::XKey)));
        assert_eq!(st.verb("pip ease in out"), Some(Err(EditError::XKey)));
        assert_eq!(st.undo_depth(), 8, "a refused word commits nothing");
        assert_eq!(st.verb("pip unkey all"), Some(Ok(())));
        assert_eq!((st.undo_depth(), ease(&st)), (9, Some(Ease::Linear)));
        assert_eq!(st.verb("pip ease"), Some(Err(EditError::XKey)));
        assert!(st.undo());
        assert_eq!(ease(&st), Some(Ease::InOut));
        let mut au = EditorState::new(tl.clone());
        au.timeline.tracks[1].clips = tl.tracks[0].clips.clone();
        au.select(1, 0).unwrap();
        assert_eq!(au.verb("pip ease"), Some(Err(EditError::Kind)));
    }

    #[test]
    fn striaxformkeysease_edl_xease_round_trip_and_refusals() {
        let (tl, _, _) = base();
        let plain = edl::write(&tl, "T").unwrap();
        let k = XKeys::NONE.with(20, Xform::PIP).unwrap().with(29, Xform { x: 0, y: 0, s: 500 }).unwrap();
        let lin = edl::write(&tl.set_xkeys(0, 1, k).unwrap(), "T").unwrap();
        assert!(!lin.contains("XEASE"), "linear: no line");
        let ke = k.eased(Ease::Out).unwrap();
        let text = edl::write(&tl.set_xkeys(0, 1, ke).unwrap(), "T").unwrap();
        assert!(text.contains("* UNA XKEY 29 0 0 500\n* UNA XEASE out\n"), "{text}");
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back.tracks[0].clips[1].xkeys, ke);
        assert_eq!(edl::write(&back, "T").unwrap(), text);
        for bad in ["* UNA XEASE linear", "* UNA XEASE sideways", "* UNA XEASE out\n* UNA XEASE in"] {
            let t = text.replace("* UNA XEASE out", bad);
            assert!(matches!(edl::parse(&t, 25), Err(EdlError::Syntax { .. })), "{bad}");
        }
        let early = text.replace("* UNA XEASE out\n", "").replace("* UNA XKEY 20 ", "* UNA XEASE out\n* UNA XKEY 20 ");
        assert!(early != text && matches!(edl::parse(&early, 25), Err(EdlError::Syntax { .. })), "an ease before any point");
        let lead = plain.replacen("\n001 ", "\n* UNA XEASE in\n001 ", 1);
        assert!(lead != plain && matches!(edl::parse(&lead, 25), Err(EdlError::Syntax { .. })), "an ease with no event above");
    }
}

// ---- STRIAKXFORMKEYS (LEDGER SR9073): the Player's placement follows the keys (named tail block) ----
mod striakxformkeys {
    use timeline_core::schedule::{Frac, Step, VideoMix};
    use timeline_core::{Clip, Crop, Kind, SizePolicy, SourceId, Timeline, TransitionKind, XKeys, Xform, xform_frame};

    const W: usize = 16;
    const H: usize = 8;
    const ONE: Frac = Frac { num: 1, den: 1 };

    /// V1 holds source A, V2 holds source B unplaced (static `Xform::NONE`) carrying the points `keys`.
    fn keyed(keys: XKeys) -> (Timeline, SourceId, SourceId) {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        let b = tl.add_source("B", 100);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
        tl.tracks[1].clips = vec![Clip::new(b, 0, 20, 0)];
        let tl = tl.set_xkeys(1, 0, keys).unwrap();
        tl.validate().unwrap();
        (tl, a, b)
    }

    /// The schedule's step for V2 at output tick `t` over V1 (STRIAOPACITY's Dissolve of the track below).
    fn step(a: SourceId, b: SourceId, t: i64) -> Step {
        Step { kind: Kind::Video, track: Some(1), src: Some(b), src_t: t, out_t: t, len: 1, seek: None, vmix: Some(VideoMix { kind: TransitionKind::Dissolve, src: Some(a), src_t: t, seek: None, t: ONE }), stack: timeline_core::schedule::NO_STACK }
    }

    fn frames() -> (Vec<[u8; 4]>, Vec<[u8; 4]>) {
        let under: Vec<[u8; 4]> = (0..W * H).map(|i| [i as u8, 10, 20, 255]).collect();
        let top: Vec<[u8; 4]> = (0..W * H).map(|i| [200, i as u8, 100, 255]).collect();
        (under, top)
    }

    /// The one rule both faces call (`place_step`, the kernel Player's `edl_mix` included) shows the keyed placement at
    /// each step's own tick: the points held before / after, linear between, and two points' frames differ.
    #[test]
    fn striakxformkeys_place_step_follows_keys() {
        let half = Xform { x: 0, y: 0, s: 500 };
        let keys = XKeys::NONE.with(0, Xform::PIP).unwrap().with(10, half).unwrap();
        let (tl, a, b) = keyed(keys);
        assert!(tl.tracks[1].clips[0].placed(), "a keyed clip with no static placement is placed");
        let (under, top) = frames();
        let mut shown = Vec::new();
        for t in [0, 5, 10, 15] {
            let xf = tl.xform_at(1, t);
            assert_eq!(xf, keys.at(t).unwrap(), "tick {t}: the points' placement");
            let want = xform_frame(&top, &under, W, H, Crop::NONE, SizePolicy::Letterbox, xf, ONE);
            let got = tl.place_step(&step(a, b, t), &under, &top, W, H);
            assert_eq!(got, Some(want), "tick {t}: the step's frame is the one composite at the keyed placement");
            shown.push(got.unwrap());
        }
        assert_eq!(tl.xform_at(1, 15), half, "after the last point: held");
        assert_ne!(shown[0], shown[2], "the two points show two rects");
        assert_eq!(shown[2], shown[3], "held after the last point");
        println!("striakxformkeys: place_step at ticks 0 5 10 15 follows {} points", keys.len());
    }

    /// A clip keyed to the whole frame is not placed at that tick: `place_step` is `None` and both faces mix as before.
    #[test]
    fn striakxformkeys_place_step_keyed_full_frame_is_none() {
        let (tl, a, b) = keyed(XKeys::NONE.with(0, Xform::NONE).unwrap());
        assert!(tl.tracks[1].clips[0].placed(), "the clip carries a point");
        let (under, top) = frames();
        assert_eq!(tl.place_step(&step(a, b, 5), &under, &top, W, H), None, "the whole frame: no placement");
    }
}

// ---- STRIAOPACITYKEYSFACE (LEDGER SR9085): the step on a keyed clip and the curve painted on the selection (named tail block) ----

/// V1's A[0,10)@0 with opacity points `pts` (source ticks, percent).
fn striaopacitykeysface_keyed(pts: &[(i64, u8)]) -> Timeline {
    let (mut tl, _, _) = base();
    let keys = pts.iter().fold(timeline_core::OpacityKeys::NONE, |k, &(t, p)| k.with(t, p).unwrap());
    tl.tracks[0].clips[0] = tl.tracks[0].clips[0].with_opacity_keys(keys);
    tl.validate().unwrap();
    tl
}

/// `opacity-` on a keyed clip under the playhead writes the point there at the curve's value - 10 as ONE undo step (the
/// static percent unchanged); `opacity+` replaces it; a keyed clip off the playhead is refused by name; an unkeyed clip
/// keeps SR958's road.
#[test]
fn striaopacitykeysface_step_writes_the_point_at_the_playhead() {
    use timeline_core::editor::EditorState;
    let tl = striaopacitykeysface_keyed(&[(2, 20), (8, 80)]);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(5);
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_at(5), 50);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    let c = st.timeline.tracks[0].clips[0];
    assert_eq!((c.opacity_at(5), c.opacity, c.opacity_keys.len()), (40, timeline_core::OPAQUE, 3), "a point inserted at the playhead");
    assert_eq!(st.verb("opacity+"), Some(Ok(())));
    let c = st.timeline.tracks[0].clips[0];
    assert_eq!((c.opacity_at(5), c.opacity_keys.len()), (50, 3), "the point at the playhead replaced");
    st.seek(15);
    let d1 = st.undo_depth();
    assert_eq!(st.verb("opacity-"), Some(Err(EditError::OpacityKey)), "the keyed clip is not under the playhead");
    assert_eq!(st.undo_depth(), d1);
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("opacity-"), Some(Ok(())));
    let b = st.timeline.tracks[0].clips[1];
    assert_eq!((b.opacity, b.opacity_keys.is_empty()), (90, true), "unkeyed: the static percent");
    while st.undo_depth() > 0 {
        assert!(st.undo());
    }
    assert_eq!(st.timeline, tl);
}

/// The primary selected keyed clip paints its points in `KEY_INK`; a flat 100 % curve paints only while selected (an
/// unselected keyed clip at 100 % is byte-identical to the unkeyed one); an unselected keyed body shades at its curve.
#[test]
fn striaopacitykeysface_curve_paints_on_the_selected_clip() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, KEY_INK, Layout, Order, ROW, ROW_H, clip_colour, opacity_colour};
    let (w, h) = (320u32, 160u32);
    let paint = |st: &EditorState| view::paint(st, w, h, Order::Rgba, None, None);
    let state = |tl: Timeline, sel: bool, ph: i64| {
        let mut st = EditorState::new(tl);
        if sel {
            st.select(0, 0).unwrap();
        }
        st.seek(ph);
        st
    };
    let (plain, a, _) = base();
    let flat = striaopacitykeysface_keyed(&[(2, 100), (8, 100)]);
    assert_eq!(paint(&state(flat.clone(), false, 0)), paint(&state(plain.clone(), false, 0)), "unselected, flat 100 %: byte-identical");
    assert_ne!(paint(&state(flat, true, 0)), paint(&state(plain.clone(), true, 0)), "selected: the curve paints");
    let keyed = striaopacitykeysface_keyed(&[(2, 20), (8, 80)]);
    let st = state(keyed.clone(), true, 0);
    let l = Layout::of(w, h, &st);
    let y1 = l.row_y(0) + ROW_H as i64;
    let (x, y) = (l.x_of(2), y1 - 3 - (ROW_H as i64 - 6) * 20 / 100);
    let px = paint(&st);
    let i = (y as usize * w as usize + x as usize) * 4;
    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], KEY_INK, "the 20 % point at tick 2");
    let st = state(keyed, false, 5);
    let l = Layout::of(w, h, &st);
    let (bx, by) = l.point(0, 5);
    let px = paint(&st);
    let i = (by as usize * w as usize + bx as usize) * 4;
    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], opacity_colour(clip_colour(a.0, Kind::Video), ROW[0], 50), "the body at its curve at the playhead");
}
// ---- STRIAKTITLESTYLE (LEDGER SR9100): a title contributes no colour to the export's pair (named tail block) ----
#[test]
fn striaktitlestyle_reels_colour_skips_titles() {
    use demux_core::colour::Colour;
    let col = |p: u8, t: u8| Colour { primaries: p, transfer: t, matrix: 1, full_range: Some(false), mastering: None, light: None };
    let (mut tl, a, b) = base(); // V1: A then B
    tl.sources[b.0 as usize].title = Some(String::from("Hello")); // B is a generated title: no file, no colour
    let by = move |id: SourceId| if id == a { Some(col(9, 16)) } else { None };
    assert_eq!(tl.reels_colour(by), (9, 16), "the media reel's pair; the title is skipped");
    tl.tracks[0].clips.retain(|c| c.src == b);
    assert_eq!(tl.reels_colour(by), (2, 2), "a title-only EDL states no pair");
}
// ---- STRIASEQFACE (LEDGER SR9088): a sequence reel's rate and length as one commit (named tail block) ----
#[test]
fn striaseqface_set_seq_rate_one_commit() {
    let (tl, a, _) = base();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.set_seq_rate(a, (12, 1), 120).unwrap();
    assert_eq!((st.timeline.sources[0].seq_rate, st.timeline.sources[0].duration), (Some((12, 1)), 120));
    assert_eq!(st.undo_depth(), 1, "one step for both");
    st.set_seq_rate(a, (12, 1), 120).unwrap();
    assert_eq!(st.undo_depth(), 1, "the same rate and length: no step");
    assert_eq!(st.set_seq_rate(a, (50, 1), 5), Err(EditError::OutOfSource), "A's clip [0,10) past a 5-tick reel");
    assert_eq!(st.set_seq_rate(SourceId(9), (12, 1), 10), Err(EditError::NoSource));
    assert_eq!(st.undo_depth(), 1, "refusals commit nothing");
    st.undo();
    assert_eq!(st.timeline, tl, "undo restores the rate and the length");

}
// ---- STRIAHISTORYNAMES (LEDGER SR9106): readable undo words with their amount (named tail block) ----

/// The glyph trims name the trim they commit (`]` -> `trim in +1`, `{` -> `trim out -1`), `mark-in` its amount, a selected
/// transition's `[` / `]` `transition -1` / `+1`; a bare cycle arms nothing and names its result (`size B fill`,
/// `kind W001`, `ease in`); a set word with its amount keeps its count and reads whole within `WORD_MAX`.
#[test]
fn striahistorynames_words_carry_amounts() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    use timeline_core::{SizePolicy, TransitionKind};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("]"), Some(Ok(())));
    assert_eq!(st.verb("{"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 trim out -1 | 1 trim in +1");
    st.seek(13);
    let want = format!("trim in {:+}", 13 - st.selected().unwrap().at);
    assert_eq!(st.entry_word("mark-in"), Some(want.clone()));
    assert_eq!(st.verb("mark-in"), Some(Ok(())));
    assert_eq!(st.history(1)[0].1, Some(want.as_str()));
    for bare in ["kind", "ease", "size"] {
        assert_eq!(st.entry_word(bare), None, "{bare}");
    }
    assert_eq!(st.entry_word("split").as_deref(), Some("split"));
    assert_eq!(st.verb("size"), Some(Ok(())));
    assert_eq!(st.history(1)[0].1, Some(format!("size B {}", SizePolicy::Letterbox.next().name()).as_str()));

    let tl2 = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let mut st = EditorState::new(tl2);
    st.select_transition(0, 0).unwrap();
    assert_eq!(st.entry_word("[").as_deref(), Some("transition -1"));
    assert_eq!(st.entry_word("]").as_deref(), Some("transition +1"));
    assert_eq!(st.verb("kind"), Some(Ok(())));
    assert_eq!(st.verb("ease"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 ease in | 1 kind W001");

    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!(st.counted_word("drag move +5"), "drag move +5 (2 clips)");
    let w = st.counted_word("drag move -1000");
    assert_eq!(w, "drag move -1000 (2 clips)");
    assert!(w.len() <= WORD_MAX);
}

// ---- STRIASEQIMPORT (LEDGER SR9122): a new source laid whole at the playhead as one commit (named tail block) ----
#[test]
fn striaseqimport_add_reel_one_commit() {
    let (tl, _, _) = base();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.seek(20);
    let id = st.add_reel("SHOT", 7, None, Some((12, 1))).unwrap();
    assert_eq!(id, SourceId(2), "the id is the index");
    let s = st.timeline.source(id).unwrap();
    assert_eq!((s.reel.as_str(), s.duration, s.seq_rate, s.title.clone()), ("SHOT", 7, Some((12, 1)), None));
    assert_eq!(st.timeline.tracks[0].clips[2], Clip::new(id, 0, 7, 20), "the whole reel at the playhead");
    assert_eq!(st.selection, Some((0, 2)), "the new clip selected");
    assert_eq!(st.undo_depth(), 1, "one step for the source and the clip");
    st.undo();
    assert_eq!(st.timeline, tl, "undo removes both");
    let mut audio = Timeline::new(25);
    audio.add_track(Kind::Audio);
    let mut st = timeline_core::editor::EditorState::new(audio.clone());
    assert_eq!(st.add_reel("SHOT", 7, None, None), Err(EditError::NoTrack));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (audio, 0), "refused: nothing committed");
}
// ---- STRIAPANSEEKPT (LEDGER SR9131): the nearest point tick and the pan point seek (named tail block) ----
use timeline_core::key_nav;

/// `key_nav`: the nearest tick strictly after / before the playhead, in any order, repeats fine; none that way `None`.
#[test]
fn striapanseekpt_key_nav_nearest_either_way() {
    assert_eq!(key_nav([0i64; 0], 5, true), None);
    assert_eq!(key_nav([0i64; 0], 5, false), None);
    let pts = [20i64, 7, 15, 7, 3];
    assert_eq!(key_nav(pts, 5, true), Some(7));
    assert_eq!(key_nav(pts, 5, false), Some(3));
    assert_eq!(key_nav(pts, 7, true), Some(15), "a point at the playhead is skipped");
    assert_eq!(key_nav(pts, 7, false), Some(3));
    assert_eq!(key_nav(pts, 20, true), None, "past the last");
    assert_eq!(key_nav(pts, 3, false), None, "before the first");
    assert_eq!(key_nav(pts, 0, true), Some(3));
    assert_eq!(key_nav(pts, 99, false), Some(20));
}

/// An audio clip B[20,40)@5 with pan points at source 18 (timeline 3, off the clip), 22 (7), 30 (15) and 35 (20).
fn striapanseekpt_keyed() -> Timeline {
    let (mut tl, _, b) = base();
    tl.tracks[1].clips = vec![Clip::new(b, 20, 40, 5)];
    tl.validate().unwrap();
    for s in [18, 22, 30, 35] {
        tl = tl.set_pan_key(1, 0, s, 64).unwrap();
    }
    tl
}

/// `pan next` / `pan prev` walk the SHOWN pan points (the one before the clip skipped); past the last / before the first
/// `NoPoint`; nothing selected `NoClip`; no undo step and the document unchanged throughout. `point next|prev` (every point
/// kind: this fixture carries pan points only) walk the same ticks.
#[test]
fn striapanseekpt_pan_prev_next_seek_view_only() {
    let tl = striapanseekpt_keyed();
    assert_eq!(tl.tracks[1].clips[0].pan_point_ticks().collect::<Vec<_>>(), vec![7, 15, 20]);
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("pan next"), Some(Err(EditError::NoClip)));
    st.select(1, 0).unwrap();
    st.seek(0);
    let d0 = st.undo_depth();
    let mut seen = Vec::new();
    while st.verb("pan next") == Some(Ok(())) {
        seen.push(st.playhead);
    }
    assert_eq!(seen, vec![7, 15, 20]);
    assert_eq!(st.verb("pan next"), Some(Err(EditError::NoPoint)), "past the last");
    assert_eq!(st.verb("pan prev"), Some(Ok(())));
    assert_eq!(st.playhead, 15);
    assert_eq!(st.verb("pan prev"), Some(Ok(())));
    assert_eq!(st.verb("pan prev"), Some(Err(EditError::NoPoint)), "the point before the clip is not shown");
    assert_eq!(st.playhead, 7);
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 15);
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 7);
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only");
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "an unkeyed clip");
    for bad in ["pan  next", "pan prev 1", "point", "points next"] {
        assert_ne!(st.verb(bad).map(|r| r.is_ok()), Some(true), "{bad}");
    }
}

// ---- STRIASEQHOLES (LEDGER SR9137): a sequence reel's hole policy as one commit (named tail block) ----
#[test]
fn striaseqholes_set_seq_holes_one_commit() {
    let (tl, a, _) = base();
    assert!(!tl.sources[0].seq_holes, "holes refused by default");
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.set_seq_holes(a, true).unwrap();
    assert!(st.timeline.sources[0].seq_holes);
    assert_eq!(st.undo_depth(), 1, "one step");
    st.set_seq_holes(a, true).unwrap();
    assert_eq!(st.undo_depth(), 1, "the same policy: no step");
    assert_eq!(st.set_seq_holes(SourceId(9), true), Err(EditError::NoSource));
    assert_eq!(st.undo_depth(), 1, "a refusal commits nothing");
    st.undo();
    assert_eq!(st.timeline, tl, "undo restores the policy");
}
// ---- STRIAPOINTNAVALL (LEDGER SR9150): one refusal for every point word, and the one source-to-timeline map (named tail block) ----

/// All four point words refuse "no point that way" with the ONE `EditError::NoPoint` at either end and on an unkeyed clip;
/// `pan-unkey` with no point there keeps its own `PanKey`; no undo step and the document unchanged.
#[test]
fn striapointnavall_one_refusal_every_word() {
    let tl = striapanseekpt_keyed();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    st.seek(20);
    for w in ["pan next", "point next"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NoPoint)), "{w} past the last");
        assert_eq!(st.playhead, 20, "{w} leaves the playhead");
    }
    st.seek(7);
    for w in ["pan prev", "point prev"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NoPoint)), "{w} before the first shown");
        assert_eq!(st.playhead, 7, "{w} leaves the playhead");
    }
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only");
    st.seek(10);
    assert_eq!(st.verb("pan-unkey"), Some(Err(EditError::PanKey)), "no point to clear keeps PanKey");
    st.select(0, 0).unwrap();
    for w in ["pan prev", "pan next", "point prev", "point next"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NoPoint)), "{w} on an unkeyed clip");
    }
    assert_eq!(format!("{}", EditError::NoPoint), "no point that way");
    assert_ne!(EditError::NoPoint, EditError::PanKey);
}

/// `Clip::shown_ticks` maps source ticks to the timeline (`at + (s - src_in)`), in their order, and drops the ones the clip
/// does not show; `pan_point_ticks` is that map over the pan points.
#[test]
fn striapointnavall_shown_ticks() {
    let tl = striapanseekpt_keyed();
    let c = tl.tracks[1].clips[0];
    assert_eq!(c.shown_ticks([30, 22, 18, 40, 39, 20]).collect::<Vec<_>>(), vec![15, 7, 24, 5]);
    assert_eq!(c.shown_ticks(core::iter::empty()).count(), 0);
    let pans: Vec<i64> = c.pan_keys.points().iter().map(|p| p.0).collect();
    assert_eq!(c.pan_point_ticks().collect::<Vec<_>>(), c.shown_ticks(pans).collect::<Vec<_>>());
    assert_eq!(Clip::new(SourceId(0), 0, 10, 0).shown_ticks([0, 9, 10, -1]).collect::<Vec<_>>(), vec![0, 9]);
}

// ---- STRIAKPOINTNAV (LEDGER SR9165): the kernel Player's K / L road on the shared words (named tail block) ----

/// The Player's sequence for a `K` / `L` press (vplay.rs `edit_key` -> `edit_seekpt`): seek to the shown frame's tick, select
/// the clip shown there, then `point next` / `point prev` through `EditorState::verb`. Each press walks one point (a second
/// press from the point it landed on finds the NEXT point, the reason the Player rounds its ms up), the document and the undo
/// depth never move, past either end the refusal the serial line prints is "no point that way", and no clip is `NoClip`.
#[test]
fn striakpointnav_kernel_road() {
    let tl = striapanseekpt_keyed();
    let mut st = EditorState::new(tl.clone());
    let d0 = st.undo_depth();
    st.seek(5);
    st.select(1, 0).unwrap();
    for want in [7, 15, 20] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, want);
        assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only at {want}");
    }
    let refused = st.verb("point next");
    assert_eq!(refused, Some(Err(EditError::NoPoint)), "past the last");
    assert_eq!(format!("{}", EditError::NoPoint), "no point that way");
    assert_eq!(st.playhead, 20, "a refusal leaves the playhead");
    for want in [15, 7] {
        assert_eq!(st.verb("point prev"), Some(Ok(())));
        assert_eq!(st.playhead, want);
    }
    assert_eq!(st.verb("point prev"), Some(Err(EditError::NoPoint)), "before the first shown");
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only throughout");
    st.deselect();
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead: it has no point that way"); // STRIANOSEL (SR1338)
}
// ---- STRIAOPACITYRATE (LEDGER SR9175): the one source-tick pair (named tail block) ----

/// `Clip::key_at` inverts `Clip::key_tick` both ways on V1's B[20,30)@10, and a point set at the playhead is stored on the
/// source tick the playhead shows, reads there and paints there (1x at this cut; the rated and reversed cases are owed
/// with the speed chain's fold, NLE-OPACITY-RATE-FOLD).
#[test]
fn striaopacityrate_key_at_inverts_key_tick() {
    let (tl, _, _) = base();
    let c = tl.tracks[0].clips[1];
    assert_eq!((c.src_in, c.src_out, c.at), (20, 30, 10));
    for k in c.src_in..c.src_out {
        assert_eq!(c.key_tick(c.key_at(k)), k, "source tick {k}");
    }
    for t in c.at..c.end() {
        assert_eq!(c.key_at(c.key_tick(t)), t, "timeline tick {t}");
    }
    let set = tl.set_opacity_key(&[(0, 1)], 13, Some(40)).unwrap();
    let c = set.tracks[0].clips[1];
    assert_eq!(c.opacity_keys.iter().collect::<Vec<_>>(), vec![(23, 40)]);
    assert_eq!((c.key_at(23), c.opacity_at(13)), (13, 40), "the point lands under the playhead");
    println!("striaopacityrate: key_at(key_tick(t)) == t over B[20,30)@10");
}

// ---- STRIAOPACITYEASE (LEDGER SR9192): how the opacity curve leaves each point (named tail block) ----

/// V1's A[0,10)@0 keyed (0,0),(8,80): halfway (tick 4) reads 40 linear, 0 held (80 at the next point), 20 in, 60 out, 40
/// inout; a leave moves with its point through `with` / `without`, and a freed slot is linear again (Eq canonical).
#[test]
fn striaopacityease_leave_shapes_the_curve() {
    use timeline_core::{Ease, OpacityKeys};
    let tl = striaopacitykeysface_keyed(&[(0, 0), (8, 80)]);
    let keys = tl.tracks[0].clips[0].opacity_keys;
    let at = |leave: Option<Ease>, t: i64| tl.tracks[0].clips[0].with_opacity_keys(keys.with_leave(0, leave).unwrap()).opacity_at(t);
    assert_eq!(at(Some(Ease::Linear), 4), 40, "linear: as before");
    assert_eq!((at(None, 4), at(None, 7), at(None, 8)), (0, 0, 80), "hold until the next point");
    assert_eq!((at(Some(Ease::In), 4), at(Some(Ease::Out), 4), at(Some(Ease::InOut), 4)), (20, 60, 40));
    assert_eq!(keys.leave_of(0), Some(Ease::Linear), "every point leaves linear by default");
    assert_eq!(keys.with_leave(3, None), None, "no point at 3");
    let eased = keys.with_leave(8, Some(Ease::In)).unwrap();
    let more = eased.with(4, 40).unwrap();
    assert_eq!((more.leave_of(4), more.leave_of(8)), (Some(Ease::Linear), Some(Ease::In)), "a new point is linear; the leave moved with its point");
    assert_eq!(more.without(4).unwrap(), eased, "removed again");
    assert_eq!(eased.without(8).unwrap(), keys.without(8).unwrap(), "a freed slot is linear");
    assert_eq!(eased.with(8, 50).unwrap().leave_of(8), Some(Ease::In), "a replaced point keeps its leave");
    assert_eq!(OpacityKeys::NONE.leave_of(0), Some(Ease::Linear));
    println!("striaopacityease: tick 4 linear 40, hold 0, in 20, out 60, inout 40");
}

/// `opacity-ease <leave>` on the point at the playhead is ONE undo step; the same leave again commits nothing; no
/// selection, no point at the playhead, a bare word, an unknown name or an extra word are refused and commit nothing.
#[test]
fn striaopacityease_word_one_commit() {
    use timeline_core::Ease;
    use timeline_core::editor::EditorState;
    let tl = striaopacitykeysface_keyed(&[(0, 0), (8, 80)]);
    let mut st = EditorState::new(tl.clone());
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.verb("opacity-ease hold"), Some(Err(EditError::NoClip)), "nothing selected");
    st.playhead = ph;
    st.select(0, 0).unwrap();
    st.seek(4);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("opacity-ease hold"), Some(Err(EditError::OpacityKey)), "no point at the playhead");
    st.seek(0);
    for bad in ["opacity-ease fast", "opacity-ease hold now"] { // STRIAOPACITYEASEFACE (SR9212): a bare word now cycles
        assert_eq!(st.verb(bad), Some(Err(EditError::OpacityKey)), "{bad:?}");
    }
    assert_eq!(st.undo_depth(), d0);
    assert_eq!(st.verb("opacity-ease linear"), Some(Ok(())), "already linear");
    assert_eq!(st.undo_depth(), d0, "nothing changed, nothing committed");
    assert_eq!(st.verb("opacity-ease HOLD"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    let c = st.timeline.tracks[0].clips[0];
    assert_eq!((c.opacity_keys.leave_of(0), c.opacity_at(4)), (None, 0));
    assert_eq!(st.verb("opacity-ease hold"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same leave again commits nothing");
    assert_eq!(st.verb("opacity-ease inout"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys.leave_of(0), Some(Ease::InOut));
    while st.undo_depth() > 0 {
        assert!(st.undo());
    }
    assert_eq!(st.timeline, tl);
    println!("striaopacityease: opacity-ease hold one commit, refusals commit nothing");
}

/// The selected V1 B[20,30)@10 keyed (20,20),(28,80): its first point (tick 10) paints the plain square while linear, a
/// flat 7 x 3 bar when held (ink at x - 3), a 5 x 5 plus when eased (ink at y - 2); `opacity-ease linear` paints as before.
#[test]
fn striaopacityease_point_shape() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, KEY_INK, Layout, ROW_H, Order};
    let (w, h) = (320u32, 160u32);
    let (mut tl, _, _) = base();
    let keys = [(20, 20), (28, 80)].iter().fold(timeline_core::OpacityKeys::NONE, |k, &(t, p)| k.with(t, p).unwrap());
    tl.tracks[0].clips[1] = tl.tracks[0].clips[1].with_opacity_keys(keys);
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    st.seek(15);
    let l = Layout::of(w, h, &st);
    let y1 = l.row_y(0) + ROW_H as i64;
    let (x, y) = (l.x_of(10), y1 - 3 - (ROW_H as i64 - 6) * 20 / 100);
    let ink = |px: &[u8], x: i64, y: i64| {
        let i = (y as usize * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]] == KEY_INK
    };
    // the words act at the point (tick 10); each paint is taken with the playhead at 15, off the point's column
    let word = |st: &mut EditorState, v: &str| {
        st.seek(10);
        let r = st.verb(v);
        st.seek(15);
        r
    };
    let linear = view::paint(&st, w, h, Order::Rgba, None, None);
    assert!(ink(&linear, x, y), "the point's square");
    assert!(!ink(&linear, x - 3, y) && !ink(&linear, x, y - 2), "a linear point is the plain square");
    assert_eq!(word(&mut st, "opacity-ease linear"), Some(Ok(())));
    assert_eq!(view::paint(&st, w, h, Order::Rgba, None, None), linear, "linear paints as before");
    assert_eq!(word(&mut st, "opacity-ease hold"), Some(Ok(())));
    let held = view::paint(&st, w, h, Order::Rgba, None, None);
    assert!(ink(&held, x - 3, y) && ink(&held, x + 3, y), "hold: the flat bar");
    assert_eq!(word(&mut st, "opacity-ease in"), Some(Ok(())));
    let eased = view::paint(&st, w, h, Order::Rgba, None, None);
    assert!(ink(&eased, x, y - 2) && ink(&eased, x - 2, y), "eased: the plus");
    println!("striaopacityease: linear square, hold bar, eased plus at x {x} y {y}");
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): the `clip-off` word and the dimmed body (named tail block) ----

/// `clip-off` switches the selection off as ONE undo step (a mixed set goes all off), again switches it back on; no
/// selection is `NoClip`; undo restores the timeline.
#[test]
fn striaclipdisable_toggle_is_one_commit() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    { let d = st.undo_depth(); assert_eq!(st.verb("clip-off"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("clip-off"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| c.off), st.undo_depth()), (Some(true), 1));
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("clip-off"), Some(Ok(())), "a mixed set");
    assert!(st.timeline.tracks[0].clips.iter().all(|c| c.off));
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(st.timeline, tl.set_off(&[(0, 0), (0, 1)], true).unwrap());
    assert_eq!(st.verb("clip-off"), Some(Ok(())), "all off: back on");
    assert_eq!(st.timeline, tl);
    assert!(st.undo());
    assert!(st.undo());
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("clip-off now"), None, "not the word");
}

/// An off clip's body paints as `view::off_colour` of its reel colour over the row colour; switched back on the paint
/// is byte for byte as before.
#[test]
fn striaclipdisable_off_body_is_dimmed() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Layout, Order, OFF_SHADE, ROW, clip_colour, off_colour, opacity_colour};
    let (tl, a, _) = base();
    let (w, h) = (320u32, 160u32);
    let paint = |tl: &Timeline| view::paint(&EditorState::new(tl.clone()), w, h, Order::Rgba, None, None);
    let l = Layout::of(w, h, &EditorState::new(tl.clone()));
    let (x, y) = l.point(0, 5);
    let at = |px: &[u8]| {
        let i = ((y as usize) * w as usize + x as usize) * 4;
        [px[i], px[i + 1], px[i + 2], px[i + 3]]
    };
    let before = paint(&tl);
    let reel = clip_colour(a.0, Kind::Video);
    let off = tl.set_off(&[(0, 0)], true).unwrap();
    assert_eq!(at(&paint(&off)), opacity_colour(reel, ROW[0], OFF_SHADE));
    assert_ne!(off_colour(reel, ROW[0], true), reel);
    assert_eq!(off_colour(reel, ROW[0], false), reel);
    assert_eq!(paint(&off.set_off(&[(0, 0)], false).unwrap()), before, "back on: byte-identical");
}
// ---- STRIACLIPSWAP (LEDGER SR9204): the neighbour swap op and its words through the one commit (named tail block) ----

/// A[0,10)@0 at -6 dB and B[20,26)@12 trade order inside their span 0..18: B starts at 0, the 2-tick gap stays between
/// them, A keeps its gain; swapping back is the original; no neighbour and a transitioned pair are refused by name.
#[test]
fn striaclipswap_swap_keeps_span_gap_and_fields() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0).gained(-600), Clip::new(b, 20, 26, 12)];
    g.validate().unwrap();
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 26, 0), Clip::new(a, 0, 10, 8).gained(-600)]);
    assert_eq!(s.end(), g.end(), "the pair keeps its span");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    assert_eq!(g.swap_clips(0, 1), Err(EditError::Swap), "no clip after the last");
    assert_eq!(g.swap_clips(0, 2), Err(EditError::NoClip));
    assert_eq!(g.swap_clips(5, 0), Err(EditError::NoTrack));
    let x = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(x.swap_clips(0, 0).map(|s| s.tracks[0].transitions[0].at), Ok(10), "STRIACLIPSWAPKEYS (SR9246): a transition on the pair's cut is carried");
    println!("striaclipswap: B[20,26)@0, A[0,10)@8 over span 0..18");
}

/// `swap-next` / `swap-prev` are ONE undo step each and the selection follows the moved clip; nothing selected is
/// `NoClip`, no neighbour and a set of two are `Swap`.
#[test]
fn striaclipswap_words_are_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection), (d0 + 1, Some((0, 1))));
    assert_eq!(st.timeline, tl.swap_clips(0, 0).unwrap());
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::Swap)), "the moved clip is last now");
    assert_eq!(st.verb("swap-prev"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection), (d0 + 2, Some((0, 0))));
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("swap-prev"), Some(Err(EditError::Swap)), "no clip before the first");
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::Swap)), "a block of two with no clip after it");
    assert!(st.undo());
    assert_eq!(st.timeline, tl.swap_clips(0, 0).unwrap());
    println!("striaclipswap: swap-next then swap-prev, two undo steps");
}
// ---- STRIARAZORALL (LEDGER SR9205): `split-all` / `split-sel` cut several tracks at the playhead in one commit (named tail block) ----

/// stria's synth cut list on V1 and A1 alike: A[13,23)@0, B[0,10)@10, A[23,33)@25 (a gap at 20..25).
fn striarazorall_base() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    tl.validate().unwrap();
    tl
}

/// `split-all` at 12 cuts both tracks through the one split op as ONE undo step; the right halves are the selection;
/// undo puts the cut list back. `split_many` is `split` per track on the running value.
#[test]
fn striarazorall_split_all_cuts_every_track() {
    use timeline_core::editor::EditorState;
    let tl = striarazorall_base();
    assert_eq!(tl.split_many(&[1, 0, 1], 12).unwrap(), tl.split(0, 12).unwrap().split(1, 12).unwrap());
    assert_eq!(tl.split_many(&[], 12), Err(EditError::NoClip));
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    assert_eq!(st.verb("split-all"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    let b = SourceId(1);
    for k in 0..2 {
        assert_eq!(st.timeline.tracks[k].clips.len(), 4);
        assert_eq!(st.timeline.tracks[k].clips[1..3], [Clip::new(b, 0, 2, 10), Clip::new(b, 2, 10, 12)]);
    }
    assert_eq!((st.selection, st.set.clone()), (Some((0, 2)), vec![(0, 2), (1, 2)]));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striarazorall: split-all at 12 -> 4 clips on each track, selection {:?}", st.set);
}

/// Nothing strictly under the playhead (a gap at 22, a cut at 10) is `NoClip` with nothing changed and no undo step;
/// a dissolve on V1's cut at 10 (dur 4) makes the cut at 12 refuse (`Handle`: the incoming would be 2 ticks), and the
/// whole word refuses with nothing changed.
#[test]
fn striarazorall_refusals_change_nothing() {
    use timeline_core::editor::EditorState;
    use timeline_core::TransitionKind;
    let tl = striarazorall_base();
    let mut st = EditorState::new(tl.clone());
    for ph in [22, 10] {
        st.seek(ph);
        assert_eq!(st.verb("split-all"), Some(Err(EditError::NoClip)), "at {ph}");
        assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    }
    let x = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    let mut st = EditorState::new(x.clone());
    st.seek(12);
    assert_eq!(st.verb("split-all"), Some(Err(EditError::Handle)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &x));
    println!("striarazorall: gap / cut -> NoClip; inside a dissolve -> Handle, unchanged");
}

/// `split-sel` cuts only the selected clips under the playhead: (1,1) selected at 12 cuts A1 alone and selects its right
/// half; a selected clip not under the playhead (or no selection) is `NoClip`.
#[test]
fn striarazorall_split_sel_cuts_the_selection() {
    use timeline_core::editor::EditorState;
    let tl = striarazorall_base();
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    assert_eq!(st.verb("split-sel"), Some(Err(EditError::NoClip)), "no selection");
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("split-sel"), Some(Err(EditError::NoClip)), "A[13,23)@0 is not under 12");
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("split-sel"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len()), (3, 4));
    assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((1, 2)), vec![(1, 2)], 1));
    println!("striarazorall: split-sel on (1,1) at 12 cuts A1 only");
}
// ---- STRIACLIPFIND (LEDGER SR9211): find selects a reel's clips and steps the playhead through them (named tail block) ----

/// `find a` on V1 + A1 holding A[13,23)@0, B[0,10)@10, A[23,33)@25 selects the four A clips (case-insensitive), the
/// primary the first at or after the playhead; each repeat steps in `(at, track, idx)` order and wraps; from tick 12 the
/// target is the first A at or after it; no match changes nothing; the timeline and the undo stack never move.
#[test]
fn striaclipfind_selects_and_steps() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    assert_eq!(tl.find_reel("a"), vec![(0, 0), (1, 0), (0, 2), (1, 2)]);
    assert_eq!(tl.find_reel(""), vec![]);
    let mut st = EditorState::new(tl.clone());
    let d0 = st.undo_depth();
    assert_eq!(st.find("a", false).1, 4);
    assert_eq!(st.set, vec![(0, 0), (0, 2), (1, 0), (1, 2)]);
    assert_eq!((st.selection, st.playhead), (Some((0, 0)), 0));
    for want in [((1, 0), 0), ((0, 2), 25), ((1, 2), 25), ((0, 0), 0)] {
        assert_eq!(st.find("a", false).1, 4);
        assert_eq!((st.selection, st.playhead), (Some(want.0), want.1), "a repeat steps to the next match");
    }
    st.seek(12);
    assert_eq!(st.find("A", false).1, 4);
    assert_eq!((st.selection, st.playhead), (Some((0, 2)), 25), "a fresh playhead: the first match at or after it");
    st.select(0, 1).unwrap();
    st.seek(3);
    assert_eq!(st.find("zz", false).1, 0);
    assert_eq!((st.selection, st.set.clone(), st.playhead), (Some((0, 1)), vec![(0, 1)], 3), "no match: nothing moves");
    assert_eq!(st.find("b", false).1, 2);
    assert_eq!((st.selection, st.playhead), (Some((0, 1)), 10));
    assert_eq!((st.timeline == tl, st.undo_depth()), (true, d0), "view-only: no edit, no undo step");
    println!("striaclipfind: find a -> 4, steps (1,0)@0 (0,2)@25 (1,2)@25 wrap; zz -> 0");
}
// ---- STRIACLIPLABEL (LEDGER SR9203): the label words, the select by label and the stripe (named tail block) ----

/// `label red` gives every selected clip label 2 as ONE undo step (the same word again commits nothing); a bare `label`
/// steps the primary's label (pink -> none); every refusal is named; `validate` refuses a label past the palette.
#[test]
fn striacliplabel_word_one_commit_and_cycle() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    { let d = st.undo_depth(); assert_eq!(st.verb("label red"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    st.select_all();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("label red"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "one commit for the whole selection");
    assert!(st.timeline.tracks[0].clips.iter().all(|c| c.label == 2));
    assert_eq!(st.verb("label RED"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "already red: nothing commits");
    assert_eq!(st.verb("label"), Some(Ok(())));
    assert!(st.timeline.tracks[0].clips.iter().all(|c| c.label == 3), "bare label steps red -> yellow");
    assert_eq!(st.verb("label 8"), Some(Ok(())));
    assert_eq!(st.verb("label"), Some(Ok(())));
    assert!(st.timeline.tracks[0].clips.iter().all(|c| c.label == 0), "pink -> none");
    assert_eq!(st.verb("label 9"), Some(Err(EditError::Label)));
    assert_eq!(st.verb("label mauve"), Some(Err(EditError::Label)));
    assert_eq!(st.verb("label red blue"), Some(Err(EditError::Label)));
    while st.undo_depth() > 0 {
        assert!(st.undo());
    }
    assert_eq!(st.timeline, tl);
    assert_eq!(timeline_core::clip_label("none"), Some(0));
    assert_eq!(timeline_core::clip_label("Pink"), Some(8));
    let mut bad = tl.clone();
    bad.tracks[0].clips[0] = bad.tracks[0].clips[0].with_label(9);
    assert_eq!(bad.validate(), Err(EditError::Label));
    assert_eq!(tl.set_label(&[(0, 0)], 9), Err(EditError::Label));
    println!("striacliplabel: label red one commit, bare label cycles, 9 / mauve refused");
}

/// `select-label <name>` selects every clip with that label and pushes no undo step and leaves the timeline as it was;
/// a label no clip carries is `NoClip` with the selection unchanged; a bare `select-label` is `Label`.
#[test]
fn striacliplabel_select_label_is_view_only() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_label(&[(0, 1)], 5).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-label cyan"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 1)), vec![(0, 1)], 0));
    assert_eq!(st.timeline, tl, "view-only");
    assert_eq!(st.verb("select-label none"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0)], "the unlabelled clip");
    assert_eq!(st.verb("select-label red"), Some(Err(EditError::NoClip)));
    assert_eq!(st.set, vec![(0, 0)], "unchanged");
    assert_eq!(st.verb("select-label"), Some(Err(EditError::NoLabel))); // STRIACLIPLABELMORE (SR9227): bare = the primary's label; (0, 0) has none
    assert_eq!(st.undo_depth(), 0);
    println!("striacliplabel: select-label cyan -> [(0, 1)], no undo step");
}

/// A labelled clip paints a `CLIP_LABEL_RGBA` stripe at the top of its body; label 0 paints byte-identical to a clip
/// that never had one.
#[test]
fn striacliplabel_stripe_paints_only_when_labelled() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, CLIP_LABEL_RGBA, Layout, Order};
    let (w, h) = (320u32, 160u32);
    let paint = |tl: &Timeline| view::paint(&EditorState::new(tl.clone()), w, h, Order::Rgba, None, None);
    let (plain, _, _) = base();
    let none = plain.set_label(&[(0, 0)], 0).unwrap();
    assert_eq!(paint(&none), paint(&plain), "label 0: byte-identical");
    let red = plain.set_label(&[(0, 0)], 2).unwrap();
    let px = paint(&red);
    assert_ne!(px, paint(&plain));
    let st = EditorState::new(red.clone());
    let l = Layout::of(w, h, &st);
    let (x, y) = (l.x_of(5), l.row_y(0) + 3);
    let i = (y as usize * w as usize + x as usize) * 4;
    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], CLIP_LABEL_RGBA[1], "red stripe at the body's top");
    let below = ((y + 3) as usize * w as usize + x as usize) * 4;
    assert_eq!(px[below..below + 4], paint(&plain)[below..below + 4], "under the stripe the body is unchanged");
    println!("striacliplabel: red stripe at ({x}, {y})");
}

// ---- STRIAOPACITYEASEFACE (LEDGER SR9212): the bare ease word cycles; the key note and the label carry the leave (named tail block) ----

/// A bare `opacity-ease` on the point at the playhead walks hold, in, out, inout, linear, ONE undo step each; off a point
/// it is refused `OpacityKey`, with nothing selected `NoClip`, and neither commits; undo restores the timeline.
#[test]
fn striaopacityeaseface_bare_cycles() {
    use timeline_core::Ease;
    use timeline_core::editor::EditorState;
    let tl = striaopacitykeysface_keyed(&[(0, 0), (8, 80)]);
    let mut st = EditorState::new(tl.clone());
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.verb("opacity-ease"), Some(Err(EditError::NothingUnder)), "nothing selected");
    st.playhead = ph;
    st.select(0, 0).unwrap();
    st.seek(4);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("opacity-ease"), Some(Err(EditError::OpacityKey)), "no point at the playhead");
    assert_eq!(st.undo_depth(), d0);
    st.seek(0);
    for (n, want) in [None, Some(Ease::In), Some(Ease::Out), Some(Ease::InOut), Some(Ease::Linear)].into_iter().enumerate() {
        assert_eq!(st.verb("opacity-ease"), Some(Ok(())));
        assert_eq!(st.undo_depth(), d0 + n + 1, "one undo step each");
        assert_eq!(st.timeline.tracks[0].clips[0].opacity_keys.leave_of(0), want);
    }
    while st.undo_depth() > 0 {
        assert!(st.undo());
    }
    assert_eq!(st.timeline, tl);
    println!("striaopacityeaseface: bare opacity-ease walks hold in out inout linear");
}

/// `opacity_key_note` names the point at the playhead with its leave only when not linear; `leave_at` reads the
/// segment the tick is in (linear outside); `leave_label` appends a leave that is not linear; `next_leave` cycles.
#[test]
fn striaopacityeaseface_note_and_label() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::leave_label;
    use timeline_core::{Ease, next_leave};
    let mut st = EditorState::new(striaopacitykeysface_keyed(&[(0, 0), (8, 80)]));
    st.select(0, 0).unwrap();
    st.seek(0);
    assert_eq!(st.opacity_key_note(), "opacity key: 0 % at 0");
    assert_eq!(st.verb("opacity-ease hold"), Some(Ok(())));
    assert_eq!(st.opacity_key_note(), "opacity key: 0 % at 0 hold");
    let k = st.timeline.tracks[0].clips[0].opacity_keys;
    assert_eq!((k.leave_at(0), k.leave_at(4), k.leave_at(8), k.leave_at(-1), k.leave_at(20)), (None, None, Some(Ease::Linear), Some(Ease::Linear), Some(Ease::Linear)));
    assert_eq!(leave_label(String::from("A 40%"), None), "A 40% hold");
    assert_eq!(leave_label(String::from("A"), Some(Ease::InOut)), "A inout");
    assert_eq!(leave_label(String::from("A 40%"), Some(Ease::Linear)), "A 40%");
    let mut l = Some(Ease::Linear);
    let walk: Vec<_> = (0..5).map(|_| { l = next_leave(l); l }).collect();
    assert_eq!(walk, vec![None, Some(Ease::In), Some(Ease::Out), Some(Ease::InOut), Some(Ease::Linear)]);
    println!("striaopacityeaseface: note {:?}", st.opacity_key_note());
}
// ---- STRIASELECTFWD (LEDGER SR9216): view words that build a selection from the playhead or the track (named tail block) ----

/// Two video tracks: V1 A[0,10)@0, A[10,20)@10, A[20,30)@20; V2 B[0,10)@5, B[10,20)@20.
fn striaselectfwd_state() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10), Clip::new(a, 20, 30, 20)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 5), Clip::new(b, 10, 20, 20)];
    timeline_core::editor::EditorState::new(tl)
}

/// `select-fwd` / `select-back` / `select-track` on the primary's track, and on every track with nothing selected; the
/// picks go through `select_many` (the primary its first pick); no undo step, the timeline untouched.
#[test]
fn striaselectfwd_words_select_from_the_playhead_or_the_track() {
    let mut st = striaselectfwd_state();
    let tl = st.timeline.clone();
    let d0 = st.undo_depth();
    st.seek(10);
    assert_eq!(st.verb("select-fwd"), Some(Ok(())), "nothing selected: every track");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1), (0, 2), (1, 1)], Some((0, 1))));
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("select-fwd"), Some(Ok(())), "V2's clips from 10 on: B@5 started before");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 1)], Some((1, 1))));
    st.select(0, 2).unwrap();
    st.seek(20);
    assert_eq!(st.verb("select-back"), Some(Ok(())), "V1's clips ending at or before 20");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (0, 1)], Some((0, 0))));
    assert_eq!(st.verb("select-track"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2)]);
    st.deselect();
    assert_eq!(st.verb("select-back"), Some(Ok(())), "every track: B@5 ends at 15");
    assert_eq!(st.set, vec![(0, 0), (0, 1), (1, 0)]);
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, d0), "a view word: no commit");
    println!("striaselectfwd: fwd / back / track select through select_many, no undo step");
}

/// Nothing matching is refused by name with the selection left as it was; `select-track` with nothing selected is
/// `NoClip`; a word with an extra argument is not one of these words.
#[test]
fn striaselectfwd_refusals_leave_the_selection() {
    let mut st = striaselectfwd_state();
    st.select(1, 0).unwrap();
    st.seek(25);
    assert_eq!(st.verb("select-fwd"), Some(Err(EditError::Select)), "no V2 clip starts at or after 25");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0)], Some((1, 0))));
    st.seek(0);
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("select-back"), Some(Err(EditError::Select)), "no V1 clip ends at or before 0");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1)], Some((0, 1))));
    st.deselect();
    assert_eq!(st.verb("select-track"), Some(Err(EditError::NoClip)));
    assert!(st.set.is_empty() && st.selection.is_none());
    assert_eq!(st.verb("select-fwd 3"), None);
    assert_eq!(EditError::Select.to_string(), "no clip to select there (from the playhead on the track, or every track)");
    println!("striaselectfwd: refusals by name, the selection kept");
}
// ---- STRIATOPTAIL (LEDGER SR9213): top / tail to the playhead through the four trim ops (named tail block) ----

/// The face fixture's cut list on V1 (A 13..23 at 0, B 0..10 at 10, A 23..33 at 25), and an A1 copy when `audio`.
fn striatoptail_state(audio: bool) -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    if audio {
        tl.add_track(Kind::Audio);
    }
    for t in 0..tl.tracks.len() {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    timeline_core::editor::EditorState::new(tl)
}

/// Each word is its trim op at the source tick under the playhead (13 shows B's 3), one undo step each.
#[test]
fn striatoptail_words_are_the_trim_ops() {
    let tl0 = striatoptail_state(false).timeline;
    let want = [
        ("top", tl0.trim_in(0, 1, 3).unwrap()),
        ("tail", tl0.trim_out(0, 1, 3).unwrap()),
        ("top-ripple", tl0.ripple_trim_in(0, 1, 3).unwrap()),
        ("tail-ripple", tl0.ripple_trim_out(0, 1, 3).unwrap()),
    ];
    for (w, tl) in want {
        let mut st = striatoptail_state(false);
        st.select(0, 1).unwrap();
        st.seek(13);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, tl, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, 13, Some((0, 1))), "{w}");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "{w}: one undo step");
    }
    let c = |w: &str, i: usize| {
        let mut st = striatoptail_state(false);
        st.seek(13);
        let _ = st.verb(w);
        st.timeline.tracks[0].clips[i]
    };
    assert_eq!((c("top", 1).src_in, c("top", 1).at), (3, 13));
    assert_eq!((c("tail", 1).src_out, c("tail", 2).at), (3, 25));
    assert_eq!((c("top-ripple", 1).at, c("top-ripple", 2).at), (10, 22));
    assert_eq!((c("tail-ripple", 1).src_out, c("tail-ripple", 2).at), (3, 18));
    println!("striatoptail: at 13 top / tail / top-ripple / tail-ripple are trim_in / trim_out / ripple_trim_in / ripple_trim_out at 3");
}

/// Nothing selected: every clip the playhead is strictly inside, on every track, in ONE commit.
#[test]
fn striatoptail_no_selection_takes_every_track() {
    let mut st = striatoptail_state(true);
    st.seek(15);
    assert_eq!(st.verb("top"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    for t in 0..2 {
        assert_eq!(st.timeline.tracks[t].clips[1], Clip::new(SourceId(1), 5, 10, 15), "track {t}");
    }
    println!("striatoptail: no selection at 15 -> B[5,10)@15 on both tracks, one undo step");
}

/// Refused by name, nothing changed: the playhead on a cut, in a gap, or under no selected clip.
#[test]
fn striatoptail_refusals_change_nothing() {
    for (pick, ph) in [(None, 10), (None, 22), (Some((0, 0)), 13)] {
        let mut st = striatoptail_state(true);
        if let Some((t, i)) = pick {
            st.select(t, i).unwrap();
        }
        st.seek(ph);
        let tl0 = st.timeline.clone();
        for w in ["top", "tail", "top-ripple", "tail-ripple"] {
            assert_eq!(st.verb(w), Some(Err(EditError::NoClip)), "{w} at {ph}");
            assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "{w} at {ph}");
        }
    }
    println!("striatoptail: at 10 (a cut), 22 (a gap), 13 with A selected -> {}", EditError::NoClip);
}
// ---- STRIAFINDNEXT (LEDGER SR9225): find walks the same matches backward and names the target's ordinal (named tail block) ----

/// On the STRIACLIPFIND fixture (V1 + A1 holding A[13,23)@0, B[0,10)@10, A[23,33)@25) the walk order of `a` is
/// (0,0)@0 (1,0)@0 (0,2)@25 (1,2)@25: forward the first is ordinal 1; a backward repeat wraps to the fourth, then the
/// third; from tick 12 a fresh backward target is the last at or before it, (1,0)@0, ordinal 2; no match is (0, 0).
#[test]
fn striafindnext_back_steps_and_ordinals() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    let mut st = EditorState::new(tl.clone());
    let d0 = st.undo_depth();
    assert_eq!(st.find("a", false), (1, 4));
    assert_eq!((st.selection, st.playhead), (Some((0, 0)), 0));
    assert_eq!(st.find("a", true), (4, 4));
    assert_eq!((st.selection, st.playhead), (Some((1, 2)), 25), "back from the first wraps to the last");
    assert_eq!(st.find("a", true), (3, 4));
    assert_eq!((st.selection, st.playhead), (Some((0, 2)), 25));
    assert_eq!(st.find("a", false), (4, 4));
    assert_eq!(st.selection, Some((1, 2)));
    st.seek(12);
    assert_eq!(st.find("a", true), (2, 4));
    assert_eq!((st.selection, st.playhead), (Some((1, 0)), 0), "a fresh playhead: the last match at or before it");
    assert_eq!(st.find("zz", true), (0, 0));
    assert_eq!((st.selection, st.playhead), (Some((1, 0)), 0), "no match: nothing moves");
    assert_eq!((st.timeline == tl, st.undo_depth()), (true, d0), "view-only: no edit, no undo step");
    println!("striafindnext: a fwd 1/4, back 4/4 3/4, fwd 4/4, back from 12 -> 2/4; zz -> (0, 0)");
}
// ---- STRIARAZORKEYS (LEDGER SR9223): `split-marks` cuts every track at the export marks in one commit (named tail block) ----

/// Marks (12, 28) on SR9205's base (A[13,23)@0, B[0,10)@10, A[23,33)@25 on V1 and A1): one undo step cuts both tracks at
/// both marks (5 clips each) and selects the clips between; undo puts it back. Marks (5, 22): 22 falls in the gap and is
/// skipped. The in mark alone cuts there and selects every clip from it on.
#[test]
fn striarazorkeys_split_marks_cuts_and_selects() {
    use timeline_core::editor::EditorState;
    let base = striarazorall_base();
    let tl = base.set_marks((Some(12), Some(28))).unwrap();
    assert_eq!(tl.split_marks().unwrap(), tl.split_many(&[0, 1], 12).unwrap().split_many(&[0, 1], 28).unwrap());
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("split-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    let (a, b) = (SourceId(0), SourceId(1));
    for k in 0..2 {
        assert_eq!(st.timeline.tracks[k].clips.len(), 5);
        assert_eq!(st.timeline.tracks[k].clips[2..4], [Clip::new(b, 2, 10, 12), Clip::new(a, 23, 26, 25)]);
    }
    assert_eq!((st.selection, st.set.clone()), (Some((0, 2)), vec![(0, 2), (0, 3), (1, 2), (1, 3)]));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    let mut st = EditorState::new(base.set_marks((Some(5), Some(22))).unwrap());
    assert_eq!(st.verb("split-marks"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len()), (4, 4));
    assert_eq!(st.set, vec![(0, 1), (0, 2), (1, 1), (1, 2)]);
    let mut st = EditorState::new(base.set_marks((Some(12), None)).unwrap());
    assert_eq!(st.verb("split-marks"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 2), (0, 3), (1, 2), (1, 3)]);
    println!("striarazorkeys: split-marks (12, 28) -> 5 clips on each track, selection {:?}", st.set);
}

/// No mark is `NoMarks`; marks on a cut (10) and a clip's start after a gap (25) cut nothing (`NoClip`); a dissolve on
/// V1's cut at 10 makes the cut at 12 refuse (`Handle`) and the whole word with it: nothing changed, no undo step.
#[test]
fn striarazorkeys_split_marks_refusals() {
    use timeline_core::editor::EditorState;
    use timeline_core::TransitionKind;
    let base = striarazorall_base();
    let x = base.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap().set_marks((Some(12), Some(28))).unwrap();
    for (tl, e) in [
        (base.clone(), EditError::NoMarks(timeline_core::Unmarked::Both)),
        (base.set_marks((Some(10), Some(25))).unwrap(), EditError::NoClip),
        (x, EditError::Handle),
    ] {
        let mut st = EditorState::new(tl.clone());
        assert_eq!(st.verb("split-marks"), Some(Err(e)));
        assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    }
    println!("striarazorkeys: no marks -> NoMarks; on cuts -> NoClip; inside a dissolve -> Handle, unchanged");
}
// ---- STRIACLIPOFFMORE (LEDGER SR9219): the programme's end and the off label (named tail block) ----

/// `end_playing` is `end` with no clip off; a trailing off clip pulls it back to the last clip that is on, a middle off
/// clip leaves it, every clip off makes it 0 while `end` (the editing reach) keeps every clip.
#[test]
fn striaclipoffmore_end_playing_skips_off_clips() {
    let (tl, _, _) = base();
    assert_eq!((tl.end(), tl.end_playing()), (20, 20));
    let last = tl.set_off(&[(0, 1)], true).unwrap();
    assert_eq!((last.end(), last.end_playing()), (20, 10));
    assert_eq!(last.end_playing(), last.playing().end(), "the end of the playing view, without its copy");
    let first = tl.set_off(&[(0, 0)], true).unwrap();
    assert_eq!(first.end_playing(), 20, "a clip before the last on clip leaves the end");
    let all = tl.set_off(&[(0, 0), (0, 1)], true).unwrap();
    assert_eq!((all.end(), all.end_playing()), (20, 0));
    println!("striaclipoffmore: end 20, trailing off 10, all off 0");
}

/// The clip label: on `A`, off `A off`, at 50 % and off `A 50% off`, back on `A`.
#[test]
fn striaclipoffmore_label_says_off() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Canvas, Order, Text, off_label};
    struct Rec(Vec<String>);
    impl Text for Rec {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(String::from(s));
        }
    }
    let (tl, _, _) = base();
    let first = |tl: &Timeline| {
        let mut rec = Rec(Vec::new());
        view::paint(&EditorState::new(tl.clone()), 320, 160, Order::Rgba, Some(&mut rec as &mut dyn Text), None);
        rec.0.into_iter().find(|s| s.starts_with('A')).expect("the A clip's label")
    };
    let off = tl.set_off(&[(0, 0)], true).unwrap();
    let half = off.set_opacity(&[(0, 0)], 50).unwrap();
    let got = [first(&tl), first(&off), first(&half), first(&off.set_off(&[(0, 0)], false).unwrap())];
    assert_eq!(got, ["A", "A off", "A 50% off", "A"]);
    assert_eq!(off_label(String::from("A"), false), "A");
    println!("striaclipoffmore: labels {got:?}");
}
// ---- STRIACLIPSWAPMORE (LEDGER SR9220): a run of clips swaps past its neighbour, inner transitions ride (named tail block) ----

/// V1 holding A[0,10)@0, B[20,30)@12 (a 2-tick inner gap) and C = A[40,45)@33.
fn swapmore_three() -> (Timeline, SourceId, SourceId) {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0).gained(-600), Clip::new(b, 20, 30, 12), Clip::new(a, 40, 45, 33)];
    tl.validate().unwrap();
    (tl, a, b)
}

/// The block A,B (0..22) swaps past C (33..38): C takes the block's start, the block keeps its inner gap and its gain
/// and ends where C did, the span is kept; the reverse swap is the original; the pair op is the run op's case.
#[test]
fn striaclipswapmore_block_moves_past_neighbour() {
    let (g, a, b) = swapmore_three();
    let s = g.swap_runs(0, 0, 2, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(a, 0, 10, 16).gained(-600), Clip::new(b, 20, 30, 28)]);
    assert_eq!(s.end(), g.end(), "the runs keep their span");
    assert_eq!(s.swap_runs(0, 0, 1, 3).unwrap(), g, "the reverse swap is the original");
    assert_eq!(g.swap_clips(0, 0), g.swap_runs(0, 0, 1, 2));
    assert_eq!(g.swap_runs(0, 0, 2, 4), Err(EditError::Swap), "no clip after the run");
    assert_eq!(g.swap_runs(0, 1, 1, 3), Err(EditError::Swap), "an empty run");
    assert_eq!(g.swap_runs(0, 3, 4, 5), Err(EditError::NoClip));
    println!("striaclipswapmore: C@0, A@16, B@28 over span 0..38");
}

/// Butted A|B with a dissolve on their cut swap past C: the transition rides with the block (kind, dur, ease kept); a
/// from-black on the block's head stays on the span's head (STRIACLIPSWAPEDGEOUTER SR9983) and one on the block-neighbour cut is carried.
#[test]
fn striaclipswapmore_inner_transition_rides() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    let g = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_runs(0, 0, 2, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(a, 0, 10, 18), Clip::new(b, 20, 30, 28)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 28, ..x0 }], "the inner cut's transition rides");
    assert_eq!(s.swap_runs(0, 0, 1, 3).unwrap(), g, "and rides back");
    let head = g.add_transition_from_black(0, 0, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(head.swap_runs(0, 0, 2, 3).map(|s| s.tracks[0].transitions.iter().map(|x| x.at).collect::<Vec<_>>()), Ok(vec![0, 28]), "STRIACLIPSWAPEDGEOUTER (SR9983): a from-black on the block's head stays on the span's head, now on C");
    let mut n = tl.clone();
    n.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    let n = n.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(n.swap_runs(0, 0, 2, 3).map(|s| s.tracks[0].transitions[0].at), Ok(5), "STRIACLIPSWAPKEYS (SR9246): a transition on the block-neighbour cut is carried");
    println!("striaclipswapmore: dissolve 10 -> 28 with the block");
}

/// A selected run of two moves as ONE undo step and the set follows it; a set with a hole or across two tracks is `Swap`.
#[test]
fn striaclipswapmore_set_words() {
    use timeline_core::editor::EditorState;
    let (mut g, a, _) = swapmore_three();
    g.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    g.validate().unwrap();
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!(st.timeline, g.swap_runs(0, 0, 2, 3).unwrap());
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (d0 + 1, vec![(0, 1), (0, 2)], Some((0, 1))));
    assert_eq!(st.verb("swap-prev"), Some(Ok(())));
    assert_eq!(st.timeline, g);
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (d0 + 2, vec![(0, 0), (0, 1)], Some((0, 0))));
    st.select_many(&[(0, 0), (0, 2)], false);
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::Swap)), "a hole in the run");
    st.select_many(&[(0, 0), (1, 0)], false);
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::Swap)), "two tracks");
    assert_eq!(st.undo_depth(), d0 + 2);
    assert!(st.undo());
    assert_eq!(st.timeline, g.swap_runs(0, 0, 2, 3).unwrap());
    println!("striaclipswapmore: a run of two, two undo steps");
}
// ---- STRIACLIPLABELMORE (LEDGER SR9227): the bare select-label and the label words' note (named tail block) ----

/// A bare `select-label` selects every clip sharing the primary's label with no undo step; an unlabelled primary is
/// `NoLabel`, no primary `NoClip`; `label_note` names what each word did and is `None` for any other word.
#[test]
fn striacliplabelmore_bare_select_label_and_note() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-label"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select_all();
    assert_eq!(st.verb("label red"), Some(Ok(())));
    assert_eq!(st.label_note("label red").as_deref(), Some("label: red on 2 clips"));
    let d = st.undo_depth();
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("select-label"), Some(Ok(())));
    assert_eq!((st.set.clone(), st.undo_depth()), (vec![(0, 0), (0, 1)], d), "both red, view-only");
    assert_eq!(st.label_note("select-label").as_deref(), Some("select-label: 2 clips of red"));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("label none"), Some(Ok(())));
    assert_eq!(st.label_note("label none").as_deref(), Some("label: none on 1 clip"));
    assert_eq!(st.verb("select-label"), Some(Err(EditError::NoLabel)));
    assert_eq!(st.set, vec![(0, 0)], "unchanged");
    assert_eq!(st.label_note("opacity 50"), None);
    assert_eq!(EditError::NoLabel.to_string(), "the selected clip has no label");
    assert_eq!((timeline_core::clip_label_name(0), timeline_core::clip_label_name(2), timeline_core::clip_label_name(9)), ("none", "red", "none"));
    println!("striacliplabelmore: bare select-label -> 2 clips of red; unlabelled primary -> NoLabel");
}
// ---- STRIASELECTMORE (LEDGER SR9231): select-invert / -under / -same and the select note (named tail block) ----

/// On SR9216's two video tracks (V1 A[0,10)@0, A[10,20)@10, A[20,30)@20; V2 B[0,10)@5, B[10,20)@20): `select-invert` in
/// the parent's scope, `select-under` on every track, `select-same` the primary's reel on every track, each through
/// `select_many` (the primary its first pick); no undo step, the timeline untouched; the note names the count.
#[test]
fn striaselectmore_words_invert_under_same() {
    let mut st = striaselectfwd_state();
    let tl = st.timeline.clone();
    let d0 = st.undo_depth();
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("select-invert"), Some(Ok(())), "V1's clips not selected");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (0, 2)], Some((0, 0))));
    assert_eq!(st.select_note("select-invert"), "select-invert: 2 clips on V1");
    st.deselect();
    assert_eq!(st.verb("select-invert"), Some(Ok(())), "nothing selected: every clip");
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]);
    st.seek(7);
    assert_eq!(st.verb("select-under"), Some(Ok(())), "A@0 and B@5 show tick 7");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (1, 0)], Some((0, 0))));
    assert_eq!(st.select_note("select-under"), "select-under: 2 clips on 2 tracks");
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("select-same"), Some(Ok(())), "every B clip");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0), (1, 1)], Some((1, 0))));
    assert_eq!(st.select_note("select-same"), "select-same: 2 clips on V2");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, d0), "view words: no commit");
    println!("striaselectmore: invert / under / same through select_many, no undo step");
}

/// Nothing matching is `EditError::Select` with the selection kept; `select-same` with nothing selected is `NoClip`; a
/// word with an extra argument is not one of these words; one clip reads `1 clip`.
#[test]
fn striaselectmore_refusals_and_note() {
    let mut st = striaselectfwd_state();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-track"), Some(Ok(())));
    assert_eq!(st.verb("select-invert"), Some(Err(EditError::Select)), "the whole of V1 is selected");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (0, 1), (0, 2)], Some((0, 0))));
    st.deselect();
    assert_eq!(st.verb("select-same"), Some(Err(EditError::NoClip)));
    assert!(st.set.is_empty() && st.selection.is_none());
    assert_eq!(st.verb("select-same x"), None);
    st.select(0, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("select-fwd"), Some(Ok(())));
    assert_eq!(st.select_note("select-fwd"), "select-fwd: 2 clips on V1");
    st.deselect();
    st.seek(17);
    assert_eq!(st.verb("select-under"), Some(Ok(())), "B@5 ended at 15");
    assert_eq!(st.select_note("select-under"), "select-under: 1 clip on V1");
    println!("striaselectmore: refusals by name; notes name the count and the track");
}

// ---- STRIATOPTAILKEYS (LEDGER SR9232): extend-in / extend-out to the playhead through trim_in / trim_out (named tail block) ----

/// SR10225: the playhead never passes the timeline's end (`EditorState::seek` clamps to it since NLE6), so a playhead
/// after the last clip needs the timeline to reach that far: `st` with one more video track holding a clip of a source
/// `R` that runs `0..to`. The tracks before it keep their indices.
fn striaextend_reach(st: timeline_core::editor::EditorState, to: i64) -> timeline_core::editor::EditorState {
    let mut tl = st.timeline;
    let r = tl.add_source("R", to);
    let t = tl.add_track(Kind::Video);
    tl.tracks[t].clips = vec![Clip::new(r, 0, to, 0)];
    timeline_core::editor::EditorState::new(tl)
}

/// A[23,33)@25 selected: at 22 `extend-in` is `trim_in` at the handle tick 20, at 40 `extend-out` is `trim_out` at 38, one
/// undo step each, selection and playhead kept; a V1 + A1 set grows both copies in ONE commit. A clip on a further track
/// runs to 60, so the playhead can stand at 40 (past A's end, 35).
#[test]
fn striatoptailkeys_extend_words_are_the_trim_ops() {
    let tl0 = striaextend_reach(striatoptail_state(false), 60).timeline;
    for (w, ph, want) in [("extend-in", 22, tl0.trim_in(0, 2, 20).unwrap()), ("extend-out", 40, tl0.trim_out(0, 2, 38).unwrap())] {
        let mut st = striaextend_reach(striatoptail_state(false), 60);
        st.select(0, 2).unwrap();
        st.seek(ph);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, ph, Some((0, 2))), "{w}");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "{w}: one undo step");
    }
    let mut st = striatoptail_state(true);
    st.select(0, 2).unwrap();
    st.select_add(1, 2).unwrap();
    st.seek(22);
    assert_eq!(st.verb("extend-in"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    for t in 0..2 {
        assert_eq!(st.timeline.tracks[t].clips[2], Clip::new(SourceId(0), 20, 33, 22), "track {t}");
    }
    println!("striatoptailkeys: extend-in at 22 -> A[20,33)@22, extend-out at 40 -> A[23,38)@25; V1 + A1 in one commit");
}

/// Refused by name, nothing changed: nothing selected or the playhead not outside on that side (`NoClip`), a neighbour in
/// the way (`Overlap`), no source past the tail (`OutOfSource`), none before the head (`Negative`).
#[test]
fn striatoptailkeys_extend_refusals_change_nothing() {
    let cases: [(Option<(usize, usize)>, i64, &str, EditError); 6] = [
        (None, 22, "extend-in", EditError::NoClip),
        (Some((0, 2)), 27, "extend-in", EditError::NoClip),
        (Some((0, 2)), 27, "extend-out", EditError::NoClip),
        (Some((0, 2)), 18, "extend-in", EditError::Overlap),
        (Some((0, 2)), 80, "extend-out", EditError::OutOfSource),
        (Some((0, 1)), 5, "extend-in", EditError::Negative),
    ];
    for (pick, ph, w, e) in cases {
        let mut st = striaextend_reach(striatoptail_state(true), 90);
        let tl0 = st.timeline.clone();
        if let Some((t, i)) = pick {
            st.select(t, i).unwrap();
        }
        st.seek(ph);
        assert_eq!(st.verb(w), Some(Err(e)), "{w} at {ph}");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "{w} at {ph}");
    }
    let mut st = striatoptail_state(true);
    st.select(0, 2).unwrap();
    st.seek(80);
    assert_eq!(st.playhead, 35, "the playhead stops at the timeline's end, A's own out edge");
    assert_eq!(st.verb("extend-out"), Some(Err(EditError::NoClip)), "the last clip: the playhead is never after it");
    println!("striatoptailkeys: NoClip / Overlap / OutOfSource / Negative refused whole");
}
// ---- STRIACLIPNAME (LEDGER SR9221): a clip's own name (named tail block) ----

/// `clip-name <text>` names the primary selected clip as ONE commit (the same name again commits nothing), bare
/// `clip-name` clears it as one more, undo walks back; `clip-names` is not the word.
#[test]
fn striaclipname_word_one_commit_and_clear() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("clip-name Intro"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("clip-name  Intro shot "), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    let c = st.timeline.tracks[0].clips[1];
    assert_eq!(c.name.as_str(), "Intro shot", "the text after the word, trimmed");
    assert_eq!(c.shown("B"), "Intro shot");
    assert_eq!(st.timeline.tracks[0].clips[0].shown("A"), "A", "an unnamed clip shows its reel");
    assert_eq!(st.verb("clip-name Intro shot"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same name commits nothing");
    assert_eq!(st.verb("clip-name"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 2);
    assert_eq!(st.timeline, tl, "bare clip-name clears: the timeline is as before");
    assert!(st.undo());
    assert_eq!(st.timeline.tracks[0].clips[1].name.as_str(), "Intro shot");
    assert_eq!(st.verb("clip-names x"), None, "not the word");
    println!("striaclipname: clip-name one commit, bare clears");
}

/// The name rides the clip through split (both halves), move, insert and ripple delete with no op touched; `Clip` stays
/// `Copy`.
#[test]
fn striaclipname_carried_by_split_and_moves() {
    fn copy<T: Copy>(_: T) {}
    let (tl, a, _) = base();
    let n = timeline_core::ClipName::new("Intro").unwrap();
    let tl = tl.set_name(0, 1, n).unwrap();
    copy(tl.tracks[0].clips[1]);
    let s = tl.split(0, 15).unwrap();
    assert_eq!((s.tracks[0].clips[1].name, s.tracks[0].clips[2].name), (n, n), "both halves");
    let m = tl.move_clip(0, 1, 0, 40).unwrap();
    assert_eq!(m.tracks[0].clips[1].name, n);
    let i = tl.place(0, Clip::new(a, 50, 55, 5), Mode::Insert).unwrap();
    assert!(i.tracks[0].clips.iter().any(|c| c.name == n && c.at == 15), "pushed by the insert, still named");
    let r = tl.ripple_delete(0, 0).unwrap();
    assert_eq!((r.tracks[0].clips[0].name, r.tracks[0].clips[0].at), (n, 0));
    println!("striaclipname: the name rides split / move / insert / ripple");
}

/// Refused by name: past 32 bytes or a control character (`EditError::Name`, nothing commits); no such clip.
#[test]
fn striaclipname_refusals() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    assert_eq!(timeline_core::ClipName::new(&"x".repeat(32)).map(|n| n.as_str().len()), Some(32));
    assert_eq!(timeline_core::ClipName::new(&"x".repeat(33)), None);
    assert_eq!(timeline_core::ClipName::new("a\tb"), None);
    assert_eq!(timeline_core::ClipName::new(""), Some(timeline_core::ClipName::NONE));
    assert_eq!(tl.set_name(0, 9, timeline_core::ClipName::NONE), Err(EditError::NoClip));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb(&format!("clip-name {}", "x".repeat(33))), Some(Err(EditError::Name)));
    assert_eq!(st.verb("clip-name a\u{7}b"), Some(Err(EditError::Name)));
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "nothing commits");
    println!("striaclipname: refusals named");
}
// ---- STRIATIMELINEINFO (LEDGER SR9228): the document's facts (named tail block) ----

/// `Timeline::info` over `base()` plus an unused reel C and a second clip of A on A1: two tracks (one of each kind), three
/// clips, the end tick, no transitions, A used twice, B once, C never; `reel_places` lists A's clips in track then `at` order.
#[test]
fn striatimelineinfo_counts_and_places() {
    let (mut tl, a, b) = base();
    let c = tl.add_source("C", 40);
    tl.tracks[1].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.validate().unwrap();
    let i = tl.info();
    assert_eq!((i.video, i.audio, i.clips, i.end, i.transitions, i.xfades), (1, 1, 3, 20, 0, 0));
    assert_eq!(i.uses, vec![2, 1, 0]);
    assert_eq!(tl.reel_places(a), vec![(0, 0), (1, 0)]);
    assert_eq!(tl.reel_places(b), vec![(0, 10)]);
    assert!(tl.reel_places(c).is_empty());
    let e = Timeline::new(25).info();
    assert_eq!((e.video, e.audio, e.clips, e.end, e.uses.len()), (0, 0, 0, 0, 0));
    println!("striatimelineinfo: 1 V, 1 A, 3 clips, end 20, uses {:?}", i.uses);
}
// ---- STRIASNAPSHOT (LEDGER SR9239): named versions of the timeline inside one session (named tail block) ----

/// `snapshot` keeps the timeline with no undo step; after an edit `snapshot-restore` is ONE undo step back to it and `undo`
/// returns to the edit; restoring the timeline already shown commits nothing; an unknown name is refused and changes
/// nothing; a second snapshot of one name replaces it and becomes the newest; past `SNAPSHOT_MAX` the oldest is dropped.
#[test]
fn striasnapshot_keep_restore_bound() {
    use timeline_core::editor::{EditorState, SNAPSHOT_MAX};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("snapshot  first cut "), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.snapshot_names()), (0, vec!["first cut"]), "a view word: no undo step");
    assert_eq!(st.timeline, tl);
    st.select(0, 0).unwrap();
    st.seek(5);
    assert_eq!(st.verb("split"), Some(Ok(())));
    let edited = st.timeline.clone();
    assert_ne!(edited, tl);
    assert_eq!(st.verb("snapshot-restore first cut"), Some(Ok(())));
    assert_eq!((st.timeline == tl, st.undo_depth()), (true, 2), "one commit");
    assert_eq!(st.verb("snapshot-restore first cut"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "nothing changed: no undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, edited);
    assert_eq!(st.verb("snapshot-restore nope"), Some(Err(EditError::Snapshot)));
    assert_eq!(st.verb("snapshot-drop"), Some(Err(EditError::Snapshot)), "no name"); // STRIASNAPSHOTPICK (SR9273): a bare `snapshot` now keeps `snap-N`
    assert_eq!((st.timeline == edited, st.undo_depth()), (true, 1), "a refusal changes nothing");
    assert_eq!(st.verb("snapshots"), Some(Ok(())));
    assert_eq!(st.verb("snapshot b"), Some(Ok(())));
    assert_eq!(st.verb("snapshot first cut"), Some(Ok(())));
    assert_eq!(st.snapshot_names(), vec!["b", "first cut"], "replaced and newest");
    assert_eq!(st.verb("snapshot-restore first cut"), Some(Ok(())));
    assert_eq!(st.timeline, edited, "the replaced version");
    for i in 0..SNAPSHOT_MAX {
        st.snapshot(&format!("n{i}")).unwrap();
    }
    let names = st.snapshot_names();
    assert_eq!((names.len(), names[0], names[SNAPSHOT_MAX - 1]), (SNAPSHOT_MAX, "n0", "n15"), "b and first cut dropped, oldest first");
    println!("striasnapshot: keep (no undo), restore (one undo), same-name replace, bound {SNAPSHOT_MAX}");
}

// ---- STRIACLIPLABELKERNEL (LEDGER SR9247): the bare label as the kernel Player fires it (named tail block) ----
/// The Player's `N` selects the ONE shown clip and fires the bare `label`: one commit, the timeline changed, and the
/// core note it prints reads `label: <name> on 1 clip`; a second press steps to `red`; no clip shown refuses `NoClip`.
#[test]
fn striacliplabelkernel_bare_label_note_as_the_player_reads_it() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let d = st.undo_depth();
    let before = st.timeline.clone();
    assert_eq!(st.verb("label"), Some(Ok(())));
    assert!(st.timeline != before, "a bare label on an unlabelled clip changes the timeline");
    assert_eq!(st.undo_depth(), d + 1, "one undo step");
    assert_eq!(st.label_note("label"), Some(format!("label: {} on 1 clip", timeline_core::clip_label_name(1))));
    assert_eq!(st.verb("label"), Some(Ok(())));
    assert_eq!(st.label_note("label").as_deref(), Some("label: red on 1 clip"));
    st.deselect();
    { let d = st.undo_depth(); assert_eq!(st.verb("label"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the word acts on the clip under the playhead"); if st.undo_depth() > d { assert!(st.undo()); } } // STRIANOSEL (SR1338)
    println!("striacliplabelkernel: N -> {:?}", st.label_note("label"));
}
// ---- STRIAEXTENDRIPPLE (LEDGER SR9249): extend-in-ripple / extend-out-ripple through the ripple trims (named tail block) ----

/// A[13,23)@0 selected at 15: `extend-out-ripple` is `ripple_trim_out` at 28 (B to 15, the second A to 30) where plain
/// `extend-out` is `Overlap`; A[23,33)@25 at 18: `extend-in-ripple` is `ripple_trim_in` at 16 (at 25 kept) where plain
/// `extend-in` is `Overlap`. One undo step each, selection and playhead kept; a V1 + A1 set grows both in ONE commit.
#[test]
fn striaextendripple_words_are_the_ripple_trims() {
    let tl0 = striatoptail_state(false).timeline;
    let cases = [
        ((0, 0), 15, "extend-out-ripple", "extend-out", tl0.ripple_trim_out(0, 0, 28).unwrap()),
        ((0, 2), 18, "extend-in-ripple", "extend-in", tl0.ripple_trim_in(0, 2, 16).unwrap()),
    ];
    for ((t, i), ph, w, plain, want) in cases {
        let mut st = striatoptail_state(false);
        st.select(t, i).unwrap();
        st.seek(ph);
        assert_eq!(st.verb(plain), Some(Err(EditError::Overlap)), "{plain}");
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, ph, Some((t, i))), "{w}");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "{w}: one undo step");
    }
    let mut st = striatoptail_state(false);
    st.select(0, 0).unwrap();
    st.seek(15);
    assert_eq!(st.verb("extend-out-ripple"), Some(Ok(())));
    let cl = &st.timeline.tracks[0].clips;
    assert_eq!((cl[0].src_out, cl[0].at, cl[1].at, cl[2].at), (28, 0, 15, 30));
    let mut st = striatoptail_state(true);
    st.select(0, 2).unwrap();
    st.select_add(1, 2).unwrap();
    st.seek(18);
    assert_eq!(st.verb("extend-in-ripple"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    for t in 0..2 {
        assert_eq!(st.timeline.tracks[t].clips[2], Clip::new(SourceId(0), 16, 33, 25), "track {t}");
    }
    println!("striaextendripple: extend-out-ripple at 15 -> A[13,28)@0 B@15 A@30; extend-in-ripple at 18 -> A[16,33)@25; V1 + A1 in one commit");
}

/// Refused by name, nothing changed: nothing selected or the playhead not outside on that side (`NoClip`), no source past
/// the tail (`OutOfSource`), none before the head (`Negative`).
#[test]
fn striaextendripple_refusals_change_nothing() {
    let cases: [(Option<(usize, usize)>, i64, &str, EditError); 5] = [
        (None, 22, "extend-in-ripple", EditError::NoClip),
        (Some((0, 2)), 27, "extend-in-ripple", EditError::NoClip),
        (Some((0, 2)), 27, "extend-out-ripple", EditError::NoClip),
        (Some((0, 2)), 80, "extend-out-ripple", EditError::OutOfSource),
        (Some((0, 1)), 5, "extend-in-ripple", EditError::Negative),
    ];
    for (pick, ph, w, e) in cases {
        let mut st = striaextend_reach(striatoptail_state(true), 90); // SR10225: the playhead reaches 80 only on a timeline that long
        let tl0 = st.timeline.clone();
        if let Some((t, i)) = pick {
            st.select(t, i).unwrap();
        }
        st.seek(ph);
        assert_eq!(st.verb(w), Some(Err(e)), "{w} at {ph}");
        assert_eq!((&st.timeline, st.undo_depth()), (&tl0, 0), "{w} at {ph}");
    }
    println!("striaextendripple: NoClip / OutOfSource / Negative refused whole");
}
// ---- STRIATRACKLABEL (LEDGER SR9248): the one track label (named tail block) ----

/// A V / A / V / A timeline labels its tracks V1 A1 V2 A2 (the number within the kind), `-` past the end; the EDL writer's
/// channel column reads `V` / `A` for track one (CMX's bare letter) and `V2` / `A2` through the same label.
#[test]
fn striatracklabel_track_label_names_kind_and_number() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    for k in [Kind::Video, Kind::Audio, Kind::Video, Kind::Audio] {
        tl.add_track(k);
    }
    for t in 0..4 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 10 * t as i64)];
    }
    let labels: Vec<String> = (0..5).map(|t| tl.track_label(t)).collect();
    assert_eq!(labels, ["V1", "A1", "V2", "A2", "-"]);
    let text = timeline_core::edl::write(&tl, "label").expect("write");
    let chans: Vec<&str> = text.lines().filter(|l| l.as_bytes().first().is_some_and(|b| b.is_ascii_digit())).filter_map(|l| l.split_whitespace().nth(2)).collect();
    assert_eq!(chans, ["V", "A", "V2", "A2"]);
    println!("striatracklabel: labels {labels:?}; EDL channels {chans:?}");
}
// ---- STRIACLIPNAMESET (LEDGER SR9251): the name over the set, and a long name's ellipsis (named tail block) ----

/// `clip-name <text>` names every clip of the set in ONE commit; the same again commits nothing; bare `clip-name`
/// clears them all in one more; undo walks back.
#[test]
fn striaclipnameset_names_every_clip_of_the_set() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("clip-name Intro"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "one commit for the whole set");
    let names = |st: &EditorState| (st.timeline.tracks[0].clips[0].name.as_str().to_string(), st.timeline.tracks[0].clips[1].name.as_str().to_string());
    assert_eq!(names(&st), ("Intro".to_string(), "Intro".to_string()));
    assert_eq!(st.verb("clip-name Intro"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "unchanged: nothing commits");
    assert_eq!(st.verb("clip-name"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (d0 + 2, &tl), "bare clears both in one step");
    assert!(st.undo());
    assert_eq!(names(&st), ("Intro".to_string(), "Intro".to_string()));
    println!("striaclipnameset: two clips named in one commit, cleared in one");
}

/// A hook that measures 7 px per char: B (x 80..160, 75 px for the label) named past its body reads `Intro sho…`; a
/// short name and the unnamed A read whole; a hook with no width gets the whole name.
#[test]
fn striaclipnameset_long_name_elides() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Canvas, Order, Text};
    struct Cell(Vec<String>, bool);
    impl Text for Cell {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(String::from(s));
        }
        fn width(&self, s: &str) -> Option<f32> {
            self.1.then(|| 7.0 * s.chars().count() as f32)
        }
    }
    let (tl, _, _) = base();
    let labels = |tl: &Timeline, measures: bool| {
        let mut rec = Cell(Vec::new(), measures);
        view::paint(&EditorState::new(tl.clone()), 320, 160, Order::Rgba, Some(&mut rec as &mut dyn Text), None);
        rec.0.into_iter().filter(|s| !s.contains(':')).collect::<Vec<_>>()
    };
    let long = tl.set_name(0, 1, timeline_core::ClipName::new("Intro shot long").unwrap()).unwrap();
    assert_eq!(labels(&long, true), ["A", "Intro sho\u{2026}"]);
    assert_eq!(labels(&long, false), ["A", "Intro shot long"], "no width: as before");
    let short = tl.set_name(0, 1, timeline_core::ClipName::new("Intro").unwrap()).unwrap();
    assert_eq!(labels(&short, true), ["A", "Intro"]);
    assert_eq!(labels(&tl, true), ["A", "B"], "unnamed: as before");
    println!("striaclipnameset: long name elides to {:?}", labels(&long, true));
}

/// `view::elide`: fits whole, cuts to the longest head with the ellipsis (trailing space trimmed), the ellipsis alone.
#[test]
fn striaclipnameset_elide_pure() {
    use timeline_core::view::{ELLIPSIS, elide};
    let w = |s: &str| s.chars().count() as f32;
    assert_eq!(elide("abc", 3.0, w), "abc");
    assert_eq!(elide("abcdef", 4.0, w), format!("abc{ELLIPSIS}"));
    assert_eq!(elide("ab cdef", 4.0, w), format!("ab{ELLIPSIS}"), "the space before the cut is trimmed");
    assert_eq!(elide("abcdef", 0.0, w), ELLIPSIS.to_string());
    println!("striaclipnameset: elide fits, cuts, ellipsis alone");
}
// ---- STRIACLIPOFFKERNEL (LEDGER SR9245): the editor's settled-edit count (named tail block) ----

/// `EditorState::edits` counts every change the undo road settles (commit, undo, redo); seek, select, zoom and a refused
/// word leave it.
#[test]
fn striaclipoffkernel_edits_counts_the_undo_road() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert_eq!(st.edits(), 0);
    assert_eq!(st.verb("delete"), Some(Err(EditError::NoClip)), "no selection: refused (R136, STRIANOSEL SR1338: clip-off now acts on the clip under the playhead, so the refused word is a kind-2 word)"); // STRIANOSEL (SR1338)
    st.seek(5);
    st.select(0, 1).unwrap();
    assert!(matches!(st.verb("zoom+"), Some(Ok(()))));
    assert_eq!(st.edits(), 0, "seek / select / zoom / a refused word are not edits");
    assert!(matches!(st.verb("clip-off"), Some(Ok(()))));
    assert_eq!(st.edits(), 1);
    assert!(st.undo());
    assert_eq!(st.edits(), 2);
    assert!(st.redo());
    assert_eq!(st.edits(), 3);
    assert!(!st.redo(), "nothing to redo");
    assert_eq!(st.edits(), 3);
    println!("striaclipoffkernel: edits 0 -> commit 1 -> undo 2 -> redo 3");
}
// ---- STRIACLIPSWAPKEYS (LEDGER SR9246): the run-neighbour cut's transition is carried (named tail block) ----

/// Butted A|B with an eased dissolve 5 on their cut swap: B@0, A@10, the transition at the new cut 10 with its kind,
/// length and ease; swapping back is the original.
#[test]
fn striaclipswapkeys_pair_cut_transition_is_carried() {
    let (tl, a, b) = base();
    let mut g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    g.tracks[0].transitions[0].ease = timeline_core::Ease::In;
    g.validate().unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 10, ..x0 }]);
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapkeys: dissolve 5 (ease in) carried at 10");
}

/// A run passing its neighbour: the run A,B passes C (dissolve on B|C at 20 -> C@0, A@5, B@15, the dissolve at 5);
/// the neighbour A passes the run B,C (dissolve on A|B at 10 -> B@0, C@10, A@15, the dissolve at 15).
#[test]
fn striaclipswapkeys_run_neighbour_cut_moves_to_the_new_cut() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    let n = g.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let x0 = n.tracks[0].transitions[0];
    let s = n.swap_runs(0, 0, 2, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 15)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 5, ..x0 }]);
    let p = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let y0 = p.tracks[0].transitions[0];
    let s = p.swap_runs(0, 0, 1, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 40, 45, 10), Clip::new(a, 0, 10, 15)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 15, ..y0 }]);
    println!("striaclipswapkeys: run next 20 -> 5, run prev 10 -> 15");
}

/// Refusals named `Swap`: the new outgoing has no handle (B ends at its source's end; a to-black on the outer tail is carried, SR9983);
/// a from-black on a non-butted neighbour head (a 1-tick gap) moves with its gap (STRIACLIPSWAPEDGEGAP SR10104).
#[test]
fn striaclipswapkeys_refusals() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 50, 60, 10)];
    let h = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(h.swap_clips(0, 0), Err(EditError::Swap), "B as the outgoing has no handle past 60");
    let t = tl.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(t.swap_clips(0, 0).map(|s| s.tracks[0].transitions[0].at), Ok(20), "STRIACLIPSWAPEDGEOUTER (SR9983): a to-black on the outer tail stays on 20, now on A");
    let mut q = tl.clone();
    q.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 11)];
    let f = q.add_transition_from_black(0, 11, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(f.swap_clips(0, 0).map(|s| s.tracks[0].transitions[0].at), Ok(11), "STRIACLIPSWAPEDGEGAP (SR10104): a from-black on a gapped neighbour head stays on the gap's end, now on A");
    println!("striaclipswapkeys: handle refused; to-black tail and gapped from-black carried");
}
// ---- STRIASTATSMORE (LEDGER SR9252): THE JSON writer of the facts (named tail block) ----

/// `Timeline::info_json` over the SR9228 fixture (base() + an unused C + A on A1) is the exact object `nle stats` prints;
/// an empty timeline writes empty lists; a reel's `"` is escaped.
#[test]
fn striastatsmore_info_json() {
    let (mut tl, a, _b) = base();
    tl.add_source("C", 40);
    tl.tracks[1].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.validate().unwrap();
    assert_eq!(
        tl.info_json(25),
        r#"{"tracks":2,"video":1,"audio":1,"clips":3,"end":20,"timecode":"00:00:00:20","transitions":0,"xfades":0,"reels":[{"reel":"A","clips":2},{"reel":"B","clips":1},{"reel":"C","clips":0}],"unused":["C"]}"#
    );
    assert_eq!(
        Timeline::new(30).info_json(25),
        r#"{"tracks":0,"video":0,"audio":0,"clips":0,"end":0,"timecode":"00:00:00:00","transitions":0,"xfades":0,"reels":[],"unused":[]}"#
    );
    let mut q = Timeline::new(25);
    q.add_source("A\"B", 10);
    assert!(q.info_json(25).contains(r#""unused":["A\"B"]"#), "{}", q.info_json(25));
    println!("striastatsmore: {}", tl.info_json(25));
}
// ---- STRIASNAPSHOTFACE (LEDGER SR9258): drop one kept version; the name rule (named tail block) ----

/// `snapshot-drop` removes one kept name with no undo step and the timeline unchanged; an unknown or empty name is refused
/// by `EditError::Snapshot`; a name holding ':' or ',' is refused at the keep word by `EditError::SnapshotName` and nothing
/// is kept.
#[test]
fn striasnapshotface_drop_and_name_rule() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("snapshot a"), Some(Ok(())));
    assert_eq!(st.verb("snapshot b"), Some(Ok(())));
    assert_eq!(st.verb("snapshot-drop a"), Some(Ok(())));
    assert_eq!((st.snapshot_names(), st.undo_depth(), st.timeline == tl), (vec!["b"], 0, true), "no commit");
    assert_eq!(st.verb("snapshot-drop a"), Some(Err(EditError::Snapshot)), "already dropped");
    assert_eq!(st.verb("snapshot-drop"), Some(Err(EditError::Snapshot)), "no name");
    assert_eq!(st.verb("snapshot-restore a"), Some(Err(EditError::Snapshot)), "a dropped name does not restore");
    assert_eq!(st.verb("snapshot a:b"), Some(Err(EditError::SnapshotName)));
    assert_eq!(st.verb("snapshot a,b"), Some(Err(EditError::SnapshotName)));
    assert_eq!((st.snapshot_names(), st.undo_depth()), (vec!["b"], 0), "a refusal keeps nothing");
    println!("striasnapshotface: drop (no undo), unknown / empty refused, ':' and ',' refused by name");
}
// ---- STRIATRIMMARKS (LEDGER SR9256): every picked clip trimmed to the export marks (named tail block) ----

/// Over `base()` (V1 A[0,10)@0, B[20,30)@10): marks 5..15 trim A's in edge and B's out edge; marks inside one clip trim
/// both its edges; one mark trims one edge; a clip wholly outside is untouched (nothing moved: `NoClip`); no mark is
/// `NoMarks`.
#[test]
fn striatrimmarks_trims_to_the_marks() {
    let (tl, a, b) = base();
    let cut = tl.set_marks((Some(5), Some(15))).unwrap().trim_to_marks(&[]).unwrap();
    assert_eq!(cut.tracks[0].clips, vec![Clip::new(a, 5, 10, 5), Clip::new(b, 20, 25, 10)]);
    let inner = tl.set_marks((Some(2), Some(8))).unwrap().trim_to_marks(&[]).unwrap();
    assert_eq!(inner.tracks[0].clips, vec![Clip::new(a, 2, 8, 2), Clip::new(b, 20, 30, 10)]);
    let one = tl.set_marks((None, Some(15))).unwrap().trim_to_marks(&[]).unwrap();
    assert_eq!(one.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)]);
    assert_eq!(tl.set_marks((Some(2), Some(8))).unwrap().trim_to_marks(&[(0, 1)]), Err(EditError::NoClip));
    assert_eq!(tl.trim_to_marks(&[]), Err(EditError::NoMarks(timeline_core::Unmarked::Both)));
    assert_eq!(EditError::NoMarks(timeline_core::Unmarked::Both).to_string(), "no in or out mark is set");
    println!("striatrimmarks: marks 5..15 -> A[5,10)@5 B[20,25)@10");
}

/// The editor word is ONE commit: `trim-marks` pushes one undo step and `undo` restores the timeline.
#[test]
fn striatrimmarks_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.set_marks((Some(5), Some(15))).unwrap());
    let (before, d0) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("trim-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_ne!(st.timeline, before);
    assert!(st.undo());
    assert_eq!(st.timeline, before);
    println!("striatrimmarks: one word, one undo step");
}
// ---- STRIASELECTMARKS (LEDGER SR9262): select-marks picks the clips inside the in / out marks (named tail block) ----

/// `select-marks` takes every clip wholly inside the marks, `select-marks touch` every clip overlapping them, on every
/// track (V1 [0,10) [10,20) [20,30); V2 B[5,15) [20,30)); one mark alone bounds one side; no undo step, timeline untouched.
#[test]
fn striaselectmarks_inside_touch_and_one_side() {
    let mut st = striaselectfwd_state();
    st.set_marks((Some(5), Some(20))).unwrap();
    let (tl, d0) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("select-marks"), Some(Ok(())));
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1), (1, 0)], Some((0, 1))));
    assert_eq!(st.select_note("select-marks"), "select-marks: 2 clips on 2 tracks");
    assert_eq!(st.verb("select-marks touch"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (1, 0)]);
    assert_eq!(st.select_note("select-marks touch"), "select-marks touch: 3 clips on 2 tracks");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, d0), "a view word: no commit");
    st.set_marks((Some(20), None)).unwrap();
    assert_eq!(st.verb("select-marks"), Some(Ok(())), "the in mark to the end");
    assert_eq!(st.set, vec![(0, 2), (1, 1)]);
    st.set_marks((None, Some(10))).unwrap();
    assert_eq!(st.verb("select-marks"), Some(Ok(())), "the start to the out mark");
    assert_eq!(st.set, vec![(0, 0)]);
    println!("striaselectmarks: inside / touch / one side through select_many, no undo step");
}

/// No mark set is `EditError::NoMarks` and nothing wholly inside is `EditError::Select`, the set kept either way; an
/// argument other than `touch` is not the word.
#[test]
fn striaselectmarks_refusals() {
    let mut st = striaselectfwd_state();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    assert_eq!(st.verb("select-marks touch"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    st.set_marks((Some(11), Some(14))).unwrap();
    assert_eq!(st.verb("select-marks"), Some(Err(EditError::Select)), "no clip lies wholly inside 11..14");
    assert_eq!(st.set, vec![(0, 0)]);
    assert_eq!(st.verb("select-marks touch"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 1), (1, 0)]);
    assert_eq!(st.verb("select-marks x"), None);
    assert_eq!(st.verb("select-marks touch x"), None);
    assert_eq!(EditError::NoMarks(timeline_core::Unmarked::Both).to_string(), "no in or out mark is set");
    println!("striaselectmarks: refusals by name: {}", EditError::NoMarks(timeline_core::Unmarked::Both));
}
// ---- STRIAREVERSEORDER (LEDGER SR9260): a run of clips reverses its order inside its span (named tail block) ----

/// The run A[0,10)@0 (-6 dB), B[20,30)@12, C = A[40,45)@33 mirrors inside 0..38: C@0, B@16, A@28 with its gain; the gaps
/// (11, 2) keep their places in the mirrored order, the span is kept, and reversing again is the original.
#[test]
fn striareverseorder_mirrors_run_keeps_span_and_gaps() {
    let (g, a, b) = swapmore_three();
    let r = g.reverse_run(0, 0, 3).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 16), Clip::new(a, 0, 10, 28).gained(-600)]);
    assert_eq!(r.end(), g.end(), "the run keeps its span");
    assert_eq!(r.reverse_run(0, 0, 3).unwrap(), g, "reversing again is the original");
    let sub = g.reverse_run(0, 1, 3).unwrap();
    assert_eq!(sub.tracks[0].clips, vec![Clip::new(a, 0, 10, 0).gained(-600), Clip::new(a, 40, 45, 12), Clip::new(b, 20, 30, 28)]);
    assert_eq!(g.reverse_run(0, 0, 1), Err(EditError::Swap), "one clip");
    assert_eq!(g.reverse_run(0, 0, 4), Err(EditError::Swap), "past the track");
    assert_eq!(g.reverse_run(0, 3, 5), Err(EditError::NoClip));
    assert_eq!(g.reverse_run(5, 0, 2), Err(EditError::NoTrack));
    println!("striareverseorder: C@0, B@16, A@28 over span 0..38");
}

/// Butted A|B with a dissolve on their cut: reversed, the dissolve sits on the mirrored cut B|A (28, fields kept) and
/// rides back; a mirrored cut whose new outgoing source has no handle is `Swap`; a from-black on the run's head stays on it.
#[test]
fn striareverseorder_inner_transition_mirrors_or_refuses() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    let g = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let x0 = g.tracks[0].transitions[0];
    let r = g.reverse_run(0, 0, 3).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 18), Clip::new(a, 0, 10, 28)]);
    assert_eq!(r.tracks[0].transitions, vec![timeline_core::Transition { at: 28, ..x0 }], "the inner cut's transition mirrors");
    assert_eq!(r.reverse_run(0, 0, 3).unwrap(), g, "and mirrors back");
    let mut h = tl.clone();
    h.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 50, 60, 10), Clip::new(a, 40, 45, 33)];
    let h = h.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(h.reverse_run(0, 0, 3), Err(EditError::Swap), "B[50,60) has no handle as the mirrored outgoing");
    let head = g.add_transition_from_black(0, 0, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(head.reverse_run(0, 0, 3).unwrap().tracks[0].transitions, vec![head.tracks[0].transitions[0], timeline_core::Transition { at: 28, ..x0 }], "a from-black on the run's head stays on it (STRIACLIPREVERSEEDGE SR9844)");
    println!("striareverseorder: dissolve 10 -> 28 on the mirrored cut");
}

/// `reverse-order` is ONE undo step, the set keeps its indices and the primary follows its clip; nothing selected is
/// `NoClip`; one clip, a hole and two tracks are `Swap`.
#[test]
fn striareverseorder_word_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (mut g, a, _) = swapmore_three();
    g.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    g.validate().unwrap();
    let mut st = EditorState::new(g.clone());
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::Swap)), "one clip");
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("reverse-order"), Some(Ok(())));
    assert_eq!(st.timeline, g.reverse_run(0, 0, 3).unwrap());
    assert_eq!((st.undo_depth(), st.set.clone(), st.selection), (d0 + 1, vec![(0, 0), (0, 1), (0, 2)], Some((0, 2))));
    assert_eq!(st.verb("reverse-order"), Some(Ok(())));
    assert_eq!(st.timeline, g);
    assert_eq!((st.undo_depth(), st.selection), (d0 + 2, Some((0, 0))));
    st.select_many(&[(0, 0), (0, 2)], false);
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::Swap)), "a hole in the run");
    st.select_many(&[(0, 0), (1, 0)], false);
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::Swap)), "two tracks");
    assert_eq!(st.undo_depth(), d0 + 2);
    assert!(st.undo());
    assert_eq!(st.timeline, g.reverse_run(0, 0, 3).unwrap());
    println!("striareverseorder: a run of three, two undo steps");
}
// ---- STRIASPLITEVERY (LEDGER SR9259): every selected clip cut into pieces of one length (named tail block) ----

/// `Timeline::split_every`: B[20,30)@10 by 4 is 4 + 4 + 2 (the last keeps the remainder), A by its own length is
/// untouched, a length under 1 and more than `SPLIT_EVERY_MAX` pieces are `SplitEvery`, no pick is `NoClip`.
#[test]
fn striasplitevery_model_cuts_from_the_in_edge() {
    let (tl, a, b) = base();
    let t2 = tl.split_every(&[(0, 1)], 4).unwrap();
    assert_eq!(
        t2.tracks[0].clips,
        vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 24, 10), Clip::new(b, 24, 28, 14), Clip::new(b, 28, 30, 18)]
    );
    let both = tl.split_every(&[(0, 1), (0, 0)], 5).unwrap();
    assert_eq!(
        both.tracks[0].clips,
        vec![Clip::new(a, 0, 5, 0), Clip::new(a, 5, 10, 5), Clip::new(b, 20, 25, 10), Clip::new(b, 25, 30, 15)]
    );
    assert_eq!(tl.split_every(&[(0, 0)], 10).unwrap(), tl, "a clip no longer than the length is untouched");
    assert_eq!(tl.split_every(&[(0, 0)], 0), Err(EditError::SplitEvery));
    assert_eq!(tl.split_every(&[], 4), Err(EditError::NoClip));
    let mut long = Timeline::new(25);
    let s = long.add_source("L", 1000);
    long.add_track(Kind::Video);
    long.tracks[0].clips = vec![Clip::new(s, 0, 300, 0)];
    assert_eq!(long.split_every(&[(0, 0)], 1), Err(EditError::SplitEvery), "300 pieces > SPLIT_EVERY_MAX");
    assert_eq!(long.split_every(&[(0, 0)], 2).unwrap().tracks[0].clips.len(), 150);
    assert_eq!(timeline_core::SPLIT_EVERY_MAX, 256);
    println!("striasplitevery: B by 4 -> {:?}", t2.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect::<Vec<_>>());
}

/// `split-every <len>` is ONE undo step and selects the pieces (the primary on its clip's head); a timecode is the same
/// length at the timeline's fps; nothing to cut commits nothing; each refusal is named and changes nothing.
#[test]
fn striasplitevery_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("split-every 4"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    st.selection = Some((0, 1));
    let d0 = st.undo_depth();
    assert_eq!(st.verb("split-every 4"), Some(Ok(())));
    assert_eq!(st.timeline, tl.split_every(&[(0, 0), (0, 1)], 4).unwrap());
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5)]);
    assert_eq!(st.selection, Some((0, 3)), "the primary B's head piece");
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    let mut tc = EditorState::new(tl.clone());
    tc.select(0, 1).unwrap();
    assert_eq!(tc.verb("split-every 00:00:00:04"), Some(Ok(())));
    assert_eq!(tc.timeline, tl.split_every(&[(0, 1)], 4).unwrap());
    let mut none = EditorState::new(tl.clone());
    none.select(0, 1).unwrap();
    assert_eq!(none.verb("split-every 10"), Some(Ok(())));
    assert_eq!((none.undo_depth(), &none.timeline), (0, &tl), "nothing to cut commits nothing");
    for bad in ["split-every", "split-every x", "split-every 0", "split-every 4 5", "split-every 00:00:00:99"] {
        assert_eq!(none.verb(bad), Some(Err(EditError::SplitEvery)), "{bad}");
        assert_eq!((none.undo_depth(), &none.timeline), (0, &tl), "{bad}");
    }
    println!("striasplitevery: set after the word {:?}", st.set);
}

// ---- STRIACLIPSWAPAUDIO (LEDGER SR9265): the run-neighbour cut's explicit audio crossfade is carried (named tail block) ----

/// A1 holding A[0,10)@0 | B[20,26)@10 with an explicit equal-power crossfade 4 on their cut: the swap puts B@0, A@6 and
/// the record on the new cut 6 (length and curve kept); swapping back is the original; `swap-next` is the same, one undo step.
#[test]
fn striaclipswapaudio_pair_cut_xfade_is_carried() {
    use timeline_core::editor::EditorState;
    use timeline_core::{AudioXfade, Curve};
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 10)];
    let g = tl.add_audio_xfade(1, 10, 4, Curve::EqualPower).unwrap();
    let s = g.swap_clips(1, 0).unwrap();
    assert_eq!(s.tracks[1].clips, vec![Clip::new(b, 20, 26, 0), Clip::new(a, 0, 10, 6)]);
    assert_eq!(s.audio_xfades, vec![AudioXfade { track: 1, at: 6, dur: 4, curve: Curve::EqualPower }]);
    assert_eq!(s.swap_clips(1, 0).unwrap(), g, "swapping back is the original");
    let mut st = EditorState::new(g.clone());
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (d0 + 1, &s));
    println!("striaclipswapaudio: equal-power 4 carried 10 -> 6");
}

/// The run A,B passes C on A1 with records on A|B (10) and B|C (20): C@0, A@5, B@15; the run-neighbour record is
/// carried to the new cut 5, the inner one rides to 15.
#[test]
fn striaclipswapaudio_run_carries_and_inner_rides() {
    use timeline_core::{AudioXfade, Curve};
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    let g = tl.add_audio_xfade(1, 10, 3, Curve::Linear).unwrap().add_audio_xfade(1, 20, 3, Curve::EqualPower).unwrap();
    let s = g.swap_runs(1, 0, 2, 3).unwrap();
    assert_eq!(s.tracks[1].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 15)]);
    assert_eq!(
        s.audio_xfades,
        vec![AudioXfade { track: 1, at: 5, dur: 3, curve: Curve::EqualPower }, AudioXfade { track: 1, at: 15, dur: 3, curve: Curve::Linear }]
    );
    println!("striaclipswapaudio: run next 20 -> 5 carried, 10 -> 15 rode");
}

/// Refusals named `Swap`: the new outgoing B[50,60) has no handle; a DERIVED crossfade on the cut (its video partner
/// does not move). A gapped cut holds no record at all, and its plain swap goes through.
#[test]
fn striaclipswapaudio_refusals() {
    use timeline_core::Curve;
    let (tl, a, b) = base();
    let mut h = tl.clone();
    h.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 50, 60, 10)];
    let h = h.add_audio_xfade(1, 10, 4, Curve::Linear).unwrap();
    assert_eq!(h.swap_clips(1, 0), Err(EditError::Swap), "B as the outgoing has no handle past 60");
    let mut d = tl.clone();
    d.tracks[1].clips = d.tracks[0].clips.clone();
    let d = d.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert!(d.crossfade_at(1, 1).is_some(), "a derived crossfade on the audio cut");
    assert_eq!(d.swap_clips(1, 0), Err(EditError::Swap), "a derived crossfade stays a pin");
    let mut q = tl.clone();
    q.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 11)];
    assert_eq!(q.add_audio_xfade(1, 11, 4, Curve::Linear), Err(EditError::Transition), "no record on a gapped cut");
    assert!(q.swap_clips(1, 0).is_ok());
    println!("striaclipswapaudio: handle and derived refused, gapped cut plain");
}

/// A derived crossfade follows a carried video transition only in two swaps: V1 and A1 both A[0,10)@0 | B[20,26)@10
/// under a dissolve 5 at 10; the video swap carries it to 6 and the audio cut is plain (the one-op gap, owed
/// NLE-CLIP-SWAP-LINK); the audio swap after it pairs again at 6 with the transition's length.
#[test]
fn striaclipswapaudio_derived_follows_in_two_swaps() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(g.crossfade_at(1, 1), Some(Crossfade { at: 10, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    let v = g.swap_clips(0, 0).unwrap();
    assert_eq!(v.tracks[0].transitions[0].at, 6);
    assert_eq!(v.crossfade_at(1, 1), None, "one video swap: the audio cut is plain");
    let s = v.swap_clips(1, 0).unwrap();
    assert_eq!(s.crossfade_at(1, 1), Some(Crossfade { at: 6, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    println!("striaclipswapaudio: derived crossfade back at 6 after the audio swap");
}
// ---- STRIAEXTRACTMARKS (LEDGER SR9263): lift / extract a tick range on every track (named tail block) ----

/// base() with A1 A[0,20)@0: V1 A[0,10)@0 B[20,30)@10, A1 A[0,20)@0, both tracks crossing ticks 5 and 15.
fn striaextractmarks_base() -> Timeline {
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 20, 0)];
    tl.validate().unwrap();
    tl
}

/// `lift_range(5, 15)` cuts every clip spanning 5 or 15 and removes what lies between on BOTH tracks, leaving the gap.
#[test]
fn striaextractmarks_lift_range_cuts_and_leaves_gaps() {
    let tl = striaextractmarks_base();
    let (a, b) = (SourceId(0), SourceId(1));
    let got = tl.lift_range(5, 15).unwrap();
    assert_eq!(got.tracks[0].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(b, 25, 30, 15)]);
    assert_eq!(got.tracks[1].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(a, 15, 20, 15)]);
    assert_eq!(got.end(), 20);
    println!("striaextractmarks: lift 5..15 -> V1 {:?}", got.tracks[0].clips);
}

/// `extract_range(5, 15)` also closes the gap by 10 on every track, so V1 and A1 stay in sync.
#[test]
fn striaextractmarks_extract_range_closes_every_track() {
    let tl = striaextractmarks_base();
    let (a, b) = (SourceId(0), SourceId(1));
    let got = tl.extract_range(5, 15).unwrap();
    assert_eq!(got.tracks[0].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(b, 25, 30, 5)]);
    assert_eq!(got.tracks[1].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(a, 15, 20, 5)]);
    assert_eq!(got.end(), 10);
    println!("striaextractmarks: extract 5..15 -> end {}", got.end());
}

/// Refused by name, nothing changed: an empty or inverted range and a range with nothing in it are `Range`; a lift
/// on or across a transitioned cut takes the join with the lifted material (STRIAEXTRACTXFADETRIM SR9869: was `Transition`).
#[test]
fn striaextractmarks_refusals() {
    let tl = striaextractmarks_base();
    assert_eq!(tl.lift_range(5, 5), Err(EditError::Range));
    assert_eq!(tl.extract_range(15, 5), Err(EditError::Range));
    assert_eq!(tl.lift_range(40, 50), Err(EditError::Range));
    let x = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    assert!(x.lift_range(10, 15).is_ok_and(|t| t.tracks[0].transitions.is_empty())); // STRIAEXTRACTKEYS (SR9280): one wholly inside is dropped with the material; STRIAEXTRACTXFADETRIM (SR9869): a join ON the in mark too (was Transition)
    assert!(x.extract_range(5, 11).is_ok_and(|t| t.tracks[0].transitions.is_empty())); // STRIAEXTRACTXFADETRIM (SR9869): a join cut inside and reaching across the out mark is dropped (was Handle at the split)
    println!("striaextractmarks: refusals {} / {}", EditError::Range, EditError::Transition);
}

/// The editor's words: no marks is `NoMarks` and commits nothing; nothing between is `Range`; `extract-marks` over
/// marks 5..15 is ONE undo step, keeps the in mark and clears the out; undo restores.
#[test]
fn striaextractmarks_editor_words() {
    use timeline_core::editor::EditorState;
    let tl = striaextractmarks_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("lift-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    assert_eq!(st.verb("extract-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    assert_eq!(st.undo_depth(), 0);
    let mut st = EditorState::new(tl.set_marks((Some(40), Some(50))).unwrap());
    assert_eq!(st.verb("lift-marks"), Some(Err(EditError::Range)));
    assert_eq!(st.undo_depth(), 0);
    let marked = tl.set_marks((Some(5), Some(15))).unwrap();
    let mut st = EditorState::new(marked.clone());
    assert_eq!(st.verb("extract-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline, marked.extract_range(5, 15).unwrap().set_marks((Some(5), None)).unwrap());
    assert_eq!(st.timeline.marks, (Some(5), None));
    assert!(st.undo());
    assert_eq!(st.timeline, marked);
    assert_eq!(st.verb("lift-marks"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), Some(15)), 1));
    println!("striaextractmarks: editor words, one undo step each");
}
// ---- STRIACLIPHEAL (LEDGER SR9261): the inverse of split, one through edit healed (named tail block) ----

/// V1's A[0,10)@0, gained, faded, half opaque and keyed, split at 5 heals back to itself (the head's fade-in, the tail's
/// fade-out); A1's plain split heals too. Refused by name: A then B (two sources), a gap, a tail gain that differs, a
/// dissolve on the cut, an explicit audio crossfade on A1's cut (`Heal`); no clip after the last (`NoClip`), track 9.
#[test]
fn striaclipheal_heal_inverts_split() {
    use timeline_core::{Curve, OpacityKeys, TransitionKind};
    let (mut tl, a, _) = base();
    let keys = OpacityKeys::NONE.with(2, 20).unwrap().with(8, 80).unwrap();
    tl.tracks[0].clips[0] = Clip::new(a, 0, 10, 0).gained(-600).faded(2, 3).with_opacity(50).with_opacity_keys(keys);
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let cut = tl.split(0, 5).unwrap();
    assert_eq!(cut.tracks[0].clips.len(), 3);
    assert_eq!(cut.heal(0, 0).unwrap(), tl, "heal undoes split");
    assert_eq!(tl.heal(0, 0), Err(EditError::Heal), "A then B: two sources");
    let gap = cut.trim_out(0, 0, 4).unwrap();
    assert_eq!(gap.heal(0, 0), Err(EditError::Heal), "a gap at the cut");
    let loud = cut.set_gain(0, 1, 0).unwrap();
    assert_eq!(loud.heal(0, 0), Err(EditError::Heal), "the tail's gain differs");
    let dissolved = cut.add_transition(0, 5, TransitionKind::Dissolve, 2).unwrap();
    assert_eq!(dissolved.heal(0, 0), Err(EditError::Heal), "a dissolve on the cut");
    let audio = cut.split(1, 5).unwrap();
    assert_eq!(audio.heal(1, 0).unwrap(), cut, "A1's split heals");
    let xf = audio.add_audio_xfade(1, 5, 2, Curve::Linear).unwrap();
    assert_eq!(xf.heal(1, 0), Err(EditError::Heal), "an audio crossfade on the cut");
    assert_eq!(cut.heal(0, 2), Err(EditError::NoClip));
    assert_eq!(cut.heal(9, 0), Err(EditError::NoTrack));
    println!("striaclipheal: split(5) then heal(0, 0) is the original clip; six refusals by name");
}

/// The `heal` word over V1's A cut in three: the three pieces selected heal into one clip in ONE commit, selected; undo
/// restores the pieces. Refused with nothing changed: no selection (`NoClip`), two pieces that are not neighbours, the last
/// piece of A beside B (`Heal`).
#[test]
fn striaclipheal_word_heals_the_selection_in_one_commit() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let pieces = tl.split(0, 3).unwrap().split(0, 6).unwrap();
    let mut st = EditorState::new(pieces.clone());
    assert_eq!(EditorState::new(tl.clone()).verb("heal"), Some(Err(EditError::Heal))); // STRIACLIPHEALMORE (SR9281): a bare heal walks every track; base() has no through edit
    st.select(0, 0).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.verb("heal"), Some(Err(EditError::Heal)), "not neighbours");
    st.select(0, 2).unwrap();
    st.select_add(0, 3).unwrap();
    assert_eq!(st.verb("heal"), Some(Err(EditError::Heal)), "the last piece of A and B");
    assert_eq!((st.timeline == pieces, st.undo_depth()), (true, 0), "a refusal changes nothing");
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    st.select_add(0, 2).unwrap();
    assert_eq!(st.verb("heal"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    assert_eq!((st.undo_depth(), st.selection, st.set.clone()), (1, Some((0, 0)), vec![(0, 0)]));
    assert!(st.undo());
    assert_eq!(st.timeline, pieces);
    println!("striaclipheal: three pieces -> one clip, one undo step");
}
// ---- STRIASPLITCOUNT (LEDGER SR9277): every selected clip cut into n equal pieces (named tail block) ----

/// `Timeline::split_count`: B[20,30)@10 by 3 is 4 + 3 + 3 and A[0,10)@0 by 4 is 3 + 3 + 2 + 2 (the remainder ticks one
/// each to the first pieces); n under 2, a clip shorter than n (refusing the whole word) and more than
/// `SPLIT_EVERY_MAX` pieces are `SplitCount`; no pick is `NoClip`.
#[test]
fn striasplitcount_model_equal_pieces() {
    let (tl, a, b) = base();
    let t2 = tl.split_count(&[(0, 1)], 3).unwrap();
    assert_eq!(
        t2.tracks[0].clips,
        vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 24, 10), Clip::new(b, 24, 27, 14), Clip::new(b, 27, 30, 17)]
    );
    let t4 = tl.split_count(&[(0, 0)], 4).unwrap();
    let lens: Vec<i64> = t4.tracks[0].clips.iter().map(|c| c.len()).collect();
    assert_eq!(lens, vec![3, 3, 2, 2, 10]);
    assert_eq!(tl.split_count(&[(0, 0)], 1), Err(EditError::SplitCount));
    assert_eq!(tl.split_count(&[(0, 0), (0, 1)], 11), Err(EditError::SplitCount), "both clips are 10 ticks");
    assert_eq!(tl.split_count(&[], 2), Err(EditError::NoClip));
    let mut long = Timeline::new(25);
    let s = long.add_source("L", 1000);
    long.add_track(Kind::Video);
    long.tracks[0].clips = vec![Clip::new(s, 0, 300, 0), Clip::new(s, 300, 600, 300)];
    assert_eq!(long.split_count(&[(0, 0), (0, 1)], 200), Err(EditError::SplitCount), "400 pieces > SPLIT_EVERY_MAX");
    assert_eq!(long.split_count(&[(0, 0), (0, 1)], 128).unwrap().tracks[0].clips.len(), 256);
    println!("striasplitcount: B by 3 -> {:?}", t2.tracks[0].clips.iter().map(|c| (c.at, c.len())).collect::<Vec<_>>());
}

/// `split-count <n>` is ONE undo step and selects the pieces (the primary on its clip's head); each refusal is named
/// and changes nothing.
#[test]
fn striasplitcount_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("split-count 2"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    st.selection = Some((0, 1));
    let d0 = st.undo_depth();
    assert_eq!(st.verb("split-count 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.split_count(&[(0, 0), (0, 1)], 2).unwrap());
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (0, 3)]);
    assert_eq!(st.selection, Some((0, 2)), "the primary B's head piece");
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    let mut bad = EditorState::new(tl.clone());
    bad.select(0, 1).unwrap();
    for w in ["split-count", "split-count x", "split-count 1", "split-count 2 3", "split-count 11"] {
        assert_eq!(bad.verb(w), Some(Err(EditError::SplitCount)), "{w}");
        assert_eq!((bad.undo_depth(), &bad.timeline), (0, &tl), "{w}");
    }
    println!("striasplitcount: set after the word {:?}", st.set);
}

// ---- STRIALABELELIDE (LEDGER SR9271): every clip label fitted, its tokens kept whole (named tail block) ----

/// The labels `view::paint` draws for clip B (A is the short reel `A`), under a hook that measures 7 px per char when
/// `measures` (B's body leaves 75 px for its label: 10 chars) and answers no width otherwise.
fn strialabelelide_b_label(reel: &str, size: timeline_core::SizePolicy, pct: u8, measures: bool) -> String {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Canvas, Order, Text};
    struct Cell(Vec<String>, bool);
    impl Text for Cell {
        fn text(&mut self, _: &mut Canvas, s: &str, _: f32, _: f32, _: (i32, i32)) {
            self.0.push(String::from(s));
        }
        fn width(&self, s: &str) -> Option<f32> {
            self.1.then(|| 7.0 * s.chars().count() as f32)
        }
    }
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source(reel, 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let tl = tl.set_size_policy(b, size).unwrap().set_opacity(&[(0, 1)], pct).unwrap();
    let mut rec = Cell(Vec::new(), measures);
    view::paint(&EditorState::new(tl), 320, 160, Order::Rgba, Some(&mut rec as &mut dyn Text), None);
    let labels: Vec<String> = rec.0.into_iter().filter(|s| !s.contains(':')).collect();
    assert_eq!(labels.len(), 2, "two clip labels: {labels:?}");
    assert_eq!(labels[0], "A");
    labels[1].clone()
}

/// An UNNAMED reel wider than its body ends in the ellipsis (SR9251 elided only a named clip); a short one reads whole.
#[test]
fn strialabelelide_unnamed_reel_elides() {
    use timeline_core::SizePolicy::Letterbox;
    assert_eq!(strialabelelide_b_label("Kids_720p_reel", Letterbox, 100, true), "Kids_720p\u{2026}");
    assert_eq!(strialabelelide_b_label("Kids", Letterbox, 100, true), "Kids");
    println!("strialabelelide: unnamed reel elides to Kids_720p\u{2026}");
}

/// The tokens after the reel text are kept whole and dropped last-first: the percent goes before the size token, and
/// only when the elided reel text would keep no char before the ellipsis.
#[test]
fn strialabelelide_tokens_drop_last_first() {
    use timeline_core::SizePolicy::{Fill, Letterbox};
    assert_eq!(strialabelelide_b_label("Kids_720p_reel", Fill, 50, true), "Kids\u{2026} fill", "the percent dropped first");
    assert_eq!(strialabelelide_b_label("Abcdefgh", Letterbox, 50, true), "Abcde\u{2026} 50%", "the token kept, the reel elided");
    assert_eq!(strialabelelide_b_label("Abc", Fill, 100, true), "Abc fill", "fits: whole");
    println!("strialabelelide: tokens kept whole, dropped last-first");
}

/// A hook that answers no width (the recorders) gets every label composed exactly as before.
#[test]
fn strialabelelide_no_width_unchanged() {
    use timeline_core::SizePolicy::{Fill, Letterbox};
    assert_eq!(strialabelelide_b_label("Kids_720p_reel", Letterbox, 100, false), "Kids_720p_reel");
    assert_eq!(strialabelelide_b_label("Kids_720p_reel", Fill, 50, false), "Kids_720p_reel fill 50%");
    println!("strialabelelide: no width, labels as before");
}

// ---- STRIASELECTMARKSMORE (LEDGER SR9276): select-marks track scopes the marks pick to the primary's track (named tail block) ----

/// `select-marks track [touch]` (either order) keeps SR9262's marks picks on the primary's track only (V1 [0,10) [10,20)
/// [20,30); V2 B[5,15) [20,30)); the note names the one track; no undo step, timeline untouched.
#[test]
fn striaselectmarksmore_track_scope_inside_touch_and_order() {
    let mut st = striaselectfwd_state();
    st.set_marks((Some(5), Some(20))).unwrap();
    let (tl, d0) = (st.timeline.clone(), st.undo_depth());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("select-marks track"), Some(Ok(())));
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0)], Some((1, 0))));
    assert_eq!(st.select_note("select-marks track"), "select-marks track: 1 clip on V2");
    assert_eq!(st.verb("select-marks track touch"), Some(Ok(())));
    assert_eq!(st.set, vec![(1, 0)]);
    assert_eq!(st.verb("select-marks touch track"), Some(Ok(())));
    assert_eq!(st.set, vec![(1, 0)]);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-marks track touch"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1)]);
    assert_eq!(st.verb("select-marks track"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 1)]);
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, d0), "a view word: no commit");
    println!("striaselectmarksmore: track scope inside / touch / either order, no undo step");
}

/// Nothing selected is `EditError::NoClip` (before the marks), a selection with no marks `EditError::NoMarks`, nothing
/// inside on the primary's track `EditError::Select` with the set kept; a repeated or other argument is not the word.
#[test]
fn striaselectmarksmore_refusals() {
    let mut st = striaselectfwd_state();
    assert_eq!(st.verb("select-marks track"), Some(Err(EditError::NoClip)));
    assert!(st.set.is_empty());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-marks track"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    st.set_marks((Some(11), Some(14))).unwrap();
    assert_eq!(st.verb("select-marks track"), Some(Err(EditError::Select)), "no V1 clip wholly inside 11..14");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    assert_eq!(st.verb("select-marks track track"), None);
    assert_eq!(st.verb("select-marks track x"), None);
    assert_eq!(st.verb("select-marks touch touch"), None);
    println!("striaselectmarksmore: refusals by name: {} / {} / {}", EditError::NoClip, EditError::NoMarks(timeline_core::Unmarked::Both), EditError::Select);
}

// ---- STRIASNAPSHOTPICK (LEDGER SR9273): keep / restore with no name typed (named tail block) ----

/// A bare `snapshot` keeps `snap-1` then `snap-2` with no undo step; after dropping `snap-1` the next bare keep takes
/// `snap-1` again (the lowest free); a bare `snapshot-restore` puts back the newest as ONE undo step; an empty store
/// refuses it by `EditError::Snapshot`.
#[test]
fn striasnapshotpick_auto_name_and_newest() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("snapshot-restore"), Some(Err(EditError::Snapshot)), "an empty store");
    assert_eq!(st.snapshot_auto_name(), "snap-1");
    assert_eq!(st.verb("snapshot"), Some(Ok(())));
    assert_eq!(st.verb("snapshot"), Some(Ok(())));
    assert_eq!((st.snapshot_names(), st.undo_depth()), (vec!["snap-1", "snap-2"], 0), "no commit");
    assert_eq!(st.verb("snapshot-drop snap-1"), Some(Ok(())));
    assert_eq!(st.snapshot_auto_name(), "snap-1", "the lowest free number");
    st.select(0, 0).unwrap();
    st.seek(5);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_ne!(st.timeline, tl);
    assert_eq!(st.verb("snapshot"), Some(Ok(())));
    assert_eq!(st.snapshot_names(), vec!["snap-2", "snap-1"], "the new keep is the newest");
    assert_eq!(st.snapshot_auto_name(), "snap-3");
    let edited = st.timeline.clone();
    assert_eq!(st.verb("snapshot-restore snap-2"), Some(Ok(())));
    assert_eq!((st.timeline == tl, st.undo_depth()), (true, 2));
    assert_eq!(st.verb("snapshot-restore"), Some(Ok(())));
    assert_eq!((st.timeline == edited, st.undo_depth()), (true, 3), "the newest (snap-1) back: one commit");
    println!("striasnapshotpick: bare keep snap-1, snap-2; drop snap-1 -> next snap-1; bare restore -> the newest, one undo step");
}
// ---- STRIAMARKSELECTION (LEDGER SR9272): the export marks set to the selection's / the shown clip's span (named tail block) ----

/// V1 A[0,10)@0 and A[10,20)@15, V2 A[20,26)@5: `mark-selection` over V1's second clip and V2's clip marks (5, 25) in ONE
/// undo step (the same again commits nothing, `undo` clears it); with nothing selected it is refused as `NoClip` and nothing
/// moves; `mark-clip` marks the clip the picture shows (V2 over V1 at 7, V1 at 2) and is refused in a gap of both and past
/// the end.
#[test]
fn striamarkselection_marks_span_and_shown_clip() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 15)];
    tl.tracks[1].clips = vec![Clip::new(a, 20, 26, 5)];
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 1), (1, 0)], false);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("mark-selection"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), Some(25)), d0 + 1));
    assert_eq!(st.verb("mark-selection"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same marks again commit nothing");
    assert!(st.undo());
    assert_eq!(st.timeline.marks, (None, None));
    st.deselect();
    let (tl1, d1) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("mark-selection"), Some(Err(EditError::NoClip)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl1, d1));
    st.seek(7);
    assert_eq!(st.verb("mark-clip"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(5), Some(11)), "V2's clip shows over V1's at 7");
    st.seek(2);
    assert_eq!(st.verb("mark-clip"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(0), Some(10)));
    let m = st.timeline.marks;
    st.seek(12);
    assert_eq!(st.verb("mark-clip"), Some(Err(EditError::NoClip)));
    let e = st.timeline.end();
    st.seek(e);
    assert_eq!(st.verb("mark-clip"), Some(Err(EditError::NoClip)));
    assert_eq!(st.timeline.marks, m);
    println!("striamarkselection: mark-selection -> (5, 25); mark-clip at 7 -> (5, 11), at 2 -> (0, 10); gap / end -> NoClip");
}
// ---- STRIACROPMARKS (LEDGER SR9275): every clip cropped to the export marks (named tail block) ----

/// Over `base()` (V1 A[0,10)@0, B[20,30)@10): marks 12..18 lift A (wholly before) and trim B to both marks; one out mark
/// at 5 trims A and lifts B; marks 0..20 change nothing (`NoClip`); no mark is `NoMarks`; a dissolve on the A|B cut and
/// an in mark at 10 refuse the lift of A by the lift's own error (`Transition`).
#[test]
fn striacropmarks_crops_to_the_marks() {
    use timeline_core::TransitionKind;
    let (tl, a, b) = base();
    let mid = tl.set_marks((Some(12), Some(18))).unwrap().crop_to_marks().unwrap();
    assert_eq!(mid.tracks[0].clips, vec![Clip::new(b, 22, 28, 12)]);
    let head = tl.set_marks((None, Some(5))).unwrap().crop_to_marks().unwrap();
    assert_eq!(head.tracks[0].clips, vec![Clip::new(a, 0, 5, 0)]);
    assert_eq!(tl.set_marks((Some(0), Some(20))).unwrap().crop_to_marks(), Err(EditError::NoClip));
    assert_eq!(tl.crop_to_marks(), Err(EditError::NoMarks(timeline_core::Unmarked::Both)));
    let dec = tl.add_transition(0, 10, TransitionKind::Dissolve, 4).unwrap();
    assert_eq!(dec.set_marks((Some(10), None)).unwrap().crop_to_marks(), Err(EditError::Transition));
    println!("striacropmarks: marks 12..18 -> B[22,28)@12; out 5 -> A[0,5)@0");
}

/// The editor word is ONE commit: `crop-marks` pushes one undo step, drops the selection, and `undo` restores the timeline.
#[test]
fn striacropmarks_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.set_marks((Some(12), Some(18))).unwrap());
    st.select(0, 1).unwrap();
    let (before, d0) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.verb("crop-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!((st.timeline.tracks[0].clips.len(), st.selection), (1, None));
    assert!(st.undo());
    assert_eq!(st.timeline, before);
    println!("striacropmarks: one word, one undo step");
}
// ---- STRIAEXTRACTKEYS (LEDGER SR9280): the transitions and audio crossfades wholly inside a lifted range dropped (named tail block) ----

/// striaextractmarks_base() with A1 A[0,10)@0 B[20,30)@10 (V1's cut mirrored), a Dissolve at 10 dur 2 on V1 and an
/// explicit audio crossfade at 10 dur 2 on A1: both joins wholly inside 5..15.
fn striaextractkeys_decorated() -> (Timeline, Timeline) {
    let mut plain = striaextractmarks_base();
    let (a, b) = (SourceId(0), SourceId(1));
    plain.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    plain.validate().unwrap();
    let x = plain.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    let x = x.add_audio_xfade(1, 10, 2, timeline_core::Curve::EqualPower).unwrap();
    (plain, x)
}

/// A join wholly inside the marked span goes with the material: `lift_range` / `extract_range` are taken, leave no
/// transition and no audio crossfade, and equal the same op on the undecorated timeline.
#[test]
fn striaextractkeys_inner_joins_drop_with_the_material() {
    let (plain, x) = striaextractkeys_decorated();
    let lifted = x.lift_range(5, 15).unwrap();
    assert!(lifted.tracks[0].transitions.is_empty() && lifted.audio_xfades.is_empty());
    assert_eq!(lifted, plain.lift_range(5, 15).unwrap());
    let closed = x.extract_range(5, 15).unwrap();
    assert!(closed.tracks[0].transitions.is_empty() && closed.audio_xfades.is_empty());
    assert_eq!(closed, plain.extract_range(5, 15).unwrap());
    assert_eq!(closed.end(), 10);
    println!("striaextractkeys: inner joins dropped, lift 5..15 -> V1 {:?}", lifted.tracks[0].clips);
}

/// STRIAEXTRACTXFADETRIM (SR9869): a join ON a mark tick, or cut inside and reaching across the out mark, is dropped:
/// each op equals the same op on the undecorated timeline; the input is unchanged (the ops are pure).
#[test]
fn striaextractkeys_joins_on_or_across_a_mark_drop() {
    let (plain, x) = striaextractkeys_decorated();
    let before = x.clone();
    assert_eq!(x.lift_range(10, 15), plain.lift_range(10, 15)); // STRIAEXTRACTXFADETRIM (SR9869): was Err(Transition)
    assert_eq!(x.extract_range(5, 10), plain.extract_range(5, 10)); // STRIAEXTRACTXFADETRIM (SR9869): was Err(Transition)
    assert_eq!(x.lift_range(5, 11), plain.lift_range(5, 11)); // STRIAEXTRACTXFADETRIM (SR9869): was Err(Handle)
    assert_eq!(x.extract_range(5, 11), plain.extract_range(5, 11)); // STRIAEXTRACTXFADETRIM (SR9869): was Err(Handle)
    assert_eq!(x, before);
    println!("striaextractkeys: joins on a mark / across the out mark dropped, lift 10..15 -> V1 {:?}", x.lift_range(10, 15).map(|t| t.tracks[0].clips.clone()));
}
// ---- STRIACLIPSWAPSYNC (LEDGER SR9279): the swap carries the mirroring clips of every other track (named tail block) ----

/// V1 = A1 = A[0,10)@0 | B[20,30)@10, A2 = A[0,15)@0 (no mirror): the sync swap from V1 or from A1 gives V1 = A1 =
/// B@0, A@10 and leaves A2 alone; `swap-next sync` through EditorState is the same value, one undo step.
#[test]
fn striaclipswapsync_mirrors_swap_in_one_op() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let k = tl.add_track(Kind::Audio);
    tl.tracks[k].clips = vec![Clip::new(a, 0, 15, 0)];
    let want = vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10)];
    let s = tl.swap_runs_sync(0, 0, 1, 2).unwrap();
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[k].clips, tl.tracks[k].clips, "a track that does not mirror is left alone");
    assert_eq!(tl.swap_runs_sync(1, 0, 1, 2).unwrap(), s, "from the audio track: the same value");
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next sync"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline, st.selection), (d0 + 1, &s, Some((1, 1))));
    assert_eq!(st.verb("swap-prev sync"), Some(Ok(())));
    assert_eq!(st.timeline, tl, "and back");
    println!("striaclipswapsync: V1 and A1 swapped in one op, A2 alone");
}

/// SR9265 (d)'s ground (V1 = A1 = A[0,10)@0 | B[20,26)@10 under a dissolve 5 at 10): from the AUDIO track the sync swap
/// is the video swap then the audio swap in one op, and the derived crossfade is back at 6; the bare audio swap stays refused.
#[test]
fn striaclipswapsync_derived_crossfade_follows() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(g.swap_clips(1, 0), Err(EditError::Swap), "the bare audio swap: a derived crossfade pins");
    let s = g.swap_runs_sync(1, 0, 1, 2).unwrap();
    assert_eq!(s, g.swap_clips(0, 0).unwrap().swap_clips(1, 0).unwrap(), "video first, then audio");
    assert_eq!(s.crossfade_at(1, 1), Some(Crossfade { at: 6, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    println!("striaclipswapsync: derived crossfade follows to 6 in one op");
}

/// A partly mirroring A1 is left alone; a mirroring V2 whose outer edge carries a dissolve swaps with V1 and keeps the
/// dissolve on 20, now after A (STRIACLIPSWAPEDGEPLAIN SR10162); the selected track's own errors are the bare op's.
#[test]
fn striaclipswapsync_refusals_and_partial() {
    let (tl, a, b) = base();
    let mut p = tl.clone();
    p.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)];
    assert_eq!(p.swap_runs_sync(0, 0, 1, 2), p.swap_clips(0, 0), "a partial mirror is left alone");
    let mut v = tl.clone();
    let k = v.add_track(Kind::Video);
    v.tracks[k].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 50, 20)];
    let v = v.add_transition(k, 20, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    assert!(v.swap_clips(0, 0).is_ok());
    assert_eq!(v.swap_runs_sync(0, 0, 1, 2).map(|s| s.tracks[k].transitions.iter().map(|x| x.at).collect::<Vec<_>>()), Ok(vec![20]), "STRIACLIPSWAPEDGEPLAIN (SR10162): the mirror's outer-edge dissolve is carried on 20 (A's handle 90, A[40,50) 10 long)");
    assert_eq!(tl.swap_runs_sync(5, 0, 1, 2), Err(EditError::NoTrack));
    assert_eq!(tl.swap_runs_sync(0, 1, 2, 3), tl.swap_runs(0, 1, 2, 3), "no neighbour: the bare op's refusal");
    println!("striaclipswapsync: partial mirror alone, mirror edge carried");
}
// ---- STRIACLIPHEALMORE (LEDGER SR9281): the one through-edit test, the bare heal and the `through` word (named tail block) ----

/// `Timeline::through` is true on V1's A split at 5 and false where `heal` refuses: A then B, no clip after the last, track
/// 9, a gap, a dissolve on the cut, an audio crossfade on A1's cut; `heal` refuses `Heal` exactly where `through` is false.
#[test]
fn striacliphealmore_through_is_what_heal_joins() {
    use timeline_core::{Curve, TransitionKind};
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let cut = tl.split(0, 5).unwrap();
    assert!(cut.through(0, 0));
    assert!(!cut.through(0, 1), "A then B");
    assert!(!cut.through(0, 2), "no clip after the last");
    assert!(!cut.through(9, 0), "no track 9");
    let gap = cut.trim_out(0, 0, 4).unwrap();
    let dissolved = cut.add_transition(0, 5, TransitionKind::Dissolve, 2).unwrap();
    let audio = cut.split(1, 5).unwrap();
    let xf = audio.add_audio_xfade(1, 5, 2, Curve::Linear).unwrap();
    assert!(!gap.through(0, 0) && !dissolved.through(0, 0) && audio.through(1, 0) && !xf.through(1, 0));
    for (t, tr, i) in [(&cut, 0, 0), (&cut, 0, 1), (&gap, 0, 0), (&dissolved, 0, 0), (&audio, 1, 0), (&xf, 1, 0)] {
        assert_eq!(t.heal(tr, i).is_ok(), t.through(tr, i), "track {tr} cut {i}");
        if !t.through(tr, i) {
            assert_eq!(t.heal(tr, i), Err(EditError::Heal));
        }
    }
    println!("striacliphealmore: through(0, 0) on the split; five falses; heal agrees on six cuts");
}

/// A bare `heal` (nothing selected) over V1's A cut in three and A1's A cut in two heals every through edit on every track
/// in ONE commit (B stays its own clip); undo restores the pieces; on `base()` (no through edit) it refuses `Heal` with
/// nothing changed and no undo step.
#[test]
fn striacliphealmore_bare_heal_heals_every_track_in_one_commit() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let pieces = tl.split(0, 3).unwrap().split(0, 6).unwrap().split(1, 5).unwrap();
    assert_eq!((pieces.tracks[0].clips.len(), pieces.tracks[1].clips.len()), (4, 2));
    let mut st = EditorState::new(pieces.clone());
    assert_eq!(st.verb("heal"), Some(Ok(())));
    assert_eq!(st.timeline, tl);
    assert_eq!((st.undo_depth(), st.selection), (1, None));
    assert!(st.undo());
    assert_eq!(st.timeline, pieces);
    let (plain, _, _) = base();
    let mut none = EditorState::new(plain.clone());
    assert_eq!(none.verb("heal"), Some(Err(EditError::Heal)));
    assert_eq!((none.timeline == plain, none.undo_depth()), (true, 0));
    println!("striacliphealmore: bare heal 4+2 clips -> 2+1 in one commit; base() refused");
}

/// The `through` word selects every clip on a through edit (V1's three A pieces, A1's two halves; not B) through the one
/// selection road: no undo step, the timeline unchanged; with none found nothing is selected.
#[test]
fn striacliphealmore_through_word_selects_without_a_commit() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let pieces = tl.split(0, 3).unwrap().split(0, 6).unwrap().split(1, 5).unwrap();
    let mut st = EditorState::new(pieces.clone());
    st.select(0, 3).unwrap();
    assert_eq!(st.verb("through"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]);
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!((st.timeline == pieces, st.undo_depth()), (true, 0));
    assert_eq!(st.select_through(), 5);
    let (plain, _, _) = base();
    let mut none = EditorState::new(plain);
    none.select(0, 0).unwrap();
    assert_eq!(none.select_through(), 0);
    assert_eq!((none.selection, none.set.is_empty()), (None, true));
    println!("striacliphealmore: through selects 5 clips, no undo step; none found -> nothing selected");
}
// ---- STRIAGOTOSELECTION (LEDGER SR9288): the playhead to the selection (named tail block) ----

/// `goto-sel` seeks to the selection's earliest start, `end` to its latest end, `next` / `prev` step its starts in tick
/// order (wrapping); none commits; nothing selected is refused by name; a bad word is not an editor word.
#[test]
fn striagotoselection_seeks_through_the_selection() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 2), (0, 1)], false);
    assert_eq!(st.verb("goto-sel"), Some(Ok(())));
    assert_eq!(st.playhead, 10);
    assert_eq!(st.verb("goto-sel end"), Some(Ok(())));
    assert_eq!(st.playhead, 35);
    st.seek(0);
    for want in [10, 25, 10] {
        assert_eq!(st.verb("goto-sel next"), Some(Ok(())));
        assert_eq!(st.playhead, want, "next");
    }
    st.seek(25);
    for want in [10, 25] {
        assert_eq!(st.verb("goto-sel prev"), Some(Ok(())));
        assert_eq!(st.playhead, want, "prev");
    }
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    assert_eq!(st.verb("goto-sel up"), None);
    st.deselect();
    st.seek(3);
    assert_eq!(st.verb("goto-sel"), Some(Err(EditError::NoClip)));
    assert_eq!(st.playhead, 3);
    println!("striagotoselection: start 10, end 35, next 10 25 10, prev 10 25");
}
// ---- STRIAMOVETOPLAYHEAD (LEDGER SR9287): the selection to the playhead (named tail block) ----

/// `move-here` lands the set's earliest start on the playhead as ONE `move_many` (every track, one undo step, the set
/// following); again at the same playhead it commits nothing; `move-here end` lands the latest end there and is refused
/// whole by the op's name when a clip would overlap (`Overlap`) or start below 0 (`Negative`); a single clip goes the
/// drag's single road (`move_clip`); nothing selected is `NoClip`; a malformed form is not the verb.
#[test]
fn striamovetoplayhead_set_lands_on_the_playhead() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 5, 12)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.select_add(1, 0).unwrap();
    st.seek(15);
    assert_eq!(st.verb("move-here"), Some(Ok(())));
    let moved = tl.move_many(&[(0, 1), (1, 0)], 5).unwrap();
    assert_eq!(st.timeline, moved);
    assert_eq!((st.undo_depth(), st.set.clone()), (1, vec![(0, 1), (1, 0)]));
    assert_eq!(st.verb("move-here"), Some(Ok(())), "a delta of 0");
    assert_eq!((st.undo_depth(), &st.timeline), (1, &moved));
    assert_eq!(st.verb("move-here end"), Some(Err(EditError::Overlap)), "B's end 25 to 15 puts B on A");
    assert_eq!((st.undo_depth(), &st.timeline), (1, &moved));
    st.select(1, 0).unwrap();
    st.seek(3);
    assert_eq!(st.verb("move-here end"), Some(Err(EditError::Negative)), "A1's end 22 to 3 starts it at -2");
    assert_eq!((st.undo_depth(), &st.timeline), (1, &moved));
    let mut one = EditorState::new(tl.clone());
    one.select(0, 1).unwrap();
    one.seek(20);
    assert_eq!(one.verb("move-here"), Some(Ok(())));
    assert_eq!(one.timeline, tl.move_clip(0, 1, 0, 20).unwrap());
    assert_eq!((one.undo_depth(), one.selected().map(|c| c.at)), (1, Some(20)));
    one.deselect();
    assert_eq!(one.verb("move-here"), Some(Err(EditError::NoClip)));
    assert_eq!(one.verb("move-here x"), None);
    assert_eq!(one.undo_depth(), 1);
    println!("striamovetoplayhead: set +5 in one step; end refused Overlap / Negative; single via move_clip");
}
// ---- STRIACLIPDURATION (LEDGER SR9286): every picked clip's length set exactly by its out edge (named tail block) ----

/// `Timeline::set_duration` on V1's A[0,10)@0, B[20,30)@10 (A 100 ticks, B 60): a shrink and a grow into the handle move
/// only the out edge; past the source, into a neighbour or under 1 tick is refused by name; the ripple trim moves what
/// follows, and a set of two is one running value.
#[test]
fn striaclipduration_set_duration_moves_the_out_edge() {
    let (tl, _, _) = base();
    let s = tl.set_duration(&[(0, 0)], 4, false).unwrap();
    assert_eq!((s.tracks[0].clips[0].src_out, s.tracks[0].clips[0].end()), (4, 4));
    assert_eq!(s.tracks[0].clips[1], tl.tracks[0].clips[1], "B untouched");
    let g = tl.set_duration(&[(0, 1)], 40, false).unwrap();
    assert_eq!((g.tracks[0].clips[1].src_out, g.tracks[0].clips[1].end()), (60, 50));
    assert_eq!(tl.set_duration(&[(0, 1)], 41, false), Err(EditError::OutOfSource));
    assert_eq!(tl.set_duration(&[(0, 0)], 11, false), Err(EditError::Overlap));
    let r = tl.set_duration(&[(0, 0)], 15, true).unwrap();
    assert_eq!((r.tracks[0].clips[0].end(), r.tracks[0].clips[1].at), (15, 15), "the ripple moves B");
    assert_eq!(tl.set_duration(&[(0, 0)], 0, false), Err(EditError::Duration));
    let both = tl.set_duration(&[(0, 0), (0, 1)], 5, true).unwrap();
    let (a, b) = (both.tracks[0].clips[0], both.tracks[0].clips[1]);
    assert_eq!(((a.src_in, a.src_out, a.at), (b.src_in, b.src_out, b.at)), ((0, 5, 0), (20, 25, 5)));
    println!("striaclipduration: A 4 / B 40 / ripple 15 / both 5 ripple");
}

/// `duration 4` is ONE undo step and undo restores; the same length again commits nothing; a timecode reads at the fps;
/// every bad shape is `Duration`, no selection `NoClip`, another first word not this verb.
#[test]
fn striaclipduration_duration_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("duration 4"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("duration 4"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline, tl.set_duration(&[(0, 0)], 4, false).unwrap());
    assert_eq!(st.verb("duration 4"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same length commits nothing");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("duration 00:00:00:06"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| c.len()), Some(6), "six frames at 25 fps");
    for bad in ["duration", "duration x", "duration 3 left", "duration 3 ripple x", "duration -2"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::Duration)), "{bad}");
    }
    assert_eq!(st.verb("durations 3"), None);
    println!("striaclipduration: duration word one commit");
}
// ---- STRIAGAPWORDS (LEDGER SR9289): a track's gaps, the one-gap close and the four gap words (named tail block) ----

/// A (100), B (60), C (60); V1 holds A[0,10)@0, a gap 10..15, B[20,30)@15 and C[0,10)@25 butted; A1 empty.
fn striagapwords_tl() -> (Timeline, SourceId, SourceId, SourceId) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    let c = tl.add_source("C", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 15), Clip::new(c, 0, 10, 25)];
    tl.validate().unwrap();
    (tl, a, b, c)
}

/// The scan: the inner gap, the leading one, none on a covered tick, past the last clip, an empty or a bad track.
#[test]
fn striagapwords_track_gaps_and_gap_at() {
    let (tl, _, _, _) = striagapwords_tl();
    assert_eq!(tl.track_gaps(0), vec![(10, 15)]);
    assert_eq!((tl.gap_at(0, 10), tl.gap_at(0, 14)), (Some((10, 15)), Some((10, 15))));
    assert_eq!((tl.gap_at(0, 9), tl.gap_at(0, 15), tl.gap_at(0, 35), tl.gap_at(0, 99)), (None, None, None, None));
    assert_eq!((tl.track_gaps(1), tl.track_gaps(9)), (vec![], vec![]));
    let mut lead = tl.clone();
    lead.tracks[0].clips[0].at = 3;
    lead.validate().unwrap();
    assert_eq!(lead.track_gaps(0), vec![(0, 3), (13, 15)]);
    assert_eq!(lead.gap_at(0, 0), Some((0, 3)));
    println!("striagapwords: gaps {:?} and leading {:?}", tl.track_gaps(0), lead.track_gaps(0));
}

/// `close_gap` moves every later clip of the track earlier by the gap, the butted dissolve on B|C rides, the other
/// track stays, the original is untouched; no gap at the tick is `Gap`, a bad track `NoTrack`.
#[test]
fn striagapwords_close_gap_rides_the_later_cut() {
    let (tl, a, b, c) = striagapwords_tl();
    let mut tl = tl.add_transition(0, 25, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 40, 0)];
    tl.validate().unwrap();
    let closed = tl.close_gap(0, 12).unwrap();
    assert_eq!(closed.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)]);
    assert_eq!((closed.tracks[0].transitions.len(), closed.tracks[0].transitions[0].at), (1, 20), "the dissolve rides");
    assert_eq!(closed.tracks[1], tl.tracks[1], "the other track never moves");
    assert_eq!(tl.tracks[0].clips[1].at, 15, "pure");
    assert_eq!(closed.close_gap(0, 12), Err(EditError::Gap));
    assert_eq!(tl.close_gap(0, 15), Err(EditError::Gap));
    assert_eq!(tl.close_gap(5, 12), Err(EditError::NoTrack));
    println!("striagapwords: close_gap(0, 12) -> B@10 C@20, dissolve at 20");
}

/// A to-black at the gap's start and a from-black at its end cannot ride (the gap is gone): the whole close is refused
/// `Transition`; a from-black on the first clip rides when the leading gap closes.
#[test]
fn striagapwords_close_gap_refuses_a_black_edge() {
    let (tl, a, _, _) = striagapwords_tl();
    let d = timeline_core::TransitionKind::Dissolve;
    let to = tl.add_transition_to_black(0, 10, d, 5).unwrap();
    assert_eq!(to.close_gap(0, 12), Err(EditError::Transition));
    let from = tl.add_transition_from_black(0, 15, d, 5).unwrap();
    assert_eq!(from.close_gap(0, 12), Err(EditError::Transition));
    let mut lead = tl.clone();
    lead.tracks[0].clips[0].at = 3;
    let lead = lead.add_transition_from_black(0, 3, d, 5).unwrap();
    let closed = lead.close_gap(0, 1).unwrap();
    assert_eq!(closed.tracks[0].clips[0], Clip::new(a, 0, 10, 0));
    assert_eq!((closed.tracks[0].transitions[0].at, closed.tracks[0].transitions[0].from_black), (0, true));
    assert_eq!(closed.track_gaps(0), vec![(10, 12)]);
    println!("striagapwords: black edges refused, the leading from-black rides to 0");
}

/// The four words through `EditorState::verb`: the steps move the playhead only (no undo step), `gap-select` marks the
/// gap (one commit, the same marks again none), `gap-close` is one commit; the track is the primary's, else the top
/// video track.
#[test]
fn striagapwords_editor_words() {
    use timeline_core::editor::EditorState;
    let (tl, _, b, c) = striagapwords_tl();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("gap-next"), Some(Ok(())));
    assert_eq!((st.playhead, st.undo_depth()), (10, 0));
    assert_eq!(st.verb("gap-next"), Some(Err(EditError::Gap)));
    assert_eq!(st.verb("gap-prev"), Some(Err(EditError::Gap)));
    st.seek(27);
    assert_eq!(st.verb("gap-prev"), Some(Ok(())));
    assert_eq!((st.playhead, st.undo_depth(), &st.timeline), (10, 0, &tl), "a view word");
    assert_eq!(st.verb("gap-select"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(10), Some(15)), 1));
    assert_eq!(st.verb("gap-select"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "the same marks commit nothing");
    assert_eq!(st.verb("gap-close"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(&st.timeline.tracks[0].clips[1..], &[Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)]);
    assert_eq!(st.verb("gap-select"), Some(Err(EditError::Gap)));
    assert_eq!(st.verb("gap-what"), None);
    assert_eq!(format!("{}", EditError::Gap), "no gap on the track here");
    // V2 (index 2, the top video track) holds C[0,5)@5: its leading gap is 0..5; selecting a V1 clip moves the words to V1.
    let mut two = tl.clone();
    let v2 = two.add_track(Kind::Video);
    two.tracks[v2].clips = vec![Clip::new(c, 0, 5, 5)];
    two.validate().unwrap();
    let mut st = EditorState::new(two);
    st.seek(2);
    assert_eq!(st.verb("gap-select"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(0), Some(5)));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("gap-close"), Some(Err(EditError::Gap)), "V1 is covered at 2");
    println!("striagapwords: gap-next 10, gap-select 10..15, gap-close one undo step, the top video track");
}
// ---- STRIASELECTSHORT (LEDGER SR9296): the short clips and the next short gap (named tail block) ----

/// V1 A[0,10)@0, B[0,2)@12, A[20,23)@16 (gaps 10..12 len 2, 14..16 len 2); A1 B[0,1)@0, A[0,10)@4 (gap 1..4 len 3).
/// `select-short 3` selects V1's 2- and A1's 1-tick clips (a timecode of 3 frames agrees) with no undo step and the
/// timeline unchanged; `select-gaps-short 4` steps 10 (V1) -> 14 (V1) -> wraps to 1 (A1) strictly after the playhead;
/// nothing shorter and a bad / missing / extra length are refused by name with the selection and the playhead untouched.
#[test]
fn striaselectshort_select_short_and_gap_seek() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 2, 12), Clip::new(a, 20, 23, 16)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 1, 0), Clip::new(a, 0, 10, 4)];
    tl.validate().unwrap();
    assert_eq!(tl.clips_shorter(3), vec![(0, 1), (1, 0)]);
    assert_eq!((tl.track_label(0), tl.track_label(1), tl.track_label(2)), ("V1".to_string(), "A1".to_string(), "-".to_string()));
    let mut st = EditorState::new(tl.clone());
    let d0 = st.undo_depth();
    assert_eq!(st.verb("select-short 3"), Some(Ok(())));
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1), (1, 0)], Some((0, 1))));
    st.deselect();
    assert_eq!(st.verb("select-short 00:00:00:03"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 1), (1, 0)], "the timecode length is the same 3 ticks");
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "a view word: no undo step, the timeline untouched");
    assert_eq!(st.verb("select-short 1"), Some(Err(EditError::NoShort)));
    assert_eq!(st.set, vec![(0, 1), (1, 0)], "nothing found leaves the selection");
    for bad in ["select-short", "select-short 0", "select-short x", "select-short 3 4", "select-gaps-short -2", "select-short 00:00:00:30"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::ShortLength)), "{bad}");
    }
    st.seek(5);
    assert_eq!(st.verb("select-gaps-short 4"), Some(Ok(())));
    assert_eq!(st.playhead, 10);
    assert_eq!(st.verb("select-gaps-short 4"), Some(Ok(())));
    assert_eq!(st.playhead, 14, "strictly after: a repeat steps on");
    assert_eq!(st.verb("select-gaps-short 4"), Some(Ok(())));
    assert_eq!(st.playhead, 1, "wraps to A1's gap");
    assert_eq!(st.seek_short_gap(4), Ok((0, 10, 2)));
    assert_eq!(st.verb("select-gaps-short 2"), Some(Err(EditError::NoShort)));
    assert_eq!(st.playhead, 10, "nothing found leaves the playhead");
    assert_eq!(st.set, vec![(0, 1), (1, 0)], "the gap word keeps the selection");
    println!("striaselectshort: select-short 3 -> 2 picks; gaps under 4: 10 -> 14 -> 1");
}

// ---- STRIASWAPSYNCKEYS (LEDGER SR9297): the sync swap judges pins without the transitions that ride (named tail block) ----

/// THE ALIAS: V1 = A1 = A[0,10)@0 | A[20,30)@10 (equal runs of one source) under a dissolve 5 at 10 on V1. The carried
/// dissolve lands on the new cut at 10, where the not-yet-swapped A1 has a cut of the same sources; the sync swap no
/// longer refuses: from V1 or A1, V1 == A1 == A[20,30)@0 | A[0,10)@10, the dissolve at 10 and the derived crossfade on
/// A1's new cut. The bare audio swap stays refused (the original pairing pins it).
#[test]
fn striaswapsynckeys_alias_equal_runs_swap_in_sync() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, _b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(g.swap_clips(1, 0), Err(EditError::Swap), "the bare audio swap: the derived crossfade pins");
    let s = g.swap_runs_sync(0, 0, 1, 2).unwrap();
    let want = vec![Clip::new(a, 20, 30, 0), Clip::new(a, 0, 10, 10)];
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[0].transitions.iter().map(|x| (x.at, x.dur)).collect::<Vec<_>>(), vec![(10, 5)]);
    assert_eq!(s.crossfade_at(1, 1), Some(Crossfade { at: 10, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    assert_eq!(g.swap_runs_sync(1, 0, 1, 2).unwrap(), s, "from the audio track: the same value");
    println!("striaswapsynckeys: equal runs of one source swapped in sync, crossfade at 10");
}

/// A derived pairing with a NON-participating video track still pins: V2 = A[0,10)@0 | B[20,25)@10 (does not mirror the
/// run) carries a dissolve at A1's cut, so the sync swap from A1 or from V1 refuses `Swap`.
#[test]
fn striaswapsynckeys_foreign_partner_still_pins() {
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let k = tl.add_track(Kind::Video);
    tl.tracks[k].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)];
    let g = tl.add_transition(k, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(g.swap_runs_sync(1, 0, 1, 2), Err(EditError::Swap), "the selected audio track pinned by V2");
    assert_eq!(g.swap_runs_sync(0, 0, 1, 2), Err(EditError::Swap), "the audio mirror pinned by V2");
    println!("striaswapsynckeys: a foreign partner still pins");
}
// ---- STRIAMATCHATTRS (LEDGER SR9295): the primary clip's look and level onto the other selected clips (named tail block) ----

/// V1's A[0,10)@0 given gain -6 dB, fades (2, 3), opacity 50 % and points 20 % at 2 / 80 % at 8, selected as the primary
/// with B[20,30)@10 in the set.
fn striamatchattrs_state() -> timeline_core::editor::EditorState {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_gain(0, 0, -600).unwrap().set_fades(0, 0, 2, 3).unwrap().set_opacity(&[(0, 0)], 50).unwrap();
    let tl = tl.set_opacity_key(&[(0, 0)], 2, Some(20)).unwrap().set_opacity_key(&[(0, 0)], 8, Some(80)).unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]));
    st
}

/// The bare word copies every family onto B in ONE commit, the identity kept and the points head-relative (the curve
/// reads the same tick for tick from each head); the same word again commits nothing.
#[test]
fn striamatchattrs_copies_the_look_onto_the_set() {
    let mut st = striamatchattrs_state();
    assert_eq!(st.verb("match-attrs"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[0].clips[1]);
    assert_eq!((b.src_in, b.src_out, b.at), (20, 30, 10), "identity kept");
    assert_eq!((b.gain_cdb, b.fade_in, b.fade_out, b.opacity), (-600, 2, 3, 50));
    assert_eq!(b.opacity_keys.iter().collect::<Vec<_>>(), vec![(22, 20), (28, 80)]);
    for d in 0..10 {
        assert_eq!(a.opacity_at(a.at + d), b.opacity_at(b.at + d), "{d} ticks after the head");
    }
    assert_eq!(st.verb("match-attrs"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "nothing changed: no commit");
    println!("striamatchattrs: A's gain / fades / opacity / points onto B, one commit");
}

/// `match-attrs gain` copies the gain alone.
#[test]
fn striamatchattrs_one_family() {
    let mut st = striamatchattrs_state();
    assert_eq!(st.verb("match-attrs gain"), Some(Ok(())));
    let b = st.timeline.tracks[0].clips[1];
    assert_eq!((b.gain_cdb, b.fade_in, b.fade_out, b.opacity), (-600, 0, 0, timeline_core::OPAQUE));
    assert!(b.opacity_keys.is_empty());
    assert_eq!(st.undo_depth(), 1);
}

/// Refused by name: one selected or a bad word `Match`; the opacity family skipped on an audio target, and `opacity`
/// alone with only audio targets `Match`; fades longer than a target `Fade`, nothing committed.
#[test]
fn striamatchattrs_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = striamatchattrs_state();
    assert_eq!(st.verb("match-attrs loud"), Some(Err(EditError::Match)));
    assert_eq!(st.verb("match-attrs gain fades"), Some(Err(EditError::Match)));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("match-attrs"), Some(Err(EditError::Match)), "one selected");
    assert_eq!(st.undo_depth(), 0);

    let mut tl = striamatchattrs_state().timeline;
    let a = tl.tracks[0].clips[0].src;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    st.select(1, 0).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.verb("match-attrs opacity"), Some(Err(EditError::Match)), "opacity named, only audio targets");
    assert_eq!(st.undo_depth(), 0);
    assert_eq!(st.verb("match-attrs"), Some(Ok(())));
    let au = st.timeline.tracks[1].clips[0];
    assert_eq!((au.gain_cdb, au.fade_in, au.fade_out, au.opacity), (-600, 2, 3, timeline_core::OPAQUE), "opacity skipped on audio");
    assert!(au.opacity_keys.is_empty());

    let (mut tl, _, b) = base();
    tl.tracks[0].clips[1] = Clip::new(b, 20, 25, 10);
    let tl = tl.set_fades(0, 0, 3, 3).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.verb("match-attrs"), Some(Err(EditError::Fade)), "3 + 3 onto a 5-tick clip");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
}

// ---- STRIADURATIONFACE (LEDGER SR9302): the one-frame duration steps and the length note (named tail block) ----

/// On V1's A[0,10)@0, B[20,30)@10 with both selected: `duration-` shortens EACH by one frame by its out edge as ONE undo
/// step; `duration+` grows them back; a second `duration+` runs A into B and refuses the whole set by name, unchanged; a
/// 1-tick clip shrunk is `Duration`; nothing selected is `NoClip`; the core still refuses a bare `duration`.
#[test]
fn striadurationface_step_words_each_own_length() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("duration-"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "one commit for the set");
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[0].clips[1]);
    assert_eq!(((a.src_in, a.src_out, a.at), (b.src_in, b.src_out, b.at)), ((0, 9, 0), (20, 29, 10)));
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!(st.timeline, tl, "each clip back to its own length");
    let before = st.timeline.clone();
    assert_eq!(st.verb("duration+"), Some(Err(EditError::Overlap)), "A runs into B");
    assert_eq!(st.timeline, before, "refused whole");
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration 1"), Some(Ok(())));
    assert_eq!(st.verb("duration-"), Some(Err(EditError::Duration)), "a 1-tick clip");
    assert_eq!(st.verb("duration"), Some(Err(EditError::Duration)), "the core keeps refusing the bare word");
    println!("striadurationface: duration- / duration+ each own length, one commit");
}

/// The length note: one clip `duration: <ticks> (<timecode>)`, a set `<lo>..<hi> on <n> clips` (equal lengths once),
/// nothing selected `None`; reading it pushes no undo step.
#[test]
fn striadurationface_duration_note() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert_eq!(st.duration_note(), None);
    st.select(0, 0).unwrap();
    assert_eq!(st.duration_note().as_deref(), Some("duration: 10 (00:00:00:10)"));
    st.select_add(0, 1).unwrap();
    assert_eq!(st.duration_note().as_deref(), Some("duration: 10 on 2 clips"));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration 4"), Some(Ok(())));
    st.select_add(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.duration_note().as_deref(), Some("duration: 4..10 on 2 clips"));
    assert_eq!(st.undo_depth(), d0, "a read");
    println!("striadurationface: notes one / equal set / range set");
}
// ---- STRIAALIGNCLIPS (LEDGER SR9306): align the selection to the primary clip (named tail block) ----

/// A (100 ticks); V1, V2, V3 (video): V1 A[0,10)@10 (the primary, end 20) and A[50,60)@40; V2 A[20,25)@0; V3 A[30,40)@30.
fn striaalignclips_three() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    for _ in 0..3 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 10), Clip::new(a, 50, 60, 40)];
    tl.tracks[1].clips = vec![Clip::new(a, 20, 25, 0)];
    tl.tracks[2].clips = vec![Clip::new(a, 30, 40, 30)];
    tl.validate().unwrap();
    tl
}

/// V2 / V3 picked, then V1's first clip added (the primary).
fn striaalignclips_state(tl: &Timeline) -> timeline_core::editor::EditorState {
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.select_add(2, 0).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.selection, Some((0, 0)));
    st
}

/// `align-start` / `align-end` are the hand fold of `move_clip` per pick (each its own delta), ONE undo step, the set
/// follows and the primary stays; a pick on the primary's own track is left out; a second align is a no-op (no step).
#[test]
fn striaalignclips_start_and_end() {
    let tl = striaalignclips_three();
    let mut st = striaalignclips_state(&tl);
    st.select_add(0, 1).unwrap();
    st.selection = Some((0, 0));
    assert_eq!(st.verb("align-start"), Some(Ok(())));
    let want = tl.move_clip(1, 0, 1, 10).unwrap().move_clip(2, 0, 2, 10).unwrap();
    assert_eq!(st.timeline, want);
    assert_eq!(st.timeline.tracks[0].clips[1].at, 40, "the primary's own track is left out");
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (1, 0), (2, 0)]);
    assert_eq!(st.verb("align-start"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already aligned: nothing committed");
    let mut st = striaalignclips_state(&tl);
    assert_eq!(st.verb("align-end"), Some(Ok(())));
    assert_eq!(st.timeline, tl.move_clip(1, 0, 1, 15).unwrap().move_clip(2, 0, 2, 10).unwrap());
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaalignclips: align-start V2@10 V3@10; align-end V2@15 V3@10");
}

/// Refused whole by name: one selected or every other pick on the primary's track (`Align`), an extra word (`Align`),
/// two picks on one track (`Overlap`), a collision with an unselected clip (`Overlap`), below 0 (`Negative`).
#[test]
fn striaalignclips_refusals() {
    let tl = striaalignclips_three();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st.verb("align-start"), Some(Err(EditError::Align)));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("align-end"), Some(Err(EditError::Align)));
    st.select_add(0, 1).unwrap();
    st.selection = Some((0, 0));
    assert_eq!(st.verb("align-start"), Some(Err(EditError::Align)));
    let mut st = striaalignclips_state(&tl);
    assert_eq!(st.verb("align-start now"), Some(Err(EditError::Align)));
    let a = tl.tracks[1].clips[0].src;
    let mut two = tl.clone();
    two.tracks[1].clips.push(Clip::new(a, 60, 62, 40));
    let mut st = striaalignclips_state(&two);
    st.select_add(1, 1).unwrap();
    st.selection = Some((0, 0));
    assert_eq!(st.verb("align-start"), Some(Err(EditError::Overlap)));
    let mut hit = tl.clone();
    hit.tracks[1].clips.push(Clip::new(a, 60, 62, 12));
    let mut st = striaalignclips_state(&hit);
    assert_eq!(st.verb("align-start"), Some(Err(EditError::Overlap)));
    let mut long = tl.clone();
    long.tracks[2].clips = vec![Clip::new(a, 0, 30, 50)];
    let mut st = striaalignclips_state(&long);
    assert_eq!(st.verb("align-end"), Some(Err(EditError::Negative)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (long, 0), "a refused align changes nothing");
    println!("striaalignclips: Align, Overlap x2, Negative refused whole");
}
// ---- STRIAGOTOEDIT (LEDGER SR9305): the first tick two timelines differ, and goto-edit (named tail block) ----

/// `Timeline::first_difference` on `base()` (V1: A[0,10)@0, B[20,30)@10): equal is `None`; a split at 5 is 5 (the left
/// half differs only in `src_out`: the smaller end); a trim of B's out to 25 is 15; B removed is 10; a moved B is 10;
/// an added track is 0; a mark at 7 is 7; each one the same both ways.
#[test]
fn striagotoedit_first_difference_ticks() {
    let (tl, _, _) = base();
    assert_eq!(tl.first_difference(&tl.clone()), None);
    let mut more = tl.clone();
    more.add_track(Kind::Video);
    let cases = [
        (tl.split(0, 5).unwrap(), 5),
        (tl.trim_out(0, 1, 25).unwrap(), 15),
        (tl.ripple_delete(0, 1).unwrap(), 10),
        (tl.move_clip(0, 1, 0, 12).unwrap(), 10),
        (more, 0),
        (tl.set_marks((Some(7), None)).unwrap(), 7),
    ];
    for (i, (other, want)) in cases.iter().enumerate() {
        assert_eq!(tl.first_difference(other), Some(*want), "case {i}");
        assert_eq!(other.first_difference(&tl), Some(*want), "case {i} reversed");
    }
    println!("striagotoedit: first_difference split 5, trim 15, delete 10, move 10, track 0, mark 7");
}

/// `goto-edit`: refused by name on an empty undo stack; after a split at 5 and a seek to 0 it lands on 5 through the
/// one seek (no undo step); a move of B onto its own spot commits an equal timeline and is refused as unchanged.
#[test]
fn striagotoedit_goto_edit_seeks_and_refuses() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("goto-edit"), Some(Err(EditError::NoUndo)));
    st.select(0, 0).unwrap();
    st.seek(5);
    st.split_at_playhead().unwrap();
    st.seek(0);
    let (tl1, d1) = (st.timeline.clone(), st.undo_depth());
    assert_eq!(st.goto_edit(), Ok(5));
    assert_eq!((st.playhead, st.undo_depth(), &st.timeline), (5, d1, &tl1));
    st.seek(0);
    assert_eq!(st.verb("goto-edit"), Some(Ok(())));
    assert_eq!(st.playhead, 5);
    let mut same = EditorState::new(tl);
    same.select(0, 1).unwrap();
    same.move_selected(0, 10).unwrap();
    same.seek(3);
    assert_eq!(same.goto_edit(), Err(EditError::Unchanged));
    assert_eq!(same.playhead, 3);
    println!("striagotoedit: goto-edit -> 5; empty stack {:?}; equal top {:?}", EditError::NoUndo, EditError::Unchanged);
}
// ---- STRIAMATCHATTRSNOTE (LEDGER SR9314): the match note and reset-attrs (named tail block) ----

/// The match note names the families copied and the target count; the opacity family is left out when every target
/// is audio; a bad word or another word has no note.
#[test]
fn striamatchattrsnote_note_names_families_and_count() {
    use timeline_core::MatchAttrs;
    let mut st = striamatchattrs_state();
    assert_eq!(st.verb("match-attrs"), Some(Ok(())));
    assert_eq!(st.match_attrs_note("match-attrs").as_deref(), Some("match-attrs: gain, fades, opacity onto 1 clip"));
    assert_eq!(st.match_attrs_note("match-attrs gain").as_deref(), Some("match-attrs: gain onto 1 clip"));
    assert_eq!((st.match_attrs_note("match-attrs loud"), st.match_attrs_note("reset-attrs")), (None, None));

    let mut tl = striamatchattrs_state().timeline;
    let a = tl.tracks[0].clips[0].src;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl.validate().unwrap();
    assert_eq!(tl.match_attrs_note((0, 0), &[(0, 0), (1, 0), (1, 1)], MatchAttrs::ALL), "match-attrs: gain, fades onto 2 clips");
    assert_eq!(tl.match_attrs_note((0, 0), &[(0, 0), (0, 1), (1, 0), (1, 1)], MatchAttrs::ALL), "match-attrs: gain, fades, opacity onto 3 clips");
    println!("striamatchattrsnote: the note names the families and the count");
}

/// `reset-attrs gain` resets the gain alone; the bare word puts the clip back to `Clip::new`'s defaults (points cleared),
/// one commit each; the same word again commits nothing.
#[test]
fn striamatchattrsnote_reset_all_and_one_family() {
    let mut st = striamatchattrs_state();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("reset-attrs gain"), Some(Ok(())));
    let a = st.timeline.tracks[0].clips[0];
    assert_eq!((a.gain_cdb, a.fade_in, a.fade_out, a.opacity), (0, 2, 3, 50));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.verb("reset-attrs"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[0], Clip::new(a.src, 0, 10, 0));
    assert!(st.timeline.tracks[0].clips[0].opacity_keys.is_empty());
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(st.verb("reset-attrs"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "nothing changed: no commit");
    println!("striamatchattrsnote: reset-attrs back to the defaults, one commit");
}

/// Refused by name `Reset`: nothing selected, a bad or extra word, `opacity` alone with only audio clips; nothing committed.
#[test]
fn striamatchattrsnote_reset_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(striamatchattrs_state().timeline);
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.verb("reset-attrs"), Some(Err(EditError::NothingUnder)), "nothing selected");
    st.playhead = ph;
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("reset-attrs loud"), Some(Err(EditError::Reset)));
    assert_eq!(st.verb("reset-attrs gain fades"), Some(Err(EditError::Reset)));
    assert_eq!(st.undo_depth(), 0);

    let mut tl = striamatchattrs_state().timeline;
    let a = tl.tracks[0].clips[0].src;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let tl = tl.set_gain(1, 0, -300).unwrap();
    let mut st = EditorState::new(tl);
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("reset-attrs opacity"), Some(Err(EditError::Reset)), "opacity named, only audio clips");
    assert_eq!(st.undo_depth(), 0);
    assert_eq!(st.verb("reset-attrs"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips[0].gain_cdb, 0, "the opacity family skipped on audio, the rest reset");
    assert_eq!(st.undo_depth(), 1);
}
// ---- STRIASOURCEUSED (LEDGER SR9316): the clips that play a clip's source range (named tail block) ----

/// V1: A[0,10)@0, A[5,15)@10, A[10,20)@25, B[0,10)@40; A1: A[8,9)@0. Clip A[0,10) overlaps A[5,15) and A1's A[8,9), not
/// A[10,20) (half-open: it only touches); `all` adds A[10,20); B is never listed; an out-of-range clip gives none.
fn striasourceused_tl() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 5, 15, 10), Clip::new(a, 10, 20, 25), Clip::new(b, 0, 10, 40)];
    tl.tracks[1].clips = vec![Clip::new(a, 8, 9, 0)];
    tl.validate().unwrap();
    tl
}

#[test]
fn striasourceused_uses_of() {
    let tl = striasourceused_tl();
    assert_eq!(tl.uses_of(0, 0, false), vec![(0, 0), (0, 1), (1, 0)]);
    assert_eq!(tl.uses_of(0, 0, true), vec![(0, 0), (0, 1), (0, 2), (1, 0)]);
    assert_eq!(tl.uses_of(0, 2, false), vec![(0, 1), (0, 2)]);
    assert_eq!(tl.uses_of(0, 3, false), vec![(0, 3)]);
    assert_eq!(tl.uses_of(0, 9, false), vec![]);
    assert_eq!(tl.uses_of(5, 0, true), vec![]);
}

/// `used` selects through the one selection road and keeps the primary, with no undo step and the timeline untouched; a
/// clip alone in its use keeps the selection as it was; nothing selected is `NoClip`.
#[test]
fn striasourceused_used_selects_and_keeps_primary() {
    use timeline_core::editor::EditorState;
    let tl = striasourceused_tl();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.used(false), Err(EditError::NoClip));
    st.select(0, 1).unwrap();
    assert_eq!(st.used(false), Ok(4));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 0), (0, 1), (0, 2), (1, 0)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.select(0, 3).unwrap();
    st.select_add(1, 0).unwrap();
    st.select_add(0, 3).unwrap();
    assert_eq!(st.used(true), Ok(1));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 3)), vec![(0, 3), (1, 0)]));
    assert_eq!(st.undo_depth(), 0);
}

// ---- STRIAGOTOREDO (LEDGER SR9326): goto-redo against the redo top (named tail block) ----

/// `goto-redo`: refused by name on an empty redo stack; after a split at 5, its undo and a seek to 0 it lands on 5
/// through the one seek (no undo or redo step, the timeline kept); after the redo it is refused again; an equal commit
/// (B moved onto its own spot) undone leaves an equal redo top, refused as unchanged with the playhead kept.
#[test]
fn striagotoredo_goto_redo_seeks_and_refuses() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("goto-redo"), Some(Err(EditError::NoRedo)));
    st.select(0, 0).unwrap();
    st.seek(5);
    st.split_at_playhead().unwrap();
    assert!(st.undo());
    st.seek(0);
    let (tl1, u1, r1) = (st.timeline.clone(), st.undo_depth(), st.redo_depth());
    assert_eq!(st.goto_redo(), Ok(5));
    assert_eq!((st.playhead, st.undo_depth(), st.redo_depth(), &st.timeline), (5, u1, r1, &tl1));
    st.seek(0);
    assert_eq!(st.verb("goto-redo"), Some(Ok(())));
    assert_eq!(st.playhead, 5);
    assert!(st.redo());
    assert_eq!(st.verb("goto-redo"), Some(Err(EditError::NoRedo)));
    let mut same = EditorState::new(tl);
    same.select(0, 1).unwrap();
    same.move_selected(0, 10).unwrap();
    assert!(same.undo());
    same.seek(3);
    assert_eq!(same.goto_redo(), Err(EditError::Unchanged));
    assert_eq!(same.playhead, 3);
    println!("striagotoredo: goto-redo -> 5; empty stack {:?}; equal top {:?}", EditError::NoRedo, EditError::Unchanged);
}

// ---- STRIARESETATTRSNOTE (LEDGER SR9331): the reset-attrs note (named tail block) ----

/// The reset note names the families and the selected count; the opacity family is left out when every clip is audio;
/// a bad word, another word or nothing selected has no note; the match note is byte for byte the parent's.
#[test]
fn striaresetattrsnote_note_names_families_and_count() {
    use timeline_core::MatchAttrs;
    use timeline_core::editor::EditorState;
    let mut st = striamatchattrs_state();
    assert_eq!(st.reset_attrs_note("reset-attrs").as_deref(), Some("reset-attrs: gain, fades, opacity on 2 clips"));
    assert_eq!(st.reset_attrs_note("reset-attrs fades").as_deref(), Some("reset-attrs: fades on 2 clips"));
    assert_eq!(st.match_attrs_note("match-attrs").as_deref(), Some("match-attrs: gain, fades, opacity onto 1 clip"));
    assert_eq!((st.reset_attrs_note("reset-attrs loud"), st.reset_attrs_note("match-attrs")), (None, None));
    assert_eq!(st.verb("reset-attrs"), Some(Ok(())));
    assert_eq!(st.reset_attrs_note("reset-attrs").as_deref(), Some("reset-attrs: gain, fades, opacity on 2 clips"), "shown after the reset too");

    let mut tl = striamatchattrs_state().timeline;
    let a = tl.tracks[0].clips[0].src;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl.validate().unwrap();
    assert_eq!(tl.reset_attrs_note(&[(1, 0)], MatchAttrs::ALL), "reset-attrs: gain, fades on 1 clip");
    assert_eq!(tl.reset_attrs_note(&[(0, 0), (1, 0), (1, 1)], MatchAttrs::ALL), "reset-attrs: gain, fades, opacity on 3 clips");
    assert_eq!(EditorState::new(tl).reset_attrs_note("reset-attrs"), None, "nothing selected");
    println!("striaresetattrsnote: the reset note names the families and the count");
}
// ---- STRIACLIPCENTER (LEDGER SR9323): the selected clip's middle to the playhead (named tail block) ----

/// `clip-center` on V1's B[20,30)@10 with the playhead at 18 moves B to 13 (its middle 13 + 5 at 18) as ONE undo step; a
/// second word moves nothing and commits nothing; at playhead 5 the move would overlap A and refuses by that name with
/// the timeline unchanged; nothing selected refuses `EditError::Center`; undo restores B at 10.
#[test]
fn striaclipcenter_word_centers_the_selected_clip() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.seek(18);
    assert_eq!(st.verb("clip-center"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline.tracks[0].clips[1].at, 13);
    assert_eq!(st.selection, Some((0, 1)), "the selection follows the clip");
    assert_eq!(st.verb("clip-center"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already centered: no commit");
    let before = st.timeline.clone();
    st.seek(5);
    assert_eq!(st.verb("clip-center"), Some(Err(EditError::Overlap)));
    assert_eq!(st.timeline, before);
    st.deselect();
    assert_eq!(st.verb("clip-center"), Some(Err(EditError::Center)));
    assert_eq!(EditError::Center.to_string(), "clip-center needs a selected clip");
    assert_eq!(st.verb("clip-center now"), None, "an extra word is not the word");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaclipcenter: B@10 -> 13 at playhead 18; overlap and no selection refused");
}
// ---- STRIAUNDOALL (LEDGER SR9330): undo-all / redo-all walk the stack through the one dispatch (named tail block) ----

/// Three splits, then `walk_all("undo")` takes three steps back to the first timeline (depths 0 / 3, the selection
/// settled onto the timeline it lands on); `redo-all` walks forward to the last; an empty walk takes no step and moves
/// nothing; neither word pushes an undo step.
#[test]
fn striaundoall_walk_runs_the_arm_per_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.walk_all("undo"), 0);
    assert_eq!(st.verb("redo-all"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&tl, 0, 0));
    st.select(0, 1).unwrap();
    for t in [12, 14, 16] {
        st.seek(t);
        st.split_at_playhead().unwrap();
    }
    let last = st.timeline.clone();
    assert_eq!(st.undo_depth(), 3);
    assert_eq!(st.walk_all("undo"), 3);
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&tl, 0, 3));
    assert!(st.selected().is_none() || st.selection.is_some_and(|(t, i)| i < st.timeline.tracks[t].clips.len()));
    assert_eq!(st.verb("redo-all"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&last, 3, 0));
    assert_eq!(st.verb("undo-all"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&tl, 0, 3));
    assert_eq!(st.walk_all("zoom+"), 0, "only undo / redo walk");
    println!("striaundoall: walk_all 3 back, 3 forward");
}

// ---- STRIAALIGNMORE (LEDGER SR9325): align the selection to the playhead (named tail block) ----

/// `align-here` moves every selected clip (the primary's track included) so it starts at the playhead: the hand fold of
/// `move_clip` per pick, ONE undo step, the primary follows its clip; a second `align-here` is a no-op (no step).
#[test]
fn striaalignmore_here() {
    let tl = striaalignclips_three();
    let mut st = striaalignclips_state(&tl);
    st.seek(25);
    assert_eq!(st.verb("align-here"), Some(Ok(())));
    let want = tl.move_clip(0, 0, 0, 25).unwrap().move_clip(1, 0, 1, 25).unwrap().move_clip(2, 0, 2, 25).unwrap();
    assert_eq!(st.timeline, want);
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!(st.set, vec![(0, 0), (1, 0), (2, 0)]);
    assert_eq!(st.verb("align-here"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already at the playhead: nothing committed");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaalignmore: align-here V1 V2 V3 @25, one step");
}

/// Refused whole by name: nothing selected or an extra word (`AlignNone`), two picks on one track (`Overlap`), a
/// collision with an unselected clip (`Overlap`); a refused align changes nothing.
#[test]
fn striaalignmore_here_refusals() {
    let tl = striaalignclips_three();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st.verb("align-here"), Some(Err(EditError::AlignNone)));
    let mut st = striaalignclips_state(&tl);
    assert_eq!(st.verb("align-here now"), Some(Err(EditError::AlignNone)));
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("align-here"), Some(Err(EditError::Overlap)));
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(45);
    assert_eq!(st.verb("align-here"), Some(Err(EditError::Overlap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0), "a refused align changes nothing");
    println!("striaalignmore: AlignNone x2, Overlap x2 refused whole");
}

// ---- STRIASOURCEUNUSED (LEDGER SR9334): the sources no clip plays (named tail block) ----

/// The parent's timeline plays A and B: none unused; C and D added are unused; B's only clip removed puts B first (source
/// order, not discovery order).
#[test]
fn striasourceunused_unused_sources() {
    let mut tl = striasourceused_tl();
    assert_eq!(tl.unused_sources(), Vec::<SourceId>::new());
    let c = tl.add_source("C", 10);
    let d = tl.add_source("D", 10);
    assert_eq!(tl.unused_sources(), vec![c, d]);
    let b = tl.source_by_reel("B").unwrap().id;
    tl.tracks[0].clips.pop();
    assert_eq!(tl.unused_sources(), vec![b, c, d]);
}
// ---- STRIAGAPCLOSEALL (LEDGER SR9329): every gap of a track closed, last first, in one undo step (named tail block) ----

/// `close_gaps` closes the leading and the inner gap (last first), the butted dissolve on B|C rides, the other track
/// stays, the original is untouched; no gap left is `Gap`, a bad track `NoTrack`; a black edge on the gap closed SECOND
/// refuses the whole op (`Transition`) although the first close succeeded on the working value.
#[test]
fn striagapcloseall_close_gaps_all_last_first() {
    let (tl, a, b, c) = striagapwords_tl();
    let d = timeline_core::TransitionKind::Dissolve;
    let mut lead = tl.add_transition(0, 25, d, 5).unwrap();
    lead.tracks[0].clips[0].at = 3;
    lead.tracks[1].clips = vec![Clip::new(a, 0, 40, 0)];
    lead.validate().unwrap();
    assert_eq!(lead.track_gaps(0), vec![(0, 3), (13, 15)]);
    let closed = lead.close_all_gaps(0).unwrap(); // SR9837 (a): SR9329's close_gaps under its fold name close_all_gaps (lib.rs tail), here and below
    assert_eq!(closed.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)]);
    assert_eq!((closed.tracks[0].transitions.len(), closed.tracks[0].transitions[0].at), (1, 20), "the dissolve rides");
    assert_eq!(closed.tracks[1], lead.tracks[1], "the other track never moves");
    assert_eq!((closed.track_gaps(0), lead.tracks[0].clips[0].at), (vec![], 3), "pure");
    assert_eq!(closed.close_all_gaps(0), Err(EditError::Gap));
    assert_eq!(lead.close_all_gaps(1), Err(EditError::Gap), "a track with no gap");
    assert_eq!(lead.close_all_gaps(5), Err(EditError::NoTrack));
    let mut two = tl.clone();
    two.tracks[0].clips[2].at = 27;
    two.validate().unwrap();
    let two = two.add_transition_to_black(0, 10, d, 5).unwrap();
    assert_eq!(two.track_gaps(0), vec![(10, 15), (25, 27)]);
    assert_eq!(two.close_all_gaps(0), Err(EditError::Transition), "the second close refuses the whole op");
    println!("striagapcloseall: close_gaps(0) {:?} -> A@0 B@10 C@20, dissolve at 20", lead.track_gaps(0));
}

/// `gap-close-all` through `EditorState::verb`: ONE undo step closes every gap of the top video track, `undo` restores
/// the whole timeline; again: `Gap`, no commit; `gap_count` reads the gaps before and after.
#[test]
fn striagapcloseall_verb_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _, _) = striagapwords_tl();
    let mut tl = tl;
    tl.tracks[0].clips[0].at = 3;
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.gap_count(), 2);
    assert_eq!(st.verb("gap-close-all"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.gap_count()), (1, 0));
    assert_eq!(st.timeline, tl.close_all_gaps(0).unwrap());
    assert_eq!(st.verb("gap-close-all"), Some(Err(EditError::Gap)));
    assert_eq!(st.undo_depth(), 1, "a refusal commits nothing");
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striagapcloseall: gap-close-all one undo step, undo restores");
}
// ---- STRIATRACKDUP (LEDGER SR9320): the track copy (named tail block) ----

/// `Timeline::dup_track` places a clone of the track right after it (clips and the dissolve), moves the explicit audio
/// crossfades past it up one and copies the copied track's own; a tenth track of a kind is refused by name, a track past
/// the end is `NoTrack`; the copied timeline round-trips through the EDL.
#[test]
fn striatrackdup_copy_after_and_xfades() {
    let (tl, _, _) = base();
    let mut tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let tl = tl.add_audio_xfade(1, 10, 3, timeline_core::Curve::EqualPower).unwrap();
    let d = tl.dup_track(0).unwrap();
    assert_eq!(d.tracks.iter().map(|t| t.kind).collect::<Vec<_>>(), vec![Kind::Video, Kind::Video, Kind::Audio]);
    assert_eq!(d.tracks[1], tl.tracks[0], "the copy is the whole track, dissolve included");
    assert_eq!(d.tracks[2], tl.tracks[1]);
    assert_eq!(d.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(2, 10, 3)], "A1's record moved up one");
    let a = tl.dup_track(1).unwrap();
    assert_eq!(a.tracks.iter().map(|t| t.kind).collect::<Vec<_>>(), vec![Kind::Video, Kind::Audio, Kind::Audio]);
    assert_eq!(a.audio_xfades.iter().map(|x| (x.track, x.at, x.dur)).collect::<Vec<_>>(), vec![(1, 10, 3), (2, 10, 3)], "the copy carries A1's crossfade");
    assert_eq!(tl.dup_track(5), Err(EditError::NoTrack));
    let mut full = tl.clone();
    for _ in 0..8 {
        full.add_track(Kind::Video);
    }
    assert_eq!(full.dup_track(0), Err(EditError::TrackDup), "nine video tracks: no tenth");
    let text = timeline_core::edl::write(&d, "DUP").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    assert_eq!(back.tracks.iter().map(|t| (t.kind, t.clips.clone())).collect::<Vec<_>>(), d.tracks.iter().map(|t| (t.kind, t.clips.clone())).collect::<Vec<_>>());
    assert_eq!(back.audio_xfades.iter().map(|x| (x.track, x.at)).collect::<Vec<_>>(), vec![(2, 10)]);
    println!("striatrackdup: V1 copied to V2, A1's crossfade at track 2; tenth refused");
}
// ---- STRIATRACKCLEAR (LEDGER SR9321): one track emptied, the rest untouched (named tail block) ----

/// base() with A1 holding V1's two clips, a Dissolve on V1's cut at 10 and an explicit audio crossfade on A1's cut there.
fn striatrackclear_tl() -> Timeline {
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    tl.add_audio_xfade(1, 10, 4, timeline_core::Curve::EqualPower).unwrap()
}

/// `clear_track(0)` empties V1's clips and transitions and keeps A1 and its record; `clear_track(1)` drops A1's record and
/// keeps V1; an empty track clears to an equal value; a row past the tracks is `NoTrack`.
#[test]
fn striatrackclear_clear_track_leaves_the_rest() {
    let tl = striatrackclear_tl();
    let v = tl.clear_track(0).unwrap();
    assert!(v.tracks[0].clips.is_empty() && v.tracks[0].transitions.is_empty());
    assert_eq!((v.tracks[0].kind, v.tracks.len()), (Kind::Video, 2));
    assert_eq!((&v.tracks[1], &v.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    let a = tl.clear_track(1).unwrap();
    assert!(a.tracks[1].clips.is_empty() && a.audio_xfades.is_empty());
    assert_eq!(a.tracks[0], tl.tracks[0]);
    assert_eq!(v.clear_track(0).unwrap(), v);
    assert_eq!(tl.clear_track(2), Err(EditError::NoTrack));
    println!("striatrackclear: V1 cleared keeps A1 and its crossfade; A1 cleared keeps V1");
}

/// The word: one undo step that undo restores, the selection cleared; an empty row commits nothing; refusals by name.
#[test]
fn striatrackclear_word_is_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striatrackclear_tl();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("track-clear"), Some(Err(EditError::TrackClear)));
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("track-clear"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection, st.set.is_empty()), (1, None, true));
    assert_eq!(st.timeline, tl.clear_track(1).unwrap());
    assert_eq!(st.verb("track-clear 1"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "an empty track commits nothing");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("track-clear 0"), Some(Ok(())));
    assert_eq!(st.timeline, tl.clear_track(0).unwrap());
    assert_eq!(st.verb("track-clear 9"), Some(Err(EditError::NoTrack)));
    assert_eq!(st.verb("track-clear x"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear 0 1"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clearx"), None);
    println!("striatrackclear: track-clear one undo step; empty row none; {}", EditError::TrackClear);
}
// ---- STRIAALIGNENDHERE (LEDGER SR9348): align the selection's ends to the playhead (named tail block) ----

/// `align-end-here` moves every selected clip (the primary's track included) so it ends at the playhead: the hand fold
/// of `move_clip` per pick, ONE undo step, the primary follows its clip; a second `align-end-here` is a no-op (no step).
#[test]
fn striaalignendhere_end_here() {
    let tl = striaalignclips_three();
    let mut st = striaalignclips_state(&tl);
    st.seek(30);
    assert_eq!(st.verb("align-end-here"), Some(Ok(())));
    let want = tl.move_clip(0, 0, 0, 20).unwrap().move_clip(1, 0, 1, 25).unwrap().move_clip(2, 0, 2, 20).unwrap();
    assert_eq!(st.timeline, want);
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!(st.set, vec![(0, 0), (1, 0), (2, 0)]);
    assert_eq!(st.verb("align-end-here"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already ending at the playhead: nothing committed");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaalignendhere: align-end-here V1 V2 V3 end @30, one step");
}

/// Refused whole by name: nothing selected or an extra word (`AlignNone`), a start below 0 (`Negative`, the move op's
/// own error); a refused align changes nothing.
#[test]
fn striaalignendhere_refusals() {
    let tl = striaalignclips_three();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st.verb("align-end-here"), Some(Err(EditError::AlignNone)));
    let mut st = striaalignclips_state(&tl);
    assert_eq!(st.verb("align-end-here now"), Some(Err(EditError::AlignNone)));
    st.seek(5);
    assert_eq!(st.verb("align-end-here"), Some(Err(EditError::Negative)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0), "a refused align changes nothing");
    println!("striaalignendhere: AlignNone x2, Negative refused whole");
}
// ---- STRIACLIPCENTERMORE (LEDGER SR9346): a selected set centers whole by its primary's delta (named tail block) ----

/// base()'s V1 B[20,30)@10 (the primary) and an A1 clip @20 selected together: `clip-center` at playhead 20 moves both
/// by B's delta 5 (B@15, A1@25) as ONE undo step, the set and the primary following; a second word commits nothing; at
/// playhead 5 B would land on A and the whole set refuses `EditError::Overlap` with the timeline unchanged; undo restores.
#[test]
fn striaclipcentermore_set_moves_whole_by_the_primary_delta() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 20)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!(st.selection, Some((0, 1)));
    st.seek(20);
    assert_eq!(st.verb("clip-center"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[1].clips[0].at), (15, 25));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1), (1, 0)]), "the set and the primary follow");
    assert_eq!(st.verb("clip-center"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already centered: no commit");
    let before = st.timeline.clone();
    st.seek(5);
    assert_eq!(st.verb("clip-center"), Some(Err(EditError::Overlap)));
    assert_eq!(st.timeline, before);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaclipcentermore: set B@10 + A1@20 -> 15 + 25 at playhead 20; overlap refused whole");
}
// ---- STRIAUNDOSAVED (LEDGER SR9347): the walk stops at a target timeline; the undo stack's holding read (named tail block) ----

/// Three splits; `undo_holds` finds the one-split timeline two steps back, nothing for an absent timeline or an
/// empty stack; `walk_until("undo", Some(one))` takes two steps and stops on it; neither pushes an undo step.
#[test]
fn striaundosaved_walk_until_stops_at_target() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.undo_holds(&tl), None, "an empty stack holds nothing");
    st.select(0, 1).unwrap();
    let mut seen = Vec::new();
    for t in [12, 14, 16] {
        st.seek(t);
        st.split_at_playhead().unwrap();
        seen.push(st.timeline.clone());
    }
    let one = seen[0].clone();
    assert_eq!((st.undo_holds(&one), st.undo_holds(&tl), st.undo_holds(&seen[2])), (Some(2), Some(3), None));
    assert_eq!(st.walk_until("undo", Some(&one)), 2);
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&one, 1, 2));
    assert_eq!(st.walk_until("undo", Some(&one)), 0, "already there");
    assert_eq!(st.walk_until("redo", None), 2);
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&seen[2], 3, 0));
    println!("striaundosaved: walk_until stops 2 back at the target");
}
// ---- STRIAMARKTRACK (LEDGER SR9353): the export marks set to one track's span (named tail block) ----

/// V1 A[0,10)@0 and A[10,20)@15, V2 A[20,26)@30: `mark-track` with V1's second clip selected marks V1's span (0, 25) in
/// ONE undo step (the same again commits nothing); with nothing selected it marks the HIGHEST video track's, V2's (30, 36);
/// an empty V2 with nothing selected is refused as `NoClip` and nothing moves; an audio-only timeline is refused too.
#[test]
fn striamarktrack_marks_track_span() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 15)];
    tl.tracks[1].clips = vec![Clip::new(a, 20, 26, 30)];
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("mark-track"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(0), Some(25)), d0 + 1));
    assert_eq!(st.verb("mark-track"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "the same marks again commit nothing");
    st.deselect();
    assert_eq!(st.verb("mark-track"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(30), Some(36)), "nothing selected: the highest video track");
    let mut empty = tl.clone();
    empty.tracks[1].clips.clear();
    let mut st2 = EditorState::new(empty);
    let (tl2, d2) = (st2.timeline.clone(), st2.undo_depth());
    assert_eq!(st2.verb("mark-track"), Some(Err(EditError::NoClip)));
    assert_eq!((&st2.timeline, st2.undo_depth()), (&tl2, d2));
    let mut audio = Timeline::new(25);
    let b = audio.add_source("B", 50);
    audio.add_track(Kind::Audio);
    audio.tracks[0].clips = vec![Clip::new(b, 0, 10, 0)];
    let mut st3 = EditorState::new(audio);
    assert_eq!(st3.verb("mark-track"), Some(Err(EditError::NoClip)));
    assert_eq!(st3.timeline.marks, (None, None));
    println!("striamarktrack: selected V1 -> (0, 25); none -> V2 (30, 36); empty top / audio-only -> NoClip");
}
// ---- STRIALINKSELECT (LEDGER SR9355): `select-linked` grows the set by its link mates, no edit (named tail block) ----

#[test]
fn strialinkselect_grows_the_set_by_the_mates() {
    let tl = strialinkmore_linked();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-linked"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 1)]);
    assert_eq!(st.verb("select-linked"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1), (1, 1)]), "the mate is back, the primary kept");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "a selection word: no edit, no undo step");
    assert_eq!(st.verb("select-linked"), Some(Err(EditError::NoLink)), "a whole group gains nothing");
    assert_eq!(st.set, vec![(0, 1), (1, 1)]);
}

#[test]
fn strialinkselect_unlinked_refuses() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("select-linked"), Some(Err(EditError::NoLink)));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1)]));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    assert_eq!(EditError::NoLink.to_string(), "nothing linked to the selection to add");
}
// ---- STRIASOURCEPURGE (LEDGER SR9350): drop the sources no clip plays, every id kept (named tail block) ----

/// A0 B1 played, C2 unused, D3 played: the purge drops C and keeps D's id 3 (no renumber), the clips untouched; the EDL
/// text round-trips byte for byte (the writer names reels) and the parse holds A, B, D; a second purge is refused by
/// name; a source added after the purge mints id 4; through the editor it is one undo step and undo brings C back.
#[test]
fn striasourcepurge_purge_unused() {
    let mut tl = striasourceused_tl();
    let c = tl.add_source("C", 10);
    let d = tl.add_source("D", 30);
    tl.tracks[0].clips.push(Clip::new(d, 0, 10, 60));
    tl.validate().unwrap();
    assert_eq!(tl.unused_sources(), vec![c]);
    let p = tl.purge_unused().unwrap();
    assert_eq!(p.sources.iter().map(|s| s.id).collect::<Vec<_>>(), vec![SourceId(0), SourceId(1), SourceId(3)]);
    assert_eq!(p.tracks, tl.tracks);
    p.validate().unwrap();
    let text = timeline_core::edl::write(&p, "PURGE").unwrap();
    let back = timeline_core::edl::parse(&text, 25).unwrap();
    assert_eq!(timeline_core::edl::write(&back, "PURGE").unwrap(), text);
    assert_eq!(back.sources.iter().map(|s| s.reel.as_str()).collect::<Vec<_>>(), vec!["A", "B", "D"]);
    let reels = |t: &Timeline| t.tracks.iter().flat_map(|tr| tr.clips.iter()).map(|cl| t.source(cl.src).unwrap().reel.clone()).collect::<Vec<_>>();
    assert_eq!(reels(&back), reels(&p));
    assert_eq!(p.purge_unused(), Err(EditError::NothingUnused));
    let mut q = p.clone();
    assert_eq!(q.add_source("E", 10), SourceId(4));
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st.verb("purge-unused"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&p, 1));
    assert_eq!(st.verb("purge-unused"), Some(Err(EditError::NothingUnused)));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
}
// ---- STRIAGAPCLOSETRACKS (LEDGER SR9351): every gap on every track closed, pairings kept or refused (named tail block) ----

/// `close_gaps_tracks` closes V1's and A1's equal gaps, the dissolve on B|C rides and A1's paired crossfade stays on the
/// new cut, an empty track is skipped, the original is untouched; no gap left is `Gap`; A1 closing by 7 while V1 closes by
/// 5 would move A1's cut off the dissolve: `Pairing`; a black edge on a gap refuses the whole op (`Transition`).
#[test]
fn striagapclosetracks_close_all_tracks() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (tl, a, b, c) = striagapwords_tl();
    let d = timeline_core::TransitionKind::Dissolve;
    let mut tl = tl;
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    tl.add_track(Kind::Audio);
    let paired = tl.add_transition(0, 25, d, 5).unwrap();
    assert!(paired.crossfade_at(1, 2).is_some(), "A1's B|C cut pairs with the dissolve");
    let closed = paired.close_gaps_tracks().unwrap();
    for t in 0..2 {
        assert_eq!(closed.tracks[t].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)], "track {t}");
    }
    assert_eq!(closed.tracks[0].transitions[0].at, 20, "the dissolve rides");
    assert_eq!(closed.crossfade_at(1, 2), Some(Crossfade { at: 20, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    assert_eq!((closed.tracks[2].clips.len(), paired.tracks[1].clips[1].at), (0, 15), "the empty track skipped; pure");
    assert_eq!(closed.close_gaps_tracks(), Err(EditError::Gap));
    let mut apart = paired.clone();
    apart.tracks[1].clips[0] = Clip::new(a, 0, 8, 0);
    apart.validate().unwrap();
    assert_eq!(apart.close_gaps_tracks(), Err(EditError::Pairing));
    assert_eq!(format!("{}", EditError::Pairing), "a paired audio fade would come apart: the tracks close by different amounts");
    let black = tl.add_transition_to_black(0, 10, d, 5).unwrap();
    assert_eq!(black.close_gaps_tracks(), Err(EditError::Transition));
    println!("striagapclosetracks: close_gaps_tracks V1 + A1 -> A@0 B@10 C@20, crossfade kept; apart -> Pairing");
}

/// `gap-close-tracks` through `EditorState::verb`: ONE undo step closes V1's inner gap and A1's leading gap, `undo`
/// restores; again: `Gap`, no commit; `gap_tally` reads (gaps, tracks) before and after.
#[test]
fn striagapclosetracks_verb_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, a, _, _) = striagapwords_tl();
    let mut tl = tl;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 3)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.gap_tally(), (2, 2));
    assert_eq!(st.verb("gap-close-tracks"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.gap_tally()), (1, (0, 0)));
    assert_eq!(st.timeline, tl.close_gaps_tracks().unwrap());
    assert_eq!(st.verb("gap-close-tracks"), Some(Err(EditError::Gap)));
    assert_eq!(st.undo_depth(), 1, "a refusal commits nothing");
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striagapclosetracks: gap-close-tracks one undo step, undo restores");
}
// ---- STRIACHANGEDNOTE (LEDGER SR9360): how many tracks differ between two timelines (named tail block) ----

/// `Timeline::tracks_differing` on `base()` (V1: A[0,10)@0, B[20,30)@10; A1 empty): equal is 0; a split on V1 is 1; that
/// split and a clip on A1 is 2; an added track is 1; a mark alone is 0 while `first_difference` still names its tick 7;
/// each one the same both ways.
#[test]
fn striachangednote_tracks_differing() {
    let (tl, a, _) = base();
    assert_eq!(tl.tracks_differing(&tl.clone()), 0);
    let split = tl.split(0, 5).unwrap();
    let mut both = split.clone();
    both.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut more = tl.clone();
    more.add_track(Kind::Video);
    let marked = tl.set_marks((Some(7), None)).unwrap();
    let cases = [(split, 1), (both, 2), (more, 1), (marked.clone(), 0)];
    for (i, (other, want)) in cases.iter().enumerate() {
        assert_eq!(tl.tracks_differing(other), *want, "case {i}");
        assert_eq!(other.tracks_differing(&tl), *want, "case {i} reversed");
    }
    assert_eq!(tl.first_difference(&marked), Some(7));
    println!("striachangednote: tracks_differing equal 0, split 1, split + A1 2, track 1, mark 0");
}
// ---- STRIACLIPFILLGAP (LEDGER SR9361): `fill-gap` puts the selected clip's out edge on the next clip's start (named tail block) ----

/// A[0,10)@0, B[0,10)@10, A[20,30)@25 on V1 (A 100 long, B `b_len` long): a 5-tick gap after B, none after the first A.
fn striaclipfillgap_state(b_len: i64) -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", b_len);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 20, 30, 25)];
    tl.validate().unwrap();
    timeline_core::editor::EditorState::new(tl)
}

/// `fill-gap` on B is exactly `trim_out(0, 1, 15)`: B ends on the next clip's start, one undo step, and undo restores it.
#[test]
fn striaclipfillgap_fills_through_trim_out() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!(st.timeline, tl0.trim_out(0, 1, 15).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[1].end(), st.timeline.tracks[0].clips[2].at), (25, 25));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    println!("striaclipfillgap: B [0,10)@10 -> [0,15)@10, ends at 25");
}

/// A butted clip, the last clip, a source too short for the whole gap and no selection each refuse by name; the timeline
/// and the undo depth do not move (a short source fills nothing, not part of the gap).
#[test]
fn striaclipfillgap_refusals_change_nothing() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::NoClip)));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::NoGap)));
    st.select(0, 2).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::NoGap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    let mut short = striaclipfillgap_state(12);
    let tl1 = short.timeline.clone();
    short.select(0, 1).unwrap();
    assert_eq!(short.verb("fill-gap"), Some(Err(EditError::OutOfSource)));
    assert_eq!((short.timeline.clone(), short.undo_depth()), (tl1, 0));
    println!("striaclipfillgap: butted / last {}, short source {}", EditError::NoGap, EditError::OutOfSource);
}

// ---- STRIATRACKCLEARSIDE (LEDGER SR9359): the clips of one track wholly inside a tick range removed (named tail block) ----

/// On SR9321's timeline (V1 and A1 each A[0,10)@0 + B[20,30)@10, a Dissolve on V1's cut at 10, A1's explicit crossfade
/// there): the after side at 10 drops V1's B and the Dissolve, A1 and its record kept; the before side at 10 drops A1's A and
/// its record, V1 kept; at 5 the clip spanning it stays whole; the whole range is `clear_track`.
#[test]
fn striatrackclearside_span_after_before() {
    let tl = striatrackclear_tl();
    let after = tl.clear_track_span(0, 10, i64::MAX).unwrap();
    assert_eq!(after.tracks[0].clips, vec![tl.tracks[0].clips[0]]);
    assert!(after.tracks[0].transitions.is_empty(), "B went: the Dissolve on its cut goes");
    assert_eq!((&after.tracks[1], &after.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    let before = tl.clear_track_span(1, i64::MIN, 10).unwrap();
    assert_eq!(before.tracks[1].clips, vec![tl.tracks[1].clips[1]]);
    assert!(before.audio_xfades.is_empty(), "A went: the record on its cut goes");
    assert_eq!(before.tracks[0], tl.tracks[0]);
    assert_eq!(tl.clear_track_span(0, 5, i64::MAX).unwrap(), after, "A spans 5 and stays whole");
    assert_eq!(tl.clear_track_span(0, i64::MIN, 5).unwrap(), tl, "nothing ends by 5");
    assert_eq!(tl.clear_track_span(1, i64::MIN, i64::MAX).unwrap(), tl.clear_track(1).unwrap());
    assert_eq!(tl.clear_track_span(2, 0, 10), Err(EditError::NoTrack));
    println!("striatrackclearside: after 10 drops B + Dissolve, before 10 drops A + record, spanning clip kept");
}

/// The side words: one undo step each that undo restores, the selection cleared; nothing going commits nothing; the
/// parent's refusals by name.
#[test]
fn striatrackclearside_words_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striatrackclear_tl();
    let mut st = EditorState::new(tl.clone());
    st.seek(10);
    assert_eq!(st.verb("track-clear-before"), Some(Err(EditError::TrackClear)));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("track-clear-after"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection, st.set.is_empty()), (1, None, true));
    assert_eq!(st.timeline, tl.clear_track_span(0, 10, i64::MAX).unwrap());
    assert_eq!(st.verb("track-clear-after 0"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "nothing left after the playhead: no commit");
    assert_eq!(st.verb("track-clear-before 1"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(st.timeline, tl.clear_track_span(0, 10, i64::MAX).unwrap().clear_track_span(1, i64::MIN, 10).unwrap());
    assert!(st.undo() && st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("track-clear-after 9"), Some(Err(EditError::NoTrack)));
    assert_eq!(st.verb("track-clear-before x"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear-after 0 1"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear-afterx"), None);
    assert_eq!(st.timeline, tl);
    println!("striatrackclearside: track-clear-after / -before one undo step each; nothing going none");
}
// ---- STRIAATTRSCLIP (LEDGER SR9358): attrs-copy / attrs-paste across selections (named tail block) ----

/// `attrs-copy` keeps A's values in the editor's slot (no undo step, the timeline untouched, kept across a deselect);
/// `attrs-paste` onto B alone writes them in ONE commit, the identity kept and the points head-relative; the same paste
/// again commits nothing.
#[test]
fn striaattrsclip_copy_paste_across_selections() {
    let mut st = striamatchattrs_state();
    let tl0 = st.timeline.clone();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("attrs-copy"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl0), "copy is not an edit");
    assert_eq!(st.attrs.map(|v| (v.gain_cdb, v.fade_in, v.fade_out, v.opacity)), Some((-600, 2, 3, 50)));
    assert_eq!(st.attrs_clip_note("attrs-copy").as_deref(), Some("attrs-copy: gain, fades, opacity from 1 clip"));
    st.deselect();
    assert!(st.attrs.is_some(), "the slot survives the selection");
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("attrs-paste"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[0].clips[1]);
    assert_eq!((b.src_in, b.src_out, b.at), (20, 30, 10), "identity kept");
    assert_eq!((b.gain_cdb, b.fade_in, b.fade_out, b.opacity), (-600, 2, 3, 50));
    assert_eq!(b.opacity_keys.iter().collect::<Vec<_>>(), vec![(22, 20), (28, 80)]);
    for d in 0..10 {
        assert_eq!(a.opacity_at(a.at + d), b.opacity_at(b.at + d), "{d} ticks after the head");
    }
    assert_eq!(st.attrs_clip_note("attrs-paste").as_deref(), Some("attrs-paste: gain, fades, opacity onto 1 clip"));
    assert_eq!(st.verb("attrs-paste"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "nothing changed: no commit");
    println!("striaattrsclip: A's values copied to the slot, pasted onto B in one commit");
}

/// One family pastes alone; refused by name `Attrs`: nothing selected (copy and paste), an empty slot, an extra or
/// unknown word, and `opacity` alone onto only audio clips; pasting every family onto an audio clip skips opacity.
#[test]
fn striaattrsclip_family_and_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = striamatchattrs_state();
    let mut empty = EditorState::new(st.timeline.clone());
    assert_eq!(empty.verb("attrs-copy"), Some(Err(EditError::Attrs)), "nothing selected");
    empty.select(0, 1).unwrap();
    assert_eq!(empty.verb("attrs-paste"), Some(Err(EditError::Attrs)), "an empty slot");
    assert_eq!(empty.attrs_clip_note("attrs-paste"), None);
    assert_eq!(st.verb("attrs-copy extra"), Some(Err(EditError::Attrs)));
    assert_eq!(st.verb("attrs-copy"), Some(Ok(())));
    assert_eq!(st.verb("attrs-paste loud"), Some(Err(EditError::Attrs)));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("attrs-paste gain"), Some(Ok(())));
    let b = st.timeline.tracks[0].clips[1];
    assert_eq!((b.gain_cdb, b.fade_in, b.fade_out, b.opacity), (-600, 0, 0, timeline_core::OPAQUE));
    assert!(b.opacity_keys.is_empty());
    st.deselect();
    assert_eq!(st.verb("attrs-paste"), Some(Err(EditError::Attrs)), "nothing selected");
    assert_eq!(st.undo_depth(), 1);

    let mut tl = striamatchattrs_state().timeline;
    let a = tl.tracks[0].clips[0].src;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("attrs-copy"), Some(Ok(())));
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("attrs-paste opacity"), Some(Err(EditError::Attrs)), "opacity named, only audio targets");
    assert_eq!(st.undo_depth(), 0);
    assert_eq!(st.verb("attrs-paste"), Some(Ok(())));
    let c = st.timeline.tracks[1].clips[0];
    assert_eq!((c.gain_cdb, c.fade_in, c.fade_out, c.opacity), (-600, 2, 3, timeline_core::OPAQUE));
    assert!(c.opacity_keys.is_empty());
    assert_eq!(st.attrs_clip_note("attrs-paste").as_deref(), Some("attrs-paste: gain, fades onto 1 clip"));
    println!("striaattrsclip: one family alone; the refusals by name; opacity skipped on audio");
}

// ---- STRIAGAPCLOSESYNC (LEDGER SR9375): the spans empty on every track closed, sync kept (named tail block) ----

/// V1 empty 10..15 and A1 empty 8..13: the one common span is 10..13; `close_common_gaps` moves every later clip on both
/// tracks 3 earlier (C at 22 on both), V1 keeps 10..12 and A1 keeps 8..10, the dissolve on B|C rides and A1's paired
/// crossfade stays on it, an empty track is skipped, the original is untouched; a shorter A1 (open tail) leaves 10..15
/// common and only V1 moves; A1 covering 10..35 leaves no common span (`Gap`); a to-black at a gap closed whole refuses
/// the whole op (`Transition`).
#[test]
fn striagapclosesync_common_spans() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (tl, a, b, c) = striagapwords_tl();
    let d = timeline_core::TransitionKind::Dissolve;
    let mut tl = tl;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 8, 0), Clip::new(b, 20, 32, 13), Clip::new(c, 0, 10, 25)];
    tl.validate().unwrap();
    tl.add_track(Kind::Audio);
    assert_eq!(tl.common_gaps(), vec![(10, 13)]);
    let paired = tl.add_transition(0, 25, d, 5).unwrap();
    assert!(paired.crossfade_at(1, 2).is_some(), "A1's B|C cut pairs with the dissolve");
    let closed = paired.close_common_gaps().unwrap();
    assert_eq!(closed.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 12), Clip::new(c, 0, 10, 22)]);
    assert_eq!(closed.tracks[1].clips, vec![Clip::new(a, 0, 8, 0), Clip::new(b, 20, 32, 10), Clip::new(c, 0, 10, 22)]);
    assert_eq!((closed.track_gaps(0), closed.track_gaps(1)), (vec![(10, 12)], vec![(8, 10)]));
    assert_eq!(closed.tracks[0].transitions[0].at, 22, "the dissolve rides");
    assert_eq!(closed.crossfade_at(1, 2), Some(Crossfade { at: 22, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    assert_eq!((closed.tracks[2].clips.len(), paired.tracks[1].clips[1].at), (0, 13), "the empty track skipped; pure");
    assert_eq!(closed.close_common_gaps(), Err(EditError::Gap));
    let mut short = tl.clone();
    short.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    assert_eq!(short.common_gaps(), vec![(10, 15)]);
    let shut = short.close_common_gaps().unwrap();
    assert_eq!((shut.track_gaps(0), shut.tracks[1].clips.clone()), (vec![], vec![Clip::new(a, 0, 10, 0)]), "only V1 moves");
    let mut covered = tl.clone();
    covered.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 25, 10)];
    assert_eq!((covered.common_gaps(), covered.close_common_gaps()), (vec![], Err(EditError::Gap)));
    let mut same = tl.clone();
    same.tracks[1].clips = same.tracks[0].clips.clone();
    let black = same.add_transition_to_black(0, 10, d, 5).unwrap();
    assert_eq!(black.close_common_gaps(), Err(EditError::Transition));
    println!("striagapclosesync: common 10..13 closed on V1 + A1, C@22 on both, crossfade kept; short A1 -> 10..15");
}

/// `gap-close-sync` through `EditorState::verb`: ONE undo step closes the common span 10..13, `undo` restores; again: no
/// common span left (`Gap`), no commit.
#[test]
fn striagapclosesync_verb_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, a, b, c) = striagapwords_tl();
    let mut tl = tl;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 8, 0), Clip::new(b, 20, 32, 13), Clip::new(c, 0, 10, 25)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("gap-close-sync"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline, tl.close_common_gaps().unwrap());
    assert_eq!(st.verb("gap-close-sync"), Some(Err(EditError::Gap)));
    assert_eq!(st.undo_depth(), 1, "a refusal commits nothing");
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striagapclosesync: gap-close-sync one undo step, undo restores");
}
// ---- STRIACLIPFILLGAPMORE (LEDGER SR9379): fill-gap-before and both fill words over the selection set (named tail block) ----

/// X[10,20)@5, Y[10,20)@20, Z[10,20)@40 on V1 over one 100-tick source: a 5-tick gap before X (from tick 0) and before Y,
/// a 10-tick gap after Y, none after Z (the last clip).
fn striaclipfillgapmore_state() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(a, 10, 20, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    timeline_core::editor::EditorState::new(tl)
}

/// `fill-gap-before` on the third clip of SR9361's fixture is exactly `trim_in(0, 2, 15)` (its start on B's end, 20), one
/// undo step; on a first clip it reaches back to tick 0.
#[test]
fn striaclipfillgapmore_before_through_trim_in() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    st.select(0, 2).unwrap();
    assert_eq!(st.verb("fill-gap-before"), Some(Ok(())));
    assert_eq!(st.timeline, tl0.trim_in(0, 2, 15).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[2].at, st.undo_depth()), (20, 1));
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    let mut first = striaclipfillgapmore_state();
    let tl1 = first.timeline.clone();
    first.select(0, 0).unwrap();
    assert_eq!(first.verb("fill-gap-before"), Some(Ok(())));
    assert_eq!(first.timeline, tl1.trim_in(0, 0, 5).unwrap());
    assert_eq!(first.timeline.tracks[0].clips[0].at, 0);
    println!("striaclipfillgapmore: A [20,30)@25 -> [15,30)@20; X [10,20)@5 -> [5,20)@0");
}

/// A butted clip and a clip at tick 0 refuse `NoGap`; a source too short for the whole gap before refuses `Negative`
/// (trim_in's own); no selection `NoClip`; the timeline and the undo depth do not move.
#[test]
fn striaclipfillgapmore_refusals_change_nothing() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("fill-gap-before"), Some(Err(EditError::NoClip)));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap-before"), Some(Err(EditError::NoGap)));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap-before"), Some(Err(EditError::NoGap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 2, 10, 5)];
    let mut short = timeline_core::editor::EditorState::new(tl.clone());
    short.select(0, 0).unwrap();
    assert_eq!(short.verb("fill-gap-before"), Some(Err(EditError::Negative)));
    assert_eq!((short.timeline.clone(), short.undo_depth()), (tl, 0));
    println!("striaclipfillgapmore: butted / at 0 {}, short source {}", EditError::NoGap, EditError::Negative);
}

/// Both words fill every selected clip, last first, as ONE undo step; one selected clip with no gap on its side refuses
/// the whole word and nothing moves.
#[test]
fn striaclipfillgapmore_set_one_commit() {
    let mut st = striaclipfillgapmore_state();
    let tl0 = st.timeline.clone();
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("fill-gap-before"), Some(Ok(())));
    assert_eq!(st.timeline, tl0.trim_in(0, 1, 5).unwrap().trim_in(0, 0, 5).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[0].clips[1].at, st.undo_depth()), (0, 15, 1));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!(st.timeline, tl0.trim_out(0, 1, 30).unwrap().trim_out(0, 0, 25).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].end(), st.timeline.tracks[0].clips[1].end(), st.undo_depth()), (20, 40, 1));
    assert!(st.undo());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::NoGap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    println!("striaclipfillgapmore: set X,Y before -> @0,@15; after -> end 20,40; with Z {}", EditError::NoGap);
}
// ---- STRIATRACKCLEARMARKS (LEDGER SR9380): `track-clear-marks [<row>]` clears one track between the export marks (named tail block) ----

/// On SR9321's timeline (V1 and A1 each A[0,10)@0 + B[20,30)@10, a Dissolve on V1's cut at 10, A1's explicit crossfade
/// there): no marks or one mark is `NoMarks`; marks 10..20 on the selected V1 drop B and the Dissolve as one undo step, the
/// selection cleared, the marks and A1 kept; at 5..20 A straddles the in mark and stays whole; `track-clear-marks 1` at
/// 0..10 drops A1's A and its record; nothing wholly inside commits nothing; the parent's row refusals by name.
#[test]
fn striatrackclearmarks_word_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striatrackclear_tl();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("track-clear-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    assert_eq!(st.verb("track-clear-marks 0"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    st.set_marks((Some(10), None)).unwrap();
    assert_eq!(st.verb("track-clear-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Out))));
    st.set_marks((Some(10), Some(20))).unwrap();
    let marked = st.timeline.clone();
    let d = st.undo_depth();
    assert_eq!(st.verb("track-clear-marks"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection, st.set.is_empty()), (d + 1, None, true));
    assert_eq!(st.timeline, marked.clear_track_span(0, 10, 20).unwrap());
    assert_eq!(st.timeline.tracks[0].clips, vec![tl.tracks[0].clips[0]]);
    assert!(st.timeline.tracks[0].transitions.is_empty(), "B went: the Dissolve on its cut goes");
    assert_eq!((&st.timeline.tracks[1], &st.timeline.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    assert_eq!(st.timeline.marks, (Some(10), Some(20)));
    assert_eq!(st.verb("track-clear-marks"), Some(Err(EditError::TrackClear)), "the selection was cleared");
    assert!(st.undo());
    assert_eq!(st.timeline, marked);
    st.set_marks((Some(5), Some(20))).unwrap();
    assert_eq!(st.verb("track-clear-marks 0"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips, vec![tl.tracks[0].clips[0]], "A straddles 5 and stays whole");
    st.set_marks((Some(0), Some(10))).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("track-clear-marks 1"), Some(Ok(())));
    assert_eq!(st.timeline, before.clear_track_span(1, 0, 10).unwrap());
    assert_eq!(st.timeline.tracks[1].clips, vec![tl.tracks[1].clips[1]]);
    assert!(st.timeline.audio_xfades.is_empty(), "A went: the record on its cut goes");
    st.set_marks((Some(2), Some(8))).unwrap();
    let d = st.undo_depth();
    assert_eq!(st.verb("track-clear-marks 0"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d, "nothing wholly inside 2..8: no commit");
    assert_eq!(st.verb("track-clear-marks 9"), Some(Err(EditError::NoTrack)));
    assert_eq!(st.verb("track-clear-marks x"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear-marks 0 1"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear-marksx"), None);
    println!("striatrackclearmarks: 10..20 drops B + Dissolve, 5..20 keeps A whole, 0..10 on A1 drops A + record; {}", EditError::NoMarks(timeline_core::Unmarked::Both));
}
// ---- STRIASOURCEUSEDNEXT (LEDGER SR9387): step to the next / previous clip of the primary's source (named tail block) ----

/// On `striasourceused_tl` the A clips in start-then-track order are (0,0)@0 (1,0)@0 (0,1)@10 (0,2)@25: `used_step`
/// selects the neighbour (one clip) and seeks to its start, no wrap at either end (`Ok(None)`, nothing changes), no
/// undo step and the timeline untouched; B alone has no neighbour; nothing selected is `NoClip`.
#[test]
fn striasourceusednext_used_step() {
    use timeline_core::editor::EditorState;
    let tl = striasourceused_tl();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.used_step(true), Err(EditError::NoClip));
    st.select(0, 1).unwrap();
    assert_eq!(st.used_step(true), Ok(Some((0, 2))));
    assert_eq!((st.selection, st.set.clone(), st.playhead), (Some((0, 2)), vec![(0, 2)], 25));
    assert_eq!(st.used_step(true), Ok(None));
    assert_eq!((st.selection, st.playhead), (Some((0, 2)), 25));
    assert_eq!(st.used_step(false), Ok(Some((0, 1))));
    assert_eq!(st.playhead, 10);
    assert_eq!(st.used_step(false), Ok(Some((1, 0))));
    assert_eq!(st.playhead, 0);
    assert_eq!(st.used_step(false), Ok(Some((0, 0))));
    assert_eq!(st.used_step(false), Ok(None));
    assert_eq!((st.selection, st.playhead), (Some((0, 0)), 0));
    assert_eq!(st.used_step(true), Ok(Some((1, 0))));
    st.select(0, 3).unwrap();
    assert_eq!((st.used_step(true), st.used_step(false)), (Ok(None), Ok(None)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
}
// ---- STRIACLIPSBUTT (LEDGER SR9386): butt the selected clips on each track (named tail block) ----

/// V1 three clips at 0 / 30 / 60, V2 two at 5 / 40, V3 one at 0, all selected, V1's middle clip the primary.
fn striaclipsbutt_state() -> (Timeline, timeline_core::editor::EditorState) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    for _ in 0..3 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 30), Clip::new(a, 20, 25, 60)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(a, 30, 40, 40)];
    tl.tracks[2].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    for p in [(0, 2), (1, 0), (1, 1), (2, 0), (0, 1)] {
        st.select_add(p.0, p.1).unwrap();
    }
    assert_eq!(st.selection, Some((0, 1)));
    (tl, st)
}

/// `butt` keeps each track's first selected clip and moves each later one to the end of the one before: the hand fold
/// of `move_clip` per pick, ONE undo step, a track with one pick untouched, the primary on its own clip; a second
/// `butt` is a no-op (no step); undo restores.
#[test]
fn striaclipsbutt_butts_each_track() {
    let (tl, mut st) = striaclipsbutt_state();
    assert_eq!(st.verb("butt"), Some(Ok(())));
    let want = tl.move_clip(0, 1, 0, 10).unwrap().move_clip(0, 2, 0, 20).unwrap().move_clip(1, 1, 1, 15).unwrap();
    assert_eq!(st.timeline, want);
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.selection, Some((0, 1)));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (2, 0)]);
    assert_eq!(st.verb("butt"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already butted: nothing committed");
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striaclipsbutt: V1 0/10/20, V2 5/15, V3 kept, one step");
}

/// Refused whole by name: nothing selected, one pick per track, or an extra word (`AlignNone`); an unselected clip
/// between two picks (`Overlap`, even when the later pick would fit before it); a refused butt changes nothing.
#[test]
fn striaclipsbutt_refusals() {
    let (tl, mut st) = striaclipsbutt_state();
    assert_eq!(st.verb("butt now"), Some(Err(EditError::AlignNone)));
    let mut st1 = timeline_core::editor::EditorState::new(tl.clone());
    assert_eq!(st1.verb("butt"), Some(Err(EditError::AlignNone)));
    st1.select(0, 0).unwrap();
    st1.select_add(1, 0).unwrap();
    assert_eq!(st1.verb("butt"), Some(Err(EditError::AlignNone)));
    let a = tl.tracks[0].clips[0].src;
    let mut gap = tl.clone();
    gap.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 12, 50), Clip::new(a, 20, 25, 60)];
    gap.validate().unwrap();
    let mut st2 = timeline_core::editor::EditorState::new(gap.clone());
    st2.select(0, 0).unwrap();
    st2.select_add(0, 2).unwrap();
    assert_eq!(st2.verb("butt"), Some(Err(EditError::Overlap)));
    assert_eq!((st2.timeline.clone(), st2.undo_depth()), (gap, 0), "a refused butt changes nothing");
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striaclipsbutt: AlignNone x3, Overlap (an unselected clip between) refused whole");
}
// ---- STRIACLIPCENTERMARKS (LEDGER SR9390): `clip-center-marks` centers on the marked range's middle (named tail block) ----

/// base()'s V1 B[20,30)@10 selected with the playhead at 0: no marks refuses `EditError::CenterMarks` and commits
/// nothing; marks (20, 40) put B's middle at 30 (B to 25) as ONE undo step with the playhead untouched; a second word
/// commits nothing; one mark unset refuses by name; marks set with nothing selected is the parent's `EditError::Center`;
/// undoing every step restores the timeline.
#[test]
fn striaclipcentermarks_word_centers_on_the_marks_middle() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("clip-center-marks"), Some(Err(EditError::CenterMarks)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.set_marks((Some(20), Some(40))).unwrap();
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.verb("clip-center-marks"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.undo_depth(), st.playhead), (25, 2, 0));
    assert_eq!(st.verb("clip-center-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "already centered: no commit");
    st.set_marks((Some(20), None)).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("clip-center-marks"), Some(Err(EditError::CenterMarks)));
    assert_eq!(st.timeline, before);
    st.set_marks((Some(20), Some(40))).unwrap();
    st.deselect();
    assert_eq!(st.verb("clip-center-marks"), Some(Err(EditError::Center)));
    assert_eq!(EditError::CenterMarks.to_string(), "clip-center-marks needs the in and out marks");
    assert_eq!(st.verb("clip-center-marks now"), None, "an extra word is not the word");
    while st.undo() {}
    assert_eq!(st.timeline, tl);
    println!("striaclipcentermarks: B@10 -> 25 on marks (20, 40) at playhead 0; unset mark -> {}", EditError::CenterMarks);
}
// ---- STRIAUNDOSAVEDREDO (LEDGER SR9392): the redo stack's holding read over the one stack scan (named tail block) ----

/// An empty redo stack holds nothing; three splits walked all the way back put them on the redo stack: the one-split
/// timeline is one step forward, the three-split one three, the base none; the undo read is untouched (empty undo
/// stack); `walk_until("redo", Some(two))` takes two steps and stops on it.
#[test]
fn striaundosavedredo_redo_holds_reads_the_redo_stack() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.redo_holds(&tl), None, "an empty stack holds nothing");
    st.select(0, 1).unwrap();
    let mut seen = Vec::new();
    for at in [12, 14, 16] {
        st.seek(at);
        st.split_at_playhead().unwrap();
        seen.push(st.timeline.clone());
    }
    assert_eq!(st.walk_all("undo"), 3);
    assert_eq!(st.timeline, tl);
    assert_eq!((st.redo_holds(&seen[0]), st.redo_holds(&seen[2]), st.redo_holds(&tl)), (Some(1), Some(3), None));
    assert_eq!((st.undo_holds(&seen[0]), st.undo_depth()), (None, 0));
    assert_eq!(st.walk_until("redo", Some(&seen[1])), 2);
    assert_eq!((&st.timeline, st.undo_depth(), st.redo_depth()), (&seen[1], 2, 1));
    println!("striaundosavedredo: redo_holds 1 / 3 forward, walk_until redo stops 2 on");
}
// ---- STRIALINKNOTE (LEDGER SR9394): `linked_count` counts the selected clips in a link group (named tail block) ----

#[test]
fn strialinknote_linked_count() {
    let tl = strialinkmore_linked();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.linked_count(), 0, "nothing selected");
    st.select(0, 1).unwrap();
    assert_eq!((st.set.len(), st.linked_count()), (2, 2), "the pair");
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!((st.set.len(), st.linked_count()), (1, 1), "the primary alone, still linked");
    assert_eq!(st.verb("unlink"), Some(Ok(())));
    assert_eq!((st.set.len(), st.linked_count()), (1, 0), "unlinked");
    st.select(0, 0).unwrap();
    assert_eq!((st.set.len(), st.linked_count()), (1, 0), "an unlinked clip");
}
// ---- STRIAATTRSSHOW (LEDGER SR9403): the `attrs` values note (named tail block) ----

/// `attrs` over the primary video clip names gain in dB, fades, opacity and the points; it commits nothing; after
/// `attrs-copy` the slot's values follow ` · slot: `; an audio clip leaves the opacity parts out; the dB rounds to tenths
/// half away from zero with a sign; nothing selected is refused by the parent's `EditError::Attrs` with no note.
#[test]
fn striaattrsshow_note_clip_slot_refusal() {
    let mut st = striamatchattrs_state();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl0), "a view word is not an edit");
    assert_eq!(st.attrs_clip_note("attrs").as_deref(), Some("attrs: 2 clips, 1 differs from the primary in gain, fades, opacity and points (B on V1 at 00:00:00:10): gain -6.0 dB, fades 2/3, opacity 50%, 2 points")); // STRIAATTRSSHOWSET (SR9430): the fixture selects two clips; STRIAATTRSSHOWWHICH (SR9447): the families named
    assert_eq!(st.verb("attrs-copy"), Some(Ok(())));
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!(
        st.attrs_clip_note("attrs").as_deref(),
        Some("attrs: gain 0.0 dB, fades 0/0, opacity 100% · slot: gain -6.0 dB, fades 2/3, opacity 50%, 2 points")
    );
    assert_eq!(st.verb("attrs gain"), Some(Err(EditError::Attrs)), "no family word");
    assert_eq!(st.undo_depth(), 0);
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0).gained(-655)];
    let mut au = timeline_core::editor::EditorState::new(tl);
    let ph = au.playhead; au.playhead = au.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(au.verb("attrs"), Some(Err(EditError::NothingUnder)), "nothing selected");
    au.playhead = ph;
    assert_eq!(au.attrs_clip_note("attrs"), None);
    au.select(1, 0).unwrap();
    assert_eq!(au.verb("attrs"), Some(Ok(())));
    assert_eq!(au.attrs_clip_note("attrs").as_deref(), Some("attrs: gain -6.6 dB, fades 0/0"));
    assert_eq!(Clip::new(a, 0, 10, 0).gained(250).attrs().text(false), "gain +2.5 dB, fades 0/0");
    assert_eq!(Clip::new(a, 0, 10, 0).gained(-4).attrs().text(false), "gain 0.0 dB, fades 0/0");
    println!("striaattrsshow: clip values, slot suffix, audio without opacity, refusal by name");
}
// ---- STRIACHANGEDDETAIL (LEDGER SR9402): which tracks differ, and the first field off the tracks (named tail block) ----

/// `Timeline::differing_tracks` on `base()` (V1: A[0,10)@0, B[20,30)@10; A1 empty): equal is empty; a split on V1 is [0];
/// that split and a clip on A1 is [0, 1]; an added track is [2]; each the same both ways and `tracks_differing` its length.
/// `Timeline::off_track_difference`: equal is `None`; the marks, an added source, a 30 fps time base and an added audio
/// crossfade name `marks`, `sources`, `time base`, `crossfades`, with no track differing.
#[test]
fn striachangeddetail_differing_tracks_and_off_track() {
    use timeline_core::{AudioXfade, Curve};
    let (tl, a, _) = base();
    assert_eq!(tl.differing_tracks(&tl.clone()), Vec::<usize>::new());
    assert_eq!(tl.off_track_difference(&tl.clone()), None);
    let split = tl.split(0, 5).unwrap();
    let mut both = split.clone();
    both.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut more = tl.clone();
    more.add_track(Kind::Video);
    let cases = [(split, vec![0]), (both, vec![0, 1]), (more, vec![2])];
    for (i, (other, want)) in cases.iter().enumerate() {
        assert_eq!(&tl.differing_tracks(other), want, "case {i}");
        assert_eq!(&other.differing_tracks(&tl), want, "case {i} reversed");
        assert_eq!(tl.tracks_differing(other), want.len(), "case {i} count");
    }
    let marked = tl.set_marks((Some(7), None)).unwrap();
    let mut sourced = tl.clone();
    sourced.add_source("C", 40);
    let mut based = Timeline::new(30);
    let (a30, b30) = (based.add_source("A", 100), based.add_source("B", 60));
    based.add_track(Kind::Video);
    based.add_track(Kind::Audio);
    based.tracks[0].clips = vec![Clip::new(a30, 0, 10, 0), Clip::new(b30, 20, 30, 10)];
    let mut faded = tl.clone();
    faded.audio_xfades.push(AudioXfade { track: 1, at: 4, dur: 2, curve: Curve::Linear });
    let named = [(marked, "marks"), (sourced, "sources"), (based, "time base"), (faded, "crossfades")];
    for (i, (other, want)) in named.iter().enumerate() {
        assert_eq!(tl.differing_tracks(other), Vec::<usize>::new(), "named {i}");
        assert_eq!(tl.off_track_difference(other), Some(*want), "named {i}");
        assert_eq!(other.off_track_difference(&tl), Some(*want), "named {i} reversed");
    }
    println!("striachangeddetail: differing_tracks split [0], split + A1 [0, 1], track [2]; off the tracks marks / sources / time base / crossfades");
}
// ---- STRIATRACKCUTMARKS (LEDGER SR9407): `track-cut-marks [<row>]` removes and closes one track's marked span (named tail block) ----

/// SR9321's timeline with V1 = A[0,10)@0, B[20,30)@10, A[40,50)@20, B[40,50)@30 and Dissolves at 10 and 30 (A1 and its
/// explicit crossfade at 10 as there).
fn striatrackcutmarks_tl() -> Timeline {
    let mut tl = striatrackclear_tl();
    let (a, b) = (tl.tracks[0].clips[0].src, tl.tracks[0].clips[1].src);
    tl.tracks[0].clips.push(Clip::new(a, 40, 50, 20));
    tl.tracks[0].clips.push(Clip::new(b, 40, 50, 30));
    tl.add_transition(0, 30, timeline_core::TransitionKind::Dissolve, 2).unwrap()
}

/// Marks 10..20 on V1: B goes with the Dissolve on its cut, the later two clips move to 10 and 20 and the Dissolve at 30
/// moves with them to 20; A1 and its record stay byte-identical. A straddler at either mark refuses by name; nothing
/// inside and nothing later is an equal value; a row past the tracks is `NoTrack`.
#[test]
fn striatrackcutmarks_op_closes_one_track() {
    let tl = striatrackcutmarks_tl();
    let c = tl.tracks[0].clips.clone();
    let v = tl.cut_track_span(0, 10, 20).unwrap();
    assert_eq!(v.tracks[0].clips, vec![c[0], Clip { at: 10, ..c[2] }, Clip { at: 20, ..c[3] }]);
    assert_eq!(v.tracks[0].transitions, vec![timeline_core::Transition { at: 20, ..tl.tracks[0].transitions[1] }]);
    assert_eq!((&v.tracks[1], &v.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    assert_eq!(tl.cut_track_span(0, 5, 20), Err(EditError::Straddle));
    assert_eq!(tl.cut_track_span(0, 15, 30), Err(EditError::Straddle));
    assert_eq!(tl.cut_track_span(0, 40, 50).unwrap(), tl);
    assert_eq!(tl.cut_track_span(2, 10, 20), Err(EditError::NoTrack));
    println!("striatrackcutmarks: 10..20 on V1 drops B, closes the span, carries the Dissolve 30 -> 20; {}", EditError::Straddle);
}

/// The word: `NoMarks` with no marks; marks 10..20 on the selected V1 is one undo step that undo restores, the selection
/// cleared; a straddler refuses with the timeline unchanged; `track-cut-marks 1` at 0..10 drops A1's A and its record and
/// moves B to 0, V1 kept; the parent's row refusals by name.
#[test]
fn striatrackcutmarks_word_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striatrackcutmarks_tl();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("track-cut-marks"), Some(Err(EditError::NoMarks(timeline_core::Unmarked::Both))));
    st.set_marks((Some(10), Some(20))).unwrap();
    let marked = st.timeline.clone();
    let d = st.undo_depth();
    assert_eq!(st.verb("track-cut-marks"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection, st.set.is_empty()), (d + 1, None, true));
    assert_eq!(st.timeline, marked.cut_track_span(0, 10, 20).unwrap());
    assert_eq!(st.timeline.marks, (Some(10), Some(20)));
    assert!(st.undo());
    assert_eq!(st.timeline, marked);
    st.set_marks((Some(5), Some(20))).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("track-cut-marks 0"), Some(Err(EditError::Straddle)));
    assert_eq!(st.timeline, before);
    st.set_marks((Some(0), Some(10))).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("track-cut-marks 1"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips, vec![Clip { at: 0, ..tl.tracks[1].clips[1] }]);
    assert!(st.timeline.audio_xfades.is_empty(), "A went: the record on its cut goes");
    assert_eq!(st.timeline.tracks[0], before.tracks[0]);
    assert_eq!(st.verb("track-cut-marks 9"), Some(Err(EditError::NoTrack)));
    assert_eq!(st.verb("track-cut-marks x"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-cut-marks 0 1"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-cut-marksx"), None);
    println!("striatrackcutmarks: one undo step; A1 at 0..10 drops A + record, B to 0");
}

// ---- STRIAATTRSSHOWSET (LEDGER SR9430): the attrs note over the selected set (named tail block) ----

/// Two selected clips that differ read `1 differs from the primary`; after `match-attrs` they read the same text; a
/// video primary and an audio member with matching gain and fades do not differ (compared on `text(false)`); two members
/// that differ read `2 differ`; the slot suffix follows the set head; one clip reads exactly the parent's note.
#[test]
fn striaattrsshowset_note_over_the_set() {
    use timeline_core::editor::EditorState;
    let v = "gain -6.0 dB, fades 2/3, opacity 50%, 2 points";
    let mut st = striamatchattrs_state();
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!(st.attrs_clip_note("attrs"), Some(format!("attrs: 2 clips, 1 differs from the primary in gain, fades, opacity and points (B on V1 at 00:00:00:10): {v}"))); // STRIAATTRSSHOWWHICH (SR9447): the families named
    assert_eq!(st.verb("match-attrs"), Some(Ok(())));
    assert_eq!(st.verb("attrs"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "attrs adds no undo step");
    assert_eq!(st.attrs_clip_note("attrs"), Some(format!("attrs: 2 clips, {v}")));
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let tl = tl.set_gain(0, 0, -600).unwrap().set_fades(0, 0, 2, 3).unwrap().set_opacity(&[(0, 0)], 50).unwrap();
    let tl = tl.set_gain(1, 0, -600).unwrap().set_fades(1, 0, 2, 3).unwrap();
    let mut mx = EditorState::new(tl);
    mx.select(1, 0).unwrap();
    mx.select_add(0, 0).unwrap();
    assert_eq!(mx.selection, Some((0, 0)));
    assert_eq!(mx.attrs_clip_note("attrs").as_deref(), Some("attrs: 2 clips, gain -6.0 dB, fades 2/3, opacity 50%"), "audio compares on gain and fades");
    mx.select_add(0, 1).unwrap();
    assert_eq!(mx.attrs_clip_note("attrs").as_deref(), Some("attrs: 3 clips, 2 differ from the primary in gain, fades and opacity (A on V1 at 00:00:00:00, A on A1 at 00:00:00:00): gain 0.0 dB, fades 0/0, opacity 100%")); // STRIAATTRSSHOWWHICH (SR9447): the families named
    assert_eq!(mx.verb("attrs-copy"), Some(Ok(())));
    assert_eq!(
        mx.attrs_clip_note("attrs").as_deref(),
        Some("attrs: 3 clips, 2 differ from the primary in gain, fades and opacity (A on V1 at 00:00:00:00, A on A1 at 00:00:00:00): gain 0.0 dB, fades 0/0, opacity 100% · slot: gain 0.0 dB, fades 0/0, opacity 100%")
    );
    mx.select(1, 0).unwrap();
    assert_eq!(mx.attrs_clip_note("attrs").as_deref(), Some("attrs: gain -6.0 dB, fades 2/3 · slot: gain 0.0 dB, fades 0/0, opacity 100%"));
    assert_eq!(mx.undo_depth(), 0);
    println!("striaattrsshowset: set head, same and differing counts, audio on the shared parts, slot suffix");
}
// ---- STRIAFILLGAPSALL (LEDGER SR9420): `fill-gaps` fills every gap on the selection's track (named tail block) ----

/// `fill-gaps` on SR9379's X / Y / Z track (Y selected) fills both gaps, Y then X, exactly as the two trims, as ONE undo
/// step; the note counts two; undo restores the track.
#[test]
fn striafillgapsall_fills_every_gap_one_commit() {
    let mut st = striaclipfillgapmore_state();
    let tl0 = st.timeline.clone();
    st.select(0, 1).unwrap();
    assert_eq!(st.fill_gaps(), Ok((2, 0)));
    assert_eq!(st.timeline, tl0.trim_out(0, 1, 30).unwrap().trim_out(0, 0, 25).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].end(), st.timeline.tracks[0].clips[1].end(), st.undo_depth()), (20, 40, 1));
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    assert_eq!(st.verb("fill-gaps"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0.trim_out(0, 1, 30).unwrap().trim_out(0, 0, 25).unwrap(), 1));
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 2, 0), "fill-gaps: 2 gaps filled");
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 1, 0), "fill-gaps: 1 gap filled");
    println!("striafillgapsall: X,Y,Z -> ends 20,40; {}", timeline_core::editor::fill_gaps_note("fill-gaps", 2, 0));
}

/// A clip whose source is too short for its whole gap is skipped and counted (the parent fills nothing partway); the
/// other gap still fills in the one commit and the note says `, 1 skipped`.
#[test]
fn striafillgapsall_short_source_skipped_and_counted() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 2).unwrap();
    assert_eq!(st.fill_gaps(), Ok((1, 1)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 25).unwrap(), 1));
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 1, 1), "fill-gaps: 1 gap filled, 1 skipped");
    println!("striafillgapsall: X filled, short Y skipped -> {}", timeline_core::editor::fill_gaps_note("fill-gaps", 1, 1));
}

/// No selection refuses `NoClip`; a track with no gap `NoGap`; a track whose every gap is skipped refuses with that
/// refusal (`OutOfSource`); the timeline and the undo depth do not move.
#[test]
fn striafillgapsall_refusals_change_nothing() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.fill_gaps(), Err(EditError::NothingUnder));
    assert_eq!(st.verb("fill-gaps"), Some(Err(EditError::NothingUnder))); // NOSEL-VERBS-ALL NV3 (SR1391): was Some(Err(EditError::NoClip))
    st.playhead = ph;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    let mut butted = timeline_core::editor::EditorState::new(tl.clone());
    butted.select(0, 0).unwrap();
    assert_eq!(butted.fill_gaps(), Err(EditError::NoGap));
    assert_eq!((butted.timeline.clone(), butted.undo_depth()), (tl, 0));
    let mut short = striaclipfillgap_state(12);
    let tl1 = short.timeline.clone();
    short.select(0, 0).unwrap();
    assert_eq!(short.fill_gaps(), Err(EditError::OutOfSource));
    assert_eq!((short.timeline.clone(), short.undo_depth()), (tl1, 0));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl0, 0));
    println!("striafillgapsall: none {}, butted {}, all skipped {}", EditError::NoClip, EditError::NoGap, EditError::OutOfSource);
}

// ---- STRIACHANGEDALL (LEDGER SR9432): every field off the tracks that differs (named tail block) ----

/// `Timeline::off_track_differences` on `base()`: equal is empty; the marks alone `[marks]`; an added source and the marks
/// `[sources, marks]`; an added audio crossfade and the marks `[crossfades, marks]`; each the same both ways, and
/// `Timeline::off_track_difference` is its first element in every case.
#[test]
fn striachangedall_off_track_differences() {
    use timeline_core::{AudioXfade, Curve};
    let (tl, _, _) = base();
    assert_eq!(tl.off_track_differences(&tl.clone()), Vec::<&str>::new());
    let marked = tl.set_marks((Some(7), None)).unwrap();
    let mut sourced = marked.clone();
    sourced.add_source("C", 40);
    let mut faded = marked.clone();
    faded.audio_xfades.push(AudioXfade { track: 1, at: 4, dur: 2, curve: Curve::Linear });
    let cases = [(marked, vec!["marks"]), (sourced, vec!["sources", "marks"]), (faded, vec!["crossfades", "marks"])];
    for (i, (other, want)) in cases.iter().enumerate() {
        assert_eq!(&tl.off_track_differences(other), want, "case {i}");
        assert_eq!(&other.off_track_differences(&tl), want, "case {i} reversed");
        assert_eq!(tl.off_track_difference(other), want.first().copied(), "case {i} first");
    }
    println!("striachangedall: off_track_differences marks / sources + marks / crossfades + marks");
}
// ---- STRIATRACKCUTSPLIT (LEDGER SR9435): `track-cut-marks split [<row>]` cuts a straddler at the mark first (named tail block) ----

/// On SR9407's timeline: no straddler is the parent's result; marks 5..20 split V1's A at 5 and close the span (the later
/// two at 5 and 15, the Dissolve 30 -> 15); 12..18 split B at both marks and drop its middle; 11..30 refuses as the split
/// op does (B's head would be 1 tick under the 2-tick Dissolve); a row past the tracks is `NoTrack`.
#[test]
fn striatrackcutsplit_op_cuts_at_the_marks() {
    let tl = striatrackcutmarks_tl();
    let c = tl.tracks[0].clips.clone();
    let x = tl.tracks[0].transitions.clone();
    assert_eq!(tl.cut_track_span_split(0, 10, 20), tl.cut_track_span(0, 10, 20));
    let v = tl.cut_track_span_split(0, 5, 20).unwrap();
    assert_eq!(v.tracks[0].clips, vec![Clip { src_out: 5, ..c[0] }, Clip { at: 5, ..c[2] }, Clip { at: 15, ..c[3] }]);
    assert_eq!(v.tracks[0].transitions, vec![timeline_core::Transition { at: 15, ..x[1] }]);
    assert_eq!((&v.tracks[1], &v.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    let v = tl.cut_track_span_split(0, 12, 18).unwrap();
    assert_eq!(
        v.tracks[0].clips,
        vec![c[0], Clip { src_out: 22, ..c[1] }, Clip { src_in: 28, at: 12, ..c[1] }, Clip { at: 14, ..c[2] }, Clip { at: 24, ..c[3] }]
    );
    assert_eq!(v.tracks[0].transitions, vec![x[0], timeline_core::Transition { at: 24, ..x[1] }]);
    assert_eq!(tl.cut_track_span_split(0, 11, 30), Err(EditError::Handle));
    assert_eq!(tl.split(0, 11).map(|_| ()), Err(EditError::Handle));
    assert_eq!(tl.cut_track_span_split(2, 10, 20), Err(EditError::NoTrack));
    println!("striatrackcutsplit: 5..20 splits A at 5 and closes; 12..18 drops B's middle; 11..30 {}", EditError::Handle);
}

/// The word: marks 5..20, bare is SR9407's Straddle; `track-cut-marks split` is one undo step equal to the op, the
/// selection cleared, undo restores; `split 1` and `1 split` cut A1 the same way; `split x` / `split 0 1` and
/// `track-clear-marks split` keep the row refusal; 11..30 `split` refuses as the split op does, unchanged.
#[test]
fn striatrackcutsplit_word_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striatrackcutmarks_tl();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.set_marks((Some(5), Some(20))).unwrap();
    let marked = st.timeline.clone();
    let d = st.undo_depth();
    assert_eq!(st.verb("track-cut-marks"), Some(Err(EditError::Straddle)));
    assert_eq!(st.timeline, marked);
    assert_eq!(st.verb("track-cut-marks split"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.selection, st.set.is_empty()), (d + 1, None, true));
    assert_eq!(st.timeline, marked.cut_track_span_split(0, 5, 20).unwrap());
    assert!(st.undo());
    assert_eq!(st.timeline, marked);
    let want = marked.cut_track_span_split(1, 5, 20).unwrap();
    assert_eq!(want.tracks[1].clips, vec![Clip { src_out: 5, ..tl.tracks[1].clips[0] }]);
    assert_eq!(st.verb("track-cut-marks split 1"), Some(Ok(())));
    assert_eq!(st.timeline, want);
    assert!(st.undo());
    assert_eq!(st.verb("track-cut-marks 1 split"), Some(Ok(())));
    assert_eq!(st.timeline, want);
    assert!(st.undo());
    assert_eq!(st.verb("track-cut-marks split x"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-cut-marks split 0 1"), Some(Err(EditError::TrackClear)));
    assert_eq!(st.verb("track-clear-marks split"), Some(Err(EditError::TrackClear)));
    st.set_marks((Some(11), Some(30))).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("track-cut-marks split 0"), Some(Err(EditError::Handle)));
    assert_eq!(st.timeline, before);
    println!("striatrackcutsplit: one undo step; `split` before or after the row");
}

// ---- STRIATRANSITIONINFO (LEDGER SR9439): a transition kind's word (named tail block) ----
#[test]
fn striatransitioninfo_kind_code() {
    use timeline_core::{TransitionKind, WipeDir, edl::kind_code};
    assert_eq!(kind_code(TransitionKind::Dissolve), "D");
    let mut n = 0;
    for code in 0..=999u16 {
        if let Some(d) = WipeDir::from_code(code) {
            assert_eq!(kind_code(TransitionKind::Wipe(d)), format!("W{code:03}"));
            n += 1;
        }
    }
    assert!(n > 0, "the built wipes");
    println!("striatransitioninfo: {n} wipe words");
}
// ---- STRIAATTRSSHOWWHICH (LEDGER SR9447): which families differ in the attrs note (named tail block) ----

/// The differing head names the families in the fixed order: gain alone; gain and fades; a gain that reads the same
/// rounded text (-6.0 dB) but holds other centi-dB values; points at other ticks with the same count; a video primary
/// and an audio member with equal gain and fades do not differ; no undo step.
#[test]
fn striaattrsshowwhich_families_named() {
    use timeline_core::editor::EditorState;
    let note = |tl: Timeline, picks: &[(usize, usize)]| {
        let mut st = EditorState::new(tl);
        st.select(picks[0].0, picks[0].1).unwrap();
        for &(t, i) in &picks[1..] {
            st.select_add(t, i).unwrap();
        }
        assert_eq!(st.undo_depth(), 0);
        st.attrs_clip_note("attrs").unwrap()
    };
    let (tl, a, _) = base();
    let g = tl.set_gain(0, 0, -600).unwrap();
    assert_eq!(note(g.clone(), &[(0, 1), (0, 0)]), "attrs: 2 clips, 1 differs from the primary in gain (B on V1 at 00:00:00:10): gain -6.0 dB, fades 0/0, opacity 100%");
    let gf = g.set_fades(0, 0, 2, 3).unwrap();
    assert_eq!(note(gf, &[(0, 1), (0, 0)]), "attrs: 2 clips, 1 differs from the primary in gain and fades (B on V1 at 00:00:00:10): gain -6.0 dB, fades 2/3, opacity 100%");
    let near = g.set_gain(0, 1, -604).unwrap();
    assert_eq!(note(near, &[(0, 1), (0, 0)]), "attrs: 2 clips, 1 differs from the primary in gain (B on V1 at 00:00:00:10): gain -6.0 dB, fades 0/0, opacity 100%");
    let k1 = tl.set_opacity_key(&[(0, 0)], 2, Some(20)).unwrap().set_opacity_key(&[(0, 1)], 15, Some(20)).unwrap();
    assert_eq!(note(k1, &[(0, 1), (0, 0)]), "attrs: 2 clips, 1 differs from the primary in points (B on V1 at 00:00:00:10): gain 0.0 dB, fades 0/0, opacity 100%, 1 point");
    let mut mx = tl.clone();
    mx.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mx = mx.set_opacity(&[(0, 0)], 50).unwrap();
    assert_eq!(note(mx, &[(1, 0), (0, 0)]), "attrs: 2 clips, gain 0.0 dB, fades 0/0, opacity 50%");
    println!("striaattrsshowwhich: gain, gain and fades, values not the rounded text, points, audio on the shared parts");
}
// ---- STRIAFILLGAPSBEFORE (LEDGER SR9446): `fill-gaps-before` fills every in-edge gap on the selection's track (named tail block) ----

/// `fill-gaps-before` on SR9379's X / Y / Z track (Y selected) fills all three in-edge gaps (X back to tick 0), Z then Y
/// then X, exactly as the three trims, as ONE undo step; undo restores the track; the note counts three.
#[test]
fn striafillgapsbefore_fills_every_in_gap_one_commit() {
    let mut st = striaclipfillgapmore_state();
    let tl0 = st.timeline.clone();
    let want = tl0.trim_in(0, 2, 0).unwrap().trim_in(0, 1, 5).unwrap().trim_in(0, 0, 5).unwrap();
    st.select(0, 1).unwrap();
    assert_eq!(st.fill_gaps_on(timeline_core::editor::Edge::In), Ok((3, 0)));
    assert_eq!(st.timeline, want);
    let c = &st.timeline.tracks[0].clips;
    assert_eq!((c[0].at, c[1].at, c[2].at, st.undo_depth()), (0, 15, 30, 1));
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    assert_eq!(st.verb("fill-gaps-before"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (want, 1));
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps-before", 3, 0), "fill-gaps-before: 3 gaps filled");
    println!("striafillgapsbefore: X,Y,Z -> starts 0,15,30; {}", timeline_core::editor::fill_gaps_note("fill-gaps-before", 3, 0));
}

/// A clip whose source cannot reach back over its whole gap is skipped and counted, the other gap still fills in the one
/// commit; that clip alone refuses with trim_in's own refusal; a track butted from tick 0 refuses `NoGap`; no selection
/// `NoClip`; nothing moves on a refusal; `fill_gaps` is still the out-edge walk.
#[test]
fn striafillgapsbefore_skips_and_refuses() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(a, 10, 20, 20)];
    tl.validate().unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    let ph = st.playhead; st.playhead = st.timeline.end() + 10; // NOSEL-VERBS-ALL NV3 (SR1391): measured where nothing is under the playhead (at the old playhead the word now acts on the clip there)
    assert_eq!(st.fill_gaps_on(timeline_core::editor::Edge::In), Err(EditError::NothingUnder));
    st.playhead = ph;
    assert_eq!(st.verb("fill-gaps-before"), Some(Err(EditError::NothingUnder))); // NOSEL-VERBS-ALL NV3 (SR1391): was Some(Err(EditError::NoClip))
    st.select(0, 1).unwrap();
    assert_eq!(st.fill_gaps_on(timeline_core::editor::Edge::In), Ok((1, 1)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 5).unwrap(), 1));
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps-before", 1, 1), "fill-gaps-before: 1 gap filled, 1 skipped");
    let mut one = Timeline::new(25);
    let b = one.add_source("B", 100);
    one.add_track(Kind::Video);
    one.tracks[0].clips = vec![Clip::new(b, 0, 10, 5)];
    one.validate().unwrap();
    let refusal = one.trim_in(0, 0, -5).unwrap_err();
    let mut lone = timeline_core::editor::EditorState::new(one.clone());
    lone.select(0, 0).unwrap();
    assert_eq!(lone.fill_gaps_on(timeline_core::editor::Edge::In), Err(refusal));
    assert_eq!((lone.timeline.clone(), lone.undo_depth()), (one, 0));
    let mut out = striaclipfillgap_state(50);
    let tl1 = out.timeline.clone();
    out.select(0, 0).unwrap();
    assert_eq!(out.fill_gaps(), Ok((1, 0)));
    assert!(out.undo());
    let mut flush = Timeline::new(25);
    let f = flush.add_source("F", 100);
    flush.add_track(Kind::Video);
    flush.tracks[0].clips = vec![Clip::new(f, 0, 10, 0), Clip::new(f, 10, 20, 10)];
    let mut fl = timeline_core::editor::EditorState::new(flush.clone());
    fl.select(0, 0).unwrap();
    assert_eq!(fl.fill_gaps_on(timeline_core::editor::Edge::In), Err(EditError::NoGap));
    assert_eq!((fl.timeline.clone(), fl.undo_depth()), (flush, 0));
    assert_eq!(out.timeline, tl1);
    println!("striafillgapsbefore: short X skipped, Y filled; alone {refusal}; flush {}", EditError::NoGap);
}

// ---- STRIATRANSITIONINFOMORE (LEDGER SR9460): a transition's two clips (named tail block) ----
#[test]
fn striatransitioninfomore_transition_clips() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
    let tr = &tl.tracks[0];
    assert_eq!(tr.transition_clips(10), (Some(&tr.clips[0]), Some(&tr.clips[1])), "a cut: the outgoing ends there, the incoming starts there");
    assert_eq!(tr.transition_clips(0), (None, Some(&tr.clips[0])), "from black: no outgoing");
    assert_eq!(tr.transition_clips(20), (Some(&tr.clips[1]), None), "to black: no incoming");
    assert_eq!(tr.transition_clips(5), (None, None), "inside a clip: neither");
}

// ---- STRIAATTRSSHOWWHO (LEDGER SR9464): which members differ in the attrs note (named tail block) ----

/// Four differing members name the first three in set order, then `, ..`; a pick that names no clip is counted and not
/// listed; when only such a pick differs the head names no family and no member; no undo step.
#[test]
fn striaattrsshowwho_members_named() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[0].clips.push(Clip::new(a, 10, 20, 20));
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let tl = tl.set_gain(0, 0, -600).unwrap();
    let mut st = EditorState::new(tl.clone());
    for (t, i) in [(0, 1), (0, 2), (1, 0), (1, 1), (0, 0)] {
        st.select_add(t, i).unwrap();
    }
    assert_eq!(st.selection, Some((0, 0)));
    assert_eq!(
        st.attrs_clip_note("attrs").as_deref(),
        Some("attrs: 5 clips, 4 differ from the primary in gain (B on V1 at 00:00:00:10, A on V1 at 00:00:00:20, A on A1 at 00:00:00:00, ..): gain -6.0 dB, fades 0/0, opacity 100%")
    );
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    st.set.push((1, 9));
    assert_eq!(st.attrs_clip_note("attrs").as_deref(), Some("attrs: 3 clips, 2 differ from the primary in gain (B on V1 at 00:00:00:10): gain -6.0 dB, fades 0/0, opacity 100%"));
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.set.push((1, 9));
    assert_eq!(st.attrs_clip_note("attrs").as_deref(), Some("attrs: 2 clips, 1 differs from the primary: gain -6.0 dB, fades 0/0, opacity 100%"));
    assert_eq!(st.undo_depth(), 0);
    println!("striaattrsshowwho: three members then .., a no-clip pick counted not listed, no families no members");
}
// ---- STRIASELECTHERE (LEDGER SR9461): `select-here` selects every clip under the playhead, no edit (named tail block) ----

#[test]
fn striaselecthere_selects_every_clip_under_the_playhead() {
    let (mut tl, a, b) = base();
    let v2 = tl.add_track(Kind::Video);
    tl.tracks[1].clips = vec![Clip::new(b, 0, 5, 0), Clip::new(b, 0, 5, 30)];
    tl.tracks[v2].clips = vec![Clip::new(a, 0, 5, 0)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    let doc = st.timeline.clone();
    st.seek(2);
    assert_eq!(st.verb("select-here"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((v2, 0)), vec![(0, 0), (1, 0), (v2, 0)]), "every track, the top video primary");
    st.seek(32);
    assert_eq!(st.select_here(), Ok(()));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]), "audio only: the first found is primary");
    st.seek(25);
    assert_eq!(st.verb("select-here"), Some(Err(EditError::NoClip)), "no clip under the playhead");
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]), "the selection kept");
    assert_eq!((&st.timeline, st.undo_depth()), (&doc, 0), "a selection word: no edit, no step");
}

// ---- STRIACLIPSATWALK (LEDGER SR9481): `Timeline::clips_at`, the one track walk under a tick (named tail block) ----

#[test]
fn striaclipsatwalk_order_on_three_tracks() {
    let (mut tl, a, b) = base();
    let v2 = tl.add_track(Kind::Video);
    tl.tracks[1].clips = vec![Clip::new(b, 0, 5, 0), Clip::new(b, 0, 5, 30)];
    tl.tracks[v2].clips = vec![Clip::new(a, 0, 5, 0)];
    tl.validate().unwrap();
    assert_eq!(tl.clips_at(2), vec![(v2, 0), (0, 0), (1, 0)], "V2, V1, then A1");
    assert_eq!(tl.clips_at(12), vec![(0, 1)], "V1 only");
    assert_eq!(tl.clips_at(32), vec![(1, 1)], "A1 only");
    assert_eq!(tl.clips_at(25), Vec::<(usize, usize)>::new(), "a gap on every track");
    let mut st = EditorState::new(tl.clone());
    st.seek(2);
    assert_eq!(st.select_here(), Ok(()));
    assert_eq!(st.selection, tl.clips_at(2).first().copied(), "select-here's primary is the walk's first pick");
}
// ---- STRIAFILLGAPSPARTIAL (LEDGER SR9470): `fill-gaps partial` fills a short source's gap as far as it allows (named tail block) ----
/// SR9420's short-source track (B 0..10 of a 12-tick source, a 10-tick gap after it): `fill-gaps partial` trims B out to
/// its source's end (B ends at 32) and fills X's gap whole, counted `(1 filled, 1 part, 0 skipped)` in ONE undo step;
/// `verb("fill-gaps partial")` is the same edit; without `partial` the walk still skips B, as the parent.
#[test]
fn striafillgapspartial_out_edge_part_fill() {
    use timeline_core::editor::{Edge, EditorState, fill_gaps_note, fill_gaps_note_parts};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    let want = tl.trim_out(0, 1, 12).unwrap().trim_out(0, 0, 25).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 2).unwrap();
    assert_eq!(st.fill_gaps_with(Edge::Out, true), Ok((1, 1, 0)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (want.clone(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].end(), 32);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("fill-gaps partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (want, 1));
    assert!(st.undo());
    assert_eq!(st.fill_gaps_on(Edge::Out), Ok((1, 1)));
    assert_eq!(st.timeline, tl.trim_out(0, 0, 25).unwrap());
    assert_eq!(fill_gaps_note_parts("fill-gaps", 1, 1, 0), "fill-gaps: 1 gap filled, 1 part filled");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 2, 1, 0), "fill-gaps: 2 gaps filled, 1 part filled");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 2, 2, 1), "fill-gaps: 2 gaps filled, 2 parts filled, 1 skipped");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 1, 0, 1), fill_gaps_note("fill-gaps", 1, 1));
    println!("striafillgapspartial: short B to 32, X whole -> {}", fill_gaps_note_parts("fill-gaps", 1, 1, 0));
}
/// `fill-gaps-before partial`: a clip with 3 source ticks before its in point and a 15-tick gap moves its start back 3
/// (a part), a clip with room fills whole, a clip with no room at all (`src_in` 0) is skipped with trim_in's refusal, in
/// ONE commit; a lone clip with no room refuses as the parent does and nothing moves.
#[test]
fn striafillgapspartial_in_edge_part_skip_and_refuse() {
    use timeline_core::editor::{Edge, EditorState, fill_gaps_note_parts};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(a, 3, 13, 30), Clip::new(a, 50, 60, 50)];
    tl.validate().unwrap();
    let want = tl.trim_in(0, 2, 40).unwrap().trim_in(0, 1, 0).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.fill_gaps_with(Edge::In, true), Ok((1, 1, 1)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (want.clone(), 1));
    let c = &st.timeline.tracks[0].clips;
    assert_eq!((c[0].at, c[1].at, c[2].at), (5, 27, 40));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gaps-before partial"), Some(Ok(())));
    assert_eq!(st.timeline, want);
    assert_eq!(fill_gaps_note_parts("fill-gaps-before", 1, 1, 1), "fill-gaps-before: 1 gap filled, 1 part filled, 1 skipped");
    let mut one = Timeline::new(25);
    let b = one.add_source("B", 100);
    one.add_track(Kind::Video);
    one.tracks[0].clips = vec![Clip::new(b, 0, 10, 5)];
    one.validate().unwrap();
    let refusal = one.trim_in(0, 0, -5).unwrap_err();
    let mut lone = EditorState::new(one.clone());
    lone.select(0, 0).unwrap();
    assert_eq!(lone.fill_gaps_with(Edge::In, true), Err(refusal));
    assert_eq!((lone.timeline.clone(), lone.undo_depth()), (one, 0));
    println!("striafillgapspartial: in edge starts 5,27,40 -> {}; lone {refusal}", fill_gaps_note_parts("fill-gaps-before", 1, 1, 1));
}
/// The argument is `partial` or nothing: `fill_gaps_args` reads both words with and without it, any other argument is
/// `None` and `fill_gaps_bad_arg` names it (`fill-gaps: 'bogus' is not partial`); other words are neither.
#[test]
fn striafillgapspartial_args() {
    use timeline_core::editor::{Edge, fill_gaps_args, fill_gaps_bad_arg};
    assert_eq!(fill_gaps_args("fill-gaps"), Some(("fill-gaps", Edge::Out, false)));
    assert_eq!(fill_gaps_args("fill-gaps partial"), Some(("fill-gaps", Edge::Out, true)));
    assert_eq!(fill_gaps_args("fill-gaps-before"), Some(("fill-gaps-before", Edge::In, false)));
    assert_eq!(fill_gaps_args("fill-gaps-before partial"), Some(("fill-gaps-before", Edge::In, true)));
    assert_eq!(fill_gaps_args("fill-gaps bogus"), None);
    assert_eq!(fill_gaps_args("fill-gap partial"), Some(("fill-gap", Edge::Out, true))); // STRIAFILLGAPPARTIAL (SR9498): the args fn knows the single-clip words
    assert_eq!(fill_gaps_bad_arg("fill-gaps bogus").as_deref(), Some("fill-gaps: 'bogus' is not partial"));
    assert_eq!(fill_gaps_bad_arg("fill-gaps-before 3").as_deref(), Some("fill-gaps-before: '3' is not partial"));
    assert_eq!((fill_gaps_bad_arg("fill-gaps"), fill_gaps_bad_arg("fill-gaps partial"), fill_gaps_bad_arg("fill-gap x").as_deref()), (None, None, Some("fill-gap: 'x' is not partial"))); // STRIAFILLGAPPARTIAL (SR9498): refused by name
    println!("striafillgapspartial: args ok; {}", fill_gaps_bad_arg("fill-gaps bogus").unwrap());
}
// ---- STRIASELECTSAMEATTRS (LEDGER SR9480): select every clip whose values equal the primary's (named tail block) ----

/// `select-same-attrs` keeps the primary and selects every clip whose values equal its values (an audio clip on gain and
/// fades alone; a video clip at another opacity and an audio clip at another gain not); a previously selected clip that
/// does not match leaves the set; no undo step. A primary whose values no other clip has is refused `SameAttrs` with the
/// set untouched; nothing selected or an extra word is refused `Attrs`. The parent walk still names the differing family.
#[test]
fn striaselectsameattrs_selects_matches() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let tl = tl.set_opacity(&[(0, 1)], 50).unwrap().set_gain(1, 1, -600).unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::NoClip))); // NOSEL-VERBS-ALL NV2 (SR1390, Q4): was Err(EditError::Attrs)
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(
        st.attrs_clip_note("attrs").as_deref(),
        Some("attrs: 2 clips, 1 differs from the primary in opacity (B on V1 at 00:00:00:10): gain 0.0 dB, fades 0/0, opacity 100%")
    );
    assert_eq!(st.verb("select-same-attrs keys"), Some(Err(EditError::Attrs))); // STRIASELECTSAMEFAMILY (SR9503): `gain` is a family now
    assert_eq!(st.verb("select-same-attrs"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.select(0, 1).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::SameAttrs)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(0, 1), (1, 1)]));
    assert_eq!(st.undo_depth(), 0);
    println!("striaselectsameattrs: primary kept, the audio match selected, the 50 % and -6 dB clips not; no match refused");
}

// ---- STRIASELECTHEREKIND (LEDGER SR9496): `select-here video|audio`, the walk filtered by track kind (named tail block) ----

#[test]
fn striaselectherekind_filters_by_track_kind() {
    let (mut tl, a, b) = base();
    let v2 = tl.add_track(Kind::Video);
    tl.tracks[1].clips = vec![Clip::new(b, 0, 5, 0), Clip::new(b, 0, 5, 30)];
    tl.tracks[v2].clips = vec![Clip::new(a, 0, 5, 0)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    let doc = st.timeline.clone();
    st.seek(2);
    assert_eq!(st.verb("select-here video"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((v2, 0)), vec![(0, 0), (v2, 0)]), "video tracks only, the top primary");
    assert_eq!(st.verb("select-here audio"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]), "audio tracks only");
    assert_eq!(st.select_here_kind(None), Ok(()));
    assert_eq!(st.set.clone(), vec![(0, 0), (1, 0), (v2, 0)], "None is the bare word");
    st.seek(12);
    assert_eq!(st.verb("select-here audio"), Some(Err(EditError::NoClip)), "no audio clip at 12");
    assert_eq!((st.selection, st.set.clone()), (Some((v2, 0)), vec![(0, 0), (1, 0), (v2, 0)]), "the selection kept");
    assert_eq!(st.verb("select-here up"), Some(Err(EditError::NotKind)));
    assert_eq!(EditError::NotKind.to_string(), "not video or audio");
    assert_eq!(st.verb("select-here"), Some(Ok(())), "the bare word as before");
    assert_eq!(st.set.clone(), vec![(0, 1)]);
    assert_eq!((&st.timeline, st.undo_depth()), (&doc, 0), "a selection word: no edit, no step");
}

// ---- STRIAFILLGAPPARTIAL (LEDGER SR9498): `fill-gap partial` / `fill-gap-before partial` (named tail block) ----

/// SR9470's short-B track (B 0..10 of a 12-tick source, a 10-tick gap after it): `fill-gap partial` on B trims it out to
/// its source's end (B ends at 32) in ONE undo step, where the bare word refuses trim_out's own way and nothing moves;
/// X and B selected together fill in ONE commit, X whole and B as far as its source allows.
#[test]
fn striafillgappartial_out_edge_set() {
    use timeline_core::editor::{Edge, EditorState, fill_gaps_args};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    assert_eq!(fill_gaps_args("fill-gap partial"), Some(("fill-gap", Edge::Out, true)));
    assert_eq!(fill_gaps_args("fill-gap-before"), Some(("fill-gap-before", Edge::In, false)));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    let refusal = tl.trim_out(0, 1, 20).unwrap_err();
    assert_eq!(st.verb("fill-gap"), Some(Err(refusal)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 0));
    assert_eq!(st.verb("fill-gap partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 12).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].end(), 32);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("fill-gap partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 12).unwrap().trim_out(0, 0, 25).unwrap(), 1));
    println!("striafillgappartial: fill-gap partial B -> end 32; bare {refusal}; X+B one commit");
}

/// `fill-gap-before partial`: a clip with 3 source ticks before its in point and a 15-tick gap moves its start back 3; a
/// clip with no room (`src_in` 0) refuses trim_in's own way, alone or in the selection set, and nothing moves.
#[test]
fn striafillgappartial_in_edge_and_no_room() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(a, 3, 13, 30)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap-before partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 0).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].at, 27);
    assert!(st.undo());
    let refusal = tl.trim_in(0, 0, -5).unwrap_err();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap-before partial"), Some(Err(refusal)));
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("fill-gap-before partial"), Some(Err(refusal)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striafillgappartial: fill-gap-before partial -> at 27; no room {refusal}");
}
// ---- STRIASELECTSAMEFAMILY (LEDGER SR9503): select-same-attrs on one family (named tail block) ----

/// `select-same-attrs gain|fades|opacity` reads one family of the parent's comparison: from the opaque video primary
/// `gain` picks the 50 % video clip and the unity audio clip (not the -6 dB one), `fades` picks all three, `opacity` is
/// refused `SameOpacity` (the one other video clip differs; audio clips are never compared on opacity), as it is from an
/// audio primary; from the -6 dB clip `gain` is refused `SameGain` with the set untouched and `fades` picks all three; an
/// unknown family or a second family word is refused `Attrs`; no undo step and the timeline unchanged throughout.
#[test]
fn striaselectsamefamily_matches_one_family() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let tl = tl.set_opacity(&[(0, 1)], 50).unwrap().set_gain(1, 1, -600).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same-attrs gain"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1), (1, 0)]));
    assert_eq!(st.verb("select-same-attrs fades"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1), (1, 0), (1, 1)]));
    assert_eq!(st.verb("select-same-attrs opacity"), Some(Err(EditError::SameOpacity)));
    assert_eq!((st.selection, st.set.len()), (Some((0, 0)), 4));
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("select-same-attrs opacity"), Some(Err(EditError::SameOpacity)), "an audio primary");
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("select-same-attrs gain"), Some(Err(EditError::SameGain)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]));
    assert_eq!(st.verb("select-same-attrs fades"), Some(Ok(())));
    assert_eq!((st.selection, st.set.len()), (Some((1, 1)), 4));
    assert_eq!(st.verb("select-same-attrs keys"), Some(Err(EditError::Attrs)));
    assert_eq!(st.verb("select-same-attrs gain fades"), Some(Err(EditError::Attrs)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    println!("striaselectsamefamily: gain 3, fades 4, opacity refused, the -6 dB gain refused");
}

// ---- STRIADESELECTTRACK (LEDGER SR9506): `deselect_track` narrows the set off the primary's track (named tail block) ----

#[test]
fn striadeselecttrack_editor() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.deselect_track(), Err(EditError::NoClip), "nothing selected");
    st.select_all();
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1), (1, 0), (1, 1)]));
    let ph = st.playhead;
    assert_eq!(st.deselect_track(), Ok((2, 2)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0), (1, 1)]), "A1 kept, its first pick primary");
    assert_eq!((&st.timeline, st.undo_depth(), st.playhead), (&tl, 0, ph), "a selection word: no edit, no undo step");
    assert_eq!(st.deselect_track(), Err(EditError::OneTrack), "every selected clip on A1");
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0), (1, 1)]), "the set kept");
    st.deselect();
    assert_eq!(st.deselect_track(), Err(EditError::NoClip));
    assert_eq!(EditError::OneTrack.to_string(), "every selected clip is on one track");
}

#[test]
fn striadeselecttrack_linked_mate_stays_dropped() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.set, vec![(0, 0), (1, 0)], "the pair");
    assert_eq!(st.deselect_track(), Ok((1, 1)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]), "the V1 mate is not handed back");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

// ---- STRIASELECTKIND (LEDGER SR9505): `select-video` / `select-audio` select every clip of one track kind (named tail block) ----

#[test]
fn striaselectkind_editor_selects_one_kind() {
    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-video"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]), "V1's clips, the first pick primary");
    assert_eq!(st.verb("select-audio"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0), (1, 1)]), "A1's clips replace them");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "a selection word: no edit, no undo step");
}

#[test]
fn striaselectkind_editor_drops_mates_of_the_other_kind() {
    let tl = strialinkmore_linked();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-video"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]), "A1's linked mate is not taken");
    assert_eq!(st.verb("select-audio"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0), (1, 1)]), "V1's linked mate is not taken");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

#[test]
fn striaselectkind_editor_no_clip_of_the_kind_keeps_the_selection() {
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("select-audio"), Some(Err(EditError::NoClip)), "A1 is empty");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 1)]), "the selection kept");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

// ---- STRIACOMMITRESULT (LEDGER SR9837 round nine): a word on a locked track returns SR9200's refusal (named tail block) ----

/// A (100 ticks), B (60 ticks); V1 holds A[0,10)@0 and B[20,30)@15 (a gap 10..15); A1 empty.
fn striacommitresult_gap() -> Timeline {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 15)];
    tl.validate().unwrap();
    tl
}

/// SR9200: an edit of a locked track is refused `Locked` whole. `extend-in` with B selected and the playhead at 12 trims
/// B's in edge to tick 12 (unlocked: one step); with V1 locked it returns the refusal, timeline and undo depth unchanged.
#[test]
fn striacommitresult_extend_locked_refuses() {
    use timeline_core::editor::EditorState;
    let tl = striacommitresult_gap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 1).unwrap();
    open.seek(12);
    assert_eq!(open.verb("extend-in"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips[1].at, open.undo_depth()), (12, 1));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 1).unwrap();
    st.seek(12);
    assert_eq!(st.verb("extend-in"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
}

/// SR9200 through the gap words: `gap-close-tracks` closes V1's gap 10..15 (unlocked: B at 10, one step); with V1 locked
/// it returns the refusal, timeline and undo depth unchanged.
#[test]
fn striacommitresult_gapclosetracks_locked_refuses() {
    use timeline_core::editor::EditorState;
    let tl = striacommitresult_gap();
    let mut open = EditorState::new(tl.clone());
    assert_eq!(open.verb("gap-close-tracks"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips[1].at, open.undo_depth()), (10, 1));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    assert_eq!(st.verb("gap-close-tracks"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
}

/// SR9200 through the fill walk: `fill-gaps` with A selected grows A's out edge over the gap 10..15 (unlocked: A ends at
/// 15, one step); with V1 locked it returns the refusal, timeline and undo depth unchanged.
#[test]
fn striacommitresult_fillgaps_locked_refuses() {
    use timeline_core::editor::EditorState;
    let tl = striacommitresult_gap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("fill-gaps"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips[0].end(), open.undo_depth()), (15, 1));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gaps"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
}

// STRIACOMMITRESULT round ten (LEDGER SR9837): the words where another statement follows the commit. A refused word returns
// SR9200's refusal AND leaves the session state the statement after the commit would have changed (selection, set,
// transition pick) as it was; the unlocked copy edits.

/// `transition-all 4` with B and the second A selected and the transition at 10 picked adds a transition at 20 and drops
/// the pick (unlocked: two transitions, one step, no pick); with V1 locked: the refusal, nothing moved, the pick kept.
#[test]
fn striacommitresult_transitionall_locked_keeps_the_pick() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 50, 20)];
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    let pick = |st: &mut EditorState| {
        st.select_transition(0, 0).unwrap();
        st.select(0, 1).unwrap();
        st.select_add(0, 2).unwrap();
    };
    let mut open = EditorState::new(tl.clone());
    pick(&mut open);
    assert_eq!(open.verb("transition-all 4"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].transitions.len(), open.undo_depth(), open.transition), (2, 1, None));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    pick(&mut st);
    assert_eq!(st.verb("transition-all 4"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.transition, st.selection, st.set.clone()), (Some((0, 0)), Some((0, 2)), vec![(0, 1), (0, 2)]), "refused: the pick and the set kept");
}

/// `split-marks` with marks 5..20 cuts A at 5 and B at 20 and selects the clips between (unlocked: four clips, one step,
/// the set the two middle pieces); with V1 locked: the refusal, nothing moved, A still the selection.
#[test]
fn striacommitresult_splitmarks_locked_keeps_the_selection() {
    use timeline_core::editor::EditorState;
    let tl = striacommitresult_gap().set_marks((Some(5), Some(20))).unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("split-marks"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips.len(), open.undo_depth(), open.set.clone()), (4, 1, vec![(0, 1), (0, 2)]));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("split-marks"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the selection kept");
}

/// `reverse-order` with A and B selected (B the primary) puts B first and the primary follows B to index 0 (unlocked: one
/// step); with V1 locked: the refusal, nothing moved, the primary still at index 1.
#[test]
fn striacommitresult_reverseorder_locked_keeps_the_primary() {
    use timeline_core::editor::EditorState;
    let (tl, _, b) = base();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    open.select_add(0, 1).unwrap();
    assert_eq!(open.verb("reverse-order"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips[0].src, open.undo_depth(), open.selection), (b, 1, Some((0, 0))));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 0), (0, 1)]), "refused: the primary kept");
}

/// `lift-marks` with marks 5..15 lifts the range and drops the selection (unlocked: one step, nothing selected); with V1
/// locked: the refusal, nothing moved, A still selected.
#[test]
fn striacommitresult_liftmarks_locked_keeps_the_selection() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_marks((Some(5), Some(15))).unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("lift-marks"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.undo_depth(), open.selection), (1, None));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("lift-marks"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the selection kept");
}

/// `crop-marks` with marks 5..15 trims A to 5..10 and B to 10..15 and drops the selection (unlocked: one step, nothing
/// selected); with V1 locked: the refusal, nothing moved, A still selected.
#[test]
fn striacommitresult_cropmarks_locked_keeps_the_selection() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_marks((Some(5), Some(15))).unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("crop-marks"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.undo_depth(), open.selection), (1, None));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("crop-marks"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the selection kept");
}

/// `split-every 5` with A selected cuts A into two pieces and selects both (unlocked: three clips, one step); with V1
/// locked: the refusal, nothing moved, the set still A alone.
#[test]
fn striacommitresult_splitevery_locked_keeps_the_set() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("split-every 5"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips.len(), open.undo_depth(), open.set.clone()), (3, 1, vec![(0, 0), (0, 1)]));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    let edits = st.edits(); // round eleven: the set rebuilt from an unchanged timeline is the same set, but `settle` counts
    assert_eq!(st.verb("split-every 5"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the set kept");
    assert_eq!(st.edits(), edits, "refused: no settled edit counted");
}

/// `heal` with A[0,10)@0 and A[10,20)@10 (a through edit) both selected joins them (unlocked: one clip, one step, the set
/// that clip); with V1 locked: the refusal, nothing moved, both still selected.
#[test]
fn striacommitresult_heal_locked_keeps_the_set() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl.validate().unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    open.select_add(0, 1).unwrap();
    assert_eq!(open.verb("heal"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips.len(), open.undo_depth(), open.set.clone()), (1, 1, vec![(0, 0)]));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    let edits = st.edits(); // round eleven: the set re-found on an unchanged timeline is the same set, but `settle` counts
    assert_eq!(st.verb("heal"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 0), (0, 1)]), "refused: the set kept");
    assert_eq!(st.edits(), edits, "refused: no settled edit counted");
}

/// `track-clear` with A selected empties V1 and drops the selection (unlocked: V1 empty, one step, nothing selected); with
/// V1 locked: the refusal, nothing moved, A still selected.
#[test]
fn striacommitresult_trackclear_locked_keeps_the_selection() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("track-clear"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips.len(), open.undo_depth(), open.selection), (0, 1, None));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("track-clear"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the selection kept");
}

/// `track-cut-marks` with marks 0..10 and A selected removes A and closes the span (unlocked: B alone at 0, one step,
/// nothing selected); with V1 locked: the refusal, nothing moved, A still selected.
#[test]
fn striacommitresult_trackcutmarks_locked_keeps_the_selection() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let tl = tl.set_marks((Some(0), Some(10))).unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(0, 0).unwrap();
    assert_eq!(open.verb("track-cut-marks"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks[0].clips.len(), open.timeline.tracks[0].clips[0].at, open.undo_depth(), open.selection), (1, 0, 1, None));
    let locked = tl.set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("track-cut-marks"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 0), "refused: nothing moved");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "refused: the selection kept");
}

/// `track-dup` with A (V1) the primary and A1's clip in the set copies V1 right after it, and the A1 pick moves up one
/// with its track (unlocked: three tracks, one step, the set (0,0) (2,0)). With A1 locked the copy is an insert that
/// changes no track's content, so SR9835's lock guard (`lock_guard_by` through the track map) lets it pass: A1 rides to
/// index 2 still locked with its clips untouched, the set follows it, and one undo puts the value back.
#[test]
fn striacommitresult_trackdup_locked_keeps_the_set() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.validate().unwrap();
    let mut open = EditorState::new(tl.clone());
    open.select(1, 0).unwrap();
    open.select_add(0, 0).unwrap();
    assert_eq!(open.verb("track-dup"), Some(Ok(())), "unlocked: the word edits");
    assert_eq!((open.timeline.tracks.len(), open.undo_depth(), open.selection, open.set.clone()), (3, 1, Some((0, 0)), vec![(0, 0), (2, 0)]));
    let locked = tl.set_track_lock(1, true).unwrap();
    let mut st = EditorState::new(locked.clone());
    st.select(1, 0).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.verb("track-dup"), Some(Ok(())), "locked A1 untouched by the copy: the word edits");
    assert_eq!((st.timeline.tracks.len(), st.undo_depth()), (3, 1));
    assert_eq!(st.timeline.tracks[2], locked.tracks[1], "A1 rode to index 2, locked, its clips as before");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (2, 0)]), "the set follows its tracks");
    assert!(st.undo());
    assert_eq!(st.timeline, locked, "one undo step");
}

// ---- STRIATRACKORDERDRAG (LEDGER SR9988): `move_track_to` walks same-kind swaps in one commit (named tail block) ----

/// V1 A1 V2 A2 A3: A1 holds A[0,10)@0, A2 B[0,10)@0, A3 A[20,30)@20; the videos are empty.
fn striatrackorderdrag_five() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 60);
    for k in [Kind::Video, Kind::Audio, Kind::Video, Kind::Audio, Kind::Audio] {
        tl.add_track(k);
    }
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[3].clips = vec![Clip::new(b, 0, 10, 0)];
    tl.tracks[4].clips = vec![Clip::new(a, 20, 30, 20)];
    tl.validate().unwrap();
    tl
}

/// A1 dragged to A3's slot: two same-kind steps (V2 skipped), every slot keeps its kind, the others slide up one,
/// the selection follows its clip, ONE undo step that restores the timeline.
#[test]
fn striatrackorderdrag_move_track_to_skips_other_kinds_one_commit() {
    let tl = striatrackorderdrag_five();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.move_track_to(1, 4), Ok(()));
    let kinds: Vec<Kind> = st.timeline.tracks.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, vec![Kind::Video, Kind::Audio, Kind::Video, Kind::Audio, Kind::Audio], "each slot keeps its kind");
    assert_eq!(
        (&st.timeline.tracks[1].clips, &st.timeline.tracks[3].clips, &st.timeline.tracks[4].clips),
        (&tl.tracks[3].clips, &tl.tracks[4].clips, &tl.tracks[1].clips)
    );
    assert_eq!((st.selection, st.undo_depth()), (Some((4, 0)), 1), "the selection follows; one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, tl, "one undo restores");
    // Up: A3 to A1's slot, the same walk the other way.
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.move_track_to(4, 1), Ok(()));
    assert_eq!((&st.timeline.tracks[1].clips, &st.timeline.tracks[3].clips), (&tl.tracks[4].clips, &tl.tracks[1].clips));
}

/// Refused by name, nothing committed and the selection unchanged: kinds differ, no such track, a locked track (the
/// commit's lock guard: the held picks go back). `from == to` commits nothing.
#[test]
fn striatrackorderdrag_refusals_keep_the_picks() {
    let mut tl = striatrackorderdrag_five();
    tl.tracks[4].locked = true;
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.move_track_to(1, 2), Err(EditError::Kind));
    assert_eq!(st.move_track_to(1, 9), Err(EditError::NoTrack));
    assert_eq!(st.move_track_to(1, 1), Ok(()));
    assert_eq!(st.move_track_to(1, 4), Err(EditError::Locked));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]), "a refused move leaves the selection where it was");
}
// ---- STRIATRACKORDERDRAGUNDOMAP (LEDGER SR10036): the header drag tags `TrackMap::Move`, so undo / redo remap the picks (named tail block) ----

/// The five fixture's audio slots (1, 3, 4): A1 to A3's slot rotates them, V1 and V2 stay; `inv` takes `fwd` back, and
/// the move the other way is the mirror rotation. Hand-worked, written, not run.
#[test]
fn striatrackorderdragundomap_move_map_fwd_inv() {
    use timeline_core::editor::TrackMap;
    let m = TrackMap::Move(1, 4, 0b11010);
    let fwd: Vec<Option<usize>> = (0..5).map(|t| m.fwd(t)).collect();
    assert_eq!(fwd, vec![Some(0), Some(4), Some(2), Some(1), Some(3)]);
    for t in 0..5 {
        assert_eq!(m.inv(m.fwd(t).unwrap()), Some(t), "{t}");
    }
    let back = TrackMap::Move(4, 1, 0b11010);
    assert_eq!((back.fwd(4), back.fwd(1), back.fwd(3), back.fwd(2)), (Some(1), Some(3), Some(4), Some(2)));
}

/// A1's clip picked with A2's in the set and the target on A2; A1 dragged to A3's slot moves the picks; undo puts every
/// pick back on its own track (before this arc the selection stayed on (4, 0), A3's clip); redo moves them again.
#[test]
fn striatrackorderdragundomap_undo_redo_remap_the_picks() {
    let tl = striatrackorderdrag_five();
    let mut st = EditorState::new(tl.clone());
    st.select(3, 0).unwrap();
    st.select_add(1, 0).unwrap();
    st.target = Some(3);
    assert_eq!(st.move_track_to(1, 4), Ok(()));
    assert_eq!((st.selection, st.set.clone(), st.target), (Some((4, 0)), vec![(1, 0), (4, 0)], Some(1)));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!((st.selection, st.set.clone(), st.target), (Some((1, 0)), vec![(1, 0), (3, 0)], Some(3)), "undo remaps the picks");
    assert_eq!(st.selected(), Some(tl.tracks[1].clips[0].clone()), "the picked clip is A1's again");
    assert!(st.redo());
    assert_eq!((st.selection, st.set.clone(), st.target), (Some((4, 0)), vec![(1, 0), (4, 0)], Some(1)), "redo moves them again");
}

// ---- STRIAGRADESLIDER (LEDGER SR9986): the grade slider drag over the selection set (named tail block) ----

/// A set of two video clips (the primary at brightness 0, the other at 300): the slider armed on brightness, dragged a
/// quarter swing right on the primary, moves BOTH by the primary's delta (250) in ONE undo step; undo restores both.
#[test]
fn striagradeslider_set_moves_each_by_the_delta() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{GradeDrag, Layout, pan_half};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 100, 0), Clip::new(a, 0, 100, 100)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("color 300 0 0"), Some(Ok(())));
    let held = st.timeline.clone();
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.selection, Some((0, 0)));
    let l = Layout::of(320, 160, &st);
    let (x0, x1) = (l.x_of(0), l.x_of(100));
    let (x, y) = (((x0 + x1) / 2) as f64, l.row_y(0) as f64 + 20.0);
    let mut d = GradeDrag::begin(&st, l, x, y, 0).expect("the primary's body begins the slider");
    d.update(x + pan_half(x0, x1) as f64 / 4.0);
    d.finish(&mut st).unwrap();
    let b = |st: &EditorState, i: usize| st.timeline.tracks[0].clips[i].grade.brightness;
    assert_eq!((b(&st, 0), b(&st, 1), st.undo_depth()), (250, 550, 2));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, held);
}

// ---- STRIALINKRATE (LEDGER SR9866): a link mate of another rate or direction trims by the primary's timeline ticks (named tail block) ----

/// SR863's linked pair with A1's first clip replaced by `mate` (V1's first clip: reel A 0..10 at 0, 1x).
fn strialinkrate_linked(mate: Clip) -> Timeline {
    let mut tl = striacliplink_base();
    tl.tracks[1].clips[0] = mate;
    tl.validate().unwrap();
    tl.set_group(&[(0, 0), (1, 0)], 1).unwrap()
}

/// A 0.5x mate (5 source ticks over 10 timeline ticks): `trim out -2` on the 1x primary moves the mate's out by one source
/// tick, so both ends land on tick 8; ONE undo step restores both.
#[test]
fn strialinkrate_half_speed_mate_keeps_the_edge() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip::new(a, 0, 5, 0).at_rate(0x8000));
    assert_eq!(tl.tracks[1].clips[0].len(), 10);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.trim(Edge::Out, -2).unwrap();
    assert_eq!(st.timeline, tl.trim_out(0, 0, 8).unwrap().trim_out(1, 0, 4).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].end(), st.timeline.tracks[1].clips[0].end()), (8, 8), "the pair's ends together");
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
}

/// A step the 0.5x mate cannot lay exactly (9 ticks would need 4.5 source ticks) refuses the whole trim by name: nothing
/// committed, the primary untouched too.
#[test]
fn strialinkrate_step_the_mate_cannot_land_is_refused() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip::new(a, 0, 5, 0).at_rate(0x8000));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.trim(Edge::Out, -1), Err(EditError::LinkRate));
    assert_eq!(st.verb("{"), Some(Err(EditError::LinkRate)), "the `{{` word rides the same trim");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "nothing committed");
    assert_eq!(EditError::LinkRate.to_string(), "a linked clip at another speed cannot move its edge by that many ticks (trim or slip by a step it can land)");
}

/// A 2x mate (20 source ticks over 10): `]` moves both starts to tick 1 (the mate's in by two source ticks, its end kept at
/// 10); `rtrim out -2` then ends both at 8 and ripples each track's next clip to 8.
#[test]
fn strialinkrate_double_speed_mate_trims_and_ripples() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip::new(a, 0, 20, 0).at_rate(0x2_0000));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("]"), Some(Ok(())));
    let m = st.timeline.tracks[1].clips[0];
    assert_eq!((m.src_in, m.at, m.end()), (2, 1, 10), "the mate's in moved by its own two source ticks");
    assert_eq!(st.timeline.tracks[0].clips[0].at, 1);
    assert_eq!(st.verb("rtrim out -2"), Some(Ok(())));
    let (v, m) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[1].clips[0]);
    assert_eq!((v.end(), m.end(), m.src_out), (8, 8, 16), "both ends at 8, the mate's out four source ticks in");
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[1].clips[1].at), (8, 8), "both tracks rippled");
    assert_eq!(st.undo_depth(), 2, "one step per trim");
}

/// A reversed 1x mate (a behaviour change: SR910 handed it the primary's source edge): `trim out -2` moves the mate's
/// TIMELINE out edge, which is its source in edge, so both ends land on 8.
#[test]
fn strialinkrate_reversed_mate_trims_its_timeline_edge() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip { reverse: true, ..Clip::new(a, 0, 10, 0) });
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.trim(Edge::Out, -2).unwrap();
    let m = st.timeline.tracks[1].clips[0];
    assert_eq!((m.src_in, m.src_out, m.at, m.end()), (2, 10, 0, 8), "the reversed mate's src_in moved, its start kept");
    assert_eq!(st.timeline, tl.trim_out(0, 0, 8).unwrap().trim_in(1, 0, 2).unwrap());
    assert_eq!(st.undo_depth(), 1);
}

// ---- STRIALINKRATESLIP (LEDGER SR10016): a link mate of another rate or direction slips by the primary's timeline span (named tail block) ----

/// A 2x mate (20 source ticks over 10): `slip 2` on the 1x primary slips the mate by four source ticks, the same two
/// timeline ticks of picture; ONE undo step restores both (hand-worked numbers).
#[test]
fn strialinkrateslip_double_speed_mate_slips_the_same_span() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip::new(a, 0, 20, 0).at_rate(0x2_0000));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slip 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.slip(0, 0, 2).unwrap().slip(1, 0, 4).unwrap());
    let m = st.timeline.tracks[1].clips[0];
    assert_eq!((m.src_in, m.src_out, m.at, m.end()), (4, 24, 0, 10), "the mate slipped by its own four source ticks");
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
}

/// A 0.5x mate (5 source ticks over 10): `slip 1` would need half a source tick, refused whole by the parent's `LinkRate`
/// (nothing committed, the primary untouched too); `slip 2` slips the mate by one (hand-worked numbers).
#[test]
fn strialinkrateslip_span_the_mate_cannot_land_is_refused() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip::new(a, 0, 5, 0).at_rate(0x8000));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slip 1"), Some(Err(EditError::LinkRate)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "nothing committed");
    assert_eq!(st.verb("slip 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.slip(0, 0, 2).unwrap().slip(1, 0, 1).unwrap());
    assert_eq!(st.undo_depth(), 1);
}

/// A reversed 1x mate (a behaviour change: SR910 slipped it the primary's source way, so its picture moved the opposite
/// timeline way): `slip 2` slips it by -2, so both pictures move two ticks earlier (hand-worked numbers: the primary's
/// source 2 and the mate's source 12 both move from tick 2 to tick 0).
#[test]
fn strialinkrateslip_reversed_mate_slips_the_other_source_way() {
    let a = striacliplink_base().tracks[0].clips[0].src;
    let tl = strialinkrate_linked(Clip { reverse: true, ..Clip::new(a, 5, 15, 0) });
    assert_eq!((tl.tracks[0].clips[0].src_at(2), tl.tracks[1].clips[0].src_at(2)), (2, 12));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("slip 2"), Some(Ok(())));
    assert_eq!(st.timeline, tl.slip(0, 0, 2).unwrap().slip(1, 0, -2).unwrap());
    assert_eq!((st.timeline.tracks[0].clips[0].src_at(0), st.timeline.tracks[1].clips[0].src_at(0)), (2, 12), "both pictures moved together");
    assert_eq!(st.undo_depth(), 1);
}

// ---- STRIASPEEDRIPPLELINKED (LEDGER SR9975): rspeed carries the link mates (named tail block) ----

/// STRIASPEEDRIPPLELINKED: on `striacliplink_linked` (V1 A 0..10 @0 + B @10, A1 A 0..10 @0 + B @10, the first clips
/// group 1) `rspeed 0.5` re-rates and ripples BOTH tracks in ONE undo step; on the unlinked base A1 stays; a mate already
/// at 2x would change length by another amount and refuses the whole word (`SpeedLink`), nothing committed.
#[test]
fn striaspeedripplelinked_rspeed_carries_the_mate() {
    let ln = striacliplink_linked();
    let (a, b) = (ln.tracks[0].clips[0].src, ln.tracks[0].clips[1].src);
    let mut st = EditorState::new(ln.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("rspeed 0.5"), Some(Ok(())));
    let want = vec![Clip { group: 1, ..Clip::new(a, 0, 10, 0).at_rate(0x8000) }, Clip::new(b, 20, 30, 20)];
    assert_eq!(st.timeline.tracks[0].clips, want, "V1 re-rated and rippled");
    assert_eq!(st.timeline.tracks[1].clips, want, "A1, the link mate, re-rated and rippled the same");
    assert_eq!(st.undo_depth(), 1, "one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, ln, "undo restores both tracks");
    let base = striacliplink_base();
    let mut st = EditorState::new(base.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("rspeed 0.5"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1], base.tracks[1], "no link mate: A1 stays");
    let mut odd = ln.clone();
    odd.tracks[1].clips[0] = odd.tracks[1].clips[0].at_rate(0x2_0000);
    let mut st = EditorState::new(odd.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("rspeed 0.5"), Some(Err(EditError::SpeedLink)));
    assert_eq!((&st.timeline, st.undo_depth()), (&odd, 0), "a refusal commits nothing");
    assert_eq!(EditError::SpeedLink.to_string(), "a link mate would change length by another amount at that speed");
    println!("striaspeedripplelinked: rspeed 0.5 moves V1 and A1 B to 20; a 2x mate -> {}", EditError::SpeedLink);
}
// ---- STRIASPEEDLINKED (LEDGER SR9997): plain speed carries the link mates (named tail block) ----

/// STRIASPEEDLINKED: on `striacliplink_linked` (V1 and A1 each A 0..10 @0 + B @10, the first clips group 1) `set_speed`
/// 2x re-rates BOTH first clips (0..5, hand-worked) with no ripple, B staying @10 on both, in ONE undo step; on the
/// unlinked base A1 stays; 0.5x runs the primary into B (`Overlap`); a mate already at 2x would change length by 0, not
/// the primary's -5 (hand-worked), and refuses the whole word (`SpeedLink`), nothing committed.
#[test]
fn striaspeedlinked_speed_carries_the_mate() {
    let ln = striacliplink_linked();
    let a = ln.tracks[0].clips[0].src;
    let mut st = EditorState::new(ln.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.set_speed(0x2_0000), Ok(()));
    let want = Clip { group: 1, ..Clip::new(a, 0, 10, 0).at_rate(0x2_0000) };
    for k in 0..2 {
        assert_eq!(st.timeline.tracks[k].clips[0], want, "track {k}: the first clip re-rated");
        assert_eq!((st.timeline.tracks[k].clips[0].at, st.timeline.tracks[k].clips[0].end()), (0, 5), "track {k}");
        assert_eq!(st.timeline.tracks[k].clips[1], ln.tracks[k].clips[1], "track {k}: no ripple, B stays");
    }
    assert_eq!(st.undo_depth(), 1, "one undo step");
    assert!(st.undo());
    assert_eq!(st.timeline, ln, "undo restores both tracks");
    assert_eq!(st.set_speed(0x8000), Err(EditError::Overlap), "0.5x runs A into B at 10");
    assert_eq!((&st.timeline, st.undo_depth()), (&ln, 0), "a refusal commits nothing");
    let base = striacliplink_base();
    let mut st = EditorState::new(base.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.set_speed(0x2_0000), Ok(()));
    assert_eq!(st.timeline.tracks[1], base.tracks[1], "no link mate: A1 stays");
    let mut odd = ln.clone();
    odd.tracks[1].clips[0] = odd.tracks[1].clips[0].at_rate(0x2_0000);
    let mut st = EditorState::new(odd.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.set_speed(0x2_0000), Err(EditError::SpeedLink));
    assert_eq!((&st.timeline, st.undo_depth()), (&odd, 0), "a refusal commits nothing");
    println!("striaspeedlinked: speed 2x re-rates V1 and A1 to 0..5, B stays @10; a 2x mate -> {}", EditError::SpeedLink);
}

// ---- STRIACLIPSWAPEDGEOUTER (LEDGER SR9983): a from / to-black on the outer run edges is carried (named tail block) ----

/// base() (A[0,10)@0 | B[20,30)@10) with an eased from-black 5 on A's head: the swap leaves it on tick 0, now on B, with
/// its kind, length and ease; swapping back is the original.
#[test]
fn striaclipswapedgeouter_from_black_head_stays_on_the_span_head() {
    let (tl, a, b) = base();
    let mut g = tl.add_transition_from_black(0, 0, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    g.tracks[0].transitions[0].ease = timeline_core::Ease::In;
    g.validate().unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 0, ..x0 }], "the fade from black is on B now");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgeouter: from-black 5 (ease in) kept at 0 on B");
}

/// base() with a to-black 5 on B's tail at 20: the swap leaves it on tick 20, now on A (handle 90); swapping back is the
/// original (B's handle 30).
#[test]
fn striaclipswapedgeouter_to_black_tail_stays_on_the_span_tail() {
    let (tl, a, b) = base();
    let g = tl.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 20, ..x0 }], "the fade to black is on A now");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgeouter: to-black 5 kept at 20 on A");
}

/// Refusals named `Swap`: the new head clip is shorter than the from-black, the new tail clip has no handle for the
/// to-black; a PLAIN dissolve on the outer tail butted to a clip outside the runs is carried on its tick (STRIACLIPSWAPEDGEPLAIN SR10162); a
/// to-black on the earlier run's tail across a gap between the runs is carried with its gap (STRIACLIPSWAPEDGEGAP SR10104).
#[test]
fn striaclipswapedgeouter_refusals() {
    use timeline_core::TransitionKind::Dissolve;
    let (tl, a, b) = base();
    let mut s = tl.clone();
    s.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 45, 10)];
    let s = s.add_transition_from_black(0, 0, Dissolve, 8).unwrap();
    assert_eq!(s.swap_clips(0, 0), Err(EditError::Swap), "the 5-tick clip cannot take a from-black of 8");
    let mut h = tl.clone();
    h.tracks[0].clips = vec![Clip::new(b, 50, 60, 0), Clip::new(a, 0, 10, 10)];
    let h = h.add_transition_to_black(0, 20, Dissolve, 5).unwrap();
    assert_eq!(h.swap_clips(0, 0), Err(EditError::Swap), "B as the new tail has no handle past 60");
    let mut p = tl.clone();
    p.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    let p = p.add_transition(0, 20, Dissolve, 2).unwrap();
    assert_eq!(p.swap_clips(0, 0).map(|s| s.tracks[0].transitions[0].at), Ok(20), "STRIACLIPSWAPEDGEPLAIN (SR10162): a plain dissolve on the outer tail stays on 20, now after A");
    let mut q = tl.clone();
    q.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 12)];
    let q = q.add_transition_to_black(0, 10, Dissolve, 2).unwrap();
    assert_eq!(q.swap_clips(0, 0).map(|s| s.tracks[0].transitions[0].at), Ok(10), "STRIACLIPSWAPEDGEGAP (SR10104): a to-black across the gap between the runs stays on the gap's start, now on B");
    println!("striaclipswapedgeouter: short head, no handle refused; plain outer and gapped to-black carried");
}

/// A1 mirrors V1 (A[0,10)@0 | B[20,30)@10) under a from-black 5 on V1's head, so A1's A fades in from silence: the bare
/// audio swap stays pinned; the sync swap carries the from-black onto V1's B and A1's fade from silence follows onto B.
#[test]
fn striaclipswapedgeouter_sync_audio_fade_follows() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition_from_black(0, 0, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let fade = Some(Crossfade { at: 0, dur: 5, curve: Curve::Linear, partner: Partner::Silence });
    assert_eq!(g.crossfade_at(1, 0), fade);
    assert_eq!(g.swap_clips(1, 0), Err(EditError::Swap), "the bare audio swap: the fade from silence pins");
    let s = g.swap_runs_sync(0, 0, 1, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10)]);
    assert_eq!(s.tracks[1].clips, s.tracks[0].clips, "A1 swapped with V1");
    assert_eq!(s.tracks[0].transitions[0].at, 0);
    assert_eq!(s.crossfade_at(1, 0), fade, "the fade from silence is on A1's B now");
    println!("striaclipswapedgeouter: sync carries from-black and its audio fade onto B");
}

/// `swap-next` over the from-black is ONE undo step; `undo` gives the original back.
#[test]
fn striaclipswapedgeouter_word_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let g = tl.add_transition_from_black(0, 0, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let mut st = EditorState::new(g.clone());
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline, g.swap_clips(0, 0).unwrap());
    assert!(st.undo());
    assert_eq!(st.timeline, g);
    println!("striaclipswapedgeouter: swap-next over a from-black, one undo step");
}

// ---- STRIAXFADEPAIRTOP (LEDGER SR9977): the implied fade pairs with the topmost video track (named tail block) ----

/// Rule: V1 (dissolve 2) and V2 (dissolve 4) both pair A1's cut at 10; the implied crossfade takes V2's, the top one
/// `schedule::top` shows; with V2's dissolve gone, V1's pairs.
#[test]
fn striaxfadepairtop_crossfade_takes_the_top_video_track() {
    let tl = striatrackorderkeys_tl(2, 4);
    assert_eq!(tl.audio_crossfade(2, 1).map(|x| x.dur), Some(4));
    let x = tl.crossfade_at(2, 1).expect("an implied crossfade");
    assert_eq!((x.at, x.dur, x.curve, x.partner), (10, 4, timeline_core::Curve::Linear, timeline_core::Partner::Clip));
    let low = tl.remove_transition(1, 10).unwrap();
    assert_eq!(low.audio_crossfade(2, 1).map(|x| x.dur), Some(2));
    assert_eq!(low.crossfade_at(2, 1).map(|x| x.dur), Some(2));
}

/// Rule: V1, V2, A1 each A[0, 10)@0; V1 fades from / to black over 2, V2 over 4: the audio's fade from and to silence
/// take V2's (the top) length.
#[test]
fn striaxfadepairtop_black_fades_take_the_top_video_track() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    for kind in [Kind::Video, Kind::Video, Kind::Audio] {
        let t = tl.add_track(kind);
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0)];
    }
    let dissolve = timeline_core::TransitionKind::Dissolve;
    for (v, d) in [(0, 2), (1, 4)] {
        tl = tl.add_transition_from_black(v, 0, dissolve, d).unwrap();
        tl = tl.add_transition_to_black(v, 10, dissolve, d).unwrap();
    }
    let x = tl.crossfade_at(2, 0).expect("a fade from silence");
    assert_eq!((x.at, x.dur, x.partner), (0, 4, timeline_core::Partner::Silence));
    let y = tl.fade_to_silence(2, 0).expect("a fade to silence");
    assert_eq!((y.at, y.dur, y.partner), (10, 4, timeline_core::Partner::Silence));
}

// ---- STRIAOPACITYRATEFOLD (LEDGER SR9972): the opacity points' clock at the clip's rate and direction (named tail block) ----

/// B = source 1's 0..10 at tick 10 with points (0, 0 %) and (9, 90 %), at `rate_q16`, reversed when `rev`, on V1 alone.
fn striaopacityratefold_b(rate_q16: u32, rev: bool) -> Timeline {
    use timeline_core::OpacityKeys;
    let (mut tl, _, b) = base();
    let k = OpacityKeys::NONE.with(0, 0).unwrap().with(9, 90).unwrap();
    tl.tracks[0].clips = vec![Clip::new(b, 0, 10, 10).with_opacity_keys(k).at_rate(rate_q16).reversed(rev)];
    tl.validate().unwrap();
    tl
}

/// The hand-worked numbers of SR9175's row: `key_tick` is `src_at`, `key_at` the first tick that shows a source tick, at
/// 2x, 0.5x, reversed 1x and reversed 2x; a point set at the playhead is stored on the source tick shown there and paints
/// at `key_at` of it (written, not run).
#[test]
fn striaopacityratefold_key_pair_rated_and_reversed() {
    let tl = striaopacityratefold_b(0x2_0000, false);
    let c = tl.tracks[0].clips[0];
    assert_eq!((c.at, c.end()), (10, 15), "2x: five ticks");
    assert_eq!((c.key_at(3), c.key_tick(12), c.key_at(4), c.opacity_at(12)), (12, 4, 12, 40), "2x");
    let c = tl.set_opacity_key(&[(0, 0)], 13, Some(50)).unwrap().tracks[0].clips[0];
    assert!(c.opacity_keys.iter().any(|p| p == (6, 50)), "2x: playhead 13 shows source 6");
    assert_eq!(c.key_at(6), 13, "2x: the point paints under the playhead");

    let tl = striaopacityratefold_b(0x8000, false);
    let c = tl.set_opacity_key(&[(0, 0)], 17, Some(50)).unwrap().tracks[0].clips[0];
    assert!(c.opacity_keys.iter().any(|p| p == (3, 50)), "0.5x: playhead 17 shows source 3");
    assert_eq!((c.key_at(3), c.opacity_at(16)), (16, c.opacity_at(17)), "0.5x: the first tick that shows source 3");

    let tl = striaopacityratefold_b(0x1_0000, true);
    let c = tl.tracks[0].clips[0];
    for t in c.at..c.end() {
        assert_eq!(c.key_tick(t), 19 - t, "reversed 1x: tick {t}");
    }
    let c = tl.set_opacity_key(&[(0, 0)], 12, None).unwrap().tracks[0].clips[0];
    assert!(c.opacity_keys.iter().any(|p| p == (7, 70)), "reversed 1x: playhead 12 shows source 7 at 70 %");
    assert_eq!((c.key_at(7), c.opacity_at(12)), (12, 70), "reversed 1x");

    let tl = striaopacityratefold_b(0x2_0000, true);
    let c = tl.tracks[0].clips[0];
    assert_eq!((c.key_at(4), c.src_at(13), c.src_at(12)), (13, 3, 5), "reversed 2x: the first tick at or below source 4");

    for (rate, rev) in [(0x2_0000, false), (0x8000, false), (0x1_0000, true), (0x2_0000, true), (0x4_0000, false)] {
        let c = striaopacityratefold_b(rate, rev).tracks[0].clips[0];
        for t in c.at..c.end() {
            let back = c.key_at(c.key_tick(t));
            assert!(back <= t && c.key_tick(back) == c.key_tick(t), "rate {rate:#x} rev {rev}: tick {t} -> {back}");
        }
    }
    println!("striaopacityratefold: key_tick / key_at follow the rate and the direction (hand-worked numbers)");
}

/// At 1x forward the pair stays the identity shift (V1's B[20,30)@10, SR9175's own numbers; written, not run).
#[test]
fn striaopacityratefold_one_x_unchanged() {
    let (tl, _, _) = base();
    let c = tl.tracks[0].clips[1];
    for t in c.at..c.end() {
        assert_eq!((c.key_tick(t), c.key_at(c.src_in + (t - c.at))), (c.src_in + (t - c.at), t), "tick {t}");
    }
}
// ---- STRIAGAINENVRATE (LEDGER SR10009): the `env` words at the source tick played (named tail block) ----

/// Hand-worked: an audio clip on source 1's 0..10 at tick 10. At 2x, `env -6` at playhead 13 stores the point on source 6
/// (the tick plays 6); reversed 1x, at playhead 12 on source 7. `key_at` of each point is the playhead (written, not run).
#[test]
fn striagainenvrate_env_word_at_the_source_tick_played() {
    use timeline_core::editor::EditorState;
    for (rate, rev, ph, s) in [(0x2_0000u32, false, 13i64, 6i64), (0x1_0000, true, 12, 7)] {
        let (mut tl, _, b) = base();
        tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 10).at_rate(rate).reversed(rev)];
        tl.validate().unwrap();
        let mut st = EditorState::new(tl);
        st.select(1, 0).unwrap();
        st.seek(ph);
        assert_eq!(st.verb("env -6"), Some(Ok(())), "rate {rate:#x} reversed {rev}");
        let c = st.selected().unwrap();
        assert_eq!((c.gain_env.points(), st.undo_depth()), (&[(s, -600)][..], 1), "rate {rate:#x} reversed {rev}");
        assert_eq!(c.key_at(s), ph, "the point sits under the playhead");
    }
}
// ---- STRIAXKEYSRATE (LEDGER SR10018): the placement points' clock at the clip's rate and direction (named tail block) ----

/// B = source 1's 0..20 at tick 10 with placement points (0, the whole frame) and (10, `Xform::PIP`), at `rate_q16`,
/// reversed when `rev`, on V1 alone.
fn striaxkeysrate_b(rate_q16: u32, rev: bool) -> Timeline {
    use timeline_core::{XKeys, Xform};
    let (mut tl, _, b) = base();
    let mut c = Clip::new(b, 0, 20, 10).at_rate(rate_q16).reversed(rev);
    c.xkeys = XKeys::NONE.with(0, Xform::NONE).unwrap().with(10, Xform::PIP).unwrap();
    tl.tracks[0].clips = vec![c];
    tl.validate().unwrap();
    tl
}

/// 2x: tick 15 shows source 10, so the picture sits on the source-10 point; the source-10 mark paints at 15 (before:
/// drawn halfway, x 362 y 362 scale 625, and the mark at 20, past the clip). Hand-worked; written, not run.
#[test]
fn striaxkeysrate_rated_shows_and_marks() {
    use timeline_core::Xform;
    let tl = striaxkeysrate_b(0x2_0000, false);
    let c = tl.tracks[0].clips[0];
    assert_eq!((c.at, c.end()), (10, 20), "2x: ten ticks");
    assert_eq!(c.xform_at(15), Xform::PIP, "2x: tick 15 shows source 10");
    assert_eq!(c.xform_at(12), Xform { x: 290, y: 290, s: 700 }, "2x: tick 12 shows source 4");
    assert_eq!(c.xform_at(19), Xform::PIP, "2x: the last tick shows source 18, past the last point");
    assert_eq!(c.point_ticks().collect::<Vec<_>>(), vec![10, 15], "2x: both points marked");
    assert_eq!(tl.xform_at(0, 15), Xform::PIP, "the one lookup the render and the Player read");
    println!("striaxkeysrate: 2x placement on the frame shown (hand-worked)");
}

/// Reversed 1x: tick 10 shows source 19 (held at PIP) and tick 29 shows source 0 (the whole frame); the marks paint at
/// 29 and 19, descending (before: the move ran against the footage, marks at 10 and 20). Hand-worked; written, not run.
#[test]
fn striaxkeysrate_reversed_shows_and_marks() {
    use timeline_core::Xform;
    let tl = striaxkeysrate_b(0x1_0000, true);
    let c = tl.tracks[0].clips[0];
    assert_eq!((c.at, c.end()), (10, 30));
    assert_eq!((c.xform_at(10), c.xform_at(29)), (Xform::PIP, Xform::NONE), "reversed: the move follows the footage");
    assert_eq!(c.point_ticks().collect::<Vec<_>>(), vec![29, 19], "reversed: the points' order, descending ticks");
    assert_eq!(c.xform_at(19), Xform::PIP, "reversed: tick 19 shows source 10");
    println!("striaxkeysrate: reversed placement on the frame shown (hand-worked)");
}

/// The `pip` words set, remove and seek through the same pair: a point set at the playhead is stored on the source tick
/// shown there and marks under the playhead. Hand-worked; written, not run.
#[test]
fn striaxkeysrate_words() {
    use timeline_core::editor::EditorState;
    use timeline_core::Xform;
    let mut st = EditorState::new(striaxkeysrate_b(0x2_0000, false));
    st.select(0, 0).unwrap();
    st.seek(13);
    assert_eq!(st.verb("pip key"), Some(Ok(())));
    let c = st.selected().unwrap();
    assert_eq!(c.xkeys.get(6), Some(Xform { x: 435, y: 435, s: 550 }), "2x: playhead 13 shows source 6");
    assert_eq!(c.key_at(6), 13, "2x: the mark under the playhead");
    assert_eq!(st.verb("pip unkey"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.xkeys.len(), c.xkeys.get(6))), Some((2, None)), "2x: unkey removes the shown point");
    st.seek(10);
    assert_eq!(st.verb("pip next"), Some(Ok(())));
    assert_eq!(st.playhead, 15, "2x: the source-10 point's tick");

    let mut st = EditorState::new(striaxkeysrate_b(0x1_0000, true));
    st.select(0, 0).unwrap();
    st.seek(12);
    assert_eq!(st.verb("pip key"), Some(Ok(())));
    assert_eq!(st.selected().and_then(|c| c.xkeys.get(17)), Some(Xform::PIP), "reversed: playhead 12 shows source 17");
    st.seek(29);
    assert_eq!(st.verb("pip prev"), Some(Ok(())));
    assert_eq!(st.playhead, 19, "reversed: the source-10 point's tick");
    println!("striaxkeysrate: pip key / unkey / next / prev on the shown source tick (hand-worked)");
}

/// At 1x forward the placement lookup and the point ticks are the old identity shift (V1's B[20,30)@10, SR9069's
/// points 22, 27, 35; written, not run).
#[test]
fn striaxkeysrate_one_x_unchanged() {
    use timeline_core::{XKeys, Xform};
    let (tl, _, _) = base();
    let k = XKeys::NONE.with(22, Xform::PIP).unwrap().with(27, Xform::NONE).unwrap().with(35, Xform::PIP).unwrap();
    let c = tl.set_xkeys(0, 1, k).unwrap().tracks[0].clips[1];
    for s in [22, 27, 35] {
        assert_eq!(c.point_tick(s), c.at + (s - c.src_in), "source {s}");
    }
    for t in c.at..c.end() {
        assert_eq!(c.xform_at(t), k.at(c.src_tick(t)).unwrap(), "tick {t}");
    }
    assert_eq!(c.point_ticks().collect::<Vec<_>>(), vec![12, 17]);
}

// ---- STRIATOPTAILREVERSE (LEDGER SR10010): top / tail / extend move the timeline edge they name on a reversed clip (named tail block) ----

/// The STRIATOPTAIL fixture with clip `idx` of V1 reversed (and played at `rate_q16`).
fn striatoptailreverse_state(idx: usize, rate_q16: u32) -> timeline_core::editor::EditorState {
    let mut st = striatoptail_state(false);
    let c = st.timeline.tracks[0].clips[idx];
    st.timeline.tracks[0].clips[idx] = c.at_rate(rate_q16).reversed(true);
    timeline_core::editor::EditorState::new(st.timeline)
}

/// Reversed B[0,10)@10 selected, playhead 13 (shows 6): `top` keeps the part AFTER the playhead (`trim_out` at 7: B[0,7)@13,
/// still 6 at 13), `tail` the part before (`trim_in` at 7: B[7,10)@10), the ripples close the gap; one undo step each.
#[test]
fn striatoptailreverse_top_tail() {
    let tl0 = striatoptailreverse_state(1, 0x1_0000).timeline;
    assert_eq!(tl0.tracks[0].clips[1].src_at(13), 6);
    let want = [
        ("top", tl0.trim_out(0, 1, 7).unwrap()),
        ("tail", tl0.trim_in(0, 1, 7).unwrap()),
        ("top-ripple", tl0.ripple_trim_out(0, 1, 7).unwrap()),
        ("tail-ripple", tl0.ripple_trim_in(0, 1, 7).unwrap()),
    ];
    for (w, tl) in want {
        let mut st = striatoptailreverse_state(1, 0x1_0000);
        st.select(0, 1).unwrap();
        st.seek(13);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, tl, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, 13, Some((0, 1))), "{w}");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "{w}: one undo step");
    }
    let c = |w: &str, i: usize| {
        let mut st = striatoptailreverse_state(1, 0x1_0000);
        st.select(0, 1).unwrap();
        st.seek(13);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        st.timeline.tracks[0].clips[i]
    };
    assert_eq!((c("top", 1).src_in, c("top", 1).src_out, c("top", 1).at, c("top", 1).src_at(13)), (0, 7, 13, 6));
    assert_eq!((c("tail", 1).src_in, c("tail", 1).src_out, c("tail", 1).at, c("tail", 1).end()), (7, 10, 10, 13));
    assert_eq!((c("top-ripple", 1).at, c("top-ripple", 1).src_at(10), c("top-ripple", 2).at), (10, 6, 22));
    assert_eq!((c("tail-ripple", 1).end(), c("tail-ripple", 2).at), (13, 18));
    println!("striatoptailreverse: reversed B at 13 -> top B[0,7)@13, tail B[7,10)@10, top-ripple A2@22, tail-ripple A2@18");
}

/// Reversed A[23,33)@25 selected: `extend-in` at 22 is `trim_out` at 36 (A[23,36)@22, 35 at 22; before: refused), and
/// `extend-out` at 40 is `trim_in` at 18 (A[18,33)@25, 18 at 39, the old ticks keep their frames). A clip on a further
/// track runs to 60 so the playhead can stand at 40 (SR10225: `seek` stops at the timeline's end).
#[test]
fn striatoptailreverse_extend() {
    let tl0 = striaextend_reach(striatoptailreverse_state(2, 0x1_0000), 60).timeline;
    for (w, ph, want) in [("extend-in", 22, tl0.trim_out(0, 2, 36).unwrap()), ("extend-out", 40, tl0.trim_in(0, 2, 18).unwrap())] {
        let mut st = striaextend_reach(striatoptailreverse_state(2, 0x1_0000), 60);
        st.select(0, 2).unwrap();
        st.seek(ph);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, ph, Some((0, 2))), "{w}");
    }
    let a = tl0.trim_out(0, 2, 36).unwrap().tracks[0].clips[2];
    assert_eq!((a.at, a.end(), a.src_at(22), a.src_at(25)), (22, 35, 35, 32));
    let b = tl0.trim_in(0, 2, 18).unwrap().tracks[0].clips[2];
    assert_eq!((b.at, b.end(), b.src_at(34), b.src_at(39)), (25, 40, 23, 18));
    println!("striatoptailreverse: reversed A2 -> extend-in at 22 A[23,36)@22, extend-out at 40 A[18,33)@25");
}

/// Reversed B at 2x (B[0,10)@10 spans 10..15), playhead 12 (shows 5): `top` is `trim_out` at 6 (starts at 12, still 5 there),
/// `tail` is `trim_in` at 6 (10..12, 11 still shows 7).
#[test]
fn striatoptailreverse_rated() {
    let tl0 = striatoptailreverse_state(1, 0x2_0000).timeline;
    assert_eq!((tl0.tracks[0].clips[1].end(), tl0.tracks[0].clips[1].src_at(12)), (15, 5));
    for (w, want) in [("top", tl0.trim_out(0, 1, 6).unwrap()), ("tail", tl0.trim_in(0, 1, 6).unwrap())] {
        let mut st = striatoptailreverse_state(1, 0x2_0000);
        st.select(0, 1).unwrap();
        st.seek(12);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
    }
    let top = tl0.trim_out(0, 1, 6).unwrap().tracks[0].clips[1];
    assert_eq!((top.at, top.end(), top.src_at(12)), (12, 15, 5));
    let tail = tl0.trim_in(0, 1, 6).unwrap().tracks[0].clips[1];
    assert_eq!((tail.at, tail.end(), tail.src_at(11)), (10, 12, 7));
    println!("striatoptailreverse: reversed 2x B at 12 -> top B[0,6)@12, tail B[6,10)@10");
}

// STRIACOMMITRESULT round eleven (LEDGER SR9837): a locked test for each of the 17 words rounds nine and ten gave the `?`
// with no test yet, the ones whose value can change a locked track. Each: unlocked, the word edits (one more undo step,
// the timeline differs); locked, the word returns the refusal, the timeline and undo depth are as before, and the session
// state (selection, set, transition pick, playhead, settled-edit count) is as before.

/// The session state a word may change after its commit: selection, set, transition pick, playhead, `edits`.
fn striacommitresult_session(st: &timeline_core::editor::EditorState) -> (Option<(usize, usize)>, Vec<(usize, usize)>, Option<(usize, usize)>, i64, u64) {
    (st.selection, st.set.clone(), st.transition, st.playhead, st.edits())
}

/// `word` after `prep` on `tl`: unlocked it edits; with track `lock` locked it returns `Locked` and nothing moves.
fn striacommitresult_locked(tl: &Timeline, lock: usize, word: &str, prep: &dyn Fn(&mut timeline_core::editor::EditorState)) {
    use timeline_core::editor::EditorState;
    let mut open = EditorState::new(tl.clone());
    prep(&mut open);
    let (before, depth) = (open.timeline.clone(), open.undo_depth());
    assert_eq!(open.verb(word), Some(Ok(())), "{word} unlocked: the word edits");
    assert_ne!(open.timeline, before, "{word} unlocked: the timeline changed");
    assert_eq!(open.undo_depth(), depth + 1, "{word} unlocked: one step");
    let locked = tl.set_track_lock(lock, true).unwrap();
    let mut st = EditorState::new(locked);
    prep(&mut st);
    let (before, depth, kept) = (st.timeline.clone(), st.undo_depth(), striacommitresult_session(&st));
    assert_eq!(st.verb(word), Some(Err(EditError::Locked)), "{word} locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&before, depth), "{word} refused: nothing moved");
    assert_eq!(striacommitresult_session(&st), kept, "{word} refused: the session state kept");
}

/// `trim-marks` with marks 5..15 and A selected trims A to 5..10 (trim_to_marks).
#[test]
fn striacommitresult_trimmarks_locked_refuses() {
    let (tl, _, _) = base();
    let tl = tl.set_marks((Some(5), Some(15))).unwrap();
    striacommitresult_locked(&tl, 0, "trim-marks", &|st| st.select(0, 0).unwrap());
}

/// `replace` with A selected and B loaded in the source monitor makes A show B (replace_clip).
#[test]
fn striacommitresult_replace_locked_refuses() {
    let (tl, _, _) = base();
    striacommitresult_locked(&tl, 0, "replace", &|st| {
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
    });
}

/// `replace all` with A selected and B loaded (replace_linked).
#[test]
fn striacommitresult_replaceall_locked_refuses() {
    let (tl, _, _) = base();
    striacommitresult_locked(&tl, 0, "replace all", &|st| {
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("source B"), Some(Ok(())));
    });
}

/// `gap-close` with the playhead at 12 closes V1's gap 10..15 (gap_close).
#[test]
fn striacommitresult_gapclose_locked_refuses() {
    striacommitresult_locked(&striacommitresult_gap(), 0, "gap-close", &|st| st.seek(12));
}

/// `gap-close-all` closes every gap on V1 (gap_close_all).
#[test]
fn striacommitresult_gapcloseall_locked_refuses() {
    striacommitresult_locked(&striacommitresult_gap(), 0, "gap-close-all", &|_| ());
}

/// `gap-close-sync` closes the span 10..15, empty on every track (gap_close_sync).
#[test]
fn striacommitresult_gapclosesync_locked_refuses() {
    striacommitresult_locked(&striacommitresult_gap(), 0, "gap-close-sync", &|_| ());
}

/// `fill-gap` with A selected grows A's out edge over the gap 10..15 (fill_set).
#[test]
fn striacommitresult_fillgap_locked_refuses() {
    striacommitresult_locked(&striacommitresult_gap(), 0, "fill-gap", &|st| st.select(0, 0).unwrap());
}

/// `transition-none` with A and B selected and the transition at 10 picked removes it and drops the pick
/// (transition_none); refused, the pick is kept.
#[test]
fn striacommitresult_transitionnone_locked_keeps_the_pick() {
    let (tl, _, _) = base();
    let tl = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    striacommitresult_locked(&tl, 0, "transition-none", &|st| {
        st.select_transition(0, 0).unwrap();
        st.select(0, 0).unwrap();
        st.select_add(0, 1).unwrap();
        assert_eq!(st.transition, Some((0, 0)));
    });
}

/// `clip-name Intro` with A selected names A (set_name).
#[test]
fn striacommitresult_clipname_locked_refuses() {
    let (tl, _, _) = base();
    striacommitresult_locked(&tl, 0, "clip-name Intro", &|st| st.select(0, 0).unwrap());
}

/// `snapshot-restore s` after `gap-close` puts B back at 15 (snapshot_restore). The lock is laid after the snapshot and
/// the gap close, through `track-lock`, so the kept version differs from the locked track's clips.
#[test]
fn striacommitresult_snapshotrestore_locked_refuses() {
    use timeline_core::editor::EditorState;
    let prep = |lock: bool| {
        let mut st = EditorState::new(striacommitresult_gap());
        st.snapshot("s").unwrap();
        st.seek(12);
        assert_eq!(st.verb("gap-close"), Some(Ok(())));
        if lock {
            st.select(0, 0).unwrap();
            assert_eq!(st.verb("track-lock"), Some(Ok(())));
            assert!(st.timeline.tracks[0].locked);
        }
        st
    };
    let mut open = prep(false);
    let (before, depth) = (open.timeline.clone(), open.undo_depth());
    assert_eq!(open.verb("snapshot-restore s"), Some(Ok(())), "unlocked: the word edits");
    assert_ne!(open.timeline, before, "unlocked: the timeline changed");
    assert_eq!(open.undo_depth(), depth + 1, "unlocked: one step");
    let mut st = prep(true);
    let (before, depth, kept) = (st.timeline.clone(), st.undo_depth(), striacommitresult_session(&st));
    assert_eq!(st.verb("snapshot-restore s"), Some(Err(EditError::Locked)), "locked: the refusal is returned");
    assert_eq!((&st.timeline, st.undo_depth()), (&before, depth), "refused: nothing moved");
    assert_eq!(striacommitresult_session(&st), kept, "refused: the session state kept");
}

/// A bare `heal` with nothing selected and A[0,10)@0 A[10,20)@10 (a through edit) joins them (heal_all); refused, no
/// settled edit is counted (heal_all's own `settle` after the commit).
#[test]
fn striacommitresult_healall_locked_keeps_the_count() {
    let (mut tl, a, _) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl.validate().unwrap();
    striacommitresult_locked(&tl, 0, "heal", &|st| assert_eq!(st.selection, None));
}

/// `duration 4` with A selected makes A four ticks long (set_duration).
#[test]
fn striacommitresult_duration_locked_refuses() {
    let (tl, _, _) = base();
    striacommitresult_locked(&tl, 0, "duration 4", &|st| st.select(0, 0).unwrap());
}

/// `match-attrs gain` with A (-6 dB) the primary and B in the set copies the gain onto B (match_attrs).
#[test]
fn striacommitresult_matchattrs_locked_refuses() {
    let (tl, _, _) = base();
    let tl = tl.set_gain(0, 0, -600).unwrap();
    striacommitresult_locked(&tl, 0, "match-attrs gain", &|st| {
        st.select(0, 1).unwrap();
        st.select_add(0, 0).unwrap();
    });
}

/// `duration-` with A selected makes A one tick shorter (step_duration).
#[test]
fn striacommitresult_durationstep_locked_refuses() {
    let (tl, _, _) = base();
    striacommitresult_locked(&tl, 0, "duration-", &|st| st.select(0, 0).unwrap());
}

/// `align-start` with A (V1, at 0) the primary and the A1 clip at 30 in the set moves the A1 clip to 0 (align_land); with
/// A1 locked, refused, the set keeps the A1 clip (align_land's re-find on an unchanged A1 would drop it).
#[test]
fn striacommitresult_alignstart_locked_keeps_the_set() {
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 5, 30)];
    tl.validate().unwrap();
    striacommitresult_locked(&tl, 1, "align-start", &|st| {
        st.select(1, 0).unwrap();
        st.select_add(0, 0).unwrap();
        assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (1, 0)]));
    });
}

/// `reset-attrs` with A (-6 dB) selected puts A back to unity gain (reset_attrs).
#[test]
fn striacommitresult_resetattrs_locked_refuses() {
    let (tl, _, _) = base();
    let tl = tl.set_gain(0, 0, -600).unwrap();
    striacommitresult_locked(&tl, 0, "reset-attrs", &|st| st.select(0, 0).unwrap());
}

/// `attrs-paste` with A's -6 dB copied and B selected writes it onto B (attrs_paste).
#[test]
fn striacommitresult_attrspaste_locked_refuses() {
    let (tl, _, _) = base();
    let tl = tl.set_gain(0, 0, -600).unwrap();
    striacommitresult_locked(&tl, 0, "attrs-paste", &|st| {
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("attrs-copy"), Some(Ok(())));
        st.select(0, 1).unwrap();
    });
}

// ---- STRIAGAPSKEEPALL (LEDGER SR9829): `keep` on the all-tracks close and the sync close (named tail block) ----

/// SR909's black base with A1 A[0,10)@0 | B[0,5)@12: `close_gaps_keep_all` keeps V1's faded 10..20 gap open (V1 is
/// `close_gaps_keep(0)`'s V1) and closes A1's plain 10..12 gap; one gap is left. With keep off on this faded fixture the
/// moved body is still SR929's chain of `close_gaps`, so a slip in the move fails here.
#[test]
fn striagapskeepall_keep_all_keeps_a_faded_gap_open() {
    let mut k = striagapsblack_base();
    let (a, b) = (k.tracks[1].clips[0].src, k.tracks[0].clips[1].src);
    k.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 0, 5, 12)];
    assert_eq!(k.validate(), Ok(()));
    let c = k.close_gaps_keep_all().unwrap();
    assert_eq!(c.tracks[0], k.close_gaps_keep(0).unwrap().tracks[0]);
    let ats: Vec<i64> = c.tracks[1].clips.iter().map(|x| x.at).collect();
    assert_eq!(ats, vec![0, 10]);
    assert_eq!((c.gap_count_all(), c.validate()), (1, Ok(())));
    assert_eq!(c.close_gaps_keep_all().unwrap(), c);
    assert_eq!(k.close_gaps_all().unwrap(), k.close_gaps(0).unwrap().close_gaps(1).unwrap(), "keep off: SR929's chain");
    let (tl, _, _) = striagapclose_base();
    assert_eq!(tl.close_gaps_keep_all().unwrap(), tl.close_gaps_all().unwrap(), "no fade: the plain close");
    println!("striagapskeepall: keep all V1 {:?} A1 {ats:?}", c.tracks[0].clips.iter().map(|x| x.at).collect::<Vec<_>>());
}

/// SR909's black base: the sync gaps are 10..20 (V1 abuts both sides and carries its to-black and from-black) and 40..45
/// (no fade). `close_gaps_keep_sync` leaves 10..20 open with both fades and closes 40..45: here that is V1's keep close
/// (A1's one clip sits before both). With keep off on this faded fixture the moved loop is still V1's own close.
#[test]
fn striagapskeepall_keep_sync_keeps_a_faded_sync_gap_open() {
    let k = striagapsblack_base();
    assert_eq!(k.sync_gaps(), vec![(10, 20), (40, 45)]);
    let c = k.close_gaps_keep_sync().unwrap();
    assert_eq!(c, k.close_gaps_keep(0).unwrap());
    assert_eq!(c.sync_gaps(), vec![(10, 20)]);
    let xs: Vec<(i64, bool, bool)> = c.tracks[0].transitions.iter().map(|x| (x.at, x.from_black, x.to_black)).collect();
    assert_eq!(xs, vec![(10, false, true), (20, true, false), (30, false, false), (50, false, true)]);
    assert_eq!(c.close_gaps_keep_sync().unwrap(), c);
    assert_eq!(k.close_gaps_sync().unwrap(), k.close_gaps(0).unwrap(), "keep off: SR969's loop");
    println!("striagapskeepall: keep sync V1 {:?}", c.tracks[0].clips.iter().map(|x| x.at).collect::<Vec<_>>());
}

/// SR969's differing layouts (a from-black at 25 on V1, sync gaps 0..5 leading and 18..25): the leading span always closes
/// under keep, and 18..25 closes too (V1 does not abut its start), so the keep sync close is the plain sync close.
#[test]
fn striagapskeepall_keep_sync_closes_the_leading_gap() {
    let mut k = Timeline::new(25);
    let (a, b) = (k.add_source("A", 100), k.add_source("B", 60));
    k.add_track(Kind::Video);
    k.add_track(Kind::Audio);
    k.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(b, 20, 30, 25)];
    k.tracks[1].clips = vec![Clip::new(a, 0, 10, 8), Clip::new(b, 20, 30, 30)];
    let k = k.add_transition_from_black(0, 25, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(k.sync_gaps(), vec![(0, 5), (18, 25)]);
    let c = k.close_gaps_keep_sync().unwrap();
    assert_eq!(c, k.close_gaps_sync().unwrap());
    assert_eq!((c.tracks[0].clips[0].at, c.sync_gaps()), (0, Vec::<(i64, i64)>::new()));
}

/// Both words through THE verb dispatch: no selection needed, one commit each, a second is an equal value (nothing), undo
/// restores; a trailing word or another keep form is not these words.
#[test]
fn striagapskeepall_editor_one_undo_step() {
    use timeline_core::editor::EditorState;
    let k = striagapsblack_base();
    let mut st = EditorState::new(k.clone());
    assert_eq!(st.verb("close-gaps keep sync"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.close_gaps_keep_sync().unwrap(), 1));
    assert_eq!(st.verb("close-gaps keep all"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "nothing left to close: no commit");
    assert!(st.undo());
    assert_eq!(st.timeline, k);
    assert_eq!(st.verb("close-gaps keep all"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (k.close_gaps_keep_all().unwrap(), 1));
    assert_eq!(st.verb("close-gaps keep all x"), None);
    assert_eq!(st.verb("close-gaps keep none"), None);
}

// ---- STRIAGAPTRACKSLINK (LEDGER SR9813): gap-close-tracks refuses to part a linked clip (named tail block) ----

/// V1: X [0,40) group 0 and L at 60 group 1; A1: L' at 60 group 1. V1 closes 20, A1 closes 60.
fn striagaptrackslink_tl() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 40, 0), Clip { group: 1, ..Clip::new(a, 40, 80, 60) }];
    tl.tracks[1].clips = vec![Clip { group: 1, ..Clip::new(a, 40, 80, 60) }];
    tl.validate().unwrap();
    tl
}

/// The linked pair would part by 40 ticks: the whole act is refused by name (`LinkSplit`), A1 clip 0 named first, the
/// input untouched; two mates on ONE track with a gap between them refuse the same way.
#[test]
fn striagaptrackslink_refused() {
    let tl = striagaptrackslink_tl();
    let before = tl.clone();
    assert_eq!(tl.close_gaps_tracks(), Err(EditError::LinkSplit));
    assert_eq!(format!("{}", EditError::LinkSplit), "a linked clip would come apart: the tracks close by different amounts");
    assert_eq!(tl.close_gaps_tracks_split(), Some((1, 0)));
    assert_eq!(tl, before, "pure");
    let mut one = striagaptrackslink_tl();
    one.tracks[1].clips.clear();
    one.tracks[0].clips[0].group = 1;
    one.tracks[0].clips[0].at = 10;
    one.validate().unwrap();
    assert_eq!((one.close_gaps_tracks(), one.close_gaps_tracks_split()), (Err(EditError::LinkSplit), Some((0, 1))), "same-track mates closing by 10 and 20");
    println!("striagaptrackslink: linked pair parted -> LinkSplit at A1 clip 0; same-track mates -> LinkSplit");
}

/// A linked pair whose tracks close by the same amount closes: both mates at 10, no split.
#[test]
fn striagaptrackslink_same_delta() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip { group: 1, ..Clip::new(a, 40, 80, 30) }];
    }
    tl.validate().unwrap();
    assert_eq!(tl.close_gaps_tracks_split(), None);
    let closed = tl.close_gaps_tracks().unwrap();
    assert_eq!((closed.tracks[0].clips[1].at, closed.tracks[1].clips[1].at), (10, 10));
    assert_eq!(tl.link_split(&closed), None);
    println!("striagaptrackslink: equal closes keep the pair: both at 10");
}

/// SR9351's own fixture (group 0 everywhere) closes exactly as before: no split.
#[test]
fn striagaptrackslink_unlinked_unchanged() {
    let (tl, a, b, c) = striagapwords_tl();
    let mut tl = tl;
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    tl.validate().unwrap();
    assert_eq!(tl.close_gaps_tracks_split(), None);
    let closed = tl.close_gaps_tracks().unwrap();
    for t in 0..2 {
        assert_eq!(closed.tracks[t].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)], "track {t}");
    }
    assert_eq!(tl.link_split(&closed), None);
    println!("striagaptrackslink: unlinked close unchanged");
}

/// Through `EditorState::verb`: the refusal commits nothing.
#[test]
fn striagaptrackslink_verb() {
    use timeline_core::editor::EditorState;
    let tl = striagaptrackslink_tl();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("gap-close-tracks"), Some(Err(EditError::LinkSplit)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    println!("striagaptrackslink: gap-close-tracks refused, no undo step");
}

// ---- STRIASNAPSHOTEDL (LEDGER SR9918): kept versions installed from a document (named tail block) ----

/// `keep_snapshots` installs read versions through the parent's keep rule: re-keyed by reel onto the live timeline (a reel
/// the live timeline lacks takes a fresh id above both), no undo step, the live timeline unchanged, the name rule refusing
/// by name (the versions before it kept), the bound dropping the oldest. `snapshots_kept` reads them back. Written, not run.
#[test]
fn striasnapshotedl_install_and_rekey() {
    use timeline_core::editor::{EditorState, SNAPSHOT_MAX};
    let (tl, a, b) = base();
    let mut st = EditorState::new(tl.clone());
    let mut w = Timeline::new(25);
    let wb = w.add_source("B", 60);
    let wa = w.add_source("A", 100);
    let wc = w.add_source("C", 40);
    w.add_track(Kind::Video);
    w.tracks[0].clips = vec![Clip::new(wb, 20, 30, 0), Clip::new(wa, 0, 10, 10), Clip::new(wc, 0, 5, 20)];
    w.validate().unwrap();
    assert_eq!((wb, wa, wc), (SourceId(0), SourceId(1), SourceId(2)));
    assert_eq!(st.keep_snapshots(vec![("w".to_string(), w)]), Ok(()));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "no commit, the live timeline unchanged");
    let kept = &st.snapshots_kept()[0];
    assert_eq!(kept.0, "w");
    let ids: Vec<(&str, SourceId)> = kept.1.sources.iter().map(|s| (s.reel.as_str(), s.id)).collect();
    assert_eq!(ids, vec![("B", b), ("A", a), ("C", SourceId(3))], "by reel; C fresh above both");
    let srcs: Vec<SourceId> = kept.1.tracks[0].clips.iter().map(|c| c.src).collect();
    assert_eq!(srcs, vec![b, a, SourceId(3)], "every clip follows its reel");
    assert_eq!(st.keep_snapshots(vec![("ok".to_string(), tl.clone()), ("a:b".to_string(), tl.clone())]), Err(EditError::SnapshotName));
    assert_eq!(st.snapshot_names(), vec!["w", "ok"], "the version before the refusal stays kept");
    let many: Vec<(String, Timeline)> = (0..SNAPSHOT_MAX + 1).map(|i| (format!("n{i}"), tl.clone())).collect();
    assert_eq!(st.keep_snapshots(many), Ok(()));
    let names = st.snapshot_names();
    assert_eq!((names.len(), names[0], names[SNAPSHOT_MAX - 1]), (SNAPSHOT_MAX, "n1", "n16"), "the oldest dropped");
    assert_eq!(st.undo_depth(), 0);
    println!("striasnapshotedl: B,A,C -> ids by reel, C fresh 3; a:b refused by name; 17 -> 16 kept");
}

// ---- STRIAEXPORTPRESETUSER (LEDGER SR9891): the operator's preset rows through THE lookup (named tail block) ----
// Written, not run (code-only arc).

/// A listed line pastes back as a row: each built-in's `words()` under a new name parses to the same knobs.
#[test]
fn striaexportpresetuser_words_round_trip() {
    use timeline_core::export_presets::{PRESETS, parse_user_presets};
    for p in &PRESETS {
        let line: &'static str = Box::leak(p.words().replacen(p.name, "mine", 1).into_boxed_str());
        let rows = parse_user_presets(line, &PRESETS).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(rows.len(), 1, "{line}");
        assert_eq!(rows[0], timeline_core::export_presets::ExportPreset { name: "mine", ..*p }, "{line}");
        assert_eq!(rows[0].words(), line);
    }
    let rows = parse_user_presets("tiny: h264 + aac:48 crf=40 scale=1/4;\n  ; lossless: png + wav\n", &PRESETS).unwrap();
    assert_eq!(rows.iter().map(|p| p.words()).collect::<Vec<_>>(), ["tiny: h264 + aac:48 crf=40 scale=1/4", "lossless: png + wav"]);
    assert_eq!((rows[0].qp, rows[0].scale, rows[1].scale), (PRESETS[0].qp, 4, 1));
    assert_eq!(parse_user_presets("", &PRESETS), Ok(Vec::new()));
    assert_eq!(parse_user_presets(" ;\n", &PRESETS), Ok(Vec::new()));
}

/// Every refusal names its row and the form, one const each.
#[test]
fn striaexportpresetuser_refusals_by_name() {
    use timeline_core::export_presets::*;
    let refused = |text: &'static str, row: &str, why: &str| {
        assert_eq!(parse_user_presets(text, &PRESETS), Err(user_preset_refusal(row, why)), "{text}");
    };
    refused("tiny h264 + aac", "tiny h264 + aac", USER_PRESET_NO_NAME);
    refused(": h264 + aac", ": h264 + aac", USER_PRESET_NO_NAME);
    refused("my,tiny: h264 + aac", "my,tiny: h264 + aac", USER_PRESET_BAD_NAME);
    refused("none: h264 + aac", "none: h264 + aac", USER_PRESET_NONE);
    refused("web: h264 + aac", "web: h264 + aac", USER_PRESET_BUILTIN);
    refused("a: png + wav; a: h264 + aac", "a: h264 + aac", USER_PRESET_TWICE);
    refused("a: h264 aac", "a: h264 aac", USER_PRESET_NO_PLUS);
    refused("a: h264 +", "a: h264 +", USER_PRESET_NO_PLUS);
    refused("a: h264 + aac qp=20", "a: h264 + aac qp=20", USER_PRESET_KNOB);
    refused("a: h264 + aac crf", "a: h264 + aac crf", USER_PRESET_KNOB);
    refused("a: h264 + aac crf=20 crf=21", "a: h264 + aac crf=20 crf=21", USER_PRESET_KNOB_TWICE);
    refused("a: h264 + aac aq=-1", "a: h264 + aac aq=-1", USER_PRESET_VALUE);
    refused("a: h264 + aac scenecut=256", "a: h264 + aac scenecut=256", USER_PRESET_VALUE);
    refused("a: h264 + aac crf=52", "a: h264 + aac crf=52", USER_PRESET_CRF);
    refused("a: h264 + aac scale=2", "a: h264 + aac scale=2", USER_PRESET_SCALE);
    refused("a: h264 + aac scale=1/0", "a: h264 + aac scale=1/0", USER_PRESET_SCALE);
    assert!(user_preset_refusal("r", USER_PRESET_CRF).starts_with("export presets: row `r` has a crf above 51 (form <name>: "));
}

/// THE lookup takes its table; the built-in readers are it over `PRESETS`, unchanged.
#[test]
fn striaexportpresetuser_lookup_in_table() {
    use timeline_core::export_presets::{PRESETS, parse_user_presets, preset_in, preset_named, preset_words, preset_words_in};
    assert_eq!(preset_words(), "web|archive|proxy");
    assert_eq!(preset_words_in(&PRESETS), preset_words());
    for p in &PRESETS {
        assert_eq!(preset_in(&PRESETS, p.name), preset_named(p.name));
    }
    let rows = parse_user_presets("tiny: h264 + aac:48 crf=40 scale=1/4", &PRESETS).unwrap();
    let table: &'static [timeline_core::export_presets::ExportPreset] = Vec::leak(PRESETS.iter().copied().chain(rows).collect());
    assert_eq!(preset_words_in(table), "web|archive|proxy|tiny");
    assert_eq!(preset_in(table, "tiny").map(|p| (p.crf, p.scale)), Some((Some(40), 4)));
    assert_eq!(preset_in(table, "web"), preset_named("web"));
    assert_eq!(preset_named("tiny"), None, "the built-in lookup never sees an operator row");
}

// ---- STRIAAACRATEPLUS (LEDGER SR9876): the AAC rate text, digits only (named tail block) ----

/// Rule: `aac_kbps_word` takes 1 to 10 digits above 0 that fit a u32 (leading zeros taken) and nothing else; a preset's
/// `aac_kbps` reads it, so a signed rate there is None while the table's own rates are unchanged.
#[test]
fn striaaacrateplus_kbps_word_digits_only() {
    use timeline_core::aac_kbps_word;
    use timeline_core::export_presets::{ExportPreset, preset_named};
    for (k, want) in [("96", Some(96)), ("096", Some(96)), ("1", Some(1)), ("4294967295", Some(u32::MAX))] {
        assert_eq!(aac_kbps_word(k), want, "{k:?}");
    }
    for k in ["+96", "-96", "", "x", "0", "000", "9 6", "96k", "4294967296", "00000000096"] {
        assert_eq!(aac_kbps_word(k), None, "{k:?} refused");
    }
    let signed = ExportPreset { name: "signed", video: "h264", audio: "aac:+64", qp: 26, crf: None, scenecut: None, aq: None, scale: 1 };
    assert_eq!(signed.aac_kbps(), None, "a signed preset rate is refused by the same rule");
    let kbps = |n: &str| preset_named(n).unwrap().aac_kbps();
    assert_eq!((kbps("web"), kbps("proxy"), kbps("archive")), (Some(128), Some(64), None));
}

// ---- STRIACLIPBOARDSTALETRACK (LEDGER SR9831): the clipboard's tracks followed (named tail block) ----

/// V1 + A1 at 25 fps, two clips on each over one 100-tick source.
fn striaclipboardstaletrack_state() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 20)];
    }
    timeline_core::editor::EditorState::new(tl)
}

/// `clipboard_track_now` follows each copied track through `track+` / `track-` and their undo / redo; the recorded index
/// (paste's layout) does not move; a removed track is `None` and stays so after its removal is undone.
#[test]
fn striaclipboardstaletrack_track_now_add_remove() {
    let mut st = striaclipboardstaletrack_state();
    assert_eq!(st.clipboard_track_now(0), None, "an empty clipboard");
    st.select(0, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    assert_eq!((st.clipboard_track_now(0), st.clipboard_track_now(1), st.clipboard_track_now(2)), (Some(0), Some(1), None));
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    assert_eq!((st.clipboard_track_now(0), st.clipboard_track_now(1)), (Some(0), Some(2)), "A1 moved to index 2");
    assert_eq!((st.clipboard[0].0, st.clipboard[1].0), (0, 1), "the recorded indices (paste's layout) are untouched");
    assert!(st.undo());
    assert_eq!(st.clipboard_track_now(1), Some(1), "undo takes it back");
    assert!(st.redo());
    assert_eq!(st.clipboard_track_now(1), Some(2), "redo forward again");
    assert_eq!(st.verb("track- A"), Some(Ok(())));
    assert_eq!((st.clipboard_track_now(0), st.clipboard_track_now(1)), (Some(0), None), "A1 removed");
    assert!(st.undo());
    assert_eq!(st.clipboard_track_now(1), None, "gone stays gone, as the selection");
}

/// `track-down` (`retrack_swap`) and `track-dup` (`dup_track`) move the followed tracks as they move the selection.
#[test]
fn striaclipboardstaletrack_track_now_swap_dup() {
    let mut st = striaclipboardstaletrack_state();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    assert_eq!(st.verb("track-down"), Some(Ok(())));
    assert_eq!(st.clipboard_track_now(0), Some(1), "V1 swapped to index 1");
    let mut st = striaclipboardstaletrack_state();
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("track-dup"), Some(Ok(())));
    assert_eq!(st.clipboard_track_now(0), Some(2), "the copy of V1 lands at 1, A1 moves to 2");
}

/// A writer that replaces the clipboard without the reset leaves the followed list out of step: `clipboard_track_now`
/// answers the RECORDED index (SR9501's old note), never a followed index belonging to other entries.
#[test]
fn striaclipboardstaletrack_track_now_out_of_step() {
    let mut st = striaclipboardstaletrack_state();
    st.select(0, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    assert_eq!(st.clipboard_track_now(1), Some(2), "in step: followed");
    let c = st.clipboard[1].2;
    st.clipboard = vec![(1, Kind::Audio, c)];
    assert_eq!(st.clipboard_track_now(0), Some(1), "another length: the recorded index");
    let v = st.clipboard[0].2;
    st.clipboard = vec![(1, Kind::Audio, c), (0, Kind::Video, v)];
    assert_eq!((st.clipboard_track_now(0), st.clipboard_track_now(1)), (Some(1), Some(0)), "other recorded indices: the recorded ones");
    st.clipboard.clear();
    assert_eq!(st.clipboard_track_now(0), None, "emptied: no entry");
}

// ---- STRIACLIPBOARDSTALEPASTE (LEDGER SR9846): paste lays each copied clip by its track as it stands now (named tail block) ----

/// SR9831's fixture with V1's and A1's first clip (`A 0..10 at 0`) copied: clipboard entries recorded at 0 and 1.
fn striaclipboardstalepaste_copied() -> timeline_core::editor::EditorState {
    let mut st = striaclipboardstaletrack_state();
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st
}

/// After `track+ video` (V1 0, V2 1, A1 2) paste lays the A1 clip on A1 (index 2), not on V2 (the old `Kind` refusal),
/// with nothing selected and with V1 selected; one undo step each.
#[test]
fn striaclipboardstalepaste_paste_follows_track_add() {
    let a = SourceId(0);
    let mut st = striaclipboardstalepaste_copied();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    let tl1 = st.timeline.clone();
    st.deselect();
    st.seek(30); // the playhead clamps at the timeline end (30): `EditorState::seek`
    assert_eq!(st.verb("paste"), Some(Ok(())), "nothing selected: the lowest copied track as it stands now");
    assert_eq!((st.timeline.tracks[0].clips[2], st.timeline.tracks[2].clips[2]), (Clip::new(a, 0, 10, 30), Clip::new(a, 0, 10, 30)));
    assert!(st.timeline.tracks[1].clips.is_empty(), "V2 untouched");
    assert_eq!((st.set.clone(), st.undo_depth()), (vec![(0, 2), (2, 2)], 2));
    assert!(st.undo());
    assert_eq!(st.timeline, tl1, "one undo per paste");
    st.select(0, 0).unwrap();
    st.seek(30); // the playhead clamps at the timeline end (30): `EditorState::seek`
    assert_eq!(st.verb("paste"), Some(Ok(())), "V1 selected: the same offsets as the tracks stand now");
    assert_eq!((st.timeline.tracks[0].clips[2], st.timeline.tracks[2].clips[2]), (Clip::new(a, 0, 10, 30), Clip::new(a, 0, 10, 30)));
    assert!(st.timeline.tracks[1].clips.is_empty());
}

/// `paste-insert` and `paste-over` ride the same read: after `track+ video` the A1 clip ripples / carves A1, V2 stays empty.
#[test]
fn striaclipboardstalepaste_paste_insert_over_follow() {
    let a = SourceId(0);
    let mut st = striaclipboardstalepaste_copied();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    let tl1 = st.timeline.clone();
    st.deselect();
    st.seek(5);
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[2].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(a, 0, 10, 5), Clip::new(a, 5, 10, 15), Clip::new(a, 10, 20, 30)]);
    assert!(st.timeline.tracks[1].clips.is_empty());
    assert!(st.undo());
    assert_eq!(st.timeline, tl1);
    st.deselect();
    st.seek(5);
    assert_eq!(st.verb("paste-over"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[2].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(a, 0, 10, 5), Clip::new(a, 10, 20, 20)]);
    assert!(st.timeline.tracks[1].clips.is_empty());
}

/// A copied clip whose track was removed refuses every paste form `NoTrack` before anything is laid; the clipboard is
/// untouched; the note names the count (pluralised; the tracks counted when more than one); still refused after the
/// removal is undone (SR9831's gone-stays-gone).
#[test]
fn striaclipboardstalepaste_paste_refused_track_removed() {
    let mut st = striaclipboardstalepaste_copied();
    assert_eq!(st.paste_gone_note("paste"), None, "no copied track gone");
    assert_eq!(st.verb("track- A"), Some(Ok(())));
    let (tl1, clip1) = (st.timeline.clone(), st.clipboard.clone());
    st.deselect();
    st.seek(40);
    for w in ["paste", "paste-insert", "paste-over"] {
        assert_eq!(st.verb(w), Some(Err(EditError::NoTrack)), "{w}");
        assert_eq!(st.paste_gone_note(w).as_deref(), Some(format!("{w}: 1 copied clip came from a track that was removed").as_str()));
    }
    assert_eq!((&st.timeline, st.undo_depth(), &st.clipboard), (&tl1, 1, &clip1), "nothing laid, the clipboard intact");
    assert_eq!((st.clipboard_gone(), st.paste_gone_note("copy"), st.paste_gone_note("clipboard-info")), ((1, 1), None, None));
    assert!(st.undo());
    assert_eq!(st.verb("paste"), Some(Err(EditError::NoTrack)), "gone stays gone after the removal is undone");

    let mut st = striaclipboardstaletrack_state();
    st.select(1, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    assert_eq!(st.verb("track- A"), Some(Ok(())));
    assert_eq!(st.paste_gone_note("paste").as_deref(), Some("paste: 2 copied clips came from a track that was removed"));

    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Audio);
    for t in 0..3 {
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0)];
    }
    let mut st = timeline_core::editor::EditorState::new(tl);
    st.select(1, 0).unwrap();
    st.select_add(2, 0).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.remove_track(2).unwrap();
    st.remove_track(1).unwrap();
    assert_eq!(st.clipboard_gone(), (2, 2));
    assert_eq!(st.paste_gone_note("paste-insert").as_deref(), Some("paste-insert: 2 copied clips came from 2 tracks that were removed"));
}

/// A paste refused on a track of the other kind leaves the clipboard as it was: selecting the right track and pasting
/// again needs no re-copy and no undo of the track op.
#[test]
fn striaclipboardstalepaste_refused_paste_keeps_clipboard() {
    let a = SourceId(0);
    let mut st = striaclipboardstaletrack_state();
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    let clip1 = st.clipboard.clone();
    st.select(0, 0).unwrap();
    st.seek(30); // the playhead clamps at the timeline end (30): `EditorState::seek`
    assert_eq!(st.verb("paste"), Some(Err(EditError::Kind)), "V1 selected for an audio clip");
    assert_eq!(st.clipboard, clip1, "the clipboard intact");
    assert_eq!(st.clipboard_track_now(0), Some(2), "still followed");
    st.select(2, 1).unwrap();
    assert_eq!(st.verb("paste"), Some(Ok(())), "elsewhere, no re-copy");
    assert_eq!(st.timeline.tracks[2].clips[2], Clip::new(a, 0, 10, 30));
}

/// SR9831's out-of-step fallback (a clipboard written without its reset) is the recorded index: paste lays exactly as
/// before this block (the length-1 clipboard recorded at 1 meets V2 after `track+ video`: `Kind`; recorded at 2: A1).
#[test]
fn striaclipboardstalepaste_paste_out_of_step_recorded() {
    let a = SourceId(0);
    let mut st = striaclipboardstalepaste_copied();
    assert_eq!(st.verb("track+ video"), Some(Ok(())));
    let c = st.clipboard[1].2;
    st.clipboard = vec![(1, Kind::Audio, c)];
    st.deselect();
    st.seek(30); // the playhead clamps at the timeline end (30): `EditorState::seek`
    assert_eq!(st.verb("paste"), Some(Err(EditError::Kind)), "out of step: the recorded index 1 (V2)");
    st.clipboard = vec![(2, Kind::Audio, c)];
    assert_eq!(st.verb("paste"), Some(Ok(())), "out of step: the recorded index 2 (A1)");
    assert_eq!(st.timeline.tracks[2].clips[2], Clip::new(a, 0, 10, 30));
}

/// With no track op since the copy every followed track is the recorded one: the paste is `Timeline::paste` of the
/// recorded layout, value for value.
#[test]
fn striaclipboardstalepaste_paste_no_track_op_unchanged() {
    let a = SourceId(0);
    let mut st = striaclipboardstalepaste_copied();
    let tl0 = st.timeline.clone();
    st.deselect();
    st.seek(30); // the playhead clamps at the timeline end (30): `EditorState::seek`
    assert_eq!(st.verb("paste"), Some(Ok(())));
    let want = tl0.paste(&[(0, Kind::Video, Clip::new(a, 0, 10, 30)), (1, Kind::Audio, Clip::new(a, 0, 10, 30))]).unwrap();
    assert_eq!(st.timeline, want);
}
// ---- STRIASPLITALLLINK (LEDGER SR9879): split-all / split-sel / split-marks cut a linked pair through the linked split (named tail block) ----

/// `split-all` at 4 on V1 + A1 whose first clips are linked (group 1) is `split_linked(0, 4)`: the heads keep group 1, the
/// tails share ONE fresh group 2 (two linked pairs, not one group of four), the tails are the selection, one undo step.
/// `split_many` skips A1 once V1's linked split has cut it; a named track with nothing spanning still refuses as before.
#[test]
fn striasplitalllink_split_all_pairs_halves() {
    use timeline_core::editor::EditorState;
    let ln = striacliplink_linked();
    let want = ln.split_linked(0, 4).unwrap();
    assert_eq!(ln.split_many(&[0, 1], 4), Ok(want.clone()));
    assert_eq!(ln.split_many(&[0, 9], 4), Err(EditError::NoTrack));
    let tl = striacliplink_base();
    assert_eq!(tl.split_many(&[0, 1], 4).unwrap(), tl.split(0, 4).unwrap().split(1, 4).unwrap(), "unlinked: split per track");
    let mut st = EditorState::new(ln);
    st.seek(4);
    assert_eq!(st.verb("split-all"), Some(Ok(())));
    assert_eq!(st.timeline, want);
    for k in 0..2 {
        let c = &st.timeline.tracks[k].clips;
        assert_eq!((c[0].group, c[1].group), (1, 2), "track {k}: the head keeps the id, the tail a fresh one");
    }
    assert_eq!(st.timeline.mates(0, 1), vec![(0, 1), (1, 1)]);
    assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 1)), vec![(0, 1), (1, 1)], 1));
    println!("striasplitalllink: split-all at 4 on a linked pair -> heads group 1, tails group 2");
}

/// `split-marks` with the in mark at 4 and `split-sel` with the linked V1 clip selected (its mate comes with it) give the
/// same linked cut as `split_linked(0, 4)`.
#[test]
fn striasplitalllink_split_marks_and_sel_pair() {
    use timeline_core::editor::EditorState;
    let mut m = striacliplink_linked();
    m.marks = (Some(4), None);
    assert_eq!(m.split_marks(), m.split_linked(0, 4));
    let ln = striacliplink_linked();
    let mut st = EditorState::new(ln.clone());
    st.select(0, 0).unwrap();
    st.seek(4);
    assert_eq!(st.verb("split-sel"), Some(Ok(())));
    assert_eq!(st.timeline, ln.split_linked(0, 4).unwrap());
    assert_eq!(st.undo_depth(), 1);
    println!("striasplitalllink: split-marks at 4 and split-sel on the pair -> the linked cut");
}
// ---- STRIASPLITSELLINKSET (LEDGER SR9892): split-sel's set follows every clip the linked split cut (named tail block) ----

/// After `alone` on the linked V1 clip, `split-sel` at 4 is handed V1 only, yet `split_linked` cuts A1's mate too: the
/// set holds BOTH right halves (the mate's tail on the track not given included), the primary stays the V1 tail (the
/// old primary's track was cut), one undo step. Unlinked, the same steps cut V1 alone and the set is its tail alone.
#[test]
fn striasplitsellinkset_split_sel_alone_selects_the_mate() {
    use timeline_core::editor::EditorState;
    let ln = striacliplink_linked();
    let mut st = EditorState::new(ln.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.set.clone(), vec![(0, 0)], "alone: the mate left the set");
    st.seek(4);
    assert_eq!(st.verb("split-sel"), Some(Ok(())));
    assert_eq!(st.timeline, ln.split_linked(0, 4).unwrap());
    assert_eq!(st.set.clone(), vec![(0, 1), (1, 1)], "the mate's tail joins the set");
    assert_eq!(st.selection, Some((0, 1)), "the primary: the V1 tail");
    assert_eq!(st.undo_depth(), 1);

    let tl = striacliplink_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(4);
    assert_eq!(st.verb("split-sel"), Some(Ok(())));
    assert_eq!(st.timeline, tl.split(0, 4).unwrap());
    assert_eq!((st.selection, st.set.clone(), st.undo_depth()), (Some((0, 1)), vec![(0, 1)], 1), "unlinked: the given track only");
    println!("striasplitsellinkset: alone + split-sel at 4 on a linked pair -> set [(0,1), (1,1)], primary (0,1)");
}
// ---- STRIARAZORALLLOCK (LEDGER SR9820): the razor words skip locked tracks (named tail block) ----

/// SR9205's base with A1 locked: `split-all` at 12 cuts V1 alone in ONE undo step, A1 keeps its three clips, the
/// skipped count is 1; both locked refuses `Locked` with nothing changed and no undo step; nothing locked counts 0.
#[test]
fn striarazoralllock_split_all_skips_locked() {
    use timeline_core::editor::EditorState;
    let base = striarazorall_base();
    let tl = base.set_track_lock(1, true).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    assert_eq!(st.razor_locked("split-all"), 1);
    assert_eq!(st.verb("split-all"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len(), st.undo_depth()), (4, 3, 1));
    assert_eq!(st.timeline.tracks[1].clips, tl.tracks[1].clips, "the locked track untouched");
    assert_eq!((st.selection, st.set.clone()), (Some((0, 2)), vec![(0, 2)]));
    let mut st = EditorState::new(base.clone());
    st.seek(12);
    assert_eq!(st.razor_locked("split-all"), 0);
    assert_eq!(st.razor_locked("split"), 0, "any other word counts nothing");
    println!("striarazoralllock: split-all with A1 locked -> V1 cut, 1 locked track skipped");
}

/// `split-sel` with (0,1) and (1,1) selected and A1 locked cuts V1 alone; with only (1,1) selected it refuses `Locked`
/// and nothing moves.
#[test]
fn striarazoralllock_split_sel_skips_locked() {
    use timeline_core::editor::EditorState;
    let tl = striarazorall_base().set_track_lock(1, true).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    st.select_many(&[(0, 1), (1, 1)], false);
    assert_eq!(st.razor_locked("split-sel"), 1);
    assert_eq!(st.verb("split-sel"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len(), st.undo_depth()), (4, 3, 1));
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("split-sel"), Some(Err(EditError::Locked)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    println!("striarazoralllock: split-sel skips the pick on the locked A1");
}

/// Marks (12, 28) with V1 locked: `split-marks` cuts A1 alone at both marks (5 clips), V1 keeps 3, one undo step, the
/// count is 1 (the track once, though both marks span it).
#[test]
fn striarazoralllock_split_marks_skips_locked() {
    use timeline_core::editor::EditorState;
    let tl = striarazorall_base().set_marks((Some(12), Some(28))).unwrap().set_track_lock(0, true).unwrap();
    assert_eq!(tl.split_marks().unwrap(), tl.split_many(&[1], 12).unwrap().split_many(&[1], 28).unwrap());
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.razor_locked("split-marks"), 1);
    assert_eq!(st.verb("split-marks"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips.len(), st.timeline.tracks[1].clips.len(), st.undo_depth()), (3, 5, 1));
    assert_eq!(st.timeline.tracks[0].clips, tl.tracks[0].clips);
    println!("striarazoralllock: split-marks with V1 locked -> A1 cut at both marks");
}

/// Every track locked: each razor word refuses `Locked` (the guard's outcome before SR9820), the timeline, the undo
/// depth and the selection unchanged; `split-marks` no longer selects after a refused cut (its `commit(tl)?`).
#[test]
fn striarazoralllock_all_locked_refused() {
    use timeline_core::editor::EditorState;
    let tl = striarazorall_base().set_marks((Some(12), Some(28))).unwrap().set_track_lock(0, true).unwrap().set_track_lock(1, true).unwrap();
    let mut st = EditorState::new(tl.clone());
    st.seek(12);
    st.select_many(&[(0, 1), (1, 1)], false);
    let set = st.set.clone();
    for w in ["split-all", "split-sel", "split-marks"] {
        assert_eq!(st.razor_locked(w), 2, "{w}");
        assert_eq!(st.verb(w), Some(Err(EditError::Locked)), "{w}");
        assert_eq!((st.undo_depth(), &st.timeline, &st.set), (0, &tl, &set), "{w}");
    }
    let mut st = EditorState::new(striarazorall_base());
    st.seek(22);
    assert_eq!(st.verb("split-all"), Some(Err(EditError::NoClip)), "nothing locked: NoClip as before");
    println!("striarazoralllock: every track locked -> Locked, unchanged");
}

// ---- STRIAGAPSYNCMARKERS (LEDGER SR9812): the markers ride gap-close-sync's closed spans (named tail block) ----

/// SR9375's fixture with A1 [0,8) [13,25) [25,35): the one common span is 10..13.
fn striagapsyncmarkers_tl(marks: &[(i64, &str, i64)]) -> Timeline {
    let (tl, a, b, c) = striagapwords_tl();
    let mut tl = tl;
    tl.tracks[1].clips = vec![Clip::new(a, 0, 8, 0), Clip::new(b, 20, 32, 13), Clip::new(c, 0, 10, 25)];
    tl.markers = marks.iter().map(|&(at, name, len)| timeline_core::Marker { at, name: name.into(), colour: 0, len }).collect();
    tl.validate().unwrap();
    tl
}

fn striagapsyncmarkers_ticks(tl: &Timeline) -> Vec<(i64, i64)> {
    tl.markers.iter().map(|m| (m.at, m.len)).collect()
}

/// Common span 10..13 (3 ticks): A@5 before stays; B@8 len 4 ends inside, so it ends at 10 (len 2); C@11 inside lands on
/// 10; D@20 len 10 rides to 17, len kept. The clips are the marker-free close's; names and colours kept; 3 moved (B's
/// length changed, its tick did not: moved = tick or length); the original is untouched.
#[test]
fn striagapsyncmarkers_markers_ride() {
    let tl = striagapsyncmarkers_tl(&[(5, "A", 0), (8, "B", 4), (11, "C", 0), (20, "D", 10)]);
    assert_eq!(tl.common_gaps(), vec![(10, 13)]);
    assert_eq!(tl.common_gaps_markers(), Ok(3));
    let closed = tl.close_common_gaps().unwrap();
    assert_eq!(striagapsyncmarkers_ticks(&closed), vec![(5, 0), (8, 2), (10, 0), (17, 10)]);
    assert_eq!(closed.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["A", "B", "C", "D"]);
    let bare = striagapsyncmarkers_tl(&[]).close_common_gaps().unwrap();
    assert_eq!(closed.tracks, bare.tracks, "the clips move exactly as without markers");
    assert_eq!(striagapsyncmarkers_ticks(&tl), vec![(5, 0), (8, 4), (11, 0), (20, 10)], "pure");
    println!("striagapsyncmarkers: 10..13 closed, markers 5 8+4 11 20+10 -> 5 8+2 10 17+10, 3 moved");
}

/// A range marker wholly inside the closed span lands on its start with length 0: a point marker from then on.
#[test]
fn striagapsyncmarkers_range_inside_is_point() {
    let tl = striagapsyncmarkers_tl(&[(11, "R", 1)]);
    assert_eq!(tl.common_gaps_markers(), Ok(1));
    let closed = tl.close_common_gaps().unwrap();
    assert_eq!(striagapsyncmarkers_ticks(&closed), vec![(10, 0)]);
    println!("striagapsyncmarkers: range 11+1 inside 10..13 -> point 10");
}

/// Two markers that would share a tick (both inside; or one on the span's start and one on its end) refuse the WHOLE close
/// as `Marker`; `common_gaps_markers` names the two as they stand and the tick.
#[test]
fn striagapsyncmarkers_clash_refused() {
    for q in [12, 13] {
        let tl = striagapsyncmarkers_tl(&[(10, "P", 0), (q, "Q", 0)]);
        assert_eq!(tl.close_common_gaps(), Err(EditError::Marker), "Q@{q}");
        let (p, qm, t) = tl.common_gaps_markers().unwrap_err();
        assert_eq!((p.name.as_str(), p.at, qm.name.as_str(), qm.at, t), ("P", 10, "Q", q, 10));
    }
    println!("striagapsyncmarkers: P@10 with Q@12 / Q@13 -> refused as Marker at 10");
}

/// No marker: the close is SR9375's, nothing moved.
#[test]
fn striagapsyncmarkers_no_marker_identical() {
    let tl = striagapsyncmarkers_tl(&[]);
    assert_eq!(tl.common_gaps_markers(), Ok(0));
    let closed = tl.close_common_gaps().unwrap();
    assert!(closed.markers.is_empty());
    assert_eq!(closed.tracks[1].clips[1].at, 10);
    assert_eq!(closed.tracks[0].clips[1].at, 12);
}

/// `gap-close-sync` through `EditorState::verb`: ONE undo step carries clips and markers; one `undo` restores both.
#[test]
fn striagapsyncmarkers_one_undo() {
    use timeline_core::editor::EditorState;
    let tl = striagapsyncmarkers_tl(&[(20, "D", 0)]);
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("gap-close-sync"), Some(Ok(())));
    assert_eq!((st.undo_depth(), striagapsyncmarkers_ticks(&st.timeline)), (1, vec![(17, 0)]));
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    let clash = striagapsyncmarkers_tl(&[(10, "P", 0), (12, "Q", 0)]);
    let mut st = EditorState::new(clash.clone());
    assert_eq!(st.verb("gap-close-sync"), Some(Err(EditError::Marker)));
    assert_eq!((&st.timeline, st.undo_depth()), (&clash, 0), "a refusal commits nothing");
}

// ---- STRIAEXTRACTMARKERS (LEDGER SR9824): extract-marks rides the markers over the extracted range (named tail block) ----

/// SR9263's base (V1 A[0,10)@0 B[20,30)@10, A1 A[0,20)@0) with `marks` as (tick, name, length).
fn striaextractmarkers_tl(marks: &[(i64, &str, i64)]) -> Timeline {
    let mut tl = striaextractmarks_base();
    tl.markers = marks.iter().map(|&(at, name, len)| timeline_core::Marker { at, name: name.into(), colour: 0, len }).collect();
    tl.validate().unwrap();
    tl
}

/// Extract 5..15 (10 ticks): A@2 before stays; B@4 len 4 ends inside, so it ends at 5 (len 1); C@16 after rides to 6;
/// D@30 len 2 rides to 20, len kept. The clips are the marker-free extract's; names kept; 3 moved; the original is pure.
#[test]
fn striaextractmarkers_markers_ride() {
    let tl = striaextractmarkers_tl(&[(2, "A", 0), (4, "B", 4), (16, "C", 0), (30, "D", 2)]);
    assert_eq!(tl.spans_markers(&[(5, 15)]), Ok(3));
    let got = tl.extract_range(5, 15).unwrap();
    assert_eq!(striagapsyncmarkers_ticks(&got), vec![(2, 0), (4, 1), (6, 0), (20, 2)]);
    assert_eq!(got.markers.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), vec!["A", "B", "C", "D"]);
    assert_eq!(got.tracks, striaextractmarks_base().extract_range(5, 15).unwrap().tracks, "the clips move exactly as without markers");
    assert_eq!(striagapsyncmarkers_ticks(&tl), vec![(2, 0), (4, 4), (16, 0), (30, 2)], "pure");
    println!("striaextractmarkers: 5..15 extracted, markers 2 4+4 16 30+2 -> 2 4+1 6 20+2, 3 moved");
}

/// A range marker wholly inside the extracted range lands on its start as a point marker; with no clip after the range
/// (the early return) a marker after it still rides.
#[test]
fn striaextractmarkers_inside_and_tail() {
    let tl = striaextractmarkers_tl(&[(7, "R", 3)]);
    assert_eq!(tl.spans_markers(&[(5, 15)]), Ok(1));
    assert_eq!(striagapsyncmarkers_ticks(&tl.extract_range(5, 15).unwrap()), vec![(5, 0)]);
    let tl = striaextractmarkers_tl(&[(25, "T", 0)]);
    let got = tl.extract_range(15, 20).unwrap();
    assert_eq!(striagapsyncmarkers_ticks(&got), vec![(20, 0)]);
    println!("striaextractmarkers: range 7+3 inside 5..15 -> point 5; T@25 past 15..20 -> 20");
}

/// Two markers that would share a tick (both on or inside the range; or one on its start and one on its end) refuse the
/// WHOLE extract as `Marker`; `spans_markers` names the two as they stand and the tick.
#[test]
fn striaextractmarkers_clash_refused() {
    for q in [9, 15] {
        let tl = striaextractmarkers_tl(&[(5, "P", 0), (q, "Q", 0)]);
        assert_eq!(tl.extract_range(5, 15), Err(EditError::Marker), "Q@{q}");
        let (p, qm, t) = tl.spans_markers(&[(5, 15)]).unwrap_err();
        assert_eq!((p.name.as_str(), p.at, qm.name.as_str(), qm.at, t), ("P", 5, "Q", q, 5));
    }
    println!("striaextractmarkers: P@5 with Q@9 / Q@15 -> refused as Marker at 5");
}

/// `extract-marks` through `EditorState::verb`: ONE undo step carries clips, export marks `(Some(5), None)` and markers;
/// one `undo` restores all three; a clash commits nothing; `lift-marks` leaves the markers where they are.
#[test]
fn striaextractmarkers_one_undo() {
    use timeline_core::editor::EditorState;
    let tl = striaextractmarkers_tl(&[(16, "C", 0)]).set_marks((Some(5), Some(15))).unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("extract-marks"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.timeline.marks, striagapsyncmarkers_ticks(&st.timeline)), (1, (Some(5), None), vec![(6, 0)]));
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 0));
    assert_eq!(st.verb("lift-marks"), Some(Ok(())));
    assert_eq!(striagapsyncmarkers_ticks(&st.timeline), vec![(16, 0)], "lift leaves the markers");
    let clash = striaextractmarkers_tl(&[(5, "P", 0), (9, "Q", 0)]).set_marks((Some(5), Some(15))).unwrap();
    let mut st = EditorState::new(clash.clone());
    assert_eq!(st.verb("extract-marks"), Some(Err(EditError::Marker)));
    assert_eq!((&st.timeline, st.undo_depth()), (&clash, 0), "a refusal commits nothing");
}

/// No marker: the extract is SR9263's, nothing moved; `common_gaps_markers` is `spans_markers` over the common gaps.
#[test]
fn striaextractmarkers_no_marker_identical() {
    let tl = striaextractmarkers_tl(&[]);
    assert_eq!(tl.spans_markers(&[(5, 15)]), Ok(0));
    assert_eq!(tl.extract_range(5, 15), striaextractmarks_base().extract_range(5, 15));
    let g = striagapsyncmarkers_tl(&[(5, "A", 0), (8, "B", 4), (11, "C", 0), (20, "D", 10)]);
    assert_eq!(g.common_gaps_markers(), g.spans_markers(&g.common_gaps()));
}

// ---- STRIAEXTRACTMARKSLOCKS (LEDGER SR9827): the range words over locked tracks (named tail block) ----

/// striaextractmarks_base() with A1 locked and the marks at 5..15.
fn striaextractmarkslocks_base() -> Timeline {
    striaextractmarks_base().set_track_lock(1, true).unwrap().set_marks((Some(5), Some(15))).unwrap()
}

/// `lift_range` skips the locked A1 and lifts V1; `lift-marks` is ONE undo step, A1 keeps its clip, the word names A1.
#[test]
fn striaextractmarkslocks_lift_skips_locked() {
    use timeline_core::editor::EditorState;
    let tl = striaextractmarkslocks_base();
    let (a, b) = (SourceId(0), SourceId(1));
    let got = tl.lift_range(5, 15).unwrap();
    assert_eq!(got.tracks[0].clips, vec![Clip::new(a, 0, 5, 0), Clip::new(b, 25, 30, 15)]);
    assert_eq!(got.tracks[1].clips, tl.tracks[1].clips, "the locked track keeps its material");
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.marks_locked("lift-marks"), vec![1]);
    assert_eq!(st.verb("lift-marks"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&got, 1));
    println!("striaextractmarkslocks: lift-marks skips A1 -> V1 {:?}", got.tracks[0].clips);
}

/// `extract-marks` with A1 locked and holding material after the in mark is refused `Locked` whole (no undo step, the
/// timeline unchanged; before SR9827 `marks_edit` dropped commit's refusal and answered Ok); a locked track whose clips
/// all end at the in mark does not block, and the extract leaves it as it was.
#[test]
fn striaextractmarkslocks_extract_refused_locked() {
    use timeline_core::editor::EditorState;
    let tl = striaextractmarkslocks_base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.marks_locked("extract-marks"), vec![1]);
    assert_eq!(st.verb("extract-marks"), Some(Err(EditError::Locked)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    let mut early = tl.clone();
    early.tracks[1].clips = vec![Clip::new(SourceId(0), 0, 5, 0)];
    let mut st = EditorState::new(early.clone());
    assert!(st.marks_locked("extract-marks").is_empty());
    assert_eq!(st.verb("extract-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline.tracks[1].clips, early.tracks[1].clips);
    println!("striaextractmarkslocks: extract-marks refused {}", EditError::Locked);
}

/// Both tracks locked: `lift-marks` has nothing to lift but locked material and is refused `Locked`, nothing committed;
/// with nothing locked an empty range is still `Range`.
#[test]
fn striaextractmarkslocks_all_locked_lift_refused() {
    use timeline_core::editor::EditorState;
    let tl = striaextractmarkslocks_base().set_track_lock(0, true).unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.marks_locked("lift-marks"), vec![0, 1]);
    assert_eq!(st.verb("lift-marks"), Some(Err(EditError::Locked)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    let mut st = EditorState::new(striaextractmarks_base().set_marks((Some(40), Some(50))).unwrap());
    assert_eq!(st.verb("lift-marks"), Some(Err(EditError::Range)));
    println!("striaextractmarkslocks: every track locked -> lift-marks {}", EditError::Locked);
}

// ---- STRIAEXTRACTXFADETRIM (LEDGER SR9869): a join on or across a range mark dropped or trimmed to fit (named tail block) ----

/// striaextractkeys_decorated()'s undecorated timeline (V1 = A1 = A[0,10)@0 B[20,30)@10) with a Dissolve at 10 dur 4 on V1
/// and an explicit audio crossfade at 10 dur 4 on A1: both windows (10..14) reach across tick 12.
fn striaextractxfadetrim_wide() -> Timeline {
    let (plain, _) = striaextractkeys_decorated();
    let x = plain.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    x.add_audio_xfade(1, 10, 4, timeline_core::Curve::EqualPower).unwrap()
}

/// A join cut before the in mark whose window reaches across it keeps both clips, so it stays, trimmed to end at the in
/// mark: `lift_range(12, 15)` leaves the Dissolve at dur 2 asking 4 (`want`) and the audio crossfade at dur 2;
/// `extract_range(12, 15)` the same joins with the tail closed up; `lift-marks` over 12..15 is ONE undo step equal to the op.
#[test]
fn striaextractxfadetrim_edge_join_trims_to_the_kept_side() {
    use timeline_core::editor::EditorState;
    let x = striaextractxfadetrim_wide();
    let (a, b) = (SourceId(0), SourceId(1));
    let lifted = x.lift_range(12, 15).unwrap();
    assert_eq!(lifted.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 22, 10), Clip::new(b, 25, 30, 15)]);
    assert_eq!(lifted.tracks[1].clips, lifted.tracks[0].clips);
    assert_eq!(lifted.tracks[0].transitions.len(), 1);
    let t = lifted.tracks[0].transitions[0];
    assert_eq!((t.at, t.dur, t.want), (10, 2, Some(4)));
    assert_eq!(lifted.audio_xfades.iter().map(|y| (y.track, y.at, y.dur)).collect::<Vec<_>>(), vec![(1, 10, 2)]);
    let closed = x.extract_range(12, 15).unwrap();
    assert_eq!(closed.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 22, 10), Clip::new(b, 25, 30, 12)]);
    assert_eq!(closed.tracks[0].transitions, lifted.tracks[0].transitions);
    assert_eq!(closed.audio_xfades, lifted.audio_xfades);
    let marked = x.set_marks((Some(12), Some(15))).unwrap();
    let mut st = EditorState::new(marked.clone());
    assert_eq!(st.verb("lift-marks"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline, marked.lift_range(12, 15).unwrap());
    println!("striaextractxfadetrim: lift 12..15 -> dissolve dur {} (asks {:?}), audio crossfade dur {}", t.dur, t.want, lifted.audio_xfades[0].dur);
}

/// A to-black ON the in mark shows only inside the lifted ticks, so it goes with them: V1 A[0,10)@0 to black at 10 dur 4,
/// B[20,30)@20; `lift_range(10, 25)` equals the same lift without the transition.
#[test]
fn striaextractxfadetrim_joins_on_a_mark_drop() {
    let (mut plain, a, b) = base();
    plain.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 20)];
    plain.validate().unwrap();
    let x = plain.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    let lifted = x.lift_range(10, 25).unwrap();
    assert!(lifted.tracks[0].transitions.is_empty());
    assert_eq!(lifted, plain.lift_range(10, 25).unwrap());
    assert_eq!(lifted.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 25, 30, 25)]);
    println!("striaextractxfadetrim: to black on the in mark dropped, lift 10..25 -> V1 {:?}", lifted.tracks[0].clips);
}

/// A from-black ON the out mark keeps its incoming, so `lift_range` keeps it; `extract_range` would butt it against the
/// clip ending at the in mark and is still refused by name, `Transition` (owed NLE-EXTRACT-MARKS-XFADE-BLACK); the input
/// is unchanged. V1 A[0,10)@0 B[20,30)@20 from black at 20 dur 3, A1 A[10,15)@10 (the material in 10..20).
#[test]
fn striaextractxfadetrim_from_black_on_the_out_mark() {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 20)];
    tl.tracks[1].clips = vec![Clip::new(a, 10, 15, 10)];
    tl.validate().unwrap();
    let x = tl.add_transition_from_black(0, 20, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let before = x.clone();
    let lifted = x.lift_range(10, 20).unwrap();
    assert_eq!(lifted.tracks[0].transitions, x.tracks[0].transitions);
    assert!(lifted.tracks[1].clips.is_empty());
    assert_eq!(x.extract_range(10, 20), Err(EditError::Transition));
    assert_eq!(x, before);
    println!("striaextractxfadetrim: from black on the out mark kept by lift; extract -> {}", EditError::Transition);
}

// ---- STRIAFILLGAPRATE (LEDGER SR9845): a fill on a rated or reversed clip covers the gap exactly (named tail block) ----

/// A 1x 0..10@0, B 40..60@20 at 2x (len 10, end 30), C @50, source 200.
fn striafillgaprate_fast_track() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 60, 20).at_rate(0x2_0000), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    tl
}

/// The 2x clip B: `fill-gap` trims its source out by 40 (the 20 timeline ticks of gap at 2x) so it ends on C at 50, one
/// undo step (the parent trimmed by 20 source ticks and left 10 ticks of gap); `fill-gap-before` trims its source in by
/// 20 so it starts on A's end at 10. The 1x clip A is pinned to the parent's result: `trim_out` by the gap itself.
#[test]
fn striafillgaprate_fast_clip_fills_both_edges() {
    use timeline_core::editor::EditorState;
    let tl = striafillgaprate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 100).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].end(), 50);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("fill-gap-before"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 20).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].at, 10);
    assert!(st.undo());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 10 + 10).unwrap(), 1), "1x forward: the parent's delta");
    println!("striafillgaprate: 2x fill-gap -> end 50, fill-gap-before -> at 10; 1x the parent's trim");
}

/// B 40..45@20 at 0.5x (len 10): a 4-tick gap is 2 source ticks, so `fill-gap` ends B on C at 34; a 3-tick gap has no
/// source span (off the 0.5x grid) and is refused `OffGrid` (SR9848; was `Rate`), nothing changed.
#[test]
fn striafillgaprate_slow_clip_on_and_off_grid() {
    use timeline_core::editor::EditorState;
    let track = |c_at: i64| {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 200);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 40, 45, 20).at_rate(0x8000), Clip::new(a, 0, 10, c_at)];
        tl.validate().unwrap();
        tl
    };
    let tl = track(34);
    assert_eq!(tl.tracks[0].clips[0].len(), 10);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 47).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[0].end(), 34);
    let tl = track(33);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::OffGrid))); // STRIARATEOFFGRIDTEXT (SR9848): was Rate
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striafillgaprate: 0.5x gap 4 -> end 34; gap 3 refused {}", EditError::OffGrid);
}

/// A reversed 1x clip B 40..50@20 (A ends 10, C @40) shows `src_in` at its end: `fill-gap` lowers `src_in` by 10 (start
/// stays 20, end 40), where the parent's `trim_out` grew it back over A's gap; `fill-gap-before` raises `src_out` by 10
/// (end stays 30, start 10).
#[test]
fn striafillgaprate_reversed_clip_grows_the_gap_side() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 50, 20).reversed(true), Clip::new(a, 0, 10, 40)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 30).unwrap(), 1));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[0].clips[1].end()), (20, 40));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap-before"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 60).unwrap(), 1));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[0].clips[1].end()), (10, 30));
    println!("striafillgaprate: reversed fill-gap -> 20..40, fill-gap-before -> 10..30");
}

/// `fill-gaps` over the fast track fills A (1x) and the 2x B in ONE commit: 2 gaps filled, none skipped.
#[test]
fn striafillgaprate_walk_counts_the_rated_clip() {
    use timeline_core::editor::EditorState;
    let tl = striafillgaprate_fast_track();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.fill_gaps(), Ok((2, 0)));
    assert_eq!((st.timeline.tracks[0].clips[0].end(), st.timeline.tracks[0].clips[1].end(), st.undo_depth()), (20, 50, 1));
    println!("striafillgaprate: fill-gaps -> 2 gaps filled over a 2x clip");
}

// ---- STRIARATEOFFGRIDTEXT (LEDGER SR9848): an off-grid fill reads its own refusal text (named tail block) ----

/// SR9845's 0.5x B 40..45@20 with C at 33 (a 3-tick gap, no source span): `fill-gap` refuses `OffGrid`, nothing changes,
/// and the row both faces show (`refusal_note`) names the split source frame, not a bad rate.
#[test]
fn striarateoffgridtext_fill_face_text() {
    use timeline_core::editor::{refusal_note, EditorState};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 40, 45, 20).at_rate(0x8000), Clip::new(a, 0, 10, 33)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let e = st.verb("fill-gap").unwrap().unwrap_err();
    assert_eq!(e, EditError::OffGrid);
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    assert_eq!(refusal_note("fill-gap", &e), "fill-gap: the cut would split a source frame of a speed-changed clip; move it by a frame or change the speed");
    println!("striarateoffgridtext: {}", refusal_note("fill-gap", &e));
}

// ---- STRIACLIPDURSTEPRIPPLE (LEDGER SR9878): the ripple form of the duration steps (named tail block) ----

/// On V1's A[0,10)@0, B[20,30)@10 with A selected: `duration+ ripple` grows A by one tick and B follows to 11, ONE undo
/// step; the plain `duration+` then runs A into B and is refused whole; `duration- ripple` puts both back; a word other
/// than `ripple` after the step word is `DurationStep`, unchanged, and its text names both forms.
#[test]
fn striaclipdurstepripple_step_ripple_pushes_track() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("duration+ ripple"), Some(Err(EditError::NoClip)), "nothing selected");
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("duration+ ripple"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "one commit");
    let (a, b) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[0].clips[1]);
    assert_eq!(((a.src_in, a.src_out, a.at), (b.src_in, b.src_out, b.at)), ((0, 11, 0), (20, 30, 11)));
    let before = st.timeline.clone();
    assert_eq!(st.verb("duration+"), Some(Err(EditError::Overlap)), "the plain step still stops at B");
    assert_eq!(st.timeline, before, "refused whole");
    assert_eq!(st.verb("duration- ripple"), Some(Ok(())));
    assert_eq!(st.timeline, tl, "A and B back");
    let before = st.timeline.clone();
    let d1 = st.undo_depth();
    assert_eq!(st.verb("duration+ sideways"), Some(Err(EditError::DurationStep)));
    assert_eq!(st.verb("duration- ripple ripple"), Some(Err(EditError::DurationStep)));
    assert_eq!((&st.timeline, st.undo_depth()), (&before, d1), "unchanged, no commit");
    assert_eq!(EditError::DurationStep.to_string(), "a duration step is duration- or duration+, alone or with ripple");
    println!("striaclipdurstepripple: duration+ ripple moves B to 11; duration+ sideways refused by name");
}

/// Two picks on one track: A[0,10)@0, B[20,30)@10, C[50,60)@30 with A and B selected. `duration+ ripple` grows A and B
/// by one tick each as ONE undo step; B moves by A's change (to 11) and C by the summed change (to 32), so the walk's
/// running value is pinned; undo puts all three back.
#[test]
fn striaclipdurstepripple_two_picks_sum_on_one_track() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.push(Clip::new(a, 50, 60, 30));
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("duration+ ripple"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1, "one commit for both picks");
    let c: Vec<(i64, i64, i64)> = st.timeline.tracks[0].clips.iter().map(|c| (c.src_in, c.src_out, c.at)).collect();
    assert_eq!(c, vec![(0, 11, 0), (20, 31, 11), (50, 60, 32)]);
    assert!(st.undo());
    assert_eq!(st.timeline, tl, "one undo step puts all three back");
    println!("striaclipdurstepripple: two picks +1 each, C moves by 2 to {:?}", c[2]);
}

// ---- STRIACLIPDURATIONRATE (LEDGER SR9850): a rated or reversed clip set by its timeline out edge (named tail block) ----

/// A 1x 0..10@0, B 40..60@20 at 2x (len 10, end 30), C 0..10@50, source 200.
fn striaclipdurationrate_fast_track() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 60, 20).at_rate(0x2_0000), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    tl
}

/// The 2x clip B at 15 timeline ticks takes 30 source ticks (src_out 70, end 35; the parent gave src_out 55, end 27);
/// with ripple C moves by 5; past C it is `Overlap`. The 1x clip A is pinned to the parent's `trim_out(src_in + len)`,
/// and a set of both is one running value.
#[test]
fn striaclipdurationrate_fast_clip_by_timeline_ticks() {
    let tl = striaclipdurationrate_fast_track();
    let s = tl.set_duration(&[(0, 1)], 15, false).unwrap();
    let b = s.tracks[0].clips[1];
    assert_eq!((b.src_in, b.src_out, b.at, b.end(), b.len()), (40, 70, 20, 35, 15));
    assert_eq!(s.tracks[0].clips[2], tl.tracks[0].clips[2], "C untouched");
    let r = tl.set_duration(&[(0, 1)], 15, true).unwrap();
    assert_eq!((r.tracks[0].clips[1].end(), r.tracks[0].clips[2].at), (35, 55), "the ripple moves C by 5");
    assert_eq!(tl.set_duration(&[(0, 1)], 31, false), Err(EditError::Overlap));
    assert_eq!(tl.set_duration(&[(0, 0)], 8, false), tl.trim_out(0, 0, 8), "1x forward: the parent's trim");
    let both = tl.set_duration(&[(0, 0), (0, 1)], 8, false).unwrap();
    let (a, b) = (both.tracks[0].clips[0], both.tracks[0].clips[1]);
    assert_eq!(((a.src_out, a.end()), (b.src_out, b.end())), ((8, 8), (56, 28)));
    println!("striaclipdurationrate: 2x 15 -> src_out 70 end 35; ripple C @55; both 8");
}

/// A 0.5x clip 0..10@0 (len 20): 24 ticks take 12 source ticks; 21 has no source span (off the 0.5x grid) and is refused
/// `Rate`, nothing changed. `duration+` steps to the next frame-grid length, 22 (src_out 11), one commit
/// (STRIACLIPDURATIONSTEPRATE SR9854).
#[test]
fn striaclipdurationrate_slow_clip_on_and_off_grid() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0).at_rate(0x8000)];
    tl.validate().unwrap();
    assert_eq!(tl.tracks[0].clips[0].len(), 20);
    let s = tl.set_duration(&[(0, 0)], 24, false).unwrap();
    assert_eq!((s.tracks[0].clips[0].src_out, s.tracks[0].clips[0].len()), (12, 24));
    assert_eq!(tl.set_duration(&[(0, 0)], 21, false), Err(EditError::OffGrid));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration 21"), Some(Err(EditError::OffGrid)));
    assert_eq!(st.verb("duration+"), Some(Ok(())), "the next frame-grid length");
    assert_eq!((st.timeline.tracks[0].clips[0].src_out, st.undo_depth()), (11, 1));
    println!("striaclipdurationrate: 0.5x 24 -> src_out 12; 21 refused {}; duration+ -> 22", EditError::OffGrid);
}

/// A reversed clip shows `src_in` at its end, so its length moves `src_in` and keeps `at` (the parent's `trim_out` moved
/// its start): 1x 10..20@0 at 6 is 14..20@0; with ripple at 15 (5..20) C moves 30 -> 35; a reversed 2x 40..60@20 at 15
/// takes 30 source ticks, 30..60@20, end 35.
#[test]
fn striaclipdurationrate_reversed_clip_by_its_end() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 0).reversed(true), Clip::new(a, 0, 10, 30)];
    tl.validate().unwrap();
    let s = tl.set_duration(&[(0, 0)], 6, false).unwrap();
    let c = s.tracks[0].clips[0];
    assert_eq!((c.src_in, c.src_out, c.at, c.end()), (14, 20, 0, 6));
    assert_eq!(Ok(s), tl.trim_in(0, 0, 14));
    let r = tl.set_duration(&[(0, 0)], 15, true).unwrap();
    let c = r.tracks[0].clips[0];
    assert_eq!((c.src_in, c.src_out, c.at, c.end(), r.tracks[0].clips[1].at), (5, 20, 0, 15, 35));
    let mut fast = Timeline::new(25);
    let a = fast.add_source("A", 200);
    fast.add_track(Kind::Video);
    fast.tracks[0].clips = vec![Clip::new(a, 40, 60, 20).at_rate(0x2_0000).reversed(true)];
    fast.validate().unwrap();
    let f = fast.set_duration(&[(0, 0)], 15, false).unwrap();
    let c = f.tracks[0].clips[0];
    assert_eq!((c.src_in, c.src_out, c.at, c.end()), (30, 60, 20, 35));
    println!("striaclipdurationrate: reversed 1x 6 -> 14..20@0; ripple 15 -> C @35; reversed 2x 15 -> 30..60@20");
}

/// The editor words on the 2x clip: `duration 15` is ONE undo step; `duration+` is len 11 (src_out 62), one commit.
#[test]
fn striaclipdurationrate_editor_words_one_commit() {
    use timeline_core::editor::EditorState;
    let tl = striaclipdurationrate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("duration 15"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.set_duration(&[(0, 1)], 15, false).unwrap(), 1));
    assert_eq!(st.selected().map(|c| c.len()), Some(15));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| (c.len(), c.src_out)), st.undo_depth()), (Some((11, 62)), 1));
    println!("striaclipdurationrate: duration 15 one commit; duration+ -> 11");
}

// ---- STRIACLIPDURATIONSTEPRATE (LEDGER SR9854): a slow clip's duration step to the next frame-grid length (named tail block) ----

/// One video track holding `clip` (source A, 200 ticks), validated.
fn striaclipdurationsteprate_one(clip: impl Fn(SourceId) -> Clip) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 200);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![clip(a)];
    tl.validate().unwrap();
    tl
}

/// The parent's 0.5x clip 0..10@0 (len 20): `duration+` is len 22 (src_out 11), one undo step, and the note words it;
/// `duration-` twice from there is len 18 (src_out 9); a 0.5x clip 0..1 (len 2) cannot step below one source frame:
/// `duration-` is `Duration`, unchanged, no undo step.
#[test]
fn striaclipdurationsteprate_slow_steps_on_grid() {
    use timeline_core::editor::EditorState;
    let tl = striaclipdurationsteprate_one(|a| Clip::new(a, 0, 10, 0).at_rate(0x8000));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| (c.src_out, c.len())), st.undo_depth()), (Some((11, 22)), 1));
    assert_eq!(st.duration_note().as_deref(), Some("duration: 22 (00:00:00:22)"));
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!((st.selected().map(|c| (c.src_out, c.len())), st.undo_depth()), (Some((9, 18)), 3));
    let one = striaclipdurationsteprate_one(|a| Clip::new(a, 0, 1, 0).at_rate(0x8000));
    assert_eq!(one.tracks[0].clips[0].len(), 2);
    let mut st = EditorState::new(one.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration-"), Some(Err(EditError::Duration)), "below one source frame");
    assert_eq!((&st.timeline, st.undo_depth()), (&one, 0));
    println!("striaclipdurationsteprate: 0.5x 20 -> 22 -> 18; 0..1 duration- refused {}", EditError::Duration);
}

/// At 0.4x (0x6666) 0..10 is len 26; `duration+` is len 28 (src_out 11), never `Rate`.
#[test]
fn striaclipdurationsteprate_odd_slow_rate() {
    use timeline_core::editor::EditorState;
    let tl = striaclipdurationsteprate_one(|a| Clip::new(a, 0, 10, 0).at_rate(0x6666));
    assert_eq!(tl.tracks[0].clips[0].len(), 26);
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.src_out, c.len())), Some((11, 28)));
    println!("striaclipdurationsteprate: 0.4x 26 -> 28");
}

/// A reversed 0.5x clip 10..20@0 (len 20) steps on the side the parent's `rated_duration` picks (its start shows
/// `src_out`, its end `src_in`): `duration+` is 9..20@0 len 22, `duration-` from the original 11..20@0 len 18.
#[test]
fn striaclipdurationsteprate_reversed_slow() {
    use timeline_core::editor::EditorState;
    let tl = striaclipdurationsteprate_one(|a| Clip::new(a, 10, 20, 0).at_rate(0x8000).reversed(true));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.src_in, c.src_out, c.at, c.len())), Some((9, 20, 0, 22)));
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.src_in, c.src_out, c.at, c.len())), Some((11, 20, 0, 18)));
    println!("striaclipdurationsteprate: reversed 0.5x 20 -> 9..20 (22) / 11..20 (18)");
}

/// At 1x and faster the step stays one tick: on the parent's fast track the 2x clip B `duration+` is len 11 (src_out 62)
/// and the 1x clip A `duration-` is the parent's `trim_out(0, 0, 9)`; a reversed 1x clip 10..20@0 `duration-` is 11..20@0.
#[test]
fn striaclipdurationsteprate_one_tick_pinned() {
    use timeline_core::editor::EditorState;
    let tl = striaclipdurationrate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("duration+"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.len(), c.src_out)), Some((11, 62)));
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!(st.timeline, tl.trim_out(0, 0, 9).unwrap());
    let rev = striaclipdurationsteprate_one(|a| Clip::new(a, 10, 20, 0).reversed(true));
    let mut st = EditorState::new(rev);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration-"), Some(Ok(())));
    assert_eq!(st.selected().map(|c| (c.src_in, c.src_out, c.at, c.len())), Some((11, 20, 0, 9)));
    println!("striaclipdurationsteprate: 2x 10 -> 11; 1x 10 -> 9; reversed 1x 10 -> 9");
}

// ---- STRIAFILLGAPPARTIALRATE (LEDGER SR9849): partial fills measure the room in timeline ticks at the clip's rate (named tail block) ----

/// A 1x 0..10@0, B 40..60@20 at 2x (len 10, end 30), C 0..10@50, source 71 (B has 11 source ticks after its out point).
fn striafillgappartialrate_fast_track() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 71);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 60, 20).at_rate(0x2_0000), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    tl
}

/// The 2x clip B: `fill-gap partial` covers 5 of the 20 timeline ticks (10 source ticks; the 11th, half a tick, unused)
/// and ends at 35, one undo step, where the parent asked for 22 source ticks and was refused `OutOfSource`;
/// `fill-gap-before partial` has room for the whole gap (the bare word's fill); the 1x clip A keeps the parent's trim.
#[test]
fn striafillgappartialrate_fast_clip() {
    use timeline_core::editor::EditorState;
    let tl = striafillgappartialrate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 70).unwrap(), 1));
    assert_eq!(st.timeline.tracks[0].clips[1].end(), 35);
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap-before partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 20).unwrap(), 1));
    assert!(st.undo());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 20).unwrap(), 1), "1x forward: the parent's fill");
    println!("striafillgappartialrate: 2x fill-gap partial -> end 35; before -> whole; 1x the parent's");
}

/// B 40..45@20 at 0.5x (len 10), C @40: a source of 48 fills to its end (B ends 36; the parent's 3-tick clamp was off
/// the grid, `Rate`), a source of 49 to 38 (the parent stopped at 34); with room to spare a 3-tick gap fills its 2
/// on-grid ticks (B ends 32; the bare word refuses `Rate`); a 1-tick gap is under one grid step and is refused `Rate`.
#[test]
fn striafillgappartialrate_slow_clip() {
    use timeline_core::editor::EditorState;
    let track = |d: i64, c_at: i64| {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", d);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 40, 45, 20).at_rate(0x8000), Clip::new(a, 0, 10, c_at)];
        tl.validate().unwrap();
        tl
    };
    for (d, c_at, src_out, end) in [(48, 40, 48, 36), (49, 40, 49, 38), (200, 33, 46, 32)] {
        let tl = track(d, c_at);
        let mut st = EditorState::new(tl.clone());
        st.select(0, 0).unwrap();
        assert_eq!(st.verb("fill-gap partial"), Some(Ok(())), "source {d}, C at {c_at}");
        assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, src_out).unwrap(), 1), "source {d}, C at {c_at}");
        assert_eq!(st.timeline.tracks[0].clips[0].end(), end);
    }
    let tl = track(200, 33);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::OffGrid)), "the bare word stays the parent's");
    let tl = track(200, 31);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap partial"), Some(Err(EditError::OffGrid)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striafillgappartialrate: 0.5x partial -> ends 36, 38, 32; gap 1 refused {}", EditError::OffGrid);
}

/// A reversed 1x B 4..14@20 (A 0..10@0, C 0..10@40, source 16): its timeline end shows `src_in` (4 ticks of room), its
/// start shows `src_out` (2 ticks). `fill-gap partial` lowers `src_in` to 0 (B 20..34; the parent read the 2 ticks after
/// `src_out`); `fill-gap-before partial` raises `src_out` to 16 (B 18..30; the parent read `src_in`'s 4 and was refused).
#[test]
fn striafillgappartialrate_reversed_clip() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 16);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 4, 14, 20).reversed(true), Clip::new(a, 0, 10, 40)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 0).unwrap(), 1));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[0].clips[1].end()), (20, 34));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap-before partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 1, 16).unwrap(), 1));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.timeline.tracks[0].clips[1].end()), (18, 30));
    println!("striafillgappartialrate: reversed partial -> 20..34, before -> 18..30");
}

/// The walks over the fast track: `fill-gaps partial` fills A whole and B in part, one commit (the parent skipped B:
/// `(1, 0, 1)`); the face's word gives the same timeline; `fill-gaps-before partial` fills B whole, skips C (no source
/// before its in point, 1x: refused) and passes A at tick 0 uncounted.
#[test]
fn striafillgappartialrate_walk_counts() {
    use timeline_core::editor::{Edge, EditorState, fill_gaps_note_parts};
    let tl = striafillgappartialrate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.fill_gaps_with(Edge::Out, true), Ok((1, 1, 0)));
    assert_eq!((st.timeline.tracks[0].clips[0].end(), st.timeline.tracks[0].clips[1].end(), st.undo_depth()), (20, 35, 1));
    let walked = st.timeline.clone();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gaps partial"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (walked, 1));
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.fill_gaps_with(Edge::In, true), Ok((1, 0, 1)));
    assert_eq!((st.timeline.tracks[0].clips[1].at, st.undo_depth()), (10, 1));
    println!("striafillgappartialrate: {}", fill_gaps_note_parts("fill-gaps", 1, 1, 0));
}

// ---- STRIACLIPDURNOTEALL (LEDGER SR9818): the selection's clip lengths, the walk the length note words (named tail block) ----

/// `selection_lens` is every selected clip's length in set order (empty with nothing selected); `duration_note` words the
/// same walk; reading it pushes no undo step.
#[test]
fn striaclipdurnoteall_selection_lens() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    assert_eq!(st.selection_lens(), Vec::<i64>::new());
    st.select(0, 0).unwrap();
    assert_eq!(st.selection_lens(), vec![10]);
    st.select_add(0, 1).unwrap();
    assert_eq!(st.selection_lens(), vec![10, 10]);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("duration 4"), Some(Ok(())));
    st.select_add(0, 1).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.selection_lens(), vec![4, 10]);
    assert_eq!(st.duration_note().as_deref(), Some("duration: 4..10 on 2 clips"));
    assert_eq!(st.undo_depth(), d0, "a read");
    println!("striaclipdurnoteall: selection_lens [] / [10] / [10, 10] / [4, 10]");
}

// ---- STRIACLIPHEALRATE (LEDGER SR9851): heal at any rate and either direction, the exact inverse of the cut (named tail block) ----

/// V1's A[0,10)@0 reversed, split at 4 (head A[6,10)@0, tail A[0,6)@4), heals back to itself; the reversed pair laid
/// forward-continuing, A[0,4)@0 + A[4,10)@4 (shows 3..0 then 9..4), is no through edit and is refused `Heal`.
#[test]
fn striacliphealrate_reversed_split_heals() {
    let (mut tl, a, _) = base();
    tl.tracks[0].clips[0] = Clip::new(a, 0, 10, 0).reversed(true);
    tl.validate().unwrap();
    let cut = tl.split(0, 4).unwrap();
    assert_eq!((cut.tracks[0].clips[0].src_in, cut.tracks[0].clips[1].src_out), (6, 6), "a reversed split continues at b.src_out == a.src_in");
    assert!(cut.through(0, 0));
    assert_eq!(cut.heal(0, 0).unwrap(), tl, "heal undoes a reversed split");
    let mut wrong = tl.clone();
    wrong.tracks[0].clips = vec![Clip::new(a, 0, 4, 0).reversed(true), Clip::new(a, 4, 10, 4).reversed(true)];
    wrong.validate().unwrap();
    assert!(!wrong.through(0, 0));
    assert_eq!(wrong.heal(0, 0), Err(EditError::Heal), "a reversed pair continuing forward");
    println!("striacliphealrate: reversed split(4) heals; the forward-continuing reversed pair refused");
}

/// V1's A[0,10)@0 at 2x (len 5), split at 2, heals back to itself. Refused `Heal`: the 2x pair A[0,3)@0 + A[3,10)@2
/// (len 2 + 4, the joined A[0,10) len 5: it healed short before), and the 1.5x pair A[0,2)@0 + A[2,5)@2 (len 2 + 2,
/// joined len 4: equal, but the cut of the joined clip at 2 is A[0,3), so the tail's ticks would shift by one).
#[test]
fn striacliphealrate_rated_split_heals_rounding_refused() {
    let (mut tl, a, _) = base();
    tl.tracks[0].clips[0] = Clip::new(a, 0, 10, 0).at_rate(0x2_0000);
    tl.validate().unwrap();
    let cut = tl.split(0, 2).unwrap();
    assert!(cut.through(0, 0));
    assert_eq!(cut.heal(0, 0).unwrap(), tl, "heal undoes a rated split");
    let mut short = tl.clone();
    short.tracks[0].clips = vec![Clip::new(a, 0, 3, 0).at_rate(0x2_0000), Clip::new(a, 3, 10, 2).at_rate(0x2_0000)];
    short.validate().unwrap();
    assert_eq!((short.tracks[0].clips[0].len(), short.tracks[0].clips[1].len(), Clip::new(a, 0, 10, 0).at_rate(0x2_0000).len()), (2, 4, 5));
    assert!(!short.through(0, 0));
    assert_eq!(short.heal(0, 0), Err(EditError::Heal), "the joined len misses the halves' sum");
    let mut shifted = tl.clone();
    shifted.tracks[0].clips = vec![Clip::new(a, 0, 2, 0).at_rate(0x1_8000), Clip::new(a, 2, 5, 2).at_rate(0x1_8000)];
    shifted.validate().unwrap();
    assert_eq!((shifted.tracks[0].clips[0].len(), shifted.tracks[0].clips[1].len(), Clip::new(a, 0, 5, 0).at_rate(0x1_8000).len()), (2, 2, 4), "equal length");
    assert!(!shifted.through(0, 0));
    assert_eq!(shifted.heal(0, 0), Err(EditError::Heal), "equal length, the tail's ticks shifted");
    println!("striacliphealrate: 2x split(2) heals; a short join and an equal-length shifted join refused");
}

/// The bare `heal` word over V1's reversed A split at 4: one commit, the original clip, one undo step.
#[test]
fn striacliphealrate_heal_word_over_a_reversed_split() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[0].clips[0] = Clip::new(a, 0, 10, 0).reversed(true);
    let cut = tl.split(0, 4).unwrap();
    let mut st = EditorState::new(cut.clone());
    assert_eq!(st.verb("heal"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 1));
    assert!(st.undo());
    assert_eq!(st.timeline, cut);
    println!("striacliphealrate: bare heal over a reversed split, one undo step");
}

// ---- STRIAALIGNLINKED (LEDGER SR9832): linked mates ride their leader's align delta (named tail block) ----

/// V1 (0), V2 (1), A1 (2): V1 [20, 30) linked (group 1) to the longer A1 [20, 34); V2 [50, 60) unlinked.
fn striaalignlinked_pair() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 20)];
    tl.tracks[1].clips = vec![Clip::new(a, 50, 60, 50)];
    tl.tracks[2].clips = vec![Clip::new(a, 0, 14, 20)];
    tl.validate().unwrap();
    tl.set_group(&[(0, 0), (2, 0)], 1).unwrap()
}

/// The pair moves by its leader's (V1's) delta under align-end, align-end-here and align-here, the A1 mate's offset kept
/// (before: each member to its own anchor, A1 at 46 / 42), ONE undo step each; after `alone` the mate stays.
#[test]
fn striaalignlinked_mates_ride() {
    let tl = striaalignlinked_pair();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(0, 0), (1, 0), (2, 0)]));
    assert_eq!(st.verb("align-end"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[2].clips[0].at), (50, 50), "V1 ends at 60, A1 rides +30");
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.set, vec![(0, 0), (1, 0), (2, 0)]);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(56);
    assert_eq!(st.playhead, 56);
    assert_eq!(st.verb("align-end-here"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[2].clips[0].at), (46, 46), "V1 ends at 56, A1 rides +26");
    assert_eq!(st.undo_depth(), 1);
    st.seek(0);
    assert_eq!(st.verb("align-here"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[2].clips[0].at), (0, 0));
    assert_eq!(st.undo_depth(), 2);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    st.seek(5);
    assert_eq!(st.verb("align-here"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].at, st.timeline.tracks[2].clips[0].at), (5, 20), "a mate out of the set stays");
}

/// Two linked V1 / A1 pairs: `butt` leads with BOTH V1 clips on one track (the primary's landing first in the op's list),
/// so the zip pairs V1's leaders in idx order with V1's landings in `at` order: the second pair moves -20 and its A1 mate
/// rides to 10 (before: butted to the shorter first A1 clip's end, 6). A rider that would land on its track's other clip
/// refuses the whole word `Overlap`, nothing committed.
#[test]
fn striaalignlinked_butt_pairs() {
    let pairs = |first_a: i64| {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 100);
        tl.add_track(Kind::Video);
        tl.add_track(Kind::Audio);
        tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, 30)];
        tl.tracks[1].clips = vec![Clip::new(a, 0, first_a, 0), Clip::new(a, 20, 26, 30)];
        tl.validate().unwrap();
        tl.set_group(&[(0, 0), (1, 0)], 1).unwrap().set_group(&[(0, 1), (1, 1)], 2).unwrap()
    };
    let tl = pairs(6);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((0, 1)), vec![(0, 0), (0, 1), (1, 0), (1, 1)]));
    assert_eq!(st.verb("butt"), Some(Ok(())));
    let ats = |t: &Timeline, k: usize| t.tracks[k].clips.iter().map(|c| c.at).collect::<Vec<_>>();
    assert_eq!((ats(&st.timeline, 0), ats(&st.timeline, 1)), (vec![0, 10], vec![0, 10]));
    assert_eq!((st.undo_depth(), st.selection), (1, Some((0, 1))));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (1, 0), (1, 1)], "the unmoved A1 mate stays in the set");
    let tl = pairs(14);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!(st.verb("butt"), Some(Err(EditError::Overlap)), "A1's second clip at 10 would overlap [0, 14)");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

/// align-start: the primary's out-of-sync mate and the mate of a pick on the primary's track stay (their groups are left
/// out whole; before: both moved to 40 on A1 and the word was refused `Overlap`); the unlinked V2 pick aligns. A lone
/// selected pair is the unchanged value: no step.
#[test]
fn striaalignlinked_primary_group_stays() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 20, 30, 0), Clip::new(a, 0, 10, 40)];
    tl.tracks[1].clips = vec![Clip::new(a, 50, 60, 10)];
    tl.tracks[2].clips = vec![Clip::new(a, 20, 30, 0), Clip::new(a, 0, 10, 42)];
    tl.validate().unwrap();
    let tl = tl.set_group(&[(0, 1), (2, 1)], 1).unwrap().set_group(&[(0, 0), (2, 0)], 2).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.select_add(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    assert_eq!((st.selection, st.set.len()), (Some((0, 1)), 5));
    assert_eq!(st.verb("align-start"), Some(Ok(())));
    let ats = |t: &Timeline, k: usize| t.tracks[k].clips.iter().map(|c| c.at).collect::<Vec<_>>();
    assert_eq!((ats(&st.timeline, 0), ats(&st.timeline, 1), ats(&st.timeline, 2)), (vec![0, 40], vec![40], vec![0, 42]));
    assert_eq!(st.undo_depth(), 1);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1), (2, 1)]);
    assert_eq!(st.verb("align-start"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0), "the pair alone: nothing to align, no step");
}

// ---- STRIAALIGNLINKEDCROSS (LEDGER SR9863): two riders on one track pass each other (named tail block) ----

/// V1 (0) [0, 10) linked (group 1) to A1 (2) [0, 10); V2 (1) [20, 50) linked (group 2) to A1's second clip at `at2`.
fn striaalignlinkedcross_tl(at2: i64) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[1].clips = vec![Clip::new(a, 20, 50, 20)];
    tl.tracks[2].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 30, at2)];
    tl.validate().unwrap();
    tl.set_group(&[(0, 0), (2, 0)], 1).unwrap().set_group(&[(1, 0), (2, 1)], 2).unwrap()
}

/// align-end-here at 30: V1 rides +20, V2 -20, so A1's riders [0, 10) +20 and [20, 30) -20 must pass each other (before:
/// refused `Overlap` by the one-at-a-time walk); now both land, the A1 clips swapped, ONE undo step.
#[test]
fn striaalignlinkedcross_riders_pass() {
    let tl = striaalignlinkedcross_tl(20);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(0, 0), (1, 0), (2, 0), (2, 1)]));
    st.seek(30);
    assert_eq!(st.verb("align-end-here"), Some(Ok(())));
    let t = &st.timeline;
    assert_eq!((t.tracks[0].clips[0].at, t.tracks[1].clips[0].at), (20, 0), "the leaders end at the playhead");
    let a1: Vec<(i64, u32, i64)> = t.tracks[2].clips.iter().map(|c| (c.at, c.group, c.src_in)).collect();
    assert_eq!(a1, vec![(0, 2, 20), (20, 1, 0)], "the riders passed each other");
    assert_eq!(st.undo_depth(), 1);
}

/// A true end-state collision still refuses: A1's group-2 rider at [40, 50) lands -20 on [20, 30), where the group-1 rider
/// lands +20: `Overlap`, whole; the park leaves nothing behind (the timeline is the caller's, no step).
#[test]
fn striaalignlinkedcross_true_collision_refused() {
    let tl = striaalignlinkedcross_tl(40);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    st.seek(30);
    assert_eq!(st.verb("align-end-here"), Some(Err(EditError::Overlap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

// ---- STRIAALIGNLEADCROSS (LEDGER SR9872): a leader into a rider's old spot, the op retried with the riders parked (named tail block) ----

/// V1 (0) at `v1` linked (group 1) to A1 (2) [20, 30); V2 (1) [20, 30) and A1's [50, 60) unlinked.
fn striaalignleadcross_tl(v1: i64) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, v1)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 20)];
    tl.tracks[2].clips = vec![Clip::new(a, 0, 10, 20), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    tl.set_group(&[(0, 0), (2, 0)], 1).unwrap()
}

/// align-start to V2: the A1 pick lands at 20 where V1's rider sat (before: refused `Overlap` by the op), the rider
/// rides V1's +20 to 40; ONE undo step, the primary kept.
#[test]
fn striaalignleadcross_leader_into_rider_spot() {
    let tl = striaalignleadcross_tl(0);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(2, 1).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(0, 0), (1, 0), (2, 0), (2, 1)]));
    assert_eq!(st.verb("align-start"), Some(Ok(())));
    let t = &st.timeline;
    assert_eq!(t.tracks[0].clips[0].at, 20, "V1 starts at the primary's start");
    let a1: Vec<(i64, u32)> = t.tracks[2].clips.iter().map(|c| (c.at, c.group)).collect();
    assert_eq!(a1, vec![(20, 0), (40, 1)], "the leader took the rider's old spot, the rider rode +20");
    assert_eq!((st.undo_depth(), st.selection), (1, Some((1, 0))));
}

/// V1 already at 20, so its rider does not move: the A1 pick still lands on it, a true end-state collision: `Overlap`,
/// whole; the retry's park leaves nothing behind (no step).
#[test]
fn striaalignleadcross_still_rider_refused() {
    let tl = striaalignleadcross_tl(20);
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(2, 1).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!(st.verb("align-start"), Some(Err(EditError::Overlap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

/// `butt` with a rider BETWEEN its two A1 picks: the between-picks rule still refuses `Overlap` (no retry), no step.
#[test]
fn striaalignleadcross_butt_between_kept() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 20)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 20), Clip::new(a, 0, 10, 40)];
    tl.validate().unwrap();
    let tl = tl.set_group(&[(0, 0), (1, 1)], 1).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.select_add(1, 2).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.set, vec![(0, 0), (1, 0), (1, 1), (1, 2)]);
    assert_eq!(st.verb("butt"), Some(Err(EditError::Overlap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

/// The no-retry road: a word whose op succeeds gives the op's value with the rider moved by its leader's delta and the
/// op's landings followed by the rider's, as before this block (SR9832's pair under align-end to V2).
#[test]
fn striaalignleadcross_no_retry_same() {
    let tl = striaalignlinked_pair();
    let (op_tl, op_l) = tl.align_to((1, 0), &[(0, 0), (1, 0)], true).unwrap();
    assert_eq!(op_l, vec![(0, 50)]);
    let mut want = op_tl.clone();
    want.tracks[2].clips[0].at = 50;
    let got = tl.align_ride(&[(0, 0), (1, 0), (2, 0)], Some((1, 0)), true, |t, p| t.align_to((1, 0), p, true)).unwrap();
    assert_eq!(got, (want, vec![(0, 50), (2, 50)]));
}

// ---- STRIAALIGNLEADAHEAD (LEDGER SR9886): a rider ahead of the primary, the retry taken (named tail block) ----

/// V1 X (0) at `x` linked (group 1) to A1 R [25, 35) (ahead of the primary); A1 P [50, 60) unlinked. X selected (R joins),
/// then P added as the primary.
fn striaalignleadahead_st(x: i64) -> (Timeline, timeline_core::editor::EditorState) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, x)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 25), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    let tl = tl.set_group(&[(0, 0), (1, 0)], 1).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(0, 0), (1, 0), (1, 1)]));
    (tl, st)
}

/// align-here at 20 and align-end-here at 30: P lands on R's old spot (before: the retry was refused for a rider ahead of
/// the primary, `Overlap`), R rides X's +20 to 45; ONE undo step, the primary follows P.
#[test]
fn striaalignleadahead_here_rider_ahead() {
    for (word, ph) in [("align-here", 20), ("align-end-here", 30)] {
        let (_, mut st) = striaalignleadahead_st(0);
        st.seek(ph);
        assert_eq!(st.verb(word), Some(Ok(())), "{word}");
        let t = &st.timeline;
        assert_eq!(t.tracks[0].clips[0].at, 20, "{word}: X at 20");
        let a1: Vec<(i64, u32)> = t.tracks[1].clips.iter().map(|c| (c.at, c.group)).collect();
        assert_eq!(a1, vec![(20, 0), (45, 1)], "{word}: P took R's old spot, R rode +20");
        assert_eq!((st.undo_depth(), st.selection), (1, Some((1, 0))), "{word}");
    }
}

/// X already at 20, so R does not ride and P still lands on it: a true end-state collision, `Overlap` as before (the
/// retry is taken now and refused), nothing committed.
#[test]
fn striaalignleadahead_ahead_still_refused() {
    let (tl, mut st) = striaalignleadahead_st(20);
    st.seek(20);
    assert_eq!(st.verb("align-here"), Some(Err(EditError::Overlap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
}

/// `butt` with a rider ahead of the primary on its track and no rider between leaders: A1 R [0, 10) (linked to V1 X),
/// L [20, 30), P [50, 60) primary. P butts to 30, R stays (X does not move); `sel` found by position puts P's landing
/// first, so the primary stays on P.
#[test]
fn striaalignleadahead_butt_rider_ahead() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 0, 10, 20), Clip::new(a, 0, 10, 50)];
    tl.validate().unwrap();
    let tl = tl.set_group(&[(0, 0), (1, 0)], 1).unwrap();
    let mut st = timeline_core::editor::EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.select_add(1, 1).unwrap();
    st.select_add(1, 2).unwrap();
    assert_eq!((st.selection, st.set.clone()), (Some((1, 2)), vec![(0, 0), (1, 0), (1, 1), (1, 2)]));
    assert_eq!(st.verb("butt"), Some(Ok(())));
    let ats = |k: usize| st.timeline.tracks[k].clips.iter().map(|c| c.at).collect::<Vec<_>>();
    assert_eq!((ats(0), ats(1)), (vec![0], vec![0, 20, 30]));
    assert_eq!((st.undo_depth(), st.selection), (1, Some((1, 2))));
    assert_eq!(st.set, vec![(0, 0), (1, 0), (1, 1), (1, 2)]);
}

// ---- STRIACLIPSWAPAUDIOPAIR (LEDGER SR9873): a swap keeps the implied fades of the audio tracks it does not move (named tail block) ----

/// SR9265 (d)'s ground (V1 = A1 = A[0,10)@0 | B[20,26)@10 under a dissolve 5 at 10): the model op still parts the
/// derived crossfade (a direct caller), `swap_keeps_fades` names it `SwapFade`, the bare `swap-next` word is refused with
/// no undo step and the timeline kept, and `swap-next sync` carries A1 so the crossfade is back at 6 in one undo step.
#[test]
fn striaclipswapaudiopair_bare_video_swap_refuses_parting() {
    use timeline_core::editor::EditorState;
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let v = g.swap_clips(0, 0).unwrap();
    assert_eq!(v.crossfade_at(1, 1), None, "the model op parts the fade (SR9265 (d))");
    assert_eq!(g.swap_keeps_fades(&v), Err(EditError::SwapFade));
    assert_eq!(g.swap_keeps_fades(&g), Ok(()));
    let mut st = EditorState::new(g.clone());
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::SwapFade)));
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &g), "refused: no undo step, the timeline kept");
    assert_eq!(st.verb("swap-next sync"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline.crossfade_at(1, 1), Some(Crossfade { at: 6, dur: 5, curve: Curve::Linear, partner: Partner::Clip }));
    println!("striaclipswapaudiopair: swap-next -> {}; swap-next sync carries the crossfade to 6", EditError::SwapFade);
}

/// An A1 that pairs with V1's dissolve but does not mirror it (A[0,10)@0 | B[20,30)@10): the sync word moves no audio,
/// so it is refused `SwapFade` too; with A1 empty the bare word carries the dissolve to 6; the text names both sync words.
#[test]
fn striaclipswapaudiopair_unmirrored_sync_refuses_unpaired_passes() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 26, 10)];
    let plain = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert!(g.crossfade_at(1, 1).is_some(), "A1's cut pairs with the dissolve");
    let mut st = EditorState::new(g.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("swap-next sync"), Some(Err(EditError::SwapFade)), "no mirror: the sync word moves no audio");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &g));
    let mut st = EditorState::new(plain.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].at, 6, "no paired audio: the dissolve is carried");
    let text = EditError::SwapFade.to_string();
    assert!(text.contains("swap-next sync") && text.contains("swap-prev sync"), "{text}");
    println!("striaclipswapaudiopair: unmirrored sync refused, unpaired bare swap carried to 6");
}
// ---- STRIACLIPREVERSEAUDIOPAIR (LEDGER SR9885): reverse-order keeps the implied fades of the audio tracks it does not move (named tail block) ----

/// V1 = A[0,10)@0 | B[20,30)@10 | A[40,45)@33 under a dissolve 5 at 10, A1 = A[0,10)@0 | B[20,30)@10 (its cut at 10
/// pairs with the dissolve): the model op mirrors the dissolve to 28 and parts A1's derived crossfade (a direct caller),
/// `swap_keeps_fades` names it `SwapFade`, the `reverse-order` word is refused with no undo step and the timeline and the
/// selection kept; with the transition removed the word reverses the run in one undo step.
#[test]
fn striaclipreverseaudiopair_word_refuses_parting() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert!(g.crossfade_at(1, 1).is_some(), "A1's cut at 10 pairs with the dissolve");
    let r = g.reverse_run(0, 0, 3).unwrap();
    assert_eq!(r.tracks[0].transitions[0].at, 28, "the dissolve mirrors");
    assert_eq!(r.crossfade_at(1, 1), None, "the model op parts the fade");
    assert_eq!(g.swap_keeps_fades(&r), Err(EditError::SwapFade));
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    let (set, sel) = (st.set.clone(), st.selection);
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::SwapFade)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &g), "refused: no undo step, the timeline kept");
    assert_eq!((st.set.clone(), st.selection), (set, sel), "the selection kept");
    let plain = g.remove_transition(0, 10).unwrap();
    let mut st = EditorState::new(plain.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("reverse-order"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (1, &plain.reverse_run(0, 0, 3).unwrap()));
    println!("striaclipreverseaudiopair: reverse-order -> {}; without the transition it reverses", EditError::SwapFade);
}

/// The one `SwapFade` text names the three sync forms (STRIACLIPREVERSESYNC SR9898: `reverse-order sync`); a V1 run with a
/// dissolve and A1 empty still reverses (no audio fade to keep).
#[test]
fn striaclipreverseaudiopair_text_names_both() {
    use timeline_core::editor::EditorState;
    let text = EditError::SwapFade.to_string();
    for w in ["swap-next sync", "swap-prev sync", "reverse-order sync"] { // STRIACLIPREVERSESYNC (SR9898): the one text names three sync forms
        assert!(text.contains(w), "{w} in {text}");
    }
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("reverse-order"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].transitions[0].at, 28, "no paired audio: the dissolve mirrors");
    println!("striaclipreverseaudiopair: the text names both words; unpaired run mirrored");
}

/// On a locked V1 the `reverse-order` word is refused `Locked` (the commit's lock guard, now returned): the timeline and
/// the selection are kept and no undo step is pushed.
#[test]
fn striaclipreverseaudiopair_locked_track_refuses() {
    use timeline_core::editor::EditorState;
    let (mut g, _, _) = swapmore_three();
    g.tracks[0].locked = true;
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    let (set, sel) = (st.set.clone(), st.selection);
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::Locked)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &g), "no undo step, the timeline kept");
    assert_eq!((st.set.clone(), st.selection), (set, sel), "the selection kept");
    println!("striaclipreverseaudiopair: locked V1 -> {}", EditError::Locked);
}
// ---- STRIACLIPREVERSESYNC (LEDGER SR9898): reverse-order sync reverses the mirroring tracks in one op (named tail block) ----

/// V1 = A1 = A[0,10)@0 | B[20,30)@10 | A[40,45)@33 with a dissolve 5 on V1's cut at 10.
fn striaclipreversesync_ground() -> (Timeline, SourceId, SourceId) {
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    (g, a, b)
}

/// The sync reverse is the video reverse then the audio reverse in one op: V1 == A1 == A[40,45)@0 | B@18 | A[0,10)@28, the
/// dissolve at 28 and A1's derived crossfade on the mirrored cut at 28; from A1 the same value; no fade parted
/// (`swap_keeps_fades` Ok); the word `reverse-order sync` is ONE undo step with the primary following its clip, while the
/// bare `reverse-order` stays refused `SwapFade`.
#[test]
fn striaclipreversesync_mirrors_in_one_op() {
    use timeline_core::editor::EditorState;
    let (g, a, b) = striaclipreversesync_ground();
    let s = g.reverse_run_sync(0, 0, 3).unwrap();
    assert_eq!(s, g.reverse_run(0, 0, 3).unwrap().reverse_run(1, 0, 3).unwrap(), "video first, then audio");
    let want = vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 18), Clip::new(a, 0, 10, 28)];
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[0].transitions.iter().map(|x| x.at).collect::<Vec<_>>(), vec![28]);
    assert_eq!(s.crossfade_at(1, 2).map(|x| x.at), Some(28), "the derived crossfade follows its dissolve");
    assert_eq!(g.reverse_run_sync(1, 0, 3).unwrap(), s, "from the audio track: the same value");
    assert_eq!(g.swap_keeps_fades(&s), Ok(()));
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("reverse-order"), Some(Err(EditError::SwapFade)), "the bare word parts the fade");
    assert_eq!(st.undo_depth(), 0);
    assert_eq!(st.verb("reverse-order sync"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline, st.selection), (1, &s, Some((0, 2))));
    assert_eq!(st.verb("reverse-order sync"), Some(Ok(())));
    assert_eq!(st.timeline, g, "and back");
    println!("striaclipreversesync: V1 and A1 reversed in one op, crossfade at 28");
}

/// The audio run's own inner DERIVED crossfade (A1's cut at 10, paired with V1's dissolve) pins the bare reverse of A1
/// (`Swap`); the sync form from A1 moves the picture first and judges the audio on SR9297's probe, so the pin lifts and the
/// value is the one from V1.
#[test]
fn striaclipreversesync_lifts_inner_pin() {
    let (g, _, _) = striaclipreversesync_ground();
    assert!(g.crossfade_at(1, 1).is_some(), "A1's inner cut at 10 pairs with the dissolve");
    assert_eq!(g.reverse_run(1, 0, 3), Err(EditError::Swap), "the bare audio reverse: the derived crossfade pins");
    assert_eq!(g.reverse_run_sync(1, 0, 3), g.reverse_run_sync(0, 0, 3), "the sync form lifts the pin");
    assert!(g.reverse_run_sync(1, 0, 3).is_ok());
    println!("striaclipreversesync: the inner derived pin lifts in sync");
}

/// An A1 that pairs with V1's dissolve but does not mirror the run (A[0,10)@0 | B[20,30)@10): the sync word moves no audio,
/// so it is refused `SwapFade` with no undo step; a partial A1 with nothing paired is left alone; bad indices are the bare
/// op's refusals.
#[test]
fn striaclipreversesync_unmirrored_and_partial() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    let mut p = tl.clone();
    p.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    assert_eq!(p.reverse_run_sync(0, 0, 3), p.reverse_run(0, 0, 3), "a partial mirror is left alone");
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10)];
    let g = tl.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert!(g.crossfade_at(1, 1).is_some(), "A1's cut pairs with the dissolve");
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("reverse-order sync"), Some(Err(EditError::SwapFade)), "no mirror: the sync word moves no audio");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &g));
    assert_eq!(g.reverse_run_sync(5, 0, 2), Err(EditError::NoTrack));
    assert_eq!(g.reverse_run_sync(0, 0, 1), Err(EditError::Swap), "one clip");
    assert_eq!(g.reverse_run_sync(0, 0, 4), Err(EditError::Swap), "past the track");
    println!("striaclipreversesync: unmirrored sync refused, partial mirror alone");
}

// ---- STRIASELECTHEREKINDALONE (LEDGER SR9828): `select-here video|audio alone`, no link mate of the other kind (named tail block) ----

/// V1's clip at 0 linked to an A1 clip at 0: `select-here video` still brings the A1 mate (SR9496 unchanged), the
/// `alone` forms keep only the named kind; no clip of the kind refuses `NoClip` with the selection kept; a bad kind word
/// and the bare `select-here alone` refuse `NotKind`; no edit, no undo step.
#[test]
fn striaselectherekindalone_drops_other_kind_mates() {
    let (mut tl, a, _b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[0].clips[0].group = 1;
    tl.tracks[1].clips[0].group = 1;
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    let doc = st.timeline.clone();
    st.seek(2);
    assert_eq!(st.verb("select-here video"), Some(Ok(())));
    assert_eq!(st.set.clone(), vec![(0, 0), (1, 0)], "the bare kind form still brings the A1 mate");
    assert_eq!(st.verb("select-here video alone"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]), "video alone: no audio mate");
    assert_eq!(st.verb("select-here audio alone"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]), "audio alone: no video mate");
    st.seek(15);
    assert_eq!(st.verb("select-here audio alone"), Some(Err(EditError::NoClip)), "no audio clip at 15");
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]), "the selection kept");
    assert_eq!(st.verb("select-here up alone"), Some(Err(EditError::NotKind)));
    assert_eq!(st.verb("select-here alone"), Some(Err(EditError::NotKind)));
    assert_eq!(st.verb("select-video"), Some(Ok(())), "SR9505 through the same retain");
    assert_eq!(st.set.clone(), vec![(0, 0), (0, 1)]);
    assert_eq!((&st.timeline, st.undo_depth()), (&doc, 0), "a selection word: no edit, no step");
}

// ---- STRIACLIPSATTOP (LEDGER SR9830): the host words that take the shown clip skip an off clip (named tail block) ----

/// M3: with V2's clip off over V1's at the playhead, `mark-clip`, `match_clip` and `Timeline::freeze` take V1's clip,
/// the one the picture shows.
#[test]
fn striaclipsattop_host_words_take_the_shown_clip() {
    let mut tl = Timeline::new(25);
    let (a, b) = (tl.add_source("A", 50), tl.add_source("B", 50));
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 6, 2)];
    tl.tracks[1].clips = vec![Clip { off: true, ..Clip::new(b, 0, 10, 0) }];
    let (_, track) = tl.freeze(3, 2).unwrap();
    assert_eq!(track, 0, "freeze holds V1's frame");
    let mut st = EditorState::new(tl.clone());
    st.seek(3);
    assert_eq!(st.match_clip(), Some(tl.tracks[0].clips[0]), "match takes V1's clip");
    assert_eq!(st.verb("mark-clip"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(2), Some(8)), "mark-clip marks V1's clip");
    println!("striaclipsattop: the host words take the shown clip");
}

// ---- STRIALINKNOTECOUNTUNLINK (LEDGER SR9884): unlink reads linked_count, the one linked rule (named tail block) ----

/// `unlink` commits by SR9394's `linked_count`: an unlinked set commits nothing; a set with two linked clips commits ONE
/// step and leaves every group 0; a second `unlink` commits nothing.
#[test]
fn strialinknotecountunlink_unlink_commits_by_linked_count() {
    let tl = strialinkmore_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.linked_count(), 0, "an unlinked clip");
    assert_eq!(st.verb("unlink"), Some(Ok(())), "nothing linked: no commit");
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 0));
    st.select_add(0, 1).unwrap();
    assert_eq!((st.set.len(), st.linked_count()), (3, 2), "(0, 1) brings its mate (1, 1)");
    assert_eq!(st.verb("unlink"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.linked_count()), (1, 0), "one step, nothing linked");
    assert!(st.timeline.tracks.iter().flat_map(|t| &t.clips).all(|c| c.group == 0), "every group 0");
    assert_eq!(st.verb("unlink"), Some(Ok(())), "again: nothing linked");
    assert_eq!(st.undo_depth(), 1, "no second step");
}

// ---- STRIACLIPREVERSEEDGE (LEDGER SR9844): edge and black records through the run mirror (named tail block) ----

/// A from-black on the run's head and a to-black on its tail stay on their ticks over the new clips, and reversing again
/// is the original; a dissolve on the cut before a run of two stays on that cut, and refuses `Swap` when it is longer
/// than the new incoming clip.
#[test]
fn striaclipreverseedge_edge_transitions_stay_on_the_edges() {
    use timeline_core::{Transition, TransitionKind};
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    let g = g.add_transition_from_black(0, 0, TransitionKind::Dissolve, 5).unwrap().add_transition_to_black(0, 38, TransitionKind::Dissolve, 3).unwrap();
    let r = g.reverse_run(0, 0, 3).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 18), Clip::new(a, 0, 10, 28)]);
    assert_eq!(r.tracks[0].transitions, g.tracks[0].transitions, "the head's from-black at 0 and the tail's to-black at 38 stay");
    assert_eq!(r.reverse_run(0, 0, 3).unwrap(), g, "and reverse back");
    let mut p = tl.clone();
    p.tracks[0].clips = g.tracks[0].clips.clone();
    let p5 = p.add_transition(0, 10, TransitionKind::Dissolve, 5).unwrap();
    let x = p5.tracks[0].transitions[0];
    let r = p5.reverse_run(0, 1, 3).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 45, 10), Clip::new(b, 20, 30, 28)]);
    assert_eq!(r.tracks[0].transitions, vec![Transition { at: 10, ..x }], "the edge cut keeps its dissolve over the new incoming");
    let p6 = p.add_transition(0, 10, TransitionKind::Dissolve, 6).unwrap();
    assert_eq!(p6.reverse_run(0, 1, 3), Err(EditError::Swap), "the new incoming A[40,45) is 5 ticks long");
    println!("striaclipreverseedge: edge records stay at 0 / 38 and at 10");
}

/// An inner from-black travels with its gap: mirrored it ends its clip, so it turns to-black on the mirrored tick and
/// turns back; a to-black whose black would cover the next clip's start refuses `Swap`.
#[test]
fn striaclipreverseedge_inner_black_flips() {
    use timeline_core::{Transition, TransitionKind};
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 14), Clip::new(a, 40, 45, 24)];
    let g4 = g.add_transition_from_black(0, 14, TransitionKind::Dissolve, 4).unwrap();
    let x = g4.tracks[0].transitions[0];
    let r = g4.reverse_run(0, 0, 3).unwrap();
    assert_eq!(r.tracks[0].clips, vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 5), Clip::new(a, 0, 10, 19)]);
    assert_eq!(r.tracks[0].transitions, vec![Transition { at: 15, from_black: false, to_black: true, ..x }], "from-black at 14 is to-black at 15");
    assert_eq!(r.reverse_run(0, 0, 3).unwrap(), g4, "and flips back");
    let g5 = g.add_transition_from_black(0, 14, TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(g5.reverse_run(0, 0, 3), Err(EditError::Swap), "the black 15..20 covers A's start at 19");
    println!("striaclipreverseedge: from-black 14 -> to-black 15");
}

/// On an audio run an explicit crossfade on the edge cut stays on its tick; a DERIVED crossfade there (a video dissolve
/// pairing the same cut) still refuses `Swap` (owed NLE-CLIP-REVERSE-AUDIOPAIR).
#[test]
fn striaclipreverseedge_audio_edge_explicit_rides_derived_refuses() {
    use timeline_core::{Curve, TransitionKind};
    let (tl, a, b) = base();
    let mut h = tl.clone();
    h.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    h.validate().unwrap();
    let g = h.add_audio_xfade(1, 10, 3, Curve::Linear).unwrap();
    let r = g.reverse_run(1, 1, 3).unwrap();
    assert_eq!(r.tracks[1].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(a, 40, 45, 10), Clip::new(b, 20, 30, 15)]);
    assert_eq!(r.audio_xfades, g.audio_xfades, "the explicit crossfade stays at 10");
    let d = h.add_transition(0, 10, TransitionKind::Dissolve, 3).unwrap();
    assert!(d.crossfade_at(1, 1).is_some(), "V1's dissolve pairs A1's cut at 10");
    assert_eq!(d.reverse_run(1, 1, 3), Err(EditError::Swap), "a derived crossfade on the edge head");
    println!("striaclipreverseedge: explicit xfade kept at 10, derived refused");
}
// ---- STRIACLIPSWAPLINKS (LEDGER SR9833, re-cut SR10076): the swap partners picked by clip links (named tail block) ----

/// STRIACLIPSWAPLINKS: `base()` with A1 = V1 linked pairwise (A in group 1, B in group 2) and an UNLINKED tick mirror A2.
fn striaclipswaplinks_base() -> (Timeline, usize, SourceId, SourceId) {
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let k = tl.add_track(Kind::Audio);
    tl.tracks[k].clips = tl.tracks[0].clips.clone();
    let tl = tl.set_group(&[(0, 0), (1, 0)], 1).unwrap().set_group(&[(0, 1), (1, 1)], 2).unwrap();
    (tl, k, a, b)
}

/// Selecting the linked A takes its A1 mate, and `swap-next` swaps V1 and A1 by their links in ONE undo step: the groups
/// ride with their clips, the unlinked tick mirror A2 is left alone (links, not ticks), the set follows to both moved
/// clips, and `swap-prev` puts it back. From the audio primary the op is the same value; the sync word on a linked set
/// goes by the links too.
#[test]
fn striaclipswaplinks_linked_pair_swaps_by_links() {
    use timeline_core::editor::EditorState;
    let (tl, k, a, b) = striaclipswaplinks_base();
    let want = vec![Clip { group: 2, ..Clip::new(b, 20, 30, 0) }, Clip { group: 1, ..Clip::new(a, 0, 10, 10) }];
    let s = tl.swap_runs_linked(0, 0, 1, 2).unwrap();
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[k].clips, tl.tracks[k].clips, "an unlinked tick mirror is no partner");
    assert_eq!(tl.swap_runs_linked(1, 0, 1, 2).unwrap(), s, "from the audio track: the same value");
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.set, vec![(0, 0), (1, 0)], "the mate comes with the pick");
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth(), st.selection), (&s, 1, Some((0, 1))));
    assert_eq!(st.set, vec![(0, 1), (1, 1)], "the set follows to both moved clips");
    assert_eq!(st.verb("swap-prev"), Some(Ok(())));
    assert_eq!((&st.timeline, st.undo_depth()), (&tl, 2), "and back");
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("swap-next sync"), Some(Ok(())));
    assert_eq!((&st.timeline, st.selection), (&s, Some((1, 1))), "the sync word on a linked set: by links");
    println!("striaclipswaplinks: V1 and A1 swapped by link in one undo step, A2 alone");
}

/// The strict rule refuses the whole op `EditError::Swap`, nothing moved and no undo step: the neighbour unlinked, a mate
/// outside the run on the same track, one group across the run and its neighbour, and a J-cut mate that would move a
/// different distance.
#[test]
fn striaclipswaplinks_strict_refusals() {
    use timeline_core::editor::EditorState;
    let (tl, _, a, b) = striaclipswaplinks_base();
    let lone = tl.set_group(&[(0, 1), (1, 1)], 0).unwrap();
    assert_eq!(lone.swap_runs_linked(0, 0, 1, 2), Err(EditError::Swap), "the neighbour's partner is not linked");
    let mut st = EditorState::new(lone.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::Swap)));
    assert_eq!((&st.timeline, st.undo_depth()), (&lone, 0));
    let mut out = tl.clone();
    out.tracks[0].clips.push(Clip { group: 1, ..Clip::new(a, 50, 60, 40) });
    assert_eq!(out.swap_runs_linked(0, 0, 1, 2), Err(EditError::Swap), "a mate on the track outside the runs");
    let across = tl.set_group(&[(0, 0), (0, 1), (1, 0), (1, 1)], 1).unwrap();
    assert_eq!(across.swap_runs_linked(0, 0, 1, 2), Err(EditError::Swap), "one group in the run and its neighbour");
    let mut jcut = tl.clone();
    jcut.tracks[1].clips[1] = Clip { group: 2, ..Clip::new(b, 20, 32, 10) };
    assert_eq!(jcut.swap_runs_linked(0, 0, 1, 2), Err(EditError::Swap), "the mate would move 12, its partner 10");
    println!("striaclipswaplinks: unlinked neighbour, outside mate, shared group, J-cut -> {}", EditError::Swap);
}

/// After `alone` the set is the clip by itself and the bare swap moves V1 only: its A1 mate stays where it was.
#[test]
fn striaclipswaplinks_alone_stays_one_track() {
    use timeline_core::editor::EditorState;
    let (tl, _, _, _) = striaclipswaplinks_base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!(st.timeline, tl.swap_runs(0, 0, 1, 2).unwrap());
    assert_eq!(st.timeline.tracks[1].clips, tl.tracks[1].clips, "the mate is not carried");
    println!("striaclipswaplinks: alone + swap-next moves V1 only");
}

// ---- STRIAPOINTNAVGAINENV (LEDGER SR9956): point prev / next stop at the shown gain-envelope points (named tail block) ----
/// An audio clip at 10 from source 5 to 40 (ticks 10..45) with envelope points at source 2 / 8 / 20 / 48: `shown_ticks`
/// puts them at 7 / 13 / 25 / 53, and only 13 and 25 are shown. `point next` walks 10 -> 13 -> 25 then `NoPoint`, `point
/// prev` walks back to 13 then `NoPoint`; `pan next` / `pan prev` stay pan-only (`NoPoint`); no undo step, the document
/// unchanged.
#[test]
fn striapointnavgainenv_point_words_walk_gain_env_points() {
    let (mut tl, _, b) = base();
    let env = [(2, -600), (8, 0), (20, -1200), (48, 300)].iter().fold(timeline_core::GainEnv::EMPTY, |e, &(t, v)| e.with(t, v).unwrap());
    tl.tracks[1].clips = vec![Clip { gain_env: env, ..Clip::new(b, 5, 40, 10) }];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("pan next"), Some(Err(EditError::NoPoint)), "pan next is pan-only");
    for to in [13, 25] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "53 is past the clip");
    assert_eq!(st.playhead, 25);
    assert_eq!(st.verb("pan prev"), Some(Err(EditError::NoPoint)), "pan prev is pan-only");
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("point prev"), Some(Err(EditError::NoPoint)), "7 is before the clip");
    assert_eq!(st.playhead, 13);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
}

/// `Clip::gain_env_point_ticks` is `shown_ticks` over the envelope's source ticks; an empty envelope gives none; a clip
/// carrying pan AND envelope points: `point next` stops at the nearest of either kind, `pan next` at pan points only.
#[test]
fn striapointnavgainenv_ticks_are_shown_ticks() {
    let tl = striapanseekpt_keyed();
    let env = timeline_core::GainEnv::EMPTY.with(25, -600).unwrap().with(38, 0).unwrap().with(50, -300).unwrap();
    let c = Clip { gain_env: env, ..tl.tracks[1].clips[0] };
    let srcs: Vec<i64> = c.gain_env.points().iter().map(|p| p.0).collect();
    let want: Vec<i64> = c.shown_ticks(srcs).collect();
    assert_eq!(c.gain_env_point_ticks().collect::<Vec<_>>(), want);
    assert_eq!(want, vec![10, 23], "source 50 (tick 35) is past the clip");
    assert_eq!(Clip::new(SourceId(0), 0, 10, 0).gain_env_point_ticks().count(), 0, "no points, no ticks");
    let mut both = tl.clone();
    both.tracks[1].clips[0] = c;
    let mut st = EditorState::new(both.clone());
    st.select(1, 0).unwrap();
    st.seek(0);
    for to in [7, 10, 15, 20, 23] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    st.seek(7);
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!(st.playhead, 15, "pan next skips the envelope point at 10");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &both), "view-only");
}

// ---- STRIAPOINTNAVOPACITY (LEDGER SR9949): point prev / next stop at the shown opacity points (named tail block) ----
/// A video clip at 10 from source 5 to 40 (ticks 10..45) with opacity points at source 2 / 8 / 20 / 48: `key_at` puts them
/// at 7 / 13 / 25 / 53, and only 13 and 25 are shown. `point next` walks 10 -> 13 -> 25 then `NoPoint`, `point prev` walks
/// back to 13 then `NoPoint`; `pan next` / `pan prev` stay pan-only (`NoPoint`); no undo step, the document unchanged.
#[test]
fn striapointnavopacity_point_words_walk_opacity_points() {
    let (mut tl, a, _) = base();
    let keys = [(2, 50), (8, 0), (20, 100), (48, 30)].iter().fold(timeline_core::OpacityKeys::NONE, |k, &(t, p)| k.with(t, p).unwrap());
    tl.tracks[0].clips = vec![Clip::new(a, 5, 40, 10).with_opacity_keys(keys)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("pan next"), Some(Err(EditError::NoPoint)), "pan next is pan-only");
    for to in [13, 25] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "53 is past the clip");
    assert_eq!(st.playhead, 25);
    assert_eq!(st.verb("pan prev"), Some(Err(EditError::NoPoint)), "pan prev is pan-only");
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("point prev"), Some(Err(EditError::NoPoint)), "7 is before the clip");
    assert_eq!(st.playhead, 13);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
}

/// `Clip::opacity_point_ticks` is the `key_at` map of the points kept where the clip `covers` the tick; a clip carrying
/// pan AND opacity points: `point next` stops at the nearest of either kind, `pan next` at pan points only.
#[test]
fn striapointnavopacity_ticks_are_key_at() {
    let tl = striapanseekpt_keyed();
    let keys = timeline_core::OpacityKeys::NONE.with(25, 40).unwrap().with(38, 80).unwrap().with(60, 10).unwrap();
    let c = tl.tracks[1].clips[0].with_opacity_keys(keys);
    let want: Vec<i64> = c.opacity_keys.iter().map(|(k, _)| c.key_at(k)).filter(|&t| c.covers(t)).collect();
    assert_eq!(c.opacity_point_ticks().collect::<Vec<_>>(), want);
    assert_eq!(want, vec![10, 23], "source 60 (tick 45) is past the clip");
    assert_eq!(Clip::new(SourceId(0), 0, 10, 0).opacity_point_ticks().count(), 0, "no points, no ticks");
    let mut both = tl.clone();
    both.tracks[1].clips[0] = c;
    let mut st = EditorState::new(both.clone());
    st.select(1, 0).unwrap();
    st.seek(0);
    for to in [7, 10, 15, 20, 23] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    st.seek(7);
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!(st.playhead, 15, "pan next skips the opacity point at 10");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &both), "view-only");
}

// ---- STRIACLIPLABELPALETTE (LEDGER SR9890): the label palette IS the marker palette, one table (named tail block) ----

/// The label names and pixels are SR984's marker table by another name: same names, same order, same pixels; a red
/// label stripe paints the red marker's pixel; the one literal refusal text names every colour of the table in order.
#[test]
fn striacliplabelpalette_one_table() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Layout, Order};
    use timeline_core::{CLIP_LABELS, MARKER_COLOURS};
    assert_eq!(CLIP_LABELS, MARKER_COLOURS, "one names table");
    assert_eq!(view::CLIP_LABEL_RGBA, view::MARKER_RGBA, "one pixels table");
    let (w, h) = (320u32, 160u32);
    let (plain, _, _) = base();
    let red = plain.set_label(&[(0, 0)], 2).unwrap();
    let st = EditorState::new(red.clone());
    let px = view::paint(&st, w, h, Order::Rgba, None, None);
    let l = Layout::of(w, h, &st);
    let (x, y) = (l.x_of(5), l.row_y(0) + 3);
    let i = (y as usize * w as usize + x as usize) * 4;
    assert_eq!([px[i], px[i + 1], px[i + 2], px[i + 3]], view::marker_rgba(1), "label red paints marker red");
    let text = EditError::Label.to_string();
    assert!(text.contains(&MARKER_COLOURS.join(", ")), "the refusal names the table in order: {text}");
    assert!(text.contains(&format!("0..={}", CLIP_LABELS.len())), "the refusal's digit bound is the table's length: {text}");
    println!("striacliplabelpalette: {} colours, one table", MARKER_COLOURS.len());
}
// ---- STRIAUNDOHISTNAMESSIBLINGS (LEDGER SR9899): the roll / gain / fade / pan step words name what they commit (named tail block) ----

/// On V1's A (0..10, the playhead at 3) each step word names its amount; a form that already carries one is unchanged;
/// the longest name fits `WORD_MAX`; the history line reads the names of the steps committed.
#[test]
fn striaundohistnamessiblings_step_words_name_amounts() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.seek(3);
    let names = [
        ("roll-", "roll -1"),
        ("roll+", "roll +1"),
        ("roll-10", "roll -10"),
        ("roll+10", "roll +10"),
        ("roll 5", "roll 5"),
        ("gain-", "gain step -1.0 dB"),
        ("gain+", "gain step +1.0 dB"),
        ("gain", "gain 0.0"),
        ("gain -3", "gain -3"),
        ("fade-in", "fade-in 3"),
        ("fade-out", "fade-out 7"),
        ("fade-both", "fade-both 0"),
        ("fade-in 12", "fade-in 12"),
        ("pan+", "pan R 13"),
        ("pan-", "pan L 13"),
        ("pan", "pan centre"),
        ("pan 0.5", "pan 0.5"),
    ];
    for (v, want) in names {
        assert_eq!(st.entry_word(v).as_deref(), Some(want), "{v}");
    }
    assert!("gain step +1.0 dB".len() <= WORD_MAX, "the longest name reads whole");
    assert_eq!(st.verb("roll-"), Some(Ok(())));
    assert_eq!(st.verb("gain+"), Some(Ok(())));
    assert_eq!(st.verb("fade-in"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 3 fade-in 3 | 2 gain step +1.0 dB | 1 roll -1");
}
// ---- STRIAUNDOHISTFACESTEPS (LEDGER SR9911): the slip / slide / nudge, track gain, opacity, grade and crop step words name what they commit (named tail block) ----

/// Each face step word names its amount through `entry_word`'s one fallback; a form that already carries its amount (or
/// names a channel) is unchanged; a renamed nudge on a set keeps its count through the one count rule, and so (a
/// behaviour change) do `nudge-10` and `nudge <d>`; the longest name fits `WORD_MAX`.
#[test]
fn striaundohistfacesteps_step_words_name_amounts() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    let (mut tl, a, _) = base();
    tl.tracks[0].clips.push(Clip::new(a, 40, 50, 30));
    tl.validate().unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    let names = [
        ("slip-", "slip -1"),
        ("slip+", "slip +1"),
        ("slip-10", "slip -10"),
        ("slip+10", "slip +10"),
        ("slide-", "slide -1"),
        ("slide+", "slide +1"),
        ("slide-10", "slide -10"),
        ("slide+10", "slide +10"),
        ("nudge-", "nudge -1"),
        ("nudge+10", "nudge +10"),
        ("track-gain-", "track-gain step -1.0 dB"),
        ("track-gain+", "track-gain step +1.0 dB"),
        ("track-gain", "track-gain 0.0"),
        ("opacity-", "opacity step -10 %"),
        ("opacity+", "opacity step +10 %"),
        ("bright-", "bright step -50"),
        ("contrast+", "contrast step +50"),
        ("sat-", "sat step -50"),
        ("crop-l+", "crop l step +10"),
        ("crop-b-", "crop b step -10"),
        ("crop", "crop 0 0 0 0"),
        ("slip 5", "slip 5"),
        ("slide -3", "slide -3"),
        ("nudge 3", "nudge 3"),
        ("opacity 40", "opacity 40"),
        ("crop 1 2 3 4", "crop 1 2 3 4"),
        ("crop-marks", "crop-marks"),
        ("track-gain- A2", "track-gain- A2"),
        ("track-gain A2 -3", "track-gain A2 -3"),
    ];
    for (v, want) in names {
        assert_eq!(st.entry_word(v).as_deref(), Some(want), "{v}");
    }
    assert!("track-gain step -1.0 dB".len() <= WORD_MAX, "the longest name reads whole");
    st.select_add(0, 2).unwrap();
    assert_eq!(st.counted_word(&st.entry_word("nudge-10").unwrap()), "nudge -10 (2 clips)", "behaviour change: counted");
    assert_eq!(st.counted_word("nudge 3"), "nudge 3 (2 clips)", "behaviour change: counted");
    assert_eq!(st.verb("nudge+"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 1 nudge +1 (2 clips)");
}

// ---- STRIAUNDOHISTMOVETRACK (LEDGER SR9943): a move to another track names its row (named tail block) ----
/// `clips-up` / `clips-down` name the track the selection lands on (`clips-up to V2`); a refused move adds no entry; a set
/// landing on several tracks names no row (the bare word); `rows_word` names a drag's landing row; a 32-byte word reads
/// whole. Written, not run.
#[test]
fn striaundohistmovetrack_clips_words_name_their_row() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    for _ in 0..3 {
        tl.add_track(Kind::Video);
    }
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 40)];
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.entry_word("clips-up").as_deref(), Some("clips-up to V2"));
    assert_eq!(st.entry_word("clips-down").as_deref(), Some("clips-down"), "no track below V1: no row");
    assert_eq!(st.rows_word(0, 0), None, "its own row");
    assert_eq!(st.rows_word(0, 1).as_deref(), Some("V2"));
    assert_eq!(st.verb("clips-up"), Some(Ok(())));
    assert_eq!(st.history(1)[0].1, Some("clips-up to V2"));
    assert_eq!(st.verb("clips-down"), Some(Ok(())));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 clips-down to V1 | 1 clips-up to V2");
    assert_eq!(st.verb("clips-down"), Some(Err(EditError::NoTrack)));
    assert_eq!(st.undo_depth(), 2, "a refused move adds no entry");

    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    st.select_add(1, 0).unwrap();
    assert_eq!(st.landing_row(1, true), None, "V1 -> V2 and V2 -> V3");
    assert_eq!(st.verb("clips-up"), Some(Ok(())));
    assert_eq!(st.history(1)[0].1, Some("clips-up"), "several landing tracks: no row");

    let w = st.counted_word("drag move -1000 to V12");
    assert_eq!(w, "drag move -1000 to V12 (2 clips)");
    assert_eq!(w.len(), WORD_MAX, "32 bytes read whole; a longer word is clipped to its first 32");
}

// ---- STRIATCENTRYFADE (LEDGER SR9904): the core fade length reads through `edl::tc_entry` (named tail block) ----

/// Through `EditorState::verb` (the road the kernel Player takes): on a 30000/1001 base `fade-in 00:00:01:00` is 30 ticks
/// (the old `ticks_of` read it at the fallback 25); a 1/25 base reads 25 as before; a bad timecode stays `EditError::Fade`.
#[test]
fn striatcentryfade_core_fade_reads_the_base() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 60, 0)];
    let mut plain = EditorState::new(tl.clone());
    plain.select(0, 0).unwrap();
    assert_eq!(plain.verb("fade-in 00:00:01:00"), Some(Ok(())));
    assert_eq!(plain.timeline.tracks[0].clips[0].fade_in, 25, "an integer-fps base: unchanged");
    tl.tb = timeline_core::Timebase { num: 1001, den: 30000 };
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fade-in 00:00:01:00"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[0].fade_in, 30);
    assert_eq!(st.verb("fade-both 00:00:00;12"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[0].clips[0].fade_in, st.timeline.tracks[0].clips[0].fade_out), (12, 12), "the drop-frame separator");
    assert_eq!(st.verb("fade-out 00:00:00;30"), Some(Err(EditError::Fade)), "a frame past the nominal rate: the core keeps Fade");
    assert_eq!(st.undo_depth(), 2);
}
// ---- STRIACLIPFINDMARKER (LEDGER SR9805): an `@<text>` find selects the clips at the markers whose name holds it (named tail block) ----

/// V1 + A1 holding A[13,23)@0, B[0,10)@10, A[23,33)@25 (a gap 20..25), markers 5 "Intro", 12 "intro B", 21 "Outro":
/// `@intro` finds the clips under 5 and 12 in `(at, track, idx)` order and the find steps through them; `@OUTRO` as a
/// point marker in the gap finds nothing, as a range marker (len 5, to 26) the clips at 25; `@`, `@zz` find nothing; the
/// reel find is unchanged; the timeline and the undo stack never move.
#[test]
fn striaclipfindmarker_finds_by_marker_and_steps() {
    use timeline_core::editor::EditorState;
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10), Clip::new(a, 23, 33, 25)];
    }
    let mut tl = tl.mark(5, "Intro").unwrap().mark(12, "intro B").unwrap().mark(21, "Outro").unwrap();
    assert_eq!(tl.find_markers(" intro "), vec![0, 1]);
    assert_eq!(tl.find_markers(""), Vec::<usize>::new());
    assert_eq!(tl.find_reel("@intro"), vec![(0, 0), (1, 0), (0, 1), (1, 1)]);
    assert_eq!(tl.find_reel("@OUTRO"), vec![], "a point marker in the gap: no clip at it");
    tl.markers[2].len = 5;
    assert_eq!(tl.find_reel("@OUTRO"), vec![(0, 2), (1, 2)], "a range marker [21, 26) reaches the clips at 25");
    assert_eq!((tl.find_reel("@"), tl.find_reel("@zz")), (vec![], vec![]));
    assert_eq!(tl.find_reel("a"), vec![(0, 0), (1, 0), (0, 2), (1, 2)], "the reel find as it was");
    let mut st = EditorState::new(tl.clone());
    let d0 = st.undo_depth();
    assert_eq!(st.find("@intro", false), (1, 4));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    assert_eq!((st.selection, st.playhead), (Some((0, 0)), 0));
    assert_eq!(st.find("@intro", false), (2, 4));
    assert_eq!((st.selection, st.playhead), (Some((1, 0)), 0), "a repeat steps to the next match");
    assert_eq!(st.find("@intro", false), (3, 4));
    assert_eq!((st.selection, st.playhead), (Some((0, 1)), 10), "and the next");
    assert_eq!(st.find("@intro", true), (2, 4));
    assert_eq!((st.selection, st.playhead), (Some((1, 0)), 0), "back steps back");
    assert_eq!(st.find("@zz", false), (0, 0));
    assert_eq!((st.timeline == tl, st.undo_depth()), (true, d0), "view-only: no edit, no undo step");
    println!("striaclipfindmarker: @intro -> 4 (1/4 2/4 3/4, back 2/4); @OUTRO point 0, range 2; @ / @zz 0");
}
// ---- STRIASPLITERRORWORD (LEDGER SR9932): split-count words its own refusal (named tail block) ----

/// Every split-count refusal of the model is `SplitCount` (n under 2, a clip shorter than n, past `SPLIT_EVERY_MAX`
/// pieces); split-every's refusals stay `SplitEvery`; no pick stays `NoClip`.
#[test]
fn striaspliterrorword_model_refusal_names_split_count() {
    let (tl, _, _) = base();
    assert_eq!(tl.split_count(&[(0, 0)], 1), Err(EditError::SplitCount), "n under 2");
    assert_eq!(tl.split_count(&[(0, 0)], 0), Err(EditError::SplitCount), "n under 2");
    assert_eq!(tl.split_count(&[(0, 0)], 11), Err(EditError::SplitCount), "a 10-tick clip, n 11");
    assert_eq!(tl.split_count(&[], 2), Err(EditError::NoClip));
    assert_eq!(tl.split_every(&[(0, 0)], 0), Err(EditError::SplitEvery), "split-every unchanged");
    let mut long = Timeline::new(25);
    let s = long.add_source("L", 1000);
    long.add_track(Kind::Video);
    long.tracks[0].clips = vec![Clip::new(s, 0, 300, 0), Clip::new(s, 300, 600, 300)];
    assert_eq!(long.split_count(&[(0, 0), (0, 1)], 200), Err(EditError::SplitCount), "400 pieces");
    assert_eq!(long.split_every(&[(0, 0)], 1), Err(EditError::SplitEvery), "300 pieces: split-every unchanged");
    println!("striaspliterrorword: split-count refusals are SplitCount, split-every's SplitEvery");
}

/// The two texts: split-count's names split-count and never split-every; split-every's is byte-identical. A missing,
/// non-numeric or extra argument to the word is `SplitCount` and changes nothing.
#[test]
fn striaspliterrorword_display_words() {
    use timeline_core::editor::EditorState;
    let count = EditError::SplitCount.to_string();
    assert_eq!(count, "split-count: one whole number n of 2 or more, each clip at least n ticks long, at most 256 pieces in all");
    assert!(count.starts_with("split-count:") && !count.contains("split-every"));
    assert_eq!(EditError::SplitEvery.to_string(), "split-every: a length of 1 tick or more, at most 256 pieces");
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    for w in ["split-count", "split-count x", "split-count 2 3", "split-count 1"] {
        assert_eq!(st.verb(w), Some(Err(EditError::SplitCount)), "{w}");
        assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "{w}");
    }
    assert_eq!(st.verb("split-every 0"), Some(Err(EditError::SplitEvery)));
    println!("striaspliterrorword: {count}");
}
// ---- STRIATRIMMARKSRATE (LEDGER SR10082): trim-marks keeps the frames that played between the marks at any rate (named tail block) ----

/// V1 on source A (60) holding the one clip `c`.
fn striatrimmarksrate_tl(c: Clip) -> (Timeline, SourceId) {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 60);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip { src: a, ..c }];
    (tl, a)
}

/// Hand-worked (not run): a forward 2x A[0,20)@0 with marks 3..7 keeps A[6,14)@3 (it kept [3,17)@1 before SR10082); a
/// reversed 1x A[0,10)@0 with marks 3..8 keeps A[2,7)@3 (it kept [3,10)@0); a reversed 2x A[0,20)@0 with marks 3..7
/// keeps A[6,14)@3; a 0.5x A[0,10)@0 with marks 2..8 (on its grid) keeps A[1,4)@2. Every tick between the marks shows
/// the same source tick before and after (`src_at`). A 0.5x mark at 3 (inside the held frame 1) is refused `OffGrid`,
/// timeline unchanged, by `trim-marks` and `crop-marks` alike (the seat's holding choice, NLE-TRIM-MARKS-OFFGRID owed).
#[test]
fn striatrimmarksrate_rated_and_reversed_keep_the_marked_frames() {
    use timeline_core::editor::EditorState;
    let rev = |c: Clip| Clip { reverse: true, ..c };
    let cases = [
        (Clip::new(SourceId(0), 0, 20, 0).at_rate(0x2_0000), (3, 7), Clip::new(SourceId(0), 6, 14, 3).at_rate(0x2_0000)),
        (rev(Clip::new(SourceId(0), 0, 10, 0)), (3, 8), rev(Clip::new(SourceId(0), 2, 7, 3))),
        (rev(Clip::new(SourceId(0), 0, 20, 0).at_rate(0x2_0000)), (3, 7), rev(Clip::new(SourceId(0), 6, 14, 3).at_rate(0x2_0000))),
        (Clip::new(SourceId(0), 0, 10, 0).at_rate(0x8000), (2, 8), Clip::new(SourceId(0), 1, 4, 2).at_rate(0x8000)),
    ];
    for (c, (m0, m1), want) in cases {
        let (tl, a) = striatrimmarksrate_tl(c);
        let before = tl.tracks[0].clips[0];
        let cut = tl.set_marks((Some(m0), Some(m1))).unwrap().trim_to_marks(&[]).unwrap();
        let after = cut.tracks[0].clips[0];
        assert_eq!(after, Clip { src: a, ..want }, "{c:?} marks {m0}..{m1}");
        assert_eq!((after.at, after.end()), (m0, m1), "the clip fills the marks");
        for t in m0..m1 {
            assert_eq!(after.src_at(t), before.src_at(t), "tick {t} shows the frame it showed before");
        }
    }
    let (tl, _) = striatrimmarksrate_tl(Clip::new(SourceId(0), 0, 10, 0).at_rate(0x8000));
    let off = tl.set_marks((Some(3), Some(9))).unwrap();
    assert_eq!(off.trim_to_marks(&[]), Err(EditError::OffGrid), "the in mark at 3 splits the held frame 1");
    assert_eq!(off.crop_to_marks(), Err(EditError::OffGrid), "crop-marks inherits the refusal");
    let mut st = EditorState::new(off.clone());
    assert_eq!(st.verb("trim-marks"), Some(Err(EditError::OffGrid)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &off), "a refusal changes nothing");
    println!("striatrimmarksrate: 2x marks 3..7 -> A[6,14)@3; reversed marks 3..8 -> A[2,7)@3; 0.5x mark at 3 -> {}", EditError::OffGrid);
}
// ---- STRIATRACKDUPSTATE2 (LEDGER SR10079, re-cut of SR9896): the copied track unlinked, its state carried (named tail block) ----

/// base() with A1 holding V1's two clips, each V1 clip linked to its A1 twin, and V1 muted, soloed, at -6 dB and locked:
/// `dup_track(0)` carries the four flags onto the copy and clears the copy's link groups, the originals keeping theirs;
/// `unlink_track` past the end is `NoTrack` and on an empty track returns the timeline as it was.
#[test]
fn striatrackdupstate_copy_unlinked_state_carried() {
    let (mut tl, _, _) = base();
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let mut tl = tl.set_group(&[(0, 0), (1, 0)], 1).unwrap().set_group(&[(0, 1), (1, 1)], 2).unwrap();
    tl.tracks[0].muted = true;
    tl.tracks[0].solo = true;
    tl.tracks[0].gain_cdb = -600;
    tl.tracks[0].locked = true;
    let d = tl.dup_track(0).unwrap();
    let flags = |t: &timeline_core::Track| (t.muted, t.solo, t.gain_cdb, t.locked);
    assert_eq!(flags(&d.tracks[1]), (true, true, -600, true), "the clone carries mute, solo, gain and lock");
    assert_eq!(d.tracks[1].clips.iter().map(|c| c.group).collect::<Vec<_>>(), vec![0, 0], "the copy joins no link group");
    assert_eq!(d.tracks[0].clips.iter().map(|c| c.group).collect::<Vec<_>>(), vec![1, 2], "the original keeps its groups");
    assert_eq!(d.tracks[2].clips.iter().map(|c| c.group).collect::<Vec<_>>(), vec![1, 2], "A1 keeps its groups");
    assert_eq!(d.mates(0, 0), vec![(0, 0), (2, 0)], "the original's group is V1 and A1, not the copy");
    assert_eq!(d.mates(1, 0), vec![(1, 0)]);
    assert_eq!(d.tracks[1].clips.iter().map(|c| timeline_core::Clip { group: 1, ..*c }).collect::<Vec<_>>()[0], d.tracks[0].clips[0], "every other clip field carried");
    assert_eq!(tl.unlink_track(9), Err(EditError::NoTrack));
    let (empty, _, _) = base();
    assert_eq!(empty.unlink_track(1).unwrap(), empty, "an empty track: nothing to clear");
    println!("striatrackdupstate: V1 copied unlinked, mute / solo / gain / lock carried");
}
// ---- FOLD3 ROUND FOUR (LEDGER SR10077): freeze on a pitch-kept clip, a recorded case (named tail block) ----

/// RECORDED CASE, tabled for Peter (SR9862 x SR9921, collision 2 of the fold): V1 A[0,20)@0 at 1x carries `keep_pitch`
/// (a 1x clip may carry the flag). `freeze 5 25` builds the hold through `Clip::held`, which keeps the flag (`..*self`),
/// at `hold_rate(25)` = 0xA3E, below `PITCH_MIN_Q16` 0x4000; `validate`'s kept-pitch line then refuses the whole freeze
/// `EditError::Pitch`. This pins the present answer, not a ruling: if Peter rules the hold resets the flag, this test moves.
#[test]
fn fold3r4_freeze_on_a_pitch_kept_clip_present_answer() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let kept = tl.set_keep_pitch(0, 0, true).unwrap();
    assert!(kept.tracks[0].clips[0].keep_pitch, "the 1x clip carries the flag");
    assert!(tl.freeze(5, 25).is_ok(), "the same freeze on a tape-pitch clip lays the hold");
    assert_eq!(kept.freeze(5, 25).map(|(_, t)| t), Err(EditError::Pitch), "present answer, open question SR9862 x SR9921 (likely defect): the hold keeps keep_pitch and is refused Pitch");
    println!("fold3r4: freeze on a pitch-kept 1x clip -> {}", EditError::Pitch);
}

// ---- STRIATRACKDUPMETERS (LEDGER SR10121): the track map of one step, read without a field (named tail block) ----
/// V1 + A1, two clips each, V1's first selected. Hand-worked: `track-dup` is `TrackMap::Insert(1)` forward (depth 0 -> 1);
/// its `undo` the same map backward (depth 1 -> 0, the map on the redo side); its `redo` forward again; a plain `delete`
/// carries no map; a mark two steps old names nothing; a dup then undo leaves a state equal in timeline and picks.
#[test]
fn striatrackdupmeters_track_step() {
    use timeline_core::editor::{EditorState, TrackMap};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    for k in [Kind::Video, Kind::Audio] {
        let t = tl.add_track(k);
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    }
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let mark = |s: &EditorState| (s.commits(), s.undo_depth());
    let m0 = mark(&st);
    assert_eq!(st.verb("track-dup"), Some(Ok(())));
    assert_eq!(st.track_step(m0.0, m0.1), Some((TrackMap::Insert(1), true)));
    let m1 = mark(&st);
    assert!(st.undo());
    assert_eq!(st.track_step(m1.0, m1.1), Some((TrackMap::Insert(1), false)));
    assert_eq!((&st.timeline, st.selection), (&tl, Some((0, 0))), "dup then undo: the timeline and the pick as before");
    let m2 = mark(&st);
    assert!(st.redo());
    assert_eq!(st.track_step(m2.0, m2.1), Some((TrackMap::Insert(1), true)));
    let m3 = mark(&st);
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.track_step(m3.0, m3.1), None, "a plain edit moves no track");
    assert_eq!(st.track_step(m2.0, m2.1), None, "two steps since the mark: nothing named");
    println!("striatrackdupmeters: dup Insert(1) fwd, undo inv, redo fwd, delete none");
}

// ---- STRIATRACKDUPMETERSDRAG (LEDGER SR10181): the track maps of several steps, in step order (named tail block) ----

/// V1 + A1 (two clips each), V1's first clip selected: `track-dup` tags Insert(1), then `track+ audio` Insert(3) (the slot
/// after A1, now at 2; hand-worked). `undo 2` reads both maps undone in step order [Insert(3), Insert(1)]; `redo 2`
/// forward [Insert(1), Insert(3)]; `walk_all("undo")` from the same depth reads as `undo 2`; an undo then a commit (the
/// depth back where it was) reads `None`. Written, not run.
#[test]
fn striatrackdupmetersdrag_track_steps() {
    use timeline_core::editor::{EditorState, TrackMap};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    for k in [Kind::Video, Kind::Audio] {
        let t = tl.add_track(k);
        tl.tracks[t].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    }
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    let mark = |s: &EditorState| (s.commits(), s.undo_depth());
    assert_eq!(st.verb("track-dup"), Some(Ok(())));
    assert_eq!(st.verb("track+ audio"), Some(Ok(())));
    assert_eq!(st.timeline.tracks.len(), 4);
    let undone: &[Option<TrackMap>] = &[Some(TrackMap::Insert(3)), Some(TrackMap::Insert(1))];
    let redone: &[Option<TrackMap>] = &[Some(TrackMap::Insert(1)), Some(TrackMap::Insert(3))];
    let m0 = mark(&st);
    assert!(st.undo_jump_word("undo 2").is_some());
    assert_eq!(st.track_steps(m0.0, m0.1), Some((undone, false)));
    assert_eq!(st.track_step(m0.0, m0.1), None, "two steps: the one-step view names none");
    let m1 = mark(&st);
    assert!(st.undo_jump_word("redo 2").is_some());
    assert_eq!(st.track_steps(m1.0, m1.1), Some((redone, true)));
    let m2 = mark(&st);
    assert_eq!(st.walk_all("undo"), 2);
    assert_eq!(st.track_steps(m2.0, m2.1), Some((undone, false)));
    assert!(st.undo_jump_word("redo 2").is_some());
    let m3 = mark(&st);
    assert!(st.undo());
    assert_eq!(st.add_track(Kind::Video), Ok(()));
    assert_eq!(st.track_steps(m3.0, m3.1), None, "an undo then a commit: not one direction");
    println!("striatrackdupmetersdrag: undo 2 [Insert(3), Insert(1)] inv, redo 2 [Insert(1), Insert(3)] fwd, mixed none");
}

// ---- STRIAEXTRACTXFADENOTE (LEDGER SR10092): how many joins a range lift drops and trims (named tail block) ----

/// striaextractxfadetrim_wide() (V1 = A1 = A[0,10)@0 B[20,30)@10, Dissolve V1 at 10 dur 4, explicit audio crossfade A1 at
/// 10 dur 4). Hand-worked: over 12..15 both windows (10..14) reach across the in mark, so both are trimmed: (0, 2); over
/// 10..15 both cuts sit ON the in mark, so both go: (2, 0); the undecorated timeline has none: (0, 0). The line names each.
#[test]
fn striaextractxfadenote_counts() {
    let x = striaextractxfadetrim_wide();
    let before = x.clone();
    assert_eq!(x.range_decor_counts(12, 15), Ok((0, 2)));
    assert_eq!(x.range_decor_counts(10, 15), Ok((2, 0)));
    assert_eq!(x, before, "the count changes nothing");
    let (plain, _) = striaextractkeys_decorated();
    assert_eq!(plain.range_decor_counts(12, 15), Ok((0, 0)));
    assert_eq!(Timeline::range_decor_line(0, 2).as_deref(), Some("2 joins trimmed to the in mark"));
    assert_eq!(Timeline::range_decor_line(2, 0).as_deref(), Some("2 joins dropped"));
    assert_eq!(Timeline::range_decor_line(1, 1).as_deref(), Some("1 join dropped, 1 join trimmed to the in mark"));
    assert_eq!(Timeline::range_decor_line(0, 0), None);
    println!("striaextractxfadenote: 12..15 -> {:?}, 10..15 -> {:?}", x.range_decor_counts(12, 15), x.range_decor_counts(10, 15));
}
// ---- STRIAUNDOHISTTRACKGAINCH (LEDGER SR10099): the channel track gain step names its step and its track (named tail block) ----

/// `track-gain- <ch>` / `track-gain+ <ch>` read the selection step's name word for word, then the channel's track label
/// (`track-gain+ A` names A1); a channel naming no track, an extra word or a lowercase channel stays the bare word; the
/// valued form is unchanged. Written, not run; the history line hand-worked.
#[test]
fn striaundohisttrackgainch_channel_step_names_track() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    let names = [
        ("track-gain- A1", "track-gain step -1.0 dB A1"),
        ("track-gain+ A1", "track-gain step +1.0 dB A1"),
        ("track-gain+ A", "track-gain step +1.0 dB A1"),
        ("track-gain- V1", "track-gain step -1.0 dB V1"),
        ("track-gain- A2", "track-gain- A2"),
        ("track-gain- A1 1", "track-gain- A1 1"),
        ("track-gain- a1", "track-gain- a1"),
        ("track-gain A1 -3", "track-gain A1 -3"),
        ("track-gain-", "track-gain step -1.0 dB"),
    ];
    for (v, want) in names {
        assert_eq!(st.entry_word(v).as_deref(), Some(want), "{v}");
    }
    assert!("track-gain step +1.0 dB A9".len() <= WORD_MAX, "the longest name reads whole");
    assert_eq!(st.verb("track-gain- A1"), Some(Ok(())));
    assert_eq!(st.verb("track-gain+ V1"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[1].gain_cdb, st.timeline.tracks[0].gain_cdb, st.undo_depth()), (-100, 100, 2));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 track-gain step +1.0 dB V1 | 1 track-gain step -1.0 dB A1");
}

// ---- STRIACLIPSWAPEDGEGAP (LEDGER SR10104): a black fade of the gap between the runs moves with its gap (named tail block) ----

/// base() sources (A 100, B 60): V1 A[0,10)@0, B[20,25)@13 (gap 10..13) with an eased to-black 3 at 10. Hand-worked:
/// the swap lays B@0..5, gap 5..8, A@8..18; the to-black lands on the gap's start 5, now on B (handle 35); back is the original.
#[test]
fn striaclipswapedgegap_to_black_moves_with_the_gap() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 13)];
    let mut g = g.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    g.tracks[0].transitions[0].ease = timeline_core::Ease::In;
    g.validate().unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 25, 0), Clip::new(a, 0, 10, 8)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 5, ..x0 }], "the fade to black is on B now, at the gap's start");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgegap: to-black 3 (ease in) 10 -> 5 with its gap, on B");
}

/// The same clips with a from-black 4 at 13 (B len 5). Hand-worked: it lands on the gap's end 8, now on A (len 10); back
/// is the original.
#[test]
fn striaclipswapedgegap_from_black_moves_with_the_gap() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 13)];
    let g = g.add_transition_from_black(0, 13, timeline_core::TransitionKind::Dissolve, 4).unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 25, 0), Clip::new(a, 0, 10, 8)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 8, ..x0 }], "the fade from black is on A now, at the gap's end");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgegap: from-black 4 13 -> 8 with its gap, on A");
}

/// A[0,10)@0 | gap 10..13 | B[20,25)@13, A[40,44)@18 with a to-black 1 at 10 and a from-black 2 at 13; the run of two
/// passes A. Hand-worked: de 12, dl -13: B@0, A[40,44)@5, gap 9..12, A@12; both fades move with the gap: ticks 9 and 12.
#[test]
fn striaclipswapedgegap_both_fades_with_a_run() {
    use timeline_core::TransitionKind::Dissolve;
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 13), Clip::new(a, 40, 44, 18)];
    let g = g.add_transition_to_black(0, 10, Dissolve, 1).unwrap();
    let g = g.add_transition_from_black(0, 13, Dissolve, 2).unwrap();
    let s = g.swap_runs(0, 0, 1, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 25, 0), Clip::new(a, 40, 44, 5), Clip::new(a, 0, 10, 12)]);
    assert_eq!(s.tracks[0].transitions.iter().map(|x| (x.at, x.to_black, x.from_black)).collect::<Vec<_>>(), vec![(9, true, false), (12, false, true)]);
    assert_eq!(s.swap_runs(0, 0, 2, 3).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgegap: to-black 10 -> 9, from-black 13 -> 12 with the gap");
}

/// Refusals named `Swap`: the new outgoing before the gap has no handle (B ends at its source's end 60), and the new
/// incoming after the gap is shorter than the from-black (B len 5 < 8).
#[test]
fn striaclipswapedgegap_refusals() {
    use timeline_core::TransitionKind::Dissolve;
    let (tl, a, b) = base();
    let mut h = tl.clone();
    h.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 50, 60, 13)];
    let h = h.add_transition_to_black(0, 10, Dissolve, 3).unwrap();
    assert_eq!(h.swap_clips(0, 0), Err(EditError::Swap), "B as the new outgoing at 10 has no handle past 60");
    let mut f = tl.clone();
    f.tracks[0].clips = vec![Clip::new(b, 20, 25, 0), Clip::new(a, 0, 10, 8)];
    let f = f.add_transition_from_black(0, 8, Dissolve, 8).unwrap();
    assert_eq!(f.swap_clips(0, 0), Err(EditError::Swap), "B as the new incoming at 13 is 5 ticks, the from-black 8");
    println!("striaclipswapedgegap: no handle, short incoming refused");
}

/// A1 mirrors V1 of the to-black case, so A1's A fades to silence at 10: the bare audio swap stays pinned; the sync swap
/// carries the to-black to 5 on V1's B and A1's fade to silence follows onto A1's B (hand-worked).
#[test]
fn striaclipswapedgegap_sync_audio_fade_follows() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 13)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(g.fade_to_silence(1, 0), Some(Crossfade { at: 10, dur: 3, curve: Curve::Linear, partner: Partner::Silence }));
    assert_eq!(g.swap_clips(1, 0), Err(EditError::Swap), "the bare audio swap: the fade to silence pins");
    let s = g.swap_runs_sync(0, 0, 1, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 25, 0), Clip::new(a, 0, 10, 8)]);
    assert_eq!(s.tracks[1].clips, s.tracks[0].clips, "A1 swapped with V1");
    assert_eq!(s.tracks[0].transitions[0].at, 5);
    assert_eq!(s.fade_to_silence(1, 0), Some(Crossfade { at: 5, dur: 3, curve: Curve::Linear, partner: Partner::Silence }), "the fade to silence is on A1's B now");
    println!("striaclipswapedgegap: sync carries the gap's to-black and its audio fade onto B");
}

/// `swap-next` over the gap's to-black is ONE undo step; `undo` gives the original back.
#[test]
fn striaclipswapedgegap_word_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 13)];
    let g = g.add_transition_to_black(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let mut st = EditorState::new(g.clone());
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline, g.swap_clips(0, 0).unwrap());
    assert!(st.undo());
    assert_eq!(st.timeline, g);
    println!("striaclipswapedgegap: swap-next over a gap's to-black, one undo step");
}
// ---- STRIASELECTFWDLOCK (LEDGER SR10119): the forward-select words skip a locked or muted track (named tail block) ----

/// SR9216's fixture (V1 A@0, A@10, A@20; V2 B[0,10)@5, B[10,20)@20), hand-worked: a locked or muted track gives no pick
/// to `select-fwd` / `select-back` / `select-track`; a primary there leaves no pick, refused `EditError::Select` with the
/// selection kept; no undo step.
#[test]
fn striaselectfwdlock_locked_or_muted_track_gives_no_pick() {
    let mut st = striaselectfwd_state();
    let d0 = st.undo_depth();
    st.timeline.tracks[1].locked = true;
    st.seek(10);
    assert_eq!(st.verb("select-fwd"), Some(Ok(())), "every track but the locked V2");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1), (0, 2)], Some((0, 1))));
    st.timeline.tracks[1].locked = false;
    st.timeline.tracks[0].muted = true;
    st.deselect();
    st.seek(20);
    assert_eq!(st.verb("select-back"), Some(Ok(())), "the muted V1 skipped: B@5 ends at 15");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0)], Some((1, 0))));
    assert_eq!(st.verb("select-track"), Some(Ok(())), "V2 is neither locked nor muted");
    assert_eq!(st.set, vec![(1, 0), (1, 1)]);
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-track"), Some(Err(EditError::Select)), "the primary's track is muted");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    st.seek(0);
    assert_eq!(st.verb("select-fwd"), Some(Err(EditError::Select)), "the primary's track is muted");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    assert_eq!(st.undo_depth(), d0, "a view word: no commit");
    println!("striaselectfwdlock: locked V2 / muted V1 give no pick; a primary there -> {}", EditError::Select);
}

/// A track out of the active set only because another is solo is not muted: it still gives picks (the `Track::muted`
/// field is the rule, not `Timeline::active_tracks`). Hand-worked: all five clips start at or after 0.
#[test]
fn striaselectfwdlock_solo_elsewhere_is_not_muted() {
    let mut st = striaselectfwd_state();
    st.timeline.tracks[1].solo = true;
    st.seek(0);
    assert_eq!(st.verb("select-fwd"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]);
    println!("striaselectfwdlock: a solo elsewhere skips nothing");
}

// ---- STRIAPOINTNAVXKEYS (LEDGER SR10094): point prev / next stop at the shown placement points (named tail block) ----
/// A video clip at 10 from source 5 to 40 (ticks 10..45) with placement points at source 2 / 8 / 20 / 48: `key_at` puts
/// them at 7 / 13 / 25 / 53 (hand-worked, 1x), and only 13 and 25 are shown. `point next` walks 10 -> 13 -> 25 then
/// `NoPoint`, `point prev` walks back to 13 then `NoPoint`; `pan next` / `pan prev` stay pan-only (`NoPoint`); `pip next`
/// walks the same ticks; no undo step, the document unchanged.
#[test]
fn striapointnavxkeys_point_words_walk_placement_points() {
    use timeline_core::{XKeys, Xform};
    let (mut tl, a, _) = base();
    let keys = [(2, Xform::PIP), (8, Xform::NONE), (20, Xform::PIP), (48, Xform::NONE)].iter().fold(XKeys::NONE, |k, &(t, xf)| k.with(t, xf).unwrap());
    tl.tracks[0].clips = vec![Clip { xkeys: keys, ..Clip::new(a, 5, 40, 10) }];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("pan next"), Some(Err(EditError::NoPoint)), "pan next is pan-only");
    for to in [13, 25] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "53 is past the clip");
    assert_eq!(st.playhead, 25);
    assert_eq!(st.verb("pan prev"), Some(Err(EditError::NoPoint)), "pan prev is pan-only");
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("point prev"), Some(Err(EditError::NoPoint)), "7 is before the clip");
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("pip next"), Some(Ok(())));
    assert_eq!(st.playhead, 25, "pip next walks the same ticks");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
}

/// `Clip::point_ticks` (SR9069) is what the walk chains: on SR9131's pan-keyed clip (ticks 5..25 from source 20, pan
/// points shown at 7 / 15 / 20) placement points at source 25 / 38 / 60 show at 10 / 23 (60 -> 45 is past the clip,
/// hand-worked); an unkeyed clip gives none; `point next` stops at the nearest of either kind, `pan next` at pan points only.
#[test]
fn striapointnavxkeys_ticks_are_point_ticks() {
    use timeline_core::{XKeys, Xform};
    let tl = striapanseekpt_keyed();
    let keys = XKeys::NONE.with(25, Xform::PIP).unwrap().with(38, Xform::NONE).unwrap().with(60, Xform::PIP).unwrap();
    let c = Clip { xkeys: keys, ..tl.tracks[1].clips[0] };
    assert_eq!(c.point_ticks().collect::<Vec<_>>(), vec![10, 23], "source 60 (tick 45) is past the clip");
    assert_eq!(Clip::new(SourceId(0), 0, 10, 0).point_ticks().count(), 0, "no points, no ticks");
    let mut both = tl.clone();
    both.tracks[1].clips[0] = c;
    let mut st = EditorState::new(both.clone());
    st.select(1, 0).unwrap();
    st.seek(0);
    for to in [7, 10, 15, 20, 23] {
        assert_eq!(st.verb("point next"), Some(Ok(())));
        assert_eq!(st.playhead, to);
    }
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    st.seek(7);
    assert_eq!(st.verb("pan next"), Some(Ok(())));
    assert_eq!(st.playhead, 15, "pan next skips the placement point at 10");
    assert_eq!((st.undo_depth(), &st.timeline), (0, &both), "view-only");
}

// ---- STRIAPOINTNAVGAINENVRATE (LEDGER SR10095): the gain point walk on a rated and a reversed clip (named tail block) ----
// NLE-POINT-NAV-GAINENV-RATE was built by SR10024 (`Clip::shown_ticks` on `Clip::shown_at`, the rated `key_at` of SR9972).
// These two tests pin it: the walk stops on the first tick that plays the point, where the schedule hears it
// (`gain_env.at(key_tick(t))`) and the dot is painted (`key_at`). The nav clamp at a skipped last tick (`key_shown`) against
// the unclamped dot paint is SR10024's own owed fold line (NLE-POINT-SHOWN-FOLD), not pinned here.

/// HAND-WORKED: B[0,20)@10 at 2x (ticks 10..20), gain points on source 8 and 30. `key_at(8)` = 10 + (8 << 16) / 0x2_0000
/// = 14 (the old 1x shift said 18); `src_at(14)` = 8; source 30 is outside the window, not shown. `point next` from 10
/// stops at 14, then `NoPoint`; `point prev` from 19 stops at 14; view-only.
#[test]
fn striapointnavgainenvrate_rated_clip_stops_where_heard() {
    let (mut tl, _, b) = base();
    let env = timeline_core::GainEnv::EMPTY.with(8, -600).unwrap().with(30, 0).unwrap();
    let c = Clip { gain_env: env, ..Clip::new(b, 0, 20, 10).at_rate(0x2_0000) };
    assert_eq!(c.end(), 20, "20 source ticks at 2x take 10 timeline ticks");
    assert_eq!(c.gain_env_point_ticks().collect::<Vec<_>>(), vec![14], "hand-worked: source 8 at tick 14, source 30 not shown");
    assert_eq!((c.src_at(14), c.key_tick(14), c.src_at(13)), (8, 8, 6), "tick 14 is the first to play source 8");
    tl.tracks[1].clips = vec![c];
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 14, "hand-worked: not the 1x shift's 18");
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    st.seek(19);
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 14);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
}

/// HAND-WORKED: B[0,20)@10 reversed at 1x (ticks 10..30), gain point on source 8. `key_at(8)` = 10 + (20 - 1 - 8) = 21
/// (the 1x forward shift said 18); `src_at(21)` = 19 - 11 = 8. `point next` from 10 stops at 21, then `NoPoint`; view-only.
#[test]
fn striapointnavgainenvrate_reversed_clip_stops_where_heard() {
    let (mut tl, _, b) = base();
    let env = timeline_core::GainEnv::EMPTY.with(8, -600).unwrap();
    let c = Clip { gain_env: env, ..Clip::new(b, 0, 20, 10).reversed(true) };
    assert_eq!(c.gain_env_point_ticks().collect::<Vec<_>>(), vec![21], "hand-worked: source 8 at tick 21");
    assert_eq!((c.src_at(21), c.key_tick(21)), (8, 8), "tick 21 plays source 8");
    tl.tracks[1].clips = vec![c];
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    st.seek(10);
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 21, "hand-worked: not the forward shift's 18");
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
}

// ---- STRIAPOINTNAVPANRATE (LEDGER SR10096): the `point` words over pan points on a rated and a reversed clip (named tail block) ----
// NLE-POINT-NAV-RATE was built by SR10024 (`Clip::pan_point_ticks` runs `shown_ticks` on `Clip::shown_at`, the rated
// `key_at` of SR9972). tests/mix.rs pins the tick lists and `pan next`; this pins `point prev` / `point next`
// (`EditorState::point_nav` with `all`) over the same pan points.

/// B = source B's 0..10 at tick 10 on A1, pan points (0, -90) and (8, 70), at `rate_q16`, reversed when `rev`.
fn striapointnavpanrate_b(rate_q16: u32, rev: bool) -> Timeline {
    let mut tl = Timeline::new(25);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(b, 0, 10, 10).at_rate(rate_q16).reversed(rev)];
    tl.set_pan_key(0, 0, 0, -90).unwrap().set_pan_key(0, 0, 8, 70).unwrap()
}

/// HAND-WORKED, written, not run. 2x: end 15; `key_at(0)` = 10, `key_at(8)` = 10 + (8 << 16) / 0x2_0000 = 14 (the old 1x
/// shift said 18, past the end); `point next` from 10 stops at 14, then `NoPoint`; `point prev` goes back to 10. Reversed
/// 1x: end 20; `key_at(8)` = 10 + (10 - 1 - 8) = 11, `key_at(0)` = 10 + 9 = 19; `point next` from 10 stops at 11, then 19,
/// then `NoPoint`; `point prev` from 19 stops at 11. View-only: no undo step, the document unchanged.
#[test]
fn striapointnavpanrate_point_words_on_a_rated_clip() {
    use timeline_core::editor::EditorState;
    let tl = striapointnavpanrate_b(0x2_0000, false);
    assert_eq!(tl.tracks[0].clips[0].end(), 15, "10 source ticks at 2x take 5 timeline ticks");
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(10);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 14, "hand-worked: 2x, source 8 at 14, not the 1x shift's 18");
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 10, "hand-worked: source 0 at 10");
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only");

    let tl = striapointnavpanrate_b(0x1_0000, true);
    assert_eq!(tl.tracks[0].clips[0].end(), 20);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    st.seek(10);
    let d0 = st.undo_depth();
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 11, "hand-worked: reversed 1x, source 8 at 11");
    assert_eq!(st.verb("point next"), Some(Ok(())));
    assert_eq!(st.playhead, 19, "hand-worked: reversed 1x, source 0 at 19");
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)));
    assert_eq!(st.verb("point prev"), Some(Ok(())));
    assert_eq!(st.playhead, 11);
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &tl), "view-only");
    println!("striapointnavpanrate: point next stops at 14 (2x), 11 then 19 (reversed 1x) (hand-worked)");
}

// ---- STRIASOURCEUSEDRATE (LEDGER SR10120): `uses_of` on rated and reversed clips keeps src_in..src_out (named tail block) ----

/// V1: X A[0,20)@0 at 2x (len 10), Y A[12,16)@10, R A[30,40)@20 reversed, B[0,5)@30; A1: Z A[38,39)@0, W A[20,30)@10 at
/// 0.5x (len 20). A clip plays its whole source window `src_in..src_out` whatever its rate or direction.
fn striasourceusedrate_tl() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0).at_rate(0x2_0000), Clip::new(a, 12, 16, 10), Clip { reverse: true, ..Clip::new(a, 30, 40, 20) }, Clip::new(b, 0, 5, 30)];
    tl.tracks[1].clips = vec![Clip::new(a, 38, 39, 0), Clip::new(a, 20, 30, 10).at_rate(0x8000)];
    tl.validate().unwrap();
    tl
}

/// Hand-worked: the 2x X plays source 0..20 (src_at(9) = 18), so it overlaps Y 12..16 (a src_in + len rule, 0..10,
/// would miss it); the reversed R plays 39 down to 30 and overlaps Z 38..39; the 0.5x W plays 20..30 and only touches X
/// and R (a src_in + len rule, 20..40, would hit R and Z). `used` selects the same through the one road, no undo step.
#[test]
fn striasourceusedrate_rated_and_reversed_ranges() {
    use timeline_core::editor::EditorState;
    let tl = striasourceusedrate_tl();
    let (x, r, w) = (tl.tracks[0].clips[0], tl.tracks[0].clips[2], tl.tracks[1].clips[1]);
    assert_eq!((x.len(), x.src_at(9)), (10, 18));
    assert_eq!((w.len(), w.src_at(29)), (20, 29));
    assert_eq!((r.src_at(20), r.src_at(29)), (39, 30));
    assert_eq!(tl.uses_of(0, 0, false), vec![(0, 0), (0, 1)]);
    assert_eq!(tl.uses_of(0, 2, false), vec![(0, 2), (1, 0)]);
    assert_eq!(tl.uses_of(1, 1, false), vec![(1, 1)]);
    assert_eq!(tl.uses_of(0, 0, true), vec![(0, 0), (0, 1), (0, 2), (1, 0), (1, 1)]);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.used(false), Ok(2));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    println!("striasourceusedrate: 2x 0..20 -> 2 clips, reversed 30..40 -> 2 clips, 0.5x 20..30 -> alone");
}
// ---- STRIASNAPSHOTHISTORY (LEDGER SR10143): a put-back's undo entry names the version it puts back (named tail block) ----

/// Hand-worked on `base()`: `snapshot` (snap-1), split at 5 (undo 1), `snapshot` (snap-2), `delete` (undo 2), then the
/// bare `snapshot-restore` puts back snap-2 as undo 3 named `snapshot-restore snap-2` (was the bare word); `undo 1` names
/// it; a typed name with extra spaces is named trimmed (undo 4); an empty store refuses the bare word and names nothing.
#[test]
fn striasnapshothistory_put_back_names_the_version() {
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut empty = EditorState::new(tl.clone());
    assert_eq!(empty.snapshot_newest(), None);
    assert_eq!(empty.verb("snapshot-restore"), Some(Err(EditError::Snapshot)), "an empty store");
    assert_eq!(empty.undo_depth(), 0);
    assert!(empty.history(1).is_empty(), "nothing committed, nothing named");
    let mut st = EditorState::new(tl);
    assert_eq!(st.verb("snapshot"), Some(Ok(())));
    assert_eq!(st.snapshot_newest(), Some("snap-1"));
    st.select(0, 0).unwrap();
    st.seek(5);
    assert_eq!(st.verb("split"), Some(Ok(())));
    assert_eq!(st.verb("snapshot"), Some(Ok(())));
    assert_eq!(st.snapshot_newest(), Some("snap-2"));
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2);
    assert_eq!(st.verb("snapshot-restore"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 3, "one commit");
    assert_eq!(st.history(1), vec![(3, Some("snapshot-restore snap-2"))], "the bare put-back names the newest");
    assert_eq!(st.undo_jump_word("undo 1").as_deref(), Some("undo 1: back to before \"snapshot-restore snap-2\""));
    assert!(st.redo());
    assert_eq!(st.history(1), vec![(3, Some("snapshot-restore snap-2"))], "redo keeps the name");
    assert_eq!(st.verb("snapshot-restore   snap-1"), Some(Ok(())));
    assert_eq!(st.history(1), vec![(4, Some("snapshot-restore snap-1"))], "a typed name, trimmed");
    println!("striasnapshothistory: bare snapshot-restore -> 'snapshot-restore snap-2'; spaced name trimmed; empty store names nothing");
}
// ---- STRIACLIPREPLACELINK (LEDGER SR10144): `replace all` follows the clip link (named tail block) ----

/// A, B, C 50 ticks; V1, A1, A2. V1: A 13..23 at 2 (group 7), B 0..10 at 20. A1: A 11..21 at 0 (group 7: the sound leads
/// by 2 and ends 2 early, in sync), B 0..10 at 20. A2: A 13..23 at 2 (an UNLINKED mirror of V1's clip 0). B lays video and
/// audio; C is on no track.
fn striaclipreplacelink_state() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_source("C", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip { group: 7, ..Clip::new(a, 13, 23, 2) }, Clip::new(b, 0, 10, 20)];
    tl.tracks[1].clips = vec![Clip { group: 7, ..Clip::new(a, 11, 21, 0) }, Clip::new(b, 0, 10, 20)];
    tl.tracks[2].clips = vec![Clip::new(a, 13, 23, 2)];
    tl.validate().unwrap();
    timeline_core::editor::EditorState::new(tl)
}

/// Hand-worked. B at 30, V1's clip selected: V1 0 -> B 30..40 at 2; its linked A1 mate (another start and length, no
/// mirror) -> B 28..38 at 0 (30 + (11 - 13)); both keep group 7; A2's unlinked mirror is left alone (the link, instead of
/// the mirror rule); ONE undo step, undo restores. With the sound selected and B at 28 the picture follows: V1 0 -> B
/// 30..40 (28 + (13 - 11)).
#[test]
fn striaclipreplacelink_replace_all_follows_the_link() {
    let mut st = striaclipreplacelink_state();
    let tl0 = st.timeline.clone();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("source B"), Some(Ok(())));
    st.source_seek(30).unwrap();
    let depth = st.undo_depth();
    assert_eq!(st.verb("replace all"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[0], Clip { src: SourceId(1), src_in: 30, src_out: 40, ..tl0.tracks[0].clips[0] });
    assert_eq!(st.timeline.tracks[1].clips[0], Clip { src: SourceId(1), src_in: 28, src_out: 38, ..tl0.tracks[1].clips[0] });
    assert_eq!((st.timeline.tracks[0].clips[0].group, st.timeline.tracks[1].clips[0].group), (7, 7));
    assert_eq!(st.timeline.tracks[2], tl0.tracks[2], "A2: an unlinked mirror beside a linked clip is left alone");
    assert_eq!(st.timeline.tracks[0].clips[1], tl0.tracks[0].clips[1]);
    assert_eq!(st.timeline.tracks[1].clips[1], tl0.tracks[1].clips[1]);
    assert_eq!(st.undo_depth(), depth + 1);
    assert!(st.undo());
    assert_eq!(st.timeline.tracks, tl0.tracks);
    let mut st = striaclipreplacelink_state();
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("source B"), Some(Ok(())));
    st.source_seek(28).unwrap();
    assert_eq!(st.verb("replace all"), Some(Ok(())));
    let (v, s) = (st.timeline.tracks[0].clips[0], st.timeline.tracks[1].clips[0]);
    assert_eq!((v.src, v.src_in, v.src_out, v.at), (SourceId(1), 30, 40, 2));
    assert_eq!((s.src, s.src_in, s.src_out, s.at), (SourceId(1), 28, 38, 0));
    assert_eq!(st.timeline.tracks[2], tl0.tracks[2]);
    println!("striaclipreplacelink: B at 30 -> V1 B 30..40 at 2, linked A1 B 28..38 at 0, unlinked A2 kept");
}

/// Hand-worked. C laid on V1 only (kinds [Video]): V1 0 -> C 30..40 at 2; the linked A1 mate (a kind C does not lay) is
/// left alone.
#[test]
fn striaclipreplacelink_mate_on_an_unlaid_kind_is_left_alone() {
    let mut st = striaclipreplacelink_state();
    st.timeline.tracks[0].clips.push(Clip::new(SourceId(2), 0, 10, 40));
    let tl0 = st.timeline.clone();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("source C"), Some(Ok(())));
    st.source_seek(30).unwrap();
    assert_eq!(st.verb("replace all"), Some(Ok(())));
    let v = st.timeline.tracks[0].clips[0];
    assert_eq!((v.src, v.src_in, v.src_out, v.at), (SourceId(2), 30, 40, 2));
    assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "audio: C lays no audio");
}

/// Hand-worked. The linked A1 mate plays reel C, not V1's reel A (another recording): with B at 30, V1 0 -> B 30..40 and
/// the mate is left alone (seat narrowing; owed NLE-CLIP-REPLACE-LINK-OTHERREEL).
#[test]
fn striaclipreplacelink_mate_from_another_reel_is_left_alone() {
    let mut st = striaclipreplacelink_state();
    st.timeline.tracks[1].clips[0].src = SourceId(2);
    let tl0 = st.timeline.clone();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("source B"), Some(Ok(())));
    st.source_seek(30).unwrap();
    assert_eq!(st.verb("replace all"), Some(Ok(())));
    let v = st.timeline.tracks[0].clips[0];
    assert_eq!((v.src, v.src_in, v.src_out, v.at), (SourceId(1), 30, 40, 2));
    assert_eq!(st.timeline.tracks[1], tl0.tracks[1], "A1: the mate's old reel is C, not A");
    assert_eq!(st.timeline.tracks[2], tl0.tracks[2]);
}

/// Hand-worked. B at 1: V1 0 fits (1..11) but the linked A1 mate would start at 1 + (11 - 13) = -1: the whole word is
/// refused `Negative`, nothing committed.
#[test]
fn striaclipreplacelink_a_refused_mate_refuses_the_word() {
    let mut st = striaclipreplacelink_state();
    let tl0 = st.timeline.clone();
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("source B"), Some(Ok(())));
    st.source_seek(1).unwrap();
    let depth = st.undo_depth();
    assert_eq!(st.verb("replace all"), Some(Err(EditError::Negative)));
    assert_eq!((st.timeline.tracks.clone(), st.undo_depth()), (tl0.tracks.clone(), depth));
}
// ---- STRIACOPYPASTETRANS (LEDGER SR10147): paste carries the joins between copied neighbours (named tail block) ----

/// SR854's pair: V1 and A1 each A 13..23 at 0, B 0..10 at 10 (sources 50 ticks). The timeline ends at 20 and `seek` clamps
/// the playhead to `0..=end`, so these tests seek 20, the furthest paste point (first compile, SR10077 round eight).
fn striacopypastetrans_pair() -> timeline_core::editor::EditorState {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    for t in 0..2 {
        tl.tracks[t].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
    }
    timeline_core::editor::EditorState::new(tl)
}

/// The pair with a Dissolve of 2, ease In, on V1's cut at 10, both V1 clips selected.
fn striacopypastetrans_dissolved() -> timeline_core::editor::EditorState {
    let mut st = striacopypastetrans_pair();
    st.timeline = st.timeline.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    st.timeline.tracks[0].transitions[0].ease = timeline_core::Ease::In;
    st.select(0, 0).unwrap();
    st.select_add(0, 1).unwrap();
    st
}

fn striacopypastetrans_cuts(st: &timeline_core::editor::EditorState) -> Vec<i64> {
    st.timeline.tracks[0].transitions.iter().map(|x| x.at).collect()
}

/// Hand-worked: copy A@0 and B@10, seek 20, paste: A@20, B@30, and the dissolve laid again on the pasted cut at 30
/// (kind, dur 2, ease In carried); ONE undo step, and undo gives the copy-time timeline back.
#[test]
fn striacopypastetrans_paste_carries_the_transition() {
    let mut st = striacopypastetrans_dissolved();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(20);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 10, 20, 30]);
    assert_eq!(striacopypastetrans_cuts(&st), vec![10, 30]);
    let x = st.timeline.tracks[0].transitions[1];
    assert_eq!((x.kind, x.dur, x.ease, x.from_black, x.to_black), (timeline_core::TransitionKind::Dissolve, 2, timeline_core::Ease::In, false, false));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    println!("striacopypastetrans: paste at 20 lays the dissolve again at 30, one step, undo restores");
}

/// Hand-worked: an equal-power crossfade of 3 on A1's cut at 10; copy A1's pair, seek 20, paste: (1, 30, 3, EqualPower)
/// beside the original (1, 10, 3, EqualPower).
#[test]
fn striacopypastetrans_paste_carries_the_audio_xfade() {
    let mut st = striacopypastetrans_pair();
    st.timeline = st.timeline.add_audio_xfade(1, 10, 3, timeline_core::Curve::EqualPower).unwrap();
    st.select(1, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(20);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    let got: Vec<(usize, i64, i64, timeline_core::Curve)> = st.timeline.audio_xfades.iter().map(|x| (x.track, x.at, x.dur, x.curve)).collect();
    assert_eq!(got, vec![(1, 10, 3, timeline_core::Curve::EqualPower), (1, 30, 3, timeline_core::Curve::EqualPower)]);
    println!("striacopypastetrans: paste at 20 lays the crossfade again at 30");
}

/// Hand-worked: `paste-insert` at 20 (nothing at or after 20 to push) and, after undo, `paste-over` at 20 (nothing to
/// carve) each land A@20, B@30 with the dissolve at 30 beside the original at 10.
#[test]
fn striacopypastetrans_paste_insert_and_over_carry() {
    let mut st = striacopypastetrans_dissolved();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(20);
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    assert_eq!(striacopypastetrans_cuts(&st), vec![10, 30]);
    assert!(st.undo());
    assert_eq!(striacopypastetrans_cuts(&st), vec![10]);
    st.seek(20);
    assert_eq!(st.verb("paste-over"), Some(Ok(())));
    assert_eq!(striacopypastetrans_cuts(&st), vec![10, 30]);
    println!("striacopypastetrans: paste-insert and paste-over at 20 lay the dissolve at 30");
}

/// Hand-worked: only B selected (the dissolve sits on its head, the set's outer edge): copy, seek 20, paste lands B@20
/// with a hard cut; the transitions stay [10].
#[test]
fn striacopypastetrans_outer_edge_not_carried() {
    let mut st = striacopypastetrans_dissolved();
    st.select(0, 1).unwrap();
    assert_eq!(st.set, vec![(0, 1)]);
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(20);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 10, 20]);
    assert_eq!(striacopypastetrans_cuts(&st), vec![10]);
    println!("striacopypastetrans: a join on the outer edge is not carried");
}

/// Hand-worked: the joins are the copy-time snapshot: copy the pair, take the dissolve off the cut at 10, paste at 20:
/// the pasted cut at 30 still gets it, the cut at 10 has none.
#[test]
fn striacopypastetrans_joins_are_the_copy_time_snapshot() {
    let mut st = striacopypastetrans_dissolved();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.timeline = st.timeline.remove_transition(0, 10).unwrap();
    st.seek(20);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    assert_eq!(striacopypastetrans_cuts(&st), vec![30]);
    println!("striacopypastetrans: a join removed after the copy is still laid on the paste");
}

/// Hand-worked: copy the pair, then select A alone and copy again: the new clipboard holds no join, so paste at 20
/// lands A@20 alone and the transitions stay [10].
#[test]
fn striacopypastetrans_a_new_copy_drops_old_joins() {
    let mut st = striacopypastetrans_dissolved();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.select(0, 0).unwrap();
    assert_eq!(st.set, vec![(0, 0)]);
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(20);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 10, 20]);
    assert_eq!(striacopypastetrans_cuts(&st), vec![10]);
    println!("striacopypastetrans: a new copy drops the old joins");
}
// ---- STRIATOPTAILRATE (LEDGER SR10130): top / tail / extend on a 2x clip, forward and reversed (named tail block) ----

/// The STRIATOPTAIL fixture with clip `idx` of V1 played forward at `rate_q16`.
fn striatoptailrate_state(idx: usize, rate_q16: u32) -> timeline_core::editor::EditorState {
    let mut st = striatoptail_state(false);
    let c = st.timeline.tracks[0].clips[idx];
    st.timeline.tracks[0].clips[idx] = c.at_rate(rate_q16);
    timeline_core::editor::EditorState::new(st.timeline)
}

/// Forward B at 2x (B[0,10)@10 spans 10..15), playhead 12 (shows 4). Hand-worked: `top` is `trim_in` at 4 (B[4,10)@12, still
/// 4 at 12), `tail` `trim_out` at 4 (B[0,4)@10..12), `top-ripple` `ripple_trim_in` at 4 (B 10..13, A2 25 -> 23),
/// `tail-ripple` `ripple_trim_out` at 4 (B 10..12, A2 -> 22); one undo step each, selection and playhead kept.
#[test]
fn striatoptailrate_forward_top_tail() {
    let tl0 = striatoptailrate_state(1, 0x2_0000).timeline;
    assert_eq!(tl0.tracks[0].clips[1].end(), 15);
    assert_eq!(tl0.tracks[0].clips[1].src_at(12), 4);
    let want = [
        ("top", tl0.trim_in(0, 1, 4).unwrap()),
        ("tail", tl0.trim_out(0, 1, 4).unwrap()),
        ("top-ripple", tl0.ripple_trim_in(0, 1, 4).unwrap()),
        ("tail-ripple", tl0.ripple_trim_out(0, 1, 4).unwrap()),
    ];
    for (w, tl) in want {
        let mut st = striatoptailrate_state(1, 0x2_0000);
        st.select(0, 1).unwrap();
        st.seek(12);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, tl, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, 12, Some((0, 1))), "{w}");
        assert!(st.undo());
        assert_eq!(st.timeline, tl0, "{w}: one undo step");
    }
    let c = |w: &str, i: usize| {
        let mut st = striatoptailrate_state(1, 0x2_0000);
        st.select(0, 1).unwrap();
        st.seek(12);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        st.timeline.tracks[0].clips[i]
    };
    assert_eq!((c("top", 1).src_in, c("top", 1).at, c("top", 1).end()), (4, 12, 15));
    assert_eq!(c("top", 1).src_at(12), 4);
    assert_eq!((c("tail", 1).src_out, c("tail", 1).at, c("tail", 1).end()), (4, 10, 12));
    assert_eq!(c("tail", 2).at, 25);
    assert_eq!((c("top-ripple", 1).at, c("top-ripple", 1).end(), c("top-ripple", 2).at), (10, 13, 23));
    assert_eq!((c("tail-ripple", 1).end(), c("tail-ripple", 2).at), (12, 22));
    println!("striatoptailrate: 2x B at 12 -> top B[4,10)@12, tail B[0,4)@10, top-ripple A2@23, tail-ripple A2@22");
}

/// Forward 2x, hand-worked: B selected, `extend-out` at 18 is `trim_out` at 16 (B[0,16)@10..18, 14 at 17, 8 at 14 as before)
/// and `extend-out-ripple` `ripple_trim_out` at 16 (A2 25 -> 28); A2 at 2x (25..30) selected, `extend-in` at 22 is `trim_in`
/// at 17 (A[17,33)@22, 17 at 22, 23 at 25 as before).
#[test]
fn striatoptailrate_forward_extend() {
    let tl0 = striatoptailrate_state(1, 0x2_0000).timeline;
    for (w, want) in [("extend-out", tl0.trim_out(0, 1, 16).unwrap()), ("extend-out-ripple", tl0.ripple_trim_out(0, 1, 16).unwrap())] {
        let mut st = striatoptailrate_state(1, 0x2_0000);
        st.select(0, 1).unwrap();
        st.seek(18);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, 18, Some((0, 1))), "{w}");
    }
    let b = tl0.trim_out(0, 1, 16).unwrap().tracks[0].clips[1];
    assert_eq!((b.at, b.end(), b.src_at(17), b.src_at(14)), (10, 18, 14, 8));
    assert_eq!(tl0.ripple_trim_out(0, 1, 16).unwrap().tracks[0].clips[2].at, 28);
    let tl2 = striatoptailrate_state(2, 0x2_0000).timeline;
    assert_eq!(tl2.tracks[0].clips[2].end(), 30);
    let mut st = striatoptailrate_state(2, 0x2_0000);
    st.select(0, 2).unwrap();
    st.seek(22);
    assert_eq!(st.verb("extend-in"), Some(Ok(())));
    assert_eq!(st.timeline, tl2.trim_in(0, 2, 17).unwrap());
    assert_eq!(st.undo_depth(), 1);
    let a = st.timeline.tracks[0].clips[2];
    assert_eq!((a.src_in, a.at, a.end(), a.src_at(22), a.src_at(25)), (17, 22, 30, 17, 23));
    println!("striatoptailrate: 2x extend-out at 18 -> B[0,16)@10, ripple A2@28; extend-in at 22 -> A[17,33)@22");
}

/// Reversed 2x, hand-worked. B (10..15, shows 5 at 12) selected at 12: `top-ripple` is `ripple_trim_out` at 6 (B[0,6)@10..13,
/// 5 at 10, A2 25 -> 23), `tail-ripple` `ripple_trim_in` at 6 (B[6,10)@10..12, 7 at 11 as before, A2 -> 22). A (0..5,
/// shows 22 at 0) selected: `extend-out` at 8 is `trim_in` at 7 (A[7,23)@0..8, 22 at 0, 14 at 4 as before, 8 at 7). A2
/// (25..30, shows 32 at 25) selected: `extend-in` at 22 is `trim_out` at 39 (A[23,39)@22..30, 38 at 22, 32 at 25 as before).
/// (`seek` clamps to the timeline's end, so an extend-out past the LAST clip cannot be driven: A, the first clip, carries it.)
#[test]
fn striatoptailrate_reversed_ripples_and_extend() {
    let tl0 = striatoptailreverse_state(1, 0x2_0000).timeline;
    assert_eq!(tl0.tracks[0].clips[1].src_at(12), 5);
    for (w, want) in [("top-ripple", tl0.ripple_trim_out(0, 1, 6).unwrap()), ("tail-ripple", tl0.ripple_trim_in(0, 1, 6).unwrap())] {
        let mut st = striatoptailreverse_state(1, 0x2_0000);
        st.select(0, 1).unwrap();
        st.seek(12);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, 12, Some((0, 1))), "{w}");
    }
    let top = tl0.ripple_trim_out(0, 1, 6).unwrap();
    assert_eq!((top.tracks[0].clips[1].at, top.tracks[0].clips[1].end(), top.tracks[0].clips[1].src_at(10)), (10, 13, 5));
    assert_eq!(top.tracks[0].clips[2].at, 23);
    let tail = tl0.ripple_trim_in(0, 1, 6).unwrap();
    assert_eq!((tail.tracks[0].clips[1].at, tail.tracks[0].clips[1].end(), tail.tracks[0].clips[1].src_at(11)), (10, 12, 7));
    assert_eq!(tail.tracks[0].clips[2].at, 22);
    let tl1 = striatoptailreverse_state(0, 0x2_0000).timeline;
    assert_eq!((tl1.tracks[0].clips[0].end(), tl1.tracks[0].clips[0].src_at(0)), (5, 22));
    let tl2 = striatoptailreverse_state(2, 0x2_0000).timeline;
    assert_eq!((tl2.tracks[0].clips[2].end(), tl2.tracks[0].clips[2].src_at(25)), (30, 32));
    for (idx, w, ph, want) in [(0, "extend-out", 8, tl1.trim_in(0, 0, 7).unwrap()), (2, "extend-in", 22, tl2.trim_out(0, 2, 39).unwrap())] {
        let mut st = striatoptailreverse_state(idx, 0x2_0000);
        st.select(0, idx).unwrap();
        st.seek(ph);
        assert_eq!(st.verb(w), Some(Ok(())), "{w}");
        assert_eq!(st.timeline, want, "{w}");
        assert_eq!((st.undo_depth(), st.playhead, st.selection), (1, ph, Some((0, idx))), "{w}");
    }
    let out = tl1.trim_in(0, 0, 7).unwrap().tracks[0].clips[0];
    assert_eq!((out.at, out.end(), out.src_at(0), out.src_at(4), out.src_at(7)), (0, 8, 22, 14, 8));
    let inn = tl2.trim_out(0, 2, 39).unwrap().tracks[0].clips[2];
    assert_eq!((inn.at, inn.end(), inn.src_at(22), inn.src_at(25)), (22, 30, 38, 32));
    println!("striatoptailrate: reversed 2x top-ripple A2@23, tail-ripple A2@22; extend-out at 8 A[7,23)@0, extend-in at 22 A[23,39)@22");
}
// ---- STRIAROLLRATE (LEDGER SR10131): a roll with a rated or reversed clip on either side (named tail block) ----

/// base()'s sources (A 100, B 60) with V1 laid as `clips`.
fn striarollrate_tl(clips: Vec<Clip>) -> Timeline {
    let (mut tl, _a, _b) = base();
    tl.tracks[0].clips = clips;
    tl.validate().unwrap();
    tl
}

/// A 2x src 0..20 at 0 (len 10), B 1x src 20..30 at 10, C 1x src 50..60 at 20.
fn striarollrate_fast_out() -> Timeline {
    let (a, b) = (SourceId(0), SourceId(1));
    striarollrate_tl(vec![Clip::new(a, 0, 20, 0).at_rate(0x2_0000), Clip::new(b, 20, 30, 10), Clip::new(a, 50, 60, 20)])
}

/// Hand-worked: +2 moves the cut 10 -> 12 (A src_out 0 + 2 * 12 = 24), B's in 22 at 12, C stays at 20.
#[test]
fn striarollrate_rated_out_side() {
    let (a, b) = (SourceId(0), SourceId(1));
    let tl = striarollrate_fast_out();
    let s = tl.roll(0, 0, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 24, 0).at_rate(0x2_0000), Clip::new(b, 22, 30, 12), Clip::new(a, 50, 60, 20)]);
    assert_eq!(s.end(), tl.end(), "the track's length stays");
    assert_eq!(s.roll(0, 0, -2), Ok(tl.clone()), "rolled back: the original");
}

/// Hand-worked: B 2x src 20..40 at 10 (len 10). +2: B src_in 20 + 2 * 2 = 24 at 12 (len 8); -2: 20 - 4 = 16 at 8 (len 12).
#[test]
fn striarollrate_rated_in_side() {
    let (a, b) = (SourceId(0), SourceId(1));
    let tl = striarollrate_tl(vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 40, 10).at_rate(0x2_0000), Clip::new(a, 50, 60, 20)]);
    let s = tl.roll(0, 0, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 12, 0), Clip::new(b, 24, 40, 12).at_rate(0x2_0000), Clip::new(a, 50, 60, 20)]);
    let m = tl.roll(0, 0, -2).unwrap();
    assert_eq!(m.tracks[0].clips, vec![Clip::new(a, 0, 8, 0), Clip::new(b, 16, 40, 8).at_rate(0x2_0000), Clip::new(a, 50, 60, 20)]);
    assert_eq!((s.end(), m.end()), (tl.end(), tl.end()));
}

/// Hand-worked: A 0.5x src 0..10 (len 20). +1 would end A at floor(21 / 2) * 2 = 20, not 21: `OffGrid`. +2: A 0..11 (len 22).
#[test]
fn striarollrate_half_speed_frame_grid() {
    let (a, b) = (SourceId(0), SourceId(1));
    let tl = striarollrate_tl(vec![Clip::new(a, 0, 10, 0).at_rate(0x8000), Clip::new(b, 20, 30, 20)]);
    assert_eq!(tl.roll(0, 0, 1), Err(EditError::OffGrid));
    let s = tl.roll(0, 0, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 0, 11, 0).at_rate(0x8000), Clip::new(b, 22, 30, 22)]);
    assert_eq!(s.end(), tl.end());
}

/// Hand-worked: A reversed 1x src 5..15 (its head shows 14, its end shows 5). +2: A's src_in 15 - 12 = 3, the head still 14.
#[test]
fn striarollrate_reversed_out_side() {
    let (a, b) = (SourceId(0), SourceId(1));
    let rev = Clip { reverse: true, ..Clip::new(a, 5, 15, 0) };
    let tl = striarollrate_tl(vec![rev, Clip::new(b, 20, 30, 10)]);
    let s = tl.roll(0, 0, 2).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip { src_in: 3, ..rev }, Clip::new(b, 22, 30, 12)]);
    assert_eq!((tl.tracks[0].clips[0].src_at(0), s.tracks[0].clips[0].src_at(0)), (14, 14), "the frame at A's head stays");
}

/// The editor's `roll <d>` word takes the same road: one undo step.
#[test]
fn striarollrate_editor_word() {
    use timeline_core::editor::EditorState;
    let tl = striarollrate_fast_out();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    let depth = st.undo_depth();
    assert_eq!(st.verb("roll 2"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.roll(0, 0, 2).unwrap(), depth + 1));
    println!("striarollrate: 2x out side +2 -> cut at 12, C at 20; 0.5x +1 -> {}", EditError::OffGrid);
}
// ---- STRIATRACKCLEARLINK (LEDGER SR10138): a cleared clip's partner left alone is unlinked (named tail block) ----

/// Hand-worked on `striacliplink_linked` (V1 A[0,10)@0 g1 + B@10 g0; A1 the same): `clear_track(0)` empties V1 and A1's A,
/// now alone in group 1, goes to group 0 (every other field kept); `clear_track_span(1, MIN, 10)` removes A1's A (end 10)
/// and V1's A goes to group 0, V1's B untouched.
#[test]
fn striatrackclearlink_lone_partner_unlinked() {
    let tl = striacliplink_linked();
    let v = tl.clear_track(0).unwrap();
    assert!(v.tracks[0].clips.is_empty());
    assert_eq!(v.tracks[1].clips.iter().map(|c| c.group).collect::<Vec<_>>(), vec![0, 0], "the lone partner is unlinked");
    assert_eq!(v.tracks[1].clips[0], Clip { group: 0, ..tl.tracks[1].clips[0] }, "only the group changes");
    assert_eq!(v.tracks[1].clips[1], tl.tracks[1].clips[1]);
    let a = tl.clear_track_span(1, i64::MIN, 10).unwrap();
    assert_eq!(a.tracks[1].clips, vec![tl.tracks[1].clips[1]]);
    assert_eq!(a.tracks[0].clips[0], Clip { group: 0, ..tl.tracks[0].clips[0] }, "V1's A was A1's A's partner");
    assert_eq!(a.tracks[0].clips[1], tl.tracks[0].clips[1]);
    println!("striatrackclearlink: V1 cleared unlinks A1's lone partner; A1's A cleared unlinks V1's");
}

/// Hand-worked: with a third member A2 A[0,10)@0 in group 1, `clear_track(0)` leaves A1's A and A2's A, two survivors,
/// still linked to each other.
#[test]
fn striatrackclearlink_two_survivors_stay_linked() {
    let mut tl = striacliplink_linked();
    let a2 = tl.add_track(Kind::Audio);
    let c = tl.tracks[1].clips[0];
    tl.tracks[a2].clips = vec![c];
    tl.validate().unwrap();
    let v = tl.clear_track(0).unwrap();
    assert_eq!((v.tracks[1].clips[0].group, v.tracks[a2].clips[0].group), (1, 1));
    assert_eq!(v.mates(1, 0), vec![(1, 0), (a2, 0)]);
    println!("striatrackclearlink: two survivors keep their group");
}

/// Hand-worked: with A1 locked, `clear_track(0)` leaves A1 byte-identical (its A keeps a lone group 1: owed
/// NLE-TRACK-CLEAR-LINK-LOCKED), so the word is let through by the lock guard as one undo step.
#[test]
fn striatrackclearlink_locked_partner_keeps_group() {
    let lk = striacliplink_linked().set_track_lock(1, true).unwrap();
    assert_eq!(lk.clear_track(0).unwrap().tracks[1], lk.tracks[1]);
    let mut st = EditorState::new(lk.clone());
    assert_eq!(st.verb("track-clear 0"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert!(st.timeline.tracks[0].clips.is_empty());
    assert_eq!(st.timeline.tracks[1], lk.tracks[1]);
    println!("striatrackclearlink: a locked partner keeps its group; the lock guard lets the clear through");
}

/// The word: the unlink rides the clear's one commit; undo puts group 1 back on both clips.
#[test]
fn striatrackclearlink_one_undo_step() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("track-clear 0"), Some(Ok(())));
    assert_eq!((st.undo_depth(), st.timeline.tracks[1].clips[0].group), (1, 0));
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("striatrackclearlink: clear and unlink are one undo step");
}

/// An unlinked timeline clears exactly as before: SR9321's fixture holds no group, so A1 stays byte-identical.
#[test]
fn striatrackclearlink_unlinked_unchanged() {
    let tl = striatrackclear_tl();
    let v = tl.clear_track(0).unwrap();
    assert_eq!((&v.tracks[1], &v.audio_xfades), (&tl.tracks[1], &tl.audio_xfades));
    assert!(v.tracks.iter().flat_map(|t| t.clips.iter()).all(|c| c.group == 0));
    println!("striatrackclearlink: no group, nothing unlinked");
}

// ---- STRIAEXTRACTXFADELOCKS (LEDGER SR10151): a locked track's joins left whole by the range lift (named tail block) ----

/// striaextractxfadetrim_wide() (V1 = A1 = A[0,10)@0 B[20,30)@10, Dissolve V1 at 10 dur 4, explicit audio crossfade A1 at
/// 10 dur 4) with one track locked. Hand-worked: over 12..15 the unlocked track's join (window 10..14) is trimmed to dur 2
/// and the locked track's join stays at dur 4 with its clips; over 10..15 the unlocked join ON the in mark goes and the
/// locked one stays. `lift-marks` over 12..15 with A1 locked is taken, ONE undo step (before SR10151 it was refused
/// `Locked`: `fit_edge_decor` trimmed A1's crossfade and the commit's lock guard saw it). With V1 locked instead the lift
/// over 12..15 refuses `LockedJoin` (SR10225), over 10..15 it is taken.
#[test]
fn striaextractxfadelocks_locked_joins_stay() {
    use timeline_core::editor::EditorState;
    let x = striaextractxfadetrim_wide().set_track_lock(1, true).unwrap();
    let (a, b) = (SourceId(0), SourceId(1));
    let lifted = x.lift_range(12, 15).unwrap();
    assert_eq!(lifted.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 22, 10), Clip::new(b, 25, 30, 15)]);
    let t = lifted.tracks[0].transitions[0];
    assert_eq!((lifted.tracks[0].transitions.len(), t.at, t.dur, t.want), (1, 10, 2, Some(4)));
    assert_eq!(lifted.tracks[1], x.tracks[1], "the locked track keeps its clips and joins");
    assert_eq!(lifted.audio_xfades, x.audio_xfades, "the locked track's crossfade stays at dur 4");
    assert_eq!(x.range_decor_counts(12, 15), Ok((0, 1)));
    let on_in = x.lift_range(10, 15).unwrap();
    assert!(on_in.tracks[0].transitions.is_empty());
    assert_eq!(on_in.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 25, 30, 15)]);
    assert_eq!(on_in.audio_xfades, x.audio_xfades);
    assert_eq!(x.range_decor_counts(10, 15), Ok((1, 0)));
    let marked = x.set_marks((Some(12), Some(15))).unwrap();
    let mut st = EditorState::new(marked.clone());
    assert_eq!(st.marks_locked("lift-marks"), vec![1]);
    assert_eq!(st.verb("lift-marks"), Some(Ok(())), "was Some(Err(Locked))");
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline, marked.lift_range(12, 15).unwrap());
    // SR10225, V1 locked: over 12..15 the locked Dissolve (dur 4) stays and still pairs with A1's cut at 10 (NLE3b), and
    // the lift would leave A1's incoming B[20,22) 2 ticks long, too short for that crossfade. The locked track is never
    // changed, so the lift refuses by name (`LockedJoin`, not a bare `Handle`) and nothing moves; over 10..15 A1's
    // incoming goes whole, the cut is gone, nothing pairs, and the lift is taken with V1 as it was.
    let v_locked = striaextractxfadetrim_wide().set_track_lock(0, true).unwrap();
    assert_eq!(v_locked.lift_range(12, 15), Err(EditError::LockedJoin));
    assert_eq!(v_locked.range_decor_counts(12, 15), Ok((0, 1)), "the decor step alone still trims A1's own crossfade");
    let vm = v_locked.set_marks((Some(12), Some(15))).unwrap();
    let mut sv = EditorState::new(vm.clone());
    assert_eq!(sv.verb("lift-marks"), Some(Err(EditError::LockedJoin)));
    assert_eq!((&sv.timeline, sv.undo_depth()), (&vm, 0), "refused: nothing moved");
    assert_eq!(timeline_core::editor::refusal_note("lift-marks", &EditError::LockedJoin), "lift-marks: a locked track's transition needs more of an audio clip than the edit leaves; unlock that track");
    let kept = v_locked.lift_range(10, 15).unwrap();
    assert_eq!(kept.tracks[0], v_locked.tracks[0], "the locked V1 keeps its clips and its Dissolve at dur 4");
    assert!(kept.audio_xfades.is_empty(), "A1's crossfade on the in mark goes with its incoming clip");
    println!("striaextractxfadelocks: A1 locked, lift 12..15 -> dissolve dur {}, A1 crossfade dur {}", t.dur, lifted.audio_xfades[0].dur);
}
// ---- STRIACLIPSWAPEDGEPLAIN (LEDGER SR10162): a plain transition on an outer run edge stays on its tick (named tail block) ----

/// V1 A[0,10)@0 | B[20,30)@10 | A[40,45)@20 with an eased dissolve 2 on the cut at 20 (the span's tail, butted to
/// A[40,45) outside the runs): the swap leaves it on 20, now between A[0,10)@10 and A[40,45) (handle 90, incoming 5,
/// hand-worked), kind, length and ease kept; swapping back is the original.
#[test]
fn striaclipswapedgeplain_tail_stays_on_the_span_tail() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    let mut g = g.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    g.tracks[0].transitions[0].ease = timeline_core::Ease::In;
    g.validate().unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_clips(0, 0).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10), Clip::new(a, 40, 45, 20)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 20, ..x0 }], "the dissolve joins A[0,10) and A[40,45) now");
    assert_eq!(s.swap_clips(0, 0).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgeplain: dissolve 2 (ease in) kept at 20, now after A");
}

/// V1 A[40,50)@0 | A[0,10)@10 | B[20,30)@20 with a dissolve 3 on the cut at 10 (the span's head, butted to A[40,50)
/// outside the runs): `swap_runs(0, 1, 2, 3)` gives B@10, A[0,10)@20 and the dissolve on 10 between A[40,50) and B
/// (handle 50, incoming 10, hand-worked); swapping back is the original.
#[test]
fn striaclipswapedgeplain_head_stays_on_the_span_head() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 40, 50, 0), Clip::new(a, 0, 10, 10), Clip::new(b, 20, 30, 20)];
    let g = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let x0 = g.tracks[0].transitions[0];
    let s = g.swap_runs(0, 1, 2, 3).unwrap();
    assert_eq!(s.tracks[0].clips, vec![Clip::new(a, 40, 50, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 0, 10, 20)]);
    assert_eq!(s.tracks[0].transitions, vec![timeline_core::Transition { at: 10, ..x0 }], "the dissolve joins A[40,50) and B now");
    assert_eq!(s.swap_runs(0, 1, 2, 3).unwrap(), g, "swapping back is the original");
    println!("striaclipswapedgeplain: dissolve 3 kept at 10, now before B");
}

/// Refusals named `Swap` by the model handle check: the new incoming at the head is 2 ticks under a dissolve of 3; the
/// new outgoing at the tail is B[50,60), which has no handle past 60 (hand-worked).
#[test]
fn striaclipswapedgeplain_refusals() {
    use timeline_core::TransitionKind::Dissolve;
    let (tl, a, b) = base();
    let mut s = tl.clone();
    s.tracks[0].clips = vec![Clip::new(a, 40, 50, 0), Clip::new(a, 0, 10, 10), Clip::new(a, 60, 62, 20)];
    let s = s.add_transition(0, 10, Dissolve, 3).unwrap();
    assert_eq!(s.swap_runs(0, 1, 2, 3), Err(EditError::Swap), "A[60,62) is 2 ticks, the dissolve 3");
    let mut h = tl.clone();
    h.tracks[0].clips = vec![Clip::new(b, 50, 60, 0), Clip::new(a, 0, 10, 10), Clip::new(a, 40, 45, 20)];
    let h = h.add_transition(0, 20, Dissolve, 2).unwrap();
    assert_eq!(h.swap_clips(0, 0), Err(EditError::Swap), "B as the new outgoing at 20 has no handle past 60");
    println!("striaclipswapedgeplain: short incoming, no handle -> {}", EditError::Swap);
}

/// A1 mirrors V1 (A[0,10)@0 | B[20,30)@10 | A[40,45)@20) under V1's dissolve 2 at 20, so A1 crossfades B into A[40,45)
/// at 20. The bare `swap-next` would leave V1's dissolve after A and part A1's crossfade: `SwapFade`, no undo step. The
/// sync word swaps A1 too, one undo step, and A1's crossfade at 20 is back (outgoing A[0,10), handle 90; hand-worked).
#[test]
fn striaclipswapedgeplain_bare_word_parts_audio_sync_follows() {
    use timeline_core::editor::EditorState;
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 20)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    let fade = Some(Crossfade { at: 20, dur: 2, curve: Curve::Linear, partner: Partner::Clip });
    assert_eq!(g.crossfade_at(1, 2), fade);
    let mut st = EditorState::new(g.clone());
    st.select(0, 0).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("swap-next"), Some(Err(EditError::SwapFade)));
    assert_eq!((st.undo_depth(), &st.timeline), (d0, &g), "nothing moved");
    assert_eq!(st.verb("swap-next sync"), Some(Ok(())));
    assert_eq!(st.undo_depth(), d0 + 1);
    assert_eq!(st.timeline.tracks[0].clips, vec![Clip::new(b, 20, 30, 0), Clip::new(a, 0, 10, 10), Clip::new(a, 40, 45, 20)]);
    assert_eq!(st.timeline.tracks[1].clips, st.timeline.tracks[0].clips, "A1 swapped with V1");
    assert_eq!(st.timeline.tracks[0].transitions[0].at, 20);
    assert_eq!(st.timeline.crossfade_at(1, 2), fade, "A1's crossfade at 20 follows");
    println!("striaclipswapedgeplain: swap-next -> {}; swap-next sync carries the dissolve and A1's crossfade", EditError::SwapFade);
}

// ---- STRIACLIPSYNCEDGESAMEREEL (LEDGER SR10163): a black record on the span rides in the sync probe (named tail block) ----

/// V1 = A1 = A[0,10)@0 | A[20,25)@10 (both edge clips on reel A) under a to-black 3 at 15 on V1, so A1's A[20,25) fades to
/// silence at 15. The bare audio swap stays pinned; the sync swap (once refused `Swap`: the probe kept the to-black, which
/// still paired by reel with V1's A[0,10)@5) carries: V1 == A1 == A[20,25)@0 | A[0,10)@5, the to-black stays at 15 and the
/// fade to silence is on A1's A[0,10) now (hand-worked); from A1 the same value.
#[test]
fn striaclipsyncedgesamereel_swap_tail_fade_follows() {
    use timeline_core::{Crossfade, Curve, Partner};
    let (mut tl, a, _b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 25, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition_to_black(0, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    let fade = Some(Crossfade { at: 15, dur: 3, curve: Curve::Linear, partner: Partner::Silence });
    assert_eq!(g.fade_to_silence(1, 1), fade);
    assert_eq!(g.swap_clips(1, 0), Err(EditError::Swap), "the bare audio swap: the fade to silence pins");
    let s = g.swap_runs_sync(0, 0, 1, 2).unwrap();
    let want = vec![Clip::new(a, 20, 25, 0), Clip::new(a, 0, 10, 5)];
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[0].transitions.iter().map(|x| x.at).collect::<Vec<_>>(), vec![15]);
    assert_eq!(s.fade_to_silence(1, 1), fade, "the fade to silence is on A1's A[0,10) now");
    assert_eq!(g.swap_runs_sync(1, 0, 1, 2).unwrap(), s, "from the audio track: the same value");
    println!("striaclipsyncedgesamereel: same-reel sync swap carries the to-black and its fade to silence");
}

/// SR10105's case mirrored on A1: V1 = A1 = A[0,10)@0 | B[20,30)@10 | A[40,45)@33, a from-black 5 at 0 and a to-black 3 at
/// 38 on V1. The sync reverse (once refused `Swap`) gives V1 == A1 == A[40,45)@0 | B@18 | A[0,10)@28, both blacks kept,
/// A1's fade from silence {0, 5} on A[40,45) and its fade to silence {38, 3} on A[0,10) (hand-worked); from A1 the same;
/// reversing again gives the original; `reverse-order sync` is ONE undo step and `undo` puts it back.
#[test]
fn striaclipsyncedgesamereel_reverse_edges_fade_follow() {
    use timeline_core::editor::EditorState;
    use timeline_core::{Crossfade, Curve, Partner, TransitionKind};
    let (mut tl, a, b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(a, 40, 45, 33)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let g = tl.add_transition_from_black(0, 0, TransitionKind::Dissolve, 5).unwrap().add_transition_to_black(0, 38, TransitionKind::Dissolve, 3).unwrap();
    assert_eq!(g.reverse_run(1, 0, 3), Err(EditError::Swap), "the bare audio reverse: the fades pin");
    let s = g.reverse_run_sync(0, 0, 3).unwrap();
    let want = vec![Clip::new(a, 40, 45, 0), Clip::new(b, 20, 30, 18), Clip::new(a, 0, 10, 28)];
    assert_eq!((&s.tracks[0].clips, &s.tracks[1].clips), (&want, &want));
    assert_eq!(s.tracks[0].transitions, g.tracks[0].transitions, "both blacks stay on the span edges");
    assert_eq!(s.crossfade_at(1, 0), Some(Crossfade { at: 0, dur: 5, curve: Curve::Linear, partner: Partner::Silence }));
    assert_eq!(s.fade_to_silence(1, 2), Some(Crossfade { at: 38, dur: 3, curve: Curve::Linear, partner: Partner::Silence }));
    assert_eq!(g.reverse_run_sync(1, 0, 3).unwrap(), s, "from the audio track: the same value");
    assert_eq!(s.reverse_run_sync(0, 0, 3).unwrap(), g, "and reverse back");
    let mut st = EditorState::new(g.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.verb("reverse-order sync"), Some(Ok(())));
    assert_eq!((st.undo_depth(), &st.timeline), (1, &s));
    assert_eq!(st.verb("undo"), Some(Ok(())));
    assert_eq!(st.timeline, g, "undo puts it back");
    println!("striaclipsyncedgesamereel: same-reel sync reverse keeps both fades on the span edges");
}

/// A black on a NON-participating video track still pins: the swap ground without V1's black, V2 = A[50,65)@0 (does not
/// mirror the run) with a to-black 3 at 15; A1's A[20,25) fades to silence under V2's black (the topmost video pairs), so
/// the sync swap refuses `Swap` (hand-worked).
#[test]
fn striaclipsyncedgesamereel_foreign_black_still_pins() {
    let (mut tl, a, _b) = base();
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 20, 25, 10)];
    tl.tracks[1].clips = tl.tracks[0].clips.clone();
    let k = tl.add_track(Kind::Video);
    tl.tracks[k].clips = vec![Clip::new(a, 50, 65, 0)];
    let g = tl.add_transition_to_black(k, 15, timeline_core::TransitionKind::Dissolve, 3).unwrap();
    assert!(g.fade_to_silence(1, 1).is_some(), "A1's fade pairs with V2");
    assert_eq!(g.swap_runs_sync(0, 0, 1, 2), Err(EditError::Swap), "V2 does not move: its black still pins");
    println!("striaclipsyncedgesamereel: a foreign black still pins");
}

// ---- STRIAPIPNAVONE (LEDGER SR10152): pip prev / next refuse NoPoint through THE shared key_nav (named tail block) ----
/// SR10094's clip (V1 at 10 from source 5 to 40, ticks 10..45) with placement points at source 2 / 8 / 20 / 48: `key_at`
/// puts them at 7 / 13 / 25 / 53 (hand-worked, 1x), only 13 and 25 shown. Past the last / before the first, `pip next` /
/// `pip prev` refuse `NoPoint` exactly as `point next` / `point prev` do; `pip key` off the clip keeps `XKey`. Written, not run.
#[test]
fn striapipnavone_pip_refuses_no_point_like_point() {
    use timeline_core::{XKeys, Xform};
    let (mut tl, a, _) = base();
    let keys = [(2, Xform::PIP), (8, Xform::NONE), (20, Xform::PIP), (48, Xform::NONE)].iter().fold(XKeys::NONE, |k, &(t, xf)| k.with(t, xf).unwrap());
    tl.tracks[0].clips = vec![Clip { xkeys: keys, ..Clip::new(a, 5, 40, 10) }];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("pip next"), Some(Err(EditError::NoClip)), "no clip selected");
    st.select(0, 0).unwrap();
    st.seek(25);
    assert_eq!(st.verb("pip next"), Some(Err(EditError::NoPoint)), "53 is past the clip");
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoPoint)), "the same ticks, the same refusal");
    assert_eq!(st.playhead, 25);
    assert_eq!(st.verb("pip prev"), Some(Ok(())));
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("pip prev"), Some(Err(EditError::NoPoint)), "7 is before the clip");
    assert_eq!(st.verb("point prev"), Some(Err(EditError::NoPoint)), "the same ticks, the same refusal");
    assert_eq!(st.playhead, 13);
    assert_eq!(st.verb("pip next"), Some(Ok(())));
    assert_eq!(st.playhead, 25);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl), "view-only");
    st.seek(50);
    assert_eq!(st.verb("pip key"), Some(Err(EditError::XKey)), "a write word off the clip keeps XKey");
    println!("striapipnavone: pip prev / next refuse NoPoint at 13 / 25 like point prev / next (hand-worked)");
}
// ---- STRIAUNDOHISTTRACKGAINUNITY (LEDGER SR10157): the unity channel form names its amount and its track (named tail block) ----

/// `track-gain <ch>` reads the bare word's name (`track-gain 0.0`), then the channel's track label, through SR10099's one
/// guard arm; a channel naming no track, a lowercase channel, a number or a valued form stays the bare word. Written, not
/// run; the history line hand-worked.
#[test]
fn striaundohisttrackgainunity_unity_names_track() {
    use timeline_core::editor::{EditorState, HISTORY_N, WORD_MAX};
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl);
    st.select(0, 0).unwrap();
    let names = [
        ("track-gain A1", "track-gain 0.0 A1"),
        ("track-gain A", "track-gain 0.0 A1"),
        ("track-gain V", "track-gain 0.0 V1"),
        ("track-gain A2", "track-gain A2"),
        ("track-gain a1", "track-gain a1"),
        ("track-gain -3", "track-gain -3"),
        ("track-gain A1 -3", "track-gain A1 -3"),
        ("track-gain", "track-gain 0.0"),
        ("track-gain- A1", "track-gain step -1.0 dB A1"),
    ];
    for (v, want) in names {
        assert_eq!(st.entry_word(v).as_deref(), Some(want), "{v}");
    }
    assert!("track-gain 0.0 A9".len() <= WORD_MAX, "the name reads whole");
    assert_eq!(st.verb("track-gain- A1"), Some(Ok(())));
    assert_eq!(st.verb("track-gain A1"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[1].gain_cdb, st.timeline.tracks[0].gain_cdb, st.undo_depth()), (0, 0, 2));
    assert_eq!(st.history_line(HISTORY_N), "history: 2 track-gain 0.0 A1 | 1 track-gain step -1.0 dB A1");
}

// ---- STRIARATEDSPANONE (LEDGER SR10170): fill and duration take ONE span conversion, `rated_span` (named tail block) ----

/// NLE-RATED-SPAN-ONE. `fill-gap` asks the clip's length plus the gap through the same `rated_span` `set_duration` takes,
/// so the two roads land on the same timeline. Hand-worked: 2x B 40..60@20 (len 10), C@50: want 30, span 60, src_out
/// 100. Reversed 0.5x B 40..45@20 (len 10), C@34: want 14, span 7, src_in 38, at 20, end 34; C@33: want 13, span 6 has
/// length 12, off the grid, both refused `OffGrid`, nothing changed. Written, not run.
#[test]
fn striaratedspanone_fill_and_duration_one_span() {
    use timeline_core::editor::EditorState;
    let tl = striafillgaprate_fast_track();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!(st.timeline, tl.set_duration(&[(0, 1)], 30, false).unwrap(), "2x: fill == duration 30");
    assert_eq!(st.timeline.tracks[0].clips[1].src_out, 100);
    let track = |c_at: i64| {
        let mut tl = Timeline::new(25);
        let a = tl.add_source("A", 200);
        tl.add_track(Kind::Video);
        tl.tracks[0].clips = vec![Clip::new(a, 40, 45, 20).at_rate(0x8000).reversed(true), Clip::new(a, 0, 10, c_at)];
        tl.validate().unwrap();
        tl
    };
    let tl = track(34);
    assert_eq!(tl.tracks[0].clips[0].len(), 10);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Ok(())));
    assert_eq!(st.timeline, tl.set_duration(&[(0, 0)], 14, false).unwrap(), "reversed 0.5x: fill == duration 14");
    let b = st.timeline.tracks[0].clips[0];
    assert_eq!((b.src_in, b.src_out, b.at, b.end(), st.undo_depth()), (38, 45, 20, 34, 1));
    let tl = track(33);
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("fill-gap"), Some(Err(EditError::OffGrid)));
    assert_eq!(tl.set_duration(&[(0, 0)], 13, false), Err(EditError::OffGrid));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striaratedspanone: 2x fill == duration 30; reversed 0.5x fill == duration 14; gap 3 both {}", EditError::OffGrid);
}
// ---- STRIALINKLONEMATE (LEDGER SR10179): a mate left alone by delete or lift is unlinked (named tail block) ----

/// Hand-worked on `striacliplink_linked` (V1 A[0,10)@0 g1 + B[20,30)@10 g0; A1 the same): V1's A selected `alone`, then
/// `delete`: V1 is B alone at 0 (10 - 10), A1's A, now the only member of group 1, goes to group 0 (every other field
/// kept), A1's B untouched; one undo step, and undo puts group 1 back on both. Written, not run.
#[test]
fn strialinklonemate_delete_alone_unlinks_mate() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips, vec![Clip { at: 0, ..tl.tracks[0].clips[1] }]);
    assert_eq!(st.timeline.tracks[1].clips[0], Clip { group: 0, ..tl.tracks[1].clips[0] }, "the lone mate is unlinked");
    assert_eq!(st.timeline.tracks[1].clips[1], tl.tracks[1].clips[1]);
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl);
    println!("strialinklonemate: alone + delete unlinks the mate, one undo step");
}

/// Hand-worked: A1's A selected `alone`, then `lift`: A1 is B alone at 10 (the hole stays), V1's A goes to group 0, V1's
/// B untouched. Written, not run.
#[test]
fn strialinklonemate_lift_alone_unlinks_mate() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("lift"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[1].clips, vec![tl.tracks[1].clips[1]]);
    assert_eq!(st.timeline.tracks[0].clips[0], Clip { group: 0, ..tl.tracks[0].clips[0] }, "the lone mate is unlinked");
    assert_eq!(st.timeline.tracks[0].clips[1], tl.tracks[0].clips[1]);
    assert_eq!(st.undo_depth(), 1);
    println!("strialinklonemate: alone + lift unlinks the mate");
}

/// Hand-worked: a third member A2 A[0,10)@0 in group 1; V1's A `alone` then `delete` leaves A1's A and A2's A, two
/// survivors, still linked to each other. Written, not run.
#[test]
fn strialinklonemate_two_survivors_stay_linked() {
    let mut tl = striacliplink_linked();
    let a2 = tl.add_track(Kind::Audio);
    let c = tl.tracks[1].clips[0];
    tl.tracks[a2].clips = vec![c];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!((st.timeline.tracks[1].clips[0].group, st.timeline.tracks[a2].clips[0].group), (1, 1));
    assert_eq!(st.timeline.mates(1, 0), vec![(1, 0), (a2, 0)]);
    println!("strialinklonemate: two survivors keep their group");
}

/// Hand-worked: with A1 locked, V1's A `alone` then `delete` commits (the lock guard sees A1 byte-identical: its A keeps
/// a lone group 1, as SR10138's skip). Written, not run.
#[test]
fn strialinklonemate_locked_mate_keeps_group() {
    let lk = striacliplink_linked().set_track_lock(1, true).unwrap();
    let mut st = EditorState::new(lk.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("delete"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1);
    assert_eq!(st.timeline.tracks[1], lk.tracks[1]);
    println!("strialinklonemate: a locked mate keeps its group; the delete commits");
}

/// Hand-worked: V1's A `alone` then `cut` leaves A1's A in group 1 (cut is a move's first half, owed
/// NLE-LINK-LONE-MATE-CUT), the clipboard copy keeps group 1, and `paste` at 0 lays it back on V1 [0,10): the two re-pair.
/// Written, not run.
#[test]
fn strialinklonemate_cut_keeps_mate_and_paste_repairs() {
    let tl = striacliplink_linked();
    let mut st = EditorState::new(tl.clone());
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("alone"), Some(Ok(())));
    assert_eq!(st.verb("cut"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips, vec![tl.tracks[0].clips[1]], "the hole stays");
    assert_eq!(st.timeline.tracks[1], tl.tracks[1], "the mate keeps group 1");
    assert_eq!(st.clipboard.iter().map(|e| e.2.group).collect::<Vec<_>>(), vec![1]);
    st.seek(0);
    assert_eq!(st.verb("paste"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips, tl.tracks[0].clips);
    assert_eq!(st.timeline.mates(1, 0), vec![(0, 0), (1, 0)], "re-paired");
    println!("strialinklonemate: alone + cut keeps the mate's group; paste re-pairs");
}
// ---- STRIASELECTMORELOCK (LEDGER SR10180): select-invert / -under / -same and select-marks skip a locked or muted track (named tail block) ----

/// SR9216's fixture (V1 A@0, A@10, A@20; V2 B[0,10)@5, B[10,20)@20) with marks 5..20, then V2 locked, hand-worked:
/// `select-under` / `select-invert` / `select-marks [touch]` give no pick on V2; with the primary on V2 the every-track
/// `select-under` picks on V1, the scoped `select-marks track` and `select-invert` find none and are refused
/// `EditError::Select` with the set kept; no undo step. Written, not run.
#[test]
fn striaselectmorelock_invert_under_marks_skip_a_locked_track() {
    let mut st = striaselectfwd_state();
    st.set_marks((Some(5), Some(20))).unwrap();
    let (tl, d0) = (st.timeline.clone(), st.undo_depth());
    st.timeline.tracks[1].locked = true;
    st.seek(7);
    assert_eq!(st.verb("select-under"), Some(Ok(())), "B@5 shows tick 7 but V2 is locked");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    st.deselect();
    assert_eq!(st.verb("select-invert"), Some(Ok(())), "nothing selected: every clip but V2's");
    assert_eq!(st.set, vec![(0, 0), (0, 1), (0, 2)]);
    assert_eq!(st.verb("select-marks"), Some(Ok(())), "B[5,15) lies inside 5..20 but V2 is locked");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 1)], Some((0, 1))));
    assert_eq!(st.verb("select-marks touch"), Some(Ok(())));
    assert_eq!(st.set, vec![(0, 0), (0, 1)]);
    st.select(1, 0).unwrap();
    assert_eq!(st.verb("select-marks track"), Some(Err(EditError::Select)), "the primary's track is locked");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0)], Some((1, 0))));
    assert_eq!(st.verb("select-invert"), Some(Err(EditError::Select)), "the primary's track is locked");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 0)], Some((1, 0))));
    assert_eq!(st.verb("select-under"), Some(Ok(())), "an every-track word picks on the other tracks");
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0)], Some((0, 0))));
    st.timeline.tracks[1].locked = false;
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, d0), "view words: no commit");
    println!("striaselectmorelock: locked V2 gives no pick to invert / under / marks; scoped primary there -> {}", EditError::Select);
}

/// `select-same` skips a muted or locked track: the primary's reel lives on one track only in this fixture, so a muted
/// primary track leaves no pick (`EditError::Select`, the set kept); a locked V2 leaves V1's A clips as before. Written,
/// not run; hand-worked.
#[test]
fn striaselectmorelock_same_skips_a_muted_track() {
    let mut st = striaselectfwd_state();
    st.timeline.tracks[1].muted = true;
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("select-same"), Some(Err(EditError::Select)), "reel B lives only on the muted V2");
    assert_eq!((st.set.clone(), st.selection), (vec![(1, 1)], Some((1, 1))));
    st.timeline.tracks[1].muted = false;
    st.timeline.tracks[0].muted = true;
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same"), Some(Err(EditError::Select)), "reel A lives only on the muted V1");
    assert_eq!(st.set, vec![(0, 0)]);
    st.timeline.tracks[0].muted = false;
    st.timeline.tracks[1].locked = true;
    assert_eq!(st.verb("select-same"), Some(Ok(())));
    assert_eq!((st.set.clone(), st.selection), (vec![(0, 0), (0, 1), (0, 2)], Some((0, 0))));
    println!("striaselectmorelock: select-same skips a muted track -> {}", EditError::Select);
}

// ---- STRIAPASTEINSERTRETARGET (LEDGER SR10183): paste-insert keeps the originals' joins on the originals (named tail block) ----

/// Hand-worked: SR10147's dissolved pair (V1 A 13..23 @0, B 0..10 @10, Dissolve 2 ease In @10); copy both, seek 5,
/// `paste-insert`: A splits at 5, the walk leaves A1@0, A'@5, B'@15, A2@25, B@30; the original's dissolve sits on the
/// original cut at 30 (not the pasted cut at 15) and the pasted pair's own dissolve at 15; ONE undo step back.
#[test]
fn striapasteinsertretarget_original_keeps_its_dissolve() {
    let mut st = striacopypastetrans_dissolved();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(5);
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 5, 15, 25, 30]);
    assert_eq!(striacopypastetrans_cuts(&st), vec![15, 30]);
    for x in &st.timeline.tracks[0].transitions {
        assert_eq!((x.kind, x.dur, x.ease, x.from_black, x.to_black), (timeline_core::TransitionKind::Dissolve, 2, timeline_core::Ease::In, false, false));
    }
    assert_eq!(st.undo_depth(), 1);
    assert!(st.undo());
    assert_eq!(st.timeline, tl0);
    println!("striapasteinsertretarget: paste-insert at 5 keeps the original dissolve at 30, the pasted one at 15");
}

/// Hand-worked: an equal-power crossfade of 3 on A1's cut at 10; copy A1's pair, seek 5, `paste-insert`: the original
/// crossfade on the original cut at 30, the pasted pair's at 15.
#[test]
fn striapasteinsertretarget_original_keeps_its_audio_xfade() {
    let mut st = striacopypastetrans_pair();
    st.timeline = st.timeline.add_audio_xfade(1, 10, 3, timeline_core::Curve::EqualPower).unwrap();
    st.select(1, 0).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(5);
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    let got: Vec<(usize, i64, i64, timeline_core::Curve)> = st.timeline.audio_xfades.iter().map(|x| (x.track, x.at, x.dur, x.curve)).collect();
    assert_eq!(got, vec![(1, 15, 3, timeline_core::Curve::EqualPower), (1, 30, 3, timeline_core::Curve::EqualPower)]);
    println!("striapasteinsertretarget: paste-insert at 5 keeps the original crossfade at 30");
}

/// Hand-worked: V1 A 13..23 @0, B 0..10 @20, a to-black of 2 on B's end at 30; copy B, seek 12, `paste-insert`: B'@12..22,
/// B pushed to 30..40; the to-black stays on B's end at 40 (the walk's nearest match was B' at 22) and B' has none.
#[test]
fn striapasteinsertretarget_to_black_stays_on_the_original() {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 20)];
    let tl = tl.add_transition_to_black(0, 30, timeline_core::TransitionKind::Dissolve, 2).unwrap();
    let mut st = EditorState::new(tl);
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(12);
    assert_eq!(st.verb("paste-insert"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips.iter().map(|c| c.at).collect::<Vec<_>>(), vec![0, 12, 30]);
    assert_eq!(st.timeline.tracks[0].transitions.iter().map(|x| (x.at, x.to_black)).collect::<Vec<_>>(), vec![(40, true)]);
    println!("striapasteinsertretarget: paste-insert at 12 keeps the to-black on the original's end at 40");
}

/// Hand-worked: copy A alone from the dissolved pair, seek 10 (the dissolved cut), `paste-insert`: A' would sit in the cut
/// (A@0, A'@10, B@20), so the original cut is gone; NLE3E refuses by name, `Transition`, and nothing changes (before
/// SR10183 the dissolve landed on A'|B at 20 because A' has A's tail).
#[test]
fn striapasteinsertretarget_insert_into_the_cut_refuses() {
    let mut st = striacopypastetrans_dissolved();
    st.select(0, 0).unwrap();
    let tl0 = st.timeline.clone();
    assert_eq!(st.verb("copy"), Some(Ok(())));
    st.seek(10);
    assert_eq!(st.verb("paste-insert"), Some(Err(EditError::Transition)));
    assert_eq!(st.timeline, tl0);
    assert_eq!((st.undo_depth(), st.playhead), (0, 10));
    println!("striapasteinsertretarget: paste-insert into the dissolved cut refuses Transition, nothing changed");
}
