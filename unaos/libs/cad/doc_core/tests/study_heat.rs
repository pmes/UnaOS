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
    // HEAT-JOINT (SR1798): beside a contact it is read now, either way round.
    let on = format!("heat h1 study=t1 {FOOT} held=80 body=low\n");
    for rest in [format!("{on}{contact}"), format!("{contact}{on}")] {
        let d = read(&two("of=[low high] h=5", &rest)).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty() && r.studies[0].contacts.len() == 1 && r.studies[0].heats.len() == 1);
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

/// HEAT-REST (SR1797): `face=rest`.
#[test]
fn air_on_the_rest_of_the_faces() {
    let given = format!("heat h1 study=t1 {FOOT} power=2.5 body=low\n");
    let text = two("of=[low high] h=5", &format!("{given}heat air study=t1 face=rest film=20 air=5\n"));
    assert_eq!(write(&read(&text).unwrap()), text);
    let s = studied(&text);
    assert!(matches!(s.heats[1].1, fea_core::Heat::Rest { h: 20.0, air: 5.0, every: true }));
    let k = alone(&text);
    println!("{:#?}", k.lines());
    // Four sides each, and the top: the foot is named, the glued face is inside.
    assert!(k.lines().iter().any(|l| l == "heat air is on the 9 faces no other heat names"));
    assert!(k.lines()[1].contains("heat air takes 2.500 W out of it"));
    let one = studied(&two("of=[low high] h=5", &format!("{given}heat air study=t1 face=rest film=20 air=5 body=high\n")));
    assert!(one.heat_on == [0, 1] && matches!(one.heats[1].1, fea_core::Heat::Rest { every: false, .. }));
    let e = read(&two("of=low h=5", "heat h1 study=t1 face=rest held=5\n")).unwrap_err();
    println!("{e}");
    assert!(matches!(&e.what, What::HeatRest { heat } if heat == "h1") && e.to_string().contains("only heat lost to air (film= air=) can be on all of those"));
    let twice = studied(&two("of=low h=5", "heat h1 study=t1 face=rest film=5 air=0\nheat h2 study=t1 face=rest film=5 air=0\n"));
    let e = solve_kind_watched(&twice, LIM, TOL, &mut |_| true).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "h2" && said.contains("heat h1 and heat h2 say the same kind of thing of one face")));
    let all: String = ["[extrude cap_start 0 0]", "[extrude cap_end 0 0]", "[swept extrude p1]", "[swept extrude p2]", "[swept extrude p3]", "[swept extrude p4]"].iter().enumerate().map(|(i, f)| format!("heat a{i} study=t1 face={f} film=5 air=0\n")).collect();
    let e = solve_kind_watched(&studied(&two("of=low h=5", &format!("{all}heat r study=t1 face=rest film=5 air=0\n"))), LIM, TOL, &mut |_| true).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "r" && said.contains("the other heats name every one of them")));
}

/// The heat sink of 23 statements, and with the rest in one: every temperature the same to the last bit. Its two ends carry no air in the
/// first, so the second says so of them.
#[test]
fn the_heat_sink_in_one_line_is_the_heat_sink_in_twenty_three() {
    let part = |f: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat").join(f)).unwrap().replace(" h=3", " h=6");
    let (long, short) = (part("feaheat/parts/heat-sink.vug"), part("feacoulomb/parts/heat-sink-rest.vug"));
    let count = |t: &str| t.lines().filter(|l| l.starts_with("heat ")).count();
    assert_eq!((count(&long), count(&short)), (24, 4));
    let lim = Limits { check_dofs: 0, ..LIM };
    let t = [long, short].map(|t| {
        let k = solve_kind_watched(&studied(&t), lim, TOL, &mut |_| true).unwrap_or_else(|e| panic!("{e}"));
        let KindAnswer::Heat(h) = k.answer else { panic!("temperatures") };
        h.temperatures
    });
    println!("{} nodes, hottest {} K and {} K; {:?} W", t[0].at.len(), t[0].hottest.value, t[1].hottest.value, t[1].into);
    assert!(t[0].at.iter().zip(&t[1].at).all(|(a, b)| a.to_bits() == b.to_bits()) && t[0].at.len() == t[1].at.len());
}

/// HEAT-JOINT (SR1798): `conductance=` on a contact: three resistances in a row; without it a sentence, and each body by itself.
#[test]
fn heat_crosses_a_contact() {
    let ends = format!("heat h1 study=t1 {FOOT} held=90 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n");
    let text = two("of=[low high] h=5", &format!("contact c1 study=t1 of=[low high] kind=slide conductance=4000\n{ends}"));
    assert_eq!(write(&read(&text).unwrap()), text);
    let k = alone(&text);
    println!("{:#?}", k.lines());
    let q = 90.0 / (10.0 / 0.0533 + 1.0 / 4e-3 + 10.0 / 0.167);
    let KindAnswer::Heat(h) = &k.answer else { panic!("temperatures") };
    assert!((h.temperatures.into[0] - 100.0 * q).abs() < 1e-9);
    assert!(k.lines().iter().any(|l| l.starts_with("contact c1 lets 18.09 W across from low to high, low the warmer there by 45.23 K on average, at 4000 W/(m² K) over the whole face they share, pressed or open")));
    assert!(!k.lines().iter().any(|l| l.contains("glued")));
    let k = alone(&text.replace(" conductance=4000", ""));
    assert!(k.lines().iter().any(|l| l == "contact c1 is taken as not conducting: nothing says how much heat crosses from low to high there (conductance=)"));
    let e = solve_kind_watched(&studied(&two("of=[low high] h=5", &format!("contact c1 study=t1 of=[low high]\nheat h1 study=t1 {FOOT} held=90 body=low\n"))), LIM, TOL, &mut |_| true).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { said, .. } if said.starts_with("HeatLooseBody: nothing says how hot high is")));
    assert!(matches!(read(&two("of=[low high] h=5", "contact c1 study=t1 of=[low high] conductance=0\n")).unwrap_err().what, What::BadValue { .. }));
}

/// A block tipped on the other opens along one side: the stress is of the heat over the whole face, and that is said.
#[test]
fn heat_over_a_joint_that_opens_is_said() {
    let text = |moment: u32| {
        two("of=[low high] h=5", &format!(
            "support foot study=t1 kind=fixed {FOOT} body=low\nsupport a study=t1 kind=point at=[0 0 10] axes=[x y]\nsupport b study=t1 kind=point at=[0 10 10] axes=[x]\nload down study=t1 {TOP} pressure=5 body=high\n\
             load tip study=t1 {TOP} moment=[0 {moment} 0] body=high\ncontact c1 study=t1 of=[low high] mu=0.3 conductance=3000\nheat h1 study=t1 {FOOT} held=20 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n"
        ))
    };
    let lim = Limits { check_dofs: 0, ..LIM };
    let r = solve_study(&studied(&text(1500)), lim, TOL).unwrap_or_else(|e| panic!("{e}"));
    let said = r.heat_over_gaps();
    println!("{:.1} of {:.1} mm2 pressed: {said:?}", r.contacts[0].answer.pressed, r.contacts[0].answer.area);
    assert!(said.len() == 1 && said[0].contains(" of contact c1 has opened, and heat was taken to cross there too"));
    let r = solve_study(&studied(&text(0)), lim, TOL).unwrap_or_else(|e| panic!("{e}"));
    assert!(r.contacts[0].answer.pressed < r.contacts[0].answer.area || r.heat_over_gaps().is_empty());
}

/// FEA-JOINT-HEAT (SR1904): `at=` beside `conductance=`: the heat across follows what presses the faces; both are worked out in turns.
#[test]
fn heat_across_a_contact_follows_what_presses_it() {
    let text = |press: f64, tip: u32, more: &str| {
        two(&format!("of=[low high] h=5{more}"), &format!(
            "support foot study=t1 kind=roller {FOOT} body=low\nsupport a study=t1 kind=point at=[0 0 0] axes=[x y]\nsupport b study=t1 kind=point at=[0 10 0] axes=[x]\nsupport c study=t1 kind=point at=[0 0 20] axes=[x y]\n\
             support d study=t1 kind=point at=[0 10 20] axes=[x]\nload down study=t1 {TOP} pressure={press} body=high\nload tip study=t1 {TOP} moment=[0 {tip} 0] body=high\n\
             contact c1 study=t1 of=[low high] kind=slide conductance=3000 at=5\nheat h1 study=t1 {FOOT} held=30 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n"
        ))
    };
    let d = read(&text(5.0, 0, "")).unwrap();
    assert!(write(&d).contains("contact c1 study=t1 of=[low high] kind=slide conductance=3000 at=5\n") && read(&write(&d)).unwrap() == d);
    assert_eq!(studied(&text(5.0, 0, "")).follows, vec![Some(5.0)]);
    let lim = Limits { check_dofs: 0, ..LIM };
    let go = |text: &str| {
        let mut said = String::new();
        let r = doc_core::solve_study_watched(&studied(text), lim, TOL, &mut |p| {
            said += &p.words;
            true
        });
        (r, said)
    };
    let mut watts = Vec::new();
    for (press, tip) in [(5.0, 0), (20.0, 0), (5.0, 1500)] {
        let (r, said) = go(&text(press, tip, ""));
        let r = r.unwrap_or_else(|e| panic!("{e}"));
        assert!(said.contains("temperatures and stress worked out in turns until they agree, 2 turns at the least and 12 at the most, else it is refused"));
        let h = r.heat.as_ref().unwrap();
        let j = &h.temperatures.joints[0];
        // By hand for an even pressure: three resistances in a row. (The two swell a little unevenly, which is in the turns.)
        let hand = 30.0 * 100.0 / (10.0 / 53.3 + 1e3 / (3000.0 * (press / 5.0f64).powf(0.95)) + 10.0 / 167.0) / 1e3;
        println!("{press} MPa, tipped by {tip}: {:.4} W, by hand pressed evenly {hand:.4}; {}", j.watts, h.lines.join("\n    "));
        assert!(tip > 0 || (j.watts / hand - 1.0).abs() < 0.02);
        assert!(h.lines.iter().any(|l| l.contains("worked out in turns, ") && l.contains("no pressure by more than 0.10 % of the highest")));
        assert!(h.lines.iter().any(|l| l.contains("3000 where it is pressed by 5 MPa, and as the 0.95th power")));
        assert_eq!(h.lines.iter().any(|l| l.contains("they are apart and nothing crosses")), tip > 0);
        assert!(r.heat_over_gaps().is_empty(), "nothing was taken to cross the gap");
        watts.push(j.watts);
    }
    assert!(watts[1] > watts[0] && watts[2] < watts[0]);
    // Heat alone, and heat over time, have nothing that says what presses the faces; and at= alone says nothing.
    let (e, _) = go(&text(5.0, 0, " time=60"));
    let e = e.map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "c1" && said.starts_with("HeatNotPressed: the heat from low to high is said to follow what presses them (at=)")));
    let bare = two("of=[low high] h=5", &format!("contact c1 study=t1 of=[low high] conductance=3000 at=5\nheat h1 study=t1 {FOOT} held=30 body=low\nheat h2 study=t1 {TOP} held=0 body=high\n"));
    let e = solve_kind_watched(&studied(&bare), LIM, TOL, &mut |_| true).map(|_| ()).unwrap_err();
    assert!(e.to_string().starts_with("HeatNotPressed"), "{e}");
    assert_eq!(read(&bare.replace(" conductance=3000", "")).unwrap_err().what, What::AtWithoutConductance { contact: "c1".into() });
}
