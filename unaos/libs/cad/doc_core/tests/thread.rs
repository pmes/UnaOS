// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! THREAD-CALLOUT (LEDGER SR1671): a metric thread noted on a round face. It reads, writes and diffs like any statement; it stands on the
//! finished body, at the basic minor diameter; it changes no geometry; every way it says no, by its words.

use brep_core::{Vec3, volume};
use doc_core::thread::minor;
use doc_core::{diff, read, replay, write};

/// A shank 8 wide from the head at z 6 to z 40, and a plate 20 thick with a 6.75 and a 9 hole.
const BOLT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=0 y=0
circle c1 sketch=s1 centre=p1 r=7
extrude bolt sketch=s1 outer=c1 dir=[0 0 1] length=6
sketch s2 o=[0 0 6] z=[0 0 1] x=[1 0 0]
point p2 sketch=s2 x=0 y=0
circle c2 sketch=s2 centre=p2 r=4
extrude shank sketch=s2 outer=c2 dir=[0 0 1] length=34 as=join into=bolt
";
const SHANK: &str = "[operand 1 [swept extrude c2]]";
const NUT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a1 sketch=s1 x=0 y=0
point a2 sketch=s1 x=60 y=0
point a3 sketch=s1 x=60 y=40
point a4 sketch=s1 x=0 y=40
line l1 sketch=s1 a=a1 b=a2
line l2 sketch=s1 a=a2 b=a3
line l3 sketch=s1 a=a3 b=a4
line l4 sketch=s1 a=a4 b=a1
extrude nut sketch=s1 outer=l1 dir=[0 0 1] length=20
hole h1 on=nut face=[extrude cap_end 0 0] at=[15 20] d=6.75 depth=thru
hole h2 on=nut face=[extrude cap_end 0 0] at=[40 20] d=9 depth=thru
";
const BORE: &str = "[operand 1 [swept revolve h1.bore]]";
const WIDE: &str = "[operand 1 [swept revolve h2.bore]]";

fn with(base: &str, line: &str) -> String {
    format!("{base}{line}\n")
}

/// The one failure's words, `line N, id: Thread: ` off.
fn no(base: &str, line: &str) -> String {
    let d = read(&with(base, line)).unwrap_or_else(|e| panic!("{line}: {e}"));
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{line}");
    assert!(r.threads.is_empty() && r.bodies.len() == 1, "{line}: the body stands");
    let s = r.failures[0].to_string();
    s.split_once(": Thread: ").unwrap_or_else(|| panic!("{s}")).1.to_string()
}

#[test]
fn a_thread_on_a_shank_and_in_a_hole() {
    let plain = replay(&read(BOLT).unwrap(), brep_core::Tol::DEFAULT);
    let text = with(BOLT, &format!("thread th1 on=bolt face={SHANK} std=M8 length=20 at=[0 0 40] class=6g"));
    let d = read(&text).unwrap();
    assert_eq!(write(&d), text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let t = &r.threads[0];
    // d - 1.0825 P: 8 - 2 (5/8) (sqrt(3) / 2) 1.25.
    assert!((t.minor - 6.646835306586815).abs() < 1e-14 && (minor(8.0, 1.25) - (8.0 - 1.082531754730548 * 1.25)).abs() < 1e-14, "{}", t.minor);
    assert_eq!((t.text.as_str(), t.inside, t.d, t.pitch, t.length), ("M8 x 1.25 - 6g", false, 8.0, 1.25, 20.0));
    assert!(t.o.dist(Vec3::new(0.0, 0.0, 40.0)) < 1e-12 && t.z.dist(-Vec3::Z) < 1e-15, "from the free end down: {t:?}");
    // No geometry: the body is the plain one's, every face, edge and bit (so its STEP file is too: vugface_core tests/thread.rs).
    let (a, b) = (&plain.bodies[0].brep, &r.bodies[0].brep);
    assert_eq!(a, b);
    assert_eq!(volume(a).unwrap().to_bits(), volume(b).unwrap().to_bits());

    // The whole face when no length is given; a hole at the tap drill, one at the minor diameter, a fine pitch.
    let d = read(&with(NUT, &format!("thread th1 on=nut face={BORE} std=M8 class=6H"))).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert_eq!((r.threads[0].inside, r.threads[0].length, r.threads[0].text.as_str()), (true, 20.0, "M8 x 1.25 - 6H"));
    for (dia, line, text) in [("6.6468354", "std=M8", "M8 x 1.25"), ("7", "std=M8 pitch=1", "M8 x 1"), ("6.918", "std=M8 pitch=1", "M8 x 1")] {
        let t = with(&NUT.replace("d=6.75", &format!("d={dia}")), &format!("thread th1 on=nut face={BORE} {line}"));
        let d = read(&t).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{dia}: {}", r.failures[0]);
        assert_eq!(r.threads[0].text, text);
    }
    // A param drives a pitch and a length; the writer keeps the expression.
    let text = with(BOLT, &format!("param q value=2\nthread th1 on=bolt face={SHANK} std=M8 pitch=(q/2) length=(q*9) at=[0 0 40]"));
    let d = read(&text).unwrap();
    assert_eq!(write(&d), text);
    let t = &replay(&d, d.tol).threads[0];
    assert_eq!((t.pitch, t.length), (1.0, 18.0));
}

/// It stands on the finished body: cut the shank after it and it runs the length that is left; take the shank's face and it says so.
#[test]
fn it_follows_the_finished_body() {
    let line = format!("thread th1 on=bolt face={SHANK} std=M8");
    let point = "chamfer c9 on=shank edges=[[edge [operand 1 [extrude cap_end 0 0]] [operand 1 [swept extrude c2]]]] d1=1 d2=1";
    let d = read(&with(BOLT, &format!("{line}\n{point}"))).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert!((r.threads[0].length - 33.0).abs() < 1e-12);
    // Its body gone, it waits on it; nothing may name it.
    let gone = with(BOLT, &line).replace("r=4", "r=-4");
    let d = read(&gone).unwrap();
    assert!(replay(&d, d.tol).threads.is_empty());
    assert!(read(&with(BOLT, &format!("{line}\nfillet f1 on=th1 edges=[[swept extrude 1 0]] r=1"))).is_err());
}

#[test]
fn a_changed_thread_is_a_line_of_the_diff() {
    let a = read(&with(BOLT, &format!("thread th1 on=bolt face={SHANK} std=M8"))).unwrap();
    let b = read(&with(BOLT, &format!("thread th1 on=bolt face={SHANK} std=M8 pitch=1 class=6g"))).unwrap();
    assert_eq!(diff(&a, &b).text(), "~ thread th1 pitch: (none) -> 1\n~ thread th1 class: (none) -> 6g\n");
    assert!(diff(&a, &a).is_empty());
    assert_eq!(diff(&read(BOLT).unwrap(), &a).text(), format!("+ thread th1 on=bolt face={SHANK} std=M8\n"));
}

#[test]
fn every_way_it_says_no() {
    let on = |face: &str, rest: &str| format!("thread th1 on={} face={face} {rest}", if face == SHANK || face.contains("c1") { "bolt" } else { "nut" });
    // The size, with the figure wanted.
    assert_eq!(no(BOLT, &on(SHANK, "std=M10")), "M10 x 1.5 is cut on a shaft 10 mm wide, and this one is 8 mm; make it 10 mm, or call it M8");
    assert_eq!(no(&BOLT.replace("r=4", "r=4.1"), &on(SHANK, "std=M8")), "M8 x 1.25 is cut on a shaft 8 mm wide, and this one is 8.2 mm; make it 8 mm");
    // Old -> new (TAP-DRILL, SR1990): "6.647 to 6.75 mm wide .. bore it 6.75 mm", and 6.7501 was refused.
    assert_eq!(no(NUT, &on(WIDE, "std=M8")), "M8 x 1.25 is tapped in a hole 6.647 to 6.8 mm wide (8 - 1.25 is 6.75, and the drill charts give 6.8), and this one is 9 mm; bore it 6.8 mm");
    assert_eq!(no(NUT, &on(BORE, "std=M10")), "M10 x 1.5 is tapped in a hole 8.377 to 8.5 mm wide, and this one is 6.75 mm; bore it 8.5 mm, or call it M8");
    for d in ["6.64", "6.8001"] {
        assert!(no(&NUT.replace("d=6.75", &format!("d={d}")), &on(BORE, "std=M8")).contains("is tapped in a hole 6.647 to 6.8 mm wide (8 - 1.25 is 6.75, and the drill charts give 6.8)"), "{d}");
    }
    // The pitch, the class, the length.
    // Old -> new (THREADS-FINE, SR1692): "it is more than 0 and at most the coarse 1.25 mm", and any pitch up to it was taken: 1.1 was.
    for p in ["1.5", "1.1", "0.5", "0", "-1"] {
        assert_eq!(
            no(BOLT, &on(SHANK, &format!("std=M8 pitch={p}"))),
            format!("M8 has no pitch of {p} mm; it has 1.25 mm (coarse) and 1, 0.75 mm (fine, recalled from ISO 261, not checked against the standard)")
        );
    }
    assert!(no(BOLT, &on(SHANK, "std=M8 pitch=0.8")).contains("it has 1.25 mm (coarse) and 1, 0.75 mm"));
    assert_eq!(no(BOLT, &on(SHANK, "std=M8 class=6H")), "class 6H is a hole's; a shaft's are small, such as 6g");
    assert_eq!(no(NUT, &on(BORE, "std=M8 class=6g")), "class 6g is a shaft's; a hole's are capital, such as 6H");
    for l in ["35", "0"] {
        assert_eq!(no(BOLT, &on(SHANK, &format!("std=M8 length={l} at=[0 0 40]"))), format!("the thread is {l} mm long and the face 34 mm; give a length above 0 and no longer than the face"));
    }
    // The face.
    assert_eq!(no(NUT, &on("[extrude cap_start 0 0]", "std=M8")), "a thread goes round a straight shaft or down a straight hole, and that face is flat; name a round face of one width");
    let half = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point p1 sketch=s1 x=0 y=0
arc a1 sketch=s1 centre=p1 r=4 start=0 end=3.141592653589793
point e1 sketch=s1 x=-4 y=0
point e2 sketch=s1 x=4 y=0
line l1 sketch=s1 a=e1 b=e2
extrude bolt sketch=s1 outer=a1 dir=[0 0 1] length=6
";
    assert_eq!(no(half, "thread th1 on=bolt face=[swept extrude a1] std=M8"), "that face goes only part of the way round, and a thread needs all of it; name the wall of a shaft or a hole");
    let cone = BOLT.replace("length=34 as", "length=34 taper=1 as");
    assert!(no(&cone, &on(SHANK, "std=M8")).contains("that face is tapered"));
    // Two on one stretch; two that share a face end to end are a stud's.
    let stud = |l1: f64, l2: f64| with(BOLT, &format!("thread th1 on=bolt face={SHANK} std=M8 length={l1} at=[0 0 40]\nthread th2 on=bolt face={SHANK} std=M8 length={l2} at=[0 0 6]"));
    let d = read(&stud(20.0, 14.0)).unwrap();
    assert_eq!(replay(&d, d.tol).threads.len(), 2);
    let d = read(&stud(20.0, 15.0)).unwrap();
    assert!(replay(&d, d.tol).failures[0].to_string().ends_with("Thread: M8 x 1.25 is on that stretch of the face already (th1); change that one, or delete it"));
    // What the reader refuses, at its column.
    let bad = |rest: &str| read(&with(BOLT, &on(SHANK, rest))).unwrap_err().to_string();
    assert!(bad("std=M7").ends_with(": no such size in the table (ISO 262 coarse, M1.6 to M30); a fine thread is its size with pitch=<mm>"), "{}", bad("std=M7"));
    for one in ["length=20", "at=[0 0 40]"] {
        assert!(bad(&format!("std=M8 {one}")).ends_with(": a thread shorter than its face takes both length=<mm> and at=[x y z], a point at the end it starts from; leave both out for the whole face"));
    }
    for c in ["6", "g6", "6gH", "6g6H", "\"6g\""] {
        assert!(bad(&format!("std=M8 class={c}")).ends_with(": class= is a tolerance class, such as 6g for a shaft or 6H for a hole"), "{c}");
    }
}

/// A study of a threaded body carries the words that the thread is not modelled; one of a plain body carries none.
#[test]
fn a_study_knows_its_body_is_threaded() {
    let study = "material m1 of=bolt lib=al-6061-t6\nstudy t1 of=bolt h=4\nsupport u1 study=t1 kind=fixed face=[operand 0 [extrude cap_start 0 0]]\nload w1 study=t1 face=[operand 1 [extrude cap_end 0 0]] force=[0 0 1000]";
    for (thread, want) in [
        ("", None),
        ("thread th1 on=bolt face=[operand 1 [swept extrude c2]] std=M8\n", Some("the M8 x 1.25 thread is not modelled: the figures are for the plain cylinder, without the thread's notches, where a threaded part is weaker")),
    ] {
        // The note stands before or after the study.
        for text in [format!("{thread}{study}"), format!("{study}\n{}", thread.trim_end())] {
            let d = read(&with(BOLT, &text)).unwrap();
            let r = replay(&d, d.tol);
            assert!(r.failures.is_empty(), "{}", r.failures[0]);
            assert_eq!(doc_core::thread::study_words(&r.studies[0].threads).as_deref(), want);
        }
    }
    assert!(doc_core::thread::study_words(&["M8 x 1.25".into(), "M6 x 1".into()]).unwrap().starts_with("the M8 x 1.25 and M6 x 1 threads are not modelled"));
}

/// THREADS-FINE (SR1692): the table as data: every size has its fine pitches, each finer than its coarse one, coarser first; a shaft of
/// each size takes each of them, the pitch written out or the coarse one by default, and says which standard it is recalled from.
#[test]
fn every_fine_pitch_of_every_size_is_taken() {
    for t in &doc_core::METRIC {
        let fine = t.fine();
        assert!(!fine.is_empty() && fine[0] < t.pitch_mm && fine.windows(2).all(|w| w[1] < w[0]), "{}", t.name);
        for p in core::iter::once(None).chain(fine.iter().map(|p| Some(*p))) {
            let pitch = p.map(|p| format!(" pitch={p}")).unwrap_or_default();
            let d = read(&with(&BOLT.replace("r=4", &format!("r={}", t.nominal_mm / 2.0)), &format!("thread th1 on=bolt face={SHANK} std={}{pitch}", t.name))).unwrap();
            let r = replay(&d, d.tol);
            assert!(r.failures.is_empty(), "{}", r.failures[0]);
            assert_eq!(r.threads[0].pitch, p.unwrap_or(t.pitch_mm));
            let doc_core::Stmt::Thread { thread, .. } = d.stmts.last().unwrap().plain() else { panic!() };
            assert!(thread.words().contains(if p.is_none() { "(ISO 262; recalled, not checked" } else { "(ISO 261; recalled, not checked" }), "{}", thread.words());
        }
    }
}

/// TAP-DRILL (SR1990): the drill the charts give is taken, a ten-thousandth more is not: d - P, and the next tenth where the pitch is 1.25. The lower bound stays.
#[test]
fn the_drill_the_charts_give() {
    for (std, pitch, drill, said) in [
        ("M8", "", 6.8, " (8 - 1.25 is 6.75, and the drill charts give 6.8)"),
        ("M10", " pitch=1.25", 8.8, " (10 - 1.25 is 8.75, and the drill charts give 8.8)"),
        ("M12", " pitch=1.25", 10.8, " (12 - 1.25 is 10.75, and the drill charts give 10.8)"),
        ("M10", "", 8.5, ""),
        ("M12", "", 10.25, ""), // the charts give 10.2, which is within it
        ("M6", "", 5.0, ""),
    ] {
        let body = |d: f64| NUT.replace("d=6.75", &format!("d={d}"));
        let line = format!("thread th1 on=nut face={BORE} std={std}{pitch}");
        for d in [drill, drill - 0.05] {
            let doc = read(&with(&body(d), &line)).unwrap();
            let r = replay(&doc, doc.tol);
            assert!(r.failures.is_empty() && r.threads.len() == 1, "{std}{pitch} in {d}: {}", r.failures[0]);
        }
        let no = no(&body(drill + 1e-4), &line);
        println!("{no}");
        assert!(no.contains(&format!("to {drill} mm wide{said}, and this one")) && no.contains(&format!("; bore it {drill} mm")), "{no}");
    }
}
