// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEAESTIMATE (LEDGER SR1335): OUTSIDE LINEAR completed (plan §3.3): the peak strain past the yield strain (the
//! uniaxial-equivalent strain sigma_vm / E against `linear_strain` x S_y / E), or a displacement past `linear_displacement`
//! x the body's bounding diagonal; a FLAG naming which test tripped, the numbers returned. The cantilever of SR1333 (10 x 10
//! x 100, root fixed, tip load along −y, h 10): beam theory gives a tip deflection P L³ / (3 E I) and a root stress near
//! P L c / I = 60 MPa per 100 N, so the materials below put each test on either side of its limit (the diagonal is
//! sqrt(10² + 10² + 100²) = 100.995 mm, 1 % of it 1.00995 mm).

mod bench;

use bench::{T, iso_fixture, mesh, name_where, rect, ti_fixture, timed};
use fea_core::{Load, Study, Support, Tripped};
use geom_core::Vec3;
use material_core::{Basis, Isotropic, Material, Model, Provenance, Sourced, Unit};

fn iso(id: &'static str, e: f64, sy: f64) -> Material {
    let s = |v: f64, u: Unit| Sourced::new(v, u, Basis::Typical, "test fixture", Provenance::Recalled).ok();
    Material {
        id: id.into(),
        model: Model::Isotropic(Isotropic { young: s(e, Unit::MPa), poisson: s(0.3, Unit::One), yield_strength: s(sy, Unit::MPa), ..Isotropic::default() }),
    }
}

#[test]
fn each_test_trips_alone_together_or_not_at_all() {
    let m = mesh(&rect(10.0, 10.0), 100.0, 10.0);
    let root = name_where(&m, |x| x.z == 0.0);
    let tip = name_where(&m, |x| x.z == 100.0);
    let fixture = iso_fixture();
    let soft = iso("soft-fixture", 2000.0, 235.0);
    let weak = iso("low-yield-fixture", 200000.0, 20.0);
    println!("| case | strain value / limit | displacement value / limit (mm) | tripped |");
    for (label, mat, p, ratio, expect) in [
        ("E 200 GPa, S_y 235, P 100 N", &fixture, 100.0, 0.01, None),
        ("E 200 GPa, S_y 235, P 10 kN (SR1333's case)", &fixture, 10000.0, 0.01, Some(Tripped::Both)),
        ("E 200 GPa, S_y 20, P 100 N", &weak, 100.0, 0.01, Some(Tripped::Strain)),
        ("E 2 GPa, S_y 235, P 100 N", &soft, 100.0, 0.01, Some(Tripped::Displacement)),
        ("E 2 GPa, S_y 235, P 100 N, limit 50 % of the diagonal", &soft, 100.0, 0.5, None),
    ] {
        let mut s = Study::new(&m, mat, T);
        s.supports = vec![Support::Fixed { face: root.clone() }];
        s.loads = vec![Load::Force { face: tip.clone(), total: Vec3::new(0.0, -p, 0.0) }];
        s.linear_displacement = ratio;
        let (r, _) = timed(label, &s);
        match r.outside_linear {
            Some(o) => {
                let st = o.strain.unwrap();
                println!("| {} | {:.3e} / {:.3e} | {:.4} / {:.4} | {:?} |", label, st.value, st.limit, o.displacement.value, o.displacement.limit, o.tripped);
                assert_eq!(Some(o.tripped), expect, "{}", label);
                assert_eq!(o.peak, r.worst.von_mises);
                let diagonal = (10.0f64 * 10.0 + 10.0 * 10.0 + 100.0 * 100.0).sqrt();
                assert!((o.displacement.limit - ratio * diagonal).abs() <= 1e-9, "the limit is the ratio x the bounding diagonal");
            }
            None => {
                println!("| {} | - | - | none |", label);
                assert_eq!(expect, None, "{}", label);
            }
        }
    }
    // A material with no yield strength: only the displacement test, yield_strength NaN.
    let ti = ti_fixture();
    let mt = mesh(&rect(10.0, 10.0), 20.0, 5.0);
    let mut s = Study::new(&mt, &ti, T);
    s.supports = vec![
        Support::Point { at: Vec3::ZERO, axes: [true, true, false] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, false] },
        Support::Roller { face: name_where(&mt, |x| x.z == 0.0) },
    ];
    s.loads = vec![Load::Force { face: name_where(&mt, |x| x.z == 20.0), total: Vec3::new(0.0, 0.0, 1e5) }];
    let (r, _) = timed("transversely isotropic, 100 kN", &s);
    let o = r.outside_linear.expect("10 mm stretch on a 24.5 mm body");
    println!("transversely isotropic: tripped {:?}, displacement {:.4} / {:.4} mm, yield {}, strain {:?}", o.tripped, o.displacement.value, o.displacement.limit, o.yield_strength, o.strain);
    assert_eq!(o.tripped, Tripped::Displacement);
    assert!(o.yield_strength.is_nan() && o.strain.is_none());
}
