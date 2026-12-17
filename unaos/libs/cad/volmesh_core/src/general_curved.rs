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

/// UNTANGLING (the curved half of the sliver step): an inside element whose T10, with its mid nodes ON the curved
/// surface, is inverted at a corner or a quadrature point (a thin element whose edge or face lies on a concave wall,
/// pushed through by the sagitta) has each of its INTERIOR vertices (whose edges are straight) moved by `relocate`'s
/// search (26 directions x 4 steps) to raise the least scaled Jacobian (`t10_score`) over the vertex's star, keeping
/// every star element positive by exact orient3d and its smallest dihedral at or over MIN_GENERAL_DIHEDRAL_DEG; 8
/// sweeps at most. An element it cannot untangle (no interior vertex, or no move helps) is left to the round's
/// restart. Returns the moves made.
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
    let admissible = |d: &Del, ts: &[u32]| -> Result<bool, Refusal> {
        for &t in ts {
            let p = d.tv[t as usize].map(|v| d.pts[v as usize]);
            if crate::del3::vol(p[0], p[1], p[2], p[3])? != 1 || quality(p).1 < MIN_GENERAL_DIHEDRAL_DEG {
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
                        if q > best.0 && admissible(d, ts)? {
                            best = (q, x);
                        }
                    }
                    d.pts[v as usize] = best.1;
                }
                if best.1 != x0 {
                    moves += 1;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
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
        // MESH-QUADRIC (SR1522): a cone, sphere or torus face edge's midpoint in the surface's own (u, v), each angle
        // unwrapped to the short way (a torus's v too), so the mid node lies ON the surface.
        surf @ (Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. }) => {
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
