//! VOLMESH-PLATE-Q2 (LEDGER SR1567): the lift's property. After untangling, a moved vertex left with an element under the
//! 9-degree band is lifted to a place where every element round it is in the band, when there is one. On every mesh pinned
//! before it: the same element count, the same round count, no least dihedral lower, and the same mesh twice. The heavy
//! meshes: tests/thin_fillet.rs `the_lift_keeps_every_heavy_mesh`. The answers: fea_core and doc_core tests/lifted.rs.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{MeshParams, SizeField, mesh_general};

fn q(n: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(n), faces: vec![], grade: 1.3 }
}

#[test]
fn the_lift_changes_no_count_and_lowers_no_angle() {
    // (body, h, field, before the lift at de3e3961e: T10, rounds, least dihedral; lifted now).
    let flat = SizeField::new;
    let cases = vec![
        ("bar", bar(), flat(), (2697, 1, 10.188186), false),
        ("plate q4", plate_hole(), q(4), (10101, 2, 10.166719), false),
        ("L bracket", bracket(), flat(), (6362, 2, 10.010132), false),
        ("boss q4", boss(), q(4), (10037, 1, 10.094364), false),
        ("fillet q4", filleted(), q(4), (5645, 1, 10.048495), false),
        ("round pocket q4", round_pocket(), q(4), (10623, 2, 10.007954), false),
        ("square pocket", square_pocket(), flat(), (1705, 1, 10.915742), false),
        ("thin plate", thin(), flat(), (1379, 2, 10.231566), false),
        ("plate q8", plate_hole(), q(8), (33648, 3, 10.027959), false),
        ("boss q2", boss(), q(2), (3298, 1, 10.177611), false), // 3,295 before the point under its seam flap (SR1672)
        ("fillet q2", filleted(), q(2), (2372, 1, 10.018247), false),
        ("plate q2", plate_hole(), q(2), (2894, 1, 5.073712), true),
        ("round pocket q2", round_pocket(), q(2), (4097, 2, 5.005095), true),
        ("bar minus r2 q4", bar_hole(), q(4), (50923, 1, 5.010500), true),
    ];
    for (name, b, f, (t10, rounds, least), lifted) in cases {
        let mesh = || mesh_general(&b, &MeshParams { h: 5.0, max_elements: 2_000_000 }, &f, T).unwrap();
        let g = mesh();
        println!("{name}: {} T10, {} rounds, least dihedral {least:.3} -> {:.3}", g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg);
        assert_eq!((g.stats.elements, g.stats.rounds), (t10, rounds), "{name}: the counts before the lift");
        assert!(g.stats.min_dihedral_deg >= least - 1e-6, "{name}: {} under {least}", g.stats.min_dihedral_deg);
        assert!(!lifted || g.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG, "{name}: {}", g.stats.min_dihedral_deg);
        if lifted {
            assert_eq!(digest(&g.mesh), digest(&mesh().mesh), "{name}: the same mesh twice");
        }
    }
    let k = mesh_general(&kirsch_quarter(5.0), &MeshParams { h: 10.0, max_elements: 2_000_000 }, &q(4), T).unwrap().stats;
    assert_eq!((k.elements, k.rounds), (3280, 3));
    assert!(k.min_dihedral_deg >= 10.046971 - 1e-6);
}
