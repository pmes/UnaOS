// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYLIFT (LEDGER SR1388): a study written on a plain body keeps naming its faces, AS WRITTEN, when the design
//! changes. The SR1371 cantilever (10 x 10 x 100 steel-s235, root fixed by `[extrude cap_start 0 0]`, a roller on its
//! x = 0 side by the SOURCE word `[swept extrude s1l4]`, 100 N down at the tip `[extrude cap_end 0 0]`, h 5 as in
//! SR1371's P4, quarter 4) is edited by the features below; every statement's text stays byte-identical, every word resolves through
//! brep_core's resolver (SR1386) or refuses by name at its own line, and each solve moves the way mechanics says:
//!
//! | edit | the words | asserted (each against the plain bar on the same words) |
//! |---|---|---|
//! | a square hole through the web (along y, x 3..7, z 48..52) | every word resolves as written | strain energy (= half the load's work) UP: removing material cannot stiffen the bar; the peak nodal von Mises within 5 mm of the hole at least the net-section bending stress M c / I_net = 5000 x 5 / (6 x 10^3 / 12) = 50 MPa, where the plain bar's is under 50 there |
//! | a boss joined flush on top (x 2..8, y 10..14, z 20..80) | the tip's and root's index words, now shared with the boss's caps, are the bar's own | energy DOWN: adding material cannot soften it |
//! | the hole patterned three times along z | every word resolves | energy at least the one hole's |
//! | a cut removing the tip (z 95..105) | `NoSuchFace` at the load's line ONLY (`SourceGone` for its source word); the root's word, now shared with the cutter's face, is the bar's root | the one failure |
//! | a groove across the root (x 4..6) | `AmbiguousFace` at the root's line only, two DISTINCT piece words with a hint each (area, the faces only it touches) | either word written in replays and solves; it holds through the web hole and refuses by name when the groove is removed |
//! | `[operand 0 ..]` minted on the holed bar, the hole then removed | resolves both ways, the text unchanged | the same face |
//!
//! Every word here is the plain bar's word or the operand word a person picks, and every row is brep_core's resolver
//! (SR1386) answering through the document. Go-reds, measured (evidence sr1388-gored-*.txt): the operand lift off,
//! all six tests fail (each edit is a boolean, and the x = 0 side's plain word is on no face strictly); the lineage
//! off, the boss, tip-cut and groove tests fail (the tip's or root's index word is also a tool's cap); the piece words
//! off, the groove test alone fails (no distinct words).

use doc_core::{Doc, Fault, Limits, Solved, StudyOut, read, replay, solve_study, write};
use brep_core::Vec3;

const LIM: Limits = Limits { elements: 50_000_000, bytes: 1 << 34 };
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// A rectangle sketch in the plane z = `z`.
fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The hole through the web: the 4 x 4 square x 3..7, z 48..52 on the plane y = 11 (its sketch y is world z), cut down
/// 12 through the bar. Square, not round: a round hole r 2 grades the general mesh to 27312 tetrahedra at h 5 (quarter
/// 4), whose dev-profile solve did not finish in 30 minutes. Every body here is meshed at h 5 (measured: the plain bar
/// 2697 tetrahedra solved in 10 s, the boss 3380 in 20 s; at h 10/3 a 4 mm boss meshed to 27102, whose solve did not
/// finish in 30 minutes). The net section is the round hole's (I_net = (10 - 4) 10^3 / 12).
const HOLE: &str = "sketch s2 o=[0 11 0] z=[0 -1 0] x=[1 0 0]\npoint s2a sketch=s2 x=3 y=48\npoint s2b sketch=s2 x=7 y=48\n\
                    point s2c sketch=s2 x=7 y=52\npoint s2d sketch=s2 x=3 y=52\nline s2l1 sketch=s2 a=s2a b=s2b\nline s2l2 sketch=s2 a=s2b b=s2c\n\
                    line s2l3 sketch=s2 a=s2c b=s2d\nline s2l4 sketch=s2 a=s2d b=s2a\n\
                    extrude hole sketch=s2 outer=s2l1 dir=[0 -1 0] length=12 as=cut into=bar\n";

fn boss() -> String {
    format!("{}extrude boss sketch=s3 outer=s3l1 dir=[0 0 1] length=60 as=join into=bar\n", rect("s3", 20.0, 2.0, 10.0, 8.0, 14.0))
}

fn tip_cut() -> String {
    format!("{}extrude trim sketch=s3 outer=s3l1 dir=[0 0 1] length=10 as=cut into=bar\n", rect("s3", 95.0, -1.0, -1.0, 11.0, 11.0))
}

fn groove() -> String {
    format!("{}extrude groove sketch=s4 outer=s4l1 dir=[0 0 1] length=3 as=cut into=bar\n", rect("s4", -1.0, 4.0, -1.0, 6.0, 11.0))
}

const PATTERN: &str = "pattern p1 of=hole kind=linear dir=[0 0 1] spacing=15 count=3\n";

const ROOT: &str = "[extrude cap_start 0 0]";
const SIDE: &str = "[swept extrude s1l4]";
const TIP: &str = "[extrude cap_end 0 0]";

/// The cantilever with `features` after the bar, and its study with the three face words.
fn doc(features: &str, root: &str, side: &str, tip: &str) -> String {
    format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\n{features}material m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=5 quarter=4\nsupport root study=t1 kind=fixed face={root}\nsupport side study=t1 kind=roller face={side}\n\
         load tip study=t1 face={tip} force=[0 -100 0]\n",
        rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0)
    )
}

fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    assert_eq!(write(&d), text, "the text is byte-identical");
    d
}

/// The study statements' lines exactly as in `text` (the words as written).
fn study_lines(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with("support ") || l.starts_with("load ")).collect()
}

fn study(text: &str) -> StudyOut {
    let d = canonical(text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>().join("\n"));
    assert_eq!(r.studies.len(), 1);
    r.studies[0].clone()
}

fn solved(s: &StudyOut) -> Solved {
    solve_study(s, LIM, brep_core::Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
}

/// The slot a statement's word resolves to, and whether every vertex of that face satisfies `at`.
fn lies(s: &StudyOut, word: &brep_core::Ref, at: impl Fn(Vec3) -> bool) -> bool {
    let b = &s.body;
    let f = b.resolve_face(word).unwrap();
    let l = &b.loops[b.faces[f as usize].outer as usize];
    l.coedges.iter().all(|&c| at(b.vertices[b.edges[b.coedges[c as usize].edge as usize].v[0] as usize].p))
}

/// The words resolve to the root (z = 0), the x = 0 side and the tip (z = 100).
fn the_three_faces(s: &StudyOut) {
    assert!(lies(s, s.supports[0].1.face().unwrap(), |p| p.z == 0.0), "root");
    assert!(lies(s, s.supports[1].1.face().unwrap(), |p| p.x == 0.0), "x = 0 side");
    assert!(lies(s, s.loads[0].1.face().unwrap(), |p| p.z == 100.0), "tip");
}

/// The strain energy, the tip's mean deflection (down positive) and the peak nodal von Mises with z in [45, 55].
fn measure(out: &Solved) -> (f64, f64, f64) {
    let m = out.mesh.mesh();
    let tip: Vec<usize> = (0..m.nodes.len()).filter(|&k| m.nodes[k].z == 100.0).collect();
    let w = -tip.iter().map(|&k| out.result.displacement[k].y).sum::<f64>() / tip.len() as f64;
    let peak = (0..m.nodes.len()).filter(|&k| (45.0..=55.0).contains(&m.nodes[k].z)).map(|k| out.result.nodal_von_mises[k]).fold(0.0, f64::max);
    (out.result.energy, w, peak)
}

/// The plain bar, the same words, meshed on the GENERAL road like every edited body (its `sweep` cleared: one mesher
/// on both sides of each comparison): (energy, tip, peak near z 50).
fn plain() -> (f64, f64, f64) {
    let mut s = study(&doc("", ROOT, SIDE, TIP));
    the_three_faces(&s);
    s.sweep = None;
    let r = measure(&solved(&s));
    println!("plain: energy {:.6} N mm, tip {:.6} mm, peak von Mises z 45..55 {:.4} MPa", r.0, r.1, r.2);
    r
}

/// The net-section bending stress at the hole: M c / I_net, M = 100 N x 50 mm, c 5, I_net = (10 - 4) 10^3 / 12.
const NET_SECTION: f64 = 100.0 * 50.0 * 5.0 / (6.0 * 1000.0 / 12.0);

#[test]
fn a_hole_through_the_web_keeps_every_word_and_raises_the_stress_past_the_net_section() {
    let base = plain();
    let text = doc(HOLE, ROOT, SIDE, TIP);
    assert_eq!(study_lines(&text), study_lines(&doc("", ROOT, SIDE, TIP)), "the study's statements as written");
    let s = study(&text);
    assert!(s.sweep.is_none(), "a cut body: the general road");
    the_three_faces(&s);
    let out = solved(&s);
    let (u, w, peak) = measure(&out);
    println!("square hole at z 48..52 ({}): energy {u:.6} N mm ({:+.4} %), tip {w:.6} mm, peak von Mises z 45..55 {peak:.4} MPa (net section {NET_SECTION} MPa, plain {:.4})", out.mesh, 100.0 * (u / base.0 - 1.0), base.2);
    assert!(u > base.0, "removing material cannot stiffen the bar");
    assert!(w > base.1, "the tip goes down further");
    assert!(peak >= NET_SECTION, "at least the net-section stress at the hole");
    assert!(base.2 < NET_SECTION, "the plain bar is under it there");
}

#[test]
fn a_joined_boss_keeps_every_word_and_stiffens_the_bar() {
    let base = plain();
    let s = study(&doc(&boss(), ROOT, SIDE, TIP));
    the_three_faces(&s);
    // The tip's and root's index words are also the boss's caps (z 80 and z 20): the bar's own lineage answers.
    let caps = |n: &str| s.body.faces.iter().filter(|f| f.name.to_word() == n).count();
    assert_eq!((caps("extrude cap_start 0 0"), caps("extrude cap_end 0 0")), (2, 2), "each index word is carried by two faces");
    let out = solved(&s);
    let (u, w, _) = measure(&out);
    println!("boss x 2..8 y 10..14 z 20..80 ({}): energy {u:.6} N mm ({:+.4} %), tip {w:.6} mm", out.mesh, 100.0 * (u / base.0 - 1.0));
    assert!(u < base.0, "adding material cannot soften the bar");
    assert!(w < base.1);
}

#[test]
fn a_patterned_hole_keeps_every_word_and_softens_more_than_one_hole() {
    let one = measure(&solved(&study(&doc(HOLE, ROOT, SIDE, TIP))));
    let s = study(&doc(&format!("{HOLE}{PATTERN}"), ROOT, SIDE, TIP));
    the_three_faces(&s);
    let out = solved(&s);
    let (u, w, _) = measure(&out);
    println!("three holes at z 50, 65, 80 ({}): energy {u:.6} N mm ({:+.4} % over one hole), tip {w:.6} mm", out.mesh, 100.0 * (u / one.0 - 1.0));
    assert!(u > one.0, "two more holes cannot stiffen it");
}

#[test]
fn a_cut_that_removes_the_loaded_face_refuses_at_that_line_only() {
    let mut shown = String::new();
    for tip in [TIP, "[operand 0 [extrude cap_end 0 0]]"] {
        let text = doc(&tip_cut(), ROOT, SIDE, tip);
        let d = canonical(&text);
        let r = replay(&d, d.tol);
        assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
        let f = &r.failures[0];
        assert_eq!(f.id, "tip", "the load's line only: the root's word (shared with the cutter's z = 95 face) is the bar's root");
        match &f.fault {
            Fault::NoSuchFace { name, .. } => assert_eq!(name, "extrude cap_end 0 0"),
            Fault::SourceGone { source, .. } => assert_eq!(source, "operand 0 [extrude cap_end 0 0]"),
            other => panic!("{other:?}"),
        }
        shown.push_str(&format!("{f}\n"));
    }
    print!("{shown}");
    assert_eq!(shown, PIN_TIP);
}

#[test]
fn a_groove_splitting_the_supported_face_offers_two_distinct_words_and_either_solves() {
    let text = doc(&groove(), ROOT, SIDE, TIP);
    let d = canonical(&text);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    let f = &r.failures[0];
    assert_eq!(f.id, "root");
    let Fault::AmbiguousFace { count: 2, choices, faces, .. } = &f.fault else { panic!("{:?}", f.fault) };
    assert_eq!(choices.len(), 2);
    let words: Vec<String> = choices.iter().map(|c| c.word.clone().expect("each piece has a word")).collect();
    assert_ne!(words[0], words[1], "two DISTINCT words");
    for c in choices {
        assert!((c.area - 40.0).abs() <= 1e-9, "each piece is 4 x 10: {}", c.area);
        assert_eq!(c.touches.len(), 2, "the side it is on and its groove wall: {:?}", c.touches);
        assert!(faces.contains(c.word.as_ref().unwrap()), "offered among the body's words too");
    }
    let card = f.to_string();
    println!("{card}");
    assert_eq!(card, PIN_GROOVE);
    // Either word written in: the document replays and solves, the support on that piece (x < 4, or x > 6).
    for (k, w) in words.iter().enumerate() {
        let chosen = doc(&groove(), &format!("[{w}]"), SIDE, TIP);
        let s = study(&chosen);
        let left = lies(&s, s.supports[0].1.face().unwrap(), |p| p.z == 0.0 && p.x <= 4.0);
        let right = lies(&s, s.supports[0].1.face().unwrap(), |p| p.z == 0.0 && p.x >= 6.0);
        assert!(left ^ right, "piece {k}: one side of the groove");
        let out = solved(&s);
        println!("root on the piece at {} ({}): tip {:.6} mm", if left { "x 0..4" } else { "x 6..10" }, out.mesh, measure(&out).1);
        // The same word after an unrelated hole through the web: the same piece.
        let s2 = study(&doc(&format!("{}{HOLE}", groove()), &format!("[{w}]"), SIDE, TIP));
        let same = if left { |p: Vec3| p.z == 0.0 && p.x <= 4.0 } else { |p: Vec3| p.z == 0.0 && p.x >= 6.0 };
        assert!(lies(&s2, s2.supports[0].1.face().unwrap(), same), "piece {k} after the web hole: the same piece");
    }
    // The groove removed: the piece word refuses by name, the card names the root's own word.
    let gone = doc("", &format!("[{}]", words[0]), SIDE, TIP);
    let d = canonical(&gone);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1);
    let Fault::NoSuchFace { unsplit: Some(one), .. } = &r.failures[0].fault else { panic!("{:?}", r.failures[0].fault) };
    assert_eq!(one, "extrude cap_start 0 0", "the unsplit root's word");
    let card = r.failures[0].to_string();
    println!("{card}");
    assert_eq!(card, PIN_UNSPLIT);
}

#[test]
fn an_operand_word_resolves_with_its_boolean_and_after_it_is_removed() {
    let word = "[operand 0 [swept extrude s1l4]]";
    let with = doc(HOLE, ROOT, word, TIP);
    let without = doc("", ROOT, word, TIP);
    assert_eq!(study_lines(&with), study_lines(&without), "one statement text");
    for (what, text) in [("with the hole", &with), ("the hole removed", &without)] {
        let s = study(text);
        assert!(lies(&s, s.supports[1].1.face().unwrap(), |p| p.x == 0.0), "{what}: the x = 0 side");
    }
}

const PIN_TIP: &str = r#"line 26, tip: NoSuchFace: the face [extrude cap_end 0 0] is no face of the body; its faces are [operand 0 [extrude cap_start 0 0]], [operand 0 [swept extrude s1l1]], [operand 0 [swept extrude s1l2]], [operand 0 [swept extrude s1l3]], [operand 0 [swept extrude s1l4]], [operand 1 [extrude cap_start 0 0]]
line 26, tip: SourceGone: the word [operand 0 [extrude cap_end 0 0]] is on no face of the body (a later edit removed it, or its entity is gone)
"#;
const PIN_GROOVE: &str = r#"line 24, root: AmbiguousFace: the face [extrude cap_start 0 0] is 2 faces of the body; choose one: [piece [operand 0 [extrude cap_start 0 0]] [touch [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l3]] [operand 0 [swept extrude s1l4]] [operand 1 [swept extrude s4l4]]]] (40.0 mm^2, touches [operand 0 [swept extrude s1l4]], [operand 1 [swept extrude s4l4]]) or [piece [operand 0 [extrude cap_start 0 0]] [touch [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l2]] [operand 0 [swept extrude s1l3]] [operand 1 [swept extrude s4l2]]]] (40.0 mm^2, touches [operand 0 [swept extrude s1l2]], [operand 1 [swept extrude s4l2]]); the body's other faces are [operand 0 [extrude cap_end 0 0]], [operand 0 [swept extrude s1l1]], [operand 0 [swept extrude s1l2]], [operand 0 [swept extrude s1l3]], [operand 0 [swept extrude s1l4]], [operand 1 [extrude cap_end 0 0]], [operand 1 [swept extrude s4l2]], [operand 1 [swept extrude s4l4]]"#;
const PIN_UNSPLIT: &str = r#"line 14, root: NoSuchFace: the piece [piece [operand 0 [extrude cap_start 0 0]] [touch [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l3]] [operand 0 [swept extrude s1l4]] [operand 1 [swept extrude s4l4]]]] is not split off any more: its face is one face again, [extrude cap_start 0 0]; its faces are [extrude cap_start 0 0], [extrude cap_end 0 0], [swept extrude s1l1], [swept extrude s1l2], [swept extrude s1l3], [swept extrude s1l4]"#;
