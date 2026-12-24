// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUG-HOLE-FEATURE (LEDGER SR1560): the `hole` statement. Volumes against closed forms (PIN 1e-12 relative): a bore
//! pi r^2 L, a counterbore + pi (R^2 - r^2) h, a countersink frustum pi hc (R^2 + R r + r^2) / 3 with hc = (R - r) /
//! tan(deg / 2). Every word a hole gives its faces typed back as a load lands on exactly that face, and again after a later
//! boolean and after a pattern of the hole. A hole that breaks out of its face, overlaps another or is deeper than its body
//! is built right or refused in a plain sentence. The studied case is tests/study_hole.rs.

use brep_core::{Surface, properties};
use doc_core::hole::{Head, Size, hole_words};
use doc_core::{Class, Doc, Stmt, What, diff, read, replay, replay_with, write};
use std::f64::consts::PI;

const PIN: f64 = 1e-12;
const TOP: &str = "[extrude cap_end 0 0]";

/// The plate 100 x 60 x 10 (z 0 to 10), body `plate`.
const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=100 y=0
point c sketch=s1 x=100 y=60
point d sketch=s1 x=0 y=60
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude plate sketch=s1 outer=l1 dir=[0 0 1] length=10
";
const V0: f64 = 60_000.0;

fn doc(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    assert_eq!(write(&d), text, "canonical");
    d
}

/// The volume of body `plate` after `tail`.
fn volume(tail: &str) -> f64 {
    let d = doc(&format!("{PLATE}{tail}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{tail}: {}", r.failures[0]);
    brep_core::validate(&r.bodies[0].brep, d.tol).unwrap();
    properties(&r.bodies[0].brep, d.tol).unwrap().volume
}

fn removes(what: &str, tail: &str, want: f64) {
    let got = V0 - volume(tail);
    let rel = ((got - want) / V0).abs();
    println!("{what}: removes {got} want {want} (of the body {rel:e})");
    assert!(rel <= PIN, "{what}: {got} vs {want}");
}

/// The one failure's sentence.
fn refused(tail: &str) -> String {
    let d = doc(&format!("{PLATE}{tail}"));
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{tail}: {:?}", r.failures);
    assert!(r.bodies.is_empty(), "a refused hole holds its body");
    let s = r.failures[0].to_string();
    println!("{s}");
    s
}

fn frustum(big: f64, r: f64, deg: f64) -> f64 {
    let hc = (big - r) / (deg.to_radians() / 2.0).tan();
    PI * hc * (big * big + big * r + r * r) / 3.0
}

fn sink_depth(big: f64, r: f64, deg: f64) -> f64 {
    (big - r) / (deg.to_radians() / 2.0).tan()
}

/// The part of a disc of radius r beyond a line at distance c from its centre.
fn segment(r: f64, c: f64) -> f64 {
    r * r * (c / r).acos() - c * (r * r - c * c).sqrt()
}

#[test]
fn each_kind_of_hole_removes_its_closed_form() {
    let r = 3.3;
    removes("through, d 6.6", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru\n"), PI * r * r * 10.0);
    removes("ISO 273 medium M6", &format!("hole h1 on=plate face={TOP} at=[30 20] std=M6 fit=medium depth=thru\n"), PI * r * r * 10.0);
    removes("blind 7 deep", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=7\n"), PI * r * r * 7.0);
    removes("counterbored 11 x 6.5", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru cbore=[11 6.5]\n"), PI * (r * r * 3.5 + 5.5 * 5.5 * 6.5));
    removes("blind counterbored", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=8 cbore=[11 3]\n"), PI * (r * r * 5.0 + 5.5 * 5.5 * 3.0));
    for deg in [90.0, 82.0, 120.0] {
        let want = frustum(6.0, r, deg) + PI * r * r * (10.0 - sink_depth(6.0, r, deg));
        removes(&format!("countersunk 12 at {deg}"), &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru csink=[12 {deg}]\n"), want);
    }
    // From the bottom and from a side: the hole runs into the body whichever way the face looks.
    removes("from the bottom", &format!("hole h1 on=plate face=[extrude cap_start 0 0] at=[30 20] d=6.6 depth=4\n"), PI * r * r * 4.0);
    removes("into the side x = 100", "hole h1 on=plate face=[swept extrude l2] at=[30 5] d=6.6 depth=thru\n", PI * r * r * 100.0);
}

/// `at` on a face parallel to the plate's sketch is the sketch's own x and y: on both caps, whichever way the plate was
/// extruded, and on a step cut into it.
#[test]
fn at_is_in_the_sketch_s_own_frame() {
    for (face, z) in [("[extrude cap_end 0 0]", 10.0), ("[extrude cap_start 0 0]", 0.0)] {
        let d = doc(&format!("{PLATE}hole h1 on=plate face={face} at=[30 20] d=6 depth=4\n"));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let b = &r.bodies[0].brep;
        let c = b.faces.iter().find_map(|f| if let Surface::Cylinder { f, .. } = &f.surface { Some(f.o) } else { None }).expect("the bore");
        assert!((c.x - 30.0).abs() < 1e-12 && (c.y - 20.0).abs() < 1e-12 && (c.z - z).abs() <= 10.0, "{face}: {c:?}");
        let down = format!("{PLATE}hole h1 on=plate face={face} at=[30 20] d=6 depth=4\n").replace("dir=[0 0 1]", "dir=[0 0 -1]");
        let r = replay(&doc(&down), d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let c = r.bodies[0].brep.faces.iter().find_map(|f| if let Surface::Cylinder { f, .. } = &f.surface { Some(f.o) } else { None }).expect("the bore");
        assert!((c.x - 30.0).abs() < 1e-12 && (c.y - 20.0).abs() < 1e-12, "{face} of the plate drawn downward: {c:?}");
    }
    let step = "sketch s2 o=[0 0 6] z=[0 0 1] x=[1 0 0]\npoint sa sketch=s2 x=50 y=-1\npoint sb sketch=s2 x=101 y=-1\npoint sc sketch=s2 x=101 y=61\npoint sd sketch=s2 x=50 y=61\n\
                line k1 sketch=s2 a=sa b=sb\nline k2 sketch=s2 a=sb b=sc\nline k3 sketch=s2 a=sc b=sd\nline k4 sketch=s2 a=sd b=sa\nextrude cut sketch=s2 outer=k1 dir=[0 0 1] length=5 as=cut into=plate\n";
    removes("a hole on the step", &format!("{step}hole h1 on=plate face=[operand 1 [extrude cap_start 0 0]] at=[80 20] d=6 depth=thru\n"), 50.0 * 60.0 * 4.0 + PI * 9.0 * 6.0);
}

/// What a word must land on: the face's surface as (kind, radius or depth z).
fn found(d: &Doc, word: &str) -> Result<String, String> {
    let text = format!("{}material m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5\nload w1 study=t1 face={word} force=[0 0 -10]\n", write(d));
    let d = read(&text).map_err(|e| e.to_string())?;
    assert!(write(&d).contains(&format!("face={word}")), "the word is written back as typed");
    let r = replay(&d, d.tol);
    if let Some(f) = r.failures.first() {
        return Err(f.to_string());
    }
    let s = &r.studies[0];
    let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
    let k = s.body.resolve_face(face).map_err(|e| format!("{e:?}"))?;
    let all = s.body.face_matches(face).unwrap();
    assert_eq!(all, vec![k], "{word} lands on exactly one face");
    let f = &s.body.faces[k as usize];
    Ok(match &f.surface {
        Surface::Plane { f: p } => format!("plane z {:.4}", p.o.z),
        Surface::Cylinder { f: p, r } => format!("cylinder r {r:.4} at {:.3} {:.3}", p.o.x, p.o.y),
        Surface::Cone { f: p, .. } => format!("cone at {:.3} {:.3}", p.o.x, p.o.y),
        _ => String::from("other"),
    })
}

/// Condition 2: each word typed back as a load lands on exactly its face; still after a later boolean; and after a pattern.
#[test]
fn every_hole_word_typed_back_lands_on_its_face() {
    let holes = format!(
        "hole h1 on=plate face={TOP} at=[20 20] d=6.6 depth=8 cbore=[11 3]\nhole h2 on=plate face={TOP} at=[60 20] d=6.6 depth=thru csink=[12 90]\n"
    );
    // A later boolean: a slot milled across the plate's corner.
    let slot = "sketch s2 o=[0 0 8] z=[0 0 1] x=[1 0 0]\npoint sa sketch=s2 x=90 y=-1\npoint sb sketch=s2 x=101 y=-1\npoint sc sketch=s2 x=101 y=61\npoint sd sketch=s2 x=90 y=61\n\
                line k1 sketch=s2 a=sa b=sb\nline k2 sketch=s2 a=sb b=sc\nline k3 sketch=s2 a=sc b=sd\nline k4 sketch=s2 a=sd b=sa\nextrude slot sketch=s2 outer=k1 dir=[0 0 1] length=5 as=cut into=plate\n";
    let patterns = "pattern p1 of=h1 kind=linear dir=[0 1 0] spacing=20 count=2\npattern p2 of=h2 kind=linear dir=[0 1 0] spacing=20 count=2\n";
    let want = [
        ("h1.bore", "cylinder r 3.3000 at 20.000 20.000"),
        ("h1.cbore", "cylinder r 5.5000 at 20.000 20.000"),
        ("h1.cbore-floor", "plane z 7.0000"),
        ("h1.bottom", "plane z 2.0000"),
        ("h2.bore", "cylinder r 3.3000 at 60.000 20.000"),
        ("h2.csink", "cone at 60.000 20.000"),
    ];
    for (what, tail) in [("as made", String::new()), ("after a later cut", slot.into()), ("after a pattern", patterns.into()), ("after both", format!("{slot}{patterns}"))] {
        let d = doc(&format!("{PLATE}{holes}{tail}"));
        for (w, face) in want {
            let word = format!("[operand 1 [swept revolve {w}]]");
            let got = found(&d, &word);
            println!("{what}: {word} -> {got:?}");
            assert_eq!(got.as_deref(), Ok(face), "{what}: {word}");
            if tail.contains("pattern") {
                let word = format!("[operand 1 [instance 1 [swept revolve {w}]]]");
                assert_eq!(found(&d, &word).as_deref(), Ok(face.replace("20.000 20.000", "20.000 40.000").replace("60.000 20.000", "60.000 40.000").as_str()), "{what}: {word}");
            }
        }
    }
    // A segment the hole has not, and a hole not made yet, are sources that are gone, named as typed.
    let d = doc(&format!("{PLATE}{holes}"));
    let gone = found(&d, "[operand 1 [swept revolve h2.bottom]]").unwrap_err();
    assert!(gone.contains("on no face of the body") && gone.contains("h2.bottom") && !gone.contains("SourceGone"), "{gone}");
}

/// A face a person picks spells back as the same word.
#[test]
fn a_picked_hole_face_mints_its_word() {
    let d = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[20 20] d=6.6 depth=8 cbore=[11 3]\n"));
    let b = &replay(&d, d.tol).bodies[0].brep;
    let mut words: Vec<String> = (0..b.faces.len() as u32).filter_map(|f| b.face_ref(f).ok()).filter_map(|r| doc_core::face_word(&d, &r)).filter(|w| w.contains("h1.")).collect();
    words.sort();
    assert_eq!(words, ["bore", "bottom", "cbore-floor", "cbore"].map(|s| format!("[operand 1 [swept revolve h1.{s}]]")));
}

/// Condition 4: breaking out, overlapping, deeper than the body.
#[test]
fn a_hole_that_breaks_out_overlaps_or_runs_deep_is_built_right_or_said() {
    let r = 3.3;
    removes("counterbore over the plate's edge", &format!("hole h1 on=plate face={TOP} at=[4 30] d=6.6 depth=thru cbore=[11 4]\n"), PI * r * r * 6.0 + (PI * 5.5 * 5.5 - segment(5.5, 4.0)) * 4.0);
    removes("bore over the plate's edge", &format!("hole h1 on=plate face={TOP} at=[2 30] d=6.6 depth=thru\n"), (PI * r * r - segment(r, 2.0)) * 10.0);
    removes("bore over the edge, blind", &format!("hole h1 on=plate face={TOP} at=[2 30] d=6.6 depth=6\n"), (PI * r * r - segment(r, 2.0)) * 6.0);
    let lens = 2.0 * segment(r, 2.5);
    let two = |a: &str, b: &str| format!("hole h1 on=plate face={TOP} at=[30 30] d=6.6 {a}\nhole h2 on=plate face={TOP} at=[35 30] d=6.6 {b}\n");
    removes("two through holes 5 apart", &two("depth=thru", "depth=thru"), (2.0 * PI * r * r - lens) * 10.0);
    removes("a blind hole into a through hole", &two("depth=thru", "depth=6"), PI * r * r * 16.0 - lens * 6.0);
    removes("deeper than the plate is through", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=25\n"), PI * r * r * 10.0);
    removes("exactly as deep is through", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=10\n"), PI * r * r * 10.0);
    removes("a wider hole on the same axis", &format!("hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru\nhole h2 on=plate face={TOP} at=[30 20] d=11 depth=4\n"), PI * (r * r * 6.0 + 5.5 * 5.5 * 4.0));
    // CUT-CONE (SR1627), old -> new: "the countersink runs over the edge of its face or into another hole ..." -> over an edge it is
    // built. CONE-CYL (SR1665), old -> new: into another hole, "... which is not built yet" -> built.
    let past = |q: f64| q.powi(3) / 3.0 * (4.0 / q).acos() - 8.0 / 3.0 * q * (q * q - 16.0).sqrt() + 64.0 / 3.0 * ((q + (q * q - 16.0).sqrt()) / 4.0).ln();
    removes("countersink over the plate's edge", &format!("hole h1 on=plate face={TOP} at=[4 30] d=6.6 depth=thru csink=[12 90]\n"), PI * 2.7 * (36.0 + 6.0 * r + r * r) / 3.0 + PI * r * r * 7.3 - past(6.0));
    // Into the hole beside it: the volume brep_core tests/cone_cyl.rs reckons, by the depth's two circles; here either order, and each hole's
    // faces still named by its own words.
    let sunk = "hole h2 on=plate face=[extrude cap_end 0 0] at=[36 30] d=6.6 depth=thru csink=[12 90]\n";
    let plain = "hole h1 on=plate face=[extrude cap_end 0 0] at=[30 30] d=6.6 depth=thru\n";
    let vol = |t: &str| {
        let d = doc(&format!("{PLATE}{t}"));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        brep_core::validate(&r.bodies[0].brep, d.tol).unwrap();
        let b = &r.bodies[0].brep;
        // h1's wall keeps its word. (h2 is cut through opposite its own seam: its faces are two pieces each between the same faces, as when
        // two plain holes overlap, and no word tells those apart.)
        assert!((0..b.faces.len() as u32).filter_map(|f| doc_core::face_word(&d, &b.face_ref(f).ok()?)).any(|w| w.contains("h1.bore")));
        brep_core::volume(b).unwrap()
    };
    let (a, b) = (vol(&(plain.to_string() + sunk)), vol(&(sunk.to_string() + plain)));
    assert!((a - b).abs() <= 1e-9, "{a} {b}");
    // What is still refused is said by what is wrong: the hole's wall through the countersink's axis, two angles.
    for (t, says) in [
        (plain.replace("[30 30] d=6.6", "[30 30] d=12") + sunk, "the wall of a round hole runs exactly through the point where a countersink's"),
        (sunk.replace("h2", "h1").replace("90]", "82]") + &sunk.replace("[36 30]", "[44 30]"), "two countersinks or tapers of different angles"),
    ] {
        let d = doc(&format!("{PLATE}{t}"));
        let f = replay(&d, d.tol).failures;
        assert!(f.len() == 1 && f[0].line == 13 && f[0].to_string().contains(says), "{f:?}");
    }
}

#[test]
fn what_cannot_be_a_hole_is_said_in_a_sentence() {
    let h = |rest: &str| format!("hole h1 on=plate face={TOP} at=[30 20] {rest}\n");
    for (tail, says) in [
        (h("d=0 depth=thru"), "the hole's diameter is 0 mm; it must be more than nothing"),
        (h("d=6 depth=-2"), "the hole's depth is -2 mm; it must be more than nothing (or depth=thru)"),
        (h("d=6 depth=thru cbore=[5 3]"), "the counterbore is 5 mm wide and the hole 6 mm; it must be wider than the hole"),
        (h("d=6 depth=4 cbore=[10 4]"), "the counterbore is 4 mm deep and the hole only 4 mm; make the hole deeper"),
        (h("d=6 depth=thru csink=[12 180]"), "the countersink's angle is 180 degrees; it must be between 0 and 180 (90 is usual)"),
        (h("d=6 depth=2 csink=[12 90]"), "the countersink is 3 mm deep and the hole only 2 mm; make the hole deeper"),
        (format!("hole h1 on=plate face={TOP} at=[300 20] d=6 depth=thru\n"), "the hole does not cut the face [extrude cap_end 0 0] it is on: it lies off it, or covers all of it; check at= and the diameter"),
        (h("d=200 depth=thru"), "the hole takes away the whole body"),
        (h("d=70 depth=thru"), "the hole cuts the body into 2 pieces, and a body is one piece; move it or make it smaller"),
        (format!("hole h1 on=plate face={TOP} at=[3 20] d=6 depth=thru\n"), "the hole only just touches another face of the body ("),
    ] {
        let s = refused(&tail);
        assert!(s.contains(&format!("h1: Hole: {says}")), "{tail}: {s}");
    }
    // SR1560's condition 5 said a round face takes no hole; since CUT-CROSS (SR1562) its outside does (tests/cross.rs), and
    // what is still refused says what to do.
    let rod = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p r=10\nextrude rod sketch=s1 outer=c1 dir=[0 0 1] length=40\nhole h1 on=rod face=[swept extrude c1] at=[20 0] d=5 depth=thru csink=[8 90]\n";
    let d = doc(rod);
    assert_eq!(
        replay(&d, d.tol).failures[0].to_string(),
        "line 6, h1: Hole: the face [swept extrude c1] is round, and a countersink in a round face is not built yet; use a counterbore, or a plain hole"
    );
}

#[test]
fn the_reader_says_what_a_hole_needs() {
    let at = |rest: &str| read(&format!("{PLATE}hole h1 on=plate face={TOP} at=[30 20] {rest}\n")).unwrap_err();
    assert_eq!(at("d=6 std=M6 fit=fine depth=thru").what, What::HoleKeys("a hole takes its diameter as d=<mm>, or as std=<M size> with fit=fine, medium or coarse: exactly one of the two"));
    assert_eq!(at("depth=thru").col, 1);
    assert_eq!(at("std=M7 fit=fine depth=thru").to_string(), format!("line 12, column {}: no size M7 in the table (ISO 273, M1.6 to M30); write the diameter as d=<mm>", 60));
    assert_eq!(at("std=M6 depth=thru").what, What::MissingKey("fit"));
    assert_eq!(at("std=M6 fit=tap-drill depth=thru").what, What::BadValue { key: "fit".into() });
    assert_eq!(at("d=6 depth=thru cbore=[10 3] csink=[12 90]").what, What::HoleKeys("a hole takes a counterbore or a countersink, not both"));
    assert_eq!(at("d=6").what, What::MissingKey("depth"));
    assert_eq!(read(&format!("{PLATE}hole h1 on=l1 face={TOP} at=[1 1] d=6 depth=thru\n")).unwrap_err().what, What::WrongTarget("l1".into()));
}

/// Condition 3: a table figure names the standard by number and says it is recalled; never "to standard".
#[test]
fn a_table_size_says_it_is_recalled() {
    let d = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[30 20] std=M6 fit=medium depth=thru cbore=[11 6.5]\n"));
    let Some(Stmt::Hole { hole, .. }) = d.stmts.last() else { panic!() };
    assert_eq!(hole.size, Size::Iso { thread: "M6", fit: Class::Medium });
    assert_eq!(hole.head, Head::Cbore { d: 11.0, h: 6.5 });
    let w = hole_words(hole);
    assert_eq!(w, "6.6 mm (ISO 273 medium, M6; recalled, not checked against the standard) through, counterbore 11 mm wide, 6.5 mm deep");
    assert!(!w.contains("to standard"));
}

/// A pattern of a hole cuts the same hole again, whichever way it turns; a param drives a hole; the diff names its fields.
#[test]
fn a_hole_is_patterned_driven_and_diffed() {
    let r = 3.3;
    let one = PI * (r * r * 3.5 + 5.5 * 5.5 * 6.5);
    removes("a row of four", &format!("hole h1 on=plate face={TOP} at=[20 30] d=6.6 depth=thru cbore=[11 6.5]\npattern p1 of=h1 kind=linear dir=[1 0 0] spacing=20 count=4\n"), 4.0 * one);
    removes("a quarter turn onto the plate's edge: half a hole", &format!("hole h1 on=plate face={TOP} at=[50 30] d=4 depth=thru\npattern p1 of=h1 kind=circular axis_o=[20 30 5] axis_d=[0 0 1] angle=1.5707963267948966 count=2\n"), PI * 4.0 * 15.0);
    // Old -> new (EQUAL-ROUNDS, SR1816): two bores of one width that cross were refused here; they share 16 r^3 / 3. The pattern
    // turns the drill that starts 30 mm from the axis, at the side: turned, it starts 80 mm along the plate and runs out at its end.
    removes("a bore and its quarter turn through it", "hole h1 on=plate face=[swept extrude l1] at=[50 5] d=4 depth=thru\npattern p1 of=h1 kind=circular axis_o=[50 30 5] axis_d=[0 0 1] angle=1.5707963267948966 count=2\n", PI * 4.0 * 140.0 - 128.0 / 3.0);
    // Two that pass half a millimetre beside each other (the bore along y, a third of a turn about a diagonal, runs along z) are the pattern's own refusal, at its line.
    let side = "hole h1 on=plate face=[swept extrude l1] at=[50 5] d=4 depth=thru\npattern p1 of=h1 kind=circular axis_o=[50 30 5.5] axis_d=[1 1 1] angle=2.0943951023931953 count=2\n";
    let d = doc(&format!("{PLATE}{side}"));
    assert_eq!(replay(&d, d.tol).failures[0].to_string(), "line 13, p1: Pattern: number 2: a round face and a round face cut into each other there along an edge that is not built; keep them apart, or change the size or the place of one");
    let text = format!("{PLATE}param dia value=6.6\nhole h1 on=plate face={TOP} at=[(20+10) 20] d=(dia) depth=thru cbore=[(dia+4.4) 6.5]\n");
    let d = doc(&text);
    let r2 = replay_with(&d, d.tol, &[("dia", 5.0)]).unwrap();
    let v = properties(&r2.bodies[0].brep, d.tol).unwrap().volume;
    let want = V0 - PI * (2.5 * 2.5 * 3.5 + 4.7 * 4.7 * 6.5);
    assert!(((v - want) / want).abs() <= PIN, "{v} vs {want}");
    let a = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=thru\n"));
    let b = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[30 20] std=M6 fit=fine depth=7\n"));
    assert_eq!(diff(&a, &b).text(), "~ hole h1 std: (none) -> M6\n~ hole h1 fit: (none) -> fine\n~ hole h1 depth: thru -> 7\n~ hole h1 d: 6.6 -> (none)\n");
}

/// HOLE-DRILL-POINT (LEDGER SR1603): `tip=` puts the drill's cone below the full width: pi r^3 / (3 tan(tip / 2)) more. The
/// cone has its own word, after a pattern too; without `tip=` nothing changes (every test above).
#[test]
fn a_drill_s_point() {
    let h = |rest: &str| format!("hole h1 on=plate face={TOP} at=[30 20] {rest}\n");
    let r = 3.3f64;
    let point = |t: f64| PI * r * r * r / (3.0 * (t.to_radians() / 2.0).tan());
    for t in [60.0, 118.0, 135.0, 170.0] {
        let deep = if t < 90.0 { 4.0 } else { 7.0 };
        removes(&format!("point {t}"), &h(&format!("d=6.6 depth={deep} tip={t}")), PI * r * r * deep + point(t));
    }
    removes("counterbored and pointed", &h("d=6.6 depth=7 tip=118 cbore=[11 3]"), PI * (r * r * 4.0 + 5.5 * 5.5 * 3.0) + point(118.0));
    // Two crossing no one: a pattern, and the word lands on the cone there and here.
    let d = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[20 20] d=6.6 depth=7 tip=118\npattern p1 of=h1 kind=linear dir=[0 1 0] spacing=20 count=2\n"));
    assert_eq!(found(&d, "[operand 1 [swept revolve h1.point]]").as_deref(), Ok("cone at 20.000 20.000"));
    assert_eq!(found(&d, "[operand 1 [instance 1 [swept revolve h1.point]]]").as_deref(), Ok("cone at 20.000 40.000"));
    let gone = found(&d, "[operand 1 [swept revolve h1.bottom]]").unwrap_err();
    assert!(gone.contains("h1.bottom"), "a pointed hole has no flat bottom: {gone}");
    // The mesh of it is closed.
    let rep = replay(&d, d.tol);
    for chord in [0.4, 0.1, 0.02] {
        let m = brep_core::tessellate(&rep.bodies[0].brep, chord, d.tol).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "watertight at {chord}");
    }
    for (rest, says) in [
        ("d=6.6 depth=7 tip=40", "the drill's point is 40 degrees; it must be between 60 and 170 (118 is usual, 135 for hard metal; leave tip= out for a flat bottom)"),
        ("d=6.6 depth=7 tip=180", "the drill's point is 180 degrees; it must be between 60 and 170 (118 is usual, 135 for hard metal; leave tip= out for a flat bottom)"),
    ] {
        let s = refused(&h(rest));
        assert!(s.ends_with(says), "{s}");
    }
    // CUT-CONE (SR1627), old -> new: a point coming out below was refused ("the drill's point comes out through a face of the body
    // ...") -> built: the drill's hole less what of its point is past the plate. Out through the side it is refused as before.
    let high = r / 59f64.to_radians().tan();
    removes("the point through the far face", &h("d=6.6 depth=9 tip=118"), PI * r * r * 9.0 + point(118.0) * (1.0 - ((high - 1.0) / high).powi(3)));
    let s = refused(&format!("hole h1 on=plate face={TOP} at=[2 20] d=6.6 depth=7 tip=118\n"));
    assert!(s.ends_with("the drill's point runs out through the side of the body or into another hole, which is not built yet; move the hole, drill through (depth=thru), or leave tip= out"), "{s}");
    let e = read(&format!("{PLATE}{}", h("d=6 depth=thru tip=118"))).unwrap_err();
    assert_eq!(e.what, What::HoleKeys("a drill's point is the end of a blind hole: give depth=<mm>, or leave tip= out"));
    let Some(Stmt::Hole { hole, .. }) = d.stmts.iter().find(|s| matches!(s, Stmt::Hole { .. })) else { panic!() };
    assert_eq!(hole_words(hole), "6.6 mm 7 mm deep and a 118 degree point below that");
}

/// CSINK-TIP (SR1625): countersinks in the 3 mm and the 1 mm sheet, by the document: the 6 mm, 90 degree screw head whose
/// cone's tip lies on the far face was refused as running over an edge it is nowhere near.
#[test]
fn a_countersink_in_a_thin_sheet() {
    for (thick, deg) in [(3.0, 90.0), (2.5, 90.0), (1.0, 90.0), (3.0, 82.0)] {
        let text = PLATE.replace("length=10", &format!("length={}", doc_core::f64_text(thick)));
        let d = doc(&format!("{text}hole h1 on=plate face={TOP} at=[30 20] d=3.4 depth=thru csink=[6 {}]\n", doc_core::f64_text(deg)));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let hc = sink_depth(3.0, 1.7, deg);
        let tan = (deg.to_radians() / 2.0).tan();
        let want = if thick > hc { frustum(3.0, 1.7, deg) + PI * 1.7 * 1.7 * (thick - hc) } else { frustum(3.0, 3.0 - thick * tan, deg) };
        let got = 6000.0 * thick - properties(&r.bodies[0].brep, d.tol).unwrap().volume;
        println!("{thick} mm sheet, {deg} degrees: removes {got} want {want}");
        assert!(((got - want) / (6000.0 * thick)).abs() <= PIN);
    }
}

/// What the mesher says of a drill's point (condition 5: measured, not fixed).
#[test]
fn a_drill_s_point_and_the_mesher() {
    let d = doc(&format!("{PLATE}hole h1 on=plate face={TOP} at=[30 20] d=6.6 depth=7 tip=118\nmaterial m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5\nsupport root study=t1 kind=fixed face=[swept extrude l4]\nload tip study=t1 face=[swept extrude l2] force=[1000 0 0]\n"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let said = match doc_core::solve_study(&r.studies[0], doc_core::Limits::new(100_000, 1 << 30), d.tol) {
        Err(e) => e.to_string(),
        Ok(_) => String::from("meshes and solves"),
    };
    println!("the mesher: {said}");
    assert!(said.contains("UnsupportedSurface") && said.contains("is a Cone"), "{said}");
}
