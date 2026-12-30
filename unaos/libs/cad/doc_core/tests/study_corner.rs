// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CORNER-BOLT (SR1914): a block in a square corner, pressed to the floor by a tightened bolt whose head slides freely on it and to the wall by a
//! push, and pulled along the edge: friction holds it with mu times what presses either face, and no more.

use doc_core::{Limits, Solved, StudyFault, read, replay, solve_study};

const MU: f64 = 0.2;

fn outline(s: &str, pts: &[(f64, f64)]) -> String {
    let n = pts.len();
    let mut t: String = pts.iter().enumerate().map(|(i, (x, y))| format!("point {s}p{i} sketch={s} x={x} y={y}\n")).collect();
    (0..n).for_each(|i| t.push_str(&format!("line {s}l{i} sketch={s} a={s}p{i} b={s}p{}\n", (i + 1) % n)));
    t
}

/// A bolt of radius 3 between two such corners, back to back: a foot and a bar 10 deep joined by it, each pressing by pads as wide as what they press.
/// Every part's face is just as large as the face it touches: the mesher shares whole faces. The block is
/// stepped back over the wall, for the faces of two contacts may not end on one line.
fn drawing(mesh: &str, study: &str) -> String {
    let deep = |s: &str| format!("sketch {s} o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n");
    let mut t = String::from("vug-doc version=1 lin=1e-6 ang=1e-9\n");
    t += &(deep("fs") + &outline("fs", &[(-17.0, -13.0), (17.0, -13.0), (17.0, -3.0), (7.0, -3.0), (7.0, -6.0), (-7.0, -6.0), (-7.0, -3.0), (-17.0, -3.0)]) + "extrude foot sketch=fs outer=fsl0 dir=[0 -1 0] length=10\n");
    t += "sketch cs o=[0 0 -9] z=[0 0 1] x=[1 0 0]\npoint co sketch=cs x=0 y=0\ncircle cc sketch=cs centre=co r=3\nextrude shank sketch=cs outer=cc dir=[0 0 1] length=27\n";
    t += &(deep("bs") + &outline("bs", &[(-13.0, 12.0), (-7.0, 12.0), (-7.0, 15.0), (7.0, 15.0), (7.0, 12.0), (13.0, 12.0), (13.0, 22.0), (-13.0, 22.0)]) + "extrude bar sketch=bs outer=bsl0 dir=[0 -1 0] length=10\n");
    t += "boolean half op=union a=foot b=shank\nboolean stud op=union a=half b=bar\n";
    for (n, s) in [("left", -1.0), ("right", 1.0)] {
        let turn = |mut p: Vec<(f64, f64)>| {
            p.iter_mut().for_each(|q| q.0 *= s);
            if s < 0.0 {
                p.reverse();
            }
            p
        };
        let (b, a) = (format!("b{n}s"), format!("a{n}s"));
        t += &(deep(&b) + &outline(&b, &turn(vec![(7.0, 0.0), (14.0, 0.0), (14.0, 10.0), (13.0, 10.0), (13.0, 12.0), (7.0, 12.0)])) + &format!("extrude block{n} sketch={b} outer={b}l0 dir=[0 -1 0] length=10\n"));
        t += &(deep(&a) + &outline(&a, &turn(vec![(7.0, -3.0), (17.0, -3.0), (17.0, 10.0), (14.0, 10.0), (14.0, 0.0), (7.0, 0.0)])) + &format!("extrude angle{n} sketch={a} outer={a}l0 dir=[0 -1 0] length=10\n"));
    }
    for (i, b) in ["stud", "blockleft", "angleleft", "blockright", "angleright"].iter().enumerate() {
        t += &format!("material m{i} of={b} lib=steel-s235\n");
    }
    t + &format!("study t1 of=[stud blockleft angleleft blockright angleright] {mesh}\n") + study
}

/// Tightened to 4000 N, 2000 a side; each block pushed to its wall by 1000 N and pulled along the edge by `pull`.
fn solved(mesh: &str, pull: f64) -> Result<Solved, StudyFault> {
    let mut t = String::from(
        "support a study=t1 kind=point at=[-17 5 -13] axes=[x y]\nsupport b study=t1 kind=point at=[17 5 -13] axes=[y]\n\
         support wl study=t1 kind=fixed face=[swept extrude aleftsl3] body=angleleft\nsupport wr study=t1 kind=fixed face=[swept extrude arightsl1] body=angleright\n\
         load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=4000 body=stud\n",
    );
    for (k, (n, s)) in [("left", -1.0), ("right", 1.0)].into_iter().enumerate() {
        t += &format!(
            "contact h{k} study=t1 of=[stud block{n}] kind=slide\ncontact f{k} study=t1 of=[stud angle{n}] kind=slide\ncontact c{k} study=t1 of=[block{n} angle{n}] mu={MU}\n\
             load push{k} study=t1 face=[swept extrude b{n}sl5] force=[{} 0 0] step=2 body=block{n}\nload pull{k} study=t1 face=[extrude cap_end 0 0] force=[0 {} 0] step=3 body=block{n}\n",
            1000.0 * s, -pull
        );
    }
    let d = read(&drawing(mesh, &t)).unwrap_or_else(|e| panic!("{e:?}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    solve_study(&r.studies[0], Limits::new(200_000, 4 << 30), d.tol)
}

fn corner(mesh: &str, last: &str) {
    let mut most = MU * 3000.0;
    for share in [0.5, 0.95] {
        let r = solved(&format!("{mesh}{last}"), share * most).unwrap_or_else(|e| panic!("{share}: {e}"));
        // What presses the two faces of each corner now, by the bolt's pull and the push, as the study has them.
        let press: Vec<f64> = r.contacts.iter().filter(|c| c.id.starts_with('c')).map(|c| c.answer.force).collect();
        let rub: Vec<_> = r.contacts.iter().filter(|c| c.id.starts_with('c')).map(|c| c.answer.rub.unwrap()).collect();
        let bolt = &r.joint.as_ref().unwrap().bolts[0].answer;
        println!("{mesh}{last}, {} DOF, {share}: the bolt {:.1?} N, each corner pressed with {press:.1?} N, friction {:.2?} of {:.2?}, on its edge {:.2?}; creeps {:?}", r.result.cost.dofs, bolt.forces, rub.iter().map(|x| x.used).collect::<Vec<_>>(), rub.iter().map(|x| x.most).collect::<Vec<_>>(), rub.iter().map(|x| x.edge).collect::<Vec<_>>(), r.joint.as_ref().unwrap().creeps);
        most = MU * (0.5 * bolt.forces[2] + 1000.0);
    }
    let held = solved(&format!("{mesh}{last}"), 0.99 * most);
    let gone = solved(&format!("{mesh}{last}"), 1.01 * most);
    println!("   goes at {most:.2} N by hand: 0.99 {:?}, 1.01 {:?}", held.as_ref().map(|r| r.joint.as_ref().unwrap().rounds).map_err(|e| e.to_string()), gone.as_ref().map(|_| ()).map_err(|e| e.to_string()));
    assert!(held.is_ok() && gone.is_err_and(|e| matches!(e, StudyFault::Fea { error: fea_core::FeaError::ContactSlips { .. }, .. })));
}

#[test]
#[ignore = "release"]
fn a_block_in_a_corner_under_a_bolt_whose_head_slides() {
    corner("h=12 quarter=3", "");
}

#[test]
#[ignore = "release"]
fn the_same_corner_on_a_finer_mesh() {
    corner("h=4 quarter=5", "");
}

#[test]
#[ignore = "release"]
fn the_same_corner_pulled_again_and_again() {
    corner("h=12 quarter=3", " cycle=zero-to-max");
}
