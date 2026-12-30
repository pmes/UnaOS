// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: STEADY HEAT (FEA-CONDUCTION, LEDGER SR1736): how warm each place of a part is when
//! heat goes in at one face and out at another, on the stress study's own mesh, one unknown a node.
//!
//! * THE MATRIX. K_ij = ∫ k grad N_i · grad N_j dV on the stiffness rule; a face that loses heat to air adds ∫ h N_i N_j dA and
//!   the load ∫ h T_air N_i dA; power P into a face is the load ∫ (P / A) N_i dA. Faces on TRI6, exact for N_i N_j on a flat face.
//! * A JOINT (HEAT-JOINT, SR1798): two bodies that touch without being glued have their own nodes there; one with a conductance h adds
//!   ∫ h (N_i T_a − N_i T_b)² dA over the face they share, one without adds nothing.
//! * UNITS. Inside: mm, N, s, K. W/(m K) is N/(s K), the same number; a watt is 1,000 N mm/s; W/(m² K) is 1e-3 N/(mm s K).
//!   Outside (every pub figure): W, K. A temperature is counted from the one the part was made at.
//! * THE SOLVE. Held temperatures are eliminated as a prescribed motion is (crate::solve); then the envelope Cholesky within
//!   [`crate::ENVELOPE_FLOPS`], else PCG with IC(0).
//! * THE CHECK. grad of a constant is zero, so K's rows add to zero whatever the answer: the heat in less the heat out is the
//!   sum of what the solve left on its free rows. Past the study's tolerance `HeatUnbalanced`, and no temperature is given.
//!
//! What a stress study reads of it is [`Temps`], through [`crate::thermal::Warm`]. Heat that changes with time is
//! [`warming`]. Not modelled: a conductivity that changes with temperature, radiation, how a joint's conductance hangs on what presses it.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::{EnvelopeFactor, Pcg, Precond, Solution, SolveRefusal, SymCsr, floor_bound, norm_inf, solve_pcg_watched};
use material_core::{Field, Material, Model};
use volmesh_core::Ref;

use crate::element::{b_at, stiffness_rule, xi_of};
use crate::kinds::sig4;
use crate::load::face_quadrature;
use crate::result::Peak;
use crate::study::{Active, BALANCE_MARGIN, Progress, Road, Stage, Study, active};
use crate::{ENVELOPE_FLOPS, FeaError, IC0_SHIFTS};

#[path = "warming.rs"]
pub mod warming; // FEA-WARMING (SR1800)

/// A watt in N mm/s.
const WATT: f64 = 1e3;
/// The most heats said one by one.
const SAID: usize = 6;
/// A W/(m² K) in N/(mm s K).
const PER_M2: f64 = 1e-3;

/// What is known of the heat at one face.
#[derive(Clone, Debug, PartialEq)]
pub enum Heat {
    /// The face is kept `at` this temperature (K from the one the part was made at).
    Held { face: Ref, at: f64 },
    /// This many watts go into the face (out of it when negative), spread evenly over it.
    Power { face: Ref, watts: f64 },
    /// The face loses `h` W/(m² K) to air at the temperature `air`.
    Film { face: Ref, h: f64, air: f64 },
    /// HEAT-REST (SR1797): [`Heat::Film`] on every outside face no other heat names: of every body, or (not `every`) of the heat's own.
    Rest { h: f64, air: f64, every: bool },
}

impl Heat {
    /// The face it names; None for [`Heat::Rest`].
    pub fn face(&self) -> Option<&Ref> {
        match self {
            Heat::Held { face, .. } | Heat::Power { face, .. } | Heat::Film { face, .. } => Some(face),
            Heat::Rest { .. } => None,
        }
    }
    /// What a face that loses heat to air loses it by.
    fn film(&self) -> Option<(f64, f64)> {
        match self {
            Heat::Film { h, air, .. } | Heat::Rest { h, air, .. } => Some((*h, *air)),
            _ => None,
        }
    }
}

/// HEAT-JOINT (SR1798): the face two bodies share without being glued, triangle by triangle: its nodes on the first and on the second.
#[derive(Clone, Debug)]
pub(crate) struct Joint {
    pub bodies: [usize; 2],
    /// W/(m² K); None: nothing says how much heat crosses, and none is taken to.
    pub h: Option<f64>,
    /// FEA-JOINT-HEAT (SR1904): where `h` follows what presses the faces: the pressure it is for, and what presses each triangle's corners (MPa).
    pub press: Option<(f64, Vec<[f64; 3]>)>,
    pub tris: Vec<[[usize; 6]; 2]>,
}

impl Joint {
    /// The conductance in triangle `t` where its nodes' shares are `n`.
    fn h_at(&self, h: f64, t: usize, n: &[f64; 6]) -> f64 {
        let Some((p0, p)) = &self.press else { return h };
        let on = |a: usize, b: usize, c: usize| n[a] + 0.5 * (n[b] + n[c]);
        let here = p[t][0] * on(0, 3, 5) + p[t][1] * on(1, 3, 4) + p[t][2] * on(2, 4, 5);
        if here > 0.0 { h * libm::pow(here / p0, crate::bonded::POWER) } else { 0.0 }
    }

    /// Any heat crosses it: a conductance is given, and somewhere the faces are pressed.
    fn conducts(&self) -> bool {
        self.h.is_some() && self.press.as_ref().is_none_or(|(_, p)| p.iter().flatten().any(|&x| x > 0.0))
    }
}

/// What crosses a joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub bodies: [usize; 2],
    pub h: Option<f64>,
    /// From the first body into the second (W), and how much warmer the first is, on average over the face (K).
    pub watts: f64,
    pub drop: f64,
    /// FEA-JOINT-HEAT (SR1904): where `h` follows what presses the faces: the pressure it is for (MPa), its mean over the whole face, and the
    /// share of the face where they are apart and nothing crosses.
    pub follows: Option<[f64; 3]>,
}

impl Crossing {
    /// THE SENTENCE of contact `id` between the bodies `of`.
    pub fn words(&self, id: &str, of: &[String; 2]) -> String {
        let [a, b] = of;
        let Some(h) = self.h else {
            return format!("contact {id} is taken as not conducting: nothing says how much heat crosses from {a} to {b} there (conductance=)");
        };
        let (from, to, watts, drop) = if self.watts < 0.0 { (b, a, -self.watts, -self.drop) } else { (a, b, self.watts, self.drop) };
        if let Some([p0, mean, open]) = self.follows {
            let gap = if open > 1e-9 {
                format!("; over {} of the face they are apart and nothing crosses: the air there lets a little by, which is left out, so what is behind reads hotter than it is", crate::peak::percent(open, false))
            } else {
                String::new()
            };
            return format!(
                "contact {id} lets {} W across from {from} to {to}, {from} the warmer there by {} K on average, at {} W/(m² K) on average: {h} where it is pressed by {p0} MPa, and as the {}th power of what presses it elsewhere ({}){gap}",
                sig4(watts), sig4(drop), sig4(mean), crate::bonded::POWER, crate::bonded::POWER_SOURCE
            );
        }
        format!("contact {id} lets {} W across from {from} to {to}, {from} the warmer there by {} K on average, at {h} W/(m² K) over the whole face they share, pressed or open", sig4(watts), sig4(drop))
    }
}

/// The settled temperatures of a study.
#[derive(Clone, Debug, PartialEq)]
pub struct Temperatures {
    /// Per node (K), on the study's mesh (a bonded study's: the whole's numbering).
    pub at: Vec<f64>,
    /// Per body on its own mesh's numbering; empty for one body.
    pub(crate) bodies: Vec<Vec<f64>>,
    /// What was asked, each with its body.
    pub heats: Vec<(usize, Heat)>,
    /// The watts each of `heats` puts into the part (negative: takes out).
    pub into: Vec<f64>,
    /// HEAT-REST (SR1797): on how many faces each of `heats` is.
    pub faces: Vec<usize>,
    /// HEAT-JOINT (SR1798): what crosses each contact, in the study's order; and whether two of its bodies are glued.
    pub joints: Vec<Crossing>,
    pub(crate) glued: bool,
    /// FEA-JOINT-HEAT (SR1904): the turns the temperatures and what presses the joints took to agree; None: neither hangs on the other.
    pub turns: Option<crate::bonded::Turns>,
    /// FEA-WARMING (SR1800): how long (s) after the part was at one temperature all over; None: settled.
    pub when: Option<f64>,
    /// The hottest and the coldest place.
    pub hottest: Peak,
    pub coldest: Peak,
    /// By how many watts what goes in misses what comes out, and the most that was allowed.
    pub apart: f64,
    pub allowed: f64,
    /// What a stress study, which reads the temperature straight between an element's corners, leaves out: the most a mid
    /// node is off its edge's middle (K).
    pub straight: f64,
    /// A conductivity used is recalled.
    pub recalled: bool,
    pub road: Road,
    pub iterations: usize,
    /// The true relative residual.
    pub residual: f64,
    /// The solve's peak.
    pub bytes: usize,
}

/// The temperatures a stress study reads: [`Temperatures`] of one mesh.
#[derive(Clone, Copy, Debug)]
pub struct Temps<'a> {
    pub at: &'a [f64],
    pub heats: &'a [(usize, Heat)],
    pub recalled: bool,
    pub(crate) bytes: usize,
}

impl Temperatures {
    /// For the study of the whole mesh.
    pub fn whole(&self) -> Temps<'_> {
        let words = self.at.capacity() + self.bodies.iter().map(|b| b.capacity()).sum::<usize>();
        Temps { at: &self.at, heats: &self.heats, recalled: self.recalled, bytes: words.saturating_mul(core::mem::size_of::<f64>()) }
    }

    /// For body `i` of a bonded study.
    pub(crate) fn body(&self, i: usize) -> Temps<'_> {
        Temps { at: self.bodies.get(i).unwrap_or(&self.at), ..self.whole() }
    }

    /// MATERIAL-HOT (SR1913): the coldest and the warmest place of body `i` (K; of one body, 0).
    pub fn range(&self, i: usize) -> [f64; 2] {
        self.body(i).at.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |x, &t| [x[0].min(t), x[1].max(t)])
    }

    /// Per node of the bodies side by side, as a face draws them (one body: [`Temperatures::at`]).
    pub fn side_by_side(&self) -> Vec<f64> {
        if self.bodies.is_empty() { self.at.clone() } else { self.bodies.concat() }
    }

    /// What two meshes are compared by: the hottest, the coldest (K), what goes through (W) and [`Temperatures::straight`] (K).
    pub fn values(&self) -> [f64; 4] {
        [self.hottest.value, self.coldest.value, self.flows(), self.straight]
    }

    /// THE SENTENCES of the temperatures: `names` the heats' ids, `metals` each material and its id (a bonded study's each once).
    pub fn lines(&self, names: &[String], metals: &[(String, &Material)]) -> Vec<String> {
        let at = |p: &Peak| format!("{} K at ({:.3}, {:.3}, {:.3}) mm", sig4(p.value), p.point.x, p.point.y, p.point.z);
        let mut out = vec![format!("hottest {}, coldest {}, each counted from the temperature the part was made at", at(&self.hottest), at(&self.coldest))];
        // A part with many heats: the largest by name, the rest added up.
        let mut order: Vec<(&String, &f64)> = names.iter().zip(&self.into).collect();
        let mut rest = Vec::new();
        if order.len() > SAID {
            order.sort_by(|a, b| libm::fabs(*b.1).total_cmp(&libm::fabs(*a.1)));
            rest = order.split_off(SAID - 1);
        }
        let mut each: Vec<String> = order
            .into_iter()
            .map(|(n, w)| match *w {
                w if libm::fabs(w) <= self.allowed => format!("heat {n} passes nothing"),
                w if w > 0.0 => format!("heat {n} puts {} W into the part", sig4(w)),
                w => format!("heat {n} takes {} W out of it", sig4(-w)),
            })
            .collect();
        if !rest.is_empty() {
            let of = |sign: f64| sig4(rest.iter().map(|x| (sign * x.1).max(0.0)).sum());
            each.push(format!("the other {} heats put {} W in and take {} W out", rest.len(), of(1.0), of(-1.0)));
        }
        out.push(match self.when {
            None => format!("{}; what goes in is what comes out, to {:.0e} W", each.join("; "), self.apart.max(1e-12)),
            Some(t) => format!("after {}: {}; the rest warms the part or cools it", warming::time_words(t), each.join("; ")),
        });
        let conducts: Vec<String> = metals
            .iter()
            .filter_map(|(id, m)| {
                let k = m.field(Field::Conductivity).ok()?;
                Some(format!("{id} conducts {} {} ({}{})", k.published(), k.unit().symbol(), k.origin().map(|o| o + ", ").unwrap_or_default(), k.source()))
            })
            .collect();
        out.push(format!("{}: taken the same however hot it is", conducts.join("; ")));
        if self.glued {
            out.push(String::from("heat crosses a glued face whole; a real glue line holds some of it back"));
        }
        out.push(String::from(match self.when {
            None => "this is where the heat settles, not how long that takes; what a hot face loses by glowing is not in it",
            Some(_) => "every heat is taken to begin at once, on a part at one temperature all over, and to stay as it is; what a hot face loses by glowing is not in it",
        }));
        out
    }

    /// What a stress study made of them, said with its answer; `coarse` the [`Temperatures::values`] of the mesh its peak was checked on.
    pub fn stress_line(&self, coarse: Option<[f64; 4]>) -> String {
        let much = if self.straight > 1e-6 * libm::fabs(self.hottest.value - self.coldest.value) {
            let on = coarse.map(|c| format!(" (up to {} K on the coarser mesh: what that does to the peak is in the difference said above)", sig4(c[3])));
            format!("inside an element that is up to {} K off{}, and less on a finer mesh", sig4(self.straight), on.unwrap_or_default())
        } else {
            String::from("here nothing is lost by that")
        };
        format!("the stress is of the temperature at each element's corners and straight between them, an approximation: {much}")
    }

    /// Against the same study on a coarser mesh, `coarse` its [`Temperatures::values`].
    pub fn check_line(&self, coarse: [f64; 4]) -> String {
        let [hot, cold, w, _] = self.values();
        let share = if libm::fabs(w - coarse[2]) > self.allowed && w > 0.0 { format!(" ({})", crate::peak::percent(libm::fabs(w - coarse[2]) / w, true)) } else { String::new() };
        format!(
            "on the coarser mesh the hottest place is {} K, the coldest {} K and {} W go {}: apart from this by {} K, {} K and {} W{share}",
            sig4(coarse[0]),
            sig4(coarse[1]),
            sig4(coarse[2]),
            if self.when.is_some() { "in" } else { "through" },
            small(hot - coarse[0]),
            small(cold - coarse[1]),
            small(w - coarse[2])
        )
    }

    /// The watts that go through the part: all that goes in.
    pub fn flows(&self) -> f64 {
        self.into.iter().filter(|w| **w > 0.0).fold(0.0, |a, w| a + w)
    }
}

/// A difference to two figures; nought when it is rounding.
fn small(d: f64) -> String {
    let d = libm::fabs(d);
    if d < 1e-9 { String::from("0") } else { format!("{d:.*}", (1 - libm::floor(libm::log10(d)) as i32).max(0) as usize) }
}

/// The temperatures of the one body of `s` (its supports and loads are not read).
pub fn temperatures(s: &Study, heats: &[Heat], watch: &mut dyn FnMut(Progress) -> bool) -> Result<Temperatures, FeaError> {
    solve(s, heats.iter().map(|h| (0, h.clone())).collect(), &[], watch)
}

/// FEA-WARMING (SR1800): [`temperatures`] over time, from one temperature all over.
pub fn warming(s: &Study, heats: &[Heat], until: warming::Until, watch: &mut dyn FnMut(Progress) -> bool) -> Result<warming::Warming, FeaError> {
    warming::warm(s, heats.iter().map(|h| (0, h.clone())).collect(), &[], until, watch)
}

/// `m`'s conductivity in N/(s K), and whether it is recalled.
fn conductivity(m: &Material) -> Result<(f64, bool), FeaError> {
    match &m.model {
        Model::Isotropic(_) => m.field(Field::Conductivity).map(|k| (k.value(), k.is_recalled())).map_err(FeaError::Material),
        Model::Transverse(_) => Err(FeaError::HeatPrinted { id: m.id.to_string() }),
    }
}

/// ∫ k grad N_i · grad N_j dV of element `e` into `out` (i <= j).
fn element(a: &Active, e: usize, k: f64, tol: geom_core::Tol, out: &mut Vec<(usize, usize, f64)>) -> Result<(), FeaError> {
    let (coords, cell) = (a.coords(e), a.cell(e));
    crate::element::check_coords(a.order, &coords)?;
    let m = cell.len();
    let mut ke = [[0.0f64; 10]; 10];
    for (q, (p, w)) in stiffness_rule(a.order, &coords, tol).points.iter().enumerate() {
        let (bm, _) = b_at(a.order, &coords, xi_of(p), e, q)?;
        let f = k * w * bm.det_j / 6.0;
        // B's first three rows hold the gradients: ∂N_i/∂x in (0, 3i), ∂N_i/∂y in (1, 3i + 1), ∂N_i/∂z in (2, 3i + 2).
        let g = |i: usize, c: usize| bm.b[c][3 * i + c];
        for i in 0..m {
            for j in i..m {
                ke[i][j] += f * (g(i, 0) * g(j, 0) + g(i, 1) * g(j, 1) + g(i, 2) * g(j, 2));
            }
        }
    }
    for i in 0..m {
        for j in i..m {
            out.push((cell[i].min(cell[j]), cell[i].max(cell[j]), ke[i][j]));
        }
    }
    Ok(())
}

/// THE road: `heats` each on its body of `s` (a bonded study's whole, or one body), `joints` where its bodies touch without being glued.
pub(crate) fn solve(s: &Study, heats: Vec<(usize, Heat)>, joints: &[Joint], watch: &mut dyn FnMut(Progress) -> bool) -> Result<Temperatures, FeaError> {
    let mut tell = |x: f64| watch(Progress { stage: Stage::Heating, fraction: Some(x), work: None });
    let a = active(s)?;
    let sys = Sys::new(s, &a, heats, joints, false, &mut tell)?;
    steady(s, &a, &sys, &mut tell)
}

/// The study's heat as matrices.
struct Sys {
    heats: Vec<(usize, Heat)>,
    /// Each heat's triangles, and how many faces they are.
    tris: Vec<Vec<usize>>,
    faces: Vec<usize>,
    joints: Vec<Joint>,
    held: Vec<Option<(f64, usize)>>,
    mats: Vec<(f64, bool)>,
    recalled: bool,
    k: SymCsr,
    f: Vec<f64>,
    /// The nodes to find, their numbers in the reduced system, and it.
    free: Vec<usize>,
    place: Vec<usize>,
    kff: SymCsr,
    /// The held temperatures, nought elsewhere.
    start: Vec<f64>,
    building: usize,
    kept: usize,
}

impl Sys {
    /// `warming`: the part may gain heat for ever, so none of the faces need say how hot it is.
    fn new(s: &Study, a: &Active, heats: Vec<(usize, Heat)>, joints: &[Joint], warming: bool, tell: &mut dyn FnMut(f64) -> bool) -> Result<Sys, FeaError> {
    let stop = || FeaError::Stopped { stage: Stage::Heating };
    if joints.is_empty() {
        crate::support::connected(a)?;
    }
    let nn = a.nodes.len();
    for (i, (_, h)) in heats.iter().enumerate() {
        let (fine, positive) = match h {
            Heat::Held { at, .. } => (at.is_finite(), true),
            Heat::Power { watts, .. } => (watts.is_finite(), true),
            Heat::Film { h, air, .. } | Heat::Rest { h, air, .. } => (h.is_finite() && air.is_finite(), *h > 0.0),
        };
        if !fine {
            return Err(FeaError::NonFinite { what: "heat", index: i });
        }
        if !positive {
            return Err(FeaError::HeatFilm { heat: i });
        }
    }
    if !warming && !heats.iter().any(|h| !matches!(h.1, Heat::Power { .. })) {
        return Err(FeaError::HeatLoose);
    }
    // The faces, and the temperature each node is held at, by which item.
    let mut tris: Vec<Vec<usize>> = Vec::with_capacity(heats.len());
    let mut ids = Vec::with_capacity(heats.len());
    let mut held: Vec<Option<(f64, usize)>> = vec![None; nn];
    for (i, (b, h)) in heats.iter().enumerate() {
        let Some(face) = h.face() else {
            tris.push(Vec::new());
            ids.push(None);
            continue;
        };
        let id = s.face_on(*b, face, "heat", i)?;
        let on = crate::support::tris_on(a, id, face, "heat", i)?;
        if let Heat::Held { at, .. } = h {
            for &n in on.iter().flat_map(|&t| &a.faces[t].1[..a.face_nodes]) {
                match held[n] {
                    Some((was, first)) if was != *at => return Err(FeaError::HeatConflict { heat: i, other: first }),
                    Some(_) => {}
                    None => held[n] = Some((*at, i)),
                }
            }
        }
        tris.push(on);
        ids.push(Some(id));
    }
    // Heat given to a face that is held would go straight out again where it is held.
    for (i, (_, h)) in heats.iter().enumerate() {
        let same = |o: &usize| ids[*o].is_some() && ids[*o] == ids[i];
        if let Some(other) = (0..i).find(|o| same(o) && core::mem::discriminant(&heats[*o].1) == core::mem::discriminant(h) && !matches!(h, Heat::Held { .. })) {
            return Err(FeaError::HeatTwice { heat: i, other });
        }
        if let Some(other) = (0..i).find(|&o| same(&o) && (matches!(h, Heat::Held { .. }) || matches!(heats[o].1, Heat::Held { .. }))) {
            return Err(FeaError::HeatOnHeld { heat: i, other });
        }
    }
    // HEAT-REST (SR1797): every face left, body by body, each face's triangles together as if it were named by itself.
    let mut faces: Vec<usize> = ids.iter().map(|x| usize::from(x.is_some())).collect();
    for (i, (b, h)) in heats.iter().enumerate() {
        let Heat::Rest { every, .. } = h else { continue };
        let covers = |b: usize, every: bool, id: volmesh_core::Id| every || s.on_body(b, id);
        if let Some(other) = heats[..i].iter().position(|(o, x)| matches!(x, Heat::Rest { every: e, .. } if *e || *every || o == b)) {
            return Err(FeaError::HeatTwice { heat: i, other });
        }
        let mut left: alloc::collections::BTreeMap<volmesh_core::Id, Vec<usize>> = Default::default();
        for (t, f) in a.faces.iter().enumerate().filter(|(_, f)| !ids.contains(&Some(f.0)) && covers(*b, *every, f.0)) {
            left.entry(f.0).or_default().push(t);
        }
        if left.is_empty() {
            return Err(FeaError::HeatRestNone { heat: i });
        }
        faces[i] = left.len();
        tris[i] = left.into_values().flatten().collect();
    }
    // HEAT-JOINT (SR1798): a body that no heat reaches, through its glue or a joint that conducts, could be at any temperature.
    if !joints.is_empty() && !warming {
        let of = crate::support::pieces(a);
        let count = of.iter().filter(|&&p| p != u32::MAX).max().map_or(0, |&p| p as usize + 1);
        let mut known = vec![false; count];
        for (k, _) in held.iter().enumerate().filter(|x| x.1.is_some()) {
            known[of[k] as usize] = true;
        }
        for (_, on) in heats.iter().zip(&tris).filter(|x| x.0.1.film().is_some()) {
            on.iter().for_each(|&t| known[of[a.faces[t].1[0]] as usize] = true);
        }
        for _ in joints {
            for t in joints.iter().filter(|j| j.conducts()).filter_map(|j| j.tris.first()) {
                let [p, q] = [0, 1].map(|k| of[t[k][0]] as usize);
                let any = known[p] || known[q];
                (known[p], known[q]) = (any, any);
            }
        }
        if let Some(p) = known.iter().position(|k| !k) {
            let e = (0..a.elements()).find(|&e| of[a.cell(e)[0]] as usize == p).unwrap_or(0);
            return Err(FeaError::HeatLooseBody { body: s.body_of(e) });
        }
    }
    let mats = s.materials().iter().map(|(m, _)| conductivity(m)).collect::<Result<Vec<_>, _>>()?;

    // The matrix: every stage's bytes before it is allocated.
    let m = a.order.nodes();
    let films: usize = heats.iter().zip(&tris).filter(|(h, _)| h.1.film().is_some()).map(|(_, t)| t.len()).sum();
    let crossed: usize = joints.iter().filter(|j| j.h.is_some()).map(|j| j.tris.len()).sum();
    let count = a.elements().saturating_mul(m * (m + 1) / 2).saturating_add(films.saturating_mul(a.face_nodes * (a.face_nodes + 1) / 2)).saturating_add(crossed.saturating_mul(78));
    let base = a.bytes().saturating_add(nn.saturating_mul(core::mem::size_of::<Option<(f64, usize)>>() + 4 * core::mem::size_of::<f64>()));
    let building = base.saturating_add(count.saturating_mul(core::mem::size_of::<(usize, usize, f64)>())).saturating_add(SymCsr::assembly_bytes(nn, count));
    let too_large = |bytes: usize| FeaError::TooLarge { elements: a.elements(), dofs: nn, bytes, budget: s.budget };
    if building > s.budget {
        return Err(too_large(building));
    }
    let mut t = Vec::with_capacity(count);
    for e in 0..a.elements() {
        if e % 256 == 0 && !tell(0.0) {
            return Err(stop());
        }
        element(a, e, mats[s.body_of(e)].0, s.tol, &mut t)?;
    }
    let mut f = vec![0.0f64; nn];
    for ((_, h), on) in heats.iter().zip(&tris) {
        match h {
            Heat::Held { .. } => {}
            Heat::Power { watts, .. } => {
                let mut area = 0.0;
                for &q in on {
                    face_quadrature(&a.face_coords(&a.faces[q].1), &mut |_, _, w, _| area += w)?;
                }
                for &q in on {
                    let nodes = &a.faces[q].1;
                    face_quadrature(&a.face_coords(nodes), &mut |_, _, w, n| (0..a.face_nodes).for_each(|i| f[nodes[i]] += WATT * watts / area * w * n[i]))?;
                }
            }
            Heat::Film { h, air, .. } | Heat::Rest { h, air, .. } => {
                for &q in on {
                    let nodes = &a.faces[q].1;
                    let mut fe = [[0.0f64; 6]; 6];
                    face_quadrature(&a.face_coords(nodes), &mut |_, _, w, n| {
                        for i in 0..a.face_nodes {
                            f[nodes[i]] += h * PER_M2 * air * w * n[i];
                            (i..a.face_nodes).for_each(|j| fe[i][j] += h * PER_M2 * w * n[i] * n[j]);
                        }
                    })?;
                    for i in 0..a.face_nodes {
                        t.extend((i..a.face_nodes).map(|j| (nodes[i].min(nodes[j]), nodes[i].max(nodes[j]), fe[i][j])));
                    }
                }
            }
        }
    }
    for (j, h) in joints.iter().filter_map(|j| Some((j, j.h?))) {
        for (t_at, [p, q]) in j.tris.iter().enumerate() {
            let mut fe = [[0.0f64; 6]; 6];
            face_quadrature(&p.map(|n| a.nodes[n]), &mut |_, _, w, n| {
                let h = j.h_at(h, t_at, n);
                (0..6).for_each(|i| (0..6).for_each(|j| fe[i][j] += h * PER_M2 * w * n[i] * n[j]))
            })?;
            for i in 0..6 {
                for j in 0..6 {
                    t.push((p[i].min(q[j]), p[i].max(q[j]), -fe[i][j]));
                }
                for j in i..6 {
                    t.extend([p, q].map(|s| (s[i].min(s[j]), s[i].max(s[j]), fe[i][j])));
                }
            }
        }
    }
    let k = SymCsr::from_triplets(nn, &t, usize::MAX)?;
    drop(t);

    let start: Vec<f64> = held.iter().map(|h| h.map_or(0.0, |h| h.0)).collect();
    let mut place = vec![usize::MAX; nn];
    let mut free = Vec::new();
    for i in 0..nn {
        if held[i].is_none() && k.row(i).1[0] > 0.0 {
            place[i] = free.len();
            free.push(i);
        }
    }
    let kff = of_free(&k, &free, &place)?;
    // K, K_ff grown by doubling, and four vectors.
    let kept = base.saturating_add(SymCsr::csr_bytes(nn, k.nnz())).saturating_add(SymCsr::csr_bytes(free.len(), 2 * kff.nnz()));
    if kept > s.budget {
        return Err(too_large(kept));
    }
    let recalled = mats.iter().any(|m| m.1);
    Ok(Sys { heats, tris, faces, joints: joints.to_vec(), held, mats, recalled, k, f, free, place, kff, start, building, kept })
    }

    fn of_free(&self, m: &SymCsr) -> Result<SymCsr, FeaError> {
        of_free(m, &self.free, &self.place)
    }

    /// What goes through each item, in W: a held face's by what its nodes must be given (`drawn`), a film's by the rule its matrix took.
    fn gives(&self, a: &Active, at: &[f64], drawn: &[f64]) -> Result<Vec<f64>, FeaError> {
        let mut into = vec![0.0f64; self.heats.len()];
        for (h, d) in self.held.iter().zip(drawn) {
            if let Some((_, item)) = h {
                into[*item] += d / WATT;
            }
        }
        for (i, ((_, h), on)) in self.heats.iter().zip(&self.tris).enumerate() {
            match h {
                Heat::Held { .. } => {}
                Heat::Power { watts, .. } => into[i] = *watts,
                Heat::Film { h, air, .. } | Heat::Rest { h, air, .. } => {
                    for &q in on {
                        let nodes = &a.faces[q].1;
                        face_quadrature(&a.face_coords(nodes), &mut |_, _, w, n| {
                            into[i] += h * PER_M2 / WATT * w * (air - (0..a.face_nodes).map(|j| n[j] * at[nodes[j]]).sum::<f64>());
                        })?;
                    }
                }
            }
        }
        Ok(into)
    }

    /// The temperatures `at` as an answer, but for how they were found.
    fn told(&self, a: &Active, at: Vec<f64>, into: Vec<f64>, recalled: bool) -> Result<Temperatures, FeaError> {
        let mut crossings = Vec::with_capacity(self.joints.len());
        for j in &self.joints {
            let (mut area, mut warmer) = (0.0, 0.0);
            let (mut through, mut let_by, mut open) = (0.0, 0.0, 0.0);
            for (t, [p, q]) in j.tris.iter().enumerate() {
                face_quadrature(&p.map(|n| a.nodes[n]), &mut |_, _, w, n| {
                    let by = (0..6).map(|i| n[i] * (at[p[i]] - at[q[i]])).sum::<f64>();
                    area += w;
                    warmer += w * by;
                    if let (Some(_), Some(h)) = (&j.press, j.h) {
                        let h = j.h_at(h, t, n);
                        through += h * w * by;
                        let_by += h * w;
                        open += if h > 0.0 { 0.0 } else { w };
                    }
                })?;
            }
            let follows = j.press.as_ref().map(|(p0, _)| [*p0, let_by / area, open / area]);
            let watts = if follows.is_some() { through * PER_M2 / WATT } else { j.h.unwrap_or(0.0) * PER_M2 / WATT * warmer };
            crossings.push(Crossing { bodies: j.bodies, h: j.h, follows, watts, drop: if area > 0.0 { warmer / area } else { 0.0 } });
        }
        let nn = at.len();
        let of = |i: usize| Peak { node: i, point: a.nodes[i], value: at[i] };
        let used = |i: &usize| self.held[*i].is_some() || self.place[*i] != usize::MAX;
        let hottest = (0..nn).filter(used).max_by(|&i, &j| at[i].total_cmp(&at[j]).then(j.cmp(&i))).map(of);
        let coldest = (0..nn).filter(used).min_by(|&i, &j| at[i].total_cmp(&at[j])).map(of);
        let mut straight = 0.0f64;
        for c in a.cells.chunks(a.order.nodes()).filter(|c| c.len() == 10) {
            for (k, &(i, j)) in crate::shape::T10_EDGES.iter().enumerate() {
                straight = straight.max(libm::fabs(at[c[4 + k]] - 0.5 * (at[c[i]] + at[c[j]])));
            }
        }
        let none = Peak { node: 0, point: Vec3::ZERO, value: 0.0 };
        Ok(Temperatures {
            hottest: hottest.unwrap_or(none),
            coldest: coldest.unwrap_or(none),
            at,
            bodies: Vec::new(),
            heats: self.heats.clone(),
            into,
            faces: self.faces.clone(),
            joints: crossings,
            turns: None,
            glued: false,
            when: None,
            apart: 0.0,
            allowed: 0.0,
            straight,
            recalled,
            road: Road::Envelope,
            iterations: 0,
            residual: 0.0,
            bytes: self.building.max(self.kept),
        })
    }
}

/// The rows and columns of `free` alone.
fn of_free(k: &SymCsr, free: &[usize], place: &[usize]) -> Result<SymCsr, FeaError> {
    let (mut start, mut col, mut val) = (vec![0usize], Vec::new(), Vec::new());
    for &i in free {
        let (c, v) = k.row(i);
        for (&c, &v) in c.iter().zip(v).filter(|x| place[*x.0] != usize::MAX) {
            col.push(place[c]);
            val.push(v);
        }
        start.push(col.len());
    }
    Ok(SymCsr::from_parts(free.len(), start, col, val)?)
}

/// Where the heat settles: K_ff T_f = f_f − K_fc T_c. A node in no element holds nothing and is left at zero.
fn steady(s: &Study, a: &Active, sys: &Sys, tell: &mut dyn FnMut(f64) -> bool) -> Result<Temperatures, FeaError> {
    let Sys { k, f, free, kff, held, heats, kept, .. } = sys;
    let (nn, kept) = (a.nodes.len(), *kept);
    let mut at = sys.start.clone();
    let mut flow = vec![0.0f64; nn];
    k.mul(&at, &mut flow)?;
    let rhs: Vec<f64> = free.iter().map(|&i| f[i] - flow[i]).collect();
    let lift: f64 = free.iter().map(|&i| libm::fabs(flow[i])).sum();
    let (mut road, mut bytes, mut floor_abs, mut at_floor) = (Road::Envelope, sys.building.max(kept), 0.0, true);
    let (mut iterations, mut residual) = (0, 0.0);
    if !free.is_empty() {
        let (sol, took) = answer(s, kff, &rhs, s.budget - kept, tell).map_err(|e| match e {
            SolveRefusal::Stopped { .. } => FeaError::Stopped { stage: Stage::Heating },
            SolveRefusal::TooLarge { bytes, .. } => FeaError::TooLarge { elements: a.elements(), dofs: nn, bytes: kept.saturating_add(bytes), budget: s.budget },
            e => FeaError::Solve(e),
        })?;
        let most = |v: &[f64]| v.iter().fold(0.0f64, |m, x| m.max(libm::fabs(*x)));
        floor_abs = floor_bound(norm_inf(kff, &mut vec![0.0; free.len()]), most(&sol.x), most(&rhs));
        (road, bytes, at_floor) = (took, bytes.max(kept.saturating_add(sol.bytes)), took == Road::Envelope || sol.floor.is_some());
        (iterations, residual) = (sol.iterations, sol.residual);
        free.iter().zip(&sol.x).for_each(|(&i, &x)| at[i] = x);
    }
    k.mul(&at, &mut flow)?;
    let drawn: Vec<f64> = flow.iter().zip(f).map(|(y, f)| y - f).collect();
    let mut scale = lift + f.iter().map(|x| libm::fabs(*x)).sum::<f64>();
    held.iter().zip(&drawn).filter(|x| x.0.is_some()).for_each(|(_, d)| scale += libm::fabs(*d));
    let into = sys.gives(a, &at, &drawn)?;
    debug_assert_eq!(into.len(), heats.len());
    let apart = libm::fabs(into.iter().sum::<f64>());
    // The rule crate::result `mechanics` holds a balance to: the study's tolerance of all that moves, or the arithmetic's floor.
    let floor = if at_floor { free.len() as f64 * floor_abs } else { 0.0 };
    let allowed = (s.balance_rel * scale).max(floor) / WATT;
    if !(apart <= allowed) {
        let part = |sign: f64| into.iter().map(|w| (sign * w).max(0.0)).sum::<f64>();
        return Err(FeaError::HeatUnbalanced { into: part(1.0), out: part(-1.0), apart, allowed });
    }
    Ok(Temperatures { apart, allowed, road, iterations, residual, bytes, ..sys.told(a, at, into, sys.recalled)? })
}

/// The free temperatures, by the study's road.
fn answer(s: &Study, k: &SymCsr, b: &[f64], left: usize, tell: &mut dyn FnMut(f64) -> bool) -> Result<(Solution, Road), SolveRefusal> {
    if s.road != Road::Pcg {
        match EnvelopeFactor::plan(k, left) {
            Ok(plan) if s.road == Road::Envelope || plan.flops <= ENVELOPE_FLOPS && plan.bytes.saturating_add(3 * b.len() * core::mem::size_of::<f64>()) <= left => {
                let fac = EnvelopeFactor::factor_watched(k, plan, left, tell)?;
                let mut x = fac.solve(k, b, left.saturating_sub(fac.bytes()))?;
                x.bytes = x.bytes.saturating_add(fac.bytes());
                return Ok((x, Road::Envelope));
            }
            Ok(_) => {}
            Err(SolveRefusal::TooLarge { .. }) if s.road == Road::Auto => {}
            Err(e) => return Err(e),
        }
    }
    // One unknown a node makes this cheap beside the stress, so the stop is the one a missed balance would be re-solved at.
    let p = Pcg { precond: Precond::Ic0, rel_tol: s.pcg_rel_tol / BALANCE_MARGIN, max_iter: s.pcg_max_iter };
    Ok((solve_pcg_watched(k, b, &p, &IC0_SHIFTS, left, tell)?, Road::Pcg))
}

/// HEAT-JOINT (SR1798): why the body `name` has no temperature.
pub fn loose_words(name: &str) -> String {
    format!("nothing says how hot {name} is: it only touches the others, and no heat crosses there: no conductance says how much, or its faces are apart; keep one of its faces at a temperature (held=), let one lose heat to air (film= air=), or give the contact a conductance (conductance=)")
}
