//! CHARTER: Vug (CODEX §2, 3D) — shared-core: brep_core boolean, whether a curve stays clear of a face it has no closed form
//! against (CUT-CROSS, LEDGER SR1562): a cross section's edge against a later body, a circle against a crossing cylinder,
//! an ellipse nobody asked for.
//!
//! THE BOUND. The distance to a surface changes by at most the distance moved, so over an interval of half-width q (in the
//! parameter) about t the curve keeps |distance(P(t))| - L q from the surface, L a closed-form bound on |dP/dt|. An interval
//! is CLEAR when that is more than Tol.lin, or when P(t) is farther than L q + Tol.lin outside the face's box; otherwise it
//! is halved. Every interval clear: the edge does not meet the face, and that is a proof, not a sample. An interval still
//! not clear at L q <= Tol.lin, or [`BUDGET`] evaluations spent: it cannot be told from a meeting, and the caller refuses.

use super::*;

/// Evaluations of one edge against one face: enough to tell a gap of ten times Tol.lin on any curve measured (tests/cross.rs).
const BUDGET: usize = 1 << 16;

/// The refusal's sentence.
pub const CROSS_NEAR: &str = "an edge where two round faces cross runs into, or within the tolerance of, a face of the other \
                              body; that cut is not built yet: move it clear of the edge, or make that cut first";

/// A bound on |dP/dt|; `None` for a NURBS curve.
fn speed(c: &Curve) -> Option<f64> {
    match c {
        Curve::Line { .. } => Some(1.0),
        Curve::Circle { r, .. } => Some(*r),
        Curve::Ellipse { a, b, .. } => Some(a.max(*b)),
        Curve::CylCyl(c) => Some(c.speed()),
        Curve::Nurbs(_) => None,
    }
}

fn outside(bx: &Bx, p: Vec3) -> f64 {
    let g = |lo: f64, hi: f64, x: f64| (lo - x).max(x - hi).max(0.0);
    let d = Vec3::new(g(bx.0.x, bx.1.x, p.x), g(bx.0.y, bx.1.y, p.y), g(bx.0.z, bx.1.z, p.z));
    d.mag()
}

/// Whether a whole section curve provably misses one of the two faces' boxes at every point (they are not both reached).
pub(super) fn misses(c: &Curve, a: &Bx, b: &Bx, tol: Tol) -> bool {
    let Some(l) = speed(c) else { return false };
    let mut todo = vec![(0.0, TAU)];
    for _ in 0..BUDGET {
        let Some((x, y)) = todo.pop() else { return true };
        let (m, reach) = ((x + y) * 0.5, l * (y - x) * 0.5);
        let p = c.point(m);
        if outside(a, p) > reach + tol.lin || outside(b, p) > reach + tol.lin {
            continue;
        }
        if reach <= tol.lin || (outside(a, p) == 0.0 && outside(b, p) == 0.0) {
            return false;
        }
        todo.push((x, m));
        todo.push((m, y));
    }
    todo.is_empty()
}

/// Whether the curve over [t0, t1] provably misses the part of `s` inside the box `within` (module doc).
pub(super) fn clear_of(c: &Curve, t0: f64, t1: f64, s: &Surface, within: &Bx, tol: Tol) -> bool {
    let Some(l) = speed(c) else { return false };
    let mut todo = vec![(t0, t1)];
    for _ in 0..BUDGET {
        let Some((a, b)) = todo.pop() else { return true };
        let (m, reach) = ((a + b) * 0.5, l * (b - a) * 0.5);
        let p = c.point(m);
        if s.distance(p) > reach + tol.lin || outside(within, p) > reach + tol.lin {
            continue;
        }
        if reach <= tol.lin {
            return false;
        }
        todo.push((a, m));
        todo.push((m, b));
    }
    todo.is_empty()
}
