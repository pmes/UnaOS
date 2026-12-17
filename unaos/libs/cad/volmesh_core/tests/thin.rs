//! VOLMESH-THIN (LEDGER SR1539): thin walls and narrow ribs on the general road.
//!
//! Measured at e7444a20c (docs/dev/evidence/wave36-seat/vugthin/): a protection violation between two faces that share no
//! edge restarted with two POINT sources; at the study grade 1.6 the field rises 0.6 per mm from a point, so a new
//! triangle whose centroid lay ~0.4 mm from every source had its equatorial ball over the gap again, round after round.
//! The tee below (a 1 mm rib 8 mm tall on a 20 x 20 x 1 plate, h 2.3) took 11 rounds; the SR1520 enclosure's 1 mm lip never
//! settled (NotConforming after 32). Since SR1539 such a violation adds ONE WALL source per violated face (the box of its
//! failing triangles), and the gap across a rib's coplanar foot faces is the node's distance to the triangle, not to its
//! plane. Every mesh also passes tests/bodies `verify`.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{MeshParams, Refusal, SizeField, mesh_general_rounds};

/// The study's grade (doc_core `STUDY_GENERAL_GRADE`).
const STUDY_GRADE: f64 = 1.6;

fn uniform(grade: f64) -> SizeField {
    SizeField { per_quarter_turn: None, faces: vec![], grade }
}

/// A rib `t` wide and `rib` tall standing along the middle of a `w` x `w` x `t` plate.
fn tee(w: f64, t: f64, rib: f64) -> brep_core::Brep {
    brep_core::union(&boxb(0.0, 0.0, 0.0, w, w, t), &boxb(0.0, 0.5 * w - 0.5 * t, t, w, 0.5 * w + 0.5 * t, t + rib), T).unwrap()
}

/// The rounds a wall needs, pinned: the tee in 4 (one protection restart, two tiling restarts of two triangles each), a
/// 1 mm plate at h 4 in 3 (11 before SR1539). Under a cap of 4 rounds both refused before SR1539 (`NotConforming`): the
/// go-red.
#[test]
fn thin_walls_settle_in_a_few_rounds() {
    let cases = [("tee 20 x 20, rib 1 x 8, h 2.3", tee(20.0, 1.0, 8.0), 2.3, 560.0, 4u32), ("plate 40 x 40 x 1, h 4", boxb(0.0, 0.0, 0.0, 40.0, 40.0, 1.0), 4.0, 1600.0, 3)];
    for (name, b, h, exact, pin) in cases {
        let g = mesh_general_rounds(&b, &MeshParams { h, max_elements: 400_000 }, &uniform(STUDY_GRADE), 4, T).unwrap_or_else(|e| panic!("{name}: {e}"));
        verify(name, &b, &g);
        println!("{name}: {} rounds {:?}; {}", g.stats.rounds, g.log, g.stats);
        assert!(((g.stats.volume - exact) / exact).abs() < 1e-12, "{name}: volume {}", g.stats.volume);
        assert_eq!(g.stats.rounds, pin, "{name}: rounds");
        assert!(g.log.iter().all(|x| x.0.starts_with("protection") || x.0 == "tiling"), "{name}: {:?}", g.log);
    }
}

/// A coplanar face across a rib reads its true gap: the rib's two foot faces (the plate's top either side of it) are one
/// plane, so the node across the rib lies ON the violated triangle's plane (distance 0, the 5 % clamp, 0.11 mm spread
/// over the rib when it was a wall source in the prototype: 1,179,289 T10 for the 0.8 mm rib). Its wall source is sized by
/// the rib's width: the least wall size in the log is at least the rib's 1.0 mm.
#[test]
fn a_rib_is_sized_by_its_width_not_its_plane() {
    for t in [1.0, 0.8] {
        let b = tee(20.0, t, 8.0);
        let g = mesh_general_rounds(&b, &MeshParams { h: 2.3, max_elements: 400_000 }, &uniform(STUDY_GRADE), 8, T).unwrap();
        verify("tee", &b, &g);
        let least = g.log.iter().filter(|x| x.0.starts_with("protection")).map(|x| x.2).fold(f64::INFINITY, f64::min);
        println!("rib {t}: {} T10, least protection size {least:.3} mm, {:?}", g.stats.elements, g.log);
        assert!(least >= t, "rib {t}: a source of {least} under the rib's width");
        assert!(g.stats.elements < 10_000, "rib {t}: {} elements", g.stats.elements);
    }
}

/// The cap still refuses by name: the tee under ONE round is NotConforming (its first round always restarts).
#[test]
fn one_round_is_not_enough_for_a_rib() {
    let r = mesh_general_rounds(&tee(20.0, 1.0, 8.0), &MeshParams { h: 2.3, max_elements: 400_000 }, &uniform(STUDY_GRADE), 1, T);
    assert!(matches!(r, Err(Refusal::NotConforming { rounds: 1, .. })), "{r:?}");
}
