//! CHARTER: Vug (CODEX §2, 3D) — shared-core: GLUED BODIES FILLED ONE BY ONE (NARROW-GAP, LEDGER SR1678), the general road's round where an empty gap
//! lies between two of them.
//!
//! The surface mesh is one, made for all the bodies together, so a shared face has one set of triangles before anything is filled. Each body then takes
//! the triangles that bound it and goes through the road's own steps 3 to 8 ([`super::fill`]) in a tetrahedralization of its own: what stands across a
//! gap is not in it, and asks for nothing. The parts are joined by the surface mesh's node numbers, a mid node by its two ends'.
//!
//! What one tetrahedralization gave for free is seen to here:
//! * THE DIAGONAL. Four nodes on one circle have two diagonals, and two tetrahedralizations may take one each. Where a body took the other than the
//!   surface mesh's, on a shared face, it is turned ([`turn_diagonals`]): the elements round it give way to a point over its middle, joined to all that
//!   was round them and to the two right triangles. At most [`MAX_TURNS`] in a body; what cannot be turned restarts the round.
//! * A MID NODE that `relax` moved off a shared face for one body moves for both, if the other's elements bear it; else the round restarts.
//! * THE CHECK, on every mesh made: both bodies' triangles on each shared face are the same six nodes each, or `SharedFaceDiffers`.

use super::*;

/// The most diagonals turned in one body in one round.
const MAX_TURNS: usize = 256;

fn sorted<const N: usize>(mut k: [u32; N]) -> [u32; N] {
    k.sort_unstable();
    k
}

/// The part of the surface mesh `s` that bounds body `k`, and each of its nodes' number in `s` (ascending, so what is asked by order of number has
/// the same answer in both bodies).
fn part_of(g: &Glue, s: &SurfMesh, k: usize) -> (SurfMesh, Vec<u32>) {
    let mine: Vec<(u32, [u32; 3])> = s.tris.iter().copied().filter(|t| g.bounds(t.0, k)).collect();
    let ids: Vec<u32> = mine.iter().flat_map(|t| t.1).collect::<BTreeSet<u32>>().into_iter().collect();
    let at: BTreeMap<u32, u32> = ids.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
    let segs = s.segs.iter().filter_map(|(&(a, b), &e)| Some(((*at.get(&a)?, *at.get(&b)?), e))).collect();
    let part = SurfMesh {
        pos: ids.iter().map(|&v| s.pos[v as usize]).collect(),
        tris: mine.iter().map(|&(f, t)| (f, t.map(|v| at[&v]))).collect(),
        segs,
        min_angle: s.min_angle,
        reconcile: s.reconcile,
        withheld: s.withheld,
        ties: s.ties,
        relaxed: BTreeMap::new(),
    };
    (part, ids)
}

/// One round with each body filled by itself (module doc).
#[allow(clippy::too_many_arguments)]
pub(super) fn fill_each(body: &Brep, g: &Glue, params: &MeshParams, f: &Field3, s: &SurfMesh, body_volume: f64, round: u32, how: (GeneralOptions, &BTreeSet<[i64; 3]>, f64), tol: Tol, watch: &mut dyn FnMut(MeshProgress) -> bool) -> Result<Round, Refusal> {
    let mut parts: Vec<(GeneralMesh, Vec<u32>)> = Vec::new();
    let mut again: Vec<(Vec3, f64)> = Vec::new();
    let mut said = "";
    for k in 0..g.parts.len() {
        let own = g.alone(k);
        let (part, ids) = part_of(g, s, k);
        let balls: Vec<Ball> = part.tris.iter().map(|&(_, t)| tri_ball(part.pos[t[0] as usize], part.pos[t[1] as usize], part.pos[t[2] as usize])).collect();
        let (lo, hi) = g.boxes[k];
        let grid = BallGrid::new(balls, lo, hi);
        match fill(body, Some(&own), params, f, part, &grid, lo, hi, body_volume, round, how, tol, watch)? {
            Round::Done(m, _, on) => parts.push((m, on.iter().map(|&n| if n == NONE { NONE } else { ids[n as usize] }).collect())),
            Round::Again(src, why) => {
                again.extend(src);
                said = why;
            }
            Round::Walls(..) => return Err(Refusal::Undecidable),
        }
    }
    if !again.is_empty() {
        return Ok(Round::Again(again, said));
    }
    join(body, g, params, parts, s)
}

/// The bodies' meshes as one: corners first, then mid nodes, each shared one once.
fn join(body: &Brep, g: &Glue, params: &MeshParams, parts: Vec<(GeneralMesh, Vec<u32>)>, s: &SurfMesh) -> Result<Round, Refusal> {
    let made: u64 = parts.iter().map(|p| p.0.mesh.tets.len() as u64).sum();
    if made > params.max_elements {
        return Err(Refusal::TooLarge { elements: made, budget: params.max_elements });
    }
    // Each body's nodes in the whole's numbers.
    let (mut nodes, mut on): (Vec<Vec3>, Vec<u32>) = (Vec::new(), Vec::new());
    let mut at: BTreeMap<u32, u32> = BTreeMap::new();
    let mut maps: Vec<Vec<u32>> = Vec::new();
    for (m, of) in &parts {
        let mut map = Vec::with_capacity(m.mesh.nodes.len());
        for (&x, &v) in m.mesh.nodes.iter().zip(of) {
            let mut new = || {
                nodes.push(x);
                on.push(v);
                nodes.len() as u32 - 1
            };
            map.push(if v == NONE { new() } else { *at.entry(v).or_insert_with(new) });
        }
        maps.push(map);
    }
    let corners = nodes.len() as u32;
    let mut mids: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    // The mid nodes moved off their face, and those where the two bodies did not say the same.
    let mut moved: BTreeMap<u32, crate::OffSurface> = BTreeMap::new();
    let mut differ: BTreeSet<u32> = BTreeSet::new();
    for ((m, _), map) in parts.iter().zip(&mut maps) {
        let off: BTreeMap<u32, crate::OffSurface> = m.mesh.moved.iter().map(|o| (o.node, *o)).collect();
        map.resize(m.mesh.nodes.len(), NONE);
        for t in &m.mesh.tets {
            for (slot, &(i, j)) in TET_EDGES.iter().enumerate() {
                let n = t[4 + slot];
                if map[n as usize] != NONE {
                    continue;
                }
                let x = m.mesh.nodes[n as usize];
                let (a, b) = (map[t[i] as usize], map[t[j] as usize]);
                let id = *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    nodes.push(x);
                    nodes.len() as u32 - 1
                });
                map[n as usize] = id;
                // Of two places the one further off its face stands.
                if nodes[id as usize] != x {
                    differ.insert(id);
                }
                if let Some(o) = off.get(&n).filter(|o| moved.get(&id).is_none_or(|p| p.off < o.off)) {
                    moved.insert(id, crate::OffSurface { node: id, ..*o });
                    nodes[id as usize] = x;
                }
            }
        }
    }
    let (mut tets, mut region, mut boundary) = (Vec::new(), Vec::new(), Vec::new());
    // Per shared face, each body's triangles on it by their six nodes.
    let mut two: BTreeMap<u32, Vec<BTreeSet<[u32; 6]>>> = BTreeMap::new();
    let slot: BTreeMap<crate::Id, u32> = body.faces.iter().enumerate().map(|(i, f)| (f.id, i as u32)).collect();
    for (k, ((m, _), map)) in parts.iter().zip(&maps).enumerate() {
        let first = tets.len() as u32;
        tets.extend(m.mesh.tets.iter().map(|t| t.map(|n| map[n as usize])));
        region.resize(tets.len(), k as u32 + 1);
        for t in &m.mesh.boundary {
            let face = slot[&t.face];
            let six = t.nodes.map(|n| map[n as usize]);
            if g.shared(face) {
                let sides = two.entry(face).or_insert_with(|| vec![BTreeSet::new(); 2]);
                sides[(g.sides[face as usize].0.0 != k) as usize].insert(sorted(six));
            }
            if g.sides[face as usize].0.0 == k {
                boundary.push(BoundaryTri { nodes: six, element: first + t.element, ..*t });
            }
        }
    }
    for (&face, sides) in &two {
        if let Some(t) = sides[0].symmetric_difference(&sides[1]).next() {
            return Err(Refusal::SharedFaceDiffers { face: body.faces[face as usize].id, at: nodes[t[0] as usize] });
        }
    }
    // An element whose mid node moved for the body across: it must bear it.
    let mut again = Vec::new();
    let x = |t: &[u32; 10]| -> [Vec3; 10] { core::array::from_fn(|k| nodes[t[k] as usize]) };
    for t in tets.iter().filter(|t| !differ.is_empty() && t[4..].iter().any(|n| differ.contains(n))) {
        let x = x(t);
        if t10_scaled_jacobian(&x) < crate::MIN_SCALED_JACOBIAN {
            again.push(((x[0] + x[1] + x[2] + x[3]) / 4.0, 0.5 * longest(x[0], x[1], x[2]).max(longest(x[0], x[1], x[3]))));
        }
    }
    if !again.is_empty() {
        return Ok(Round::Again(again, "inverted"));
    }
    let (mut volume, mut volume_linear) = (0.0, 0.0);
    for (e, t) in tets.iter().enumerate() {
        let x = x(t);
        volume += t10_check(e as u32, &x)?;
        volume_linear += (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0])) / 6.0;
    }
    let all = |of: &dyn Fn(&GeneralStats) -> u32| parts.iter().map(|p| of(&p.0.stats)).sum::<u32>();
    let most = |of: &dyn Fn(&GeneralStats) -> f64| parts.iter().map(|p| of(&p.0.stats)).fold(f64::NEG_INFINITY, f64::max);
    let stats = GeneralStats {
        nodes: nodes.len() as u32,
        corners,
        elements: tets.len() as u32,
        boundary: boundary.len() as u32,
        min_dihedral_deg: -most(&|s| -s.min_dihedral_deg),
        max_dihedral_deg: most(&|s| s.max_dihedral_deg),
        volume,
        volume_linear,
        surface_nodes: s.pos.len() as u32,
        interior_points: all(&|s| s.interior_points),
        quality_inserted: all(&|s| s.quality_inserted),
        relocated: all(&|s| s.relocated),
        untangled: all(&|s| s.untangled),
        mended: all(&|s| s.mended),
        put: all(&|s| s.put),
        put_elements: parts.iter().map(|p| p.0.stats.put_elements).sum(),
        peeled: all(&|s| s.peeled),
        peeled_inverted: all(&|s| s.peeled_inverted),
        relaxed: moved.len() as u32,
        relax_max: most(&|s| s.relax_max),
        relax_share: most(&|s| s.relax_share),
        bad_before: all(&|s| s.bad_before),
        bad_after: all(&|s| s.bad_after),
        ..parts[0].0.stats
    };
    let mesh = VolMesh { nodes, corners, tets, boundary, body: body.clone(), moved: moved.into_values().collect() };
    Ok(Round::Done(GeneralMesh { mesh, stats, log: Vec::new() }, region, on))
}

/// THE DIAGONAL (module doc): this body's triangles on its shared faces made the surface mesh's own. The places it could not be done at, with half
/// their size, for a restart; empty when it is done.
pub(super) fn turn_diagonals(g: &Glue, s: &SurfMesh, d: &mut Del, inside: &mut Vec<bool>, surf: &mut BTreeMap<[u32; 3], u32>) -> Result<Vec<(Vec3, f64)>, Refusal> {
    let want: BTreeMap<[u32; 3], u32> = s.tris.iter().filter(|t| g.shared(t.0)).map(|t| (sorted(t.1.map(|v| v + 4)), t.0)).collect();
    for _ in 0..MAX_TURNS {
        let missing = want.keys().any(|k| !surf.contains_key(k));
        if !missing {
            return Ok(Vec::new());
        }
        let extra: Vec<([u32; 3], u32)> = surf.iter().filter(|(k, f)| g.shared(**f) && !want.contains_key(*k)).map(|(k, f)| (*k, *f)).collect();
        let mut turned = false;
        'pairs: for (i, &(p, face)) in extra.iter().enumerate() {
            for &(q, other) in &extra[i + 1..] {
                let e: Vec<u32> = p.iter().copied().filter(|v| q.contains(v)).collect();
                if face != other || e.len() != 2 {
                    continue;
                }
                let apex = |t: [u32; 3]| t.into_iter().find(|v| !e.contains(v)).unwrap_or(t[0]);
                let (a, c) = (apex(p), apex(q));
                let new = [sorted([a, c, e[0]]), sorted([a, c, e[1]])];
                if new.iter().any(|k| want.contains_key(k)) && over(d, inside, [e[0], e[1]], [a, c])? {
                    surf.remove(&p);
                    surf.remove(&q);
                    new.iter().for_each(|&k| {
                        surf.insert(k, face);
                    });
                    turned = true;
                    break 'pairs;
                }
            }
        }
        if !turned {
            break;
        }
    }
    Ok(want
        .keys()
        .filter(|k| !surf.contains_key(*k))
        .map(|k| {
            let p = k.map(|v| d.pts[v as usize]);
            ((p[0] + p[1] + p[2]) / 3.0, 0.5 * longest(p[0], p[1], p[2]))
        })
        .collect())
}

/// The elements round the surface edge `e` give way to a point over its middle, and the surface there to the two triangles across `ac`. False, and
/// nothing changed, where no such point sees all of it.
fn over(d: &mut Del, inside: &mut Vec<bool>, e: [u32; 2], ac: [u32; 2]) -> Result<bool, Refusal> {
    let ring: Vec<u32> = d.tets().filter(|&t| inside[t as usize] && e.iter().all(|v| d.tv[t as usize].contains(v))).collect();
    let x = |d: &Del, v: u32| d.pts[v as usize];
    let mid = (x(d, e[0]) + x(d, e[1])) * 0.5;
    let rim: BTreeSet<u32> = ring.iter().flat_map(|&t| d.tv[t as usize]).filter(|v| !e.contains(v)).collect();
    if rim.len() < 3 {
        return Ok(false);
    }
    let far = rim.iter().filter(|v| !ac.contains(v)).fold(Vec3::ZERO, |s, &v| s + x(d, v)) / (rim.len() - 2) as f64;
    // The new elements: each of the ring's, one end of the edge and then the other giving way to the point; and the two on the surface.
    let z = d.pts.len() as u32;
    let mut new: Vec<[u32; 4]> = ring.iter().flat_map(|&t| e.map(|v| d.tv[t as usize].map(|w| if w == v { z } else { w }))).collect();
    d.pts.push(mid + (far - mid) * 0.5);
    for v in e {
        let t = [ac[0], ac[1], v, z];
        new.push(if crate::del3::vol(x(d, t[0]), x(d, t[1]), x(d, t[2]), x(d, z))? < 0 { [ac[1], ac[0], v, z] } else { t });
    }
    let least = |d: &Del| new.iter().map(|t| quality(t.map(|v| d.pts[v as usize])).1).fold(180.0, f64::min);
    let good = |d: &Del| -> Result<bool, Refusal> {
        for t in &new {
            let p = t.map(|v| d.pts[v as usize]);
            if crate::del3::vol(p[0], p[1], p[2], p[3])? <= 0 {
                return Ok(false);
            }
        }
        Ok(true)
    };
    let mut best: Option<(f64, Vec3)> = None;
    for a in [0.7, 0.5, 0.35, 0.25, 0.15, 0.08, 0.04, 0.02] {
        let p = mid + (far - mid) * a;
        d.pts[z as usize] = p;
        if good(d)? && best.is_none_or(|b| least(d) > b.0) {
            best = Some((least(d), p));
        }
    }
    let Some((_, p)) = best else {
        d.pts.pop();
        return Ok(false);
    };
    d.pts[z as usize] = p;
    d.replace(&ring, &new);
    inside.resize(d.tv.len(), false);
    ring.iter().for_each(|&t| inside[t as usize] = false);
    d.fresh.iter().for_each(|&t| inside[t as usize] = true);
    Ok(true)
}
