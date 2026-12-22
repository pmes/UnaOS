// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! FEA-REACTIONS (SR1517): the force each support carries, in newtons, said in words a person can choose a fastener
//! from. The result already holds them ([`crate::Reaction`]: r = K u − f on each held node, summed on the FIRST support
//! in the study's order that holds the node, the moment about the balance centre; a cylinder support's split along its
//! fitted axis, [`crate::PinReaction`]). This step only reads: it resolves each support's face again (the one resolver,
//! `support::face_id`), moves each moment to a point of that support (the area centre of its face, or a point support's
//! own point: M_c = M_o + (o − c) × F), finds the supports that share nodes, and builds the sentences. It runs after a
//! STATIC study only; a frequency or buckling study has no reactions and says none.
//!
//! What it refuses to say: a bolt or pin size, that any fastener is strong enough (no fastener strength exists here),
//! how a face's total divides among the bolts on it (a held face is not a bolt pattern), anything of friction or contact.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use geom_core::Vec3;

use crate::result::{Balance, PinReaction, StudyResult};
use crate::study::{Study, Support, active};
use crate::FeaError;

/// One support's reaction as said: the force (N) the support puts on the part, its moment (N mm) about `about`.
#[derive(Clone, Debug, PartialEq)]
pub struct SupportForce {
    pub support: usize,
    pub force: Vec3,
    /// The area centre of the support's face (mm), or a point support's point.
    pub about: Vec3,
    pub moment: Vec3,
    pub pin: Option<PinReaction>,
}

/// Two supports whose faces share `nodes` nodes: every one is counted on `first` (the earlier in the study).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shared {
    pub first: usize,
    pub second: usize,
    pub nodes: usize,
}

/// The reactions of a static study, ready to be said.
#[derive(Clone, Debug, PartialEq)]
pub struct Reactions {
    pub supports: Vec<SupportForce>,
    pub shared: Vec<Shared>,
    pub balance: Balance,
}

impl Reactions {
    /// THE balance of what is said: the applied force plus every support's force said above, and the applied moment
    /// plus every support's moment said above carried back to the balance centre (M_o = M_c + (c − o) × F), as
    /// magnitudes (N, N mm). Built from the per-support figures, so a support said with the wrong sign shows here.
    pub fn residual(&self) -> (f64, f64) {
        let o = self.balance.centre;
        let (mut f, mut m) = (self.balance.applied_force, self.balance.applied_moment);
        for r in &self.supports {
            f += r.force;
            m += r.moment + (r.about - o).cross(r.force);
        }
        (f.mag(), m.mag())
    }
}

/// The reactions of `r`, the static result of `s` (the same study, mesh and supports).
pub fn reactions(s: &Study, r: &StudyResult) -> Result<Reactions, FeaError> {
    said(s, &r.reactions, &r.balance)
}

/// [`reactions`] from the raw per-support totals and the balance (FEA-MULTIMATERIAL SR1586: a bonded study's whole).
pub(crate) fn said(s: &Study, totals: &[crate::Reaction], balance: &Balance) -> Result<Reactions, FeaError> {
    let a = active(s)?;
    let o = balance.centre;
    let mut nodes_of: Vec<Vec<usize>> = Vec::with_capacity(s.supports.len());
    let mut supports = Vec::with_capacity(s.supports.len());
    for (si, sup) in s.supports.iter().enumerate() {
        let re = totals.iter().find(|x| x.support == si).copied();
        let (force, mo, pin) = re.map_or((Vec3::ZERO, Vec3::ZERO, None), |x| (x.force, x.moment, x.pin));
        let mut ids: Vec<usize> = Vec::new();
        let about = match (sup, sup.face()) {
            (Support::Point { at, .. } | Support::PointMoved { at, .. }, _) => *at,
            (_, Some(face)) => {
                let id = s.face_id(face, "support", si)?;
                let (mut area, mut c) = (0.0f64, Vec3::ZERO);
                for (_, f) in a.faces.iter().filter(|(fid, _)| *fid == id) {
                    let (p, q, w) = (a.nodes[f[0]], a.nodes[f[1]], a.nodes[f[2]]);
                    let ar = 0.5 * (q - p).cross(w - p).mag();
                    area += ar;
                    c += (p + q + w) * (ar / 3.0);
                    ids.extend_from_slice(&f[..a.face_nodes]);
                }
                if area > 0.0 { c * (1.0 / area) } else { o }
            }
            _ => o,
        };
        ids.sort_unstable();
        ids.dedup();
        nodes_of.push(ids);
        // A pin's moment is taken about its fitted axis (the face centre carried onto it), the bolt's own line.
        let about = pin.map_or(about, |p| p.point + p.axis * (about - p.point).dot(p.axis));
        supports.push(SupportForce { support: si, force, about, moment: mo + (o - about).cross(force), pin });
    }
    let mut shared = Vec::new();
    for i in 0..nodes_of.len() {
        for j in i + 1..nodes_of.len() {
            let n = nodes_of[j].iter().filter(|x| nodes_of[i].binary_search(x).is_ok()).count();
            if n > 0 {
                shared.push(Shared { first: i, second: j, nodes: n });
            }
        }
    }
    Ok(Reactions { supports, shared, balance: *balance })
}

/// A value rounded to four significant figures, its trailing zeros dropped ("1000", "2167", "0.7701", "38.5").
fn n4(v: f64) -> String {
    if !(v.is_finite()) || v == 0.0 {
        return String::from("0");
    }
    let q = libm::pow(10.0, libm::floor(libm::log10(libm::fabs(v))) - 3.0);
    t(libm::round(v / q) * q, q)
}

/// `v` (already a multiple of `q`) printed with the decimals `q` needs, trailing zeros dropped.
fn t(v: f64, q: f64) -> String {
    let dec = (-libm::floor(libm::log10(q))).max(0.0) as usize;
    let mut s = format!("{v:.dec$}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" { String::from("0") } else { s }
}

/// `x` to four significant figures of `scale` (a part of a whole said to the whole's precision; below it reads 0).
fn rel4(x: f64, scale: f64) -> String {
    if !(scale > 0.0) {
        return String::from("0");
    }
    let q = libm::pow(10.0, libm::floor(libm::log10(scale)) - 3.0);
    let y = libm::round(x / q) * q;
    if y == 0.0 { String::from("0") } else { t(y, q) }
}

/// A vector to four significant figures of its own length (a component below that reads 0).
fn v4(v: Vec3) -> String {
    let m = v.mag();
    if !(m > 0.0) {
        return String::from("[0 0 0]");
    }
    format!("[{} {} {}]", rel4(v.x, m), rel4(v.y, m), rel4(v.z, m))
}

/// A point in millimetres.
fn p4(p: Vec3) -> String {
    let r = |x: f64| if libm::fabs(x) < 1e-9 { String::from("0") } else { n4(x) };
    format!("({}, {}, {}) mm", r(p.x), r(p.y), r(p.z))
}

/// THE sentences (the face only paints them): one per support (its name from `names`, by index), a pin's split, the
/// shared-node rule ONLY where two supports share nodes (naming both), the balance with its residuals as figures, and
/// what the totals are not.
pub fn reaction_lines(x: &Reactions, names: &[&str]) -> Vec<String> {
    let name = |i: usize| names.get(i).map_or_else(|| format!("support {}", i + 1), |n| String::from(*n));
    let mut out = Vec::new();
    for s in &x.supports {
        out.push(format!(
            "reaction at {}: {} N {} N on the part; its moment {} N mm {} N mm about {}",
            name(s.support),
            n4(s.force.mag()),
            v4(s.force),
            n4(s.moment.mag()),
            v4(s.moment),
            p4(s.about)
        ));
        if let Some(p) = s.pin {
            out.push(format!(
                "{} as a pin (axis {}): {} N across the axis and {} N along it",
                name(s.support),
                v4(p.axis),
                n4(p.shear),
                rel4(libm::fabs(p.axial), s.force.mag())
            ));
        }
    }
    for sh in &x.shared {
        out.push(format!(
            "{} and {} share {} nodes: their reaction is counted on {}, the first in the study",
            name(sh.first),
            name(sh.second),
            sh.nodes,
            name(sh.first)
        ));
    }
    let b = &x.balance;
    let (f, m) = x.residual();
    out.push(format!(
        "balance: the loads {} N and the reactions above {} N sum to {:.1e} N; their moments about {} sum to {:.1e} N mm",
        v4(b.applied_force),
        v4(x.supports.iter().fold(Vec3::ZERO, |s, r| s + r.force)),
        f,
        p4(b.centre),
        m
    ));
    out.push(String::from(
        "each reaction is its support's total: how it divides among bolts or pins on that face is not computed, and no fastener's strength is checked",
    ));
    out
}
