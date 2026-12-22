// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CONE-CYL (LEDGER SR1665): a round hole's wall across a cone. A countersink run into another hole, another countersink or a counterbore,
//! and a round hole across a taper, each against a volume reckoned another way: beside each other, the union of two circles' areas
//! integrated over the depth; across, the hole's chord through the taper integrated over the hole's disc. Watertight at three chords.
//! The curve itself, its reading on either face, and the refusals by their sentences.

use brep_core::boolean::TAPER_NEAR;
use brep_core::conecyl::{ALONG_SIDE, BREAKS_OUT, THROUGH_TIP, TWO_SLOPES};
use brep_core::{Brep, ConeCyl, Curve, Frame, Intersection, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, intersect, revolve, tessellate, validate, volume};
use geom_core::{Arc2, Plane, Transform};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

fn disc(r: f64) -> Profile {
    Profile { outer: Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(0.0, 0.0), radius: r, start: 0.0, sweep: TAU }, src: EntityId(0) }], area: PI * r * r }, holes: vec![] }
}

fn rod(o: Vec3, axis: Vec3, x: Vec3, r: f64, l: f64) -> Brep {
    extrude(&disc(r), &Frame::new(o, axis, x).unwrap(), axis, l, T).unwrap()
}

/// The 40 x 30 x 10 plate, its top at z 0.
fn plate() -> Brep {
    extrude(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)]), &Frame::new(Vec3::Z * -10.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 10.0, T).unwrap()
}

/// A meridian (radius, depth) turned about the upright axis at (x, y), its seam at `seam`.
fn turned(q: &[(f64, f64)], x: f64, y: f64, seam: f64) -> Brep {
    let e = Vec3::new(seam.cos(), seam.sin(), 0.0);
    let q: Vec<(f64, f64)> = q.iter().map(|p| (p.0, -p.1)).rev().collect();
    revolve(&poly(&q), &Frame::new(Vec3::new(x, y, 0.0), e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// A through hole of radius r whose countersink is `big` wide in radius at the face, its side leaning k mm per mm.
fn sunk(r: f64, big: f64, k: f64, x: f64, y: f64, seam: f64) -> Brep {
    turned(&[(0.0, 0.0), (big, 0.0), (r, (big - r) / k), (r, 10.0), (0.0, 10.0)], x, y, seam)
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    println!("{what}: {got} want {want} ({:.1e})", (got - want) / want);
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

/// The integral of f over [a, b] by the double exponential rule, which a square root at either end does not disturb. `f` is given the
/// distance to the nearer end's side as well as the point only through the point.
fn quad(f: &dyn Fn(f64) -> f64, a: f64, b: f64) -> f64 {
    let h = 1.0 / 64.0;
    (-260..=260)
        .map(|i| {
            let u = PI / 2.0 * (i as f64 * h).sinh();
            let w = PI / 2.0 * (i as f64 * h).cosh() / u.cosh().powi(2);
            w * f((a + b) * 0.5 + (b - a) * 0.5 * u.tanh())
        })
        .sum::<f64>()
        * h
        * (b - a)
        * 0.5
}

/// The area two circles cover together, d apart.
fn cover(a: f64, b: f64, d: f64) -> f64 {
    let whole = PI * (a * a + b * b);
    if d >= a + b {
        return whole;
    }
    if d <= (a - b).abs() {
        return PI * a.max(b).powi(2);
    }
    let x = ((d * d + a * a - b * b) / (2.0 * d * a)).clamp(-1.0, 1.0).acos();
    let y = ((d * d + b * b - a * a) / (2.0 * d * b)).clamp(-1.0, 1.0).acos();
    whole - (a * a * (x - x.sin() * x.cos()) + b * b * (y - y.sin() * y.cos()))
}

/// What two upright cutters d apart take from the 10 mm plate, their radii at each depth given, split where a profile bends or the two
/// circles come to touch (found by halving).
fn taken(ra: &dyn Fn(f64) -> f64, rb: &dyn Fn(f64) -> f64, bends: &[f64], d: f64) -> f64 {
    let mut cuts = vec![0.0, 10.0];
    cuts.extend(bends.iter().copied().filter(|z| *z > 0.0 && *z < 10.0));
    let touch: [&dyn Fn(f64) -> f64; 2] = [&|z| ra(z) + rb(z) - d, &|z| (ra(z) - rb(z)).abs() - d];
    for g in touch {
        for i in 0..2000 {
            let (mut a, mut b) = (i as f64 / 200.0, (i + 1) as f64 / 200.0);
            if (g(a) > 0.0) != (g(b) > 0.0) {
                for _ in 0..80 {
                    let m = (a + b) * 0.5;
                    if (g(m) > 0.0) == (g(a) > 0.0) { a = m } else { b = m }
                }
                cuts.push(a);
            }
        }
    }
    cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    cuts.dedup_by(|a, b| (*a - *b).abs() < 1e-12);
    cuts.windows(2).map(|w| quad(&|z| cover(ra(z), rb(z), d), w[0], w[1])).sum()
}

const PLATE: f64 = 12000.0;

/// A countersink (hole r 2, 10 wide, three angles) beside a plain hole: overlapping its mouth, swallowing it, over it off centre so that
/// the cone goes right round the hole. Either drilled first, the seams anywhere.
#[test]
fn a_countersink_into_a_plain_hole() {
    for deg in [82.0f64, 90.0, 120.0] {
        let k = (deg / 2.0).to_radians().tan();
        let sink = |z: f64| (5.0 - k * z).max(2.0);
        for (r, d) in [(3.0, 7.0), (3.0, 5.5), (1.0, 3.8), (3.0, 1.5), (6.0, 4.5), (3.0, 4.2)] {
            let want = PLATE - taken(&sink, &|_| r, &[3.0 / k], d);
            for (i, seam) in [0.0, 1.0, PI].into_iter().enumerate() {
                let hole = turned(&[(0.0, 0.0), (r, 0.0), (r, 10.0), (0.0, 10.0)], 20.0 - d, 15.0, seam);
                let cs = sunk(2.0, 5.0, k, 20.0, 15.0, seam * 0.5);
                let (a, b) = if i % 2 == 0 { (&hole, &cs) } else { (&cs, &hole) };
                let x = difference(&difference(&plate(), a, T).unwrap(), b, T).unwrap_or_else(|e| panic!("{deg} {r} {d} {seam}: {e:?}"));
                check(&format!("{deg} deg, hole r {r} at {d}, seam {seam}"), &x, want);
            }
        }
    }
}

/// Two countersinks of one angle: of one width (they meet in an upright flat) and of two (a leaning one), and a countersink into a
/// counterbore.
#[test]
fn countersinks_into_each_other_and_into_a_counterbore() {
    let k = 1.0;
    let sink = |big: f64| move |z: f64| (big - k * z).max(2.0);
    for (b1, b2, d) in [(5.0, 5.0, 8.0), (5.0, 5.0, 4.5), (5.0, 3.5, 7.0), (6.0, 3.0, 4.2)] {
        for seam in [0.0, 2.0, PI] {
            let x = difference(&difference(&plate(), &sunk(2.0, b1, k, 14.0, 15.0, seam), T).unwrap(), &sunk(2.0, b2, k, 14.0 + d, 15.0, 0.3), T).unwrap_or_else(|e| panic!("{b1} {b2} {d} {seam}: {e:?}"));
            check(&format!("sinks {b1} {b2}, {d} apart, seam {seam}"), &x, PLATE - taken(&sink(b1), &sink(b2), &[b1 - 2.0, b2 - 2.0], d));
        }
    }
    let bore = turned(&[(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (2.0, 4.0), (2.0, 10.0), (0.0, 10.0)], 15.0, 15.0, 0.0);
    let x = difference(&difference(&plate(), &bore, T).unwrap(), &sunk(2.0, 5.0, k, 22.0, 15.0, 0.0), T).unwrap();
    // The bore's step is a jump: its own depth is a cut of the integral.
    let (up, down) = (|z: f64| if z < 4.0 { 4.0 } else { 2.0 }, sink(5.0));
    let part = |a: f64, b: f64, r: f64| {
        let mut cuts = vec![a, b];
        cuts.extend([3.0, 5.0 - (7.0 - r)].into_iter().filter(|z| *z > a && *z < b));
        cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        cuts.windows(2).map(|w| quad(&|z| cover(r, down(z), 7.0), w[0], w[1])).sum::<f64>()
    };
    assert_eq!((up(1.0), up(5.0)), (4.0, 2.0));
    check("into a counterbore", &x, PLATE - part(0.0, 4.0, 4.0) - part(4.0, 10.0, 2.0));
}

/// A blind bore drilled up into a taper beside its axis, out through the leaning side: the cone's circle narrows past the bore's.
#[test]
fn a_bore_that_leaves_through_a_leaning_side() {
    let bar = turned(&[(0.0, 0.0), (5.0, 0.0), (10.0, 10.0), (0.0, 10.0)], 0.0, 0.0, 0.7);
    let whole = PI * 10.0 * (100.0 + 50.0 + 25.0) / 3.0;
    for (r, d, h) in [(1.0, 6.1, 6.0), (2.0, 6.5, 8.0), (3.0, 4.5, 9.0)] {
        let x = difference(&bar, &rod(Vec3::new(-d, 0.0, -10.0), Vec3::Z, Vec3::Y, r, h), T).unwrap_or_else(|e| panic!("{r} {d}: {e:?}"));
        // The bore's circle less what lies past the cone's: the two together, less the cone's own.
        let side = |z: f64| 10.0 - 0.5 * z;
        let mut cuts = vec![0.0, h];
        cuts.extend([2.0 * (10.0 - d - r), 2.0 * (10.0 - d + r)].into_iter().filter(|z| *z > 0.0 && *z < h));
        cuts.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let took: f64 = cuts.windows(2).map(|w| quad(&|z| PI * (r * r + side(z).powi(2)) - cover(r, side(z), d), w[0], w[1])).sum();
        check(&format!("bore r {r} at {d}, {h} deep"), &x, whole - took);
    }
}

/// The volume a hole of radius r along `z` through `o` takes from the cone about Z of radius r0 + k h: its chord over its disc, by Gauss
/// along the radius (the smooth part) and equal steps round.
fn chord(o: Vec3, z: Vec3, r: f64, r0: f64, k: f64) -> f64 {
    let f = Frame::new(o, z, if z.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }).unwrap();
    let len = |p: Vec3| {
        // |across|^2 = (r0 + k h)^2 along p + s z.
        let a = z.x * z.x + z.y * z.y - (k * z.z).powi(2);
        let b = p.x * z.x + p.y * z.y - (r0 + k * p.z) * k * z.z;
        let c = p.x * p.x + p.y * p.y - (r0 + k * p.z).powi(2);
        2.0 * (b * b - a * c).sqrt() / a
    };
    let n = 256;
    (0..n).map(|i| TAU * i as f64 / n as f64).map(|t| quad(&|q| q * len(f.at(q * t.cos(), q * t.sin(), 0.0)), 0.0, r)).sum::<f64>() * TAU / n as f64
}

/// A lanyard hole through a round tapered handle: square across, off its axis, slanted either way, near the side; steep tapers and
/// shallow; tapering up and down.
#[test]
fn a_round_hole_across_a_taper() {
    for (r0, k) in [(12.0f64, -0.05f64), (8.0, 0.05), (20.0, -0.3)] {
        let whole = PI * 40.0 * (r0 * r0 + r0 * (r0 + 40.0 * k) + (r0 + 40.0 * k).powi(2)) / 3.0;
        for seam in [0.0, 0.7, PI / 2.0] {
            let e = Vec3::new(f64::cos(seam), f64::sin(seam), 0.0);
            let bar = revolve(&poly(&[(0.0, 0.0), (r0, 0.0), (r0 + 40.0 * k, 40.0), (0.0, 40.0)]), &Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap();
            for (r, off, lean) in [(2.5, 0.0, 0.0f64), (2.0, 3.0, 0.0), (1.5, -4.0, 0.3), (2.5, 1.0, -0.25), (1.0, 6.0, 0.0)] {
                let z = Vec3::new(0.0, lean.cos(), lean.sin());
                let o = Vec3::new(off, 0.0, 20.0);
                let x = difference(&bar, &rod(o - z * 30.0, z, Vec3::X, r, 60.0), T).unwrap_or_else(|e| panic!("{r0} {k} {seam} {r} {off} {lean}: {e:?}"));
                check(&format!("taper {r0} {k}, hole r {r} off {off} lean {lean}, seam {seam}"), &x, whole - chord(o, z, r, r0, k));
            }
        }
    }
}

/// Moved, turned over and mirrored, the edge goes with the body.
#[test]
fn moved_and_mirrored() {
    let x = difference(&difference(&plate(), &rod(Vec3::new(13.0, 15.0, -11.0), Vec3::Z, Vec3::X, 3.0, 12.0), T).unwrap(), &sunk(2.0, 5.0, 1.0, 20.0, 15.0, 0.0), T).unwrap();
    let want = volume(&x).unwrap();
    let m = x.mirrored(&Plane::from_point_normal(Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, -2.0, 0.5)).unwrap()).unwrap();
    check("mirrored", &m, want);
    let rot = geom_core::Quat::from_axis_angle(Vec3::new(1.0, 1.0, 0.3), 2.0).unwrap();
    check("moved", &x.transformed(&Transform { rot, scale: 1.0, trans: Vec3::new(5.0, -7.0, 11.0) }).unwrap(), want);
}

fn curves(f: Frame, r: f64, g: Frame, r0: f64, k: f64) -> Result<Vec<ConeCyl>, Refusal> {
    match intersect(&Surface::Cylinder { f, r }, &Surface::Cone { f: g, r0, k }, T)? {
        Intersection::Curves(c) => Ok(c.into_iter().map(|c| if let Curve::ConeCyl(c) = c { *c } else { panic!("{c:?}") }).collect()),
        x => panic!("{x:?}"),
    }
}

/// The placings the design named, and the ones that would show a wrong root: on both surfaces, its derivatives, its bounds, its point's
/// own parameter, and read in either face either way round.
#[test]
fn the_curve_is_on_both_surfaces_and_read_on_either() {
    let g = Frame::WORLD;
    let at = |x: f64, y: f64, h: f64| Vec3::new(x, y, h);
    let fr = |o: Vec3, z: Vec3| Frame::new(o, z, if z.x.abs() < 0.8 { Vec3::X } else { Vec3::Y }).unwrap();
    for (f, r, r0, k, n) in [
        (fr(at(-7.0, 0.0, 0.0), Vec3::Z), 3.0, 5.0, 1.0, 1),
        (fr(at(-1.0, 0.0, 4.0), -Vec3::Z), 3.0, 5.0, 1.0, 1),
        (fr(at(7.0, 2.0, 0.0), Vec3::new(0.2, 0.1, 1.0)), 3.0, 5.0, -1.0, 1),
        (fr(at(0.0, -20.0, 40.0), Vec3::Y), 2.5, 12.0, -0.05, 2),
        (fr(at(4.0, -20.0, 40.0), Vec3::new(0.0, 0.52f64.cos(), 0.52f64.sin())), 2.5, 12.0, -0.05, 2),
    ] {
        let cs = curves(f, r, g, r0, k).unwrap();
        assert_eq!(cs.len(), n);
        for c in cs.into_iter().flat_map(|c| [c, c.turned()]) {
            let (sp, h) = (c.speed(), 1e-5);
            for i in 0..720 {
                let t = TAU * i as f64 / 720.0 + 0.001;
                let (p, d, d2) = c.eval(t);
                let (x, y, v) = g.local(p);
                assert!((x.hypot(y) - (r0 + k * v)).abs() <= 2e-13 * (r0 + 50.0) && r0 + k * v > 0.0, "on the cone's nappe: {}", x.hypot(y) - (r0 + k * v));
                let (x, y, _) = f.local(p);
                assert!((x.hypot(y) - r).abs() <= 1e-13 * 50.0);
                assert!(d.mag() <= sp * (1.0 + 1e-12), "{} past {sp}", d.mag());
                let (a, b) = (c.point(t - h), c.point(t + h));
                assert!(((b - a) * (0.5 / h) - d).mag() <= 1e-6 * sp && ((a + b - p * 2.0) * (1.0 / (h * h)) - d2).mag() <= 1e-3 * (1.0 + c.bend(0.0, TAU)));
                assert!(c.dist(p) <= 1e-12 && (libm_rem(c.param(p) - t)).abs() <= 1e-12);
                // Either face, its frame turned and run back: the angle gained, the speed, the crossing found again.
                for s in [Surface::Cylinder { f, r }, Surface::Cone { f: g, r0, k }] {
                    let q = s.frame();
                    for fr in [*q, Frame { o: q.o + q.z * 3.0, x: q.y, y: q.x, z: -q.z }] {
                        let on = c.on(&fr);
                        let ang = |p: Vec3| { let (x, y, _) = fr.local(p); y.atan2(x) };
                        assert!(libm_rem(on.du(0.3, t) - (ang(p) - ang(c.point(0.3)))).abs() <= 1e-11);
                        assert!(((on.du(t, t + h) - on.du(t, t - h)) * 0.5 / h - on.speed(t).0).abs() <= 1e-6 * (1.0 + on.speed(t).0.abs()));
                        if on.turns().iter().all(|x| libm_rem(x - t).abs() > 0.05) {
                            assert!(on.cross_u(0.0, TAU, ang(p)).iter().any(|x| libm_rem(x.0 - t).abs() <= 1e-9), "{t}: {:?}", on.cross_u(0.0, TAU, ang(p)));
                        }
                    }
                }
            }
        }
    }
    // The tip inside the hole: the edge goes right round the cone; outside it, it comes back.
    let turn = |x: f64| curves(fr(at(x, 0.0, 0.0), Vec3::Z), 3.0, g, 5.0, 1.0).unwrap()[0].on(&g).du(0.0, TAU);
    assert!((turn(-1.0) - TAU).abs() < 1e-12 && turn(-7.0).abs() < 1e-12);
}

fn libm_rem(a: f64) -> f64 {
    a - TAU * (a / TAU).round()
}

/// Every refusal, by the sentence a person reads.
#[test]
fn what_is_refused_and_what_it_says() {
    #[track_caller]
    fn said(r: Result<Brep, Refusal>) -> &'static str {
        match r {
            Err(Refusal::Unsupported(w)) => w,
            x => panic!("{:?}", x.map(|b| b.faces.len())),
        }
    }
    let hole = |r: f64, d: f64| difference(&plate(), &rod(Vec3::new(20.0 - d, 15.0, -11.0), Vec3::Z, Vec3::X, r, 12.0), T).unwrap();
    // The hole's wall through the countersink's own axis, and a thousandth of it to either side.
    for d in [3.0, 3.002, 2.998] {
        assert_eq!(said(difference(&hole(3.0, d), &sunk(2.0, 5.0, 1.0, 20.0, 15.0, 0.0), T)), THROUGH_TIP);
    }
    let want = |d: f64| PLATE - taken(&|z| (5.0 - z).max(2.0), &|_| 3.0, &[3.0], d);
    for d in [3.01, 2.99] {
        check(&format!("a hundredth off, {d}"), &difference(&hole(3.0, d), &sunk(2.0, 5.0, 1.0, 20.0, 15.0, 0.0), T).unwrap(), want(d));
    }
    // Two countersinks of different angles; one on each side of the plate.
    let first = difference(&plate(), &sunk(2.0, 5.0, 1.0, 14.0, 15.0, 0.0), T).unwrap();
    assert_eq!(said(difference(&first, &sunk(2.0, 5.0, 0.8, 22.0, 15.0, 0.0), T)), TWO_SLOPES);
    // A hole across a taper: wider than it, out through its side, and along its side.
    let bar = turned(&[(0.0, 0.0), (12.0, 0.0), (10.0, 40.0), (0.0, 40.0)], 0.0, 0.0, 0.0);
    let across = |x: f64, r: f64, z: Vec3| difference(&bar, &rod(Vec3::new(x, 0.0, -20.0) - z * 30.0, z, Vec3::X, r, 60.0), T);
    assert_eq!(said(across(9.5, 2.5, Vec3::Y)), BREAKS_OUT);
    assert_eq!(said(across(0.0, 11.5, Vec3::Y)), BREAKS_OUT);
    assert!(across(8.0, 2.5, Vec3::Y).is_ok());
    let cone = Surface::Cone { f: Frame::WORLD, r0: 12.0, k: -0.5 };
    let f = Frame::new(Vec3::new(-3.0, 0.0, 0.0), Vec3::new(-0.5, 0.0, 1.0), Vec3::Y).unwrap();
    assert!(matches!(intersect(&Surface::Cylinder { f, r: 1.0 }, &cone, T), Err(Refusal::Unsupported(ALONG_SIDE))));
    // A later slot that runs over the new edge.
    let x = difference(&hole(3.0, 7.0), &sunk(2.0, 5.0, 1.0, 20.0, 15.0, 0.0), T).unwrap();
    let slot = extrude(&poly(&[(12.0, 14.0), (30.0, 14.0), (30.0, 16.0), (12.0, 16.0)]), &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 2.0, T).unwrap();
    assert_eq!(said(difference(&x, &slot, T)), TAPER_NEAR);
    // One well clear of it is cut.
    let far = extrude(&poly(&[(30.0, 14.0), (45.0, 14.0), (45.0, 16.0), (30.0, 16.0)]), &Frame::new(Vec3::Z * -1.0, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 2.0, T).unwrap();
    check("a slot clear of the edge", &difference(&x, &far, T).unwrap(), want(7.0) - 20.0);
}
