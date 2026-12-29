// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MATERIAL-HOT (SR1913): a bar held at both ends and warmed carries E alpha dT whatever its size (the stiffness is room temperature's), and yields where
//! that passes what is left of its strength there. The warmth at which the two meet, found by hand on the table's own straight stretch, both sides of it.

mod bench;
use bench::{T, extrude_sized, name_where, rect};
use fea_core::{Load, Study, Support, run};
use geom_core::Vec3;
use material_core::{Field, Library, MaterialError};

/// The factor of safety, the highest stress and what of the strength was left.
fn held(id: &str, dt: f64) -> Result<[f64; 3], MaterialError> {
    let (m, mesh) = (Library::builtin().get(id).unwrap().clone(), extrude_sized(&rect(10.0, 10.0), 40.0, 10.0, None));
    let mut s = Study::new(&mesh, &m, T);
    s.supports = vec![
        Support::Roller { face: name_where(&mesh, |x| x.z == 0.0) },
        Support::Roller { face: name_where(&mesh, |x| x.z == 40.0) },
        Support::Point { at: Vec3::ZERO, axes: [true, true, true] },
        Support::Point { at: Vec3::new(10.0, 0.0, 0.0), axes: [false, true, true] },
    ];
    s.loads = vec![Load::Temperature { delta: dt }];
    let r = run(&s).unwrap();
    let sigma = [Field::Young, Field::Expansion].map(|f| m.field(f).unwrap().value()).iter().product::<f64>() * dt.abs();
    assert!((r.worst.von_mises / sigma - 1.0).abs() < 1e-9, "{id} {dt}: {} for {sigma}", r.worst.von_mises);
    // Past yield is told by the same strength.
    let x = r.safety?;
    assert_eq!(r.outside_linear.is_some_and(|o| o.strain.is_some_and(|e| e.value > e.limit)), x.factor.unwrap() < 1.0, "{id} {dt}");
    Ok([x.factor.unwrap(), sigma, x.strength.value / m.field(Field::Yield).unwrap().value()])
}

#[test]
fn a_bar_held_at_both_ends_yields_where_its_hot_strength_says() {
    // Between two points (a, p) and (b, q) of the table: E alpha d = Sy (p + (q - p) (20 + d - a) / (b - a)).
    for (id, ea, sy, (a, p), (b, q)) in [
        ("steel-s235", 2.52, 235.0, (100.0, 1.0), (200.0, 0.807)),
        ("al-6061-t6", 68.9e3 * 23.6e-6, 276.0, (150.0, 0.91), (200.0, 0.79)),
        ("ss-304", 193e3 * 17.2e-6, 205.0, (20.0, 1.0), (100.0, 0.82)),
        ("bolt-8-8", 2.52, 640.0, (200.0, 0.935), (300.0, 0.903)),
    ] {
        let slope = (q - p) / (b - a);
        let d = sy * (p + slope * (20.0 - a)) / (ea - sy * slope);
        assert!((a..b).contains(&(20.0 + d)), "{id}: {d}");
        let [under, over] = [0.999, 1.001].map(|k| held(id, k * d).unwrap());
        println!("{id}: yields at {d:.3} K by hand, {:.1} C, {:.2} MPa, {:.4} of its strength left; factor {:.5} at 0.999 of it, {:.5} at 1.001; by its strength at room temperature {:.4}", 20.0 + d, ea * d, ea * d / sy, under[0], over[0], sy / (ea * d));
        let hand = |k: f64| sy * (p + slope * (20.0 + k * d - a)) / (ea * k * d);
        assert!(under[0] > 1.0 && over[0] < 1.0 && (under[0] / hand(0.999) - 1.0).abs() < 1e-9 && (over[0] / hand(1.001) - 1.0).abs() < 1e-9, "{under:?} {over:?}");
    }
}

#[test]
fn as_warm_as_the_seat_asked_at_the_tables_end_and_when_cold() {
    for (id, dt, k) in [("steel-s235", 80.0, 1.0), ("steel-s235", 180.0, 0.807), ("steel-s235", 230.0, 0.71), ("al-6061-t6", 80.0, 0.95), ("al-6061-t6", 180.0, 0.79), ("al-6061-t6", 230.0, 0.55), ("al-6061-t6", 280.0, 0.31), ("steel-s235", 580.0, 0.18)] {
        let [n, sigma, left] = held(id, dt).unwrap();
        println!("{id} +{dt} K: {sigma:.1} MPa, {left:.4} left, factor {n:.4}");
        assert!((left - k).abs() < 1e-12);
    }
    for (id, dt) in [("al-6061-t6", 281.0), ("steel-s235", 581.0), ("brass-c360", 81.0)] {
        let e = held(id, dt).unwrap_err();
        assert!(matches!(e, MaterialError::Hot { .. }), "{e}");
    }
    // Colder than made: as strong as at room temperature; brass 80 K up the same.
    for (id, dt) in [("al-6061-t6", -60.0), ("steel-s235", -60.0), ("brass-c360", 80.0)] {
        assert_eq!(held(id, dt).unwrap()[2], 1.0);
    }
}
