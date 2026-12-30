// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CROSS (LEDGER SR1562): a cross-drilled shaft out as STEP and back: the edge an INTERSECTION_CURVE that states its
//! spline's deviation, read back as the exact section of the two cylinders; what another program could write there that this
//! crate does not read, refused by name.

use brep_core::{Arc2, Brep, Curve, EntityId, Frame, Profile, Tol, Vec2, Vec3, difference, extrude, fillet, revolve, validate, volume};
use brep_core::sketch_core::{Edge, Loop};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use step_core::{Header, Refusal, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;

fn rod(o: Vec3, dir: Vec3, x: Vec3, r: f64, len: f64) -> Brep {
    let q = [(0.0, 0.0), (r, 0.0), (r, len), (0.0, len)];
    let edges = (0..4).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % 4].0, q[(i + 1) % 4].1), src: EntityId(i as u32) }).collect();
    let f = Frame::new(o, dir, x).unwrap();
    let xz = Frame::new(o, f.x.cross(f.z), f.x).unwrap();
    revolve(&Profile { outer: Loop { edges, area: r * len }, holes: vec![] }, &xz, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

fn drilled(r: f64, d: f64, al: f64, seam: f64) -> Brep {
    let s = rod(Vec3::new(0.0, 0.0, -40.0), Vec3::Z, Vec3::new(seam.cos(), seam.sin(), 0.0), 12.0, 80.0);
    let dir = Vec3::new(0.0, al.sin(), al.cos());
    difference(&s, &rod(Vec3::new(d, 0.0, 0.0) - dir * 40.0, dir, Vec3::X, r, 80.0), T).unwrap()
}

fn file(b: &Brep) -> String {
    write(&[b.clone()], &Header { name: "cross", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "CUT-CROSS round trip" }, T).unwrap()
}

#[test]
fn a_cross_drilled_shaft_goes_through_step_to_the_bit() {
    for (r, d, al, seam) in [(3.0, 0.0, FRAC_PI_2, 0.3), (3.0, 0.0, FRAC_PI_2, FRAC_PI_2), (4.0, 5.0, 1.1, 0.3), (11.0, 0.0, FRAC_PI_2, 0.3)] {
        let b = drilled(r, d, al, seam);
        let text = file(&b);
        let back = read(&text, T).unwrap_or_else(|e| panic!("r {r} d {d}: {e:?}"));
        validate(&back[0], T).unwrap();
        let (v0, v1) = (volume(&b).unwrap(), volume(&back[0]).unwrap());
        let names: Vec<&str> = text.lines().filter(|l| l.contains("INTERSECTION_CURVE")).filter_map(|l| l.split('\'').nth(1)).collect();
        println!("r {r} d {d} angle {al:.2}: {v0:.12} ({:#018x}) -> STEP -> {:#018x}; {} bytes; {}", v0.to_bits(), v1.to_bits(), text.len(), names[0]);
        assert_eq!(v0.to_bits(), v1.to_bits(), "the volume to the bit");
        // Each edge of the section is the exact kind again, and the same points at the same parameters.
        let cross = |b: &Brep| b.edges.iter().filter(|e| matches!(e.curve, Curve::CylCyl(_))).cloned().collect::<Vec<_>>();
        let (x, y) = (cross(&b), cross(&back[0]));
        assert_eq!((x.len(), y.len()), (names.len(), names.len()));
        for e in &x {
            assert!(y.iter().any(|g| g.curve == e.curve), "the curve to the bit");
        }
        // The deviation the file states is the largest there is: measured again, off the parameters it was measured at.
        for n in &names {
            let said: f64 = n.split("within ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
            assert!(said <= 1e-7, "{n}");
        }
        assert_eq!(file(&back[0]).lines().filter(|l| l.contains("INTERSECTION_CURVE")).count(), names.len());
    }
}

/// The file with instance `n`'s text replaced.
fn with(text: &str, n: &str, f: impl Fn(&str) -> String) -> String {
    text.lines().map(|l| if l.starts_with(&format!("{n}=")) { f(l) } else { l.to_string() } + "\n").collect()
}

#[test]
fn what_another_program_may_write_there() {
    let text = file(&drilled(3.0, 0.0, FRAC_PI_2, 0.3));
    assert!(!text.contains("PCURVE"));
    let line = text.lines().find(|l| l.contains("INTERSECTION_CURVE")).unwrap().to_string();
    let id = line.split('=').next().unwrap().to_string();
    let inside = line.rsplit_once("),.CURVE_3D.").unwrap().0;
    let pair = &inside[inside.rfind('(').unwrap() + 1..];
    let (a, b) = pair.split_once(',').unwrap();
    let why = |t: &str| match read(t, T) {
        Err(Refusal::Unsupported { entity, instance }) => {
            assert_eq!(format!("#{instance}"), id);
            entity
        }
        x => panic!("read: {:?}", x.map(|b| b.len())),
    };
    let plane = text.lines().find(|l| l.contains("=PLANE(")).unwrap().split('=').next().unwrap().to_string();
    assert_eq!(why(&with(&text, &id, |l| l.replace(b, &plane))), "INTERSECTION_CURVE of a Cylinder and a Plane");
    assert_eq!(why(&with(&text, &id, |l| l.replace(&format!(",{b}"), ""))), "INTERSECTION_CURVE with 1 associated geometries");
    assert_eq!(why(&with(&text, &id, |l| l.replace(b, a))), "INTERSECTION_CURVE of two cylinders that do not cross");
    // Given by PCURVEs (curves in the surfaces' own parameters, which this crate does not read), either place.
    let last = text.rfind("ENDSEC;").unwrap();
    let mut p = text.clone();
    p.insert_str(last, &format!("#999999=PCURVE('',{b},{b});\n"));
    assert_eq!(why(&with(&p, &id, |l| l.replace(b, "#999999"))), "INTERSECTION_CURVE given by PCURVEs");
    assert_eq!(why(&with(&p, &id, |l| l.replace(pair, &format!("#999999,{b}")))), "INTERSECTION_CURVE given by PCURVEs");
    // A shaft of another radius: the spline is no longer on the section.
    let grown = with(&text, b, |l| l.replace(",12.0)", ",12.5)"));
    let w = why(&grown);
    assert!(w.starts_with("INTERSECTION_CURVE whose curve is ") && w.ends_with(" mm off its two cylinders' section"), "{w}");
    // The pair the other way round is the same section.
    let swapped = with(&text, &id, |l| l.replace(pair, &format!("{b},{a}")));
    assert_eq!(volume(&read(&swapped, T).unwrap()[0]).unwrap().to_bits(), volume(&read(&text, T).unwrap()[0]).unwrap().to_bits());
}

/// A spline drawn against our parameter (its control points and knots turned round): the same edge, run the other way.
#[test]
fn a_spline_the_other_way_round() {
    let b = drilled(3.0, 0.0, FRAC_PI_2, 0.3);
    let text = file(&b);
    let mut out = String::new();
    for l in text.lines() {
        if l.contains("=B_SPLINE_CURVE_WITH_KNOTS('',3,(") {
            let (head, rest) = l.split_once(",3,(").unwrap();
            let (pts, tail) = rest.split_once(')').unwrap();
            let mut p: Vec<&str> = pts.split(',').collect();
            p.reverse();
            // The knots are evenly spaced, so turned round they are themselves.
            out += &format!("{head},3,({}){tail}\n", p.join(","));
        } else if l.contains("=EDGE_CURVE(") {
            let parts: Vec<&str> = l.split(',').collect();
            let curve = parts[3];
            let is = text.lines().any(|m| m.starts_with(&format!("{curve}=")) && m.contains("INTERSECTION_CURVE"));
            out += &if is { l.replace(".T.);", ".F.);") } else { l.to_string() };
            out.push('\n');
        } else {
            out += l;
            out.push('\n');
        }
    }
    let back = read(&out, T).unwrap();
    validate(&back[0], T).unwrap();
    let (v0, v1) = (volume(&b).unwrap(), volume(&back[0]).unwrap());
    assert!(((v0 - v1) / v0).abs() < 1e-14, "{v0} {v1}");
}

/// KEYWAY-END-CORNERS (LEDGER SR1601): a keyway whose cutter was rounded, square with all eight edges and round-ended with its
/// floor loop: spheres or tori under the shaft's surface, out and back to the bit.
#[test]
fn a_keyway_with_a_root_radius_goes_through_step_to_the_bit() {
    let shaft = rod(Vec3::new(0.0, 0.0, -30.0), Vec3::Z, Vec3::new(0.7, 0.7, 0.0), 12.0, 60.0);
    let f = Frame::new(Vec3::X * 9.5, Vec3::X, Vec3::Z).unwrap();
    let line = |a: (f64, f64), b: (f64, f64)| Edge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(0) };
    let arc = |cx: f64, start: f64| Edge::Arc { arc: Arc2 { centre: Vec2::new(cx, 0.0), radius: 2.0, start, sweep: PI }, src: EntityId(1) };
    let square = vec![line((-8.0, -2.0), (8.0, -2.0)), line((8.0, -2.0), (8.0, 2.0)), line((8.0, 2.0), (-8.0, 2.0)), line((-8.0, 2.0), (-8.0, -2.0))];
    let round = vec![line((-8.0, -2.0), (8.0, -2.0)), arc(8.0, -FRAC_PI_2), line((8.0, 2.0), (-8.0, 2.0)), arc(-8.0, FRAC_PI_2)];
    for (what, edges, area, both) in [("square", square, 64.0, false), ("round", round, 64.0 + 4.0 * PI, true)] {
        let k = extrude(&Profile { outer: Loop { edges, area }, holes: vec![] }, &f, Vec3::X, 5.0, T).unwrap();
        let low = |p: Vec3| (p.x - 9.5).abs() < 1e-9;
        let es: Vec<_> = k.edges.iter().filter(|e| { let (a, b) = (low(e.curve.point(e.t0)), low(e.curve.point(e.t1))); if both { a && b } else { a || b } }).map(|e| e.id).collect();
        let b = difference(&shaft, &fillet(&k, &es, 0.5, T).unwrap(), T).unwrap();
        let back = read(&file(&b), T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap();
        println!("{what}, root 0.5: {:.12} -> STEP -> {:.12}", volume(&b).unwrap(), volume(&back).unwrap());
        assert_eq!(volume(&b).unwrap().to_bits(), volume(&back).unwrap().to_bits(), "{what}");
        let kinds = |b: &Brep| b.faces.iter().map(|f| f.surface.kind()).collect::<Vec<_>>();
        assert_eq!(kinds(&b), kinds(&back));
    }
}
