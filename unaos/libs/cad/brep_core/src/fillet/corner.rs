//! Fillet and chamfer: the box corner (VUGBREPCORNER SR512), its classification, trim vertices, sphere octant and mitre (FILLET-FILE-CAP SR1524: moved whole from fillet.rs).

use super::*;

// VUGBREPCORNER (SR512): the corner classification, the shared trim vertex mint, the sphere octant and the chamfer
// mitre (module doc step 2).

/// Classify every vertex carrying two or more listed edges (in list order); the blended corners come back flagged.
pub(super) fn corners(
    b: &Brep,
    uses: &[Vec<(u32, u32)>],
    degree: &[u32],
    es: &[u32],
    kind: Kind,
    tol: Tol,
) -> Result<Vec<bool>, Refusal> {
    let once = |e: u32| {
        // A closed edge (a cap circle) has one vertex at both ends: it is counted once.
        let ev = b.edges[e as usize].v;
        if ev[0] == ev[1] { vec![ev[0]] } else { vec![ev[0], ev[1]] }
    };
    let mut count = vec![0u32; b.vertices.len()];
    for &e in es {
        for v in once(e) {
            count[v as usize] += 1;
        }
    }
    let mut at = vec![false; b.vertices.len()];
    let mut done = vec![false; b.vertices.len()];
    for &e in es {
        for v in once(e) {
            if done[v as usize] || count[v as usize] < 2 {
                continue;
            }
            done[v as usize] = true;
            if count[v as usize] == 2 {
                return Err(Refusal::CornerNotBlended { vertex: b.vertices[v as usize].id, reason: "partial" });
            }
            corner(b, uses, degree, es, v, kind, tol)?;
            at[v as usize] = true;
        }
    }
    Ok(at)
}

/// The unit direction from `v` along the line edge `e`.
fn away(b: &Brep, e: u32, v: u32) -> Result<Vec3, Refusal> {
    let ev = b.edges[e as usize].v;
    let far = if ev[0] == v { ev[1] } else { ev[0] };
    Ok((b.vertices[far as usize].p - b.vertices[v as usize].p).normalize()?)
}

/// One corner with three or more listed edges: the box corner, or a refusal by reason.
fn corner(
    b: &Brep,
    uses: &[Vec<(u32, u32)>],
    degree: &[u32],
    es: &[u32],
    v: u32,
    kind: Kind,
    tol: Tol,
) -> Result<(), Refusal> {
    let refuse = |reason: &'static str| Refusal::CornerNotBlended { vertex: b.vertices[v as usize].id, reason };
    let at: Vec<u32> = es.iter().copied().filter(|&e| b.edges[e as usize].v.contains(&v)).collect();
    if degree[v as usize] != 3 || at.len() != 3 {
        return Err(refuse("degree"));
    }
    let mut faces: Vec<u32> = Vec::new();
    for &e in &at {
        for &(f, _) in &uses[e as usize] {
            if !faces.contains(&f) {
                faces.push(f);
            }
        }
    }
    if faces.len() != 3 {
        return Err(refuse("oblique"));
    }
    let mut n = [Vec3::ZERO; 3];
    for (k, &f) in faces.iter().enumerate() {
        n[k] = plane_frame(&b.faces[f as usize]).ok_or(refuse("oblique"))?.z;
    }
    for (x, y) in [(0, 1), (0, 2), (1, 2)] {
        if libm::fabs(n[x].dot(n[y])) > tol.ang {
            return Err(refuse("oblique"));
        }
    }
    // The box corner (convex) or a pocket's (all three edges concave, VUG-BREP-3-CORNER-CONCAVE by SR1601): every edge runs
    // against, or every edge along, the outward normal of the face it is not in. A mix is another corner.
    let mut along = 0;
    for (k, &f) in faces.iter().enumerate() {
        let e = at.iter().copied().find(|&e| !uses[e as usize].iter().any(|u| u.0 == f)).ok_or(refuse("oblique"))?;
        along += !(n[k].dot(away(b, e, v)?) < 0.0) as u32;
    }
    if along != 0 && along != 3 {
        return Err(refuse("concave"));
    }
    if let Kind::Chamfer { d1, d2 } = kind {
        if libm::fabs(d1 - d2) > tol.lin {
            return Err(refuse("unequal-radii"));
        }
    }
    Ok(())
}

/// The trim vertex of `face` at corner `v`, minted on first use and named by the corner vertex's Id.
pub(super) fn corner_vertex(
    w: &mut Brep,
    cmap: &mut Vec<(u32, u32, u32)>,
    op: OpKind,
    src: Id,
    v: u32,
    face: u32,
    p: Vec3,
) -> Result<u32, Refusal> {
    if let Some(&(_, _, x)) = cmap.iter().find(|c| c.0 == v && c.1 == face) {
        return Ok(x);
    }
    let a = u32::try_from(src.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    let k = cmap.iter().filter(|c| c.0 == v).count() as u32;
    let x = w.add_vertex(Name { op, role: Role::Trim, a, b: k }, p);
    cmap.push((v, face, x));
    Ok(x)
}

/// Each corner's patch: the sphere octant (fillet) or the mitre triangle (chamfer), bounded by its three end edges. A
/// pocket's corner (`concave`) is the same patch about the same centre, in the void, facing the other way (SR1601).
#[allow(clippy::too_many_arguments)]
pub(super) fn corner_patches(
    b: &Brep,
    w: &mut Brep,
    lists: &mut Vec<Vec<Vec<(u32, bool)>>>,
    blends: &mut Vec<(u32, u32)>,
    patches: Vec<(u32, Vec<(u32, bool)>, Vec<Vec3>, u32, bool)>,
    kind: Kind,
    rho: f64,
    op: OpKind,
) -> Result<(), Refusal> {
    for (v, ces, d, f1, concave) in patches {
        if ces.len() != 3 || d.len() != 3 {
            return Err(Refusal::BadRef { what: "fillet corner patch" });
        }
        let vx = &b.vertices[v as usize];
        let a = u32::try_from(vx.id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
        let lp = chain(w, ces)?;
        let (surface, uv) = match kind {
            Kind::Fillet { r } => {
                let c = vx.p + (d[0] + d[1] + d[2]) * r;
                let mut f = Frame::new(c, -d[2], -d[0])?;
                if f.y.dot(d[1]) > 0.0 {
                    f = Frame::new(c, -d[2], -d[1])?;
                }
                (Surface::Sphere { f, r }, Some(UvBox { u0: 0.0, u1: FRAC_PI_2, v0: 0.0, v1: FRAC_PI_2 }))
            }
            Kind::Chamfer { .. } => {
                let o = vx.p + (d[0] + d[1]) * rho;
                let out = d[0] + d[1] + d[2];
                (Surface::Plane { f: Frame::new(o, if concave { out } else { -out }, d[0] - d[1])? }, None)
            }
        };
        let pf = w.add_face(Name { op, role: Role::Blend, a, b: 0 }, surface, concave && uv.is_some(), uv, &[]);
        lists.push(vec![lp]);
        blends.push((pf, f1));
    }
    Ok(())
}
