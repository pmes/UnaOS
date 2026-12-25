//! CHARTER: Vug (CODEX §2, 3D) — shared-core: the PROTECTION check of the general road (general.rs module doc step 2), moved whole from general.rs under the
//! file cap (NARROW-GAP, LEDGER SR1678).
//!
//! NARROW-GAP. Between glued bodies a node across an empty gap is a violation of one Delaunay tetrahedralization of them all, though no element of either
//! body spans the gap. So each violation is asked whether its two faces bound a body in common ([`Glue::together`]). While none is across a gap the round
//! is the one it was, bit for bit; else only those within a body count, the round fills each body by itself (apart.rs), and of the gap it is asked only
//! that its two sides do not cross.

use super::*;

/// The least size, over the far field's, the crossing of a gap's two sides may ask for: past it the gap closes, or nearly.
const CROSS_FLOOR: f64 = 1.0 / 32.0;

/// One face's protection violations against faces it shares no edge with: their triangles' box, the least gap and the
/// longest triangle edge among them.
#[derive(Clone, Copy)]
pub(super) struct WallHit {
    lo: Vec3,
    hi: Vec3,
    pub gap: f64,
    l: f64,
    /// SR1542: the face across the least gap and the point there (the forecast names them).
    pub other: u32,
    pub at: Vec3,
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

/// What the protection check found (module doc step 2): the point sources of the violations at a concave corner and,
/// VOLMESH-THIN (SR1539), the violations between faces sharing no edge per violated face; `why` names the check.
pub(super) struct Prot {
    pub again: Vec<(Vec3, f64)>,
    pub walls: BTreeMap<u32, WallHit>,
    pub why: &'static str,
    /// NARROW-GAP (SR1678): some violation is across an empty gap between two bodies, so each body is filled by itself.
    pub apart: bool,
}

impl Prot {
    /// The wall sources (one per violated face: its failing triangles' box padded by their longest edge, at the size the
    /// restart rule asks at the least gap).
    pub(super) fn wall_sources(&self) -> Vec<Wall> {
        self.walls
            .iter()
            .map(|(&face, w)| {
                let pad = Vec3::new(w.l, w.l, w.l);
                Wall { face, lo: w.lo - pad, hi: w.hi + pad, h: (RESTART_GAP * w.gap).clamp(0.05 * w.l, 0.75 * w.l), at: w.at }
            })
            .collect()
    }
    /// The restart this round takes, or None when nothing is violated.
    pub(super) fn round(self) -> Option<Round> {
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
pub(super) fn protection(body: &Brep, glue: Option<&Glue>, f: &Field3, s: &SurfMesh, balls: &[Ball], grid: &BallGrid, lo: Vec3, hi: Vec3, tol: Tol) -> Result<Prot, Refusal> {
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
    // NARROW-GAP (SR1678): the same two lists of the violations within a body alone, and whether any wall is across a gap.
    let (mut own_again, mut own_walls, mut own_nv, mut apart): (Vec<(Vec3, f64)>, BTreeMap<u32, WallHit>, usize, bool) = (Vec::new(), BTreeMap::new(), 0, false);
    let together = |a: u32, b: u32| glue.is_none_or(|g| g.together(a, b));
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
                let own = on[v].iter().any(|&g| together(g, fc));
                own_nv += own as usize;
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
                    if own {
                        wall_hit(&mut own_walls, fc, [pa, pb, pc], gap, l, on[v][0], p);
                    }
                    apart |= !own;
                    continue;
                }
                let h = (RESTART_GAP * gap).clamp(0.05 * l, 0.75 * l);
                again.push(((pa + pb + pc) / 3.0, h));
                again.push((p, h));
                if own {
                    own_again.extend([((pa + pb + pc) / 3.0, h), (p, h)]);
                }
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
                let l = longest(pa, pb, pc);
                wall_hit(&mut walls, fk, [pa, pb, pc], gap, l, fu, q);
                if together(fk, fu) {
                    wall_hit(&mut own_walls, fk, [pa, pb, pc], gap, l, fu, q);
                    continue;
                }
                apart = true;
                // Across a gap the only fault is that the two sides cross: half this triangle's size, then, not the gap's.
                if crosses([pa, pb, pc], [qa, qb, qc])? {
                    if l < f.h_far * CROSS_FLOOR {
                        return Err(Refusal::GapCloses { faces: [body.faces[fk as usize].id, body.faces[fu as usize].id], at: q, size: l });
                    }
                    wall_hit(&mut own_walls, fk, [pa, pb, pc], l / 3.0, l, fu, q);
                }
            }
        }
    }
    if apart {
        (again, walls, nv) = (own_again, own_walls, own_nv);
    }
    let why = if again.is_empty() && walls.is_empty() {
        ""
    } else if nv > 0 {
        "protection vertex"
    } else {
        "protection wall"
    };
    again.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.y.total_cmp(&b.0.y)).then(a.0.z.total_cmp(&b.0.z)).then(a.1.total_cmp(&b.1)));
    again.dedup_by(|a, b| a.0 == b.0);
    Ok(Prot { again, walls, why, apart })
}

/// Whether two triangles cross: an edge of either goes through the other (its ends on two sides of it, the edge past none of its three).
fn crosses(a: [Vec3; 3], b: [Vec3; 3]) -> Result<bool, Refusal> {
    let vol = crate::del3::vol;
    for (t, u) in [(a, b), (b, a)] {
        for i in 0..3 {
            let (p, q) = (t[i], t[(i + 1) % 3]);
            if vol(u[0], u[1], u[2], p)? * vol(u[0], u[1], u[2], q)? >= 0 {
                continue;
            }
            let s = [vol(p, q, u[0], u[1])?, vol(p, q, u[1], u[2])?, vol(p, q, u[2], u[0])?];
            if s[0] == s[1] && s[1] == s[2] {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
