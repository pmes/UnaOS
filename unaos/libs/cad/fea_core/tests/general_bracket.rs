// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGVOLGENERAL (LEDGER SR1341): a study on a body only the general road can mesh, the L bracket made by a UNION of two
//! boxes overlapping in volume (A [0,40]x[0,10]x[0,20], B [-5,10]x[5,40]x[2,18]): A's end face x = 40 Fixed, 1000 N
//! along -z on B's end face y = 40. No closed form exists for this body; what the test holds is what fea_core's own
//! checks hold for every study (the rigid-mode check finds no free motion, the reactions balance the load to
//! BALANCE_REL) plus the facts a reader of a bracket study needs: where the worst point is, whether fea_core marks it
//! singular-suspect (`on_support`), and where the Zienkiewicz-Zhu estimate (SR1335) puts its largest element error,
//! printed as found and measured against the re-entrant edge x = 10, y = 10 (the union's concave corner, a mesh edge
//! chain by construction: volmesh_core tests/general.rs checks every brep edge is one).

mod bench;

use bench::{T, iso_fixture, name_where, timed};
use fea_core::{Load, Road, Study, Support, free_modes};
use geom_core::Vec3;
use volmesh_core::brep_core;
use volmesh_core::{MeshParams, SizeField, mesh_general};

fn boxb(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> brep_core::Brep {
    let p = bench::rect(x1 - x0, y1 - y0);
    brep_core::extrude(&p, &volmesh_core::Frame::WORLD.moved(Vec3::new(x0, y0, z0)), Vec3::Z, z1 - z0, T).unwrap()
}

/// brep_core names a face by its place in its own operation (`Side(loop, edge)`, `CapStart`, ...) and a boolean keeps
/// the operands' Names, so two boxes extruded from one rectangle give two faces each Name (measured at this base: the
/// x = 40 end of one box and the x = 10 side of the other are both `Extrude Side(0, 1)`). A study addresses a face by
/// Name, so each operand's face Names are tagged `a += 100 k` before the boolean (operand k), making the faces the
/// study loads and holds one face each.
fn tagged(mut b: brep_core::Brep, k: u32) -> brep_core::Brep {
    for f in &mut b.faces {
        f.name.a += 100 * k;
    }
    b
}

/// Distance from p to the re-entrant edge x = 10, y = 10, z in [2, 18].
fn to_edge(p: Vec3) -> f64 {
    let z = p.z.clamp(2.0, 18.0);
    ((p.x - 10.0).powi(2) + (p.y - 10.0).powi(2) + (p.z - z).powi(2)).sqrt()
}

#[test]
fn bracket_study_runs_and_reports_its_re_entrant_corner() {
    let body = brep_core::union(&boxb(0.0, 0.0, 0.0, 40.0, 10.0, 20.0), &tagged(boxb(-5.0, 5.0, 2.0, 10.0, 40.0, 18.0), 1), T).unwrap();
    let mg = mesh_general(&body, &MeshParams { h: 4.0, max_elements: 2_000_000 }, &SizeField::new(), T).unwrap();
    println!("bracket general mesh: {}", mg.stats);
    let m = &mg.mesh;
    let mat = iso_fixture();
    let mut s = Study::new(m, &mat, T);
    s.road = Road::Pcg;
    s.supports = vec![Support::Fixed { face: name_where(m, |x| (x.x - 40.0).abs() <= 1e-9) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| (x.y - 40.0).abs() <= 1e-9), total: Vec3::new(0.0, 0.0, -1000.0) }];
    assert!(free_modes(&s).unwrap().is_empty(), "the fixed face holds the bracket");
    let (r, ms) = timed("bracket", &s);
    assert!(r.balance.force_rel <= fea_core::BALANCE_REL && r.balance.moment_rel <= fea_core::BALANCE_REL);
    let w = r.worst.point;
    let (emax, eidx) = r.estimate.eta_e.iter().enumerate().fold((0.0f64, 0usize), |a, (k, &e)| if e > a.0 { (e, k) } else { a });
    let t = m.tets[eidx];
    let c = (m.nodes[t[0] as usize] + m.nodes[t[1] as usize] + m.nodes[t[2] as usize] + m.nodes[t[3] as usize]) / 4.0;
    println!(
        "bracket: {} DOF, {} bytes, {ms:.0} ms; worst von Mises {:.2} MPa at ({:.2}, {:.2}, {:.2}), {:.2} mm from the re-entrant edge, on_support {}",
        r.cost.dofs, r.cost.bytes, r.worst.von_mises, w.x, w.y, w.z, to_edge(w), r.worst.on_support
    );
    println!(
        "  ZZ: relative eta {:.4}; largest eta_e {:.4e} at element {eidx} centroid ({:.2}, {:.2}, {:.2}), {:.2} mm from the re-entrant edge",
        r.estimate.relative, emax, c.x, c.y, c.z, to_edge(c)
    );
    println!("  balance force {:.2e} moment {:.2e}; coarse flags {}", r.balance.force_rel, r.balance.moment_rel, r.coarse.len());
}
