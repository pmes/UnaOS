// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-PEAK-ESTIMATE (LEDGER SR1421 / SR1429): how far a study's peak can be trusted (fea_core `peak_trust`), on the
//! benchmark fixtures, each level and its companion (the same study at twice the element size and half the segments per
//! quarter turn) meshed here.
//!
//! * COVERAGE, asserted at exactly these levels, against the peak's true relative error: Lamé h 5 and 2.5 (the exact
//!   233.33 MPa), Kirsch h 10 (Heywood's 303.2 MPa, a fit good to about 1 %) and h 5 (`#[ignore]`: over 60 s in the dev
//!   profile), the lug h 5 and 2.5 (its own h 1.25 / 16 level, 302.425 MPa, measured in release, pinned, not re-solved:
//!   104,505 DOF). At each the estimate E = max(A, C) and the fact D are at or above the true error.
//!   NOT CLAIMED (the measured misses, docs/dev/evidence/wave36-seat/feapeak/): Kirsch h 20 under C (11.2 % against
//!   16.5 %; no coarser companion exists there), Lamé h 1.25 under A and under D (0.067 % against 0.163 %), Lamé h 2.5
//!   under A (0.101 % against 0.230 %, asserted below only through E, which C carries).
//! * THE INSIDE-CORNER RULE: no curved wall fires at the coarsest arcs the mesher makes (2 per quarter turn), the sharp
//!   L-bracket fires at its corner and the same bracket with the corner rounded fires nothing; solved, the sharp one is
//!   said in words with no number.
//! * THE CLAMP: the cantilever's peak at its held face is said in words.
//! * THE SMALL LOAD (SR1442): a chamfered plate's 1.13 mm² face under pressure, below one element's face, is said in
//!   words with no number.
//! * THE GROWTH RULE on the L-bracket's three measured peaks (pinned: its h 1.25 level ran the machine out of memory) and
//!   on the three convergent fixtures' measured peaks.
//! * THE WORDS: every figure rounded the way its sentence reads.

mod bench;

use std::f64::consts::{FRAC_PI_2, PI};
use std::time::Instant;

use bench::{T, circle, iso_fixture, lines, name_where, quarter_annulus, quarter_plate};
use fea_core::{
    Check, Companion, GROWS_P, INSIDE_CORNER_DEG, Level, Load, PeakTrust, Singular, Study, StudyResult, Support, Unchecked, VolMesh,
    grows, inside_edges, peak_trust, run,
};
use geom_core::{Arc2, Vec2, Vec3};
use sketch_core::{Edge, EntityId, Loop, Profile};
use volmesh_core::{Frame, MeshParams, SizeField, Sweep};

/// Lamé's exact peak von Mises at the bore (ri 10, ro 20, p 100, open ends): sqrt(3) p ro² / (ro² − ri²) with the
/// axial stress zero: σ_r −100, σ_θ 166.67, von Mises sqrt(σ_r² − σ_r σ_θ + σ_θ²) = 233.33 MPa.
const LAME_EXACT: f64 = 233.333_333_333_333_3;
/// Heywood's gross Kt 3.032 for d / W 0.1 times the nominal 100 MPa (SR1333's reference; a fit, about ±1 %).
const KIRSCH_HEYWOOD: f64 = 303.2;
/// The lug's own h 1.25 / 16 level (104,505 DOF, 45.9 s solve in release; FEA-PEAK-ESTIMATE measure step), pinned.
const LUG_FINEST: f64 = 302.425;

fn sized(p: &Profile, length: f64, h: f64, q: Option<u32>) -> VolMesh {
    let sw = Sweep::Extrude { profile: p, frame: Frame::WORLD, dir: Vec3::Z, length };
    let f = SizeField { per_quarter_turn: q, faces: vec![], grade: volmesh_core::DEFAULT_GRADE };
    volmesh_core::mesh_sweep_sized(&sw, &MeshParams { h, max_elements: 2_000_000 }, &f, T).expect("mesh").mesh
}

fn lug() -> Profile {
    Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * PI, 4)] }
}

/// The L-bracket: arms 10 wide, 60 long, extruded 10; the inside corner at (10, 10), sharp (`round` None) or rounded
/// with radius `round`.
fn bracket(round: Option<f64>) -> Profile {
    let p = |x: f64, y: f64| Vec2::new(x, y);
    let l = |a: Vec2, b: Vec2, i: u32| Edge::Line { from: a, to: b, src: EntityId(i) };
    let mut edges = vec![l(p(0.0, 0.0), p(60.0, 0.0), 0), l(p(60.0, 0.0), p(60.0, 10.0), 1)];
    let mut area = 1100.0;
    match round {
        None => {
            edges.push(l(p(60.0, 10.0), p(10.0, 10.0), 2));
            edges.push(l(p(10.0, 10.0), p(10.0, 60.0), 3));
        }
        Some(r) => {
            edges.push(l(p(60.0, 10.0), p(10.0 + r, 10.0), 2));
            let arc = Arc2 { centre: p(10.0 + r, 10.0 + r), radius: r, start: -FRAC_PI_2, sweep: -FRAC_PI_2 };
            edges.push(Edge::Arc { arc, src: EntityId(6) });
            edges.push(l(p(10.0, 10.0 + r), p(10.0, 60.0), 3));
            area += r * r - PI * r * r / 4.0;
        }
    }
    edges.push(l(p(10.0, 60.0), p(0.0, 60.0), 4));
    edges.push(l(p(0.0, 60.0), p(0.0, 0.0), 5));
    Profile { outer: Loop { edges, area }, holes: vec![] }
}

/// The round-hole bar's body (doc_core tests/study_round.rs's, built directly): 10 x 10 x 100, a round hole r 5 through
/// it along y at z 50, by brep_core's boolean (the general road).
fn hole_body() -> volmesh_core::brep_core::Brep {
    use volmesh_core::brep_core;
    let bar = Profile { outer: lines(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]), holes: vec![] };
    let b = brep_core::extrude(&bar, &Frame::WORLD, Vec3::Z, 100.0, T).unwrap();
    let f = Frame { o: Vec3::new(0.0, 11.0, 0.0), x: Vec3::X, y: Vec3::Z, z: Vec3::new(0.0, -1.0, 0.0) };
    let disc = Profile { outer: circle(5.0, 50.0, 2.0, 2.0 * PI, 9), holes: vec![] };
    let c = brep_core::extrude(&disc, &f, Vec3::new(0.0, -1.0, 0.0), 12.0, T).unwrap();
    brep_core::difference(&b, &c, T).unwrap()
}

fn mesh_of(case: &str, h: f64, q: u32) -> VolMesh {
    match case {
        "lame" => sized(&quarter_annulus(10.0, 20.0), 10.0, h, Some(q)),
        "kirsch" => sized(&quarter_plate(), 2.0, h, Some(q)),
        "lug" => sized(&lug(), 2.0, h, Some(q)),
        "cant" => sized(&bench::rect(10.0, 10.0), 100.0, h, None),
        "bracket" => sized(&bracket(None), 10.0, h, None),
        "rounded" => sized(&bracket(Some(5.0)), 10.0, h, Some(q)),
        "hole" => {
            let f = SizeField { per_quarter_turn: Some(q), faces: vec![], grade: 1.6 };
            volmesh_core::mesh_general(&hole_body(), &MeshParams { h, max_elements: 2_000_000 }, &f, T).expect("mesh").mesh
        }
        _ => unreachable!(),
    }
}

fn study<'a>(case: &str, m: &'a VolMesh, mat: &'a material_core::Material) -> Study<'a> {
    let mut s = Study::new(m, mat, T);
    let roll = |m: &VolMesh| {
        vec![
            Support::Roller { face: name_where(m, |x| x.x.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.y.abs() <= 1e-9) },
            Support::Roller { face: name_where(m, |x| x.z.abs() <= 1e-9) },
        ]
    };
    match case {
        "lame" => {
            s.supports = roll(m);
            s.loads = vec![Load::Pressure { face: name_where(m, |x| (x.x.hypot(x.y) - 10.0).abs() <= 1e-9), p: 100.0 }];
        }
        "kirsch" => {
            s.supports = roll(m);
            s.loads = vec![Load::Force { face: name_where(m, |x| (x.x - 100.0).abs() <= 1e-9), total: Vec3::new(100.0 * 100.0 * 2.0, 0.0, 0.0) }];
        }
        "lug" => {
            s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
            let hole = name_where(m, |x| ((x.x - 10.0).hypot(x.y - 10.0) - 5.0).abs() <= 1e-6);
            s.loads = vec![Load::Bearing { face: hole, total: Vec3::new(-2000.0, 0.0, 0.0) }];
        }
        "cant" => {
            s.supports = vec![Support::Fixed { face: name_where(m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(m, |x| x.z == 100.0), total: Vec3::new(0.0, -100.0, 0.0) }];
        }
        "bracket" => {
            s.supports = vec![Support::Fixed { face: name_where(m, |x| x.y == 60.0) }];
            s.loads = vec![Load::Force { face: name_where(m, |x| x.x == 60.0), total: Vec3::new(0.0, -100.0, 0.0) }];
        }
        _ => unreachable!(),
    }
    s
}

fn solved(label: &str, s: &Study) -> StudyResult {
    let t = Instant::now();
    let r = run(s).expect("solve");
    println!("  {label}: {} DOF, size {:.6} mm, peak {:.4} MPa, {:.2} s", r.cost.dofs, r.size, r.worst.von_mises, t.elapsed().as_secs_f64());
    r
}

/// One level and its companion: the PeakTrust, with the true relative error asserted covered by E and by D.
fn covered(case: &str, (h, q): (f64, u32), truth: f64) -> PeakTrust {
    let mat = iso_fixture();
    let t = Instant::now();
    let (mf, mc) = (mesh_of(case, h, q), mesh_of(case, 2.0 * h, q / 2));
    let (sf, sc) = (study(case, &mf, &mat), study(case, &mc, &mat));
    let rf = solved(&format!("{case} h {h} q {q}"), &sf);
    let rc = solved(&format!("{case} h {} q {}", 2.0 * h, q / 2), &sc);
    let pt = peak_trust(Level { study: &sf, result: &rf }, Companion::Coarse { coarse: Level { study: &sc, result: &rc }, third: None });
    let err = (rf.worst.von_mises - truth).abs() / truth;
    let Check::Done { changed, richardson, estimate, ratio, .. } = pt.check else { panic!("{case} h {h}: {:?}", pt.check) };
    println!(
        "| {case} | {h} / {q} | {:.4} | {:.4} % | A {:.4} % | C {:.4} % | D {:.4} % | E {:.4} % | r {ratio:.3} | {:.1} s dev-or-release |",
        rf.worst.von_mises,
        err * 100.0,
        richardson * 100.0,
        pt.patch_gap * 100.0,
        changed * 100.0,
        estimate * 100.0,
        t.elapsed().as_secs_f64()
    );
    for s in pt.sentences() {
        println!("    {s}");
    }
    assert_eq!(pt.singular, None, "{case} h {h}: a convergent fixture fires no singular rule");
    assert!(estimate >= err, "{case} h {h}: the estimate E {estimate} covers the true error {err}");
    assert!(changed >= err, "{case} h {h}: the fact D {changed} covers the true error {err}");
    pt
}

#[test]
fn the_estimate_covers_lame_at_h5_and_h2_5() {
    covered("lame", (5.0, 4), LAME_EXACT);
    covered("lame", (2.5, 8), LAME_EXACT);
}

#[test]
fn the_estimate_covers_kirsch_at_h10() {
    covered("kirsch", (10.0, 4), KIRSCH_HEYWOOD);
}

#[test]
#[ignore = "31,941 DOF: over 60 s in the dev profile; release 2.06 s solve (E = A 3.24 % against 1.18 %, measured)"]
fn the_estimate_covers_kirsch_at_h5() {
    covered("kirsch", (5.0, 8), KIRSCH_HEYWOOD);
}

#[test]
fn the_estimate_covers_the_lug_at_h5_and_h2_5() {
    covered("lug", (5.0, 4), LUG_FINEST);
    covered("lug", (2.5, 8), LUG_FINEST);
}

/// The largest interior angle (degrees) at any concave boundary edge from the corner nodes' FLAT facets (each
/// triangle's corner plane): what the quadratic normals are measured against.
fn flat_concave(m: &VolMesh) -> f64 {
    use std::collections::BTreeMap;
    let x = |i: u32| m.nodes[i as usize];
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, b) in m.boundary.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (b.nodes[k], b.nodes[(k + 1) % 3]);
            edges.entry((p.min(q), p.max(q))).or_default().push(ti);
        }
    }
    let n = |t: usize| {
        let b = &m.boundary[t];
        let v = (x(b.nodes[1]) - x(b.nodes[0])).cross(x(b.nodes[2]) - x(b.nodes[0]));
        v * (1.0 / v.mag())
    };
    let mut worst = 180.0f64;
    for (&(p, q), tris) in &edges {
        let [a, b] = tris[..] else { continue };
        let (na, nb) = (n(a), n(b));
        let theta = na.dot(nb).clamp(-1.0, 1.0).acos();
        let third = m.boundary[b].nodes.iter().take(3).copied().find(|&k| k != p && k != q).unwrap();
        if (x(third) - (x(p) + x(q)) * 0.5).dot(na) > 0.0 {
            worst = worst.max((PI + theta).to_degrees());
        }
    }
    worst
}

#[test]
fn the_inside_corner_rule_clears_every_curved_wall_at_the_coarsest_arcs_and_fires_at_the_sharp_corner() {
    println!("| mesh | elements | largest concave angle, quadratic normals | the same, flat facets | edges past 180 + {INSIDE_CORNER_DEG} |");
    for (case, h, q) in [("lame", 10.0, 2), ("kirsch", 20.0, 2), ("lug", 10.0, 2), ("hole", 10.0, 2), ("rounded", 5.0, 2), ("bracket", 5.0, 0)] {
        let m = mesh_of(case, h, q);
        let all = inside_edges(&m, 180.0);
        let worst = all.iter().map(|e| e.degrees).fold(180.0, f64::max);
        let fired = inside_edges(&m, 180.0 + INSIDE_CORNER_DEG);
        println!("| {case} h {h} q {q} | {} | {worst:.3} | {:.3} | {} |", m.tets.len(), flat_concave(&m), fired.len());
        if case == "bracket" {
            assert!(!fired.is_empty(), "the sharp inside corner fires");
            for e in &fired {
                assert!((e.at.x - 10.0).abs() <= 1e-9 && (e.at.y - 10.0).abs() <= 1e-9, "only the corner edge fires: {:?}", e.at);
                assert!((e.degrees - 270.0).abs() <= 1e-6, "the corner reads 270 degrees: {}", e.degrees);
            }
        } else {
            assert!(fired.is_empty(), "{case}: a curved wall or a rounded corner fires nothing ({worst:.3} degrees)");
        }
    }
}

#[test]
fn the_sharp_inside_corner_is_said_in_words_with_no_number() {
    let mat = iso_fixture();
    let (mf, mc) = (mesh_of("bracket", 5.0, 0), mesh_of("bracket", 10.0, 0));
    let (sf, sc) = (study("bracket", &mf, &mat), study("bracket", &mc, &mat));
    let (rf, rc) = (solved("bracket h 5", &sf), solved("bracket h 10", &sc));
    let fine = Level { study: &sf, result: &rf };
    for companion in [Companion::Unchecked(Unchecked::Off), Companion::Coarse { coarse: Level { study: &sc, result: &rc }, third: None }] {
        let pt = peak_trust(fine, companion);
        let words = pt.sentences();
        println!("  {:?}\n    {words:?}", pt.singular);
        assert!(matches!(pt.singular, Some(Singular::InsideCorner { degrees, .. }) if (degrees - 270.0).abs() <= 1e-6));
        assert_eq!(words.len(), 1, "one sentence");
        assert!(words[0].contains("sharp inside corner") && !words[0].chars().any(|c| c.is_ascii_digit()), "no number: {}", words[0]);
    }
}

#[test]
fn the_clamped_root_is_said_in_words_with_no_number() {
    let mat = iso_fixture();
    let m = mesh_of("cant", 10.0, 0);
    let s = study("cant", &m, &mat);
    let r = solved("cantilever h 10", &s);
    let pt = peak_trust(Level { study: &s, result: &r }, Companion::Unchecked(Unchecked::Off));
    let words = pt.sentences();
    println!("    {words:?}");
    assert!(matches!(pt.singular, Some(Singular::Held { .. })));
    assert!(words.len() == 1 && words[0].contains("held face") && !words[0].chars().any(|c| c.is_ascii_digit()));
}

/// The measured peaks (MPa) and sizes (V / N)^(1/3) (mm) of three levels each, finest first (FEA-PEAK-ESTIMATE measure
/// step, release; the sizes from the same meshes). The L-bracket's h 1.25 level ran the machine out of memory: these
/// are pinned, never re-solved here.
const BRACKET: [(f64, f64); 3] = [(58.09, S_BRACKET[0]), (40.45, S_BRACKET[1]), (34.26, S_BRACKET[2])];
const S_BRACKET: [f64; 3] = [1.081_328_901_455, 2.110_582_216_317, 4.367_902_323_681];
const LAME: [(f64, f64); 3] = [(233.870, S_LAME[0]), (234.549, S_LAME[1]), (247.038, S_LAME[2])];
const S_LAME: [f64; 3] = [1.077_399_603_896, 2.123_695_545_411, 4.030_240_035_872];
const KIRSCH: [(f64, f64); 3] = [(306.768, S_KIRSCH[0]), (291.852, S_KIRSCH[1]), (253.169, S_KIRSCH[2])];
const S_KIRSCH: [f64; 3] = [1.568_524_021_854, 2.479_314_260_387, 3.795_193_120_080];
const LUG: [(f64, f64); 3] = [(302.331, S_LUG[0]), (298.587, S_LUG[1]), (268.894, S_LUG[2])];
const S_LUG: [f64; 3] = [0.923_257_868_505, 1.341_046_969_053, 1.975_368_749_875];

#[test]
fn the_growth_rule_fires_on_the_bracket_and_on_no_convergent_fixture() {
    for (label, l) in [("bracket", BRACKET), ("lame", LAME), ("kirsch", KIRSCH), ("lug", LUG)] {
        let g = grows(l[0], l[1], l[2]);
        let p = fea_core::observed_rate(l[0], l[1], l[2]).unwrap();
        println!("| {label} | observed p {p:.3} | {g:?} |");
        assert_eq!(g.is_some(), label == "bracket", "{label}: p {p} against {GROWS_P}");
    }
}

#[test]
fn every_figure_is_rounded_the_way_its_sentence_reads() {
    assert_eq!(fea_core::peak::percent(0.018_341, true), "1.84 %", "within: up");
    assert_eq!(fea_core::peak::percent(0.018_341, false), "1.83 %", "changed by: nearest");
    assert_eq!(fea_core::peak::percent(0.0183, true), "1.83 %", "an exact figure stays");
    assert_eq!(fea_core::peak::percent(0.1121, true), "11.3 %");
    let base = PeakTrust { peak: 300.0, at: Vec3::ZERO, patch_gap: 0.018_341, singular: None, thin_edge: None, check: Check::Unchecked(Unchecked::Off), moved: None, folded: None };
    let done = PeakTrust {
        check: Check::Done { coarse_peak: 290.0, ratio: 1.9871, changed: 0.033_333, richardson: 0.0111, p: 2.0, estimate: 0.018_341, rate: None },
        ..base.clone()
    };
    assert_eq!(
        done.sentences(),
        vec![
            "the recovered and reported peaks agree within 1.84 % on the elements around the peak",
            "the peak changed by 3.33 % from a coarser mesh whose elements are on average 1.99 times as large",
            "the peak is estimated to be within 1.84 % of the converged value",
        ]
    );
    for (u, said) in [
        (Unchecked::Off, "the peak was not checked on a coarser mesh: the automatic check is off; ask for the check"),
        (
            Unchecked::Larger { dofs: Some(23_001), limit: 20_000 },
            "the peak was not checked on a coarser mesh: that mesh has 23001 degrees of freedom, past the automatic limit of 20000; ask for the check",
        ),
        (Unchecked::Stopped, "the check of the peak on a coarser mesh was stopped; the study's result stands"),
    ] {
        let pt = PeakTrust { check: Check::Unchecked(u), ..base.clone() };
        assert_eq!(pt.sentences()[1], said);
    }
    for s in done.sentences().iter().chain(base.sentences().iter()) {
        assert!(!s.contains("at most") && !s.contains("bound") && !s.contains("accurate"), "{s}");
    }
}


/// FEA-PEAK-ESTIMATE (SR1442): THE SMALL-LOAD RULE. A plate 10 x 10 x 2 with its corner (10, 10) chamfered by a 0.4 mm
/// leg (a face 0.566 x 2 = 1.13 mm²), fixed at x = 0, 200 MPa on the chamfer, at h 5: the face is below one element's
/// face (size² 1.92 mm²) and the peak (159.88 MPa) sits on it: one sentence, no number. Measured in release on the same
/// fixture, the peak does not settle: 159.88, 161.81, 161.88, 183.49 MPa at h 5, 2.5, 1.25, 0.625 (594 to 58,887 DOF),
/// the patch gap above 250 % at every level; from h 2.5 the face spans an element and the rule no longer fires (the
/// patch gap then says how far the peak is from resolved).
#[test]
fn a_load_on_a_face_smaller_than_one_element_is_said_in_words_with_no_number() {
    let mat = iso_fixture();
    let m = sized(&Profile { outer: lines(&[(0.0, 0.0), (10.0, 0.0), (10.0, 9.6), (9.6, 10.0), (0.0, 10.0)]), holes: vec![] }, 2.0, 5.0, None);
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x == 0.0) }];
    s.loads = vec![Load::Pressure { face: name_where(&m, |x| (x.x + x.y - 19.6).abs() <= 1e-9), p: 200.0 }];
    let r = solved("chamfered pad h 5", &s);
    let pt = peak_trust(Level { study: &s, result: &r }, Companion::Unchecked(Unchecked::Off));
    let words = pt.sentences();
    println!("  {:?} size² {:.3}\n    {words:?}", pt.singular, r.size * r.size);
    let Some(Singular::SmallLoad { area, .. }) = pt.singular else { panic!("the small-load rule fires: {:?}", pt.singular) };
    assert!((area - 0.4 * 2f64.sqrt() * 2.0).abs() <= 1e-9 && area < r.size * r.size, "the face {area} mm² is below one element's");
    assert!(!r.worst.on_support, "not the held face's flag");
    assert_eq!(words.len(), 1);
    assert!(words[0].starts_with("the highest stress is under a load on a face smaller than one element") && !words[0].chars().any(|c| c.is_ascii_digit()), "{}", words[0]);
}

/// VOLMESH-CURVED-JACOBIAN-FLOOR (LEDGER SR1619): a mesh that holds a folded element says how many, how far and where, and a
/// peak ON it is given no figure. The r 5 boss at 2 a quarter turn kept one (a flap on the boss's seam) halfway up the boss;
/// SEAM-FLAP (SR1672) cures it by a point under it, so it is meshed here with the points off. FEA-ROUND-FACE-STRESS (SR1657) then reads
/// the highest stress at the boss's root, where it stands, and no longer on the element; the element is still said, and a peak that IS on
/// it has no figure.
#[test]
fn a_folded_element_is_said_and_a_peak_on_it_earns_no_figure() {
    use volmesh_core::brep_core;
    let up = |p: &Profile, z0: f64, z1: f64| brep_core::extrude(p, &Frame::WORLD.moved(Vec3::new(0.0, 0.0, z0)), Vec3::Z, z1 - z0, T).unwrap();
    let c = [(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)];
    let edges = (0..4).map(|i| Edge::Line { from: Vec2::new(c[i].0, c[i].1), to: Vec2::new(c[(i + 1) % 4].0, c[(i + 1) % 4].1), src: EntityId(i as u32) }).collect();
    let plate = up(&Profile { outer: Loop { edges, area: 1200.0 }, holes: vec![] }, 0.0, 10.0);
    let arc = Arc2 { centre: Vec2::new(20.0, 15.0), radius: 5.0, start: 0.0, sweep: 2.0 * PI };
    let boss = up(&Profile { outer: Loop { edges: vec![Edge::Arc { arc, src: EntityId(0) }], area: 25.0 * PI }, holes: vec![] }, 5.0, 20.0);
    let body = brep_core::union(&plate, &boss, T).unwrap();
    let field = SizeField { per_quarter_turn: Some(2), faces: vec![], grade: 1.3 };
    let opts = volmesh_core::GeneralOptions { points: false, ..volmesh_core::GeneralOptions::default() };
    let m = volmesh_core::mesh_general_watched(&body, &MeshParams { h: 5.0, max_elements: 100_000 }, &field, opts, T, &mut |_| true).unwrap().mesh;
    let f = m.folded().expect("one folded element");
    let mat = bench::s235();
    let mut s = Study::new(&m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z.abs() < 1e-9) }];
    s.loads = vec![Load::Force { face: name_where(&m, |x| (x.z - 20.0).abs() < 1e-9), total: Vec3::new(100.0, 0.0, 0.0) }];
    let r = run(&s).unwrap();
    let said = peak_trust(Level { study: &s, result: &r }, Companion::Unchecked(Unchecked::Off)).sentences();
    println!("peak {:.4} at {:?}: {said:#?}", r.worst.von_mises, r.worst.point);
    let first = format!("1 element is folded by the round face it lies on, the worst to {:.3} of its flat shape (0.1 wanted) at (", f.least);
    assert!(said[0].starts_with(&first) && said[0].ends_with("the stress there is not reliable"), "{}", said[0]);
    assert!((r.worst.point.z - 10.0).abs() < 1.5 && (r.worst.point - f.at).mag() > 5.0, "the highest stress is at the boss's root");
    assert!(said[1].starts_with("the highest stress is at a sharp inside corner") && said.len() == 2, "{said:?}");
    let mut on = r.clone();
    on.worst.node = (0..m.nodes.len()).min_by(|&a, &b| m.nodes[a].dist(f.at).total_cmp(&m.nodes[b].dist(f.at))).unwrap();
    on.worst.point = m.nodes[on.worst.node];
    let said = peak_trust(Level { study: &s, result: &on }, Companion::Unchecked(Unchecked::Off)).sentences();
    println!("were it there: {said:#?}");
    assert!(said[0].starts_with(&first) && said[1].starts_with("the highest stress is on a folded element") && said.len() == 2 && !said.iter().any(|x| x.contains('%')), "{said:?}");
}
