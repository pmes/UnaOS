// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CONE (LEDGER SR1627): a flat's cut across a cone, out and back: each conic by its own STEP entity over the plane and the cone,
//! on narrowing and widening cones. An upright flat's edges and volume are the same to the bit; a slanted flat's own axes are settled
//! again by the reader in their last place (as every slanted wall's are, tests/model.rs), and the volume with them: within 1e-15 of
//! itself. And what a file can say wrongly.

use brep_core::{Brep, Curve, Frame, Tol, Vec2, Vec3, difference, extrude, revolve, validate, volume};
use brep_core::sketch_core::{Edge, EntityId, Loop, Profile};
use std::f64::consts::TAU;
use step_core::{Header, Refusal, write};

/// The reader in a desktop's room.
fn read(text: &str, tol: brep_core::Tol) -> Result<Vec<brep_core::Brep>, step_core::Refusal> {
    step_core::read(text, tol, &step_core::Budget::for_host())
}

const T: Tol = Tol::DEFAULT;
const H: Header = Header { name: "cone", timestamp: "2026-12-22T00:00:00", author: "Vug", organization: "UnaOS", originating_system: "step_core tests", description: "vugcone" };

fn poly(q: &[(f64, f64)]) -> Profile {
    let n = q.len();
    let area = (0..n).map(|i| (q[i].0 * q[(i + 1) % n].1 - q[(i + 1) % n].0 * q[i].1) / 2.0).sum();
    let edges = (0..n).map(|i| Edge::Line { from: Vec2::new(q[i].0, q[i].1), to: Vec2::new(q[(i + 1) % n].0, q[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The frustum of radii r1, r2 over 0..h about z, its seam a little off the cuts.
fn cone(r1: f64, r2: f64, h: f64) -> Brep {
    let e = Vec3::new(0.6, 0.8, 0.0);
    revolve(&poly(&[(0.0, 0.0), (r1, 0.0), (r2, h), (0.0, h)]), &Frame::new(Vec3::ZERO, e.cross(Vec3::Z), e).unwrap(), Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

fn cut(b: &Brep, q: &[(f64, f64)]) -> Brep {
    let turn: f64 = (0..q.len()).map(|i| q[i].0 * q[(i + 1) % q.len()].1 - q[(i + 1) % q.len()].0 * q[i].1).sum();
    let q: Vec<(f64, f64)> = if turn > 0.0 { q.to_vec() } else { q.iter().rev().copied().collect() };
    difference(b, &extrude(&poly(&q), &Frame::new(-Vec3::Y * 14.0, -Vec3::Y, Vec3::X).unwrap(), Vec3::Y, 28.0, T).unwrap(), T).unwrap()
}

#[test]
fn each_conic_comes_back() {
    // The frustum 10 to 5 over 10 has its rulings at slope 2: z = 2 (x - 4) lies along the far one.
    let along = |s: f64, x: f64| [(x - 20.0, -20.0 * s), (x + 20.0, 20.0 * s), (x + 20.0, -20.0 * s)];
    let cases: [(&str, &str, Brep); 6] = [
        ("hyperbola", "HYPERBOLA(", cut(&cone(10.0, 5.0, 10.0), &[(6.0, -1.0), (14.0, -1.0), (14.0, 11.0), (6.0, 11.0)])),
        ("hyperbola, widening", "HYPERBOLA(", cut(&cone(5.0, 10.0, 10.0), &[(6.0, -1.0), (14.0, -1.0), (14.0, 11.0), (6.0, 11.0)])),
        ("ellipse", "ELLIPSE(", cut(&cone(10.0, 5.0, 10.0), &[(-14.0, 3.0), (14.0, 6.5), (14.0, 14.0), (-14.0, 14.0)])),
        ("ellipse, part way", "ELLIPSE(", cut(&cone(10.0, 5.0, 10.0), &[(0.0, 11.0), (14.0, 4.0), (14.0, 11.0)])),
        ("parabola", "PARABOLA(", cut(&cone(10.0, 5.0, 10.0), &along(2.0, 4.0))),
        ("parabola, widening", "PARABOLA(", cut(&cone(5.0, 10.0, 10.0), &[(-1.0, 20.0), (29.0, -40.0), (29.0, 20.0)])),
    ];
    for (what, entity, b) in cases {
        let text = write(core::slice::from_ref(&b), &H, T).unwrap();
        println!("{what}: {}", text.lines().find(|l| l.contains("INTERSECTION_CURVE")).unwrap());
        assert!(text.contains(entity) && text.contains("INTERSECTION_CURVE('section of a plane and a cone; the curve is within "), "{what}");
        let back = read(&text, T).unwrap_or_else(|e| panic!("{what}: {e:?}")).remove(0);
        validate(&back, T).unwrap();
        let conics = |b: &Brep| b.edges.iter().filter(|e| matches!(e.curve, Curve::Conic(_))).map(|e| format!("{:?} {} {}", e.curve, e.t0, e.t1).replace("-0.0", "0.0")).collect::<Vec<_>>();
        assert!(!conics(&b).is_empty(), "{what}");
        let (v, w) = (volume(&b).unwrap(), volume(&back).unwrap());
        println!("{what}: {v} back {w}, apart by {:e} of it", (v / w - 1.0).abs());
        if entity == "HYPERBOLA(" {
            assert_eq!(conics(&b), conics(&back), "{what}");
            assert_eq!(v.to_bits(), w.to_bits(), "{what}: {v} back {w}");
        }
        assert!((v / w - 1.0).abs() <= 1e-15, "{what}: {v} back {w}");
        for (x, y) in b.edges.iter().zip(&back.edges) {
            if let (Curve::Conic(c), Curve::Conic(d)) = (&x.curve, &y.curve) {
                let far = |t: f64| c.point(x.t0 + (x.t1 - x.t0) * t).dist(d.point(y.t0 + (y.t1 - y.t0) * t));
                assert!([0.0, 0.3, 0.7, 1.0].into_iter().all(|t| far(t) <= 1e-13), "{what}: the edge is where it was");
            }
        }
    }
}

/// All but a parabola: the conic's centre is so far off that rounding would leave it off the edge; the spline takes over, its distance
/// said, and the edge still comes back as the surfaces' own section.
#[test]
fn a_flat_a_hair_off_a_ruling_is_followed_by_whatever_follows_it() {
    for p in [3, 6, 8] {
        for s in [1.0, -1.0] {
            let m = 2.0 * (1.0 + s * 10f64.powi(-p));
            let b = cut(&cone(10.0, 5.0, 10.0), &[(-16.0, -20.0 * m), (24.0, 20.0 * m), (24.0, -20.0 * m)]);
            let text = write(core::slice::from_ref(&b), &H, T).unwrap();
            let line = text.lines().find(|l| l.contains("within")).unwrap();
            println!("{p} {s}: {}", line);
            let off: f64 = line.split("within ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
            assert!(off <= 1e-7);
            let back = read(&text, T).unwrap().remove(0);
            assert!((volume(&b).unwrap() / volume(&back).unwrap() - 1.0).abs() <= 1e-15);
        }
    }
}

#[test]
fn a_file_whose_curve_is_not_the_section_is_refused_by_name() {
    let b = cut(&cone(10.0, 5.0, 10.0), &[(6.0, -1.0), (14.0, -1.0), (14.0, 11.0), (6.0, 11.0)]);
    let text = write(core::slice::from_ref(&b), &H, T).unwrap();
    let says = |t: &str| match read(t, T) {
        Err(Refusal::Unsupported { entity, .. }) => entity,
        other => panic!("{other:?}"),
    };
    // The hyperbola's half-axis a tenth of a millimetre out.
    let line = text.lines().find(|l| l.contains("HYPERBOLA(")).unwrap();
    let last = line.rsplit(',').next().unwrap();
    let b2: f64 = last.trim_end_matches(");").parse().unwrap();
    let wrong = line.replace(&format!(",{last}"), &format!(",{});", b2 + 0.1));
    let s = says(&text.replace(line, &wrong));
    assert!(s.starts_with("INTERSECTION_CURVE whose curve is ") && s.ends_with("mm off its plane and cone's section"), "{s}");
    // One surface alone.
    let ic = text.lines().find(|l| l.contains("INTERSECTION_CURVE")).unwrap();
    let (head, tail) = ic.rsplit_once(",(").unwrap();
    let one = format!("{head},({}{}", tail.split(',').next().unwrap(), &tail[tail.find(')').unwrap()..]);
    assert_eq!(says(&text.replace(ic, &one)), "INTERSECTION_CURVE with 1 associated geometries");
    // A bare HYPERBOLA, its surfaces nowhere: named, not guessed.
    let hyp = line.split('=').next().unwrap().trim();
    let e = text.lines().find(|l| l.contains("EDGE_CURVE") && l.contains(ic.split('=').next().unwrap().trim())).unwrap();
    let bare = e.replace(ic.split('=').next().unwrap().trim(), hyp);
    assert_eq!(says(&text.replace(e, &bare)), "HYPERBOLA");
}
