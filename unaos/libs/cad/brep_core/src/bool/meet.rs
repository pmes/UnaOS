//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean, how an edge meets a surface and another edge (steps 2 and 3), and a
//! point's place on an edge's curve (moved unchanged out of src/bool/mod.rs by VUGPARTS, LEDGER SR1750: the file was near its cap).

use super::near::clear_of;
use super::*;

/// How a curve meets a surface.
pub(super) enum Meet {
    /// The curve lies on the surface.
    On,
    /// Curve parameters, each with `true` when the touch is tangent.
    At(Vec<(f64, bool)>),
    /// CUT-CROSS (SR1562): no closed form: the caller asks near.rs whether the edge stays clear of the face.
    Open,
}

/// Edge curve x surface in closed form: line / plane, line / cylinder, circle / plane, and circle / cylinder through
/// `surface::intersect` (the circle read as the cylinder of its own axis).
pub(super) fn curve_surface(c: &Curve, s: &Surface, tol: Tol) -> Result<Meet, Refusal> {
    let told = |m: Option<Option<Vec<(f64, bool)>>>| Ok(m.map_or(Meet::Open, |m| m.map_or(Meet::On, Meet::At)));
    match (c, s) {
        // CUT-TORUS (SR1721): torcut.rs answers for a rounding, and for an edge on one.
        (Curve::Torus(k), _) => told(crate::torcut::meets(k, s, tol)?),
        // SPOKE (SR1755): spoke.rs for an edge where a round cut meets a ring squarely.
        (Curve::Spoke(k), _) => told(crate::spoke::meets(k, s, tol)?),
        (Curve::Lean(k), _) => Ok(if crate::lean::lies_on(k, s, tol) { Meet::On } else { Meet::Open }), // SLANTED-ROUND (SR1813)
        (_, Surface::Torus { .. }) => told(crate::torcut::pierces(c, s, tol)?),
        // VUGBREPSWAP (SR492): geom_core's `line_plane` (the edge's `dir` is unit, so its `t` is the curve parameter).
        (Curve::Line { o, dir }, Surface::Plane { f }) => {
            Ok(match line_plane(&Line::new(*o, *dir)?, &Plane::from_point_normal(f.o, f.z)?, tol) {
                LinePlane::Point { t, .. } => Meet::At(vec![(t, false)]),
                LinePlane::Parallel => Meet::At(Vec::new()),
                LinePlane::InPlane => Meet::On,
            })
        }
        // VUGQUADRIC (SR1325): line / cylinder and circle / plane are geom_core's closed forms (moved there).
        (Curve::Line { o, dir }, Surface::Cylinder { f, r }) => {
            Ok(match line_cylinder(&Line { point: *o, dir: *dir }, &axis_cylinder(f, *r), tol) {
                LineCylinder::Miss => Meet::At(Vec::new()),
                LineCylinder::On => Meet::On,
                LineCylinder::Tangent(t) => Meet::At(vec![(t, true)]),
                LineCylinder::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Plane { f }) => {
            Ok(match circle_plane(cf.o, cf.x, cf.y, *r, &Plane { normal: f.z, d: f.z.dot(f.o) }, tol) {
                CirclePlane::On => Meet::On,
                CirclePlane::Miss => Meet::At(Vec::new()),
                CirclePlane::Tangent(t) => Meet::At(vec![(t, true)]),
                CirclePlane::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Cylinder { .. }) => {
            if let Some(at) = near::upright(cf, *r, s, tol)? {
                return Ok(Meet::At(at));
            }
            // SLANTED-EDGE (SR1811): a cylinder that leans, by the bracketed wave: a slanted hole across a shaft's end edge, a collar's rim
            // across a slanted mouth (SR1727).
            if let Surface::Cylinder { f, r: hole } = s {
                if cf.z.cross(f.z).mag() > tol.ang {
                    return Ok(Meet::At(near::ring_in(cf, *r, f, *hole, tol)));
                }
            }
            let own = Surface::Cylinder { f: *cf, r: *r };
            // VUGBREPSWAP (SR492): each generator's foot on the circle's plane is geom_core's `line_plane`.
            let cp = Plane::from_point_normal(cf.o, cf.z)?;
            Ok(match intersect(&own, s, tol)? {
                Intersection::Coincident => Meet::On,
                Intersection::Curves(ls) => {
                    let tangent = ls.len() == 1;
                    let mut v = Vec::new();
                    for l in ls {
                        if let Curve::Line { o, dir } = l {
                            if let LinePlane::Point { p, .. } = line_plane(&Line::new(o, dir)?, &cp, tol) {
                                let (x, y, _) = cf.local(p);
                                v.push((libm::atan2(y, x), tangent));
                            }
                        }
                    }
                    Meet::At(v)
                }
                _ => Meet::At(Vec::new()),
            })
        }
        // CUT-BALL-FACE (SR1930): a line against a ball is geom_core's; a circle meets it where it meets the circle its own flat cuts from the ball.
        (Curve::Line { o, dir }, Surface::Sphere { .. }) => {
            let rev = s.revolution().ok_or(Refusal::BadRef { what: "a ball with no radius" })?;
            Ok(match line_revolution(&Line::new(*o, *dir)?, &rev, tol) {
                LineRevolution::On => Meet::On,
                LineRevolution::Hits(h) => Meet::At(h),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Sphere { .. }) => Ok(match intersect(&Surface::Plane { f: *cf }, s, tol)? {
            Intersection::Curves(cs) => {
                let Some(Curve::Circle { f: g, r: q }) = cs.first() else { return Ok(Meet::Open) };
                let (x, y, _) = cf.local(g.o);
                let ang = |q: Vec2| libm::atan2(q.y, q.x);
                match circle_circle2(&Circle2::new(Vec2::new(0.0, 0.0), *r)?, &Circle2::new(Vec2::new(x, y), *q)?, tol) {
                    CircleCircle::Coincident => Meet::On,
                    CircleCircle::Two(p, q) => Meet::At(vec![(ang(p), false), (ang(q), false)]),
                    CircleCircle::Tangent(p) => Meet::At(vec![(ang(p), true)]),
                    _ => Meet::At(Vec::new()),
                }
            }
            // Its flat only touches the ball: a circle through that place touches it there.
            Intersection::Point(p) if curve_dist(c, p) <= tol.lin => Meet::At(vec![(curve_param(c, p), true)]),
            _ => Meet::At(Vec::new()),
        }),
        // CUT-CONE (SR1627): a line against a cone is geom_core's (its double cone: a hit on the other nappe is outside every
        // face); a circle square to the cone's axis is two circles; a flat's section holds or meets another flat in closed form.
        (Curve::Line { o, dir }, Surface::Cone { .. }) => {
            let rev = s.revolution().ok_or(Refusal::Unsupported("a cone of zero slope"))?;
            Ok(match line_revolution(&Line::new(*o, *dir)?, &rev, tol) {
                LineRevolution::On => Meet::On,
                LineRevolution::Hits(h) => Meet::At(h),
            })
        }
        (Curve::Circle { f: cf, r }, Surface::Cone { f, r0, k }) if cf.z.cross(f.z).mag() <= tol.ang => {
            let (x, y, v) = f.local(cf.o);
            let there = r0 + k * v;
            if there <= tol.lin {
                return Ok(Meet::Open);
            }
            let own = Circle2::new(Vec2::new(0.0, 0.0), *r)?;
            let c = f.o + f.z * v;
            let (cx, cy, _) = cf.local(c);
            let ang = |q: Vec2| libm::atan2(q.y, q.x);
            Ok(match circle_circle2(&own, &Circle2::new(Vec2::new(cx, cy), there)?, tol) {
                CircleCircle::Coincident => Meet::On,
                CircleCircle::Two(p, q) => Meet::At(vec![(ang(p), false), (ang(q), false)]),
                CircleCircle::Tangent(p) => Meet::At(vec![(ang(p), true)]),
                _ if libm::hypot(x, y) <= tol.lin && libm::fabs(there - r) <= tol.lin => Meet::On,
                _ => Meet::At(Vec::new()),
            })
        }
        // HALF-ROUND-KEY (SR1936): one that leans to it.
        (Curve::Circle { f: cf, r }, Surface::Cone { f, r0, k }) => Ok(Meet::At(near::ring_on_cone(cf, *r, f, *r0, *k, tol))),
        (Curve::Conic(c), Surface::Plane { f }) => Ok(c.meets(f, tol).map_or(Meet::On, Meet::At)),
        // Where its radius is the cylinder's (a bore reamed out through a keyed chamfer).
        (Curve::Conic(k), Surface::Cylinder { f, r }) if k.f.z.cross(f.z).mag() <= tol.ang && libm::hypot(f.local(k.f.o).0, f.local(k.f.o).1) <= tol.lin => {
            let least = k.nearest();
            Ok(if libm::fabs(least - r) <= tol.lin {
                Meet::At(vec![(k.tips()[0], true)])
            } else {
                match k.within(*r) {
                    Some((lo, hi)) if hi - lo < TAU => Meet::At(vec![(lo, false), (hi, false)]),
                    _ => Meet::At(Vec::new()),
                }
            })
        }
        (Curve::Conic(k), Surface::Cone { .. }) => {
            let (lo, hi) = k.domain();
            let (m, w) = ((lo + hi) * 0.5, (hi - lo) * 0.25);
            let on = (0..9).all(|i| s.distance(k.point(m + w * (i as f64 - 4.0) / 4.0)) <= tol.lin);
            Ok(if on { Meet::On } else { Meet::Open })
        }
        // COLLAR-OVER-CUT (SR1726): an edge that lies on the cylinder, and a flat square to the wall across it.
        (Curve::CylCyl(k), Surface::Cylinder { .. }) if { let (lo, hi) = k.open().unwrap_or((0.0, TAU)); (0..9).all(|i| s.distance(c.point(lo + (hi - lo) * i as f64 / 9.0)) <= tol.lin) } => Ok(Meet::On),
        (Curve::CylCyl(x), Surface::Plane { f }) => Ok(near::mouth_at(x, f, tol)?.map_or(Meet::Open, Meet::At)),
        (Curve::CylCyl(_) | Curve::Conic(_) | Curve::ConeCyl(_), _) | (_, Surface::Cone { .. }) => Ok(Meet::Open),
        // CUT-SLOPE (SR1626): a flat meets an ellipse as it does a circle (its half-axes for the radius); a cylinder either holds the
        // whole of it (two of their sections meet in at most eight points) or the edge must be shown to stay clear.
        (Curve::Ellipse { f: cf, a, b }, Surface::Plane { f }) => {
            Ok(match circle_plane(cf.o, cf.x * *a, cf.y * *b, 1.0, &Plane { normal: f.z, d: f.z.dot(f.o) }, tol) {
                CirclePlane::On => Meet::On,
                CirclePlane::Miss => Meet::At(Vec::new()),
                CirclePlane::Tangent(t) => Meet::At(vec![(t, true)]),
                CirclePlane::Two(t0, t1) => Meet::At(vec![(t0, false), (t1, false)]),
            })
        }
        // EQUAL-ROUNDS (SR1816): or it meets it where the bracketed wave says.
        (Curve::Ellipse { f: cf, a, b }, _) => {
            let on = (0..9).all(|i| s.distance(c.point(TAU * i as f64 / 9.0)) <= tol.lin);
            Ok(match s {
                _ if on => Meet::On,
                Surface::Cylinder { f, r } => Meet::At(near::oval_in(cf, *a, *b, f, *r, tol)),
                _ => Meet::Open,
            })
        }
        _ => Err(Refusal::Unsupported("an ellipse or NURBS edge, or an edge against a cone, sphere or torus face")),
    }
}

/// BALL-FACE-POLE (SR1933): how a line or a circle meets a ball, answered as torcut.rs `pierces` answers of a ring.
pub(crate) fn on_ball(c: &Curve, s: &Surface, tol: Tol) -> Result<Option<Option<Vec<(f64, bool)>>>, Refusal> {
    Ok(match c {
        Curve::Line { .. } | Curve::Circle { .. } => match curve_surface(c, s, tol)? {
            Meet::On => Some(None),
            Meet::At(ts) => Some(Some(ts)),
            Meet::Open => None,
        },
        _ => None,
    })
}

pub(super) fn wrap(a: f64) -> f64 {
    let r = libm::fmod(a, TAU);
    if r < 0.0 { r + TAU } else { r }
}

/// LINE-IN-FLAT (LEDGER SR1996): whether edge curve `c` lies in a flat that round face `face` only touches, along an edge of its own (the wall of a drafted web, and the
/// rounding of its foot). They meet on that line alone, where the round's edge does, and step 2 has found that.
fn touches_flat(c: &Curve, face: &Face, tol: Tol) -> bool {
    let (Surface::Cylinder { f, r }, Some(uv)) = (face.surface, face.uv) else { return false };
    let flat = match c {
        Curve::Conic(k) => k.p,
        Curve::Ellipse { f, .. } => *f,
        _ => return false,
    };
    let off = (flat.o - f.o).dot(flat.z);
    let foot = f.o + flat.z * off;
    let (x, y, _) = f.local(foot);
    let u = libm::atan2(y, x);
    let at = |v: f64| libm::fabs(libm::remainder(u - v, TAU)) <= tol.lin / r;
    let long = uv.v1 - uv.v0;
    libm::fabs(libm::fabs(off) - r) + libm::fabs(flat.z.dot(f.z)) * long <= tol.lin && (at(uv.u0) || at(uv.u1))
}

/// The parameters strictly inside edge `ei` (of operand `k`) where it crosses face `fo` of the other operand, each with `true` where it only
/// touches it (WIDE-BOSS, SR1757: the caller says which touch it takes).
/// `split` holds the points already splitting the edge (step 2): a crossing there is owned by step 2. An edge lying
/// on the face's surface gives none (SR1337: its pieces inside the face are imprints, step 4).
#[allow(clippy::too_many_arguments)]
pub(super) fn edge_meets(
    src: &Brep,
    ei: usize,
    k: usize,
    oth: &Brep,
    fo: usize,
    g: &FaceGeo,
    fbox: &Bx,
    split: &[Vec3],
    tol: Tol,
) -> Result<Vec<(f64, bool)>, Refusal> {
    let e = &src.edges[ei];
    let face = &oth.faces[fo];
    let mut out = Vec::new();
    let meet = curve_surface(&e.curve, &face.surface, tol)?;
    // SPOKE (SR1755): a rounding's own seam through a hole square to it.
    let meet = match meet {
        Meet::Open => near::seam_in(src, ei, &face.surface, tol).map_or(Meet::Open, Meet::At),
        m => m,
    };
    if let Meet::Open = meet {
        if touches_flat(&e.curve, face, tol) {
            return Ok(out);
        }
        let why = match (&face.surface, &e.curve) {
            (Surface::Sphere { .. }, _) => BALL_NEAR,
            (_, Curve::Torus(k)) if k.major == 0.0 => BALL_NEAR, // BALL-FACE-POLE (SR1933): a scallop's edge on a ball
            (_, Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_)) | (Surface::Torus { .. }, _) => near::RING_NEAR, // CUT-TORUS (SR1721)
            (_, Curve::ConeCyl(_)) => TAPER_NEAR,
            (Surface::Cone { .. }, _) => ON_CONE,
            (_, Curve::Ellipse { .. }) => SLOPE_NEAR,
            (_, Curve::Conic(_)) => CONE_NEAR,
            _ => CROSS_NEAR,
        };
        return if clear_of(&e.curve, e.t0, e.t1, &face.surface, fbox, tol) { Ok(out) } else { Err(Refusal::Unsupported(why)) };
    }
    if let Meet::At(ts) = meet {
        let (p0, p1) = (src.vertices[e.v[0] as usize].p, src.vertices[e.v[1] as usize].p);
        for (t, tangent) in ts {
            let t = match e.curve {
                Curve::Line { .. } => t,
                _ => e.t0 + wrap(t - e.t0),
            };
            if !(t > e.t0 && t < e.t1) {
                continue;
            }
            let p = e.curve.point(t);
            if p.dist(p0) <= tol.lin || p.dist(p1) <= tol.lin {
                continue; // a vertex: its contacts are the vertex snap, the vertex-on-edge split or a section end
            }
            if split.iter().any(|q| q.dist(p) <= tol.lin) {
                continue; // split at step 2 (a vertex of the other operand, or an edge / edge crossing)
            }
            match in_face(g, p, tol)? {
                Where::Outside => {}
                Where::Boundary => return Err(contact("edge meets edge", k, e.id, face.id)),
                Where::Inside => {
                    out.push((t, tangent));
                }
            }
        }
    }
    Ok(out)
}

pub(crate) fn curve_dist(c: &Curve, p: Vec3) -> f64 {
    match c {
        Curve::Line { o, dir } => {
            let d = p - *o;
            (d - *dir * d.dot(*dir)).mag()
        }
        Curve::Circle { f, r } => {
            let (x, y, z) = f.local(p);
            libm::hypot(libm::hypot(x, y) - *r, z)
        }
        Curve::CylCyl(c) => c.dist(p),
        Curve::Conic(c) => c.dist(p),
        Curve::ConeCyl(c) => c.dist(p),
        Curve::Torus(c) => c.dist(p),
        Curve::Spoke(c) => c.dist(p),
        Curve::Lean(c) => c.dist(p),
        Curve::Ellipse { f, a, b } => Oval { f: *f, a: *a, b: *b }.dist(p),
        Curve::Nurbs(_) => f64::INFINITY,
    }
}

pub(super) fn curve_param(c: &Curve, p: Vec3) -> f64 {
    match c {
        Curve::Line { o, dir } => (p - *o).dot(*dir),
        Curve::Circle { f, .. } => {
            let (x, y, _) = f.local(p);
            wrap(libm::atan2(y, x))
        }
        Curve::CylCyl(c) => c.param(p),
        Curve::Conic(c) => c.param(p),
        Curve::ConeCyl(c) => c.param(p),
        Curve::Torus(c) => c.param(p),
        Curve::Spoke(c) => c.param(p),
        Curve::Lean(c) => c.param(p),
        Curve::Ellipse { f, a, b } => Oval { f: *f, a: *a, b: *b }.param(p),
        Curve::Nurbs(_) => 0.0,
    }
}

/// The parameter of a point on an edge's curve, in the edge's own range (a circle's angle unwrapped from t0).
pub(super) fn edge_param(c: &Curve, t0: f64, p: Vec3) -> f64 {
    match c {
        Curve::Circle { .. } | Curve::CylCyl(_) | Curve::Ellipse { .. } | Curve::Conic(_) | Curve::ConeCyl(_) | Curve::Torus(_) | Curve::Spoke(_) | Curve::Lean(_) => t0 + wrap(curve_param(c, p) - t0),
        _ => curve_param(c, p),
    }
}

pub(super) fn param_tol(c: &Curve, tol: Tol) -> f64 {
    match c {
        Curve::Circle { r, .. } => tol.lin / *r,
        Curve::CylCyl(c) => tol.lin / c.r,
        Curve::ConeCyl(c) => tol.lin / c.r,
        Curve::Spoke(c) => tol.lin / c.r,
        Curve::Lean(c) => tol.lin / c.r,
        Curve::Ellipse { a, b, .. } => tol.lin / a.min(*b),
        _ => tol.lin,
    }
}

pub(super) fn by_first(x: &(f64, u32), y: &(f64, u32)) -> Ordering {
    x.0.partial_cmp(&y.0).unwrap_or(Ordering::Equal)
}

/// A point on a circle frame's circle within Tol.
pub(super) fn on_circle(f: &Frame, r: f64, p: Vec3, tol: Tol) -> bool {
    let (x, y, z) = f.local(p);
    libm::fabs(z) <= tol.lin && libm::fabs(libm::hypot(x, y) - r) <= tol.lin
}

/// A line (o, dir) against a circle: the meeting points, each with `true` when the touch is tangent.
pub(super) fn line_circle3(o: Vec3, dir: Vec3, cf: &Frame, r: f64, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    let pl = Plane::from_point_normal(cf.o, cf.z)?;
    Ok(match line_plane(&Line::new(o, dir)?, &pl, tol) {
        LinePlane::Point { p, .. } => {
            if on_circle(cf, r, p, tol) {
                vec![(p, false)]
            } else {
                Vec::new()
            }
        }
        LinePlane::Parallel => Vec::new(),
        LinePlane::InPlane => {
            let (x, y, _) = cf.local(o);
            let l2 = Line2::new(Vec2::new(x, y), Vec2::new(dir.dot(cf.x), dir.dot(cf.y)))?;
            let at = |q: Vec2| cf.at(q.x, q.y, 0.0);
            match line_circle2(&l2, &Circle2::new(Vec2::new(0.0, 0.0), r)?, tol) {
                LineCircle::Miss => Vec::new(),
                LineCircle::Tangent(q) => vec![(at(q), true)],
                LineCircle::Two(p, q) => vec![(at(p), false), (at(q), false)],
            }
        }
    })
}

/// Two circles: the meeting points, each with `true` when the touch is tangent (coincident circles: none).
pub(super) fn circle_circle3(f1: &Frame, r1: f64, f2: &Frame, r2: f64, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    if f1.z.cross(f2.z).mag() <= tol.ang && libm::fabs((f2.o - f1.o).dot(f1.z)) <= tol.lin {
        let (x, y, _) = f1.local(f2.o);
        let at = |q: Vec2| f1.at(q.x, q.y, 0.0);
        let (k1, k2) = (Circle2::new(Vec2::new(0.0, 0.0), r1)?, Circle2::new(Vec2::new(x, y), r2)?);
        return Ok(match circle_circle2(&k1, &k2, tol) {
            CircleCircle::Two(p, q) => vec![(at(p), false), (at(q), false)],
            CircleCircle::Tangent(p) => vec![(at(p), true)],
            _ => Vec::new(),
        });
    }
    let c1 = Curve::Circle { f: *f1, r: r1 };
    let pl = Plane { normal: f2.z, d: f2.z.dot(f2.o) };
    let ts = match circle_plane(f1.o, f1.x, f1.y, r1, &pl, tol) {
        CirclePlane::Two(a, b) => vec![(a, false), (b, false)],
        CirclePlane::Tangent(a) => vec![(a, true)],
        _ => Vec::new(),
    };
    Ok(ts.into_iter().map(|(t, tg)| (c1.point(t), tg)).filter(|(p, _)| on_circle(f2, r2, *p, tol)).collect())
}

/// Where two edge curves cross (lines and circles, a circle and a cut wall's edge, a line and a conic; any other curve kind: none. CUT-CROSS SR1562: a cross section's edge that
/// meets an edge of the other body comes within Tol of a face that edge borders, and step 3 refuses it there).
pub(super) fn edge_cross(c1: &Curve, c2: &Curve, tol: Tol) -> Result<Vec<(Vec3, bool)>, Refusal> {
    match (c1, c2) {
        (Curve::Line { o: o1, dir: d1 }, Curve::Line { o: o2, dir: d2 }) => {
            if d1.cross(*d2).mag() <= tol.ang {
                return Ok(Vec::new());
            }
            // The closest points of the two lines (unit directions).
            let w = *o1 - *o2;
            let (b, d, e) = (d1.dot(*d2), d1.dot(w), d2.dot(w));
            let den = 1.0 - b * b;
            let (s, t) = ((b * e - d) / den, (e - b * d) / den);
            let (p1, p2) = (*o1 + *d1 * s, *o2 + *d2 * t);
            Ok(if p1.dist(p2) <= tol.lin { vec![(p1, false)] } else { Vec::new() })
        }
        (Curve::Line { o, dir }, Curve::Circle { f, r }) | (Curve::Circle { f, r }, Curve::Line { o, dir }) => {
            line_circle3(*o, *dir, f, *r, tol)
        }
        (Curve::Circle { f: f1, r: r1 }, Curve::Circle { f: f2, r: r2 }) => circle_circle3(f1, *r1, f2, *r2, tol),
        // COLLAR-OVER-CUT (SR1726): a collar's seam, and its rim, across the edge of the cut in the wall it lies on.
        (l @ Curve::Line { .. }, e @ (Curve::Ellipse { .. } | Curve::CylCyl(_))) | (e @ (Curve::Ellipse { .. } | Curve::CylCyl(_)), l @ Curve::Line { .. }) => near::along_wall(l, e, tol),
        (Curve::Circle { f, r }, e @ (Curve::Ellipse { .. } | Curve::CylCyl(_))) | (e @ (Curve::Ellipse { .. } | Curve::CylCyl(_)), Curve::Circle { f, r }) => {
            let Meet::At(ts) = curve_surface(e, &Surface::Plane { f: *f }, tol)? else { return Ok(Vec::new()) };
            Ok(ts.into_iter().map(|(t, touch)| (e.point(t), touch)).filter(|p| on_circle(f, *r, p.0, tol)).collect())
        }
        // LINE-IN-FLAT (SR1996): a rounding's edge along a leaning flat, and that flat's edge on a cone: where the line meets the cone.
        (l @ Curve::Line { .. }, e @ Curve::Conic(k)) | (e @ Curve::Conic(k), l @ Curve::Line { .. }) => {
            let Meet::At(ts) = curve_surface(l, &Surface::Cone { f: k.f, r0: k.r0, k: k.k }, tol)? else { return Ok(Vec::new()) };
            Ok(ts.into_iter().map(|(t, touch)| (l.point(t), touch)).filter(|p| curve_dist(e, p.0) <= tol.lin).collect())
        }
        _ => Ok(Vec::new()),
    }
}
