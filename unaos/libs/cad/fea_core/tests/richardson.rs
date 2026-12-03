// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): Richardson's estimate (fea_core `extrapolate`, `richardson`).
//!
//! * Manufactured sequences q(h) = q0 + C h^p have a known error at every h, so the estimate e = |q_h − q_2h| / (r^p − 1)
//!   must equal it (Richardson 1911), and three levels with unequal ratios must recover p (Celik et al., J. Fluids Eng. 130
//!   (2008) 078001); an oscillating sequence keeps the theoretical p.
//! * Refusals by name: two levels that are not the same study (`NotSameStudy`, naming the field) and levels not refined by
//!   at least `MIN_RATIO` (`NotRefined`).
//! * `unconverged` on a deliberately coarse study: the T4 counter-example on the Lamé cylinder at h 5 / 2.5 (theoretical
//!   p 1: the T4 energy-norm rate), whose factor of safety moves 14 % (the arc's design probe).

mod bench;

use bench::{T, iso_fixture, mesh, name_where, quarter_annulus, timed};
use fea_core::{Extrapolated, FeaError, Level, Load, MIN_RATIO, Order, Study, StudyResult, Support, UNCONVERGED, VolMesh, extrapolate, richardson};

#[test]
fn manufactured_sequences_are_estimated_exactly() {
    let q = |h: f64| 1.0 + 0.5 * h * h;
    println!("| case | e | true error of the fine value | p | observed |");
    for (label, fine, coarse, third, truth, p_expect, obs) in [
        ("p 2, two levels, r 2", (q(1.0), 1.0), (q(2.0), 2.0), None, 0.5, 2.0, false),
        ("p 2, three levels, r 1.5 then 2", (q(1.0), 1.0), (q(1.5), 1.5), Some((q(3.0), 3.0)), 0.5, 2.0, true),
    ] {
        let Extrapolated::Bound { error, p, observed, extrapolated, .. } = extrapolate(fine, coarse, third, 2.0) else { panic!() };
        println!("| {} | {:.15} | {:.15} | {:.12} | {} |", label, error, truth, p, observed);
        assert!((error - truth).abs() <= PIN_EXACT && (extrapolated - 1.0).abs() <= PIN_EXACT, "{}", label);
        assert!((p - p_expect).abs() <= PIN_EXACT && observed == obs, "{}", label);
    }
    // A cubic sequence read with the theoretical p 2 is recovered as p 3 from three levels.
    let c = |h: f64| 2.0 - 0.1 * h * h * h;
    let Extrapolated::Bound { p, observed, .. } = extrapolate((c(1.0), 1.0), (c(2.0), 2.0), Some((c(4.0), 4.0)), 2.0) else { panic!() };
    println!("cubic: observed p {:.12}", p);
    assert!(observed && (p - 3.0).abs() <= PIN_EXACT);
    // Oscillating: no observed p.
    let Extrapolated::Bound { p, observed, .. } = extrapolate((1.0, 1.0), (1.1, 2.0), Some((0.9, 4.0)), 2.0) else { panic!() };
    assert!(!observed && p == 2.0, "an oscillating sequence keeps the theoretical p");
}

fn lame<'a>(m: &'a VolMesh, mat: &'a material_core::Material, order: Order, p: f64) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    s.order = order;
    s.supports = vec![
        Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
        Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
    ];
    s.loads = vec![Load::Pressure { face: name_where(m, |x| ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs() <= 1e-9), p }];
    s
}

#[test]
fn refusals_by_name_and_a_coarse_study_says_unconverged() {
    let mat = iso_fixture();
    let p = quarter_annulus(10.0, 20.0);
    let (m5, m25) = (mesh(&p, 10.0, 5.0), mesh(&p, 10.0, 2.5));
    let (s5, s25) = (lame(&m5, &mat, Order::T4, 100.0), lame(&m25, &mat, Order::T4, 100.0));
    let (r5, r25): (StudyResult, StudyResult) = (timed("lame T4 h 5", &s5).0, timed("lame T4 h 2.5", &s25).0);
    let rich = richardson(Level { study: &s25, result: &r25 }, Level { study: &s5, result: &r5 }, None, UNCONVERGED).unwrap();
    println!("T4 Lame h 2.5 / 5: ratio {:.4}; factor of safety {:?}; unconverged {}", rich.ratio, rich.min_safety, rich.unconverged);
    let Extrapolated::Bound { relative, p: pp, .. } = rich.min_safety else { panic!("{:?}", rich.min_safety) };
    assert_eq!(pp, 1.0, "T4's theoretical rate");
    assert!(relative > UNCONVERGED && rich.unconverged, "the coarse study says unconverged: {}", relative);
    assert!((relative - PIN_T4_RELATIVE).abs() <= 1e-3, "{}", relative);
    // A caller threshold above the estimate clears it.
    let lenient = richardson(Level { study: &s25, result: &r25 }, Level { study: &s5, result: &r5 }, None, 0.5).unwrap();
    assert!(!lenient.unconverged);
    // NotSameStudy: another load magnitude, another order.
    let other_load = lame(&m5, &mat, Order::T4, 50.0);
    let r_other = timed("lame T4 h 5, 50 MPa", &other_load).0;
    let e = richardson(Level { study: &s25, result: &r25 }, Level { study: &other_load, result: &r_other }, None, UNCONVERGED).unwrap_err();
    println!("{}", e);
    assert_eq!(e, FeaError::NotSameStudy { what: "loads" });
    let t10 = lame(&m5, &mat, Order::T10, 100.0);
    let r10 = timed("lame T10 h 5", &t10).0;
    let e = richardson(Level { study: &s25, result: &r25 }, Level { study: &t10, result: &r10 }, None, UNCONVERGED).unwrap_err();
    println!("{}", e);
    assert_eq!(e, FeaError::NotSameStudy { what: "order" });
    // NotRefined: the same mesh twice (ratio 1), the levels swapped (ratio < 1).
    for (fine, coarse) in [((&s5, &r5), (&s5, &r5)), ((&s5, &r5), (&s25, &r25))] {
        let e = richardson(Level { study: fine.0, result: fine.1 }, Level { study: coarse.0, result: coarse.1 }, None, UNCONVERGED).unwrap_err();
        println!("{}", e);
        assert!(matches!(e, FeaError::NotRefined { ratio } if ratio < MIN_RATIO));
    }
    // Determinism.
    let again = richardson(Level { study: &s25, result: &r25 }, Level { study: &s5, result: &r5 }, None, UNCONVERGED).unwrap();
    assert_eq!(again, rich);
}

const PIN_EXACT: f64 = 1e-12;
/// The T4 Lamé factor of safety's relative estimate (measured; the design probe's factors 1.21540 / 1.06889).
const PIN_T4_RELATIVE: f64 = 0.13391;
