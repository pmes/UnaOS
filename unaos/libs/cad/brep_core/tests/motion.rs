//! VUGPATTERN (LEDGER SR1350): `Brep::transformed` (a rigid motion) and `Brep::mirrored` (a reflection), each curve and
//! surface kind mapped exactly (src/motion.rs's table). The references are closed forms of linear algebra: a rigid
//! motion p -> R p + t keeps volume and area, moves the centroid to R c + t and the inertia tensor about it to
//! R I R^T; a reflection M = E - 2 n n^T keeps volume and area, moves the centroid to M c and the inertia to M I M^T
//! (the inertia tensor I = integral (|r|^2 E - r r^T) dV transforms by any orthogonal map; Goldstein, Classical
//! Mechanics, 3rd ed., §5.3). Every tolerance below was MEASURED on the first run (printed by each test) and pinned.

mod common;
use brep_core::primitives::{box_, cone, cylinder, sphere, torus};
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{
    Arc2, Brep, Curve, EntityId, Frame, NurbsCurve, Plane, Profile, Quat, Refusal, Source, Surface, Tol, Transform, Vec2,
    Vec3, Where, difference, extrude, point_in_solid, properties, tessellate, validate,
};
use common::manifold_chi;
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

/// MEASURED on the first run (see each test's print), over six bodies x five motions and two mirror planes: V and A at
/// most 4.6e-16 relative, the centroid 5.0e-15 of the body's size; pinned at the crate's 1e-14. The inertia tensor (its
/// largest entry's scale) at most 1.51e-14 (the torus, motion 2: the divergence-theorem quadrature's rounding about a
/// moved reference point; 9.2e-15 for the torus mirrored in the oblique plane); pinned at 5e-14.
const PIN: f64 = 1e-14;
const INERTIA_PIN: f64 = 5e-14;

fn rel(a: f64, b: f64) -> f64 {
    if b == 0.0 { a.abs() } else { ((a - b) / b).abs() }
}

fn plate_with_hole() -> Brep {
    let pts = [(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)];
    let edges = (0..4)
        .map(|i| {
            let (a, b): ((f64, f64), (f64, f64)) = (pts[i], pts[(i + 1) % 4]);
            PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(i as u32) }
        })
        .collect();
    let plate = extrude(&Profile { outer: PLoop { edges, area: 1200.0 }, holes: Vec::new() }, &Frame::WORLD, Vec3::Z, 10.0, T).unwrap();
    let arc = Arc2 { centre: Vec2::new(20.0, 15.0), radius: 5.0, start: 0.0, sweep: TAU };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(9) }], area: PI * 25.0 }, holes: Vec::new() };
    let cutter = extrude(&p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, -1.0)), Vec3::Z, 12.0, T).unwrap();
    difference(&plate, &cutter, T).unwrap()
}

/// The bodies: plane / cylinder / line / circle (the holed plate, the box, the cylinder), cone (a frustum), sphere,
/// torus.
fn bodies() -> Vec<(&'static str, Brep)> {
    vec![
        ("plate with a hole", plate_with_hole()),
        ("box", box_(7.0, 5.0, 3.0, T).unwrap()),
        ("cylinder", cylinder(4.0, 9.0, T).unwrap()),
        ("frustum", cone(6.0, 2.0, 5.0, T).unwrap()),
        ("sphere", sphere(3.0, T).unwrap()),
        ("torus", torus(8.0, 2.0, T).unwrap()),
    ]
}

fn motions() -> Vec<Transform> {
    let m = |axis: Vec3, a: f64, t: Vec3| Transform::new(Quat::from_axis_angle(axis, a).unwrap(), 1.0, t).unwrap();
    let a = m(Vec3::X, 0.3, Vec3::new(1.0, -2.0, 3.0));
    let b = m(Vec3::Y, -1.1, Vec3::new(-4.0, 0.5, 2.0));
    vec![
        a,
        b,
        m(Vec3::Z, 2.5, Vec3::new(10.0, 20.0, -5.0)),
        m(Vec3::new(1.0, 2.0, 3.0), 0.7, Vec3::new(-3.0, 7.0, 11.0)),
        a.compose(b),
    ]
}

/// A linear map as its three columns (the images of the basis).
type Lin = [Vec3; 3];

fn cols(f: impl Fn(Vec3) -> Vec3) -> Lin {
    [f(Vec3::X), f(Vec3::Y), f(Vec3::Z)]
}

/// Q I Q^T for Q given by its columns.
fn congruent(q: &Lin, i: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let qm = |r: usize, c: usize| [q[c].x, q[c].y, q[c].z][r];
    let mut out = [[0.0; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            let mut s = 0.0;
            for a in 0..3 {
                for b in 0..3 {
                    s += qm(r, a) * i[a][b] * qm(c, b);
                }
            }
            out[r][c] = s;
        }
    }
    out
}

fn reflect(n: Vec3, d: f64, p: Vec3) -> Vec3 {
    p - n * (2.0 * (n.dot(p) - d))
}

fn reflect_v(n: Vec3, v: Vec3) -> Vec3 {
    v - n * (2.0 * n.dot(v))
}

/// Volume, area, centroid and inertia of `b2` against the closed forms from `b` under the linear part `q` and the point
/// map `pm`; returns the worst relative error of V / A / centroid and that of the inertia.
fn mass_check(what: &str, b: &Brep, b2: &Brep, q: &Lin, pm: impl Fn(Vec3) -> Vec3) -> (f64, f64) {
    let (m, m2) = (properties(b, T).unwrap(), properties(b2, T).unwrap());
    let size = b.vertices.iter().map(|v| v.p.dist(m.centroid)).fold(1.0, f64::max);
    let want_i = congruent(q, &m.inertia);
    let imax = want_i.iter().flatten().map(|x| x.abs()).fold(0.0, f64::max);
    let ierr = (0..9).map(|k| (m2.inertia[k / 3][k % 3] - want_i[k / 3][k % 3]).abs()).fold(0.0, f64::max) / imax;
    let errs = [rel(m2.volume, m.volume), rel(m2.area, m.area), m2.centroid.dist(pm(m.centroid)) / size];
    println!("{what}: V {:e} A {:e} centroid {:e} inertia {:e}", errs[0], errs[1], errs[2], ierr);
    (errs.iter().copied().fold(0.0, f64::max), ierr)
}

fn closed(what: &str, b: &Brep) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: validate {e:?}"));
    let t = tessellate(b, 0.05, T).unwrap_or_else(|e| panic!("{what}: tessellate {e:?}"));
    manifold_chi(&t.mesh).unwrap_or_else(|e| panic!("{what}: mesh {e}"));
}

// ---- T1: every curve and surface kind ----

fn kinds_curves() -> Vec<(&'static str, Curve, f64, f64)> {
    let f = Frame::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.2, -0.5, 1.0), Vec3::new(1.0, 0.3, 0.0)).unwrap();
    let nurbs = NurbsCurve::new(
        2,
        vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
        vec![Vec3::new(1.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.5), Vec3::new(0.0, 1.0, 1.0)],
        vec![1.0, std::f64::consts::FRAC_1_SQRT_2, 1.0],
    )
    .unwrap();
    vec![
        ("line", Curve::Line { o: Vec3::new(-1.0, 4.0, 2.0), dir: Vec3::new(0.6, 0.0, 0.8) }, -3.0, 5.0),
        ("circle", Curve::Circle { f, r: 2.5 }, 0.0, TAU),
        ("ellipse", Curve::Ellipse { f, a: 4.0, b: 1.5 }, -1.0, 2.0),
        ("nurbs", Curve::Nurbs(nurbs), 0.0, 1.0),
    ]
}

fn kinds_surfaces() -> Vec<(&'static str, Surface, (f64, f64), (f64, f64))> {
    let f = Frame::new(Vec3::new(1.0, -2.0, 0.5), Vec3::new(0.3, 0.4, 1.0), Vec3::new(1.0, 0.0, 0.0)).unwrap();
    vec![
        ("plane", Surface::Plane { f }, (-3.0, 3.0), (-2.0, 4.0)),
        ("cylinder", Surface::Cylinder { f, r: 3.0 }, (0.0, TAU), (0.0, 5.0)),
        ("cone", Surface::Cone { f, r0: 4.0, k: -0.5 }, (0.0, TAU), (0.0, 6.0)),
        ("sphere", Surface::Sphere { f, r: 2.0 }, (0.0, TAU), (-1.2, 1.2)),
        ("torus", Surface::Torus { f, major: 6.0, minor: 1.5 }, (0.0, TAU), (0.0, TAU)),
    ]
}

fn right_handed(f: &Frame) -> f64 {
    f.x.cross(f.y).dist(f.z)
}

/// MEASURED on the first run: point errors at most 4.0e-15 mm over every sample of both maps; normals 6.2e-16; the
/// frames right-handed to 2.5e-16. Pinned at 1e-13 mm (positions of size ~10) and 1e-14 (unit vectors).
const KIND_PIN_P: f64 = 1e-13;

#[test]
fn every_curve_and_surface_kind_maps_exactly_under_a_motion_and_a_mirror() {
    let (n, d) = (Vec3::new(1.0, -2.0, 2.0) * (1.0 / 3.0), 1.7);
    let plane = Plane { normal: n, d };
    let m = motions()[3];
    let (mut wp, mut wn, mut wf) = (0.0f64, 0.0f64, 0.0f64);
    for (what, c, t0, t1) in kinds_curves() {
        let (cm, cr) = (c.transformed(&m).unwrap(), c.mirrored(&plane).unwrap());
        for i in 0..=64 {
            let t = t0 + (t1 - t0) * i as f64 / 64.0;
            wp = wp.max(cm.point(t).dist(m.apply_point(c.point(t))));
            wp = wp.max(cr.point(t).dist(reflect(n, d, c.point(t))));
        }
        if let Curve::Circle { f, .. } | Curve::Ellipse { f, .. } = cr {
            wf = wf.max(right_handed(&f));
        }
        println!("curve {what} ok");
    }
    for (what, s, (u0, u1), (v0, v1)) in kinds_surfaces() {
        let (sm, sr) = (s.transformed(&m).unwrap(), s.mirrored(&plane).unwrap());
        wf = wf.max(right_handed(sm.frame())).max(right_handed(sr.frame()));
        for i in 0..8 {
            for j in 0..8 {
                let (u, v) = (u0 + (u1 - u0) * (i as f64 + 0.5) / 8.0, v0 + (v1 - v0) * (j as f64 + 0.5) / 8.0);
                let (p, nn) = (s.point(u, v), s.normal(u, v).unwrap());
                wp = wp.max(sm.point(u, v).dist(m.apply_point(p)));
                wn = wn.max(sm.normal(u, v).unwrap().dist(m.apply_vector(nn)));
                // The mirrored surface at (u, -v) is the reflected point with the reflected normal (motion.rs's table).
                wp = wp.max(sr.point(u, -v).dist(reflect(n, d, p)));
                wn = wn.max(sr.normal(u, -v).unwrap().dist(reflect_v(n, nn)));
            }
        }
        println!("surface {what} ok");
    }
    println!("kinds: point {wp:e} normal {wn:e} frame {wf:e}");
    assert!(wp <= KIND_PIN_P && wn <= 1e-14 && wf <= 1e-14, "point {wp:e} normal {wn:e} frame {wf:e}");
}

#[test]
fn a_scaled_transform_and_a_zero_normal_refuse_by_name() {
    let b = box_(1.0, 1.0, 1.0, T).unwrap();
    let scaled = Transform::new(Quat::IDENTITY, 2.0, Vec3::ZERO).unwrap();
    assert_eq!(b.transformed(&scaled), Err(Refusal::Unsupported("scaled transform: a rigid motion has scale 1")));
    let zero = Plane { normal: Vec3::ZERO, d: 0.0 };
    assert!(matches!(b.mirrored(&zero), Err(Refusal::Degenerate(_))));
    let inf = Plane { normal: Vec3::X, d: f64::INFINITY };
    assert!(matches!(b.mirrored(&inf), Err(Refusal::Degenerate(_))));
}

// ---- T2: five rigid motions ----

#[test]
fn a_rigidly_moved_body_keeps_its_mass_and_names_and_its_inertia_rotates() {
    let (mut worst, mut wi) = (0.0f64, 0.0f64);
    for (what, b) in bodies() {
        for (i, m) in motions().iter().enumerate() {
            let b2 = b.transformed(m).unwrap();
            closed(what, &b2);
            let q = cols(|v| m.apply_vector(v));
            let (e, ei) = mass_check(&format!("{what} motion {i}"), &b, &b2, &q, |p| m.apply_point(p));
            (worst, wi) = (worst.max(e), wi.max(ei));
            for (f, f2) in b.faces.iter().zip(&b2.faces) {
                assert_eq!((f.id, f.name, &f.src, &f.also, f.reversed, f.uv), (f2.id, f2.name, &f2.src, &f2.also, f2.reversed, f2.uv));
            }
            assert_eq!(b.loops, b2.loops);
            assert_eq!(b.coedges, b2.coedges);
        }
    }
    println!("motion worst {worst:e} inertia {wi:e}");
    assert!(worst <= PIN && wi <= INERTIA_PIN, "worst {worst:e} inertia {wi:e}");
}

// ---- T3: mirrors ----

fn planes() -> Vec<(&'static str, Plane)> {
    vec![
        ("x = 0", Plane { normal: Vec3::X, d: 0.0 }),
        ("oblique", Plane::from_point_normal(Vec3::new(3.0, -1.0, 2.0), Vec3::new(1.0, 2.0, -2.0)).unwrap()),
    ]
}

/// A face's sample: a point on it and its outward normal (curved: the uv box's centre; planar: a tessellation
/// triangle's centroid, which lies on the plane).
fn samples(b: &Brep) -> Vec<(usize, Vec3, Vec3)> {
    let t = tessellate(b, 0.05, T).unwrap();
    let mut out = Vec::new();
    for (fi, f) in b.faces.iter().enumerate() {
        let sg = if f.reversed { -1.0 } else { 1.0 };
        match (f.surface, f.uv) {
            (Surface::Plane { f: pf }, _) => {
                let tri = t.face_of.iter().position(|&id| id == f.id).expect("a triangle of the face");
                let tr = t.mesh.triangles[tri];
                let c = (t.mesh.positions[tr[0] as usize] + t.mesh.positions[tr[1] as usize] + t.mesh.positions[tr[2] as usize]) * (1.0 / 3.0);
                out.push((fi, c, pf.z * sg));
            }
            (s, Some(uv)) => {
                let (u, v) = ((uv.u0 + uv.u1) * 0.5, (uv.v0 + uv.v1) * 0.5 + 0.13 * (uv.v1 - uv.v0));
                out.push((fi, s.point(u, v), s.normal(u, v).unwrap() * sg));
            }
            _ => panic!("trimmed"),
        }
    }
    out
}

#[test]
fn a_mirrored_body_is_valid_outward_and_its_inertia_is_the_reflected_one() {
    let (mut worst, mut wi) = (0.0f64, 0.0f64);
    let mut normal_err = 0.0f64;
    for (pw, plane) in planes() {
        let (n, d) = (plane.normal, plane.d);
        for (what, b) in bodies() {
            let b2 = b.mirrored(&plane).unwrap();
            closed(what, &b2);
            let q = cols(|v| reflect_v(n, v));
            let (e, ei) = mass_check(&format!("{what} in {pw}"), &b, &b2, &q, |p| reflect(n, d, p));
            (worst, wi) = (worst.max(e), wi.max(ei));
            // Outward: the mirrored face at M p has outward normal M (outward at p), for every face of every kind.
            let s2 = samples(&b2);
            for (fi, p, nn) in samples(&b) {
                let f2 = &b2.faces[fi];
                let sg = if f2.reversed { -1.0 } else { 1.0 };
                let mp = reflect(n, d, p);
                let got = match (f2.surface, f2.uv) {
                    (Surface::Plane { f }, _) => f.z * sg,
                    (s, Some(_)) => {
                        let (_, _, z) = s.frame().local(mp);
                        // Locate (u, v) of M p on the mirrored surface: u by angle, v by the kind's rule (v -> -v).
                        let (x, y, _) = s.frame().local(mp);
                        let u = y.atan2(x);
                        let v = match s {
                            Surface::Cylinder { .. } | Surface::Cone { .. } => z,
                            Surface::Sphere { r, .. } => (z / r).asin(),
                            Surface::Torus { major, .. } => z.atan2((x * x + y * y).sqrt() - major),
                            Surface::Plane { .. } => unreachable!(),
                        };
                        assert!(s.point(u, v).dist(mp) <= 1e-12, "{what} face {fi}: (u, v) located");
                        s.normal(u, v).unwrap() * sg
                    }
                    _ => panic!("trimmed"),
                };
                normal_err = normal_err.max(got.dist(reflect_v(n, nn)));
                assert!(matches!(f2.src, Source::Mirror { .. }), "{what}: a mirrored face's source is [mirror ..]");
            }
            // Plane and cylinder bodies: a point 1e-3 mm outside each face is Outside, 1e-3 inside Inside.
            let flat = b2.faces.iter().all(|f| matches!(f.surface, Surface::Plane { .. } | Surface::Cylinder { .. }));
            if flat {
                for (_, p, nn) in &s2 {
                    assert_eq!(point_in_solid(&b2, *p + *nn * 1e-3, T).unwrap(), Where::Outside, "{what} in {pw}: outside");
                    assert_eq!(point_in_solid(&b2, *p - *nn * 1e-3, T).unwrap(), Where::Inside, "{what} in {pw}: inside");
                }
            }
            let mut srcs: Vec<&Source> = b2.faces.iter().map(|f| &f.src).collect();
            srcs.sort();
            srcs.dedup();
            assert_eq!(srcs.len(), b2.faces.len(), "{what}: mirrored sources distinct");
        }
    }
    println!("mirror worst {worst:e} inertia {wi:e} outward normal {normal_err:e}");
    assert!(worst <= PIN && wi <= INERTIA_PIN, "worst {worst:e} inertia {wi:e}");
    assert!(normal_err <= 1e-14, "outward normal {normal_err:e}");
}

// ---- T4: a mirror of a mirror ----

/// The body with every face source set back to `orig`'s (the geometry and topology compared alone).
fn unnamed(mut b: Brep, orig: &Brep) -> Brep {
    for (f, o) in b.faces.iter_mut().zip(&orig.faces) {
        f.src = o.src.clone();
        f.also = o.also.clone();
    }
    b
}

/// MEASURED on the first run: on the oblique plane the twice-mirrored vertices are within 2.1e-14 mm (the holed plate;
/// 4.4e-16 to 2.7e-15 elsewhere) and its volume 1.3e-16 relative of the original's; pinned at 1e-13 mm and 1e-14. On a
/// coordinate plane through the origin the twice-mirrored body is the original bit for bit (x - 2x = -x is exact).
#[test]
fn a_mirror_of_a_mirror_is_the_original_bit_for_bit_on_a_coordinate_plane() {
    for (what, b) in bodies() {
        for n in [Vec3::X, Vec3::Y, Vec3::Z] {
            let p = Plane { normal: n, d: 0.0 };
            let mm = b.mirrored(&p).unwrap().mirrored(&p).unwrap();
            for f in &mm.faces {
                assert!(matches!(&f.src, Source::Mirror { of } if matches!(**of, Source::Mirror { .. })), "[mirror [mirror s]]");
            }
            assert_eq!(unnamed(mm, &b), b, "{what}: bit-equal geometry and topology");
        }
        let (_, ob) = planes()[1];
        let mm = b.mirrored(&ob).unwrap().mirrored(&ob).unwrap();
        let dv = b.vertices.iter().zip(&mm.vertices).map(|(a, c)| a.p.dist(c.p)).fold(0.0, f64::max);
        let dvol = rel(properties(&mm, T).unwrap().volume, properties(&b, T).unwrap().volume);
        println!("{what}: oblique twice: vertex {dv:e} volume {dvol:e}");
        assert!(dv <= 1e-13 && dvol <= 1e-14, "{what}: {dv:e} {dvol:e}");
        assert_eq!(mm.loops, b.loops);
        assert_eq!(mm.coedges, b.coedges);
    }
}
