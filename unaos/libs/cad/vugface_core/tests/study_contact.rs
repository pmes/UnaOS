// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-CONTACT (SR1637): the study screen over bodies that touch without being glued: the study's row says each contact;
//! the result says what presses it, how it holds, how far its figures go on a coarser mesh, Lame's figure beside a plain
//! press fit, the body that yields, which road ran; and a refusal by the bodies' names.

mod study_common;
use study_common::*;
use vugface_core::study;

/// A ring of bore `a` (0: solid) and outside `b` from z `z` for `l`, as body `id`.
fn ring(id: &str, a: f64, b: f64, z: f64, l: f64) -> String {
    let hole = if a > 0.0 { format!("circle {id}i sketch={id}s centre={id}o r={a}\n") } else { String::new() };
    format!("sketch {id}s o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {id}o sketch={id}s x=0 y=0\ncircle {id}b sketch={id}s centre={id}o r={b}\n{hole}extrude {id} sketch={id}s outer={id}b dir=[0 0 1] length={l}\n")
}

fn fit(contact: &str) -> String {
    format!(
        "{HEAD}{}{}material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=4 quarter=2\n\
         support b1 study=t1 kind=roller face=[extrude cap_start 0 0] body=shaft\nsupport b2 study=t1 kind=roller face=[extrude cap_start 0 0] body=sleeve\n\
         support p1 study=t1 kind=point at=[4 0 0] axes=[x y]\nsupport p3 study=t1 kind=point at=[8 0 3] axes=[y]\nsupport p2 study=t1 kind=point at=[12 0 0] axes=[y]\n{contact}",
        ring("shaft", 4.0, 8.0, 0.0, 3.0),
        ring("sleeve", 8.0, 12.0, 0.0, 3.0)
    )
}

fn lines(text: &str) -> (F, Vec<String>) {
    let mut f = open_at(text, (900, 700));
    f.key("x");
    f.key("r");
    f.run_here();
    let s = f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status()));
    let l = study::result_lines(&f.v, s);
    l.iter().for_each(|x| println!("{x}"));
    (f, l)
}

#[test]
fn a_press_fit_says_its_pressure_how_it_holds_and_lames_figure() {
    // The sleeve, the second body, carries a thread: said as it is of one body (SR1671).
    let (f, l) = lines(&fit("contact c1 study=t1 of=[shaft sleeve] interference=0.02\nthread th on=sleeve face=[swept extrude sleeveb] std=M24\n"));
    assert_eq!(l.iter().filter(|x| x.starts_with("the M24 x 3 thread is not modelled")).count(), 1);
    println!("{}", f.rows()[0]);
    assert!(f.rows()[0].contains("study t1 of shaft, sleeve:") && f.rows()[0].contains("; contact c1: shaft and sleeve grip each other, 0.02 mm of interference on the diameter"));
    let has = |w: &str| assert!(l.iter().any(|x| x.contains(w)), "no {w:?}");
    has("contact c1 between shaft and sleeve: the whole face is pressed; pressure 25.");
    has("contact c1 grips: nothing slides where it is pressed, so its pressure varies along the face; whether friction can hold a push or a twist that size is not judged");
    has("to compare, Lame's figure for the interference of c1 alone, ends free and no friction: 25.49 MPa everywhere, hoop stress -67.98 MPa in shaft and 66.28 MPa at the inside of sleeve");
    has("no coarser mesh was checked for the pressure of c1");
    has("degrees of freedom, solved directly (envelope Cholesky); the contact settled in 1 pass; ");
    has("the rim of the contact on ");
    assert!(!l.iter().any(|x| x.contains("glued")), "nothing here is glued");
    for of in ["shaft: factor of safety", "sleeve: factor of safety"] {
        let x = l.iter().find(|x| x.starts_with(of)).expect("each body its own");
        assert!(x.contains("the rim of the contact on "), "{x}");
    }
}

#[test]
fn a_fit_too_tight_says_which_body_yields() {
    let (_, l) = lines(&fit("contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.1\n"));
    assert!(l.iter().any(|x| x.starts_with("contact c1 slides without friction")));
    for of in ["shaft", "sleeve"] {
        assert!(l.iter().any(|x| x.starts_with(&format!("{of}: beyond linear: the stress passes this body's yield strength"))), "{l:?}");
    }
}

#[test]
fn a_contact_that_refuses_is_said_at_its_statement() {
    let text = fit("contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.02\n").replace("support p2 study=t1 kind=point at=[12 0 0] axes=[y]\n", "");
    let mut f = open_at(&text, (900, 700));
    f.key("x");
    f.key("r");
    f.run_here();
    let s = f.status().join(" ");
    println!("{s}");
    assert!(s.contains("sleeve is not held: free to rotate about the axis along z"), "{s}");
    // `g` takes the sleeve out of the study: the contact says what it misses.
    f.key("g");
    println!("{}", f.rows()[0]);
    assert!(f.rows()[0].contains("NotInStudy: body sleeve is not one of study t1's bodies"));
}
