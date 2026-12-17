// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-KINDS (LEDGER SR1495): the study screen shows a natural-frequency or buckling result: the study row says its
//! kind, the draft chooses it, `r` runs it through doc_core's kind road, `[` / `]` step through the modes (the shape drawn
//! at a stated size, the colours relative motion, never stress), and every sentence the kinds can say has its glyphs.

mod study_common;

use doc_core::Stmt;
use study_common::*;
use vugface_core::raster;
use vugface_core::study::{self, Mode, What};

fn solved(text: &str) -> F {
    let mut f = open(text);
    f.key("x");
    f.key("r");
    f.run_here();
    f
}

#[test]
fn a_modal_result_steps_through_its_modes_and_draws_them_relative() {
    let mut f = solved(&cantilever_modes(10.0));
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    assert!(f.rows()[0].starts_with("study t1 of bar: natural frequencies, 6 modes; element size h 10 mm"), "{:?}", f.rows());
    let k = f.v.study.kind.clone().unwrap();
    assert_eq!(k.at, 0);
    assert!(f.v.study.deformed && k.drawn.is_some(), "the shape is drawn by default");
    // The drawing's area (left of the panel): the relative legend, no stress anywhere.
    let x0 = study::panel_x0(f.v.size.0);
    let runs: Vec<String> = study::layout(&f.v).runs.into_iter().filter(|r| r.x < x0).map(|r| r.text).collect();
    assert!(runs.iter().any(|r| r.starts_with("RELATIVE MOTION")), "{runs:?}");
    assert!(!runs.iter().any(|r| r.contains("MPA")), "no stress on a mode: {runs:?}");
    f.key("]");
    assert_eq!(f.v.study.kind.as_ref().unwrap().at, 1);
    f.key("]");
    f.key("]");
    assert_eq!(f.v.study.kind.as_ref().unwrap().at, 3);
    f.key("[");
    assert_eq!(f.v.study.kind.as_ref().unwrap().at, 2);
    let lines = study::kind_lines(&f.v, f.v.study.kind.as_ref().unwrap());
    assert!(lines.iter().any(|l| l.starts_with("shown: mode 3 of 6, ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("drawn: its largest motion shown as 20 mm (a mode has no size)")), "{lines:?}");
    f.key("v");
    assert!(!f.v.study.deformed);
    let lines = study::kind_lines(&f.v, f.v.study.kind.as_ref().unwrap());
    assert!(lines.iter().any(|l| l.starts_with("drawn: as designed (v: the shape)")), "{lines:?}");
}

#[test]
fn the_draft_chooses_the_kind_and_its_modes() {
    let mut f = open(&column_buckling(100.0, 10.0).replace(" kind=buckling", ""));
    f.key("x");
    f.row_to("study t1");
    f.key("Return");
    // h, quarter: kept.
    f.keys(&["Return", "Return"]);
    let Mode::Draft(d) = f.v.study.mode.clone() else { panic!("a draft") };
    let st = study::steps(&d.what);
    let prompts: Vec<String> = (0..st.len()).map(|step| study::prompt(&study::Draft { step, ..d.clone() })).collect();
    println!("{prompts:#?}");
    // The kind: Down to buckling, Right toggles it on.
    f.keys(&["Down", "Right", "Return"]);
    // Modes: 21 refuses, 2 is taken.
    for _ in 0..4 {
        f.key("BackSpace");
    }
    f.typed("21");
    f.key("Return");
    assert!(f.status().iter().any(|l| l.contains("modes: a whole number from 1 to 20")), "{:?}", f.status());
    for _ in 0..4 {
        f.key("BackSpace");
    }
    f.typed("2");
    f.key("Return");
    let doc = &f.v.design.journal.doc;
    assert!(doc.stmts.iter().any(|s| matches!(s.plain(), Stmt::Study { kind: Some(doc_core::StudyKind::Buckling), modes: Some(2), .. })), "{}", f.text());
    assert!(f.rows()[0].starts_with("study t1 of bar: buckling, 2 modes; element size h 10 mm"), "{:?}", f.rows());
}

/// Every sentence the kinds can say, upper-cased as drawn, has a glyph (the walk: real results, then every branch of
/// fea_core's words, the trust lines, the prompts, the refusals).
#[test]
fn every_kind_sentence_has_its_glyphs() {
    let mut said: Vec<String> = Vec::new();
    let walk = |f: &F, said: &mut Vec<String>| {
        said.extend(f.rows());
        said.extend(f.status());
        said.extend(study::layout(&f.v).runs.into_iter().map(|r| r.text));
        if let Some(k) = f.v.study.kind.as_ref() {
            said.extend(study::kind_lines(&f.v, k));
        }
    };
    let f = solved(&free_bar_modes(10.0));
    walk(&f, &mut said);
    let mut m = match &f.v.study.kind.as_ref().unwrap().solved.answer {
        doc_core::KindAnswer::Modal(m) => m.clone(),
        _ => panic!("modal"),
    };
    // The branches: partly held, a zero mode, loads ignored, the floor.
    m.free = vec![fea_core::FreeMode::Rotate { axis: geom_core::Vec3::new(0.0, 0.0, 1.0), through: geom_core::Vec3::new(5.0, 5.0, 0.0) }, fea_core::FreeMode::Slide { along: geom_core::Vec3::new(0.0, 0.0, 1.0) }];
    m.free_count = 2;
    m.zero = 1;
    m.loads_ignored = true;
    m.floor = true;
    said.extend(fea_core::kinds::modal_lines(&m));
    said.extend(fea_core::kinds::mode_lines(&m, 0));
    let f = solved(&column_buckling(100.0, 10.0));
    walk(&f, &mut said);
    let mut b = match &f.v.study.kind.as_ref().unwrap().solved.answer {
        doc_core::KindAnswer::Buckling(b) => b.clone(),
        _ => panic!("buckling"),
    };
    for (rev, unsettled, yf, local) in [(false, None, Some(3.0), false), (false, None, Some(1e3), false), (true, None, None, false), (true, Some(150), None, false), (false, None, None, true)] {
        b.reversed = rev;
        b.reversed_unsettled = unsettled;
        b.yield_factor = yf;
        b.yield_withheld = yf.is_none();
        b.modes[0].concentrated = local;
        b.modes[0].factor = if rev { -3.2 } else { 43.1 };
        said.extend(fea_core::kinds::buckling_lines(&b));
        said.extend(fea_core::kinds::buckle_lines(&b, 0));
    }
    // FEA-NO-BUCKLE (SR1502): checked up to a million then the reversed loads; a lower bound; yields first below it.
    for (by, rev, yf) in [(None, true, None), (Some(351_802.5), false, None), (Some(351_802.5), false, Some(2.24))] {
        let mut c = b.clone();
        c.checked = Some(fea_core::kinds::Checked { below: if by.is_some() { 351_774.7 } else { fea_core::kinds::FACTOR_MAX }, by, factors: 20, widest: 1414, dofs: 819, steps: 300, worst: 1e-5 });
        c.reversed = rev;
        c.reversed_unsettled = None;
        c.yield_factor = yf;
        c.yield_withheld = yf.is_none();
        if !rev {
            c.modes.clear();
            c.groups.clear();
        }
        said.extend(fea_core::kinds::buckling_lines(&c));
    }
    for (c, t, why) in [(Some(vec![51.2]), None, None), (Some(vec![50.0]), Some(vec![49.0]), None), (Some(vec![]), None, None), (None, None, Some("the coarser mesh has 23000 degrees of freedom, past the 5000 checked by itself (k checks it)"))] {
        said.extend(fea_core::kinds::trust_lines("frequency", &[51.0], c.as_deref(), t.as_deref(), why, 0));
    }
    let f = solved(&buckling_no_load());
    walk(&f, &mut said);
    for e in [
        fea_core::FeaError::Modes { asked: 21, max: 20 },
        fea_core::FeaError::TooFewFree { free: 3, asked: 6 },
        fea_core::FeaError::EigenNotSettled { iterations: 300, worst: 1e-5 },
        fea_core::FeaError::Stopped { stage: fea_core::Stage::Modes { step: 12 } },
    ] {
        said.push(format!("cannot run: {e}"));
    }
    said.push(fea_core::Progress { stage: fea_core::Stage::Modes { step: 12 }, fraction: Some(0.04), work: None }.words());
    said.push(fea_core::Progress { stage: fea_core::Stage::Buckles { step: 3 }, fraction: Some(0.01), work: None }.words());
    // The two new read refusals (an unknown kind= word is doc_core's generic BadValue, as for a support's kind).
    for text in [cantilever_modes(10.0).replace("modes=6", "modes=21"), cantilever_modes(10.0).replace(" kind=modal", "")] {
        said.push(doc_core::read(&text).unwrap_err().to_string());
    }
    said.push("no shape to draw: this result is said in words only".into());
    said.push("t1 (line 13): the material steel-x states no density (absent, not invented): a natural frequency needs the mass; choose a material that states one".into());
    for (k, w) in study::KEYS {
        said.push(format!("{k} {w}"));
    }
    let mut missing: Vec<(char, String)> = Vec::new();
    for s in &said {
        for ch in s.to_uppercase().chars() {
            if !raster::has_glyph(ch) && !missing.iter().any(|(c, _)| *c == ch) {
                missing.push((ch, s.clone()));
            }
        }
    }
    println!("{} sentences walked", said.len());
    assert!(said.iter().any(|s| s.contains("a buckling study needs a load")), "the refusal was walked");
    assert!(missing.is_empty(), "characters with no glyph: {missing:?}");
    let _ = What::Study { h: 1.0, quarter: None, kind: None, modes: None };
}

/// FEA-BRACKET-FACE (SR1505): a result with no mode shape (the pulled rod at h 10: only a lower bound) is painted as the
/// core says (`KindAnswer::draws` false): the sentences only, over the part as designed: no "relative motion" legend,
/// no bar, no notes, no coloured surface, no mode keys, and `v` says there is no shape. By pixels: every row of the
/// legend's column equals the plain frame's (the same view, the study screen closed). The h 7 rod (its reversed buckle drawn) keeps its legend: the
/// control. GO-RED: the legend painted regardless of `draws` reds the words and the pixels.
#[test]
fn a_result_with_no_mode_draws_no_mode() {
    // The legend's column (x < LEGEND_PX, the top 30 %) against the same view rendered with the study screen closed
    // (the plain frame: the part as designed over the ground grid, the camera unchanged).
    let column_plain = |f: &mut F| -> bool {
        let a = f.frame();
        f.v.study.open = false;
        let b = f.frame();
        f.v.study.open = true;
        let w = a.width as usize;
        (0..(a.height as f32 * 0.3) as usize).all(|y| (0..study::LEGEND_PX as usize).all(|x| a.rgba[4 * (y * w + x)..4 * (y * w + x) + 4] == b.rgba[4 * (y * w + x)..4 * (y * w + x) + 4]))
    };
    let mut f = solved(&pulled_rod(10.0));
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    let k = f.v.study.kind.as_ref().unwrap();
    assert!(!k.solved.answer.draws() && k.solved.answer.count() == 0);
    let l = study::layout(&f.v);
    let words: Vec<String> = l.runs.iter().map(|r| r.text.clone()).collect();
    assert!(words.iter().any(|w| w.starts_with("IT DOES NOT BUCKLE BELOW 351,")), "{words:?}");
    assert!(words.iter().all(|w| !w.contains("RELATIVE MOTION") && !w.contains("THE MOST") && !w.contains("NOT STRESS") && !w.contains("[ ]")), "{words:?}");
    assert!(l.bar.is_none());
    assert!(study::field(&f.v).is_none(), "no coloured surface");
    assert!(column_plain(&mut f), "the legend's column is not the plain frame's");
    f.key("v");
    assert!(f.status().iter().any(|s| s.starts_with("no shape to draw")), "{:?}", f.status());
    // The control: the h 7 rod's reversed buckle is a mode, drawn with its legend.
    let mut g = solved(&pulled_rod(7.0));
    assert!(g.v.study.kind.as_ref().unwrap().solved.answer.draws());
    assert!(study::layout(&g.v).bar.is_some() && !column_plain(&mut g));
}
