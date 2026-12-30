//! Tessellation into ONE mesh_core `Mesh`, with a stated chord error and the face Id of every triangle.
//!
//! THE SAMPLING RULE. One angular step Δ serves the whole Brep: the smallest of 2·acos(1 − (chord/2)/r) over every
//! curved radius (circle and ellipse edges at their largest radius of curvature; a cylinder's r; a cone's largest
//! |r| on its face; a sphere's r; a torus's major + minor around the axis and its minor across), capped at π/2.
//! - Every arc of sweep σ is cut into ceil(σ/Δ) equal pieces, so a revolve's u-grid and an extrude's arc sides fall
//!   exactly on their boundary edges' samples. A line is one piece.
//! - CUT-CONE (SR1627): a flat's section of a cone takes its own pieces (conic.rs `chords`: at most Δ, and halved to the same
//!   sagitta), not the whole Brep's: near the cone's tip it bends sharply over a hair of angle.
//! - Each edge is sampled ONCE, and every face that uses it reads the same nodes, so the mesh is watertight.
//! - A curved face is its uv grid: boundary nodes snapped to the shared edge samples, poles and apexes collapsing to
//!   their vertex, index-degenerate triangles dropped. VUGCOINCIDENT 2/2 (LEDGER SR1337): a cylinder face whose
//!   boundary carries a node the uniform u grid does not meet (a side that is a chain of pieces, split by a boolean at
//!   a vertex off the grid) is instead the strip between its bottom and top node chains, zipped in u, with a fan over
//!   the nodes of each straight side ([`strip`]); every boundary node is used, so the mesh stays watertight. Where the
//!   grid meets every node the grid is kept, so every other face tessellates as before.
//! - A planar face is the ear-clipped polygon of its loops' samples (zero chord: it IS the plane).
//!
//! The per-direction sagitta is at most chord/2. THE WITNESS: each curved triangle's centroid and edge midpoints are
//! measured against the exact `Surface::distance`. A miss halves Δ and redoes the pass, at most six times, then
//! refuses `ChordUnreachable`. This is a stated rule with a measured witness, not a proof.

use crate::Refusal;
use crate::curve::Curve;
use geom_core::{Tol, Vec2, Vec3};
use mesh_core::Mesh;
use crate::earcut::{EarFail, earcut};
use crate::meshwork::{FLIP, HALVE, MADE, MeshWork, Stopped, Tally};
use crate::surface::Surface;
use crate::topo::{Brep, Id, UvBox};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{FRAC_PI_2, PI, TAU};

/// The mesh, the face Id of each triangle (`face_of[t]` for `mesh.triangles[t]`), and the chord it was made to.
#[derive(Clone, Debug, PartialEq)]
pub struct Tessellation {
    pub mesh: Mesh,
    pub face_of: Vec<Id>,
    pub chord: f64,
}

fn step_for(r: f64, chord: f64) -> f64 {
    let h = chord * 0.5;
    if h >= r { FRAC_PI_2 } else { (2.0 * libm::acos(1.0 - h / r)).min(FRAC_PI_2) }
}

fn base_step(b: &Brep, chord: f64) -> Result<f64, Refusal> {
    let mut d = FRAC_PI_2;
    for e in &b.edges {
        if let Curve::Nurbs(_) = e.curve {
            return Err(Refusal::Unsupported("NURBS edge tessellation"));
        }
        // CUT-TORUS (SR1721): its own pieces too ([`section_nodes`]).
        if let Curve::Conic(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) = e.curve {
            continue;
        }
        // HALF-ROUND-KEY (SR1935): it turns sharply by its ends, and the rest of the body has nothing of that.
        if matches!(&e.curve, Curve::CylCyl(c) if c.open().is_some()) || matches!(&e.curve, Curve::ConeCyl(c) if c.span.is_some()) {
            continue;
        }
        if let Some(r) = e.curve.max_radius(e.t0, e.t1) {
            d = d.min(step_for(r, chord));
        }
    }
    for f in &b.faces {
        match f.surface {
            Surface::Plane { .. } => {}
            Surface::Cylinder { r, .. } => d = d.min(step_for(r, chord)),
            Surface::Cone { r0, k, .. } => {
                let uv = f.uv.ok_or(Refusal::Unsupported("trimmed curved face"))?;
                let r = libm::fabs(r0 + k * uv.v0).max(libm::fabs(r0 + k * uv.v1));
                d = d.min(step_for(r, chord));
            }
            Surface::Sphere { r, .. } => d = d.min(step_for(r, chord)),
            Surface::Torus { major, minor, .. } => {
                d = d.min(step_for(major + minor, chord)).min(step_for(minor, chord));
            }
        }
    }
    Ok(d)
}

fn pieces(span: f64, step: f64) -> Result<usize, Refusal> {
    let n = libm::ceil(libm::fabs(span) / step).max(1.0);
    if n > (1u32 << 20) as f64 {
        return Err(Refusal::BadParam("chord too fine"));
    }
    Ok(n as usize)
}

enum PassErr {
    Refuse(Refusal),
    Retry(Id),
    /// A flat face's outlines, of so many points, cross as drawn: finer, and this said if none is fine enough.
    Crossed(Id, usize),
    /// BREP-MESH-STOP (SR1991): the watch said no.
    Stopped,
}

impl From<Stopped> for PassErr {
    fn from(_: Stopped) -> Self {
        PassErr::Stopped
    }
}

impl From<Refusal> for PassErr {
    fn from(r: Refusal) -> Self {
        PassErr::Refuse(r)
    }
}

fn coedge_nodes(b: &Brep, es: &[Vec<u32>], ce: u32) -> Vec<u32> {
    let c = b.coedges[ce as usize];
    let s = &es[c.edge as usize];
    if c.reversed { s.iter().rev().copied().collect() } else { s.clone() }
}

/// The parameters a conic's or a cone / cylinder section's edge is divided at; None for every other curve (evenly, in `pass`). CONE-CYL
/// (SR1665): no two nodes stand more than a step apart about the axis of either face: the hole's even steps are wide ones near a cone's
/// narrow end, and [`unroll`] halves an inside edge until it is narrower than a step, which it never is beside a wider boundary edge.
fn section_nodes(b: &Brep, ei: u32, n: usize, step: f64, sag: f64) -> Option<Vec<f64>> {
    let e = &b.edges[ei as usize];
    // CUT-BALL-FACE (SR1930): a circle across a ball face, whose even steps are wide ones about the ball's axis near a pole.
    if let Curve::Circle { .. } = e.curve {
        let ball = b.coedges.iter().filter(|c| c.edge == ei).find_map(|c| {
            let f = &b.faces[b.loops[c.loop_ as usize].face as usize];
            let s = f.uv.and_then(|uv| crate::trim::Round::face(&f.surface, &uv)).filter(crate::trim::Round::is_ball)?;
            crate::section::Section::on_face(&e.curve, &s)
        })?;
        return Some(ring_nodes(b, ei, &ball, n, step, sag));
    }
    if let (Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_), Some(c)) = (&e.curve, crate::section::Section::of(&e.curve)) {
        return Some(ring_nodes(b, ei, &c, n, step, sag));
    }
    if let (Curve::CylCyl(k), Some(c)) = (&e.curve, crate::section::Section::of(&e.curve)) {
        return k.open().map(|_| ring_nodes(b, ei, &c, n, step, sag)); // HALF-ROUND-KEY (SR1935)
    }
    if let (Curve::ConeCyl(k), Some(c)) = (&e.curve, crate::section::Section::of(&e.curve)) {
        if k.span.is_some() {
            return Some(ring_nodes(b, ei, &c, n, step, sag)); // HALF-ROUND-KEY (SR1936)
        }
    }
    let cones: Vec<crate::trim::Round> = b
        .coedges
        .iter()
        .filter(|c| c.edge == ei)
        .filter_map(|c| crate::trim::Round::of(&b.faces[b.loops[c.loop_ as usize].face as usize].surface))
        .filter(|s| s.k != 0.0)
        .collect();
    let (even, other) = match &e.curve {
        Curve::Conic(c) => (c.chords(e.t0, e.t1, step, sag), cones.len() > 1),
        Curve::ConeCyl(_) => ((0..=n).map(|k| if k == n { e.t1 } else { e.t0 + (e.t1 - e.t0) * k as f64 / n as f64 }).collect(), true),
        _ => return None,
    };
    let (Some(c), true) = (crate::section::Section::of(&e.curve), other) else { return Some(even) };
    let wide = |x: f64, y: f64| {
        cones.iter().any(|s| {
            let w = c.own(s, x, y);
            libm::fabs(w.c.on(&s.f).du(w.ta, w.tb)) > step * 0.999
        })
    };
    let mut out = vec![e.t0];
    for w in even.windows(2) {
        let mut todo = vec![(w[0], w[1], 0)];
        while let Some((x, y, d)) = todo.pop() {
            if d < 24 && wide(x, y) {
                let m = (x + y) * 0.5;
                todo.extend([(m, y, d + 1), (x, m, d + 1)]);
            } else {
                out.push(y);
            }
        }
    }
    Some(out)
}

/// CUT-TORUS (SR1721), SPOKE (SR1755): the same of a section of a torus: `n` even pieces, each halved until its chord leaves the curve by at most `sag` and
/// no two nodes stand more than a step apart about the axis of either face, nor about the tube.
fn ring_nodes(b: &Brep, ei: u32, c: &crate::section::Section, n: usize, step: f64, sag: f64) -> Vec<f64> {
    let e = &b.edges[ei as usize];
    let faces: Vec<crate::trim::Round> = b
        .coedges
        .iter()
        .filter(|x| x.edge == ei)
        .map(|x| &b.faces[b.loops[x.loop_ as usize].face as usize])
        .filter_map(|f| f.uv.and_then(|uv| crate::trim::Round::face(&f.surface, &uv)))
        .collect();
    let ons: Vec<(f64, crate::section::On)> = faces.iter().map(|r| (r.m, c.on(&r.f))).collect();
    let coarse = |x: f64, y: f64| {
        let m = c.point((x + y) * 0.5);
        (c.point(x) + c.point(y)).dist(m * 2.0) > 2.0 * sag
            || ons.iter().any(|(m, on)| libm::fabs(on.du(x, y)) > step * 0.999 || *m > 0.0 && libm::fabs(on.v(y) - on.v(x)) > step * 0.999)
    };
    let mut out = vec![e.t0];
    for k in 0..n {
        let at = |k: usize| if k == n { e.t1 } else { e.t0 + (e.t1 - e.t0) * k as f64 / n as f64 };
        let mut todo = vec![(at(k), at(k + 1), 0)];
        while let Some((x, y, d)) = todo.pop() {
            if d < 24 && coarse(x, y) {
                let m = (x + y) * 0.5;
                todo.extend([(m, y, d + 1), (x, m, d + 1)]);
            } else {
                out.push(y);
            }
        }
    }
    out
}

/// Every edge sampled once: the nodes, and each edge's own.
fn sampled(b: &Brep, step: f64, fine: f64, chord: f64, extra: &[Vec<f64>], poles: &[(u32, f64)], tol: Tol) -> Result<(Vec<Vec3>, Vec<Vec<u32>>), Refusal> {
    let mut pos: Vec<Vec3> = b.vertices.iter().map(|v| v.p).collect();
    let mut es: Vec<Vec<u32>> = Vec::with_capacity(b.edges.len());
    for (ei, e) in b.edges.iter().enumerate() {
        let n = match e.curve {
            Curve::Line { .. } => 1,
            _ => pieces(e.t1 - e.t0, step)?,
        };
        let mut s = vec![e.v[0]];
        // BALL-FACE-POLE (SR1933): the node where a pole is cut off, on each edge that runs to it.
        let caps: Vec<f64> = poles.iter().filter(|_| matches!(e.curve, Curve::Circle { .. })).flat_map(|&(n, g)| {
            let d = g.min(step) * 0.5;
            [(e.v[0] == n).then_some(e.t0 + d), (e.v[1] == n).then_some(e.t1 - d)]
        }).flatten().collect();
        if let Some(ts) = section_nodes(b, ei as u32, n, step, chord * 0.5 * fine) {
            for &t in &ts[1..ts.len() - 1] {
                pos.push(e.curve.point(t));
                s.push((pos.len() - 1) as u32);
            }
        } else if extra[ei].is_empty() && caps.is_empty() {
            for k in 1..n {
                pos.push(e.curve.point(e.t0 + (e.t1 - e.t0) * k as f64 / n as f64));
                s.push((pos.len() - 1) as u32);
            }
        } else {
            // CUT-CURVED (SR1559): a cut face's cell corners on this arc join its samples (one list, read by both faces).
            let mut ts: Vec<f64> = (1..n).map(|k| e.t0 + (e.t1 - e.t0) * k as f64 / n as f64).collect();
            let gap = e.curve.max_radius(e.t0, e.t1).map_or(tol.lin, |r| tol.lin / r);
            for &t in &extra[ei] {
                if libm::fabs(t - e.t0) > gap && libm::fabs(e.t1 - t) > gap && ts.iter().all(|x| libm::fabs(x - t) > gap) {
                    ts.push(t);
                }
            }
            ts.extend(caps.into_iter().filter(|c| !ts.contains(c)).collect::<Vec<_>>());
            ts.sort_by(|a, c| a.partial_cmp(c).unwrap_or(core::cmp::Ordering::Equal));
            for t in ts {
                pos.push(e.curve.point(t));
                s.push((pos.len() - 1) as u32);
            }
        }
        s.push(e.v[1]);
        es.push(s);
    }
    part_twins(b, &mut es, &mut pos);
    Ok((pos, es))
}

#[allow(clippy::too_many_arguments)]
fn pass(b: &Brep, step: f64, fine: f64, chord: f64, extra: &[Vec<f64>], cuts: &[Option<Vec<UvBox>>], poles: &[(u32, f64)], tol: Tol, work: &mut Tally) -> Result<Tessellation, PassErr> {
    let (mut pos, es) = sampled(b, step, fine, chord, extra, poles, tol)?;
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut face_of: Vec<Id> = Vec::new();
    for (fi, f) in b.faces.iter().enumerate() {
        let fi = fi as u32;
        work.ask()?;
        let before = tris.len();
        let mut laid_flat = false;
        match (f.surface, f.uv) {
            (Surface::Plane { f: pf }, None) => {
                let sgn = if f.reversed { -1.0 } else { 1.0 };
                let (o, x, y) = (pf.o, pf.x, pf.y * sgn);
                let mut rings: Vec<Vec<(u32, Vec2)>> = Vec::new();
                for lp in b.face_loops(fi) {
                    let mut ring = Vec::new();
                    for &ce in &b.loops[lp as usize].coedges {
                        let s = coedge_nodes(b, &es, ce);
                        for &node in &s[..s.len() - 1] {
                            let d = pos[node as usize] - o;
                            ring.push((node, Vec2::new(d.dot(x), d.dot(y))));
                        }
                    }
                    rings.push(ring);
                }
                let got = earcut(&rings[0], &rings[1..], work).map_err(|e| match e {
                    EarFail::Undecided => PassErr::Refuse(Refusal::Undecidable),
                    EarFail::Stopped => PassErr::Stopped,
                    // NEAR-OUTLINES (SR1999): two outlines of the face nearer each other than the chord cross as drawn: finer.
                    EarFail::Stuck => PassErr::Crossed(f.id, rings.iter().map(Vec::len).sum()),
                })?;
                for t in got {
                    tris.push(t);
                    face_of.push(f.id);
                }
            }
            (s, Some(_)) if cuts[fi as usize].is_none() && crate::trim::is_cut(b, fi) => {
                laid_flat = true;
                for t in unroll(b, fi, &s, f.reversed, &es, &mut pos, step, chord, poles, work)? {
                    tris.push(t);
                    face_of.push(f.id);
                }
            }
            (s, Some(_)) if cuts[fi as usize].is_some() => {
                // CUT-CURVED (SR1559): a cut cylinder face is its cells, each zipped by `strip` over the face's
                // boundary nodes on its sides (a T-node on a slab line is a fan node).
                let mut bn: Vec<u32> = Vec::new();
                for lp in b.face_loops(fi) {
                    for &ce in &b.loops[lp as usize].coedges {
                        bn.extend(coedge_nodes(b, &es, ce));
                    }
                }
                bn.sort_unstable();
                bn.dedup();
                for cell in cuts[fi as usize].iter().flatten() {
                    let on: Vec<u32> = bn.iter().copied().filter(|&n| on_cell(&s, cell, pos[n as usize], tol)).collect();
                    for t in strip(&s, cell, f.reversed, &on, &pos, f.id, chord, tol)? {
                        tris.push(t);
                        face_of.push(f.id);
                    }
                }
            }
            // CUT-CONE (SR1627): a whole cone face whose rim carries nodes its grid does not meet (a cut that ends on the rim).
            (s @ Surface::Cone { .. }, Some(uv)) if !on_grid(b, fi, &s, &uv, &es, &pos, step, tol)? => {
                let clear = crate::trim::Round::of(&s).is_some_and(|r| r.at(uv.v0).min(r.at(uv.v1)) > tol.lin);
                laid_flat = clear;
                let ts = if clear { unroll(b, fi, &s, f.reversed, &es, &mut pos, step, chord, poles, work)? } else { fan(b, fi, &s, &es, &pos, chord, tol)? };
                for t in ts {
                    tris.push(t);
                    face_of.push(f.id);
                }
            }
            // CUT-TORUS (SR1721), CUT-BALL-FACE (SR1930): the same of a whole rounding or ball face beside a cut that ends on its rim (refused before: its grid has no such node).
            (s @ (Surface::Torus { .. } | Surface::Sphere { .. }), Some(uv)) if can_unroll(b, fi, &s, &uv, tol) && !on_grid(b, fi, &s, &uv, &es, &pos, step, tol)? => {
                laid_flat = true;
                for t in unroll(b, fi, &s, f.reversed, &es, &mut pos, step, chord, poles, work)? {
                    tris.push(t);
                    face_of.push(f.id);
                }
            }
            (s, Some(uv)) => {
                let nu = pieces(uv.u1 - uv.u0, step)?;
                let nv = match s {
                    Surface::Cylinder { .. } | Surface::Cone { .. } => 1,
                    _ => pieces(uv.v1 - uv.v0, step)?,
                };
                let mut bn: Vec<u32> = Vec::new();
                for lp in b.face_loops(fi) {
                    for &ce in &b.loops[lp as usize].coedges {
                        bn.extend(coedge_nodes(b, &es, ce));
                    }
                }
                let mut idx = vec![0u32; (nu + 1) * (nv + 1)];
                let cylinder = matches!(s, Surface::Cylinder { .. });
                let mut off_grid = false;
                for j in 0..=nv {
                    for i in 0..=nu {
                        let u = uv.u0 + (uv.u1 - uv.u0) * i as f64 / nu as f64;
                        let v = uv.v0 + (uv.v1 - uv.v0) * j as f64 / nv as f64;
                        let p = s.point(u, v);
                        let slot = j * (nu + 1) + i;
                        if i == 0 || i == nu || j == 0 || j == nv {
                            let mut best = (f64::INFINITY, 0u32);
                            for &node in &bn {
                                let dd = pos[node as usize].dist(p);
                                if dd < best.0 {
                                    best = (dd, node);
                                }
                            }
                            let snap = tol.lin.max(1e-9 * (1.0 + p.mag()));
                            if best.0 > snap {
                                if cylinder {
                                    off_grid = true;
                                    continue;
                                }
                                return Err(PassErr::Refuse(Refusal::Triangulation { face: f.id }));
                            }
                            idx[slot] = best.1;
                        } else {
                            pos.push(p);
                            idx[slot] = (pos.len() - 1) as u32;
                        }
                    }
                }
                if cylinder && (off_grid || bn.iter().any(|n| !idx.contains(n))) {
                    for t in strip(&s, &uv, f.reversed, &bn, &pos, f.id, chord, tol)? {
                        tris.push(t);
                        face_of.push(f.id);
                    }
                    continue;
                }
                // A sphere or torus face has no other road: a node it cannot use would be a hole in the mesh.
                if bn.iter().any(|n| !idx.contains(n)) {
                    return Err(PassErr::Refuse(Refusal::Triangulation { face: f.id }));
                }
                for j in 0..nv {
                    for i in 0..nu {
                        let at = |ii: usize, jj: usize| idx[jj * (nu + 1) + ii];
                        let (n00, n10, n11, n01) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
                        for t in [[n00, n10, n11], [n00, n11, n01]] {
                            let t = if f.reversed { [t[0], t[2], t[1]] } else { t };
                            if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
                                continue;
                            }
                            let (a, bb, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
                            let probes = [(a + bb + c) / 3.0, (a + bb) * 0.5, (bb + c) * 0.5, (c + a) * 0.5];
                            if probes.iter().any(|q| s.distance(*q) > chord) {
                                return Err(PassErr::Retry(f.id));
                            }
                            tris.push(t);
                            face_of.push(f.id);
                        }
                    }
                }
            }
            _ => return Err(PassErr::Refuse(Refusal::Unsupported("trimmed curved face"))),
        }
        // (A face meshed in its unrolled plane has counted its own.)
        if !laid_flat {
            work.did(MADE * (tris.len() - before) as u64)?;
        }
    }
    Ok(Tessellation { mesh: Mesh { positions: pos, triangles: tris }, face_of, chord })
}

/// BALL-FACE-POLE (SR1933): how far, as an angle, pole `v` of a ball face stands from the nearest place of its boundary that is not the pole itself: a
/// corner, or the highest place of a slanted edge.
fn near_pole(rd: &crate::trim::Round, all: &[Vec<crate::trim::Piece>], v: f64) -> f64 {
    let far = |x: f64| libm::fabs(v - x);
    let of = |p: &crate::trim::Piece| match p.bow {
        Some(q) => {
            let (lo, hi) = q.c.on(&rd.f).v_range(q.ta.min(q.tb), q.ta.max(q.tb));
            far(lo).min(far(hi))
        }
        None => [p.va, p.vb].into_iter().map(far).filter(|&d| d > crate::trim::NEARLY).fold(PI, f64::min),
    };
    all.iter().flatten().filter(|p| !p.pole(rd)).map(of).fold(PI, f64::min)
}

/// The poles that the body's cut ball faces hold, each a vertex with the least [`near_pole`] of the faces about it: they cut it off at one height, where
/// the edges that run to it get a node.
fn pole_gaps(b: &Brep) -> Result<Vec<(u32, f64)>, Refusal> {
    let mut out: Vec<(u32, f64)> = Vec::new();
    for fi in 0..b.faces.len() as u32 {
        let f = &b.faces[fi as usize];
        let Some(rd) = f.uv.and_then(|uv| crate::trim::Round::face(&f.surface, &uv)).filter(|r| r.is_ball()) else { continue };
        if !crate::trim::is_cut(b, fi) {
            continue;
        }
        let all = crate::trim::unrolled(b, fi)?;
        for p in all.iter().flatten().filter(|p| p.pole(&rd)) {
            let Some(n) = pole_vertex(b, &rd, p.va) else { continue };
            let g = near_pole(&rd, &all, p.va);
            match out.iter_mut().find(|x| x.0 == n) {
                Some(x) => x.1 = x.1.min(g),
                None => out.push((n, g)),
            }
        }
    }
    Ok(out)
}

/// The vertex at pole `v` of a ball.
fn pole_vertex(b: &Brep, rd: &crate::trim::Round, v: f64) -> Option<u32> {
    let p = rd.f.o + rd.f.z * (rd.m * v.signum());
    b.vertices.iter().position(|x| rd.pole(x.p) == Some(v) && x.p.dist(p) <= rd.m * 0.5).map(|i| i as u32)
}

/// The corners of a face.
fn corners_of(b: &Brep, fi: u32) -> Vec<Vec3> {
    b.face_loops(fi).flat_map(|l| &b.loops[l as usize].coedges).map(|&c| b.vertices[b.coedge_ends(c).0 as usize].p).collect()
}

/// SLANTED-MOUTH-RIM (LEDGER SR1727): two edges between the same two corners, each sampled as one straight piece, are one edge of the mesh with
/// four triangles on it (a collar's rim a hair under the top of a hole's mouth, square or slanted): the round one of them gets its middle. Where the
/// two are a face's whole loop, that face has no triangle and the mesh closes as it stands.
fn part_twins(b: &Brep, es: &mut [Vec<u32>], pos: &mut Vec<Vec3>) {
    let mut seen: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for i in 0..es.len() {
        let [p, q] = es[i][..] else { continue };
        if p == q {
            continue;
        }
        let twins = seen.entry((p.min(q), p.max(q))).or_default();
        let line = |k: usize| matches!(b.edges[k].curve, Curve::Line { .. });
        let lens = |j: usize| b.loops.iter().any(|l| l.coedges.len() == 2 && l.coedges.iter().all(|&c| [i, j].contains(&(b.coedges[c as usize].edge as usize))));
        let Some(&j) = twins.iter().find(|&&j| !lens(j)) else {
            twins.push(i);
            continue;
        };
        let k = if line(i) { j } else { i };
        if line(k) {
            continue;
        }
        let e = &b.edges[k];
        pos.push(e.curve.point((e.t0 + e.t1) * 0.5));
        es[k].insert(1, (pos.len() - 1) as u32);
        if k == j {
            twins.retain(|&x| x != j);
            twins.push(i);
        }
    }
}

/// Whether a whole ring or ball face can be meshed in its unrolled plane.
fn can_unroll(b: &Brep, fi: u32, s: &Surface, uv: &UvBox, tol: Tol) -> bool {
    crate::trim::Round::face(s, uv).is_some_and(|r| if r.is_ball() { crate::trim::poles_held(&r, uv, &corners_of(b, fi), tol) } else { r.slim(uv) > tol.lin })
}

/// CUT-CONE (SR1627), CUT-TORUS (SR1721): whether every boundary node of a whole cone or torus face lies on the uniform grid [`pass`] lays over it.
#[allow(clippy::too_many_arguments)]
fn on_grid(b: &Brep, fi: u32, s: &Surface, uv: &UvBox, es: &[Vec<u32>], pos: &[Vec3], step: f64, tol: Tol) -> Result<bool, Refusal> {
    let nu = pieces(uv.u1 - uv.u0, step)?;
    let mut grid: Vec<Vec3> = (0..=nu).flat_map(|i| [uv.v0, uv.v1].map(|v| s.point(uv.u0 + (uv.u1 - uv.u0) * i as f64 / nu as f64, v))).collect();
    if let Surface::Torus { .. } | Surface::Sphere { .. } = s {
        let nv = pieces(uv.v1 - uv.v0, step)?;
        grid.extend((1..nv).flat_map(|j| [uv.u0, uv.u1].map(|u| s.point(u, uv.v0 + (uv.v1 - uv.v0) * j as f64 / nv as f64))));
    }
    let mut bn: Vec<u32> = b.face_loops(fi).flat_map(|lp| b.loops[lp as usize].coedges.iter()).flat_map(|&ce| es[b.coedges[ce as usize].edge as usize].iter().copied()).collect();
    bn.sort_unstable();
    bn.dedup();
    let near = |a: Vec3, c: Vec3| a.dist(c) <= tol.lin.max(1e-9 * (1.0 + c.mag()));
    Ok(bn.iter().all(|&n| grid.iter().any(|g| near(pos[n as usize], *g))) && grid.iter().all(|g| bn.iter().any(|&n| near(pos[n as usize], *g))))
}

/// CUT-CONE (SR1627): the same face when it comes to its tip: a fan from the tip over its loop's nodes, in the loop's order.
fn fan(b: &Brep, fi: u32, s: &Surface, es: &[Vec<u32>], pos: &[Vec3], chord: f64, tol: Tol) -> Result<Vec<[u32; 3]>, PassErr> {
    let id = b.faces[fi as usize].id;
    let bad = || PassErr::Refuse(Refusal::Triangulation { face: id });
    let mut ring: Vec<u32> = Vec::new();
    for &ce in &b.loops[b.faces[fi as usize].outer as usize].coedges {
        let n = coedge_nodes(b, es, ce);
        ring.extend(&n[..n.len() - 1]);
    }
    let axis = |n: u32| {
        let (x, y, _) = s.frame().local(pos[n as usize]);
        libm::hypot(x, y)
    };
    let tip = ring.iter().copied().find(|&n| axis(n) <= tol.lin).ok_or_else(bad)?;
    let mut out = Vec::new();
    for (i, &a) in ring.iter().enumerate() {
        let c = ring[(i + 1) % ring.len()];
        if a == tip || c == tip || a == c {
            continue;
        }
        let (p, q, t) = (pos[a as usize], pos[c as usize], pos[tip as usize]);
        if (p - t).cross(q - t).mag() <= tol.lin * tol.lin {
            return Err(bad()); // two nodes on one ruling: a vertex part way up a side
        }
        if [(p + q) * 0.5, (p + q + t) / 3.0].iter().any(|x| s.distance(*x) > chord) {
            return Err(PassErr::Retry(id));
        }
        out.push([a, c, tip]);
    }
    Ok(out)
}

/// CUT-CROSS (SR1562): an ear-cut's triangles reach right round the face, and halving such edges multiplies them (224,518
/// triangles for a drilled shaft at 0.02 mm). Lawson's flips to the Delaunay triangulation, in the
/// plane squeezed along the axis until the face is one step high, join nodes that are close in u. A squeeze is affine, so
/// a valid triangulation stays one; a flip needs both new triangles to turn the same way as the old.
fn narrow(tri: &mut [[u32; 3]], at: &[(u32, Vec2)], fixed: &BTreeSet<(u32, u32)>, wide: f64, work: &mut Tally) -> Result<(), Stopped> {
    let (lo, hi) = at.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, a| (m.0.min(a.1.y), m.1.max(a.1.y)));
    if hi > lo {
        delaunay(tri, at, fixed, (wide / (hi - lo)).min(1.0), work)?;
    }
    Ok(())
}

/// [`narrow`]'s flips, in the plane whose second side is `sq` times as long.
fn delaunay(tri: &mut [[u32; 3]], at: &[(u32, Vec2)], fixed: &BTreeSet<(u32, u32)>, sq: f64, work: &mut Tally) -> Result<(), Stopped> {
    let p = |i: u32| Vec2::new(at[i as usize].1.x, at[i as usize].1.y * sq);
    let area = |a: u32, b: u32, c: u32| (p(b) - p(a)).cross(p(c) - p(a));
    // The angle at c of the triangle a, b, c: its sine and cosine, each times the two sides' lengths.
    let angle = |a: u32, b: u32, c: u32| ((p(a) - p(c)).cross(p(b) - p(c)), (p(a) - p(c)).dot(p(b) - p(c)));
    // Each pass flips edges of triangles no other flip of the pass has touched; the passes are bounded, and a face left
    // short of Delaunay is only a face with more triangles.
    // CUT-CONE (SR1627): as many as the face has triangles; 256 left a chamfer's thin band of 400 nodes a fan (404,146 triangles for 470).
    for _ in 0..tri.len().max(256) {
        let mut side: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        let mut done = vec![false; tri.len()];
        let mut flips = 0;
        for (n, t) in tri.iter().enumerate() {
            work.did(FLIP / 2)?;
            for k in 0..3 {
                side.insert((t[k], t[(k + 1) % 3]), n);
            }
        }
        for n in 0..tri.len() {
            work.did(FLIP / 2)?;
            for k in 0..3 {
                let (i, j, c) = (tri[n][k], tri[n][(k + 1) % 3], tri[n][(k + 2) % 3]);
                if done[n] || fixed.contains(&(i.min(j), i.max(j))) {
                    continue;
                }
                let Some(&m) = side.get(&(j, i)) else { continue };
                if done[m] || m == n {
                    continue;
                }
                let Some(d) = tri[m].iter().copied().find(|x| *x != i && *x != j) else { continue };
                let ((s0, c0), (s1, c1)) = (angle(i, j, c), angle(j, i, d));
                let past = s0 * c1 + c0 * s1;
                let size = libm::hypot(s0, c0) * libm::hypot(s1, c1);
                if past < -1e-9 * size && area(c, i, d) > 0.0 && area(d, j, c) > 0.0 {
                    (tri[n], tri[m]) = ([c, i, d], [d, j, c]);
                    (done[n], done[m]) = (true, true);
                    flips += 1;
                    break;
                }
            }
        }
        if flips == 0 {
            return Ok(());
        }
    }
    Ok(())
}

/// BALL-SPECKS (LEDGER SR1937): the plane is stretched without end round a pole, and flips made there leave thin triangles that stand on edge on the ball and show as
/// streaks. All the nodes are on one ball, where the best triangles are those of their hull: an edge whose two triangles make a hollow, seen from outside, is turned, and
/// each turn adds to what the mesh holds, by more than that can be told to, so it ends. The face's own edges stay.
fn hull(tri: &mut [[u32; 3]], pos: &[Vec3], rim: &[(u32, u32)], o: Vec3, out: f64, work: &mut Tally) -> Result<(), Stopped> {
    let rim: BTreeSet<(u32, u32)> = rim.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
    let p = |i: u32| pos[i as usize] - o;
    let six = |a: u32, b: u32, c: u32| p(a).dot(p(b).cross(p(c))) * out;
    let mut side: BTreeMap<(u32, u32), usize> = tri.iter().enumerate().flat_map(|(n, t)| (0..3).map(move |k| ((t[k], t[(k + 1) % 3]), n))).collect();
    let mut todo: Vec<(u32, u32)> = side.keys().copied().filter(|e| e.0 < e.1).collect();
    // Six volumes of the ball's size are told apart to a few last places of its cube.
    let least = tri.first().map_or(0.0, |t| 1e-13 * p(t[0]).mag() * p(t[0]).dot(p(t[0])));
    let mut turns = 64 * tri.len();
    while let Some((i, j)) = todo.pop() {
        work.did(FLIP)?;
        if turns == 0 {
            return Ok(());
        }
        if rim.contains(&(i.min(j), i.max(j))) {
            continue;
        }
        let (Some(&n), Some(&m)) = (side.get(&(i, j)), side.get(&(j, i))) else { continue };
        let third = |t: &[u32; 3]| t.iter().copied().find(|x| *x != i && *x != j);
        let (Some(c), Some(d)) = (third(&tri[n]), third(&tri[m])) else { continue };
        // Turned already the other way elsewhere, or the same four nodes: left alone.
        if c == d || side.contains_key(&(c, d)) || side.contains_key(&(d, c)) {
            continue;
        }
        // Six times what the two triangles hold with the ball's middle, before and after.
        let (was, now) = ([six(i, j, c), six(j, i, d)], [six(c, i, d), six(d, j, c)]);
        if !(now[0] > 0.0 && now[1] > 0.0) || now[0] + now[1] - was[0] - was[1] <= least {
            continue;
        }
        turns -= 1;
        side.remove(&(i, j));
        side.remove(&(j, i));
        (tri[n], tri[m]) = ([c, i, d], [d, j, c]);
        for (t, q) in [(n, tri[n]), (m, tri[m])] {
            for k in 0..3 {
                side.insert((q[k], q[(k + 1) % 3]), t);
            }
        }
        todo.extend([(c.min(i), c.max(i)), (i.min(d), i.max(d)), (d.min(j), d.max(j)), (j.min(c), j.max(c))]);
    }
    Ok(())
}

/// A round face laid out flat: `at`, its nodes and where each stands in the plane; its loops by them; the edges between nodes next to each other, kept; and what joins a pole.
struct Laid {
    rd: crate::trim::Round,
    tall: f64,
    f: crate::Frame,
    r: f64,
    w: f64,
    at: Vec<(u32, Vec2)>,
    rings: Vec<Vec<(u32, Vec2)>>,
    fixed: BTreeSet<(u32, u32)>,
    fans: Vec<[u32; 3]>,
}

fn laid(b: &Brep, fi: u32, s: &Surface, reversed: bool, es: &[Vec<u32>], pos: &mut Vec<Vec3>, step: f64, poles: &[(u32, f64)]) -> Result<Laid, PassErr> {
    let id = b.faces[fi as usize].id;
    let Some((rd, uv)) = b.faces[fi as usize].uv.and_then(|uv| crate::trim::Round::face(s, &uv).map(|r| (r, uv))) else { return Err(PassErr::Refuse(Refusal::Triangulation { face: id })) };
    // The plane's other side: v itself, or on a torus m v (CUT-TORUS SR1721).
    let tall = if rd.m > 0.0 { rd.m } else { 1.0 };
    let (f, r) = (rd.f, rd.wide(&uv));
    let w = if reversed { -r } else { r };
    // Local nodes: a seam's node stands at two places of the plane.
    let mut at: Vec<(u32, Vec2)> = Vec::new();
    let mut rings: Vec<Vec<(u32, Vec2)>> = Vec::new();
    let mut fixed: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut fans: Vec<[u32; 3]> = Vec::new();
    let all = crate::trim::unrolled(b, fi)?;
    for (lp, row) in b.face_loops(fi).zip(&all) {
        let first = at.len();
        let mut ces = b.loops[lp as usize].coedges.iter();
        // The places where a pole is cut off: the first of its own nodes, how many, and its vertex.
        let mut caps: Vec<(usize, usize, u32)> = Vec::new();
        let mut from_pole = false;
        for p in row {
            // BALL-FACE-POLE (SR1933): the pole is one place on the ball and a whole side of the plane, where a triangle the right way round may be turned over
            // on the ball. So it is cut off: nodes stand round it, a step apart and nearer than any edge but those that run to it, the
            // plane ends at them, and a fan joins them to it.
            if p.pole(&rd) {
                let k = libm::ceil(libm::fabs(p.ub - p.ua) / (step * 0.999)).max(1.0) as usize;
                let Some(pole) = pole_vertex(b, &rd, p.va) else { return Err(PassErr::Refuse(Refusal::Triangulation { face: id })) };
                let gap = poles.iter().find(|x| x.0 == pole).map_or_else(|| near_pole(&rd, &all, p.va), |x| x.1);
                let v = p.va - p.va.signum() * gap.min(step) * 0.5;
                caps.push((at.len(), k - 1, pole));
                for i in 1..k {
                    let u = p.ua + (p.ub - p.ua) * i as f64 / k as f64;
                    pos.push(s.point(u, v));
                    at.push(((pos.len() - 1) as u32, Vec2::new(w * u, tall * v)));
                }
                from_pole = true;
                continue;
            }
            let Some(&ce) = ces.next() else { return Err(PassErr::Refuse(Refusal::Triangulation { face: id })) };
            let nodes = coedge_nodes(b, es, ce);
            let skip = core::mem::take(&mut from_pole) as usize;
            for (k, &n) in nodes[..nodes.len() - 1].iter().enumerate().skip(skip) {
                let (x, y, mut z) = f.local(pos[n as usize]);
                if rd.m > 0.0 {
                    // A side of the box is straight here to the bit.
                    z = tall * if p.bow.is_none() && (k == 0 || p.va == p.vb) || k == 0 && rd.whole { p.va } else { rd.v_of(pos[n as usize]) };
                }
                let u = match p.bow {
                    _ if k == 0 => p.ua,
                    None if rd.m > 0.0 && p.ua == p.ub => p.ua,
                    None => {
                        let near = p.ua + (p.ub - p.ua) * k as f64 / (nodes.len() - 1) as f64;
                        let a = libm::atan2(y, x);
                        a + TAU * libm::round((near - a) / TAU)
                    }
                    Some(q) => {
                        let lo = q.ta.min(q.tb);
                        let t = libm::fmod(q.c.param(pos[n as usize]) - lo, TAU);
                        p.ua + q.c.on(&f).du(q.ta, lo + if t < 0.0 { t + TAU } else { t })
                    }
                };
                at.push((n, Vec2::new(w * u, z)));
            }
        }
        for &(i, k, pole) in &caps {
            let n = at.len() - first;
            let on = |j: usize| at[first + (i - first + n + j - 1) % n].0;
            fans.extend((0..=k).map(|j| [pole, on(j + 1), on(j)]));
        }
        rings.push((first..at.len()).map(|i| (i as u32, at[i].1)).collect());
        for i in first..at.len() {
            let j = if i + 1 < at.len() { i + 1 } else { first };
            fixed.insert((i.min(j) as u32, i.max(j) as u32));
        }
    }
    Ok(Laid { rd, tall, f, r, w, at, rings, fixed, fans })
}

/// How long a triangle of the unrolled plane may be round the axis and, on a ring or a ball, round the tube.
fn spans(rd: &crate::trim::Round, r: f64, step: f64, chord: f64) -> (f64, f64) {
    let own = if rd.m > 0.0 { (step_for(rd.m, chord) / step_for(r, chord)).max(1.0) } else { 1.0 };
    (r * step * (1.0 + 1e-9), if rd.m > 0.0 { rd.m * step * own * (1.0 + 1e-9) } else { f64::INFINITY })
}

/// CUT-CROSS (SR1562): a cylinder face with cross-section edges, or a cut cone face (CUT-CONE SR1627, its plane at the face's largest
/// radius: a map of (u, v), not an isometry, which the cut and the flips do not need): its loops' nodes laid out in the unrolled plane (side r u, so
/// the loops run counter-clockwise whichever way the face looks), ear-cut there, its interior edges flipped until the
/// triangles are narrow about the axis ([`narrow`]), then every INTERIOR edge wider in u than the
/// step halved, its middle lifted to the cylinder, until none is. Both triangles at an edge see the same edge, and no
/// boundary edge is ever split, so the face stays sewn to its neighbours node for node. The chord witness is the grid's.
#[allow(clippy::too_many_arguments)]
fn unroll(b: &Brep, fi: u32, s: &Surface, reversed: bool, es: &[Vec<u32>], pos: &mut Vec<Vec3>, step: f64, chord: f64, poles: &[(u32, f64)], work: &mut Tally) -> Result<Vec<[u32; 3]>, PassErr> {
    let id = b.faces[fi as usize].id;
    let Laid { rd, tall, f, r, w, mut at, rings, fixed, fans } = laid(b, fi, s, reversed, es, pos, step, poles)?;
    let mut tri = earcut(&rings[0], &rings[1..], work).map_err(|e| match e {
        EarFail::Undecided => PassErr::Refuse(Refusal::Undecidable),
        EarFail::Stuck => PassErr::Refuse(Refusal::Triangulation { face: id }),
        EarFail::Stopped => PassErr::Stopped,
    })?;
    let (wide, deep) = spans(&rd, r, step, chord);
    // On a torus the plane is not squeezed: a triangle is kept short both ways.
    // CUT-WHOLE-TUBE (LEDGER SR1756), ROUND-SPECKS (SR1759: every torus face, a rounding with a cut in it too): the ring's step laid round the tube, a
    // smaller circle, made four triangles for one: the tube has its own. There an edge is measured by both at once; its sag goes as the square, 1.44 of the half chord a step has.
    let ring = rd.m > 0.0;
    let short = |d: Vec2| if ring { libm::hypot(d.x / wide, d.y / deep) <= 1.2 } else { libm::fabs(d.x) <= wide && libm::fabs(d.y) <= deep };
    // CUT-WHOLE-TUBE (SR1756): measured in steps both ways, the flips and the halving agree on what is long.
    let steps = wide / deep;
    if ring {
        delaunay(&mut tri, &at, &fixed, steps, work)?;
    } else {
        narrow(&mut tri, &at, &fixed, wide, work)?;
    }
    // CUT-WHOLE-TUBE (SR1756): two nodes of the boundary can be joined across the face beside this one too (a curve that turns back shows its hollow to both), or
    // at both sides of a seam: in space one edge with four triangles on it. So on a whole tube every such edge is halved.
    let rim = at.len() as u32;
    loop {
        let mut mids: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut out: Vec<[u32; 3]> = Vec::with_capacity(tri.len());
        // CUT-WHOLE-TUBE (SR1756), ROUND-SPECKS (SR1759): halved all at once the ear-cut's slivers stay slivers, and show as specks. On a torus a round halves only what is some
        // triangle's longest edge, and ends in flips.
        let need = |at: &[(u32, Vec2)], e: (u32, u32)| {
            let d = at[e.0 as usize].1 - at[e.1 as usize].1;
            !fixed.contains(&e) && (!short(d) || rd.whole && e.1 < rim)
        };
        let mut first: BTreeSet<(u32, u32)> = BTreeSet::new();
        if ring {
            for t in &tri {
                work.did(HALVE / 2)?;
                let long = |e: &(u32, u32)| {
                    let d = at[e.0 as usize].1 - at[e.1 as usize].1;
                    libm::hypot(d.x, d.y * steps)
                };
                let edges = (0..3).map(|k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])));
                first.extend(edges.filter(|e| need(&at, *e)).max_by(|a, b| long(a).total_cmp(&long(b)).then(a.cmp(b))));
            }
        }
        for t in &tri {
            work.did(if ring { HALVE / 2 } else { HALVE })?;
            let mut m = [None; 3];
            for k in 0..3 {
                let (i, j) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                let (p, q) = (at[i as usize].1, at[j as usize].1);
                if !need(&at, (i, j)) || ring && !first.contains(&(i, j)) {
                    continue;
                }
                m[k] = Some(*mids.entry((i, j)).or_insert_with(|| {
                    let c = (p + q) * 0.5;
                    pos.push(s.point(c.x / w, c.y / tall));
                    at.push(((pos.len() - 1) as u32, c));
                    (at.len() - 1) as u32
                }));
            }
            // Turn the triangle so its split edges come first, then the four cases.
            let n = m.iter().flatten().count();
            let k = match n {
                1 => (0..3).find(|&k| m[k].is_some()).unwrap_or(0),
                2 => (0..3).find(|&k| m[k].is_some() && m[(k + 1) % 3].is_some()).unwrap_or(0),
                _ => 0,
            };
            let (a, b1, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            match (m[k], m[(k + 1) % 3], m[(k + 2) % 3]) {
                (Some(x), Some(y), Some(z)) => out.extend([[a, x, z], [x, b1, y], [z, y, c], [x, y, z]]),
                (Some(x), Some(y), None) => out.extend([[x, b1, y], [a, x, y], [a, y, c]]),
                (Some(x), None, None) => out.extend([[a, x, c], [x, b1, c]]),
                _ => out.push(*t),
            }
        }
        tri = out;
        if mids.is_empty() {
            break;
        }
        if ring {
            delaunay(&mut tri, &at, &fixed, steps, work)?;
        }
    }
    let mut got = Vec::with_capacity(tri.len() + fans.len());
    let polar = !fans.is_empty();
    let mut on: Vec<[u32; 3]> = tri.into_iter().map(|t| t.map(|i| at[i as usize].0)).chain(fans).collect();
    if polar {
        hull(&mut on, pos, &fixed.iter().map(|&(i, j)| (at[i as usize].0, at[j as usize].0)).collect::<Vec<_>>(), f.o, if reversed { -1.0 } else { 1.0 }, work)?;
    }
    for t in on {
        work.did(MADE)?;
        let (a, c, d) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let probes = [(a + c + d) / 3.0, (a + c) * 0.5, (c + d) * 0.5, (d + a) * 0.5];
        if probes.iter().any(|q| s.distance(*q) > chord) {
            return Err(PassErr::Retry(id));
        }
        got.push(t);
    }
    Ok(got)
}

/// VUGCOINCIDENT 2/2 (SR1337): a cylinder uv-rectangle face as the strip between its boundary node chains. In (u, v)
/// the face's loop is the bottom chain B (v = v0, u rising), the right side R (u = u1), the top chain T (v = v1) and
/// the left side L (u = u0; the same seam nodes as R on a full cylinder). A fan from B[1] (or T[1]) covers L, one
/// from the last but one node covers R, and B and T are zipped by u; each triangle is counter-clockwise in (u, v),
/// i.e. about S_u x S_v, flipped with the face. A node on no side refuses `Triangulation`; too few chain nodes for a
/// fan, or a triangle past the chord witness, retries at the halved step.
#[allow(clippy::too_many_arguments)]
fn strip(s: &Surface, uv: &UvBox, reversed: bool, bn: &[u32], pos: &[Vec3], id: Id, chord: f64, tol: Tol) -> Result<Vec<[u32; 3]>, PassErr> {
    let bad = || PassErr::Refuse(Refusal::Triangulation { face: id });
    let Surface::Cylinder { f, r } = *s else { return Err(bad()) };
    let tu = tol.lin / r;
    let full = uv.u1 - uv.u0 >= TAU - tu;
    let snap = |p: Vec3| tol.lin.max(1e-9 * (1.0 + p.mag()));
    let mut nodes: Vec<u32> = bn.to_vec();
    nodes.sort_unstable();
    nodes.dedup();
    let corner = |u: f64, v: f64| -> Option<u32> {
        let p = s.point(u, v);
        nodes.iter().copied().filter(|&n| pos[n as usize].dist(p) <= snap(p)).min_by(|&a, &b| {
            pos[a as usize].dist(p).partial_cmp(&pos[b as usize].dist(p)).unwrap_or(core::cmp::Ordering::Equal)
        })
    };
    let (Some(bl), Some(br), Some(tl), Some(tr)) =
        (corner(uv.u0, uv.v0), corner(uv.u1, uv.v0), corner(uv.u0, uv.v1), corner(uv.u1, uv.v1))
    else {
        return Err(bad());
    };
    let (mut bot, mut top, mut left, mut right): (Vec<(f64, u32)>, Vec<(f64, u32)>, Vec<(f64, u32)>, Vec<(f64, u32)>) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for &n in &nodes {
        if [bl, br, tl, tr].contains(&n) {
            continue;
        }
        let p = pos[n as usize];
        let (x, y, z) = f.local(p);
        let e = snap(p);
        if libm::fabs(libm::hypot(x, y) - r) > e {
            return Err(bad());
        }
        let mut u = libm::atan2(y, x);
        while u < uv.u0 - tu {
            u += TAU;
        }
        while u >= uv.u0 + TAU - tu {
            u -= TAU;
        }
        let (on_l, on_r) = (libm::fabs(u - uv.u0) <= tu, libm::fabs(u - uv.u1) <= tu || (full && libm::fabs(u - uv.u0) <= tu));
        if libm::fabs(z - uv.v0) <= e && u > uv.u0 && u < uv.u1 {
            bot.push((u, n));
        } else if libm::fabs(z - uv.v1) <= e && u > uv.u0 && u < uv.u1 {
            top.push((u, n));
        } else if (on_l || on_r) && z > uv.v0 && z < uv.v1 {
            if on_l {
                left.push((z, n));
            }
            if on_r {
                right.push((z, n));
            }
        } else {
            return Err(bad());
        }
    }
    let by = |a: &(f64, u32), b: &(f64, u32)| a.0.partial_cmp(&b.0).unwrap_or(core::cmp::Ordering::Equal);
    for c in [&mut bot, &mut top, &mut left, &mut right] {
        c.sort_by(by);
    }
    let chain = |a: u32, mid: &[(f64, u32)], z: u32| -> Vec<(f64, u32)> {
        let mut c = vec![(uv.u0, a)];
        c.extend_from_slice(mid);
        c.push((uv.u1, z));
        c
    };
    let (bc, tc) = (chain(bl, &bot, br), chain(tl, &top, tr));
    let mut tri: Vec<[u32; 3]> = Vec::new();
    // WIDE-BOSS (SR1757): a wall so narrow that its ends are one piece each, with nodes up its sides: no fan has an apex, and halving the step never
    // gives one. The two sides are zipped in v.
    if bc.len() == 2 && tc.len() == 2 && !(left.is_empty() && right.is_empty()) {
        let side = |a: u32, mid: &[(f64, u32)], z: u32| -> Vec<(f64, u32)> { [(uv.v0, a)].iter().chain(mid).copied().chain([(uv.v1, z)]).collect() };
        let (lc, rc) = (side(bl, &left, tl), side(br, &right, tr));
        let (mut i, mut j) = (0, 0);
        while i + 1 < lc.len() || j + 1 < rc.len() {
            if i + 1 == lc.len() || (j + 1 < rc.len() && rc[j + 1].0 <= lc[i + 1].0) {
                tri.push([lc[i].1, rc[j].1, rc[j + 1].1]);
                j += 1;
            } else {
                tri.push([lc[i].1, rc[j].1, lc[i + 1].1]);
                i += 1;
            }
        }
        (left, right) = (Vec::new(), Vec::new());
    }
    let zipped = !tri.is_empty();
    let (mut i0, mut j0, mut i1, mut j1) = (0usize, 0usize, bc.len() - 1, tc.len() - 1);
    if !left.is_empty() {
        let mut side = vec![bl];
        side.extend(left.iter().map(|x| x.1));
        side.push(tl);
        let apex = if bc.len() > 2 {
            i0 = 1;
            bc[1].1
        } else if tc.len() > 2 {
            j0 = 1;
            tc[1].1
        } else {
            return Err(PassErr::Retry(id));
        };
        for w in side.windows(2) {
            tri.push([w[0], apex, w[1]]);
        }
    }
    if !right.is_empty() {
        let mut side = vec![br];
        side.extend(right.iter().map(|x| x.1));
        side.push(tr);
        let apex = if bc.len() > 2 && i1 > i0 {
            i1 -= 1;
            bc[i1].1
        } else if tc.len() > 2 && j1 > j0 {
            j1 -= 1;
            tc[j1].1
        } else {
            return Err(PassErr::Retry(id));
        };
        for w in side.windows(2) {
            tri.push([w[0], w[1], apex]);
        }
    }
    let (mut i, mut j) = (i0, j0);
    while !zipped && (i < i1 || j < j1) {
        if j == j1 || (i < i1 && bc[i + 1].0 <= tc[j + 1].0) {
            tri.push([bc[i].1, bc[i + 1].1, tc[j].1]);
            i += 1;
        } else {
            tri.push([bc[i].1, tc[j + 1].1, tc[j].1]);
            j += 1;
        }
    }
    let mut out = Vec::new();
    for t in tri {
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            continue;
        }
        let t = if reversed { [t[0], t[2], t[1]] } else { t };
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let probes = [(a + b + c) / 3.0, (a + b) * 0.5, (b + c) * 0.5, (c + a) * 0.5];
        if probes.iter().any(|q| s.distance(*q) > chord) {
            return Err(PassErr::Retry(id));
        }
        out.push(t);
    }
    Ok(out)
}

/// Tessellate every face to within `chord` mm of its exact surface (the rule and witness in the module doc).
pub fn tessellate(b: &Brep, chord: f64, tol: Tol) -> Result<Tessellation, Refusal> {
    // Nobody to say no.
    tallied(b, chord, tol, &mut Tally::new(0, None))?.ok_or(Refusal::Undecidable)
}

/// BREP-MESH-STOP (LEDGER SR1991): [`tessellate`], the share done told to `watch`, which stops it by saying no: `None` then, and nothing of the mesh. The same bits
/// where it does not. The share is of [`mesh_forecast`]'s work, and stays under one till all is done.
pub fn tessellate_watched(b: &Brep, chord: f64, tol: Tol, watch: &mut dyn FnMut(f64) -> bool) -> Result<Option<Tessellation>, Refusal> {
    let all = mesh_forecast(b, chord, tol)?;
    tallied(b, chord, tol, &mut Tally::new(all, Some(watch)))
}

/// BREP-MESH-STOP (SR1991): the mesh, and what it took, counted ([`crate::meshwork`]).
pub fn tessellate_counted(b: &Brep, chord: f64, tol: Tol) -> Result<(Tessellation, MeshWork), Refusal> {
    let mut work = Tally::new(0, None);
    let t = tallied(b, chord, tol, &mut work)?.ok_or(Refusal::Undecidable)?;
    let _ = work.ask();
    Ok((t, work.done))
}

/// BREP-MESH-STOP (SR1991): what meshing `b` will take, in looks ([`crate::meshwork`]), read off its edges' nodes and its faces' outlines with no face meshed: of the first
/// pass, for one done over is not foreseen.
pub fn mesh_forecast(b: &Brep, chord: f64, tol: Tol) -> Result<u64, Refusal> {
    if !(chord > tol.lin) || !chord.is_finite() {
        return Err(Refusal::BadParam("chord"));
    }
    let step = base_step(b, chord)?;
    let (extra, cuts) = cut_cells(b, tol)?;
    let poles = pole_gaps(b)?;
    let (mut pos, es) = sampled(b, step, 1.0, chord, &extra, &poles, tol)?;
    let mut all = 0.0;
    for (fi, f) in b.faces.iter().enumerate() {
        let (fi, s) = (fi as u32, f.surface);
        let n = b.face_loops(fi).flat_map(|l| &b.loops[l as usize].coedges).map(|&ce| es[b.coedges[ce as usize].edge as usize].len() - 1).sum::<usize>() as f64;
        let Some(uv) = f.uv else {
            all += crate::meshwork::flat(n, b.face_loops(fi).count() as f64);
            continue;
        };
        let whole = matches!(s, Surface::Cone { .. }) || matches!(s, Surface::Torus { .. } | Surface::Sphere { .. }) && can_unroll(b, fi, &s, &uv, tol);
        if cuts[fi as usize].is_none() && (crate::trim::is_cut(b, fi) || whole && !on_grid(b, fi, &s, &uv, &es, &pos, step, tol)?) {
            // One that cannot be laid out stops the meshing there.
            let Ok(l) = laid(b, fi, &s, f.reversed, &es, &mut pos, step, &poles) else { continue };
            let (wide, deep) = spans(&l.rd, l.r, step, chord);
            let area = l.rings.iter().map(|r| (0..r.len()).map(|i| r[i].1.cross(r[(i + 1) % r.len()].1)).sum::<f64>() * 0.5).sum::<f64>();
            let n = l.at.len() as f64;
            all += crate::meshwork::cut(n, l.rings.len() as f64, if deep.is_finite() { libm::fabs(area) / (wide * deep) } else { 0.0 }, l.rd.is_ball());
        } else {
            let (nu, nv) = (pieces(uv.u1 - uv.u0, step)?, if let Surface::Cylinder { .. } | Surface::Cone { .. } = s { 1 } else { pieces(uv.v1 - uv.v0, step)? });
            all += (MADE * 2) as f64 * n.max((nu * nv) as f64);
        }
    }
    Ok(all as u64)
}

fn tallied(b: &Brep, chord: f64, tol: Tol, work: &mut Tally) -> Result<Option<Tessellation>, Refusal> {
    if !(chord > tol.lin) || !chord.is_finite() {
        return Err(Refusal::BadParam("chord"));
    }
    let mut step = base_step(b, chord)?;
    let (extra, cuts) = cut_cells(b, tol)?;
    let poles = pole_gaps(b)?;
    let mut last = None;
    let mut fine = 1.0;
    for _ in 0..7 {
        match pass(b, step, fine, chord, &extra, &cuts, &poles, tol, work) {
            Ok(t) if !shares_an_edge(&t.mesh) => return Ok(Some(t)),
            Err(PassErr::Stopped) => return Ok(None),
            // SLANTED-ROUND (SR1813): never handed on; finer, as a pass that does not close.
            Ok(_) => last = None,
            Err(PassErr::Refuse(r)) => return Err(r),
            Err(PassErr::Retry(id)) => last = Some(Refusal::ChordUnreachable { face: id }),
            Err(PassErr::Crossed(face, n)) => {
                last = Some(Refusal::Triangulation { face });
                if n > CROSSED {
                    break;
                }
            }
        }
        step *= 0.5;
        fine *= 0.25;
    }
    Err(last.unwrap_or(Refusal::Unsupported(THINNER)))
}

/// NEAR-OUTLINES (LEDGER SR1999): a face whose outlines cross as drawn is drawn finer only while it has no more points than this: its clipping goes as their square.
const CROSSED: usize = 1500;

/// SLANTED-ROUND (LEDGER SR1813): metal left thinner than the finest mesh tried (over a hole that all but breaks out).
pub const THINNER: &str = "the metal left beside a cut is thinner than the mesh can be made, so its two sides run together: ask for a finer mesh, or move the cut to \
                           leave more metal, or none";

/// Whether an edge of the mesh has more than two triangles: the two sides of metal thinner than the chord, drawn as one.
fn shares_an_edge(m: &Mesh) -> bool {
    let mut es: Vec<(u32, u32)> = m.triangles.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).map(|(a, b)| (a.min(b), a.max(b))).collect();
    es.sort_unstable();
    es.windows(3).any(|w| w[0] == w[2])
}

/// CUT-CURVED (LEDGER SR1559): each cut cylinder face's cells, their breaks closer than Tol merged (a sliver between
/// two loops' rounding of one u is no cell), and for every arc of such a face the parameters where a cell side crosses
/// it, so each cell's corners are nodes. Every other face: `None`, and no edge gains a sample.
#[allow(clippy::type_complexity)]
fn cut_cells(b: &Brep, tol: Tol) -> Result<(Vec<Vec<f64>>, Vec<Option<Vec<UvBox>>>), Refusal> {
    let mut extra: Vec<Vec<f64>> = vec![Vec::new(); b.edges.len()];
    let mut cuts: Vec<Option<Vec<UvBox>>> = vec![None; b.faces.len()];
    for fi in 0..b.faces.len() as u32 {
        if !crate::trim::is_cut(b, fi) || crate::trim::is_traced(b, fi) {
            continue;
        }
        // CUT-CONE (SR1627): cells add nodes to the face's arcs, which a sphere or torus beyond one cannot take: such a face is cut
        // in its unrolled plane instead, from the arcs' own nodes (a flat milled under a rounded rim leaked there).
        let arcs: Vec<u32> = b.face_loops(fi).flat_map(|lp| b.loops[lp as usize].coedges.iter()).map(|&ce| b.coedges[ce as usize].edge).filter(|&e| matches!(b.edges[e as usize].curve, Curve::Circle { .. })).collect();
        if b.coedges.iter().any(|c| arcs.contains(&c.edge) && matches!(b.faces[b.loops[c.loop_ as usize].face as usize].surface, Surface::Sphere { .. } | Surface::Torus { .. })) {
            continue;
        }
        let Surface::Cylinder { r, .. } = b.faces[fi as usize].surface else { continue };
        let tu = tol.lin / r;
        let loops = crate::trim::unrolled(b, fi)?;
        let raw = crate::trim::cells_of(&loops)?;
        let snap = |xs: &mut Vec<f64>, t: f64| {
            xs.sort_by(|a, c| a.partial_cmp(c).unwrap_or(core::cmp::Ordering::Equal));
            let mut reps: Vec<f64> = Vec::new();
            for &x in xs.iter() {
                if reps.last().map_or(true, |l| x - l > t) {
                    reps.push(x);
                }
            }
            reps
        };
        let mut us: Vec<f64> = raw.iter().flat_map(|c| [c.u0, c.u1]).collect();
        let mut vs: Vec<f64> = raw.iter().flat_map(|c| [c.v0, c.v1]).collect();
        let (ur, vr) = (snap(&mut us, tu), snap(&mut vs, tol.lin));
        let near = |reps: &[f64], x: f64| reps.iter().copied().min_by(|a, c| libm::fabs(a - x).total_cmp(&libm::fabs(c - x))).unwrap_or(x);
        let cells: Vec<UvBox> = raw
            .iter()
            .map(|c| UvBox { u0: near(&ur, c.u0), u1: near(&ur, c.u1), v0: near(&vr, c.v0), v1: near(&vr, c.v1) })
            .filter(|c| c.u1 > c.u0 && c.v1 > c.v0)
            .collect();
        let ces: Vec<u32> = b.face_loops(fi).flat_map(|lp| b.loops[lp as usize].coedges.iter().copied()).collect();
        for (ce, pc) in ces.iter().zip(loops.iter().flatten()) {
            let ei = b.coedges[*ce as usize].edge as usize;
            let e = &b.edges[ei];
            let Curve::Circle { f: cf, .. } = e.curve else { continue };
            let (lo, hi) = (pc.ua.min(pc.ub), pc.ua.max(pc.ub));
            for &u in &ur {
                if u <= lo + tu || u >= hi - tu {
                    continue;
                }
                let (x, y, _) = cf.local(b.faces[fi as usize].surface.point(u, pc.va));
                let mut t = libm::atan2(y, x);
                while t < e.t0 {
                    t += TAU;
                }
                while t > e.t1 {
                    t -= TAU;
                }
                if t >= e.t0 && t <= e.t1 {
                    extra[ei].push(t);
                }
            }
        }
        cuts[fi as usize] = Some(cells);
    }
    Ok((extra, cuts))
}

/// Whether a node lies on a cell's sides (u tried at its three turns).
fn on_cell(s: &Surface, c: &UvBox, p: Vec3, tol: Tol) -> bool {
    let Surface::Cylinder { f, r } = *s else { return false };
    let (x, y, z) = f.local(p);
    let tu = tol.lin / r;
    let e = tol.lin.max(1e-9 * (1.0 + p.mag()));
    let u = libm::atan2(y, x);
    [u, u + TAU, u - TAU, u + 2.0 * TAU].iter().any(|&u| {
        let side_u = (libm::fabs(u - c.u0) <= tu || libm::fabs(u - c.u1) <= tu) && z >= c.v0 - e && z <= c.v1 + e;
        let side_v = (libm::fabs(z - c.v0) <= e || libm::fabs(z - c.v1) <= e) && u >= c.u0 - tu && u <= c.u1 + tu;
        side_u || side_v
    })
}
