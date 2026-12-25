// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CONTACT (SR1636): the document's words for bodies that touch without being glued: `contact`, what it reads and writes,
//! what it answers (a sleeve pressed on a shaft against Lame, a loose pin pushed in a hole), and each refusal by the
//! bodies' own names.

use doc_core::{Doc, Fault, Limits, StudyFault, StudyOut, Tol, What, read, replay, solve_study, solve_study_watched, write};

/// A ring of bore `a` (0: solid) and outside `b` from z 0 to `l`, as body `id`.
fn ring(id: &str, a: f64, b: f64, l: f64) -> String {
    let hole = if a > 0.0 { format!("circle {id}i sketch={id}s centre={id}o r={a:?}\n") } else { String::new() };
    format!("sketch {id}s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {id}o sketch={id}s x=0.0 y=0.0\ncircle {id}b sketch={id}s centre={id}o r={b:?}\n{hole}extrude {id} sketch={id}s outer={id}b dir=[0.0 0.0 1.0] length={l:?}\n")
}

/// A shaft 8 to 16 across, a sleeve 16 to 24, both 3 long.
fn fit(rest: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=4 quarter=2\n{rest}",
        ring("shaft", 4.0, 8.0, 3.0),
        ring("sleeve", 8.0, 12.0, 3.0)
    )
}

/// Held just enough: the bottom of both on rollers, the shaft at two points of one radius, the sleeve at one against turning.
const HELD: &str = "support b1 study=t1 kind=roller face=[extrude cap_start 0 0] body=shaft\nsupport b2 study=t1 kind=roller face=[extrude cap_start 0 0] body=sleeve\nsupport p1 study=t1 kind=point at=[4 0 0] axes=[x y]\nsupport p3 study=t1 kind=point at=[8 0 3] axes=[y]\nsupport p2 study=t1 kind=point at=[12 0 0] axes=[y]\n";

fn study(d: &Doc) -> StudyOut {
    let r = replay(d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

const LIMITS: Limits = Limits::new(60_000, 1 << 30);

#[test]
fn a_contact_reads_writes_and_replays() {
    let d = read(&fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve] interference=0.02\n"))).unwrap();
    let text = write(&d);
    assert!(text.ends_with("contact c1 study=t1 of=[shaft sleeve] interference=0.02\n"), "{text}");
    assert_eq!(read(&text).unwrap(), d);
    let c = study(&d).contacts[0].1;
    assert_eq!((c.bodies, c.slides, c.over), ([0, 1], false, 0.01), "half the diameter's figure is on the radius");
    let d = read(&fit("param play value=0.05\ncontact c1 study=t1 of=[sleeve shaft] kind=slide clearance=(play)\n")).unwrap();
    assert!(write(&d).contains("contact c1 study=t1 of=[sleeve shaft] kind=slide clearance=(play)\n"), "{}", write(&d));
    let c = study(&d).contacts[0].1;
    assert_eq!((c.bodies, c.slides, c.over), ([1, 0], true, -0.025));
    let d = read(&fit("contact c1 study=t1 of=[shaft sleeve]\n")).unwrap();
    assert!(write(&d).ends_with("contact c1 study=t1 of=[shaft sleeve]\n"));
}

#[test]
fn the_words_refuse_by_name() {
    let refused = |rest: &str| {
        let e = read(&fit(rest)).unwrap_err();
        println!("{e}");
        e.what
    };
    assert!(matches!(refused("contact c1 study=t1 of=[shaft]\n"), What::ContactBodies { found: 1, .. }));
    assert!(matches!(refused("contact c1 study=t1 of=shaft\n"), What::ContactBodies { .. }));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft shaft]\n"), What::SameBody(_)));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft sleeve] interference=0.02 clearance=0.02\n"), What::ContactFit { .. }));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft sleeve] interference=0\n"), What::BadValue { .. }));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft sleeve] interference=-0.02\n"), What::BadValue { .. }));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft sleeve] kind=glue\n"), What::BadValue { .. }));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft sleeve] friction=0.1\n"), What::UnknownKey(_)));
    assert!(matches!(refused("contact c1 study=t1 of=[shaft nobody]\n"), What::UnknownRef(_)));
    // A body the study does not hold.
    let d = read(&fit("contact c1 study=t1 of=[shaft sleeve]\n").replace("of=[shaft sleeve] h=4", "of=shaft h=4")).unwrap();
    let r = replay(&d, d.tol);
    println!("{}", r.failures[0]);
    assert!(matches!(&r.failures[0].fault, Fault::NotInStudy { body, .. } if body == "sleeve") && r.studies.is_empty());
}

#[test]
fn a_sleeve_pressed_on_a_shaft_reads_beside_lame() {
    pressed(2, Limits { check_dofs: 0, ..LIMITS });
}

/// MEASURED, 9,663 DOF: gripping 25.873 MPa on average (20.499 to 28.244 along the face), sliding 25.511, Lame 25.493.
#[test]
#[ignore = "release: 9,663 DOF and its coarser mesh, four studies"]
fn the_same_fit_on_a_finer_mesh_and_its_check() {
    pressed(4, LIMITS);
}

fn pressed(quarter: u32, limits: Limits) {
    let fit = |rest: &str| fit(rest).replace("quarter=2", &format!("quarter={quarter}"));
    for (kind, near) in [("", 0.10), (" kind=slide", 0.05)] {
        let near = if quarter == 4 { if kind.is_empty() { 0.03 } else { 0.002 } } else { near };
        let s = study(&read(&fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve]{kind} interference=0.02\n"))).unwrap());
        let r = solve_study(&s, limits, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"));
        let c = &r.contacts[0];
        let l = c.lame.expect("a plain sleeve on a plain shaft");
        println!("{} DOF, {}: pressure {:.3} on average ({:.3} to {:.3}); Lame {:.3}, hoop {:.2} and {:.2}; coarser {:?}", r.result.cost.dofs, r.result.cost.road_words(), c.answer.mean(), c.answer.lowest().unwrap().0, c.answer.highest().unwrap().0, l.pressure, l.shaft_hoop, l.sleeve_hoop, c.coarse);
        assert_eq!(c.of, ["shaft", "sleeve"]);
        assert_eq!(c.coarse.is_some(), quarter == 4);
        assert!((c.answer.mean() / l.pressure - 1.0).abs() < near, "{} against {}", c.answer.mean(), l.pressure);
        assert!(!r.glued && r.bodies.len() == 2);
        // Heated 40 K the aluminium grows away from the steel: the fit loosens.
        let warm = |kind: &str, step: &str| solve_study(&study(&read(&fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve]{kind} interference=0.02\nload hot study=t1 temperature=40{step}\n"))).unwrap()), limits, Tol::DEFAULT);
        let hot = |kind: &str| warm(kind, "");
        // Gripped whatever it takes it would jam along the fit, and is refused at the contact (SR1909): it is worked out by friction.
        let kind = if kind.is_empty() {
            for step in ["", " step=2"] {
                let e = warm("", step).unwrap_err();
                assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.starts_with("GripsUnlike: shaft and sleeve grip each other whatever it takes") && said.contains("not a figure for yours")), "{e}");
            }
            " mu=0.15"
        } else {
            kind
        };
        let h = hot(kind).unwrap();
        println!("40 K hotter,{kind}: {:.3} MPa", h.contacts[0].answer.mean());
        assert!(h.contacts[0].answer.mean() < 0.7 * c.answer.mean());
    }
}

#[test]
fn a_contact_that_cannot_be_is_refused_in_the_documents_names() {
    let said = |text: String| {
        let s = study(&read(&text).unwrap());
        let e = solve_study(&s, LIMITS, Tol::DEFAULT).unwrap_err();
        println!("{e}");
        e.to_string()
    };
    // Loose: a sliding sleeve held against nothing round the shaft.
    let e = said(fit(&format!("{}contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.02\n", HELD.replace("support p2 study=t1 kind=point at=[12 0 0] axes=[y]\n", ""))));
    assert!(e.contains("ContactLoose: sleeve is not held: free to rotate about the axis along z"), "{e}");
    // The same pair twice: the second statement is the one said.
    let s = study(&read(&fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve]\ncontact c2 study=t1 of=[sleeve shaft]\n"))).unwrap());
    let e = solve_study(&s, LIMITS, Tol::DEFAULT).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c2" && said.contains("between sleeve and shaft: the two bodies already have a contact")), "{e}");
    // A load on the face where they touch.
    let e = said(fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve]\nload f study=t1 face=[swept extrude sleevei] pressure=1\n")));
    assert!(e.contains("which touches shaft: it is inside the assembly"), "{e}");
    // A shaft longer than its sleeve: what to draw instead.
    let long = fit(&format!("{HELD}contact c1 study=t1 of=[shaft sleeve] interference=0.02\n")).replacen("length=3.0", "length=20.0", 1);
    let e = said(long);
    assert!(e.contains("touch on only part of a face") && e.contains("as lengths glued end to end, one of them as long as the sleeve"), "{e}");
}

/// The part of frames/05: the mesher hands three flat elements across the round face they share, whose map all but vanishes at
/// one mid node. Old: the shaft's stress there read 676.0 MPa, and "passes yield", in an element whose own points hold 24.
#[test]
#[ignore = "release: 26,526 DOF"]
fn a_stress_is_not_read_where_an_elements_map_vanishes() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/feamulti/parts/press-fit.vug");
    let s = study(&read(&std::fs::read_to_string(path).unwrap()).unwrap());
    let r = solve_study(&s, Limits { check_dofs: 0, ..LIMITS }, Tol::DEFAULT).unwrap();
    for b in &r.bodies {
        let q = &b.answer.result;
        let most = q.nodal_von_mises.iter().copied().fold(0.0, f64::max);
        println!("{}: highest at a node {most:.2}, at a Gauss point {:.2}; {:?}", b.of, q.peak_gauss.1, b.answer.factor());
        assert!(most < 1.25 * q.peak_gauss.1 && b.answer.factor().is_some(), "{most}");
    }
}

/// CONTACT-PASS-COST (SR1635): the megabytes said before the mesh hold what the study then takes, its direct factor and the passes
/// from it with it; bodies only glued say what they said.
#[test]
fn the_memory_said_before_a_contact_is_solved_holds_its_factor() {
    for (rest, contact) in [("contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.02\n", true), ("load p study=t1 face=[swept extrude sleeveb] pressure=1\n", false)] {
        let s = study(&read(&fit(&format!("{HELD}{rest}"))).unwrap());
        let mut said = String::new();
        let r = solve_study_watched(&s, Limits { check_dofs: 0, ..LIMITS }, Tol::DEFAULT, &mut |p| {
            if p.words.starts_with("meshing: about ") {
                said = p.words.clone();
            }
            true
        })
        .unwrap();
        let most: f64 = said.split(" MB").next().unwrap().rsplit(' ').next().unwrap().parse().unwrap();
        println!("{said}\n  took {:.1} MB, {}", r.result.cost.bytes as f64 / 1048576.0, r.result.cost.road_words());
        assert_eq!(said.contains("with the direct solve a contact may take"), contact, "{said}");
        assert!(!contact || r.result.cost.bytes as f64 / 1048576.0 < most, "{said}");
    }
}
