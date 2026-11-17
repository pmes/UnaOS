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
    assert_eq!(st.verb("track-clear-marks"), Some(Err(EditError::NoMarks)));
    assert_eq!(st.verb("track-clear-marks 0"), Some(Err(EditError::NoMarks)));
    st.set_marks((Some(10), None)).unwrap();
    assert_eq!(st.verb("track-clear-marks"), Some(Err(EditError::NoMarks)));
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
    println!("striatrackclearmarks: 10..20 drops B + Dissolve, 5..20 keeps A whole, 0..10 on A1 drops A + record; {}", EditError::NoMarks);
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
    assert_eq!(st.verb("track-cut-marks"), Some(Err(EditError::NoMarks)));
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
