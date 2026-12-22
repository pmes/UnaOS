// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFLUSHFOLD (LEDGER SR1344): the design document after SR1337 (brep_core's booleans take operands whose faces lie
//! on each other). `Fault::Flush` and its hint are retired: a flush cutter is a hole, and every boolean refusal reaches
//! the document as `Fault::Brep` by brep_core's OWN name, at the combining statement's line, through doc_core's one road
//! (`settle`, src/replay.rs). References (closed forms): a w x h x t plate V = w h t, A = 2 (w h + w t + h t); a through
//! bore of radius r V = pi r^2 t, its wall 2 pi r t, its two openings pi r^2 each; a cylinder V = pi r^2 h. The
//! tolerances are the ones the code MEETS, measured on the first run and pinned at doc_core's 1e-14.

use brep_core::{Refusal, properties, validate};
use doc_core::{Doc, Fault, read, replay, write};
use std::f64::consts::PI;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// MEASURED: the through hole 1.6e-16 (V) and within it (A); the skin case 0 (V); the spare box, the coaxial pair
/// below 1e-15. Pinned at 1e-14 relative (doc_core tests/bool.rs's PIN).
const PIN: f64 = 1e-14;

/// THE FIXTURE: the through hole the way a person writes it (the plan's document): the 40 x 30 x 10 plate, and the
/// hole's circle drawn ON the plate's top face (z = 10) and cut down exactly the plate's thickness. Copied byte for
/// byte into vugface_core tests/bodies.rs.
const THROUGH_FLUSH: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point s1a sketch=s1 x=0 y=0
point s1b sketch=s1 x=40 y=0
point s1c sketch=s1 x=40 y=30
point s1d sketch=s1 x=0 y=30
line s1l1 sketch=s1 a=s1a b=s1b
line s1l2 sketch=s1 a=s1b b=s1c
line s1l3 sketch=s1 a=s1c b=s1d
line s1l4 sketch=s1 a=s1d b=s1a
extrude plate sketch=s1 outer=s1l1 dir=[0 0 1] length=10
sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]
point s2p sketch=s2 x=20 y=15
circle s2o sketch=s2 centre=s2p r=5
extrude hole sketch=s2 outer=s2o dir=[0 0 -1] length=10 as=cut into=plate
";

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// A sketch on z = `z` holding the rectangle [x0, x1] x [y0, y1]; its outer entity is `<sk>l1`.
fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\npoint {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\nline {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\nline {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// A sketch at `o` (text, so 1.5e-6 is spelled as the writer spells it) holding one circle of radius `r` about (x, y).
fn disc(sk: &str, o: &str, x: f64, y: f64, r: f64) -> String {
    format!("sketch {sk} o=[{o}] z=[0 0 1] x=[1 0 0]\npoint {sk}p sketch={sk} x={x} y={y}\ncircle {sk}o sketch={sk} centre={sk}p r={r}\n")
}

fn ex(id: &str, sk: &str, outer: &str, len: &str, tail: &str) -> String {
    format!("extrude {id} sketch={sk} outer={outer} dir=[0 0 1] length={len}{tail}\n")
}

/// The 40 x 30 x 10 plate, body `plate`.
fn plate() -> String {
    format!("{}{}", rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0), ex("plate", "s1", "s1l1", "10", ""))
}

/// A body no statement under test touches: the box [100, 110] x [0, 10] x [0, 10], V = 1000 (condition 2 of the
/// MEASURE: a face shows the rest of the model beside a refusal).
fn spare() -> String {
    format!("{}{}", rect("s9", 0.0, 100.0, 0.0, 110.0, 10.0), ex("spare", "s9", "s9l1", "10", ""))
}

/// Read, assert the canonical bytes both ways, return the Doc.
fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    assert_eq!(write(&d), text, "write(read(text)) == text");
    assert_eq!(read(&write(&d)).expect("re-read"), d, "read(write(doc)) == doc");
    d
}

fn line_of(text: &str, prefix: &str) -> u32 {
    text.lines().position(|l| l.starts_with(prefix)).expect(prefix) as u32 + 1
}

// ---- (d): every refusal SR1337 added reaches the document by its own name, at its line ----

#[test]
fn every_refusal_sr1337_added_reaches_the_document_by_name_at_its_line() {
    let sliver = brep_core::boolean::SLIVER;
    let lying = "sketch s2 o=[5 15 12] z=[1 0 0] x=[0 1 0]\npoint s2p sketch=s2 x=0 y=0\ncircle s2o sketch=s2 centre=s2p r=2\n\
                 extrude rod sketch=s2 outer=s2o dir=[1 0 0] length=30 as=join into=plate\n";
    let coax = |x: &str| {
        format!(
            "sketch c1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint c1p sketch=c1 x=0 y=0\ncircle c1o sketch=c1 centre=c1p r=2\n\
             extrude e1 sketch=c1 outer=c1o dir=[0 0 1] length=10\n\
             sketch c2 o=[0 0 5] z=[0 0 1] x=[{x}]\npoint c2p sketch=c2 x=0 y=0\ncircle c2o sketch=c2 centre=c2p r=2\n\
             extrude e2 sketch=c2 outer=c2o dir=[0 0 1] length=10 as=join into=e1\n"
        )
    };
    let halves = |x: &str| {
        let half = |s: &str, o: &str, x: &str| format!("sketch {s} o=[{o}] z=[0 0 1] x=[{x}]\npoint {s}p sketch={s} x=0 y=0\npoint {s}a sketch={s} x=2 y=0\npoint {s}b sketch={s} x=-2 y=0\narc {s}o sketch={s} centre={s}p r=2 start=0 end=3.141592653589793\nline {s}l sketch={s} a={s}b b={s}a\n");
        format!(
            "{}extrude e1 sketch=c1 outer=c1o dir=[0 0 1] length=10\n{}extrude e2 sketch=c2 outer=c2o dir=[0 0 1] length=10 as=join into=e1\n",
            half("c1", "0 0 0", "1 0 0"),
            half("c2", "0 0 5", x)
        )
    };
    // (what, the document's statements before the spare body, the refusing statement's opening words, its id, the
    // bodies replay keeps (MEASURED), the refusal).
    let cases: [(&str, String, &str, &str, &[&str], fn(&Refusal) -> bool); 8] = [
        // SR1337's near band: the cutter shifted up 1.5 Tol (z 1.5e-6 .. 10 + 1.5e-6): its protruding end is a sliver
        // every point of which lies within Tol of the plate's top face.
        ("sliver, cutter up", format!("{}{}{}", plate(), disc("s2", "0 0 1.5e-6", 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", "10", " as=cut into=plate")), "extrude hole", "hole", &["spare"], |r| matches!(r, Refusal::Contact { what, .. } if *what == brep_core::boolean::SLIVER)),
        ("sliver, cutter down", format!("{}{}{}", plate(), disc("s2", "0 0 -1.5e-6", 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", "10", " as=cut into=plate")), "extrude hole", "hole", &["spare"], |r| matches!(r, Refusal::Contact { what, .. } if *what == brep_core::boolean::SLIVER)),
        ("sliver, boss foot", format!("{}{}{}", plate(), disc("s2", "0 0 -1.5e-6", 20.0, 15.0, 5.0), ex("boss", "s2", "s2o", "5", " as=join into=plate")), "extrude boss", "boss", &["spare"], |r| matches!(r, Refusal::Contact { what, .. } if *what == brep_core::boolean::SLIVER)),
        // A box meeting the plate only along its edge x = 40, y = 30: that edge would be used four times.
        ("edge-only join", format!("{}{}{}", plate(), rect("s2", 0.0, 40.0, 30.0, 50.0, 40.0), ex("side", "s2", "s2l1", "10", " as=join into=plate")), "extrude side", "side", &["spare"], |r| matches!(r, Refusal::CoEdgeCount { uses: 4, .. })),
        ("edge-only boolean", format!("{}{}{}boolean u op=union a=plate b=side\n", plate(), rect("s2", 0.0, 40.0, 30.0, 50.0, 40.0), ex("side", "s2", "s2l1", "10", "")), "boolean u", "u", &["spare"], |r| matches!(r, Refusal::CoEdgeCount { uses: 4, .. })),
        ("corner-only join", format!("{}{}{}", plate(), rect("s2", 10.0, 40.0, 30.0, 50.0, 40.0), ex("corner", "s2", "s2l1", "10", " as=join into=plate")), "extrude corner", "corner", &["spare"], |r| matches!(r, Refusal::Contact { what: "solids meet at a vertex", .. })),
        // Equal coaxial half cylinders overlapping, drawn in sketches whose x axes are turned 90 degrees (whole ones build since
        // SEAM-TURN, SR1652: the second control below).
        ("coaxial half cylinders, turned sketches", halves("0 1 0"), "extrude e2", "e2", &["spare"], |r| matches!(r, Refusal::Contact { what: "partial overlap of coincident cylinder faces", .. })),
        // A rod r 2 lying on the plate's top face (axis along x at z = 12): tangent along a line.
        ("rod lying on the plate", format!("{}{lying}", plate()), "extrude rod", "rod", &["spare"], |r| matches!(r, Refusal::Contact { what: "edge tangent to face", .. })),
    ];
    for (what, pre, at, id, keep, named) in cases {
        let text = format!("{HEAD}{pre}{}", spare());
        let d = canonical(&text);
        let r = replay(&d, d.tol);
        println!("{what}: {:?}", r.failures);
        assert_eq!(r.failures.len(), 1, "{what}: {:?}", r.failures);
        let f = &r.failures[0];
        assert_eq!((f.line, f.id.as_str()), (line_of(&text, at), id), "{what}");
        let Fault::Brep(refusal) = &f.fault else { panic!("{what}: {:?}", f.fault) };
        assert!(named(refusal), "{what}: {refusal:?}");
        // The document is untouched by a refused replay, and the bodies no failing statement holds still draw.
        assert_eq!(write(&d), text, "{what}: the text is byte-identical after the replay");
        let ids: Vec<&str> = r.bodies.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, keep, "{what}");
        let v = properties(&r.bodies[0].brep, d.tol).expect("mass").volume;
        assert!(rel(v, 1000.0) <= PIN, "{what}: the spare box {v}");
        // What the face prints (`line N: <fault:?> <id>`, vugface_core journal.rs) carries brep_core's text verbatim.
        if what.starts_with("sliver") {
            assert!(format!("{:?}", f.fault).contains(sliver), "{:?}", f.fault);
        }
    }
    // The controls: a whole coaxial pair drawn in sketches with ONE x axis (seams on one generator), or turned, joins: r 2 over
    // z 0..15, V = 60 pi.
    for x in ["1 0 0", "0 1 0"] {
        let d = canonical(&format!("{HEAD}{}", coax(x)));
        let r = replay(&d, d.tol);
        assert!(r.failures.is_empty(), "{:?}", r.failures);
        let v = properties(&r.bodies[0].brep, d.tol).expect("mass").volume;
        assert!(rel(v, 60.0 * PI) <= PIN, "{v}");
    }
}

// ---- (e): the through hole a person writes is a fixture ----

#[test]
fn the_through_hole_a_person_writes_reads_replays_and_round_trips() {
    let d = canonical(THROUGH_FLUSH);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.bodies.len(), 1);
    let b = &r.bodies[0];
    assert_eq!((b.id.as_str(), b.at.as_str(), b.brep.faces.len()), ("plate", "hole", 7));
    validate(&b.brep, d.tol).expect("validates");
    let m = properties(&b.brep, d.tol).expect("mass");
    let (v, a) = (12000.0 - 250.0 * PI, 3800.0 + 50.0 * PI);
    println!("through hole: V {} rel {:e}, A {} rel {:e}", m.volume, rel(m.volume, v), m.area, rel(m.area, a));
    assert!(rel(m.volume, v) <= PIN && rel(m.area, a) <= PIN, "{m:?}");
    // Replayed again from its own written text: the same Brep, the same volume bits.
    let again = canonical(&write(&d));
    let r2 = replay(&again, again.tol);
    assert_eq!(r2.bodies[0].brep, b.brep);
    assert_eq!(properties(&r2.bodies[0].brep, d.tol).unwrap().volume.to_bits(), m.volume.to_bits());
}

// ---- the near side of the band, pinned so it is changed only by a decision ----

#[test]
fn a_cutter_short_of_the_far_face_by_one_and_a_half_tol_leaves_a_real_skin() {
    // NOT a refusal, and correct today (MEASURED): a cutter drawn on the bottom face and 1.5 Tol shorter than the plate
    // leaves a skin 1.5e-6 thick over the hole. Its top and the plate's top are parallel planes 1.5 Tol apart (not ON),
    // so every fragment classifies In or Out; the result is a valid body of 8 faces at its closed form
    // V = 12000 - 25 pi (10 - 1.5e-6). Only a cutter that PROTRUDES 1 to 2 Tol past a face refuses SLIVER (the table
    // above). Turning this into a refusal is a decision for brep_core's sliver rule, not a fix.
    let text = format!("{HEAD}{}{}{}", plate(), disc("s2", "0 0 0", 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", "9.9999985", " as=cut into=plate"));
    let d = canonical(&text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = &r.bodies[0].brep;
    validate(b, d.tol).expect("validates");
    assert_eq!(b.faces.len(), 8);
    let v = properties(b, d.tol).expect("mass").volume;
    let want = 12000.0 - 25.0 * PI * (10.0 - 1.5e-6);
    println!("skin: V {v} want {want} rel {:e}", rel(v, want));
    assert!(rel(v, want) <= PIN, "{v}");
}
