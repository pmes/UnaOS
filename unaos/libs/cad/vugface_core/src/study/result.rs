// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The study screen: the result made showable, and the pointer: hover reads, click pins (VUGFACE-STUDY-SPLIT SR1507: moved whole from study.rs).

use super::*;

// ---- the result ----

/// The nodes with no figure in a body read away from the places that do not settle (SR1589): every one left out, and the
/// elements round the peak that is read where that is singular too.
pub(super) fn left_out(m: &volmesh_core::VolMesh, x: &fea_core::Settled, trust: &PeakTrust) -> Vec<bool> {
    let mut z = x.skip.clone();
    if trust.singular.is_some() {
        let n = x.worst.node as u32;
        for t in m.tets.iter().filter(|t| t.contains(&n)) {
            t.iter().for_each(|&k| z[k as usize] = true);
        }
    }
    z
}

/// The nodes of the elements holding `node` (the singular zone: fea_core's "within one element" of the peak node).
pub fn zone(solved: &Solved) -> Vec<bool> {
    let m = solved.mesh.mesh();
    let mut z = vec![false; m.nodes.len()];
    let n = solved.result.worst.node as u32;
    for t in m.tets.iter().filter(|t| t.contains(&n)) {
        for &k in t {
            if let Some(b) = z.get_mut(k as usize) {
                *b = true;
            }
        }
    }
    z
}

/// A result made showable: its surface, each node's colour ([`ramp`] of (value − lo) / (top − lo), the zone at the top
/// colour), the range, the deformed scale.
pub fn shown_of(id: String, text: String, solved: Solved, secs: f64) -> Result<Shown, String> {
    let m = solved.mesh.mesh();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut tri_face = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        for t in [[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]] {
            tris.push(t);
            tri_face.push(b.face);
        }
    }
    let pos: Vec<[f64; 3]> = m.nodes.iter().map(|p| [p.x, p.y, p.z]).collect();
    let surface = Arc::new(Model::from_triangles(&pos, &tris)?);
    let vm = &solved.result.nodal_von_mises;
    // The zone: a singular peak's elements; SR1589: the places left out (over several bodies, SR1588, every body's own).
    let z = match (&solved.away, solved.bodies.is_empty()) {
        (_, false) => bonded::zone(&solved),
        (Some(a), _) => left_out(m, &a.settled, &a.peak),
        (None, _) if solved.peak.singular.is_some() => zone(&solved),
        _ => vec![false; m.nodes.len()],
    };
    let singular = z.iter().any(|&x| x);
    let lo = vm.iter().cloned().fold(f64::INFINITY, f64::min);
    let top = if z.iter().all(|&x| x) {
        lo
    } else if singular { vm.iter().zip(&z).filter(|(_, inz)| !**inz).map(|(v, _)| *v).fold(f64::NEG_INFINITY, f64::max) } else { solved.result.worst.von_mises };
    let span = (top - lo).max(f64::MIN_POSITIVE);
    let colours = (0..m.nodes.len()).map(|i| if z[i] { ramp(1.0) } else { ramp((vm.get(i).copied().unwrap_or(lo) - lo) / span) }).collect();
    let scale = deformed_scale(&solved);
    Ok(Shown { id, text, solved, secs, surface, deformed: None, tri_face, colours, zone: z, lo, top, singular, scale })
}

/// The deformed shape's scale: the 1-2-5 number nearest below 5 % of the bounding diagonal over the largest
/// displacement (1 when nothing moves).
pub fn deformed_scale(solved: &Solved) -> f64 {
    let m = solved.mesh.mesh();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in &m.nodes {
        for (k, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    let diag = libm::sqrt((0..3).map(|k| (hi[k] - lo[k]) * (hi[k] - lo[k])).sum());
    let u = solved.result.peak_displacement.value;
    if !(u > 0.0) { 1.0 } else { step125(0.05 * diag / u).max(1.0) }
}

pub(super) fn deformed_model(solved: &Solved, scale: f64) -> Result<Model, String> {
    let m = solved.mesh.mesh();
    let u = &solved.result.displacement;
    let pos: Vec<[f64; 3]> = m.nodes.iter().enumerate().map(|(i, p)| {
        let d = u.get(i).copied().unwrap_or(geom_core::Vec3::new(0.0, 0.0, 0.0));
        [p.x + d.x * scale, p.y + d.y * scale, p.z + d.z * scale]
    }).collect();
    let mut tris = Vec::new();
    for b in &m.boundary {
        let n = b.nodes;
        tris.extend([[n[0], n[3], n[5]], [n[3], n[1], n[4]], [n[5], n[4], n[2]], [n[3], n[4], n[5]]]);
    }
    Model::from_triangles(&pos, &tris)
}

/// The shown result is the open screen's study, on the document's text it ran on (MEASURE C8).
pub fn is_current<X: Face>(view: &View<X>) -> bool {
    let Some(s) = &view.study.shown else { return false };
    current(view).is_some_and(|(_, id, ..)| id == s.id) && s.text == text_of(view)
}

/// raster.rs `render`'s field: the drawn surface and each vertex's colour, while the screen is open on a current result.
pub fn field<X: Face>(view: &View<X>) -> Option<(Arc<Model>, &[[u8; 3]])> {
    if view.study.open && !yields(view) && kind_current(view) {
        let k = view.study.kind.as_ref()?;
        // SR1505: no mode shape (the core's `draws`): the part as designed, uncoloured.
        if !k.solved.answer.draws() {
            return None;
        }
        let m = if view.study.deformed { k.drawn.clone().unwrap_or_else(|| k.surface.clone()) } else { k.surface.clone() };
        return Some((m, &k.colours));
    }
    if !view.study.open || yields(view) || !is_current(view) {
        return None;
    }
    let s = view.study.shown.as_ref()?;
    let m = if view.study.deformed { s.deformed.clone().unwrap_or_else(|| s.surface.clone()) } else { s.surface.clone() };
    Some((m, &s.colours))
}

/// raster.rs `tri_colour`'s tint of a BODY triangle while the screen is open with no current result: the face being
/// picked in the accent, each support face moss, each load face clay.
pub fn albedo<X: Face>(view: &View<X>, tri: u32) -> Option<u32> {
    if !view.study.open || yields(view) || is_current(view) || kind_current(view) {
        return None;
    }
    let body = view.design.body.as_ref()?;
    let &(k, id) = body.face_of.get(tri as usize)?;
    if view.study.hover_face == Some((k, id)) {
        return Some(palette_core::ACCENTS[0]);
    }
    let c = cache(view)?;
    let (_, sid, ..) = current(view)?;
    let doc = &view.design.journal.doc;
    let (sup, load) = items_of(doc, &sid);
    let on = |i: &usize| doc.stmts[*i].id().is_some_and(|s| c.faces.iter().any(|(f, kk, ff)| f == s && *kk == k && *ff == id));
    if sup.iter().any(on) {
        return Some(palette_core::ACCENTS[2]);
    }
    if load.iter().any(on) {
        return Some(palette_core::ACCENTS[4]);
    }
    None
}

/// The model the screen's pointer reads: the shown surface (deformed when on) on a current result, else the body.
pub(super) fn pointer_model<X: Face>(view: &View<X>) -> Option<Arc<Model>> {
    match field(view) {
        Some((m, _)) => Some(m),
        None => view.design.body.as_ref().map(|b| b.model.clone()),
    }
}

// ---- the pointer: hover reads, click pins (MEASURE C2) ----

/// THE READING at surface pixel (x, y): ONE BVH hit on the drawn model (the cost of a hover: one hit per pointer event).
pub fn reading_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<Reading> {
    let m = pointer_model(view)?;
    let (p, tri) = view.hit(&m, x, y)?;
    let pf = [p.x as f64, p.y as f64, p.z as f64];
    if let (true, Some(k)) = (kind_current(view), view.study.kind.as_ref()) {
        return Some(Reading { at: pf, words: kind_reading(k, tri) });
    }
    if let (true, Some(s)) = (is_current(view) && field(view).is_some(), view.study.shown.as_ref()) {
        return Some(result_reading(view, s, &m, tri, pf));
    }
    let body = view.design.body.as_ref()?;
    let &(k, fid) = body.face_of.get(tri as usize)?;
    Some(Reading { at: pf, words: face_reading(view, k, fid) })
}

pub(super) fn face_reading<X: Face>(view: &View<X>, k: u32, fid: Id) -> String {
    let named = statement_on(view, k, fid);
    let word = face_word(view, k, fid).unwrap_or_else(|| "a face".into());
    let info = face_info(view, k, fid).map(|(kind, a)| format!(": {kind}, {} mm²", num(a))).unwrap_or_default();
    match named {
        Some(n) => format!("{word}{info}; {n}"),
        None => format!("{word}{info}"),
    }
}

/// The durable word of body face (k, fid) as the document writes it.
pub fn face_word<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<String> {
    let b = view.design.body.as_ref()?.breps.get(k as usize)?;
    let slot = b.faces.iter().position(|f| f.id == fid)?;
    let r = b.face_ref(slot as u32).ok()?;
    doc_core::face_word(&view.design.journal.doc, &r)
}

/// The support or load statement of the shown study on body face (k, fid), in words.
pub(super) fn statement_on<X: Face>(view: &View<X>, k: u32, fid: Id) -> Option<String> {
    let c = cache(view)?;
    let (_, sid, ..) = current(view)?;
    let doc = &view.design.journal.doc;
    let (sup, load) = items_of(doc, &sid);
    for i in sup.into_iter().chain(load) {
        let Some(id) = doc.stmts[i].id() else { continue };
        if c.faces.iter().any(|(f, kk, ff)| f == id && *kk == k && *ff == fid) {
            return Some(match doc.stmts[i].plain() {
                Stmt::Support { kind, .. } => format!("support {id}: {}", support_words(kind)),
                Stmt::Load { kind, .. } => format!("load {id}: {}", load_words(kind)),
                Stmt::Heat { kind, .. } => format!("heat {id}: {}", heat_words(kind)),
                _ => continue,
            });
        }
    }
    None
}

/// The reading at point `p` (mm, on the drawn surface) of surface triangle `tri`: each value interpolated from the
/// triangle's three nodes by `p`'s barycentric weights (exact at a node); the sentence instead inside the singular zone.
pub fn result_reading<X: Face>(view: &View<X>, s: &Shown, m: &Model, tri: u32, p: [f64; 3]) -> Reading {
    let idx = m.indices();
    let pos = m.positions();
    let t = tri as usize * 3;
    let ns = [idx[t], idx[t + 1], idx[t + 2]];
    let q = |i: u32| {
        let k = i as usize * 3;
        [pos[k] as f64, pos[k + 1] as f64, pos[k + 2] as f64]
    };
    let w = bary(q(ns[0]), q(ns[1]), q(ns[2]), p);
    let mesh = s.solved.mesh.mesh();
    let x0: [f64; 3] = core::array::from_fn(|k| (0..3).map(|j| w[j] * [mesh.nodes[ns[j] as usize].x, mesh.nodes[ns[j] as usize].y, mesh.nodes[ns[j] as usize].z][k]).sum());
    let near = (0..3).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap_or(0);
    let on = s.tri_face.get(tri as usize).and_then(|&fid| result_statement(view, s, fid)).map(|w| format!("; on {w}")).unwrap_or_default();
    let at = format!("at ({}, {}, {}) mm", num(x0[0]), num(x0[1]), num(x0[2]));
    if s.singular && s.zone.get(ns[near] as usize).copied().unwrap_or(false) {
        let sentence = match s.solved.bodies.is_empty() {
            true => zone_words(view, s, ns[near]),
            false => bonded::zone_words(view, &s.solved, ns[near] as usize),
        };
        return Reading { at: x0, words: format!("{at}: {sentence}{on}") };
    }
    let vm = &s.solved.result.nodal_von_mises;
    let u = &s.solved.result.displacement;
    let v: f64 = (0..3).map(|j| w[j] * vm.get(ns[j] as usize).copied().unwrap_or(0.0)).sum();
    let d: [f64; 3] = core::array::from_fn(|k| (0..3).map(|j| w[j] * u.get(ns[j] as usize).map(|x| [x.x, x.y, x.z][k]).unwrap_or(0.0)).sum());
    let mag = libm::sqrt(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
    // FEA-CONDUCTION (SR1736)
    let warm = s.solved.heat.as_ref().map(|h| format!(", {} K", num((0..3).map(|j| w[j] * h.drawn.get(ns[j] as usize).copied().unwrap_or(0.0)).sum()))).unwrap_or_default();
    Reading { at: x0, words: format!("{at}: von Mises {} MPa{warm}, displacement {} mm {} mm{on}", num(v), num(mag), vec3n(&d)) }
}

/// Why node `n` of one body's zone carries no figure: at the highest stress of all, why that is no figure; else the places
/// left out (SR1589).
fn zone_words<X: Face>(view: &View<X>, s: &Shown, n: u32) -> String {
    let m = s.solved.mesh.mesh();
    let w = s.solved.result.worst.node as u32;
    let away = s.solved.away.as_ref();
    let highest = s.solved.peak.singular.is_some() && m.tets.iter().any(|t| t.contains(&n) && t.contains(&w));
    match away.filter(|a| !highest && a.settled.skip[n as usize]) {
        Some(a) => no_figure(&a.settled, &|id| face_said(view, m, id)),
        None => away.map(|a| &a.peak).filter(|_| !highest).unwrap_or(&s.solved.peak).sentences().into_iter().next().unwrap_or_default(),
    }
}

/// The reading at a node left out.
pub(super) fn no_figure(x: &fea_core::Settled, face: &dyn Fn(Id) -> String) -> String {
    format!("no figure is given here: it is left out with {}", x.places_words(face).unwrap_or_default())
}

pub(super) fn result_statement<X: Face>(view: &View<X>, s: &Shown, fid: Id) -> Option<String> {
    let c = cache(view)?;
    let x = c.studies.iter().find(|x| x.id == s.id)?;
    // FEA-MULTIMATERIAL (SR1588): over several bodies the Id says which.
    let (of, fid) = match s.solved.bodies.is_empty() {
        true => (x.of.clone(), fid),
        false => {
            let (b, own) = volmesh_core::bonded::body_of_id(fid);
            (x.bodies().get(b)?.clone(), own)
        }
    };
    let k = c.bodies.iter().position(|b| *b == of)? as u32;
    statement_on(view, k, fid)
}

/// The barycentric weights of `p` (on or near the triangle's plane) in triangle (a, b, c), clamped to the triangle.
pub fn bary(a: [f64; 3], b: [f64; 3], c: [f64; 3], p: [f64; 3]) -> [f64; 3] {
    let sub = |x: [f64; 3], y: [f64; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
    let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
    let (v0, v1, v2) = (sub(b, a), sub(c, a), sub(p, a));
    let (d00, d01, d11, d20, d21) = (dot(v0, v0), dot(v0, v1), dot(v1, v1), dot(v2, v0), dot(v2, v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-300 {
        return [1.0, 0.0, 0.0];
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    let mut r = [1.0 - v - w, v, w];
    for x in &mut r {
        *x = x.clamp(0.0, 1.0);
    }
    let s: f64 = r.iter().sum();
    r.map(|x| x / s)
}

/// view.rs `motion` (no drag): the reading and the face under the pointer; true when the frame changed.
pub fn hover<X: Face>(view: &mut View<X>, x: f64, y: f64) -> bool {
    if !view.study.open || yields(view) {
        return false;
    }
    refresh(view);
    let was = (view.study.hover.clone(), view.study.hover_face);
    view.study.hover = reading_at(view, x, y);
    view.study.hover_face = match &view.study.mode {
        Mode::Draft(d) if steps(&d.what).get(d.step) == Some(&Step::Face) => body_face_at(view, x, y),
        _ => None,
    };
    was != (view.study.hover.clone(), view.study.hover_face)
}

pub(super) fn body_face_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<(u32, Id)> {
    let body = view.design.body.as_ref()?;
    let (_, tri) = view.hit(&body.model, x, y)?;
    body.face_of.get(tri as usize).copied()
}

/// view.rs `release`'s Pick arm, first: a pick step takes the face / point; on a result the reading is pinned (a click
/// on nothing unpins). None when the screen is not open (the click is the base's).
pub fn click<X: Face>(view: &mut View<X>, x: f64, y: f64) -> Option<bool> {
    if !view.study.open || yields(view) {
        return None;
    }
    refresh(view);
    if let Mode::Draft(d) = view.study.mode.clone() {
        let st = steps(&d.what);
        match st.get(d.step) {
            Some(Step::Face) => {
                let Some((k, fid)) = body_face_at(view, x, y) else { return Some(false) };
                let Some(word) = face_word(view, k, fid) else {
                    view.study.status = Some(("that face has no durable word in this document".into(), true));
                    return Some(true);
                };
                let on = bonded::picked_on(view, k);
                if let Mode::Draft(dd) = &mut view.study.mode {
                    dd.face = Some(word);
                    dd.on = on;
                }
                return Some(next_step(view));
            }
            Some(Step::Point) => {
                let Some(p) = point_at(view, x, y) else { return Some(false) };
                if let Mode::Draft(dd) = &mut view.study.mode {
                    set_point(&mut dd.what, p);
                }
                return Some(next_step(view));
            }
            _ => return Some(false),
        }
    }
    view.study.pinned = reading_at(view, x, y);
    Some(true)
}

/// The picked point: the nearest body vertex or straight edge midpoint within [`SNAP_PX`] of the cursor, else the
/// surface point under it (mm).
pub fn point_at<X: Face>(view: &View<X>, x: f64, y: f64) -> Option<[f64; 3]> {
    let body = view.design.body.as_ref()?;
    let mut best: Option<(f64, [f64; 3])> = None;
    for b in &body.breps {
        let mut cands: Vec<[f64; 3]> = b.vertices.iter().map(|v| [v.p.x, v.p.y, v.p.z]).collect();
        for e in &b.edges {
            if matches!(e.curve, brep_core::Curve::Line { .. }) {
                let (p, q) = (b.vertices[e.v[0] as usize].p, b.vertices[e.v[1] as usize].p);
                cands.push([(p.x + q.x) * 0.5, (p.y + q.y) * 0.5, (p.z + q.z) * 0.5]);
            }
        }
        for c in cands {
            if let Some((px, py)) = view.project_f64(c) {
                let d = libm::hypot(px - x, py - y);
                if d <= SNAP_PX && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, c));
                }
            }
        }
    }
    if let Some((_, c)) = best {
        return Some(c);
    }
    let (p, _) = view.hit(&body.model, x, y)?;
    Some([p.x as f64, p.y as f64, p.z as f64])
}
