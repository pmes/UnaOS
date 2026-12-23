// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: THE FRICTION A GRIPPING CONTACT NEEDS (FEA-GRIP, LEDGER SR1735), read from the settled
//! answer: no pass and no solve more. Coulomb's law is not solved: nothing here slides.
//!
//! crate::contact ties a gripping face whole, so it knows what each corner is held with: N across the face and t along it.
//! * AT A PLACE, t / N is the coefficient below which that corner would slip: [`crate::contact::ContactResult::worst_need`].
//! * THE WHOLE FACE slides when some rigid sliding v (a turn or a push that stays on the face) gains more from the sideways forces
//!   than friction takes: Σ t·v > mu Σ N |v|. The least mu that no v beats is what the face needs, [`whole_need`]. For a shaft
//!   in a sleeve it is T / (2 pi r² L p) under a twist, F / (2 pi r L p) under a pull. Sideways forces that balance each other
//!   on the face (one metal shrinking along the other) gain nothing and are not in it, where at a place they are.
//!   Only slidings the supports leave open count: one of the two bodies must be free to make it, or both between them.
//! Between the two, some places slip and pass their load on: how that settles is not worked out, nor anything after the slip.

use alloc::vec::Vec;

use geom_core::linalg::{cholesky_solve, jacobi_sym};
use geom_core::{Tol, Vec3};

/// One pressed corner: where, the face's normal, the force across it (N) and along it.
pub(crate) struct Held {
    pub at: Vec3,
    pub n: Vec3,
    pub press: f64,
    pub side: Vec3,
}

/// A small rigid motion: the point x moves by a + w × x.
pub(crate) type Motion = (Vec3, Vec3);

/// The motions, of six (orthonormal in the row's own scale), that no row stops; a row is a direction held at a place. `c`, `l` the
/// centre and the size they are scaled by.
fn left_by(rows: &[(Vec3, Vec3)], c: Vec3, l: f64, tol: Tol) -> Vec<[f64; 6]> {
    let mut m = [0.0f64; 36];
    for (d, x) in rows {
        let t = ((*x - c) * (1.0 / l)).cross(*d);
        add(&mut m, &[d.x, d.y, d.z, t.x, t.y, t.z]);
    }
    null(&m, tol)
}

fn add(m: &mut [f64; 36], r: &[f64; 6]) {
    for i in 0..6 {
        for j in 0..6 {
            m[6 * i + j] += r[i] * r[j];
        }
    }
}

/// The eigenvectors of a sum of squares that are nought (all six of an empty one).
fn null(m: &[f64; 36], tol: Tol) -> Vec<[f64; 6]> {
    let (vals, vecs) = jacobi_sym(m, 6);
    (0..6).filter(|&j| vals[j] <= tol.ang * vals[5]).map(|j| core::array::from_fn(|i| vecs[6 * i + j])).collect()
}

/// How the second of two bodies may move against the first while both keep their own supports (`held`: the directions each holds
/// and where): whatever either may do alone, and any two of those together.
pub(crate) fn between(held: [&[(Vec3, Vec3)]; 2], c: Vec3, l: f64, tol: Tol) -> Vec<Motion> {
    let l = l.max(f64::MIN_POSITIVE);
    let both: Vec<[f64; 6]> = held.iter().flat_map(|h| left_by(h, c, l, tol)).collect();
    let mut m = [0.0f64; 36];
    both.iter().for_each(|b| add(&mut m, b));
    let shut = null(&m, tol);
    if both.is_empty() {
        return Vec::new();
    }
    // What is square to every motion neither can make.
    let mut m = [0.0f64; 36];
    shut.iter().for_each(|b| add(&mut m, b));
    null(&m, tol)
        .iter()
        .map(|q| {
            let w = Vec3::new(q[3], q[4], q[5]) * (1.0 / l);
            (Vec3::new(q[0], q[1], q[2]) - w.cross(c), w)
        })
        .collect()
}

/// The friction coefficient under which the whole face slides; None when nothing is pressed or none of `open`'s motions stays on the face
/// (a shoulder or the supports stop it: it cannot slide as one).
pub(crate) fn whole_need(h: &[Held], open: &[Motion], tol: Tol) -> Option<f64> {
    let h: Vec<&Held> = h.iter().filter(|c| c.press > 0.0).collect();
    if h.is_empty() {
        return None;
    }
    let c = h.iter().fold(Vec3::ZERO, |s, k| s + k.at) * (1.0 / h.len() as f64);
    let l = h.iter().map(|k| (k.at - c).mag()).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    // A rigid motion q = (a, w) moves the corner by a + w × y. Those that stay on the face have no part along any normal.
    let arm = |k: &Held| (k.at - c) * (1.0 / l);
    let mut m = [0.0f64; 36];
    for k in &h {
        let t = arm(k).cross(k.n);
        add(&mut m, &[k.n.x, k.n.y, k.n.z, t.x, t.y, t.z]);
    }
    // The motions the supports shut, as strong as all the corners together.
    let mut o = [0.0f64; 36];
    for (a, w) in open {
        let (a, w) = (*a + w.cross(c), *w * l);
        let s = 1.0 / libm::sqrt(a.dot(a) + w.dot(w)).max(f64::MIN_POSITIVE);
        add(&mut o, &[a.x * s, a.y * s, a.z * s, w.x * s, w.y * s, w.z * s]);
    }
    if open.is_empty() {
        return None;
    }
    let heavy = libm::sqrt(h.len() as f64);
    null(&o, tol).iter().for_each(|b| add(&mut m, &b.map(|x| x * heavy)));
    let free = null(&m, tol);
    let d = free.len();
    if d == 0 {
        return None;
    }
    let moves: Vec<Vec<Vec3>> = h
        .iter()
        .map(|k| {
            free.iter()
                .map(|q| {
                    let v = Vec3::new(q[0], q[1], q[2]) + Vec3::new(q[3], q[4], q[5]).cross(arm(k));
                    v - k.n * v.dot(k.n)
                })
                .collect()
        })
        .collect();
    let gain: Vec<f64> = (0..d).map(|j| h.iter().zip(&moves).map(|(k, v)| k.side.dot(v[j])).sum()).collect();
    let speed = |v: &[Vec3], q: &[f64]| v.iter().zip(q).fold(Vec3::ZERO, |s, (v, q)| s + *v * *q).mag();
    // The least Σ N |v| for a gain of 1 is convex: Weiszfeld's weights N / |v| solved again until they stand. Every step's ratio is
    // one some sliding reaches, so the most of them is never too high.
    let mut w: Vec<f64> = h.iter().map(|k| k.press).collect();
    let mut need = 0.0f64;
    for _ in 0..500 {
        let mut a = alloc::vec![0.0f64; d * d];
        for (v, w) in moves.iter().zip(&w) {
            for i in 0..d {
                for j in 0..d {
                    a[d * i + j] += w * v[i].dot(v[j]);
                }
            }
        }
        let mut q = gain.clone();
        if !cholesky_solve(&mut a, d, &mut q) {
            return None;
        }
        let s: Vec<f64> = moves.iter().map(|v| speed(v, &q)).collect();
        let (won, lost) = (gain.iter().zip(&q).map(|(g, q)| g * q).sum::<f64>(), h.iter().zip(&s).map(|(k, s)| k.press * s).sum::<f64>());
        if !(lost > 0.0) {
            return Some(need); // Nothing pushes along the face.
        }
        let (now, most) = (won / lost, s.iter().fold(0.0f64, |a, b| a.max(*b)));
        let done = now <= need * (1.0 + 1e-13);
        need = need.max(now);
        if done {
            break;
        }
        // A corner a turn is about stands still: its weight is held finite.
        w.iter_mut().zip(h.iter().zip(&s)).for_each(|(w, (k, s))| *w = k.press / s.max(1e-9 * most));
    }
    Some(need)
}
