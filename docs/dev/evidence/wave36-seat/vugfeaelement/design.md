# VUGFEAELEMENT (plan arc A3, FEA-ELEMENT; LEDGER SR1330) — design for MEASURE

Executor vugfeaelement, worktree /home/user/exec/vugfeaelement, branch exec-rmbp-vugfeaelement, cut 06d7d2f35 (measured:
`git log --oneline -1` = `06d7d2f35 cad: the analysis line: merge the sparse solver (SR1324) onto the materials library
(SR1323)`, `git status --short | wc -l` = 0).

## ALIGN:

(a) CODEX handler: **Vug** (docs/CODEX.md §2: `Vug | 3D | Fusion 360, Cura | The Sculptor. CAD viewing, editing, and
CAM/Slicing`). This arc serves "editing" and Peter's 2026-12-03 request verbatim ("don't forget to add materials analysis so
that designs can be tested in software"): the finite-element layer a linear static study (plan §3.2, A5) is built from.
Seam: `shared-core`.

(b) BP-shape-2 (`docs/dev/blueprint/shape.md:14`) / BP-handlers-4 (`docs/dev/blueprint/handlers.md:16`) / R104: the
capability is ONE new core, **`unaos/libs/cad/fea_core`** (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`; deps by path
`geom_core` and `material_core` with `default-features = false`, and `libm` for the one `sqrt` von Mises needs, MATH-ONE
SR362, already in Cargo.lock as geom_core's). The two callers, both through the face core `vugface_core` (plan RD-1: F1
creates it, F2 links it into user-vug with alloc, F4 is the study face) and through fea_core's own A5 study layer, never by
a face's own code:
  - host face `vessels/vug-view` -> vugface_core (F4) -> fea_core;
  - UnaOS face `unaos/crates/user-vug` -> vugface_core (F4, after F2) -> the SAME fea_core calls. (Measured by the plan
    §1.0: user-vug links only una-abi today, `unaos/crates/user-vug/Cargo.toml:51-52`; nothing in this arc touches it.)
  What each face will call and show (F4, drawn once by vugface_core, identical on both): `von_mises(&[f64; 6])` per
  stress point for the field band and the worst-point value; `principal(&[f64; 6])` for a picked point's s1 >= s2 >= s3
  and their directions; `FeaError`'s names drawn at the element / node they carry (`ElementInverted { element, .. }`
  highlights that element, `NodeOutOfRange`, `NonFinite`, `Material(MaterialField { id, field })` on the material row,
  `Solve(TooLarge { .. })` with the budget); `Assembled::recalled` printed as "recalled" beside every result built from a
  recalled figure (material_core's rule carried through). The A5 study (inside fea_core) calls `assemble`,
  `body_force`, `face_traction`, `face_pressure`, `gauss_stress` and `T10_FACES` / `T4_FACES`; F4 does not call those
  directly. Until A5 / F4 land, the API below is what they link; this arc adds NOTHING to a face.
  - Lines outside the core in THIS arc: NONE of code. Outside `unaos/libs/cad/fea_core/**` the diff is bookkeeping only:
    the root `Cargo.toml` member line (beside its cad siblings, `Cargo.toml:56-68`), `Cargo.lock` (as cargo writes it),
    `unaos/libs/cad/README.md` (one row), `docs/dev/LEDGER.md` (one row at the END), the evidence dir
    `docs/dev/evidence/wave36-seat/vugfeaelement/`. No kernel, no unaos/crates, no handlers/vug, no vessels/vug-view, no
    material_core, no geom_core, no volmesh_core file; no docs/dev/exec-branches.txt (rule 21).
  - No private stand-in: D comes from `material_core::Material::stiffness()` (`material_core/src/matrix.rs:157`) and
    `material_core::rotate_stiffness` (`:216`); the sparse matrix is `geom_core::linalg::SymCsr::from_full_triplets`
    (`geom_core/src/linalg.rs:401`); principal stresses are `geom_core::linalg::jacobi_sym` (`:42`); the Jacobian is
    `geom_core::Mat3` (`mat.rs:14`, `determinant` :44, `inverse` :48); the tests' solves are `EnvelopeFactor`
    (`linalg.rs:712`) and `solve_pcg` (`:853`); the tests' perturbations are `geom_core::linalg::SplitMix64` (`:212`). No
    eigen solver, no Cholesky, no CSR, no matrix type, no mesh type of fea_core's own.

(c) Rows kept, each checked against this diff:
  - BP-shape-2: one no_std core under unaos/libs/cad, a ROOT-workspace member like its siblings; the kernel does not link
    it (no kernel Cargo.toml change) — kept.
  - BP-shape-4 (neutral names): subsystem names only — kept. BP-shape-10 (deps): geom_core, material_core (in-tree),
    libm (already the one f64 math) — no new crates.io crate — kept. BP-shape-11: `SPDX-License-Identifier:
    LGPL-3.0-or-later` exactly as the cad siblings — kept.
  - BP-handlers-4: one core both faces link via vugface_core; nothing face-only built — kept.
  - BP-vug-1 (f64): every coordinate, matrix and load is f64; no f32 — kept.
  - BP-vug-2 (one Tol): the ONE geometric comparison in the core — "does each T10 mid-edge node sit on its edge midpoint"
    (it picks the straight-sided 4-point rule vs the curved 11-point rule) — takes the caller's `Tol` (`|m - (a+b)/2| <=
    tol.lin`). Every other check is exact: det J > 0 (strict sign, no epsilon), finiteness, index ranges; the element matrix
    is written once per (i <= j) pair and mirrored, so it is BITWISE symmetric and `from_full_triplets` is called with
    `rel_tol = 0.0` (an exact symmetry check, no epsilon). Test tolerances live in the tests, measured then pinned — kept.
  - BP-vug-4 (pure): value in, value or named refusal out; no I/O, no clock, no hash map, no static; `default-features =
    false` honest (`std = []` seam only, nothing std-gated: geom_core / material_core spelling) — kept.
  - BP-vug-3, -5, -6, -7: not touched (no Make, scan, format or Vein code).
  - vug.md: NO new blueprint invariant (an existing-shape core inside BP-vug-1/2/4; the Voigt / engineering-shear
    convention is material_core's, which fea_core matches and pins by a test). vug.md is NOT edited unless the seat asks;
    the SR1323 precedent was one clause on §1's "The program" line (`docs/dev/blueprint/vug.md:7`, which lists the CAD
    cores): the edit would be one exact-substring insert of `fea_core` after the `material_core (...)` parenthesis.

(d) LAWS: §0 (invent nothing: every reference value carries its source), §3 (blueprint front gate, one arc, commit on the
executor branch, never stash / rewrite, ledger row at the end, dependencies built in UnaOS, licence), §4 (Opus executor,
builds and proves its own fixture, no battery), §5 (verification from execution: go-red by mutation; `cmd > log 2>&1; echo
rc=$?`; counts with their sha; count before "all"), §8 R131 (this design before the code). HEAD rules 18-21.

## Measured at the cut (06d7d2f35)

- No element code exists: content search of `unaos/libs/cad/**/*.rs` for `tetra|gauss|von.?mises|quadrature|shape.?fn|
  principal` (case-insensitive) hits only prose and brep_core's 1D Gauss-Legendre (`brep_core/src/quad.rs:1`, 16- and
  4-point on [-1, 1], for mass and fillet integrals). A tetrahedral / triangular symmetric rule is a different table (points
  in volume / area coordinates), and fea_core does not depend on brep_core, so it is not a copy. No `fea_core` directory.
- material_core (SR1323): `Material::stiffness() -> Result<Derived<Voigt6>, MaterialError>` (matrix.rs:157) runs `check()`
  and refuses `MaterialField { id, field }` for an absent constant (steel-a36 and ss-304 carry `poisson` absent:
  library.rs:61-67); Voigt order [xx, yy, zz, yz, zx, xy], ENGINEERING shear strain (matrix.rs:1-4); `Derived { value,
  recalled }` (matrix.rs:30); `rotate_stiffness(&Voigt6, &Mat3)` with `v_part = r v_mat` (matrix.rs:211-216).
- geom_core (SR1324): `SymCsr::from_full_triplets(n, &[(usize, usize, f64)], rel_tol, budget)` (linalg.rs:401, refuses
  `Asymmetric`, `OutOfRange`, `NonFinite`, `TooLarge` checked before allocating); `SymCsr::{n, nnz, row, mul}`;
  `EnvelopeFactor::{factor, solve}`; `solve_pcg` with `Precond::Jacobi3` (needs n % 3 == 0, node-major blocks);
  `SolveRefusal` (pub fields, so fea_core can return `TooLarge` for its OWN triplet buffer under the same name);
  `jacobi_sym(a, n)` ascending; `Mat3 { cols }` column-major, `determinant`, `inverse`; `SplitMix64`.
- No pub fn is missing from either core for this arc.
- Baselines (to run before the first edit; the plan measured the ten cad crates 381 / 0 and vug-view 144 / 0 at
  99a98dab6): `cargo test -p geom_core -p material_core` (the two crates fea_core depends on; I touch neither), names
  saved; after the arc the same command's name set must be identical.

## The mechanism I extend, and what I will not duplicate

- Extends: material_core's D (as given, and rotated by `rotate_stiffness` for a build orientation) and geom_core's sparse
  assembly (`from_full_triplets`), byte budget and `SolveRefusal`, `jacobi_sym`, `Mat3`. Nothing in either core changes.
- Not duplicated: no constitutive formula (D is material_core's), no eigen solver, no Cholesky / CSR / CG, no matrix or
  vector type, no tolerance of its own, no mesh type and no mesher (volmesh_core, arc A4, owns the mesh: fea_core takes node
  coordinates `&[Vec3]` and a flat connectivity `&[usize]` of stride 4 or 10, the neutral seam any mesher can hand over),
  no supports, no global solve of a part (A5), no nodal averaging or estimate (A5 / A6).
- Data and locks: none shared; every fn is pure over its arguments; no static, no interior mutability.

## Files and the shape of each change

1. `unaos/libs/cad/fea_core/Cargo.toml` — new, material_core's manifest shape: edition 2024, LGPL-3.0-or-later; deps
   `geom_core = { path = "../geom_core", default-features = false }`, `material_core = { path = "../material_core",
   default-features = false }`, `libm = { version = "0.2", default-features = false }`; `default = ["std"]`, `std = []`.
2. `src/lib.rs` — CHARTER doc (`Vug — shared-core`), `#![no_std]`, `#![forbid(unsafe_code)]`, `extern crate alloc`,
   modules, re-exports, and the refusal type:
   `pub enum FeaError` (`Clone, Debug, PartialEq`; `Display` naming each):
   - `ElementInverted { element: usize, point: usize, det_j: f64 }` — det J not > 0 (or not finite) at quadrature point
     `point` of element `element` (the brief's `ElementInverted { element }` plus the point and the value, so a face can
     say where and how far);
   - `Material(MaterialError)` — material_core's refusal passed through whole (`MaterialField { id, field }` for a material
     lacking Poisson's ratio arrives intact);
   - `Solve(SolveRefusal)` — geom_core's refusal passed through from assembly (`TooLarge`, `Asymmetric`, `OutOfRange`);
   - `NodeOutOfRange { element: usize, slot: usize, node: usize, nodes: usize }`;
   - `NonFinite { what: &'static str, index: usize }` — "node" (a coordinate), "load", "displacement";
   - `RepeatedNode { element: usize, node: usize }` — one element naming a node twice (beyond the brief's list: a repeated
     corner is caught by det J, a mid-node repeating a corner is not);
   - `Connectivity { len: usize, stride: usize }` — the flat connectivity is not a whole number of elements;
   - `Dimension { what: &'static str, expected: usize, got: usize }` — an element fn given the wrong number of node
     coordinates or displacement values.
3. `src/quad.rs` — `pub struct Rule { pub name: &'static str, pub degree: u32, pub points: &'static [([f64; 4], f64)],
   pub source: &'static str }`: barycentric (volume / area) coordinates and weights summing to 1 (the caller multiplies by
   the volume / area through det J). Tetrahedron:
   - `TET1` centroid, degree 1;
   - `TET4` degree 2, the four points (a, b, b, b) and permutations, a = (5 + 3√5)/20 = 0.5854101966249685, b = (5 −
     √5)/20 = 0.1381966011250105, weights 1/4 (Hammer, Marlowe & Stroud, Math. Tables Aids Comput. 10 (1956) 130-137;
     Zienkiewicz, Taylor & Zhu, The Finite Element Method: Its Basis and Fundamentals, 6th ed., Table 5.4);
   - `TET5` degree 3, centroid −4/5 and (1/2, 1/6, 1/6, 1/6) permutations 9/20 (same sources);
   - `TET11` degree 4, Keast, Comput. Methods Appl. Mech. Eng. 55 (1986) 339-348, rule 4 (normalised to volume 1):
     centroid −148/1875, (11/14, 1/14, 1/14, 1/14) permutations 343/7500, (a, a, b, b) permutations 56/375 with a = (1 +
     √(5/14))/4 = 0.3994035761667992, b = (1 − √(5/14))/4 = 0.1005964238332008.
   Triangle (faces): `TRI1` degree 1; `TRI3` (2/3, 1/6, 1/6) permutations, weights 1/3, degree 2 (Strang & Fix 1973,
   Table 4.1); `TRI6` degree 4, Dunavant, IJNME 21 (1985) 1129-1148, (0.445948490915965 pair, 0.108103018168070) weight
   0.223381589678011 and (0.091576213509771 pair, 0.816847572980459) weight 0.109951743655322 (the published 15-digit
   figures, as printed). Each degree is PROVEN by the monomial test, not asserted by the comment.
   Which rule each integral uses, and why it is sufficient (the integrand's polynomial degree in the natural coordinates):
   - T4 stiffness: B constant, J constant -> degree 0 -> `TET1` exact.
   - T10 stiffness, straight-sided (every mid-node on its edge midpoint within `tol.lin`): J constant, B linear, D constant
     -> Bᵀ D B det J has degree 2 -> `TET4` exact. Curved (isoparametric, a mid-node off its midpoint): the integrand is
     rational, no rule is exact; `TET11` (the plan's 11-point choice), and it integrates ∇N_i det J = adj(J)ᵀ ∇_ξ N_i
     (degree 2 + 1 = 3) exactly, which is what makes the curved patch test pass (tested).
   - Body force ∫ N_i b dV: T4 degree 1 -> `TET4` (exact; the T4 gets the same point set, cost is nil); straight T10 N_i
     degree 2 -> `TET4` exact; curved T10 N_i det J degree 5 -> `TET11` (not exact per node; the TOTAL Σ_i = ∫ det J,
     degree 3, IS exact because Σ N_i = 1).
   - Face traction ∫ N_i t dA on a flat 3- or 6-node face: degree <= 2 -> `TRI3` exact. A fixed-vector traction on a
     curved 6-node face has a non-polynomial |x_ξ × x_η|: `TRI6`, stated approximate.
   - Follower pressure −p ∫ N_i (x_ξ × x_η) dξ dη on a 6-node face: N_i degree 2, each tangent degree 1, the cross product
     degree 2 -> degree 4 -> `TRI6` exact, flat or curved (the pressure follows the curved normal exactly).
4. `src/shape.rs` — volume coordinates L0 = 1 − ξ − η − ζ, L1 = ξ, L2 = η, L3 = ζ.
   `pub enum Order { T4, T10 }` (`nodes() -> 4 | 10`); `pub struct Shape { pub n: [f64; 10], pub dn: [[f64; 3]; 10],
   pub count: usize }` (dn = ∂N/∂(ξ, η, ζ)); `pub fn shape(order, xi: [f64; 3]) -> Shape`. T4: N_i = L_i. T10 (C3D10 order,
   the order volmesh_core emits): corners N_i = L_i (2 L_i − 1), i = 0..3; mid-edge N = 4 L_a L_b for 4:(0,1) 5:(1,2)
   6:(2,0) 7:(0,3) 8:(1,3) 9:(2,3) (`pub const T10_EDGES: [(usize, usize); 6]`). Faces: `pub fn face_shape(nodes: 3 | 6,
   s: [f64; 2]) -> ([f64; 6], [[f64; 2]; 6])` (Tri3 linear; Tri6 corners 0,1,2 then mid 3:(0,1) 4:(1,2) 5:(2,0)).
   `pub const T4_FACES: [[usize; 3]; 4]`, `pub const T10_FACES: [[usize; 6]; 4]` — each face's local nodes ordered so the
   right-hand normal points OUT of a positively oriented element: [0,2,1,6,5,4], [0,1,3,4,8,7], [1,2,3,5,9,8], [0,3,2,7,9,6]
   (tested: outward for every face).
5. `src/element.rs` —
   - `pub fn jacobian(coords: &[Vec3], dn: &[[f64; 3]]) -> Mat3` (J_ij = Σ_k x_k,i ∂N_k/∂ξ_j, as columns of geom_core's
     column-major Mat3);
   - `pub fn is_straight(coords: &[Vec3], tol: Tol) -> bool` (T10: every mid-node within tol.lin of its edge midpoint);
   - `pub struct BMatrix { pub b: [[f64; 30]; 6], pub cols: usize, pub det_j: f64 }`; `pub fn b_matrix(order, coords,
     xi, element, point) -> Result<BMatrix, FeaError>`: ∇_x N = J⁻ᵀ ∇_ξ N; rows in material_core's Voigt order [xx, yy, zz,
     yz, zx, xy] with ENGINEERING shear: row 3 (yz) = ∂v/∂z + ∂w/∂y, row 4 (zx) = ∂w/∂x + ∂u/∂z, row 5 (xy) = ∂u/∂y + ∂v/∂x;
     columns node-major (u_k, v_k, w_k) = 3k, 3k+1, 3k+2; det J not > 0 or not finite refuses `ElementInverted`.
   - `pub struct ElementMatrix { pub n: usize, pub k: Vec<f64> /* row-major n x n */, pub rule: &'static Rule }`;
     `pub fn stiffness(order, coords: &[Vec3], d: &Voigt6, element: usize, tol: Tol) -> Result<ElementMatrix, FeaError>`:
     Ke = Σ_q w_q Bᵀ D B det J (the volume-coordinate weights carry 1/6 of the reference volume), the rule chosen as §3
     says; each (i <= j) entry computed once and mirrored (bitwise symmetric).
   - `pub fn volume(order, coords, element, tol) -> Result<f64, FeaError>` (Σ w det J / 6 on the stiffness rule).
   - `pub struct GaussStress { pub point: Vec3, pub strain: [f64; 6], pub stress: [f64; 6] }`; `pub fn gauss_stress(order,
     coords, d, u: &[f64], element, tol) -> Result<Vec<GaussStress>, FeaError>`: at the stiffness rule's points, strain = B
     u (engineering shear), stress = D strain; `u` is the element's 3·nodes values, node-major.
6. `src/load.rs` — consistent nodal loads, each returning the element's or face's 3·nodes vector, node-major:
   - `pub fn body_force(order, coords, b: Vec3 /* force per volume N/mm^3, e.g. rho g */, element, tol)` — gravity is `b =
     rho g` with rho from `Material::density()` (t/mm³) and g in mm/s² (plan §3.1 units);
   - `pub fn face_traction(coords: &[Vec3] /* 3 or 6 face nodes */, t: Vec3 /* MPa */)`;
   - `pub fn face_pressure(coords: &[Vec3], p: f64 /* MPa, positive INTO the body, plan §3.2 */)` — f_i = −p ∫ N_i (x_ξ ×
     x_η) dξ dη with the face's nodes ordered outward (the T4_FACES / T10_FACES order), the follower form.
   Each refuses `NonFinite` on a coordinate or load and `Dimension` on a node count other than 3 / 6 (faces) or 4 / 10.
7. `src/assemble.rs` —
   - `pub fn constitutive(m: &Material, build: Option<&Mat3>) -> Result<Derived<Voigt6>, FeaError>`: `m.stiffness()`
     (a `MaterialField` passes through as `FeaError::Material`), then `rotate_stiffness` when a build orientation is given;
     `recalled` carried.
   - `pub struct Assembled { pub k: SymCsr, pub dofs: usize, pub elements: usize, pub recalled: bool, pub bytes: usize }`;
     `pub fn assemble(order, nodes: &[Vec3], cells: &[usize], d: &Derived<Voigt6>, tol: Tol, budget: usize) ->
     Result<Assembled, FeaError>`: validate first (`Connectivity`, every coordinate finite -> `NonFinite { "node" }`, every
     index -> `NodeOutOfRange`, `RepeatedNode`); DOF numbering NODE-MAJOR, dof(node, c) = 3·node + c, n = 3·nodes.len()
     (so `Precond::Jacobi3`'s 3x3 nodal blocks are the node blocks); the triplet buffer's bytes (elements x (3·nodes)² x 24)
     checked against `budget` BEFORE it is allocated (`Solve(TooLarge { n, bytes, budget })`, geom_core's own name), the
     rest of the budget handed to `from_full_triplets(n, &triplets, 0.0, budget − triplet_bytes)` whose refusals pass
     through as `Solve(..)`; element triplets pushed in element order, local (a, b) row-major, so the sums are a function
     of the input alone; `recalled = d.recalled`; `bytes` the peak the call allowed itself.
8. `src/stress.rs` — `pub fn von_mises(s: &[f64; 6]) -> f64` = sqrt(((sxx − syy)² + (syy − szz)² + (szz − sxx)²)/2 +
   3 (syz² + szx² + sxy²)) (von Mises 1913; the invariant form of plan §3.2's principal formula); `pub struct Principal {
   pub values: [f64; 3] /* s1 >= s2 >= s3 */, pub directions: [Vec3; 3] }`; `pub fn principal(s: &[f64; 6]) -> Principal`
   by `geom_core::linalg::jacobi_sym` on the 3x3 tensor [[sxx, sxy, szx], [sxy, syy, syz], [szx, syz, szz]] (stress shear
   components are tensor components; only STRAIN carries the engineering factor 2), reversed to descending.
9. `tests/common/mod.rs` — the test-only mesh generator (no mesher in the arc): a box nx x ny x nz of cubes, each split into
   the six Kuhn tetrahedra about its main diagonal (conforming across cubes, every element positively oriented by
   construction and asserted), optional deterministic interior-node distortion by SplitMix64; T10 by adding one node per
   unique edge (a `BTreeMap<(lo, hi), index>` in the test, C3D10 order), optional curving of interior mid-nodes off their
   midpoints; a Dirichlet helper that partitions the assembled `SymCsr` by its rows into free / prescribed DOFs, forms
   K_ff (upper triplets) and f_f − K_fp u_p (via `mul`), and solves on `EnvelopeFactor` (and `solve_pcg` Jacobi3 as the
   cross-check) — test code, the supports themselves are A5's.
10. Root `Cargo.toml`: one member line after material_core's. `Cargo.lock`: as cargo writes it. `unaos/libs/cad/README.md`:
    one row. `docs/dev/LEDGER.md`: SR1330 at the END (rule 20: owner `rmbp (Vug)`, status `fixed-unflown — ...`, evidence
    `docs/dev/evidence/wave36-seat/vugfeaelement/`). Evidence dir: this design, baseline / after logs, go-red logs, the
    no_std check and its go-red, gates log, ledger-check counts, the printed measurements.

## Tests (each reference and its source named in the test's comment; each tolerance measured, then pinned; one go-red by
mutation per table, logged .txt, file restored byte-identical by sha256)

1. `tests/quadrature.rs` — every tet rule against ∫ L0^a L1^b L2^c L3^d dV = a! b! c! d! 3! V / (a+b+c+d+3)! (Eisenberg &
   Malvern, IJNME 7 (1973) 574-575) for every monomial of total degree <= its degree, and at least one monomial of degree
   +1 MISSED (so the stated degree is the rule's exact maximum); every triangle rule against a! b! c! 2! A / (a+b+c+2)!;
   weights sum to 1, points barycentric.
2. `tests/shape.rs` — partition of unity and Σ ∂N/∂ξ = 0 at random points; N_k(node j) = δ_kj at the C3D10 node positions
   (node k = 4..9 at the midpoint of T10_EDGES[k−4]); linear completeness Σ N_k x_k = x; dn against a central difference.
3. `tests/convention.rs` — the Voigt / engineering-shear convention PROVEN: on a distorted T4 and T10, the pure shear field
   u = (γ y, 0, 0) gives strain exactly [0, 0, 0, 0, 0, γ] (engineering γ_xy = γ, not γ/2) at every quadrature point, and
   with S235's D from material_core the stress [0, 0, 0, 0, 0, G γ], G = E / (2 (1 + ν)) (Timoshenko & Goodier §3); the
   same for yz and zx; a general linear field u = G x gives ε = (G_xx, G_yy, G_zz, G_yz + G_zy, G_zx + G_xz, G_xy + G_yx).
4. `tests/stiffness.rs` — one T4, one straight T10, one curved T10 (irregular, not a reference tet): Ke bitwise symmetric;
   eigenvalues by jacobi_sym: exactly six below 1e-10 x max (the measured ratio printed and pinned), the rest > 0; ‖Ke t‖ and
   ‖Ke r‖ for the three translations and three infinitesimal rotations r = ω × x, relative to ‖Ke‖ ‖u‖, below the measured
   pinned bound; refusals by name: an inverted element (two nodes swapped) and a flat one refuse `ElementInverted {
   element: <given index>, .. }`, a NaN coordinate `NonFinite`, `Dimension`; `constitutive` on steel-a36 refuses
   `Material(MaterialField { id: "steel-a36", field: Poisson })`.
5. `tests/orthotropic.rs` — a transversely isotropic fixture (material_core `Transverse`, source "test fixture"), R a
   quarter turn (about x, and about an oblique axis): Ke(R·element, rotate_stiffness(D, R)) = P Ke(element, D) Pᵀ, P =
   diag(R, ..., R) per node, for T4 and T10 (measured, pinned); `constitutive(m, Some(&R))` equals `rotate_stiffness`.
6. `tests/loads.rs` — body force sums to b V (gravity: S235 rho 7.85e-9 t/mm³ x 9810 mm/s² x V, material_core's density),
   T4 V/4 per node, T10 corners −V/20 and mid-edges V/5 (from the Eisenberg-Malvern formula: ∫ L_i (2 L_i − 1) = V/5 − V/4,
   ∫ 4 L_a L_b = V/5); uniform traction on a flat 6-node face: corners 0, mid-edges 1/3 each of t A (asserted); 3-node face
   1/3 each; pressure on a flat face sums to −p n A; follower pressure on a CURVED 6-node face (mid-nodes lifted along z):
   the z-sum equals −p x the projected (xy) area exactly (the projected boundary is the straight triangle), and on the four
   curved faces of a curved T10 (T10_FACES) the net force of a uniform pressure is zero (closed surface, Gauss); every face
   in T4_FACES / T10_FACES has an outward normal.
7. `tests/patch.rs` — the PATCH TEST (Irons & Razzaque 1972; Zienkiewicz-Taylor-Zhu §9): a unit cube of 3 x 3 x 3 Kuhn cubes
   (162 tets), interior nodes distorted; T4, straight T10 and curved T10 (interior mid-nodes moved off their midpoints); a
   full linear field u = a + G x imposed on the boundary nodes; the interior solved by the envelope road (and PCG Jacobi3
   as cross-check): interior displacement relative error and the Gauss-point stress = D ε (constant) everywhere, measured,
   pinned (target 1e-10 relative).
8. `tests/bar.rs` — a uniaxial bar 10 x 10 x 100 mm of 1 x 1 x 5 cubes (T4 and T10), end x = 0 held in u_x only plus the
   three point DOFs that remove the rigid modes without restraining the Poisson contraction, an end load P on x = L by
   `face_traction`: every node reproduces u_x = σ x / E, u_y = −ν σ y / E, u_z = −ν σ z / E with σ = P / A (exact for both
   elements, linear field), every Gauss stress = (σ, 0, 0, 0, 0, 0); measured, pinned (target 1e-10).
9. `tests/cantilever.rs` — the documented bad example: L 100, b = h 10 mm, E 200 GPa, ν 0.3, tip load P = 100 N on the tip
   face (`face_traction`), root face fully fixed, a mesh of 10 x 1 x 2 cubes (two elements through the thickness): Euler-
   Bernoulli PL³/(3EI) = 0.2000 mm, Timoshenko + PL/(kGA), k = 5/6, = 0.20156 mm (plan §3.3); the T4 tip deflection is
   PRINTED with its factor against Euler-Bernoulli (the plan expects tens of percent under) and asserted worse than T10; the
   T10 on the same nodes is asserted within the bound I measure and pin (printed).
10. `tests/stress.rs` — principal of Q diag(s1, s2, s3) Qᵀ (Q a fixed rotation) returns s1 >= s2 >= s3 and the columns of
    Q up to sign; von Mises: uniaxial σ -> |σ|, pure shear τ -> √3 τ, hydrostatic -> 0, and equal to the principal form
    sqrt(((s1−s2)² + (s2−s3)² + (s3−s1)²)/2) on random tensors (measured, pinned).
11. `tests/assembly.rs` — a one-element assembly equals Ke at dofs 3·node + c bit for bit (node-major numbering, nodes
    numbered out of order); `recalled` true for S235 (builtin, Recalled) and false for a `Checked` fixture; refusals:
    `Connectivity`, `NodeOutOfRange`, `NonFinite { "node" }`, `RepeatedNode`, `ElementInverted` naming the element index
    inside a multi-element mesh, `Solve(TooLarge)` for the triplet buffer and from `from_full_triplets` (budgets just
    under each), all before any partial answer.
12. `tests/determinism.rs` — the same input assembled, loaded and recovered twice gives the same bits (K rows, loads,
    Gauss stresses compared by `to_bits`).
13. no_std: `cargo check -p fea_core --no-default-features` rc 0; go-red a `println!` planted in lib.rs (rc != 0), restored
    by sha256.

## Guards and order

- Before the first edit: `free -m` >= 6000 MB available; `cargo test -p geom_core -p material_core` (names saved);
  `./arroyo gates` baseline; `bash unaos/scripts/ledger-check.sh` RED count before.
- Env per the brief (CARGO_TARGET_DIR=/root/unaos-bench/scratch/cloud/wave36/tgt-vugA, CARGO_INCREMENTAL=0, DEBUG=0,
  JOBS=2, TMPDIR scratch), `timeout 3000`, ONE cargo run at a time, never end a turn with a run in flight.
- After: `cargo test -p fea_core`, `cargo test -p geom_core -p material_core` (name set identical to baseline), the no_std
  check, `./arroyo gates` (deps the known red), ledger-check RED count after (the row adds none).
- Commit `cad: VUGFEAELEMENT — add fea_core, the T4 / T10 element layer (shape, B, Gauss rules, Ke, loads, assembly,
  Gauss-point stress)`, body = this design + the ledger row + the MEASURE line; no push; refs made: exec-rmbp-vugfeaelement.

## What the next arcs need from this one

- A5 FEA-STATIC: `assemble` -> `SymCsr` (node-major, so `Precond::Jacobi3` applies), `body_force` / `face_traction` /
  `face_pressure` with `T10_FACES` to find faces, `EnvelopeFactor` / `solve_pcg` on the reduced system it builds from its
  supports, `gauss_stress`, `von_mises`, `principal`; `Assembled::recalled` to its result line.
- A4 VOLMESH-SWEEP: emit C3D10 node order and positively oriented elements (det J > 0, else `ElementInverted` names the
  element), mid-nodes on the true curve (fea_core takes the 11-point rule for them).

## MEASURE (the seat, verbatim first line) and how each condition was built

MEASURE: PASS — SR1330 adds fea_core's element layer: T4 and T10 shape functions in the C3D10 order, the strain-displacement matrix in material_core's Voigt order with engineering shear proven by test, tetrahedron and triangle Gauss rules whose exactness is proven by monomials with the rule for each integrand justified by its degree, element stiffness mirrored to bitwise symmetry, consistent body, traction and follower-pressure loads, node-major assembly through geom_core's SymCsr under the byte budget with the recalled flag carried, and Gauss-point stress with von Mises and principal values by geom_core's eigen solver.

- (a) tests/order.rs `c3d10_node_and_face_order_are_the_literals`: T10_EDGES, T10_FACES and T4_FACES against arrays written out
  literally, a hand-built reference T10 whose N_k(node j) = δ_kj, every face outward, face mid-nodes 3:(0,1) 4:(1,2) 5:(2,0);
  the comment says volmesh_core pins the same literals. Go-red: gored/order.txt.
- (b) tests/stiffness.rs `the_rule_switch_is_continuous_at_the_tolerance`: a mid-node off its midpoint by 0.5 Tol (TET4) and
  by 2 Tol (TET11): the matrices agree to 2.5e-6 relative (straight vs 2 Tol 3.4e-6), pinned 1e-5.
- (c) tests/cantilever.rs: two refinements printed and pinned (cantilever-measure.txt): 10x1x2 cubes (120 tets) T4 0.07347 mm
  = 0.367 x EB, T10 0.19788 mm = 0.9818 x Timoshenko (-1.82 %); 20x2x4 (960 tets) T4 0.13582 mm = 0.679 x EB, T10 0.19949 mm
  = 0.9897 x Timoshenko (-1.03 %). Stated bound: T10 on 20x2x4 within 1.1 % of Timoshenko, converging from below.
- (d) accepted as designed.
- (e) docs/dev/blueprint/vug.md §1 program line: one exact-substring insert after the material_core clause (before / after in
  vug-line7-before.txt / vug-line7-after.txt and the commit body).
- (f) material_core, geom_core, volmesh_core untouched; rule 20 row; exec-branches.txt untouched.

Named refinements beyond the passed text (no change of mechanism): `face_shape(quadratic: bool, st)` in place of
`face_shape(nodes: 3 | 6, ..)`; a 6-node face's traction is integrated on TRI6 (exact on a flat face, degree 4 >= 2, so no Tol
is needed to tell flat from curved) where the design said TRI3 for a flat 6-node face; `quad::tet_rules()` /
`quad::tri_rules()` list the rules for the tests; go-reds for assembly and cantilever were re-chosen so the red is the test's
own assertion (the first choices reddened by an arithmetic-overflow panic and a singular solve).
