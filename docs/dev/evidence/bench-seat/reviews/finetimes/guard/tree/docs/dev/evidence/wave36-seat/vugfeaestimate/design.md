# VUGFEAESTIMATE (plan arc A6, FEA-ESTIMATE; LEDGER SR1335) — design for MEASURE

Executor vugfeaestimate (Opus), worktree /home/user/exec/vugfeaestimate, branch exec-rmbp-vugfeaestimate, cut 2d2d5901b
(measured: `git log --oneline -1` = `2d2d5901b cad: VUGFEASTATIC — add the linear static study to fea_core ...`;
`git status --short | wc -l` = 0).

## ALIGN:

(a) CODEX handler: **Vug** (docs/CODEX.md §2 row `Vug | 3D | Fusion 360, Cura | The Sculptor. CAD viewing, editing, and
CAM/Slicing`). Peter 2026-12-03, verbatim: "don't forget to add materials analysis so that designs can be tested in
software". This arc makes a study say how wrong it may be (plan §3.3, last paragraph). Seam: `shared-core`.

(b) BP-shape-2 (`docs/dev/blueprint/shape.md:14`) / BP-handlers-4 (`docs/dev/blueprint/handlers.md:16`) / R104: the
capability lands in ONE existing core, **`unaos/libs/cad/fea_core`** (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`,
`default-features = false` honest), extending SR1333's `run` result, never a second study path. The two callers, both
through the face core `vugface_core` (plan RD-1: F1 creates it, F2 links it into user-vug with alloc, F4 is the study face),
never by a face's own code:
  - host face `vessels/vug-view` -> vugface_core (F4) -> `volmesh_core::mesh_body` -> `fea_core::{coarse, roller_edges, run, richardson}`;
  - UnaOS face `unaos/crates/user-vug` -> vugface_core (F4, after F2) -> the SAME calls. (user-vug links only una-abi today,
    `unaos/crates/user-vug/Cargo.toml:51-52`, plan §1.0; this arc touches no face.)
  Exactly what each face will call and show (drawn once by vugface_core, identical on both):
  - `fea_core::coarse(&Study) -> Result<Vec<MeshTooCoarse>, FeaError>` and `fea_core::roller_edges(&Study) ->
    Result<Vec<RollerEdge>, FeaError>` while the study is set up (mesh only, no solve): each `MeshTooCoarse { name, measure,
    have, want }` line at the face it names ("mesh too coarse on [extrude side 4 0]: 2 edges per quarter turn, want 4"); each
    `RollerEdge` marked on the model ("singular-suspect: roller [extrude side 0 0] meets a free face at 180.0 degrees").
  - `fea_core::run(&Study) -> Result<StudyResult, FeaError>`; from the result, beside SR1333's fields: `estimate.eta_e`
    painted per element on the boundary (where the mesh is too coarse), `estimate.relative` as the energy-norm line
    ("error estimate 0.7 % (energy)"), `estimate.recovered` / `recovered_von_mises` as the optional recovered-stress band,
    `coarse` (the same flags as above, carried), `outside_linear` (now naming which test tripped: strain, displacement, or
    both, with the numbers), `worst.on_support` (now also true at a singular-suspect roller edge).
  - `fea_core::richardson(Level, Level, Option<Level>, threshold) -> Result<Richardson, FeaError>` when the face has run the
    same study on the mesh and on one twice as coarse (the face asks volmesh_core for both meshes; fea_core never meshes):
    per reported quantity `+/- x %` (`Bound`), or "singular-suspect at (x, y, z)" (`OnSupport`), or "peak moved between
    meshes" (`Moved`), or nothing (`NoValue`); `unconverged` shown beside the factor of safety.
  - Every refusal at what it names (new: `NotSameStudy { what }` and `NotRefined { ratio }` on the Richardson line,
    `Recovery { node }` on the study row).
  - Lines outside the core in THIS arc: NONE of code. Outside `unaos/libs/cad/fea_core/**` the diff is bookkeeping:
    the fea_core row of `unaos/libs/cad/README.md`, one row at the END of `docs/dev/LEDGER.md`, one clause in
    `docs/dev/blueprint/vug.md` line 7 (exact-substring insert, below), the evidence dir
    `docs/dev/evidence/wave36-seat/vugfeaestimate/`. No Cargo.toml / Cargo.lock change (no new dependency: fea_core already
    takes geom_core, material_core, volmesh_core, libm). No kernel, unaos/crates, handlers/vug, vessels/vug-view,
    volmesh_core, material_core or geom_core file; no docs/dev/exec-branches.txt (rule 21).

  No private stand-in, measured at the cut: the patch fits solve with geom_core `cholesky_solve` (`geom_core/src/linalg.rs:121`)
  after a conditioning check by `jacobi_sym` (`:42`); the compliance is material_core's `Material::compliance`
  (`material_core/src/matrix.rs:148`), rotated into the part frame with material_core's own `rotate_stiffness`
  (`matrix.rs:208`) through the Reuter identity S' = R_T · rotate_stiffness(R_T⁻¹ S R_T⁻¹, Q) · R_T, R_T = diag(1,1,1,2,2,2)
  (the Bond strain matrix is R_T M R_T⁻¹; Reuter, Am. J. Phys. 39 (1971); Ting, Anisotropic Elasticity §2.8), checked by
  S'·D' = I in a test; the element quadrature is fea_core's own `quad::TET11` (Keast, degree 4) with `shape` and
  `b_matrix` (`element.rs:75`); the Gauss-point stresses SPR fits are SR1333's `StudyResult::gauss` (no recomputation); the
  energy is SR1333's `energy`; the mesh, its corner/mid order and its face Names are volmesh_core's `VolMesh`
  (`volmesh_core/src/lib.rs:208`). No eigen solver, Cholesky, mesh type, material figure or rule of fea_core's own.

(c) Rows kept, each checked against this diff:
  - BP-shape-2: the capability is in one no_std core under unaos/libs/cad that both faces will link; no kernel link added —
    kept. BP-shape-4: subsystem names only (ErrorEstimate, MeshTooCoarse, RollerEdge, Richardson, ...) — kept.
    BP-shape-10: no dependency added — kept. BP-shape-11: `SPDX-License-Identifier: LGPL-3.0-or-later` exactly as fea_core's
    files — kept.
  - BP-handlers-4: one core, both faces through vugface_core; nothing face-only built — kept.
  - BP-vug-1 (f64): every recovered stress, estimate, angle and extrapolation is f64 — kept.
  - BP-vug-2 (one Tol): geometric comparisons take the study's `Tol`: a face is curved when a node lies more than `tol.lin`
    off its first triangle's plane (the SAME `plane_deviation` fn the roller check uses, moved out of `frames` unchanged);
    the per-quarter-turn comparison is in angle with `tol.ang` (have < want exactly when φ_max > (π/2)/want + tol.ang); the
    across-extent side sets are the nodes within `tol.lin` of the extreme; the patch fit's conditioning threshold is
    `tol.ang` as a relative eigenvalue ratio (the free_modes precedent, `study.rs:198` doc). The thresholds that are NOT
    geometric are the caller's Study fields with documented defaults, never hidden constants: `min_across` (MIN_ACROSS 2,
    the plan's "two T10 elements across"), `min_per_quarter` (MIN_PER_QUARTER 4, measured below), `roller_edge_deg`
    (ROLLER_EDGE_DEG 5, measured below), `linear_strain` (LINEAR_STRAIN 1.0 x the yield strain, plan §3.3), `linear_displacement`
    (LINEAR_DISPLACEMENT 0.01 x the body's bounding diagonal, plan §3.3); Richardson's `threshold` argument (UNCONVERGED 0.10,
    plan §3.3) — kept.
  - BP-vug-4 (pure): value in, value or named refusal out; Vec and BTreeMap only; no clock (timings are the tests'); every
    new allocation counted against the study's budget before it is made (`TooLarge`) — kept.
  - BP-vug-3, -5, -6, -7: not touched.
  - vug.md: the arc ADDS one invariant (what every study result carries about its own error), so line 7's fea_core clause
    gains one sentence by exact-substring insert. Before (the end of the current fea_core parenthesis, quoted from vug.md:7):
    `and refuses `Unbalanced` unless the reactions balance the applied force and moment to the caller's tolerance; exercised by the benchmark tests of `cargo test -p fea_core`)`
    After:
    `and refuses `Unbalanced` unless the reactions balance the applied force and moment to the caller's tolerance; exercised by the benchmark tests of `cargo test -p fea_core`; VUGFEAESTIMATE SR1335: every study result carries its own error estimate (the Zienkiewicz-Zhu energy-norm estimate per element and its relative global value, from a superconvergent patch recovery that stands beside the averaged field), a coarse mesh is flagged `MeshTooCoarse` naming the face, and a Richardson estimate reports `OnSupport` or `Moved` instead of a number where no bound exists; exercised by the effectivity tests of `cargo test -p fea_core`)`
    No other vug.md text changes; the line stays one line (52 lines, cap 119).

(d) LAWS sections governing the arc: §3 (one arc; the blueprint front gate; commit on the executor branch; never stash /
push / rewrite; the ledger row), §4 (Opus; builds and proves its own fixtures; go-red by mutation), §5 (verification from
execution: every claim a printed number from a run, measured then pinned; a pipe never scores a verdict; a check that
cannot fire is absent, hence one go-red per new test table; "require a property, never a limitation"), §8 (R131: this design
before any edit; facts and shas, no claim words). HEAD rules 1-21 (18 ALIGN, 19 gates before the commit, 20 ledger row
shape, 21 no exec-branches edit). The brief's cargo, scratch and kill rules.

## 1. Measured at the cut (2d2d5901b)

### 1.1 The code I extend

- `study.rs:262` `run` = resolve, `support::frames` (`support.rs:204`), `connected`, `rigid_modes`, `constitutive`
  (`assemble.rs:23`), loads, `solve::solve`, `result::results` (`result.rs:165`). `StudyResult` (`result.rs:127`) carries
  `gauss: Vec<(u32, GaussStress)>` (stiffness-rule points: TET4 straight T10, TET11 curved, TET1 T4), `nodal_stress`
  (volume-weighted), `worst: Worst { .., on_support }` (`result.rs:33`), `safety`, `outside_linear: Option<OutsideLinear {
  peak, yield_strength }>` (`result.rs:76`, set when the peak nodal von Mises exceeds S_y), `energy` = ½ uᵀ K u, `cost`.
- `on_support` is `Frames::on_hard_support` (`support.rs:193`): Fixed or Point nodes, widened by one element layer in
  `results` (`result.rs:206-215`). A roller node is never flagged; the doc owes the non-symmetry roller edge to this arc
  (`result.rs:38-43`).
- The roller planarity check is inline in `frames` (`support.rs:251-266`): the first triangle's plane, the largest node
  distance, `RollerNotPlanar` past `tol.lin`.
- Baseline suites (this cut, `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p
  brep_core -p volmesh_core -p material_core -p fea_core -- --nocapture --test-threads=1`, private target dir): rc 0, 63
  test-result lines, **228 passed / 0 failed / 0 ignored**, fea_core **41** (22 binaries + its unit test); 4 m 28 s real
  including the compile. The 228 names are saved by crate:file::name for the after-diff.

### 1.2 Measurements made for this design (a scratch probe crate linking the cut's crates by path, release profile, the
SR1333 benchmark set-ups re-built exactly; log `logs/probe-1.txt`, `probe-2.txt`, `probe-3.txt`)

**Recovery at every SR1333 stress sample point** (relative error of the sampled quantity; "avg" is today's
volume-weighted field; SPR = Zienkiewicz-Zhu 1992 patch recovery as designed in §2.1; L2 = the ZZ 1987 global L2
projection onto the continuous T10 field):

| benchmark, sample | h | avg | SPR | L2 |
|---|---|---|---|---|
| (a) cantilever mid-span σ_zz, y = 10 | 10 / 5 / 3.333 | +2.459 / +0.225 / +0.113 % | −5.286 / −0.492 / −0.122 % | +2.732 / +0.289 / +0.110 % |
| (c) Kirsch Kt at (0, 10) vs Heywood | 7.86 / 5.24 / 3.93 | −13.37 / −6.50 / −3.57 % | −8.03 / −3.39 / −1.12 % | −10.73 / −5.36 / −2.98 % |
| (d) Lamé hoop r_i | 10 / 5 / 2.5 | −4.605 / −1.091 / −0.437 % | −8.965 / −1.045 / −0.053 % | −1.717 / −0.347 / −0.195 % |
| (d) Lamé hoop r_o | 10 / 5 / 2.5 | −1.675 / −0.371 / −0.053 % | −1.403 / +0.360 / +0.079 % | −0.952 / −0.091 / −0.001 % |
| (d) Lamé σ_r r_i (−100 MPa) | 10 / 5 / 2.5 | −103.29 / −98.91 / −99.30 | −110.00 / −98.29 / −99.62 | −98.99 / −98.50 / −99.40 |
| (d) Lamé σ_r r_o (0) | 10 / 5 / 2.5 | −0.204 / 0.325 / 0.051 | −0.199 / 0.171 / 0.050 | −1.031 / 0.267 / 0.037 |
| (e) hanging bar mid-height σ_zz | 10 / 5 / 3.333 | +4.5e-8 / +3.3e-12 / −7.2e-14 | −2.6e-7 / −5.1e-13 / −1.3e-13 | +1.1e-6 / +3.8e-11 / −3.9e-13 |
| (g) transverse, uniform: max nodal error | 5 | 1.4e-13 | 8.7e-13 | 1.7e-13 |

Neither recovery is no worse than today's at every point: SPR is better at the hole and worse in bending at the free
surface (the known boundary weakness of patch recovery: a boundary vertex's patch extrapolates, ZZ 1992 Part 1 §5); L2 is
worse at (a) h 10 / 5, (d) σ_r r_i h 5, σ_r r_o h 10. **Decision: the recovered field STANDS BESIDE the SR1333 average**
(`estimate.recovered`), it does not replace the reported `nodal_stress` / `nodal_von_mises` / `worst` / `safety`. The table
above is the proof (rebuilt and pinned by the tests); a second reason: every SR1333 test pins the averaged field (Lamé 5e-5,
Kirsch 1e-4), and the brief keeps every SR1333 test unchanged.

**Effectivity θ = η / ‖e‖ (energy norm)**, η from SPR and from L2:

| case | h | η SPR | η L2 | true ‖e‖ | θ SPR | θ L2 |
|---|---|---|---|---|---|---|
| Lamé, closed form by quadrature | 10 / 5 / 2.5 | 0.9224 / 0.2905 / 0.08742 | 0.5645 / 0.1980 / 0.06575 | 0.8937 / 0.2849 / 0.08914 | 1.032 / 1.020 / 0.981 | 0.632 / 0.695 / 0.738 |
| hanging bar vs σ_zz = ρ g z | 10 / 5 / 3.333 | 1.749e-6 / 6.97e-7 / 3.77e-7 | 8.66e-7 / 4.41e-7 / 2.71e-7 | 2.181e-6 / 1.623e-6 / 1.520e-6 | 0.802 / 0.430 / 0.248 | 0.397 / 0.272 / 0.178 |
| transverse (uniform) | 5 | 2.0e-15 | 7.1e-16 | 2.1e-15 | (0/0) | (0/0) |
| cantilever vs the finest (h 3.333) | 10 / 5 | 0.5962 / 0.2257 | 0.2976 / 0.1489 | 0.4878 / 0.2004 | 1.222 / 1.126 | 0.610 / 0.743 |
| Kirsch vs the finest (h 3.93) | 7.86 / 5.24 | 0.5719 / 0.2488 | 0.3606 / 0.1482 | 0.5010 / 0.1821 | 1.142 / 1.367 | 0.720 / 0.814 |

Lamé η rate 1.667 (10 -> 5), 1.732 (5 -> 2.5); true 1.649, 1.676. **SPR is the estimator's recovery** (θ within 2 % of 1
on Lamé; L2 under-estimates by 26-37 %, as the literature says of projection on quadratics: Ainsworth & Oden, A Posteriori
Error Estimation in FEA, 2000, ch. 4). The energy identity Σ_e ∫ σ_h : S : σ_h = uᵀ K u holds to 1.6e-14 / 3.5e-14 / 4.2e-14
(hanging bar), so the compliance, the quadrature and σ_h agree with the assembled stiffness. **The hanging bar is not a
clean effectivity case**: SR1333's set-up holds the top face on a roller, while T&G §97's closed form bulges the top by
ν ρ g r² / (2E); the "true" error against ρ g z floors at 1.5e-6 and sits in the top element layer (the probe's largest
true-error elements are at z = 97.5-99.2 at every level): it measures the model difference, which the estimator rightly does
not see, so θ falls. A traction-hung bar would be exact (T10 holds the quadratic displacement), giving 0/0; and it is
refused today by SR1333's balance check (finding below). The test prints both columns for the hanging bar: θ against the
closed form (pinned, with this explanation) and θ against the finest mesh.

**Peak bytes**: the probe's counting global allocator measured the SR1333 `run` heap peak at the cut (bytes): cantilever
6,131,408 / 48,955,952 / 169,826,784 (h 10 / 5 / 3.333), Lamé 1,851,840 / 11,949,056 / 99,111,376 (h 10 / 5 / 2.5),
Kirsch PCG 100,046,752 / 226,107,088 / 408,073,456 (h 7.86 / 5.24 / 3.93); the SPR fit plus the estimator measured
48,233 / 277,129 / 953,400 bytes extra on the cantilever levels (39 ms at h 3.333 in release), run after the assembly's
triplets are freed. Accounted `Cost.bytes` at the cut: 8,692,448 / 69,442,784 / 240,884,384 (cantilever).

**Roller edges (item 7): detectable from the mesh and the supports alone.** For every edge shared by a boundary triangle
of a roller face and a boundary triangle of a face no support holds, the interior dihedral angle α from the roller's plane
normal and the free triangle's QUADRATIC surface normal at the shared edge's mid node (`face_shape` derivatives), convex /
re-entrant by the free triangle's third corner against the roller plane:

| mesh, rollers | edges | α measured (degrees) |
|---|---|---|
| Kirsch symmetry rollers, h 7.86 / 3.93 | 71 / 138 | 89.99999999999997 .. 90.806 / 89.99999999999999 .. 90.106 |
| Lamé symmetry rollers, h 10 / 5 / 2.5 | 14 / 27 / 54 | 89.894 .. 90.806 / 89.980 .. 90.106 / 89.9996 .. 90.020 |
| hanging bar top roller, h 5 | 8 | 90.0 |
| trapezoid, bottom roller, side at 65 degrees | 28 | 65.0004 (16), 90.0 (12) |
| trapezoid, side at 120 degrees | 26 | 119.99999 (16), 90.0 (10) |
| bar with the bottom split in two collinear faces, roller on one | 22 | 180.0 (8), 90.0 (14) |

The largest deviation on a true 90-degree edge, 0.806 degrees, is the quadratic normal's error at volmesh_core's coarsest
arc piece (45 degrees, MAX_ARC_STEP); ROLLER_EDGE_DEG 5 clears it six-fold. The mechanics (Williams, J. Appl. Mech. 19
(1952) 526-528; the roller is a symmetry plane, so the corner reflects to a free-free wedge of angle 2α): the stress is
singular when 2α > 180 degrees, i.e. α > 90; the order of the singularity falls to zero as α -> 90, so a 5-degree margin
excludes only near-flat corners. The study with the roller on half of the split bottom (pressure 1 MPa on top, rollers on
x = 0 and z = 0): the worst point is ON the roller edge x = 5, y = 0 at h 2.5 and h 1.25 and rises 1.800 -> 2.976 -> 3.420
MPa (h 5 / 2.5 / 1.25), while SR1333's `on_support` reads false at every level. So item 7 is BUILT here, not owed.

**Mesh too coarse (item 6): measurable from VolMesh alone, no brep surface needed.**
- Per quarter turn: the angle one element edge subtends, from its own three nodes, φ = 4 atan(2 s / c) (c the chord, s
  the mid node's distance from the chord midpoint: exact for an edge on a circle). volmesh_core places mid nodes by the
  sweep map at the parametric midpoint (measured in SR1333: largest |r − 10| = 0.0 on the hole), so circumferential
  edges are true arcs; an edge in another direction on a swept surface has a smaller normal curvature, so the largest φ
  over the face's edges is the circumferential piece. Measured have = (π/2) / φ_max: Kirsch hole 2.000 / 3.000 / 4.000
  (h 7.86 / 5.24 / 3.93, matching volmesh's piece counts); Lamé inner 2 / 4 / 7, outer 4 / 7 / 13 (h 10 / 5 / 2.5); every
  planar face has φ_max = 0.
- Across the smallest extent: the face's dominant normal n̄ (the top eigenvector of Σ area · n nᵀ over its triangles,
  `jacobi_sym`), the candidate directions d ⟂ n̄ perpendicular to the face's own boundary edges, the width min_d (extent of
  its nodes along d) (an over-estimate when the minimum is across a hull chord that is no boundary edge: lenient, never
  strict), then the hops of the face's corner-edge graph from the nodes at the low extreme to those at the high extreme
  (breadth-first). Measured: Kirsch hole and side faces width 2.000 (the thickness) hops 1 at every level, caps width 100
  hops 16 / 23 / 32; Lamé sides width 10 hops 1 / 2 / 4; the bar's faces width 10 hops 1 (h 10) / 2 (h 5).
- Firing at the defaults (MIN_ACROSS 2, MIN_PER_QUARTER 4): Kirsch 5 faces per level by thickness (one T10 layer through
  the 2 mm plate) plus the hole by quarter turn at h 7.86 and 5.24; Lamé h 10 four faces; bar h 10 six faces; nothing at
  Lamé h 5 / 2.5, bar h 5, Kirsch h 3.93 by quarter turn.
- **Flag, not refusal**, against the plan's refusal, justified by SR1333's own Kirsch numbers: Kt is −13.4 / −6.5 / −3.6 % at
  2 / 3 / 4 edges per quarter circle; at 4 the error is within the order of the plan's 3 % target and the Richardson estimate
  on the factor of safety brackets it (e = 4.6 % from the h 7.86 / 3.93 pair against the true 3.6 %); a refusal would withhold
  a result whose own uncertainty the study now prints, while a flag names the face with have / want and the numbers stay
  beside it (SR1333's precedent for OutsideLinear). MIN_PER_QUARTER 4 is the smallest count the suite measured within 5 %;
  the plan's 16 is for 3 % and needs VOLMESH-GRADED to be measured.

**Richardson inputs** (the reported quantities per level; h_rep = (V / N)^(1/3) from the mesh):
- cantilever h 10 / 5 / 3.333: h_rep 4.368 / 2.184 / 1.443 (ratios 2.000, 1.514); peak von Mises on_support at every
  level; peak |u| 0.197979 / 0.199948 / 0.200352 on the tip face; factor of safety on_support; the tip mean (the benchmark
  quantity) 0.197403 / 0.199380 / 0.199782 against Timoshenko 0.20156.
- Lamé h 10 / 5 / 2.5: h_rep 4.030 / 2.159 / 1.066; peak von Mises 243.291 / 237.222 / 234.581 on the inner face (closed
  form 233.333); factor 0.96592 / 0.99063 / 1.00179; inner hoop mean 158.992 / 164.848 / 165.938 (closed form 166.667).
- Kirsch h 7.86 / 5.24 / 3.93: h_rep 2.164 / 1.649 / 1.354 (the 2 mm thickness keeps ONE layer, so (V/N)^(1/3) refines as
  h^(2/3): ratio 1.60 for h 7.86 / 3.93, a conservative, larger e); factor 0.88621 / 0.82480 / 0.77766 at (0, 10).
- The deliberately coarse study: the T4 counter-example on Lamé, h 5 / 2.5: factor 1.21540 then 1.06889, both on the
  inner face; theoretical p = 1 for T4 gives e ≈ 14 % > 10 %: `unconverged`. The T10 Lamé pairs give e ≈ 1 %: converged.
  (Lamé h 20 and Kirsch h 15.72 are refused by volmesh_core `MeshTooCoarse`, so no coarser T10 level exists.)

**Finding outside this arc (reported, not fixed)**: SR1333's balance divides the force residual by |Σ f| unless Σ f is
EXACTLY zero (`result.rs:301`), so a self-equilibrated load set (the traction-hung bar: top traction = weight) is refused
`Unbalanced` with force_rel 6.2 (h 10) / 89.7 (h 5) because Σ f is 1e-13, not 0. Owed: FEA-BALANCE-SELFEQ (scale by
max(|Σ f|, Σ |f_i|)). No benchmark of this arc needs it.

## 2. The mechanism (what I build in fea_core, by fn)

### 2.1 RECOVERY: superconvergent patch recovery (new `src/estimate.rs`)

Zienkiewicz & Zhu, "The superconvergent patch recovery and a posteriori error estimates. Part 1: The recovery technique",
IJNME 33 (1992) 1331-1364. Chosen over the ZZ 1987 nodal projection (IJNME 24 (1987) 337-357) on the effectivity table above.
- Vertex patches: for each corner node v (T10: `0..corners`; T4: every active node), the elements containing it.
- Fit, per stress component, a complete polynomial of the element's displacement degree p (T10: p = 2, ten terms 1, x,
  y, z, x², y², z², xy, yz, zx; T4: p = 1, four terms) to the patch's Gauss-point stresses (SR1333's `StudyResult::gauss`:
  the points and σ_h already computed) by least squares, in local coordinates (x − x_v) / s, s the patch radius (the farthest
  point), the normal matrix A = Σ φ φᵀ shared by the six components.
- Conditioning: the eigenvalues of A (`jacobi_sym`); accepted when λ_min > tol.ang · λ_max; otherwise the degree-1 fit on
  the same patch; otherwise the patch grows by one ring (every element sharing a corner with it), up to three rings, then
  `FeaError::Recovery { node }` (never reached in the suite; the probe needed ring 0 everywhere: degree-1 fallbacks 2 / 3 /
  13 of 55 / 273 / 930 vertices on the cantilever, 80 / 157 / 282 of 722 / 1574 / 2800 on the one-layer Kirsch plate).
  Each fit solves with geom_core `cholesky_solve` (six right-hand sides, the normal matrix copied per component).
- Values: a vertex takes its own patch polynomial at x_v (the constant term); a T10 mid-edge node the mean of its two end
  vertices' polynomials at its position (ZZ 1992 §3).
- Result: `ErrorEstimate::recovered: Vec<[f64; 6]>` (Voigt, MPa, per active node), `recovered_von_mises`,
  `recovered_worst: (node, point, von_mises)`, `patches: Patches { degree_full, degree_one, grown }`. It stands BESIDE
  the averaged field (§1.2).

### 2.2 THE ESTIMATOR (same file)

- σ*(x) = Σ_k N_k(ξ) σ*_k over the element's nodes (its own shape functions), σ_h(x) = D B(ξ) u_e (`b_matrix`, D from
  `constitutive`), η_e² = ∫_e (σ* − σ_h) : S' : (σ* − σ_h) dV on `quad::TET11` (degree 4: the integrand is degree 4 on a
  straight T10 — σ* quadratic, σ_h linear — so the rule is exact there; on a curved element approximate, as the stiffness).
  S' = `compliance(material, build)`, the new pub fn beside `constitutive` (the Reuter identity in (b)).
- η = sqrt(Σ η_e²); |u|_E² = 2 × SR1333's `energy`; relative = η / sqrt(|u|_E² + η²) (plan §3.3, ZZ 1987).
- Exposed: `ErrorEstimate { recovered, recovered_von_mises, recovered_worst, eta_e: Vec<f64> (η_e per element, N mm^½ ... the
  energy-norm unit sqrt(N mm)), eta, energy_norm, relative, patches }` as `StudyResult::estimate`.
- `pub fn energy_error(s: &Study, r: &StudyResult, field: &dyn Fn(Vec3) -> [f64; 6]) -> Result<Vec<f64>, FeaError>`: per
  element ∫ (f − σ_h) : S' : (f − σ_h) dV with the same quadrature — the estimator's integral with a caller's field, which
  is how the tests compute the TRUE error from a closed form (independent check: with f = 0 it must equal uᵀ K u, the
  assembled stiffness's energy, measured 1.6e-14 in the probe).
- Cost: the bytes (recovered 48 B / node, von Mises 8 B / node, η_e 8 B / element, vertex-to-element adjacency 4 x 8 B /
  element + 24 B / corner, Gauss offsets 8 B / element) are counted BEFORE allocation against `budget − held K`
  (`TooLarge` with the counts), and `Cost.bytes = max(SR1333's, held K + the estimate's)`; at every benchmark the
  assembly peak stays the maximum, so `Cost.bytes` and the measured heap peak are unchanged (asserted, §4).

### 2.3 RICHARDSON (new `src/richardson.rs`)

```rust
pub struct Level<'a> { pub study: &'a Study<'a>, pub result: &'a StudyResult }
pub enum Extrapolated {
    Bound { fine: f64, coarse: f64, error: f64, relative: f64, p: f64, observed: bool, extrapolated: f64 },
    OnSupport { at: Vec3 },              // a value at a singular-suspect point (Worst / Safety on_support)
    Moved { fine_at: Vec3, coarse_at: Vec3 },
    NoValue,                             // the quantity does not exist on a level (no strength; no tension)
}
pub struct Richardson { pub ratio: f64, pub ratio_third: Option<f64>, pub peak_von_mises: Extrapolated,
    pub peak_displacement: Extrapolated, pub min_safety: Extrapolated, pub threshold: f64, pub unconverged: bool }
pub const UNCONVERGED: f64 = 0.10;
pub fn richardson(fine: Level, coarse: Level, third: Option<Level>, threshold: f64) -> Result<Richardson, FeaError>;
pub fn extrapolate(fine: (f64, f64), coarse: (f64, f64), third: Option<(f64, f64)>, p: f64) -> Extrapolated; // (value, h)
```
- Sameness: the two (three) studies must have the same material, order, build, process, supports and loads (names and
  values; the meshes differ), else `NotSameStudy { what }` naming the first field that differs. h_rep = (V / N)^(1/3) from
  each mesh (V by `volume`, the stiffness rule); r = h_coarse / h_fine must exceed 1 + tol.ang, else `NotRefined { ratio }`.
- Per quantity: peak von Mises (SR1333's `worst`), peak displacement magnitude (new `StudyResult::peak_displacement:
  Peak { node, point, value }`), minimum factor of safety (`safety`); `OnSupport` when either level's point is on_support;
  `Moved` when the two points are farther apart than the coarse h_rep AND share no boundary face Name; `NoValue` when a level
  has none; else `Bound` with e = |q_h − q_2h| / (r^p − 1), relative = e / |q_h|, extrapolated = q_h + (q_h − q_2h) / (r^p − 1).
- p: theoretical per quantity unless a third level is given: T10 p = 2, T4 p = 1 for all three quantities (the energy-norm
  rate O(h^k) of degree-k elements, Strang & Fix, An Analysis of the FEM, 1973, ch. 3; conservative for displacement, which
  converges at h^(k+1) in L2). With a third level at the same place: the observed p of Celik et al., J. Fluids Eng. 130
  (2008) 078001, for unequal ratios (fixed-point iteration p = |ln|ε32/ε21| + q(p)| / ln r21, q(p) = ln((r21^p − s) /
  (r32^p − s)), s = sign(ε32/ε21), at most 100 steps, stop when the change is at most tol.ang); an oscillating sequence (s < 0),
  a non-finite or non-positive p keeps the theoretical p with `observed: false`.
- `unconverged` = the factor of safety's `Bound.relative` > threshold, or the factor of safety is `OnSupport` / `Moved` (no
  bound exists, so convergence is not shown); `NoValue` -> false (no factor exists to qualify).

### 2.4 OUTSIDE LINEAR completed (`result.rs`)

`OutsideLinear { peak, yield_strength, strain: Option<Exceeds>, displacement: Exceeds, tripped: Tripped }`:
- `peak`, `yield_strength` kept with SR1333's meaning (peak nodal von Mises, S_y; `yield_strength` is NaN when the material
  has no yield strength, documented), so SR1333's test reads them unchanged.
- The strain test: the uniaxial-equivalent strain σ_vm / E at the worst node against `linear_strain` × the yield strain
  S_y / E (isotropic Young; a material without yield or Young has no strain test, `strain: None`). With the default 1.0 it
  trips exactly where SR1333's stress test tripped (σ_vm > S_y), stated, so the von Mises yield surface is the criterion
  in every stress state.
- The displacement test: the peak |u| (new `peak_displacement`) against `linear_displacement` × the active nodes'
  bounding diagonal (`support::centre`), default 0.01 (plan §3.3).
- `Exceeds { value, limit, at }`; `tripped: Tripped::{Strain, Displacement, Both}`; the flag (`Some`) is set when either
  trips; the numbers are always returned (SR1333's decision: a flag, not a refusal).

### 2.5 MESH TOO COARSE (new `src/coarse.rs`)

`pub struct MeshTooCoarse { pub name: Name, pub measure: Measure, pub have: f64, pub want: f64 }`,
`pub enum Measure { Across, PerQuarterTurn }`, `pub fn coarse(s: &Study) -> Result<Vec<MeshTooCoarse>, FeaError>` over
the VolMesh's boundary (six nodes per triangle, whatever the study's order) with the two measures of §1.2, faces in
first-appearance order, Across before PerQuarterTurn; `run` carries the same list in `StudyResult::coarse`. A flag
(§1.2's justification); the thresholds are `Study::min_across` and `min_per_quarter`.

### 2.6 THE ROLLER EDGE (`support.rs`)

- `plane_deviation(nodes, tris) -> (normal, deviation)` moved out of `frames` unchanged (one fn for RollerNotPlanar and
  the curved-face test).
- `pub fn roller_edges(s: &Study) -> Result<Vec<RollerEdge>, FeaError>`, `RollerEdge { support, name, at, degrees }`: the
  edges of §1.2 whose α exceeds 90 + `roller_edge_deg`; "free" = a boundary triangle whose Name no Fixed or Roller support
  holds (a loaded face is free).
- Their corner and mid nodes join the singular-suspect set, so `Worst::on_support` / `Safety::on_support` (widened one element
  layer exactly as SR1333 widens a Fixed face) also read true there; `Frames::on_hard_support` becomes
  `Frames::singular_suspect` (hard OR roller edge). Every SR1333 benchmark's rollers measure α within 0.81 degrees of 90, so no
  SR1333 flag changes (Kirsch `!on_support` stays asserted).

### 2.7 Study fields (`study.rs`), FeaError (`lib.rs`)

- `Study` gains `min_across: usize`, `min_per_quarter: usize`, `roller_edge_deg: f64`, `linear_strain: f64`,
  `linear_displacement: f64`; `Study::new` fills MIN_ACROSS 2, MIN_PER_QUARTER 4, ROLLER_EDGE_DEG 5.0, LINEAR_STRAIN 1.0,
  LINEAR_DISPLACEMENT 0.01 (each exported with its source line). No SR1333 test builds a Study literal (measured: they use
  `Study::new` and field assignment), so they compile unchanged.
- `StudyResult` gains `estimate: ErrorEstimate`, `coarse: Vec<MeshTooCoarse>`, `peak_displacement: Peak`, `size: f64`
  (h_rep).
- `FeaError` gains `Recovery { node }`, `NotSameStudy { what: &'static str }`, `NotRefined { ratio: f64 }`, each with a
  Display line naming what and where. (No code outside fea_core matches FeaError: a content search of the tree.)

### What I will NOT duplicate or add

No mesh type, eigen solver, Cholesky, rule, compliance or material figure of fea_core's own (all reused, (b)); no change to
the SR1330 / SR1333 fns' signatures or behaviour except the documented additions (the roller-edge widening of on_support,
the OutsideLinear fields, the struct fields); no refinement (FEA-ADAPT owed: "refining where eta_e is largest is NOT this
arc"); no mesher call (Richardson takes the caller's meshes); no face, no document statement; no volmesh_core, material_core
or geom_core edit (a missing pub fn there is a STOP-and-report); no fix to the balance check (owed, §1.2).

## 3. Files and the shape of each change

| file | change |
|---|---|
| `unaos/libs/cad/fea_core/src/estimate.rs` | new: `compliance`, SPR (`recover`), the estimator, `energy_error`, `ErrorEstimate`, `Patches` |
| `unaos/libs/cad/fea_core/src/richardson.rs` | new: `Level`, `Extrapolated`, `Richardson`, `UNCONVERGED`, `richardson`, `extrapolate`, the Celik iteration |
| `unaos/libs/cad/fea_core/src/coarse.rs` | new: `MeshTooCoarse`, `Measure`, `coarse` (across, per quarter turn) |
| `unaos/libs/cad/fea_core/src/support.rs` | `plane_deviation` moved out of `frames`; the roller-edge detection, `RollerEdge`, `roller_edges`; `singular_suspect` |
| `unaos/libs/cad/fea_core/src/result.rs` | OutsideLinear completed (`Exceeds`, `Tripped`); `Peak`; the estimate, coarse and size in `results`; on_support from `singular_suspect`; doc lines |
| `unaos/libs/cad/fea_core/src/study.rs` | the five fields, their defaults and constants; `run` unchanged in order |
| `unaos/libs/cad/fea_core/src/lib.rs` | `pub mod estimate; pub mod richardson; pub mod coarse;`, re-exports, three FeaError variants + Display, the module list in the crate doc |
| `unaos/libs/cad/fea_core/Cargo.toml` | the description string gains the estimate (no dependency change) |
| `unaos/libs/cad/fea_core/tests/{estimate,effectivity,estimate_reference,coarse,roller_edge,outside,richardson,estimate_cost}.rs` | new: the tables of §4 (tests/bench/mod.rs reused unchanged) |
| `unaos/libs/cad/README.md` | the fea_core row gains the estimate, Richardson, MeshTooCoarse, the roller edge; ledger SR1335 |
| `docs/dev/LEDGER.md` | SR1335 at the END of the table, 7 cells, owner `rmbp (Vug)`, status `fixed-unflown — ...` |
| `docs/dev/blueprint/vug.md` | the one clause of (c), exact-substring insert |
| `docs/dev/evidence/wave36-seat/vugfeaestimate/` | design.md (with the MEASURE line), results.md (every table, target vs measured), probe logs, baseline / after cargo logs, gored/*.txt, nostd-check, gates and ledger-check counts |

## 4. The tests (reference and source in each test's comment; tolerance measured, then pinned to what the code MEETS)

| test file | what it prints and asserts |
|---|---|
| `estimate.rs` | the uniform-stress patch (the transverse set-up, isotropic and the TI fixture rotated across the build axis): η / |u|_E ≤ the pinned ~1e-14 (zero to rounding) and the recovered field equal to the uniform stress; S'·D' = I to the pinned rounding (isotropic, TI, TI rotated by a general rotation); Σ energy_error(f = 0) = uᵀ K u = 2 × energy (pinned); determinism (estimate bits equal on a re-run) |
| `effectivity.rs` | Lamé h 10 / 5 / 2.5: θ per level (closed form by quadrature, T&G §33), the band pinned [measured min, max], the η and true rates pinned; the recovery-vs-average rows (d) pinned; Richardson on the inner hoop mean and the peak von Mises: the true error inside e × the measured factor (pinned), the observed p from three levels; the factor of safety converged (not `unconverged`). Hanging bar h 10 / 5 / 3.333: θ against the closed form (pinned, falling, the model-difference explanation in the comment, largest true-error element in the top layer asserted) and θ against the finest mesh; the (e) recovery row. Transverse: η ≈ 0 (pinned) |
| `estimate_reference.rs` | cantilever h 10 / 5 / 3.333: θ against the finest (pinned, with "a singular point defeats the bound" in the comment and output), Richardson on the tip mean (Timoshenko inside e × the measured factor, pinned; the 3D clamped limit differs from Timoshenko, said) and the peaks (`OnSupport` for von Mises and the factor of safety, so `unconverged`; `Bound` for the peak displacement on the tip face); the (a) recovery rows. Kirsch h 7.86 / 5.24 / 3.93: θ against the finest (pinned), the top-5 η_e elements' centroids printed and asserted at the hole (radius below the pinned measured bound), Richardson on the factor of safety (the true Heywood error inside e × factor, pinned), the (c) recovery rows |
| `coarse.rs` | the Kirsch, Lamé and bar meshes: per face `have` printed, `PerQuarterTurn` 2 / 3 / 4 on the hole, Lamé 2 / 4 / 7 and 4 / 7 / 13, `Across` 1 on the Kirsch thickness, the flags at the defaults exactly as §1.2, a caller threshold changing them (min_per_quarter 5 flags h 3.93's hole; min_across 1 clears the thickness flags); `run` carries the same list |
| `roller_edge.rs` | the trapezoid 120 (flagged, 119.99999 printed), 65 (none), the split bottom (180, flagged), the benchmark rollers (none); the half-roller study h 5 / 2.5: the worst point on the roller edge (h 2.5) and `on_support` true at both levels, the peak rising (pinned) |
| `outside.rs` | strain tripped alone (SR1333's 10 kN case also trips displacement: `Both`, printed); displacement alone (a soft fixture E 2000 MPa, S_y 235: u_tip ≈ 20 mm > 1.01 mm while σ_vm ≈ 60 MPa); neither at P 100 N; the caller's ratios move each verdict; `yield_strength` NaN with the TI fixture |
| `richardson.rs` | `extrapolate` on manufactured q = q0 + C h^p sequences (p 2, ratios 2 and 1.5: observed p and the error exact to the pinned rounding; an oscillating sequence keeps the theoretical p); `NotSameStudy` (a different load, a different order), `NotRefined` (the same mesh twice, the levels swapped); `unconverged` on the T4 Lamé h 5 / 2.5 (relative ≈ 14 % printed); determinism |
| `estimate_cost.rs` | a counting global allocator: the measured heap peak of `run` on cantilever h 5, Lamé h 5 and Kirsch h 7.86 (PCG) at most the cut's pinned peak (§1.2, before / after printed), `Cost.bytes` equal to SR1333's accounted value; the estimate's own wall time printed |

Go-red by mutation, one per new test table (logged .txt with the rc, the file restored and its sha256 equal to the
pre-mutation sha256): estimate.rs — the Reuter scaling dropped in `compliance`; effectivity.rs (Lamé) — the SPR degree forced
to 1; effectivity.rs (hanging) — η on TET4 instead of TET11; estimate_reference.rs — η_e from the averaged field instead of
σ*; the recovery-vs-average rows — the recovered field replaced by the average; coarse.rs — the sagitta factor 4 -> 2;
roller_edge.rs — the convexity sign flipped; outside.rs — the displacement test skipped; richardson.rs — (r^p − 1) -> r^p;
estimate_cost.rs — the estimate's accounted bytes inflated past the assembly peak.

Guards: the 228 baseline names identical after apart from the tests added (`cargo test --offline --locked --no-fail-fast -p
geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core -p fea_core -- --nocapture
--test-threads=1`, private target dir, `free -m` >= 6000 before it); every SR1333 test file byte-identical (none is
edited); `cargo check -p fea_core --no-default-features` rc 0 with a go-red (a `std::` path in src -> red); suite wall
time printed (SR1333 3 m 45 s; budget 8 min; no `#[ignore]`); `./arroyo gates` before the commit (deps the known red at this
base; every other row quoted); `bash unaos/scripts/ledger-check.sh` RED count before and after (my row adds none).

## 5. Owed, named in the ledger row

FEA-ADAPT (refine where η_e is largest), FEA-SPR-BOUNDARY (a boundary-aware recovery, e.g. SPR with traction conditions or
recovery by equilibrium in patches, Boroomand & Zienkiewicz 1997, so the recovered field can replace the average: the (a)
rows above), FEA-BALANCE-SELFEQ (§1.2 finding), FEA-HANG-EXACT (an effectivity case with a non-polynomial exact field and
exact boundary conditions, or the hanging bar on FEA-PRESCRIBED), VOLMESH-GRADED (Kirsch at 16 per quarter circle; the plan's
MIN_PER_QUARTER 16 measured there), carried from SR1333: FEA-ASSEMBLY-STREAM, FEA-PIN, FEA-PRESCRIBED, FEA-MULTIMATERIAL,
FEA-PCG-STALL, DOC-STUDY (D4), FACE-STUDY (F4).

## What the next arc in the lane needs from this one

F4 (FACE-STUDY) calls `coarse`, `roller_edges`, `run`, `richardson` exactly as (b); D4 (DOC-STUDY) replays a study and its
`expect` against `safety` and may carry `accuracy=` as Richardson's threshold; FEA-ADAPT reads `estimate.eta_e`.

## MEASURE (the seat's reply, verbatim first line) and how each condition was built

MEASURE: PASS — measured before designed; SPR as the estimator's recovery on the effectivity evidence, the recovered field beside the average, coarse-mesh and OutsideLinear as flags with the caller's thresholds, the roller edge built.

1. TWO FIELDS, ONE STATED AS REPORTED: `ErrorEstimate` carries `recovered_worst` (a `Worst`), `recovered_safety` (a
   `Result<Safety, MaterialError>`) and `peak_gap`; the README row and result.rs's module doc say the average is reported and
   why; FEA-FIELD-ONE owed with results.md §2 as its evidence.
2. FEA-BALANCE-SELFEQ as its own first commit: one scale Σ |f_i| (every SR1333 test passed unedited with it, so no
   fraction constant was needed); tests/balance_selfeq.rs; go-red gored/balance-selfeq-net-force-scale.txt.
3. The traction-hung bar as a second exact case: tests/effectivity.rs prints and pins it; it is in the T10 stress space, so
   eta and the true error are both rounding and theta is their ratio — said in the test and results.md, the band stated as
   evidence from Lamé alone. FEA-HANG-EXACT not owed.
4. MeshTooCoarse a flag; MIN_PER_QUARTER's doc says 4 measured −3.6 % on Kt; `StudyResult::unbounded` = any coarse flag (one
   study carries no Richardson pair).
5. `Study::roller_edge_deg`, both sides tested (29.9 / 30.1 on the 120-degree trapezoid); no SR1333 benchmark flagged at the
   default, pinned (largest excess 0.8061 degrees at roller_edge_deg 0).
6. NotSameStudy compares exactly material, order, build, process, supports, loads (doc on `richardson`); NotRefined below
   MIN_RATIO 1.3 (Celik et al. 2008).
7. The counting allocator lives in tests/estimate_cost.rs only.
Not created: fea_core/tests/kirsch_graded.rs (vugvolgraded's).

One implementation detail beyond the text above, with the decision unchanged: the patch conditioning test (λ_min >
Tol.ang · λ_max) first tries a Gershgorin / trace(A⁻¹) certificate of the same inequality (A⁻¹'s diagonal by geom_core
`cholesky_solve`) and calls geom_core `jacobi_sym` only when the certificate cannot decide, because the 10 x 10 eigen solve
cost about 9 ms per vertex in the dev test profile and put the fea_core suite past the 8-minute budget; the estimate's
checksum on Kirsch h 5.24 is identical before and after (results.md, timing-certificate.txt). No eigen solver of fea_core's own.
