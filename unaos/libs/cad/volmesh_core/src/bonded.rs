//! CHARTER: Vug (CODEX §2, 3D) — shared-core: BODIES GLUED WHERE THEY TOUCH, meshed as one (VOLMESH-BONDED, LEDGER SR1585).
//!
//! WHY ONE MESH. Bodies meshed one at a time do not agree on the face they share: two 10 x 10 x 25 bars end to end at h 4
//! have 6 of 30 triangles in common, a pin in a plate 0 of 100 (measured before this was designed). So the bodies are
//! glued into ONE arena first, a shared face kept once, and the general road (general.rs) runs on it: one surface mesh,
//! one Delaunay tetrahedralization. The shared face then has one triangulation by construction, and no tie constraint
//! exists.
//!
//! THE GLUE ([`Glue::new`]): vertices within `Tol.lin` are one; edges with the same ends and the same middle are one;
//! two faces of the same surface with the same edges are one, its two sides the two bodies. What does not fit is refused by
//! name before any mesh ([`BondRefusal`]): bodies that overlap (brep_core's intersection has a volume), faces that touch on
//! only part of one, round faces whose circles start at different angles, bodies no shared face joins.
//!
//! THE ROAD differs from one body's in these places only, each behind `Option<&Glue>` (None: every bit as before):
//! `where_in` (inside is inside ANY body), [`Glue::regions`] in place of the parity flood (each piece the surface closes
//! off is one body, and the two sides of every surface face are the two that face says), a new element of the quality pass
//! takes the region of the one it was put in, and a sliver on a SHARED curved face, which has no outside to be peeled into,
//! is handed to the body whose space it is really in ([`Glue::owner`]: the band between a cylinder and its chords is inside
//! the cylinder), its other two faces becoming the shared ones, as a peel does.
//!
//! OUT ([`BondedMesh`]): per body its own [`VolMesh`] with its own face Ids and its whole boundary, shared faces included,
//! and the number of each of its nodes in the whole.

use crate::del3::{Del, NONE};
use crate::general::{self, GeneralOptions, MeshProgress};
use crate::{BoundaryTri, GeneralMesh, GeneralStats, MeshParams, OffSurface, Refusal, SizeField, VolMesh};
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Brep, CoEdge, Edge, Id, Loop, Surface, Vertex, Where, in_face_of, point_in_solid};
use core::fmt;
use geom_core::{Tol, Vec3};

/// A body's place in the whole's Ids: entity `id` of body `b` (each body mints its Ids from 1); [`body_of_id`] reads it.
pub fn arena_id(b: usize, id: Id) -> Id {
    Id(((b as u64 + 1) << 40) | id.0)
}

/// The body and its own Id an arena Id carries (what [`crate::WallNote::ids`] of a bonded forecast hold).
pub fn body_of_id(id: Id) -> (usize, Id) {
    ((id.0 >> 40).saturating_sub(1) as usize, Id(id.0 & ((1 << 40) - 1)))
}

/// Why bodies are not one mesh, by name. `bodies` are their places in the list given, `faces` each one's own face Id.
#[derive(Clone, Debug, PartialEq)]
pub enum BondRefusal {
    /// Fewer than two bodies.
    One,
    /// Two bodies take the same space: `volume` mm³ of it.
    Overlap { bodies: [usize; 2], volume: f64 },
    /// Two faces lie on each other over only a part: a glued face is the same outline on both.
    PartContact { bodies: [usize; 2], faces: [Id; 2] },
    /// Two round faces lie on each other whole, but their circles start `degrees` apart.
    TurnedSeam { bodies: [usize; 2], faces: [Id; 2], degrees: f64 },
    /// `body` shares no face with the others (it may touch at an edge or a corner: that is no bond).
    Apart { body: usize },
    /// The general mesher's refusal of one body (an entity in it is that body's own).
    Body { body: usize, refusal: Refusal },
    /// The general mesher's refusal of the whole (an Id in it reads by [`body_of_id`]).
    Mesh(Refusal),
}

impl fmt::Display for BondRefusal {
    /// The sentence with bodies by number (1, 2, ...); a document names them ([`BondRefusal::words`]).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words(&|b| alloc::format!("body {}", b + 1), &|_, _| None))
    }
}

impl BondRefusal {
    /// THE sentence, each body by `name` and each face by `face` (None: left out).
    pub fn words(&self, name: &dyn Fn(usize) -> alloc::string::String, face: &dyn Fn(usize, Id) -> Option<alloc::string::String>) -> alloc::string::String {
        use alloc::format;
        let pair = |b: &[usize; 2]| (name(b[0]), name(b[1]));
        let where_ = |b: &[usize; 2], f: &[Id; 2]| match (face(b[0], f[0]), face(b[1], f[1])) {
            (Some(x), Some(y)) => format!(" ({x} of {} and {y} of {})", name(b[0]), name(b[1])),
            _ => "".into(),
        };
        match self {
            BondRefusal::One => "One: a bonded study needs two bodies or more".into(),
            BondRefusal::Overlap { bodies, volume } => {
                let (a, b) = pair(bodies);
                format!("Overlap: {a} and {b} take the same space over {volume:.4} mm3; cut one by the other so that they only touch")
            }
            BondRefusal::PartContact { bodies, faces } => {
                let (a, b) = pair(bodies);
                format!(
                    "PartContact: {a} and {b} touch on only part of a face{}; a glued face needs the same outline on both: split the larger body there, or make the two faces match",
                    where_(bodies, faces)
                )
            }
            BondRefusal::TurnedSeam { bodies, faces, degrees } => {
                let (a, b) = pair(bodies);
                format!(
                    "TurnedSeam: {a} and {b} meet on a round face{} whose circles start {degrees:.1} degrees apart; draw both circles on the same plane, so that they start at the same point",
                    where_(bodies, faces)
                )
            }
            BondRefusal::Apart { body } => format!(
                "Apart: {} touches none of the other bodies on a whole face (an edge or a corner in common is not enough), so nothing holds it to them",
                name(*body)
            ),
            BondRefusal::Body { body, refusal } => format!("{}: {refusal}", name(*body)),
            BondRefusal::Mesh(r) => format!("{r}"),
        }
    }
}

/// One body of a [`BondedMesh`].
#[derive(Clone, Debug)]
pub struct BodyPart {
    /// The body's own mesh: its nodes (corners first), its elements, its whole boundary under its own face Ids.
    pub mesh: VolMesh,
    /// Each of its nodes in the whole's numbering.
    pub nodes: Vec<u32>,
    /// Its glued faces, each with the body on the other side.
    pub glued: Vec<(Id, usize)>,
}

/// Bodies meshed as one.
#[derive(Clone, Debug)]
pub struct BondedMesh {
    pub bodies: Vec<BodyPart>,
    /// The nodes of the whole.
    pub nodes: usize,
    /// The general road's figures over all the bodies, and its restarts.
    pub stats: GeneralStats,
    pub log: Vec<(&'static str, u32, f64)>,
}

/// The bodies as one arena (module doc).
pub(crate) struct Glue<'a> {
    pub arena: Brep,
    pub parts: &'a [&'a Brep],
    /// Per arena face: the body whose outward normal it keeps and that body's face slot, and the body across, if any.
    pub sides: Vec<((usize, u32), Option<(usize, u32)>)>,
    pub volume: f64,
    pub tol: Tol,
    /// NARROW-GAP (LEDGER SR1678): this is one body of the glue by itself ([`Glue::alone`]).
    pub lone: bool,
    /// Each body's own box (`general::setup`'s), filled by [`glued`].
    pub boxes: Vec<(Vec3, Vec3)>,
}

/// The general road's inside test: one body's `point_in_solid`, or inside any body of the glue (on a boundary, or
/// undecided for one of them and inside none, is no interior point).
pub(crate) fn where_in(b: &Brep, glue: Option<&Glue>, p: Vec3, tol: Tol) -> Result<Where, brep_core::Refusal> {
    let Some(g) = glue else { return point_in_solid(b, p, tol) };
    let mut out = Where::Outside;
    for part in g.parts {
        match point_in_solid(part, p, tol) {
            Ok(Where::Inside) => return Ok(Where::Inside),
            Ok(Where::Outside) => {}
            Ok(Where::Boundary) | Err(_) => out = Where::Boundary,
        }
    }
    Ok(out)
}

/// The inside of one body by exact parity (general.rs module doc step 6), moved whole from its round.
pub(crate) fn parity(d: &Del, surf: &BTreeMap<[u32; 3], u32>, faces: &BTreeMap<[u32; 3], [u32; 2]>) -> Result<Vec<bool>, Refusal> {
    let n = d.tv.len();
    let mut par: Vec<Option<bool>> = vec![None; n];
    let mut q: VecDeque<u32> = VecDeque::new();
    for t in d.tets() {
        if d.tv[t as usize].iter().any(|&v| Del::is_super(v)) {
            par[t as usize] = Some(false);
            q.push_back(t);
        }
    }
    while let Some(t) = q.pop_front() {
        let pt = par[t as usize].unwrap_or(false);
        let v = d.tv[t as usize];
        for i in 0..4 {
            let m = d.tn[t as usize][i];
            if m == NONE {
                continue;
            }
            let mut key = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
            key.sort_unstable();
            let want = pt ^ surf.contains_key(&key);
            match par[m as usize] {
                None => {
                    par[m as usize] = Some(want);
                    q.push_back(m);
                }
                Some(x) if x != want => return Err(Refusal::Undecidable),
                _ => {}
            }
        }
    }
    let inside: Vec<bool> = (0..n).map(|t| d.alive[t] && par[t] == Some(true)).collect();
    for (key, _) in surf {
        let ts = faces.get(key).ok_or(Refusal::Undecidable)?;
        if ts[1] == NONE || inside[ts[0] as usize] == inside[ts[1] as usize] {
            return Err(Refusal::Undecidable);
        }
    }
    Ok(inside)
}

fn dist_max(s: &Surface, ps: &[Vec3]) -> f64 {
    ps.iter().map(|&p| s.distance(p)).fold(0.0, f64::max)
}

/// The points of a body's edge at a quarter, a half and three quarters of its range.
fn quarters(e: &Edge) -> [Vec3; 3] {
    [0.25, 0.5, 0.75].map(|k| e.curve.point(e.t0 + (e.t1 - e.t0) * k))
}

impl<'a> Glue<'a> {
    pub fn new(parts: &'a [&'a Brep], tol: Tol) -> Result<Glue<'a>, BondRefusal> {
        if parts.len() < 2 {
            return Err(BondRefusal::One);
        }
        let mut volume = 0.0;
        for (body, b) in parts.iter().enumerate() {
            volume += brep_core::properties(b, tol).map_err(|e| BondRefusal::Body { body, refusal: e.into() })?.volume;
        }
        // Overlap: the common part has a volume. A pair brep_core cannot intersect goes on: the surfaces of bodies that
        // cross do not conform, and the road refuses there.
        for i in 0..parts.len() {
            for j in i + 1..parts.len() {
                let common = brep_core::intersection(parts[i], parts[j], tol).ok().filter(|c| !c.faces.is_empty());
                let v = common.and_then(|c| brep_core::properties(&c, tol).ok()).map_or(0.0, |p| p.volume);
                if v > 0.0 {
                    return Err(BondRefusal::Overlap { bodies: [i, j], volume: v });
                }
            }
        }
        let mut g = Glue { arena: Brep::new(), parts, sides: Vec::new(), volume, tol, lone: false, boxes: Vec::new() };
        for b in 0..parts.len() {
            g.add(b, tol);
        }
        g.contacts(tol)?;
        // Every body is held to the first through shared faces.
        let mut held = vec![false; parts.len()];
        held[0] = true;
        for _ in 0..parts.len() {
            for (a, z) in &g.sides {
                if let Some(z) = z {
                    if held[a.0] || held[z.0] {
                        held[a.0] = true;
                        held[z.0] = true;
                    }
                }
            }
        }
        match held.iter().position(|h| !h) {
            Some(body) => Err(BondRefusal::Apart { body }),
            None => Ok(g),
        }
    }

    /// Body `b`'s entities into the arena, each one already there taken as it stands.
    fn add(&mut self, b: usize, tol: Tol) {
        let part = self.parts[b];
        let g = &mut self.arena;
        let v: Vec<u32> = part
            .vertices
            .iter()
            .map(|x| match g.vertices.iter().position(|y| y.p.dist(x.p) <= tol.lin) {
                Some(i) => i as u32,
                None => {
                    g.vertices.push(Vertex { id: arena_id(b, x.id), ..x.clone() });
                    g.vertices.len() as u32 - 1
                }
            })
            .collect();
        // (the arena's edge, run the other way)
        let e: Vec<(u32, bool)> = part
            .edges
            .iter()
            .map(|x| {
                let (v0, v1) = (v[x.v[0] as usize], v[x.v[1] as usize]);
                let q = quarters(x);
                let near = |p: [Vec3; 3]| q.iter().zip(&p).all(|(a, b)| a.dist(*b) <= tol.lin);
                for (i, y) in g.edges.iter().enumerate() {
                    let [a, m, c] = quarters(y);
                    if y.v == [v0, v1] && near([a, m, c]) {
                        return (i as u32, false);
                    }
                    if y.v == [v1, v0] && near([c, m, a]) {
                        return (i as u32, true);
                    }
                }
                g.edges.push(Edge { id: arena_id(b, x.id), v: [v0, v1], ..x.clone() });
                (g.edges.len() as u32 - 1, false)
            })
            .collect();
        for (slot, f) in part.faces.iter().enumerate() {
            let loops: Vec<u32> = part.face_loops(slot as u32).collect();
            let used = |lp: u32| part.loops[lp as usize].coedges.iter().map(|&c| part.coedges[c as usize]);
            let edges: BTreeSet<u32> = loops.iter().flat_map(|&l| used(l)).map(|c| e[c.edge as usize].0).collect();
            let twin = (0..g.faces.len()).find(|&k| {
                let y = &g.faces[k];
                self.sides[k].0.0 != b
                    && self.sides[k].1.is_none()
                    && y.surface.kind() == f.surface.kind()
                    && edges == g.face_loops(k as u32).flat_map(|l| g.loops[l as usize].coedges.iter()).map(|&c| g.coedges[c as usize].edge).collect()
                    && edges.iter().all(|&i| dist_max(&f.surface, &quarters(&g.edges[i as usize])) <= tol.lin)
            });
            if let Some(k) = twin {
                self.sides[k].1 = Some((b, slot as u32));
                continue;
            }
            let face = g.faces.len() as u32;
            let mut ids = Vec::new();
            for &lp in &loops {
                let l = g.loops.len() as u32;
                let mut row = Vec::new();
                for c in used(lp) {
                    let (edge, flip) = e[c.edge as usize];
                    g.coedges.push(CoEdge { edge, reversed: c.reversed ^ flip, loop_: l });
                    row.push(g.coedges.len() as u32 - 1);
                }
                g.loops.push(Loop { coedges: row, face });
                ids.push(l);
            }
            let mut y = f.clone();
            y.id = arena_id(b, f.id);
            y.outer = ids[0];
            y.inner = ids[1..].to_vec();
            g.faces.push(y);
            self.sides.push(((b, slot as u32), None));
        }
    }

    /// Two free faces of two bodies that lie on each other: `TurnedSeam` when both are whole turns of one cylinder between
    /// the same ends, else `PartContact` where they share some area (`laps`).
    fn contacts(&self, tol: Tol) -> Result<(), BondRefusal> {
        let g = &self.arena;
        let free: Vec<usize> = (0..g.faces.len()).filter(|&k| self.sides[k].1.is_none()).collect();
        let rim = |k: usize| -> Vec<Vec3> {
            g.face_loops(k as u32).flat_map(|l| g.loops[l as usize].coedges.iter()).flat_map(|&c| {
                let e = &g.edges[g.coedges[c as usize].edge as usize];
                let q = quarters(e);
                [e.curve.point(e.t0), q[0], q[1], q[2]]
            }).collect()
        };
        for (x, &i) in free.iter().enumerate() {
            for &j in &free[x + 1..] {
                let ((a, sa), (b, sb)) = (self.sides[i].0, self.sides[j].0);
                let (fi, fj) = (&g.faces[i], &g.faces[j]);
                if a == b || fi.surface.kind() != fj.surface.kind() {
                    continue;
                }
                let (ri, rj) = (rim(i), rim(j));
                if dist_max(&fi.surface, &rj) > tol.lin || dist_max(&fj.surface, &ri) > tol.lin {
                    continue;
                }
                let faces = [self.parts[a].faces[sa as usize].id, self.parts[b].faces[sb as usize].id];
                if let (Surface::Cylinder { f, r }, Some(ui), Some(uj)) = (fi.surface, fi.uv, fj.uv) {
                    let whole = |u: brep_core::UvBox| u.u1 - u.u0 > core::f64::consts::TAU - tol.lin / r;
                    let ends = |ps: &[Vec3]| ps.iter().map(|&p| f.local(p).2).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), z| (l.min(z), h.max(z)));
                    let ((l1, h1), (l2, h2)) = (ends(&ri), ends(&rj));
                    if whole(ui) && whole(uj) && (l1 - l2).abs() <= tol.lin && (h1 - h2).abs() <= tol.lin {
                        // The seams are the straight edges: their places round the axis.
                        let turn = |k: usize| {
                            g.face_loops(k as u32).flat_map(|l| g.loops[l as usize].coedges.iter()).map(|&c| &g.edges[g.coedges[c as usize].edge as usize]).find(|e| matches!(e.curve, brep_core::Curve::Line { .. })).map(|e| {
                                let (x, y, _) = f.local(e.curve.point(e.t0));
                                libm::atan2(y, x)
                            })
                        };
                        let d = libm::fabs(turn(i).unwrap_or(0.0) - turn(j).unwrap_or(0.0));
                        let degrees = d.min(core::f64::consts::TAU - d).to_degrees();
                        return Err(BondRefusal::TurnedSeam { bodies: [a, b], faces, degrees });
                    }
                }
                if [((a, sa), (b, sb)), ((b, sb), (a, sa))].iter().any(|&(x, y)| laps((self.parts[x.0], x.1), (self.parts[y.0], y.1), tol)) {
                    return Err(BondRefusal::PartContact { bodies: [a, b], faces });
                }
            }
        }
        Ok(())
    }

    /// Each tetrahedron's body (its place + 1; 0 outside): every piece the surface closes off lies in the one body that
    /// holds a point of it, or in a hollow between them, and across every surface face lie exactly the two sides that face has (`Undecidable` otherwise).
    pub fn regions(&self, d: &Del, surf: &BTreeMap<[u32; 3], u32>, faces: &BTreeMap<[u32; 3], [u32; 2]>, tol: Tol) -> Result<Vec<u32>, Refusal> {
        const UNSEEN: u32 = u32::MAX;
        let mut of = vec![UNSEEN; d.tv.len()];
        for t in 0..d.tv.len() {
            if !d.alive[t] {
                of[t] = 0;
            }
        }
        for seed in d.tets() {
            if of[seed as usize] != UNSEEN {
                continue;
            }
            // The piece, marked with a number no body has while it is walked.
            let mut piece = vec![seed];
            of[seed as usize] = UNSEEN - 1;
            let mut k = 0;
            while k < piece.len() {
                let t = piece[k] as usize;
                k += 1;
                let v = d.tv[t];
                for i in 0..4 {
                    let m = d.tn[t][i];
                    let mut key = [v[(i + 1) % 4], v[(i + 2) % 4], v[(i + 3) % 4]];
                    key.sort_unstable();
                    if m != NONE && of[m as usize] == UNSEEN && !surf.contains_key(&key) {
                        of[m as usize] = UNSEEN - 1;
                        piece.push(m);
                    }
                }
            }
            let r = if piece.iter().any(|&t| d.tv[t as usize].iter().any(|&v| Del::is_super(v))) {
                0
            } else {
                let at = |t: u32| d.tv[t as usize].map(|v| d.pts[v as usize]);
                let size = |t: u32| {
                    let p = at(t);
                    libm::fabs((p[1] - p[0]).dot((p[2] - p[0]).cross(p[3] - p[0])))
                };
                let mut big = piece.clone();
                big.sort_by(|&a, &b| size(b).total_cmp(&size(a)).then(a.cmp(&b)));
                // MESH-HOLLOW (LEDGER SR1845): a piece may lie in no body, a hollow the bodies close between them; 0, as outside, once a point of it
                // is outside every one.
                let hit = big.iter().take(64).find_map(|&t| {
                    let p = at(t);
                    let c = (p[0] + p[1] + p[2] + p[3]) / 4.0;
                    let of: Vec<_> = self.parts.iter().map(|b| point_in_solid(b, c, tol)).collect();
                    let inside = of.iter().position(|w| matches!(w, Ok(Where::Inside))).map(|k| k as u32 + 1);
                    inside.or(of.iter().all(|w| matches!(w, Ok(Where::Outside))).then_some(0))
                });
                hit.ok_or(Refusal::Undecidable)?
            };
            for t in piece {
                of[t as usize] = r;
            }
        }
        for (key, &face) in surf {
            let ts = faces.get(key).ok_or(Refusal::Undecidable)?;
            if ts[1] == NONE {
                return Err(Refusal::Undecidable);
            }
            let (a, z) = &self.sides[face as usize];
            let want = [a.0 as u32 + 1, z.map_or(0, |z| z.0 as u32 + 1)];
            let got = [of[ts[0] as usize], of[ts[1] as usize]];
            if got != want && got != [want[1], want[0]] {
                return Err(Refusal::Undecidable);
            }
        }
        Ok(of)
    }

    /// The region across shared face `face` from `region`, when the middle of the tetrahedron `p` lies in that body; None
    /// when it is where it belongs.
    pub fn owner(&self, face: u32, region: u32, p: [Vec3; 4]) -> Option<u32> {
        let (a, z) = self.sides[face as usize];
        let z = z?;
        let other = if a.0 as u32 + 1 == region { z.0 } else { a.0 };
        let c = (p[0] + p[1] + p[2] + p[3]) / 4.0;
        matches!(point_in_solid(self.parts[other], c, self.tol), Ok(Where::Inside)).then_some(other as u32 + 1)
    }

    /// NARROW-GAP (LEDGER SR1678): body `k` by itself: the arena's faces and edges, and `k` alone for what lies inside.
    pub fn alone(&self, k: usize) -> Glue<'a> {
        Glue { arena: self.arena.clone(), parts: &self.parts[k..=k], sides: self.sides.clone(), volume: 0.0, tol: self.tol, lone: true, boxes: Vec::new() }
    }

    /// Whether arena face `face` bounds body `k`.
    pub fn bounds(&self, face: u32, k: usize) -> bool {
        let (a, z) = &self.sides[face as usize];
        a.0 == k || z.is_some_and(|z| z.0 == k)
    }

    /// Whether arena faces `f` and `g` bound a body in common.
    pub fn together(&self, f: u32, g: u32) -> bool {
        let (a, z) = &self.sides[f as usize];
        self.bounds(g, a.0) || z.is_some_and(|z| self.bounds(g, z.0))
    }

    /// Whether arena face `face` is shared by two bodies.
    pub fn shared(&self, face: u32) -> bool {
        self.sides[face as usize].1.is_some()
    }
}

/// Whether face `m` (a body, its slot) and face `n` of another, on one surface, share some AREA, asked from `m`'s side (RING-TOUCH, SR1717): a
/// point strictly inside one of them and in the other or on its edge is proof, for the first holds all round it; a point on an edge of
/// both is none, and faces that share only a curve or a corner have no other. Asked at `m`'s triangles' middles, put back on the surface
/// (one can fall on the face's own edge or past it, a chord standing in for an arc), and along `m`'s edges, at least two points to `n`'s shortest edge. A body that cannot be
/// tessellated is taken to touch.
fn laps(m: (&Brep, u32), n: (&Brep, u32), tol: Tol) -> bool {
    let face = &m.0.faces[m.1 as usize];
    let Ok(t) = brep_core::tessellate(m.0, 0.05, tol) else { return true };
    let (Ok(on_m), Ok(on_n)) = (in_face_of(m.0, m.1, tol), in_face_of(n.0, n.1, tol)) else { return false };
    let middles = t.mesh.triangles.iter().zip(&t.face_of).filter(|x| *x.1 == face.id).map(|(tri, _)| {
        let p = tri.map(|i| t.mesh.positions[i as usize]);
        let (u, v) = face.surface.uv_raw((p[0] + p[1] + p[2]) / 3.0);
        face.surface.point(u, v)
    });
    if middles.into_iter().any(|p| matches!((on_m(p), on_n(p)), (Ok(Where::Inside), Ok(Where::Inside | Where::Boundary)) | (Ok(Where::Boundary), Ok(Where::Inside)))) {
        return true;
    }
    fn edges<'a>((b, slot): (&'a Brep, u32)) -> impl Iterator<Item = &'a Edge> {
        b.face_loops(slot).flat_map(|l| b.loops[l as usize].coedges.iter()).map(|&c| &b.edges[b.coedges[c as usize].edge as usize])
    }
    let long = |e: &Edge| {
        let ([a, b, c], x) = (quarters(e), |t: f64| e.curve.point(t));
        (a - x(e.t0)).mag() + (b - a).mag() + (c - b).mag() + (x(e.t1) - c).mag()
    };
    let short = edges(n).map(long).fold(f64::INFINITY, f64::min);
    edges(m).any(|e| {
        let k = ((2.0 * long(e) / short) as usize).clamp(64, 4096);
        (0..k).any(|i| matches!(on_n(e.curve.point(e.t0 + (e.t1 - e.t0) * (i as f64 + 0.5) / k as f64)), Ok(Where::Inside)))
    })
}

/// Mesh `bodies` as one under `params` and `field` (its `faces` sizes are not taken: a word names a face of one body).
pub fn mesh_bonded(bodies: &[&Brep], params: &MeshParams, field: &SizeField, tol: Tol) -> Result<BondedMesh, BondRefusal> {
    mesh_bonded_watched(bodies, params, field, GeneralOptions::default(), tol, &mut |_| true)
}

/// [`mesh_bonded`] with the general road's options and watch ([`crate::mesh_general_watched`]'s rules).
pub fn mesh_bonded_watched(
    bodies: &[&Brep],
    params: &MeshParams,
    field: &SizeField,
    opts: GeneralOptions,
    tol: Tol,
    watch: &mut dyn FnMut(MeshProgress) -> bool,
) -> Result<BondedMesh, BondRefusal> {
    let (glue, start) = glued(bodies, params, field, tol)?;
    let (m, region) = general::road(&glue.arena, Some(&glue), params, start, opts, tol, watch).map_err(BondRefusal::Mesh)?;
    split(&glue, m, &region).map_err(BondRefusal::Mesh)
}

/// What the mesh of `bodies` will cost ([`crate::general_forecast`]'s rule on the whole; a wall's `ids` read by
/// [`body_of_id`]), and every refusal of the bodies before a round.
pub fn bonded_forecast(bodies: &[&Brep], params: &MeshParams, field: &SizeField, tol: Tol) -> Result<crate::Forecast, BondRefusal> {
    let (glue, start) = glued(bodies, params, field, tol)?;
    general::forecast_on(&glue.arena, Some(&glue), params, start, tol).map_err(BondRefusal::Mesh)
}

/// FACE-CONTACT-KEY (LEDGER SR1658): every face two of `bodies` share: the two bodies in their order, and its Id on each.
/// `Glue`'s own reading of them, before any mesh, and its refusals.
pub fn bonded_touching(bodies: &[&Brep], tol: Tol) -> Result<Vec<([usize; 2], [Id; 2])>, BondRefusal> {
    let g = Glue::new(bodies, tol)?;
    let id = |s: (usize, u32)| bodies[s.0].faces[s.1 as usize].id;
    Ok(g.sides.iter().filter_map(|(a, z)| z.map(|z| (*a, z))).map(|(a, z)| if a.0 < z.0 { ([a.0, z.0], [id(a), id(z)]) } else { ([z.0, a.0], [id(z), id(a)]) }).collect())
}

/// The glue and the road's start on it: each body read by the general road's own checks first, then the arena's field,
/// face domains and box (every body's together).
fn glued<'a>(bodies: &'a [&'a Brep], params: &MeshParams, field: &SizeField, tol: Tol) -> Result<(Glue<'a>, general::Start), BondRefusal> {
    if !field.faces.is_empty() {
        return Err(BondRefusal::Mesh(Refusal::BadParam("a face size on glued bodies")));
    }
    let (mut lo, mut hi) = (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY));
    let mut boxes = Vec::new();
    for (body, b) in bodies.iter().enumerate() {
        let (_, _, l, h) = general::setup(b, params, field, tol).map_err(|refusal| BondRefusal::Body { body, refusal })?;
        boxes.push((l, h));
        lo = Vec3::new(lo.x.min(l.x), lo.y.min(l.y), lo.z.min(l.z));
        hi = Vec3::new(hi.x.max(h.x), hi.y.max(h.y), hi.z.max(h.z));
    }
    let g = Glue { boxes, ..Glue::new(bodies, tol)? };
    let read = || -> Result<general::Start, Refusal> {
        let f = crate::surface::resolve(&g.arena, params.h, field, tol)?;
        let doms: Vec<_> = (0..g.arena.faces.len()).map(|i| crate::surface::face_dom(&g.arena, i, tol)).collect::<Result<_, _>>()?;
        Ok((f, doms, lo, hi))
    };
    let start = read().map_err(BondRefusal::Mesh)?;
    Ok((g, start))
}

/// The whole mesh taken apart: each body its own nodes, elements and boundary (a shared triangle on both, turned over on
/// the second) under its own face Ids.
fn split(glue: &Glue, m: GeneralMesh, region: &[u32]) -> Result<BondedMesh, Refusal> {
    let GeneralMesh { mesh, stats, log } = m;
    let n = glue.parts.len();
    let slot_of: BTreeMap<Id, u32> = glue.arena.faces.iter().enumerate().map(|(i, f)| (f.id, i as u32)).collect();
    let mut bodies = Vec::with_capacity(n);
    for b in 0..n {
        let mine: Vec<u32> = (0..mesh.tets.len() as u32).filter(|&e| region[e as usize] == b as u32 + 1).collect();
        let mut map: BTreeMap<u32, u32> = BTreeMap::new();
        let mut nodes: Vec<u32> = Vec::new();
        let mut corners = 0;
        for part in [0..4usize, 4..10] {
            for &e in &mine {
                for &g in &mesh.tets[e as usize][part.clone()] {
                    map.entry(g).or_insert_with(|| {
                        nodes.push(g);
                        nodes.len() as u32 - 1
                    });
                }
            }
            if part.start == 0 {
                corners = nodes.len() as u32;
            }
        }
        let tets: Vec<[u32; 10]> = mine.iter().map(|&e| mesh.tets[e as usize].map(|g| map[&g])).collect();
        // Which of this body's elements holds a triangle (its three corners).
        let shared: BTreeSet<[u32; 3]> = mesh.boundary.iter().filter(|t| glue.shared(slot_of[&t.face])).map(|t| key3(&t.nodes)).collect();
        let mut holds: BTreeMap<[u32; 3], u32> = BTreeMap::new();
        for (k, &e) in mine.iter().enumerate() {
            let c = &mesh.tets[e as usize];
            for i in 0..4 {
                let key = key3(&[c[(i + 1) % 4], c[(i + 2) % 4], c[(i + 3) % 4]]);
                if shared.contains(&key) {
                    holds.insert(key, k as u32);
                }
            }
        }
        let at: BTreeMap<u32, u32> = mine.iter().enumerate().map(|(k, &e)| (e, k as u32)).collect();
        let part = glue.parts[b];
        let mut boundary = Vec::new();
        for t in &mesh.boundary {
            let (a, z) = glue.sides[slot_of[&t.face] as usize];
            let Some(slot) = [Some(a), z].into_iter().flatten().find(|s| s.0 == b).map(|s| s.1) else { continue };
            let k = t.nodes;
            let (nodes, element) = match at.get(&t.element) {
                Some(&e) => (k, e),
                None => ([k[0], k[2], k[1], k[5], k[4], k[3]], *holds.get(&key3(&k)).ok_or(Refusal::Undecidable)?),
            };
            boundary.push(BoundaryTri { nodes: nodes.map(|g| map[&g]), element, face: part.faces[slot as usize].id, src: None });
        }
        let glued = glue.sides.iter().filter_map(|&(a, z)| {
            let z = z?;
            let id = |s: (usize, u32)| part.faces[s.1 as usize].id;
            if a.0 == b { Some((id(a), z.0)) } else if z.0 == b { Some((id(z), a.0)) } else { None }
        });
        let moved = mesh.moved.iter().filter_map(|o| map.get(&o.node).map(|&node| OffSurface { node, ..*o })).collect();
        bodies.push(BodyPart {
            mesh: VolMesh { nodes: nodes.iter().map(|&g| mesh.nodes[g as usize]).collect(), corners, tets, boundary, body: part.clone(), moved },
            nodes,
            glued: glued.collect(),
        });
    }
    Ok(BondedMesh { bodies, nodes: mesh.nodes.len(), stats, log })
}

fn key3(t: &[u32]) -> [u32; 3] {
    let mut k = [t[0], t[1], t[2]];
    k.sort_unstable();
    k
}
