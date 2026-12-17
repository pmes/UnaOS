// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-KINDS (LEDGER SR1492-SR1494): THE OTHER TESTS A DESIGN TAKES. A study names its kind ([`Kind`]): the linear
//! static stress of [`crate::run`], NATURAL FREQUENCIES (will it ring or shake apart: the lowest modes and their shapes,
//! [`run_modal_watched`]) or LINEAR BUCKLING (will a slender part fold before it yields: the factor by which the loads
//! may be multiplied before the first buckle, [`run_buckling_watched`]). Both rest on what the static study already
//! builds: the mesh, K, the supports' node frames and their elimination (`solve::constrained`), smoothed aggregation, the
//! byte rule; the eigen road is geom_core's LOBPCG.
//!
//! NATURAL FREQUENCIES: K x = ω² M x on the free DOF. M is the CONSISTENT T10 mass ρ ∫ N_a N_b dV (TET11, degree 4: exact
//! on a straight T10; T4 on TET4), node-scalar times the 3 x 3 identity, assembled on K's own pattern and eliminated
//! through the same node frames as K (a held DOF's row and column dropped, its diagonal 0). The density is
//! material_core's, in its published unit; a material that states none refuses (`MaterialField { Density }`: absent,
//! never invented). The supports' FREE MOTIONS (the null space of the 6 x 6 support matrix that `rigid_modes` reads,
//! the same threshold `Tol.ang`) are built exactly, M-orthonormalised and deflated: a part that is not held, or not fully
//! held, is SAID to move so many ways without bending (fea_core `FreeMode`, the static refusal's own words), never
//! reported as a frequency of 0.0001 Hz. The preconditioner is one SA V-cycle on K + σ M (σ = [`SHIFT_REL`] times the
//! stiffness-to-mass scale, only when a motion is free: K alone is then singular). A computed mode under [`ZERO_REL`]
//! times the scale is a free motion the support matrix did not see, said as such (FEA-KINDS K4: measured against the
//! free bar's rigid quotients and a nearly free part's real first mode, tests/kinds_modal.rs).
//!
//! THE RESULTS. Each mode: its frequency in Hz (√λ / 2π; K in N/mm over M in tonnes is 1/s²), its backward error η
//! (geom_core LOBPCG's, of record), its shape (global frame, scaled so its largest motion is 1: a mode has no size) and
//! its effective-mass fractions in x, y and z, (φᵀ M r)² / (φᵀ M φ · m_total) with r a unit translation and m_total the
//! part's mass ρ V. Modes within [`PAIR_REL`] of each other are ONE GROUP (a pair on a square bar: any mix of the two
//! shapes is a mode; the shape drawn is one of them, not the only one).
//!
//! Undamped, linear, small motion. Not yet: damping, forced response, pre-stress, fatigue, heat, contact, plasticity.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::linalg::lobpcg::{LOBPCG_ETA, LOBPCG_MAX_ITER, Pencil, lobpcg_bytes, lobpcg_watched};
use geom_core::linalg::sa::Sa;
use geom_core::linalg::{EnvelopeFactor, SolveRefusal, SymCsr, jacobi_sym, norm_inf};
use geom_core::{Mat3, Vec3};
use material_core::Derived;

use crate::assemble::{assemble_watched, constitutive};
use crate::quad::{TET4, TET11};
use crate::shape::{Order, shape};
use crate::study::{Active, Progress, Stage, Study};
use crate::support::{self, FreeMode, Frames};
use crate::{FeaError, jacobian};

/// The most modes a study may ask for (each costs a block column of every vector LOBPCG holds).
pub const MODES_MAX: usize = 20;
/// The modes a natural-frequency study asks for when its statement names none.
pub const MODES_DEFAULT: usize = 6;
/// The buckling modes asked for when the statement names none.
pub const BUCKLING_MODES_DEFAULT: usize = 1;
/// LOBPCG's guard columns beyond the asked modes (the block is modes + 4: FEA-KINDS MEASURE).
pub const GUARD: usize = 4;
/// Two frequencies (or factors) within this relative gap are one group: a pair, a triple.
pub const PAIR_REL: f64 = 1e-3;
/// A computed eigenvalue under this times the stiffness-to-mass scale (mean K diagonal over mean M diagonal: an element's
/// own highest ω², about 1e15 1/s² on a steel part meshed at millimetres) is a motion the arithmetic cannot tell from
/// a free one (FEA-KINDS K4). MEASURED (tests/kinds_modal.rs): a free bar's rigid motions sit near 1e-19 of the scale
/// (rounding), a nearly free part's real first mode (a 1 x 1 x 100 steel rod held at one end, 81 Hz) near 1e-10. The
/// design's 1e-6 would have called that real mode free; 1e-12 sits between them with two decades either side.
pub const ZERO_REL: f64 = 1e-12;
/// The preconditioner's shift when a motion is free: σ = this times the stiffness-to-mass scale (Kc alone is singular
/// then; σ M keeps the smoothed-aggregation cycle positive definite).
pub const SHIFT_REL: f64 = 1e-8;
/// A mode shape is drawn with its largest motion this fraction of the part's bounding diagonal (a mode has no size).
pub const SHAPE_DRAWN: f64 = 0.10;

const F: usize = core::mem::size_of::<f64>();
const W: usize = core::mem::size_of::<usize>();

/// What a study computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Linear static stress ([`crate::run`]).
    Static,
    /// The lowest `modes` natural frequencies and their shapes.
    Modal { modes: usize },
    /// The lowest `modes` linear buckling factors of the study's loads and their shapes.
    Buckling { modes: usize },
}

impl Kind {
    /// "stress", "natural frequencies, 6 modes", "buckling, 1 mode".
    pub fn words(&self) -> String {
        let m = |n: usize| if n == 1 { String::from("1 mode") } else { format!("{n} modes") };
        match self {
            Kind::Static => String::from("stress"),
            Kind::Modal { modes } => format!("natural frequencies, {}", m(*modes)),
            Kind::Buckling { modes } => format!("buckling, {}", m(*modes)),
        }
    }
    /// The statement's word: "static", "modal", "buckling".
    pub fn word(&self) -> &'static str {
        match self {
            Kind::Static => "static",
            Kind::Modal { .. } => "modal",
            Kind::Buckling { .. } => "buckling",
        }
    }
}

/// One natural mode.
#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    /// ω² (1/s²).
    pub lambda: f64,
    /// The frequency (Hz).
    pub hz: f64,
    /// The backward error of the pair (geom_core LOBPCG's, of record).
    pub eta: f64,
    /// The shape in the global frame, per node, its largest motion 1.
    pub shape: Vec<Vec3>,
    /// The effective-mass fractions in x, y, z (of the part's whole mass).
    pub mass: [f64; 3],
}

/// A natural-frequency study's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Modal {
    pub modes: Vec<Mode>,
    /// The groups, in order: (first mode, how many); a group of 2 is a pair.
    pub groups: Vec<(usize, usize)>,
    /// The motions the supports leave free (deflated, never frequencies), in the static refusal's words.
    pub free: Vec<FreeMode>,
    /// How many single motions `free` names (0 to 6).
    pub free_count: usize,
    /// Computed modes under [`ZERO_REL`] of the scale: free motions the support matrix did not see (removed from
    /// `modes`).
    pub zero: usize,
    /// The part's mass (tonnes) and the density it came from (t/mm³, recalled or checked).
    pub mass_total: f64,
    pub density: Derived<f64>,
    /// No element is curved: every frequency is at or above the true one of this meshed shape, so refinement can only
    /// bring it down (the Rayleigh-Ritz bound: conforming T10, consistent mass, exact quadrature).
    pub straight: bool,
    /// The study had loads, which a natural-frequency study does not use (no pre-stress yet).
    pub loads_ignored: bool,
    pub iterations: usize,
    /// LOBPCG stopped at the rounding floor.
    pub floor: bool,
    pub dofs: usize,
    pub elements: usize,
    /// The most bytes the study held at once, stage by stage, each figure checked against the budget before its
    /// allocation (the static rule, FEA-RESULT-BYTES).
    pub bytes: usize,
    /// The stiffness-to-mass scale (1/s²) the zero and shift rules are relative to.
    pub scale: f64,
}

/// Every mode, frequency and fraction in the order shown, with each group's words: the sentences a face shows.
impl Modal {
    /// The largest motion's drawn size (mm) for a part of bounding diagonal `diag`.
    pub fn drawn(diag: f64) -> f64 {
        SHAPE_DRAWN * diag
    }
}

/// The frequency under which a computed mode is not told from a free motion (√(ZERO_REL · scale) / 2π).
pub fn zero_hz(scale: f64) -> f64 {
    libm::sqrt(ZERO_REL * scale) / (2.0 * core::f64::consts::PI)
}

/// The frequency in words: 4 significant figures, "Hz".
pub fn hz_words(hz: f64) -> String {
    format!("{} Hz", sig4(hz))
}

/// Four significant figures, plain.
pub fn sig4(v: f64) -> String {
    if !(v.is_finite()) || v == 0.0 {
        return format!("{v}");
    }
    let mag = libm::floor(libm::log10(libm::fabs(v))) as i32;
    let dec = (3 - mag).max(0) as usize;
    format!("{v:.dec$}")
}

/// The result's sentences (FEA-KINDS: the words a face shows, built here; the face only paints them).
pub fn modal_lines(m: &Modal) -> Vec<String> {
    let mut out = Vec::new();
    if m.free_count > 0 {
        let held = m.free_count < 6;
        let ways: Vec<String> = m.free.iter().map(|f| format!("{f}")).collect();
        if held {
            out.push(format!(
                "it is not fully held: it can move {} way{} without bending ({}): 0 Hz, not counted among the frequencies",
                m.free_count,
                if m.free_count == 1 { "" } else { "s" },
                ways.join("; ")
            ));
        } else {
            out.push(String::from(
                "it is not held: it can move 6 ways without bending (0 Hz, not counted among the frequencies); the frequencies are of the part shaking itself",
            ));
        }
    }
    if m.zero > 0 {
        out.push(format!(
            "{} more motion{} below {}: the arithmetic cannot tell {} from a free motion, so {} not counted among the frequencies",
            m.zero,
            if m.zero == 1 { "" } else { "s" },
            hz_words(zero_hz(m.scale)),
            if m.zero == 1 { "it" } else { "them" },
            if m.zero == 1 { "it is" } else { "they are" }
        ));
    }
    for &(first, count) in &m.groups {
        let f = &m.modes[first];
        if count == 1 {
            out.push(format!("mode {}: {}", first + 1, hz_words(f.hz)));
        } else {
            let last = &m.modes[first + count - 1];
            let what = if count == 2 { "a pair" } else { "a group" };
            let (lo, hi) = (hz_words(f.hz), hz_words(last.hz));
            let at = if lo == hi { lo } else { format!("{lo} to {hi}") };
            out.push(format!(
                "modes {}-{}: {at}, {what}: any mix of their shapes is a mode too; the shape drawn is one of them, not the only one",
                first + 1,
                first + count
            ));
        }
    }
    let sum = |d: usize| m.modes.iter().map(|x| x.mass[d]).sum::<f64>();
    if m.free_count == 6 {
        out.push(String::from("a part held by nothing shakes about its own centre: its modes move none of its mass as a whole"));
    } else {
        out.push(format!(
            "the {} mode{} move {:.0} % of the mass in x, {:.0} % in y, {:.0} % in z",
            m.modes.len(),
            if m.modes.len() == 1 { "" } else { "s" },
            100.0 * sum(0),
            100.0 * sum(1),
            100.0 * sum(2)
        ));
    }
    if m.loads_ignored {
        out.push(String::from("the study's loads are not used by a natural-frequency study (no pre-stress: not yet)"));
    }
    out.push(String::from("undamped, linear, small motion; not yet: damping, forced response, fatigue, heat, contact, plasticity"));
    out
}

/// One mode's own line under the drawing: its frequency, its effective masses, the trust of its bound.
pub fn mode_lines(m: &Modal, j: usize) -> Vec<String> {
    let mut out = Vec::new();
    let x = &m.modes[j];
    out.push(format!("shown: mode {} of {}, {}", j + 1, m.modes.len(), hz_words(x.hz)));
    if m.free_count < 6 {
        out.push(format!(
            "it moves {:.0} % of the mass in x, {:.0} % in y, {:.0} % in z",
            100.0 * x.mass[0],
            100.0 * x.mass[1],
            100.0 * x.mass[2]
        ));
    }
    if m.straight {
        out.push(String::from("this frequency can only come down as the mesh is refined"));
    }
    out.push(format!("solver: residual {:.0e} of the matrices{}", x.eta, if m.floor { " (as far as the arithmetic allows)" } else { "" }));
    out
}

/// The node's rotation Q (columns its frame directions), or None for the global frame.
fn rot_t(q: &Option<Mat3>, v: Vec3) -> Vec3 {
    match q {
        None => v,
        Some(m) => m.transpose().mul_vec3(v),
    }
}

fn rot(q: &Option<Mat3>, v: Vec3) -> Vec3 {
    match q {
        None => v,
        Some(m) => m.mul_vec3(v),
    }
}

/// The node frames and the held flags in them (solve.rs's rule).
pub(crate) fn held_of(fr: &Frames) -> (Vec<Option<Mat3>>, Vec<bool>) {
    let qs: Vec<Option<Mat3>> = fr.nodes.iter().map(|nf| nf.rotation()).collect();
    let mut held = vec![false; 3 * fr.nodes.len()];
    for (i, nf) in fr.nodes.iter().enumerate() {
        for c in 0..3 {
            held[3 * i + c] = if qs[i].is_some() { c < nf.n } else { nf.holds_axis(c) };
        }
    }
    (qs, held)
}

/// THE NODE-SCALAR MATRIX on K's pattern: the entries (r, c), c >= r, c ≡ r (mod 3) of K, filled from each element's
/// k x k scalar matrix `s(e)` times the 3 x 3 identity. The bytes (row starts, columns, values, one element matrix) are
/// checked against `left` before they are allocated; returns the matrix and its bytes.
pub(crate) fn scalar_on(
    k: &SymCsr,
    a: &Active,
    left: usize,
    too_large: &dyn Fn(usize) -> FeaError,
    s: &mut dyn FnMut(usize, &[usize], &mut [[f64; 10]; 10]) -> Result<(), FeaError>,
) -> Result<(SymCsr, usize), FeaError> {
    let n = k.n();
    let mut nnz = 0usize;
    for r in 0..n {
        nnz += k.row(r).0.iter().filter(|&&c| c % 3 == r % 3).count();
    }
    let bytes = SymCsr::csr_bytes(n, nnz).saturating_add(n.saturating_add(1).saturating_mul(W));
    if bytes > left {
        return Err(too_large(bytes));
    }
    let mut row_start = vec![0usize; n + 1];
    let mut col = Vec::with_capacity(nnz);
    for r in 0..n {
        col.extend(k.row(r).0.iter().copied().filter(|&c| c % 3 == r % 3));
        row_start[r + 1] = col.len();
    }
    let mut val = vec![0.0f64; nnz];
    let m = a.order.nodes();
    let mut e_mat = [[0.0f64; 10]; 10];
    for e in 0..a.elements() {
        let cell = a.cell(e);
        for row in e_mat.iter_mut() {
            *row = [0.0; 10];
        }
        s(e, cell, &mut e_mat)?;
        for p in 0..m {
            for q in 0..m {
                for d in 0..3 {
                    let (r, c) = (3 * cell[p] + d, 3 * cell[q] + d);
                    if r > c {
                        continue;
                    }
                    let cols = &col[row_start[r]..row_start[r + 1]];
                    if let Ok(at) = cols.binary_search(&c) {
                        val[row_start[r] + at] += e_mat[p][q];
                    }
                }
            }
        }
    }
    Ok((SymCsr::from_parts(n, row_start, col, val)?, bytes))
}

/// The consistent mass's element matrix ρ ∫ N_a N_b dV (TET11 on T10, TET4 on T4) and the element's volume.
pub(crate) fn mass_element(order: Order, coords: &[Vec3], rho: f64, e: usize, out: &mut [[f64; 10]; 10]) -> Result<f64, FeaError> {
    let rule = match order {
        Order::T4 => &TET4,
        Order::T10 => &TET11,
    };
    let m = order.nodes();
    let mut vol = 0.0;
    for (q, (p, w)) in rule.points.iter().enumerate() {
        let sh = shape(order, [p[1], p[2], p[3]]);
        let det = jacobian(coords, &sh.dn[..m]).determinant();
        if !(det > 0.0) || !det.is_finite() {
            return Err(FeaError::ElementInverted { element: e, point: q, det_j: det });
        }
        let dv = w * det / 6.0;
        vol += dv;
        for a in 0..m {
            for b in 0..m {
                out[a][b] += rho * dv * sh.n[a] * sh.n[b];
            }
        }
    }
    Ok(vol)
}

/// The motions the supports leave free: the null space of the 6 x 6 support matrix `rigid_modes` reads (the same
/// centre, length and `Tol.ang` threshold), each as a twist (t, ω / l).
fn free_twists(a: &Active, fr: &Frames, tol: geom_core::Tol) -> (Vec<(Vec3, Vec3)>, Vec3) {
    let (c, l) = support::centre(a);
    let l = if l > 0.0 { l } else { 1.0 };
    let mut g = [0.0f64; 36];
    for (i, nf) in fr.nodes.iter().enumerate() {
        let r = a.nodes[i] - c;
        for d in &nf.d[..nf.n] {
            let m = r.cross(*d) * (1.0 / l);
            let row = [d.x, d.y, d.z, m.x, m.y, m.z];
            for p in 0..6 {
                for q in 0..6 {
                    g[6 * p + q] += row[p] * row[q];
                }
            }
        }
    }
    let (vals, vecs) = jacobi_sym(&g, 6);
    let lmax = vals[5];
    let free = (0..6)
        .filter(|&j| !(vals[j] > tol.ang * lmax) || lmax <= 0.0)
        .map(|j| {
            let v: [f64; 6] = core::array::from_fn(|i| vecs[6 * i + j]);
            (Vec3::new(v[0], v[1], v[2]), Vec3::new(v[3], v[4], v[5]) * (1.0 / l))
        })
        .collect();
    (free, c)
}

/// Kc + σ Mc on the union of their patterns (each row's columns ascending).
fn shifted(kc: &SymCsr, mc: &SymCsr, sigma: f64) -> Result<SymCsr, FeaError> {
    let n = kc.n();
    let mut rs = vec![0usize; n + 1];
    let mut col = Vec::with_capacity(kc.nnz());
    let mut val = Vec::with_capacity(kc.nnz());
    for r in 0..n {
        let (kcol, kval) = kc.row(r);
        let (mcol, mval) = mc.row(r);
        let (mut i, mut j) = (0, 0);
        while i < kcol.len() || j < mcol.len() {
            let ci = kcol.get(i).copied().unwrap_or(usize::MAX);
            let cj = mcol.get(j).copied().unwrap_or(usize::MAX);
            if ci == cj {
                col.push(ci);
                val.push(kval[i] + sigma * mval[j]);
                i += 1;
                j += 1;
            } else if ci < cj {
                col.push(ci);
                val.push(kval[i]);
                i += 1;
            } else {
                col.push(cj);
                val.push(sigma * mval[j]);
                j += 1;
            }
        }
        rs[r + 1] = col.len();
    }
    Ok(SymCsr::from_parts(n, rs, col, val)?)
}

/// The six rigid modes of a node row in its own frame (SA's near-null space), zero on a held row.
pub(crate) fn null_of<'a>(nodes: &'a [Vec3], qs: &'a [Option<Mat3>], held: &'a [bool]) -> impl Fn(usize, usize) -> f64 + 'a {
    let nn = qs.len();
    let mut c = Vec3::ZERO;
    for p in &nodes[..nn] {
        c += *p;
    }
    let c = c * (1.0 / nn.max(1) as f64);
    move |r: usize, col: usize| -> f64 {
        if held[r] {
            return 0.0;
        }
        let i = r / 3;
        let p = nodes[i] - c;
        let g = match col {
            0 => Vec3::new(1.0, 0.0, 0.0),
            1 => Vec3::new(0.0, 1.0, 0.0),
            2 => Vec3::new(0.0, 0.0, 1.0),
            3 => Vec3::new(0.0, -p.z, p.y),
            4 => Vec3::new(p.z, 0.0, -p.x),
            _ => Vec3::new(-p.y, p.x, 0.0),
        };
        let l = rot_t(&qs[i], g);
        [l.x, l.y, l.z][r % 3]
    }
}

fn dot(x: &[f64], y: &[f64]) -> f64 {
    let mut s = 0.0;
    for i in 0..x.len() {
        s += x[i] * y[i];
    }
    s
}

/// A node-frame vector (local, node-major) to global per-node motions.
pub(crate) fn to_global(qs: &[Option<Mat3>], x: &[f64]) -> Vec<Vec3> {
    (0..qs.len()).map(|i| rot(&qs[i], Vec3::new(x[3 * i], x[3 * i + 1], x[3 * i + 2]))).collect()
}

/// Scale a shape so its largest motion is 1.
pub(crate) fn unit_shape(mut u: Vec<Vec3>) -> Vec<Vec3> {
    let m = u.iter().fold(0.0f64, |m, v| m.max(v.mag()));
    if m > 0.0 {
        for v in u.iter_mut() {
            *v = *v * (1.0 / m);
        }
    }
    u
}

/// Group consecutive values within [`PAIR_REL`] of each other.
pub fn groups_of(v: &[f64]) -> Vec<(usize, usize)> {
    let mut g: Vec<(usize, usize)> = Vec::new();
    for j in 0..v.len() {
        match g.last_mut() {
            Some((first, count)) if libm::fabs(v[j] - v[*first + *count - 1]) <= PAIR_REL * libm::fabs(v[*first + *count - 1]) => *count += 1,
            _ => g.push((j, 1)),
        }
    }
    g
}

/// NATURAL FREQUENCIES: the lowest `modes` of the study's part under its supports (its loads unused), through the
/// same resolution and byte rule as [`crate::run_watched`]. `watch` is asked at the stages' starts, through the assembly,
/// and before every LOBPCG step (`Stage::Modes { step }`); false stops: `Stopped`, nothing held. Refusals: `Modes`
/// (outside 1..=[`MODES_MAX`]), the resolution's own, `Material(MaterialField { Density })` (no density: absent, not
/// invented), `TooLarge` (the stage's figure, before it is allocated), `EigenNotSettled` (LOBPCG's cap: no frequency of an
/// unsettled block), `TooFewFree` (fewer free DOF than the modes asked).
pub fn run_modal_watched(s: &Study, modes: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Modal, FeaError> {
    if modes == 0 || modes > MODES_MAX {
        return Err(FeaError::Modes { asked: modes, max: MODES_MAX });
    }
    if crate::thermal::delta(s).is_some() {
        return Err(FeaError::TemperatureInKind { kind: "a frequency study" });
    }
    let (a, frames) = crate::study::resolved(s)?;
    let d = constitutive(s.material, s.build.as_ref())?;
    let rho = s.material.density()?;
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    let base = a.bytes().saturating_add(frames.bytes());
    if base > s.budget {
        return Err(too_large(base));
    }
    let mut peak = base;
    if !watch(Progress { stage: Stage::Assembling, fraction: Some(0.0), work: None }) {
        return Err(FeaError::Stopped { stage: Stage::Assembling });
    }
    let mut asm_watch = |x: f64| watch(Progress { stage: Stage::Assembling, fraction: Some(x), work: None });
    let asm = assemble_watched(a.order, a.nodes, &a.cells, &d, s.tol, s.budget.saturating_sub(base), &mut asm_watch).map_err(|e| match e {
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
    for r in 0..n {
        diag += k.row(r).1[0];
    }
    let dmean = diag / n as f64;
    // M on K's pattern, beside K.
    let mut vol = 0.0;
    let order = a.order;
    let (m_full, m_bytes) = scalar_on(&k, &a, s.budget.saturating_sub(held_k), &|b| too_large(held_k.saturating_add(b)), &mut |e, cell, out| {
        let coords: Vec<Vec3> = cell.iter().map(|&i| a.nodes[i]).collect();
        vol += mass_element(order, &coords, rho.value, e, out)?;
        Ok(())
    })?;
    let held_km = held_k.saturating_add(m_bytes);
    peak = peak.max(held_km);
    let straight = (0..elements).all(|e| crate::is_straight(&a.coords(e), s.tol));
    // Kc, then K dropped; Mc, then M dropped.
    let (kc, p1) = crate::solve::constrained(&k, &qs, &held, dmean, false, None, held_km, s.budget, &too_large)?;
    peak = peak.max(p1);
    drop(k);
    let held_kc = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, kc.nnz())).saturating_add(m_bytes);
    let (mc, p2) = crate::solve::constrained(&m_full, &qs, &held, 0.0, true, None, held_kc, s.budget, &too_large)?;
    peak = peak.max(p2);
    drop(m_full);
    let mut now = base.saturating_add(side).saturating_add(SymCsr::csr_bytes(n, kc.nnz())).saturating_add(SymCsr::csr_bytes(n, mc.nnz()));
    let mut mdiag = 0.0;
    let mut kdiag = 0.0;
    let mut nfree = 0usize;
    for r in 0..n {
        if !held[r] {
            mdiag += mc.row(r).1[0];
            kdiag += kc.row(r).1[0];
            nfree += 1;
        }
    }
    if nfree < modes {
        return Err(FeaError::TooFewFree { free: nfree, asked: modes });
    }
    let scale = if mdiag > 0.0 { kdiag / mdiag } else { 1.0 };
    // The free motions, exact, M-orthonormal.
    let (twists, c) = free_twists(&a, &frames, s.tol);
    let free = support::rigid_modes(&a, &frames, s.tol);
    let free_count = free.iter().map(|f| f.count()).sum::<usize>();
    let fv_bytes = twists.len().saturating_mul(2).saturating_mul(n).saturating_mul(F);
    if now.saturating_add(fv_bytes) > s.budget {
        return Err(too_large(now.saturating_add(fv_bytes)));
    }
    let mut fvs: Vec<Vec<f64>> = Vec::with_capacity(twists.len());
    let mut mfs: Vec<Vec<f64>> = Vec::with_capacity(twists.len());
    for (t, w) in &twists {
        let mut v = vec![0.0f64; n];
        for i in 0..nodes {
            let u = rot_t(&qs[i], *t + w.cross(a.nodes[i] - c));
            for (k3, x) in [u.x, u.y, u.z].into_iter().enumerate() {
                v[3 * i + k3] = if held[3 * i + k3] { 0.0 } else { x };
            }
        }
        for (q, mq) in fvs.iter().zip(&mfs) {
            let h = dot(&v, mq);
            for i in 0..n {
                v[i] -= h * q[i];
            }
        }
        let mut mv = vec![0.0f64; n];
        mc.mul(&v, &mut mv)?;
        let nn = libm::sqrt(dot(&v, &mv).max(0.0));
        if nn > 0.0 {
            v.iter_mut().for_each(|x| *x /= nn);
            mv.iter_mut().for_each(|x| *x /= nn);
            fvs.push(v);
            mfs.push(mv);
        }
    }
    now = now.saturating_add(fv_bytes);
    peak = peak.max(now);
    // The preconditioner: SA on Kc, or on Kc + σ Mc when a motion is free.
    let pre = if fvs.is_empty() { None } else { Some(shifted(&kc, &mc, SHIFT_REL * scale)?) };
    if let Some(p) = &pre {
        now = now.saturating_add(SymCsr::csr_bytes(n, p.nnz()));
        if now > s.budget {
            return Err(too_large(now));
        }
        peak = peak.max(now);
    }
    let pk = pre.as_ref().unwrap_or(&kc);
    let null = null_of(a.nodes, &qs, &held);
    if !watch(Progress { stage: Stage::Modes { step: 0 }, fraction: Some(0.0), work: None }) {
        return Err(FeaError::Stopped { stage: Stage::Modes { step: 0 } });
    }
    let mut sa_watch = || true;
    let mut sa = match Sa::build_watched(pk, &null, &held, s.budget.saturating_sub(now), &mut sa_watch) {
        Ok(x) => x,
        Err(SolveRefusal::TooLarge { bytes, .. }) => return Err(too_large(now.saturating_add(bytes))),
        Err(e) => return Err(FeaError::Solve(e)),
    };
    peak = peak.max(now.saturating_add(sa.peak));
    now = now.saturating_add(sa.bytes);
    let block = (modes + GUARD).min(nfree.saturating_sub(fvs.len()).max(modes));
    let lb = lobpcg_bytes(n, modes, block);
    let shapes = modes.saturating_mul(nodes).saturating_mul(core::mem::size_of::<Vec3>());
    if now.saturating_add(lb).saturating_add(shapes) > s.budget {
        return Err(too_large(now.saturating_add(lb).saturating_add(shapes)));
    }
    let av = |x: &[f64], y: &mut [f64]| {
        let _ = kc.mul(x, y);
    };
    let bv = |x: &[f64], y: &mut [f64]| {
        let _ = mc.mul(x, y);
    };
    let p = Pencil { n, a: &av, b: &bv, a_inf: norm_inf(&kc, &mut vec![0.0; n]), b_inf: norm_inf(&mc, &mut vec![0.0; n]) };
    let proj = |v: &mut [f64]| {
        for i in 0..v.len() {
            if held[i] {
                v[i] = 0.0;
            }
        }
        for (q, mq) in fvs.iter().zip(&mfs) {
            let h = dot(v, mq);
            for i in 0..v.len() {
                v[i] -= h * q[i];
            }
        }
    };
    let mut t = |r: &[f64], z: &mut [f64]| sa.apply(pk, r, z);
    let mut stopped = false;
    let mut ew = |it: usize, _worst: f64| {
        let go = watch(Progress { stage: Stage::Modes { step: it }, fraction: Some((it as f64 / LOBPCG_MAX_ITER as f64).min(1.0)), work: None });
        stopped |= !go;
        go
    };
    let eig = match lobpcg_watched(&p, &mut t, &proj, modes, block, LOBPCG_ETA, LOBPCG_MAX_ITER, s.budget.saturating_sub(now), &mut ew) {
        Ok(e) => e,
        Err(SolveRefusal::Stopped { .. }) => return Err(FeaError::Stopped { stage: Stage::Modes { step: 0 } }),
        Err(SolveRefusal::NotConverged { iterations, residual }) => return Err(FeaError::EigenNotSettled { iterations, worst: residual }),
        Err(SolveRefusal::Dimension { got, .. }) => return Err(FeaError::TooFewFree { free: got, asked: modes }),
        Err(SolveRefusal::TooLarge { bytes, .. }) => return Err(too_large(now.saturating_add(bytes))),
        Err(e) => return Err(FeaError::Solve(e)),
    };
    let _ = stopped;
    peak = peak.max(now.saturating_add(eig.bytes).saturating_add(shapes));
    // The results: zero modes said, the rest as frequencies with shapes and effective masses.
    let mass_total = rho.value * vol;
    let mut out_modes = Vec::with_capacity(modes);
    let mut zero = 0;
    for j in 0..modes {
        let lam = eig.values[j];
        if lam < ZERO_REL * scale {
            zero += 1;
            continue;
        }
        let x = &eig.vectors[j * n..(j + 1) * n];
        let mut mx = vec![0.0f64; n];
        mc.mul(x, &mut mx)?;
        let xmx = dot(x, &mx);
        let mut frac = [0.0f64; 3];
        for (dir, fr) in frac.iter_mut().enumerate() {
            let e = [Vec3::X, Vec3::Y, Vec3::Z][dir];
            let mut g = 0.0;
            for i in 0..nodes {
                let l = rot_t(&qs[i], e);
                for (k3, v) in [l.x, l.y, l.z].into_iter().enumerate() {
                    if !held[3 * i + k3] {
                        g += v * mx[3 * i + k3];
                    }
                }
            }
            *fr = if xmx > 0.0 && mass_total > 0.0 { g * g / (xmx * mass_total) } else { 0.0 };
        }
        out_modes.push(Mode {
            lambda: lam,
            hz: libm::sqrt(lam) / (2.0 * core::f64::consts::PI),
            eta: eig.eta[j],
            shape: unit_shape(to_global(&qs, x)),
            mass: frac,
        });
    }
    let groups = groups_of(&out_modes.iter().map(|m| m.hz).collect::<Vec<_>>());
    Ok(Modal {
        modes: out_modes,
        groups,
        free,
        free_count,
        zero,
        mass_total,
        density: rho,
        straight,
        loads_ignored: !s.loads.is_empty(),
        iterations: eig.iterations,
        floor: eig.floor,
        dofs: n,
        elements,
        bytes: peak,
        scale,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// LINEAR BUCKLING (FEA-KINDS SR1493).
// ---------------------------------------------------------------------------------------------------------------------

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
    /// FEA-NO-BUCKLE (SR1502): the forward search did not settle and the direct check answered (None on every study
    /// whose search settled).
    pub checked: Option<Checked>,
    /// The static study's result (its stress, its peak, its safety).
    pub static_result: crate::StudyResult,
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
    if modes == 0 || modes > MODES_MAX {
        return Err(FeaError::Modes { asked: modes, max: MODES_MAX });
    }
    if crate::thermal::delta(s).is_some() {
        return Err(FeaError::TemperatureInKind { kind: "a buckling study" });
    }
    let r = crate::run_watched(s, watch)?;
    let (a, frames) = crate::study::resolved(s)?;
    let d = constitutive(s.material, s.build.as_ref())?;
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    // The static result is held beside everything that follows.
    let held_r = result_bytes(&r);
    let base = a.bytes().saturating_add(frames.bytes()).saturating_add(held_r);
    if base > s.budget {
        return Err(too_large(base));
    }
    let mut peak = base.max(r.cost.bytes);
    let mut asm_watch = |x: f64| watch(Progress { stage: Stage::Assembling, fraction: Some(x), work: None });
    let asm = assemble_watched(a.order, a.nodes, &a.cells, &d, s.tol, s.budget.saturating_sub(base), &mut asm_watch).map_err(|e| match e {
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
    let u = &r.displacement;
    let (kg, kg_bytes) = scalar_on(&k, &a, s.budget.saturating_sub(held_k), &|b| too_large(held_k.saturating_add(b)), &mut |e, cell, out| {
        let coords: Vec<Vec3> = cell.iter().map(|&i| a.nodes[i]).collect();
        let ue: Vec<f64> = cell.iter().flat_map(|&i| [u[i].x, u[i].y, u[i].z]).collect();
        geometric_element(order, &coords, &d.value, &ue, e, s.tol, out)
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
    for c in crate::peak::inside_edges(s.mesh, 180.0 + crate::peak::INSIDE_CORNER_DEG) {
        for &i in &c.nodes {
            if i < nodes {
                zone_node[i] = true;
            }
        }
    }
    // SR1503: the zone in millimetres of the part: an element whose centroid is within LOCAL_ZONE x the thickness of a
    // zone node (the nodes held hard, a suspect roller edge's, an inside edge's).
    let zone: Vec<usize> = if found.is_empty() {
        Vec::new()
    } else {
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
            let ke = crate::stiffness(order, &coords, &d.value, e, s.tol)?;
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
    let singular = crate::peak::singular_static(s, &r).is_some();
    let yield_factor = if singular { None } else { r.safety.as_ref().ok().and_then(|x| x.factor) };
    Ok(Buckling {
        modes: out,
        groups,
        reversed,
        reversed_unsettled,
        yield_factor,
        yield_withheld: singular,
        checked,
        static_result: r,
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
fn result_bytes(r: &crate::StudyResult) -> usize {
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
    match (b.yield_factor, first_real, b.reversed) {
        (_, _, true) => {}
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
