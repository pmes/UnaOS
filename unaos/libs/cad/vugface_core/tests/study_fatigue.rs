// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-FATIGUE (SR1733) on the screen: `c` says how the loads swing and a stress result says how long that would last: the
//! factor with where its figure comes from, the lower of the two factors named, and what is not in it, each way.

mod study_common;

use study_common::*;
use vugface_core::raster;
use vugface_core::study::{self, fatigue};

/// The 10 x 10 bar pulled with `force` N: P / A everywhere.
fn pulled(study: &str, lib: &str, force: f64) -> String {
    kind_bar(
        40.0,
        10.0,
        study,
        &format!(
            "support lo study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport c1 study=t1 kind=roller face=[swept extrude s1l1]\n\
             support c2 study=t1 kind=roller face=[swept extrude s1l4]\nload f1 study=t1 face=[extrude cap_end 0 0] force=[0 0 {force}]\n"
        ),
    )
    .replace("steel-s235", lib)
}

fn solved(text: &str) -> F {
    let mut f = open_at(text, (960, 600));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    f
}

fn said(f: &F) -> Vec<String> {
    let out: Vec<String> = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    for l in &out {
        for ch in l.to_uppercase().chars() {
            assert!(raster::has_glyph(ch), "no glyph for {ch:?} in {l:?}");
        }
    }
    let k = out.iter().position(|l| l.contains("fatigue, ")).unwrap_or(out.len());
    out[k..].iter().take(6).cloned().collect()
}

#[test]
fn c_swings_the_loads_and_the_result_says_the_lower_factor() {
    let mut f = solved(&pulled("", "steel-s235", 20000.0));
    assert!(said(&f).is_empty(), "loads that stand say nothing of fatigue");
    let still = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    f.key("c");
    assert!(f.text().contains("study t1 of=bar h=10 cycle=reversed\n"), "{}", f.text());
    assert!(study::is_current(&f.v), "the stress is the same: nothing to run again");
    let s = said(&f);
    println!("{s:#?}");
    assert_eq!(
        s[0],
        "fatigue, all loads swinging equally both ways: factor 0.9000 against 180.0 MPa borne for 1e6 cycles (steel-s235, derived: half the recalled ultimate), by Goodman's line to the ultimate 360.0 MPa (recalled): about 280,000 cycles by this figure"
    );
    assert_eq!(s[1], "the lower of the two factors governs: 0.9000 in fatigue, not 1.175 against a load that stands");
    assert_eq!(s[2..5], [fatigue::ESTIMATE, fatigue::LESS, fatigue::MORE]);
    assert_eq!(s[5], fatigue::HALF);
    assert!(f.rows()[0].contains("all loads swinging equally both ways;"), "{}", f.rows()[0]);
    f.key("c");
    let s = said(&f);
    println!("{s:#?}");
    assert!(s[0].starts_with("fatigue, all loads put on and taken off: factor 1.200 against") && s[0].ends_with(": beyond 1e6 cycles by this figure"), "{s:?}");
    assert_eq!(s[1], "the lower of the two factors governs: 1.175 against a load that stands, not 1.200 in fatigue");
    assert!(s.iter().all(|l| !l.contains("infinite")));
    f.key("c");
    assert!(f.text().contains("study t1 of=bar h=10\n"));
    assert_eq!(study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap()), still, "as before, every word");
    // The study's own numbers edited: the swing stays.
    f.key("c");
    f.row_to("study t1");
    for _ in 0..5 {
        f.key("Return");
    }
    assert!(f.text().contains("cycle=reversed"), "{}", f.text());
}

#[test]
fn aluminium_says_it_has_no_limit_and_past_yield_there_is_no_life() {
    let f = solved(&pulled(" cycle=reversed", "al-6061-t6", 5000.0));
    let s = said(&f);
    println!("{}", s[0]);
    assert!(s[0].contains("factor 1.930 against 96.50 MPa borne for 5e8 cycles (al-6061-t6, recalled; no endurance limit: figure is at 5e8 cycles)"), "{}", s[0]);
    assert!(s[0].ends_with(": beyond 5e8 cycles by this figure"));
    // MATERIAL-BOLTS (SR1912): a typical strength is said to be one; the least that a standard asks is not.
    let typical = |f: &F| study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap()).iter().any(|l| l.starts_with("the strength it is read against is a typical one of al-6061-t6"));
    assert!(typical(&f) && !typical(&solved(&pulled("", "steel-s235", 5000.0))));
    // A metal with no figure for it: said beside its stress, not refused.
    let f = solved(&pulled(" cycle=reversed", "ss-304", 5000.0));
    // MATERIAL-POISSON (SR1738): its ratio shown, and that it is recalled.
    assert!(f.rows()[1].contains("ss-304 (E 193 GPa, Poisson 0.29, ") && f.rows()[1].contains("recalled"), "{}", f.rows()[1]);
    let s = said(&f);
    println!("{}", s[0]);
    assert_eq!(s[0], "fatigue, all loads swinging equally both ways: not given: the library holds no figure for how ss-304 lasts under a swinging load");
    let f = solved(&pulled(" cycle=reversed", "steel-s235", 24000.0));
    let s = said(&f);
    println!("{}", s[0]);
    assert!(s[0].ends_with(": no life is given: the stress passes the yield strength 235 MPa the first time"), "{}", s[0]);
}

#[test]
fn a_clamp_keeps_its_place_beside_the_figure() {
    // Clamped: the factor of safety is read away from the held end, and so is this.
    let f = solved(&kind_bar(60.0, 5.0, " cycle=reversed", "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload f1 study=t1 face=[extrude cap_end 0 0] force=[100 0 0]\n"));
    let s = said(&f);
    println!("{s:#?}");
    assert!(s[0].contains(" away from the held face [extrude cap_start 0 0] against 180.0 MPa"), "{}", s[0]);
    assert_eq!(s[5], "a crack starts at just such places as those named: nothing is said of how long they last");
}

#[test]
fn glued_bodies_each_have_their_own_and_a_contact_is_refused_in_words() {
    let two = |study: &str, rest: &str| {
        let sq = |s: &str, z: f64| rect(s, 10.0, 10.0).replace("o=[0 0 0]", &format!("o=[0 0 {z}]"));
        format!(
            "{HEAD}{}{}extrude low sketch=s1 outer=s1l1 dir=[0 0 1] length=10\nextrude high sketch=s2 outer=s2l1 dir=[0 0 1] length=10\nmaterial m1 of=low lib=steel-s235\n\
             material m2 of=high lib=al-6061-t6\nstudy t1 of=[low high] h=5{study}\nsupport h1 study=t1 kind=roller face=[extrude cap_start 0 0] body=low\n\
             support h2 study=t1 kind=roller face=[swept extrude s1l4]\nsupport h3 study=t1 kind=roller face=[swept extrude s2l4]\n\
             support h4 study=t1 kind=roller face=[swept extrude s1l1]\nsupport h5 study=t1 kind=roller face=[swept extrude s2l1]\n\
             load f1 study=t1 face=[extrude cap_end 0 0] body=high pressure=-50\n{rest}",
            sq("s1", 0.0),
            sq("s2", 10.0)
        )
    };
    let f = solved(&two(" cycle=reversed", ""));
    let all = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    let own: Vec<&String> = all.iter().filter(|l| l.contains("fatigue, all")).collect();
    println!("{own:#?}");
    assert_eq!(own.len(), 2);
    assert!(own[0].starts_with("low: fatigue, ") && own[0].contains("180.0 MPa") && own[1].starts_with("high: fatigue, ") && own[1].contains("96.50 MPa"));
    let mut f = open_at(&two("", "contact c1 study=t1 of=[low high]\n"), (960, 600));
    let before = f.text();
    f.key("x");
    f.key("c");
    println!("{:?}", f.status());
    assert!(f.status().iter().any(|s| s.contains("how much of a contact is pressed changes as the load swings")), "{:?}", f.status());
    assert_eq!(f.text(), before);
    let mut f = open_at(&cantilever_modes(20.0), (960, 600));
    f.key("x");
    f.key("c");
    assert!(f.status().iter().any(|s| s.contains("how long a part lasts is read from a stress study")), "{:?}", f.status());
}

/// SR1761: a load marked with the hands to stand while the others swing, and what the screen says of it.
#[test]
fn a_load_that_stands_beside_one_that_swings() {
    let rest = "support lo study=t1 kind=roller face=[extrude cap_start 0 0]\nsupport c1 study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport c2 study=t1 kind=point at=[10 0 0] axes=[y]\n\
                load push study=t1 face=[extrude cap_end 0 0] force=[0 0 -8000]\nload pull study=t1 face=[extrude cap_end 0 0] force=[0 0 6000]\n";
    let mut f = open_at(&kind_bar(40.0, 10.0, "", rest), (960, 600));
    f.key("x");
    f.row_to("load push");
    f.key("Right");
    assert!(f.status().iter().any(|s| s.contains("no load of this study swings")), "{:?}", f.status());
    f.key("c");
    f.key("Right");
    assert!(f.text().contains("load push study=t1 face=[extrude cap_end 0 0] force=[0 0 -8000] swing=no\n"), "{}", f.text());
    assert!(f.rows().iter().any(|r| r.contains("force [0 0 -8000] N on") && r.ends_with(", stands while the others swing")), "{:?}", f.rows());
    assert!(f.rows()[0].contains("loads swinging equally both ways, but for what stands;"), "{}", f.rows()[0]);
    // Edited, it goes on standing.
    f.key("Return");
    f.key("Return");
    f.key("Return");
    assert!(f.text().contains("force=[0 0 -8000] swing=no\n"), "{}", f.text());
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    let s = said(&f);
    println!("{s:#?}");
    assert!(s[0].starts_with("fatigue, pull swinging equally both ways, push standing: factor 1.800 ") && s[0].contains(" against 180.0 MPa borne for 1e6 cycles"), "{}", s[0]);
    assert!(s[1].ends_with("the stress there swings by 60.00 MPa about 80.00 MPa"), "{}", s[1]);
    assert!(s[2].starts_with("the highest stress of the whole swing is 140.0 MPa at (") && s[2].contains("at the other end of the swing, with the swinging loads turned round: factor 1.679 ") && s[2].ends_with(" against yield"), "{}", s[2]);
    assert_eq!(s[3], "the lower of the two factors governs: 1.679 against yield, not 1.800 in fatigue");
    assert_eq!(s[4], "on the coarser mesh the factor in fatigue was 1.800 (0.00 % away)");
    let all = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    let has = |w: &str| all.iter().any(|l| l == w);
    assert!(has(fatigue::ESTIMATE) && has(fatigue::LESS_BESIDE) && has(fatigue::MORE_BESIDE) && !has(fatigue::LESS), "{all:#?}");
    assert!(fatigue::MORE_BESIDE.contains("a push is counted here as if it were a pull, one that stands as well as one that swings"));
    // `c` goes on between the two ways, never to loads that all stand, and runs nothing again.
    f.key("c");
    assert!(study::is_current(&f.v) && f.text().contains("cycle=zero-to-max"));
    let s = said(&f);
    println!("{s:#?}");
    assert!(s[2].contains(" is 80.00 MPa at (") && s[2].contains("with only what stands"), "{}", s[2]);
    f.key("c");
    assert!(f.text().contains("cycle=reversed"));
    // Swinging again with the others.
    f.row_to("load push");
    f.key("Left");
    assert!(!f.text().contains("swing=no"));
}

/// MOVED-STANDS (SR1799): the same key on a support that moves; one that does not has nothing to swing.
#[test]
fn a_moved_support_that_stands_by_hand() {
    let rest = "support lo study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport hi study=t1 kind=moved face=[extrude cap_end 0 0] by=[0 0 0.02]\nload side study=t1 face=[swept extrude s1l2] pressure=5\n";
    let mut f = open_at(&kind_bar(40.0, 10.0, "", rest), (960, 600));
    f.keys(&["x", "c"]);
    let before = f.text();
    f.row_to("support lo");
    f.key("Right");
    assert_eq!(f.text(), before);
    f.row_to("support hi");
    f.key("Right");
    assert!(f.text().contains("by=[0 0 0.02] swing=no\n"), "{}", f.text());
    assert!(f.rows().iter().any(|r| r.starts_with("support hi") && r.ends_with(", stands while the others swing")), "{:?}", f.rows());
    assert!(f.rows()[0].contains("but for what stands;"), "{}", f.rows()[0]);
    // Edited, it goes on standing.
    f.keys(&["Return", "Return", "Return"]);
    assert!(f.text().contains("swing=no\n"), "{}", f.text());
    f.key("r");
    f.run_here();
    let all = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    assert!(all.iter().any(|l| l.contains("side swinging equally both ways, the moved support hi standing")), "{all:#?}");
}
