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
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 2, 0, "filled", "skipped"), "fill-gaps: 2 gaps filled");
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 1, 0, "filled", "skipped"), "fill-gaps: 1 gap filled");
    println!("striafillgapsall: X,Y,Z -> ends 20,40; {}", timeline_core::editor::fill_gaps_note("fill-gaps", 2, 0, "filled", "skipped"));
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
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps", 1, 1, "filled", "skipped"), "fill-gaps: 1 gap filled, 1 skipped");
    println!("striafillgapsall: X filled, short Y skipped -> {}", timeline_core::editor::fill_gaps_note("fill-gaps", 1, 1, "filled", "skipped"));
}

/// No selection refuses `NoClip`; a track with no gap `NoGap`; a track whose every gap is skipped refuses with that
/// refusal (`OutOfSource`); the timeline and the undo depth do not move.
#[test]
fn striafillgapsall_refusals_change_nothing() {
    let mut st = striaclipfillgap_state(50);
    let tl0 = st.timeline.clone();
    assert_eq!(st.fill_gaps(), Err(EditError::NoClip));
    assert_eq!(st.verb("fill-gaps"), Some(Err(EditError::NoClip)));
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
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps-before", 3, 0, "filled", "skipped"), "fill-gaps-before: 3 gaps filled");
    println!("striafillgapsbefore: X,Y,Z -> starts 0,15,30; {}", timeline_core::editor::fill_gaps_note("fill-gaps-before", 3, 0, "filled", "skipped"));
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
    assert_eq!(st.fill_gaps_on(timeline_core::editor::Edge::In), Err(EditError::NoClip));
    assert_eq!(st.verb("fill-gaps-before"), Some(Err(EditError::NoClip)));
    st.select(0, 1).unwrap();
    assert_eq!(st.fill_gaps_on(timeline_core::editor::Edge::In), Ok((1, 1)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 5).unwrap(), 1));
    assert_eq!(timeline_core::editor::fill_gaps_note("fill-gaps-before", 1, 1, "filled", "skipped"), "fill-gaps-before: 1 gap filled, 1 skipped");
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
    assert_eq!(fill_gaps_note_parts("fill-gaps", 1, 1, 0, "filled", "skipped"), "fill-gaps: 1 gap filled, 1 part filled");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 2, 1, 0, "filled", "skipped"), "fill-gaps: 2 gaps filled, 1 part filled");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 2, 2, 1, "filled", "skipped"), "fill-gaps: 2 gaps filled, 2 parts filled, 1 skipped");
    assert_eq!(fill_gaps_note_parts("fill-gaps", 1, 0, 1, "filled", "skipped"), fill_gaps_note("fill-gaps", 1, 1, "filled", "skipped"));
    println!("striafillgapspartial: short B to 32, X whole -> {}", fill_gaps_note_parts("fill-gaps", 1, 1, 0, "filled", "skipped"));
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
    assert_eq!(fill_gaps_note_parts("fill-gaps-before", 1, 1, 1, "filled", "skipped"), "fill-gaps-before: 1 gap filled, 1 part filled, 1 skipped");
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
    println!("striafillgapspartial: in edge starts 5,27,40 -> {}; lone {refusal}", fill_gaps_note_parts("fill-gaps-before", 1, 1, 1, "filled", "skipped"));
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
    assert_eq!((fill_gaps_bad_arg("fill-gaps"), fill_gaps_bad_arg("fill-gaps partial"), fill_gaps_bad_arg("fill-gap x").as_deref()), (None, None, Some("fill-gap: 'x' is not partial or skip"))); // STRIAFILLGAPSKIP (SR9514): the single words name both arguments; STRIAFILLGAPPARTIAL (SR9498): refused by name
    println!("striafillgapspartial: args ok; {}", fill_gaps_bad_arg("fill-gaps bogus").unwrap());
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

// ---- STRIAFILLGAPSKIP (LEDGER SR9514): `skip` on the single-clip fill words (named tail block) ----

/// SR9498's track (X 5..15 gap 5, B 20..30 of a 12-tick source gap 10, C at 40): X and B selected, `fill-gap skip` fills
/// X and passes B over (no source room), ONE undo step; `partial skip` in either order fills both; B alone refuses
/// trim_out's own way and nothing moves; a NoGap clip in the set is passed over too (STRIAFILLGAPSKIPWHY SR9544).
#[test]
fn striafillgapskip_out_edge_set() {
    use timeline_core::editor::{Edge, EditorState, fill_gap_args, fill_gaps_bad_arg, fill_gap_skip_note};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    assert_eq!(fill_gap_args("fill-gap skip"), Some(("fill-gap", Edge::Out, false, true)));
    assert_eq!(fill_gap_args("fill-gap skip partial"), Some(("fill-gap", Edge::Out, true, true)));
    assert_eq!(fill_gap_args("fill-gap-before partial  skip"), Some(("fill-gap-before", Edge::In, true, true)));
    assert_eq!(fill_gap_args("fill-gap"), Some(("fill-gap", Edge::Out, false, false)));
    assert_eq!((fill_gap_args("fill-gap skip skip"), fill_gap_args("fill-gaps skip"), fill_gap_args("fill-gap x")), (None, None, None));
    assert_eq!(fill_gaps_bad_arg("fill-gaps skip").as_deref(), Some("fill-gaps: 'skip' is not partial"));
    assert_eq!(fill_gaps_bad_arg("fill-gap partial x").as_deref(), Some("fill-gap: 'partial x' is not partial or skip"));
    assert_eq!((fill_gaps_bad_arg("fill-gap skip"), fill_gaps_bad_arg("fill-gap-before skip partial")), (None, None));
    assert_eq!(fill_gap_skip_note("fill-gap", 1, [0; 4], "filled", "skipped"), "fill-gap: 1 clip filled, 0 skipped"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases; STRIAFILLGAPSKIPWHY (SR9544): none skipped names no reason
    assert_eq!(fill_gap_skip_note("fill-gap-before", 2, [1, 0, 0, 0], "filled", "skipped"), "fill-gap-before: 2 clips filled, 1 skipped (no source room)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases; STRIAFILLGAPSKIPWHY (SR9544): the counts by reason
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.verb("fill-gap skip"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 25).unwrap(), 1));
    assert!(st.undo());
    assert_eq!(st.fill_set(Edge::Out, false, true), Ok((1, [1, 0, 0, 0]))); // STRIAFILLGAPSKIPWHY (SR9544): the counts by reason
    assert!(st.undo());
    let both = tl.trim_out(0, 1, 12).unwrap().trim_out(0, 0, 25).unwrap();
    for w in ["fill-gap partial skip", "fill-gap skip partial"] {
        assert_eq!(st.verb(w), Some(Ok(())));
        assert_eq!((st.timeline.clone(), st.undo_depth()), (both.clone(), 1));
        assert!(st.undo());
    }
    let refusal = tl.trim_out(0, 1, 20).unwrap_err();
    st.select(0, 1).unwrap();
    assert_eq!(st.verb("fill-gap skip"), Some(Err(refusal)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 0));
    st.select_many(&[(0, 0), (0, 2)], false);
    assert_eq!(st.verb("fill-gap skip"), Some(Ok(()))); // STRIAFILLGAPSKIPWHY (SR9544): the NoGap clip C is passed over, X filled
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 25).unwrap(), 1)); // STRIAFILLGAPSKIPWHY (SR9544): one undo step
    println!("striafillgapskip: X filled, B skipped; partial skip both; B alone {refusal}; NoGap refuses");
}

/// `fill-gap-before partial skip`: a clip with no room before its in point (`src_in` 0) is passed over, the other moves
/// back as far as its source allows (3), ONE commit; without `partial` both refuse trim_in's way and nothing moves.
#[test]
fn striafillgapskip_in_edge() {
    use timeline_core::editor::{Edge, EditorState};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 5), Clip::new(a, 3, 13, 30)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1)], false);
    assert_eq!(st.fill_set(Edge::In, true, true), Ok((1, [1, 0, 0, 0]))); // STRIAFILLGAPSKIPWHY (SR9544): the counts by reason
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_in(0, 1, 0).unwrap(), 1));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap-before partial skip"), Some(Ok(())));
    assert_eq!(st.timeline.tracks[0].clips[1].at, 27);
    assert!(st.undo());
    let refusal = tl.trim_in(0, 1, -12).unwrap_err();
    assert_eq!(refusal, EditError::Negative);
    assert_eq!(st.verb("fill-gap-before skip"), Some(Err(refusal)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striafillgapskip: fill-gap-before partial skip -> at 27, 1 skipped; none filled {refusal}");
}

// ---- STRIAFILLGAPSKIPWHY (LEDGER SR9544): `skip` passes over every per-clip refusal, grouped on the note (named tail block) ----

/// SR9514's track (X 5..15 gap 5, B 20..30 of a 12-tick source gap 10, C at 40 the last clip): all three selected,
/// `fill-gap skip` fills X and passes over B (no source room) and C (no gap), ONE undo step; B and C alone fill none and
/// refuse with the first refusal (C, the last clip, comes first: NoGap), nothing moved; the note groups the reasons.
#[test]
fn striafillgapskipwhy_groups() {
    use timeline_core::editor::{Edge, EditorState, fill_gap_skip_note};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    assert_eq!(st.fill_set(Edge::Out, false, true), Ok((1, [1, 1, 0, 0])));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 25).unwrap(), 1));
    assert!(st.undo());
    assert_eq!(st.verb("fill-gap skip"), Some(Ok(())));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.trim_out(0, 0, 25).unwrap(), 1));
    assert!(st.undo());
    st.select_many(&[(0, 1), (0, 2)], false);
    assert_eq!(st.verb("fill-gap skip"), Some(Err(EditError::NoGap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    assert_eq!(fill_gap_skip_note("fill-gap", 2, [2, 1, 0, 0], "filled", "skipped"), "fill-gap: 2 clips filled, 3 skipped (2 no source room, 1 no gap)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases
    assert_eq!(fill_gap_skip_note("fill-gap", 1, [0, 2, 0, 0], "filled", "skipped"), "fill-gap: 1 clip filled, 2 skipped (no gaps)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases
    assert_eq!(fill_gap_skip_note("fill-gap-before", 3, [0, 0, 1, 2], "filled", "skipped"), "fill-gap-before: 3 clips filled, 3 skipped (1 transition, 2 handles)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases
    assert_eq!(fill_gap_skip_note("fill-gap", 1, [1, 0, 0, 0], "filled", "skipped"), "fill-gap: 1 clip filled, 1 skipped (no source room)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases
    assert_eq!(fill_gap_skip_note("fill-gap", 1, [0, 0, 2, 0], "filled", "skipped"), "fill-gap: 1 clip filled, 2 skipped (transitions)"); // STRIAFILLGAPINFO (SR9565): the parent passes its own phrases
    println!("striafillgapskipwhy: X filled, B no source room, C no gap; B + C alone refuse NoGap");
}

// ---- STRIAFILLGAPINFO (LEDGER SR9565): `fill-gap-info`, what `fill-gap skip` would do now (named tail block) ----

/// On SR9544's X/B/C fixture (X fills, B has no source room, C no gap) `fill_gap_info` reads `(1, [1, 1, 0, 0])` and
/// leaves the timeline, the selection and the undo stack as they were; B + C alone read the set fn's refusal (NoGap);
/// nothing selected refuses NoClip; the args reader and both notes.
#[test]
fn striafillgapinfo_reads_without_doing() {
    use timeline_core::editor::{Edge, EditorState, fill_gap_info_args, fill_gap_info_note};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.fill_gap_info(Edge::Out, false), Err(EditError::NoClip));
    st.select_many(&[(0, 0), (0, 1), (0, 2)], false);
    let before = st.clone();
    assert_eq!(st.fill_gap_info(Edge::Out, false), Ok(Ok((1, [1, 1, 0, 0]))));
    assert_eq!(st, before);
    assert_eq!((st.timeline.clone(), st.undo_depth(), st.selection), (tl.clone(), 0, before.selection));
    assert_eq!(st.fill_gap_info(Edge::Out, false).unwrap(), st.clone().fill_set(Edge::Out, false, true));
    st.select_many(&[(0, 1), (0, 2)], false);
    assert_eq!(st.fill_gap_info(Edge::Out, false), Ok(Err(EditError::NoGap)));
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    assert_eq!(fill_gap_info_args("fill-gap-info"), Some(Ok((Edge::Out, false, false))));
    assert_eq!(fill_gap_info_args("fill-gap-info before"), Some(Ok((Edge::In, false, false))));
    assert_eq!(fill_gap_info_args("fill-gap-info partial  before"), Some(Ok((Edge::In, true, false))));
    assert_eq!(fill_gap_info_args("fill-gap-info before before"), Some(Err("fill-gap-info: 'before before' is not all, before or partial".into())));
    assert_eq!(fill_gap_info_args("fill-gap-info skip"), Some(Err("fill-gap-info: 'skip' is not all, before or partial".into())));
    assert_eq!((fill_gap_info_args("fill-gap"), fill_gap_info_args("fill-gap-infos")), (None, None));
    assert_eq!(fill_gap_info_note(Edge::Out, Ok((2, [2, 1, 0, 0]))), "fill-gap-info: 2 clips would fill, 3 would be skipped (2 no source room, 1 no gap)");
    assert_eq!(fill_gap_info_note(Edge::Out, Ok((1, [0; 4]))), "fill-gap-info: 1 clip would fill, 0 would be skipped");
    assert_eq!(fill_gap_info_note(Edge::Out, Err(EditError::NoGap)), alloc_note("fill-gap", EditError::NoGap));
    assert_eq!(fill_gap_info_note(Edge::In, Err(EditError::Negative)), alloc_note("fill-gap-before", EditError::Negative));
    println!("striafillgapinfo: X would fill, B no source room, C no gap; nothing moved; {}", fill_gap_info_note(Edge::Out, Ok((1, [1, 1, 0, 0]))));
}

/// STRIAFILLGAPINFO: the refuse note's expected text, from the error's own Display.
fn alloc_note(word: &str, e: EditError) -> String {
    format!("fill-gap-info: {word} would refuse: {e}")
}

// ---- STRIAFILLGAPSINFO (LEDGER SR9590): `fill-gap-info all`, what the `fill-gaps` walk would do now (named tail block) ----

/// SR9470's short-source track (X fills whole, B 0..10 of a 12-tick source short for its 10-tick gap): `fill_gaps_info`
/// reads the walk on a clone, `(1, 0, 1)` and with `partial` `(1, 1, 0)`, the very values the walk returns, and leaves
/// the state as it was; a flush track reads the walk's refusal (NoGap); nothing selected refuses NoClip; the args fn
/// reads `all` in any order, refuses a repeat by name; the notes word the walk's counts under this word's head.
#[test]
fn striafillgapsinfo_walk_reading() {
    use timeline_core::editor::{Edge, EditorState, fill_gap_info_args, fill_gaps_info_note};
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 100);
    let b = tl.add_source("B", 12);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 20, 5), Clip::new(b, 0, 10, 20), Clip::new(a, 10, 20, 40)];
    tl.validate().unwrap();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.fill_gaps_info(Edge::Out, false), Err(EditError::NoClip));
    st.select(0, 2).unwrap();
    let before = st.clone();
    assert_eq!(st.fill_gaps_info(Edge::Out, false), Ok(Ok((1, 0, 1))));
    assert_eq!(st.fill_gaps_info(Edge::Out, true), Ok(Ok((1, 1, 0))));
    assert_eq!(st, before);
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl.clone(), 0));
    assert_eq!(st.fill_gaps_info(Edge::Out, true).unwrap(), st.clone().fill_gaps_with(Edge::Out, true));
    let mut flush = Timeline::new(25);
    let f = flush.add_source("F", 100);
    flush.add_track(Kind::Video);
    flush.tracks[0].clips = vec![Clip::new(f, 0, 10, 0), Clip::new(f, 10, 20, 10)];
    flush.validate().unwrap();
    let mut fl = EditorState::new(flush.clone());
    fl.select(0, 0).unwrap();
    assert_eq!(fl.fill_gaps_info(Edge::Out, false), Ok(Err(EditError::NoGap)));
    assert_eq!((fl.timeline.clone(), fl.undo_depth()), (flush, 0));
    assert_eq!(fill_gap_info_args("fill-gap-info all"), Some(Ok((Edge::Out, false, true))));
    assert_eq!(fill_gap_info_args("fill-gap-info before all partial"), Some(Ok((Edge::In, true, true))));
    assert_eq!(fill_gap_info_args("fill-gap-info all all"), Some(Err("fill-gap-info: 'all all' is not all, before or partial".into())));
    assert_eq!(fill_gaps_info_note(Edge::Out, Ok((1, 0, 1))), "fill-gap-info all: 1 gap would fill, 1 would be skipped");
    assert_eq!(fill_gaps_info_note(Edge::Out, Ok((2, 1, 1))), "fill-gap-info all: 2 gaps would fill, 1 part would fill, 1 would be skipped");
    assert_eq!(fill_gaps_info_note(Edge::Out, Ok((0, 2, 0))), "fill-gap-info all: 0 gaps would fill, 2 parts would fill");
    assert_eq!(fill_gaps_info_note(Edge::Out, Err(EditError::NoGap)), format!("fill-gap-info all: fill-gaps would refuse: {}", EditError::NoGap));
    assert_eq!(fill_gaps_info_note(Edge::In, Err(EditError::NoGap)), format!("fill-gap-info all: fill-gaps-before would refuse: {}", EditError::NoGap));
    println!("striafillgapsinfo: X whole, short B skipped; nothing moved; {}", fill_gaps_info_note(Edge::Out, Ok((1, 0, 1))));
}
