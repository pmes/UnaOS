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
//! jump; a study has one material, so there is none (a multi-material study must average per material, owed).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use material_core::{Derived, Field, MaterialError, Strength, Voigt6};

use crate::FeaError;
use crate::element::{GaussStress, b_matrix, gauss_stress, volume};
use crate::shape::{Order, T10_EDGES};
use crate::solve::Solved;
use crate::stress::{Principal, principal, von_mises};
use crate::study::{Active, Road, Study};
use crate::support::{Frames, centre};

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
    /// A node held only by rollers is not flagged: a roller that IS a symmetry plane makes no singularity. A roller
    /// that is not a symmetry plane (frictionless contact on part of a surface) can still be singular at its edge; that
    /// case is not flagged here and is owed with the estimator (FEA-ESTIMATE).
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

/// The peak von Mises stress exceeds the yield strength: the numbers are returned, marked beyond what a linear analysis
/// can claim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutsideLinear {
    pub peak: f64,
    pub yield_strength: f64,
}

/// The reaction on one support: the force (N) and its moment about the balance centre (N mm). A node held by two
/// supports is counted on the first support in the study's order that holds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    pub support: usize,
    pub force: Vec3,
    pub moment: Vec3,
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
    /// |F + R| / Σ |f_i| (the sum of the nodal force magnitudes: one scale whether or not the loads have a net force).
    pub force_rel: f64,
    /// |M_F + M_R| / (Σ |f_i| L + |M_F|), L the active nodes' bounding-box diagonal.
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
    /// PCG iterations (0 on the envelope road).
    pub iterations: usize,
    /// The TRUE relative residual |K_ff u − f| / |f| recomputed after the solve.
    pub residual: f64,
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
    /// ½ uᵀ K u (N mm).
    pub energy: f64,
    pub cost: Cost,
    /// A figure the study used (stiffness, density or strength) is still recalled.
    pub recalled: bool,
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

pub(crate) fn results(
    s: &Study,
    a: &Active,
    fr: &Frames,
    d: &Derived<Voigt6>,
    f: &[f64],
    sv: Solved,
    recalled_in: bool,
) -> Result<StudyResult, FeaError> {
    let nn = a.nodes.len();
    let m = a.order.nodes();
    let u = &sv.u;
    // Gauss points and the recovered nodal field.
    let mut gauss = Vec::new();
    let mut sum = vec![[0.0f64; 6]; nn];
    let mut wsum = vec![0.0f64; nn];
    for e in 0..a.elements() {
        let coords = a.coords(e);
        let cell = a.cell(e);
        let ue: Vec<f64> = cell.iter().flat_map(|&i| [u[3 * i], u[3 * i + 1], u[3 * i + 2]]).collect();
        for g in gauss_stress(a.order, &coords, &d.value, &ue, e, s.tol)? {
            gauss.push((e as u32, g));
        }
        let vol = volume(a.order, &coords, e, s.tol)?;
        for k in 0..m {
            let bm = b_matrix(a.order, &coords, node_xi(k), e, k)?;
            let mut strain = [0.0f64; 6];
            for (r, st) in strain.iter_mut().enumerate() {
                *st = (0..bm.cols).map(|c| bm.b[r][c] * ue[c]).sum();
            }
            let node = cell[k];
            for r in 0..6 {
                let sr: f64 = (0..6).map(|q| d.value[r][q] * strain[q]).sum();
                sum[node][r] += vol * sr;
            }
            wsum[node] += vol;
        }
    }
    let nodal_stress: Vec<[f64; 6]> =
        (0..nn).map(|i| if wsum[i] > 0.0 { core::array::from_fn(|r| sum[i][r] / wsum[i]) } else { [0.0; 6] }).collect();
    let nodal_von_mises: Vec<f64> = nodal_stress.iter().map(von_mises).collect();
    // Singular-suspect: on a Fixed face or Point support, or in an element touching one.
    let mut suspect = vec![false; nn];
    for e in 0..a.elements() {
        let cell = a.cell(e);
        if cell.iter().any(|&i| fr.on_hard_support(i)) {
            for &i in cell {
                suspect[i] = true;
            }
        }
    }
    let mut wn = 0usize;
    for i in 1..nn {
        if nodal_von_mises[i] > nodal_von_mises[wn] {
            wn = i;
        }
    }
    let worst = Worst {
        node: wn,
        point: a.nodes[wn],
        von_mises: nodal_von_mises[wn],
        principal: principal(&nodal_stress[wn]),
        on_support: suspect[wn],
    };
    let mut peak_gauss = (0usize, 0.0f64);
    for (e, g) in &gauss {
        let v = von_mises(&g.stress);
        if v > peak_gauss.1 {
            peak_gauss = (*e as usize, v);
        }
    }
    // Safety and the outside-linear flag.
    let strength = s.material.design_strength(s.process);
    let mut recalled = recalled_in;
    let safety = strength.map(|st| {
        recalled |= st.recalled;
        let (criterion, node, stress) = if st.field == Field::Yield {
            (Criterion::VonMises, wn, nodal_von_mises[wn])
        } else {
            let mut best = (0usize, f64::NEG_INFINITY);
            for (i, ns) in nodal_stress.iter().enumerate() {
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
            strength: st,
            node,
            at: a.nodes[node],
            on_support: suspect[node],
            note: st.note.line(),
            recalled: st.recalled || recalled_in,
        }
    });
    let outside_linear = match s.material.field(Field::Yield) {
        Ok(y) if worst.von_mises > y.value() => Some(OutsideLinear { peak: worst.von_mises, yield_strength: y.value() }),
        _ => None,
    };
    // Reactions, projected onto each node's held directions, and the balance.
    let mut ku = vec![0.0f64; u.len()];
    sv.k.mul(u, &mut ku)?;
    let (c, l) = centre(a);
    let mut reactions: Vec<Reaction> =
        (0..s.supports.len()).map(|si| Reaction { support: si, force: Vec3::ZERO, moment: Vec3::ZERO }).collect();
    let (mut fsum, mut msum, mut fabs) = (Vec3::ZERO, Vec3::ZERO, 0.0f64);
    let (mut rsum, mut rmom) = (Vec3::ZERO, Vec3::ZERO);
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
        let re = &mut reactions[nf.owner];
        re.force += p;
        re.moment += x.cross(p);
    }
    // ONE scale for every load set (FEA-BALANCE-SELFEQ, LEDGER SR1335): the sum of the nodal force magnitudes Σ |f_i|,
    // never |Σ f|, which a self-equilibrated set (a traction balancing gravity) makes a rounding residue, so the quotient
    // refused a correct result. For loads all along one direction Σ |f_i| = |Σ f|.
    let fscale = fabs;
    let force_rel = (fsum + rsum).mag() / fscale;
    let mden = fabs * l + msum.mag();
    let moment_rel = (msum + rmom).mag() / if mden > 0.0 { mden } else { 1.0 };
    if !(force_rel <= s.balance_rel) || !(moment_rel <= s.balance_rel) {
        return Err(FeaError::Unbalanced { force_rel, moment_rel, tolerance: s.balance_rel });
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
    let cost = Cost {
        nodes: nn,
        elements: sv.elements,
        dofs: 3 * nn,
        constrained: sv.constrained,
        bytes: sv.bytes,
        road: sv.road,
        iterations: sv.iterations,
        residual: sv.residual,
    };
    let displacement = (0..nn).map(|i| v3(u, i)).collect();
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
        cost,
        recalled,
    })
}
