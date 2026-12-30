// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! Rules of the boolean for a body that touches what it rises from, each tried away from any rounding: a cove, the strip of a skirting board, whose hollow runs out
//! onto the floor without an angle.
//! TIE-ON-ROUND (LEDGER SR1995): where two edges leave a corner of a round face along one line and one of them ends there, they are told apart by how they bend.

mod common;

use brep_core::primitives::{box_, cylinder};
use brep_core::{Brep, Frame, Quat, Refusal, Surface, Tol, Transform, Vec2, Vec3, area, difference, extrude, tessellate, union, validate, volume};
use common::{manifold_chi, mesh_volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;

fn at(b: Brep, x: f64, y: f64, z: f64) -> Brep {
    b.transformed(&Transform::from_translation(Vec3::new(x, y, z))).unwrap()
}
fn spun(b: Brep, axis: Vec3, a: f64) -> Brep {
    b.transformed(&Transform::from_rotation(Quat::from_axis_angle(axis, a).unwrap()).unwrap()).unwrap()
}
fn line(a: Vec2, b: Vec2, k: u32) -> Edge {
    Edge::Line { from: a, to: b, src: EntityId(k) }
}

/// The cove's section, from its foot at the origin: along the floor (x), up a wall that stands `phi` from it, hollowed by a ball of r that touches both.
fn section(r: f64, phi: f64) -> Profile {
    let s = r / (phi / 2.0).tan();
    let (p, q) = (Vec2::new(s, 0.0), Vec2::new(s * phi.cos(), s * phi.sin()));
    let arc = Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(s, r), radius: r, start: -FRAC_PI_2, sweep: phi - PI }, src: EntityId(1) };
    Profile { outer: Loop { edges: vec![line(Vec2::new(0.0, 0.0), p, 0), arc, line(q, Vec2::new(0.0, 0.0), 2)], area: 1.0 }, holes: vec![] }
}

/// A cove on the floor z = 0 whose wall stands in y = 4, its hollow toward +y, from x = `from` to `to`.
fn cove(r: f64, phi: f64, from: f64, to: f64) -> Brep {
    extrude(&section(r, phi), &Frame::new(Vec3::new(from, 4.0, 0.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, to - from, T).unwrap()
}

/// Between a and b, by tanh-sinh steps.
fn sum(a: f64, b: f64, f: &dyn Fn(f64) -> f64) -> f64 {
    let (h, m, w) = (1.0 / 32.0, (a + b) / 2.0, (b - a) / 2.0);
    (-130..=130).map(|i| {
        let u = FRAC_PI_2 * (i as f64 * h).sinh();
        f(m + w * u.tanh()) * w * FRAC_PI_2 * (i as f64 * h).cosh() / u.cosh().powi(2) * h
    }).sum()
}

/// An upright cove's volume where it is `long(d)` long at d out from its wall.
fn hollow(r: f64, long: impl Fn(f64) -> f64) -> f64 {
    sum(0.0, r, &|d| (r - (r * r - (r - d) * (r - d)).max(0.0).sqrt()) * long(d))
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got:.12} for {want:.12}, {:.1e}", (got / want - 1.0).abs());
    assert!((got / want - 1.0).abs() < 1e-12, "{what}: {got} for {want}");
    for chord in [0.3, 0.05] {
        let m = tessellate(b, chord, T).unwrap_or_else(|e| panic!("{what} at {chord}: {e:?}")).mesh;
        manifold_chi(&m).unwrap_or_else(|e| panic!("{what} at {chord}: {e}"));
        assert!((mesh_volume(&m) - want).abs() < area(b).unwrap() * chord, "{what} at {chord}");
    }
}

/// A floor 140 by 80 by 12, its top at z = 0, and a post of 20 on it, 33 high, the seam of its wall at `seam`.
fn post(seam: f64) -> Brep {
    union(&at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0), &spun(cylinder(20.0, 33.0, T).unwrap(), Vec3::Z, seam), T).unwrap()
}
const FLOOR: f64 = 140.0 * 80.0 * 12.0 + 400.0 * PI * 33.0;

/// The cove's edge on the post's wall ends on the post's foot, along it: either body first, and taken out of a block the same shape as the two.
#[test]
fn a_cove_that_runs_into_a_post() {
    for seam in [0.0, 0.2, 0.3, 2.0, PI] {
        let b = post(seam);
        for r in [0.5, 2.0, 6.0] {
            let c = cove(r, FRAC_PI_2, 10.0, 45.0);
            let want = FLOOR + hollow(r, |d| 45.0 - (400.0 - (4.0 + d) * (4.0 + d)).sqrt());
            check(&format!("r {r}, seam {seam}"), &union(&b, &c, T).unwrap(), want);
            check(&format!("r {r}, seam {seam}, the cove first"), &union(&c, &b, T).unwrap(), want);
            // Its imprint: the room round the post, the cove taken from it, the same line on the wall from the other side.
            let room = difference(&at(box_(100.0, 60.0, 20.0, T).unwrap(), -40.0, -30.0, 0.0), &spun(cylinder(20.0, 33.0, T).unwrap(), Vec3::Z, seam), T).unwrap();
            check(&format!("r {r}, seam {seam}, out of the room"), &difference(&room, &c, T).unwrap(), 100.0 * 60.0 * 20.0 - 8000.0 * PI - (want - FLOOR));
        }
    }
}

/// Cut off at a slope, the hollow's end is an ellipse that leaves the floor's line along it.
#[test]
fn a_cove_cut_off_at_a_slope() {
    for lean in [0.2f64, 0.7, -0.5] {
        for r in [0.5, 3.0] {
            // The flat through (45, 4, 0), turned about the upright by `lean`: at d out the cove ends d tan(lean) sooner.
            let saw = at(spun(at(box_(60.0, 120.0, 40.0, T).unwrap(), 0.0, -60.0, -20.0), Vec3::Z, lean), 45.0, 4.0, 0.0);
            check(&format!("sloped {lean}, r {r}"), &difference(&cove(r, FRAC_PI_2, 10.0, 80.0), &saw, T).unwrap(), hollow(r, |d| 35.0 - d * lean.tan()));
        }
    }
}

/// Where both edges go on past the corner they only touch, and that stays refused: a drill whose mouth touches the end of its shaft, on the shaft's wall; the same
/// mouth in a flat. (The rule's first form let them through; slanted_edge.rs `one_that_only_touches_the_edge` and slanted_mouth.rs `a_rim_that_only_touches` hold it too.)
#[test]
fn two_that_only_touch_stay_refused() {
    let shaft = cylinder(15.0, 30.0, T).unwrap();
    let up = 30f64.to_radians();
    let drill = |off: f64| {
        let (d, n) = (Vec3::new(up.cos(), 0.0, up.sin()), Vec3::new(15.0, 0.0, 30.0 + off - 2.0 / up.cos()));
        let c = spun(cylinder(2.0, 180.0, T).unwrap(), Vec3::Y, FRAC_PI_2 - up);
        at(c, n.x - 90.0 * d.x, 0.0, n.z - 90.0 * d.z)
    };
    for (what, r) in [("cut", difference(&shaft, &drill(0.0), T)), ("joined", union(&shaft, &drill(0.0), T))] {
        assert!(matches!(r, Err(Refusal::Contact { .. } | Refusal::Unsupported(_))), "{what}: {:?}", r.map(|b| volume(&b)));
    }
    for off in [-1e-2, 1e-2] {
        validate(&difference(&shaft, &drill(off), T).unwrap(), T).unwrap();
    }
    // A slanted hole through a plate, its oval mouth just touching the plate's side.
    let plate = box_(60.0, 40.0, 10.0, T).unwrap();
    let lean = 0.4f64;
    let hole = |off: f64| at(spun(cylinder(3.0, 80.0, T).unwrap(), Vec3::Y, lean), 3.0 / lean.cos() - 40.0 * lean.sin() + off, 20.0, -40.0 * lean.cos());
    let r = difference(&plate, &hole(0.0), T);
    assert!(r.is_err(), "{:?}", r.map(|b| volume(&b)));
    assert!(plate.faces.iter().all(|f| matches!(f.surface, Surface::Plane { .. })));
}

/// LINE-IN-FLAT (LEDGER SR1996): where the wall leans, its edge on the post is an ellipse, and on a drafted post a hyperbola. A line of the cove runs across that edge in
/// the wall's own flat, and the hollow only touches that flat, along that line.
mod in_a_leaning_flat {
    use super::*;
    use brep_core::extrude_tapered;

    /// The floor, the post drafted by `post` and a web from its middle to x = 45, 4 to either side, 20 high, drafted by `web`.
    fn body(post: f64, web: f64) -> Brep {
        let f = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
        let ring = Profile { outer: Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: 20.0, start: 0.0, sweep: 2.0 * PI }, src: EntityId(0) }], area: 400.0 * PI }, holes: vec![] };
        let q = [(0.0, -4.0), (45.0, -4.0), (45.0, 4.0), (0.0, 4.0)].map(|(x, y)| Vec2::new(x, y));
        let web_ = Profile { outer: Loop { edges: (0..4).map(|i| line(q[i], q[(i + 1) % 4], i as u32)).collect(), area: 360.0 }, holes: vec![] };
        let floor = at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0);
        let p = spun(extrude_tapered(&ring, &f, Vec3::Z, 33.0, post, T).unwrap(), Vec3::Z, 0.3);
        union(&union(&floor, &p, T).unwrap(), &extrude_tapered(&web_, &f, Vec3::Z, 20.0, web, T).unwrap(), T).unwrap()
    }

    /// The cove's volume from the post to x = 40, in strips level with the floor: `y(z)` where it begins and ends at z.
    fn strips(top: f64, post: f64, y: impl Fn(f64) -> (f64, f64)) -> f64 {
        sum(0.0, top, &|z| {
            let (a, b) = y(z);
            let r = 20.0 - z * post.tan();
            // The strip from y = a to b and from the post to x = 40: by the arc's own area.
            let under = |y: f64| 0.5 * (y * (r * r - y * y).sqrt() + r * r * (y / r).asin());
            40.0 * (b - a) - (under(b) - under(a))
        })
    }

    #[test]
    fn a_cove_along_a_leaning_web_into_a_post() {
        for (post, web) in [(0.0, 0.05), (0.03, 0.03), (0.09, 0.02), (0.05, 0.0), (0.04, -0.03)] {
            let b = body(post, web);
            let was = volume(&b).unwrap();
            let phi = FRAC_PI_2 + web;
            // A web that leans on an upright post is slow to mesh: one size there.
            for r in if post == 0.0 { vec![1.5] } else { vec![0.5, 1.5] } {
                let s = r / (phi / 2.0).tan();
                let top = r - r * web.sin();
                let wall = |z: f64| 4.0 - z * web.tan();
                let more = strips(top, post, |z| (wall(z), 4.0 + s - (r * r - (r - z) * (r - z)).max(0.0).sqrt()));
                check(&format!("post {post}, web {web}, r {r}"), &union(&b, &cove(r, phi, 10.0, 40.0), T).unwrap(), was + more);
                // The same corner filled flat, a chamfer's: its slope is a plane, and only the line on the web is asked.
                let (p, q) = (Vec2::new(s, 0.0), Vec2::new(s * phi.cos(), s * phi.sin()));
                let o = Vec2::new(0.0, 0.0);
                let flat = Profile { outer: Loop { edges: vec![line(o, p, 0), line(p, q, 1), line(q, o, 2)], area: 1.0 }, holes: vec![] };
                let flat = extrude(&flat, &Frame::new(Vec3::new(10.0, 4.0, 0.0), Vec3::X, Vec3::Y).unwrap(), Vec3::X, 30.0, T).unwrap();
                let more = strips(q.y, post, |z| (wall(z), 4.0 + s + (q.x - s) * z / q.y));
                check(&format!("post {post}, web {web}, flat {r}"), &union(&b, &flat, T).unwrap(), was + more);
            }
        }
    }

    /// What it does not answer: a line that only touches the ellipse, and a round that reaches the flat where it has no edge of its own (a rod laid on the web).
    #[test]
    fn a_touch_is_still_one() {
        // The web's side by the post is an ellipse, on a drafted post a hyperbola, in the flat y = 4 - z tan 0.05. A rod of 1 laid along it, clear of the floor, touches
        // that flat within its own round, across that edge.
        let n = Vec3::new(0.0, 0.05f64.cos(), 0.05f64.sin());
        let rod = at(spun(cylinder(1.0, 30.0, T).unwrap(), Vec3::Y, FRAC_PI_2), 10.0, 4.0 - 8.0 * 0.05f64.tan() + n.y, 8.0 + n.z);
        for post in [0.0, 0.05] {
            let b = body(post, 0.05);
            for (what, r) in [("joined", union(&b, &rod, T)), ("the rod first", union(&rod, &b, T)), ("cut", difference(&b, &rod, T))] {
                let r = r.map(|b| volume(&b).unwrap());
                println!("post {post}, {what}: {r:?}");
                assert!(matches!(r, Err(Refusal::Contact { .. } | Refusal::Unsupported(_) | Refusal::Undecided { .. })), "{what}");
            }
        }
        // By the step that meets the edge with the rod, not by a later one.
        assert_eq!(union(&body(0.05, 0.05), &rod, T).err(), Some(Refusal::Unsupported(brep_core::boolean::CONE_NEAR)));
    }
}

/// RING-RESTS (LEDGER SR1997): a cove bent round, its hollow a part of a ring, on the floor and against a rib that is bent as it is.
mod bent_round {
    use super::*;
    use brep_core::revolve;

    /// The cove round z against a wall of radius `big`, outside it (`way` 1) or inside (-1), from the angle a over `turn`; its wall's side `back` behind that wall.
    pub fn bent(r: f64, big: f64, way: f64, a: f64, turn: f64, back: f64) -> Brep {
        let (o, p, q) = (Vec2::new(big - way * back, 0.0), Vec2::new(big + way * r, 0.0), Vec2::new(big, r));
        let hollow = |from: Vec2| {
            let start = if from == p { -FRAC_PI_2 } else if way > 0.0 { PI } else { 0.0 };
            Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(p.x, r), radius: r, start, sweep: if (from == p) == (way > 0.0) { -FRAC_PI_2 } else { FRAC_PI_2 } }, src: EntityId(1) }
        };
        let top = Vec2::new(o.x, r);
        let mut edges = if way > 0.0 { vec![line(o, p, 0), hollow(p)] } else { vec![line(p, o, 0)] };
        match (way > 0.0, back > 0.0) {
            (true, false) => edges.push(line(q, o, 2)),
            (true, true) => edges.extend([line(q, top, 2), line(top, o, 2)]),
            (false, false) => edges.extend([line(o, q, 2), hollow(q)]),
            (false, true) => edges.extend([line(o, top, 2), line(top, q, 2), hollow(q)]),
        }
        let x = Vec3::new(a.cos(), a.sin(), 0.0);
        revolve(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &Frame { o: Vec3::ZERO, x, y: Vec3::Z, z: x.cross(Vec3::Z) }, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), turn, T).unwrap()
    }

    /// The floor and a rib 4 thick and 14 high on an arc of 35, from 0 to 1.2 round.
    pub fn rib() -> Brep {
        let p = |r: f64, a: f64| Vec2::new(r * a.cos(), r * a.sin());
        let arc = |r: f64, a: f64, s: f64| Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: a, sweep: s }, src: EntityId(r as u32) };
        let rib = Profile { outer: Loop { edges: vec![line(p(33.0, 0.0), p(37.0, 0.0), 0), arc(37.0, 0.0, 1.2), line(p(37.0, 1.2), p(33.0, 1.2), 1), arc(33.0, 1.2, -1.2)], area: 1.0 }, holes: vec![] };
        union(&at(box_(140.0, 80.0, 12.0, T).unwrap(), -50.0, -40.0, -12.0), &extrude(&rib, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 14.0, T).unwrap(), T).unwrap()
    }
    pub const RIB: f64 = 140.0 * 80.0 * 12.0 + 0.6 * (37.0 * 37.0 - 33.0 * 33.0) * 14.0;

    #[test]
    fn along_a_bent_rib_from_end_to_end() {
        for r in [0.5, 2.0, 5.0] {
            let (out, inn) = (bent(r, 37.0, 1.0, 0.0, 1.2, 0.0), bent(r, 33.0, -1.0, 0.0, 1.2, 0.0));
            let (vo, vi) = (hollow(r, |d| 1.2 * (37.0 + d)), hollow(r, |d| 1.2 * (33.0 - d)));
            check(&format!("a cove bent outward, r {r}"), &out, vo);
            check(&format!("inward, r {r}"), &inn, vi);
            let b = union(&rib(), &out, T).unwrap();
            check(&format!("on the rib, r {r}"), &b, RIB + vo);
            check(&format!("the cove first, r {r}"), &union(&out, &rib(), T).unwrap(), RIB + vo);
            check(&format!("both sides, r {r}"), &union(&b, &inn, T).unwrap(), RIB + vo + vi);
        }
    }

    /// A part of a ring that touches the floor within its own round, a bent bar lying on it, stays refused.
    #[test]
    fn a_bent_bar_on_the_floor_only_touches() {
        // Its seam on its side, and on the floor itself, where the bar has an edge along the touch and nothing past it.
        for start in [0.3, -FRAC_PI_2] {
            let disc = Profile { outer: Loop { edges: vec![Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(20.0, 2.0), radius: 2.0, start, sweep: 2.0 * PI }, src: EntityId(0) }], area: 1.0 }, holes: vec![] };
            let bar = revolve(&disc, &Frame { o: Vec3::ZERO, x: Vec3::X, y: Vec3::Z, z: Vec3::X.cross(Vec3::Z) }, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), 1.2, T).unwrap();
            let r = union(&rib(), &bar, T).map(|b| volume(&b));
            println!("{r:?}");
            assert!(r.is_err());
        }
    }
}

/// ONE-RING (SR1997): two parts of one ring, end to end.
mod end_to_end {
    use super::bent_round::{bent, rib};
    use super::*;
    use brep_core::intersection;

    fn rings(b: &Brep) -> usize {
        b.faces.iter().filter(|f| matches!(f.surface, Surface::Torus { .. })).count()
    }

    #[test]
    fn two_parts_of_one_ring_are_one_face() {
        for (way, big) in [(1.0, 37.0), (-1.0, 33.0)] {
            for r in [0.5, 2.0] {
                // The second one's wall side stands a quarter of the round behind the wall, as a run-on's does.
                let back = r * 0.25;
                let (a, b) = (bent(r, big, way, 0.0, 0.5, 0.0), bent(r, big, way, 0.5, 0.7, back));
                let behind = 0.35 * (big * big - (big - way * back) * (big - way * back)).abs() * r;
                let want = hollow(r, |d| 1.2 * (big + way * d));
                for (what, x, y) in [("one way", &a, &b), ("the other", &b, &a)] {
                    let whole = union(x, y, T).unwrap();
                    check(&format!("{what} round, r {r} at {big}"), &whole, want + behind);
                    assert_eq!((rings(&whole), whole.faces.len()), (1, 8), "{what}");
                }
                // On the rib the second one's rim would lie on the wall with no face of its own past it: a touch, and refused.
                let on = union(&rib(), &union(&a, &b, T).unwrap(), T);
                assert!(matches!(on, Err(Refusal::Undecided { .. })), "{:?}", on.map(|b| volume(&b)));
            }
        }
        // One ring is one to a thousandth of the tolerance.
        let a = bent(2.0, 37.0, 1.0, 0.0, 0.5, 0.0);
        for (off, builds) in [(0.9e-9, true), (1.1e-9, false), (0.5e-6, false)] {
            assert_eq!(union(&a, &bent(2.0, 37.0 + off, 1.0, 0.5, 0.7, 0.5), T).is_ok(), builds, "{off:e}");
        }
    }

    /// It runs on into a hub at the rib's end, behind the rib's wall there: past the wall's end the hollow's rim stands beside the wall and touches nothing.
    #[test]
    fn on_into_a_hub() {
        for seam in [0.0, 1.0, 2.5] {
            let hub = at(spun(cylinder(9.0, 20.0, T).unwrap(), Vec3::Z, seam), 35.0, 0.0, 0.0);
            let b = union(&rib(), &hub, T).unwrap();
            let was = volume(&b).unwrap();
            let from = |q: f64| ((q * q + 35.0 * 35.0 - 81.0) / (70.0 * q)).acos();
            for r in [0.5, 1.0] {
                for (way, big) in [(1.0, 37.0), (-1.0, 33.0)] {
                    let a = from(big);
                    let cove = union(&bent(r, big, way, a, 1.2 - a, 0.0), &bent(r, big, way, a - 0.1, 0.1, r * 0.25), T).unwrap();
                    assert_eq!(rings(&cove), 1);
                    check(&format!("into the hub, r {r} at {big}, seam {seam}"), &union(&b, &cove, T).unwrap(), was + hollow(r, |d| (big + way * d) * (1.2 - from(big + way * d))));
                }
            }
        }
    }

    /// CUT-RIM: the hub stands outside the rib's round, so of the cove its rim is cut shorter than its wall's edge; then the other side's cove, whose floor the first touches.
    #[test]
    fn into_a_hub_that_cuts_the_rim_shorter() {
        for seam in [0.0, 1.0, 2.5] {
            let b = union(&rib(), &at(spun(cylinder(9.0, 20.0, T).unwrap(), Vec3::Z, seam), 43.0, 0.0, 0.0), T).unwrap();
            let was = volume(&b).unwrap();
            // The hub is left at its crossing with the round of q.
            let from = |q: f64| ((q * q + 43.0 * 43.0 - 81.0) / (86.0 * q)).acos();
            let r = 0.5;
            assert!(from(37.0 + r) > from(37.0));
            let cove = |way: f64, big: f64| {
                let a = if big > 35.0 { from(big) } else { 0.0 };
                let c = bent(r, big, way, a, 1.2 - a, 0.0);
                if a > 0.0 { union(&c, &bent(r, big, way, a - 0.1, 0.1, r * 0.25), T).unwrap() } else { c }
            };
            let more = [hollow(r, |d| (37.0 + d) * (1.2 - from(37.0 + d))), hollow(r, |d| (33.0 - d) * 1.2)];
            let (out, inn) = (cove(1.0, 37.0), cove(-1.0, 33.0));
            let g = union(&b, &out, T).unwrap();
            check(&format!("the rim cut shorter, seam {seam}"), &g, was + more[0]);
            check("and the other side", &union(&g, &inn, T).unwrap(), was + more[0] + more[1]);
            check("the other way about", &union(&union(&b, &inn, T).unwrap(), &out, T).unwrap(), was + more[0] + more[1]);
        }
    }

    /// Two that share more of the ring than an end stay refused: which of them has the face there is not asked.
    #[test]
    fn two_that_overlap_stay_refused() {
        let (a, b) = (bent(2.0, 37.0, 1.0, 0.0, 0.6, 0.0), bent(2.0, 37.0, 1.0, 0.5, 0.7, 0.5));
        for (what, r) in [("joined", union(&a, &b, T)), ("cut", difference(&a, &b, T)), ("held by both", intersection(&a, &b, T))] {
            assert!(matches!(r, Err(Refusal::Contact { what: "coincident cone, sphere or torus faces", .. })), "{what}: {:?}", r.map(|b| volume(&b)));
        }
    }
}

/// CUT-RIM (SR1997): a ring's rim cut shorter than the ring's face, or in two, and then something else on the floor it rests on.
mod cut_rim {
    use super::bent_round::{bent, rib};
    use super::*;
    use brep_core::{Where, point_in_solid};

    /// Every edge has two faces, once each way.
    fn closed(what: &str, b: &Brep) {
        for i in 0..b.edges.len() {
            let us: Vec<bool> = b.coedges.iter().filter(|c| c.edge as usize == i).map(|c| c.reversed).collect();
            assert!(us.len() == 2 && us[0] != us[1], "{what}: edge {i} {us:?}");
        }
    }

    /// How high a cove of r stands at d out from its wall.
    fn high(r: f64, d: f64) -> f64 {
        if (0.0..r).contains(&d) { r - (r * r - (r - d) * (r - d)).sqrt() } else { 0.0 }
    }

    /// Points a hair to every side of a rim of radius q, along it and past both its ends: what the body says and what the hand says, `solid(x, y, z)`.
    fn probe(what: &str, b: &Brep, q: f64, way: f64, solid: &dyn Fn(f64, f64, f64) -> bool) {
        let mut n = [0, 0];
        for i in 0..=60 {
            let a = -0.05 + i as f64 * (1.3 / 60.0) + 1.7e-3;
            for d in [-0.2, -0.05, -0.012, 0.003, 0.05] {
                for z in [-1e-2, -1e-4, 1e-5, 1e-4, 1e-3, 3e-2] {
                    let (x, y) = ((q + way * d) * a.cos(), (q + way * d) * a.sin());
                    let want = solid(x, y, z);
                    let got = point_in_solid(b, Vec3::new(x, y, z), T).unwrap();
                    assert_eq!(got, if want { Where::Inside } else { Where::Outside }, "{what}: at angle {a}, {d} out, {z} up");
                    n[want as usize] += 1;
                }
            }
        }
        assert!(n[0] > 100 && n[1] > 100, "{n:?}");
    }

    /// The two sides of one vane, both into the hub at its root (the impeller that started it): the outer one's rim is cut shorter than its wall's edge.
    #[test]
    fn two_sides_of_one_vane() {
        for seam in [0.0, 1.0, 2.5] {
            let b = union(&rib(), &at(spun(cylinder(9.0, 20.0, T).unwrap(), Vec3::Z, seam), 40.0, 0.0, 0.0), T).unwrap();
            let was = volume(&b).unwrap();
            let from = |q: f64| ((q * q + 1600.0 - 81.0) / (80.0 * q)).acos();
            for r in [0.5, 1.0] {
                assert!(from(37.0 + r) > from(37.0) && from(33.0 - r) < from(33.0));
                let cove = |way: f64, big: f64| {
                    let a = from(big);
                    union(&bent(r, big, way, a, 1.2 - a, 0.0), &bent(r, big, way, a - 0.1, 0.1, r * 0.25), T).unwrap()
                };
                let more = [hollow(r, |d| (37.0 + d) * (1.2 - from(37.0 + d))), hollow(r, |d| (33.0 - d) * (1.2 - from(33.0 - d)))];
                let (out, inn) = (cove(1.0, 37.0), cove(-1.0, 33.0));
                let solid = |x: f64, y: f64, z: f64| {
                    let (q, a) = (x.hypot(y), y.atan2(x));
                    z < 0.0 || (x - 40.0).hypot(y) < 9.0 || (0.0..1.2).contains(&a) && ((33.0..37.0).contains(&q) || z < high(r, q - 37.0).max(high(r, 33.0 - q)))
                };
                for (order, first, second) in [("outer first", &out, &inn), ("inner first", &inn, &out)] {
                    let what = format!("{order}, r {r}, seam {seam}");
                    let g = union(&union(&b, first, T).unwrap(), second, T).unwrap();
                    check(&what, &g, was + more[0] + more[1]);
                    assert!((volume(&g).unwrap() - was - more[0] - more[1]).abs() < 1e-9);
                    closed(&what, &g);
                    probe(&what, &g, 37.0 + r, 1.0, &solid);
                    probe(&what, &g, 33.0 - r, -1.0, &solid);
                }
            }
        }
    }

    /// A stop across the rim, its sides square to it: the ring's face goes on behind it and the rim is two arcs. Then the other side's cove.
    #[test]
    fn a_rim_in_two_arcs() {
        let (r, w) = (0.5, 1.0);
        let arc = |r: f64, a: f64, s: f64, k: u32| Edge::Arc { arc: brep_core::Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: a, sweep: s }, src: EntityId(k) };
        let p = |q: f64, a: f64| Vec2::new(q * a.cos(), q * a.sin());
        let stop = Profile { outer: Loop { edges: vec![line(p(37.2, 0.5), p(38.0, 0.5), 0), arc(38.0, 0.5, 0.2, 1), line(p(38.0, 0.7), p(37.2, 0.7), 2), arc(37.2, 0.7, -0.2, 3)], area: 1.0 }, holes: vec![] };
        let stop = extrude(&stop, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 3.0, T).unwrap();
        let (out, inn) = (bent(r, 37.0, 1.0, 0.0, 1.2, 0.0), bent(w, 33.0, -1.0, 0.0, 1.2, 0.0));
        let b = union(&union(&rib(), &out, T).unwrap(), &stop, T).unwrap();
        let rim: Vec<_> = b.edges.iter().filter(|e| matches!(e.curve, brep_core::Curve::Circle { r, .. } if (r - 37.5).abs() < 1e-9)).collect();
        assert_eq!(rim.len(), 2, "two arcs");
        let of: Vec<u32> = b.edges.iter().enumerate().filter(|(_, e)| rim.iter().any(|x| x.id == e.id)).flat_map(|(i, _)| b.coedges.iter().filter(move |c| c.edge as usize == i)).map(|c| b.loops[c.loop_ as usize].face).filter(|&f| matches!(b.faces[f as usize].surface, Surface::Torus { .. })).collect();
        assert!(of.len() == 2 && of[0] == of[1], "of one face of the ring");
        let was = volume(&b).unwrap();
        // The stop, less what of it the cove holds already.
        let held = sum(0.2, r, &|d| high(r, d) * (37.0 + d) * 0.2);
        let want = volume(&rib()).unwrap() + hollow(r, |d| (37.0 + d) * 1.2) + 0.1 * (38.0 * 38.0 - 37.2 * 37.2) * 3.0 - held;
        assert!((was - want).abs() < 1e-9, "{was} {want}");
        let g = union(&b, &inn, T).unwrap();
        check("a rim in two arcs", &g, want + hollow(w, |d| (33.0 - d) * 1.2));
        closed("a rim in two arcs", &g);
        let solid = |x: f64, y: f64, z: f64| {
            let (q, a) = (x.hypot(y), y.atan2(x));
            z < 0.0 || (0.5..0.7).contains(&a) && (37.2..38.0).contains(&q) || (0.0..1.2).contains(&a) && ((33.0..37.0).contains(&q) || z < high(r, q - 37.0).max(high(w, 33.0 - q)))
        };
        probe("a rim in two arcs", &g, 37.5, 1.0, &solid);
        probe("a rim in two arcs", &g, 32.0, -1.0, &solid);
    }
}
