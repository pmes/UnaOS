// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-BAND-FLANGE (LEDGER SR1655) in the document: a pipe with a mitred corner, a flange straight on each leg (no length of leg drawn as
//! its own line first, as docs/dev/evidence/wave36-seat/vugcone/parts/06-mitred-elbow.vug.txt had to), four bolt holes in each.

use brep_core::{validate, volume};
use doc_core::{read, replay};
use std::f64::consts::PI;

const DOC: &str = r#"vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1p1 sketch=s1 x=0 y=0
circle od sketch=s1 centre=s1p1 r=17
point s1p2 sketch=s1 x=0 y=0
circle id sketch=s1 centre=s1p2 r=14
sketch s2 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point s2p1 sketch=s2 x=0 y=0
point s2p2 sketch=s2 x=0 y=60
line up sketch=s2 a=s2p1 b=s2p2
point s2p4 sketch=s2 x=60 y=60
line last sketch=s2 a=s2p2 b=s2p4
sweep pipe sketch=s1 outer=od path=s2
sketch s3 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s3p1 sketch=s3 x=0 y=0
circle fo3 sketch=s3 centre=s3p1 r=32
point s3p2 sketch=s3 x=0 y=0
circle fi3 sketch=s3 centre=s3p2 r=14
extrude fl3 sketch=s3 outer=fo3 dir=[0 0 1] length=8 as=join into=pipe
sketch s4 o=[60 0 60] z=[-1 0 0] x=[0 1 0]
point s4p1 sketch=s4 x=0 y=0
circle fo4 sketch=s4 centre=s4p1 r=32
point s4p2 sketch=s4 x=0 y=0
circle fi4 sketch=s4 centre=s4p2 r=14
extrude fl4 sketch=s4 outer=fo4 dir=[-1 0 0] length=8 as=join into=pipe
sketch s5 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s5p1 sketch=s5 x=24.5 y=0
circle bh5 sketch=s5 centre=s5p1 r=3.3
extrude b5 sketch=s5 outer=bh5 dir=[0 0 1] length=8 as=cut into=pipe
pattern p5 of=b5 kind=circular axis_o=[0 0 0] axis_d=[0 0 1] angle=full count=4
sketch s6 o=[60 0 60] z=[-1 0 0] x=[0 0 -1]
point s6p1 sketch=s6 x=24.5 y=0
circle bh6 sketch=s6 centre=s6p1 r=3.3
extrude b6 sketch=s6 outer=bh6 dir=[-1 0 0] length=8 as=cut into=pipe
pattern p6 of=b6 kind=circular axis_o=[60 0 60] axis_d=[-1 0 0] angle=full count=4
"#;

#[test]
fn a_flange_straight_onto_each_mitred_leg() {
    let d = read(DOC).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).unwrap();
    // The pipe on its axis, 120 long; each flange outside it, less four holes.
    let want = PI * ((17.0f64.powi(2) - 14.0f64.powi(2)) * 120.0 + 2.0 * 8.0 * (32.0f64.powi(2) - 17.0f64.powi(2) - 4.0 * 3.3f64.powi(2)));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{got} against {want}");
    // Two bores and two walls; per flange its two flats, its rim and four holes.
    assert_eq!(b.faces.len(), 4 + 2 * (2 + 1 + 4));
    let words: Vec<String> = (0..b.faces.len() as u32).filter_map(|f| doc_core::face_word(&d, &b.face_ref(f).ok()?)).collect();
    assert_eq!(words.len(), b.faces.len(), "every face has a word: {words:?}");
    let edges = (0..b.edges.len() as u32).filter(|&e| b.edge_ref(e).is_ok()).count();
    assert_eq!(edges, b.edges.len(), "and every edge");
}

/// COLLAR-OVER-CUT (LEDGER SR1726): a collar slid over a pipe's side hole, typed: the pipe with its hole and the ring; and one whose rim runs
/// across the mouth.
#[test]
fn a_collar_over_a_side_hole_typed() {
    let pipe = "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p1 r=17\ncircle c2 sketch=s1 centre=p1 r=14\n\
                extrude pipe sketch=s1 outer=c1 dir=[0 0 1] length=60\nsketch s2 o=[0 0 22] z=[1 0 0] x=[0 1 0]\npoint p2 sketch=s2 x=0 y=0\ncircle c3 sketch=s2 centre=p2 r=3\n\
                extrude side sketch=s2 outer=c3 dir=[1 0 0] length=30 as=cut into=pipe\n";
    let vol = |t: &str| {
        let d = doc_core::read(t).unwrap();
        let r = doc_core::replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        brep_core::validate(&r.bodies[0].brep, d.tol).unwrap();
        brep_core::volume(&r.bodies[0].brep).unwrap()
    };
    let bare = vol(pipe);
    for (z, len) in [(15.0, 14.0), (20.0, 12.0)] {
        let t = format!("{pipe}sketch s3 o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint p3 sketch=s3 x=0 y=0\ncircle c4 sketch=s3 centre=p3 r=24\ncircle c5 sketch=s3 centre=p3 r=17\nextrude collar sketch=s3 outer=c4 dir=[0 0 1] length={len} as=join into=pipe\n");
        let want = bare + core::f64::consts::PI * (24.0 * 24.0 - 17.0 * 17.0) * len;
        assert!((vol(&t) - want).abs() <= 1e-12 * want, "{z}");
    }
}

/// SLANTED-MOUTH-RIM (LEDGER SR1727): a grease hole drilled at 30 degrees through a sleeve's wall, a collar over half its mouth, typed.
#[test]
fn a_collar_across_a_slanted_hole_typed() {
    let (s, c) = (0.5, 3f64.sqrt() * 0.5);
    let pipe = format!("vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p1 sketch=s1 x=0 y=0\ncircle c1 sketch=s1 centre=p1 r=17\ncircle c2 sketch=s1 centre=p1 r=14\n\
                extrude pipe sketch=s1 outer=c1 dir=[0 0 1] length=60\nsketch s2 o=[0 0 22] z=[{c} 0 {s}] x=[0 1 0]\npoint p2 sketch=s2 x=0 y=0\ncircle c3 sketch=s2 centre=p2 r=3\n\
                extrude side sketch=s2 outer=c3 dir=[{c} 0 {s}] length=30 as=cut into=pipe\n");
    let part = |t: &str| {
        let d = read(t).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        validate(&r.bodies[0].brep, d.tol).unwrap();
        volume(&r.bodies[0].brep).unwrap()
    };
    let bare = part(&pipe);
    let t = format!("{pipe}sketch s3 o=[0 0 20] z=[0 0 1] x=[1 0 0]\npoint p3 sketch=s3 x=0 y=0\ncircle c4 sketch=s3 centre=p3 r=24\ncircle c5 sketch=s3 centre=p3 r=17\nextrude collar sketch=s3 outer=c4 dir=[0 0 1] length=12 as=join into=pipe\n");
    let want = bare + PI * (24.0 * 24.0 - 17.0 * 17.0) * 12.0;
    assert!((part(&t) - want).abs() <= 1e-12 * want);
}
