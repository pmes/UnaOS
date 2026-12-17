//! The sweep: the 2D -> 3D map in brep_core's own frame convention, the layer count, and the prisms split into
//! tetrahedra by THE DIAGONAL RULE (see the crate doc), with axis nodes collapsed and a full revolve's seam closed.
//!
//! The map is the one thing this crate computes beside brep_core (whose sweep map is private to build.rs): extrude
//! `frame.at(x, y, 0) + dir_unit * length * s`; revolve the meridian frame of brep_core's `revolve_loops`
//! (rho along sigma * perp, z along the axis; a3 + rho (p3 cos th + q3 sin th) + d3 z). Every boundary node is
//! checked onto the replayed brep face's surface (tag.rs) and the map is held to brep_core's own vertices by
//! `tests/sweep.rs`, so a change of convention on either side refuses or reds by name.

use crate::profile::{Curve, Loops};
use crate::size::Field;
use crate::{ASPECT_LAYER, Entity, MAX_ARC_STEP, Refusal, Sweep, Tri2};
use alloc::vec;
use alloc::vec::Vec;
use brep_core::{Frame, OpKind};
use core::f64::consts::{FRAC_PI_2, PI, TAU};
use geom_core::{Arc2, Predicate, Tol, Vec2, Vec3, orient3d};
use sketch_core::Edge;

pub(crate) const AXIS: u32 = u32::MAX;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Map {
    Extrude { frame: Frame, d: Vec3, length: f64, reversed: bool },
    Revolve { a3: Vec3, p3: Vec3, q3: Vec3, d3: Vec3, axis_o: Vec2, ex: Vec2, ad: Vec2, alpha: f64, full: bool, reversed: bool },
}

impl Map {
    pub fn new(sweep: &Sweep, tol: Tol) -> Result<Map, Refusal> {
        match *sweep {
            Sweep::Extrude { frame, dir, length, .. } => {
                let d = dir.normalize().map_err(|_| Refusal::BadParam("extrude direction"))?;
                Ok(Map::Extrude { frame, d, length, reversed: d.dot(frame.z) < 0.0 })
            }
            Sweep::Revolve { profile, frame, axis_o, axis_d, angle } => {
                let ad = axis_d.normalize().map_err(|_| Refusal::BadParam("revolve axis"))?;
                let perp = Vec2::new(-ad.y, ad.x);
                // brep_core's side of the axis: the profile's farthest reach on each side (arcs at their extremes).
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                let f = |q: Vec2| (q - axis_o).dot(perp);
                for e in core::iter::once(&profile.outer).chain(profile.holes.iter()).flat_map(|l| l.edges.iter()) {
                    let (a, b) = (e.start(), e.end());
                    lo = lo.min(f(a)).min(f(b));
                    hi = hi.max(f(a)).max(f(b));
                    if let Edge::Arc { arc, .. } = e {
                        let th = libm::atan2(perp.y, perp.x);
                        let c = f(arc.centre);
                        // brep_core's own test (build.rs contains_angle) is exact: no tolerance.
                        let exact = Tol { lin: 0.0, ang: 0.0 };
                        let k: Arc2 = *arc;
                        if k.contains_angle(th, exact) {
                            hi = hi.max(c + arc.radius);
                        }
                        if k.contains_angle(th + PI, exact) {
                            lo = lo.min(c - arc.radius);
                        }
                    }
                }
                let sigma = if hi >= -lo { 1.0 } else { -1.0 };
                let ex = perp * sigma;
                let a3 = frame.at(axis_o.x, axis_o.y, 0.0);
                let d3 = (frame.x * ad.x + frame.y * ad.y).normalize().map_err(|_| Refusal::BadParam("revolve axis"))?;
                let p3 = ((frame.x * perp.x + frame.y * perp.y) * sigma).normalize().map_err(|_| Refusal::BadParam("revolve axis"))?;
                let q3 = d3.cross(p3);
                let full = angle >= TAU - tol.ang;
                let alpha = if full { TAU } else { angle };
                Ok(Map::Revolve { a3, p3, q3, d3, axis_o, ex, ad, alpha, full, reversed: ex.cross(ad) < 0.0 })
            }
        }
    }

    pub fn op(&self) -> OpKind {
        match self {
            Map::Extrude { .. } => OpKind::Extrude,
            Map::Revolve { .. } => OpKind::Revolve,
        }
    }

    /// Whether brep_core reverses the profile loops (so a side face's segment index j is named n - 1 - j).
    pub fn reversed(&self) -> bool {
        match self {
            Map::Extrude { reversed, .. } | Map::Revolve { reversed, .. } => *reversed,
        }
    }

    /// The meridian radius of a sketch point (revolve; 1 for an extrude, which has no axis).
    pub fn rho(&self, q: Vec2) -> f64 {
        match self {
            Map::Extrude { .. } => 1.0,
            Map::Revolve { axis_o, ex, .. } => (q - *axis_o).dot(*ex),
        }
    }

    /// Whether the revolve is a full turn (the seam closed).
    pub fn full(&self) -> bool {
        match self {
            Map::Extrude { .. } => false,
            Map::Revolve { full, .. } => *full,
        }
    }

    /// The point at sketch position `q` and sweep fraction `s` (0 the start, 1 the end).
    pub fn at(&self, q: Vec2, s: f64) -> Vec3 {
        match *self {
            Map::Extrude { frame, d, length, .. } => frame.at(q.x, q.y, 0.0) + d * (length * s),
            Map::Revolve { a3, p3, q3, d3, axis_o, ex, ad, alpha, .. } => {
                let rho = (q - axis_o).dot(ex);
                let z = (q - axis_o).dot(ad);
                let th = alpha * s;
                a3 + (p3 * libm::cos(th) + q3 * libm::sin(th)) * rho + d3 * z
            }
        }
    }

    /// The layer count at h: extrude ceil(length / h); revolve ceil(rho_max alpha / h), refusing MeshTooCoarse
    /// (Entity::Sweep) when a layer would span more than MAX_ARC_STEP of its circle.
    pub fn layers(&self, loops: &Loops, h: f64, tol: Tol) -> Result<u64, Refusal> {
        let n = match *self {
            Map::Extrude { length, .. } => libm::ceil(length / h).max(1.0),
            Map::Revolve { alpha, .. } => {
                let rmax = self.rmax(loops);
                let m = libm::ceil(rmax * alpha / h).max(1.0);
                if alpha / m > MAX_ARC_STEP + tol.ang {
                    let kmin = libm::ceil((alpha - tol.ang) / MAX_ARC_STEP).max(1.0);
                    return Err(Refusal::MeshTooCoarse { entity: Entity::Sweep, h, max_h: rmax * alpha / kmin });
                }
                m
            }
        };
        Ok(if n >= 1.8e19 { u64::MAX } else { n as u64 })
    }

    /// The profile's farthest meridian radius (segment ends, and an arc's centre radius plus its radius).
    fn rmax(&self, loops: &Loops) -> f64 {
        let mut rmax: f64 = 0.0;
        for s in loops.iter().flatten() {
            rmax = rmax.max(self.rho(s.start())).max(self.rho(s.end()));
            if let Curve::Arc { c, r, .. } = s.curve {
                rmax = rmax.max(self.rho(c) + r);
            }
        }
        rmax
    }

    /// VUGVOLGRADED (SR1336): the layer count under a size field. Every 2D node keeps the SAME layers (the diagonal
    /// rule conforms two prisms' shared quad only when both columns carry one layer partition; a per-column grading
    /// would need transition elements). The count is the largest of: the uniform rule at the far field (`layers`;
    /// for a revolve with `per_quarter_turn` n its MeshTooCoarse is replaced by the curvature count ceil(alpha /
    /// (pi / 2) x n), so no layer spans more than a quarter turn / n); and ceil(max over `pts` of span(q) /
    /// (ASPECT_LAYER x h(q))), span the length (extrude) or rho(q) alpha (revolve): no prism taller than
    /// ASPECT_LAYER x the size at its column.
    pub fn layers_sized(&self, loops: &Loops, field: &Field, pts: &[Vec2], tol: Tol) -> Result<u64, Refusal> {
        let base = match (*self, field.quarter) {
            (Map::Revolve { alpha, .. }, Some(n)) => {
                let m = libm::ceil(self.rmax(loops) * alpha / field.h_far).max(1.0);
                let q = libm::ceil(alpha / FRAC_PI_2 * n as f64);
                let v = m.max(q);
                if v >= 1.8e19 { u64::MAX } else { v as u64 }
            }
            _ => self.layers(loops, field.h_far, tol)?,
        };
        let mut worst: f64 = 0.0;
        for &q in pts {
            let span = match *self {
                Map::Extrude { length, .. } => length,
                Map::Revolve { alpha, .. } => self.rho(q).max(0.0) * alpha,
            };
            worst = worst.max(span / (ASPECT_LAYER * field.at(q)));
        }
        let a = libm::ceil(worst);
        let a = if a >= 1.8e19 { u64::MAX } else { a as u64 };
        Ok(base.max(a))
    }
}

/// The corner mesh: positions, each node's (2D node, layer) (layer AXIS for an axis node), the tetrahedra (positive
/// by exact orient3d) and the prism layer each came from.
pub(crate) struct Built {
    pub nodes: Vec<Vec3>,
    pub info: Vec<(u32, u32)>,
    pub tets: Vec<[u32; 4]>,
    pub tet_layer: Vec<u32>,
    /// The number of prism layers.
    pub nl: u32,
    /// The last layer index (nl), or AXIS when the revolve is full (no end cap).
    pub top: u32,
}

/// The sign of the volume (x1 - x0) . ((x2 - x0) x (x3 - x0)): it is minus Shewchuk's orient3d(x0, x1, x2, x3).
pub(crate) fn vol_sign(a: Vec3, b: Vec3, c: Vec3, d: Vec3) -> Result<i8, Refusal> {
    match orient3d(a, b, c, d) {
        Predicate::Positive => Ok(-1),
        Predicate::Negative => Ok(1),
        Predicate::Zero => Ok(0),
        Predicate::Uncertain(_) => Err(Refusal::Undecidable),
    }
}

pub(crate) fn build(plane: &Tri2, map: &Map, layers: u64, tol: Tol) -> Result<Built, Refusal> {
    let nl = u32::try_from(layers).map_err(|_| Refusal::BadParam("layers"))?;
    let full = map.full();
    let np = plane.nodes.len();
    let revolve = matches!(map, Map::Revolve { .. });
    let axis: Vec<bool> = plane.nodes.iter().map(|&q| revolve && map.rho(q) <= tol.lin).collect();
    let node_layers = if full { nl } else { nl + 1 };
    let mut table = vec![0u32; node_layers as usize * np];
    let mut nodes = Vec::new();
    let mut info = Vec::new();
    for k in 0..node_layers {
        for p in 0..np {
            let id = if axis[p] && k > 0 {
                table[p]
            } else {
                let q = plane.nodes[p];
                let pos = if axis[p] {
                    let q0 = match *map {
                        Map::Revolve { axis_o, ad, .. } => axis_o + ad * (q - axis_o).dot(ad),
                        Map::Extrude { .. } => q,
                    };
                    map.at(q0, 0.0)
                } else {
                    map.at(q, k as f64 / nl as f64)
                };
                nodes.push(pos);
                info.push((p as u32, if axis[p] { AXIS } else { k }));
                (nodes.len() - 1) as u32
            };
            table[k as usize * np + p] = id;
        }
    }
    let id = |p: u32, k: u32| -> u32 {
        let kk = if full { k % nl } else { k };
        table[kk as usize * np + p as usize]
    };
    let mut tets = Vec::new();
    let mut tet_layer = Vec::new();
    for tri in &plane.tris {
        let mut s = *tri;
        s.sort_unstable();
        let [i, j, l] = s;
        for k in 0..nl {
            let k1 = k + 1;
            let cand = [
                [id(i, k), id(j, k), id(l, k), id(l, k1)],
                [id(i, k), id(j, k), id(j, k1), id(l, k1)],
                [id(i, k), id(i, k1), id(j, k1), id(l, k1)],
            ];
            for mut t in cand {
                if t[0] == t[1] || t[0] == t[2] || t[0] == t[3] || t[1] == t[2] || t[1] == t[3] || t[2] == t[3] {
                    continue;
                }
                let x = |n: u32| nodes[n as usize];
                match vol_sign(x(t[0]), x(t[1]), x(t[2]), x(t[3]))? {
                    1 => {}
                    -1 => t.swap(0, 1),
                    _ => return Err(Refusal::ElementInverted { element: tets.len() as u32 }),
                }
                tets.push(t);
                tet_layer.push(k);
            }
        }
    }
    Ok(Built { nodes, info, tets, tet_layer, nl, top: if full { AXIS } else { nl } })
}
