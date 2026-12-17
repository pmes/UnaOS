//! VUGVOLMESH (SR1329): every unsupported input refuses by name (never a wrong number, never a panic), and the
//! inputs at the edge of what is supported mesh.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{OpKind, Role};
use common::*;
use std::f64::consts::{PI, TAU};
use volmesh_core::{Entity, EntityId, Frame, MeshParams, Profile, Refusal, Sweep, Vec2, Vec3, mesh_body, mesh_sweep, triangulate};

fn params(h: f64) -> MeshParams {
    MeshParams { h, max_elements: 2_000_000 }
}

fn tri2(p: &Profile, h: f64) -> Result<volmesh_core::Tri2, Refusal> {
    triangulate(p, h, 1_000_000, T)
}

#[test]
fn profile_refusals_name_what_and_where() {
    // An open loop: the third edge stops 0.5 short.
    let mut open = lines(&rect(0.0, 0.0, 10.0, 10.0));
    if let PEdge::Line { to, .. } = &mut open.edges[2] {
        *to = Vec2::new(0.5, 10.0);
    }
    let r = tri2(&Profile { outer: open, holes: vec![] }, 2.0);
    assert!(matches!(r, Err(Refusal::OpenLoop { loop_: 0, segment: 2, gap }) if (gap - 0.5).abs() < 1e-12), "{r:?}");
    // A degenerate segment.
    let mut deg = lines(&rect(0.0, 0.0, 10.0, 10.0));
    deg.edges.insert(1, PEdge::Line { from: Vec2::new(10.0, 0.0), to: Vec2::new(10.0, 0.0), src: EntityId(7) });
    assert_eq!(tri2(&Profile { outer: deg, holes: vec![] }, 2.0).unwrap_err(), Refusal::DegenerateSegment { loop_: 0, segment: 1 });
    // An empty loop.
    assert_eq!(tri2(&Profile { outer: PLoop { edges: vec![], area: 0.0 }, holes: vec![] }, 2.0).unwrap_err(), Refusal::EmptyProfile);
    // A bow-tie: segments 0 and 2 cross (its corners are 63 degrees or wider, so the crossing is what refuses).
    let bow = Profile { outer: lines(&[(0.0, 0.0), (20.0, 10.0), (20.0, 0.0), (0.0, 10.0)]), holes: vec![] };
    assert_eq!(tri2(&bow, 2.0).unwrap_err(), Refusal::SelfIntersection { a: (0, 0), b: (0, 2) });
    // A clockwise outer loop.
    let mut cw = rect(0.0, 0.0, 10.0, 10.0);
    cw.reverse();
    assert_eq!(tri2(&Profile { outer: lines(&cw), holes: vec![] }, 2.0).unwrap_err(), Refusal::Orientation { loop_: 0 });
    // A hole outside the outer loop.
    let out = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![circle(30.0, 30.0, 2.0, -TAU, 5)] };
    assert_eq!(tri2(&out, 1.0).unwrap_err(), Refusal::HoleOutside { hole: 1 });
    // A 30 degree corner at the start of segment 1 (the vertex (10, 0)).
    let sharp = Profile { outer: lines(&[(0.0, 0.0), (10.0, 0.0), (0.0, 10.0 * (PI / 6.0).tan())]), holes: vec![] };
    let r = tri2(&sharp, 2.0);
    assert!(matches!(r, Err(Refusal::SharpCorner { loop_: 0, vertex: 1, degrees }) if (degrees - 30.0).abs() < 1e-9), "{r:?}");
    // h and the budget.
    let sq = Profile { outer: lines(&rect(0.0, 0.0, 10.0, 10.0)), holes: vec![] };
    for h in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(tri2(&sq, h).unwrap_err(), Refusal::BadParam("h"));
    }
    assert_eq!(triangulate(&sq, 1.0, 0, T).unwrap_err(), Refusal::BadParam("budget"));
}

/// MeshTooCoarse names the hole's sketch entity (a plate hole of radius 8 at h 7.5: 7 pieces of 51 degrees) and the
/// revolve's sweep (the wall revolved at h 20: 7 layers of 51 degrees); max_h (r phi over the fewest 45 degree
/// pieces) passes, and h 7 (8 pieces of exactly 45 degrees) passes too.
#[test]
fn mesh_too_coarse_names_the_entity() {
    let p = Profile { outer: lines(&rect(0.0, 0.0, 60.0, 40.0)), holes: vec![circle(30.0, 20.0, 8.0, -TAU, 9)] };
    let r = tri2(&p, 7.5);
    let Err(Refusal::MeshTooCoarse { entity, h, max_h }) = r else { panic!("{r:?}") };
    assert_eq!(entity, Entity::Segment { loop_: 1, segment: 0, src: EntityId(9) });
    assert_eq!(h, 7.5);
    assert!((max_h - 2.0 * PI).abs() < 1e-12, "{max_h}");
    assert!(tri2(&p, max_h).is_ok());
    assert!(tri2(&p, 7.0).is_ok());
    let w = wall();
    let r = mesh_sweep(&revolve_y(&w, TAU), &params(20.0), T);
    let Err(Refusal::MeshTooCoarse { entity: Entity::Sweep, max_h, .. }) = r else { panic!("{r:?}") };
    assert!((max_h - 20.0 * TAU / 8.0).abs() < 1e-12);
}

/// TooLarge from the estimate, before anything per element exists: a 1e-4 h on the bar (about 3e14 elements).
#[test]
fn too_large_refuses_with_its_count() {
    let b = bar();
    let r = mesh_sweep(&extrude_z(&b, 100.0), &MeshParams { h: 1e-4, max_elements: 1_000_000 }, T);
    let Err(Refusal::TooLarge { elements, budget }) = r else { panic!("{r:?}") };
    println!("bar at h 1e-4: estimate {elements} elements against {budget}");
    assert_eq!(budget, 1_000_000);
    assert!(elements > 1e14 as u64);
    assert!(matches!(triangulate(&b, 1e-4, 1000, T), Err(Refusal::TooLarge { budget: 1000, .. })));
}

/// brep_core's own refusals for the replayed sweep come back by name: a profile across the axis, an arc touching
/// the axis inside its sweep, an arc extruded off its normal.
#[test]
fn brep_refusals_come_back_by_name() {
    let across = Profile { outer: lines(&rect(-5.0, 0.0, 5.0, 10.0)), holes: vec![] };
    assert_eq!(
        mesh_sweep(&revolve_y(&across, TAU), &params(2.0), T).unwrap_err(),
        Refusal::Brep(brep_core::Refusal::ProfileCrossesAxis)
    );
    let touching = Profile { outer: circle(5.0, 0.0, 5.0, TAU, 0), holes: vec![] };
    assert_eq!(
        mesh_sweep(&revolve_y(&touching, TAU), &params(2.0), T).unwrap_err(),
        Refusal::Brep(brep_core::Refusal::Unsupported("arc touching the axis inside its sweep"))
    );
    let disc = Profile { outer: circle(0.0, 0.0, 5.0, TAU, 0), holes: vec![] };
    let oblique = Sweep::Extrude { profile: &disc, frame: Frame::WORLD, dir: Vec3::new(1.0, 0.0, 1.0), length: 10.0 };
    assert_eq!(mesh_sweep(&oblique, &params(2.0), T).unwrap_err(), Refusal::Brep(brep_core::Refusal::ObliqueArc));
    let bad = Sweep::Extrude { profile: &disc, frame: Frame::WORLD, dir: Vec3::ZERO, length: 10.0 };
    assert_eq!(mesh_sweep(&bad, &params(2.0), T).unwrap_err(), Refusal::BadParam("extrude direction"));
    assert_eq!(mesh_sweep(&revolve_y(&disc, 0.0), &params(2.0), T).unwrap_err(), Refusal::BadParam("revolve angle"));
}

/// A profile touching the axis at ONE vertex (a kite with a corner on the axis) is handled: its prisms collapse
/// onto the one axis node, the mesh conforms, every corner tetrahedron is positive and the volume is within the
/// quadratic-geometry bound of brep's (measured 1.3e-6 at h 2, pinned at 1e-5).
#[test]
fn a_vertex_on_the_axis_is_collapsed_and_conforms() {
    let kite = Profile { outer: lines(&[(0.0, 0.0), (8.0, -6.0), (12.0, 0.0), (8.0, 6.0)]), holes: vec![] };
    let m = mesh_sweep(&revolve_y(&kite, TAU), &params(2.0), T).unwrap();
    conformity(&m.mesh).unwrap();
    assert!(all_positive(&m.mesh));
    let st = m.stats();
    println!("kite revolved: {st}; volume rel {:e}", rel(st.volume, st.body_volume));
    assert!(rel(st.volume, st.body_volume) < 1e-5);
}

/// MEASURE condition (b): two curves closer than an arc's sagitta at h refuse Crowded naming both; a smaller h (the
/// remedy the refusal's doc names) meshes. An outer circle r 10 (42 pieces at h 1.5, sagitta 0.028) and a hole r 2
/// whose rim comes within 0.01 of it, placed under the middle of an outer piece.
#[test]
fn crowded_curves_refuse_and_a_smaller_h_meshes() {
    let th = PI / 42.0;
    let c = Vec2::new(7.99 * th.cos(), 7.99 * th.sin());
    let p = Profile { outer: circle(0.0, 0.0, 10.0, TAU, 0), holes: vec![circle(c.x, c.y, 2.0, -TAU, 1)] };
    let r = tri2(&p, 1.5);
    let Err(Refusal::Crowded { a, b }) = r else { panic!("{r:?}") };
    let mut ab = [a, b];
    ab.sort();
    assert_eq!(ab, [(0, 0), (1, 0)]);
    let m = tri2(&p, 0.5).unwrap();
    println!("crowded profile at h 0.5: {} triangles, min angle {:.2}", m.tris.len(), m.min_angle_deg);
    assert!(m.min_angle_deg >= volmesh_core::MIN_ANGLE_DEG);
}

fn bar_body(len: f64) -> (Profile, brep_core::Brep) {
    let p = bar();
    let b = brep_core::extrude(&p, &Frame::WORLD, Vec3::Z, len, T).unwrap();
    (p, b)
}

/// mesh_body: the plain extruded bar takes the swept road; VUGVOLGENERAL (SR1341): the bar with one edge filleted, the
/// bar minus a through hole and a body of another sweep (a longer bar, its end cap not this sweep's) are not this sweep
/// (`NotSwept` is still what `check_ops` / `check_names` report) and now take the GENERAL road and mesh (the fillet and
/// the hole, r 2, under the curvature rule at 4 per quarter turn; tests/general.rs holds the general meshes to closed
/// forms).
#[test]
fn not_swept_names_the_fillet_face_and_the_boolean_edge() {
    use volmesh_core::{BodyMesh, SizeField, mesh_body_sized};
    let q4 = SizeField { per_quarter_turn: Some(4), faces: vec![], grade: 1.3 };
    let (p, b) = bar_body(30.0);
    let s = extrude_z(&p, 30.0);
    assert!(matches!(mesh_body(&b, &s, &params(5.0), T), Ok(BodyMesh::Swept(_))));
    let edge = b.edges.iter().find(|e| e.name.role == Role::Sweep).unwrap().id;
    let filleted = brep_core::fillet(&b, &[edge], 2.0, T).unwrap();
    let Ok(BodyMesh::General(g)) = mesh_body_sized(&filleted, &s, &params(5.0), &q4, T) else { panic!("filleted") };
    assert!(g.mesh.boundary.iter().any(|t| g.mesh.body.faces.iter().any(|f| f.id == t.face && f.name.op == OpKind::Fillet)), "the fillet face is meshed and named");
    let hole = Profile { outer: circle(5.0, 5.0, 2.0, TAU, 0), holes: vec![] };
    let cyl = brep_core::extrude(&hole, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, -5.0)), Vec3::Z, 40.0, T).unwrap();
    let cut = brep_core::difference(&b, &cyl, T).unwrap();
    assert!(cut.edges.iter().any(|e| e.name.op == OpKind::Boolean), "a section edge");
    let r = mesh_body_sized(&cut, &s, &params(5.0), &q4, T);
    assert!(matches!(r, Ok(BodyMesh::General(_))), "{:?}", r.err());
    let (_, longer) = bar_body(50.0);
    let Ok(BodyMesh::General(g)) = mesh_body(&longer, &s, &params(5.0), T) else { panic!("longer") };
    assert!((g.stats.volume - 5000.0).abs() < 1e-9, "the longer bar's own volume, {}", g.stats.volume);
}
