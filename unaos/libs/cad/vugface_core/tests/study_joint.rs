// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-BOLT (SR1843) on the study screen: a bolt among the loads, the step a load goes on in, and what is said of the joint: each figure against
//! the joint diagram by hand (the share, 0.23139, is this drawing's own, read from doc_core's tests/study_joint.rs).

mod study_common;
use doc_core::{LoadKind, Stmt};
use study_common::*;
use vugface_core::study::{self, BOLT_KIND, Mode, What, joint};

/// doc_core's yoke (tests/study_joint.rs): a head and a nut, a shank between their middles, a post on each side of it.
const PARTS: &str = "sketch hs o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n\
point hp0 sketch=hs x=-14 y=-10\n\
point hp1 sketch=hs x=14 y=-10\n\
point hp2 sketch=hs x=14 y=0\n\
point hp3 sketch=hs x=7 y=0\n\
point hp4 sketch=hs x=7 y=-4\n\
point hp5 sketch=hs x=-7 y=-4\n\
point hp6 sketch=hs x=-7 y=0\n\
point hp7 sketch=hs x=-14 y=0\n\
line hl0 sketch=hs a=hp0 b=hp1\n\
line hl1 sketch=hs a=hp1 b=hp2\n\
line hl2 sketch=hs a=hp2 b=hp3\n\
line hl3 sketch=hs a=hp3 b=hp4\n\
line hl4 sketch=hs a=hp4 b=hp5\n\
line hl5 sketch=hs a=hp5 b=hp6\n\
line hl6 sketch=hs a=hp6 b=hp7\n\
line hl7 sketch=hs a=hp7 b=hp0\n\
extrude head sketch=hs outer=hl0 dir=[0 -1 0] length=10\n\
sketch ns o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n\
point np0 sketch=ns x=-14 y=20\n\
point np1 sketch=ns x=-7 y=20\n\
point np2 sketch=ns x=-7 y=24\n\
point np3 sketch=ns x=7 y=24\n\
point np4 sketch=ns x=7 y=20\n\
point np5 sketch=ns x=14 y=20\n\
point np6 sketch=ns x=14 y=30\n\
point np7 sketch=ns x=-14 y=30\n\
line nl0 sketch=ns a=np0 b=np1\n\
line nl1 sketch=ns a=np1 b=np2\n\
line nl2 sketch=ns a=np2 b=np3\n\
line nl3 sketch=ns a=np3 b=np4\n\
line nl4 sketch=ns a=np4 b=np5\n\
line nl5 sketch=ns a=np5 b=np6\n\
line nl6 sketch=ns a=np6 b=np7\n\
line nl7 sketch=ns a=np7 b=np0\n\
extrude nut sketch=ns outer=nl0 dir=[0 -1 0] length=10\n\
sketch cs o=[0 0 -7.0] z=[0 0 1] x=[1 0 0]\n\
point co sketch=cs x=0 y=0\n\
circle cc sketch=cs centre=co r=3\n\
extrude shank sketch=cs outer=cc dir=[0 0 1] length=34.0\n\
boolean half op=union a=head b=shank\n\
boolean bolt op=union a=half b=nut\n\
sketch lefts o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
point leftp0 sketch=lefts x=-14 y=-5\n\
point leftp1 sketch=lefts x=-7 y=-5\n\
point leftp2 sketch=lefts x=-7 y=5\n\
point leftp3 sketch=lefts x=-14 y=5\n\
line leftl0 sketch=lefts a=leftp0 b=leftp1\n\
line leftl1 sketch=lefts a=leftp1 b=leftp2\n\
line leftl2 sketch=lefts a=leftp2 b=leftp3\n\
line leftl3 sketch=lefts a=leftp3 b=leftp0\n\
extrude left sketch=lefts outer=leftl0 dir=[0 0 1] length=20\n\
sketch rights o=[0 0 0] z=[0 0 1] x=[1 0 0]\n\
point rightp0 sketch=rights x=7 y=-5\n\
point rightp1 sketch=rights x=14 y=-5\n\
point rightp2 sketch=rights x=14 y=5\n\
point rightp3 sketch=rights x=7 y=5\n\
line rightl0 sketch=rights a=rightp0 b=rightp1\n\
line rightl1 sketch=rights a=rightp1 b=rightp2\n\
line rightl2 sketch=rights a=rightp2 b=rightp3\n\
line rightl3 sketch=rights a=rightp3 b=rightp0\n\
extrude right sketch=rights outer=rightl0 dir=[0 0 1] length=20\n\
material m1 of=bolt lib=steel-s235\n\
material m2 of=left lib=steel-s235\n\
material m3 of=right lib=steel-s235\n\n";

const HELD: &str = "support floor study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude hl0]]] body=bolt\ncontact c1 study=t1 of=[bolt left] mu=0.2\ncontact c2 study=t1 of=[bolt right] mu=0.2\n\
                    load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000 body=bolt\n";

fn doc(study: &str, rest: &str) -> String {
    format!("{HEAD}{PARTS}study t1 of=[bolt left right] h=14 quarter=2{study}\n{HELD}{rest}")
}

fn up(n: f64) -> String {
    format!("load up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 {n}] body=bolt\n")
}

fn lines(text: &str) -> (F, Vec<String>) {
    let mut f = open_at(text, (900, 700));
    f.key("x");
    f.key("r");
    f.run_here();
    let s = f.v.study.shown.as_ref().unwrap_or_else(|| panic!("{:?}", f.status()));
    let l = study::result_lines(&f.v, s);
    l.iter().for_each(|x| println!("{x}"));
    println!();
    (f, l)
}

/// The number in the line that has all of `with`, behind `lead`.
fn said(l: &[String], with: &[&str], lead: &str) -> f64 {
    let x = l.iter().find(|x| with.iter().all(|w| x.contains(w))).unwrap_or_else(|| panic!("no line with {with:?}"));
    let at = x.find(lead).unwrap_or_else(|| panic!("{lead:?} in {x}")) + lead.len();
    let n: String = x[at..].chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e')).collect();
    n.trim_end_matches('.').parse().unwrap_or_else(|_| panic!("a number behind {lead:?} in {x}"))
}

fn has_in(l: &[String], w: &str) {
    assert!(l.iter().any(|x| x.contains(w)), "no {w:?}");
}

#[test]
fn a_joint_loaded_and_shut_says_its_bolt_and_its_clamp() {
    let (mut f, l) = lines(&doc("", &up(1000.0)));
    let has = |w: &str| assert!(l.iter().any(|x| x.contains(w)), "no {w:?}");
    has("put on in 2 steps: 1 tight, then 2 up; within a step all goes on together");
    has("bolt bolt (tight): tightened to 5000 N, 5000 N asked for");
    // By hand: 5000 + 0.23139 x 1000 on the bolt, and that less 1000 on the two posts together at either end.
    let bolt = said(&l, &["bolt bolt pulls with"], "pulls with ");
    assert!((bolt - 5231.39).abs() < 1.0, "{bolt}");
    let more = said(&l, &["bolt bolt pulls with"], "after step 2: ");
    assert!((more - 231.39).abs() < 0.1, "{more}");
    let clamp = |c: &str| said(&l, &[c, "of clamp left"], &format!("{c}: "));
    let (a, b) = (clamp("contact c1"), clamp("contact c2"));
    assert!((a + b - 4231.39).abs() < 2.0, "{a} and {b}");
    has("at its two ends, of the ");
    has(", the least of it ");
    has("has not opened further: ");
    has("contact c1 has not slid");
    has("nothing pushes it along, and friction could carry 846.0 N (its coefficient 0.2000 times the clamp)");
    // What is always said.
    has(joint::NOT_IN_IT);
    // FEA-THREAD (SR1902): the thread, by hand: 5231.39 N over 20.12 mm2 is 260 MPa and the bending comes on top, so it yields where the shank does not.
    has("bolt bolt in its thread, M6 x 1, cut; nothing on it says how it was made, so the worse is taken, the coarse pitch of its size (recalled): 20.12 mm² there, and the most it is stressed to");
    let y = said(&l, &["bolt bolt in its thread"], ": factor ");
    assert!(y < 235.0 / (5231.39 / 20.123) && y > 0.8, "{y}");
    assert!(l[1].starts_with("lower still in the thread of bolt bolt, which is not drawn: ") && l[1].ends_with(" against yield (below)"), "{}", l[1]);
    has("reduced to the 44 corners of the contact faces; the steps settled in ");
    assert!(!l.iter().any(|x| x.contains("put on once and all together")), "that is said of a study in one step");
    // FEA-RIM-AREA (SR1852): corners of a round rim that show no pressure are said, never silently left out. This drawing has none: set by hand.
    assert!(!l.iter().any(|x| x.contains("too thin")));
    f.v.study.shown.as_mut().unwrap().solved.contacts[0].answer.thin = 2;
    has_in(&study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap()), "2 corners of the face at c1 are too thin to show a pressure; refine the face");
    // Lifted off at one end only (a bracket under a bolt's head, lifted by its middle), which this drawing cannot do: set here by hand.
    assert!(!l.iter().any(|x| x.contains("OPENED")));
    let c = &mut f.v.study.shown.as_mut().unwrap().solved.joint.as_mut().unwrap().steps[1][0];
    c.force -= c.back;
    c.back = 0.0;
    let l = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    has_in(&l, "contact c1: the joint has OPENED at one of the two ends: nothing presses there now");
    has_in(&l, " N and 0 N of clamp left between bolt and ");
    assert!(!l.iter().any(|x| x.contains("contact c2: the joint has OPENED")));
}

#[test]
fn a_joint_opened_and_one_slid_say_so() {
    // Past 5000 / (1 - 0.23139) = 6505 N it is open, and the bolt has it all.
    let (_, l) = lines(&doc("", &up(7000.0)));
    for c in ["c1", "c2"] {
        assert!(l.iter().any(|x| x.starts_with(&format!("contact {c}: the joint has OPENED between bolt and ")) && x.contains("nothing does now")), "{c}");
    }
    assert!((said(&l, &["bolt bolt pulls with"], "pulls with ") - 7000.0).abs() < 1.0);
    assert!(!l.iter().any(|x| x.contains("MPa on average")), "nothing more is said of a contact that has opened");
    // A post pushed along: the head leans with it, so its clamp falls to 4,661 N at its two ends together, and 0.2 of that is 932 N.
    let (mut f, l) = lines(&doc("", "load side study=t1 face=[swept extrude leftl1] force=[-920 0 0] body=left\n"));
    let most = said(&l, &["contact c1 has not slid as a whole"], "of the ");
    println!("{most} N at the most");
    assert!((most - 932.0).abs() < 1.0 && l.iter().any(|x| x.contains("contact c1 has not slid as a whole: places creep, by 0.09") && x.contains("friction carries 920.0 N along it")));
    assert!(!l.iter().any(|x| x.contains("SLID")));
    // Between that and the refusal below every place gives all it has; which load does that is a matter of a newton, so it is set here by hand.
    let shown = f.v.study.shown.as_mut().unwrap();
    let rub = shown.solved.contacts[0].answer.rub.as_mut().unwrap();
    rub.used = rub.most;
    let l = study::result_lines(&f.v, f.v.study.shown.as_ref().unwrap());
    let x = l.iter().find(|x| x.contains("contact c1 has SLID, all of it, by up to 0.09")).expect("slid");
    assert!(x.contains("Count on friction alone, and tighten more or load less") && !l.iter().any(|x| x.contains("contact c2 has SLID")));
    // Past it no answer is given.
    let mut f = open_at(&doc("", "load side study=t1 face=[swept extrude leftl1] force=[-950 0 0] body=left\n"), (900, 700));
    f.key("x");
    f.key("r");
    f.run_here();
    println!("{:?}", f.status());
    assert!(f.v.study.shown.is_none() && f.status().iter().any(|s| s.contains("ContactSlips") || s.contains("JointNotSettled")));
}

#[test]
fn a_swinging_joint_says_what_the_bolt_feels() {
    let (mut f, l) = lines(&doc(" cycle=zero-to-max", &up(1000.0)));
    let has = |w: &str| assert!(l.iter().any(|x| x.contains(w)), "no {w:?}");
    has("bolt: fatigue, up put on and taken off, tight standing: factor ");
    // By hand 0.23139 x 1000, but for what the first round lets the joint settle.
    let swing = said(&l, &["bolt: bolt bolt feels a swing of"], "feels a swing of ");
    assert!((swing - 231.39).abs() < 0.02 * 231.39, "{swing}");
    // FEA-THREAD (SR1902): the lowest of three governs and is said first, with where; each has its own line.
    let x = l.iter().find(|x| x.contains("which governs: ")).expect("which governs");
    assert!(x.starts_with("bolt: fatigue, up put on and taken off, tight standing: factor ") && x.contains(" in the thread, which governs: ") && x.contains(" under the head, ") && x.ends_with(" in the plain shank"), "{x}");
    has("bolt: in the thread: factor ");
    has("MPa, and what swings counts 2.800 times (cut thread)");
    has("bolt: under the head: factor ");
    has("MPa, and what swings counts 2.100 times");
    has("bolt: in the plain shank: factor ");
    has(joint::NOTCHED);
    assert!(!l.iter().any(|x| x.contains(joint::SHANK_ONLY)));
    has("against yield in the thread, not ");
    has("the figures here are of the joint bedded in: step 2 was put on and taken back 2 times before nothing in it slid on any more and its forces came back within 1.00 %");
    assert!(!l.iter().any(|x| x.contains("lets go altogether")));
    // It was solved for this one way of swinging: another has to be run.
    f.key("c");
    assert!(!study::is_current(&f.v));
    // FEA-WALK (SR1901): tightened to 200 N the lift takes all of the clamp each time, and that is said.
    let (_, l) = lines(&doc(" cycle=zero-to-max", &up(1000.0)).replace("preload=5000", "preload=200"));
    has_in(&l, "contact c1 lets go altogether each time the load comes: nothing holds bolt and left together for that moment, and whether the joint creeps along from one time to the next is not worked out; tighten it more");
    has_in(&l, "contact c2 lets go altogether");
}

#[test]
fn a_bolt_and_a_step_are_put_in_from_the_loads() {
    let mut f = open_at(&doc("", &up(1000.0)), (900, 700));
    f.key("x");
    let rows = f.rows();
    println!("{}", rows.join("\n"));
    let at = |f: &F, w: &str| f.rows().iter().position(|r| r.starts_with(w)).unwrap_or_else(|| panic!("no row {w}"));
    assert!(rows[at(&f, "load tight")].starts_with("load tight: a bolt tightened to 5000 N along on [operand 0 [operand 1 [swept extrude cc]]] of bolt"));
    // The bolt's own force, and no step asked of the only bolt there is.
    let go = |f: &mut F, w: &str| {
        f.v.study.row = at(f, w);
        f.key("Return");
        f.key("Return");
    };
    let type_in = |f: &mut F, now: &str| {
        f.typed(now);
        f.key("Return");
    };
    go(&mut f, "load tight");
    type_in(&mut f, "6000");
    assert!(f.text().contains("preload=6000 body=bolt\n"), "{:?}", f.status());
    // FEA-THREAD (SR1902): Left / Right say how its thread was made; nothing said is a cut one, and the row says so.
    assert!(f.rows()[at(&f, "load tight")].contains(", its thread taken as cut (Left / Right: rolled, or none)"));
    f.v.study.row = at(&f, "load tight");
    for (key, text, row) in [("Right", "preload=6000 thread=rolled body=bolt\n", ", its thread rolled"), ("Right", "preload=6000 thread=none body=bolt\n", ", with no thread"), ("Right", "preload=6000 thread=cut body=bolt\n", ", its thread cut"), ("Left", "preload=6000 thread=none body=bolt\n", ", with no thread"), ("Left", "preload=6000 thread=rolled body=bolt\n", ", its thread rolled"), ("Left", "preload=6000 body=bolt\n", ", its thread taken as cut")] {
        f.key(key);
        assert!(f.text().contains(text) && f.rows()[at(&f, "load tight")].contains(row), "{key}: {text}: {:?}", f.status());
    }
    // A load beside it is asked for its step; nothing typed is after the bolt.
    go(&mut f, "load up");
    f.key("Return");
    let Mode::Draft(d) = f.v.study.mode.clone() else { panic!("{:?}", f.v.study.mode) };
    println!("{}", study::prompt(&d));
    assert!(study::prompt(&d).starts_with("the step it goes on in, from 1 (nothing typed: a bolt first, all else after the last bolt): _"));
    type_in(&mut f, "0");
    assert!(f.status().iter().any(|s| s.contains("a whole number from 1")));
    type_in(&mut f, "2");
    assert!(f.text().contains("force=[0 0 1000] step=2 body=bolt\n"), "{}", f.text());
    assert!(f.rows()[at(&f, "load up")].contains(", in step 2"));
    // Taken out again.
    go(&mut f, "load up");
    f.key("Return");
    type_in(&mut f, "");
    assert!(f.text().contains("force=[0 0 1000] body=bolt\n"));
    // FEA-BOLT-HEAT (SR1905): warmth has a step too, and all of a study's heat the same one: the others follow.
    let mut h = open_at(&doc("", "heat in study=t1 face=[operand 0 [operand 0 [swept extrude hl0]]] held=80 body=bolt\nheat out study=t1 face=[operand 1 [swept extrude nl6]] held=0 step=2 body=bolt\n"), (900, 700));
    h.key("x");
    go(&mut h, "heat out");
    h.key("Return");
    let Mode::Draft(d) = h.v.study.mode.clone() else { panic!("{:?}", h.v.study.mode) };
    assert!(study::prompt(&d).starts_with("the step it goes on in, from 1 "), "{}", study::prompt(&d));
    type_in(&mut h, "3");
    assert!(h.text().contains("held=80 step=3 body=bolt\n") && h.text().contains("held=0 step=3 body=bolt\n"), "{:?} {}", h.status(), h.text());
    assert!(h.rows()[at(&h, "heat in")].contains(", in step 3"), "{}", h.rows().join("\n"));
    let mut h = open_at(&doc("", "load cold study=t1 temperature=-20\n"), (900, 700));
    h.key("x");
    go(&mut h, "load cold");
    type_in(&mut h, "2");
    assert!(h.text().contains("temperature=-20 step=2\n") && h.rows()[at(&h, "load cold")].contains(", in step 2"), "{:?}", h.status());
    // In the chooser it stands after the loads and before the heats: three heats are gone past from the end.
    f.v.study.row = at(&f, "+ load");
    f.key("Return");
    f.keys(&["Up", "Up", "Up", "Up"]);
    assert!(matches!(f.v.study.mode, Mode::Choose { at, .. } if at == BOLT_KIND));
    f.key("Return");
    assert!(matches!(&f.v.study.mode, Mode::Draft(d) if matches!(d.what, What::Load(LoadKind::Preload { .. })) && study::prompt(d).starts_with("click a face for the preload load")));
    let bolts = f.v.design.journal.doc.stmts.iter().filter(|s| matches!(s.plain(), Stmt::Load { kind: LoadKind::Preload { .. }, .. })).count();
    assert_eq!(bolts, 1);
}

/// FEA-BOLT-HEAT (SR1905): aluminium posts on a steel bolt lose their clamp in the cold, and at last all of it: tightened to 800 N, held free to shrink, they
/// are loose 37.3 K colder (doc_core's tests/study_joint.rs has the hand's sum).
#[test]
fn a_joint_that_the_cold_lets_go() {
    let cold = |t: f64| {
        doc("", &format!("support a study=t1 kind=point at=[-14 5 -10] axes=[x y]\nsupport b study=t1 kind=point at=[14 5 -10] axes=[y]\nload cold study=t1 temperature={t}\n"))
            .replace("kind=fixed", "kind=roller")
            .replace("preload=5000", "preload=800")
            .replace("m2 of=left lib=steel-s235", "m2 of=left lib=al-6061-t6")
            .replace("m3 of=right lib=steel-s235", "m3 of=right lib=al-6061-t6")
    };
    let (_, l) = lines(&cold(-20.0));
    has_in(&l, "put on in 2 steps: 1 tight, then 2 cold; ");
    let left = said(&l, &["bolt bolt pulls with"], "pulls with ");
    assert!((left / (800.0 * (1.0 - 20.0 / 37.336)) - 1.0).abs() < 0.12, "{left}");
    has_in(&l, "less than it was tightened to");
    has_in(&l, "a uniform temperature change of -20 K in step 2, -20 K in all, bolt expanding 0.000012 per K (steel-s235, EN 1993-1-1 ");
    has_in(&l, "left expanding 0.0000236 per K (al-6061-t6, ASM Handbook Vol. 2 (6061-T6, mean 20-100 C), recalled)");
    let (_, l) = lines(&cold(-45.0));
    has_in(&l, "contact c1: the joint has OPENED between bolt and left");
    has_in(&l, "contact c2: the joint has OPENED between bolt and right");
}
