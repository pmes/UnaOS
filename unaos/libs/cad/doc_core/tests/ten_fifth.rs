// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! VUGFIFTH (LEDGER SR1986): a fifth ten parts, named before any was drawn and drawn before any was tried (docs/dev/evidence/wave36-seat/vugfifth/fifth-ten.md):
//! the ten as they stand, to figures got without the program, and where the drawings stop.

use brep_core::{Tol, tessellate, validate, volume};
use doc_core::{Replay, read, replay};
use std::f64::consts::PI;

fn open(sub: &str) -> Replay {
    let text = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugfifth/{sub}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let d = read(&text).unwrap_or_else(|e| panic!("{sub}: {e}"));
    replay(&d, d.tol)
}

/// The one body of a kept part, sound and watertight; its volume against `want`.
fn near(name: &str, want: f64, rel: f64) {
    let r = open(&format!("parts/{name}.vug"));
    assert!(r.failures.is_empty(), "{name}: {}", r.failures[0]);
    assert_eq!(r.bodies.len(), 1, "{name}");
    let b = &r.bodies[0].brep;
    validate(b, Tol::DEFAULT).unwrap();
    assert_eq!(b.solids.len(), 1, "{name}");
    assert_eq!(tessellate(b, 0.1, Tol::DEFAULT).unwrap().mesh.boundary_loops().unwrap().len(), 0, "{name}");
    let got = volume(b).unwrap();
    println!("{name}: {got:.6}, without the program {want:.6}, apart by {:.1e}", (got / want - 1.0).abs());
    assert!((got / want - 1.0).abs() < rel, "{name}: {got} and {want}");
}

/// Two strips by hand: the section's area times its middle's way (Pappus), less the holes and the round corners.
#[test]
fn two_sheet_parts_by_hand() {
    let run = 6.0 + 38.0 + 24.5 + 19.5 + 11.5 + 1.25 * PI + 3.0 * 2.75 * PI / 2.0;
    near("02-tray-clip", 45.0 * run - 1.5 * (2.0 * PI * 2.25 * 2.25 + 60.0 + 9.0 * PI + 2.0 * (16.0 - 4.0 * PI)), 1e-12);
    let run = 2.0 * (3.5 + 3.0 * 80f64.to_radians() + 10.5 * 120f64.to_radians()) + 8.0;
    near("04-spring-clip", 12.0 * run - 4.0 * (4.0 - PI) - PI * (1.6 * 1.6 * 0.1 + 0.9 * (1.6 * 1.6 + 1.6 * 2.5 + 2.5 * 2.5) / 3.0), 1e-12);
}

/// The other eight to points counted in the drawing (run/fifth-ten-count.rs.txt): 40 million, 400 million for the wye.
#[test]
fn eight_of_the_fifth_ten_to_a_count() {
    for (name, counted) in [
        ("01-threaded-adapter", 12_437.024),
        ("03-cast-lever-bracket", 71_448.849),
        ("05-stepped-cam", 20_572.663),
        ("06-motor-shaft", 63_423.983),
        ("07-dovetail-slide", 110_771.514),
        ("08-pump-impeller", 47_101.062),
        ("09-lateral-wye", 135_260.590),
        ("10-rod-end", 7_867.230),
    ] {
        near(name, counted, 2e-5);
    }
}

/// Where the drawings stop, each at its line with the sentence a person reads.
#[test]
fn what_stops_and_where() {
    for (sub, line, says) in [
        // Old -> new: drawn/01-threaded-adapter stopped at line 40, "that cut leaves a round face in a shape that is not built"; it builds as drawn (DRILL-POINT,
        // SR1987, below).
        // Old -> new: line 28, "a wall not perpendicular to the face". The drafted rim builds (DRAFT-RIM, SR1988), and the boss's foot and top after it; the web's foot
        // would meet the boss's in one corner (SR2105).
        ("drawn/03-cast-lever-bracket.vug.txt", 41, "three roundings do not meet in one corner yet; leave one of the two square"),
        ("drawn/06-motor-shaft.vug.txt", 34, "is 2 faces of the body"),
        ("tried/06-lips-by-their-names.vug.txt", 25, "fits 2 edges of the body"),
        ("tried/06-lips-straight-only.vug.txt", 25, "the edge runs along a round face that has been cut or joined to"),
        ("drawn/07-dovetail-slide.vug.txt", 31, "is 2 faces of the body"),
        // Old -> new: "that edge cannot be rounded or chamfered yet". And tried/08-one-vane-foot stopped at line 24, "two edges run into each other there without an
        // angle between them"; it builds (WEB-FOOT, SR1989, below).
        ("drawn/08-pump-impeller.vug.txt", 24, "a round edge and a straight one meet at a corner there, and the two are not rounded or chamfered together yet; ease the round one by itself"),
        ("drawn/09-lateral-wye.vug.txt", 18, "a rounding or a chamfer runs along a straight edge or a round one, and this edge is neither"),
        ("drawn/10-rod-end.vug.txt", 9, "two edges run into each other there without an angle between them"),
    ] {
        let r = open(sub);
        let f = r.failures.first().unwrap_or_else(|| panic!("{sub} builds"));
        println!("{sub}: {f}");
        assert!(f.line == line && f.fault.words().contains(says), "{sub}: {f}");
    }
    // The three that build as first drawn.
    for sub in ["02-tray-clip", "04-spring-clip", "05-stepped-cam"] {
        assert!(open(&format!("drawn/{sub}.vug.txt")).failures.is_empty(), "{sub}");
    }
}

/// WEB-FOOT (SR1989): the lever with its web's feet and end rounded, its boss's foot square; the impeller with both sides of its six vanes rounded; each to a count of
/// 40 million points from the drawing (run/web-foot-count.rs.txt). And one vane alone, and a plain web on an upright boss, as first tried.
#[test]
fn the_feet_of_webs_and_vanes() {
    near("03-cast-lever-web-feet", 71_422.591, 2e-5);
    near("08-pump-impeller-vane-feet", 47_211.564, 2e-5);
    for sub in ["tried/08-one-vane-foot.vug.txt", "tried/a-plain-web-straight-boss.vug.txt"] {
        let r = open(sub);
        assert!(r.failures.is_empty(), "{sub}: {}", r.failures[0]);
        validate(&r.bodies[0].brep, Tol::DEFAULT).unwrap();
    }
}

/// DRAFT-RIM (SR1988): the lever as drawn but for one of the two feet that meet in a corner: its drafted plate's rim, with the boss's foot or with the web's; to a count of
/// 40 million points (run/draft-rim-count.rs.txt).
#[test]
fn the_cast_levers_drafted_rim() {
    near("03-cast-lever-rim-and-root", 71_022.537, 2e-5);
    near("03-cast-lever-rim-and-web", 70_996.280, 2e-5);
}

/// DRILL-POINT (SR1987): the threaded adapter as drawn, its 6 mm way through the tapped hole's pointed bottom: what the point takes more than the flat bottom
/// it was changed to is the frustum from 8.5 to 6 mm wide, less the way. In the other order it is the same body.
#[test]
fn the_adapter_as_drawn() {
    let v = |r: &Replay| {
        assert!(r.failures.is_empty(), "{}", r.failures[0]);
        validate(&r.bodies[0].brep, Tol::DEFAULT).unwrap();
        volume(&r.bodies[0].brep).unwrap()
    };
    let h = 1.25 / 59f64.to_radians().tan();
    let want = v(&open("parts/01-threaded-adapter.vug")) - PI * h * ((4.25f64 * 4.25 + 4.25 * 3.0 + 9.0) / 3.0 - 9.0);
    near("01-threaded-adapter-as-drawn", want, 1e-12);
    let text = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugfifth/drawn/01-threaded-adapter.vug.txt", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let mut l: Vec<&str> = text.lines().collect();
    let tap = l.iter().position(|x| x.starts_with("hole tap ")).unwrap();
    l.swap(tap, tap + 1);
    let d = read(&(l.join("\n") + "\n")).unwrap();
    let r = replay(&d, d.tol);
    assert!((v(&r) / want - 1.0).abs() < 1e-12);
    assert_eq!(r.threads.len(), 2);
}

/// A cross hole into a drill's point keeps its refusal, and the sentence says what does build; the two things it says do.
#[test]
fn a_cross_hole_into_a_drills_point() {
    let base: String = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugfifth/drawn/01-threaded-adapter.vug.txt", env!("CARGO_MANIFEST_DIR"))).unwrap().lines().filter(|l| !l.starts_with("hole way") && !l.starts_with("thread ")).map(|l| format!("{l}\n")).collect();
    let with = |base: &str, z: f64| {
        let d = read(&format!("{base}sketch s9 o=[0 -20 {z}] z=[0 1 0] x=[1 0 0]\npoint c9 sketch=s9 x=0 y=0\ncircle c9c sketch=s9 centre=c9 r=2\nextrude cross sketch=s9 outer=c9c dir=[0 1 0] length=40 as=cut into=ad\n")).unwrap();
        replay(&d, d.tol)
    };
    let said = with(&base, 17.5).failures.first().expect("it builds").to_string();
    println!("{said}");
    assert!(said.ends_with("where the taper is a drill's point, drill that hole deeper, so that its full width is crossed, or drill along its line"), "{said}");
    assert!(with(&base.replace("depth=16", "depth=22"), 17.5).failures.is_empty());
}

/// TAP-DRILL (SR1990): the rod end's M8 in the 6.8 mm hole it was drawn with; only its eye is thicker than drawn now.
#[test]
fn the_rod_ends_thread_as_drawn() {
    let text = std::fs::read_to_string(format!("{}/../../../../docs/dev/evidence/wave36-seat/vugfifth/parts/10-rod-end.vug", env!("CARGO_MANIFEST_DIR"))).unwrap().replace("d=6.75 ", "d=6.8 ");
    let d = read(&text).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    assert_eq!(r.threads[0].text, "M8 x 1.25 - 6H");
}
