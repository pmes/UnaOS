//! VUGDOCBOOL (LEDGER SR1332, plan arc D1, decision RD-4): the body model of the design document. An extrude or revolve
//! may say `as=join|cut|common into=<body>`; a `boolean <id> op=union|difference|intersection a=<body> b=<body>`
//! combines two bodies; replay keeps a table of named bodies in which a combining feature or an edit replaces its target
//! body's solid (vug-view's rule, `vessels/vug-view/src/journal.rs:566` `live_solids`, transcribed), exposed as
//! `Replay::bodies`. Every volume below is checked against its closed form (cylinder V = pi r^2 h, box V = l w h; the
//! cylinder's lateral area 2 pi r h) and, where stated, against brep_core's `properties` on the direct core call. The
//! tolerances are the ones the code MEETS: measured on the first run (the number in each comment), then pinned.

use brep_core::{Frame, difference, extrude, properties, validate};
use doc_core::{BodyOut, Doc, Fault, Stmt, What, diff, read, replay, write};
use sketch_core::{Sketch, Tol, profiles, solve};
use std::f64::consts::PI;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// A sketch on the plane z = `z` holding the rectangle [x0, x1] x [y0, y1] (four points, four lines, no constraint: the
/// solve leaves them where they are); its outer-loop entity is `<sk>l1`.
fn rect(sk: &str, z: f64, x0: f64, y0: f64, x1: f64, y1: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n\
         point {sk}a sketch={sk} x={x0} y={y0}\n\
         point {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\n\
         point {sk}d sketch={sk} x={x0} y={y1}\n\
         line {sk}l1 sketch={sk} a={sk}a b={sk}b\n\
         line {sk}l2 sketch={sk} a={sk}b b={sk}c\n\
         line {sk}l3 sketch={sk} a={sk}c b={sk}d\n\
         line {sk}l4 sketch={sk} a={sk}d b={sk}a\n"
    )
}

/// A sketch on z = `z` holding one circle of radius `r` about (x, y); its entity is `<sk>o`.
fn disc(sk: &str, z: f64, x: f64, y: f64, r: f64) -> String {
    format!(
        "sketch {sk} o=[0 0 {z}] z=[0 0 1] x=[1 0 0]\n\
         point {sk}p sketch={sk} x={x} y={y}\n\
         circle {sk}o sketch={sk} centre={sk}p r={r}\n"
    )
}

/// `extrude <id>` of the sketch's outer entity along +z by `len`, with `tail` (`""` or ` as=.. into=..`).
fn ex(id: &str, sk: &str, outer: &str, len: f64, tail: &str) -> String {
    format!("extrude {id} sketch={sk} outer={outer} dir=[0 0 1] length={len}{tail}\n")
}

/// The 40 x 30 x 10 plate, body `plate`.
fn plate() -> String {
    format!("{}{}", rect("s1", 0.0, 0.0, 0.0, 40.0, 30.0), ex("plate", "s1", "s1l1", 10.0, ""))
}

/// The plate with a feature on the r = 5 circle about (20, 15) from z = `z` by `len`, combined by `tail`.
fn plate_with(z: f64, len: f64, tail: &str) -> String {
    format!("{HEAD}{}{}{}", plate(), disc("s2", z, 20.0, 15.0, 5.0), ex("hole", "s2", "s2o", len, tail))
}

fn through_hole() -> String {
    plate_with(-1.0, 12.0, " as=cut into=plate")
}
fn boss() -> String {
    plate_with(5.0, 15.0, " as=join into=plate")
}
fn common() -> String {
    plate_with(-1.0, 12.0, " as=common into=plate")
}

/// Read, check the canonical bytes (`write(read(t)) == t`, `read(write(d)) == d`), and return the Doc.
fn canonical(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    assert_eq!(write(&d), text, "write(read(text)) == text");
    assert_eq!(read(&write(&d)).expect("re-read"), d, "read(write(doc)) == doc");
    d
}

/// Replay with no failure; the bodies.
fn bodies(text: &str) -> Vec<BodyOut> {
    let d = canonical(text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.bodies
}

fn rel(a: f64, b: f64) -> f64 {
    (a - b).abs() / b.abs()
}

/// The one body's volume, asserted within `tol` relative of `want`; the measured error printed.
fn one_body_volume(text: &str, id: &str, at: &str, want: f64, tol: f64) -> BodyOut {
    let b = bodies(text);
    assert_eq!(b.len(), 1, "one body");
    assert_eq!((b[0].id.as_str(), b[0].at.as_str()), (id, at));
    validate(&b[0].brep, Tol::DEFAULT).expect("the body validates");
    let v = properties(&b[0].brep, Tol::DEFAULT).expect("mass").volume;
    println!("{id}@{at}: volume {v} want {want} rel {:e}", rel(v, want));
    assert!(rel(v, want) <= tol, "volume {v} vs {want} (rel {:e})", rel(v, want));
    b.into_iter().next().unwrap()
}

// The tolerance each closed-form volume meets, MEASURED on the first run (relative error of brep_core's divergence-
// theorem mass against the closed form): through hole 1.6e-16, boss 2.8e-16, common 1.7e-15, blind pocket 4.9e-16,
// cylinder cut across 1.4e-15; the hole's area within the same pin. Pinned at 1e-14 relative.
const PIN: f64 = 1e-14;

#[test]
fn a_plate_with_a_through_hole_replays_to_the_closed_form() {
    let want = 40.0 * 30.0 * 10.0 - PI * 25.0 * 10.0;
    let b = one_body_volume(&through_hole(), "plate", "hole", want, PIN);
    let m = properties(&b.brep, Tol::DEFAULT).unwrap();
    // Area: two faces of 1200 - 25 pi, the four sides 2 (40 + 30) 10 = 1400, the bore 2 pi 5 10 = 100 pi.
    let area = 2.0 * (1200.0 - 25.0 * PI) + 1400.0 + 100.0 * PI;
    assert!(rel(m.area, area) <= PIN, "area {} vs {area}", m.area);
    // The direct core call gives the same mass: the plate box and the pin, brep_core's own difference.
    let t = Tol::DEFAULT;
    let prof = |sk: &Sketch| profiles(sk, t).into_iter().next().expect("profile");
    let mut s1 = Sketch::new();
    let [a, b2, c, d] = [(0.0, 0.0), (40.0, 0.0), (40.0, 30.0), (0.0, 30.0)].map(|(x, y)| s1.add_point(x, y));
    for (p, q) in [(a, b2), (b2, c), (c, d), (d, a)] {
        s1.add_line(p, q).unwrap();
    }
    solve(&mut s1, t).unwrap();
    let mut s2 = Sketch::new();
    let pc = s2.add_point(20.0, 15.0);
    s2.add_circle(pc, 5.0).unwrap();
    solve(&mut s2, t).unwrap();
    let z = brep_core::Vec3::new(0.0, 0.0, 1.0);
    let f0 = Frame::new(brep_core::Vec3::new(0.0, 0.0, 0.0), z, brep_core::Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let f1 = Frame::new(brep_core::Vec3::new(0.0, 0.0, -1.0), z, brep_core::Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let direct = difference(&extrude(&prof(&s1), &f0, z, 10.0, t).unwrap(), &extrude(&prof(&s2), &f1, z, 12.0, t).unwrap(), t)
        .expect("direct difference");
    let dm = properties(&direct, t).unwrap();
    assert_eq!(dm.volume.to_bits(), m.volume.to_bits(), "replay gives the direct call's volume, bit for bit");
}

#[test]
fn a_boss_joined_to_the_plate_is_the_sum_less_the_overlap() {
    // The boss runs z 5..20: 15 long, 5 of it inside the plate. V = 12000 + pi 25 15 - pi 25 5.
    let want = 12000.0 + PI * 25.0 * 15.0 - PI * 25.0 * 5.0;
    one_body_volume(&boss(), "plate", "hole", want, PIN);
}

#[test]
fn a_common_with_a_through_cylinder_is_the_cylinder_in_the_plate() {
    one_body_volume(&common(), "plate", "hole", PI * 25.0 * 10.0, PIN);
}

/// The plate and a second body `pin` (the r = 5 circle from z = `z` by `len`), then `boolean b1 op=<op> a=plate b=pin`.
fn two_bodies(z: f64, len: f64, op: &str) -> String {
    format!(
        "{HEAD}{}{}{}boolean b1 op={op} a=plate b=pin\n",
        plate(),
        disc("s2", z, 20.0, 15.0, 5.0),
        ex("pin", "s2", "s2o", len, "")
    )
}

#[test]
fn the_boolean_statement_gives_the_same_bodies() {
    let vol = |text: &str| properties(&bodies(text)[0].brep, Tol::DEFAULT).unwrap().volume;
    for (text, feature) in [
        (two_bodies(-1.0, 12.0, "difference"), through_hole()),
        (two_bodies(5.0, 15.0, "union"), boss()),
        (two_bodies(-1.0, 12.0, "intersection"), common()),
    ] {
        let b = bodies(&text);
        assert_eq!(b.len(), 1, "the operands leave the table, b1 stands alone");
        assert_eq!((b[0].id.as_str(), b[0].at.as_str()), ("b1", "b1"));
        assert_eq!(vol(&text).to_bits(), vol(&feature).to_bits(), "the statement and the feature agree to the bit");
    }
}

#[test]
fn a_blind_pocket_is_the_plate_less_the_pocket() {
    // A 20 x 10 pocket 4 deep from the top: the cutter runs z 6..11. V = 12000 - 20 10 4.
    let text = format!("{HEAD}{}{}{}", plate(), rect("s2", 6.0, 10.0, 10.0, 30.0, 20.0), ex("pocket", "s2", "s2l1", 5.0, " as=cut into=plate"));
    one_body_volume(&text, "plate", "pocket", 12000.0 - 800.0, PIN);
}

/// A cylinder body `rod` (r = 5 about the origin, z 0..20) and a box cutter `top` over [x0, x1] x [-10, 10] from z = 10
/// by 15, cut from the rod.
fn rod_cut(x0: f64, x1: f64) -> String {
    format!(
        "{HEAD}{}{}{}{}",
        disc("s1", 0.0, 0.0, 0.0, 5.0),
        ex("rod", "s1", "s1o", 20.0, ""),
        rect("s2", 10.0, x0, -10.0, x1, 10.0),
        ex("top", "s2", "s2l1", 15.0, " as=cut into=rod")
    )
}

#[test]
fn a_cylinder_cut_across_by_a_plane_is_the_shorter_cylinder() {
    // The cutter's floor z = 10 meets the cylinder face in a full circle (a full-span iso line): V = pi 25 10.
    one_body_volume(&rod_cut(-10.0, 10.0), "rod", "top", PI * 25.0 * 10.0, PIN);
}

#[test]
fn a_partial_cut_across_a_cylinder_is_the_closed_form() {
    // The cutter covers only x in [0, 10]: its side x = 0 crosses the cylinder face part way. Refused `partial cut across
    // a curved face` until CUT-CURVED (SR1559); now half the rod above z 10 goes: V = pi 25 20 - pi 25 10 / 2.
    one_body_volume(&rod_cut(0.0, 10.0), "rod", "top", PI * 25.0 * 20.0 - PI * 25.0 * 10.0 / 2.0, PIN);
}

/// A failed cut HOLDS its body: a later cut into it waits as `Upstream`, and the held body is not drawn. The check SR1559's
/// rewrite of this test dropped with the partial cut's refusal, put back (SR1572) on a body still refused today: a hole
/// drilled ACROSS the r 5 rod and as wide as it. It was r 2 until CUT-CROSS (SR1562) built that. Old -> new (EQUAL-ROUNDS, SR1816): `NotClosedForm`; the cut is known
/// now, and what it leaves hangs together at two points.
#[test]
fn a_cut_brep_core_does_not_support_holds_the_body_for_later_cuts() {
    let across = "sketch s2 o=[-10 0 10] z=[1 0 0] x=[0 1 0]\npoint s2p sketch=s2 x=0 y=0\ncircle s2o sketch=s2 centre=s2p r=5\n\
                  extrude top sketch=s2 outer=s2o dir=[1 0 0] length=20 as=cut into=rod\n";
    let text = format!(
        "{HEAD}{}{}{across}{}{}",
        disc("s1", 0.0, 0.0, 0.0, 5.0),
        ex("rod", "s1", "s1o", 20.0, ""),
        rect("s3", 10.0, -10.0, -10.0, 10.0, 10.0),
        ex("again", "s3", "s3l1", 15.0, " as=cut into=rod")
    );
    let d = canonical(&text);
    let r = replay(&d, d.tol);
    let line = |id: &str| (d.stmts.iter().position(|s| s.id() == Some(id)).unwrap() + 2) as u32;
    assert_eq!(r.failures.len(), 2, "{:?}", r.failures);
    assert_eq!((r.failures[0].line, r.failures[0].id.as_str()), (line("top"), "top"));
    assert!(matches!(r.failures[0].fault, Fault::Brep(brep_core::Refusal::Contact { what: "solids meet at a vertex", .. })), "{:?}", r.failures[0].fault);
    assert_eq!(r.failures[1], doc_core::Failure { line: line("again"), id: "again".into(), fault: Fault::Upstream("top".into()) });
    assert!(r.bodies.is_empty(), "the held body is not drawn");
}

#[test]
fn the_three_fixtures_round_trip_and_replay_to_identical_bytes_and_bodies() {
    for text in [through_hole(), boss(), common(), two_bodies(-1.0, 12.0, "difference")] {
        let d = canonical(&text);
        let again = canonical(&write(&d));
        let (r1, r2) = (replay(&d, d.tol), replay(&again, again.tol));
        assert_eq!(r1.bodies.len(), r2.bodies.len());
        for (a, b) in r1.bodies.iter().zip(&r2.bodies) {
            assert_eq!((&a.id, &a.at), (&b.id, &b.at));
            assert_eq!(a.brep, b.brep, "the same Brep");
            let (va, vb) = (properties(&a.brep, d.tol).unwrap().volume, properties(&b.brep, d.tol).unwrap().volume);
            assert_eq!(va.to_bits(), vb.to_bits());
        }
    }
    // The canonical spelling and position: `as=` then `into=` after `length=`; a boolean's keys in op, a, b order.
    assert!(through_hole().contains("\nextrude hole sketch=s2 outer=s2o dir=[0 0 1] length=12 as=cut into=plate\n"));
    assert!(two_bodies(-1.0, 12.0, "difference").ends_with("\nboolean b1 op=difference a=plate b=pin\n"));
}

/// The single failure of a replay, as (line, id, fault).
fn only_failure(text: &str) -> (u32, String, Fault) {
    let d = canonical(text);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
    let f = r.failures[0].clone();
    (f.line, f.id, f.fault)
}

fn line_of(text: &str, prefix: &str) -> u32 {
    text.lines().position(|l| l.starts_with(prefix)).expect(prefix) as u32 + 1
}

#[test]
fn every_body_refusal_names_its_line() {
    // A cutter over the whole plate removes everything.
    let all = format!("{HEAD}{}{}{}", plate(), rect("s2", -1.0, -5.0, -5.0, 45.0, 35.0), ex("gone", "s2", "s2l1", 12.0, " as=cut into=plate"));
    assert_eq!(only_failure(&all), (line_of(&all, "extrude gone"), "gone".into(), Fault::EmptyBody));
    // A slot through the middle leaves two pieces.
    let slot = format!("{HEAD}{}{}{}", plate(), rect("s2", -1.0, 18.0, -5.0, 22.0, 35.0), ex("slot", "s2", "s2l1", 12.0, " as=cut into=plate"));
    assert_eq!(only_failure(&slot), (line_of(&slot, "extrude slot"), "slot".into(), Fault::MultipleSolids { solids: 2 }));
    // The union of two disjoint bodies is two solids.
    let apart = format!(
        "{HEAD}{}{}{}boolean u op=union a=plate b=far\n",
        plate(),
        rect("s2", 0.0, 100.0, 0.0, 110.0, 10.0),
        ex("far", "s2", "s2l1", 10.0, "")
    );
    assert_eq!(only_failure(&apart), (line_of(&apart, "boolean u"), "u".into(), Fault::MultipleSolids { solids: 2 }));
    // A cutter flush with both faces of the plate is NOT a refusal (VUGFLUSHFOLD SR1344): brep_core settles coincident
    // faces (SR1337), so it replays to the through hole, V = 12000 - 250 pi (MEASURED 1.6e-16) and A = 3800 + 50 pi
    // (the plate's 3800 less the two r 5 discs plus the bore 2 pi 5 10), 7 faces. (Until SR1344 this case asserted
    // `Fault::Flush` with its hint "extend it past the face"; both are retired.)
    let flush = plate_with(0.0, 10.0, " as=cut into=plate");
    let b = bodies(&flush);
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].id.as_str(), b[0].at.as_str(), b[0].brep.faces.len()), ("plate", "hole", 7));
    let m = properties(&b[0].brep, Tol::DEFAULT).expect("mass");
    assert!(((m.volume - (12000.0 - 250.0 * PI)) / (12000.0 - 250.0 * PI)).abs() <= PIN, "{}", m.volume);
    assert!(((m.area - (3800.0 + 50.0 * PI)) / (3800.0 + 50.0 * PI)).abs() <= PIN, "{}", m.area);
    // A cut into a body whose opener failed waits on the opener (an outer entity that closes no loop: NoProfile).
    let open = format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=10 y=0\nline s1l1 sketch=s1 a=s1a b=s1b\n{}{}{}",
        ex("plate", "s1", "s1l1", 10.0, ""),
        disc("s2", -1.0, 5.0, 0.0, 1.0),
        ex("hole", "s2", "s2o", 12.0, " as=cut into=plate")
    );
    let d = canonical(&open);
    let r = replay(&d, d.tol);
    assert_eq!(r.failures.len(), 2, "{:?}", r.failures);
    assert!(matches!(r.failures[0].fault, Fault::NoProfile { .. }));
    assert_eq!((r.failures[1].line, r.failures[1].fault.clone()), (line_of(&open, "extrude hole"), Fault::Upstream("plate".into())));
    assert!(r.bodies.is_empty());
}

fn refused(text: &str) -> (u32, u32, What) {
    let r = read(text).expect_err("refused");
    (r.line, r.col, r.what)
}

#[test]
fn every_read_refusal_of_the_body_keys_names_line_and_column() {
    let pre = format!("{HEAD}{}{}", plate(), disc("s2", -1.0, 20.0, 15.0, 5.0));
    let n = pre.lines().count() as u32 + 1;
    let x = "extrude hole sketch=s2 outer=s2o dir=[0 0 1] length=12";
    let col = |line: &str, key: &str| line.find(key).unwrap() as u32 + 1;
    let case = |tail: &str| {
        let line = format!("{x}{tail}");
        (format!("{pre}{line}\n"), line)
    };
    let (t, l) = case(" as=cut into=nobody");
    assert_eq!(refused(&t), (n, col(&l, "nobody"), What::UnknownRef("nobody".into())));
    // A body declared on a LATER line is not yet declared.
    let (t, l) = case(" as=cut into=later");
    let t = format!("{t}{}{}", rect("s9", 0.0, 0.0, 0.0, 1.0, 1.0), ex("later", "s9", "s9l1", 1.0, ""));
    assert_eq!(refused(&t), (n, col(&l, "later"), What::UnknownRef("later".into())));
    let (t, l) = case(" as=cut into=s1");
    assert_eq!(refused(&t), (n, col(&l, "s1"), What::WrongTarget("s1".into())));
    let (t, l) = case(" into=plate");
    assert_eq!(refused(&t), (n, col(&l, "into"), What::IntoOnNew));
    let (t, l) = case(" as=new into=plate");
    assert_eq!(refused(&t), (n, col(&l, "into"), What::IntoOnNew));
    let (t, _) = case(" as=cut");
    assert_eq!(refused(&t), (n, 1, What::MissingKey("into")));
    let (t, l) = case(" as=drill into=plate");
    assert_eq!(refused(&t), (n, col(&l, "drill"), What::BadValue { key: "as".into() }));
    // A combining feature is no body: a second cut names the body, never the first cut.
    let (t, _) = case(" as=cut into=plate");
    let second = "extrude h2 sketch=s2 outer=s2o dir=[0 0 1] length=12 as=cut into=hole";
    let t2 = format!("{t}{second}\n");
    assert_eq!(refused(&t2), (n + 1, col(second, "hole"), What::WrongTarget("hole".into())));
    // The boolean statement.
    let pin = format!("{pre}{}", ex("pin", "s2", "s2o", 12.0, ""));
    let m = pin.lines().count() as u32 + 1;
    let b = |line: &str| format!("{pin}{line}\n");
    let l = "boolean b1 op=xor a=plate b=pin";
    assert_eq!(refused(&b(l)), (m, col(l, "xor"), What::BadValue { key: "op".into() }));
    let l = "boolean b1 op=union a=plate b=plate";
    assert_eq!(refused(&b(l)), (m, col(l, "b=plate") + 2, What::SameBody("plate".into())));
    let l2 = "boolean b2 op=union a=pin b=plate";
    let t = format!("{pin}boolean b1 op=union a=plate b=pin\n{l2}\n");
    assert_eq!(refused(&t), (m + 1, col(l2, "pin"), What::Consumed { body: "pin".into(), by: "b1".into() }));
}

#[test]
fn diff_names_as_into_and_the_boolean_operands() {
    let plain = plate_with(-1.0, 12.0, "");
    let d = diff(&read(&plain).unwrap(), &read(&through_hole()).unwrap());
    assert_eq!(d.text(), "~ extrude hole as: (none) -> cut\n~ extrude hole into: (none) -> plate\n");
    let a = two_bodies(-1.0, 12.0, "union");
    let d = diff(&read(&a).unwrap(), &read(&two_bodies(-1.0, 12.0, "difference")).unwrap());
    assert_eq!(d.text(), "~ boolean b1 op: union -> difference\n");
    let b = a.replace("a=plate b=pin", "a=pin b=plate");
    let d = diff(&read(&a).unwrap(), &read(&b).unwrap());
    assert_eq!(d.text(), "~ boolean b1 a: plate -> pin\n~ boolean b1 b: pin -> plate\n");
    // A boolean moved before an extrude it does not read is a Moved (replay reads the order).
    let base = format!("{a}{}{}", rect("s9", 0.0, 100.0, 0.0, 110.0, 10.0), ex("x9", "s9", "s9l1", 1.0, ""));
    let lines: Vec<&str> = base.lines().collect();
    let (bi, xi) = (lines.iter().position(|l| l.starts_with("boolean")).unwrap(), lines.len() - 1);
    let mut moved: Vec<&str> = lines.clone();
    let bl = moved.remove(bi);
    moved.insert(xi, bl);
    let moved = moved.join("\n") + "\n";
    let d = diff(&read(&base).unwrap(), &read(&moved).unwrap());
    assert_eq!(d.text(), "> extrude x9 moved 4 -> 3\n");
}

/// Every complete `vug-doc version=1` string literal (raw or plain, Rust escapes and line continuations resolved) in a
/// test source; comments skipped.
fn doc_literals(src: &str) -> Vec<String> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if b[i] == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if b[i] == b'\'' && b.get(i + 1) == Some(&b'\\') && b.get(i + 3) == Some(&b'\'') {
            i += 4;
        } else if src[i..].starts_with("r#\"") {
            let st = i + 3;
            let end = src[st..].find("\"#").expect("raw string closes") + st;
            out.push(src[st..end].to_string());
            i = end + 2;
        } else if b[i] == b'"' {
            let mut s = String::new();
            i += 1;
            while b[i] != b'"' {
                if b[i] == b'\\' {
                    match b[i + 1] {
                        b'n' => s.push('\n'),
                        b't' => s.push('\t'),
                        b'r' => s.push('\r'),
                        b'0' => s.push('\0'),
                        b'\\' => s.push('\\'),
                        b'"' => s.push('"'),
                        b'\'' => s.push('\''),
                        b'u' => {
                            let close = src[i..].find('}').unwrap() + i;
                            s.push(char::from_u32(u32::from_str_radix(&src[i + 3..close], 16).unwrap()).unwrap());
                            i = close - 1;
                        }
                        b'\n' => {
                            i += 2;
                            while matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
                                i += 1;
                            }
                            continue;
                        }
                        c => panic!("escape {}", c as char),
                    }
                    i += 2;
                } else {
                    let c = src[i..].chars().next().unwrap();
                    s.push(c);
                    i += c.len_utf8();
                }
            }
            i += 1;
            out.push(s);
        } else {
            i += 1;
        }
    }
    out.into_iter().filter(|s| s.starts_with("vug-doc version=1")).collect()
}

/// VUG-DOC-BOOL-FACE-RULE-RETIRE (VUGFACECUT, LEDGER SR1343): SR1332 compared `Replay::bodies` to a transcription of the
/// face's old body rule (`face_rule`, the vug-view `live_solids` / `live_outs` that SR1340 deleted from every face). No
/// face holds that rule now, so the reference is the bodies themselves, STATED per fixture literal (file, the literal's
/// index among the file's readable `vug-doc` literals): each body's opener `id`, the statement standing in it `at`, and
/// its volume (a prism's closed form where the fixture is one, else the value measured at SR1343's first run, pinned to
/// 1e-12 relative). vugface_core tests/bodies.rs covers the through-hole plate and SR1334's PLATE only, so every fixture
/// here stays covered.
#[test]
fn every_existing_fixture_replays_the_bodies_stated_here() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/");
    let mut read_ok = 0;
    let mut with_solids = 0;
    let mut seen = 0;
    let mut bad: Vec<String> = Vec::new();
    for f in ["doc.rs", "diff.rs", "from_sketch.rs", "intent.rs", "intent_scan.rs"] {
        let src = std::fs::read_to_string(format!("{dir}{f}")).expect(f);
        let mut k = 0;
        for text in doc_literals(&src) {
            let Ok(d) = read(&text) else { continue };
            read_ok += 1;
            let r = replay(&d, d.tol);
            let got: Vec<(String, String, f64)> =
                r.bodies.iter().map(|b| (b.id.clone(), b.at.clone(), brep_core::volume(&b.brep).expect("volume"))).collect();
            println!("({f:?}, {k}, &{:?}),", got.iter().map(|(i, a, v)| (i.as_str(), a.as_str(), *v)).collect::<Vec<_>>());
            if !got.is_empty() {
                with_solids += 1;
                match STATED.iter().find(|(sf, sk, _)| *sf == f && *sk == k) {
                    None => bad.push(format!("{f} literal {k}: no stated bodies")),
                    Some((_, _, want)) => {
                        seen += 1;
                        let same = got.len() == want.len()
                            && got.iter().zip(want.iter()).all(|((id, at, v), (wid, wat, wv))| {
                                id == wid && at == wat && (v - wv).abs() <= 1e-12 * wv.abs()
                            });
                        if !same {
                            bad.push(format!("{f} literal {k}: {got:?} vs stated {want:?}"));
                        }
                    }
                }
            }
            k += 1;
        }
    }
    println!("fixtures read {read_ok}, with a solid {with_solids}");
    assert!(bad.is_empty(), "{bad:#?}");
    // MEASURED at the first run and pinned: every fixture literal that reads, and those holding a solid.
    assert_eq!((read_ok, with_solids, seen), (READ_OK, WITH_SOLIDS, STATED.len()));
}
// Measured at 99a98dab6 + SR1332: 15 fixture literals read (doc.rs, intent.rs, intent_scan.rs), 8 of them hold a solid.
const READ_OK: usize = 15;
const WITH_SOLIDS: usize = 8;
/// The stated bodies: (file, literal index, [(id, at, volume mm^3)]); the prisms (400, 100, 1000) are their closed forms
/// (l w h; replay meets them to 1e-15 relative), every other volume the value measured at SR1343's first run.
const STATED: &[(&str, usize, &[(&str, &str, f64)])] = &[
    ("doc.rs", 0, &[("e1", "e1", 400.0), ("e2", "e2", 395.8406743523127)]),
    ("doc.rs", 2, &[("e1", "e1", 100.0)]),
    ("doc.rs", 6, &[("e1", "e1", 1000.0)]),
    ("intent.rs", 1, &[("e1", "e1", 226345.49263857858)]),
    ("intent_scan.rs", 0, &[("e1", "e1", 94385.84509787639)]),
    ("intent_scan.rs", 1, &[("e1", "e1", 8619.60109472689)]),
    ("intent_scan.rs", 2, &[("e1", "e1", 78970.56291927179)]),
    ("intent_scan.rs", 3, &[("e1", "e1", 8613.961094726888)]),
];

#[test]
fn an_edit_on_a_feature_stands_in_its_body() {
    // The face rule, built here: a fillet on the cube's extrude replaces its slot; the body keeps its opener's id.
    let cube = format!("{HEAD}{}{}", rect("s1", 0.0, 0.0, 0.0, 10.0, 10.0), ex("x", "s1", "s1l1", 10.0, ""));
    let d = canonical(&cube);
    let r = replay(&d, d.tol);
    let b = &r.solids[0].brep;
    let near = |a: f64, x: f64| (a - x).abs() < 1e-9;
    let e = b.edges.iter().find(|e| e.v.iter().all(|&v| near(b.vertices[v as usize].p.y, 0.0) && near(b.vertices[v as usize].p.z, 10.0))).unwrap();
    let mut d2 = d.clone();
    d2.stmts.push(Stmt::Fillet { id: "f1".into(), on: "x".into(), edges: vec![e.name], r: 2.0 });
    let r2 = replay(&d2, d2.tol);
    assert!(r2.failures.is_empty(), "{:?}", r2.failures);
    assert_eq!(r2.bodies.len(), 1);
    assert_eq!((r2.bodies[0].id.as_str(), r2.bodies[0].at.as_str()), ("x", "f1"));
    assert_eq!(r2.bodies[0].brep, r2.solids.last().unwrap().brep);
}

#[test]
fn a_fillet_on_a_cut_body_resolves_by_its_source_to_the_closed_form() {
    // FLIPPED by VUGDOCNAMES (SR1339, D2 / RD-2): both operands of the cut mint generator names from their own profile's
    // loop 0 segment 0, so after the cut the plate's and the bore's edges share index words and a fillet naming one by
    // its index word still refuses AmbiguousEdge by name (now with its count); named by its SOURCE word (the faces it
    // lies between, each with its operand), the plate's corner edge resolves and fillets to the closed form
    // V = 12000 - 250 pi - (1 - pi/4) r^2 t (r = 1, t = 10); MEASURED rel error below, pinned 1e-14.
    let d = canonical(&through_hole());
    let r = replay(&d, d.tol);
    let body = &r.bodies[0].brep;
    let shared = body
        .edges
        .iter()
        .map(|e| e.name)
        .find(|n| body.edges_named(*n).count() > 1)
        .expect("a name two edges of the cut body carry");
    let mut d2 = d.clone();
    d2.stmts.push(Stmt::Fillet { id: "f1".into(), on: "hole".into(), edges: vec![shared], r: 1.0 });
    let r2 = replay(&d2, d2.tol);
    assert_eq!(r2.failures.len(), 1, "{:?}", r2.failures);
    // Measured: the first name two edges of the cut body carry is `extrude sweep 0 0`, carried by two edges.
    assert!(matches!(&r2.failures[0].fault, Fault::AmbiguousEdge { name, count: 2, .. } if name == "extrude sweep 0 0"), "{:?}", r2.failures[0].fault);
    // The plate's corner edge among them (two plane faces), named by its source word.
    let plane = |f: &brep_core::Face| matches!(f.surface, brep_core::Surface::Plane { .. });
    let e = body
        .edges_named(shared)
        .find(|&e| {
            let faces: Vec<&brep_core::Face> = body.coedges.iter().filter(|c| c.edge == e).map(|c| &body.faces[body.loops[c.loop_ as usize].face as usize]).collect();
            faces.len() == 2 && faces.iter().all(|f| plane(f))
        })
        .expect("the plate's corner edge carries the shared word");
    let word = doc_core::edge_word(&d, &body.edge_ref(e).expect("it mints")).expect("spelled");
    assert_eq!(word, "[edge [operand 0 [swept extrude s1l1]] [operand 0 [swept extrude s1l4]]]");
    let d3 = canonical(&format!("{}fillet f1 on=hole edges=[{word}] r=1\n", write(&d)));
    let r3 = replay(&d3, d3.tol);
    assert!(r3.failures.is_empty(), "{:?}", r3.failures);
    let want = 12000.0 - 250.0 * PI - (1.0 - PI / 4.0) * 10.0;
    let got = properties(&r3.bodies[0].brep, d3.tol).expect("mass").volume;
    let rel = ((got - want) / want).abs();
    println!("VUGDOCNAMES flip: corner fillet on the cut body rel {rel:e}");
    assert!(rel <= 1e-14, "rel {rel:e}");
}

#[test]
fn a_combined_statement_built_in_code_around_a_point_refuses_not_sweep() {
    let mut d = read(&plate_with(-1.0, 12.0, "")).unwrap();
    let p = Stmt::Point { id: "q".into(), sketch: "s2".into(), at: [0.0, 0.0] };
    d.stmts.push(Stmt::Combined { feature: Box::new(p), op: brep_core::Op::Difference, into: "plate".into() });
    let r = replay(&d, d.tol);
    let last = d.line(d.stmts.len() - 1);
    assert_eq!(r.failures, vec![doc_core::Failure { line: last, id: "q".into(), fault: Fault::NotSweep }]);
}
