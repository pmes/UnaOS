//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's sweep (SWEEP-PATH, LEDGER SR1629): a profile carried square along a
//! flat path of straight runs and arcs: a pipe elbow with its legs, a bail handle, a bent bar, a mitred frame.
//!
//! A straight run is an extrude and an arc a part turn, each built by its own builder on the profile read in the path's moving
//! frame (x to the left of travel in the path's plane, y its normal, z the way of travel); a flat path never twists it. The runs
//! are then joined into one shell: the end ring of one IS the start ring of the next, and the caps between them are never made.
//! No boolean, no approximation. Walls are planes, cylinders, cones, spheres and tori, and by Pappus
//!
//!   V = A (sum of the straight lengths + sum over the arcs of angle x (R - b)),
//!
//! b the centroid's distance from the path toward the arc's centre (tests/sweep_path.rs).
//!
//! SWEEP-MITRE (LEDGER SR1651): two straight runs may meet in a corner. Both end on the plane that halves it: at x left of the path a
//! run stops x tan(turn / 2) short, and the next starts that much late ([`mitre`]). A line of the outline stays a line there, an arc
//! becomes an ellipse at the same parameter, so the walls keep their planes and cylinders and the new edges are exact.
//!
//! THE WORDS. The wall that outline entity e sweeps along path entity p carries `Source::Swept { op: Sweep, entity: name(e, p) }`,
//! `name` the caller's (doc_core spells it `[swept sweep p.e]`), so a wall keeps its word when a run is added before it. The two
//! ends are `[sweep cap_start 0 0]` and `[sweep cap_end 0 0]`.
//!
//! REFUSED, each in a sentence: a path that is not one open chain ([`SWEEP_CHAIN`]) or closes ([`SWEEP_CLOSED`]); a corner beside an
//! arc ([`SWEEP_CORNER`]: a flat across a torus has no exact edge); a run too short for its corners ([`Refusal::SweepRun`]); a path that starts off the profile's plane or not square to
//! it ([`SWEEP_START`]); a bend no wider than the profile reaches toward its centre ([`Refusal::SweepBend`]); a path that brings
//! the profile back into itself ([`SWEEP_MEETS`]: the strip it covers in the path's plane is simple exactly when its boundary
//! is, so the boundary's pieces are tried pair by pair).

use crate::Refusal;
use crate::build::{NO_OVAL, Seg2, check_loops, extrude_loops, loops_of, reach_along, reverse_loop, revolve_loops};
use crate::classify::seg_dist;
use crate::curve::{Curve, Frame};
use crate::names::Source;
use crate::surface::Surface;
use crate::topo::{Brep, Name, OpKind, Role};
use alloc::vec;
use alloc::vec::Vec;
use geom_core::{Arc2, Circle2, CircleCircle, Line2, LineCircle, LineLine2, Tol, Vec2, Vec3, circle_circle2, line_circle2, line_line2};
use sketch_core::{Edge, EntityId, Profile};

pub const SWEEP_CHAIN: &str = "the path must be one chain of lines and arcs, each starting where the last one ends, with two free ends";
pub const SWEEP_CLOSED: &str = "the path closes on itself, which is not built yet; leave a gap, or make it in two sweeps, or use a revolve for a ring";
pub const SWEEP_CORNER: &str = "the path has a corner at the end of an arc; only two straight runs can meet in a corner: make the arc tangent to its neighbour, or put a straight run between";
pub const SWEEP_START: &str = "the path must start on the profile's plane and leave it squarely: move the profile's sketch to one end of the path, facing along it";
pub const SWEEP_MEETS: &str = "the path brings the profile back into itself; move the runs apart or make the profile smaller";
pub const SWEEP_ROUND: &str = "a bend is so tight that its centre passes a rounded side of the profile; make the bend wider";

fn left(d: Vec2) -> Vec2 {
    Vec2::new(-d.y, d.x)
}

fn back(e: &Edge) -> Edge {
    match *e {
        Edge::Line { from, to, src } => Edge::Line { from: to, to: from, src },
        Edge::Arc { arc, src } => Edge::Arc { arc: Arc2 { start: arc.start + arc.sweep, sweep: -arc.sweep, ..arc }, src },
    }
}

/// The unit way of travel at an edge's start and end.
fn heads(e: &Edge) -> Result<(Vec2, Vec2), Refusal> {
    Ok(match e {
        Edge::Line { from, to, .. } => {
            let d = (*to - *from).normalize()?;
            (d, d)
        }
        Edge::Arc { arc: k, .. } => {
            let s = k.sweep.signum();
            let h = |t: f64| left(Vec2::new(libm::cos(t), libm::sin(t))) * s;
            (h(k.start), h(k.start + k.sweep))
        }
    })
}

/// The edges, in any order and either way round, as one open chain from one free end to the other.
fn chain(edges: &[Edge], tol: Tol) -> Result<Vec<Edge>, Refusal> {
    let same = |a: Vec2, b: Vec2| (a - b).mag() <= tol.lin;
    let ends = |e: &Edge| [e.start(), e.end()];
    let free = |p: Vec2, but: usize| edges.iter().enumerate().all(|(i, e)| i == but || !ends(e).iter().any(|q| same(*q, p)));
    if edges.is_empty() {
        return Err(Refusal::Unsupported(SWEEP_CHAIN));
    }
    if edges.iter().any(|e| same(e.start(), e.end())) {
        return Err(Refusal::Unsupported(SWEEP_CLOSED));
    }
    let first = (0..edges.len()).find_map(|i| {
        if free(edges[i].start(), i) {
            Some((i, edges[i]))
        } else if free(edges[i].end(), i) {
            Some((i, back(&edges[i])))
        } else {
            None
        }
    });
    let mut left_over: Vec<Edge> = edges.to_vec();
    let mut out = match first {
        Some((i, e)) => {
            left_over.remove(i);
            vec![e]
        }
        None => return Err(Refusal::Unsupported(SWEEP_CLOSED)),
    };
    while !left_over.is_empty() {
        let at = out[out.len() - 1].end();
        let next: Vec<usize> = (0..left_over.len()).filter(|&i| ends(&left_over[i]).iter().any(|q| same(*q, at))).collect();
        let [i] = next[..] else { return Err(Refusal::Unsupported(SWEEP_CHAIN)) };
        let e = left_over.remove(i);
        out.push(if same(e.start(), at) { e } else { back(&e) });
    }
    Ok(out)
}

/// The profile placed by `frame`, carried along `path` (edges of a sketch placed by `path_frame`, in any order). `name` gives the
/// source entity of the wall an outline entity sweeps along a path entity (module doc).
pub fn sweep(
    profile: &Profile,
    frame: &Frame,
    path: &[Edge],
    path_frame: &Frame,
    name: &dyn Fn(EntityId, EntityId) -> EntityId,
    tol: Tol,
) -> Result<Brep, Refusal> {
    let (loops, srcs) = loops_of(profile);
    check_loops(&loops, tol)?;
    let run = chain(path, tol)?;
    corners(&run, tol)?;
    // The end the profile stands at (both: the one nearer its outline).
    let place = |q: Vec2| path_frame.at(q.x, q.y, 0.0);
    let turn3 = |d: Vec2| path_frame.x * d.x + path_frame.y * d.y;
    let starts = |r: &[Edge]| -> Result<bool, Refusal> {
        let t = turn3(heads(&r[0])?.0);
        Ok(libm::fabs((place(r[0].start()) - frame.o).dot(frame.z)) <= tol.lin && t.cross(frame.z).mag() <= tol.ang)
    };
    let other: Vec<Edge> = run.iter().rev().map(back).collect();
    let near = |r: &[Edge]| place(r[0].start()).dist(frame.at(loops[0][0].start().x, loops[0][0].start().y, 0.0));
    let run = match (starts(&run)?, starts(&other)?) {
        (true, true) => if near(&other) < near(&run) { other } else { run },
        (true, false) => run,
        (false, true) => other,
        (false, false) => return Err(Refusal::Unsupported(SWEEP_START)),
    };
    // The profile in the moving frame at the start.
    let at = |p: Vec2, d: Vec2| Frame { o: place(p), x: turn3(left(d)), y: path_frame.z, z: turn3(d) };
    let f0 = at(run[0].start(), heads(&run[0])?.0);
    let flat = |v: Vec3| Vec2::new(v.dot(frame.x), v.dot(frame.y));
    let (o, ex, ey) = (flat(f0.o - frame.o), flat(f0.x), flat(f0.y));
    let mut loops: Vec<Vec<Seg2>> = loops.iter().map(|l| l.iter().map(|s| s.mapped(o, ex, ey)).collect()).collect();
    let mut srcs = srcs;
    if ex.cross(ey) < 0.0 {
        loops = loops.iter().map(|l| reverse_loop(l)).collect();
        srcs = srcs.iter().map(|l| l.iter().rev().copied().collect()).collect();
    }
    let (b0, b1) = reach_along(&loops, Vec2::new(1.0, 0.0));
    for e in &run {
        let Edge::Arc { arc: k, .. } = e else { continue };
        let s = k.sweep.signum();
        let reach = if s > 0.0 { b1 } else { -b0 };
        if k.radius <= reach + tol.lin {
            return Err(Refusal::SweepBend { radius: k.radius, reach });
        }
        if loops.iter().flatten().any(|g| matches!(g, Seg2::Arc(c) if s * c.centre.x > k.radius + tol.lin)) {
            return Err(Refusal::Unsupported(SWEEP_ROUND));
        }
    }
    let slopes = corners(&run, tol)?;
    for (e, m) in run.iter().zip(&slopes) {
        let (Edge::Line { from, to, .. }, lean) = (e, m[0] - m[1]) else { continue };
        let (length, needs) = ((*to - *from).mag(), (lean * b0).max(lean * b1));
        if lean != 0.0 && length <= needs + tol.lin {
            return Err(Refusal::SweepRun { length, needs });
        }
    }
    if strip_meets(&run, &slopes, b0, b1, tol)? {
        return Err(Refusal::Unsupported(SWEEP_MEETS));
    }

    let mut join = Join { out: Brep::new(), ring: None, faces: Vec::new() };
    for (r, e) in run.iter().enumerate() {
        let f = at(e.start(), heads(e)?.0);
        let part = match e {
            Edge::Line { from, to, .. } => {
                let b = extrude_loops(&loops, Some(&srcs), &f, f.z, (*to - *from).mag(), None, tol)?;
                if slopes[r] == [0.0, 0.0] { b } else { mitre(b, &f, slopes[r])? }
            }
            Edge::Arc { arc: k, .. } => {
                let s = k.sweep.signum();
                revolve_loops(&loops, Some(&srcs), &f, Vec2::new(s * k.radius, 0.0), Vec2::new(0.0, s), libm::fabs(k.sweep), tol)?
            }
        };
        let turned = matches!(e, Edge::Arc { .. });
        let last = r + 1 == run.len();
        join.add(&part, r as u32, turned, last, &loops, &|x| name(x, e.src()), tol)?;
    }
    let Join { mut out, faces, .. } = join;
    let sh = out.add_shell(faces);
    out.add_solid(vec![sh]);
    Ok(out)
}

/// Per run, how far its start and its end move along it per unit left of the path (SWEEP-MITRE): 0 where it joins smoothly.
fn corners(run: &[Edge], tol: Tol) -> Result<Vec<[f64; 2]>, Refusal> {
    let mut out = vec![[0.0; 2]; run.len()];
    for (i, w) in run.windows(2).enumerate() {
        let (a, b) = (heads(&w[0])?.1, heads(&w[1])?.0);
        let (sin, cos) = (a.cross(b), a.dot(b));
        if libm::fabs(sin) <= tol.ang && cos > 0.0 {
            continue;
        }
        if !matches!((&w[0], &w[1]), (Edge::Line { .. }, Edge::Line { .. })) {
            return Err(Refusal::Unsupported(SWEEP_CORNER));
        }
        if libm::fabs(sin) <= tol.ang {
            return Err(Refusal::Unsupported(SWEEP_MEETS)); // straight back over itself
        }
        let half = sin / (1.0 + cos); // tan(turn / 2)
        (out[i][1], out[i + 1][0]) = (-half, half);
    }
    Ok(out)
}

/// SWEEP-MITRE (SR1651): a straight run `b` (an extrude of the outline in `f`) with its two ends moved onto their corners' planes: a
/// point at x goes m x along the run. The caps are left as they were: a mitred end is never the sweep's own, so [`Join`] drops them.
fn mitre(mut b: Brep, f: &Frame, m: [f64; 2]) -> Result<Brep, Refusal> {
    let slope = |r: Role| if r == Role::CapEnd { m[1] } else { m[0] };
    for v in &mut b.vertices {
        v.p = v.p + f.z * (slope(v.name.role) * (v.p - f.o).dot(f.x));
    }
    for i in 0..b.edges.len() {
        let e = &b.edges[i];
        let k = slope(e.name.role);
        let curve = match &e.curve {
            // The outline's x is the frame's: r (cos t (x + m z) + sin t y), its long axis up the slope.
            Curve::Circle { f: c, r } if k != 0.0 => {
                let long = libm::sqrt(1.0 + k * k);
                let x = (c.x + f.z * k) * (1.0 / long);
                let o = c.o + f.z * (k * (c.o - f.o).dot(f.x));
                Curve::Ellipse { f: Frame { o, x, y: c.y, z: x.cross(c.y) }, a: *r * long, b: *r }
            }
            Curve::Line { .. } => {
                let [p, q] = e.v.map(|v| b.vertices[v as usize].p);
                let d = q - p;
                let e = &mut b.edges[i];
                (e.t0, e.t1) = (0.0, d.mag());
                Curve::Line { o: p, dir: d.normalize()? }
            }
            c => c.clone(),
        };
        b.edges[i].curve = curve;
    }
    // A round wall's box: the ends' least and greatest over its arc.
    for g in &mut b.faces {
        if let (Surface::Cylinder { f: c, r }, Some(uv)) = (g.surface, &mut g.uv) {
            let arc = Seg2::Arc(Arc2 { centre: Vec2::new((c.o - f.o).dot(f.x), 0.0), radius: r, start: uv.u0, sweep: uv.u1 - uv.u0 });
            let (x0, x1) = reach_along(&[vec![arc]], Vec2::new(1.0, 0.0));
            uv.v0 += (m[0] * x0).min(m[0] * x1);
            uv.v1 += (m[1] * x0).max(m[1] * x1);
        }
    }
    Ok(b)
}

/// The shell under construction: its vertices and edges on the last run's end (what the next one starts from).
struct Join {
    out: Brep,
    ring: Option<(Vec<u32>, Vec<u32>)>,
    faces: Vec<u32>,
}

impl Join {
    /// One run's body: its walls, its start cap when it is the first and its end cap when it is the last. A part turn's builder
    /// runs each loop the other way (its own meridian), so its segment j is the outline's n - 1 - j and its vertex j the n - j.
    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, part: &Brep, r: u32, turned: bool, last: bool, loops: &[Vec<Seg2>], name: &dyn Fn(EntityId) -> EntityId, tol: Tol) -> Result<(), Refusal> {
        let base = |li: u32| loops[..li as usize].iter().map(|l| l.len()).sum::<usize>();
        let seg = |li: u32, j: u32| if turned { loops[li as usize].len() - 1 - j as usize } else { j as usize };
        let vert = |li: u32, j: u32| if turned { (loops[li as usize].len() - j as usize) % loops[li as usize].len() } else { j as usize };
        let sweep = |role: Role, a: u32, b: usize| Name { op: OpKind::Sweep, role, a, b: b as u32 };
        // A cap's own names keep the outline's loop and place; a ring between two runs is the run's.
        let cap = |role: Role, li: u32, k: usize| match role {
            Role::CapEnd if !last => sweep(Role::Section, r, base(li) + k),
            _ => sweep(role, li, k),
        };
        let mut vm: Vec<u32> = Vec::with_capacity(part.vertices.len());
        let mut end: (Vec<u32>, Vec<u32>) = (Vec::new(), Vec::new());
        for v in &part.vertices {
            let n = v.name;
            let got = match (&self.ring, n.role) {
                (Some((vs, _)), Role::CapStart) => *vs
                    .iter()
                    .find(|&&w| self.out.vertices[w as usize].p.dist(v.p) <= tol.lin)
                    .ok_or(Refusal::BadRef { what: "sweep ring vertex" })?,
                _ => self.out.add_vertex(cap(n.role, n.a, vert(n.a, n.b)), v.p),
            };
            if n.role == Role::CapEnd {
                end.0.push(got);
            }
            vm.push(got);
        }
        let mut em: Vec<(u32, bool)> = Vec::with_capacity(part.edges.len());
        for e in &part.edges {
            let n = e.name;
            let v = [vm[e.v[0] as usize], vm[e.v[1] as usize]];
            let mid = e.curve.point((e.t0 + e.t1) * 0.5);
            let got = match (&self.ring, n.role) {
                (Some((_, es)), Role::CapStart) => {
                    let hit = es.iter().copied().find(|&x| {
                        let q = &self.out.edges[x as usize];
                        (q.v == v || q.v == [v[1], v[0]]) && q.curve.point((q.t0 + q.t1) * 0.5).dist(mid) <= tol.lin
                    });
                    let x = hit.ok_or(Refusal::BadRef { what: "sweep ring edge" })?;
                    let q = &self.out.edges[x as usize];
                    let tg = |c: &crate::curve::Curve, t: f64| c.tangent(t).unwrap_or(Vec3::ZERO);
                    (x, tg(&q.curve, (q.t0 + q.t1) * 0.5).dot(tg(&e.curve, (e.t0 + e.t1) * 0.5)) < 0.0)
                }
                _ => {
                    let nm = match n.role {
                        Role::CapStart | Role::CapEnd => cap(n.role, n.a, seg(n.a, n.b)),
                        _ => sweep(Role::Sweep, r, base(n.a) + vert(n.a, n.b)),
                    };
                    (self.out.add_edge(nm, e.curve.clone(), e.t0, e.t1, v[0], v[1]), false)
                }
            };
            if n.role == Role::CapEnd {
                end.1.push(got.0);
            }
            em.push(got);
        }
        for (i, f) in part.faces.iter().enumerate() {
            let n = f.name;
            let nm = match n.role {
                Role::CapStart if r > 0 => continue,
                Role::CapEnd if !last => continue,
                Role::CapStart | Role::CapEnd => sweep(n.role, 0, 0),
                _ => sweep(Role::Side, r, base(n.a) + seg(n.a, n.b)),
            };
            let ls: Vec<Vec<(u32, bool)>> = part
                .face_loops(i as u32)
                .map(|lp| {
                    let ces = &part.loops[lp as usize].coedges;
                    ces.iter().map(|&c| part.coedges[c as usize]).map(|c| (em[c.edge as usize].0, c.reversed != em[c.edge as usize].1)).collect()
                })
                .collect();
            let k = self.out.add_face(nm, f.surface, f.reversed, f.uv, &ls);
            if let Source::Swept { entity, .. } = f.src {
                self.out.faces[k as usize].src = Source::Swept { op: OpKind::Sweep, entity: name(entity) };
            }
            self.faces.push(k);
        }
        self.ring = Some(end);
        Ok(())
    }
}

/// Whether two pieces come within Tol of each other: at an end of either, or where their curves cross.
pub(crate) fn touch(a: &Seg2, b: &Seg2, tol: Tol) -> Result<bool, Refusal> {
    let on = |p: Vec2| seg_dist(a, p) <= tol.lin && seg_dist(b, p) <= tol.lin;
    if [a.start(), a.end(), b.start(), b.end()].into_iter().any(on) {
        return Ok(true);
    }
    let circle = |k: &Arc2| Circle2::new(k.centre, k.radius);
    Ok(match (a, b) {
        (Seg2::Line(p, q), Seg2::Line(r, s)) => match line_line2(&Line2::through(*p, *q)?, &Line2::through(*r, *s)?, tol) {
            LineLine2::Point { p, .. } => on(p),
            _ => false,
        },
        (Seg2::Line(p, q), Seg2::Arc(k)) | (Seg2::Arc(k), Seg2::Line(p, q)) => match line_circle2(&Line2::through(*p, *q)?, &circle(k)?, tol) {
            LineCircle::Miss => false,
            LineCircle::Tangent(x) => on(x),
            LineCircle::Two(x, y) => on(x) || on(y),
        },
        (Seg2::Arc(k), Seg2::Arc(l)) => match circle_circle2(&circle(k)?, &circle(l)?, tol) {
            CircleCircle::Two(x, y) => on(x) || on(y),
            CircleCircle::Tangent(x) => on(x),
            _ => false,
        },
        _ => return Err(NO_OVAL),
    })
}

/// Whether the strip from b0 to b1 left of the path covers any place twice (module doc).
fn strip_meets(run: &[Edge], slopes: &[[f64; 2]], b0: f64, b1: f64, tol: Tol) -> Result<bool, Refusal> {
    let side = |b: f64| -> Result<Vec<Seg2>, Refusal> {
        run.iter()
            .zip(slopes)
            .map(|(e, k)| {
                Ok(match e {
                    Edge::Line { from, to, .. } => {
                        let d = heads(e)?.0;
                        let m = left(d) * b;
                        Seg2::Line(*from + m + d * (k[0] * b), *to + m + d * (k[1] * b))
                    }
                    Edge::Arc { arc: k, .. } => Seg2::Arc(Arc2 { radius: k.radius - k.sweep.signum() * b, ..*k }),
                })
            })
            .collect()
    };
    let (right, far) = (side(b0)?, side(b1)?);
    let (n, m) = (run.len(), 2 * run.len() + 2);
    let mut ring = right.clone();
    ring.push(Seg2::Line(right[n - 1].end(), far[n - 1].end()));
    ring.extend(far.iter().rev());
    ring.push(Seg2::Line(far[0].start(), right[0].start()));
    for i in 0..m {
        for j in i + 2..m {
            if (i, j) != (0, m - 1) && touch(&ring[i], &ring[j], tol)? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
