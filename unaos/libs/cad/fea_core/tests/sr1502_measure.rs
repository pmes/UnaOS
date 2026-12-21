// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-NO-BUCKLE (SR1502) DESIGN MEASURE, a test file only (ignored; release): what certifies "it does not buckle under
//! these loads" cheaply. The pencil is (Kg, K), K positive definite on the free rows: K + σ Kg = K^½ (I + σ K^-½ Kg
//! K^-½) K^½, so its negative eigenvalues count the buckling factors under σ (Sylvester). ONE envelope Cholesky of
//! Kc + σ Kgc at σ = FACTOR_MAX that succeeds says no factor of the loads as applied lies in (0, σ]; one that refuses a
//! pivot says one does. Bisecting σ on that verdict brackets the first factor, checked here against the product's
//! LOBPCG. `KINDS_NB_CASE` = rod | strip | column (comma separated), `KINDS_NB_H` the sizes.
//! `cargo test --release -p fea_core --test sr1502_measure -- --ignored --nocapture`.
//!
//! Kc and Kgc are built here the prototype's way (tests/sr1491_kinds.rs: K and Kg from triplets, the held rows and
//! columns dropped, a held diagonal the mean of K's), Kg from the product's own static displacement (`fea_core::run`).

mod bench;
use bench::{T, extrude_sized, name_where, rect, s235};
use fea_core::{Load, Order, Study, Support, assemble, constitutive, run, run_buckling_watched};
use geom_core::Vec3;
use geom_core::linalg::{EnvelopeFactor, SolveRefusal, SymCsr};
use std::time::Instant;
use volmesh_core::VolMesh;

const FACTOR_MAX: f64 = 1e6;

fn geometric(m: &VolMesh, u: &[Vec3]) -> SymCsr {
    let d = constitutive(&s235(), None).unwrap().value;
    let mut t = Vec::with_capacity(m.tets.len() * 165);
    for (e, tet) in m.tets.iter().enumerate() {
        let mut c = [Vec3::ZERO; 10];
        for (k, &nd) in tet[..10].iter().enumerate() {
            c[k] = m.nodes[nd as usize];
        }
        let ue: Vec<f64> = tet[..10].iter().flat_map(|&n| [u[n as usize].x, u[n as usize].y, u[n as usize].z]).collect();
        let mut s = [[0.0f64; 10]; 10];
        for (q, (p, w)) in fea_core::quad::TET5.points.iter().enumerate() {
            let bm = fea_core::b_matrix(Order::T10, &c, [p[1], p[2], p[3]], e, q).unwrap();
            let mut eps = [0.0; 6];
            for r in 0..6 {
                eps[r] = (0..30).map(|k| bm.b[r][k] * ue[k]).sum();
            }
            let mut sig = [0.0; 6];
            for r in 0..6 {
                sig[r] = (0..6).map(|k| d[r][k] * eps[k]).sum();
            }
            let st = [[sig[0], sig[5], sig[4]], [sig[5], sig[1], sig[3]], [sig[4], sig[3], sig[2]]];
            let g: Vec<[f64; 3]> = (0..10).map(|k| [bm.b[0][3 * k], bm.b[1][3 * k + 1], bm.b[2][3 * k + 2]]).collect();
            let dv = w * bm.det_j / 6.0;
            for a in 0..10 {
                for b in 0..10 {
                    let mut v = 0.0;
                    for i in 0..3 {
                        for jj in 0..3 {
                            v += g[a][i] * st[i][jj] * g[b][jj];
                        }
                    }
                    s[a][b] += dv * v;
                }
            }
        }
        for a in 0..10 {
            for b in 0..10 {
                for i in 0..3 {
                    let (r, cc) = (3 * tet[a] as usize + i, 3 * tet[b] as usize + i);
                    if r <= cc {
                        t.push((r, cc, s[a][b]));
                    }
                }
            }
        }
    }
    SymCsr::from_triplets(3 * m.nodes.len(), &t, usize::MAX).unwrap()
}

fn held_out(a: &SymCsr, held: &[bool], diag: f64) -> SymCsr {
    let n = a.n();
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (vec![], vec![]);
    for r in 0..n {
        let (c, v) = a.row(r);
        if held[r] {
            col.push(r);
            val.push(diag);
        } else {
            for (&j, &w) in c.iter().zip(v) {
                if !held[j] {
                    col.push(j);
                    val.push(w);
                }
            }
        }
        rs[r + 1] = col.len();
    }
    SymCsr::from_parts(n, rs, col, val).unwrap()
}

/// Kc + σ Kgc (Kgc's pattern inside Kc's).
fn shifted(kc: &SymCsr, kg: &SymCsr, sigma: f64) -> SymCsr {
    let n = kc.n();
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (Vec::with_capacity(kc.nnz()), Vec::with_capacity(kc.nnz()));
    for r in 0..n {
        let (kcol, kval) = kc.row(r);
        let (gcol, gval) = kg.row(r);
        let mut j = 0;
        for (&c, &v) in kcol.iter().zip(kval) {
            while j < gcol.len() && gcol[j] < c {
                j += 1;
            }
            let add = if j < gcol.len() && gcol[j] == c { gval[j] } else { 0.0 };
            col.push(c);
            val.push(v + sigma * add);
        }
        rs[r + 1] = col.len();
    }
    SymCsr::from_parts(n, rs, col, val).unwrap()
}

/// The verdict at σ: Ok(()) positive definite, Err(pivot row, value).
fn verdict(kc: &SymCsr, kg: &SymCsr, sigma: f64) -> Result<(), (usize, f64)> {
    match EnvelopeFactor::factor(&shifted(kc, kg, sigma), usize::MAX) {
        Ok(_) => Ok(()),
        Err(SolveRefusal::NotPositiveDefinite { pivot, value }) => Err((pivot, value)),
        Err(e) => panic!("{e:?}"),
    }
}

fn case(label: &str, m: &VolMesh, s: &Study, held: &[bool], product: bool) {
    let t0 = Instant::now();
    let r = run(s).unwrap();
    let t_static = t0.elapsed().as_secs_f64();
    let n = 3 * m.nodes.len();
    let cells: Vec<usize> = m.tets.iter().flat_map(|t| t[..10].iter().map(|&x| x as usize)).collect();
    let k = assemble(Order::T10, &m.nodes, &cells, &constitutive(&s235(), None).unwrap(), T, usize::MAX).unwrap().k;
    let dmean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let kc = held_out(&k, held, dmean);
    drop(k);
    let kg = held_out(&geometric(m, &r.displacement), held, 0.0);
    let plan = EnvelopeFactor::plan(&shifted(&kc, &kg, FACTOR_MAX), usize::MAX).unwrap();
    let t1 = Instant::now();
    let v = verdict(&kc, &kg, FACTOR_MAX);
    let t_fac = t1.elapsed().as_secs_f64();
    println!(
        "{label}: {n} DOF; static {t_static:.2} s; envelope profile {} flops {:.2e} bytes {}; K + 1e6 Kg: {} ({t_fac:.2} s)",
        plan.profile,
        plan.flops,
        plan.bytes,
        match v {
            Ok(()) => String::from("POSITIVE DEFINITE: no factor in (0, 1e6]"),
            Err((p, d)) => format!("pivot {d:.3e} at row {p}: a factor in (0, 1e6]"),
        }
    );
    // The same verdict with a margin on the diagonal: K + σ Kg - τ diag(K), τ = 1e-8 (a rounding allowance far past the
    // factor's own backward error at these widths).
    let dk: Vec<f64> = (0..n).map(|i| kc.row(i).1[0]).collect();
    let mut a = shifted(&kc, &kg, FACTOR_MAX);
    {
        let (rs, cols, vals) = (0..n).map(|i| a.row(i)).fold((vec![0usize], vec![], vec![]), |(mut rs, mut cs, mut vs), (c, v)| {
            cs.extend_from_slice(c);
            vs.extend_from_slice(v);
            rs.push(cs.len());
            (rs, cs, vs)
        });
        let mut vals = vals;
        for i in 0..n {
            vals[rs[i]] -= 1e-8 * dk[i];
        }
        a = SymCsr::from_parts(n, rs, cols, vals).unwrap();
    }
    println!("  with the 1e-8 diagonal margin: {}", if EnvelopeFactor::factor(&a, usize::MAX).is_ok() { "positive definite" } else { "refused" });
    // A sweep of σ.
    let sweep: Vec<String> = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6]
        .iter()
        .map(|&s| format!("{s:.0e} {}", if verdict(&kc, &kg, s).is_ok() { "pd" } else { "NOT" }))
        .collect();
    println!("  sweep: {sweep:?}");
    if v.is_err() {
        // Bisect on log σ for the first factor.
        let (mut lo, mut hi) = (1e-6f64, FACTOR_MAX);
        while verdict(&kc, &kg, lo).is_err() {
            lo *= 1e-3;
        }
        let mut steps = 0;
        while hi / lo > 1.0 + 1e-6 {
            let mid = (lo * hi).sqrt();
            if verdict(&kc, &kg, mid).is_ok() {
                lo = mid;
            } else {
                hi = mid;
            }
            steps += 1;
        }
        println!("  the first factor bracketed in [{lo:.6}, {hi:.6}] by {steps} factors");
    }
    if product {
        let t2 = Instant::now();
        match run_buckling_watched(s, 1, &mut |_| true) {
            Ok(b) => println!(
                "  product LOBPCG: {} iterations {:.2} s; factors {:?} local {:?} reversed {}",
                b.iterations,
                t2.elapsed().as_secs_f64(),
                b.modes.iter().map(|x| x.factor).collect::<Vec<_>>(),
                b.modes.iter().map(|x| x.concentrated).collect::<Vec<_>>(),
                b.reversed
            ),
            Err(e) => println!("  product LOBPCG: {e} ({:.2} s)", t2.elapsed().as_secs_f64()),
        }
    }
}

#[test]
#[ignore]
fn sr1502_measure() {
    let mat = s235();
    let cases = std::env::var("KINDS_NB_CASE").unwrap_or("rod,strip,column".into());
    let hs: Vec<f64> = std::env::var("KINDS_NB_H").unwrap_or("10,7,5".into()).split(',').map(|v| v.parse().unwrap()).collect();
    let product = std::env::var("KINDS_NB_PRODUCT").is_ok();
    for &h in &hs {
        if cases.contains("rod") {
            // The rod 10 x 10 x 100 pulled 0.05 mm between held ends (kinds_buckling.rs).
            let m = extrude_sized(&rect(10.0, 10.0), 100.0, h, None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![
                Support::Fixed { face: name_where(&m, |x| x.z == 0.0) },
                Support::Moved { face: name_where(&m, |x| x.z == 100.0), by: Vec3::new(0.0, 0.0, 0.05) },
            ];
            let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].z == 0.0 || m.nodes[r / 3].z == 100.0).collect();
            case(&format!("pulled rod h {h}"), &m, &s, &held, product);
        }
        if cases.contains("strip") {
            // A thin cantilever strip 2 x 20 x 200 (z = 0 clamped) under 100 N along -y at its tip: tension above,
            // compression below; lateral-torsional buckling P = 4.013 sqrt(E I G J) / L^2.
            let m = extrude_sized(&rect(2.0, 20.0), 200.0, h.min(2.0), None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 200.0), total: Vec3::new(0.0, -100.0, 0.0) }];
            let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].z == 0.0).collect();
            let (e, g): (f64, f64) = (210000.0, 210000.0 / 2.6);
            let (i, j): (f64, f64) = (20.0 * 8.0 / 12.0, 20.0 * 8.0 / 3.0 * (1.0 - 0.63 * 2.0 / 20.0));
            println!("strip: lateral-torsional 4.013 sqrt(E I G J) / L^2 = {:.3} times 100 N", 4.013 * (e * i * g * j).sqrt() / 40000.0 / 100.0);
            case(&format!("cantilever strip h {}", h.min(2.0)), &m, &s, &held, product);
        }
        if cases.contains("column") {
            // The fixed-free column 10 x 10 x 200 under 1 kN (kinds_buckling.rs: 10.81 at h 5).
            let m = extrude_sized(&rect(10.0, 10.0), 200.0, h, None);
            let mut s = Study::new(&m, &mat, T);
            s.supports = vec![Support::Fixed { face: name_where(&m, |x| x.z == 0.0) }];
            s.loads = vec![Load::Force { face: name_where(&m, |x| x.z == 200.0), total: Vec3::new(0.0, 0.0, -1000.0) }];
            let held: Vec<bool> = (0..3 * m.nodes.len()).map(|r| m.nodes[r / 3].z == 0.0).collect();
            case(&format!("fixed-free column h {h}"), &m, &s, &held, product);
        }
    }
}
