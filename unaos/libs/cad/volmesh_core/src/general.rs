//! CHARTER: Vug (CODEX §2, 3D) — shared-core: volmesh_core's general road (VUGVOLGENERAL, LEDGER SR1341): a
//! conforming tetrahedral mesh of any validated body whose faces are planes and cylinder uv-rectangles (MESH-QUADRIC,
//! SR1522: and cone and ring-torus uv-rectangles clear of the axis, surface.rs step 1).
//!
//! Conforming Delaunay on a fixed, exact surface with protecting balls (Shewchuk, "Tetrahedral mesh generation by
//! Delaunay refinement", SoCG 1998; Cheng, Dey & Shewchuk, Delaunay Mesh Generation, CRC 2012; both recalled). Each ROUND:
//! 1. the surface (surface.rs): the body read (supported surfaces and curves, face corners, then edge dihedrals), edge
//!    chains, face meshes, chains reconciled (or frozen at the cap: VOLMESH-LIP, SR1565);
//! 2. PROTECTION: no node of another face strictly inside a face triangle's equatorial ball, and no triangle of a face
//!    sharing no edge with it (an opposite wall) nearer the ball's centre than its radius; a violation adds size sources
//!    (RESTART_GAP x the measured gap, within 5 % .. 75 % of the triangle's longest edge) and the round restarts.
//!    VOLMESH-THIN (LEDGER SR1539): a violation between two faces that share no edge (a wall, or a coplanar face across
//!    a rib; the gap then the node's distance to the triangle, not to its plane) adds ONE WALL source per violated face
//!    (surface.rs `Field3::add_wall`, the box of its failing triangles padded by their longest edge), so the next round's
//!    triangles there are under it wherever their centroids land; a node of a face sharing an edge with the triangle's (a
//!    concave corner's foot) keeps the two point sources. Measured on the SR1520 enclosure (h 2.3, grade 1.6, release): two
//!    point sources per violation left 3 .. 30 violations on its 1 mm lip every round from round 8 to 31 (NotConforming);
//!    wall sources settle it in 3 rounds;
//! 3. interior points: the leaf centres and corners of an octree over the body's box (FEAROUNDHOLE SR1408: a leaf split
//!    while its side is past the field AT ITS CENTRE, [`Octree::Centre`]; SR1341's rule, past the field's Lipschitz lower
//!    bound over the leaf, h(c) − (grade − 1) 0.866 side, [`Octree::LowerBound`], meshed near a small hole at 0.35 to
//!    0.69 of the field's own size: the round-hole cantilever 27,312 tetrahedra against 20,851; a uniform field is the
//!    same under both, the bound clamped to h), kept when brep_core's `point_in_solid` says Inside and the point is
//!    outside every surface triangle's CLOSED equatorial ball (THE CAP LEMMA: a sphere through a triangle's circle,
//!    centred on one side, meets the other side only inside the equatorial ball; so a point outside that ball is never
//!    in both circumspheres of the tetrahedra sharing the triangle, and Bowyer-Watson never removes the triangle);
//! 4. del3.rs's Delaunay tetrahedralization of the surface nodes and the interior points;
//! 5. CONFORMITY, VERIFIED: each face's triangles grouped into tie groups (adjacent triangles coplanar and cocircular by
//!    exact orient3d / insphere); each group must be tiled by Delaunay faces among its own nodes (area equal); a group
//!    not tiled adds a size source and the round restarts;
//! 6. inside / outside by exact parity (a flood from the super tetrahedron, flipping across a surface face);
//! 7. the QUALITY pass: an inside tetrahedron with radius-edge ratio past RADIUS_EDGE or a dihedral angle under
//!    QUALITY_DIHEDRAL_DEG gets its circumcentre inserted when that point lies in an inside tetrahedron, by CONSTRAINED
//!    Bowyer-Watson (the cavity never crosses a surface face, so the surface stays exact; a cavity a surface face leaves
//!    not star-shaped skips the point); the
//!    sliver step then moves interior vertices of the inside tetrahedra still under it (`relocate`) and peels a chord
//!    sliver of a cylinder face out of the inside (`peel`); an element still under MIN_GENERAL_DIHEDRAL_DEG after both
//!    adds a source (half its longest edge) and the round restarts, and at MAX_ROUNDS refuses `Aspect` naming it;
//!    a curved element its surface mid nodes invert has its interior vertices moved until its T10 is positive
//!    (`untangle`, keeping the floor); a VALID one still too flat or folded is raised (`mend`, SR1618) or, a flap with no
//!    free vertex, peeled (`peel_folded`, SR1619) or given one (`under`, SR1672);
//! 8. T10 nodes (a chain segment's mid node the curve's parametric midpoint, a cylinder face edge's the unrolled
//!    midpoint on the cylinder, else straight), `t10_check` on every element (an inverted curved element adds a source
//!    and the round restarts), and every boundary triangle named by the face mesh it came from;
//!    in the finished round an element still too flat or folded has its neighbours make room (`ease`, SR1714).
//! Every loop is bounded (MAX_RECONCILE, the round count, the walk, the budget's cap); `NotConforming` names the last
//! place a round failed.

use crate::del3::{Del, Insert, NONE};
use crate::quadratic::{TET_EDGES, t10_check, t10_scaled_jacobian};
use crate::stats::dihedrals;
use crate::surface::{self, Field3, SurfMesh};
use crate::{
    BoundaryTri, GeneralMesh, GeneralStats, MIN_GENERAL_DIHEDRAL_DEG, MeshParams, QUALITY_DIHEDRAL_DEG,
    RADIUS_EDGE, Refusal, SizeField, VolMesh,
};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use crate::bonded::{Glue, parity, where_in};
use brep_core::{Brep, Surface, Where};
use core::f64::consts::{PI, TAU};
use geom_core::{Predicate, Tol, Vec3, insphere, orient3d};

/// MESH-QUADRIC (SR1522): how near the unit ratio |d^2 / r^2| a node on another triangle's equatorial ball counts as on
/// it (rounding: measured 4e-15 .. 3e-14 on the stepped shaft; a seat's band well above it and far below any real gap).
const NEAR_TIE: f64 = 1e-9;
/// A restart's size over the gap it must clear (a modelling bound: under sqrt 3, Ruppert's circumradius bound).
const RESTART_GAP: f64 = 1.5;

/// A surface triangle's equatorial ball: centre, squared radius.
#[derive(Clone, Copy)]
pub(crate) struct Ball {
    pub c: Vec3,
    pub r2: f64,
}

pub(crate) fn tri_ball(a: Vec3, b: Vec3, c: Vec3) -> Ball {
    let (u, v) = (b - a, c - a);
    let w = u.cross(v);
    let den = 2.0 * w.mag_sq();
    let o = a + (w.cross(u) * v.mag_sq() + v.cross(w) * u.mag_sq()) / den;
    Ball { c: o, r2: (a - o).mag_sq() }
}

/// A uniform grid of balls for point queries.
struct BallGrid {
    lo: Vec3,
    cell: f64,
    n: [i64; 3],
    cells: BTreeMap<[i64; 3], Vec<u32>>,
    balls: Vec<Ball>,
}

impl BallGrid {
    fn new(balls: Vec<Ball>, lo: Vec3, hi: Vec3) -> BallGrid {
        let mut rs: Vec<f64> = balls.iter().map(|b| libm::sqrt(b.r2)).collect();
        rs.sort_by(|a, b| a.total_cmp(b));
        let med = rs.get(rs.len() / 2).copied().unwrap_or(1.0).max(1e-9);
        let ext = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z).max(1e-9);
        let cell = (2.0 * med).max(ext / 256.0);
        let n = [((hi.x - lo.x) / cell) as i64 + 1, ((hi.y - lo.y) / cell) as i64 + 1, ((hi.z - lo.z) / cell) as i64 + 1];
        let mut g = BallGrid { lo, cell, n, cells: BTreeMap::new(), balls: Vec::new() };
        for (i, b) in balls.iter().enumerate() {
            let r = libm::sqrt(b.r2);
            let a = g.key(b.c - Vec3::new(r, r, r));
            let z = g.key(b.c + Vec3::new(r, r, r));
            for x in a[0]..=z[0] {
                for y in a[1]..=z[1] {
                    for w in a[2]..=z[2] {
                        g.cells.entry([x, y, w]).or_default().push(i as u32);
                    }
                }
            }
        }
        g.balls = balls;
        g
    }
    fn key(&self, p: Vec3) -> [i64; 3] {
        let k = |v: f64, o: f64, n: i64| (libm::floor((v - o) / self.cell) as i64).clamp(-1, n);
        [k(p.x, self.lo.x, self.n[0]), k(p.y, self.lo.y, self.n[1]), k(p.z, self.lo.z, self.n[2])]
    }
    /// The balls whose box holds p.
    fn near(&self, p: Vec3) -> &[u32] {
        self.cells.get(&self.key(p)).map(|v| &v[..]).unwrap_or(&[])
    }
    /// The balls whose cells meet the box [a, b], each once, ascending.
    fn in_box(&self, a: Vec3, b: Vec3) -> Vec<u32> {
        let (ka, kb) = (self.key(a), self.key(b));
        let mut out: Vec<u32> = Vec::new();
        for x in ka[0]..=kb[0] {
            for y in ka[1]..=kb[1] {
                for z in ka[2]..=kb[2] {
                    if let Some(v) = self.cells.get(&[x, y, z]) {
                        out.extend_from_slice(v);
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }
    /// Whether p lies in the CLOSED ball of any (a relative 1e-9 margin outward).
    fn protected(&self, p: Vec3) -> bool {
        self.near(p).iter().any(|&i| {
            let b = self.balls[i as usize];
            (p - b.c).mag_sq() <= b.r2 * (1.0 + 1e-9)
        })
    }
}

fn bbox(pts: &[Vec3]) -> (Vec3, Vec3) {
    let (mut lo, mut hi) = (pts[0], pts[0]);
    for p in pts {
        lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
        hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
    }
    (lo, hi)
}

fn longest(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    (a - b).mag().max((b - c).mag()).max((c - a).mag())
}

/// The radius-edge ratio and the smallest dihedral (degrees) of a tetrahedron.
fn quality(p: [Vec3; 4]) -> (f64, f64, f64) {
    let (u, v, w) = (p[1] - p[0], p[2] - p[0], p[3] - p[0]);
    let den = 2.0 * u.dot(v.cross(w));
    let c = (v.cross(w) * u.mag_sq() + w.cross(u) * v.mag_sq() + u.cross(v) * w.mag_sq()) / den;
    let r = c.mag();
    let mut lmin = f64::INFINITY;
    for &(i, j) in &TET_EDGES {
        lmin = lmin.min((p[i] - p[j]).mag());
    }
    let (mut dmin, mut dmax) = (180.0f64, 0.0f64);
    for d in dihedrals(p) {
        dmin = dmin.min(d.to_degrees());
        dmax = dmax.max(d.to_degrees());
    }
    (r / lmin, dmin, dmax)
}

/// The high corner of the box that holds the solid, or every glued body (`surface::solid_hi`).
fn solid_top(b: &Brep, glue: Option<&Glue>, lo: Vec3, tol: Tol) -> Vec3 {
    match glue {
        None => surface::solid_hi(b, tol),
        Some(g) => g.parts.iter().map(|p| surface::solid_hi(p, tol)).fold(lo, |t, p| Vec3::new(t.x.max(p.x), t.y.max(p.y), t.z.max(p.z))),
    }
}

/// The volume of the body, or of the glued bodies together.
fn volume_of(b: &Brep, glue: Option<&Glue>, tol: Tol) -> Result<f64, Refusal> {
    Ok(match glue {
        None => brep_core::properties(b, tol)?.volume,
        Some(g) => g.volume,
    })
}

/// The interior points (module doc step 3), in the octree's depth-first order. Positions are integers in units of
/// 2^-DEPTH of the root cube's side, converted by ONE formula, so a leaf's centre and a smaller leaf's corner at the same
/// place are the same point bit for bit (and deduplicated on the integers).
///
/// VOLMESH-OCTREE-BOX (LEDGER SR1577): the root is the CUBE of the body's longest side, most of it empty for a long part. A
/// cell whose low corner is past the solid's own box (`surface::solid_hi`) on an axis is dropped whole. EXACT: every point
/// that cell or any cell under it can offer has integer coordinates at or over the low corner's, `at` is monotone in them
/// (one product by a positive unit, one sum), so each lies past the box, outside the solid, and `point_in_solid` would have
/// refused it; the points kept, and their order, are the same bits. The low side needs no test: no cell starts under it.
/// With `glue` the box is the union of the bodies' own, and `where_in` refuses a point outside every one of them.
fn interior(b: &Brep, glue: Option<&Glue>, f: &Field3, grid: &BallGrid, lo: Vec3, hi: Vec3, cap: usize, octree: Octree, tol: Tol) -> Result<Vec<Vec3>, Refusal> {
    const DEPTH: u32 = 40;
    let side = (hi.x - lo.x).max(hi.y - lo.y).max(hi.z - lo.z);
    let unit = side / (1u64 << DEPTH) as f64;
    let at = |k: [u64; 3]| lo + Vec3::new(k[0] as f64 * unit, k[1] as f64 * unit, k[2] as f64 * unit);
    let mut leaves: Vec<([u64; 3], u64)> = Vec::new();
    let mut stack: Vec<([u64; 3], u64)> = vec![([0, 0, 0], 1u64 << DEPTH)];
    let top = solid_top(b, glue, lo, tol);
    while let Some((o, s)) = stack.pop() {
        let low = at(o);
        if low.x > top.x || low.y > top.y || low.z > top.z {
            continue;
        }
        let c = at([o[0] + s / 2, o[1] + s / 2, o[2] + s / 2]);
        let len = s as f64 * unit;
        let h = match octree {
            Octree::Centre => f.at(c).max(f.min),
            Octree::LowerBound => (f.at(c) - f.beta * len * 0.8660254037844386).max(f.min),
        };
        if len > h && s >= 4 {
            let half = s / 2;
            for k in (0..8u64).rev() {
                stack.push(([o[0] + (k & 1) * half, o[1] + ((k >> 1) & 1) * half, o[2] + ((k >> 2) & 1) * half], half));
            }
        } else {
            leaves.push((o, s));
            if leaves.len() > cap {
                return Err(Refusal::TooLarge { elements: leaves.len() as u64, budget: cap as u64 });
            }
        }
    }
    let mut seen: BTreeSet<[u64; 3]> = BTreeSet::new();
    let mut out = Vec::new();
    for (o, s) in leaves {
        let mut cand = vec![[o[0] + s / 2, o[1] + s / 2, o[2] + s / 2]];
        for k in 0..8u64 {
            cand.push([o[0] + (k & 1) * s, o[1] + ((k >> 1) & 1) * s, o[2] + ((k >> 2) & 1) * s]);
        }
        for k in cand {
            if !seen.insert(k) {
                continue;
            }
            let p = at(k);
            if grid.protected(p) {
                continue;
            }
            if matches!(where_in(b, glue, p, tol), Ok(Where::Inside)) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// The face triangles' tie groups: unions of adjacent triangles of one face that are coplanar and cocircular.
fn tie_groups(s: &SurfMesh) -> Result<Vec<Vec<usize>>, Refusal> {
    let n = s.tris.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let mut by_edge: BTreeMap<(u32, u32, u32), Vec<usize>> = BTreeMap::new();
    for (k, &(f, t)) in s.tris.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            by_edge.entry((f, a.min(b), a.max(b))).or_default().push(k);
        }
    }
    for (&(_, a, b), ks) in &by_edge {
        if ks.len() != 2 {
            continue;
        }
        let (t1, t2) = (s.tris[ks[0]].1, s.tris[ks[1]].1);
        let c = *t1.iter().find(|&&x| x != a && x != b).ok_or(Refusal::Undecidable)?;
        let d = *t2.iter().find(|&&x| x != a && x != b).ok_or(Refusal::Undecidable)?;
        let (pa, pb, pc, pd) = (s.pos[a as usize], s.pos[b as usize], s.pos[c as usize], s.pos[d as usize]);
        if orient3d(pa, pb, pc, pd) != Predicate::Zero {
            continue;
        }
        let nrm = (pb - pa).cross(pc - pa);
        let e = pa + nrm * ((pb - pa).mag() / nrm.mag());
        if matches!(orient3d(pa, pb, pc, e), Predicate::Zero | Predicate::Uncertain(_)) {
            continue;
        }
        if insphere(pa, pb, pc, e, pd) == Predicate::Zero {
            let (ra, rb) = (root(&mut parent, ks[0]), root(&mut parent, ks[1]));
            parent[ra] = rb;
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for k in 0..n {
        let r = root(&mut parent, k);
        groups.entry(r).or_default().push(k);
    }
    Ok(groups.into_values().collect())
}

fn area3(a: Vec3, b: Vec3, c: Vec3) -> f64 {
    0.5 * (b - a).cross(c - a).mag()
}

/// What one round produced.
enum Round {
    /// The mesh and, of glued bodies, each element's body (its place + 1; empty for one body).
    Done(GeneralMesh, Vec<u32>),
    /// Restart with these sources (point, size), the first where it failed, and which check failed.
    Again(Vec<(Vec3, f64)>, &'static str),
    /// VOLMESH-THIN (LEDGER SR1539): a protection restart: the point sources of the violations at a concave corner (a
    /// node of a face that shares an edge with the triangle's face) and one WALL source per face whose triangles a face
    /// sharing no edge with it violated.
    Walls(Vec<(Vec3, f64)>, Vec<Wall>, &'static str),
}

/// VOLMESH-THIN (LEDGER SR1539): a wall source: the body face `face`, the box of its failing triangles padded by their
/// longest edge, the size asked there (`surface::Field3::add_wall`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wall {
    pub face: u32,
    pub lo: Vec3,
    pub hi: Vec3,
    pub h: f64,
    /// SR1542: where its least gap is.
    pub at: Vec3,
}

/// One face's protection violations against faces it shares no edge with: their triangles' box, the least gap and the
/// longest triangle edge among them.
#[derive(Clone, Copy)]
struct WallHit {
    lo: Vec3,
    hi: Vec3,
    gap: f64,
    l: f64,
    /// SR1542: the face across the least gap and the point there (the forecast names them).
    other: u32,
    at: Vec3,
}

#[allow(clippy::too_many_arguments)]
fn wall_hit(w: &mut BTreeMap<u32, WallHit>, face: u32, p: [Vec3; 3], gap: f64, l: f64, other: u32, at: Vec3) {
    let e = w.entry(face).or_insert(WallHit { lo: p[0], hi: p[0], gap: f64::INFINITY, l: 0.0, other, at });
    if gap < e.gap {
        e.other = other;
        e.at = at;
    }
    for q in p {
        e.lo = Vec3::new(e.lo.x.min(q.x), e.lo.y.min(q.y), e.lo.z.min(q.z));
        e.hi = Vec3::new(e.hi.x.max(q.x), e.hi.y.max(q.y), e.hi.z.max(q.z));
    }
    e.gap = e.gap.min(gap);
    e.l = e.l.max(l);
}

/// FEAROUNDHOLE (LEDGER SR1408): how the interior octree (module doc step 3) decides a leaf is small enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Octree {
    /// Split while the leaf's side exceeds the field at its centre (the default since SR1408).
    Centre,
    /// SR1341's rule: split while the side exceeds the field's Lipschitz lower bound over the leaf. Kept so a study can
    /// be compared with the finer mesh it gave (doc_core's tests/study_round_fine.rs); no default road takes it.
    LowerBound,
}

/// FEAROUNDHOLE (LEDGER SR1408): the general road's options: the restart rounds (`crate::MAX_ROUNDS` by default) and the
/// octree rule ([`Octree::Centre`] by default). VOLMESH-THIN-FILLET (SR1555): `curved_cure`, on by default, peels a flap
/// its own surface mid nodes invert at any dihedral and relaxes what untangle leaves inverted; off, the road is the one
/// before SR1555 (the cure's closed cases compare the two). VOLMESH-LIP (SR1565): `max_reconcile`, the chain
/// reconciliations a round makes before the chains freeze (`crate::MAX_RECONCILE` by default). SR1618, SR1619: `mend`, on by
/// default, raises valid elements that are too flat or folded; off, the road is the one before it (tests/mend.rs compares).
/// SR1672: `points`, on by default, puts a free point where mending has nothing free to move (tests/seam.rs compares).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneralOptions {
    pub max_rounds: u32,
    pub octree: Octree,
    pub curved_cure: bool,
    pub max_reconcile: u32,
    pub mend: bool,
    pub points: bool,
}

impl Default for GeneralOptions {
    fn default() -> Self {
        GeneralOptions { max_rounds: crate::MAX_ROUNDS, octree: Octree::Centre, curved_cure: true, max_reconcile: crate::MAX_RECONCILE, mend: true, points: true }
    }
}

/// FEAROUNDHOLE (LEDGER SR1408): where the general road is, as [`mesh_general_watched`] reports it: the round and the
/// step in words ("the surface", "inserting points", "quality", "quadratic nodes").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshProgress {
    pub round: u32,
    pub step: &'static str,
}

/// Mesh `body` by the general road under `field`, `params.h` the far field: [`crate::mesh_general`] is this with
/// `crate::MAX_ROUNDS`; a smaller `max_rounds` reaches `NotConforming` sooner (the termination test).
pub fn mesh_general_rounds(body: &Brep, params: &MeshParams, field: &SizeField, max_rounds: u32, tol: Tol) -> Result<GeneralMesh, Refusal> {
    mesh_general_watched(body, params, field, GeneralOptions { max_rounds, ..GeneralOptions::default() }, tol, &mut |_| true)
}

/// FEAROUNDHOLE (LEDGER SR1408): the general road with its options and a watch asked at each round's start and steps,
/// every 1,024 points inserted and every 1,024 quality candidates; false stops it: `Refusal::Stopped { round }`, every
/// buffer dropped (no thread). A watch that always continues gives the mesh [`mesh_general_rounds`] gives.
pub fn mesh_general_watched(
    body: &Brep,
    params: &MeshParams,
    field: &SizeField,
    opts: GeneralOptions,
    tol: Tol,
    watch: &mut dyn FnMut(MeshProgress) -> bool,
) -> Result<GeneralMesh, Refusal> {
    let start = setup(body, params, field, tol)?;
    Ok(road(body, None, params, start, opts, tol, watch)?.0)
}

/// What the road starts from ([`setup`]): the size field, the face domains, the box.
pub(crate) type Start = (Field3, Vec<surface::FaceDom>, Vec3, Vec3);

/// THE ROAD, [`mesh_general_watched`]'s whole after its set-up; `glue` when `body` is the arena of glued bodies
/// (VOLMESH-BONDED, SR1585: crate::bonded), beside the mesh each element's body then (empty for one body).
pub(crate) fn road(
    body: &Brep,
    glue: Option<&Glue>,
    params: &MeshParams,
    (mut f, doms, lo, hi): Start,
    opts: GeneralOptions,
    tol: Tol,
    watch: &mut dyn FnMut(MeshProgress) -> bool,
) -> Result<(GeneralMesh, Vec<u32>), Refusal> {
    let max_rounds = opts.max_rounds;
    let body_volume = volume_of(body, glue, tol)?;
    let est = estimate(body, glue, &f, lo, hi, body_volume, tol);
    if est > params.max_elements {
        return Err(Refusal::TooLarge { elements: est, budget: params.max_elements });
    }
    let mut log: Vec<(&'static str, u32, f64)> = Vec::new();
    // VOLMESH-FORECAST (SR1542): where the rounds restart, by cell of the far field's size: (rounds, first point, last
    // check, last round). The refusal names the cell the most rounds restarted at.
    let mut places: BTreeMap<[i64; 3], (u32, Vec3, &'static str, u32)> = BTreeMap::new();
    let cell = params.h;
    // VOLMESH-THIN-FILLET (SR1555): the cells (of the far field's size) where an inversion restarted a round.
    let mut inverted_at: BTreeSet<[i64; 3]> = BTreeSet::new();
    fn mark(places: &mut BTreeMap<[i64; 3], (u32, Vec3, &'static str, u32)>, cell: f64, pts: &mut dyn Iterator<Item = Vec3>, why: &'static str, round: u32) {
        let mut seen: BTreeSet<[i64; 3]> = BTreeSet::new();
        for p in pts {
            let k = [libm::floor(p.x / cell) as i64, libm::floor(p.y / cell) as i64, libm::floor(p.z / cell) as i64];
            if seen.insert(k) {
                let e = places.entry(k).or_insert((0, p, why, round));
                e.0 += 1;
                e.2 = why;
                e.3 = round;
            }
        }
    }
    let stuck = |places: &BTreeMap<[i64; 3], (u32, Vec3, &'static str, u32)>, rounds: u32| {
        let best = places.values().max_by(|a, b| a.0.cmp(&b.0).then(a.3.cmp(&b.3)));
        match best {
            Some(&(times, at, check, _)) => Refusal::NotConforming { rounds, at, check, times },
            None => Refusal::NotConforming { rounds, at: lo, check: "conformity", times: 0 },
        }
    };
    for round in 1..=max_rounds {
        if !watch(MeshProgress { round, step: "starting a round" }) {
            return Err(Refusal::Stopped { round });
        }
        match one_round(body, glue, params, &f, &doms, lo, hi, body_volume, round, (opts, &inverted_at, cell), tol, watch)? {
            Round::Done(mut m, region) => {
                m.stats.estimate = est;
                m.log = log;
                return Ok((m, region));
            }
            Round::Walls(src, ws, why) => {
                let least = src.iter().map(|x| x.1).chain(ws.iter().map(|w| w.h)).fold(f64::INFINITY, f64::min);
                log.push((why, (src.len() + ws.len()) as u32, least));
                mark(&mut places, cell, &mut src.iter().map(|x| x.0).chain(ws.iter().map(|w| w.at)), why, round);
                for (p, s) in src {
                    if !(s > tol.lin) {
                        return Err(Refusal::NotConforming { rounds: round, at: p, check: why, times: 1 });
                    }
                    f.add_point(p, s);
                }
                for w in ws {
                    if !(w.h > tol.lin) {
                        return Err(Refusal::NotConforming { rounds: round, at: w.at, check: why, times: 1 });
                    }
                    f.add_wall(body.faces[w.face as usize].surface, w.lo, w.hi, w.h);
                }
            }
            Round::Again(src, why) => {
                log.push((why, src.len() as u32, src.iter().map(|x| x.1).fold(f64::INFINITY, f64::min)));
                // A restart must name somewhere to refine: an empty list would repeat the round unchanged.
                if src.is_empty() {
                    return Err(stuck(&places, round));
                }
                mark(&mut places, cell, &mut src.iter().map(|x| x.0), why, round);
                // VOLMESH-THIN-FILLET (SR1555): where an inversion restarted a round, relax may act in the next ones.
                if why == "inverted" {
                    for &(p, _) in &src {
                        inverted_at.insert(cell_of(p, cell));
                    }
                }
                let mut taken = false;
                for &(p, s) in &src {
                    if !(s > tol.lin) {
                        return Err(Refusal::NotConforming { rounds: round, at: p, check: why, times: 1 });
                    }
                    taken |= f.add_point(p, s);
                }
                // CROSS-SHARP (LEDGER SR1713): where the field already asked every size this restart asks, the next round would be this
                // one again, bit for bit, to the last (a pointed cone: a triangle at its tip, its centre inside the cone, where the
                // field is the finer). Half of what the field asks there, then.
                for &(p, _) in src.iter().filter(|_| !taken) {
                    let s = 0.5 * f.at(p);
                    if s > tol.lin {
                        f.add_point(p, s);
                    }
                }
            }
        }
    }
    Err(stuck(&places, max_rounds))
}

/// The road's set-up, shared by [`mesh_general_watched`], the forecast and the estimate: the parameters, the body read
/// (supported surfaces and curves, face corners, edge dihedrals), the size field and the body's box (its edges sampled).
pub(crate) fn setup(body: &Brep, params: &MeshParams, field: &SizeField, tol: Tol) -> Result<Start, Refusal> {
    let h = params.h;
    if !(h.is_finite() && h > 0.0) {
        return Err(Refusal::BadParam("h"));
    }
    if params.max_elements == 0 {
        return Err(Refusal::BadParam("budget"));
    }
    if !(field.grade.is_finite() && field.grade > 1.0) {
        return Err(Refusal::BadParam("grade"));
    }
    if matches!(field.per_quarter_turn, Some(n) if n < 2) {
        return Err(Refusal::BadParam("per_quarter_turn"));
    }
    if !(h > tol.lin) {
        return Err(Refusal::SizeBelowTol { size: h });
    }
    for fs in &field.faces {
        if fs.h.is_nan() || fs.h == f64::INFINITY {
            return Err(Refusal::BadParam("face size"));
        }
        if !(fs.h > tol.lin) {
            return Err(Refusal::SizeBelowTol { size: fs.h });
        }
    }
    surface::check_body(body, tol)?;
    let f = surface::resolve(body, h, field, tol)?;
    let doms: Vec<_> = (0..body.faces.len()).map(|i| surface::face_dom(body, i, tol)).collect::<Result<_, _>>()?;
    surface::check_corners(body, &doms)?;
    surface::check_edges(body, tol)?;
    let vpos: Vec<Vec3> = body.vertices.iter().map(|v| v.p).collect();
    let (mut lo, mut hi) = bbox(&vpos);
    // VOLMESH-SPHERE (SR1566): a sphere patch's bulge, past its edges.
    for face in &body.faces {
        if let (s @ Surface::Sphere { .. }, Some(uv)) = (face.surface, face.uv) {
            let (a, b) = surface::sphere_box(&s, &uv);
            lo = Vec3::new(lo.x.min(a.x), lo.y.min(a.y), lo.z.min(a.z));
            hi = Vec3::new(hi.x.max(b.x), hi.y.max(b.y), hi.z.max(b.z));
        }
    }
    for e in &body.edges {
        for k in 0..=16 {
            let p = e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / 16.0);
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    Ok((f, doms, lo, hi))
}

/// What the protection check found (module doc step 2): the point sources of the violations at a concave corner and,
/// VOLMESH-THIN (SR1539), the violations between faces sharing no edge per violated face; `why` names the check.
struct Prot {
    again: Vec<(Vec3, f64)>,
    walls: BTreeMap<u32, WallHit>,
    why: &'static str,
}

impl Prot {
    /// The wall sources (one per violated face: its failing triangles' box padded by their longest edge, at the size the
    /// restart rule asks at the least gap).
    fn wall_sources(&self) -> Vec<Wall> {
        self.walls
            .iter()
            .map(|(&face, w)| {
                let pad = Vec3::new(w.l, w.l, w.l);
                Wall { face, lo: w.lo - pad, hi: w.hi + pad, h: (RESTART_GAP * w.gap).clamp(0.05 * w.l, 0.75 * w.l), at: w.at }
            })
            .collect()
    }
    /// The restart this round takes, or None when nothing is violated.
    fn round(self) -> Option<Round> {
        if self.again.is_empty() && self.walls.is_empty() {
            return None;
        }
        if self.walls.is_empty() {
            return Some(Round::Again(self.again, self.why));
        }
        let ws = self.wall_sources();
        Some(Round::Walls(self.again, ws, self.why))
    }
}

/// THE PROTECTION CHECK (module doc step 2), shared by every round and the forecast.
fn protection(body: &Brep, s: &SurfMesh, balls: &[Ball], grid: &BallGrid, lo: Vec3, hi: Vec3, tol: Tol) -> Result<Prot, Refusal> {
    let mut again: Vec<(Vec3, f64)> = Vec::new();
    let mut nv = 0usize;
    // The faces sharing an edge (each face with itself too).
    let mut adj: BTreeSet<(u32, u32)> = BTreeSet::new();
    {
        let mut by_edge: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (fi, _) in body.faces.iter().enumerate() {
            for lp in body.face_loops(fi as u32) {
                for &ce in &body.loops[lp as usize].coedges {
                    by_edge.entry(body.coedges[ce as usize].edge).or_default().push(fi as u32);
                }
            }
        }
        for fs in by_edge.values() {
            for &a in fs {
                for &b in fs {
                    adj.insert((a, b));
                }
            }
        }
    }
    // VOLMESH-THIN (SR1539): the violations between faces sharing no edge, per violated face.
    let mut walls: BTreeMap<u32, WallHit> = BTreeMap::new();
    // The faces each node lies on (a chain node on every face of its edge).
    let mut on: Vec<Vec<u32>> = vec![Vec::new(); s.pos.len()];
    for &(fc, t) in &s.tris {
        for &v in &t {
            if !on[v as usize].contains(&fc) {
                on[v as usize].push(fc);
            }
        }
    }
    for (v, &p) in s.pos.iter().enumerate() {
        for &bi in grid.near(p) {
            let (fc, t) = s.tris[bi as usize];
            // A node of the triangle's own face is the face mesh's business (Ruppert's 2D Delaunay; a cylinder's chord
            // triangles are then held by the tiling check against the 3D Delaunay, step 5).
            if t.contains(&(v as u32)) || on[v].contains(&fc) {
                continue;
            }
            let b = balls[bi as usize];
            if (p - b.c).mag_sq() < b.r2 * (1.0 - 1e-9) {
                // The size that clears it: the triangle's circumradius (at most h / sqrt 3 under Ruppert's size test)
                // under the node's distance to its plane: h = RESTART_GAP x that gap (under sqrt 3, a margin for the
                // grading between sources), between 5 % and 75 % of the triangle's longest edge.
                let (pa, pb, pc) = (s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize]);
                let nrm = (pb - pa).cross(pc - pa);
                let gap = libm::fabs((p - pa).dot(nrm)) / nrm.mag();
                let l = longest(pa, pb, pc);
                nv += 1;
                // VOLMESH-THIN (SR1539): a node of a face sharing no edge with the triangle's face (an opposite wall, a
                // coplanar face across a rib) is a WALL: its gap is the node's distance to the triangle itself (to the
                // plane it reads 0 across a rib's coplanar foot faces). A node of an adjacent face (a concave corner's
                // foot) keeps the two point sources.
                if on[v].iter().all(|&g| !adj.contains(&(g, fc))) {
                    let gap = match geom_core::closest_point_triangle(p, pa, pb, pc, tol) {
                        Ok((q, _)) => (q - p).mag(),
                        Err(_) => gap,
                    };
                    wall_hit(&mut walls, fc, [pa, pb, pc], gap, l, on[v][0], p);
                    continue;
                }
                let h = (RESTART_GAP * gap).clamp(0.05 * l, 0.75 * l);
                again.push(((pa + pb + pc) / 3.0, h));
                again.push((p, h));
            }
        }
    }
    // The same, against whole triangles of faces sharing no edge with the triangle's own face (an opposite wall, a
    // nearby feature): the distance from the ball's centre to the nearest such triangle under the radius.
    let bound: Vec<Ball> = s
        .tris
        .iter()
        .map(|&(_, t)| {
            let (pa, pb, pc) = (s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize]);
            let c = (pa + pb + pc) / 3.0;
            Ball { c, r2: (pa - c).mag_sq().max((pb - c).mag_sq()).max((pc - c).mag_sq()) }
        })
        .collect();
    let tgrid = BallGrid::new(bound, lo, hi);
    for (k, &(fk, t)) in s.tris.iter().enumerate() {
        let b = balls[k];
        let r = libm::sqrt(b.r2);
        for u in tgrid.in_box(b.c - Vec3::new(r, r, r), b.c + Vec3::new(r, r, r)) {
            let (fu, tu) = s.tris[u as usize];
            if fu == fk || adj.contains(&(fu, fk)) {
                continue;
            }
            // ELLIPSE-MESH (LEDGER SR1712): two triangles that share a node are not an opposite wall: two faces may meet in a vertex and
            // no edge (where two rounds meet at a corner, each round and the wall beside the other), and there the gap is 0 at any size.
            // The node check above still holds them.
            if t.iter().any(|v| tu.contains(v)) {
                continue;
            }
            let (qa, qb, qc) = (s.pos[tu[0] as usize], s.pos[tu[1] as usize], s.pos[tu[2] as usize]);
            let Ok((q, _)) = geom_core::closest_point_triangle(b.c, qa, qb, qc, tol) else { continue };
            let gap = (q - b.c).mag();
            if gap < r * (1.0 - 1e-9) {
                let (pa, pb, pc) = (s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize]);
                wall_hit(&mut walls, fk, [pa, pb, pc], gap, longest(pa, pb, pc), fu, q);
            }
        }
    }
    if !again.is_empty() || !walls.is_empty() {
        again.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.y.total_cmp(&b.0.y)).then(a.0.z.total_cmp(&b.0.z)).then(a.1.total_cmp(&b.1)));
        again.dedup_by(|a, b| a.0 == b.0);
        let why = if nv > 0 { "protection vertex" } else { "protection wall" };
        if walls.is_empty() {
            return Ok(Prot { again, walls, why });
        }
        return Ok(Prot { again, walls, why });
    }
    Ok(Prot { again, walls, why: "" })
}

#[allow(clippy::too_many_arguments)]
fn one_round(
    body: &Brep,
    glue: Option<&Glue>,
    params: &MeshParams,
    f: &Field3,
    doms: &[surface::FaceDom],
    lo: Vec3,
    hi: Vec3,
    body_volume: f64,
    round: u32,
    (GeneralOptions { octree, curved_cure: cure, max_reconcile, mend: mending, points, .. }, inverted_at, cell): (GeneralOptions, &BTreeSet<[i64; 3]>, f64),
    tol: Tol,
    watch: &mut dyn FnMut(MeshProgress) -> bool,
) -> Result<Round, Refusal> {
    let mut ask = |step: &'static str| if watch(MeshProgress { round, step }) { Ok(()) } else { Err(Refusal::Stopped { round }) };
    let max = params.max_elements;
    let cap = usize::try_from(max.saturating_mul(4).saturating_add(4096)).unwrap_or(usize::MAX);
    // 1. The surface.
    let mut s = surface::mesh_surface(body, doms, f, max, max_reconcile, round, tol)?;
    ask("the surface")?;
    // 2. Protection.
    let balls: Vec<Ball> = s.tris.iter().map(|&(_, t)| tri_ball(s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize])).collect();
    let grid = BallGrid::new(balls.clone(), lo, hi);
    if let Some(r) = protection(body, &s, &balls, &grid, lo, hi, tol)?.round() {
        return Ok(r);
    }
    // The tiling check's restarts (step 5).
    let mut again: Vec<(Vec3, f64)> = Vec::new();
    // 3. Interior points; 4. Delaunay.
    let inner = interior(body, glue, f, &grid, lo, hi, cap, octree, tol)?;
    let mut d = Del::new(lo, hi, cap)?;
    for (k, &p) in s.pos.iter().enumerate() {
        if k % 1024 == 0 {
            ask("inserting points")?;
        }
        match d.insert(p)? {
            Insert::New(id) if id == k as u32 + 4 => {}
            Insert::Full => return Err(Refusal::TooLarge { elements: d.live as u64, budget: max }),
            _ => return Err(Refusal::Undecidable),
        }
    }
    let mut interior_points = 0u32;
    for (k, &p) in inner.iter().enumerate() {
        if k % 1024 == 0 {
            ask("inserting points")?;
        }
        match d.insert(p)? {
            Insert::New(_) => interior_points += 1,
            Insert::Duplicate(_) | Insert::Blocked => {}
            Insert::Full => return Err(Refusal::TooLarge { elements: d.live as u64, budget: max }),
        }
    }
    // 5. Conformity by tie groups.
    let faces = d.faces();
    let gid = |v: u32| v + 4;
    let mut surf: BTreeMap<[u32; 3], u32> = BTreeMap::new();
    let mut untiled: Vec<usize> = Vec::new();
    for g in tie_groups(&s)? {
        let face = s.tris[g[0]].0;
        let mut verts: Vec<u32> = g.iter().flat_map(|&k| s.tris[k].1).collect();
        verts.sort_unstable();
        verts.dedup();
        let area: f64 = g.iter().map(|&k| {
            let t = s.tris[k].1;
            area3(s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize])
        }).sum();
        let mut found: Vec<[u32; 3]> = Vec::new();
        if g.len() == 1 {
            let mut key = s.tris[g[0]].1.map(gid);
            key.sort_unstable();
            if faces.contains_key(&key) {
                found.push(key);
            }
        } else if verts.len() <= 40 {
            for i in 0..verts.len() {
                for j in i + 1..verts.len() {
                    for k in j + 1..verts.len() {
                        let key = [gid(verts[i]), gid(verts[j]), gid(verts[k])];
                        if faces.contains_key(&key) {
                            found.push(key);
                        }
                    }
                }
            }
        }
        let got: f64 = found.iter().map(|k| area3(d.pts[k[0] as usize], d.pts[k[1] as usize], d.pts[k[2] as usize])).sum();
        if libm::fabs(got - area) > 1e-9 * area {
            if g.len() == 1 {
                untiled.push(g[0]);
                continue;
            }
            let t = s.tris[g[0]].1;
            let (pa, pb, pc) = (s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize]);
            again.push(((pa + pb + pc) / 3.0, 0.5 * longest(pa, pb, pc)));
            continue;
        }
        for key in found {
            surf.insert(key, face);
        }
    }
    // MESH-QUADRIC (SR1522): THE NEAR TIE. Two untiled triangles of one face across an edge whose apexes each lie on the
    // other's equatorial ball to rounding (|d^2 / r^2 - 1| <= NEAR_TIE) are four points cocircular in exact arithmetic
    // and not in floating point (chain nodes on one circle, a graded grid's near-rectangle): the face's 2D CDT and
    // del3's exact insphere then choose different diagonals. When BOTH triangles of the other diagonal are Delaunay
    // faces, they are the face's surface triangles (the tie group's rule: the group tiled by Delaunay faces among its own
    // nodes). Measured: the stepped shaft's bottom disc and its r 8 wall beside the fillet restarted for tiling every
    // round at 4 pieces per quarter turn, each untiled triangle with one such node at 1 - 4e-15 of its ball. Every other
    // untiled triangle restarts the round as before. SCOPED to a body with a cone or torus face, so every plane / cylinder
    // mesh is the one it was, bit for bit (the seat's condition); applied to every body it moves three of tests/quadric.rs's
    // eleven pinned meshes (the plate minus r 5 at 4 pieces per quarter turn 10,101 -> 9,290 tetrahedra, the plate at 8,
    // the round pocket), each by a tiling restart it no longer needs: owed VOLMESH-NEAR-TIE for the seat to rule.
    // ELLIPSE-MESH (SR1712): and to a body two of whose cylinders meet on an ellipse (`SurfMesh::ties`): a block with its top rounded r 2, 4 a
    // quarter turn, takes 10 rounds without it and 1 with.
    let quadric = s.ties || body.faces.iter().any(|f| matches!(f.surface, Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. }));
    let mut taken = vec![!quadric; s.tris.len()];
    let near = |a: u32, b: u32, c: u32, x: u32| {
        let bl = tri_ball(s.pos[a as usize], s.pos[b as usize], s.pos[c as usize]);
        libm::fabs((s.pos[x as usize] - bl.c).mag_sq() / bl.r2 - 1.0) <= NEAR_TIE
    };
    for &k1 in &untiled {
        for &k2 in &untiled {
            if k1 >= k2 || taken[k1] || taken[k2] || s.tris[k1].0 != s.tris[k2].0 {
                continue;
            }
            let (t1, t2) = (s.tris[k1].1, s.tris[k2].1);
            let shared: Vec<u32> = t1.iter().copied().filter(|x| t2.contains(x)).collect();
            if shared.len() != 2 {
                continue;
            }
            let (a, b) = (shared[0], shared[1]);
            let c = t1.iter().copied().find(|x| !shared.contains(x)).ok_or(Refusal::Undecidable)?;
            let e = t2.iter().copied().find(|x| !shared.contains(x)).ok_or(Refusal::Undecidable)?;
            if !(near(a, b, c, e) && near(a, b, e, c)) {
                continue;
            }
            let key = |x: u32, y: u32, z: u32| {
                let mut k = [gid(x), gid(y), gid(z)];
                k.sort_unstable();
                k
            };
            let (n1, n2) = (key(a, c, e), key(b, c, e));
            if faces.contains_key(&n1) && faces.contains_key(&n2) {
                surf.insert(n1, s.tris[k1].0);
                surf.insert(n2, s.tris[k1].0);
                taken[k1] = true;
                taken[k2] = true;
            }
        }
    }
    for &k in &untiled {
        if !taken[k] || !quadric {
            let t = s.tris[k].1;
            let (pa, pb, pc) = (s.pos[t[0] as usize], s.pos[t[1] as usize], s.pos[t[2] as usize]);
            again.push(((pa + pb + pc) / 3.0, 0.5 * longest(pa, pb, pc)));
        }
    }
    if !again.is_empty() {
        return Ok(Round::Again(again, "tiling"));
    }
    // 6. Parity.
    // VOLMESH-BONDED (SR1585): of glued bodies, each element's body in place of in / out.
    let mut region = match glue {
        None => Vec::new(),
        Some(g) => g.regions(&d, &surf, &faces, tol)?,
    };
    let mut inside: Vec<bool> = match glue {
        None => parity(&d, &surf, &faces)?,
        Some(_) => region.iter().map(|&r| r > 0).collect(),
    };
    // 7. Quality.
    let pts4 = |d: &Del, t: u32| d.tv[t as usize].map(|v| d.pts[v as usize]);
    let bad = |q: (f64, f64, f64)| q.0 > RADIUS_EDGE || q.1 < QUALITY_DIHEDRAL_DEG;
    let mut queue: VecDeque<u32> = d.tets().filter(|&t| inside[t as usize]).collect();
    let bad_before = queue.iter().filter(|&&t| bad(quality(pts4(&d, t)))).count() as u32;
    let mut inserted = 0u32;
    let mut asked = 0usize;
    while let Some(t) = queue.pop_front() {
        asked += 1;
        if asked % 1024 == 0 {
            ask("quality")?;
        }
        if !d.alive[t as usize] || !inside[t as usize] || !bad(quality(pts4(&d, t))) {
            continue;
        }
        let c = d.circumcentre(t);
        if !c.is_finite() {
            continue;
        }
        let Ok(tc) = d.locate(c) else { continue };
        // VOLMESH-BONDED (SR1585): the other side of a shared face is outside to this element too (a point put there cures
        // nothing here and starts a run of insertions that does not end: three glued layers at h 1).
        if !inside[tc as usize] || glue.is_some() && region[tc as usize] != region[t as usize] {
            continue;
        }
        // Never a point next to an existing one: a tenth of the bad element's shortest edge from every vertex of the
        // element it lands in.
        let p4 = pts4(&d, t);
        let mut lmin = f64::INFINITY;
        for &(i, j) in &TET_EDGES {
            lmin = lmin.min((p4[i] - p4[j]).mag());
        }
        if d.tv[tc as usize].iter().any(|&v| (d.pts[v as usize] - c).mag() < 0.1 * lmin) {
            continue;
        }
        let own = region.get(tc as usize).copied();
        match d.insert_constrained(c, &surf)? {
            Insert::New(_) => {
                inserted += 1;
                if inside.len() < d.tv.len() {
                    inside.resize(d.tv.len(), false);
                }
                // The cavity never crosses a surface face, so every new element is in the body the point was put in.
                if let Some(r) = own {
                    region.resize(d.tv.len(), 0);
                    d.fresh.iter().for_each(|&nt| region[nt as usize] = r);
                }
                for &nt in &d.fresh {
                    inside[nt as usize] = true;
                    queue.push_back(nt);
                }
            }
            Insert::Duplicate(_) | Insert::Blocked => {}
            Insert::Full => return Err(Refusal::TooLarge { elements: d.live as u64, budget: max }),
        }
    }
    let ins: Vec<u32> = d.tets().filter(|&t| inside[t as usize]).collect();
    // 7b. Sliver relocation (module doc step 7): only interior points move; the topology is kept.
    let smoothed = relocate(&mut d, &ins, 4 + s.pos.len() as u32)?;
    // 7c. Sliver peeling: a chord sliver on a curved face leaves the inside.
    let (peeled, flaps) = peel(body, glue, &s, &d, &mut region, &mut inside, &mut surf, 4 + s.pos.len() as u32, cure)?;
    let peeled_inverted = flaps.len() as u32;
    let mut ins: Vec<u32> = d.tets().filter(|&t| inside[t as usize]).collect();
    // Surface edges -> their face (the face mesh the triangle came from).
    let mut sedge: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for (key, &face) in &surf {
        for (a, b) in [(key[0], key[1]), (key[1], key[2]), (key[0], key[2])] {
            sedge.insert((a, b), face);
        }
    }
    // 7d. Untangling: a curved element inverted by its surface mid nodes moves its interior vertices.
    let first_free = 4 + s.pos.len() as u32;
    let untangled = untangle(body, &s, &mut d, &ins, &sedge, first_free)?;
    // 7e. Mending: a valid element still too flat or folded (SR1618, SR1619).
    let (mut folded, mut mended, mut put, mut put_elements) = (0, 0, 0, 0);
    if mending {
        folded = peel_folded(body, glue, &s, &d, &mut inside, &mut surf, &mut sedge, first_free);
        ins.retain(|&t| inside[t as usize]);
        // 7f. A point under what nothing free can raise, and again round what mending leaves (SEAM-FLAP, SR1672).
        for call in 0..5 {
            if points {
                let more = under(body, glue, &s, &mut d, &mut region, &mut inside, &surf, &sedge, first_free, call > 0)?;
                if more == 0 && call > 0 {
                    break;
                }
                let had = ins.len();
                ins = d.tets().filter(|&t| inside[t as usize]).collect();
                put += more;
                put_elements += ins.len() as i32 - had as i32;
            }
            mended += mend(body, &s, &mut d, &ins, &sedge, first_free)?;
            if !points {
                break;
            }
        }
    }
    if ins.len() as u64 > max {
        return Err(Refusal::TooLarge { elements: ins.len() as u64, budget: max });
    }
    let (mut bad_after, mut dmin, mut dmax, worst) = angles(&d, &ins);
    // Every surface face must still be a Delaunay face (the protected insertions keep it): checked.
    let faces = d.faces();
    for key in surf.keys() {
        if !faces.contains_key(key) {
            return Err(Refusal::Undecidable);
        }
    }
    if worst.0 < MIN_GENERAL_DIHEDRAL_DEG {
        // A sliver the sliver step could not lift (its corners pinned by the surface it hugs): the field is refined at
        // every such element (half its longest edge) and the round restarts; at MAX_ROUNDS it is refused by name.
        if round >= crate::MAX_ROUNDS {
            let p = pts4(&d, ins[worst.1]);
            return Err(Refusal::Aspect { element: worst.1 as u32, degrees: worst.0, centroid: (p[0] + p[1] + p[2] + p[3]) / 4.0 });
        }
        let mut src = Vec::new();
        for &t in &ins {
            let p = pts4(&d, t);
            if quality(p).1 < MIN_GENERAL_DIHEDRAL_DEG {
                let h = longest(p[0], p[1], p[2]).max(longest(p[0], p[1], p[3]));
                src.push(((p[0] + p[1] + p[2] + p[3]) / 4.0, 0.5 * h));
            }
        }
        return Ok(Round::Again(src, "sliver"));
    }
    // 8. T10 and names.
    let mut cmap: BTreeMap<u32, u32> = BTreeMap::new();
    let mut nodes: Vec<Vec3> = Vec::new();
    for &t in &ins {
        for &v in &d.tv[t as usize] {
            cmap.entry(v).or_insert_with(|| {
                nodes.push(d.pts[v as usize]);
                (nodes.len() - 1) as u32
            });
        }
    }
    let corners = nodes.len() as u32;
    let mut mids: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut tets: Vec<[u32; 10]> = Vec::with_capacity(ins.len());
    let mut vols: Vec<f64> = Vec::with_capacity(ins.len());
    let mut vlin = 0.0;
    let mut inverted: Vec<(Vec3, f64)> = Vec::new();
    // VOLMESH-THIN-FILLET (SR1555): each mid node's local radius, and the elements still inverted after untangle.
    let mut rad: BTreeMap<u32, f64> = BTreeMap::new();
    let mut bad: Vec<usize> = Vec::new();
    let mut bad_src: Vec<(Vec3, f64)> = Vec::new();
    ask("quadratic nodes")?;
    for (e, &t) in ins.iter().enumerate() {
        let v = d.tv[t as usize];
        let mut tt = [0u32; 10];
        for i in 0..4 {
            tt[i] = cmap[&v[i]];
        }
        for (slot, &(i, j)) in TET_EDGES.iter().enumerate() {
            let key = (v[i].min(v[j]), v[i].max(v[j]));
            let id = match mids.get(&key) {
                Some(&id) => id,
                None => {
                    let p = mid_node(body, &s, &d, &sedge, key);
                    nodes.push(p);
                    let id = (nodes.len() - 1) as u32;
                    mids.insert(key, id);
                    rad.insert(id, local_radius(body, &s, &sedge, key, p));
                    id
                }
            };
            tt[4 + slot] = id;
        }
        let x: [Vec3; 10] = core::array::from_fn(|k| nodes[tt[k] as usize]);
        match t10_check(e as u32, &x) {
            Ok(vol) => vols.push(vol),
            Err(_) => {
                bad.push(e);
                let c = (x[0] + x[1] + x[2] + x[3]) / 4.0;
                bad_src.push((c, 0.5 * longest(x[0], x[1], x[2]).max(longest(x[0], x[1], x[3]))));
                vols.push(0.0);
            }
        }
        vlin += (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0])) / 6.0;
        tets.push(tt);
    }
    // VOLMESH-THIN-FILLET (SR1555): RELAX, after peel and untangle: an element still inverted has its curved mid nodes moved
    // toward their chords by the least fraction that makes it valid (curved::relax), every element sharing a moved node
    // checked again, to a fixed point; a move past RELAX_MAX_SHARE of the local radius is not taken. What stays inverted
    // becomes a source (half its longest edge), every one, and the round restarts; at the last round it is refused by
    // name: MidNodeMove when a move past the share was what it needed, else ElementInverted.
    let mut moved: BTreeMap<u32, (Vec3, f64)> = BTreeMap::new();
    let mut refused: Option<(Vec3, f64, f64)> = None;
    if !bad.is_empty() {
        let mut users: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for (e, tt) in tets.iter().enumerate() {
            for &n in &tt[4..] {
                users.entry(n).or_default().push(e);
            }
        }
        let mut affected: BTreeSet<usize> = bad.iter().copied().collect();
        let mut todo = if cure { bad.clone() } else { Vec::new() };
        for _pass in 0..8 {
            if todo.is_empty() {
                break;
            }
            let mut next: BTreeSet<usize> = BTreeSet::new();
            for &e in &todo {
                // Restarts first: relax acts only where an inversion already restarted an earlier round (the walk SR1554
                // measured, round after round at one place); a body one restart settles keeps that road's mesh.
                let c = (0..4).fold(Vec3::ZERO, |a, k| a + nodes[tets[e][k] as usize]) / 4.0;
                if !recurs(inverted_at, c, cell) {
                    continue;
                }
                match relax(&mut nodes, &tets[e], &mut moved, &rad, if mending { crate::MIN_SCALED_JACOBIAN } else { 0.0 }) {
                    Ok(ns) => {
                        for n in ns {
                            next.extend(users[&n].iter().copied());
                        }
                    }
                    Err(r) => {
                        refused.get_or_insert(r);
                    }
                }
            }
            affected.extend(next.iter().copied());
            let xs = |u: usize| -> [Vec3; 10] { core::array::from_fn(|k| nodes[tets[u][k] as usize]) };
            todo = next.into_iter().filter(|&u| t10_check(u as u32, &xs(u)).is_err()).collect();
            if todo.is_empty() {
                break;
            }
        }
        for &e in &affected {
            let x: [Vec3; 10] = core::array::from_fn(|k| nodes[tets[e][k] as usize]);
            match t10_check(e as u32, &x) {
                Ok(vol) => vols[e] = vol,
                Err(_) => {
                    if round >= crate::MAX_ROUNDS {
                        return Err(match refused {
                            Some((at, off, radius)) => Refusal::MidNodeMove { at, off, radius },
                            None => Refusal::ElementInverted { element: e as u32 },
                        });
                    }
                    inverted.push((x[0], 0.0));
                }
            }
        }
    }
    // ALL OR NOTHING (SR1555): a round the cure does not complete restarts with exactly the sources the road before it
    // adds (each flap peeled for its inversion and each element inverted after untangle, at half its longest edge), so a
    // cure that does not finish a round leaves no trace on the rounds after it.
    if !inverted.is_empty() {
        inverted = flaps.iter().chain(bad_src.iter()).copied().collect();
    }
    if !inverted.is_empty() {
        return Ok(Round::Again(inverted, "inverted"));
    }
    // 8b. EASE (SR1714): the round is done; what is still under a floor, its mid nodes where relax left them, has its neighbours make room.
    // Where relax could only make an element valid, from there it may reach its floor (`relax_on`), and the neighbours are asked once more.
    let mut eased = 0;
    for _pass in 0..if mending { 2 } else { 0 } {
        s.relaxed = mids.iter().filter(|(_, id)| moved.contains_key(id)).map(|(&key, &id)| (key, nodes[id as usize])).collect();
        eased += ease(body, &s, &mut d, &ins, &sedge, first_free)?;
        if eased == 0 {
            break;
        }
        cmap.iter().for_each(|(&v, &n)| nodes[n as usize] = d.pts[v as usize]);
        mids.iter().for_each(|(&key, &id)| nodes[id as usize] = mid_node(body, &s, &d, &sedge, key));
        if !relax_on(&mut nodes, &tets, &mut moved, &rad) {
            break;
        }
    }
    if eased > 0 {
        mended += eased;
        vlin = 0.0;
        for (e, tt) in tets.iter().enumerate() {
            let x: [Vec3; 10] = core::array::from_fn(|k| nodes[tt[k] as usize]);
            vols[e] = t10_check(e as u32, &x)?;
            vlin += (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0])) / 6.0;
        }
        (bad_after, dmin, dmax, _) = angles(&d, &ins);
    }
    // Folded still, its four corners on the surface (one element right across a cone just under its tip): too large for the place, and the
    // round is asked again at half its size there. Only where near ties are taken (`SurfMesh::ties`), and not without end.
    if mending && s.ties && round < 12 {
        let x = |tt: &[u32; 10]| -> [Vec3; 10] { core::array::from_fn(|k| nodes[tt[k] as usize]) };
        let src: Vec<(Vec3, f64)> = tets.iter().map(x).filter(|x| t10_scaled_jacobian(x) < crate::MIN_SCALED_JACOBIAN).map(|x| ((x[0] + x[1] + x[2] + x[3]) / 4.0, 0.5 * longest(x[0], x[1], x[2]).max(longest(x[0], x[1], x[3])))).collect();
        if !src.is_empty() {
            return Ok(Round::Again(src, "folded"));
        }
    }
    // VOLMESH-LIP (SR1565): a surface settled by freezing its chains is held to the band, never passed below it.
    if s.withheld > 0 && dmin < crate::BAND_DIHEDRAL_DEG {
        let p = pts4(&d, ins[worst.1]);
        return Err(Refusal::FrozenBand { withheld: s.withheld, degrees: dmin, at: (p[0] + p[1] + p[2] + p[3]) / 4.0 });
    }
    let elem: BTreeMap<u32, u32> = ins.iter().enumerate().map(|(e, &t)| (t, e as u32)).collect();
    let mut boundary = Vec::with_capacity(surf.len());
    for (tri, (key, &face)) in surf.iter().enumerate() {
        let ts = faces[key];
        let tin = if inside[ts[0] as usize] { ts[0] } else { ts[1] };
        let k = *d.tv[tin as usize].iter().find(|v| !key.contains(v)).ok_or(Refusal::Undecidable)?;
        let (mut a, mut b, c) = (key[0], key[1], key[2]);
        let x = |v: u32| d.pts[v as usize];
        match orient3d(x(a), x(b), x(c), x(k)) {
            Predicate::Positive => {}
            Predicate::Negative => core::mem::swap(&mut a, &mut b),
            _ => return Err(Refusal::Undecidable),
        }
        let m = |p: u32, q: u32| mids[&(p.min(q), p.max(q))];
        let six = [cmap[&a], cmap[&b], cmap[&c], m(a, b), m(b, c), m(c, a)];
        let bf = &body.faces[face as usize];
        // A moved mid node (SR1555) sits off its face by its stated move, never more.
        let allowed = |n: u32| moved.get(&n).map(|&(p, _)| (nodes[n as usize] - p).mag()).unwrap_or(0.0) + tol.lin;
        if six.iter().any(|&n| !(bf.surface.distance(nodes[n as usize]) <= allowed(n))) {
            return Err(Refusal::Untagged { triangle: tri as u32 });
        }
        boundary.push(BoundaryTri { nodes: six, element: elem[&tin], face: bf.id, src: None });
    }
    let off: Vec<crate::OffSurface> = moved.iter().map(|(&node, &(p, radius))| crate::OffSurface { node, off: (nodes[node as usize] - p).mag(), radius }).collect();
    let (relax_max, relax_share) = off.iter().fold((0.0f64, 0.0f64), |(m, s), o| (m.max(o.off), s.max(o.off / o.radius)));
    let relaxed = off.len() as u32;
    let mesh = VolMesh { nodes, corners, tets, boundary, body: body.clone(), moved: off };
    let stats = GeneralStats {
        nodes: mesh.nodes.len() as u32,
        corners,
        elements: mesh.tets.len() as u32,
        boundary: mesh.boundary.len() as u32,
        min_angle_2d_deg: s.min_angle,
        min_dihedral_deg: dmin,
        max_dihedral_deg: dmax,
        volume: vols.iter().sum(),
        volume_linear: vlin,
        body_volume,
        rounds: round,
        reconcile: s.reconcile,
        frozen: s.withheld,
        surface_nodes: s.pos.len() as u32,
        interior_points,
        quality_inserted: inserted,
        relocated: smoothed,
        untangled,
        mended,
        put,
        put_elements,
        peeled: peeled + folded,
        peeled_inverted,
        relaxed,
        relax_max,
        relax_share,
        bad_before,
        bad_after,
        estimate: 0,
    };
    let region = ins.iter().filter_map(|&t| region.get(t as usize).copied()).collect();
    Ok(Round::Done(GeneralMesh { mesh, stats, log: Vec::new() }, region))
}

/// The elements still bad, the least and the greatest dihedral angle (degrees), and the least one's (angle, place in `ins`).
fn angles(d: &Del, ins: &[u32]) -> (u32, f64, f64, (f64, usize)) {
    let (mut bad_after, mut dmin, mut dmax, mut worst) = (0, 180.0f64, 0.0f64, (180.0f64, 0));
    for (e, &t) in ins.iter().enumerate() {
        let qy = quality(d.tv[t as usize].map(|v| d.pts[v as usize]));
        if qy.0 > RADIUS_EDGE || qy.1 < QUALITY_DIHEDRAL_DEG {
            bad_after += 1;
        }
        dmin = dmin.min(qy.1);
        dmax = dmax.max(qy.2);
        if qy.1 < worst.0 {
            worst = (qy.1, e);
        }
    }
    (bad_after, dmin, dmax, worst)
}

/// THE SLIVER STEP: optimisation-based relocation of free vertices (Freitag & Ollivier-Gooch, IJNME 40 (1997)
/// 3979-4002, recalled): for each inside tetrahedron whose smallest dihedral is under QUALITY_DIHEDRAL_DEG, each of its
/// INTERIOR vertices (never a surface node: the surface and the conformity stay exact) is moved to the best of 26
/// directions x 4 step lengths (a quarter to 1/64 of its mean incident edge) when that raises the smallest dihedral
/// over its incident tetrahedra and keeps every one of them positive by exact orient3d; 8 sweeps at most. The topology
/// is unchanged, so the tetrahedralization stays a tetrahedralization of the same domain (no longer Delaunay, which
/// nothing after this step reads). Returns the moves made.
fn relocate(d: &mut Del, ins: &[u32], first_free: u32) -> Result<u32, Refusal> {
    let star = stars(d, ins, first_free);
    let worst_of = |d: &Del, ts: &[u32]| -> f64 {
        ts.iter().map(|&t| quality(d.tv[t as usize].map(|v| d.pts[v as usize])).1).fold(180.0, f64::min)
    };
    let mut moves = 0u32;
    for _sweep in 0..8 {
        let mut changed = false;
        let bad: Vec<u32> = ins.iter().copied().filter(|&t| quality(d.tv[t as usize].map(|v| d.pts[v as usize])).1 < QUALITY_DIHEDRAL_DEG).collect();
        for t in bad {
            for v in d.tv[t as usize] {
                let Some(ts) = star.get(&v) else { continue };
                let x0 = d.pts[v as usize];
                let best = climb(d, ts, v, x0, &|d| worst_of(d, ts), &|d| positive(d, ts))?;
                if best.1 != x0 {
                    moves += 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    Ok(moves)
}

/// THE CHORD SLIVER (sliver step, second half): an inside tetrahedron under QUALITY_DIHEDRAL_DEG whose four corners
/// are surface nodes of ONE curved (cylinder) face and two of whose faces are that face's surface triangles lies in the
/// band between the cylinder and its chords (a quad of four cylinder nodes, both diagonals). It is peeled: it leaves the
/// inside, and its other two faces (the quad's other diagonal, both inside-adjacent) become that face's surface
/// triangles. Every node stays ON the cylinder, the Name is the same face's, the mesh volume moves by the sliver's own
/// (inside the chord band); repeated while one is found. VOLMESH-THIN-FILLET (SR1555): a flap of the same shape over
/// the dihedral bound is peeled too when its T10, with its mid nodes on the surface, is inverted (the flaps on a concave
/// fillet untangle cannot reach: it has no interior vertex). Returns (the count, of which taken for the inversion).
fn peel(body: &Brep, glue: Option<&Glue>, s: &SurfMesh, d: &Del, region: &mut [u32], inside: &mut [bool], surf: &mut BTreeMap<[u32; 3], u32>, first_free: u32, cure: bool) -> Result<(u32, Vec<(Vec3, f64)>), Refusal> {
    let faces = d.faces();
    let mut count = 0u32;
    // SR1555: each flap peeled for its inversion, as the source the round's restart would have added for it.
    let mut for_inversion: Vec<(Vec3, f64)> = Vec::new();
    loop {
        let mut done = true;
        for t in d.tets() {
            if !inside[t as usize] {
                continue;
            }
            let v = d.tv[t as usize];
            if v.iter().any(|&x| x < 4 || x >= first_free) {
                continue;
            }
            let low = quality(v.map(|x| d.pts[x as usize])).1 < QUALITY_DIHEDRAL_DEG;
            if !low && !cure {
                continue;
            }
            let Some((on, others, face)) = flap(body, s, surf, v) else { continue };
            // VOLMESH-BONDED (SR1585): on a face two bodies share it is not peeled but handed to the body whose space it is
            // really in (the chord band lies inside the cylinder): one way only, so the loop ends.
            let to = match glue {
                Some(g) if g.shared(face) => match g.owner(face, region[t as usize], v.map(|x| d.pts[x as usize])) {
                    Some(r) => Some(r),
                    None => continue,
                },
                _ => None,
            };
            // SR1555: over the dihedral bound, only a flap its own surface mid nodes invert.
            if !low {
                let mut se: BTreeMap<(u32, u32), u32> = BTreeMap::new();
                for k in on {
                    for (a, b) in [(k[0], k[1]), (k[1], k[2]), (k[0], k[2])] {
                        se.insert((a, b), face);
                    }
                }
                let mut x = [Vec3::ZERO; 10];
                for i in 0..4 {
                    x[i] = d.pts[v[i] as usize];
                }
                for (slot, &(i, j)) in TET_EDGES.iter().enumerate() {
                    x[4 + slot] = mid_node(body, s, d, &se, (v[i].min(v[j]), v[i].max(v[j])));
                }
                if t10_scaled_jacobian(&x) > 0.0 {
                    continue;
                }
            }
            // The other two faces must each border an inside tetrahedron (they become the boundary).
            let ok = others.iter().all(|k| {
                faces.get(k).is_some_and(|ts| {
                    let n = if ts[0] == t { ts[1] } else { ts[0] };
                    n != NONE && inside[n as usize]
                })
            });
            if !ok {
                continue;
            }
            match to {
                Some(r) => region[t as usize] = r,
                None => inside[t as usize] = false,
            }
            for k in on {
                surf.remove(&k);
            }
            for k in others {
                surf.insert(k, face);
            }
            count += 1;
            if !low {
                let p = v.map(|q| d.pts[q as usize]);
                for_inversion.push(((p[0] + p[1] + p[2] + p[3]) / 4.0, 0.5 * longest(p[0], p[1], p[2]).max(longest(p[0], p[1], p[3]))));
            }
            done = false;
        }
        if done || count > 1_000_000 {
            return Ok((count, for_inversion));
        }
    }
}

/// A chord flap: a tetrahedron `v` two of whose faces are surface triangles of ONE curved face (a plane has no chord band):
/// (those two, the other two, that face). SR1619: not one whose two surface triangles meet on a brep edge (a cylinder's
/// seam): peeled, that edge would lose a piece of its chain.
fn flap(body: &Brep, s: &SurfMesh, surf: &BTreeMap<[u32; 3], u32>, v: [u32; 4]) -> Option<([[u32; 3]; 2], [[u32; 3]; 2], u32)> {
    let (mut on, mut others) = (Vec::new(), Vec::new());
    for i in 0..4 {
        let mut k = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
        k.sort_unstable();
        match surf.get(&k) {
            Some(&f) => on.push((k, f)),
            None => others.push(k),
        }
    }
    if on.len() != 2 || on[0].1 != on[1].1 || matches!(body.faces[on[0].1 as usize].surface, Surface::Plane { .. }) {
        return None;
    }
    let e: Vec<u32> = on[0].0.iter().copied().filter(|x| on[1].0.contains(x)).collect();
    if s.segs.contains_key(&(e[0].min(e[1]) - 4, e[0].max(e[1]) - 4)) {
        return None;
    }
    Some(([on[0].0, on[1].0], [others[0], others[1]], on[0].1))
}

// VOLMESH-THIN-FILLET (SR1555): the curved half lives in general_curved.rs (a pure move under the file cap).
#[path = "general_curved.rs"]
mod curved;
// FORECAST-LOW-BOUND (LEDGER SR1617): the estimate and the forecast live in forecast.rs (moved under the file cap).
#[path = "forecast.rs"]
mod forecast_mod;
pub(crate) use forecast_mod::{estimate_of, forecast, forecast_on};
use forecast_mod::estimate;
use curved::{climb, ease, local_radius, mend, mid_node, peel_folded, positive, relax, relax_on, stars, under, untangle};

/// VOLMESH-THIN-FILLET (SR1555): the cell of the far field's size a point is in.
fn cell_of(p: Vec3, cell: f64) -> [i64; 3] {
    [libm::floor(p.x / cell) as i64, libm::floor(p.y / cell) as i64, libm::floor(p.z / cell) as i64]
}

/// VOLMESH-THIN-FILLET (SR1555): whether `p`'s cell or one beside it is where an inversion already restarted a round.
fn recurs(at: &BTreeSet<[i64; 3]>, p: Vec3, cell: f64) -> bool {
    let k = cell_of(p, cell);
    (-1..=1).any(|i| (-1..=1).any(|j| (-1..=1).any(|l| at.contains(&[k[0] + i, k[1] + j, k[2] + l]))))
}
