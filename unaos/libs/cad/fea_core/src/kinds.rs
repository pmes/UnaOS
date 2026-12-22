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

use crate::assemble::assemble_mats;
use crate::quad::{TET4, TET11};
use crate::shape::{Order, shape};
use crate::study::{Active, Progress, Stage, Study};
use crate::support::{self, FreeMode, Frames};
use crate::{FeaError, jacobian};

mod buckling; // SR1661
pub use buckling::*;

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

/// One body's part of a natural-frequency study's mass (FEA-BONDED-KINDS SR1704): its mass (tonnes) and the density it came
/// from (t/mm³, recalled or checked).
#[derive(Clone, Debug, PartialEq)]
pub struct BodyMass {
    pub mass: f64,
    pub density: Derived<f64>,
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
    /// The whole's mass (tonnes), and each body's own in the study's order (one, or the bodies glued together).
    pub mass_total: f64,
    pub masses: Vec<BodyMass>,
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
    let d = s.mats()?;
    // Each body's own density (SR1704): one body, one.
    let rho = s.materials().iter().map(|m| m.0.density()).collect::<Result<Vec<_>, _>>()?;
    let elements = a.elements();
    let n = a.dofs();
    let too_large = |bytes: usize| FeaError::TooLarge { elements, dofs: n, bytes, budget: s.budget };
    let base = a.bytes().saturating_add(frames.bytes()).saturating_add(s.parts.map_or(0, |p| p.bytes));
    if base > s.budget {
        return Err(too_large(base));
    }
    let mut peak = base;
    if !watch(Progress { stage: Stage::Assembling, fraction: Some(0.0), work: None }) {
        return Err(FeaError::Stopped { stage: Stage::Assembling });
    }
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
    for r in 0..n {
        diag += k.row(r).1[0];
    }
    let dmean = diag / n as f64;
    // M on K's pattern, beside K.
    let mut vol = vec![0.0; rho.len()];
    let order = a.order;
    let (m_full, m_bytes) = scalar_on(&k, &a, s.budget.saturating_sub(held_k), &|b| too_large(held_k.saturating_add(b)), &mut |e, cell, out| {
        let coords: Vec<Vec3> = cell.iter().map(|&i| a.nodes[i]).collect();
        let b = s.body_of(e);
        vol[b] += mass_element(order, &coords, rho[b].value, e, out)?;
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
    let masses: Vec<BodyMass> = rho.into_iter().zip(&vol).map(|(density, v)| BodyMass { mass: density.value * v, density }).collect();
    let mass_total = masses.iter().fold(0.0, |m, b| m + b.mass);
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
        masses,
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
