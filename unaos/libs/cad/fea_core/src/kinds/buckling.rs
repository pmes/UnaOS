// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the buckling half of [`crate::kinds`] (its module doc holds the method), moved whole
//! out of kinds.rs (SR1661) so that neither file stands at the cap; every name is reached as before.

use super::*;

/// A buckling factor past this many times the loads is no buckle of the loads as applied (its stress would be a million
/// times theirs): nothing buckles that way.
pub const FACTOR_MAX: f64 = 1e6;
/// A buckling mode with more than this share of its strain energy in the zone ([`LOCAL_ZONE`]) is CONCENTRATED near a
/// held face or an inside corner: said as advice, never as a dismissal (FEA-LOCAL-RULE SR1506: the dismissal called the
/// T's real fin buckle "not a buckle of the part"; tests/sr1503_measure.rs found no settled mode that is an artefact).
pub const LOCAL_SHARE: f64 = 0.5;
/// FEA-LOCAL-SHARE (SR1503): the zone is the elements whose centroid lies within this times the part's thickness
/// ([`thickness_of`]) of a hard-held node, a singular-suspect roller edge or an inside edge: a zone in millimetres of the
/// part, the same on every mesh. MEASURED (tests/sr1503_measure.rs; the share at h coarse / mid / fine): the stub
/// 10 x 10 x 10 clamped and squeezed 1.000 / 0.933 / 1.000 (local); a thin flange's own plate buckle, its root an inside
/// corner, 0.337 / 0.326 / 0.339 (real); the fixed-free column 0.036 / 0.043 / 0.046; the stub 20 long 0.49 / 0.42 / 0.49.
/// The zone one element wide gave the clamped stub 1.00 / 0.72 / 0.49: local, then not, as the mesh was refined.
pub const LOCAL_ZONE: f64 = 0.5;
/// FEA-NO-BUCKLE (SR1502): the direct check factors K + σ Kg − τ diag, τ this: a factor that completes then proves
/// K + σ Kg positive definite, so no buckling factor of the loads as applied lies in (0, σ] (Sylvester). It must exceed
/// [`check_margin_needed`] of the widest envelope row, the factor's own backward error (Higham 2002, Thm 10.5).
pub const CHECK_MARGIN: f64 = 1e-6;
/// FEA-CHECK-CAP (SR1519): the largest envelope plan (multiply-adds) one factor of the direct check may take. The check
/// had borrowed the static road's [`crate::ENVELOPE_FLOPS`] (SR1470's crossover against smoothed aggregation, a speed
/// choice that does not apply: no iterative road can count a pencil's negative eigenvalues). MEASURED (tests/sr1519_measure.rs,
/// release, the seat's 4-core box: about 2.2e9 multiply-adds a second, 20 factors a check): the pulled rod at 23,391 DOF
/// (2.49e9 a factor) checked in 21.6 s after a 23.7 s search; at 37,179 DOF (7.41e9) in 61.2 s after 43.5 s. The cap is
/// that largest measured plan: a check of about a minute, its cost stated before each factor and stoppable inside it.
/// The margin never binds below it (the widest real row 1,511 needs 5e-10 against CHECK_MARGIN 1e-6).
pub const CHECK_FLOPS: f64 = 7.5e9;
/// The bisection's stop: the bracket [below, by] is this tight (relative) before it is said.
pub const CHECK_REL: f64 = 1e-4;
/// The lowest σ the bisection starts from (a factor below this times the loads is not bracketed: the study is undecided).
pub const CHECK_FROM: f64 = 1e-3;

/// FEA-NO-BUCKLE (SR1502): the direct check's answer when the forward search did not settle.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked {
    /// No buckling factor of the loads as applied lies in (0, below]: K + below Kg factored positive definite with the
    /// margin [`CHECK_MARGIN`].
    pub below: f64,
    /// Where the check stops holding (the factor refused a pivot), within [`CHECK_REL`] of `below`; None when `below` is
    /// [`FACTOR_MAX`] and the check held there.
    pub by: Option<f64>,
    /// The factors made, the widest envelope row they could hold (from the plan), the degrees of freedom.
    pub factors: usize,
    pub widest: usize,
    pub dofs: usize,
    /// The forward search's steps and its worst residual when it stopped unsettled.
    pub steps: usize,
    pub worst: f64,
}

/// The widest envelope row a plan of `flops` multiply-adds can hold: Σ w² / 2 ≥ w² / 2.
pub fn widest_of(flops: f64) -> usize {
    libm::floor(libm::sqrt(2.0 * flops.max(0.0))) as usize
}

/// The backward error of a Cholesky that completes on an envelope of widest row `w`, relative to the diagonal: LLᵀ =
/// A + ΔA with |ΔA| ≤ γ_{w+1} |L||Lᵀ| (Higham 2002, Thm 10.5); (|L||Lᵀ|)_ij ≤ ‖l_i‖ ‖l_j‖ = (a_ii a_jj)^½ (1 + O(γ)) and a
/// row of the envelope holds at most 2w + 1 entries, so ‖D^-½ ΔA D^-½‖₂ ≤ (2w + 1) γ_{w+1} (1.01 for the O(γ)).
pub fn check_margin_needed(w: usize) -> f64 {
    let u = f64::EPSILON / 2.0;
    let k = (w + 1) as f64;
    let g = k * u / (1.0 - k * u);
    (2.0 * w as f64 + 1.0) * g * 1.01
}

/// K + σ G − τ diag(K + σ G) on K's pattern (G's inside it; each row's diagonal first, as `solve::constrained` emits);
/// None when a diagonal is not positive (then it is not positive definite).
pub fn firm(k: &SymCsr, g: &SymCsr, sigma: f64, tau: f64) -> Result<Option<SymCsr>, FeaError> {
    let n = k.n();
    let mut rs = vec![0usize; n + 1];
    let mut col = Vec::with_capacity(k.nnz());
    let mut val = Vec::with_capacity(k.nnz());
    for r in 0..n {
        let (kc, kv) = k.row(r);
        let (gc, gv) = g.row(r);
        let mut j = 0;
        for (q, (&c, &v)) in kc.iter().zip(kv).enumerate() {
            while j < gc.len() && gc[j] < c {
                j += 1;
            }
            let add = if j < gc.len() && gc[j] == c { gv[j] } else { 0.0 };
            let mut x = v + sigma * add;
            if q == 0 {
                if c != r || !(x > 0.0) {
                    return Ok(None);
                }
                x -= tau * x;
            }
            col.push(c);
            val.push(x);
        }
        rs[r + 1] = col.len();
    }
    Ok(Some(SymCsr::from_parts(n, rs, col, val)?))
}

/// Does the envelope Cholesky of `a` complete (every pivot positive)? None when its plan is past [`CHECK_FLOPS`], past
/// `budget`, or its widest row needs a margin past `tau`; else the verdict, the plan's peak bytes and its widest row.
pub fn holds(a: &SymCsr, tau: f64, budget: usize) -> Result<Option<(bool, usize, usize)>, FeaError> {
    holds_watched(a, tau, budget, &mut |_, _| true)
}

/// FEA-CHECK-CAP (SR1519): [`holds`] with `watch(work, fraction)`: asked once with the plan's multiply-adds and 0 BEFORE
/// any factor value is allocated (the plan's bytes already checked against `budget`), then with the factor's fraction
/// as it runs; false stops it (`FeaError::Stopped`, the caller names the stage), nothing held. The margin is judged on
/// the plan's own widest row (`EnvelopePlan::widest`), the row length Higham's bound grows with.
pub fn holds_watched(a: &SymCsr, tau: f64, budget: usize, watch: &mut dyn FnMut(f64, f64) -> bool) -> Result<Option<(bool, usize, usize)>, FeaError> {
    let plan = match EnvelopeFactor::plan(a, budget) {
        Ok(p) => p,
        Err(SolveRefusal::TooLarge { .. }) => return Ok(None),
        Err(e) => return Err(FeaError::Solve(e)),
    };
    let w = plan.widest();
    if plan.flops > CHECK_FLOPS || check_margin_needed(w) > tau || plan.bytes > budget {
        return Ok(None);
    }
    let (bytes, flops) = (plan.bytes, plan.flops);
    let stop = FeaError::Stopped { stage: Stage::Buckles { step: 0 } };
    if !watch(flops, 0.0) {
        return Err(stop);
    }
    match EnvelopeFactor::factor_watched(a, plan, budget, &mut |f| watch(flops, f)) {
        Ok(_) => Ok(Some((true, bytes, w))),
        Err(SolveRefusal::NotPositiveDefinite { .. }) => Ok(Some((false, bytes, w))),
        Err(SolveRefusal::TooLarge { .. }) => Ok(None),
        Err(SolveRefusal::Stopped { .. }) => Err(stop),
        Err(e) => Err(FeaError::Solve(e)),
    }
}

/// THE DIRECT CHECK (SR1502), run only when the forward search did not settle: K + FACTOR_MAX Kg (with the margin)
/// factored; if it holds, nothing buckles that way up to [`FACTOR_MAX`]; else σ is bisected (geometric, from
/// [`CHECK_FROM`]) to [`CHECK_REL`]. None: the check cannot be made here (past the envelope road, the budget or the
/// margin, or a factor below CHECK_FROM): the caller keeps today's refusal. `watch` is asked before every factor.
#[allow(clippy::too_many_arguments)]
fn check_direct(
    kc: &SymCsr,
    kgc: &SymCsr,
    now: usize,
    budget: usize,
    peak: &mut usize,
    steps: usize,
    worst: f64,
    watch: &mut dyn FnMut(Progress) -> bool,
) -> Result<Option<Checked>, FeaError> {
    let n = kc.n();
    let a_bytes = SymCsr::csr_bytes(n, kc.nnz());
    if now.saturating_add(a_bytes) > budget {
        return Ok(None);
    }
    let left = budget - now - a_bytes;
    let mut factors = 0usize;
    let mut widest = 0usize;
    let mut verdict = |sigma: f64, factors: &mut usize, widest: &mut usize, peak: &mut usize| -> Result<Option<bool>, FeaError> {
        let at = steps.saturating_add(*factors);
        let fraction = (*factors as f64 / 24.0).min(1.0);
        if !watch(Progress { stage: Stage::Buckles { step: at }, fraction: Some(fraction), work: None }) {
            return Err(FeaError::Stopped { stage: Stage::Buckles { step: at } });
        }
        *factors += 1;
        let a = match firm(kc, kgc, sigma, CHECK_MARGIN)? {
            Some(a) => a,
            None => return Ok(Some(false)),
        };
        // FEA-CHECK-CAP (SR1519): each factor's cost is stated before it starts, and it can be stopped inside.
        let mut ask = |work: f64, f: f64| watch(Progress { stage: Stage::Buckles { step: at }, fraction: Some((fraction + f / 24.0).min(1.0)), work: Some(work) });
        match holds_watched(&a, CHECK_MARGIN, left, &mut ask).map_err(|e| match e {
            FeaError::Stopped { .. } => FeaError::Stopped { stage: Stage::Buckles { step: at } },
            e => e,
        })? {
            Some((ok, bytes, w)) => {
                *peak = (*peak).max(now.saturating_add(a_bytes).saturating_add(bytes));
                *widest = (*widest).max(w);
                Ok(Some(ok))
            }
            None => Ok(None),
        }
    };
    let done = |below: f64, by: Option<f64>, factors: usize, widest: usize| Checked { below, by, factors, widest, dofs: n, steps, worst };
    match verdict(FACTOR_MAX, &mut factors, &mut widest, peak)? {
        None => return Ok(None),
        Some(true) => return Ok(Some(done(FACTOR_MAX, None, factors, widest))),
        Some(false) => {}
    }
    match verdict(CHECK_FROM, &mut factors, &mut widest, peak)? {
        Some(true) => {}
        _ => return Ok(None),
    }
    let (mut lo, mut hi) = (CHECK_FROM, FACTOR_MAX);
    while hi > lo * (1.0 + CHECK_REL) {
        let mid = libm::sqrt(lo * hi);
        match verdict(mid, &mut factors, &mut widest, peak)? {
            Some(true) => lo = mid,
            Some(false) => hi = mid,
            None => return Ok(None),
        }
    }
    Ok(Some(done(lo, Some(hi), factors, widest)))
}

/// One buckling mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Buckle {
    /// The factor on the loads: positive for the loads as applied, negative for the loads reversed.
    pub factor: f64,
    pub eta: f64,
    /// The shape in the global frame, per node, its largest motion 1.
    pub shape: Vec<Vec3>,
    /// The share of its strain energy in the zone (SR1503's: half the part's thickness around a held face or an inside
    /// corner).
    pub share: f64,
    /// FEA-LOCAL-RULE (SR1506): past [`LOCAL_SHARE`] the mode is CONCENTRATED near a held face or an inside corner:
    /// advice only (check it on a finer mesh); the mode is always reported as a buckle (measured: every settled mode
    /// converges with the mesh and none shrinks with the element: none is an artefact of the support).
    pub concentrated: bool,
}

/// A buckling study's answer, beside the static study it rests on.
#[derive(Clone, Debug, PartialEq)]
pub struct Buckling {
    pub modes: Vec<Buckle>,
    pub groups: Vec<(usize, usize)>,
    /// Nothing buckles under the loads as applied; `modes` (if any) are under the reversed loads.
    pub reversed: bool,
    /// The reversed search did not settle in this many steps (only when `reversed`): no reversed factor is given.
    pub reversed_unsettled: Option<usize>,
    /// The factor at which the static peak reaches the design strength (the static factor of safety), withheld
    /// (None) when that peak is singular (FEA-KINDS K1) or has no factor.
    pub yield_factor: Option<f64>,
    /// The static peak is singular: whether it yields first cannot be said from it.
    pub yield_withheld: bool,
    /// FEA-BONDED-KINDS (SR1705): the body of a bonded study `yield_factor` is of, the lowest of any body's; None: one body, or no body
    /// has a verdict.
    pub yield_body: Option<usize>,
    /// Some body's stress does not settle at some place (crate::settled): `yield_factor` is read away from those places, so it says
    /// that a body yields by then, never that none yields sooner. False on one body, whose rule is `yield_withheld`.
    pub yield_away: bool,
    /// FEA-NO-BUCKLE (SR1502): the forward search did not settle and the direct check answered (None on every study
    /// whose search settled).
    pub checked: Option<Checked>,
    pub iterations: usize,
    pub floor: bool,
    pub dofs: usize,
    pub elements: usize,
    pub bytes: usize,
}

/// The geometric stiffness's element matrix ∫ ∇N_a · σ ∇N_b dV from the element's displacements `ue` (global, 3 per
/// node): σ = D B u at each point (TET5 on a straight T10, TET11 curved, TET1 on T4).
fn geometric_element(order: Order, coords: &[Vec3], d: &material_core::Voigt6, ue: &[f64], e: usize, tol: geom_core::Tol, out: &mut [[f64; 10]; 10]) -> Result<(), FeaError> {
    let rule = match order {
        Order::T4 => &crate::quad::TET1,
        Order::T10 if crate::is_straight(coords, tol) => &crate::quad::TET5,
        Order::T10 => &TET11,
    };
    let m = order.nodes();
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let bm = crate::b_matrix(order, coords, [p[1], p[2], p[3]], e, q)?;
        let mut eps = [0.0f64; 6];
        for (r, x) in eps.iter_mut().enumerate() {
            for c in 0..3 * m {
                *x += bm.b[r][c] * ue[c];
            }
        }
        let mut sig = [0.0f64; 6];
        for (r, x) in sig.iter_mut().enumerate() {
            for c in 0..6 {
                *x += d[r][c] * eps[c];
            }
        }
        // Voigt: xx yy zz yz xz xy.
        let st = [[sig[0], sig[5], sig[4]], [sig[5], sig[1], sig[3]], [sig[4], sig[3], sig[2]]];
        let dv = w * bm.det_j / 6.0;
        for a in 0..m {
            let ga = [bm.b[0][3 * a], bm.b[1][3 * a + 1], bm.b[2][3 * a + 2]];
            let sa = [
                st[0][0] * ga[0] + st[0][1] * ga[1] + st[0][2] * ga[2],
                st[1][0] * ga[0] + st[1][1] * ga[1] + st[1][2] * ga[2],
                st[2][0] * ga[0] + st[2][1] * ga[1] + st[2][2] * ga[2],
            ];
            for b in 0..m {
                let gb = [bm.b[0][3 * b], bm.b[1][3 * b + 1], bm.b[2][3 * b + 2]];
                out[a][b] += dv * (sa[0] * gb[0] + sa[1] * gb[1] + sa[2] * gb[2]);
            }
        }
    }
    Ok(())
}

/// LINEAR BUCKLING: the lowest `modes` factors of the study's loads, (K + λ Kg) x = 0, through the static study first
/// ([`crate::run_watched`], every refusal of it passed through: a study with no load refuses `NoLoad`, a mechanism
/// `Unconstrained`). Kg is built from the static displacement and eliminated through the same node frames; LOBPCG solves
/// the pencil (Kg, K) (K the positive-definite side, ν = −1/λ) for the loads as applied; only when nothing buckles that
/// way are the reversed loads searched, with three times the steps the first search took (`Buckling::reversed`,
/// `reversed_unsettled`). The yield factor is the static factor of safety, withheld when the static peak is singular
/// (FEA-KINDS K1); a mode with over [`LOCAL_SHARE`] of its strain energy at a singular support or an inside corner is
/// LOCAL. `watch` sees the static stages, then `Stage::Buckles { step }`.
pub fn run_buckling_watched(s: &Study, modes: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Buckling, FeaError> {
    asked(modes, crate::thermal::delta(s).is_some())?;
    let r = crate::run_watched(s, watch)?;
    let inside = || crate::peak::inside_edges(s.mesh, 180.0 + crate::peak::INSIDE_CORNER_DEG).iter().flat_map(|c| c.nodes).collect();
    let mut b = pencil(s, modes, &Loaded { displacement: &r.displacement, held: result_bytes(&r), most: r.cost.bytes, inside: &inside }, watch)?;
    b.yield_withheld = crate::peak::singular_static(s, &r).is_some();
    b.yield_factor = if b.yield_withheld { None } else { r.safety.as_ref().ok().and_then(|x| x.factor) };
    Ok(b)
}

/// The refusals before anything is solved.
pub(crate) fn asked(modes: usize, temperature: bool) -> Result<(), FeaError> {
    if modes == 0 || modes > MODES_MAX {
        return Err(FeaError::Modes { asked: modes, max: MODES_MAX });
    }
    if temperature {
        return Err(FeaError::TemperatureInKind { kind: "a buckling study" });
    }
    Ok(())
}

/// What the pencil reads of the static answer it rests on, one body's or a bonded whole's (SR1705).
pub(crate) struct Loaded<'a> {
    pub displacement: &'a [Vec3],
    /// The bytes that answer holds, and the most its solve held.
    pub held: usize,
    pub most: usize,
    /// The nodes of the sharp inside edges.
    pub inside: &'a dyn Fn() -> Vec<usize>,
}

/// (K + λ Kg) x = 0 on the static answer `on`: [`run_buckling_watched`] past it. The yield figures are the caller's to fill.
pub(crate) fn pencil(s: &Study, modes: usize, on: &Loaded, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Buckling, FeaError> {
    let (a, frames) = crate::study::resolved(s)?;
    let d = s.mats()?;
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    // The static result is held beside everything that follows.
    let base = a.bytes().saturating_add(frames.bytes()).saturating_add(s.parts.map_or(0, |p| p.bytes)).saturating_add(on.held);
    if base > s.budget {
        return Err(too_large(base));
    }
    let mut peak = base.max(on.most);
    let mut asm_watch = |x: f64| watch(Progress { stage: Stage::Assembling, fraction: Some(x), work: None });
    let asm = assemble_mats(a.order, a.nodes, &a.cells, &d, s.tol, s.budget.saturating_sub(base), &mut asm_watch).map_err(|e| match e {
        FeaError::Solve(SolveRefusal::TooLarge { bytes, .. }) => too_large(base.saturating_add(bytes)),
        e => e,
    })?;
    peak = peak.max(base.saturating_add(asm.bytes));
    let k = asm.k;
    let nodes = a.nodes.len();
    let (qs, held) = held_of(&frames);
    let side = nodes.saturating_mul(core::mem::size_of::<Option<Mat3>>()).saturating_add(n);
    let held_k = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, k.nnz()));
    if held_k > s.budget {
        return Err(too_large(held_k));
    }
    let mut diag = 0.0;
    for row in 0..n {
        diag += k.row(row).1[0];
    }
    let dmean = diag / n as f64;
    let order = a.order;
    let u = on.displacement;
    let (kg, kg_bytes) = scalar_on(&k, &a, s.budget.saturating_sub(held_k), &|b| too_large(held_k.saturating_add(b)), &mut |e, cell, out| {
        let coords: Vec<Vec3> = cell.iter().map(|&i| a.nodes[i]).collect();
        let ue: Vec<f64> = cell.iter().flat_map(|&i| [u[i].x, u[i].y, u[i].z]).collect();
        geometric_element(order, &coords, d.at(e), &ue, e, s.tol, out)
    })?;
    let held_kkg = held_k.saturating_add(kg_bytes);
    peak = peak.max(held_kkg);
    let (kc, p1) = crate::solve::constrained(&k, &qs, &held, dmean, false, None, held_kkg, s.budget, &too_large)?;
    peak = peak.max(p1);
    drop(k);
    let held_kc = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, kc.nnz())).saturating_add(kg_bytes);
    let (kgc, p2) = crate::solve::constrained(&kg, &qs, &held, 0.0, true, None, held_kc, s.budget, &too_large)?;
    peak = peak.max(p2);
    drop(kg);
    let mut now = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, kc.nnz())).saturating_add(SymCsr::csr_bytes(n, kgc.nnz()));
    let nfree = held.iter().filter(|&&h| !h).count();
    if nfree < modes {
        return Err(FeaError::TooFewFree { free: nfree, asked: modes });
    }
    let null = null_of(a.nodes, &qs, &held);
    if !watch(Progress { stage: Stage::Buckles { step: 0 }, fraction: Some(0.0), work: None }) {
        return Err(FeaError::Stopped { stage: Stage::Buckles { step: 0 } });
    }
    let mut sa = match Sa::build_watched(&kc, &null, &held, s.budget.saturating_sub(now), &mut || true) {
        Ok(x) => x,
        Err(SolveRefusal::TooLarge { bytes, .. }) => return Err(too_large(now.saturating_add(bytes))),
        Err(e) => return Err(FeaError::Solve(e)),
    };
    peak = peak.max(now.saturating_add(sa.peak));
    now = now.saturating_add(sa.bytes);
    let block = (modes + GUARD).min(nfree);
    let shapes = modes.saturating_mul(nodes).saturating_mul(core::mem::size_of::<Vec3>());
    let lb = lobpcg_bytes(n, modes, block);
    if now.saturating_add(lb).saturating_add(shapes) > s.budget {
        return Err(too_large(now.saturating_add(lb).saturating_add(shapes)));
    }
    let (kg_inf, k_inf) = (norm_inf(&kgc, &mut vec![0.0; n]), norm_inf(&kc, &mut vec![0.0; n]));
    let bv = |x: &[f64], y: &mut [f64]| {
        let _ = kc.mul(x, y);
    };
    let proj = |v: &mut [f64]| {
        for i in 0..v.len() {
            if held[i] {
                v[i] = 0.0;
            }
        }
    };
    // One search: `sign` +1 the loads as applied (A = Kg), -1 reversed (A = -Kg).
    let search = |sign: f64, cap: usize, sa: &mut Sa, watch: &mut dyn FnMut(Progress) -> bool| -> Result<geom_core::linalg::lobpcg::Eigen, SolveRefusal> {
        let av = |x: &[f64], y: &mut [f64]| {
            let _ = kgc.mul(x, y);
            if sign < 0.0 {
                y.iter_mut().for_each(|v| *v = -*v);
            }
        };
        let p = Pencil { n, a: &av, b: &bv, a_inf: kg_inf, b_inf: k_inf };
        let mut t = |rr: &[f64], z: &mut [f64]| sa.apply(&kc, rr, z);
        let mut ew = |it: usize, _w: f64| watch(Progress { stage: Stage::Buckles { step: it }, fraction: Some((it as f64 / cap as f64).min(1.0)), work: None });
        lobpcg_watched(&p, &mut t, &proj, modes, block, LOBPCG_ETA, cap, s.budget.saturating_sub(now), &mut ew)
    };
    let refuse = |e: SolveRefusal, now: usize| -> FeaError {
        match e {
            SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Buckles { step: 0 } },
            SolveRefusal::NotConverged { iterations, residual } => FeaError::EigenNotSettled { iterations, worst: residual },
            SolveRefusal::Dimension { got, .. } => FeaError::TooFewFree { free: got, asked: modes },
            SolveRefusal::TooLarge { bytes, .. } => too_large(now.saturating_add(bytes)),
            e => FeaError::Solve(e),
        }
    };
    let mut checked: Option<Checked> = None;
    let fwd = match search(1.0, LOBPCG_MAX_ITER, &mut sa, watch) {
        Ok(e) => e,
        // SR1502: an unsettled forward search is answered by the direct check where it can be made, else refused as today.
        Err(SolveRefusal::NotConverged { iterations, residual }) => match {
            peak = peak.max(now.saturating_add(lb).saturating_add(shapes));
            check_direct(&kc, &kgc, now, s.budget, &mut peak, iterations, residual, watch)?
        } {
            Some(c) => {
                checked = Some(c);
                geom_core::linalg::lobpcg::Eigen { values: Vec::new(), vectors: Vec::new(), eta: Vec::new(), iterations, floor: false, bytes: 0 }
            }
            None => return Err(FeaError::EigenNotSettled { iterations, worst: residual }),
        },
        Err(e) => return Err(refuse(e, now)),
    };
    peak = peak.max(now.saturating_add(fwd.bytes).saturating_add(shapes));
    let factors = |e: &geom_core::linalg::lobpcg::Eigen| -> Vec<(usize, f64)> {
        (0..modes.min(e.values.len())).filter(|&j| e.values[j] < 0.0).map(|j| (j, -1.0 / e.values[j])).filter(|&(_, f)| f <= FACTOR_MAX).collect()
    };
    let mut iterations = fwd.iterations;
    let mut floor = fwd.floor;
    let mut found = factors(&fwd);
    let mut reversed = false;
    let mut reversed_unsettled = None;
    let mut eig = fwd;
    // A bracketed check found something buckling forward: no reversed search.
    let bracketed = checked.as_ref().is_some_and(|c| c.by.is_some());
    if found.is_empty() && !bracketed {
        reversed = true;
        let cap = if checked.is_some() { LOBPCG_MAX_ITER } else { 3 * iterations.max(1) };
        match search(-1.0, cap, &mut sa, watch) {
            Ok(e) => {
                iterations += e.iterations;
                floor |= e.floor;
                peak = peak.max(now.saturating_add(e.bytes).saturating_add(shapes));
                found = factors(&e);
                eig = e;
            }
            Err(SolveRefusal::NotConverged { .. }) => {
                iterations += cap;
                reversed_unsettled = Some(cap);
            }
            Err(e) => return Err(refuse(e, now)),
        }
    }
    // The singular zone: elements touching a hard-held node, a singular-suspect roller edge, or an inside corner.
    let mut zone_node = vec![false; nodes];
    for (i, nf) in frames.nodes.iter().enumerate() {
        zone_node[i] = nf.hard || nf.edge;
    }
    for i in (on.inside)().into_iter().filter(|&i| i < nodes) {
        zone_node[i] = true;
    }
    // SR1503: the zone in millimetres of the part: an element whose centroid is within LOCAL_ZONE x the thickness of a
    // zone node (the nodes held hard, a suspect roller edge's, an inside edge's).
    let zone: Vec<usize> = if found.is_empty() {
        Vec::new()
    } else {
        // Of glued bodies the whole's thickness: one shape has one zone, drawn as one body or as several (SR1705).
        let r = LOCAL_ZONE * thickness_of(s.mesh);
        let zn: Vec<Vec3> = (0..nodes).filter(|&i| zone_node[i]).map(|i| a.nodes[i]).collect();
        (0..elements)
            .filter(|&e| {
                let cell = a.cell(e);
                let q = (a.nodes[cell[0]] + a.nodes[cell[1]] + a.nodes[cell[2]] + a.nodes[cell[3]]) * 0.25;
                zn.iter().any(|&p| (q - p).mag() <= r)
            })
            .collect()
    };
    let mut out = Vec::with_capacity(found.len());
    for &(j, f) in &found {
        let x = &eig.vectors[j * n..(j + 1) * n];
        let g = to_global(&qs, x);
        // x is K-normal (xᵀ Kc x = 1): the zone's share is its elements' own energy.
        let mut ez = 0.0;
        for &e in &zone {
            let cell = a.cell(e);
            let coords: Vec<Vec3> = cell.iter().map(|&i| a.nodes[i]).collect();
            let ke = crate::stiffness(order, &coords, d.at(e), e, s.tol)?;
            let ue: Vec<f64> = cell.iter().flat_map(|&i| [g[i].x, g[i].y, g[i].z]).collect();
            let m3 = ke.n;
            for p in 0..m3 {
                let mut row = 0.0;
                for q in 0..m3 {
                    row += ke.k[p * m3 + q] * ue[q];
                }
                ez += ue[p] * row;
            }
        }
        let mut kx = vec![0.0; n];
        kc.mul(x, &mut kx)?;
        let total = dot(x, &kx);
        let share = if total > 0.0 { ez / total } else { 0.0 };
        out.push(Buckle { factor: if reversed { -f } else { f }, eta: eig.eta[j], shape: unit_shape(g), share, concentrated: share > LOCAL_SHARE });
    }
    let groups = groups_of(&out.iter().map(|b| b.factor).collect::<Vec<_>>());
    Ok(Buckling {
        modes: out,
        groups,
        reversed,
        reversed_unsettled,
        yield_factor: None,
        yield_withheld: false,
        yield_body: None,
        yield_away: false,
        checked,
        iterations,
        floor,
        dofs: n,
        elements,
        bytes: peak,
    })
}

/// The bytes a static result holds in its vectors (their capacities): the displacement, the Gauss-point stresses, the
/// nodal stresses and von Mises, the error estimate's recovered field and element errors, the reactions and the
/// coarse-mesh flags.
pub(crate) fn result_bytes(r: &crate::StudyResult) -> usize {
    let e = &r.estimate;
    r.displacement
        .capacity()
        .saturating_mul(core::mem::size_of::<Vec3>())
        .saturating_add(r.gauss.capacity().saturating_mul(core::mem::size_of::<(u32, crate::GaussStress)>()))
        .saturating_add(r.nodal_stress.capacity().saturating_mul(core::mem::size_of::<[f64; 6]>()))
        .saturating_add(r.nodal_von_mises.capacity().saturating_mul(F))
        .saturating_add(e.recovered.capacity().saturating_mul(core::mem::size_of::<[f64; 6]>()))
        .saturating_add(e.recovered_von_mises.capacity().saturating_mul(F))
        .saturating_add(e.eta_e.capacity().saturating_mul(F))
        .saturating_add(r.reactions.capacity().saturating_mul(core::mem::size_of::<crate::Reaction>()))
        .saturating_add(r.coarse.capacity().saturating_mul(core::mem::size_of::<crate::MeshTooCoarse>()))
}

/// A factor in words: 4 significant figures and "times the loads".
pub fn times(f: f64) -> String {
    format!("{} times the loads", sig4(libm::fabs(f)))
}

/// A LOWER bound in words: rounded DOWN to four significant figures, thousands grouped ("351,800"); [`FACTOR_MAX`] is
/// "a million".
pub fn lower4(v: f64) -> String {
    if v == FACTOR_MAX {
        return String::from("a million");
    }
    if !(v.is_finite()) || v <= 0.0 {
        return format!("{v}");
    }
    let mag = libm::floor(libm::log10(v)) as i32;
    let q = libm::pow(10.0, (mag - 3) as f64);
    let f = libm::floor(v / q) * q;
    if mag < 3 {
        let dec = (3 - mag) as usize;
        return format!("{f:.dec$}");
    }
    let digits = format!("{}", libm::round(f) as u64);
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// FEA-LOCAL-SHARE (SR1503): the part's thickness, rotation-free: sqrt(12 λ_min) of the volume-weighted second moment
/// of its elements' centroids about their mean (a box's smallest side exactly).
pub fn thickness_of(m: &volmesh_core::VolMesh) -> f64 {
    let (mut w, mut c) = (0.0f64, Vec3::ZERO);
    let mut own = [0.0f64; 9];
    let mut cs: Vec<(Vec3, f64)> = Vec::with_capacity(m.tets.len());
    for t in &m.tets {
        let p = [m.nodes[t[0] as usize], m.nodes[t[1] as usize], m.nodes[t[2] as usize], m.nodes[t[3] as usize]];
        let v = libm::fabs((p[1] - p[0]).dot((p[2] - p[0]).cross(p[3] - p[0]))) / 6.0;
        let q = (p[0] + p[1] + p[2] + p[3]) * 0.25;
        cs.push((q, v));
        w += v;
        c += q * v;
        // The tet's own second moment about its centroid: V / 20 Σ (v_i − q)(v_i − q)ᵀ (exact on a straight tet).
        for pi in &p {
            let d = [pi.x - q.x, pi.y - q.y, pi.z - q.z];
            for a in 0..3 {
                for b in 0..3 {
                    own[3 * a + b] += v / 20.0 * d[a] * d[b];
                }
            }
        }
    }
    if !(w > 0.0) {
        return 0.0;
    }
    let c = c * (1.0 / w);
    let mut g = [0.0f64; 9];
    for k in 0..9 {
        g[k] = own[k] / w;
    }
    for (q, v) in &cs {
        let d = [q.x - c.x, q.y - c.y, q.z - c.z];
        for a in 0..3 {
            for b in 0..3 {
                g[3 * a + b] += v * d[a] * d[b] / w;
            }
        }
    }
    let (vals, _) = jacobi_sym(&g, 3);
    libm::sqrt(12.0 * vals[0].max(0.0))
}

impl Buckling {
    /// FEA-BRACKET-FACE (SR1505): the result has a mode shape to draw. False on a direct-check bound with no mode (the
    /// lower bound, or nothing buckling either way): a face then paints the sentences only, over the part as designed
    /// (no motion legend, no mode keys, no deformed shape).
    pub fn draws(&self) -> bool {
        !self.modes.is_empty()
    }
}

impl Modal {
    /// SR1505: the result has a mode shape to draw (a part whose every asked mode is a free motion has none).
    pub fn draws(&self) -> bool {
        !self.modes.is_empty()
    }
}

/// The buckling result's sentences.
pub fn buckling_lines(b: &Buckling) -> Vec<String> {
    buckling_lines_of(b, &|i| format!("body {}", i + 1))
}

/// [`buckling_lines`] of glued bodies (SR1705): `name` gives each its name in the study's order.
pub fn buckling_lines_of(b: &Buckling, name: &dyn Fn(usize) -> String) -> Vec<String> {
    let mut out = Vec::new();
    // SR1502: the direct check's words (only when the forward search did not settle).
    let how = |c: &Checked| {
        format!(
            "how this was checked: the search for a buckle did not settle in {} steps, so the part's stiffness under the loads at that size was worked out directly{}: it stayed firm in every direction{}, with room to spare past the arithmetic's own rounding",
            c.steps,
            if c.by.is_some() { format!(", {} times, narrowing in on where it stops being firm", c.factors) } else { String::new() },
            if c.by.is_some() { " below that" } else { "" }
        )
    };
    let certified = b.checked.as_ref().filter(|c| c.by.is_none());
    let bracket = b.checked.as_ref().filter(|c| c.by.is_some());
    if b.reversed {
        let head = match certified {
            Some(c) => format!("it does not buckle under these loads: checked directly up to {} times them", lower4(c.below)),
            None => String::from("it does not buckle under these loads"),
        };
        match (b.modes.first(), b.reversed_unsettled) {
            (_, Some(cap)) => out.push(format!(
                "{head}; under the reversed loads the search did not settle in {cap} steps (study the reversed loads as their own study)"
            )),
            (Some(m), None) => out.push(format!("{head}; under the reversed loads it buckles at {}", times(m.factor))),
            (None, None) if certified.is_some() => out.push(format!("{head}; nor under them reversed")),
            (None, None) => out.push(String::from("it does not buckle under these loads, nor under them reversed")),
        }
        if let Some(c) = certified {
            out.push(how(c));
        }
    }
    if let Some(c) = bracket {
        out.push(format!(
            "it does not buckle below {} times these loads; somewhere above that the check stops holding, and whether that is a buckle of the part or only of a held edge could not be told",
            lower4(c.below)
        ));
        out.push(how(c));
    }
    for &(first, count) in &b.groups {
        let m = &b.modes[first];
        let dir = if b.reversed { " reversed" } else { "" };
        let head = if count == 1 { format!("mode {}", first + 1) } else { format!("modes {}-{}", first + 1, first + count) };
        let pair = match count {
            1 => String::new(),
            2 => String::from(", a pair: any mix of their shapes buckles alike; the shape drawn is one of them"),
            _ => String::from(", a group: any mix of their shapes buckles alike; the shape drawn is one of them"),
        };
        out.push(format!("{head}: buckles at {}{dir}{pair}", times(m.factor)));
        for k in first..first + count {
            if b.modes[k].concentrated {
                out.push(format!(
                    "mode {}: most of its bending is close to a held face or a sharp inside corner; the number may shift on a finer mesh: check it",
                    k + 1
                ));
            }
        }
    }
    // SR1506: every settled mode is a buckle (nothing is dismissed).
    let first_real = b.modes.first().map(|m| libm::fabs(m.factor));
    let own = b.yield_body.map(name);
    match (b.yield_factor, first_real, b.reversed) {
        (_, _, true) => {}
        // SR1705: of several bodies the lowest factor is one body's, and where a place does not settle it is read away from it: enough
        // to say that body yields first, never enough to say that nothing yields before the buckle.
        (Some(y), f, false) if own.is_some() && f.or(bracket.map(|c| c.below)).is_some_and(|f| y < f) => {
            let body = own.as_deref().unwrap_or_default();
            let read = if b.yield_away { ", read away from the places where the stress does not settle," } else { "" };
            out.push(format!(
                "yields first, in {body}: at {} its peak stress{read} reaches its own design strength; {}",
                times(y),
                match f {
                    Some(f) => format!("the whole would buckle at {}", times(f)),
                    None => format!("the whole does not buckle below {} times these loads", lower4(bracket.map_or(0.0, |c| c.below))),
                }
            ));
        }
        (y, Some(f), false) if b.yield_away => out.push(format!(
            "it buckles at {}; whether it yields first cannot be said: a stress does not settle somewhere (a sharp corner, the edge of a held face or of a bond){}",
            times(f),
            y.map_or(String::new(), |y| format!("; away from such places the first to yield is {}, at {}", own.as_deref().unwrap_or_default(), times(y)))
        )),
        (Some(y), Some(f), false) if own.is_some() => out.push(format!(
            "it buckles before it yields: it buckles at {}; the peak stress reaches a body's design strength only at {}, in {}",
            times(f),
            times(y),
            own.as_deref().unwrap_or_default()
        )),
        (None, Some(f), false) if b.yield_withheld => out.push(format!(
            "it buckles at {}; whether it yields first cannot be said from the highest stress, which is where the stress does not settle (a sharp corner or the edge of a held face)",
            times(f)
        )),
        (Some(y), Some(f), false) if y < f => out.push(format!(
            "yields first: at {} the peak stress reaches the design strength; it would buckle at {}",
            times(y),
            times(f)
        )),
        (Some(y), Some(f), false) => out.push(format!(
            "it buckles before it yields: it buckles at {}; the peak stress reaches the design strength only at {}",
            times(f),
            times(y)
        )),
        // SR1502 (N5): with only a lower bound, yields-first only from a figure the static peak allows, below it.
        (Some(y), None, false) if !b.yield_withheld && bracket.is_some_and(|c| y < c.below) => out.push(format!(
            "yields first: at {} the peak stress reaches the design strength; it does not buckle below {} times these loads",
            times(y),
            lower4(bracket.map_or(0.0, |c| c.below))
        )),
        _ => {}
    }
    out.push(String::from("a perfect part: a real one with small flaws buckles lower (a column a little, a thin shell far lower)"));
    out.push(String::from("linear, small displacement; not yet: imperfections, plasticity, contact, post-buckling"));
    out
}

/// One buckling mode's own lines under the drawing (never a bound: a buckling factor may rise or fall with the mesh).
pub fn buckle_lines(b: &Buckling, j: usize) -> Vec<String> {
    let m = &b.modes[j];
    vec![
        format!("shown: buckling mode {} of {}, {}{}", j + 1, b.modes.len(), times(m.factor), if m.factor < 0.0 { " reversed" } else { "" }),
        format!("solver: residual {:.0e} of the matrices{}", m.eta, if b.floor { " (as far as the arithmetic allows)" } else { "" }),
    ]
}

/// FEA-KINDS (SR1494): how far mode `j`'s value (`what`: "frequency" or "factor") can be trusted, in words: its change
/// against the coarser mesh (twice the element size) and, when run, the one four times coarser; never "accurate". With
/// no coarser value, `why` (the caller's reason).
pub fn trust_lines(what: &str, fine: &[f64], coarse: Option<&[f64]>, third: Option<&[f64]>, why: Option<&str>, j: usize) -> Vec<String> {
    let mut out = Vec::new();
    let change = |other: f64| -> String {
        let r = (other - fine[j]) / libm::fabs(fine[j]);
        if libm::fabs(r) < 5e-5 {
            String::from("the same to four figures")
        } else {
            format!("{:.2} % {}", 100.0 * libm::fabs(r), if r > 0.0 { "higher" } else { "lower" })
        }
    };
    match coarse {
        Some(c) if j < c.len() => {
            let mut s = format!("trust: on the coarser mesh (twice the element size) this {what} was {}", change(c[j]));
            if let Some(t) = third.filter(|t| j < t.len()) {
                s.push_str(&format!("; on one four times coarser, {}", change(t[j])));
            }
            out.push(s);
        }
        Some(_) => out.push(format!("trust: the coarser mesh has fewer modes; this {what} was not compared")),
        None => out.push(format!("trust: not checked on a coarser mesh: {}", why.unwrap_or("not run"))),
    }
    out
}
