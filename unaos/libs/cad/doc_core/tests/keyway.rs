// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CURVED (LEDGER SR1559): the SR1520 shaft's keyways replay (they refused `partial cut across a curved face`): a
//! closed keyway and a run-out keyway against the prism-minus-segment formula; the shaft's cylinder stays ONE face, so
//! the word written before the cut still names it after; the keyed shaft meshes by the general road and studies, its
//! peak at the keyway's floor edge said as a sharp inside corner, never as a strength figure.

use doc_core::{Limits, Progress, Tol, read, replay, solve_study_watched};

const SHAFT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=60 y=0
point c sketch=s1 x=60 y=8
point d sketch=s1 x=30 y=8
point e sketch=s1 x=30 y=12
point f sketch=s1 x=0 y=12
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=e
line l5 sketch=s1 a=e b=f
line l6 sketch=s1 a=f b=a
revolve sh sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586
";

/// The keyway sketch at z 13 (above the shaft), x from x0 to x1, 4 wide, cut 3.5 deep (floor at z 9.5).
fn keyway(on: &str, x0: f64, x1: f64) -> String {
    format!(
        "sketch s2 o=[0 0 13] z=[0 0 1] x=[1 0 0]
point ka sketch=s2 x={x0} y=-2
point kb sketch=s2 x={x1} y=-2
point kc sketch=s2 x={x1} y=2
point kd sketch=s2 x={x0} y=2
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[0 0 -1] length=3.5 as=cut into={on}
"
    )
}

/// The removed volume of a keyway of length l: l (a sqrt(R^2 - a^2) + R^2 asin(a/R) - 2 a zb), a 2, R 12, zb 9.5.
fn removed(l: f64) -> f64 {
    let (a, r, zb) = (2.0f64, 12.0f64, 9.5f64);
    l * (a * (r * r - a * a).sqrt() + r * r * (a / r).asin() - 2.0 * a * zb)
}

fn shaft_volume() -> f64 {
    std::f64::consts::PI * (144.0 * 30.0 + 64.0 * 30.0)
}

#[test]
fn the_sr1520_keyways_replay_to_the_formula() {
    let tol = Tol::default();
    for (x0, x1, l) in [(5.0, 25.0, 20.0), (-1.0, 25.0, 25.0)] {
        let text = format!("{SHAFT}{}", keyway("sh", x0, x1));
        let r = replay(&read(&text).unwrap(), tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let b = &r.bodies.iter().find(|b| b.id == "sh").expect("the cut body").brep;
        let v = brep_core::properties(b, tol).unwrap().volume;
        let want = shaft_volume() - removed(l);
        assert!(((v - want) / want).abs() <= 1e-12, "keyway {x0}..{x1}: {v} vs {want}");
        // The shaft's r 12 face is ONE cut face whose word is the l5 revolve's, so a word written before the cut names
        // it after (a split face's word would refuse Ambiguous).
        let doc = read(&text).unwrap();
        let cut: Vec<u32> = (0..b.faces.len() as u32).filter(|&f| brep_core::trim::is_cut(b, f)).collect();
        assert_eq!(cut.len(), 1);
        let rf = b.face_ref(cut[0]).expect("one face, one word");
        let word = doc_core::face_word(&doc, &rf).expect("spelled");
        assert!(word.contains("[swept revolve l5]"), "{word}");
        assert_eq!(b.resolve_face(&rf).expect("the word resolves"), cut[0]);
    }
}

/// The filleted shaft (SR1520's chamfer and shoulder fillet), then the keyway; fixed at x 0, pulled down at x 60.
fn study_text(h: f64) -> String {
    format!(
        "{SHAFT}chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1
fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1
{}material m1 of=sh lib=steel-s235
study t1 of=sh h={h} quarter=2
support root study=t1 kind=fixed face=[swept revolve l6]
load tip study=t1 face=[swept revolve l2] force=[0 0 -500]
",
        keyway("sh", 5.0, 25.0)
    )
}

/// The radial-walled slot (a wedge drawn in x = 5, extruded 20 along the axis): walls through the axis at -+ 20 degrees,
/// floor plane at z 9; removed L (alpha R^2 - c^2 tan alpha) inside r 12.
fn wedge() -> String {
    let (al, c) = (20f64.to_radians(), 9.0f64);
    let t = c * al.tan();
    let (w3, h3) = (14.0 * al.sin(), 14.0 * al.cos());
    format!(
        "sketch s2 o=[5 0 0] z=[1 0 0] x=[0 1 0]
point ka sketch=s2 x={} y={c}
point kb sketch=s2 x={t} y={c}
point kc sketch=s2 x={w3} y={h3}
point kd sketch=s2 x={} y={h3}
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[1 0 0] length=20 as=cut into=sh
",
        -t, -w3
    )
}

/// The part-way flat: z >= 10 from x 5 to 25, no side walls.
const FLAT: &str = "sketch s2 o=[0 0 13] z=[0 0 1] x=[1 0 0]
point ka sketch=s2 x=5 y=-13
point kb sketch=s2 x=25 y=-13
point kc sketch=s2 x=25 y=13
point kd sketch=s2 x=5 y=13
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[0 0 -1] length=3 as=cut into=sh
";

fn with_cut(cut: &str) -> String {
    study_text(4.0).replace(&keyway("sh", 5.0, 25.0), cut)
}

fn fault(text: &str) -> String {
    let tol = Tol::default();
    let r = replay(&read(text).unwrap(), tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    match doc_core::solve_study(&r.studies[0], Limits::new(400_000, 1 << 30), tol) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("expected the mesher's refusal"),
    }
}

/// VOLMESH-SHARP-KEYWAY (owed): the keyed shaft is modelled and exported, and its study says why it is not studied.
#[test]
fn a_keyed_shaft_says_it_is_not_yet_studied() {
    let said = fault(&study_text(4.0));
    assert!(
        said.ends_with("; a keyway's wall meets the shaft at 80.41 degrees; the mesher takes convex edges of 90 degrees or more: this part can be modelled and exported but not yet studied"),
        "{said}"
    );
    let said = fault(&with_cut(FLAT));
    assert!(
        said.ends_with("; the cut into the shaft leaves a 33.56 degree corner; the mesher takes face corners of 60 degrees or more: this part can be modelled and exported but not yet studied"),
        "{said}"
    );
}

/// The uncut shaft's refusals keep their words (the sentence is added only at a cut face).
#[test]
fn an_uncut_body_keeps_its_refusal_words() {
    let text = study_text(4.0).replace(&keyway("sh", 5.0, 25.0), "").replace(" quarter=2", "");
    let said = fault(&text);
    assert!(said.contains("MeshTooCoarse") && !said.contains("not yet studied"), "{said}");
}

#[test]
fn the_radial_slot_replays_to_the_formula() {
    let tol = Tol::default();
    let r = replay(&read(&with_cut(&wedge())).unwrap(), tol);
    assert!(r.failures.is_empty());
    let b = &r.bodies.iter().find(|b| b.id == "sh").unwrap().brep;
    let (al, c) = (20f64.to_radians(), 9.0f64);
    let shaft = brep_core::properties(&replay(&read(&study_text(4.0).replace(&keyway("sh", 5.0, 25.0), "")).unwrap(), tol).bodies[0].brep, tol).unwrap().volume;
    let want = shaft - 20.0 * (al * 144.0 - c * c * al.tan());
    let v = brep_core::properties(b, tol).unwrap().volume;
    assert!(((v - want) / want).abs() <= 1e-12, "{v} vs {want}");
    assert_eq!((0..b.faces.len() as u32).filter(|&f| brep_core::trim::is_cut(b, f)).count(), 1);
}

/// The studied case: the radial slot meshes by the general road with its cut face and solves (release; figures in
/// docs/dev/evidence/wave36-seat/vugcut/).
#[test]
#[ignore]
fn the_radial_slot_studies() {
    solve(&with_cut(&wedge()), 4.0, Limits::new(400_000, 1 << 30));
}

fn solve(text: &str, h: f64, limits: Limits) {
    let tol = Tol::default();
    let r = replay(&read(text).unwrap(), tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let mut words: Vec<String> = Vec::new();
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        true
    };
    let t0 = std::time::Instant::now();
    let s = solve_study_watched(&r.studies[0], limits, tol, &mut w).unwrap_or_else(|e| panic!("h {h}: {e}"));
    if let Some(first) = words.iter().find(|x| x.starts_with("meshing: about ")) {
        println!("{first}");
    }
    println!(
        "h {h}: {} T10, {:.1} s; peak {:.3} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.3}",
        s.mesh.mesh().tets.len(),
        t0.elapsed().as_secs_f64(),
        s.peak.peak,
        s.peak.at.x,
        s.peak.at.y,
        s.peak.at.z,
        s.peak.patch_gap
    );
    for x in s.peak.sentences() {
        println!("  {x}");
    }
}
