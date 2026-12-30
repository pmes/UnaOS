// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYFACE (LEDGER SR1445): the result on the model, and the MEASURE conditions on it.
//!
//! * Colours from values in closed form: cividis' nine stops and the linear steps between them; every node's colour
//!   is `ramp((value − lo) / (top − lo))`, on the lug's own field and on a manufactured one (von Mises = x); the
//!   interpolated fill at a triangle's centre is its corners' mean times the light factor.
//! * Pick to value: the reading at a node is that node's von Mises and displacement, to the printed digits; a click
//!   pins it, Escape unpins.
//! * STALE (C8): a result is painted only on the study it ran and on the document text it ran on: another study, or an
//!   edit, paints nothing of it (the free area equals the plain frame's); an undo brings it back.
//! * C1: on the L-bracket no text run, no legend label and no reading carries the raw peak to its printed digits.
//! * C3: the safety sentence on both sides of each band edge.
//! * C5: every text run inside the frame and on its own side of the panel edge, at 960x600 and 640x480.
//! * C6: the deformed scale is said; every legend label carries MPa.
//! * C9: every character of every sentence the core can say has a glyph.

mod study_common;

use doc_core::LoadKind;
use fea_core::{Check, PeakTrust, Singular, Unchecked};
use study_common::*;
use vugface_core::raster;
use vugface_core::study::{self, EstimateFrom, Mode, What};

fn solved(text: &str, size: (u32, u32)) -> F {
    let mut f = open_at(text, size);
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    f
}

#[test]
fn colours_come_from_values_in_closed_form() {
    for (k, c) in study::CIVIDIS.iter().enumerate() {
        assert_eq!(study::ramp(k as f64 / 8.0), *c, "stop {k}");
    }
    let mid = study::ramp(1.0 / 16.0);
    assert_eq!(mid, [9, 44, 95], "half way between the first two stops, rounded per channel");
    assert_eq!(study::ramp(-1.0), study::CIVIDIS[0]);
    assert_eq!(study::ramp(2.0), study::CIVIDIS[8]);
    // The lug's own field.
    let f = solved(&lug(5.0, 4), (960, 600));
    let s = f.v.study.shown.as_ref().unwrap();
    let vm = &s.solved.result.nodal_von_mises;
    assert_eq!(s.top, s.solved.result.worst.von_mises);
    // SR1589: no place named (the clamp's stress is below the hole's), so every line is as it was, to the byte.
    assert!(s.solved.away.is_none() && !s.singular);
    let lines = study::result_lines(&f.v, s);
    assert_eq!(lines[..6], [
        "the recovered and reported peaks agree within 5.54 % on the elements around the peak",
        "the peak changed by 10.1 % from a coarser mesh whose elements are on average 1.48 times as large",
        "the peak is estimated to be within 8.56 % of the converged value",
        "factor of safety 0.7855 against yield 235 MPa (steel-s235, recalled): below 1 by more than the estimate 8.56 %: the part yields at the peak",
        "beyond linear: the stress passes the yield strength 235 MPa; a linear study says nothing past yield",
        "mesh coarser than asked: 1 element edges across on [swept extrude s1l2], [swept extrude s1l1], [swept extrude s1l3], [swept extrude h1], [swept extrude s1l4] (2 wanted)",
    ]);
    assert!(lines.len() == 7 && lines[6].starts_with("6291 degrees of freedom, solved in "));
    for (i, c) in s.colours.iter().enumerate() {
        assert_eq!(*c, study::ramp((vm[i] - s.lo) / (s.top - s.lo)), "node {i}");
    }
    // A part with no place named whose peak is elsewhere on the coarser mesh: one WAS checked, and the sentence says so.
    // Old: "above 1 by more than the patch gap <g> (no coarser mesh was checked): ...".
    let mut moved = (*s).clone();
    assert!(moved.solved.away.is_none());
    moved.solved.peak.check = fea_core::peak::Check::Moved { fine_at: moved.solved.result.worst.point, coarse_at: geom_core::Vec3::ZERO };
    let said = study::result_lines(&f.v, &moved);
    let line = said.iter().find(|x| x.starts_with("factor of safety ")).expect("a factor");
    println!("{line}");
    assert!(line.contains(" (the peak moved on the coarser mesh): the part ") && !line.contains("no coarser mesh"), "{line}");
    // A manufactured field: von Mises = x on the same mesh.
    let mut solved = s.solved.clone();
    let xs: Vec<f64> = solved.mesh.mesh().nodes.iter().map(|p| p.x).collect();
    solved.result.nodal_von_mises = xs.clone();
    solved.result.worst.von_mises = 60.0;
    let m = study::shown_of("t1".into(), String::new(), solved, 0.0).unwrap();
    assert_eq!((m.lo, m.top), (0.0, 60.0));
    for (i, c) in m.colours.iter().enumerate() {
        assert_eq!(*c, study::ramp(xs[i] / 60.0));
    }
    // The interpolated fill: equal depths, the centre pixel's colour is the corners' mix.
    assert_eq!(raster::mix([1.0 / 3.0; 3], [1.0; 3], [[0, 0, 0], [90, 90, 90], [180, 180, 180]]), [90.0, 90.0, 90.0]);
    assert_eq!(raster::mix([0.5, 0.5, 0.0], [1.0, 3.0, 1.0], [[0, 0, 0], [200, 100, 40], [0, 0, 0]]), [150.0, 75.0, 30.0], "perspective-correct: the nearer corner weighs more");
}

#[test]
fn a_reading_at_a_node_is_that_nodes_own_value_and_a_click_pins_it() {
    let mut f = solved(&lug(5.0, 4), (960, 600));
    let s = f.v.study.shown.clone().unwrap();
    let mesh = s.solved.mesh.mesh();
    let idx = s.surface.indices();
    // A corner node on the top face, off the hole.
    let tri = (0..idx.len() / 3).find(|&t| mesh.nodes[idx[t * 3] as usize].z == 2.0 && mesh.nodes[idx[t * 3] as usize].x > 30.0 && mesh.nodes[idx[t * 3] as usize].x < 55.0).unwrap();
    let node = idx[tri * 3] as usize;
    let p = mesh.nodes[node];
    let r = study::result_reading(&f.v, &s, &s.surface, tri as u32, [p.x, p.y, p.z]);
    let u = s.solved.result.displacement[node];
    let mag = (u.x * u.x + u.y * u.y + u.z * u.z).sqrt();
    let want = format!("at ({}, {}, {}) mm: von Mises {} MPa, displacement {} mm", study::num(p.x), study::num(p.y), study::num(p.z), study::num(s.solved.result.nodal_von_mises[node]), study::num(mag));
    println!("{}", r.words);
    assert!(r.words.starts_with(&want), "{}\n{want}", r.words);
    // A click at the node's pixel pins a reading there (within the pixel's reach of the node).
    f.click_point([p.x, p.y, p.z]);
    let pin = f.v.study.pinned.clone().expect("pinned");
    assert!(pin.words.contains("von Mises ") && pin.words.contains(" MPa, displacement ") && pin.words.contains(" mm ["), "{}", pin.words);
    assert!(f.status().iter().any(|s| s.starts_with("pinned at (")), "{:?}", f.status());
    f.key("Escape");
    assert!(f.v.study.pinned.is_none() && f.v.study.open, "Escape unpins first");
}

#[test]
fn a_result_is_never_shown_stale_nor_under_another_study() {
    let two = format!("{}study t2 of=lug h=10 quarter=2\nsupport root2 study=t2 kind=fixed face=[swept extrude s1l2]\nload pin2 study=t2 face=[swept extrude h1] bearing=[-1000 0 0]\n", lug(5.0, 4));
    let mut f = solved(&two, (960, 600));
    let x0 = study::panel_x0(960) as usize;
    let free = |f: &F| -> Vec<u8> {
        let fr = f.frame();
        (0..fr.height as usize).flat_map(|y| fr.rgba[y * fr.width as usize * 4..(y * fr.width as usize + x0) * 4].to_vec()).collect()
    };
    let plain = |f: &F| -> Vec<u8> {
        let mut g = F { m: ground(), v: f.v.clone() };
        g.v.study.shown = None;
        free(&g)
    };
    assert!(study::field(&f.v).is_some() && study::layout(&f.v).bar.is_some());
    // The other study: nothing of t1's result.
    f.row_to("study t1");
    f.key("Right");
    assert!(f.rows()[0].starts_with("study t2"), "{:?}", f.rows());
    assert!(study::field(&f.v).is_none() && study::layout(&f.v).bar.is_none() && study::layout(&f.v).ring.is_none());
    assert_eq!(free(&f), plain(&f), "the free area is the plain frame's");
    f.key("Left");
    assert!(study::is_current(&f.v), "back on t1: its result again");
    // An edit: stale, said, nothing painted; undo brings it back.
    f.row_to("load pin:");
    f.key("Return");
    f.key("Return");
    f.typed("-1500 0 0");
    f.key("Return");
    assert!(!study::is_current(&f.v));
    assert!(f.status().iter().any(|s| s == "the result is out of date: the model or the study changed after it ran; r runs it again"), "{:?}", f.status());
    assert_eq!(free(&f), plain(&f), "nothing of the stale result is painted");
    let (x, y) = f.pixel_of("[extrude cap_end 0 0]");
    f.hover(x, y);
    assert!(study::layout(&f.v).runs.iter().all(|r| !r.text.contains("VON MISES") && !r.text.contains("DISPLACEMENT")), "no figure of the stale result anywhere: {:?}", f.status());
    f.key("u");
    assert!(study::is_current(&f.v), "the same text: current again");
}

#[test]
fn a_singular_peaks_number_appears_nowhere() {
    let mut f = solved(&bracket(), (960, 600));
    let s = f.v.study.shown.clone().unwrap();
    assert!(s.singular);
    let raw = s.solved.result.worst.von_mises;
    let printed = [study::num(raw), format!("{raw:.1}")];
    println!("raw peak {raw}, printed forms {printed:?}; top outside the zone {}", s.top);
    assert!(s.top < raw && s.zone[s.solved.result.worst.node]);
    let l = study::layout(&f.v);
    for r in &l.runs {
        for p in &printed {
            assert!(!r.text.contains(p.as_str()), "{} carries the peak {p}", r.text);
        }
    }
    let labels = study::legend_labels(&s);
    assert!(labels[0].starts_with("above ") && labels.iter().all(|x| x.ends_with(" MPa")), "{labels:?}");
    // SR1589: the figure away from the corner, marked where it is, never the corner's.
    let away = s.solved.away.as_ref().expect("the corner is named");
    let said = format!("PEAK {} MPA AWAY FROM THE PLACES LEFT OUT (BELOW)", study::num(away.settled.worst.von_mises));
    assert!(l.runs.iter().any(|r| r.text == said), "{said}: {:?}", l.runs.iter().map(|r| &r.text).collect::<Vec<_>>());
    assert_eq!(s.top, away.settled.worst.von_mises, "the colours' top is the figure read");
    // A reading inside the zone answers the sentence.
    let mesh = s.solved.mesh.mesh();
    let idx = s.surface.indices();
    let w = s.solved.result.worst.node as u32;
    let tri = (0..idx.len() / 3).find(|&t| idx[t * 3] == w).expect("a surface triangle at the peak node");
    let p = mesh.nodes[w as usize];
    let r = study::result_reading(&f.v, &s, &s.surface, tri as u32, [p.x, p.y, p.z]);
    assert!(r.words.contains("the highest stress is at a sharp inside corner") && !r.words.contains("von Mises"), "{}", r.words);
    // SR1589: the factor and the verdict carry the corner in their own line, and the next says what to do about it.
    let lines = study::result_lines(&f.v, &s);
    lines.iter().for_each(|x| println!("{x}"));
    let corner = "the sharp inside corner between [swept extrude l2] and [swept extrude l3]";
    assert!(lines[0].starts_with("the highest stress is at a sharp inside corner"));
    assert!(lines[1].starts_with(&format!("peak stress {} MPa away from {corner}", study::num(s.top))), "{}", lines[1]);
    let k = lines.iter().position(|x| x.starts_with("factor of safety ")).unwrap();
    assert!(lines[k].contains(&format!(" away from {corner} against yield 235 MPa")) && lines[k].ends_with(": the part, away from those places, does not yield"), "{}", lines[k]);
    assert!(lines[k + 1].contains("round the corner and study again to get the part's figure (it can be higher than this one)"));
    assert!(lines[k + 2].starts_with("left out: ") && lines[k + 2].contains("of the part's volume"));
    // THE RULE: no line says of the part whether it yields, or gives a factor or a peak, without naming every place.
    for x in lines.iter().filter(|x| x.contains(" yield") && !x.starts_with("beyond linear") || x.starts_with("factor of safety ") || x.starts_with("peak stress ")) {
        assert!(x.contains(corner), "{x}");
    }
    // A reading elsewhere among the elements left out says why it has none.
    let far = |n: u32| !mesh.tets.iter().any(|t| t.contains(&w) && t.contains(&n));
    let tri = (0..idx.len() / 3).find(|&t| { let n = idx[t * 3]; away.settled.skip[n as usize] && far(n) }).expect("a surface node left out");
    let p = mesh.nodes[idx[tri * 3] as usize];
    let r = study::result_reading(&f.v, &s, &s.surface, tri as u32, [p.x, p.y, p.z]);
    assert!(r.words.contains(&format!("no figure is given here: it is left out with {corner}")) && !r.words.contains("von Mises"), "{}", r.words);
    assert!(study::legend_notes(&f.v, &s).iter().any(|x| x == "the top colour also marks the places left out (below)"));
    f.key("v");
    assert!(study::legend_notes(&f.v, &s).iter().any(|x| x.starts_with("shape: deformed, displacements drawn ") && x.ends_with(" times their size")), "C6: the scale is said");
}

#[test]
fn the_safety_sentence_claims_no_more_than_the_estimate() {
    let e = 0.05;
    let (lo, hi) = (1.0 / (1.0 + e), 1.0 / (1.0 - e));
    let w = |f: f64, from| study::safety_words(f, 235.0, "yield", "steel-s235", true, e, from);
    assert!(w(lo - 1e-9, EstimateFrom::Check).ends_with("below 1 by more than the estimate 5.00 %: the part yields at the peak"), "{}", w(lo - 1e-9, EstimateFrom::Check));
    assert!(w(lo + 1e-9, EstimateFrom::Check).ends_with("close to 1: within the estimate 5.00 %, it cannot be said whether the part yields"));
    assert!(w(hi - 1e-9, EstimateFrom::Check).ends_with("close to 1: within the estimate 5.00 %, it cannot be said whether the part yields"));
    assert!(w(hi + 1e-9, EstimateFrom::Check).ends_with("above 1 by more than the estimate 5.00 %: the part does not yield"));
    let pg = w(1.0, EstimateFrom::PatchGap);
    assert!(pg.contains("within the patch gap 5.00 % (no coarser mesh was checked)"), "{pg}");
    assert!(w(0.5, EstimateFrom::Check).starts_with("factor of safety 0.5000 against yield 235 MPa (steel-s235, recalled): "));
}

/// C5 at both sizes, on a result, a singular result, a chooser, a refusal.
#[test]
fn no_text_run_crosses_the_frame_or_the_panel_edge() {
    let mut cases: Vec<(String, F)> = Vec::new();
    for size in [(960, 600), (640, 480)] {
        cases.push((format!("lug {size:?}"), solved(&lug(5.0, 4), size)));
        cases.push((format!("bracket {size:?}"), solved(&bracket(), size)));
        let mut c = open_at(&lug_body(), size);
        c.key("x");
        c.key("Return");
        cases.push((format!("chooser {size:?}"), c));
        // MATERIAL-BOLTS (SR1912): wherever in the list one stands, it is in sight, and what is not is counted.
        for (i, m) in material_core::builtin_materials().iter().enumerate() {
            let mut c = open_at(&lug_body(), size);
            c.key("x");
            c.key("Return");
            (0..i).for_each(|_| drop(c.key("Down")));
            let l = study::layout(&c.v);
            assert!(l.runs.iter().any(|r| r.text.starts_with(&format!("> {}", m.id.to_uppercase()))), "{size:?} {}", m.id);
            let seen = l.runs.iter().filter(|r| r.text.contains("(E ") || r.text.contains(" (E")).count();
            assert_eq!(size.1 == 480, l.runs.iter().any(|r| r.text.contains("MORE ABOVE")), "{size:?} {seen}");
            cases.push((format!("chooser {i} {size:?}"), c));
        }
        let mut r = open_at(&lug(5.0, 4).replace("support root study=t1 kind=fixed face=[swept extrude s1l2]\n", ""), size);
        r.key("x");
        r.key("r");
        r.run_here();
        cases.push((format!("refused {size:?}"), r));
    }
    for (label, f) in &cases {
        let (w, h) = (f.v.size.0 as f32, f.v.size.1 as f32);
        let x0 = study::panel_x0(f.v.size.0);
        let l = study::layout(&f.v);
        assert!(!l.runs.is_empty(), "{label}");
        for r in &l.runs {
            let right = r.x + 8.0 * r.text.chars().count() as f32;
            let inside = r.y >= 0.0 && r.y + 10.0 <= h && r.x >= 0.0;
            let sided = if r.x >= x0 { right <= w } else { right <= x0 };
            assert!(inside && sided, "{label}: {:?} at ({}, {}) to {right}", r.text, r.x, r.y);
        }
        if let Some((_, _, x1, y1)) = Some(study::model_rect(&f.v)) {
            assert!(x1 <= x0 && y1 <= h, "{label}: the model is framed left of the panel");
        }
    }
}

/// C9: every character of every sentence the core can say, upper-cased as drawn, has a glyph.
#[test]
fn every_sentence_the_core_says_has_its_glyphs() {
    let mut said: Vec<String> = Vec::new();
    // fea_core's statement, every variant.
    let base = PeakTrust { peak: 300.0, at: geom_core::Vec3::new(0.0, 0.0, 0.0), patch_gap: 0.0183, singular: None, thin_edge: None, check: Check::Unchecked(Unchecked::Off), moved: None, folded: None };
    let at = geom_core::Vec3::new(1.0, 2.0, 3.0);
    for sg in [Singular::Held { at }, Singular::InsideCorner { at, degrees: 270.0 }, Singular::SmallLoad { at, area: 1.0 }, Singular::Grows { p: -1.5 }] {
        said.extend(PeakTrust { singular: Some(sg), ..base.clone() }.sentences());
    }
    for c in [
        Check::Done { coarse_peak: 290.0, ratio: 1.5, changed: 0.03, richardson: 0.01, p: 2.0, estimate: 0.02, rate: Some(2.0) },
        Check::Moved { fine_at: at, coarse_at: at },
        Check::Unchecked(Unchecked::Off),
        Check::Unchecked(Unchecked::Larger { dofs: Some(23000), limit: 20000 }),
        Check::Unchecked(Unchecked::Larger { dofs: None, limit: 20000 }),
        Check::Unchecked(Unchecked::Stopped),
        Check::Unchecked(Unchecked::Refused { said: "a mesh at 2 times the element size would have 1 element edges per quarter turn of a curve, under 2 (quarter=2)".into() }),
    ] {
        said.extend(PeakTrust { check: c, ..base.clone() }.sentences());
    }
    for (f, from) in [(0.5, EstimateFrom::Check), (1.0, EstimateFrom::PatchGap), (3.0, EstimateFrom::Check)] {
        said.push(study::safety_words(f, 235.0, "yield", "steel-s235", true, 0.05, from));
    }
    // The screen: rows, prompts of every step of every kind, the chooser, the material lines, the keys.
    for m in material_core::Library::builtin().iter() {
        said.push(study::material_line(&m.id));
    }
    for (choice, n) in [(0usize, study::SUPPORT_KINDS.len()), (1, study::LOAD_KINDS.len())] {
        for i in 0..n {
            let mut f = open(&lug(5.0, 4));
            f.key("x");
            f.row_to(if choice == 0 { "+ support" } else { "+ load" });
            f.key("Return");
            for _ in 0..i {
                f.key("Down");
            }
            said.extend(f.status());
            f.key("Return");
            if let Mode::Draft(d) = f.v.study.mode.clone() {
                for step in 0..study::steps(&d.what).len() {
                    said.push(study::prompt(&study::Draft { step, ..d.clone() }));
                }
                if let What::Load(k) = &d.what {
                    said.push(study::load_words(k));
                }
            }
        }
    }
    said.push(study::load_words(&LoadKind::Remote { force: [1.0, 2.0, 3.0], at: [0.5, 0.25, -1.0] }));
    // FEA-SCALE SR1470 (F2): the rounding-floor line at every magnitude it can say.
    for x in [0.0, 3e-2, 4.1e-4, 1.6e-6, 2.7e-8, 3.86e-9, 5.5e-10, 1e-11, 7e-13, 1e-20] {
        said.push(fea_core::floor_words(x));
    }
    for (k, w) in study::KEYS {
        said.push(format!("{k} {w}"));
    }
    // Results: the lug, the bracket (singular), a refusal, the stale words, a reading, the legend.
    for text in [lug(5.0, 4), bracket()] {
        let mut f = solved(&text, (960, 600));
        let s = f.v.study.shown.clone().unwrap();
        let lines = study::result_lines(&f.v, &s);
        assert!(!lines.iter().any(|l| l.starts_with("solved as far as the arithmetic allows")), "SR1470 F2: no floor line on a study that met the tolerance: {lines:?}");
        said.extend(lines);
        said.extend(study::legend_labels(&s));
        said.extend(study::legend_notes(&f.v, &s));
        f.key("v");
        said.extend(study::legend_notes(&f.v, &s));
        said.extend(study::layout(&f.v).runs.into_iter().map(|r| r.text));
        said.extend(f.rows());
    }
    let mut r = open(&lug(5.0, 4).replace("load pin study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n", ""));
    r.key("x");
    r.key("r");
    r.run_here();
    said.extend(r.status());
    said.push("the result is out of date: the model or the study changed after it ran; r runs it again".into());
    let mut missing: Vec<(char, String)> = Vec::new();
    for s in &said {
        for ch in s.to_uppercase().chars() {
            if !raster::has_glyph(ch) && !missing.iter().any(|(c, _)| *c == ch) {
                missing.push((ch, s.clone()));
            }
        }
    }
    println!("{} sentences walked", said.len());
    assert!(missing.is_empty(), "characters with no glyph: {missing:?}");
}
