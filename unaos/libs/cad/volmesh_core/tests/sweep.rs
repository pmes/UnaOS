//! VUGVOLMESH (SR1329): swept meshes of the benchmark bodies the analysis arcs will use, against closed forms.
//!
//! References, each derived in the comment of the function that uses it:
//! - brep_core's closed-form volume and area of the replayed body (its own tests hold them to 1e-9);
//! - the closed form of the QUADRATIC geometry: an extruded arc piece leaves the parabola through its ends and
//!   angular midpoint (each element's section depends on one barycentric coordinate), so the mesh's section is the
//!   exact region minus (counter-clockwise arc) / plus (clockwise arc) each piece's circular-minus-parabolic segment;
//!   a revolve of axis-parallel / axis-normal segments leaves at every height the parabolic m-gon (a side triangle's
//!   six nodes share one radius, so its xy is the quadratic interpolant in the angle alone), area
//!   m (R^2 sin(dth) / 2 + 2/3 chord sagitta), dth = 2 pi / m. The side surfaces are parabolic cylinders whose area is
//!   the parabola's arc length (closed form) times the height.

mod common;
use brep_core::{Brep, Role};
use common::*;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;
use volmesh_core::{EntityId, MeshParams, Profile, Sweep, SweptMesh, Vec2, Vec3, mesh_sweep, t6_area};

fn replay(s: &Sweep) -> Brep {
    match *s {
        Sweep::Extrude { profile, frame, dir, length } => brep_core::extrude(profile, &frame, dir, length, T).unwrap(),
        Sweep::Revolve { profile, frame, axis_o, axis_d, angle } => {
            brep_core::revolve(profile, &frame, axis_o, axis_d, angle, T).unwrap()
        }
    }
}

/// What a face of a fixture should measure: by role for the caps, by the profile segment's sketch entity for a side.
#[derive(Clone, Copy)]
#[allow(dead_code)]
enum FaceKey {
    Cap(Role),
    Side(u32),
}

/// (the quadratic-geometry closed form, whether it is exact for the 9-point area rule (a flat face), the exact
/// face area). A flat face is held at 1e-12; a curved one at 1e-5, the 9-point rule's measured error on a 6-node
/// patch of a parabolic cylinder (worst 2.9e-6 at 45 degree pieces, falling as h^4).
type Expect = (f64, bool, f64);

struct Run {
    h: f64,
    err: f64,
    line: String,
}

fn mesh(s: &Sweep, h: f64) -> (SweptMesh, f64) {
    let t0 = Instant::now();
    let m = mesh_sweep(s, &MeshParams { h, max_elements: 5_000_000 }, T).unwrap();
    (m, t0.elapsed().as_secs_f64() * 1e3)
}

/// Mesh `s` at each h and check: conformity (the test's own face map), every corner tetrahedron positive by
/// orient3d, every name on the test's own replay (one face, the same Name, every node on its surface), the volume
/// against `vol_pred` (the quadratic closed form) at `vol_tol` and the convergence to brep's exact volume at rate
/// >= `min_rate` (None for a straight body, whose error is rounding), each face's area against its expectation, the
/// total area against brep's; prints the table rows the analysis arcs size their meshes from.
#[allow(clippy::too_many_arguments)]
fn study(
    name: &str,
    s: &Sweep,
    hs: &[f64],
    exact_volume: f64,
    vol_pred: &dyn Fn(&SweptMesh, f64) -> f64,
    vol_tol: f64,
    min_rate: Option<f64>,
    faces: &dyn Fn(FaceKey, &SweptMesh, f64) -> Option<Expect>,
) -> Vec<Run> {
    let body = replay(s);
    let body_area = brep_core::area(&body).unwrap();
    let mut runs = Vec::new();
    for (i, &h) in hs.iter().enumerate() {
        let (m, ms) = mesh(s, h);
        let st = m.stats();
        println!("{name} h {h}: {st}");
        let (twice, once) = conformity(&m.mesh).unwrap();
        assert!(all_positive(&m.mesh), "{name}: a corner tetrahedron is not positive");
        assert!(twice > 0 && once == m.mesh.boundary.len());
        // Names on the test's own replay.
        for b in &m.mesh.boundary {
            let hits: Vec<_> = body.faces.iter().filter(|f| f.id == b.face).collect();
            assert_eq!(hits.len(), 1, "{name}: face Id");
            let tagged = m.mesh.body.faces.iter().find(|f| f.id == b.face).expect("tagged on the mesh's body");
            assert_eq!(hits[0].name, tagged.name, "{name}: Name");
            assert_eq!(body.faces.iter().filter(|f| f.name == tagged.name).count(), 1, "{name}: Name not unique");
            for &n in &b.nodes {
                assert!(hits[0].surface.distance(m.mesh.nodes[n as usize]) <= 1e-9, "{name}: node off its face");
            }
        }
        // Volume.
        let pred = vol_pred(&m, h);
        let v = st.volume;
        assert!(rel(st.body_volume, exact_volume) < 1e-9, "{name}: brep volume {}", st.body_volume);
        println!("  volume T10 {v} vs quadratic closed form {pred} (rel {:e}); vs exact {exact_volume} (rel {:e}); linear {}", rel(v, pred), rel(v, exact_volume), st.volume_linear);
        assert!(rel(v, pred) < vol_tol, "{name}: volume rel {:e}", rel(v, pred));
        // Face areas, summed per face Id.
        let mut area: BTreeMap<u64, (f64, Option<EntityId>, Role)> = BTreeMap::new();
        for b in &m.mesh.boundary {
            let x: [Vec3; 6] = std::array::from_fn(|k| m.mesh.nodes[b.nodes[k] as usize]);
            let role = m.mesh.body.faces.iter().find(|f| f.id == b.face).unwrap().name.role;
            let e = area.entry(b.face.0).or_insert((0.0, b.src, role));
            e.0 += t6_area(&x);
        }
        let mut total = 0.0;
        for (_, (a, src, role)) in &area {
            total += a;
            let key = match src {
                Some(EntityId(e)) => FaceKey::Side(*e),
                None => FaceKey::Cap(*role),
            };
            let Some((pa, flat, ea)) = faces(key, &m, h) else { continue };
            let r = rel(*a, pa);
            println!("  face {:?}: area {a} vs quadratic closed form {pa} (rel {r:e}, flat {flat}); exact {ea} (rel {:e})", src.map(|e| e.0), rel(*a, ea));
            assert!(r < if flat { 1e-12 } else { 1e-5 }, "{name}: face area rel {r:e}");
        }
        println!("  total area {total} vs brep {body_area} (rel {:e})", rel(total, body_area));
        let err = rel(v, exact_volume);
        let line = format!(
            "| {name} | {h} | {} | {} | {:.2} | {:.2} | {:.2} | {:.3e} | {:.1} |",
            st.nodes, st.elements, st.min_angle_2d_deg, st.min_dihedral_deg, st.max_dihedral_deg, err, ms
        );
        runs.push(Run { h, err, line });
        if i == 0 {
            // Determinism: the same input again, the same bits.
            let (m2, _) = mesh(s, h);
            assert_eq!(m.mesh.tets, m2.mesh.tets);
            assert_eq!(m.mesh.boundary, m2.mesh.boundary);
            assert!(m.mesh.nodes.iter().zip(&m2.mesh.nodes).all(|(a, b)| {
                a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() && a.z.to_bits() == b.z.to_bits()
            }));
        }
        assert!(st.min_angle_2d_deg >= volmesh_core::MIN_ANGLE_DEG);
        // The measured dihedral floor over every fixture and h (6.01 deg: the stepped shaft at h 1.965, its prisms
        // collapsed onto the axis), pinned below it.
        assert!(st.min_dihedral_deg > 5.0 && st.max_dihedral_deg < 175.0, "{name}: dihedral {} / {}", st.min_dihedral_deg, st.max_dihedral_deg);
    }
    if let Some(min_rate) = min_rate {
        for w in runs.windows(2) {
            let rate = (w[0].err / w[1].err).log2();
            println!("  {name}: h {} -> {}: volume error {:e} -> {:e}, observed rate {rate:.3}", w[0].h, w[1].h, w[0].err, w[1].err);
            assert!(rate >= min_rate, "{name}: rate {rate}");
        }
    }
    for r in &runs {
        println!("TABLE {}", r.line);
    }
    runs
}

fn quad_area_of(m: &SweptMesh, exact: f64, p: &Profile) -> f64 {
    quadratic_area(exact, &m.plane, p)
}

/// The arc length of the 2D quadratic boundary on segment `seg` of loop `li` (sum over its pieces).
fn parabolic_length(m: &SweptMesh, p: &Profile, li: u32, seg: u32) -> f64 {
    let l = if li == 0 { &p.outer } else { &p.holes[li as usize - 1] };
    let brep_core::sketch_core::Edge::Arc { arc, .. } = l.edges[seg as usize] else { panic!("not an arc") };
    m.plane.boundary.iter().filter(|e| e.loop_ == li && e.segment == seg).map(|e| parabola_length(arc.radius, (e.t1 - e.t0).abs())).sum()
}

/// The cantilever bar 100 x 10 x 10 (straight): T10 volume = brep's 10000 to 1e-12 relative (measured ~1e-15), every
/// face area to 1e-12.
#[test]
fn cantilever_bar() {
    let p = bar();
    let s = extrude_z(&p, 100.0);
    let faces = |k: FaceKey, _: &SweptMesh, _: f64| -> Option<Expect> {
        Some(match k {
            FaceKey::Cap(_) => (100.0, true, 100.0),
            FaceKey::Side(_) => (1000.0, true, 1000.0),
        })
    };
    let runs = study("cantilever bar", &s, &[5.0, 2.5, 1.25], 1e4, &|_, _| 1e4, 1e-12, None, &faces);
    let (m, _) = mesh(&s, 2.5);
    assert!(rel(m.stats().volume_linear, 1e4) < 1e-12);
    assert!(runs.iter().all(|r| r.err < 1e-12));
}

/// The plate with a hole, quarter model (100 x 100, r 10 quarter hole, thickness 2): volume = 2 x the quadratic
/// section to 1e-12; caps and flat sides to 1e-12; the hole's face (a parabolic cylinder, 2 x parabola length) to
/// the area rule's error; volume error against the exact body converging at rate >= 3.5 (theory 4).
#[test]
fn plate_with_a_hole_quarter_model() {
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let exact_a = 1e4 - 25.0 * PI;
    let pp = p.clone();
    let vol = move |m: &SweptMesh, _: f64| 2.0 * quad_area_of(m, exact_a, &pp);
    let pq = p.clone();
    let faces = move |k: FaceKey, m: &SweptMesh, _: f64| -> Option<Expect> {
        Some(match k {
            FaceKey::Cap(_) => (quad_area_of(m, exact_a, &pq), true, exact_a),
            FaceKey::Side(0) | FaceKey::Side(3) => (180.0, true, 180.0),
            FaceKey::Side(1) | FaceKey::Side(2) => (200.0, true, 200.0),
            FaceKey::Side(_) => (2.0 * parabolic_length(m, &pq, 0, 4), false, 10.0 * FRAC_PI_2 * 2.0),
        })
    };
    study("plate with hole (quarter)", &s, &[7.86, 3.93, 1.965], 2.0 * exact_a, &vol, 1e-12, Some(3.5), &faces);
}

/// The thick-walled cylinder as an extruded annulus (r_i 10, r_o 20, length 10).
#[test]
fn thick_cylinder_extruded_annulus() {
    let p = annulus();
    let s = extrude_z(&p, 10.0);
    let exact_a = PI * 300.0;
    let pp = p.clone();
    let vol = move |m: &SweptMesh, _: f64| 10.0 * quad_area_of(m, exact_a, &pp);
    let pq = p.clone();
    let faces = move |k: FaceKey, m: &SweptMesh, _: f64| -> Option<Expect> {
        Some(match k {
            FaceKey::Cap(_) => (quad_area_of(m, exact_a, &pq), true, exact_a),
            FaceKey::Side(0) => (10.0 * parabolic_length(m, &pq, 0, 0), false, 2.0 * PI * 20.0 * 10.0),
            FaceKey::Side(_) => (10.0 * parabolic_length(m, &pq, 1, 0), false, 2.0 * PI * 10.0 * 10.0),
        })
    };
    study("thick cylinder (extruded annulus)", &s, &[7.86, 3.93, 1.965], 10.0 * exact_a, &vol, 1e-12, Some(3.5), &faces);
}

fn layers(rmax: f64, h: f64) -> u32 {
    (rmax * TAU / h).ceil() as u32
}

/// The thick-walled cylinder as a full revolve of its meridian (rho 10..20, z 0..20; the seam closed): volume =
/// 20 (A_m(20) - A_m(10)) with A_m the parabolic m-gon, to 1e-12.
#[test]
fn thick_cylinder_revolved() {
    let p = wall();
    let s = revolve_y(&p, TAU);
    let vol = |_: &SweptMesh, h: f64| {
        let m = layers(20.0, h);
        20.0 * (parabolic_mgon(20.0, m) - parabolic_mgon(10.0, m))
    };
    let faces = |k: FaceKey, _: &SweptMesh, h: f64| -> Option<Expect> {
        let m = layers(20.0, h);
        let ring = (parabolic_mgon(20.0, m) - parabolic_mgon(10.0, m), true, PI * 300.0);
        Some(match k {
            FaceKey::Side(0) | FaceKey::Side(2) => ring,
            FaceKey::Side(1) => (20.0 * m as f64 * parabola_length(20.0, TAU / m as f64), false, 2.0 * PI * 20.0 * 20.0),
            FaceKey::Side(_) => (20.0 * m as f64 * parabola_length(10.0, TAU / m as f64), false, 2.0 * PI * 10.0 * 20.0),
            FaceKey::Cap(_) => return None,
        })
    };
    study("thick cylinder (revolved)", &s, &[7.86, 3.93, 1.965], PI * 300.0 * 20.0, &vol, 1e-12, Some(3.5), &faces);
}

/// The stepped shaft by a full revolve (radius 10 on z 0..30, 6 on z 30..60; its last side ON the axis, collapsed
/// onto one axis node per 2D node): volume = 30 A_m(10) + 30 A_m(6) to 1e-12.
#[test]
fn stepped_shaft_revolved() {
    let p = shaft();
    let s = revolve_y(&p, TAU);
    let vol = |_: &SweptMesh, h: f64| {
        let m = layers(10.0, h);
        30.0 * parabolic_mgon(10.0, m) + 30.0 * parabolic_mgon(6.0, m)
    };
    let faces = |k: FaceKey, _: &SweptMesh, h: f64| -> Option<Expect> {
        let m = layers(10.0, h);
        let (a10, a6) = (parabolic_mgon(10.0, m), parabolic_mgon(6.0, m));
        let cyl = |r: f64| (30.0 * m as f64 * parabola_length(r, TAU / m as f64), false, 2.0 * PI * r * 30.0);
        Some(match k {
            FaceKey::Side(0) => (a10, true, 100.0 * PI),
            FaceKey::Side(1) => cyl(10.0),
            FaceKey::Side(2) => (a10 - a6, true, 64.0 * PI),
            FaceKey::Side(3) => cyl(6.0),
            FaceKey::Side(4) => (a6, true, 36.0 * PI),
            _ => return None,
        })
    };
    study("stepped shaft (revolved)", &s, &[7.86, 3.93, 1.965], PI * (100.0 * 30.0 + 36.0 * 30.0), &vol, 1e-12, Some(3.5), &faces);
}

/// A hemisphere (a quarter disc r 10 revolved, its arc ending ON the axis): mid nodes on the sphere; no closed form
/// for the quadratic geometry here, so the volume is held to its convergence to 2/3 pi r^3 (rate measured, pinned).
#[test]
fn hemisphere_revolved() {
    let pt = |x: f64, y: f64| Vec2::new(x, y);
    use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
    let arc = geom_core::Arc2 { centre: pt(0.0, 0.0), radius: 10.0, start: 0.0, sweep: FRAC_PI_2 };
    let edges = vec![
        PEdge::Line { from: pt(0.0, 0.0), to: pt(10.0, 0.0), src: EntityId(0) },
        PEdge::Arc { arc, src: EntityId(1) },
        PEdge::Line { from: pt(0.0, 10.0), to: pt(0.0, 0.0), src: EntityId(2) },
    ];
    let p = Profile { outer: PLoop { edges, area: 25.0 * PI }, holes: vec![] };
    let s = revolve_y(&p, TAU);
    let exact = 2.0 / 3.0 * PI * 1000.0;
    let faces = |_: FaceKey, _: &SweptMesh, _: f64| -> Option<Expect> { None };
    study("hemisphere (revolved)", &s, &[7.86, 3.93, 1.965], exact, &|_, _| exact, 1e-2, Some(3.5), &faces);
}

/// MEASURE condition (a): THE sweep map agrees with brep_core at the profile's own vertices: every vertex of the
/// replayed body is the map of a profile vertex at s = 0 or 1, to Tol.lin, for an extrude, a reversed extrude
/// (dir -z: brep mirrors the loops), a revolve, a reversed revolve (axis -y) and a partial revolve; each also meshes
/// and tags (a wrong reversal or frame would refuse Untagged).
#[test]
fn the_sweep_map_agrees_with_brep_at_the_profile_vertices() {
    let (b, w) = (bar(), wall());
    let cases: Vec<(&str, Sweep)> = vec![
        ("extrude +z", extrude_z(&b, 30.0)),
        ("extrude -z (reversed loops)", Sweep::Extrude { profile: &b, frame: volmesh_core::Frame::WORLD, dir: -Vec3::Z, length: 30.0 }),
        ("revolve about +y", revolve_y(&w, TAU)),
        ("revolve about -y (reversed loops)", Sweep::Revolve { profile: &w, frame: volmesh_core::Frame::WORLD, axis_o: Vec2::ZERO, axis_d: -Vec2::Y, angle: TAU }),
        ("partial revolve 90 deg", revolve_y(&w, FRAC_PI_2)),
        ("oblique extrude frame", Sweep::Extrude {
            profile: &b,
            frame: brep_core::Frame::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 1.0, 1.0), Vec3::X).unwrap(),
            dir: Vec3::new(1.0, 1.0, 1.0),
            length: 20.0,
        }),
    ];
    for (name, s) in cases {
        let body = replay(&s);
        let verts: Vec<Vec2> = s.profile().outer.edges.iter().map(|e| e.start()).collect();
        for v in &body.vertices {
            let best = verts
                .iter()
                .flat_map(|&q| [0.0, 1.0].map(|f| (s.point(q, f, T).unwrap() - v.p).mag()))
                .fold(f64::INFINITY, f64::min);
            assert!(best <= T.lin, "{name}: brep vertex {:?} is {best:e} from the map", v.name);
        }
        let m = mesh_sweep(&s, &MeshParams { h: 5.0, max_elements: 1_000_000 }, T).unwrap();
        conformity(&m.mesh).unwrap();
        println!("{name}: {} brep vertices on the map; {}", body.vertices.len(), m.stats());
    }
}
