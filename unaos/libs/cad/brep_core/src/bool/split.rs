//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean step 5, the split of one face by its sections and imprints
//! (moved unchanged out of src/bool.rs by VUGCUT, LEDGER SR1559: the file was past the 1,500-line cap).

use super::*;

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
        };
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: face.uv, loops, sample, normal, parts: Vec::new() });
        return Ok(subs);
    }
    let bound = bound_of(fedges, pieces);
    let mut extra: Vec<u32> = secs.iter().chain(imps.iter()).copied().collect();
    extra.sort_unstable();
    extra.dedup();
    extra.retain(|w| !bound.contains(w));
    match (face.surface, face.uv) {
        (Surface::Plane { .. }, _) => split_planar(src, k, fi, &bound, &extra, we, g, tol, &mut subs)?,
        (Surface::Cylinder { .. }, Some(_)) => split_cylinder(src, k, fi, &bound, &extra, we, tol, &mut subs)?,
        _ => return Err(Refusal::Unsupported("split of a cone, sphere or torus face")),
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
    // Outgoing darts per vertex, sorted counter-clockwise by the tangent angle at their start.
    let mut outd: Vec<(u32, f64, usize)> = (0..nd).map(|d| (from[d], start_angle(&segs[d]), d)).collect();
    outd.sort_by(|x, y| x.0.cmp(&y.0).then(x.1.partial_cmp(&y.1).unwrap_or(Ordering::Equal)));
    let (mut pos, mut gs, mut gl) = (vec![0usize; nd], vec![0usize; nd], vec![0usize; nd]);
    let mut i = 0;
    while i < nd {
        let mut j = i;
        while j < nd && outd[j].0 == outd[i].0 {
            j += 1;
        }
        for x in i..j {
            if x + 1 < j && outd[x + 1].1 - outd[x].1 <= tol.ang {
                return Err(contact("tangent curves meet", k, face.id, face.id));
            }
            pos[outd[x].2] = x;
            gs[outd[x].2] = i;
            gl[outd[x].2] = j - i;
        }
        if j - i > 1 && outd[i].1 + TAU - outd[j - 1].1 <= tol.ang {
            return Err(contact("tangent curves meet", k, face.id, face.id));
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
        subs.push(Sub { k, src: fi as u32, surface: face.surface, reversed: face.reversed, uv: None, loops, sample, normal: fr.z, parts: Vec::new() });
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
    tol: Tol,
    subs: &mut Vec<Sub>,
) -> Result<(), Refusal> {
    let face = &src.faces[fi];
    let (Surface::Cylinder { f, r }, Some(uv)) = (face.surface, face.uv) else {
        return Err(Refusal::BadRef { what: "cylinder split of another face" });
    };
    let s = face.surface;
    let tu = tol.lin / r;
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
            });
        }
    }
    Ok(())
}

/// THE loop of a cylinder face's uv cell `cell` (VUGMERGEEDGE, LEDGER SR1348: moved out of `split_cylinder` unchanged,
/// so the merge of two co-cylinder faces in step 6c builds its loop the same way): counter-clockwise about S_u x S_v,
/// +u, +v, -u, -v, each side the chain of pieces of `cand` along it; reversed with the face. `uv` is the face's own
/// box (its u0 anchors the angle of a piece).
pub(super) fn cell_loop(s: Surface, uv: UvBox, cell: UvBox, reversed: bool, cand: &[u32], we: &[WEdge], tol: Tol) -> Result<Vec<(u32, bool)>, Refusal> {
    let Surface::Cylinder { f, r } = s else { return Err(Refusal::BadRef { what: "cylinder cell of another surface" }) };
    let tu = tol.lin / r;
    let side = |ua: f64, va: f64, ub: f64, vb: f64| -> Result<Vec<(u32, bool)>, Refusal> {
        let along_u = libm::fabs(vb - va) <= tol.lin;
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
        let want = if along_u { libm::fabs(ub - ua) * r } else { libm::fabs(vb - va) };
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
