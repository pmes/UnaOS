// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EXTRUDE-TAPER (LEDGER SR1628): `taper=<degrees>` on an extrude in the document: read, written and diffed; the handle and a
//! drafted boss and pocket against the polynomial; a leaning wall's word typed back; a taper that closes said with its depth.

use brep_core::{Surface, properties};
use doc_core::{diff, read, replay, replay_with, write};
use std::f64::consts::PI;

/// A 30 x 20 outline, corners r 6, about the origin.
const HANDLE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
param lean value=1.5
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=-9 y=-10
point p2 sketch=s1 x=9 y=-10
point p3 sketch=s1 x=15 y=-4
point p4 sketch=s1 x=15 y=4
point p5 sketch=s1 x=9 y=10
point p6 sketch=s1 x=-9 y=10
point p7 sketch=s1 x=-15 y=4
point p8 sketch=s1 x=-15 y=-4
point c1 sketch=s1 x=9 y=-4
point c2 sketch=s1 x=9 y=4
point c3 sketch=s1 x=-9 y=4
point c4 sketch=s1 x=-9 y=-4
line l1 sketch=s1 a=p1 b=p2
arc a1 sketch=s1 centre=c1 r=6 start=4.71238898038469 end=6.283185307179586
line l2 sketch=s1 a=p3 b=p4
arc a2 sketch=s1 centre=c2 r=6 start=0 end=1.5707963267948966
line l3 sketch=s1 a=p5 b=p6
arc a3 sketch=s1 centre=c3 r=6 start=1.5707963267948966 end=3.141592653589793
line l4 sketch=s1 a=p7 b=p8
arc a4 sketch=s1 centre=c4 r=6 start=3.141592653589793 end=4.71238898038469
extrude hd sketch=s1 outer=l1 dir=[0 0 1] length=100 taper=(lean)
";

fn body(t: &str) -> brep_core::Brep {
    let d = read(t).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(write(&d), t, "canonical");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    r.bodies[0].brep.clone()
}

/// h A - tan P h^2 / 2 + tan^2 pi h^3 / 3 of the rounded outline grown by `g` on every side.
fn poly(g: f64, h: f64, deg: f64) -> f64 {
    let (a0, p0) = (600.0 - (4.0 - PI) * 36.0, 52.0 + 12.0 * PI);
    let (a, p, t) = (a0 + p0 * g + PI * g * g, p0 + 2.0 * PI * g, deg.to_radians().tan());
    h * a - t * p * h * h / 2.0 + t * t * PI * h * h * h / 3.0
}

fn vol(b: &brep_core::Brep) -> f64 {
    properties(b, doc_core::Tol::default()).unwrap().volume
}

#[test]
fn a_tapered_handle_is_its_polynomial_and_a_parameter_drives_it() {
    let b = body(HANDLE);
    assert!((vol(&b) / poly(0.0, 100.0, 1.5) - 1.0).abs() <= 1e-12, "{} vs {}", vol(&b), poly(0.0, 100.0, 1.5));
    let d = read(HANDLE).unwrap();
    for lean in [-2.0, 0.0, 3.0] {
        let r = replay_with(&d, d.tol, &[("lean", lean)]).unwrap();
        assert!((vol(&r.bodies[0].brep) / poly(0.0, 100.0, lean) - 1.0).abs() <= 1e-12, "lean {lean}");
    }
    let straight = read(&HANDLE.replace(" taper=(lean)", "")).unwrap();
    let ch = diff(&straight, &d).text();
    println!("{ch}");
    assert!(ch.contains("taper"), "{ch}");
}

/// The word of each leaning wall is the word it has upright, and it lands on that wall alone.
#[test]
fn a_leaning_wall_s_word_typed_back_lands_on_it() {
    let study = |w: &str| format!("{HANDLE}material m1 of=hd lib=steel-s235\nstudy t1 of=hd h=5\nload w1 study=t1 face={w} force=[0 0 -10]\n");
    for (w, cone, at) in [("l1", false, [0.0, -10.0]), ("l2", false, [15.0, 0.0]), ("a1", true, [9.0, -4.0]), ("a3", true, [-9.0, 4.0])] {
        let d = read(&study(&format!("[swept extrude {w}]"))).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        let s = &r.studies[0];
        assert!(s.sweep.is_none(), "a leaning body is no plain sweep to the mesher");
        let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
        let k = s.body.resolve_face(face).unwrap();
        let f = &s.body.faces[k as usize];
        match f.surface {
            Surface::Cone { f: g, r0, .. } => assert!(cone && r0 == 6.0 && (g.o.x, g.o.y) == (at[0], at[1]), "{w}"),
            Surface::Plane { f: g } => {
                let n = g.z * if f.reversed { -1.0 } else { 1.0 };
                assert!(!cone && (n.z - 1.5f64.to_radians().sin()).abs() < 1e-12, "{w} leans in by 1.5 degrees: {n:?}");
                assert!((n.x * at[0] + n.y * at[1]) > 0.0, "{w}");
            }
            _ => panic!("{w}"),
        }
        assert_eq!(doc_core::face_word(&d, &s.body.face_ref(k).unwrap()).as_deref(), Some(&*format!("[swept extrude {w}]")));
    }
}

/// A moulded box: drafted outside, and a drafted pocket cut from its bottom that narrows as it goes up.
#[test]
fn a_drafted_pocket_in_a_drafted_block() {
    let inner = HANDLE.split_once("sketch s1").unwrap().1;
    let mut sk = format!("sketch s1{inner}");
    for (a, b) in [("s1", "s2"), ("p", "q"), ("c1", "d1"), ("c2", "d2"), ("c3", "d3"), ("c4", "d4"), ("l1", "m1"), ("l2", "m2"), ("l3", "m3"), ("l4", "m4")] {
        sk = if a == "p" { (1..9).fold(sk, |t, i| t.replace(&format!("p{i}"), &format!("{b}{i}"))) } else { sk.replace(a, b) };
    }
    let sk = (1..5).fold(sk, |t, i| t.replace(&format!("arc a{i}"), &format!("arc b{i}")));
    // The pocket: the same outline 3 smaller all round (its corners r 3 about the same centres).
    let mut lines: Vec<String> = Vec::new();
    for l in sk.lines() {
        let l = if l.starts_with("point q") {
            l.replace("=-10", "=-7").replace("=10", "=7").replace("=-15", "=-12").replace("=15", "=12")
        } else {
            l.replace("r=6", "r=3").replace("extrude hd", "extrude pk").replace("length=100", "length=20").replace("taper=(lean)", "taper=2 as=cut into=hd")
        };
        lines.push(l);
    }
    let text = format!("{}{}\n", HANDLE.replace("length=100", "length=25"), lines.join("\n"));
    let b = body(&text);
    // The pocket's corners: r 3, so its outline is the 30 x 20 r 6 one shrunk by 3. Then 30 long: a window right through the
    // block, its leaning corners cut across by the block's top.
    let through = body(&text.replace("length=20", "length=30"));
    for (b, deep) in [(&b, 20.0), (&through, 25.0)] {
        let want = poly(0.0, 25.0, 1.5) - poly(-3.0, deep, 2.0);
        println!("{} vs {want}", vol(b));
        assert!((vol(b) / want - 1.0).abs() <= 1e-12, "{deep}");
        for chord in [0.4, 0.1, 0.02] {
            assert_eq!(brep_core::tessellate(b, chord, doc_core::Tol::default()).unwrap().mesh.boundary_loops().unwrap().len(), 0);
        }
    }
}

#[test]
fn a_taper_that_closes_or_cannot_be_is_said_at_its_line() {
    let said = |t: &str| {
        let d = read(t).unwrap();
        let r = replay(&d, d.tol);
        println!("{}", r.failures[0]);
        r.failures[0].to_string()
    };
    let steep = said(&HANDLE.replace("value=1.5", "value=5"));
    assert_eq!(steep, "line 24, hd: Brep: the taper closes 68.58 mm along, where a rounded wall shrinks to nothing; make the extrude shorter than that, or the taper less than 3.433 degrees");
    assert!(said(&HANDLE.replace("value=1.5", "value=90")).contains("less than 90 degrees"));
    assert!(said(&HANDLE.replace("dir=[0 0 1]", "dir=[0 0.1 1]")).contains("runs square to its sketch"));
    let e = read(&HANDLE.replace("extrude hd sketch=s1 outer=l1 dir=[0 0 1] length=100 taper", "revolve hd sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=1 taper")).unwrap_err();
    assert_eq!(e.what, doc_core::What::UnknownKey("taper".into()));
}
