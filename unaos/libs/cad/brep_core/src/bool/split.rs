//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean step 5, the split of one face by its sections and imprints
//! (moved unchanged out of src/bool.rs by VUGCUT, LEDGER SR1559: the file was past the 1,500-line cap).

use super::*;
use crate::section::Section;
use crate::trim::{Bow, Piece, Round, cycle_holds, signed_area};

/// The sub-faces of operand `k`'s face `fi`, split by its sections and imprints.
#[allow(clippy::too_many_arguments)]
pub(super) fn face_subs(
    src: &Brep,
    k: usize,
    fi: usize,
    g: &FaceGeo,
    fedges: &[u32],
    pieces: &[Vec<(u32, bool)>],
    secs: &[u32],
    imps: &[u32],
    we: &[WEdge],
    tol: Tol,
) -> Result<Vec<Sub>, Refusal> {
    let face = &src.faces[fi];
    let mut subs = Vec::new();
    let pierced = fedges.iter().any(|&e| pieces[e as usize].len() > 1);
    if secs.is_empty() && imps.is_empty() && !pierced {
        let mut loops = Vec::new();
        for lp in src.face_loops(fi as u32) {
            let l: Vec<(u32, bool)> = src.loops[lp as usize]
                .coedges
                .iter()
                .map(|&ce| {
                    let c = src.coedges[ce as usize];
                    let (w, against) = pieces[c.edge as usize][0];
                    (w, c.reversed != against)
                })
                .collect();
            loops.push(l);
        }
        let (sample, normal) = match g {
            FaceGeo::Planar { f, segs } => (from2(f, inner_point(segs, tol)?), f.z),
            FaceGeo::Box { surface, uv } => {
                let (um, vm) = ((uv.u0 + uv.u1) * 0.5, (uv.v0 + uv.v1) * 0.5);
                let sgn = if face.reversed { -1.0 } else { 1.0 };
                (surface.point(um, vm), surface.normal(um, vm)? * sgn)
            }
            FaceGeo::Other => return Err(Refusal::Unsupported("trimmed curved face")),
            // CUT-CROSS (SR1562): one with a cross section, sampled inside its pieces.
            FaceGeo::Trimmed { surface, pieces, cells, rd } if cells.is_empty() => {
                let (um, vm) = crate::trim::sample(pieces, rd, tol)?;
                let sgn = if face.reversed { -1.0 } else { 1.0 };
                (surface.point(um, vm), surface.normal(um, vm)? * sgn)
            }
            // CUT-CURVED (SR1559): an untouched cut cylinder face, sampled at its first cell's centre.
            FaceGeo::Trimmed { surface, cells, .. } => {
                let c = cells.first().ok_or(Refusal::BadRef { what: "cut face with no cell" })?;
                let (um, vm) = ((c.u0 + c.u1) * 0.5, (c.v0 + c.v1) * 0.5);
                let sgn = if face.reversed { -1.0 } else { 1.0 };
                (surface.point(um, vm), surface.normal(um, vm)? * sgn)
            }
        };
        let trim = matches!(g, FaceGeo::Trimmed { .. });
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: face.uv, loops, sample, normal, parts: Vec::new(), trim });
        return Ok(subs);
    }
    let bound = bound_of(fedges, pieces);
    let mut extra: Vec<u32> = secs.iter().chain(imps.iter()).copied().collect();
    extra.sort_unstable();
    extra.dedup();
    extra.retain(|w| !bound.contains(w));
    match (face.surface, face.uv) {
        (Surface::Plane { .. }, _) => split_planar(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?,
        (Surface::Cylinder { .. }, Some(_)) => split_cylinder(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?,
        // CUT-CONE (SR1627): whole rings keep the band road; any other section, or a face already cut, takes the cut road.
        // DRILL-POINT (LEDGER SR1987): and one that comes to its point where they stand in arcs too, the cutter's seam not on its own.
        (Surface::Cone { f, r0, k: slope }, Some(uv))
            if matches!(g, FaceGeo::Trimmed { .. })
                || !extra.iter().all(|&w| spans(&we[w as usize], &f, uv, tol)) && !((r0 + slope * uv.v0).min(r0 + slope * uv.v1) <= tol.lin && in_rings(&extra, we, &f, tol)) =>
        {
            split_cut(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?
        }
        (Surface::Cone { .. }, Some(uv)) => split_cone(face, k, fi, uv, &bound, &extra, we, tol, &mut subs)?,
        (Surface::Torus { .. } | Surface::Sphere { .. }, Some(_)) => split_cut(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?, // CUT-TORUS (SR1721), CUT-BALL-FACE (SR1930)
        _ => return Err(Refusal::Unsupported("split of a cone or sphere face")),
    }
    Ok(subs)
}

/// A planar face split by a 2D dart arrangement of its edge pieces and sections.
#[allow(clippy::too_many_arguments)]
fn split_planar(
    src: &Brep,
    k: usize,
    fi: usize,
    bound: &[u32],
    secs: &[u32],
    we: &[WEdge],
    g: &FaceGeo,
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let fr = plane_frame(face).ok_or(Refusal::BadRef { what: "planar split of a curved face" })?;
    let ws: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    let nd = ws.len() * 2;
    // Dart 2i runs piece i forward, 2i + 1 backward; the twin of d is d ^ 1.
    let mut segs: Vec<Seg2> = Vec::with_capacity(nd);
    let mut from: Vec<u32> = Vec::with_capacity(nd);
    for d in 0..nd {
        let w = &we[ws[d / 2] as usize];
        let fwd = d % 2 == 0;
        let (ta, tb) = if fwd { (w.t0, w.t1) } else { (w.t1, w.t0) };
        segs.push(seg2(&fr, &w.curve, ta, tb)?);
        from.push(if fwd { w.v[0] } else { w.v[1] });
    }
    let cycles = arrange(&segs, &from, None, k, face.id, tol)?;
    let cseg = |c: &Vec<usize>| -> Vec<Seg2> { c.iter().map(|&d| segs[d]).collect() };
    let areas: Vec<f64> = cycles.iter().map(|c| area2(&cseg(c))).collect();
    let pos_c: Vec<usize> = (0..cycles.len()).filter(|&c| areas[c] > 0.0).collect();
    // Each negative cycle (a component's boundary) joins the smallest positive cycle that strictly contains it.
    let mut holes: Vec<Vec<usize>> = vec![Vec::new(); cycles.len()];
    for c in 0..cycles.len() {
        if areas[c] >= 0.0 {
            continue;
        }
        let q = segs[cycles[c][0]].start();
        let mut best: Option<usize> = None;
        for &p in &pos_c {
            if where2(&cseg(&cycles[p]), q, tol)? == Where::Inside && best.map_or(true, |bp| areas[p] < areas[bp]) {
                best = Some(p);
            }
        }
        if let Some(p) = best {
            holes[p].push(c);
        }
    }
    for &p in &pos_c {
        let mut region = cseg(&cycles[p]);
        for &h in &holes[p] {
            region.extend(cseg(&cycles[h]));
        }
        let sample = from2(&fr, inner_point(&region, tol)?);
        match in_face(g, sample, tol)? {
            Where::Inside => {}
            Where::Outside => continue, // an original hole of the face
            Where::Boundary => return Err(contact("sub-face sample on a boundary", k, face.id, face.id)),
        }
        let lp = |c: usize| -> Vec<(u32, bool)> { cycles[c].iter().map(|&d| (ws[d / 2], d % 2 == 1)).collect() };
        let mut loops = vec![lp(p)];
        for &h in &holes[p] {
            loops.push(lp(h));
        }
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: None, loops, sample, normal: fr.z, parts: Vec::new(), trim: false });
    }
    Ok(())
}

/// A cylinder face (a uv-rectangle) split by full-span iso sections into its uv grid.
#[allow(clippy::too_many_arguments)]
fn split_cylinder(
    src: &Brep,
    k: usize,
    fi: usize,
    bound: &[u32],
    secs: &[u32],
    we: &[WEdge],
    g: &FaceGeo,
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let (Surface::Cylinder { f, r }, Some(uv)) = (face.surface, face.uv) else {
        return Err(Refusal::BadRef { what: "cylinder split of another face" });
    };
    let s = face.surface;
    let tu = tol.lin / r;
    // CUT-CURVED (SR1559): a face already cut, or a section that does not span the face, takes the cut road; every
    // full-span split stays on the grid road below, unchanged.
    let partial = |w: u32| -> bool {
        let e = &we[w as usize];
        match &e.curve {
            Curve::Circle { f: cf, r: cr } if cf.z.cross(f.z).mag() <= tol.ang && libm::fabs(*cr - r) <= tol.lin => {
                libm::fabs(libm::fabs(e.t1 - e.t0) - (uv.u1 - uv.u0)) > tu
            }
            Curve::Line { dir, .. } if dir.cross(f.z).mag() <= tol.ang => {
                let za = (e.curve.point(e.t0) - f.o).dot(f.z);
                let zb = (e.curve.point(e.t1) - f.o).dot(f.z);
                libm::fabs(za.min(zb) - uv.v0) > tol.lin || libm::fabs(za.max(zb) - uv.v1) > tol.lin
            }
            Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => true,
            _ => false,
        }
    };
    if matches!(g, FaceGeo::Trimmed { .. }) || secs.iter().any(|&w| partial(w)) {
        return split_cut(src, k, fi, bound, secs, we, g, tol, subs);
    }
    let mut us = vec![uv.u0, uv.u1];
    let mut vs = vec![uv.v0, uv.v1];
    for &w in secs {
        let e = &we[w as usize];
        match &e.curve {
            Curve::Circle { f: cf, r: cr } if cf.z.cross(f.z).mag() <= tol.ang && libm::fabs(*cr - r) <= tol.lin => {
                if libm::fabs(libm::fabs(e.t1 - e.t0) - (uv.u1 - uv.u0)) > tu {
                    return Err(Refusal::Unsupported("partial cut across a curved face"));
                }
                vs.push((cf.o - f.o).dot(f.z));
            }
            Curve::Line { o, dir } if dir.cross(f.z).mag() <= tol.ang => {
                let (x, y, _) = f.local(*o);
                let mut u = libm::atan2(y, x);
                while u < uv.u0 - tu {
                    u += TAU;
                }
                while u >= uv.u0 + TAU - tu {
                    u -= TAU;
                }
                let za = (e.curve.point(e.t0) - f.o).dot(f.z);
                let zb = (e.curve.point(e.t1) - f.o).dot(f.z);
                if libm::fabs(za.min(zb) - uv.v0) > tol.lin || libm::fabs(za.max(zb) - uv.v1) > tol.lin {
                    return Err(Refusal::Unsupported("partial cut across a curved face"));
                }
                us.push(u);
            }
            _ => return Err(Refusal::Unsupported("oblique cut on a curved face")),
        }
    }
    let lvl = |v: &mut Vec<f64>, t: f64| {
        v.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        v.dedup_by(|x, y| libm::fabs(*x - *y) <= t);
    };
    lvl(&mut us, tu);
    lvl(&mut vs, tol.lin);
    let cand: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    let sgn = if face.reversed { -1.0 } else { 1.0 };
    for j in 0..vs.len() - 1 {
        for i in 0..us.len() - 1 {
            let (u0, u1, v0, v1) = (us[i], us[i + 1], vs[j], vs[j + 1]);
            let lp = cell_loop(s, uv, UvBox { u0, u1, v0, v1 }, face.reversed, &cand, we, tol)?;
            let (um, vm) = ((u0 + u1) * 0.5, (v0 + v1) * 0.5);
            subs.push(Sub {
                k,
                src: fi as u32,
                surface: s,
                reversed: face.reversed,
                uv: Some(UvBox { u0, u1, v0, v1 }),
                loops: vec![lp],
                sample: s.point(um, vm),
                normal: s.normal(um, vm)? * sgn,
                parts: Vec::new(),
                trim: false,
            });
        }
    }
    Ok(())
}

/// CSINK-TIP (SR1625): whether an edge is a ring about a cone's axis right across the face's turn.
fn spans(e: &WEdge, f: &Frame, uv: UvBox, tol: Tol) -> bool {
    matches!(&e.curve, Curve::Circle { f: cf, .. } if cf.z.cross(f.z).mag() <= tol.ang && libm::fabs(libm::fabs(e.t1 - e.t0) - (uv.u1 - uv.u0)) <= tol.lin / e.curve.point(e.t0).dist(cf.o))
}

/// DRILL-POINT (SR1987): whether every one of `ws` runs about the axis. Then those at each height go right round between them: a part of a ring ends on an edge that
/// does not run so.
fn in_rings(ws: &[u32], we: &[WEdge], f: &Frame, tol: Tol) -> bool {
    ws.iter().all(|&w| match &we[w as usize].curve {
        Curve::Circle { f: cf, .. } => {
            let (x, y, _) = f.local(cf.o);
            cf.z.cross(f.z).mag() <= tol.ang && libm::hypot(x, y) <= tol.lin
        }
        _ => false,
    })
}

/// CSINK-TIP (SR1625): a cone face split by rings right across it into bands, each its own uv box (the rings are circles about
/// the axis: bool/mod.rs `whole_ring`), its loop by [`cell_loop`].
#[allow(clippy::too_many_arguments)]
fn split_cone(face: &Face, k: usize, fi: usize, uv: UvBox, bound: &[u32], secs: &[u32], we: &[WEdge], tol: Tol, subs: &mut Vec<Sub>) -> Result<(), Refusal> {
    let s = face.surface;
    let f = *s.frame();
    let mut vs = vec![uv.v0, uv.v1];
    for &w in secs {
        let e = &we[w as usize];
        match &e.curve {
            Curve::Circle { f: cf, .. } => vs.push(f.local(cf.o).2), // about the axis, whole or in arcs: `face_subs` has asked
            _ => return Err(Refusal::Unsupported(ON_CONE)),
        }
    }
    vs.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
    vs.dedup_by(|x, y| libm::fabs(*x - *y) <= tol.lin);
    let cand: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    let sgn = if face.reversed { -1.0 } else { 1.0 };
    for w in vs.windows(2) {
        let cell = UvBox { v0: w[0], v1: w[1], ..uv };
        let (um, vm) = ((uv.u0 + uv.u1) * 0.5, (w[0] + w[1]) * 0.5);
        subs.push(Sub {
            k,
            src: fi as u32,
            surface: s,
            reversed: face.reversed,
            uv: Some(cell),
            loops: vec![cell_loop(s, uv, cell, face.reversed, &cand, we, tol)?],
            sample: s.point(um, vm),
            normal: s.normal(um, vm)? * sgn,
            parts: Vec::new(),
            trim: false,
        });
    }
    Ok(())
}

/// THE loop of a cylinder face's uv cell `cell` (VUGMERGEEDGE, LEDGER SR1348: moved out of `split_cylinder` unchanged,
/// so the merge of two co-cylinder faces in step 6c builds its loop the same way): counter-clockwise about S_u x S_v,
/// +u, +v, -u, -v, each side the chain of pieces of `cand` along it; reversed with the face. `uv` is the face's own
/// box (its u0 anchors the angle of a piece).
pub(super) fn cell_loop(s: Surface, uv: UvBox, cell: UvBox, reversed: bool, cand: &[u32], we: &[WEdge], tol: Tol) -> Result<Vec<(u32, bool)>, Refusal> {
    // CSINK-TIP (SR1625): a cone's cell is the same, its radius r0 + k v and its rulings sqrt(1 + k^2) long per unit of v.
    let (f, r0, slope) = match s {
        Surface::Cylinder { f, r } => (f, r, 0.0),
        Surface::Cone { f, r0, k } => (f, r0, k),
        _ => return Err(Refusal::BadRef { what: "cylinder cell of another surface" }),
    };
    // CUT-CONE (SR1627): a cell that comes to the tip has no angle there to be within Tol of (the quotient was infinite, and the
    // turns below never ended): its rim's is used, and its side at the tip is no piece at all.
    let (ra, rb) = (r0 + slope * cell.v0, r0 + slope * cell.v1);
    let tu = tol.lin / if slope == 0.0 { r0 } else if ra.min(rb) > tol.lin { ra.min(rb) } else { ra.max(rb) };
    let side = |ua: f64, va: f64, ub: f64, vb: f64| -> Result<Vec<(u32, bool)>, Refusal> {
        let along_u = libm::fabs(vb - va) <= tol.lin;
        let r = r0 + slope * va;
        if along_u && r <= tol.lin {
            return Ok(Vec::new());
        }
        let mut hits: Vec<(f64, u32, bool)> = Vec::new();
        let mut total = 0.0;
        for &w in cand {
            let e = &we[w as usize];
            let tm = (e.t0 + e.t1) * 0.5;
            let pm = e.curve.point(tm);
            if s.distance(pm) > tol.lin {
                continue;
            }
            let (x, y, c) = f.local(pm);
            let mut u = libm::atan2(y, x);
            while u < uv.u0 - tu {
                u += TAU;
            }
            while u >= uv.u0 + TAU - tu {
                u -= TAU;
            }
            let (key, dir, len) = if along_u {
                let (lo, hi) = (ua.min(ub), ua.max(ub));
                if !matches!(e.curve, Curve::Circle { .. }) || libm::fabs(c - va) > tol.lin || !(u > lo && u < hi) {
                    continue;
                }
                ((u - ua) * (ub - ua).signum(), s.du(u, va) * (ub - ua).signum(), (e.t1 - e.t0) * r)
            } else {
                let du = wrap(u - ua);
                let (lo, hi) = (va.min(vb), va.max(vb));
                if !matches!(e.curve, Curve::Line { .. }) || !(du <= tu || du >= TAU - tu) || !(c > lo && c < hi) {
                    continue;
                }
                ((c - va) * (vb - va).signum(), f.z * (vb - va).signum(), e.t1 - e.t0)
            };
            let tg = e.curve.tangent(tm).unwrap_or(Vec3::ZERO);
            hits.push((key, w, tg.dot(dir) < 0.0));
            total += len;
        }
        let want = if along_u { libm::fabs(ub - ua) * r } else { libm::fabs(vb - va) * libm::sqrt(1.0 + slope * slope) };
        if hits.is_empty() || libm::fabs(total - want) > tol.lin * (hits.len() + 1) as f64 {
            return Err(Refusal::Unsupported("pierced curved face boundary off the cut grid"));
        }
        hits.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal));
        Ok(hits.into_iter().map(|h| (h.1, h.2)).collect())
    };
    let (u0, u1, v0, v1) = (cell.u0, cell.u1, cell.v0, cell.v1);
    let mut lp = side(u0, v0, u1, v0)?;
    lp.extend(side(u1, v0, u1, v1)?);
    lp.extend(side(u1, v1, u0, v1)?);
    lp.extend(side(u0, v1, u0, v0)?);
    if reversed {
        lp.reverse();
        for c in &mut lp {
            c.1 = !c.1;
        }
    }
    Ok(lp)
}

/// CORNER-RIB (LEDGER SR1666): how far apart, in Tol.lin, two edges that leave a corner along one tangent must stand at the end of the
/// shorter of them to be told apart by their bend (their gap there is the bends' difference times l^2 / 2). One: nearer than Tol.lin
/// all the way along they are one edge to every other test here, and an order read off them would be an order of rounding.
const PARTED: f64 = 1.0;

/// How far an edge gets from its start: its chord, an arc past half a turn its diameter (FLAT-INTO-ROUND, LEDGER SR1751: a whole circle
/// comes back to its start, and its chord of nothing had it taken for the line it touches there).
fn reach(s: &Seg2) -> f64 {
    match s {
        Seg2::Arc(a) if libm::fabs(a.sweep) > PI => 2.0 * a.radius,
        _ => (s.end() - s.start()).mag(),
    }
}

/// THE dart arrangement (lifted unchanged out of `split_planar` by CUT-CURVED, LEDGER SR1559, so the cut cylinder road
/// uses the same one): dart 2i runs piece i forward, 2i + 1 backward; `segs[d]` gives each dart's start direction and
/// `from[d]` its start vertex; the result is the face cycles, each region on its darts' left.
fn arrange(segs: &[Seg2], from: &[u32], bent: Option<&dyn Fn(usize) -> (f64, f64)>, k: usize, id: Id, tol: Tol) -> Result<Vec<Vec<usize>>, Refusal> {
    let nd = segs.len();
    // Outgoing darts per vertex, sorted counter-clockwise by the tangent angle at their start; two that leave along one tangent (a flat
    // running into the round it touches, CORNER-RIB) by how they bend from it, the one bending further left the later.
    let mut outd: Vec<(u32, f64, usize)> = (0..nd).map(|d| (from[d], start_angle(&segs[d]), d)).collect();
    outd.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal)));
    let (mut pos, mut gs, mut gl) = (vec![0usize; nd], vec![0usize; nd], vec![0usize; nd]);
    let mut i = 0;
    while i < nd {
        let mut j = i;
        while j < nd && outd[j].0 == outd[i].0 {
            j += 1;
        }
        // A tie across the cut at pi: its darts come first.
        while j - i > 1 && outd[j - 1].1 > outd[i].1 + TAU - PI && outd[i].1 + TAU - outd[j - 1].1 <= tol.ang {
            outd[j - 1].1 -= TAU;
            outd[i..j].rotate_right(1);
        }
        let mut x = i;
        while x < j {
            let mut y = x + 1;
            while y < j && outd[y].1 - outd[y - 1].1 <= tol.ang {
                y += 1;
            }
            if y - x > 1 {
                // WEB-FOOT (LEDGER SR1989): on a round face, or against an ellipse, only where one edge ends on the other: two that both go on past the corner, tied the other
                // way too, touch there and no more.
                let back = |a: f64| libm::fabs(libm::fabs(libm::remainder(a - outd[x].1, TAU)) - PI) <= tol.ang;
                let ovals = outd[x..y].iter().any(|o| matches!(segs[o.2], Seg2::Oval(_)));
                if (bent.is_some() || ovals) && outd[i..j].iter().filter(|o| back(o.1)).count() > 1 {
                    return Err(contact("tangent curves meet", k, id, id));
                }
                let mut run: Vec<(f64, f64, usize)> = Vec::with_capacity(y - x);
                for o in &outd[x..y] {
                    let s = &segs[o.2];
                    let (bend, far) = match bent {
                        Some(f) => f(o.2),
                        None => (start_bend(s).ok_or(contact("tangent curves meet", k, id, id))?, reach(s)),
                    };
                    run.push((bend, far, o.2));
                }
                run.sort_by(|p, q| p.0.partial_cmp(&q.0).unwrap_or(Ordering::Equal));
                for w in run.windows(2) {
                    let l = w[0].1.min(w[1].1);
                    if (w[1].0 - w[0].0) * l * l * 0.5 <= PARTED * tol.lin {
                        return Err(contact("tangent curves meet", k, id, id));
                    }
                }
                for (o, r) in outd[x..y].iter_mut().zip(run) {
                    o.2 = r.2;
                }
            }
            x = y;
        }
        for x in i..j {
            pos[outd[x].2] = x;
            gs[outd[x].2] = i;
            gl[outd[x].2] = j - i;
        }
        i = j;
    }
    // next(d): the outgoing dart just clockwise of d's twin at d's head (the region stays on the left).
    let next = |d: usize| -> usize {
        let t = d ^ 1;
        let (p, s, l) = (pos[t], gs[t], gl[t]);
        outd[s + (p - s + l - 1) % l].2
    };
    let mut seen = vec![false; nd];
    let mut cycles: Vec<Vec<usize>> = Vec::new();
    for d0 in 0..nd {
        if seen[d0] {
            continue;
        }
        let mut cyc = Vec::new();
        let mut d = d0;
        while !seen[d] {
            seen[d] = true;
            cyc.push(d);
            d = next(d);
        }
        if d != d0 {
            return Err(Refusal::BadRef { what: "boolean arrangement cycle" });
        }
        cycles.push(cyc);
    }
    Ok(cycles)
}

/// CUT-CURVED (LEDGER SR1559): a cylinder face cut part way (a keyway, a slot, a flat ending along a shaft), or a face
/// already cut, split by THE dart arrangement in its unrolled plane (U = r (u - u0), v: millimetres, an isometry).
/// Every piece lies along the axis (a line, vertical) or around it (a coaxial circle, horizontal), else the cut is
/// refused `oblique cut on a curved face` as before; CUT-CROSS (SR1562): or it is a cross section (cylcyl.rs) or a sloped flat's ellipse (section.rs), whose tangent,
/// area, containment and sample point trim.rs reads on the exact curve. The darts' order at a vertex reads only their start directions, so
/// the seam's two sides need no special case; each cycle is then placed by walking its pieces' advances from an arc's
/// midpoint (whose angle is never the seam's): one that does not come back to its start goes round the axis and is
/// refused [`crate::trim::WINDS`]. Holes join the smallest positive cycle holding them (tried at U and U -+ 2 pi r).
/// Each kept sub-face is cut (`trim`), its uv the bounding box of its cycle.
/// CUT-CONE (SR1627): a cone face takes the same road, a ruling where a cylinder has a line along its axis, a flat's section
/// (conic.rs) beside the others, U = r (u - u0) at the face's largest radius r: no isometry now, but one stretch of the plane for
/// every dart at a vertex, which keeps their order; areas are compared, never quoted. Refused where it reaches the tip.
/// CUT-TORUS (SR1721): a torus face the same again (trim.rs), U at its largest radius, v the angle about the tube. CUT-WHOLE-TUBE (LEDGER SR1756): one right
/// round its tube too; CUT-BALL-FACE (SR1930): and a ball's, a torus's whose ring has no radius, clear of its poles; a cycle there that climbs a whole turn is refused [`crate::trim::WHOLE_TUBE`].
#[allow(clippy::too_many_arguments)]
fn split_cut(
    src: &Brep,
    k: usize,
    fi: usize,
    bound: &[u32],
    secs: &[u32],
    we: &[WEdge],
    g: &FaceGeo,
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let Some((rd, uv)) = face.uv.and_then(|uv| Round::face(&face.surface, &uv).map(|r| (r, uv))) else {
        return Err(Refusal::BadRef { what: "cylinder split of another face" });
    };
    let ws: Vec<u32> = bound.iter().chain(secs.iter()).copied().collect();
    if rd.is_ball() {
        // BALL-FACE-POLE (SR1933): a pole the face holds is a corner its seam runs to, and nothing but a meridian comes near it.
        let ends: Vec<Vec3> = ws.iter().flat_map(|&w| [we[w as usize].curve.point(we[w as usize].t0), we[w as usize].curve.point(we[w as usize].t1)]).collect();
        if !crate::trim::poles_held(&rd, &uv, &ends, tol) {
            return Err(Refusal::Unsupported(crate::trim::ON_POLE));
        }
        for &w in &ws {
            let e = &we[w as usize];
            for v in [uv.v0, uv.v1].into_iter().filter(|&v| rd.at(v) <= tol.lin) {
                let p = rd.f.o + rd.f.z * (rd.m * v.signum());
                let off = match Section::on_face(&e.curve, &rd) {
                    Some(c) => c.arc_dist(e.t0, e.t1, p),
                    None if rd.rung(&e.curve) => continue,
                    None => rd.at(z_of(&rd, &e.curve, e.t0)),
                };
                if off <= tol.lin {
                    return Err(Refusal::Unsupported(crate::trim::BY_POLE));
                }
            }
        }
    }
    if !rd.is_ball() && rd.slim(&uv) <= tol.lin {
        return Err(Refusal::Unsupported(if rd.m > 0.0 { crate::trim::ON_AXIS } else { crate::trim::ON_TIP }));
    }
    let (f, r) = (rd.f, rd.wide(&uv));
    let s = face.surface;
    let nd = ws.len() * 2;
    let u_of = |p: Vec3| {
        let (x, y, _) = f.local(p);
        let mut u = libm::atan2(y, x);
        while u < uv.u0 {
            u += TAU;
        }
        while u >= uv.u0 + TAU {
            u -= TAU;
        }
        u
    };
    // Per piece: its u advance (forward), v at its start and end, an arc's midpoint u, the u from its start to there, and a
    // cross section's curve (CUT-CROSS, SR1562).
    let mut info: Vec<(f64, f64, f64, Option<f64>, f64, Option<Bow>)> = Vec::with_capacity(ws.len());
    for &w in &ws {
        let e = &we[w as usize];
        let z = |t: f64| if rd.m > 0.0 { rd.v_of(e.curve.point(t)) } else { (e.curve.point(t) - f.o).dot(f.z) };
        match &e.curve {
            // CUT-TORUS (SR1721): a circle about the tube stands at one u, a circle about the axis at one v.
            c if rd.m > 0.0 && rd.rung(c) => {
                let (va, vb) = rd.rung_v(c, e.t0, e.t1);
                info.push((0.0, va, vb, None, 0.0, None));
            }
            c @ Curve::Circle { f: cf, r: cr } if rd.m > 0.0 && Section::on_face(c, &rd).is_none() => {
                let adv = (e.t1 - e.t0) * if cf.z.dot(f.z) > 0.0 { 1.0 } else { -1.0 };
                let (tm, v) = ((e.t0 + e.t1) * 0.5, if rd.is_ball() { rd.level_v(cf, *cr) } else { z(e.t0) });
                info.push((adv, v, v, Some(u_of(e.curve.point(tm))), adv * 0.5, None));
            }
            Curve::Line { dir, .. } if if rd.k == 0.0 { dir.cross(f.z).mag() <= tol.ang } else { [e.t0, e.t1].iter().all(|&t| s.distance(e.curve.point(t)) <= tol.lin) } => info.push((0.0, z(e.t0), z(e.t1), None, 0.0, None)),
            Curve::Circle { f: cf, r: cr } if rd.m == 0.0 && cf.z.cross(f.z).mag() <= tol.ang && libm::fabs(*cr - rd.at((cf.o - f.o).dot(f.z))) <= tol.lin => {
                let adv = (e.t1 - e.t0) * if cf.z.dot(f.z) > 0.0 { 1.0 } else { -1.0 };
                let v = (cf.o - f.o).dot(f.z);
                info.push((adv, v, v, Some(u_of(e.curve.point((e.t0 + e.t1) * 0.5))), adv * 0.5, None));
            }
            c => {
                let c = Section::on_face(c, &rd).ok_or(Refusal::Unsupported("oblique cut on a curved face"))?;
                let w = c.own(&rd, e.t0, e.t1);
                let (on, tm) = (w.c.on(&f), (w.ta + w.tb) * 0.5);
                let (va, vb) = if rd.whole { (rd.bow_v(&w, w.ta), rd.bow_v(&w, w.tb)) } else { (z(e.t0), z(e.t1)) };
                info.push((on.du(w.ta, w.tb), va, vb, Some(u_of(w.c.point(tm))), on.du(w.ta, tm), Some(w)));
            }
        }
    }
    // The darts' start directions (positions are placed per cycle below).
    let mut segs: Vec<Seg2> = Vec::with_capacity(nd);
    let mut heads: Vec<Seg2> = Vec::with_capacity(nd);
    let mut from: Vec<u32> = Vec::with_capacity(nd);
    for d in 0..nd {
        let (adv, va, vb, _, _, bow) = info[d / 2];
        let w = &we[ws[d / 2] as usize];
        let (a, b) = if d % 2 == 0 { (va, vb) } else { (vb, va) };
        let du = if d % 2 == 0 { adv } else { -adv };
        // CUT-WHOLE-TUBE (SR1756): the seam of a face right round its tube bounds it from below run one way, from above run the other.
        let (a, b) = if rd.whole && bow.is_none() && a == b && adv != 0.0 { (rd.ring_v(a, du), rd.ring_v(b, du)) } else { (a, b) };
        segs.push(Seg2::Line(Vec2::new(0.0, a), Vec2::new(du * r, b)));
        // The arrangement reads only the direction a dart leaves in: a cross section's is its tangent there. BALL-FACE-POLE (SR1933): from a pole every
        // meridian leaves one way in (u, v), and in order of its u round the upper pole, against it round the lower, as seen from outside.
        let start = w.curve.point(if d % 2 == 0 { w.t0 } else { w.t1 });
        let polar = rd.pole(start).filter(|_| rd.rung(&w.curve)).map(|v| rd.rung_u(&w.curve, w.t0, w.t1) * v.signum());
        heads.push(if let Some(a) = polar { Seg2::Line(Vec2::ZERO, Vec2::new(libm::cos(a), libm::sin(a))) } else { match bow {
            Some(c) => {
                let s = if d % 2 == 0 { 1.0 } else { -1.0 } * (c.tb - c.ta).signum();
                let (du, dv) = c.c.on(&f).speed(if d % 2 == 0 { c.ta } else { c.tb });
                Seg2::Line(Vec2::ZERO, Vec2::new(du * r * s, dv * s))
            }
            None => segs[d],
        } });
        from.push(if d % 2 == 0 { w.v[0] } else { w.v[1] });
    }
    // A cone's cycles are always read as trim.rs's pieces.
    let bowed = rd.k != 0.0 || rd.m > 0.0 || info.iter().any(|x| x.5.is_some());
    // WEB-FOOT (LEDGER SR1989): how a dart bends from its start, and how far it goes, in the unrolled plane: an edge at one u or one v is straight there, a section has its
    // own curve's bend. Asked only of two that leave along one tangent: a rounding's edge on the wall it runs into, and that wall's own foot.
    let bent = |d: usize| -> (f64, f64) {
        let Some(c) = info[d / 2].5 else { return (0.0, reach(&segs[d])) };
        let (ta, tb) = if d % 2 == 0 { (c.ta, c.tb) } else { (c.tb, c.ta) };
        let (on, h) = (c.c.on(&f), (tb - ta) * 1e-4);
        let (a, b) = (on.speed(ta), on.speed(ta + h));
        let (w, turn) = (Vec2::new(a.0 * r, a.1) * h.signum(), Vec2::new((b.0 - a.0) * r / h, (b.1 - a.1) / h));
        (w.cross(turn) / libm::pow(w.mag(), 3.0), Vec2::new(on.du(ta, tb) * r, on.v(tb) - on.v(ta)).mag())
    };
    let cycles = arrange(&heads, &from, Some(&bent), k, face.id, tol)?;
    // Each cycle placed in the unrolled plane.
    let period = TAU * r;
    let mut placed: Vec<Vec<Seg2>> = Vec::with_capacity(cycles.len());
    let mut outside: Vec<bool> = Vec::with_capacity(cycles.len());
    // CUT-CROSS (SR1562): a face with a cross section reads its cycles as trim.rs's pieces, on the exact curves.
    let mut rows: Vec<Vec<Piece>> = Vec::with_capacity(cycles.len());
    for cyc in &cycles {
        // BALL-FACE-POLE (SR1933): the poles a cycle passes, each between two of its darts: (after which, its v, the u gained along it).
        let mut poles: Vec<(usize, f64, f64)> = Vec::new();
        let mut pts: Vec<Vec2> = Vec::with_capacity(cyc.len() + 1);
        let mut at = Vec2::new(0.0, match segs[cyc[0]] {
            Seg2::Line(a, _) => a.y,
            _ => 0.0,
        });
        let mut anchor: Option<f64> = None;
        let mut climb = 0.0;
        for (i, &d) in cyc.iter().enumerate() {
            let Seg2::Line(a, b) = segs[d] else { return Err(Refusal::BadRef { what: "cut dart" }) };
            let du = b.x - a.x;
            climb += b.y - a.y;
            if let (None, Some(um)) = (anchor, info[d / 2].3) {
                let half = match info[d / 2] {
                    (_, _, _, _, h, Some(_)) => (if d % 2 == 0 { h } else { h - info[d / 2].0 }) * r,
                    _ => du * 0.5,
                };
                anchor = Some((um - uv.u0) * r - (at.x + half));
            }
            pts.push(Vec2::new(at.x, a.y));
            at = Vec2::new(at.x + du, b.y);
            let w = &we[ws[d / 2] as usize];
            if let Some(v) = rd.pole(w.curve.point(if d % 2 == 0 { w.t1 } else { w.t0 })) {
                let on = &we[ws[cyc[(i + 1) % cyc.len()] / 2] as usize];
                let (from, to) = (rd.rung_u(&w.curve, w.t0, w.t1), rd.rung_u(&on.curve, on.t0, on.t1));
                let turn = rd.round_pole(v, from, to);
                if anchor.is_none() {
                    let um = uv.u0 + libm::fmod(libm::fmod(from + turn * 0.5 - uv.u0, TAU) + TAU, TAU);
                    anchor = Some((um - uv.u0) * r - (at.x + turn * r * 0.5));
                }
                poles.push((i, v, turn));
                at = Vec2::new(at.x + turn * r, b.y);
            }
        }
        // CUT-WHOLE-TUBE (SR1756): the same of one that goes round the tube: beyond a bend's own end.
        let round = rd.whole && libm::fabs(climb) > PI;
        if round || libm::fabs(at.x) > period * 0.5 {
            // A cycle of the face's own boundary that goes round is the outside beyond a whole boundary circle (the
            // planar road's unbounded cycle); one that uses a section goes round inside the face: refused.
            if cyc.iter().all(|&d| d / 2 < bound.len()) {
                outside.push(true);
                placed.push(Vec::new());
                rows.push(Vec::new());
                continue;
            }
            return Err(Refusal::Unsupported(if round { crate::trim::WHOLE_TUBE } else { crate::trim::WINDS }));
        }
        outside.push(false);
        let off = anchor.ok_or(Refusal::BadRef { what: "cut cylinder cycle with no arc" })?;
        let n = pts.len();
        if bowed {
            let u = |i: usize| uv.u0 + (pts[i % n].x + off) / r;
            let mut row: Vec<Piece> = Vec::with_capacity(n + poles.len());
            for (i, &d) in cyc.iter().enumerate() {
                let bow = info[d / 2].5;
                let (va, vb) = (segs[d].start().y, segs[d].end().y);
                let pole = poles.iter().find(|p| p.0 == i);
                // Along an edge at one u to a pole the next piece starts where this one ends, not where the next edge does.
                let ub = if pole.is_some() { u(i) } else { u(i + 1) };
                row.push(Piece { ua: u(i), va, ub, vb, bow: bow.map(|c| if d % 2 == 0 { c } else { Bow { ta: c.tb, tb: c.ta, ..c } }) });
                if let Some(&(_, v, _)) = pole {
                    row.push(Piece { ua: ub, va: v, ub: u(i + 1), vb: v, bow: None });
                }
            }
            rows.push(row);
        }
        placed.push((0..n).map(|i| Seg2::Line(pts[i] + Vec2::new(off, 0.0), pts[(i + 1) % n] + Vec2::new(off, 0.0))).collect());
    }
    let areas: Vec<f64> = placed.iter().zip(&outside)
        .enumerate()
        .map(|(i, (c, &o))| if o { 0.0 } else if bowed { signed_area(&rows[i], &f) * r } else { area2(c) })
        .collect();
    let pos_c: Vec<usize> = (0..cycles.len()).filter(|&c| areas[c] > 0.0).collect();
    let mut holes: Vec<Vec<usize>> = vec![Vec::new(); cycles.len()];
    for c in 0..cycles.len() {
        if areas[c] >= 0.0 {
            continue;
        }
        let q = placed[c][0].start();
        let mut best: Option<usize> = None;
        for &p in &pos_c {
            let mut inside = false;
            for sh in [0.0, period, -period] {
                let q = q + Vec2::new(sh, 0.0);
                let there = if bowed { cycle_holds(&rows[p], &rd, uv.u0 + q.x / r, q.y, tol)? } else { where2(&placed[p], q, tol)? == Where::Inside };
                if there {
                    inside = true;
                }
            }
            if inside && best.map_or(true, |bp| areas[p] < areas[bp]) {
                best = Some(p);
            }
        }
        if let Some(p) = best {
            holes[p].push(c);
        }
    }
    let sgn = if face.reversed { -1.0 } else { 1.0 };
    for &p in &pos_c {
        let mut region = placed[p].clone();
        let mut row: Vec<Vec<Piece>> = if bowed { vec![rows[p].clone()] } else { Vec::new() };
        for &h in &holes[p] {
            // A hole placed a period away from its cycle is brought next to it.
            let (lo, hi) = if bowed {
                // ONE-CORNER-OUTLINE (LEDGER SR1934): of the curves, not of the corners: an outline of one closed curve has one corner, and a hole beside it was
                // taken for one a turn away.
                let b = crate::trim::bounds(&rows[p..=p], &f);
                ((b.u0 - uv.u0) * r, (b.u1 - uv.u0) * r)
            } else {
                placed[p].iter().fold((f64::INFINITY, f64::NEG_INFINITY), |m, sg| (m.0.min(sg.start().x), m.1.max(sg.start().x)))
            };
            let hx = placed[h][0].start().x;
            let sh = if hx < lo { period } else if hx > hi { -period } else { 0.0 };
            region.extend(placed[h].iter().map(|sg| match sg {
                Seg2::Line(a, b) => Seg2::Line(*a + Vec2::new(sh, 0.0), *b + Vec2::new(sh, 0.0)),
                other => *other,
            }));
            if bowed {
                row.push(rows[h].iter().map(|x| Piece { ua: x.ua + sh / r, ub: x.ub + sh / r, ..*x }).collect());
            }
        }
        let (us, vs) = if bowed {
            crate::trim::sample(&row, &rd, tol)?
        } else {
            let q = inner_point(&region, tol)?;
            (uv.u0 + q.x / r, q.y)
        };
        let sample = s.point(us, vs);
        match in_face(g, sample, tol)? {
            Where::Inside => {}
            Where::Outside => continue,
            Where::Boundary => return Err(contact("sub-face sample on a boundary", k, face.id, face.id)),
        }
        let mut bx = UvBox { u0: f64::INFINITY, u1: f64::NEG_INFINITY, v0: f64::INFINITY, v1: f64::NEG_INFINITY };
        for sg in &placed[p] {
            let a = sg.start();
            bx.u0 = bx.u0.min(uv.u0 + a.x / r);
            bx.u1 = bx.u1.max(uv.u0 + a.x / r);
            bx.v0 = bx.v0.min(a.y);
            bx.v1 = bx.v1.max(a.y);
        }
        if bowed {
            bx = crate::trim::bounds(&row, &f);
        }
        // The cycles run counter-clockwise about S_u x S_v; a reversed face (a hole's wall) runs them back, as `cell_loop`
        // does (VUG-HOLE-FEATURE SR1560: missing, a blind hole cut into a hole's wall refused `NotClosed`).
        let lp = |c: usize| -> Vec<(u32, bool)> {
            let on = cycles[c].iter().map(|&d| (ws[d / 2], d % 2 == 1));
            if face.reversed { on.rev().map(|(w, back)| (w, !back)).collect() } else { on.collect() }
        };
        let mut loops = vec![lp(p)];
        for &h in &holes[p] {
            loops.push(lp(h));
        }
        subs.push(Sub {
            k,
            src: fi as u32,
            surface: s,
            reversed: face.reversed,
            uv: Some(bx),
            loops,
            sample,
            normal: s.normal(us, vs)? * sgn,
            parts: Vec::new(),
            trim: true,
        });
    }
    Ok(())
}

/// The v of an edge's point on the walk's surface.
fn z_of(rd: &Round, c: &Curve, t: f64) -> f64 {
    rd.v_of(c.point(t))
}

/// COLLAR-OVER-CUT (LEDGER SR1726): whether point `p` of its cylinder lies inside cut sub-face `s`: read as any cut face is, from its loops.
pub(super) fn cut_holds(s: &Sub, p: Vec3, we: &[WEdge], tol: Tol) -> Result<bool, Refusal> {
    let mut b = Brep::new();
    let name = Name { op: OpKind::Boolean, role: Role::Section, a: 0, b: 0 };
    let mut at: Vec<(u32, u32)> = Vec::new();
    let mut corner = |b: &mut Brep, v: u32, p: Vec3| match at.iter().find(|x| x.0 == v) {
        Some(x) => x.1,
        None => {
            at.push((v, b.add_vertex(name, p)));
            at[at.len() - 1].1
        }
    };
    let loops: Vec<Vec<(u32, bool)>> = s
        .loops
        .iter()
        .map(|l| {
            l.iter()
                .map(|&(w, rev)| {
                    let e = &we[w as usize];
                    let v = [corner(&mut b, e.v[0], e.curve.point(e.t0)), corner(&mut b, e.v[1], e.curve.point(e.t1))];
                    (b.add_edge(name, e.curve.clone(), e.t0, e.t1, v[0], v[1]), rev)
                })
                .collect()
        })
        .collect();
    let f = b.add_face(name, s.surface, s.reversed, s.uv, &loops);
    Ok(in_face(&crate::classify::face_geo(&b, f)?, p, tol)? == Where::Inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lens between a line and an arc that leave one corner along one tangent (the arc's radius so large, its length so short, that
    /// the gap at its end is `gap`): two faces when they part by more than Tol.lin, else refused.
    #[test]
    fn edges_that_part_by_less_than_the_tolerance_are_not_ordered() {
        let tol = Tol::DEFAULT;
        let id = Id(1);
        for (gap, ok) in [(3e-6, true), (1.01e-6, true), (0.99e-6, false), (1e-7, false)] {
            let (l, r) = (1.0, 0.5 / gap);
            let arc = geom_core::Arc2::new(Vec2::new(0.0, r), r, -PI / 2.0, l / r).unwrap();
            let end = Seg2::Arc(arc).end();
            let (o, p) = (Vec2::new(0.0, 0.0), Vec2::new(l, 0.0));
            let back = geom_core::Arc2::new(Vec2::new(0.0, r), r, -PI / 2.0 + l / r, -l / r).unwrap();
            // Pieces: the flat o -> p, the arc o -> end, the short side p -> end; each dart and its twin.
            let segs = [Seg2::Line(o, p), Seg2::Line(p, o), Seg2::Arc(arc), Seg2::Arc(back), Seg2::Line(p, end), Seg2::Line(end, p)];
            let got = arrange(&segs, &[0, 1, 0, 2, 1, 2], None, 0, id, tol);
            assert_eq!(got.is_ok(), ok, "a gap of {gap}: {got:?}");
            if let Ok(cycles) = got {
                assert_eq!(cycles.len(), 2);
                assert!(cycles.iter().any(|c| c.contains(&0) && c.contains(&4) && c.contains(&3)), "the flat, the side, back along the arc: {cycles:?}");
            }
        }
    }

    /// CUT-WHOLE-TUBE (LEDGER SR1756): a face right round its tube, cut by a ring round the tube, is two when its seam is among the pieces, as it always is;
    /// with the seam left out nothing bounds what lies between, and the walk says so. No known cut reaches that: this is the call itself.
    #[test]
    fn a_tube_with_no_seam_is_refused_by_name() {
        use crate::{Arc2, revolve};
        use sketch_core::{Edge, EntityId, Loop, Profile};
        let tol = Tol::DEFAULT;
        let circle = Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::new(20.0, 0.0), radius: 4.0, start: 0.0, sweep: TAU }, src: EntityId(1) }], area: PI * 16.0 };
        let b = revolve(&Profile { outer: circle, holes: vec![] }, &Frame::WORLD, Vec2::ZERO, Vec2::new(0.0, 1.0), PI, tol).unwrap();
        let fi = (0..b.faces.len()).find(|&i| b.faces[i].surface.kind() == SurfaceKind::Torus).unwrap();
        let g = crate::classify::face_geo(&b, fi as u32).unwrap();
        let mut we: Vec<WEdge> = b.edges.iter().map(|e| WEdge { curve: e.curve.clone(), t0: e.t0, t1: e.t1, v: e.v, name: e.name }).collect();
        // The ring round the tube half way along the bend, from a point of the seam back to it.
        let (s, uv) = (b.faces[fi].surface, b.faces[fi].uv.unwrap());
        let at = |v: f64| s.point((uv.u0 + uv.u1) * 0.5, v);
        let c = (at(0.0) + at(PI)) * 0.5;
        let x = (at(uv.v0) - c) * 0.25;
        let f = Frame::new(c, x.cross(s.frame().z), x).unwrap();
        we.push(WEdge { curve: Curve::Circle { f, r: 4.0 }, t0: 0.0, t1: TAU, v: [90, 90], name: we[0].name });
        let ring = we.len() as u32 - 1;
        let seam = (0..ring).find(|&w| matches!(we[w as usize].curve, Curve::Circle { r, .. } if r > 10.0)).unwrap();
        let ends: Vec<u32> = (0..ring).filter(|&w| w != seam).collect();
        let mut subs = Vec::new();
        assert_eq!(split_cut(&b, 0, fi, &ends, &[ring], &we, &g, tol, &mut subs), Err(Refusal::Unsupported(crate::trim::WHOLE_TUBE)));
    }

    /// The wall `want` of a pipe r 14 to 17, 80 long, its seam at angle 0, with a hole r 3 through it at height 22 and angle `at` and all
    /// above the flat that leans 45 degrees through (0, 0, 50) cut off: the wall as a sub-face, and its working edges.
    fn cut_wall(at: f64, want: f64) -> (Sub, Vec<WEdge>) {
        use crate::{extrude, Arc2};
        use sketch_core::{Edge, EntityId, Loop, Profile};
        let tol = Tol::DEFAULT;
        let ring = |r: f64, turn: f64| Loop { edges: vec![Edge::Arc { arc: Arc2 { centre: Vec2::ZERO, radius: r, start: 0.0, sweep: turn }, src: EntityId(r as u32) }], area: turn * 0.5 * r * r };
        let pipe = extrude(&Profile { outer: ring(17.0, TAU), holes: vec![ring(14.0, -TAU)] }, &Frame::new(Vec3::ZERO, Vec3::Z, Vec3::X).unwrap(), Vec3::Z, 80.0, tol).unwrap();
        let d = Vec3::new(libm::cos(at), libm::sin(at), 0.0);
        let hole = extrude(&Profile { outer: ring(3.0, TAU), holes: vec![] }, &Frame::new(Vec3::Z * 22.0, d, Vec3::Z).unwrap(), d, 40.0, tol).unwrap();
        let q = [(-90.0, -90.0), (90.0, -90.0), (90.0, 90.0), (-90.0, 90.0)].map(|(x, y)| Vec2::new(x, y));
        let edges = (0..4).map(|i| Edge::Line { from: q[i], to: q[(i + 1) % 4], src: EntityId(i as u32) }).collect();
        let f = Frame::new(Vec3::Z * 50.0, Vec3::new(1.0, 0.0, 1.0) * libm::sqrt(0.5), Vec3::Y).unwrap();
        let top = extrude(&Profile { outer: Loop { edges, area: 32400.0 }, holes: vec![] }, &f, f.z, 120.0, tol).unwrap();
        let b = difference(&difference(&pipe, &hole, tol).unwrap(), &top, tol).unwrap();
        let fi = (0..b.faces.len()).find(|&i| matches!(b.faces[i].surface, Surface::Cylinder { r, .. } if r == want)).unwrap();
        let we = b.edges.iter().map(|e| WEdge { curve: e.curve.clone(), t0: e.t0, t1: e.t1, v: e.v, name: e.name }).collect();
        let loops = b.face_loops(fi as u32).into_iter().map(|l| b.loops[l as usize].coedges.iter().map(|&c| (b.coedges[c as usize].edge, b.coedges[c as usize].reversed)).collect()).collect();
        let c = &b.faces[fi];
        (Sub { k: 0, src: 0, surface: c.surface, reversed: c.reversed, uv: c.uv, loops, sample: Vec3::ZERO, normal: Vec3::Z, parts: Vec::new(), trim: true }, we)
    }

    /// Step 6b asks which part of a wall an old piece's middle lies in, and takes that piece's answer, kept or dropped, for the whole: a
    /// wrong yes or no here is a wall kept that should go. So `cut_holds` is asked all over a cut wall, outside and bore, the hole beside
    /// the seam and on it, and told against the pipe's own sums: under the leaning flat, above the end, and not in the hole's mouth.
    #[test]
    fn a_point_of_a_cut_wall_is_told_from_one_in_its_hole_or_past_its_end() {
        let tol = Tol::DEFAULT;
        for (at, r) in [(1.0, 17.0), (0.0, 17.0), (1.0, 14.0), (0.0, 14.0)] {
            let (s, we) = cut_wall(at, r);
            let mut n = [0; 4];
            for i in 0..72 {
                let u = (i as f64 + 0.37) / 72.0 * TAU;
                for j in 0..50 {
                    let z = -4.0 + j as f64 * 1.51;
                    let p = Vec3::new(r * libm::cos(u), r * libm::sin(u), z);
                    let (out, across) = (r * libm::cos(u - at), r * libm::sin(u - at));
                    // Which of: the wall, the hole's mouth, below the end, past the flat.
                    let place = if z < 0.0 { 2 } else if p.x + z > 50.0 { 3 } else if out > 0.0 && libm::hypot(across, z - 22.0) < 3.0 { 1 } else { 0 };
                    n[place] += 1;
                    assert_eq!(cut_holds(&s, p, &we, tol).unwrap(), place == 0, "r {r}, the hole at {at}: angle {u}, height {z}, place {place}");
                }
            }
            assert!(n.iter().all(|&n| n >= 8), "every place asked: {n:?}");
        }
    }
}
