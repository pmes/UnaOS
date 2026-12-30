// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! A study that ESTIMATES how wrong it may be (VUGFEAESTIMATE, LEDGER SR1335; plan arc A6, §3.3): the recovered stress and
//! the Zienkiewicz-Zhu energy-norm error estimate, per element and global. An estimate, not a bound (FEAROUNDHOLE SR1410:
//! the gap between the recovered and the reported peak says how far the two agree; on the SR1349 lug it read 0.94 % where
//! two meshes' peaks differ by 1.09 %; a sound peak statement is owed, FEA-PEAK-ESTIMATE).
//!
//! RECOVERY is the superconvergent patch recovery (SPR) of Zienkiewicz & Zhu, "The superconvergent patch recovery and a
//! posteriori error estimates. Part 1: The recovery technique", IJNME 33 (1992) 1331-1364. For every vertex node v the
//! patch is the elements containing it; one complete polynomial of the element's displacement degree (T10: 2, ten terms;
//! T4: 1, four terms) is fitted per stress component, by least squares in the local coordinates (x − x_v) / s (s the
//! patch radius), to the patch's Gauss-point stresses (the study's own `gauss`, not recomputed). The normal matrix is
//! accepted when its smallest eigenvalue exceeds `Tol.ang` times its largest (a Gershgorin / trace(A⁻¹) certificate first,
//! geom_core `jacobi_sym` when the certificate cannot decide: [`conditioned`]); else the degree-1
//! fit on the same patch; else the patch grows by one ring of elements (up to three), else `FeaError::Recovery { node }`.
//! A vertex takes its own polynomial's value at x_v; a T10 mid-edge node the mean of its two end vertices' polynomials at
//! its position (ZZ 1992 §3). Chosen over the ZZ 1987 global L2 projection because on the Lamé cylinder its estimate's
//! effectivity measured 1.032 / 1.020 / 0.981 against 0.632 / 0.695 / 0.738 for the projection (the arc's design).
//!
//! THE RECOVERED FIELD STANDS BESIDE THE AVERAGED ONE; the volume-weighted average (SR1333) stays the REPORTED field
//! (`nodal_stress`, `worst`, `safety`). Measured at every SR1333 sample point, the recovered field is better at a stress
//! raiser (Kirsch Kt −1.12 % against −3.57 % at 4 element edges per quarter circle) and worse at a free surface in bending
//! (the cantilever mid-span −5.29 % against +2.46 % at h 10): a boundary vertex's patch extrapolates (ZZ 1992 Part 1 §5).
//! So the estimate also carries the worst point and the factor of safety under the recovered field and the relative gap
//! between the two peaks; choosing one reported field is owed (FEA-FIELD-ONE).
//!
//! THE ESTIMATE: η_e² = ∫_e (σ* − σ_h) : S : (σ* − σ_h) dV, σ* the recovered nodal stress interpolated by the element's own
//! shape functions, σ_h = D B u_e, S the compliance in the part frame ([`compliance`]), on Keast's 11-point rule (degree
//! 4: exact on a straight T10, where the integrand is quadratic squared); η = sqrt(Σ η_e²); the relative error
//! η / sqrt(|u|_E² + η²) with |u|_E² = uᵀ K u = 2 × the strain energy (Zienkiewicz & Zhu, IJNME 24 (1987) 337-357).
//!
//! OF A BODY THAT GROWS (FEA-WARM-SHARE, SR1907: warmed, or a tightened bolt with its shortening) uᵀ K u counts the growth nothing
//! resists, and the share read low by it: there |u|_E² = Σ ∫ σ_h : S : σ_h dV on the same rule ([`stressed`]), the energy of what makes
//! stress. Where nothing resists it at all there is no energy to take a share of, and none is given ([`FREE`]).

use alloc::vec;
use alloc::vec::Vec;

use geom_core::linalg::{cholesky_solve, jacobi_sym};
use geom_core::{Mat3, Tol, Vec3};
use material_core::{Derived, Material, Voigt6, rotate_stiffness};

use crate::FeaError;
use crate::element::b_matrix;
use crate::quad::TET11;
use crate::shape::{Order, T10_EDGES, shape};
use crate::study::{Active, Study, active};
use crate::thermal::Warm;

/// The compliance S (1/MPa, Voigt order, engineering shear) of `m` in the part frame: material_core's
/// `Material::compliance`, rotated by the build orientation `build` (the rotation taking material-frame vectors to
/// part-frame vectors) with material_core's own `rotate_stiffness` through the Reuter identity: the Bond strain matrix is
/// R M R⁻¹ with M the stress one and R = diag(1, 1, 1, 2, 2, 2), so S' = N S Nᵀ = R · rotate_stiffness(R⁻¹ S R⁻¹, Q) · R
/// (Reuter, Am. J. Phys. 39 (1971) 1128; Ting, Anisotropic Elasticity §2.8). tests/estimate.rs holds S' D' = I.
pub fn compliance(m: &Material, build: Option<&Mat3>) -> Result<Derived<Voigt6>, FeaError> {
    let s = m.compliance()?;
    Ok(match build {
        None => s,
        Some(q) => {
            const R: [f64; 6] = [1.0, 1.0, 1.0, 2.0, 2.0, 2.0];
            let mut t = [[0.0f64; 6]; 6];
            for i in 0..6 {
                for j in 0..6 {
                    t[i][j] = s.value[i][j] / (R[i] * R[j]);
                }
            }
            let r = rotate_stiffness(&t, q);
            let mut out = [[0.0f64; 6]; 6];
            for i in 0..6 {
                for j in 0..6 {
                    out[i][j] = r[i][j] * R[i] * R[j];
                }
            }
            Derived { value: out, recalled: s.recalled }
        }
    })
}

/// How the patch fits went.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Patches {
    /// Vertices fitted with the element's full degree.
    pub full: usize,
    /// Vertices whose full-degree normal matrix failed the conditioning test and took the degree-1 fit.
    pub degree_one: usize,
    /// Vertices whose patch had to grow by at least one ring.
    pub grown: usize,
}

/// One vertex's fitted polynomial (six components) in its local coordinates.
struct Fit {
    xv: Vec3,
    s: f64,
    terms: usize,
    c: [[f64; 10]; 6],
}

fn basis(terms: usize, x: Vec3) -> [f64; 10] {
    let mut b = [0.0; 10];
    b[0] = 1.0;
    b[1] = x.x;
    b[2] = x.y;
    b[3] = x.z;
    if terms == 10 {
        b[4] = x.x * x.x;
        b[5] = x.y * x.y;
        b[6] = x.z * x.z;
        b[7] = x.x * x.y;
        b[8] = x.y * x.z;
        b[9] = x.z * x.x;
    }
    b
}

impl Fit {
    fn at(&self, x: Vec3) -> [f64; 6] {
        let b = basis(self.terms, (x - self.xv) * (1.0 / self.s));
        core::array::from_fn(|c| (0..self.terms).map(|k| self.c[c][k] * b[k]).sum())
    }
}

/// THE CONDITIONING TEST of a patch's normal matrix `a` (t x t, symmetric): λ_min > `ratio` · λ_max. A cheap
/// certificate first proves the same inequality when it can — λ_max <= g, the largest absolute row sum (Gershgorin), and
/// λ_min >= 1 / trace(A⁻¹) (trace(A⁻¹) = Σ 1/λ_i), A⁻¹'s diagonal from geom_core `cholesky_solve` — so 1 / trace(A⁻¹) >
/// ratio · g implies the test; otherwise geom_core `jacobi_sym`'s eigenvalues decide. The decision is the eigenvalue test
/// either way; the certificate only spares the eigen solve (about 9 ms per 10 x 10 in the unoptimised test profile,
/// measured: 14 s of a 27 s Kirsch h 5.24 study before it).
fn conditioned(a: &[f64], t: usize, ratio: f64) -> bool {
    let g = (0..t).map(|i| (0..t).map(|j| a[i * t + j].abs()).sum::<f64>()).fold(0.0f64, f64::max);
    let mut trace = 0.0f64;
    for k in 0..t {
        let mut m = a.to_vec();
        let mut e = vec![0.0f64; t];
        e[k] = 1.0;
        if !cholesky_solve(&mut m, t, &mut e) {
            trace = f64::INFINITY;
            break;
        }
        trace += e[k];
    }
    if trace.is_finite() && trace > 0.0 && 1.0 / trace > ratio * g {
        return true;
    }
    let (ev, _) = jacobi_sym(a, t);
    ev[0] > ratio * ev[t - 1]
}

/// The bytes the recovery and the estimate hold at once (FEA-RESULT-BYTES, VUGFEASUPPORTS; SR1335's count left out the
/// per-node fits and sized the adjacency by push), counted before they are allocated: the Gauss offsets, the
/// vertex-to-element adjacency (exactly sized: its starts and its entries), the per-node fits (`Option<Fit>`, about 520
/// bytes each), the recovered field, its flags and its von Mises, η_e² and η_e; and BY BOUND one patch's scratch (its
/// element list, its vertices and their elements, each at most the whole mesh's; its points at most every Gauss point;
/// its normal matrices) and one element's energy-integral transients.
pub(crate) fn bytes(a: &Active, gauss: usize) -> usize {
    const W: usize = core::mem::size_of::<usize>();
    const F: usize = core::mem::size_of::<f64>();
    let nn = a.nodes.len();
    let ne = a.elements();
    let vpe = 4usize;
    let m = a.order.nodes();
    (ne + 1)
        .saturating_mul(W)
        .saturating_add((nn + 1).saturating_mul(W))
        .saturating_add(ne.saturating_mul(vpe).saturating_mul(W))
        .saturating_add(nn.saturating_mul(core::mem::size_of::<Option<Fit>>()))
        .saturating_add(nn.saturating_mul(6 * F + 1 + F))
        .saturating_add(ne.saturating_mul(2 * F))
        .saturating_add(ne.saturating_mul(1 + 2 * vpe).saturating_mul(W))
        .saturating_add(gauss.saturating_mul(core::mem::size_of::<(Vec3, [f64; 6])>()))
        .saturating_add(4 * 100 * F)
        .saturating_add(m.saturating_mul(core::mem::size_of::<Vec3>() + 3 * F))
}

/// SPR over the active mesh: the recovered nodal stress (Voigt, MPa, per active node) and the fit counts. `gauss` is the
/// study's (element index, point, stress) list in element order.
pub(crate) fn recover(a: &Active, gauss: &[(u32, crate::GaussStress)], tol: Tol) -> Result<(Vec<[f64; 6]>, Patches), FeaError> {
    let ne = a.elements();
    let nn = a.nodes.len();
    let (vpe, terms) = match a.order {
        Order::T10 => (4usize, 10usize),
        Order::T4 => (4usize, 4usize),
    };
    let mut off = vec![0usize; ne + 1];
    for (e, _) in gauss {
        off[*e as usize + 1] += 1;
    }
    for e in 0..ne {
        off[e + 1] += off[e];
    }
    // Vertices: the corner nodes of the active cells (T10: the first four of each cell; T4: all four). The adjacency is
    // one exactly sized list (starts, then the elements of each vertex in element order: SR1335's push order).
    let mut adj_start = vec![0usize; nn + 1];
    for e in 0..ne {
        for &v in &a.cell(e)[..vpe] {
            adj_start[v + 1] += 1;
        }
    }
    for v in 0..nn {
        adj_start[v + 1] += adj_start[v];
    }
    let mut adj_list = vec![0usize; adj_start[nn]];
    let mut fill = adj_start.clone();
    for e in 0..ne {
        for &v in &a.cell(e)[..vpe] {
            adj_list[fill[v]] = e;
            fill[v] += 1;
        }
    }
    drop(fill);
    let adj = |v: usize| &adj_list[adj_start[v]..adj_start[v + 1]];
    let mut fits: Vec<Option<Fit>> = (0..nn).map(|_| None).collect();
    let mut patches = Patches::default();
    for v in 0..nn {
        if adj(v).is_empty() {
            continue;
        }
        let xv = a.nodes[v];
        // The patch: its elements ascending and distinct (SR1335's BTreeSet order, as a sorted list).
        let mut patch: Vec<usize> = adj(v).to_vec();
        patch.sort_unstable();
        patch.dedup();
        let mut fit = None;
        'rings: for ring in 0..4 {
            let tries: &[usize] = if terms == 10 { &[10, 4] } else { &[4] };
            for &t in tries {
                let pts: Vec<(Vec3, [f64; 6])> =
                    patch.iter().flat_map(|&e| gauss[off[e]..off[e + 1]].iter().map(|(_, g)| (g.point, g.stress))).collect();
                if pts.len() < t {
                    continue;
                }
                let s = pts.iter().fold(0.0f64, |m, (p, _)| m.max(p.dist(xv)));
                if !(s > 0.0) {
                    continue;
                }
                let mut am = vec![0.0f64; t * t];
                let mut rhs = [[0.0f64; 10]; 6];
                for (p, sg) in &pts {
                    let b = basis(t, (*p - xv) * (1.0 / s));
                    for i in 0..t {
                        for j in 0..t {
                            am[i * t + j] += b[i] * b[j];
                        }
                        for c in 0..6 {
                            rhs[c][i] += b[i] * sg[c];
                        }
                    }
                }
                if !conditioned(&am, t, tol.ang) {
                    continue;
                }
                let mut c = [[0.0f64; 10]; 6];
                let mut ok = true;
                for comp in 0..6 {
                    let mut m = am.clone();
                    let mut x = rhs[comp][..t].to_vec();
                    ok &= cholesky_solve(&mut m, t, &mut x);
                    c[comp][..t].copy_from_slice(&x);
                }
                if !ok {
                    continue;
                }
                if t < terms {
                    patches.degree_one += 1;
                } else {
                    patches.full += 1;
                }
                if ring > 0 {
                    patches.grown += 1;
                }
                fit = Some(Fit { xv, s, terms: t, c });
                break 'rings;
            }
            let mut verts: Vec<usize> = patch.iter().flat_map(|&e| a.cell(e)[..vpe].iter().copied()).collect();
            verts.sort_unstable();
            verts.dedup();
            let more: Vec<usize> = verts.iter().flat_map(|&n| adj(n).iter().copied()).collect();
            patch.extend(more);
            patch.sort_unstable();
            patch.dedup();
        }
        match fit {
            Some(f) => fits[v] = Some(f),
            None => return Err(FeaError::Recovery { node: v }),
        }
    }
    let mut out = vec![[0.0f64; 6]; nn];
    let mut set = vec![false; nn];
    for v in 0..nn {
        if let Some(f) = &fits[v] {
            out[v] = f.c.map(|c| c[0]);
            set[v] = true;
        }
    }
    if a.order == Order::T10 {
        for e in 0..ne {
            let cell = a.cell(e);
            for k in 4..10 {
                let n = cell[k];
                if set[n] {
                    continue;
                }
                let (i, j) = T10_EDGES[k - 4];
                let (fa, fb) = (fits[cell[i]].as_ref(), fits[cell[j]].as_ref());
                if let (Some(fa), Some(fb)) = (fa, fb) {
                    let (pa, pb) = (fa.at(a.nodes[n]), fb.at(a.nodes[n]));
                    out[n] = core::array::from_fn(|c| 0.5 * (pa[c] + pb[c]));
                    set[n] = true;
                }
            }
        }
    }
    Ok((out, patches))
}

/// One point of [`TET11`] in an element: where it is, its shape values, its share of the volume, σ_h and the free strain there.
struct At {
    x: Vec3,
    n: [f64; 10],
    dv: f64,
    stress: [f64; 6],
    free: [f64; 6],
}

/// `t` at each of an element's points, element by element.
fn each_point(a: &Active, u: &[Vec3], d: &Voigt6, th: &Warm, t: &mut dyn FnMut(usize, &At)) -> Result<(), FeaError> {
    let m = a.order.nodes();
    for e in 0..a.elements() {
        let coords = a.coords(e);
        let cell = a.cell(e);
        let ue: Vec<f64> = cell.iter().flat_map(|&i| [u[i].x, u[i].y, u[i].z]).collect();
        for (q, (p, w)) in TET11.points.iter().enumerate() {
            let xi = [p[1], p[2], p[3]];
            let sh = shape(a.order, xi);
            let bm = b_matrix(a.order, &coords, xi, e, q)?;
            let mut strain = [0.0f64; 6];
            for (r, st) in strain.iter_mut().enumerate() {
                *st = (0..3 * m).map(|c| bm.b[r][c] * ue[c]).sum();
            }
            let mut x = Vec3::ZERO;
            for k in 0..m {
                x += coords[k] * sh.n[k];
            }
            let stress = crate::element::stress_of(d, &strain, &th.strain(e, xi));
            t(e, &At { x, n: sh.n, dv: w * bm.det_j / 6.0, stress, free: th.strain(e, xi) });
        }
    }
    Ok(())
}

/// v : M : v.
fn twice(m: &Voigt6, v: &[f64; 6]) -> f64 {
    let mut t = 0.0;
    for i in 0..6 {
        for j in 0..6 {
            t += v[i] * m[i][j] * v[j];
        }
    }
    t
}

/// Per element ∫ (f − σ_h) : S : (f − σ_h) dV on Keast's 11-point rule, f(x, element, shape values) a caller field.
pub(crate) fn energy_integral(
    a: &Active,
    u: &[Vec3],
    d: &Voigt6,
    s: &Voigt6,
    f: &dyn Fn(Vec3, usize, &[f64; 10]) -> [f64; 6],
    th: &Warm,
) -> Result<Vec<f64>, FeaError> {
    let mut out = vec![0.0f64; a.elements()];
    each_point(a, u, d, th, &mut |e, p| {
        let fv = f(p.x, e, &p.n);
        let diff: [f64; 6] = core::array::from_fn(|r| fv[r] - p.stress[r]);
        out[e] += p.dv * twice(s, &diff);
    })?;
    Ok(out)
}

/// A growing body whose stress holds under this share of the energy its growth would hold if nothing could move is free: a ten millionth
/// of that stress. What the arithmetic leaves in a free steel bar at 100 K is 1.6e-9 MPa of 252, this is 2.5e-5.
pub const FREE: f64 = 1e-14;

/// FEA-WARM-SHARE (SR1907): of a body that grows, 2 × the energy of what makes stress (∫ σ_h : S : σ_h dV); None where that is under [`FREE`]
/// of 2 × what its growth would hold if nothing could move (∫ ε : D : ε dV).
pub(crate) fn stressed(a: &Active, u: &[Vec3], d: &Voigt6, s: &Voigt6, th: &Warm) -> Result<Option<f64>, FeaError> {
    let (mut held, mut locked) = (0.0f64, 0.0f64);
    each_point(a, u, d, th, &mut |_, p| {
        held += p.dv * twice(s, &p.stress);
        locked += p.dv * twice(d, &p.free);
    })?;
    Ok(Some(held).filter(|&h| h > FREE * locked))
}

/// The per-element η_e² of the recovered field `rec` against σ_h.
pub(crate) fn eta_squared(a: &Active, u: &[Vec3], d: &Voigt6, s: &Voigt6, rec: &[[f64; 6]], th: &Warm) -> Result<Vec<f64>, FeaError> {
    let m = a.order.nodes();
    let interp = |_x: Vec3, e: usize, n: &[f64; 10]| -> [f64; 6] {
        let cell = a.cell(e);
        core::array::from_fn(|c| (0..m).map(|k| n[k] * rec[cell[k]][c]).sum())
    };
    energy_integral(a, u, d, s, &interp, th)
}

/// The energy-norm integral of a caller field against the study's stress: per element ∫ (f − σ_h) : S : (f − σ_h) dV on
/// the estimator's own rule (Keast's 11 points), S the part-frame [`compliance`]. With `f` a closed-form stress field this
/// is the TRUE squared energy-norm error per element (how the tests compute the effectivity η / ‖e‖); with f = 0 it is
/// ∫ σ_h : S : σ_h = uᵀ K u. `r` must be `s`'s own result (its displacement per active node, `Dimension` otherwise).
pub fn energy_error(s: &Study, r: &crate::StudyResult, f: &dyn Fn(Vec3) -> [f64; 6]) -> Result<Vec<f64>, FeaError> {
    let a = active(s)?;
    if r.displacement.len() != a.nodes.len() {
        return Err(FeaError::Dimension { what: "displacement", expected: a.nodes.len(), got: r.displacement.len() });
    }
    let d = crate::assemble::constitutive(s.material, s.build.as_ref())?;
    let c = compliance(s.material, s.build.as_ref())?;
    let th = Warm::of(s)?;
    energy_integral(&a, &r.displacement, &d.value, &c.value, &|x, _, _| f(x), &th)
}
