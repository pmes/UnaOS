// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Scalar measures of a stress state in Voigt order [xx, yy, zz, yz, zx, xy] (MPa). A stress's shear entries ARE the
//! tensor components (only strain carries the engineering factor 2).

use geom_core::Vec3;
use geom_core::linalg::jacobi_sym;

/// The von Mises equivalent stress sqrt(((sxx − syy)² + (syy − szz)² + (szz − sxx)²) / 2 + 3 (syz² + szx² + sxy²)) (von
/// Mises 1913; the invariant form of plan §3.2's sqrt(((s1 − s2)² + (s2 − s3)² + (s3 − s1)²) / 2)).
pub fn von_mises(s: &[f64; 6]) -> f64 {
    let [xx, yy, zz, yz, zx, xy] = *s;
    let a = (xx - yy) * (xx - yy) + (yy - zz) * (yy - zz) + (zz - xx) * (zz - xx);
    libm::sqrt(a * 0.5 + 3.0 * (yz * yz + zx * zx + xy * xy))
}

/// The principal stresses s1 >= s2 >= s3 and their unit directions (each up to sign).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Principal {
    pub values: [f64; 3],
    pub directions: [Vec3; 3],
}

/// The principal stresses: the eigenpairs of the 3x3 tensor [[sxx, sxy, szx], [sxy, syy, syz], [szx, syz, szz]] by
/// geom_core's `jacobi_sym` (ascending), returned descending.
pub fn principal(s: &[f64; 6]) -> Principal {
    let [xx, yy, zz, yz, zx, xy] = *s;
    let t = [xx, xy, zx, xy, yy, yz, zx, yz, zz];
    let (vals, vecs) = jacobi_sym(&t, 3);
    let col = |k: usize| Vec3::new(vecs[k], vecs[3 + k], vecs[6 + k]);
    Principal { values: [vals[2], vals[1], vals[0]], directions: [col(2), col(1), col(0)] }
}
