//! Fillet and chamfer: the lathe road (LATHE-RIM, LEDGER SR1650), a closed circle edge between two faces turned about one axis, each a
//! cylinder or a cone: the rim of a pulley's V groove, the shoulder of a tapered spindle, the edge of a chamfer.
//!
//! Everything lies in the meridian half-plane through both faces' seams, (rho, z) from the edge's centre along its axis. There the
//! faces are straight, unit directions w0, w1 from the edge's vertex V at the angle phi between them. The ball of radius r touches them
//! r / tan(phi / 2) along each, its centre r / sin(phi / 2) along their bisector: the blend is the torus of that centre's radius, a uv
//! rectangle right round the axis, its seam the meridian arc in the faces' own seam plane. A chamfer takes d1 along the first face and
//! d2 along the second (the first the one that runs the edge forward, as a straight edge's) and is a cone.
//!
//! TAPER-RIM (LEDGER SR1668): one of the two may be a flat square to the axis, the end of a tapered spindle or the plate a leaning boss
//! stands on: it has no seam, its direction is along the radius, and it goes as far as the nearest other edge of it (or the axis). There
//! d1 is the flat's, as it is where a flat meets a cylinder (ring.rs, whose road that pair keeps).
//!
//! Refused by name: a face not whole round the axis, seams that do not meet at V (`Unsupported`); a radius past either face's length or
//! that takes the round onto the axis (`RadiusTooLarge`); a chamfer that comes out flat or straight along the axis (`Unsupported`).

use super::*;

/// Whether edge `e` is this road's: a closed circle between two cylinder or cone faces, or a flat and a cone (SR1668).
pub(super) fn is_lathe(b: &Brep, uses: &[Vec<(u32, u32)>], e: u32) -> bool {
    let round = |f: u32| matches!(kind_of(b, f), SurfaceKind::Cylinder | SurfaceKind::Cone);
    let (ed, u) = (&b.edges[e as usize], &uses[e as usize]);
    matches!(ed.curve, Curve::Circle { .. }) && ed.v[0] == ed.v[1] && u.len() == 2 && u[0].0 != u[1].0 && {
        let (a, c) = (kind_of(b, u[0].0), kind_of(b, u[1].0));
        round(u[0].0) && round(u[1].0) || matches!((a, c), (SurfaceKind::Plane, SurfaceKind::Cone) | (SurfaceKind::Cone, SurfaceKind::Plane))
    }
}

/// The edge `id` rounded or chamfered (module doc).
pub(super) fn lathe(b: &Brep, id: Id, kind: Kind, tol: Tol) -> Result<Brep, Refusal> {
    let Some(Entity::Edge(e)) = b.find(id) else { return Err(Refusal::BadRef { what: "fillet edge" }) };
    let edge = &b.edges[e as usize];
    let Curve::Circle { f: cf, r: rr } = edge.curve else { return Err(Refusal::BadRef { what: "lathe edge" }) };
    let v = edge.v[0];
    let vp = b.vertices[v as usize].p;
    let es = (vp - cf.o).normalize()?;
    let az = cf.z;
    // The two uses, the one that runs the edge forward first.
    let mut us: Vec<(u32, u32)> = (0..b.coedges.len() as u32).filter(|&c| b.coedges[c as usize].edge == e).map(|c| (b.loops[b.coedges[c as usize].loop_ as usize].face, c)).collect();
    us.sort_by_key(|u| b.coedges[u.1 as usize].reversed);
    us.sort_by_key(|u| kind_of(b, u.0) != SurfaceKind::Plane);
    // Per face: its seam edge at V, the unit direction into it, how far it goes, its outward normal at V.
    let mut side: Vec<(u32, Option<u32>, Vec3, f64, Vec3)> = Vec::new();
    for &(face, ce) in &us {
        let f = &b.faces[face as usize];
        if f.surface.kind() == SurfaceKind::Plane {
            let n = crate::classify::outward(f, vp)?;
            if n.cross(az).mag() > tol.ang || b.loops[b.coedges[ce as usize].loop_ as usize].coedges.len() != 1 {
                return Err(Refusal::Unsupported("fillet of a taper's rim on a flat that is not square to its axis"));
            }
            // The face lies left of its loop.
            let run = if b.coedges[ce as usize].reversed { -az.cross(es) } else { az.cross(es) };
            let w = es * n.cross(run).dot(es).signum();
            let others = radial_range(b, face, e, cf.o, tol)?;
            let far = if w.dot(es) < 0.0 { rr - others.map_or(0.0, |x| x.1) } else { others.map_or(f64::INFINITY, |x| x.0 - rr) };
            side.push((face, None, w, far, n));
            continue;
        }
        let whole = f.uv.is_some_and(|uv| libm::fabs(uv.u1 - uv.u0 - TAU) <= tol.ang) && (f.inner.is_empty() || crate::trim::is_cut(b, face));
        let seam = b.loops[f.outer as usize].coedges.iter().map(|&c| b.coedges[c as usize].edge).find(|&x| {
            let x = &b.edges[x as usize];
            matches!(x.curve, Curve::Line { .. }) && x.v.contains(&v)
        });
        let (true, Some(seam)) = (whole, seam) else {
            return Err(Refusal::Unsupported("fillet of a rim whose faces do not go whole round it from one seam"));
        };
        let far = b.edges[seam as usize].v.into_iter().find(|&x| x != v).ok_or(Refusal::BadRef { what: "lathe seam" })?;
        let d = b.vertices[far as usize].p - vp;
        // RIM-AFTER-CUT (SR1691): along a wall something cuts, as far as it is still whole round.
        let long = match crate::trim::is_cut(b, face) {
            true => crate::trim::whole_from(b, face, f.surface.frame().local(vp).2, tol)? * crate::trim::Round::of(&f.surface).map_or(1.0, |r| r.slant()),
            false => d.mag(),
        };
        side.push((face, Some(seam), d.normalize()?, long, crate::classify::outward(f, vp)?));
    }
    let (w0, w1, n0) = (side[0].2, side[1].2, side[0].4);
    let fold = n0.dot(w1);
    if libm::fabs(fold) <= tol.ang {
        return Err(Refusal::Unsupported("fillet of a smooth edge"));
    }
    let convex = fold < 0.0;
    let half = libm::acos(w0.dot(w1).clamp(-1.0, 1.0)) * 0.5;
    let mid = (w0 + w1).normalize()?;
    let (t0, t1, op) = match kind {
        Kind::Fillet { r } => {
            let mut max = side[0].3.min(side[1].3) * libm::tan(half);
            // The centre's radius rr + r (mid . es) / sin(half) stays off the axis.
            let s = mid.dot(es) / libm::sin(half);
            if s < 0.0 {
                max = max.min(-rr / s);
            }
            if r > max - tol.lin {
                return Err(Refusal::RadiusTooLarge { edge: id, max });
            }
            (r / libm::tan(half), r / libm::tan(half), OpKind::Fillet)
        }
        Kind::Chamfer { d1, d2 } => {
            let max = side[0].3.min(side[1].3 * d1 / d2);
            if d1 > max - tol.lin {
                return Err(Refusal::RadiusTooLarge { edge: id, max });
            }
            (d1, d2, OpKind::Chamfer)
        }
    };
    let src = u32::try_from(id.0).map_err(|_| Refusal::BadParam("an Id past u32 in a fillet name"))?;
    let nm = |role: Role, k: u32| Name { op, role, a: src, b: k };
    let mut w = b.clone();
    let (nv0, ne0) = (b.vertices.len(), b.edges.len());
    let mut lists: Vec<Vec<Vec<(u32, bool)>>> = (0..b.faces.len() as u32)
        .map(|fi| b.face_loops(fi).map(|lp| b.loops[lp as usize].coedges.iter().map(|&c| (b.coedges[c as usize].edge, b.coedges[c as usize].reversed)).collect()).collect())
        .collect();
    let p = [vp + w0 * t0, vp + w1 * t1];
    // (radius, height along the axis) of each trim point.
    let at = p.map(|q| ((q - cf.o).dot(es), (q - cf.o).dot(az)));
    let circle = |w: &mut Brep, i: usize| -> Result<(u32, u32), Refusal> {
        let x = w.add_vertex(nm(Role::Trim, i as u32), p[i]);
        let c = Curve::Circle { f: Frame::new(cf.o + az * at[i].1, az, es)?, r: at[i].0 };
        Ok((x, w.add_edge(nm(Role::Trim, i as u32 + 1), c, 0.0, TAU, x, x)))
    };
    let (x0, e0) = circle(&mut w, 0)?;
    let (x1, e1) = circle(&mut w, 1)?;
    let (seam, surface, uv) = match kind {
        Kind::Fillet { r } => {
            let c = vp + mid * (r / libm::sin(half));
            let (major, h) = ((c - cf.o).dot(es), (c - cf.o).dot(az));
            // v about the tube, from the ball's centre: the shorter way between the two contacts.
            let ang = |q: (f64, f64)| libm::atan2(q.1 - h, q.0 - major);
            let (a, mut c1) = (ang(at[0]), ang(at[1]));
            c1 = a + libm::remainder(c1 - a, TAU);
            let (lo, hi, va, vb) = if a < c1 { (a, c1, x0, x1) } else { (c1, a, x1, x0) };
            let m = w.add_edge(nm(Role::Blend, 1), Curve::Circle { f: Frame::new(c, es.cross(az), es)?, r }, lo, hi, va, vb);
            (m, Surface::Torus { f: Frame::new(cf.o + az * h, az, es)?, major, minor: r }, UvBox { u0: 0.0, u1: TAU, v0: lo, v1: hi })
        }
        Kind::Chamfer { .. } => {
            let (dr, dz) = (at[1].0 - at[0].0, at[1].1 - at[0].1);
            if libm::fabs(dr) <= tol.lin || libm::fabs(dz) <= tol.lin {
                return Err(Refusal::Unsupported("a chamfer of a rim that comes out flat, or straight along the axis; change one of its two sizes a little"));
            }
            let m = line(&mut w, nm(Role::Blend, 1), p[0], p[1], x0, x1)?;
            let z = az * dz.signum();
            (m, Surface::Cone { f: Frame::new(cf.o + az * at[0].1, z, es)?, r0: at[0].0, k: dr / libm::fabs(dz) }, UvBox { u0: 0.0, u1: TAU, v0: 0.0, v1: libm::fabs(dz) })
        }
    };
    // Outward is away from the material: from the centre's side toward V on a convex edge, the other way on an inside one.
    let vm = (uv.v0 + uv.v1) * 0.5;
    let want = if convex { -mid } else { mid };
    let reversed = surface.du(0.0, vm).cross(surface.dv(0.0, vm)).dot(want) < 0.0;
    let mut moves: Vec<(u32, u32, u32)> = Vec::new();
    for (i, (new, x)) in [(e0, x0), (e1, x1)].into_iter().enumerate() {
        let (face, sm, ..) = side[i];
        let sense = b.coedges[us[i].1 as usize].reversed;
        let spot = lists[face as usize].iter_mut().flatten().find(|c| c.0 == e).ok_or(Refusal::BadRef { what: "fillet ring loop" })?;
        *spot = (new, sense);
        let f = &mut w.faces[face as usize];
        let (z, zv) = (f.surface.frame().local(p[i]).2, f.surface.frame().local(vp).2);
        if let Some(bx) = f.uv.as_mut() {
            if libm::fabs(bx.v0 - zv) <= libm::fabs(bx.v1 - zv) {
                bx.v0 = z;
            } else {
                bx.v1 = z;
            }
        }
        moves.extend(sm.map(|sm| (sm, v, x)));
    }
    let sense = us.iter().map(|u| b.coedges[u.1 as usize].reversed).collect::<Vec<_>>();
    let up = w.edges[seam as usize].v[0] == x0;
    let bf = w.add_face(nm(Role::Blend, 0), surface, reversed, Some(uv), &[]);
    lists.push(vec![vec![(e0, !sense[0]), (seam, !up), (e1, !sense[1]), (seam, up)]]);
    if let Ok(key) = b.edge_key(e) {
        w.faces[bf as usize].src = Source::Blend { op, edge: Box::new(key) };
    }
    let (mut dead_v, mut dead_e) = (vec![false; nv0], vec![false; ne0]);
    dead_v[v as usize] = true;
    dead_e[e as usize] = true;
    finish(w, &lists, &moves, &[(bf, side[0].0)], &dead_v, &dead_e, nv0, ne0, tol)
}
