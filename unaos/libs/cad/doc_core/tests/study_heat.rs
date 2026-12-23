// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-CONDUCTION (SR1736): the document's word for heat, `heat <id> study= face= held= | power= | film= air=`: read, written,
//! replayed, solved alone and before a stress, on one body and on glued ones, and refused in words where a study cannot take it.

use doc_core::{Doc, KindAnswer, Limits, StudyFault, Tol, What, read, replay, solve_kind_watched, solve_study, write};

const TOL: Tol = Tol::DEFAULT;
const LIM: Limits = Limits::new(200_000, 1 << 30);

/// Two 10 x 10 x 10 boxes, one on the other: `low` steel, `high` aluminium.
fn two(study: &str, rest: &str) -> String {
    let sq = |s: &str, z: f64| {
        format!(
            "sketch {s} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {s}a sketch={s} x=0 y=0\npoint {s}b sketch={s} x=10 y=0\npoint {s}c sketch={s} x=10 y=10\n\
             point {s}d sketch={s} x=0 y=10\nline {s}1 sketch={s} a={s}a b={s}b\nline {s}2 sketch={s} a={s}b b={s}c\nline {s}3 sketch={s} a={s}c b={s}d\n\
             line {s}4 sketch={s} a={s}d b={s}a\n"
        )
    };
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}{}extrude low sketch=p outer=p1 dir=[0 0 1] length=10\nextrude high sketch=q outer=q1 dir=[0 0 1] length=10\n\
         material m1 of=low lib=steel-s235\nmaterial m2 of=high lib=al-6061-t6\nstudy t1 {study}\n{rest}",
        sq("p", 0.0),
        sq("q", 10.0)
    )
}

const FOOT: &str = "face=[extrude cap_start 0 0]";
const TOP: &str = "face=[extrude cap_end 0 0]";

fn studied(text: &str) -> doc_core::StudyOut {
    let d: Doc = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    r.studies[0].clone()
}

#[test]
fn heat_reads_writes_and_replays() {
    let rest = format!("heat h1 study=t1 {FOOT} held=80\nheat h2 study=t1 {TOP} power=-2.5\nheat h3 study=t1 face=[swept extrude p1] film=10 air=-5\n");
    let text = two("of=low h=5", &rest);
    assert_eq!(write(&read(&text).unwrap()), text);
    let s = studied(&text);
    assert!(s.heats.len() == 3 && s.heat_on == [0, 0, 0] && s.heat_alone());
    assert!(matches!(s.heats[1].1, fea_core::Heat::Power { watts, .. } if watts == -2.5));
    assert!(matches!(s.heats[2].1, fea_core::Heat::Film { h, air, .. } if (h, air) == (10.0, -5.0)));
    // On one body of several by its name, and beside an expression.
    let text = two("of=[low high] h=5", &format!("heat h1 study=t1 {FOOT} held=80 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n"));
    assert_eq!(write(&read(&text).unwrap()), text);
    assert_eq!(studied(&text).heat_on, [0, 1]);
    let text = two("of=low h=5", &format!("heat h1 study=t1 {FOOT} held=(t)\n")).replace("material m1", "param t value=80\nmaterial m1");
    assert!(write(&read(&text).unwrap()).contains("held=(t)"));
    assert!(matches!(studied(&text).heats[0].1, fea_core::Heat::Held { at, .. } if at == 80.0));
}

#[test]
fn what_heat_does_not_go_with_is_said() {
    let hot = format!("heat h1 study=t1 {FOOT} held=80\n");
    let refused = |study: &str, rest: &str| {
        let e = read(&two(study, rest)).unwrap_err();
        println!("{e}");
        (e.what.clone(), e.to_string())
    };
    let (what, said) = refused("of=low h=5 kind=modal", &hot);
    assert_eq!(what, What::HeatOnKind { study: "t1".into(), kind: "modal".into() });
    assert!(said.contains("heat enters a stress study only"));
    // SR1761: beside `cycle=` it is read now, a load that stands.
    let d = read(&two("of=low h=5 cycle=reversed", &hot)).unwrap();
    assert!(replay(&d, d.tol).studies[0].some_stand());
    let (load, contact) = ("load w study=t1 temperature=20\n", "contact c1 study=t1 of=[low high]\n");
    for rest in [format!("{hot}{load}"), format!("{load}{hot}")] {
        let (what, said) = refused("of=low h=5", &rest);
        assert_eq!(what, What::HeatAndTemperature { study: "t1".into(), load: "w".into() });
        assert!(said.contains("both say how hot the part is"));
    }
    let on = format!("heat h1 study=t1 {FOOT} held=80 body=low\n");
    for rest in [format!("{on}{contact}"), format!("{contact}{on}")] {
        let (what, said) = refused("of=[low high] h=5", &rest);
        assert_eq!(what, What::HeatWithContact { study: "t1".into(), contact: "c1".into() });
        assert!(said.contains("how much heat crosses two faces that only touch is not known here"));
    }
    assert!(refused("of=low h=5", &format!("heat h1 study=t1 {FOOT}\n")).1.contains("carries 0 of held, power, film; it carries exactly one"));
    assert!(refused("of=low h=5", &format!("heat h1 study=t1 {FOOT} held=1 power=2\n")).1.contains("carries 2 of held, power, film (held, power)"));
    assert_eq!(refused("of=low h=5", &format!("heat h1 study=t1 {FOOT} film=0 air=0\n")).0, What::BadValue { key: "film".into() });
    assert!(matches!(refused("of=low h=5", &format!("heat h1 study=t1 {FOOT} film=5\n")).0, What::MissingKey(k) if k == "air"));
}

fn alone(text: &str) -> doc_core::KindSolved {
    solve_kind_watched(&studied(text), LIM, TOL, &mut |_| true).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn heat_alone_answers_temperatures() {
    // 80 K under a 10 mm steel slab, 500 W/(m2 K) to air at 0 over it: two resistances.
    let k = alone(&two("of=low h=2.5", &format!("heat h1 study=t1 {FOOT} held=80\nheat h2 study=t1 {TOP} film=500 air=0\n")));
    let KindAnswer::Heat(h) = &k.answer else { panic!("temperatures") };
    let q = 80.0 / (10.0 / 0.0533 + 1.0 / 500e-6);
    println!("{:#?}\n{:?}", k.lines(), doc_core::kind_trust_lines(&k, 0));
    assert!((h.temperatures.into[0] - 100.0 * q).abs() < 1e-9 && (h.temperatures.coldest.value - q / 500e-6).abs() < 1e-9);
    assert!(h.drawn.len() == k.mesh.mesh().nodes.len() && k.answer.draws() && k.answer.count() == 0);
    assert!(k.lines()[1].starts_with("heat h1 puts 3.657 W into the part; heat h2 takes 3.657 W out of it"));
    assert!(k.lines()[2].starts_with("steel-s235 conducts 53.3 W/(m K) (recalled, "));
    let t = doc_core::kind_trust_lines(&k, 0);
    assert!(t.len() == 1 && t[0].starts_with("on the coarser mesh") && t[0].ends_with("apart from this by 0 K, 0 K and 0 W"), "{t:?}");
    // Two metals glued: the bond by both, each body's nodes side by side.
    let k = alone(&two("of=[low high] h=2.5", &format!("heat h1 study=t1 {FOOT} held=90 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n")));
    let KindAnswer::Heat(h) = &k.answer else { panic!("temperatures") };
    let q = 90.0 / (10.0 / 0.0533 + 10.0 / 0.167);
    assert!((h.temperatures.into[0] - 100.0 * q).abs() < 1e-9);
    let m = k.mesh.mesh();
    assert_eq!(h.drawn.len(), m.nodes.len());
    let bond: Vec<f64> = m.nodes.iter().zip(&h.drawn).filter(|x| x.0.z == 10.0).map(|x| *x.1).collect();
    assert!(bond.len() > 8 && bond.iter().all(|t| (t - (90.0 - q * 10.0 / 0.0533)).abs() < 1e-9), "{bond:?}");
    let said = k.lines();
    println!("{said:#?}");
    assert!(said[2].contains("steel-s235 conducts 53.3") && said[2].contains("al-6061-t6 conducts 167 W/(m K) (recalled") && said[3].starts_with("heat crosses a glued face whole"));
}

/// Held on every side, 80 K at the foot and 0 at the top: sigma_zz one along the bar, by the mean of the temperature.
#[test]
fn heat_with_supports_is_a_load() {
    let rollers: String = ["[extrude cap_start 0 0]", "[extrude cap_end 0 0]", "[swept extrude p1]", "[swept extrude p2]", "[swept extrude p3]", "[swept extrude p4]"]
        .iter()
        .enumerate()
        .map(|(i, f)| format!("support s{i} study=t1 kind=roller face={f}\n"))
        .collect();
    let heats = format!("heat h1 study=t1 {FOOT} held=80\nheat h2 study=t1 {TOP} held=0\n");
    let s = studied(&two("of=low h=2.5", &format!("{rollers}{heats}")));
    assert!(!s.heat_alone());
    let r = solve_study(&s, LIM, TOL).unwrap_or_else(|e| panic!("{e}"));
    let (e, nu, a) = (210_000.0, 0.3, 12e-6);
    let want = -e * a * 40.0 / (1.0 - 2.0 * nu);
    // The side stress follows the place; the axial one does not.
    let worst = r.result.nodal_stress.iter().map(|g| (g[2] - want).abs()).fold(0.0, f64::max);
    println!("sigma_zz {want}: {worst:.1e}; {:#?}", r.heat.as_ref().unwrap().stress_lines());
    assert!(worst < 1e-6 * want.abs());
    let h = r.heat.unwrap();
    assert_eq!(h.coarse.map(|c| c[0]), Some(80.0), "the coarser mesh answered too");
    let said = h.stress_lines();
    assert!(said.iter().any(|l| l.starts_with("the stress is of the temperature at each element's corners")) && said.last().unwrap().contains("strength at room temperature"));
}

#[test]
fn a_refusal_names_the_heat() {
    let said = |rest: &str, lib: &str| {
        let s = studied(&two("of=low h=5", rest).replace("of=low lib=steel-s235", &format!("of=low lib={lib}")));
        match solve_kind_watched(&s, LIM, TOL, &mut |_| true) {
            Err(StudyFault::Fea { id, said, .. }) => {
                println!("{said}");
                (id, said)
            }
            other => panic!("{:?}", other.map(|k| k.lines())),
        }
    };
    let (id, w) = said(&format!("heat hot study=t1 {FOOT} held=80\nheat side study=t1 face=[swept extrude p1] held=10\n"), "steel-s235");
    assert!(id == "side" && w.contains("heat side and heat hot keep two faces that meet at different temperatures"));
    let (id, w) = said(&format!("heat hot study=t1 {FOOT} held=80\nheat more study=t1 {FOOT} power=10\n"), "steel-s235");
    assert!(id == "more" && w.contains("heat more and heat hot are on one face"));
    assert!(said(&format!("heat hot study=t1 {FOOT} power=80\n"), "steel-s235").1.contains("nothing says how hot the part is"));
    assert!(said(&format!("heat hot study=t1 {FOOT} held=80\n"), "steel-a36").1.contains("steel-a36 has no sourced conductivity"));
}
