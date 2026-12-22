// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-PLATE-Q2 (LEDGER SR1567): the documents' own studies whose meshes the lift moves, solved: SR1522's stepped
//! shaft at h 3 and h 4 quarter 2, SR1524's floor-filleted enclosure. Each peak and energy stands against the one before
//! the lift and must move by less than the mesh's own patch gap. The other moved meshes: fea_core tests/lifted.rs.

use doc_core::{STUDY_GENERAL_GRADE, Tol, read, replay};
use volmesh_core::{GeneralOptions, MeshParams, SizeField, mesh_general_watched};

const SHAFT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=60 y=0
point c sketch=s1 x=60 y=8
point d sketch=s1 x=30 y=8
point e sketch=s1 x=30 y=12
point f sketch=s1 x=0 y=12
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=e
line l5 sketch=s1 a=e b=f
line l6 sketch=s1 a=f b=a
revolve sh sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586
chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1
fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1
material m1 of=sh lib=steel-s235
study t1 of=sh STUDY
support root study=t1 kind=fixed face=[swept revolve l6]
load tip study=t1 face=[swept revolve l2] force=[0 0 -500]
";
const FILLETED: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1524/encl-chain-study.vug");

/// Measured before the lift (de3e3961e, release): T10, rounds, energy N mm, peak nodal von Mises MPa.
const BEFORE: [(u32, u32, f64, f64); 3] =
    [(50_579, 6, 4.545286, 70.7233), (27_565, 8, 4.542856, 76.9029), (132_610, 11, 1.264383, 22.3084)];

/// The most a peak or an energy moved, relative (measured 5.6e-4, the enclosure's peak), far inside every gap.
const PIN_MOVE: f64 = 1e-3;

#[test]
#[ignore = "release: the shaft twice and the enclosure (132,610 T10), each solved"]
fn a_lifted_study_gives_the_answer_it_gave() {
    let docs = [SHAFT.replace("STUDY", "h=3 quarter=2"), SHAFT.replace("STUDY", "h=4 quarter=2"), FILLETED.to_string()];
    for ((name, text), before) in ["shaft h 3 quarter 2", "shaft h 4 quarter 2", "filleted enclosure"].iter().zip(&docs).zip(BEFORE) {
        let r = replay(&read(text).unwrap(), Tol::default());
        assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let st = r.studies[0].clone();
        let field = SizeField { per_quarter_turn: st.quarter, faces: vec![], grade: STUDY_GENERAL_GRADE };
        let solved = |mend: bool| {
            let opts = GeneralOptions { mend, ..GeneralOptions::default() };
            let g = mesh_general_watched(&st.body, &MeshParams { h: st.h, max_elements: 2_000_000 }, &field, opts, Tol::default(), &mut |_| true).unwrap();
            let s = st.study(&g.mesh, 6 << 30, Tol::default());
            let r = fea_core::run(&s).unwrap();
            let gap = fea_core::peak::patch_gap(&s, &r);
            println!(
                "{name}, {}: {} T10, {} rounds, least dihedral {:.2}, relaxed {}, folded {:?}; energy {:.6} N mm, peak {:.4} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.3} %",
                if mend { "mended" } else { "before" }, g.stats.elements, g.stats.rounds, g.stats.min_dihedral_deg, g.stats.relaxed, g.mesh.folded().map(|f| (f.count, f.least)), r.energy, r.worst.von_mises, r.worst.point.x, r.worst.point.y, r.worst.point.z, 100.0 * gap
            );
            (g.stats.elements as i32 - g.stats.put_elements, g.stats.rounds as i32, r.energy, r.worst.von_mises, gap)
        };
        let old = solved(false);
        let (de, dp) = (old.2 / before.2 - 1.0, old.3 / before.3 - 1.0);
        assert_eq!((old.0, old.1), (before.0 as i32, before.1 as i32), "{name}");
        assert!(dp.abs() < PIN_MOVE.min(old.4) && de.abs() < PIN_MOVE.min(old.4), "{name}: the answer moved past the mesh's own gap: {de} {dp} against {}", old.4);
        // MEND (LEDGER SR1618, SR1619): no more elements (but those of the points it put, SR1672) or rounds, no worse a patch gap, and the peak within the gap the mesh
        // before it stated.
        let new = solved(true);
        assert!(new.0 <= old.0 && new.1 <= old.1 && new.4 <= old.4 * 1.02, "{name}");
        assert!((new.3 / old.3 - 1.0).abs() < old.4 && (new.2 / old.2 - 1.0).abs() < 1e-3, "{name}: {old:?} -> {new:?}");
    }
}
