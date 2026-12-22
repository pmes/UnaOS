//! FILLET-CHAIN (LEDGER SR1524): a fillet along a tangent chain of line and arc edges, against closed forms. The
//! rounded rectangle 40 x 20 with corner radius R 5 (four lines, four quarter arcs) is the chain; r 2.
//!
//! Closed form, every case: the fillet's cross-section is the spandrel A = r^2 (1 - pi/4) whose centroid lies d = r (10
//! - 3 pi) / (3 (4 - pi)) from the corner along each leg; along a line it sweeps A x the line's length, around a quarter
//! arc (Pappus) A x (pi/2) x its centroid's distance from the arc's axis: R - d when the face lies inside the arc's
//! circle, R + d when outside. So the change is A (sum L + 2 pi (R -+ d)).
//! * THE POCKET FLOOR (a block 60 x 40 x 20 less the rounded pocket 10 deep): concave, material added, R - d.
//! * THE BASE OF A ROUNDED BLOCK (the rounded rectangle 40 x 30 extruded 10): convex, material removed, R - d.
//! * THE BASE OF A ROUNDED BOSS on a plate (60 x 40 x 10 and the rounded rectangle on top to 20): concave, the face
//!   (the plate's top) outside the arcs, R + d, the chain its inner loop.
//! Each result validates, tessellates to a closed manifold of the input's Euler characteristic, and its volume is
//! brep_core's closed-form mass to 1e-9 against the formula. Refusals: r at R (`RadiusTooLarge` with R), a chamfer's d1 at
//! R, and part of a chain (the edge road's refusal, unchanged).
//! FILLET-CHAIN-CHAMFER (LEDGER SR1561): a chamfer d1 into the face, d2 up the walls removes or adds the triangle d1 d2 / 2,
//! its centroid d1 / 3 into the face: A (sum L + 2 pi (R -+ d1 / 3)) by Pappus, the same three bodies.

mod common;
use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use brep_core::{Arc2, Brep, EntityId, Frame, Id, Profile, Refusal, Tol, Vec2, Vec3};
use common::manifold_chi;
use std::f64::consts::{FRAC_PI_2, PI};

const T: Tol = Tol::DEFAULT;
const R: f64 = 5.0;
const RF: f64 = 2.0;

/// The rounded rectangle (x0, y0)-(x1, y1), corner radius `r`, counter-clockwise: line, arc, line, arc ...
fn rounded(x0: f64, y0: f64, x1: f64, y1: f64, r: f64) -> PLoop {
    let c = [(x1 - r, y0 + r), (x1 - r, y1 - r), (x0 + r, y1 - r), (x0 + r, y0 + r)];
    let s = [(x0 + r, y0), (x1, y0 + r), (x1 - r, y1), (x0, y1 - r)];
    let e = [(x1 - r, y0), (x1, y1 - r), (x0 + r, y1), (x0, y0 + r)];
    let mut edges = Vec::new();
    for k in 0..4 {
        edges.push(PEdge::Line { from: Vec2::new(s[k].0, s[k].1), to: Vec2::new(e[k].0, e[k].1), src: EntityId(2 * k as u32) });
        let start = -FRAC_PI_2 + FRAC_PI_2 * k as f64;
        edges.push(PEdge::Arc { arc: Arc2 { centre: Vec2::new(c[k].0, c[k].1), radius: r, start, sweep: FRAC_PI_2 }, src: EntityId(2 * k as u32 + 1) });
    }
    PLoop { edges, area: (x1 - x0) * (y1 - y0) - (4.0 - PI) * r * r }
}

fn prism(l: PLoop, z0: f64, z1: f64) -> Brep {
    let f = Frame::new(Vec3::new(0.0, 0.0, z0), Vec3::Z, Vec3::X).unwrap();
    brep_core::extrude(&Profile { outer: l, holes: vec![] }, &f, Vec3::Z, z1 - z0, T).unwrap()
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> PLoop {
    let p = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
    let edges = (0..4).map(|i| PEdge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % 4].0, p[(i + 1) % 4].1), src: EntityId(10 + i as u32) }).collect();
    PLoop { edges, area: (x1 - x0) * (y1 - y0) }
}

/// The edges of the loop of a plane face at height `z` that holds a circle edge (the chain).
fn chain_at(b: &Brep, z: f64) -> Vec<Id> {
    for (fi, f) in b.faces.iter().enumerate() {
        if !matches!(f.surface, brep_core::Surface::Plane { f: pf } if (pf.o.z - z).abs() < 1e-9 && pf.z.x.abs() < 1e-12 && pf.z.y.abs() < 1e-12) {
            continue;
        }
        for lp in b.face_loops(fi as u32) {
            let es: Vec<u32> = b.loops[lp as usize].coedges.iter().map(|&c| b.coedges[c as usize].edge).collect();
            if es.iter().any(|&e| matches!(b.edges[e as usize].curve, brep_core::Curve::Circle { .. })) {
                return es.iter().map(|&e| b.edges[e as usize].id).collect();
            }
        }
    }
    panic!("no chain at z {z}");
}

fn pocket() -> Brep {
    brep_core::difference(&prism(rect(0.0, 0.0, 60.0, 40.0), 0.0, 20.0), &prism(rounded(10.0, 10.0, 50.0, 30.0, R), 10.0, 21.0), T).unwrap()
}

fn block() -> Brep {
    prism(rounded(0.0, 0.0, 40.0, 30.0, R), 0.0, 10.0)
}

fn boss() -> Brep {
    brep_core::union(&prism(rect(0.0, 0.0, 60.0, 40.0), 0.0, 10.0), &prism(rounded(10.0, 10.0, 50.0, 30.0, R), 10.0, 20.0), T).unwrap()
}

fn spandrel() -> (f64, f64) {
    (RF * RF * (1.0 - PI / 4.0), RF * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)))
}

#[test]
fn a_tangent_chain_is_filleted_to_the_closed_form() {
    let (a, d) = spandrel();
    let cases: Vec<(&str, Brep, f64, f64)> = vec![
        ("pocket floor (concave)", pocket(), 10.0, a * (80.0 + 2.0 * PI * (R - d))),
        ("rounded block base (convex)", block(), 0.0, -a * (100.0 + 2.0 * PI * (R - d))),
        ("rounded boss base (concave, the face outside the arcs)", boss(), 10.0, a * (80.0 + 2.0 * PI * (R + d))),
    ];
    for (name, b, z, change) in cases {
        let v0 = brep_core::properties(&b, T).unwrap().volume;
        let chi0 = manifold_chi(&brep_core::tessellate(&b, 0.05, T).unwrap().mesh).unwrap();
        let ids = chain_at(&b, z);
        assert_eq!(ids.len(), 8, "{name}");
        let f = brep_core::fillet(&b, &ids, RF, T).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let rep = brep_core::validate(&f, T).unwrap();
        let v = brep_core::properties(&f, T).unwrap().volume;
        let t = brep_core::tessellate(&f, 0.05, T).unwrap();
        let chi = manifold_chi(&t.mesh).unwrap();
        let rel = ((v - (v0 + change)) / (v0 + change)).abs();
        println!("{name}: {} -> {v} mm3 (closed form {}; rel {rel:.1e}), faces {} -> {}, Euler {chi}", v0, v0 + change, b.faces.len(), rep.faces);
        assert!(rel < 1e-9, "{name}: {v} against {}", v0 + change);
        assert_eq!(chi, chi0, "{name}: Euler");
        assert_eq!(f.faces.iter().filter(|x| x.name.op == brep_core::OpKind::Fillet).count(), 8, "{name}: eight blends");
    }
}

#[test]
fn what_the_chain_road_cannot_do_is_refused_by_name() {
    let b = pocket();
    let ids = chain_at(&b, 10.0);
    let r = brep_core::fillet(&b, &ids, R, T);
    println!("r = R: {r:?}");
    assert!(matches!(r, Err(Refusal::RadiusTooLarge { max, .. }) if (max - R).abs() < 1e-12));
    // A chamfer of the chain was refused `Unsupported` (owed FILLET-CHAIN-CHAMFER) until SR1561; its closed form is
    // `a_tangent_chain_is_chamfered_to_the_closed_form`. Past the arc's radius on F it refuses with R.
    let r = brep_core::chamfer(&b, &ids, R, 1.0, T);
    println!("chamfer d1 = R: {r:?}");
    assert!(matches!(r, Err(Refusal::RadiusTooLarge { max, .. }) if (max - R).abs() < 1e-12));
    // Part of the chain: the edge road, as before.
    let line = ids.iter().copied().find(|&id| matches!(b.find(id), Some(brep_core::Entity::Edge(e)) if matches!(b.edges[e as usize].curve, brep_core::Curve::Line { .. }))).unwrap();
    let r = brep_core::fillet(&b, &[line], RF, T);
    println!("one line of the chain: {r:?}");
    assert_eq!(r.unwrap_err(), Refusal::Unsupported("fillet end edge not a line"));
}

#[test]
fn a_tangent_chain_is_chamfered_to_the_closed_form() {
    let (d1, d2) = (1.5, 1.0);
    let (a, d) = (d1 * d2 / 2.0, d1 / 3.0);
    let cases: Vec<(&str, Brep, f64, f64)> = vec![
        ("pocket floor (concave)", pocket(), 10.0, a * (80.0 + 2.0 * PI * (R - d))),
        ("rounded block base (convex)", block(), 0.0, -a * (100.0 + 2.0 * PI * (R - d))),
        ("rounded boss base (concave, the face outside the arcs)", boss(), 10.0, a * (80.0 + 2.0 * PI * (R + d))),
    ];
    for (name, b, z, change) in cases {
        let v0 = brep_core::properties(&b, T).unwrap().volume;
        let chi0 = manifold_chi(&brep_core::tessellate(&b, 0.05, T).unwrap().mesh).unwrap();
        let ids = chain_at(&b, z);
        let f = brep_core::chamfer(&b, &ids, d1, d2, T).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let rep = brep_core::validate(&f, T).unwrap();
        let v = brep_core::properties(&f, T).unwrap().volume;
        let chi = manifold_chi(&brep_core::tessellate(&f, 0.05, T).unwrap().mesh).unwrap();
        let rel = ((v - (v0 + change)) / (v0 + change)).abs();
        println!("{name}: chamfer {d1} x {d2}: {v0} -> {v} mm3 (closed form {}; rel {rel:.1e}), faces {} -> {}, Euler {chi}", v0 + change, b.faces.len(), rep.faces);
        assert!(rel < 1e-12, "{name}: {v} against {}", v0 + change);
        assert_eq!(chi, chi0, "{name}: Euler");
        let blends: Vec<_> = f.faces.iter().filter(|x| x.name.op == brep_core::OpKind::Chamfer && x.name.role == brep_core::Role::Blend).collect();
        assert_eq!(blends.len(), 8, "{name}: eight blends");
        assert_eq!(blends.iter().filter(|x| matches!(x.surface, brep_core::Surface::Cone { .. })).count(), 4, "{name}: four cones");
    }
}
