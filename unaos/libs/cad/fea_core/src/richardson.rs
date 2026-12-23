// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! RICHARDSON (VUGFEAESTIMATE, LEDGER SR1335; plan §3.3): the SAME study on two meshes (h and about 2h; a third, coarser
//! one optional), each meshed and run by the caller (fea_core never meshes), gives each reported quantity a discretisation
//! error estimate e = |q_h − q_2h| / (r^p − 1) (Richardson, Phil. Trans. R. Soc. A 210 (1911) 307-357; Roache, Verification
//! and Validation in Computational Science and Engineering, 1998).
//!
//! * r = h_coarse / h_fine with h = (V / N)^(1/3) measured from each mesh (V the meshed volume, N the element count; Celik
//!   et al., J. Fluids Eng. 130 (2008) 078001). A body that keeps one element layer through a thin direction refines as
//!   h^(2/3) by this measure, so r reads smaller and e larger: conservative. r below [`MIN_RATIO`] refuses `NotRefined`.
//! * p: the theoretical rate unless a third level is given, T10 2, T4 1, for all three quantities (the energy-norm rate
//!   O(h^k) of degree-k elements, Strang & Fix, An Analysis of the Finite Element Method, 1973, ch. 3; conservative for the
//!   displacement, which converges at h^(k+1) in L2). With a third level at the same place the OBSERVED p of Celik et al.
//!   2008 for unequal ratios (the fixed point p = |ln|ε32 / ε21| + q(p)| / ln r21, q(p) = ln((r21^p − s) / (r32^p − s)),
//!   s = sign(ε32 / ε21)); an oscillating sequence (s < 0), a non-finite or non-positive p keeps the theoretical p
//!   (`observed: false`).
//! * A quantity at a singular-suspect point on either level says [`Extrapolated::OnSupport`]; one whose two locations are
//!   farther apart than the coarse h AND share no boundary face (by its body Id, SR1364) says [`Extrapolated::Moved`]; neither is a number,
//!   because no bound exists there.
//! * `unconverged`: the factor of safety's relative e exceeds the caller's threshold ([`UNCONVERGED`] 10 %, plan §3.3), or
//!   the factor of safety has no bound (`OnSupport` / `Moved`); `NoValue` (no factor exists) is not unconverged.

use alloc::vec::Vec;

use geom_core::Vec3;
use volmesh_core::Id;

use crate::FeaError;
use crate::StudyResult;
use crate::shape::Order;
use crate::study::Study;

/// The factor-of-safety threshold past which a study says `unconverged` (plan §3.3: 10 %). A documented default for the
/// `threshold` argument of [`richardson`].
pub const UNCONVERGED: f64 = 0.10;
/// The smallest refinement ratio [`richardson`] accepts: Celik et al. 2008 ask for r > 1.3 so the difference between the
/// levels is larger than the other errors.
pub const MIN_RATIO: f64 = 1.3;
/// The Celik iteration stops when p changes by at most this (a numerical stop of the fixed point, not a geometric
/// tolerance), after at most 100 steps.
const CELIK_STOP: f64 = 1e-12;

/// One level: a study and its own result.
#[derive(Clone, Copy, Debug)]
pub struct Level<'a> {
    pub study: &'a Study<'a>,
    pub result: &'a StudyResult,
}

/// The Richardson estimate of one quantity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extrapolated {
    /// `error` = |fine − coarse| / (r^p − 1), `relative` = error / |fine|, `extrapolated` = fine + (fine − coarse) /
    /// (r^p − 1); `observed` when p came from three levels.
    Bound { fine: f64, coarse: f64, error: f64, relative: f64, p: f64, observed: bool, extrapolated: f64 },
    /// The value sits at a singular-suspect point (a Fixed face, a Point support, a singular roller edge, or one element
    /// off one) on either level: it does not converge, so no bound is given.
    OnSupport { at: Vec3 },
    /// The quantity is at different places on the two levels.
    Moved { fine_at: Vec3, coarse_at: Vec3 },
    /// The quantity does not exist on a level (a material with no strength; MaxPrincipal with no tension).
    NoValue,
}

/// The three reported quantities' estimates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Richardson {
    /// h_coarse / h_fine, and h_third / h_coarse when a third level is given.
    pub ratio: f64,
    pub ratio_third: Option<f64>,
    pub peak_von_mises: Extrapolated,
    pub peak_displacement: Extrapolated,
    pub min_safety: Extrapolated,
    pub threshold: f64,
    pub unconverged: bool,
}

/// Richardson on one scalar sequence: (value, h) on the fine, coarse and optional third (coarser) level, the theoretical
/// p. Pure; always a `Bound`.
pub fn extrapolate(fine: (f64, f64), coarse: (f64, f64), third: Option<(f64, f64)>, p: f64) -> Extrapolated {
    let r21 = coarse.1 / fine.1;
    let (mut pp, mut observed) = (p, false);
    if let Some(t) = third {
        let r32 = t.1 / coarse.1;
        let (e21, e32) = (coarse.0 - fine.0, t.0 - coarse.0);
        if e21 != 0.0 && e32 != 0.0 && e32 / e21 > 0.0 {
            let ratio = libm::log((e32 / e21).abs());
            let lr = libm::log(r21);
            let mut q = 0.0;
            let mut cur = (ratio + q).abs() / lr;
            for _ in 0..100 {
                q = libm::log((libm::pow(r21, cur) - 1.0) / (libm::pow(r32, cur) - 1.0));
                let next = (ratio + q).abs() / lr;
                let done = (next - cur).abs() <= CELIK_STOP;
                cur = next;
                if done {
                    break;
                }
            }
            if cur.is_finite() && cur > 0.0 {
                pp = cur;
                observed = true;
            }
        }
    }
    let den = libm::pow(r21, pp) - 1.0;
    let error = (fine.0 - coarse.0).abs() / den;
    Extrapolated::Bound {
        fine: fine.0,
        coarse: coarse.0,
        error,
        relative: error / fine.0.abs(),
        p: pp,
        observed,
        extrapolated: fine.0 + (fine.0 - coarse.0) / den,
    }
}

/// The first field (of material, order, build, process, supports, loads) in which two studies differ.
fn differs(a: &Study, b: &Study) -> Option<&'static str> {
    if a.material != b.material {
        return Some("material");
    }
    if a.order != b.order {
        return Some("order");
    }
    if a.build != b.build {
        return Some("build");
    }
    if a.process != b.process {
        return Some("process");
    }
    if a.supports != b.supports {
        return Some("supports");
    }
    if a.loads != b.loads {
        return Some("loads");
    }
    if a.heat.map(|h| h.heats) != b.heat.map(|h| h.heats) {
        return Some("heat");
    }
    // VUGSTUDYNAMES (SR1364): the face ties below compare body face Ids, which only one body gives meaning to.
    if a.mesh.body != b.mesh.body {
        return Some("body");
    }
    None
}

/// One value of one level: (value, where, singular-suspect, node).
type At = Option<(f64, Vec3, bool, usize)>;

/// The body faces (by Id, VUGSTUDYNAMES SR1364) whose boundary triangles hold `node`.
fn names_of(s: &Study, node: usize) -> Vec<Id> {
    let mut v: Vec<Id> = Vec::new();
    for b in &s.mesh.boundary {
        if b.nodes.iter().any(|&n| n as usize == node) && !v.contains(&b.face) {
            v.push(b.face);
        }
    }
    v
}

fn same_place(a: &Level, an: usize, ax: Vec3, b: &Level, bn: usize, bx: Vec3) -> bool {
    if ax.dist(bx) <= b.result.size.max(a.result.size) {
        return true;
    }
    let na = names_of(a.study, an);
    names_of(b.study, bn).iter().any(|n| na.contains(n))
}

fn quantity(levels: &[Level], get: &dyn Fn(&StudyResult) -> At, p: f64) -> Extrapolated {
    let vals: Vec<At> = levels.iter().map(|l| get(l.result)).collect();
    let (Some(f), Some(c)) = (vals[0], vals[1]) else { return Extrapolated::NoValue };
    if f.2 {
        return Extrapolated::OnSupport { at: f.1 };
    }
    if c.2 {
        return Extrapolated::OnSupport { at: c.1 };
    }
    if !same_place(&levels[0], f.3, f.1, &levels[1], c.3, c.1) {
        return Extrapolated::Moved { fine_at: f.1, coarse_at: c.1 };
    }
    let third = match (levels.get(2), vals.get(2)) {
        (Some(l3), Some(Some(t))) if !t.2 && same_place(&levels[1], c.3, c.1, l3, t.3, t.1) => Some((t.0, l3.result.size)),
        _ => None,
    };
    extrapolate((f.0, levels[0].result.size), (c.0, levels[1].result.size), third, p)
}

/// Richardson on the three reported quantities (peak nodal von Mises, peak displacement magnitude, minimum factor of
/// safety) of the same study on `fine` and `coarse` meshes, the observed p from `third` (a coarser level) when given.
/// Refuses `NotSameStudy { what }` when the levels differ in material, order, build, process, supports or loads (exactly
/// those, compared as values; the meshes and the solve parameters may differ), and `NotRefined { ratio }` when a ratio is
/// below [`MIN_RATIO`] (or not finite).
pub fn richardson(fine: Level, coarse: Level, third: Option<Level>, threshold: f64) -> Result<Richardson, FeaError> {
    let mut levels = alloc::vec![fine, coarse];
    if let Some(t) = third {
        levels.push(t);
    }
    for l in &levels[1..] {
        if let Some(what) = differs(fine.study, l.study) {
            return Err(FeaError::NotSameStudy { what });
        }
    }
    let ratio = coarse.result.size / fine.result.size;
    if !(ratio >= MIN_RATIO) {
        return Err(FeaError::NotRefined { ratio });
    }
    let ratio_third = third.map(|t| t.result.size / coarse.result.size);
    if let Some(r) = ratio_third {
        if !(r >= MIN_RATIO) {
            return Err(FeaError::NotRefined { ratio: r });
        }
    }
    let p = match fine.study.order {
        Order::T10 => 2.0,
        Order::T4 => 1.0,
    };
    let peak_von_mises = quantity(&levels, &|r| Some((r.worst.von_mises, r.worst.point, r.worst.on_support, r.worst.node)), p);
    let peak_displacement = quantity(&levels, &|r| Some((r.peak_displacement.value, r.peak_displacement.point, false, r.peak_displacement.node)), p);
    let min_safety = quantity(
        &levels,
        &|r| match &r.safety {
            Ok(sf) => sf.factor.map(|f| (f, sf.at, sf.on_support, sf.node)),
            Err(_) => None,
        },
        p,
    );
    let unconverged = match min_safety {
        Extrapolated::Bound { relative, .. } => !(relative <= threshold),
        Extrapolated::OnSupport { .. } | Extrapolated::Moved { .. } => true,
        Extrapolated::NoValue => false,
    };
    Ok(Richardson { ratio, ratio_third, peak_von_mises, peak_displacement, min_safety, threshold, unconverged })
}
