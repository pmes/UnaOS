//! Boundary triangles and their brep face names.
//!
//! The element faces are counted on their sorted corner triple; a face used by one element is a boundary face, a
//! face used by more than two is a defect (Undecidable). A boundary face is oriented outward by exact orient3d and
//! named by construction: every non-axis corner on layer 0 is the start cap, on the last layer the end cap (an extrude
//! or a partial revolve), otherwise its two distinct 2D nodes are a 2D boundary edge on (loop li, segment j): the side
//! face (op, Side, li, j'), j' = n - 1 - j where brep_core reverses that loop. The name is then resolved on the
//! REPLAYED brep: exactly one face with that op / role / a / b, and every one of the six nodes within Tol.lin of its
//! surface (brep_core's `Surface::distance`), else Untagged. The face's own Name and Id are stored, so a source field
//! added to Name (RD-2, arc M2) arrives here unchanged.

use crate::profile::Loops;
use crate::quadratic::tet_mid;
use crate::sweep::{AXIS, Built, Map};
use crate::{BoundaryTri, Refusal, Tri2};
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Brep, OpKind, Role};
use geom_core::{Predicate, Tol, Vec3, orient3d};

/// The faces of a tetrahedron: the face opposite corner k has these corners.
const FACES: [[usize; 3]; 4] = [[1, 2, 3], [0, 2, 3], [0, 1, 3], [0, 1, 2]];

#[allow(clippy::too_many_arguments)]
pub(crate) fn boundary(
    plane: &Tri2,
    map: &Map,
    built: &Built,
    nodes: &[Vec3],
    tets: &[[u32; 10]],
    loops: &Loops,
    body: &Brep,
    tol: Tol,
) -> Result<Vec<BoundaryTri>, Refusal> {
    let mut faces: BTreeMap<[u32; 3], (u32, u32, u8)> = BTreeMap::new();
    for (e, t) in tets.iter().enumerate() {
        for (k, f) in FACES.iter().enumerate() {
            let mut key = [t[f[0]], t[f[1]], t[f[2]]];
            key.sort_unstable();
            let ent = faces.entry(key).or_insert((0, e as u32, k as u8));
            ent.0 += 1;
        }
    }
    let mut bedge: BTreeMap<(u32, u32), (u32, u32)> = BTreeMap::new();
    for be in &plane.boundary {
        bedge.insert((be.a.min(be.b), be.a.max(be.b)), (be.loop_, be.segment));
    }
    let op = map.op();
    let mut out = Vec::new();
    for (_, &(count, e, k)) in &faces {
        if count > 2 {
            return Err(Refusal::Undecidable);
        }
        if count != 1 {
            continue;
        }
        let tri = out.len() as u32;
        let t = &tets[e as usize];
        let [mut la, mut lb, lc] = FACES[k as usize];
        let x = |l: usize| nodes[t[l] as usize];
        match orient3d(x(la), x(lb), x(lc), x(k as usize)) {
            Predicate::Positive => {}
            Predicate::Negative => core::mem::swap(&mut la, &mut lb),
            Predicate::Zero => return Err(Refusal::ElementInverted { element: e }),
            Predicate::Uncertain(_) => return Err(Refusal::Undecidable),
        }
        let six = [t[la], t[lb], t[lc], t[tet_mid(la, lb)], t[tet_mid(lb, lc)], t[tet_mid(lc, la)]];
        // Name by construction.
        let info: Vec<(u32, u32)> = six[..3].iter().map(|&n| built.info[n as usize]).collect();
        let layered: Vec<u32> = info.iter().filter(|i| i.1 != AXIS).map(|i| i.1).collect();
        let (role, a, b, src) = if built.top != AXIS && !layered.is_empty() && layered.iter().all(|&l| l == 0) {
            (Role::CapStart, 0, 0, None)
        } else if built.top != AXIS && !layered.is_empty() && layered.iter().all(|&l| l == built.top) {
            (Role::CapEnd, 0, 0, None)
        } else {
            let mut ps: Vec<u32> = info.iter().map(|i| i.0).collect();
            ps.sort_unstable();
            ps.dedup();
            if ps.len() != 2 {
                return Err(Refusal::Untagged { triangle: tri });
            }
            let (li, si) = *bedge.get(&(ps[0], ps[1])).ok_or(Refusal::Untagged { triangle: tri })?;
            let n = loops[li as usize].len() as u32;
            let j = if map.reversed() { n - 1 - si } else { si };
            (Role::Side, li, j, Some(loops[li as usize][si as usize].src))
        };
        let mut hit = body.faces.iter().filter(|f| f.name.op == op && f.name.role == role && f.name.a == a && f.name.b == b);
        let (Some(face), None) = (hit.next(), hit.next()) else {
            return Err(Refusal::Untagged { triangle: tri });
        };
        if six.iter().any(|&n| !(face.surface.distance(nodes[n as usize]) <= tol.lin)) {
            return Err(Refusal::Untagged { triangle: tri });
        }
        out.push(BoundaryTri { nodes: six, element: e, face: face.id, src });
    }
    Ok(out)
}

/// VUGSTUDYNAMES (SR1364): the boundary tagged on the replay re-tagged on the caller's body `to`: each replay face is
/// the one face of `to` with its (Name, surface), matched one-to-one as `check_names` matches them; a replay face with
/// no partner leaves its triangles `Untagged` (never a nearest guess).
pub(crate) fn retag(boundary: &mut [BoundaryTri], replay: &Brep, to: &Brep) -> Result<(), Refusal> {
    let mut used = vec![false; to.faces.len()];
    let mut map: BTreeMap<u64, brep_core::Id> = BTreeMap::new();
    for f in &replay.faces {
        if let Some(j) = (0..to.faces.len()).find(|&j| !used[j] && to.faces[j].name == f.name && to.faces[j].surface == f.surface) {
            used[j] = true;
            map.insert(f.id.0, to.faces[j].id);
        }
    }
    for (t, b) in boundary.iter_mut().enumerate() {
        b.face = *map.get(&b.face.0).ok_or(Refusal::Untagged { triangle: t as u32 })?;
    }
    Ok(())
}

/// Every face, then edge, then vertex of `body` made by `op`, else NotSwept naming the first that is not.
pub(crate) fn check_ops(body: &Brep, op: OpKind) -> Result<(), Refusal> {
    let faces = body.faces.iter().map(|f| (f.id, f.name));
    let edges = body.edges.iter().map(|e| (e.id, e.name));
    let verts = body.vertices.iter().map(|v| (v.id, v.name));
    for (id, name) in faces.chain(edges).chain(verts) {
        if name.op != op {
            return Err(Refusal::NotSwept { id, op: name.op });
        }
    }
    Ok(())
}

/// `body`'s faces are exactly the replay's (as a multiset of name and surface: the same construction gives the same
/// bits), else NotSwept naming the first face of `body` the replay lacks (or the replay's first face `body` lacks).
pub(crate) fn check_names(body: &Brep, replay: &Brep, op: OpKind) -> Result<(), Refusal> {
    let mut used = vec![false; replay.faces.len()];
    for f in &body.faces {
        let hit = (0..replay.faces.len()).find(|&i| !used[i] && replay.faces[i].name == f.name && replay.faces[i].surface == f.surface);
        match hit {
            Some(i) => used[i] = true,
            None => return Err(Refusal::NotSwept { id: f.id, op: f.name.op }),
        }
    }
    if let Some(i) = used.iter().position(|u| !u) {
        return Err(Refusal::NotSwept { id: replay.faces[i].id, op });
    }
    Ok(())
}
