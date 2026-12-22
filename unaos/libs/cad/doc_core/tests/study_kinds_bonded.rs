// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BONDED-KINDS (LEDGER SR1706): a frequency and a buckling of bodies glued where they touch, by the document's words: a layered bar
//! against the transformed section; the bodies named, each with its mass; the drawn mesh the bodies side by side with every shape on
//! it; a `contact` refused at its own line, and why; the check on a coarser mesh by itself.

use brep_core::Tol;
use doc_core::{KindAnswer, KindSolved, Limits, StudyFault, StudyOut, What, check_kind, read, replay, solve_kind_watched, solve_study, write};
use material_core::Field;
use std::f64::consts::PI;

/// A bar 10 x 10 x `l` in three layers glued face to face, 2.5 | 5 | 2.5: `left` and `right` of 6061, `core` of steel; the study's
/// keys after h, then its supports and loads.
pub fn sandwich(l: f64, h: f64, study: &str, rest: &str) -> String {
    let mut t = String::from("vug-doc version=1 lin=1e-6 ang=1e-9\n");
    for (b, sk, x, w) in [("left", "a", 0.0, 2.5), ("core", "b", 2.5, 5.0), ("right", "c", 7.5, 2.5)] {
        t.push_str(&format!(
            "sketch {sk} o=[{x} 0 0] z=[0 0 1] x=[1 0 0]\npoint {sk}1 sketch={sk} x=0 y=0\npoint {sk}2 sketch={sk} x={w} y=0\npoint {sk}3 sketch={sk} x={w} y=10\n\
             point {sk}4 sketch={sk} x=0 y=10\nline {sk}l1 sketch={sk} a={sk}1 b={sk}2\nline {sk}l2 sketch={sk} a={sk}2 b={sk}3\nline {sk}l3 sketch={sk} a={sk}3 b={sk}4\n\
             line {sk}l4 sketch={sk} a={sk}4 b={sk}1\nextrude {b} sketch={sk} outer={sk}l1 dir=[0 0 1] length={l}\n"
        ));
    }
    t.push_str("material m1 of=left lib=al-6061-t6\nmaterial m2 of=core lib=steel-s235\nmaterial m3 of=right lib=al-6061-t6\n");
    t.push_str(&format!("study t1 of=[left core right] h={h}{study}\n"));
    for b in ["left", "core", "right"] {
        t.push_str(&format!("support foot-{b} study=t1 kind=fixed face=[extrude cap_start 0 0] body={b}\n"));
    }
    t + rest
}

/// 1 kN down in all, each layer its share of E A (68.9 and 210 GPa): 125, 750 and 125 N to the nearest 5.
pub const PRESSED: &str = "load top-left study=t1 face=[extrude cap_end 0 0] force=[0 0 -125] body=left\nload top-core study=t1 face=[extrude cap_end 0 0] force=[0 0 -750] body=core\nload top-right study=t1 face=[extrude cap_end 0 0] force=[0 0 -125] body=right\n";

const LIM: Limits = Limits::new(60_000, 1 << 30);

fn study_of(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}"));
    assert_eq!(write(&d), text, "the writer's own bytes");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

fn solved(text: &str, limits: Limits) -> KindSolved {
    let mut said = Vec::new();
    let k = solve_kind_watched(&study_of(text), limits, Tol::DEFAULT, &mut |p| {
        if said.last() != Some(&p.words) {
            said.push(p.words.clone());
        }
        true
    })
    .unwrap_or_else(|f| panic!("{f}"));
    assert!(said.iter().any(|w| w.starts_with("meshed: 3 bodies glued, ")), "{said:?}");
    println!("{} DOF, {} elements\n{:#?}", k.answer.dofs(), k.mesh.mesh().tets.len(), k.lines());
    k
}

/// (E I across the layers, E I along them, rho A).
fn section(s: &StudyOut) -> (f64, f64, f64) {
    let f = |m: &material_core::Material, f| m.field(f).unwrap().value();
    let (al, st) = (&s.material, &s.others[0].material);
    let (ea, es) = (f(al, Field::Young), f(st, Field::Young));
    let across = es * 10.0 * 125.0 / 12.0 + ea * 10.0 * (1000.0 - 125.0) / 12.0;
    (across, (es + ea) * 5.0 * 1000.0 / 12.0, 50.0 * (al.density().unwrap().value + st.density().unwrap().value))
}

/// The drawn mesh is the bodies side by side: no glued face, and a place two bodies share moves as one.
fn drawn_as_one(k: &KindSolved) {
    let m = k.mesh.mesh();
    let shape = k.answer.shape(0);
    assert_eq!(shape.len(), m.nodes.len());
    assert!(m.boundary.iter().all(|t| ![2.5, 7.5].iter().any(|&x| t.nodes.iter().all(|&n| (m.nodes[n as usize].x - x).abs() < 1e-9))));
    let mut twice = 0;
    for (i, p) in m.nodes.iter().enumerate() {
        for j in i + 1..m.nodes.len() {
            if p.dist(m.nodes[j]) < 1e-9 {
                twice += 1;
                assert_eq!(shape[i], shape[j]);
            }
        }
    }
    assert!(twice > 20, "{twice} places on the bonds");
}

#[test]
fn a_layered_bar_rings_by_its_transformed_section_and_names_its_bodies() {
    let text = sandwich(100.0, 5.0, " kind=modal modes=2", "");
    let k = solved(&text, LIM);
    let KindAnswer::Modal(m) = &k.answer else { panic!("modal") };
    let (across, along, ra) = section(&study_of(&text));
    for (x, ei) in m.modes.iter().zip([across, along]) {
        let want = 1.875104069f64.powi(2) / (2.0 * PI * 1e4) * (ei / ra).sqrt();
        println!("{:.2} Hz against {want:.2}: {:+.2} %", x.hz, 100.0 * (x.hz / want - 1.0));
        // Ten times as long as thick: shear and rotary inertia lower it by about 1 % (Timoshenko).
        assert!((x.hz / want - 1.0).abs() < 0.02);
    }
    drawn_as_one(&k);
    let lines = k.lines();
    let mass = lines.iter().find(|l| l.starts_with("the masses: ")).expect("the masses");
    // 2.5 x 10 x 100 mm of 2700 kg/m3, 5 x 10 x 100 of 7850.
    assert!(mass.contains("left 6.750 g (al-6061-t6") && mass.contains("core 39.25 g (steel-s235") && mass.contains("right 6.750 g"), "{mass}");
    assert!(lines.contains(&fea_core::bonded::GLUED.to_string()));
    // The coarser mesh is past what is checked by itself, thin as the layers are, and is said so. Asked for, it is made, and the
    // layers make it the same mesh again: figures that agree to every digit are no check, and it is not called one.
    let why = k.check.why.as_deref().unwrap();
    assert!(why.ends_with("degrees of freedom checked by itself (k checks it)"), "{why}");
    let c = check_kind(&study_of(&text), &k, LIM, Tol::DEFAULT, false, &mut |_| true);
    let why = c.why.as_deref().unwrap();
    println!("{why}");
    assert!(c.coarse.is_none() && why.contains("its elements 1.00 times as large (1.3 at least wanted)"), "{why}");
}

#[test]
fn a_layered_column_buckles_by_its_transformed_section_and_names_the_body_that_yields() {
    let text = sandwich(100.0, 5.0, " kind=buckling", PRESSED);
    let k = solved(&text, Limits { check_dofs: 0, ..LIM });
    let KindAnswer::Buckling(b) = &k.answer else { panic!("buckling") };
    let want = PI * PI * section(&study_of(&text)).0 / 4e4 / 1000.0;
    println!("{:.3} against Euler {want:.3}: {:+.2} %", b.modes[0].factor, 100.0 * (b.modes[0].factor / want - 1.0));
    assert!((b.modes[0].factor / want - 1.0).abs() < 0.02);
    drawn_as_one(&k);
    let lines = k.lines();
    let name = &k.bodies[b.yield_body.unwrap()][0];
    assert!(lines.iter().any(|l| l.starts_with(&format!("yields first, in {name}: ")) || l.contains(&format!("the first to yield is {name}, "))), "{lines:?}");
    assert!(lines.contains(&fea_core::bonded::GLUED.to_string()) && lines.last().unwrap().starts_with("linear, small displacement"));
}

#[test]
fn a_contact_is_refused_where_it_is_written_and_a_missing_density_names_its_material() {
    for (kind, word) in [(" kind=modal", "modal"), (" kind=buckling", "buckling")] {
        let text = sandwich(100.0, 5.0, kind, "contact fit study=t1 of=[left core]\n");
        let e = read(&text).unwrap_err();
        println!("{e}");
        assert!(matches!(&e.what, What::KindOfSeveral { study, kind, contact } if study == "t1" && kind == word && contact == "fit"));
        assert_eq!(e.line as usize, text.lines().count());
        assert!(e.to_string().contains("changes with the load, so there is no one stiffness") && e.to_string().contains("without the contact the two bodies are glued"));
        // The same document without it is taken, and a stress study takes it.
        read(&sandwich(100.0, 5.0, kind, "")).unwrap();
        read(&text.replace(kind, "")).unwrap();
    }
    let mut s = study_of(&sandwich(100.0, 5.0, " kind=modal", ""));
    let material_core::Model::Isotropic(m) = &mut s.others[0].material.model else { panic!("steel is isotropic") };
    m.density = None;
    let e = solve_kind_watched(&s, LIM, Tol::DEFAULT, &mut |_| true).unwrap_err();
    println!("{e}");
    assert!(e.to_string().contains("the material steel-s235 states no density"));
    // The stress road never answers a frequency.
    assert!(matches!(solve_study(&s, LIM, Tol::DEFAULT), Err(StudyFault::Several { .. })));
}
