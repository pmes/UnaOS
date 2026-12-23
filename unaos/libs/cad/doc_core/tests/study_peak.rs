// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FEA-PEAK-ESTIMATE (LEDGER SR1428 / SR1429): the check of a study's peak through the document.
//!
//! * THE AUTOMATIC RULE IS THE CALLER'S (seat condition C4): `Limits::new` carries `CHECK_DOFS` 20,000; at the default
//!   and at a raised 1,000,000 the Lamé study (h 5, quarter 4: its coarser mesh h 10, quarter 2, 315 DOF) checks itself;
//!   at 0 it never does and says the check is off; at 314, one below its coarser mesh, it says that mesh is past the
//!   limit and how to ask. The check reports stage `CheckingPeak` with the bar held at 1.
//! * THE CHECK NEVER CHANGES THE RESULT (C6): the study's result and mesh are identical, by every printed digit, with
//!   the check on, off, stopped (the watch says no at its first word, or at its second, inside the coarser mesh's own
//!   work) and refused (quarter 2: a coarser mesh would have 1 element edge per quarter turn), and none of those is a
//!   fault of the study.
//! * A SHARP INSIDE CORNER through the document (the L-bracket, h 5) is said in one sentence with no number, with the
//!   automatic check and with a third level on request.
//! * THE THIRD LEVEL ON REQUEST (C7: on request only, under the same limits): Lamé h 5, quarter 8, against h 10 / 4 and
//!   h 20 / 2, gives the observed rate and fires nothing; at quarter 4 the third mesh is refused in words.
//!
//! Every solve here is at most 6,900 DOF (the L-bracket at h 5): the dev times are printed and in
//! docs/dev/evidence/wave36-seat/feapeak/.

use std::time::Instant;

use doc_core::{CHECK_DOFS, Limits, Progress, Solved, StudyOut, StudyStage, check_peak, read, replay, solve_study, solve_study_watched};
use fea_core::{Check, Singular, Unchecked};

const LIM: Limits = Limits::new(50_000_000, 1 << 34);
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";
const TOL: brep_core::Tol = brep_core::Tol::DEFAULT;

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap();
    assert_eq!(doc_core::write(&d), text, "the text as written");
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>().join("\n"));
    r.studies[0].clone()
}

/// doc_core tests/study_bench.rs P2's quarter annulus 10 .. 20, 10 long, rollers on its three planes, 100 MPa on the
/// bore, at `h` and `quarter`.
fn lame(h: f64, quarter: u32) -> StudyOut {
    let q = std::f64::consts::FRAC_PI_2;
    study(&format!(
        "{HEAD}sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c sketch=s x=0 y=0\npoint a sketch=s x=10 y=0\npoint b sketch=s x=20 y=0\n\
         point e sketch=s x=0 y=20\npoint f sketch=s x=0 y=10\nline l0 sketch=s a=a b=b\narc k1 sketch=s centre=c r=20 start=0 end={q}\n\
         line l2 sketch=s a=e b=f\narc k2 sketch=s centre=c r=10 start=0 end={q}\nextrude wall sketch=s outer=l0 dir=[0 0 1] length=10\n\
         material m1 of=wall lib=steel-s235\nstudy t1 of=wall h={h} quarter={quarter}\n\
         support x0 study=t1 kind=roller face=[swept extrude l2]\nsupport y0 study=t1 kind=roller face=[swept extrude l0]\n\
         support z0 study=t1 kind=roller face=[extrude cap_start 0 0]\nload bore study=t1 face=[swept extrude k2] pressure=100\n"
    ))
}

/// The L-bracket (arms 10 wide, 60 long, 10 thick; the sharp inside corner at (10, 10)): the end of the vertical arm
/// fixed, 100 N down on the end of the horizontal arm, at `h`.
fn bracket(h: f64) -> StudyOut {
    let pts = [(0, 0), (60, 0), (60, 10), (10, 10), (10, 60), (0, 60)];
    let mut t = String::from(HEAD);
    t.push_str("sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\n");
    for (i, (x, y)) in pts.iter().enumerate() {
        t.push_str(&format!("point p{i} sketch=s x={x} y={y}\n"));
    }
    for i in 0..6 {
        t.push_str(&format!("line l{i} sketch=s a=p{i} b=p{}\n", (i + 1) % 6));
    }
    t.push_str(&format!(
        "extrude br sketch=s outer=l0 dir=[0 0 1] length=10\nmaterial m1 of=br lib=steel-s235\nstudy t1 of=br h={h}\n\
         support top study=t1 kind=fixed face=[swept extrude l4]\nload end study=t1 face=[swept extrude l1] force=[0 -100 0]\n"
    ));
    study(&t)
}

fn timed(label: &str, f: impl FnOnce() -> Solved) -> Solved {
    let t = Instant::now();
    let out = f();
    println!("  {label}: {} DOF, {:.2} s, peak {:.4} MPa, {:?}", out.result.cost.dofs, t.elapsed().as_secs_f64(), out.result.worst.von_mises, out.peak.check);
    for s in out.peak.sentences() {
        println!("    {s}");
    }
    out
}

/// The study's result and mesh by every printed digit (Rust's `{:?}` prints each f64 in its shortest exact form).
fn same(a: &Solved, b: &Solved, label: &str) {
    assert_eq!(format!("{:?}", a.result), format!("{:?}", b.result), "{label}: the result");
    assert_eq!(format!("{:?}", a.mesh), format!("{:?}", b.mesh), "{label}: the mesh");
}

#[test]
fn the_automatic_check_is_the_callers_limit_default_zero_raised_and_lowered() {
    assert_eq!(CHECK_DOFS, 20_000);
    assert_eq!(LIM.check_dofs, CHECK_DOFS, "Limits::new carries the default");
    let s = lame(5.0, 4);
    let mut seen: Vec<Progress> = Vec::new();
    let on = timed("default", || {
        solve_study_watched(&s, LIM, TOL, &mut |p| {
            seen.push(p.clone());
            true
        })
        .unwrap()
    });
    let Check::Done { coarse_peak, .. } = on.peak.check else { panic!("the default checks itself: {:?}", on.peak.check) };
    assert_eq!(on.peak.sentences().len(), 3, "the patch gap, the fact, the estimate");
    let checking: Vec<&Progress> = seen.iter().filter(|p| p.stage == StudyStage::CheckingPeak).collect();
    assert!(!checking.is_empty(), "the check is watched");
    assert!(checking.iter().all(|p| p.fraction == 1.0 && p.words.starts_with("checking the peak on a coarser mesh")));
    assert!(seen.windows(2).all(|w| w[1].fraction >= w[0].fraction && w[1].stage >= w[0].stage), "never backwards");
    let raised = timed("raised", || solve_study(&s, Limits { check_dofs: 1_000_000, ..LIM }, TOL).unwrap());
    assert!(matches!(raised.peak.check, Check::Done { coarse_peak: c, .. } if c == coarse_peak), "raised: the same check");
    let off = timed("0", || solve_study(&s, Limits { check_dofs: 0, ..LIM }, TOL).unwrap());
    assert_eq!(off.peak.check, Check::Unchecked(Unchecked::Off));
    assert_eq!(off.peak.sentences()[1], "the peak was not checked on a coarser mesh: the automatic check is off; ask for the check");
    let low = timed("314", || solve_study(&s, Limits { check_dofs: 314, ..LIM }, TOL).unwrap());
    assert!(matches!(low.peak.check, Check::Unchecked(Unchecked::Larger { limit: 314, .. })), "{:?}", low.peak.check);
    assert!(low.peak.sentences()[1].contains("past the automatic limit") && low.peak.sentences()[1].ends_with("ask for the check"));
    let at = timed("315", || solve_study(&s, Limits { check_dofs: 315, ..LIM }, TOL).unwrap());
    assert!(matches!(at.peak.check, Check::Done { .. }), "at exactly its coarser mesh's 315 DOF it checks itself");
}

#[test]
fn the_check_never_changes_the_result_on_off_stopped_or_refused() {
    let s = lame(5.0, 4);
    let on = timed("on", || solve_study(&s, LIM, TOL).unwrap());
    let off = timed("off", || solve_study(&s, Limits { check_dofs: 0, ..LIM }, TOL).unwrap());
    let stopped = timed("stopped", || solve_study_watched(&s, LIM, TOL, &mut |p| p.stage != StudyStage::CheckingPeak).unwrap());
    // Stopped INSIDE the coarser mesh's own meshing or solve (the check's second word onward).
    let mut words = 0;
    let inside = timed("stopped inside", || {
        solve_study_watched(&s, LIM, TOL, &mut |p| {
            if p.stage == StudyStage::CheckingPeak {
                words += 1;
            }
            words < 2
        })
        .unwrap()
    });
    assert!(matches!(on.peak.check, Check::Done { .. }));
    assert_eq!(stopped.peak.check, Check::Unchecked(Unchecked::Stopped));
    assert_eq!(inside.peak.check, Check::Unchecked(Unchecked::Stopped));
    assert_eq!(words, 2, "the watch is never asked again after its no");
    same(&on, &inside, "on / stopped inside");
    assert_eq!(stopped.peak.sentences()[1], "the check of the peak on a coarser mesh was stopped; the study's result stands");
    same(&on, &off, "on / off");
    same(&on, &stopped, "on / stopped");
    for (a, b) in [(&on, &off), (&on, &stopped)] {
        assert_eq!(a.peak.patch_gap, b.peak.patch_gap, "the free figure is the study's own");
    }
    // Refused: at quarter 2 the coarser mesh would have 1 element edge per quarter turn.
    let s2 = lame(5.0, 2);
    let refused = timed("refused", || solve_study(&s2, LIM, TOL).unwrap());
    let off2 = timed("refused, off", || solve_study(&s2, Limits { check_dofs: 0, ..LIM }, TOL).unwrap());
    let Check::Unchecked(Unchecked::Refused { said }) = &refused.peak.check else { panic!("{:?}", refused.peak.check) };
    assert!(said.contains("1 element edges per quarter turn of a curve, under 2 (quarter=2)"), "{said}");
    assert!(refused.peak.sentences()[1].starts_with("the peak could not be checked on a coarser mesh: "));
    same(&refused, &off2, "refused / off");
}

#[test]
fn a_sharp_inside_corner_through_the_document_is_said_in_words_with_no_number() {
    let s = bracket(5.0);
    let out = timed("bracket h 5", || solve_study(&s, LIM, TOL).unwrap());
    assert!(matches!(out.peak.check, Check::Done { .. }), "its coarser mesh is small: checked by itself");
    let (third, away, ..) = check_peak(&s, &out, LIM, TOL, true, &mut |_| true);
    // SR1589: the figure read away from the corner has its own trust, on the same coarser meshes read by the same rule.
    let a = out.away.as_ref().expect("the corner is named");
    println!("  away from the corner: {:.3} MPa; {:?}; with a third level {:?}", a.settled.worst.von_mises, a.peak.check, away.as_ref().unwrap().check);
    assert!(a.settled.has_corner() && a.peak.peak == a.settled.worst.von_mises && a.peak.singular.is_none());
    let (Check::Done { changed, .. }, Check::Done { changed: raw, .. }) = (&a.peak.check, &out.peak.check) else { panic!("{:?}", a.peak.check) };
    assert!(*changed < 0.05 && *changed < 0.25 * raw, "it holds where the corner's grows: {changed} / {raw}");
    let away = away.unwrap();
    assert!(away.singular.is_none() && matches!(away.check, Check::Done { rate: Some(_), .. }), "a figure that moves by 0.6 % does not grow: {away:?}");
    println!("  on request with a third level: {:?} {:?}", third.singular, third.check);
    for pt in [&out.peak, &third] {
        assert!(matches!(pt.singular, Some(Singular::InsideCorner { degrees, .. }) if (degrees - 270.0).abs() <= 1e-6), "{:?}", pt.singular);
        let words = pt.sentences();
        assert_eq!(words.len(), 1);
        assert!(words[0].starts_with("the highest stress is at a sharp inside corner") && !words[0].chars().any(|c| c.is_ascii_digit()), "{}", words[0]);
    }
}

#[test]
fn the_third_level_is_on_request_and_under_the_same_limits() {
    let s = lame(5.0, 8);
    let out = timed("lame h 5 quarter 8", || solve_study(&s, LIM, TOL).unwrap());
    let Check::Done { rate: None, .. } = out.peak.check else { panic!("the automatic check has no third level: {:?}", out.peak.check) };
    let t = Instant::now();
    let three = check_peak(&s, &out, LIM, TOL, true, &mut |_| true).0;
    println!("  third level on request ({:.2} s): {:?}", t.elapsed().as_secs_f64(), three.check);
    let Check::Done { rate: Some(p), .. } = three.check else { panic!("{:?}", three.check) };
    assert!(p > fea_core::GROWS_P && three.singular.is_none(), "Lamé converges: p {p}");
    // The same check stopped on request: nothing of it is kept.
    let stopped = check_peak(&s, &out, LIM, TOL, true, &mut |_| false).0;
    assert_eq!(stopped.check, Check::Unchecked(Unchecked::Stopped));
    // At quarter 4 the third mesh would have 1 element edge per quarter turn: refused in words, the study untouched.
    let s4 = lame(5.0, 4);
    let out4 = solve_study(&s4, LIM, TOL).unwrap();
    let before = format!("{:?}", out4.result);
    let refused = check_peak(&s4, &out4, LIM, TOL, true, &mut |_| true).0;
    let Check::Unchecked(Unchecked::Refused { said }) = &refused.check else { panic!("{:?}", refused.check) };
    assert!(said.starts_with("the third, still coarser mesh: "), "{said}");
    assert_eq!(format!("{:?}", out4.result), before);
    // Under the same limits: a byte cap the study fits, less what the study holds, leaves the check 1 byte: refused in
    // words, the study untouched.
    let tight = Limits { bytes: out.mesh.mesh().heap_bytes() + out.result.cost.bytes + 1, ..LIM };
    let squeezed = check_peak(&s, &out, tight, TOL, true, &mut |_| true).0;
    let Check::Unchecked(Unchecked::Refused { said }) = &squeezed.check else { panic!("{:?}", squeezed.check) };
    assert!(said.contains("bytes, past the 1 left under the limits while the study's own mesh and result are held"), "{said}");
}
