// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-BRACKET-FACE (SR1505) MEASURE, a test file only (ignored; release): the cost of SR1503's local zone (every
//! element's centroid against every zone node, brute force) on a large held face, against the study's solve time: a T,
//! a 60 x 8 base plate held on its whole 60 x 60 face (y = 0), a 2 mm fin 40 tall pressed 1 kN on its top (y = 48): the
//! fin buckles. The zone search is timed by the same loop `run_buckling_watched` runs (`KINDS_ZC_H` the sizes).
//! `cargo test --release -p fea_core --test sr1505_zone_cost -- --ignored --nocapture`.

mod bench;
use bench::{T, extrude_sized, lines, name_where, s235};
use fea_core::{Load, Study, Support, run_buckling_watched};
use geom_core::Vec3;
use sketch_core::Profile;
use std::time::Instant;

#[test]
#[ignore]
fn sr1505_zone_cost() {
    let mat = s235();
    let hs: Vec<f64> = std::env::var("KINDS_ZC_H").unwrap_or("3,2".into()).split(',').map(|v| v.parse().unwrap()).collect();
    let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 8.0), (31.0, 8.0), (31.0, 48.0), (29.0, 48.0), (29.0, 8.0), (0.0, 8.0)]), holes: vec![] };
    for h in hs {
        let m = extrude_sized(&p, 60.0, h, None);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.y == 0.0) }];
        s.loads = vec![Load::Force { face: name_where(&m, |x| x.y == 48.0), total: Vec3::new(0.0, -1000.0, 0.0) }];
        let t = Instant::now();
        let b = run_buckling_watched(&s, 1, &mut |_| true).unwrap();
        let solve = t.elapsed().as_secs_f64();
        // The zone search alone: the held nodes and the inside edges' nodes, every element's centroid against them.
        let t = Instant::now();
        let nn = m.nodes.len();
        let mut zone = vec![false; nn];
        for i in 0..nn {
            zone[i] = m.nodes[i].y == 0.0;
        }
        for c in fea_core::peak::inside_edges(&m, 180.0 + fea_core::peak::INSIDE_CORNER_DEG) {
            for &i in &c.nodes {
                if i < nn {
                    zone[i] = true;
                }
            }
        }
        let r = fea_core::kinds::LOCAL_ZONE * fea_core::kinds::thickness_of(&m);
        let zn: Vec<Vec3> = (0..nn).filter(|&i| zone[i]).map(|i| m.nodes[i]).collect();
        let inz = m
            .tets
            .iter()
            .filter(|t| {
                let q = (m.nodes[t[0] as usize] + m.nodes[t[1] as usize] + m.nodes[t[2] as usize] + m.nodes[t[3] as usize]) * 0.25;
                zn.iter().any(|&p| (q - p).mag() <= r)
            })
            .count();
        let zs = t.elapsed().as_secs_f64();
        println!(
            "T h {h}: {} DOF, {} elements, {} zone nodes, {inz} zone elements; study {solve:.2} s (factor {:?}, share {:?}); zone search {zs:.3} s = {:.2} % of the study",
            b.dofs,
            m.tets.len(),
            zn.len(),
            b.modes.first().map(|x| x.factor),
            b.modes.first().map(|x| x.share),
            100.0 * zs / solve
        );
    }
}
