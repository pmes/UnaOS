//! CONIC-MESH (LEDGER SR1673): bodies with a flat cut across a round face, an ellipse, a parabola or a hyperbola for its edge; read by
//! tests/conic.rs and tests/tip.rs here and by doc_core tests/conic.rs, which solves them. Self-contained, so both can include it.
#![allow(dead_code)]

use std::f64::consts::TAU;
use volmesh_core::brep_core::sketch_core::{Edge, Loop};
use volmesh_core::brep_core::{Brep, difference, extrude as sweep, intersection, revolve};
use volmesh_core::{EntityId, Frame, Profile, Tol, Vec2, Vec3};

const T: Tol = Tol::DEFAULT;

fn poly(p: &[(f64, f64)]) -> Profile {
    let n = p.len();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    let area = (0..n).map(|i| 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)).sum();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The outline (x, y) from z0 to z1.
fn up(p: &[(f64, f64)], z0: f64, z1: f64) -> Brep {
    sweep(&poly(p), &Frame::WORLD.moved(Vec3::Z * z0), Vec3::Z, z1 - z0, T).unwrap()
}

fn block(a: (f64, f64, f64), b: (f64, f64, f64)) -> Brep {
    up(&[(a.0, a.1), (b.0, a.1), (b.0, b.1), (a.0, b.1)], a.2, b.2)
}

/// The outline (radius, z) turned about the z line through `o`.
pub fn turned_at(o: Vec3, q: &[(f64, f64)]) -> Brep {
    revolve(&poly(q), &Frame::new(o, Vec3::X.cross(Vec3::Z), Vec3::X).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

pub fn turned(q: &[(f64, f64)]) -> Brep {
    turned_at(Vec3::ZERO, q)
}

/// The outline (x, z) drawn in y = 0, thick from y -`w` to `w`.
pub fn slab(q: &[(f64, f64)], w: f64) -> Brep {
    let back = Vec3::X.cross(Vec3::Z);
    sweep(&poly(q), &Frame::new(back * w, back, Vec3::X).unwrap(), -back, 2.0 * w, T).unwrap()
}

/// All of x beyond the line through (x0, z0) going up at `deg` from the x axis, over it.
pub fn over(x0: f64, z0: f64, deg: f64) -> Brep {
    let (s, c) = deg.to_radians().sin_cos();
    let at = |a: f64, b: f64| (x0 + a * c - b * s, z0 + a * s + b * c);
    slab(&[at(-60.0, 0.0), at(60.0, 0.0), at(60.0, 60.0), at(-60.0, 60.0)], 40.0)
}

/// A hex head 16 across the flats, 8 high, its crown a cone from r 7.6 falling 30 degrees.
pub fn crown() -> Brep {
    let m = (30.0f64).to_radians().tan();
    let hex: Vec<(f64, f64)> = (0..6).map(|i| ((60.0 * i as f64 + 30.0).to_radians(), 8.0 / (30.0f64).to_radians().cos())).map(|(a, r)| (r * a.cos(), r * a.sin())).collect();
    let cap = turned(&[(0.0, 0.0), (12.0, 0.0), (12.0, 8.0 - 4.4 * m), (7.6, 8.0), (0.0, 8.0)]);
    intersection(&up(&hex, 0.0, 8.0), &cap, T).unwrap()
}

/// A hub r 12, 14 long, its r 5 bore chamfered 0.8 at both ends, then a keyway 3 wide to 6.4 from the axis right through.
pub fn hub() -> Brep {
    let ring = turned(&[(5.0, 0.8), (5.8, 0.0), (12.0, 0.0), (12.0, 14.0), (5.8, 14.0), (5.0, 13.2)]);
    difference(&ring, &block((0.0, -1.5, -1.0), (6.4, 1.5, 15.0)), T).unwrap()
}

/// A plate 30 x 24 x 8 with a 6.6 hole 4 from its edge, countersunk 12 wide at `deg`: the sink runs over the edge.
pub fn sunk(deg: f64) -> Brep {
    let deep = 2.7 / (0.5 * deg).to_radians().tan();
    let tool = turned_at(Vec3::new(4.0, 12.0, 0.0), &[(0.0, -1.0), (3.3, -1.0), (3.3, 8.0 - deep), (6.0, 8.0), (6.0, 9.0), (0.0, 9.0)]);
    difference(&block((0.0, 0.0, 0.0), (30.0, 24.0, 8.0)), &tool, T).unwrap()
}

/// A shaft r 10, its end at about z 25 sloped `deg` degrees.
pub fn sloped(deg: f64) -> Brep {
    difference(&turned(&[(0.0, 0.0), (10.0, 0.0), (10.0, 40.0), (0.0, 40.0)]), &over(0.0, 25.0, deg), T).unwrap()
}

fn taper() -> Brep {
    turned(&[(0.0, 0.0), (10.0, 0.0), (7.0, 12.0), (0.0, 12.0)])
}

/// A taper r 10 to 7, 12 high, with a flat along its axis `c` from it.
pub fn taper_flat(c: f64) -> Brep {
    difference(&taper(), &block((c, -20.0, -1.0), (20.0, 20.0, 13.0)), T).unwrap()
}

/// A long taper, r 10 to 5.5 in 18, with a flat along its axis 6 from it: the hyperbola's tip is on the body, at z 16.
pub fn long_flat() -> Brep {
    difference(&turned(&[(0.0, 0.0), (10.0, 0.0), (5.5, 18.0), (0.0, 18.0)]), &block((6.0, -20.0, -1.0), (20.0, 20.0, 19.0)), T).unwrap()
}

/// Each body: (its name, itself, how many of its edges are conics).
pub fn all() -> Vec<(&'static str, Brep, usize)> {
    // A flat along a ruling's slope (3 in 12): a parabola.
    let ruling = (12.0f64 / 3.0).atan().to_degrees();
    vec![
        ("ellipse, a shaft's end sloped 25 degrees", sloped(25.0), 1),
        ("ellipse, a taper's end sloped 15 degrees", difference(&taper(), &over(0.0, 7.0, 15.0), T).unwrap(), 1),
        ("parabola, a flat along a taper's ruling", difference(&taper(), &over(6.0, 0.0, -ruling), T).unwrap(), 1),
        ("hyperbola, a taper's flat", taper_flat(6.0), 1),
        ("hyperbolas, a bolt head's crown", crown(), 6),
        ("hyperbolas, a keyway through a chamfered bore", hub(), 4),
        ("hyperbola, a 120 degree countersink over an edge", sunk(120.0), 1),
    ]
}

/// DRILL-POINT (SR1675): a block 24 x 24 x 20 with a blind hole `r` wide by `deep` to its full width, then a point of the full angle
/// `deg`.
fn drilled(r: f64, deg: f64, deep: f64) -> Brep {
    let tip = 20.0 - deep - r / (0.5 * deg).to_radians().tan();
    let drill = turned(&[(0.0, tip), (r, 20.0 - deep), (r, 22.0), (0.0, 22.0)]);
    difference(&block((-12.0, -12.0, 0.0), (12.0, 12.0, 20.0)), &drill, T).unwrap()
}

/// Each body with a cone that comes to its tip.
pub fn pointed() -> Vec<(&'static str, Brep)> {
    vec![
        ("a 118 degree point, r 3", drilled(3.0, 118.0, 10.0)),
        ("a 135 degree point, r 5", drilled(5.0, 135.0, 10.0)),
        ("a 90 degree point, r 4", drilled(4.0, 90.0, 8.0)),
        ("a pointed rod, r 5", turned(&[(0.0, 0.0), (5.0, 0.0), (5.0, 20.0), (0.0, 23.0)])),
        ("a cone r 5, 9 high", turned(&[(0.0, 0.0), (5.0, 0.0), (0.0, 9.0)])),
    ]
}

/// The listed edges of `b`: those whose middle is at one of `mids`.
fn at_mid(b: &Brep, mids: &[Vec3]) -> Vec<volmesh_core::brep_core::Id> {
    let mid = |e: &volmesh_core::brep_core::Edge| e.curve.point(0.5 * (e.t0 + e.t1));
    mids.iter().map(|m| b.edges.iter().find(|e| (mid(e) - *m).mag() < 1e-9).unwrap_or_else(|| panic!("an edge at {m:?}")).id).collect()
}

/// The middles of a rectangle's four sides at height `z`.
fn four((x0, y0, x1, y1): (f64, f64, f64, f64), z: f64) -> [Vec3; 4] {
    let (x, y) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
    [Vec3::new(x, y0, z), Vec3::new(x1, y, z), Vec3::new(x, y1, z), Vec3::new(x0, y, z)]
}

const PLAN: (f64, f64, f64, f64) = (0.0, 0.0, 30.0, 20.0);
const WELL: (f64, f64, f64, f64) = (8.0, 5.0, 22.0, 15.0);

/// ELLIPSE-MESH (LEDGER SR1712): the block 30 x 20 x 10, its top rounded `r` all round (CHAIN-MITRE, SR1690).
pub fn round_top(r: f64) -> Brep {
    let b = block((PLAN.0, PLAN.1, 0.0), (PLAN.2, PLAN.3, 10.0));
    volmesh_core::brep_core::fillet(&b, &at_mid(&b, &four(PLAN, 10.0)), r, T).unwrap()
}

/// The same block with a pocket 14 x 10 x 6 with square corners.
fn pocket() -> Brep {
    difference(&block((PLAN.0, PLAN.1, 0.0), (PLAN.2, PLAN.3, 10.0)), &block((WELL.0, WELL.1, 4.0), (WELL.2, WELL.3, 11.0)), T).unwrap()
}

/// Bodies whose rounds meet at a corner, each on an ellipse in the plane that halves it, and one of chamfers: (name, body, ellipses).
pub fn met() -> Vec<(&'static str, Brep, usize)> {
    use volmesh_core::brep_core::{chamfer, fillet};
    let (b, p) = (block((PLAN.0, PLAN.1, 0.0), (PLAN.2, PLAN.3, 10.0)), pocket());
    vec![
        ("two sides of a block's top rounded r 3", fillet(&b, &at_mid(&b, &four(PLAN, 10.0)[..2]), 3.0, T).unwrap(), 1),
        ("a block's top rounded r 3", round_top(3.0), 4),
        ("a block's top rounded r 1", round_top(1.0), 4),
        ("a pocket's mouth rounded r 2", fillet(&p, &at_mid(&p, &four(WELL, 10.0)), 2.0, T).unwrap(), 4),
        ("a pocket's floor rounded r 2", fillet(&p, &at_mid(&p, &four(WELL, 4.0)), 2.0, T).unwrap(), 4),
        ("a block's top chamfered 2 x 2", chamfer(&b, &at_mid(&b, &four(PLAN, 10.0)), 2.0, 2.0, T).unwrap(), 0),
    ]
}

/// ELLIPSE-MESH (SR1712): a round hole `r` across the middle of a taper r 10 to 7, 30 long: a cone and a cylinder cross (SR1665).
pub fn taper_hole(r: f64) -> Brep {
    let t = turned(&[(0.0, 0.0), (10.0, 0.0), (7.0, 30.0), (0.0, 30.0)]);
    let ring = Edge::Arc { arc: volmesh_core::brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.3, sweep: TAU }, src: EntityId(0) };
    let p = Profile { outer: Loop { edges: vec![ring], area: std::f64::consts::PI * r * r }, holes: vec![] };
    difference(&t, &sweep(&p, &Frame::new(Vec3::new(-20.0, 0.0, 14.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, 40.0, T).unwrap(), T).unwrap()
}

/// A square pyramid, opposite faces `deg` apart at its point, 12 high.
pub fn pyramid(deg: f64) -> Brep {
    let w = 12.0 * (0.5 * deg).to_radians().tan();
    let up = |along: Vec3, x: Vec3| {
        let y = along.cross(x);
        sweep(&poly(&[(-w, 0.0), (w, 0.0), (0.0, 12.0)]), &Frame { o: along * -20.0, x, y, z: along }, along, 40.0, T).unwrap()
    };
    // (x, y) of each outline are across and up: the two ridges cross at the point.
    intersection(&up(-Vec3::Y, Vec3::X), &up(Vec3::X, Vec3::Y), T).unwrap()
}

/// A blade 30 x 1.2 x 10, its top rounded 0.5 all round.
pub fn blade() -> Brep {
    let b = block((0.0, 0.0, 0.0), (30.0, 1.2, 10.0));
    volmesh_core::brep_core::fillet(&b, &at_mid(&b, &four((0.0, 0.0, 30.0, 1.2), 10.0)), 0.5, T).unwrap()
}

/// CROSS-SHARP (LEDGER SR1713): a shaft r 10, 40 long about z, with a hole `r` square across its middle.
pub fn cross_drilled(r: f64) -> Brep {
    let disc = |r: f64, start: f64| {
        let ring = Edge::Arc { arc: volmesh_core::brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start, sweep: TAU }, src: EntityId(0) };
        Profile { outer: Loop { edges: vec![ring], area: std::f64::consts::PI * r * r }, holes: vec![] }
    };
    let shaft = sweep(&disc(10.0, 0.3), &Frame::WORLD, Vec3::Z, 40.0, T).unwrap();
    difference(&shaft, &sweep(&disc(r, 0.3), &Frame::new(Vec3::new(-30.0, 0.0, 20.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, 60.0, T).unwrap(), T).unwrap()
}
