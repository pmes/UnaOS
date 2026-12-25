// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! NARROW-GAP (LEDGER SR1678): an empty gap between two glued bodies asks for no size of its own: each body is filled by itself, the faces they share
//! have one set of triangles still, and the two sides of the gap do not cross.

mod bodies;
mod common;
mod glued;
use bodies::*;
use glued::*;
use volmesh_core::brep_core::{Brep, difference, union};
use volmesh_core::{BondRefusal, BondedMesh, MeshParams, Refusal, Vec3, bonded_touching, mesh_bonded};

/// The base threaded to 9.5 with a 0.5 relief; the sleeve with a clear hole of 5.5; the bolt: its shank 5 in the thread and 4.8 above, a 0.5 relief under
/// its head. The hole is closed at both ends (docs/dev/evidence/wave36-seat/vugmesh5/join.md).
fn joint() -> Vec<Brep> {
    let base = difference(&difference(&cyl(0., 0., 9., -5., 10.), &cyl(0., 0., 5., 0., 11.), T).unwrap(), &cyl(0., 0., 5.5, 9.5, 11.), T).unwrap();
    let sleeve = difference(&cyl(0., 0., 9., 10., 20.), &cyl(0., 0., 5.5, 9., 21.), T).unwrap();
    let head = difference(&cyl(0., 0., 9., 20., 26.), &cyl(0., 0., 5.5, 19., 20.5), T).unwrap();
    let bolt = union(&union(&cyl(0., 0., 5., 0., 9.5), &cyl(0., 0., 4.8, 9., 21.), T).unwrap(), &head, T).unwrap();
    vec![base, sleeve, bolt]
}

/// A block with a blind round hole of 6, and its lid with a pin of 5 standing `off` the hole's middle; both 7 wide where they meet, so the pin is clear.
fn pin_in_a_hole(off: f64) -> [Brep; 2] {
    let block = difference(&difference(&boxb(-12., -12., 0., 12., 12., 20.), &cyl(0., 0., 6., 4., 21.), T).unwrap(), &cyl(0., 0., 7.5, 16., 21.), T).unwrap();
    let lid = difference(&boxb(-12., -12., 20., 12., 12., 30.), &cyl(0., 0., 7.5, 19., 24.), T).unwrap();
    [block, union(&lid, &cyl(off, 0., 5., 8., 26.), T).unwrap()]
}

fn made(name: &str, bodies: &[&Brep], h: f64, q: u32) -> Result<BondedMesh, BondRefusal> {
    let t = std::time::Instant::now();
    let m = mesh_bonded(bodies, &MeshParams { h, max_elements: 400_000 }, &field(Some(q)), T);
    match &m {
        Ok(m) => println!("{name}, h {h}, {q} a quarter: {:?} = {} elements, {} rounds, least {:.2}, {:.1} s, {:?}", m.bodies.iter().map(|b| b.mesh.tets.len()).collect::<Vec<_>>(), m.stats.elements, m.stats.rounds, m.stats.min_dihedral_deg, t.elapsed().as_secs_f64(), m.log),
        Err(e) => println!("{name}, h {h}, {q} a quarter: {e} ({:.1} s)", t.elapsed().as_secs_f64()),
    }
    m
}

/// The least distance between two bodies' own faces, corner to triangle: positive, and no edge of one through a triangle of the other.
fn clear(a: &volmesh_core::VolMesh, b: &volmesh_core::VolMesh, skip: impl Fn(Vec3) -> bool) -> f64 {
    let own = |m: &volmesh_core::VolMesh| -> Vec<[Vec3; 3]> { m.boundary.iter().map(|t| [0, 1, 2].map(|k| m.nodes[t.nodes[k] as usize])).filter(|t| !t.iter().any(|&p| skip(p))).collect() };
    let (x, y) = (own(a), own(b));
    let mut least = f64::INFINITY;
    for (s, t) in [(&x, &y), (&y, &x)] {
        for p in s {
            for q in t {
                let far = (p[0] - q[0]).mag() - (p[1] - p[0]).mag().max((p[2] - p[0]).mag()) - (q[1] - q[0]).mag().max((q[2] - q[0]).mag());
                if far > least {
                    continue;
                }
                for k in 0..3 {
                    least = least.min((volmesh_core::brep_core::geom_core::closest_point_triangle(p[k], q[0], q[1], q[2], T).unwrap().0 - p[k]).mag());
                    let (n, d) = ((q[1] - q[0]).cross(q[2] - q[0]), p[(k + 1) % 3] - p[k]);
                    let s = (q[0] - p[k]).dot(n) / d.dot(n);
                    if s.is_finite() && (0.0..=1.0).contains(&s) {
                        let at = p[k] + d * s;
                        assert!((volmesh_core::brep_core::geom_core::closest_point_triangle(at, q[0], q[1], q[2], T).unwrap().0 - at).mag() > 1e-9, "the two sides cross at {at:?}");
                    }
                }
            }
        }
    }
    least
}

fn sound(name: &str, bodies: &[&Brep], m: &BondedMesh) {
    check(name, bodies, m);
    let j = m.bodies.iter().map(|b| least(&b.mesh)).fold((f64::INFINITY, f64::INFINITY), |a, b| (a.0.min(b.0), a.1.min(b.1)));
    assert!(j.0 >= volmesh_core::BAND_DIHEDRAL_DEG && j.1 >= volmesh_core::MIN_SCALED_JACOBIAN, "{name}: {j:?}");
    for (k, b) in bodies.iter().enumerate() {
        let v = volmesh_core::brep_core::properties(b, T).unwrap().volume;
        assert!((volume(m, k) / v - 1.0).abs() < 2e-3, "{name}: body {k} {} of {v}", volume(m, k));
    }
}

/// A pin in the middle of a clear hole, off it by half the gap, and lying against one side. The gap is 1 mm, then 0.5 at its least; the touch along a line is
/// no face in common: it is found as none, before a mesh as ever, and the mesher says what it met and what to change.
#[test]
fn a_pin_in_a_clear_hole_is_meshed_wherever_it_stands() {
    for off in [0.0, 0.5] {
        let [a, b] = pin_in_a_hole(off);
        let name = format!("a pin off by {off}");
        assert_eq!(bonded_touching(&[&a, &b], T).unwrap().len(), 1);
        for (h, q) in [(5.0, 3), (4.0, 2)] {
            let m = made(&name, &[&a, &b], h, q).unwrap();
            sound(&name, &[&a, &b], &m);
            // As one tetrahedralization: 34,269 on centre at h 5, 3 a quarter.
            assert!(m.stats.elements < 14_000, "{name}: {}", m.stats.elements);
            let least = clear(&m.bodies[0].mesh, &m.bodies[1].mesh, |p| (p.z - 20.0).abs() < 1e-9);
            println!("  {least:.3} mm at the least between the two sides");
            assert!(least > 0.25 * (1.0 - off));
        }
    }
    let [a, b] = pin_in_a_hole(1.0);
    assert_eq!(bonded_touching(&[&a, &b], T).unwrap().len(), 1);
    let e = made("a pin against the side", &[&a, &b], 5.0, 3).unwrap_err();
    assert!(matches!(e, BondRefusal::Mesh(Refusal::GapCloses { at, .. }) if (at.x - 6.0).abs() < 0.3 && at.y.abs() < 1.0), "{e:?}");
    assert!(e.to_string().contains("leave a clear gap between them, or make them touch on a whole face"));
}

/// A square peg clear of its square pocket. Four nodes on one circle on the rim both share: the tetrahedralizations take the other diagonal than the
/// surface mesh there, and are turned.
#[test]
fn a_square_peg_has_the_surface_meshs_own_triangles_on_the_shared_rim() {
    let block = difference(&boxb(-12., -12., 0., 12., 12., 14.), &boxb(-6., -6., 4., 6., 6., 15.), T).unwrap();
    let lid = difference(&boxb(-12., -12., 14., 12., 12., 22.), &boxb(-6., -6., 13., 6., 6., 17.), T).unwrap();
    let lid = union(&lid, &boxb(-5., -5., 6., 5., 5., 19.), T).unwrap();
    let m = mesh_bonded(&[&block, &lid], &MeshParams { h: 3.5, max_elements: 400_000 }, &field(None), T).unwrap();
    println!("a peg: {} elements, {} rounds, least {:.2}", m.stats.elements, m.stats.rounds, m.stats.min_dihedral_deg);
    sound("a peg", &[&block, &lid], &m);
}

/// The bolt that was refused or took 139,875 and 261,892 elements.
#[test]
#[ignore = "release: the bolted joint at two meshes, about a minute"]
fn a_bolt_in_a_clear_hole_closed_all_round() {
    let j = joint();
    let r: Vec<&Brep> = j.iter().collect();
    for (h, q) in [(4.0, 2), (3.0, 3)] {
        let m = made("the joint", &r, h, q).unwrap();
        sound("the joint", &r, &m);
        assert!(clear(&m.bodies[1].mesh, &m.bodies[2].mesh, |p| (p.z - 20.0).abs() < 1e-9) > 0.3);
    }
}
