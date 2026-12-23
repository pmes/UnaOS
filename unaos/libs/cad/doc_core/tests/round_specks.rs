// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! ROUND-SPECKS (LEDGER SR1759): the five kept parts whose mesh it moved: their solids are the ones they were, to the bit (the mass digests of before),
//! and their new meshes stand within the chord asked of the true surfaces.

use brep_core::{Entity, properties, tessellate};
use doc_core::{read, replay};

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3))
}

#[test]
fn the_five_parts_that_moved() {
    // (part, its mass digest before and after, triangles at 0.05 and at 0.3 mm)
    for (part, mass, fine, coarse) in [
        ("vugparts/parts/06-screw-cap", MASS[0], 3132, 1308),
        ("vugparts/parts/13-cross-drilled-end", MASS[1], 1610, 386),
        ("vugtorus/parts/holes-in-foot-round", MASS[2], 6526, 1604),
        ("vugtorus/parts/keyway-into-shoulder", MASS[3], 2800, 688),
        ("vugtorus/parts/knob-as-first-drawn", MASS[4], 3596, 864),
    ] {
        let p = format!("{}/../../../../docs/dev/evidence/wave36-seat/{part}.vug", env!("CARGO_MANIFEST_DIR"));
        let d = read(&std::fs::read_to_string(p).unwrap()).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty());
        let b = &r.bodies[0].brep;
        assert_eq!(fnv(format!("{:?}", properties(b, d.tol).unwrap()).as_bytes()), mass, "{part}: the solid has not moved");
        for (chord, want) in [(0.05, fine), (0.3, coarse)] {
            let t = tessellate(b, chord, d.tol).unwrap();
            assert_eq!(t.mesh.triangles.len(), want, "{part} at {chord}");
            assert_eq!(t.mesh.boundary_loops().unwrap().len(), 0, "{part} at {chord}");
            // Every triangle at 45 points against its face's exact surface.
            let mut worst = 0.0f64;
            for (tri, id) in t.mesh.triangles.iter().zip(&t.face_of) {
                let Some(Entity::Face(f)) = b.find(*id) else { panic!() };
                let q = tri.map(|i| t.mesh.positions[i as usize]);
                for i in 0..=8 {
                    for j in 0..=(8 - i) {
                        let (u, v) = (i as f64 / 8.0, j as f64 / 8.0);
                        worst = worst.max(b.faces[f as usize].surface.distance(q[0] * (1.0 - u - v) + q[1] * u + q[2] * v));
                    }
                }
            }
            println!("{part} at {chord}: {want} triangles, {worst:.4} mm off at worst");
            assert!(worst <= chord, "{part} at {chord}: {worst} off its surface");
        }
    }
}

/// Taken before the mesh moved (docs/dev/evidence/wave36-seat/vugcut/run/sr1572-digests.txt, unchanged there).
const MASS: [u64; 5] = [0x2574a7ab746b21ae, 0x28f71452ebe702ed, 0x9bf144087db954a0, 0x8ceba49ae431e606, 0x8f5224fa9e6036e1];
