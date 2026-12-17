// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS-PROFILE (SR1501): THE PRODUCT'S STAGES AGAINST THE PROTOTYPE'S, the slow measure (ignored; release), one
//! size at a time: `KINDS_PROF_H=2.5:5,1.3:8 cargo test --release -p fea_core --test sr1501_profile -- --ignored
//! --nocapture`, `KINDS_PROF_WHAT` = product | inner | buckling (comma separated; default product,inner).
//!
//! * product: `run_modal_watched` (6 modes) on the lug of tests/sr1495_cost.rs, its stages timed from the watch
//!   callback's boundaries (the assembly; the mass, the eliminations and the free motions; smoothed aggregation, the
//!   norms and the start block; each LOBPCG step; the results), and the BITS of the answer hashed (every λ, Hz, η,
//!   shape value and effective mass): the hash is the bit-identity witness of every change SR1501 makes.
//! * buckling: `run_buckling_watched` (1 mode, 10 kN along +x on x = 0) timed whole, its answer's bits hashed.
//! * inner: the prototype's own matrices (tests/sr1491_kinds.rs: K held out, the scalar mass) at the product's material
//!   (steel-s235), and on them, with every product timed by its closure: geom_core's `lobpcg_watched` (the product's
//!   algorithm), and the prototype's LOBPCG under its own stop (relative residual 1e-6 or η per column) and under the
//!   product's (η 1e-12 on every asked pair). Beside them, one K product, one scalar-pattern M product and one M product
//!   on K's block pattern (the shape `solve::constrained` gives a node-scalar matrix), each timed over 20 calls.

mod bench;
use bench::{T, circle, extrude_sized, lines, name_where, s235};
use fea_core::{Load, Order, Study, Support, assemble, constitutive, run_buckling_watched, run_modal_watched};
use geom_core::Vec3;
use geom_core::linalg::lobpcg::{LOBPCG_ETA, LOBPCG_MAX_ITER, Pencil, lobpcg_watched};
use geom_core::linalg::sa::Sa;
use geom_core::linalg::{SplitMix64, SymCsr, jacobi_sym, norm_inf};
use sketch_core::Profile;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Instant;
use volmesh_core::VolMesh;

struct Counting;
static CUR: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
// SAFETY: forwards to the system allocator unchanged; the counters are relaxed atomics read only by this test.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let c = CUR.fetch_add(l.size(), Relaxed) + l.size();
            PEAK.fetch_max(c, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CUR.fetch_sub(l.size(), Relaxed);
    }
}
#[global_allocator]
static A: Counting = Counting;

/// FNV-1a over the bits of every value given: the bit-identity witness.
fn fnv(vals: impl Iterator<Item = f64>) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for v in vals {
        for b in v.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

fn lug(h: f64, q: u32) -> VolMesh {
    let p = Profile { outer: lines(&[(0.0, 0.0), (60.0, 0.0), (60.0, 20.0), (0.0, 20.0)]), holes: vec![circle(10.0, 10.0, 5.0, -2.0 * std::f64::consts::PI, 4)] };
    extrude_sized(&p, 10.0, h, Some(q))
}

fn product(m: &VolMesh, h: f64, q: u32) {
    let mat = s235();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t0 = Instant::now();
    // Boundaries: the last Assembling call, the first Modes { 0 } (before SA), the second (LOBPCG's step 0), each step.
    let mut last_asm = 0.0f64;
    let mut modes0: Vec<f64> = vec![];
    let mut steps: Vec<f64> = vec![];
    let r = run_modal_watched(&s, 6, &mut |p| {
        let t = t0.elapsed().as_secs_f64();
        match p.stage {
            fea_core::Stage::Assembling => last_asm = t,
            fea_core::Stage::Modes { step } => {
                if step == 0 && modes0.len() < 2 {
                    modes0.push(t);
                } else {
                    steps.push(t);
                }
            }
            _ => {}
        }
        true
    })
    .unwrap();
    let total = t0.elapsed().as_secs_f64();
    let peak = PEAK.load(Relaxed) - base;
    let (setup_end, lob0) = (modes0[0], modes0[1]);
    let last = *steps.last().unwrap_or(&lob0);
    let bits = fnv(r.modes.iter().flat_map(|x| {
        let mut v = vec![x.lambda, x.hz, x.eta, x.mass[0], x.mass[1], x.mass[2]];
        v.extend(x.shape.iter().flat_map(|s| [s.x, s.y, s.z]));
        v
    }));
    println!(
        "PRODUCT lug h {h} q {q}: {} DOF; assembly {:.2} s; mass + eliminations + free motions {:.2} s; SA + norms + start {:.2} s; \
         LOBPCG {} steps: to the last watch {:.2} s ({:.3} s/step); the last step, the fresh check and the results {:.2} s; total {total:.2} s; \
         stated {} B counted {peak} B ({:+.2} %); Hz {:?}; bits {bits:016x}",
        r.dofs,
        last_asm,
        setup_end - last_asm,
        lob0 - setup_end,
        r.iterations,
        last - lob0,
        if r.iterations > 1 { (last - lob0) / (r.iterations - 1) as f64 } else { 0.0 },
        total - last,
        r.bytes,
        100.0 * (r.bytes as f64 - peak as f64) / peak as f64,
        r.modes.iter().map(|x| (x.hz * 10.0).round() / 10.0).collect::<Vec<_>>()
    );
}

fn buckling(m: &VolMesh, h: f64, q: u32) {
    let mat = s235();
    let mut s = Study::new(m, &mat, T);
    s.supports = vec![Support::Fixed { face: name_where(m, |x| x.x == 60.0) }];
    s.loads = vec![Load::Force { face: name_where(m, |x| x.x == 0.0), total: Vec3::new(10000.0, 0.0, 0.0) }];
    let base = CUR.load(Relaxed);
    PEAK.store(base, Relaxed);
    let t0 = Instant::now();
    let r = run_buckling_watched(&s, 1, &mut |_| true).unwrap();
    let secs = t0.elapsed().as_secs_f64();
    let peak = PEAK.load(Relaxed) - base;
    let bits = fnv(r.modes.iter().flat_map(|x| {
        let mut v = vec![x.factor, x.eta, x.share];
        v.extend(x.shape.iter().flat_map(|s| [s.x, s.y, s.z]));
        v
    }));
    println!(
        "BUCKLING lug h {h} q {q}: {} DOF, {} iterations, {secs:.2} s; stated {} B counted {peak} B ({:+.2} %); factors {:?}; bits {bits:016x}",
        r.dofs,
        r.iterations,
        r.bytes,
        100.0 * (r.bytes as f64 - peak as f64) / peak as f64,
        r.modes.iter().map(|x| x.factor).collect::<Vec<_>>()
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// INNER: the prototype's matrices (tests/sr1491_kinds.rs `mass`, `held_out`), at steel-s235.
// ---------------------------------------------------------------------------------------------------------------------

fn mass(m: &VolMesh, rho: f64) -> SymCsr {
    let mut t = Vec::with_capacity(m.tets.len() * 165);
    for tet in &m.tets {
        let mut c = [Vec3::ZERO; 10];
        for (k, &nd) in tet[..10].iter().enumerate() {
            c[k] = m.nodes[nd as usize];
        }
        let mut s = [[0.0f64; 10]; 10];
        for (p, w) in fea_core::quad::TET11.points {
            let sh = fea_core::shape(Order::T10, [p[1], p[2], p[3]]);
            let j = fea_core::jacobian(&c, &sh.dn).determinant();
            for a in 0..10 {
                for b in 0..10 {
                    s[a][b] += rho * w * j / 6.0 * sh.n[a] * sh.n[b];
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

/// `mm` on `kc`'s pattern, the missing entries explicit zeros: the shape a node-scalar matrix takes through
/// `solve::constrained`'s 3 x 3 block walk.
fn on_pattern(kc: &SymCsr, mm: &SymCsr) -> SymCsr {
    let n = kc.n();
    let mut rs = vec![0usize; n + 1];
    let (mut col, mut val) = (Vec::with_capacity(kc.nnz()), Vec::with_capacity(kc.nnz()));
    for r in 0..n {
        let (kcol, _) = kc.row(r);
        let (mcol, mval) = mm.row(r);
        let mut j = 0;
        for &c in kcol {
            while j < mcol.len() && mcol[j] < c {
                j += 1;
            }
            col.push(c);
            val.push(if j < mcol.len() && mcol[j] == c { mval[j] } else { 0.0 });
        }
        rs[r + 1] = col.len();
    }
    SymCsr::from_parts(n, rs, col, val).unwrap()
}

thread_local! {
    static TA: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TB: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TT: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TP: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TO: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TG: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TJ: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
    static TC: Cell<(f64, usize)> = const { Cell::new((0.0, 0)) };
}

type Slot = std::thread::LocalKey<Cell<(f64, usize)>>;

fn timed<R>(k: &'static Slot, f: impl FnOnce() -> R) -> R {
    let t = Instant::now();
    let r = f();
    let d = t.elapsed().as_secs_f64();
    k.with(|c| {
        let (s, n) = c.get();
        c.set((s + d, n + 1));
    });
    r
}

fn reset() {
    for k in [&TA, &TB, &TT, &TP, &TO, &TG, &TJ, &TC] {
        k.with(|c| c.set((0.0, 0)));
    }
}

fn get(k: &'static Slot) -> (f64, usize) {
    k.with(|c| c.get())
}

/// The products' share of a run: K, M, the V-cycles, the projection; and the prototype's own stages where it has them.
fn stages(label: &str, total: f64, its: usize) {
    let (a, b, t, p, o, g, j, c) = (get(&TA), get(&TB), get(&TT), get(&TP), get(&TO), get(&TG), get(&TJ), get(&TC));
    let rest = total - a.0 - b.0 - t.0 - p.0;
    println!(
        "  {label}: {its} steps, {total:.2} s ({:.3} s/step): K products {} {:.2} s; M products {} {:.2} s; V-cycles {} {:.2} s; projection {} {:.2} s; \
         the rest {rest:.2} s ({:.3} s/step){}",
        total / its as f64,
        a.1,
        a.0,
        b.1,
        b.0,
        t.1,
        t.0,
        p.1,
        p.0,
        rest / its as f64,
        if o.1 > 0 {
            format!("; of which (products inside excluded where nested) orthogonalisation {:.2} s, Gram {:.2} s, the dense eigenproblem {:.3} s, the combination and its copies {:.2} s", o.0, g.0, j.0, c.0)
        } else {
            String::new()
        }
    );
}

#[derive(Clone)]
struct Col {
    v: Vec<f64>,
    av: Vec<f64>,
    bv: Vec<f64>,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn axpy(y: &mut [f64], c: f64, x: &[f64]) {
    for i in 0..y.len() {
        y[i] += c * x[i];
    }
}

/// The prototype's LOBPCG (tests/sr1491_kinds.rs `lobpcg`), stages timed; `rel_tol` its relative-residual stop (0 for
/// none), `eta_tol` its η stop, either per column.
#[allow(clippy::too_many_arguments)]
fn proto(
    n: usize,
    a: &dyn Fn(&[f64], &mut [f64]),
    b: &dyn Fn(&[f64], &mut [f64]),
    t: &mut dyn FnMut(&[f64], &mut [f64]),
    proj: &dyn Fn(&mut [f64]),
    nev: usize,
    m: usize,
    rel_tol: f64,
    eta_tol: f64,
    na: f64,
    nb: f64,
) -> (Vec<f64>, usize, usize, Vec<f64>) {
    let ninf = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    let image = |v: Vec<f64>| {
        let mut av = vec![0.0; n];
        let mut bv = vec![0.0; n];
        a(&v, &mut av);
        b(&v, &mut bv);
        Col { v, av, bv }
    };
    let mut rng = SplitMix64::new(0x5EED_1491);
    let mut x: Vec<Col> = (0..m)
        .map(|_| {
            let mut v: Vec<f64> = (0..n).map(|_| rng.next_f64() - 0.5).collect();
            proj(&mut v);
            image(v)
        })
        .collect();
    let mut p: Vec<Col> = vec![];
    let mut vals = vec![0.0; m];
    let mut iters = LOBPCG_MAX_ITER;
    let mut recomputed = 0usize;
    for it in 0..LOBPCG_MAX_ITER {
        let mut s: Vec<Col> = x.clone();
        if it > 0 {
            for j in 0..x.len() {
                let mut r = x[j].av.clone();
                axpy(&mut r, -vals[j], &x[j].bv);
                let mut w = vec![0.0; n];
                t(&r, &mut w);
                proj(&mut w);
                s.push(image(w));
            }
            s.extend(p.iter().cloned());
        }
        let first = x.len();
        let inner = get(&TA).0 + get(&TB).0;
        let (q, qx) = timed(&TO, || {
            let mut q: Vec<Col> = vec![];
            let mut qx = 0;
            for (j, mut c) in s.into_iter().enumerate() {
                let n0 = dot(&c.v, &c.bv).max(0.0).sqrt();
                if n0 == 0.0 {
                    continue;
                }
                for _pass in 0..2 {
                    for qi in &q {
                        let h = dot(&c.v, &qi.bv);
                        axpy(&mut c.v, -h, &qi.v);
                        axpy(&mut c.av, -h, &qi.av);
                        axpy(&mut c.bv, -h, &qi.bv);
                    }
                }
                let mut nn = dot(&c.v, &c.bv).max(0.0).sqrt();
                if nn > 1e-8 * n0 && nn < 0.5 * n0 {
                    a(&c.v, &mut c.av);
                    b(&c.v, &mut c.bv);
                    recomputed += 1;
                    nn = dot(&c.v, &c.bv).max(0.0).sqrt();
                }
                if nn > 1e-8 * n0 {
                    for w in [&mut c.v, &mut c.av, &mut c.bv] {
                        w.iter_mut().for_each(|x| *x /= nn);
                    }
                    q.push(c);
                    if j < first {
                        qx += 1;
                    }
                }
            }
            (q, qx)
        });
        // The orthogonalisation's own time, the recomputed images' products taken out.
        let nested = get(&TA).0 + get(&TB).0 - inner;
        TO.with(|c| {
            let (s0, k0) = c.get();
            c.set((s0 - nested, k0));
        });
        let k = q.len();
        let ga = timed(&TG, || {
            let mut ga = vec![0.0; k * k];
            for i in 0..k {
                for j in i..k {
                    let va = 0.5 * (dot(&q[i].v, &q[j].av) + dot(&q[j].v, &q[i].av));
                    ga[i * k + j] = va;
                    ga[j * k + i] = va;
                }
            }
            ga
        });
        let (lv, vecs) = timed(&TJ, || jacobi_sym(&ga, k));
        let take = m.min(k);
        let (nx, np) = timed(&TC, || {
            let zero = || Col { v: vec![0.0; n], av: vec![0.0; n], bv: vec![0.0; n] };
            let mut nx: Vec<Col> = (0..take).map(|_| zero()).collect();
            let mut np: Vec<Col> = (0..take).map(|_| zero()).collect();
            for c in 0..take {
                for j in 0..k {
                    let coef = vecs[j * k + c];
                    axpy(&mut nx[c].v, coef, &q[j].v);
                    axpy(&mut nx[c].av, coef, &q[j].av);
                    axpy(&mut nx[c].bv, coef, &q[j].bv);
                    if j >= qx {
                        axpy(&mut np[c].v, coef, &q[j].v);
                        axpy(&mut np[c].av, coef, &q[j].av);
                        axpy(&mut np[c].bv, coef, &q[j].bv);
                    }
                }
            }
            (nx, np)
        });
        x = nx;
        p = if it > 0 { np } else { vec![] };
        vals = lv[..take].to_vec();
        let mut done = 0;
        for j in 0..nev {
            let mut r = x[j].av.clone();
            axpy(&mut r, -vals[j], &x[j].bv);
            let scale = dot(&x[j].av, &x[j].av).sqrt() + vals[j].abs() * dot(&x[j].bv, &x[j].bv).sqrt();
            let resid = dot(&r, &r).sqrt() / scale.max(f64::MIN_POSITIVE);
            let eta = ninf(&r) / ((na + vals[j].abs() * nb) * ninf(&x[j].v));
            if resid <= rel_tol || eta <= eta_tol {
                done += 1;
            }
        }
        if done == nev {
            iters = it + 1;
            break;
        }
    }
    // η of record, from fresh products.
    let mut eta = vec![0.0; nev];
    for j in 0..nev {
        let c = image(x[j].v.clone());
        let mut r = c.av.clone();
        axpy(&mut r, -vals[j], &c.bv);
        eta[j] = ninf(&r) / ((na + vals[j].abs() * nb) * ninf(&x[j].v));
    }
    (vals[..nev].to_vec(), iters, recomputed, eta)
}

fn hz(l: f64) -> f64 {
    l.max(0.0).sqrt() / (2.0 * std::f64::consts::PI)
}

fn inner(m: &VolMesh, h: f64, q: u32) {
    let mat = s235();
    let rho = mat.density().unwrap().value;
    let n = 3 * m.nodes.len();
    let cells: Vec<usize> = m.tets.iter().flat_map(|t| t[..10].iter().map(|&x| x as usize)).collect();
    let held: Vec<bool> = (0..n).map(|r| m.nodes[r / 3].x == 60.0).collect();
    let t0 = Instant::now();
    let k = assemble(Order::T10, &m.nodes, &cells, &constitutive(&mat, None).unwrap(), T, usize::MAX).unwrap().k;
    let dmean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let kc = held_out(&k, &held, dmean);
    drop(k);
    let mm0 = mass(m, rho);
    let mm = held_out(&mm0, &held, 0.0);
    drop(mm0);
    let t_asm = t0.elapsed().as_secs_f64();
    let mblock = on_pattern(&kc, &mm);
    let x: Vec<f64> = {
        let mut r = SplitMix64::new(7);
        (0..n).map(|_| r.next_f64() - 0.5).collect()
    };
    let mut y = vec![0.0; n];
    let per = |a: &SymCsr, y: &mut [f64]| {
        let t = Instant::now();
        for _ in 0..20 {
            a.mul(&x, y).unwrap();
        }
        t.elapsed().as_secs_f64() / 20.0 * 1e3
    };
    let (tk, tm, tmb) = (per(&kc, &mut y), per(&mm, &mut y), per(&mblock, &mut y));
    let mut ym = vec![0.0; n];
    mm.mul(&x, &mut ym).unwrap();
    mblock.mul(&x, &mut y).unwrap();
    let same = ym.iter().zip(&y).all(|(a, b)| a.to_bits() == b.to_bits());
    println!(
        "INNER lug h {h} q {q}: {n} DOF; K + M (prototype matrices) {t_asm:.2} s; nnz Kc {} M (scalar) {} M (block pattern) {}; one product: Kc {tk:.1} ms, M scalar {tm:.1} ms, M block {tmb:.1} ms; scalar and block products bit-identical on a random x: {same}",
        kc.nnz(),
        mm.nnz(),
        mblock.nnz()
    );
    drop(mblock);
    let c = m.nodes.iter().fold(Vec3::ZERO, |a, &p| a + p) * (1.0 / m.nodes.len() as f64);
    let null = |rr: usize, col: usize| -> f64 {
        if held[rr] {
            return 0.0;
        }
        let p = m.nodes[rr / 3] - c;
        [[1.0, 0.0, 0.0, 0.0, p.z, -p.y], [0.0, 1.0, 0.0, -p.z, 0.0, p.x], [0.0, 0.0, 1.0, p.y, -p.x, 0.0]][rr % 3][col]
    };
    let ts = Instant::now();
    let mut sa = Sa::build_watched(&kc, &null, &held, usize::MAX, &mut || true).unwrap();
    println!("  SA {:.2} s; levels {:?}", ts.elapsed().as_secs_f64(), sa.levels);
    let (na, nb) = (norm_inf(&kc, &mut vec![0.0; n]), norm_inf(&mm, &mut vec![0.0; n]));
    let a = |x: &[f64], y: &mut [f64]| timed(&TA, || kc.mul(x, y).unwrap());
    let b = |x: &[f64], y: &mut [f64]| timed(&TB, || mm.mul(x, y).unwrap());
    let proj = |v: &mut [f64]| {
        timed(&TP, || {
            for i in 0..v.len() {
                if held[i] {
                    v[i] = 0.0;
                }
            }
        })
    };
    // The product's algorithm.
    reset();
    let t1 = Instant::now();
    let e = {
        let mut t = |r: &[f64], z: &mut [f64]| timed(&TT, || sa.apply(&kc, r, z));
        let p = Pencil { n, a: &a, b: &b, a_inf: na, b_inf: nb };
        lobpcg_watched(&p, &mut t, &proj, 6, 10, LOBPCG_ETA, LOBPCG_MAX_ITER, usize::MAX, &mut |_, _| true).unwrap()
    };
    let tl = t1.elapsed().as_secs_f64();
    stages("geom_core lobpcg_watched (the product's algorithm)", tl, e.iterations);
    println!(
        "    products beyond the 10 + 10 per step and the start's: {} K; Hz {:?}; eta {:?}",
        get(&TA).1 as i64 - 10 * e.iterations as i64,
        e.values.iter().map(|&l| format!("{:.4}", hz(l))).collect::<Vec<_>>(),
        e.eta.iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>()
    );
    for (label, rel, eta) in [("prototype, its own stop (relative residual 1e-6 or eta 1e-12, per column)", 1e-6, 1e-12), ("prototype, the product's stop (eta 1e-12 on every asked pair)", 0.0, LOBPCG_ETA)] {
        reset();
        let t2 = Instant::now();
        let (vals, its, rec, eta_rec) = {
            let mut t = |r: &[f64], z: &mut [f64]| timed(&TT, || sa.apply(&kc, r, z));
            proto(n, &a, &b, &mut t, &proj, 6, 10, rel, eta, na, nb)
        };
        stages(label, t2.elapsed().as_secs_f64(), its);
        println!(
            "    recomputed images {rec}; Hz {:?}; eta of record {:?}",
            vals.iter().map(|&l| format!("{:.4}", hz(l))).collect::<Vec<_>>(),
            eta_rec.iter().map(|v| format!("{v:.0e}")).collect::<Vec<_>>()
        );
    }
}

#[test]
#[ignore]
fn sr1501_profile() {
    let sizes: Vec<(f64, u32)> = std::env::var("KINDS_PROF_H")
        .unwrap_or("4:4".into())
        .split(',')
        .map(|v| {
            let mut it = v.split(':');
            (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap())
        })
        .collect();
    let what = std::env::var("KINDS_PROF_WHAT").unwrap_or("product,inner".into());
    for (h, q) in sizes {
        let m = lug(h, q);
        if what.contains("product") {
            product(&m, h, q);
        }
        if what.contains("buckling") {
            buckling(&m, h, q);
        }
        if what.contains("inner") {
            inner(&m, h, q);
        }
    }
}
