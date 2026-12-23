// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-WARMING (SR1800) through the document: `time=` and `reach=` on a study with heat: read, written, refused, answered as temperatures
//! and, where something holds the part, as the stress at the worst moment of the way.

use doc_core::{KindAnswer, Limits, StudyFault, StudyOut, Tol, What, read, replay, solve_kind_watched, solve_study_watched, write};
use fea_core::heat::warming::Until;

const LIM: Limits = Limits { check_dofs: 0, ..Limits::new(200_000, 1 << 30) };

/// A steel plate 40 x 40 x 10 whose two faces are cooled by 100 K.
fn plate(study: &str, rest: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch p o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint a sketch=p x=0 y=0\npoint b sketch=p x=40 y=0\npoint c sketch=p x=40 y=40\npoint d sketch=p x=0 y=40\n\
         line p1 sketch=p a=a b=b\nline p2 sketch=p a=b b=c\nline p3 sketch=p a=c b=d\nline p4 sketch=p a=d b=a\nextrude bar sketch=p outer=p1 dir=[0 0 1] length=10\nmaterial m of=bar lib=steel-s235\n\
         study t1 of=bar h=5{study}\n{rest}"
    )
}

const COLD: &str = "heat top study=t1 face=[extrude cap_end 0 0] film=20000 air=-100\nheat foot study=t1 face=[extrude cap_start 0 0] film=20000 air=-100\n";
const HELD: &str = "support s1 study=t1 kind=point at=[0 0 0] axes=[x y z]\nsupport s2 study=t1 kind=point at=[40 0 0] axes=[y z]\nsupport s3 study=t1 kind=point at=[0 40 0] axes=[z]\n";

fn studied(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(write(&d), text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    r.studies[0].clone()
}

#[test]
fn time_and_reach_read_write_and_are_refused() {
    assert_eq!(studied(&plate(" time=2.5", COLD)).until, Some(Until::Time(2.5)));
    assert_eq!(studied(&plate(" reach=-40", COLD)).until, Some(Until::Reach(-40.0)));
    assert_eq!(studied(&plate("", COLD)).until, None);
    let refused = |study: &str| {
        let e = read(&plate(study, COLD)).unwrap_err();
        println!("{e}");
        e.what
    };
    assert!(matches!(refused(" time=2 reach=50"), What::TimeAndReach { .. }));
    assert!(matches!(refused(" time=0"), What::BadValue { .. }) && matches!(refused(" time=-3"), What::BadValue { .. }) && matches!(refused(" reach=0"), What::BadValue { .. }));
    assert!(matches!(refused(" cycle=reversed time=2"), What::TimeOnOther { with, .. } if with == "cycle="));
    assert!(matches!(refused(" kind=modal time=2"), What::TimeOnOther { with, .. } if with == "kind=modal"));
    let e = solve_study_watched(&studied(&plate(" time=2", &format!("{HELD}load f study=t1 face=[extrude cap_end 0 0] pressure=1\n"))), LIM, Tol::DEFAULT, &mut |_| true).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(matches!(&e, StudyFault::Fea { said, .. } if said.contains("TimeWithoutHeat")));
}

#[test]
fn a_part_alone_answers_its_temperatures_after_a_time() {
    let mut said = String::new();
    let k = solve_kind_watched(&studied(&plate(" time=2", COLD)), LIM, Tol::DEFAULT, &mut |p| {
        if p.words.starts_with("meshed") {
            said = p.words.clone();
        }
        true
    })
    .unwrap_or_else(|e| panic!("{e}"));
    println!("{said}\n{:#?}", k.lines());
    assert!(said.ends_with("; 120 steps of the heat, the halved ones among them"), "{said}");
    let l = k.lines();
    assert!(l[1].starts_with("after 2.000 s: heat top takes ") && l[1].ends_with("; the rest warms the part or cools it"));
    assert!(l.iter().any(|l| l.starts_with("worked out in 80 steps, ") && l.contains("; with every step twice as long no place is ever more than ")));
    assert!(l.iter().any(|l| l.starts_with("steel-s235 takes up 439.8 J/(kg K) (recalled, EN 1993-1-2")));
    assert!(l.iter().any(|l| l.starts_with("every heat is taken to begin at once, on a part at one temperature all over")) && !l.iter().any(|l| l.contains("where the heat settles")));
    let k = solve_kind_watched(&studied(&plate(" reach=-60", COLD)), LIM, Tol::DEFAULT, &mut |_| true).unwrap();
    let KindAnswer::Heat(h) = &k.answer else { panic!("temperatures") };
    println!("{:#?}", k.lines());
    assert!((h.temperatures.hottest.value + 60.0).abs() < 0.01 && k.lines().iter().any(|l| l.starts_with("every place has cooled past -60.00 K after ")));
    let e = solve_kind_watched(&studied(&plate(" reach=-101", COLD)), LIM, Tol::DEFAULT, &mut |_| true).map(|_| ()).unwrap_err();
    println!("{e}");
    assert!(e.to_string().contains("the slowest settles at -100.0"));
}

/// Thrown in the cold it is stressed most soon after, and hardly at all at the end.
#[test]
fn a_held_part_answers_the_stress_at_its_worst_moment() {
    let mut said = String::new();
    let s = studied(&plate(" time=20", &format!("{HELD}{COLD}")));
    let r = solve_study_watched(&s, LIM, Tol::DEFAULT, &mut |p| {
        if p.words.starts_with("meshed") {
            said = p.words.clone();
        }
        true
    })
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(said.ends_with("; 120 steps of the heat, the halved ones among them; the stress solved 14 to 17 times over"), "{said}");
    let h = r.heat.as_ref().unwrap();
    let w = h.warming.as_ref().unwrap();
    println!("{:?}\n{:#?}", w.stress, h.stress_lines());
    let top = w.stress.iter().map(|x| x.1).fold(0.0, f64::max);
    let at = w.stress.iter().find(|x| x.1 == top).unwrap().0;
    assert!(w.stress.len() >= 14 && w.stress.len() <= 16 && w.stress.windows(2).all(|p| p[0].0 < p[1].0));
    assert!(at > 0.05 && at < 2.0 && w.stress.last().unwrap().1 < 0.3 * top && w.end == 20.0);
    // The result shown is of that moment: its stress, its temperatures.
    assert!(r.result.worst.von_mises == top && h.temperatures.when == Some(at));
    assert!((w.rough.unwrap() / top - 1.0).abs() < 0.02 && w.rough.unwrap() != top);
    let l = h.stress_lines();
    assert!(l[0].starts_with("the highest stress on the way is ") && l[0].contains(" after the heat began; at the end, 20.00 s, it is "));
    assert!(l[1].contains(" times; it was ") && l[1].ends_with(": the true highest is between those two, and no more is known of when"));
    assert!(l[2].starts_with("with every step of the time twice as long it is ") && l[2].ends_with(" away)"));
}
