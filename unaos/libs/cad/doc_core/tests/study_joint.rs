// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BOLT (SR1843) through the document: `preload=` and `step=`.
//! * WORDS: read, written, replayed, by an expression; what is given no step; each refusal.
//! * A BOLTED JOINT as drawn: tightened, loaded, opened, against the joint diagram with its share read off the same mesh.
//! * ITS LAST STEP SWINGING: the bolt feels its share.

use doc_core::{Limits, Solved, StudyFault, StudyOut, Tol, What, read, replay, solve_study, solve_study_watched, write};

/// A yoke: a head and a nut 28 x 10, a shank of radius 3 between their middles, and on each side of it a post 7 x 10 and 20 long that they press by
/// pads as wide as it. (Round a bolt in a hole the gap is sealed all round, and the mesher refuses a sealed gap.)
const PARTS: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n\
sketch hs o=[0 5 0] z=[0 -1 0] x=[1 0 0]\n\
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

const HELD: &str = "support floor study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude hl0]]] body=bolt\n";
const TOUCH: &str = "contact c1 study=t1 of=[bolt left] mu=0.2\ncontact c2 study=t1 of=[bolt right] mu=0.2\n";

fn doc(study: &str, rest: &str) -> String {
    format!("{PARTS}study t1 of=[bolt left right] h=14 quarter=2{study}\n{rest}")
}

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|e| panic!("{e}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

const LIMITS: Limits = Limits { check_dofs: 0, ..Limits::new(60_000, 1 << 30) };

#[test]
fn preload_and_step_read_write_and_replay() {
    let rest = format!(
        "{HELD}{TOUCH}load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000.0 body=bolt\nload up study=t1 face=[operand 1 [swept extrude nl6]] force=[0.0 0.0 1000.0] body=bolt\n\
         load side study=t1 face=[swept extrude leftl3] force=[100.0 0.0 0.0] step=3 body=left\n"
    );
    let d = read(&doc("", &rest)).unwrap();
    let text = write(&d);
    println!("{}", text.lines().rev().take(3).collect::<Vec<_>>().join("\n"));
    assert!(text.contains("load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000 body=bolt\n") && text.contains("force=[100 0 0] step=3 body=left\n"), "{text}");
    assert_eq!(read(&text).unwrap(), d);
    let s = study(&text);
    // The bolt first, what says nothing after it, and what says its step then.
    assert_eq!((s.bolts[0].1.force, s.bolts[0].1.step, s.bolts[0].1.body), (5000.0, 1, 0));
    assert_eq!((s.load_steps.clone(), s.support_steps.clone(), s.last_step(), s.stepped()), (vec![2, 3], vec![1], 3, true));
    assert_eq!(s.loads.len(), 2, "a preload is no load of its own");
    // By an expression; and a moved support has a step too.
    let by = read(&doc("", &format!("param f value=2500\n{TOUCH}load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=(f * 2) step=2 body=bolt\nsupport m study=t1 kind=moved face=[operand 1 [swept extrude nl6]] by=[0 0 0.01] step=1 body=bolt\n"))).unwrap();
    let text = write(&by);
    assert!(text.contains("preload=(f*2) step=2 body=bolt\n") && text.contains("by=[0 0 0.01] step=1 body=bolt\n"), "{text}");
    let s = study(&text);
    assert_eq!((s.bolts[0].1.force, s.bolts[0].1.step, s.support_steps[0]), (5000.0, 2, 1));
    // Without either nothing is written of them and the study is in no steps.
    let plain = write(&read(&doc("", &format!("{HELD}{TOUCH}load up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 1000] body=bolt\n"))).unwrap());
    assert!(!plain.contains("step") && !plain.contains("preload") && !study(&plain).stepped());
}

#[test]
fn what_steps_refuse_in_the_document() {
    let refused = |head: &str, rest: &str| {
        let e = read(&doc(head, rest)).unwrap_err();
        println!("{e}");
        e.what
    };
    let tight = "load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000 body=bolt\n";
    let up = "load up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 1000] body=bolt\n";
    let shank = "[operand 0 [operand 1 [swept extrude cc]]]";
    for bad in ["preload=0", "preload=-5", "force=[0 0 1] step=0", "force=[0 0 1] step=1.5"] {
        let what = refused("", &format!("load x study=t1 face={shank} {bad} body=bolt\n"));
        assert!(!matches!(what, What::LoadKind { .. }), "{bad}: {what:?}");
    }
    assert_eq!(refused("", "support floor study=t1 kind=fixed face=[operand 0 [operand 0 [swept extrude hl0]]] step=2 body=bolt\n"), What::StepOnFixed { support: "floor".into() });
    assert_eq!(refused(" kind=modal", tight), What::StepOnKind { study: "t1".into(), kind: "modal".into(), item: "tight".into() });
    // A swing beside a contact: in steps, else as before, at the contact.
    assert_eq!(refused(" cycle=reversed", &format!("{TOUCH}{up}")), What::ContactOnCycle { study: "t1".into(), contact: "c1".into() });
    assert!(read(&doc(" cycle=reversed", &format!("{TOUCH}{up}{tight}"))).is_ok());
    assert_eq!(refused(" cycle=reversed", &format!("{TOUCH}{}{tight}", up.replace(" body", " swing=no body"))), What::SwingInSteps { study: "t1".into(), item: "up".into() });
    // At the solve, before a mesh is made.
    let run = |rest: &str| {
        let e = solve_study(&study(&doc("", rest)), LIMITS, Tol::DEFAULT).unwrap_err();
        println!("{e}");
        e
    };
    let is = |e: &StudyFault, word: &str| matches!(e, StudyFault::Fea { said, .. } if said.starts_with(word));
    assert!(is(&run(&format!("{HELD}{tight}{up}")), "StepsWithoutContact"));
    // FEA-BOLT-HEAT (SR1905): warmth goes on in a step; not over time, not in the one that swings, all of a study's in one.
    let hot = |tail: &str| format!("heat q{} study=t1 face=[operand 1 [swept extrude nl6]] held=5{tail} body=bolt\n", tail.len());
    let faulted = |head: &str, rest: &str| {
        let e = solve_study(&study(&doc(head, rest)), LIMITS, Tol::DEFAULT).unwrap_err();
        println!("{e}");
        e
    };
    assert!(is(&faulted(" time=60", &format!("{HELD}{TOUCH}{tight}{}", hot(""))), "HeatInSteps"));
    for warm in ["load t study=t1 temperature=20\n".to_string(), hot("")] {
        assert!(is(&faulted(" cycle=zero-to-max", &format!("{HELD}{TOUCH}{tight}{up}{warm}")), "HeatSwings"), "{warm}");
    }
    assert_eq!(refused("", &format!("{HELD}{TOUCH}{tight}{}{}", hot(" step=2"), hot(" step=3 "))), What::HeatSteps { heat: "q8".into(), step: 3, other: 2 });
    assert!(is(&run(&format!("{HELD}{TOUCH}{tight}{}", hot(" step=3"))), "StepEmpty: nothing is put on in step 2 of 3"));
    assert!(is(&run(&format!("{HELD}{TOUCH}{tight}{}", up.replace(" body", " step=4 body"))), "StepEmpty: nothing is put on in step 2 of 4"));
    // At the bolt's own statement.
    let e = run(&format!("{HELD}{TOUCH}{tight}{}", tight.replace("tight", "again")));
    assert!(matches!(&e, StudyFault::Fea { id, said, .. } if id == "again" && said.contains("bolt: it is tightened twice")), "{e}");
}

fn solved(head: &str, rest: &str) -> Solved {
    solve_study(&study(&doc(head, rest)), LIMITS, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
}

/// The joint diagram of parts as they are drawn: the share is not E A / L of a shank here (the head and the nut bend, the posts are short), so it
/// is read twice off the mesh: from the bolt's pull under one load, and from where it opens.
#[test]
fn a_bolted_joint_is_tightened_loaded_and_opened() {
    let tight = "load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000 body=bolt\n";
    let up = |n: f64| format!("{HELD}{TOUCH}{tight}load up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 {n}] body=bolt\n");
    let mut said = Vec::new();
    let s = study(&doc("", &up(1000.0)));
    let a = solve_study_watched(&s, LIMITS, Tol::DEFAULT, &mut |p| {
        said.push(p.words.clone());
        true
    })
    .unwrap();
    println!("{}", said.iter().filter(|w| w.contains("steps") || w.contains("corners")).take(4).cloned().collect::<Vec<_>>().join("\n"));
    assert!(said.iter().any(|w| w.contains("worked out by themselves for the 2 steps")) && said.iter().any(|w| w.contains("corners on the contact faces, 2 steps")));
    let j = a.joint.as_ref().unwrap();
    assert_eq!(j.order, vec![vec!["tight".to_string()], vec!["up".to_string()]]);
    let pull = |x: &Solved| x.joint.as_ref().unwrap().bolts[0].answer.forces.clone();
    let share = (pull(&a)[1] - 5000.0) / 1000.0;
    let opens = 5000.0 / (1.0 - share);
    println!("tightened to {:.4}, {:.4} N under 1000: a share of {share:.4}, so it opens at {opens:.1}", pull(&a)[0], pull(&a)[1]);
    assert!((pull(&a)[0] / 5000.0 - 1.0).abs() < 1e-8 && share > 0.05 && share < 0.5);
    // Each post touches the bolt at both its ends; at either end the two together carry what the bolt pulls with, less the load.
    let ends = |x: &Solved| x.joint.as_ref().unwrap().steps[1].iter().fold([0.0, 0.0], |e, c| [e[0] + c.force - c.back, e[1] + c.back]);
    let clamp = |x: &Solved| ends(x)[0].max(ends(x)[1]);
    println!("clamp {:.3?} at the two ends", ends(&a));
    assert!(ends(&a).iter().all(|e| (e / (pull(&a)[1] - 1000.0) - 1.0).abs() < 1e-6));
    let b = solved("", &up(1.3 * opens));
    println!("open under {:.1}: the bolt pulls with {:.3}, the clamp is {:.2e}", 1.3 * opens, pull(&b)[1], clamp(&b));
    assert!((pull(&b)[1] / (1.3 * opens) - 1.0).abs() < 1e-6 && clamp(&b) < 1e-6 * 5000.0);
    let c = solved("", &up(0.8 * opens));
    let hand = 5000.0 + share * 0.8 * opens;
    println!("still shut at 0.8 of it: {:.2} N, by hand {hand:.2}; clamp {:.2}", pull(&c)[1], clamp(&c));
    // The shut face lets go at its edge first, so the bolt takes a little more than the straight line says.
    assert!((pull(&c)[1] / hand - 1.0).abs() < 0.03 && clamp(&c) > 0.0);
    // Some corners part and some slide here, which whole leaps alone go past for ever: half steps settle it.
    println!("in {:?} sweeps", c.joint.as_ref().unwrap().sweeps);
    assert!(c.joint.as_ref().unwrap().sweeps.iter().all(|&n| n <= 100));
}

#[test]
fn its_last_step_swings() {
    let rest = |tight: f64| format!("{HELD}{TOUCH}load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload={tight} body=bolt\nload up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 1000] body=bolt\n");
    let mut swings = Vec::new();
    for (tight, c) in [(5000.0, fea_core::Cycle::ZeroToMax), (200.0, fea_core::Cycle::ZeroToMax), (5000.0, fea_core::Cycle::Reversed)] {
        let out = study(&doc(if c == fea_core::Cycle::Reversed { " cycle=reversed" } else { " cycle=zero-to-max" }, &rest(tight)));
        let mut said = String::new();
        let s = solve_study_watched(&out, LIMITS, Tol::DEFAULT, &mut |p| {
            said = if p.words.contains("corners on the contact faces") { p.words.clone() } else { core::mem::take(&mut said) };
            true
        })
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(said.contains("; the last step is put on and taken back until the joint comes back to where it was, most joints in a few rounds, 1000 at the most, about "), "{said}");
        let j = s.joint.as_ref().unwrap();
        let b = &j.bolts[0].answer;
        let x = s.swing[0].read(c).as_ref().unwrap().as_ref().unwrap();
        println!("tightened to {tight}: the pull swings from {:.2} to {:.2} N, {} rounds; {:.3} MPa about {:.3}, factor {:?}", b.other.unwrap(), b.forces[1], j.rounds, x.fatigue.amplitude, x.fatigue.mean, x.fatigue.factor);
        assert!(s.swing.iter().all(|w| w.only == Some(c)) && j.rounds >= 2);
        swings.push((b.forces[1] - b.other.unwrap(), x.fatigue.amplitude));
    }
    // Tight, it feels a small share of the 1000 N; loose, nearly all: that is why bolts are tightened.
    assert!(swings[0].0 < 450.0 && swings[1].0 > 750.0 && swings[0].1 < 0.6 * swings[1].1, "{swings:?}");
    // Turned round and not only taken off, the load goes twice as far: twice the pull's swing, and twice the stress to either side of the middle.
    assert!((swings[2].0 / swings[0].0 - 2.0).abs() < 0.1 && (swings[2].1 / swings[0].1 - 2.0).abs() < 0.1, "{swings:?}");
}

/// FEA-BOLT-HEAT (SR1905): steel round aluminium posts. A bolt is tightened by an even shortening along it, and what the posts grow by past it is one more:
/// tightened to F by a strain e, warmed by t it pulls with F (1 + (a_c - a_b) t / e), and at t = -e / (a_c - a_b) it is loose.
#[test]
fn a_bolted_joint_is_warmed_and_cooled() {
    // Held so that it is free to grow: a foot that is fixed all over keeps the head from it, and bends it.
    let held = HELD.replace("fixed", "roller") + "support a study=t1 kind=point at=[-14 5 -10] axes=[x y]\nsupport b study=t1 kind=point at=[14 5 -10] axes=[y]\n";
    let warm = |head: &str, rest: &str| {
        let text = doc(head, &format!("{held}{TOUCH}load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload=5000 body=bolt\n{rest}")).replace("m2 of=left lib=steel-s235", "m2 of=left lib=al-6061-t6").replace("m3 of=right lib=steel-s235", "m3 of=right lib=al-6061-t6");
        solve_study(&study(&text), LIMITS, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
    };
    let grows = |s: &Solved, b: usize| material_core::Library::builtin().get(&s.bodies[b].lib).unwrap().field(material_core::Field::Expansion).unwrap().value();
    let cold = warm("", "");
    let e = cold.joint.as_ref().unwrap().bolts[0].answer.short;
    let more = grows(&cold, 1) - grows(&cold, 0);
    println!("drawn up by {e:.4e}; aluminium grows by {more:.3e} a kelvin more; loose at {:.2} K", -e / more);
    assert!((more - 11.6e-6).abs() < 1e-12);
    for t in [40.0, -0.5 * e / more, -0.95 * e / more, -1.05 * e / more] {
        let s = warm("", &format!("load cold study=t1 temperature={t}\n"));
        let j = s.joint.as_ref().unwrap();
        let (got, hand) = (j.bolts[0].answer.forces[1], f64::max(5000.0 * (1.0 + more * t / e), 0.0));
        println!("{t:.2} K: {got:.2} N, by hand {hand:.2}; {:?}", j.order);
        assert_eq!(j.order, vec![vec!["tight".to_string()], vec!["cold".into()]]);
        // The posts swell sideways against their friction, and a looser joint lets go at its edges first: up to a twentieth of the change.
        assert!((got - hand).abs() < 0.05 * (hand - 5000.0f64).abs() + 1e-6 && (hand > 0.0 || got.abs() < 1e-6 * 5000.0), "{got} {hand}");
    }
    // What the thread is judged by: the swing of the cold joint about the mean of the warm one.
    let up = "load up study=t1 face=[operand 1 [swept extrude nl6]] force=[0 0 1000] body=bolt";
    let read = |s: &Solved| {
        let b = &s.joint.as_ref().unwrap().bolts[0];
        let n = &b.notches.as_ref().unwrap()[0];
        // What the thread is judged by is what the bolt pulls with, at both ends of the swing.
        let [on, off] = b.answer.shank.as_ref().unwrap();
        assert!((on[2].pull / b.answer.forces.last().unwrap() - 1.0).abs() < 1e-3 && (off[2].pull / b.answer.other.unwrap() - 1.0).abs() < 1e-3, "{} {}", on[2].pull, off[2].pull);
        println!("{:.2} to {:.2} N; in the thread {:.3} MPa about {:.3}, factor {:?}", b.answer.other.unwrap(), b.answer.forces.last().unwrap(), n.amplitude, n.mean, n.fatigue.as_ref().unwrap().as_ref().unwrap().factor);
        (n.amplitude, n.mean, n.fatigue.as_ref().unwrap().as_ref().unwrap().factor.unwrap())
    };
    let c = read(&warm(" cycle=zero-to-max", &format!("{up}\n")));
    let h = read(&warm(" cycle=zero-to-max", &format!("load hot study=t1 temperature=40\n{up} step=3\n")));
    assert!((h.0 / c.0 - 1.0).abs() < 0.06 && h.1 > 1.15 * c.1 && h.2 < c.2, "{c:?} {h:?}");
}

/// Heat in at the head and out at the nut, across the posts as they are pressed: the turns run the whole history each time.
#[test]
fn a_bolted_joint_lets_heat_across_as_it_is_pressed() {
    let text = |tight: f64| {
        doc("", &format!(
            "{HELD}contact c1 study=t1 of=[bolt left] mu=0.2 conductance=4000 at=20\ncontact c2 study=t1 of=[bolt right] mu=0.2 conductance=4000 at=20\n\
             load tight study=t1 face=[operand 0 [operand 1 [swept extrude cc]]] preload={tight} body=bolt\n\
             heat in study=t1 face=[operand 0 [operand 0 [swept extrude hl0]]] held=80 step=2 body=bolt\nheat out study=t1 face=[operand 1 [swept extrude nl6]] held=0 step=2 body=bolt\n"
        ))
    };
    let d = read(&text(5000.0)).unwrap();
    let again = write(&d);
    assert!(again.contains("held=80 step=2 body=bolt\n") && read(&again).unwrap() == d, "{again}");
    let watts: Vec<f64> = [2500.0, 5000.0]
        .map(|tight| {
            let s = solve_study(&study(&text(tight)), LIMITS, Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"));
            let h = s.heat.as_ref().unwrap();
            let lines = h.stress_lines();
            println!("{}", lines.join("\n"));
            assert!(lines.iter().any(|l| l.contains("until they agreed") && l.ends_with("; what presses them is as it is with every step on")));
            assert_eq!(s.joint.as_ref().unwrap().order[1], ["in", "out"]);
            h.temperatures.into[0]
        })
        .to_vec();
    println!("{watts:?} W");
    assert!(watts[1] > 1.1 * watts[0]);
}
