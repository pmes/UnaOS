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

// ---- STRIAOPACITY (LEDGER SR868): the `opacity <pct>` word through the one commit (named tail block) ----

/// `opacity 50` sets every selected clip as ONE undo step; the same value again commits nothing; each refusal is named.
#[test]
fn striaopacity_opacity_word_is_one_undo_step() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("opacity 50"), Some(Err(EditError::NoClip)), "nothing selected");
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

// ---- STRIAOPACITYFACE (LEDGER SR898): the opacity step words and the body painted at its opacity (named tail block) ----

/// `opacity-` steps the primary's opacity 10 % down as ONE undo step each, clamped at 0 (the eleventh step commits
/// nothing); `opacity+` steps back up; no selection is `NoClip`, an audio clip `Opacity`.
#[test]
fn striaopacityface_step_words_clamp_and_commit_once() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, _) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("opacity-"), Some(Err(EditError::NoClip)), "nothing selected");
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

// ---- STRIAOPACITYKEYS (LEDGER SR9048): the opacity point words through the one commit (named tail block) ----

/// `opacity-key <pct>` sets a point at the playhead on the selected clip under it as ONE undo step; the same point again
/// commits nothing; a bare word pins the clip's own value; `opacity-unkey` removes it; each refusal is named.
#[test]
fn striaopacitykeys_words_are_one_undo_step() {
    use timeline_core::OpacityKeys;
    use timeline_core::editor::EditorState;
    let (tl, _, _) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("opacity-key 50"), Some(Err(EditError::NoClip)), "nothing selected");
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
/// transition on the block's head or on the block-neighbour cut is still the refusal.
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
    assert_eq!(head.swap_runs(0, 0, 2, 3), Err(EditError::Swap), "a transition on the block's head");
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

/// Refusals named `Swap`: the new outgoing has no handle (B ends at its source's end), a to-black on the outer tail,
/// and a from-black on a non-butted neighbour head (a 1-tick gap: no carry path).
#[test]
fn striaclipswapkeys_refusals() {
    let (tl, a, b) = base();
    let mut g = tl.clone();
    g.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 50, 60, 10)];
    let h = g.add_transition(0, 10, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(h.swap_clips(0, 0), Err(EditError::Swap), "B as the outgoing has no handle past 60");
    let t = tl.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(t.swap_clips(0, 0), Err(EditError::Swap), "a to-black on the outer tail");
    let mut q = tl.clone();
    q.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 11)];
    let f = q.add_transition_from_black(0, 11, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    assert_eq!(f.swap_clips(0, 0), Err(EditError::Swap), "a from-black on a gapped neighbour head");
    println!("striaclipswapkeys: handle, to-black tail, gapped from-black refused");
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

/// A partly mirroring A1 is left alone; a mirroring V2 whose outer edge carries a dissolve refuses the whole op by
/// `Swap` though V1's bare swap goes through; the selected track's own errors are the bare op's.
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
    assert_eq!(v.swap_runs_sync(0, 0, 1, 2), Err(EditError::Swap), "the mirror's outer-edge transition refuses the word");
    assert_eq!(tl.swap_runs_sync(5, 0, 1, 2), Err(EditError::NoTrack));
    assert_eq!(tl.swap_runs_sync(0, 1, 2, 3), tl.swap_runs(0, 1, 2, 3), "no neighbour: the bare op's refusal");
    println!("striaclipswapsync: partial mirror alone, mirror edge refused");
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
