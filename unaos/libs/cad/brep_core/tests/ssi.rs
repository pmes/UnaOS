//! VUGQUADRIC (LEDGER SR1325): brep_core's `intersect` table through geom_core's closed forms. Every returned brep
//! `Curve` is sampled at 64 points and lies on both brep surfaces (`Surface::distance`) within the pinned tolerance
//! (the measured worst case printed as `ssi: <case> max <x>`); the pairs still not closed-form keep their
//! `NotClosedForm { a, b }`; a tangent pair is `Undecided` by name; a parabola or hyperbola section is refused by name
//! until brep `Curve` has those variants (VUG-BREP-CONIC-EDGES, owed).

use brep_core::geom_core::Undecided;
use brep_core::primitives::{cone, torus};
use brep_core::{Curve, Frame, Intersection, Refusal, Surface, SurfaceKind, Tol, Vec3, difference, intersect};
use std::f64::consts::PI;

const T: Tol = Tol::DEFAULT;
/// The pinned on-both-surfaces tolerance (mm): measured worst case 8.882e-16 at 99a98dab6 + SR1325 (each test prints its
/// own), pinned at the next power of ten. The plan's target was 1e-12.
const PIN: f64 = 1e-15;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn frame(o: Vec3, z: Vec3) -> Frame {
    let hint = if z.cross(Vec3::X).mag() > 0.1 { Vec3::X } else { Vec3::Y };
    Frame::new(o, z, hint).unwrap()
}
fn plane(o: Vec3, n: Vec3) -> Surface {
    Surface::Plane { f: frame(o, n) }
}
/// The brep cone face nappe: radius r0 + k v >= 0 (where brep's single-nappe `Surface::distance` is exact).
fn on_nappe(s: &Surface, p: Vec3) -> bool {
    match s {
        Surface::Cone { f, r0, k } => r0 + k * f.local(p).2 >= 0.0,
        _ => true,
    }
}

/// The worst distance to both surfaces over 64 samples of each curve (lines over [-10, 10], kept to the face nappe).
fn on_both(case: &str, a: &Surface, b: &Surface, want: usize) -> Vec<Curve> {
    let Ok(Intersection::Curves(cs)) = intersect(a, b, T) else { panic!("{case}: {:?}", intersect(a, b, T)) };
    assert_eq!(cs.len(), want, "{case}: {cs:?}");
    let mut worst = 0.0f64;
    for c in &cs {
        for k in 0..64 {
            let t = match c {
                Curve::Line { .. } => -10.0 + 20.0 * k as f64 / 63.0,
                // CUT-CONE (SR1627): a parabola or hyperbola over the arc no farther than that from the axis.
                Curve::Conic(c) => {
                    let (lo, hi) = c.within(10.0).unwrap();
                    lo + (hi - lo) * k as f64 / 64.0
                }
                _ => 2.0 * PI * k as f64 / 64.0,
            };
            let p = c.point(t);
            if !(on_nappe(a, p) && on_nappe(b, p)) {
                continue;
            }
            worst = worst.max(a.distance(p)).max(b.distance(p));
        }
    }
    println!("ssi: {case} max {worst:.3e}");
    assert!(worst <= PIN, "{case}: {worst:e}");
    // Argument order does not matter (the table sorts by kind; a same-kind pair keeps its order).
    if a.kind() != b.kind() {
        assert_eq!(intersect(b, a, T), Ok(Intersection::Curves(cs.clone())), "{case}: order");
    }
    cs
}

/// A narrowing cone about z: radius 2 at z = 0, apex at z = 4 (r0 = 2, k = -0.5).
fn narrowing() -> Surface {
    Surface::Cone { f: Frame::WORLD, r0: 2.0, k: -0.5 }
}

#[test]
fn plane_cone_circle_ellipse_and_lines_through_brep() {
    let k = narrowing();
    let cs = on_both("plane/cone circle", &plane(v(0.0, 0.0, 1.0), Vec3::Z), &k, 1);
    assert!(matches!(cs[0], Curve::Circle { r, .. } if (r - 1.5).abs() < 1e-12), "{cs:?}");
    let g = 10f64.to_radians();
    let cs = on_both("plane/cone ellipse", &plane(v(0.0, 0.0, 1.0), v(0.0, g.sin(), g.cos())), &k, 1);
    // CUT-CONE (SR1627), old -> new: Curve::Ellipse -> Curve::Conic, whose parameter is the angle about the cone's axis.
    assert!(matches!(&cs[0], Curve::Conic(c) if c.closed()), "{cs:?}");
    // The plane y = 0 through the apex: two generators.
    let cs = on_both("plane/cone lines", &plane(v(0.0, 0.0, 4.0), Vec3::Y), &k, 2);
    assert!(cs.iter().all(|c| matches!(c, Curve::Line { .. })));
}

/// MEASURE condition (c): geom_core's cone is the double cone, brep's cone face lies on one nappe; a section wholly
/// on the far nappe is filtered (Empty), and of a hyperbola's two branches the far one is dropped.
#[test]
fn a_plane_cutting_only_the_far_nappe_is_empty() {
    let k = narrowing();
    // z = 6 is past the apex (r0 + k z = -1): the circle of radius 1 there is on the other nappe.
    assert_eq!(intersect(&plane(v(0.0, 0.0, 6.0), Vec3::Z), &k, T), Ok(Intersection::Empty));
    assert_eq!(intersect(&k, &plane(v(0.0, 0.0, 6.0), Vec3::Z), T), Ok(Intersection::Empty));
    // A coaxial cylinder of radius 1 meets the double cone at z = 2 (face nappe) and z = 6 (far): one circle.
    let cyl = Surface::Cylinder { f: Frame::WORLD, r: 1.0 };
    let cs = on_both("cylinder/cone face nappe only", &cyl, &k, 1);
    assert!(matches!(cs[0], Curve::Circle { f, .. } if (f.o.z - 2.0).abs() < 1e-12), "{cs:?}");
}

/// CUT-CONE (SR1627), old -> new: "parabola section (no parabola edge curve)" and "hyperbola section (no hyperbola edge curve)" -> the
/// sections themselves, the day this test named.
#[test]
fn parabola_and_hyperbola_sections_are_one_curve_each_on_the_face_s_nappe() {
    let k = Surface::Cone { f: Frame::WORLD, r0: 0.0, k: 1.0 }; // apex at the origin, 45 degrees
    let par = plane(v(0.0, 0.0, 3.0), v(0.0, 1.0, 1.0)); // y + z = 3: on the upper (face) nappe
    for c in on_both("plane/cone parabola", &par, &k, 1) {
        assert!(matches!(c, Curve::Conic(c) if !c.closed() && c.domain().1 - c.domain().0 > 6.28));
    }
    let hyp = plane(v(2.0, 0.0, 0.0), Vec3::X);
    for c in on_both("plane/cone hyperbola", &hyp, &k, 1) {
        assert!(matches!(c, Curve::Conic(c) if (c.domain().1 - c.domain().0 - core::f64::consts::PI).abs() < 1e-15));
    }
}

#[test]
fn coaxial_pairs_and_plane_torus_through_brep() {
    let cyl = Surface::Cylinder { f: Frame::WORLD, r: 1.0 };
    let sph = Surface::Sphere { f: Frame::WORLD, r: 2.0 };
    on_both("cylinder/sphere", &cyl, &sph, 2);
    let tor = Surface::Torus { f: Frame::WORLD, major: 3.0, minor: 1.0 };
    // The input curves.rs asserted refused before SR1325: the xy plane through the torus, circles rho = 2 and 4.
    let cs = on_both("plane/torus", &Surface::Plane { f: Frame::WORLD }, &tor, 2);
    let mut r: Vec<f64> = cs.iter().map(|c| if let Curve::Circle { r, .. } = c { *r } else { panic!("{c:?}") }).collect();
    r.sort_by(f64::total_cmp);
    assert!((r[0] - 2.0).abs() < 1e-12 && (r[1] - 4.0).abs() < 1e-12, "{r:?}");
    on_both("sphere/torus", &Surface::Sphere { f: Frame::WORLD, r: 10f64.sqrt() }, &tor, 2);
    on_both("sphere/sphere", &sph, &Surface::Sphere { f: frame(v(3.0, 0.0, 0.0), Vec3::Z), r: 2.0 }, 1);
    on_both("cone/torus", &narrowing(), &Surface::Torus { f: frame(v(0.0, 0.0, 1.0), Vec3::Z), major: 1.5, minor: 0.5 }, 2);
}

#[test]
fn tangent_pairs_refuse_undecided_and_the_rest_keep_not_closed_form() {
    let tor = Surface::Torus { f: Frame::WORLD, major: 3.0, minor: 1.0 };
    let cyl4 = Surface::Cylinder { f: Frame::WORLD, r: 4.0 };
    let tangent = |a, b| Err(Refusal::Undecided { a, b, why: Undecided::Tangent });
    assert_eq!(intersect(&cyl4, &tor, T), tangent(SurfaceKind::Cylinder, SurfaceKind::Torus));
    let s = |x: f64| Surface::Sphere { f: frame(v(x, 0.0, 0.0), Vec3::Z), r: 1.0 };
    assert_eq!(intersect(&s(0.0), &s(2.0), T), tangent(SurfaceKind::Sphere, SurfaceKind::Sphere));
    // Still not closed-form: an oblique plane on a torus, offset axes. A cylinder across a cone was one until CONE-CYL (SR1665): the two
    // mouths of a hole through a taper.
    let skew = Surface::Cylinder { f: frame(Vec3::ZERO, Vec3::X), r: 1.0 };
    let nc = |a, b| Err(Refusal::NotClosedForm { a, b });
    let across = intersect(&skew, &narrowing(), T);
    assert!(matches!(&across, Ok(Intersection::Curves(c)) if c.len() == 2 && c.iter().all(|c| matches!(c, Curve::ConeCyl(_)))), "{across:?}");
    let g = 30f64.to_radians();
    // CUT-TORUS (SR1720): a flat that slopes across a torus has its own curve; a hole across one has its own too (SPOKE, SR1755) while it keeps
    // inside the tube's height and does not lean.
    let sloped = intersect(&plane(Vec3::ZERO, v(0.0, g.sin(), g.cos())), &tor, T);
    assert!(matches!(&sloped, Ok(Intersection::Curves(c)) if !c.is_empty() && c.iter().all(|c| matches!(c, Curve::Torus(_)))), "{sloped:?}");
    assert_eq!(intersect(&skew, &tor, T), Err(Refusal::Unsupported(brep_core::spoke::OVER_TOP)));
    let leaning = Surface::Cylinder { f: frame(Vec3::ZERO, v(1.0, 0.0, 0.1)), r: 0.5 };
    assert_eq!(intersect(&leaning, &tor, T), nc(SurfaceKind::Cylinder, SurfaceKind::Torus));
    let off = Surface::Torus { f: frame(v(0.5, 0.0, 0.0), Vec3::Z), major: 3.0, minor: 1.0 };
    assert_eq!(intersect(&off, &narrowing(), T), nc(SurfaceKind::Cone, SurfaceKind::Torus));
    assert_eq!(intersect(&off, &s(0.0), T), nc(SurfaceKind::Sphere, SurfaceKind::Torus));
}

/// A boolean on a cone / torus face pair cannot succeed until M3 (BREP-TRIM, trimmed curved faces in classify and
/// split): before SR1325 it refused `NotClosedForm { Plane, Torus }` at the face-pair step; now the pair is closed-form
/// and the road refuses at its section step by this name.
#[test]
fn a_boolean_on_cone_and_torus_faces_still_refuses_until_m3() {
    let c = cone(2.0, 0.0, 4.0, T).unwrap();
    let t = torus(3.0, 1.0, T).unwrap();
    let got = difference(&c, &t, T);
    println!("ssi: difference(cone, torus) = {got:?}");
    assert_eq!(got.err(), Some(Refusal::Unsupported("section on a cone, sphere or torus face")));
}
