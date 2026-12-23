//! VUGPATTERN (LEDGER SR1351, plan arc D3's pattern / mirror half, VUG-DOC-PARAM-INT): the `pattern` and `mirror`
//! statements and an expression in an integer slot. Every volume is a closed form named beside it: a plate l w h less n
//! cylinders pi r^2 h; a fillet of radius rho on a hole's convex rim (hole radius R) removes, by Pappus' centroid theorem,
//! the corner square less its quarter disc, area (1 - pi/4) rho^2, swept about the axis at the radius of that region's
//! centroid R + rho (10 - 3 pi) / (3 (4 - pi)) (the spandrel's centroid, e.g. Meriam & Kraige, Engineering Mechanics:
//! Statics, Appendix D). The relative error each meets was MEASURED on the first run (printed) and is pinned in PIN.

use doc_core::{
    Doc, Fault, Overridden, PatternKind, Stmt, What, diff, edge_word, read, replay, replay_with, write,
};
use std::f64::consts::PI;

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";
/// MEASURED on the first run: every volume below within 1.8e-15 relative of its closed form; pinned at 1e-14.
const PIN: f64 = 1e-14;

fn rel(a: f64, b: f64) -> f64 {
    ((a - b) / b).abs()
}

/// A 100 x 100 x 10 plate `plate` and a cut `h1`: an r 3 hole at (65, 50) through z -1 .. 11 into it (the bolt circle's
/// instance 0: radius 15 about (50, 50), a 30 mm bolt circle).
fn plate_and_hole() -> String {
    "sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=100 y=0
point c sketch=s1 x=100 y=100
point d sketch=s1 x=0 y=100
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=a
extrude plate sketch=s1 outer=l1 dir=[0 0 1] length=10
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point hp sketch=s2 x=65 y=50
circle hc sketch=s2 centre=hp r=3
extrude h1 sketch=s2 outer=hc dir=[0 0 1] length=12 as=cut into=plate
"
    .to_string()
}

fn bolt_circle(count: &str, tail: &str) -> String {
    format!(
        "{HEAD}param n value={count}\n{}pattern p1 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=full count=(n)\n{tail}",
        plate_and_hole()
    )
}

fn doc(text: &str) -> Doc {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    assert_eq!(write(&d), text, "the text is the writer's canonical form");
    assert_eq!(read(&write(&d)).unwrap(), d, "read(write(d)) == d");
    assert_eq!(write(&d), write(&d.clone()), "byte-deterministic");
    d
}

fn body_volume(r: &doc_core::Replay, id: &str) -> f64 {
    let b = r.bodies.iter().find(|b| b.id == id).unwrap_or_else(|| panic!("no body {id}: {:?}", r.failures));
    brep_core::properties(&b.brep, brep_core::Tol::DEFAULT).unwrap().volume
}

fn holes(n: f64) -> f64 {
    100000.0 - n * PI * 9.0 * 10.0
}

fn check(what: &str, v: f64, want: f64) {
    println!("{what}: V {v} want {want} rel {:e}", rel(v, want));
    assert!(rel(v, want) <= PIN, "{what}: {v} vs {want}");
}

// ---- the bolt circle; the count by override ----

#[test]
fn six_holes_on_a_bolt_circle_and_eight_by_override_with_the_text_untouched() {
    let text = bolt_circle("6", "");
    let d = doc(&text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    check("six holes", body_volume(&r, "plate"), holes(6.0));
    assert_eq!(r.bodies[0].at, "p1", "the pattern stands in the plate body");
    let r8 = replay_with(&d, d.tol, &[("n", 8.0)]).unwrap();
    assert!(r8.failures.is_empty(), "{:?}", r8.failures);
    check("eight holes by override", body_volume(&r8, "plate"), holes(8.0));
    assert!(r8.params[0].overridden);
    assert_eq!(write(&d), text, "the override never touches the text");
    // A count of one is the feature itself: the body is h1's.
    let one = doc(&bolt_circle("1", ""));
    check("a pattern of one", body_volume(&replay(&one, one.tol), "plate"), holes(1.0));
}

#[test]
fn a_linear_row_of_holes_has_the_closed_form_volume() {
    let text = format!("{HEAD}{}pattern p2 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole());
    let d = doc(&text);
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    check("three holes in a row", body_volume(&r, "plate"), holes(3.0));
}

// ---- VUG-DOC-PARAM-INT: an expression in an integer slot ----

fn col_of(text: &str, needle: &str) -> u32 {
    let line = text.lines().find(|l| l.contains(needle)).unwrap();
    line.find(needle).unwrap() as u32 + 1
}

#[test]
fn an_integer_slot_takes_an_expression_within_lin_of_a_whole_number_and_refuses_the_rest_by_name() {
    // 5.9999999999 is 1e-10 from 6, inside the document's lin (1e-6): the count is 6.
    let d = read(&bolt_circle("5.9999999999", "")).unwrap();
    let p = d.stmts.iter().find_map(|s| match s {
        Stmt::Driven { stmt, .. } => match &**stmt {
            Stmt::Pattern { count, .. } => Some(*count),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(p, Some(6));
    let r = replay(&d, d.tol);
    check("count (5.9999999999)", body_volume(&r, "plate"), holes(6.0));
    let at = |text: &str| read(text).unwrap_err();
    let t = bolt_circle("5.5", "");
    let e = at(&t);
    assert_eq!((e.line, e.col, e.what), (17, col_of(&t, "(n)"), What::NotAnInteger { key: "count".into(), value: 5.5 }));
    let t = bolt_circle("-1", "");
    assert_eq!(at(&t).what, What::BadNumber);
    let t = bolt_circle("0", "");
    assert_eq!(at(&t).what, What::BadValue { key: "count".into() });
    // The ceiling (MAX_PATTERN_COUNT, 100): a typo of 6000 comes back as a refusal with the number.
    let t = bolt_circle("6000", "");
    let e = at(&t);
    assert_eq!((e.line, e.col, e.what), (17, col_of(&t, "(n)"), What::TooManyInstances { count: 6000, max: 100 }));
    let t = format!("{HEAD}{}pattern p1 of=h1 kind=linear dir=[0 1 0] spacing=12 count=101\n", plate_and_hole());
    assert_eq!(at(&t).what, What::TooManyInstances { count: 101, max: 100 });
    // The same one fn serves every integer slot: a tool number and a drill's tool from an expression, written back.
    let m = format!(
        "{HEAD}param t value=2\n{}machine mill name=\"m\" kind=mill3 kinematics=cartesian units=mm envelope=[[-50 -50 -60] [100 100 50]] safe_z=10 power=spindle power_max=24000 ask_above=20000 loaded=(t-1)\n\
         tool number=(t) kind=drill dc=3 lf=50 apmx=10 nof=(t) sig=2.0943951023931953\n\
         drill dr1 on=plate points=[[2 2] [8 6]] top=5 depth=4 peck=1 tool=(t) feed=300 plunge=100 rpm=10000\n",
        plate_and_hole()
    );
    let md = doc(&m);
    let tool = md.stmts.iter().find_map(|s| match s.plain() {
        Stmt::Tool(t) => Some((t.number, t.nof)),
        _ => None,
    });
    assert_eq!(tool, Some((2, 2)));
    let rm = replay(&md, md.tol);
    assert!(rm.failures.is_empty() && rm.program.is_some(), "{:?}", rm.failures);
    // The header never evaluates an expression: refused as before.
    assert_eq!(read("vug-doc version=(1) lin=1e-6 ang=1e-9\n").unwrap_err().what, What::BadNumber);
}

// ---- names through a change of count (seat condition 2) ----

/// The rim edge word of instance k: the plate's top cap and instance k's wall.
fn rim(k: u32) -> String {
    let wall = if k == 0 { "[swept extrude hc]".to_string() } else { format!("[instance {k} [swept extrude hc]]") };
    format!("[edge [operand 0 [extrude cap_end 0 0]] [operand 1 {wall}]]")
}

/// Pappus: a rho fillet on the convex rim of a hole of radius R removes (1 - pi/4) rho^2 2 pi (R + rho (10 - 3 pi) / (3 (4 - pi))).
fn rim_cut(r: f64, rho: f64) -> f64 {
    (1.0 - PI / 4.0) * rho * rho * 2.0 * PI * (r + rho * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI)))
}

/// The axis (x, y) of each blend torus of statement `id`'s solid.
fn blends(r: &doc_core::Replay, id: &str) -> Vec<(f64, f64)> {
    let b = &r.solids.iter().rev().find(|s| s.id == id).unwrap_or_else(|| panic!("no solid {id}")).brep;
    b.faces.iter().filter_map(|f| match f.surface {
        brep_core::Surface::Torus { f, .. } => Some((f.o.x, f.o.y)),
        _ => None,
    }).collect()
}

#[test]
fn fillets_on_instances_0_2_and_5_follow_their_holes_through_counts_8_4_and_6() {
    let tail = format!("fillet f0 on=p1 edges=[{}] r=1\nfillet f2 on=f0 edges=[{}] r=1\nfillet f5 on=f2 edges=[{}] r=1\n", rim(0), rim(2), rim(5));
    let d = doc(&bolt_circle("6", &tail));
    for n in [6u32, 8, 4, 6] {
        let r = replay_with(&d, d.tol, &[("n", n as f64)]).unwrap();
        let at = |k: u32| {
            let a = 2.0 * PI * k as f64 / n as f64;
            (50.0 + 15.0 * a.cos(), 50.0 + 15.0 * a.sin())
        };
        // Count 4 holds the plate body at the failing f5 (the body table's rule); f2's own solid carries the two fillets.
        let got = blends(&r, if n > 5 { "f5" } else { "f2" });
        if n > 5 {
            assert!(r.failures.is_empty(), "count {n}: {:?}", r.failures);
            check(&format!("count {n}, three rims filleted"), body_volume(&r, "plate"), holes(n as f64) - 3.0 * rim_cut(3.0, 1.0));
            for k in [0u32, 2, 5] {
                let w = at(k);
                assert!(got.iter().any(|g| (g.0 - w.0).hypot(g.1 - w.1) <= 1e-12), "count {n}: a fillet on instance {k}'s hole at {w:?}: {got:?}");
            }
        } else {
            // Count 4: instance 5 is gone; its fillet refuses by name, the other two stand on their holes.
            assert_eq!(r.failures.len(), 1, "{:?}", r.failures);
            let f = &r.failures[0];
            assert_eq!(f.id, "f5");
            match &f.fault {
                Fault::SourceGone { source, entity, .. } => {
                    assert_eq!(source, "operand 1 [instance 5 [swept extrude hc]]");
                    assert_eq!(entity.as_deref(), Some("hc"));
                }
                other => panic!("count 4: {other:?}"),
            }
            assert_eq!(got.len(), 2);
            for k in [0u32, 2] {
                let w = at(k);
                assert!(got.iter().any(|g| (g.0 - w.0).hypot(g.1 - w.1) <= 1e-12), "count 4: instance {k}");
            }
        }
    }
}

// ---- mirror ----

/// The half bracket: an L (base x 0 .. 40, z 0 .. 5; upright x 35 .. 40, z 5 .. 25) swept 30 along y, an r 3 hole at
/// (20, 15) cut through its base.
fn half_bracket(mirror: &str) -> String {
    format!(
        "{HEAD}sketch s1 o=[0 0 0] z=[0 -1 0] x=[1 0 0]
point a sketch=s1 x=0 y=0
point b sketch=s1 x=40 y=0
point c sketch=s1 x=40 y=25
point d sketch=s1 x=35 y=25
point e sketch=s1 x=35 y=5
point f sketch=s1 x=0 y=5
line l1 sketch=s1 a=a b=b
line l2 sketch=s1 a=b b=c
line l3 sketch=s1 a=c b=d
line l4 sketch=s1 a=d b=e
line l5 sketch=s1 a=e b=f
line l6 sketch=s1 a=f b=a
extrude half sketch=s1 outer=l1 dir=[0 1 0] length=30
sketch s2 o=[0 0 -1] z=[0 0 1] x=[1 0 0]
point hp sketch=s2 x=20 y=15
circle hc sketch=s2 centre=hp r=3
extrude h1 sketch=s2 outer=hc dir=[0 0 1] length=7 as=cut into=half
{mirror}"
    )
}

const HALF: f64 = 300.0 * 30.0 - PI * 9.0 * 5.0;

#[test]
fn a_mirrored_half_bracket_joins_into_the_whole_with_no_seam_and_both_holes_named() {
    let d = doc(&half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0] as=join\n"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.bodies.len(), 1);
    assert_eq!(r.bodies[0].at, "m1");
    check("the whole bracket", body_volume(&r, "half"), 2.0 * HALF);
    let b = &r.bodies[0].brep;
    let seam = b.faces.iter().filter(|f| matches!(f.surface, brep_core::Surface::Plane { f } if f.z.x.abs() == 1.0 && f.o.x.abs() <= 1e-12)).count();
    assert_eq!(seam, 0, "no face on the seam");
    assert_eq!(b.faces.len(), 12, "the U's 8 sides, 2 caps, 2 hole walls");
    let mut words: Vec<String> = (0..b.faces.len() as u32)
        .filter(|&f| matches!(b.faces[f as usize].surface, brep_core::Surface::Cylinder { .. }))
        .map(|f| edge_word(&d, &b.face_ref(f).unwrap()).unwrap())
        .collect();
    words.sort();
    assert_eq!(words, ["[operand 0 [operand 1 [swept extrude hc]]]", "[operand 1 [mirror [operand 1 [swept extrude hc]]]]"]);
}

#[test]
fn a_mirror_as_new_is_a_second_body_with_the_same_volume_and_the_reflected_centroid() {
    let d = doc(&half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0]\n"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.bodies.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["half", "m1"]);
    check("the mirrored copy", body_volume(&r, "m1"), HALF);
    let t = brep_core::Tol::DEFAULT;
    let (c0, c1) = (brep_core::properties(&r.bodies[0].brep, t).unwrap().centroid, brep_core::properties(&r.bodies[1].brep, t).unwrap().centroid);
    assert!((c0.x + c1.x).abs() <= 1e-12 && (c0.y - c1.y).abs() <= 1e-12 && (c0.z - c1.z).abs() <= 1e-12, "{c0:?} {c1:?}");
    // An explicit as=new reads to the same Doc (written without it).
    let explicit = read(&half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0] as=new\n")).unwrap();
    assert_eq!(explicit, d);
}

// ---- diff ----

#[test]
fn diff_names_a_count_a_spacing_and_an_angle_change() {
    let a = doc(&format!("{HEAD}{}pattern p1 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=full count=6\n", plate_and_hole()));
    let b = doc(&format!("{HEAD}{}pattern p1 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=0.7853981633974483 count=8\n", plate_and_hole()));
    assert_eq!(diff(&a, &b).text(), "~ pattern p1 angle: full -> 0.7853981633974483\n~ pattern p1 count: 6 -> 8\n");
    let c = doc(&format!("{HEAD}{}pattern p2 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole()));
    let e = doc(&format!("{HEAD}{}pattern p2 of=h1 kind=linear dir=[0 1 0] spacing=10 count=3\n", plate_and_hole()));
    assert_eq!(diff(&c, &e).text(), "~ pattern p2 spacing: 12 -> 10\n");
    assert!(diff(&c, &c).is_empty());
    let m0 = doc(&half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0]\n"));
    let m1 = doc(&half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0] as=join\n"));
    assert_eq!(diff(&m0, &m1).text(), "~ mirror m1 as: (none) -> join\n");
}

// ---- refusals by name, line and column ----

#[test]
fn every_reader_refusal_names_its_line_and_column() {
    let base = format!("{HEAD}{}fillet f0 on=h1 edges=[{}] r=1\nextrude e2 sketch=s1 outer=l1 dir=[0 0 -1] length=3\nboolean u op=union a=plate b=e2\n", plate_and_hole(), rim(0));
    let at = |tail: &str| {
        let t = format!("{base}{tail}\n");
        let e = read(&t).unwrap_err();
        let n = t.lines().count() as u32;
        assert_eq!(e.line, n, "{tail}: {e:?}");
        (e.col, e.what)
    };
    let col = |tail: &str, needle: &str| tail.find(needle).unwrap() as u32 + 1;
    for (of, what) in [
        ("f0", What::NotPatternable("f0".into())),
        ("plate", What::NotPatternable("plate".into())),
        ("u", What::NotPatternable("u".into())),
        ("s1", What::WrongTarget("s1".into())),
        ("zz", What::UnknownRef("zz".into())),
    ] {
        let tail = format!("pattern p9 of={of} kind=linear dir=[1 0 0] spacing=8 count=2");
        assert_eq!(at(&tail), (col(&tail, &format!("{of} kind")), what), "of={of}");
    }
    // h1's body `plate` was consumed by the boolean `u`.
    let tail = "pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=8 count=2";
    assert_eq!(at(tail), (col(tail, "h1"), What::Consumed { body: "plate".into(), by: "u".into() }));
    let ok = format!("{HEAD}{}", plate_and_hole());
    let at2 = |tail: &str| {
        let e = read(&format!("{ok}{tail}\n")).unwrap_err();
        assert_eq!(e.line, 16);
        (e.col, e.what)
    };
    let tail = "pattern p9 of=h1 kind=spiral count=2";
    assert_eq!(at2(tail), (col(tail, "spiral"), What::BadValue { key: "kind".into() }));
    let tail = "pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=8";
    assert_eq!(at2(tail), (1, What::MissingKey("count")));
    let tail = "pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=8 axis_o=[0 0 0] count=2";
    assert_eq!(at2(tail), (col(tail, "axis_o"), What::UnknownKey("axis_o".into())));
    let tail = "pattern p9 of=h1 kind=circular axis_o=[0 0 0] axis_d=[0 0 1] angle=half count=2";
    assert_eq!(at2(tail), (col(tail, "half"), What::BadNumber));
    let tail = "mirror m9 of=plate plane_o=[0 0 0] plane_n=[1 0 0] as=cut";
    assert_eq!(at2(tail), (col(tail, "cut"), What::BadValue { key: "as".into() }));
    let tail = "mirror m9 of=h1 plane_o=[0 0 0] plane_n=[1 0 0]";
    assert_eq!(at2(tail), (col(tail, "h1"), What::WrongTarget("h1".into())));
    let tail = "pattern p9 kind=linear dir=[1 0 0] spacing=8 count=2";
    assert_eq!(at2(tail), (1, What::MissingKey("of")));
}

#[test]
fn replay_names_the_instance_that_touches_misses_or_reaches_a_full_turn() {
    let one = |tail: &str| {
        let d = doc(&format!("{HEAD}{}{tail}\n", plate_and_hole()));
        let r = replay(&d, d.tol);
        assert_eq!(r.failures.len(), 1, "{tail}: {:?}", r.failures);
        assert!(r.bodies.iter().all(|b| b.id != "plate"), "the failing pattern holds the plate");
        r.failures[0].fault.clone()
    };
    // Two r 3 holes 6 apart touch along a line: brep_core's own words with the instance (seat condition 1).
    match one("pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=6 count=2") {
        Fault::Instance { k: 1, fault } => {
            assert!(matches!(*fault, Fault::Brep(brep_core::Refusal::Contact { what: "tangent faces", .. })), "{fault:?}")
        }
        f => panic!("{f:?}"),
    }
    // Overlapping through cutters (the cutter z -1 .. 11 is longer than the hole it overlaps): refused `partial cut
    // across a curved face` until CUT-CURVED (SR1559); now the two discs' union, 2 pi 9 - lens(3, 4), through 10.
    let d = doc(&format!("{HEAD}{}pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=4 count=2\n", plate_and_hole()));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let b = r.bodies.iter().find(|b| b.id == "plate").expect("the plate");
    let lens = 2.0 * 9.0 * (4.0f64 / 6.0).acos() - 2.0 * (36.0f64 - 16.0).sqrt();
    let want = 100000.0 - (2.0 * std::f64::consts::PI * 9.0 - lens) * 10.0;
    let v = brep_core::properties(&b.brep, d.tol).unwrap().volume;
    assert!(((v - want) / want).abs() <= 1e-12, "{v} vs {want}");
    // Instance 1 at x = 105 is off the plate.
    let f = one("pattern p9 of=h1 kind=linear dir=[1 0 0] spacing=40 count=2");
    assert_eq!(f, Fault::Instance { k: 1, fault: Box::new(Fault::Missed) });
    assert_eq!(format!("{f:?}"), "Pattern: number 2 misses the body; have fewer of them, or bring them closer");
    // 60 degrees between instances: six fit, a seventh would reach a full turn; the refusal names six.
    assert_eq!(one("pattern p9 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=1.0471975511965976 count=7"), Fault::FullTurn { max: 6 });
    // replay_with past the ceiling: THE reader's refusal.
    let d = doc(&bolt_circle("6", ""));
    assert!(matches!(replay_with(&d, d.tol, &[("n", 6000.0)]), Err(Overridden::Refused(r)) if r.what == What::TooManyInstances { count: 6000, max: 100 }));
}

#[test]
fn a_pattern_of_a_failed_feature_waits_on_it() {
    // h1's cutter (r 300) swallows the plate: h1 fails EmptyBody and holds the body; the pattern of it waits on it.
    let text = format!("{HEAD}{}pattern p1 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole().replace("r=3\n", "r=300\n"));
    let d = doc(&text);
    let r = replay(&d, d.tol);
    let ids: Vec<(&str, String)> = r.failures.iter().map(|f| (f.id.as_str(), format!("{:?}", f.fault))).collect();
    assert_eq!(ids.len(), 2, "{ids:?}");
    assert_eq!(ids[1], ("p1", "Upstream(\"h1\")".to_string()));
}

#[test]
fn the_statements_round_trip_byte_for_byte() {
    for t in [
        bolt_circle("6", ""),
        format!("{HEAD}{}pattern p2 of=h1 kind=linear dir=[0 1 0] spacing=12 count=3\n", plate_and_hole()),
        format!("{HEAD}{}pattern p3 of=h1 kind=circular axis_o=[50 50 0] axis_d=[0 0 1] angle=0.5235987755982988 count=4\n", plate_and_hole()),
        half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[1 0 0] as=join\n"),
        half_bracket("mirror m1 of=half plane_o=[0 0 0] plane_n=[(1) 0 0]\n"),
    ] {
        let d = doc(&t);
        if t.contains("pattern p3") {
            assert!(d.stmts.iter().any(|s| matches!(s, Stmt::Pattern { kind: PatternKind::Circular { angle: Some(_), .. }, count: 4, .. })));
        }
    }
}

// ---- PATTERN-GRID (SR1630) ----

fn grid(nx: &str, ny: &str) -> String {
    format!("{HEAD}{}pattern g of=h1 kind=linear dir=[-1 0 0] spacing=20 count={nx} dir2=[0 1 0] spacing2=15 count2={ny}\n", plate_and_hole())
}

#[test]
fn a_grid_is_typed_built_named_diffed_and_capped() {
    let d = doc(&grid("3", "4"));
    check("3 x 4 holes", body_volume(&replay(&d, d.tol), "plate"), holes(12.0));
    // The hole in column 1 of row 2, by its word, whatever the counts are.
    let f = |nx: &str, ny: &str| {
        let d = doc(&format!("{}fillet r on=g edges=[[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [instance 2001 [swept extrude hc]]]]] r=1\n", grid(nx, ny)));
        replay(&d, d.tol)
    };
    for (nx, ny, n) in [("3", "4", 12.0), ("2", "3", 6.0), ("4", "3", 12.0)] {
        let r = f(nx, ny);
        check(&format!("{nx} x {ny}, one rounded"), body_volume(&r, "plate"), holes(n) - rim_cut(3.0, 1.0));
        let at = blends(&r, "r");
        assert!(at.len() == 1 && (at[0].0 - 45.0).hypot(at[0].1 - 80.0) < 1e-12, "{at:?}");
    }
    assert_eq!(f("3", "2").failures.len(), 1, "no third row, no such hole");
    assert_eq!(diff(&d, &doc(&grid("3", "5"))).text(), "~ pattern g count2: 4 -> 5\n");
    let refused = |t: String| read(&t).unwrap_err().what;
    assert_eq!(refused(grid("11", "10")), What::TooManyInstances { count: 110, max: doc_core::MAX_PATTERN_COUNT });
    assert_eq!(refused(grid("3", "0")), What::BadValue { key: "count2".into() });
    assert_eq!(refused(grid("3", "4").replace(" count2=4", "")), What::MissingKey("count2"));
    assert_eq!(refused(grid("3", "4").replace(" spacing2=15", "")), What::MissingKey("spacing2"));
    assert_eq!(refused(grid("3", "4").replace(" dir2=[0 1 0]", "")), What::UnknownKey("spacing2".into()));
}

#[test]
fn a_drilled_hole_goes_in_a_grid_and_a_fillet_typed_after_it_takes_the_plain_word() {
    let base = plate_and_hole();
    let plate = &base[..base.find("sketch s2").unwrap()];
    let d = doc(&format!(
        "{HEAD}{plate}hole h on=plate face=[extrude cap_end 0 0] at=[30 30] d=6 depth=thru\n\
         pattern g of=h kind=linear dir=[1 0 0] spacing=20 count=3 dir2=[0 1 0] spacing2=20 count2=2\n\
         fillet r on=g edges=[[edge [swept extrude l1] [swept extrude l2]]] r=5\n"
    ));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    check("grid of drilled holes, a corner rounded", body_volume(&r, "plate"), holes(6.0) - (4.0 - PI) * 25.0 * 10.0 / 4.0);
}

/// A row that climbs from the plate to the top of a tower on it: the through cutter is long enough to go through both.
#[test]
fn a_row_up_a_step_still_goes_through() {
    let base = plate_and_hole();
    let plate = &base[..base.find("sketch s2").unwrap()];
    let d = doc(&format!(
        "{HEAD}{plate}sketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\npoint a2 sketch=s2 x=80 y=40\npoint b2 sketch=s2 x=100 y=40\n\
         point c2 sketch=s2 x=100 y=60\npoint d2 sketch=s2 x=80 y=60\nline t1 sketch=s2 a=a2 b=b2\nline t2 sketch=s2 a=b2 b=c2\n\
         line t3 sketch=s2 a=c2 b=d2\nline t4 sketch=s2 a=d2 b=a2\nextrude tower sketch=s2 outer=t1 dir=[0 0 1] length=50 as=join into=plate\n\
         hole h on=plate face=[operand 0 [extrude cap_end 0 0]] at=[6 50] d=6 depth=thru\n\
         pattern g of=h kind=linear dir=[0 1 0] spacing=20 count=1 dir2=[84 0 245] spacing2=259 count2=2\n"
    ));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    check("through the plate and through the tower", body_volume(&r, "plate"), 100000.0 + 20.0 * 20.0 * 50.0 - PI * 9.0 * (10.0 + 60.0));
}
