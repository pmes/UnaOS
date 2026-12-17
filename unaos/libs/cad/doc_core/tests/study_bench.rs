// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGSTUDYSOLVE (LEDGER SR1371, plan arc D4): the SR1333 / SR1349 closed-form benchmarks re-run THROUGH THE DOCUMENT
//! (text -> read -> replay -> `StudyOut` -> `solve_study`), each against its own closed form and the tolerance its
//! benchmark carries, and each bit-identical to a direct fea_core run on the same mesh with every face picked by where
//! it lies (`VolMesh::face_ref`): the document road adds nothing. Material steel-s235 (E 210 GPa, nu 0.3; recalled,
//! EN 1993-1-1 §3.2.6): every closed form is evaluated with it, and every ratio below is independent of E.
//!
//! | row | benchmark | road | reference (source) | tolerance carried over |
//! |---|---|---|---|---|
//! | P1 | cantilever, root fixed, tip `force=` (SR1333 cantilever_study.rs) | swept | Timoshenko P L^3 / (3 E I) + P L / (k G A), k 5/6 (Timoshenko & Gere, Mechanics of Materials); mid-span sigma_zz = 30 MPa | T10 h 10/3: tip within 1 % (SR1333 0.882 %), sigma_zz within 2 % |
//! | P2 | thick cylinder, rollers on three planes, `pressure=` on the bore (SR1333 lame.rs) | swept | Lame: hoop and u_r at r_i and r_o (Timoshenko & Goodier, Theory of Elasticity) | 1 % at h 2.5 (SR1333 0.44 % worst) |
//! | P3 | guided cantilever, tip `kind=moved` (SR1349 prescribed.rs (c2)) | swept | P = delta / (L^3 / (12 E I) + L / (k G A)) | h 10/3: within 2 % (SR1349 1.7643 % stiff); energy identity U = (W_loads + W_supports) / 2 to 1e-9 (PIN_IDENTITY) |
//! | P4 | cantilever under `remote= at=` and `moment=` (SR1349 remote.rs) | swept | beam theory P L^3/(3EI) + P a L^2/(2EI) + P L/(kGA); M L^2/(2EI) | h 5: within SR1333's band 1.0813 %; applied resultants to 1e-12 |
//! | P5 | two pins, `kind=cylinder`, `quarter=4` (SR1349 two_pins.rs) | swept graded | statics: R2y = 65 P / 30, R1y = P - R2y, R1x + R2x = 0, pin 1 axial 0 | BALANCE_REL x P; a pin's radial + axial split to 1e-12 P |
//! | P6 | P7 with its length a `param`, 120 -> 80 by `replay_with` | general | the same closed form at the new length | as P7 |
//! | P7 | a uniaxial bar made by a CUT (a 120 box minus 20), rollers on x = 0, y = 0, z = 0, `pressure=-50` on the cut face `[operand 1 ..]` | general | u = (sigma x / E, -nu sigma y / E, -nu sigma z / E), sigma 50 MPa (exact for T10) | measured 3.9e-14 (P6 3.1e-14) of the largest displacement, pinned 1e-12 (PIN_EXACT) |
//! | P8 | the limits (seat condition 2): the machine's, the document's, the smaller | — | `TooLarge` names whose limit and the figure needed; the worked document solves in a 64 MiB window | exact |
//!
//! SR1349's uniform prescribed bar (c1) needs nu 0 (a gripped end restrains no lateral contraction only then): the
//! library has no nu 0 entry, so its kind=moved row here is the guided cantilever (c2), SR1349's own closed form.

use doc_core::{Limits, Solved, StudyFault, StudyOut, Whose, read, replay, replay_with, solve_study};
use fea_core::{Load, Ref, StudyResult, Support, VolMesh};
use brep_core::Vec3;

const LIM: Limits = Limits::new(50_000_000, 1 << 34);
const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";
const E: f64 = 210000.0;
const NU: f64 = 0.3;
/// P7 / P6: the largest node error of the exact uniaxial field, relative to the largest displacement (measured 3.9e-14 /
/// 3.1e-14 on the envelope road, pinned 1e-12). FEA-SCALE SR1470 (a moved pin): the 13,518-DOF cut bar's plan is past
/// the re-derived ENVELOPE_FLOPS, so Auto solves it on PCG with smoothed aggregation, exact to the PCG stop (a true
/// relative residual under 1e-9), not to rounding: measured 3.7e-11 (P7); pinned 1e-10.
const PIN_EXACT: f64 = 1e-10;

fn rect(sk: &str, z: f64, x0: &str, y0: f64, x1: &str, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// The 10 x 10 bar `len` long (the SR1333 cantilever), its material and a study at `h` with `tail` (supports, loads).
fn bar(len: &str, h: &str, tail: &str) -> String {
    format!(
        "{HEAD}{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length={len}\nmaterial m1 of=bar lib=steel-s235\nstudy t1 of=bar h={h}\n{tail}",
        rect("s1", 0.0, "0", 0.0, "10", 10.0)
    )
}

fn study(text: &str) -> StudyOut {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.studies[0].clone()
}

fn solved(s: &StudyOut) -> Solved {
    solve_study(s, LIM, brep_core::Tol::DEFAULT).unwrap_or_else(|e| panic!("{e}"))
}

/// The durable word of the one body face whose boundary triangles all lie where `on` says (a person's pick).
fn face_at(m: &VolMesh, on: impl Fn(Vec3) -> bool) -> Ref {
    let mut ids: Vec<fea_core::Id> = Vec::new();
    for b in &m.boundary {
        if b.nodes[..3].iter().all(|&i| on(m.nodes[i as usize])) && !ids.contains(&b.face) {
            ids.push(b.face);
        }
    }
    ids.retain(|id| m.boundary.iter().filter(|b| b.face == *id).all(|b| b.nodes[..3].iter().all(|&i| on(m.nodes[i as usize]))));
    assert_eq!(ids.len(), 1, "one face");
    m.face_ref(ids[0]).unwrap()
}

/// The road adds nothing: the document's study re-run by hand on the same mesh, each support and load with its face
/// picked by geometry (`picks[k]` for the k-th face statement in order), gives the same bits.
fn same_as_direct(s: &StudyOut, out: &Solved, picks: &[&dyn Fn(Vec3) -> bool]) {
    let m = out.mesh.mesh();
    let mut k = 0;
    let mut pick = |x: Option<&Ref>| -> Option<Ref> {
        x.map(|r| {
            let g = face_at(m, picks[k]);
            assert_eq!(m.face(r), m.face(&g), "statement face {k}: the document's word and the pick are one face");
            k += 1;
            g
        })
    };
    let supports: Vec<Support> = s
        .supports
        .iter()
        .map(|(_, x)| match (x.clone(), pick(x.face())) {
            (Support::Fixed { .. }, Some(face)) => Support::Fixed { face },
            (Support::Roller { .. }, Some(face)) => Support::Roller { face },
            (Support::Cylinder { radial, axial, tangential, .. }, Some(face)) => Support::Cylinder { face, radial, axial, tangential },
            (Support::Moved { by, .. }, Some(face)) => Support::Moved { face, by },
            (other, _) => other,
        })
        .collect();
    let loads: Vec<Load> = s
        .loads
        .iter()
        .map(|(_, x)| match (x.clone(), pick(x.face())) {
            (Load::Force { total, .. }, Some(face)) => Load::Force { face, total },
            (Load::Pressure { p, .. }, Some(face)) => Load::Pressure { face, p },
            (Load::Remote { force, at, .. }, Some(face)) => Load::Remote { face, force, at },
            (Load::Moment { moment, .. }, Some(face)) => Load::Moment { face, moment },
            (other, _) => other,
        })
        .collect();
    let mut st = fea_core::Study::new(m, &s.material, brep_core::Tol::DEFAULT);
    st.supports = supports;
    st.loads = loads;
    st.budget = (LIM.bytes - m.heap_bytes()) as usize;
    let direct = fea_core::run(&st).unwrap();
    assert_eq!(bits(&direct), bits(&out.result), "the document road is bit-identical to the direct run");
}

fn bits(r: &StudyResult) -> Vec<u64> {
    r.displacement.iter().flat_map(|v| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]).collect()
}

/// The area-weighted mean displacement over the face `word` (consistent weights, cantilever_study.rs's sampling).
fn face_mean(m: &VolMesh, word: &Ref, r: &StudyResult) -> Vec3 {
    let id = m.body.faces[m.face(word).unwrap() as usize].id;
    let (mut s, mut w) = (Vec3::ZERO, 0.0);
    for b in m.boundary.iter().filter(|b| b.face == id) {
        let coords: Vec<Vec3> = b.nodes.iter().map(|&i| m.nodes[i as usize]).collect();
        let fe = fea_core::face_traction(&coords, Vec3::X).unwrap();
        for j in 0..6 {
            s += r.displacement[b.nodes[j] as usize] * fe[3 * j];
            w += fe[3 * j];
        }
    }
    s * (1.0 / w)
}

fn mean(ids: &[usize], f: impl Fn(usize) -> f64) -> f64 {
    ids.iter().map(|&k| f(k)).sum::<f64>() / ids.len() as f64
}

/// Timoshenko's free-tip cantilever deflection (P L^3 / (3 E I) + P L / (k G A)) of the 10 x 10 bar.
fn timoshenko(p: f64, l: f64) -> f64 {
    let (i, g) = (10.0f64.powi(4) / 12.0, E / (2.0 * (1.0 + NU)));
    p * l * l * l / (3.0 * E * i) + p * l / (5.0 / 6.0 * g * 100.0)
}

#[test]
fn p1_the_cantilever_through_the_document_is_timoshenko() {
    let s = study(&bar("100", "(10/3)", "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n"));
    assert!(s.sweep.is_some());
    let out = solved(&s);
    let m = out.mesh.mesh();
    let w = -face_mean(m, s.loads[0].1.face().unwrap(), &out.result).y;
    let timo = timoshenko(100.0, 100.0);
    let mids: Vec<usize> = (0..m.nodes.len()).filter(|&k| m.nodes[k].z == 50.0 && m.nodes[k].y == 10.0).collect();
    assert!(!mids.is_empty());
    let szz = mean(&mids, |k| out.result.nodal_stress[k][2]);
    println!("P1 {}: tip {w:.6} mm / Timoshenko {timo:.6} = {:.6} (SR1333 0.991179); sigma_zz mid-span {szz:.4} MPa / 30 = {:.6}", out.mesh, w / timo, szz / 30.0);
    assert!((w / timo - 1.0).abs() <= 0.01, "tip within 1 %");
    assert!((szz / 30.0 - 1.0).abs() <= 0.02, "sigma_zz within 2 %");
    same_as_direct(&s, &out, &[&|x: Vec3| x.z == 0.0, &|x: Vec3| x.z == 100.0]);
}

#[test]
fn p2_the_thick_cylinder_through_the_document_is_lame() {
    let (ri, ro, p) = (10.0, 20.0, 100.0);
    let q = std::f64::consts::FRAC_PI_2;
    let text = format!(
        "{HEAD}sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c sketch=s x=0 y=0\npoint a sketch=s x={ri} y=0\npoint b sketch=s x={ro} y=0\n\
         point e sketch=s x=0 y={ro}\npoint f sketch=s x=0 y={ri}\nline l0 sketch=s a=a b=b\narc k1 sketch=s centre=c r={ro} start=0 end={q}\n\
         line l2 sketch=s a=e b=f\narc k2 sketch=s centre=c r={ri} start=0 end={q}\nextrude wall sketch=s outer=l0 dir=[0 0 1] length=10\n\
         material m1 of=wall lib=steel-s235\nstudy t1 of=wall h=2.5\n\
         support x0 study=t1 kind=roller face=[swept extrude l2]\nsupport y0 study=t1 kind=roller face=[swept extrude l0]\n\
         support z0 study=t1 kind=roller face=[extrude cap_start 0 0]\nload bore study=t1 face=[swept extrude k2] pressure={p}\n"
    );
    let s = study(&text);
    let out = solved(&s);
    let m = out.mesh.mesh();
    let r = &out.result;
    let on = |rad: f64| -> Vec<usize> { (0..m.nodes.len()).filter(|&k| ((m.nodes[k].x.hypot(m.nodes[k].y)) - rad).abs() <= 1e-9).collect() };
    let hoop = |k: usize| {
        let (s, x) = (r.nodal_stress[k], m.nodes[k]);
        (s[0] * x.y * x.y - 2.0 * s[5] * x.x * x.y + s[1] * x.x * x.x) / (x.x * x.x + x.y * x.y)
    };
    let ur = |k: usize| (r.displacement[k].x * m.nodes[k].x + r.displacement[k].y * m.nodes[k].y) / m.nodes[k].x.hypot(m.nodes[k].y);
    let kk = p * ri * ri / (ro * ro - ri * ri);
    let st = |rr: f64| kk * (1.0 + ro * ro / (rr * rr));
    let u = |rr: f64| p * ri * ri / (E * (ro * ro - ri * ri)) * ((1.0 - NU) * rr + (1.0 + NU) * ro * ro / rr);
    let (ni, no) = (on(ri), on(ro));
    let e = [mean(&ni, hoop) / st(ri) - 1.0, mean(&no, hoop) / st(ro) - 1.0, mean(&ni, ur) / u(ri) - 1.0, mean(&no, ur) / u(ro) - 1.0];
    println!("P2 {}: hoop r_i {:+.4} %, hoop r_o {:+.4} %, u_r r_i {:+.4} %, u_r r_o {:+.4} % (SR1333 h 2.5: -0.4374 / -0.0528 / -0.0065 / -0.0040 %)", out.mesh, 100.0 * e[0], 100.0 * e[1], 100.0 * e[2], 100.0 * e[3]);
    for v in e {
        assert!(v.abs() <= 0.01, "within 1 %");
    }
    same_as_direct(&s, &out, &[&|x: Vec3| x.x.abs() <= 1e-9, &|x: Vec3| x.y.abs() <= 1e-9, &|x: Vec3| x.z.abs() <= 1e-9, &|x: Vec3| (x.x.hypot(x.y) - ri).abs() <= 1e-9]);
}

#[test]
fn p3_the_guided_cantilever_through_the_document() {
    let s = study(&bar("100", "(10/3)", "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nsupport tip study=t1 kind=moved face=[extrude cap_end 0 0] by=[0 -0.1 0]\n"));
    let out = solved(&s);
    let (i, g) = (10.0f64.powi(4) / 12.0, E / (2.0 * (1.0 + NU)));
    let p_closed = 0.1 / (100.0f64.powi(3) / (12.0 * E * i) + 100.0 / (5.0 / 6.0 * g * 100.0));
    let p = -out.result.reactions[1].force.y;
    let r = &out.result;
    let ident = (r.energy - 0.5 * (r.work.loads + r.work.supports)).abs() / r.energy;
    println!("P3 {}: reaction {p:.6} N / closed {p_closed:.6} - 1 = {:+.4} % (SR1349 +1.7643 %); energy identity {ident:.2e}", out.mesh, 100.0 * (p / p_closed - 1.0));
    assert!((p / p_closed - 1.0).abs() <= 0.02, "within 2 %");
    assert!(ident <= 1e-9, "the energy identity");
    same_as_direct(&s, &out, &[&|x: Vec3| x.z == 0.0, &|x: Vec3| x.z == 100.0]);
}

#[test]
fn p4_a_remote_force_and_a_couple_through_the_document() {
    let (p, a, l) = (100.0, 50.0, 100.0);
    let (i, g) = (10.0f64.powi(4) / 12.0, E / (2.0 * (1.0 + NU)));
    let remote = p * l * l * l / (3.0 * E * i) + p * a * l * l / (2.0 * E * i) + p * l / (5.0 / 6.0 * g * 100.0);
    let couple = p * a * l * l / (2.0 * E * i);
    let band = 0.010813;
    for (label, load, closed) in [
        ("remote", "load arm study=t1 face=[extrude cap_end 0 0] remote=[0 -100 0] at=[5 5 150]\n", remote),
        ("moment", "load arm study=t1 face=[extrude cap_end 0 0] moment=[5000 0 0]\n", couple),
    ] {
        let s = study(&bar("100", "5", &format!("support root study=t1 kind=fixed face=[extrude cap_start 0 0]\n{load}")));
        let out = solved(&s);
        let w = -face_mean(out.mesh.mesh(), s.loads[0].1.face().unwrap(), &out.result).y;
        let applied = out.result.balance.applied_force;
        let want = if label == "remote" { Vec3::new(0.0, -100.0, 0.0) } else { Vec3::ZERO };
        println!("P4 {label}: tip {w:.6} / closed {closed:.6} - 1 = {:+.4} % (SR1349 h 5: -0.9218 / -0.7075 %); applied force {:?}", 100.0 * (w / closed - 1.0), applied);
        assert!((w / closed - 1.0).abs() <= band, "within SR1333's band");
        assert!((applied - want).mag() <= 1e-12 * 100.0, "the applied resultant");
        same_as_direct(&s, &out, &[&|x: Vec3| x.z == 0.0, &|x: Vec3| x.z == 100.0]);
    }
}

#[test]
fn p5_two_pins_through_the_document_carry_the_statics() {
    let p = 1000.0;
    let text = format!(
        "{HEAD}{}point h1p sketch=s1 x=15 y=15\ncircle h1 sketch=s1 centre=h1p r=5\npoint h2p sketch=s1 x=45 y=15\ncircle h2 sketch=s1 centre=h2p r=5\n\
         extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=5\nmaterial m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5 quarter=4\n\
         support pin1 study=t1 kind=cylinder face=[swept extrude h1] radial=yes axial=yes tangential=no\n\
         support pin2 study=t1 kind=cylinder face=[swept extrude h2] radial=yes axial=no tangential=no\n\
         load end study=t1 face=[swept extrude s1l2] force=[0 -{p} 0]\n",
        rect("s1", 0.0, "0", 0.0, "80", 30.0)
    );
    let s = study(&text);
    let out = solved(&s);
    let r = &out.result;
    let (r1, r2) = (r.reactions[0].force, r.reactions[1].force);
    let e = [r1.y - (p - 65.0 * p / 30.0), r2.y - 65.0 * p / 30.0, r1.x + r2.x, r.reactions[0].pin.unwrap().axial];
    println!("P5 {}: R1 {:?} R2 {:?}; statics residuals {:?}", out.mesh, r1, r2, e);
    for v in e {
        assert!(v.abs() <= fea_core::BALANCE_REL * p, "statics");
    }
    for re in &r.reactions {
        let pin = re.pin.unwrap();
        assert!((pin.radial + pin.axis * pin.axial - re.force).mag() <= 1e-12 * p);
    }
    let hole = |cx: f64| move |x: Vec3| ((x.x - cx).hypot(x.y - 15.0) - 5.0).abs() <= 1e-9;
    same_as_direct(&s, &out, &[&hole(15.0), &hole(45.0), &|x: Vec3| x.x == 80.0]);
}

/// P7's document: a box `len` long cut back by 20 to a bar `len - 20` long (the general road), rollers on x = 0, y = 0,
/// z = 0, `pressure=-50` (tension) on the cut face.
fn cut_bar() -> String {
    format!(
        "{HEAD}param len value=120\n{}extrude bar sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{}extrude trim sketch=s3 outer=s3l1 dir=[0 0 1] length=12 as=cut into=bar\n\
         material m1 of=bar lib=steel-s235\nstudy t1 of=bar h=5\n\
         support x0 study=t1 kind=roller face=[operand 0 [swept extrude s1l4]]\nsupport y0 study=t1 kind=roller face=[operand 0 [swept extrude s1l1]]\n\
         support z0 study=t1 kind=roller face=[operand 0 [extrude cap_start 0 0]]\nload pull study=t1 face=[operand 1 [swept extrude s3l4]] pressure=-50\n",
        rect("s1", 0.0, "0", 0.0, "(len)", 10.0),
        rect("s3", -1.0, "(len - 20)", -1.0, "(len + 10)", 11.0)
    )
}

/// The exact uniaxial field's largest node error relative to the largest displacement.
fn uniaxial_error(out: &Solved, sigma: f64) -> f64 {
    let m = out.mesh.mesh();
    let (mut worst, mut umax) = (0.0f64, 0.0f64);
    for (k, x) in m.nodes.iter().enumerate() {
        let exact = Vec3::new(sigma * x.x / E, -NU * sigma * x.y / E, -NU * sigma * x.z / E);
        worst = worst.max((out.result.displacement[k] - exact).mag());
        umax = umax.max(exact.mag());
    }
    worst / umax
}

#[test]
fn p6_p7_a_cut_bar_is_exact_on_the_general_road_and_follows_its_length() {
    let text = cut_bar();
    let s = study(&text);
    assert!(s.sweep.is_none(), "a cut body: the general road");
    let out = solved(&s);
    let err = uniaxial_error(&out, 50.0);
    println!("P7 {}: largest node error / largest displacement {err:.3e}", out.mesh);
    assert!(err <= PIN_EXACT, "exact uniaxial field");
    same_as_direct(&s, &out, &[&|x: Vec3| x.x.abs() <= 1e-9, &|x: Vec3| x.y.abs() <= 1e-9, &|x: Vec3| x.z.abs() <= 1e-9, &|x: Vec3| (x.x - 100.0).abs() <= 1e-9]);
    // P6: the length is a param; the study follows it.
    let d = read(&text).unwrap();
    let r = replay_with(&d, d.tol, &[("len", 80.0)]).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let short = solve_study(&r.studies[0], LIM, d.tol).unwrap();
    let xmax = short.mesh.mesh().nodes.iter().fold(0.0f64, |a, x| a.max(x.x));
    let err = uniaxial_error(&short, 50.0);
    println!("P6 len 80 (bar {xmax}): {}: largest node error / largest displacement {err:.3e}", short.mesh);
    assert_eq!(xmax, 60.0, "the bar is now 60 long");
    assert!(err <= PIN_EXACT);
}

#[test]
fn p8_the_machine_and_the_document_limits() {
    let tail = "support root study=t1 kind=fixed face=[extrude cap_start 0 0]\nload tip study=t1 face=[extrude cap_end 0 0] force=[0 -100 0]\n";
    let t = brep_core::Tol::DEFAULT;
    let mut shown = String::new();
    // The worked cantilever (no caps) solves on a machine with a 64 MiB window.
    let s = study(&bar("100", "5", tail));
    let small = Limits::new(1_000_000, 64 << 20);
    let ok = solve_study(&s, small, t).unwrap();
    println!("64 MiB window: {} solved, {} bytes", ok.mesh, ok.result.cost.bytes + ok.mesh.mesh().heap_bytes());
    // Elements: the machine's limit, the document's cap, and the smaller of the two.
    let few = Limits::new(100, 1 << 34);
    let e = solve_study(&s, few, t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { what: "elements", cap: 100, whose: Whose::Machine, .. }), "{e:?}");
    shown.push_str(&format!("{e}\n"));
    let capped = study(&bar("100", "5", tail).replace("study t1 of=bar h=5", "study t1 of=bar h=5 elements=50"));
    let e = solve_study(&capped, LIM, t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { what: "elements", cap: 50, whose: Whose::Document, .. }), "{e:?}");
    shown.push_str(&format!("{e}\n"));
    let e = solve_study(&capped, few, t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { cap: 50, whose: Whose::Document, .. }), "the document's 50 under the machine's 100: {e:?}");
    let loose = study(&bar("100", "5", tail).replace("study t1 of=bar h=5", "study t1 of=bar h=5 elements=5000"));
    let e = solve_study(&loose, few, t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { cap: 100, whose: Whose::Machine, .. }), "the machine's 100 under the document's 5000: {e:?}");
    // Bytes: the machine's, the document's, and the mesh counted in them.
    let tight = Limits::new(1_000_000, 2_000_000);
    let e = solve_study(&s, tight, t).unwrap_err();
    let StudyFault::TooLarge { what: "bytes", needed, cap: 2_000_000, whose: Whose::Machine, .. } = e else { panic!("{e:?}") };
    assert!(needed > 2_000_000 && needed as usize >= ok.mesh.mesh().heap_bytes());
    shown.push_str(&format!("{e}\n"));
    let budget = study(&bar("100", "5", tail).replace("study t1 of=bar h=5", "study t1 of=bar h=5 budget=2000000"));
    let e = solve_study(&budget, small, t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { what: "bytes", cap: 2_000_000, whose: Whose::Document, .. }), "{e:?}");
    shown.push_str(&format!("{e}\n"));
    let e = solve_study(&s, Limits::new(1_000_000, 1000), t).unwrap_err();
    assert!(matches!(e, StudyFault::TooLarge { what: "bytes", cap: 1000, .. }), "the mesh alone is past 1000 bytes: {e:?}");
    // A fea refusal names its statement and its face as written: a load and a support on the two parts of ONE merged
    // face (a flush join), and a mesh refusal names the study.
    let join = format!(
        "{HEAD}{}extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10\n{}extrude more sketch=s2 outer=s2l1 dir=[0 0 1] length=10 as=join into=plate\n\
         material m1 of=plate lib=steel-s235\nstudy t1 of=plate h=5\nsupport hold study=t1 kind=fixed face=[operand 0 [extrude cap_end 0 0]]\n\
         load press study=t1 face=[operand 1 [extrude cap_end 0 0]] pressure=1\n",
        rect("s1", 0.0, "0", 0.0, "40", 10.0),
        rect("s2", 0.0, "40", 0.0, "80", 10.0)
    );
    let e = solve_study(&study(&join), LIM, t).unwrap_err();
    assert!(matches!(&e, StudyFault::Fea { id, error: fea_core::FeaError::LoadOnSupport { .. }, .. } if id == "press"), "{e:?}");
    shown.push_str(&format!("{e}\n"));
    let rod = format!(
        "{HEAD}sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c sketch=s x=0 y=0\ncircle k sketch=s centre=c r=5\nextrude rod sketch=s outer=k dir=[0 0 1] length=50\n\
         material m1 of=rod lib=steel-s235\nstudy t1 of=rod h=20\n{tail}"
    );
    let e = solve_study(&study(&rod), LIM, t).unwrap_err();
    assert!(matches!(&e, StudyFault::Mesh { refusal: volmesh_core::Refusal::MeshTooCoarse { .. }, .. }), "{e:?}");
    shown.push_str(&format!("{e}\n"));
    print!("{shown}");
    assert_eq!(shown, PIN_SAID);
}

const PIN_SAID: &str = r#"TooLarge: study t1 (line 13) needs 1080 elements, past this machine's limit of 100; a coarser h asks for less
TooLarge: study t1 (line 13) needs 1080 elements, past the document's elements=50; raise or remove elements=
TooLarge: study t1 (line 13) needs 3461212 bytes, past this machine's limit of 2000000; a coarser h asks for less
TooLarge: study t1 (line 13) needs 3461212 bytes, past the document's budget=2000000; raise or remove budget=
press (line 25): LoadOnSupport: load press is on [operand 1 [extrude cap_end 0 0]], held by support hold
study t1 (line 7) did not mesh: MeshTooCoarse: at h 20 the sketch entity k spans more than 45 degrees of its circle per element edge; h=3.926991 or quarter=<n> meshes it
"#;
