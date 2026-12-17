//! VUGQUADRIC (LEDGER SR1325): the quadric forms and the closed-form surface/surface table. Every returned curve is
//! sampled at 64 points and every sample's distance to BOTH surfaces (each form's own closed-form `distance`, i.e. the
//! surface's defining equation) is at most the pinned tolerance; the measured worst case is printed
//! (`quadric: <case> max <x>`). The geometric references are named per test.

use geom_core::quadric::{Cone, Conic, Cylinder, Revolution, Sphere, Torus};
use geom_core::{
    CirclePlane, Degenerate, Line, LineCylinder, Plane, SsiRefusal, SurfaceMeet, Tol, Undecided, Vec3, circle_plane,
    coaxial, line_cylinder, plane_cone, plane_cylinder, plane_sphere, plane_torus, sphere_sphere,
};
use std::f64::consts::{FRAC_PI_4, PI};

const T: Tol = Tol::DEFAULT;
/// The pinned on-both-surfaces tolerance (mm): measured worst case 1.332e-15 over every case below at 99a98dab6 +
/// SR1325 (each test prints its own), pinned at the next power of ten. The plan's target was 1e-12.
const PIN: f64 = 1e-14;
/// The parabola returned inside the band (|gamma - beta| <= tol.ang) drops the E x^2 term of the section. On the exact
/// construction (the normal (0, 1, 1) against slope 1) E is one rounding of zero: measured 1.332e-15, pinned 1e-14.
const PIN_PARABOLA: f64 = 1e-14;
/// At the band's edge (0.5 tol.ang off the generator direction) the dropped E is about 1e-9 and the parabola leaves
/// the true section by about E x^2 over the samples (|t| <= 5 mm across the axis): measured 2.166e-9 mm, pinned 1e-8.
/// 1e-12 is NOT met there, by construction of the band: the parabola is the band's representative, as the circle is
/// for the near-circular ellipses of plane / cylinder; the deviation stays three decades under Tol.lin (1e-6).
const PIN_BAND_EDGE: f64 = 1e-8;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn plane(p: Vec3, n: Vec3) -> Plane {
    Plane::from_point_normal(p, n).unwrap()
}
fn zcone(apex_z: f64, slope: f64) -> Cone {
    Cone::new(v(0.0, 0.0, apex_z), Vec3::Z, slope).unwrap()
}
fn ztorus(major: f64, minor: f64) -> Torus {
    Torus::new(Vec3::ZERO, Vec3::Z, major, minor).unwrap()
}
fn zcyl(r: f64) -> Cylinder {
    Cylinder::new(Line::new(Vec3::ZERO, Vec3::Z).unwrap(), r).unwrap()
}

/// 64 parameters per curve kind: a full turn for closed curves, [-10, 10] for a line, [-5, 5] across a parabola's
/// axis, [-2, 2] of hyperbolic angle.
fn params(c: &Conic) -> Vec<f64> {
    let (lo, hi, closed) = match c {
        Conic::Circle(_) | Conic::Ellipse(_) => (0.0, 2.0 * PI, true),
        Conic::Line(_) => (-10.0, 10.0, false),
        Conic::Parabola(_) => (-5.0, 5.0, false),
        Conic::Hyperbola(_) => (-2.0, 2.0, false),
    };
    let n = if closed { 64.0 } else { 63.0 };
    (0..64).map(|k| lo + (hi - lo) * k as f64 / n).collect()
}

/// The worst distance of the curves' 64 samples to both surfaces, printed, asserted under `pin`.
fn on_both(case: &str, cs: &[Conic], a: &dyn Fn(Vec3) -> f64, b: &dyn Fn(Vec3) -> f64, pin: f64) {
    let mut worst = 0.0f64;
    for c in cs {
        for t in params(c) {
            let p = c.point(t);
            worst = worst.max(a(p)).max(b(p));
        }
    }
    println!("quadric: {case} max {worst:.3e}");
    assert!(worst <= pin, "{case}: {worst:e} > {pin:e}");
}

fn curves(m: Result<SurfaceMeet, SsiRefusal>) -> Vec<Conic> {
    match m {
        Ok(SurfaceMeet::Curves(cs)) => cs,
        other => panic!("{other:?}"),
    }
}

fn circle_radii(cs: &[Conic]) -> Vec<(f64, f64)> {
    cs.iter()
        .map(|c| match c {
            Conic::Circle(k) => (k.centre.z, k.radius),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * (1.0 + b.abs())
}

// ---- plane / cone ------------------------------------------------------------------------------------------------

/// Reference: the cone's definition rho = slope |z - z_apex|; the double cone answers on both nappes.
#[test]
fn plane_cone_circle_on_either_nappe() {
    let k = zcone(0.0, 0.5);
    for z in [4.0, -4.0] {
        let pl = plane(v(0.0, 0.0, z), Vec3::Z);
        let cs = curves(plane_cone(&pl, &k, T));
        assert_eq!(circle_radii(&cs).len(), 1);
        let (cz, r) = circle_radii(&cs)[0];
        assert!(near(cz, z) && near(r, 2.0), "{cz} {r}");
        on_both(&format!("plane/cone circle z={z}"), &cs, &|p| pl.signed_distance(p).abs(), &|p| k.distance(p), PIN);
    }
}

/// Reference: Dandelin's theorem (G. P. Dandelin, 1822): a plane at angle beta_p to the axis of a right circular cone
/// of half-angle alpha cuts a conic of eccentricity e = cos(beta_p) / cos(alpha): < 1 ellipse, = 1 parabola, > 1
/// hyperbola. With gamma the normal's angle to the axis, cos(beta_p) = sin(gamma).
#[test]
fn plane_cone_ellipse_parabola_hyperbola_by_dandelin() {
    let k = zcone(0.0, 1.0); // alpha = 45 degrees
    let cos_alpha = FRAC_PI_4.cos();
    // Ellipse: gamma = 20 degrees.
    let g = 20f64.to_radians();
    let pl = plane(v(0.0, 0.0, 3.0), v(0.0, g.sin(), g.cos()));
    let cs = curves(plane_cone(&pl, &k, T));
    let Conic::Ellipse(e) = cs[0] else { panic!("{cs:?}") };
    let ecc = (1.0 - (e.b / e.a).powi(2)).sqrt();
    assert!(near(ecc, g.sin() / cos_alpha), "ellipse e {ecc}");
    on_both("plane/cone ellipse", &cs, &|p| pl.signed_distance(p).abs(), &|p| k.distance(p), PIN);
    // Parabola: the plane parallel to a generator (gamma = beta = 45 degrees).
    let pl = plane(v(0.0, 0.0, 3.0), v(0.0, 1.0, 1.0));
    let cs = curves(plane_cone(&pl, &k, T));
    assert!(matches!(cs[..], [Conic::Parabola(_)]), "{cs:?}");
    on_both("plane/cone parabola", &cs, &|p| pl.signed_distance(p).abs(), &|p| k.distance(p), PIN_PARABOLA);
    // Hyperbola: the plane x = 2 parallel to the axis; x^2 + y^2 = z^2 gives z^2 - y^2 = 4 (a = b = 2, e = sqrt 2).
    let pl = plane(v(2.0, 0.0, 0.0), Vec3::X);
    let cs = curves(plane_cone(&pl, &k, T));
    let [Conic::Hyperbola(h1), Conic::Hyperbola(h2)] = cs[..] else { panic!("{cs:?}") };
    assert!(near(h1.a, 2.0) && near(h1.b, 2.0), "{h1:?}");
    let ecc = (1.0 + (h1.b / h1.a).powi(2)).sqrt();
    assert!(near(ecc, 1.0 / cos_alpha), "hyperbola e {ecc}");
    // One branch on each nappe.
    assert!(h1.point(0.0).z * h2.point(0.0).z < 0.0, "{h1:?} {h2:?}");
    on_both("plane/cone hyperbola", &cs, &|p| pl.signed_distance(p).abs(), &|p| k.distance(p), PIN);
}

/// The plane through the apex. Reference: the plane containing the axis cuts the two generators at +-alpha to the
/// axis (an angle of 2 alpha between them); the plane perpendicular to the axis meets the cone at the apex alone; the
/// plane through a generator perpendicular to the meridian plane is tangent along it.
#[test]
fn plane_through_the_apex_lines_point_or_tangent() {
    let m = 0.5f64;
    let k = zcone(0.0, m);
    let cs = curves(plane_cone(&plane(Vec3::ZERO, Vec3::Y), &k, T));
    let [Conic::Line(l1), Conic::Line(l2)] = cs[..] else { panic!("{cs:?}") };
    let angle = l1.dir.dot(l2.dir).clamp(-1.0, 1.0).acos();
    let full = 2.0 * m.atan();
    assert!(near(angle, full) || near(angle, PI - full), "{angle} vs {full}");
    on_both("plane/cone axis plane lines", &cs, &|p| p.y.abs(), &|p| k.distance(p), PIN);
    assert_eq!(plane_cone(&plane(Vec3::ZERO, Vec3::Z), &k, T), Ok(SurfaceMeet::Point(Vec3::ZERO)));
    // slope 1: the generator (1, 0, 1); the tangent plane's normal (cos th, 0, -sin th) at th = 45 degrees.
    let k = zcone(0.0, 1.0);
    let at = |d: f64| plane(Vec3::ZERO, v((FRAC_PI_4 + d).cos(), 0.0, -(FRAC_PI_4 + d).sin()));
    let tangent = Err(SsiRefusal::Undecided(Undecided::Tangent));
    assert_eq!(plane_cone(&at(0.0), &k, T), tangent);
    assert_eq!(plane_cone(&at(0.5 * T.ang), &k, T), tangent);
    assert_eq!(plane_cone(&at(-0.5 * T.ang), &k, T), tangent);
    // 100 tol.ang either way: the right branch, never the other (steeper normal: apex only; shallower: two lines).
    assert_eq!(plane_cone(&at(100.0 * T.ang), &k, T), Ok(SurfaceMeet::Point(Vec3::ZERO)));
    let cs = curves(plane_cone(&at(-100.0 * T.ang), &k, T));
    assert!(matches!(cs[..], [Conic::Line(_), Conic::Line(_)]), "{cs:?}");
}

/// Around the parabola band: half a tol.ang off the generator direction is still the parabola; 100 tol.ang off is the
/// ellipse on one side and the hyperbola on the other (Dandelin: e crosses 1 there).
#[test]
fn parabola_band_and_its_neighbours() {
    let k = zcone(0.0, 1.0);
    let at = |d: f64| plane(v(0.0, 0.0, 3.0), v(0.0, (FRAC_PI_4 + d).sin(), (FRAC_PI_4 + d).cos()));
    let cs = curves(plane_cone(&at(0.5 * T.ang), &k, T));
    assert!(matches!(cs[..], [Conic::Parabola(_)]), "{cs:?}");
    let pl = at(0.5 * T.ang);
    on_both("plane/cone parabola band edge", &cs, &|p| pl.signed_distance(p).abs(), &|p| k.distance(p), PIN_BAND_EDGE);
    assert!(matches!(curves(plane_cone(&at(-100.0 * T.ang), &k, T))[..], [Conic::Ellipse(_)]));
    assert!(matches!(curves(plane_cone(&at(100.0 * T.ang), &k, T))[..], [Conic::Hyperbola(_), Conic::Hyperbola(_)]));
}

// ---- coaxial -----------------------------------------------------------------------------------------------------

fn coax(case: &str, a: Revolution, b: Revolution, want: &[(f64, f64)]) {
    let cs = curves(coaxial(&a, &b, T));
    let got = circle_radii(&cs);
    assert_eq!(got.len(), want.len(), "{case}: {got:?}");
    for ((z, r), (wz, wr)) in got.iter().zip(want) {
        assert!(near(*z, *wz) && near(*r, *wr), "{case}: {got:?} vs {want:?}");
    }
    on_both(case, &cs, &|p| a.distance(p), &|p| b.distance(p), PIN);
    // Argument order does not change the set.
    assert_eq!(circle_radii(&curves(coaxial(&b, &a, T))).len(), want.len());
}

/// References: Pythagoras on the meridian half-plane (rho, z) of the common axis.
#[test]
fn coaxial_pairs_meet_in_circles() {
    let s5 = 5f64.sqrt();
    let sph = |z: f64, r: f64| Revolution::Sphere(Sphere::new(v(0.0, 0.0, z), r).unwrap());
    coax("cylinder 2 / sphere 3", Revolution::Cylinder(zcyl(2.0)), sph(0.0, 3.0), &[(-s5, 2.0), (s5, 2.0)]);
    // rho = 0.5 |z| = 1 on both nappes.
    coax("cylinder 1 / cone", Revolution::Cylinder(zcyl(1.0)), Revolution::Cone(zcone(0.0, 0.5)), &[(-2.0, 1.0), (2.0, 1.0)]);
    // Sphere R 2 at the apex of a 30 degree cone: z = +-R cos 30, rho = R sin 30.
    let m = 30f64.to_radians().tan();
    let c30 = 2.0 * 30f64.to_radians().cos();
    coax("cone 30 / sphere at apex", Revolution::Cone(zcone(0.0, m)), sph(0.0, 2.0), &[(-c30, 1.0), (c30, 1.0)]);
    // R_s^2 = R^2 + r^2 = 26: rho^2 - (rho - 5)^2 = 25 gives rho = 5, z = +-1.
    coax("sphere / torus", sph(0.0, 26f64.sqrt()), Revolution::Torus(ztorus(5.0, 1.0)), &[(-1.0, 5.0), (1.0, 5.0)]);
    let z = 0.75f64.sqrt();
    coax("cylinder 4.5 / torus 5 1", Revolution::Cylinder(zcyl(4.5)), Revolution::Torus(ztorus(5.0, 1.0)), &[(-z, 4.5), (z, 4.5)]);
    // Cone apex z = -5, slope 1: rho = z + 5 on (rho - 5)^2 + z^2 = 1 gives z = +-1/sqrt 2, rho = 5 +- 1/sqrt 2.
    let h = 0.5f64.sqrt();
    coax("cone / torus", Revolution::Cone(zcone(-5.0, 1.0)), Revolution::Torus(ztorus(5.0, 1.0)), &[(-h, 5.0 - h), (h, 5.0 + h)]);
    // Two tori R 5 r 1 at z = 0 and z = 1: z = 0.5, rho = 5 +- sqrt 0.75.
    let t2 = Revolution::Torus(Torus::new(v(0.0, 0.0, 1.0), Vec3::Z, 5.0, 1.0).unwrap());
    coax("torus / torus", Revolution::Torus(ztorus(5.0, 1.0)), t2, &[(0.5, 5.0 - z), (0.5, 5.0 + z)]);
}

#[test]
fn coaxial_point_tangent_coincident_and_refusals() {
    // Two cones sharing an apex meet there alone.
    let (k1, k2) = (Revolution::Cone(zcone(0.0, 0.5)), Revolution::Cone(zcone(0.0, 1.0)));
    assert_eq!(coaxial(&k1, &k2, T), Ok(SurfaceMeet::Point(Vec3::ZERO)));
    // Cylinder R + r against torus (5, 1): tangent along a circle; within the band; past it empty.
    let tor = Revolution::Torus(ztorus(5.0, 1.0));
    let tangent = Err(SsiRefusal::Undecided(Undecided::Tangent));
    assert_eq!(coaxial(&Revolution::Cylinder(zcyl(6.0)), &tor, T), tangent);
    assert_eq!(coaxial(&Revolution::Cylinder(zcyl(6.0 + 0.5 * T.lin)), &tor, T), tangent);
    assert_eq!(coaxial(&Revolution::Cylinder(zcyl(6.0 + 100.0 * T.lin)), &tor, T), Ok(SurfaceMeet::Empty));
    assert_eq!(coaxial(&tor, &tor, T), Ok(SurfaceMeet::Coincident));
    assert_eq!(coaxial(&k1, &k1, T), Ok(SurfaceMeet::Coincident));
    // Axes apart by 10 tol.lin, or turned by 10 tol.ang: no closed form here.
    let off = Revolution::Cylinder(Cylinder::new(Line::new(v(10.0 * T.lin, 0.0, 0.0), Vec3::Z).unwrap(), 1.0).unwrap());
    let sph = Revolution::Sphere(Sphere::new(Vec3::ZERO, 2.0).unwrap());
    assert_eq!(coaxial(&off, &sph, T), Err(SsiRefusal::NotClosedForm));
    let tilt = Revolution::Cone(Cone::new(Vec3::ZERO, v(10.0 * T.ang, 0.0, 1.0), 1.0).unwrap());
    assert_eq!(coaxial(&tilt, &tor, T), Err(SsiRefusal::NotClosedForm));
    assert_eq!(coaxial(&sph, &sph, T), Err(SsiRefusal::NotClosedForm));
    // A sphere through the cone's apex: the apex beside a circle (rho = z / 2 on rho^2 + (z - 1)^2 = 1, z = 1.6).
    let s1 = Revolution::Sphere(Sphere::new(v(0.0, 0.0, 1.0), 1.0).unwrap());
    assert_eq!(coaxial(&s1, &k1, T), Err(SsiRefusal::Undecided(Undecided::OnAxis)));
}

// ---- plane / torus, sphere / sphere ------------------------------------------------------------------------------

/// Reference: the meridian circle (rho - R)^2 + z^2 = r^2 at the plane's height.
#[test]
fn plane_torus_with_the_normal_on_the_axis() {
    let tor = ztorus(5.0, 1.0);
    let at = |z: f64| plane(v(0.0, 0.0, z), Vec3::Z);
    let s = 0.75f64.sqrt();
    for (z, want) in [(0.0, [4.0, 6.0]), (0.5, [5.0 - s, 5.0 + s])] {
        let pl = at(z);
        let cs = curves(plane_torus(&pl, &tor, T));
        let got: Vec<f64> = circle_radii(&cs).iter().map(|c| c.1).collect();
        let mut got = got;
        got.sort_by(f64::total_cmp);
        assert!(got.len() == 2 && near(got[0], want[0]) && near(got[1], want[1]), "z {z}: {got:?}");
        on_both(&format!("plane/torus z={z}"), &cs, &|p| pl.signed_distance(p).abs(), &|p| tor.distance(p), PIN);
    }
    assert_eq!(plane_torus(&at(1.0), &tor, T), Err(SsiRefusal::Undecided(Undecided::Tangent)));
    assert_eq!(plane_torus(&at(1.5), &tor, T), Ok(SurfaceMeet::Empty));
    let oblique = plane(Vec3::ZERO, v(0.0, 30f64.to_radians().sin(), 30f64.to_radians().cos()));
    assert_eq!(plane_torus(&oblique, &tor, T), Err(SsiRefusal::NotClosedForm));
}

/// Reference: the radical plane at x = (d^2 + R1^2 - R2^2) / (2 d) from the first centre, circle radius sqrt(R1^2 - x^2).
#[test]
fn sphere_sphere_radical_circle_tangent_and_empty() {
    let s = |x: f64, r: f64| Sphere::new(v(x, 0.0, 0.0), r).unwrap();
    let (a, b) = (s(0.0, 3.0), s(4.0, 2.0));
    let cs = curves(sphere_sphere(&a, &b, T));
    let [Conic::Circle(k)] = cs[..] else { panic!("{cs:?}") };
    let x = (16.0 + 9.0 - 4.0) / 8.0;
    assert!(near(k.centre.x, x) && near(k.radius, (9.0 - x * x).sqrt()), "{k:?}");
    on_both("sphere/sphere", &cs, &|p| a.distance(p), &|p| b.distance(p), PIN);
    let tangent = Err(SsiRefusal::Undecided(Undecided::Tangent));
    assert_eq!(sphere_sphere(&a, &s(5.0, 2.0), T), tangent);
    assert_eq!(sphere_sphere(&a, &s(1.0, 2.0), T), tangent);
    assert_eq!(sphere_sphere(&a, &s(6.0, 2.0), T), Ok(SurfaceMeet::Empty));
    assert_eq!(sphere_sphere(&a, &s(0.5, 1.0), T), Ok(SurfaceMeet::Empty));
    assert_eq!(sphere_sphere(&a, &s(0.0, 3.0), T), Ok(SurfaceMeet::Coincident));
    assert_eq!(sphere_sphere(&a, &s(0.0, 2.0), T), Ok(SurfaceMeet::Empty));
}

// ---- the moved closed forms --------------------------------------------------------------------------------------

/// References: the line / cylinder quadratic (x = +-sqrt(r^2 - y^2) on y = 1, r = 2); a cos t + b sin t = c solved by
/// acos; the plane / cylinder ellipse with semi-major r / |n . z|; the plane / sphere circle sqrt(R^2 - d^2).
#[test]
fn moved_closed_forms_answer_as_before() {
    let c = zcyl(2.0);
    let l = |y: f64| Line::new(v(-5.0, y, 0.0), Vec3::X).unwrap();
    let s3 = 3f64.sqrt();
    let LineCylinder::Two(t0, t1) = line_cylinder(&l(1.0), &c, T) else { panic!() };
    assert!(near(t0, 5.0 - s3) && near(t1, 5.0 + s3), "{t0} {t1}");
    assert!(matches!(line_cylinder(&l(2.0), &c, T), LineCylinder::Tangent(t) if near(t, 5.0)));
    assert_eq!(line_cylinder(&l(3.0), &c, T), LineCylinder::Miss);
    assert_eq!(line_cylinder(&Line::new(v(2.0, 0.0, 0.0), Vec3::Z).unwrap(), &c, T), LineCylinder::On);
    assert_eq!(line_cylinder(&Line::new(v(3.0, 0.0, 0.0), Vec3::Z).unwrap(), &c, T), LineCylinder::Miss);

    let cp = |p: Plane| circle_plane(Vec3::ZERO, Vec3::X, Vec3::Y, 1.0, &p, T);
    let CirclePlane::Two(a0, a1) = cp(plane(v(0.5, 0.0, 0.0), Vec3::X)) else { panic!() };
    assert!(near(a0, -PI / 3.0) && near(a1, PI / 3.0), "{a0} {a1}");
    assert_eq!(cp(plane(v(1.0, 0.0, 0.0), Vec3::X)), CirclePlane::Tangent(0.0));
    assert!(matches!(cp(plane(v(-1.0, 0.0, 0.0), Vec3::X)), CirclePlane::Tangent(t) if near(t, PI)));
    assert_eq!(cp(plane(Vec3::ZERO, Vec3::Z)), CirclePlane::On);
    assert_eq!(cp(plane(v(2.0, 0.0, 0.0), Vec3::X)), CirclePlane::Miss);

    let pcyl = |pl: &Plane| match plane_cylinder(pl, &c, T).unwrap() {
        SurfaceMeet::Curves(cs) => cs,
        o => panic!("{o:?}"),
    };
    let pl = plane(v(0.0, 0.0, 1.0), Vec3::Z);
    let cs = pcyl(&pl);
    assert!(matches!(cs[..], [Conic::Circle(k)] if near(k.radius, 2.0) && near(k.centre.z, 1.0)));
    on_both("plane/cylinder circle", &cs, &|p| pl.signed_distance(p).abs(), &|p| c.distance(p), PIN);
    let pl = plane(v(1.0, 0.0, 0.0), Vec3::X);
    let cs = pcyl(&pl);
    assert!(matches!(cs[..], [Conic::Line(_), Conic::Line(_)]));
    on_both("plane/cylinder lines", &cs, &|p| pl.signed_distance(p).abs(), &|p| c.distance(p), PIN);
    let g = 30f64.to_radians();
    let pl = plane(v(0.0, 0.0, 1.0), v(0.0, g.sin(), g.cos()));
    let cs = pcyl(&pl);
    let [Conic::Ellipse(e)] = cs[..] else { panic!("{cs:?}") };
    assert!(near(e.a, 2.0 / g.cos()) && near(e.b, 2.0), "{e:?}");
    on_both("plane/cylinder ellipse", &cs, &|p| pl.signed_distance(p).abs(), &|p| c.distance(p), PIN);

    let s = Sphere::new(Vec3::ZERO, 3.0).unwrap();
    let pl = plane(v(0.0, 0.0, 2.0), Vec3::Z);
    let SurfaceMeet::Curves(cs) = plane_sphere(&pl, &s, T) else { panic!() };
    assert!(matches!(cs[..], [Conic::Circle(k)] if near(k.radius, 5f64.sqrt())));
    on_both("plane/sphere circle", &cs, &|p| pl.signed_distance(p).abs(), &|p| s.distance(p), PIN);
    assert_eq!(plane_sphere(&plane(v(0.0, 0.0, 3.0), Vec3::Z), &s, T), SurfaceMeet::Point(v(0.0, 0.0, 3.0)));
    assert_eq!(plane_sphere(&plane(v(0.0, 0.0, 4.0), Vec3::Z), &s, T), SurfaceMeet::Empty);
}

#[test]
fn constructors_refuse_by_name() {
    let ax = Line { point: Vec3::ZERO, dir: Vec3::ZERO };
    assert_eq!(Cylinder::new(ax, 1.0), Err(Degenerate::ZeroVector));
    assert_eq!(Cylinder::new(Line::new(Vec3::ZERO, Vec3::Z).unwrap(), 0.0), Err(Degenerate::ZeroRadius));
    assert_eq!(Cone::new(Vec3::ZERO, Vec3::Z, 0.0), Err(Degenerate::ZeroRadius));
    assert_eq!(Cone::new(Vec3::ZERO, Vec3::ZERO, 1.0), Err(Degenerate::ZeroVector));
    assert_eq!(Cone::new(v(f64::NAN, 0.0, 0.0), Vec3::Z, 1.0), Err(Degenerate::NonFinite));
    // brep_core's apex o - z r0 / k with k = 0 is at infinity.
    assert_eq!(Cone::new(v(0.0, 0.0, f64::INFINITY), Vec3::Z, 1.0), Err(Degenerate::NonFinite));
    assert_eq!(Sphere::new(Vec3::ZERO, f64::INFINITY), Err(Degenerate::NonFinite));
    assert_eq!(Torus::new(Vec3::ZERO, Vec3::Z, 5.0, -1.0), Err(Degenerate::ZeroRadius));
}
