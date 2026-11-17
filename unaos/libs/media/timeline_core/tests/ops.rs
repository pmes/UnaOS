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
    assert_eq!(st.verb("reset-attrs"), Some(Err(EditError::Reset)), "nothing selected");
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
    assert_eq!(au.verb("attrs"), Some(Err(EditError::Attrs)), "nothing selected");
    assert_eq!(au.attrs_clip_note("attrs"), None);
    au.select(1, 0).unwrap();
    assert_eq!(au.verb("attrs"), Some(Ok(())));
    assert_eq!(au.attrs_clip_note("attrs").as_deref(), Some("attrs: gain -6.6 dB, fades 0/0"));
    assert_eq!(Clip::new(a, 0, 10, 0).gained(250).attrs().text(false), "gain +2.5 dB, fades 0/0");
    assert_eq!(Clip::new(a, 0, 10, 0).gained(-4).attrs().text(false), "gain 0.0 dB, fades 0/0");
    println!("striaattrsshow: clip values, slot suffix, audio without opacity, refusal by name");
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
    assert_eq!(st.verb("select-same-attrs"), Some(Err(EditError::Attrs)));
    st.select(0, 1).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(
        st.attrs_clip_note("attrs").as_deref(),
        Some("attrs: 2 clips, 1 differs from the primary in opacity (B on V1 at 00:00:00:10): gain 0.0 dB, fades 0/0, opacity 100%")
    );
    assert_eq!(st.verb("select-same-attrs gain"), Some(Err(EditError::Attrs)));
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

// ---- STRIASELECTSAMELENGTH (LEDGER SR9504): select every clip as long as the primary (named tail block) ----

/// `select-same-length` keeps the primary and selects every clip on every track with its timeline length (the 5-tick
/// clip not, and it leaves the set); no undo step, the timeline untouched. A primary no other clip is as long as is
/// refused `SameLength` with the set untouched; nothing selected is refused `NoClip`; an extra word is not the word
/// (`None`). `select-same-attrs` still selects through the lifted `select_keep`.
#[test]
fn striaselectsamelength_selects_same_length() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-same-length"), Some(Err(EditError::NoClip)));
    st.select(0, 0).unwrap();
    st.select_add(1, 1).unwrap();
    st.select_add(0, 0).unwrap();
    assert_eq!(st.verb("select-same-length 5"), None);
    assert_eq!(st.verb("select-same-length"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1), (1, 0)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.select(1, 1).unwrap();
    st.select_add(0, 1).unwrap();
    st.select_add(1, 1).unwrap();
    assert_eq!(st.verb("select-same-length"), Some(Err(EditError::SameLength)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(0, 1), (1, 1)]));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same-attrs"), Some(Ok(())));
    assert_eq!((st.selection, st.set.len(), st.undo_depth()), (Some((0, 0)), 4, 0));
    println!("striaselectsamelength: primary kept, the 10-tick clips selected, the 5-tick clip not; no match refused");
}

// ---- STRIASELECTLENGTHCMP (LEDGER SR9531): select every clip longer / shorter than the primary (named tail block) ----

/// `select-longer` / `select-shorter` keep the primary and select every clip on every track longer (shorter) than it
/// through the parent's one walk and `select_keep`; no undo step, the timeline untouched. No clip longer (shorter) is
/// refused `Longer` (`Shorter`) with the set untouched; nothing selected `NoClip`; an extra word is not the word (`None`);
/// `select-same-length` still selects (the parent's word passes `Equal`).
#[test]
fn striaselectlengthcmp_selects_longer_shorter() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-longer"), Some(Err(EditError::NoClip)));
    assert_eq!(st.verb("select-shorter"), Some(Err(EditError::NoClip)));
    st.select(1, 1).unwrap();
    assert_eq!(st.verb("select-longer x"), None);
    assert_eq!(st.verb("select-shorter"), Some(Err(EditError::Shorter)));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]));
    assert_eq!(st.verb("select-longer"), Some(Ok(())));
    assert_eq!(st.selection, Some((1, 1)));
    let mut set = st.set.clone();
    set.sort();
    assert_eq!(set, vec![(0, 0), (0, 1), (1, 0), (1, 1)]);
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-longer"), Some(Err(EditError::Longer)));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0)]));
    assert_eq!(st.verb("select-shorter"), Some(Ok(())));
    let mut set = st.set.clone();
    set.sort();
    assert_eq!((st.selection, set, st.undo_depth()), (Some((0, 0)), vec![(0, 0), (1, 1)], 0));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("select-same-length"), Some(Ok(())));
    assert_eq!((st.selection, st.set.len()), (Some((0, 0)), 3));
    println!("striaselectlengthcmp: longer than 5 ticks selects 3 clips, shorter than 10 selects 1; none refused by name");
}

// ---- STRIASELECTLONGEST (LEDGER SR9551): select the longest / shortest clips on the timeline (named tail block) ----

/// `select-longest` / `select-shortest` need no selection: they replace the set with every clip of the longest
/// (shortest) length in one walk, the earliest (track, then time) the primary, through `select_keep`; no undo step, the
/// timeline untouched. A timeline with no clip is refused `NoClip`; an extra word is not the word (`None`).
#[test]
fn striaselectlongest_selects_longest_shortest() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    let mut empty = tl.clone();
    empty.tracks[0].clips.clear();
    let mut st = EditorState::new(empty);
    assert_eq!(st.verb("select-longest"), Some(Err(EditError::NoClip)));
    assert_eq!(st.verb("select-shortest"), Some(Err(EditError::NoClip)));
    assert_eq!((st.selection, st.set.len()), (None, 0));
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 25, 10)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-longest x"), None);
    assert_eq!(st.verb("select-longest"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1), (1, 0)]));
    assert_eq!(st.verb("select-shortest"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    println!("striaselectlongest: longest selects the three 10-tick clips (primary 0,0), shortest the 5-tick clip; no clip refused");
}

// ---- STRIASELECTLONGESTKIND (LEDGER SR9569): select-longest / select-shortest with a kind (named tail block) ----

/// `select-longest video` / `select-longest audio` / `select-shortest audio` look only at tracks of that kind in the
/// parent's one walk; the bare word keeps every track. No clip of the kind is refused `NoClip`; an argument that is not
/// `video` / `audio`, or a third word, is not the word (`None`). No undo step, the timeline untouched.
#[test]
fn striaselectlongestkind_selects_by_kind() {
    use timeline_core::editor::EditorState;
    let (mut tl, a, b) = base();
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-longest audio"), Some(Err(EditError::NoClip)));
    assert_eq!((st.selection, st.set.len()), (None, 0));
    tl.tracks[1].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 30, 35, 20)];
    let mut st = EditorState::new(tl.clone());
    assert_eq!(st.verb("select-longest x"), None);
    assert_eq!(st.verb("select-longest video x"), None);
    assert_eq!(st.verb("select-longest"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 0)), vec![(1, 0)]));
    assert_eq!(st.verb("select-longest video"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]));
    assert_eq!(st.verb("select-shortest audio"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((1, 1)), vec![(1, 1)]));
    assert_eq!(st.verb("select-shortest video"), Some(Ok(())));
    assert_eq!((st.selection, st.set.clone()), (Some((0, 0)), vec![(0, 0), (0, 1)]));
    assert_eq!((st.undo_depth(), &st.timeline), (0, &tl));
    println!("striaselectlongestkind: longest 1 clip, longest video 2, shortest audio 1, shortest video 2; no audio clip refused");
}

// ---- STRIACLIPLENGTHS (LEDGER SR9589): the clip lengths of the timeline by kind (named tail block) ----

/// `clip_lengths` makes one walk: base() holds two 10-tick video clips and no audio; with audio clips of 20 and 5 ticks
/// the bare call sums all four (the total is the sum of the lengths, not the timeline's end at 25), `video` / `audio`
/// one kind each, an empty kind `None`. The parser reads `clip-lengths <kind>` as it reads the select words. A read: no
/// undo step, the timeline and the selection untouched.
#[test]
fn striacliplengths_sums_by_kind() {
    use timeline_core::editor::{EditorState, longest_kind};
    let (mut tl, a, b) = base();
    let st = EditorState::new(tl.clone());
    assert_eq!(st.clip_lengths(None), Some((2, 10, 10, 20)));
    assert_eq!(st.clip_lengths(Some(Kind::Audio)), None);
    tl.tracks[1].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 30, 35, 20)];
    let st = EditorState::new(tl.clone());
    assert_eq!(st.clip_lengths(None), Some((4, 5, 20, 45)));
    assert_eq!(st.clip_lengths(Some(Kind::Video)), Some((2, 10, 10, 20)));
    assert_eq!(st.clip_lengths(Some(Kind::Audio)), Some((2, 5, 20, 25)));
    assert_eq!((longest_kind("clip-lengths"), longest_kind("clip-lengths audio"), longest_kind("clip-lengths x")), (Some(None), Some(Some(Kind::Audio)), None));
    assert_eq!((st.undo_depth(), &st.timeline, st.selection), (0, &tl, None));
    let st = EditorState::new(timeline_core::Timeline::new(25));
    assert_eq!(st.clip_lengths(None), None);
    println!("striacliplengths: 2 video clips 20 ticks; with audio 4 clips 5..20 total 45; audio 2 clips total 25; empty None");
}
