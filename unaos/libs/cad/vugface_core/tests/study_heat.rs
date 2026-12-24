// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-CONDUCTION (SR1736) on the screen: a heat made by hand from the loads' chooser, its row, the temperatures in colour when
//! nothing holds the part, and beside the stress when something does; every figure with its unit.

mod study_common;

use study_common::*;
use vugface_core::raster;
use vugface_core::study::{self, What};

const END: &str = "[extrude cap_end 0 0]";

fn drawn(lines: &[String]) {
    for ch in lines.iter().flat_map(|l| l.to_uppercase().chars().collect::<Vec<_>>()) {
        assert!(raster::has_glyph(ch), "no glyph for {ch:?}");
    }
}

#[test]
fn a_heat_is_made_with_the_hands_and_answers_temperatures() {
    let mut f = open(&kind_bar(20.0, 5.0, "", "heat heat1 study=t1 face=[extrude cap_start 0 0] held=80\n"));
    f.key("x");
    assert!(f.rows().iter().any(|r| r.starts_with("heat heat1: kept at 80 K on [extrude cap_start 0 0] (plane, 100.0 mm²)")), "{:?}", f.rows());
    f.row_to("+ load");
    f.key("Return");
    assert!(f.status().iter().any(|s| s.trim() == "heat: a face that loses heat to air"), "{:?}", f.status());
    f.key("Up");
    f.key("Return");
    assert!(matches!(&f.v.study.mode, study::Mode::Draft(d) if matches!(d.what, What::Heat(_))));
    assert!(f.status()[0].starts_with("click a face for the heat: a face that loses heat to air"), "{:?}", f.status());
    f.click_face(END);
    assert!(f.status()[0].contains("W/(m² K)"), "{:?}", f.status());
    f.typed("0");
    f.key("Return");
    assert!(f.status().iter().any(|s| s.contains("above 0 W/(m² K)")), "{:?}", f.status());
    f.typed("500");
    f.key("Return");
    assert!(f.status()[0].starts_with("the air's temperature"), "{:?}", f.status());
    f.typed("10");
    f.key("Return");
    assert!(f.text().contains("heat heat2 study=t1 face=[extrude cap_end 0 0] film=500 air=10\n"), "{}", f.text());
    drawn(&f.rows());

    f.key("r");
    f.run_here();
    assert!(study::kind_current(&f.v), "{:?}", f.v.study.status);
    let k = f.v.study.kind.as_ref().unwrap();
    let said = study::kind_lines(&f.v, k);
    println!("{said:#?}");
    drawn(&said);
    assert!(said[0].starts_with("hottest 80.00 K at (") && said[1].starts_with("heat heat1 puts 2.947 W into the part; heat heat2 takes 2.947 W out of it"));
    assert!(said.iter().any(|l| l.starts_with("on the coarser mesh the hottest place is 80.00 K")));
    // The colours run from the coldest to the hottest, the legend in kelvin.
    let m = k.solved.mesh.mesh();
    let at = |z: f64| k.colours[m.nodes.iter().position(|x| x.z == z).unwrap()];
    assert!(at(0.0) == study::ramp(1.0) && at(20.0) == study::ramp(0.0));
    let l: Vec<String> = study::layout(&f.v).runs.iter().map(|r| r.text.clone()).collect();
    assert!(l.iter().any(|t| t == "80.00 K") && l.iter().any(|t| t == "68.94 K") && l.iter().any(|t| t.starts_with("TEMPERATURE (K")), "{l:?}");
    // No shape and no forces, in words; the modes' keys pass over it.
    for (key, why) in [("v", "no shape to draw"), ("n", "nothing holds the part")] {
        f.key(key);
        assert!(f.status().iter().any(|s| s.contains(why)), "{key}: {:?}", f.status());
    }
    f.key("]");
    assert!(f.v.study.kind.as_ref().unwrap().colours.iter().any(|c| *c == study::ramp(1.0)), "the colours stand");
    let (x, y) = f.v.project_f64([5.0, 0.0, 10.0]).unwrap();
    f.hover(x, y);
    if let Some(r) = &f.v.study.hover {
        println!("{}", r.words);
        assert!(r.words.ends_with(" K"), "{}", r.words);
    }
    f.frame();

    // Edited in place, and taken out.
    f.row_to("heat heat2");
    f.key("Return");
    f.key("Return");
    assert!(f.status()[0].contains(": 500_"), "{:?}", f.status());
    f.typed("250");
    f.key("Return");
    f.key("Return");
    assert!(f.text().contains("film=250 air=10\n"), "{}", f.text());
    f.row_to("heat heat2");
    f.key("Delete");
    assert!(!f.text().contains("heat2"));
}

#[test]
fn a_held_part_says_its_stress_and_its_temperatures() {
    let rollers: String = ["[extrude cap_start 0 0]", END, "[swept extrude s1l1]", "[swept extrude s1l4]"].iter().enumerate().map(|(i, f)| format!("support r{i} study=t1 kind=roller face={f}\n")).collect();
    let mut f = open(&kind_bar(20.0, 5.0, "", &format!("{rollers}heat h1 study=t1 face=[extrude cap_start 0 0] held=80\nheat h2 study=t1 face={END} held=0\n")));
    f.key("x");
    f.key("r");
    f.run_here();
    assert!(study::is_current(&f.v), "{:?}", f.v.study.status);
    let said = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    println!("{said:#?}");
    drawn(&said);
    for want in ["the peak changed by ", "hottest 80.00 K at (", "heat h1 puts 21.32 W into the part", "the stress is of the temperature at each element's corners", "on the coarser mesh", "strength at room temperature"] {
        assert!(said.iter().any(|l| l.contains(want)), "{want}");
    }
    let (x, y) = f.v.project_f64([5.0, 0.0, 10.0]).unwrap();
    f.hover(x, y);
    if let Some(r) = &f.v.study.hover {
        println!("{}", r.words);
        assert!(r.words.contains(" MPa, ") && r.words.contains(" K, displacement"), "{}", r.words);
    }
    // A check asked for keeps the coarser mesh's figures.
    f.key("k");
    f.run_here();
    assert!(f.v.study.shown.as_ref().unwrap().solved.heat.as_ref().unwrap().coarse.is_some());
    // SR1761: heat stands beside loads that swing: the result has no answer to the swing alone, so it is to be run again.
    f.key("c");
    assert!(f.text().contains("cycle=reversed") && !study::is_current(&f.v));
    f.key("r");
    f.run_here();
    println!("{:?}", f.status());
    assert!(f.status().iter().any(|s| s.contains("NothingSwings")), "{:?}", f.status());
}

/// HEAT-REST (SR1797): `r` in place of a face: the air on every face no other heat names.
#[test]
fn r_puts_the_air_on_the_rest() {
    let mut f = open(&kind_bar(20.0, 5.0, "", "heat heat1 study=t1 face=[extrude cap_start 0 0] held=80\n"));
    f.key("x");
    f.row_to("+ load");
    f.keys(&["Return", "Up", "Return"]);
    assert!(f.status()[0].contains(", or r for every face no other heat names; Esc cancels"), "{:?}", f.status());
    f.key("r");
    f.typed("50");
    f.key("Return");
    f.typed("0");
    f.key("Return");
    assert!(f.text().contains("heat heat2 study=t1 face=rest film=50 air=0\n"), "{}", f.text());
    assert!(f.rows().iter().any(|r| r.starts_with("heat heat2: loses 50 W/(m² K) to air at 0 K on every face no other heat names")), "{:?}", f.rows());
    drawn(&f.rows());
    f.key("r");
    f.run_here();
    let said = study::kind_lines(&f.v, f.v.study.kind.as_ref().unwrap());
    println!("{said:#?}");
    assert!(said.iter().any(|l| l == "heat heat2 is on the 5 faces no other heat names"));
}

/// FEA-WARMING (SR1800): a study with a time: its row, its lines, and `h`'s edit keeping it.
#[test]
fn a_study_with_a_time_says_so() {
    let mut f = open(&kind_bar(20.0, 5.0, " time=4", "heat heat1 study=t1 face=[extrude cap_start 0 0] held=80\n"));
    f.key("x");
    assert!(f.rows()[0].contains(" as its heat stands after 4 s;"), "{}", f.rows()[0]);
    f.key("r");
    f.run_here();
    let said = study::kind_lines(&f.v, f.v.study.kind.as_ref().unwrap());
    println!("{said:#?}");
    drawn(&said);
    assert!(said.iter().any(|l| l.starts_with("after 4.000 s: heat heat1 puts ")));
    f.row_to("study");
    f.keys(&["Return", "Return", "Return", "Return", "Return", "Return"]);
    assert!(f.text().contains(" time=4\n") && f.v.study.mode == study::Mode::Rows, "{}", f.text());
}

/// FEA-WARMING-ASKED (SR1847): the time of a study with heat is the last question of its row; no key is new.
#[test]
fn the_study_row_asks_when_its_heat_is_read() {
    let mut f = open(&kind_bar(20.0, 5.0, "", "heat heat1 study=t1 face=[extrude cap_start 0 0] held=80\n"));
    f.key("x");
    let to_the_time = |f: &mut F| {
        f.row_to("study");
        f.keys(&["Return", "Return", "Return", "Return", "Return"]);
        assert!(f.status()[0].starts_with("how its heat stands after how long (nothing typed: how long it takes comes next) (s): "), "{:?}", f.status());
    };
    let typed = |f: &mut F, t: &str| {
        for _ in 0..12 {
            f.key("BackSpace");
        }
        f.typed(t);
        f.key("Return");
    };
    to_the_time(&mut f);
    typed(&mut f, "-3");
    assert!(f.status().iter().any(|s| s.contains("one number of seconds over 0, or nothing")), "{:?}", f.status());
    typed(&mut f, "4");
    assert!(f.text().contains(" time=4\n") && f.rows()[0].contains("as its heat stands after 4 s;"), "{}", f.text());
    // Kept as it stands.
    to_the_time(&mut f);
    f.key("Return");
    assert!(f.text().contains(" time=4\n"));
    // How long it takes instead: the time given up, the next question answered.
    to_the_time(&mut f);
    typed(&mut f, "");
    assert!(f.status()[0].starts_with("how long until every place is so much warmer, under 0 cooler"), "{:?}", f.status());
    typed(&mut f, "0");
    assert!(f.status().iter().any(|s| s.contains("not 0 (under 0: cooler)")), "{:?}", f.status());
    typed(&mut f, "40");
    assert!(f.text().contains(" reach=40\n") && !f.text().contains("time="), "{}", f.text());
    drawn(&f.rows());
    // Neither: the heat settled.
    to_the_time(&mut f);
    typed(&mut f, "");
    typed(&mut f, "");
    assert!(!f.text().contains("time=") && !f.text().contains("reach="), "{}", f.text());
    // Not asked where it could not stand: natural frequencies chosen, a study that swings, or no heat.
    f.row_to("study");
    f.keys(&["Return", "Return", "Return", "Right", "Return"]);
    assert!(f.status()[0].starts_with("modes"), "{:?}", f.status());
    f.key("Escape");
    for text in [kind_bar(20.0, 5.0, "", ""), kind_bar(20.0, 5.0, " cycle=reversed", "heat heat1 study=t1 face=[extrude cap_start 0 0] held=80\n")] {
        let mut f = open(&text);
        f.key("x");
        f.row_to("study");
        f.keys(&["Return", "Return", "Return", "Return", "Return"]);
        assert!(!f.status().iter().any(|s| s.contains("how long")), "{:?}", f.status());
    }
}
