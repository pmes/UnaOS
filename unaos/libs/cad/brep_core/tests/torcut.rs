// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1720): the edge a flat, or a round cut parallel to the axis, leaves on a torus: on both surfaces, smooth, its
//! questions answered in closed form, its circles still circles.

mod common;

use brep_core::curve::Frame;
use brep_core::{Curve, Cutter, Intersection, Refusal, Surface, SurfaceKind, Tol, TorusCut, Vec3, intersect};
use core::f64::consts::{FRAC_PI_2, PI, TAU};

const T: Tol = Tol::DEFAULT;

/// A fixed sequence (splitmix64), so a red is the same red every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn on(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.roll()
    }
    fn way(&mut self) -> Vec3 {
        let (z, a) = (self.on(-1.0, 1.0), self.on(0.0, TAU));
        let r = (1.0 - z * z).sqrt();
        Vec3::new(r * a.cos(), r * a.sin(), z)
    }
    fn frame(&mut self) -> Frame {
        let (o, z, x) = (self.way() * 5.0, self.way(), self.way());
        Frame::new(o, z, x).unwrap()
    }
}

/// A random ring and one of its two cuts; tubes 0.1 to 20, rings from 0.3 tube radii (a rim rounded past half its width).
fn pair(d: &mut Dice, flat: bool) -> (Surface, Surface) {
    let minor = 10f64.powf(d.on(-1.0, 1.3));
    let major = d.on(0.3, 8.0) * minor;
    let g = d.frame();
    let ring = Surface::Torus { f: g, major, minor };
    if flat {
        let (tilt, a) = (if d.roll() < 0.3 { FRAC_PI_2 } else { d.on(0.01, FRAC_PI_2) }, d.on(0.0, TAU));
        let n = (g.x * a.cos() + g.y * a.sin()) * tilt.sin() + g.z * tilt.cos();
        let at = d.on(-1.0, 1.0) * (major * tilt.sin() + minor);
        (ring, Surface::Plane { f: Frame::new(g.o + n * at, n, g.x + g.z * 0.3).unwrap() })
    } else {
        let (l, a, r) = (d.on(0.05, 1.3) * (major + minor), d.on(0.0, TAU), d.on(0.02, 1.2) * (major + minor));
        let o = g.o + (g.x * a.cos() + g.y * a.sin()) * l + g.z * d.on(-9.0, 9.0);
        let z = if d.roll() < 0.5 { g.z } else { -g.z };
        (ring, Surface::Cylinder { f: Frame::new(o, z, g.x * 0.3 + g.y).unwrap(), r })
    }
}

fn cuts(a: &Surface, b: &Surface) -> Vec<TorusCut> {
    match intersect(a, b, T) {
        Ok(Intersection::Curves(cs)) => cs.into_iter().map(|c| if let Curve::Torus(c) = c { *c } else { panic!("{c:?}") }).collect(),
        Ok(Intersection::Empty) | Err(Refusal::Undecided { .. }) => Vec::new(),
        x => panic!("{x:?}"),
    }
}

/// Condition 1: thousands of points a family, on both surfaces to 1e-12 of the ring's size (at least a millimetre); the point's own
/// parameter found again; dP/dt the difference quotient; the bound on it a bound.
#[test]
fn every_point_is_on_both_surfaces() {
    let mut d = Dice(1670);
    for flat in [true, false] {
        let (mut n, mut worst, mut kinds) = (0, 0.0f64, [0; 2]);
        for _ in 0..6000 {
            let (ring, by) = pair(&mut d, flat);
            let Surface::Torus { major, minor, .. } = ring else { unreachable!() };
            let size = (major + minor).max(1.0);
            for c in cuts(&ring, &by) {
                kinds[(c.side != 0) as usize] += 1;
                for i in 0..6 {
                    let t = if i < 4 { d.on(-PI, PI) } else { [FRAC_PI_2, -FRAC_PI_2][i - 4] };
                    let (p, w) = c.eval(t);
                    n += 1;
                    let off = ring.distance(p).max(by.distance(p)) / size;
                    worst = worst.max(off);
                    assert!(off <= 1e-12, "{off:e}: {c:?} at {t}");
                    // Away from a place where it is not smooth.
                    if c.pieces(t - 0.05, t + 0.05).len() > 2 {
                        continue;
                    }
                    let h = 1e-5;
                    let q = (c.point(t + h) - c.point(t - h)) * (0.5 / h);
                    assert!(q.dist(w) <= 1e-5 * size * (1.0 + w.mag() / size), "{q:?} {w:?} {c:?} at {t}");
                    assert!(c.speed(t - 0.05, t + 0.05) >= w.mag() * (1.0 - 1e-12), "{} {}", c.speed(t - 0.05, t + 0.05), w.mag());
                    assert!(c.point(c.param(p)).dist(p) <= 1e-9 * size && c.dist(p) <= 1e-9 * size);
                }
            }
        }
        println!("{}: {n} points, worst {worst:.1e}, {kinds:?} (turning back, round the tube)", if flat { "flats" } else { "round cuts" });
        assert!(n > 20_000 && kinds[0] > 500 && kinds[1] > 500);
    }
}

/// Read in the (u, v) of a face on either surface: the point back, u gained along the arc, its crossings with a line of constant u, its
/// turnings and its extremes, against 4,000 samples.
#[test]
fn a_face_reads_the_curve_as_it_is() {
    let mut d = Dice(1720);
    let mut seen = 0;
    for i in 0..400 {
        let (ring, by) = pair(&mut d, i % 2 == 0);
        for c in cuts(&ring, &by) {
            if c.pieces(-PI, PI).len() > 60 {
                continue;
            }
            for s in [ring, by] {
                if let Surface::Plane { .. } = s {
                    continue;
                }
                // The face's frame may start elsewhere and run back.
                let f0 = *s.frame();
                let f = if d.roll() < 0.5 { f0 } else { Frame { o: f0.o, x: f0.y, y: f0.x, z: -f0.z } };
                let s = match s {
                    Surface::Torus { major, minor, .. } => Surface::Torus { f, major, minor },
                    Surface::Cylinder { r, .. } => Surface::Cylinder { f, r },
                    _ => unreachable!(),
                };
                let on = c.on(&f);
                const N: usize = 4000;
                let ts: Vec<f64> = (0..=N).map(|k| -PI + TAU * k as f64 / N as f64).collect();
                let u0 = {
                    let (x, y, _) = f.local(c.point(-PI));
                    y.atan2(x)
                };
                let us: Vec<f64> = ts.iter().map(|&t| u0 + on.du(-PI, t)).collect();
                let size = f.o.mag() + c.major + c.minor;
                for (&t, &u) in ts.iter().zip(&us).step_by(97) {
                    assert!(s.point(u, on.v(t)).dist(c.point(t)) <= 1e-9 * size, "{c:?} at {t}");
                }
                assert!(us.windows(2).all(|w| (w[1] - w[0]).abs() < 1.0), "u jumps: {c:?}");
                // Crossings: the count is the samples', each one on the line.
                for _ in 0..3 {
                    let u = d.on(-PI, PI);
                    let got = on.cross_u(-PI, PI, u);
                    let side = |x: f64| ((x - u) / 2.0).sin() > 0.0;
                    let want = us.windows(2).filter(|w| side(w[0]) != side(w[1]) && ((w[0] - u) / 2.0).cos().abs() > 0.5).count();
                    assert_eq!(got.len(), want, "u {u}: {c:?}");
                    for (t, v) in got {
                        assert!(s.point(u, v).dist(c.point(t)) <= 1e-8 * size);
                    }
                }
                let (lo, hi) = on.v_range(-PI, PI);
                let vs: Vec<f64> = ts.iter().map(|&t| on.v(t)).collect();
                let (a, b) = vs.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, v| (m.0.min(*v), m.1.max(*v)));
                assert!(lo <= a + 1e-12 * size && hi >= b - 1e-12 * size && (lo - a).abs() + (hi - b).abs() <= 1e-4 * size, "{lo} {a} {hi} {b}");
                let turns = us.windows(3).filter(|w| (w[1] - w[0]) * (w[2] - w[1]) < 0.0).count();
                let own = on.turns().len();
                assert!(own >= turns, "{own} {turns} {c:?}"); // the seam of the samples may hide one
                seen += 1;
            }
        }
    }
    println!("{seen} readings");
    assert!(seen > 300);
}

/// Condition 1: the strip a flat mills off a 2 mm round on a ring of 8 (the end of a 20 mm shaft): the integral round the curve against
/// the integral across the strip, by a rule of its own.
#[test]
fn the_strip_a_flat_mills_off_a_round() {
    let g = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
    let (major, minor) = (8.0, 2.0);
    let ring = Surface::Torus { f: g, major, minor };
    for d in [9.0, 6.0, 5.999, 6.001, 8.5, 2.0] {
        let by = Surface::Plane { f: Frame::new(Vec3::new(d, 0.0, 0.0), Vec3::X, Vec3::Y).unwrap() };
        // Each v from the outer side up to the top of the round, or to where the flat leaves it.
        let top = (((d - major) / minor).clamp(-1.0, 1.0)).acos().min(FRAC_PI_2);
        let mut got = 0.0;
        for c in cuts(&ring, &by) {
            let on = c.on(&g);
            let foot = |p: Vec3| c.param(p);
            // The curve above the outer side: from where it stands at v = 0 to v = top, on each side of the flat's normal.
            for s in [1.0, -1.0] {
                let at = |v: f64| {
                    let rho = major + minor * v.cos();
                    let y = (rho * rho - d * d).max(0.0).sqrt() * s;
                    Vec3::new(d, y, minor * v.sin())
                };
                if c.point(foot(at(0.0))).dist(at(0.0)) > 1e-9 {
                    continue;
                }
                let (a, mut b) = (foot(at(0.0)), foot(at(top)));
                while b - a > PI {
                    b -= TAU;
                }
                while a - b > PI {
                    b += TAU;
                }
                let area: f64 = common::rule(&c.pieces(a, b), |t| {
                    let (x, y, _) = g.local(c.point(t));
                    y.atan2(x).abs() * (major + minor * on.v(t).cos()) * minor * on.speed(t).1
                });
                got += area;
            }
        }
        // v = top - s^2 takes the root out of the end.
        let parts: Vec<(f64, f64)> = (0..200).map(|i| (i as f64 / 200.0 * top.sqrt(), (i + 1) as f64 / 200.0 * top.sqrt())).collect();
        let want = 2.0
            * common::rule(&parts, |s| {
                let rho = major + minor * (top - s * s).cos();
                (d / rho).min(1.0).acos() * rho * minor * 2.0 * s
            });
        println!("{d}: {got} against {want}");
        assert!((got - want).abs() <= 1e-12 * want, "{d}: {got} {want}");
    }
}

/// Condition 4: where the section is a circle it is one: a flat square to the axis and a bore about it, as before; and a flat holding it.
#[test]
fn circles_stay_circles_and_the_rest_is_refused_by_name() {
    let g = Frame::new(Vec3::new(1.0, 2.0, 3.0), Vec3::Z, Vec3::X).unwrap();
    let ring = Surface::Torus { f: g, major: 8.0, minor: 2.0 };
    let all = |s: &Surface| match intersect(&ring, s, T).unwrap() {
        Intersection::Curves(cs) => cs,
        x => panic!("{x:?}"),
    };
    let square = all(&Surface::Plane { f: Frame::new(g.o + g.z, Vec3::Z, Vec3::X).unwrap() });
    let r3 = 3f64.sqrt();
    let mut rs: Vec<f64> = square.iter().map(|c| if let Curve::Circle { r, .. } = c { *r } else { panic!("{c:?}") }).collect();
    rs.sort_by(f64::total_cmp);
    assert!((rs[0] - 8.0 + r3).abs() < 1e-14 && (rs[1] - 8.0 - r3).abs() < 1e-14, "{rs:?}");
    let bore = all(&Surface::Cylinder { f: Frame::new(g.o, Vec3::Z, Vec3::Y).unwrap(), r: 9.0 });
    assert!(bore.len() == 2 && bore.iter().all(|c| matches!(c, Curve::Circle { r, .. } if *r == 9.0)));
    let holds = all(&Surface::Plane { f: Frame::new(g.o, Vec3::new(0.6, 0.8, 0.0), Vec3::Z).unwrap() });
    assert_eq!(holds.len(), 2);
    for c in &holds {
        let Curve::Circle { f, r } = c else { panic!("{c:?}") };
        assert!(*r == 2.0 && (f.o.dist(g.o) - 8.0).abs() < 1e-14 && f.x.cross(f.y).dist(f.z) < 1e-15);
        assert!((0..16).all(|i| ring.distance(c.point(i as f64)) < 1e-14));
    }
    // A cross hole square to the ring has four curves of its own (SPOKE, SR1755); one that leans has none.
    let across = |lean: f64| Surface::Cylinder { f: Frame::new(g.o, Vec3::new(lean.cos(), 0.0, lean.sin()), Vec3::Y).unwrap(), r: 1.0 };
    let four = all(&across(0.0));
    assert!(four.len() == 4 && four.iter().all(|c| matches!(c, Curve::Spoke(_)) && (0..16).all(|i| [&ring, &across(0.0)].iter().all(|s| s.distance(c.point(i as f64)) < 1e-12))));
    assert_eq!(intersect(&across(0.1), &ring, T), Err(Refusal::NotClosedForm { a: SurfaceKind::Cylinder, b: SurfaceKind::Torus }));
    // A flat that only touches the ring's outer side.
    for (d, ok) in [(10.0 - 1e-7, false), (10.0 - 1e-5, true)] {
        let got = intersect(&Surface::Plane { f: Frame::new(g.o + Vec3::X * d, Vec3::X, Vec3::Z).unwrap() }, &ring, T);
        assert_eq!(got.is_ok(), ok, "{d}: {got:?}");
    }
}

/// Condition 3, the curve's half: the arc of a 4 mm deep keyway's floor on the end of a 20 mm shaft rounded 2 mm is as smooth as any
/// other, though the whole curve crosses itself on the ring's inner side; an arc that runs there is refused with the figures.
#[test]
fn where_it_crosses_itself() {
    let g = Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap();
    let ring = Surface::Torus { f: g, major: 8.0, minor: 2.0 };
    for d in [6.0, 6.0 + 1e-13, 6.0 - 1e-13, 6.0015, 5.9985] {
        for c in cuts(&ring, &Surface::Plane { f: Frame::new(Vec3::X * d, Vec3::X, Vec3::Y).unwrap() }) {
            let (a, b) = (c.param(Vec3::new(d, (100.0 - d * d).sqrt(), 0.0)), c.param(Vec3::new(d, (64.0 - d * d).sqrt(), 2.0)));
            let (lo, hi) = (a.min(b), a.max(b));
            let (lo, hi) = if hi - lo > PI { (hi, lo + TAU) } else { (lo, hi) };
            if c.dist(Vec3::new(d, (100.0 - d * d).sqrt(), 0.0)) > 1e-6 {
                continue;
            }
            let all = c.crossings();
            assert!(all.iter().all(|(t, _)| (0..3).all(|k| !(lo - 0.1..hi + 0.1).contains(&(t + TAU * (k as f64 - 1.0))))), "{d}: {lo} {hi} {all:?}");
            let said = all[0].1.sentence().unwrap_or_default();
            assert_eq!(said, "the edge of the cut would run where it crosses itself on the rounded edge; keep the flat, or the side of the round cut, less than 5.998 mm or more than 6.002 mm from the middle of the ring that rounds it");
        }
    }
    // The figures are what builds: just under and just over, none is refused.
    for d in [5.998, 6.002] {
        for c in cuts(&ring, &Surface::Plane { f: Frame::new(Vec3::X * d, Vec3::X, Vec3::Y).unwrap() }) {
            assert_eq!(c.crossings(), [], "{d}");
        }
    }
    // A groove's own two such places: its near side on the ring's inner side, its far side on the outer.
    for (l, r, near) in [(9.0, 3.0, 6.0), (4.0, 10.0, 6.0), (7.0, 3.0, 10.0)] {
        let by = Surface::Cylinder { f: Frame::new(Vec3::X * l, Vec3::Z, Vec3::Y).unwrap(), r };
        let got: Vec<_> = cuts(&ring, &by).iter().filter_map(|c| c.crossings().pop().map(|x| x.1)).collect();
        assert!(!got.is_empty() && got.iter().all(|r| matches!(r, Refusal::CrossesItself { under, over } if (under - near + 0.002).abs() < 1e-12 && (over - near - 0.002).abs() < 1e-12)), "{l} {r}: {got:?}");
    }
}

/// Moved and mirrored: C'(t) is the moved C(t), and lies on the moved surfaces.
#[test]
fn it_moves_with_its_part() {
    let mut d = Dice(44);
    let mut n = 0;
    for i in 0..200 {
        let (ring, by) = pair(&mut d, i % 2 == 0);
        let (axis, at) = (d.way(), d.way() * 7.0);
        let pl = geom_core::Plane::from_point_normal(at, axis).unwrap();
        for c in cuts(&ring, &by) {
            let c = Curve::Torus(Box::new(c));
            let m = c.mirrored(&pl).unwrap();
            let on = [ring.mirrored(&pl).unwrap(), by.mirrored(&pl).unwrap()];
            for k in 0..12 {
                let t = k as f64 * 0.5;
                let (p, q) = (c.point(t), m.point(t));
                let want = p - pl.normal * (2.0 * (pl.normal.dot(p) - pl.d));
                assert!(q.dist(want) <= 1e-8 * (1.0 + q.mag()), "{q:?} {want:?}");
                assert!(on.iter().all(|s| s.distance(q) <= 1e-11 * (1.0 + q.mag())));
                let (w, z) = (c.tangent(t).unwrap(), m.tangent(t).unwrap());
                let want = w - pl.normal * (2.0 * pl.normal.dot(w));
                assert!(c.speed_ok(t) == false || z.dist(want) <= 1e-6 * (1.0 + w.mag()), "{z:?} {want:?}");
                n += 1;
            }
        }
    }
    assert!(n > 1000);
}

trait Smooth {
    fn speed_ok(&self, t: f64) -> bool;
}
impl Smooth for Curve {
    /// Whether the curve is smooth round t (its pieces there are not cut finer).
    fn speed_ok(&self, t: f64) -> bool {
        matches!(self, Curve::Torus(c) if c.pieces(t - 0.05, t + 0.05).len() <= 2 && matches!(c.by, Cutter::Flat(_) | Cutter::Round(..)))
    }
}
