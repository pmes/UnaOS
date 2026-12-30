// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! MAKE-VERIFY (LEDGER SR1955): a document's program held against its stock, its setup and the finished part.

use doc_core::make::{MakeFault, check_make, forecast_make, limits, setup_of};
use doc_core::{Doc, Replay, What, read, replay, write};
use make_core::{Checked, Move, Refusal, Setup, review};

const TOP: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s x=0 y=0
point b sketch=s x=40 y=0
point c sketch=s x=40 y=20
point e sketch=s x=0 y=20
line l1 sketch=s a=a b=b
line l2 sketch=s a=b b=c
line l3 sketch=s a=c b=e
line l4 sketch=s a=e b=a
extrude p sketch=s outer=l1 dir=[0 0 1] length=10
hole h on=p face=[extrude cap_end 0 0] at=[20 10] d=6 depth=thru
machine mill name=\"mill\" kind=mill3 kinematics=cartesian units=mm envelope=[[-50 -50 -60] [100 100 50]] safe_z=20 power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-50 max=100 max_feed=5000 max_accel=500 rapid=8000
axis axis=y min=-50 max=100 max_feed=5000 max_accel=500 rapid=8000
axis axis=z min=-60 max=50 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=flat_end dc=6 lf=40 apmx=3 nof=2 sig=0
tool number=2 kind=drill dc=6 lf=50 apmx=10 nof=2 sig=2.0594885173533086
stock shape=box size=[60 40 10] origin=[-10 -10 0]
";
const F: &str = "feed=600 plunge=200 rpm=12000";

fn doc(rest: &str) -> Doc {
    read(&format!("{TOP}{rest}\n")).expect("reads")
}

fn go(rest: &str) -> (Doc, Replay, Result<Checked, MakeFault>) {
    let d = doc(rest);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let c = check_make(&d, &r, &limits(1 << 34));
    (d, r, c)
}

fn refused(rest: &str) -> String {
    let d = doc(rest);
    let r = replay(&d, d.tol);
    assert!(r.program.is_none());
    assert_eq!(r.failures.len(), 1);
    r.failures[0].fault.words()
}

/// The four programs that were given without a word at e5d41e098, and the clamp.
#[test]
fn what_spoilt_the_part_in_silence_is_refused() {
    // By arithmetic, at the operation's line, at every edit.
    let deep = refused(&format!("drill o on=h points=[[20 10]] top=10 depth=40 peck=5 tool=2 {F}"));
    assert_eq!(deep, "move 10 goes 5 mm below the stock, and nothing is said to be free there; say what lies under the stock with setup under=<mm> (a spoil board, the gap between parallels), or use thicker stock");
    let long = refused(&format!("setup under=60\ndrill o on=h points=[[20 10]] top=10 depth=55 peck=55 tool=2 {F}"));
    assert_eq!(long, "move 4 cuts 55 mm deep, and tool 2 is 50 mm long; use a longer tool, or cut less deep");
    let clamp = refused(&format!("fixture name=\"clamp\" keepout=[[[-10 -10 10] [0 30 18]]]\ndrill o on=h points=[[-5 5]] top=10 depth=5 peck=5 tool=2 {F}"));
    assert!(clamp.contains("runs into the fixture clamp"), "{clamp}");
    // By cutting the finished part.
    let (_, _, c) = go(&format!("pocket o on=p outline=[[1 1] [39 1] [39 19] [1 19]] islands=[] top=10 depth=8 stepover=3 chord=0.01 climb=yes tool=1 {F}"));
    let e = c.expect_err("a pocket across the whole plate");
    assert!(matches!(e.refusal, Refusal::Gouge { .. }) && e.id == "o" && e.line == 20, "{e:?}");
    let (_, _, c) = go(&format!("drill o on=h points=[[5 5]] top=10 depth=8 peck=3 tool=2 {F}"));
    let e = c.expect_err("a hole where the model has none");
    assert!(e.words().starts_with("o: move 4 cuts ") && e.words().contains("into the finished part"), "{}", e.words());
    // A drill's own hole, one figure too deep for the stock, then with the board under it said.
    let through = format!("drill o on=h points=[[20 10]] top=10 depth=12 peck=4 tool=2 {F}");
    assert!(refused(&through).contains("goes 2 mm below the stock"));
    let (d, r, c) = go(&format!("setup under=3\n{through}"));
    let c = c.expect("the hole");
    assert_eq!(setup_of(&d), Setup { under: 3.0, chuck: 0.0, ..Setup::default() });
    // pi 9 10 in the stock: the point is below it.
    assert!((c.removed() / (90.0 * core::f64::consts::PI) - 1.0).abs() < 0.02, "{}", c.removed());
    assert_eq!(c.program(), r.program.as_ref().unwrap());
    assert!(c.unchecked().iter().any(|w| w.contains("holder")) && c.unchecked().iter().any(|w| w.contains("no clamp")), "{:?}", c.unchecked());
    let f = forecast_make(&d, &r, &limits(1 << 34)).unwrap();
    let e = check_make(&d, &r, &limits(f.work - 1)).expect_err("past the caller's limit");
    assert_eq!(e.refusal, Refusal::CheckTooLarge { needs: f.work, max: f.work - 1 });
}

/// A document saved before CONTOUR-RAMP: its tool says nothing of its centre, its contour starts in solid stock. It ramps now, and says
/// so; the cure it names brings the old program back, move for move.
#[test]
fn a_kept_contour_that_ramps_now_says_so() {
    let ct = |x: f64| format!("contour ct on=p profile=[[{x} 0] [40 0] [40 20] [{x} 20]] top=10 depth=2 side=outside tool=1 {F}");
    let (d, r, c) = go(&ct(0.0));
    let feeds = |r: &Replay| r.program.as_ref().unwrap().moves.iter().filter(|m| matches!(m, Move::Linear { .. } | Move::Arc { .. })).count();
    assert_eq!(r.notes.len(), 1);
    assert_eq!((r.notes[0].0, r.notes[0].1.as_str()), (20, "ct"));
    assert_eq!(r.notes[0].2, "tool 1 goes down along the outline at a slope here, where it was once fed straight down: the start is in solid stock, and the tool is not said to cut at its centre; if it does, write cc=yes on the tool's line and it goes straight down again");
    c.expect("checked");
    // The cure.
    let text = write(&d).replace("nof=2 sig=0\n", "nof=2 sig=0 cc=yes\n");
    let k = read(&text).unwrap();
    let q = replay(&k, k.tol);
    assert!(q.notes.is_empty());
    assert_eq!(feeds(&q), 1 + 8, "straight down, then the ring's four sides and four corners");
    // Down to the top of the stock, the first side as the slope (2 mm at 1 in 20 is its 40), the rest of that lap with its rounds in
    // short steps, and then the ring as it always was.
    assert_eq!(feeds(&r), 1 + 1 + 3 + 4 * 5 + 8);
    let tail = |r: &Replay| r.program.as_ref().unwrap().moves.iter().rev().take(10).cloned().collect::<Vec<_>>();
    assert_eq!(tail(&r), tail(&q));
    // The digest of the old program: the cure's is it.
    println!("old {:#018x} new {:#018x}", q.program.as_ref().unwrap().digest(), r.program.as_ref().unwrap().digest());
    // One that starts in air says nothing and is what it was.
    let air = format!("{TOP}{}\n", ct(0.0)).replace("size=[60 40 10] origin=[-10 -10 0]", "size=[40 20 10] origin=[0 0 0]");
    let a = read(&air).unwrap();
    let ra = replay(&a, a.tol);
    assert!(ra.notes.is_empty() && ra.failures.is_empty());
    assert_eq!(ra.program, q.program);
}

#[test]
fn the_setup_line_reads_and_writes_back() {
    let d = doc("setup under=2.5");
    assert!(write(&d).ends_with("\nsetup under=2.5\n"));
    assert_eq!(read(&write(&d)).unwrap(), d);
    assert_eq!(setup_of(&doc("")), Setup::default());
    let no = |t: &str| read(&format!("{TOP}{t}\n")).expect_err("refused").what;
    assert_eq!(no("setup under=1\nsetup under=2"), What::SecondSetup);
    assert_eq!(no("setup under=-1"), What::BadValue { key: "under".into() });
    // A figure a param drives.
    let t = format!("{}param gap value=2\nsetup under=(gap + 1)\n", TOP);
    assert_eq!(setup_of(&read(&t).unwrap()), Setup { under: 3.0, chuck: 0.0, ..Setup::default() });
}

/// What replay's arithmetic adds to an edit: the check of a long program beside making it.
#[test]
#[ignore = "measures"]
fn measure_the_arithmetic_and_the_cutting() {
    let t = format!("setup under=3\npocket o on=p outline=[[1 1] [39 1] [39 19] [1 19]] islands=[] top=10 depth=8 stepover=0.2 chord=0.01 climb=yes tool=1 {F}");
    let d = doc(&t);
    let r = replay(&d, d.tol);
    let (p, m) = (r.program.clone().unwrap(), doc_core::machine_of(&d).unwrap());
    let clock = std::time::Instant::now();
    for _ in 0..100 {
        let mut v = Vec::new();
        make_core::setup_check(&p, &m, &setup_of(&d), d.tol, &mut v);
        assert!(v.is_empty());
    }
    println!("arithmetic: {} moves in {:.1} us", p.moves.len(), clock.elapsed().as_secs_f64() * 1e4);
    let clock = std::time::Instant::now();
    for _ in 0..10 {
        replay(&d, d.tol);
    }
    println!("the whole replay {:.1} us", clock.elapsed().as_secs_f64() * 1e5);
    assert!(review(&p, &m, d.tol).refusals.is_empty());
    for (cell, extra) in [(None, ""), (Some(0.4), ""), (Some(0.3), "")] {
        let l = make_core::Limits { cell, ..limits(1 << 40) };
        let f = forecast_make(&d, &r, &l).unwrap();
        let clock = std::time::Instant::now();
        let e = check_make(&d, &r, &l);
        let s = clock.elapsed().as_secs_f64();
        println!("cell {} nodes {} work {} {extra}: {s:.2} s, {:.1} ns each ({})", f.cell, f.nodes, f.work, s * 1e9 / f.work as f64, e.is_ok());
    }
}

/// Every kept part cut out of a block 8 mm wider all round, the outline of its box taken to the bottom: what the check costs, and the
/// largest of them.
#[test]
#[ignore = "measures"]
fn measure_the_kept_parts() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat");
    let mut rows = Vec::new();
    for dir in ["vugparts/parts", "vugedge/parts", "vugmodel/parts", "vugcone/parts"] {
        for f in std::fs::read_dir(root.join(dir)).unwrap().map(|e| e.unwrap().path()) {
            let text = std::fs::read_to_string(&f).unwrap();
            let r = replay(&read(&text).unwrap(), read(&text).unwrap().tol);
            let Some(b) = r.bodies.last() else { continue };
            if r.bodies.len() != 1 {
                continue;
            }
            let t = brep_core::tessellate(&b.brep, 0.01, brep_core::Tol::DEFAULT).unwrap().mesh;
            let bb = t.aabb();
            let (lo, hi) = bb.map(|b| (b.min, b.max)).unwrap();
            let (w, top) = (8.0, hi.z);
            let doc = format!(
                "{text}\nmachine mill name=\"mill\" kind=mill3 kinematics=cartesian units=mm envelope=[[-500 -500 -500] [500 500 500]] safe_z={} power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-500 max=500 max_feed=5000 max_accel=500 rapid=8000\naxis axis=y min=-500 max=500 max_feed=5000 max_accel=500 rapid=8000\naxis axis=z min=-500 max=500 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=flat_end dc=6 lf=300 apmx=3 nof=2 sig=0\nstock shape=box size=[{} {} {}] origin=[{} {} {}]
contour cut on={} profile=[[{} {}] [{} {}] [{} {}] [{} {}]] top={top} depth={} side=outside tool=1 feed=600 plunge=200 rpm=12000\n",
                top + 10.0, hi.x - lo.x + 2.0 * w, hi.y - lo.y + 2.0 * w, top - lo.z, lo.x - w, lo.y - w, lo.z, b.id,
                lo.x, lo.y, hi.x, lo.y, hi.x, hi.y, lo.x, hi.y, top - lo.z
            );
            let d = read(&doc).unwrap_or_else(|e| panic!("{f:?} {e:?}"));
            let r = replay(&d, d.tol);
            assert!(r.failures.is_empty(), "{f:?} {:?}", r.failures);
            let l = limits(1 << 40);
            let fc = forecast_make(&d, &r, &l).unwrap();
            let clock = std::time::Instant::now();
            let c = check_make(&d, &r, &l);
            rows.push((fc.nodes, clock.elapsed().as_secs_f64(), fc.work, t.triangles.len(), f.file_stem().unwrap().to_string_lossy().to_string(), c.map(|c| (c.removed(), c.left())).map_err(|e| e.words())));
        }
    }
    rows.sort_by_key(|r| r.0);
    for r in &rows {
        println!("KEPT {:<26} {:>9} nodes {:>6} triangles, work {:>11}, {:>6.2} s: {:?}", r.4, r.0, r.3, r.2, r.1, r.5);
    }
}

#[test]
#[ignore = "measures"]
fn measure_the_meshing() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/vugparts/parts");
    for f in ["10-hand-wheel", "14-bend-with-drain", "08-gear-blank"] {
        let d = read(&std::fs::read_to_string(root.join(format!("{f}.vug"))).unwrap()).unwrap();
        let clock = std::time::Instant::now();
        let r = replay(&d, d.tol);
        println!("MESH {f} replay {:.2} s", clock.elapsed().as_secs_f64());
        for c in [0.01, 0.02, 0.05] {
            let clock = std::time::Instant::now();
            let n = brep_core::tessellate(&r.bodies[0].brep, c, d.tol).unwrap().mesh.triangles.len();
            println!("MESH {f} chord {c}: {n} triangles {:.2} s", clock.elapsed().as_secs_f64());
        }
    }
}

/// Every kept part: what its mesh costs beside how many places its round faces have (what `doc_core::make::long` read before BREP-MESH-STOP, SR1991).
#[test]
#[ignore = "measures"]
fn measure_the_meshing_of_every_kept_part() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat");
    for dir in ["vugparts/parts", "vugedge/parts", "vugmodel/parts", "vugcone/parts", "vugmake/parts"] {
        for f in std::fs::read_dir(root.join(dir)).unwrap().map(|e| e.unwrap().path()).filter(|f| f.extension().is_some_and(|e| e == "vug")) {
            let Ok(d) = read(&std::fs::read_to_string(&f).unwrap()) else { continue };
            let r = replay(&d, d.tol);
            for b in &r.bodies {
                let clock = std::time::Instant::now();
                let n = brep_core::tessellate(&b.brep, doc_core::make::MAKE_CHORD, d.tol).map(|t| t.mesh.triangles.len()).unwrap_or(0);
                let s = clock.elapsed().as_secs_f64();
                let (mut grid, mut round, mut rim) = (0usize, 0usize, 0usize);
                for fc in &b.brep.faces {
                    let n = |r: f64, span: f64| (span / (2.0 * (1.0 - (0.5 * doc_core::make::MAKE_CHORD / r).min(1.0)).acos())).ceil().max(1.0) as usize;
                    let Some(uv) = fc.uv else { continue };
                    let (u, v) = (uv.u1 - uv.u0, uv.v1 - uv.v0);
                    match fc.surface {
                        brep_core::Surface::Torus { major, minor, .. } => grid += n(major + minor, u) * n(minor, v),
                        brep_core::Surface::Sphere { r, .. } => grid += n(r, u) * n(r, v),
                        brep_core::Surface::Cylinder { r, .. } => round += n(r, u),
                        _ => rim += 1,
                    }
                }
                println!("MESH {:<30} {s:>7.2} s {n:>7} triangles {:>4} faces grid {grid} round {round} cone {rim}", f.file_stem().unwrap().to_string_lossy(), b.brep.faces.len());
            }
        }
    }
}

/// Told before it is begun: the two kept parts whose meshing takes half a minute, and none of those that take none; and a cut that is
/// long by its moves.
#[test]
fn a_long_check_is_known_before_it_is_begun() {
    use doc_core::make::{Long, long};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/vugparts/parts");
    let on = |f: &str| {
        let text = std::fs::read_to_string(root.join(f)).unwrap();
        let body = replay(&read(&text).unwrap(), read(&text).unwrap().tol).bodies.last().unwrap().id.clone();
        let d = read(&format!(
            "{text}\nmachine mill name=\"mill\" kind=mill3 kinematics=cartesian units=mm envelope=[[-500 -500 -500] [500 500 500]] safe_z=400 power=spindle power_max=24000 ask_above=20000 loaded=1
axis axis=x min=-500 max=500 max_feed=5000 max_accel=500 rapid=8000\naxis axis=y min=-500 max=500 max_feed=5000 max_accel=500 rapid=8000\naxis axis=z min=-500 max=500 max_feed=2000 max_accel=300 rapid=4000
tool number=1 kind=drill dc=6 lf=300 apmx=3 nof=2 sig=2\nstock shape=box size=[600 600 600] origin=[-300 -300 -300]\ndrill cut on={body} points=[[0 0]] top=300 depth=1 peck=1 tool=1 feed=600 plunge=200 rpm=12000\n"
        )).unwrap();
        let r = replay(&d, d.tol);
        assert!(r.program.is_some(), "{f} {:?}", r.failures);
        // Old -> new (BREP-MESH-STOP, SR1991): yes or no by a count of places -> the work in looks; at 75 ns each two seconds are 27 million.
        long(&d, &r, &limits(1 << 40)).meshing > 27_000_000
    };
    assert!(on("10-hand-wheel.vug") && on("14-bend-with-drain.vug"));
    for f in ["03-pipe-elbow.vug", "02-v-pulley.vug", "08-gear-blank.vug", "11-link.vug"] {
        assert!(!on(f), "{f}");
    }
    let pocket = |step: f64| {
        let d = doc(&format!("setup under=3\npocket o on=p outline=[[1 1] [39 1] [39 19] [1 19]] islands=[] top=10 depth=8 stepover={step} chord=0.01 climb=yes tool=1 {F}"));
        let r = replay(&d, d.tol);
        long(&d, &r, &limits(1 << 40))
    };
    let (short, fine) = (pocket(3.0), pocket(0.005));
    assert!(short.meshing < 1_000_000 && short == Long { cutting: false, ..short }, "{short:?}");
    assert_eq!(fine, Long { cutting: true, ..short });
}

/// The document names itself to the check: any difference in what it says is another document, whether or not a move changes.
#[test]
fn a_check_names_the_very_document_it_was_made_for() {
    use doc_core::make::source;
    let cut = format!("setup under=3\ndrill o on=h points=[[20 10]] top=10 depth=12 peck=4 tool=2 {F}");
    let (d, _, c) = go(&cut);
    let c = c.expect("checked");
    assert_eq!(c.of(), Some(source(&d)));
    let text = write(&d);
    assert_eq!(source(&read(&text).unwrap()), source(&d), "read again, it is the same document");
    let other = |t: String| source(&read(&t).expect("reads"));
    for (what, t) in [
        ("the part, not the program", text.replace("y=20", "y=21")),
        ("a body that is not cut", format!("{text}param spare value=1\n")),
        ("the clamping", text.replace("setup under=3", "setup under=4")),
        ("a tool that is not used", text.replace("number=1 kind=flat_end dc=6", "number=1 kind=flat_end dc=6.5")),
        ("whether a tool cuts at its centre", text.replace("sig=0\n", "sig=0 cc=yes\n")),
        ("a line of its own that is only a comment", text.replace("machine mill", "# moved\nmachine mill")),
    ] {
        assert_ne!(t, text, "{what}");
        assert_ne!(other(t), source(&d), "{what}");
    }
    // A comment at a line's end is dropped by the reader and changes nothing that is made: it alone does not make a check stale.
    let end = text.replace("setup under=3", "setup under=3 # on two strips");
    assert_ne!(end, text);
    assert_eq!(other(end), source(&d));
    // A machine out of a library: the text says only its name.
    struct Shelf(&'static str);
    impl doc_core::Lib for Shelf {
        fn resolve(&self, _: &str) -> Option<String> {
            Some(format!("vug-doc version=1 lin=1e-6 ang=1e-9\nmachine m name=\"m\" kind=mill3 kinematics=cartesian units=mm envelope=[[-50 -50 -60] [100 100 50]] safe_z=20 power=spindle power_max=24000 ask_above=20000\ntool number=1 kind=flat_end dc=6 lf=40 apmx=3 nof=2 sig=0{}\n", self.0))
        }
    }
    let part = "vug-doc version=1 lin=1e-6 ang=1e-9\nmachine mill lib=shop\n";
    let by = |s| doc_core::read_with(part, &Shelf(s)).expect("reads");
    assert_eq!(write(&by("")), write(&by(" ramp=3")));
    assert_ne!(source(&by("")), source(&by(" ramp=3")));
}

/// MAKE-HOLDER (SR1963): the two lines as they are written, and what they refuse, in sentences.
#[test]
fn the_holder_and_the_nose_are_two_lines_of_the_document() {
    let hold = "holder tool=1 stack=[[20 20 10] [20 46 15]]\nnose stack=[[70 70 40]]\n";
    let side = format!("setup under=3\nparam x value=1\ncontour ct on=p profile=[[0 0] [40 0] [40 20] [0 20]] top=10 depth=10 side=outside tool=1 {F}");
    let (d, _, c) = go(&format!("{hold}{side}"));
    let c = c.expect("checked");
    assert!(write(&d).contains(hold), "{}", write(&d));
    assert_eq!(read(&write(&d)).unwrap(), d);
    assert!(c.unchecked().iter().any(|w| w.ends_with("nothing above the nose is checked")) && !c.unchecked().iter().any(|w| w.contains("are not checked: only the tool itself")), "{:?}", c.unchecked());
    // The same with a tool no longer than the cut is deep: its holder comes down onto the stock.
    let short = |hold: &str| format!("{hold}{side}");
    let text = |hold: &str, lf: f64| format!("{TOP}{}\n", short(hold)).replace("dc=6 lf=40", &format!("dc=6 lf={lf}"));
    let said = |t: String| {
        let d = read(&t).expect("reads");
        let r = replay(&d, d.tol);
        match r.failures.first() {
            Some(f) => f.fault.words(),
            None => check_make(&d, &r, &limits(1 << 34)).expect_err("refused").words(),
        }
    };
    let w = said(text(hold, 10.0));
    assert!(w.starts_with("ct: move ") && w.contains(" brings the holder of tool 1 to metal that is still there, near ") && w.ends_with(", or too near it to be sure (about 1.3 mm between them is needed); use a longer tool, a slimmer holder, or cut less deep"), "{w}");
    let clamp = format!("fixture name=\"clamp\" keepout=[[[-20 -10 0] [-14 30 60]]]\n{hold}");
    let w = said(text(&clamp, 40.0));
    assert!(w.starts_with("move ") && w.contains(" runs the spindle's nose, over tool 1, into the fixture clamp; move the fixture, use a longer tool, or a longer holder") || w.contains(" runs the holder of tool 1 into the fixture clamp; move the fixture, use a longer tool, or a slimmer holder"), "{w}");
    assert_eq!(said(text("holder tool=1 stack=[[20 0 10]]\n", 40.0)), "each section of a holder or a nose is [bottom width, top width, height], all above 0 mm, and a holder has one at least; change it");
    assert_eq!(said(text("holder tool=1 stack=[[20 20 10]]\nholder tool=1 stack=[[20 20 10]]\n", 40.0)), "a tool has two holder lines; keep one");
    // MAKE-REACH (SR1969): where the tool stops cutting, on the holder's line.
    let reach = "holder tool=1 shank=[8 6] stack=[[20 20 10]]\n";
    let d = read(&format!("{TOP}{reach}")).unwrap();
    assert_eq!(setup_of(&d).holders[0].shank, Some(make_core::Shank { flutes: 8.0, d: 6.0 }));
    assert!(write(&d).ends_with(reach));
    let w = said(text(reach, 40.0));
    assert!(w.contains(" brings the shank of tool 1, above its cutting edges, to ") && w.contains("one with longer flutes or a slimmer shank"), "{w}");
    assert!(said(text("holder tool=1 shank=[50 6] stack=[[20 20 10]]\n", 40.0)).starts_with("shank= is [how far up the tool cuts"));
    // A figure a param drives, and the lines before there is a machine.
    let p = read(&format!("{TOP}param w value=20\nholder tool=1 stack=[[(w) (w + 6) 10]]\n")).unwrap();
    assert_eq!(setup_of(&p).holders[0].stack, vec![make_core::Section { d0: 20.0, d1: 26.0, h: 10.0 }]);
    assert_eq!(read("vug-doc version=1 lin=1e-6 ang=1e-9\nnose stack=[[1 1 1]]\n").expect_err("no machine").what, What::Orphan);
    assert!(read(&format!("{TOP}holder tool=1 stack=[[20 10]]\n")).is_err());
}
