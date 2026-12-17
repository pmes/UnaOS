// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFEASUPPORTS (LEDGER SR1349): the cylinder a pin or a bearing names, fitted from the face's own nodes
//! (fea_core `cylinder`), and what it refuses.
//!
//! Reference: the fixtures' own construction. volmesh_core places every corner and mid-edge node of an arc's swept face
//! ON the true cylinder (SR1329; kirsch_graded.rs measures |r − 10| <= 1e-12 on the hole), so the fit must return the
//! drawn axis and radius with a deviation at the rounding level of the coordinates (about 1e-15 x the radius).
//! Refusals: a planar face (deviation infinity), the revolved cone (a 1 mm deviation), a face that is a cylinder over
//! PART of its nodes only (a test-built VolMesh naming a plane's triangles with the bore's Name), and a full cylinder
//! whose nodes are perturbed radially by 2 x Tol.lin (the deviation measured at that perturbation). The fewest nodes a
//! hole is meshed with (uniform mesh, far field past the hole) still fits.

mod bench;

use bench::{T, circle, cone_face, cone_ring, extrude_sized, hole_at, lines, mesh, name_where, quarter_annulus, two_hole_plate};
use fea_core::{FeaError, cylinder};
use geom_core::Vec3;
use sketch_core::Profile;

#[test]
fn cylinders_fit_to_rounding_and_everything_else_refuses_by_name() {
    println!("| face | nodes | radius | axis | point | deviation (mm) |");
    let mut worst = 0.0f64;
    let bar = extrude_sized(&Profile { outer: circle(0.0, 0.0, 5.0, 2.0 * std::f64::consts::PI, 0), holes: vec![] }, 50.0, 5.0, Some(4));
    let annulus = extrude_sized(
        &Profile { outer: circle(0.0, 0.0, 20.0, 2.0 * std::f64::consts::PI, 0), holes: vec![circle(0.0, 0.0, 10.0, -2.0 * std::f64::consts::PI, 1)] },
        10.0,
        5.0,
        Some(4),
    );
    let plate = extrude_sized(&two_hole_plate(), 5.0, 5.0, Some(4));
    let quarter = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let ring = cone_ring(5.0);
    let cases: Vec<(&str, &fea_core::VolMesh, fea_core::Ref, f64, Vec3, Vec3)> = vec![
        ("round bar side r 5", &bar, hole_at(&bar, 0.0, 0.0, 5.0), 5.0, Vec3::Z, Vec3::new(0.0, 0.0, 25.0)),
        ("annulus bore r 10", &annulus, hole_at(&annulus, 0.0, 0.0, 10.0), 10.0, Vec3::Z, Vec3::new(0.0, 0.0, 5.0)),
        ("annulus outside r 20", &annulus, hole_at(&annulus, 0.0, 0.0, 20.0), 20.0, Vec3::Z, Vec3::new(0.0, 0.0, 5.0)),
        ("plate hole 1", &plate, hole_at(&plate, 15.0, 15.0, 5.0), 5.0, Vec3::Z, Vec3::new(15.0, 15.0, 2.5)),
        ("plate hole 2", &plate, hole_at(&plate, 45.0, 15.0, 5.0), 5.0, Vec3::Z, Vec3::new(45.0, 15.0, 2.5)),
        ("quarter annulus bore", &quarter, hole_at(&quarter, 0.0, 0.0, 10.0), 10.0, Vec3::Z, Vec3::new(0.0, 0.0, 5.0)),
        (
            "revolved inner cylinder",
            &ring,
            name_where(&ring, |x| ((x.x * x.x + x.z * x.z).sqrt() - 5.0).abs() <= 1e-9),
            5.0,
            Vec3::Y,
            Vec3::new(0.0, 5.0, 0.0),
        ),
    ];
    for (label, m, face, r, axis, point) in &cases {
        let c = cylinder(m, face, T).unwrap_or_else(|e| panic!("{label}: {e}"));
        let n = m.boundary.iter().filter(|b| b.face == bench::id_of(m, face)).count();
        println!(
            "| {} | {} tris | {:.15} | ({}, {}, {}) | ({:.12}, {:.12}, {:.12}) | {:.2e} |",
            label, n, c.radius, c.axis.x, c.axis.y, c.axis.z, c.point.x, c.point.y, c.point.z, c.deviation
        );
        assert_eq!(c.axis, *axis, "{label}: the axis snaps to the drawn one");
        assert!((c.radius - r).abs() <= PIN_FIT * r, "{label}: radius {}", c.radius);
        // `point` is the foot of the face nodes' mean on the axis: on the drawn axis line.
        let d = c.point - *point;
        assert!((d - *axis * axis.dot(d)).mag() <= PIN_FIT * 50.0, "{label}: point {:?}", c.point);
        worst = worst.max(c.deviation / r);
    }
    println!("largest deviation / radius over the fixtures: {:.2e} (pinned {:.0e})", worst, PIN_FIT);
    assert!(worst <= PIN_FIT);

    // A planar face: deviation infinity. The cap fails the fit's later guards too; the quarter annulus's y = 0 face does
    // not (without the planarity test first it fits a cylinder of radius 1.9e16 with zero deviation, measured in the
    // arc's probe), so it is the one that holds planarity-first (the go-red).
    let cap = name_where(&plate, |x| x.z == 0.0);
    let e = cylinder(&plate, &cap, T).unwrap_err();
    println!("plane: {}", e);
    assert!(matches!(e, FeaError::NotCylindrical { deviation, .. } if deviation == f64::INFINITY));
    let side = name_where(&quarter, |x| x.y.abs() <= 1e-9);
    let e = cylinder(&quarter, &side, T).unwrap_err();
    println!("plane (quarter annulus y = 0): {}", e);
    assert!(matches!(e, FeaError::NotCylindrical { deviation, .. } if deviation == f64::INFINITY));
    // The cone: about 1 mm off any cylinder (the probe measured 1.00).
    let cone = cone_face(&ring);
    let e = cylinder(&ring, &cone, T).unwrap_err();
    println!("cone: {}", e);
    match e {
        FeaError::NotCylindrical { face: name, item: "face", deviation, .. } => {
            assert_eq!(name, cone);
            assert!((deviation - PIN_CONE).abs() <= 1e-6, "cone deviation {deviation}");
        }
        other => panic!("{other:?}"),
    }
    // No face.
    let ghost = bench::ghost_of(&cap);
    assert_eq!(cylinder(&plate, &ghost, T).unwrap_err(), FeaError::NoSuchFace { face: ghost.clone(), item: "face", index: 0, why: fea_core::NameRefusal::NoSuch { kind: fea_core::RefKind::Face } });
}

/// Condition 3 of the seat's MEASURE: a face that is a cylinder over part of its nodes only, and a cylinder perturbed by
/// 2 x Tol.lin, refuse; the fewest-node hole the mesher makes still fits.
#[test]
fn a_partly_cylindrical_face_and_a_perturbed_one_refuse_and_a_coarse_hole_fits() {
    // Part cylinder: the quarter annulus with the y = 0 plane's triangles renamed to the bore's Name.
    let mut q = mesh(&quarter_annulus(10.0, 20.0), 10.0, 5.0);
    let bore = hole_at(&q, 0.0, 0.0, 10.0);
    let plane = name_where(&q, |x| x.y.abs() <= 1e-9);
    let (plane_id, bore_id) = (bench::id_of(&q, &plane), bench::id_of(&q, &bore));
    for b in q.boundary.iter_mut() {
        if b.face == plane_id {
            b.face = bore_id;
        }
    }
    let e = cylinder(&q, &bore, T).unwrap_err();
    println!("bore + the y = 0 plane under one Name: {}", e);
    match e {
        FeaError::NotCylindrical { deviation, .. } => assert!(deviation.is_finite() && deviation > 1.0, "{deviation}"),
        other => panic!("{other:?}"),
    }
    // A full cylinder with every face node moved radially by +/- 2 Tol.lin (alternating by node index).
    let mut bar = extrude_sized(&Profile { outer: circle(0.0, 0.0, 5.0, 2.0 * std::f64::consts::PI, 0), holes: vec![] }, 50.0, 5.0, Some(4));
    let side = hole_at(&bar, 0.0, 0.0, 5.0);
    let side_id = bench::id_of(&bar, &side);
    let mut ids: Vec<usize> = bar.boundary.iter().filter(|b| b.face == side_id).flat_map(|b| b.nodes.iter().map(|&i| i as usize)).collect();
    ids.sort();
    ids.dedup();
    let dr = 2.0 * T.lin;
    for (k, &i) in ids.iter().enumerate() {
        let x = bar.nodes[i];
        let rho = (x.x * x.x + x.y * x.y).sqrt();
        let s = if k % 2 == 0 { 1.0 } else { -1.0 };
        bar.nodes[i] = Vec3::new(x.x * (rho + s * dr) / rho, x.y * (rho + s * dr) / rho, x.z);
    }
    let e = cylinder(&bar, &side, T).unwrap_err();
    println!("side perturbed by +/- 2 Tol.lin: {}", e);
    match e {
        FeaError::NotCylindrical { deviation, .. } => {
            assert!(deviation > T.lin && deviation <= 2.0 * dr, "{deviation}");
            assert!((deviation - PIN_PERTURBED).abs() <= 1e-9, "perturbed deviation {deviation}");
        }
        other => panic!("{other:?}"),
    }
    // The coarsest hole: a 60 x 40 x 2 plate with a hole r 8 at the coarsest uniform far field the mesher accepts for it
    // (6.28 = r times 45 degrees, MAX_ARC_STEP; 40 refuses MeshTooCoarse with max_h 6.283).
    let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (0.0, 40.0)]), holes: vec![circle(30.0, 20.0, 8.0, -2.0 * std::f64::consts::PI, 4)] };
    let m = mesh(&p, 2.0, 6.28);
    let hole = hole_at(&m, 30.0, 20.0, 8.0);
    let hole_id = bench::id_of(&m, &hole);
    let mut nodes: Vec<u32> = m.boundary.iter().filter(|b| b.face == hole_id).flat_map(|b| b.nodes).collect();
    nodes.sort();
    nodes.dedup();
    let c = cylinder(&m, &hole, T).unwrap();
    println!("coarsest hole: {} nodes ({} triangles), radius {:.15}, deviation {:.2e}", nodes.len(), m.boundary.iter().filter(|b| b.face == hole_id).count(), c.radius, c.deviation);
    assert_eq!(nodes.len(), PIN_COARSE_NODES);
    assert!(c.deviation <= PIN_FIT * 8.0 && (c.radius - 8.0).abs() <= PIN_FIT * 8.0);
}

/// Measured deviation / radius over the fixtures (printed), pinned with margin.
const PIN_FIT: f64 = 1e-13;
/// The revolved cone's deviation from its best cylinder (mm, measured; the probe at the cut read 1.00).
const PIN_CONE: f64 = 1.0;
/// The perturbed side's deviation (mm, measured).
const PIN_PERTURBED: f64 = 2.0226008601298417e-6;
/// The coarsest hole's node count (corners and mids, measured).
const PIN_COARSE_NODES: usize = 60;
