// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! D from material_core, and the element stiffness summed into geom_core's `SymCsr` in place.
//!
//! DOF numbering is NODE-MAJOR: dof(node, c) = 3 node + c, so geom_core's 3x3 block-Jacobi preconditioner
//! (`Precond::Jacobi3`) takes the nodal blocks.
//!
//! STREAMED (VUGFEASTREAM, LEDGER SR1342): the upper triangle's pattern is built from the connectivity alone (each node's
//! neighbours, one 3x3 block per node pair), so its exact size is known before any value is allocated; then each element
//! stiffness is added straight into its slots. The peak is the matrix plus one element matrix (SR1330's road built every
//! element's full triplets first: 14.5 to 33 times the matrix, measured in the arc's design). The matrix is BIT-IDENTICAL
//! to that road's: each entry is summed over the same elements, in element order, from the same start (below). Only the
//! upper half of each element matrix is read: `stiffness` writes it once per i <= j and mirrors it, so the lower half is
//! the upper half bit for bit and no symmetry check is left to make.

use alloc::vec;

use geom_core::linalg::{SolveRefusal, SymCsr};
use geom_core::{Mat3, Tol, Vec3};
use material_core::{Derived, Material, Voigt6, rotate_stiffness};

use crate::FeaError;
use crate::element::stiffness;
use crate::shape::Order;

/// The stiffness D (MPa, Voigt order, engineering shear) of `m` in the part frame: `m.stiffness()` (a `MaterialField`
/// refusal passes through as [`FeaError::Material`]), then `rotate_stiffness` by the build orientation `build` (the
/// rotation taking material-frame vectors to part-frame vectors) when one is given. `recalled` is carried.
pub fn constitutive(m: &Material, build: Option<&Mat3>) -> Result<Derived<Voigt6>, FeaError> {
    let d = m.stiffness()?;
    Ok(match build {
        None => d,
        Some(r) => Derived { value: rotate_stiffness(&d.value, r), recalled: d.recalled },
    })
}

/// The assembled stiffness: K (upper triangle, node-major DOF), its order, the element count, whether any material
/// figure it used is still recalled (material_core's `Derived::recalled`), and the peak bytes the call allowed itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Assembled {
    pub k: SymCsr,
    pub dofs: usize,
    pub elements: usize,
    pub recalled: bool,
    pub bytes: usize,
}

/// Assemble every element of `cells` (a flat connectivity, `order.nodes()` per element, indices into `nodes`) with the
/// one material `d`. Validation first, each a named refusal: `Connectivity`, `NonFinite { "node" }` on any coordinate,
/// `NodeOutOfRange`, `RepeatedNode`. Then the bytes, EXACT and checked against `budget` before what they count is
/// allocated (`Solve(TooLarge)`, geom_core's name, with the figure): the pattern stage (the node-to-element incidence,
/// a stamp per node, the row starts, then the columns) and the value stage (the matrix plus one element matrix);
/// `Assembled::bytes` is the larger. An element whose det J is not positive refuses `ElementInverted` naming its index; a
/// non-finite element-matrix entry refuses `Solve(NonFinite { "triplet", index })` with the index the triplet road gave it
/// (element e, local (a, b): e (3m)² + 3m a + b), after the loop, so an earlier `ElementInverted` still names itself first.
/// A node no element uses keeps the one-entry row of its explicit 0.0 diagonal (geom_core's convention).
pub fn assemble(
    order: Order,
    nodes: &[Vec3],
    cells: &[usize],
    d: &Derived<Voigt6>,
    tol: Tol,
    budget: usize,
) -> Result<Assembled, FeaError> {
    assemble_watched(order, nodes, cells, d, tol, budget, &mut |_| true)
}

/// FEAROUNDHOLE (LEDGER SR1407): [`assemble`] with `watch(fraction of the elements done)` asked before every 256th
/// element; false stops it (`FeaError::Stopped { Assembling }`), every buffer dropped. The same bits otherwise.
pub(crate) fn assemble_watched(
    order: Order,
    nodes: &[Vec3],
    cells: &[usize],
    d: &Derived<Voigt6>,
    tol: Tol,
    budget: usize,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Assembled, FeaError> {
    assemble_mats(order, nodes, cells, &Mats { first: d.clone(), more: vec![], of: vec![] }, tol, budget, watch)
}

/// FEA-MULTIMATERIAL (LEDGER SR1586): the stiffness of each element: one per body (part frame) and each element's body;
/// `of` empty is one body, which allocates nothing (tests/result_bytes.rs holds a study's heap under its figure).
#[derive(Clone, Debug)]
pub(crate) struct Mats {
    pub first: Derived<Voigt6>,
    pub more: vec::Vec<Derived<Voigt6>>,
    pub of: vec::Vec<u32>,
}

impl Mats {
    /// Body `b`'s stiffness.
    pub fn body(&self, b: usize) -> &Derived<Voigt6> {
        if b == 0 { &self.first } else { &self.more[b - 1] }
    }
    /// Element `e`'s stiffness.
    pub fn at(&self, e: usize) -> &Voigt6 {
        &self.body(self.of.get(e).map_or(0, |&b| b as usize)).value
    }
    pub fn recalled(&self) -> bool {
        self.first.recalled || self.more.iter().any(|d| d.recalled)
    }
}

/// [`assemble_watched`] with each element's own stiffness ([`Mats`]); one body is the same bits.
pub(crate) fn assemble_mats(
    order: Order,
    nodes: &[Vec3],
    cells: &[usize],
    d: &Mats,
    tol: Tol,
    budget: usize,
    watch: &mut dyn FnMut(f64) -> bool,
) -> Result<Assembled, FeaError> {
    let m = order.nodes();
    if cells.len() % m != 0 {
        return Err(FeaError::Connectivity { len: cells.len(), stride: m });
    }
    if let Some(i) = nodes.iter().position(|x| !x.is_finite()) {
        return Err(FeaError::NonFinite { what: "node", index: i });
    }
    let elements = cells.len() / m;
    for (e, c) in cells.chunks(m).enumerate() {
        for (slot, &node) in c.iter().enumerate() {
            if node >= nodes.len() {
                return Err(FeaError::NodeOutOfRange { element: e, slot, node, nodes: nodes.len() });
            }
            if c[..slot].contains(&node) {
                return Err(FeaError::RepeatedNode { element: e, node });
            }
        }
    }
    let nn = nodes.len();
    let n = nn.saturating_mul(3);
    let em = 3 * m;
    const W: usize = core::mem::size_of::<usize>();
    const F: usize = core::mem::size_of::<f64>();
    let too_large = |bytes: usize| FeaError::Solve(SolveRefusal::TooLarge { n, bytes, budget });
    // The pattern stage's index arrays: incidence starts, incidence, the stamps, the row starts.
    let p0 = nn
        .saturating_add(1)
        .saturating_add(cells.len())
        .saturating_add(nn)
        .saturating_add(n.saturating_add(1))
        .saturating_mul(W);
    if p0 > budget {
        return Err(too_large(p0));
    }
    let mut inc_start = vec![0usize; nn + 1];
    for &c in cells {
        inc_start[c + 1] += 1;
    }
    for i in 0..nn {
        inc_start[i + 1] += inc_start[i];
    }
    let mut mark = vec![0usize; nn];
    mark.copy_from_slice(&inc_start[..nn]); // the fill cursor, before the stamps' own use
    let mut inc = vec![0usize; cells.len()];
    for (e, c) in cells.chunks(m).enumerate() {
        for &x in c {
            inc[mark[x]] = e;
            mark[x] += 1;
        }
    }
    // Pass 1: the distinct neighbours j > i of each node (stamp = i) give its rows' lengths: the upper 3x3 diagonal
    // block, then one whole 3x3 block per neighbour; a node in no element keeps a lone diagonal.
    mark.iter_mut().for_each(|x| *x = usize::MAX);
    let mut row_start = vec![0usize; n + 1];
    for i in 0..nn {
        let mut cnt = 0usize;
        for &e in &inc[inc_start[i]..inc_start[i + 1]] {
            for &j in &cells[e * m..e * m + m] {
                if j > i && mark[j] != i {
                    mark[j] = i;
                    cnt += 1;
                }
            }
        }
        let used = inc_start[i + 1] > inc_start[i];
        for ar in 0..3 {
            let r = 3 * i + ar;
            row_start[r + 1] = row_start[r] + if used { (3 - ar) + 3 * cnt } else { 1 };
        }
    }
    let nnz = row_start[n];
    let pattern = p0.saturating_add(nnz.saturating_mul(W));
    let values = SymCsr::csr_bytes(n, nnz).saturating_add(em.saturating_mul(em).saturating_mul(F));
    let bytes = pattern.max(values);
    if bytes > budget {
        return Err(too_large(bytes));
    }
    // Pass 2: the columns. Node i's neighbours go into row 3i's tail, are sorted in place (unique keys), expanded to
    // their three DOF, and copied to rows 3i + 1 and 3i + 2 after their shorter diagonal blocks.
    let mut col = vec![0usize; nnz];
    mark.iter_mut().for_each(|x| *x = usize::MAX);
    for i in 0..nn {
        let r0 = 3 * i;
        if inc_start[i + 1] == inc_start[i] {
            for ar in 0..3 {
                col[row_start[r0 + ar]] = r0 + ar;
            }
            continue;
        }
        let tail = row_start[r0] + 3;
        let mut k = 0;
        for &e in &inc[inc_start[i]..inc_start[i + 1]] {
            for &j in &cells[e * m..e * m + m] {
                if j > i && mark[j] != i {
                    mark[j] = i;
                    col[tail + k] = j;
                    k += 1;
                }
            }
        }
        col[tail..tail + k].sort_unstable();
        for q in (0..k).rev() {
            let j = col[tail + q];
            for bc in (0..3).rev() {
                col[tail + 3 * q + bc] = 3 * j + bc;
            }
        }
        for bc in 0..3 {
            col[row_start[r0] + bc] = r0 + bc;
        }
        for ar in 1..3 {
            let s = row_start[r0 + ar];
            for bc in ar..3 {
                col[s + bc - ar] = r0 + bc;
            }
            col.copy_within(tail..tail + 3 * k, s + 3 - ar);
        }
    }
    drop(inc);
    drop(inc_start);
    drop(mark);
    // The values. THE START reproduces the triplet road's sums bit for bit (geom_core `from_triplets`): a diagonal slot
    // started at +0.0 and added; an off-diagonal slot started AT its first contribution. Here every off-diagonal slot
    // starts at -0.0, the IEEE 754 additive identity: -0.0 + v == v bit for bit for every v, -0.0 itself included
    // (whereas +0.0 + -0.0 == +0.0), so its first addition IS its first contribution. That needs every off-diagonal slot
    // to receive at least one contribution, and it does by construction of the pattern: a slot (3i + ar, 3j + bc) exists
    // only for j == i with i in some element (bc > ar), or for a neighbour j > i found as a co-member of an element e
    // containing i; that element adds its local pair (a, b) with c[a] = i, c[b] = j to EVERY component of the block (the
    // upper ones when j == i). A node in no element has only its +0.0 diagonal slot, which nothing touches.
    let mut val = vec![-0.0f64; nnz];
    for r in 0..n {
        val[row_start[r]] = 0.0;
    }
    let mut non_finite: Option<usize> = None;
    let mut coords = [Vec3::ZERO; 10];
    for (e, c) in cells.chunks(m).enumerate() {
        if e % 256 == 0 && !watch(e as f64 / elements.max(1) as f64) {
            return Err(FeaError::Stopped { stage: crate::Stage::Assembling });
        }
        for (slot, &node) in c.iter().enumerate() {
            coords[slot] = nodes[node];
        }
        let ke = stiffness(order, &coords[..m], d.at(e), e, tol)?;
        if non_finite.is_none() {
            if let Some(p) = ke.k.iter().position(|v| !v.is_finite()) {
                non_finite = Some(e * em * em + p);
            }
        }
        for a in 0..m {
            let i = c[a];
            for b in 0..m {
                let j = c[b];
                if j < i {
                    continue;
                }
                if j == i {
                    for ar in 0..3 {
                        let s = row_start[3 * i + ar];
                        for bc in ar..3 {
                            val[s + bc - ar] += ke.k[(3 * a + ar) * em + 3 * b + bc];
                        }
                    }
                } else {
                    let tail = row_start[3 * i] + 3;
                    // Present by construction of the pattern (j is a co-member of this element, j > i).
                    let off = col[tail..row_start[3 * i + 1]].binary_search(&(3 * j)).unwrap_or(0);
                    for ar in 0..3 {
                        let s = row_start[3 * i + ar] + (3 - ar) + off;
                        for bc in 0..3 {
                            val[s + bc] += ke.k[(3 * a + ar) * em + 3 * b + bc];
                        }
                    }
                }
            }
        }
    }
    if let Some(index) = non_finite {
        return Err(FeaError::Solve(SolveRefusal::NonFinite { what: "triplet", index }));
    }
    let k = SymCsr::from_parts(n, row_start, col, val)?;
    Ok(Assembled { k, dofs: n, elements, recalled: d.recalled(), bytes })
}
