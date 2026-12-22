// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MEND (LEDGER SR1618, SR1619): a valid element under the 9-degree band or folded past `MIN_SCALED_JACOBIAN` is raised by
//! moving the free vertices round it, or peeled when it has none; the property is `bodies::mended`, here over the light
//! meshes (the spheres: tests/sphere.rs; the shafts, the L 80, the bar minus r 2 and the enclosure: tests/thin_fillet.rs). The answers: fea_core
//! and doc_core tests/lifted.rs.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{MeshParams, SizeField};

#[test]
fn mending_only_ever_raises() {
    let q = |n: Option<u32>, grade: f64| SizeField { per_quarter_turn: n, faces: vec![], grade };
    let cases = [
        ("bar", bar(), 5.0, q(None, 1.3)),
        ("plate q 4", plate_hole(), 5.0, q(Some(4), 1.3)),
        ("Kirsch quarter", kirsch_quarter(5.0), 10.0, q(Some(4), 1.3)),
        ("L bracket", bracket(), 5.0, q(None, 1.3)),
        ("boss q 4", boss(), 5.0, q(Some(4), 1.3)),
        ("fillet q 4", filleted(), 5.0, q(Some(4), 1.3)),
        ("round pocket q 4", round_pocket(), 5.0, q(Some(4), 1.3)),
        ("square pocket", square_pocket(), 5.0, q(None, 1.3)),
        ("thin plate", thin(), 5.0, q(None, 1.3)),
        ("plate q 2", plate_hole(), 5.0, q(Some(2), 1.3)),
        ("round pocket q 2", round_pocket(), 5.0, q(Some(2), 1.3)),
        ("boss q 2", boss(), 5.0, q(Some(2), 1.3)),
        ("lip wall 40", lip_wall(40.0), 4.0, q(None, 1.6)),
    ];
    for (name, b, h, f) in cases {
        let (_, g) = mended(name, &b, &MeshParams { h, max_elements: 2_000_000 }, &f);
        // SEAM-FLAP (SR1672): the boss at q 2 kept one, 0.0085, on its cylinder's seam; a point under it raises it (tests/seam.rs). The 40 mm lip wall's 7.28
        // degrees had nothing free to move in its 1 mm lip: a point there makes it 10.13.
        assert_eq!((g.mesh.folded(), g.stats.put), (None, u32::from(name == "boss q 2" || name == "lip wall 40")), "{name}");
        verify(name, &b, &g);
    }
}
