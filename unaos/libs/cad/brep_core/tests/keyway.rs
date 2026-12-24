//! CUT-CURVED (LEDGER SR1559): a keyway, a run-out keyway and a second keyway cut into a shaft's cylinder face. The
//! shaft is SR1520's: r 12 x 30 then r 8 x 30, revolved about z. A keyway is a 4 wide prism whose floor is 2.5 below
//! the r 12 surface's top (rho 9.5), so the removed volume is L A with A the cross-section of the circle above the
//! floor between the walls, by formula: A = a sqrt(R^2 - a^2) + R^2 asin(a/R) - 2 a zb (a 2, R 12, zb 9.5), and its
//! first moment about the axis Q = [(R^2 - zb^2) 2a - 2a^3/3] / 2. Each result validates with genus 0, keeps the
//! cylinder ONE face, holds the formula's volume to 1e-12 and centroid to 1e-12 mm, and tessellates watertight at two
//! chords; the refusals are the module docs' sentences.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::primitives::box_;
use brep_core::{
    Brep, Curve, EntityId, Frame, Profile, Refusal, Surface, Tol, Vec2, Vec3, difference, fillet, properties, revolve,
    shell, tessellate, trim, union, validate,
};
use common::{manifold_chi, mesh_volume};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 12.0;
const A: f64 = 2.0;
const ZB: f64 = 9.5;

fn poly(pts: &[(f64, f64)]) -> PLoop {
    let n = pts.len();
    let mut area = 0.0;
    let mut edges = Vec::new();
    for i in 0..n {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % n];
        area += (x0 * y1 - x1 * y0) / 2.0;
        edges.push(PEdge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) });
    }
    PLoop { edges, area }
}

/// The SR1520 shaft about z (the revolve's seam on +x).
fn shaft() -> Brep {
    let p = Profile { outer: poly(&[(0.0, 0.0), (12.0, 0.0), (12.0, 30.0), (8.0, 30.0), (8.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    let xz = Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    revolve(&p, &xz, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

fn moved(mut b: Brep, d: Vec3) -> Brep {
    for v in &mut b.vertices {
        v.p = v.p + d;
    }
    for e in &mut b.edges {
        match &mut e.curve {
            Curve::Line { o, .. } => *o = *o + d,
            Curve::Circle { f, .. } | Curve::Ellipse { f, .. } => f.o = f.o + d,
            Curve::Nurbs(_) | Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => panic!("no NURBS edge in a box"),
        }
    }
    for f in &mut b.faces {
        match &mut f.surface {
            Surface::Plane { f } | Surface::Cylinder { f, .. } | Surface::Cone { f, .. } | Surface::Sphere { f, .. } | Surface::Torus { f, .. } => {
                f.o = f.o + d
            }
        }
    }
    b
}

/// The keyway prism on +x (side 1.0) or -x (side -1.0), from z0 to z1, its floor at rho 9.5 and its top past the surface.
fn key(side: f64, z0: f64, z1: f64) -> Brep {
    let b = box_(3.5, 2.0 * A, z1 - z0, T).unwrap();
    let x0 = if side > 0.0 { ZB } else { -ZB - 3.5 };
    moved(b, Vec3::new(x0, -A, z0))
}

/// What an end mill as wide as the keyway of [`key`]`(-1, 5, 25)` leaves at its two ends: half rounds about lines along x.
fn round_end() -> Brep {
    let turn = brep_core::Transform::from_rotation(brep_core::Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_2).unwrap()).unwrap();
    let at = |z: f64| brep_core::primitives::cylinder(A, 3.5, T).unwrap().transformed(&turn).unwrap().transformed(&brep_core::Transform::from_translation(Vec3::new(-ZB - 3.5, 0.0, z))).unwrap();
    union(&union(&at(5.0), &key(-1.0, 5.0, 25.0), T).unwrap(), &at(25.0), T).unwrap()
}

fn v0() -> f64 {
    PI * (R * R * 30.0 + 64.0 * 30.0)
}

fn area_q() -> (f64, f64) {
    let a = A * (R * R - A * A).sqrt() + R * R * (A / R).asin() - 2.0 * A * ZB;
    let q = ((R * R - ZB * ZB) * 2.0 * A - 2.0 * A * A * A / 3.0) / 2.0;
    (a, q)
}

/// The shaft's centroid along z (each step a cylinder) and its volume.
fn shaft_zbar() -> f64 {
    (PI * 144.0 * 30.0 * 15.0 + PI * 64.0 * 30.0 * 45.0) / v0()
}

fn cut_faces(b: &Brep) -> Vec<u32> {
    (0..b.faces.len() as u32).filter(|&f| trim::is_cut(b, f)).collect()
}

/// Validate (genus 0), the volume and centroid against the removed prisms (side, z0, z1), one r 12 face, watertight.
fn check(b: &Brep, keys: &[(f64, f64, f64)]) {
    let rep = validate(b, T).expect("validate");
    assert_eq!(rep.genus, vec![0], "genus");
    let (a, q) = area_q();
    let mut v = v0();
    let (mut mx, mut mz) = (0.0, v0() * shaft_zbar());
    for &(side, z0, z1) in keys {
        let l = z1.min(30.0) - z0.max(0.0);
        v -= a * l;
        mx -= side * q * l;
        mz -= a * l * (z0.max(0.0) + z1.min(30.0)) / 2.0;
    }
    let m = properties(b, T).expect("mass");
    assert!(((m.volume - v) / v).abs() <= 1e-12, "volume {} vs {v}", m.volume);
    assert!((m.centroid.x - mx / v).abs() <= 1e-12, "centroid x {} vs {}", m.centroid.x, mx / v);
    assert!((m.centroid.z - mz / v).abs() <= 1e-12, "centroid z {} vs {}", m.centroid.z, mz / v);
    let r12: Vec<usize> = (0..b.faces.len()).filter(|&f| matches!(b.faces[f].surface, Surface::Cylinder { r, .. } if (r - R).abs() < 1e-9)).collect();
    assert_eq!(r12.len(), 1, "the r 12 cylinder stays one face");
    assert_eq!(cut_faces(b), vec![r12[0] as u32], "the r 12 face is the cut face");
    for chord in [0.05, 0.2] {
        let t = tessellate(b, chord, T).expect("tessellate");
        assert_eq!(manifold_chi(&t.mesh).expect("manifold"), 2, "chi at chord {chord}");
        let mv = mesh_volume(&t.mesh);
        assert!((mv - v).abs() <= chord * brep_core::area(b).unwrap(), "mesh volume {mv} vs {v}");
    }
}

#[test]
fn a_keyway_away_from_the_seam() {
    let b = difference(&shaft(), &key(-1.0, 5.0, 25.0), T).expect("keyway");
    check(&b, &[(-1.0, 5.0, 25.0)]);
    // The hole is an inner loop of the one cylinder face.
    let f = cut_faces(&b)[0];
    assert_eq!(b.faces[f as usize].inner.len(), 1);
}

#[test]
fn a_keyway_across_the_seam() {
    let b = difference(&shaft(), &key(1.0, 5.0, 25.0), T).expect("keyway");
    check(&b, &[(1.0, 5.0, 25.0)]);
    // The seam was cut through: the hole is part of the outer loop.
    let f = cut_faces(&b)[0];
    assert!(b.faces[f as usize].inner.is_empty());
}

#[test]
fn a_run_out_keyway() {
    let b = difference(&shaft(), &key(-1.0, -1.0, 25.0), T).expect("run-out keyway");
    check(&b, &[(-1.0, -1.0, 25.0)]);
}

#[test]
fn a_second_keyway_into_the_cut_face() {
    let one = difference(&shaft(), &key(1.0, 5.0, 25.0), T).expect("first");
    let two = difference(&one, &key(-1.0, 8.0, 20.0), T).expect("second");
    check(&two, &[(1.0, 5.0, 25.0), (-1.0, 8.0, 20.0)]);
}

#[test]
fn a_cut_face_another_cut_does_not_touch() {
    let one = difference(&shaft(), &key(-1.0, 5.0, 25.0), T).expect("keyway");
    // A 2 x 2 x 2 notch in the far end of the r 8 step: the cut r 12 face is copied untouched.
    let notch = moved(box_(2.0, 2.0, 2.0, T).unwrap(), Vec3::new(7.0, -1.0, 59.0));
    let two = difference(&one, &notch, T).expect("notch");
    let v = properties(&one, T).unwrap().volume;
    let seg = {
        // The notch is x 7..9 of the r 8 disc, y -1..1: the part inside the circle, by formula, times 1 (z 59..60).
        let a = 1.0f64;
        let inside = a * (64.0 - a * a).sqrt() + 64.0 * (a / 8.0).asin() - 2.0 * a * 7.0;
        inside * 1.0
    };
    let got = properties(&two, T).unwrap().volume;
    assert!(((v - seg) - got).abs() <= 1e-9 * v, "{got} vs {}", v - seg);
    // The notch also cuts the r 8 face; the r 12 face is still the one keyway cut it had.
    assert_eq!(cut_faces(&two).len(), 2);
}

#[test]
fn the_refusals_say_what_to_do() {
    let b = difference(&shaft(), &key(-1.0, 5.0, 25.0), T).expect("keyway");
    let f = cut_faces(&b)[0];
    // A fillet of the shoulder circle (an edge of the cut face).
    let ce = b.loops[b.faces[f as usize].outer as usize].coedges.iter().copied().find(|&c| {
        let e = &b.edges[b.coedges[c as usize].edge as usize];
        matches!(e.curve, Curve::Circle { .. }) && (b.vertices[e.v[0] as usize].p.z - 30.0).abs() < 1e-9
    });
    let e = b.edges[b.coedges[ce.expect("shoulder circle") as usize].edge as usize].id;
    // Old -> new (RIM-AFTER-CUT, SR1691): refused, `FILLET_CUT`; the circle is still whole, and so is the wall for the 5 mm to
    // the keyway. The step itself is 4 mm wide.
    assert!(fillet(&b, &[e], 1.0, T).is_ok());
    assert_eq!(fillet(&b, &[e], 5.5, T).map(|_| ()), Err(Refusal::RadiusTooLarge { edge: e, max: 4.0 }));
    // Along the keyway's own long edge on the shaft. Old -> new (ROOT-ON-ROUND, SR1938): refused, `FILLET_CUT`; it ends on square flats and rounds (root_on_round.rs). One
    // that ends on a round wall is refused in the same words.
    let long = b.loops[b.faces[f as usize].outer as usize].coedges.iter().chain(b.faces[f as usize].inner.iter().flat_map(|&l| &b.loops[l as usize].coedges)).copied().find(|&c| {
        let e = &b.edges[b.coedges[c as usize].edge as usize];
        matches!(e.curve, Curve::Line { .. }) && b.coedges.iter().filter(|x| x.edge == b.coedges[c as usize].edge).any(|x| b.loops[x.loop_ as usize].face != f)
    });
    let long = b.edges[b.coedges[long.expect("a long edge") as usize].edge as usize].id;
    assert!(brep_core::volume(&fillet(&b, &[long], 0.5, T).unwrap()).unwrap() < brep_core::volume(&b).unwrap());
    // The same keyway by an end mill, its ends half rounds.
    let b = difference(&b, &round_end(), T).unwrap();
    let long = b.edges.iter().find(|e| matches!(e.curve, Curve::Line { dir, .. } if dir.z.abs() > 0.5) && e.curve.point(e.t0).dist(e.curve.point(e.t1)) > 5.0 && fillet(&b, &[e.id], 0.5, T) == Err(Refusal::Unsupported(brep_core::fillet::FILLET_CUT))).expect("an edge that ends on a round").id;
    // SADDLE-ROUND (SR1817): told apart by the edge. A keyway or a slot leaves straight and round edges on a shaft, so of those the words blame the keyway
    // or the slot. Where two round faces cross, or a flat a ring, the edge is neither, and there may be no keyway at all (torus_cut.rs; doc_core cross.rs).
    assert!(matches!(b.edges.iter().find(|e| e.id == long).unwrap().curve, Curve::Line { .. }));
    let said = fillet(&b, &[long], 0.5, T).unwrap_err().words();
    assert_eq!(said, "the edge runs along a round face that has been cut or joined to, and a rounding or a chamfer does not follow it there; leave it square, or, where the edge is already there before that cut, ease it first");
    assert_ne!(said, brep_core::fillet::EDGE_BENDS);
    let top = b.faces.iter().find(|x| matches!(x.surface, Surface::Plane { f } if (f.o.z - 60.0).abs() < 1e-9)).expect("top").id;
    assert_eq!(shell(&b, top, 1.0, T), Err(Refusal::Unsupported(brep_core::shell::SHELL_CUT)));
    assert!(brep_core::shell::SHELL_CUT.contains("shell the body first"));
    // Two cut shafts on one cylinder: coincident cut faces. Old -> new (COLLAR-OVER-CUT, SR1726): with the plain shaft it was refused the
    // same way; a whole band over the cut one is built, and the two are the plain shaft.
    let other = b.transformed(&brep_core::Transform::from_rotation(brep_core::Quat::from_axis_angle(Vec3::Z, 1.0).unwrap()).unwrap()).unwrap();
    match union(&b, &other, T) {
        Err(Refusal::Contact { what, .. }) => assert_eq!(what, brep_core::boolean::COSURFACE_CUT),
        other => panic!("expected the coincident-cut refusal, got {other:?}"),
    }
    let (whole, want) = (union(&b, &shaft(), T).unwrap(), brep_core::volume(&shaft()).unwrap());
    validate(&whole, T).unwrap();
    assert!((brep_core::volume(&whole).unwrap() - want).abs() <= 1e-13 * want);
    // The walk refuses a loop that goes round the axis without closing (the cut face's outer loop cut to its bottom
    // circle alone).
    let mut w = b.clone();
    let lp = w.faces[f as usize].outer as usize;
    let circ = w.loops[lp].coedges.iter().copied().find(|&c| matches!(w.edges[w.coedges[c as usize].edge as usize].curve, Curve::Circle { .. })).unwrap();
    w.loops[lp].coedges = vec![circ];
    assert_eq!(trim::unrolled(&w, f), Err(Refusal::Unsupported(trim::WINDS)));
    assert!(trim::WINDS.contains("cut it in two steps"));
}

#[test]
fn every_uncut_cylinder_face_is_its_box() {
    let s = shaft();
    for f in 0..s.faces.len() as u32 {
        assert!(!trim::is_cut(&s, f));
        if s.faces[f as usize].uv.is_some() {
            assert_eq!(trim::uv_region(&s, f).unwrap(), trim::Region::Box(s.faces[f as usize].uv.unwrap()));
        }
    }
}

