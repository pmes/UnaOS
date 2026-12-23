//! The curved half of the general road, moved whole from general.rs (VOLMESH-THIN-FILLET SR1555, a pure move under the
//! file cap): a T10 at the current positions, its scaled Jacobian, untangling, the mid node on the surface.

use super::*;

/// The T10 of the inside tetrahedron `t` at the current positions (corners first, mids by `mid_node`).
pub(super) fn t10_of(body: &Brep, s: &SurfMesh, d: &Del, sedge: &BTreeMap<(u32, u32), u32>, t: u32) -> [Vec3; 10] {
    let v = d.tv[t as usize];
    let mut x = [Vec3::ZERO; 10];
    for i in 0..4 {
        x[i] = d.pts[v[i] as usize];
    }
    for (slot, &(i, j)) in TET_EDGES.iter().enumerate() {
        x[4 + slot] = mid_node(body, s, d, sedge, (v[i].min(v[j]), v[i].max(v[j])));
    }
    x
}

/// The 26 directions a climb tries: a cube's faces, edges and corners.
fn directions() -> Vec<Vec3> {
    let mut dirs: Vec<Vec3> = Vec::new();
    for i in -1i32..=1 {
        for j in -1i32..=1 {
            for k in -1i32..=1 {
                if (i, j, k) != (0, 0, 0) {
                    let v = Vec3::new(i as f64, j as f64, k as f64);
                    dirs.push(v / v.mag());
                }
            }
        }
    }
    dirs
}

/// THE vertex search (relocate, untangle, mend): from `x0`, the best of 26 directions x 4 step lengths (a quarter to 1/256 of
/// the vertex's mean incident edge), each step from the best place so far, a place taken only when it raises `value` and
/// `holds`. Returns (that value, that place); `d` is left there.
pub(super) fn climb(d: &mut Del, ts: &[u32], v: u32, x0: Vec3, value: &dyn Fn(&Del) -> f64, holds: &dyn Fn(&Del) -> Result<bool, Refusal>) -> Result<(f64, Vec3), Refusal> {
    d.pts[v as usize] = x0;
    let (mut len, mut cnt) = (0.0, 0.0);
    for &u in ts {
        for &w in &d.tv[u as usize] {
            if w != v {
                len += (d.pts[w as usize] - x0).mag();
                cnt += 1.0;
            }
        }
    }
    Ok((climb_by(d, &[v], len / cnt, value, holds)?, d.pts[v as usize]))
}

/// [`climb`]'s search for vertices that move by one and the same step, from where they stand, `len` the length the steps are parts of (one
/// vertex, or two joined by an edge: `ease`).
fn climb_by(d: &mut Del, vs: &[u32], len: f64, value: &dyn Fn(&Del) -> f64, holds: &dyn Fn(&Del) -> Result<bool, Refusal>) -> Result<f64, Refusal> {
    let dirs = directions();
    let mut at: Vec<Vec3> = vs.iter().map(|&v| d.pts[v as usize]).collect();
    let mut best = value(d);
    for step in [0.25, 0.0625, 0.015625, 0.00390625] {
        for &dir in &dirs {
            for (&v, &x) in vs.iter().zip(&at) {
                d.pts[v as usize] = x + dir * (step * len);
            }
            let q = value(d);
            if q > best && holds(d)? {
                best = q;
                at.clear();
                at.extend(vs.iter().map(|&v| d.pts[v as usize]));
            }
        }
        for (&v, &x) in vs.iter().zip(&at) {
            d.pts[v as usize] = x;
        }
    }
    Ok(best)
}

/// Whether every tetrahedron of `ts` is positive (del3's exact predicate).
pub(super) fn positive(d: &Del, ts: &[u32]) -> Result<bool, Refusal> {
    for &t in ts {
        let p = d.tv[t as usize].map(|v| d.pts[v as usize]);
        if crate::del3::vol(p[0], p[1], p[2], p[3])? != 1 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Each free vertex (id `first_free` on) of the tetrahedra `ins` -> those holding it.
pub(super) fn stars(d: &Del, ins: &[u32], first_free: u32) -> BTreeMap<u32, Vec<u32>> {
    let mut star: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &t in ins {
        for &v in &d.tv[t as usize] {
            if v >= first_free {
                star.entry(v).or_default().push(t);
            }
        }
    }
    star
}

/// UNTANGLING (the curved half of the sliver step): an inside element whose T10, with its mid nodes ON the curved
/// surface, is inverted at a corner or a quadrature point (a thin element whose edge or face lies on a concave wall,
/// pushed through by the sagitta) has each of its INTERIOR vertices (whose edges are straight) moved by `relocate`'s
/// search (26 directions x 4 steps) to raise the least scaled Jacobian (`t10_scaled_jacobian`) over the vertex's star, keeping
/// every star element positive by exact orient3d and its smallest dihedral at or over MIN_GENERAL_DIHEDRAL_DEG; 8
/// sweeps at most. An element it cannot untangle (no interior vertex, or no move helps) is left to the round's
/// restart. VOLMESH-PLATE-Q2 (LEDGER SR1567): then each vertex it moved whose star is valid but holds an element under
/// `BAND_DIHEDRAL_DEG` (9) is searched once more from where it first stood, every star element kept at or over the band; a
/// place found replaces the one under the band, else that one stays; so does it where the place leaves an element's least
/// scaled Jacobian under `MIN_SCALED_JACOBIAN` that was not already as low. No element that restarts a round is in such a
/// star, so no round changes. Returns the moves made.
pub(super) fn untangle(body: &Brep, s: &SurfMesh, d: &mut Del, ins: &[u32], sedge: &BTreeMap<(u32, u32), u32>, first_free: u32) -> Result<u32, Refusal> {
    let star = stars(d, ins, first_free);
    let score = |d: &Del, ts: &[u32]| -> f64 { ts.iter().map(|&t| t10_scaled_jacobian(&t10_of(body, s, d, sedge, t))).fold(f64::INFINITY, f64::min) };
    let admissible = |d: &Del, ts: &[u32], least: f64| -> Result<bool, Refusal> {
        for &t in ts {
            let p = d.tv[t as usize].map(|v| d.pts[v as usize]);
            if crate::del3::vol(p[0], p[1], p[2], p[3])? != 1 || quality(p).1 < least {
                return Ok(false);
            }
        }
        Ok(true)
    };
    // The best place for `v` (score, position) from `x0`, every star element at or over `least` degrees.
    let search = |d: &mut Del, ts: &[u32], v: u32, x0: Vec3, least: f64| climb(d, ts, v, x0, &|d| score(d, ts), &|d| admissible(d, ts, least));
    let mut first: BTreeMap<u32, Vec3> = BTreeMap::new();
    let mut moves = 0u32;
    for _sweep in 0..8 {
        let bad: Vec<u32> = ins.iter().copied().filter(|&t| t10_scaled_jacobian(&t10_of(body, s, d, sedge, t)) <= 0.0).collect();
        if bad.is_empty() {
            break;
        }
        let mut changed = false;
        for t in bad {
            for v in d.tv[t as usize] {
                let Some(ts) = star.get(&v) else { continue };
                let x0 = d.pts[v as usize];
                let best = search(d, ts, v, x0, MIN_GENERAL_DIHEDRAL_DEG)?;
                d.pts[v as usize] = best.1;
                if best.1 != x0 {
                    first.entry(v).or_insert(x0);
                    moves += 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (v, x0) in first {
        let ts = &star[&v];
        let at = d.pts[v as usize];
        let was = score(d, ts);
        if !(was > 0.0) || admissible(d, ts, crate::BAND_DIHEDRAL_DEG)? {
            continue;
        }
        let best = search(d, ts, v, x0, crate::BAND_DIHEDRAL_DEG)?;
        d.pts[v as usize] = best.1;
        if !(best.0 >= was.min(crate::MIN_SCALED_JACOBIAN) && admissible(d, ts, crate::BAND_DIHEDRAL_DEG)?) {
            d.pts[v as usize] = at;
        }
    }
    Ok(moves)
}

/// MEND (LEDGER SR1618, SR1619), after untangle and its lift: what an element that is VALID may still be, too flat (a dihedral
/// angle under `BAND_DIHEDRAL_DEG` 9) or folded (a scaled Jacobian under `MIN_SCALED_JACOBIAN` 0.1). Measured: every folded
/// element had its curved face or edge bulging into it and a free vertex too near the wall, and every flat one a free vertex
/// untangle had left at the road's floor. An element's SHAPE is the least of its two figures over their floors, 1 when
/// both are met; each free vertex of an element under 1 climbs to raise the least shape round it, 16 sweeps at most. Neither
/// figure is bought with the other: the least of each round the vertex stays at or over what it was, or over the floor (the
/// mesh's own least where that is higher), so the mesh's least angle and least scaled Jacobian never fall. A vertex with every
/// element round it at 1 never moves, so a mesh with no such element is bit for bit; one holding an inverted element is left to
/// relax and the round's restart. A free vertex is inside one body, so no element crosses a bond. Returns the moves made.
pub(super) fn mend(body: &Brep, s: &SurfMesh, d: &mut Del, ins: &[u32], sedge: &BTreeMap<(u32, u32), u32>, first_free: u32) -> Result<u32, Refusal> {
    let least = |d: &Del, ts: &[u32]| least(body, s, d, sedge, ts);
    let whole = least(d, ins);
    let keep = (whole.0.max(crate::BAND_DIHEDRAL_DEG), whole.1.max(crate::MIN_SCALED_JACOBIAN));
    if shape(whole) >= 1.0 {
        return Ok(0);
    }
    let star = stars(d, ins, first_free);
    let mut moves = 0;
    for _sweep in 0..16 {
        let mut near: BTreeSet<u32> = BTreeSet::new();
        for &t in ins {
            if shape(least(d, &[t])) < 1.0 {
                near.extend(d.tv[t as usize].iter().copied().filter(|&v| v >= first_free));
            }
        }
        let mut changed = false;
        for v in near {
            let ts = &star[&v];
            let was = least(d, ts);
            if !(shape(was) > 0.0 && shape(was) < 1.0) {
                continue;
            }
            let holds = |d: &Del| no_less(least(d, ts), was, keep, d, ts);
            let x0 = d.pts[v as usize];
            if climb(d, ts, v, x0, &|d| shape(least(d, ts)), &holds)?.1 != x0 {
                moves += 1;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(moves)
}

/// SR1619, before mend: a FLAP (four nodes of one curved face, two of its faces that face's surface triangles) that is valid but
/// folded has no free vertex to move. It is peeled as `peel` peels an inverted one: its inner diagonal becomes an edge of the
/// surface, its mid node on the face, and every element round that edge must keep `MIN_SCALED_JACOBIAN`, or its own figure if
/// that was lower; never on a face two glued bodies share. Such an element may be one that WAS inverted, by the flap's own neighbourhood: a round then settles that
/// restarted before (the stepped shaft at h 4, quarter 2: 14 rounds -> 1). Returns the count.
#[allow(clippy::too_many_arguments)]
pub(super) fn peel_folded(body: &Brep, glue: Option<&Glue>, s: &SurfMesh, d: &Del, inside: &mut [bool], surf: &mut BTreeMap<[u32; 3], u32>, sedge: &mut BTreeMap<(u32, u32), u32>, first_free: u32) -> u32 {
    let faces = d.faces();
    let mut count = 0;
    for t in d.tets() {
        let v = d.tv[t as usize];
        if !inside[t as usize] || v.iter().any(|&x| x < 4 || x >= first_free) {
            continue;
        }
        let Some((on, others, face)) = flap(body, s, surf, v) else { continue };
        // VOLMESH-BONDED (SR1585): on a face two bodies share there is no outside to peel into.
        if glue.is_some_and(|g| g.shared(face)) {
            continue;
        }
        let folded = |j: f64| j > 0.0 && j < crate::MIN_SCALED_JACOBIAN;
        if !folded(t10_scaled_jacobian(&t10_of(body, s, d, sedge, t))) {
            continue;
        }
        let under: Vec<u32> = others
            .iter()
            .filter_map(|k| faces.get(k).map(|ts| if ts[0] == t { ts[1] } else { ts[0] }))
            .filter(|&n| n != NONE && inside[n as usize])
            .collect();
        if under.len() != 2 {
            continue;
        }
        // The two new surface triangles share the flap's inner diagonal, an edge of the surface from now on.
        let mut both = others[0].iter().copied().filter(|x| others[1].contains(x));
        let (Some(a), Some(b)) = (both.next(), both.next()) else { continue };
        let key = (a.min(b), a.max(b));
        if sedge.contains_key(&key) {
            continue;
        }
        // Every inside element round that edge, walked from the flap's two neighbours.
        let mut ring = under;
        let mut at = 0;
        while at < ring.len() {
            for &n in &d.tn[ring[at] as usize] {
                if n != NONE && n != t && inside[n as usize] && !ring.contains(&n) && [a, b].iter().all(|x| d.tv[n as usize].contains(x)) {
                    ring.push(n);
                }
            }
            at += 1;
        }
        let was: Vec<f64> = ring.iter().map(|&n| t10_scaled_jacobian(&t10_of(body, s, d, sedge, n))).collect();
        sedge.insert(key, face);
        let fine = ring.iter().zip(&was).all(|(&n, &w)| t10_scaled_jacobian(&t10_of(body, s, d, sedge, n)) >= w.min(crate::MIN_SCALED_JACOBIAN));
        if !fine {
            sedge.remove(&key);
            continue;
        }
        inside[t as usize] = false;
        for k in on {
            surf.remove(&k);
        }
        for k in others {
            surf.insert(k, face);
        }
        count += 1;
    }
    count
}

/// The least dihedral angle and the least scaled Jacobian of `ts`.
fn least(body: &Brep, s: &SurfMesh, d: &Del, sedge: &BTreeMap<(u32, u32), u32>, ts: &[u32]) -> (f64, f64) {
    ts.iter().fold((f64::INFINITY, f64::INFINITY), |(a, j), &t| {
        let p = d.tv[t as usize].map(|v| d.pts[v as usize]);
        (a.min(quality(p).1), j.min(t10_scaled_jacobian(&t10_of(body, s, d, sedge, t))))
    })
}

/// The SHAPE of those two: the least of each over its floor, 1 when both are met.
fn shape((a, j): (f64, f64)) -> f64 {
    (a / crate::BAND_DIHEDRAL_DEG).min(j / crate::MIN_SCALED_JACOBIAN).min(1.0)
}

/// SEAM-FLAP (LEDGER SR1672): a POINT UNDER an element too flat or folded that nothing free can raise. Where all its nodes lie on
/// the surface and it cannot be peeled (a flap across a cylinder's seam, an edge of the part; one on a face two glued bodies
/// share), one point is put beside it by the quality pass's own constrained insertion, so no surface triangle, seam or
/// shared face changes, and `climb` moves that point. Tried from the element's centre toward each inside neighbour's and their mean, the best
/// is kept, and only if the element's place is better than the element was and no figure there falls below what it was, or its floor (the
/// mesh's own least where that is higher: `mend`'s rule). `any`: the elements that do have a free vertex too, for the second call, after
/// mend left them. An element that restarts the round (inverted, or under
/// `MIN_GENERAL_DIHEDRAL_DEG`) is left to it, so no round changes. Each try works on a copy of the tetrahedra: the elements that ask
/// are few (at most 12 on any body measured) and where none does nothing is touched. Returns the points put.
#[allow(clippy::too_many_arguments)]
pub(super) fn under(body: &Brep, glue: Option<&Glue>, s: &SurfMesh, d: &mut Del, region: &mut Vec<u32>, inside: &mut Vec<bool>, surf: &BTreeMap<[u32; 3], u32>, sedge: &BTreeMap<(u32, u32), u32>, first_free: u32, any: bool) -> Result<u32, Refusal> {
    let low = |q: (f64, f64)| q.0 >= MIN_GENERAL_DIHEDRAL_DEG && q.1 > 0.0 && shape(q) < 1.0;
    let ins: Vec<u32> = d.tets().filter(|&t| inside[t as usize]).collect();
    let pinned = |d: &Del, t: u32| d.tv[t as usize].iter().all(|&v| v < first_free);
    let asked: Vec<u32> = ins.iter().copied().filter(|&t| (any || pinned(d, t)) && low(least(body, s, d, sedge, &[t]))).collect();
    if asked.is_empty() {
        return Ok(0);
    }
    let whole = least(body, s, d, sedge, &ins);
    let keep = (whole.0.max(crate::BAND_DIHEDRAL_DEG), whole.1.max(crate::MIN_SCALED_JACOBIAN));
    let mut put = 0;
    for t in asked {
        // An insertion before this one may have taken the element or used its slot again.
        if !d.alive[t as usize] || !inside[t as usize] || !any && !pinned(d, t) {
            continue;
        }
        let was = least(body, s, d, sedge, &[t]);
        if !low(was) {
            continue;
        }
        let was = shape(was);
        let mine = |u: u32| inside[u as usize] && (glue.is_none() || region[u as usize] == region[t as usize]);
        let centre = |t: u32| d.tv[t as usize].iter().fold(Vec3::ZERO, |a, &v| a + d.pts[v as usize]) / 4.0;
        let at = centre(t);
        let mut toward: Vec<Vec3> = d.tn[t as usize].iter().filter(|&&n| n != NONE && mine(n)).map(|&n| centre(n)).collect();
        if toward.len() > 1 {
            toward.push(toward.iter().fold(Vec3::ZERO, |a, &p| a + p) / toward.len() as f64);
        }
        let tries = core::iter::once(at).chain(toward.iter().flat_map(|&q| [0.25, 0.5, 0.75, 1.0].map(|a| at + (q - at) * a)));
        let mut best: Option<(f64, Del)> = None;
        for p in tries {
            let mut e = d.clone();
            let Ok(home) = e.locate(p) else { continue };
            if !mine(home) {
                continue;
            }
            let Insert::New(v) = e.insert_constrained(p, surf)? else { continue };
            let fresh = e.fresh.clone();
            let gone = |u: u32| !e.alive[u as usize] || fresh.contains(&u);
            if !gone(t) {
                continue;
            }
            let old: Vec<u32> = d.tets().filter(|&u| inside[u as usize] && gone(u)).collect();
            let had = least(body, s, d, sedge, &old);
            let x0 = e.pts[v as usize];
            climb(&mut e, &fresh, v, x0, &|e| shape(least(body, s, e, sedge, &fresh)), &|e| positive(e, &fresh))?;
            let now = least(body, s, &e, sedge, &fresh);
            let better = shape(now) > best.as_ref().map_or(was, |b| b.0);
            if better && now.0 >= had.0.min(keep.0) && now.1 >= had.1.min(keep.1) {
                best = Some((shape(now), e));
            }
        }
        let Some((_, e)) = best else { continue };
        let own = region.get(t as usize).copied();
        *d = e;
        inside.resize(d.tv.len(), false);
        d.fresh.iter().for_each(|&u| inside[u as usize] = true);
        if let Some(r) = own {
            region.resize(d.tv.len(), 0);
            d.fresh.iter().for_each(|&u| region[u as usize] = r);
        }
        put += 1;
    }
    Ok(put)
}

/// EASE (LEDGER SR1714), on the finished round, its mid nodes where relax left them: an element still too flat or folded, whose free vertices each stand at the best
/// place their neighbours leave. MEASURED: a bolt's 0.4 mm neck, the round face bulging toward the element's one free vertex and the
/// elements behind that vertex at their own floors; an enclosure's wall, four elements on two free vertices joined by an edge, neither
/// of which gains by moving alone. So the free vertices round it climb first, to raise what is round THEM past its floor and leave
/// room, then its own do, one by one and in pairs by one step together; 12 sweeps at most. `mend`'s rule holds at every step: no figure
/// falls under what it was, or its floor (the mesh's own least where that is higher). ALL OR NOTHING: unless the least shape of all the
/// elements touched has risen, every vertex goes back. It asks for no restart. Only free vertices move: the surface, seams, shared faces and counts keep every bit, and a mesh with
/// nothing under a floor is not touched. Returns the vertices moved.
pub(super) fn ease(body: &Brep, s: &SurfMesh, d: &mut Del, ins: &[u32], sedge: &BTreeMap<(u32, u32), u32>, first_free: u32) -> Result<u32, Refusal> {
    let of = |d: &Del, ts: &[u32]| least(body, s, d, sedge, ts);
    // The shape past its floors too: a vertex that makes room raises elements that already stand over theirs.
    let past = |(a, j): (f64, f64)| (a / crate::BAND_DIHEDRAL_DEG).min(j / crate::MIN_SCALED_JACOBIAN);
    let whole = of(d, ins);
    if shape(whole) >= 1.0 {
        return Ok(0);
    }
    let keep = (whole.0.max(crate::BAND_DIHEDRAL_DEG), whole.1.max(crate::MIN_SCALED_JACOBIAN));
    let star = stars(d, ins, first_free);
    let low: Vec<u32> = ins.iter().copied().filter(|&t| shape(of(d, &[t])) < 1.0).collect();
    let mut moved = 0;
    for t in low {
        let own: Vec<u32> = d.tv[t as usize].iter().copied().filter(|&v| v >= first_free).collect();
        if own.is_empty() || shape(of(d, &[t])) >= 1.0 {
            continue;
        }
        let round = |vs: &[u32]| -> Vec<u32> { vs.iter().flat_map(|v| star[v].iter().copied()).collect::<BTreeSet<u32>>().into_iter().collect() };
        let near: BTreeSet<u32> = round(&own).iter().flat_map(|&u| d.tv[u as usize]).filter(|&v| v >= first_free).collect();
        let near: Vec<u32> = near.into_iter().filter(|v| !own.contains(v)).chain(own.iter().copied()).collect();
        let all = round(&near);
        let had = of(d, &all);
        if !(had.0 >= MIN_GENERAL_DIHEDRAL_DEG && had.1 > 0.0) {
            continue;
        }
        let from: Vec<Vec3> = near.iter().map(|&v| d.pts[v as usize]).collect();
        for _sweep in 0..12 {
            for &v in &near {
                let ts = &star[&v];
                let was = of(d, ts);
                let holds = |d: &Del| no_less(of(d, ts), was, keep, d, ts);
                let x0 = d.pts[v as usize];
                climb(d, ts, v, x0, &|d| past(of(d, ts)), &holds)?;
            }
            for (i, &a) in own.iter().enumerate() {
                for &b in &own[i + 1..] {
                    let ts = round(&[a, b]);
                    let was = of(d, &ts);
                    let holds = |d: &Del| no_less(of(d, &ts), was, keep, d, &ts);
                    let len = (d.pts[a as usize] - d.pts[b as usize]).mag();
                    climb_by(d, &[a, b], len, &|d| past(of(d, &ts)), &holds)?;
                }
            }
            if shape(of(d, &all)) >= 1.0 {
                break;
            }
        }
        if shape(of(d, &all)) > shape(had) {
            moved += near.iter().zip(&from).filter(|&(&v, &x)| d.pts[v as usize] != x).count() as u32;
        } else {
            near.iter().zip(&from).for_each(|(&v, &x)| d.pts[v as usize] = x);
        }
    }
    Ok(moved)
}

/// EASE's second half: an element relax could only make valid (a mid node of it in `moved`, the mesh still folded there) is relaxed again, now
/// that its corners stand better, where that reaches `MIN_SCALED_JACOBIAN` within the share; not where an element beside it falls under
/// what it was, or that floor. Whether any was.
pub(super) fn relax_on(nodes: &mut [Vec3], tets: &[[u32; 10]], moved: &mut BTreeMap<u32, (Vec3, f64)>, rad: &BTreeMap<u32, f64>) -> bool {
    let aim = crate::MIN_SCALED_JACOBIAN;
    let of = |nodes: &[Vec3], tt: &[u32; 10]| t10_scaled_jacobian(&core::array::from_fn(|k| nodes[tt[k] as usize]));
    let mut any = false;
    for tt in tets {
        if !tt[4..].iter().any(|n| moved.contains_key(n)) || of(nodes, tt) >= aim {
            continue;
        }
        let beside: Vec<&[u32; 10]> = tets.iter().filter(|u| u[4..].iter().any(|n| tt[4..].contains(n))).collect();
        let was: Vec<f64> = beside.iter().map(|u| of(nodes, u)).collect();
        let (had, had_moved) = (nodes.to_vec(), moved.clone());
        let done = relax(nodes, tt, moved, rad, aim).is_ok_and(|ns| !ns.is_empty());
        if done && of(nodes, tt) >= aim && beside.iter().zip(&was).all(|(u, &w)| of(nodes, u) >= w.min(aim)) {
            any = true;
        } else {
            nodes.copy_from_slice(&had);
            *moved = had_moved;
        }
    }
    any
}

/// `mend`'s rule for the elements `ts`: neither figure under what it `was`, or under the floor `keep`, and every one positive.
fn no_less(now: (f64, f64), was: (f64, f64), keep: (f64, f64), d: &Del, ts: &[u32]) -> Result<bool, Refusal> {
    Ok(now.0 >= was.0.min(keep.0) && now.1 >= was.1.min(keep.1) && positive(d, ts)?)
}

/// The mid node of the tetrahedron edge `key` (del3 ids; surface nodes are id - 4 in the surface mesh).
pub(super) fn mid_node(body: &Brep, s: &SurfMesh, d: &Del, sedge: &BTreeMap<(u32, u32), u32>, key: (u32, u32)) -> Vec3 {
    let (pa, pb) = (d.pts[key.0 as usize], d.pts[key.1 as usize]);
    let straight = (pa + pb) * 0.5;
    let Some(&face) = sedge.get(&key) else { return straight };
    if let Some(&at) = s.relaxed.get(&key) {
        return at;
    }
    let (ga, gb) = (key.0 - 4, key.1 - 4);
    if let Some(&(e, ta, tb)) = s.segs.get(&(ga.min(gb), ga.max(gb))) {
        return body.edges[e as usize].curve.point(0.5 * (ta + tb));
    }
    match body.faces[face as usize].surface {
        Surface::Cylinder { f, .. } => {
            let u = |p: Vec3| {
                let (a, b, _) = f.local(p);
                libm::atan2(b, a)
            };
            let (ua, ub) = (u(pa), u(pb));
            let mut du = ub - ua;
            while du > PI {
                du -= TAU;
            }
            while du < -PI {
                du += TAU;
            }
            let v = 0.5 * ((pa - f.o).dot(f.z) + (pb - f.o).dot(f.z));
            body.faces[face as usize].surface.point(ua + 0.5 * du, v)
        }
        // VOLMESH-SPHERE (SR1566): the middle of the great arc (a pole has no u of its own).
        Surface::Sphere { f, r } => match (straight - f.o).normalize() {
            Ok(n) => f.o + n * r,
            Err(_) => straight,
        },
        // MESH-QUADRIC (SR1522): a cone or torus face edge's midpoint in the surface's own (u, v), each angle
        // unwrapped to the short way (a torus's v too), so the mid node lies ON the surface.
        surf @ (Surface::Cone { .. } | Surface::Torus { .. }) => {
            let ((ua, va), (ub, vb)) = (surf.uv_raw(pa), surf.uv_raw(pb));
            // DRILL-POINT (SR1675): an edge from a cone's tip is a ruling; the tip has no u of its own.
            if let Surface::Cone { r0, k, .. } = surf {
                if (r0 + k * va).abs().min((r0 + k * vb).abs()) <= 1e-9 {
                    return straight;
                }
            }
            let short = |mut d: f64| {
                while d > PI {
                    d -= TAU;
                }
                while d < -PI {
                    d += TAU;
                }
                d
            };
            let dv = if matches!(surf, Surface::Torus { .. }) { short(vb - va) } else { vb - va };
            surf.point(ua + 0.5 * short(ub - ua), va + 0.5 * dv)
        }
        _ => straight,
    }
}

// ---- VOLMESH-THIN-FILLET (LEDGER SR1555): RELAX, the last resort after peel and untangle ----

/// The local radius of curvature (mm) where the mid node `p` of the tetrahedron edge `key` sits: its brep edge's circle,
/// else its face's surface (a cylinder's radius, a torus's minor radius, a sphere's radius, a cone's radius over the
/// cosine of its half angle at the point); infinite on a plane, a line, or an edge inside the body.
pub(super) fn local_radius(body: &Brep, s: &SurfMesh, sedge: &BTreeMap<(u32, u32), u32>, key: (u32, u32), p: Vec3) -> f64 {
    let Some(&face) = sedge.get(&key) else { return f64::INFINITY };
    if let (Some(ga), Some(gb)) = (key.0.checked_sub(4), key.1.checked_sub(4)) {
        if let Some(&(e, ta, tb)) = s.segs.get(&(ga.min(gb), ga.max(gb))) {
            return match body.edges[e as usize].curve {
                brep_core::Curve::Circle { r, .. } => r,
                ref c => brep_core::section::Section::of(c).map_or(f64::INFINITY, |c| crate::surface::cross_radius(&c, 0.5 * (ta + tb))),
            };
        }
    }
    match body.faces[face as usize].surface {
        Surface::Cylinder { r, .. } => r,
        Surface::Torus { minor, .. } => minor,
        Surface::Sphere { r, .. } => r,
        Surface::Cone { f, k, .. } => {
            let (a, b, _) = f.local(p);
            libm::hypot(a, b) * libm::sqrt(1.0 + k * k)
        }
        Surface::Plane { .. } => f64::INFINITY,
    }
}

/// RELAX one inverted element `tt` (its ten node ids): its CURVED mid nodes (each where it sat on the surface: `moved`'s
/// record when an earlier element already moved it, else its position) go toward their chord midpoints by the least
/// fraction, in steps of 1/40, with which the element's scaled Jacobian (`t10_scaled_jacobian`) is positive; a node already moved
/// further by another element stays where it is. SR1619: the least fraction that reaches `aim` (`MIN_SCALED_JACOBIAN`) is
/// taken when no move is past the share, else the one that only makes it positive. A move past `RELAX_MAX_SHARE` of the node's local radius (`rad`) is not
/// taken: Err(the element's centroid, that move, the radius). Ok(the nodes moved); empty when even the straight element
/// is not valid (nothing to relax toward).
pub(super) fn relax(nodes: &mut [Vec3], tt: &[u32; 10], moved: &mut BTreeMap<u32, (Vec3, f64)>, rad: &BTreeMap<u32, f64>, aim: f64) -> Result<Vec<u32>, (Vec3, f64, f64)> {
    let x: [Vec3; 10] = core::array::from_fn(|k| nodes[tt[k] as usize]);
    let mut straight = x;
    let mut surf = x;
    for (k, &(i, j)) in TET_EDGES.iter().enumerate() {
        straight[4 + k] = (x[i] + x[j]) * 0.5;
        if let Some(&(p, _)) = moved.get(&tt[4 + k]) {
            surf[4 + k] = p;
        }
    }
    let at = |a: f64| -> [Vec3; 10] {
        let mut y = x;
        for m in 4..10 {
            let toward = straight[m] + (surf[m] - straight[m]) * a;
            // A node another element already moved further toward the chord stays there.
            if (toward - surf[m]).mag() > (x[m] - surf[m]).mag() {
                y[m] = toward;
            }
        }
        y
    };
    let least = |j: f64| (0..=40).rev().map(|k| at(k as f64 / 40.0)).find(|y| t10_scaled_jacobian(y) > j);
    // The first move of `y` past the share: (how far, the radius).
    let past = |y: &[Vec3; 10]| -> Option<(f64, f64)> {
        (4..10).filter(|&m| y[m] != x[m]).map(|m| ((y[m] - surf[m]).mag(), rad.get(&tt[m]).copied().unwrap_or(f64::INFINITY))).find(|&(off, r)| !(off <= crate::RELAX_MAX_SHARE * r))
    };
    let y = match least(aim).filter(|y| past(y).is_none()) {
        Some(y) => y,
        None => {
            let Some(y) = least(0.0) else { return Ok(Vec::new()) };
            if let Some((off, r)) = past(&y) {
                return Err(((x[0] + x[1] + x[2] + x[3]) / 4.0, off, r));
            }
            y
        }
    };
    let mut out = Vec::new();
    for m in 4..10 {
        if y[m] != x[m] {
            moved.entry(tt[m]).or_insert((surf[m], rad.get(&tt[m]).copied().unwrap_or(f64::INFINITY)));
            nodes[tt[m] as usize] = y[m];
            out.push(tt[m]);
        }
    }
    Ok(out)
}
