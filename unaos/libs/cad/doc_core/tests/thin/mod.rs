// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHARP-40 (LEDGER SR1715): what a part with a sharp outside edge of 40 to 60 degrees is held to where a test studies one: its mesh inside
//! the 9 degree band with nothing folded, and the stress ON that edge.
#![allow(dead_code)]

use doc_core::{Limits, Solved, read, replay, solve_study};
use volmesh_core::{BodyMesh, VolMesh};

/// The first study of `text`, solved; its mesh held to the band.
pub fn studied(what: &str, text: &str) -> Solved {
    let d = read(text).unwrap_or_else(|e| panic!("{what}: {e}\n{text}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{what}: {}", r.failures[0]);
    let s = solve_study(&r.studies[0], Limits::new(400_000, 1 << 31), d.tol).unwrap_or_else(|e| panic!("{what}: {e}"));
    let BodyMesh::General(g) = &s.mesh else { panic!("{what}: the general road") };
    println!("{what}: {} elements, {} rounds, least angle {:.2}; highest stress {:.4} MPa", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, s.result.worst.von_mises);
    s.peak.sentences().iter().for_each(|x| println!("  {x}"));
    assert!(g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG && g.mesh.folded().is_none(), "{what}: {}", g.stats);
    s
}

/// The highest von Mises stress (MPa) at a node ON the curved edges a cut left, and the least angle along them. The whole edge is read, for its angle
/// changes along it and one mesh has its nodes elsewhere than another.
pub fn on_the_edge(m: &VolMesh, von_mises: &[f64]) -> (f64, f64) {
    let cuts: Vec<_> = m.body.edges.iter().filter_map(|e| brep_core::section::Section::of(&e.curve).map(|c| (c, e.t0, e.t1))).collect();
    let on = |p| cuts.iter().any(|(c, t0, t1)| c.arc_dist(*t0, *t1, p) < 1e-9);
    let most = (0..m.nodes.len()).filter(|&i| on(m.nodes[i])).map(|i| von_mises[i]).fold(0.0, f64::max);
    let least = fea_core::outside_edges(m, 90.0).iter().filter(|e| e.nodes.iter().all(|&n| on(m.nodes[n]))).map(|e| e.degrees).fold(90.0, f64::min);
    (most, least)
}

/// A part refused before for its thin edge, studied at `quarters` elements a quarter turn: the highest stress on that edge, at most `band` apart.
pub fn agrees(what: &str, quarters: [u32; 2], text: &dyn Fn(u32) -> String, band: f64) {
    let [a, c] = quarters.map(|q| {
        let s = studied(&format!("{what}, {q} a quarter"), &text(q));
        let e = on_the_edge(s.mesh.mesh(), &s.result.nodal_von_mises);
        println!("  on the cut's edge {:.3} MPa; its least angle {:.1} degrees", e.0, e.1);
        e
    });
    assert!((a.0 / c.0 - 1.0).abs() < band && c.1 < 60.0, "{what}: {a:?} {c:?}");
}
