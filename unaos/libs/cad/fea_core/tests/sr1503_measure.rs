// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-LOCAL-SHARE (SR1503) MEASURE, a test file only (ignored; release): the share of a buckling mode's strain energy
//! in a zone around the hard-held nodes and the inside edges, for the zone as the product draws it today (the elements
//! touching a zone node: one element wide, so it shrinks with h) and for zones a fixed distance wide (millimetres, and
//! fractions of the bounding diagonal), on three shapes at three meshes each:
//! * the STUB 10 x 10 x 10 clamped at z = 0 and squeezed 0.01 mm at z = 10 (its mode at the clamps' edges, an artefact);
//! * a THIN FLANGE on a thick body (a 10 x 10 body with a 20 x 2 outstand, 40 long, the base fixed, 10 kN down on the
//!   top): the flange's own plate buckle, real, its root an inside corner the whole length;
//! * the FIXED-FREE COLUMN 10 x 10 x 200 under 1 kN (global).
//! `KINDS_LS_CASE` = stub | flange | column; `cargo test --release -p fea_core --test sr1503_measure -- --ignored --nocapture`.

mod bench;
use bench::{T, extrude_sized, lines, name_where, rect, s235};
use fea_core::{Load, Order, Study, Support, constitutive, run_buckling_watched, stiffness};
use geom_core::Vec3;
use sketch_core::Profile;
use std::time::Instant;
use volmesh_core::VolMesh;

fn shares(label: &str, m: &VolMesh, s: &Study, hard: &dyn Fn(Vec3) -> bool) {
    let t = Instant::now();
    let b = match run_buckling_watched(s, 1, &mut |_| true) {
        Ok(b) => b,
        Err(e) => {
            println!("{label}: {e}");
            return;
        }
    };
    let secs = t.elapsed().as_secs_f64();
    let Some(md) = b.modes.first() else {
        println!("{label}: no mode (reversed {}, checked {:?})", b.reversed, b.checked);
        return;
    };
    let d = constitutive(&s235(), None).unwrap().value;
    let nn = m.nodes.len();
    let inside: Vec<usize> = fea_core::peak::inside_edges(m, 180.0 + fea_core::peak::INSIDE_CORNER_DEG).iter().flat_map(|c| c.nodes).filter(|&i| i < nn).collect();
    let hard_n: Vec<usize> = (0..nn).filter(|&i| hard(m.nodes[i])).collect();
    let (lo, hi) = m.nodes.iter().fold((Vec3::new(1e300, 1e300, 1e300), Vec3::new(-1e300, -1e300, -1e300)), |(a, b), p| {
        (Vec3::new(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)), Vec3::new(b.x.max(p.x), b.y.max(p.y), b.z.max(p.z)))
    });
    let diag = (hi - lo).mag();
    let ext = hi - lo;
    let _ = ext;
    let thin = fea_core::kinds::thickness_of(m);
    let touch_h: Vec<bool> = (0..nn).map(|i| hard(m.nodes[i])).collect();
    let mut touch_i = vec![false; nn];
    for &i in &inside {
        touch_i[i] = true;
    }
    // Element energies of the shape (unit; the share is scale-free) and each element's nearest-node distances.
    let mut en = Vec::with_capacity(m.tets.len());
    for (e, tet) in m.tets.iter().enumerate() {
        let c: Vec<Vec3> = tet[..10].iter().map(|&k| m.nodes[k as usize]).collect();
        let ke = stiffness(Order::T10, &c, &d, e, T).unwrap();
        let u: Vec<f64> = tet[..10].iter().flat_map(|&k| [md.shape[k as usize].x, md.shape[k as usize].y, md.shape[k as usize].z]).collect();
        let mut x = 0.0;
        for p in 0..30 {
            let mut row = 0.0;
            for q in 0..30 {
                row += ke.k[p * 30 + q] * u[q];
            }
            x += u[p] * row;
        }
        // The centroid's distance to the nearest zone node; 0 when the element touches one (the product's rule).
        let cen = (c[0] + c[1] + c[2] + c[3]) * 0.25;
        let near = |zone: &[usize]| zone.iter().map(|&j| (cen - m.nodes[j]).mag()).fold(f64::INFINITY, f64::min);
        let touches = |t: &[bool]| tet[..10].iter().any(|&k| t[k as usize]);
        en.push((x, touches(&touch_h), near(&hard_n), touches(&touch_i), near(&inside)));
    }
    let total: f64 = en.iter().map(|e| e.0).sum();
    // SR1506 (b): the mode's extent: the volume carrying the top 90 % of its strain energy (densest elements first).
    let mut dens: Vec<(f64, f64)> = m
        .tets
        .iter()
        .zip(&en)
        .map(|(t, e)| {
            let p = [m.nodes[t[0] as usize], m.nodes[t[1] as usize], m.nodes[t[2] as usize], m.nodes[t[3] as usize]];
            let v = ((p[1] - p[0]).dot((p[2] - p[0]).cross(p[3] - p[0]))).abs() / 6.0;
            (e.0 / v.max(1e-300), v)
        })
        .collect();
    dens.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut acc, mut v90) = (0.0, 0.0);
    for (d, v) in &dens {
        if acc >= 0.9 * total {
            break;
        }
        acc += d * v;
        v90 += v;
    }
    let vol: f64 = dens.iter().map(|x| x.1).sum();
    println!("  EXTENT {label}: top 90 % of the energy in {v90:.1} mm3 = {:.3} of the part; its cube root {:.2} mm", v90 / vol, v90.cbrt());
    // A distance zone holds an element by its centroid (never by touching): mesh-free.
    let share = |r: f64, h: bool, i: bool| {
        en.iter()
            .filter(|e| if r == 0.0 { (h && e.1) || (i && e.3) } else { (h && e.2 <= r) || (i && e.4 <= r) })
            .map(|e| e.0)
            .sum::<f64>()
            / total
    };
    let _ = diag;
    let row = |h: bool, i: bool| {
        let rs = [0.0, 0.2 * thin, 0.3 * thin, 0.4 * thin, 0.5 * thin, 0.7 * thin];
        rs.iter().map(|&r| format!("{:.3}", share(r, h, i))).collect::<Vec<_>>().join(" ")
    };
    println!(
        "{label}: {} DOF, factor {:.4} ({:.1} s), product share {:.3} concentrated {}; diag {:.1} mm; inside nodes {}, hard nodes {}",
        b.dofs,
        md.factor,
        secs,
        md.share,
        md.concentrated,
        diag,
        inside.len(),
        hard_n.len()
    );
    println!("  share at r = [touching, centroid within 0.2 / 0.3 / 0.4 / 0.5 / 0.7 of the principal thickness {thin:.1} mm]:");
    println!("    held + inside: {}", row(true, true));
    println!("    held only:     {}", row(true, false));
    println!("    inside only:   {}", row(false, true));
}

#[test]
#[ignore]
fn sr1503_measure() {
    let mat = s235();
    let cases = std::env::var("KINDS_LS_CASE").unwrap_or("stub,flange,column".into());
    let stub_l: Vec<f64> = std::env::var("KINDS_LS_L").unwrap_or("10".into()).split(',').map(|v| v.parse().unwrap()).collect();
    if cases.contains("stub") {
        for &l in &stub_l {
            for h in [5.0, 3.5, 2.5] {
                let m = extrude_sized(&rect(10.0, 10.0), l, h, None);
                let mut s = Study::new(&m, &mat, T);
                s.supports = vec![
                    Support::Fixed { face: name_where(&m, |x| x.z == 0.0) },
                    Support::Moved { face: name_where(&m, move |x| x.z == l), by: Vec3::new(0.0, 0.0, -0.01) },
                ];
                shares(&format!("stub L {l} h {h}"), &m, &s, &move |p| p.z == 0.0 || p.z == l);
            }
        }
    }
    if cases.contains("flange") {
        let p = Profile { outer: lines(&[(0.0, 0.0), (10.0, 0.0), (10.0, 4.0), (30.0, 4.0), (30.0, 6.0), (10.0, 6.0), (10.0, 10.0), (0.0, 10.0)]), holes: vec![] };
        let fh: Vec<f64> = std::env::var("KINDS_LS_FH").unwrap_or("2.5,2,1.5".into()).split(',').map(|v| v.parse().unwrap()).collect();
        for h in fh {
            let m = extrude_sized(&p, 40.0, h, None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 40.0), total: Vec3::new(0.0, 0.0, -10000.0) }];
            shares(&format!("flange h {h}"), &m, &s, &|p| p.z == 0.0);
        }
    }
    if cases.contains("tee") {
        // SR1505's T: a 60 x 8 base held on its 60 x 60 face, a 2 mm fin 40 tall pressed 1 kN: the fin buckles (real).
        let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 8.0), (31.0, 8.0), (31.0, 48.0), (29.0, 48.0), (29.0, 8.0), (0.0, 8.0)]), holes: vec![] };
        let th: Vec<f64> = std::env::var("KINDS_LS_TH").unwrap_or("4,3,2".into()).split(',').map(|v| v.parse().unwrap()).collect();
        for h in th {
            let m = extrude_sized(&p, 60.0, h, None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.y == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(&m, |x| x.y == 48.0), total: Vec3::new(0.0, -1000.0, 0.0) }];
            shares(&format!("tee h {h}"), &m, &s, &|p| p.y == 0.0);
        }
    }
    if cases.contains("column") {
        for h in [10.0, 7.0, 5.0] {
            let m = extrude_sized(&rect(10.0, 10.0), 200.0, h, None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 200.0), total: Vec3::new(0.0, 0.0, -1000.0) }];
            shares(&format!("column h {h}"), &m, &s, &|p| p.z == 0.0);
        }
    }
}
