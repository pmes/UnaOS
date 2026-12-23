// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! CHARTER: Vug (CODEX §2, 3D) — shared-core: THE KEPT FACTOR (CONTACT-PASS-COST, LEDGER SR1635): the passes of a contact on the
//! direct road, after the first, answered from the first one's factor.
//!
//! * THE REFERENCE is the state with every corner pressed: whatever holds in any state holds there. Pass 1 leaves its factor of
//!   A0 = T0ᵀ K T0, its ties u = T0 x + g0 and its answer x0.
//! * AN OPENED CORNER adds unknowns d, how far it opens: one along the normal where the faces slide, three where they grip. Phi is
//!   what a unit of each does to u: the corner's follower moves by it, the mid nodes beside it by half (the gap stays linear).
//!     u = T0 (x0 − A0⁻¹ B d) + g0 + Phi d,   (Phiᵀ K Phi − Bᵀ A0⁻¹ B) d = Phiᵀ (f − K g0) − Bᵀ x0,   B = T0ᵀ K Phi
//!   So: one back-solve for each unknown the FIRST time its corner opens, one more a pass, and a dense Cholesky the size of what is
//!   open. A corner that closes again leaves the system, and keeps its column should it reopen. By symmetry the columns of
//!   A0⁻¹ B are never stored: each is read once, against the sparse columns before it.
//! * IT NEVER GIVES THE ANSWER. It says which corners to open and close; the state it settles in is solved in full by
//!   crate::contact's own pass and checked there, so the study's answer is that solve's, bit for bit.

use super::*;

/// How many stored factor values a back-solve passes in the time the factor does one multiply-add, twice over (down and up):
/// MEASURED (SR1660's evidence): 14 ns a value against 1.8e9 multiply-adds a second.
const BACK: f64 = 25.0;

/// Whether the passes after the first use the first one's factor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reuse {
    /// Where it costs less than a whole pass (the default).
    Cheaper,
    /// Every pass is a whole solve.
    Never,
    /// Wherever there is a factor and room for it.
    Always,
}

/// A vector that is zero but at a few nodes.
type Few = Vec<(usize, Vec3)>;

fn along(a: &Few, v: &[f64]) -> f64 {
    a.iter().map(|(i, x)| x.dot(at(v, *i))).sum()
}

/// One unknown of an opened corner.
struct Column {
    corner: usize,
    phi: Few,
    b: Few,
    /// Phiᵀ (f − K g0) − Bᵀ x0.
    load: f64,
}

pub(super) struct Kept {
    pub factor: Box<solve::Factored>,
    pub ties: Ties,
    pub x0: Vec<f64>,
    /// f − K g0.
    pub load: Vec<f64>,
    /// The size of the reference's own load, for the pull that is rounding.
    pub scale: f64,
    columns: Vec<Column>,
    /// The small system's rows, up to the diagonal, over all the columns.
    small: Vec<Vec<f64>>,
}

impl Kept {
    pub fn new(factor: Box<solve::Factored>, ties: Ties, x0: Vec<f64>, load: Vec<f64>, scale: f64) -> Kept {
        Kept { factor, ties, x0, load, scale, columns: Vec::new(), small: Vec::new() }
    }

    /// The bytes held beside K and `settle`'s own vectors, with a pass at work: the factor, x0, the load and six more vectors, the
    /// columns, and the small system twice.
    pub fn bytes(&self) -> usize {
        const F: usize = core::mem::size_of::<f64>();
        let few = |v: &Few| v.capacity() * core::mem::size_of::<(usize, Vec3)>();
        let small: usize = self.small.iter().map(|r| r.capacity() * F).sum();
        self.factor.bytes().saturating_add(self.x0.len().saturating_mul(8 * F)).saturating_add(self.columns.iter().map(|c| few(&c.phi) + few(&c.b)).sum()).saturating_add(small + self.columns.len() * self.columns.len() * F)
    }

    /// The corners `closed` opens that have no columns yet, and how many unknowns they are.
    fn new_ones(&self, c: &Contacts, closed: &[bool]) -> (Vec<usize>, usize) {
        let new: Vec<usize> = (0..c.pairs.len()).filter(|&i| c.moves(i) && !closed[i] && !self.columns.iter().any(|x| x.corner == i)).collect();
        let n = new.iter().map(|&i| if c.slides(&c.pairs[i]) { 1 } else { 3 }).sum();
        (new, n)
    }

    /// Whether the state `closed` costs less from here than as a whole pass.
    pub fn cheaper(&self, c: &Contacts, closed: &[bool]) -> bool {
        (self.new_ones(c, closed).1 + 1) as f64 * self.factor.profile() as f64 * BACK < self.factor.flops
    }

    /// The displacement of the state `closed`; None when the small system is not positive definite or `room` is too small (a whole
    /// pass answers then).
    pub fn answer(&mut self, c: &Contacts, k: &SymCsr, closed: &[bool], room: usize, go_on: &mut dyn FnMut() -> bool) -> Result<Option<Vec<f64>>, FeaError> {
        let n = k.n();
        let stop = FeaError::Stopped { stage: crate::Stage::Factoring };
        for i in self.new_ones(c, closed).0 {
            let mut but = vec![true; c.pairs.len()];
            but[i] = false;
            let t = c.ties(&but, &[]);
            let p = &c.pairs[i];
            for d in ways(c, p) {
                if !go_on() {
                    return Err(stop);
                }
                let s = p.slave();
                let mut phi: Few = if t.rows.contains_key(&s) { Vec::new() } else { vec![(s, d)] };
                for (j, row) in &t.rows {
                    phi.extend(row.iter().filter(|x| x.0 == s).map(|x| (*j, on(&x.1, d))));
                }
                let mut whole = vec![0.0f64; n];
                phi.iter().for_each(|(i, v)| put(&mut whole, *i, *v));
                let mut kp = vec![0.0f64; n];
                k.mul(&whole, &mut kp)?;
                whole.copy_from_slice(&kp);
                self.ties.gather(&mut whole);
                let y = self.factor.solve(&whole)?;
                let b: Few = (0..n / 3).map(|i| (i, at(&whole, i))).filter(|x| x.1 != Vec3::ZERO).collect();
                let mut row: Vec<f64> = self.columns.iter().map(|o| along(&o.phi, &kp) - along(&o.b, &y)).collect();
                row.push(along(&phi, &kp) - along(&b, &y));
                let load = along(&phi, &self.load) - along(&b, &self.x0);
                self.small.push(row);
                self.columns.push(Column { corner: i, phi, b, load });
            }
            if self.bytes() > room {
                return Ok(None);
            }
        }
        if !go_on() {
            return Err(stop);
        }
        let open: Vec<usize> = (0..self.columns.len()).filter(|&j| !closed[self.columns[j].corner]).collect();
        let m = open.len();
        let mut a = vec![0.0f64; m * m];
        for (p, &i) in open.iter().enumerate() {
            for (q, &j) in open.iter().enumerate() {
                a[p * m + q] = if i >= j { self.small[i][j] } else { self.small[j][i] };
            }
        }
        let mut d: Vec<f64> = open.iter().map(|&i| self.columns[i].load).collect();
        if m > 0 && !geom_core::linalg::cholesky_solve(&mut a, m, &mut d) {
            return Ok(None);
        }
        let mut b = vec![0.0f64; n];
        for (&i, &w) in open.iter().zip(&d) {
            self.columns[i].b.iter().for_each(|(j, v)| put(&mut b, *j, *v * w));
        }
        let y = self.factor.solve(&b)?;
        let x: Vec<f64> = self.x0.iter().zip(&y).map(|(x, y)| x - y).collect();
        let mut u = self.ties.whole(&x);
        for (&i, &w) in open.iter().zip(&d) {
            self.columns[i].phi.iter().for_each(|(j, v)| put(&mut u, *j, *v * w));
        }
        Ok(Some(u))
    }
}

/// The directions an opened corner is free in: its normal where the faces slide, else all its tie held.
fn ways(c: &Contacts, p: &Pair) -> Vec<Vec3> {
    if c.slides(p) {
        return vec![p.n];
    }
    let mut out: Vec<Vec3> = Vec::new();
    for d in [Vec3::X, Vec3::Y, Vec3::Z] {
        let v = out.iter().fold(on(&p.q.unwrap_or(NIL), d), |v, o| v - *o * v.dot(*o));
        if v.mag() > 1e-6 {
            out.push(v * (1.0 / v.mag()));
        }
    }
    out
}
