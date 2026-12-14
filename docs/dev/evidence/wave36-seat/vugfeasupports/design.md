# VUGFEASUPPORTS (LEDGER SR1349): the supports and loads a real part needs — design

Executor vugfeasupports, worktree /home/user/exec/vugfeasupports, branch exec-rmbp-vugfeasupports cut from b22ded29f
(git log -1: `b22ded29f cad: VUGFEASTREAM — ...`, status clean). Arc text: FEA-PIN + FEA-PRESCRIBED (owed by SR1333),
bearing / remote loads, FEA-RESULT-BYTES (owed by SR1342).

## ALIGN

(a) CODEX handler: **Vug** (docs/CODEX.md:45, §2: 3D, "CAD viewing, editing, and CAM/Slicing"). Materials analysis is
Vug's by Peter's request of 2026-12-03 ("don't forget to add materials analysis so that designs can be tested in
software"). Seam: **shared-core**.

(b) BP-shape-2 (docs/dev/blueprint/shape.md:14) / BP-handlers-4 (docs/dev/blueprint/handlers.md:16) / R104: the
capability lives in ONE `no_std` + `alloc` core, `unaos/libs/cad/fea_core` (`#![no_std]`, `#![forbid(unsafe_code)]`,
src/lib.rs:37-38; geom_core, material_core, volmesh_core by path, Cargo.toml). The two callers are the host face
`vessels/vug-view` and the ring-3 face `unaos/crates/user-vug`, both through `vugface_core` (plan RD-1, arc F4).
Measured at b22ded29f: NEITHER links fea_core today (content search of both Cargo.toml for fea_core / volmesh_core /
material_core / vugface: no hit; `unaos/libs/cad/` has no vugface_core), so this arc's public API is exactly what F4
links for BOTH faces. What each face will call and show (drawn by vugface_core, identical on both):
- `free_modes(&Study)` while supports are picked: the free motions in words ("free to slide along z; free to rotate
  about the axis along z through (15.000, 15.000, 2.500)") before any solve, now understanding every new support;
- NEW `cylinder(&VolMesh, Name, Tol) -> Result<Cylinder, FeaError>` when a face is picked for a pin or a bearing: the
  fitted axis and radius drawn at the hole, or `NotCylindrical` with its residual shown at the face;
- `roller_edges(&Study)`: the singular-suspect edges, now including a frictionless pin's rim where it qualifies;
- `run(&Study)`: the field, worst point, factor of safety, each support's reaction (now a pin's: the force a designer
  sizes a bolt by), the balance, NEW `work` (the energy identity's two terms), `Cost.bytes` as the memory figure (now a
  bound on the heap, result included), and every refusal at the face / support / load it names;
- `richardson(..)` over levels, unchanged.
No line lands outside the core: no face file, no kernel file, no unaos/crates file, no handlers/ or vessels/ file. The
only non-core files are the ledger row, the README row, the vug.md clause and the evidence dir.

(c) BP rows kept, each checked against this diff (not by range):
- BP-shape-2 / BP-handlers-4: everything lands in fea_core; no host-only or kernel-only copy.
- BP-shape-4: new names are subsystem words (Cylinder, Bearing, Remote, Moved), no board.
- BP-shape-10: no new dependency (geom_core `jacobi_sym` / `cholesky_solve`, libm already in Cargo.toml).
- BP-shape-11: new files carry the crate's SPDX LGPL-3.0-or-later header like their siblings.
- BP-vug-1: all geometry f64.
- BP-vug-2: every geometric comparison takes the study's `Tol`: the planarity and cylinder-fit residuals against
  `tol.lin`; a moved-cylinder direction and a bearing force's axial part against `tol.ang`; a conflict between two
  prescribed values against `tol.lin`. The fit's Gauss-Newton stop is a numerical stop (like richardson's CELIK_STOP),
  documented as not a geometric tolerance.
- BP-vug-4: pure fns, no I/O, no clock, alloc only; `cargo check -p fea_core --no-default-features` rc 0 with a go-red.
- BP-vug-3, -5, -6, -7: not touched by the diff (no Make, scan, format or Vein code).
- vug.md line 7 (the fea_core clause) gains ONE clause because two invariants are new: a support or load naming a face
  that is not the cylinder it needs refuses `NotCylindrical` with the fit residual, and a study's `Cost.bytes` bounds
  its own heap peak, its result included (FEA-RESULT-BYTES). No BP id changes.

(d) LAWS: §3 (one arc, multi-milestone, each commit green; ledger row at the end of LEDGER.md; never stash / rewrite),
§4 (Opus executor builds and proves its own fixtures, no battery), §5 (verification by execution: closed forms, measured
then pinned, one go-red by mutation per new table; no verdict through a pipe; a count with its sha), §0 (invent
nothing: a reference I cannot recall with confidence is said so, never made up), §8 / R131 (this design, the second
measure, before the first edit).

## 1. What exists at b22ded29f (measured, file:line)

- `study.rs:73-80` `Support { Fixed { face }, Roller { face }, Point { at, axes } }`; `:84-91` `Load { Force, Pressure,
  Gravity }`; `:317-335` `run`: active -> `support::frames` -> `connected` -> `rigid_modes` -> constitutive -> NoLoad
  (`:326`, `:330`) -> `loads` (`:261`) -> `solve::solve` -> `result::results`.
- `support.rs:110-141` `NodeFrame { n, d: [Vec3; 3], owner, hard, edge }`, `push` = Gram-Schmidt against `tol.ang`,
  snapped to an axis; `:148` `rotation()` Q (held directions first); `:322-411` `frames()`: NoSuchFace, LoadOnSupport
  (Fixed / Roller faces only, `:346-352`), RollerNotPlanar (`:371-374`, `plane_deviation` `:204`), NoSuchNode,
  per-support pushes, the roller-edge flags (`:401-409`); `:240` `roller_edge_list` (planar roller normal from the
  triangle, the free face's quadratic normal); `:457` `rigid_modes` (rows [d, (x - c) x d / L], jacobi_sym against
  tol.ang; words `FreeMode` `:26`).
- `solve.rs:99` `walk` (per-node BTreeMap of 3x3 blocks, Q_i^T K_ij Q_j, held rows / columns dropped, held diagonal
  `dmean`); `:141` `constrained` (count pass, write pass, exact bytes); `:221` `solve`: the right-hand side `fp`
  (`:249-255`) is the rotated load with held entries ZERO — the homogeneous elimination; the true residual `:374-378`.
- `result.rs:244` `results`: reactions r = K u - f projected on held directions (`:319-351`), balance scale Σ|f_i|
  (`:355-358`, a study with no load would divide by zero), energy ½ u^T K u (`:371`), the estimate's bytes `:373-382`
  (held K + `estimate::bytes`), `Cost.bytes = sv.bytes.max(need)` (`:409`): the result's vectors are not counted.
- `estimate.rs:146` `bytes` counts nodes*56 + elements*8 + adjacency + offsets, but `recover` also allocates
  `fits: Vec<Option<Fit>>` (`:179`, about 520 bytes per node, uncounted) and its adjacency grows by push (`:173-178`,
  capacity not equal to length).
- `load.rs:70` `face_traction` (fixed vector, TRI3 / TRI6), `:91` `face_pressure` (follower, TRI6); no field traction.
- Heap vs Cost.bytes (SR1342 results.md §5, stream_peak.rs `PIN_STUDY_PEAK`): 12,025,331 / 2,832,638 / 16,678,902 heap
  against 11,624,952 / 2,716,200 / 15,394,864 accounted: 3.4 / 4.3 / 8.3 % over.

My probe at this cut (scratch probe-1.txt; a scratch crate with path deps, never committed): every cylindrical face of
the fixtures fits its own corner and mid nodes to <= 3.6e-15 mm in 1-2 Gauss-Newton steps (round bar r 5 side;
full annulus bore r 10 and outer r 20; both holes of an 80 x 30 x 5 plate, Names `[extrude side 1 0]` and
`[extrude side 2 0]`, centres (15, 15), (45, 15); the lug hole; the quarter annulus faces; a revolved inner
cylinder); a revolved CONE face fits only to 1.00 mm (the refusal fixture); a PLANAR face "fits" a cylinder of radius
1.9e16 with zero deviation, so planarity is decided FIRST. Costs (debug, the suite's profile): round bar r 5 L 50 h 5
per_quarter_turn 4: 8,568 DOF, envelope 17.2 s / 39.7 MB, PCG 3.7 s / 13.4 MB; at h 2.5: 18,204 DOF, 42.8 s / 9.4 s.
Baseline suites at b22ded29f (`cargo test --offline --locked --no-fail-fast -p fea_core -p geom_core -p material_core
-p volmesh_core -p brep_core -p sketch_core -p mesh_core`, rc 0): 84 binaries, 271 passed / 0 failed / 0 ignored
(brep 55, fea 66, geom 44, material 19, mesh 30, sketch 20, volmesh 37); the plan's 381 was ten crates at 99a98dab6.

## 2. The mechanism extended, and what is NOT duplicated

ONE elimination: the existing in-place Dirichlet elimination of `solve.rs` (`walk` / `constrained`, the node frames Q)
is kept and made NON-HOMOGENEOUS by its right-hand side only. No penalty method (the elimination road does it exactly;
a penalty would put a 1e8-1e12 spread into K's diagonal and spoil both PCG's conditioning and the envelope's pivots).
No second constrained builder, no second frame system (the cylinder's radial / tangential / axial directions are pushed
into the same `NodeFrame` Gram-Schmidt), no second rigid check (`rigid_modes` reads any held direction), no second
quadrature (`TRI6` and `face_shape`), no copy of geom_core (`jacobi_sym`, `cholesky_solve`) or volmesh_core types.

## 3. The public API added (signatures)

```rust
// study.rs
pub enum Support {
    Fixed { face: Name }, Point { at: Vec3, axes: [bool; 3] },               // unchanged
    Roller { face: Name },  // planar: the normal (unchanged); a CYLINDER: the radial direction (= Cylinder radial only);
                            // neither: RollerNotPlanar (unchanged shape; its doc says "neither planar nor cylindrical")
    Cylinder { face: Name, radial: bool, axial: bool, tangential: bool },
    Moved { face: Name, by: Vec3 },                                         // rigid translation: all three DOF = by
    CylinderMoved { face: Name, radial: bool, tangential: bool, by: Vec3 }, // axial held AT by (by along the fitted axis)
    PointMoved { at: Vec3, axes: [bool; 3], by: Vec3 },                     // the flagged axes held at by's components
}
pub enum Load {
    Force { .. }, Pressure { .. }, Gravity { .. },                          // unchanged
    Bearing { face: Name, total: Vec3 },                                    // cosine bearing pressure on a cylinder face
    Remote { face: Name, force: Vec3, at: Vec3 },                           // a force acting at `at`, carried by the face
    Moment { face: Name, moment: Vec3 },                                    // a couple carried by the face
}
// cylinder.rs (new module, `//! CHARTER: Vug — shared-core: ...` one line)
pub struct Cylinder { pub point: Vec3, pub axis: Vec3, pub radius: f64, pub deviation: f64 }
pub fn cylinder(mesh: &VolMesh, face: Name, tol: Tol) -> Result<Cylinder, FeaError>;
// load.rs
pub fn face_traction_field(coords: &[Vec3], t: &dyn Fn(Vec3, Vec3) -> Vec3) -> Result<Vec<f64>, FeaError>;
// result.rs
pub struct Work { pub loads: f64, pub supports: f64 }   // StudyResult gains `pub work: Work`
```
`FeaError` gains (each with a Display line, the words a face shows):
- `NotCylindrical { name: Name, item: &'static str, index: usize, deviation: f64 }` — a Cylinder / CylinderMoved
  support or a Bearing load on a face that is not a cylinder: `deviation` the largest distance of a face node from the
  best-fit cylinder, `f64::INFINITY` for a PLANAR face (measured: a plane's fit runs off to an infinite radius).
- `SupportsConflict { node: usize, support: usize, other: usize, gap: f64 }` — two supports hold a shared node to
  displacements that differ by `gap` mm (> tol.lin) along a direction both hold (a Moved face beside a Fixed one).
- `MovedOffAxis { support: usize, angle: f64 }` — a CylinderMoved `by` not along the fitted axis (> tol.ang rad).
- `MovedFree { support: usize, axis: usize }` — a PointMoved `by` with a non-zero component on an axis it does not hold.
- `BearingAlongAxis { load: usize, name: Name, axial: f64 }` — a bearing force with an axial component (N) past
  tol.ang x |F|. DECISION: refuse, not carried as a uniform shear: a pin carries an axial force through a shoulder,
  a collar, a nut or friction, none of which is the hole wall's bearing pressure; a uniform wall shear would invent a
  load path. The face splits it: Bearing for the radial part, Force on the shoulder face for the axial one.
- `FaceSingular { load: usize, name: Name }` — the face's resultant map cannot be inverted: a Bearing face with no
  area facing the force (the 2 x 2 system below singular), or a Remote / Moment face whose area second-moment tensor is
  not positive definite (zero area: unreachable from a valid mesh, a guard against a panic).
`LoadOnSupport` covers every face load (Force, Pressure, Bearing, Remote, Moment) against every face support (Fixed,
Roller, Cylinder, Moved, CylinderMoved). `NoLoad` becomes: no load AND no non-zero prescribed displacement (a study
with only prescribed motion is legal). Non-finite `by`, `total`, `force`, `at`, `moment` refuse `NonFinite { "load" |
"support", index }`.

## 4. The mechanics, one by one

(1) CYLINDER FIT (cylinder.rs), from the face's own corner and mid nodes (no brep access): planar first (the existing
`plane_deviation` <= tol.lin -> NotCylindrical, deviation INFINITY); then the axis direction a0 = the eigenvector of
the smallest eigenvalue of Σ n n^T / |n| over the face's flat triangle normals (jacobi_sym), the circle in the plane
normal to a0 by the algebraic (Kåsa) least-squares fit (3 x 3, cholesky_solve), then Gauss-Newton on the five
parameters (axis point in the plane, axis tilt, radius) minimising Σ (ρ_i − R)², ρ_i = |(p_i − o) − a (a·(p_i − o))|,
J rows [−e·u, −e·v, −t e·u, −t e·v, −1] (e the radial unit, t = a·(p − o)), stop when the step is below 1e-15 R or 50
steps (numerical, not a tolerance). deviation = max |ρ_i − R|; > tol.lin refuses NotCylindrical. The axis is snapped
to ±x/y/z within tol.ang and canonicalised (first non-zero component positive); `point` is the foot of the nodes'
mean on the axis. Per node: radial e_r = unit of (x − o) ⟂ a, tangential a x e_r, axial a.
(2) SUPPORTS -> FRAMES (support.rs `frames`): Cylinder pushes the held ones of (e_r, a x e_r, a) per face node; Roller
on a non-planar face that fits a cylinder pushes e_r only (= Cylinder radial-only); Moved pushes x, y, z with values;
CylinderMoved pushes e_r / tangential (value 0) and a with value by·a; PointMoved pushes the flagged axes with by's
components. PRESCRIBED VALUES: only when a support carries a non-zero `by`, a per-node `[f64; 3]` (the value along each
orthonormal held direction) is allocated BESIDE the frames (a homogeneous study allocates nothing new, so its heap is
unchanged). Gram-Schmidt carries the value: pushing direction d with value v against held (d_k, w_k): remainder
r = d − Σ (d·d_k) d_k; independent (|r| > tol.ang) -> d_new = r / |r|, w_new = (v − Σ (d·d_k) w_k) / |r|; dependent ->
the implied value Σ (d·d_k) w_k must equal v within tol.lin, else `SupportsConflict { gap }`. Flags: Moved,
CylinderMoved, PointMoved and a Cylinder holding axial or tangential are `hard` (Fixed-like, singular-suspect on the
face, like Fixed); a radial-only Cylinder / Roller on a cylinder is roller-like: `roller_edge_list` takes the support's
normal as the TRUE radial direction at the shared edge's mid node (the planar roller's normal unchanged, bit for bit),
flagged past 90 + roller_edge_deg. MEASURED in (a): the bore rim meets the end faces at 90 degrees, is not flagged, and
the bore hoop stress converges under refinement (not singular); asserted: a radial+axial pin's face reads on_support.
(3) PRESCRIBED DISPLACEMENT through the SAME elimination (solve.rs, derivation in its doc comment): with ū the global
prescribed field (zero on free nodes), y = K ū (one `SymCsr::mul`), in each node's frame the free rows' right-hand side
becomes f_f − (Q^T K Q ū_local)_f = f_f − K_fc ū_c (exact: ū_local is zero on every free local DOF), a held row's
right-hand side dmean · ū_c (its row and column carry only the diagonal dmean, so it decouples), and after the solve
the held unknowns are SET to ū_c exactly (rounding of dmean ū / dmean removed); the true residual is recomputed after
that. Homogeneous studies skip all of it (no allocation, bit-identical). Reactions keep r = K u − f projected on the
held directions. BALANCE restated: K annihilates the rigid motions (v^T K u = u^T K v = 0 for v rigid), so
Σ_i (K u)_i = 0 and Σ_i x_i x (K u)_i = 0 for ANY u, prescribed or not; hence F + R is still exactly the rigid
projection of the free residual. Only the scale changes: Σ |f_i| + Σ_{prescribed nodes} |r_i| (a prescribed-only study
has no load; unchanged bit for bit when nothing is prescribed). ENERGY restated (Clapeyron with prescribed motion):
K u = f + r with r zero on the free DOF up to the residual, so U = ½ u^T K u = ½ (f^T u + Σ_i r_i · u_i); with
homogeneous supports r_i · u_i = 0 and it reads ½ f^T u alone. `StudyResult::work = { loads: f^T u, supports:
Σ r_i · u_i }`, tested U = ½ (loads + supports) to the residual.
(4) BEARING (load.rs, `bearing`): the standard cosine (sinusoidal) bearing distribution p(θ) = p0 cos θ over |θ| < π/2
about F's direction, p0 = 4F / (π d t) for a full hole (recalled, not checked against the document: Crews, Hong &
Ramamurthy, NASA TP-1862 (1981), and the bolted-joint literature that follows it; marked recalled in the test). The
traction at a quadrature point x is radial: t = q(x) m(x), m = the inward unit normal of the body taken from the FIT
(−σ e_r, σ = the sign of the outward face normal along e_r: a hole and a shaft both work), q = (m·F̂)₊ (p0 + p1 m·Ĝ),
Ĝ = a x F̂. (p0, p1) solve the 2 x 2 system "∫ t dA = F" in the plane normal to the axis with the SAME quadrature
(TRI6) the nodal loads use, so the assembled resultant equals F to rounding on any mesh; p1 is the mesh's asymmetry
(zero on a symmetric hole, printed). Moment about the axis zero pointwise ((x − o) x m has no axial part). Singular
2 x 2 -> FaceSingular. Axial component -> BearingAlongAxis.
(5) REMOTE / MOMENT (load.rs, `remote`): t(x) = a + b x (x − c), c the face's area centroid. This is the least-squares
(minimum ∫|t|² dA) traction with the given resultants: the constraints are linear functionals ∫ t and ∫ (x − c) x t =
∫ t · (e_i x (x − c)), so the minimiser lies in their span, t = λ + μ x (x − c) (derived in the doc comment). Then
a = F / A and b = J_c^{-1} M_c, J_c = ∫ (|r|² I − r r^T) dA, M_c = (at − c) x F for Remote and the given moment for
Moment (a = 0). A, c, J_c on the same TRI6 points as the nodal loads, and x interpolated isoparametrically, so Σ f_i = F
and Σ x_i x f_i = ∫ x x t exactly up to rounding.
(6) RIGID CHECK / FLAGS / LoadOnSupport: `rigid_modes` unchanged (it reads held directions); the words come from the
existing `FreeMode`. A frictionless pin through one hole: "free to slide along z; free to rotate about the axis along z
through (15.000, 15.000, 2.500)" (hand-derived in the test).
(7) FEA-RESULT-BYTES: `Cost.bytes` becomes the exact accounted peak of every stage INCLUDING what is held beside it:
the active view (cells, faces), the frames and prescribed values, the load lists and fits, f, the frames' Q list, the
held flags, the right-hand side and the prescribed vectors (solve stages), and in the result stage K, u, K u, f and the
result's own vectors (displacement, Gauss points with the exact per-element count of 4 straight / 11 curved points,
nodal stress, von Mises, the averaging sums, suspect flags, reactions) and the estimate (recovered field, its von
Mises, η_e, patch fits — the `Vec<Option<Fit>>` now counted —, the vertex-to-element lists made exactly sized). Each
stage is checked against the budget BEFORE what it counts is allocated (TooLarge with the figure). Transients of
bounded size are counted by their bound: `walk`'s per-node block map becomes one exactly sized scratch Vec (sorted by
column, emitting in the same j-ascending order: bit-identical Kc), one element's Gauss list (<= 11), one patch's fit
scratch. `coarse()` runs before the result vectors exist. Asserted with a counting allocator in a single-test binary:
heap peak <= Cost.bytes for every study, the gap printed; at budget = Cost.bytes the study runs, at Cost.bytes − 1 it
refuses TooLarge naming Cost.bytes.

## 5. Files and the shape of each change

- `unaos/libs/cad/fea_core/src/cylinder.rs` NEW: `Cylinder`, `cylinder`, `fit` (pub(crate)), radial helpers.
- `src/study.rs`: the Support / Load variants and docs; `loads()` assembles Bearing / Remote / Moment; NoLoad rule;
  `run` passes the prescribed values; `free_modes` / `roller_edges` docs list the new refusals.
- `src/support.rs`: frames for the new supports, prescribed values with conflict check, LoadOnSupport for all face
  loads / supports, hard flags, `roller_edge_list` radial normal for cylinder rollers, fits per load for Bearing.
- `src/solve.rs`: the non-homogeneous right-hand side and the overwrite; `walk`'s scratch Vec; base bytes in every stage.
- `src/result.rs`: `Work`; the balance scale; result-stage bytes and budget check; gauss with exact capacity; coarse first.
- `src/estimate.rs`: `bytes` exact (fits, adjacency CSR); `recover`'s adjacency exactly sized (same patch sets, same bits).
- `src/load.rs`: `face_traction_field`; pub(crate) `bearing` and `remote` (nodal loads + their resultants).
- `src/lib.rs`: module, re-exports (`Cylinder`, `cylinder`, `Work`, `face_traction_field`), six FeaError variants +
  Display, the crate doc's list.
- `Cargo.toml`: the description gains the new supports / loads (no dependency change). Cargo.lock: untouched unless cargo writes it.
- tests (new): `cylinder_fit.rs`, `lame_bore.rs` (a), `torsion.rs` (b), `prescribed.rs` (c), `bearing.rs` (d),
  `remote.rs` (e), `two_pins.rs` (f), `pin_modes.rs` (g), `supports_refuse.rs` (h), `result_bytes.rs` (7, counting
  allocator, one test); `bench/mod.rs` gains `circle` and `extrude_sized` helpers (append-only).
- `unaos/libs/cad/README.md` fea_core row; `docs/dev/blueprint/vug.md` line 7 one clause (exact-substring edit);
  `docs/dev/LEDGER.md` SR1349 at the end of the table; `docs/dev/evidence/wave36-seat/vugfeasupports/`.

## 6. The tests, the references and the targets (measured then pinned; a MISS reported as a MISS)

(a) `lame_bore.rs`: full annulus r_i 10, r_o 20, length 10 (outer circle + hole, extruded, graded per_quarter_turn),
bore `Cylinder { radial, tangential }` (u_r = 0, the axisymmetric field needs no tangential reaction, it only kills the
turn), roller on z = 0, outside pressure p 100 MPa, the other end free (open ends: σ_zz = 0 and σ_r + σ_θ constant, so
the plane-stress Lamé field is the exact 3D solution, as lame.rs argues). Closed form (Lamé u = A r + B / r, Timoshenko
& Goodier, Theory of Elasticity 3rd ed. §28 / §33), with u(r_i) = 0 and σ_r(r_o) = −p: B = −A r_i²,
A = −p (1 − ν²) / (E [(1 + ν) + (1 − ν) r_i² / r_o²]); σ_r = E A / (1 − ν²) [(1 + ν) + (1 − ν) r_i² / r²],
σ_θ = E A / (1 − ν²) [(1 + ν) − (1 − ν) r_i² / r²]; targets: σ_θ and σ_r at r_i and r_o and u_r(r_o) within 1 % at
the finer level, u_r(r_i) = 0 to rounding; the same on the QUARTER annulus with `Roller` on the bore (the brief's item
(2)) and symmetry rollers; both roads at one level; the bore rim not flagged and its hoop converging.
(b) `torsion.rs`: solid round bar r 5, L 50 (circle extruded, graded), root `Fixed`, `Moment { tip, (0, 0, T) }`
T = 10,000 N mm. Saint-Venant torsion of a circular shaft (Timoshenko & Goodier §101): twist φ = T L / (G J), J = π r⁴ / 2,
shear τ = T r / J; the exact field u = φ' z (−y, x, 0) vanishes at z = 0 and its end traction IS the linear b x r field
the Moment applies, so the only error is the polygonal-quadratic boundary. Targets: twist (least-squares rotation of
the tip face) and τ at mid-length r = 5 within 1 % at the finer level; resultants of the applied tip load: force 0
and moment T to rounding (1e-12 relative).
(c) `prescribed.rs`: (c1) bar 10 x 10 x 100, ν = 0, root Fixed, tip `Moved (0, 0, 0.1)`, NO load: σ_zz = E δ / L =
200 MPa uniform to rounding (the linear field is exact for T10; with ν = 0 the gripped ends restrain nothing), the
reactions ±σ A = ±20,000 N, U = ½ Σ r·u (Clapeyron restated) to rounding; both roads. (c2) the cantilever of
cantilever_study.rs with its tip face `Moved (0, −δ, 0)`, δ 0.1. NOTE, a stated departure from the brief's formula:
`Moved` translates the face rigidly, so the tip cannot rotate; the closed form that matches it is the GUIDED cantilever,
δ = P L³ / (12 E I) + P L / (k G A) (Timoshenko-corrected, k = 5/6 as SR1333), not 3 E I δ / L³ (that is the free tip,
which no face support can prescribe without also prescribing its rotation; a point or line support would be singular).
Reaction P measured at h 5 and h 10/3 and compared with SR1333's measured band for the same meshes (its tip ratio
0.989 / 0.991: the FE about 1 % stiffer than Timoshenko); a larger gap is reported as a MISS with the reason (both ends
now restrain the section). (c3) a CylinderMoved (shaft pushed axially) and a PointMoved exercised in (h)'s fixtures.
(d) `bearing.rs`: lug 60 x 20 x 2, hole d 10 at (10, 10) (d / W 0.5, edge distance 10), far end x = 60 Fixed,
`Bearing { hole, (−F, 0, 0) }` F 2,000 N (σ_net = F / ((W − d) t) = 100 MPa). Asserted to rounding: Σ f = F, the
moment about the axis zero, p0 against 4 F / (π d t) (the recalled closed form, to the quadrature's accuracy, printed),
LoadOnSupport and BearingAlongAxis. The net-section Kt: I do NOT recall a published pin-loaded-lug factor I trust to
quote (Peterson's chart for lugs exists; its numbers I cannot state reliably), and a cosine pressure is not a pin's
contact anyway. So, as the brief allows: VERIFIED BY CONVERGENCE, three graded levels (the hole sized per quarter turn,
SR1336's SizeField), `extrapolate` with the observed p (SR1335's Richardson), the extrapolated Kt_net and its estimate
printed; target: the observed rate within 1.5..3.5 and the estimate below 2 % at the finest level.
(e) `remote.rs`: the cantilever (h 5, h 10/3), `Remote { tip, (0, −P, 0), at = (5, 5, 100 + a) }`, P 100, a 50:
δ_tip = P L³ / (3 E I) + P a L² / (2 E I) + P L / (k G A) = 0.35156 mm (Euler-Bernoulli for the end moment, Timoshenko
shear k 5/6); and `Moment { tip, (P a, 0, 0) }` alone: M L² / (2 E I) = 0.15 mm. Within SR1333's band for the same
mesh (the force-only tip ratio there 0.989 / 0.991). Resultants: Σ f = F, Σ (x_i − at) x f_i = 0, to 1e-12 relative.
(f) `two_pins.rs`: plate 80 x 30 x 5, holes r 5 at (15, 15) and (45, 15), pin 1 `Cylinder { radial, axial }`, pin 2
`Cylinder { radial }`, `Force { end face x = 80, (0, −P, 0) }`. Radial-only pins carry no couple about their own axes
(pointwise: (x − o) x e_r has no axial part), so statics fixes the y reactions: R2y = P · 65 / 30, R1y = P − R2y, and
R1x + R2x = 0; asserted to the balance tolerance (1e-9 relative); both roads.
(g) `pin_modes.rs`, on the same plate, words asserted: one frictionless pin -> slide along z + turn about z through
(15, 15, 2.5); the pin with axial held -> the turn only; two parallel pins held (f's pair) -> none; a frictionless pin
and a roller on the end face x = 80 -> slide along z only. `run` refuses `Unconstrained` with those words.
(h) `supports_refuse.rs`: every new refusal by name with its Display line: NotCylindrical (a Cylinder on a plane:
deviation inf; a Bearing on the revolved cone: deviation ~1 mm), RollerNotPlanar on the cone, SupportsConflict
(Moved (0.1, 0, 0) beside a roller x = 0 that shares nodes), MovedOffAxis, MovedFree, BearingAlongAxis, FaceSingular
(a Bearing on a half-hole facing away), LoadOnSupport for each new face load / support, NoLoad (Moved by zero, no load),
NonFinite (by, at); and the `cylinder` fn's fit on six faces (deviation pinned at its measured rounding level).
(i) both roads (envelope and PCG with IC(0)) agree on each new benchmark at one level, pinned as SR1342 pins them.
(j) every existing fea_core test unedited and green (default threads, three runs), except the two pin edits below.
(7) `result_bytes.rs`: counting allocator, one test: SR1335's three studies, the torsion, bearing and prescribed
studies, on the envelope and on PCG: heap peak <= Cost.bytes (gap printed), the exact budget boundary.
GO-RED: one mutation per new test table (cylinder_fit, lame_bore, torsion, prescribed, bearing, remote, two_pins,
pin_modes, supports_refuse, result_bytes) logged as .txt with rc and the file restored byte-identical by sha256; the
no_std leg's go-red as SR1342 did it.

## 7. The pin edits this arc needs (for the seat's ruling)

- PIN EDIT 1 (commit 1), tests/refuse.rs `a_roller_on_a_curved_face_refuses` (lines 61-76): the brief's item (2) makes
  a Roller on the quarter annulus BORE (a cylinder) legal, which is exactly that test's fixture. AFTER: the same test
  name and the same assertion (`free_modes` refuses `RollerNotPlanar { support: 0, name, deviation > T.lin }`) on the
  revolved CONE face (neither plane nor cylinder, measured 1.00 mm off any cylinder); the cylinder case moves to
  lame_bore.rs as a passing study.
- PIN EDIT 2 (commit 3), tests/estimate_cost.rs `ACCOUNTED_NOW` (11,624,952 / 2,716,200 / 15,394,864): item (7) makes
  `Cost.bytes` count what it did not, so the exact figures grow to the newly measured ones; the asserts beside it
  (`cost.bytes < accounted` against SR1333's and the heap peak's `after <= before`) unchanged.
- stream_peak.rs `PIN_STUDY_PEAK` is a HEAP upper bound and stays unedited: no allocation is added to a homogeneous
  study (prescribed values only when a support carries a non-zero `by`; exact capacities only lower the heap). If a
  measured heap peak rises past it, that is a STOP-and-report, not an edit.

## 8. Commits (the arc is too large for one): each green, gates and ledger-check before each

1. SUPPORTS: cylinder.rs, Cylinder / Roller-on-cylinder / Moved / CylinderMoved / PointMoved, the non-homogeneous
   elimination, Work, the balance scale, frames / flags / LoadOnSupport / conflicts; tests cylinder_fit, lame_bore,
   prescribed, two_pins, pin_modes, the supports half of supports_refuse; PIN EDIT 1. Ledger row SR1349 added
   (status fixed-unflown, parts 2-3 named as in flight in the same arc).
2. LOADS: face_traction_field, Bearing, Remote, Moment; tests torsion, bearing, remote, the loads half of
   supports_refuse; the row updated in place.
3. RESULT BYTES: the stage accounting, estimate bytes, walk scratch; result_bytes.rs; PIN EDIT 2; the row, README,
   vug.md clause, final evidence.
Each commit body carries the MEASURE line, the design pointer, the ledger row, gates and ledger-check counts.

## 9. What D4 (study statements) and F4 (the study face) need, and what is owed

D4 names each on a picked face by the `[op role a b]` words: `support s kind=cylinder radial=1 axial=0 tangential=0`,
`kind=roller` (plane or cylinder), `kind=moved by=[x y z]`, `kind=cylinder-moved radial= tangential= by=[...]`,
`kind=point-moved at=[...] axes=[...] by=[...]`; `load l bearing=[Fx Fy Fz]`, `remote=[...] at=[...]`,
`moment=[...]`. F4: `cylinder()` to draw a picked pin / bearing face's axis or its refusal, `free_modes` live,
`reactions[si]` per pin, `work`, `Cost.bytes`. Owed after this arc (named, not built): a frictionless PUSH (a planar
face moved along its normal, lateral free; the free-tip 3EI case needs it), contact (a real pin with clearance), and the
lug factor against a trusted published chart once one is checked against its document.

## The seat's verdict (received 2026-12-14, verbatim)

MEASURE: PASS — one elimination made non-homogeneous by its right-hand side (no penalty, and the reason is right), the cylinder fitted from the face's own nodes with planarity decided first, loads built on the one quadrature so resultants are exact on any mesh, the balance and energy identities restated and derived, and where you could not recall a reference you trust you said so and chose convergence. I checked the bore-held Lame constants and the two-pin statics: both correct. Rulings:

PIN EDIT 1 (refuse.rs: the curved-roller refusal moves to the cone face) APPROVED. PIN EDIT 2 (estimate_cost.rs ACCOUNTED_NOW grows to the newly counted figures) APPROVED. stream_peak's heap bound stays unedited, stop-and-report if it rises: agreed.
(c2) the GUIDED cantilever is the right closed form for a rigidly translated face: accepted, and the free-tip case stays owed with the frictionless push as you name it.
BearingAlongAxis refuses rather than inventing wall shear: accepted.

Conditions:
1. SUPERPOSITION. The prescribed road is linear: for the cantilever, study A (a force, homogeneous supports), study B (the tip Moved, no load), study C (both): u_C = u_A' + u_B to a pinned rounding bound where A' is A with the tip held by the same support at zero: state exactly which three studies superpose and assert displacement, reactions and energy cross terms. This is the test that catches a wrong sign in f_free -= K_fc u_c on a mixed study, which neither (c1) nor (c2) alone does.
2. NOTHING DEPENDS ON THE AXES. The two-pin plate (f) and the pin modes (g) repeated on the same plate under one arbitrary rigid motion (axis of the holes along no coordinate axis): the fit's axis is the moved axis, the reactions are the rotated reactions, and the free-mode words name the moved axis and point; pinned at the bound SR1333's rotated study pinned.
3. THE FIT REFUSES WHAT IT SHOULD: beside the plane and the cone, a face that is a cylinder over part of its nodes only (if any swept fixture can give one), and a full cylinder whose nodes are perturbed by 2 x tol.lin in a test-built VolMesh: NotCylindrical with the measured deviation; and an exactly-cylindrical face with very few nodes (the coarsest mesh the mesher gives a hole) still fits to rounding: state the minimum.
4. Roller on a cylinder changes an existing refusal into a legal support: say in the README row and the ledger row that `Roller` now means "the normal direction held" on a plane OR a cylinder, so D4 / F4 read one meaning.
5. A pin's reaction is what a bolt is sized by: `reactions` for a Cylinder support also reports its radial resultant's direction and the axial force separately (a small struct or doc'd fields: your choice), tested on (f).
6. Bearing by convergence: print all three levels' Kt_net, the observed p, the extrapolated value and its estimate; if the observed rate is outside your 1.5..3.5 band or the levels are not monotone, report MISS and what the estimator says, do not widen the band.
7. Result bytes: `heap <= Cost.bytes` asserted for EVERY benchmark study in the suite that is cheap enough to run under the counting allocator, not only six; print the largest gap, and say what is still counted by bound rather than exactly.

Three commits as designed, gates before each. Another executor (vugvolgeneral) adds fea_core TEST files named general_*.rs: do not create those names.
