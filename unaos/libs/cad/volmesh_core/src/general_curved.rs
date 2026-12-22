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

/// The curved element's worst Jacobian, scale-free: the least det J over the corners and the quadrature points of
/// `t10_check`, over (6 x the straight volume) (1 for a straight element; at or under 0 inverted).
pub(super) fn t10_score(x: &[Vec3; 10]) -> f64 {
    let v6 = (x[1] - x[0]).dot((x[2] - x[0]).cross(x[3] - x[0]));
    if !(v6 > 0.0) {
        return -1.0;
    }
    let mut m = f64::INFINITY;
    for l in [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]] {
        m = m.min(t10_det(x, l));
    }
    for (l, _) in tet_points() {
        m = m.min(t10_det(x, l));
    }
    m / v6
}

/// VOLMESH-PLATE-Q2 (LEDGER SR1567): the least scaled Jacobian (`t10_score`) a lift may leave round its vertex. CHOSEN, not
/// derived: with no floor a lift reached 9 degrees by folding an element of the L 80 mm fillet to 0.0137, and that mesh's
/// peak stress went from 47.27 to 68.50 MPa; two rules were tried, 0.1 (every lift that mattered kept, that peak 47.26)
/// and no loss at all (the plate's, the pocket's and the bar's lifts refused).
const LIFT_MIN_JACOBIAN: f64 = 0.1;

/// UNTANGLING (the curved half of the sliver step): an inside element whose T10, with its mid nodes ON the curved
/// surface, is inverted at a corner or a quadrature point (a thin element whose edge or face lies on a concave wall,
/// pushed through by the sagitta) has each of its INTERIOR vertices (whose edges are straight) moved by `relocate`'s
/// search (26 directions x 4 steps) to raise the least scaled Jacobian (`t10_score`) over the vertex's star, keeping
/// every star element positive by exact orient3d and its smallest dihedral at or over MIN_GENERAL_DIHEDRAL_DEG; 8
/// sweeps at most. An element it cannot untangle (no interior vertex, or no move helps) is left to the round's
/// restart. VOLMESH-PLATE-Q2 (LEDGER SR1567): then each vertex it moved whose star is valid but holds an element under
/// `BAND_DIHEDRAL_DEG` (9) is searched once more from where it first stood, every star element kept at or over the band; a
/// place found replaces the one under the band, else that one stays; so does it where the place leaves an element's least
/// scaled Jacobian under [`LIFT_MIN_JACOBIAN`] that was not already as low. No element that restarts a round is in such a
/// star, so no round changes. Returns the moves made.
pub(super) fn untangle(body: &Brep, s: &SurfMesh, d: &mut Del, ins: &[u32], sedge: &BTreeMap<(u32, u32), u32>, first_free: u32) -> Result<u32, Refusal> {
    let mut star: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for &t in ins {
        for &v in &d.tv[t as usize] {
            if v >= first_free {
                star.entry(v).or_default().push(t);
            }
        }
    }
    let score = |d: &Del, ts: &[u32]| -> f64 { ts.iter().map(|&t| t10_score(&t10_of(body, s, d, sedge, t))).fold(f64::INFINITY, f64::min) };
    let admissible = |d: &Del, ts: &[u32], least: f64| -> Result<bool, Refusal> {
        for &t in ts {
            let p = d.tv[t as usize].map(|v| d.pts[v as usize]);
            if crate::del3::vol(p[0], p[1], p[2], p[3])? != 1 || quality(p).1 < least {
                return Ok(false);
            }
        }
        Ok(true)
    };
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
    // The best place for `v` (score, position) from `x0`, every star element at or over `least` degrees.
    let search = |d: &mut Del, ts: &[u32], v: u32, x0: Vec3, least: f64| -> Result<(f64, Vec3), Refusal> {
        d.pts[v as usize] = x0;
        let mut len = 0.0;
        let mut cnt = 0.0;
        for &u in ts {
            for &w in &d.tv[u as usize] {
                if w != v {
                    len += (d.pts[w as usize] - x0).mag();
                    cnt += 1.0;
                }
            }
        }
        let len = len / cnt;
        let mut best = (score(d, ts), x0);
        for step in [0.25, 0.0625, 0.015625, 0.00390625] {
            for &dir in &dirs {
                let x = best.1 + dir * (step * len);
                d.pts[v as usize] = x;
                let q = score(d, ts);
                if q > best.0 && admissible(d, ts, least)? {
                    best = (q, x);
                }
            }
            d.pts[v as usize] = best.1;
        }
        Ok(best)
    };
    let mut first: BTreeMap<u32, Vec3> = BTreeMap::new();
    let mut moves = 0u32;
    for _sweep in 0..8 {
        let bad: Vec<u32> = ins.iter().copied().filter(|&t| t10_score(&t10_of(body, s, d, sedge, t)) <= 0.0).collect();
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
        if !(best.0 >= was.min(LIFT_MIN_JACOBIAN) && admissible(d, ts, crate::BAND_DIHEDRAL_DEG)?) {
            d.pts[v as usize] = at;
        }
    }
    Ok(moves)
}

/// The mid node of the tetrahedron edge `key` (del3 ids; surface nodes are id - 4 in the surface mesh).
pub(super) fn mid_node(body: &Brep, s: &SurfMesh, d: &Del, sedge: &BTreeMap<(u32, u32), u32>, key: (u32, u32)) -> Vec3 {
    let (pa, pb) = (d.pts[key.0 as usize], d.pts[key.1 as usize]);
    let straight = (pa + pb) * 0.5;
    let Some(&face) = sedge.get(&key) else { return straight };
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
        if let Some(&(e, _, _)) = s.segs.get(&(ga.min(gb), ga.max(gb))) {
            return match body.edges[e as usize].curve {
                brep_core::Curve::Circle { r, .. } => r,
                _ => f64::INFINITY,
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
/// fraction, in steps of 1/40, with which the element's scaled Jacobian (`t10_score`) is positive; a node already moved
/// further by another element stays where it is. A move past `RELAX_MAX_SHARE` of the node's local radius (`rad`) is not
/// taken: Err(the element's centroid, that move, the radius). Ok(the nodes moved); empty when even the straight element
/// is not valid (nothing to relax toward).
pub(super) fn relax(nodes: &mut [Vec3], tt: &[u32; 10], moved: &mut BTreeMap<u32, (Vec3, f64)>, rad: &BTreeMap<u32, f64>) -> Result<Vec<u32>, (Vec3, f64, f64)> {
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
    let Some(y) = (0..=40).rev().map(|k| at(k as f64 / 40.0)).find(|y| t10_score(y) > 0.0) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for m in 4..10 {
        if y[m] == x[m] {
            continue;
        }
        let off = (y[m] - surf[m]).mag();
        let r = rad.get(&tt[m]).copied().unwrap_or(f64::INFINITY);
        if !(off <= crate::RELAX_MAX_SHARE * r) {
            return Err(((x[0] + x[1] + x[2] + x[3]) / 4.0, off, r));
        }
    }
    for m in 4..10 {
        if y[m] != x[m] {
            moved.entry(tt[m]).or_insert((surf[m], rad.get(&tt[m]).copied().unwrap_or(f64::INFINITY)));
            nodes[tt[m] as usize] = y[m];
            out.push(tt[m]);
        }
    }
    Ok(out)
}
