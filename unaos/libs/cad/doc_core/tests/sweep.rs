// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SWEEP-PATH (LEDGER SR1629): the pipe elbow with its legs and flanges as a document, against Pappus; each wall's word typed
//! back and lasting when a leg is added in front; a bend driven by a parameter; a cable groove (a sweep that cuts); and each
//! path a sweep does not take, said at its line.

use brep_core::{Surface, properties};
use doc_core::{What, read, replay, replay_with, sweep::wall_word, write};
use std::f64::consts::PI;

/// A 34 x 3 pipe: 30 up, a bend of radius `bend` to +x, 30 on. The path is drawn in x z.
const ELBOW: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param bend value=50
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point c sketch=s1 x=0 y=0
circle od sketch=s1 centre=c r=17
circle id sketch=s1 centre=c r=14
sketch s2 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s2 x=0 y=0
point b sketch=s2 x=0 y=30
point m sketch=s2 x=(bend) y=30
point d sketch=s2 x=(bend) y=(30+bend)
point e sketch=s2 x=(bend+30) y=(30+bend)
line up sketch=s2 a=a b=b
arc turn sketch=s2 centre=m r=(bend) start=1.5707963267948966 end=3.141592653589793
line on sketch=s2 a=d b=e
sweep pipe sketch=s1 outer=od path=s2
";

fn vol(b: &brep_core::Brep) -> f64 {
    properties(b, doc_core::Tol::default()).unwrap().volume
}

fn body(t: &str) -> brep_core::Brep {
    let d = read(t).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(write(&d), t, "canonical");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let b = r.bodies[0].brep.clone();
    brep_core::validate(&b, d.tol).unwrap();
    b
}

const A: f64 = PI * (17.0 * 17.0 - 14.0 * 14.0);

#[test]
fn the_elbow_with_its_legs_is_pappus_and_a_parameter_bends_it() {
    let d = read(ELBOW).unwrap();
    for bend in [50.0, 25.0, 80.0] {
        let r = replay_with(&d, d.tol, &[("bend", bend)]).unwrap();
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let (got, want) = (vol(&r.bodies[0].brep), A * (60.0 + PI / 2.0 * bend));
        println!("bend {bend}: {got} want {want}");
        assert!((got / want - 1.0).abs() <= 1e-12);
    }
    assert_eq!(vol(&body(ELBOW)), vol(&replay(&d, d.tol).bodies[0].brep));
}

/// Flanges joined on both ends: discs 60 x 8 about the pipe, their bores the pipe's. The far flange's sketch may have its x any
/// way round: where the pipe's own x arrives (down) or not (SEAM-TURN, SR1652: refused before as a partial overlap).
#[test]
fn the_elbow_takes_its_flanges() {
    let flange = |s: &str, o: &str, z: &str, x: &str| {
        format!("sketch {s} o=[{o}] z=[{z}] x=[{x}]\npoint {s}c sketch={s} x=0 y=0\ncircle {s}o sketch={s} centre={s}c r=30\ncircle {s}i sketch={s} centre={s}c r=14\nextrude {s}f sketch={s} outer={s}o dir=[{z}] length=8 as=join into=pipe\n")
    };
    let far = |x: &str| format!("{ELBOW}{}{}", flange("s3", "0 0 0", "0 0 1", "1 0 0"), flange("s4", "80 0 80", "-1 0 0", x));
    let want = A * (60.0 + 25.0 * PI) + 2.0 * PI * (900.0 - 289.0) * 8.0;
    let mut faces = Vec::new();
    for x in ["0 0 -1", "0 1 0", "0 0.6 0.8"] {
        let b = body(&far(x));
        let got = vol(&b);
        println!("x {x}: {got} want {want}");
        assert!((got / want - 1.0).abs() <= 1e-12);
        faces.push(b.faces.len());
    }
    assert_eq!(faces, [faces[0]; 3], "the same solid, face for face");
}

/// The word of the outer wall of each run lands on that wall alone, and still does when a leg is put in front.
#[test]
fn a_wall_s_word_outlives_a_run_added_before_it() {
    let study = |t: &str, w: &str| format!("{t}material m1 of=pipe lib=steel-s235\nstudy t1 of=pipe h=5\nload w1 study=t1 face={w} force=[0 0 -10]\n");
    let longer = ELBOW
        .replace("point a sketch=s2 x=0 y=0\n", "point a sketch=s2 x=0 y=0\npoint a0 sketch=s2 x=0 y=-20\nline pre sketch=s2 a=a0 b=a\n")
        .replace("sketch s1 o=[0 0 0]", "sketch s1 o=[0 0 -20]");
    for t in [ELBOW, &longer] {
        for (run, torus) in [("up", false), ("turn", true), ("on", false)] {
            for (wall, r) in [("od", 17.0), ("id", 14.0)] {
                let w = wall_word(run, wall);
                assert_eq!(w, format!("[swept sweep {run}.{wall}]"));
                let d = read(&study(t, &w)).unwrap();
                assert!(write(&d).contains(&format!("face={w} ")));
                let rep = replay(&d, d.tol);
                assert!(rep.failures.is_empty(), "{}", rep.failures[0]);
                let s = &rep.studies[0];
                let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
                let k = s.body.resolve_face(face).unwrap();
                match s.body.faces[k as usize].surface {
                    Surface::Torus { major, minor, .. } => assert!(torus && (major, minor) == (50.0, r), "{w}"),
                    Surface::Cylinder { f, r: q } => assert!(!torus && q == r && (f.z.z.abs() > 0.5) == (run == "up"), "{w}"),
                    _ => panic!("{w}"),
                }
                assert_eq!(doc_core::face_word(&d, &s.body.face_ref(k).unwrap()), Some(w));
            }
        }
    }
    let cap = read(&study(ELBOW, "[sweep cap_end 0 0]")).unwrap();
    assert!(replay(&cap, cap.tol).failures.is_empty());
    let gone = read(&study(ELBOW, "[swept sweep nowhere.od]")).unwrap();
    assert!(replay(&gone, gone.tol).failures[0].to_string().contains("nowhere.od"));
}

/// SWEEP-MITRE (SR1651): the bend drawn as a straight line instead of an arc: two corners of 45 degrees, each wall's word as before,
/// and a flange on the end.
#[test]
fn a_path_with_corners_is_mitred() {
    let text = ELBOW.replace("arc turn sketch=s2 centre=m r=(bend) start=1.5707963267948966 end=3.141592653589793\n", "line turn sketch=s2 a=b b=d\n");
    let b = body(&text);
    let want = A * (60.0 + 50.0 * 2f64.sqrt());
    println!("{} want {want}", vol(&b));
    assert!((vol(&b) / want - 1.0).abs() <= 1e-12);
    let d = read(&text).unwrap();
    for (run, wall) in [("up", "od"), ("turn", "id"), ("on", "od")] {
        let w = wall_word(run, wall);
        let t = read(&format!("{text}material m1 of=pipe lib=steel-s235\nstudy t1 of=pipe h=5\nload w1 study=t1 face={w} force=[0 0 -10]\n")).unwrap();
        let r = replay(&t, t.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let fea_core::Load::Force { face, .. } = &r.studies[0].loads[0].1 else { panic!() };
        let k = r.studies[0].body.resolve_face(face).unwrap();
        assert_eq!(doc_core::face_word(&d, &b.face_ref(k).unwrap()), Some(w));
    }
    let flange = "sketch s4 o=[80 0 80] z=[-1 0 0] x=[0 0 -1]\npoint s4c sketch=s4 x=0 y=0\ncircle s4o sketch=s4 centre=s4c r=30\ncircle s4i sketch=s4 centre=s4c r=14\nextrude s4f sketch=s4 outer=s4o dir=[-1 0 0] length=8 as=join into=pipe\n";
    // The leg's round wall ends on the corner's plane, and a flange over such a wall is refused with what to do. Its last length drawn
    // as a line of its own is a whole wall, and takes the flange.
    let d = read(&format!("{text}{flange}")).unwrap();
    let e = replay(&d, d.tol).failures[0].to_string();
    assert!(e.contains("a cut cylinder face lies on another body's cylinder face"), "{e}");
    let text = text.replace("line on sketch=s2 a=d b=e\n", "point n sketch=s2 x=(bend+15) y=(30+bend)\nline on sketch=s2 a=d b=n\nline last sketch=s2 a=n b=e\n");
    let f = body(&format!("{text}{flange}"));
    assert!((vol(&f) / (want + PI * (900.0 - 289.0) * 8.0) - 1.0).abs() <= 1e-12);
}

/// The kept document: a mitred elbow of two 60 mm legs, bolted flanges on both ends, the far one's sketch turned as it came.
#[test]
fn the_mitred_elbow_with_its_flanges() {
    let b = body(include_str!("../../../../../docs/dev/evidence/wave36-seat/vugcone/parts/06-mitred-elbow.vug"));
    let want = A * 120.0 + 2.0 * PI * (1024.0 - 289.0) * 8.0 - 8.0 * PI * 3.3 * 3.3 * 8.0;
    println!("{} want {want}", vol(&b));
    assert!((vol(&b) / want - 1.0).abs() <= 1e-12);
}

/// A square groove with a round turn, cut into a plate: 4 wide, 3 deep, its path 20 + a quarter of radius 15 + 20.
#[test]
fn a_sweep_cuts_a_groove() {
    let text = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=60 y=0
point c sketch=s1 x=60 y=60
point d sketch=s1 x=0 y=60
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude plate sketch=s1 outer=l1 dir=[0 0 1] length=10
sketch s2 o=[20 10 0] z=[0 1 0] x=[1 0 0]
point p sketch=s2 x=-2 y=-7
point q sketch=s2 x=2 y=-7
point r sketch=s2 x=2 y=-10
point s sketch=s2 x=-2 y=-10
line g1 sketch=s2 a=p b=q
line g2 sketch=s2 a=q b=r
line g3 sketch=s2 a=r b=s
line g4 sketch=s2 a=s b=p
sketch s3 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point t sketch=s3 x=20 y=10
point u sketch=s3 x=20 y=20
point v sketch=s3 x=35 y=20
point w sketch=s3 x=35 y=35
point x sketch=s3 x=45 y=35
line h1 sketch=s3 a=t b=u
arc h2 sketch=s3 centre=v r=15 start=1.5707963267948966 end=3.141592653589793
line h3 sketch=s3 a=w b=x
sweep gr sketch=s2 outer=g1 path=s3 as=cut into=plate
";
    let (got, want) = (vol(&body(text)), 36_000.0 - 12.0 * (20.0 + PI / 2.0 * 15.0));
    println!("{got} want {want}");
    assert!((got / want - 1.0).abs() <= 1e-12);
}

#[test]
fn a_path_a_sweep_does_not_take_is_said_at_its_line() {
    let said = |t: &str| {
        let d = read(t).unwrap();
        let r = replay(&d, d.tol);
        println!("{}", r.failures[0]);
        r.failures[0].to_string()
    };
    assert_eq!(said(&ELBOW.replace("value=50", "value=16")), "line 16, pipe: Brep: a bend of radius 16 mm in the path is tighter than the profile, which reaches 17 mm toward its centre; make the bend's radius more than that");
    // SWEEP-MITRE (SR1651): a corner is taken between two straight runs, not beside an arc.
    assert!(said(&ELBOW.replace("point d sketch=s2 x=(bend) y=(30+bend)", "point d sketch=s2 x=(bend) y=(30+bend)\npoint f sketch=s2 x=(bend+20) y=(60+bend)").replace("line on sketch=s2 a=d b=e", "line on sketch=s2 a=d b=f")).contains("the path has a corner"));
    assert!(said(&ELBOW.replace("point a sketch=s2 x=0 y=0", "point a sketch=s2 x=0 y=2")).contains("must start on the profile's plane"));
    assert!(said(&ELBOW.replace("line on sketch=s2 a=d b=e\n", "line on sketch=s2 a=d b=e\ncircle ring sketch=s2 centre=m r=5\n")).contains("the path has a circle in it"));
    let e = read(&ELBOW.replace("path=s2", "path=od")).unwrap_err();
    assert_eq!(e.what, What::WrongTarget("od".into()));
    assert_eq!(read(&ELBOW.replace(" path=s2", "")).unwrap_err().what, What::MissingKey("path"));
}
