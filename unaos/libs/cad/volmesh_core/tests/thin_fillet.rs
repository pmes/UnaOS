//! VOLMESH-THIN-FILLET (LEDGER SR1555): a concave fillet's flaps, the elements its own surface mid nodes invert, are cured
//! by peel (a flap of four surface nodes, at any dihedral) then relax (the curved mid nodes toward their chords by the
//! least fraction, at most RELAX_MAX_SHARE of the local radius), each move kept in `VolMesh::moved`. The L section of
//! SR1554 (floor and wall g thick, its inner corner r 1, 20 mm long, g 3) restarted on inversion 7 rounds running: with
//! the cure it meshes within 4, without it is refused within 4. A body whose rounds never meet such a flap is untouched:
//! the SR1522 stepped shaft, whose one inverted round one restart settles, peels none for inversion and moves no node
//! (relax acts only where an inversion already restarted a round), so this cure leaves its mesh and its peak SR1522's (at
//! quarter 2 VOLMESH-PLATE-Q2, SR1567, later lifted some of its untangled nodes: same elements, same rounds).

mod bodies;
mod common;

use brep_core::sketch_core::{Edge as PEdge, Loop as PLoop};
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use volmesh_core::{EntityId, GeneralOptions, MeshParams, Profile, RELAX_MAX_SHARE, Refusal, SizeField, Tol, Vec2, Vec3, mesh_general_watched};

const T: Tol = Tol::DEFAULT;

fn poly(p: &[(f64, f64)]) -> PLoop {
    let n = p.len();
    let edges = (0..n).map(|i| PEdge::Line { from: Vec2::new(p[i].0, p[i].1), to: Vec2::new(p[(i + 1) % n].0, p[(i + 1) % n].1), src: EntityId(i as u32) }).collect();
    let mut a = 0.0;
    for i in 0..n {
        a += 0.5 * (p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1);
    }
    PLoop { edges, area: a }
}

/// SR1554's L: floor x 0..40 g thick (y), wall x 0..g up to y 20, `len` along z, its inner corner (g, g) filleted r.
pub fn l_fillet(g: f64, r: f64, len: f64) -> brep_core::Brep {
    let p = Profile { outer: poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, g), (g, g), (g, 20.0), (0.0, 20.0)]), holes: vec![] };
    let b = brep_core::extrude(&p, &brep_core::Frame::WORLD, Vec3::Z, len, T).unwrap();
    let e = b.edges.iter().find(|e| e.name.role == brep_core::Role::Sweep && (b.vertices[e.v[0] as usize].p - Vec3::new(g, g, 0.0)).mag() < 1e-9).unwrap().id;
    brep_core::fillet(&b, &[e], r, T).unwrap()
}

fn q2() -> SizeField {
    SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.6 }
}

/// The road with or without the cure, before MEND (SR1618, SR1619), which the heavy test below adds.
fn mesh(b: &brep_core::Brep, h: f64, f: &SizeField, rounds: u32, cure: bool) -> Result<volmesh_core::GeneralMesh, Refusal> {
    let opts = GeneralOptions { max_rounds: rounds, curved_cure: cure, mend: false, ..GeneralOptions::default() };
    mesh_general_watched(b, &MeshParams { h, max_elements: 2_000_000 }, f, opts, T, &mut |_| true)
}

#[test]
fn the_l_whose_fillet_flaps_inverted_meshes_within_four_rounds() {
    let b = l_fillet(3.0, 1.0, 20.0);
    let without = mesh(&b, 4.0, &q2(), 4, false);
    println!("without the cure: {:?}", without.as_ref().map(|g| g.stats.rounds).map_err(|e| e.to_string()));
    assert!(matches!(without, Err(Refusal::NotConforming { check: "inverted", .. })), "today's road restarts on inversion past 4 rounds");
    let g = mesh(&b, 4.0, &q2(), 4, true).unwrap_or_else(|e| panic!("{e}"));
    let st = &g.stats;
    println!(
        "with the cure: {} T10, {} rounds, peeled {} ({} for inversion), relaxed {} (at most {:.5} mm, {:.3} % of the radius), dihedral {:.2}..{:.2}, log {:?}",
        st.elements, st.rounds, st.peeled, st.peeled_inverted, st.relaxed, st.relax_max, 100.0 * st.relax_share, st.min_dihedral_deg, st.max_dihedral_deg, g.log
    );
    assert_eq!((st.rounds, st.peeled_inverted, st.relaxed), (1, 1, 0), "measured: one flap peeled for its inversion settles round 1");
    assert!(st.relax_share <= RELAX_MAX_SHARE);
    assert_eq!(g.mesh.moved.len() as u32, st.relaxed);
    for o in &g.mesh.moved {
        assert!(o.off > 0.0 && o.off <= RELAX_MAX_SHARE * o.radius, "{o:?}");
    }
    let rel = (st.volume - st.body_volume).abs() / st.body_volume;
    assert!(rel < 1e-4, "volume rel {rel:e}");
}

fn revolved_shaft() -> brep_core::Brep {
    // SR1522's stepped shaft (volmesh_core tests/quadric.rs `shaft`): a 1 x 1 chamfer, r 8, a concave r 1 shoulder fillet
    // (torus), r 12.
    let pieces: [(f64, f64, Option<(f64, f64, f64, f64, f64)>); 8] = [
        (0.0, 0.0, None),
        (7.0, 0.0, None),
        (8.0, 1.0, None),
        (8.0, 10.0, Some((9.0, 10.0, 1.0, PI, -FRAC_PI_2))),
        (9.0, 11.0, None),
        (12.0, 11.0, None),
        (12.0, 15.0, None),
        (0.0, 15.0, None),
    ];
    let n = pieces.len();
    let mut area = 0.0;
    let mut edges = Vec::new();
    for i in 0..n {
        let (x0, y0, a) = pieces[i];
        let (x1, y1, _) = pieces[(i + 1) % n];
        match a {
            None => {
                area += (x0 * y1 - x1 * y0) / 2.0;
                edges.push(PEdge::Line { from: Vec2::new(x0, y0), to: Vec2::new(x1, y1), src: EntityId(i as u32) });
            }
            Some((cx, cy, r, start, sweep)) => {
                let end = start + sweep;
                area += 0.5 * (r * r * sweep + cx * r * (end.sin() - start.sin()) - cy * r * (end.cos() - start.cos()));
                edges.push(PEdge::Arc { arc: geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start, sweep }, src: EntityId(i as u32) });
            }
        }
    }
    let p = Profile { outer: PLoop { edges, area }, holes: vec![] };
    let xz = brep_core::Frame::new(Vec3::ZERO, -Vec3::Y, Vec3::X).unwrap();
    brep_core::revolve(&p, &xz, Vec2::new(0.0, 0.0), Vec2::new(0.0, 1.0), TAU, T).unwrap()
}

/// The SR1522 stepped shaft at h 4, quarter 2, the study's grade 1.6: today's road restarts on inversion 13 times (14
/// rounds, 23,003 T10). The cure is all or nothing per round: it completes none of those rounds, so each restarts with
/// exactly the sources it has without the cure and the mesh is the one without it, node for node (against SR1522's own
/// mesh: the same elements and rounds, some untangled nodes lifted by VOLMESH-PLATE-Q2, SR1567) (doc_core tests/thin_fillet.rs holds the same at
/// SR1522's own study fields, h 3 quarter 2 and 4).
#[test]
#[ignore = "release: two meshes of the shaft, 28 rounds between them (about 140 s unoptimised)"]
fn the_stepped_shaft_whose_rounds_invert_is_untouched() {
    let old = mesh(&revolved_shaft(), 4.0, &q2(), volmesh_core::MAX_ROUNDS, false).unwrap();
    let g = mesh(&revolved_shaft(), 4.0, &q2(), volmesh_core::MAX_ROUNDS, true).unwrap();
    println!("stepped shaft h 4 quarter 2: {} T10, {} rounds, log {:?}", old.stats.elements, old.stats.rounds, old.log);
    assert_eq!((old.stats.rounds, old.stats.elements), (14, 23_003));
    assert_eq!(g.mesh, old.mesh, "the same mesh with the cure on");
    assert_eq!((g.stats.peeled_inverted, g.stats.relaxed), (0, 0));
}

/// Release: SR1524's floor-filleted enclosure at h 4 quarter 2 (refused ElementInverted after 307 s before the cure).
#[test]
#[ignore = "release: the floor-filleted enclosure, about 130,000 T10"]
fn the_floor_filleted_enclosure_meshes() {
    let t = std::time::Instant::now();
    let b = cup();
    let g = mesh(&b, 4.0, &q2(), volmesh_core::MAX_ROUNDS, true).unwrap_or_else(|e| panic!("{e}"));
    let st = &g.stats;
    println!(
        "enclosure: {} T10, {} rounds, {:.1} s, peeled for inversion {}, relaxed {} (at most {:.5} mm, {:.3} %), volume rel {:.2e}, log {:?}",
        st.elements, st.rounds, t.elapsed().as_secs_f64(), st.peeled_inverted, st.relaxed, st.relax_max, 100.0 * st.relax_share, (st.volume - st.body_volume).abs() / st.body_volume, g.log
    );
    assert!(st.relax_share <= RELAX_MAX_SHARE);
}

/// SR1524's enclosure (docs/dev/evidence/wave36-seat/vugshell/probe-harness-main.rs.txt `cup`): the 80 x 50 x 30 R 5
/// box, the R 3 pocket 28 deep, the 1 mm lip, the floor's eight edges filleted r 1.
fn cup() -> brep_core::Brep {
    use std::f64::consts::FRAC_PI_2;
    let ln = |a: (f64, f64), b: (f64, f64), k: u32| PEdge::Line { from: Vec2::new(a.0, a.1), to: Vec2::new(b.0, b.1), src: EntityId(k) };
    let rrect = |x0: f64, y0: f64, x1: f64, y1: f64, r: f64, base: u32| {
        let arc = |cx: f64, cy: f64, st: f64, k: u32| PEdge::Arc { arc: geom_core::Arc2 { centre: Vec2::new(cx, cy), radius: r, start: st, sweep: FRAC_PI_2 }, src: EntityId(base + k) };
        let edges = vec![
            ln((x0 + r, y0), (x1 - r, y0), base), arc(x1 - r, y0 + r, -FRAC_PI_2, 1),
            ln((x1, y0 + r), (x1, y1 - r), base + 2), arc(x1 - r, y1 - r, 0.0, 3),
            ln((x1 - r, y1), (x0 + r, y1), base + 4), arc(x0 + r, y1 - r, FRAC_PI_2, 5),
            ln((x0, y1 - r), (x0, y0 + r), base + 6), arc(x0 + r, y0 + r, PI, 7),
        ];
        PLoop { edges, area: (x1 - x0) * (y1 - y0) - (4.0 - PI) * r * r }
    };
    let rev = |l: PLoop| {
        let edges = l.edges.iter().rev().map(|e| match e {
            PEdge::Line { from, to, src } => PEdge::Line { from: *to, to: *from, src: *src },
            PEdge::Arc { arc, src } => PEdge::Arc { arc: geom_core::Arc2 { start: arc.start + arc.sweep, sweep: -arc.sweep, ..*arc }, src: *src },
        }).collect();
        PLoop { edges, area: -l.area }
    };
    let ext = |p: Profile, z0: f64, len: f64| brep_core::extrude(&p, &brep_core::Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), if len > 0.0 { Vec3::Z } else { -Vec3::Z }, len.abs(), T).unwrap();
    let bx = ext(Profile { outer: rrect(0.0, 0.0, 80.0, 50.0, 5.0, 0), holes: vec![] }, 0.0, 30.0);
    let pk = ext(Profile { outer: rrect(2.0, 2.0, 78.0, 48.0, 3.0, 10), holes: vec![] }, 30.0, -28.0);
    let lip = ext(Profile { outer: rrect(1.0, 1.0, 79.0, 49.0, 4.0, 20), holes: vec![rev(rrect(2.0, 2.0, 78.0, 48.0, 3.0, 30))] }, 30.0, 3.0);
    let b = brep_core::union(&brep_core::difference(&bx, &pk, T).unwrap(), &lip, T).unwrap();
    let es: Vec<brep_core::Id> = b.edges.iter().filter(|e| {
        let m = e.curve.point(0.5 * (e.t0 + e.t1));
        [b.vertices[e.v[0] as usize].p, b.vertices[e.v[1] as usize].p, m].iter().all(|p| (p.z - 2.0).abs() < 1e-9)
    }).map(|e| e.id).collect();
    assert_eq!(es.len(), 8);
    brep_core::fillet(&b, &es, 1.0, T).unwrap()
}

/// Release: SR1554's smallest body, the L 80 mm long with 2 mm walls, refused ElementInverted after 33 s before the cure.
#[test]
#[ignore = "release: the L 80 mm long, about 30,000 T10"]
fn the_l_80_mm_long_meshes() {
    let b = l_fillet(2.0, 1.0, 80.0);
    let t = std::time::Instant::now();
    let g = mesh(&b, 4.0, &q2(), volmesh_core::MAX_ROUNDS, true).unwrap_or_else(|e| panic!("{e}"));
    let st = &g.stats;
    println!(
        "L 80: {} T10, {} rounds, {:.1} s, peeled for inversion {}, relaxed {} (at most {:.5} mm, {:.3} %), volume rel {:.2e}",
        st.elements, st.rounds, t.elapsed().as_secs_f64(), st.peeled_inverted, st.relaxed, st.relax_max, 100.0 * st.relax_share, (st.volume - st.body_volume).abs() / st.body_volume
    );
}

/// VOLMESH-PLATE-Q2 (LEDGER SR1567): tests/lift.rs's property on the heavy meshes, against the figures before the lift
/// (de3e3961e), then MEND (LEDGER SR1618, SR1619) against that (`bodies::mended`). VOLMESH-UNTANGLE-FLOOR is closed for the
/// shaft and the L 80, 5.0 degrees -> 9; the filleted enclosure reached 6.30 and, with six points put where its own vertices had no
/// better place (SR1672, call after mend), 8.38; with its neighbours making room (EASE, SR1714) 9. A
/// folded flap peeled settles the shaft's round 1: 14 rounds -> 1 at h 4, 5 -> 3 at h 3.
#[test]
#[ignore = "release: the shaft three times, the L 80 and the enclosure, each meshed twice"]
fn the_lift_and_the_mend_keep_every_heavy_mesh() {
    let q4 = SizeField { per_quarter_turn: Some(4), ..q2() };
    let cases = [
        ("shaft h 4 q 2", revolved_shaft(), 4.0, q2(), (23_003, 14, 5.002324), 0xcc65d6c6e4d94a2a_u64, 0xb5987041b5d82c8c_u64),
        ("shaft h 3 q 2", revolved_shaft(), 3.0, q2(), (19_059, 5, 5.000450), 0x44dd644230c338c9, 0xc03a05a228ceefa1),
        ("shaft h 3 q 4", revolved_shaft(), 3.0, q4, (53_489, 2, 10.023748), 0xce0fcd9bea9786d8, 0xce0fcd9bea9786d8),
        ("L 80", l_fillet(2.0, 1.0, 80.0), 4.0, q2(), (29_528, 10, 5.004258), 0x55787c8df1e798e6, 0x0d17b586823d6cbd),
        ("bar minus r 2 q 4", bodies::bar_hole(), 5.0, SizeField { per_quarter_turn: Some(4), faces: vec![], grade: 1.3 }, (50_923, 1, 5.010500), 0x1afe357e4cf18e5a, 0xbaf57621a0a0aa26),
        ("filleted enclosure", cup(), 4.0, q2(), (132_610, 11, 5.000182), 0x7e59369166a045fb, 0x8423f29001abf30a),
    ];
    let mut got = Vec::new();
    for (name, b, h, f, (t10, rounds, least), lifted, mended) in cases {
        let p = MeshParams { h, max_elements: 2_000_000 };
        let (old, new) = bodies::mended(name, &b, &p, &f);
        assert_eq!((old.stats.elements, old.stats.rounds), (t10, rounds), "{name}: the counts before the lift");
        assert!(old.stats.min_dihedral_deg >= least - 1e-6, "{name}: {} under {least}", old.stats.min_dihedral_deg);
        assert_eq!(bodies::digest(&old.mesh), lifted, "{name}: the lifted mesh, pinned");
        bodies::inside_the_range_said(name, &b, &p, &f, new.stats.elements);
        assert!(new.stats.min_dihedral_deg >= volmesh_core::BAND_DIHEDRAL_DEG, "{name}: {}", new.stats.min_dihedral_deg);
        assert!(new.mesh.folded().is_none(), "{name}: {:?}", new.mesh.folded());
        assert!(name != "filleted enclosure" || new.stats.elements == 132_633, "{name}: {}", new.stats.elements);
        got.push((name, bodies::digest(&new.mesh), mended));
    }
    println!("{got:#018x?}");
    assert!(got.iter().all(|g| g.1 == g.2), "the mended meshes, pinned");
}
