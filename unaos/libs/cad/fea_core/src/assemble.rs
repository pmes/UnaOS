// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! D from material_core, and the element stiffness triplets into geom_core's `SymCsr`.
//!
//! DOF numbering is NODE-MAJOR: dof(node, c) = 3 node + c, so geom_core's 3x3 block-Jacobi preconditioner
//! (`Precond::Jacobi3`) takes the nodal blocks. Each element matrix is bitwise symmetric (written once per i <= j and
//! mirrored), so `from_full_triplets` is called with `rel_tol = 0.0`: its symmetry check is exact, no epsilon.

use alloc::vec::Vec;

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
/// `NodeOutOfRange`, `RepeatedNode`. The triplet buffer's bytes (elements x (3 nodes)² x one triplet) are checked against
/// `budget` BEFORE it is allocated (`Solve(TooLarge)`, geom_core's name); the rest of the budget goes to
/// `SymCsr::from_full_triplets`, whose refusals pass through as `Solve(..)`. An element whose det J is not positive
/// refuses `ElementInverted` naming its index. Triplets go in element order, local (a, b) row-major: the sums are a
/// function of the input alone.
pub fn assemble(
    order: Order,
    nodes: &[Vec3],
    cells: &[usize],
    d: &Derived<Voigt6>,
    tol: Tol,
    budget: usize,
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
    let n = nodes.len().saturating_mul(3);
    let em = 3 * m;
    let count = elements.saturating_mul(em * em);
    let tsize = core::mem::size_of::<(usize, usize, f64)>();
    let triplet_bytes = count.saturating_mul(tsize);
    if triplet_bytes > budget {
        return Err(FeaError::Solve(SolveRefusal::TooLarge { n, bytes: triplet_bytes, budget }));
    }
    let mut t: Vec<(usize, usize, f64)> = Vec::with_capacity(count);
    let mut coords = [Vec3::ZERO; 10];
    for (e, c) in cells.chunks(m).enumerate() {
        for (slot, &node) in c.iter().enumerate() {
            coords[slot] = nodes[node];
        }
        let ke = stiffness(order, &coords[..m], &d.value, e, tol)?;
        for a in 0..em {
            let ra = 3 * c[a / 3] + a % 3;
            for b in 0..em {
                let rb = 3 * c[b / 3] + b % 3;
                t.push((ra, rb, ke.k[a * em + b]));
            }
        }
    }
    let lower = t.iter().filter(|&&(r, c, _)| r > c).count();
    let csr_bytes = count
        .saturating_mul(tsize)
        .saturating_add(SymCsr::assembly_bytes(n, count - lower))
        .saturating_add(SymCsr::assembly_bytes(n, lower));
    let k = SymCsr::from_full_triplets(n, &t, 0.0, budget - triplet_bytes)?;
    Ok(Assembled { k, dofs: n, elements, recalled: d.recalled, bytes: triplet_bytes.saturating_add(csr_bytes) })
}
