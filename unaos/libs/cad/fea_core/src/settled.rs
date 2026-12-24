// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: SAFETY-OTHER-CORNER (LEDGER SR1589): THE ONE RULE for every place where the
//! stress does not settle as the mesh is refined, wherever the highest stress happens to be.
//!
//! WHY. A keyed shaft's highest stress is at its shoulder, so the screen said "the part does not yield" and nothing of the
//! keyway's sharp corners, whose true stress in a linear study has no bound (Williams 1952). Measured on the L bracket: the
//! corner's peak 40.5, 58.1, 68.3 MPa at h 5, 2.5, 1.25; outside half the wall 34.2, 34.1, 34.1. The same bracket rounded
//! r 3 reads 55: what is read away from a corner is not the rounded part's figure, and the words say so.
//!
//! 1. PLACES, by the body's geometry ([`Place`]): every body edge between two faces whose interior angle passes 180 +
//!    [`INSIDE_CORNER_DEG`] degrees, from the two surfaces' own normals (a fillet and a hole's wall have none; a chamfered
//!    inside corner keeps two); every edge of a bond between unlike materials (crate::bonded). ALWAYS named.
//! 2. HELD faces and points (the elements that touch one, today's `on_support`, and the zone round its rim; a roller only where
//!    its rim is singular): named only when
//!    the stress left out there passes the peak that is read; else they change nothing and are not said.
//! 3. LEFT OUT: the elements holding a node within R of a place, R = [`ZONE`] x the smaller of the body's wall (2 V / S) and
//!    the narrowest width of the two faces meeting there: millimetres of the part, the same on every mesh. The peak, the
//!    factor of safety and the recovered peak are read on the rest.
//! 4. NO VERDICT ([`Settled::silent`]) where the places left out carry more than [`MOST_LOADED`] of the strain energy, where
//!    nothing is left, or where the peak that is read still has a patch gap over [`MOST_GAP`] (its face named: the mesh is
//!    too coarse there; geometry did not say why).
//!    And where a body grows (warmed, or a bolt let go) with nothing to hold it back (FEA-WARM-SHARE SR1907): what it reads is rounding.
//! The factor and its "away from ..." are one phrase ([`Settled::away_words`]): no caller has the number alone in words.
//! A study with no place named has no [`Settled`]: every figure and word of it is as it was.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use geom_core::Vec3;
use material_core::MaterialError;
use volmesh_core::{Id, VolMesh};

use crate::FeaError;
use crate::peak::{Check, INSIDE_CORNER_DEG, PeakTrust, Singular};
use crate::result::{self, Safety, StudyResult, Worst};
use crate::study::{Study, Support, active};

/// How far from a place the stress is left out, as a share of the smaller of the body's wall and the narrower face there.
/// MEASURED: the L bracket (2.39 mm of a 4.78 mm wall: 34.2, 34.1, 34.1 MPa on three meshes, where one element's width gives
/// 34.2, 38.7, 38.2), a bond's edge (tests/bonded_edge.rs: half the wall settles, a quarter climbs 4.4 % a step).
pub const ZONE: f64 = 0.5;
/// The share of the strain energy past which the places left out carry too much of the load for a verdict on the rest.
pub const MOST_LOADED: f64 = 0.5;
/// The patch gap past which the peak that is read is itself not settled. MEASURED: settled peaks read 0.1 to 10 %, peaks at
/// a sharp corner 16 to 29 % (sr1589.md).
pub const MOST_GAP: f64 = 0.20;

/// The change from the coarser mesh under which the figure read is still, whatever its rate (what is left out goes by whole
/// elements, so the figure moves a little either way as they shift). MEASURED on the bracket: 34.24 and 34.02 MPa (0.6 %) with
/// an observed rate of 0.32, which `peak::GROWS_P` alone calls growing; at a sharp corner a step is 15 % and more.
pub const STILL: f64 = 0.01;

/// What a place is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A sharp inside edge of `degrees` (the largest interior angle along it).
    Corner { degrees: f64 },
    /// The edge of a bond between unlike materials.
    Bond,
    /// The rim of a contact (SR1634): what presses ends there, and an unlike or a gripping partner's stress has no bound.
    Contact,
    /// The rim of a held face, or a held point (no face).
    Held,
}

/// A place whose stress does not settle: one kind on one pair of faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub kind: Kind,
    /// The body faces that meet there (a held face first; empty for a held point).
    pub faces: Vec<Id>,
    /// Its edges, corner to corner (a held point twice itself).
    pub edges: Vec<(Vec3, Vec3)>,
    /// How far from it the stress is left out (mm).
    pub radius: f64,
    /// The highest von Mises stress in the elements left out there: grows with the mesh, kept for the record.
    pub highest: f64,
}

/// What bonds of the assembly a body is in add ([`crate::bonded`]): empty for a body alone.
#[derive(Clone, Debug, Default)]
pub(crate) struct Bonds {
    /// Every glued face (an inside corner between two of them is filled), and those glued to an unlike material.
    pub glued: Vec<Id>,
    pub unlike: Vec<Id>,
    /// Those of `unlike` that touch without being glued.
    pub touch: Vec<Id>,
    /// Sharp inside edges the assembly makes where no one body has one: (its two corner nodes, degrees, its faces).
    pub corners: Vec<([u32; 2], f64, Vec<Id>)>,
}

/// The study's figures away from the places that do not settle.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    /// The places NAMED: corners, bonds, then the held ones whose stress passes the peak.
    pub places: Vec<Place>,
    /// Per node: in an element left out.
    pub skip: Vec<bool>,
    pub worst: Worst,
    pub safety: Result<Safety, MaterialError>,
    recovered_worst: Worst,
    recovered_safety: Result<Safety, MaterialError>,
    /// The share of the body's volume and of its strain energy left out.
    pub left_out: f64,
    pub loaded_out: f64,
    /// The patch gap at `worst`.
    pub gap: f64,
    /// The faces `worst` is on (none inside the body): what the gap rule names.
    pub at_faces: Vec<Id>,
    /// FEA-WARM-SHARE (SR1907): the body grows and holds no stress.
    pub free: Option<Free>,
}

/// FEA-WARM-SHARE (SR1907): what a body that holds no stress does freely.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Free {
    /// It is warmer or colder than it was made.
    Warm,
    /// It is a bolt, tightened, that nothing pulls on.
    Bolt,
}

/// Why no verdict is given on what is left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Silent {
    Free(Free),
    Nothing,
    Loaded,
    Gap,
}

/// One edge of the body's boundary between two faces: its corner nodes, the two faces (as the triangles come) and the
/// interior angle there (degrees).
pub(crate) struct Edge {
    pub nodes: [u32; 2],
    pub faces: [Id; 2],
    pub degrees: f64,
}

/// Every mesh edge where two different faces of the body meet, its angle from the two SURFACES' normals at its mid node.
pub(crate) fn body_edges(m: &VolMesh) -> Vec<Edge> {
    let x = |i: u32| m.nodes[i as usize];
    let mut on: BTreeMap<(u32, u32), Vec<(usize, usize)>> = BTreeMap::new();
    for (t, b) in m.boundary.iter().enumerate() {
        for k in 0..3 {
            let (p, q) = (b.nodes[k], b.nodes[(k + 1) % 3]);
            on.entry((p.min(q), p.max(q))).or_default().push((t, k));
        }
    }
    let normal = |t: usize, mid: Vec3| -> Option<Vec3> {
        let f = m.body.faces.iter().find(|f| f.id == m.boundary[t].face)?;
        let (u, v) = f.surface.uv_raw(mid);
        f.surface.normal(u, v).ok().map(|n| if f.reversed { -n } else { n })
    };
    let mut out = Vec::new();
    for (&(p, q), ts) in &on {
        let [(ta, ka), (tb, kb)] = ts[..] else { continue };
        let (a, b) = (&m.boundary[ta], &m.boundary[tb]);
        if a.face == b.face {
            continue;
        }
        let mid = x(a.nodes[3 + ka]);
        let (Some(na), Some(nb)) = (normal(ta, mid), normal(tb, mid)) else { continue };
        let turn = libm::acos(na.dot(nb).clamp(-1.0, 1.0)).to_degrees();
        let convex = (x(b.nodes[(kb + 2) % 3]) - mid).dot(na) < 0.0;
        out.push(Edge { nodes: [p, q], faces: [a.face, b.face], degrees: if convex { 180.0 - turn } else { 180.0 + turn } });
    }
    out
}

/// The body's edges by its geometry: each pair of faces that meet and the largest interior angle where they do (degrees):
/// what rule 1 reads, for a caller that shows it before a study is run.
pub fn body_places(m: &VolMesh) -> Vec<([Id; 2], f64)> {
    let mut out: BTreeMap<[Id; 2], f64> = BTreeMap::new();
    for e in body_edges(m) {
        let [f, g] = e.faces;
        let d = out.entry(if f <= g { [f, g] } else { [g, f] }).or_insert(0.0);
        *d = d.max(e.degrees);
    }
    out.into_iter().collect()
}

/// A body's wall: twice its volume over its surface (a plate's thickness, half a long square bar's side).
pub(crate) fn wall_of(m: &VolMesh, volume: f64) -> f64 {
    let x = |i: u32| m.nodes[i as usize];
    let area: f64 = m.boundary.iter().map(|b| 0.5 * (x(b.nodes[1]) - x(b.nodes[0])).cross(x(b.nodes[2]) - x(b.nodes[0])).mag()).sum();
    2.0 * volume / area
}

fn distance(x: Vec3, p: Vec3, q: Vec3) -> f64 {
    let d = q - p;
    let l = d.mag_sq();
    let t = if l > 0.0 { ((x - p).dot(d) / l).clamp(0.0, 1.0) } else { 0.0 };
    x.dist(p + d * t)
}

/// THE RULE on `r`, `s`'s own static result (T10): None when no place is named and the peak has settled.
pub fn settle(s: &Study, r: &StudyResult) -> Result<Option<Settled>, FeaError> {
    let fr = crate::support::frames(s, &active(s)?)?;
    settle_in(s, r, &Bonds::default(), &crate::thermal::Warm::of(s)?, &|i| fr.singular_suspect(i))
}

/// `hard`: the node is held as SR1335's flag reads it (a held face or point, a roller edge that is singular).
pub(crate) fn settle_in(s: &Study, r: &StudyResult, bonds: &Bonds, warm: &crate::thermal::Warm, hard: &dyn Fn(usize) -> bool) -> Result<Option<Settled>, FeaError> {
    let a = active(s)?;
    let m = s.mesh;
    let x = |i: u32| m.nodes[i as usize];
    let vm = &r.nodal_von_mises;
    let n = vm.len();
    let edges = body_edges(m);
    let wall = wall_of(m, r.volume);
    let mut widths: BTreeMap<Id, f64> = BTreeMap::new();
    let mut radius = |faces: &[Id]| {
        let narrow = faces.iter().map(|f| *widths.entry(*f).or_insert_with(|| crate::coarse::width(m, *f, s.tol.lin))).fold(f64::INFINITY, f64::min);
        ZONE * wall.min(narrow)
    };
    let mut places: Vec<Place> = Vec::new();
    let mut add = |kind: Kind, faces: Vec<Id>, e: (Vec3, Vec3)| {
        let same = |p: &&mut Place| core::mem::discriminant(&p.kind) == core::mem::discriminant(&kind) && p.faces == faces;
        match places.iter_mut().find(same) {
            Some(p) => {
                p.edges.push(e);
                if let (Kind::Corner { degrees: old }, Kind::Corner { degrees }) = (&mut p.kind, kind) {
                    *old = old.max(degrees);
                }
            }
            None => {
                let radius = radius(&faces);
                places.push(Place { kind, faces, edges: vec![e], radius, highest: 0.0 });
            }
        }
    };
    let sharp = 180.0 + INSIDE_CORNER_DEG;
    let (mut held, mut rolled): (Vec<Id>, Vec<Id>) = Default::default();
    for (si, sup) in s.supports.iter().enumerate() {
        if let Some(f) = sup.face() {
            let whole = matches!(sup, Support::Fixed { .. } | Support::Moved { .. });
            if whole { &mut held } else { &mut rolled }.push(s.face_id(f, "support", si)?);
        }
    }
    for e in &edges {
        let [f, g] = e.faces;
        let seg = (x(e.nodes[0]), x(e.nodes[1]));
        let pair = |a: Id, b: Id| if a <= b { vec![a, b] } else { vec![b, a] };
        let (uf, ug) = (bonds.unlike.contains(&f), bonds.unlike.contains(&g));
        if (uf || ug) && !(uf && ug && (e.degrees - 180.0).abs() <= INSIDE_CORNER_DEG) {
            let kind = if bonds.touch.contains(&f) || bonds.touch.contains(&g) { Kind::Contact } else { Kind::Bond };
            add(kind, pair(f, g), seg);
        } else if e.degrees > sharp && !(bonds.glued.contains(&f) && bonds.glued.contains(&g)) {
            add(Kind::Corner { degrees: e.degrees }, pair(f, g), seg);
        }
        match (held.contains(&f), held.contains(&g)) {
            (true, false) => add(Kind::Held, vec![f, g], seg),
            (false, true) => add(Kind::Held, vec![g, f], seg),
            // A roller holds only its singular rim, not its face.
            (false, false) if e.nodes.iter().all(|&i| hard(i as usize)) => match (rolled.contains(&f), rolled.contains(&g)) {
                (true, false) => add(Kind::Held, vec![f, g], seg),
                (false, true) => add(Kind::Held, vec![g, f], seg),
                _ => {}
            },
            _ => {}
        }
    }
    for (e, degrees, faces) in &bonds.corners {
        add(Kind::Corner { degrees: *degrees }, faces.clone(), (x(e[0]), x(e[1])));
    }
    for sup in &s.supports {
        if let Support::Point { at, .. } | Support::PointMoved { at, .. } = sup {
            add(Kind::Held, Vec::new(), (*at, *at));
        }
    }
    // The elements left out by each place; a held face's or point's are also those that touch it.
    let zone = |p: &Place| -> Vec<bool> {
        let mut near = vec![false; n];
        let (mut lo, mut hi) = (Vec3::splat(f64::INFINITY), Vec3::splat(f64::NEG_INFINITY));
        for &(a, b) in &p.edges {
            for q in [a, b] {
                lo = Vec3::new(lo.x.min(q.x), lo.y.min(q.y), lo.z.min(q.z));
                hi = Vec3::new(hi.x.max(q.x), hi.y.max(q.y), hi.z.max(q.z));
            }
        }
        let g = p.radius;
        for (i, q) in m.nodes.iter().enumerate().take(n) {
            let boxed = q.x >= lo.x - g && q.x <= hi.x + g && q.y >= lo.y - g && q.y <= hi.y + g && q.z >= lo.z - g && q.z <= hi.z + g;
            near[i] = boxed && p.edges.iter().any(|&(a, b)| distance(*q, a, b) <= g);
        }
        if let (Kind::Held, Some(f)) = (p.kind, p.faces.first().filter(|f| held.contains(f))) {
            for b in m.boundary.iter().filter(|b| b.face == *f) {
                b.nodes.iter().for_each(|&i| near[i as usize] = true);
            }
        }
        result::suspect_of(&a, &|i| near[i])
    };
    let zones: Vec<Vec<bool>> = places.iter().map(&zone).collect();
    let join = |keep: &dyn Fn(usize) -> bool| -> Vec<bool> { (0..n).map(|i| zones.iter().enumerate().any(|(k, z)| keep(k) && z[i])).collect() };
    // Every one of these is in a place above; the flag stays true to its word where one is not named.
    let suspect = result::suspect_of(&a, hard);
    let all = join(&|_| true);
    let peak = result::worst_of(&a, &r.nodal_stress, vm, &suspect, Some(&all));
    let first = |skip: &[bool]| (0..n).filter(|&i| !skip[i]).map(|i| crate::stress::principal(&r.nodal_stress[i]).values[0]).fold(f64::NEG_INFINITY, f64::max);
    let tension = first(&all);
    let most = |z: &[bool]| (0..n).filter(|&i| z[i]).map(|i| vm[i]).fold(0.0, f64::max);
    for (p, z) in places.iter_mut().zip(&zones) {
        p.highest = most(z);
    }
    let any = all.iter().any(|&k| !k);
    let brittle = matches!(&r.safety, Ok(x) if x.criterion == crate::Criterion::MaxPrincipal);
    let named: Vec<bool> = places
        .iter()
        .zip(&zones)
        .map(|(p, z)| p.kind != Kind::Held || !any || p.highest > peak.von_mises || brittle && first(&z.iter().map(|k| !k).collect::<Vec<_>>()) > tension)
        .collect();
    let skip = join(&|k| named[k]);
    let worst = result::worst_of(&a, &r.nodal_stress, vm, &suspect, Some(&skip));
    let recalled = r.safety.as_ref().is_ok_and(|x| x.recalled);
    let any = skip.iter().any(|&k| !k);
    let safe = |f: &[[f64; 6]], v: &[f64], w: &Worst| {
        let mut x = result::safety_of(s, &a, f, v, &suspect, w, Some(&skip), recalled);
        if let Ok(y) = &mut x {
            y.factor = y.factor.filter(|_| any);
        }
        x
    };
    let safety = safe(&r.nodal_stress, vm, &worst);
    let est = &r.estimate;
    let recovered_worst = result::worst_of(&a, &est.recovered, &est.recovered_von_mises, &suspect, Some(&skip));
    let recovered_safety = safe(&est.recovered, &est.recovered_von_mises, &recovered_worst);
    // The volume and the strain energy left out: each element's ½ σ : (ε - ε_th) over its own Gauss points.
    let mut dense: Vec<(f64, f64)> = vec![(0.0, 0.0); a.elements()];
    // The Gauss list is element by element, each in its rule's order: (the element, its rule, the next point).
    let mut at = (usize::MAX, &crate::quad::TET1, 0usize);
    for (e, g) in &r.gauss {
        let e = *e as usize;
        if at.0 != e {
            at = (e, crate::element::stiffness_rule(a.order, &a.coords(e), s.tol), 0);
        }
        let th = warm.strain(e, crate::element::xi_of(&at.1.points[at.2].0));
        at.2 += 1;
        let d = &mut dense[e];
        d.0 += 0.5 * (0..6).map(|k| g.stress[k] * (g.strain[k] - th[k])).sum::<f64>();
        d.1 += 1.0;
    }
    // An element is left out when none of its nodes is read.
    let (mut vol, mut load, mut whole) = (0.0f64, 0.0f64, 0.0f64);
    for (e, d) in dense.iter().enumerate() {
        let v = crate::element::volume(a.order, &a.coords(e), e, s.tol)?;
        let w = v * d.0 / d.1.max(1.0);
        whole += w;
        if a.cell(e).iter().all(|&i| skip[i]) {
            vol += v;
            load += w;
        }
    }
    let k = r.order.nodes();
    let mut gap = 0.0f64;
    for t in m.tets.iter().filter(|t| t[..k].contains(&(worst.node as u32))) {
        for &j in &t[..k] {
            gap = gap.max((est.recovered_von_mises[j as usize] - vm[j as usize]).abs());
        }
    }
    let gap = gap / worst.von_mises.abs().max(f64::MIN_POSITIVE);
    let mut keep = named.iter();
    places.retain(|_| *keep.next().unwrap_or(&false));
    let free = est.relative.is_none().then_some(if warm.tightened() { Free::Bolt } else { Free::Warm });
    if free.is_some() {
        places.clear(); // none is stressed
    }
    if places.is_empty() && !(gap > MOST_GAP) && free.is_none() {
        return Ok(None);
    }
    places.sort_by_key(|p| match p.kind {
        Kind::Corner { .. } => 0,
        Kind::Bond => 1,
        Kind::Contact => 2,
        Kind::Held => 3,
    });
    let mut at_faces: Vec<Id> = m.boundary.iter().filter(|b| b.nodes.contains(&(worst.node as u32))).map(|b| b.face).collect();
    at_faces.sort();
    at_faces.dedup();
    Ok(Some(Settled { places, skip, worst, safety, recovered_worst, recovered_safety, left_out: vol / r.volume, loaded_out: if whole > 0.0 { load / whole } else { 0.0 }, gap, at_faces, free }))
}

/// The fewest faces (greedily) that between them hold every pair.
fn cover(pairs: &[&[Id]]) -> Vec<Id> {
    let mut left: Vec<&[Id]> = pairs.iter().copied().filter(|p| !p.is_empty()).collect();
    let mut out = Vec::new();
    while !left.is_empty() {
        let mut count: BTreeMap<Id, usize> = BTreeMap::new();
        left.iter().flat_map(|p| p.iter()).for_each(|f| *count.entry(*f).or_default() += 1);
        let best = count.iter().fold((Id(0), 0), |b, (f, c)| if *c > b.1 { (*f, *c) } else { b }).0;
        left.retain(|p| !p.contains(&best));
        out.push(best);
    }
    out
}

fn list(xs: &[String]) -> String {
    match xs {
        [] => String::new(),
        [a] => a.clone(),
        [a @ .., z] => format!("{} and {z}", a.join(", ")),
    }
}

impl Settled {
    /// `r` with its peaks and factors read on what is left (what `peak_trust` and a drawing read); its Gauss points left out.
    pub fn result(&self, r: &StudyResult) -> StudyResult {
        let mut x = StudyResult { gauss: Vec::new(), ..r.clone() };
        self.apply(&mut x);
        x
    }

    /// `peak_trust`'s statement of the figure read, less a growth said of a change under [`STILL`].
    pub fn trusted(&self, mut t: PeakTrust) -> PeakTrust {
        if matches!((&t.singular, &t.check), (Some(Singular::Grows { .. }), Check::Done { changed, .. }) if *changed < STILL) {
            t.singular = None;
        }
        t
    }

    pub(crate) fn apply(&self, r: &mut StudyResult) {
        r.worst = self.worst;
        r.safety = self.safety.clone();
        r.estimate.recovered_worst = self.recovered_worst;
        r.estimate.recovered_safety = self.recovered_safety.clone();
        r.estimate.peak_gap = (self.recovered_worst.von_mises - self.worst.von_mises) / self.worst.von_mises;
    }

    fn of(&self, kind: Kind) -> Vec<&[Id]> {
        self.places.iter().filter(|p| core::mem::discriminant(&p.kind) == core::mem::discriminant(&kind)).map(|p| &p.faces[..]).collect()
    }

    /// Whether a sharp inside corner is among the places.
    pub fn has_corner(&self) -> bool {
        self.places.iter().any(|p| matches!(p.kind, Kind::Corner { .. }))
    }

    /// Why no verdict is given on what is left, if none is.
    pub fn silent(&self) -> Option<Silent> {
        if let Some(f) = self.free {
            Some(Silent::Free(f))
        } else if self.skip.iter().all(|&k| k) {
            Some(Silent::Nothing)
        } else if self.loaded_out > MOST_LOADED {
            Some(Silent::Loaded)
        } else if self.gap > MOST_GAP {
            Some(Silent::Gap)
        } else {
            None
        }
    }

    /// EVERY place, in words, each face by `face`: "the sharp inside corners at A, B and C, the edge of the bond on D and the
    /// held face E"; None when no place is named (the gap rule alone).
    pub fn places_words(&self, face: &dyn Fn(Id) -> String) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        let corners = self.of(Kind::Corner { degrees: 0.0 });
        let edges: usize = corners.len();
        if edges > 0 {
            let at: Vec<String> = cover(&corners).into_iter().map(face).collect();
            // One pair of faces is one corner, and both its faces find it.
            parts.push(match corners[..] {
                [[a, b]] => format!("the sharp inside corner between {} and {}", face(*a), face(*b)),
                _ => format!("the sharp inside corners at {}", list(&at)),
            });
        }
        let bonds = self.of(Kind::Bond);
        if !bonds.is_empty() {
            parts.push(format!("the edge of the bond on {}", list(&cover(&bonds).into_iter().map(face).collect::<Vec<_>>())));
        }
        let rims = self.of(Kind::Contact);
        if !rims.is_empty() {
            parts.push(format!("the rim of the contact on {}", list(&cover(&rims).into_iter().map(face).collect::<Vec<_>>())));
        }
        let held = self.of(Kind::Held);
        let mut faces: Vec<Id> = held.iter().filter_map(|p| p.first().copied()).collect();
        faces.dedup();
        if !faces.is_empty() {
            parts.push(format!("the held {} {}", if faces.len() > 1 { "faces" } else { "face" }, list(&faces.into_iter().map(face).collect::<Vec<_>>())));
        }
        if held.iter().any(|p| p.is_empty()) {
            parts.push("the held points".to_string());
        }
        if parts.is_empty() { None } else { Some(list(&parts)) }
    }

    /// A figure read on what is left (the factor of safety, the peak) in words: "`f` away from <every place>", `f` as the
    /// caller prints it. The number is never handed out without its places.
    pub fn away_words(&self, f: &str, face: &dyn Fn(Id) -> String) -> String {
        match self.places_words(face) {
            Some(w) => format!("{f} away from {w}"),
            None => String::from(f),
        }
    }

    /// What the verdict adds after it: that nothing is said of the places, and that the rest is not the rounded part.
    pub fn after_words(&self) -> &'static str {
        if self.has_corner() {
            "no figure is given at the places named: round the corner and study again to get the part's figure (it can be higher than this one)"
        } else {
            "no figure is given at the places named"
        }
    }

    /// What was left out and how much of `who` it is.
    pub fn left_out_words(&self, who: &str) -> Option<String> {
        if self.places.is_empty() {
            return None;
        }
        let mm = |x: f64| format!("{}", libm::ceil(x * 100.0) / 100.0);
        let (lo, hi) = self.places.iter().fold((f64::INFINITY, 0.0f64), |(l, h), p| (l.min(p.radius), h.max(p.radius)));
        let within = if hi - lo < 0.01 { mm(hi) } else { format!("{} to {}", mm(lo), mm(hi)) };
        Some(format!(
            "left out: the elements that reach within {within} mm of those places ({} of {who}'s volume, {} of its strain energy); the stress there grows as the mesh is refined",
            crate::peak::percent(self.left_out, true),
            crate::peak::percent(self.loaded_out, true)
        ))
    }

    /// Why there is no verdict, in words; None when there is one.
    pub fn silent_words(&self, face: &dyn Fn(Id) -> String) -> Option<String> {
        let places = || self.places_words(face).unwrap_or_default();
        Some(match self.silent()? {
            Silent::Free(Free::Warm) => String::from("not given: it grows and shrinks freely with its warmth, nothing holds it back, and so it holds no stress to judge"),
            Silent::Free(Free::Bolt) => String::from("not given: it has come loose, nothing pulls on it any more, and so it holds no stress to judge"),
            Silent::Nothing => format!("not given: every element reaches one of the places where the stress does not settle ({}); use a finer mesh", places()),
            Silent::Loaded => format!(
                "not given: the elements left out near {} carry {} of the strain energy, over the {} past which the rest says too little (a finer mesh leaves out less)",
                places(),
                crate::peak::percent(self.loaded_out, true),
                crate::peak::percent(MOST_LOADED, false)
            ),
            Silent::Gap => {
                let at: Vec<String> = self.at_faces.iter().map(|f| face(*f)).collect();
                let at = if at.is_empty() { String::from("inside the body") } else { format!("at {}", list(&at)) };
                let away = self.places_words(face).map(|w| format!(", read away from {w},")).unwrap_or_default();
                format!(
                    "not given: the highest stress{away} is {at}, and it differs by {} from its own recovered value, over {}: the mesh is too coarse there",
                    crate::peak::percent(self.gap, false),
                    crate::peak::percent(MOST_GAP, false)
                )
            }
        })
    }
}
