//! Fillet and chamfer: step 6, the edit of a clone through the arena's own mint, rebuilt compacted and validated (FILLET-FILE-CAP SR1524: moved whole from fillet.rs).

use super::*;

/// Step 6: edit a clone through the arena's own mint, then rebuild it compacted and validate.
pub(super) fn build(b: &Brep, plans: &[Plan], rings: &[Ring], kind: Kind, rho: f64, tol: Tol) -> Result<Brep, Refusal> {
    let op = match kind {
        Kind::Fillet { .. } => OpKind::Fillet,
        Kind::Chamfer { .. } => OpKind::Chamfer,
    };
    let (nv0, ne0) = (b.vertices.len(), b.edges.len());
    let mut w = b.clone();
    let mut lists: Vec<Vec<Vec<(u32, bool)>>> = (0..b.faces.len() as u32)
        .map(|fi| {
            b.face_loops(fi)
                .map(|lp| {
                    b.loops[lp as usize]
                        .coedges
                        .iter()
                        .map(|&ce| {
                            let c = b.coedges[ce as usize];
                            (c.edge, c.reversed)
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let mut dead_v = vec![false; nv0];
    let mut dead_e = vec![false; ne0];
    // (neighbour edge, the vertex it leaves, the new vertex) for the shortening pass.
    let mut moves: Vec<(u32, u32, u32)> = Vec::new();
    let mut blends: Vec<(u32, u32)> = Vec::new();
    // VUGBREPCORNER (SR512): (corner vertex, face, trim vertex) minted once; per corner (vertex, the patch's co-edges,
    // the edge directions from the vertex in list order, a face of the corner for the shell, whether it is a pocket's).
    let mut cmap: Vec<(u32, u32, u32)> = Vec::new();
    let mut patches: Vec<(u32, Vec<(u32, bool)>, Vec<Vec3>, u32, bool)> = Vec::new();
    for p in plans {
        let src = u32::try_from(p.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        let nm = |role: Role, k: u32| Name { op, role, a: src, b: k };
        let (p1, p2, q1, q2) = (p.point(b, 0, 0, rho), p.point(b, 0, 1, rho), p.point(b, 1, 0, rho), p.point(b, 1, 1, rho));
        // A corner end's trim vertex is the corner's, shared with the other plan trimming that face.
        let tv = |w: &mut Brep, cmap: &mut Vec<(u32, u32, u32)>, j: usize, i: usize, k: u32, q: Vec3| {
            let end = &p.ends[j];
            if end.corner {
                corner_vertex(w, cmap, op, b.vertices[end.v as usize].id, end.v, p.f[i], q)
            } else {
                Ok(w.add_vertex(nm(Role::Trim, k), q))
            }
        };
        let vp1 = tv(&mut w, &mut cmap, 0, 0, 0, p1)?;
        let vp2 = tv(&mut w, &mut cmap, 0, 1, 1, p2)?;
        let vq1 = tv(&mut w, &mut cmap, 1, 0, 2, q1)?;
        let vq2 = tv(&mut w, &mut cmap, 1, 1, 3, q2)?;
        let l1 = line(&mut w, nm(Role::Trim, 1), p1, q1, vp1, vq1)?;
        let l2 = line(&mut w, nm(Role::Trim, 2), p2, q2, vp2, vq2)?;
        let v0 = b.vertices[p.ends[0].v as usize].p;
        let (a0, a1, surface, reversed, uv) = match kind {
            Kind::Fillet { r } => {
                // VUGBREPCORNER (SR512): the axis is trimmed back by r at a corner end, and a corner plan's arcs
                // span exactly pi/2 (the corner is perpendicular within Tol.ang).
                let (s0, s1) = (if p.ends[0].corner { r } else { 0.0 }, if p.ends[1].corner { r } else { 0.0 });
                let cb = v0 + (p.w[0] + p.w[1]).normalize()? * (r / libm::sin(p.phi * 0.5));
                let c0 = cb + p.t * s0;
                let x = p1 - c0;
                let z = if (p2 - c0).dot(p.t.cross(x)) < 0.0 { -p.t } else { p.t };
                let f0 = Frame::new(c0, z, x)?;
                let (lx, ly, _) = f0.local(p2);
                let alpha = if s0 > 0.0 || s1 > 0.0 { FRAC_PI_2 } else { libm::atan2(ly, lx) };
                let c1 = cb + p.t * (p.len - s1);
                let a0 = w.add_edge(nm(Role::Blend, 1), Curve::Circle { f: f0, r }, 0.0, alpha, vp1, vp2);
                let a1 = w.add_edge(nm(Role::Blend, 2), Curve::Circle { f: f0.moved(c1), r }, 0.0, alpha, vq1, vq2);
                let vz = (c1 - c0).dot(f0.z);
                let uv = UvBox { u0: 0.0, u1: alpha, v0: vz.min(0.0), v1: vz.max(0.0) };
                (a0, a1, Surface::Cylinder { f: f0, r }, !p.convex, Some(uv))
            }
            Kind::Chamfer { .. } => {
                let a0 = line(&mut w, nm(Role::Blend, 1), p1, p2, vp1, vp2)?;
                let a1 = line(&mut w, nm(Role::Blend, 2), q1, q2, vq1, vq2)?;
                let mut n = p.t.cross(p2 - p1).normalize()?;
                if (n.dot(v0 - p1) > 0.0) != p.convex {
                    n = -n;
                }
                (a0, a1, Surface::Plane { f: Frame::new(p1, n, p.t)? }, false, None)
            }
        };
        // F1 / F2: the edge's co-edge becomes its trim line, in the same sense (F1's runs along t, F2's against).
        let sense = [false, true];
        for (i, li) in [l1, l2].into_iter().enumerate() {
            let lp = lists[p.f[i] as usize].iter_mut().flatten().find(|c| c.0 == p.e);
            let c = lp.ok_or(Refusal::BadRef { what: "fillet face loop" })?;
            *c = (li, sense[i]);
        }
        // E: the end edge between the co-edge that ends at the vertex and the one that starts there.
        let mut end_sense = [false; 2];
        for (j, aj) in [a0, a1].into_iter().enumerate() {
            let end = &p.ends[j];
            if end.corner {
                // VUGBREPCORNER (SR512): the corner patch takes the end face's role, in the sense the blend forces.
                end_sense[j] = j == 0;
                let d = if j == 0 { p.t } else { -p.t };
                match patches.iter_mut().find(|x| x.0 == end.v) {
                    Some(x) => {
                        x.1.push((aj, end_sense[j]));
                        x.2.push(d);
                    }
                    None => patches.push((end.v, vec![(aj, end_sense[j])], vec![d], p.f[0], !p.convex)),
                }
                continue;
            }
            let mut placed = false;
            for l in lists[end.face as usize].iter_mut() {
                let n = l.len();
                let at = (0..n).find(|&i| ends_of(&w, l[i]).1 == end.v && ends_of(&w, l[(i + 1) % n]).0 == end.v);
                if let Some(i) = at {
                    let rev = l[i].0 != end.adj[0];
                    l.insert(i + 1, (aj, rev));
                    end_sense[j] = rev;
                    placed = true;
                    break;
                }
            }
            if !placed {
                return Err(Refusal::BadRef { what: "fillet end face loop" });
            }
        }
        let lp = chain(&w, vec![(l1, !sense[0]), (a1, !end_sense[1]), (l2, !sense[1]), (a0, !end_sense[0])])?;
        let bf = w.add_face(nm(Role::Blend, 0), surface, reversed, uv, &[]);
        lists.push(vec![lp]);
        blends.push((bf, p.f[0]));
        for (j, (va, vb)) in [(vp1, vp2), (vq1, vq2)].into_iter().enumerate() {
            let end = &p.ends[j];
            if end.corner {
                continue;
            }
            moves.push((end.adj[0], end.v, va));
            moves.push((end.adj[1], end.v, vb));
        }
        dead_v[p.ends[0].v as usize] = true;
        dead_v[p.ends[1].v as usize] = true;
        dead_e[p.e as usize] = true;
    }
    // VUGNAMES (SR1331): the new faces' sources, named on the INPUT, in the order `blends` is pushed (one per plan,
    // then one per corner patch, then one per ring).
    let mut blend_src: Vec<Option<Source>> =
        plans.iter().map(|p| b.edge_key(p.e).ok().map(|edge| Source::Blend { op, edge: Box::new(edge) })).collect();
    blend_src.extend(patches.iter().map(|x| b.vertex_key(x.0).ok().map(|vertex| Source::Corner { op, vertex: Box::new(vertex) })));
    blend_src.extend(rings.iter().map(|g| b.edge_key(g.e).ok().map(|edge| Source::Blend { op, edge: Box::new(edge) })));
    corner_patches(b, &mut w, &mut lists, &mut blends, patches, kind, rho, op)?;
    // VUGBREP3TORUS (SR519): the rings, through the same clone, lists, moves and blends.
    ring_build(&mut w, &mut lists, &mut moves, &mut blends, &mut dead_v, &mut dead_e, rings, kind, rho, op)?;
    if blends.len() != blend_src.len() {
        return Err(Refusal::BadRef { what: "fillet blend sources" });
    }
    for (&(bf, _), src) in blends.iter().zip(blend_src) {
        if let Some(src) = src {
            w.faces[bf as usize].src = src;
        }
    }

    finish(w, &lists, &moves, &blends, &dead_v, &dead_e, nv0, ne0, tol)
}

/// The end of every road (FILLET-CHAIN SR1524: moved out of `build` whole, so the chain road shares it): the neighbours
/// shortened (each line `moves` names leaves the dropped vertex for its trim vertex), the arena rebuilt compacted (the
/// dropped vertices and edges leave, co-edges and loops are rewritten from `lists`), each blend put in the shell of its
/// face, and `validate`.
#[allow(clippy::too_many_arguments)]
pub(super) fn finish(
    mut w: Brep,
    lists: &[Vec<Vec<(u32, bool)>>],
    moves: &[(u32, u32, u32)],
    blends: &[(u32, u32)],
    dead_v: &[bool],
    dead_e: &[bool],
    nv0: usize,
    ne0: usize,
    tol: Tol,
) -> Result<Brep, Refusal> {
    // Shorten the neighbours: the end at the dropped vertex moves to its trim vertex.
    for &(a, old, new) in moves {
        let np = w.vertices[new as usize].p;
        let ed = &mut w.edges[a as usize];
        let Curve::Line { o, dir } = ed.curve else { return Err(Refusal::BadRef { what: "fillet neighbour" }) };
        let tp = (np - o).dot(dir);
        if ed.v[0] == old {
            ed.v[0] = new;
            ed.t0 = tp;
        } else {
            ed.v[1] = new;
            ed.t1 = tp;
        }
    }

    // Rebuild compacted: the dropped vertices and edges leave, co-edges and loops are rewritten from the lists.
    let mut out = w.clone();
    let mut vmap = vec![u32::MAX; w.vertices.len()];
    out.vertices.clear();
    for (i, v) in w.vertices.iter().enumerate() {
        if i < nv0 && dead_v[i] {
            continue;
        }
        vmap[i] = out.vertices.len() as u32;
        out.vertices.push(v.clone());
    }
    let mut emap = vec![u32::MAX; w.edges.len()];
    out.edges.clear();
    for (i, e) in w.edges.iter().enumerate() {
        if i < ne0 && dead_e[i] {
            continue;
        }
        let mut e = e.clone();
        for k in 0..2 {
            let m = vmap[e.v[k] as usize];
            if m == u32::MAX {
                return Err(Refusal::BadRef { what: "fillet dropped vertex" });
            }
            e.v[k] = m;
        }
        emap[i] = out.edges.len() as u32;
        out.edges.push(e);
    }
    out.coedges.clear();
    out.loops.clear();
    for (fi, lps) in lists.iter().enumerate() {
        let mut ls = Vec::new();
        for l in lps {
            let li = out.loops.len() as u32;
            let mut ces = Vec::new();
            for &(e, rev) in l {
                let m = emap[e as usize];
                if m == u32::MAX {
                    return Err(Refusal::BadRef { what: "fillet dropped edge" });
                }
                out.coedges.push(CoEdge { edge: m, reversed: rev, loop_: li });
                ces.push((out.coedges.len() - 1) as u32);
            }
            out.loops.push(Loop { coedges: ces, face: fi as u32 });
            ls.push(li);
        }
        let face = &mut out.faces[fi];
        face.outer = ls.first().copied().unwrap_or(u32::MAX);
        face.inner = ls.iter().skip(1).copied().collect();
    }
    for &(bf, f1) in blends {
        let sh = out.shells.iter().position(|s| s.faces.contains(&f1)).ok_or(Refusal::BadRef { what: "fillet shell" })?;
        out.shells[sh].faces.push(bf);
    }
    validate(&out, tol)?;
    Ok(out)
}
