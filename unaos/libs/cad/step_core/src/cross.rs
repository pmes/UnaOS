//! CHARTER: Vug (CODEX §2, 3D) — shared-core: step_core's cylinder / cylinder section (CUT-CROSS, LEDGER SR1562): the edge of
//! a cross hole or of a round keyway end, out and back.
//!
//! AP214 has no such curve. It has INTERSECTION_CURVE: a 3D curve and the two surfaces it is the intersection of. So the
//! edge is written as one: a cubic B-spline through the exact curve (its points and its tangents, one cubic per step of
//! t, the step halved until the deviation is at most a tenth of Tol.lin) for a reader that has only splines, and both
//! CYLINDRICAL_SURFACEs, from which the section is exact. The largest deviation measured stands in the entity's name.
//! Read back, the curve is the surfaces' own section again and the spline only says which of the two branches, and which
//! way it runs; a spline that is not on it within Tol.lin is refused, and so is any other pair of surfaces, by name.

use crate::Refusal;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use brep_core::{ConeCyl, Curve, CylCyl, Frame, Intersection, Lean, NurbsCurve, Spoke, Surface, Tol, TorusCut, Vec3, intersect};

/// The spline's points per cubic at which its deviation is measured.
const PROBES: usize = 8;

fn hermite(c: &dyn Fn(f64) -> (Vec3, Vec3, Vec3), t0: f64, t1: f64, n: usize) -> Result<NurbsCurve, brep_core::Refusal> {
    let at = |i: usize| if i == n { t1 } else { t0 + (t1 - t0) * i as f64 / n as f64 };
    let (mut ctrl, mut knots) = (alloc::vec![c(t0).0], alloc::vec![t0; 4]);
    for i in 0..n {
        let (a, b) = (at(i), at(i + 1));
        let ((p, dp, _), (q, dq, _)) = (c(a), c(b));
        let h = (b - a) / 3.0;
        ctrl.extend([p + dp * h, q - dq * h]);
        if i + 1 < n {
            knots.extend([b; 2]);
        }
    }
    ctrl.push(c(t1).0);
    knots.extend([t1; 4]);
    let w = alloc::vec![1.0; ctrl.len()];
    NurbsCurve::new(3, knots, ctrl, w)
}

/// The spline over [t0, t1] and the largest distance measured from it to the exact curve at the same parameter.
pub(crate) fn spline(c: &CylCyl, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    // HALF-ROUND-KEY (SR1935): an open stretch as often as its own pieces.
    let n = if c.open().is_some() { c.pieces(t0, t1).len() * 4 } else { libm::ceil((t1 - t0) / c.piece() * 4.0).max(1.0) as usize };
    follow(&|t| c.eval(t), t0, t1, n, tol).map_err(|what| Refusal::Unwritable { what })
}

/// THE spline through a curve given by its point and tangent: `n` cubics, doubled until they follow it (module doc).
pub(crate) fn follow(c: &dyn Fn(f64) -> (Vec3, Vec3, Vec3), t0: f64, t1: f64, mut n: usize, tol: Tol) -> Result<(NurbsCurve, f64), &'static str> {
    loop {
        let s = hermite(c, t0, t1, n).map_err(|_| "a section edge")?;
        let m = n * PROBES;
        let off = (1..m).map(|i| t0 + (t1 - t0) * i as f64 / m as f64).map(|t| s.point(t).dist(c(t).0)).fold(0.0, f64::max);
        if off <= tol.lin * 0.1 {
            return Ok((s, off));
        }
        if n > 1 << 12 {
            return Err("a section edge no spline of 4096 cubics follows to a tenth of the tolerance");
        }
        n *= 2;
    }
}

/// The entity's name: what it is and the spline's measured deviation.
pub(crate) fn label(off: f64) -> String {
    format!("section of two cylinders; the spline is within {off:.1e} mm of it")
}

/// CONE-CYL (SR1665): the same of a cylinder's section of a cone.
pub(crate) fn taper_spline(c: &ConeCyl, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    let n = if c.span.is_some() { c.pieces(t0, t1).len() * 4 } else { libm::ceil((t1 - t0) / c.piece() * 4.0).max(1.0) as usize }; // HALF-ROUND-KEY (SR1936)
    follow(&|t| c.eval(t), t0, t1, n, tol).map_err(|what| Refusal::Unwritable { what })
}

pub(crate) fn taper_label(off: f64) -> String {
    format!("section of a cylinder and a cone; the spline is within {off:.1e} mm of it")
}

/// The exact section a cylinder and a cone have along `pts`, or what is wrong with it.
fn taper(pts: &[Vec3], s: &[Surface; 2], tol: Tol) -> Result<Curve, String> {
    let cs = match intersect(&s[0], &s[1], tol) {
        Ok(Intersection::Curves(cs)) => cs,
        Ok(_) => return Err(String::from("INTERSECTION_CURVE of a cylinder and a cone that do not cross")),
        // HALF-ROUND-KEY (SR1936): a disc set into a taper.
        Err(e) => match s {
            [Surface::Cylinder { f, r }, Surface::Cone { f: g, r0, k }] | [Surface::Cone { f: g, r0, k }, Surface::Cylinder { f, r }] if !brep_core::conewalk::sided(f, *r, g, *r0, *k).is_empty() => {
                brep_core::conewalk::sided(f, *r, g, *r0, *k).into_iter().map(|c| Curve::ConeCyl(Box::new(c))).collect()
            }
            _ => return Err(format!("INTERSECTION_CURVE of a cylinder and a cone: {e:?}")),
        },
    };
    let off = |c: &ConeCyl| pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
    let best = cs
        .into_iter()
        .filter_map(|c| match c {
            Curve::ConeCyl(c) => Some((off(&c), *c)),
            _ => None,
        })
        .fold(None, |m: Option<(f64, ConeCyl)>, x| if m.is_some_and(|m| m.0 <= x.0) { m } else { Some(x) });
    match best {
        Some((off, c)) if off <= tol.lin => {
            let along = (pts[1] - pts[0]).dot(c.eval(c.param(pts[0])).1) > 0.0;
            Ok(Curve::ConeCyl(Box::new(if along { c } else { c.turned() })))
        }
        Some((off, _)) => Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its cylinder and cone's section")),
        None => Err(String::from("INTERSECTION_CURVE of a cylinder and a cone about one axis")),
    }
}

/// CUT-TORUS (SR1722): the same of a flat's, or a parallel round cut's, section of a torus.
pub(crate) fn ring_spline(c: &TorusCut, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    let n = c.pieces(t0, t1).len() * 4;
    let at = |t: f64| {
        let (p, d) = c.eval(t);
        (p, d, Vec3::ZERO)
    };
    follow(&at, t0, t1, n, tol).map_err(|what| Refusal::Unwritable { what })
}

pub(crate) fn ring_label(off: f64) -> String {
    format!("section of a torus; the spline is within {off:.1e} mm of it")
}

/// BALL-FACE-POLE (SR1933): the same of a round cut beside a ball's middle.
pub(crate) fn ball_label(off: f64) -> String {
    format!("section of a ball and a cylinder; the spline is within {off:.1e} mm of it")
}

/// SPOKE (SR1755): the same of a square round cut's section of a torus.
pub(crate) fn spoke_spline(c: &Spoke, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    let n = libm::ceil((t1 - t0) / c.piece() * 4.0).max(1.0) as usize;
    follow(&|t| c.eval(t), t0, t1, n, tol).map_err(|what| Refusal::Unwritable { what })
}

/// The exact section a torus and a cylinder square to its axis have along `pts`, or what is wrong with it: on the side of the tube the points
/// lie on.
fn spoke(pts: &[Vec3], cs: &dyn Fn([bool; 2]) -> Result<Vec<Curve>, brep_core::Refusal>, g: &Frame, major: f64, tol: Tol) -> Result<Curve, String> {
    let (x, y, _) = g.local(pts[0]);
    let outer = libm::hypot(x, y) > major;
    let cs = cs([outer, !outer]).map_err(|e| format!("INTERSECTION_CURVE of a torus: {}", e.words()))?;
    let mut best: Option<(f64, Spoke)> = None;
    for c in cs {
        let Curve::Spoke(c) = c else { continue };
        let off = pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
        if best.map_or(true, |b| off < b.0) {
            best = Some((off, *c));
        }
    }
    match best {
        Some((off, c)) if off <= tol.lin => {
            let along = (pts[1] - pts[0]).dot(c.eval(c.param(pts[0])).1) > 0.0;
            Ok(Curve::Spoke(Box::new(if along { c } else { c.turned() })))
        }
        Some((off, _)) => Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its torus's section")),
        None => Err(String::from("INTERSECTION_CURVE of a torus and a surface that do not cross")),
    }
}

/// SLANTED-ROUND (SR1813): the same of a slanted round cut's section of a torus.
pub(crate) fn lean_spline(c: &Lean, t0: f64, t1: f64, tol: Tol) -> Result<(NurbsCurve, f64), Refusal> {
    follow(&|t| c.eval(t), t0, t1, c.pieces(t0, t1).len() * 4, tol).map_err(|what| Refusal::Unwritable { what })
}

/// The exact section a torus and a cylinder that leans to its axis have along `pts`, or what is wrong with it.
fn lean(pts: &[Vec3], s: &[Surface; 2], tol: Tol) -> Result<Curve, String> {
    let Some(c) = Lean::through(&s[0], &s[1], pts) else { return Err(String::from("INTERSECTION_CURVE of a torus and a cylinder that has no such section")) };
    let off = pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
    if !(off <= tol.lin) {
        return Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its torus's section"));
    }
    let along = (pts[1] - pts[0]).dot(c.eval(c.param(pts[0])).1) > 0.0;
    Ok(Curve::Lean(Box::new(if along { c } else { c.turned() })))
}

/// The exact section a torus and a flat or a cylinder have along `pts`, or what is wrong with it.
fn ring(pts: &[Vec3], s: &[Surface; 2], tol: Tol) -> Result<Curve, String> {
    if brep_core::lean::leans(&s[0], &s[1], tol) {
        return lean(pts, s, tol);
    }
    let square = |sides| brep_core::square_cuts(&s[0], &s[1], sides, tol);
    if let (Some(_), [Surface::Torus { f, major, .. }, _] | [_, Surface::Torus { f, major, .. }]) = (square([false; 2]), s) {
        return spoke(pts, &|sides| square(sides).unwrap_or(Ok(Vec::new())), f, *major, tol);
    }
    let cs = match intersect(&s[0], &s[1], tol) {
        Ok(Intersection::Curves(cs)) => cs,
        Ok(_) => return Err(String::from("INTERSECTION_CURVE of a torus and a surface that do not cross")),
        Err(e) => return Err(format!("INTERSECTION_CURVE of a torus: {e:?}")),
    };
    let mut best: Option<(f64, TorusCut)> = None;
    for c in cs {
        let Curve::Torus(c) = c else { return Err(String::from("INTERSECTION_CURVE of a torus and a surface that meet in circles")) };
        let off = pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
        if best.map_or(true, |b| off < b.0) {
            best = Some((off, *c));
        }
    }
    match best {
        Some((off, c)) if off <= tol.lin => {
            let along = (pts[1] - pts[0]).dot(c.eval(c.param(pts[0])).1) > 0.0;
            Ok(Curve::Torus(Box::new(if along { c } else { c.turned() })))
        }
        Some((off, _)) => Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its torus's section")),
        None => Err(String::from("INTERSECTION_CURVE of a torus with no section")),
    }
}

/// The two cylinders of a section, the smaller first, each in the frame its face's surface is written in.
pub(crate) fn cylinders(c: &CylCyl) -> [Surface; 2] {
    [Surface::Cylinder { f: c.f, r: c.r }, Surface::Cylinder { f: c.g, r: c.big }]
}

/// Points of a spline in order, eight a control point.
pub(crate) fn guide(spline: &NurbsCurve) -> Vec<Vec3> {
    let (lo, hi) = spline.range();
    let n = 8 * spline.ctrl().len();
    (0..=n).map(|i| spline.point(lo + (hi - lo) * i as f64 / n as f64)).collect()
}

/// The exact section the surfaces have along `pts`, the file's own curve in order (module doc), or what is wrong with it.
pub(crate) fn exact(pts: &[Vec3], s: &[Surface; 2], tol: Tol) -> Result<Curve, String> {
    if matches!(s, [Surface::Cylinder { .. }, Surface::Cone { .. }] | [Surface::Cone { .. }, Surface::Cylinder { .. }]) {
        return taper(pts, s, tol);
    }
    // CUT-TORUS (SR1722)
    // BALL-FACE-POLE (SR1933): or a ball and a cylinder beside its middle.
    if matches!(s, [Surface::Torus { .. }, Surface::Plane { .. } | Surface::Cylinder { .. }] | [Surface::Plane { .. } | Surface::Cylinder { .. }, Surface::Torus { .. }] | [Surface::Sphere { .. }, Surface::Cylinder { .. }] | [Surface::Cylinder { .. }, Surface::Sphere { .. }]) {
        return ring(pts, s, tol);
    }
    if !s.iter().all(|x| matches!(x, Surface::Cylinder { .. })) {
        return Err(format!("INTERSECTION_CURVE of a {:?} and a {:?}", s[0].kind(), s[1].kind()));
    }
    let cs = match intersect(&s[0], &s[1], tol) {
        Ok(Intersection::Curves(cs)) => cs,
        Ok(_) => return Err(String::from("INTERSECTION_CURVE of two cylinders that do not cross")),
        // HALF-ROUND-KEY (SR1935): neither passes through the other; the edge's own points choose among the branches on their open stretches.
        Err(e) => match s {
            [Surface::Cylinder { f: f1, r: r1 }, Surface::Cylinder { f: f2, r: r2 }] if !brep_core::cylcyl::sided(f1, *r1, f2, *r2).is_empty() => {
                brep_core::cylcyl::sided(f1, *r1, f2, *r2).into_iter().map(|c| Curve::CylCyl(Box::new(c))).collect()
            }
            _ => return Err(format!("INTERSECTION_CURVE of two cylinders: {e:?}")),
        },
    };
    let mut best: Option<(f64, CylCyl)> = None;
    for c in cs {
        let Curve::CylCyl(c) = c else { return Err(String::from("INTERSECTION_CURVE of two parallel cylinders")) };
        let off = pts.iter().map(|p| c.dist(*p)).fold(0.0, f64::max);
        if best.map_or(true, |b| off < b.0) {
            best = Some((off, *c));
        }
    }
    match best {
        Some((off, c)) if off <= tol.lin => {
            // Against t: the same points in the frame turned over run the other way.
            let along = (pts[1] - pts[0]).dot(c.eval(c.param(pts[0])).1) > 0.0;
            let f = Frame { o: c.f.o, x: c.f.x, y: -c.f.y, z: -c.f.z };
            Ok(Curve::CylCyl(Box::new(if along { c } else { CylCyl { f, far: !c.far, ..c } })))
        }
        Some((off, _)) => Err(format!("INTERSECTION_CURVE whose curve is {off:.1e} mm off its two cylinders' section")),
        None => Err(String::from("INTERSECTION_CURVE with no section")),
    }
}
