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
    // FEA-GRIP (SR1735)
    has("contact c1 grips: its face cannot slide as one, for the supports or its own shape stop it");
    has("; no place far enough from its rim is left to read (its rim left out: the stress there does not settle)");
    has("between the two, places slip and pass their load on; the study holds c1 fast and says nothing of what happens once it slips. Compare with the coefficient of your two surfaces: none is held here");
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

// ---- FACE-CONTACT-KEY (SR1658): `j` makes, changes and takes out the same statement a person types. ----

fn status(f: &F) -> String {
    f.status().join(" ")
}

/// `text` as the document writes it.
fn written(text: &str) -> String {
    doc_core::write(&doc_core::read(text).unwrap())
}

#[test]
fn j_goes_from_glued_to_a_press_fit_to_sliding_and_back() {
    let glued = fit("");
    let mut f = open_at(&glued, (900, 700));
    f.keys(&["x", "j"]);
    println!("{}", status(&f));
    assert!(status(&f).contains("shaft and sleeve grip each other (a press fit) where they touch; interference on the diameter (mm; a minus is a clearance, nothing typed is neither): _ ; Enter sets it, j: slide"));
    assert_eq!(f.text(), written(&glued), "nothing is written before Enter");
    f.typed("0.02");
    f.key("Return");
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] interference=0.02\n")), "{}", status(&f));
    assert!(f.rows()[0].contains("contact c1: shaft and sleeve grip each other, 0.02 mm of interference on the diameter"));
    // The same key on a contact opens it at its own figure; again: it slides, the figure kept; a minus is a clearance.
    f.key("j");
    assert!(status(&f).contains("grip each other") && status(&f).contains(": 0.02_"), "{}", status(&f));
    f.key("j");
    assert!(status(&f).contains("slide on each other and may part") && status(&f).contains(": 0.02_"), "{}", status(&f));
    f.key("Escape");
    assert!(f.text().contains("of=[shaft sleeve] interference=0.02\n"), "Esc leaves the document as it was");
    f.keys(&["j", "j"]);
    f.typed("-0.05");
    f.key("Return");
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] kind=slide clearance=0.05\n")), "{}", status(&f));
    f.key("j");
    assert!(status(&f).contains(": -0.05_"), "{}", status(&f));
    f.key("j");
    assert!(status(&f).contains("shaft and sleeve are glued where they touch ; Enter sets it, j: a press fit"), "{}", status(&f));
    f.key("Return");
    assert_eq!(f.text(), written(&glued), "glued is no statement");
    f.key("u");
    assert!(f.text().contains("kind=slide clearance=0.05\n"), "one key press undone");
    // A figure that is no number is said and nothing is written.
    f.key("j");
    f.typed("0.0.2");
    f.key("Return");
    assert!(status(&f).contains("type one number (mm)") && f.text().contains("clearance=0.05\n"), "{}", status(&f));
}

#[test]
fn j_keeps_the_expression_of_a_figure_left_as_it_was() {
    let mut f = open_at(&fit("contact c1 study=t1 of=[shaft sleeve] interference=(fit)\n").replacen("material m1", "param fit value=0.02\nmaterial m1", 1), (900, 700));
    f.keys(&["x", "j", "j", "Return"]);
    println!("{}", f.text().lines().last().unwrap());
    assert!(f.text().contains("kind=slide interference=(fit)\n"), "{} {}", f.text(), status(&f));
}

#[test]
fn j_takes_the_pair_under_the_pointer() {
    let three = fit("").replace("material m1", &format!("{}material m3 of=cover lib=steel-s235\nmaterial m1", ring("cover", 12.0, 16.0, 0.0, 3.0))).replace("of=[shaft sleeve]", "of=[shaft sleeve cover]");
    let mut f = open_at(&three, (900, 700));
    f.key("x");
    let at = |f: &mut F, r: f64| {
        let a = 0.6f64;
        let (x, y) = f.v.project_f64([r * a.cos(), r * a.sin(), 3.0]).unwrap();
        f.hover(x, y);
        f.key("j");
        let s = status(f);
        f.key("Escape");
        s
    };
    assert!(at(&mut f, 6.0).contains("shaft and sleeve grip"));
    assert!(at(&mut f, 14.0).contains("sleeve and cover grip"));
    // The sleeve touches both: the nearer face says which.
    assert!(at(&mut f, 8.6).contains("shaft and sleeve grip"));
    assert!(at(&mut f, 11.4).contains("sleeve and cover grip"));
    f.hover(1.0, 1.0);
    f.key("j");
    assert!(status(&f).contains("point at one of two bodies that touch"), "{}", status(&f));
}

#[test]
fn j_on_a_flat_face_asks_no_figure_and_says_what_it_cannot_do() {
    let flat = format!(
        "{HEAD}{}{}extrude low sketch=s1 outer=s1l1 dir=[0 0 1] length=2\nextrude top sketch=s2 outer=s2l1 dir=[0 0 1] length=2\n\
         material m1 of=low lib=steel-s235\nmaterial m2 of=top lib=al-6061-t6\nstudy t1 of=[low top] h=2\n",
        rect("s1", 6.0, 4.0),
        rect("s2", 6.0, 4.0).replace("o=[0 0 0]", "o=[0 0 2]")
    );
    let mut f = open_at(&flat, (900, 700));
    f.keys(&["x", "j"]);
    println!("{}", status(&f));
    assert!(status(&f).contains("the face they share is flat, so it has no diameter for an interference ; Enter sets it"));
    f.keys(&["j", "5", "Return"]);
    assert_eq!(f.text(), written(&format!("{flat}contact c1 study=t1 of=[low top] kind=slide\n")));
    // One body in the study; bodies that touch on part of a face.
    let mut f = open_at(&flat.replace("of=[low top]", "of=low"), (900, 700));
    f.keys(&["x", "j"]);
    assert!(status(&f).contains("the study holds one body: g glues the next one in"), "{}", status(&f));
    let mut f = open_at(&fit("").replacen("length=3", "length=20", 1), (900, 700));
    f.keys(&["x", "j"]);
    println!("{}", status(&f));
    assert!(status(&f).contains("not changed: ") && status(&f).contains("part of a face"), "{}", status(&f));
}

/// FEA-GRIP (SR1735): a block pressed on another and pushed sideways, 65 N over 700: 0.09286, and the worst place by its own.
#[test]
fn a_grip_says_the_friction_it_needs() {
    let sq = |s: &str, z: f64| rect(s, 10.0, 10.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
    let text = format!(
        "{HEAD}{}{}extrude low sketch=s1 outer=s1l1 dir=[0 0 1] length=10\nextrude high sketch=s2 outer=s2l1 dir=[0 0 1] length=4\nmaterial m1 of=low lib=steel-s235\n\
         material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=2.5\nsupport foot study=t1 kind=fixed face=[extrude cap_start 0 0] body=low\n\
         load down study=t1 face=[extrude cap_end 0 0] body=high pressure=7\nload across study=t1 face=[extrude cap_end 0 0] body=high force=[65 0 0]\ncontact c1 study=t1 of=[low high]\n",
        sq("s1", 0.0),
        sq("s2", 10.0)
    );
    let (f, l) = lines(&text);
    let x = l.iter().find(|x| x.starts_with("contact c1 grips: ")).expect("the grip's line");
    assert!(x.starts_with("contact c1 grips: under a friction coefficient of 0.0928") || x.starts_with("contact c1 grips: under a friction coefficient of 0.0929"), "{x}");
    assert!(x.contains(" the whole face slides; no place slips over 0.") && x.contains(") mm needs (its rim left out"), "{x}");
    let c = &f.v.study.shown.as_ref().unwrap().solved.contacts[0];
    assert!(c.worst.unwrap().0 >= c.answer.need.unwrap() * 0.5);
}

/// FEA-COULOMB (SR1795): the same blocks with a coefficient: what is used of it, the places, that the loads go on together; past it, why.
#[test]
fn a_joint_by_friction_says_what_it_has_in_hand() {
    let sq = |s: &str, z: f64| rect(s, 10.0, 10.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
    let text = |mu: &str| {
        format!(
            "{HEAD}{}{}extrude low sketch=s1 outer=s1l1 dir=[0 0 1] length=10\nextrude high sketch=s2 outer=s2l1 dir=[0 0 1] length=4\nmaterial m1 of=low lib=steel-s235\n\
             material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5\nsupport foot study=t1 kind=fixed face=[extrude cap_start 0 0] body=low\n\
             load down study=t1 face=[extrude cap_end 0 0] body=high pressure=7\nload across study=t1 face=[extrude cap_end 0 0] body=high force=[65 0 0]\ncontact c1 study=t1 of=[low high] mu={mu}\n",
            sq("s1", 0.0),
            sq("s2", 10.0)
        )
    };
    let (_, l) = lines(&text("0.15"));
    l.iter().filter(|x| x.contains("c1")).for_each(|x| println!("{x}"));
    let x = l.iter().find(|x| x.starts_with("contact c1 by friction, coefficient 0.1500: it holds, with ")).expect("the friction's line");
    // 65 N of 700 needs 0.0929: 38 % in hand.
    assert!(x.contains("with 38.1 % in hand: the whole face would slide under a coefficient of 0.09"), "{x}");
    assert!(x.contains(" of what is pressed slides a little and the rest sticks, the furthest ") || x.contains("no place slides, the nearest to it at ("), "{x}");
    assert!(l.iter().any(|x| x.starts_with("friction carries ") && x.contains(" it could at c1")));
    assert!(l.iter().any(|x| x == "the loads are put on once and all together: put on in another order, or taken off and on again, c1 may hold differently"));
    assert!(!l.iter().any(|x| x.contains("slides without friction") || x.contains("grips")));
}

/// `m` in the entry gives the two friction, its coefficient typed before the fit; `m` again takes it out, `j` goes on past it.
#[test]
fn m_gives_a_pair_friction() {
    let mut f = open_at(&fit(""), (900, 700));
    f.keys(&["x", "j", "m"]);
    assert!(status(&f).contains("hold each other by friction where they touch; friction coefficient (over 0, of your own two surfaces: none is held here): _ ; Enter next, j: slide, m: a press fit"), "{}", status(&f));
    f.key("Return");
    assert!(status(&f).contains("one number over 0"), "{}", status(&f));
    f.keys(&["0", ".", "2", "Return", "0", ".", "0", "2", "Return"]);
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] mu=0.2 interference=0.02\n")), "{}", status(&f));
    // Opened again at its own figures, and left as they are.
    f.key("j");
    assert!(status(&f).contains("none is held here): 0.2_"), "{}", status(&f));
    f.keys(&["Return", "Return"]);
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] mu=0.2 interference=0.02\n")));
    f.keys(&["j", "m", "Return"]);
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] interference=0.02\n")), "{}", status(&f));
    f.keys(&["j", "m", "j", "Return"]);
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.02\n")), "{}", status(&f));
}

/// HEAT-JOINT (SR1798): the row says what a contact lets across, and that it is not read where there is no heat; `j` keeps it.
#[test]
fn a_contact_says_the_heat_it_lets_across() {
    let mut f = open_at(&fit("contact c1 study=t1 of=[shaft sleeve] interference=0.02 conductance=3000\n"), (900, 700));
    f.key("x");
    assert!(f.rows()[0].contains("on the diameter, lets 3000 W/(m² K) of heat across (not read: the study has no heat)"), "{}", f.rows()[0]);
    f.keys(&["j", "j", "Return"]);
    assert_eq!(f.text(), written(&fit("contact c1 study=t1 of=[shaft sleeve] kind=slide interference=0.02 conductance=3000\n")));
}
