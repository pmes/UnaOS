// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-GRIP (SR1735): the friction a gripping contact needs, against what equilibrium says of it.
//! * A SHAFT PULLED THROUGH ITS SLEEVE: F over all that presses, and with Lame's pressure F / (2 pi r L p).
//! * A BLOCK PUSHED SIDEWAYS on another: F / N to rounding, however unevenly it presses.
//! * A BLOCK TWISTED: the least of all rigid slidings, against a search over the point it turns about.
//! A shaft twisted in its sleeve, T / (2 pi r^2 L p), is doc_core's tests/study_grip.rs (it takes the whole round).

mod bench;
mod bonded_common;
use bench::{name_where, quarter_annulus};
use bonded_common::*;
use fea_core::bonded::{BondedResult, BondedStudy, run};
use fea_core::contact::{Contact, ContactResult};
use fea_core::{Load, Support};
use geom_core::Vec3;

fn sums(c: &ContactResult) -> (f64, Vec3) {
    c.corners.iter().filter(|k| k.closed).fold((0.0, Vec3::ZERO), |(n, t), k| (n + k.pressure.unwrap() * k.area, t + k.side.unwrap()))
}

#[test]
fn a_shaft_pulled_through_its_sleeve() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let (r, over, h) = ([10.0f64, 15.0, 20.0], 0.01, 12.0);
    let q = std::f64::consts::FRAC_PI_2;
    let rs: Vec<f64> = steps(r[0], r[1], 2).into_iter().chain(steps(r[1], r[2], 2).into_iter().skip(1)).collect();
    let p = pieces(vec![body(&quarter_annulus(r[0], r[1]), 0.0, h), body(&quarter_annulus(r[1], r[2]), 0.0, h)], [&rs, &steps(0.0, q, 6), &steps(0.0, h, 4)], |x| (x.x > 15.0) as usize, |x| {
        let (c, s) = if x.y == 0.0 { (1.0, 0.0) } else if x.y == q { (0.0, 1.0) } else { (x.y.cos(), x.y.sin()) };
        Vec3::new(x.x * c, x.x * s, x.z)
    });
    let study = |pull: f64| -> BondedResult {
        let mut s: BondedStudy = p.study(&[&st, &al]);
        for b in 0..2 {
            for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
                s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
            }
        }
        s.supports.push((1, Support::Roller { face: name_where(&p.mesh[1], |x| x.z == 0.0) }));
        if pull != 0.0 {
            s.loads.push((0, Load::Force { face: name_where(&p.mesh[0], |x| x.z == 12.0), total: Vec3::Z * pull }));
        }
        s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over, crown: None, conductance: None }];
        run(&s).unwrap()
    };
    // No pull: the sideways forces are the two metals', and add to nothing. A place needs friction, the face does not.
    let c = &study(0.0).contacts[0];
    let (n, t) = sums(c);
    let worst = c.worst_need(&|_| true).unwrap();
    println!("no pull: pressed with {n:.1} N, {:.1e} N along the shaft in all; the face needs {:.1e}, the worst place {:.4}", t.z, c.need.unwrap(), worst.0);
    assert!(t.z.abs() < 1e-8 * n && c.need.unwrap() < 1e-12 && worst.0 > 0.01);
    // Pulled with 500 N (the quarter), one sliding alone is left by the cut planes: straight out.
    let c = &study(500.0).contacts[0];
    let (n, t) = sums(c);
    let lame = {
        let of = |m: &material_core::Material| (m.field(material_core::Field::Young).unwrap().value(), m.field(material_core::Field::Poisson).unwrap().value());
        let ((e1, n1), (e2, n2)) = (of(&st), of(&al));
        let (a, c, b) = (r[0], r[1], r[2]);
        over / (c / e2 * ((b * b + c * c) / (b * b - c * c) + n2) + c / e1 * ((c * c + a * a) / (c * c - a * a) - n1))
    };
    let by_hand = 500.0 / (q * 15.0 * h * lame);
    println!("pulled: sideways {:.6} N of {n:.2}; the face needs {:.6} (F / N {:.6}); by hand with Lame's {lame:.3} MPa {by_hand:.6}", t.z, c.need.unwrap(), 500.0 / n);
    // The shaft is held back by the sleeve: what holds the SECOND body points with the pull reversed onto it.
    assert!((t.z.abs() - 500.0).abs() < 1e-6);
    assert!((c.need.unwrap() * n / 500.0 - 1.0).abs() < 1e-9);
    assert!((c.need.unwrap() / by_hand - 1.0).abs() < 0.03);
    assert!(c.worst_need(&|_| true).unwrap().0 > c.need.unwrap());
    assert!(c.worst_need(&|_| false).is_none());
}

fn blocks(loads: Vec<Load>) -> BondedResult {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let g = steps(0.0, 10.0, 4);
    let zs: Vec<f64> = steps(0.0, 10.0, 2).into_iter().chain(steps(10.0, 14.0, 1).into_iter().skip(1)).collect();
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 14.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x);
    let mut s = p.study(&[&st, &al]);
    s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    let top = name_where(&p.mesh[1], |x| x.z == 14.0);
    s.loads = vec![(1, Load::Pressure { face: top.clone(), p: 7.0 })];
    s.loads.extend(loads.into_iter().map(|l| match l {
        Load::Force { total, .. } => (1, Load::Force { face: top.clone(), total }),
        Load::Moment { moment, .. } => (1, Load::Moment { face: top.clone(), moment }),
        l => (1, l),
    }));
    s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over: 0.0, crown: None, conductance: None }];
    run(&s).unwrap()
}

fn any() -> fea_core::Ref {
    name_where(&boxb([0.0; 3], [1.0; 3]), |x| x.z == 0.0)
}

#[test]
fn a_block_pushed_sideways_needs_the_push_over_the_press() {
    let r = blocks(vec![Load::Force { face: any(), total: Vec3::new(60.0, 25.0, 0.0) }]);
    let c = &r.contacts[0];
    let (n, t) = sums(c);
    let open = c.corners.iter().filter(|k| !k.closed).count();
    println!("{open} corners open; {n:.6} N across, {t:?} along; needs {:.12} against {:.12}", c.need.unwrap(), 65.0 / 700.0);
    assert!((n - 700.0).abs() < 1e-6 && (t.mag() - 65.0).abs() < 1e-6);
    // A push off its own centre turns it too: never less than the push alone, and here a little more.
    let need = c.need.unwrap() / (65.0 / 700.0) - 1.0;
    assert!(need > -1e-9 && need < 0.02, "{need}");
    assert!(c.corners.iter().filter(|k| !k.closed).all(|k| k.side == Some(Vec3::ZERO)));
}

#[test]
fn a_block_twisted_needs_the_least_of_all_slidings() {
    // Twisted alone it turns about its middle; pushed as well, about a point it has to be found.
    for push in [0.0, 60.0] {
        let r = blocks(vec![Load::Moment { face: any(), moment: Vec3::Z * 300.0 }, Load::Force { face: any(), total: Vec3::new(push, 0.3 * push, 0.0) }]);
        let c = &r.contacts[0];
        let held: Vec<(Vec3, f64, Vec3)> = c.corners.iter().filter(|k| k.closed).map(|k| (k.at, k.pressure.unwrap() * k.area, k.side.unwrap())).collect();
        // Every turn about a point of the plane, by search: the greatest gain over what friction takes.
        let ratio = |x: f64, y: f64| {
            let (g, l) = held.iter().fold((0.0, 0.0), |(g, l), (at, n, t)| {
                let v = Vec3::new(-(at.y - y), at.x - x, 0.0);
                (g + t.dot(v), l + n * v.mag())
            });
            (g / l).abs()
        };
        let (mut best, mut at, mut step) = (0.0f64, (5.0, 5.0), 2.0);
        for _ in 0..40 {
            let (x, y) = at;
            for i in -4..=4 {
                for j in -4..=4 {
                    let (p, q) = (x + step * i as f64, y + step * j as f64);
                    if ratio(p, q) > best {
                        (best, at) = (ratio(p, q), (p, q));
                    }
                }
            }
            step *= 0.5;
        }
        println!("needs {:.12}; by search {best:.12}, turning about {at:?}", c.need.unwrap());
        assert!((c.need.unwrap() / best - 1.0).abs() < 1e-8);
        assert_eq!(push == 0.0, (at.0 - 5.0f64).hypot(at.1 - 5.0) < 1e-3);
    }
}

#[test]
fn a_face_that_slides_or_opens_whole_says_none() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let g = steps(0.0, 10.0, 2);
    let zs = steps(0.0, 20.0, 2);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &zs], |c| (c.z > 10.0) as usize, |x| x);
    let mut s = p.study(&[&st, &al]);
    for b in 0..2 {
        for on in [(|x: Vec3| x.x == 0.0) as fn(Vec3) -> bool, |x| x.y == 0.0] {
            s.supports.push((b, Support::Roller { face: name_where(&p.mesh[b], on) }));
        }
    }
    s.supports.push((0, Support::Roller { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
    s.loads = vec![(1, Load::Pressure { face: name_where(&p.mesh[1], |x| x.z == 20.0), p: 7.0 })];
    s.contacts = vec![Contact { bodies: [0, 1], slides: true, mu: None, over: 0.0, crown: None, conductance: None }];
    let c = &run(&s).unwrap().contacts[0];
    assert!(c.need.is_none() && c.worst_need(&|_| true).is_none() && c.corners.iter().all(|k| k.side.is_none()));
}

/// The same press on blocks whose supports shut some slidings: the push across is each block's own support's, not the face's to lose.
#[test]
fn a_sliding_the_supports_stop_is_not_counted() {
    let (st, al) = (lib("steel-s235"), lib("al-6061-t6"));
    let g = steps(0.0, 10.0, 3);
    let p = pieces(vec![boxb([0.0; 3], [10.0, 10.0, 10.0]), boxb([0.0, 0.0, 10.0], [10.0, 10.0, 20.0])], [&g, &g, &steps(0.0, 20.0, 4)], |c| (c.z > 10.0) as usize, |x| x);
    let need = |held: &[fn(Vec3) -> bool]| {
        let mut s = p.study(&[&st, &al]);
        s.supports.push((0, Support::Fixed { face: name_where(&p.mesh[0], |x| x.z == 0.0) }));
        held.iter().for_each(|on| s.supports.push((1, Support::Roller { face: name_where(&p.mesh[1], *on) })));
        let top = name_where(&p.mesh[1], |x| x.z == 20.0);
        s.loads = vec![(1, Load::Pressure { face: top.clone(), p: 7.0 }), (1, Load::Force { face: top, total: Vec3::new(60.0, 25.0, 0.0) })];
        s.contacts = vec![Contact { bodies: [0, 1], slides: false, mu: None, over: 0.0, crown: None, conductance: None }];
        run(&s).unwrap().contacts[0].need
    };
    // The upper block free; held from going along x (it may still go along y, and not turn); held both ways.
    let (free, one, both) = (need(&[]).unwrap(), need(&[|x| x.x == 0.0]).unwrap(), need(&[|x| x.x == 0.0, |x| x.y == 0.0]));
    println!("free {free:.6}, along y alone {one:.9} against {:.9}, held both ways {both:?}", 25.0 / 700.0);
    assert!(free > 0.0928 && (one - 25.0 / 700.0).abs() < 1e-9 && both.is_none());
}
