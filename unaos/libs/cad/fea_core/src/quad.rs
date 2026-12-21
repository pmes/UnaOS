// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! Gauss rules on the tetrahedron and the triangle, in barycentric (volume / area) coordinates, weights summing to 1:
//! ∫_T f dV = V Σ_q w_q f(p_q). A triangle rule's fourth coordinate is 0. The degree each rule integrates exactly is
//! PROVEN by tests/quadrature.rs against ∫ L0^a L1^b L2^c L3^d dV = a! b! c! d! 3! V / (a+b+c+d+3)! (Eisenberg & Malvern,
//! IJNME 7 (1973) 574-575), which also shows one monomial of degree + 1 each rule misses.
//!
//! Which rule each integral uses, and why it is sufficient (the integrand's degree in the natural coordinates):
//! * T4 stiffness: B and J constant, degree 0 -> [`TET1`].
//! * T10 stiffness, straight-sided: J constant, B linear, D constant, so Bᵀ D B det J has degree 2 -> [`TET4`], exact.
//!   Curved (isoparametric): rational, no rule is exact -> [`TET11`], which integrates ∇N_i det J = adj(J)ᵀ ∇_ξ N_i
//!   (degree 3) exactly: the curved patch test passes on it (tests/patch.rs).
//! * Body force ∫ N_i b dV: T4 and straight T10 (degree <= 2) -> [`TET4`], exact; curved T10 (N_i det J, degree 5) ->
//!   [`TET11`], approximate per node, its total ∫ det J (degree 3) exact.
//! * Traction on a 3-node face (degree 1) -> [`TRI3`]; on a 6-node face -> [`TRI6`] (flat: degree 2, exact; curved:
//!   |x_s × x_t| is not a polynomial, approximate).
//! * Follower pressure −p ∫ N_i (x_s × x_t) on a 6-node face: degree 2 + 2 = 4 -> [`TRI6`], exact flat or curved.

/// A quadrature rule: its name, the degree it integrates exactly, its points (barycentric) and weights, and its source.
#[derive(Debug, PartialEq)]
pub struct Rule {
    pub name: &'static str,
    pub degree: u32,
    pub points: &'static [([f64; 4], f64)],
    pub source: &'static str,
}

const Q: f64 = 0.25;
const S6: f64 = 1.0 / 6.0;

/// The centroid, degree 1.
pub static TET1: Rule = Rule {
    name: "TET1",
    degree: 1,
    points: &[([Q, Q, Q, Q], 1.0)],
    source: "the centroid rule (Zienkiewicz, Taylor & Zhu, The Finite Element Method: Its Basis and Fundamentals, 6th ed., Table 5.4)",
};

/// a = (5 + 3√5)/20, b = (5 − √5)/20.
const T4A: f64 = 0.5854101966249685;
const T4B: f64 = 0.1381966011250105;

/// Four points, degree 2.
pub static TET4: Rule = Rule {
    name: "TET4",
    degree: 2,
    points: &[
        ([T4A, T4B, T4B, T4B], 0.25),
        ([T4B, T4A, T4B, T4B], 0.25),
        ([T4B, T4B, T4A, T4B], 0.25),
        ([T4B, T4B, T4B, T4A], 0.25),
    ],
    source: "Hammer, Marlowe & Stroud, Math. Tables Aids Comput. 10 (1956) 130-137; Zienkiewicz, Taylor & Zhu 6th ed. Table 5.4",
};

/// Five points, degree 3 (one negative weight).
pub static TET5: Rule = Rule {
    name: "TET5",
    degree: 3,
    points: &[
        ([Q, Q, Q, Q], -0.8),
        ([0.5, S6, S6, S6], 0.45),
        ([S6, 0.5, S6, S6], 0.45),
        ([S6, S6, 0.5, S6], 0.45),
        ([S6, S6, S6, 0.5], 0.45),
    ],
    source: "Hammer, Marlowe & Stroud 1956; Zienkiewicz, Taylor & Zhu 6th ed. Table 5.4",
};

const K11W0: f64 = -148.0 / 1875.0;
const K11W1: f64 = 343.0 / 7500.0;
const K11W2: f64 = 56.0 / 375.0;
const K11C: f64 = 11.0 / 14.0;
const K11D: f64 = 1.0 / 14.0;
/// a = (1 + √(5/14))/4, b = (1 − √(5/14))/4.
const K11A: f64 = 0.3994035761667992;
const K11B: f64 = 0.1005964238332008;

/// Eleven points, degree 4 (Keast's rule, one negative weight): the plan's rule for curved T10.
pub static TET11: Rule = Rule {
    name: "TET11",
    degree: 4,
    points: &[
        ([Q, Q, Q, Q], K11W0),
        ([K11C, K11D, K11D, K11D], K11W1),
        ([K11D, K11C, K11D, K11D], K11W1),
        ([K11D, K11D, K11C, K11D], K11W1),
        ([K11D, K11D, K11D, K11C], K11W1),
        ([K11A, K11A, K11B, K11B], K11W2),
        ([K11A, K11B, K11A, K11B], K11W2),
        ([K11A, K11B, K11B, K11A], K11W2),
        ([K11B, K11A, K11A, K11B], K11W2),
        ([K11B, K11A, K11B, K11A], K11W2),
        ([K11B, K11B, K11A, K11A], K11W2),
    ],
    source: "Keast, Comput. Methods Appl. Mech. Eng. 55 (1986) 339-348, rule 4 (weights normalised to volume 1)",
};

const T3: f64 = 1.0 / 3.0;

/// The triangle centroid, degree 1.
pub static TRI1: Rule = Rule {
    name: "TRI1",
    degree: 1,
    points: &[([T3, T3, T3, 0.0], 1.0)],
    source: "the centroid rule (Strang & Fix, An Analysis of the Finite Element Method, 1973, Table 4.1)",
};

const TR2: f64 = 2.0 / 3.0;

/// Three interior points, degree 2.
pub static TRI3: Rule = Rule {
    name: "TRI3",
    degree: 2,
    points: &[([TR2, S6, S6, 0.0], T3), ([S6, TR2, S6, 0.0], T3), ([S6, S6, TR2, 0.0], T3)],
    source: "Strang & Fix 1973, Table 4.1",
};

const D1A: f64 = 0.4459484909159649;
const D1C: f64 = 0.10810301816807023;
const D1W: f64 = 0.22338158967801147;
const D2A: f64 = 0.09157621350977074;
const D2C: f64 = 0.8168475729804585;
const D2W: f64 = 0.10995174365532187;

/// Six points, degree 4. Dunavant's figures (published to 15 digits: 0.445948490915965, 0.091576213509771,
/// 0.223381589678011, 0.109951743655322) re-solved to double precision from the rule's own moment equations.
pub static TRI6: Rule = Rule {
    name: "TRI6",
    degree: 4,
    points: &[
        ([D1A, D1A, D1C, 0.0], D1W),
        ([D1A, D1C, D1A, 0.0], D1W),
        ([D1C, D1A, D1A, 0.0], D1W),
        ([D2A, D2A, D2C, 0.0], D2W),
        ([D2A, D2C, D2A, 0.0], D2W),
        ([D2C, D2A, D2A, 0.0], D2W),
    ],
    source: "Dunavant, IJNME 21 (1985) 1129-1148, the 6-point degree-4 rule",
};

/// Every tetrahedron rule, for tables and tests.
pub fn tet_rules() -> [&'static Rule; 4] {
    [&TET1, &TET4, &TET5, &TET11]
}

/// Every triangle rule, for tables and tests.
pub fn tri_rules() -> [&'static Rule; 3] {
    [&TRI1, &TRI3, &TRI6]
}
