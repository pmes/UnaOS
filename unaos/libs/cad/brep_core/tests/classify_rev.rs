//! MESH-QUADRIC (LEDGER SR1522): `point_in_solid` on cone, sphere and torus faces against the exact membership of two
//! revolved bodies about z (radius rho, height z):
//! - the shaft: a 1 x 1 chamfer (cone) from rho 7 at z 0 to rho 8 at z 1, the r 8 cylinder to z 10, a concave r 1
//!   shoulder fillet (torus, centre (9, 10)) to (9, 11), the shoulder plane out to rho 12, the r 12 cylinder to z 15,
//!   and a hemispherical cap r 12 about (0, 15) (sphere, its pole on the axis);
//! - the ring torus: the disc r 2 at rho 10 revolved a full turn (both of its seams).
//! Each sample is the analytic answer or it is a red; samples within 1e-3 of a boundary are skipped (the classifier's
//! band is 1e-6) and counted.

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Arc2, EntityId, Frame, Profile, Tol, Vec2, Vec3, Where, point_in_solid, revolve, validate};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

fn xz() -> Frame {
    Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap()
}

enum P {
    L,
    /// An arc to the next point: centre, radius, start angle, sweep.
    A(f64, f64, f64, f64, f64),
}

/// A loop of lines and arcs from its pieces' start points (its area by the shoelace and each arc's own term).
fn lp(pieces: &[(f64, f64, P)]) -> PLoop {
    let n = pieces.len();
    let mut area = 0.0;
    let mut edges = Vec::new();
    for i in 0..n {
        let (x0, y0, ref p) = pieces[i];
        let (x1, y1, _) = pieces[(i + 1) % n];
        match *p {
            P::L => {
                area += (x0 * y1 - x1 * y0) / 2.0;
                edges.push(PEdge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) });
            }
            P::A(cx, cy, r, start, sweep) => {
                let end = start + sweep;
                area += 0.5 * (r * r * sweep + cx * r * (end.sin() - start.sin()) - cy * r * (end.cos() - start.cos()));
                let arc = Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep };
                edges.push(PEdge::Arc { arc, src: EntityId(i as u32) });
            }
        }
    }
    PLoop { edges, area }
}

fn shaft() -> brep_core::Brep {
    let pieces = [
        (0.0, 0.0, P::L),
        (7.0, 0.0, P::L),
        (8.0, 1.0, P::L),
        (8.0, 10.0, P::A(9.0, 10.0, 1.0, PI, -FRAC_PI_2)),
        (9.0, 11.0, P::L),
        (12.0, 11.0, P::L),
        (12.0, 15.0, P::A(0.0, 15.0, 12.0, 0.0, FRAC_PI_2)),
        (0.0, 27.0, P::L),
    ];
    let p = Profile { outer: lp(&pieces), holes: vec![] };
    revolve(&p, &xz(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The shaft's membership: Some(inside) or None within `band` of its boundary.
fn shaft_in(rho: f64, z: f64, band: f64) -> Option<bool> {
    let r = if z < 0.0 || z > 27.0 {
        return if z < -band || z > 27.0 + band { Some(false) } else { None };
    } else if z <= 1.0 {
        7.0 + z
    } else if z <= 10.0 {
        8.0
    } else if z <= 11.0 {
        9.0 - (1.0 - (z - 10.0) * (z - 10.0)).sqrt()
    } else if z <= 15.0 {
        12.0
    } else {
        (144.0 - (z - 15.0) * (z - 15.0)).max(0.0).sqrt()
    };
    let near_plane = [0.0, 11.0].iter().any(|&zp| (z - zp).abs() < band);
    if (rho - r).abs() < band || near_plane && rho < 12.0 + band {
        return None;
    }
    Some(rho < r)
}

fn ring() -> brep_core::Brep {
    let arc = Arc2 { centre: Vec2::new(10.0, 0.0), radius: 2.0, start: 0.0, sweep: TAU };
    let p = Profile { outer: PLoop { edges: vec![PEdge::Arc { arc, src: EntityId(0) }], area: 4.0 * PI }, holes: vec![] };
    revolve(&p, &xz(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// splitmix64 to (0, 1).
fn rng(s: &mut u64) -> f64 {
    *s = s.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

fn check(name: &str, b: &brep_core::Brep, inside: &dyn Fn(f64, f64) -> Option<bool>, lo: Vec3, hi: Vec3, seed: u64) {
    validate(b, T).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let mut s = seed;
    let (mut n, mut skipped, mut ins) = (0, 0, 0);
    for _ in 0..3000 {
        let p = Vec3::new(lo.x + (hi.x - lo.x) * rng(&mut s), lo.y + (hi.y - lo.y) * rng(&mut s), lo.z + (hi.z - lo.z) * rng(&mut s));
        let Some(want) = inside(p.x.hypot(p.y), p.z) else {
            skipped += 1;
            continue;
        };
        let got = point_in_solid(b, p, T).unwrap_or_else(|e| panic!("{name} at {p:?}: {e:?}"));
        assert_eq!(got, if want { Where::Inside } else { Where::Outside }, "{name} at {p:?}");
        n += 1;
        ins += want as u32;
    }
    println!("{name}: {n} points agree ({ins} inside), {skipped} within the band skipped");
}

#[test]
fn the_shaft_classifies_on_its_cone_torus_and_sphere() {
    let b = shaft();
    check("shaft, the box", &b, &|r, z| shaft_in(r, z, 1e-3), Vec3::new(-14.0, -14.0, -1.0), Vec3::new(14.0, 14.0, 28.0), 7);
    // Close to the curved faces: the chamfer, the fillet, the cap.
    check("shaft, the chamfer band", &b, &|r, z| shaft_in(r, z, 1e-3), Vec3::new(-9.0, -9.0, 0.05), Vec3::new(9.0, 9.0, 0.95), 8);
    check("shaft, the fillet band", &b, &|r, z| shaft_in(r, z, 1e-3), Vec3::new(-9.5, -9.5, 10.0), Vec3::new(9.5, 9.5, 10.95), 9);
    check("shaft, the cap band", &b, &|r, z| shaft_in(r, z, 1e-3), Vec3::new(-12.5, -12.5, 15.05), Vec3::new(12.5, 12.5, 27.5), 10);
}

#[test]
fn the_ring_torus_classifies_across_both_seams() {
    let b = ring();
    let inside = |r: f64, z: f64| {
        let d = (r - 10.0).hypot(z) - 2.0;
        if d.abs() < 1e-3 { None } else { Some(d < 0.0) }
    };
    check("ring", &b, &inside, Vec3::new(-13.0, -13.0, -2.5), Vec3::new(13.0, 13.0, 2.5), 11);
}
