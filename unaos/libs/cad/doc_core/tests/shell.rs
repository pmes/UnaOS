// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SHELL (LEDGER SR1552): `shell <id> on=<feature> t=<mm> open=<face word>` in the document: read and written back,
//! replayed against the closed form, a study written BEFORE the shell still names its faces after it, a study on an
//! `[inner ..]` word replays, removing the statement gives the body back bit for bit, a refusal is the replay's fault by
//! name, a shelled part is studied with its forecast said first, and the SR1520 hand-drawn enclosure is compared with the
//! shell of its box.

use brep_core::Source;
use doc_core::{Fault, Limits, Progress, Stmt, Tol, read, replay, solve_study_watched, write};

const BOX: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=30 y=0
point c sketch=s1 x=30 y=20
point d sketch=s1 x=0 y=20
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude box sketch=s1 outer=l1 dir=[0 0 1] length=10
material mat of=box lib=al-6061-t6
study t1 of=box h=4
support base study=t1 kind=fixed face=[extrude cap_start 0 0]
load push study=t1 face=[inner [swept extrude l2]] force=[20 0 0]
shell sh1 on=box t=2 open=[extrude cap_end 0 0]
";

fn body(r: &doc_core::Replay, id: &str) -> brep_core::Brep {
    r.bodies.iter().find(|b| b.id == id).map(|b| b.brep.clone()).expect("the body")
}

#[test]
fn a_shell_statement_reads_writes_and_replays_to_the_closed_form() {
    let doc = read(BOX).unwrap();
    let sh = doc.stmts.iter().find(|s| matches!(s, Stmt::Shell { .. })).unwrap();
    assert_eq!(sh, &Stmt::Shell { id: "sh1".into(), on: "box".into(), t: 2.0, open: "[extrude cap_end 0 0]".into() });
    let again = read(&write(&doc)).unwrap();
    assert_eq!(again.stmts, doc.stmts, "written and read back");
    assert!(write(&doc).contains("shell sh1 on=box t=2 open=[extrude cap_end 0 0]"), "{}", write(&doc));
    let r = replay(&doc, Tol::default());
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let b = body(&r, "box");
    let v = brep_core::properties(&b, Tol::default()).unwrap().volume;
    println!("shelled 30x20x10 t 2: {v} mm3 (closed form {})", 6000.0 - 26.0 * 16.0 * 8.0);
    assert!((v - (6000.0 - 26.0 * 16.0 * 8.0)).abs() < 1e-9);
}

#[test]
fn a_study_written_before_the_shell_names_the_same_faces_after_it_and_an_inner_word_replays() {
    let r = replay(&read(BOX).unwrap(), Tol::default());
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let st = &r.studies[0];
    let b = &st.body;
    let base = b.resolve_face(&brep_core::Ref::from_word("[extrude cap_start 0 0]").unwrap()).unwrap();
    assert!(matches!(b.faces[base as usize].src, Source::Name(_)), "the support names the OUTSIDE bottom");
    let inner = b.faces.iter().filter(|f| matches!(f.src, Source::Inner { .. })).count();
    assert_eq!(inner, 5, "five inside faces");
    let (item, load) = st.loads.iter().find(|(i, _)| i.id == "push").expect("the [inner ..] load replays");
    println!("load {} on {:?}: {load:?}", item.id, item.face);
    let fea_core::Load::Force { face, .. } = load else { panic!("a force") };
    let k = b.resolve_face(face).unwrap();
    assert!(matches!(b.faces[k as usize].src, Source::Inner { .. }), "{:?} names an inside face", item.face);
}

#[test]
fn removing_the_shell_gives_the_body_back_bit_for_bit() {
    let with = replay(&read(BOX).unwrap(), Tol::default());
    let text: String = BOX.lines().filter(|l| !l.starts_with("shell ") && !l.contains("[inner ")).map(|l| alloc_line(l)).collect();
    let without = replay(&read(&text).unwrap(), Tol::default());
    let on = with.solids.iter().find(|o| o.id == "box").unwrap();
    assert_eq!(on.brep, body(&without, "box"), "the shell's `on` solid is the body without it");
}

fn alloc_line(l: &str) -> String {
    format!("{l}\n")
}

#[test]
fn a_refused_shell_is_the_replays_fault_by_name() {
    let bad = BOX.replace("shell sh1 on=box t=2", "shell sh1 on=box t=10");
    let r = replay(&read(&bad).unwrap(), Tol::default());
    let f = r.failures.iter().find(|f| f.id == "sh1").expect("the shell fails");
    println!("{f}");
    assert!(matches!(f.fault, Fault::Brep(brep_core::Refusal::ShellNarrow { .. })), "{f}");
    let gone = BOX.replace("open=[extrude cap_end 0 0]", "open=[extrude cap_end 0 7]");
    let r = replay(&read(&gone).unwrap(), Tol::default());
    let f = r.failures.iter().find(|f| f.id == "sh1").expect("the open word fails");
    println!("{f}");
    assert!(matches!(f.fault, Fault::NoSuchFace { .. }), "{f}");
}

#[test]
fn a_shelled_part_is_studied_with_its_forecast_said_first() {
    let r = replay(&read(BOX).unwrap(), Tol::default());
    let mut words: Vec<String> = Vec::new();
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        true
    };
    let s = solve_study_watched(&r.studies[0], Limits::new(400_000, 1 << 30), Tol::default(), &mut w).unwrap();
    let first = words.iter().find(|x| x.starts_with("meshing: about ")).expect("the forecast is said");
    println!("{first}\n{} T10, peak {:.3} MPa", s.mesh.mesh().tets.len(), s.peak.peak);
    assert!(first.contains("; the thinnest wall 2.000 mm between "), "{first}");
}

const ENCL: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure/encl-floor-arc.vug");

/// The SR1520 enclosure's statements up to (not including) the line starting with `stop`.
fn encl_until(stop: &str) -> String {
    let mut out = String::new();
    for l in ENCL.lines() {
        if l.starts_with(stop) {
            break;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// SR1520's hand-drawn enclosure (the box, then the 28-deep R 3 pocket cut from its top) against the shell of the same
/// box, t 2, its top opened; then both with the lip joined. Volume to the bit, or the difference named.
#[test]
fn the_hand_drawn_enclosure_against_the_shell_of_its_box() {
    let tol = Tol::default();
    let hand = encl_until("sketch s3");
    let boxonly = encl_until("sketch s2");
    let shelled = format!("{boxonly}shell sh1 on=box t=2 open=[extrude cap_end 0 0]\n");
    let lip: String = ENCL.lines().skip_while(|l| !l.starts_with("sketch s3")).take_while(|l| !l.starts_with("fillet ")).map(|l| format!("{l}\n")).collect();
    for (label, a, b) in [("no lip", hand.clone(), shelled.clone()), ("lip joined", format!("{hand}{lip}"), format!("{shelled}{lip}"))] {
        let (ra, rb) = (replay(&read(&a).unwrap(), tol), replay(&read(&b).unwrap(), tol));
        assert!(ra.failures.is_empty() && rb.failures.is_empty(), "{label}: {:?} {:?}", ra.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>(), rb.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
        let (ba, bb) = (body(&ra, "box"), body(&rb, "box"));
        let (va, vb) = (brep_core::properties(&ba, tol).unwrap().volume, brep_core::properties(&bb, tol).unwrap().volume);
        println!("{label}: hand-drawn {va:.12} ({:#018x}), shelled {vb:.12} ({:#018x}), {} ulp apart; faces {} / {}", va.to_bits(), vb.to_bits(), (va.to_bits() as i64 - vb.to_bits() as i64).abs(), ba.faces.len(), bb.faces.len());
        assert!(((va - vb) / va).abs() < 1e-14, "{label}: the same solid to rounding");
        // To the bit: the shelled body's faces summed in the hand-drawn body's order (each face matched by its surface).
        if ba.faces.len() != bb.faces.len() {
            for (nm, x) in [("hand-drawn", &ba), ("shelled", &bb)] {
                let mut rows: Vec<String> = x.shells[0].faces.iter().map(|&f| {
                    let vs: Vec<f64> = x.loops[x.faces[f as usize].outer as usize].coedges.iter().flat_map(|&c| x.edges[x.coedges[c as usize].edge as usize].v).map(|v| x.vertices[v as usize].p.z).collect();
                    format!("{:?} z {:.0}..{:.0}", x.faces[f as usize].surface.kind(), vs.iter().cloned().fold(f64::INFINITY, f64::min), vs.iter().cloned().fold(f64::NEG_INFINITY, f64::max))
                }).collect();
                rows.sort();
                println!("   {nm}: {}", rows.join("; "));
            }
        }
        if ba.faces.len() == bb.faces.len() {
            let order = face_order(&ba, &bb, tol);
            let mut re = bb.clone();
            re.shells[0].faces = order.iter().map(|&k| bb.shells[0].faces[k]).collect();
            let vr = brep_core::properties(&re, tol).unwrap().volume;
            println!("{label}: the shelled faces summed in the hand-drawn order: {vr:.12} ({:#018x}), {} ulp from the hand-drawn", vr.to_bits(), (va.to_bits() as i64 - vr.to_bits() as i64).abs());
            // Each face's own term (a shell of that face alone): where the two bodies' terms differ.
            let term = |x: &brep_core::Brep, f: u32| {
                let mut y = x.clone();
                y.shells[0].faces = vec![f];
                brep_core::volume(&y).unwrap()
            };
            let (mut sa, mut sb) = (0.0f64, 0.0f64);
            let mut differ: Vec<brep_core::SurfaceKind> = Vec::new();
            for (i, &fa) in ba.shells[0].faces.iter().enumerate() {
                let fb = bb.shells[0].faces[order[i]];
                let (ta, tb) = (term(&ba, fa), term(&bb, fb));
                sa += ta;
                sb += tb;
                if ta.to_bits() != tb.to_bits() {
                    differ.push(ba.faces[fa as usize].surface.kind());
                    println!("   face {:?} {:?}: hand-drawn term {ta:.15e}, shelled {tb:.15e} ({:+.3e})", ba.faces[fa as usize].surface.kind(), ba.faces[fa as usize].src, tb - ta);
                }
            }
            println!("   the terms summed in one order: hand-drawn {sa:.12}, shelled {sb:.12}");
            // Measured: only the four inside corner cylinders' terms differ (the pocket's in its own sketch frame at z 30
            // extruded down, the shell's in the outside R 5 cylinders' frame at z 0: one surface, another (u, v)); every
            // plane's term is the same to the bit, and the order of the sum changes nothing.
            assert_eq!(differ, vec![brep_core::SurfaceKind::Cylinder; 4], "{label}: which terms differ");
            assert_eq!(vr.to_bits(), vb.to_bits(), "{label}: the order of the sum moves no bit");
        }
        brep_core::validate(&bb, tol).unwrap();
    }
}

/// For each face of `a` (in its shell's order), the position in `b`'s shell of the face on the same surface with the same
/// outward side (matched by a point of `a`'s face lying on `b`'s surface and the outward normals agreeing).
fn face_order(a: &brep_core::Brep, b: &brep_core::Brep, tol: Tol) -> Vec<usize> {
    // The outward normal of a plane or a cylinder face at a point on it.
    let out = |f: &brep_core::Face, p: brep_core::Vec3| {
        let s = if f.reversed { -1.0 } else { 1.0 };
        match f.surface {
            brep_core::Surface::Plane { f: x } => x.z * s,
            brep_core::Surface::Cylinder { f: x, .. } => {
                let d = p - x.o;
                (d - x.z * d.dot(x.z)) * s
            }
            _ => brep_core::Vec3::ZERO,
        }
    };
    let pt = |x: &brep_core::Brep, f: u32| x.vertices[x.edges[x.coedges[x.loops[x.faces[f as usize].outer as usize].coedges[0] as usize].edge as usize].v[0] as usize].p;
    a.shells[0]
        .faces
        .iter()
        .map(|&fa| {
            let p = pt(a, fa);
            let hits: Vec<usize> = b.shells[0]
                .faces
                .iter()
                .enumerate()
                .filter(|(_, fb)| {
                    let g = &b.faces[**fb as usize];
                    g.surface.kind() == a.faces[fa as usize].surface.kind() && g.surface.distance(p) <= tol.lin && out(g, p).dot(out(&a.faces[fa as usize], p)) > 0.0
                })
                .map(|(k, _)| k)
                .collect();
            assert_eq!(hits.len(), 1, "one match for face {fa}");
            hits[0]
        })
        .collect()
}

/// Release, `#[ignore]`: SR1520's enclosure made by the shell (its box, `shell t=2`, the lip joined), studied at SR1520's
/// h 2.3 with its own support and load: the forecast, the count, the peak and its trust. Figures pinned in
/// docs/dev/evidence/wave36-seat/vugshell/sr1552.md beside SR1542's hand-drawn ones.
#[test]
#[ignore]
fn the_shelled_enclosure_is_studied() {
    let tol = Tol::default();
    let lip: String = ENCL.lines().skip_while(|l| !l.starts_with("sketch s3")).take_while(|l| !l.starts_with("fillet ")).map(|l| format!("{l}\n")).collect();
    let text = format!(
        "{}shell sh1 on=box t=2 open=[extrude cap_end 0 0]\n{lip}material m1 of=box lib=al-6061-t6\nstudy t1 of=box h=2.3\nsupport base study=t1 kind=fixed face=[extrude cap_start 0 0]\nload lid study=t1 face=[operand 1 [swept extrude ml0]] force=[0 50 0]\n",
        encl_until("sketch s2")
    );
    let r = replay(&read(&text).unwrap(), tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures.iter().map(|f| f.to_string()).collect::<Vec<_>>());
    let t0 = std::time::Instant::now();
    let mut words: Vec<String> = Vec::new();
    let mut w = |p: &Progress| {
        words.push(p.words.clone());
        true
    };
    let s = solve_study_watched(&r.studies[0], Limits::new(1_500_000, 6 << 30), tol, &mut w).unwrap();
    let first = words.iter().find(|x| x.starts_with("meshing: about ")).expect("the forecast is said");
    println!("{first}");
    println!("{} T10, {:.1} s; peak {:.3} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.3}", s.mesh.mesh().tets.len(), t0.elapsed().as_secs_f64(), s.peak.peak, s.peak.at.x, s.peak.at.y, s.peak.at.z, s.peak.patch_gap);
    for x in s.peak.sentences() {
        println!("  {x}");
    }
    println!("  factor of safety against al-6061-t6's yield 276 MPa: {:.2}", 276.0 / s.peak.peak);
}
