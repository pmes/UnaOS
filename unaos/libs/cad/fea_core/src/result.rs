// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! What a study returns: displacements, Gauss-point and recovered nodal stress, von Mises and principal stresses, the
//! worst point, the factor of safety, the outside-linear flag, the reactions and THE BALANCE CHECK, the strain energy
//! and the cost.
//!
//! NODAL RECOVERY is simple volume-weighted averaging: each element's OWN stress evaluated at the node (D B u_e with B
//! from `b_matrix` at the node's natural coordinates, exact for the element's linear (T10) or constant (T4) field),
//! averaged over the elements sharing the node with their volumes as weights. It is not superconvergent patch recovery
//! (Zienkiewicz-Zhu is plan arc A6's, with the estimator). At a geometry discontinuity (the held edge of a clamp, a
//! re-entrant corner) the average mixes elements around a singular point, so the value there depends on the mesh and does
//! not converge: a worst point on, or in an element touching, a Fixed face or a Point support is flagged `on_support`. At a material discontinuity it would smear the
//! jump; this file's study has one material, so there is none (a bonded study averages each body alone: crate::bonded).
//!
//! THE REPORTED FIELD is this average (`nodal_stress`, `nodal_von_mises`, `worst`, `safety`). VUGFEAESTIMATE (LEDGER
//! SR1335) adds the superconvergent patch recovery BESIDE it in [`ErrorEstimate`], with the worst point and the factor
//! of safety under that field and the gap between the two peaks: measured at every SR1333 sample point, neither field is
//! no worse than the other everywhere (the recovered one is better at the Kirsch hole, worse at the cantilever's free
//! surface in bending), so choosing one reported field is owed (FEA-FIELD-ONE, once graded meshes exist).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::{Precond, SymCsr};
use material_core::{Field, MaterialError, Strength, Voigt6};

use crate::FeaError;
use crate::assemble::Mats;
use crate::coarse::{MeshTooCoarse, coarse};
use crate::element::{GaussStress, b_matrix, gauss_stress_th, volume};
use crate::estimate::{self, Patches};
use crate::shape::{Order, T10_EDGES};
use crate::solve::Solved;
use crate::stress::{Principal, principal, von_mises};
use crate::study::{Active, Road, Study};
use crate::support::{Frames, centre};
use crate::thermal::Warm;

/// The node of the highest recovered von Mises stress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worst {
    pub node: usize,
    pub point: Vec3,
    pub von_mises: f64,
    pub principal: Principal,
    /// The node lies on a Fixed face or at a Point support, or in an element that touches one: a stress there is
    /// singular-suspect and mesh-dependent (the held edge of a clamp; measured on the cantilever, the averaged peak sits
    /// one element layer off the held face, inside the elements that touch it, so the flag reaches one element layer).
    /// A node held only by rollers is not flagged where the roller meets its neighbours at 90 degrees (a symmetry plane
    /// makes no singularity); on a roller edge meeting a free face at more than 90 + the study's `roller_edge_deg`
    /// (frictionless contact on part of a surface: 180 degrees) it is, with the same one-element widening (SR1335; the
    /// half-supported bar's peak sits on that edge and rises with refinement, tests/roller_edge.rs).
    pub on_support: bool,
}

/// Which failure criterion the factor of safety uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criterion {
    /// Ductile: S_y / von Mises (the strength is a yield strength).
    VonMises,
    /// Brittle or printed (no yield): S_u / the largest principal stress (Rankine).
    MaxPrincipal,
}

/// The factor of safety against material_core's design strength, where it governs, and what it assumes.
#[derive(Clone, Debug, PartialEq)]
pub struct Safety {
    /// strength / governing stress; `None` when the governing stress is not positive (MaxPrincipal with no tension).
    pub factor: Option<f64>,
    pub criterion: Criterion,
    pub strength: Strength,
    pub node: usize,
    pub at: Vec3,
    /// The governing node is singular-suspect (see [`Worst::on_support`]).
    pub on_support: bool,
    /// material_core's `StrengthNote` line (`printed: ...`), `None` for bulk material.
    pub note: Option<String>,
    /// The strength figure (or any figure of the study) is still recalled, not checked against its document.
    pub recalled: bool,
}

/// One outside-linear test: the measured `value`, the `limit` it is held to, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exceeds {
    pub value: f64,
    pub limit: f64,
    pub at: Vec3,
}

/// Which outside-linear test tripped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tripped {
    Strain,
    Displacement,
    Both,
}

/// The linear assumption no longer holds (plan §3.3): the peak strain past the yield strain, or a displacement past a
/// fraction of the body's size. A FLAG: the numbers are returned, marked beyond what a linear analysis can claim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutsideLinear {
    /// The peak recovered (averaged) nodal von Mises stress (MPa).
    pub peak: f64,
    /// The yield strength S_y (MPa); NaN when the material has none (then only the displacement test applies).
    pub yield_strength: f64,
    /// The strain test: the uniaxial-equivalent strain σ_vm / E at the worst node against `linear_strain` x S_y / E
    /// (isotropic E); with the default 1 it trips exactly where σ_vm > S_y (SR1333's test), so the von Mises yield
    /// surface is the criterion in every stress state. `None` for a material without a yield strength or Young's modulus.
    pub strain: Option<Exceeds>,
    /// The displacement test: the peak |u| against `linear_displacement` x the active nodes' bounding diagonal.
    pub displacement: Exceeds,
    pub tripped: Tripped,
}

/// The node of the largest displacement magnitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub node: usize,
    pub point: Vec3,
    pub value: f64,
}

/// The study's error ESTIMATE (VUGFEAESTIMATE, LEDGER SR1335; `crate::estimate` holds the method and its sources): the
/// energy-norm estimate of how wrong the displacement field may be, and the recovered field beside the reported one with
/// the gap between their peaks (how far the two peaks agree; FEAROUNDHOLE SR1410: not a bound on the peak's mesh
/// dependence). An estimate, not a bound.
#[derive(Clone, Debug, PartialEq)]
pub struct ErrorEstimate {
    /// The superconvergent patch recovery σ* per active node (Voigt, MPa): BESIDE the reported average.
    pub recovered: Vec<[f64; 6]>,
    pub recovered_von_mises: Vec<f64>,
    /// The worst point and the factor of safety read on the recovered field (the same rules as `worst` / `safety`).
    pub recovered_worst: Worst,
    pub recovered_safety: Result<Safety, MaterialError>,
    /// (recovered peak − reported peak) / reported peak, of the nodal von Mises.
    pub peak_gap: f64,
    /// η_e = sqrt(∫_e (σ* − σ_h) : S : (σ* − σ_h) dV) per element (sqrt(N mm)): where the mesh is too coarse.
    pub eta_e: Vec<f64>,
    /// η = sqrt(Σ η_e²).
    pub eta: f64,
    /// |u|_E = sqrt(2 × energy): sqrt(uᵀ K u), and of a body that grows (SR1907) the root of ∫ σ : S : σ dV; nought where it is free.
    pub energy_norm: f64,
    /// η / sqrt(|u|_E² + η²); None: the body grows and nothing resists it, so it holds no stress to be wrong about (SR1907).
    pub relative: Option<f64>,
    pub patches: Patches,
}

/// The reaction on one support: the force (N) and its moment about the balance centre (N mm). A node held by two
/// supports is counted on the first support in the study's order that holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    pub support: usize,
    pub force: Vec3,
    pub moment: Vec3,
    /// For a support on a cylinder (Cylinder, CylinderMoved, a Roller on a cylinder): the force split along the fitted
    /// axis, what a bolt or a pin is sized by (VUGFEASUPPORTS). None for every other support.
    pub pin: Option<PinReaction>,
}

/// A pin's reaction split along its fitted axis: `axial` = force · axis (N, signed along `axis`), `radial` the rest
/// (N, perpendicular to the axis: the shear the pin carries), its magnitude `shear` and unit direction `direction`
/// (zero when there is no radial force).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinReaction {
    pub axis: Vec3,
    pub point: Vec3,
    pub axial: f64,
    pub radial: Vec3,
    pub shear: f64,
    pub direction: Vec3,
}

/// The two work terms of the energy identity (Clapeyron's theorem restated for prescribed displacement, VUGFEASUPPORTS).
/// K u = f + r with r the reactions (zero on every free DOF up to the solve's residual), so the strain energy
/// U = ½ uᵀ K u = ½ (fᵀ u + Σ_i r_i · u_i) = ½ (`loads` + `supports`). With homogeneous supports r_i · u_i = 0 at every
/// held node (the reaction lies along the held directions, the displacement across them) and U = ½ fᵀ u alone; with a
/// moved support the reactions do work on its prescribed motion and `supports` carries it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Work {
    /// fᵀ u (N mm): the work of the applied loads.
    pub loads: f64,
    /// Σ_i r_i · u_i over the held nodes (N mm): the work of the reactions on the supports' displacement.
    pub supports: f64,
}

/// THE BALANCE CHECK: the applied force and moment (about `centre`) and the reactions'. The reactions are r = K u − f
/// projected onto each node's held directions, so F + R is exactly the rigid-body projection of the solve's residual
/// (its sum and its moment). That is ALL it sees: a self-equilibrated residual passes it, so a balanced result is not
/// thereby accurate; `Cost::residual` (the true relative residual) bounds the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Balance {
    pub centre: Vec3,
    pub applied_force: Vec3,
    pub applied_moment: Vec3,
    pub reaction_force: Vec3,
    pub reaction_moment: Vec3,
    /// |F + R| / S, S = Σ |f_i| (the sum of the nodal force magnitudes: one scale whether or not the loads have a net
    /// force) plus, VUGFEASUPPORTS, the reaction magnitudes at moved nodes (zero when nothing is prescribed).
    pub force_rel: f64,
    /// |M_F + M_R| / (S L + |M_F|), L the active nodes' bounding-box diagonal, S the force scale (Σ |f_i| plus the moved
    /// nodes' reaction magnitudes, VUGFEASUPPORTS).
    pub moment_rel: f64,
}

/// What the study cost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cost {
    pub nodes: usize,
    pub elements: usize,
    pub dofs: usize,
    /// Held DOF (in the node frames).
    pub constrained: usize,
    /// The peak bytes the study allowed itself.
    pub bytes: usize,
    /// The road that solved it.
    pub road: Road,
    /// The preconditioner PCG ran with; None on the envelope road.
    pub precond: Option<Precond>,
    /// PCG iterations (0 on the envelope road).
    pub iterations: usize,
    /// The TRUE relative residual |K_ff u − f| / |f| recomputed after the solve.
    pub residual: f64,
    /// FEAROUNDHOLE (LEDGER SR1407): the IC(0) diagonal shift alpha PCG's preconditioner was factored with (the diagonal
    /// scaled by 1 + alpha after a breakdown, `crate::solve::IC0_SHIFTS`); 0 on every other road and when none was needed.
    pub shift: f64,
    /// FEA-BALANCE-PCG-MARGIN (LEDGER SR1472): the first PCG answer missed the balance check by rounding and this is the
    /// re-solve at the stop divided by `crate::study::BALANCE_MARGIN` (`iterations` and `residual` are the re-solve's).
    pub rebalanced: bool,
    /// FEA-SCALE SR1470 (C8): the road first taken could not answer and the next one did: smoothed aggregation could not
    /// (a stalled coarsening, a coarsest breakdown, no convergence within `Study::sa_max_iter`) and IC(0) did (`precond`
    /// `Ic0`); or Auto's envelope answer missed the balance and PCG answered (`road` `Pcg`).
    pub fell_back: bool,
    /// FEA-SCALE SR1470 (ruling (a), F2): Some when the answer stands AT THE ROUNDING FLOOR (it missed the PCG stop or the
    /// balance tolerance, and met geom_core's `floor_bound`); None on every study that met them.
    pub floor: Option<FloorStop>,
}

/// FEA-SCALE SR1470 (F2): an answer the arithmetic allowed no closer: what it reached and the bound it met.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloorStop {
    /// The TRUE relative residual reached |f - Kc u|_2 / |f|_2.
    pub residual: f64,
    /// Its normwise backward error |r|_inf / (|Kc|_inf |u|_inf + |f|_inf).
    pub backward: f64,
    /// The bound the backward error met: `FLOOR_K` x the unit roundoff.
    pub bound: f64,
    /// How far the reactions miss the loads, relative (the balance check's figure).
    pub force_rel: f64,
}

impl Cost {
    /// FEA-SCALE SR1470 (F2): the sentence a face shows when the answer stands at the rounding floor, None otherwise:
    /// "solved as far as the arithmetic allows: the forces balance to 3 parts in 100 million".
    pub fn floor_sentence(&self) -> Option<String> {
        let f = self.floor?;
        Some(floor_words(f.force_rel))
    }

    /// FEA-SCALE SR1470 (C6): which road solved the study, in words a face can show.
    pub fn road_words(&self) -> &'static str {
        match (self.road, self.precond, self.fell_back) {
            (Road::Envelope, ..) => "solved directly (envelope Cholesky)",
            (_, Some(Precond::Sa), true) => "solved iteratively with multigrid: the direct solve missed the balance",
            (_, Some(Precond::Sa), false) => "solved iteratively with multigrid (smoothed aggregation)",
            (_, Some(Precond::Ic0), true) => "solved iteratively with IC(0): multigrid could not answer",
            (_, Some(Precond::Ic0), false) => "solved iteratively with IC(0)",
            (_, Some(Precond::Jacobi3), _) => "solved iteratively with block-Jacobi",
            _ => "solved",
        }
    }
}

/// FEA-SCALE SR1470 (F2): the floor sentence for a balance miss `force_rel` (the one template; a face and its glyph test
/// read it here).
pub fn floor_words(force_rel: f64) -> String {
    alloc::format!("solved as far as the arithmetic allows: the forces balance to {}", parts(force_rel))
}

/// A relative miss in plain words: "3 parts in 100 million" (rounded up, so the words never claim better); a miss under
/// a trillionth is "1 part in a trillion" (still true: it is no larger); zero is "exactly".
pub fn parts(x: f64) -> String {
    if !(x > 0.0) {
        return String::from("exactly");
    }
    let mut p = 0i32;
    while x * libm::pow(10.0, p as f64) < 1.0 && p < 12 {
        p += 1;
    }
    let n = libm::ceil(x * libm::pow(10.0, p as f64) - 1e-9).max(1.0) as u64;
    let words = match p {
        0 => String::from("1"),
        1 => String::from("10"),
        2 => String::from("100"),
        3 => String::from("1,000"),
        4 => String::from("10,000"),
        5 => String::from("100,000"),
        6 => String::from("a million"),
        7 => String::from("10 million"),
        8 => String::from("100 million"),
        9 => String::from("a billion"),
        10 => String::from("10 billion"),
        11 => String::from("100 billion"),
        _ => String::from("a trillion"),
    };
    alloc::format!("{n} {} in {words}", if n == 1 { "part" } else { "parts" })
}

/// A study's result.
#[derive(Clone, Debug, PartialEq)]
pub struct StudyResult {
    pub order: Order,
    /// Per active node (T10: every node; T4: the corners), mm.
    pub displacement: Vec<Vec3>,
    /// Every element's Gauss-point strain and stress (element index, the point).
    pub gauss: Vec<(u32, GaussStress)>,
    /// The recovered nodal stress (Voigt [xx, yy, zz, yz, zx, xy], MPa).
    pub nodal_stress: Vec<[f64; 6]>,
    pub nodal_von_mises: Vec<f64>,
    pub worst: Worst,
    /// The element and value of the highest Gauss-point von Mises stress.
    pub peak_gauss: (usize, f64),
    /// The factor of safety, or material_core's refusal by name when the material has no strength.
    pub safety: Result<Safety, MaterialError>,
    pub outside_linear: Option<OutsideLinear>,
    pub reactions: Vec<Reaction>,
    pub balance: Balance,
    /// The strain energy (N mm): ½ uᵀ K u, and of a body that grows (SR1907: warmed, or a tightened bolt) only what makes stress.
    pub energy: f64,
    /// The two work terms whose half-sum is `energy` where nothing grows (the identity, [`Work`]).
    pub work: Work,
    pub cost: Cost,
    /// A figure the study used (stiffness, density or strength) is still recalled.
    pub recalled: bool,
    /// The largest displacement magnitude and where.
    pub peak_displacement: Peak,
    /// The meshed volume (mm³, the stiffness rule) and the representative element size (V / N)^(1/3) (mm).
    pub volume: f64,
    pub size: f64,
    /// The recovered field and the energy-norm error estimate.
    pub estimate: ErrorEstimate,
    /// The coarse-mesh flags at the study's thresholds (`crate::coarse`).
    pub coarse: Vec<MeshTooCoarse>,
    /// True when a coarse-mesh flag is set: one study carries no Richardson pair, so its numbers have neither a clean
    /// mesh nor a bound until `richardson` over two levels gives them one. A face shows the numbers as unbounded.
    pub unbounded: bool,
}

/// The natural coordinates of the T10 nodes (C3D10 order).
fn node_xi(k: usize) -> [f64; 3] {
    const C: [[f64; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if k < 4 {
        return C[k];
    }
    let (a, b) = T10_EDGES[k - 4];
    [(C[a][0] + C[b][0]) * 0.5, (C[a][1] + C[b][1]) * 0.5, (C[a][2] + C[b][2]) * 0.5]
}

fn v3(u: &[f64], i: usize) -> Vec3 {
    Vec3::new(u[3 * i], u[3 * i + 1], u[3 * i + 2])
}

/// THE RESULT STAGE'S BYTES (FEA-RESULT-BYTES, VUGFEASUPPORTS): everything `results` holds at once, counted before it is
/// allocated: `base` (the study's resolution vectors and the load vector), K and u (from the solve), K u, the result's
/// own vectors (displacement, the Gauss points at their exact count, the averaging sums, the nodal stress and its von
/// Mises, the singular-suspect flags, the reactions), the coarse-mesh flags, the estimate's exact bytes
/// (`estimate::bytes`), and, BY BOUND, one element's transients (its coordinates, displacements, Gauss list) and the two
/// factor-of-safety note lines.
pub(crate) fn result_bytes(s: &Study, a: &Active, held: usize, gauss: usize, coarse: usize) -> usize {
    const F: usize = core::mem::size_of::<f64>();
    let nn = a.nodes.len();
    let m = a.order.nodes();
    let n = 3 * nn;
    let element = m.saturating_mul(core::mem::size_of::<Vec3>()).saturating_mul(2).saturating_add(3 * m * F * 2).saturating_add(11 * core::mem::size_of::<GaussStress>());
    held.saturating_add(n.saturating_mul(F)) // K u
        .saturating_add(nn.saturating_mul(core::mem::size_of::<Vec3>())) // displacement
        .saturating_add(gauss.saturating_mul(core::mem::size_of::<(u32, GaussStress)>()))
        .saturating_add(nn.saturating_mul(6 * F + F)) // the averaging sums
        .saturating_add(nn.saturating_mul(6 * F + F)) // nodal stress and its von Mises
        .saturating_add(nn) // suspect
        .saturating_add(s.supports.len().saturating_mul(core::mem::size_of::<Reaction>()))
        .saturating_add(coarse)
        .saturating_add(estimate::bytes(a, gauss))
        .saturating_add(element)
        .saturating_add(2 * NOTE_BOUND)
}

/// The bound counted for one factor-of-safety note line (material_core `StrengthNote::line`, at most about 70 bytes).
const NOTE_BOUND: usize = 256;

pub(crate) fn results(
    s: &Study,
    a: &Active,
    fr: &Frames,
    d: &Mats,
    f: &[f64],
    sv: Solved,
    recalled_in: bool,
    base: usize,
    watch: &mut dyn FnMut(crate::Progress) -> bool,
) -> Result<StudyResult, FeaError> {
    let stop = FeaError::Stopped { stage: crate::Stage::Recovering };
    if !watch(crate::Progress { stage: crate::Stage::Recovering, fraction: Some(0.0), work: None }) {
        return Err(stop);
    }
    let nn = a.nodes.len();
    let u = &sv.u;
    // The coarse-mesh flags first (they read the mesh alone; their transients sit beside K and u only).
    let coarse = coarse(s)?;
    // The result stage, counted and checked before its vectors exist.
    let mut gauss_count = 0usize;
    for e in 0..a.elements() {
        gauss_count += crate::element::stiffness_rule(a.order, &a.coords(e), s.tol).points.len();
    }
    let held = base
        .saturating_add(SymCsr::csr_bytes(u.len(), sv.k.nnz()))
        .saturating_add(sv.u.capacity().saturating_mul(core::mem::size_of::<f64>()));
    let need = result_bytes(s, a, held, gauss_count, coarse.capacity().saturating_mul(core::mem::size_of::<MeshTooCoarse>()));
    if need > s.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: 3 * nn, bytes: need, budget: s.budget });
    }
    // Gauss points and the recovered nodal field; FEA-THERMAL (SR1518): every stress D (B u − eps_th).
    let th = Warm::of(s)?;
    let d = d.at(0);
    let Field1 { gauss, nodal_stress, nodal_von_mises, volume: total_volume, peak_gauss } = field(a, u, d, &th, gauss_count, s.tol)?;
    // Singular-suspect: on a Fixed face, a Point support or a singular roller edge, or in an element touching one.
    let suspect = suspect_of(a, &|i| fr.singular_suspect(i));
    let worst = worst_of(a, &nodal_stress, &nodal_von_mises, &suspect, None);
    // Safety and the outside-linear flag.
    let mut recalled = recalled_in;
    let safety = safety_of(s, a, &nodal_stress, &nodal_von_mises, &suspect, &worst, None, recalled_in);
    if let Ok(sf) = &safety {
        recalled |= sf.strength.recalled;
    }
    let (displacement, pd) = displacement_of(a, u);
    let outside_linear = outside(s, &worst, &pd, centre(a).1);
    let Mechanics { reactions, balance, energy, work, floor } = mechanics(s, a, fr, f, &sv)?;
    // The estimate's bytes were counted in the result stage above.
    if !watch(crate::Progress { stage: crate::Stage::Recovering, fraction: Some(0.5), work: None }) {
        return Err(stop);
    }
    let (estimate, energy) = estimated(s, a, &gauss, &displacement, d, &th, energy, &worst, &suspect, None, recalled_in)?;
    let cost = cost_of(&sv, nn, need, floor);
    Ok(StudyResult {
        order: a.order,
        displacement,
        gauss,
        nodal_stress,
        nodal_von_mises,
        worst,
        peak_gauss,
        safety,
        outside_linear,
        reactions,
        balance,
        energy,
        work,
        cost,
        recalled,
        peak_displacement: pd,
        volume: total_volume,
        size: libm::cbrt(total_volume / a.elements() as f64),
        estimate,
        unbounded: !coarse.is_empty(),
        coarse,
    })
}

/// The field half of a result: the Gauss points, the volume-averaged nodal stress and its von Mises.
pub(crate) struct Field1 {
    pub gauss: Vec<(u32, GaussStress)>,
    pub nodal_stress: Vec<[f64; 6]>,
    pub nodal_von_mises: Vec<f64>,
    pub volume: f64,
    pub peak_gauss: (usize, f64),
}

/// FEA-ROUND-FACE-STRESS (SR1636, SR1657): the share of an element's mean det J under which its stress is not read AT a node: the
/// strain there is divided by a map that has all but vanished. Two kinds of element are so, at one mid node or a few: the flat
/// ones volmesh_core hands across a round face two bodies share, and one body's own folded by the round face they lie on (the
/// mesher raises most of those where it can, SR1618; not a flap on a cylinder's seam). MEASURED: a sleeve pressed on a shaft
/// 0.0024 to 0.0087 (676 MPa read in an element whose Gauss points hold 24), a pressed ball-ended pin 0.0112 (692 against 116).
pub(crate) const FOLDED: f64 = 0.05;

/// [`Field1`] of the displacement `u` on ONE body `a` of stiffness `d` warmed as `th`. Where det J at a node is
/// under [`FOLDED`] of the element's mean, that element's mean over its Gauss points is what it gives the node.
pub(crate) fn field(a: &Active, u: &[f64], d: &Voigt6, th: &Warm, gauss_count: usize, tol: geom_core::Tol) -> Result<Field1, FeaError> {
    let nn = a.nodes.len();
    let m = a.order.nodes();
    let mut gauss = Vec::with_capacity(gauss_count);
    let mut sum = vec![[0.0f64; 6]; nn];
    let mut wsum = vec![0.0f64; nn];
    let mut total_volume = 0.0f64;
    for e in 0..a.elements() {
        let coords = a.coords(e);
        let cell = a.cell(e);
        let ue: Vec<f64> = cell.iter().flat_map(|&i| [u[3 * i], u[3 * i + 1], u[3 * i + 2]]).collect();
        let first = gauss.len();
        for g in gauss_stress_th(a.order, &coords, d, &ue, th, e, tol)? {
            gauss.push((e as u32, g));
        }
        let vol = volume(a.order, &coords, e, tol)?;
        total_volume += vol;
        for k in 0..m {
            let bm = b_matrix(a.order, &coords, node_xi(k), e, k)?;
            let mut strain = [0.0f64; 6];
            for (r, st) in strain.iter_mut().enumerate() {
                *st = (0..bm.cols).map(|c| bm.b[r][c] * ue[c]).sum();
            }
            let node = cell[k];
            let sk = if bm.det_j < FOLDED * 6.0 * vol {
                let own = &gauss[first..];
                core::array::from_fn(|r| own.iter().map(|g| g.1.stress[r]).sum::<f64>() / own.len() as f64)
            } else {
                crate::element::stress_of(d, &strain, &th.strain(e, node_xi(k)))
            };
            for r in 0..6 {
                sum[node][r] += vol * sk[r];
            }
            wsum[node] += vol;
        }
    }
    let nodal_stress: Vec<[f64; 6]> =
        (0..nn).map(|i| if wsum[i] > 0.0 { core::array::from_fn(|r| sum[i][r] / wsum[i]) } else { [0.0; 6] }).collect();
    drop(sum);
    drop(wsum);
    let nodal_von_mises: Vec<f64> = nodal_stress.iter().map(von_mises).collect();
    let mut peak_gauss = (0usize, 0.0f64);
    for (e, g) in &gauss {
        let v = von_mises(&g.stress);
        if v > peak_gauss.1 {
            peak_gauss = (*e as usize, v);
        }
    }
    Ok(Field1 { gauss, nodal_stress, nodal_von_mises, volume: total_volume, peak_gauss })
}

/// Every node of an element holding a node `bad` names (one element layer).
pub(crate) fn suspect_of(a: &Active, bad: &dyn Fn(usize) -> bool) -> Vec<bool> {
    let mut suspect = vec![false; a.nodes.len()];
    for e in 0..a.elements() {
        let cell = a.cell(e);
        if cell.iter().any(|&i| bad(i)) {
            for &i in cell {
                suspect[i] = true;
            }
        }
    }
    suspect
}

/// Each node's displacement and the largest.
pub(crate) fn displacement_of(a: &Active, u: &[f64]) -> (Vec<Vec3>, Peak) {
    let nn = a.nodes.len();
    let displacement: Vec<Vec3> = (0..nn).map(|i| v3(u, i)).collect();
    let mut pd = Peak { node: 0, point: a.nodes[0], value: 0.0 };
    for (i, d) in displacement.iter().enumerate() {
        if d.mag() > pd.value {
            pd = Peak { node: i, point: a.nodes[i], value: d.mag() };
        }
    }
    (displacement, pd)
}

/// The mechanics half of a result, one per solve whatever the bodies: the reactions, the balance, the energy.
pub(crate) struct Mechanics {
    pub reactions: Vec<Reaction>,
    pub balance: Balance,
    pub energy: f64,
    pub work: Work,
    pub floor: Option<FloorStop>,
}

pub(crate) fn mechanics(s: &Study, a: &Active, fr: &Frames, f: &[f64], sv: &Solved) -> Result<Mechanics, FeaError> {
    let nn = a.nodes.len();
    let u = &sv.u;
    // FEA-CONTACT (SR1634): what the bodies push each other with is a load on each of them (it adds to zero).
    let pushed: Vec<f64>;
    let f = match &sv.contact {
        None => f,
        Some(c) => {
            pushed = f.iter().zip(&c.push).map(|(a, b)| a + b).collect();
            &pushed
        }
    };
    // Reactions, projected onto each node's held directions, and the balance.
    let mut ku = vec![0.0f64; u.len()];
    sv.k.mul(u, &mut ku)?;
    let (c, l) = centre(a);
    let mut reactions: Vec<Reaction> =
        (0..s.supports.len()).map(|si| Reaction { support: si, force: Vec3::ZERO, moment: Vec3::ZERO, pin: None }).collect();
    let (mut fsum, mut msum, mut fabs) = (Vec3::ZERO, Vec3::ZERO, 0.0f64);
    let (mut rsum, mut rmom) = (Vec3::ZERO, Vec3::ZERO);
    // The reaction magnitudes at MOVED nodes (VUGFEASUPPORTS) join the balance scale: a study held at a moved face may
    // carry no load at all, and there the reactions are the only forces. Zero when nothing is prescribed.
    let (mut movedabs, mut wsup) = (0.0f64, 0.0f64);
    for i in 0..nn {
        let fi = v3(f, i);
        let x = a.nodes[i] - c;
        fsum += fi;
        msum += x.cross(fi);
        fabs += fi.mag();
        let nf = &fr.nodes[i];
        if nf.n == 0 {
            continue;
        }
        let r = v3(&ku, i) - fi;
        let mut p = Vec3::ZERO;
        if nf.n == 3 {
            p = r;
        } else {
            for dk in &nf.d[..nf.n] {
                p += *dk * r.dot(*dk);
            }
        }
        rsum += p;
        rmom += x.cross(p);
        wsup += p.dot(v3(u, i));
        if fr.is_moved(i) {
            movedabs += p.mag();
        }
        let re = &mut reactions[nf.owner];
        re.force += p;
        re.moment += x.cross(p);
    }
    // ONE scale for every load set (FEA-BALANCE-SELFEQ, LEDGER SR1335): the sum of the nodal force magnitudes Σ |f_i|,
    // never |Σ f|, which a self-equilibrated set (a traction balancing gravity) makes a rounding residue, so the quotient
    // refused a correct result. For loads all along one direction Σ |f_i| = |Σ f|.
    // BALANCE WITH PRESCRIBED MOTION: K annihilates the rigid motions (vᵀ K u = uᵀ K v = 0 for every rigid v and ANY u),
    // so Σ_i (K u)_i = 0 and Σ_i x_i × (K u)_i = 0 whether or not u_c is zero; F + R is therefore still exactly the
    // rigid projection of the free residual. Only the SCALE changes, to the forces the solve was given: the loads Σ |f_i|,
    // the reactions at moved nodes (a moved-only study has no load), and the lifting forces Σ |(K_fc ū_c)_i| on the free
    // system, which PCG's relative stop is measured against (without them a PCG study measured Unbalanced 1.5e-9 to
    // 6.6e-9 at its own converged stop). All three extra terms are zero, and the scale SR1335's bit for bit, when nothing
    // is prescribed.
    let fscale = fabs + movedabs + sv.lift;
    let force_rel = (fsum + rsum).mag() / fscale;
    let mden = fscale * l + msum.mag();
    let moment_rel = (msum + rmom).mag() / if mden > 0.0 { mden } else { 1.0 };
    // FEA-SCALE SR1470 (ruling (a), F1): an answer at the rounding floor (PCG stopped there, or the direct road's) whose
    // balance misses the tolerance is checked against the SAME computed floor instead: the reactions miss the loads by
    // no more than the free rows' floor residuals add up to, |F + R| <= free x floor_abs (and the moment by l times it,
    // l the bounding diagonal, |x_i - c| <= l). A PCG answer that met its stop never takes this (SR1472's re-solve first).
    let mut floor = None;
    if !(force_rel <= s.balance_rel) || !(moment_rel <= s.balance_rel) {
        let allow = sv.free as f64 * sv.floor_abs;
        let may = sv.stopped_at_floor || sv.road == Road::Envelope;
        if !(may && (fsum + rsum).mag() <= allow && (msum + rmom).mag() <= l * allow) {
            return Err(FeaError::Unbalanced { force_rel, moment_rel, tolerance: s.balance_rel });
        }
        floor = Some(FloorStop { residual: sv.residual, backward: sv.backward, bound: geom_core::linalg::FLOOR_K * f64::EPSILON, force_rel });
    } else if sv.stopped_at_floor {
        floor = Some(FloorStop { residual: sv.residual, backward: sv.backward, bound: geom_core::linalg::FLOOR_K * f64::EPSILON, force_rel });
    }
    let balance = Balance {
        centre: c,
        applied_force: fsum,
        applied_moment: msum,
        reaction_force: rsum,
        reaction_moment: rmom,
        force_rel,
        moment_rel,
    };
    let energy = 0.5 * u.iter().zip(&ku).map(|(a, b)| a * b).sum::<f64>();
    let work = Work { loads: u.iter().zip(f).map(|(a, b)| a * b).sum::<f64>(), supports: wsup };
    for re in reactions.iter_mut() {
        if let Some(c) = fr.fits.get(re.support).copied().flatten() {
            let axial = re.force.dot(c.axis);
            let radial = re.force - c.axis * axial;
            let shear = radial.mag();
            let direction = if shear > 0.0 { radial * (1.0 / shear) } else { Vec3::ZERO };
            re.pin = Some(PinReaction { axis: c.axis, point: c.point, axial, radial, shear, direction });
        }
    }
    Ok(Mechanics { reactions, balance, energy, work, floor })
}

/// The recovered field and the energy-norm estimate of ONE body, and its strain energy: `energy` its ½ uᵀ K u, which is that where it does
/// not grow, `skip` the nodes its peaks leave out (crate::bonded; None on one body).
#[allow(clippy::too_many_arguments)]
pub(crate) fn estimated(
    s: &Study,
    a: &Active,
    gauss: &[(u32, GaussStress)],
    displacement: &[Vec3],
    d: &Voigt6,
    th: &Warm,
    energy: f64,
    worst: &Worst,
    suspect: &[bool],
    skip: Option<&[bool]>,
    recalled_in: bool,
) -> Result<(ErrorEstimate, f64), FeaError> {
    let (recovered, patches) = estimate::recover(a, gauss, s.tol)?;
    let sc = estimate::compliance(s.material, s.build.as_ref())?;
    let eta2 = estimate::eta_squared(a, displacement, d, &sc.value, &recovered, th)?;
    let eta = libm::sqrt(eta2.iter().sum::<f64>());
    // FEA-WARM-SHARE (SR1907)
    let held = if th.grows() { estimate::stressed(a, displacement, d, &sc.value, th)? } else { Some(2.0 * energy) };
    let energy = if th.grows() { 0.5 * held.unwrap_or(0.0) } else { energy };
    let un2 = held.unwrap_or(0.0);
    let recovered_von_mises: Vec<f64> = recovered.iter().map(von_mises).collect();
    let recovered_worst = worst_of(a, &recovered, &recovered_von_mises, suspect, skip);
    let recovered_safety = safety_of(s, a, &recovered, &recovered_von_mises, suspect, &recovered_worst, skip, recalled_in);
    let e = ErrorEstimate {
        peak_gap: (recovered_worst.von_mises - worst.von_mises) / worst.von_mises,
        recovered,
        recovered_von_mises,
        recovered_worst,
        recovered_safety,
        eta_e: eta2.iter().map(|v| libm::sqrt(v.max(0.0))).collect(),
        eta,
        energy_norm: libm::sqrt(un2.max(0.0)),
        relative: held.map(|un2| eta / libm::sqrt(un2 + eta * eta)),
        patches,
    };
    Ok((e, energy))
}

pub(crate) fn cost_of(sv: &Solved, nn: usize, need: usize, floor: Option<FloorStop>) -> Cost {
    Cost {
        nodes: nn,
        elements: sv.elements,
        dofs: 3 * nn,
        constrained: sv.constrained,
        bytes: sv.bytes.max(need),
        road: sv.road,
        precond: sv.precond,
        iterations: sv.iterations,
        residual: sv.residual,
        shift: sv.shift,
        rebalanced: false,
        fell_back: sv.fell_back,
        floor,
    }
}

/// The node of the highest von Mises of `field` (the first on a tie), its principal stresses and its singular-suspect
/// flag.
pub(crate) fn worst_of(a: &Active, field: &[[f64; 6]], vm: &[f64], suspect: &[bool], skip: Option<&[bool]>) -> Worst {
    let left = |i: usize| skip.is_some_and(|k| k[i]);
    let mut wn = (0..vm.len()).find(|&i| !left(i)).unwrap_or(0);
    for i in wn + 1..vm.len() {
        if !left(i) && vm[i] > vm[wn] {
            wn = i;
        }
    }
    Worst { node: wn, point: a.nodes[wn], von_mises: vm[wn], principal: principal(&field[wn]), on_support: suspect[wn] }
}

/// The factor of safety of `field` against material_core's design strength (von Mises for a yield strength, the largest
/// principal stress otherwise).
pub(crate) fn safety_of(
    s: &Study,
    a: &Active,
    field: &[[f64; 6]],
    vm: &[f64],
    suspect: &[bool],
    worst: &Worst,
    skip: Option<&[bool]>,
    recalled_in: bool,
) -> Result<Safety, MaterialError> {
    crate::thermal::judged(s).design_strength(s.process).map(|st| {
        let (criterion, node, stress) = if st.field == Field::Yield {
            (Criterion::VonMises, worst.node, vm[worst.node])
        } else {
            let mut best = (0usize, f64::NEG_INFINITY);
            for (i, ns) in field.iter().enumerate().filter(|&(i, _)| !skip.is_some_and(|k| k[i])) {
                let s1 = principal(ns).values[0];
                if s1 > best.1 {
                    best = (i, s1);
                }
            }
            (Criterion::MaxPrincipal, best.0, best.1)
        };
        Safety {
            factor: if stress > 0.0 { Some(st.value / stress) } else { None },
            criterion,
            note: st.note.line(),
            recalled: st.recalled || recalled_in,
            strength: st,
            node,
            at: a.nodes[node],
            on_support: suspect[node],
        }
    })
}

/// The outside-linear tests (plan §3.3) at the study's thresholds.
pub(crate) fn outside(s: &Study, worst: &Worst, pd: &Peak, diagonal: f64) -> Option<OutsideLinear> {
    let yield_strength = crate::thermal::judged(s).field(Field::Yield).ok().map(|y| y.value());
    let young = s.material.field(Field::Young).ok().map(|y| y.value());
    let strain = match (yield_strength, young) {
        (Some(y), Some(e)) => Some(Exceeds { value: worst.von_mises / e, limit: s.linear_strain * y / e, at: worst.point }),
        _ => None,
    };
    let displacement = Exceeds { value: pd.value, limit: s.linear_displacement * diagonal, at: pd.point };
    let st = strain.is_some_and(|x| x.value > x.limit);
    let dt = displacement.value > displacement.limit;
    let tripped = match (st, dt) {
        (true, true) => Tripped::Both,
        (true, false) => Tripped::Strain,
        (false, true) => Tripped::Displacement,
        (false, false) => return None,
    };
    Some(OutsideLinear { peak: worst.von_mises, yield_strength: yield_strength.unwrap_or(f64::NAN), strain, displacement, tripped })
}
