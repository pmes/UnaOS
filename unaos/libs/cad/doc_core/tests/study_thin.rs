// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VOLMESH-FORECAST (LEDGER SR1542): a study of a thin part says what its mesh will cost before meshing starts, and a part
//! whose thin wall would take more than the machine's limit is refused before any round, naming the wall.

use doc_core::{Limits, Progress, Tol, read, replay, solve_study_watched};

const TEE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=20 y=0
point c sketch=s1 x=20 y=20
point d sketch=s1 x=0 y=20
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude pl sketch=s1 outer=l1 dir=[0 0 1] length=1
sketch s2 o=[0 0 1] z=[0 0 1] x=[1 0 0]
point e sketch=s2 x=0 y=9.5
point f sketch=s2 x=20 y=9.5
point g sketch=s2 x=20 y=10.5
point k sketch=s2 x=0 y=10.5
line m1 sketch=s2 a=e b=f
line m2 sketch=s2 a=f b=g
line m3 sketch=s2 a=g b=k
line m4 sketch=s2 a=k b=e
extrude rb sketch=s2 outer=m1 dir=[0 0 1] length=8 as=join into=pl
material mat of=pl lib=steel-s235
study t1 of=pl h=2.3
support base study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]
load top study=t1 face=[operand 1 [extrude cap_end 0 0]] force=[0 10 0]
";

fn study() -> doc_core::StudyOut {
    let doc = read(TEE).unwrap();
    let r = replay(&doc, Tol::default());
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    r.studies[0].clone()
}

#[test]
fn a_thin_part_says_its_cost_before_meshing() {
    let st = study();
    let mut words: Vec<String> = Vec::new();
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        true
    };
    let solved = solve_study_watched(&st, Limits::new(400_000, 1 << 30), Tol::default(), &mut w);
    let first = words.iter().find(|x| x.starts_with("meshing: about ")).expect("the forecast is said");
    let at_first = words.iter().position(|x| x == first).unwrap();
    let round = words.iter().position(|x| x.starts_with("meshing (round 1")).expect("the rounds are said");
    println!("{first}");
    assert!(at_first < round, "said before the first round");
    assert!(first.contains(" elements, about ") && first.contains(" MB, seconds"), "{first}");
    assert!(first.contains("; the thinnest wall 1.000 mm between [operand 0 [extrude cap_start 0 0]] and ["), "{first}");
    let s = solved.unwrap();
    println!("{} T10, peak {:.3} MPa", s.mesh.mesh().tets.len(), s.peak.peak);
}

#[test]
fn a_thin_wall_past_the_limit_is_refused_before_meshing() {
    let st = study();
    let mut rounds = 0;
    let mut w = |p: &Progress| {
        if p.words.starts_with("meshing (round") {
            rounds += 1;
        }
        true
    };
    let e = solve_study_watched(&st, Limits::new(500, 1 << 30), Tol::default(), &mut w).map(|_| ()).unwrap_err().to_string();
    println!("{e}");
    assert_eq!(rounds, 0, "refused before any round");
    assert!(e.contains("ThinWall: the wall between [operand 0 [extrude cap_start 0 0]] and [") && e.contains("is 1.000 mm thick at (") && e.contains("past the limit of 500"), "{e}");
}
