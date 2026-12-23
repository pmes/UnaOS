// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-GRIP (SR1735) and FEA-SHRINK-FIT (SR1734) through the document: a sleeve on a shaft, the whole round.
//! * TWISTED with T: T / (2 pi r^2 L p). PULLED with F: F / (2 pi r L p). p what presses (the study's own), then Lame's.
//! * NO INTERFERENCE, only cooled: the aluminium sleeve shrinks onto the steel by (the two expansions' difference) dT r, and Lame's
//!   figure for that much interference is the pressure; cooling and a drawn interference add.

use doc_core::{Limits, Solved, StudyOut, Tol, read, replay, solve_study};
use fea_core::contact::lame;

fn ring(id: &str, a: f64, b: f64, l: f64) -> String {
    format!(
        "sketch {id}s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {id}o sketch={id}s x=0.0 y=0.0\ncircle {id}b sketch={id}s centre={id}o r={b:?}\n\
         circle {id}i sketch={id}s centre={id}o r={a:?}\nextrude {id} sketch={id}s outer={id}b dir=[0 0 1] length={l:?}\n"
    )
}

fn solved(l: f64, rest: &str) -> (StudyOut, Solved) {
    let text = format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}material m1 of=shaft lib=steel-s235\nmaterial m2 of=sleeve lib=al-6061-t6\nstudy t1 of=[shaft sleeve] h=4 quarter=3\n{rest}",
        ring("shaft", 4.0, 8.0, l),
        ring("sleeve", 8.0, 12.0, l)
    );
    let d = read(&text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let out = solve_study(&r.studies[0], Limits { check_dofs: 0, ..Limits::new(60_000, 1 << 30) }, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"));
    (r.studies[0].clone(), out)
}

/// The sleeve's outside held; the shaft free but for the fit.
const HELD: &str = "support out study=t1 kind=cylinder face=[swept extrude sleeveb] radial=no axial=yes tangential=yes\nsupport c study=t1 kind=point at=[12 0 0] axes=[x y]\n\
                    support d study=t1 kind=point at=[-12 0 0] axes=[y]\ncontact c1 study=t1 of=[shaft sleeve] interference=0.02\n";

#[test]
fn a_shaft_twisted_and_pulled_in_its_sleeve() {
    let (r, l, tau) = (8.0f64, 14.0, std::f64::consts::TAU);
    for (what, load, by) in [("twisted", "moment=[0 0 4000]", 4000.0 / (tau * r * r * l)), ("pulled", "force=[0 0 700]", 700.0 / (tau * r * l))] {
        let (_, s) = solved(l, &format!("{HELD}load f study=t1 face=[extrude cap_end 0 0] body=shaft {load}\n"));
        let c = &s.contacts[0];
        let (need, worst) = (c.answer.need.unwrap(), c.worst.expect("a place away from the rim"));
        let (own, hand) = (by / c.answer.mean(), by / c.lame.unwrap().pressure);
        println!("{what}, {} DOF: the face needs {need:.6}; {own:.6} by the mean pressure {:.3} MPa, {hand:.6} by Lame's {:.3}; the worst place {:.5} at {:?}", s.result.cost.dofs, c.answer.mean(), c.lame.unwrap().pressure, worst.0, worst.1);
        assert!((need / own - 1.0).abs() < 1e-4, "{what}");
        assert!((need / hand - 1.0).abs() < 0.10, "{what}");
        assert!(worst.0 >= need && (worst.1.x.hypot(worst.1.y) - r).abs() < 1e-6, "{what}");
        assert!(worst.1.z > 1.0 && worst.1.z < l - 1.0, "{what}: the rims are left out");
    }
}

/// Held just enough, free to grow and to slide along each other.
const LOOSE: &str = "support b1 study=t1 kind=roller face=[extrude cap_start 0 0] body=shaft\nsupport b2 study=t1 kind=roller face=[extrude cap_start 0 0] body=sleeve\n\
                     support p1 study=t1 kind=point at=[4 0 0] axes=[x y]\nsupport p3 study=t1 kind=point at=[-4 0 0] axes=[y]\nsupport p2 study=t1 kind=point at=[12 0 0] axes=[y]\n";

#[test]
fn a_sleeve_cooled_onto_a_shaft_presses_as_lame_says() {
    for (what, contact, drawn) in [("only cooled", "", 0.0), ("drawn tight and cooled", " interference=0.02", 0.01)] {
        let (study, s) = solved(6.0, &format!("{LOOSE}load cold study=t1 temperature=-100\ncontact c1 study=t1 of=[shaft sleeve] kind=slide{contact}\n"));
        // The aluminium sleeve would shrink (23.6 - 12) x 1e-6 x 100 x 8 mm further than the steel: 0.00928 on the radius.
        let over = drawn + (23.6e-6 - 12e-6) * 100.0 * 8.0;
        let by_hand = lame([&study.body, &study.others[0].body], [&study.material, &study.others[0].material], over, Tol::DEFAULT).unwrap().pressure;
        let c = &s.contacts[0].answer;
        println!("{what}: {over:.5} mm on the radius: {:.4} MPa on average ({:.4} to {:.4}), Lame {by_hand:.4} ({:+.2} %)", c.mean(), c.lowest().unwrap().0, c.highest().unwrap().0, 100.0 * (c.mean() / by_hand - 1.0));
        assert!((c.pressed / c.area - 1.0).abs() < 1e-9, "{what}");
        assert!((c.mean() / by_hand - 1.0).abs() < 0.02, "{what}");
    }
}
