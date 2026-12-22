//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core's cut cylinder face (CUT-CURVED, LEDGER SR1559): the region of a
//! cylinder face whose loops are not its uv rectangle (a keyway, a slot, a flat ending part way along a shaft).
//!
//! A cylinder face keeps `Face::uv` as the BOUNDING box of its region; the region is its loops. Every co-edge of a cut
//! face lies along the axis (a line: u constant) or around it (a coaxial circle: v constant), so in the unrolled plane
//! (u, v) each loop is a rectilinear polygon, and nothing about it needs a tolerance:
//! - [`Region::Box`] when every co-edge is a circle (a seamless band) or the face has no inner loop and every turn of
//!   its outer loop has one sign (a rectilinear loop turning one way only is a rectangle): the stored box itself, so
//!   every face built before SR1559 integrates, tessellates and classifies bit for bit as it did;
//! - otherwise [`Region::Cells`]: each loop unrolled by an exact walk (anchored at an arc's midpoint, whose angle is
//!   never the seam's, and advanced by each arc's own parameter span), then the u-slab decomposition: the slabs between
//!   consecutive distinct u values, in each the v-intervals by even-odd over the arcs across it. The cells are disjoint
//!   rectangles whose union is the region; mass.rs integrates each one exactly as it integrates a box.
//!
//! Refused by name: a loop that advances about the axis without closing (`WINDS`); a loop with no arc; an odd crossing
//! count (loops that do not bound a region). A cone, sphere or torus face is always its box (cut faces of those kinds
//! are not built: the boolean refuses them).

use crate::Refusal;
use crate::curve::Curve;
use crate::surface::Surface;
use crate::topo::{Brep, UvBox};
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::f64::consts::{PI, TAU};

/// The sentence for a cut whose region goes all the way round the axis with no seam to bound it.
pub const WINDS: &str = "a cut region that winds about the axis: the cut takes away a full ring of the cylinder face; \
                         cut it in two steps, or make the ring a separate revolve";

/// A curved face's region in its surface's (u, v).
#[derive(Clone, Debug, PartialEq)]
pub enum Region {
    /// The face is its uv rectangle.
    Box(UvBox),
    /// A cut cylinder face: disjoint uv rectangles whose union is the face.
    Cells(Vec<UvBox>),
}

impl Region {
    /// The rectangles, a box being one.
    pub fn cells(&self) -> Vec<UvBox> {
        match self {
            Region::Box(b) => alloc::vec![*b],
            Region::Cells(c) => c.clone(),
        }
    }
}

/// One co-edge of a cut face, unrolled: from (u_a, v_a) to (u_b, v_b); u_a == u_b on a line, v_a == v_b on an arc.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub ua: f64,
    pub va: f64,
    pub ub: f64,
    pub vb: f64,
}

fn arc_advance(cf_z_dot: f64, ta: f64, tb: f64) -> f64 {
    (tb - ta) * if cf_z_dot > 0.0 { 1.0 } else { -1.0 }
}

/// Whether face `fi` is a cylinder face cut by SR1559's road (its region is not its uv box).
pub fn is_cut(b: &Brep, fi: u32) -> bool {
    let f = &b.faces[fi as usize];
    let (Surface::Cylinder { f: fr, .. }, Some(_)) = (f.surface, f.uv) else { return false };
    let mut all_circles = true;
    for lp in b.face_loops(fi) {
        for &ce in &b.loops[lp as usize].coedges {
            match b.edges[b.coedges[ce as usize].edge as usize].curve {
                Curve::Circle { .. } => {}
                Curve::Line { .. } => all_circles = false,
                _ => return false,
            }
        }
    }
    if all_circles {
        return false;
    }
    if !f.inner.is_empty() {
        return true;
    }
    // The outer loop's directions in (u, v), each a unit step; a turn is the cross of consecutive steps.
    let mut dirs: Vec<(f64, f64)> = Vec::new();
    for &ce in &b.loops[f.outer as usize].coedges {
        let e = &b.edges[b.coedges[ce as usize].edge as usize];
        let (ta, tb) = b.coedge_range(ce);
        let d = match e.curve {
            Curve::Line { .. } => {
                let dv = (e.curve.point(tb) - e.curve.point(ta)).dot(fr.z);
                (0.0, if dv > 0.0 { 1.0 } else { -1.0 })
            }
            Curve::Circle { f: cf, .. } => {
                let adv = arc_advance(cf.z.dot(fr.z), ta, tb);
                (if adv > 0.0 { 1.0 } else { -1.0 }, 0.0)
            }
            _ => return false,
        };
        dirs.push(d);
    }
    let n = dirs.len();
    let (mut left, mut right) = (false, false);
    for i in 0..n {
        let (a, c) = (dirs[i], dirs[(i + 1) % n]);
        let t = a.0 * c.1 - a.1 * c.0;
        if t > 0.0 {
            left = true;
        } else if t < 0.0 {
            right = true;
        }
    }
    left && right
}

/// The loops of a cut cylinder face unrolled into its (u, v), u in its box's frame (module doc).
pub fn unrolled(b: &Brep, fi: u32) -> Result<Vec<Vec<Piece>>, Refusal> {
    let f = &b.faces[fi as usize];
    let (Surface::Cylinder { f: fr, .. }, Some(uv)) = (f.surface, f.uv) else {
        return Err(Refusal::Unsupported("trimmed curved face"));
    };
    let mut out = Vec::new();
    for lp in b.face_loops(fi) {
        let ces = &b.loops[lp as usize].coedges;
        // Per co-edge: (is arc, u advance, v at start, v at end, the u of an arc's midpoint, its start vertex's angle).
        let mut info: Vec<(bool, f64, f64, f64, f64, f64)> = Vec::with_capacity(ces.len());
        for &ce in ces {
            let e = &b.edges[b.coedges[ce as usize].edge as usize];
            let (ta, tb) = b.coedge_range(ce);
            let z = |t: f64| (e.curve.point(t) - fr.o).dot(fr.z);
            let (vs, _) = b.coedge_ends(ce);
            let (sx, sy, _) = fr.local(b.vertices[vs as usize].p);
            let ang = libm::atan2(sy, sx);
            match e.curve {
                Curve::Line { .. } => info.push((false, 0.0, z(ta), z(tb), 0.0, ang)),
                Curve::Circle { f: cf, .. } => {
                    let v = (cf.o - fr.o).dot(fr.z);
                    let (x, y, _) = fr.local(e.curve.point((ta + tb) * 0.5));
                    let mut um = libm::atan2(y, x);
                    while um < uv.u0 {
                        um += TAU;
                    }
                    while um >= uv.u0 + TAU {
                        um -= TAU;
                    }
                    info.push((true, arc_advance(cf.z.dot(fr.z), ta, tb), v, v, um, ang));
                }
                _ => return Err(Refusal::Unsupported("trimmed curved face")),
            }
        }
        let Some(j) = info.iter().position(|x| x.0) else {
            return Err(Refusal::BadRef { what: "cut cylinder loop with no arc" });
        };
        let total: f64 = info.iter().map(|x| x.1).sum();
        if libm::fabs(total) > PI {
            return Err(Refusal::Unsupported(WINDS));
        }
        let n = info.len();
        let mut row = alloc::vec![Piece { ua: 0.0, va: 0.0, ub: 0.0, vb: 0.0 }; n];
        // One u per generator, exactly: a line's u is its start vertex's angle at the turn nearest the accumulated
        // walk (which only picks the turn); a line after a line keeps it; an arc's ends are its neighbouring lines' u,
        // or a vertex's own angle between two arcs. The walk starts at a line after an arc, so the loop closes on the
        // value it started from (an accumulated walk drifts by rounding, and two vertices of one generator differ in
        // their last bits: either would open a sliver slab with an odd crossing count).
        let near = |ang: f64, at: f64| ang + TAU * libm::round((at - ang) / TAU);
        let mut approx = alloc::vec![0.0; n];
        let mut u = info[j].4 - info[j].1 * 0.5;
        for k in 0..n {
            let i = (j + k) % n;
            approx[i] = u;
            u += info[i].1;
        }
        let s0 = (0..n).find(|&i| !info[i].0 && info[(i + n - 1) % n].0).unwrap_or(j);
        let mut su = alloc::vec![0.0; n];
        for k in 0..n {
            let i = (s0 + k) % n;
            let prev = (i + n - 1) % n;
            su[i] = if k > 0 && !info[prev].0 { su[prev] } else { near(info[i].5, approx[i]) };
        }
        for i in 0..n {
            let (arc, _, va, vb, _, _) = info[i];
            let ub = if arc { su[(i + 1) % n] } else { su[i] };
            row[i] = Piece { ua: su[i], va, ub, vb };
        }
        out.push(row);
    }
    Ok(out)
}

/// The u-slab decomposition of unrolled loops (module doc), in slab order then v.
pub fn cells_of(loops: &[Vec<Piece>]) -> Result<Vec<UvBox>, Refusal> {
    let mut us: Vec<f64> = loops.iter().flatten().flat_map(|p| [p.ua, p.ub]).collect();
    us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(Ordering::Equal));
    us.dedup();
    let mut cells = Vec::new();
    for w in us.windows(2) {
        let (a, c) = (w[0], w[1]);
        let um = (a + c) * 0.5;
        let mut vs: Vec<f64> = loops
            .iter()
            .flatten()
            .filter(|p| p.va == p.vb && p.ua.min(p.ub) < um && um < p.ua.max(p.ub))
            .map(|p| p.va)
            .collect();
        if vs.len() % 2 != 0 {
            return Err(Refusal::BadRef { what: "cut cylinder loops bound no region" });
        }
        vs.sort_by(|x, y| x.partial_cmp(y).unwrap_or(Ordering::Equal));
        for p in vs.chunks(2) {
            cells.push(UvBox { u0: a, u1: c, v0: p[0], v1: p[1] });
        }
    }
    Ok(cells)
}

/// The region of curved face `fi` (module doc); a face with no uv box is refused as before.
pub fn uv_region(b: &Brep, fi: u32) -> Result<Region, Refusal> {
    let uv = b.faces[fi as usize].uv.ok_or(Refusal::Unsupported("trimmed curved face"))?;
    if !is_cut(b, fi) {
        return Ok(Region::Box(uv));
    }
    Ok(Region::Cells(cells_of(&unrolled(b, fi)?)?))
}

/// The bounding box of unrolled loops.
pub fn bounds(loops: &[Vec<Piece>]) -> UvBox {
    let mut bx = UvBox { u0: f64::INFINITY, u1: f64::NEG_INFINITY, v0: f64::INFINITY, v1: f64::NEG_INFINITY };
    for p in loops.iter().flatten() {
        bx.u0 = bx.u0.min(p.ua.min(p.ub));
        bx.u1 = bx.u1.max(p.ua.max(p.ub));
        bx.v0 = bx.v0.min(p.va.min(p.vb));
        bx.v1 = bx.v1.max(p.va.max(p.vb));
    }
    bx
}

/// The distance, in millimetres on a cylinder of radius `r`, from (u, v) to an unrolled piece.
pub fn piece_dist(p: &Piece, r: f64, u: f64, v: f64) -> f64 {
    if p.ua == p.ub {
        let (lo, hi) = (p.va.min(p.vb), p.va.max(p.vb));
        let dv = if v < lo { lo - v } else if v > hi { v - hi } else { 0.0 };
        libm::hypot((u - p.ua) * r, dv)
    } else {
        let (lo, hi) = (p.ua.min(p.ub), p.ua.max(p.ub));
        let du = if u < lo { lo - u } else if u > hi { u - hi } else { 0.0 };
        libm::hypot(du * r, v - p.va)
    }
}
