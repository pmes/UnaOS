# VUGFEASTATIC (plan arc A5, FEA-STATIC; LEDGER SR1333) — design for MEASURE

Executor vugfeastatic (Opus), worktree /home/user/exec/vugfeastatic, branch exec-rmbp-vugfeastatic, cut c4b912f58
(measured: `git log --oneline -1` = `c4b912f58 cad: the analysis line: merge the volume mesher (SR1329) onto the stress
elements (SR1330)`; `git status --short | wc -l` = 0).

## ALIGN:

(a) CODEX handler: **Vug** (docs/CODEX.md §2: `Vug | 3D | Fusion 360, Cura | The Sculptor. CAD viewing, editing, and
CAM/Slicing`). This arc is the first point where a design is tested in software (Peter 2026-12-03, verbatim: "don't forget
to add materials analysis so that designs can be tested in software"): a linear static stress study on one solid body.
Seam: `shared-core`.

(b) BP-shape-2 (`docs/dev/blueprint/shape.md:14`) / BP-handlers-4 (`docs/dev/blueprint/handlers.md:16`) / R104: the
capability lands in ONE existing core, **`unaos/libs/cad/fea_core`** (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
`default-features = false` honest), beside its element layer (SR1330). The two callers, both through the face core
`vugface_core` (plan RD-1; F1 creates it, F2 links it into user-vug with alloc, F4 is the study face), never by a face's
own code:
  - host face `vessels/vug-view` -> vugface_core (F4) -> `volmesh_core::mesh_body` -> `fea_core::run`;
  - UnaOS face `unaos/crates/user-vug` -> vugface_core (F4, after F2) -> the SAME two calls. (user-vug links only una-abi
    today, `unaos/crates/user-vug/Cargo.toml:51-52`, measured by the plan §1.0; this arc touches no face.)
  Exactly what each face will call and show (F4, drawn once by vugface_core, identical on both faces):
  - `fea_core::free_modes(&Study) -> Result<Vec<FreeMode>, FeaError>` while supports are being picked: an empty list
    shows "held"; otherwise each `FreeMode`'s `Display` line ("free to slide in the plane normal to z", "free to rotate
    about the axis along z through (5.000, 5.000, 50.000)") under the support list.
  - `fea_core::run(&Study) -> Result<StudyResult, FeaError>`; from the result: `nodal_von_mises` as the band on the
    VolMesh's boundary triangles (palette_core band, the deviation-map pattern F1 moves into the face core),
    `displacement` for the deformed-shape overlay, `worst` (marker at `worst.point`, its value and principal stresses),
    `safety` (the factor-of-safety line: factor, criterion, `strength.note.line()` — material_core's `StrengthNote`
    line — and "recalled" when `recalled`), `outside_linear` (the field marked "beyond what a linear analysis can
    claim"), `reactions` (one row per support face), `balance` (the one balance line), `cost` (nodes, elements, DOF,
    bytes, road, iterations, residual).
  - Every refusal is drawn at what it names: `NoSuchFace { name }` / `LoadOnSupport` / `RollerNotPlanar` on the support or
    load row, `Unconstrained { modes }` as the free-mode lines, `NoSuchNode { at }` at the point, `TooLarge { elements,
    dofs, bytes, budget }` on the study row, `Material(MaterialField { id, field })` on the material row.
  - Lines outside the core in THIS arc: NONE of code. Outside `unaos/libs/cad/fea_core/**` the diff is bookkeeping:
    `Cargo.lock` (cargo writes the new volmesh_core edge of fea_core), the fea_core row of `unaos/libs/cad/README.md`, one
    row at the END of `docs/dev/LEDGER.md`, one clause in `docs/dev/blueprint/vug.md` line 7 (below, exact-substring
    insert), the evidence dir `docs/dev/evidence/wave36-seat/vugfeastatic/`. No root Cargo.toml change (fea_core is
    already a member, `Cargo.toml:64`). No kernel, unaos/crates, handlers/vug, vessels/vug-view, material_core,
    geom_core, volmesh_core, brep_core or sketch_core file; no docs/dev/exec-branches.txt (rule 21).

  **The mesh seam (the brief's choice): fea_core takes `volmesh_core` by path** (`default-features = false`) and the study
  takes `&volmesh_core::VolMesh`. Why fea_core may depend on it: (1) the dependency is acyclic and pure — volmesh_core
  depends on geom_core, sketch_core, brep_core, libm (`volmesh_core/Cargo.toml`), never on fea_core, and all are no_std +
  alloc cores already in Cargo.lock; (2) the neutral seam would make fea_core define its own (nodes, cells, tagged
  faces) type and its own face-tag type, a private stand-in of `VolMesh` / `BoundaryTri` and of brep_core's `Name`
  (HEAD rule 18: "no private stand-in of anything another cad core owns"); (3) the face names a load's face by the
  replayed brep `Name`, which `BoundaryTri::name` already carries (`volmesh_core/src/lib.rs:198-204`), so a study
  resolves its faces with no translation layer; (4) the plan's lanes put the study in fea_core (plan §4.1, lane A owns
  `fea_core/**` and `volmesh_core/**`). fea_core does not call the mesher: it reads the VolMesh value the caller made.

  No private stand-in, measured at the cut: the mesh is `volmesh_core::VolMesh` (`volmesh_core/src/lib.rs:208`), face names
  `brep_core::Name` re-exported by volmesh_core (`lib.rs:53`); D is `fea_core::constitutive` (`assemble.rs:23`, which is
  material_core's `stiffness` + `rotate_stiffness`); K is `fea_core::assemble` (`assemble.rs:49`); element stress is
  `fea_core::b_matrix` (`element.rs:75`) and `gauss_stress` (`element.rs:187`), volume `volume` (`element.rs:166`); loads
  are `body_force` (`load.rs:24`), `face_traction` (`load.rs:70`), `face_pressure` (`load.rs:91`); von Mises and
  principal are `stress.rs:12` / `:27`; density is `Material::density` (`material_core/src/matrix.rs:178`), strength
  `Material::design_strength` (`material_core/src/strength.rs:67`) with its `StrengthNote` (`strength.rs:27`); the
  constrained system is `geom_core::linalg::SymCsr::from_triplets` (`linalg.rs:316`), y = Kx is `SymCsr::mul` (`:481`), the
  roads are `EnvelopeFactor::factor` / `solve` (`:726` / `:769`, RCM inside) and `solve_pcg` with `Precond::Jacobi3`
  (`:853`); the 6x6 rigid-mode rank and every eigen problem is `geom_core::linalg::jacobi_sym` (`:42`). No CSR, no
  Cholesky, no CG, no eigen solver, no mesh type, no material figure of fea_core's own.

(c) Rows kept, each checked against this diff:
  - BP-shape-2: the capability is in one no_std core under unaos/libs/cad that both faces will link; no kernel link added
    (no kernel Cargo.toml change) — kept.
  - BP-shape-4: subsystem names only (Study, Support, Load, FreeMode, ...) — kept. BP-shape-10: the only new dependency
    edge is volmesh_core (in-tree, by path); no crates.io crate added — kept. BP-shape-11: `SPDX-License-Identifier:
    LGPL-3.0-or-later` exactly as fea_core's files — kept.
  - BP-handlers-4: one core, both faces through vugface_core; nothing face-only built — kept.
  - BP-vug-1 (f64): every coordinate, displacement, stress and reaction is f64 — kept.
  - BP-vug-2 (one Tol): the study's geometric comparisons all take the caller's `Study::tol`: (i) a roller face is planar
    when every node of every triangle carrying its Name lies within `tol.lin` of the plane of its first triangle, else
    `RollerNotPlanar` names the deviation; (ii) a point support finds the node within `tol.lin` of `at`, else `NoSuchNode`;
    (iii) per-node constrained directions are made orthonormal by Gram-Schmidt, a direction whose remainder is at most
    `tol.ang` long being dependent; (iv) the rigid-mode rank: an eigenvalue of the 6x6 at most `tol.ang` times the largest
    is a free mode (a dimensionless ratio: a mode free in exact arithmetic computes as O(1e-16) of the largest, a held one
    as (support spread / body size)^2, so `tol.ang` = 1e-9 separates them unless the supports lie within about 3e-5 of the
    body size of a degenerate set; the same `tol.ang` splits the free space into slides and turns); (v) the axis words in a
    free-mode line snap a direction to "x" / "-y" when within `tol.ang` of an axis. The two solve thresholds are NOT
    geometric and are the caller's study fields, never core constants: `pcg_rel_tol` (PCG's stop, passed to geom_core's
    `Pcg::rel_tol`) and `balance_rel` (the Unbalanced threshold). fea_core exports `BALANCE_REL = 1e-9` (plan §3.2) and
    `PCG_REL_TOL = 1e-9` as the values the benchmarks pass — documented defaults, not hidden epsilons. Test tolerances live
    in the tests, measured then pinned — kept.
  - BP-vug-4 (pure): value in, value or named refusal out; no I/O, clock, hash map, static mut; Vec and BTreeMap only;
    `default-features = false` honest — kept. (Timing is measured by the TESTS with std::time, never inside the core.)
  - BP-vug-3, -5, -6, -7: not touched.
  - vug.md: the study ADDS one invariant (the two named checks every study runs), so line 7's fea_core clause gains one
    sentence by exact-substring insert. Before (the end of the current fea_core parenthesis, quoted from vug.md:7):
    `an assembled model carrying the material's recalled flag; exercised by `cargo test -p fea_core`)`
    After:
    `an assembled model carrying the material's recalled flag; exercised by `cargo test -p fea_core`; VUGFEASTATIC SR1333:
    a study refuses `Unconstrained` naming the free rigid motions in words before any solve, and refuses `Unbalanced`
    unless the reactions balance the applied force and moment to the caller's tolerance; exercised by the benchmark tests
    of `cargo test -p fea_core`)`
    No other vug.md text changes; the line stays one line (52 lines today, cap 119).

(d) LAWS sections governing the arc: §3 (one arc, the blueprint front gate, commit on the executor branch, never stash /
push / rewrite, the ledger row), §4 (executor runs Opus; builds and proves its own fixtures; go-red by mutation), §5
(verification from execution: every claim a printed number from a run; a pipe never scores a verdict; a check that cannot
fire is absent, hence one go-red per table), §8 (R131: this design before any edit; facts and shas, no claim words).
Brief rules: HEAD 1-21 (18 ALIGN, 19 gates before the commit, 20 ledger row shape, 21 no exec-branches edit).

## 1. Measured at the cut (c4b912f58)

- fea_core today (SR1330) is the element layer only: `lib.rs:52` `FeaError` (ElementInverted, Material, Solve,
  NodeOutOfRange, NonFinite, RepeatedNode, Connectivity, Dimension); `assemble.rs:23` `constitutive`, `:49` `assemble`
  (node-major DOF, `Assembled { k, dofs, elements, recalled, bytes }`); `element.rs:75` `b_matrix`, `:127` `stiffness`,
  `:166` `volume`, `:187` `gauss_stress`; `load.rs:24` / `:70` / `:91` the three consistent loads; `stress.rs:12` /
  `:27` von Mises, principal; `shape.rs:41` `T10_FACES`. No supports, no solve, no results: its tests solve through
  `tests/common/mod.rs:162` `solve_dirichlet`, which ELIMINATES prescribed DOFs (renumbering the free ones). That pattern
  is the one I extend; see §2.3 for why the core keeps the DOFs in place instead.
- volmesh_core (SR1329): `VolMesh { nodes, corners, tets: Vec<[u32; 10]>, boundary: Vec<BoundaryTri> }` (`lib.rs:208`),
  corner nodes first (`0..corners`), C3D10 order, boundary triangles outward CCW with `name: Name` (`lib.rs:198`);
  `mesh_sweep` (`lib.rs:264`). Its fixtures (bar 10x10x100, quarter plate 100x100 with r 10, annulus) are in its
  tests/common, not exported: fea_core's tests rebuild the same profiles.
- geom_core::linalg (SR1324) as listed in (b).
- material_core: `steel-s235` and `al-6061-t6` complete; `steel-a36`, `ss-304` lack Poisson (`library.rs:40-46`).
- Baseline suites (this cut, `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p
  brep_core -p volmesh_core -p material_core -p fea_core -- --test-threads=1`): rc 0, 55 binaries, 209 passed / 0 failed /
  0 ignored; the 209 names saved for the after-diff.
- **Solve cost, measured before designing** (a throwaway probe crate in my scratch dir linking the cut's geom_core,
  volmesh_core, fea_core by path; dev profile = the `cargo test` profile; this 4-core machine; fixed root or three
  rollers, unit load):

  | mesh (volmesh_core) | DOF | envelope after RCM: time, MB, true residual | PCG Jacobi3, stop 1e-9: iterations, time | max abs(u_pcg - u_env) / max abs(u_env) |
  |---|---|---|---|---|
  | bar h 10 | 819 | 0.04 s, 0.4 MB, 1.5e-10 | 523, 0.36 s | 1.6e-11 |
  | bar h 5 | 5,043 | 1.95 s, 5.5 MB, 9.6e-10 | 1,042, 6.2 s | 1.1e-11 |
  | plate h 7.86 | 12,366 | 26.6 s, 27.9 MB, 7.7e-12 | 807, 7.2 s | 1.0e-11 |
  | plate h 3.93 | 49,167 | 394 s, 227 MB, 2.4e-11 | 1,164, 46.7 s | 1.7e-11 |

  Two design facts follow. (1) The envelope's true residual on the bending case is already 1e-9-class (the rounding
  floor eps x cond), and PCG at stop 1e-12 did NOT converge on the 819-DOF bar (true residual stalls at 2.4e-10 after
  3,276 iterations; 1.06e-9 after 100,860 at h 5): the PCG stop and the balance tolerance must be the caller's and
  measured per benchmark, not a core constant. (2) The fine plate's envelope is 227 MB and 394 s in the test profile:
  the size-based road choice is real — with a 64 MiB budget the plate at h 3.93 goes to PCG by `TooLarge` on the
  envelope, and the two roads are cross-checked on every benchmark at the levels where the envelope fits.

## 2. The mechanism (what I build in fea_core, by fn)

### 2.1 The study value (new `src/study.rs`)

```rust
pub struct Study<'a> {
    pub mesh: &'a VolMesh,            // volmesh_core, C3D10 order
    pub order: Order,                 // T10 (default); T4 = the same mesh's corner tetrahedra on nodes 0..corners
    pub material: &'a Material,
    pub build: Option<Mat3>,          // build orientation (material frame -> part frame), into `constitutive`
    pub process: Process,             // material_core's, for the design strength
    pub supports: Vec<Support>,
    pub loads: Vec<Load>,
    pub road: Road,                   // Auto | Envelope | Pcg
    pub pcg_rel_tol: f64,             // PCG's stop (true relative residual), caller's; PCG_REL_TOL = 1e-9 exported
    pub balance_rel: f64,             // Unbalanced threshold (relative), caller's; BALANCE_REL = 1e-9 exported
    pub budget: usize,                // bytes, for the whole study (assembly + constrained system + road)
    pub tol: Tol,
}
pub enum Support { Fixed { face: Name }, Roller { face: Name }, Point { at: Vec3, axes: [bool; 3] } }
pub enum Load { Force { face: Name, total: Vec3 }, Pressure { face: Name, p: f64 }, Gravity { g: Vec3 } }
pub enum Road { Auto, Envelope, Pcg }
pub fn free_modes(s: &Study) -> Result<Vec<FreeMode>, FeaError>;   // the rigid-mode check alone
pub fn run(s: &Study) -> Result<StudyResult, FeaError>;            // the whole study
```

- Fixed: all three DOF of every node of every boundary triangle carrying the Name. Roller (sliding / symmetry): the normal
  DOF only, on a PLANAR face; **a curved face refuses `RollerNotPlanar { support, name, deviation }`** (chosen over a
  per-node local normal: a roller on a curved face is a different boundary condition — radial restraint — whose
  reaction moment the balance check would have to be argued for; the plan's `pin` on a cylinder is owed with it, below).
  The normal is the plane's outward normal (volmesh's CCW-from-outside order). Point: the axes flagged at the node within
  `tol.lin` of `at` (for removing rigid modes in a test).
- Force: a total vector spread as a UNIFORM traction t = F / A over the face, A = Σ over its triangles of the same
  quadrature `face_traction` integrates (A is read as the x total of `face_traction(coords, Vec3::X)`), so Σ f = F to
  rounding. Pressure: `face_pressure` (follower, positive INTO the body, its doc `load.rs:88-90`). Gravity: `body_force`
  with b = ρ g, ρ = `Material::density()` (its `MaterialField` passes through), g in mm/s² (plan §3.1 units).
- T4: the corner tetrahedra (`tets[e][..4]`) on `nodes[..corners]`, boundary triangles' first three nodes; T10: all
  nodes. The T4 path exists only for benchmark (f), the documented counter-example.

### 2.2 Supports into node frames, and THE RIGID-MODE CHECK (new `src/support.rs`)

- Resolve every Name: a support or load naming a face no boundary triangle carries refuses `NoSuchFace { name, item,
  index }` (item "support" / "load"); a Force or Pressure on a face that a support also names refuses `LoadOnSupport {
  load, support, name }` (the load would go straight into the reaction: a load on supported DOFs).
- Per active node, the list of constrained unit directions (fixed: x, y, z; roller: n; point: the flagged axes), made
  orthonormal by Gram-Schmidt (BP-vug-2 (iii)); rank 3 = fixed node. When every kept direction is a coordinate axis the
  node keeps the global frame (no rotation, bitwise); otherwise a frame Q_i = [constrained..., completion] (the plan's
  "a roller rotates the nodal frame so the normal DOF is eliminated exactly").
- `free_modes`: with c the centre of the active nodes' bounding box and L its diagonal, every constrained (node x_i,
  direction d) gives a row [d, ((x_i - c) x d) / L] of the six rigid motions (three translations, three rotations about c)
  projected on that DOF; G = Σ rowᵀ row (6x6), eigen by `jacobi_sym`; the eigenvectors with λ <= tol.ang · λ_max span the
  free motions. Words: the free space is split into its pure slides (null space of its rotation part, again by
  `jacobi_sym` on the k x k Gram, threshold tol.ang) and the rest; `FreeMode` is
  `TranslateAny` / `SlidePlane { normal }` / `Slide { along }` for the slides and `Rotate { axis, through }` (through = c
  + ω x t / |ω|², the axis point of the motion t + ω x (x - c)) / `RotateAny { through }` for the turns; `Display` gives
  "free to slide along x", "free to slide in the plane normal to z", "free to rotate about the axis along z through
  (5.000, 5.000, 50.000)", directions snapped to axis words (BP-vug-2 (v)) else printed as unit vectors.
- `run` calls the check first and refuses `Unconstrained { modes }` before any assembly, so a missed rigid mode is never
  left to a zero pivot.

### 2.3 The constrained system and the two roads (new `src/solve.rs`)

- K = `assemble(order, nodes, cells, constitutive(material, build), tol, budget)` (unchanged SR1330 fn): the FULL stiffness,
  kept for the reactions and the energy.
- Kc from K's rows (`SymCsr::row`) into triplets, then `SymCsr::from_triplets`: each 3x3 nodal block K_ij becomes
  Q_iᵀ K_ij Q_j (skipped when both frames are global); a constrained local DOF has its row and column dropped and its
  diagonal set to the mean diagonal of K (the elimination of `solve_dirichlet`, `tests/common/mod.rs:162`, kept IN PLACE
  instead of renumbered, because geom_core's `Precond::Jacobi3` needs whole 3-DOF nodal blocks and node-major order;
  supports are homogeneous, so the constrained unknowns are exactly 0 and the free block is exactly K_ff). Loads f
  (global) become Qᵀ f, constrained entries 0.
- Road: `Envelope` = `EnvelopeFactor::factor` + `solve`; `Pcg` = `solve_pcg` with `Precond::Jacobi3`, `rel_tol =
  pcg_rel_tol`, `max_iter = 4 n`; `Auto` = the envelope when its bytes fit what is left of the budget (geom_core refuses
  `TooLarge` before allocating its values), else PCG; PCG's own `TooLarge` (or the assembly's) becomes **`TooLarge {
  elements, dofs, bytes, budget }`** (geom_core's name, with the element and DOF counts added). PCG `NotConverged` passes
  through as `Solve(NotConverged { iterations, residual })`, never a partial field. The achieved true residual and the
  iterations are carried into the result (`Cost`).
- u = Q u' back in the global frame.

### 2.4 Results (new `src/result.rs`)

- `displacement: Vec<Vec3>` per active node.
- `gauss: Vec<(u32, GaussStress)>`: `gauss_stress` per element (element index, point, strain, stress).
- **Nodal stress recovery: simple volume-weighted averaging** of each element's OWN stress evaluated at the node (D B u_e
  with B from `b_matrix` at the node's natural coordinates — exact for the element's linear (T10) / constant (T4) field),
  weighted by the element volume (`volume`). Not superconvergent patch recovery (ZZ is A6's, with the estimator). At a
  geometry discontinuity (the fully held edge of a clamp, a re-entrant corner) the average mixes elements around a
  singular point and the nodal value is mesh-dependent and does not converge (benchmark (a) samples away from it); at a
  material discontinuity it would smear the jump, and this arc has one material per study, so none exists (a
  multi-material study must average per material: owed with it).
- `nodal_von_mises`, and `worst: Worst { node, point, von_mises, principal }` = the node of the highest recovered von Mises,
  with `principal` there; `peak_gauss: (element, von_mises)` beside it.
- `safety: Result<Safety, MaterialError>`: `Material::design_strength(process)`; a yield strength -> criterion `VonMises`,
  factor S_y / peak nodal von Mises; an ultimate (brittle or printed, no yield) -> criterion `MaxPrincipal`, factor S_u /
  the largest positive nodal s1 (None when no node is in tension) (plan §3.2); `at` (the governing node's point), the
  `Strength` (its `StrengthNote` line and `recalled` carried through); a material with no strength keeps the refusal by
  name in this field (the displacements and stresses are still returned).
- `outside_linear: Option<OutsideLinear { peak, yield_strength }>`: set when the material has a yield strength and the peak
  nodal von Mises exceeds it — a flag, not a refusal (the numbers are returned, marked beyond what a linear analysis can
  claim; A6 refines it).
- **Reactions**: r = K u − f (full K, global frame) on every constrained node; `reactions: Vec<Reaction { support, force,
  moment }>` per support (moment about the balance centre c), a node shared by two supports counted on the FIRST support
  in the study's order that constrains it (stated in the doc).
- **THE BALANCE CHECK**: applied F = Σ f, M_F = Σ (x_i − c) x f_i; reactions R, M_R likewise; force_rel = |F + R| / |F|
  (|F| > 0; a pure-moment load uses Σ|f_i|), moment_rel = |M_F + M_R| / (|F| L + |M_F|); either above `balance_rel`
  refuses **`Unbalanced { force_rel, moment_rel, tolerance }`**. Its residual is exactly the free-DOF residual of the solve
  (1ᵀ K = 0 for the rigid modes), so a loose PCG stop is refused rather than returned.
- `energy` = ½ uᵀ K u (from `SymCsr::mul`).
- `cost: Cost { nodes, elements, dofs, constrained, bytes, road, iterations, residual }`; `recalled` = the D's, the density's
  (gravity) or the strength's recalled flag.
- `NoLoad` when no load is given or the assembled f is all zero.

### 2.5 FeaError (lib.rs) gains, each with a Display line naming what and where

`Unconstrained { modes: Vec<FreeMode> }`, `Unbalanced { force_rel, moment_rel, tolerance }`, `NoSuchFace { name: Name, item:
&'static str, index: usize }`, `LoadOnSupport { load, support, name }`, `RollerNotPlanar { support, name, deviation }`,
`NoSuchNode { support, at }`, `NoLoad`, `TooLarge { elements, dofs, bytes, budget }`. (FeaError stays `Clone, Debug,
PartialEq`; it loses nothing; no code outside fea_core matches it, measured: a content search of the tree for `FeaError`.)
Pass-through, unchanged: `Material(..)` (a material lacking Poisson's ratio — `steel-a36` — arrives as
`Material(MaterialField { id, field: Poisson })`), `Solve(..)`, `ElementInverted`.

### What I will NOT duplicate or add

No mesh type, CSR, Cholesky, CG, eigen solver, material figure or load integral of fea_core's own (all reused, (b)); no
change to the SR1330 fns' signatures or behaviour; no estimate, `MeshTooCoarse`, Richardson (A6); no `pin` support on a
cylinder (owed, named below); no document statement (D4); no face (F4); no modal / thermal; no volmesh_core,
material_core or geom_core edit (a missing pub fn or a defect found there is a STOP-and-report with the repro).

## 3. Files and the shape of each change

| file | change |
|---|---|
| `unaos/libs/cad/fea_core/Cargo.toml` | add `volmesh_core = { path = "../volmesh_core", default-features = false }`; `[dev-dependencies] sketch_core` by path (the tests build Profiles); the description and the dependency comment updated |
| `unaos/libs/cad/fea_core/src/lib.rs` | `pub mod study; mod support; mod solve; mod result;`, the re-exports, the doc's module list, the eight FeaError variants + Display |
| `unaos/libs/cad/fea_core/src/study.rs` | new: Study, Support, Load, Road, PCG_REL_TOL, BALANCE_REL, `run` (the order: resolve, frames, rigid check, loads, assemble, solve, results, balance) |
| `unaos/libs/cad/fea_core/src/support.rs` | new: face resolution, planarity, node frames, the rigid-mode check, FreeMode + Display, `free_modes` |
| `unaos/libs/cad/fea_core/src/solve.rs` | new: the constrained system (Q blocks, in-place elimination) and the road choice |
| `unaos/libs/cad/fea_core/src/result.rs` | new: StudyResult and its parts, recovery, safety, outside_linear, reactions, balance, energy |
| `unaos/libs/cad/fea_core/tests/bench/mod.rs` | new fixture module: the bar, quarter-plate and quarter-annulus profiles (volmesh_core's dimensions), mesh helper, a face-Name finder by node predicate, area-weighted face-mean displacement, the cost line printer, the cross-road compare |
| `unaos/libs/cad/fea_core/tests/{rigid,refuse,cantilever_study,gravity,kirsch,lame,transverse,balance}.rs` | new: the tables of §4 |
| `Cargo.lock` | as cargo writes it (fea_core gains the volmesh_core edge; nothing new from crates.io) |
| `unaos/libs/cad/README.md` | the fea_core row: the study (supports, loads, rigid check, both roads, recovery, safety, reactions and balance) and `volmesh_core` in its deps sentence |
| `docs/dev/LEDGER.md` | SR1333 at the END of the table, 7 cells, owner `rmbp (Vug)`, status `fixed-unflown — ...` |
| `docs/dev/blueprint/vug.md` | the one clause in (c), exact-substring insert |
| `docs/dev/evidence/wave36-seat/vugfeastatic/` | design.md (with the MEASURE line), results.md (the convergence and cost tables, the tolerances table), the cargo logs, gored/*.txt, nostd-check, gates and ledger-check counts |

## 4. The tests (every reference with its source in the test's comment; tolerance measured, then pinned to what the code MEETS; numbers printed as tables)

Units mm-N-s-t (MPa). Materials: an isotropic fixture E 200 GPa, ν 0.3 with S_y 235 MPa (test-labelled source) for (a),
(c), (d), (f); `steel-s235` (density 7.85e-9 t/mm³, EN 1991-1-1) for (b), (e); a transversely isotropic fixture (E_xy
3000, E_z 2000, ν_xy 0.35, ν_xz 0.3, G_xz 1000 MPa, fea_core's tests/orthotropic.rs figures) for (g). g = 9810 mm/s².
Mesh levels are volmesh_core h values; each benchmark prints per level: h, nodes, elements, DOF, bytes, road,
iterations, residual, balance (force_rel, moment_rel), ms — the cost the face arcs and the bench read. Every benchmark:
reactions balance (the core's check at `BALANCE_REL` = 1e-9, the measured worst printed; if a level measures above it, the
pinned value is the measured one with its margin and the hand-back names it); both roads cross-checked at every level the
envelope fits under the test's budget (max abs(u_pcg − u_env) / max abs(u_env) printed and pinned); determinism (the coarsest
level run twice: displacement and nodal stress bits equal).

| test | set-up | reference (source in the comment) | assert |
|---|---|---|---|
| (a) `cantilever_study.rs` | bar 10 x 10 x 100 extruded along z (volmesh_core's bar), CapStart fixed, Force (0, −100, 0) on CapEnd; h 10, 5, 10/3 | Euler-Bernoulli P L³ / (3 E I) = 0.2000 mm; Timoshenko + P L / (k G A), k = 5/6 (Timoshenko & Gere; Cowper 1966 gives 10(1+ν)/(12+11ν) = 0.850 for a rectangle, printed beside), 0.2016 mm; tip deflection = the area-weighted mean u_y over the CapEnd face; σ_zz = M c / I = P (L − z) c / I = 30 MPa at mid-span z = 50 on the outer fibre y = 10, sampled there because the root's fully held edge is a stress singularity (ν > 0) and Saint-Venant puts the end effects within about one section depth of each end | monotone convergence printed; finest within its measured % of Timoshenko (target 1 %); mid-span σ_zz within its measured % (target 2 %); the root peak printed per level (rising, not asserted) |
| (f) in `cantilever_study.rs` | the same studies with `Order::T4` (the corner tetrahedra of the same meshes) | as (a) | the T4 / Timoshenko ratio printed beside T10 per level; T4 worse than T10 at every level; pinned |
| (b) `gravity.rs` | the same bar, CapStart fixed, Gravity (0, −9810, 0), steel-s235; h 10, 5, 10/3 | w = ρ g A; tip w L⁴ / (8 E I) (Euler-Bernoulli), + w L² / (2 k G A) (Timoshenko), Roark's Formulas for Stress and Strain, Table 8.1 case 2a (uniform load, fixed end); total reaction = ρ g V | tip within measured %; Σ reaction force = −ρ g V to the pinned relative (target 1e-9) |
| (e) `gravity.rs` | bar along z hanging: CapEnd (z = 100) roller, two Point supports at top corners removing the in-plane slides and the turn about z, Gravity (0, 0, −9810), steel-s235; h 10, 5 | Timoshenko & Goodier, Theory of Elasticity §97 (a prismatic bar hanging under its own weight): σ_zz = ρ g z (linear, zero at the free end), elongation ρ g L² / (2 E); reaction ρ g V | elongation (mean w over CapStart) within measured % (the roller holds the top plane, where the exact solution's top bulges by ν ρ g r² / (2E): about 0.15 %, stated); nodal σ_zz at the mid-height nodes against ρ g z within measured %; reaction to the pinned relative |
| (c) `kirsch.rs` | volmesh_core's quarter plate (100 x 100, hole r 10, thickness 2 = the full plate W 200, d 20, d/W = 0.1), rollers on x = 0, y = 0 (symmetry) and z = 0 (mid-plane symmetry), Force (σ·100·2, 0, 0) on x = 100 with σ = 100 MPa; h 15.7, 7.86, 3.93 (the finest on PCG by a 64 MiB budget: Auto takes PCG because the envelope refuses TooLarge — asserted) | Kirsch (1898): Kt = 3 for the infinite plate; finite width, Heywood's formula Kt_net = 2 + (1 − d/W)³ = 2.729, gross Kt = Kt_net / (1 − d/W) = 3.032 (Heywood, Designing by Photoelasticity, 1952, as given with Howland's 1930 series solution in Pilkey & Pilkey, Peterson's Stress Concentration Factors, 3rd ed., ch. 4) | σ_xx at the hole edge (0, 10) / σ printed per level beside 3 and 3.032; finest within its measured % of 3.032 (target 3 %; the uniform-h mesher gives 4 pieces per quarter circle at h 3.93, stated) |
| (d) `lame.rs` | quarter annulus r_i 10, r_o 20 (lines on the x and y axes, arcs), extruded 10 along z; rollers on x = 0, y = 0 and CapStart z = 0; Pressure 100 MPa on the inner cylinder face; the other end free = OPEN ENDS (σ_zz = 0); h 5, 2.5 | Lamé, open-ended (plane stress, which is the exact 3D solution here: σ_zz = 0, ε_zz uniform, the roller end consistent): σ_θ(r) = p r_i² / (r_o² − r_i²) (1 + r_o²/r²) = 166.7 / 66.7 MPa at r_i / r_o; σ_r(r_i) = −p, σ_r(r_o) = 0; u(r) = p r_i² / (E (r_o² − r_i²)) ((1 − ν) r + (1 + ν) r_o²/r) (Timoshenko & Goodier §33; Roark Table 13.5 case 1b) | hoop stress and radial displacement at r_i and r_o (mean over those faces' nodes, polar components) within measured % (target 1 %) |
| (g) `transverse.rs` | bar 10 x 10 x 20 along z, CapStart roller + two Point supports, Force (0, 0, F) on CapEnd; study 1 build = None (load along the build axis), study 2 build = the rotation taking material z to part x (load across it) | uniaxial stress: δ = F L / (A E) with E_z, then E_xy, so δ_along / δ_across = E_xy / E_z = 1.5 from the fixture (Jones, Mechanics of Composite Materials §2.4) | ratio to the pinned relative (target 1e-10: a uniform stress is exact for T10) |
| `rigid.rs` | the bar with: one roller on CapStart (the brief's case: held only by friction-free rollers on one face); CapStart fixed; three rollers (x = 0, y = 0, z = 0 of the box); one Point; no support | the six rigid modes by hand | `Unconstrained` with exactly `SlidePlane { normal z }` + `Rotate { axis z, through c }` and its words; fixed -> held; three orthogonal rollers -> held; one point (x, y, z) -> `RotateAny`; none -> `TranslateAny` + `RotateAny`; the oblique case: the whole Lamé study rotated by an arbitrary rotation R (nodes rotated, so every roller is oblique) gives R u to the pinned relative and the same hoop stress |
| `refuse.rs` | each refusal by name | — | `NoSuchFace` (a Name the mesh lacks, support and load), `LoadOnSupport`, `RollerNotPlanar` (roller on the annulus's cylinder face, deviation printed), `NoSuchNode`, `NoLoad`, `Material(MaterialField { field: Poisson })` from `steel-a36`, `TooLarge { elements, dofs, .. }` (small budget, both counts asserted), `Solve(NotConverged { iterations, residual })` (Road::Pcg with pcg_rel_tol 1e-15, below the measured attainable floor, on the h 10 bar: 4 n iterations then the refusal, no field returned), `OutsideLinear` flagged with the numbers returned (a load past yield), `Unconstrained` |
| `balance.rs` | — | Clapeyron: ½ fᵀ u = U | `Unbalanced` refused for a PCG stop of 1e-3 (the free-DOF residual becomes the imbalance); energy ½ uᵀ K u = ½ fᵀ u to the pinned relative; reactions per support sum to the total; the safety line carries material_core's StrengthNote for a printed material (`pla` with Process::Printed { infill: 1 }: `printed: no interlayer data, factor of safety is an upper bound`) and `recalled` true |

Go-red by mutation, one per new test table (logged .txt with rc, the file restored and its sha256 compared to the
pre-mutation sha256): (a) the Voigt shear factor (B's xy row at half engineering shear, `element.rs` row 5) -> cantilever
red; (f) the T4 path silently running T10 -> red; (b) gravity's ρ dropped from b -> red; (e) reactions without the − f
term -> red; (c) a dropped symmetry roller (Roller supports contributing no direction in `support.rs`) -> Unconstrained,
red; (d) the pressure sign flipped in the study's load assembly -> red; (g) the build orientation ignored -> ratio 1, red;
rigid.rs: the rotation half of the 6-row dropped -> red; refuse.rs: the NoSuchFace check removed -> red; balance.rs: the
balance check disabled -> red.

Guards: the baseline names identical after apart from the added tests (`cargo test --offline --no-fail-fast -p geom_core -p
sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core -p fea_core`); `cargo check -p fea_core
--no-default-features` rc 0 (fea_core's own no_std proof, as SR1330) with a go-red (a `std::` path in src -> red);
`./arroyo gates` before the commit (deps the known red at this base; every other row green, quoted); `bash
unaos/scripts/ledger-check.sh` count before and after (my row adds none).

## 5. Owed, named in the ledger row (not in this arc)

FEA-ESTIMATE (A6: ZZ recovery and estimator, Richardson, MeshTooCoarse, OutsideLinear by strain / displacement); FEA-PIN
(the plan's `pin` on a cylinder face and a roller on a curved face by local normals); FEA-MULTIMATERIAL (per-material
recovery); VOLMESH-GRADED (a size field so a hole gets 16 pieces per quarter circle without a uniform fine h: the Kirsch
level that needs it costs 227 MB / 394 s on the envelope at h 3.93 today); FEA-PCG-STALL (block-Jacobi PCG's attainable
residual on bending, measured above: IC(0) or a better preconditioner); DOC-STUDY (D4) and FACE-STUDY (F4) consume
`run` / `free_modes`.

## MEASURE (the seat's reply, verbatim first line, and its nine conditions, built as part of the arc)

MEASURE: PASS — one core, real seam (VolMesh by path, acyclic), rigid check before assembly, both roads, measured costs before design.
Conditions: 1 Disconnected { pieces } (union-find over the active cells' shared nodes, before the rigid check; two-island test; go-red);
2 reactions projected onto each node's kept constrained directions, balance from the projected reactions (roller reaction purely normal, asserted);
3 doc on Unbalanced / balance: it sees only the rigid-body projection of the residual; Cost.residual = the TRUE |K_ff u - f| / |f| recomputed by SymCsr::mul on both roads; if the 1e-3 PCG test is not Unbalanced, report and gate on the true residual too;
4 Worst and Safety carry on_support (root peak true, Kirsch hole false);
5 results.md target vs measured per benchmark and level, MISS rows reported, no target widened; Kirsch comment states whether volmesh mid-edge nodes are on the true circle, measured;
6 pcg_max_iter a Study field (benchmarks pass 4n);
7 Study doc: units mm N s t / MPa, Force a uniform traction (no moment about the face centroid), homogeneous supports; FEA-PRESCRIBED owed;
8 total wall time of cargo test -p fea_core in results.md; no #[ignore]; the 227 MB envelope level stays out (TooLarge -> PCG asserted);
9 tol.ang rank threshold documented on free_modes with the (spread / size)^2 reasoning and the ~3e-5 limit; a test with a Fixed face about 1/100 of the body length still reads held.
