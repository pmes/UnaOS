//! The quadrature rules: Stroud's conical product (A. H. Stroud, "Approximate Calculation of Multiple Integrals",
//! 1971, the collapsed Gauss product): 3-point Gauss-Legendre on [0, 1] (nodes 1/2 and (1 -+ sqrt(3/5)) / 2, weights
//! 8/18 and 5/18) in each direction of the cube, collapsed onto the simplex by Duffy's map.
//!
//! Tetrahedron: x = u, y = v (1 - u), z = w (1 - u)(1 - v), Jacobian (1 - u)^2 (1 - v): 27 points, positive weights
//! summing to 1/6, exact for every polynomial of total degree <= 3 (a monomial of degree p is of degree p + 2 in u)
//! — the degree of a 10-node tetrahedron's Jacobian determinant, so element volumes are exact.
//! Triangle: x = u, y = v (1 - u), Jacobian (1 - u): 9 points, positive weights summing to 1/2, exact to degree 4.
//! Points are barycentric (L0 = 1 - x - y [- z], L1 = x, L2 = y [, L3 = z]). `tests/quadratic.rs` pins the
//! exactness against the Dirichlet integral of every monomial (and that degree 4 / 5 is where each stops).

fn gauss3() -> [(f64, f64); 3] {
    let r = libm::sqrt(0.6);
    [((1.0 - r) * 0.5, 5.0 / 18.0), (0.5, 8.0 / 18.0), ((1.0 + r) * 0.5, 5.0 / 18.0)]
}

/// The 27-point tetrahedron rule: (barycentric coordinates, weight).
pub fn tet_points() -> [([f64; 4], f64); 27] {
    let g = gauss3();
    let mut out = [([0.0; 4], 0.0); 27];
    let mut k = 0;
    for &(u, wu) in &g {
        for &(v, wv) in &g {
            for &(w, ww) in &g {
                let x = u;
                let y = v * (1.0 - u);
                let z = w * (1.0 - u) * (1.0 - v);
                out[k] = ([1.0 - x - y - z, x, y, z], wu * wv * ww * (1.0 - u) * (1.0 - u) * (1.0 - v));
                k += 1;
            }
        }
    }
    out
}

/// The 9-point triangle rule: (barycentric coordinates, weight).
pub fn tri_points() -> [([f64; 3], f64); 9] {
    let g = gauss3();
    let mut out = [([0.0; 3], 0.0); 9];
    let mut k = 0;
    for &(u, wu) in &g {
        for &(v, wv) in &g {
            let x = u;
            let y = v * (1.0 - u);
            out[k] = ([1.0 - x - y, x, y], wu * wv * (1.0 - u));
            k += 1;
        }
    }
    out
}
