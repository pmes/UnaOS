// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! STRIP-ON-ROUND (LEDGER SR1939): two rules of the boolean, by themselves. A cut wall of a round and a plain strip of the same round are printed on each other; and a
//! round that touches a round along its own edge, past which its body goes on in such a strip, touches as an edge printed there. Against closed figures.

use brep_core::*;
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use sketch_core::{Edge, Loop};

const T: Tol = Tol::DEFAULT;
const R: f64 = 22.0;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}
fn push(edges: Vec<Edge>, z0: f64, z1: f64) -> Brep {
    extrude(&Profile { outer: Loop { edges, area: 1.0 }, holes: vec![] }, &Frame::new(v(0.0, 0.0, z0), Vec3::Z, Vec3::X).unwrap(), Vec3::Z, z1 - z0, T).unwrap()
}
fn arc(o: Vec2, r: f64, a: f64, b: f64, k: u32) -> Edge {
    Edge::Arc { arc: Arc2 { centre: o, radius: r, start: a, sweep: b - a }, src: EntityId(k) }
}
fn line(a: Vec2, b: Vec2, k: u32) -> Edge {
    Edge::Line { from: a, to: b, src: EntityId(k) }
}
fn at(r: f64, a: f64) -> Vec2 {
    Vec2::new(r * a.cos(), r * a.sin())
}
/// The shaft of radius R, z from -10 to 10, its seam at `s`, a slot 8 wide cut into it from x = 12 out, z from -4 to 10.
fn slotted(s: f64) -> Brep {
    let q = [(12.0, -4.0), (30.0, -4.0), (30.0, 4.0), (12.0, 4.0)].map(|p| Vec2::new(p.0, p.1));
    let slot = push((0..4).map(|i| line(q[i], q[(i + 1) % 4], i as u32)).collect(), -4.0, 12.0);
    difference(&push(vec![arc(Vec2::ZERO, R, s, s + TAU, 9)], -10.0, 10.0), &slot, T).unwrap()
}
/// A sector of a ring from radius `p` to `q`, from angle a to b, z0 to z1.
fn tile(p: f64, q: f64, a: f64, b: f64, z0: f64, z1: f64) -> Brep {
    push(vec![arc(Vec2::ZERO, q, a, b, 0), line(at(q, b), at(p, b), 1), arc(Vec2::ZERO, p, b, a, 2), line(at(p, a), at(q, a), 3)], z0, z1)
}
/// The part of a ring's sector that lies in the slot's outline: over the angle, in closed form along the radius.
fn in_slot(p: f64, q: f64, a: f64, b: f64) -> f64 {
    let n = 400_000;
    (0..n).map(|i| a + (b - a) * (i as f64 + 0.5) / n as f64).map(|t| {
        let (lo, hi) = (p.max(if t.cos() > 0.0 { 12.0 / t.cos() } else { 1e9 }), q.min(4.0 / t.sin().abs()));
        if hi > lo { (hi * hi - lo * lo) * 0.5 } else { 0.0 }
    }).sum::<f64>() * (b - a) / n as f64
}
fn near(got: f64, want: f64, of: f64, what: &str) {
    assert!((got - want).abs() <= of, "{what}: {got} against {want}, {:e}", got - want);
}

#[test]
fn a_strip_and_a_cut_wall() {
    let lip = (4.0 / R).asin();
    // Where the strip lies: clear of the slot, over one lip, over the whole of it, ending on a lip from either side, all but round, by the slot's end.
    let places = [("clear", 1.0, 2.0), ("over a lip", 0.0, 1.0), ("over the slot", -0.6, 0.7), ("up to a lip", lip, 1.3), ("from a lip inward", 0.0, lip), ("nearly round", 0.5, 6.2)];
    for s in [0.05, 2.0, 4.0] {
        let a = slotted(s);
        let all = volume(&a).unwrap();
        for (what, t0, t1) in places {
            for (z0, z1) in [(-10.0f64, 10.0f64), (-2.0, 6.0), (-8.0, -5.0)] {
                let shared = (z1.min(10.0) - z0.max(-4.0f64)).max(0.0);
                let what = format!("{what}, seam {s}, {z0} to {z1}");
                // Outside, its hollow side on the shaft: nothing shared. A strip that stands over the slot alone touches the shaft's lip along lines.
                let out = tile(R, 27.0, t0, t1, z0, z1);
                let skin = (t1 - t0) * 0.5 * (27.0 * 27.0 - R * R) * (z1 - z0);
                for (x, y) in [(&a, &out), (&out, &a)] {
                    match union(x, y, T) {
                        Ok(g) => {
                            validate(&g, T).unwrap();
                            near(volume(&g).unwrap(), all + skin, 1e-8, &format!("{what}, joined outside"));
                        }
                        // Laid in the slot's mouth from its lip on, it touches the shaft along that lip alone.
                        Err(e) => assert!(what.starts_with("from a lip inward") && z1 > -4.0, "{what}: {e:?} {}", e.words()),
                    }
                }
                near(volume(&difference(&a, &out, T).unwrap_or_else(|e| panic!("{what}: {e:?}"))).unwrap(), all, 1e-8, &format!("{what}, less what is outside it"));
                // Inside, its round side on the shaft's: all shared but what lies in the slot.
                let inner = tile(15.0, R, t0, t1, z0, z1);
                let whole = (t1 - t0) * 0.5 * (R * R - 225.0) * (z1 - z0);
                let core = whole - in_slot(15.0, R, t0, t1) * shared;
                for (x, y) in [(&a, &inner), (&inner, &a)] {
                    if core > 1e-6 {
                        let g = intersection(x, y, T).unwrap_or_else(|e| panic!("{what}, shared: {e:?} {}", e.words()));
                        near(volume(&g).unwrap(), core, 1e-6, &format!("{what}, shared"));
                    }
                    match union(x, y, T) {
                        Ok(g) => near(volume(&g).unwrap(), all + whole - core, 1e-6, &format!("{what}, joined inside")),
                        // So does one that stands in the slot up to its lip.
                        Err(e) => assert!(what.starts_with("from a lip inward") && z1 > -4.0, "{what}, joined inside: {e:?} {}", e.words()),
                    }
                }
                let g = difference(&a, &inner, T).unwrap_or_else(|e| panic!("{what}, cut: {e:?} {}", e.words()));
                validate(&g, T).unwrap();
                near(volume(&g).unwrap(), all - core, 1e-6, &format!("{what}, cut"));
            }
        }
    }
}

/// A strip over the slot that starts just where the slot ends has one edge in common with the shaft there and four faces on it: refused, both ways round.
#[test]
fn a_strip_that_hangs_by_an_edge() {
    let (a, b) = (slotted(2.0), tile(R, 27.0, 0.0, 1.0, -4.0, 6.0));
    for (x, y) in [(&a, &b), (&b, &a)] {
        assert!(union(x, y, T).unwrap_err().words().contains("the bodies would hang together along one edge only"));
    }
}

/// The corner at a web's root, a prism whose blend touches the eye where its strip ends.
fn root(big: f64, off: f64) -> (Brep, Brep, f64) {
    let q = [(0.0, -12.0), (100.0, -12.0), (100.0, 12.0), (0.0, 12.0)].map(|p| Vec2::new(p.0, p.1));
    let web = push((0..4).map(|i| line(q[i], q[(i + 1) % 4], i as u32)).collect(), -6.0, 6.0);
    let rod = union(&push(vec![arc(Vec2::ZERO, R, 0.3, 0.3 + TAU, 9)], -10.0, 10.0), &web, T).unwrap();
    let (r, o) = (6.0, Vec2::new(off, 0.0));
    let c = Vec2::new(off + ((big + r).powi(2) - (12.0f64 + r).powi(2)).sqrt(), 12.0 + r);
    let e = Vec2::new(off + (big * big - 144.0).sqrt(), 12.0);
    let t = (c - o) * (big / (big + r)) + o;
    let ang = |p: Vec2, o: Vec2| (p.y - o.y).atan2(p.x - o.x);
    let foot = Vec2::new(c.x, 12.0);
    let (a, b) = (ang(t, c) + TAU, 1.5 * PI);
    let edges = vec![line(e, foot, 1), arc(c, r, b, a, 2), arc(o, big, ang(t, o), ang(e, o), 0)];
    let prism = push(edges, -6.0, 6.0);
    // Its area: the triangle of the three middles and corners, less the two sectors.
    let u = |p: Vec2, q: Vec2| p.x * q.y - p.y * q.x;
    let poly = [e, foot, c, t].iter().zip([foot, c, t, e]).map(|(p, q)| u(*p, q)).sum::<f64>() * 0.5;
    let sector = 0.5 * r * r * (b - a).abs();
    let bow = { let w = (ang(t, o) - ang(e, o)).abs(); 0.5 * big * big * (w - w.sin()) };
    (rod, prism, (poly - sector - bow) * 12.0)
}

#[test]
fn a_round_that_flows_into_a_strip() {
    let (rod, prism, vol) = root(R, 0.0);
    for (x, y) in [(&rod, &prism), (&prism, &rod)] {
        let g = union(x, y, T).unwrap_or_else(|e| panic!("{e:?} {}", e.words()));
        validate(&g, T).unwrap();
        near(volume(&g).unwrap(), volume(&rod).unwrap() + vol, 1e-9, "the root");
    }
    // One round, to a thousandth of the tolerance: both sides of that, by the radius and by the middle.
    for (d, off, ok) in [(0.9e-9, 0.0, true), (0.0, 0.9e-9, true), (1.1e-9, 0.0, false), (0.0, 1.1e-9, false), (0.5e-6, 0.0, false), (-0.5e-6, 0.0, false), (0.0, 0.5e-6, false)] {
        let (rod, prism, _) = root(R + d, off);
        let got = union(&rod, &prism, T);
        assert_eq!(got.is_ok(), ok, "{d} {off}: {:?}", got.map(|b| volume(&b)));
    }
}

/// Two rounds that touch along a line with no strip there stay refused: two rods side by side, a rod laid along a slotted one, and one whose body goes on in a flat.
#[test]
fn a_bare_touch_is_still_refused() {
    let rod = |x: f64, y: f64, r: f64| push(vec![arc(Vec2::new(x, y), r, FRAC_PI_2, FRAC_PI_2 + TAU, 9)], -10.0, 10.0);
    let half = |a: f64| push(vec![arc(Vec2::new(R + 5.0, 0.0), 5.0, a, a + PI, 1), line(Vec2::new(R + 5.0, 0.0) - at(5.0, a), Vec2::new(R + 5.0, 0.0) + at(5.0, a), 2)], -10.0, 10.0);
    for (what, a, b) in [
        ("two rods", rod(0.0, 0.0, R), rod(R + 5.0, 0.0, 5.0)),
        ("a rod on the slotted shaft", slotted(2.0), rod(0.0, R + 5.0, 5.0)),
        ("a rod in a bore", tile(R, 27.0, 0.0, 6.0, -10.0, 10.0), rod(0.0, R - 5.0, 5.0)),
        ("half a rod that ends on the line", rod(0.0, 0.0, R), half(0.0)),
        ("half a rod that ends on it the other way", rod(0.0, 0.0, R), half(PI)),
    ] {
        for (x, y) in [(&a, &b), (&b, &a)] {
            let got = union(x, y, T);
            println!("{what}: {:?}", got.as_ref().map(|b| volume(b)).map_err(|e| e.words()));
            assert!(got.is_err(), "{what}");
        }
    }
}

/// STRIP-IN-STRIP (LEDGER SR1940): two plain strips of one round, neither all the way round and neither cut: one whole within the other, ending on its edge or not; or clear
/// of it, where the wall is in two parts at its seam. One that hangs over the other's edge, or runs past its end, or meets it in a line, is refused as before.
#[test]
fn two_plain_strips() {
    const PART: &str = "partial overlap of coincident cylinder faces";
    // A shaft with a slot right through, so that its wall is plain strips: from the lip round to the other, in two where the seam parts it.
    let lip = (4.0 / R).asin();
    let q = [(12.0, -4.0), (30.0, -4.0), (30.0, 4.0), (12.0, 4.0)].map(|p| Vec2::new(p.0, p.1));
    let slot = push((0..4).map(|i| line(q[i], q[(i + 1) % 4], i as u32)).collect(), -12.0, 12.0);
    for s in [0.05, 2.0, 4.0] {
        let a = difference(&push(vec![arc(Vec2::ZERO, R, s, s + TAU, 9)], -10.0, 10.0), &slot, T).unwrap();
        let all = volume(&a).unwrap();
        // The seam at 2 or at 4 radians ends a strip of the wall there.
        for (what, t0, t1) in [("within", 0.5, 1.5), ("from the lip on", lip, 1.0), ("on to the other lip", 5.0, TAU - lip), ("past the seam", 4.5, 5.5)] {
            for (z0, z1) in [(-10.0, 10.0), (-3.0, 5.0), (-10.0, 0.0)] {
                let what = format!("{what}, seam {s}, {z0} to {z1}");
                let (out, inner) = (tile(R, 27.0, t0, t1, z0, z1), tile(15.0, R, t0, t1, z0, z1));
                let w = (t1 - t0) * 0.5 * (z1 - z0);
                let core = w * (R * R - 225.0) - in_slot(15.0, R, t0, t1) * (z1 - z0);
                for (x, y) in [(&a, &out), (&out, &a)] {
                    near(volume(&union(x, y, T).unwrap_or_else(|e| panic!("{what}: {e:?}"))).unwrap(), all + w * (27.0 * 27.0 - R * R), 1e-8, &what);
                }
                for (x, y) in [(&a, &inner), (&inner, &a)] {
                    near(volume(&intersection(x, y, T).unwrap_or_else(|e| panic!("{what}, shared: {e:?}"))).unwrap(), core, 1e-6, &what);
                }
                let g = difference(&a, &inner, T).unwrap_or_else(|e| panic!("{what}, cut: {e:?}"));
                validate(&g, T).unwrap();
                near(volume(&g).unwrap(), all - core, 1e-6, &what);
            }
        }
    }
    // A quarter of a shaft, its wall from 0 to 1.5: a tile over its edge, one past its end, one that only meets it.
    let pie = push(vec![arc(Vec2::ZERO, R, 0.0, 1.5, 0), line(at(R, 1.5), Vec2::ZERO, 1), line(Vec2::ZERO, at(R, 0.0), 2)], -10.0, 10.0);
    for (what, t0, t1, z0, z1, ok) in [("over its edge", 1.0, 2.0, -5.0, 5.0, false), ("past its end", 0.5, 1.0, -5.0, 15.0, false), ("in a line", 1.5, 2.0, -5.0, 5.0, false), ("over all of it", -0.5, 2.0, -12.0, 12.0, true), ("within", 0.2, 1.5, -5.0, 10.0, true)] {
        for flip in [false, true] {
            let t = tile(R, 27.0, t0, t1, z0, z1);
            let got = if flip { union(&t, &pie, T) } else { union(&pie, &t, T) };
            match got {
                Ok(g) => {
                    assert!(ok, "{what}");
                    near(volume(&g).unwrap(), volume(&pie).unwrap() + volume(&t).unwrap(), 1e-9, what);
                }
                Err(e) => assert!(!ok && matches!(e, Refusal::Contact { what, .. } if what == PART), "{what}: {e:?}"),
            }
        }
    }
    // One round, to a thousandth of the tolerance.
    for (d, ok) in [(0.9e-9, true), (-0.9e-9, true), (1.1e-9, false), (-1.1e-9, false), (0.5e-6, false)] {
        assert_eq!(union(&pie, &tile(R + d, 27.0, 0.5, 1.0, -5.0, 5.0), T).is_ok(), ok, "{d}");
    }
}
