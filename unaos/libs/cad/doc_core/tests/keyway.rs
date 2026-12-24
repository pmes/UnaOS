// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CURVED (LEDGER SR1559): the SR1520 shaft's keyways replay (they refused `partial cut across a curved face`): a
//! closed keyway and a run-out keyway against the prism-minus-segment formula; the shaft's cylinder stays ONE face, so
//! the word written before the cut still names it after; the keyed shaft meshes by the general road (SR1570's edge
//! limit) and STUDIES through the document (SR1571): F / A away from the keyway, the stress at the keyway's floor edge
//! read with its patch gap and never called a strength figure. A cut the mesher still refuses says so.

mod thin;

use doc_core::{Limits, Progress, Tol, read, replay, solve_study_watched};

const SHAFT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=60 y=0
point c sketch=s1 x=60 y=8
point d sketch=s1 x=30 y=8
point e sketch=s1 x=30 y=12
point f sketch=s1 x=0 y=12
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=e
line l5 sketch=s1 a=e b=f
line l6 sketch=s1 a=f b=a
revolve sh sketch=s1 outer=l1 axis_o=[0 0] axis_d=[1 0] angle=6.283185307179586
";

/// The keyway sketch at z 13 (above the shaft), x from x0 to x1, 4 wide, cut 3.5 deep (floor at z 9.5).
fn keyway(on: &str, x0: f64, x1: f64) -> String {
    format!(
        "sketch s2 o=[0 0 13] z=[0 0 1] x=[1 0 0]
point ka sketch=s2 x={x0} y=-2
point kb sketch=s2 x={x1} y=-2
point kc sketch=s2 x={x1} y=2
point kd sketch=s2 x={x0} y=2
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[0 0 -1] length=3.5 as=cut into={on}
"
    )
}

/// The removed volume of a keyway of length l: l (a sqrt(R^2 - a^2) + R^2 asin(a/R) - 2 a zb), a 2, R 12, zb 9.5.
fn removed(l: f64) -> f64 {
    let (a, r, zb) = (2.0f64, 12.0f64, 9.5f64);
    l * (a * (r * r - a * a).sqrt() + r * r * (a / r).asin() - 2.0 * a * zb)
}

fn shaft_volume() -> f64 {
    std::f64::consts::PI * (144.0 * 30.0 + 64.0 * 30.0)
}

#[test]
fn the_sr1520_keyways_replay_to_the_formula() {
    let tol = Tol::default();
    for (x0, x1, l) in [(5.0, 25.0, 20.0), (-1.0, 25.0, 25.0)] {
        let text = format!("{SHAFT}{}", keyway("sh", x0, x1));
        let r = replay(&read(&text).unwrap(), tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let b = &r.bodies.iter().find(|b| b.id == "sh").expect("the cut body").brep;
        let v = brep_core::properties(b, tol).unwrap().volume;
        let want = shaft_volume() - removed(l);
        assert!(((v - want) / want).abs() <= 1e-12, "keyway {x0}..{x1}: {v} vs {want}");
        // The shaft's r 12 face is ONE cut face whose word is the l5 revolve's, so a word written before the cut names
        // it after (a split face's word would refuse Ambiguous).
        let doc = read(&text).unwrap();
        let cut: Vec<u32> = (0..b.faces.len() as u32).filter(|&f| brep_core::trim::is_cut(b, f)).collect();
        assert_eq!(cut.len(), 1);
        let rf = b.face_ref(cut[0]).expect("one face, one word");
        let word = doc_core::face_word(&doc, &rf).expect("spelled");
        assert!(word.contains("[swept revolve l5]"), "{word}");
        assert_eq!(b.resolve_face(&rf).expect("the word resolves"), cut[0]);
    }
}

/// The filleted shaft (SR1520's chamfer and shoulder fillet), then the keyway; fixed at x 0, pulled down at x 60.
fn study_text(h: f64) -> String {
    format!(
        "{SHAFT}chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1
fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1
{}material m1 of=sh lib=steel-s235
study t1 of=sh h={h} quarter=2
support root study=t1 kind=fixed face=[swept revolve l6]
load tip study=t1 face=[swept revolve l2] force=[0 0 -500]
",
        keyway("sh", 5.0, 25.0)
    )
}

/// The radial-walled slot (a wedge drawn in x = 5, extruded 20 along the axis): walls through the axis at -+ 20 degrees,
/// floor plane at z 9; removed L (alpha R^2 - c^2 tan alpha) inside r 12.
fn wedge() -> String {
    let (al, c) = (20f64.to_radians(), 9.0f64);
    let t = c * al.tan();
    let (w3, h3) = (14.0 * al.sin(), 14.0 * al.cos());
    format!(
        "sketch s2 o=[5 0 0] z=[1 0 0] x=[0 1 0]
point ka sketch=s2 x={} y={c}
point kb sketch=s2 x={t} y={c}
point kc sketch=s2 x={w3} y={h3}
point kd sketch=s2 x={} y={h3}
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[1 0 0] length=20 as=cut into=sh
",
        -t, -w3
    )
}

/// The part-way flat: z >= 10 from x 5 to 25, no side walls.
const FLAT: &str = "sketch s2 o=[0 0 13] z=[0 0 1] x=[1 0 0]
point ka sketch=s2 x=5 y=-13
point kb sketch=s2 x=25 y=-13
point kc sketch=s2 x=25 y=13
point kd sketch=s2 x=5 y=13
line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
extrude kw sketch=s2 outer=k1 dir=[0 0 -1] length=3 as=cut into=sh
";

fn with_cut(cut: &str) -> String {
    study_text(4.0).replace(&keyway("sh", 5.0, 25.0), cut)
}

fn fault(text: &str) -> String {
    let tol = Tol::default();
    let r = replay(&read(text).unwrap(), tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    match doc_core::solve_study(&r.studies[0], Limits::new(400_000, 1 << 30), tol) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("expected the mesher's refusal"),
    }
}

/// `text` with its keyway `2 half` wide.
fn wide(text: String, half: f64) -> String {
    text.replace("y=-2\n", &format!("y=-{half}\n")).replace("y=2\n", &format!("y={half}\n"))
}

/// SHARP-40 (LEDGER SR1715): the 14 wide cut, refused before: its wall, 0.25 mm high, meets the shaft at 54.31 degrees. The pull read back away from it.
#[test]
#[ignore = "release: about 224,000 elements"]
fn a_cut_wider_than_half_the_shaft_is_studied() {
    let s = thin::studied("a cut 14 wide in a shaft r 12", &wide(pulled_text(false, 5.0, 25.0, 4.0, 2), 7.0));
    let (got, want) = (mean_sxx(&s, 48.0, 2.0), 1000.0 / (std::f64::consts::PI * 64.0));
    println!("  mean axial at x 48 {got:.4} against {want:.4} MPa");
    assert!((got / want - 1.0).abs() < 0.01, "{got} {want}");
}

/// SR1571: a part-way flat's 33.56 degree corner (under the mesher's 36), and a cut wider than half the shaft (14 wide in
/// r 12: its wall meets the shaft at 54.31 degrees, under 60), are modelled and exported, and the study says so. SHARP-40 (LEDGER SR1715), old ->
/// new: the 14 wide cut is studied (`a_cut_wider_than_half_the_shaft_is_studied`); 19 wide (37.66 degrees) is refused in the same words.
#[test]
fn a_cut_the_mesher_refuses_says_it_is_not_yet_studied() {
    let said = fault(&with_cut(FLAT));
    assert!(
        said.ends_with("; the cut into the shaft leaves a 33.56 degree corner; the mesher takes face corners of 36 degrees or more: this part can be modelled and exported but not yet studied"),
        "{said}"
    );
    let said = fault(&wide(study_text(4.0), 9.5).replace("length=3.5", "length=6.5"));
    assert!(
        said.ends_with("; the cut's wall meets the shaft at 37.66 degrees; the mesher takes convex edges of 40 degrees or more: this part can be modelled and exported but not yet studied"),
        "{said}"
    );
}

/// The shaft (its shoulder and end filleted / chamfered when `dressed`), its keyway from x0 to x1, fixed at x 0 and
/// PULLED by 1 kN along the axis at x 60: F / A is the hand value away from the keyway, the shoulder and the ends.
fn pulled_text(dressed: bool, x0: f64, x1: f64, h: f64, quarter: u32) -> String {
    let dress = if dressed {
        "chamfer ch on=sh edges=[[edge [swept revolve l2] [swept revolve l3]]] d1=1 d2=1
fillet fs on=ch edges=[[edge [swept revolve l3] [swept revolve l4]]] r=1
"
    } else {
        ""
    };
    format!(
        "{SHAFT}{dress}{}material m1 of=sh lib=steel-s235
study t1 of=sh h={h} quarter={quarter}
support root study=t1 kind=fixed face=[swept revolve l6]
load tip study=t1 face=[swept revolve l2] force=[1000 0 0]
",
        keyway("sh", x0, x1)
    )
}

/// The mesher's own reproduction (fea_core tests/sharp_keyway.rs) as a document: r 12 x 60, the keyway 4 wide, its floor
/// at z 8.5, the full length (`len`, 60 there), fixed at one end, 1 kN along the axis.
fn plain_text(len: f64, h: f64, quarter: u32) -> String {
    let shaft = SHAFT.replace("point c sketch=s1 x=60 y=8\npoint d sketch=s1 x=30 y=8\npoint e sketch=s1 x=30 y=12\n", "point c sketch=s1 x=60 y=12\n");
    let shaft = shaft.replace("line l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=e\nline l5 sketch=s1 a=e b=f\n", "line l5 sketch=s1 a=c b=f\n").replace("x=60", &format!("x={len}"));
    format!(
        "{shaft}{}material m1 of=sh lib=steel-s235
study t1 of=sh h={h} quarter={quarter}
support root study=t1 kind=fixed face=[swept revolve l6]
load tip study=t1 face=[swept revolve l2] force=[1000 0 0]
",
        keyway("sh", -1.0, len + 1.0).replace("length=3.5", "length=4.5")
    )
}

/// A studied keyed shaft's figures: the mean axial stress of the nodes within `half` of a section x, against F / A there.
fn mean_sxx(s: &doc_core::Solved, x: f64, half: f64) -> f64 {
    let m = s.mesh.mesh();
    let at: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].x - x).abs() < half).collect();
    assert!(!at.is_empty(), "nodes at x {x}");
    at.iter().map(|&i| s.result.nodal_stress[i][0]).sum::<f64>() / at.len() as f64
}

/// The highest von Mises on the keyway's two floor edges (y -+ 2, z `zf`), where, and the patch gap THERE (the largest
/// |recovered - reported| on the elements holding that node over its value: fea_core `patch_gap`'s rule at this node).
fn keyway_root(s: &doc_core::Solved, zf: f64) -> (f64, [f64; 3], f64) {
    let m = s.mesh.mesh();
    let r = &s.result;
    let on = |i: usize| (m.nodes[i].z - zf).abs() < 1e-6 && (m.nodes[i].y.abs() - 2.0).abs() < 1e-6;
    let n = (0..m.nodes.len()).filter(|&i| on(i)).max_by(|&a, &b| r.nodal_von_mises[a].total_cmp(&r.nodal_von_mises[b])).expect("a node on a floor edge");
    let v = r.nodal_von_mises[n];
    let gap = m.tets.iter().filter(|t| t.contains(&(n as u32))).flat_map(|t| t.iter().map(|&j| j as usize)).map(|j| (r.estimate.recovered_von_mises[j] - r.nodal_von_mises[j]).abs()).fold(0.0, f64::max);
    (v, [m.nodes[n].x, m.nodes[n].y, m.nodes[n].z], gap / v)
}

/// SR1571: a keyed shaft STUDIED through the document (r 12, 30 long, the keyway its full length; 7,062 DOF): the mean
/// axial stress at mid length is F / A of the keyed section (measured 0.37 % under it at this coarse mesh), and the
/// SR1520 shaft itself, dressed and keyed, is forecast instead of refused.
#[test]
fn a_keyed_shaft_studies() {
    let s = solve(&plain_text(30.0, 10.0, 2), 10.0, Limits { elements: 20_000, bytes: 1 << 29, check_dofs: 0 });
    let (a, r, zb) = (2.0f64, 12.0f64, 8.5f64);
    let area = std::f64::consts::PI * 144.0 - (a * (r * r - a * a).sqrt() + r * r * (a / r).asin() - 2.0 * a * zb);
    let (m, want) = (mean_sxx(&s, 15.0, 3.0), 1000.0 / area);
    assert!(((m - want) / want).abs() < 0.005, "{m} vs {want}");
    let (v, at, gap) = keyway_root(&s, zb);
    println!("floor edge {v:.3} at {at:.3?}, patch gap there {gap:.4}");
    assert!((at[1].abs() - 2.0).abs() < 1e-6 && gap < 0.05, "the root reads with its patch gap: {gap}");
    for (x0, x1) in [(5.0, 25.0), (-1.0, 25.0)] {
        let r = replay(&read(&pulled_text(true, x0, x1, 4.0, 2)).unwrap(), Tol::default());
        assert!(r.failures.is_empty());
        let fc = doc_core::forecast_study(&r.studies[0], Tol::default()).expect("the general road").expect("a forecast, not a refusal");
        println!("{}", doc_core::forecast_words(&fc));
    }
}

/// SR1571 the measure (release, one size at a time): the SR1520 / SR1559 keyed shafts through the document.
#[test]
#[ignore = "release: the keyed shaft documents studied, h 4 to 2"]
fn the_keyed_shafts_study() {
    let a8 = 1000.0 / (std::f64::consts::PI * 64.0);
    for (name, text) in [
        ("bent, closed keyway, dressed, h 4 q2", study_text(4.0)),
        ("pulled, closed keyway, plain shoulder, h 4 q2", pulled_text(false, 5.0, 25.0, 4.0, 2)),
        ("pulled, closed keyway, dressed, h 4 q2", pulled_text(true, 5.0, 25.0, 4.0, 2)),
        ("pulled, run-out keyway, dressed, h 4 q2", pulled_text(true, -1.0, 25.0, 4.0, 2)),
        ("pulled, closed keyway, dressed, h 2 q4", pulled_text(true, 5.0, 25.0, 2.0, 4)),
    ] {
        println!("== {name}");
        let h: f64 = name.split(" h ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
        let s = solve(&text, h, Limits::new(400_000, 1 << 31));
        let (v, at, gap) = keyway_root(&s, 9.5);
        println!("  keyway floor edge: von Mises {v:.3} at {at:.3?}, patch gap there {gap:.3}; r 8 at x 45: mean sxx {:.4} against F / A {a8:.4}", mean_sxx(&s, 45.0, 2.0));
    }
    println!("== the mesher's reproduction as a document, h 2 q4");
    let s = solve(&plain_text(60.0, 2.0, 4), 2.0, Limits::new(400_000, 1 << 31));
    let (a, r, zb) = (2.0f64, 12.0f64, 8.5f64);
    let area = std::f64::consts::PI * 144.0 - (a * (r * r - a * a).sqrt() + r * r * (a / r).asin() - 2.0 * a * zb);
    let (v, at, gap) = keyway_root(&s, 8.5);
    println!("  mean sxx at mid length {:.4} against F / A {:.4}; floor edge {v:.3} at {at:.3?}, patch gap {gap:.3}", mean_sxx(&s, 30.0, 1.0), 1000.0 / area);
}

/// The uncut shaft's refusals keep their words (the sentence is added only at a cut face).
#[test]
fn an_uncut_body_keeps_its_refusal_words() {
    let text = study_text(4.0).replace(&keyway("sh", 5.0, 25.0), "").replace(" quarter=2", "");
    let said = fault(&text);
    assert!(said.contains("MeshTooCoarse") && !said.contains("not yet studied"), "{said}");
}

#[test]
fn the_radial_slot_replays_to_the_formula() {
    let tol = Tol::default();
    let r = replay(&read(&with_cut(&wedge())).unwrap(), tol);
    assert!(r.failures.is_empty());
    let b = &r.bodies.iter().find(|b| b.id == "sh").unwrap().brep;
    let (al, c) = (20f64.to_radians(), 9.0f64);
    let shaft = brep_core::properties(&replay(&read(&study_text(4.0).replace(&keyway("sh", 5.0, 25.0), "")).unwrap(), tol).bodies[0].brep, tol).unwrap().volume;
    let want = shaft - 20.0 * (al * 144.0 - c * c * al.tan());
    let v = brep_core::properties(b, tol).unwrap().volume;
    assert!(((v - want) / want).abs() <= 1e-12, "{v} vs {want}");
    assert_eq!((0..b.faces.len() as u32).filter(|&f| brep_core::trim::is_cut(b, f)).count(), 1);
}

/// The studied case: the radial slot meshes by the general road with its cut face and solves (release; figures in
/// docs/dev/evidence/wave36-seat/vugcut/).
#[test]
#[ignore]
fn the_radial_slot_studies() {
    solve(&with_cut(&wedge()), 4.0, Limits::new(400_000, 1 << 30));
}

fn solve(text: &str, h: f64, limits: Limits) -> doc_core::Solved {
    let tol = Tol::default();
    let r = replay(&read(text).unwrap(), tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let mut words: Vec<String> = Vec::new();
    let t0 = std::time::Instant::now();
    let mut meshed = None;
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        if p.stage != doc_core::StudyStage::Meshing && meshed.is_none() {
            meshed = Some(t0.elapsed().as_secs_f64());
        }
        true
    };
    let s = solve_study_watched(&r.studies[0], limits, tol, &mut w).unwrap_or_else(|e| panic!("h {h}: {e}"));
    if let Some(first) = words.iter().find(|x| x.starts_with("meshing: about ")) {
        println!("{first}");
    }
    println!(
        "h {h}: {} T10, {:.1} s; peak {:.3} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.3}",
        s.mesh.mesh().tets.len(),
        t0.elapsed().as_secs_f64(),
        s.peak.peak,
        s.peak.at.x,
        s.peak.at.y,
        s.peak.at.z,
        s.peak.patch_gap
    );
    let n = s.mesh.mesh().nodes.len();
    println!("  {} DOF; meshed at {:.1} s; {}", 3 * n, meshed.unwrap_or(0.0), s.mesh);
    for x in s.peak.sentences() {
        println!("  {x}");
    }
    s
}

/// The two long floor edges of the keyway rounded (r mm), both keyed shafts.
fn rooted(base: &str, r: f64) -> String {
    let e = |k: &str| format!("[edge [operand 1 [swept extrude {k}]] [operand 1 [extrude cap_end 0 0]]]");
    format!("{base}fillet rf on=kw edges=[{} {}] r={r}\n", e("k1"), e("k3"))
}

/// KEYWAY-ROOT-FILLET (SR1573, the measure): the two LONG floor edges round today, each adding (1 - pi / 4) r^2 of section
/// over its length; since SR1690 all four at once, the corners between them square.
#[test]
fn a_keyway_s_long_root_edges_round_alone_and_all_round_the_floor() {
    let tol = Tol::default();
    for (x0, l) in [(5.0, 20.0), (-1.0, 25.0)] {
        for r in [0.2, 0.5] {
            let rep = replay(&read(&rooted(&format!("{SHAFT}{}", keyway("sh", x0, 25.0)), r)).unwrap(), tol);
            assert!(rep.failures.is_empty(), "{}", rep.failures[0]);
            let v = brep_core::properties(&rep.bodies[0].brep, tol).unwrap().volume;
            let want = shaft_volume() - removed(l) + 2.0 * l * (1.0 - std::f64::consts::FRAC_PI_4) * r * r;
            assert!(((v - want) / want).abs() <= 1e-12, "x0 {x0} r {r}: {v} vs {want}");
        }
    }
    let all = format!("{SHAFT}{}fillet rf on=kw edges=[{}] r=0.5\n", keyway("sh", 5.0, 25.0), ["k1", "k2", "k3", "k4"].map(|k| format!("[edge [operand 1 [swept extrude {k}]] [operand 1 [extrude cap_end 0 0]]]")).join(" "));
    // Old -> new (CHAIN-MITRE, SR1690): all four floor edges at once were refused, `CornerNotBlended`, their corners square; the rounds meet in
    // each corner. 20 by 4: the section over 48 of length, less (5/3 - pi/2) r^3 at each of four corners.
    let rep = replay(&read(&all).unwrap(), tol);
    assert!(rep.failures.is_empty(), "{}", rep.failures[0]);
    let v = brep_core::properties(&rep.bodies[0].brep, tol).unwrap().volume;
    let want = shaft_volume() - removed(20.0) + 48.0 * (1.0 - std::f64::consts::FRAC_PI_4) * 0.25 - 4.0 * (5.0 / 3.0 - std::f64::consts::FRAC_PI_2) * 0.125;
    assert!(((v - want) / want).abs() <= 1e-12, "{v} vs {want}");
}

/// SR1573: the rounded root studied, or the mesher's refusal said (release; the figures in sr1573.md).
#[test]
#[ignore = "release: the keyed shaft with its root rounded"]
fn a_rounded_keyway_root_measured() {
    for r in [1.0, 0.5] {
        let text = pulled_text(false, 5.0, 25.0, 4.0, 2);
        let (cut, study) = text.split_at(text.find("material m1").unwrap());
        let rep = replay(&read(&format!("{}{study}", rooted(cut, r))).unwrap(), Tol::default());
        assert!(rep.failures.is_empty(), "{}", rep.failures[0]);
        match doc_core::forecast_study(&rep.studies[0], Tol::default()) {
            Some(Ok(fc)) => println!("r {r}: {}", doc_core::forecast_words(&fc)),
            other => println!("r {r}: {other:?}"),
        }
        let t0 = std::time::Instant::now();
        // One minute, then stopped by its own watch.
        match solve_study_watched(&rep.studies[0], Limits { elements: 60_000, bytes: 1 << 30, check_dofs: 0 }, Tol::default(), &mut |_| t0.elapsed().as_secs() < 60) {
            Ok(s) => println!("r {r}: {} in {:.1} s; peak {:.3} at {:?}, gap {:.3}", s.mesh, t0.elapsed().as_secs_f64(), s.peak.peak, s.peak.at, s.peak.patch_gap),
            Err(e) => println!("r {r}: {e} ({:.1} s)", t0.elapsed().as_secs_f64()),
        }
    }
}
