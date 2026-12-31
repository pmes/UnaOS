# FEA-ROUND-HOLE — design (executor vugstudy, tip 39b60fe3d, ledger SR1407..SR1410)

## ALIGN
(a) CODEX §2 Vug (3D); Peter 2026-12-03 "materials analysis so that designs can be tested in software": a part with
a drilled round hole must solve in a time a person waits for, and a long study must say how far it is and stop when
asked. Seam shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104: each rule lives in its one core: the road choice and the IC(0) retry in
geom_core linalg + fea_core's `choose_road` (the one place), the octree rule in volmesh_core general.rs, the study's
road and the stop seam in doc_core `solve_study`. No face, kernel or brep_core change; no new crate or dependency;
no thread in any core.
(c) Kept: BP-vug-1/2/4/6, BP-shape-2, BP-handlers-4; Cost.bytes still bounds the heap (measured equal to a counting
allocator's peak on every run below). vug.md: VUG-FEA rows gain the road rule, the shifted IC(0), the stop seam;
VOLMESH-GENERAL gains the octree rule; FEA-IC0-LUG closes.
(d) LAWS §3/4/5/8, R131, R143 (by name while building, the four crates' suites once at SR1410), the load rule
(every run through the load-gated wrapper).

## MEASURED (probes: a counting global allocator + wall time; this 4-core machine; load < 6 at each start; profile
per row). Probe source and every raw log: scratch round/ (to be copied to evidence as .txt).

### 1. Where the elements come from (release; bar 10 x 10 x 100, round hole r 2 along y at z 50)

| case | tets | DOF | tets 0..4 mm / 4..8 mm from the hole axis (mean edge) | rim segments asked / got | rounds (restarts) |
|---|---|---|---|---|---|
| plain bar h 5 | 2,697 | 13,284 | — | — | 1 |
| hole h 5 quarter 4 grade 1.3 (today) | 27,312 | 116,814 | 10,306 (0.71) / 12,736 (0.88) | 16 / 31 | 1 |
| hole h 5 q 3 | 24,190 | 102,834 | 9,148 (0.74) / 7,841 (1.02) | 12 / 24 | 1 |
| hole h 5 q 2 | 20,552 | 86,994 | 8,502 (0.74) / 7,900 (1.01) | 8 / 14 | 1 |
| hole h 5 q none | MeshTooCoarse (r 2 at h 5: max_h 1.571), by design | | | | |
| hole h 5 q 4 grade 1.6 | 18,952 | 81,987 | 9,741 (0.73) / 5,399 (1.15) | 16 / 30 | 1 |
| hole h 5 q 4 grade 2.0 | 23,460 | 99,429 | 8,551 (0.76) / 3,333 (1.37) | 16 / 28 | 1, 219 bad left (more quality insertions) |
| hole h 10/3 q 4 | 58,540 | 243,552 | 27,379 (0.50) / 13,222 (0.87) | 16 / 38 | 5 (tiling restarts, sources 0.38..1.6 mm) |
| three holes h 5 q 4 | 116,784 | 482,169 | 76,059 (0.51) / 37,041 (0.88) | | 4 |

WHY. The field asks 0.785 mm at the wall (r (pi/2) / 4) growing 0.3 mm per mm; at 2..6 mm from the wall that is
1.4..2.6 mm, but the mesh there is 0.88 mm. The cause, read and then measured (option O3): the interior octree
(volmesh_core general.rs:207) splits a leaf while its side exceeds the field's LIPSCHITZ LOWER BOUND over the leaf,
h(c) - beta 0.866 len (beta = grade - 1), i.e. while len > h(c) / (1 + 0.26); leaf sides are powers of two of the
body's largest extent (100 mm: 3.125, 1.5625, 0.78 mm), and each leaf adds its centre and 8 corners (spacing 0.87
len). Together: interior spacing 0.35 h .. 0.69 h of the field near a hole. Rim segments are not the main cause
(q 2 vs q 4: -25 % tets).
THE NON-MULTIPLE JUMP (plain boxes, h 10/3 / h 5): 10 high 4,842 / 2,697; 11: 5,584 / 2,986; 12: 5,710 / 3,324;
13: 6,455 / 3,699; 14: 6,841 / 6,160; 15: 33,976 (5 rounds) / 4,219; the boss h 10/3: 27,102 (5 rounds) / h 5 3,380.
The rule that rounds: not the edge count (ceil) — the jump is the conformity check's TILING restarts (general.rs
step 5): a planar face whose Ruppert triangles are cocircular in groups (regular grids at some dimension / h ratios)
is tiled differently by the 3D Delaunay, each restart adds size sources (1.3..1.7 mm here), and the sources spread at
grade 1.3 over the whole bar. Measured with O3: box15 h 10/3 33,976 -> 9,401 (still 5 rounds).
A SENSIBLE MESH for the round-hole bar (the target): the same strain energy within 0.1 % and the peak von Mises
within 5 % with about 12,000 tets: O3 + grade 1.6 gives 11,823 tets, energy 9.803855 vs 9.806253 (-0.024 %), peak
von Mises 90.24 vs 88.11 MPa (+2.4 %) — today's mesh is 2.3 x that count, 2.2 x the DOF.

### 2. Where the time goes

| case (h 5) | profile | mesh | assembly | envelope (RCM profile; Σw²/2 flops) | PCG IC(0) | PCG Jacobi3 |
|---|---|---|---|---|---|---|
| plain bar | release | 0.31 s | 0.036 s | 0.46 s (3.4 M; 7.3e8), 45 MB | 0.85 s, 346 it, 22 MB | 1.52 s, 1,486 it |
| plain bar | dev | 1.2 s | 0.55 s | 10.9 s | 7.0 s | 11.3 s |
| hole, today | release | 0.73 s | 0.55 s | 1,345 s, 3.7 GB (441.6 M; 1.8e12) then refused Unbalanced 8.6e-9 > 1e-9 | 21.3 s, 624 it, 215 MB | 42.3 s, 2,849 it |
| hole, today | dev | (est. 4 s) | | est. 7 h (dev 7e7 flop/s) | est. 170 s | |
| three holes, today | release | 5.0 s | | 3.0e13 flops, 29.9 GB (not run) | IcBreakdown (pivot -1.96e4) | 387 s, 5,239 it, 746 MB |
| lug (SR1349, swept road) | release | 0.012 s | | 0.107 s (1.4e8) | IcBreakdown (pivot -1.73e6, row 1472: FEA-IC0-LUG) | 0.82 s, 2,006 it |
| lug through a document (general road) | release | 0.83 s | | 0.64 s (1.05e9) | 1.65 s, 626 it | 3.0 s |
| boss h 5 | release | 0.44 s | | (1.5e9) | 1.22 s, 366 it | |
| boss h 10/3 | release | 12.3 s | | (2.2e11) | 27.7 s, 801 it | |

Rates: the envelope factor runs 1.6e9 multiply-adds / s in release, 7e7 in dev (23 x slower: overflow checks, no
inlining). "30 minutes" is REAL in release (22 minutes, then Unbalanced: rounding of a 1.8e12-flop factor exceeds
the balance check); in dev it would be ~7 hours.
WHO CHOOSES: `Road::Auto` (the study default, solve_study's) takes the envelope whenever its BYTES fit the budget
(fea_core solve.rs:236 `choose_road`); no rule looks at its cost. A study under a 16 GB machine limit therefore takes a
3.7 GB, 22-minute envelope for one round hole.

### 3. What a person waits for TODAY (release, the h the study writes; no default h exists, STUDY-AUTO-H owed)
plain bar h 5: 0.8 s. Bar + round hole h 5 q 4: 23 minutes, then a refusal (Unbalanced), no result. Bar + 3 holes:
the envelope needs 29.9 GB (refused TooLarge under a 16 GB limit), then IC(0) breaks down: a refusal after ~10 s.
The lug: 0.1 s (swept) / 1.5 s (through a document).

## OPTIONS, each with its measured effect (release unless stated)

O1 THE ROAD RULE (geom_core + fea_core `choose_road`, the one place): Auto takes the envelope only when its predicted
factor cost Σ w_i² / 2 (computed from the envelope's `first` before the factor's values are allocated, O(nnz), a new
`EnvelopeFactor::plan`) is at most ENVELOPE_FLOPS = 2e9 (1.3 s release, ~30 s dev) AND its bytes fit; else PCG.
Measured crossover: env / IC(0) time 0.54 (plain 7.3e8), 0.39 (lug-doc 1.05e9), 0.39 (lug-doc O3, 6.2e8), 37
(hole O3+1.6, 3.6e11: 220 s vs 5.9 s, and Unbalanced), 63 (hole, 1.8e12). Adopted.
O2 IC(0) RETRY WITH A DIAGONAL SHIFT (geom_core `solve_pcg`): on a breakdown, factor again with the diagonal scaled
by 1 + alpha, alpha = 1e-3, 1e-2, 1e-1 (Manteuffel 1980, recalled; the shifted factor is still a preconditioner, the
answer is PCG's to its true-residual stop); the alpha used reported in Cost; still IcBreakdown past 1e-1. Same bytes
(the retry reuses the buffer). Measured (temporary patch, reverted): lug (swept) alpha 1e-3, 573 it, 0.59 s (Jacobi3
0.82 s); three holes O3+1.6 alpha 1e-1, 868 it, 32.5 s (Jacobi3 59.8 s); a factor that does not break is bit-identical
(alpha 0 tried first). Closes FEA-IC0-LUG. Adopted.
O3 THE OCTREE RULE (volmesh_core general.rs:207): a leaf splits while its side exceeds h at its CENTRE (not the
Lipschitz lower bound over the leaf). Measured (temporary patch, reverted): hole q 4 27,312 -> 20,851 tets; box15
h 10/3 33,976 -> 9,401; a uniform field is bit-identical (the bound is clamped to h: the plain bar 2,697 both); the
seven test binaries that mesh a GRADED general road (volmesh general, general_cost, general_budget, general_refuse,
durable; fea general_kirsch, durable_names: 20 tests) all pass with it. Adopted.
O4 THE STUDY'S GRADE ON THE GENERAL ROAD: doc_core `solve_study` meshes the general road at grade 1.6
(`STUDY_GENERAL_GRADE`), volmesh's DEFAULT_GRADE (1.3: the swept road's graded pins) unchanged. Measured: alone
18,952 tets / 17.3 s; with O3 11,823 tets, mesh 0.70 s, IC(0) 5.9..6.3 s, energy -0.024 %, peak +2.4 %; grade 2.0 is
WORSE (23,460: more quality insertions), so 1.6, not steeper. Adopted.
O5 FEWER RIM SEGMENTS (quarter 2 default): -25 % tets, 17.1 s; the person's `quarter=` stays theirs. Not adopted.
O6 A BETTER DIRECT ORDERING: the envelope's storage is inherent (profile O(n^(5/3)) on 3D meshes); nested dissection
needs a supernodal sparse Cholesky geom_core does not have. Not adopted (owed FEA-SPARSE-DIRECT).
O7 THE TILING RESTART (the non-multiple jump's cause): a consistent tie-break for cocircular face groups instead of a
restart. Not adopted here (its own arc, owed VOLMESH-TIE); O3 already cuts box15 3.6 x.

## CHOSEN SET: O1 + O2 + O3 + O4, and the stop seam. Predicted (measured with the patches): bar + round hole h 5
q 4 through the document: release 0.70 + 5.92 = 6.6 s (target < 10 s: met); dev 4.5 + 45.9 = 50.4 s (target < 60 s:
met, tight). Three holes: release 3.3 + 32.5 s (stated, over 10 s). Lug: 0.6 s.

## THE STOP SEAM (today solve_study offers the face NOTHING: no progress, no stop, every loop runs to its end)
A caller closure, no thread in any core: `&mut dyn FnMut(Progress) -> Go` (`Go::Continue` / `Go::Stop`), `Progress
{ stage: Meshing | Assembling | Factoring | Iterating | Recovering, fraction: Option<f64> }`.
- geom_core: `solve_pcg_watched` (checked every iteration; fraction = ln(r0 / r) / ln(1 / rel_tol), clamped, monotone
  by max) and `EnvelopeFactor::factor_watched` (checked every 64 rows; fraction = flops done / plan flops); the old
  fns call them with a closure that always continues: bit-identical. A stop: `SolveRefusal::Stopped`.
- volmesh_core: `mesh_general_watched` checks at each round's steps and every 1,024 quality insertions (fraction
  None: the count is not known ahead). fea_core: `run_watched` at each stage boundary and inside the road.
  doc_core: `solve_study_watched(s, limits, tol, watch)`; `solve_study` = it with no stop.
- A stop returns `StudyFault::Stopped { study, line, stage }`: no `Solved`, no partial field, nothing a face could
  draw as a result. Tests: a stop at each stage returns at the next check (the closure is called at most once after
  Stop is returned: asserted), the fraction is monotone and ends at 1 on a completed solve, and a stopped then re-run
  study gives the bits of an unstopped one.

## PINS THAT MOVE (named now)
- O3: none measured (the 20 graded general-road tests pass; uniform meshes bit-identical).
- O4: doc_core only; no current doc test meshes a curved face on the general road (study_lift's hole is square), so
  none expected.
- O2: none (no current test breaks down except under an explicit Ic0 it asserts, checked at build: precond.rs).
- O1: a study above 2e9 flops on Auto moves from the envelope to PCG (its numbers move at the PCG tolerance 1e-9, its
  Cost.bytes and road change). SR1407's FIRST step is a by-name dry run listing every existing test above the
  threshold (candidates: fea_core kirsch_graded, stream_peak, stream_identity, estimate_cost's ACCOUNTED_NOW,
  determinism; doc_core study_bench P2), reported before its commit; no tolerance loosens; a pin past its tolerance
  is named and the threshold reasoned again, never the pin.

## PROOF (through the document; times recorded with profile and load)
doc_core tests/study_round.rs (added; nothing in study_lift replaced):
1. the SR1371 cantilever with a ROUND hole r 2 along y at z 50, h 5, quarter 4: every word as written; solves on the
   Auto road = PCG (asserted: not the envelope); strain energy above the plain bar's; peak von Mises in z 45..55 at
   least the net-section stress M c / I_net = 50 MPa (sure: beam theory on the net section); the stress-concentration
   bracket stated and printed, not asserted beyond the floor: for out-of-plane bending of a plate with a hole Kt runs
   from (5 + 3 nu) / (3 + nu) = 1.79 (thin plate, Goodier 1936, recalled with moderate confidence) toward 3 (Kirsch,
   thick plate), on the net nominal 50 MPa: [89, 150] MPa; measured 90.2 MPa. Dev wall time printed, asserted < 120 s
   (a guard twice the measured 50 s, not a benchmark).
2. three holes: solves (Auto -> PCG, the shift reported); energy above one hole's.
3. the lug through a document (60 x 20 x 2, d 10, bearing 2,000 N): solves on Auto; IC(0) shift on the swept lug in
   fea_core tests (the SR1349 bench's own mesh) asserted alpha 1e-3.
4. the stop seam (above).
Go-reds: O1 off (the round hole takes the envelope: asserted road fails), O2 off (the swept lug refuses
IcBreakdown), O3 off and O4 off (each: the round hole's tet count past its asserted bound 15,000), the seam's stop
ignored (the at-most-once assertion fails).

## COMMITS
1. SR1407 geom_core linalg (`EnvelopeFactor::plan`, the shifted IC(0), the watched PCG / factor) + fea_core
   (`choose_road` by cost, Cost's alpha, `run_watched`, FeaError::Stopped); the O1 pin list first.
2. SR1408 volmesh_core general.rs (the octree rule, `mesh_general_watched`).
3. SR1409 doc_core (`STUDY_GENERAL_GRADE`, `solve_study_watched`, `StudyFault::Stopped`).
4. SR1410 doc_core tests/study_round.rs + fea_core lug test; the full suites of geom_core, volmesh_core, fea_core,
   doc_core once; --no-run for their dependents.
NOT: brep_core, vugface_core, vug-view, kernel. Owed: STUDY-AUTO-H, VOLMESH-TIE, FEA-SPARSE-DIRECT.
