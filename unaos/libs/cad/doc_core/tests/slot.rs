// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! SLOT (LEDGER SR1754): `hole ... slot=[L deg]`. Each against its closed form and against the same slot drawn the long way, a sketch of two
//! lines and two arcs cut into the body: volume, area, middle and inertia alike, so it lies where it should and points the right way.

use brep_core::{Tol, properties, validate};
use doc_core::{hole::hole_of, hole::hole_words, read, replay, write};
use std::f64::consts::PI;

const PLATE: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=100 y=0
point c sketch=s1 x=100 y=60
point d sketch=s1 x=0 y=60
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude body sketch=s1 outer=l1 dir=[0 0 1] length=10
";
const SHAFT: &str = "vug-doc version=1 lin=1e-6 ang=1e-9
sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
circle c sketch=s1 centre=a r=12
extrude body sketch=s1 outer=c dir=[0 0 1] length=60
";
const TOP: &str = "[extrude cap_end 0 0]";

/// The slot drawn: middle (x, y) of the sketch at `o`, facing `z` with `x` its x, w wide, l long, at `deg`; cut `depth` along `dir`.
fn drawn(id: &str, (o, z, sx): (&str, &str, &str), (x, y): (f64, f64), w: f64, l: f64, deg: f64, dir: &str, depth: f64) -> String {
    let (s, c) = deg.to_radians().sin_cos();
    let (h, r) = ((l - w) / 2.0, w / 2.0);
    let at = |u: f64, v: f64| (x + u * c - v * s, y + u * s + v * c);
    let mut t = format!("sketch {id} o={o} z={z} x={sx}\n");
    for (i, p) in [at(-h, -r), at(h, -r), at(h, r), at(-h, r), at(h, 0.0), at(-h, 0.0)].iter().enumerate() {
        t += &format!("point {id}{i} sketch={id} x={} y={}\n", p.0, p.1);
    }
    let a = deg.to_radians();
    t + &format!(
        "line {id}a sketch={id} a={id}0 b={id}1\narc {id}b sketch={id} centre={id}4 r={r} start={} end={}\nline {id}c sketch={id} a={id}2 b={id}3\narc {id}d sketch={id} centre={id}5 r={r} start={} end={}\nextrude {id}x sketch={id} outer={id}a dir={dir} length={depth} as=cut into=body\n",
        a - PI / 2.0,
        a + PI / 2.0,
        a + PI / 2.0,
        a + 1.5 * PI
    )
}

/// The figures of the one body: volume, area, middle, inertia.
fn figures(text: &str) -> Vec<f64> {
    let d = read(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{text}\n{}", r.failures[0]);
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    let m = properties(b, d.tol).unwrap();
    let mut v = vec![m.volume, m.area, m.centroid.x, m.centroid.y, m.centroid.z];
    v.extend(m.inertia.iter().flatten());
    v
}
fn alike(what: &str, a: &str, b: &str) -> f64 {
    let (x, y) = (figures(a), figures(b));
    let whole = [y[0], y[1], 100.0, 100.0, 100.0];
    let inertia = y[5..].iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for (i, (p, q)) in x.iter().zip(&y).enumerate() {
        let of = whole.get(i).copied().unwrap_or(inertia);
        assert!((p - q).abs() <= 1e-12 * of, "{what}, figure {i}: {p} and {q}");
    }
    x[0]
}
fn refused(text: &str) -> String {
    match read(text) {
        Err(e) => e.to_string(),
        Ok(d) => replay(&d, d.tol).failures.first().unwrap_or_else(|| panic!("built: {text}")).to_string(),
    }
}
/// A slot's outline: a box and two half rounds.
fn flat(w: f64, l: f64) -> f64 {
    (l - w) * w + PI * w * w / 4.0
}

#[test]
fn a_slot_is_the_one_drawn_the_long_way() {
    let up = ("[0 0 0]", "[0 0 1]", "[1 0 0]");
    for deg in [0.0, 35.0, 90.0, -20.0, 180.0] {
        let line = format!("hole s on=body face={TOP} at=[40 25] d=6.6 depth=thru slot=[20 {deg}]\n");
        let d = read(&format!("{PLATE}{line}")).unwrap();
        assert_eq!(write(&d), format!("{PLATE}{line}"), "written as read");
        let v = alike(&format!("{deg} degrees"), &format!("{PLATE}{line}"), &format!("{PLATE}{}", drawn("t", up, (40.0, 25.0), 6.6, 20.0, deg, "[0 0 1]", 10.0)));
        assert!(((v - (60000.0 - flat(6.6, 20.0) * 10.0)) / v).abs() < 1e-12);
        // From below it is read in the same x and y, and points the same way.
        alike("from below", &format!("{PLATE}{}", line.replace("cap_end", "cap_start")), &format!("{PLATE}{line}"));
    }
    // Part way down, with a counterbore, by a screw's size.
    let line = "hole s on=body face=[extrude cap_end 0 0] at=[40 25] std=M6 fit=medium depth=8 cbore=[11 4] slot=[24 30]\n";
    let v = alike("a counterbored slot", &format!("{PLATE}{line}"), &format!("{PLATE}{}{}", drawn("t", ("[0 0 10]", "[0 0 1]", "[1 0 0]"), (40.0, 25.0), 6.6, 24.0, 30.0, "[0 0 -1]", 8.0), drawn("u", ("[0 0 10]", "[0 0 1]", "[1 0 0]"), (40.0, 25.0), 11.0, 28.4, 30.0, "[0 0 -1]", 4.0)));
    assert!(((v - (60000.0 - flat(6.6, 24.0) * 4.0 - flat(11.0, 28.4) * 4.0)) / v).abs() < 1e-12);
    let d = read(&format!("{PLATE}{line}")).unwrap();
    let (.., h) = hole_of(d.stmts.last().unwrap()).unwrap();
    assert_eq!(hole_words(h), "6.6 mm (ISO 273 medium, M6; recalled, not checked against the standard) wide, a slot 24 mm long over all at 30 degrees, 8 mm deep, counterbore 11 mm wide, 4 mm deep");
}

/// On a shaft it is the keyway an end mill leaves, equal to the document that draws it.
#[test]
fn on_a_shaft_it_is_a_keyway() {
    for (deg, z, sx) in [(0.0, "[1 0 0]", "[0 0 1]"), (90.0, "[0 1 0]", "[0 0 1]")] {
        let line = format!("hole k on=body face=[swept extrude c] at=[30 {deg}] d=6 depth=3.5 slot=[22 0]\n");
        let o = if deg == 0.0 { "[8.5 0 0]" } else { "[0 8.5 0]" };
        let v = alike("a keyway", &format!("{SHAFT}{line}"), &format!("{SHAFT}{}", drawn("t", (o, z, sx), (30.0, 0.0), 6.0, 22.0, 0.0, z, 6.0)));
        assert!(v < 144.0 * PI * 60.0 - flat(6.0, 22.0) * 3.0 && v > 144.0 * PI * 60.0 - flat(6.0, 22.0) * 3.5);
    }
    // Right through the shaft.
    alike("through", &format!("{SHAFT}hole k on=body face=[swept extrude c] at=[30 0] d=6 depth=thru slot=[22 0]\n"), &format!("{SHAFT}{}", drawn("t", ("[-20 0 0]", "[1 0 0]", "[0 0 1]"), (30.0, 0.0), 6.0, 22.0, 0.0, "[1 0 0]", 40.0)));
}

/// It is repeated as any hole is, and each of its faces has a word.
#[test]
fn it_patterns_and_its_faces_have_words() {
    let slot = format!("hole s on=body face={TOP} at=[50 15] d=6 depth=4 slot=[16 90]\n");
    let one = flat(6.0, 16.0) * 4.0;
    let of = |tail: &str| 60000.0 - figures(&format!("{PLATE}{slot}{tail}"))[0];
    assert!((of("") - one).abs() < 1e-9);
    assert!((of("pattern p of=s kind=linear dir=[1 0 0] spacing=12 count=4\n") - 4.0 * one).abs() < 1e-8);
    assert!((of("pattern p of=s kind=circular axis_o=[50 30 0] axis_d=[0 0 1] angle=full count=4\n") - 4.0 * one).abs() < 1e-8);
    let text = format!("{PLATE}{slot}pattern p of=s kind=circular axis_o=[50 30 0] axis_d=[0 0 1] angle=full count=4\nmaterial m of=body lib=steel-s235\nstudy t of=body h=5\nsupport f study=t kind=fixed face=[swept extrude l4]\n");
    for w in ["side1", "end1", "side2", "end2", "bottom"] {
        for word in [format!("[operand 1 [swept extrude s.{w}]]"), format!("[operand 1 [instance 2 [swept extrude s.{w}]]]")] {
            let d = read(&format!("{text}load q study=t face={word} pressure=1\n")).unwrap();
            let r = replay(&d, d.tol);
            assert!(r.failures.is_empty(), "{word}: {}", r.failures[0]);
        }
    }
    // The end it points at: at 90 degrees the one of the larger y.
    let d = read(&format!("{PLATE}{slot}hole h on=body face=[operand 1 [swept extrude s.bottom]] at=[50 15] d=2 depth=thru\n")).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "a hole in the slot's floor: {}", r.failures[0]);
    let b = &r.bodies[0].brep;
    // (The second of the statement's eight ids is `end1`.)
    let end1 = brep_core::Source::Swept { op: brep_core::OpKind::Extrude, entity: sketch_core::EntityId(doc_core::hole::seg_id(d.stmts.len() - 2, doc_core::hole::Seg::Cbore)) };
    let end = b.faces.iter().find(|f| *brep_core::strip0(&f.src) == brep_core::Source::Operand { k: 1, of: Box::new(end1.clone()) }).expect("the end it points at");
    assert!((end.surface.frame().o.y - 20.0).abs() < 1e-9, "{:?}", end.surface);
}

#[test]
fn what_is_no_slot_is_said() {
    let h = |rest: &str| format!("{PLATE}hole s on=body face={TOP} at=[40 25] d=6.6 {rest}\n");
    assert!(refused(&h("depth=5 tip=118 slot=[20 0]")).contains("a drill's point is a round hole's; a slot's floor is flat: leave tip= out"));
    assert!(refused(&h("depth=thru csink=[12 90] slot=[20 0]")).contains("a countersink round a slot is not built; use a counterbore"));
    assert!(refused(&h("depth=thru slot=[6 0]")).contains("the slot is 6 mm long over all and 6.6 mm wide; it must be longer than it is wide"));
    let k = |rest: &str| refused(&format!("{SHAFT}hole k on=body face=[swept extrude c] at=[30 0] d=6 {rest}\n"));
    assert!(k("depth=3.5 slot=[22 90]").contains("the slot lies at 90 degrees; on a round face a slot lies along the shaft: write 0 there"));
    assert!(k("depth=0.2 slot=[22 0]").contains("the round face falls away"));
    // Off the plate's end: said as a hole's is.
    assert!(refused(&format!("{PLATE}hole s on=body face={TOP} at=[140 25] d=6 depth=thru slot=[20 0]\n")).contains("the hole does not cut the face"));
}
