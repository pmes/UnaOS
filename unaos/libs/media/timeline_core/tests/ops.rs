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

// ---- STRIAPANSEEKPT (LEDGER SR9131): the nearest point tick and the pan point seek (named tail block) ----
use timeline_core::editor::EditorState;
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
/// kind: pan only today) walk the same ticks.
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
    assert_eq!(st.verb("point next"), Some(Err(EditError::NoClip)), "no clip shown at the playhead");
}
