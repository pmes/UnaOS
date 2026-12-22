// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-BAND-FLANGE (LEDGER SR1655): round bodies slid onto, over, into and against the leg of a mitred pipe, whose walls end on a slanted
//! flat. Closed form: a tube cut by a flat across its axis at height h holds pi (R^2 - r^2) h whatever the slant.

use brep_core::{Arc2, Brep, Curve, Frame, Refusal, Surface, Tol, Vec2, Vec3, difference, extrude, intersection, tessellate, union, validate, volume};
use sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::{PI, TAU};

const T: Tol = Tol::DEFAULT;
const R: f64 = 17.0;
const B: f64 = 14.0;
const H: f64 = 60.0;

fn circle(r: f64, src: u32) -> Loop {
    Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: TAU }, src: EntityId(src) }], area: PI * r * r }
}

/// A ring (or a rod, `ri` 0) about the z axis from z0 to z1, its seam at angle `seam`, drawn from its top down when `down`.
fn round(ri: f64, ro: f64, z0: f64, z1: f64, seam: f64, down: bool) -> Brep {
    let mut hole = circle(ri, 1);
    hole.edges = vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: ri, start: 0.0, sweep: -TAU }, src: EntityId(1) }];
    hole.area = -hole.area;
    let p = Profile { outer: circle(ro, 0), holes: if ri > 0.0 { vec![hole] } else { vec![] } };
    let x = Vec3::new(seam.cos(), seam.sin(), 0.0);
    let (z, dir) = if down { (z1, -Vec3::Z) } else { (z0, Vec3::Z) };
    extrude(&p, &Frame::new(Vec3::Z * z, dir, x).unwrap(), dir, z1 - z0, T).unwrap()
}

/// Everything above the flat through (0, 0, H), leaning by `a`.
fn above(a: f64) -> Brep {
    let q = [(-90.0, -90.0), (90.0, -90.0), (90.0, 90.0), (-90.0, 90.0)].map(|(x, y)| Vec2::new(x, y));
    let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
    let f = Frame::new(Vec3::Z * H, Vec3::new(a.sin(), 0.0, a.cos()), Vec3::Y).unwrap();
    extrude(&Profile { outer: Loop { edges, area: 32400.0 }, holes: vec![] }, &f, f.z, 120.0, T).unwrap()
}

/// The leg: a tube from z 0, mitred at H.
fn leg(a: f64) -> Brep {
    difference(&round(B, R, 0.0, 100.0, 0.0, false), &above(a), T).unwrap()
}

fn area(ri: f64, ro: f64) -> f64 {
    PI * (ro * ro - ri * ri)
}

fn check(what: &str, b: &Brep, want: f64) {
    validate(b, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let got = volume(b).unwrap();
    assert!(((got - want) / want).abs() <= 1e-12, "{what}: {got} vs {want}");
    for chord in [0.3, 0.1, 0.03] {
        let m = tessellate(b, chord, T).unwrap().mesh;
        assert_eq!(m.boundary_loops().unwrap().len(), 0, "{what}: watertight at {chord}");
        assert!((m.volume(T).unwrap() - want).abs() <= brep_core::area(b).unwrap() * chord, "{what}: the mesh is the body at {chord}");
    }
}

/// The circles about the axis: (height, radius).
fn rims(b: &Brep) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = b.edges.iter().filter_map(|e| if let Curve::Circle { f, r } = &e.curve { (f.z.cross(Vec3::Z).mag() < 1e-9).then_some(((f.o.z * 1e6).round() / 1e6, *r)) } else { None }).collect();
    v.sort_by(|x, y| x.partial_cmp(y).unwrap());
    v
}

/// Each round wall's box: (radius, lowest, highest), to a millionth.
fn boxes(b: &Brep) -> Vec<(f64, f64, f64)> {
    let r6 = |v: f64| (v * 1e6).round() / 1e6 + 0.0;
    let mut v: Vec<(f64, f64, f64)> = b.faces.iter().filter_map(|f| if let (Surface::Cylinder { r, .. }, Some(uv)) = (f.surface, f.uv) {
        let z = [uv.v0, uv.v1].map(|v| r6(f.surface.point(0.0, v).z));
        Some((r, z[0].min(z[1]), z[0].max(z[1])))
    } else { None }).collect();
    v.sort_by(|x, y| x.partial_cmp(y).unwrap());
    v
}

#[test]
fn a_ring_on_a_mitred_leg_is_the_ring_drawn_before_the_mitre() {
    // (what, bore, outside, from, to, metal added)
    let cases = [
        ("a flange on the bore's size", B, 32.0, 0.0, 8.0, area(R, 32.0) * 8.0),
        ("a sleeve part way up the bore's size", B, 32.0, 12.0, 20.0, area(R, 32.0) * 8.0),
        ("a flange slipped over", R, 32.0, 0.0, 8.0, area(R, 32.0) * 8.0),
        ("a collar part way up", R, 32.0, 12.0, 20.0, area(R, 32.0) * 8.0),
        ("a flange reaching below the end", R, 32.0, -3.0, 8.0, area(R, 32.0) * 11.0),
        ("a tube end to end", B, R, -20.0, 0.0, area(B, R) * 20.0),
        ("a plug in the bore", 0.0, B, 0.0, 8.0, area(0.0, B) * 8.0),
        ("a wall inside the bore", 0.0, B, 20.0, 23.0, area(0.0, B) * 3.0),
    ];
    for a in [22.5f64.to_radians(), PI / 4.0] {
        let l = leg(a);
        for (what, ri, ro, z0, z1, more) in cases {
            for (seam, down) in [(0.0, false), (0.7, false), (2.0, true)] {
                let g = round(ri, ro, z0, z1, seam, down);
                let want = area(B, R) * H + more;
                let first = difference(&union(&round(B, R, 0.0, 100.0, 0.0, false), &g, T).unwrap(), &above(a), T).unwrap();
                for (b, order) in [(union(&l, &g, T), "leg first"), (union(&g, &l, T), "ring first")] {
                    let what = format!("{what}, slant {a:.3}, seam {seam}, {order}");
                    let b = b.unwrap_or_else(|e| panic!("{what}: {e:?}"));
                    check(&what, &b, want);
                    if z0 >= 0.0 && z1 > 0.0 {
                        assert_eq!((rims(&b), b.faces.len(), b.edges.len(), b.vertices.len()), (rims(&first), first.faces.len(), first.edges.len(), first.vertices.len()), "{what}: no ring of the road's own is left");
                        assert_eq!(boxes(&b), boxes(&first), "{what}: each wall's box");
                    }
                }
            }
        }
    }
}

#[test]
fn the_same_stretch_cut_away_or_kept() {
    let l = leg(PI / 4.0);
    for (seam, down) in [(0.0, false), (0.7, true)] {
        // Shortened by its own section, a groove's worth taken out of the middle, and only a slice of it kept.
        check("shortened", &difference(&l, &round(B, R, 0.0, 8.0, seam, down), T).unwrap(), area(B, R) * (H - 8.0));
        let two = difference(&l, &round(B, R, 20.0, 25.0, seam, down), T).unwrap();
        check("parted", &two, area(B, R) * (H - 5.0));
        assert_eq!(two.solids.len(), 2);
        check("a slice", &intersection(&l, &round(B, R, 4.0, 9.0, seam, down), T).unwrap(), area(B, R) * 5.0);
        check("a slice, the other way", &intersection(&round(B, R, 4.0, 9.0, seam, down), &l, T).unwrap(), area(B, R) * 5.0);
    }
}

/// A leg with a hole through one side: rings go on the whole stretches below and above it, never over it.
#[test]
fn a_leg_with_a_side_hole() {
    let q = Profile { outer: circle(3.0, 7), holes: vec![] };
    let drill = |z: f64| extrude(&q, &Frame::new(Vec3::Z * z, Vec3::Y, Vec3::X).unwrap(), Vec3::Y, 30.0, T).unwrap();
    let plain = round(B, R, 0.0, 60.0, 0.0, false);
    for (what, l) in [("square end", &plain), ("mitred", &leg(PI / 4.0))] {
        let l = difference(l, &drill(22.0), T).unwrap();
        let v = volume(&l).unwrap();
        for seam in [0.0, 0.7] {
            check(&format!("{what}, below"), &union(&l, &round(R, 32.0, 0.0, 8.0, seam, false), T).unwrap(), v + area(R, 32.0) * 8.0);
            let over = union(&l, &round(R, 32.0, 15.0, 29.0, seam, false), T);
            assert!(matches!(over, Err(Refusal::Contact { what, .. }) if what.starts_with("coincident cut cylinder faces")), "{what}, over the hole: {over:?}");
        }
        if what == "square end" {
            // Above the hole the wall runs whole to its other rim, so a flange goes on there too, and one at each end.
            let top = union(&l, &round(R, 32.0, 52.0, 60.0, 0.7, true), T).unwrap();
            check("square end, above", &top, v + area(R, 32.0) * 8.0);
            check("square end, both", &union(&top, &round(R, 32.0, 0.0, 8.0, 0.7, true), T).unwrap(), v + area(R, 32.0) * 16.0);
        }
    }
    // Past the whole stretch: a ring that reaches the mitre is refused as before.
    let far = union(&leg(PI / 4.0), &round(R, 32.0, 30.0, 50.0, 0.0, false), T);
    assert!(matches!(far, Err(Refusal::Contact { what, .. }) if what.starts_with("coincident cut cylinder faces")), "{far:?}");
}
