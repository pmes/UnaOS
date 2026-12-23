// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-THERMAL (SR1518): a uniform temperature change as a load, against closed forms (steel-s235: E 210000 MPa,
//! nu 0.3, alpha its EN 1993 figure; the bar 10 x 10 x 100 along z, dT +100 K):
//! * THE FREE BAR, held 3-2-1 at three corners (statically determinate): no stress to rounding; the end grows
//!   alpha dT L along z and the side alpha dT w.
//! * THE BAR BETWEEN ROLLERS (both ends held along z, the 3-2-1 corners for the slides): sigma_zz = −E alpha dT,
//!   uniform, sigma_xx = sigma_yy = 0; each roller carries E alpha dT A (fea_core::reaction, SR1517).
//! * THE BOX ON ROLLERS ON ALL SIX FACES: hydrostatic −E alpha dT / (1 − 2 nu).
//! * A TRANSVERSELY ISOTROPIC bar with its own two expansions (across 5e-5, along 1e-4 /K): the end grows alpha_z dT L,
//!   the side alpha_xy dT w (never the one figure everywhere); without them it refuses MaterialField ExpansionXy.
//! * steel-s235 with its expansion figure removed refuses MaterialField Expansion by name; a frequency or buckling study with a
//!   temperature refuses TemperatureInKind.
//! * ONE stress road: no source line of fea_core forms a stress from a strain outside `element::stress_of`.

mod bench;
use bench::{T, extrude_sized, name_where, rect, s235, ti_fixture};
use fea_core::reaction::reactions;
use fea_core::{FeaError, Load, Study, Support, VolMesh, run, run_buckling_watched, run_modal_watched};
use geom_core::Vec3;
use material_core::{Basis, Field, Material, Model, Provenance, Sourced, Unit};

const DT: f64 = 100.0;

fn alpha() -> f64 {
    s235().field(Field::Expansion).unwrap().value()
}

fn bar() -> VolMesh {
    extrude_sized(&rect(10.0, 10.0), 100.0, 5.0, None)
}

fn corners() -> Vec<Support> {
    vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, true] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, true] },
        Support::Point { at: Vec3::new(0.0, 10.0, 0.0), axes: [false, false, true] },
    ]
}

fn at(m: &VolMesh, r: &fea_core::StudyResult, p: Vec3) -> Vec3 {
    let i = m.nodes.iter().position(|x| (*x - p).mag() < 1e-9).expect("a node there");
    r.displacement[i]
}

#[test]
fn the_free_bar_grows_and_holds_no_stress() {
    let (mat, m) = (s235(), bar());
    let mut s = Study::new(&m, &mat, T);
    s.supports = corners();
    s.loads = vec![Load::Temperature { delta: DT }];
    let r = run(&s).unwrap();
    let peak = r.nodal_von_mises.iter().cloned().fold(0.0, f64::max);
    let tip = at(&m, &r, Vec3::new(0.0, 0.0, 100.0));
    let side = at(&m, &r, Vec3::new(10.0, 0.0, 0.0));
    println!("alpha {:e}: peak {peak:e} MPa, tip {tip:?}, side {side:?}", alpha());
    assert!(peak < 1e-6, "free: no stress, {peak}");
    assert!((tip.z - alpha() * DT * 100.0).abs() < 1e-9, "{} against {}", tip.z, alpha() * DT * 100.0);
    assert!((side.x - alpha() * DT * 10.0).abs() < 1e-10, "{side:?}");
}

#[test]
fn the_bar_between_rollers_is_pressed_by_e_alpha_dt() {
    let (mat, m) = (s235(), bar());
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Roller { face: name_where(&m, |x| x.z == 0.0) }, Support::Roller { face: name_where(&m, |x| x.z == 100.0) }];
    s.supports.extend(corners().into_iter().map(|c| match c {
        Support::Point { at, axes } => Support::Point { at, axes: [axes[0], axes[1], false] },
        c => c,
    }));
    s.loads = vec![Load::Temperature { delta: DT }];
    let r = run(&s).unwrap();
    let want = -210000.0 * alpha() * DT;
    let worst = r.nodal_stress.iter().map(|x| (x[2] - want).abs().max(x[0].abs()).max(x[1].abs()).max(x[3].abs()).max(x[4].abs()).max(x[5].abs())).fold(0.0, f64::max);
    println!("sigma_zz {want} MPa: worst miss {worst:e}");
    assert!(worst < 1e-6 * want.abs(), "uniform {want}: {worst}");
    let x = reactions(&s, &r).unwrap();
    for i in 0..2 {
        let f = x.supports[i].force;
        println!("roller {i}: {f:?}");
        assert!((f.z.abs() - want.abs() * 100.0).abs() < 1e-6 * want.abs() * 100.0, "E alpha dT A: {f:?}");
    }
    assert!(x.supports[0].force.z > 0.0 && x.supports[1].force.z < 0.0, "each roller pushes the bar inward");
    for i in 2..5 {
        assert!(x.supports[i].force.mag() < 1e-6, "a corner carries nothing: {:?}", x.supports[i].force);
    }
}

#[test]
fn the_box_on_rollers_is_hydrostatic() {
    let (mat, m) = (s235(), extrude_sized(&rect(10.0, 10.0), 10.0, 5.0, None));
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![
        Support::Roller { face: name_where(&m, |x| x.z == 0.0) },
        Support::Roller { face: name_where(&m, |x| x.z == 10.0) },
        Support::Roller { face: name_where(&m, |x| x.x == 0.0) },
        Support::Roller { face: name_where(&m, |x| x.x == 10.0) },
        Support::Roller { face: name_where(&m, |x| x.y == 0.0) },
        Support::Roller { face: name_where(&m, |x| x.y == 10.0) },
    ];
    s.loads = vec![Load::Temperature { delta: DT }];
    let r = run(&s).unwrap();
    let want = -210000.0 * alpha() * DT / (1.0 - 2.0 * 0.3);
    let worst = r.nodal_stress.iter().map(|x| (0..3).map(|i| (x[i] - want).abs()).fold(0.0, f64::max).max(x[3].abs()).max(x[4].abs()).max(x[5].abs())).fold(0.0, f64::max);
    println!("hydrostatic {want} MPa: worst miss {worst:e}");
    assert!(worst < 1e-6 * want.abs(), "{want}: {worst}");
}

fn ti_expanding() -> Material {
    let mut mat = ti_fixture();
    if let Model::Transverse(t) = &mut mat.model {
        t.expansion_xy = Sourced::new(5e-5, Unit::PerK, Basis::Measured, "test fixture", Provenance::Recalled).ok();
        t.expansion_z = Sourced::new(1e-4, Unit::PerK, Basis::Measured, "test fixture", Provenance::Recalled).ok();
    }
    mat
}

#[test]
fn a_transverse_bar_grows_by_its_own_two_figures() {
    let (mat, m) = (ti_expanding(), bar());
    let mut s = Study::new(&m, &mat, T);
    s.supports = corners();
    s.loads = vec![Load::Temperature { delta: DT }];
    let r = run(&s).unwrap();
    let tip = at(&m, &r, Vec3::new(0.0, 0.0, 100.0));
    let side = at(&m, &r, Vec3::new(10.0, 0.0, 0.0));
    println!("tip {tip:?} side {side:?}");
    assert!((tip.z - 1e-4 * DT * 100.0).abs() < 1e-9 && (side.x - 5e-5 * DT * 10.0).abs() < 1e-10, "{tip:?} {side:?}");
    let plain = ti_fixture();
    let mut s = Study::new(&m, &plain, T);
    s.supports = corners();
    s.loads = vec![Load::Temperature { delta: DT }];
    match run(&s) {
        Err(FeaError::Material(material_core::MaterialError::MaterialField { field: Field::ExpansionXy, .. })) => {}
        other => panic!("no transverse expansion: refused by name, got {other:?}"),
    }
}

#[test]
fn what_cannot_take_a_temperature_refuses_by_name() {
    let m = bar();
    let mut ss = s235();
    if let Model::Isotropic(i) = &mut ss.model {
        i.expansion = None;
    }
    let mut s = Study::new(&m, &ss, T);
    s.supports = corners();
    s.loads = vec![Load::Temperature { delta: DT }];
    match run(&s) {
        Err(FeaError::Material(material_core::MaterialError::MaterialField { field: Field::Expansion, .. })) => {}
        other => panic!("no expansion figure: {other:?}"),
    }
    let mat = s235();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
    s.loads = vec![Load::Temperature { delta: DT }];
    for e in [run_modal_watched(&s, 1, &mut |_| true).err(), run_buckling_watched(&s, 1, &mut |_| true).err()] {
        let e = e.expect("refused");
        println!("{e}");
        assert!(matches!(e, FeaError::TemperatureInKind { .. }) && format!("{e}").contains("a temperature does not enter"), "{e}");
    }
}

/// Every source line of fea_core (src/ and the folders in it) without its comment: (the file, the line's number, the line).
fn code() -> Vec<(String, usize, String)> {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut dirs, mut out) = (vec![src.clone()], Vec::new());
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let name = p.strip_prefix(&src).unwrap().to_string_lossy().into_owned();
                let text = std::fs::read_to_string(&p).unwrap();
                out.extend(text.lines().enumerate().map(|(i, l)| (name.clone(), i + 1, l.split("//").next().unwrap().trim().to_string())));
            }
        }
    }
    out.sort();
    assert!(out.iter().any(|x| x.0.contains("kinds/")), "the folders are read too");
    out
}

/// THE ONE STRESS ROAD: every product of the constitutive matrix with a strain in fea_core's sources is
/// `element::stress_of`'s own line. GO-RED: the old D strain put back in result.rs's nodal average reds here.
#[test]
fn every_stress_is_made_in_one_place() {
    let mut found = Vec::new();
    for (f, i, line) in code() {
        let squeezed: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if squeezed.contains("]*strain[") || squeezed.contains("]*(strain[") {
            found.push(format!("{f}:{i}: {line}"));
        }
    }
    println!("{found:#?}");
    assert_eq!(found.len(), 1, "a stress made from a strain outside stress_of: {found:#?}");
    assert!(found[0].starts_with("element.rs:") && found[0].contains("(strain[m] - thermal[m])"), "{found:?}");
}

/// FEA-CONDUCTION (SR1736): THE ONE THERMAL STRAIN. `thermal::Warm` alone reads an expansion figure, and every stress asks it.
#[test]
fn every_thermal_strain_is_read_from_warm() {
    let code = code();
    let figures: Vec<_> = code.iter().filter(|x| x.2.contains("Field::Expansion")).map(|x| x.0.as_str()).collect();
    assert!(figures.len() == 2 && figures.iter().all(|f| *f == "thermal.rs"), "an expansion figure read elsewhere: {figures:?}");
    let stresses: Vec<_> = code.iter().filter(|x| x.2.contains("stress_of(") && !x.2.contains("fn stress_of")).collect();
    println!("{stresses:#?}");
    assert_eq!(stresses.len(), 3, "the Gauss points, the nodes, the estimate: {stresses:#?}");
    assert!(stresses.iter().all(|x| x.2.contains(".strain(e")), "a stress that does not ask Warm where it is: {stresses:#?}");
}
