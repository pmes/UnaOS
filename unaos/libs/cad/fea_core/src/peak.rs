// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! HOW FAR THE PEAK CAN BE TRUSTED (FEA-PEAK-ESTIMATE, LEDGER SR1421; its design and every figure below in
//! docs/dev/evidence/wave36-seat/feapeak/). ONE place: a study's peak nodal von Mises stress, the study's own result and,
//! when the caller solved it, the SAME study on a COARSER mesh (fea_core never meshes; doc_core makes the companion at
//! twice the element size and half the segments per quarter turn), give a [`PeakTrust`]: three figures kept apart and
//! the sentences a person reads, built here and nowhere else.
//!
//! * C, the PATCH GAP (free, every study): the largest |von Mises(recovered) − von Mises(reported)| over the nodes of the
//!   elements holding the peak node, over the peak. Said as "the recovered and reported peaks agree within C %". Measured
//!   (release, Lamé exact, Kirsch Heywood, the lug's finest level): at or above the peak's true error at 9 of 10 levels;
//!   it MISSES Kirsch at h 20 (11.2 % against 16.5 %).
//! * D, THE FACT (with a companion): |peak − companion's peak| / peak, said as "the peak changed by D % from a coarser
//!   mesh". Measured at or above the true error at 6 of 7 levels; it misses Lamé at h 1.25 (0.067 % against 0.163 %).
//! * A, Richardson (SR1335's [`crate::extrapolate`], p 2 for T10, r the measured ratio of (V / N)^(1/3)): misses Lamé at
//!   h 2.5 (0.101 % against 0.230 %) and h 1.25 (the error stops near 0.16 % while the levels' differences keep shrinking
//!   as h²).
//! * E = max(A, C), THE ESTIMATE, said as "estimated to be within E % of the converged value" (never "at most", never
//!   "bound"): measured at or above the true error at every level where a companion exists (7 of 7; Kirsch h 20 has
//!   none).
//!
//! THE PEAK DOES NOT CONVERGE at a singular point; then no figure is given and the sentence says so. STATIC (free): the
//! peak node lies in an element touching a Fixed face or a Point support (SR1335's `on_support`, kept), an INSIDE CORNER
//! (two boundary triangles meeting at an interior angle above 180 + [`INSIDE_CORNER_DEG`] degrees), or a face load on a
//! face smaller than one element. DYNAMIC (a third, still coarser level, on request): the peak's level differences do not
//! shrink, the observed rate p = ln(d_coarse / d_fine) / ln r at most [`GROWS_P`] (the L-bracket's inside corner p −1.50;
//! Lamé 4.42, Kirsch 2.16, the lug 5.45).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use geom_core::Vec3;

use crate::richardson::{Extrapolated, Level};
use crate::shape::{Order, face_shape};
use crate::study::Study;
use crate::{StudyResult, extrapolate};

/// THE INSIDE-CORNER THRESHOLD (degrees past 180): an edge where two boundary triangles meet at an interior angle above
/// 180 + this is an inside (re-entrant) corner, whose stress is singular (Williams, J. Appl. Mech. 19 (1952) 526-528: a
/// free wedge past 180 degrees). The angle uses each triangle's QUADRATIC surface normal at the shared edge's mid point
/// (the roller-edge rule's, SR1335), so a tessellated hole wall or fillet, smooth on the true surface, reads near 180:
/// measured at the coarsest arcs the mesher makes (45 degrees per element edge, volmesh_core `MAX_ARC_STEP`; 2 per
/// quarter turn) the largest reading on the Lamé bore, the Kirsch hole, the lug's hole, the round-hole bar and an
/// L-bracket with its corner rounded r 5 is 181.6, while the corner nodes' flat facets there read up to 225 (which is
/// why the flat normals are not used). The L-bracket's sharp corner reads 270.
pub const INSIDE_CORNER_DEG: f64 = 20.0;

/// SHARP-40 (LEDGER SR1715): under this interior angle (degrees) a peak ON an outside edge is said with what such an edge is on a real part. No stress is
/// singular at an outside edge: MEASURED on three parts (doc_core tests/sharp.rs), 6 to 12 elements a quarter turn, it stays within 1.7 % from least to greatest.
pub const THIN_EDGE_DEG: f64 = 60.0;

/// THE GROWTH THRESHOLD: with three levels, a peak whose observed rate p (above) is at most this does not converge. The
/// T10 peak's rate on a smooth field is 2 (the stress converges as h², Strang & Fix ch. 3); at a singular point the
/// stress grows as r^(λ − 1) with λ − 1 between −0.5 (a crack) and 0 (Williams 1952), so the peak grows as h^(λ − 1), its
/// differences grow and p is negative. 0.5 sits between with a margin either side; measured 2.16 to 5.45 on Lamé,
/// Kirsch and the lug, −1.50 on the L-bracket's inside corner (three levels each, h 10 / 5 / 2.5 or 20 / 10 / 5).
pub const GROWS_P: f64 = 0.5;

/// Why the peak is not a reliable number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Singular {
    /// The peak node is in an element touching a Fixed face or a Point support (SR1335's `on_support`).
    Held { at: Vec3 },
    /// The peak node is in an element touching an inside corner of `degrees` (interior angle) at `at`.
    InsideCorner { at: Vec3, degrees: f64 },
    /// The peak node is in an element touching a face load's face of `area` mm², below one element's face (size²).
    SmallLoad { at: Vec3, area: f64 },
    /// Three levels: the peak's observed rate `p` is at most [`GROWS_P`].
    Grows { p: f64 },
    /// VOLMESH-CURVED-JACOBIAN-FLOOR (SR1619): the peak node is on an element folded past the mesher's floor (its scaled
    /// Jacobian `least`, at `at`).
    Folded { at: Vec3, least: f64 },
}

/// Why the peak was not checked on a coarser mesh (the caller's reasons; the words are built here).
#[derive(Clone, Debug, PartialEq)]
pub enum Unchecked {
    /// The caller's automatic limit is 0: never automatic.
    Off,
    /// The coarser mesh is past the caller's automatic limit `limit` (degrees of freedom): `dofs` when it was meshed,
    /// None when the mesher refused it by its estimate first.
    Larger { dofs: Option<u64>, limit: u64 },
    /// The caller's watch stopped the check.
    Stopped,
    /// The coarser mesh or its solve was refused: `said`, the refusal's own sentence.
    Refused { said: String },
}

/// What the coarser mesh said.
#[derive(Clone, Debug, PartialEq)]
pub enum Check {
    Unchecked(Unchecked),
    /// The figures: the companion's peak, the measured size ratio r (companion's (V / N)^(1/3) over the study's), D
    /// `changed`, A `richardson` (relative, p as used), E `estimate` = max(A, C); `rate` the observed p when a third level
    /// was given.
    Done { coarse_peak: f64, ratio: f64, changed: f64, richardson: f64, p: f64, estimate: f64, rate: Option<f64> },
    /// The peak is at different places on the two meshes: no figure.
    Moved { fine_at: Vec3, coarse_at: Vec3 },
}

/// The caller's companion levels, or why there is none.
#[derive(Clone, Debug)]
pub enum Companion<'a> {
    /// The same study on a coarser mesh, and optionally on a coarser one still.
    Coarse { coarse: Level<'a>, third: Option<Level<'a>> },
    /// No companion, and why.
    Unchecked(Unchecked),
}

/// How far a study's peak can be trusted.
#[derive(Clone, Debug, PartialEq)]
pub struct PeakTrust {
    /// The reported peak (MPa) and where.
    pub peak: f64,
    pub at: Vec3,
    /// C, the patch gap (relative).
    pub patch_gap: f64,
    pub singular: Option<Singular>,
    /// SHARP-40 (SR1715): the peak node is ON an outside edge under [`THIN_EDGE_DEG`]: its interior angle there (degrees).
    pub thin_edge: Option<f64>,
    pub check: Check,
    /// VOLMESH-THIN-FILLET (SR1555): the mesh's mid nodes moved off a curved face to keep an element valid
    /// (`VolMesh::moved`): (how many, the largest move in mm, the largest as a share of its local radius), and how many of
    /// them are on the elements holding the peak node; None when none moved.
    pub moved: Option<Moved>,
    /// VOLMESH-CURVED-JACOBIAN-FLOOR (SR1619): the mesh's folded elements (`VolMesh::folded`); None when none is, or on T4.
    pub folded: Option<volmesh_core::Folded>,
}

/// VOLMESH-THIN-FILLET (SR1555): what [`PeakTrust::moved`] says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moved {
    pub count: u32,
    pub max_off: f64,
    pub max_share: f64,
    pub at_peak: u32,
}

/// VOLMESH-THIN-FILLET (SR1555): a mesh's moved mid nodes: (how many, the largest move in mm, the largest as a share of
/// its local radius); None when none moved.
pub fn moved_nodes_of(mesh: &volmesh_core::VolMesh) -> Option<(u32, f64, f64)> {
    let m = &mesh.moved;
    if m.is_empty() {
        return None;
    }
    let (a, b) = m.iter().fold((0.0f64, 0.0f64), |(a, b), o| (a.max(o.off), b.max(o.off / o.radius)));
    Some((m.len() as u32, a, b))
}

/// VOLMESH-THIN-FILLET (SR1555): the study mesh's moved mid nodes, and those on the elements holding the peak node.
pub fn moved_nodes(s: &Study, r: &StudyResult) -> Option<Moved> {
    let m = &s.mesh.moved;
    if m.is_empty() {
        return None;
    }
    let n = r.worst.node as u32;
    let mut patch: Vec<u32> = s.mesh.tets.iter().filter(|t| t.contains(&n)).flat_map(|t| t.iter().copied()).collect();
    patch.sort_unstable();
    patch.dedup();
    let at_peak = m.iter().filter(|o| patch.binary_search(&o.node).is_ok()).count() as u32;
    let (max_off, max_share) = m.iter().fold((0.0f64, 0.0f64), |(a, b), o| (a.max(o.off), b.max(o.off / o.radius)));
    Some(Moved { count: m.len() as u32, max_off, max_share, at_peak })
}

/// C: the largest |recovered − reported| von Mises over the active nodes of the elements holding the peak node, over the
/// peak (T10 every node, T4 the corners).
pub fn patch_gap(s: &Study, r: &StudyResult) -> f64 {
    let n = r.worst.node as u32;
    let k = r.order.nodes();
    let mut g = 0.0f64;
    for t in s.mesh.tets.iter().filter(|t| t[..k].contains(&n)) {
        for &j in &t[..k] {
            let j = j as usize;
            g = g.max((r.estimate.recovered_von_mises[j] - r.nodal_von_mises[j]).abs());
        }
    }
    g / r.worst.von_mises.abs()
}

/// An edge of the mesh's surface: its mid point, its interior angle (degrees) and its corner and mid nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InsideEdge {
    pub at: Vec3,
    pub degrees: f64,
    pub nodes: [usize; 3],
}

/// The interior angle (degrees) at every boundary edge two boundary triangles share, from each triangle's quadratic
/// surface normal at the edge's mid point; the edge is concave when the second triangle's third corner lies outside the
/// first's tangent plane. Every edge whose angle exceeds `above` is returned (`above` 180: every concave edge).
pub fn inside_edges(m: &volmesh_core::VolMesh, above: f64) -> Vec<InsideEdge> {
    edges_where(m, &|degrees| degrees > above)
}

/// SHARP-40 (SR1715): the least interior angle under [`THIN_EDGE_DEG`] of the surface's edges that hold `node`.
pub fn thin_edge(m: &volmesh_core::VolMesh, node: usize) -> Option<f64> {
    outside_edges(m, THIN_EDGE_DEG).iter().filter(|e| e.nodes.contains(&node)).map(|e| e.degrees).min_by(f64::total_cmp)
}

/// Every edge of the surface whose interior angle is under `under` degrees, by the same reading.
pub fn outside_edges(m: &volmesh_core::VolMesh, under: f64) -> Vec<InsideEdge> {
    edges_where(m, &|degrees| degrees < under)
}

fn edges_where(m: &volmesh_core::VolMesh, wanted: &dyn Fn(f64) -> bool) -> Vec<InsideEdge> {
    use alloc::collections::BTreeMap;
    let x = |i: u32| m.nodes[i as usize];
    let mut edges: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (ti, b) in m.boundary.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (b.nodes[k], b.nodes[(k + 1) % 3]);
            edges.entry((p.min(q), p.max(q))).or_default().push(ti);
        }
    }
    // The quadratic normal of boundary triangle `t` at the mid point of its edge (kp, kq), and that edge's mid node.
    let normal = |t: usize, kp: usize, kq: usize| -> Option<(Vec3, u32)> {
        let b = &m.boundary[t];
        const C: [[f64; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let st = [(C[kp][0] + C[kq][0]) * 0.5, (C[kp][1] + C[kq][1]) * 0.5];
        let (_, dn) = face_shape(true, st);
        let (mut xs, mut xt) = (Vec3::ZERO, Vec3::ZERO);
        for j in 0..6 {
            xs += x(b.nodes[j]) * dn[j][0];
            xt += x(b.nodes[j]) * dn[j][1];
        }
        let n = xs.cross(xt);
        let km = match (kp.min(kq), kp.max(kq)) {
            (0, 1) => 3,
            (1, 2) => 4,
            _ => 5,
        };
        if n.mag() > 0.0 { Some((n * (1.0 / n.mag()), b.nodes[km])) } else { None }
    };
    let mut out = Vec::new();
    for (&(p, q), tris) in &edges {
        let [ta, tb] = tris[..] else { continue };
        let slots = |t: usize| {
            let b = &m.boundary[t];
            ((0..3).find(|&k| b.nodes[k] == p), (0..3).find(|&k| b.nodes[k] == q))
        };
        let ((Some(ap), Some(aq)), (Some(bp), Some(bq))) = (slots(ta), slots(tb)) else { continue };
        let (Some((na, mid_node)), Some((nb, _))) = (normal(ta, ap, aq), normal(tb, bp, bq)) else { continue };
        let theta = libm::acos(na.dot(nb).clamp(-1.0, 1.0));
        let mid = x(mid_node);
        let third = m.boundary[tb].nodes[3 - bp - bq];
        let convex = (x(third) - mid).dot(na) < 0.0;
        let degrees = (if convex { core::f64::consts::PI - theta } else { core::f64::consts::PI + theta }).to_degrees();
        if wanted(degrees) {
            out.push(InsideEdge { at: mid, degrees, nodes: [p as usize, q as usize, mid_node as usize] });
        }
    }
    out
}

/// The active nodes of the elements holding `node` (mesh numbering).
fn patch(s: &Study, k: usize, node: usize) -> Vec<usize> {
    let n = node as u32;
    let mut v: Vec<usize> = Vec::new();
    for t in s.mesh.tets.iter().filter(|t| t[..k].contains(&n)) {
        for &j in &t[..k] {
            if !v.contains(&(j as usize)) {
                v.push(j as usize);
            }
        }
    }
    v
}

/// The static rules on one level: the peak in an element touching a held face or point (SR1335's flag), an inside
/// corner, or a face load's face smaller than one element.
pub fn singular_static(s: &Study, r: &StudyResult) -> Option<Singular> {
    let w = &r.worst;
    if w.on_support {
        return Some(Singular::Held { at: w.point });
    }
    let k = r.order.nodes();
    let near = patch(s, k, w.node);
    let mut corner: Option<InsideEdge> = None;
    for e in inside_edges(s.mesh, 180.0 + INSIDE_CORNER_DEG) {
        if e.nodes.iter().any(|n| near.contains(n)) && corner.is_none_or(|c| e.degrees > c.degrees) {
            corner = Some(e);
        }
    }
    if let Some(c) = corner {
        return Some(Singular::InsideCorner { at: c.at, degrees: c.degrees });
    }
    let one = r.size * r.size;
    for l in &s.loads {
        let Some(face) = l.face() else { continue };
        let Ok(id) = s.face_id(face, "load", 0) else { continue };
        let mut area = 0.0;
        let mut touches = false;
        for b in s.mesh.boundary.iter().filter(|b| b.face == id) {
            let p = |i: usize| s.mesh.nodes[b.nodes[i] as usize];
            area += (p(1) - p(0)).cross(p(2) - p(0)).mag() * 0.5;
            touches |= b.nodes.iter().any(|&n| near.contains(&(n as usize)));
        }
        if touches && area < one {
            return Some(Singular::SmallLoad { at: w.point, area });
        }
    }
    // SR1619: an element folded by the round face it lies on.
    if r.order == Order::T10 {
        for (e, _) in s.mesh.tets.iter().enumerate().filter(|(_, t)| t.contains(&(w.node as u32))) {
            let x = s.mesh.element(e);
            let least = volmesh_core::t10_scaled_jacobian(&x);
            if least < volmesh_core::MIN_SCALED_JACOBIAN {
                return Some(Singular::Folded { at: (x[0] + x[1] + x[2] + x[3]) / 4.0, least });
            }
        }
    }
    None
}

/// The observed rate of three peaks on three levels (each (peak, h), finest first): p = ln(|c − t| / |f − c|) / ln r, r
/// the geometric mean of the two size ratios; None when the finer difference is zero (nothing to grow) or a ratio is not
/// above 1. Pure.
pub fn observed_rate(fine: (f64, f64), coarse: (f64, f64), third: (f64, f64)) -> Option<f64> {
    let (d21, d32) = ((fine.0 - coarse.0).abs(), (coarse.0 - third.0).abs());
    let r = libm::sqrt((coarse.1 / fine.1) * (third.1 / coarse.1));
    if !(d21 > 0.0) || !(r > 1.0) {
        return None;
    }
    if !(d32 > 0.0) {
        return Some(f64::NEG_INFINITY);
    }
    Some(libm::log(d32 / d21) / libm::log(r))
}

/// THE DYNAMIC RULE on three levels' peaks (each (peak, h), finest first): `Singular::Grows` when the observed rate is
/// at most [`GROWS_P`]. Pure.
pub fn grows(fine: (f64, f64), coarse: (f64, f64), third: (f64, f64)) -> Option<Singular> {
    match observed_rate(fine, coarse, third) {
        Some(p) if p <= GROWS_P => Some(Singular::Grows { p }),
        _ => None,
    }
}

/// THE STATEMENT of `fine`'s peak: C always, the static rules always, the companion's figures when the caller solved
/// one (refused `Unchecked::Refused` when the levels are not the same study or not refined enough, SR1335's rules), the
/// dynamic rule when a third level is given.
pub fn peak_trust(fine: Level, companion: Companion) -> PeakTrust {
    let r = fine.result;
    let patch_gap = patch_gap(fine.study, r);
    let mut singular = singular_static(fine.study, r);
    let check = match companion {
        Companion::Unchecked(why) => Check::Unchecked(why),
        Companion::Coarse { coarse, third } => match crate::richardson(fine, coarse, third, crate::UNCONVERGED) {
            Err(e) => Check::Unchecked(Unchecked::Refused { said: format!("{e}") }),
            Ok(rich) => match rich.peak_von_mises {
                Extrapolated::Moved { fine_at, coarse_at } => Check::Moved { fine_at, coarse_at },
                _ => {
                    let (f, c) = (r.worst.von_mises, coarse.result.worst.von_mises);
                    let ratio = coarse.result.size / r.size;
                    let p = match fine.study.order {
                        Order::T10 => 2.0,
                        Order::T4 => 1.0,
                    };
                    // A from the plain two-level Richardson: the third level gives the rate below, not A's p.
                    let Extrapolated::Bound { relative, p: pa, .. } = extrapolate((f, r.size), (c, coarse.result.size), None, p) else {
                        unreachable!("extrapolate always bounds")
                    };
                    let levels = third.map(|t| ((f, r.size), (c, coarse.result.size), (t.result.worst.von_mises, t.result.size)));
                    let rate = levels.and_then(|(a, b, t)| observed_rate(a, b, t));
                    if singular.is_none() {
                        singular = levels.and_then(|(a, b, t)| grows(a, b, t));
                    }
                    if singular.is_none() {
                        if let Extrapolated::OnSupport { at } = rich.peak_von_mises {
                            singular = Some(Singular::Held { at });
                        }
                    }
                    let changed = (f - c).abs() / f.abs();
                    Check::Done { coarse_peak: c, ratio, changed, richardson: relative, p: pa, estimate: relative.max(patch_gap), rate }
                }
            },
        },
    };
    PeakTrust { peak: r.worst.von_mises, at: r.worst.point, patch_gap, singular, thin_edge: thin_edge(fine.study.mesh, r.worst.node), check, moved: moved_nodes(fine.study, r), folded: if r.order == Order::T10 { fine.study.mesh.folded() } else { None } }
}

/// A relative figure as a percentage with the shown digits (two decimals below 10 %, one above), rounded UP when the
/// sentence says "within" (`up`), to nearest otherwise: the number is literally what its words say.
pub fn percent(x: f64, up: bool) -> String {
    let v = x * 100.0;
    let scale = if v < 10.0 { 100.0 } else { 10.0 };
    // + 0.0: a rounding's share is "0.00 %", never "-0.00 %".
    let shown = if up { libm::ceil(v * scale - 1e-9) / scale } else { libm::round(v * scale) / scale } + 0.0;
    if v < 10.0 { format!("{shown:.2} %") } else { format!("{shown:.1} %") }
}

/// VOLMESH-CURVED-JACOBIAN-FLOOR (SR1619): THE sentence for a mesh's folded elements.
pub fn folded_words(f: &volmesh_core::Folded) -> String {
    format!(
        "{} element{} folded by the round face {} on, the worst to {:.3} of its flat shape ({} wanted) at ({:.3}, {:.3}, {:.3}): the stress there is not reliable",
        f.count,
        if f.count == 1 { " is" } else { "s are" },
        if f.count == 1 { "it lies" } else { "they lie" },
        f.least,
        volmesh_core::MIN_SCALED_JACOBIAN,
        f.at.x,
        f.at.y,
        f.at.z
    )
}

impl PeakTrust {
    /// The sentences a person reads, in order. A singular peak gets one sentence and no figure; otherwise the patch gap,
    /// then the coarser mesh's fact and estimate, or why there is none.
    pub fn sentences(&self) -> Vec<String> {
        let mut out = Vec::new();
        // VOLMESH-THIN-FILLET (SR1555): said first, whatever else is said: the mesh is a little off the curved face.
        if let Some(m) = self.moved {
            out.push(format!(
                "{} mid nodes were moved off a curved face to keep their elements valid, at most {:.4} mm ({} of the local radius)",
                m.count,
                m.max_off,
                percent(m.max_share, true)
            ));
            if m.at_peak > 0 {
                out.push(format!(
                    "{} of them are on the elements around the peak: the peak is read where the mesh is up to {:.4} mm off the true surface",
                    m.at_peak, m.max_off
                ));
            }
        }
        if let Some(f) = self.folded {
            out.push(folded_words(&f));
        }
        if let Some(s) = self.singular {
            out.push(String::from(match s {
                Singular::InsideCorner { .. } => {
                    "the highest stress is at a sharp inside corner, where the stress grows as the mesh is refined; it is not a reliable number: round the corner or read the stress a little away from it"
                }
                Singular::Held { .. } => {
                    "the highest stress is where a held face or point meets the free part, where the stress does not settle as the mesh is refined; it is not a reliable number: read the stress a little away from it"
                }
                Singular::SmallLoad { .. } => {
                    "the highest stress is under a load on a face smaller than one element, where the stress grows as the mesh is refined; it is not a reliable number: spread the load over a larger face or read the stress a little away from it"
                }
                Singular::Folded { .. } => {
                    "the highest stress is on a folded element, where the stress is not reliable; it is not a reliable number: use a finer h or more element edges per quarter turn (quarter=) there"
                }
                Singular::Grows { .. } => {
                    "the highest stress grew each time the mesh was refined and does not settle; it is not a reliable number: round any sharp corner there or read the stress a little away from it"
                }
            }));
            return out;
        }
        if let Some(degrees) = self.thin_edge {
            out.push(format!("the highest stress is on a sharp outside edge of {degrees:.1} degrees; the figure holds as the mesh is refined, but so thin an edge chips or wears on a real part: round or chamfer it and study again"));
        }
        out.push(format!("the recovered and reported peaks agree within {} on the elements around the peak", percent(self.patch_gap, true)));
        match &self.check {
            Check::Done { ratio, changed, estimate, .. } => {
                out.push(format!(
                    "the peak changed by {} from a coarser mesh whose elements are on average {:.2} times as large",
                    percent(*changed, false),
                    ratio
                ));
                out.push(format!("the peak is estimated to be within {} of the converged value", percent(*estimate, true)));
            }
            Check::Moved { .. } => out.push(String::from(
                "the peak is at different places on this mesh and the coarser one, so no figure is given for how far it can be trusted",
            )),
            Check::Unchecked(u) => out.push(match u {
                Unchecked::Off => String::from("the peak was not checked on a coarser mesh: the automatic check is off; ask for the check"),
                Unchecked::Larger { dofs: Some(d), limit } => format!(
                    "the peak was not checked on a coarser mesh: that mesh has {d} degrees of freedom, past the automatic limit of {limit}; ask for the check"
                ),
                Unchecked::Larger { dofs: None, limit } => format!(
                    "the peak was not checked on a coarser mesh: that mesh would be past the automatic limit of {limit} degrees of freedom; ask for the check"
                ),
                Unchecked::Stopped => String::from("the check of the peak on a coarser mesh was stopped; the study's result stands"),
                Unchecked::Refused { said } => format!("the peak could not be checked on a coarser mesh: {said}"),
            }),
        }
        out
    }
}
