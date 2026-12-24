// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! CUT-TORUS (LEDGER SR1670, SR1721): cuts across a rounded edge, typed: the grip knob as a person first draws it, turned, its rim rounded,
//! then eight finger grooves cut down its side; a keyway run into a shoulder's round; a bolt hole through a boss's foot round; and what is
//! still refused, in words.

use brep_core::{Curve, tessellate, validate, volume};
use doc_core::{read, replay};
use std::f64::consts::PI;

const CUT: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/tried/05-knob-scallop-round.vug.txt");
const LOBED: &str = include_str!("../../../../../docs/dev/evidence/wave36-seat/vugmodel/tried/05-lobed.vug.txt");

/// The body a document ends with, sound at 0.1 mm; or its first refusal.
fn made(text: &str) -> Result<brep_core::Brep, String> {
    let d = read(text).unwrap();
    let r = replay(&d, d.tol);
    if let Some(f) = r.failures.first() {
        return Err(f.to_string());
    }
    let b = r.bodies.last().unwrap().brep.clone();
    validate(&b, d.tol).unwrap();
    assert_eq!(tessellate(&b, 0.1, d.tol).unwrap().mesh.boundary_loops().unwrap().len(), 0);
    Ok(b)
}
fn vol(b: &brep_core::Brep) -> f64 {
    volume(b).unwrap()
}

/// Simpson over 20,000 halves of x = a + (b - a) (3 s^2 - 2 s^3), which rests at both ends.
fn sum(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    let n = 20_000;
    let g = |i: usize| {
        let s = i as f64 / n as f64;
        f(a + (b - a) * s * s * (3.0 - 2.0 * s)) * (b - a) * 6.0 * s * (1.0 - s)
    };
    (0..=n).map(|i| g(i) * if i == 0 || i == n { 1.0 } else if i % 2 == 1 { 4.0 } else { 2.0 }).sum::<f64>() / (3.0 * n as f64)
}
/// Two discs' shared part, r and s, their centres l apart, neither inside the other.
fn lens(r: f64, s: f64, l: f64) -> f64 {
    let cap = |r: f64, d: f64| r * r * (d / r).clamp(-1.0, 1.0).acos() - d * (r * r - d * d).max(0.0).sqrt();
    if l >= r + s { 0.0 } else { cap(r, (l * l + r * r - s * s) / (2.0 * l)) + cap(s, (l * l + s * s - r * r) / (2.0 * l)) }
}

/// Old -> new: refused with "draw the outline with its finger grooves, extrude it, and round its edge last"; built since SR1721.
#[test]
fn grooves_across_a_rounded_rim_build_as_first_drawn() {
    let b = made(CUT).unwrap();
    let bare: String = CUT.lines().filter(|l| !["sketch s2", "point s2p1", "circle sc", "extrude sca", "pattern grip"].iter().any(|w| l.starts_with(w))).map(|l| format!("{l}\n")).collect();
    // A groove's part of the wall, 14 tall, and of the 4 mm round over it.
    let groove = 14.0 * lens(20.0, 5.0, 23.0) + sum(20.0, 20.0 + 12f64.sqrt(), |z| lens(16.0 + (16.0 - (z - 20.0f64).powi(2)).max(0.0).sqrt(), 5.0, 23.0));
    let want = vol(&made(&bare).unwrap()) - 8.0 * groove;
    assert!((vol(&b) - want).abs() <= 1e-11 * want, "{} {want}", vol(&b));
    assert_eq!(b.edges.iter().filter(|e| matches!(e.curve, Curve::Torus(_))).count(), 9, "eight, one of them on the seam");
    // The other way round builds as it did.
    made(LOBED).unwrap();
}

/// A plate with a boss r 10, its foot rounded `m`; more after it.
fn boss(m: f64, more: &str) -> String {
    format!(
        "vug-doc version=1 lin=1e-6 ang=1e-9\nsketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint p0 sketch=s1 x=-30 y=-30\npoint p1 sketch=s1 x=30 y=-30\n\
         point p2 sketch=s1 x=30 y=30\npoint p3 sketch=s1 x=-30 y=30\nline a0 sketch=s1 a=p0 b=p1\nline a1 sketch=s1 a=p1 b=p2\nline a2 sketch=s1 a=p2 b=p3\n\
         line a3 sketch=s1 a=p3 b=p0\nextrude b sketch=s1 outer=a0 dir=[0 0 1] length=10\nsketch s2 o=[0 0 10] z=[0 0 1] x=[1 0 0]\npoint q sketch=s2 x=0 y=0\n\
         circle c sketch=s2 centre=q r=10\nextrude post sketch=s2 outer=c dir=[0 0 1] length=20 as=join into=b\n\
         fillet r on=post edges=[[edge [operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude c]]]] r={m}\n{more}"
    )
}

#[test]
fn a_keyway_into_a_shoulder_and_a_hole_through_its_foot() {
    let hole = |x: f64, d: f64, rest: &str| format!("hole h on=b face=[extrude cap_start 0 0] at=[{x} 0] d={d} {rest}\n");
    let plain = vol(&made(&boss(5.0, "")).unwrap());
    // Up through the plate and out through the round: 10 of plate, then the round's own height over the hole.
    let b = made(&boss(5.0, &hole(12.5, 3.0, "depth=thru"))).unwrap();
    let low = |x: f64| 15.0 - (25.0 - (15.0 - x).powi(2)).sqrt();
    let r = |z: f64| 15.0 - (25.0 - (15.0 - z).powi(2)).max(0.0).sqrt();
    let want = plain - 10.0 * core::f64::consts::PI * 2.25 - core::f64::consts::PI * 2.25 * (low(14.0) - 10.0) - sum(low(14.0), low(11.0), |z| lens(r(z), 1.5, 12.5));
    assert!((vol(&b) - want).abs() <= 1e-11 * want, "{} {want}", vol(&b));
    // A keyway down the boss that stops in the round.
    let key = "sketch s3 o=[0 0 12] z=[0 0 1] x=[1 0 0]\npoint k0 sketch=s3 x=6 y=-2.5\npoint k1 sketch=s3 x=30 y=-2.5\npoint k2 sketch=s3 x=30 y=2.5\npoint k3 sketch=s3 x=6 y=2.5\n\
               line m0 sketch=s3 a=k0 b=k1\nline m1 sketch=s3 a=k1 b=k2\nline m2 sketch=s3 a=k2 b=k3\nline m3 sketch=s3 a=k3 b=k0\nextrude key sketch=s3 outer=m0 dir=[0 0 1] length=30 as=cut into=b\n";
    let b = made(&boss(3.0, key)).unwrap();
    assert!(b.edges.iter().any(|e| matches!(e.curve, Curve::Torus(_))) && vol(&b) < vol(&made(&boss(3.0, "")).unwrap()));
}

/// What is left, each in words; and a study of such a part.
#[test]
fn what_is_refused_says_what_to_do() {
    let across = "sketch s3 o=[0 -40 12] z=[0 1 0] x=[1 0 0]\npoint k sketch=s3 x=12 y=0\ncircle x sketch=s3 centre=k r=1\nextrude cross sketch=s3 outer=x dir=[0 1 0] length=80 as=cut into=b\n";
    let e = made(&boss(5.0, across)).unwrap_err();
    assert!(e.ends_with("a round hole or bar runs past the side of the ring or the rounded edge it meets instead of into it; make it narrower, or move it toward the middle of the ring"), "{e}");
    // SPOKE (SR1755): through the middle of the post it builds, across the edge of its foot's round.
    let through = |z: &str| across.replace("x=12 y=0", "x=2 y=0").replace("o=[0 -40 12] z=[0 1 0]", z).replace("dir=[0 1 0]", &z[z.find("z=").unwrap()..].replace("z=", "dir="));
    let b = made(&boss(5.0, &through("o=[0 -40 14.5] z=[0 1 0]"))).unwrap();
    assert_eq!(b.edges.iter().filter(|e| matches!(e.curve, Curve::Spoke(_))).count(), 4, "each mouth in two, the rim across it");
    let r = |z: f64| if z >= 15.0 { 10.0 } else { 15.0 - (25.0 - (15.0 - z).powi(2)).sqrt() };
    let half = |a: f64, x: f64| x * (a * a - x * x).sqrt() + a * a * (x / a).asin();
    let slice = |z: f64| {
        let w = (1.0 - (z - 14.5).powi(2)).max(0.0).sqrt();
        half(r(z), 2.0 + w) - half(r(z), 2.0 - w)
    };
    let want = vol(&made(&boss(5.0, "")).unwrap()) - sum(13.5, 15.0, slice) - sum(15.0, 15.5, slice);
    assert!((vol(&b) - want).abs() <= 1e-9 * want, "{} {want}", vol(&b));
    // Old -> new (SLANTED-ROUND, SR1813): at a slant it was refused, "a round hole or bar runs at a slant across a rounded edge or a bend ..". Ruling by ruling.
    let b = made(&boss(5.0, &through("o=[0 -40 10.5] z=[0 0.995 0.0998749217771909]"))).unwrap();
    assert!(b.edges.iter().any(|e| matches!(e.curve, Curve::Lean(_))));
    let (dy, dz) = (0.995, 0.0998749217771909);
    let (n, mut want) = (900, 0.0);
    for i in 0..n {
        let q = (i as f64 + 0.5) / n as f64;
        for j in 0..n {
            let a = 2.0 * PI * (j as f64 + 0.5) / n as f64;
            // The drill's own disc, x across and k square to it and to the drill.
            let (x, k) = (2.0 + q * a.cos(), q * a.sin());
            let at = |s: f64| (-40.0 - k * dz + s * dy, 10.5 + k * dy + s * dz);
            let end = |mut out: f64| {
                let mut in_ = 40.0;
                for _ in 0..50 {
                    let m = (out + in_) * 0.5;
                    let (y, z) = at(m);
                    if x.hypot(y) < r(z) { in_ = m } else { out = m }
                }
                in_
            };
            want += (end(80.0) - end(0.0)) * q / n as f64 * 2.0 * PI / n as f64;
        }
    }
    let gone = vol(&made(&boss(5.0, "")).unwrap()) - vol(&b);
    println!("the slanted pin: {gone:.6}, rulings {want:.6}, apart {:.1e}", (gone / want - 1.0).abs());
    assert!((gone / want - 1.0).abs() < 2e-7, "{gone} and {want}");
    let hole = "hole h on=b face=[extrude cap_start 0 0] at=[12.5 0] d=3 depth=thru\n";
    let study = "material mt of=b lib=steel-s235\nstudy t1 of=b h=5\nsupport a study=t1 kind=fixed face=[extrude cap_start 0 0]\nload w study=t1 gravity=[0 0 -9810]\n";
    let d = read(&boss(5.0, &(hole.to_string() + study))).unwrap();
    let r = replay(&d, d.tol);
    assert!(r.failures.is_empty(), "{}", r.failures[0]);
    let said = doc_core::solve_study(&r.studies[0], doc_core::Limits::new(50_000, 1 << 30), d.tol).err().unwrap().to_string();
    assert!(said.contains("UnsupportedCurve") && said.ends_with("; a cut runs across a rounded edge there (a keyway into a shoulder's round, a hole through a foot's round): this part can be modelled and exported but not yet studied; to study it now, leave that rounding out"), "{said}");
    // SPOKE (SR1755): and one whose cross hole meets the round.
    let d = read(&boss(5.0, &(through("o=[0 -40 14.5] z=[0 1 0]") + study))).unwrap();
    let r = replay(&d, d.tol);
    let said = doc_core::solve_study(&r.studies[0], doc_core::Limits::new(50_000, 1 << 30), d.tol).err().unwrap().to_string();
    assert!(said.contains("UnsupportedCurve") && said.ends_with("; a round hole or bar meets a ring or a rounded edge there (a hand wheel's spoke, a cross hole in a shaft's rounded end): this part can be modelled and exported but not yet studied"), "{said}");
}
