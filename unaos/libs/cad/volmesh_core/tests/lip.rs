//! VOLMESH-LIP (LEDGER SR1565): a surface whose faces keep asking their shared edges for one more node (a long lip on a
//! wall) settles by freezing the chains at the reconciliation cap, says how many boundary splits it withheld, and is held
//! to the 9-degree band or refused by name. Measured (docs/dev/evidence/wave36-seat/vugmesh/sr1565.md): the wall 320 long
//! at h 4 was NotConforming in round 1 after 17 reconciliations. Every mesh also passes tests/bodies `verify` (closed-form
//! areas, conformity, positive Jacobians). The stretch solved on such a mesh: fea_core tests/lip.rs.

mod bodies;
mod common;
use bodies::*;
use volmesh_core::{BAND_DIHEDRAL_DEG, GeneralMesh, GeneralOptions, MAX_RECONCILE, MeshParams, Refusal, SizeField, mesh_general_watched};

/// The lip wall `l` long at `h` and the study's grade 1.6, the chains frozen after `cap` reconciliations.
fn mesh(l: f64, h: f64, cap: u32) -> Result<GeneralMesh, Refusal> {
    mesh_with(l, h, cap, true)
}

fn mesh_with(l: f64, h: f64, cap: u32, mend: bool) -> Result<GeneralMesh, Refusal> {
    let field = SizeField { per_quarter_turn: None, faces: vec![], grade: 1.6 };
    let opts = GeneralOptions { max_reconcile: cap, mend, ..GeneralOptions::default() };
    mesh_general_watched(&lip_wall(l), &MeshParams { h, max_elements: 2_000_000 }, &field, opts, T, &mut |_| true)
}

fn holds(name: &str, l: f64, g: &GeneralMesh) {
    verify(name, &lip_wall(l), g);
    println!("{name}: reconcile {}, frozen {}; {}", g.stats.reconcile, g.stats.frozen, g.stats);
    assert!(((g.stats.volume - 39.0 * l) / (39.0 * l)).abs() < 1e-12, "{name}: volume {}", g.stats.volume);
}

/// Forced to freeze after 3 reconciliations the 20 mm wall meshes, conforms, and says what it withheld; left to the
/// default cap it settles by itself, withholds nothing and says nothing.
#[test]
fn a_frozen_surface_conforms_and_says_what_it_withheld() {
    let g = mesh(20.0, 3.0, 3).unwrap();
    holds("lip wall 20, frozen at 3", 20.0, &g);
    assert_eq!(g.stats.reconcile, 4, "the cap plus the one whose nodes the frozen pass takes");
    assert!(g.stats.frozen > 0);
    assert!(g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{}", g.stats.min_dihedral_deg);
    let said = format!(", {} boundary splits withheld to settle the surface", g.stats.frozen);
    assert!(g.stats.to_string().ends_with(&said), "{}", g.stats);

    let s = mesh(20.0, 3.0, MAX_RECONCILE).unwrap();
    holds("lip wall 20, settled", 20.0, &s);
    assert!(s.stats.reconcile <= MAX_RECONCILE && s.stats.frozen == 0);
    assert!(!s.stats.to_string().contains("withheld"), "{}", s.stats);
}

/// A frozen mesh with an element under the band is refused by name with the figures, never passed: the 60 mm wall forced
/// to freeze after 2 (its least dihedral 8.99), on the road without mending. MEND (SR1618) lifts that element, so the same
/// wall is meshed now, over the band, and says what it withheld.
#[test]
fn a_frozen_mesh_under_the_band_is_refused() {
    let e = mesh_with(60.0, 3.0, 2, false).unwrap_err();
    println!("{e}");
    let Refusal::FrozenBand { withheld, degrees, .. } = e else { panic!("{e:?}") };
    assert!(withheld > 0 && degrees < BAND_DIHEDRAL_DEG, "{withheld} {degrees}");
    assert!(e.to_string().contains(&format!("only with {withheld} boundary splits withheld")) && e.to_string().contains("under the 9 degrees"), "{e}");
    let g = mesh(60.0, 3.0, 2).unwrap();
    holds("lip wall 60, frozen at 2, mended", 60.0, &g);
    assert!(g.stats.frozen == withheld && g.stats.mended > 0 && g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{}", g.stats);
}

/// THE CLOSED CASE at the road's own cap: the 320 mm wall at h 4, refused in round 1 before SR1565. Its first round
/// freezes; the sizes that round's protection check adds let the later rounds settle by themselves, so the finished mesh
/// withholds nothing.
#[test]
#[ignore = "release: the 320 mm lip wall at h 4, about 40 s"]
fn the_long_lip_wall_meshes() {
    let t0 = std::time::Instant::now();
    let g = mesh(320.0, 4.0, MAX_RECONCILE).unwrap();
    holds("lip wall 320", 320.0, &g);
    println!("{:.1} s, {:?}", t0.elapsed().as_secs_f64(), g.log);
    // SEAM-FLAP (SR1672), old -> new: 62,537 T10 in 18 rounds, 0x1110846989959483 (the mesh with its points off to this day, and the one
    // VOLMESH-OCTREE-BOX, SR1577, kept bit for bit) -> 61,061 in 9.
    assert_eq!((g.stats.elements, g.stats.rounds, g.stats.frozen), (61_061, 9, 0), "the measured mesh");
    assert_eq!(digest(&g.mesh), 0xcd5b77c6cee82a30);
    assert!(g.stats.min_dihedral_deg >= BAND_DIHEDRAL_DEG, "{}", g.stats.min_dihedral_deg);
}
