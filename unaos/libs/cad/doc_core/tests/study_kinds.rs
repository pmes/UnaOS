// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-KINDS (LEDGER SR1494): a study names its kind in the document (`kind=modal` / `kind=buckling`, `modes=`) and is
//! solved through the same road as a static one (`solve_kind_watched`): the statements round-trip byte for byte (a
//! static study's line unchanged), the refusals name the statement, a natural-frequency study's answer speaks in Hz
//! with its coarser check run by itself (`KIND_CHECK_SHARE`) and said in words (never "accurate"), a buckling study
//! with no load says why in its own words, and a stop holds nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use doc_core::{KindAnswer, Limits, Progress, StudyFault, StudyKind, StudyOut, StudyStage, Stmt, What, kind_trust_lines, read, replay, solve_kind_watched, write};

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
}
// SAFETY: forwards to the system allocator unchanged; the counter is a relaxed atomic read only by this test.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() && ON.with(|o| o.get()) {
            CUR.fetch_add(l.size(), Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        if ON.with(|o| o.get()) {
            CUR.fetch_sub(l.size(), Relaxed);
        }
    }
}
#[global_allocator]
static A: Counting = Counting;

const LIM: Limits = Limits::new(50_000_000, 1 << 34);

fn rect(sk: &str, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x=0 y=0\npoint {sk}b sketch={sk} x={x1} y=0\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x=0 y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The 10 x 10 x 100 bar, z = 0 fixed; `study` the study line's keys after h, `load` the load lines.
fn bar(study: &str, load: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\n{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=100\nmaterial m1 of=bar lib=steel-s235\n\
         study t1 of=bar h=5{study}\nsupport root study=t1 kind=fixed face=[extrude cap_start 0 0]\n{load}",
        rect("s1", 10.0, 10.0)
    )
}

fn study_of(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

#[test]
fn the_statements_round_trip_and_refuse_by_name() {
    for keys in [" kind=modal", " kind=modal modes=6", " kind=buckling modes=3"] {
        let text = bar(keys, "");
        let d = read(&text).unwrap();
        assert_eq!(write(&d), text, "{keys}");
    }
    let d = read(&bar(" kind=buckling modes=3", "")).unwrap();
    assert!(d.stmts.iter().any(|s| matches!(s.plain(), Stmt::Study { kind: Some(StudyKind::Buckling), modes: Some(3), .. })));
    assert_eq!(study_of(&bar(" kind=modal", "")).kind, fea_core::Kind::Modal { modes: 6 });
    assert_eq!(study_of(&bar(" kind=buckling", "")).kind, fea_core::Kind::Buckling { modes: 1 });
    // A static study (no kind) is fea_core's static, and writes as before.
    assert_eq!(study_of(&bar("", "")).kind, fea_core::Kind::Static);
    let cases = [
        (" kind=wobble", What::BadValue { key: "kind".into() }),
        (" kind=modal modes=0", What::Modes { study: "t1".into(), asked: 0 }),
        (" kind=modal modes=21", What::Modes { study: "t1".into(), asked: 21 }),
        (" modes=6", What::ModesOnStatic { study: "t1".into() }),
    ];
    for (keys, want) in cases {
        let e = read(&bar(keys, "")).unwrap_err();
        println!("{e}");
        assert_eq!(e.what, want, "{keys}");
    }
}

/// A natural-frequency study through the document: Hz, its coarser check run by itself, its trust in words.
#[test]
fn a_modal_study_speaks_in_hertz_and_checks_itself_on_a_coarser_mesh() {
    let s = study_of(&bar(" kind=modal modes=4", ""));
    let mut words = Vec::new();
    let k = solve_kind_watched(&s, LIM, brep_core::Tol::DEFAULT, &mut |p: &Progress| {
        if words.last() != Some(&p.words) {
            words.push(p.words.clone());
        }
        true
    })
    .unwrap_or_else(|f| panic!("{f}"));
    let KindAnswer::Modal(m) = &k.answer else { panic!("modal") };
    let lines = k.answer.lines();
    println!("{lines:#?}");
    assert!(lines[0].starts_with("modes 1-2: ") && lines[0].contains(" Hz, a pair"), "{lines:?}");
    assert!(words.iter().any(|w| w.starts_with("finding the mode shapes: step ")), "{words:?}");
    assert!(words.iter().any(|w| w.starts_with("checking on a coarser mesh")), "{words:?}");
    let coarse = k.check.coarse.as_ref().expect("the coarser check ran by itself");
    let t = kind_trust_lines(&k, 0);
    println!("{t:?}");
    // The bound: the coarser (straight) mesh's frequency is higher.
    assert!(coarse[0] > m.modes[0].hz);
    assert!(t[0].starts_with("trust: on the coarser mesh (twice the element size) this frequency was ") && t[0].ends_with(" higher"), "{t:?}");
    assert!(!t.iter().chain(lines.iter()).any(|l| l.contains("accurate")));
    let ml = k.answer.mode_lines(0);
    assert!(ml.iter().any(|l| l == "this frequency can only come down as the mesh is refined"), "{ml:?}");
}

#[test]
fn a_buckling_study_with_no_load_says_why_and_with_one_says_its_factor() {
    let s = study_of(&bar(" kind=buckling", ""));
    match solve_kind_watched(&s, LIM, brep_core::Tol::DEFAULT, &mut |_| true) {
        Err(f @ StudyFault::Fea { .. }) => assert_eq!(f.to_string(), "t1 (line 13): a buckling study needs a load: its factor multiplies the loads"),
        other => panic!("{:?}", other.map(|k| k.answer.values())),
    }
    let s = study_of(&bar(" kind=buckling", "load top study=t1 face=[extrude cap_end 0 0] force=[0 0 -1000]\n"));
    let k = solve_kind_watched(&s, LIM, brep_core::Tol::DEFAULT, &mut |_| true).unwrap_or_else(|f| panic!("{f}"));
    let lines = k.answer.lines();
    println!("{lines:#?}");
    // Euler fixed-free, L 100: pi^2 E I / 4 L^2 = 43.18 kN at E 210000.
    let f = k.answer.values()[0];
    assert!((f - 43.18).abs() <= 0.01 * 43.18, "{f}");
    assert!(lines.iter().any(|l| l.contains("whether it yields first cannot be said")), "{lines:?}");
}

#[test]
fn a_stop_while_finding_the_mode_shapes_holds_nothing() {
    let s = study_of(&bar(" kind=modal modes=2", ""));
    ON.with(|o| o.set(true));
    let base = CUR.load(Relaxed);
    let r = solve_kind_watched(&s, LIM, brep_core::Tol::DEFAULT, &mut |p: &Progress| p.stage != StudyStage::Modes || p.fraction < 0.25);
    let stopped = matches!(r, Err(StudyFault::Stopped { stage: StudyStage::Modes, .. }));
    drop(r);
    let after = CUR.load(Relaxed);
    ON.with(|o| o.set(false));
    assert!(stopped, "stopped while finding the mode shapes");
    assert_eq!(after, base, "a stopped study held something");
}
