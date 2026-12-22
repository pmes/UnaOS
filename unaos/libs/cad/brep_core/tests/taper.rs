// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! EXTRUDE-TAPER (LEDGER SR1628): a tapered extrude against V = h A - tan P h^2 / 2 + tan^2 q h^3 / 3 to 1e-12 (A area, P whole
//! perimeter, q the corner term), both ways and both signs, watertight at three chords; and where it closes, against depths
//! worked by hand for each kind of meeting, with a hair less than that depth still building.

use brep_core::{Arc2, Brep, Frame, Refusal, Surface, Tol, Vec2, Vec3, extrude, extrude_tapered, tessellate, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

fn lp(edges: Vec<Edge>, area: f64) -> Loop {
    Loop { edges, area }
}

fn line(a: (f64, f64), b: (f64, f64), k: u32) -> Edge {
    Edge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(k) }
}

fn arc(c: (f64, f64), r: f64, start: f64, sweep: f64, k: u32) -> Edge {
    Edge::Arc { arc: Arc2 { centre: Vec2::new(c.0, c.1), radius: r, start, sweep }, src: EntityId(k) }
}

fn poly(q: &[(f64, f64)], k: u32) -> Loop {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    lp((0..n).map(|i| line(q[i], q[(i + 1) % n], k + i as u32)).collect(), area)
}

/// A rectangle a x b with corners rounded by r, its lower left at the origin.
fn rounded(a: f64, b: f64, r: f64) -> Loop {
    let q = FRAC_PI_2;
    lp(
        vec![
            line((r, 0.0), (a - r, 0.0), 0),
            arc((a - r, r), r, -q, q, 1),
            line((a, r), (a, b - r), 2),
            arc((a - r, b - r), r, 0.0, q, 3),
            line((a - r, b), (r, b), 4),
            arc((r, b - r), r, q, q, 5),
            line((0.0, b - r), (0.0, r), 6),
            arc((r, r), r, 2.0 * q, q, 7),
        ],
        a * b - (4.0 - PI) * r * r,
    )
}

fn hole(x: f64, y: f64, r: f64) -> Loop {
    lp(vec![arc((x, y), r, 0.0, -TAU, 90)], -PI * r * r)
}

fn solid(p: &Profile, h: f64, deg: f64) -> Result<Brep, Refusal> {
    extrude_tapered(p, &Frame::WORLD, Vec3::Z, h, deg.to_radians(), T)
}

/// Built at every taper listed, along the normal and against it, to the formula.
fn check(what: &str, p: &Profile, (a, per, q): (f64, f64, f64), h: f64, degs: &[f64]) {
    for &deg in degs {
        let t = deg.to_radians().tan();
        let want = h * a - t * per * h * h / 2.0 + t * t * q * h * h * h / 3.0;
        for dir in [Vec3::Z, -Vec3::Z] {
            let b = extrude_tapered(p, &Frame::WORLD, dir, h, deg.to_radians(), T).unwrap_or_else(|e| panic!("{what} at {deg}: {e:?}"));
            validate(&b, T).unwrap();
            let got = volume(&b).unwrap();
            println!("{what} at {deg}: {got} want {want}");
            assert!(((got - want) / want).abs() <= 1e-12, "{what} at {deg}: {got} vs {want}");
            for chord in [0.4, 0.1, 0.02] {
                assert_eq!(tessellate(&b, chord, T).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
            }
        }
    }
}

#[test]
fn a_tapered_extrude_is_its_polynomial() {
    let degs = [2.0, -2.0, 7.0, -30.0];
    let one = |outer: Loop| Profile { outer, holes: vec![] };
    // q: a right angle is tan 45 = 1, a quarter arc pi / 4; a re-entrant one the negative.
    check("rectangle", &one(poly(&[(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)], 0)), (600.0, 100.0, 4.0), 25.0, &degs);
    let (a, per) = (600.0 - (4.0 - PI) * 36.0, 100.0 - 48.0 + 12.0 * PI);
    check("rounded rectangle", &one(rounded(30.0, 20.0, 6.0)), (a, per, PI), 25.0, &degs);
    check("disc", &one(lp(vec![arc((0.0, 0.0), 12.0, 0.0, TAU, 0)], PI * 144.0)), (PI * 144.0, 24.0 * PI, PI), 25.0, &degs);
    let ell = poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 12.0), (12.0, 12.0), (12.0, 40.0), (0.0, 40.0)], 0);
    check("an L", &one(ell), (40.0 * 12.0 + 12.0 * 28.0, 160.0, 5.0 - 1.0), 12.0, &degs);
    // A round hole widens as the outline narrows: its perimeter counts with the rest, its corner term is -pi.
    let holed = Profile { outer: rounded(30.0, 20.0, 6.0), holes: vec![hole(12.0, 10.0, 3.0)] };
    check("rounded rectangle with a hole", &holed, (a - 9.0 * PI, per + 6.0 * PI, PI - PI), 25.0, &[2.0, -2.0, 5.0]);
}

#[test]
fn a_taper_of_nothing_is_the_extrude_bit_for_bit_and_walls_are_planes_and_cones() {
    let p = Profile { outer: rounded(30.0, 20.0, 6.0), holes: vec![] };
    assert_eq!(format!("{:?}", solid(&p, 25.0, 0.0).unwrap()), format!("{:?}", extrude(&p, &Frame::WORLD, Vec3::Z, 25.0, T).unwrap()));
    let b = solid(&p, 25.0, 3.0).unwrap();
    let cones = b.faces.iter().filter(|f| matches!(f.surface, Surface::Cone { .. })).count();
    assert_eq!((b.faces.len(), cones), (10, 4));
}

/// The depth at which `p` closes at 45 degrees (offset = depth), and that just short of it builds.
fn closes(what: &str, p: &Profile, sign: f64, want: f64, why: &str) {
    match solid(p, want + 5.0, 45.0 * sign) {
        Err(Refusal::TaperCloses { what: w, depth, max }) => {
            println!("{what}: {depth} ({w})");
            assert!((depth - want).abs() <= 1e-9, "{what}: {depth} vs {want}");
            assert_eq!(w, why, "{what}");
            assert!((max.tan() * (want + 5.0) - want).abs() <= 1e-9, "{what}: the largest taper");
        }
        other => panic!("{what}: {:?}", other.map(|b| b.faces.len())),
    }
    let b = solid(p, want - 1e-3, 45.0 * sign).unwrap_or_else(|e| panic!("{what}, a hair short: {e:?}"));
    validate(&b, T).unwrap();
    assert!(matches!(solid(p, want, 45.0 * sign), Err(Refusal::TaperCloses { .. })), "{what}: exactly there");
}

#[test]
fn where_a_taper_closes_is_said_exactly() {
    let one = |outer: Loop| Profile { outer, holes: vec![] };
    closes("a rectangle's short side", &one(poly(&[(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (0.0, 20.0)], 0)), 1.0, 10.0, "a wall shrinks to nothing"); // and the long walls meet there
    closes("a rounded corner", &one(rounded(30.0, 20.0, 6.0)), 1.0, 6.0, "a rounded wall shrinks to nothing");
    // A 4 wide neck between two 20 squares: the walls of the neck meet at 2.
    let neck = poly(&[(0.0, 0.0), (20.0, 0.0), (20.0, 8.0), (30.0, 8.0), (30.0, 0.0), (50.0, 0.0), (50.0, 20.0), (30.0, 20.0), (30.0, 12.0), (20.0, 12.0), (20.0, 20.0), (0.0, 20.0)], 0);
    closes("a neck", &one(neck), 1.0, 2.0, "two walls meet");
    // A hole 3 from the wall, both moving: 1.5. Two holes 4 apart: 2. A hole that narrows (negative): its radius.
    let square = || poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)], 0);
    closes("a hole near a wall", &Profile { outer: square(), holes: vec![hole(8.0, 20.0, 5.0)] }, 1.0, 1.5, "two walls meet");
    closes("two holes", &Profile { outer: square(), holes: vec![hole(13.0, 20.0, 5.0), hole(27.0, 20.0, 5.0)] }, 1.0, 2.0, "two walls meet");
    closes("a hole that narrows", &Profile { outer: square(), holes: vec![hole(20.0, 20.0, 5.0)] }, -1.0, 5.0, "a rounded wall shrinks to nothing");
    let ell = || poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 12.0), (12.0, 12.0), (12.0, 40.0), (0.0, 40.0)], 0);
    closes("an L's arms", &one(ell()), 1.0, 6.0, "a wall shrinks to nothing"); // the arm's 12 mm end
    // A hole r 4 about (6, 6) in the corner square: 2 from the walls x = 0 and y = 0, so 1.
    closes("a hole in an L's corner", &Profile { outer: ell(), holes: vec![hole(6.0, 6.0, 4.0)] }, 1.0, 1.0, "two walls meet");
    // A corner against an arc: a square hole's corner widening toward a disc's rim: sqrt(2) (5 + d) = 12 - d.
    let sq = poly(&[(-5.0, -5.0), (-5.0, 5.0), (5.0, 5.0), (5.0, -5.0)], 40);
    let disc = lp(vec![arc((0.0, 0.0), 12.0, 0.0, TAU, 0)], PI * 144.0);
    closes("a square hole in a disc", &Profile { outer: disc.clone(), holes: vec![sq] }, 1.0, (12.0 - 5.0 * 2f64.sqrt()) / (1.0 + 2f64.sqrt()), "two walls meet");
    closes("a ring", &Profile { outer: disc, holes: vec![hole(0.0, 0.0, 6.0)] }, 1.0, 3.0, "two walls meet");
}

#[test]
fn what_a_taper_does_not_build_is_said() {
    let half = Profile { outer: lp(vec![arc((0.0, 0.0), 10.0, 0.0, PI, 0), line((-10.0, 0.0), (10.0, 0.0), 1)], 50.0 * PI), holes: vec![] };
    assert_eq!(solid(&half, 5.0, 2.0).err(), Some(Refusal::Unsupported(brep_core::taper::TAPER_CORNER)));
    let sq = Profile { outer: poly(&[(0.0, 0.0), (9.0, 0.0), (9.0, 9.0), (0.0, 9.0)], 0), holes: vec![] };
    assert_eq!(solid(&sq, 5.0, 90.0).err(), Some(Refusal::Unsupported(brep_core::taper::TAPER_ANGLE)));
    let lean = extrude_tapered(&sq, &Frame::WORLD, Vec3::new(0.0, 0.2, 1.0), 5.0, 0.03, T);
    assert_eq!(lean.err(), Some(Refusal::Unsupported(brep_core::taper::TAPER_OBLIQUE)));
    let e = solid(&sq, 200.0, 2.0).unwrap_err();
    println!("{}", e.sentence().unwrap());
    assert_eq!(e.sentence().unwrap(), "the taper closes 128.863 mm along, where a wall shrinks to nothing; make the extrude shorter than that, or the taper less than 1.288 degrees");
}
