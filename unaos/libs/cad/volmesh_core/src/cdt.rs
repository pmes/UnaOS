//! The 2D constrained Delaunay triangulation and its Ruppert refinement.
//!
//! A triangle arena: `tv[t]` the vertices counter-clockwise, `tn[t][i]` the neighbour across edge i (edge i is
//! opposite vertex i: from `tv[t][i + 1]` to `tv[t][i + 2]`), `ts[t][i]` the subsegment lying on edge i (or NONE).
//! Insertion is Bowyer-Watson: the cavity is every triangle whose circumcircle strictly contains the new point
//! (geom_core's exact `incircle`), grown from the triangle containing it (found by a visibility walk on exact
//! `orient2d`) and never across a constrained edge; each fan triangle is checked positive before anything changes.
//!
//! Phase A (conforming): a super triangle, every initial boundary node, then every piece that is not an edge split at
//! its CURVE midpoint until all are edges; the pieces become subsegments and every triangle takes inside / outside by
//! parity (crossings of subsegments from the super triangle; odd = material).
//! Phase B (Ruppert): an encroached subsegment (the apex of its inside triangle strictly inside its diametral circle)
//! is split first; a bad triangle (smallest angle below MIN_ANGLE_DEG, or circumradius above h / sqrt(3), the
//! equilateral of edge h) gets its circumcentre inserted unless the walk to it is blocked by a subsegment, or it lies
//! strictly inside the diametral circle of a subsegment of its cavity: those subsegments are split instead. A split
//! removes the subsegment's mark, inserts the curve midpoint (ON the arc for an arc piece) and marks the two halves.
//! A new triangle's inside flag is its cavity-boundary neighbour's, flipped when that edge is a subsegment.
//! Encroachment and quality are float measures that only choose where to refine; topology is exact.
//!
//! VUGVOLGRADED (SR1336): the size test reads `Size`: one h, or the size field at the triangle's centroid (Ruppert,
//! J. Algorithms 18 (1995) 548-585, and Shewchuk, Comput. Geom. 22 (2002) 21-74: a size function bounded below by a
//! positive size keeps the angle bound and termination); everything else is unchanged.
//!
//! VOLMESH-LIP (SR1565): a FROZEN refinement (`refine_held`, surface.rs at its reconciliation cap) never splits a
//! subsegment: an encroached one stays, and a circumcentre blocked by or encroaching one is not inserted; each such
//! subsegment is counted once (the boundary splits withheld). Unfrozen, every step above is the one it always was.
//!
//! The arena's capacity is grown by hand and never past its cap (2 x the budget's triangle share + 8 per boundary
//! node + 64), so a refused mesh never allocated past its budget's share.

use crate::profile::{Loops, Pieces};
use crate::size::Field;
use crate::{BoundaryEdge2, MIN_ANGLE_DEG, Refusal, Tri2};
use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use geom_core::{Predicate, Tol, Vec2, incircle, orient2d};

const NONE: u32 = u32::MAX;

fn o2(a: Vec2, b: Vec2, c: Vec2) -> Result<i8, Refusal> {
    match orient2d(a, b, c) {
        Predicate::Positive => Ok(1),
        Predicate::Negative => Ok(-1),
        Predicate::Zero => Ok(0),
        Predicate::Uncertain(_) => Err(Refusal::Undecidable),
    }
}

fn ic(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Result<i8, Refusal> {
    match incircle(a, b, c, d) {
        Predicate::Positive => Ok(1),
        Predicate::Negative => Ok(-1),
        Predicate::Zero => Ok(0),
        Predicate::Uncertain(_) => Err(Refusal::Undecidable),
    }
}

#[derive(Clone, Copy, Debug)]
struct Sub {
    a: u32,
    b: u32,
    li: u32,
    si: u32,
    t0: f64,
    t1: f64,
    live: bool,
    /// VOLMESH-SPHERE (SR1566): material on both sides (`Piece::slit`): held like any subsegment, no parity crossing.
    slit: bool,
}

enum Loc {
    In(u32),
    Blocked(u32),
}

struct Cdt<'a> {
    loops: &'a Loops,
    pts: Vec<Vec2>,
    vt: Vec<u32>,
    tv: Vec<[u32; 3]>,
    tn: Vec<[u32; 3]>,
    ts: Vec<[u32; 3]>,
    alive: Vec<bool>,
    inside: Vec<bool>,
    mark: Vec<u32>,
    epoch: u32,
    free: Vec<u32>,
    subs: Vec<Sub>,
    last: u32,
    inside_count: u64,
    cap_tris: usize,
    cap_pts: usize,
    cap_inside: u64,
    factor: u64,
    budget: u64,
    fresh: Vec<u32>,
    /// VOLMESH-LIP (SR1565): no subsegment is split; `withheld` the ones a split was asked of.
    frozen: bool,
    withheld: BTreeSet<u32>,
}

/// The size Ruppert's quality test refines to (VUGVOLGRADED, SR1336): one `h` everywhere (the uniform mesh), or the
/// size field read at the triangle's centroid. ONE test serves both (`Cdt::bad`).
#[derive(Clone, Copy)]
pub(crate) enum Size<'f> {
    Uniform(f64),
    Field(&'f Field),
    /// VUGVOLGENERAL (SR1341): a brep face's own 2D domain, the 3D size field read at the lifted point.
    Point(&'f dyn Fn(Vec2) -> f64),
}

/// Triangulate and refine. `budget` / `factor` is the number of inside triangles allowed (`factor` = 3 x layers for
/// a sweep, 1 for a plain triangulation); past it the refinement refuses TooLarge with `inside x factor`.
pub(crate) fn refine(loops: &Loops, pieces: &Pieces, h: Size<'_>, budget: u64, factor: u64, tol: Tol) -> Result<Tri2, Refusal> {
    Ok(refine_held(loops, pieces, &[], h, budget, factor, false, tol)?.0)
}

/// VOLMESH-LIP (SR1565): [`refine`], `frozen` withholding every subsegment split (module doc); with it the count of
/// subsegments a split was withheld from. Unfrozen it is [`refine`] and the count 0. CROSS-SHARP (SR1713): `given`, points put in before
/// the refinement starts (mirror.rs); one that is outside, or on another point, is left out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refine_held(loops: &Loops, pieces: &Pieces, given: &[Vec2], h: Size<'_>, budget: u64, factor: u64, frozen: bool, _tol: Tol) -> Result<(Tri2, u32), Refusal> {
    let cap_inside = budget / factor.max(1);
    let p0 = pieces.nodes.len();
    let cap_tris = (cap_inside as usize).saturating_mul(2).saturating_add(8 * p0 + 64);
    let cap_pts = cap_tris / 2 + 8;
    let mut c = Cdt {
        loops,
        pts: Vec::new(),
        vt: Vec::new(),
        tv: Vec::new(),
        tn: Vec::new(),
        ts: Vec::new(),
        alive: Vec::new(),
        inside: Vec::new(),
        mark: Vec::new(),
        epoch: 0,
        free: Vec::new(),
        subs: Vec::new(),
        last: 0,
        inside_count: 0,
        cap_tris,
        cap_pts,
        cap_inside,
        factor: factor.max(1),
        budget,
        fresh: Vec::new(),
        frozen,
        withheld: BTreeSet::new(),
    };
    c.init(&pieces.nodes)?;
    c.conform(pieces)?;
    c.parity();
    if c.inside_count > c.cap_inside {
        return Err(c.too_large());
    }
    c.give(given)?;
    c.ruppert(h)?;
    Ok((c.output(), c.withheld.len() as u32))
}

impl<'a> Cdt<'a> {
    fn too_large(&self) -> Refusal {
        Refusal::TooLarge { elements: self.inside_count.saturating_mul(self.factor), budget: self.budget }
    }

    fn seg_at(&self, li: u32, si: u32, t: f64) -> Vec2 {
        self.loops[li as usize][si as usize].at(t)
    }

    fn grow_tris(&mut self, extra: usize) -> Result<(), Refusal> {
        let len = self.tv.len();
        if len + extra <= self.tv.capacity() {
            return Ok(());
        }
        if len + extra > self.cap_tris {
            return Err(self.too_large());
        }
        let want = (2 * len).max(len + extra).max(64).min(self.cap_tris);
        let add = want - len;
        self.tv.reserve_exact(add);
        self.tn.reserve_exact(add);
        self.ts.reserve_exact(add);
        self.alive.reserve_exact(add);
        self.inside.reserve_exact(add);
        self.mark.reserve_exact(add);
        Ok(())
    }

    fn push_pt(&mut self, p: Vec2) -> Result<u32, Refusal> {
        let len = self.pts.len();
        if len == self.pts.capacity() {
            if len + 1 > self.cap_pts {
                return Err(self.too_large());
            }
            let add = (2 * len).max(64).min(self.cap_pts) - len;
            self.pts.reserve_exact(add);
            self.vt.reserve_exact(add);
        }
        self.pts.push(p);
        self.vt.push(NONE);
        Ok(len as u32)
    }

    fn alloc_tri(&mut self) -> u32 {
        if let Some(t) = self.free.pop() {
            return t;
        }
        self.tv.push([NONE; 3]);
        self.tn.push([NONE; 3]);
        self.ts.push([NONE; 3]);
        self.alive.push(false);
        self.inside.push(false);
        self.mark.push(0);
        (self.tv.len() - 1) as u32
    }

    fn init(&mut self, nodes: &[Vec2]) -> Result<(), Refusal> {
        let (mut lo, mut hi) = (nodes[0], nodes[0]);
        for p in nodes {
            lo = Vec2::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Vec2::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        let d = (hi.x - lo.x).max(hi.y - lo.y);
        if !(d > 0.0) || !d.is_finite() {
            return Err(Refusal::BadParam("profile extent"));
        }
        let c = (lo + hi) * 0.5;
        self.push_pt(Vec2::new(c.x - 20.0 * d, c.y - 10.0 * d))?;
        self.push_pt(Vec2::new(c.x + 20.0 * d, c.y - 10.0 * d))?;
        self.push_pt(Vec2::new(c.x, c.y + 20.0 * d))?;
        if o2(self.pts[0], self.pts[1], self.pts[2])? <= 0 {
            return Err(Refusal::Undecidable);
        }
        self.grow_tris(1)?;
        let t = self.alloc_tri();
        self.tv[t as usize] = [0, 1, 2];
        self.alive[t as usize] = true;
        for v in 0..3 {
            self.vt[v] = t;
        }
        self.last = t;
        for &p in nodes {
            self.insert_free(p)?;
        }
        Ok(())
    }

    /// Insert `p` with no constraint consulted (phase A, before any subsegment exists).
    fn insert_free(&mut self, p: Vec2) -> Result<u32, Refusal> {
        let t = match self.locate(p, self.last, false)? {
            Loc::In(t) => t,
            Loc::Blocked(_) => return Err(Refusal::Undecidable),
        };
        let cav = self.cavity(p, t)?;
        self.insert_with(p, &cav)
    }

    fn idx(&self, t: u32, v: u32) -> usize {
        let tv = self.tv[t as usize];
        if tv[0] == v {
            0
        } else if tv[1] == v {
            1
        } else {
            2
        }
    }

    /// The edge index of `t` opposite the vertex that is neither `a` nor `b`.
    fn edge_of(&self, t: u32, a: u32, b: u32) -> usize {
        let tv = self.tv[t as usize];
        (0..3).find(|&i| tv[i] != a && tv[i] != b).unwrap_or(0)
    }

    /// The triangles around vertex `a`.
    fn star(&self, a: u32) -> Vec<u32> {
        let t0 = self.vt[a as usize];
        let mut out = vec![t0];
        let mut t = t0;
        loop {
            let k = self.idx(t, a);
            let n = self.tn[t as usize][(k + 1) % 3];
            if n == NONE {
                break;
            }
            if n == t0 {
                return out;
            }
            out.push(n);
            t = n;
            if out.len() > self.tv.len() {
                return out;
            }
        }
        t = t0;
        loop {
            let k = self.idx(t, a);
            let n = self.tn[t as usize][(k + 2) % 3];
            if n == NONE || n == t0 {
                break;
            }
            out.push(n);
            t = n;
            if out.len() > self.tv.len() {
                break;
            }
        }
        out
    }

    fn find_edge(&self, a: u32, b: u32) -> Option<(u32, usize)> {
        for t in self.star(a) {
            if self.tv[t as usize].contains(&b) {
                return Some((t, self.edge_of(t, a, b)));
            }
        }
        None
    }

    fn locate(&self, p: Vec2, start: u32, respect: bool) -> Result<Loc, Refusal> {
        let mut t = if (start as usize) < self.alive.len() && self.alive[start as usize] { start } else { self.any_live() };
        let limit = self.tv.len() + 16;
        for step in 0..limit {
            let v = self.tv[t as usize];
            let mut moved = false;
            for r in 0..3 {
                let i = (r + step) % 3;
                let (a, b) = (self.pts[v[(i + 1) % 3] as usize], self.pts[v[(i + 2) % 3] as usize]);
                if o2(a, b, p)? < 0 {
                    if respect && self.ts[t as usize][i] != NONE {
                        return Ok(Loc::Blocked(self.ts[t as usize][i]));
                    }
                    let n = self.tn[t as usize][i];
                    if n == NONE {
                        return Err(Refusal::Undecidable);
                    }
                    t = n;
                    moved = true;
                    break;
                }
            }
            if !moved {
                return Ok(Loc::In(t));
            }
        }
        self.locate_scan(p, start, respect)
    }

    fn any_live(&self) -> u32 {
        (0..self.alive.len()).find(|&t| self.alive[t]).unwrap_or(0) as u32
    }

    /// The walk's fallback: the containing triangle by a scan, and for a walk that respects constraints the
    /// subsegment the straight line from `start`'s centroid to `p` crosses first.
    fn locate_scan(&self, p: Vec2, start: u32, respect: bool) -> Result<Loc, Refusal> {
        if respect && (start as usize) < self.alive.len() && self.alive[start as usize] {
            let v = self.tv[start as usize];
            let q = (self.pts[v[0] as usize] + self.pts[v[1] as usize] + self.pts[v[2] as usize]) / 3.0;
            let mut best: Option<(f64, u32)> = None;
            for (s, sub) in self.subs.iter().enumerate() {
                if !sub.live {
                    continue;
                }
                let (a, b) = (self.pts[sub.a as usize], self.pts[sub.b as usize]);
                let (s1, s2) = (o2(a, b, q)?, o2(a, b, p)?);
                let (s3, s4) = (o2(q, p, a)?, o2(q, p, b)?);
                if s1 * s2 < 0 && s3 * s4 <= 0 {
                    let d = p - q;
                    let e = b - a;
                    let den = d.cross(e);
                    let t = if den != 0.0 { (a - q).cross(e) / den } else { 0.0 };
                    if best.map_or(true, |(bt, _)| t < bt) {
                        best = Some((t, s as u32));
                    }
                }
            }
            if let Some((_, s)) = best {
                return Ok(Loc::Blocked(s));
            }
        }
        for t in 0..self.tv.len() {
            if !self.alive[t] {
                continue;
            }
            let v = self.tv[t];
            let (a, b, c) = (self.pts[v[0] as usize], self.pts[v[1] as usize], self.pts[v[2] as usize]);
            if o2(a, b, p)? >= 0 && o2(b, c, p)? >= 0 && o2(c, a, p)? >= 0 {
                return Ok(Loc::In(t as u32));
            }
        }
        Err(Refusal::Undecidable)
    }

    /// The Bowyer-Watson cavity of `p` from its containing triangle `t0`, never across a subsegment.
    fn cavity(&mut self, p: Vec2, t0: u32) -> Result<Vec<u32>, Refusal> {
        self.epoch = self.epoch.wrapping_add(2);
        if self.epoch < 2 {
            self.epoch = 2;
            for m in self.mark.iter_mut() {
                *m = 0;
            }
        }
        let (inn, out) = (self.epoch, self.epoch + 1);
        let mut cav = vec![t0];
        self.mark[t0 as usize] = inn;
        let mut k = 0;
        while k < cav.len() {
            let t = cav[k] as usize;
            k += 1;
            for i in 0..3 {
                let n = self.tn[t][i];
                if n == NONE || self.ts[t][i] != NONE {
                    continue;
                }
                let m = self.mark[n as usize];
                if m == inn || m == out {
                    continue;
                }
                let v = self.tv[n as usize];
                if ic(self.pts[v[0] as usize], self.pts[v[1] as usize], self.pts[v[2] as usize], p)? > 0 {
                    self.mark[n as usize] = inn;
                    cav.push(n);
                } else {
                    self.mark[n as usize] = out;
                }
            }
        }
        for &t in &cav {
            for i in 0..3 {
                let n = self.tn[t as usize][i];
                if self.ts[t as usize][i] != NONE && n != NONE && self.mark[n as usize] == inn {
                    return Err(Refusal::Undecidable);
                }
            }
        }
        Ok(cav)
    }

    /// Replace the cavity (marked by the last `cavity` call) by the fan from the new point `p`.
    fn insert_with(&mut self, p: Vec2, cav: &[u32]) -> Result<u32, Refusal> {
        let inn = self.epoch;
        let mut bd: Vec<(u32, u32, u32, u32)> = Vec::new();
        for &t in cav {
            for i in 0..3 {
                let n = self.tn[t as usize][i];
                if n == NONE || self.mark[n as usize] != inn {
                    let v = self.tv[t as usize];
                    bd.push((v[(i + 1) % 3], v[(i + 2) % 3], n, self.ts[t as usize][i]));
                }
            }
        }
        for &(a, b, _, _) in &bd {
            if o2(self.pts[a as usize], self.pts[b as usize], p)? <= 0 {
                return Err(Refusal::Undecidable);
            }
        }
        let extra = bd.len().saturating_sub(cav.len() + self.free.len());
        self.grow_tris(extra)?;
        let pid = self.push_pt(p)?;
        for &t in cav {
            self.alive[t as usize] = false;
            if self.inside[t as usize] {
                self.inside_count -= 1;
            }
            self.inside[t as usize] = false;
            self.free.push(t);
        }
        self.fresh.clear();
        let mut starts: Vec<(u32, u32)> = Vec::with_capacity(bd.len());
        for &(a, b, n, s) in &bd {
            let t = self.alloc_tri();
            let ti = t as usize;
            self.tv[ti] = [a, b, pid];
            self.tn[ti] = [NONE, NONE, n];
            self.ts[ti] = [NONE, NONE, s];
            self.alive[ti] = true;
            self.mark[ti] = 0;
            let ins = (n != NONE && self.inside[n as usize]) != self.crosses(s);
            self.inside[ti] = ins;
            if ins {
                self.inside_count += 1;
            }
            if n != NONE {
                let j = self.edge_of(n, a, b);
                self.tn[n as usize][j] = t;
            }
            self.vt[a as usize] = t;
            self.vt[b as usize] = t;
            starts.push((a, t));
            self.fresh.push(t);
        }
        for k in 0..starts.len() {
            let t = starts[k].1 as usize;
            let [a, b, _] = self.tv[t];
            let next = starts.iter().find(|&&(s, _)| s == b).map(|&(_, x)| x).ok_or(Refusal::Undecidable)?;
            let prev = self.fresh.iter().copied().find(|&x| self.tv[x as usize][1] == a).ok_or(Refusal::Undecidable)?;
            self.tn[t][0] = next;
            self.tn[t][1] = prev;
        }
        self.vt[pid as usize] = self.fresh[0];
        self.last = self.fresh[0];
        if self.inside_count > self.cap_inside {
            return Err(self.too_large());
        }
        Ok(pid)
    }

    /// Whether crossing the subsegment `s` (or NONE) goes between inside and outside: every one but a slit.
    fn crosses(&self, s: u32) -> bool {
        s != NONE && !self.subs[s as usize].slit
    }

    fn mark_sub(&mut self, sub: Sub) -> Result<u32, Refusal> {
        let (t, i) = self.find_edge(sub.a, sub.b).ok_or(Refusal::Crowded { a: (sub.li, sub.si), b: (sub.li, sub.si) })?;
        let s = self.subs.len() as u32;
        self.subs.push(sub);
        self.ts[t as usize][i] = s;
        let n = self.tn[t as usize][i];
        if n != NONE {
            let j = self.edge_of(n, sub.a, sub.b);
            self.ts[n as usize][j] = s;
        }
        Ok(s)
    }

    fn conform(&mut self, pieces: &Pieces) -> Result<(), Refusal> {
        // Node k of `pieces` is point k + 3 (after the super triangle).
        let mut list: Vec<Sub> = pieces
            .list
            .iter()
            .map(|p| Sub { a: p.a + 3, b: p.b + 3, li: p.li, si: p.si, t0: p.t0, t1: p.t1, live: true, slit: p.slit })
            .collect();
        loop {
            let mut changed = false;
            let mut next: Vec<Sub> = Vec::with_capacity(list.len());
            for s in &list {
                if self.find_edge(s.a, s.b).is_some() {
                    next.push(*s);
                    continue;
                }
                changed = true;
                let tm = 0.5 * (s.t0 + s.t1);
                let m = self.insert_free(self.seg_at(s.li, s.si, tm))?;
                next.push(Sub { b: m, t1: tm, ..*s });
                next.push(Sub { a: m, t0: tm, ..*s });
            }
            list = next;
            if !changed {
                break;
            }
        }
        for s in list {
            self.mark_sub(s)?;
        }
        Ok(())
    }

    fn parity(&mut self) {
        let n = self.tv.len();
        let mut depth = vec![NONE; n];
        let mut q: VecDeque<u32> = VecDeque::new();
        for t in 0..n {
            if self.alive[t] && self.tv[t].iter().any(|&v| v < 3) {
                depth[t] = 0;
                q.push_back(t as u32);
            }
        }
        while let Some(t) = q.pop_front() {
            for i in 0..3 {
                let nb = self.tn[t as usize][i];
                if nb == NONE || depth[nb as usize] != NONE {
                    continue;
                }
                depth[nb as usize] = depth[t as usize] + self.crosses(self.ts[t as usize][i]) as u32;
                q.push_back(nb);
            }
        }
        self.inside_count = 0;
        for t in 0..n {
            let ins = self.alive[t] && depth[t] != NONE && depth[t] % 2 == 1;
            self.inside[t] = ins;
            if ins {
                self.inside_count += 1;
            }
        }
    }

    fn encroached(&self, s: u32) -> Result<bool, Refusal> {
        let sub = self.subs[s as usize];
        let (t, i) = self.find_edge(sub.a, sub.b).ok_or(Refusal::Crowded { a: (sub.li, sub.si), b: (sub.li, sub.si) })?;
        let (pa, pb) = (self.pts[sub.a as usize], self.pts[sub.b as usize]);
        let n = self.tn[t as usize][i];
        for x in [t, n] {
            if x == NONE || !self.inside[x as usize] {
                continue;
            }
            let apex = self.tv[x as usize].iter().copied().find(|&v| v != sub.a && v != sub.b).unwrap_or(sub.a);
            let p = self.pts[apex as usize];
            if (pa - p).dot(pb - p) < 0.0 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn bad(&self, t: u32, size: Size<'_>) -> bool {
        let v = self.tv[t as usize];
        let (a, b, c) = (self.pts[v[0] as usize], self.pts[v[1] as usize], self.pts[v[2] as usize]);
        let (la, lb, lc) = ((b - c).mag_sq(), (c - a).mag_sq(), (a - b).mag_sq());
        let area2 = (b - a).cross(c - a);
        if !(area2 > 0.0) {
            return false;
        }
        // R^2 = la lb lc / (4 area)^2 with 4 area = 2 area2.
        let r2 = la * lb * lc / (4.0 * area2 * area2);
        let lmin = la.min(lb).min(lc);
        let s = libm::sin(MIN_ANGLE_DEG.to_radians());
        // The size test: circumradius above h / sqrt(3), the equilateral of edge h; h the field at the centroid.
        let h = match size {
            Size::Uniform(h) => h,
            Size::Field(f) => f.at((a + b + c) / 3.0),
            Size::Point(f) => f((a + b + c) / 3.0),
        };
        lmin < 4.0 * r2 * s * s || r2 > h * h / 3.0
    }

    fn circumcentre(&self, t: u32) -> Vec2 {
        let v = self.tv[t as usize];
        let a = self.pts[v[0] as usize];
        let (b, c) = (self.pts[v[1] as usize] - a, self.pts[v[2] as usize] - a);
        let d = 2.0 * (b.x * c.y - b.y * c.x);
        let (bb, cc) = (b.mag_sq(), c.mag_sq());
        a + Vec2::new((c.y * bb - b.y * cc) / d, (b.x * cc - c.x * bb) / d)
    }

    fn queue_fresh(&self, segq: &mut VecDeque<u32>, triq: &mut VecDeque<u32>) {
        for &t in &self.fresh {
            if self.inside[t as usize] {
                triq.push_back(t);
            }
            for i in 0..3 {
                let s = self.ts[t as usize][i];
                if s != NONE {
                    segq.push_back(s);
                }
            }
        }
    }

    fn split(&mut self, s: u32, segq: &mut VecDeque<u32>, triq: &mut VecDeque<u32>) -> Result<(), Refusal> {
        let sub = self.subs[s as usize];
        let crowd = Refusal::Crowded { a: (sub.li, sub.si), b: (sub.li, sub.si) };
        let (t, i) = self.find_edge(sub.a, sub.b).ok_or(crowd)?;
        let n = self.tn[t as usize][i];
        self.ts[t as usize][i] = NONE;
        if n != NONE {
            let j = self.edge_of(n, sub.a, sub.b);
            self.ts[n as usize][j] = NONE;
        }
        self.subs[s as usize].live = false;
        let tm = 0.5 * (sub.t0 + sub.t1);
        let m = self.seg_at(sub.li, sub.si, tm);
        let v = self.tv[t as usize];
        let (e0, e1) = (self.pts[v[(i + 1) % 3] as usize], self.pts[v[(i + 2) % 3] as usize]);
        let start = if o2(e0, e1, m)? >= 0 || n == NONE { t } else { n };
        let tc = match self.locate(m, start, true)? {
            Loc::In(tc) => tc,
            Loc::Blocked(b) => {
                let o = self.subs[b as usize];
                return Err(Refusal::Crowded { a: (sub.li, sub.si), b: (o.li, o.si) });
            }
        };
        let cav = self.cavity(m, tc)?;
        let pid = self.insert_with(m, &cav)?;
        let fresh = core::mem::take(&mut self.fresh);
        self.mark_sub(Sub { b: pid, t1: tm, live: true, ..sub })?;
        self.mark_sub(Sub { a: pid, t0: tm, live: true, ..sub })?;
        self.fresh = fresh;
        self.queue_fresh(segq, triq);
        Ok(())
    }

    /// CROSS-SHARP (SR1713): `given` inserted, each looked for from the one before it.
    fn give(&mut self, given: &[Vec2]) -> Result<(), Refusal> {
        for &p in given {
            let Loc::In(t) = self.locate(p, self.last, false)? else { continue };
            if self.inside[t as usize] && !self.tv[t as usize].iter().any(|&v| self.pts[v as usize] == p) {
                let cav = self.cavity(p, t)?;
                self.insert_with(p, &cav)?;
            }
        }
        Ok(())
    }

    fn ruppert(&mut self, h: Size<'_>) -> Result<(), Refusal> {
        let mut segq: VecDeque<u32> = (0..self.subs.len() as u32).collect();
        let mut triq: VecDeque<u32> = (0..self.tv.len() as u32).filter(|&t| self.alive[t as usize] && self.inside[t as usize]).collect();
        loop {
            if let Some(s) = segq.pop_front() {
                if self.subs[s as usize].live && self.encroached(s)? {
                    if self.frozen {
                        self.withheld.insert(s);
                    } else {
                        self.split(s, &mut segq, &mut triq)?;
                    }
                }
                continue;
            }
            let Some(t) = triq.pop_front() else { break };
            let ti = t as usize;
            if !self.alive[ti] || !self.inside[ti] || !self.bad(t, h) {
                continue;
            }
            let c = self.circumcentre(t);
            if !c.is_finite() {
                return Err(Refusal::Undecidable);
            }
            match self.locate(c, t, true)? {
                Loc::Blocked(s) if self.frozen => {
                    self.withheld.insert(s);
                }
                Loc::Blocked(s) => {
                    self.split(s, &mut segq, &mut triq)?;
                    if self.alive[ti] {
                        triq.push_back(t);
                    }
                }
                Loc::In(tc) => {
                    let cav = self.cavity(c, tc)?;
                    let mut enc: Vec<u32> = Vec::new();
                    for &x in &cav {
                        for i in 0..3 {
                            let s = self.ts[x as usize][i];
                            if s == NONE || enc.contains(&s) {
                                continue;
                            }
                            let sub = self.subs[s as usize];
                            let (pa, pb) = (self.pts[sub.a as usize], self.pts[sub.b as usize]);
                            if (pa - c).dot(pb - c) < 0.0 {
                                enc.push(s);
                            }
                        }
                    }
                    if enc.is_empty() {
                        self.insert_with(c, &cav)?;
                        self.queue_fresh(&mut segq, &mut triq);
                    } else if self.frozen {
                        self.withheld.extend(enc);
                    } else {
                        for s in enc {
                            if self.subs[s as usize].live {
                                self.split(s, &mut segq, &mut triq)?;
                            }
                        }
                        if self.alive[ti] {
                            triq.push_back(t);
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn output(&self) -> Tri2 {
        let mut map = vec![NONE; self.pts.len()];
        let mut nodes = Vec::new();
        let mut tris = Vec::new();
        for t in 0..self.tv.len() {
            if !(self.alive[t] && self.inside[t]) {
                continue;
            }
            let mut tri = [0u32; 3];
            for (k, &v) in self.tv[t].iter().enumerate() {
                if map[v as usize] == NONE {
                    map[v as usize] = nodes.len() as u32;
                    nodes.push(self.pts[v as usize]);
                }
                tri[k] = map[v as usize];
            }
            tris.push(tri);
        }
        let mut boundary = Vec::new();
        for sub in self.subs.iter().filter(|s| s.live) {
            let seg = &self.loops[sub.li as usize][sub.si as usize];
            boundary.push(BoundaryEdge2 {
                a: map[sub.a as usize],
                b: map[sub.b as usize],
                loop_: sub.li,
                segment: sub.si,
                src: seg.src,
                t0: sub.t0,
                t1: sub.t1,
                mid: seg.at(0.5 * (sub.t0 + sub.t1)),
            });
        }
        let min_angle_deg = tris.iter().map(|t| min_angle(nodes[t[0] as usize], nodes[t[1] as usize], nodes[t[2] as usize])).fold(180.0, f64::min);
        Tri2 { nodes, tris, boundary, min_angle_deg }
    }
}

/// The smallest angle of a triangle, in degrees.
pub(crate) fn min_angle(a: Vec2, b: Vec2, c: Vec2) -> f64 {
    let ang = |p: Vec2, q: Vec2, r: Vec2| {
        let (u, v) = (q - p, r - p);
        libm::atan2(libm::fabs(u.cross(v)), u.dot(v))
    };
    ang(a, b, c).min(ang(b, c, a)).min(ang(c, a, b)).to_degrees()
}
