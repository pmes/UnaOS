// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NLE1 (SR194) M1: the CMX 3600 EDL — writer and reader agree byte for byte; a real editor's shape reads; each
//! refusal is named.

use timeline_core::edl::{self, EdlError};
use timeline_core::{Clip, EditError, Kind, Timeline};

fn cut() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(a, 23, 33, 25)];
    tl.tracks[1].clips = vec![Clip::new(b, 0, 10, 10)];
    tl.tracks[2].clips = vec![Clip::new(a, 13, 23, 0), Clip::new(b, 0, 10, 10)];
    tl
}

const CUT: &str = "TITLE: CUT ONE
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00

001  A        V     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
002  A        A     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10
003  B        V2    C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
004  B        A     C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20
005  A        V     C        00:00:00:23 00:00:01:08 00:00:01:00 00:00:01:10
";

#[test]
fn writer_output_is_the_known_text_and_reads_back() {
    let tl = cut();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    assert_eq!(text, CUT);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
}

#[test]
fn a_real_editors_edl_reads() {
    // The shape an editor exports: a record start at 01:00:00:00, FROM CLIP NAME comments, a black (BL) event, no
    // UNA comments (the caller's frame rate applies; reel lengths are their furthest out points).
    let text = "TITLE: SEQUENCE 01
FCM: NON-DROP FRAME

001  TAPE01   V     C        00:00:10:00 00:00:15:00 01:00:00:00 01:00:05:00
* FROM CLIP NAME: interview.mov
002  TAPE02   V     C        00:01:00:12 00:01:02:12 01:00:05:00 01:00:07:00
* FROM CLIP NAME: broll.mov
003  TAPE01   A     C        00:00:10:00 00:00:15:00 01:00:00:00 01:00:05:00
004  BL       V     C        00:00:00:00 00:00:01:00 01:00:07:00 01:00:08:00
";
    let tl = edl::parse(text, 25).unwrap();
    assert_eq!(tl.fps(), Some(25));
    assert_eq!(tl.sources.len(), 2);
    let t1 = tl.source_by_reel("TAPE01").unwrap();
    let t2 = tl.source_by_reel("TAPE02").unwrap();
    assert_eq!(t1.duration, 15 * 25);
    assert_eq!(t2.duration, 62 * 25 + 12);
    assert_eq!(tl.tracks.len(), 2);
    assert_eq!(tl.tracks[0].kind, Kind::Video);
    assert_eq!(tl.tracks[0].clips, vec![Clip::new(t1.id, 250, 375, 90_000), Clip::new(t2.id, 1512, 1562, 90_125)]);
    assert_eq!(tl.tracks[1].clips, vec![Clip::new(t1.id, 250, 375, 90_000)]);
    assert_eq!(tl.end(), 90_175);
}

#[test]
fn refusals_are_named() {
    let ev = |s: &str| format!("TITLE: X\nFCM: NON-DROP FRAME\n{s}\n");
    assert_eq!(edl::parse("TITLE: X\nFCM: DROP FRAME\n* UNA FPS 25\n", 30), Err(EdlError::DropFrame { line: 2 })); // STRIATCTHREE (SR9030): drop-frame off 30 / 60 (a bare DROP FRAME reads: file tail)
    assert_eq!(edl::parse("FCM: 24P\n", 24), Err(EdlError::Fcm { line: 1 }));
    assert_eq!(
        edl::parse(&ev("001  A        V     C        00:00:00;00 00:00:01;00 00:00:00;00 00:00:01;00"), 30),
        Err(EdlError::DropFrame { line: 3 })
    );
    assert_eq!(
        edl::parse(&ev("002  A        V     D    025 00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00"), 25),
        Err(EdlError::Transition { line: 3 })
    );
    assert_eq!(
        edl::parse(&ev("001  A        AA    C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00"), 25),
        Err(EdlError::Channel { line: 3 })
    );
    assert_eq!(
        edl::parse(&ev("001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:02:00"), 25),
        Err(EdlError::Duration { line: 3 })
    );
    assert_eq!(
        edl::parse(&ev("001  A        V     C        00:00:00:25 00:00:01:00 00:00:00:00 00:00:00:00"), 25),
        Err(EdlError::Timecode { line: 3 })
    );
    assert_eq!(edl::parse(&ev("M2   A       050.0                00:00:00:00"), 25), Err(EdlError::Syntax { line: 3 }));
    assert_eq!(
        edl::parse(
            &ev("001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n002  A        V     C        00:00:00:00 00:00:01:00 00:00:00:20 00:00:01:20"),
            25
        ),
        Err(EdlError::Edit(EditError::Overlap))
    );
    assert_eq!(edl::parse("* UNA FPS 0\n", 25), Err(EdlError::Fps));
    // the writer refuses what CMX cannot carry
    let mut tl = Timeline::new(25);
    tl.add_source("NINECHARS", 10);
    assert_eq!(edl::write(&tl, "X"), Err(EdlError::Reel));
    let mut tl = Timeline::new(25);
    tl.tb.num = 1001;
    tl.tb.den = 30000;
    assert!(edl::write(&tl, "X").is_ok_and(|s| s.contains("FCM: DROP FRAME"))); // SR9837 (b): SR9030 STRIATCTHREE writes a 30000/1001 timeline as drop-frame on the fold; was: assert_eq!(edl::write(&tl, "X"), Err(EdlError::Fps));
    tl.tb.den = 24001; // STRIATCNTSC24EDL (SR9966): 30000/1001 (SR9030) and 24000/1001 (SR9966) now write; 1001/24001 names no nominal
    assert_eq!(edl::write(&tl, "X"), Err(EdlError::Fps));
}

#[test]
fn timecodes() {
    assert_eq!(edl::timecode(0, 25), "00:00:00:00");
    assert_eq!(edl::timecode(90_125, 25), "01:00:05:00");
    assert_eq!(edl::timecode(29, 30), "00:00:00:29");
}

// ── NLESIZEPOLICY (LEDGER SR394): a reel's size policy is a `* UNA SIZE` line of the one codec ──────────────────────────

#[test]
fn nlesizepolicy_edl_round_trip_carries_the_reels_policy() {
    use timeline_core::{SizePolicy, SourceId};
    // Absent = Letterbox: the known text is unchanged (no SIZE line), so every EDL written before reads and writes as it did.
    let tl = cut();
    assert!(tl.sources.iter().all(|s| s.size_policy == SizePolicy::Letterbox));
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), CUT);
    assert!(edl::parse(CUT, 25).unwrap().sources.iter().all(|s| s.size_policy == SizePolicy::Letterbox));
    // Each non-default policy writes one line right after its reel's SOURCE line and reads back.
    for p in [SizePolicy::Fill, SizePolicy::Stretch, SizePolicy::Adopt] {
        let tl = cut().set_size_policy(SourceId(1), p).unwrap();
        let text = edl::write(&tl, "CUT ONE").unwrap();
        let want = CUT.replace("* UNA SOURCE B 00:00:02:00\n", &format!("* UNA SOURCE B 00:00:02:00\n* UNA SIZE B {}\n", p.name()));
        assert_eq!(text, want);
        let back = edl::parse(&text, 25).unwrap();
        assert_eq!(back, tl);
        assert_eq!((back.sources[0].size_policy, back.sources[1].size_policy), (SizePolicy::Letterbox, p));
        assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text, "write(parse(write)) byte-identical");
    }
    // An explicit `letterbox` reads (and writes back as nothing); a SIZE line before an implicitly cited reel applies; case is ignored.
    let explicit = CUT.replace("* UNA SOURCE A 00:00:02:00\n", "* UNA SOURCE A 00:00:02:00\n* UNA SIZE A letterbox\n");
    assert_eq!(edl::write(&edl::parse(&explicit, 25).unwrap(), "CUT ONE").unwrap(), CUT);
    let implicit = "* UNA FPS 25\n* UNA SIZE C FILL\n001  C        V     C        00:00:00:00 00:00:00:10 00:00:00:00 00:00:00:10\n";
    let t = edl::parse(implicit, 25).unwrap();
    assert_eq!((t.sources[0].reel.as_str(), t.sources[0].size_policy), ("C", SizePolicy::Fill));
    // Refused by name: an unknown policy, a reel nothing cites, a second line for one reel, a malformed line.
    let with = |line: &str| CUT.replace("* UNA SOURCE B 00:00:02:00\n", &format!("* UNA SOURCE B 00:00:02:00\n{line}\n"));
    assert_eq!(edl::parse(&with("* UNA SIZE B crop"), 25), Err(EdlError::Syntax { line: 6 }));
    assert_eq!(edl::parse(&with("* UNA SIZE Z fill"), 25), Err(EdlError::Syntax { line: 6 }));
    assert_eq!(edl::parse(&with("* UNA SIZE B fill\n* UNA SIZE B stretch"), 25), Err(EdlError::Syntax { line: 7 }));
    assert_eq!(edl::parse(&with("* UNA SIZE B"), 25), Err(EdlError::Syntax { line: 6 }));
    // The property's edit refuses a source the timeline does not hold.
    assert_eq!(cut().set_size_policy(SourceId(9), SizePolicy::Fill), Err(EditError::NoSource));
}

#[test]
fn nlesizepolicy_place_is_the_one_geometry() {
    use timeline_core::SizePolicy;
    use yuv_core::scale::Rect;
    let r = |w, h, x, y| Rect { w, h, x, y };
    // SR379's switch: 1280x720 into the reel's 768x512.
    let lb = SizePolicy::Letterbox.place(1280, 720, 768, 512);
    assert_eq!((lb.src, lb.dst), (r(1280, 720, 0, 0), r(768, 432, 0, 40)));
    let fill = SizePolicy::Fill.place(1280, 720, 768, 512);
    assert_eq!((fill.src, fill.dst), (r(1080, 720, 100, 0), r(768, 512, 0, 0)), "the box's 3:2 centred in the 16:9 frame");
    let st = SizePolicy::Stretch.place(1280, 720, 768, 512);
    assert_eq!((st.src, st.dst), (r(1280, 720, 0, 0), r(768, 512, 0, 0)));
    assert_eq!(SizePolicy::Adopt.place(1280, 720, 768, 512), lb, "a box adopts as Letterbox");
    // A tall frame: Fill crops rows.
    let tall = SizePolicy::Fill.place(100, 400, 200, 100);
    assert_eq!((tall.src, tall.dst), (r(100, 50, 0, 175), r(200, 100, 0, 0)));
    assert_eq!(["letterbox", "fill", "stretch", "adopt"].map(|n| SizePolicy::from_name(n).map(|p| p.name())), [Some("letterbox"), Some("fill"), Some("stretch"), Some("adopt")]);
    assert_eq!(SizePolicy::from_name("crop"), None);
}

#[test]
fn nlesizepolicy_blit_policy_samples_by_the_place() {
    use timeline_core::SizePolicy;
    use timeline_core::view::{Canvas, Order, Still};
    // A 4x2 frame whose pixel (x, y) is [x, y, 7, 255].
    let s = Still { width: 4, height: 2, rgba: (0..2u8).flat_map(|y| (0..4u8).flat_map(move |x| [x, y, 7, 255])).collect() };
    let paint = |fit: SizePolicy, order: Order| {
        let mut c = Canvas::new(2, 2, order);
        c.rect(0, 0, 2, 2, [9, 9, 9, 9]);
        c.blit_policy(&s, 0, 0, 2, 2, fit);
        c.px.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect::<Vec<_>>()
    };
    // Letterbox: 2x1 at row 0 (y (2-1)/2 = 0), columns 0 and 2 of row 0; row 1 untouched.
    assert_eq!(paint(SizePolicy::Letterbox, Order::Rgba), vec![[0, 0, 7, 255], [2, 0, 7, 255], [9, 9, 9, 9], [9, 9, 9, 9]]);
    // Fill: the centred 2x2 (columns 1..3), every pixel.
    assert_eq!(paint(SizePolicy::Fill, Order::Rgba), vec![[1, 0, 7, 255], [2, 0, 7, 255], [1, 1, 7, 255], [2, 1, 7, 255]]);
    // Stretch: columns 0 and 2 of both rows.
    assert_eq!(paint(SizePolicy::Stretch, Order::Rgba), vec![[0, 0, 7, 255], [2, 0, 7, 255], [0, 1, 7, 255], [2, 1, 7, 255]]);
    // The canvas's byte order applies to every sample.
    assert_eq!(paint(SizePolicy::Stretch, Order::Bgra)[3], [7, 1, 2, 255]);
    // blit_fit is the Letterbox.
    let mut c = Canvas::new(2, 2, Order::Rgba);
    c.rect(0, 0, 2, 2, [9, 9, 9, 9]);
    c.blit_fit(&s, 0, 0, 2, 2);
    assert_eq!(c.px.chunks(4).map(|p| [p[0], p[1], p[2], p[3]]).collect::<Vec<_>>(), paint(SizePolicy::Letterbox, Order::Rgba));
}

// ---- NLEWIPES (LEDGER SR679): the `* UNA EASE` line (named tail block) ----

/// V1: A[0,20)@0, B[0,20)@20, a 5-tick dissolve on the cut eased `e`.
fn nlewipes_eased(e: timeline_core::Ease) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Video);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 20, 0), Clip::new(b, 0, 20, 20)];
    let mut tl = tl.add_transition(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    tl.tracks[0].transitions[0].ease = e;
    tl
}

const NLEWIPES_EASED: &str = "TITLE: EASE
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00

001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20
002  A        V     C        00:00:00:20 00:00:00:20 00:00:00:20 00:00:00:20
002  B        V     D    005 00:00:00:00 00:00:00:20 00:00:00:20 00:00:01:15
* UNA EASE inout
";

#[test]
fn nlewipes_the_ease_line_round_trips_byte_exact() {
    use timeline_core::Ease;
    let tl = nlewipes_eased(Ease::InOut);
    let text = edl::write(&tl, "EASE").unwrap();
    assert_eq!(text, NLEWIPES_EASED);
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!((back.tracks[0].transitions[0].ease, &back), (Ease::InOut, &tl));
    assert_eq!(edl::write(&back, "EASE").unwrap(), text);
    for e in [Ease::In, Ease::Out] {
        let t = edl::write(&nlewipes_eased(e), "EASE").unwrap();
        assert!(t.ends_with(&format!("* UNA EASE {}\n", e.name())), "{t}");
        assert_eq!(edl::parse(&t, 25).unwrap(), nlewipes_eased(e));
    }
    // a linear transition writes no EASE line: the text is the one before NLEWIPES
    assert_eq!(edl::write(&nlewipes_eased(Ease::Linear), "EASE").unwrap(), NLEWIPES_EASED.replace("* UNA EASE inout\n", ""));
    // a to-black carries it after its BL line
    let mut tb = Timeline::new(25);
    let a = tb.add_source("A", 50);
    tb.add_track(Kind::Video);
    tb.tracks[0].clips = vec![Clip::new(a, 0, 20, 0)];
    let mut tb = tb.add_transition_to_black(0, 20, timeline_core::TransitionKind::Dissolve, 5).unwrap();
    tb.tracks[0].transitions[0].ease = Ease::Out;
    let t = edl::write(&tb, "TB").unwrap();
    assert!(t.ends_with("002  BL       V     D    005 00:00:00:00 00:00:00:05 00:00:00:20 00:00:01:00\n* UNA EASE out\n"), "{t}");
    assert_eq!(edl::parse(&t, 25).unwrap(), tb);
}

#[test]
fn nlewipes_ease_refusals_are_named() {
    // the EASE line is line 10; an unknown word, the word `linear`, a second EASE, and one under no transition line
    let swap = |to: &str| NLEWIPES_EASED.replace("* UNA EASE inout\n", to);
    assert_eq!(edl::parse(&swap("* UNA EASE bounce\n"), 25), Err(EdlError::Syntax { line: 10 }));
    assert_eq!(edl::parse(&swap("* UNA EASE linear\n"), 25), Err(EdlError::Syntax { line: 10 }));
    assert_eq!(edl::parse(&swap("* UNA EASE in\n* UNA EASE out\n"), 25), Err(EdlError::Syntax { line: 11 }));
    let orphan = NLEWIPES_EASED.replace("001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n", "001  A        V     C        00:00:00:00 00:00:00:20 00:00:00:00 00:00:00:20\n* UNA EASE in\n");
    assert_eq!(edl::parse(&orphan, 25), Err(EdlError::Syntax { line: 8 }));
}

// ---- NLEXFADEPOWER (SR678): the A-only `D` event and `* UNA XFADE EQUAL`.

/// A1: A[10,30)@0, B[0,40)@20 and an explicit 8-tick crossfade on the cut at 20.
fn axf(curve: timeline_core::Curve) -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    let b = tl.add_source("B", 50);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 10, 30, 0), Clip::new(b, 0, 40, 20)];
    tl.add_audio_xfade(0, 20, 8, curve).unwrap()
}

const AXF: &str = "TITLE: AX
FCM: NON-DROP FRAME
* UNA FPS 25
* UNA SOURCE A 00:00:02:00
* UNA SOURCE B 00:00:02:00

001  A        A     C        00:00:00:10 00:00:01:05 00:00:00:00 00:00:00:20
002  A        A     C        00:00:01:05 00:00:01:05 00:00:00:20 00:00:00:20
002  B        A     D    008 00:00:00:00 00:00:01:15 00:00:00:20 00:00:02:10
* UNA XFADE EQUAL
";

#[test]
fn nlexfadepower_the_a_only_d_event_round_trips_byte_exact() {
    use timeline_core::{AudioXfade, Curve};
    let tl = axf(Curve::EqualPower);
    let text = edl::write(&tl, "AX").unwrap();
    assert_eq!(text, AXF);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back.audio_xfades, vec![AudioXfade { track: 0, at: 20, dur: 8, curve: Curve::EqualPower }]);
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "AX").unwrap(), text);
    // linear: the same two-line event, no XFADE line (absent = linear)
    let lin = edl::write(&axf(Curve::Linear), "AX").unwrap();
    assert_eq!(lin, AXF.replace("* UNA XFADE EQUAL\n", ""));
    assert_eq!(edl::parse(&lin, 25).unwrap(), axf(Curve::Linear));
}

#[test]
fn nlexfadepower_audio_transitions_and_xfade_lines_are_refused_by_name() {
    // a D on an audio channel with no cut there (the outgoing line names an out point no clip ends on)
    let nocut = AXF.replace("002  A        A     C        00:00:01:05 00:00:01:05", "002  A        A     C        00:00:01:04 00:00:01:04");
    assert_eq!(edl::parse(&nocut, 25), Err(EdlError::Transition { line: 9 }));
    // a wipe or BL on an audio channel
    assert_eq!(edl::parse(&AXF.replace("D    008", "W001 008"), 25), Err(EdlError::Transition { line: 9 }));
    let bl = AXF.replace("002  A        A     C        00:00:01:05 00:00:01:05", "002  BL       A     C        00:00:00:00 00:00:00:00");
    assert_eq!(edl::parse(&bl, 25), Err(EdlError::Transition { line: 9 }));
    // an XFADE line with no D line above it, twice, with another word, under a VIDEO dissolve
    let first = AXF.replace("00:00:00:20\n002", "00:00:00:20\n* UNA XFADE EQUAL\n002");
    assert_eq!(edl::parse(&first, 25), Err(EdlError::Syntax { line: 8 }));
    assert_eq!(edl::parse(&format!("{AXF}* UNA XFADE EQUAL\n"), 25), Err(EdlError::Syntax { line: 11 }));
    assert_eq!(edl::parse(&AXF.replace("XFADE EQUAL", "XFADE LINEAR"), 25), Err(EdlError::Syntax { line: 10 }));
    let video = AXF.replace(" A     C", " V     C").replace(" A     D", " V     D");
    assert_eq!(edl::parse(&video, 25), Err(EdlError::Syntax { line: 10 }));
    assert!(edl::parse(&video.replace("* UNA XFADE EQUAL\n", ""), 25).is_ok());
}

// ---- NLE5DRANGESAVE (LEDGER SR723): the `* UNA MARK` line (named tail block) ----

/// CUT with `m` as the header's last line (line 6).
fn nle5drangesave_at(m: &str) -> String {
    CUT.replace("00:00:02:00\n\n", &format!("00:00:02:00\n{m}\n\n"))
}

#[test]
fn nle5drangesave_the_mark_line_round_trips_byte_exact() {
    let text = nle5drangesave_at("* UNA MARK 5 15");
    let tl = edl::parse(&text, 25).unwrap();
    assert_eq!(tl.marks, (Some(5), Some(15)));
    let mut want = cut();
    want.marks = (Some(5), Some(15));
    assert_eq!(tl, want);
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text);
    // one mark alone: the other is `-`
    let half = nle5drangesave_at("* UNA MARK - 15");
    let tl = edl::parse(&half, 25).unwrap();
    assert_eq!(tl.marks, (None, Some(15)));
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), half);
    let tl = edl::parse(&nle5drangesave_at("* UNA MARK 5 -"), 25).unwrap();
    assert_eq!(tl.marks, (Some(5), None));
    // no marks: no MARK line, so every pinned EDL writes as before
    assert_eq!(cut().marks, (None, None));
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT);
}

#[test]
fn nle5drangesave_mark_refusals_are_named() {
    for bad in ["* UNA MARK 15 5", "* UNA MARK 5 5", "* UNA MARK x 15", "* UNA MARK - -", "* UNA MARK -1 15", "* UNA MARK 5", "* UNA MARK 5 15 20"] {
        assert_eq!(edl::parse(&nle5drangesave_at(bad), 25), Err(EdlError::Syntax { line: 6 }), "{bad}");
    }
    assert_eq!(edl::parse(&nle5drangesave_at("* UNA MARK 5 15\n* UNA MARK 5 15"), 25), Err(EdlError::Syntax { line: 7 }), "a second MARK line");
    assert_eq!(cut().set_marks((Some(15), Some(5))), Err(EditError::Marks));
    assert_eq!(cut().set_marks((Some(5), Some(5))), Err(EditError::Marks));
    assert_eq!(cut().set_marks((Some(-1), None)), Err(EditError::Negative));
    assert_eq!(cut().set_marks((None, Some(3))).map(|t| t.marks), Ok((None, Some(3))));
}

#[test]
fn nle5drangesave_the_editors_mark_words_commit_and_write() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::open(CUT, 25).unwrap();
    st.seek(5);
    assert_eq!(st.verb("mark in"), Some(Ok(())));
    st.seek(15);
    assert_eq!(st.verb("mark out"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), Some(15)), 2));
    assert_eq!(edl::write(&st.timeline, "CUT ONE").unwrap(), nle5drangesave_at("* UNA MARK 5 15"));
    assert_eq!(st.verb("mark out"), Some(Ok(())), "STRIAMARKWORDTOGGLE (SR9807): the word at its mark clears it"); assert_eq!(st.timeline.marks, (Some(5), None)); assert!(st.undo());
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(5), Some(15)), 2), "undo puts the out mark back");
    st.seek(2);
    assert_eq!(st.verb("mark out"), Some(Err(EditError::Marks)));
    assert_eq!(st.timeline.marks, (Some(5), Some(15)), "a refused mark leaves the marks");
    assert!(st.undo());
    assert_eq!(st.timeline.marks, (Some(5), None), "undo takes the out mark back");
    assert_eq!(st.verb("mark clear"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (None, None));
    assert_eq!(st.verb("mark sideways"), Some(Ok(())), "STRIAMARKERS (SR835): a marker named sideways"); assert!(st.undo());
    assert_eq!(edl::write(&st.timeline, "CUT ONE").unwrap(), CUT);
}

// ---- STRIAOPACITY (LEDGER SR868): the `* UNA ALPHA` line (named tail block) ----

/// A non-opaque clip writes ONE `* UNA ALPHA <pct>` line under its event and reads back equal; the opaque cut writes the
/// known text unchanged (`CUT`); each refusal is named.
#[test]
fn striaopacity_alpha_line_round_trips_and_refusals_are_named() {
    let tl = cut();
    assert!(!edl::write(&tl, "CUT ONE").unwrap().contains("ALPHA"), "an opaque timeline writes no ALPHA line");
    let tl = tl.set_opacity(&[(1, 0)], 50).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    assert_eq!(text.matches("* UNA ALPHA ").count(), 1);
    let ev = text.lines().position(|l| l.contains(" V2 ")).unwrap();
    assert_eq!(text.lines().nth(ev + 1), Some("* UNA ALPHA 50"), "under its own event");
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(back.tracks[1].clips[0].opacity, 50);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n";
    let v = "001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    let a = "001  A        A     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    assert_eq!(edl::parse(&format!("{head}* UNA ALPHA 50\n"), 25), Err(EdlError::Syntax { line: 3 }), "no event above");
    assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHA 101\n"), 25), Err(EdlError::Syntax { line: 4 }));
    assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHA half\n"), 25), Err(EdlError::Syntax { line: 4 }));
    assert_eq!(edl::parse(&format!("{head}{a}* UNA ALPHA 50\n"), 25), Err(EdlError::Edit(EditError::Opacity)), "audio");
    assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHA 0\n"), 25).unwrap().tracks[0].clips[0].opacity, 0);
}

// ---- STRIACLIPLINK (LEDGER SR863): `* UNA GROUP` is the event's link group (named tail block) ----
fn striacliplink_tl() -> Timeline {
    let mut tl = Timeline::new(25);
    let a = tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    tl.tracks[0].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl.tracks[1].clips = vec![Clip::new(a, 0, 10, 0), Clip::new(a, 10, 20, 10)];
    tl
}

#[test]
fn striacliplink_edl_group_round_trip() {
    let tl = striacliplink_tl().set_group(&[(0, 0), (1, 0)], 7).unwrap();
    let text = edl::write(&tl, "LINK").unwrap();
    assert_eq!(text.matches("* UNA GROUP 7\n").count(), 2, "{text}");
    assert!(text.contains("00:00:00:10\n* UNA GROUP 7\n002"), "the line follows its event: {text}");
    assert_eq!(edl::parse(&text, 25).unwrap(), tl);
}

#[test]
fn striacliplink_edl_group_zero_writes_nothing() {
    let text = edl::write(&striacliplink_tl(), "LINK").unwrap();
    assert!(!text.contains("GROUP"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap(), striacliplink_tl());
}

#[test]
fn striacliplink_edl_group_refusals() {
    let text = edl::write(&striacliplink_tl(), "LINK").unwrap();
    let head = text.find("001 ").unwrap();
    let early = format!("{}* UNA GROUP 3\n{}", &text[..head], &text[head..]);
    let line = early[..early.find("* UNA GROUP").unwrap()].lines().count() + 1;
    assert_eq!(edl::parse(&early, 25), Err(EdlError::Syntax { line }), "no event above");
    for bad in ["0", "x", "1 2", "-1"] {
        let t = text.replacen("\n002", &format!("\n* UNA GROUP {bad}\n002"), 1);
        let line = t[..t.find("* UNA GROUP").unwrap()].lines().count() + 1;
        assert_eq!(edl::parse(&t, 25), Err(EdlError::Syntax { line }), "{bad}");
    }
}

// ---- STRIACOLORLIFT (LEDGER SR869): the `* UNA COLOR` line (named tail block) ----

/// `cut()` with the V2 clip (B) graded: the line sits under its event, the text reads back to the same timeline, and the
/// ungraded `cut()` still writes the pinned `CUT` byte for byte.
#[test]
fn striacolorlift_color_line_round_trips() {
    let g = timeline_core::Grade { brightness: 100, contrast: -200, saturation: 300 };
    let tl = cut().set_grade(1, 0, g).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    let want = CUT.replace(
        "003  B        V2    C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20\n",
        "003  B        V2    C        00:00:00:00 00:00:00:10 00:00:00:10 00:00:00:20\n* UNA COLOR 100 -200 300\n",
    );
    assert_eq!(text, want);
    assert_eq!(edl::parse(&text, 25).unwrap(), tl);
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT);
}

/// Refused by name: no event above, misshapen words (Syntax with the line); out of range Edit(Grade); an audio event Edit(Kind).
#[test]
fn striacolorlift_color_refusals_are_named() {
    let head = "TITLE: C\nFCM: NON-DROP FRAME\n* UNA FPS 25\n* UNA SOURCE A 00:00:02:00\n";
    let v = "001  A        V     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10\n";
    let a = "001  A        A     C        00:00:00:13 00:00:00:23 00:00:00:00 00:00:00:10\n";
    assert_eq!(edl::parse(&format!("{head}* UNA COLOR 1 2 3\n{v}"), 25), Err(EdlError::Syntax { line: 5 }));
    assert_eq!(edl::parse(&format!("{head}{v}* UNA COLOR 1 2\n"), 25), Err(EdlError::Syntax { line: 6 }));
    assert_eq!(edl::parse(&format!("{head}{v}* UNA COLOR 1 x 3\n"), 25), Err(EdlError::Syntax { line: 6 }));
    assert_eq!(edl::parse(&format!("{head}{v}* UNA COLOR 1001 0 0\n"), 25), Err(EdlError::Edit(EditError::Grade)));
    assert_eq!(edl::parse(&format!("{head}{a}* UNA COLOR 1 2 3\n"), 25), Err(EdlError::Edit(EditError::Kind)));
    let ok = edl::parse(&format!("{head}{v}* UNA COLOR 0 0 -1000\n"), 25).unwrap();
    assert_eq!(ok.tracks[0].clips[0].grade.saturation, -1000);
}
// ---- STRIATCMORE (LEDGER SR964): drop-frame timecode text (named tail block) ----

/// SMPTE drop-frame: two numbers skipped each minute but every tenth (four at 60), labels strictly increasing, other
/// nominals non-drop, a negative tick reads as zero.
#[test]
fn striatcmore_timecode_drop_counts_smpte() {
    use timeline_core::edl::{timecode, timecode_drop};
    for (t, s) in [(0, "00:00:00;00"), (1799, "00:00:59;29"), (1800, "00:01:00;02"), (3597, "00:01:59;29"), (3598, "00:02:00;02"), (17981, "00:09:59;29"), (17982, "00:10:00;00"), (17983, "00:10:00;01"), (19782, "00:11:00;02"), (107892, "01:00:00;00"), (-5, "00:00:00;00")] {
        assert_eq!(timecode_drop(t, 30), s, "30 @ {t}");
    }
    assert_eq!(timecode_drop(3599, 60), "00:00:59;59");
    assert_eq!(timecode_drop(3600, 60), "00:01:00;04");
    assert_eq!(timecode_drop(35964, 60), "00:10:00;00");
    let mut last = timecode_drop(0, 30);
    for t in 1..18000 {
        let s = timecode_drop(t, 30);
        assert!(s > last, "{t}: {s} after {last}");
        last = s;
    }
    for (t, nom) in [(312, 25), (45, 24), (1800, 50)] {
        assert_eq!(timecode_drop(t, nom), timecode(t, nom), "non-drop nominal {nom}");
    }
}
// ---- STRIAKMARKERS (LEDGER SR9001): the kernel Player's marker keys' calls, host side (named tail block) ----

/// The Player's `m` / `M` bytes (vplay.rs `EDIT_KEYS`) name exactly `mark` / `unmark`; `edit_key` runs them through
/// `EditorState::verb` at the playhead, saves through `edl::write`, and `view_band` paints `view::paint_in` at
/// `Role::Tracks`. This is those same calls: one commit per word, the marker saved and re-read, the band showing it on the
/// ruler only, and `unmark` writing the EDL back byte for byte. The Player itself is unexercised (NLE-MARKERS-KERNEL-WITNESS).
#[test]
fn striakmarkers_the_players_key_words_mark_save_and_paint_the_band() {
    use timeline_core::editor::EditorState;
    use timeline_core::view::{self, Layout, Order, Role};
    let mut st = EditorState::open(CUT, 25).unwrap();
    st.seek(5);
    let w = 320u32;
    let h = view::RULER_H + st.timeline.tracks.len() as u32 * view::ROW_H;
    let plain = view::paint_in(&st, Layout::of_role(Role::Tracks, w, h, &st), Order::Rgba, None, None, None);
    assert_eq!(st.verb("mark"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "one commit");
    assert_eq!(st.timeline.markers, vec![timeline_core::Marker { at: 5, name: "M1".into(), colour: 0, len: 0 }]);
    assert_eq!(st.verb("mark"), Some(Err(EditError::Marker)), "a taken tick");
    assert_eq!(st.undo_depth(), 1, "a refused mark commits nothing");
    let text = edl::write(&st.timeline, "CUT ONE").unwrap();
    assert!(text.contains("* UNA MARKER 00:00:00:05 \"M1\"\n"), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap().markers, st.timeline.markers, "the saved marker re-reads");
    let l = Layout::of_role(Role::Tracks, w, h, &st);
    let marked = view::paint_in(&st, l, Order::Rgba, None, None, None);
    assert_eq!((plain.len(), marked.len()), ((w * h * 4) as usize, (w * h * 4) as usize));
    let mut inside = 0usize;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let i = (y * w as usize + x) * 4;
            if plain[i..i + 4] != marked[i..i + 4] {
                assert!((l.ruler_y as usize..l.tracks_y as usize).contains(&y), "a marker paints only on the ruler (y={y})");
                inside += 1;
            }
        }
    }
    assert!(inside > 0, "the band shows the marker");
    let (x, y) = ((l.x_of(5) - 1) as usize, l.ruler_y as usize); // the playhead line owns the apex column itself
    assert_eq!(marked[(y * w as usize + x) * 4..(y * w as usize + x) * 4 + 4], view::MARKER);
    assert_eq!(st.verb("unmark"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "one commit");
    assert!(st.timeline.markers.is_empty());
    assert_eq!(st.verb("unmark"), Some(Err(EditError::Marker)), "nothing to remove");
    assert_eq!(edl::write(&st.timeline, "CUT ONE").unwrap(), CUT, "unmark writes the EDL back byte for byte");
    println!("striakmarkers: mark -> M1 @5 saved, painted on the ruler ({inside} px); unmark -> CUT byte for byte");
}

// ---- STRIATCTHREE (LEDGER SR9030): drop-frame documents (named tail block) ----

/// A 30000/1001 timeline writes `FCM: DROP FRAME`, `* UNA FPS 30` and `;` labels (a clip past the first minute), and reads
/// back equal.
#[test]
fn striatcthree_drop_frame_round_trips() {
    let mut tl = Timeline::new(30);
    tl.tb = timeline_core::Timebase { num: 1001, den: 30000 };
    let a = tl.add_source("A", 4000);
    let v = tl.add_track(Kind::Video);
    tl.tracks[v].clips.push(Clip::new(a, 100, 2000, 0));
    let text = edl::write(&tl, "DF").expect("an NTSC 30 timeline writes");
    assert!(text.contains("\nFCM: DROP FRAME\n* UNA FPS 30\n"), "{text}");
    assert!(text.contains("* UNA SOURCE A 00:02:13;14\n"), "{text}");
    assert!(text.contains("A        V     C        00:00:03;10 00:01:06;22 00:00:00;00 00:01:03;12\n"), "{text}");
    assert_eq!(edl::parse(&text, 25), Ok(tl));
    println!("striatcthree: 30000/1001 writes and reads back drop-frame");
}

/// A foreign drop-frame EDL (no `* UNA FPS`) reads at 29.97: `00:01:00;02` is tick 1800, the base 30000/1001; a bare
/// `FCM: DROP FRAME` reads an empty 30000/1001 timeline (tests/edl.rs `refusals_are_named` held the old refusal).
#[test]
fn striatcthree_foreign_drop_frame_reads() {
    let ntsc = timeline_core::Timebase { num: 1001, den: 30000 };
    let text = "TITLE: F\nFCM: DROP FRAME\n\n001  A        V     C        00:00:00;00 00:01:00;02 00:00:00;00 00:01:00;02\n";
    let tl = edl::parse(text, 25).expect("drop-frame reads");
    assert_eq!(tl.tb, ntsc);
    let c = tl.tracks[0].clips[0];
    assert_eq!((c.src_in, c.src_out, c.at, c.end()), (0, 1800, 0, 1800));
    assert_eq!(edl::parse("TITLE: X\nFCM: DROP FRAME\n", 30).map(|t| (t.tb, t.tracks.len())), Ok((ntsc, 0)));
    let tl60 = edl::parse("FCM: DROP FRAME\n* UNA FPS 60\n001  A        V     C        00:00:00;00 00:01:00;04 00:00:00;00 00:01:00;04\n", 25).expect("59.94 reads");
    assert_eq!((tl60.tb, tl60.tracks[0].clips[0].src_out), (timeline_core::Timebase { num: 1001, den: 60000 }, 3600));
}

/// Still refused, each by name: a skipped label (`;00` at minute 1), drop-frame at a nominal but 30 / 60, `;` in a non-drop file.
#[test]
fn striatcthree_drop_refusals() {
    let ev = "001  A        V     C        00:00:00;00 00:01:00;00 00:00:00;00 00:01:00;00";
    assert_eq!(edl::parse(&format!("TITLE: X\nFCM: DROP FRAME\n\n{ev}\n"), 30), Err(EdlError::Timecode { line: 4 }));
    assert_eq!(edl::parse("FCM: DROP FRAME\n* UNA FPS 24\n", 30), Err(EdlError::DropFrame { line: 1 }));
    assert_eq!(edl::parse(&format!("FCM: NON-DROP FRAME\n{ev}\n"), 30), Err(EdlError::DropFrame { line: 2 }));
    let mut tl = Timeline::new(24);
    tl.tb = timeline_core::Timebase { num: 1001, den: 24001 }; // STRIATCNTSC24EDL (SR9966): 24000/1001 now writes (striatcntsc24edl_round_trips)
    assert_eq!(edl::write(&tl, "X"), Err(EdlError::Fps), "a base off 1001/(k*1000) has no nominal");
}

/// `drop_tick` inverts `drop_number` at 30 and 60 (and `timecode_drop` is built on it); other nominals are the identity.
#[test]
fn striatcthree_drop_number_inverse() {
    use timeline_core::edl::{drop_number, drop_tick, timecode_drop};
    for nom in [30u32, 60] {
        let mut prev = -1;
        for t in 0..40_000i64 {
            let n = drop_number(t, nom);
            assert!(n > prev, "strictly increasing at {t}");
            assert_eq!(drop_tick(n, nom), Some(t), "nominal {nom} tick {t}");
            prev = n;
        }
    }
    assert_eq!((drop_tick(1800, 30), drop_tick(1801, 30), drop_tick(18000, 30)), (None, None, Some(17982)));
    assert_eq!((drop_number(7, 25), drop_tick(7, 25), drop_number(-3, 30)), (7, Some(7), 0));
    assert_eq!(timecode_drop(1800, 30), "00:01:00;02");
}
// ---- STRIAPERFTHREE (LEDGER SR9037): timecode_in is timecode into a reused buffer (named tail block) ----
#[test]
fn striaperfthree_timecode_in_matches() {
    let mut buf = String::new();
    for fps in [0u32, 24, 25, 30] {
        for t in [-5i64, 0, 24, 25, 90_125, 10_000_000] {
            let want = edl::timecode(t, fps);
            assert_eq!(edl::timecode_in(&mut buf, t, fps), want, "t {t} fps {fps}");
        }
    }
    let cap = buf.capacity();
    assert_eq!(edl::timecode_in(&mut buf, 0, 25), "00:00:00:00");
    assert_eq!(buf.capacity(), cap, "the buffer is reused");
}
// ---- STRIAOPACITYKEYS (LEDGER SR9048): the `* UNA ALPHAKEYS` line (named tail block) ----

/// A clip with opacity points writes ONE `* UNA ALPHAKEYS` line under its event (after its ALPHA line) and reads back
/// equal; a timeline with no points writes what it wrote; each refusal is a named syntax error.
#[test]
fn striaopacitykeys_alphakeys_round_trip_and_refusals() {
    let tl = cut();
    let plain = edl::write(&tl, "CUT ONE").unwrap();
    assert!(!plain.contains("ALPHAKEYS"), "no points, no line");
    let tl = tl.set_opacity(&[(1, 0)], 50).unwrap().set_opacity_key(&[(1, 0)], 10, Some(0)).unwrap().set_opacity_key(&[(1, 0)], 19, Some(90)).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    let ev = text.lines().position(|l| l.contains(" V2 ")).unwrap();
    assert_eq!(text.lines().nth(ev + 1), Some("* UNA ALPHA 50"));
    assert_eq!(text.lines().nth(ev + 2), Some("* UNA ALPHAKEYS 0:0 9:90"), "source ticks, under its ALPHA line");
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n";
    let v = "001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    let a = "001  A        A     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    assert_eq!(edl::parse(&format!("{head}* UNA ALPHAKEYS 0:50\n"), 25), Err(EdlError::Syntax { line: 3 }), "no event above");
    for bad in ["0:101", "0-50", "x:50", "5:50 5:60", "5:50 2:60", "-1:50", "0:1 1:1 2:1 3:1 4:1 5:1 6:1 7:1 8:1"] {
        assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHAKEYS {bad}\n"), 25), Err(EdlError::Syntax { line: 4 }), "{bad:?}");
    }
    assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHAKEYS 0:50\n* UNA ALPHAKEYS 1:50\n"), 25), Err(EdlError::Syntax { line: 5 }), "a second line");
    assert_eq!(edl::parse(&format!("{head}{a}* UNA ALPHAKEYS 0:50\n"), 25), Err(EdlError::Edit(EditError::Opacity)), "audio");
    let one = edl::parse(&format!("{head}{v}* UNA ALPHAKEYS 0:0 24:96\n"), 25).unwrap();
    assert_eq!(one.tracks[0].clips[0].opacity_at(12), 48);
    println!("striaopacitykeys: ALPHAKEYS round trip");
}
// ---- STRIASEQRATEEDL (LEDGER SR9053): the `* UNA SEQRATE` line (named tail block) ----

/// CUT with `l` right after reel A's SOURCE line (line 5).
fn striaseqrateedl_at(l: &str) -> String {
    CUT.replace("* UNA SOURCE A 00:00:02:00\n", &format!("* UNA SOURCE A 00:00:02:00\n{l}\n"))
}

#[test]
fn striaseqrateedl_seqrate_round_trips() {
    for (word, rate) in [("12", (12u64, 1u64)), ("25/2", (25, 2))] {
        let text = striaseqrateedl_at(&format!("* UNA SEQRATE A {word}"));
        let tl = edl::parse(&text, 25).unwrap();
        let mut want = cut();
        want.sources[0].seq_rate = Some(rate);
        assert_eq!(tl, want, "{word}");
        assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "{word}: written right after its SOURCE line, byte exact");
    }
    let reduced = edl::parse(&striaseqrateedl_at("* UNA SEQRATE A 50/4"), 25).unwrap();
    assert_eq!(reduced.sources[0].seq_rate, Some((25, 2)), "read reduced");
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT, "no rate: no SEQRATE line");
    println!("striaseqrateedl: `* UNA SEQRATE A 12` / `25/2` round-trip byte exact; 50/4 reads as 25/2");
}

#[test]
fn striaseqrateedl_seqrate_refused_by_name() {
    for bad in ["* UNA SEQRATE A", "* UNA SEQRATE A 12 13", "* UNA SEQRATE A 0", "* UNA SEQRATE A 1/0", "* UNA SEQRATE A x", "* UNA SEQRATE A -3", "* UNA SEQRATE A 12.5", "* UNA SEQRATE B 12"] {
        assert_eq!(edl::parse(&striaseqrateedl_at(bad), 25), Err(EdlError::Syntax { line: 5 }), "{bad}");
    }
    let twice = striaseqrateedl_at("* UNA SEQRATE A 12\n* UNA SEQRATE A 12");
    assert_eq!(edl::parse(&twice, 25), Err(EdlError::Syntax { line: 6 }), "a second SEQRATE for one reel");
    let titled = striaseqrateedl_at("* UNA TITLE A \"Hi\"\n* UNA SEQRATE A 12");
    assert_eq!(edl::parse(&titled, 25), Err(EdlError::Syntax { line: 6 }), "a title has no file");
}

// ---- STRIADROPFRAMEFACE (LEDGER SR9078): typed timecode entry (named tail block) ----

fn striadropframeface_tl(num: u64, den: u64) -> Timeline {
    let mut tl = Timeline::new(25);
    tl.tb = timeline_core::Timebase { num, den };
    tl
}

/// `edl::tc_entry` on a drop-frame base reads the drop-frame label (either separator) through `drop_tick`; a frame count is
/// the tick; 59.94 skips four numbers; 23.976 reads non-drop at 24; 1/25 reads `parse_tc` at 25.
#[test]
fn striadropframeface_entry_reads_drop_frame() {
    let df = striadropframeface_tl(1001, 30000);
    assert_eq!(edl::tc_entry("00:01:00;02", &df), Ok(1800));
    assert_eq!(edl::tc_entry("00:01:00:02", &df), Ok(1800), "a colon on a drop base is the drop-frame label");
    assert_eq!(edl::tc_entry("00:10:00;00", &df), Ok(17982));
    assert_eq!(edl::tc_entry(" 1800 ", &df), Ok(1800));
    assert_eq!(edl::tc_entry("00:00:00;00", &df), Ok(0));
    assert_eq!(edl::tc_entry("00:01:00;04", &striadropframeface_tl(1001, 60000)), Ok(3600));
    assert_eq!(edl::tc_entry("00:00:02:00", &striadropframeface_tl(1001, 24000)), Ok(48));
    assert_eq!(edl::tc_entry("00:00:01:00", &striadropframeface_tl(1, 25)), Ok(25));
    for t in [0i64, 29, 30, 1799, 1800, 17981, 17982, 40_000] {
        assert_eq!(edl::tc_entry(&edl::timecode_drop(t, 30), &df), Ok(t), "the readout's label reads back: {t}");
    }
}

/// Refused, each by name: a dropped number (`;00` / `;01` at 30 off a tenth minute, `;03` at 60), a `;` off a drop-frame
/// base, a frame field past the nominal, a misplaced `;`, and a text that is neither shape.
#[test]
fn striadropframeface_entry_refuses_by_name() {
    let df = striadropframeface_tl(1001, 30000);
    for s in ["00:01:00;00", "00:01:00;01", "00:59:00;01"] {
        let e = edl::tc_entry(s, &df).unwrap_err();
        assert!(e.starts_with(&format!("{s} is a dropped drop-frame number")) && e.contains(";00-;01"), "{e}");
    }
    let e = edl::tc_entry("00:01:00;03", &striadropframeface_tl(1001, 60000)).unwrap_err();
    assert!(e.contains("dropped") && e.contains(";00-;03"), "{e}");
    let e = edl::tc_entry("00:00:01;00", &striadropframeface_tl(1, 25)).unwrap_err();
    assert_eq!(e, "00:00:01;00: `;` is drop-frame timecode, read only on a 29.97 / 59.94 timeline");
    for s in ["00:00:01:30", "00;00:01:00", "abc", "", "00:00:01", "-5"] {
        assert_eq!(edl::tc_entry(s, &df), Err(format!("{} is not HH:MM:SS:FF or a frame count", s.trim())), "{s:?}");
    }
    assert_eq!(edl::tc_entry("00:00:01:25", &striadropframeface_tl(1, 25)), Err(String::from("00:00:01:25 is not HH:MM:SS:FF or a frame count")));
}

// ---- STRIAGOTOMORE (LEDGER SR9097): the signed typed timecode (named tail block) ----

/// `edl::tc_delta`: `+` / `-` / bare over `tc_entry`, on 1/25 and 30000/1001; a lone sign, a doubled sign and a dropped
/// drop-frame number are each refused by `tc_entry`'s name.
#[test]
fn striagotomore_tc_delta_signs() {
    let pal = striadropframeface_tl(1, 25);
    let df = striadropframeface_tl(1001, 30000);
    assert_eq!(edl::tc_delta("+00:00:01:00", &pal), Ok(25));
    assert_eq!(edl::tc_delta("-00:00:01:00", &pal), Ok(-25));
    assert_eq!(edl::tc_delta(" -7 ", &pal), Ok(-7));
    assert_eq!(edl::tc_delta("00:00:00:05", &pal), Ok(5));
    assert_eq!(edl::tc_delta("-00:01:00;02", &df), Ok(-1800));
    assert!(edl::tc_delta("+", &pal).unwrap_err().ends_with("is not HH:MM:SS:FF or a frame count"));
    assert_eq!(edl::tc_delta("--5", &pal), Err(String::from("-5 is not HH:MM:SS:FF or a frame count")));
    assert!(edl::tc_delta("-00:01:00;00", &df).unwrap_err().starts_with("00:01:00;00 is a dropped drop-frame number"));
}
// ---- STRIAHANDLEFIT (LEDGER SR9117): the lifted reel fit (named tail block) ----
#[test]
fn striahandlefit_reel_fit_is_the_policy_and_adopt_mixes_letterbox() {
    use timeline_core::{SizePolicy, SourceId};
    assert_eq!(cut().reel_fit(SourceId(9), true), SizePolicy::Letterbox, "absent source");
    assert_eq!(cut().reel_fit(SourceId(1), false), SizePolicy::Letterbox, "the default");
    for p in SizePolicy::ALL {
        let tl = cut().set_size_policy(SourceId(1), p).unwrap();
        assert_eq!(tl.reel_fit(SourceId(1), true), p, "alone: the reel's own policy");
        let mixed = if p == SizePolicy::Adopt { SizePolicy::Letterbox } else { p };
        assert_eq!(tl.reel_fit(SourceId(1), false), mixed, "in a mix: Adopt places as Letterbox");
    }
}
// ---- STRIASEQHOLES (LEDGER SR9137): the `* UNA SEQHOLES` line (named tail block) ----
#[test]
fn striaseqholes_line_round_trips() {
    let text = striaseqrateedl_at("* UNA SEQHOLES A hold");
    let tl = edl::parse(&text, 25).unwrap();
    let mut want = cut();
    want.sources[0].seq_holes = true;
    assert_eq!(tl, want);
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "written right after its SOURCE line, byte exact");
    let both = striaseqrateedl_at("* UNA SEQRATE A 12\n* UNA SEQHOLES A hold");
    assert_eq!(edl::write(&edl::parse(&both, 25).unwrap(), "CUT ONE").unwrap(), both, "after the SEQRATE line");
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT, "holes refused: no SEQHOLES line");
    println!("striaseqholes: `* UNA SEQHOLES A hold` round-trips byte exact, after SEQRATE");
}

#[test]
fn striaseqholes_line_refusals() {
    for bad in ["* UNA SEQHOLES A", "* UNA SEQHOLES A refuse", "* UNA SEQHOLES A hold x", "* UNA SEQHOLES A Hold", "* UNA SEQHOLES B hold"] {
        assert_eq!(edl::parse(&striaseqrateedl_at(bad), 25), Err(EdlError::Syntax { line: 5 }), "{bad}");
    }
    let twice = striaseqrateedl_at("* UNA SEQHOLES A hold\n* UNA SEQHOLES A hold");
    assert_eq!(edl::parse(&twice, 25), Err(EdlError::Syntax { line: 6 }), "a second SEQHOLES for one reel");
    let titled = striaseqrateedl_at("* UNA TITLE A \"Hi\"\n* UNA SEQHOLES A hold");
    assert_eq!(edl::parse(&titled, 25), Err(EdlError::Syntax { line: 6 }), "a title has no files");
}
// ---- STRIASEQPATH (LEDGER SR9144): the `* UNA SEQPATH` line (named tail block) ----

#[test]
fn striaseqpath_round_trips_quoted() {
    let pat = "/shots/day one/f \"a\"_%04d.png";
    let text = striaseqrateedl_at("* UNA SEQRATE A 12\n* UNA SEQPATH A \"/shots/day one/f \\\"a\\\"_%04d.png\"");
    let tl = edl::parse(&text, 25).unwrap();
    let mut want = cut();
    want.sources[0].seq_rate = Some((12, 1));
    want.sources[0].seq_path = Some(String::from(pat));
    assert_eq!(tl, want, "the space and the quotes survive");
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "written right after SEQRATE, byte exact");
    println!("striaseqpath: `* UNA SEQPATH A \"<pat>\"` round-trips byte exact after SEQRATE");
}

#[test]
fn striaseqpath_bad_lines_are_syntax() {
    for bad in ["* UNA SEQPATH A", "* UNA SEQPATH A /f_%04d.png", "* UNA SEQPATH A \"\"", "* UNA SEQPATH A \"/f_%04d.png", "* UNA SEQPATH B \"/f_%04d.png\""] {
        assert_eq!(edl::parse(&striaseqrateedl_at(bad), 25), Err(EdlError::Syntax { line: 5 }), "{bad}");
    }
    let twice = striaseqrateedl_at("* UNA SEQPATH A \"/a_%d.png\"\n* UNA SEQPATH A \"/b_%d.png\"");
    assert_eq!(edl::parse(&twice, 25), Err(EdlError::Syntax { line: 6 }), "a second SEQPATH for one reel");
    let titled = striaseqrateedl_at("* UNA TITLE A \"Hi\"\n* UNA SEQPATH A \"/a_%d.png\"");
    assert_eq!(edl::parse(&titled, 25), Err(EdlError::Syntax { line: 6 }), "a title has no file");
    let first = CUT.replace("* UNA SOURCE A 00:00:02:00\n", "* UNA SEQPATH A \"/a_%d.png\"\n* UNA SOURCE A 00:00:02:00\n");
    assert_eq!(edl::parse(&first, 25), Err(EdlError::Syntax { line: 4 }), "before its SOURCE line");
}

#[test]
fn striaseqpath_none_writes_no_line() {
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT, "no pattern: no SEQPATH line");
    assert!(edl::parse(CUT, 25).unwrap().sources.iter().all(|s| s.seq_path.is_none()));
}
// ---- STRIASOURCEMARKSDOC (LEDGER SR9180): the `* UNA SRCMARK` line (named tail block) ----

#[test]
fn striasourcemarksdoc_srcmark_round_trip() {
    let text = nle5drangesave_at("* UNA MARK 5 15\n* UNA SRCMARK A 3 -\n* UNA SRCMARK B 1 40");
    let tl = edl::parse(&text, 25).unwrap();
    let want = cut().set_marks((Some(5), Some(15))).unwrap();
    let want = want.set_source_marks(timeline_core::SourceId(0), (Some(3), None)).unwrap();
    let want = want.set_source_marks(timeline_core::SourceId(1), (Some(1), Some(40))).unwrap();
    assert_eq!(tl, want);
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "after the MARK line, in source order");
    // only a marked reel writes a line; with no MARK line the SRCMARK line is the header's last
    let one = cut().set_source_marks(timeline_core::SourceId(1), (None, Some(7))).unwrap();
    let text = nle5drangesave_at("* UNA SRCMARK B - 7");
    assert_eq!(edl::write(&one, "CUT ONE").unwrap(), text);
    assert_eq!(edl::parse(&text, 25).unwrap(), one);
    // no source marks: every pinned EDL writes as before
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT);
}

#[test]
fn striasourcemarksdoc_srcmark_refusals() {
    for bad in ["* UNA SRCMARK A 15 5", "* UNA SRCMARK A 5 5", "* UNA SRCMARK A x 15", "* UNA SRCMARK A - -", "* UNA SRCMARK A -1 15", "* UNA SRCMARK A 5", "* UNA SRCMARK A 5 15 20", "* UNA SRCMARK Z 5 15", "* UNA SRCMARK A 50 -", "* UNA SRCMARK A - 51"] {
        assert_eq!(edl::parse(&nle5drangesave_at(bad), 25), Err(EdlError::Syntax { line: 6 }), "{bad}");
    }
    assert_eq!(edl::parse(&nle5drangesave_at("* UNA SRCMARK A 5 15\n* UNA SRCMARK A 1 2"), 25), Err(EdlError::Syntax { line: 7 }), "a second line for one reel");
    assert_eq!(cut().set_source_marks(timeline_core::SourceId(9), (Some(1), None)), Err(EditError::NoSource));
}
// ---- STRIAOPACITYEASE (LEDGER SR9192): the `:<leave>` field of an ALPHAKEYS token (named tail block) ----

/// A held or eased point writes `<tick>:<pct>:<leave>` and reads back equal; a linear point writes the old two fields;
/// `:linear` written out, an empty field and an unknown word are named syntax errors; an inout segment reads halfway.
#[test]
fn striaopacityease_alphakeys_token() {
    let keyed = cut().set_opacity_key(&[(1, 0)], 10, Some(0)).unwrap().set_opacity_key(&[(1, 0)], 19, Some(90)).unwrap();
    let line = |tl: &Timeline| edl::write(tl, "CUT ONE").unwrap().lines().find(|l| l.starts_with("* UNA ALPHAKEYS")).map(String::from);
    assert_eq!(line(&keyed).as_deref(), Some("* UNA ALPHAKEYS 0:0 9:90"), "linear: the two fields as before");
    let held = keyed.set_opacity_ease(&[(1, 0)], 10, None).unwrap();
    assert_eq!(line(&held).as_deref(), Some("* UNA ALPHAKEYS 0:0:hold 9:90"));
    let text = edl::write(&held, "CUT ONE").unwrap();
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, held);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n";
    let v = "001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    for bad in ["0:50:linear", "0:50:", "0:50:fast", "0:50:hold:in"] {
        assert_eq!(edl::parse(&format!("{head}{v}* UNA ALPHAKEYS {bad}\n"), 25), Err(EdlError::Syntax { line: 4 }), "{bad:?}");
    }
    let one = edl::parse(&format!("{head}{v}* UNA ALPHAKEYS 0:0:inout 24:96\n"), 25).unwrap();
    assert_eq!(one.tracks[0].clips[0].opacity_at(12), 48);
    println!("striaopacityease: ALPHAKEYS 0:0:hold 9:90 round trip");
}

// ---- STRIASEQRELINKUNDO (LEDGER SR9196): the frame size on the `* UNA SEQPATH` line (named tail block) ----

#[test]
fn striaseqrelinkundo_seqpath_size_round_trips() {
    let text = striaseqrateedl_at("* UNA SEQPATH A \"/shots/day one/f_%04d.png\" 1920x1080");
    let tl = edl::parse(&text, 25).unwrap();
    assert_eq!(tl.sources[0].seq_path.as_deref(), Some("/shots/day one/f_%04d.png"));
    assert_eq!(tl.sources[0].seq_size, Some((1920, 1080)));
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "the size word after the pattern, byte exact");
    let old = edl::parse(&striaseqrateedl_at("* UNA SEQPATH A \"/a_%d.png\""), 25).unwrap();
    assert_eq!((old.sources[0].seq_path.as_deref(), old.sources[0].seq_size), (Some("/a_%d.png"), None), "an older line reads, no size");
    let inner = edl::parse(&striaseqrateedl_at("* UNA SEQPATH A \"/a 4x4_%d.png\""), 25).unwrap();
    assert_eq!((inner.sources[0].seq_path.as_deref(), inner.sources[0].seq_size), (Some("/a 4x4_%d.png"), None), "a size-like word inside the quotes is the pattern");
    for bad in ["0x4", "4x0", "4x", "x4", "4X4", "4x4 5", "+4x4", "4x4x4"] {
        let l = format!("* UNA SEQPATH A \"/a_%d.png\" {bad}");
        assert_eq!(edl::parse(&striaseqrateedl_at(&l), 25), Err(EdlError::Syntax { line: 5 }), "{l}");
    }
    println!("striaseqrelinkundo: `* UNA SEQPATH A \"<pat>\" 1920x1080` round-trips; no size reads None; bad sizes are syntax");
}
// ---- STRIACLIPDISABLE (LEDGER SR9199): the `* UNA OFF` line (named tail block) ----

/// An off clip writes `* UNA OFF` right after its event line and reads back off; a timeline with no off clip writes no
/// such line; a second line on one event, a word after it, or no event above is a syntax error.
#[test]
fn striaclipdisable_off_round_trips() {
    let tl = cut();
    assert!(!edl::write(&tl, "CUT ONE").unwrap().contains("* UNA OFF"));
    let off = tl.set_off(&[(1, 0)], true).unwrap();
    let text = edl::write(&off, "CUT ONE").unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let i = lines.iter().position(|l| *l == "* UNA OFF").expect("the off line");
    assert!(lines[i - 1].contains("V2"), "after B's V2 event line: {:?}", lines[i - 1]);
    assert_eq!(lines.iter().filter(|l| **l == "* UNA OFF").count(), 1);
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, off);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let twice = text.replacen("* UNA OFF\n", "* UNA OFF\n* UNA OFF\n", 1);
    assert!(matches!(edl::parse(&twice, 30), Err(EdlError::Syntax { .. })), "a second line");
    let worded = text.replacen("* UNA OFF\n", "* UNA OFF NOW\n", 1);
    assert!(matches!(edl::parse(&worded, 30), Err(EdlError::Syntax { .. })), "a word after it");
    let orphan = format!("* UNA OFF\n{}", edl::write(&tl, "CUT ONE").unwrap());
    assert!(matches!(edl::parse(&orphan, 30), Err(EdlError::Syntax { .. })), "no event above");
    println!("striaclipdisable: `* UNA OFF` round-trips at line {}", i + 1);
}

// ---- STRIASOURCEKEPT (LEDGER SR9206): the `* UNA SOURCEMON` line (named tail block) ----

#[test]
fn striasourcekept_sourcemon_round_trip() {
    let text = nle5drangesave_at("* UNA SRCMARK B 1 -\n* UNA SOURCEMON B 7");
    let tl = edl::parse(&text, 25).unwrap();
    let mut want = cut().set_source_marks(timeline_core::SourceId(1), (Some(1), None)).unwrap();
    want.source_mon = Some((String::from("B"), 7));
    assert_eq!(tl, want);
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "after the SRCMARK lines, last in the header");
    // kept verbatim: an unknown reel or a tick past the reel parses and writes back (the host's open refuses it)
    for kept in ["* UNA SOURCEMON Z 3", "* UNA SOURCEMON A 99"] {
        let text = nle5drangesave_at(kept);
        assert_eq!(edl::write(&edl::parse(&text, 25).unwrap(), "CUT ONE").unwrap(), text, "{kept}");
    }
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT, "no monitor: as before");
}

#[test]
fn striasourcekept_sourcemon_refusals() {
    for bad in ["* UNA SOURCEMON B", "* UNA SOURCEMON B 7 8", "* UNA SOURCEMON B x", "* UNA SOURCEMON B -1"] {
        assert_eq!(edl::parse(&nle5drangesave_at(bad), 25), Err(EdlError::Syntax { line: 6 }), "{bad}");
    }
    assert_eq!(edl::parse(&nle5drangesave_at("* UNA SOURCEMON B 1\n* UNA SOURCEMON A 2"), 25), Err(EdlError::Syntax { line: 7 }), "a second line");
}
// ---- STRIATRACKLOCK (LEDGER SR9200): `track-lock` through the one commit, the guard, the `* UNA LOCK` line (named tail block) ----

/// The word toggles the selected clip's track (or the named one) as ONE undo step; an edit of a locked track, alone or in
/// a set with another track's clip, is refused `Locked` whole (timeline and undo depth unchanged); the other track edits;
/// undo steps back through the lock; each refusal of the word is `NoTrack`.
#[test]
fn striatracklock_word_and_guard() {
    use timeline_core::editor::EditorState;
    let tl0 = cut();
    let mut st = EditorState::new(tl0.clone());
    assert_eq!(st.verb("track-lock"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, the track of the clip under the playhead"); assert!(st.undo()); // STRIANOSEL (SR1338)
    st.select(2, 1).unwrap();
    assert_eq!(st.verb("track-lock"), Some(Ok(())));
    assert!(st.timeline.tracks[2].locked && !st.timeline.tracks[0].locked);
    assert_eq!((st.undo_depth(), st.selection), (1, Some((2, 1))), "one step, the selection stays");
    let locked = st.timeline.clone();
    assert_eq!(st.verb("delete"), Some(Err(EditError::Locked)));
    assert_eq!(st.verb("]"), Some(Err(EditError::Locked)));
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 1), "refused: nothing moved");
    st.select(0, 0).unwrap();
    st.select_add(2, 0).unwrap();
    assert_eq!(st.verb("delete"), Some(Err(EditError::Locked)), "a set over a locked track is refused whole");
    assert_eq!((&st.timeline, st.undo_depth()), (&locked, 1));
    st.select(0, 0).unwrap();
    assert_eq!(st.verb("delete"), Some(Ok(())), "the unlocked track edits");
    assert_eq!(st.timeline.tracks[2], locked.tracks[2]);
    assert!(st.undo() && st.undo());
    assert_eq!(st.timeline, tl0, "undo steps back through the lock");
    assert_eq!(st.verb("track-lock A"), Some(Ok(())));
    assert_eq!(st.verb("track-lock V2"), Some(Ok(())));
    assert_eq!(st.timeline.tracks.iter().map(|t| t.locked).collect::<Vec<_>>(), vec![false, true, true]);
    assert_eq!(st.verb("track-lock A1"), Some(Ok(())), "A1 is A");
    assert!(!st.timeline.tracks[2].locked);
    for bad in ["track-lock X", "track-lock A3", "track-lock V0", "track-lock A V"] {
        assert_eq!(st.verb(bad), Some(Err(EditError::NoTrack)), "{bad}");
    }
    println!("striatracklock: track-lock toggles one step; a locked edit refuses whole");
}

/// A locked A1 and V2 write `* UNA LOCK V2` / `* UNA LOCK A` last in the header and read back equal, byte-identical on
/// rewrite; no lock writes what it wrote; each refusal is a named syntax error.
#[test]
fn striatracklock_lock_line_round_trip_and_refusals() {
    let plain = edl::write(&cut(), "CUT ONE").unwrap();
    assert!(!plain.contains("UNA LOCK"), "no lock, no line");
    let tl = cut().set_track_lock(1, true).unwrap().set_track_lock(2, true).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    assert!(text.contains("* UNA SOURCE B 00:00:02:00\n* UNA LOCK V2\n* UNA LOCK A\n\n001"), "{text}");
    assert_eq!(plain.replace("\n\n001", "\n* UNA LOCK V2\n* UNA LOCK A\n\n001"), text, "only the two lines differ");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let with = |extra: &str| edl::parse(&plain.replace("\n\n001", &format!("\n{extra}\n\n001")), 25);
    let at = plain.lines().position(|l| l.is_empty()).unwrap() + 1;
    assert_eq!(with("* UNA LOCK V1").map(|t| t.tracks[0].locked), Ok(true));
    assert_eq!(with("* UNA LOCK"), Ok(cut()), "no space after the word: a comment");
    assert_eq!(with("* UNA LOCK A A"), Err(EdlError::Syntax { line: at }));
    assert_eq!(with("* UNA LOCK X"), Err(EdlError::Syntax { line: at }));
    assert_eq!(with("* UNA LOCK A2"), Err(EdlError::Syntax { line: at }));
    assert_eq!(with("* UNA LOCK V\n* UNA LOCK V1"), Err(EdlError::Syntax { line: at + 1 }));
    println!("striatracklock: * UNA LOCK round trip");
}
// ---- STRIACLIPLABEL (LEDGER SR9203): the `* UNA LABEL` line (named tail block) ----

/// A labelled clip writes ONE `* UNA LABEL <name>` line under its event and reads back equal; an unlabelled timeline
/// writes what it wrote; each refusal is a named syntax error.
#[test]
fn striacliplabel_round_trip_and_refusals() {
    let tl = cut();
    let plain = edl::write(&tl, "CUT ONE").unwrap();
    assert!(!plain.contains("LABEL"), "an unlabelled timeline writes no LABEL line");
    let tl = tl.set_label(&[(1, 0)], 2).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    assert_eq!(text.matches("* UNA LABEL ").count(), 1);
    let ev = text.lines().position(|l| l.contains(" V2 ")).unwrap();
    assert_eq!(text.lines().nth(ev + 1), Some("* UNA LABEL red"), "under its own event");
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n";
    let v = "001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    let a = "001  A        A     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    assert_eq!(edl::parse(&format!("{head}* UNA LABEL red\n"), 25), Err(EdlError::Syntax { line: 3 }), "no event above");
    for bad in ["mauve", "none", "2"] {
        assert_eq!(edl::parse(&format!("{head}{v}* UNA LABEL {bad}\n"), 25), Err(EdlError::Syntax { line: 4 }), "{bad:?}");
    }
    assert_eq!(edl::parse(&format!("{head}{a}* UNA LABEL Pink\n"), 25).unwrap().tracks[0].clips[0].label, 8, "audio clips take labels");
}
// ---- STRIATRACKLOCKALL (LEDGER SR9226): `track-lock all / none / others` through the parent's one fn and one commit (named tail block) ----

/// `all` locks every track as ONE undo step and a second `all` changes nothing (no step); `none` unlocks every track;
/// `others` on A1's clip locks V1 and V2 and leaves A1 open (an edit there runs, one on V1 is refused `Locked`); `others`
/// with nothing selected is `NoTrack`; undo steps back through each word.
#[test]
fn striatracklockall_all_none_others() {
    use timeline_core::editor::EditorState;
    let tl0 = cut();
    let mut st = EditorState::new(tl0.clone());
    let flags = |st: &EditorState| st.timeline.tracks.iter().map(|t| t.locked).collect::<Vec<_>>();
    assert_eq!(st.verb("track-lock others"), Some(Ok(())), "R136 (STRIANOSEL SR1338): nothing selected, every track but the one under the playhead"); assert!(st.undo()); // STRIANOSEL (SR1338)
    assert_eq!(st.verb("track-lock none"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 0, "nothing to unlock: no commit");
    assert_eq!(st.verb("track-lock all"), Some(Ok(())));
    assert_eq!((flags(&st), st.undo_depth()), (vec![true, true, true], 1));
    assert_eq!(st.verb("track-lock all"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 1, "already all locked: no commit");
    assert_eq!(st.verb("track-lock none"), Some(Ok(())));
    assert_eq!((flags(&st), st.undo_depth()), (vec![false, false, false], 2));
    st.select(2, 1).unwrap();
    assert_eq!(st.verb("track-lock others"), Some(Ok(())));
    assert_eq!((flags(&st), st.undo_depth()), (vec![true, true, false], 3));
    assert_eq!(st.verb("delete"), Some(Ok(())), "the open track edits");
    st.select(0, 0).unwrap();
    let before = st.timeline.clone();
    assert_eq!(st.verb("delete"), Some(Err(EditError::Locked)));
    assert_eq!(st.timeline, before);
    st.select(2, 0).unwrap();
    assert_eq!(st.verb("track-lock all"), Some(Ok(())));
    assert_eq!(flags(&st), vec![true, true, true]);
    assert_eq!(st.verb("track-lock others"), Some(Ok(())), "others unlocks the selected track");
    assert_eq!(flags(&st), vec![true, true, false]);
    while st.undo() {}
    assert_eq!(st.timeline, tl0, "undo steps back through every word");
    println!("striatracklockall: all / none / others one step each, none when nothing changes");
}
// ---- STRIACLIPNAME (LEDGER SR9221): the `* UNA NAME` line (named tail block) ----

/// A named clip writes ONE quoted `* UNA NAME` line under its event (after its ALPHA line) and reads back equal, quotes
/// and backslashes escaped; an unnamed timeline writes what it wrote.
#[test]
fn striaclipname_round_trip_quoted() {
    let tl = cut();
    let plain = edl::write(&tl, "CUT ONE").unwrap();
    assert!(!plain.contains("UNA NAME"), "unnamed, no line");
    let n = timeline_core::ClipName::new(r#"Say "hi" \ now"#).unwrap();
    let tl = tl.set_opacity(&[(1, 0)], 50).unwrap().set_name(1, 0, n).unwrap();
    let text = edl::write(&tl, "CUT ONE").unwrap();
    let ev = text.lines().position(|l| l.contains(" V2 ")).unwrap();
    assert_eq!(text.lines().nth(ev + 1), Some("* UNA ALPHA 50"));
    assert_eq!(text.lines().nth(ev + 2), Some(r#"* UNA NAME "Say \"hi\" \\ now""#), "quoted, under its ALPHA line");
    let back = edl::parse(&text, 30).unwrap();
    assert_eq!(back, tl);
    assert_eq!(back.tracks[1].clips[0].name.as_str(), r#"Say "hi" \ now"#);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    println!("striaclipname: UNA NAME round trip");
}

/// Each refusal is a named syntax error: no event above, a second line, an unquoted or half-quoted name, an empty name,
/// an unknown escape, a name past 32 bytes.
#[test]
fn striaclipname_edl_refusals() {
    let head = "TITLE: X\nFCM: NON-DROP FRAME\n";
    let v = "001  A        V     C        00:00:00:00 00:00:01:00 00:00:00:00 00:00:01:00\n";
    assert_eq!(edl::parse(&format!("{head}* UNA NAME \"x\"\n"), 25), Err(EdlError::Syntax { line: 3 }), "no event above");
    let long = format!("\"{}\"", "x".repeat(33));
    for bad in ["x", "\"x", "\"x\" y", "\"\"", "\"a\\qb\"", long.as_str()] {
        assert_eq!(edl::parse(&format!("{head}{v}* UNA NAME {bad}\n"), 25), Err(EdlError::Syntax { line: 4 }), "{bad:?}");
    }
    assert_eq!(edl::parse(&format!("{head}{v}* UNA NAME \"a\"\n* UNA NAME \"b\"\n"), 25), Err(EdlError::Syntax { line: 5 }), "a second line");
    let one = edl::parse(&format!("{head}{v}* UNA NAME \"Intro\"\n"), 25).unwrap();
    assert_eq!(one.tracks[0].clips[0].name.as_str(), "Intro");
    println!("striaclipname: UNA NAME refusals named");
}

// ---- STRIATRACKLOCKKERNEL (LEDGER SR9241): the ONE locked-tracks wording both faces print (named tail block) ----

/// `Timeline::locked_line`: no track locked, V1 and A1 locked (track order, kind and number), and V2 alone of V1 V2 A1.
#[test]
fn striatracklockkernel_locked_line() {
    let mut tl = Timeline::new(25);
    tl.add_source("A", 50);
    tl.add_track(Kind::Video);
    tl.add_track(Kind::Audio);
    assert_eq!(tl.locked_line(), "track-lock: no track locked");
    let both = tl.set_track_lock(0, true).unwrap().set_track_lock(1, true).unwrap();
    assert_eq!(both.locked_line(), "track-lock: V1 A1 locked");
    let mut three = Timeline::new(25);
    three.add_source("A", 50);
    three.add_track(Kind::Video);
    three.add_track(Kind::Video);
    three.add_track(Kind::Audio);
    let v2 = three.set_track_lock(1, true).unwrap();
    assert_eq!(v2.locked_line(), "track-lock: V2 locked");
    println!("striatracklockkernel: the locked-tracks line names V1 A1 / V2 / none");
}
// ---- STRIAMARKSNUDGE (LEDGER SR9312): the export marks stepped a frame and moved to the playhead (named tail block) ----

/// `in-` / `in+` / `out-` / `out+` step a mark one tick through `set_marks` (one undo step each); a crossing is
/// `EditError::Marks`, below 0 `EditError::Negative`, an unset mark `EditError::MarkUnset`, each leaving the marks.
/// `marks-here` moves both so the in mark is at the playhead with the length kept; past the end (35) `EditError::MarkEnd`.
#[test]
fn striamarksnudge_steps_and_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::open(CUT, 25).unwrap();
    assert_eq!(st.timeline.end(), 35);
    st.set_marks((Some(5), Some(15))).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("in+"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(6), Some(15)), d0 + 1));
    assert_eq!(st.verb("out-"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(6), Some(14)), d0 + 2));
    assert!(st.undo());
    assert_eq!(st.timeline.marks, (Some(6), Some(15)), "undo takes one step back");
    st.set_marks((Some(13), Some(14))).unwrap();
    assert_eq!(st.verb("in+"), Some(Err(EditError::Marks)));
    assert_eq!(st.verb("out-"), Some(Err(EditError::Marks)));
    assert_eq!(st.timeline.marks, (Some(13), Some(14)), "a refused step leaves the marks");
    st.set_marks((Some(0), Some(14))).unwrap();
    assert_eq!(st.verb("in-"), Some(Err(EditError::Negative)));
    assert_eq!(st.timeline.marks, (Some(0), Some(14)));
    st.set_marks((None, Some(14))).unwrap();
    assert_eq!(st.verb("in+"), Some(Err(EditError::MarkUnset)));
    assert_eq!(st.verb("marks-here"), Some(Err(EditError::MarkUnset)));
    assert_eq!(st.verb("out+"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (None, Some(15)));
    st.set_marks((Some(5), Some(15))).unwrap();
    st.seek(20);
    assert_eq!(st.verb("marks-here"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(20), Some(30)));
    st.seek(25);
    assert_eq!(st.verb("marks-here"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(25), Some(35)), "the out mark at the end is kept");
    st.seek(30);
    let d1 = st.undo_depth();
    assert_eq!(st.verb("marks-here"), Some(Err(EditError::MarkEnd)));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(25), Some(35)), d1), "refused, not clamped");
    assert_eq!(edl::write(&st.timeline, "CUT ONE").unwrap(), nle5drangesave_at("* UNA MARK 25 35"));
    println!("striamarksnudge: steps (5,15) -> (6,15) -> (6,14); marks-here 25 -> (25,35); 30 refused");
}

// ---- STRIAMARKSNUDGETEN (LEDGER SR9338): the export marks stepped ten frames (named tail block) ----

/// `in--` / `in++` / `out--` / `out++` step a mark ten ticks through the parent `step_mark` (one undo step each); a
/// crossing is `EditError::Marks`, below 0 `EditError::Negative`, an unset mark `EditError::MarkUnset`, each leaving the marks.
#[test]
fn striamarksnudgeten_steps_ten_and_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::open(CUT, 25).unwrap();
    st.set_marks((Some(12), Some(30))).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("in++"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(22), Some(30)), d0 + 1));
    let d1 = st.undo_depth();
    assert_eq!(st.verb("out--"), Some(Err(EditError::Marks)));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(22), Some(30)), d1), "a refused step leaves the marks");
    assert_eq!(st.verb("in--"), Some(Ok(())));
    assert_eq!(st.verb("in--"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(2), Some(30)));
    assert_eq!(st.verb("in--"), Some(Err(EditError::Negative)));
    assert_eq!(st.timeline.marks, (Some(2), Some(30)), "never clamped to 0");
    assert_eq!(st.verb("out--"), Some(Ok(())));
    assert_eq!(st.timeline.marks, (Some(2), Some(20)));
    assert!(st.undo());
    assert_eq!(st.timeline.marks, (Some(2), Some(30)), "undo takes one step back");
    st.set_marks((None, Some(30))).unwrap();
    assert_eq!(st.verb("in++"), Some(Err(EditError::MarkUnset)));
    assert_eq!(st.timeline.marks, (None, Some(30)));
    println!("striamarksnudgeten: (12,30) -> in++ (22,30) -> in-- x2 (2,30) -> out-- (2,20); refusals Marks / Negative / MarkUnset");
}

// ---- STRIAMARKSALL (LEDGER SR9352): the export marks set to the whole programme (named tail block) ----

/// `marks-all` sets the marks to 0 .. `Timeline::end` (35 on CUT) through `set_marks` (one undo step); again commits
/// nothing; undo restores the old marks; a programme with no clips is `EditError::EmptyProgramme`, the marks left.
#[test]
fn striamarksall_whole_programme_and_refusals() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::open(CUT, 25).unwrap();
    assert_eq!(st.timeline.end(), 35);
    st.set_marks((Some(5), Some(15))).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("marks-all"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(0), Some(35)), d0 + 1));
    assert_eq!(st.verb("marks-all"), Some(Ok(())));
    assert_eq!((st.timeline.marks, st.undo_depth()), ((Some(0), Some(35)), d0 + 1), "the same span commits nothing");
    assert!(st.undo());
    assert_eq!(st.timeline.marks, (Some(5), Some(15)), "undo takes one step back");
    let mut empty = EditorState::new(Timeline::new(25));
    assert_eq!(empty.verb("marks-all"), Some(Err(EditError::EmptyProgramme)));
    assert_eq!((empty.timeline.marks, empty.undo_depth()), ((None, None), 0));
    println!("striamarksall: (5,15) -> marks-all (0,35) +1 undo, again +0, undo (5,15); empty programme EmptyProgramme");
}

// ---- STRIAMARKSGOTO (LEDGER SR9388): the playhead to an export mark through the one seek (named tail block) ----

/// `goto-in` / `goto-out` seek the playhead to the in / out mark on CUT (end 35) with no undo step and the marks kept; an
/// out mark past the end seeks to the end (the seek clamp); an unset mark is `EditError::MarkUnset`, the playhead kept.
#[test]
fn striamarksgoto_seek_no_commit() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::open(CUT, 25).unwrap();
    assert_eq!(st.timeline.end(), 35);
    st.set_marks((Some(5), Some(15))).unwrap();
    let d0 = st.undo_depth();
    assert_eq!(st.verb("goto-in"), Some(Ok(())));
    assert_eq!((st.playhead, st.undo_depth(), st.timeline.marks), (5, d0, (Some(5), Some(15))));
    assert_eq!(st.verb("goto-out"), Some(Ok(())));
    assert_eq!((st.playhead, st.undo_depth(), st.timeline.marks), (15, d0, (Some(5), Some(15))));
    st.set_marks((Some(5), Some(50))).unwrap();
    assert_eq!(st.verb("goto-out"), Some(Ok(())));
    assert_eq!(st.playhead, 35, "a mark past the end seeks to the end");
    st.set_marks((None, Some(15))).unwrap();
    assert_eq!(st.verb("goto-in"), Some(Err(EditError::MarkUnset)));
    assert_eq!(st.playhead, 35, "a refused goto keeps the playhead");
    assert_eq!(st.verb("goto-out"), Some(Ok(())));
    assert_eq!(st.playhead, 15);
    println!("striamarksgoto: (5,15) goto-in 5, goto-out 15, +0 undo; out 50 -> 35; unset in MarkUnset");
}

// ---- STRIATCNTSCNEW (LEDGER SR9992): a media cadence's NTSC base (named tail block) ----

/// STRIATCNTSCNEW: 29.97 / 59.94 (and since SR10103 23.976) cadences take SR9030's NTSC bases; integer rates and fewer than two frames do not.
#[test]
fn striatcntscnew_media_tb() {
    let ntsc30 = timeline_core::Timebase { num: 1001, den: 30000 };
    let ntsc60 = timeline_core::Timebase { num: 1001, den: 60000 };
    assert_eq!(edl::ntsc_media_tb(300 * 1_001_000_000 / 30, 300), Some(ntsc30));
    assert_eq!(edl::ntsc_media_tb(600 * 1_001_000_000 / 60, 600), Some(ntsc60));
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 4_000, 300), Some(ntsc30), "within 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_000_000_000, 300), None, "exact 30");
    assert_eq!(edl::ntsc_media_tb(10_000_000_000, 600), None, "exact 60");
    assert_eq!(edl::ntsc_media_tb(12_000_000_000, 300), None, "25");
    assert_eq!(edl::ntsc_media_tb(12_500_000_000, 300), None, "24");
    assert_eq!(edl::ntsc_media_tb(300 * 1_001_000_000 / 24, 300), Some(timeline_core::Timebase { num: 1001, den: 24000 }), "23.976 (NLE-TC-NTSC24-NEW BUILT by SR10103)");
    assert_eq!(edl::ntsc_media_tb(33_366_667, 1), None, "one frame");
    assert_eq!(edl::ntsc_media_tb(0, 0), None, "no frames");
    println!("striatcntscnew: 29.97 -> 1001/30000, 59.94 -> 1001/60000, 23.976 -> 1001/24000; 30 / 60 / 25 / 24 / 1 / 0 frames -> None");
}

// ---- STRIATCNTSC24EDL (LEDGER SR9966): the `* UNA NTSC` line (named tail block) ----

/// A 24000/1001 timeline writes NON-DROP at its nominal 24 with `* UNA NTSC` after `* UNA FPS` and `:` labels (a clip past
/// the first minute), and reads back equal; 48000/1001 writes `* UNA FPS 48` and the line.
#[test]
fn striatcntsc24edl_round_trips() {
    let mut tl = Timeline::new(24);
    tl.tb = timeline_core::Timebase { num: 1001, den: 24000 };
    let a = tl.add_source("A", 4000);
    let v = tl.add_track(Kind::Video);
    tl.tracks[v].clips.push(Clip::new(a, 100, 2000, 0));
    let text = edl::write(&tl, "NTSC").expect("a 23.976 timeline writes");
    assert!(text.contains("\nFCM: NON-DROP FRAME\n* UNA FPS 24\n* UNA NTSC\n"), "{text}");
    assert!(text.contains("* UNA SOURCE A 00:02:46:16\n"), "{text}");
    assert!(text.contains("A        V     C        00:00:04:04 00:01:23:08 00:00:00:00 00:01:19:04\n"), "{text}");
    assert_eq!(text.matches("UNA NTSC").count(), 1, "{text}");
    assert_eq!(edl::parse(&text, 25), Ok(tl));
    let mut tl48 = Timeline::new(48);
    tl48.tb = timeline_core::Timebase { num: 1001, den: 48000 };
    let text48 = edl::write(&tl48, "N48").expect("a 47.952 timeline writes");
    assert!(text48.contains("\n* UNA FPS 48\n* UNA NTSC\n"), "{text48}");
    assert_eq!(edl::parse(&text48, 25).map(|t| t.tb), Ok(tl48.tb));
    println!("striatcntsc24edl: 24000/1001 and 48000/1001 write `* UNA NTSC` and read back");
}

/// `* UNA NTSC` reads at any rate (FPS 30 under NON-DROP is 30000/1001 and writes back drop-frame, same ticks); with
/// anything after the word it is a syntax error naming its line; without it the base is 1/n; 1/n and drop-frame texts
/// carry no `* UNA NTSC` line.
#[test]
fn striatcntsc24edl_reads_and_refuses() {
    let ntsc30 = timeline_core::Timebase { num: 1001, den: 30000 };
    let ndf = "FCM: NON-DROP FRAME\n* UNA FPS 30\n* UNA NTSC\n\n001  A        V     C        00:00:00:00 00:01:00:00 00:00:00:00 00:01:00:00\n";
    let tl = edl::parse(ndf, 25).expect("a non-drop 29.97 text reads");
    assert_eq!((tl.tb, tl.tracks[0].clips[0].src_out), (ntsc30, 1800));
    let back = edl::write(&tl, "X").expect("writes");
    assert!(back.contains("\nFCM: DROP FRAME\n") && !back.contains("UNA NTSC"), "{back}");
    assert_eq!(edl::parse(&back, 25).map(|t| t.tracks[0].clips[0].src_out), Ok(1800));
    assert_eq!(edl::parse("FCM: NON-DROP FRAME\n* UNA FPS 24\n* UNA NTSC 2\n", 25), Err(EdlError::Syntax { line: 3 }));
    assert_eq!(edl::parse("* UNA FPS 24\n", 25).map(|t| t.tb), Ok(timeline_core::Timebase { num: 1, den: 24 }));
    assert!(!edl::write(&cut(), "X").expect("1/25 writes").contains("UNA NTSC"));
    let mut df = Timeline::new(30);
    df.tb = ntsc30;
    assert!(!edl::write(&df, "X").expect("30000/1001 writes").contains("UNA NTSC"));
}

// ---- STRIACLIPTHROUGHMARKSAVE (LEDGER SR9913): the `* UNA THROUGHMARKS` line (named tail block) ----

/// The bare line after `* UNA SOURCEMON` parses onto `through_marks` and writes back byte for byte; CUT reads off and writes
/// no line; a trailing word and a second line are syntax errors at their lines.
#[test]
fn striaclipthroughmarksave_line_round_trips() {
    let text = nle5drangesave_at("* UNA SOURCEMON B 7\n* UNA THROUGHMARKS");
    let tl = edl::parse(&text, 25).unwrap();
    let mut want = cut();
    want.source_mon = Some((String::from("B"), 7));
    want.through_marks = true;
    assert_eq!(tl, want);
    assert_eq!(edl::write(&tl, "CUT ONE").unwrap(), text, "after the SOURCEMON line, before the blank line");
    assert!(!edl::parse(CUT, 25).unwrap().through_marks);
    assert_eq!(edl::write(&cut(), "CUT ONE").unwrap(), CUT, "off: as before");
    assert_eq!(edl::parse(&nle5drangesave_at("* UNA THROUGHMARKS x"), 25), Err(EdlError::Syntax { line: 6 }), "a trailing word");
    assert_eq!(edl::parse(&nle5drangesave_at("* UNA THROUGHMARKS\n* UNA THROUGHMARKS"), 25), Err(EdlError::Syntax { line: 7 }), "a second line");
}
// ---- STRIASNAPSHOTEDL (LEDGER SR9918): the kept versions ride the document (named tail block) ----

/// Nothing kept writes `write`'s bytes; kept versions follow the document as `* UNA SNAPSHOT "<name>" ` lines that
/// `parse` skips and `parse_kept` reads back in order (sixteen, the store's bound); `write` of a version never emits the
/// prefix, and a version line that itself holds the prefix is carried inert inside that version; a bad quote and a name seen
/// again after another version are `Syntax` at their line; a drop-frame document keeps a 25 fps version's own timecodes.
/// Written, not run.
#[test]
fn striasnapshotedl_write_parse_kept() {
    use timeline_core::edl::SNAPSHOT_LINE;
    let main = cut();
    let mut v = main.clone();
    v.tracks[0].clips.pop();
    v.validate().unwrap();
    assert_eq!(edl::write_kept(&main, "CUT ONE", &[]).unwrap(), CUT, "nothing kept: write's bytes");
    let kept: Vec<(String, Timeline)> = (0..16).map(|i| (format!("v {i}"), if i % 2 == 0 { v.clone() } else { main.clone() })).collect();
    let text = edl::write_kept(&main, "CUT ONE", &kept).unwrap();
    assert!(text.starts_with(CUT), "the document's own text first");
    assert!(text[CUT.len()..].lines().all(|l| l.starts_with("* UNA SNAPSHOT \"v ")), "{text}");
    assert_eq!(edl::parse(&text, 25).unwrap(), main, "parse skips the kept lines");
    assert_eq!(edl::parse_kept(&text, 25).unwrap(), kept, "sixteen back, in order");
    assert!(edl::parse_kept(CUT, 25).unwrap().is_empty(), "a plain document keeps none");
    for (_, t) in &kept {
        assert!(!edl::write(t, "snapshot").unwrap().lines().any(|l| l.trim().starts_with(SNAPSHOT_LINE)), "write never emits the prefix");
    }
    let one = edl::write_kept(&main, "T", &[("a".to_string(), v.clone())]).unwrap();
    let nested = format!("{one}* UNA SNAPSHOT \"a\" * UNA SNAPSHOT \"b\" * UNA FPS 30\n");
    assert_eq!(edl::parse_kept(&nested, 25).unwrap(), vec![("a".to_string(), v.clone())], "a nested line is inert inside its version");
    let quote = format!("{one}* UNA SNAPSHOT \"x 001\n");
    assert_eq!(edl::parse_kept(&quote, 25), Err(EdlError::Syntax { line: quote.lines().count() }));
    let bare = format!("{one}* UNA SNAPSHOT \"a\"\n");
    assert_eq!(edl::parse_kept(&bare, 25), Err(EdlError::Syntax { line: bare.lines().count() }), "no text after the name");
    let two = edl::write_kept(&main, "T", &[("a".to_string(), v.clone()), ("b".to_string(), v.clone())]).unwrap();
    let again = format!("{two}* UNA SNAPSHOT \"a\" * UNA FPS 25\n");
    assert_eq!(edl::parse_kept(&again, 25), Err(EdlError::Syntax { line: again.lines().count() }), "a name seen again");
    let mut long = Timeline::new(25);
    long.add_source("L", 1500);
    let lt = edl::write_kept(&v, "D", &[("long".to_string(), long.clone())]).unwrap(); // `v`: every event inside the first second, so its frames read the same at 30 as at 25 (`main`'s event 005 at 00:00:01:08 does not)
    assert!(lt.contains("* UNA SNAPSHOT \"long\" * UNA SOURCE L 00:01:00:00\n"), "{lt}");
    let dropped = lt.replacen("FCM: NON-DROP FRAME\n* UNA FPS 25\n", "FCM: DROP FRAME\n* UNA FPS 30\n", 1);
    assert!(edl::parse(&dropped, 25).is_ok(), "relabel leaves a version's 00:01:00:00 (a skipped drop label) alone");
    assert_eq!(edl::parse_kept(&dropped, 25).unwrap()[0].1.sources[0].duration, 1500);
    println!("striasnapshotedl: empty -> write's bytes; 16 versions round-trip; nested inert; bad quote / bare / repeat -> Syntax; drop-frame document opens");
}
// ---- STRIAFITHOSTREEL (LEDGER SR9926): the box a reel's frame is placed in (named tail block) ----

#[test]
fn striafithostreel_reel_box_is_the_project() {
    assert_eq!(timeline_core::reel_box((64, 48), (64, 48)), (64, 48), "a reel of the project's size: its own box");
    assert_eq!(timeline_core::reel_box((32, 24), (64, 48)), (64, 48), "a reel of another size: the project's box");
    assert_eq!(timeline_core::reel_box((32, 24), (0, 0)), (32, 24), "an unsized project: the reel's own box");
    println!("striafithostreel: reel_box 32x24 on 64x48 -> 64x48, on 0x0 -> 32x24");
}
// ---- STRIATRACKLOCKEMPTY (LEDGER SR9946): an empty trailing track keeps its lock, mute, solo and gain across save and reopen (named tail block) ----

/// An empty trailing A2 locked writes `* UNA TRACKS 2 2` then `* UNA LOCK A2` last in the header, reads back equal and
/// rewrites byte-identical; the same timeline unlocked writes the TRACKS line and no lock line.
#[test]
fn striatracklockempty_trailing_lock_round_trips() {
    let mut tl = cut();
    let a2 = tl.add_track(Kind::Audio);
    let unlocked = edl::write(&tl, "CUT ONE").unwrap();
    assert!(unlocked.contains("* UNA TRACKS 2 2\n\n001") && !unlocked.contains("UNA LOCK"), "{unlocked}");
    let locked = tl.set_track_lock(a2, true).unwrap();
    let text = edl::write(&locked, "CUT ONE").unwrap();
    assert!(text.contains("* UNA TRACKS 2 2\n* UNA LOCK A2\n\n001"), "{text}");
    assert_eq!(unlocked.replace("\n\n001", "\n* UNA LOCK A2\n\n001"), text, "only the one line differs");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back, locked);
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    println!("striatracklockempty: empty A2 locked -> * UNA TRACKS 2 2 + * UNA LOCK A2, round trip");
}

/// An empty trailing A2 muted, soloed and at -6 dB writes its MUTE, SOLO and TGAIN lines after `* UNA TRACKS` (with the
/// lock line when locked) and reads back equal, byte-identical on rewrite.
#[test]
fn striatracklockempty_trailing_flags_round_trip() {
    let mut tl = cut();
    let a2 = tl.add_track(Kind::Audio);
    let f = tl.set_track_flags(a2, true, true).unwrap().set_track_gain(a2, -600).unwrap().set_track_lock(a2, true).unwrap();
    let text = edl::write(&f, "CUT ONE").unwrap();
    assert!(text.contains("* UNA TRACKS 2 2\n* UNA LOCK A2\n* UNA MUTE A2\n* UNA SOLO A2\n* UNA TGAIN A2 -600\n\n001"), "{text}");
    let back = edl::parse(&text, 25).unwrap();
    assert_eq!(back, f);
    assert_eq!((back.tracks[a2].muted, back.tracks[a2].solo, back.tracks[a2].gain_cdb, back.tracks[a2].locked), (true, true, -600, true));
    assert_eq!(edl::write(&back, "CUT ONE").unwrap(), text);
    println!("striatracklockempty: empty A2 muted, soloed, -6 dB, locked -> four lines, round trip");
}

/// The words: `track+ audio` then `track-lock A2` are two undo steps; the written document reopens with A2 locked; undo of
/// the lock writes no lock line.
#[test]
fn striatracklockempty_word_saves() {
    use timeline_core::editor::EditorState;
    let mut st = EditorState::new(cut());
    assert_eq!(st.verb("track+ audio"), Some(Ok(())));
    assert_eq!(st.verb("track-lock A2"), Some(Ok(())));
    assert_eq!(st.undo_depth(), 2, "two steps");
    let text = edl::write(&st.timeline, "CUT ONE").unwrap();
    assert!(text.contains("* UNA LOCK A2\n"), "{text}");
    assert!(edl::parse(&text, 25).unwrap().tracks[3].locked, "the reopened A2 is locked");
    assert!(st.undo());
    let text = edl::write(&st.timeline, "CUT ONE").unwrap();
    assert!(text.contains("* UNA TRACKS 2 2\n") && !text.contains("UNA LOCK"), "{text}");
    println!("striatracklockempty: track+ audio, track-lock A2 -> saved and reopened locked; undo -> no lock line");
}

// ---- STRIATCNTSC24NEW (LEDGER SR10103): a 23.976 cadence takes 24000/1001 (named tail block) ----

/// STRIATCNTSC24NEW: 240 frames at 1001/24000 s (10.01 s) take 24000/1001; inside the 0.05 % band (+4 ms) too, outside it
/// (+6 ms) and exact 24.000 do not. Hand-worked: want = 240 * 1_001e9 = 2.4024e14; +4 ms: 4e6 * 24_000 * 2000 = 1.92e14 < want;
/// +6 ms: 2.88e14; exact 24: 1e7 * 24_000 * 2000 = 4.8e14.
#[test]
fn striatcntsc24new_media_tb() {
    let ntsc24 = timeline_core::Timebase { num: 1001, den: 24000 };
    assert_eq!(edl::ntsc_media_tb(10_010_000_000, 240), Some(ntsc24));
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 4_000_000, 240), Some(ntsc24), "within 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 6_000_000, 240), None, "outside 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_000_000_000, 240), None, "exact 24");
    println!("striatcntsc24new: 23.976 -> 1001/24000 (+4 ms too); +6 ms and exact 24 -> None");
}

// ---- STRIATCNTSC48NEW (LEDGER SR10153): 47.952 / 119.88 cadences take 48000/1001 / 120000/1001 (named tail block) ----

/// STRIATCNTSC48NEW: 480 frames at 1001/48000 s and 1200 frames at 1001/120000 s (both 10.01 s) take their NTSC bases;
/// inside the 0.05 % band (+4 ms) too, outside it (+6 ms) and exact 48.000 / 120.000 do not. Hand-worked: 48: want =
/// 480 * 1_001e9 = 4.8048e14; +4 ms: 4e6 * 48_000 * 2000 = 3.84e14 < want; +6 ms: 5.76e14; exact: 1e7 * 48_000 * 2000 =
/// 9.6e14. 120: want = 1.2012e15; +4 ms: 9.6e14 < want; +6 ms: 1.44e15; exact: 2.4e15.
#[test]
fn striatcntsc48new_media_tb() {
    let ntsc48 = timeline_core::Timebase { num: 1001, den: 48000 };
    let ntsc120 = timeline_core::Timebase { num: 1001, den: 120000 };
    assert_eq!(edl::ntsc_media_tb(10_010_000_000, 480), Some(ntsc48));
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 4_000_000, 480), Some(ntsc48), "within 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 6_000_000, 480), None, "outside 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_000_000_000, 480), None, "exact 48");
    assert_eq!(edl::ntsc_media_tb(10_010_000_000, 1200), Some(ntsc120));
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 4_000_000, 1200), Some(ntsc120), "within 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_010_000_000 + 6_000_000, 1200), None, "outside 0.05 %");
    assert_eq!(edl::ntsc_media_tb(10_000_000_000, 1200), None, "exact 120");
    println!("striatcntsc48new: 47.952 -> 1001/48000, 119.88 -> 1001/120000 (+4 ms too); +6 ms and exact 48 / 120 -> None");
}

/// STRIATCNTSC48NEW: a 120000/1001 timeline writes NON-DROP at its nominal 120 with `* UNA NTSC`; frames 100..119 print as
/// three digits (as an integer 1/120 timeline does) and read back equal. Hand-worked: 4000 = 33 * 120 + 40; 1319 = 10 * 120 + 119.
#[test]
fn striatcntsc48new_round_trips() {
    let mut tl = Timeline::new(120);
    tl.tb = timeline_core::Timebase { num: 1001, den: 120000 };
    let a = tl.add_source("A", 4000);
    let v = tl.add_track(Kind::Video);
    tl.tracks[v].clips.push(Clip::new(a, 0, 1319, 0));
    let text = edl::write(&tl, "N120").expect("a 119.88 timeline writes");
    assert!(text.contains("\nFCM: NON-DROP FRAME\n* UNA FPS 120\n* UNA NTSC\n"), "{text}");
    assert!(text.contains("* UNA SOURCE A 00:00:33:40\n"), "{text}");
    assert!(text.contains("00:00:00:00 00:00:10:119 00:00:00:00 00:00:10:119\n"), "{text}");
    assert_eq!(edl::parse(&text, 25), Ok(tl));
    println!("striatcntsc48new: 120000/1001 writes `* UNA FPS 120` + `* UNA NTSC`, 00:00:10:119, and reads back");
}
