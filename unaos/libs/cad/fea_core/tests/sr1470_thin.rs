// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-SCALE SR1470 (C7): THE THIN-PART WORST CASE, measured: the bending plate thinner and thinner (the load scaled by
//! t^3), smoothed aggregation's iterations to the rounding floor (the table at `fea_core::SA_MAX_ITER`). Release only:
//! `THIN_T=2,1.5,1,0.75,0.5 THIN_H=6 cargo test --release -p fea_core --test sr1470_thin -- --ignored --nocapture`.
#[path = "../../../test_fetch.rs"]
mod test_fetch;

mod bench;
use bench::{T, extrude_sized, face_mean, iso_fixture, lines, name_where};
use fea_core::{Load, Precond, Road, Study, Support, run};
use geom_core::Vec3;
use sketch_core::Profile;

#[test]
#[ignore]
fn thin() {
    // A measuring tool, not a check: without what it reads it says so and stops, so that a run of every ignored test shows true reds only.
    if let Some(v) = ["THIN_T", "THIN_H"].into_iter().find(|v| std::env::var(v).is_err()) {
        test_fetch::skipped(&format!("thin: nothing measured, {v} is not set"));
        return;
    }
    let mat = iso_fixture();
    let p = Profile { outer: lines(&[(0.0, 0.0), (120.0, 0.0), (120.0, 60.0), (0.0, 60.0)]), holes: vec![] };
    let ts: Vec<f64> = std::env::var("THIN_T").unwrap().split(',').map(|v| v.parse().unwrap()).collect();
    let h: f64 = std::env::var("THIN_H").unwrap().parse().unwrap();
    for t in ts {
        let m = extrude_sized(&p, t, h, None);
        let tip = name_where(&m, |x| x.x == 120.0);
        let mut s = Study::new(&m, &mat, T);
        s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.x == 0.0) }];
        s.loads = vec![Load::Force { face: tip.clone(), total: Vec3::new(0.0, 0.0, -50.0 * (t / 2.0) * (t / 2.0) * (t / 2.0)) }];
        s.road = Road::Pcg;
        s.precond = Precond::Sa;
        s.sa_max_iter = 5000;
        let tm = std::time::Instant::now();
        match run(&s) {
            Ok(r) => println!("THIN t {t} h {h}: DOF {} {:?} fell_back {} it {} res {:.2e} floor {} tip {:.6} {:.1} s", r.cost.dofs, r.cost.precond, r.cost.fell_back, r.cost.iterations, r.cost.residual, r.cost.floor.map_or(String::from("-"), |f| format!("{:.2} eps", f.backward / f64::EPSILON)), face_mean(&m, &tip, &r).z, tm.elapsed().as_secs_f64()),
            Err(e) => println!("THIN t {t} h {h}: refused {e:?} {:.1} s", tm.elapsed().as_secs_f64()),
        }
    }
}
