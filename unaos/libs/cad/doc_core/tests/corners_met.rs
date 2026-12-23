// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CHAIN-MITRE (LEDGER SR1690) in the document: a block's top rounded all round, an L-shaped post's foot, two of its sides, each typed as a
//! person would; and a study of such a part.

use brep_core::{validate, volume};
use doc_core::{read, replay};
use std::f64::consts::{FRAC_PI_2, PI};

fn sketch(id: &str, z: f64, q: &[(f64, f64)]) -> String {
    let n = q.len();
    let mut t = format!("sketch {id} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n");
    for (i, p) in q.iter().enumerate() {
        t += &format!("point {id}p{i} sketch={id} x={} y={}\n", p.0, p.1);
    }
    for i in 0..n {
        t += &format!("line {id}l{i} sketch={id} a={id}p{i} b={id}p{}\n", (i + 1) % n);
    }
    t
}

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

fn made(t: &str) -> f64 {
    let d = read(t).unwrap_or_else(|e| panic!("{e}\n{t}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).unwrap();
    // Every face has a word of its own.
    for f in 0..b.faces.len() as u32 {
        assert!(doc_core::face_word(&d, &b.face_ref(f).unwrap()).is_some(), "face {f}");
    }
    volume(b).unwrap()
}

fn close(got: f64, want: f64) {
    assert!(((got - want) / want).abs() <= 1e-12, "{got} against {want}");
}

#[test]
fn a_top_and_a_foot() {
    let (s1, s2) = ((1.0 - PI / 4.0) * 4.0, (5.0 / 3.0 - FRAC_PI_2) * 8.0);
    let plate = [(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)];
    let block = format!("{HEAD}{}extrude b sketch=s outer=sl0 dir=[0 0 1] length=10\n", sketch("s", 0.0, &plate));
    let top: Vec<String> = (0..4).map(|i| format!("[edge [extrude cap_end 0 0] [swept extrude sl{i}]]")).collect();
    let round = format!("{block}fillet r on=b edges=[{}] r=2\n", top.join(" "));
    close(made(&round), 24000.0 - s1 * 200.0 + s2 * 4.0);
    let l = [(20.0, 10.0), (40.0, 10.0), (40.0, 18.0), (28.0, 18.0), (28.0, 28.0), (20.0, 28.0)];
    let post = format!("{block}{}extrude p sketch=t outer=tl0 dir=[0 0 1] length=10 as=join into=b\n", sketch("t", 10.0, &l));
    let foot = |which: &[usize]| which.iter().map(|i| format!("[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude tl{i}]]]")).collect::<Vec<_>>().join(" ");
    let v = 24000.0 + 10.0 * (20.0 * 8.0 + 8.0 * 10.0);
    close(made(&format!("{post}fillet r on=p edges=[{}] r=2\n", foot(&[0, 1, 2, 3, 4, 5]))), v + s1 * 76.0 + s2 * (5.0 * PI / 4.0 - 1.0));
    close(made(&format!("{post}fillet r on=p edges=[{}] r=2\n", foot(&[0, 1]))), v + s1 * 28.0 + s2 * PI / 4.0);
    // ELLIPSE-MESH (SR1712), old -> new: "two rounded edges meet in a corner there: ... not yet studied" -> studied (SR1693).
    let d = read(&format!("{round}material m of=b lib=steel-s235\nstudy t1 of=b h=5 quarter=2\nsupport a study=t1 kind=fixed face=[extrude cap_start 0 0]\nload w study=t1 gravity=[0 0 -9810]\n")).unwrap();
    let r = replay(&d, d.tol);
    let s = doc_core::solve_study(&r.studies[0], doc_core::Limits::new(50_000, 1 << 30), d.tol).unwrap_or_else(|e| panic!("{e}"));
    let volmesh_core::BodyMesh::General(g) = &s.mesh else { panic!("the general road") };
    println!("{} T10, {} rounds, least {:.2}, peak {:.5} MPa", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, s.result.worst.von_mises);
    assert!(g.stats.rounds == 1 && g.mesh.folded().is_none() && g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG);
}
