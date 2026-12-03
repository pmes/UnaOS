// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! `fea_core` — the finite-element layer a Vug study runs on (VUGFEAELEMENT, LEDGER SR1330; plan arc A3).
//!
//! CHARTER: Vug — shared-core. Vug (`handlers/vug`, CODEX §2 3D, "CAD viewing, editing, and CAM/Slicing") owns CAD and
//! its materials analysis; this crate is the part both faces link through the face core (BP-handlers-4, BP-vug-4):
//! pure, f64 (BP-vug-1), its one geometric comparison taking the caller's `Tol` (BP-vug-2).
//!
//! * [`shape`]: the 4-node (T4) and 10-node (T10) tetrahedron in volume coordinates, T10 in the C3D10 node order
//!   (mid-edge nodes 4:(0,1) 5:(1,2) 6:(2,0) 7:(0,3) 8:(1,3) 9:(2,3)), the 3- and 6-node faces, the outward face tables.
//! * [`quad`]: the tetrahedron and triangle Gauss rules with their sources; each rule's degree is proven by the
//!   monomial tests (tests/quadrature.rs), and which rule integrates which integrand is argued by its degree there.
//! * [`element`]: the Jacobian, the strain-displacement matrix B in material_core's Voigt order [xx, yy, zz, yz, zx, xy]
//!   with ENGINEERING shear strain (tests/convention.rs proves it), the element stiffness Σ w Bᵀ D B det J mirrored to
//!   bitwise symmetry, the element volume and the Gauss-point strain and stress.
//! * [`load`]: consistent nodal loads: a body force (gravity = ρ g), a traction on a 3- or 6-node face, and a pressure
//!   that follows the (curved) face normal.
//! * [`assemble`]: D from material_core (rotated by a build orientation), and the element triplets into geom_core's
//!   `SymCsr` through `from_full_triplets`, node-major DOF (3 per node), under the caller's byte budget, with
//!   material_core's `recalled` carried to the assembled model.
//! * [`stress`]: von Mises and the principal stresses (geom_core's `jacobi_sym`).
//!
//! Every unsupported input is a named [`FeaError`], never a wrong number and never a panic.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod assemble;
pub mod element;
pub mod load;
pub mod quad;
pub mod shape;
pub mod stress;

use core::fmt;

pub use assemble::{Assembled, assemble, constitutive};
pub use element::{BMatrix, ElementMatrix, GaussStress, b_matrix, gauss_stress, is_straight, jacobian, stiffness, volume};
pub use load::{body_force, face_pressure, face_traction};
pub use quad::Rule;
pub use shape::{Order, Shape, T4_FACES, T10_EDGES, T10_FACES, face_shape, shape};
pub use stress::{Principal, principal, von_mises};

pub use geom_core::linalg::SolveRefusal;
pub use material_core::MaterialError;

/// Why an element, a load or an assembly cannot be answered: the named refusal every fn returns.
#[derive(Clone, Debug, PartialEq)]
pub enum FeaError {
    /// det J is not positive (or not finite) at quadrature point `point` of element `element`: the element is inverted,
    /// flat, or so curved that its map folds.
    ElementInverted { element: usize, point: usize, det_j: f64 },
    /// material_core's refusal, passed through whole (a material lacking Poisson's ratio arrives as `MaterialField`).
    Material(MaterialError),
    /// geom_core's refusal, passed through from assembly (`TooLarge`, `Asymmetric`, ...).
    Solve(SolveRefusal),
    /// Slot `slot` of element `element` names node `node`, past the `nodes` coordinates given.
    NodeOutOfRange { element: usize, slot: usize, node: usize, nodes: usize },
    /// A value that is not finite: `what` is "node" (a coordinate), "load" or "displacement", `index` the entry.
    NonFinite { what: &'static str, index: usize },
    /// Element `element` names node `node` twice.
    RepeatedNode { element: usize, node: usize },
    /// A flat connectivity of `len` entries is not a whole number of `stride`-node elements.
    Connectivity { len: usize, stride: usize },
    /// A count that does not match: `what` is "nodes", "face nodes" or "displacement".
    Dimension { what: &'static str, expected: usize, got: usize },
}

impl From<MaterialError> for FeaError {
    fn from(e: MaterialError) -> Self {
        FeaError::Material(e)
    }
}

impl From<SolveRefusal> for FeaError {
    fn from(e: SolveRefusal) -> Self {
        FeaError::Solve(e)
    }
}

impl fmt::Display for FeaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FeaError::ElementInverted { element, point, det_j } => {
                write!(f, "ElementInverted: element {} has det J = {} at quadrature point {}", element, det_j, point)
            }
            FeaError::Material(e) => write!(f, "{}", e),
            FeaError::Solve(e) => write!(f, "Solve: {:?}", e),
            FeaError::NodeOutOfRange { element, slot, node, nodes } => {
                write!(f, "NodeOutOfRange: element {} slot {} names node {} of {}", element, slot, node, nodes)
            }
            FeaError::NonFinite { what, index } => write!(f, "NonFinite: {} {}", what, index),
            FeaError::RepeatedNode { element, node } => write!(f, "RepeatedNode: element {} names node {} twice", element, node),
            FeaError::Connectivity { len, stride } => {
                write!(f, "Connectivity: {} entries is not a whole number of {}-node elements", len, stride)
            }
            FeaError::Dimension { what, expected, got } => {
                write!(f, "Dimension: {} expected {}, got {}", what, expected, got)
            }
        }
    }
}
