// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-REACTIONS (SR1517) on the screen: `n` on a current stress result replaces its sentences with fea_core's
//! reaction lines (each support by its statement id, newtons, the point a moment is taken about, the balance) and `n`
//! again brings the stress back; the lug's fixed end carries the 2000 N bearing load, [2000 0 0] N. A frequency or
//! buckling result prints no reaction line. Every run inside the frame at 960x600 and 640x480; every character has a glyph.

mod study_common;

use study_common::*;
use vugface_core::raster;
use vugface_core::study;

fn solved(text: &str, size: (u32, u32)) -> F {
    let mut f = open_at(text, size);
    f.key("x");
    f.key("r");
    f.run_here();
    f
}

fn lines(f: &F) -> Vec<String> {
    study::result_lines(&f.v, f.v.study.shown.as_ref().expect("a shown result"))
}

#[test]
fn n_says_the_lugs_reactions_and_comes_back() {
    for size in [(960, 600), (640, 480)] {
        let mut f = solved(&lug(5.0, 4), size);
        assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
        let stress = lines(&f);
        f.key("n");
        let said = lines(&f);
        println!("{said:#?}");
        assert!(said[0].starts_with("reaction at root: 2000 N [2000 0 0] N on the part; its moment "), "{said:?}");
        assert!(said[0].contains(" N mm about (") && said[0].ends_with(") mm"), "{said:?}");
        assert!(said.iter().any(|l| l.starts_with("balance: the loads [-2000 0 0] N and the reactions above [2000 0 0] N sum to ")), "{said:?}");
        assert!(said.iter().all(|l| !l.contains("share")), "one support shares nothing: {said:?}");
        assert_eq!(said.last().map(|x| x.as_str()), Some("n: back to the stress"));
        let (w, h) = (f.v.size.0 as f32, f.v.size.1 as f32);
        let x0 = study::panel_x0(f.v.size.0);
        for r in &study::layout(&f.v).runs {
            let right = r.x + 8.0 * r.text.chars().count() as f32;
            let sided = if r.x >= x0 { right <= w } else { right <= x0 };
            assert!(r.y >= 0.0 && r.y + 10.0 <= h && r.x >= 0.0 && sided, "{size:?}: {:?} at ({}, {})", r.text, r.x, r.y);
        }
        for l in &said {
            for ch in l.to_uppercase().chars() {
                assert!(raster::has_glyph(ch), "no glyph for {ch:?} in {l:?}");
            }
        }
        f.key("n");
        assert_eq!(lines(&f), stress, "n again: the stress, unchanged");
    }
}

#[test]
fn a_buckling_result_prints_no_reactions() {
    let mut f = solved(&column_buckling(200.0, 5.0), (960, 600));
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    let before = study::layout(&f.v).runs.iter().map(|r| r.text.clone()).collect::<Vec<_>>();
    f.key("n");
    let runs = study::layout(&f.v).runs.iter().map(|r| r.text.clone()).collect::<Vec<_>>();
    assert!(runs.iter().all(|t| !t.to_lowercase().contains("reaction at") && !t.contains(" 0 N")), "{runs:?}");
    assert!(f.status().iter().any(|s| s.contains("carries no reactions")), "{:?}", f.status());
    assert!(!f.v.study.forces);
    assert!(before.iter().all(|t| runs.contains(t)), "the result's words are unchanged; only the status joins");
}

/// FEA-THERMAL (SR1518) on the screen: the bar 10 x 10 x 100 between rollers (the 3-2-1 corners for the slides),
/// heated 100 K: the temperature line after the safety line (room-temperature strength said); n gives each roller
/// E alpha dT A = 25,200 N along z. The same study written and read back keeps `temperature=100`.
pub fn heated_bar() -> String {
    kind_bar(
        100.0,
        5.0,
        "",
        "support lo study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport hi study=t1 kind=roller face=[extrude cap_end 0 0]\n\
         support c1 study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport c2 study=t1 kind=point at=[10 0 0] axes=[y]\n\
         load heat study=t1 temperature=100\n",
    )
}

#[test]
fn the_heated_bar_says_its_temperature_and_its_rollers() {
    let mut f = solved(&heated_bar(), (960, 600));
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    let said = lines(&f);
    println!("{said:#?}");
    assert!(
        said.iter().any(|l| l == "a uniform temperature change of 100 K, expanding 0.000012 per K (steel-s235, recalled)"),
        "{said:?}"
    );
    // MATERIAL-HOT (SR1913): 0.9614 of 235.
    assert!(said.iter().any(|l| l.starts_with("bar is 120.0 C at its warmest, taking it to be made at 20 C, and 96.1 % of the strength of steel-s235 is left there, 225.9 MPa, counted at its proportional limit")), "{said:?}");
    let safety = f.v.study.shown.as_ref().unwrap().solved.result.safety.as_ref().unwrap().factor.unwrap();
    assert!((safety / (0.9614 * 235.0 / 252.0) - 1.0).abs() < 1e-6, "{safety}");
    f.key("n");
    let forces = lines(&f);
    println!("{forces:#?}");
    assert!(forces[0].starts_with("reaction at lo: 25200 N [0 0 25200] N on the part"), "{forces:?}");
    assert!(forces[1].starts_with("reaction at hi: 25200 N [0 0 -25200] N on the part"), "{forces:?}");
    assert!(f.v.design.journal.doc.stmts.iter().any(|s| doc_core::write(&doc_core::Doc { stmts: vec![s.clone()], ..f.v.design.journal.doc.clone() }).contains("temperature=100")));
}

/// FEA-WARM-SHARE (SR1907): a bar that nothing keeps from growing holds no stress, and the screen says that, not that its mesh is too coarse.
#[test]
fn a_bar_free_to_grow_is_not_judged() {
    let three = "support c0 study=t1 kind=point at=[0 0 0] axes=[x y z]\nsupport c1 study=t1 kind=point at=[10 0 0] axes=[y z]\nsupport c2 study=t1 kind=point at=[0 10 0] axes=[z]\n";
    let stands = "support lo study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport c1 study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport c2 study=t1 kind=point at=[10 0 0] axes=[y]\n";
    for held in [three, stands] {
        for cycle in ["", " cycle=zero-to-max"] {
            let f = solved(&kind_bar(40.0, 5.0, cycle, &format!("{held}load heat study=t1 temperature=100\n")), (960, 600));
            assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
            let said = lines(&f);
            println!("{said:#?}");
            assert_eq!(said[0], "factor of safety: not given: it grows and shrinks freely with its warmth, nothing holds it back, and so it holds no stress to judge");
            assert!(said.iter().all(|l| !l.contains("too coarse") && !l.contains("strain energy") && !l.contains("reliable")), "{said:?}");
            assert_eq!(said.iter().filter(|l| l.starts_with("fatigue") && l.ends_with("not given: it holds no stress (above)")).count(), !cycle.is_empty() as usize, "{said:?}");
            assert!(said.iter().any(|l| l.starts_with("a uniform temperature change of 100 K")));
            let all = study::layout(&f.v).runs.iter().map(|r| r.text.to_lowercase()).collect::<Vec<_>>();
            assert!(all.iter().any(|t| t.contains("no stress to speak of")) && !all.iter().any(|t| t.contains("singular")), "{all:?}");
        }
    }
    // Pulled by 100 N besides, 1 MPa: judged.
    let f = solved(&kind_bar(40.0, 5.0, "", &format!("{stands}load heat study=t1 temperature=100\nload pull study=t1 face=[extrude cap_end 0 0] force=[0 0 100]\n")), (960, 600));
    let said = lines(&f);
    assert!(said.iter().any(|l| l.contains("factor of safety 225.9 away from the held points against yield 225.9 MPa (steel-s235 at 120.0 C, recalled)") && l.contains("does not yield")), "{said:?}");
}
