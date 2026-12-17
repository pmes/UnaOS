# VUGFEASTREAM (LEDGER SR1342): FEA-ASSEMBLY-STREAM + FEA-PCG-STALL — design

Executor vugfeastream, worktree /home/user/exec/vugfeastream, branch exec-rmbp-vugfeastream, cut 629f6cd40 (clean).
Every number below was measured by me at 629f6cd40 this arc (probe in my scratch dir, never in the tree; logs named).

## ALIGN

(a) CODEX handler: **Vug** (docs/CODEX.md:45, "3D ... CAD viewing, editing, and CAM/Slicing"); Peter 2026-12-03 asked for
"materials analysis so that designs can be tested in software". Seam: `shared-core`. This arc makes a study's memory the
size of its matrix instead of 15-33x it, and makes the iterative road cheaper, so a part a person models can be tested
inside the budget the UnaOS face will have.

(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std + alloc`, `forbid(unsafe_code)` core, `unaos/libs/cad/fea_core`, with
one general constructor in `unaos/libs/cad/geom_core` (linalg, the sparse type fea_core already uses). Both callers reach
it through `vugface_core` (arc F4): the host face `vessels/vug-view` and the ring-3 `unaos/crates/user-vug`. The fns each
face will call are the ones they call today, unchanged in signature: `fea_core::run(&Study)` (the study; `Study::new`
now fills `precond`, a face may set `Precond::Jacobi3` when its heap is tight), `free_modes`, `roller_edges`, `coarse`,
`richardson`. What each face shows from this arc: `Cost.bytes` (the exact peak, now about the matrix not the triplets),
`Cost.road`, `Cost.iterations`, `Cost.residual`; a `TooLarge` refusal names exact bytes. **No line lands outside the
core**: no face file, no kernel file, no unaos/crates file, no document. Nothing face-only exists in this arc.

(c) Rows kept, each checked against the diff:
- BP-shape-2: all new code is in fea_core / geom_core (cores), nothing in a face. KEPT.
- BP-shape-4: no board name in any new identifier or string. KEPT.
- BP-shape-10: no new dependency; Cargo.toml / Cargo.lock unchanged. KEPT.
- BP-shape-11: no binary, GPL/LGPL headers as siblings. KEPT.
- BP-handlers-4: core shape (no_std + alloc, default-features = false linkable); `cargo check -p fea_core
  --no-default-features` and `-p geom_core --no-default-features` rc 0, each with a go-red. KEPT.
- BP-vug-1: f64 throughout. KEPT.
- BP-vug-2: no epsilon introduced; the only tolerances are the caller's (`pcg_rel_tol`, `balance_rel`, `Tol`). KEPT.
- BP-vug-4: pure (no I/O, no clock in src; allocation only through `alloc`; the counting allocator is test-only). KEPT.
- BP-vug-3, -5, -6, -7: not touched by the diff (no Make, scan, format or proposal code). KEPT.
New invariant (so vug.md line 7's fea_core clause gains ONE clause, edited by exact substring): "the assembly builds K
in place from the connectivity (no element triplet list), bit-identical to the triplet road, its peak the matrix plus one
element matrix; exercised by tests/stream_identity.rs and tests/stream_peak.rs".

(d) LAWS governing: §3 (one arc, commit only on the executor branch, never stash / rewrite / push; ledger row at the end;
blueprint front gate), §4 (Opus executor, builds and proves its own fixture, runs no battery), §5 (verification by
execution: every claim a test, go-red by mutation; a pipe never scores a verdict; measurement scoped to its sha), §8
(R131 measure twice; no claim words). HEAD rules 18-21.

## 1. Measured at 629f6cd40

Baseline `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p
volmesh_core -p material_core -p fea_core` (default threads): rc 0, 78 test-result lines, **259 passed / 0 failed / 0
ignored** (logs/baseline-cargo-test.txt; names in logs/baseline-names.txt). (The plan's 381 was the ten-crate set at
99a98dab6; this is my seven at my cut.)

### 1.1 The assembly today (fea_core/src/assemble.rs:49-105)
`assemble` validates, checks `triplet_bytes` (elements x (3m)^2 x 24 B) against the budget, pushes every element's FULL
em x em matrix as `(row, col, v)` in element order, local (a, b) row-major (:85-97), then `SymCsr::from_full_triplets(n,
&t, 0.0, ..)` (geom_core linalg.rs:401-459) splits upper / lower, builds BOTH with `from_triplets` (two stable counting
sorts each, :316-394) and compares them, keeping the upper.

THE SUMMATION ORDER TODAY: `from_triplets` sorts stably by column then row, so each (r, c) group keeps input order =
element order (an element contributes at most once to an entry: repeated nodes are refused); the diagonal slot starts at
`0.0` and adds (`val[q] += v`, :383), an off-diagonal entry starts AT its first value (`val[q] = v`, :387) then adds. Ke
is bitwise symmetric by construction (element.rs:126-160: each upper entry summed once from +0.0, then mirrored), so the
lower half carries no information and the `Asymmetric` check at rel_tol 0 cannot fire.

Probe (logs/probe-asm.txt; counting global allocator; dev profile like `cargo test`; K bytes = (n+1) 8 + nnz 16):

| mesh | DOF | nnz | K bytes | triplet road heap peak | / K | accounted | time s | streamed prototype heap peak | / K | time s | K bits |
|---|---|---|---|---|---|---|---|---|---|---|---|
| cantilever h 3.333 T10 | 17,568 | 653,706 | 10,599,848 | 168,771,752 | 15.92 | 240,884,384 | 2.375 | 10,607,048 | 1.001 | 1.115 | identical |
| cantilever h 3.333 T4 | 2,790 | 49,914 | 820,952 | 27,195,128 | 33.13 | 38,540,192 | 0.198 | 822,104 | 1.001 | 0.075 | identical |
| Kirsch uniform h 3.93 | 49,167 | 1,695,249 | 27,517,328 | 405,108,224 | 14.72 | 578,570,720 | 5.894 | 27,524,528 | 1.000 | 2.898 | identical |
| Kirsch graded n 16 | 12,420 | 418,365 | 6,793,208 | 98,391,608 | 14.48 | 140,546,912 | 1.208 | 6,800,408 | 1.001 | 0.621 | identical |
| Lamé h 2.5 | 9,801 | 373,572 | 6,055,568 | 98,522,576 | 16.27 | 140,595,296 | 1.402 | 6,062,768 | 1.001 | 1.132 | identical |

"identical": every row's columns equal and every value's bits equal (0 differing entries) against today's `assemble`.
The prototype is the algorithm of §2.1 below. Target "peak <= 1.5 x the SymCsr's own bytes": measured 1.000-1.001.

### 1.2 The constrained system (solve.rs:218-336) is a second temporary
`solve` builds Kc as a triplet Vec (nnz + n entries of 24 B) then `SymCsr::from_triplets` (another 2 x 8 B sort buffers
per entry): with K held that stage is about 4.5 x K. After (A) it would be the study's peak; it is built the same way as
K in this arc (§2.2), exactly sized.

### 1.3 Auto's boundary is off by the envelope solve's vectors (a defect found by this measure)
`envelope_bytes` (solve.rs:210-216) counts the factor stage (perm, inverse, first, start, packed values) but not the
`3n` f64 that `EnvelopeFactor::solve` then needs (linalg.rs:775) inside `rem - fac.bytes()` (solve.rs:298). At a budget
inside that 3n x 8 B gap Auto chooses the envelope and the study then refuses `TooLarge` instead of taking PCG. Unreachable
today (the assembly peak masks it); reachable once (A) lands, which is why (B) must fix it.

### 1.4 Preconditioners (logs/probe-pcg.txt, probe-pcg-partial-before-restart.txt, probe-agree.txt)
The four systems are Kc as solve.rs builds it (replicated in the probe; every benchmark support here is axis aligned so
the node frames are global). The replication is faithful: the probe's Jacobi3 road agreements with the envelope are
SR1333's own numbers (1.486e-11, 7.112e-12, 1.697e-10, 7.056e-11, 2.593e-10). Dev profile, `geom_core::solve_pcg` as is.
"IC(0)+RCM" = Kc renumbered by `geom_core::rcm`, then `Precond::Ic0`. Time includes the preconditioner's setup.

| system | DOF | Jacobi3 it / s | IC(0) natural it / s | IC(0)+RCM it / s | IC(0) breakdown | preconditioner bytes Jacobi3 / IC(0) | envelope bytes / s |
|---|---|---|---|---|---|---|---|
| cantilever h 3.333 | 17,568 | 1,747 / 24.26 | 559 / 17.98 | 389 / 11.11 | none | 0.42 MB / 5.13 MB | 41.7 MB / 22.6 |
| Lamé h 2.5 | 9,801 | 406 / 2.34 | 127 / 2.64 | 96 / 1.90 | none | 0.24 / 2.72 | 27.9 / 16.9 |
| Kirsch graded n 16 | 12,420 | 806 / 5.55 | 216 / 3.56 | 199 / 2.95 | none | 0.30 / 2.60 | 26.1 / 13.6 |
| Kirsch uniform h 3.93 | 49,167 | 1,184 / 30.79 | 355 / 22.51 | 271 / 17.02 | none | 1.18 / 10.73 | 225 (SR1333: 394 s) |

Agreement with the envelope at the 1e-9 stop, max |u_a - u_b| / max |u_a| (bench::cross's metric), probe-agree.txt:

| system | Jacobi3 | IC(0)+RCM | IC(0) natural | the suite's pin |
|---|---|---|---|---|
| cantilever h 10 / 5 / 3.333 | 1.49e-11 / 7.11e-12 / 1.70e-10 | 1.95e-11 / 8.41e-12 / 1.73e-10 | 1.57e-11 / 4.87e-12 / 1.71e-10 | 5e-10 |
| Kirsch h 7.86 / graded n 16 | 7.06e-11 / 7.75e-11 | 3.94e-11 / 7.04e-11 | 6.52e-11 / 3.77e-11 | 1e-9 |
| Lamé h 5 / 2.5 | 2.59e-10 / 2.00e-10 | 1.49e-10 / 1.37e-10 | 1.90e-10 / 1.36e-10 | 1e-9 |

WHY SR1333 DID NOT USE IC(0): it does not break down on any of these matrices; natural-order IC(0) is 3.1-3.8x fewer
iterations but its setup (linalg.rs:888-912, a binary search per update) and denser apply made it SLOWER than Jacobi3 on
Lamé (2.64 vs 2.34 s) and only 1.3-1.6x faster elsewhere, at 10-12x the preconditioner's bytes. After RCM, IC(0) is
4.0-4.5x fewer iterations and 1.23-2.19x faster on all four, with the SAME bytes as natural IC(0) plus the permutation.

THE STALL (cantilever h 3.333, the bending case): eps ||Kc||_2 ||u|| / ||f|| = 6.77e-10 (||Kc||_2 5.37e6 by 60 power
steps; eps cond_2 = 3.46e-9 with lambda_min 0.344 by 40 inverse steps on the envelope factor, cond_2 1.56e7). The
envelope's own true residual there is 7.93e-10. Asked for 1e-10: Jacobi3 stops at 1.16e-10 after 3,494 iterations (cap 2 x),
IC(0) 1.62e-10, IC(0)+RCM 1.42e-10. On Lamé / Kirsch the same quantity is 2.6e-13 / 3.4e-12 / 2.2e-12 and every road
reaches 1e-11 in 3-9 % more iterations than 1e-9. So the stall is the problem's rounding floor, O(eps ||K|| ||u|| / ||f||)
(<= eps cond_2), the bound a backward-stable solve attains (Higham, Accuracy and Stability of Numerical Algorithms, 2nd ed.
2002, §7.1, the residual of a backward-stable solution; recalled), the same for every road; no preconditioner removes it.
The stop is ALREADY on the true residual: `solve_pcg` recomputes b - A x when the recursion meets the stop and restarts
from it if the true one does not hold (linalg.rs:944-956); SR1333 recomputes it again after either road (solve.rs:317-322).
So: no core constant, the caller's `pcg_rel_tol` stays (default 1e-9); its doc (study.rs:44-47) is corrected to say the
floor is the problem's, with these numbers.

### 1.5 Displacement checksums at the cut (logs/probe-sums.txt; FNV-1a 64 over the displacement bits), to pin
cantilever h 10 envelope ca2b295a7b1355ac / Jacobi3 aaa84442b9b5b3e3; cantilever h 5 6c8e5ac02e5d441f / aebfb722e8444754;
cantilever h 5 T4 41bef05cbfcb31e9 / 83276a91867acf2e; Lamé h 5 62a4f10bdc245a06 / 4177a24fdcc82a3d; Kirsch h 7.86
b1c7a1d0683389ed / 7843b2a3ac824e79; Lamé h 5 rigidly rotated (every roller frame oblique) 58ebe66981265d89 /
03fd9a6f6d8dd252. Heap peak of `run` at the cut: cantilever h 5 48,955,952; Lamé h 5 11,949,056; Kirsch h 7.86
100,046,752 (= SR1335's figures); accounted Cost.bytes 69,442,784 / 16,942,112 / 141,839,456.

## 2. The design (the mechanism extended, by name; nothing duplicated)

### 2.1 (A) `fea_core::assemble` streams (fea_core/src/assemble.rs; same signature, same `Assembled`)
Validation unchanged and first (Connectivity, NonFinite node, NodeOutOfRange, RepeatedNode, :57-74). Then:
- Stage P (pattern from connectivity alone): node -> element incidence in CSR (`inc_start` nn+1, `inc` = cells.len()),
  a stamp array `mark` (nn), `row_start` (n+1). Its bytes P0 are checked against `budget` BEFORE any allocation. For each
  node i, the distinct neighbours j > i over its elements (stamp = i) give its count c_i; row 3i+ar has (3 - ar) + 3 c_i
  entries (the upper 3x3 diagonal block then each neighbour's whole block), a node in no element has the 1-entry row of
  its explicit 0.0 diagonal (today's `from_triplets` diagonal slot; assembly.rs:44-46 pins it). nnz is now exact; the
  stage-P total (P0 + nnz words) and stage V (below) are checked as `max(...)` against `budget` BEFORE `col` is
  allocated; the refusal is `Solve(TooLarge { n, bytes: that max, budget })`, exact.
- Fill `col`: the neighbours written into row 3i's tail, `sort_unstable` (core, in place, no allocation; unique keys so
  the result is determined), expanded in place to 3j..3j+2, copied to rows 3i+1, 3i+2. Drop inc, inc_start, mark.
- Stage V (values): `val` with the diagonal slots +0.0 and every off-diagonal slot -0.0 (the IEEE additive identity:
  -0.0 + v == v bit for bit for every v, -0.0 included, which reproduces "start at the first value"); elements in order,
  `stiffness` as today, each local pair (a, b) with c[a] <= c[b] added into its block (one `binary_search` of 3 c[b] in
  row 3c[a]'s tail per node pair; the diagonal block by offset). So each entry is summed over the same elements in the
  same order from the same start as today: K is BIT-IDENTICAL (measured §1.1 on five meshes incl. T4 and graded).
- Non-finite: the first non-finite Ke entry in today's triplet order (index e (3m)^2 + a 3m + b) is recorded and
  refused `Solve(NonFinite { what: "triplet", index })` after the loop, so an earlier `ElementInverted` still wins as it
  does today.
- `SymCsr::from_parts` (§2.3) wraps the three Vecs (moved, no copy). `Assembled.bytes` = max(stage P, stage V) with stage
  V = (n+1) W + nnz (W + F) + (3m)^2 F (the matrix plus one element matrix).
- `Asymmetric` no longer comes from `assemble`: only the upper half is read, and the lower half is the upper half by
  construction of `stiffness` (element.rs:156-160). Doc says so.

### 2.2 The constrained system in solve.rs, one builder
`fn constrained(k, held, qs, dmean, perm: Option<&[usize]>) -> SymCsr` replaces the triplet Vec + `from_triplets`
(solve.rs:250-286): the same per-node walk (the BTreeMap of K's 3x3 blocks per node, mirrored diagonal block,
`transform` = Q_i^T B Q_j, held rows / columns dropped, a held diagonal `dmean`) run twice: pass 1 counts each row, pass
2 writes each kept value straight into its slot (natural order: the walk already emits each row's columns ascending,
diagonal first; diagonal written as `0.0 + v`, off-diagonal as `v`, today's `from_triplets` result bit for bit). With
`perm` (the IC(0) road, §2.4) the entry (r, c) goes to (min(p, q), max(p, q)), p = inv[r], q = inv[c], and each row's
(col, val) pairs are sorted by column through one scratch of the longest row (counted). Then `from_parts`. Exact bytes:
(n+1) W + nnz_c (W + F) (+ perm, inverse and the scratch on the permuted build). The BTreeMap transients stay uncounted
as today (said in the doc).

### 2.3 geom_core (linalg.rs and its tests): ONE constructor, one byte fn, one refusal, one visibility
- `pub fn SymCsr::from_parts(n: usize, row_start: Vec<usize>, col: Vec<usize>, val: Vec<f64>) -> Result<SymCsr,
  SolveRefusal>`: takes ownership (allocates nothing, so it has no budget: the caller checks `csr_bytes` before it
  allocates the parts, which fea_core does and tests). Validates in one O(nnz) pass, by name: `Dimension { "row_start",
  n + 1, len }`, `Dimension { "val", col.len(), len }`; `Pattern { row, entry, why }` (NEW variant, `why` one of "row
  starts" (row_start[0] != 0, decreasing, or row_start[n] != col.len()), "diagonal not first" (an empty row, or a first
  column != row), "columns not ascending" (a duplicate or an unsorted column)); `OutOfRange { entry, row, col, n }`;
  `Lower { entry, row, col }`; `NonFinite { "value", index }`. The result is exactly the struct `from_triplets` builds.
- `pub fn SymCsr::csr_bytes(n: usize, nnz: usize) -> usize`: (n+1) W + nnz (W + F), saturating (the bytes a SymCsr of
  that shape holds; fea_core's `held_k` arithmetic, solve.rs:227 / result.rs:372, becomes this call).
- `rcm_bytes` (linalg.rs:519) becomes `pub fn rcm_bytes(a: &SymCsr) -> usize`, body unchanged: the IC(0) road's RCM stage
  is counted exactly from geom_core's own arithmetic instead of a copy of it in fea_core.
- NO existing SymCsr fn, `rcm`, `EnvelopeFactor` or `solve_pcg` changes behaviour; every geom_core test unchanged.
  Adding the variant is safe: no `match` on `SolveRefusal` outside linalg.rs is exhaustive (grep: fea_core prints it
  with `{:?}`, tests use `matches!` / `assert_eq!`).

### 2.4 (C) The preconditioner: `Study.precond`, default IC(0) after RCM
By the numbers (§1.4) IC(0)+RCM is better in iterations and time on all four systems and inside every agreement pin,
but NOT uniformly better: it holds nnz_c values (5.1 MB against Jacobi3's 0.4 MB on the cantilever h 3.333). So Study
gains `pub precond: Precond` (geom_core's enum, re-exported by fea_core beside `SolveRefusal`), `Study::new` sets
`Precond::Ic0` (time is what a person waits for; it stays far below the envelope's bytes); `Precond::Jacobi3` is the
lean choice a face sets under a tight heap and reproduces SR1333's PCG bits exactly (pinned §1.5). `Precond::Ic0` runs
on Kc built in the RCM order of K's pattern (`rcm(&k, ..)`; K's pattern contains Kc's, held DOF only lose entries), x
mapped back; the true residual is measured on the permuted system (a permutation keeps the 2-norm). An `IcBreakdown`
(none measured) passes through by name as `Solve(IcBreakdown)`, never a silent shift (geom_core's own rule, linalg.rs:
257-260); the caller may set Jacobi3. `Road::Pcg`'s doc names both. `Cost` gains `precond: Option<Precond>` (None on
the envelope) so a face can say which ran.

### 2.5 (B) Auto reaches PCG through the real path, with an exact boundary
`envelope_bytes` is replaced: under Auto, `EnvelopeFactor::factor(&kc, rem)` is attempted (geom_core refuses `TooLarge`
before its big allocation); the envelope is taken iff it factored AND `fac.bytes() + 3n F <= rem` (the solve's vectors,
§1.3); `choose_road(Road::Auto, Some(fac.bytes() + 3n F) | None, rem)` decides, the pure fn and its unit test unchanged.
A factor built and not used is dropped. Any other factor refusal (NotPositiveDefinite) passes through as today. With
PCG + IC(0) the natural Kc is dropped and the permuted one built from K.

### 2.6 Cost.bytes
Unchanged rule (the max over the stages that ran, results.rs:408), every stage now exact: assembly (max(P, V)),
K + Kc, K + Kc + the road (envelope: fac.bytes + 3n F; PCG: `Solution.bytes`; IC(0): + perm), the RCM stage
(K + rcm_bytes(K)), the estimate (unchanged). `TooLarge` names that exact figure.

### 2.7 (D) Cost tables
Re-run from the after-run's own printed cost lines (every SR1333 / SR1335 / SR1336 benchmark already prints one through
`bench::timed`), filed in results.md beside the old tables with the heap peaks of tests/stream_peak.rs.

## 3. What I will NOT do
No copy of `from_triplets`' sort (it stays, used by every other caller); no second assembly road kept in src (the triplet
reference lives only in a test, built from the public `stiffness` + `from_full_triplets`); no IC with a diagonal shift
(no breakdown measured; Ajiz & Jennings 1984 stays owed if one appears); no change to `solve_pcg`, `rcm`,
`EnvelopeFactor`, volmesh_core, material_core, brep_core, any face, the kernel, Cargo.toml / Cargo.lock.

## 4. Departures from "every pin unedited" that need the seat's PASS (both pin the very number the brief orders changed)
1. fea_core/tests/assembly.rs:90-105 pins the OLD two-stage budget (TooLarge bytes == the triplet buffer at budget tb - 1;
   the CSR stage's TooLarge at full.bytes - 1). Edit: the same test, same refusals, against the exact figure: at
   `full.bytes - 1` it refuses `TooLarge { n, bytes: full.bytes, budget: full.bytes - 1 }`, at `full.bytes` it assembles,
   and `full.bytes` is asserted equal to max(stage P, stage V) computed in the test from the mesh. Lines 1-89 unedited.
2. fea_core/tests/estimate_cost.rs:189 `assert_eq!(r.cost.bytes, accounted)` (SR1333's triplet-era figures). Edit: that
   one line becomes `assert!(r.cost.bytes < accounted)` plus the new exact figure pinned with `assert_eq!` (measured
   after the build, printed); the heap-peak assert (:188, `after <= before`) stays as is.
If the seat prefers, alternative to 1: keep a `#[doc(hidden)]` triplet `assemble` — I recommend against it (a second
road for the same mechanism, R131).

## 5. Files and the shape of each change
- unaos/libs/cad/geom_core/src/linalg.rs: `from_parts`, `csr_bytes`, `SolveRefusal::Pattern`, `rcm_bytes` pub.
- unaos/libs/cad/geom_core/tests/sparse_parts.rs (new): from_parts equals from_triplets bit for bit on the 3D Poisson
  matrix of tests/sparse.rs and on a matrix with an empty-in-triplets row; 1x1; refusals: duplicate, unsorted, missing
  diagonal (an empty row), first column not the diagonal, a lower entry, out of range, NaN, row starts (0, decreasing,
  end), both Dimension cases; csr_bytes equals a counting allocator's live bytes of a from_parts matrix (ONE #[test] in
  that binary: tests/sparse_parts_bytes.rs).
- unaos/libs/cad/fea_core/src/assemble.rs: §2.1. src/solve.rs: §2.2, §2.4, §2.5, docs. src/study.rs: `precond`, Road
  doc, PCG_REL_TOL doc (§1.4). src/result.rs: `Cost.precond`, `held_k` via csr_bytes. src/lib.rs: re-export `Precond`.
- fea_core tests (new): stream_identity.rs (K bit-identical to the triplet reference built in the test, on the five §1.1
  meshes and the h 10 / h 5 cantilevers, Kirsch h 7.86, Lamé h 5, plus a mesh with an unused node; the displacement
  checksums of §1.5 for the envelope and Jacobi3 roads, both unchanged bit for bit); stream_peak.rs (ONE #[test],
  counting allocator: assemble's heap peak <= Assembled.bytes <= 1.5 x csr_bytes(K) on the five meshes, and the study
  heap peaks of the three SR1335 studies pinned; a TooLarge refusal allocates nothing: live bytes before == after);
  auto_road.rs (cantilever h 5: B_pcg = cost.bytes on Road::Pcg, B_env on Road::Envelope, assert B_pcg < B_env; Auto at
  B_env -> Envelope with cost.bytes == B_env; at B_env - 1 -> Pcg with cost.bytes == B_pcg and roads within 5e-10; at
  B_pcg - 1 -> TooLarge naming bytes B_pcg); precond.rs (the table on cantilever h 5, Kirsch h 7.86, Kirsch graded n 16,
  Lamé h 2.5: iterations, time, true residual, bytes for Jacobi3 and IC(0)+RCM; asserted: IC(0) fewer iterations, both
  residuals <= the stop, each within its suite pin of the envelope; the cantilever h 3.333 / Kirsch h 3.93 rows stay in
  results.md from the probe, out of the suite for time).
- fea_core tests edited: assembly.rs (lines 90-105 only), estimate_cost.rs (line 189 only), per §4.
- unaos/libs/cad/README.md: geom_core and fea_core rows. docs/dev/blueprint/vug.md: line 7 fea_core clause gains the
  ALIGN(c) sentence (exact substring edit). docs/dev/LEDGER.md: SR1342 row at the end (7 cells, owner `rmbp (Vug)`,
  status `fixed-unflown — ...`). docs/dev/evidence/wave36-seat/vugfeastream/: design.md, results.md, the probe logs and
  source as .txt, baseline / after logs, gored/*.txt, nostd-check.txt, gates before / after, ledger-check counts.

## 6. Verification
- Go-red per new table, each logged with the file's sha256 before and after the restore: (1) the diagonal slot started
  at -0.0 and the diagonal block's upper loop skipped -> stream_identity red; (2) stage V without the element matrix and
  nnz counted at W only -> stream_peak red; (3) Auto without the solve's 3n F (today's rule) -> auto_road's B_env - 1
  case red (TooLarge, not Pcg); (4) `Study::new`'s default back to Jacobi3 -> precond's IC(0) rows red; (5) from_parts
  without the ascending check -> sparse_parts red; (6) a `std::` path in each crate -> its no_std check red.
- After: the seven-crate run, default threads, THREE times; name sets identical to the baseline apart from tests added;
  `cargo check -p fea_core --no-default-features`, `-p geom_core --no-default-features` rc 0; `./arroyo gates` (deps the
  known red at the cut); `bash unaos/scripts/ledger-check.sh` RED count before == after.
- One commit on exec-rmbp-vugfeastream: `cad: VUGFEASTREAM — stream the fea_core assembly into its exact pattern and run
  PCG on IC(0) after RCM`, body = this design + the ledger row + the MEASURE line.

blueprint: shape,vug kept=BP-shape-2,BP-shape-4,BP-shape-10,BP-shape-11,BP-handlers-4,BP-vug-1,BP-vug-2,BP-vug-3,BP-vug-4,BP-vug-5,BP-vug-6,BP-vug-7 changed=none (vug.md line 7 gains one fea_core clause)
