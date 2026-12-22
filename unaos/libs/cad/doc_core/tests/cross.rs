// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-CROSS (LEDGER SR1562) in the document: a hole drilled into the outside of a shaft in one statement, and SR1520's own
//! two documents that were refused, the cross hole and the round-ended keyway. The shaft is SR1520's: r 12 x 30 then r 8 x 30
//! about x. The part of a hole of radius w from the crown down to a flat floor z deep is half a cross hole less the disc
//! under the floor: C(w) / 2 - pi w^2 (R - z), C(w) = 8 R / 3 [(R^2 + w^2) E - (R^2 - w^2) K].

use brep_core::{properties, validate};
use doc_core::{Doc, read, replay, write};
const XY: usize = 5;
use std::f64::consts::{FRAC_PI_2, PI};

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
const ON: &str = "[swept revolve l5]";
const V0: f64 = PI * (144.0 + 64.0) * 30.0;

fn cross(big: f64, w: f64) -> f64 {
    let k = w / big;
    let (mut a, mut b, mut p, mut s) = (1.0f64, (1.0 - k * k).sqrt(), 0.5, 0.5 * k * k);
    for _ in 0..8 {
        let c = (a - b) / 2.0;
        (a, b) = ((a + b) / 2.0, (a * b).sqrt());
        p *= 2.0;
        s += p * c * c;
    }
    let kk = FRAC_PI_2 / a;
    8.0 * big / 3.0 * ((big * big + w * w) * kk * (1.0 - s) - (big * big - w * w) * kk)
}

fn to_floor(big: f64, w: f64, z: f64) -> f64 {
    cross(big, w) / 2.0 - PI * w * w * (big - z)
}

fn doc(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r}\n{text}"));
    assert_eq!(write(&d), text, "canonical");
    d
}

fn removes(what: &str, tail: &str, want: f64) -> brep_core::Brep {
    let d = doc(&format!("{SHAFT}{tail}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{what}: {}", r.failures[0]);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).unwrap();
    let got = V0 - properties(b, d.tol).unwrap().volume;
    println!("{what}: removes {got} want {want}");
    assert!(((got - want) / V0).abs() <= 1e-12, "{what}: {got} vs {want}");
    b.clone()
}

#[test]
fn a_hole_in_a_shaft_in_one_statement() {
    let h = |rest: &str| format!("hole h1 on=sh face={ON} {rest}\n");
    let b = removes("through, d 4", &h("at=[15 90] d=4 depth=thru"), cross(12.0, 2.0));
    // Where it stands: 15 along the axis, a quarter turn from the sketch: the bore's axis is y or z, never x.
    let f = b.faces.iter().find(|f| matches!(f.surface, brep_core::Surface::Cylinder { r, .. } if r == 2.0)).unwrap();
    let fr = f.surface.frame();
    assert!((fr.o.x - 15.0).abs() < 1e-12 && fr.z.x.abs() < 1e-12, "{fr:?}");
    for at in ["[15 0]", "[15 180]", "[9.5 37]", "[15 -90]"] {
        removes(at, &h(&format!("at={at} d=4 depth=thru")), cross(12.0, 2.0));
    }
    removes("blind 5 from the crown", &h("at=[15 0] d=4 depth=5"), to_floor(12.0, 2.0, 5.0));
    let cb = PI * 9.0 * 8.0;
    removes("counterbored", &h("at=[15 0] d=6 depth=thru cbore=[12 4]"), to_floor(12.0, 6.0, 4.0) + cb + cross(12.0, 3.0) / 2.0);
    removes("ISO 273 M4", &h("at=[15 0] std=M4 fit=medium depth=thru"), cross(12.0, 2.25));
    // A drill's point (SR1603) into a shaft: the cone lies deep, clear of the shaft's surface (SR1601's proof).
    removes("blind, pointed", &h("at=[15 0] d=4 depth=5 tip=118"), to_floor(12.0, 2.0, 5.0) + PI * 8.0 / (3.0 * 59f64.to_radians().tan()));
    // Four round the shaft: a pattern of the statement.
    let four = "pattern p1 of=h1 kind=circular axis_o=[0 0 0] axis_d=[1 0 0] angle=1.5707963267948966 count=4\n";
    removes("four round it, blind", &format!("{}{four}", h("at=[15 0] d=4 depth=5")), 4.0 * to_floor(12.0, 2.0, 5.0));
    // On the thinner part, and beside a keyed face.
    removes("on the r 8 part", "hole h1 on=sh face=[swept revolve l3] at=[45 30] d=5 depth=thru\n", cross(8.0, 2.5));
}

/// Each word typed back as a load lands on exactly its face, after a second hole into the same face.
#[test]
fn the_words_land_on_their_faces() {
    let holes = format!("hole h1 on=sh face={ON} at=[15 0] d=4 depth=5\nhole h2 on=sh face={ON} at=[15 120] d=3 depth=5 cbore=[6 2]\n");
    removes("two holes in one face", &holes, to_floor(12.0, 2.0, 5.0) + to_floor(12.0, 3.0, 2.0) + PI * 2.25 * 3.0);
    for (w, r) in [("h1.bore", 2.0), ("h2.bore", 1.5), ("h2.cbore", 3.0), ("h1.bottom", 0.0), ("h2.cbore-floor", 0.0)].map(|(w, r)| (format!("[operand 1 [swept revolve {w}]]"), r)).into_iter().chain([(String::from(ON), 12.0)]) {
        let d = doc(&format!("{SHAFT}{holes}material m1 of=sh lib=steel-s235\nstudy t1 of=sh h=5\nload w1 study=t1 face={w} force=[0 0 -10]\n"));
        let rep = replay(&d, d.tol);
        assert!(rep.failures.is_empty(), "{w}: {}", rep.failures[0]);
        let s = &rep.studies[0];
        let fea_core::Load::Force { face, .. } = &s.loads[0].1 else { panic!() };
        let k = s.body.resolve_face(face).unwrap();
        match s.body.faces[k as usize].surface {
            brep_core::Surface::Cylinder { r: got, .. } => assert_eq!(got, r, "{w}"),
            brep_core::Surface::Plane { .. } => assert_eq!(r, 0.0, "{w}"),
            _ => panic!("{w}"),
        }
    }
}

/// MOUTH (LEDGER SR1633): the two mouths of a hole through a shaft lie between the same two faces. The one the hole was drilled from is
/// `[mouth 1 ..]`, the far one `[mouth 2 ..]`; each typed back is its own edge, after a later hole too, and when the other mouth is cut
/// away. A rounding typed on one reaches the sentence that says why not, where before the word named two edges.
#[test]
fn each_mouth_of_a_through_hole_has_its_word() {
    let mean = |b: &brep_core::Brep, e: u32| {
        let e = &b.edges[e as usize];
        (0..8).map(|i| e.curve.point(e.t0 + (e.t1 - e.t0) * i as f64 / 8.0)).fold(brep_core::Vec3::ZERO, |a, p| a + p * 0.125)
    };
    let mouths = |b: &brep_core::Brep| -> Vec<u32> { (0..b.edges.len() as u32).filter(|&e| matches!(b.edges[e as usize].curve, brep_core::Curve::CylCyl(_))).collect() };
    let of = |text: &str| {
        let d = doc(text);
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        (r.bodies[0].brep.clone(), d)
    };
    for at in ["15 20", "15 90", "15 200", "9.5 -37"] {
        let hole = |depth: &str| format!("{SHAFT}hole h1 on=sh face={ON} at=[{at}] d=4 depth={depth}\n");
        let (blind, bd) = of(&hole("5"));
        let near = mouths(&blind);
        assert_eq!(near.len(), 1);
        // One mouth: the plain word, as before.
        assert_eq!(doc_core::edge_word(&bd, &blind.edge_ref(near[0]).unwrap()).unwrap(), "[edge [operand 0 [swept revolve l5]] [operand 1 [swept revolve h1.bore]]]");
        let from = mean(&blind, near[0]);
        let (b, d) = of(&hole("thru"));
        let two = mouths(&b);
        assert_eq!(two.len(), 2);
        let mut words: Vec<(String, u32)> = two.iter().map(|&e| (doc_core::edge_word(&d, &b.edge_ref(e).unwrap()).unwrap(), e)).collect();
        words.sort();
        for (k, (w, e)) in words.iter().enumerate() {
            assert_eq!(*w, format!("[mouth {} [edge [operand 0 [swept revolve l5]] [operand 1 [swept revolve h1.bore]]]]", k + 1));
            let drilled_from = mean(&b, *e).dist(from) < 1.0;
            assert_eq!(drilled_from, k == 0, "at {at}: mouth 1 is where the drill went in");
            // Typed back, on the hole and after a later one.
            for later in ["", "hole h2 on=sh face=[swept revolve l3] at=[45 30] d=5 depth=thru\n"] {
                let on = if later.is_empty() { "h1" } else { "h2" };
                let t = format!("{}{later}fillet rt on={on} edges=[{w}] r=0.5\n", hole("thru"));
                let x = doc(&t);
                let r = replay(&x, x.tol);
                assert!(r.failures[0].to_string().contains(brep_core::fillet::FILLET_CUT), "{}", r.failures[0]);
            }
        }
    }
    // The far side milled away to a flat: the first mouth keeps its word and there is no second.
    let hole = format!("{SHAFT}hole h1 on=sh face={ON} at=[15 90] d=4 depth=thru\n");
    let (b, _) = of(&hole);
    let into = b.faces.iter().find_map(|f| matches!(f.surface, brep_core::Surface::Cylinder { r, .. } if r == 2.0).then(|| f.surface.frame().z)).unwrap();
    let edge = |k: u32| brep_core::Ref::from_word_with(&format!("[mouth {k} [edge [swept revolve l5] [operand 1 [swept revolve h1.bore]]]]"), &|w| {
        b.faces.iter().find_map(|f| match brep_core::strip0(&f.src) {
            brep_core::Source::Swept { entity, .. } if w == "l5" && matches!(f.surface, brep_core::Surface::Cylinder { r, .. } if r == 12.0) => Some(*entity),
            brep_core::Source::Operand { of, .. } if w == "h1.bore" => match &**of {
                brep_core::Source::Swept { entity, .. } => Some(*entity),
                _ => None,
            },
            _ => None,
        })
    }).unwrap();
    let first = mean(&b, b.resolve_edge(&edge(1)).unwrap());
    let q = [(-20.0, -20.0), (20.0, -20.0), (20.0, 20.0), (-20.0, 20.0)];
    let edges = (0..4).map(|i| sketch_core::Edge::Line { from: brep_core::Vec2::new(q[i].0, q[i].1), to: brep_core::Vec2::new(q[(i + 1) % 4].0, q[(i + 1) % 4].1), src: sketch_core::EntityId(900 + i as u32) }).collect();
    let p = sketch_core::Profile { outer: sketch_core::Loop { edges, area: 1600.0 }, holes: vec![] };
    let f = brep_core::Frame::new(brep_core::Vec3::X * 15.0 + into * 6.0, into, brep_core::Vec3::X).unwrap();
    let cut = brep_core::difference(&b, &brep_core::extrude(&p, &f, into, 20.0, brep_core::Tol::DEFAULT).unwrap(), brep_core::Tol::DEFAULT).unwrap();
    assert!(mean(&cut, cut.resolve_edge(&edge(1)).unwrap()).dist(first) < 1e-9);
    assert_eq!(cut.resolve_edge(&edge(2)), Err(brep_core::NameRefusal::NoSuch { kind: brep_core::RefKind::Edge }));
    // Drilled on the shaft's own seam, the near mouth is two arcs and neither has a word; the far one's plain word is its own by its ends.
    // Both as before.
    let (b, _) = of(&format!("{SHAFT}hole h1 on=sh face={ON} at=[15 0] d=4 depth=thru\n"));
    let split = mouths(&b);
    assert_eq!(split.len(), 3);
    let words = |ok: bool| split.iter().filter(|&&e| b.edge_ref(e).is_ok() == ok).count();
    assert_eq!((words(true), words(false)), (1, 2));
    for bad in ["[mouth 3 [edge [swept revolve l5] [operand 1 [swept revolve h1.bore]]]]", "[mouth 1 [swept revolve l5]]"] {
        assert!(read(&format!("{hole}fillet rt on=h1 edges=[{bad}] r=0.5\n")).is_err(), "{bad}");
    }
}

#[test]
fn what_a_round_face_refuses() {
    let says = |rest: &str| {
        let d = doc(&format!("{SHAFT}hole h1 on=sh face={ON} {rest}\n"));
        let r = replay(&d, d.tol);
        assert_eq!(r.failures.len(), 1, "{rest}");
        r.failures[0].to_string()
    };
    for (rest, want) in [
        ("at=[15 0] d=4 depth=thru csink=[8 90]", "is round, and a countersink in a round face is not built yet; use a counterbore, or a plain hole"),
        ("at=[15 0] d=6 depth=thru cbore=[12 1]", "the counterbore is 1 mm deep, and across its 12 mm the round face falls away 1.61 mm; make it deeper"),
        ("at=[15 0] d=16 depth=3", "the hole is 3 mm deep, and across its 16 mm the round face falls away 3.06 mm; make it deeper"),
        ("at=[15 0] d=6 depth=thru cbore=[30 5]", "the counterbore is 30 mm wide and the round face 24 mm; make it narrower"),
        ("at=[13 0] d=23.98 depth=thru", "a cross hole that leaves a wall thinner than a thousandth of the shaft's radius: make it narrower or move it toward the axis"),
        ("at=[15 0] d=24 depth=thru", "the hole meets another round face in a way that is not built: as wide as the shaft"),
    ] {
        let s = says(rest);
        println!("{s}");
        assert!(s.contains(want), "{rest}: {s}");
    }
}

/// SR1520's two refused documents, built; and a hole across the shaft, refused by the mesher until CROSS-MESH (SR1604), now
/// forecast.
#[test]
fn sr1520_s_refused_shafts_are_built_and_a_cross_hole_is_studied() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure");
    let read = |f: &str| read(&std::fs::read_to_string(root.join(f)).unwrap()).unwrap();
    let vol = |d: &Doc| {
        let r = replay(d, d.tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        V0 - properties(&r.bodies[0].brep, d.tol).unwrap().volume
    };
    assert!((vol(&read("shaft-crosshole.vug")) - cross(12.0, 2.0)).abs() <= 1e-12 * V0);
    // The keyway: 16 between the end centres, half width 2, floor at 9.5.
    let straight = 16.0 * (2.0 * 140f64.sqrt() + 144.0 * (2.0f64 / 12.0).asin() - 4.0 * 9.5);
    assert!((vol(&read("shaft-keyway-round.vug")) - straight - to_floor(12.0, 2.0, 2.5)).abs() <= 1e-12 * V0);
    let hole = format!("{SHAFT}hole h1 on=sh face={ON} at=[15 0] d=4 depth=thru\nmaterial m1 of=sh lib=steel-s235\nstudy t1 of=sh h=4 quarter=2\nsupport root study=t1 kind=fixed face=[swept revolve l6]\nload tip study=t1 face=[swept revolve l2] force=[1000 0 0]\n");
    let d = doc(&hole);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let fc = doc_core::forecast_study(&r.studies[0], d.tol).expect("the general road").expect("a forecast, not a refusal");
    println!("{}", doc_core::forecast_words(&fc));
}

/// KEYWAY-END-CORNERS (LEDGER SR1601) in the document: the cutter a body of its own, its edges rounded, then taken from the
/// shaft. The volumes are brep_core tests/cross.rs's; here the road, and that the mesher takes each.
#[test]
fn a_keyway_with_a_root_radius_in_the_document() {
    let sketch = "sketch s2 o=[0 0 13] z=[0 0 1] x=[1 0 0]
point ka sketch=s2 x=7 y=-2
point kb sketch=s2 x=23 y=-2
point kc sketch=s2 x=23 y=2
point kd sketch=s2 x=7 y=2
";
    let square = "line k1 sketch=s2 a=ka b=kb
line k2 sketch=s2 a=kb b=kc
line k3 sketch=s2 a=kc b=kd
line k4 sketch=s2 a=kd b=ka
";
    let round = "point kr sketch=s2 x=23 y=0
point kl sketch=s2 x=7 y=0
line k1 sketch=s2 a=ka b=kb
arc k2 sketch=s2 centre=kr r=2 start=-1.5707963267948966 end=1.5707963267948966
line k3 sketch=s2 a=kc b=kd
arc k4 sketch=s2 centre=kl r=2 start=1.5707963267948966 end=4.71238898038469
";
    let floor: String = (1..=4).map(|i| format!("[edge [extrude cap_end 0 0] [swept extrude k{i}]]")).collect::<Vec<_>>().join(" ");
    let up = "[edge [swept extrude k1] [swept extrude k2]] [edge [swept extrude k2] [swept extrude k3]] [edge [swept extrude k3] [swept extrude k4]] [edge [swept extrude k1] [swept extrude k4]]";
    let q = 0.5f64;
    let spandrel = q * q * (1.0 - PI / 4.0);
    let a = 2.0 * 140f64.sqrt() + 144.0 * (2.0f64 / 12.0).asin() - 38.0;
    // Pappus round the two ends at the spandrel's centroid; the straight sides once each.
    let centroid = q * (5.0 / 6.0 - PI / 4.0) / (1.0 - PI / 4.0);
    let round_want = 16.0 * a + to_floor(12.0, 2.0, 2.5) - spandrel * (32.0 + 2.0 * PI * (2.0 - centroid));
    // The square one: the prism, less the uprights' spandrels from the floor's roundness to the surface (Simpson), less the
    // floor's edges and corners.
    let n = 2000;
    let g = |i: usize| {
        let th = FRAC_PI_2 * i as f64 / n as f64;
        let y = 2.0 - q + q * th.sin();
        (q - q * th.cos()) * q * th.cos() * ((144.0 - y * y).sqrt() - 9.5 - q)
    };
    let upright = (0..=n).map(|i| g(i) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() * FRAC_PI_2 / (3 * n) as f64;
    let square_want = 16.0 * a - 4.0 * upright - spandrel * 2.0 * (15.0 + 3.0) - 4.0 * q * q * q * (1.0 - PI / 6.0);
    for (what, lines, edges, want) in [("round ends", round, floor.clone(), round_want), ("square, every edge", square, format!("{floor} {up}"), square_want)] {
        let text = format!(
            "{SHAFT}{sketch}{lines}extrude kw sketch=s2 outer=k1 dir=[0 0 -1] length=3.5
fillet kf on=kw edges=[{edges}] r={q}
boolean out op=difference a=sh b=kw
material m1 of=out lib=steel-s235
study t1 of=out h=4 quarter=2
support root study=t1 kind=fixed face=[operand 0 [swept revolve l6]]
load tip study=t1 face=[operand 0 [swept revolve l2]] force=[1000 0 0]
"
        );
        let d = read(&text).unwrap_or_else(|e| panic!("{what}: {e}\n{text}"));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{what}: {}", r.failures[0]);
        let b = r.bodies.iter().find(|b| b.id == "out").unwrap();
        let gone = V0 - properties(&b.brep, d.tol).unwrap().volume;
        println!("{what}: removes {gone} want {want}");
        assert!((gone - want).abs() <= 1e-12 * V0, "{what}: {gone} vs {want}");
        // CROSS-MESH (SR1604): both are taken by the mesher now (studied in release: `the_cross_parts_study`).
        let fc = doc_core::forecast_study(&r.studies[0], d.tol).expect("the general road").expect("a forecast");
        println!("{what}: {}", doc_core::forecast_words(&fc));
        if std::env::var_os("SOLVE").is_some() {
            solved(what, &text);
        }
    }
}

/// A plain bar of radius `big`, `l` long, a hole `d` wide through its middle, held at one end, 1 kN pulled at the other.
fn bar_text(l: f64, big: f64, d: f64, h: f64, quarter: u32) -> String {
    let bar = SHAFT
        .replace("point c sketch=s1 x=60 y=8\npoint d sketch=s1 x=30 y=8\npoint e sketch=s1 x=30 y=12\n", &format!("point c sketch=s1 x=60 y={big}\n"))
        .replace("line l3 sketch=s1 a=c b=d\nline l4 sketch=s1 a=d b=e\nline l5 sketch=s1 a=e b=f\n", "line l5 sketch=s1 a=c b=f\n")
        .replace("x=60", &format!("x={l}"))
        .replace("y=12", &format!("y={big}"));
    format!(
        "{bar}hole h1 on=sh face={ON} at=[{} 0] d={d} depth=thru\nmaterial m1 of=sh lib=steel-s235\nstudy t1 of=sh h={h} quarter={quarter}\nsupport root study=t1 kind=fixed face=[swept revolve l6]\nload tip study=t1 face=[swept revolve l2] force=[1000 0 0]\n",
        l / 2.0
    )
}

/// The study of `text`, its figures printed.
fn solved(what: &str, text: &str) -> doc_core::Solved {
    solved_within(what, text, doc_core::Limits::new(100_000, 1 << 31))
}

fn solved_within(what: &str, text: &str, limits: doc_core::Limits) -> doc_core::Solved {
    let d = read(text).unwrap_or_else(|e| panic!("{what}: {e}\n{text}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{what}: {}", r.failures[0]);
    let t0 = std::time::Instant::now();
    let s = doc_core::solve_study(&r.studies[0], limits, d.tol).unwrap_or_else(|e| panic!("{what}: {e}"));
    let m = s.mesh.mesh();
    println!("{what}: {} DOF, {:.1} s; {}; {}", 3 * m.nodes.len(), t0.elapsed().as_secs_f64(), doc_core::meshed_words(&s.mesh), s.mesh);
    println!("  highest stress {:.4} MPa at ({:.3}, {:.3}, {:.3}), patch gap {:.4}", s.peak.peak, s.peak.at.x, s.peak.at.y, s.peak.at.z, s.peak.patch_gap);
    s.peak.sentences().iter().for_each(|x| println!("  {x}"));
    s
}

/// CROSS-MESH (LEDGER SR1604), release: A CROSS-DRILLED SHAFT IN TENSION, D 20, d 4, 60 long, 1 kN. Held to what is exact, the mean
/// axial stress away from the hole against F / A, and to the agreement of two meshes on the concentration at the hole's wall;
/// NOT to a chart. RECALLED, from no document at hand: Peterson's chart for a round bar with a cross hole in tension reads about
/// 2.5 to 2.7 on the net section at d / D 0.2, and Heywood's fit for a flat plate, 2 + (1 - d / D)^3, is 2.51.
#[test]
#[ignore = "release: 153,000 and 259,000 degrees of freedom, one at a time, about 700 MB"]
fn a_cross_drilled_shaft_in_tension() {
    let (big, w) = (10.0f64, 2.0f64);
    let gross = 1000.0 / (PI * big * big);
    let net = 1000.0 / (PI * big * big - 2.0 * (w * (big * big - w * w).sqrt() + big * big * (w / big).asin()));
    let mut kt = Vec::new();
    for q in [4, 6] {
        let s = solved(&format!("d 4 across D 20, {q} a quarter turn"), &bar_text(60.0, big, 2.0 * w, 4.0, q));
        let m = s.mesh.mesh();
        let xx = |i: usize| s.result.nodal_stress[i][0];
        let far: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].x - 48.0).abs() < 1.5).collect();
        let mean = far.iter().map(|&i| xx(i)).sum::<f64>() / far.len() as f64;
        let top = (0..m.nodes.len()).max_by(|&a, &b| xx(a).total_cmp(&xx(b))).unwrap();
        let p = m.nodes[top];
        println!(
            "  axial: mean at x 48 {mean:.5} against F / A {gross:.5}; greatest {:.4} at ({:.3}, {:.3}, {:.3}): {:.3} on the gross section, {:.3} on the net",
            xx(top), p.x, p.y, p.z, xx(top) / gross, xx(top) / net
        );
        assert!((mean / gross - 1.0).abs() < 0.01, "{mean} against {gross}");
        assert!((((p.x - 30.0).powi(2) + p.y * p.y).sqrt() - w).abs() < 1e-6 && (p.x - 30.0).abs() < 0.5, "at the hole's side: {p:?}");
        assert!(m.folded().is_none() && s.peak.singular.is_none());
        kt.push((xx(top) / gross, s.peak.patch_gap));
    }
    println!("  the two meshes {:.4} and {:.4}: {:.2} % apart, the coarser one's patch gap {:.2} %", kt[0].0, kt[1].0, 100.0 * (kt[0].0 / kt[1].0 - 1.0).abs(), 100.0 * kt[0].1);
    assert!((kt[0].0 / kt[1].0 - 1.0).abs() < kt[0].1, "{kt:?}");
}

/// CROSS-KT (LEDGER SR1676): the hoop stress round the hole's wall in the slice |z - `z`| < `half`, over the gross section's, as
/// Kirsch writes it, a + b cos 2 phi with phi from the hole's side: least squares over the slice's nodes. (a + b, a, b, nodes).
fn round_the_hole(s: &doc_core::Solved, w: f64, gross: f64, z: f64, half: f64) -> (f64, f64, f64, usize) {
    let m = s.mesh.mesh();
    let (mut n, mut c, mut cc, mut y, mut cy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (p, x) in m.nodes.iter().zip(&s.result.nodal_stress) {
        let (dx, dy) = (p.x - 30.0, p.y);
        if (dx.hypot(dy) - w).abs() > 1e-6 || (p.z.abs() - z).abs() >= half {
            continue;
        }
        // The direction round the hole at this node, and the stress along it (xx, yy and the engineering-free xy of Voigt's order).
        let (tx, ty) = (-dy / w, dx / w);
        let k = (x[0] * tx * tx + x[1] * ty * ty + 2.0 * x[XY] * tx * ty) / gross;
        let c2 = (dy * dy - dx * dx) / (w * w);
        (n, c, cc, y, cy) = (n + 1.0, c + c2, cc + c2 * c2, y + k, cy + c2 * k);
    }
    let b = (n * cy - c * y) / (n * cc - c * c);
    let a = (y - b * c) / n;
    (a + b, a, b, n as usize)
}

/// CROSS-KT (LEDGER SR1676), release: the factor as the hole gets small, d / D 0.05, 0.1 and 0.2 on D 20, two meshes each. DERIVED, not
/// recalled: far inside a long hole the stress round it is Kirsch's, 1 + 2 cos 2 phi over the pull whatever Poisson's ratio is
/// (plane strain, no net force on the wall), so at mid depth the factor goes to 3 as the hole gets small beside the shaft.
///
/// MEASURED, 4 then 6 elements a quarter turn (evidence run/sr1676-kt.txt), over the gross section's stress:
///
/// | d / D | at mid depth | near the surface, the greatest | that on the net section |
/// |---|---|---|---|
/// | 0.2 | 3.230, 3.247 | 3.551, 3.556 | 2.653, 2.656 |
/// | 0.1 | 3.029, 3.044 | 3.276, 3.277 | 2.859, 2.860 |
/// | 0.05 | 2.979, 2.995 | 3.153, 3.170 | 2.952, 2.968 |
#[test]
#[ignore = "release: six meshes, one at a time, the largest 934,000 degrees of freedom, about six minutes in all"]
fn the_factor_of_a_small_cross_hole_goes_to_three() {
    let big = 10.0f64;
    let gross = 1000.0 / (PI * big * big);
    let mut mid = Vec::new();
    for (d, want) in [(4.0, [3.230, 3.247]), (2.0, [3.029, 3.044]), (1.0, [2.979, 2.995])] {
        for (q, want) in [4, 6].into_iter().zip(want) {
            let w = d / 2.0;
            let net = 1000.0 / (PI * big * big - 2.0 * (w * (big * big - w * w).sqrt() + big * big * (w / big).asin()));
            let what = format!("d / D {}, {q} a quarter turn", d / 20.0);
            let s = solved_within(&what, &bar_text(60.0, big, d, 4.0, q), doc_core::Limits::new(400_000, 4 << 30));
            let m = s.mesh.mesh();
            let top = (0..m.nodes.len()).max_by(|&a, &b| s.result.nodal_stress[a][0].total_cmp(&s.result.nodal_stress[b][0])).unwrap();
            let p = m.nodes[top];
            let k = s.result.nodal_stress[top][0] / gross;
            println!("  KT {what}: greatest {k:.4} gross, {:.4} net, at depth {:.3} of the radius from the axis ({:.3}, {:.3}, {:.3})", k * gross / net, p.z.abs() / big, p.x, p.y, p.z);
            for z in [0.0, 0.3, 0.5, 0.7, 0.8, 0.9, 0.95] {
                let (at, a, b, n) = round_the_hole(&s, w, gross, z * big, if z == 0.0 { 1.0 } else { 0.4 });
                println!("  KT {what}: at {z} of the radius from the axis {at:.4} = {a:.4} + {b:.4} ({n} nodes)");
                if z == 0.0 {
                    assert!((at - want).abs() < 2e-3, "{what}: {at} against the one measured {want}");
                    mid.push([at, a, b]);
                }
            }
            assert!(m.folded().is_none() && k > mid[mid.len() - 1][0], "{what}: the greatest is near the surface, not at mid depth");
        }
    }
    // Toward 3, and its two terms toward 1 and 2; the smallest hole within the difference its two meshes show, 0.016, and a little.
    for i in 0..2 {
        assert!(mid[i][0] > mid[i + 2][0] && mid[i + 2][0] > mid[i + 4][0]);
        assert!((mid[4 + i][0] - 3.0).abs() < 0.025 && (mid[4 + i][1] - 1.0).abs() < 0.005 && (mid[4 + i][2] - 2.0).abs() < 0.025, "{:?}", mid[4 + i]);
    }
}

/// Release: the parts CROSS-MESH opened, each studied through its document: SR1520's shaft with a cross hole, with a blind and a
/// counterbored one, and its round-ended keyway.
#[test]
#[ignore = "release: five studies of the SR1520 shaft"]
fn the_cross_parts_study() {
    // A hole nearly half the shaft wide says why it did not settle.
    let wide = doc(&bar_text(40.0, 10.0, 9.6, 4.0, 2));
    let r = replay(&wide, wide.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let said = match doc_core::solve_study(&r.studies[0], doc_core::Limits::new(100_000, 1 << 30), wide.tol) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("at h 4 it does not settle"),
    };
    println!("{said}");
    assert!(said.contains("did not mesh: NotConforming: ") && said.contains("; the hole is too wide for the shaft to study: where its wall breaks through") && said.contains("the two round faces meet at 61.31 degrees, and the mesher is sure of such an edge only from 66 degrees"), "{said}");
    let study = "material m1 of=sh lib=steel-s235\nstudy t1 of=sh h=4 quarter=2\nsupport root study=t1 kind=fixed face=[swept revolve l6]\nload tip study=t1 face=[swept revolve l2] force=[1000 0 0]\n";
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../docs/dev/evidence/wave36-seat/vugnext/sr1520-measure");
    let keyway = std::fs::read_to_string(root.join("shaft-keyway-round.vug")).unwrap();
    let hole = |rest: &str| format!("{SHAFT}hole h1 on=sh face={ON} at=[15 0] {rest}\n{study}");
    for (what, text) in [
        ("through, d 4", hole("d=4 depth=thru")),
        ("blind, d 4 x 8", hole("d=4 depth=8")),
        ("blind with a drill's point, d 4 x 8", hole("d=4 depth=8 tip=118")),
        ("counterbored", hole("d=3 depth=thru cbore=[6 4]")),
        ("round-ended keyway", format!("{keyway}{study}")),
    ] {
        let s = solved(what, &text);
        // Away from the shoulder and the cut, on the r 8 end, the mean axial stress is F / A.
        let m = s.mesh.mesh();
        let far: Vec<usize> = (0..m.nodes.len()).filter(|&i| (m.nodes[i].x - 48.0).abs() < 2.0).collect();
        let (mean, want) = (far.iter().map(|&i| s.result.nodal_stress[i][0]).sum::<f64>() / far.len() as f64, 1000.0 / (64.0 * PI));
        println!("  mean axial at x 48 {mean:.4} against {want:.4}");
        assert!((mean / want - 1.0).abs() < 0.01 && m.folded().is_none());
    }
}
