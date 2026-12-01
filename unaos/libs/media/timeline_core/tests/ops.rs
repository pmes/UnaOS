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
    let closed = lead.close_gaps(0).unwrap();
    assert_eq!(closed.tracks[0].clips, vec![Clip::new(a, 0, 10, 0), Clip::new(b, 20, 30, 10), Clip::new(c, 0, 10, 20)]);
    assert_eq!((closed.tracks[0].transitions.len(), closed.tracks[0].transitions[0].at), (1, 20), "the dissolve rides");
    assert_eq!(closed.tracks[1], lead.tracks[1], "the other track never moves");
    assert_eq!((closed.track_gaps(0), lead.tracks[0].clips[0].at), (vec![], 3), "pure");
    assert_eq!(closed.close_gaps(0), Err(EditError::Gap));
    assert_eq!(lead.close_gaps(1), Err(EditError::Gap), "a track with no gap");
    assert_eq!(lead.close_gaps(5), Err(EditError::NoTrack));
    let mut two = tl.clone();
    two.tracks[0].clips[2].at = 27;
    two.validate().unwrap();
    let two = two.add_transition_to_black(0, 10, d, 5).unwrap();
    assert_eq!(two.track_gaps(0), vec![(10, 15), (25, 27)]);
    assert_eq!(two.close_gaps(0), Err(EditError::Transition), "the second close refuses the whole op");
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
    assert_eq!(st.timeline, tl.close_gaps(0).unwrap());
    assert_eq!(st.verb("gap-close-all"), Some(Err(EditError::Gap)));
    assert_eq!(st.undo_depth(), 1, "a refusal commits nothing");
    assert!(st.undo());
    assert_eq!((st.timeline.clone(), st.undo_depth()), (tl, 0));
    println!("striagapcloseall: gap-close-all one undo step, undo restores");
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

// ---- STRIATRACKEND (LEDGER SR9695): the end of one track (named tail block) ----

/// V1 (A@0, B@15, C@25..35) ends at 35, the clipless A1 and a track past the last read 0, V1's end is the timeline's;
/// an empty track added leaves `common_gaps` as it was (skipped).
#[test]
fn striatrackend_track_end() {
    let (tl, _, _, _) = striagapwords_tl();
    assert_eq!((tl.track_end(0), tl.track_end(1), tl.track_end(9)), (35, 0, 0));
    assert_eq!(tl.track_end(0), tl.end());
    let before = tl.common_gaps();
    let mut more = tl.clone();
    more.add_track(Kind::Audio);
    assert_eq!((more.track_end(2), more.common_gaps()), (0, before));
    println!("striatrackend: V1 ends at 35, A1 and track 9 at 0, common_gaps unchanged by an empty track");
}

// ---- STRIATRACKSTARTSEEK (LEDGER SR9734): the start of one track (named tail block) ----

/// V1 (A@0, B@15, C@25..35) starts at 0 (a real start, `Some(0)`), the clipless A1 and a track past the last read `None`;
/// with V1's first clip removed it starts at 15, the end of its leading gap; its end is unmoved.
#[test]
fn striatrackstartseek_track_start() {
    let (tl, _, _, _) = striagapwords_tl();
    assert_eq!((tl.track_start(0), tl.track_start(1), tl.track_start(9)), (Some(0), None, None));
    let mut later = tl.clone();
    later.tracks[0].clips.remove(0);
    assert_eq!(later.track_start(0), Some(15));
    assert_eq!(later.track_gaps(0).first().map(|g| g.1), later.track_start(0));
    assert_eq!(later.track_end(0), 35);
    println!("striatrackstartseek: V1 starts at 0, then 15; A1 and track 9 None");
}
