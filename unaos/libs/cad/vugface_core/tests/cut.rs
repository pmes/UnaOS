// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACECUT (LEDGER SR1343, plan lane F arc F3): THE RULE A PERSON SEES, one test per rule of `vugface_core::cut`'s
//! module doc, on bodies doc_core replays (`Replay::bodies`, the face's `live_bodies`) and profiles sketch_core solves.
//! The plate is 40 x 30 x 10 (doc_core tests/bool.rs's plate); a circle r 5 at (20, 15) sits on its top face. The
//! references are the plate's own numbers: its far extent from the top face is its thickness, 10 mm.

use brep_core::Frame;
use doc_core::{BodyOut, read, replay};
use geom_core::{Tol, Vec3};
use sketch_core::{Profile, Sketch};
use vugface_core::cut::{Combine, PullOp, Target, Touch, touch};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// A sketch on frame (o, z, x) holding the rectangle [x0, x1] x [y0, y1], and its extrude `id` along z by `len`.
fn block(sk: &str, id: &str, o: [f64; 3], z: [f64; 3], x: [f64; 3], r: [f64; 4], len: f64) -> String {
    let v = |a: [f64; 3]| format!("[{} {} {}]", a[0], a[1], a[2]);
    let [x0, y0, x1, y1] = r;
    format!(
        "sketch {sk} o={} z={} x={}\n\
         point {sk}a sketch={sk} x={x0} y={y0}\npoint {sk}b sketch={sk} x={x1} y={y0}\n\
         point {sk}c sketch={sk} x={x1} y={y1}\npoint {sk}d sketch={sk} x={x0} y={y1}\n\
         line {sk}l1 sketch={sk} a={sk}a b={sk}b\nline {sk}l2 sketch={sk} a={sk}b b={sk}c\n\
         line {sk}l3 sketch={sk} a={sk}c b={sk}d\nline {sk}l4 sketch={sk} a={sk}d b={sk}a\n\
         extrude {id} sketch={sk} outer={sk}l1 dir={} length={len}\n",
        v(o),
        v(z),
        v(x),
        v(z)
    )
}

const Z: [f64; 3] = [0.0, 0.0, 1.0];
const X: [f64; 3] = [1.0, 0.0, 0.0];

fn bodies(text: &str) -> Vec<BodyOut> {
    let d = read(text).unwrap_or_else(|r| panic!("read: {r:?}\n{text}"));
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    r.bodies
}

/// The plate alone.
fn plate() -> Vec<BodyOut> {
    bodies(&format!("{HEAD}{}", block("s1", "plate", [0.0; 3], Z, X, [0.0, 0.0, 40.0, 30.0], 10.0)))
}

fn v3(a: [f64; 3]) -> Vec3 {
    Vec3::new(a[0], a[1], a[2])
}

fn frame(o: [f64; 3], z: [f64; 3], x: [f64; 3]) -> Frame {
    Frame::new(v3(o), v3(z), v3(x)).expect("frame")
}

/// The plate's top face as a sketch frame (z out of the body, as `Body::face_frame` gives it).
fn top() -> Frame {
    frame([0.0, 0.0, 10.0], Z, X)
}

fn circle(cx: f64, cy: f64, r: f64) -> Profile {
    let mut sk = Sketch::new();
    let c = sk.add_point(cx, cy);
    sk.add_circle(c, r).expect("circle");
    sketch_core::profiles(&sk, Tol::DEFAULT).remove(0)
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Profile {
    let mut sk = Sketch::new();
    let p = [sk.add_point(x0, y0), sk.add_point(x1, y0), sk.add_point(x1, y1), sk.add_point(x0, y1)];
    for i in 0..4 {
        sk.add_line(p[i], p[(i + 1) % 4]).expect("line");
    }
    sketch_core::profiles(&sk, Tol::DEFAULT).remove(0)
}

fn on(t: Touch) -> Target {
    match t {
        Touch::On(t) => t,
        other => panic!("not on one body: {other:?}"),
    }
}

/// Rules 1 and 2: on the plate's top face, pulled into the plate (against the face's outward normal) is a cut, pulled
/// away is a join; the plate's material is below the face (side -1), 10 mm deep.
#[test]
fn rule_1_and_2_into_the_body_cuts_away_from_it_joins() {
    let t = on(touch(&plate(), &top(), &circle(20.0, 15.0, 5.0), Tol::DEFAULT));
    assert_eq!((t.body.as_str(), t.side), ("plate", -1.0));
    assert!((t.far - 10.0).abs() <= 1e-12, "far {}", t.far);
    let c = Combine::new(Touch::On(t));
    assert_eq!(c.op(-4.0), PullOp::Cut, "rule 1: into the body");
    assert_eq!(c.op(6.0), PullOp::Join, "rule 2: away from it");
    assert_eq!(c.op(0.0), PullOp::New, "no distance yet");
    assert_eq!(c.label(-4.0, Tol::DEFAULT), "cut into plate 4");
    assert_eq!(c.label(6.0, Tol::DEFAULT), "join into plate 6");
    // The bottom face, its frame facing out (-z): the material is again behind the face.
    let b = on(touch(&plate(), &frame([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], X), &circle(20.0, -15.0, 5.0), Tol::DEFAULT));
    assert_eq!(b.side, -1.0);
}

/// Rule 3: a profile beside every body, or a sketch plane that is no body's face (z 5, inside the plate), is a new
/// body; the override names why it cannot choose.
#[test]
fn rule_3_a_profile_on_no_body_is_a_new_body() {
    assert_eq!(touch(&plate(), &top(), &circle(-20.0, -20.0, 5.0), Tol::DEFAULT), Touch::Free);
    assert_eq!(touch(&plate(), &frame([0.0, 0.0, 5.0], Z, X), &circle(20.0, 15.0, 5.0), Tol::DEFAULT), Touch::Free);
    let mut c = Combine::new(Touch::Free);
    assert_eq!(c.op(-4.0), PullOp::New);
    assert_eq!(c.cycle(-4.0), Err("no body under the profile".to_string()));
    assert_eq!(c.chosen, None, "nothing changed");
    assert_eq!(c.label(5.0, Tol::DEFAULT), "new 5");
}

/// Rule 4: a rectangle across the tops of two plates is a new body and says so.
#[test]
fn rule_4_a_profile_on_two_bodies_is_a_new_body_and_says_on_2_bodies() {
    let two = bodies(&format!(
        "{HEAD}{}{}",
        block("s1", "a", [0.0; 3], Z, X, [0.0, 0.0, 40.0, 30.0], 10.0),
        block("s2", "b", [0.0; 3], Z, X, [50.0, 0.0, 90.0, 30.0], 10.0)
    ));
    let t = touch(&two, &top(), &rectangle(30.0, 10.0, 60.0, 20.0), Tol::DEFAULT);
    assert_eq!(t, Touch::Many(2));
    let mut c = Combine::new(t);
    assert_eq!(c.op(-4.0), PullOp::New);
    assert_eq!(c.label(-4.0, Tol::DEFAULT), "on 2 bodies new 4");
    assert_eq!(c.cycle(-4.0), Err("on 2 bodies".to_string()));
}

/// Rule 5: a circle hanging over the plate's edge (centre x 38, r 5: 3 mm past x 40) is on the plate: the overlap.
#[test]
fn rule_5_a_profile_partly_on_the_face_is_on_it() {
    let t = on(touch(&plate(), &top(), &circle(38.0, 15.0, 5.0), Tol::DEFAULT));
    assert_eq!((t.body.as_str(), t.side), ("plate", -1.0));
}

/// Rule 6: a second body under the plate (z -20 to -15) that a deep cut would pass into is not touched: the pull names
/// the plate alone, and its through depth is the plate's.
#[test]
fn rule_6_a_body_behind_the_face_is_not_touched() {
    let stack = bodies(&format!(
        "{HEAD}{}{}",
        block("s1", "plate", [0.0; 3], Z, X, [0.0, 0.0, 40.0, 30.0], 10.0),
        block("s2", "under", [0.0, 0.0, -20.0], Z, X, [0.0, 0.0, 40.0, 30.0], 5.0)
    ));
    let t = on(touch(&stack, &top(), &circle(20.0, 15.0, 5.0), Tol::DEFAULT));
    assert_eq!((t.body.as_str(), t.far), ("plate", 10.0));
}

/// Condition 2: nothing reads an axis. The plate built on a sketch frame turned by an arbitrary rotation (z (1, 2, 2) / 3,
/// x (2, -2, 1) / 3) and moved by (7, -3, 11): its top face is touched exactly as the axis-aligned one.
#[test]
fn the_rule_is_the_same_in_any_rigid_frame() {
    let z = [1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0];
    let x = [2.0 / 3.0, -2.0 / 3.0, 1.0 / 3.0];
    let o = [7.0, -3.0, 11.0];
    let turned = bodies(&format!("{HEAD}{}", block("s1", "plate", o, z, x, [0.0, 0.0, 40.0, 30.0], 10.0)));
    let top = frame([o[0] + 10.0 * z[0], o[1] + 10.0 * z[1], o[2] + 10.0 * z[2]], z, x);
    let t = on(touch(&turned, &top, &circle(20.0, 15.0, 5.0), Tol::DEFAULT));
    println!("turned: far {} side {}", t.far, t.side);
    assert_eq!((t.body.as_str(), t.side), ("plate", -1.0));
    // MEASURED on the first run: far 9.999999999999996 (the rotation's rounding, 4e-15 mm); pinned at 1e-12 mm.
    assert!((t.far - 10.0).abs() <= 1e-12, "far {}", t.far);
    assert_eq!(touch(&turned, &top, &circle(-20.0, -20.0, 5.0), Tol::DEFAULT), Touch::Free);
}

/// Condition 3: a cut at least the far extent less tol.lin deep is THROUGH, written as exactly the far extent (a deeper
/// pull never writes a tool longer than the body, and is never refused); a shallower one is a blind pocket at its depth.
#[test]
fn a_cut_past_the_far_face_is_through_at_exactly_the_far_extent() {
    let c = Combine::new(touch(&plate(), &top(), &circle(20.0, 15.0, 5.0), Tol::DEFAULT));
    let lin = Tol::DEFAULT.lin;
    assert_eq!(c.depth(-12.0, Tol::DEFAULT), (10.0, true), "deeper than the plate");
    assert_eq!(c.depth(-1000.0, Tol::DEFAULT), (10.0, true));
    assert_eq!(c.depth(-(10.0 - 0.5 * lin), Tol::DEFAULT), (10.0, true), "within tol.lin of the far face");
    assert_eq!(c.depth(-10.0, Tol::DEFAULT), (10.0, true));
    assert_eq!(c.depth(-(10.0 - 2.0 * lin), Tol::DEFAULT), (10.0 - 2.0 * lin, false), "2 tol.lin short: blind");
    assert_eq!(c.depth(-4.0, Tol::DEFAULT), (4.0, false), "a blind pocket");
    assert_eq!(c.depth(12.0, Tol::DEFAULT), (12.0, false), "a join is never through");
    assert_eq!(c.label(-12.0, Tol::DEFAULT), "cut through into plate");
}

/// The override: `o` cycles from the shown operation, new -> join -> cut -> common -> new; the label follows.
#[test]
fn the_override_cycles_from_the_operation_shown() {
    let mut c = Combine::new(touch(&plate(), &top(), &circle(20.0, 15.0, 5.0), Tol::DEFAULT));
    let seq: Vec<PullOp> = (0..4).map(|_| c.cycle(-4.0).expect("on a body")).collect();
    assert_eq!(seq, [PullOp::Common, PullOp::New, PullOp::Join, PullOp::Cut]);
    assert_eq!(c.cycle(-4.0), Ok(PullOp::Common));
    assert_eq!(c.label(-4.0, Tol::DEFAULT), "common into plate 4");
    assert_eq!(c.cycle(-4.0), Ok(PullOp::New));
    assert_eq!(c.label(-4.0, Tol::DEFAULT), "new 4");
    assert_eq!([PullOp::Join, PullOp::Cut, PullOp::Common].map(|p| p.word()), ["join", "cut", "common"]);
    assert_eq!(PullOp::New.op(), None);
    assert_eq!(PullOp::Cut.op(), Some(brep_core::Op::Difference));
}
