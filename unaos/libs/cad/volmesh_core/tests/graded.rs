//! VUGVOLGRADED (SR1336): graded meshes against closed forms.
//!
//! References (each derived where used):
//! - the QUADRATIC geometry's closed form (SR1329, tests/common): an arc piece of angle phi meshed by a quadratic
//!   (parabolic) edge leaves the circular-minus-parabolic segment r^2 (phi - sin phi) / 2 - 2/3 chord x sagitta
//!   (Archimedes' parabolic segment), r^2 phi^5 / 960 to leading order; a revolve of axis-parallel / axis-normal
//!   segments leaves the parabolic m-gon at every height. So the T10 volume equals the closed form to rounding, and
//!   the error against the exact body falls as n phi^5 ~ n^-4 when a quarter arc carries n pieces of pi / (2n): the
//!   observed rate log2(e_n / e_2n) is printed and pinned >= 3.5 (theory 4).
//! - side faces: a flat face's area exactly; a curved one = its length x the parabolic arc length (closed form,
//!   tests/common `parabola_length`), held at 1e-5, the 9-point area rule's measured error (SR1329).
//! - the field: h(x) = min(h_far, h_s + (grade - 1) d) is (grade - 1)-Lipschitz (Borouchaki, Hecht & Frey 1998), so
//!   for any two nodes h(q) <= h(p) + (grade - 1) |pq|, checked on every 2D edge.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Brep, Name, OpKind, Role};
use common::*;
use std::collections::BTreeMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::time::Instant;
use volmesh_core::{
    DEFAULT_GRADE, EntityId, FaceSize, MeshParams, Profile, Refusal, SizeField, Sweep, SweptMesh, Vec2, Vec3, mesh_sweep,
    mesh_sweep_sized, t6_area,
};

fn replay(s: &Sweep) -> Brep {
    match *s {
        Sweep::Extrude { profile, frame, dir, length } => brep_core::extrude(profile, &frame, dir, length, T).unwrap(),
        Sweep::Revolve { profile, frame, axis_o, axis_d, angle } => brep_core::revolve(profile, &frame, axis_o, axis_d, angle, T).unwrap(),
    }
}

pub fn quarter_annulus() -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let (ri, ro) = (10.0, 20.0);
    let edges = vec![
        PEdge::Line { from: p(ri, 0.0), to: p(ro, 0.0), src: EntityId(0) },
        PEdge::Arc { arc: geom_core::Arc2 { centre: p(0.0, 0.0), radius: ro, start: 0.0, sweep: FRAC_PI_2 }, src: EntityId(1) },
        PEdge::Line { from: p(0.0, ro), to: p(0.0, ri), src: EntityId(2) },
        PEdge::Arc { arc: geom_core::Arc2 { centre: p(0.0, 0.0), radius: ri, start: FRAC_PI_2, sweep: -FRAC_PI_2 }, src: EntityId(3) },
    ];
    Profile { outer: PLoop { edges, area: PI * (ro * ro - ri * ri) / 4.0 }, holes: vec![] }
}

fn field(n: u32, faces: Vec<FaceSize>) -> SizeField {
    SizeField { per_quarter_turn: Some(n), faces, grade: DEFAULT_GRADE }
}

fn side(op: OpKind, a: u32, b: u32) -> Name {
    Name { op, role: Role::Side, a, b }
}

const NS: [u32; 4] = [2, 4, 8, 16];

/// What a face should measure (quadratic closed form, flat?).
type FaceRef = dyn Fn(Option<EntityId>, Role, &SweptMesh) -> Option<(f64, bool)>;

/// The figures a study collects across every fixture, for the summary pins.
#[derive(Default)]
struct Seen {
    conf_min: f64,
    conf_max: f64,
    grade_field: f64,
    grade_boundary: f64,
    grade_interior: f64,
    dmin: f64,
    dmax: f64,
    est_ratio_min: f64,
    min_angle: f64,
}

impl Seen {
    fn new() -> Self {
        Seen { conf_min: f64::INFINITY, conf_max: 0.0, dmin: 180.0, dmax: 0.0, est_ratio_min: f64::INFINITY, min_angle: 180.0, ..Default::default() }
    }
}

/// Unique 2D edges of the plane mesh with, per edge, its adjacent triangles.
fn edges2(m: &SweptMesh) -> BTreeMap<(u32, u32), Vec<usize>> {
    let mut e: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (k, t) in m.plane.tris.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            e.entry((a.min(b), a.max(b))).or_default().push(k);
        }
    }
    e
}

fn mean_edge(m: &SweptMesh, k: usize) -> f64 {
    let t = m.plane.tris[k];
    let p = |i: usize| m.plane.nodes[t[i] as usize];
    ((p(0) - p(1)).mag() + (p(1) - p(2)).mag() + (p(2) - p(0)).mag()) / 3.0
}

/// The interior gradation figure: the largest mean-edge ratio of two triangles sharing an edge.
fn interior_ratio(m: &SweptMesh) -> f64 {
    let mut worst: f64 = 1.0;
    for (_, ts) in edges2(m) {
        if ts.len() == 2 {
            let (a, b) = (mean_edge(m, ts[0]), mean_edge(m, ts[1]));
            worst = worst.max(a.max(b) / a.min(b));
        }
    }
    worst
}

/// Study one graded fixture at every n: returns the volume errors against the exact body.
#[allow(clippy::too_many_arguments)]
fn study(
    name: &str,
    p: &Profile,
    s: &Sweep,
    h_far: f64,
    faces: &dyn Fn(u32) -> Vec<FaceSize>,
    exact_volume: f64,
    vol_pred: &dyn Fn(&SweptMesh) -> f64,
    face_ref: &FaceRef,
    binding: &dyn Fn(&SweptMesh, u32) -> bool,
    seen: &mut Seen,
) -> usize {
    let body = replay(s);
    let body_area = brep_core::area(&body).unwrap();
    let mut errs = Vec::new();
    let mut binds = Vec::new();
    for &n in &NS {
        let f = field(n, faces(n));
        let params = MeshParams { h: h_far, max_elements: 5_000_000 };
        let t0 = Instant::now();
        let m = mesh_sweep_sized(s, &params, &f, T).unwrap();
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        let st = m.stats();
        let layers = if matches!(s, Sweep::Extrude { .. }) { m.mesh.tets.len() / (3 * m.plane.tris.len()) } else { m.mesh.tets.len() / (3 * m.plane.tris.len()) };
        println!("{name} n {n} h_far {h_far}: {st}; {} layers; {ms:.0} ms", layers);
        // Conformity and orientation.
        let (twice, once) = conformity(&m.mesh).unwrap();
        assert!(twice > 0 && once == m.mesh.boundary.len());
        assert!(all_positive(&m.mesh), "{name}: a corner tetrahedron is not positive");
        // Names on the test's own replay, nodes on their surfaces.
        for b in &m.mesh.boundary {
            let hits: Vec<_> = body.faces.iter().filter(|x| x.id == b.face).collect();
            assert_eq!(hits.len(), 1);
            let tagged = m.mesh.body.faces.iter().find(|x| x.id == b.face).expect("tagged on the mesh's body");
            assert_eq!(hits[0].name, tagged.name);
            assert_eq!(body.faces.iter().filter(|x| x.name == tagged.name).count(), 1);
            for &k in &b.nodes {
                assert!(hits[0].surface.distance(m.mesh.nodes[k as usize]) <= 1e-9, "{name}: node off its face");
            }
        }
        // Volume against the quadratic closed form, and the exact body.
        let pred = vol_pred(&m);
        assert!(rel(st.body_volume, exact_volume) < 1e-9);
        println!("  volume {} vs quadratic closed form {pred} (rel {:e}); vs exact (rel {:e})", st.volume, rel(st.volume, pred), rel(st.volume, exact_volume));
        assert!(rel(st.volume, pred) < 1e-12, "{name} n {n}: volume rel {:e}", rel(st.volume, pred));
        errs.push(rel(st.volume, exact_volume));
        binds.push(binding(&m, n));
        // Per-Name areas.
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
            if let Some((pa, flat)) = face_ref(*src, *role, &m) {
                let r = rel(*a, pa);
                assert!(r < if flat { 1e-12 } else { 1e-5 }, "{name} n {n}: face {:?} {:?} area rel {r:e}", src, role);
            }
        }
        println!("  total area {total} vs brep {body_area} (rel {:e})", rel(total, body_area));
        // The 2D quality bound.
        assert!(st.min_angle_2d_deg >= volmesh_core::MIN_ANGLE_DEG, "{name}: min angle {}", st.min_angle_2d_deg);
        seen.min_angle = seen.min_angle.min(st.min_angle_2d_deg);
        // Size conformance and the field's gradation on every 2D edge.
        let beta = DEFAULT_GRADE - 1.0;
        let (mut cmin, mut cmax, mut gmax) = (f64::INFINITY, 0.0f64, 1.0f64);
        for &(a, b) in edges2(&m).keys() {
            let (pa, pb) = (m.plane.nodes[a as usize], m.plane.nodes[b as usize]);
            let len = (pb - pa).mag();
            let c = len / m.size_at((pa + pb) * 0.5);
            cmin = cmin.min(c);
            cmax = cmax.max(c);
            let (ha, hb) = (m.size_at(pa), m.size_at(pb));
            assert!(ha.max(hb) <= ha.min(hb) + beta * len + 1e-12 * ha.max(hb), "{name}: the field is not (grade - 1)-Lipschitz");
            if len <= ha.min(hb) {
                gmax = gmax.max(ha.max(hb) / ha.min(hb));
            }
        }
        assert!(gmax <= DEFAULT_GRADE + 1e-12);
        // Arc pieces: the curvature rule (each piece at most a quarter turn / n), boundary consecutive ratio.
        let mut bmax: f64 = 1.0;
        let mut by_seg: BTreeMap<(u32, u32), Vec<(f64, f64)>> = BTreeMap::new();
        for e in &m.plane.boundary {
            let l = if e.loop_ == 0 { &p.outer } else { &p.holes[e.loop_ as usize - 1] };
            if let PEdge::Arc { .. } = l.edges[e.segment as usize] {
                assert!((e.t1 - e.t0).abs() <= FRAC_PI_2 / n as f64 + 1e-12, "{name}: arc piece {} rad", (e.t1 - e.t0).abs());
            }
            let len = (m.plane.nodes[e.b as usize] - m.plane.nodes[e.a as usize]).mag();
            by_seg.entry((e.loop_, e.segment)).or_default().push((e.t0.min(e.t1), len));
        }
        for (_, mut v) in by_seg {
            v.sort_by(|x, y| x.0.total_cmp(&y.0));
            for w in v.windows(2) {
                bmax = bmax.max(w[0].1.max(w[1].1) / w[0].1.min(w[1].1));
            }
        }
        let imax = interior_ratio(&m);
        println!(
            "  size conformance edge / h(mid) {cmin:.3} .. {cmax:.3}; gradation: field {gmax:.4} (grade {DEFAULT_GRADE}), boundary consecutive {bmax:.3}, interior adjacent {imax:.3}; dihedral {:.2} .. {:.2}",
            st.min_dihedral_deg, st.max_dihedral_deg
        );
        seen.conf_min = seen.conf_min.min(cmin);
        seen.conf_max = seen.conf_max.max(cmax);
        seen.grade_field = seen.grade_field.max(gmax);
        seen.grade_boundary = seen.grade_boundary.max(bmax);
        seen.grade_interior = seen.grade_interior.max(imax);
        seen.dmin = seen.dmin.min(st.min_dihedral_deg);
        seen.dmax = seen.dmax.max(st.max_dihedral_deg);
        assert!(st.min_dihedral_deg >= volmesh_core::MIN_DIHEDRAL_DEG && st.max_dihedral_deg <= volmesh_core::MAX_DIHEDRAL_DEG);
        // MEASURE condition 4: the pre-allocation estimate bounds the real element count.
        let r = mesh_sweep_sized(s, &MeshParams { h: h_far, max_elements: 1 }, &f, T);
        let Err(Refusal::TooLarge { elements: est, .. }) = r else { panic!("{r:?}") };
        let ratio = est as f64 / m.mesh.tets.len() as f64;
        println!("  estimate {est} vs {} elements: ratio {ratio:.3}", m.mesh.tets.len());
        assert!(ratio >= 1.0, "{name} n {n}: the estimate {est} is below the real count {}", m.mesh.tets.len());
        seen.est_ratio_min = seen.est_ratio_min.min(ratio);
        if n == 8 {
            // Determinism.
            let m2 = mesh_sweep_sized(s, &params, &f, T).unwrap();
            assert_eq!(m.mesh.tets, m2.mesh.tets);
            assert_eq!(m.mesh.boundary, m2.mesh.boundary);
            assert!(m.mesh.nodes.iter().zip(&m2.mesh.nodes).all(|(a, b)| a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() && a.z.to_bits() == b.z.to_bits()));
        }
    }
    // The rate's premise: every curved entity carries exactly its curvature count (pieces = n per quarter turn, a
    // revolve 4n layers per turn) at both levels; where the far field or a nearby smaller source gives it more, the
    // error no longer follows n (the volume still equals the closed form above) and the rate is printed only.
    let mut asserted = 0;
    for ((w, ns), b) in errs.windows(2).zip(NS.windows(2)).zip(binds.windows(2)) {
        let rate = (w[0] / w[1]).log2();
        let premise = b[0] && b[1];
        println!("  {name}: n {} -> {}: volume error {:e} -> {:e}, observed rate {rate:.3} (curvature count binding at both: {premise})", ns[0], ns[1], w[0], w[1]);
        if premise {
            assert!(rate >= 3.5, "{name}: rate {rate}");
            asserted += 1;
        }
    }
    asserted
}

fn plen(m: &SweptMesh, p: &Profile, li: u32, seg: u32) -> f64 {
    let l = if li == 0 { &p.outer } else { &p.holes[li as usize - 1] };
    let PEdge::Arc { arc, .. } = l.edges[seg as usize] else { panic!("not an arc") };
    m.plane.boundary.iter().filter(|e| e.loop_ == li && e.segment == seg).map(|e| parabola_length(arc.radius, (e.t1 - e.t0).abs())).sum()
}

/// Whether the arc (loop `li`, segment `seg`) is divided by its curvature count k per quarter turn: its LARGEST piece
/// spans exactly a quarter turn / k (Ruppert's encroachment splits may halve some pieces after the boundary pass).
fn curvature_binds(m: &SweptMesh, li: u32, seg: u32, k: u32) -> bool {
    let big = m.plane.boundary.iter().filter(|e| e.loop_ == li && e.segment == seg).map(|e| (e.t1 - e.t0).abs()).fold(0.0f64, f64::max);
    (big - FRAC_PI_2 / k as f64).abs() <= 1e-12
}

fn print_seen(label: &str, s: &Seen) {
    println!(
        "SEEN {label}: min 2D angle {:.3}; conformance {:.4} .. {:.4}; gradation field {:.4} boundary {:.4} interior {:.4}; dihedral {:.3} .. {:.3}; estimate ratio >= {:.3}",
        s.min_angle, s.conf_min, s.conf_max, s.grade_field, s.grade_boundary, s.grade_interior, s.dmin, s.dmax, s.est_ratio_min
    );
    // Pinned bands, measured over every graded fixture (results.md): edge / h(mid) 0.4336 .. 1.1540 (Ruppert's
    // circumradius test bounds an edge by 2 / sqrt(3) = 1.1547 h at the centroid); the boundary's consecutive piece
    // ratio 2.6842 (Ruppert's encroachment halves a piece next to an unsplit one); the interior adjacent-triangle ratio
    // 1.7822 (the uniform h 3.93 plate: 1.621); the dihedral band 7.047 .. 154.749; the estimate over the real count
    // >= 1.262.
    assert!(s.conf_min >= PIN_CONF.0 && s.conf_max <= PIN_CONF.1, "{label}: conformance");
    assert!(s.grade_field <= DEFAULT_GRADE + 1e-12);
    assert!(s.grade_boundary <= PIN_BOUNDARY && s.grade_interior <= PIN_INTERIOR, "{label}: gradation");
    assert!(s.dmin >= PIN_DIHEDRAL.0 && s.dmax <= PIN_DIHEDRAL.1, "{label}: dihedral");
    assert!(s.est_ratio_min >= 1.0);
}

const PIN_CONF: (f64, f64) = (0.40, 1.16);
const PIN_BOUNDARY: f64 = 2.75;
const PIN_INTERIOR: f64 = 1.85;
const PIN_DIHEDRAL: (f64, f64) = (7.0, 155.5);

/// The SR1333 quarter plate (thickness 2) at a far field of 10; the hole face's nodes stay ON the r 10 circle.
#[test]
fn graded_quarter_plate() {
    let t = Instant::now();
    let p = quarter_plate();
    let s = extrude_z(&p, 2.0);
    let exact_a = 1e4 - 25.0 * PI;
    let pp = p.clone();
    let vol = move |m: &SweptMesh| 2.0 * quadratic_area(exact_a, &m.plane, &pp);
    let pq = p.clone();
    let faces = move |src: Option<EntityId>, _: Role, m: &SweptMesh| -> Option<(f64, bool)> {
        Some(match src {
            None => (quadratic_area(exact_a, &m.plane, &pq), true),
            Some(EntityId(0)) | Some(EntityId(3)) => (180.0, true),
            Some(EntityId(1)) | Some(EntityId(2)) => (200.0, true),
            Some(_) => (2.0 * plen(m, &pq, 0, 4), false),
        })
    };
    let mut seen = Seen::new();
    let rated = study("quarter plate", &p, &s, 10.0, &|_| vec![], 2.0 * exact_a, &vol, &faces, &|m, n| curvature_binds(m, 0, 4, n), &mut seen);
    assert!(rated >= 3, "the rate is asserted on 3 level pair(s) where the curvature count binds");
    for n in NS {
        let m = mesh_sweep_sized(&s, &MeshParams { h: 10.0, max_elements: 5_000_000 }, &field(n, vec![]), T).unwrap();
        let worst = m.mesh.boundary.iter().filter(|b| b.src == Some(EntityId(4))).flat_map(|b| b.nodes).map(|k| {
            let x = m.mesh.nodes[k as usize];
            ((x.x * x.x + x.y * x.y).sqrt() - 10.0).abs()
        }).fold(0.0f64, f64::max);
        let pieces = m.plane.boundary.iter().filter(|e| e.segment == 4).count();
        println!("  n {n}: hole face nodes largest |r - 10| = {worst:e}; {pieces} element edges on the quarter circle");
        assert!(worst <= 1e-12);
        assert!(pieces >= n as usize);
    }
    // The uniform mesh's interior figure for comparison (SR1329's h 3.93 quarter plate).
    let u = mesh_sweep(&s, &MeshParams { h: 3.93, max_elements: 5_000_000 }, T).unwrap();
    println!("  uniform h 3.93 interior adjacent ratio {:.3}", interior_ratio(&u));
    print_seen("quarter plate", &seen);
    println!("WALL graded_quarter_plate {:.1} s", t.elapsed().as_secs_f64());
}

/// The extruded annulus (r_o 20 counter-clockwise, hole r_i 10, length 10) at a far field of 8.
#[test]
fn graded_annulus() {
    let t = Instant::now();
    let p = annulus();
    let s = extrude_z(&p, 10.0);
    let exact_a = PI * 300.0;
    let pp = p.clone();
    let vol = move |m: &SweptMesh| 10.0 * quadratic_area(exact_a, &m.plane, &pp);
    let pq = p.clone();
    let faces = move |src: Option<EntityId>, _: Role, m: &SweptMesh| -> Option<(f64, bool)> {
        Some(match src {
            None => (quadratic_area(exact_a, &m.plane, &pq), true),
            Some(EntityId(0)) => (10.0 * plen(m, &pq, 0, 0), false),
            Some(_) => (10.0 * plen(m, &pq, 1, 0), false),
        })
    };
    let mut seen = Seen::new();
    let rated = study("annulus", &p, &s, 8.0, &|_| vec![], 10.0 * exact_a, &vol, &faces, &|m, n| curvature_binds(m, 0, 0, n) && curvature_binds(m, 1, 0, n), &mut seen);
    assert!(rated >= 1, "the rate is asserted on 1 level pair(s) where the curvature count binds");
    print_seen("annulus", &seen);
    println!("WALL graded_annulus {:.1} s", t.elapsed().as_secs_f64());
}

/// The Lamé quarter annulus (r_i 10, r_o 20, length 10) graded toward r_i: per_quarter_turn n and a per-face size on
/// the r_i face (the extrude's side face [Extrude Side 0 3]) of half the curvature size there. Two sources (the face
/// size and the grading from it set the arcs' pieces, not n alone), so the n-rate is printed, not asserted; the volume
/// is held to the quadratic closed form like every fixture.
#[test]
fn graded_quarter_annulus_toward_the_bore() {
    let t = Instant::now();
    let p = quarter_annulus();
    let s = extrude_z(&p, 10.0);
    let exact_a = PI * 300.0 / 4.0;
    let pp = p.clone();
    let vol = move |m: &SweptMesh| 10.0 * quadratic_area(exact_a, &m.plane, &pp);
    let pq = p.clone();
    let faces = move |src: Option<EntityId>, _: Role, m: &SweptMesh| -> Option<(f64, bool)> {
        Some(match src {
            None => (quadratic_area(exact_a, &m.plane, &pq), true),
            Some(EntityId(0)) | Some(EntityId(2)) => (100.0, true),
            Some(EntityId(1)) => (10.0 * plen(m, &pq, 0, 1), false),
            Some(_) => (10.0 * plen(m, &pq, 0, 3), false),
        })
    };
    let bore = |n: u32| vec![FaceSize { face: volmesh_core::Ref::Name(side(OpKind::Extrude, 0, 3)), h: 10.0 * FRAC_PI_2 / (2 * n) as f64 }];
    let mut seen = Seen::new();
    study("quarter annulus toward r_i", &p, &s, 5.0, &bore, 10.0 * exact_a, &vol, &faces, &|_, _| false, &mut seen);
    // The bore carries twice the pieces of the outer arc: graded toward r_i.
    let m = mesh_sweep_sized(&s, &MeshParams { h: 5.0, max_elements: 5_000_000 }, &field(8, bore(8)), T).unwrap();
    let count = |seg: u32| m.plane.boundary.iter().filter(|e| e.segment == seg).count();
    println!("  n 8: r_i arc {} pieces, r_o arc {} pieces", count(3), count(1));
    assert!(count(3) >= 16 && count(1) >= 8);
    print_seen("quarter annulus", &seen);
    println!("WALL graded_quarter_annulus_toward_the_bore {:.1} s", t.elapsed().as_secs_f64());
}

/// The thick-walled cylinder by a full revolve of its meridian with per_quarter_turn n: the sweep circle gets at least
/// 4n layers, the volume is 20 (A_m(20) - A_m(10)) with A_m the parabolic m-gon of the layer count m.
#[test]
fn graded_revolved_wall() {
    let t = Instant::now();
    let p = wall();
    let s = revolve_y(&p, TAU);
    let m_of = |m: &SweptMesh| (m.mesh.tets.len() / (3 * m.plane.tris.len())) as u32;
    let vol = move |m: &SweptMesh| {
        let k = m_of(m);
        20.0 * (parabolic_mgon(20.0, k) - parabolic_mgon(10.0, k))
    };
    let faces = move |src: Option<EntityId>, _: Role, m: &SweptMesh| -> Option<(f64, bool)> {
        let k = m_of(m);
        let ring = (parabolic_mgon(20.0, k) - parabolic_mgon(10.0, k), true);
        Some(match src {
            Some(EntityId(0)) | Some(EntityId(2)) => ring,
            Some(EntityId(1)) => (20.0 * k as f64 * parabola_length(20.0, TAU / k as f64), false),
            Some(_) => (20.0 * k as f64 * parabola_length(10.0, TAU / k as f64), false),
            None => return None,
        })
    };
    let mut seen = Seen::new();
    let rated = study("revolved wall", &p, &s, 8.0, &|_| vec![], PI * 300.0 * 20.0, &vol, &faces, &|m, n| m_of(m) == 4 * n, &mut seen);
    assert!(rated >= 2, "the rate is asserted on 2 level pair(s) where the curvature count binds");
    for n in NS {
        let m = mesh_sweep_sized(&s, &MeshParams { h: 8.0, max_elements: 5_000_000 }, &field(n, vec![]), T).unwrap();
        assert!(m_of(&m) >= 4 * n, "the sweep circle carries at least 4n layers");
    }
    print_seen("revolved wall", &seen);
    println!("WALL graded_revolved_wall {:.1} s", t.elapsed().as_secs_f64());
}
