// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BALL-FACE-POLE (LEDGER SR1933): a round cut beside a ball's middle whose line runs along the line the ball was turned about: the scallops of a knob, a
//! hole down a dome. Held to a sum done apart from the program (common/ball.rs `scallop`), and what is not built is refused in words.

#[path = "common/ball.rs"]
mod ball;

use ball::*;
use brep_core::*;
use core::f64::consts::{PI, TAU};

fn rod(l: f64, s: f64, at: f64, seam: f64) -> Brep {
    bar(v(l * at.cos(), l * at.sin(), -40.0), Vec3::Z, s, 80.0, seam)
}
fn bodies() -> [(&'static str, Brep, f64, f64); 3] {
    [("half a ball", dome(0.0, 0.0), 0.0, segment(0.0, R)), ("a dome", dome(-20.0, 0.4), -20.0, segment(-20.0, R)), ("a ball", whole(), -R, BALL)]
}

#[test]
fn a_scallop_builds() {
    let lean = Transform::from_rotation(Quat::from_axis_angle(v(0.3, 1.0, -0.6), 2.1).unwrap()).unwrap();
    for (what, b, lo, full) in bodies() {
        // Down the side; a hole beside the middle; one that takes the pole; a narrow one near the pole; a wide one that leaves a sliver of the top.
        for (l, s) in [(25.0, 8.0), (10.0, 4.0), (6.0, 9.0), (2.0, 1.5), (30.0, 29.0)] {
            for (at, seam) in [(0.0, 0.0), (1.3, 2.0), (0.4, PI)] {
                let what = format!("{what}, {s} at {l}, {at}");
                let took = scallop(l, s, lo);
                let (x, y) = (b.transformed(&lean).unwrap(), rod(l, s, at, seam).transformed(&lean).unwrap());
                let got = difference(&x, &y, T).unwrap_or_else(|e| panic!("{what}: {e:?} {}", e.words()));
                validate(&got, T).unwrap();
                near(volume(&got).unwrap(), full - took, 1e-11, &what);
                let core = intersection(&x, &y, T).unwrap_or_else(|e| panic!("{what}, core: {e:?}"));
                near(volume(&core).unwrap(), took, 1e-11, &format!("{what}, core"));
                if at == 1.3 {
                    meshes(&got, &what);
                    meshes(&core, &format!("{what}, core"));
                    let k = got.mirrored(&Plane::from_point_normal(v(1.0, 2.0, 3.0), v(1.0, -0.4, 0.7)).unwrap()).unwrap();
                    near(volume(&k).unwrap(), full - took, 1e-11, &format!("{what}, mirrored"));
                }
            }
        }
    }
}

/// How many triangles of the ball stand off it, at their middles, by more than `by`.
fn tilted(b: &Brep, chord: f64, by: f64) -> usize {
    let t = tessellate(b, chord, T).unwrap();
    let mut n = 0;
    for (q, id) in t.mesh.triangles.iter().zip(&t.face_of) {
        let f = b.faces.iter().find(|f| f.id == *id).unwrap();
        if let Surface::Sphere { f: g, .. } = f.surface {
            let p = q.map(|i| t.mesh.positions[i as usize]);
            let (w, r) = ((p[1] - p[0]).cross(p[2] - p[0]), (p[0] + p[1] + p[2]) / 3.0 - g.o);
            n += (w.cross(r).mag().atan2(w.dot(r)) > by) as usize;
        }
    }
    n
}

/// Eight round a dome, and a hole down its middle.
#[test]
fn a_knob_builds() {
    let mut b = dome(0.0, 0.0);
    for i in 0..8 {
        b = difference(&b, &rod(25.0, 8.0, TAU * i as f64 / 8.0, 0.0), T).unwrap_or_else(|e| panic!("{i}: {}", e.words()));
    }
    let want = segment(0.0, R) - 8.0 * scallop(25.0, 8.0, 0.0);
    near(volume(&b).unwrap(), want, 1e-11, "eight");
    meshes(&b, "eight");
    // BALL-SPECKS (LEDGER SR1937): few triangles stand off the ball by an angle that shows, 3 degrees; 134 did, and showed as streaks. The rest are by its seam.
    let n = tilted(&b, 0.1, 0.05);
    println!("{n} triangles stand off the ball");
    assert!(n <= 12, "{n}");
    let b = difference(&b, &bar(Vec3::Z * -40.0, Vec3::Z, 5.0, 80.0, 0.1), T).unwrap();
    near(volume(&b).unwrap(), want - through(5.0) * 0.5, 1e-11, "eight and a hole");
    meshes(&b, "eight and a hole");
}

/// Built: within `of` of the volume it should have, and meshed. Refused: in this sentence. Upright and leaning.
fn pin(what: &str, a: &Brep, b: &Brep, want: Result<(f64, f64), &str>) {
    for angle in [0.0, 2.1] {
        let m = Transform::from_rotation(Quat::from_axis_angle(v(0.3, 1.0, -0.6), angle).unwrap()).unwrap();
        match (difference(&a.transformed(&m).unwrap(), &b.transformed(&m).unwrap(), T), want) {
            (Ok(g), Ok((vol, of))) => {
                validate(&g, T).unwrap();
                near(volume(&g).unwrap(), vol, of, what);
                let t = tessellate(&g, 0.1, T).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!((t.mesh.volume(T).unwrap() - vol).abs() <= 0.1 * area(&g).unwrap(), "{what}");
            }
            (Err(e), Err(w)) => assert!(e.words().contains(w), "{what}: {}", e.words()),
            (Ok(_), Err(w)) => panic!("{what}: built, not {w}"),
            (Err(e), Ok(_)) => panic!("{what}: {}", e.words()),
        }
    }
}

/// Each band, from both sides. 1e-6 is Tol.lin.
#[test]
fn the_bands_hold() {
    let far = |l: f64, s: f64| rod(l, s, 0.6, 0.0);
    let (d, w, half_ball) = (dome(0.0, 0.0), whole(), segment(0.0, R));
    let left = |l: f64, s: f64| half_ball - scallop(l, s, 0.0);
    let by = "runs through the point a ball face was turned about";
    // A wall that passes the pole, on either side of it: on the seam's side and off it.
    for e in [0.0, 1e-10, 1e-8, 0.9e-6, -1e-8, -0.9e-6] {
        pin(&format!("a wall past the pole by {e:e}"), &d, &rod(5.0 + e, 5.0, 0.0, 0.0), Err(by));
        pin(&format!("a wall past the pole by {e:e}, off the seam"), &d, &far(5.0 + e, 5.0), Err(by));
    }
    // A flat along the line it was turned about, which only at that line runs along meridians; one that slants through the pole.
    let n = v(1.0, 0.3, 1.0).normalize().unwrap();
    let slant = |c: f64| half(n * c, n);
    let edge = (1.0 - n.z * n.z).sqrt();
    for e in [1e-8, 0.9e-6, -1e-8, -0.9e-6] {
        pin(&format!("a flat past the pole by {e:e}"), &w, &half(Vec3::X * e, Vec3::X), Err(by));
        pin(&format!("a slanted one by {e:e}"), &w, &slant(R * n.z + e * edge), Err(by));
    }
    pin("a slanted flat through the pole", &w, &slant(R * n.z), Err(by));
    // Beyond Tol.lin each builds. The figure may miss what a face moved by a tenth of Tol.lin sweeps: 5e-9 of the ball for the flat, 1e-9 for the wall.
    for e in [1.1e-6, 3e-6, 1e-4, -1.1e-6, -3e-6, -1e-4] {
        pin(&format!("a wall past the pole by {e:e}"), &d, &rod(5.0 + e, 5.0, 0.0, 0.0), Ok((left(5.0 + e, 5.0), 1e-9)));
        pin(&format!("a wall past the pole by {e:e}, off the seam"), &d, &far(5.0 + e, 5.0), Ok((left(5.0 + e, 5.0), 1e-9)));
        pin(&format!("a flat past the pole by {e:e}"), &w, &half(Vec3::X * e, Vec3::X), Ok((BALL - cap(R - e), 5e-9)));
        let c = R * n.z + e * edge;
        pin(&format!("a slanted one by {e:e}"), &w, &slant(c), Ok((BALL - cap(R - c), 5e-9)));
    }
    // A scallop that only touches the ball from outside.
    for e in [0.0, 0.9e-6, -0.9e-6] {
        pin(&format!("a touch {e:e}"), &d, &far(34.0 - e, 8.0), Err("only touch"));
    }
    pin("just clear", &d, &far(34.0 + 1.1e-6, 8.0), Ok((half_ball, 1e-12)));
    pin("three millionths in", &d, &far(34.0 - 3e-6, 8.0), Ok((left(34.0 - 3e-6, 8.0), 1e-12)));
    // One that reaches the ball's widest place from inside, where its edge crosses itself: a thousandth of the radius on both sides.
    for e in [1e-10, 1e-6, 1e-3, 0.0259] {
        for l in [18.0 + e, 18.0 - e] {
            pin(&format!("widest at {l}"), &w, &far(l, 8.0), Err("by a thousandth of the ball's radius at least"));
        }
    }
    for l in [18.0261, 17.9739] {
        pin(&format!("past the widest, {l}"), &w, &far(l, 8.0), Ok((BALL - scallop(l, 8.0, -R), 1e-11)));
        pin(&format!("past the widest, {l}, half"), &d, &far(l, 8.0), Ok((left(l, 8.0), 1e-11)));
    }
    // Nearly round the pole's own line: as good as on it, not quite, and far enough off.
    pin("on the line", &d, &rod(0.0, 5.0, 0.0, 0.0), Ok((half_ball - through(5.0) * 0.5, 1e-12)));
    for e in [1e-8, 0.9e-6, 1.1e-6, 1e-4, 3e-3] {
        pin(&format!("off the line by {e:e}"), &d, &rod(e, 5.0, 0.0, 0.0), Err("runs nearly through the middle of a ball"));
    }
    pin("a hundredth off the line", &d, &rod(0.01, 5.0, 0.0, 0.0), Ok((left(0.01, 5.0), 1e-12)));
    // How nearly parallel: over the ball's radius a thousandth of the tolerance.
    for (t, want) in [(0.9e-9 / R, true), (1.1e-9 / R, false), (1e-6, false), (0.3, false)] {
        for l in [25.0, 33.9] {
            let b = bar(v(l, 0.0, 0.0) - v(0.0, t, 1.0) * 40.0, v(0.0, t, 1.0), 8.0, 80.0, 0.0);
            pin(&format!("tilted {t:e} at {l}"), &d, &b, if want { Ok((left(l, 8.0), 1e-9)) } else { Err("at a slant to the line the ball was turned about") });
        }
    }
}

#[test]
fn a_point_at_the_pole_is_placed() {
    let d = dome(0.0, 0.0);
    let holed = difference(&d, &rod(10.0, 4.0, 0.0, 0.0), T).unwrap();
    let halved = difference(&d, &half(Vec3::ZERO, Vec3::X), T).unwrap();
    let capped = difference(&d, &half(Vec3::Z * 25.0, Vec3::Z), T).unwrap();
    use Where::*;
    let near_it = v(-0.01, 0.0, (R * R - 1e-4).sqrt());
    for (what, b, want) in [("whole", &d, [Boundary, Inside, Outside, Boundary, Inside]), ("holed", &holed, [Boundary, Inside, Outside, Boundary, Inside]), ("halved", &halved, [Boundary, Boundary, Outside, Boundary, Boundary]), ("capped", &capped, [Outside, Outside, Outside, Outside, Inside])] {
        for (p, w) in [v(0.0, 0.0, R), v(0.0, 0.0, R - 1e-3), v(0.0, 0.0, R + 1e-3), near_it, v(0.0, 0.0, 5.0)].into_iter().zip(want) {
            assert_eq!(point_in_solid(b, p, T).unwrap(), w, "{what} at {p:?}");
        }
    }
}
