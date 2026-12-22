// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: BONDED BODIES (FEA-MULTIMATERIAL, LEDGER SR1586): one static study over
//! bodies of different materials glued where they touch.
//!
//! * THE MESH. Each body brings its own [`VolMesh`] (its names, its boundary, its own body) and the number of each of its
//!   nodes in the whole; bodies share the nodes of a glued face, so the displacement is one field across it and no tie
//!   constraint exists. `glued` names the body faces that are bonds. T10 only.
//! * THE SOLVE is `crate::study`'s own road on the whole, each element with its body's stiffness, density and expansion:
//!   one load vector, one rigid-motion check, one set of reactions, one balance.
//! * THE STRESS IS PER BODY. Nothing is averaged across a bond (the stress jumps there): each body's Gauss points, nodal
//!   average, recovered field, estimate and factor of safety are formed on its own elements with its own material, so a
//!   node on a bond carries one stress per body. [`BodyResult::result`] is a whole [`StudyResult`], so what reads one
//!   (`peak_trust`, a face's paint) reads a body; its reactions, balance and cost are the WHOLE study's.
//! * THE BOND'S EDGE. Where a bond between unlike materials ends at a free surface or turns a corner, linear elasticity's
//!   stress is singular (Bogy, J. Appl. Mech. 38 (1971) 377-386, recalled): it grows with every refinement. RULE: an
//!   element holding a node within [`BOND_ZONE`] x the thinnest body's wall (2 V / S, twice its volume over its surface)
//!   of such an edge is left out of its body's peak, its safety and its recovered peak; the share of the body's volume
//!   left out is said ([`BodyResult::left_out`]). Bodies of one material (the same stiffness and expansion) have no such
//!   edge and nothing is left out.
//! * NOT MODELLED, AND SAID ([`GLUED`]): sliding, a gap, a press fit, the strength of the glue.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use alloc::format;

use geom_core::linalg::{Precond, SymCsr};
use geom_core::{Mat3, Tol, Vec3};
use material_core::{Material, Process};
use volmesh_core::{Id, Ref, VolMesh};

use crate::FeaError;
use crate::assemble::Mats;
use crate::coarse::{MeshTooCoarse, coarse};
use crate::reaction::Reactions;
use crate::result::{self, Balance, Cost, Peak, StudyResult, Work};
use crate::solve::Solved;
use crate::study::{Active, Load, Progress, Road, Study, Support, active};
use crate::support::{Frames, centre};
use crate::{Stage, element};

/// How far from a bond's edge a body's stress is left out, as a share of the thinnest body's wall (2 V / S). MEASURED
/// (tests/bonded_edge.rs, the bimetal strip at 2, 3, 4 and 5 elements a layer): the steel's highest stress next to the edge
/// 197.6 / 222.1 / 239.2 / 252.7 MPa, never settling; the peak read outside a quarter of the wall still climbs 4.4 % a
/// step, outside half of it 121.9 / 127.5 / 124.3 / 127.2 (`kinds::LOCAL_ZONE`'s half thickness, the same rule).
pub const BOND_ZONE: f64 = 0.5;

/// What every bonded result says.
pub const GLUED: &str = "the bodies are glued where they touch: no sliding and no gap; the strength of the glue itself is not judged";

/// One body of a bonded study.
#[derive(Clone, Copy, Debug)]
pub struct BondedBody<'a> {
    pub mesh: &'a VolMesh,
    /// Each node of `mesh` in the whole's numbering.
    pub nodes: &'a [u32],
    /// The body's glued faces, each with the index of the body it is glued to.
    pub glued: &'a [(Id, usize)],
    pub material: &'a Material,
    pub build: Option<Mat3>,
    pub process: Process,
}

/// A static study of bodies glued where they touch. Supports and loads each name the body they are on (the index is not
/// read for a gravity or a temperature: both act on every body). The parameters are [`Study`]'s.
#[derive(Clone, Debug)]
pub struct BondedStudy<'a> {
    pub bodies: Vec<BondedBody<'a>>,
    pub supports: Vec<(usize, Support)>,
    pub loads: Vec<(usize, Load)>,
    pub road: Road,
    pub precond: Precond,
    pub budget: usize,
    pub tol: Tol,
}

impl<'a> BondedStudy<'a> {
    pub fn new(bodies: Vec<BondedBody<'a>>, tol: Tol) -> BondedStudy<'a> {
        BondedStudy { bodies, supports: Vec::new(), loads: Vec::new(), road: Road::Auto, precond: Precond::Sa, budget: usize::MAX, tol }
    }

    /// Body `i` as a study of its own (its mesh, material, supports and loads; the gravity and the temperature are every
    /// body's): what `peak_trust` and `richardson` read beside [`BodyResult::result`]. Never solved alone.
    pub fn body(&self, i: usize) -> Study<'a> {
        let b = &self.bodies[i];
        let mut s = Study::new(b.mesh, b.material, self.tol);
        s.build = b.build;
        s.process = b.process;
        s.supports = self.supports.iter().filter(|x| x.0 == i).map(|x| x.1.clone()).collect();
        s.loads = self.loads.iter().filter(|x| x.0 == i || x.1.face().is_none()).map(|x| x.1.clone()).collect();
        s.budget = self.budget;
        s
    }
}

/// The bodies as the whole study's road reads them.
#[derive(Debug)]
pub(crate) struct Parts<'a> {
    pub bodies: &'a [BondedBody<'a>],
    /// Each element's body.
    pub of: Vec<u32>,
    /// What the whole holds beside the bodies' own meshes: its mesh and the element lists (two, one in the stiffnesses).
    pub bytes: usize,
    on_support: Vec<usize>,
    on_load: Vec<usize>,
}

/// Body `b`'s face `id` as the whole's boundary carries it (the bodies' Ids repeat: each mints from 1).
fn whole_id(b: usize, id: Id) -> Id {
    Id(((b as u64 + 1) << 40) | id.0)
}

impl Parts<'_> {
    pub fn face_id(&self, r: &Ref, item: &'static str, index: usize) -> Result<Id, FeaError> {
        let on = if item == "load" { &self.on_load } else { &self.on_support };
        let b = on[index];
        let id = crate::support::face_id(self.bodies[b].mesh, r, item, index)?;
        if let Some(&(_, to)) = self.bodies[b].glued.iter().find(|g| g.0 == id) {
            return Err(FeaError::GluedFace { face: r.clone(), item, index, to });
        }
        Ok(whole_id(b, id))
    }
}

/// One body's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyResult {
    /// The body's own field, peak, safety and estimate (on its own mesh's numbering); `reactions`, `balance` and `cost`
    /// are the whole study's.
    pub result: StudyResult,
    /// The share (0..1) of the body's volume left out of its peak near a bond's edge, and how near (mm); (0, 0) where no
    /// bond of the study joins unlike materials.
    pub left_out: f64,
    pub zone: f64,
    /// Whether each node is one the peak was read over.
    pub read: Vec<bool>,
    /// The highest von Mises stress in the elements left out, and where: never a figure to judge by, kept for the record.
    pub near_edge: Option<(f64, Vec3)>,
}

impl BodyResult {
    /// Whether anything of the body was outside the bond's edge zone: false gives no peak and no factor of safety.
    pub fn has_peak(&self) -> bool {
        self.read.iter().any(|&r| r)
    }
    /// The factor of safety against THIS body's strength (None: nothing left to read it on, no strength figure, no stress).
    pub fn factor(&self) -> Option<f64> {
        self.result.safety.as_ref().ok()?.factor.filter(|_| self.has_peak())
    }
    /// What was left out and why, in words; None when nothing was.
    pub fn edge_words(&self) -> Option<String> {
        if !(self.zone > 0.0) {
            return None;
        }
        let z = libm::ceil(self.zone * 100.0) / 100.0;
        Some(if self.has_peak() {
            format!(
                "left out: the elements that reach within {z} mm of the bond's edge ({} of this body), where two different materials meet and the stress grows as the mesh is refined; no figure is reliable there",
                crate::peak::percent(self.left_out, true)
            )
        } else {
            format!(
                "no peak stress is given: every element of this body reaches within {z} mm of the bond's edge, where two different materials meet and the stress grows as the mesh is refined; use a finer mesh"
            )
        })
    }
}

/// A bonded study's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct BondedResult {
    /// One per body, in the study's order.
    pub bodies: Vec<BodyResult>,
    /// The displacement per node of the whole, and the largest.
    pub displacement: Vec<Vec3>,
    pub peak_displacement: Peak,
    pub reactions: Reactions,
    pub balance: Balance,
    pub energy: f64,
    pub work: Work,
    pub cost: Cost,
    /// The energy-norm error estimate over all the bodies: sqrt(Σ η²) / sqrt(|u|² + Σ η²).
    pub relative: f64,
    /// A figure of any body's material is recalled.
    pub recalled: bool,
    pub volume: f64,
}

impl BondedResult {
    /// THE figure a person asks first: the lowest factor of safety of any body, and WHICH body.
    pub fn lowest(&self) -> Option<(usize, f64)> {
        self.bodies.iter().enumerate().filter_map(|(i, b)| b.factor().map(|f| (i, f))).min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// The bodies as one mesh: nodes in the whole's numbering, the elements body by body, the boundary the faces that are not
/// glued. Refuses a body whose node list does not fit its mesh, a number no body fills, and a shared node whose places
/// differ (`BondNodes`).
fn whole(s: &BondedStudy) -> Result<(VolMesh, Vec<u32>), FeaError> {
    let bad = |body: usize, what: &'static str| FeaError::BondNodes { body, what };
    if s.bodies.is_empty() {
        return Err(bad(0, "there is no body"));
    }
    let n = s.bodies.iter().flat_map(|b| b.nodes.iter()).max().map_or(0, |&m| m as usize + 1);
    let mut nodes = vec![Vec3::splat(f64::NAN); n];
    let (mut tets, mut boundary, mut of, mut moved) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (bi, b) in s.bodies.iter().enumerate() {
        if b.nodes.len() != b.mesh.nodes.len() {
            return Err(bad(bi, "its node list is not as long as its mesh"));
        }
        for (&g, &x) in b.nodes.iter().zip(&b.mesh.nodes) {
            let at = &mut nodes[g as usize];
            if at.is_finite() && !(at.dist(x) <= s.tol.lin) {
                return Err(bad(bi, "a shared node is at two places"));
            }
            if !at.is_finite() {
                *at = x;
            }
        }
        let first = tets.len() as u32;
        let g = |i: u32| b.nodes.get(i as usize).copied().ok_or(bad(bi, "an element names a node past its mesh"));
        for t in &b.mesh.tets {
            let mut w = [0u32; 10];
            for (x, &i) in w.iter_mut().zip(t) {
                *x = g(i)?;
            }
            tets.push(w);
            of.push(bi as u32);
        }
        for t in &b.mesh.boundary {
            if b.glued.iter().any(|x| x.0 == t.face) {
                continue;
            }
            let mut w = *t;
            for x in &mut w.nodes {
                *x = g(*x)?;
            }
            w.element += first;
            w.face = whole_id(bi, t.face);
            boundary.push(w);
        }
        for m in &b.mesh.moved {
            moved.push(volmesh_core::OffSurface { node: g(m.node)?, ..*m });
        }
    }
    if nodes.iter().any(|x| !x.is_finite()) {
        return Err(bad(0, "a node of the whole belongs to no body"));
    }
    Ok((VolMesh { nodes, corners: 0, tets, boundary, body: s.bodies[0].mesh.body.clone(), moved }, of))
}

/// Run the study: [`run_watched`] with no watch.
pub fn run(s: &BondedStudy) -> Result<BondedResult, FeaError> {
    run_watched(s, &mut |_| true)
}

/// Run the study under `watch` ([`crate::run_watched`]'s rules, stages and refusals).
pub fn run_watched(s: &BondedStudy, watch: &mut dyn FnMut(Progress) -> bool) -> Result<BondedResult, FeaError> {
    let (mesh, of) = whole(s)?;
    let bytes = mesh.heap_bytes().saturating_add(of.capacity().saturating_mul(2 * core::mem::size_of::<u32>()));
    let parts = Parts { bodies: &s.bodies, of, bytes, on_support: s.supports.iter().map(|x| x.0).collect(), on_load: s.loads.iter().map(|x| x.0).collect() };
    for (item, list) in [("support", &parts.on_support), ("load", &parts.on_load)] {
        if list.iter().any(|&b| b >= s.bodies.len()) {
            return Err(FeaError::BondNodes { body: s.bodies.len(), what: if item == "load" { "a load is on a body past the list" } else { "a support is on a body past the list" } });
        }
    }
    let mut w = Study::new(&mesh, s.bodies[0].material, s.tol);
    w.supports = s.supports.iter().map(|x| x.1.clone()).collect();
    w.loads = s.loads.iter().map(|x| x.1.clone()).collect();
    w.road = s.road;
    w.precond = s.precond;
    w.budget = s.budget;
    w.parts = Some(&parts);
    crate::study::run_with(
        &w,
        watch,
        &|w: &Study, a: &Active, fr: &Frames, d: &Mats, f: &[f64], sv: Solved, rec: bool, base: usize, watch: &mut dyn FnMut(Progress) -> bool| {
            results(s, w, a, fr, d, f, sv, rec, base, watch)
        },
        |r| &mut r.cost,
    )
    .map(|mut r| {
        // Each body carries the whole's cost, its fallbacks included (said after `results`).
        let cost = r.cost;
        r.bodies.iter_mut().for_each(|b| b.result.cost = cost);
        r
    })
}

#[allow(clippy::too_many_arguments)]
fn results(
    s: &BondedStudy,
    w: &Study,
    a: &Active,
    fr: &Frames,
    d: &Mats,
    f: &[f64],
    sv: Solved,
    recalled_in: bool,
    base: usize,
    watch: &mut dyn FnMut(Progress) -> bool,
) -> Result<BondedResult, FeaError> {
    let stop = FeaError::Stopped { stage: Stage::Recovering };
    if !watch(Progress { stage: Stage::Recovering, fraction: Some(0.0), work: None }) {
        return Err(stop);
    }
    // Each body's own view, and the bytes of all of them counted before any is formed.
    let held = base
        .saturating_add(SymCsr::csr_bytes(sv.u.len(), sv.k.nnz()))
        .saturating_add(sv.u.capacity().saturating_mul(core::mem::size_of::<f64>()));
    let studies: Vec<Study> = (0..s.bodies.len()).map(|i| s.body(i)).collect();
    let mut need = held.saturating_add(3 * sv.u.len() * core::mem::size_of::<f64>());
    let mut views = Vec::with_capacity(studies.len());
    for st in &studies {
        let v = active(st)?;
        let c = coarse(st)?;
        let gauss: usize = (0..v.elements()).map(|e| element::stiffness_rule(v.order, &v.coords(e), s.tol).points.len()).sum();
        need = result::result_bytes(st, &v, need.saturating_add(v.bytes()), gauss, c.capacity().saturating_mul(core::mem::size_of::<MeshTooCoarse>()));
        views.push((v, c, gauss));
    }
    if need > s.budget {
        return Err(FeaError::TooLarge { elements: a.elements(), dofs: a.dofs(), bytes: need, budget: s.budget });
    }
    let m = result::mechanics(w, a, fr, f, &sv)?;
    let (displacement, peak_displacement) = result::displacement_of(a, &sv.u);
    let (_, diagonal) = centre(a);
    let cost = result::cost_of(&sv, a.nodes.len(), need, m.floor);
    let dt = crate::thermal::delta(w);
    let mut th = Vec::with_capacity(studies.len());
    for b in &s.bodies {
        th.push(crate::thermal::strain_of(b.material, b.build.as_ref(), dt)?.0);
    }
    let (edge, zone) = bond_edges(s, a, d, &th, &views);
    let mut bodies = Vec::with_capacity(studies.len());
    let (mut eta2, mut volume, mut recalled) = (0.0f64, 0.0f64, recalled_in);
    let count = studies.len() as f64;
    for (i, (st, (v, coarse, gauss))) in studies.iter().zip(views).enumerate() {
        if !watch(Progress { stage: Stage::Recovering, fraction: Some(i as f64 / count), work: None }) {
            return Err(stop);
        }
        let g = |n: usize| s.bodies[i].nodes[n] as usize;
        let di = &d.body(i).value;
        let u: Vec<f64> = (0..v.nodes.len()).flat_map(|n| [sv.u[3 * g(n)], sv.u[3 * g(n) + 1], sv.u[3 * g(n) + 2]]).collect();
        let r = result::field(&v, &u, di, &th[i], gauss, s.tol)?;
        let suspect = result::suspect_of(&v, &|n| fr.singular_suspect(g(n)));
        // The bond's edge: the elements left out, and every node of one.
        let near: Vec<bool> = v.nodes.iter().map(|&x| edge.iter().any(|&(p, q)| segment_distance(x, p, q) <= zone)).collect();
        let skip = result::suspect_of(&v, &|n| near[n]);
        let mut out = 0.0f64;
        let mut energy = 0.0f64;
        for e in 0..v.elements() {
            let (cell, x) = (v.cell(e), v.coords(e));
            if cell.iter().any(|&n| near[n]) {
                out += element::volume(v.order, &x, e, s.tol)?;
            }
            // ½ u_eᵀ K_e u_e: the body's own share of the strain energy.
            let ke = element::stiffness(v.order, &x, di, e, s.tol)?;
            let ue: Vec<f64> = cell.iter().flat_map(|&n| [u[3 * n], u[3 * n + 1], u[3 * n + 2]]).collect();
            energy += 0.5 * (0..ke.n).map(|p| ue[p] * (0..ke.n).map(|q| ke.k[p * ke.n + q] * ue[q]).sum::<f64>()).sum::<f64>();
        }
        let near_edge = (0..v.nodes.len()).filter(|&n| skip[n]).max_by(|&p, &q| r.nodal_von_mises[p].total_cmp(&r.nodal_von_mises[q])).map(|n| (r.nodal_von_mises[n], v.nodes[n]));
        let read: Vec<bool> = skip.iter().map(|k| !k).collect();
        let any = read.iter().any(|&x| x);
        let worst = result::worst_of(&v, &r.nodal_stress, &r.nodal_von_mises, &suspect, Some(&skip));
        let rec = d.body(i).recalled || recalled_in;
        let mut safety = result::safety_of(st, &v, &r.nodal_stress, &r.nodal_von_mises, &suspect, &worst, Some(&skip), rec);
        if let Ok(x) = &mut safety {
            recalled |= x.strength.recalled;
            x.factor = x.factor.filter(|_| any);
        }
        let (disp, pd) = result::displacement_of(&v, &u);
        let outside_linear = result::outside(st, &worst, &pd, diagonal);
        let mut estimate = result::estimated(st, &v, &r.gauss, &disp, di, &th[i], energy, &worst, &suspect, Some(&skip), rec)?;
        if let Ok(x) = &mut estimate.recovered_safety {
            x.factor = x.factor.filter(|_| any);
        }
        eta2 += estimate.eta * estimate.eta;
        volume += r.volume;
        let elements = v.elements() as f64;
        let body_recalled = rec || safety.as_ref().is_ok_and(|x| x.strength.recalled);
        bodies.push(BodyResult {
            left_out: out / r.volume,
            zone,
            read,
            near_edge,
            result: StudyResult {
                order: v.order,
                displacement: disp,
                gauss: r.gauss,
                nodal_stress: r.nodal_stress,
                nodal_von_mises: r.nodal_von_mises,
                worst,
                peak_gauss: r.peak_gauss,
                safety,
                outside_linear,
                reactions: m.reactions.clone(),
                balance: m.balance,
                energy,
                work: m.work,
                cost,
                recalled: body_recalled,
                peak_displacement: pd,
                volume: r.volume,
                size: libm::cbrt(r.volume / elements),
                estimate,
                unbounded: !coarse.is_empty(),
                coarse,
            },
        });
    }
    let reactions = crate::reaction::said(w, &m.reactions, &m.balance)?;
    let relative = libm::sqrt(eta2 / (2.0 * m.energy + eta2));
    Ok(BondedResult { bodies, displacement, peak_displacement, reactions, balance: m.balance, energy: m.energy, work: m.work, cost, relative, recalled, volume })
}

/// The distance from `x` to the segment p q.
fn segment_distance(x: Vec3, p: Vec3, q: Vec3) -> f64 {
    let d = q - p;
    let l = d.mag_sq();
    let t = if l > 0.0 { ((x - p).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
    x.dist(p + d * t)
}

/// The singular edges of the study's bonds as element edges (a corner to its mid node, the mid node to the other corner)
/// and how far from them a stress is left out: every edge of a glued triangle between UNLIKE bodies (their stiffness or
/// free thermal strain differs) that is also an edge of a free boundary triangle (the bond ends at a surface), or of a
/// glued triangle of another body pair, or where the bond itself turns by more than `INSIDE_CORNER_DEG`.
#[allow(clippy::type_complexity)]
fn bond_edges(s: &BondedStudy, a: &Active, d: &Mats, th: &[[f64; 6]], views: &[(Active, Vec<MeshTooCoarse>, usize)]) -> (Vec<(Vec3, Vec3)>, f64) {
    let unlike = |i: usize, j: usize| d.body(i).value != d.body(j).value || th[i] != th[j];
    type E = (usize, usize);
    let edges = |f: &[usize; 6]| -> [(E, usize); 3] { core::array::from_fn(|k| {
        let (p, q) = (f[k], f[(k + 1) % 3]);
        ((p.min(q), p.max(q)), f[3 + k])
    }) };
    let normal = |f: &[usize; 6]| {
        let n = (a.nodes[f[1]] - a.nodes[f[0]]).cross(a.nodes[f[2]] - a.nodes[f[0]]);
        n * (1.0 / n.mag())
    };
    // Every glued triangle once (from its lower body), in the whole's numbering: its edges -> (pair, normal, mid node).
    let mut on: BTreeMap<E, Vec<((usize, usize), Vec3, usize)>> = BTreeMap::new();
    for (i, (v, ..)) in views.iter().enumerate() {
        for (id, f) in &v.faces {
            let Some(&(_, j)) = s.bodies[i].glued.iter().find(|g| g.0 == *id) else { continue };
            if j < i {
                continue;
            }
            let g: [usize; 6] = core::array::from_fn(|k| s.bodies[i].nodes[f[k]] as usize);
            let n = normal(&g);
            for (e, mid) in edges(&g) {
                on.entry(e).or_default().push(((i, j), n, mid));
            }
        }
    }
    let mut free: BTreeMap<E, ()> = BTreeMap::new();
    for (_, f) in &a.faces {
        for (e, _) in edges(f) {
            free.insert(e, ());
        }
    }
    let turn = libm::cos(crate::peak::INSIDE_CORNER_DEG.to_radians());
    let mut out = Vec::new();
    for (e, ts) in &on {
        if !ts.iter().any(|t| unlike(t.0.0, t.0.1)) {
            continue;
        }
        let pair = ts.iter().any(|t| t.0 != ts[0].0);
        let bent = ts.len() == 2 && ts[0].1.dot(ts[1].1) < turn;
        if free.contains_key(e) || pair || bent {
            let (p, q, m) = (a.nodes[e.0], a.nodes[e.1], a.nodes[ts[0].2]);
            out.push((p, m));
            out.push((m, q));
        }
    }
    if out.is_empty() {
        return (out, 0.0);
    }
    let wall = views.iter().map(|(v, ..)| wall_of(v)).fold(f64::INFINITY, f64::min);
    (out, BOND_ZONE * wall)
}

/// A body's wall: twice its volume over its surface (a plate's thickness, half a long square bar's side), from its corner
/// tetrahedra.
fn wall_of(v: &Active) -> f64 {
    let x = |i: usize| v.nodes[i];
    let vol: f64 = (0..v.elements())
        .map(|e| {
            let c = v.cell(e);
            libm::fabs((x(c[1]) - x(c[0])).dot((x(c[2]) - x(c[0])).cross(x(c[3]) - x(c[0])))) / 6.0
        })
        .sum();
    let area: f64 = v.faces.iter().map(|(_, f)| 0.5 * (x(f[1]) - x(f[0])).cross(x(f[2]) - x(f[0])).mag()).sum();
    2.0 * vol / area
}
