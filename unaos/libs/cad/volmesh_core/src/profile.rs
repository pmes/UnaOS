//! The profile, read once: validation (closure, degenerate segments, corners, self-intersection, orientation, hole
//! containment), the piece counts at h (with [`MAX_ARC_STEP`] refusing a hole too small for h), the a-priori size
//! estimate, and the initial boundary pieces with every node ON its curve (and the chord-crossing check, `Crowded`).

use crate::{Entity, MAX_ARC_STEP, MIN_CORNER_DEG, Refusal};
use alloc::vec;
use alloc::vec::Vec;
use brep_core::section::Section;
use brep_core::{Frame, Surface};
use core::f64::consts::{PI, TAU};
use geom_core::{
    Arc2, Circle2, CircleCircle, Line2, LineCircle, Predicate, SegSeg2, Segment2, Tol, Vec2, circle_circle2,
    line_circle2, orient2d, segment_segment2,
};
use sketch_core::{Edge, EntityId, Profile};

/// One profile segment's curve: a line from `from` to `to` (parameter 0..1) or an arc (parameter = angle, from
/// `start` through the signed `sweep`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Curve {
    Line { from: Vec2, to: Vec2 },
    Arc { c: Vec2, r: f64, start: f64, sweep: f64 },
}

/// A profile segment with where it sits: its loop (0 = outer), its index in the loop and its sketch entity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seg {
    pub curve: Curve,
    pub src: EntityId,
    pub loop_: u32,
    pub index: u32,
    /// A line whose nodes do not run evenly along it, or whose path between its ends is a curve of a brep face.
    pub warp: Option<Warp>,
}

/// How a [`Seg`] whose curve is a line between its ends really runs, its parameter still 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Warp {
    /// VOLMESH-SPHERE (SR1566): a meridian in a sphere's stereographic domain (surface.rs `Dom::Stereo`): a 2D line along a
    /// ray whose parameter runs evenly in the colatitude, (that at `from`, that at `to`), so a node sits at tan(half of it).
    Ray(f64, f64),
    /// DRILL-POINT (LEDGER SR1675): a ruling of a cone in the picture from its tip (surface.rs `Dom::Tip`): even in the distance from
    /// the tip, (that at `from`, that at `to`), so a node sits at that distance to the power `e`.
    Ruling(f64, f64, f64),
    /// CROSS-MESH (LEDGER SR1604), CONIC-MESH (SR1673): the curve a cut leaves on a round face (brep_core `Section`: two
    /// cylinders' crossing, a flat's ellipse on a cylinder, its conic on a cone), drawn in that face unrolled (surface.rs
    /// `Dom::Rev`): the edge's parameter from `ta` to `tb`, evenly, `k` the unrolled length per radian (signed), `x0` its place
    /// at `ta`. Exact at every parameter.
    Cross { c: Section, on: Surface, k: f64, x0: f64, ta: f64, tb: f64 },
    /// CONIC-MESH (SR1673): the same edge drawn in the flat face it bounds, `f` that face's 2D frame.
    Flat { c: Section, f: Frame, ta: f64, tb: f64 },
}

impl Seg {
    pub fn range(&self) -> (f64, f64) {
        match self.curve {
            Curve::Line { .. } => (0.0, 1.0),
            Curve::Arc { start, sweep, .. } => (start, start + sweep),
        }
    }
    /// The point at parameter `t` (sketch_core's own formula for arcs, so the ends meet the sketch's points).
    pub fn at(&self, t: f64) -> Vec2 {
        match self.curve {
            Curve::Line { from, to } => {
                if t == 0.0 {
                    from
                } else if t == 1.0 {
                    to
                } else {
                    match self.warp {
                        Some(Warp::Ray(a, b)) => {
                            let w = |c: f64| libm::tan(0.5 * c);
                            from + (to - from) * ((w(a + (b - a) * t) - w(a)) / (w(b) - w(a)))
                        }
                        Some(Warp::Ruling(a, b, e)) => {
                            let w = |s: f64| libm::pow(s, e);
                            from + (to - from) * ((w(a + (b - a) * t) - w(a)) / (w(b) - w(a)))
                        }
                        Some(Warp::Cross { c, on, k, x0, ta, tb }) => {
                            let (o, te) = (c.on(on.frame()), ta + (tb - ta) * t);
                            Vec2::new(x0 + k * o.du(ta, te), crate::surface::s_of(&on, libm::fabs(k), o.v(te)))
                        }
                        Some(Warp::Flat { c, f, ta, tb }) => {
                            let d = c.point(ta + (tb - ta) * t) - f.o;
                            Vec2::new(d.dot(f.x), d.dot(f.y))
                        }
                        None => from + (to - from) * t,
                    }
                }
            }
            Curve::Arc { c, r, .. } => Vec2::new(c.x + r * libm::cos(t), c.y + r * libm::sin(t)),
        }
    }
    pub fn start(&self) -> Vec2 {
        self.at(self.range().0)
    }
    pub fn end(&self) -> Vec2 {
        self.at(self.range().1)
    }
    /// The direction of travel at `t` (not normalised).
    pub fn tangent(&self, t: f64) -> Vec2 {
        match self.warp {
            Some(Warp::Cross { c, on, k, ta, tb, .. }) => {
                let (o, te) = (c.on(on.frame()), ta + (tb - ta) * t);
                let (du, dv) = o.speed(te);
                return Vec2::new(k * du, dv * crate::surface::ds_of(&on, libm::fabs(k), o.v(te))) * (tb - ta);
            }
            Some(Warp::Flat { c, f, ta, tb }) => {
                let d = crate::surface::section_at(&c, ta + (tb - ta) * t).1;
                return Vec2::new(d.dot(f.x), d.dot(f.y)) * (tb - ta);
            }
            _ => {}
        }
        match self.curve {
            Curve::Line { from, to } => to - from,
            Curve::Arc { r, sweep, .. } => Vec2::new(-libm::sin(t), libm::cos(t)) * (r * sweep.signum()),
        }
    }
    pub fn name(&self) -> (u32, u32) {
        (self.loop_, self.index)
    }
    /// The signed area term of this segment in its loop (Green: the chord's shoelace term plus an arc's circular
    /// segment r^2 / 2 (phi - sin phi)).
    fn area_term(&self) -> f64 {
        let chord = self.start().cross(self.end()) * 0.5;
        match self.curve {
            Curve::Line { .. } => chord,
            Curve::Arc { r, sweep, .. } => chord + r * r * 0.5 * (sweep - libm::sin(sweep)),
        }
    }
}

pub(crate) type Loops = Vec<Vec<Seg>>;

fn o2(a: Vec2, b: Vec2, c: Vec2) -> Result<i8, Refusal> {
    match orient2d(a, b, c) {
        Predicate::Positive => Ok(1),
        Predicate::Negative => Ok(-1),
        Predicate::Zero => Ok(0),
        Predicate::Uncertain(_) => Err(Refusal::Undecidable),
    }
}

/// Read the profile into segments and validate it, refusing by name in the order: empty, degenerate, open, corner,
/// self-intersection, orientation, hole containment.
pub(crate) fn validate(p: &Profile, tol: Tol) -> Result<Loops, Refusal> {
    let mut loops: Loops = Vec::new();
    for (li, l) in core::iter::once(&p.outer).chain(p.holes.iter()).enumerate() {
        if l.edges.is_empty() {
            return Err(Refusal::EmptyProfile);
        }
        let row = l
            .edges
            .iter()
            .enumerate()
            .map(|(si, e)| {
                let curve = match *e {
                    Edge::Line { from, to, .. } => Curve::Line { from, to },
                    Edge::Arc { arc, .. } => Curve::Arc { c: arc.centre, r: arc.radius, start: arc.start, sweep: arc.sweep },
                };
                Seg { curve, src: e.src(), loop_: li as u32, index: si as u32, warp: None }
            })
            .collect();
        loops.push(row);
    }
    for l in &loops {
        for s in l {
            let finite = match s.curve {
                Curve::Line { from, to } => from.is_finite() && to.is_finite(),
                Curve::Arc { c, r, start, sweep } => c.is_finite() && r.is_finite() && start.is_finite() && sweep.is_finite(),
            };
            if !finite {
                return Err(Refusal::BadParam("non-finite profile coordinate"));
            }
            let bad = match s.curve {
                Curve::Line { from, to } => (to - from).mag() <= tol.lin,
                Curve::Arc { r, sweep, .. } => r <= tol.lin || libm::fabs(sweep) <= tol.ang || libm::fabs(sweep) > TAU + tol.ang,
            };
            if bad {
                return Err(Refusal::DegenerateSegment { loop_: s.loop_, segment: s.index });
            }
        }
    }
    for l in &loops {
        let n = l.len();
        for i in 0..n {
            let gap = (l[i].end() - l[(i + 1) % n].start()).mag();
            if gap > tol.lin {
                return Err(Refusal::OpenLoop { loop_: l[i].loop_, segment: l[i].index, gap });
            }
        }
    }
    for l in &loops {
        let n = l.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (&l[i], &l[(i + 1) % n]);
            let tin = a.tangent(a.range().1);
            let tout = b.tangent(b.range().0);
            let turn = libm::atan2(tin.cross(tout), tin.dot(tout));
            let degrees = (PI - turn) * 180.0 / PI;
            if degrees < MIN_CORNER_DEG {
                return Err(Refusal::SharpCorner { loop_: b.loop_, vertex: b.index, degrees });
            }
        }
    }
    self_intersection(&loops, tol)?;
    for l in &loops {
        let area: f64 = l.iter().map(Seg::area_term).sum();
        let li = l[0].loop_;
        if (li == 0 && !(area > 0.0)) || (li > 0 && !(area < 0.0)) {
            return Err(Refusal::Orientation { loop_: li });
        }
    }
    let polys: Vec<Vec<Vec2>> = loops.iter().map(|l| sampled(l)).collect();
    for h in 1..loops.len() {
        let q = loops[h][0].start();
        let outside_outer = !contains(&polys[0], q);
        let in_other = (1..loops.len()).any(|o| o != h && contains(&polys[o], q));
        if outside_outer || in_other {
            return Err(Refusal::HoleOutside { hole: h as u32 });
        }
    }
    Ok(loops)
}

/// A loop as a polygon for the containment test only: lines by their start, arcs at 256 samples per turn.
pub(crate) fn sampled(l: &[Seg]) -> Vec<Vec2> {
    let mut out = Vec::new();
    for s in l {
        let (t0, t1) = s.range();
        let k = match s.curve {
            Curve::Line { .. } => 1,
            Curve::Arc { sweep, .. } => (libm::ceil(libm::fabs(sweep) * 256.0 / TAU) as usize).max(2),
        };
        for i in 0..k {
            out.push(s.at(t0 + (t1 - t0) * (i as f64) / (k as f64)));
        }
    }
    out
}

/// Even-odd containment of `p` in a polygon.
pub(crate) fn contains(poly: &[Vec2], p: Vec2) -> bool {
    let n = poly.len();
    let mut inside = false;
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn on_line(p: Vec2, from: Vec2, to: Vec2, tol: Tol) -> bool {
    let d = to - from;
    let l2 = d.mag_sq();
    let t = (p - from).dot(d) / l2;
    let slack = tol.lin / libm::sqrt(l2);
    t >= -slack && t <= 1.0 + slack
}

fn on_arc(p: Vec2, c: Vec2, r: f64, start: f64, sweep: f64, tol: Tol) -> bool {
    let th = libm::atan2(p.y - c.y, p.x - c.x);
    let ang = (tol.lin / r).max(tol.ang);
    Arc2 { centre: c, radius: r, start, sweep }.contains_angle(th, Tol { lin: tol.lin, ang })
}

/// Every point where two segments meet (an overlap contributes its ends and its middle).
fn contacts(a: &Seg, b: &Seg, tol: Tol) -> Result<Vec<Vec2>, Refusal> {
    let mut out = Vec::new();
    match (a.curve, b.curve) {
        (Curve::Line { from: p0, to: p1 }, Curve::Line { from: q0, to: q1 }) => {
            match segment_segment2(&Segment2 { a: p0, b: p1 }, &Segment2 { a: q0, b: q1 }, tol) {
                Ok(SegSeg2::Disjoint) => {}
                Ok(SegSeg2::Point(p)) => out.push(p),
                Ok(SegSeg2::Overlap(p, q)) => {
                    out.push(p);
                    out.push(q);
                    out.push((p + q) * 0.5);
                }
                Err(_) => return Err(Refusal::Undecidable),
            }
        }
        (Curve::Line { from, to }, Curve::Arc { c, r, start, sweep })
        | (Curve::Arc { c, r, start, sweep }, Curve::Line { from, to }) => {
            let line = Line2::through(from, to).map_err(|_| Refusal::Undecidable)?;
            let circle = Circle2::new(c, r).map_err(|_| Refusal::Undecidable)?;
            let pts = match line_circle2(&line, &circle, tol) {
                LineCircle::Two(p, q) => vec![p, q],
                LineCircle::Tangent(p) => vec![p],
                LineCircle::Miss => vec![],
            };
            for p in pts {
                if on_line(p, from, to, tol) && on_arc(p, c, r, start, sweep, tol) {
                    out.push(p);
                }
            }
        }
        (Curve::Arc { c: c1, r: r1, start: s1, sweep: w1 }, Curve::Arc { c: c2, r: r2, start: s2, sweep: w2 }) => {
            let ca = Circle2::new(c1, r1).map_err(|_| Refusal::Undecidable)?;
            let cb = Circle2::new(c2, r2).map_err(|_| Refusal::Undecidable)?;
            match circle_circle2(&ca, &cb, tol) {
                CircleCircle::Two(p, q) => {
                    for x in [p, q] {
                        if on_arc(x, c1, r1, s1, w1, tol) && on_arc(x, c2, r2, s2, w2, tol) {
                            out.push(x);
                        }
                    }
                }
                CircleCircle::Tangent(p) => {
                    if on_arc(p, c1, r1, s1, w1, tol) && on_arc(p, c2, r2, s2, w2, tol) {
                        out.push(p);
                    }
                }
                CircleCircle::Coincident => {
                    // Overlap on one circle: either arc's ends or middle on the other.
                    for (s, (c, r, st, sw)) in [(a, (c2, r2, s2, w2)), (b, (c1, r1, s1, w1))] {
                        let (t0, t1) = s.range();
                        for x in [s.at(t0), s.at(0.5 * (t0 + t1)), s.at(t1)] {
                            if on_arc(x, c, r, st, sw, tol) {
                                out.push(x);
                            }
                        }
                    }
                }
                CircleCircle::Separate | CircleCircle::Contained => {}
            }
        }
    }
    Ok(out)
}

fn self_intersection(loops: &Loops, tol: Tol) -> Result<(), Refusal> {
    let all: Vec<&Seg> = loops.iter().flatten().collect();
    for i in 0..all.len() {
        for j in (i + 1)..all.len() {
            let (a, b) = (all[i], all[j]);
            let mut shared: Vec<Vec2> = Vec::new();
            if a.loop_ == b.loop_ {
                let n = loops[a.loop_ as usize].len() as u32;
                if b.index == a.index + 1 {
                    shared.push(a.end());
                }
                if a.index == 0 && b.index == n - 1 {
                    shared.push(a.start());
                }
            }
            for p in contacts(a, b, tol)? {
                if !shared.iter().any(|s| (p - *s).mag() <= tol.lin) {
                    return Err(Refusal::SelfIntersection { a: a.name(), b: b.name() });
                }
            }
        }
    }
    Ok(())
}

/// The number of pieces each segment gets at h: a line ceil(L / h), an arc ceil(r |phi| / h) equal angle steps,
/// refusing MeshTooCoarse when an arc step would exceed [`MAX_ARC_STEP`]. Nothing per piece is allocated.
pub(crate) fn piece_counts(loops: &Loops, h: f64, tol: Tol) -> Result<Vec<Vec<u64>>, Refusal> {
    let mut out = Vec::new();
    for l in loops {
        let mut row = Vec::new();
        for s in l {
            let k = match s.curve {
                Curve::Line { from, to } => libm::ceil((to - from).mag() / h).max(1.0),
                Curve::Arc { r, sweep, .. } => {
                    let phi = libm::fabs(sweep);
                    let k = libm::ceil(r * phi / h).max(1.0);
                    if phi / k > MAX_ARC_STEP + tol.ang {
                        let kmin = libm::ceil((phi - tol.ang) / MAX_ARC_STEP).max(1.0);
                        let entity = Entity::Segment { loop_: s.loop_, segment: s.index, src: s.src };
                        return Err(Refusal::MeshTooCoarse { entity, h, max_h: r * phi / kmin });
                    }
                    k
                }
            };
            row.push(if k >= 1.8e19 { u64::MAX } else { k as u64 });
        }
        out.push(row);
    }
    Ok(out)
}

/// The a-priori element estimate: `factor` x (ceil(material area / (sqrt(3) / 4 h^2)) + boundary nodes), saturating.
pub(crate) fn estimate(loops: &Loops, counts: &[Vec<u64>], h: f64, factor: u64) -> u64 {
    let area: f64 = loops.iter().map(|l| l.iter().map(Seg::area_term).sum::<f64>()).sum();
    let tri = libm::sqrt(3.0) / 4.0 * h * h;
    let nodes: f64 = counts.iter().flatten().map(|&k| k as f64).sum();
    let est = (libm::ceil(libm::fabs(area) / tri) + nodes) * factor as f64;
    if !(est < 1.8e19) { u64::MAX } else { est as u64 }
}

/// One boundary piece: nodes `a` -> `b` (indices into [`Pieces::nodes`]) on segment (`li`, `si`) between curve
/// parameters `t0` and `t1`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    pub a: u32,
    pub b: u32,
    pub li: u32,
    pub si: u32,
    pub t0: f64,
    pub t1: f64,
    /// VOLMESH-SPHERE (SR1566): a slit: material on both sides (a full-turn cap's seam, run out to the pole and back).
    pub slit: bool,
}

pub(crate) struct Pieces {
    pub nodes: Vec<Vec2>,
    pub list: Vec<Piece>,
}

/// The uniform node parameters of every segment: k + 1 values t0 + (t1 - t0) i / k, the ends exactly t0 and t1.
pub(crate) fn uniform_params(loops: &Loops, counts: &[Vec<u64>]) -> Vec<Vec<Vec<f64>>> {
    loops
        .iter()
        .enumerate()
        .map(|(li, l)| {
            l.iter()
                .enumerate()
                .map(|(si, s)| {
                    let k = counts[li][si];
                    let (t0, t1) = s.range();
                    let mut ts = Vec::new();
                    ts.push(t0);
                    for i in 1..k {
                        ts.push(t0 + (t1 - t0) * (i as f64) / (k as f64));
                    }
                    ts.push(t1);
                    ts
                })
                .collect()
        })
        .collect()
}

/// The initial boundary nodes (each ON its curve; a segment's end is the next segment's start node) and pieces in
/// loop order, from each segment's node parameters (`params[li][si]`, increasing along the segment, first exactly t0
/// and last exactly t1: the uniform list from [`uniform_params`], the graded one from the size field, `size.rs`);
/// `Crowded` when two non-adjacent pieces' chords meet (exact orient2d).
pub(crate) fn pieces(loops: &Loops, params: &[Vec<Vec<f64>>], _tol: Tol) -> Result<Pieces, Refusal> {
    let mut nodes = Vec::new();
    let mut list = Vec::new();
    for (li, l) in loops.iter().enumerate() {
        let first = nodes.len() as u32;
        let mut row: Vec<(u32, u32, f64, f64)> = Vec::new();
        for (si, s) in l.iter().enumerate() {
            for w in params[li][si].windows(2) {
                let (ta, tb) = (w[0], w[1]);
                nodes.push(s.at(ta));
                row.push((li as u32, si as u32, ta, tb));
            }
        }
        let n = row.len() as u32;
        for (j, &(li, si, ta, tb)) in row.iter().enumerate() {
            let j = j as u32;
            list.push(Piece { a: first + j, b: first + (j + 1) % n, li, si, t0: ta, t1: tb, slit: false });
        }
    }
    crowded(&nodes, &list)?;
    Ok(Pieces { nodes, list })
}

fn crowded(nodes: &[Vec2], list: &[Piece]) -> Result<(), Refusal> {
    let bb: Vec<(f64, f64, f64, f64)> = list
        .iter()
        .map(|p| {
            let (a, b) = (nodes[p.a as usize], nodes[p.b as usize]);
            (a.x.min(b.x), a.x.max(b.x), a.y.min(b.y), a.y.max(b.y))
        })
        .collect();
    let mut order: Vec<usize> = (0..list.len()).collect();
    order.sort_by(|&i, &j| bb[i].0.total_cmp(&bb[j].0).then(i.cmp(&j)));
    for (oi, &i) in order.iter().enumerate() {
        for &j in &order[oi + 1..] {
            if bb[j].0 > bb[i].1 {
                break;
            }
            if bb[j].2 > bb[i].3 || bb[i].2 > bb[j].3 {
                continue;
            }
            let (p, q) = (list[i], list[j]);
            let shares = p.a == q.a || p.a == q.b || p.b == q.a || p.b == q.b;
            if shares {
                // Adjacent pieces meet only at their shared node unless they fold back onto each other.
                let (s, x, y) = if p.b == q.a {
                    (p.b, p.a, q.b)
                } else if q.b == p.a {
                    (p.a, p.b, q.a)
                } else {
                    continue;
                };
                let (ns, nx, ny) = (nodes[s as usize], nodes[x as usize], nodes[y as usize]);
                if o2(nx, ns, ny)? == 0 && (nx - ns).dot(ny - ns) > 0.0 {
                    return Err(Refusal::Crowded { a: (p.li, p.si), b: (q.li, q.si) });
                }
                continue;
            }
            let (a, b, c, d) = (nodes[p.a as usize], nodes[p.b as usize], nodes[q.a as usize], nodes[q.b as usize]);
            if segments_meet(a, b, c, d)? {
                return Err(Refusal::Crowded { a: (p.li, p.si), b: (q.li, q.si) });
            }
        }
    }
    Ok(())
}

/// Whether the closed segments ab and cd share a point (exact).
fn segments_meet(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> Result<bool, Refusal> {
    let (o1, o2_, o3, o4) = (o2(a, b, c)?, o2(a, b, d)?, o2(c, d, a)?, o2(c, d, b)?);
    if o1 == 0 && o2_ == 0 {
        // Collinear: overlap of the projections on the dominant axis.
        let key = |p: Vec2| if libm::fabs(b.x - a.x) >= libm::fabs(b.y - a.y) { p.x } else { p.y };
        let (lo1, hi1) = (key(a).min(key(b)), key(a).max(key(b)));
        let (lo2, hi2) = (key(c).min(key(d)), key(c).max(key(d)));
        return Ok(lo1 <= hi2 && lo2 <= hi1);
    }
    let within = |o: i8, p: Vec2, q: Vec2, x: Vec2| {
        o == 0 && x.x >= p.x.min(q.x) && x.x <= p.x.max(q.x) && x.y >= p.y.min(q.y) && x.y <= p.y.max(q.y)
    };
    if within(o1, a, b, c) || within(o2_, a, b, d) || within(o3, c, d, a) || within(o4, c, d, b) {
        return Ok(true);
    }
    Ok(o1 * o2_ < 0 && o3 * o4 < 0)
}
