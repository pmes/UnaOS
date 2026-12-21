//! VOLMESH-FORECAST (LEDGER SR1542): what a general mesh will cost, said before its first round, and the refusal a
//! person can act on.
//!
//! `general_forecast` runs the road's own set-up, ONE surface mesh and the protection check, puts the walls it finds in
//! the field, then the a-priori estimate. An estimate, never a promise: its ratio to the real count is pinned below over
//! the eleven pinned meshes of tests/quadric.rs (and, in the evidence, the three SR1520 parts).

mod bodies;
mod common;
use bodies::*;
use std::time::Instant;
use volmesh_core::{MeshParams, Refusal, SizeField, general_forecast, mesh_general};

fn q(n: u32) -> SizeField {
    SizeField { per_quarter_turn: Some(n), faces: vec![], grade: 1.3 }
}

/// tests/quadric.rs's eleven, the same far fields and fields.
fn eleven() -> Vec<(&'static str, brep_core::Brep, f64, SizeField)> {
    vec![
        ("bar", bar(), 5.0, SizeField::new()),
        ("plate minus r5", plate_hole(), 5.0, q(4)),
        ("Kirsch quarter t5", kirsch_quarter(5.0), 10.0, q(4)),
        ("L bracket", bracket(), 5.0, SizeField::new()),
        ("boss r5", boss(), 5.0, q(4)),
        ("fillet r3", filleted(), 5.0, q(4)),
        ("round pocket r5", round_pocket(), 5.0, q(4)),
        ("square pocket", square_pocket(), 5.0, SizeField::new()),
        ("thin 20x10x1", thin(), 5.0, SizeField::new()),
        ("plate minus r5 q2", plate_hole(), 5.0, q(2)),
        ("plate minus r5 q8", plate_hole(), 5.0, q(8)),
    ]
}

/// Measured over the eleven (dev and release alike: the counts are bit for bit): the forecast over the real count.
/// Measured 0.489 (round pocket) .. 0.881 (fillet r3) here; on the SR1520 parts 1.16 .. 1.94 (the evidence's
/// forecast-parts.txt): the faces say "about N/2 to 2N" (doc_core `FORECAST_SPREAD`).
const PIN_RATIO: (f64, f64) = (0.45, 0.95);

#[test]
fn the_forecast_is_about_the_real_count() {
    let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
    for (name, b, h, f) in eleven() {
        let p = MeshParams { h, max_elements: 2_000_000 };
        let t = Instant::now();
        let fc = general_forecast(&b, &p, &f, T).unwrap();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let g = mesh_general(&b, &p, &f, T).unwrap();
        let r = fc.elements as f64 / g.stats.elements as f64;
        lo = lo.min(r);
        hi = hi.max(r);
        println!("{name}: forecast {} / real {} = {r:.3} ({ms:.0} ms); walls {:?}", fc.elements, g.stats.elements, fc.walls.iter().map(|w| (w.gap, w.h)).collect::<Vec<_>>());
    }
    println!("ratio {lo:.3} .. {hi:.3}");
    assert!(lo >= PIN_RATIO.0 && hi <= PIN_RATIO.1, "ratio {lo} .. {hi}");
}

/// A wall the forecast reads names both faces by their durable words, how thick, where, and the size it needs; past the
/// limit it refuses BEFORE any round, with the count it would take.
#[test]
fn a_thin_wall_past_the_limit_is_refused_by_name_before_meshing() {
    let rib = brep_core::union(&boxb(0.0, 0.0, 0.0, 20.0, 20.0, 1.0), &boxb(0.0, 9.5, 1.0, 20.0, 10.5, 9.0), T).unwrap();
    let field = SizeField { per_quarter_turn: None, faces: vec![], grade: 1.6 };
    let fc = general_forecast(&rib, &MeshParams { h: 2.3, max_elements: 400_000 }, &field, T).unwrap();
    let w = &fc.walls[0];
    println!("forecast {} elements; thinnest {:?}", fc.elements, w);
    assert!((w.gap - 1.0).abs() <= 1e-9, "the rib and the plate are 1 mm: {}", w.gap);
    assert!(w.faces.iter().all(|f| f.starts_with('[')), "durable words: {:?}", w.faces);
    // The plate's top is split in two by the rib: its word names both pieces, and says so.
    assert!(w.faces.iter().any(|f| f.ends_with("(one of the 2 faces that word names)")), "{:?}", w.faces);
    let r = general_forecast(&rib, &MeshParams { h: 2.3, max_elements: 500 }, &field, T);
    let Err(e @ Refusal::ThinWall { .. }) = &r else { panic!("{r:?}") };
    let words = e.to_string();
    println!("{words}");
    assert!(words.contains("is 1.000 mm thick at (") && words.contains("elements of at most 1.500 mm") && words.contains("past the limit of 500"), "{words}");
    assert!(words.contains(&w.faces[0]) && words.contains(&w.faces[1]), "{words}");
}
