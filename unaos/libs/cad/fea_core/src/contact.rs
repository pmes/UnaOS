// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: CONTACT (FEA-CONTACT, LEDGER SR1634): bodies of a bonded study that touch
//! without being glued: a press fit that grips, a face that slides and may open.
//!
//! * THE PAIRS. Touching bodies are meshed as one (volmesh_core `bonded`), so both sides of the face have the same nodes.
//!   A contact gives each body its own copy ([`split`]) and pairs them. n is the first body's outward normal, from its exact
//!   surface; j is the interference along n (negative: a clearance).
//!   - closed, grips: u_b = u_a + j n; closed, slides (no friction): n·u_b = n·u_a + j; open: free.
//! * THE GAP IS LINEAR ALONG AN ELEMENT EDGE: a mid node's gap is the mean of its two corners'. A T10 face's corner loads are
//!   ZERO under a uniform pressure, so a test node by node has no sign to read. With the linear gap a corner's force is the
//!   pressure over that corner's hat, positive where the faces are pressed, and the faces cannot cross between nodes.
//! * NO PENALTY. The ties are eliminated: u = T x + g, and Tᵀ K T x = Tᵀ (f − K g) is solved by crate::solve's own roads. It has
//!   the size of K, is symmetric and positive definite (the rows T empties get a diagonal of their own), and nothing is
//!   chosen: a penalty would be one more number, and would spread K's diagonal as solve.rs refuses to do for a moved face.
//! * THE PASSES ([`MOST_PASSES`]). Solve; open every corner that pulls, close every one that would cross; again, until none
//!   changes. The settled state is then CHECKED on the answer ([`ContactResult::pull`], [`ContactResult::cross`]).
//!   A pass that would leave a body loose keeps closed the corners that pull least.
//! * SMALL SLIDING: a node stays with its partner. Friction is solved for where a contact gives a coefficient ([`friction`]); what a
//!   gripping face needs of it is read (crate::grip).

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use geom_core::linalg::{SymCsr, jacobi_sym};
use volmesh_core::{Id, SurfaceKind};

use crate::FeaError;
use crate::bonded::BondedStudy;
use crate::load::face_traction_field;
use crate::solve::{self, Solved};
use crate::study::{Active, Progress, Road, Study};
use crate::support::{self, FreeMode, Frames, NodeFrame};

#[path = "kept.rs"]
mod kept; // CONTACT-PASS-COST (SR1635)
use kept::Kept;
#[path = "friction.rs"]
mod friction; // FEA-COULOMB (SR1795)
pub use friction::Rub;
use friction::{Slip, Slips};
pub use kept::Reuse;
#[path = "there.rs"]
mod there; // FEA-PRESSURE-THERE (SR1908)
pub use there::LIFTS;
#[path = "joint.rs"]
mod joint; // FEA-BOLT (SR1840)
pub use joint::{Bolt, BoltResult, CREEPS, Creep, EXPECTED_SWEEPS, History, MOST_CORNERS, MOST_ROUNDS, MOST_SWEEPS, MOST_PARTS, PARTS, PARTS_TELL, REPEATS, STANDS, StepContact};
pub(crate) use joint::{Put, Stand, Walk, shank, shorter, walk};

/// The most passes before `ContactNotSettled`. MEASURED: a pin in a hole 3 to 4, a Hertz line of 12 cells a half width 12.
pub const MOST_PASSES: usize = 40;
/// A closed corner pulls when its force is under minus this share of the largest force on any corner.
pub const PULL_REL: f64 = 1e-6;
/// An open corner crosses when its gap is under minus this share of the largest displacement or interference there.
pub const CROSS_REL: f64 = 1e-6;
/// How far a pressed node may slide past its partner, as a share of the face's narrowest width, before the answer is refused:
/// the pairs are made once, where the bodies are drawn. A rule of thumb, not measured.
pub const MOST_SLIDE: f64 = 0.10;

/// Two bodies of a bonded study that touch without being glued: every face they share.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    /// The bodies, in the study's order numbers.
    pub bodies: [usize; 2],
    /// The faces slide without friction; false: they grip while pressed.
    pub slides: bool,
    /// FEA-COULOMB (SR1795): faces that do not slide freely hold along the face by at most this much of what presses them; None: they grip
    /// whatever it takes.
    pub mu: Option<f64>,
    /// The interference on the RADIUS of the round faces they share (mm); negative: a clearance.
    pub over: f64,
    /// A further opening of the faces at each place (mm), zero where None: a crowned face's fall-away.
    pub crown: Option<fn(Vec3) -> f64>,
    /// HEAT-JOINT (SR1798): the heat it lets across, W/(m² K); None: none is taken to cross. Read by a study's temperatures alone.
    pub conductance: Option<f64>,
}

/// A corner of a round-rimmed face with less than this share of the face's mean corner area shows no pressure: it has next to none to press.
const THIN: f64 = 0.05;

/// One corner of a contact face in the answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub at: Vec3,
    /// The node on each body's own mesh.
    pub nodes: [u32; 2],
    /// The mean pressure (MPa) of what presses round it, zero where open; None where supports hold both sides (they carry what is there), or where the
    /// corner has no area to speak of ([`ContactResult::thin`]).
    pub pressure: Option<f64>,
    /// FEA-PRESSURE-THERE (SR1908): the pressure AT the corner, worked back from those means ([`there`]), under nought where the faces begin to
    /// lift; the mean where it is not known ([`ContactResult::there`]).
    pub there: Option<f64>,
    /// How far the faces have opened (mm).
    pub gap: f64,
    pub closed: bool,
    /// Its share of the face (mm²).
    pub area: f64,
    /// FEA-GRIP (SR1735): what a face that grips holds the second body with there, along the face (N; zero where open); None where the faces
    /// slide or supports hold both sides (they carry their own part of it).
    pub side: Option<Vec3>,
    /// The face's normal there, out of the first body: a corner on an edge is here once a face.
    pub normal: Vec3,
}

/// What a contact carries.
#[derive(Clone, Debug, PartialEq)]
pub struct ContactResult {
    pub bodies: [usize; 2],
    pub slides: bool,
    pub over: f64,
    pub corners: Vec<Corner>,
    /// The pressure summed over the face (N).
    pub force: f64,
    /// The face's area, and how much of it is pressed (mm²).
    pub area: f64,
    pub pressed: f64,
    /// FEA-RIM-AREA (SR1852): the corners on a round rim too thin to show a pressure: in neither figure, what they carry in `force` all the same.
    pub thin: usize,
    /// FEA-PRESSURE-THERE (SR1908): the corners' own pressures are known; false: they stand for their means (faces that meet at an edge, or no
    /// answer in the rounds allowed).
    pub there: bool,
    /// Every corner is pressed, and here the pressure has gone under nought ([`LIFTS`]): the face has begun to lift between its corners.
    pub lifting: Option<(Vec3, f64)>,
    /// The solves it took, all contacts together.
    pub passes: usize,
    /// CONTACT-PASS-COST (SR1635): of them, those answered from the first one's factor; and how far (mm, any part of any node) the last
    /// of those stood from the whole solve of its state, which is the answer.
    pub reused: usize,
    pub apart: f64,
    /// THE SETTLED STATE, CHECKED: the strongest pull on a closed corner over the largest force on any (0: none pulls),
    /// and the deepest crossing at an open one (mm; 0: none crosses).
    pub pull: f64,
    pub cross: f64,
    /// FEA-GRIP (SR1735): the friction coefficient under which the whole of a gripping face would slide (crate::grip); None where the
    /// faces slide anyway, or cannot slide as one.
    pub need: Option<f64>,
    /// FEA-COULOMB (SR1795): what friction does, where the contact gives a coefficient.
    pub rub: Option<Rub>,
}

impl ContactResult {
    /// FEA-GRIP (SR1735): the highest coefficient any one pressed corner of a gripping face needs not to slip, and where, of the corners
    /// `read` takes (by their nodes: a stress at the rim does not settle). Infinite where a corner is held along the face
    /// with nothing pressing it.
    pub fn worst_need(&self, read: &dyn Fn([u32; 2]) -> bool) -> Option<(f64, Vec3)> {
        let need = |c: &Corner| {
            let (t, n) = (c.side?.mag(), c.pressure? * c.area);
            Some((if t == 0.0 { 0.0 } else { t / n.max(0.0) }, c.at))
        };
        self.corners.iter().filter(|c| c.closed && read(c.nodes)).filter_map(need).max_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// The mean pressure over what is pressed (MPa).
    pub fn mean(&self) -> f64 {
        if self.pressed > 0.0 { self.force / self.pressed } else { 0.0 }
    }
    /// The corners that carry a pressure, lowest first.
    fn sorted(&self) -> Vec<&Corner> {
        let mut v: Vec<&Corner> = self.corners.iter().filter(|c| c.closed && c.there.is_some()).collect();
        v.sort_by(|a, b| a.there.unwrap_or(0.0).total_cmp(&b.there.unwrap_or(0.0)));
        v
    }
    /// The highest pressure at a corner, and where; None when nothing is pressed.
    pub fn highest(&self) -> Option<(f64, Vec3)> {
        self.sorted().last().and_then(|c| Some((c.there?, c.at)))
    }
    /// The lowest, nought where it has gone under.
    pub fn lowest(&self) -> Option<(f64, Vec3)> {
        self.sorted().first().and_then(|c| Some((c.there?.max(0.0), c.at)))
    }
    /// How far the highest pressure stands from the mean round it, a share of it: what it changes by across one element there.
    pub fn steep(&self) -> Option<f64> {
        let c = *self.sorted().last()?;
        Some(libm::fabs(1.0 - c.pressure? / c.there?))
    }
}

type M3 = [[f64; 3]; 3];
const NIL: M3 = [[0.0; 3]; 3];

fn arr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}
fn outer(a: Vec3, b: Vec3) -> M3 {
    arr(a).map(|p| arr(b).map(|q| p * q))
}
fn eye() -> M3 {
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
}
fn plus(a: &M3, b: &M3, s: f64) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| a[i][j] + s * b[i][j]))
}
fn times(a: &M3, b: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}
fn turned(a: &M3) -> M3 {
    core::array::from_fn(|i| core::array::from_fn(|j| a[j][i]))
}
fn on(a: &M3, v: Vec3) -> Vec3 {
    let v = arr(v);
    let r: [f64; 3] = core::array::from_fn(|i| a[i][0] * v[0] + a[i][1] * v[1] + a[i][2] * v[2]);
    Vec3::new(r[0], r[1], r[2])
}
fn at(u: &[f64], i: usize) -> Vec3 {
    Vec3::new(u[3 * i], u[3 * i + 1], u[3 * i + 2])
}
fn put(u: &mut [f64], i: usize, v: Vec3) {
    u[3 * i] += v.x;
    u[3 * i + 1] += v.y;
    u[3 * i + 2] += v.z;
}

/// One node pair of one contact face.
#[derive(Clone, Copy, Debug)]
struct Pair {
    contact: usize,
    /// The whole's nodes, on the contact's first and second body.
    a: usize,
    b: usize,
    /// The first body's outward normal, and the jump along it.
    n: Vec3,
    j: f64,
    /// A mid node: its edge's two corners (their pairs).
    ends: Option<[usize; 2]>,
    /// The second body's node follows the first's; false: the first follows. Q the directions tied; None: supports hold both.
    second: bool,
    q: Option<M3>,
    /// The corner's hat, integrated over the face.
    area: f64,
    /// FEA-COULOMB-EDGE: with friction, the normal of the second face where two meet square at this node, and the corner's hat on it.
    edge: Option<(Vec3, f64)>,
    /// FEA-RIM-TIE (SR1848, SR1850): a mid node on a flat face's curved rim lies off the middle of its two corners, and a turn about the
    /// normal takes it elsewhere than their mean: how much it reads of each of them and of its triangle's third corner, by where it is.
    rim: Option<[(usize, f64); 3]>,
    /// FEA-RIM-AREA (SR1852): what its triangles leave a corner of its face, of the second one too, is too little to read a pressure on ([`THIN`]).
    thin: [bool; 2],
}

impl Pair {
    fn slave(&self) -> usize {
        if self.second { self.b } else { self.a }
    }
    fn master(&self) -> usize {
        if self.second { self.a } else { self.b }
    }
    fn sign(&self) -> f64 {
        if self.second { 1.0 } else { -1.0 }
    }
    /// The corners a mid node reads, and how much of each.
    fn reads(&self) -> impl Iterator<Item = (usize, f64)> + use<> {
        let two = self.ends.filter(|_| self.rim.is_none()).into_iter().flatten().map(|e| (e, 0.5));
        two.chain(self.rim.into_iter().flatten())
    }
    /// What this corner does, carried to a mid node beside it whose normal is `n`: round the face that node is on.
    fn round(&self, n: Vec3) -> M3 {
        let own = self.edge.map(|e| e.0).filter(|m| m.dot(n) > self.n.dot(n)).unwrap_or(self.n);
        plus(&carried(own, n), &outer(n, own), 1.0)
    }
}

/// One triangle of a contact's face: its nodes' pairs, and the face's normal at its corners.
#[derive(Debug)]
struct Tri {
    at: [usize; 6],
    normal: [Vec3; 3],
}

/// The contacts of a study as its whole reads them.
#[derive(Debug)]
pub(crate) struct Contacts {
    list: Vec<Contact>,
    pairs: Vec<Pair>,
    tris: Vec<Tri>,
    /// Each node's glued group of bodies, and the first body of each group.
    group: Vec<u32>,
    first: Vec<usize>,
    start_open: bool,
    start_stuck: bool,
    most_passes: usize,
    reuse: Reuse,
    /// FEA-EDGE-BOLT (SR1903): of each contact, whether one of its two bodies is a tightened bolt.
    bolted: Vec<bool>,
    /// Each contact's narrowest shared face (mm).
    width: Vec<f64>,
    /// FEA-GRIP (SR1735): how each contact's bodies may move against each other under their own supports (crate::grip).
    open: Vec<Vec<crate::grip::Motion>>,
    pub bytes: usize,
}

/// The whole's numbering with each contact face's nodes twice: each body's node list, renumbered. Two bodies keep a node in
/// common on a face they are GLUED on, and everywhere no contact is.
pub(crate) fn split(s: &BondedStudy) -> Result<Vec<Vec<u32>>, FeaError> {
    let mut off = vec![0usize];
    for (i, b) in s.bodies.iter().enumerate() {
        if b.nodes.len() != b.mesh.nodes.len() {
            return Err(FeaError::BondNodes { body: i, what: "its node list is not as long as its mesh" });
        }
        off.push(off[i] + b.nodes.len());
    }
    let paired = |i: usize, j: usize| s.contacts.iter().any(|c| c.bodies == [i, j] || c.bodies == [j, i]);
    // Each whole node: its copies, and the bodies glued to each other there.
    let mut copies: BTreeMap<u32, Vec<(usize, usize)>> = BTreeMap::new();
    for (i, b) in s.bodies.iter().enumerate() {
        for (k, &g) in b.nodes.iter().enumerate() {
            copies.entry(g).or_default().push((i, off[i] + k));
        }
    }
    let (mut parted, mut held): (BTreeSet<u32>, BTreeSet<(u32, usize, usize)>) = Default::default();
    for (i, b) in s.bodies.iter().enumerate() {
        for t in &b.mesh.boundary {
            let Some(&(_, j)) = b.glued.iter().find(|g| g.0 == t.face) else { continue };
            for &n in &t.nodes {
                let g = b.nodes[n as usize];
                if paired(i, j) {
                    parted.insert(g);
                } else {
                    held.insert((g, i.min(j), i.max(j)));
                }
            }
        }
    }
    let mut parent: Vec<usize> = (0..off[s.bodies.len()]).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for (g, list) in &copies {
        let cut = parted.contains(g);
        for (x, &(i, p)) in list.iter().enumerate() {
            for &(j, q) in &list[x + 1..] {
                if !cut || held.contains(&(*g, i.min(j), i.max(j))) {
                    let (p, q) = (root(&mut parent, p), root(&mut parent, q));
                    parent[p.max(q)] = p.min(q);
                }
            }
        }
    }
    let mut new: BTreeMap<usize, u32> = BTreeMap::new();
    Ok(s.bodies
        .iter()
        .enumerate()
        .map(|(i, b)| {
            (0..b.nodes.len())
                .map(|k| {
                    let r = root(&mut parent, off[i] + k);
                    let next = new.len() as u32;
                    *new.entry(r).or_insert(next)
                })
                .collect()
        })
        .collect())
}

/// The part of `v` in the directions `f` holds.
fn within(f: &NodeFrame, v: Vec3) -> Vec3 {
    f.d[..f.n].iter().fold(Vec3::ZERO, |s, d| s + *d * v.dot(*d))
}

/// Each mid node on the curved rim of a flat face ([`Pair::rim`]), (FEA-RIM-TIE, SR1848; without friction SR1850: a face that is off pulls on nothing).
fn rims(s: &BondedStudy, pairs: &mut [Pair]) -> Result<(), FeaError> {
    for (ci, c) in s.contacts.iter().enumerate() {
        let a = &s.bodies[c.bodies[0]];
        let normals: Vec<Vec3> = pairs.iter().map(|p| p.n).collect();
        // Without friction a node on an edge has a pair a face.
        let mut at: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        pairs.iter().enumerate().filter(|x| x.1.contact == ci).for_each(|(i, p)| at.entry(p.a).or_default().push(i));
        for t in a.mesh.boundary.iter().filter(|t| a.glued.contains(&(t.face, c.bodies[1]))) {
            if !a.mesh.body.faces.iter().any(|f| f.id == t.face && f.surface.kind() == SurfaceKind::Plane) {
                continue;
            }
            let x = t.nodes.map(|k| a.mesh.nodes[k as usize]);
            let n = (x[1] - x[0]).cross(x[2] - x[0]);
            let along = |i: usize| normals[i].cross(n).mag() <= 1e-6 * n.mag();
            let pair = |k: usize| at.get(&(a.nodes[t.nodes[k] as usize] as usize)).and_then(|l| l.iter().copied().find(|&i| along(i)).or(l.first().copied().filter(|_| !c.slides)));
            for k in 3..6 {
                let Some(i) = pair(k) else { continue };
                // One on the edge itself is read round the other face, which is right for both.
                let flat = along(i);
                let share = |p: usize, q: usize| (x[p] - x[k]).cross(x[q] - x[k]).dot(n) / n.dot(n);
                let by = [share(1, 2), share(2, 0), share(0, 1)];
                if flat && (x[k] - (x[k - 3] + x[(k - 2) % 3]) * 0.5).mag() > s.tol.lin {
                    let [Some(p), Some(q), Some(r)] = [pair(0), pair(1), pair(2)] else { continue };
                    pairs[i].rim = Some([(p, by[0]), (q, by[1]), (r, by[2])]);
                }
            }
        }
    }
    Ok(())
}

impl Contacts {
    /// The pairs of `s`'s contacts, its bodies' node lists as [`split`] made them.
    pub fn new(s: &BondedStudy) -> Result<Contacts, FeaError> {
        let refuse = |bodies: [usize; 2], what: &'static str| FeaError::Contact { bodies, what };
        let mut pairs: Vec<Pair> = Vec::new();
        let mut width: Vec<f64> = Vec::new();
        // Each triangle of the faces: its nodes' pairs, what each node carries of an even pressure of one, the normal at its corners.
        let mut hats: Vec<([usize; 6], [f64; 6], [Vec3; 3])> = Vec::new();
        for (ci, c) in s.contacts.iter().enumerate() {
            let [i, j] = c.bodies;
            if i == j || i >= s.bodies.len() || j >= s.bodies.len() {
                return Err(refuse(c.bodies, "a contact is between two different bodies of the study"));
            }
            if s.contacts[..ci].iter().any(|o| o.bodies == [i, j] || o.bodies == [j, i]) {
                return Err(refuse(c.bodies, "the two bodies already have a contact"));
            }
            if !c.over.is_finite() {
                return Err(FeaError::NonFinite { what: "contact", index: ci });
            }
            let (a, b) = (&s.bodies[i], &s.bodies[j]);
            let mut faces: Vec<(Id, bool)> = Vec::new();
            for &(f, to) in a.glued {
                if to == j && !faces.iter().any(|x| x.0 == f) {
                    let round = a.mesh.body.faces.iter().any(|x| x.id == f && x.surface.kind() == SurfaceKind::Cylinder);
                    faces.push((f, round));
                }
            }
            if faces.is_empty() {
                return Err(refuse(c.bodies, "the two bodies share no face"));
            }
            if c.over != 0.0 && !faces.iter().any(|f| f.1) {
                return Err(refuse(c.bodies, "an interference or a clearance is measured on the diameter of a round face, and the two bodies share none"));
            }
            if let Some(mu) = c.mu {
                if !(mu > 0.0 && mu.is_finite()) || c.slides {
                    return Err(refuse(c.bodies, "a friction coefficient is over nought, and is for faces that do not slide freely"));
                }
            }
            width.push(faces.iter().map(|f| crate::coarse::width(a.mesh, f.0, s.tol.lin)).fold(f64::INFINITY, f64::min));
            // Both bodies' node at each place they share.
            let place = |k: &Vec3| arr(*k).map(|v| (v + 0.0).to_bits());
            let there: BTreeMap<[u64; 3], u32> = b.mesh.nodes.iter().enumerate().map(|(k, x)| (place(x), k as u32)).collect();
            // The round faces first: a gripping rim takes their jump.
            faces.sort_by_key(|f| !f.1);
            let mut of: BTreeMap<u32, usize> = BTreeMap::new();
            for &(f, round) in &faces {
                let face = a.mesh.body.faces.iter().find(|x| x.id == f).ok_or(refuse(c.bodies, "a shared face is no face of its body"))?;
                let normal = |x: Vec3| {
                    let (u, v) = face.surface.uv_raw(x);
                    face.surface.normal(u, v).map(|n| if face.reversed { -n } else { n }).map_err(|_| refuse(c.bodies, "a shared face has a point with no normal"))
                };
                if !c.slides {
                    // One pair per node whatever the faces it is on: gripped, it is held whole.
                } else {
                    of.clear();
                }
                let tris: Vec<&volmesh_core::BoundaryTri> = a.mesh.boundary.iter().filter(|t| t.face == f).collect();
                for mids in [false, true] {
                    for t in &tris {
                        for k in if mids { 3..6 } else { 0..3 } {
                            let ka = t.nodes[k];
                            let x = a.mesh.nodes[ka as usize];
                            if let Some(&i) = of.get(&ka) {
                                let m = normal(x)?;
                                let same = |n: Vec3| (m.dot(n) - 1.0).abs() <= 1e-6;
                                if c.mu.is_some() && !same(pairs[i].n) && !pairs[i].edge.is_some_and(|e| same(e.0)) {
                                    if pairs[i].edge.is_none() && m.dot(pairs[i].n).abs() <= 1e-6 {
                                        pairs[i].edge = Some((m, 0.0));
                                        continue;
                                    }
                                    if pairs[i].edge.is_some() {
                                        return Err(refuse(c.bodies, "three of the faces they share meet at one point, a block in the corner of a box for one, and friction is worked out on two that meet at most; split the part there and give friction to one or two of them, or give no coefficient and let them grip"));
                                    }
                                    return Err(refuse(c.bodies, "two of the faces they share meet at an edge that is not square, and friction is worked out on one face, on faces that run on smoothly and on two that meet square, a shaft and its shoulder for one; split the part there and give friction to one of the two, or give no coefficient and let them grip"));
                                }
                                continue;
                            }
                            let kb = *there.get(&place(&x)).ok_or(refuse(c.bodies, "a node of the shared face is missing on the second body"))?;
                            let n = normal(x)?;
                            // The surface points out of the FIRST body, so a hole's wall gives the shaft's own sense: over > 0 pushes
                            // the second body along n whichever is inside.
                            let j = if round { c.over } else { 0.0 } - c.crown.map_or(0.0, |w| w(x));
                            let ends = mids.then(|| [of[&t.nodes[k - 3]], of[&t.nodes[(k - 2) % 3]]]);
                            let (ga, gb) = (a.nodes[ka as usize] as usize, b.nodes[kb as usize] as usize);
                            of.insert(ka, pairs.len());
                            pairs.push(Pair { contact: ci, a: ga, b: gb, n, j, ends, second: true, q: None, area: 0.0, edge: None, rim: None, thin: [false; 2] });
                        }
                    }
                }
                for t in &tris {
                    let x: Vec<Vec3> = t.nodes.iter().map(|&k| a.mesh.nodes[k as usize]).collect();
                    let w = face_traction_field(&x, &|_, _| Vec3::X)?;
                    hats.push((t.nodes.map(|k| of[&k]), core::array::from_fn(|k| w[3 * k]), [normal(x[0])?, normal(x[1])?, normal(x[2])?]));
                }
            }
        }
        rims(s, &mut pairs)?;
        // A corner's area is shared out as the force is: what a mid node carries goes to the corners it reads, as much to each.
        let rimless: Vec<bool> = pairs.iter().map(|p| p.rim.is_none()).collect();
        let reads: Vec<Vec<(usize, f64)>> = pairs.iter().map(|p| p.reads().collect()).collect();
        let tris: Vec<Tri> = hats.iter().map(|(at, _, normal)| Tri { at: *at, normal: *normal }).collect();
        for (i, w, normal) in hats {
            let mut give = |to: usize, hat: f64, along: Vec3| {
                let p = &mut pairs[to];
                match &mut p.edge {
                    Some((m, area)) if along.dot(*m) > 0.5 => *area += hat,
                    _ => p.area += hat,
                }
            };
            if i[3..].iter().all(|&m| rimless[m]) {
                (0..3).for_each(|k| give(i[k], w[k] + 0.5 * (w[3 + k] + w[3 + (k + 2) % 3]), normal[k]));
                continue;
            }
            (0..3).for_each(|k| give(i[k], w[k], normal[k]));
            for m in 3..6 {
                reads[i[m]].iter().for_each(|&(e, half)| give(e, w[m] * half, normal[m - 3]));
            }
        }
        for ci in 0..s.contacts.len() {
            let mine = |p: &Pair| p.contact == ci && p.ends.is_none();
            if !pairs.iter().any(|p| p.contact == ci && p.rim.is_some()) {
                continue;
            }
            let of = |p: &Pair| [Some(p.area), p.edge.map(|e| e.1)];
            let all: Vec<f64> = pairs.iter().filter(|p| mine(p)).flat_map(|p| of(p)).flatten().collect();
            let least = THIN * all.iter().sum::<f64>() / all.len() as f64;
            pairs.iter_mut().filter(|p| mine(p)).for_each(|p| p.thin = of(p).map(|a| a.is_some_and(|a| a < least)));
        }
        let slips = if s.contacts.iter().any(|c| c.mu.is_some()) { pairs.len() * (2 * core::mem::size_of::<Option<Slip>>() + core::mem::size_of::<f64>()) } else { 0 };
        let bytes = pairs.capacity() * core::mem::size_of::<Pair>() + tris.capacity() * core::mem::size_of::<Tri>() + slips;
        let bolted = s.contacts.iter().map(|c| s.bolts.iter().any(|b| c.bodies.contains(&b.body))).collect();
        Ok(Contacts { list: s.contacts.clone(), bolted, pairs, tris, group: Vec::new(), first: Vec::new(), start_open: s.start_open, start_stuck: s.start_stuck, most_passes: s.most_passes, reuse: s.reuse, width, open: Vec::new(), bytes })
    }

    /// Which side follows at each pair, and in which directions, from the supports' frames; the groups of glued bodies.
    pub fn place(&mut self, a: &Active, fr: &Frames, of: &[u32], tol: geom_core::Tol) -> Result<(), FeaError> {
        let refuse = |bodies: [usize; 2], what: &'static str| FeaError::Contact { bodies, what };
        self.group = support::pieces(a);
        let count = self.group.iter().filter(|&&g| g != u32::MAX).max().map_or(0, |&g| g as usize + 1);
        self.first = vec![usize::MAX; count];
        for e in 0..a.elements() {
            let g = self.group[a.cell(e)[0]] as usize;
            self.first[g] = self.first[g].min(of[e] as usize);
        }
        // Each group of glued bodies by what its own supports hold.
        let (mid, size) = support::centre(a);
        let mut held: Vec<Vec<(Vec3, Vec3)>> = vec![Vec::new(); count];
        for (i, f) in fr.nodes.iter().enumerate().filter(|(i, _)| self.group[*i] != u32::MAX) {
            held[self.group[i] as usize].extend(f.d[..f.n].iter().map(|d| (*d, a.nodes[i])));
        }
        self.open = (0..self.list.len())
            .map(|ci| match self.pairs.iter().find(|p| p.contact == ci) {
                Some(p) if !self.list[ci].slides => crate::grip::between([p.a, p.b].map(|n| &held[self.group[n] as usize][..]), mid, size, tol),
                _ => Vec::new(),
            })
            .collect();
        let (mut follows, mut leads): (BTreeMap<usize, Vec<Vec3>>, BTreeSet<usize>) = Default::default();
        for p in &mut self.pairs {
            let bodies = self.list[p.contact].bodies;
            if p.a == p.b {
                continue; // Joined through a third body they are both glued to: nothing to tie.
            }
            let (fa, fb) = (&fr.nodes[p.a], &fr.nodes[p.b]);
            if self.list[p.contact].slides {
                let share = |f: &NodeFrame| within(f, p.n).mag();
                let (sa, sb) = (share(fa), share(fb));
                let (free, whole) = (|s: f64| s <= tol.ang.max(1e-9), |s: f64| s >= 1.0 - 1e-9);
                if free(sb) || free(sa) {
                    p.second = free(sb);
                    p.q = Some(outer(p.n, p.n));
                } else if !(whole(sa) && whole(sb)) {
                    return Err(refuse(bodies, "a support holds a node of the contact at a slant to it; hold it straight across the face, along it, or whole"));
                }
            } else {
                let inside = |f: &NodeFrame, g: &NodeFrame| f.d[..f.n].iter().all(|d| (*d - within(g, *d)).mag() <= 1e-9);
                p.second = inside(fb, fa);
                if !p.second && !inside(fa, fb) {
                    return Err(refuse(bodies, "at one node of the contact the two bodies are held in different directions; hold both sides alike there"));
                }
                let f = if p.second { fb } else { fa };
                if f.n < 3 {
                    p.q = Some(f.d[..f.n].iter().fold(eye(), |q, d| plus(&q, &outer(*d, *d), -1.0)));
                }
            }
            if p.q.is_none() {
                continue;
            }
            let slides = self.list[p.contact].slides;
            let old = follows.entry(p.slave()).or_default();
            if old.iter().any(|m| !slides || m.dot(p.n).abs() > 1e-6) {
                return Err(refuse(bodies, "two contact faces meet at an edge that is not square, or three bodies meet there"));
            }
            old.push(p.n);
            leads.insert(p.master());
        }
        // FEA-EDGE-BOLT (SR1903): of a tightened bolt a mid node beside an edge, off it, goes free the way the edge's OTHER face presses. Tied to the
        // edge's corner there it held the bodies together across a face that may be open, and what it held was read as that other face's
        // pressure, which nothing caps: a bolt's ends pressed with 4 % less than it pulled on a coarse mesh. The friction it stands for is the
        // corners', by what presses them, and stays theirs. Of other bodies it stays tied: both come to the same as the mesh gets finer, and on a
        // coarse one a press fit is nearer with it (MEASURED: 25.7 % in hand; tied 28.6 on the coarse mesh, free 29.8).
        let beside: Vec<(usize, Vec3)> = (0..self.pairs.len())
            .filter_map(|i| {
                let p = &self.pairs[i];
                let [a, b] = p.ends.filter(|_| p.edge.is_none() && p.q.is_some() && self.bolted[p.contact])?.map(|e| &self.pairs[e]);
                let c = if a.edge.is_some() { a } else { b };
                let (n, (m, _)) = (c.n, c.edge?);
                let other = if m.dot(p.n) > n.dot(p.n) { n } else { m };
                let way = other - p.n * other.dot(p.n);
                (way.mag() > 0.5).then(|| (i, way * (1.0 / way.mag())))
            })
            .collect();
        for (i, way) in beside {
            let q = self.pairs[i].q.map(|q| plus(&q, &outer(on(&q, way), on(&q, way)), -1.0));
            self.pairs[i].q = q;
        }
        if let Some(p) = self.pairs.iter().find(|p| p.q.is_some() && leads.contains(&p.slave())) {
            return Err(refuse(self.list[p.contact].bodies, "the edge of this contact meets another contact, or a support on one side only"));
        }
        Ok(())
    }

    /// A jump is a load of its own.
    pub fn presses(&self) -> bool {
        self.pairs.iter().any(|p| p.j != 0.0)
    }

    /// FEA-COULOMB-EDGE (SR1796): friction reaches an edge where two pressed faces meet: such a study is worked out on its corners ([`walk`]).
    pub fn edged(&self) -> bool {
        self.pairs.iter().any(|p| p.edge.is_some())
    }

    fn slides(&self, p: &Pair) -> bool {
        self.list[p.contact].slides
    }

    /// The displacement of pair `p`'s second node against its first, less its jump, as a map of the two (W), and the jump.
    fn seen(&self, p: &Pair, n: Vec3) -> (M3, Vec3) {
        if self.slides(p) { (outer(n, p.n), n * p.j) } else { (eye(), p.n * p.j) }
    }

    /// [`Contacts::seen`] of the corner `e` of a mid node whose normal is `n`; None where the corner is held. With friction it is carried
    /// round the curve, or a shaft could not turn in its sleeve between two corners.
    fn left(&self, e: usize, n: Vec3, closed: &[bool], slips: &[Option<Slip>]) -> Option<(M3, Vec3)> {
        let c = &self.pairs[e];
        if c.edge.is_some() && !(closed[e] && c.q.is_some()) && c.a != c.b {
            let m = c.round(n);
            return Some((m, on(&m, c.n * c.j)));
        }
        if slip_of(slips, e).is_some() {
            return Some((carried(c.n, n), Vec3::ZERO));
        }
        if closed[e] && c.q.is_some() || c.a == c.b {
            return None;
        }
        Some(if self.list[c.contact].mu.is_some() { (plus(&carried(c.n, n), &outer(n, c.n), 1.0), n * c.j) } else { self.seen(c, n) })
    }

    /// The rigid motions a state leaves free: of one group of glued bodies while the others stand still, else of the whole.
    fn loose(&self, a: &Active, fr: &Frames, closed: &[bool], slips: &[Option<Slip>], tol: geom_core::Tol) -> Option<FeaError> {
        let (c, l) = support::centre(a);
        let ng = self.first.len();
        let mut rows: Vec<(usize, Option<usize>, Vec3, Vec3)> = Vec::new();
        for (i, f) in fr.nodes.iter().enumerate() {
            rows.extend(f.d[..f.n].iter().map(|d| (self.group[i] as usize, None, *d, a.nodes[i])));
        }
        for (k, p) in self.pairs.iter().enumerate() {
            if p.ends.is_some() || !closed[k] || p.a == p.b {
                continue;
            }
            let (g, h) = (self.group[p.a] as usize, self.group[p.b] as usize);
            if g == h {
                continue;
            }
            if self.slides(p) || slip_of(slips, k).is_some_and(|x| x.soft == 0.0) {
                rows.push((g, Some(h), p.n, a.nodes[p.a]));
            } else {
                rows.extend([Vec3::X, Vec3::Y, Vec3::Z].map(|d| (g, Some(h), d, a.nodes[p.a])));
            }
        }
        for g in 0..ng {
            let mine = rows.iter().filter(|r| r.0 == g || r.1 == Some(g)).map(|r| (r.2, r.3));
            let modes = support::modes_of(mine, c, l, tol);
            if !modes.is_empty() {
                return Some(FeaError::ContactLoose { body: self.first[g], modes });
            }
        }
        let n = 6 * ng;
        let mut m = vec![0.0f64; n * n];
        for (g, h, d, x) in rows {
            let t = (x - c).cross(d) * (1.0 / l.max(f64::MIN_POSITIVE));
            let r = [d.x, d.y, d.z, t.x, t.y, t.z];
            let mut e: Vec<(usize, f64)> = (0..6).map(|k| (6 * g + k, r[k])).collect();
            if let Some(h) = h {
                e.extend((0..6).map(|k| (6 * h + k, -r[k])));
            }
            for &(p, v) in &e {
                for &(q, w) in &e {
                    m[p * n + q] += v * w;
                }
            }
        }
        let vals = jacobi_sym(&m, n).0;
        if vals[0] > tol.ang * vals[n - 1] {
            return None;
        }
        let modes = support::modes_of(fr.nodes.iter().enumerate().flat_map(|(i, f)| f.d[..f.n].iter().map(move |d| (*d, a.nodes[i]))), c, l, tol);
        Some(if modes.is_empty() { FeaError::ContactLoose { body: 0, modes: vec![FreeMode::TranslateAny] } } else { FeaError::Unconstrained { modes } })
    }
}

fn slip_of(slips: &[Option<Slip>], k: usize) -> Option<&Slip> {
    slips.get(k)?.as_ref()
}

/// What lies along a face with the normal `a`, carried to where its normal is `b` by the least turn (nothing of what is along `a`).
fn carried(a: Vec3, b: Vec3) -> M3 {
    let along = plus(&eye(), &outer(a, a), -1.0);
    plus(&along, &outer(a + b, on(&along, b)), -1.0 / (1.0 + a.dot(b)))
}

/// u = T x + g: each following node's row (the nodes it reads and how), what is added, and the directions left empty.
#[derive(Default)]
struct Ties {
    rows: BTreeMap<usize, Vec<(usize, M3)>>,
    add: BTreeMap<usize, Vec3>,
    empty: BTreeMap<usize, M3>,
}

impl Ties {
    /// v <- Tᵀ v.
    fn gather(&self, v: &mut [f64]) {
        let full: Vec<(usize, Vec3)> = self.rows.keys().map(|&i| (i, at(v, i))).collect();
        full.iter().for_each(|(i, x)| put(v, *i, -*x));
        for (i, x) in &full {
            self.rows[i].iter().for_each(|(j, m)| put(v, *j, on(&turned(m), *x)));
        }
    }

    /// T x + g.
    fn whole(&self, x: &[f64]) -> Vec<f64> {
        let mut u = x.to_vec();
        for (i, row) in &self.rows {
            let v = row.iter().fold(self.add[i], |v, (j, m)| v + on(m, at(x, *j)));
            u[3 * i..3 * i + 3].copy_from_slice(&arr(v));
        }
        u
    }
}

impl Contacts {
    fn ties(&self, closed: &[bool], slips: &[Option<Slip>]) -> Ties {
        let mut t = Ties::default();
        for mids in [false, true] {
            // A mid node may read a corner that itself follows another pair: the corners' rows are whole before the mids'.
            let mut new = Ties::default();
            for (k, p) in self.pairs.iter().enumerate() {
                let Some(q) = p.q.filter(|_| p.ends.is_some() == mids && (mids || closed[k])) else { continue };
                let q = slip_of(slips, k).map_or(q, |_| outer(p.n, p.n));
                let s = p.slave();
                let row = new.rows.entry(s).or_insert_with(|| vec![(s, eye())]);
                row[0].1 = plus(&row[0].1, &q, -1.0);
                row.push((p.master(), q));
                let mut jump = p.n * p.j;
                for (e, half) in p.reads() {
                    let c = &self.pairs[e];
                    let Some((w, j)) = self.left(e, p.n, closed, slips) else { continue };
                    let h = times(&q, &w);
                    jump = jump - j * half;
                    row.push((c.b, plus(&NIL, &h, half * p.sign())));
                    row.push((c.a, plus(&NIL, &h, -half * p.sign())));
                }
                let g = new.add.entry(s).or_insert(Vec3::ZERO);
                *g = *g + on(&q, jump) * p.sign();
                let e = new.empty.entry(s).or_insert(NIL);
                *e = plus(e, &q, 1.0);
            }
            for (s, row) in new.rows {
                let mut out: Vec<(usize, M3)> = Vec::new();
                let mut g = new.add[&s];
                let mut push = |i: usize, m: M3| match out.iter_mut().find(|x| x.0 == i) {
                    Some(x) => x.1 = plus(&x.1, &m, 1.0),
                    None => out.push((i, m)),
                };
                for (i, m) in row {
                    match t.rows.get(&i).filter(|_| i != s) {
                        Some(r) => {
                            r.iter().for_each(|(k, n)| push(*k, times(&m, n)));
                            g = g + on(&m, t.add[&i]);
                        }
                        None => push(i, m),
                    }
                }
                t.rows.insert(s, out);
                t.add.insert(s, g);
            }
            t.empty.append(&mut new.empty);
        }
        t
    }

    /// Tᵀ (K + the sliding corners' springs) T with `mean` on the emptied directions. `room` bytes may be used.
    #[allow(clippy::too_many_arguments)]
    fn reduced(&self, k: &SymCsr, t: &Ties, slips: &[Option<Slip>], mean: f64, room: usize, too: &dyn Fn(usize) -> FeaError) -> Result<(SymCsr, usize), FeaError> {
        const W: usize = core::mem::size_of::<usize>();
        let n = k.n();
        let nodes = n / 3;
        let ties = |i: usize| t.rows.get(&i);
        let one = eye();
        let mut extra: Vec<(usize, usize, f64)> = Vec::new();
        let mut give = |i: usize, j: usize, m: &M3| {
            for a in 0..3 {
                for b in 0..3 {
                    if 3 * j + b >= 3 * i + a {
                        extra.push((3 * i + a, 3 * j + b, m[a][b]));
                    }
                }
            }
        };
        for i in 0..nodes {
            let mut blocks: BTreeMap<usize, M3> = BTreeMap::new();
            for a in 0..3 {
                let (cols, vals) = k.row(3 * i + a);
                for (&c, &v) in cols.iter().zip(vals) {
                    if ties(i).is_some() || ties(c / 3).is_some() {
                        blocks.entry(c / 3).or_insert(NIL)[a][c % 3] = v;
                    }
                }
            }
            if let Some(d) = blocks.get_mut(&i) {
                for a in 0..3 {
                    for b in 0..a {
                        d[a][b] = d[b][a];
                    }
                }
            }
            for (j, b) in blocks {
                let (own_i, own_j) = ([(i, one)], [(j, one)]);
                let ti: &[(usize, M3)] = ties(i).map_or(&own_i, |r| r);
                let tj: &[(usize, M3)] = ties(j).map_or(&own_j, |r| r);
                for (ci, mi) in ti {
                    let left = times(&turned(mi), &b);
                    for (cj, mj) in tj {
                        let m = times(&left, mj);
                        match (i == j, ci.cmp(cj)) {
                            (true, core::cmp::Ordering::Greater) => {}
                            (_, core::cmp::Ordering::Less) | (true, _) => give(*ci, *cj, &m),
                            (false, core::cmp::Ordering::Greater) => give(*cj, *ci, &turned(&m)),
                            (false, core::cmp::Ordering::Equal) => give(*ci, *ci, &plus(&m, &turned(&m), 1.0)),
                        }
                    }
                }
            }
        }
        for (k, spring) in slips.iter().enumerate().filter_map(|(k, s)| Some((k, s.as_ref()?.spring(self.pairs[k].n)?))) {
            // How far the second node slides past the first, by the unknowns the two read.
            let mut by: BTreeMap<usize, M3> = BTreeMap::new();
            for (node, sign) in [(self.pairs[k].b, 1.0), (self.pairs[k].a, -1.0)] {
                for (j, m) in ties(node).map_or(&[(node, one)][..], |r| r) {
                    let e = by.entry(*j).or_insert(NIL);
                    *e = plus(e, m, sign);
                }
            }
            for (i, mi) in &by {
                let left = times(&turned(mi), &spring);
                by.range(*i..).for_each(|(j, mj)| give(*i, *j, &times(&left, mj)));
            }
        }
        for (i, q) in &t.empty {
            give(*i, *i, &plus(&NIL, q, mean));
        }
        extra.sort_unstable_by_key(|e| (e.0, e.1));
        let most = k.nnz() + extra.len();
        let bytes = SymCsr::csr_bytes(n, most).saturating_add(extra.capacity().saturating_mul(3 * W));
        if bytes > room {
            return Err(too(bytes));
        }
        let (mut start, mut col, mut val) = (Vec::with_capacity(n + 1), Vec::with_capacity(most), Vec::with_capacity(most));
        start.push(0);
        let mut e = 0;
        for r in 0..n {
            let (cols, vals) = k.row(r);
            let mine = ties(r / 3).is_none();
            let mut own = cols.iter().zip(vals).filter(|(c, _)| mine && ties(**c / 3).is_none()).peekable();
            loop {
                let x = extra.get(e).filter(|x| x.0 == r).map(|x| x.1);
                let c = match (own.peek().map(|o| *o.0), x) {
                    (None, None) => break,
                    (Some(a), Some(b)) => a.min(b),
                    (Some(a), None) | (None, Some(a)) => a,
                };
                let mut v = 0.0;
                if own.peek().is_some_and(|o| *o.0 == c) {
                    v += own.next().map_or(0.0, |o| *o.1);
                }
                while extra.get(e).is_some_and(|x| x.0 == r && x.1 == c) {
                    v += extra[e].2;
                    e += 1;
                }
                col.push(c);
                val.push(v);
            }
            start.push(col.len());
        }
        Ok((SymCsr::from_parts(n, start, col, val)?, bytes))
    }
}

/// The answer of one state: the displacement, the force the contact puts on each node (it adds to zero), per corner pair the
/// force pressing it (N) and the gap (mm).
struct State {
    push: Vec<f64>,
    force: Vec<f64>,
    /// What a gripping corner holds the second body with along the face (N).
    side: Vec<Vec3>,
    /// The same where the corner can slide, against that slide itself (FEA-COULOMB, SR1795).
    hold: Vec<Vec3>,
    gap: Vec<f64>,
}

/// What `Solved` carries of a settled contact.
pub(crate) struct Settled {
    pub push: Vec<f64>,
    force: Vec<f64>,
    side: Vec<Vec3>,
    slides: Vec<bool>,
    gap: Vec<f64>,
    closed: Vec<bool>,
    /// FEA-COULOMB-EDGE: what presses the second face of a corner on an edge (N; nought: nothing) and its gap there.
    second: BTreeMap<usize, (f64, f64)>,
    passes: usize,
    reused: usize,
    apart: f64,
}

impl Contacts {
    fn read(&self, closed: &[bool], slips: &[Option<Slip>], u: &[f64], r: &[f64]) -> State {
        let mut push = vec![0.0f64; u.len()];
        let mut force = vec![0.0f64; self.pairs.len()];
        let mut side = vec![Vec3::ZERO; self.pairs.len()];
        let mut hold = vec![Vec3::ZERO; self.pairs.len()];
        let mut whole: BTreeMap<usize, Vec3> = self.pairs.iter().enumerate().filter(|x| x.1.edge.is_some() && x.1.ends.is_none()).map(|x| (x.0, Vec3::ZERO)).collect();
        for mids in [true, false] {
            let mut add: Vec<(usize, Vec3)> = Vec::new();
            for (k, p) in self.pairs.iter().enumerate() {
                let Some(q) = p.q.filter(|_| p.ends.is_some() == mids && (mids || closed[k])) else { continue };
                let q = slip_of(slips, k).map_or(q, |_| outer(p.n, p.n));
                // The mids' forces on this node are in `push` already (a corner reads what is left).
                let m = on(&q, at(r, p.slave()) - at(&push, p.slave()));
                add.push((p.slave(), m));
                add.push((p.master(), -m));
                let f = p.sign() * m.dot(p.n);
                force[k] += f;
                let t = (m - p.n * m.dot(p.n)) * p.sign();
                side[k] = side[k] + t;
                hold[k] = hold[k] + t;
                if let Some(w) = whole.get_mut(&k) {
                    *w = *w + m * p.sign();
                }
                for (e, half) in p.reads() {
                    let c = &self.pairs[e];
                    if let (Some(w), Some(q)) = (whole.get_mut(&e), c.q) {
                        *w = *w + on(&q, on(&turned(&c.round(p.n)), m)) * (half * p.sign());
                    }
                    force[e] += half * f;
                    if let Some(q) = c.q.filter(|_| self.list[c.contact].mu.is_some()) {
                        hold[e] = hold[e] + on(&q, on(&turned(&carried(c.n, p.n)), m)) * (half * p.sign());
                    }
                    // On a round face the corner's own directions are turned from these: carried with the normal, a twist keeps its arm.
                    side[e] = side[e] + (t - (p.n + c.n) * (t.dot(c.n) / (1.0 + p.n.dot(c.n)))) * half;
                    let Some((w, _)) = self.left(e, p.n, closed, slips) else { continue };
                    let h = on(&turned(&w), m) * (half * p.sign());
                    add.push((c.b, -h));
                    add.push((c.a, h));
                }
            }
            add.into_iter().for_each(|(i, v)| put(&mut push, i, v));
        }
        for (k, w) in whole {
            let n = self.pairs[k].n;
            force[k] = w.dot(n);
            hold[k] = w - n * w.dot(n);
            side[k] = hold[k];
        }
        // An open corner carries nothing: the half a mid node gave it is what its own row already balances.
        for (k, f) in force.iter_mut().enumerate() {
            if self.moves(k) && !closed[k] {
                *f = 0.0;
                side[k] = Vec3::ZERO;
            }
        }
        let gap = self.pairs.iter().map(|p| (at(u, p.b) - at(u, p.a)).dot(p.n) - p.j).collect();
        State { push, force, side, hold, gap }
    }

    /// A corner whose state the passes change.
    fn moves(&self, k: usize) -> bool {
        self.pairs[k].ends.is_none() && self.pairs[k].q.is_some()
    }
}

/// THE PASSES: `k` the whole's stiffness (bodies parted), assembled; the answer's `u` is the whole's displacement, `k` the
/// same stiffness, and `contact` what the faces carry.
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle(s: &Study, a: &Active, fr: &Frames, c: &Contacts, k: SymCsr, f: &[f64], base: usize, peak: usize, watch: &mut dyn FnMut(Progress) -> bool) -> Result<Solved, FeaError> {
    const F: usize = core::mem::size_of::<f64>();
    let n = k.n();
    let too = |bytes: usize| FeaError::TooLarge { elements: a.elements(), dofs: n, bytes, budget: s.budget };
    let rubs = c.list.iter().any(|x| x.mu.is_some());
    // K, the push, u, the residual, the right-hand side and T's sum beside every pass; with friction, the load twice more.
    let held = base.saturating_add(SymCsr::csr_bytes(n, k.nnz())).saturating_add(n.saturating_mul(if rubs { 7 } else { 5 } * F));
    if held > s.budget {
        return Err(too(held));
    }
    let mut closed: Vec<bool> = (0..c.pairs.len()).map(|i| c.pairs[i].q.is_none() || !c.start_open).collect();
    // FEA-COULOMB (SR1795): every corner free to slide at first; where friction alone holds a body, none.
    let mut slips: Slips = c.begin(c.start_stuck);
    // FEA-FALSE-REST (SR1851): an open corner has no slip. With one, the mid nodes beside it take it for pressed and hold the faces together.
    slips.iter_mut().zip(&closed).filter(|x| !x.1).for_each(|x| *x.0 = None);
    if rubs && c.loose(a, fr, &closed, &slips, s.tol).is_some() {
        slips = c.begin(true);
    }
    if let Some(e) = c.loose(a, fr, &closed, &slips, s.tol) {
        if !c.start_open {
            return Err(e);
        }
        closed.iter_mut().for_each(|x| *x = true);
        if let Some(e) = c.loose(a, fr, &closed, &slips, s.tol) {
            return Err(e);
        }
    }
    let mean = (0..n).map(|r| k.row(r).1[0]).sum::<f64>() / n as f64;
    let mut seen: BTreeSet<Vec<bool>> = BTreeSet::new();
    let grade = if rubs { c.grade(&k) } else { Vec::new() };
    let given = f;
    let (mut flips, mut peak) = (0, peak);
    // CONTACT-PASS-COST (SR1635): the first pass's factor, while the passes after it are answered from it; how many were.
    let mut kept: Option<Kept> = None;
    let (mut reused, mut near): (usize, Vec<f64>) = Default::default();
    for pass in 1..=c.most_passes {
        let rubbed = rubs.then(|| c.rubbed(&slips, None, given));
        let f = rubbed.as_deref().unwrap_or(given);
        if let Some(from) = kept.as_mut().filter(|x| c.reuse == Reuse::Always || x.cheaper(c, &closed)) {
            let mut go_on = || watch(Progress { stage: crate::Stage::Factoring, fraction: None, work: None });
            if let Some(u) = from.answer(c, &k, &closed, s.budget - held, &mut go_on)? {
                peak = peak.max(held.saturating_add(from.bytes()));
                let z = c.read(&closed, &[], &u, &pushed(&k, &u, f)?);
                let next = c.turn(s, a, fr, &closed, &z, &u, from.scale, pass, &mut seen);
                reused += 1;
                if let Ok(Turn { next: Some(next), flips: n, round: false }) = next {
                    (closed, flips) = (next, n);
                    continue;
                }
                // Settled, refused, or back at a state gone through: the whole solve of this state says so, or goes on from it.
                near = u;
            }
        }
        // Never two factors at once.
        kept = None;
        let t = c.ties(&closed, &slips);
        let (small, bytes) = c.reduced(&k, &t, &slips, mean, s.budget - held, &|b| too(held.saturating_add(b)))?;
        let mut g = vec![0.0f64; n];
        t.add.iter().for_each(|(i, v)| put(&mut g, *i, *v));
        let mut kg = vec![0.0f64; n];
        k.mul(&g, &mut kg)?;
        let mut lift = 0.0;
        for i in 0..n / 3 {
            lift += at(&kg, i).mag();
        }
        let load: Vec<f64> = f.iter().zip(&kg).map(|(f, y)| f - y).collect();
        let mut rhs = load.clone();
        t.gather(&mut rhs);
        let mut each = |p: Progress| watch(Progress { fraction: if pass == 1 { p.fraction } else { None }, ..p });
        let on_road = |s: &Study, small: SymCsr, w: &mut dyn FnMut(Progress) -> bool| solve::on_k(s, a, fr, small, &rhs, held, peak, &t.empty, w);
        let mut sv = match on_road(s, small, &mut each) {
            // CONDITION 1 (SR1634): an iterative road that cannot answer falls to the direct one, within the same budget.
            Err(FeaError::Solve(_)) if s.road != Road::Envelope => {
                let direct = Study { road: Road::Envelope, ..s.clone() };
                let small = c.reduced(&k, &t, &slips, mean, s.budget - held, &|b| too(held.saturating_add(b)))?.0;
                let mut sv = on_road(&direct, small, &mut each)?;
                sv.fell_back = true;
                sv
            }
            x => x?,
        };
        peak = sv.bytes.max(held.saturating_add(bytes));
        let x = core::mem::take(&mut sv.u);
        let u = t.whole(&x);
        let whole = rubs.then(|| c.rubbed(&slips, Some(&u), given));
        let mut z = c.read(&closed, &slips, &u, &pushed(&k, &u, whole.as_deref().unwrap_or(given))?);
        // Nothing pressed at all: a force under the solve's own rounding is no pull.
        let scale = (0..n / 3).map(|i| at(&rhs, i).mag()).sum::<f64>();
        let turn = if rubs {
            let x = c.ask(s, a, fr, &closed, &slips, &z, &u, scale, &grade)?;
            if x.settled {
                z.side = c.holds(&slips, &z, &u);
                // An open corner holds nothing (SR1911): what is left there is a mid node's half, which the corner's own row balances.
                z.side.iter_mut().zip(&closed).filter(|x| !x.1).for_each(|x| *x.0 = Vec3::ZERO);
            } else {
                slips = x.slips;
            }
            Turn { next: (!x.settled).then_some(x.closed), flips: 0, round: false }
        } else {
            c.turn(s, a, fr, &closed, &z, &u, scale, pass, &mut seen)?
        };
        flips = turn.flips;
        let Some(next) = turn.next else {
            let apart = near.iter().zip(&u).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            // What the faces put on each node: the ties' share and friction's.
            whole.iter().for_each(|w| z.push.iter_mut().zip(w.iter().zip(given)).for_each(|(p, (w, f))| *p += w - f));
            let slides = (0..c.pairs.len()).map(|k| slip_of(&slips, k).is_some()).collect();
            sv.u = u;
            sv.k = k;
            sv.lift += lift;
            sv.bytes = peak;
            sv.factor = None;
            sv.contact = Some(Box::new(Settled { push: z.push, force: z.force, side: z.side, slides, gap: z.gap, closed, second: BTreeMap::new(), passes: pass, reused, apart }));
            return Ok(sv);
        };
        if let Some(factor) = sv.factor.take().filter(|_| c.reuse != Reuse::Never && !rubs && pass == 1 && closed.iter().all(|&x| x)) {
            kept = Some(Kept::new(factor, t, x, load, scale)).filter(|x| held.saturating_add(x.bytes()) <= s.budget);
        }
        closed = next;
    }
    match c.list.iter().find(|x| x.mu.is_some()) {
        Some(x) => Err(FeaError::FrictionNotSettled { bodies: x.bodies, mu: x.mu.unwrap_or(0.0), passes: c.most_passes }),
        None => Err(FeaError::ContactNotSettled { passes: c.most_passes, flips }),
    }
}

/// What the ties (and the supports) must push with for `u` to stand: K u − f.
fn pushed(k: &SymCsr, u: &[f64], f: &[f64]) -> Result<Vec<f64>, FeaError> {
    let mut r = vec![0.0f64; u.len()];
    k.mul(u, &mut r)?;
    r.iter_mut().zip(f).for_each(|(r, f)| *r -= f);
    Ok(r)
}

/// What a pass asks for: the next state (None: settled), how many corners that changes, and whether it has been gone through.
struct Turn {
    next: Option<Vec<bool>>,
    flips: usize,
    round: bool,
}

impl Contacts {
    /// Under which force a closed corner pulls and under which gap an open one crosses, and the largest force on any corner.
    fn limits(&self, s: &Study, z: &State, u: &[f64], scale: f64) -> (f64, f64, f64) {
        let big = (0..z.force.len()).filter(|&i| self.moves(i)).map(|i| z.force[i].abs()).fold(0.0, f64::max);
        let far = self.pairs.iter().map(|p| at(u, p.a).mag().max(at(u, p.b).mag()).max(p.j.abs())).fold(0.0, f64::max);
        (-(PULL_REL * big).max(s.pcg_rel_tol * scale), -CROSS_REL * far, big)
    }

    /// What the answer `u`, `z` of the state `closed` asks for. `scale` the size of the load solved for, `seen` the states gone through.
    #[allow(clippy::too_many_arguments)]
    fn turn(&self, s: &Study, a: &Active, fr: &Frames, closed: &[bool], z: &State, u: &[f64], scale: f64, pass: usize, seen: &mut BTreeSet<Vec<bool>>) -> Result<Turn, FeaError> {
        let c = self;
        let (pulls, crosses, _) = c.limits(s, z, u, scale);
        let mut next = closed.to_vec();
        let mut opened: Vec<usize> = Vec::new();
        for i in (0..c.pairs.len()).filter(|&i| c.moves(i)) {
            if closed[i] && z.force[i] < pulls {
                next[i] = false;
                opened.push(i);
            } else if !closed[i] && z.gap[i] < crosses {
                next[i] = true;
            }
        }
        let flips = next.iter().zip(closed).filter(|x| x.0 != x.1).count();
        if flips == 0 {
            return Ok(Turn { next: None, flips, round: false });
        }
        // A body nothing would press any more is kept by the corners that pull least, so that it can move to where it rests.
        if c.loose(a, fr, &next, &[], s.tol).is_some() {
            opened.sort_by(|&x, &y| z.force[y].total_cmp(&z.force[x]));
            let (mut from, mut step) = (0, 1);
            while from < opened.len() {
                opened[from..(from + step).min(opened.len())].iter().for_each(|&i| next[i] = true);
                from += step;
                step *= 2;
                if c.loose(a, fr, &next, &[], s.tol).is_none() {
                    break;
                }
            }
            if next == closed {
                let all: Vec<bool> = (0..c.pairs.len()).map(|i| closed[i] && !opened.contains(&i)).collect();
                return Err(match c.loose(a, fr, &all, &[], s.tol) {
                    Some(FeaError::ContactLoose { body, .. }) => FeaError::ContactLifts { body },
                    Some(e) => e,
                    None => FeaError::ContactNotSettled { passes: pass, flips },
                });
            }
        }
        let round = !seen.insert(next.clone());
        if round {
            // The states go round: from here the one corner that is worst off changes, alone.
            let worst = (0..c.pairs.len()).filter(|&i| next[i] != closed[i]).max_by(|&x, &y| {
                let off = |i: usize| if closed[i] { z.force[i] / pulls } else { z.gap[i] / crosses };
                off(x).total_cmp(&off(y))
            });
            next = closed.to_vec();
            if let Some(i) = worst {
                next[i] = !next[i];
            }
        }
        Ok(Turn { next: Some(next), flips, round })
    }
}

/// What each contact carries, from the settled answer `u` (`ContactSlid` past [`MOST_SLIDE`]); `local` gives a whole node's number on a body's own mesh.
pub(crate) fn results(c: &Contacts, z: &Settled, a: &Active, u: &[f64], tol: geom_core::Tol, local: &dyn Fn(usize, usize) -> u32) -> Result<Vec<ContactResult>, FeaError> {
    let most = (0..c.pairs.len()).filter(|&i| c.moves(i)).map(|i| z.force[i]).fold(0.0, f64::max);
    c.list
        .iter()
        .enumerate()
        .map(|(ci, x)| {
            let mut out = ContactResult { bodies: x.bodies, slides: x.slides, over: x.over, corners: Vec::new(), force: 0.0, area: 0.0, pressed: 0.0, thin: 0, there: false, lifting: None, passes: z.passes, reused: z.reused, apart: z.apart, pull: 0.0, cross: 0.0, need: None, rub: c.rub(ci, z, a, u) };
            let mut held = Vec::new();
            let places = c.there(ci, z, a);
            out.there = places.is_some();
            out.lifting = places.as_ref().and_then(|x| x.lifting);
            for (i, p) in c.pairs.iter().enumerate().filter(|(_, p)| p.contact == ci && p.ends.is_none()) {
                let live = c.moves(i);
                let closed = z.closed[i];
                if closed {
                    let d = at(u, p.b) - at(u, p.a);
                    let by = (d - p.n * d.dot(p.n)).mag();
                    if by > MOST_SLIDE * c.width[ci] {
                        return Err(FeaError::ContactSlid { bodies: x.bodies, by, width: c.width[ci] });
                    }
                }
                // The second face of a corner on an edge is a corner of its own in the answer.
                let two = p.edge.zip(z.second.get(&i));
                let closed = closed && two.is_none_or(|_| z.force[i] > 0.0);
                if let Some(((_, area), &(press, gap))) = two {
                    let thin = p.thin[1];
                    out.thin += thin as usize;
                    out.area += if thin { 0.0 } else { area };
                    out.pressed += if press > 0.0 && !thin { area } else { 0.0 };
                    out.force += press;
                    let nodes = [local(x.bodies[0], p.a), local(x.bodies[1], p.b)];
                    out.corners.push(Corner { at: a.nodes[p.a], nodes, pressure: (!thin).then_some(press / area), there: (!thin).then_some(press / area), gap: if press > 0.0 { 0.0 } else { gap }, closed: press > 0.0, area, side: Some(Vec3::ZERO), normal: p.edge.map_or(p.n, |e| e.0) });
                }
                out.thin += p.thin[0] as usize;
                if !p.thin[0] {
                    out.area += p.area;
                    out.pressed += if closed { p.area } else { 0.0 };
                }
                if live {
                    out.force += z.force[i];
                    if closed && most > 0.0 {
                        out.pull = out.pull.max(-z.force[i] / most);
                    } else if !closed {
                        out.cross = out.cross.max(-z.gap[i]);
                    }
                }
                let side = (live && !x.slides).then(|| z.side[i]);
                if let Some(side) = side.filter(|_| closed) {
                    held.push(crate::grip::Held { at: a.nodes[p.a], n: p.n, press: z.force[i], side });
                    if let (Some((n, _)), Some((press, _))) = (p.edge, z.second.get(&i)) {
                        held.push(crate::grip::Held { at: a.nodes[p.a], n, press: *press, side: Vec3::ZERO });
                    }
                }
                let pressure = (live && !p.thin[0]).then(|| if closed { z.force[i] / p.area } else { 0.0 });
                let there = pressure.map(|m| places.as_ref().and_then(|x| x.at.get(&i).copied()).unwrap_or(m));
                out.corners.push(Corner { at: a.nodes[p.a], nodes: [local(x.bodies[0], p.a), local(x.bodies[1], p.b)], pressure, there, gap: if closed { 0.0 } else { z.gap[i] }, closed, area: p.area, side, normal: p.n });
            }
            out.need = crate::grip::whole_need(&held, &c.open[ci], tol);
            Ok(out)
        })
        .collect()
}

/// LAME'S FIGURE for a plain sleeve pressed on a plain shaft (a compound cylinder, ends free, no friction): the constant
/// pressure and the hoop stress at the shaft's bore (anywhere in a solid one) and at the sleeve's inside, its highest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lame {
    pub pressure: f64,
    pub shaft_hoop: f64,
    pub sleeve_hoop: f64,
    /// Which of the two bodies given is the shaft.
    pub shaft: usize,
}

/// [`Lame`] of two bodies and their materials with `over` of interference on the radius; None unless each is a plain round
/// ring or bar (flat square ends, round faces about one axis, the same length) of an isotropic material.
pub fn lame(bodies: [&volmesh_core::Brep; 2], materials: [&material_core::Material; 2], over: f64, tol: geom_core::Tol) -> Option<Lame> {
    use volmesh_core::brep_core::Surface;
    // (the bore, zero where solid; the outside; the axis; the two ends along it)
    let ring = |b: &volmesh_core::Brep| -> Option<(f64, f64, (Vec3, Vec3), (f64, f64))> {
        let (mut bore, mut outside, mut axis) = (0.0f64, 0.0f64, None);
        for f in &b.faces {
            if let Surface::Cylinder { f: fr, r } = f.surface {
                let (o, z) = *axis.get_or_insert((fr.o, fr.z));
                let off = fr.o - o;
                if z.cross(fr.z).mag() > tol.ang.max(1e-9) || (off - z * off.dot(z)).mag() > tol.lin {
                    return None;
                }
                let at = if f.reversed { &mut bore } else { &mut outside };
                if *at > 0.0 && (*at - r).abs() > tol.lin {
                    return None;
                }
                *at = r;
            }
        }
        let (o, z) = axis?;
        let square = b.faces.iter().all(|f| match f.surface {
            Surface::Cylinder { .. } => true,
            Surface::Plane { .. } => f.surface.normal(0.0, 0.0).is_ok_and(|n| n.cross(z).mag() <= 1e-9),
            _ => false,
        });
        let ends = b.vertices.iter().map(|v| (v.p - o).dot(z)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
        (square && outside > bore).then_some((bore, outside, (o, z), ends))
    };
    let (p, q) = (ring(bodies[0])?, ring(bodies[1])?);
    let shaft = if (p.1 - q.0).abs() <= tol.lin { 0 } else if (q.1 - p.0).abs() <= tol.lin { 1 } else { return None };
    let (s, w) = if shaft == 0 { (p, q) } else { (q, p) };
    // The sleeve's ends along the shaft's own axis.
    let at = |x: f64| (w.2.0 + w.2.1 * x - s.2.0).dot(s.2.1);
    let (l, h) = (at(w.3.0).min(at(w.3.1)), at(w.3.0).max(at(w.3.1)));
    if s.2.1.cross(w.2.1).mag() > 1e-9 || (l - s.3.0).abs() > tol.lin || (h - s.3.1).abs() > tol.lin {
        return None;
    }
    let of = |m: &material_core::Material| match &m.model {
        material_core::Model::Isotropic(i) => Some((i.young.as_ref()?.value(), i.poisson.as_ref()?.value())),
        _ => None,
    };
    let ((e1, n1), (e2, n2)) = (of(materials[shaft])?, of(materials[1 - shaft])?);
    let (a, c, b) = (s.0, s.1, w.1);
    let (thin, thick) = ((c * c + a * a) / (c * c - a * a), (b * b + c * c) / (b * b - c * c));
    let pressure = over / (c / e2 * (thick + n2) + c / e1 * (thin - n1));
    let shaft_hoop = if a > 0.0 { -2.0 * pressure * c * c / (c * c - a * a) } else { -pressure };
    Some(Lame { pressure, shaft_hoop, sleeve_hoop: pressure * thick, shaft })
}
