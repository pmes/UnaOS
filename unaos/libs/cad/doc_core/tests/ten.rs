// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! TEN-STUDIED (LEDGER SR1689, SR1716): the ten ordinary parts (twelve documents: the elbow and the handle in two forms), each asked for the
//! study a person would ask first: steel, one flat face held, its own weight. The answer, or the refusal in its own words. Release.

use doc_core::{Limits, read, replay, solve_study};
use std::time::Instant;

/// (its document under docs/dev/evidence/wave36-seat, the body, the face held, h, pieces a quarter turn, whether it is studied).
const PARTS: [(&str, &str, &str, usize, f64, u32, bool); 12] = [
    ("vugmodel/parts/01-bearing-housing", "flange", "[extrude cap_start 0 0]", 5, 5.0, 2, true),
    ("vugten/parts/02-bracket", "ang", "[extrude cap_start 0 0]", 5, 3.0, 3, true),
    ("vugcone/parts/03-pulley-rounded", "pul", "[swept revolve p0]", 2, 5.0, 2, true),
    ("vugthread/parts/04-hex-bolt", "head", "[extrude cap_start 0 0]", 2, 5.0, 2, true),
    ("vugmodel/parts/05-knob", "knob", "[extrude cap_start 0 0]", 2, 5.0, 2, false),
    ("vugten/parts/06-mitred-elbow", "pipe", "[sweep cap_start 0 0]", 4, 5.0, 2, true),
    ("vugmodel/parts/06-pipe-elbow", "pipe", "[sweep cap_start 0 0]", 4, 5.0, 2, false),
    ("vugmodel/parts/07-gearbox-cover", "cov", "[extrude cap_end 0 0]", 8, 5.0, 2, false),
    ("vugmodel/parts/08-hinge-leaf", "leaf", "[extrude cap_start 0 0]", 3, 3.0, 3, true),
    ("vugten/parts/09-round-handle", "hd", "[swept revolve a0]", 2, 5.0, 2, true),
    ("vugten/parts/09-tapered-handle", "hd", "[extrude cap_start 0 0]", 2, 5.0, 2, true),
    ("vugten/parts/10-snap-clip", "lid", "[extrude cap_start 0 0]", 2, 5.0, 2, false),
];

#[test]
#[ignore = "release: twelve studies, some minutes"]
fn the_ten_parts_studied() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat");
    let mut wrong = Vec::new();
    for (path, of, face, deep, h, q, want) in PARTS {
        let text = std::fs::read_to_string(root.join(format!("{path}.vug"))).unwrap();
        let held = format!("{}{face}{}", "[operand 0 ".repeat(deep), "]".repeat(deep));
        let d = read(&format!("{text}material zm of={of} lib=steel-s235\nstudy zt of={of} h={h} quarter={q}\nsupport zs study=zt kind=fixed face={held}\nload zl study=zt gravity=[0 0 -9810]\n")).unwrap_or_else(|e| panic!("{path}: {e}"));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{path}: {}", r.failures[0]);
        let t = Instant::now();
        let got = solve_study(&r.studies[0], Limits::new(400_000, 3 << 30), d.tol);
        println!("== {path} (h {h}, {q} a quarter) {:.1} s", t.elapsed().as_secs_f64());
        match &got {
            Ok(s) => {
                if let volmesh_core::BodyMesh::General(g) = &s.mesh {
                    println!("   STUDIED {} elements, {} DOF, {} rounds, least {:.2}, folded {:?}", g.stats.elements, 3 * g.mesh.nodes.len(), g.stats.rounds, g.stats.min_dihedral_deg, g.mesh.folded().map(|f| (f.count, f.least)));
                }
                println!("   highest {:.4} MPa{}", s.result.worst.von_mises, s.away.as_ref().map_or(String::new(), |a| format!("; away from the places left out {:.4} MPa", a.settled.worst.von_mises)));
                s.away.as_ref().map_or(&s.peak, |a| &a.peak).sentences().iter().for_each(|l| println!("   | {l}"));
            }
            Err(e) => println!("   REFUSED {e}"),
        }
        if got.is_ok() != want {
            wrong.push(path);
        }
    }
    assert!(wrong.is_empty(), "not as recorded: {wrong:?}");
}
