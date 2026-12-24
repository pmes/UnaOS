//! VUGVOLGENERAL (SR1341): every way the general road says no, each reached by a real body, with the Display a face shows.
//! The TooLarge-before-allocating test is tests/general_budget.rs, alone in its binary (a process-wide allocator).

mod bodies;
mod common;
use bodies::*;
use brep_core::Role;
use volmesh_core::{
    Entity, FaceSize, MeshParams, Name, OpKind, Refusal, SizeField, SurfaceKind, mesh_general, mesh_general_rounds,
};

fn params(h: f64) -> MeshParams {
    MeshParams { h, max_elements: 2_000_000 }
}

#[test]
fn bodies_outside_the_road_refuse_by_name() {
    // Two solids.
    let r = mesh_general(&disjoint(), &params(5.0), &SizeField::new(), T);
    assert_eq!(r.clone().unwrap_err(), Refusal::MultipleSolids { solids: 2 });
    println!("{}", r.unwrap_err());
    // No solid.
    assert_eq!(mesh_general(&brep_core::Brep::new(), &params(5.0), &SizeField::new(), T).unwrap_err(), Refusal::EmptyBody);
    // A whole ball: a sphere face reaching both its poles (VOLMESH-SPHERE, SR1566: one reaching one pole is taken), and
    // the refusal says what to do.
    let ball = brep_core::primitives::sphere(5.0, T).unwrap();
    let r = mesh_general(&ball, &params(3.0), &SizeField::new(), T);
    let Err(e @ Refusal::UnsupportedSurface { kind: SurfaceKind::Sphere, face }) = r else { panic!("{r:?}") };
    assert!(ball.faces.iter().any(|f| f.id == face));
    println!("{e}");
    assert!(e.to_string().ends_with("sphere patches that reach at most one of their two poles; cut a whole ball in two with a plane and study one half"), "{e}");
}

/// Face corners are read before edge dihedrals, so each is reached on its own body: a prism whose profile has a 30
/// degree corner refuses SharpFaceCorner at its cap; a square extruded obliquely (dir (1.25, 0, 1): every face corner at
/// least 38.7 degrees) refuses SharpEdge where a cap meets a side at 38.7 degrees. VOLMESH-SHARP-KEYWAY (SR1570), old ->
/// new: 50 -> 30 degrees and 73.3 -> 55.0 degrees (corners from 36 and edges from 60 taken); SHARP-40 (SR1715): 55.0 -> 38.7 (from 40).
#[test]
fn sharp_corners_and_edges_refuse_by_name() {
    let t = (30.0f64).to_radians();
    let wedge = volmesh_core::Profile { outer: common::lines(&[(0.0, 0.0), (10.0, 0.0), (10.0 * t.cos(), 10.0 * t.sin())]), holes: vec![] };
    let b = extrude(&wedge, 0.0, 5.0);
    let r = mesh_general(&b, &params(2.0), &SizeField::new(), T);
    let Err(e @ Refusal::SharpFaceCorner { degrees, .. }) = r else { panic!("{r:?}") };
    assert!((degrees - 30.0).abs() < 1e-6, "{degrees}");
    println!("{e}");
    let sq = rect(0.0, 0.0, 10.0, 10.0);
    let ob = brep_core::extrude(&sq, &volmesh_core::Frame::WORLD, volmesh_core::Vec3::new(1.25, 0.0, 1.0), 10.0, T).unwrap();
    let r = mesh_general(&ob, &params(2.0), &SizeField::new(), T);
    let Err(e @ Refusal::SharpEdge { edge, degrees }) = r else { panic!("{r:?}") };
    let want = (1.0f64 / 1.25).atan().to_degrees();
    assert!((degrees - want).abs() < 1e-6, "{degrees} vs {want}");
    assert!(ob.edges.iter().any(|x| x.id == edge));
    println!("{e}");
}

/// The size field: a circle coarser than 45 degrees per piece without the curvature rule refuses MeshTooCoarse naming
/// the brep edge (r 5 at h 5: pi / 4 x 5 = 3.93 passes); a face size naming no face; a size under Tol.lin; bad params.
#[test]
fn size_field_refusals_name_what() {
    let b = plate_hole();
    let r = mesh_general(&b, &params(5.0), &SizeField::new(), T);
    let Err(e @ Refusal::MeshTooCoarse { entity: Entity::Edge { id }, max_h, .. }) = r else { panic!("{r:?}") };
    assert!(b.edges.iter().any(|x| x.id == id && matches!(x.curve, brep_core::Curve::Circle { .. })));
    assert!((max_h - 5.0 * std::f64::consts::FRAC_PI_4).abs() < 1e-12);
    println!("{e}");
    let missing = Name { op: OpKind::Extrude, role: Role::Side, a: 0, b: 99 };
    let f = SizeField { per_quarter_turn: Some(4), faces: vec![FaceSize { face: volmesh_core::Ref::Name(missing), h: 1.0 }], grade: 1.3 };
    assert_eq!(mesh_general(&b, &params(5.0), &f, T).unwrap_err(), Refusal::NoSuchFace { face: volmesh_core::Ref::Name(missing), why: volmesh_core::NameRefusal::NoSuch { kind: volmesh_core::RefKind::Face } });
    let tiny = SizeField { per_quarter_turn: None, faces: vec![FaceSize { face: volmesh_core::Ref::Name(b.faces[0].name), h: 5e-7 }], grade: 1.3 };
    assert_eq!(mesh_general(&bar(), &params(5.0), &tiny, T).unwrap_err(), Refusal::SizeBelowTol { size: 5e-7 });
    for (h, budget, grade, what) in [(0.0, 10, 1.3, "h"), (5.0, 0, 1.3, "budget"), (5.0, 10, 1.0, "grade")] {
        let f = SizeField { per_quarter_turn: None, faces: vec![], grade };
        assert_eq!(mesh_general(&bar(), &MeshParams { h, max_elements: budget }, &f, T).unwrap_err(), Refusal::BadParam(what));
    }
}

/// TERMINATION: the round bound is reached and refused by name. The thin wall needs two protection rounds (its faces
/// one millimetre apart under a far field of five); allowed one, it refuses NotConforming naming where it failed.
#[test]
fn the_round_bound_refuses_not_conforming() {
    let b = thin();
    let r = mesh_general_rounds(&b, &params(5.0), &SizeField::new(), 1, T);
    let Err(e @ Refusal::NotConforming { rounds: 1, at, check, times: 1 }) = r else { panic!("{r:?}") };
    assert!(at.z >= -1e-9 && at.z <= 1.0 + 1e-9, "{at:?}");
    assert!(check.starts_with("protection"), "{check}");
    println!("{e}");
    // VOLMESH-FORECAST (SR1542), old -> new words: "...; last at (x, y, z)" -> "...; it never settled near (x, y, z),
    // where the <check> check failed in <n> of them".
    assert!(e.to_string().contains("it never settled near (") && e.to_string().contains("check failed in 1 of them"), "{e}");
    assert!(mesh_general_rounds(&b, &params(5.0), &SizeField::new(), 8, T).is_ok());
}
